use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::Duration;

use gpui_kit::{App, AppContext as _, Context, Entity, SharedString, Task};
use mail_core::model::{Account, Message, SyncWindowDays, ThreadFilter, ThreadSummary};
use mail_core::store::UnfetchedMessageLoc;
use tokio::sync::mpsc::UnboundedReceiver;

use crate::workers::{
    AppEvent, DbCommand, NetCommand, SidebarCounts, SyncStatus, WorkerHandles,
};

pub const DEFAULT_LIST_LIMIT: usize = 200;

#[derive(Debug, Clone)]
pub struct SidebarState {
    pub account_name: SharedString,
    pub account_email: SharedString,
    pub active_filter: ThreadFilter,
    pub counts: SidebarCounts,
    pub labels: Vec<(String, usize)>,
    pub expanded: bool,
    pub status: SyncStatus,
    pub last_synced_at: Option<i64>,
}

impl SidebarState {
    pub fn new(status: SyncStatus) -> Self {
        Self {
            account_name: "Sift".into(),
            account_email: "No account synced yet".into(),
            active_filter: ThreadFilter::Inbox,
            counts: SidebarCounts::default(),
            labels: Vec::new(),
            expanded: false,
            status,
            last_synced_at: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ThreadListState {
    pub threads: Vec<ThreadSummary>,
    pub selected_index: Option<usize>,
    pub search_query: String,
    pub search_open: bool,
    pub initial_loading: bool,
    pub search_loading: bool,
    pub has_credentials: bool,
    pub status: SyncStatus,
}

impl ThreadListState {
    pub fn selected_thread(&self) -> Option<&ThreadSummary> {
        self.selected_index.and_then(|ix| self.threads.get(ix))
    }

    pub fn selected_thread_id(&self) -> Option<i64> {
        self.selected_thread().map(|t| t.thread.id)
    }
}

#[derive(Debug, Clone, Default)]
pub struct ReaderState {
    pub thread_id: Option<i64>,
    pub thread: Option<ThreadSummary>,
    pub messages: Vec<Message>,
    pub messages_loading: bool,
    pub body_loading: HashSet<i64>,
    pub body_revision: u64,
    pub body_error: Option<String>,
    pub body_failed: HashMap<i64, String>,
    pub allow_remote_images: bool,
    pub reply_open: bool,
    pub narrow_showing_reader: bool,
}

#[derive(Debug, Clone, Default)]
pub struct CommandPaletteState {
    pub is_open: bool,
}

/// Headless view model coordinating SQLite reads, lazy IMAP body fetches, and UI state.
pub struct AppModel {
    pub account: Option<Account>,
    pub threads: Vec<ThreadSummary>,
    pub counts: SidebarCounts,
    pub labels: Vec<(String, usize)>,
    pub status: SyncStatus,
    pub last_synced_at: Option<i64>,
    pub sidebar: SidebarState,
    pub list: ThreadListState,
    pub reader: ReaderState,
    pub status_banner: Option<SharedString>,
    workers: WorkerHandles,
    startup_sync_days: u16,
    startup_sync_queued: bool,
    list_gen: u64,
    thread_gen: u64,
    search_gen: u64,
}

impl AppModel {
    pub fn new(workers: WorkerHandles, startup_sync_days: u16) -> Self {
        let initial_status = if workers.has_credentials {
            SyncStatus::Idle
        } else {
            SyncStatus::Offline {
                reason: "Offline · Set GMAIL_USER & GMAIL_APP_PASSWORD to sync live mail".into(),
            }
        };

        let mut model = Self {
            account: None,
            threads: Vec::new(),
            counts: SidebarCounts::default(),
            labels: Vec::new(),
            status: initial_status.clone(),
            last_synced_at: None,
            sidebar: SidebarState::new(initial_status.clone()),
            list: ThreadListState {
                threads: Vec::new(),
                selected_index: None,
                search_query: String::new(),
                search_open: false,
                initial_loading: true,
                search_loading: false,
                has_credentials: workers.has_credentials,
                status: initial_status,
            },
            reader: ReaderState::default(),
            status_banner: None,
            workers,
            startup_sync_days,
            startup_sync_queued: false,
            list_gen: 0,
            thread_gen: 0,
            search_gen: 0,
        };
        model.reload_list();
        model
    }

    pub fn reload_list(&mut self) {
        self.list_gen = self.list_gen.wrapping_add(1);
        self.workers.send_db(DbCommand::LoadSnapshot {
            req_gen: self.list_gen,
            filter: self.sidebar.active_filter.clone(),
            limit: DEFAULT_LIST_LIMIT,
        });
    }

    pub fn trigger_sync(&mut self) {
        if !self.workers.has_credentials {
            self.set_status(SyncStatus::Offline {
                reason: "Offline · Set GMAIL_USER & GMAIL_APP_PASSWORD to sync live mail".into(),
            });
            return;
        }
        self.set_status(SyncStatus::Syncing {
            fetched: 0,
            total: 0,
        });
        self.workers.send_net(NetCommand::Sync {
            days: SyncWindowDays(self.startup_sync_days),
        });
    }

    pub fn select_filter(&mut self, filter: ThreadFilter) {
        self.sidebar.active_filter = filter;
        self.reader.narrow_showing_reader = false;
        self.list.search_query.clear();
        self.list.search_loading = false;
        self.search_gen = self.search_gen.wrapping_add(1);
        self.reload_list();
    }

    /// Updates query state and returns `(search_gen, trimmed_query)` if an FTS search should be scheduled
    /// after debounce, or triggers immediate reload of the active folder when cleared.
    pub fn prepare_search(&mut self, query: String) -> Option<(u64, String)> {
        self.list.search_query = query;
        let trimmed = self.list.search_query.trim().to_string();
        self.search_gen = self.search_gen.wrapping_add(1);
        if trimmed.is_empty() {
            self.list.search_loading = false;
            self.reload_list();
            None
        } else {
            self.list.search_loading = true;
            Some((self.search_gen, trimmed))
        }
    }

    pub fn dispatch_search_if_current(&mut self, req_gen: u64, query: String) {
        if req_gen == self.search_gen
            && self.list.search_query.trim() == query.trim()
            && !query.is_empty()
        {
            self.workers.send_db(DbCommand::Search {
                req_gen,
                query,
                limit: DEFAULT_LIST_LIMIT,
            });
        }
    }

    pub fn select_index(&mut self, ix: usize) {
        let Some(summary) = self.threads.get(ix).cloned() else {
            return;
        };
        let next_id = summary.thread.id;
        self.list.selected_index = Some(ix);
        if self.reader.thread_id != Some(next_id) {
            self.reader.thread_id = Some(next_id);
            self.reader.thread = Some(summary);
            self.reader.messages.clear();
            self.reader.messages_loading = true;
            self.reader.body_loading.clear();
            self.reader.body_error = None;
            self.reader.body_failed.clear();
            self.reader.allow_remote_images = false;
            self.reader.reply_open = false;
            self.request_thread_load(next_id);
        } else {
            self.reader.thread = Some(summary);
        }
    }

    pub fn select_next(&mut self) -> Option<usize> {
        let len = self.threads.len();
        if len == 0 {
            return None;
        }
        let next = match self.list.selected_index {
            Some(ix) if ix + 1 < len => ix + 1,
            Some(ix) => ix,
            None => 0,
        };
        self.select_index(next);
        Some(next)
    }

    pub fn select_prev(&mut self) -> Option<usize> {
        let len = self.threads.len();
        if len == 0 {
            return None;
        }
        let prev = match self.list.selected_index {
            Some(ix) => ix.saturating_sub(1),
            None => 0,
        };
        self.select_index(prev);
        Some(prev)
    }

    /// Opens the selected thread without mutating `\Seen` / `unread_count` (IMAP write actions land in C4).
    pub fn open_selected(&mut self) {
        if let Some(id) = self.list.selected_thread_id() {
            self.reader.narrow_showing_reader = true;
            if self.reader.thread_id != Some(id) || self.reader.messages.is_empty() {
                self.reader.thread_id = Some(id);
                self.reader.thread = self.list.selected_thread().cloned();
                self.reader.messages_loading = true;
                self.request_thread_load(id);
            }
        }
    }

    pub fn retry_selected_bodies(&mut self) {
        if let Some(thread_id) = self.reader.thread_id {
            self.reader.body_error = None;
            self.reader.body_failed.clear();
            self.request_thread_load(thread_id);
        }
    }

    pub fn c4_action_placeholder(&mut self, action_name: &str) {
        self.status_banner = Some(
            format!("{action_name} persistence unlocks in Checkpoint 4 (read-only in C3)").into(),
        );
    }

    pub fn handle_event(&mut self, event: AppEvent) {
        match event {
            AppEvent::ListLoaded {
                req_gen,
                account,
                filter,
                threads,
                counts,
                labels,
            } => {
                self.apply_account_and_counts(account, counts, labels);
                self.list.initial_loading = false;

                if !self.startup_sync_queued {
                    self.startup_sync_queued = true;
                    if self.workers.has_credentials {
                        self.trigger_sync();
                    }
                }

                // Ignore stale list responses after a filter switch or while FTS search owns the list.
                if req_gen != self.list_gen
                    || filter != self.sidebar.active_filter
                    || !self.list.search_query.trim().is_empty()
                {
                    return;
                }

                self.apply_thread_list(threads, false);
            }
            AppEvent::ThreadLoaded {
                req_gen,
                thread_id,
                messages,
                unfetched,
            } => {
                if req_gen != self.thread_gen || self.reader.thread_id != Some(thread_id) {
                    return;
                }
                self.reader.messages = messages;
                self.reader.messages_loading = false;
                self.reader.body_revision = self.reader.body_revision.wrapping_add(1);
                self.enqueue_unfetched_bodies(thread_id, unfetched);
            }
            AppEvent::SearchLoaded {
                req_gen,
                query,
                threads,
            } => {
                if req_gen != self.search_gen || self.list.search_query.trim() != query.trim() {
                    return;
                }
                self.list.search_loading = false;
                self.apply_thread_list(threads, true);
            }
            AppEvent::CountsLoaded {
                account,
                counts,
                labels,
            } => {
                self.apply_account_and_counts(account, counts, labels);
            }
            AppEvent::BodiesStored {
                thread_id,
                stored_message_ids,
                failed_message_ids,
            } => {
                for id in &stored_message_ids {
                    self.reader.body_loading.remove(id);
                    self.reader.body_failed.remove(id);
                }
                for (id, reason) in failed_message_ids {
                    self.reader.body_loading.remove(&id);
                    if self.reader.thread_id == Some(thread_id) {
                        self.reader.body_error = Some(reason.clone());
                        self.reader.body_failed.insert(id, reason);
                    }
                }
                if !stored_message_ids.is_empty() {
                    if self.reader.thread_id == Some(thread_id) {
                        self.reader.body_revision = self.reader.body_revision.wrapping_add(1);
                        self.request_thread_load(thread_id);
                    }
                    if self.list.search_query.trim().is_empty() {
                        self.reload_list();
                    }
                }
            }
            AppEvent::SyncProgress { fetched, total } => {
                self.set_status(SyncStatus::Syncing { fetched, total });
            }
            AppEvent::SyncFinished { report } => {
                self.last_synced_at = Some(chrono::Utc::now().timestamp());
                self.sidebar.last_synced_at = self.last_synced_at;
                self.set_status(SyncStatus::Idle);
                self.status_banner = Some(
                    format!(
                        "Synced {} messages across {} threads",
                        report.messages_synced, report.threads_updated
                    )
                    .into(),
                );
                if self.list.search_query.trim().is_empty() {
                    self.reload_list();
                } else {
                    self.workers.send_db(DbCommand::RefreshCounts);
                }
            }
            AppEvent::SyncOffline { reason } => {
                // Keep existing cached threads and reader messages intact.
                self.set_status(SyncStatus::Offline { reason });
            }
            AppEvent::SyncFailed { error } => {
                // Keep existing cached threads and reader messages intact.
                self.set_status(SyncStatus::Error(error.clone()));
                self.status_banner = Some(format!("Sync failed: {error}").into());
            }
            AppEvent::DbError(err) => {
                self.list.initial_loading = false;
                self.list.search_loading = false;
                self.reader.messages_loading = false;
                self.status_banner = Some(format!("Database error: {err}").into());
            }
            AppEvent::NetError {
                thread_id,
                message_ids,
                error,
            } => {
                for id in message_ids {
                    self.reader.body_loading.remove(&id);
                    if self.reader.thread_id == thread_id {
                        self.reader.body_failed.insert(id, error.clone());
                    }
                }
                if thread_id.is_some() && self.reader.thread_id == thread_id {
                    self.reader.body_error = Some(error);
                } else {
                    self.status_banner = Some(format!("Network error: {error}").into());
                }
            }
        }
    }

    fn apply_account_and_counts(
        &mut self,
        account: Option<Account>,
        counts: SidebarCounts,
        labels: Vec<(String, usize)>,
    ) {
        if let Some(acc) = account {
            let display = acc
                .display_name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| acc.email.split('@').next().unwrap_or("Sift").to_string());
            self.sidebar.account_name = display.into();
            self.sidebar.account_email = acc.email.clone().into();
            self.account = Some(acc);
        }
        self.counts = counts.clone();
        self.sidebar.counts = counts;
        self.labels = labels.clone();
        self.sidebar.labels = labels;
    }

    fn apply_thread_list(&mut self, threads: Vec<ThreadSummary>, reset_selection: bool) {
        self.threads = threads;
        self.list.threads = self.threads.clone();

        if self.threads.is_empty() {
            self.list.selected_index = None;
            self.reader.thread_id = None;
            self.reader.thread = None;
            self.reader.messages.clear();
            self.reader.messages_loading = false;
            self.reader.body_loading.clear();
            self.reader.body_error = None;
            self.reader.body_failed.clear();
            return;
        }

        let next_ix = if reset_selection {
            0
        } else if let Some(cur_id) = self.reader.thread_id
            && let Some(pos) = self.threads.iter().position(|t| t.thread.id == cur_id)
        {
            pos
        } else {
            self.list
                .selected_index
                .unwrap_or(0)
                .min(self.threads.len().saturating_sub(1))
        };

        self.list.selected_index = Some(next_ix);
        let summary = self.threads[next_ix].clone();
        let target_id = summary.thread.id;
        let changed = self.reader.thread_id != Some(target_id);
        self.reader.thread_id = Some(target_id);
        self.reader.thread = Some(summary);
        if changed || self.reader.messages.is_empty() {
            self.reader.messages.clear();
            self.reader.messages_loading = true;
            self.reader.body_loading.clear();
            self.reader.body_error = None;
            self.reader.body_failed.clear();
            self.request_thread_load(target_id);
        }
    }

    fn request_thread_load(&mut self, thread_id: i64) {
        self.thread_gen = self.thread_gen.wrapping_add(1);
        self.workers.send_db(DbCommand::LoadThread {
            req_gen: self.thread_gen,
            thread_id,
        });
    }

    fn enqueue_unfetched_bodies(&mut self, thread_id: i64, unfetched: Vec<UnfetchedMessageLoc>) {
        if unfetched.is_empty() {
            return;
        }

        let mut grouped: BTreeMap<(i64, String), Vec<(i64, u32)>> = BTreeMap::new();
        for (msg_id, mb_id, raw_name, uid) in unfetched {
            if self.reader.body_loading.contains(&msg_id)
                || self.reader.body_failed.contains_key(&msg_id)
            {
                continue;
            }
            self.reader.body_loading.insert(msg_id);
            grouped
                .entry((mb_id, raw_name))
                .or_default()
                .push((msg_id, uid));
        }

        for ((mailbox_id, raw_name), message_uids) in grouped {
            self.workers.send_net(NetCommand::FetchBodies {
                thread_id,
                mailbox_id,
                raw_name,
                message_uids,
            });
        }
    }

    fn set_status(&mut self, status: SyncStatus) {
        self.status = status.clone();
        self.sidebar.status = status.clone();
        self.list.status = status;
    }
}

/// Root GPUI state entity owning child entities (`SidebarState`, `ThreadListState`, `ReaderState`,
/// `CommandPaletteState`) backed by `AppModel` and draining async worker events via GPUI executor.
pub struct AppState {
    pub model: AppModel,
    pub sidebar: Entity<SidebarState>,
    pub thread_list: Entity<ThreadListState>,
    pub reader: Entity<ReaderState>,
    pub command_palette: Entity<CommandPaletteState>,
    _event_task: Task<()>,
    _search_task: Task<()>,
}

impl AppState {
    pub fn new(
        workers: WorkerHandles,
        mut event_rx: UnboundedReceiver<AppEvent>,
        startup_sync_days: u16,
        cx: &mut Context<Self>,
    ) -> Self {
        let model = AppModel::new(workers, startup_sync_days);
        let sidebar = cx.new(|_| model.sidebar.clone());
        let thread_list = cx.new(|_| model.list.clone());
        let reader = cx.new(|_| model.reader.clone());
        let command_palette = cx.new(|_| CommandPaletteState::default());

        let event_task = cx.spawn(async move |this, cx| {
            while let Some(event) = event_rx.recv().await {
                let Ok(()) = this.update(cx, |state, cx| {
                    state.model.handle_event(event);
                    state.sync_children(cx);
                    cx.notify();
                }) else {
                    break;
                };
            }
        });

        Self {
            model,
            sidebar,
            thread_list,
            reader,
            command_palette,
            _event_task: event_task,
            _search_task: Task::ready(()),
        }
    }

    pub fn set_search_query_debounced(&mut self, query: String, cx: &mut Context<Self>) {
        if let Some((req_gen, trimmed)) = self.model.prepare_search(query) {
            self._search_task = cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(200))
                    .await;
                let _ = this.update(cx, |state, cx| {
                    state.model.dispatch_search_if_current(req_gen, trimmed);
                    state.sync_children(cx);
                });
            });
        } else {
            self._search_task = Task::ready(());
        }
        self.sync_children(cx);
    }

    pub fn sync_children(&mut self, cx: &mut App) {
        let sidebar = self.model.sidebar.clone();
        let list = self.model.list.clone();
        let reader = self.model.reader.clone();

        self.sidebar.update(cx, |s, cx| {
            *s = sidebar;
            cx.notify();
        });
        self.thread_list.update(cx, |l, cx| {
            *l = list;
            cx.notify();
        });
        self.reader.update(cx, |r, cx| {
            *r = reader;
            cx.notify();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::AppModel;
    use crate::workers::{AppEvent, DbCommand, NetCommand, SidebarCounts, SyncStatus, WorkerHandles};
    use mail_core::model::{Account, Message, Thread, ThreadFilter, ThreadSummary};

    fn mk_summary(id: i64, subject: &str, unread: u32) -> ThreadSummary {
        ThreadSummary {
            thread: Thread {
                id,
                account_id: 1,
                gmail_thread_id: Some(1000 + id as u64),
                subject: subject.into(),
                last_message_at: 1_764_860_000 + id,
                unread_count: unread,
                starred: false,
            },
            message_count: 1,
            participants: vec!["Alice <alice@example.com>".into()],
            snippet: "Hello".into(),
            labels: vec!["\\Inbox".into(), "Engineering".into()],
            has_attachments: false,
        }
    }

    fn mk_msg(id: i64, thread_id: i64, body_fetched: bool) -> Message {
        Message {
            id,
            account_id: 1,
            thread_id,
            mailbox_id: 1,
            uid: (100 + id) as u32,
            gmail_msg_id: Some(500 + id as u64),
            gmail_thread_id: Some(1000 + thread_id as u64),
            message_id: Some(format!("<m-{id}@test>")),
            in_reply_to: None,
            references_hdr: None,
            from_addr: Some("Alice <alice@example.com>".into()),
            to_addrs: vec!["me@gmail.com".into()],
            cc_addrs: vec![],
            bcc_addrs: vec![],
            subject: "Subj".into(),
            sent_at: Some(1000),
            internal_date: Some(1000),
            snippet: Some("Hello".into()),
            flags: vec![],
            labels: vec!["\\Inbox".into()],
            has_attachments: false,
            body_fetched,
            body_text: body_fetched.then(|| "Fetched text".into()),
            body_html: None,
            raw_path: None,
        }
    }

    #[test]
    fn filter_change_search_debounce_stale_thread_and_offline_behave_correctly() {
        let (workers, mut db_rx, mut net_rx) = WorkerHandles::for_test(true);
        let mut model = AppModel::new(workers, 90);

        // Initial LoadSnapshot enqueued
        assert!(matches!(
            db_rx.try_recv().unwrap(),
            DbCommand::LoadSnapshot {
                filter: ThreadFilter::Inbox,
                ..
            }
        ));

        // First ListLoaded arrives -> queues startup Sync and ThreadLoaded for row 0
        model.handle_event(AppEvent::ListLoaded {
            req_gen: 1,
            account: Some(Account {
                id: 1,
                email: "user@gmail.com".into(),
                display_name: None,
                created_at: 100,
            }),
            filter: ThreadFilter::Inbox,
            threads: vec![mk_summary(10, "First", 1), mk_summary(20, "Second", 0)],
            counts: SidebarCounts {
                inbox: 2,
                unread: 1,
                starred: 0,
                sent: 0,
                drafts: 0,
                all_mail: 2,
            },
            labels: vec![("Engineering".into(), 2)],
        });
        assert!(matches!(net_rx.try_recv().unwrap(), NetCommand::Sync { .. }));
        assert!(matches!(
            db_rx.try_recv().unwrap(),
            DbCommand::LoadThread { thread_id: 10, .. }
        ));

        // Switching to Starred enqueues Starred query and clears search
        model.select_filter(ThreadFilter::Starred);
        assert!(matches!(
            db_rx.try_recv().unwrap(),
            DbCommand::LoadSnapshot {
                filter: ThreadFilter::Starred,
                ..
            }
        ));

        // Search debounce generation gating + empty query reload
        let (g1, q1) = model.prepare_search("rust".into()).unwrap();
        let (g2, q2) = model.prepare_search("rustls".into()).unwrap();
        model.dispatch_search_if_current(g1, q1);
        assert!(db_rx.try_recv().is_err(), "stale search gen must not run");
        model.dispatch_search_if_current(g2, q2);
        assert!(matches!(
            db_rx.try_recv().unwrap(),
            DbCommand::Search { query, .. } if query == "rustls"
        ));
        assert!(model.prepare_search("   ".into()).is_none());
        assert!(matches!(
            db_rx.try_recv().unwrap(),
            DbCommand::LoadSnapshot { .. }
        ));

        // Selecting thread 20 marks older LoadThread(thread 10) stale
        model.select_index(1);
        assert_eq!(model.reader.thread_id, Some(20));
        model.handle_event(AppEvent::ThreadLoaded {
            req_gen: 1,
            thread_id: 10,
            messages: vec![mk_msg(1, 10, true)],
            unfetched: vec![],
        });
        assert!(model.reader.messages.is_empty(), "stale thread result ignored");

        // Fresh ThreadLoaded for thread 20 with unfetched body triggers FetchBodies
        let current_tgen = db_rx.try_recv().ok().and_then(|c| match c {
            DbCommand::LoadThread { req_gen, .. } => Some(req_gen),
            _ => None,
        }).unwrap();
        model.handle_event(AppEvent::ThreadLoaded {
            req_gen: current_tgen,
            thread_id: 20,
            messages: vec![mk_msg(2, 20, false)],
            unfetched: vec![(2, 5, "[Gmail]/All Mail".into(), 502)],
        });
        assert!(matches!(
            net_rx.try_recv().unwrap(),
            NetCommand::FetchBodies {
                thread_id: 20,
                mailbox_id: 5,
                ..
            }
        ));

        // BodiesStored increments body_revision and reloads thread
        let prev_rev = model.reader.body_revision;
        model.handle_event(AppEvent::BodiesStored {
            thread_id: 20,
            stored_message_ids: vec![2],
            failed_message_ids: vec![],
        });
        assert_eq!(model.reader.body_revision, prev_rev + 1);
        assert!(matches!(
            db_rx.try_recv().unwrap(),
            DbCommand::LoadThread { thread_id: 20, .. }
        ));

        // Offline / SyncFailed must preserve existing cached threads
        model.handle_event(AppEvent::SyncOffline {
            reason: "network down".into(),
        });
        assert!(matches!(model.status, SyncStatus::Offline { .. }));
        assert_eq!(model.threads.len(), 2);
    }
}
