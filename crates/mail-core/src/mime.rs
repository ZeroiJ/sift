//! RFC 5322 header and MIME body parsing via `mail-parser` (§8, §10, §13, §14).

use mail_parser::{Mailbox, MessageParser, PartKind};
use scraper::{Html, Node};

use crate::error::MailCoreError;
use crate::sanitize::{SanitizePolicy, sanitize_html};

/// Maximum raw RFC 5322 message size accepted for body download and MIME parsing (8 MiB).
pub const MAX_RAW_MESSAGE_BYTES: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ParsedHeaders {
    pub message_id: Option<String>,
    pub in_reply_to: Option<String>,
    pub references_hdr: Option<String>,
    pub from_addr: Option<String>,
    pub to_addrs: Vec<String>,
    pub cc_addrs: Vec<String>,
    pub bcc_addrs: Vec<String>,
    pub subject: Option<String>,
    pub sent_at: Option<i64>,
}

/// Sanitized text/HTML body content extracted from a raw RFC 5322 message.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ParsedBody {
    pub text: Option<String>,
    pub html: Option<String>,
    pub has_attachments: bool,
}

/// Parses `BODY.PEEK[HEADER.FIELDS (...)]` bytes using `mail-parser`.
pub fn parse_headers(raw_headers: &[u8]) -> ParsedHeaders {
    let mut buf = Vec::with_capacity(raw_headers.len() + 4);
    buf.extend_from_slice(raw_headers);
    if !buf.ends_with(b"\r\n\r\n") && !buf.ends_with(b"\n\n") {
        buf.extend_from_slice(b"\r\n\r\n");
    }

    let Some(msg) = MessageParser::default().parse(&buf) else {
        return ParsedHeaders::default();
    };

    ParsedHeaders {
        message_id: msg.message_id().map(format_msg_id),
        in_reply_to: msg.in_reply_to().map(|list| join_msg_ids(list.iter())),
        references_hdr: msg.references().map(|list| join_msg_ids(list.iter())),
        from_addr: msg
            .from()
            .and_then(|al| al.first())
            .map(|mb| format_mp_mailbox(&mb)),
        to_addrs: format_addr_list(msg.to()),
        cc_addrs: format_addr_list(msg.cc()),
        bcc_addrs: format_addr_list(msg.bcc()),
        subject: msg.subject().map(|s| s.trim().to_string()),
        sent_at: msg.date().map(|d| d.to_timestamp()),
    }
}

/// Parses a full raw RFC 5322 message, sanitizing HTML with remote image URLs preserved
/// (reader applies the default-block policy at render time) and deriving plain text for FTS.
pub fn parse_body(raw: &[u8]) -> Result<ParsedBody, MailCoreError> {
    if raw.len() > MAX_RAW_MESSAGE_BYTES {
        return Err(MailCoreError::MessageTooLarge {
            uid: 0,
            actual: raw.len(),
            limit: MAX_RAW_MESSAGE_BYTES,
        });
    }

    let msg = MessageParser::default()
        .parse(raw)
        .ok_or_else(|| MailCoreError::Mime("failed to parse raw MIME message".into()))?;

    let has_attachments = msg.has_attachments();
    let has_real_html = msg.html_body().any(|p| matches!(p.kind(), PartKind::Html));
    let has_real_text = msg.text_body().any(|p| matches!(p.kind(), PartKind::Text));

    let sanitized_html = if has_real_html {
        if let Some(raw_html) = msg.body_html(0) {
            let cleaned = sanitize_html(
                &raw_html,
                &SanitizePolicy {
                    allow_remote_images: true,
                    allowed_cids: None,
                },
            )?;
            if cleaned.html.trim().is_empty() {
                None
            } else {
                Some(cleaned.html)
            }
        } else {
            None
        }
    } else {
        None
    };

    let explicit_text = if has_real_text {
        msg.body_text(0)
            .map(|t| t.into_owned())
            .filter(|t| !t.trim().is_empty())
    } else {
        None
    };

    let text = match (explicit_text, &sanitized_html) {
        (Some(t), _) => Some(t),
        (None, Some(html)) => {
            let extracted = html_to_plain_text(html);
            if extracted.is_empty() {
                None
            } else {
                Some(extracted)
            }
        }
        (None, None) => msg
            .body_text(0)
            .map(|t| t.into_owned())
            .filter(|t| !t.trim().is_empty()),
    };

    Ok(ParsedBody {
        text,
        html: sanitized_html,
        has_attachments,
    })
}

/// Extracts searchable plain text from already-sanitized HTML while separating block boundaries.
pub fn html_to_plain_text(sanitized_html: &str) -> String {
    let doc = Html::parse_fragment(sanitized_html);
    let mut out = String::new();
    collect_plain_text(doc.root_element(), &mut out);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn collect_plain_text(node: scraper::ElementRef<'_>, out: &mut String) {
    let tag = node.value().name();
    let is_block = matches!(
        tag,
        "p" | "div"
            | "br"
            | "li"
            | "tr"
            | "td"
            | "th"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "blockquote"
            | "pre"
            | "hr"
            | "section"
            | "article"
    );

    if is_block && !out.ends_with([' ', '\n']) && !out.is_empty() {
        out.push(' ');
    }

    for child in node.children() {
        match child.value() {
            Node::Text(text) => {
                out.push_str(text);
            }
            Node::Element(_) => {
                if let Some(el) = scraper::ElementRef::wrap(child) {
                    collect_plain_text(el, out);
                }
            }
            _ => {}
        }
    }

    if is_block && !out.ends_with([' ', '\n']) && !out.is_empty() {
        out.push(' ');
    }
}

fn format_msg_id(id: &str) -> String {
    let trimmed = id.trim().trim_matches(['<', '>']);
    format!("<{trimmed}>")
}

fn join_msg_ids<'a>(list: impl Iterator<Item = &'a str>) -> String {
    list.map(format_msg_id).collect::<Vec<_>>().join(" ")
}

fn format_addr_list(list: Option<mail_parser::AddressList<'_>>) -> Vec<String> {
    let Some(addrs) = list else {
        return Vec::new();
    };
    addrs.mailboxes().map(|mb| format_mp_mailbox(&mb)).collect()
}

fn format_mp_mailbox(addr: &Mailbox<'_>) -> String {
    let email = addr.address().unwrap_or("").trim();
    match addr.name() {
        Some(name) if !name.trim().is_empty() && !email.is_empty() => {
            format!("{} <{email}>", name.trim())
        }
        Some(name) if !name.trim().is_empty() => name.trim().to_string(),
        _ => email.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rfc2047_and_threading_headers() {
        let raw = concat!(
            "From: =?UTF-8?B?QWxpY2UgVMOkc3Q=?= <alice@example.com>\r\n",
            "To: bob@example.com\r\n",
            "Subject: =?UTF-8?Q?Caf=C3=A9_Update?=\r\n",
            "Message-ID: <root-1@example.com>\r\n",
            "In-Reply-To: <parent-0@example.com>\r\n",
            "References: <ancestor@example.com> <parent-0@example.com>\r\n",
            "Date: Wed, 02 Dec 2026 12:00:00 +0000\r\n",
        );

        let hdrs = parse_headers(raw.as_bytes());
        assert_eq!(hdrs.subject.as_deref(), Some("Café Update"));
        assert_eq!(
            hdrs.from_addr.as_deref(),
            Some("Alice Täst <alice@example.com>")
        );
        assert_eq!(hdrs.to_addrs, vec!["bob@example.com"]);
        assert_eq!(hdrs.message_id.as_deref(), Some("<root-1@example.com>"));
        assert_eq!(hdrs.in_reply_to.as_deref(), Some("<parent-0@example.com>"));
        assert_eq!(
            hdrs.references_hdr.as_deref(),
            Some("<ancestor@example.com> <parent-0@example.com>")
        );
        assert!(hdrs.sent_at.is_some());
    }

    #[test]
    fn parse_body_handles_text_only_message_without_synthetic_html() {
        let raw = concat!(
            "From: alice@example.com\r\n",
            "To: bob@example.com\r\n",
            "Subject: Plain\r\n",
            "Content-Type: text/plain; charset=utf-8\r\n\r\n",
            "Hello plain text body.\r\n"
        );
        let parsed = parse_body(raw.as_bytes()).unwrap();
        assert_eq!(parsed.text.as_deref(), Some("Hello plain text body.\r\n"));
        assert!(parsed.html.is_none());
        assert!(!parsed.has_attachments);
    }

    #[test]
    fn parse_body_handles_html_only_with_fts_fallback_and_strips_hostile_markup() {
        let raw = concat!(
            "From: newsletter@example.com\r\n",
            "Subject: Dispatch\r\n",
            "Content-Type: text/html; charset=utf-8\r\n\r\n",
            "<html><body><script>evil()</script>",
            "<p onclick=\"hack()\">Read <a href=\"javascript:alert(1)\">bad</a> ",
            "or <a href=\"file:///etc/passwd\">local</a> or ",
            "<a href=\"https://example.com/ok\">docs</a>.</p>",
            "<img src=\"https://cdn.example.com/hero.png\" alt=\"Hero\" onerror=\"boom()\">",
            "<p>SearchableNeedle</p></body></html>"
        );
        let parsed = parse_body(raw.as_bytes()).unwrap();
        let html = parsed.html.expect("sanitized html");
        assert!(!html.contains("<script"));
        assert!(!html.contains("onclick"));
        assert!(!html.contains("onerror"));
        assert!(!html.contains("javascript:"));
        assert!(!html.contains("file://"));
        assert!(html.contains("https://cdn.example.com/hero.png"));
        assert!(html.contains("https://example.com/ok"));
        let text = parsed.text.expect("plain fallback");
        assert!(text.contains("SearchableNeedle"));
        assert!(!text.contains("evil()"));
        assert!(!parsed.has_attachments);
    }

    #[test]
    fn parse_body_handles_multipart_text_html_and_detects_attachment() {
        let raw = concat!(
            "From: sender@example.com\r\n",
            "Subject: Report\r\n",
            "MIME-Version: 1.0\r\n",
            "Content-Type: multipart/mixed; boundary=\"MIX\"\r\n\r\n",
            "--MIX\r\n",
            "Content-Type: multipart/alternative; boundary=\"ALT\"\r\n\r\n",
            "--ALT\r\n",
            "Content-Type: text/plain; charset=utf-8\r\n\r\n",
            "Plain summary\r\n",
            "--ALT\r\n",
            "Content-Type: text/html; charset=utf-8\r\n\r\n",
            "<p><b>HTML</b> summary</p>\r\n",
            "--ALT--\r\n",
            "--MIX\r\n",
            "Content-Type: application/pdf; name=\"q3.pdf\"\r\n",
            "Content-Disposition: attachment; filename=\"q3.pdf\"\r\n",
            "Content-Transfer-Encoding: base64\r\n\r\n",
            "JVBERi0xLjQK\r\n",
            "--MIX--\r\n"
        );
        let parsed = parse_body(raw.as_bytes()).unwrap();
        assert!(parsed.text.as_deref().unwrap_or("").contains("Plain summary"));
        assert!(parsed.html.as_deref().unwrap_or("").contains("HTML"));
        assert!(parsed.has_attachments);
    }
}
