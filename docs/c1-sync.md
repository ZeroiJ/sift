# Checkpoint 1 — `mail-core` IMAP Sync & CLI

## What Works
- **Package rename & title:** Renamed UI crate to `sift` (`cargo run -p sift`) with window title `"Sift"`.
- **SQLite schema & FTS5 (`crates/mail-core/src/store.rs`):**
  - Migrations for `accounts`, `mailboxes`, `threads`, `messages`, `messages_fts`, and `sync_state` matching `BUILD_PLAN.md` §7.
  - Upserts (`ON CONFLICT DO UPDATE`), thread rollup computation (`unread_count`, `starred`, `last_message_at`), `UIDVALIDITY` reset, and FTS5 triggers + sanitized `MATCH` search across subject/sender/recipients.
- **Gmail IMAP client (`crates/mail-core/src/imap.rs`):**
  - Connects to `imap.gmail.com:993` via verified `rustls` TLS (`ring` + `webpki-roots`), logs in with app password, sends RFC 2971 `ID`, inspects `CAPABILITY` for `X-GM-EXT-1`.
  - Discovers folders/labels via `LIST`, decodes Modified UTF-7, maps Gmail special folders (`INBOX`, `[Gmail]/All Mail`, `Sent Mail`, `Drafts`, `Trash`, `Spam`, `Starred`, `Important`, plus user labels) to `MailboxRole`.
  - Runs raw `UID FETCH` (`BODY.PEEK[HEADER.FIELDS ...]`, `X-GM-MSGID`, `X-GM-THRID`, `X-GM-LABELS`) via `Session::run_command` + `Session::read_response` without fetching bodies or marking `\Seen`.
- **Threading & Sync (`crates/mail-core/src/thread.rs`, `sync.rs`, `mime.rs`):**
  - Groups messages primarily by `X-GM-THRID`, with `In-Reply-To`/`References` and normalized-subject fallback.
  - Sequential single-connection batches with bounded exponential backoff on transient failures.
- **Headless verification (`cargo test -p mail-core`):**
  - Covers migrations, upserts, FTS5 search, `UIDVALIDITY` resets, RFC 2047 header parsing, Modified UTF-7 labels, login error classification, and raw `UID FETCH` over `tokio::io::duplex`.

## What Is Deferred
- OS keychain (`keyring`) credential storage (C7; CLI currently reads env vars only).
- Lazy `BODY.PEEK[]` body fetching, offline HTML reading, and UI wiring (C3).
- `IDLE` listener, flag/label actions (`STORE`), and optimistic undo (C4).
- SMTP sending and `APPEND` to `[Gmail]/Sent Mail` (C5).

## CLI Run Command

Set `GMAIL_USER` and a 16-character Gmail App Password in `GMAIL_APP_PASSWORD` (optional `SIFT_SYNC_DAYS` or positional `<days>`, default `90`):

```powershell
$env:GMAIL_USER = "you@gmail.com"
$env:GMAIL_APP_PASSWORD = "xxxx xxxx xxxx xxxx"
cargo run -p mail-core --bin sift-cli
```

This creates a fresh SQLite database under the per-user app data directory (`%LOCALAPPDATA%\sift\SiftMail\data\sift.db`), runs the initial envelope sync on `[Gmail]/All Mail`, and prints recent threads (`subject`, sender, message count, unread count).
