use std::collections::HashMap;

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
    skeleton::Skeleton,
    spinner::Spinner,
    v_flex,
};
use mail_core::model::{Message, is_system_label};
use mail_core::sanitize::SanitizePolicy;
use mail_render::{Block, RenderedDocument, TextSpan, html_to_blocks};

use crate::keymap::{
    ArchiveSelected, EscapeShell, MAIL_NAV_CONTEXT, RetryBodies, ToggleStarSelected,
    ToggleUnreadSelected,
};
use crate::state::AppState;
use crate::theme::{color, slate};
use crate::views::block_view::render_blocks;
use crate::views::thread_list::format_thread_time;

struct CachedMessageDoc {
    doc: RenderedDocument,
    image_blocks: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ReaderCacheKey {
    thread_id: i64,
    allow_remote_images: bool,
    body_revision: u64,
    fetched_count: usize,
}

pub struct ReaderView {
    app_state: Entity<AppState>,
    focus_handle: FocusHandle,
    reply_input: Entity<InputState>,
    cached_key: Option<ReaderCacheKey>,
    cached_docs: HashMap<i64, CachedMessageDoc>,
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
            cached_docs: HashMap::new(),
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
            state.model.reader.reply_open = true;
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

    fn ensure_docs(
        &mut self,
        key: ReaderCacheKey,
        messages: &[Message],
        allow_remote_images: bool,
    ) {
        if self.cached_key == Some(key) {
            return;
        }
        if messages.is_empty() {
            self.cached_docs.clear();
            self.cached_key = None;
            return;
        }
        let mut docs = HashMap::new();
        for msg in messages {
            if !msg.body_fetched {
                continue;
            }
            let doc = if let Some(html) = msg.body_html.as_deref().filter(|s| !s.trim().is_empty()) {
                html_to_blocks(
                    html,
                    &SanitizePolicy {
                        allow_remote_images,
                        allowed_cids: None,
                    },
                )
                .unwrap_or_else(|_| plain_text_doc(msg.body_text.as_deref().unwrap_or("")))
            } else if let Some(text) = msg.body_text.as_deref().filter(|s| !s.trim().is_empty()) {
                plain_text_doc(text)
            } else {
                RenderedDocument::default()
            };
            let image_blocks = count_image_blocks(&doc.blocks);
            docs.insert(msg.id, CachedMessageDoc { doc, image_blocks });
        }
        self.cached_docs = docs;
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
        let reader_snap = self.app_state.read(cx).model.reader.clone();
        let status_banner = self.app_state.read(cx).model.status_banner.clone();

        let Some(summary) = reader_snap.thread.clone() else {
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

        let cache_key = ReaderCacheKey {
            thread_id: summary.thread.id,
            allow_remote_images: reader_snap.allow_remote_images,
            body_revision: reader_snap.body_revision,
            fetched_count: reader_snap
                .messages
                .iter()
                .filter(|m| m.body_fetched)
                .count(),
        };
        self.ensure_docs(
            cache_key,
            &reader_snap.messages,
            reader_snap.allow_remote_images,
        );

        let total_blocked_images: usize = self
            .cached_docs
            .values()
            .map(|d| d.doc.blocked_remote_images)
            .sum();
        let total_image_blocks: usize = self
            .cached_docs
            .values()
            .map(|d| d.image_blocks)
            .sum();
        let show_image_banner =
            total_blocked_images > 0 || (reader_snap.allow_remote_images && total_image_blocks > 0);

        let subject = if summary.thread.subject.trim().is_empty() {
            "(no subject)".to_string()
        } else {
            summary.thread.subject.clone()
        };
        let starred = summary.thread.starred;
        let unread = summary.thread.unread_count > 0;
        let participants_line = if summary.participants.is_empty() {
            "Unknown participants".to_string()
        } else {
            summary.participants.join(", ")
        };
        let user_labels: Vec<String> = summary
            .labels
            .iter()
            .filter(|l| !is_system_label(l))
            .cloned()
            .collect();

        let mut next_block_id = 0usize;
        let rendered_messages: Vec<_> = reader_snap
            .messages
            .iter()
            .enumerate()
            .map(|(ix, msg)| {
                let sender_raw = msg.from_addr.as_deref().unwrap_or("Unknown sender");
                let sender_display = sender_raw
                    .split('<')
                    .next()
                    .map(|s| s.trim().trim_matches('"').trim())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(sender_raw)
                    .to_string();
                let to_line = if msg.to_addrs.is_empty() {
                    "undisclosed recipients".to_string()
                } else {
                    msg.to_addrs.join(", ")
                };
                let time_str = format_thread_time(msg.internal_date.or(msg.sent_at).unwrap_or(0));

                let body_area = if msg.body_fetched {
                    if let Some(cached) = self.cached_docs.get(&msg.id) {
                        if cached.doc.blocks.is_empty() {
                            v_flex()
                                .text_size(px(13.))
                                .text_color(color(slate::TEXT_TERTIARY))
                                .child("This message has no readable body.")
                        } else {
                            let blocks = render_blocks(
                                &cached.doc.blocks,
                                &mut self.selections,
                                &mut next_block_id,
                                cx,
                            );
                            v_flex().w_full().gap_2p5().children(blocks)
                        }
                    } else {
                        v_flex()
                            .text_size(px(13.))
                            .text_color(color(slate::TEXT_TERTIARY))
                            .child("This message has no readable body.")
                    }
                } else if reader_snap.body_loading.contains(&msg.id) {
                    v_flex()
                        .w_full()
                        .gap_2()
                        .child(
                            h_flex()
                                .items_center()
                                .gap_2()
                                .text_size(px(12.))
                                .text_color(color(slate::TEXT_SECONDARY))
                                .child(
                                    Spinner::new()
                                        .with_size(Size::Small)
                                        .color(color(slate::ACCENT)),
                                )
                                .child("Loading message body via BODY.PEEK[]..."),
                        )
                        .child(Skeleton::new().w(px(340.)).h(px(12.)).rounded(px(4.)))
                        .child(Skeleton::new().w(px(280.)).h(px(12.)).rounded(px(4.)))
                } else if let Some(err) = reader_snap
                    .body_failed
                    .get(&msg.id)
                    .or(reader_snap.body_error.as_ref())
                {
                    h_flex()
                        .w_full()
                        .p_2p5()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .rounded(px(6.))
                        .bg(color(slate::CANVAS))
                        .border_1()
                        .border_color(color(slate::HAIRLINE))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(12.))
                                .text_color(color(slate::TEXT_SECONDARY))
                                .child(err.clone()),
                        )
                        .child(
                            Button::new(("retry-body", msg.id as usize))
                                .ghost()
                                .small()
                                .label("Retry")
                                .text_color(color(slate::ACCENT))
                                .on_click(|_, window, cx| {
                                    window.dispatch_action(Box::new(RetryBodies), cx);
                                }),
                        )
                        .into_any_element()
                        .into_flex_col_fallback()
                } else {
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .text_size(px(12.))
                        .text_color(color(slate::TEXT_TERTIARY))
                        .child("Message body not cached yet.")
                        .child(
                            Button::new(("fetch-body", msg.id as usize))
                                .ghost()
                                .small()
                                .label("Retry fetch")
                                .text_color(color(slate::ACCENT))
                                .on_click(|_, window, cx| {
                                    window.dispatch_action(Box::new(RetryBodies), cx);
                                }),
                        )
                        .into_any_element()
                        .into_flex_col_fallback()
                };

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
                                                    .child(format!("to {to_line}")),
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
                                            .child(time_str),
                                    ),
                            ),
                    )
                    .child(body_area)
            })
            .collect();

        let toggle_images_state = self.app_state.clone();
        let reply_notice_state = self.app_state.clone();

        v_flex()
            .id("reader-pane")
            .size_full()
            .bg(color(slate::PANE))
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .key_context(MAIL_NAV_CONTEXT)
                    .track_focus(&self.focus_handle)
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
                                                    .tooltip("Star / unstar (unlocks in C4)")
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
                                                    .tooltip("Toggle read / unread (unlocks in C4)")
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
                                                    .tooltip("Archive (unlocks in C4)")
                                                    .on_click(|_, window, cx| {
                                                        window.dispatch_action(
                                                            Box::new(ArchiveSelected),
                                                            cx,
                                                        );
                                                    }),
                                            ),
                                    ),
                            )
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
                                    .when(!user_labels.is_empty(), |row| {
                                        row.child(h_flex().gap_1().flex_shrink_0().children(
                                            user_labels.into_iter().map(|label| {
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
                    .when(show_image_banner, |this| {
                        let banner_text = if reader_snap.allow_remote_images {
                            "Remote image placeholders shown (network image loading unlocks in C6)."
                                .to_string()
                        } else {
                            format!(
                                "{} remote image{} hidden to prevent tracking.",
                                total_blocked_images,
                                if total_blocked_images == 1 { "" } else { "s" }
                            )
                        };
                        let toggle_label = if reader_snap.allow_remote_images {
                            "Block remote images"
                        } else {
                            "Show remote images"
                        };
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
                                        .child(banner_text),
                                )
                                .child(
                                    Button::new("reader-allow-images")
                                        .ghost()
                                        .small()
                                        .label(toggle_label)
                                        .text_color(color(slate::ACCENT))
                                        .on_click(move |_, _, cx| {
                                            toggle_images_state.update(cx, |state, cx| {
                                                state.model.reader.allow_remote_images =
                                                    !state.model.reader.allow_remote_images;
                                                state.sync_children(cx);
                                            });
                                        }),
                                ),
                        )
                    })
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
                                .when(
                                    reader_snap.messages_loading && reader_snap.messages.is_empty(),
                                    |col| {
                                        col.child(
                                            h_flex()
                                                .items_center()
                                                .gap_2()
                                                .text_size(px(12.))
                                                .text_color(color(slate::TEXT_SECONDARY))
                                                .child(
                                                    Spinner::new()
                                                        .with_size(Size::Small)
                                                        .color(color(slate::ACCENT)),
                                                )
                                                .child("Loading thread from local cache..."),
                                        )
                                    },
                                )
                                .children(rendered_messages),
                        ),
                    ),
            )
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
                    .when(!reader_snap.reply_open, |this| {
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
                                                .child("Reply placeholder (C5)..."),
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
                    .when(reader_snap.reply_open, |this| {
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
                                                .child("Reply placeholder · Press Esc to close"),
                                        )
                                        .child(
                                            Button::new("reply-send-disabled")
                                                .small()
                                                .label("Send (C5)")
                                                .on_click({
                                                    let st = reply_notice_state.clone();
                                                    move |_, _, cx| {
                                                        st.update(cx, |state, cx| {
                                                            state.model.status_banner = Some(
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

trait IntoFlexColFallback {
    fn into_flex_col_fallback(self) -> gpui_kit::Div;
}

impl IntoFlexColFallback for gpui_kit::AnyElement {
    fn into_flex_col_fallback(self) -> gpui_kit::Div {
        v_flex().w_full().child(self)
    }
}

fn count_image_blocks(blocks: &[Block]) -> usize {
    let mut total = 0usize;
    for b in blocks {
        match b {
            Block::Image { .. } => total += 1,
            Block::Quote { blocks } => total += count_image_blocks(blocks),
            Block::List { items, .. } => {
                for item in items {
                    total += count_image_blocks(item);
                }
            }
            Block::Table { rows } => {
                for r in rows {
                    for c in &r.cells {
                        total += count_image_blocks(&c.blocks);
                    }
                }
            }
            _ => {}
        }
    }
    total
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

#[cfg(test)]
mod tests {
    use super::count_image_blocks;
    use mail_render::Block;

    #[test]
    fn count_image_blocks_finds_nested_images() {
        let blocks = vec![
            Block::Image {
                src: Some("https://example.com/a.png".into()),
                alt: "A".into(),
                blocked: false,
            },
            Block::Quote {
                blocks: vec![Block::Image {
                    src: None,
                    alt: "B".into(),
                    blocked: true,
                }],
            },
        ];
        assert_eq!(count_image_blocks(&blocks), 2);
    }
}
