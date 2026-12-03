//! Thread grouping logic (§8): primary `X-GM-THRID` with Subject/References fallback.

use std::collections::{BTreeMap, HashMap};

use crate::model::FetchedEnvelope;

/// Strips common reply/forward prefixes (`Re:`, `Fwd:`, `Fw:`, `Aw:`, `Sv:`) iteratively
/// and collapses extra whitespace so thread subjects group consistently.
pub fn normalize_subject(raw: &str) -> String {
    let mut s = raw.trim();
    loop {
        let lower = s.to_ascii_lowercase();
        let stripped = if let Some(rest) = strip_prefix_ci(s, &lower, "re:") {
            Some(rest)
        } else if let Some(rest) = strip_prefix_ci(s, &lower, "fwd:") {
            Some(rest)
        } else if let Some(rest) = strip_prefix_ci(s, &lower, "fw:") {
            Some(rest)
        } else if let Some(rest) = strip_prefix_ci(s, &lower, "aw:") {
            Some(rest)
        } else if let Some(rest) = strip_prefix_ci(s, &lower, "sv:") {
            Some(rest)
        } else {
            strip_bracket_re_prefix(s)
        };

        match stripped {
            Some(next) => s = next.trim_start(),
            None => break,
        }
    }
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn strip_prefix_ci<'a>(orig: &'a str, lower: &str, prefix: &str) -> Option<&'a str> {
    if lower.starts_with(prefix) {
        Some(&orig[prefix.len()..])
    } else {
        None
    }
}

/// Handles `Re[2]:` / `Re(3):` prefixes.
fn strip_bracket_re_prefix(orig: &str) -> Option<&str> {
    let lower = orig.to_ascii_lowercase();
    if !(lower.starts_with("re[") || lower.starts_with("re(")) {
        return None;
    }
    let colon = orig.find(':')?;
    let middle = &orig[3..colon];
    if middle
        .trim_end_matches([']', ')'])
        .chars()
        .all(|c| c.is_ascii_digit())
    {
        Some(&orig[colon + 1..])
    } else {
        None
    }
}

/// Extracts bracketed `<message-id>` tokens from `In-Reply-To` or `References` headers.
pub fn extract_message_ids(header: &str) -> Vec<String> {
    let mut ids = Vec::new();
    let mut rest = header;
    while let Some(open) = rest.find('<') {
        let after_open = &rest[open + 1..];
        let Some(close) = after_open.find('>') else {
            break;
        };
        let token = after_open[..close].trim();
        if !token.is_empty() {
            ids.push(format!("<{token}>"));
        }
        rest = &after_open[close + 1..];
    }
    if ids.is_empty() {
        let trimmed = header.trim();
        if !trimmed.is_empty() && trimmed.contains('@') {
            ids.push(format!("<{}>", trimmed.trim_matches(['<', '>'])));
        }
    }
    ids
}

/// Computes a deterministic fallback thread key when `X-GM-THRID` is unavailable.
pub fn fallback_thread_key(
    subject: &str,
    in_reply_to: Option<&str>,
    references_hdr: Option<&str>,
    message_id: Option<&str>,
) -> String {
    if let Some(refs) = references_hdr
        && let Some(root) = extract_message_ids(refs).into_iter().next()
    {
        return format!("ref:{root}");
    }
    if let Some(irt) = in_reply_to
        && let Some(parent) = extract_message_ids(irt).into_iter().next()
    {
        return format!("ref:{parent}");
    }
    let norm = normalize_subject(subject);
    if !norm.is_empty() {
        return format!("subj:{}", norm.to_ascii_lowercase());
    }
    if let Some(mid) = message_id {
        return format!("mid:{mid}");
    }
    "subj:(no-subject)".to_string()
}

/// Pure in-memory grouping helper used in unit tests and offline previews.
pub fn group_envelopes(envelopes: &[FetchedEnvelope]) -> Vec<Vec<&FetchedEnvelope>> {
    let mut by_key: BTreeMap<String, Vec<&FetchedEnvelope>> = BTreeMap::new();
    let mut msg_id_to_key: HashMap<String, String> = HashMap::new();

    for env in envelopes {
        let key = if let Some(thrid) = env.gmail_thread_id {
            format!("gm:{thrid}")
        } else {
            let mut matched = None;
            for hdr in [env.in_reply_to.as_deref(), env.references_hdr.as_deref()]
                .into_iter()
                .flatten()
            {
                for id in extract_message_ids(hdr) {
                    if let Some(existing) = msg_id_to_key.get(&id) {
                        matched = Some(existing.clone());
                        break;
                    }
                }
                if matched.is_some() {
                    break;
                }
            }
            matched.unwrap_or_else(|| {
                fallback_thread_key(
                    &env.subject,
                    env.in_reply_to.as_deref(),
                    env.references_hdr.as_deref(),
                    env.message_id.as_deref(),
                )
            })
        };

        if let Some(mid) = &env.message_id {
            for id in extract_message_ids(mid) {
                msg_id_to_key.entry(id).or_insert_with(|| key.clone());
            }
        }
        by_key.entry(key).or_default().push(env);
    }

    let mut groups: Vec<Vec<&FetchedEnvelope>> = by_key.into_values().collect();
    for g in &mut groups {
        g.sort_by_key(|e| e.internal_date.or(e.sent_at).unwrap_or(0));
    }
    groups.sort_by(|a, b| {
        let ts_a = a
            .last()
            .and_then(|e| e.internal_date.or(e.sent_at))
            .unwrap_or(0);
        let ts_b = b
            .last()
            .and_then(|e| e.internal_date.or(e.sent_at))
            .unwrap_or(0);
        ts_b.cmp(&ts_a)
    });
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_env(
        uid: u32,
        thrid: Option<u64>,
        msg_id: &str,
        irt: Option<&str>,
        refs: Option<&str>,
        subject: &str,
        ts: i64,
    ) -> FetchedEnvelope {
        FetchedEnvelope {
            uid,
            gmail_msg_id: None,
            gmail_thread_id: thrid,
            message_id: Some(msg_id.into()),
            in_reply_to: irt.map(str::to_string),
            references_hdr: refs.map(str::to_string),
            from_addr: Some("a@example.com".into()),
            to_addrs: vec![],
            cc_addrs: vec![],
            bcc_addrs: vec![],
            subject: subject.into(),
            sent_at: Some(ts),
            internal_date: Some(ts),
            flags: vec![],
            labels: vec![],
            rfc822_size: None,
        }
    }

    #[test]
    fn normalizes_prefixes_and_extracts_ids() {
        assert_eq!(normalize_subject("Re: Fwd: RE[2]:   Hello  World"), "Hello World");
        assert_eq!(
            extract_message_ids("<a@x.com> <b@y.com>"),
            vec!["<a@x.com>", "<b@y.com>"]
        );
    }

    #[test]
    fn groups_by_gmail_thread_id_and_references_fallback() {
        let envelopes = vec![
            mk_env(1, Some(500), "<1@ex>", None, None, "Design Doc", 10),
            mk_env(2, Some(500), "<2@ex>", Some("<1@ex>"), None, "Re: Design Doc", 20),
            mk_env(3, None, "<3@ex>", None, None, "Budget", 15),
            mk_env(4, None, "<4@ex>", Some("<3@ex>"), Some("<3@ex>"), "Re: Budget", 25),
        ];

        let groups = group_envelopes(&envelopes);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].len(), 2);
        assert_eq!(groups[0][0].uid, 3);
        assert_eq!(groups[0][1].uid, 4);
        assert_eq!(groups[1].len(), 2);
        assert_eq!(groups[1][0].uid, 1);
        assert_eq!(groups[1][1].uid, 2);
    }
}
