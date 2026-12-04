//! Gmail IMAP client over TLS (`rustls` + `async-imap`), with raw `UID FETCH`
//! for `X-GM-THRID`, `X-GM-MSGID`, and `X-GM-LABELS` (§8).

use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use async_imap::imap_proto::{self, AttributeValue, NameAttribute, Response, Status};
use async_imap::types::Name;
use async_imap::{Client, Session};
use chrono::{DateTime, Duration, Utc};
use futures_util::TryStreamExt as _;
use rustls::pki_types::ServerName;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;

use crate::error::MailCoreError;
use crate::mime::{MAX_RAW_MESSAGE_BYTES, parse_headers};
use crate::model::{
    DiscoveredMailbox, FetchedBody, FetchedEnvelope, MailboxRole, SelectedMailbox,
};

/// Redacted wrapper so credentials never appear in `Debug`, `Display`, or errors.
#[derive(Clone, PartialEq, Eq)]
pub struct SecretString(String);

impl SecretString {
    pub fn new(secret: impl Into<String>) -> Self {
        Self(secret.into())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

impl fmt::Display for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

fn redact_secret(text: &str, secret: &SecretString) -> String {
    let raw = secret.expose();
    if raw.is_empty() {
        text.to_string()
    } else {
        text.replace(raw, "[REDACTED]")
    }
}

pub const GMAIL_IMAP_HOST: &str = "imap.gmail.com";
pub const GMAIL_IMAP_PORT: u16 = 993;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Abstraction over IMAP operations so sync orchestration can run against Gmail or test doubles.
pub trait ImapBackend: Send {
    fn discover_mailboxes(&mut self) -> BoxFuture<'_, Result<Vec<DiscoveredMailbox>, MailCoreError>>;

    fn select_mailbox(&mut self, raw_name: &str) -> BoxFuture<'_, Result<SelectedMailbox, MailCoreError>>;

    fn search_uids_since(&mut self, days: u16) -> BoxFuture<'_, Result<Vec<u32>, MailCoreError>>;

    fn search_uids_from(&mut self, start_uid: u32) -> BoxFuture<'_, Result<Vec<u32>, MailCoreError>>;

    fn fetch_envelopes_raw(
        &mut self,
        uids: &[u32],
    ) -> BoxFuture<'_, Result<Vec<FetchedEnvelope>, MailCoreError>>;

    /// Downloads full RFC 5322 message bytes via `UID FETCH ... (UID BODY.PEEK[])`.
    /// Never uses `BODY[]` so `\Seen` flags are untouched.
    fn fetch_bodies_raw(
        &mut self,
        uids: &[u32],
    ) -> BoxFuture<'_, Result<Vec<FetchedBody>, MailCoreError>>;

    fn logout(&mut self) -> BoxFuture<'_, Result<(), MailCoreError>>;
}

pub type TlsImapStream = tokio_rustls::client::TlsStream<TcpStream>;

pub struct GmailImapClient<T: AsyncRead + AsyncWrite + Unpin + fmt::Debug + Send> {
    session: Session<T>,
    has_gmail_ext: bool,
    has_id_ext: bool,
}

impl GmailImapClient<TlsImapStream> {
    /// Connects to `imap.gmail.com:993` over verified TLS (never disabling certificate checks).
    pub async fn connect_gmail(
        email: &str,
        app_password: &SecretString,
    ) -> Result<Self, MailCoreError> {
        Self::connect_tls(GMAIL_IMAP_HOST, GMAIL_IMAP_PORT, email, app_password).await
    }

    pub async fn connect_tls(
        host: &str,
        port: u16,
        email: &str,
        app_password: &SecretString,
    ) -> Result<Self, MailCoreError> {
        let root_store = rustls::RootCertStore::from_iter(
            webpki_roots::TLS_SERVER_ROOTS.iter().cloned(),
        );
        let config = rustls::ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .map_err(|e| MailCoreError::Network(format!("TLS config error: {e}")))?
        .with_root_certificates(root_store)
        .with_no_client_auth();

        let connector = TlsConnector::from(Arc::new(config));
        let tcp = TcpStream::connect((host, port))
            .await
            .map_err(|e| MailCoreError::Network(format!("TCP connect failed ({host}:{port}): {e}")))?;
        let server_name = ServerName::try_from(host.to_string())
            .map_err(|e| MailCoreError::Network(format!("invalid TLS server name: {e}")))?;
        let tls_stream = connector
            .connect(server_name, tcp)
            .await
            .map_err(|e| MailCoreError::Network(format!("TLS handshake failed: {e}")))?;

        Self::from_stream(tls_stream, email, app_password).await
    }
}

impl<T: AsyncRead + AsyncWrite + Unpin + fmt::Debug + Send> GmailImapClient<T> {
    /// Wraps an established stream (TLS or duplex test stream), logs in, sends `ID`, and inspects `CAPABILITY`.
    pub async fn from_stream(
        stream: T,
        email: &str,
        app_password: &SecretString,
    ) -> Result<Self, MailCoreError> {
        let mut client = Client::new(stream);
        client
            .read_response()
            .await
            .map_err(|e| MailCoreError::Imap(format!("failed reading server greeting: {e}")))?
            .ok_or_else(|| MailCoreError::Imap("unexpected EOF before greeting".into()))?;

        let mut session = client
            .login(email, app_password.expose())
            .await
            .map_err(|(err, _)| classify_login_error(&err.to_string(), app_password))?;

        let caps = session
            .capabilities()
            .await
            .map_err(|e| MailCoreError::Imap(format!("CAPABILITY failed: {e}")))?;
        let has_gmail_ext = caps.has_str("X-GM-EXT-1");
        let has_id_ext = caps.has_str("ID");

        if has_id_ext {
            let _ = session
                .id([
                    ("name", Some("SiftMail")),
                    ("version", Some(env!("CARGO_PKG_VERSION"))),
                ])
                .await;
        }

        Ok(Self {
            session,
            has_gmail_ext,
            has_id_ext,
        })
    }

    pub fn has_gmail_ext(&self) -> bool {
        self.has_gmail_ext
    }

    pub fn has_id_ext(&self) -> bool {
        self.has_id_ext
    }
}

impl<T: AsyncRead + AsyncWrite + Unpin + fmt::Debug + Send> ImapBackend for GmailImapClient<T> {
    fn discover_mailboxes(&mut self) -> BoxFuture<'_, Result<Vec<DiscoveredMailbox>, MailCoreError>> {
        Box::pin(async move {
            let stream = self
                .session
                .list(Some(""), Some("*"))
                .await
                .map_err(|e| MailCoreError::Imap(format!("LIST failed: {e}")))?;
            let names: Vec<Name> = stream
                .try_collect()
                .await
                .map_err(|e| MailCoreError::Imap(format!("LIST collect failed: {e}")))?;

            Ok(names.into_iter().map(|n| map_listed_mailbox(&n)).collect())
        })
    }

    fn select_mailbox(&mut self, raw_name: &str) -> BoxFuture<'_, Result<SelectedMailbox, MailCoreError>> {
        let raw_name = raw_name.to_string();
        Box::pin(async move {
            let mb = self
                .session
                .select(&raw_name)
                .await
                .map_err(|e| MailCoreError::Imap(format!("SELECT {raw_name} failed: {e}")))?;
            Ok(SelectedMailbox {
                uidvalidity: mb.uid_validity.unwrap_or(0),
                uidnext: mb.uid_next.unwrap_or(1),
                exists: mb.exists,
            })
        })
    }

    fn search_uids_since(&mut self, days: u16) -> BoxFuture<'_, Result<Vec<u32>, MailCoreError>> {
        Box::pin(async move {
            let since_dt = Utc::now() - Duration::days(i64::from(days));
            let imap_date = format_imap_search_date(since_dt);
            let set = self
                .session
                .uid_search(format!("SINCE {imap_date}"))
                .await
                .map_err(|e| MailCoreError::Imap(format!("UID SEARCH SINCE failed: {e}")))?;
            let mut uids: Vec<u32> = set.into_iter().collect();
            uids.sort_unstable();
            Ok(uids)
        })
    }

    fn search_uids_from(&mut self, start_uid: u32) -> BoxFuture<'_, Result<Vec<u32>, MailCoreError>> {
        Box::pin(async move {
            let set = self
                .session
                .uid_search(format!("UID {start_uid}:*"))
                .await
                .map_err(|e| MailCoreError::Imap(format!("UID SEARCH range failed: {e}")))?;
            let mut uids: Vec<u32> = set.into_iter().filter(|&u| u >= start_uid).collect();
            uids.sort_unstable();
            Ok(uids)
        })
    }

    fn fetch_envelopes_raw(
        &mut self,
        uids: &[u32],
    ) -> BoxFuture<'_, Result<Vec<FetchedEnvelope>, MailCoreError>> {
        let uids = uids.to_vec();
        Box::pin(async move {
            if uids.is_empty() {
                return Ok(Vec::new());
            }
            let uid_set = format_uid_set(&uids);
            let gm_attrs = if self.has_gmail_ext {
                " X-GM-MSGID X-GM-THRID X-GM-LABELS"
            } else {
                ""
            };
            let cmd = format!(
                "UID FETCH {uid_set} (UID FLAGS INTERNALDATE RFC822.SIZE ENVELOPE \
                 BODY.PEEK[HEADER.FIELDS (MESSAGE-ID IN-REPLY-TO REFERENCES FROM TO CC SUBJECT DATE)]{gm_attrs})"
            );

            let tag = self
                .session
                .run_command(&cmd)
                .await
                .map_err(|e| MailCoreError::Imap(format!("raw UID FETCH send failed: {e}")))?;

            let mut out = Vec::with_capacity(uids.len());
            while let Some(resp) = self
                .session
                .read_response()
                .await
                .map_err(|e| MailCoreError::Imap(format!("raw UID FETCH read failed: {e}")))?
            {
                match resp.parsed() {
                    Response::Done {
                        tag: done_tag,
                        status,
                        outcome,
                    } if done_tag == &tag => {
                        match status {
                            Status::Ok => break,
                            Status::No | Status::Bad | Status::Bye | Status::PreAuth => {
                                return Err(MailCoreError::Imap(format!(
                                    "UID FETCH failed ({status:?}): {outcome:?}"
                                )));
                            }
                        }
                    }
                    Response::Fetch(_seq, attrs) => {
                        if let Some(env) = parse_fetch_attributes(attrs) {
                            out.push(env);
                        }
                    }
                    _ => {}
                }
            }

            Ok(out)
        })
    }

    fn fetch_bodies_raw(
        &mut self,
        uids: &[u32],
    ) -> BoxFuture<'_, Result<Vec<FetchedBody>, MailCoreError>> {
        let uids = uids.to_vec();
        Box::pin(async move {
            if uids.is_empty() {
                return Ok(Vec::new());
            }
            let uid_set = format_uid_set(&uids);
            let cmd = format!("UID FETCH {uid_set} (UID BODY.PEEK[])");

            let tag = self
                .session
                .run_command(&cmd)
                .await
                .map_err(|e| MailCoreError::Imap(format!("raw UID BODY FETCH send failed: {e}")))?;

            let mut out = Vec::with_capacity(uids.len());
            while let Some(resp) = self
                .session
                .read_response()
                .await
                .map_err(|e| MailCoreError::Imap(format!("raw UID BODY FETCH read failed: {e}")))?
            {
                match resp.parsed() {
                    Response::Done {
                        tag: done_tag,
                        status,
                        outcome,
                    } if done_tag == &tag => match status {
                        Status::Ok => break,
                        Status::No | Status::Bad | Status::Bye | Status::PreAuth => {
                            return Err(MailCoreError::Imap(format!(
                                "UID BODY FETCH failed ({status:?}): {outcome:?}"
                            )));
                        }
                    },
                    Response::Fetch(_seq, attrs) => {
                        if let Some(body) = parse_body_fetch_attributes(attrs) {
                            out.push(body);
                        }
                    }
                    _ => {}
                }
            }

            Ok(out)
        })
    }

    fn logout(&mut self) -> BoxFuture<'_, Result<(), MailCoreError>> {
        Box::pin(async move {
            self.session
                .logout()
                .await
                .map_err(|e| MailCoreError::Imap(format!("LOGOUT failed: {e}")))
        })
    }
}

fn parse_fetch_attributes(attrs: &[AttributeValue<'_>]) -> Option<FetchedEnvelope> {
    let mut uid = None;
    let mut rfc822_size = None;
    let mut internal_date = None;
    let mut flags = Vec::new();
    let mut gmail_msg_id = None;
    let mut gmail_thread_id = None;
    let mut gmail_labels = Vec::new();
    let mut header_bytes: Option<&[u8]> = None;
    let mut proto_envelope: Option<&imap_proto::Envelope<'_>> = None;

    for attr in attrs {
        match attr {
            AttributeValue::Uid(u) => uid = Some(*u),
            AttributeValue::Rfc822Size(sz) => rfc822_size = Some(*sz),
            AttributeValue::InternalDate(raw_dt) => {
                internal_date = DateTime::parse_from_str(raw_dt.as_ref(), "%d-%b-%Y %H:%M:%S %z")
                    .ok()
                    .map(|dt| dt.timestamp());
            }
            AttributeValue::Flags(raw_flags) => {
                flags = raw_flags.iter().map(|f| f.to_string()).collect();
            }
            AttributeValue::GmailMsgId(id) => gmail_msg_id = Some(*id),
            AttributeValue::GmailThrId(tid) => gmail_thread_id = Some(*tid),
            AttributeValue::GmailLabels(labels) => {
                gmail_labels = labels
                    .iter()
                    .map(|l| decode_imap_utf7(&unescape_imap_label(l.as_ref())))
                    .collect();
            }
            AttributeValue::Envelope(env) => proto_envelope = Some(env),
            AttributeValue::BodySection {
                data: Some(data), ..
            } => header_bytes = Some(data.as_ref()),
            _ => {}
        }
    }

    let uid = uid?;
    let parsed_hdr = header_bytes.map(parse_headers).unwrap_or_default();

    let env_subject = proto_envelope
        .and_then(|e| e.subject.as_deref())
        .and_then(|b| std::str::from_utf8(b).ok())
        .map(str::to_string);
    let env_msg_id = proto_envelope
        .and_then(|e| e.message_id.as_deref())
        .and_then(|b| std::str::from_utf8(b).ok())
        .map(str::to_string);
    let env_irt = proto_envelope
        .and_then(|e| e.in_reply_to.as_deref())
        .and_then(|b| std::str::from_utf8(b).ok())
        .map(str::to_string);
    let env_from = proto_envelope
        .and_then(|e| e.from.as_deref())
        .and_then(|addrs| addrs.first())
        .map(format_proto_address);
    let env_to = proto_envelope
        .and_then(|e| e.to.as_deref())
        .map(|list| list.iter().map(format_proto_address).collect())
        .unwrap_or_default();
    let env_cc = proto_envelope
        .and_then(|e| e.cc.as_deref())
        .map(|list| list.iter().map(format_proto_address).collect())
        .unwrap_or_default();
    let env_bcc = proto_envelope
        .and_then(|e| e.bcc.as_deref())
        .map(|list| list.iter().map(format_proto_address).collect())
        .unwrap_or_default();

    let from_addr = parsed_hdr.from_addr.or(env_from);
    let to_addrs = if !parsed_hdr.to_addrs.is_empty() {
        parsed_hdr.to_addrs
    } else {
        env_to
    };
    let cc_addrs = if !parsed_hdr.cc_addrs.is_empty() {
        parsed_hdr.cc_addrs
    } else {
        env_cc
    };
    let bcc_addrs = if !parsed_hdr.bcc_addrs.is_empty() {
        parsed_hdr.bcc_addrs
    } else {
        env_bcc
    };
    let subject = parsed_hdr.subject.or(env_subject).unwrap_or_default();
    let message_id = parsed_hdr.message_id.or(env_msg_id);
    let in_reply_to = parsed_hdr.in_reply_to.or(env_irt);

    Some(FetchedEnvelope {
        uid,
        gmail_msg_id,
        gmail_thread_id,
        message_id,
        in_reply_to,
        references_hdr: parsed_hdr.references_hdr,
        from_addr,
        to_addrs,
        cc_addrs,
        bcc_addrs,
        subject,
        sent_at: parsed_hdr.sent_at.or(internal_date),
        internal_date,
        flags,
        labels: gmail_labels,
        rfc822_size,
    })
}

fn parse_body_fetch_attributes(attrs: &[AttributeValue<'_>]) -> Option<FetchedBody> {
    let mut uid = None;
    let mut raw_bytes: Option<&[u8]> = None;

    for attr in attrs {
        match attr {
            AttributeValue::Uid(u) => uid = Some(*u),
            AttributeValue::BodySection {
                section: None,
                data: Some(data),
                ..
            } => raw_bytes = Some(data.as_ref()),
            _ => {}
        }
    }

    let uid = uid?;
    let bytes = raw_bytes?;
    if bytes.len() > MAX_RAW_MESSAGE_BYTES {
        return None;
    }

    Some(FetchedBody {
        uid,
        raw: bytes.to_vec(),
    })
}

fn format_proto_address(addr: &imap_proto::Address<'_>) -> String {
    let mailbox = addr
        .mailbox
        .as_deref()
        .and_then(|b| std::str::from_utf8(b).ok())
        .unwrap_or("");
    let host = addr
        .host
        .as_deref()
        .and_then(|b| std::str::from_utf8(b).ok())
        .unwrap_or("");
    let email = if !mailbox.is_empty() && !host.is_empty() {
        format!("{mailbox}@{host}")
    } else {
        mailbox.to_string()
    };
    let name = addr
        .name
        .as_deref()
        .and_then(|b| std::str::from_utf8(b).ok())
        .map(str::trim)
        .filter(|s| !s.is_empty());

    match name {
        Some(n) if !email.is_empty() => format!("{n} <{email}>"),
        Some(n) => n.to_string(),
        None => email,
    }
}

fn map_listed_mailbox(name: &Name) -> DiscoveredMailbox {
    let raw_name = name.name().to_string();
    let display_name = decode_imap_utf7(&raw_name);
    let delimiter = name.delimiter().map(str::to_string);
    let selectable = !name
        .attributes()
        .iter()
        .any(|attr| matches!(attr, NameAttribute::NoSelect));
    let role = classify_mailbox_role(&display_name, name.attributes());

    DiscoveredMailbox {
        raw_name,
        display_name,
        delimiter,
        role,
        selectable,
    }
}

pub fn classify_mailbox_role(name: &str, attrs: &[NameAttribute<'_>]) -> MailboxRole {
    for attr in attrs {
        match attr {
            NameAttribute::All => return MailboxRole::All,
            NameAttribute::Sent => return MailboxRole::Sent,
            NameAttribute::Drafts => return MailboxRole::Drafts,
            NameAttribute::Trash => return MailboxRole::Trash,
            NameAttribute::Junk => return MailboxRole::Spam,
            NameAttribute::Flagged => return MailboxRole::Starred,
            NameAttribute::Archive => return MailboxRole::Archive,
            NameAttribute::Extension(ext) if ext.eq_ignore_ascii_case("\\Important") => {
                return MailboxRole::Important;
            }
            _ => {}
        }
    }

    let lower = name.trim().to_ascii_lowercase();
    match lower.as_str() {
        "inbox" => MailboxRole::Inbox,
        "[gmail]/all mail" | "[google mail]/all mail" => MailboxRole::All,
        "[gmail]/sent mail" | "[google mail]/sent mail" => MailboxRole::Sent,
        "[gmail]/drafts" | "[google mail]/drafts" => MailboxRole::Drafts,
        "[gmail]/trash" | "[google mail]/trash" => MailboxRole::Trash,
        "[gmail]/spam" | "[google mail]/spam" => MailboxRole::Spam,
        "[gmail]/starred" | "[google mail]/starred" => MailboxRole::Starred,
        "[gmail]/important" | "[google mail]/important" => MailboxRole::Important,
        _ => MailboxRole::Label,
    }
}

pub fn classify_login_error(raw_msg: &str, secret: &SecretString) -> MailCoreError {
    let redacted = redact_secret(raw_msg, secret);
    let lower = redacted.to_ascii_lowercase();
    if lower.contains("advanced protection") {
        MailCoreError::AdvancedProtection
    } else if lower.contains("imap access is disabled") || lower.contains("not enabled for imap") {
        MailCoreError::ImapDisabled
    } else if lower.contains("application-specific password")
        || lower.contains("app password")
        || lower.contains("web login required")
    {
        MailCoreError::AppPasswordRequired
    } else if lower.contains("authenticationfailed") || lower.contains("invalid credentials") {
        MailCoreError::AuthInvalidCredentials
    } else {
        MailCoreError::Imap(redacted)
    }
}

/// Formats a UTC timestamp into RFC 3501 English `dd-Mon-yyyy` search date syntax.
pub fn format_imap_search_date(dt: DateTime<Utc>) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    use chrono::Datelike;
    let mon = MONTHS[(dt.month0() as usize).min(11)];
    format!("{:02}-{mon}-{:04}", dt.day(), dt.year())
}

/// Formats sorted UIDs into compact IMAP sequence sets (e.g. `1:3,5,8:10`).
pub fn format_uid_set(uids: &[u32]) -> String {
    if uids.is_empty() {
        return String::new();
    }
    let mut parts = Vec::new();
    let mut start = uids[0];
    let mut end = uids[0];
    for &u in &uids[1..] {
        if u == end + 1 {
            end = u;
        } else {
            parts.push(if start == end {
                start.to_string()
            } else {
                format!("{start}:{end}")
            });
            start = u;
            end = u;
        }
    }
    parts.push(if start == end {
        start.to_string()
    } else {
        format!("{start}:{end}")
    });
    parts.join(",")
}

/// Unescapes IMAP quoted-specials (`\\` and `\"`) before UTF-7 decoding.
fn unescape_imap_label(raw: &str) -> String {
    raw.replace("\\\\", "\\").replace("\\\"", "\"")
}

/// Decodes IMAP Modified UTF-7 mailbox/label names (RFC 3501 §5.1.3) into UTF-8.
pub fn decode_imap_utf7(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] != b'&' {
            let ch = input[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
            continue;
        }

        let start = i + 1;
        let Some(rel_end) = bytes[start..].iter().position(|&b| b == b'-') else {
            out.push_str(&input[i..]);
            break;
        };

        if rel_end == 0 {
            out.push('&');
            i = start + 1;
            continue;
        }

        let encoded = &input[start..start + rel_end];
        if let Some(decoded) = decode_modified_b64_utf16(encoded) {
            out.push_str(&decoded);
        } else {
            out.push('&');
            out.push_str(encoded);
            out.push('-');
        }
        i = start + rel_end + 1;
    }

    out
}

fn decode_modified_b64_utf16(encoded: &str) -> Option<String> {
    let mut sextets = Vec::with_capacity(encoded.len());
    for b in encoded.bytes() {
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b',' => 63,
            _ => return None,
        };
        sextets.push(val);
    }

    let mut raw_bytes = Vec::with_capacity((sextets.len() * 6) / 8);
    let mut acc: u32 = 0;
    let mut bits: u8 = 0;
    for s in sextets {
        acc = (acc << 6) | u32::from(s);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            raw_bytes.push(((acc >> bits) & 0xFF) as u8);
        }
    }

    if raw_bytes.len() % 2 != 0 {
        return None;
    }
    let units: Vec<u16> = raw_bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_be_bytes(*pair))
        .collect();
    String::from_utf16(&units).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    #[test]
    fn decodes_imap_modified_utf7_and_formats_uid_sets() {
        assert_eq!(decode_imap_utf7("INBOX"), "INBOX");
        assert_eq!(decode_imap_utf7("R&D"), "R&D"); // malformed falls back safely
        assert_eq!(decode_imap_utf7("R&-D"), "R&D");
        assert_eq!(decode_imap_utf7("Caf&AOk-"), "Café");
        assert_eq!(decode_imap_utf7("&ZeVnLIqe-"), "日本語");
        assert_eq!(format_uid_set(&[1, 2, 3, 5, 8, 9]), "1:3,5,8:9");
    }

    #[test]
    fn classifies_gmail_login_errors_without_leaking_secret() {
        let pw = SecretString::new("super-secret-pass");
        assert!(matches!(
            classify_login_error("NO [AUTHENTICATIONFAILED] Invalid credentials", &pw),
            MailCoreError::AuthInvalidCredentials
        ));
        assert!(matches!(
            classify_login_error("NO [ALERT] IMAP access is disabled for your account", &pw),
            MailCoreError::ImapDisabled
        ));
        assert!(matches!(
            classify_login_error("NO [ALERT] Application-specific password required", &pw),
            MailCoreError::AppPasswordRequired
        ));
        assert!(matches!(
            classify_login_error("NO [ALERT] Blocked by Advanced Protection", &pw),
            MailCoreError::AdvancedProtection
        ));
        let other = classify_login_error("NO failure super-secret-pass", &pw).to_string();
        assert!(!other.contains("super-secret-pass"));
    }

    #[tokio::test]
    async fn raw_uid_fetch_parses_x_gm_thrid_msgid_labels_and_headers_over_wire() {
        let (client_io, server_io) = tokio::io::duplex(16 * 1024);

        let server = tokio::spawn(async move {
            let (read_half, mut write_half) = tokio::io::split(server_io);
            let mut reader = BufReader::new(read_half);

            write_half
                .write_all(b"* OK Gimap ready for requests from 127.0.0.1\r\n")
                .await
                .unwrap();

            let mut line = String::new();
            loop {
                line.clear();
                let n = reader.read_line(&mut line).await.unwrap();
                if n == 0 {
                    break;
                }
                let trimmed = line.trim_end();
                let mut parts = trimmed.splitn(2, ' ');
                let tag = parts.next().unwrap();
                let rest = parts.next().unwrap_or("");
                let upper = rest.to_ascii_uppercase();

                if upper.starts_with("LOGIN ") {
                    write_half
                        .write_all(format!("{tag} OK user@gmail.com authenticated\r\n").as_bytes())
                        .await
                        .unwrap();
                } else if upper.starts_with("CAPABILITY") {
                    write_half
                        .write_all(b"* CAPABILITY IMAP4rev1 UNSELECT IDLE X-GM-EXT-1 ID\r\n")
                        .await
                        .unwrap();
                    write_half
                        .write_all(format!("{tag} OK Success\r\n").as_bytes())
                        .await
                        .unwrap();
                } else if upper.starts_with("ID ") {
                    write_half
                        .write_all(b"* ID (\"name\" \"GImap\")\r\n")
                        .await
                        .unwrap();
                    write_half
                        .write_all(format!("{tag} OK Success\r\n").as_bytes())
                        .await
                        .unwrap();
                } else if upper.starts_with("LIST ") {
                    write_half
                        .write_all(
                            b"* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n\
                              * LIST (\\HasChildren \\Noselect) \"/\" \"[Gmail]\"\r\n\
                              * LIST (\\All \\HasNoChildren) \"/\" \"[Gmail]/All Mail\"\r\n\
                              * LIST (\\Sent \\HasNoChildren) \"/\" \"[Gmail]/Sent Mail\"\r\n\
                              * LIST (\\HasNoChildren) \"/\" \"Caf&AOk-\"\r\n",
                        )
                        .await
                        .unwrap();
                    write_half
                        .write_all(format!("{tag} OK Success\r\n").as_bytes())
                        .await
                        .unwrap();
                } else if upper.starts_with("SELECT ") {
                    write_half
                        .write_all(
                            b"* FLAGS (\\Answered \\Flagged \\Draft \\Deleted \\Seen)\r\n\
                              * 2 EXISTS\r\n\
                              * OK [UIDVALIDITY 777] UIDs valid\r\n\
                              * OK [UIDNEXT 103] Predicted next UID\r\n",
                        )
                        .await
                        .unwrap();
                    write_half
                        .write_all(format!("{tag} OK [READ-WRITE] selected\r\n").as_bytes())
                        .await
                        .unwrap();
                } else if upper.starts_with("UID SEARCH ") {
                    write_half
                        .write_all(b"* SEARCH 101 102\r\n")
                        .await
                        .unwrap();
                    write_half
                        .write_all(format!("{tag} OK SEARCH completed\r\n").as_bytes())
                        .await
                        .unwrap();
                } else if upper.starts_with("UID FETCH ") {
                    let h1 = concat!(
                        "From: Alice <alice@example.com>\r\n",
                        "To: me@gmail.com\r\n",
                        "Subject: =?UTF-8?Q?Sift_Sync_Test?=\r\n",
                        "Message-ID: <m1@example.com>\r\n",
                        "Date: Wed, 02 Dec 2026 10:00:00 +0000\r\n\r\n"
                    );
                    let h2 = concat!(
                        "From: Bob <bob@example.com>\r\n",
                        "To: me@gmail.com\r\n",
                        "Subject: Re: Sift Sync Test\r\n",
                        "Message-ID: <m2@example.com>\r\n",
                        "In-Reply-To: <m1@example.com>\r\n",
                        "References: <m1@example.com>\r\n",
                        "Date: Wed, 02 Dec 2026 11:00:00 +0000\r\n\r\n"
                    );
                    let f1 = format!(
                        "* 1 FETCH (UID 101 FLAGS (\\Seen) INTERNALDATE \"02-Dec-2026 10:00:00 +0000\" RFC822.SIZE 400 \
                         X-GM-MSGID 10001 X-GM-THRID 888001 X-GM-LABELS (\"\\\\Inbox\" \"Caf&AOk-\") \
                         BODY[HEADER.FIELDS (MESSAGE-ID IN-REPLY-TO REFERENCES FROM TO CC SUBJECT DATE)] {{{}}}\r\n{h1})\r\n",
                        h1.len()
                    );
                    let f2 = format!(
                        "* 2 FETCH (UID 102 FLAGS (\\Flagged) INTERNALDATE \"02-Dec-2026 11:00:00 +0000\" RFC822.SIZE 450 \
                         X-GM-MSGID 10002 X-GM-THRID 888001 X-GM-LABELS (\"\\\\Inbox\" \"\\\\Starred\") \
                         BODY[HEADER.FIELDS (MESSAGE-ID IN-REPLY-TO REFERENCES FROM TO CC SUBJECT DATE)] {{{}}}\r\n{h2})\r\n",
                        h2.len()
                    );
                    write_half.write_all(f1.as_bytes()).await.unwrap();
                    write_half.write_all(f2.as_bytes()).await.unwrap();
                    write_half
                        .write_all(format!("{tag} OK Success\r\n").as_bytes())
                        .await
                        .unwrap();
                } else if upper.starts_with("LOGOUT") {
                    write_half.write_all(b"* BYE Logging out\r\n").await.unwrap();
                    write_half
                        .write_all(format!("{tag} OK LOGOUT completed\r\n").as_bytes())
                        .await
                        .unwrap();
                    break;
                }
            }
        });

        let mut client = GmailImapClient::from_stream(
            client_io,
            "me@gmail.com",
            &SecretString::new("test-app-pw"),
        )
        .await
        .unwrap();
        assert!(client.has_gmail_ext());

        let mboxes = client.discover_mailboxes().await.unwrap();
        assert_eq!(mboxes.len(), 5);
        assert!(mboxes.iter().any(|m| m.role == MailboxRole::All));
        assert!(mboxes.iter().any(|m| m.display_name == "Café" && m.role == MailboxRole::Label));

        let selected = client.select_mailbox("[Gmail]/All Mail").await.unwrap();
        assert_eq!(selected.uidvalidity, 777);
        assert_eq!(selected.uidnext, 103);

        let uids = client.search_uids_since(90).await.unwrap();
        assert_eq!(uids, vec![101, 102]);

        let envs = client.fetch_envelopes_raw(&uids).await.unwrap();
        assert_eq!(envs.len(), 2);
        assert_eq!(envs[0].gmail_thread_id, Some(888001));
        assert_eq!(envs[0].gmail_msg_id, Some(10001));
        assert_eq!(envs[0].subject, "Sift Sync Test");
        assert_eq!(envs[0].labels, vec!["\\Inbox", "Café"]);
        assert_eq!(envs[1].gmail_thread_id, Some(888001));
        assert_eq!(envs[1].in_reply_to.as_deref(), Some("<m1@example.com>"));

        client.logout().await.unwrap();
        server.await.unwrap();
    }

    #[tokio::test]
    async fn raw_body_fetch_uses_peek_parses_multipart_and_enforces_size_cap() {
        let (client_io, server_io) = tokio::io::duplex(16 * 1024);

        let multipart_body = concat!(
            "From: Alice <alice@example.com>\r\n",
            "To: me@gmail.com\r\n",
            "Subject: Multipart Test\r\n",
            "MIME-Version: 1.0\r\n",
            "Content-Type: multipart/alternative; boundary=\"B1\"\r\n\r\n",
            "--B1\r\nContent-Type: text/plain\r\n\r\nHello text\r\n",
            "--B1\r\nContent-Type: text/html\r\n\r\n<p>Hello HTML</p>\r\n",
            "--B1--\r\n"
        );
        let oversized_len = MAX_RAW_MESSAGE_BYTES + 32;

        let server = tokio::spawn(async move {
            let (read_half, mut write_half) = tokio::io::split(server_io);
            let mut reader = BufReader::new(read_half);
            write_half
                .write_all(b"* OK Gimap ready\r\n")
                .await
                .unwrap();

            let mut line = String::new();
            let mut saw_peek = false;
            loop {
                line.clear();
                let n = reader.read_line(&mut line).await.unwrap();
                if n == 0 {
                    break;
                }
                let trimmed = line.trim_end();
                let mut parts = trimmed.splitn(2, ' ');
                let tag = parts.next().unwrap();
                let upper = parts.next().unwrap_or("").to_ascii_uppercase();

                if upper.starts_with("LOGIN ") {
                    write_half
                        .write_all(format!("{tag} OK authed\r\n").as_bytes())
                        .await
                        .unwrap();
                } else if upper.starts_with("CAPABILITY") {
                    write_half
                        .write_all(b"* CAPABILITY IMAP4rev1 X-GM-EXT-1\r\n")
                        .await
                        .unwrap();
                    write_half
                        .write_all(format!("{tag} OK Success\r\n").as_bytes())
                        .await
                        .unwrap();
                } else if upper.starts_with("UID FETCH ") {
                    assert!(
                        upper.contains("BODY.PEEK[]"),
                        "expected BODY.PEEK[], got: {trimmed}"
                    );
                    assert!(
                        !upper.contains(" BODY[]"),
                        "must never send non-PEEK BODY[]: {trimmed}"
                    );
                    saw_peek = true;

                    let f1 = format!(
                        "* 1 FETCH (UID 201 BODY[] {{{}}}\r\n{multipart_body})\r\n",
                        multipart_body.len()
                    );
                    write_half.write_all(f1.as_bytes()).await.unwrap();

                    // Send oversized message literal for UID 202 (no FLAGS / no \\Seen side effect)
                    let header = format!("* 2 FETCH (UID 202 BODY[] {{{oversized_len}}}\r\n");
                    write_half.write_all(header.as_bytes()).await.unwrap();
                    let chunk = vec![b'x'; 64 * 1024];
                    let mut remaining = oversized_len;
                    while remaining > 0 {
                        let step = remaining.min(chunk.len());
                        write_half.write_all(&chunk[..step]).await.unwrap();
                        remaining -= step;
                    }
                    write_half.write_all(b")\r\n").await.unwrap();
                    write_half
                        .write_all(format!("{tag} OK Success\r\n").as_bytes())
                        .await
                        .unwrap();
                } else if upper.starts_with("LOGOUT") {
                    write_half.write_all(b"* BYE\r\n").await.unwrap();
                    write_half
                        .write_all(format!("{tag} OK LOGOUT\r\n").as_bytes())
                        .await
                        .unwrap();
                    break;
                }
            }
            assert!(saw_peek);
        });

        let mut client = GmailImapClient::from_stream(
            client_io,
            "me@gmail.com",
            &SecretString::new("test-pw"),
        )
        .await
        .unwrap();

        let bodies = client.fetch_bodies_raw(&[201, 202]).await.unwrap();
        assert_eq!(bodies.len(), 1);
        assert_eq!(bodies[0].uid, 201);
        let parsed = crate::mime::parse_body(&bodies[0].raw).unwrap();
        assert_eq!(parsed.text.as_deref(), Some("Hello text"));
        assert!(parsed.html.as_deref().unwrap_or("").contains("Hello HTML"));

        client.logout().await.unwrap();
        server.await.unwrap();
    }
}
