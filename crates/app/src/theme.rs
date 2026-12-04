use std::borrow::Cow;

use gpui_kit::{App, AssetSource, Hsla, Result, SharedString, px, rgb};
use gpui_kit::assets::{Assets, icon_assets};
use gpui_kit::component::theme::Theme;

/// Slate design tokens matching BUILD_PLAN.md §11.
pub mod slate {
    pub const CANVAS: u32 = 0xFAFAF9;
    pub const PANE: u32 = 0xFFFFFF;
    pub const HAIRLINE: u32 = 0xEDEDEB;
    pub const TEXT_PRIMARY: u32 = 0x1F1F1E;
    pub const TEXT_SECONDARY: u32 = 0x6B6B69;
    pub const TEXT_TERTIARY: u32 = 0x9A9A97;
    pub const HOVER: u32 = 0xF3F3F1;
    pub const SELECTED: u32 = 0xECECEA;
    pub const ACCENT: u32 = 0x2F6FEB;
    pub const ACCENT_TINT: u32 = 0xEAF1FD;
}

/// Primary UI font family hook.
///
/// TODO(c3+): Bundle `assets/fonts/Inter-*.ttf`, register via `cx.text_system().add_fonts(...)`,
/// and switch `UI_FONT_FAMILY` to `"Inter"`. For C2 we intentionally use GPUI's system UI font
/// so fonts never block the shell milestone.
pub const UI_FONT_FAMILY: &str = ".SystemUIFont";

icon_assets!(
    SiftExtraIcons,
    [
        Archive,
        Send,
        Mail,
        MailOpen,
        Paperclip,
        Tag,
        Reply,
        SquarePen,
        Command,
        Layers,
    ]
);

/// Asset source combining gpui-component's default icons with the extra mail icons used by Sift.
#[derive(Clone, Copy, Debug, Default)]
pub struct SiftAssets;

impl AssetSource for SiftAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Ok(Some(bytes)) = SiftExtraIcons.load(path) {
            return Ok(Some(bytes));
        }
        Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut items = SiftExtraIcons.list(path)?;
        items.extend(Assets.list(path)?);
        Ok(items)
    }
}

#[inline]
pub fn color(hex: u32) -> Hsla {
    rgb(hex).into()
}

/// Apply the Notion-Mail-inspired light "Slate" palette onto gpui-component's global `Theme`.
pub fn apply_slate_theme(cx: &mut App) {
    Theme::update(cx, |theme| {
        theme.shadow = false;
        theme.radius = px(6.);
        theme.radius_lg = px(8.);
        theme.font_family = UI_FONT_FAMILY.into();
        theme.font_size = px(14.);

        let canvas = color(slate::CANVAS);
        let pane = color(slate::PANE);
        let hairline = color(slate::HAIRLINE);
        let text_primary = color(slate::TEXT_PRIMARY);
        let text_secondary = color(slate::TEXT_SECONDARY);
        let text_tertiary = color(slate::TEXT_TERTIARY);
        let hover = color(slate::HOVER);
        let selected = color(slate::SELECTED);
        let accent = color(slate::ACCENT);
        let accent_tint = color(slate::ACCENT_TINT);

        theme.colors.background = canvas;
        theme.colors.foreground = text_primary;
        theme.colors.popover = pane;
        theme.colors.popover_foreground = text_primary;
        theme.colors.border = hairline;
        theme.colors.input = hairline;
        theme.colors.ring = accent;
        theme.colors.drag_border = accent;
        theme.colors.caret = accent;
        theme.colors.selection = accent_tint;

        theme.colors.muted = hover;
        theme.colors.muted_foreground = text_secondary;
        theme.colors.skeleton = hover;

        theme.colors.accent = accent_tint;
        theme.colors.accent_foreground = accent;
        theme.colors.primary = accent;
        theme.colors.primary_hover = accent;
        theme.colors.primary_active = accent;
        theme.colors.primary_foreground = pane;

        theme.colors.secondary = hover;
        theme.colors.secondary_hover = selected;
        theme.colors.secondary_active = selected;
        theme.colors.secondary_foreground = text_primary;

        theme.colors.list = pane;
        theme.colors.list_even = pane;
        theme.colors.list_hover = hover;
        theme.colors.list_active = selected;
        theme.colors.list_active_border = hairline;
        theme.colors.list_head = canvas;
        theme.colors.list_highlight_foreground = accent;

        theme.colors.sidebar = canvas;
        theme.colors.sidebar_border = hairline;
        theme.colors.sidebar_foreground = text_primary;
        theme.colors.sidebar_accent = accent_tint;
        theme.colors.sidebar_accent_foreground = accent;
        theme.colors.sidebar_primary = accent;
        theme.colors.sidebar_primary_foreground = pane;

        theme.colors.link = accent;
        theme.colors.link_hover = accent;
        theme.colors.link_active = accent;

        theme.colors.scrollbar = canvas;
        theme.colors.scrollbar_thumb = selected;
        theme.colors.scrollbar_thumb_hover = text_tertiary;

        theme.colors.title_bar = canvas;
        theme.colors.title_bar_border = hairline;
    });
}
