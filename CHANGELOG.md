# Changelog

All notable changes and checkpoint milestones for **Sift** (personal Gmail desktop client in Rust + GPUI) are documented in this file.

## [Unreleased]

### Added
- Project `README.md` with overview, requirements, setup, Gmail app-password instructions, roadmap, and security notes.
- App icon assets (`assets/icons/sift.png`, `assets/icons/sift.ico`) and Windows executable icon embedding via `crates/app/build.rs` + `winres`.

### Checkpoint 3 — Real Mail Reading, Lazy Bodies & Local FTS Search
- **mail-core body sync & queries:**
  - Added `FetchedBody`, `ThreadFilter`, `is_system_label`, and `ThreadSummary.has_attachments` / `Mailbox.raw_name` (`crates/mail-core/src/model.rs`), plus migration v2 (`mailboxes.raw_name`) and `PRAGMA busy_timeout = 5000` (`crates/mail-core/src/store.rs`).
  - Implemented `GmailImapClient::fetch_bodies_raw` using `UID FETCH ... (UID BODY.PEEK[])` with an 8 MiB per-message size cap and `tokio::io::duplex` verification (`crates/mail-core/src/imap.rs`).
  - Added `parse_body` MIME decoding with attachment detection, sanitized HTML preserving remote image URLs (`allow_remote_images: true`), and `scraper` plain-text fallback for HTML-only FTS indexing (`crates/mail-core/src/mime.rs`), plus `body.rs` lazy fetch orchestration.
  - Added JSON1 `X-GM-LABELS` filtered thread queries, counts, user label listing, and BM25-ranked `search_threads`, plus `--fresh` / `SIFT_CLI_FRESH` reuse-by-default caching in `sift-cli`.
- **Desktop app wiring (`crates/app`):**
  - Replaced `mock.rs` with sequential SQLite worker (`sift-db`) and Tokio IMAP worker (`sift-net`) channels (`crates/app/src/workers.rs`) drained by GPUI `cx.spawn` into `AppModel` / `AppState` (`crates/app/src/state.rs`).
  - Wired `ThreadListView`, `ReaderView`, `SidebarView`, and `CommandPaletteView` to real `ThreadSummary`/`Message` data, lazy body loading skeletons/errors/retry, remote image placeholder toggling, 200 ms debounced global FTS search, and offline cache browsing; marked C4/C5/C6/C7 actions as deferred.
  - Added `docs/c3-read-search.md` and updated `README.md` run/CLI instructions.

### Checkpoint 2 — GPUI Three-Pane Slate Shell (Mock Data)
- Applied the Slate design palette onto `gpui-component`'s `Theme` (`crates/app/src/theme.rs`) with bundled Lucide mail icons (`SiftAssets`) and a `UI_FONT_FAMILY` hook for Inter.
- Added 25 deterministic mock threads across Inbox, Unread, Starred, Sent, Drafts, All Mail, and Labels (`crates/app/src/mock.rs`), plus pure filtering/count logic and `MailStore` / `AppState` child entities (`crates/app/src/state.rs`).
- Built the three-pane GPUI shell (`crates/app/src/views/root.rs`): 56 px sidebar rail (expandable to 220 px), resizable 360 px thread list clamped to 320–420 px (`h_resizable`), flexible reader pane, and automatic `< 900 px` collapse to list-only mode with back navigation.
- Implemented `SidebarView`, virtualized `ThreadListView` (row anatomy, hover star/archive buttons, inline `/` search, `Empty`/`Skeleton`/`Spinner` states), `ReaderView` + refactored `block_view` (multi-message cards, sanitized HTML, remote image gate, reply placeholder), and modal `Cmd/Ctrl+K` `CommandPaletteView`.
- Scoped keyboard shortcuts (`j`/`k`, `Enter`/`o`, `e`, `s`, `u`, `r`, `c`, `/`, `Cmd/Ctrl+K`, `Esc`) in `crates/app/src/keymap.rs` outside text inputs, and documented C2 in `docs/c2-shell.md`.

### Checkpoint 1 — `mail-core` IMAP Sync & CLI
- Renamed desktop package/binary to `sift` (`cargo run -p sift`) and updated window title to `"Sift"`.
- Implemented domain models (`crates/mail-core/src/model.rs`) and error classification (`crates/mail-core/src/error.rs`).
- Implemented SQLite schema migrations (`accounts`, `mailboxes`, `threads`, `messages`, `messages_fts`, `sync_state`), `UIDVALIDITY` invalidation, thread stat rollups, and FTS5 search (`crates/mail-core/src/store.rs`).
- Implemented RFC 5322 / RFC 2047 header decoding (`crates/mail-core/src/mime.rs`) and `X-GM-THRID` + `References`/subject fallback threading (`crates/mail-core/src/thread.rs`).
- Implemented TLS Gmail IMAP client (`crates/mail-core/src/imap.rs`) with `ID`, `CAPABILITY` (`X-GM-EXT-1`), Modified UTF-7 folder decoding, and raw `UID FETCH` (`X-GM-MSGID`, `X-GM-THRID`, `X-GM-LABELS`, `BODY.PEEK`).
- Implemented single-connection sequential sync orchestration with exponential backoff (`crates/mail-core/src/sync.rs`) and env-driven CLI (`crates/mail-core/src/bin/sift_cli.rs`) documented in `docs/c1-sync.md`.

### Checkpoint 0 — Spike & Toolchain Verification
- Initialized Rust workspace (`crates/mail-core`, `crates/mail-render`, `crates/app`) with exact pinned versions in `Cargo.toml` and `Cargo.lock`, plus license tracking in `THIRD_PARTY_LICENSES.md`.
- Verified Windows toolchain (`rustc 1.100.1`, VS 2022 VC++ Tools, Windows SDK `10.0.26100.0`) by building and launching a native GPUI window via `gpui-kit 0.12.0` (`gpui-pre 0.3.15`).
- Verified `rusqlite 0.43.0` (`bundled`) compiles on Windows with FTS5 enabled.
- Built hostile-HTML sanitization (`mail_core::sanitize::sanitize_html` using `ammonia 4.2.5`) with size bounds, hidden-element normalization, dangerous tag/URL stripping, and default remote image blocking.
- Built neutral HTML-to-block parser (`mail_render::html_to_blocks` using `scraper 0.29.0`) with layout-table unwrapping, hidden preheader/zero-width padding stripping, and recursion depth guards.
- Built GPUI Slate reader spike (`crates/app/src/block_view.rs`) supporting selectable text, external link clicks (`cx.open_url`), blocked-image toggle, and fixed scroll/table flex-shrink layout.
- Evaluated optional Blitz compositing (`blitz-* 0.3.0-beta.6` + `anyrender_vello_cpu 0.19.0`) in an isolated spike (`docs/spike.md`): confirmed viable for optional C6 "Rich view", keeping the Block renderer as the v1 baseline.
