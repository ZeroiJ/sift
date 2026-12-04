# Checkpoint 2 — GPUI Three-Pane Slate Shell (Mock Data)

## What Works
- **Slate Theme & Icons (`crates/app/src/theme.rs`):**
  - Maps the §11 Slate tokens (`#FAFAF9` canvas, `#FFFFFF` panes, `#EDEDEB` 1 px hairlines, `#1F1F1E` / `#6B6B69` / `#9A9A97` inks, `#F3F3F1` hover, `#ECECEA` selected, `#2F6FEB` accent, `#EAF1FD` tint, 6/8 px radii, popover-only shadows) onto `gpui_kit::component::theme::Theme`.
  - Leaves `UI_FONT_FAMILY` (`".SystemUIFont"`) as a marked hook + `TODO(c3+)` for bundling `Inter` fonts later.
  - Bundles only the needed Lucide mail SVGs (`Archive`, `Send`, `Mail`, `MailOpen`, `Paperclip`, `Tag`, `Reply`, `SquarePen`, `Command`, `Layers`) alongside `gpui_kit::assets::Assets` via `SiftAssets`.
- **Deterministic Mock Corpus & State (`crates/app/src/mock.rs`, `state.rs`):**
  - Seeds 25 deterministic `MockThread` items reusing `mail_core::model::{ThreadSummary, Message}` with unread, starred, attachment, Sent, Drafts, Archived, label, multi-message reply, and rich HTML newsletter/invoice/flight bodies.
  - Pure filtering, search matching, mailbox/label counting, keyboard navigation (`j`/`k`/`Enter`/`o`), and optimistic mock triage (`archive`, `undo_archive`, `toggle_star`, `toggle_unread`) live inside `MailStore` with `AppState` owning child entities (`SidebarState`, `ThreadListState`, `ReaderState`, `CommandPaletteState`).
- **Three-Pane Shell & Views (`crates/app/src/views/`):**
  - `root.rs`: Renders a `56 px` icon rail (expandable to `220 px`), a resizable thread list (`360 px` default, clamped `320..=420 px` via `h_resizable` / `resizable_panel`), and the reader pane filling the rest. Collapses to list-only below `900 px` with push/back reader navigation.
  - `sidebar.rs`: Account avatar, compose placeholder trigger, fixed views (`Inbox`, `Unread`, `Starred`, `Sent`, `Drafts`, `All Mail`), `Labels` section (`Engineering`, `Product`, `Receipts`, `Travel`), selection highlights, and counts.
  - `thread_list.rs`: Virtualized `List` / `ListState` / `ListDelegate` with §11 row anatomy (6 px unread dot, semibold unread sender/subject, muted snippet, message count/attachment badges, right-aligned time, hover-revealed Star/Archive buttons), toggleable search bar (`/`), plus `Empty`, `Skeleton`, and `Spinner` states.
  - `reader.rs` & `block_view.rs`: Multi-message thread view rendering sanitized HTML via `mail_render::html_to_blocks` (remote images blocked by default with reveal banner) and plain-text bullet lists, plus a pinned bottom reply placeholder (`r`).
  - `command_palette.rs`: Modal `Cmd/Ctrl+K` palette using `gpui_kit::component::command::{Command, CommandState, CommandGroup, CommandItem}` with grouped actions and layered `Esc` dismissal.
- **Scoped Keymap (`crates/app/src/keymap.rs`):**
  - Binds `j`/`k`/`Down`/`Up`, `Enter`/`o`, `e`, `s`, `u`, `r`, `c`, `/` inside `SiftMailNav` (non-input containers only so typing in search, reply, or command inputs never triggers single-key shortcuts) and `Ctrl/Cmd+K` + `Escape` in `SiftApp`.

## GPUI API Friction & Deviations
- **Facade imports (`gpui_kit`):** `crates/app` depends on `gpui-kit` alone, so `gpui_kit::{...}` and `gpui_kit::actions!` must be used instead of `gpui::` so action macros resolve `$crate::Action`.
- **Default vs Full Icon Assets:** `gpui_kit::assets::Assets` only includes `default-icons.txt`, missing mail-specific SVGs. Used `icon_assets!` for the 10 extra mail icons composed with `Assets` rather than embedding the full `AllAssets` catalog.
- **Focus & Keybinding Scoping:** Because GPUI walks key contexts upward from the focused element, keeping search (`/`), reply (`r`), and command palette inputs outside `SiftMailNav` prevents single-letter mail shortcuts from hijacking text entry.
- **Resizable Flex & Entity Borrows:** Used `.fixed().size(px(360.)).size_range(px(320.)..px(420.))` so the list column holds its width against the reader pane, and used `Entity::update` when forwarding focus to child views to avoid overlapping `&App`/`&mut App` borrows.
- **Fonts & Mock-Only Deviation:** Uses `.SystemUIFont` (`UI_FONT_FAMILY` TODO in `theme.rs`) instead of bundled `Inter`; no SQLite, IMAP/SMTP, or network code is wired yet.

## Verification & Run Command
- `cargo test --workspace` (20 tests: 13 `mail-core`, 2 `mail-render`, 5 `sift`)
- `cargo clippy -p sift` (0 warnings)
- Run desktop shell locally:

```powershell
cargo run -p sift
```
