//! RFC 5322 header parsing via `mail-parser` (§8, §14).

use mail_parser::{Mailbox, MessageParser};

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
        assert_eq!(hdrs.from_addr.as_deref(), Some("Alice Täst <alice@example.com>"));
        assert_eq!(hdrs.to_addrs, vec!["bob@example.com"]);
        assert_eq!(hdrs.message_id.as_deref(), Some("<root-1@example.com>"));
        assert_eq!(hdrs.in_reply_to.as_deref(), Some("<parent-0@example.com>"));
        assert_eq!(
            hdrs.references_hdr.as_deref(),
            Some("<ancestor@example.com> <parent-0@example.com>")
        );
        assert!(hdrs.sent_at.is_some());
    }
}
