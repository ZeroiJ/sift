//! Lazy body fetch orchestration: downloads MIME messages, sanitizes HTML, and persists bodies (§8).

use std::collections::HashSet;

use crate::error::MailCoreError;
use crate::imap::ImapBackend;
use crate::mime::parse_body;
use crate::store::MailStore;

const BODY_BATCH_SIZE: usize = 5;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BodyFetchReport {
    pub stored_uids: Vec<u32>,
    pub errors: Vec<(u32, String)>,
}

/// Lazily fetches, parses, sanitizes, and stores message bodies for `uids` in `raw_mailbox_name`.
pub async fn fetch_and_store_bodies<B: ImapBackend>(
    store: &mut MailStore,
    imap: &mut B,
    account_id: i64,
    mailbox_id: i64,
    raw_mailbox_name: &str,
    uids: &[u32],
) -> Result<BodyFetchReport, MailCoreError> {
    if uids.is_empty() {
        return Ok(BodyFetchReport::default());
    }

    let mut unique_uids = uids.to_vec();
    unique_uids.sort_unstable();
    unique_uids.dedup();

    imap.select_mailbox(raw_mailbox_name).await?;

    let mut report = BodyFetchReport::default();
    for chunk in unique_uids.chunks(BODY_BATCH_SIZE) {
        let fetched = imap.fetch_bodies_raw(chunk).await?;
        let mut received_uids = HashSet::with_capacity(fetched.len());

        for item in fetched {
            received_uids.insert(item.uid);
            match parse_body(&item.raw) {
                Ok(parsed) => {
                    store.update_message_body(
                        account_id,
                        mailbox_id,
                        item.uid,
                        parsed.text.as_deref(),
                        parsed.html.as_deref(),
                        parsed.has_attachments,
                    )?;
                    report.stored_uids.push(item.uid);
                }
                Err(err) => {
                    report.errors.push((item.uid, err.to_string()));
                }
            }
        }

        for &requested in chunk {
            if !received_uids.contains(&requested) {
                report.errors.push((
                    requested,
                    format!("message UID {requested} omitted or exceeded 8 MiB size limit"),
                ));
            }
        }
    }

    Ok(report)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::imap::BoxFuture;
    use crate::model::{
        DiscoveredMailbox, FetchedBody, FetchedEnvelope, MailboxRole, SelectedMailbox,
    };

    struct FakeBodyImap {
        bodies: HashMap<u32, Vec<u8>>,
        selected: Vec<String>,
    }

    impl ImapBackend for FakeBodyImap {
        fn discover_mailboxes(
            &mut self,
        ) -> BoxFuture<'_, Result<Vec<DiscoveredMailbox>, MailCoreError>> {
            Box::pin(async { Ok(Vec::new()) })
        }

        fn select_mailbox(
            &mut self,
            raw_name: &str,
        ) -> BoxFuture<'_, Result<SelectedMailbox, MailCoreError>> {
            self.selected.push(raw_name.to_string());
            Box::pin(async {
                Ok(SelectedMailbox {
                    uidvalidity: 1,
                    uidnext: 100,
                    exists: 2,
                })
            })
        }

        fn search_uids_since(
            &mut self,
            _days: u16,
        ) -> BoxFuture<'_, Result<Vec<u32>, MailCoreError>> {
            Box::pin(async { Ok(Vec::new()) })
        }

        fn search_uids_from(
            &mut self,
            _start_uid: u32,
        ) -> BoxFuture<'_, Result<Vec<u32>, MailCoreError>> {
            Box::pin(async { Ok(Vec::new()) })
        }

        fn fetch_envelopes_raw(
            &mut self,
            _uids: &[u32],
        ) -> BoxFuture<'_, Result<Vec<FetchedEnvelope>, MailCoreError>> {
            Box::pin(async { Ok(Vec::new()) })
        }

        fn fetch_bodies_raw(
            &mut self,
            uids: &[u32],
        ) -> BoxFuture<'_, Result<Vec<FetchedBody>, MailCoreError>> {
            let out = uids
                .iter()
                .filter_map(|u| {
                    self.bodies.get(u).map(|raw| FetchedBody {
                        uid: *u,
                        raw: raw.clone(),
                    })
                })
                .collect();
            Box::pin(async move { Ok(out) })
        }

        fn logout(&mut self) -> BoxFuture<'_, Result<(), MailCoreError>> {
            Box::pin(async { Ok(()) })
        }
    }

    #[tokio::test]
    async fn fetch_and_store_bodies_updates_sqlite_fts_and_reports_per_uid_errors() {
        let mut store = MailStore::open_in_memory().unwrap();
        let acc = store.upsert_account("me@gmail.com", None).unwrap();
        let mbs = store
            .upsert_mailboxes(
                acc.id,
                &[DiscoveredMailbox {
                    raw_name: "[Gmail]/All Mail".into(),
                    display_name: "[Gmail]/All Mail".into(),
                    delimiter: Some("/".into()),
                    role: MailboxRole::All,
                    selectable: true,
                }],
            )
            .unwrap();
        let mb_id = mbs[0].id;

        let mk = |uid: u32| FetchedEnvelope {
            uid,
            gmail_msg_id: Some(100 + uid as u64),
            gmail_thread_id: Some(900 + uid as u64),
            message_id: Some(format!("<{uid}@ex>")),
            in_reply_to: None,
            references_hdr: None,
            from_addr: Some("sender@example.com".into()),
            to_addrs: vec!["me@gmail.com".into()],
            cc_addrs: vec![],
            bcc_addrs: vec![],
            subject: format!("Subject {uid}"),
            sent_at: Some(1000 + uid as i64),
            internal_date: Some(1000 + uid as i64),
            flags: vec![],
            labels: vec!["\\Inbox".into()],
            rfc822_size: Some(500),
        };
        store
            .upsert_envelopes(acc.id, mb_id, &[mk(10), mk(11)])
            .unwrap();

        let html_email = concat!(
            "From: sender@example.com\r\nSubject: Subject 10\r\n",
            "Content-Type: text/html; charset=utf-8\r\n\r\n",
            "<script>bad()</script><p>OnlyInHtmlBodyToken</p><img src=\"https://cdn.example.com/a.png\">"
        );
        let mut bodies = HashMap::new();
        bodies.insert(10u32, html_email.as_bytes().to_vec());

        let mut imap = FakeBodyImap {
            bodies,
            selected: Vec::new(),
        };

        let report = fetch_and_store_bodies(
            &mut store,
            &mut imap,
            acc.id,
            mb_id,
            "[Gmail]/All Mail",
            &[10, 11],
        )
        .await
        .unwrap();

        assert_eq!(imap.selected, vec!["[Gmail]/All Mail"]);
        assert_eq!(report.stored_uids, vec![10]);
        assert_eq!(report.errors.len(), 1);
        assert_eq!(report.errors[0].0, 11);

        let hits = store
            .search_threads(acc.id, "OnlyInHtmlBodyToken", 10)
            .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].thread.subject, "Subject 10");

        let msgs = store.list_thread_messages(hits[0].thread.id).unwrap();
        assert!(msgs[0].body_fetched);
        assert!(
            msgs[0]
                .body_html
                .as_deref()
                .unwrap_or("")
                .contains("https://cdn.example.com/a.png")
        );
        assert!(!msgs[0].body_html.as_deref().unwrap_or("").contains("<script"));
    }
}
