use gpui_kit::{
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    Render, StatefulInteractiveElement as _, Styled as _, Window, div, prelude::FluentBuilder as _,
    px,
};
use gpui_kit::component::{
    h_flex,
    resizable::{ResizableState, h_resizable, resizable_panel},
    v_flex,
};

use crate::keymap::{
    APP_CONTEXT, ArchiveSelected, ComposePlaceholder, EscapeShell, FocusReply, FocusSearch,
    GoAllMail, GoDrafts, GoInbox, GoSent, GoStarred, GoUnread, OpenThread, SelectNextThread,
    SelectPrevThread, ToggleCommandPalette, ToggleLoadingPreview, ToggleSidebarExpand,
    ToggleStarSelected, ToggleUnreadSelected, UndoArchive,
};
use crate::mock::SidebarFilter;
use crate::state::AppState;
use crate::theme::{color, slate};
use crate::views::command_palette::CommandPaletteView;
use crate::views::reader::ReaderView;
use crate::views::sidebar::SidebarView;
use crate::views::thread_list::ThreadListView;

pub const NARROW_BREAKPOINT_PX: f32 = 900.0;

pub fn is_narrow_viewport(width_px: f32) -> bool {
    width_px < NARROW_BREAKPOINT_PX
}

pub struct AppRoot {
    app_state: Entity<AppState>,
    sidebar: Entity<SidebarView>,
    thread_list: Entity<ThreadListView>,
    reader: Entity<ReaderView>,
    command_palette: Entity<CommandPaletteView>,
    resizable_state: Entity<ResizableState>,
}

impl AppRoot {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let app_state = cx.new(AppState::new);
        let sidebar = cx.new(|cx| SidebarView::new(app_state.clone(), cx));
        let thread_list = cx.new(|cx| ThreadListView::new(app_state.clone(), window, cx));
        let reader = cx.new(|cx| ReaderView::new(app_state.clone(), window, cx));
        let command_palette = cx.new(|cx| CommandPaletteView::new(app_state.clone(), window, cx));
        let resizable_state = cx.new(|_| ResizableState::default());

        let reader_entity = app_state.read(cx).reader.clone();
        cx.observe(&reader_entity, |_, _, cx| cx.notify()).detach();
        let list_entity = app_state.read(cx).thread_list.clone();
        cx.observe(&list_entity, |_, _, cx| cx.notify()).detach();

        // Ensure keyboard navigation works immediately on launch without requiring an initial click.
        let initial_list = thread_list.clone();
        window.defer(cx, move |window, cx| {
            initial_list.update(cx, |view, cx| view.focus_list(window, cx));
        });

        Self {
            app_state,
            sidebar,
            thread_list,
            reader,
            command_palette,
            resizable_state,
        }
    }

    fn switch_filter(
        &mut self,
        filter: SidebarFilter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.app_state.update(cx, |state, cx| {
            state.store.select_filter(filter);
            state.sync_children(cx);
        });
        self.thread_list
            .update(cx, |view, cx| view.sync_list_selection(window, cx));
        self.thread_list
            .update(cx, |view, cx| view.focus_list(window, cx));
    }

    fn on_select_next(
        &mut self,
        _: &SelectNextThread,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.app_state.update(cx, |state, cx| {
            state.store.select_next();
            state.sync_children(cx);
        });
        self.thread_list
            .update(cx, |view, cx| view.sync_list_selection(window, cx));
    }

    fn on_select_prev(
        &mut self,
        _: &SelectPrevThread,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.app_state.update(cx, |state, cx| {
            state.store.select_prev();
            state.sync_children(cx);
        });
        self.thread_list
            .update(cx, |view, cx| view.sync_list_selection(window, cx));
    }

    fn on_open_thread(&mut self, _: &OpenThread, window: &mut Window, cx: &mut Context<Self>) {
        self.app_state.update(cx, |state, cx| {
            state.store.open_selected();
            state.sync_children(cx);
        });
        if is_narrow_viewport(f32::from(window.viewport_size().width)) {
            self.reader.update(cx, |view, cx| view.focus_body(window, cx));
        }
    }

    fn on_archive_selected(
        &mut self,
        _: &ArchiveSelected,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.app_state.update(cx, |state, cx| {
            state.store.archive_selected();
            state.sync_children(cx);
        });
        self.thread_list
            .update(cx, |view, cx| view.sync_list_selection(window, cx));
    }

    fn on_undo_archive(&mut self, _: &UndoArchive, window: &mut Window, cx: &mut Context<Self>) {
        self.app_state.update(cx, |state, cx| {
            state.store.undo_archive();
            state.sync_children(cx);
        });
        self.thread_list
            .update(cx, |view, cx| view.sync_list_selection(window, cx));
    }

    fn on_toggle_star(
        &mut self,
        _: &ToggleStarSelected,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.app_state.update(cx, |state, cx| {
            state.store.toggle_star_selected();
            state.sync_children(cx);
        });
    }

    fn on_toggle_unread(
        &mut self,
        _: &ToggleUnreadSelected,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.app_state.update(cx, |state, cx| {
            state.store.toggle_unread_selected();
            state.sync_children(cx);
        });
    }

    fn on_focus_reply(&mut self, _: &FocusReply, window: &mut Window, cx: &mut Context<Self>) {
        self.app_state.update(cx, |state, cx| {
            state.store.open_selected();
            state.sync_children(cx);
        });
        self.reader
            .update(cx, |view, cx| view.focus_reply(window, cx));
    }

    fn on_compose_placeholder(
        &mut self,
        _: &ComposePlaceholder,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.app_state.update(cx, |state, cx| {
            state.store.status_banner = Some("Compose drawer unlocks in Checkpoint 5".into());
            state.sync_children(cx);
        });
    }

    fn on_focus_search(&mut self, _: &FocusSearch, window: &mut Window, cx: &mut Context<Self>) {
        self.app_state.update(cx, |state, cx| {
            state.store.reader.narrow_showing_reader = false;
            state.sync_children(cx);
        });
        self.thread_list
            .update(cx, |view, cx| view.focus_search(window, cx));
    }

    fn on_toggle_command_palette(
        &mut self,
        _: &ToggleCommandPalette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let palette_entity = self.app_state.read(cx).command_palette.clone();
        let mut was_open = false;
        palette_entity.update(cx, |palette, cx| {
            was_open = palette.is_open;
            palette.is_open = !palette.is_open;
            cx.notify();
        });
        if was_open {
            self.thread_list
                .update(cx, |view, cx| view.focus_list(window, cx));
        }
    }

    fn on_toggle_loading_preview(
        &mut self,
        _: &ToggleLoadingPreview,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.app_state.update(cx, |state, cx| {
            state.store.list.is_loading = !state.store.list.is_loading;
            state.store.status_banner = Some(
                if state.store.list.is_loading {
                    "Previewing loading skeleton state"
                } else {
                    "Exited loading preview"
                }
                .into(),
            );
            state.sync_children(cx);
        });
    }

    fn on_toggle_sidebar_expand(
        &mut self,
        _: &ToggleSidebarExpand,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.app_state.update(cx, |state, cx| {
            state.store.sidebar.expanded = !state.store.sidebar.expanded;
            state.sync_children(cx);
        });
    }

    fn on_go_inbox(&mut self, _: &GoInbox, window: &mut Window, cx: &mut Context<Self>) {
        self.switch_filter(SidebarFilter::Inbox, window, cx);
    }

    fn on_go_unread(&mut self, _: &GoUnread, window: &mut Window, cx: &mut Context<Self>) {
        self.switch_filter(SidebarFilter::Unread, window, cx);
    }

    fn on_go_starred(&mut self, _: &GoStarred, window: &mut Window, cx: &mut Context<Self>) {
        self.switch_filter(SidebarFilter::Starred, window, cx);
    }

    fn on_go_sent(&mut self, _: &GoSent, window: &mut Window, cx: &mut Context<Self>) {
        self.switch_filter(SidebarFilter::Sent, window, cx);
    }

    fn on_go_drafts(&mut self, _: &GoDrafts, window: &mut Window, cx: &mut Context<Self>) {
        self.switch_filter(SidebarFilter::Drafts, window, cx);
    }

    fn on_go_all_mail(&mut self, _: &GoAllMail, window: &mut Window, cx: &mut Context<Self>) {
        self.switch_filter(SidebarFilter::AllMail, window, cx);
    }

    fn on_escape_shell(&mut self, _: &EscapeShell, window: &mut Window, cx: &mut Context<Self>) {
        let palette_entity = self.app_state.read(cx).command_palette.clone();
        if palette_entity.read(cx).is_open {
            palette_entity.update(cx, |p, cx| {
                p.is_open = false;
                cx.notify();
            });
            self.thread_list
                .update(cx, |view, cx| view.focus_list(window, cx));
            return;
        }

        if self
            .thread_list
            .update(cx, |view, cx| view.clear_or_close_search(window, cx))
        {
            return;
        }

        let reply_focused = self.reader.read(cx).is_reply_focused(window, cx);
        let reply_open = self.app_state.read(cx).store.reader.reply_open;
        if reply_focused || reply_open {
            self.app_state.update(cx, |state, cx| {
                state.store.reader.reply_open = false;
                state.sync_children(cx);
            });
            self.thread_list
                .update(cx, |view, cx| view.focus_list(window, cx));
            return;
        }

        let narrow = is_narrow_viewport(f32::from(window.viewport_size().width));
        let showing_reader = self
            .app_state
            .read(cx)
            .store
            .reader
            .narrow_showing_reader;
        if narrow && showing_reader {
            self.app_state.update(cx, |state, cx| {
                state.store.reader.narrow_showing_reader = false;
                state.sync_children(cx);
            });
            self.thread_list
                .update(cx, |view, cx| view.focus_list(window, cx));
            return;
        }

        if self.app_state.read(cx).store.status_banner.is_some() {
            self.app_state.update(cx, |state, cx| {
                state.store.status_banner = None;
                state.sync_children(cx);
            });
        }
    }
}

impl Render for AppRoot {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let narrow = is_narrow_viewport(f32::from(window.viewport_size().width));
        self.reader
            .update(cx, |view, _| view.set_narrow_mode(narrow));

        let narrow_showing_reader = self
            .app_state
            .read(cx)
            .store
            .reader
            .narrow_showing_reader;
        let last_archived = self.app_state.read(cx).store.last_archived_id.is_some();
        let status_banner = self.app_state.read(cx).store.status_banner.clone();

        v_flex()
            .id("sift-root")
            .size_full()
            .relative()
            .bg(color(slate::CANVAS))
            .key_context(APP_CONTEXT)
            .on_action(cx.listener(Self::on_select_next))
            .on_action(cx.listener(Self::on_select_prev))
            .on_action(cx.listener(Self::on_open_thread))
            .on_action(cx.listener(Self::on_archive_selected))
            .on_action(cx.listener(Self::on_undo_archive))
            .on_action(cx.listener(Self::on_toggle_star))
            .on_action(cx.listener(Self::on_toggle_unread))
            .on_action(cx.listener(Self::on_focus_reply))
            .on_action(cx.listener(Self::on_compose_placeholder))
            .on_action(cx.listener(Self::on_focus_search))
            .on_action(cx.listener(Self::on_toggle_command_palette))
            .on_action(cx.listener(Self::on_toggle_loading_preview))
            .on_action(cx.listener(Self::on_toggle_sidebar_expand))
            .on_action(cx.listener(Self::on_go_inbox))
            .on_action(cx.listener(Self::on_go_unread))
            .on_action(cx.listener(Self::on_go_starred))
            .on_action(cx.listener(Self::on_go_sent))
            .on_action(cx.listener(Self::on_go_drafts))
            .on_action(cx.listener(Self::on_go_all_mail))
            .on_action(cx.listener(Self::on_escape_shell))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    // Collapse to single pane (list-only unless user opens a thread) below 900px.
                    .when(narrow, |this| {
                        this.child(
                            div()
                                .flex_1()
                                .h_full()
                                .min_w_0()
                                .child(if narrow_showing_reader {
                                    self.reader.clone().into_any_element()
                                } else {
                                    self.thread_list.clone().into_any_element()
                                }),
                        )
                    })
                    .when(!narrow, |this| {
                        this.child(self.sidebar.clone()).child(
                            div().flex_1().h_full().min_w_0().child(
                                h_resizable("sift-panes")
                                    .with_state(&self.resizable_state)
                                    .child(
                                        resizable_panel()
                                            .fixed()
                                            .size(px(360.))
                                            .size_range(px(320.)..px(420.))
                                            .child(self.thread_list.clone()),
                                    )
                                    .child(resizable_panel().child(self.reader.clone())),
                            ),
                        )
                    }),
            )
            // Undo / status floating pill (popover-only subtle shadow)
            .when_some(status_banner, |this, msg| {
                this.child(
                    h_flex()
                        .id("status-toast")
                        .absolute()
                        .bottom(px(58.))
                        .left_1_2()
                        .px_3()
                        .py_1p5()
                        .gap_2p5()
                        .items_center()
                        .rounded(px(8.))
                        .bg(color(slate::TEXT_PRIMARY))
                        .text_color(color(slate::PANE))
                        .shadow_md()
                        .text_size(px(12.))
                        .child(msg)
                        .when(last_archived, |toast| {
                            toast.child(
                                div()
                                    .id("status-undo")
                                    .px_1p5()
                                    .py_0p5()
                                    .rounded(px(4.))
                                    .bg(color(slate::ACCENT))
                                    .text_color(color(slate::PANE))
                                    .cursor_pointer()
                                    .on_click(|_, window, cx| {
                                        window.dispatch_action(Box::new(UndoArchive), cx);
                                    })
                                    .child("Undo"),
                            )
                        }),
                )
            })
            // Modal Cmd/Ctrl+K command palette overlay
            .child(self.command_palette.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::is_narrow_viewport;

    #[test]
    fn narrow_breakpoint_collapses_below_900px() {
        assert!(is_narrow_viewport(899.0));
        assert!(is_narrow_viewport(640.0));
        assert!(!is_narrow_viewport(900.0));
        assert!(!is_narrow_viewport(1280.0));
    }
}
