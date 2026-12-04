//! Sync orchestration: mailbox discovery, initial window sync, and incremental updates (§8).

use std::collections::HashSet;
use std::time::Duration;

use crate::error::MailCoreError;
use crate::imap::ImapBackend;
use crate::model::{MailboxRole, SyncProgress, SyncReport, SyncWindowDays};
use crate::store::MailStore;

const ENVELOPE_BATCH_SIZE: usize = 100;
const MAX_FETCH_RETRIES: u32 = 3;

macro_rules! retry_imap {
    ($op:expr) => {{
        let mut attempt = 0u32;
        loop {
            match $op.await {
                Ok(val) => break Ok(val),
                Err(err) if is_retryable(&err) && attempt < MAX_FETCH_RETRIES => {
                    tokio::time::sleep(backoff_delay(attempt)).await;
                    attempt += 1;
                }
                Err(err) => break Err(err),
            }
        }
    }};
}

/// Runs a full or incremental sync for `email` using `imap` and persists results in `store`.
pub async fn sync_account<B: ImapBackend>(
    store: &mut MailStore,
    imap: &mut B,
    email: &str,
    window: SyncWindowDays,
    mut on_progress: impl FnMut(SyncProgress),
) -> Result<SyncReport, MailCoreError> {
    let account = store.upsert_account(email, None)?;
    let discovered = retry_imap!(imap.discover_mailboxes())?;
    let mailboxes_discovered = discovered.len();
    let stored_mailboxes = store.upsert_mailboxes(account.id, &discovered)?;

    let primary_mb = stored_mailboxes
        .iter()
        .find(|m| m.role == MailboxRole::All)
        .or_else(|| stored_mailboxes.iter().find(|m| m.role == MailboxRole::Inbox))
        .cloned()
        .ok_or_else(|| MailCoreError::MailboxNotFound("no INBOX or All Mail mailbox".into()))?;

    let raw_select_name = primary_mb.raw_name.as_str();

    let selected = retry_imap!(imap.select_mailbox(raw_select_name))?;
    let prev_state = store.get_sync_state(account.id, primary_mb.id)?;

    let mut uidvalidity_reset = false;
    let last_uid = match prev_state {
        Some((Some(prev_uv), _prev_last_uid)) if prev_uv != selected.uidvalidity => {
            store.reset_mailbox_sync_state(account.id, primary_mb.id, selected.uidvalidity)?;
            uidvalidity_reset = true;
            None
        }
        Some((_, prev_last_uid)) => prev_last_uid,
        None => None,
    };

    let target_uids = match last_uid {
        None => retry_imap!(imap.search_uids_since(window.0))?,
        Some(prev) => {
            if selected.uidnext > prev + 1 {
                retry_imap!(imap.search_uids_from(prev + 1))?
            } else {
                Vec::new()
            }
        }
    };

    let total = target_uids.len();
    let mut fetched_count = 0usize;
    let mut max_uid = last_uid;
    let mut touched_threads = HashSet::new();

    for chunk in target_uids.chunks(ENVELOPE_BATCH_SIZE) {
        let envelopes = retry_imap!(imap.fetch_envelopes_raw(chunk))?;
        for env in &envelopes {
            max_uid = Some(max_uid.map_or(env.uid, |cur| cur.max(env.uid)));
        }
        let threads = store.upsert_envelopes(account.id, primary_mb.id, &envelopes)?;
        touched_threads.extend(threads);
        fetched_count += envelopes.len();
        on_progress(SyncProgress {
            mailbox: primary_mb.name.clone(),
            fetched: fetched_count,
            total_estimated: total,
        });
    }

    store.update_mailbox_sync_progress(
        account.id,
        primary_mb.id,
        selected.uidvalidity,
        selected.uidnext,
        max_uid,
    )?;

    Ok(SyncReport {
        account_id: account.id,
        mailbox: primary_mb.name,
        mailboxes_discovered,
        messages_synced: fetched_count,
        threads_updated: touched_threads.len(),
        uidvalidity_reset,
    })
}

fn is_retryable(err: &MailCoreError) -> bool {
    matches!(err, MailCoreError::Network(_) | MailCoreError::Imap(_))
}

/// Computes bounded exponential backoff delay for transient IMAP/network retries (§8).
pub fn backoff_delay(attempt: u32) -> Duration {
    let secs = 1u64.checked_shl(attempt.min(5)).unwrap_or(32).min(30);
    Duration::from_secs(secs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::imap::BoxFuture;
    use crate::model::{DiscoveredMailbox, FetchedBody, FetchedEnvelope, SelectedMailbox};

    struct MockImap {
        uidvalidity: u32,
        uidnext: u32,
        envelopes: Vec<FetchedEnvelope>,
    }

    impl ImapBackend for MockImap {
        fn discover_mailboxes(
            &mut self,
        ) -> BoxFuture<'_, Result<Vec<DiscoveredMailbox>, MailCoreError>> {
            Box::pin(async {
                Ok(vec![
                    DiscoveredMailbox {
                        raw_name: "INBOX".into(),
                        display_name: "INBOX".into(),
                        delimiter: Some("/".into()),
                        role: MailboxRole::Inbox,
                        selectable: true,
                    },
                    DiscoveredMailbox {
                        raw_name: "[Gmail]/All Mail".into(),
                        display_name: "[Gmail]/All Mail".into(),
                        delimiter: Some("/".into()),
                        role: MailboxRole::All,
                        selectable: true,
                    },
                ])
            })
        }

        fn select_mailbox(
            &mut self,
            _raw_name: &str,
        ) -> BoxFuture<'_, Result<SelectedMailbox, MailCoreError>> {
            let uv = self.uidvalidity;
            let un = self.uidnext;
            let exists = self.envelopes.len() as u32;
            Box::pin(async move {
                Ok(SelectedMailbox {
                    uidvalidity: uv,
                    uidnext: un,
                    exists,
                })
            })
        }

        fn search_uids_since(
            &mut self,
            _days: u16,
        ) -> BoxFuture<'_, Result<Vec<u32>, MailCoreError>> {
            let uids = self.envelopes.iter().map(|e| e.uid).collect();
            Box::pin(async move { Ok(uids) })
        }

        fn search_uids_from(
            &mut self,
            start_uid: u32,
        ) -> BoxFuture<'_, Result<Vec<u32>, MailCoreError>> {
            let uids = self
                .envelopes
                .iter()
                .filter(|e| e.uid >= start_uid)
                .map(|e| e.uid)
                .collect();
            Box::pin(async move { Ok(uids) })
        }

        fn fetch_envelopes_raw(
            &mut self,
            uids: &[u32],
        ) -> BoxFuture<'_, Result<Vec<FetchedEnvelope>, MailCoreError>> {
            let out = self
                .envelopes
                .iter()
                .filter(|e| uids.contains(&e.uid))
                .cloned()
                .collect();
            Box::pin(async move { Ok(out) })
        }

        fn fetch_bodies_raw(
            &mut self,
            _uids: &[u32],
        ) -> BoxFuture<'_, Result<Vec<FetchedBody>, MailCoreError>> {
            Box::pin(async { Ok(Vec::new()) })
        }

        fn logout(&mut self) -> BoxFuture<'_, Result<(), MailCoreError>> {
            Box::pin(async { Ok(()) })
        }
    }

    fn mk_env(uid: u32, thrid: u64, subj: &str, from: &str, ts: i64) -> FetchedEnvelope {
        FetchedEnvelope {
            uid,
            gmail_msg_id: Some(uid as u64 + 5000),
            gmail_thread_id: Some(thrid),
            message_id: Some(format!("<{uid}@mock>")),
            in_reply_to: None,
            references_hdr: None,
            from_addr: Some(from.into()),
            to_addrs: vec!["me@gmail.com".into()],
            cc_addrs: vec![],
            bcc_addrs: vec![],
            subject: subj.into(),
            sent_at: Some(ts),
            internal_date: Some(ts),
            flags: vec![],
            labels: vec!["\\Inbox".into()],
            rfc822_size: Some(256),
        }
    }

    #[tokio::test]
    async fn initial_and_incremental_sync_and_uidvalidity_reset_work() {
        let mut store = MailStore::open_in_memory().unwrap();
        let mut imap = MockImap {
            uidvalidity: 1,
            uidnext: 12,
            envelopes: vec![
                mk_env(10, 42, "Sprint 1", "alice@acme.io", 1000),
                mk_env(11, 42, "Re: Sprint 1", "bob@acme.io", 2000),
            ],
        };

        let mut updates = Vec::new();
        let report1 = sync_account(
            &mut store,
            &mut imap,
            "me@gmail.com",
            SyncWindowDays(90),
            |p| updates.push(p),
        )
        .await
        .unwrap();

        assert_eq!(report1.messages_synced, 2);
        assert_eq!(report1.threads_updated, 1);
        assert!(!report1.uidvalidity_reset);
        assert_eq!(updates.last().unwrap().fetched, 2);

        // Incremental sync picks up UID 12 only
        imap.uidnext = 13;
        imap.envelopes
            .push(mk_env(12, 99, "Invoice #104", "billing@vendor.io", 3000));
        let report2 = sync_account(
            &mut store,
            &mut imap,
            "me@gmail.com",
            SyncWindowDays(90),
            |_| {},
        )
        .await
        .unwrap();
        assert_eq!(report2.messages_synced, 1);

        let threads = store.list_threads(report2.account_id, 20, 0).unwrap();
        assert_eq!(threads.len(), 2);
        assert_eq!(threads[0].thread.subject, "Invoice #104");
        assert_eq!(threads[1].message_count, 2);

        // UIDVALIDITY change invalidates old mailbox messages and resyncs
        imap.uidvalidity = 2;
        imap.uidnext = 2;
        imap.envelopes = vec![mk_env(1, 500, "Fresh Mailbox", "hi@example.com", 4000)];
        let report3 = sync_account(
            &mut store,
            &mut imap,
            "me@gmail.com",
            SyncWindowDays(90),
            |_| {},
        )
        .await
        .unwrap();
        assert!(report3.uidvalidity_reset);
        let threads_after = store.list_threads(report3.account_id, 20, 0).unwrap();
        assert_eq!(threads_after.len(), 1);
        assert_eq!(threads_after[0].thread.subject, "Fresh Mailbox");
    }
}
