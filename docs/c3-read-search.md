# Checkpoint 3 — Real Mail Reading, Lazy Bodies & Local FTS Search

## Architecture
- **Worker isolation (`crates/app/src/workers.rs`):** `AppRoot` opens two `MailStore` handles sequentially at startup (after schema migrations run with `PRAGMA journal_mode = WAL` and `PRAGMA busy_timeout = 5000`) and passes them to dedicated OS threads:
  - **`sift-db`:** Runs synchronous SQLite queries (`LoadSnapshot`, `LoadThread`, `Search`, `RefreshCounts`) over `blocking_recv()` without touching network or UI.
  - **`sift-net`:** Runs a dedicated `tokio::runtime::Runtime`, owns a single `GmailImapClient` TLS connection and a write `MailStore`, executes `Sync` and `FetchBodies`, and never holds DB locks across `.await`.
  - **UI loop (`crates/app/src/state.rs`):** `AppState` drains `tokio::sync::mpsc::UnboundedReceiver<AppEvent>` inside GPUI `cx.spawn(...)` and updates `SidebarState`, `ThreadListState`, `ReaderState`, and `AppModel`, discarding stale responses using monotonic `list_gen`, `thread_gen`, and `search_gen` counters.

## Environment Variables & Database Path
- `GMAIL_USER` and `GMAIL_APP_PASSWORD`: optional at desktop startup. When set, `sift` dispatches a background `Sync` after painting the initial cached snapshot; when absent, `sift` stays offline (`SyncStatus::Offline`) over cached mail. Passwords are wrapped in `SecretString` and scrubbed via `redact_credentials` before any UI/error display, and are never persisted in SQLite or logs.
- `SIFT_SYNC_DAYS`: optional envelope sync window in days (default `90`).
- `SIFT_DB_PATH`: optional path override; defaults to `mail_core::store::default_db_path()` (`%LOCALAPPDATA%\sift\SiftMail\data\sift.db` on Windows).
- `sift-cli` (`crates/mail-core/src/bin/sift_cli.rs`): reuses the shared DB cache by default; pass `--fresh` or `SIFT_CLI_FRESH=1` to delete and rebuild the DB.

## Lazy Body Flow & HTML Safety
- Envelope sync downloads headers only. Selecting/opening a thread loads message metadata from SQLite immediately (`list_thread_messages`) and reads unfetched UIDs (`list_thread_unfetched`) with mailbox `raw_name`.
- `sift-net` runs `UID FETCH <uid_set> (UID BODY.PEEK[])` via `GmailImapClient::fetch_bodies_raw` (never `BODY[]`, preserving `\Seen`), enforces an `8 MiB` per-message size cap (`MAX_RAW_MESSAGE_BYTES`), parses parts with `mail-parser`, sanitizes HTML with `allow_remote_images: true` to preserve image URLs safely inside `messages.body_html`, generates plain-text fallback with `scraper` for HTML-only messages, writes a ~160-char `snippet`, sets `body_fetched = 1`, and reports per-UID errors on oversized or missing parts.
- `ReaderView` caches `RenderedDocument`s keyed by `(thread_id, allow_remote_images, body_revision)` and renders HTML with `allow_remote_images = false` by default. Toggling the banner switches between blocked placeholders and ready placeholders (actual network image fetching lands in C6). Gmail system labels are stripped from user label chips.

## Search & Offline Behavior
- `/` opens the global search bar, debounced `~200 ms` via GPUI `background_executor().timer(...)` and queried via `MailStore::search_threads` (`messages_fts` + `sanitize_fts_query`, matching subject/sender/recipient/`body_text`, deduplicated per thread, ordered by `bm25`). Search spans all synced mail rather than only the active sidebar folder; clearing search immediately reloads the active folder.
- Filters (`Inbox`, `Sent`, `Drafts`, `Label`) query `messages.labels` (`X-GM-LABELS`) via SQLite JSON1 `json_each` rather than `mailbox_id`, since C1 syncs `[Gmail]/All Mail`.
- Offline starts or failed syncs/body fetches preserve cached threads/bodies and expose retry controls cleanly.

## Verification Results
- **Automated suite (`cargo test --workspace`):** **27 passed, 0 failed** (`19` in `mail-core` including raw `BODY.PEEK[]` duplex + 8 MiB size cap + v2 migration + JSON1 filters + FTS5 body search, `2` in `mail-render`, `6` in `sift` including worker redaction, `AppModel` stale/debounce/offline state tests, row formatting, and narrow breakpoint).
- **`cargo clippy --workspace --all-targets -- -D warnings`:** passed with **0 warnings**.
- **Desktop UI verification (`agent-desktop` against `sift.exe`):**
  - Empty offline DB (`c3_empty.db`): verified `"Offline · cached"` indicator and 0-item state without panics.
  - Seeded v2 SQLite cache DB (`c3_real_cache.db`, HTML + remote `<img>` + body-only FTS markers + unfetched message + multi-label rows):
    - Verified dynamic sidebar counts and user-only labels (`Inbox (3)`, `Unread (2)`, `Starred (1)`, `Sent (1)`, `Drafts`, `All Mail (4)`, `Engineering (2)`, `Design (1)`).
    - Clicked sidebar filters via `agent-desktop click` and observed list counts update live (`Starred (1)` → `1`, `Design (1)` → `1`, `Drafts` → `0`, `Inbox (3)` → `3`).
    - Clicked `"Show remote images"` in the reader banner and confirmed it toggled to `"Block remote images"`.
    - Focused `/` search box, set `"QuartzNeedleToken"` and `"ObsidianSearchMarker"` (a body-only term in `Sent`, outside `Inbox`), confirmed `option_count=1` global result, then clicked `"Clear"` and confirmed restoration to `option_count=3`.
    - Resized window via `agent-desktop resize-window` to `820x720` (`<900px`) and confirmed narrow collapse.
  - **Verification limits / deviations observed:**
    - Real Gmail IMAP sync (`imap.gmail.com:993`) was not executed live because `GMAIL_USER` and `GMAIL_APP_PASSWORD` were unset in this environment; wire `BODY.PEEK[]` behavior is covered by `tokio::io::duplex` unit tests.
    - Headless `agent-desktop press` returned `ACTION_FAILED` on Windows (`SendInput` requires `--headed`, which was not added per headless policy), and UIA `SelectionItem.Select` on list options does not emit GPUI `on_click`.

## Deferred Items
- **C4:** Read/unread, star, archive, label mutations (`STORE` + optimistic undo).
- **C5:** Compose, reply/forward, SMTP send, and `[Gmail]/Sent Mail` `APPEND`.
- **C6:** Remote-image network loading with per-message consent, attachments, and optional Blitz reader.
- **C7:** OS keychain (`keyring`) credential storage and in-app settings UI.
