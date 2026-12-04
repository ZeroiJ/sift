use std::fmt;
use std::path::Path;

use mail_core::body::fetch_and_store_bodies;
use mail_core::error::MailCoreError;
use mail_core::imap::{GmailImapClient, ImapBackend, SecretString, TlsImapStream};
use mail_core::model::{
    Account, Message, SyncReport, SyncWindowDays, ThreadFilter, ThreadSummary,
};
use mail_core::store::{MailStore, UnfetchedMessageLoc};
use mail_core::sync::sync_account;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SidebarCounts {
    pub inbox: usize,
    pub unread: usize,
    pub starred: usize,
    pub sent: usize,
    pub drafts: usize,
    pub all_mail: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncStatus {
    Idle,
    Syncing { fetched: usize, total: usize },
    Offline { reason: String },
    Error(String),
}

#[derive(Clone)]
pub struct Credentials {
    pub email: String,
    pub password: SecretString,
}

impl fmt::Debug for Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Credentials")
            .field("email", &self.email)
            .field("password", &"[REDACTED]")
            .finish()
    }
}

pub fn credentials_from_env() -> Option<Credentials> {
    let email = std::env::var("GMAIL_USER").ok()?;
    let pw = std::env::var("GMAIL_APP_PASSWORD").ok()?;
    let email = email.trim().to_string();
    if email.is_empty() || pw.trim().is_empty() {
        return None;
    }
    Some(Credentials {
        email,
        password: SecretString::new(pw),
    })
}

pub fn redact_credentials(text: &str, creds: Option<&Credentials>) -> String {
    let Some(c) = creds else {
        return text.to_string();
    };
    let raw = c.password.expose();
    if raw.is_empty() {
        text.to_string()
    } else {
        text.replace(raw, "[REDACTED]")
    }
}

#[derive(Debug, Clone)]
pub enum DbCommand {
    LoadSnapshot {
        req_gen: u64,
        filter: ThreadFilter,
        limit: usize,
    },
    LoadThread {
        req_gen: u64,
        thread_id: i64,
    },
    Search {
        req_gen: u64,
        query: String,
        limit: usize,
    },
    RefreshCounts,
}

#[derive(Debug, Clone)]
pub enum NetCommand {
    Sync {
        days: SyncWindowDays,
    },
    FetchBodies {
        thread_id: i64,
        mailbox_id: i64,
        raw_name: String,
        message_uids: Vec<(i64, u32)>,
    },
}

#[derive(Debug, Clone)]
pub enum AppEvent {
    ListLoaded {
        req_gen: u64,
        account: Option<Account>,
        filter: ThreadFilter,
        threads: Vec<ThreadSummary>,
        counts: SidebarCounts,
        labels: Vec<(String, usize)>,
    },
    ThreadLoaded {
        req_gen: u64,
        thread_id: i64,
        messages: Vec<Message>,
        unfetched: Vec<UnfetchedMessageLoc>,
    },
    SearchLoaded {
        req_gen: u64,
        query: String,
        threads: Vec<ThreadSummary>,
    },
    CountsLoaded {
        account: Option<Account>,
        counts: SidebarCounts,
        labels: Vec<(String, usize)>,
    },
    BodiesStored {
        thread_id: i64,
        stored_message_ids: Vec<i64>,
        failed_message_ids: Vec<(i64, String)>,
    },
    SyncProgress {
        fetched: usize,
        total: usize,
    },
    SyncFinished {
        report: SyncReport,
    },
    SyncOffline {
        reason: String,
    },
    SyncFailed {
        error: String,
    },
    DbError(String),
    NetError {
        thread_id: Option<i64>,
        message_ids: Vec<i64>,
        error: String,
    },
}

pub struct WorkerHandles {
    pub db_tx: UnboundedSender<DbCommand>,
    pub net_tx: UnboundedSender<NetCommand>,
    pub has_credentials: bool,
}

impl WorkerHandles {
    pub fn send_db(&self, cmd: DbCommand) {
        let _ = self.db_tx.send(cmd);
    }

    pub fn send_net(&self, cmd: NetCommand) {
        let _ = self.net_tx.send(cmd);
    }

    #[cfg(test)]
    pub fn for_test(
        has_credentials: bool,
    ) -> (
        Self,
        UnboundedReceiver<DbCommand>,
        UnboundedReceiver<NetCommand>,
    ) {
        let (db_tx, db_rx) = unbounded_channel();
        let (net_tx, net_rx) = unbounded_channel();
        (
            Self {
                db_tx,
                net_tx,
                has_credentials,
            },
            db_rx,
            net_rx,
        )
    }
}

/// Opens both SQLite stores sequentially (running migrations before spawning threads)
/// and launches dedicated DB-query and network-IMAP worker threads.
pub fn spawn_workers(
    db_path: &Path,
    creds: Option<Credentials>,
) -> anyhow::Result<(WorkerHandles, UnboundedReceiver<AppEvent>)> {
    let reader_store = MailStore::open_file(db_path)?;
    let writer_store = MailStore::open_file(db_path)?;

    let (db_tx, db_rx) = unbounded_channel();
    let (net_tx, net_rx) = unbounded_channel();
    let (event_tx, event_rx) = unbounded_channel();

    let db_events = event_tx.clone();
    std::thread::Builder::new()
        .name("sift-db".into())
        .spawn(move || run_db_worker(reader_store, db_rx, db_events))?;

    let has_credentials = creds.is_some();
    std::thread::Builder::new()
        .name("sift-net".into())
        .spawn(move || run_net_worker(writer_store, creds, net_rx, event_tx))?;

    Ok((
        WorkerHandles {
            db_tx,
            net_tx,
            has_credentials,
        },
        event_rx,
    ))
}

fn run_db_worker(
    store: MailStore,
    mut rx: UnboundedReceiver<DbCommand>,
    events: UnboundedSender<AppEvent>,
) {
    while let Some(cmd) = rx.blocking_recv() {
        if let Err(err) = handle_db_cmd(&store, cmd, &events) {
            let _ = events.send(AppEvent::DbError(err.to_string()));
        }
    }
}

fn handle_db_cmd(
    store: &MailStore,
    cmd: DbCommand,
    events: &UnboundedSender<AppEvent>,
) -> Result<(), MailCoreError> {
    match cmd {
        DbCommand::LoadSnapshot {
            req_gen,
            filter,
            limit,
        } => {
            let account = store.first_account()?;
            let (threads, counts, labels) = if let Some(acc) = &account {
                let threads = store.list_threads_filtered(acc.id, &filter, limit, 0)?;
                let counts = load_counts(store, acc.id)?;
                let labels = store.list_user_labels(acc.id)?;
                (threads, counts, labels)
            } else {
                (Vec::new(), SidebarCounts::default(), Vec::new())
            };
            let _ = events.send(AppEvent::ListLoaded {
                req_gen,
                account,
                filter,
                threads,
                counts,
                labels,
            });
        }
        DbCommand::LoadThread { req_gen, thread_id } => {
            let messages = store.list_thread_messages(thread_id)?;
            let unfetched = store.list_thread_unfetched(thread_id)?;
            let _ = events.send(AppEvent::ThreadLoaded {
                req_gen,
                thread_id,
                messages,
                unfetched,
            });
        }
        DbCommand::Search {
            req_gen,
            query,
            limit,
        } => {
            let threads = if let Some(acc) = store.first_account()? {
                store.search_threads(acc.id, &query, limit)?
            } else {
                Vec::new()
            };
            let _ = events.send(AppEvent::SearchLoaded {
                req_gen,
                query,
                threads,
            });
        }
        DbCommand::RefreshCounts => {
            let account = store.first_account()?;
            let (counts, labels) = if let Some(acc) = &account {
                (load_counts(store, acc.id)?, store.list_user_labels(acc.id)?)
            } else {
                (SidebarCounts::default(), Vec::new())
            };
            let _ = events.send(AppEvent::CountsLoaded {
                account,
                counts,
                labels,
            });
        }
    }
    Ok(())
}

fn load_counts(store: &MailStore, account_id: i64) -> Result<SidebarCounts, MailCoreError> {
    Ok(SidebarCounts {
        inbox: store.count_threads(account_id, &ThreadFilter::Inbox)?,
        unread: store.count_threads(account_id, &ThreadFilter::Unread)?,
        starred: store.count_threads(account_id, &ThreadFilter::Starred)?,
        sent: store.count_threads(account_id, &ThreadFilter::Sent)?,
        drafts: store.count_threads(account_id, &ThreadFilter::Drafts)?,
        all_mail: store.count_threads(account_id, &ThreadFilter::AllMail)?,
    })
}

fn run_net_worker(
    mut writer_store: MailStore,
    creds: Option<Credentials>,
    mut rx: UnboundedReceiver<NetCommand>,
    events: UnboundedSender<AppEvent>,
) {
    let Ok(rt) = tokio::runtime::Runtime::new() else {
        let _ = events.send(AppEvent::NetError {
            thread_id: None,
            message_ids: Vec::new(),
            error: "failed to start Tokio network runtime".into(),
        });
        return;
    };

    rt.block_on(async move {
        let mut client: Option<GmailImapClient<TlsImapStream>> = None;
        while let Some(cmd) = rx.recv().await {
            handle_net_cmd(&mut writer_store, &mut client, creds.as_ref(), cmd, &events).await;
        }
        if let Some(mut c) = client.take() {
            let _ = c.logout().await;
        }
    });
}

async fn ensure_connected<'a>(
    slot: &'a mut Option<GmailImapClient<TlsImapStream>>,
    creds: &Credentials,
) -> Result<&'a mut GmailImapClient<TlsImapStream>, MailCoreError> {
    if slot.is_none() {
        let conn = GmailImapClient::connect_gmail(&creds.email, &creds.password).await?;
        *slot = Some(conn);
    }
    Ok(slot.as_mut().expect("client just connected"))
}

async fn handle_net_cmd(
    store: &mut MailStore,
    client_slot: &mut Option<GmailImapClient<TlsImapStream>>,
    creds: Option<&Credentials>,
    cmd: NetCommand,
    events: &UnboundedSender<AppEvent>,
) {
    match cmd {
        NetCommand::Sync { days } => {
            let Some(creds) = creds else {
                let _ = events.send(AppEvent::SyncOffline {
                    reason: "Offline · Set GMAIL_USER & GMAIL_APP_PASSWORD for live sync".into(),
                });
                return;
            };

            let client = match ensure_connected(client_slot, creds).await {
                Ok(c) => c,
                Err(err) => {
                    *client_slot = None;
                    let safe = redact_credentials(&err.to_string(), Some(creds));
                    if matches!(err, MailCoreError::Network(_)) {
                        let _ = events.send(AppEvent::SyncOffline { reason: safe });
                    } else {
                        let _ = events.send(AppEvent::SyncFailed { error: safe });
                    }
                    return;
                }
            };

            let res = sync_account(store, client, &creds.email, days, |p| {
                let _ = events.send(AppEvent::SyncProgress {
                    fetched: p.fetched,
                    total: p.total_estimated,
                });
            })
            .await;

            match res {
                Ok(report) => {
                    let _ = events.send(AppEvent::SyncFinished { report });
                }
                Err(err) => {
                    *client_slot = None;
                    let safe = redact_credentials(&err.to_string(), Some(creds));
                    if matches!(err, MailCoreError::Network(_)) {
                        let _ = events.send(AppEvent::SyncOffline { reason: safe });
                    } else {
                        let _ = events.send(AppEvent::SyncFailed { error: safe });
                    }
                }
            }
        }
        NetCommand::FetchBodies {
            thread_id,
            mailbox_id,
            raw_name,
            message_uids,
        } => {
            let msg_ids: Vec<i64> = message_uids.iter().map(|(id, _)| *id).collect();
            let uids: Vec<u32> = message_uids.iter().map(|(_, uid)| *uid).collect();

            let Some(creds) = creds else {
                let _ = events.send(AppEvent::NetError {
                    thread_id: Some(thread_id),
                    message_ids: msg_ids,
                    error: "Offline · Connect Gmail credentials to download uncached message body."
                        .into(),
                });
                return;
            };

            let account_id = match store.upsert_account(&creds.email, None) {
                Ok(acc) => acc.id,
                Err(err) => {
                    let safe = redact_credentials(&err.to_string(), Some(creds));
                    let _ = events.send(AppEvent::NetError {
                        thread_id: Some(thread_id),
                        message_ids: msg_ids,
                        error: safe,
                    });
                    return;
                }
            };

            let client = match ensure_connected(client_slot, creds).await {
                Ok(c) => c,
                Err(err) => {
                    *client_slot = None;
                    let safe = redact_credentials(&err.to_string(), Some(creds));
                    if matches!(err, MailCoreError::Network(_)) {
                        let _ = events.send(AppEvent::SyncOffline {
                            reason: safe.clone(),
                        });
                    }
                    let _ = events.send(AppEvent::NetError {
                        thread_id: Some(thread_id),
                        message_ids: msg_ids,
                        error: safe,
                    });
                    return;
                }
            };

            match fetch_and_store_bodies(store, client, account_id, mailbox_id, &raw_name, &uids)
                .await
            {
                Ok(report) => {
                    let stored_ids: Vec<i64> = report
                        .stored_uids
                        .iter()
                        .filter_map(|uid| {
                            message_uids
                                .iter()
                                .find(|(_, u)| u == uid)
                                .map(|(id, _)| *id)
                        })
                        .collect();
                    let failed_ids: Vec<(i64, String)> = report
                        .errors
                        .into_iter()
                        .filter_map(|(uid, msg)| {
                            message_uids
                                .iter()
                                .find(|(_, u)| *u == uid)
                                .map(|(id, _)| (*id, redact_credentials(&msg, Some(creds))))
                        })
                        .collect();
                    let _ = events.send(AppEvent::BodiesStored {
                        thread_id,
                        stored_message_ids: stored_ids,
                        failed_message_ids: failed_ids,
                    });
                }
                Err(err) => {
                    *client_slot = None;
                    let safe = redact_credentials(&err.to_string(), Some(creds));
                    if matches!(err, MailCoreError::Network(_)) {
                        let _ = events.send(AppEvent::SyncOffline {
                            reason: safe.clone(),
                        });
                    }
                    let _ = events.send(AppEvent::NetError {
                        thread_id: Some(thread_id),
                        message_ids: msg_ids,
                        error: safe,
                    });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Credentials, redact_credentials};
    use mail_core::imap::SecretString;

    #[test]
    fn redact_credentials_scrubs_secret_from_errors_and_debug() {
        let creds = Credentials {
            email: "user@gmail.com".into(),
            password: SecretString::new("abcd efgh ijkl mnop"),
        };
        let dbg = format!("{creds:?}");
        assert!(!dbg.contains("abcd efgh"));
        assert!(dbg.contains("[REDACTED]"));

        let err = "auth failed with abcd efgh ijkl mnop on server";
        let scrubbed = redact_credentials(err, Some(&creds));
        assert!(!scrubbed.contains("abcd efgh"));
        assert!(scrubbed.contains("[REDACTED]"));
    }
}
