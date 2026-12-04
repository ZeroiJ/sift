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

use crate::keymap::{FocusSearch, MAIL_NAV_CONTEXT, ToggleLoadingPreview};
use crate::state::AppState;
use crate::theme::{color, slate};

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
            .visible_ids
            .len()
    }

    fn loading(&self, cx: &App) -> bool {
        self.app_state.read(cx).thread_list.read(cx).is_loading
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
        let app = self.app_state.read(cx);
        let view_title = app.store.sidebar.active_filter.title().to_string();
        let has_query = !app.store.list.search_query.trim().is_empty();
        let description = if has_query {
            format!(
                "No conversations matched \"{}\" in {}.",
                app.store.list.search_query.trim(),
                view_title
            )
        } else {
            format!("All caught up in {view_title}.")
        };

        div().size_full().flex().items_center().justify_center().p_4().child(
            Empty::new().header(
                EmptyHeader::new()
                    .media(
                        EmptyMedia::new()
                            .with_variant(EmptyMediaVariant::Icon)
                            .child(Icon::new(KitIcon::Inbox).size_5()),
                    )
                    .title(EmptyTitle::new().child(format!("Nothing in {view_title}")))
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
        let app = self.app_state.read(cx);
        let thread_id = app.store.list.visible_ids.get(ix.row).copied()?;
        let thread = app.store.threads.iter().find(|t| t.id() == thread_id)?;

        let is_selected = app.store.list.selected_index == Some(ix.row);
        let unread = thread.is_unread();
        let starred = thread.is_starred();
        let sender = thread.primary_sender().to_string();
        let subject = thread.summary.thread.subject.clone();
        let snippet = thread.summary.snippet.clone();
        let msg_count = thread.summary.message_count;
        let has_attachments = thread.has_attachments;
        let time_label = thread.time_label;

        let row_group: SharedString = format!("thread-row-{thread_id}").into();
        let star_state = self.app_state.clone();
        let archive_state = self.app_state.clone();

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
                    // Unread indicator dot
                    .child(
                        div()
                            .w(px(6.))
                            .h(px(6.))
                            .mt(px(6.))
                            .flex_shrink_0()
                            .rounded_full()
                            .when(unread, |dot| dot.bg(color(slate::ACCENT))),
                    )
                    // Main text block
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_0p5()
                            // Line 1: Sender + attachments + count + hover actions + time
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
                                            // Inline star/archive actions (visible on hover; star stays visible if starred)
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
                                                            .on_click(move |_, _, cx| {
                                                                star_state.update(
                                                                    cx,
                                                                    |state, cx| {
                                                                        state
                                                                            .store
                                                                            .toggle_star_by_id(
                                                                                thread_id,
                                                                            );
                                                                        state.sync_children(cx);
                                                                    },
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
                                                            .on_click(move |_, _, cx| {
                                                                archive_state.update(
                                                                    cx,
                                                                    |state, cx| {
                                                                        state
                                                                            .store
                                                                            .archive_by_id(
                                                                                thread_id,
                                                                            );
                                                                        state.sync_children(cx);
                                                                    },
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
                            // Line 2: Subject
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
                            // Line 3: Muted snippet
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
            selected_index: Some(IndexPath::new(0)),
        };
        let list_state = cx.new(|cx| ListState::new(delegate, window, cx).searchable(false));
        let search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Filter conversations (/)"));

        let list_sub = cx.subscribe_in(&list_state, window, {
            let app_state = app_state.clone();
            move |_, _, event: &ListEvent, _window, cx| match event {
                ListEvent::Select(ix) => {
                    app_state.update(cx, |state, cx| {
                        state.store.select_index(ix.row);
                        state.sync_children(cx);
                    });
                }
                ListEvent::Confirm(ix) => {
                    app_state.update(cx, |state, cx| {
                        state.store.select_index(ix.row);
                        state.store.open_selected();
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
                        state.store.set_search_query(query);
                        state.sync_children(cx);
                    });
                }
            }
        });

        let thread_list_entity = app_state.read(cx).thread_list.clone();
        let state_sub = cx.observe_in(&thread_list_entity, window, |this, _, window, cx| {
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
            state.store.list.search_open = true;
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
                state.store.set_search_query(String::new());
                state.sync_children(cx);
            });
            return true;
        }

        if self.is_search_focused(window, cx) || self.app_state.read(cx).store.list.search_open {
            self.app_state.update(cx, |state, cx| {
                state.store.list.search_open = false;
                state.sync_children(cx);
            });
            self.focus_list(window, cx);
            return true;
        }

        false
    }

    pub fn sync_list_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selected_row = self.app_state.read(cx).store.list.selected_index;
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
        let app = self.app_state.read(cx);
        let title = app.store.sidebar.active_filter.title().to_string();
        let count = app.store.list.visible_ids.len();
        let is_loading = app.store.list.is_loading;
        let show_search =
            app.store.list.search_open || !app.store.list.search_query.trim().is_empty();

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
                    .when(is_loading, |row| {
                        row.child(Spinner::new().with_size(Size::Small).color(color(slate::ACCENT)))
                    })
                    .child(
                        Button::new("list-loading-preview")
                            .ghost()
                            .small()
                            .icon(Icon::new(KitIcon::Loader).size_3p5())
                            .tooltip("Toggle loading skeleton preview")
                            .on_click(|_, window, cx| {
                                window.dispatch_action(Box::new(ToggleLoadingPreview), cx);
                            }),
                    )
                    .child(
                        Button::new("list-search-toggle")
                            .ghost()
                            .small()
                            .icon(Icon::new(KitIcon::Search).size_3p5())
                            .tooltip("Filter conversations (/)")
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
            // Search box lives outside MAIL_NAV_CONTEXT so typing never triggers single-key shortcuts.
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
