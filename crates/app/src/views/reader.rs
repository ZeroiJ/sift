use gpui_kit::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable, FontWeight,
    InteractiveElement as _, IntoElement, ParentElement as _, Render,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window, div,
    prelude::FluentBuilder as _, px,
};
use gpui_kit::assets::IconName as KitIcon;
use gpui_kit::base::TextSelectionHandle;
use gpui_kit::component::{
    Icon, Sizable as _, Size,
    avatar::Avatar,
    button::{Button, ButtonVariants as _},
    empty::{Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyMediaVariant, EmptyTitle},
    h_flex,
    input::{Input, InputState},
    scroll::ScrollableElement as _,
    v_flex,
};
use mail_core::sanitize::SanitizePolicy;
use mail_render::{Block, RenderedDocument, TextSpan, html_to_blocks};

use crate::keymap::{ArchiveSelected, EscapeShell, MAIL_NAV_CONTEXT, ToggleStarSelected, ToggleUnreadSelected};
use crate::mock::MockThread;
use crate::state::AppState;
use crate::theme::{color, slate};
use crate::views::block_view::render_blocks;

struct CachedMessageDoc {
    message_id: i64,
    doc: RenderedDocument,
}

pub struct ReaderView {
    app_state: Entity<AppState>,
    focus_handle: FocusHandle,
    reply_input: Entity<InputState>,
    cached_key: Option<(i64, bool)>,
    cached_docs: Vec<CachedMessageDoc>,
    selections: Vec<TextSelectionHandle>,
    narrow_mode: bool,
    _subscriptions: Vec<Subscription>,
}

impl ReaderView {
    pub fn new(app_state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let reply_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Reply placeholder (SMTP sending lands in C5)")
        });
        let reader_entity = app_state.read(cx).reader.clone();
        let sub = cx.observe(&reader_entity, |this, _, cx| {
            this.selections.clear();
            cx.notify();
        });

        Self {
            app_state,
            focus_handle: cx.focus_handle(),
            reply_input,
            cached_key: None,
            cached_docs: Vec::new(),
            selections: Vec::new(),
            narrow_mode: false,
            _subscriptions: vec![sub],
        }
    }

    pub fn set_narrow_mode(&mut self, narrow: bool) {
        self.narrow_mode = narrow;
    }

    pub fn focus_reply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.app_state.update(cx, |state, cx| {
            state.store.reader.reply_open = true;
            state.sync_children(cx);
        });
        self.reply_input.focus_handle(cx).focus(window, cx);
    }

    pub fn is_reply_focused(&self, window: &Window, cx: &App) -> bool {
        self.reply_input.focus_handle(cx).is_focused(window)
    }

    pub fn focus_body(&self, window: &mut Window, cx: &mut App) {
        self.focus_handle.focus(window, cx);
    }

    fn ensure_docs(&mut self, thread: &MockThread, allow_remote_images: bool) {
        let key = (thread.id(), allow_remote_images);
        if self.cached_key == Some(key) {
            return;
        }
        self.cached_docs = thread
            .messages
            .iter()
            .map(|msg| {
                let doc = if let Some(html) = &msg.body_html {
                    html_to_blocks(
                        html,
                        &SanitizePolicy {
                            allow_remote_images,
                            allowed_cids: None,
                        },
                    )
                    .unwrap_or_else(|_| plain_text_doc(msg.body_text.as_deref().unwrap_or("")))
                } else {
                    plain_text_doc(msg.body_text.as_deref().unwrap_or(""))
                };
                CachedMessageDoc {
                    message_id: msg.id,
                    doc,
                }
            })
            .collect();
        self.cached_key = Some(key);
        self.selections.clear();
    }
}

impl Focusable for ReaderView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for ReaderView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (thread_opt, allow_images, reply_open, status_banner) = {
            let app = self.app_state.read(cx);
            (
                app.store.selected_thread().cloned(),
                app.store.reader.allow_remote_images,
                app.store.reader.reply_open,
                app.store.status_banner.clone(),
            )
        };

        let Some(thread) = thread_opt else {
            return div()
                .id("reader-empty-pane")
                .size_full()
                .bg(color(slate::PANE))
                .key_context(MAIL_NAV_CONTEXT)
                .track_focus(&self.focus_handle)
                .child(
                    Empty::new().header(
                        EmptyHeader::new()
                            .media(
                                EmptyMedia::new()
                                    .with_variant(EmptyMediaVariant::Icon)
                                    .child(Icon::new(KitIcon::MailOpen).size_5()),
                            )
                            .title(EmptyTitle::new().child("Select a conversation"))
                            .description(EmptyDescription::new().child(
                                "Use j / k to browse threads or Ctrl/Cmd+K to open commands.",
                            )),
                    ),
                )
                .into_any_element();
        };

        self.ensure_docs(&thread, allow_images);
        let total_blocked_images: usize = self
            .cached_docs
            .iter()
            .map(|d| d.doc.blocked_remote_images)
            .sum();

        let subject = thread.summary.thread.subject.clone();
        let starred = thread.is_starred();
        let unread = thread.is_unread();
        let participants_line = thread.summary.participants.join(", ");
        let labels = thread.summary.labels.clone();

        let mut next_block_id = 0usize;
        let rendered_messages: Vec<_> = thread
            .messages
            .iter()
            .enumerate()
            .map(|(ix, msg)| {
                let doc = self
                    .cached_docs
                    .iter()
                    .find(|d| d.message_id == msg.id)
                    .map(|d| d.doc.blocks.as_slice())
                    .unwrap_or(&[]);
                let blocks = render_blocks(doc, &mut self.selections, &mut next_block_id, cx);
                let sender_raw = msg.from_addr.as_deref().unwrap_or("Unknown sender");
                let sender_display = sender_raw
                    .split('<')
                    .next()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(sender_raw)
                    .to_string();

                v_flex()
                    .id(("reader-message", ix))
                    .w_full()
                    .p_4()
                    .rounded(px(8.))
                    .bg(color(slate::PANE))
                    .border_1()
                    .border_color(color(slate::HAIRLINE))
                    .gap_3()
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_2p5()
                                    .min_w_0()
                                    .child(
                                        Avatar::new()
                                            .name(sender_display.clone())
                                            .with_size(Size::Size(px(26.)))
                                            .bg(color(slate::SELECTED))
                                            .text_color(color(slate::TEXT_PRIMARY)),
                                    )
                                    .child(
                                        v_flex()
                                            .min_w_0()
                                            .child(
                                                div()
                                                    .text_size(px(13.))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(color(slate::TEXT_PRIMARY))
                                                    .truncate()
                                                    .child(sender_display),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(11.))
                                                    .text_color(color(slate::TEXT_TERTIARY))
                                                    .truncate()
                                                    .child(format!(
                                                        "to {}",
                                                        msg.to_addrs.join(", ")
                                                    )),
                                            ),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_2()
                                    .flex_shrink_0()
                                    .when(msg.has_attachments, |row| {
                                        row.child(
                                            h_flex()
                                                .items_center()
                                                .gap_1()
                                                .px_2()
                                                .py_0p5()
                                                .rounded(px(4.))
                                                .bg(color(slate::HOVER))
                                                .border_1()
                                                .border_color(color(slate::HAIRLINE))
                                                .text_size(px(11.))
                                                .text_color(color(slate::TEXT_SECONDARY))
                                                .child(
                                                    Icon::new(KitIcon::Paperclip).size(px(11.)),
                                                )
                                                .child("Attachment"),
                                        )
                                    })
                                    .child(
                                        div()
                                            .text_size(px(11.))
                                            .text_color(color(slate::TEXT_TERTIARY))
                                            .child(thread.time_label),
                                    ),
                            ),
                    )
                    .child(v_flex().w_full().gap_2p5().children(blocks))
            })
            .collect();

        let toggle_images_state = self.app_state.clone();
        let open_reply_state = self.app_state.clone();

        v_flex()
            .id("reader-pane")
            .size_full()
            .bg(color(slate::PANE))
            // Reader header & body participate in single-key mail navigation.
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .key_context(MAIL_NAV_CONTEXT)
                    .track_focus(&self.focus_handle)
                    // Top header bar
                    .child(
                        v_flex()
                            .w_full()
                            .flex_shrink_0()
                            .px_6()
                            .py_3p5()
                            .gap_1p5()
                            .border_b_1()
                            .border_color(color(slate::HAIRLINE))
                            .child(
                                h_flex()
                                    .w_full()
                                    .items_center()
                                    .justify_between()
                                    .gap_3()
                                    .child(
                                        h_flex()
                                            .flex_1()
                                            .min_w_0()
                                            .items_center()
                                            .gap_2()
                                            .when(self.narrow_mode, |row| {
                                                row.child(
                                                    Button::new("reader-back")
                                                        .ghost()
                                                        .small()
                                                        .icon(
                                                            Icon::new(KitIcon::ArrowLeft).size_4(),
                                                        )
                                                        .tooltip("Back to thread list (Esc)")
                                                        .on_click(|_, window, cx| {
                                                            window.dispatch_action(
                                                                Box::new(EscapeShell),
                                                                cx,
                                                            );
                                                        }),
                                                )
                                            })
                                            .child(
                                                div()
                                                    .min_w_0()
                                                    .truncate()
                                                    .text_size(px(17.))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(color(slate::TEXT_PRIMARY))
                                                    .child(subject),
                                            ),
                                    )
                                    .child(
                                        h_flex()
                                            .flex_shrink_0()
                                            .items_center()
                                            .gap_1()
                                            .child(
                                                Button::new("reader-star")
                                                    .ghost()
                                                    .small()
                                                    .icon(
                                                        Icon::new(if starred {
                                                            KitIcon::StarFill
                                                        } else {
                                                            KitIcon::Star
                                                        })
                                                        .size_4()
                                                        .text_color(if starred {
                                                            color(slate::ACCENT)
                                                        } else {
                                                            color(slate::TEXT_SECONDARY)
                                                        }),
                                                    )
                                                    .tooltip("Star / unstar (s)")
                                                    .on_click(|_, window, cx| {
                                                        window.dispatch_action(
                                                            Box::new(ToggleStarSelected),
                                                            cx,
                                                        );
                                                    }),
                                            )
                                            .child(
                                                Button::new("reader-unread")
                                                    .ghost()
                                                    .small()
                                                    .icon(
                                                        Icon::new(if unread {
                                                            KitIcon::MailOpen
                                                        } else {
                                                            KitIcon::Mail
                                                        })
                                                        .size_4()
                                                        .text_color(color(slate::TEXT_SECONDARY)),
                                                    )
                                                    .tooltip("Toggle read / unread (u)")
                                                    .on_click(|_, window, cx| {
                                                        window.dispatch_action(
                                                            Box::new(ToggleUnreadSelected),
                                                            cx,
                                                        );
                                                    }),
                                            )
                                            .child(
                                                Button::new("reader-archive")
                                                    .ghost()
                                                    .small()
                                                    .icon(
                                                        Icon::new(KitIcon::Archive)
                                                            .size_4()
                                                            .text_color(color(
                                                                slate::TEXT_SECONDARY,
                                                            )),
                                                    )
                                                    .tooltip("Archive (e)")
                                                    .on_click(|_, window, cx| {
                                                        window.dispatch_action(
                                                            Box::new(ArchiveSelected),
                                                            cx,
                                                        );
                                                    }),
                                            ),
                                    ),
                            )
                            // Participants & labels metadata row
                            .child(
                                h_flex()
                                    .w_full()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .child(
                                        div()
                                            .min_w_0()
                                            .truncate()
                                            .text_size(px(12.))
                                            .text_color(color(slate::TEXT_SECONDARY))
                                            .child(participants_line),
                                    )
                                    .when(!labels.is_empty(), |row| {
                                        row.child(h_flex().gap_1().flex_shrink_0().children(
                                            labels.into_iter().map(|label| {
                                                div()
                                                    .px_1p5()
                                                    .py(px(1.))
                                                    .rounded(px(4.))
                                                    .bg(color(slate::HOVER))
                                                    .border_1()
                                                    .border_color(color(slate::HAIRLINE))
                                                    .text_size(px(11.))
                                                    .text_color(color(slate::TEXT_SECONDARY))
                                                    .child(label)
                                            }),
                                        ))
                                    }),
                            ),
                    )
                    // Blocked remote images bar
                    .when(total_blocked_images > 0, |this| {
                        this.child(
                            h_flex()
                                .w_full()
                                .flex_shrink_0()
                                .px_6()
                                .py_2()
                                .items_center()
                                .justify_between()
                                .bg(color(slate::ACCENT_TINT))
                                .border_b_1()
                                .border_color(color(slate::HAIRLINE))
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(color(slate::TEXT_PRIMARY))
                                        .child(format!(
                                            "{} remote image{} hidden to prevent tracking.",
                                            total_blocked_images,
                                            if total_blocked_images == 1 { "" } else { "s" }
                                        )),
                                )
                                .child(
                                    Button::new("reader-allow-images")
                                        .ghost()
                                        .small()
                                        .label("Show remote images")
                                        .text_color(color(slate::ACCENT))
                                        .on_click(move |_, _, cx| {
                                            toggle_images_state.update(cx, |state, cx| {
                                                state.store.reader.allow_remote_images =
                                                    !state.store.reader.allow_remote_images;
                                                state.sync_children(cx);
                                            });
                                        }),
                                ),
                        )
                    })
                    // Message thread body scroll container
                    .child(
                        div().flex_1().min_h_0().w_full().overflow_y_scrollbar().child(
                            v_flex()
                                .flex_shrink_0()
                                .w_full()
                                .max_w(px(760.))
                                .mx_auto()
                                .px_6()
                                .py_5()
                                .gap_4()
                                .children(rendered_messages),
                        ),
                    ),
            )
            // Pinned reply placeholder sits outside MAIL_NAV_CONTEXT so typing never triggers single-key shortcuts.
            .child(
                v_flex()
                    .w_full()
                    .flex_shrink_0()
                    .px_6()
                    .py_3()
                    .bg(color(slate::CANVAS))
                    .border_t_1()
                    .border_color(color(slate::HAIRLINE))
                    .gap_2()
                    .when_some(status_banner, |this, msg| {
                        this.child(
                            div()
                                .text_size(px(11.))
                                .text_color(color(slate::ACCENT))
                                .child(msg),
                        )
                    })
                    .when(!reply_open, |this| {
                        let entity = cx.entity().clone();
                        this.child(
                            h_flex()
                                .id("reply-placeholder-trigger")
                                .w_full()
                                .h(px(38.))
                                .px_3()
                                .items_center()
                                .justify_between()
                                .rounded(px(8.))
                                .bg(color(slate::PANE))
                                .border_1()
                                .border_color(color(slate::HAIRLINE))
                                .cursor_pointer()
                                .hover(|s| s.bg(color(slate::HOVER)))
                                .on_click(move |_, window, cx| {
                                    entity.update(cx, |view, cx| view.focus_reply(window, cx));
                                })
                                .child(
                                    h_flex()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            Icon::new(KitIcon::Reply)
                                                .size_3p5()
                                                .text_color(color(slate::TEXT_TERTIARY)),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(13.))
                                                .text_color(color(slate::TEXT_TERTIARY))
                                                .child("Reply to conversation..."),
                                        ),
                                )
                                .child(
                                    div()
                                        .px_1p5()
                                        .py(px(1.))
                                        .rounded(px(4.))
                                        .bg(color(slate::HOVER))
                                        .text_size(px(11.))
                                        .text_color(color(slate::TEXT_TERTIARY))
                                        .child("r"),
                                ),
                        )
                    })
                    .when(reply_open, |this| {
                        this.child(
                            v_flex()
                                .w_full()
                                .p_2p5()
                                .gap_2()
                                .rounded(px(8.))
                                .bg(color(slate::PANE))
                                .border_1()
                                .border_color(color(slate::HAIRLINE))
                                .child(Input::new(&self.reply_input).small().appearance(false))
                                .child(
                                    h_flex()
                                        .w_full()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .text_size(px(11.))
                                                .text_color(color(slate::TEXT_TERTIARY))
                                                .child("Mock draft placeholder · Press Esc to close"),
                                        )
                                        .child(
                                            Button::new("reply-send-disabled")
                                                .small()
                                                .label("Send (C5)")
                                                .on_click({
                                                    let st = open_reply_state.clone();
                                                    move |_, _, cx| {
                                                        st.update(cx, |state, cx| {
                                                            state.store.status_banner = Some(
                                                                "SMTP sending unlocks in Checkpoint 5"
                                                                    .into(),
                                                            );
                                                            state.sync_children(cx);
                                                        });
                                                    }
                                                }),
                                        ),
                                ),
                        )
                    }),
            )
            .into_any_element()
    }
}

fn plain_text_doc(text: &str) -> RenderedDocument {
    let mut blocks = Vec::new();
    for para in text.split("\n\n").map(str::trim).filter(|p| !p.is_empty()) {
        let lines: Vec<&str> = para.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
        let mut bullet_items: Vec<Vec<Block>> = Vec::new();
        let mut prose: Vec<String> = Vec::new();

        for line in lines {
            if let Some(rest) = line.strip_prefix("- ") {
                if !prose.is_empty() {
                    blocks.push(Block::Paragraph {
                        spans: vec![TextSpan::plain(prose.join(" "))],
                    });
                    prose.clear();
                }
                bullet_items.push(vec![Block::Paragraph {
                    spans: vec![TextSpan::plain(rest)],
                }]);
            } else {
                if !bullet_items.is_empty() {
                    blocks.push(Block::List {
                        ordered: false,
                        items: std::mem::take(&mut bullet_items),
                    });
                }
                prose.push(line.to_string());
            }
        }
        if !prose.is_empty() {
            blocks.push(Block::Paragraph {
                spans: vec![TextSpan::plain(prose.join(" "))],
            });
        }
        if !bullet_items.is_empty() {
            blocks.push(Block::List {
                ordered: false,
                items: bullet_items,
            });
        }
    }

    RenderedDocument {
        blocks,
        blocked_remote_images: 0,
    }
}
