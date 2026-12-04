use chrono::{DateTime, Datelike, Local};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, FocusHandle, Focusable, FontWeight,
    InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, Render, ScrollStrategy,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Window, div,
    prelude::FluentBuilder as _, px,
};
use gpui_kit::assets::IconName as KitIcon;
use gpui_kit::component::{
    Icon, IndexPath, Sizable as _, Size,
    button::{Button, ButtonVariants as _},
    empty::{Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyMediaVariant, EmptyTitle},
    h_flex,
    input::{Input, InputEvent, InputState},
    list::{List, ListDelegate, ListEvent, ListItem, ListState},
    skeleton::Skeleton,
    spinner::Spinner,
    v_flex,
};
use mail_core::model::ThreadSummary;

use crate::keymap::{
    ArchiveSelected, FocusSearch, MAIL_NAV_CONTEXT, SyncNow, ToggleStarSelected,
};
use crate::state::AppState;
use crate::theme::{color, slate};
use crate::workers::SyncStatus;

/// Extracts a clean display name from a formatted address (`"Maya Lin <maya@...>"` -> `"Maya Lin"`).
pub fn format_sender_name(participants: &[String]) -> String {
    let Some(first) = participants.first().map(|s| s.trim()).filter(|s| !s.is_empty()) else {
        return "Unknown".into();
    };
    if let Some((before, _)) = first.split_once('<') {
        let trimmed = before.trim().trim_matches('"').trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    first.trim_matches(['<', '>']).to_string()
}

/// Ensures thread list rows always render a non-empty secondary line.
pub fn format_snippet_line(summary: &ThreadSummary) -> String {
    let sn = summary.snippet.trim();
    if !sn.is_empty() {
        return sn.to_string();
    }
    let subj = summary.thread.subject.trim();
    if !subj.is_empty() {
        return subj.to_string();
    }
    format_sender_name(&summary.participants)
}

/// Formats a Unix timestamp in local time ("9:41 AM", "Yesterday", "Dec 2", or "Dec 2, 2025").
pub fn format_thread_time(ts: i64) -> String {
    if ts <= 0 {
        return String::new();
    }
    let Some(utc) = DateTime::from_timestamp(ts, 0) else {
        return String::new();
    };
    let local = utc.with_timezone(&Local);
    let now = Local::now();
    format_thread_time_relative(local, now)
}

fn format_thread_time_relative(local: DateTime<Local>, now: DateTime<Local>) -> String {
    let date = local.date_naive();
    let today = now.date_naive();
    if date == today {
        return local.format("%-I:%M %p").to_string().trim().to_string();
    }
    if today.pred_opt() == Some(date) {
        return "Yesterday".into();
    }
    if local.year() == now.year() {
        return local.format("%b %-d").to_string();
    }
    local.format("%b %-d, %Y").to_string()
}

pub struct ThreadListDelegate {
    app_state: Entity<AppState>,
    selected_index: Option<IndexPath>,
}

impl ListDelegate for ThreadListDelegate {
    type Item = ListItem;

    fn sections_count(&self, _cx: &App) -> usize {
        1
    }

    fn items_count(&self, _section: usize, cx: &App) -> usize {
        self.app_state
            .read(cx)
            .thread_list
            .read(cx)
            .threads
            .len()
    }

    fn loading(&self, cx: &App) -> bool {
        self.app_state
            .read(cx)
            .thread_list
            .read(cx)
            .initial_loading
    }

    fn render_loading(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<ListState<Self>>,
    ) -> impl IntoElement {
        v_flex().w_full().children((0usize..7).map(|ix| {
            h_flex()
                .id(("thread-skeleton", ix))
                .w_full()
                .h(px(76.))
                .px_3()
                .py_2p5()
                .gap_2p5()
                .items_start()
                .border_b_1()
                .border_color(color(slate::HAIRLINE))
                .child(Skeleton::new().w(px(6.)).h(px(6.)).mt(px(5.)).rounded_full())
                .child(
                    v_flex()
                        .flex_1()
                        .gap_1p5()
                        .child(
                            h_flex()
                                .justify_between()
                                .child(Skeleton::new().w(px(110.)).h(px(12.)).rounded(px(4.)))
                                .child(Skeleton::new().w(px(44.)).h(px(10.)).rounded(px(4.))),
                        )
                        .child(Skeleton::new().w(px(220.)).h(px(13.)).rounded(px(4.)))
                        .child(Skeleton::new().w(px(260.)).h(px(11.)).rounded(px(4.))),
                )
        }))
    }

    fn render_empty(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) -> impl IntoElement {
        let model = &self.app_state.read(cx).model;
        let view_title = model.sidebar.active_filter.title().to_string();
        let query = model.list.search_query.trim().to_string();
        let (title, description) = if !query.is_empty() {
            (
                "No search results".to_string(),
                format!("No synced messages matched \"{query}\"."),
            )
        } else if model.account.is_none() {
            (
                "No mail synced yet".to_string(),
                "Set GMAIL_USER and GMAIL_APP_PASSWORD in your environment to sync Gmail, or run: cargo run -p mail-core --bin sift-cli".to_string(),
            )
        } else {
            (
                format!("Nothing in {view_title}"),
                format!("No cached conversations in {view_title}."),
            )
        };

        div().size_full().flex().items_center().justify_center().p_4().child(
            Empty::new().header(
                EmptyHeader::new()
                    .media(
                        EmptyMedia::new()
                            .with_variant(EmptyMediaVariant::Icon)
                            .child(Icon::new(KitIcon::Inbox).size_5()),
                    )
                    .title(EmptyTitle::new().child(title))
                    .description(EmptyDescription::new().child(description)),
            ),
        )
    }

    fn set_selected_index(
        &mut self,
        ix: Option<IndexPath>,
        _window: &mut Window,
        _cx: &mut Context<ListState<Self>>,
    ) {
        self.selected_index = ix;
    }

    fn render_item(
        &mut self,
        ix: IndexPath,
        _window: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) -> Option<Self::Item> {
        let model = &self.app_state.read(cx).model;
        let summary = model.threads.get(ix.row)?;
        let thread_id = summary.thread.id;

        let is_selected = model.list.selected_index == Some(ix.row);
        let unread = summary.thread.unread_count > 0;
        let starred = summary.thread.starred;
        let sender = format_sender_name(&summary.participants);
        let subject = if summary.thread.subject.trim().is_empty() {
            "(no subject)".to_string()
        } else {
            summary.thread.subject.clone()
        };
        let snippet = format_snippet_line(summary);
        let msg_count = summary.message_count;
        let has_attachments = summary.has_attachments;
        let time_label = format_thread_time(summary.thread.last_message_at);

        let row_group: SharedString = format!("thread-row-{thread_id}").into();

        let item = ListItem::new(("thread-item", thread_id as usize))
            .selected(is_selected)
            .h(px(76.))
            .w_full()
            .px_3()
            .py_2()
            .border_b_1()
            .border_color(color(slate::HAIRLINE))
            .accessibility_label(format!("{sender}: {subject}"))
            .child(
                h_flex()
                    .group(row_group.clone())
                    .w_full()
                    .h_full()
                    .items_start()
                    .gap_2p5()
                    .child(
                        div()
                            .w(px(6.))
                            .h(px(6.))
                            .mt(px(6.))
                            .flex_shrink_0()
                            .rounded_full()
                            .when(unread, |dot| dot.bg(color(slate::ACCENT))),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_0p5()
                            .child(
                                h_flex()
                                    .w_full()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .child(
                                        h_flex()
                                            .flex_1()
                                            .min_w_0()
                                            .items_center()
                                            .gap_1p5()
                                            .child(
                                                div()
                                                    .min_w_0()
                                                    .truncate()
                                                    .text_size(px(13.))
                                                    .font_weight(if unread {
                                                        FontWeight::SEMIBOLD
                                                    } else {
                                                        FontWeight::MEDIUM
                                                    })
                                                    .text_color(color(slate::TEXT_PRIMARY))
                                                    .child(sender),
                                            )
                                            .when(msg_count > 1, |row| {
                                                row.child(
                                                    div()
                                                        .px_1()
                                                        .rounded(px(4.))
                                                        .bg(color(slate::SELECTED))
                                                        .text_size(px(10.))
                                                        .text_color(color(slate::TEXT_SECONDARY))
                                                        .child(msg_count.to_string()),
                                                )
                                            })
                                            .when(has_attachments, |row| {
                                                row.child(
                                                    Icon::new(KitIcon::Paperclip)
                                                        .size(px(12.))
                                                        .text_color(color(slate::TEXT_TERTIARY)),
                                                )
                                            }),
                                    )
                                    .child(
                                        h_flex()
                                            .flex_shrink_0()
                                            .items_center()
                                            .gap_1()
                                            .child(
                                                h_flex()
                                                    .items_center()
                                                    .gap_0p5()
                                                    .child(
                                                        div()
                                                            .id(("row-star", thread_id as usize))
                                                            .w(px(20.))
                                                            .h(px(20.))
                                                            .flex()
                                                            .items_center()
                                                            .justify_center()
                                                            .rounded(px(4.))
                                                            .cursor_pointer()
                                                            .when(!starred, |el| {
                                                                el.hidden().group_hover(
                                                                    row_group.clone(),
                                                                    |s| s.flex(),
                                                                )
                                                            })
                                                            .hover(|s| s.bg(color(slate::SELECTED)))
                                                            .on_mouse_down(
                                                                MouseButton::Left,
                                                                |_, _, cx| {
                                                                    cx.stop_propagation();
                                                                },
                                                            )
                                                            .on_click(|_, window, cx| {
                                                                window.dispatch_action(
                                                                    Box::new(ToggleStarSelected),
                                                                    cx,
                                                                );
                                                            })
                                                            .child(
                                                                Icon::new(if starred {
                                                                    KitIcon::StarFill
                                                                } else {
                                                                    KitIcon::Star
                                                                })
                                                                .size(px(12.))
                                                                .text_color(if starred {
                                                                    color(slate::ACCENT)
                                                                } else {
                                                                    color(slate::TEXT_SECONDARY)
                                                                }),
                                                            ),
                                                    )
                                                    .child(
                                                        div()
                                                            .id(("row-archive", thread_id as usize))
                                                            .w(px(20.))
                                                            .h(px(20.))
                                                            .hidden()
                                                            .group_hover(row_group, |s| s.flex())
                                                            .items_center()
                                                            .justify_center()
                                                            .rounded(px(4.))
                                                            .cursor_pointer()
                                                            .hover(|s| s.bg(color(slate::SELECTED)))
                                                            .on_mouse_down(
                                                                MouseButton::Left,
                                                                |_, _, cx| {
                                                                    cx.stop_propagation();
                                                                },
                                                            )
                                                            .on_click(|_, window, cx| {
                                                                window.dispatch_action(
                                                                    Box::new(ArchiveSelected),
                                                                    cx,
                                                                );
                                                            })
                                                            .child(
                                                                Icon::new(KitIcon::Archive)
                                                                    .size(px(12.))
                                                                    .text_color(color(
                                                                        slate::TEXT_SECONDARY,
                                                                    )),
                                                            ),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(11.))
                                                    .text_color(color(slate::TEXT_TERTIARY))
                                                    .child(time_label),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .truncate()
                                    .text_size(px(13.))
                                    .font_weight(if unread {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .text_color(color(slate::TEXT_PRIMARY))
                                    .child(subject),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .truncate()
                                    .text_size(px(12.))
                                    .text_color(color(slate::TEXT_SECONDARY))
                                    .child(snippet),
                            ),
                    ),
            );

        Some(item)
    }
}

pub struct ThreadListView {
    app_state: Entity<AppState>,
    list_state: Entity<ListState<ThreadListDelegate>>,
    search_input: Entity<InputState>,
    _subscriptions: Vec<Subscription>,
}

impl ThreadListView {
    pub fn new(app_state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let delegate = ThreadListDelegate {
            app_state: app_state.clone(),
            selected_index: None,
        };
        let list_state = cx.new(|cx| ListState::new(delegate, window, cx).searchable(false));
        let search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search all mail FTS5 (/)"));

        let list_sub = cx.subscribe_in(&list_state, window, {
            let app_state = app_state.clone();
            move |_, _, event: &ListEvent, _window, cx| match event {
                ListEvent::Select(ix) => {
                    app_state.update(cx, |state, cx| {
                        state.model.select_index(ix.row);
                        state.sync_children(cx);
                    });
                }
                ListEvent::Confirm(ix) => {
                    app_state.update(cx, |state, cx| {
                        state.model.select_index(ix.row);
                        state.model.open_selected();
                        state.sync_children(cx);
                    });
                }
                ListEvent::Cancel => {}
            }
        });

        let search_sub = cx.subscribe_in(&search_input, window, {
            let app_state = app_state.clone();
            move |_, input, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    let query = input.read(cx).value().to_string();
                    app_state.update(cx, |state, cx| {
                        state.set_search_query_debounced(query, cx);
                    });
                }
            }
        });

        let thread_list_entity = app_state.read(cx).thread_list.clone();
        let state_sub = cx.observe_in(&thread_list_entity, window, |this, _, window, cx| {
            this.sync_search_input_from_model(window, cx);
            this.sync_list_selection(window, cx);
            cx.notify();
        });

        let sidebar_entity = app_state.read(cx).sidebar.clone();
        let sidebar_sub = cx.observe(&sidebar_entity, |_, _, cx| cx.notify());

        Self {
            app_state,
            list_state,
            search_input,
            _subscriptions: vec![list_sub, search_sub, state_sub, sidebar_sub],
        }
    }

    pub fn focus_list(&self, window: &mut Window, cx: &mut App) {
        self.list_state.focus_handle(cx).focus(window, cx);
    }

    pub fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.app_state.update(cx, |state, cx| {
            state.model.list.search_open = true;
            state.sync_children(cx);
        });
        self.search_input.focus_handle(cx).focus(window, cx);
    }

    pub fn is_search_focused(&self, window: &Window, cx: &App) -> bool {
        self.search_input.focus_handle(cx).is_focused(window)
    }

    pub fn clear_or_close_search(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let query_non_empty = !self.search_input.read(cx).value().trim().is_empty();
        if query_non_empty {
            self.search_input
                .update(cx, |input, cx| input.set_value("", window, cx));
            self.app_state.update(cx, |state, cx| {
                state.set_search_query_debounced(String::new(), cx);
            });
            return true;
        }

        if self.is_search_focused(window, cx) || self.app_state.read(cx).model.list.search_open {
            self.app_state.update(cx, |state, cx| {
                state.model.list.search_open = false;
                state.sync_children(cx);
            });
            self.focus_list(window, cx);
            return true;
        }

        false
    }

    fn sync_search_input_from_model(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let model_query = self.app_state.read(cx).model.list.search_query.clone();
        let input_query = self.search_input.read(cx).value().to_string();
        if model_query.is_empty() && !input_query.is_empty() {
            self.search_input
                .update(cx, |input, cx| input.set_value("", window, cx));
        }
    }

    pub fn sync_list_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selected_row = self.app_state.read(cx).model.list.selected_index;
        let target_ix = selected_row.map(IndexPath::new);
        self.list_state.update(cx, |list, cx| {
            if list.selected_index() != target_ix {
                list.set_selected_index(target_ix, window, cx);
            }
            if let Some(ix) = target_ix {
                list.scroll_to_item(ix, ScrollStrategy::Nearest, window, cx);
            }
            cx.notify();
        });
    }
}

impl Focusable for ThreadListView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.list_state.focus_handle(cx)
    }
}

impl Render for ThreadListView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let model = &self.app_state.read(cx).model;
        let is_searching = !model.list.search_query.trim().is_empty();
        let title = if is_searching {
            format!("Search: {}", model.list.search_query.trim())
        } else {
            model.sidebar.active_filter.title().to_string()
        };
        let count = model.threads.len();
        let is_busy = matches!(model.status, SyncStatus::Syncing { .. }) || model.list.search_loading;
        let show_search = model.list.search_open || is_searching;
        let status_strip: Option<(String, bool)> = match &model.status {
            SyncStatus::Offline { reason } => Some((reason.clone(), model.list.has_credentials)),
            SyncStatus::Error(err) => Some((format!("Sync error: {err}"), model.list.has_credentials)),
            _ => None,
        };

        let header: AnyElement = h_flex()
            .w_full()
            .h(px(44.))
            .flex_shrink_0()
            .px_3p5()
            .items_center()
            .justify_between()
            .border_b_1()
            .border_color(color(slate::HAIRLINE))
            .bg(color(slate::PANE))
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(color(slate::TEXT_PRIMARY))
                            .truncate()
                            .child(title),
                    )
                    .child(
                        div()
                            .px_1p5()
                            .py(px(1.))
                            .rounded(px(4.))
                            .bg(color(slate::HOVER))
                            .text_size(px(11.))
                            .text_color(color(slate::TEXT_SECONDARY))
                            .child(count.to_string()),
                    ),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap_1()
                    .when(is_busy, |row| {
                        row.child(Spinner::new().with_size(Size::Small).color(color(slate::ACCENT)))
                    })
                    .child(
                        Button::new("list-sync-now")
                            .ghost()
                            .small()
                            .icon(Icon::new(KitIcon::RefreshCw).size_3p5())
                            .tooltip("Sync Gmail now")
                            .on_click(|_, window, cx| {
                                window.dispatch_action(Box::new(SyncNow), cx);
                            }),
                    )
                    .child(
                        Button::new("list-search-toggle")
                            .ghost()
                            .small()
                            .icon(Icon::new(KitIcon::Search).size_3p5())
                            .tooltip("Search synced mail (/)")
                            .on_click(|_, window, cx| {
                                window.dispatch_action(Box::new(FocusSearch), cx);
                            }),
                    ),
            )
            .into_any_element();

        v_flex()
            .id("thread-list-pane")
            .size_full()
            .bg(color(slate::PANE))
            .child(header)
            .when_some(status_strip, |this, (msg, can_retry)| {
                this.child(
                    h_flex()
                        .w_full()
                        .flex_shrink_0()
                        .px_3()
                        .py_1p5()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .bg(color(slate::CANVAS))
                        .border_b_1()
                        .border_color(color(slate::HAIRLINE))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(11.))
                                .text_color(color(slate::TEXT_SECONDARY))
                                .child(msg),
                        )
                        .when(can_retry, |row| {
                            row.child(
                                Button::new("offline-retry-sync")
                                    .ghost()
                                    .small()
                                    .label("Retry")
                                    .text_color(color(slate::ACCENT))
                                    .on_click(|_, window, cx| {
                                        window.dispatch_action(Box::new(SyncNow), cx);
                                    }),
                            )
                        }),
                )
            })
            .when(show_search, |this| {
                this.child(
                    div()
                        .w_full()
                        .flex_shrink_0()
                        .px_2p5()
                        .py_1p5()
                        .bg(color(slate::CANVAS))
                        .border_b_1()
                        .border_color(color(slate::HAIRLINE))
                        .child(
                            Input::new(&self.search_input)
                                .small()
                                .prefix(
                                    Icon::new(KitIcon::Search)
                                        .size_3p5()
                                        .text_color(color(slate::TEXT_TERTIARY)),
                                )
                                .cleanable(true),
                        ),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .key_context(MAIL_NAV_CONTEXT)
                    .child(List::new(&self.list_state).size_full()),
            )
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;
    use mail_core::model::{Thread, ThreadSummary};

    use super::{format_sender_name, format_snippet_line, format_thread_time_relative};

    #[test]
    fn row_formatting_extracts_sender_falls_back_snippet_and_formats_dates() {
        assert_eq!(
            format_sender_name(&["\"Maya Lin\" <maya@linear.dev>".into()]),
            "Maya Lin"
        );
        assert_eq!(format_sender_name(&["bob@acme.io".into()]), "bob@acme.io");
        assert_eq!(format_sender_name(&[]), "Unknown");

        let summary = ThreadSummary {
            thread: Thread {
                id: 1,
                account_id: 1,
                gmail_thread_id: None,
                subject: "Roadmap".into(),
                last_message_at: 1000,
                unread_count: 1,
                starred: false,
            },
            message_count: 1,
            participants: vec!["Alice <a@b.c>".into()],
            snippet: String::new(),
            labels: vec![],
            has_attachments: false,
        };
        assert_eq!(format_snippet_line(&summary), "Roadmap");

        let now = chrono::Local
            .with_ymd_and_hms(2026, 12, 4, 15, 0, 0)
            .unwrap();
        let today = chrono::Local
            .with_ymd_and_hms(2026, 12, 4, 9, 41, 0)
            .unwrap();
        let yest = chrono::Local
            .with_ymd_and_hms(2026, 12, 3, 21, 0, 0)
            .unwrap();
        let older = chrono::Local
            .with_ymd_and_hms(2026, 11, 18, 12, 0, 0)
            .unwrap();
        assert_eq!(format_thread_time_relative(today, now), "9:41 AM");
        assert_eq!(format_thread_time_relative(yest, now), "Yesterday");
        assert_eq!(format_thread_time_relative(older, now), "Nov 18");
    }
}
