use gpui_kit::{App, KeyBinding, actions};

actions!(
    sift,
    [
        SelectNextThread,
        SelectPrevThread,
        OpenThread,
        ArchiveSelected,
        UndoArchive,
        ToggleStarSelected,
        ToggleUnreadSelected,
        FocusReply,
        ComposePlaceholder,
        FocusSearch,
        ToggleCommandPalette,
        ToggleLoadingPreview,
        ToggleSidebarExpand,
        GoInbox,
        GoUnread,
        GoStarred,
        GoSent,
        GoDrafts,
        GoAllMail,
        EscapeShell,
    ]
);

/// Key context active on non-input navigation panes (Sidebar, ThreadList, ReaderBody).
/// Text inputs live outside this context so single-letter mail shortcuts never hijack typing.
pub const MAIL_NAV_CONTEXT: &str = "SiftMailNav";

/// Outer window context for global modal/escape controls (`Cmd/Ctrl+K`, `Esc`).
pub const APP_CONTEXT: &str = "SiftApp";

pub fn register(cx: &mut App) {
    let nav = Some(MAIL_NAV_CONTEXT);
    let app = Some(APP_CONTEXT);
    let mod_k = if cx.platform_info().is_mac() {
        "cmd-k"
    } else {
        "ctrl-k"
    };

    cx.bind_keys([
        // Single-key navigation & triage (scoped out of text inputs)
        KeyBinding::new("j", SelectNextThread, nav),
        KeyBinding::new("down", SelectNextThread, nav),
        KeyBinding::new("k", SelectPrevThread, nav),
        KeyBinding::new("up", SelectPrevThread, nav),
        KeyBinding::new("enter", OpenThread, nav),
        KeyBinding::new("o", OpenThread, nav),
        KeyBinding::new("e", ArchiveSelected, nav),
        KeyBinding::new("s", ToggleStarSelected, nav),
        KeyBinding::new("u", ToggleUnreadSelected, nav),
        KeyBinding::new("r", FocusReply, nav),
        KeyBinding::new("c", ComposePlaceholder, nav),
        KeyBinding::new("/", FocusSearch, nav),
        // App-wide palette & layered escape
        KeyBinding::new(mod_k, ToggleCommandPalette, app),
        KeyBinding::new("escape", EscapeShell, app),
    ]);
}
