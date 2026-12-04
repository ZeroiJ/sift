use gpui_kit::{
    AnyElement, App, Context, Entity, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    Window, div, prelude::FluentBuilder as _, px, transparent_black,
};
use gpui_kit::assets::IconName as KitIcon;
use gpui_kit::component::{
    Icon, Sizable as _, Size,
    avatar::Avatar,
    button::{Button, ButtonVariants as _},
    h_flex,
    spinner::Spinner,
    v_flex,
};
use mail_core::model::ThreadFilter;

use crate::keymap::{ComposePlaceholder, SyncNow, ToggleSidebarExpand};
use crate::state::AppState;
use crate::theme::{color, slate};
use crate::workers::{SidebarCounts, SyncStatus};

pub const RAIL_WIDTH: f32 = 56.0;
pub const EXPANDED_SIDEBAR_WIDTH: f32 = 220.0;

pub struct SidebarView {
    app_state: Entity<AppState>,
}

impl SidebarView {
    pub fn new(app_state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
        let sidebar_entity = app_state.read(cx).sidebar.clone();
        cx.observe(&sidebar_entity, |_, _, cx| cx.notify()).detach();
        Self { app_state }
    }

    fn fixed_items(counts: &SidebarCounts) -> [(&'static str, KitIcon, ThreadFilter, usize); 6] {
        [
            ("Inbox", KitIcon::Inbox, ThreadFilter::Inbox, counts.inbox),
            ("Unread", KitIcon::Mail, ThreadFilter::Unread, counts.unread),
            ("Starred", KitIcon::Star, ThreadFilter::Starred, counts.starred),
            ("Sent", KitIcon::Send, ThreadFilter::Sent, counts.sent),
            (
                "Drafts",
                KitIcon::FileText,
                ThreadFilter::Drafts,
                counts.drafts,
            ),
            (
                "All Mail",
                KitIcon::Layers,
                ThreadFilter::AllMail,
                counts.all_mail,
            ),
        ]
    }
}

fn format_sync_summary(status: &SyncStatus, last_synced_at: Option<i64>) -> String {
    match status {
        SyncStatus::Syncing { fetched, total } if *total > 0 => {
            format!("Syncing {fetched}/{total}...")
        }
        SyncStatus::Syncing { .. } => "Connecting to Gmail...".into(),
        SyncStatus::Offline { .. } => "Offline · cached".into(),
        SyncStatus::Error(_) => "Sync error".into(),
        SyncStatus::Idle => match last_synced_at {
            Some(ts) => {
                let time = chrono::DateTime::from_timestamp(ts, 0)
                    .map(|dt| dt.with_timezone(&chrono::Local).format("%-I:%M %p").to_string())
                    .unwrap_or_else(|| "just now".into());
                format!("Synced {time}")
            }
            None => "Ready (cache)".into(),
        },
    }
}

impl Render for SidebarView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sidebar = self.app_state.read(cx).sidebar.read(cx).clone();
        let expanded = sidebar.expanded;
        let width = px(if expanded {
            EXPANDED_SIDEBAR_WIDTH
        } else {
            RAIL_WIDTH
        });

        let fixed = Self::fixed_items(&sidebar.counts);
        let sync_label = format_sync_summary(&sidebar.status, sidebar.last_synced_at);
        let is_syncing = matches!(sidebar.status, SyncStatus::Syncing { .. });

        v_flex()
            .id("sidebar-pane")
            .w(width)
            .flex_shrink_0()
            .h_full()
            .bg(color(slate::CANVAS))
            .border_r_1()
            .border_color(color(slate::HAIRLINE))
            .py_2p5()
            .px(px(if expanded { 10. } else { 8. }))
            .gap_2()
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        h_flex()
                            .min_w_0()
                            .items_center()
                            .gap_2()
                            .child(
                                Avatar::new()
                                    .name(sidebar.account_name.clone())
                                    .with_size(Size::Size(px(28.)))
                                    .bg(color(slate::SELECTED))
                                    .text_color(color(slate::TEXT_PRIMARY)),
                            )
                            .when(expanded, |this| {
                                this.child(
                                    v_flex()
                                        .min_w_0()
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(color(slate::TEXT_PRIMARY))
                                                .truncate()
                                                .child(sidebar.account_name.clone()),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.))
                                                .text_color(color(slate::TEXT_TERTIARY))
                                                .truncate()
                                                .child(sidebar.account_email.clone()),
                                        ),
                                )
                            }),
                    ),
            )
            .child(
                Button::new("sidebar-compose")
                    .ghost()
                    .when(!expanded, |b| {
                        b.icon(Icon::new(KitIcon::SquarePen).size_4())
                            .w(px(38.))
                            .h(px(34.))
                    })
                    .when(expanded, |b| {
                        b.icon(Icon::new(KitIcon::SquarePen).size_4())
                            .label("Compose")
                            .w_full()
                            .justify_start()
                    })
                    .bg(color(slate::PANE))
                    .border_1()
                    .border_color(color(slate::HAIRLINE))
                    .rounded(px(6.))
                    .tooltip("Compose (unlocks in C5)")
                    .on_click(|_, window, cx| {
                        window.dispatch_action(Box::new(ComposePlaceholder), cx);
                    }),
            )
            .child(
                v_flex()
                    .w_full()
                    .gap_0p5()
                    .children(fixed.into_iter().map(|(label, icon, filter, count)| {
                        let active = sidebar.active_filter == filter;
                        let app_state = self.app_state.clone();
                        render_nav_row(
                            SharedString::from(format!("nav-{label}")),
                            SharedString::from(label),
                            icon,
                            count,
                            active,
                            expanded,
                            move |_, cx| {
                                let target = filter.clone();
                                app_state.update(cx, |state, cx| {
                                    state.model.select_filter(target);
                                    state.sync_children(cx);
                                });
                            },
                        )
                    })),
            )
            .child(div().w_full().h(px(1.)).my_1().bg(color(slate::HAIRLINE)))
            .when(expanded && !sidebar.labels.is_empty(), |this| {
                this.child(
                    div()
                        .px_2()
                        .text_size(px(11.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(color(slate::TEXT_TERTIARY))
                        .child("Labels"),
                )
            })
            .child(
                v_flex()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .gap_0p5()
                    .children(sidebar.labels.iter().take(12).map(|(label_name, count)| {
                        let filter = ThreadFilter::Label(label_name.clone());
                        let active = sidebar.active_filter == filter;
                        let app_state = self.app_state.clone();
                        let label_shared: SharedString = label_name.clone().into();
                        render_nav_row(
                            SharedString::from(format!("label-{label_name}")),
                            label_shared,
                            KitIcon::Tag,
                            *count,
                            active,
                            expanded,
                            move |_, cx| {
                                let target = filter.clone();
                                app_state.update(cx, |state, cx| {
                                    state.model.select_filter(target);
                                    state.sync_children(cx);
                                });
                            },
                        )
                    })),
            )
            .child(
                v_flex()
                    .w_full()
                    .gap_1()
                    .when(expanded, |this| {
                        this.child(
                            div()
                                .px_2()
                                .text_size(px(11.))
                                .text_color(color(slate::TEXT_TERTIARY))
                                .truncate()
                                .child(sync_label.clone()),
                        )
                    })
                    .child(
                        Button::new("sidebar-sync")
                            .ghost()
                            .when(!is_syncing, |b| b.icon(Icon::new(KitIcon::RefreshCw).size_4()))
                            .when(is_syncing, |b| {
                                b.child(Spinner::new().with_size(Size::Small).color(color(slate::ACCENT)))
                            })
                            .when(expanded && !is_syncing, |b| {
                                b.label("Sync now").w_full().justify_start()
                            })
                            .when(!expanded, |b| b.w(px(38.)).h(px(32.)))
                            .rounded(px(6.))
                            .text_color(color(slate::TEXT_SECONDARY))
                            .tooltip(sync_label)
                            .on_click(|_, window, cx| {
                                window.dispatch_action(Box::new(SyncNow), cx);
                            }),
                    )
                    .child(
                        Button::new("sidebar-expand-toggle")
                            .ghost()
                            .icon(Icon::new(KitIcon::PanelLeft).size_4())
                            .when(expanded, |b| b.label("Collapse").w_full().justify_start())
                            .when(!expanded, |b| b.w(px(38.)).h(px(32.)))
                            .rounded(px(6.))
                            .text_color(color(slate::TEXT_SECONDARY))
                            .tooltip(if expanded {
                                "Collapse to 56px rail"
                            } else {
                                "Expand sidebar labels"
                            })
                            .on_click(|_, window, cx| {
                                window.dispatch_action(Box::new(ToggleSidebarExpand), cx);
                            }),
                    ),
            )
    }
}

fn render_nav_row(
    id: SharedString,
    label: SharedString,
    icon: KitIcon,
    count: usize,
    active: bool,
    expanded: bool,
    on_select: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let icon_color = if active {
        color(slate::ACCENT)
    } else {
        color(slate::TEXT_SECONDARY)
    };
    let text_color = if active {
        color(slate::ACCENT)
    } else {
        color(slate::TEXT_PRIMARY)
    };
    let bg = if active {
        color(slate::ACCENT_TINT)
    } else {
        transparent_black()
    };

    let nav_label = label.clone();
    let aria_name = if count > 0 {
        format!("{label} ({count})")
    } else {
        label.to_string()
    };

    div()
        .id(id)
        .role(Role::Button)
        .aria_label(aria_name)
        .relative()
        .flex()
        .items_center()
        .when(!expanded, |this| this.w(px(38.)).h(px(34.)).justify_center())
        .when(expanded, |this| {
            this.w_full().h(px(32.)).px_2().justify_between()
        })
        .rounded(px(6.))
        .bg(bg)
        .cursor_pointer()
        .when(!active, |this| this.hover(|s| s.bg(color(slate::HOVER))))
        .on_click(move |_, window, cx| on_select(window, cx))
        .child(
            h_flex()
                .items_center()
                .gap_2()
                .min_w_0()
                .child(Icon::new(icon).size_4().text_color(icon_color))
                .when(expanded, |this| {
                    this.child(
                        div()
                            .text_size(px(13.))
                            .font_weight(if active {
                                FontWeight::MEDIUM
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(text_color)
                            .truncate()
                            .child(nav_label),
                    )
                }),
        )
        .when(expanded && count > 0, |this| {
            this.child(
                div()
                    .text_size(px(11.))
                    .text_color(if active {
                        color(slate::ACCENT)
                    } else {
                        color(slate::TEXT_TERTIARY)
                    })
                    .child(count.to_string()),
            )
        })
        .when(!expanded && count > 0, |this| {
            let badge = if count > 99 {
                "99+".to_string()
            } else {
                count.to_string()
            };
            this.child(
                div()
                    .absolute()
                    .right(px(2.))
                    .bottom(px(2.))
                    .px(px(3.))
                    .h(px(13.))
                    .min_w(px(13.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.))
                    .bg(if active {
                        color(slate::ACCENT)
                    } else {
                        color(slate::SELECTED)
                    })
                    .text_size(px(9.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if active {
                        color(slate::PANE)
                    } else {
                        color(slate::TEXT_SECONDARY)
                    })
                    .child(badge),
            )
        })
        .into_any_element()
}
