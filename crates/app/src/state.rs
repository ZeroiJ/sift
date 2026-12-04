use gpui_kit::{App, AppContext as _, Context, Entity, SharedString};

use crate::mock::{
    MockThread, SidebarCounts, SidebarFilter, compute_counts, filter_thread_ids, seed_mock_threads,
};

#[derive(Debug, Clone)]
pub struct SidebarState {
    pub account_name: SharedString,
    pub account_email: SharedString,
    pub active_filter: SidebarFilter,
    pub counts: SidebarCounts,
    pub expanded: bool,
}

impl SidebarState {
    pub fn new(counts: SidebarCounts) -> Self {
        Self {
            account_name: "Sujal".into(),
            account_email: "sujal@sift.dev".into(),
            active_filter: SidebarFilter::Inbox,
            counts,
            expanded: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ThreadListState {
    pub visible_ids: Vec<i64>,
    pub selected_index: Option<usize>,
    pub search_query: String,
    pub search_open: bool,
    pub is_loading: bool,
}

impl ThreadListState {
    pub fn selected_thread_id(&self) -> Option<i64> {
        self.selected_index
            .and_then(|ix| self.visible_ids.get(ix).copied())
    }
}

#[derive(Debug, Clone)]
pub struct ReaderState {
    pub thread_id: Option<i64>,
    pub allow_remote_images: bool,
    pub reply_open: bool,
    pub narrow_showing_reader: bool,
}

#[derive(Debug, Clone, Default)]
pub struct CommandPaletteState {
    pub is_open: bool,
}

/// Core non-visual navigation & mock-mutation store reused by UI views and unit tests.
pub struct MailStore {
    pub threads: Vec<MockThread>,
    pub sidebar: SidebarState,
    pub list: ThreadListState,
    pub reader: ReaderState,
    pub last_archived_id: Option<i64>,
    pub status_banner: Option<SharedString>,
}

impl MailStore {
    pub fn new() -> Self {
        let threads = seed_mock_threads();
        let counts = compute_counts(&threads);
        let visible_ids = filter_thread_ids(&threads, &SidebarFilter::Inbox, "");
        let first_id = visible_ids.first().copied();

        Self {
            threads,
            sidebar: SidebarState::new(counts),
            list: ThreadListState {
                visible_ids,
                selected_index: first_id.map(|_| 0),
                search_query: String::new(),
                search_open: false,
                is_loading: false,
            },
            reader: ReaderState {
                thread_id: first_id,
                allow_remote_images: false,
                reply_open: false,
                narrow_showing_reader: false,
            },
            last_archived_id: None,
            status_banner: None,
        }
    }

    #[cfg(test)]
    pub fn visible_threads(&self) -> Vec<&MockThread> {
        self.list
            .visible_ids
            .iter()
            .filter_map(|id| self.threads.iter().find(|t| t.id() == *id))
            .collect()
    }

    pub fn selected_thread(&self) -> Option<&MockThread> {
        let id = self.reader.thread_id?;
        self.threads.iter().find(|t| t.id() == id)
    }

    pub fn select_filter(&mut self, filter: SidebarFilter) {
        self.sidebar.active_filter = filter;
        self.reader.narrow_showing_reader = false;
        self.refresh_visible(Some(0));
    }

    pub fn set_search_query(&mut self, query: String) {
        if self.list.search_query == query {
            return;
        }
        self.list.search_query = query;
        self.refresh_visible(Some(0));
    }

    pub fn select_index(&mut self, ix: usize) {
        if ix < self.list.visible_ids.len() {
            self.list.selected_index = Some(ix);
            let next_id = self.list.visible_ids[ix];
            if self.reader.thread_id != Some(next_id) {
                self.reader.thread_id = Some(next_id);
                self.reader.allow_remote_images = false;
                self.reader.reply_open = false;
            }
        }
    }

    pub fn select_next(&mut self) -> Option<usize> {
        let len = self.list.visible_ids.len();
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
        let len = self.list.visible_ids.len();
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

    pub fn open_selected(&mut self) {
        if let Some(id) = self.list.selected_thread_id() {
            self.reader.thread_id = Some(id);
            self.reader.narrow_showing_reader = true;
            // Opening a conversation marks it read in mock state.
            if let Some(thread) = self.threads.iter_mut().find(|t| t.id() == id)
                && thread.summary.thread.unread_count > 0
            {
                thread.summary.thread.unread_count = 0;
                self.sidebar.counts = compute_counts(&self.threads);
            }
        }
    }

    pub fn toggle_star_by_id(&mut self, id: i64) {
        if let Some(thread) = self.threads.iter_mut().find(|t| t.id() == id) {
            thread.summary.thread.starred = !thread.summary.thread.starred;
            let starred = thread.summary.thread.starred;
            self.status_banner = Some(
                if starred {
                    "Starred conversation"
                } else {
                    "Removed star"
                }
                .into(),
            );
            self.refresh_visible(self.list.selected_index);
        }
    }

    pub fn toggle_star_selected(&mut self) {
        if let Some(id) = self.list.selected_thread_id() {
            self.toggle_star_by_id(id);
        }
    }

    pub fn toggle_unread_selected(&mut self) {
        if let Some(id) = self.list.selected_thread_id()
            && let Some(thread) = self.threads.iter_mut().find(|t| t.id() == id)
        {
            thread.summary.thread.unread_count = if thread.summary.thread.unread_count == 0 {
                1
            } else {
                0
            };
            let unread = thread.summary.thread.unread_count > 0;
            self.status_banner = Some(
                if unread {
                    "Marked unread"
                } else {
                    "Marked read"
                }
                .into(),
            );
            self.refresh_visible(self.list.selected_index);
        }
    }

    pub fn archive_by_id(&mut self, id: i64) {
        let prev_ix = self.list.selected_index;
        if let Some(thread) = self.threads.iter_mut().find(|t| t.id() == id) {
            thread.archived = true;
            self.last_archived_id = Some(id);
            self.status_banner = Some("Conversation archived".into());
            self.refresh_visible(prev_ix);
        }
    }

    pub fn archive_selected(&mut self) {
        if let Some(id) = self.list.selected_thread_id() {
            self.archive_by_id(id);
        }
    }

    pub fn undo_archive(&mut self) {
        if let Some(id) = self.last_archived_id.take()
            && let Some(thread) = self.threads.iter_mut().find(|t| t.id() == id)
        {
            thread.archived = false;
            self.status_banner = Some("Restored conversation".into());
            self.refresh_visible(self.list.selected_index);
            if let Some(pos) = self.list.visible_ids.iter().position(|vid| *vid == id) {
                self.select_index(pos);
            }
        }
    }

    fn refresh_visible(&mut self, preferred_index: Option<usize>) {
        self.sidebar.counts = compute_counts(&self.threads);
        self.list.visible_ids = filter_thread_ids(
            &self.threads,
            &self.sidebar.active_filter,
            &self.list.search_query,
        );

        if self.list.visible_ids.is_empty() {
            self.list.selected_index = None;
            self.reader.thread_id = None;
            return;
        }

        let next_ix = preferred_index
            .unwrap_or(0)
            .min(self.list.visible_ids.len().saturating_sub(1));
        self.select_index(next_ix);
    }
}

/// Root GPUI state entity owning child entities per C2 spec (`SidebarState`,
/// `ThreadListState`, `ReaderState`, `CommandPaletteState`) backed by `MailStore`.
pub struct AppState {
    pub store: MailStore,
    pub sidebar: Entity<SidebarState>,
    pub thread_list: Entity<ThreadListState>,
    pub reader: Entity<ReaderState>,
    pub command_palette: Entity<CommandPaletteState>,
}

impl AppState {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let store = MailStore::new();
        let sidebar = cx.new(|_| store.sidebar.clone());
        let thread_list = cx.new(|_| store.list.clone());
        let reader = cx.new(|_| store.reader.clone());
        let command_palette = cx.new(|_| CommandPaletteState::default());

        Self {
            store,
            sidebar,
            thread_list,
            reader,
            command_palette,
        }
    }

    pub fn sync_children(&mut self, cx: &mut App) {
        let sidebar = self.store.sidebar.clone();
        let list = self.store.list.clone();
        let reader = self.store.reader.clone();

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
    use super::MailStore;
    use crate::mock::SidebarFilter;

    #[test]
    fn navigation_star_unread_and_archive_update_mock_store() {
        let mut store = MailStore::new();
        let initial_inbox = store.sidebar.counts.inbox;
        let first_id = store.list.selected_thread_id().unwrap();

        store.select_next();
        let second_id = store.list.selected_thread_id().unwrap();
        assert_ne!(first_id, second_id);

        store.select_prev();
        assert_eq!(store.list.selected_thread_id(), Some(first_id));

        let was_starred = store.selected_thread().unwrap().is_starred();
        store.toggle_star_selected();
        assert_eq!(store.selected_thread().unwrap().is_starred(), !was_starred);

        let was_unread = store.selected_thread().unwrap().is_unread();
        store.toggle_unread_selected();
        assert_eq!(store.selected_thread().unwrap().is_unread(), !was_unread);

        store.archive_selected();
        assert_eq!(store.sidebar.counts.inbox, initial_inbox - 1);

        store.undo_archive();
        assert_eq!(store.sidebar.counts.inbox, initial_inbox);

        store.select_filter(SidebarFilter::Starred);
        assert!(store.visible_threads().iter().all(|t| t.is_starred()));
    }
}
