use gpui_kit::{
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, Render, Styled as _, Subscription, Window, div, hsla, px,
};
use gpui_kit::assets::IconName as KitIcon;
use gpui_kit::component::{
    Icon, Sizable as _, Size,
    command::{Command, CommandGroup, CommandItem, CommandState},
};

use crate::keymap::{
    ArchiveSelected, ComposePlaceholder, FocusReply, FocusSearch, GoAllMail, GoDrafts, GoInbox,
    GoSent, GoStarred, GoUnread, SelectNextThread, SelectPrevThread, SyncNow, ToggleSidebarExpand,
    ToggleStarSelected, ToggleUnreadSelected,
};
use crate::state::AppState;
use crate::theme::{color, slate};

pub struct CommandPaletteView {
    app_state: Entity<AppState>,
    command_state: Entity<CommandState>,
    _subscriptions: Vec<Subscription>,
}

impl CommandPaletteView {
    pub fn new(app_state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let command_state = cx.new(|cx| CommandState::new(window, cx));
        let palette_entity = app_state.read(cx).command_palette.clone();
        let sub = cx.observe_in(&palette_entity, window, |this, entity, window, cx| {
            let is_open = entity.read(cx).is_open;
            if is_open {
                this.command_state.update(cx, |cmd, cx| {
                    cmd.set_query("", window, cx);
                    cmd.focus(window, cx);
                });
            }
            cx.notify();
        });

        Self {
            app_state,
            command_state,
            _subscriptions: vec![sub],
        }
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        let palette_entity = self.app_state.read(cx).command_palette.clone();
        palette_entity.update(cx, |p, cx| {
            if p.is_open {
                p.is_open = false;
                cx.notify();
            }
        });
    }
}

impl Render for CommandPaletteView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_open = self.app_state.read(cx).command_palette.read(cx).is_open;
        if !is_open {
            return div().into_any_element();
        }

        let backdrop_view = cx.entity().clone();
        let cancel_view = cx.entity().clone();
        let confirm_view = cx.entity().clone();

        div()
            .id("command-palette-backdrop")
            .absolute()
            .inset_0()
            .flex()
            .justify_center()
            .items_start()
            .pt(px(84.))
            .bg(hsla(0., 0., 0., 0.14))
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                backdrop_view.update(cx, |view, cx| view.close(cx));
            })
            .child(
                div()
                    .id("command-palette-card")
                    .w(px(520.))
                    .max_w_full()
                    .mx_4()
                    .rounded(px(8.))
                    .bg(color(slate::PANE))
                    .border_1()
                    .border_color(color(slate::HAIRLINE))
                    .shadow_lg()
                    .overflow_hidden()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .child(
                        Command::new(&self.command_state)
                            .with_size(Size::Medium)
                            .max_h(px(340.))
                            .highlight_matches(true)
                            .bordered(false)
                            .placeholder("Jump to view or run a mail command...")
                            .on_cancel(move |_, cx| {
                                cancel_view.update(cx, |view, cx| view.close(cx));
                            })
                            .on_confirm(move |_, _, cx| {
                                confirm_view.update(cx, |view, cx| view.close(cx));
                            })
                            .group(
                                CommandGroup::new()
                                    .label("Sync & Search")
                                    .item(
                                        CommandItem::new()
                                            .label("Sync mailbox now")
                                            .icon(Icon::new(KitIcon::RefreshCw).size_4())
                                            .keywords(["sync", "refresh", "imap"])
                                            .action(Box::new(SyncNow)),
                                    )
                                    .item(
                                        CommandItem::new()
                                            .label("Search all mail (FTS5)")
                                            .icon(Icon::new(KitIcon::Search).size_4())
                                            .keywords(["search", "find", "/"])
                                            .action(Box::new(FocusSearch)),
                                    ),
                            )
                            .group(
                                CommandGroup::new()
                                    .label("Navigation")
                                    .item(
                                        CommandItem::new()
                                            .label("Go to Inbox")
                                            .icon(Icon::new(KitIcon::Inbox).size_4())
                                            .action(Box::new(GoInbox)),
                                    )
                                    .item(
                                        CommandItem::new()
                                            .label("Go to Unread")
                                            .icon(Icon::new(KitIcon::Mail).size_4())
                                            .action(Box::new(GoUnread)),
                                    )
                                    .item(
                                        CommandItem::new()
                                            .label("Go to Starred")
                                            .icon(Icon::new(KitIcon::Star).size_4())
                                            .action(Box::new(GoStarred)),
                                    )
                                    .item(
                                        CommandItem::new()
                                            .label("Go to Sent")
                                            .icon(Icon::new(KitIcon::Send).size_4())
                                            .action(Box::new(GoSent)),
                                    )
                                    .item(
                                        CommandItem::new()
                                            .label("Go to Drafts")
                                            .icon(Icon::new(KitIcon::FileText).size_4())
                                            .action(Box::new(GoDrafts)),
                                    )
                                    .item(
                                        CommandItem::new()
                                            .label("Go to All Mail")
                                            .icon(Icon::new(KitIcon::Layers).size_4())
                                            .action(Box::new(GoAllMail)),
                                    )
                                    .item(
                                        CommandItem::new()
                                            .label("Next conversation")
                                            .icon(Icon::new(KitIcon::ArrowDown).size_4())
                                            .action(Box::new(SelectNextThread)),
                                    )
                                    .item(
                                        CommandItem::new()
                                            .label("Previous conversation")
                                            .icon(Icon::new(KitIcon::ArrowUp).size_4())
                                            .action(Box::new(SelectPrevThread)),
                                    ),
                            )
                            .group(
                                CommandGroup::new()
                                    .label("Placeholders (C4 / C5)")
                                    .item(
                                        CommandItem::new()
                                            .label("Archive conversation (C4)")
                                            .icon(Icon::new(KitIcon::Archive).size_4())
                                            .action(Box::new(ArchiveSelected)),
                                    )
                                    .item(
                                        CommandItem::new()
                                            .label("Toggle star (C4)")
                                            .icon(Icon::new(KitIcon::Star).size_4())
                                            .action(Box::new(ToggleStarSelected)),
                                    )
                                    .item(
                                        CommandItem::new()
                                            .label("Toggle read / unread (C4)")
                                            .icon(Icon::new(KitIcon::Mail).size_4())
                                            .action(Box::new(ToggleUnreadSelected)),
                                    )
                                    .item(
                                        CommandItem::new()
                                            .label("Reply placeholder (C5)")
                                            .icon(Icon::new(KitIcon::Reply).size_4())
                                            .action(Box::new(FocusReply)),
                                    )
                                    .item(
                                        CommandItem::new()
                                            .label("Compose draft placeholder (C5)")
                                            .icon(Icon::new(KitIcon::SquarePen).size_4())
                                            .action(Box::new(ComposePlaceholder)),
                                    ),
                            )
                            .group(
                                CommandGroup::new().label("Layout").item(
                                    CommandItem::new()
                                        .label("Toggle expanded sidebar")
                                        .icon(Icon::new(KitIcon::PanelLeft).size_4())
                                        .action(Box::new(ToggleSidebarExpand)),
                                ),
                            ),
                    ),
            )
            .into_any_element()
    }
}
