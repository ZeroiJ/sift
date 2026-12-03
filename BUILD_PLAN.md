# Sift — Build Plan

> **Sift** is a Rust + GPUI native Gmail client. Personal, single-user, Windows-first.
> No Electron, no bundled Chromium. Clean, minimal "Slate" design inspired by Notion Mail.
> This document is the authoritative spec for the builder agent. Read it fully before writing code.

---

## 0. How to use this document

- **Read the whole thing first.** Do not start coding from the TL;DR alone.
- **Do not substitute the stack.** The choices here are deliberate. If something is genuinely blocked, stop and flag it — do not silently swap frameworks.
- **Verify versions, then pin.** GPUI, gpui-kit, and Blitz are all pre-1.0 and move fast. Follow each project's current docs for exact crate names/versions, pin them in `Cargo.toml`, and commit `Cargo.lock`.
- **Work in checkpoints.** The user asked for a "full client in one push," but the build is still sequenced into verifiable checkpoints (§15). Do not skip ahead past a failing checkpoint.
- **Keep the UI thin.** All correctness-critical logic lives in `mail-core` and is unit-tested. GPUI is hard to test; do not put business logic there.
- **Treat email HTML as hostile.** This is a security boundary, not a styling detail. See §13.

---

## 1. Product

**Name:** Sift (binary `sift`). A **private, personal email client for one Gmail account**, built as a native Rust desktop app.

It must do the full email job in-app:

- connect to Gmail over IMAP/SMTP
- sync inbox and folders/labels
- group messages into threads
- read (HTML and plain text), with safe rendering
- search locally
- compose / reply / reply-all / forward and send
- mark read/unread, star, archive, apply labels

**Aesthetic:** clean, minimal, calm. Three-pane, keyboard-first, generous whitespace, one accent color, hairline dividers. Notion-Mail-like but stripped of AI/calendar noise.

**Primary platform:** Windows 10/11. macOS/Linux are desirable but secondary; do not block on them.

---

## 2. Non-negotiables

| # | Requirement |
|---|---|
| 1 | **Rust-native UI via GPUI** (built on `gpui-kit`). No Electron. No embedded Chromium in the shell. |
| 2 | **Gmail via IMAP + SMTP with an app password.** No OAuth for v1. |
| 3 | **Local-first:** SQLite cache, search works offline, credentials in the OS keychain. |
| 4 | **Safe HTML:** sanitize, never execute scripts, block remote images by default, open links in the system browser. |
| 5 | **Slate design tokens** (§11) implemented faithfully. |
| 6 | Core logic separated from UI and **unit-tested**. |

---

## 3. Stack

> Crate versions below are indicative. **Confirm against current docs and pin exact versions.**

| Concern | Crate / choice | Why / notes |
|---|---|---|
| UI framework | `gpui` via **`gpui-kit`** (`gpui-pre` + `gpui-component` + `gpui-shell`) | Only sane base for a standalone GPUI app: gives widgets, theme system, docs. Raw GPUI has almost no reusable widgets. Reference: gpui-kit.com |
| IMAP | `async-imap` + custom raw `UID FETCH` | `Fetch` exposes `gmail_labels()` and `gmail_msg_id()` but **not** `X-GM-THRID`; drive a raw fetch for thread IDs (§8). |
| SMTP | `lettre` (tokio + rustls) | Mature async mail sender |
| MIME parse | `mail-parser` | Robust, fast; handles multipart/CID |
| HTML sanitize | `ammonia` | Rust HTML sanitizer |
| HTML parse (blocks) | `scraper` / `html5ever` | For the v1 block renderer |
| HTML render (later) | `blitz` (beta, pin exact) | Optional high-fidelity reader; see §10 |
| Storage | `rusqlite` (`bundled`) + FTS5 | Single-file DB, offline search |
| Secrets | `keyring` | Windows Credential Manager |
| Async/runtime | `tokio` | Networking + background sync |
| Serialization | `serde`, `serde_json` | |
| Time | `chrono` or `time` | |
| Errors | `thiserror` (libs), `anyhow` (app) | |
| Logging | `tracing`, `tracing-subscriber` | Never log secrets |
| Paths/config | `directories` | Standard app data dir |
| HTTP (cid/images later) | `reqwest` (rustls) | Only if/when attachments/images are fetched |

**Licensing:** `gpui` is Apache-2.0. **Zed's internal `ui` crate is GPL — do not copy it.** Use `gpui-component` (verify its license) or write your own widgets. `blitz` is MIT/Apache-2.0. `async-imap` is Apache/MIT (verify). Keep a `THIRD_PARTY_LICENSES.md` as you go.

---

## 4. Workspace layout

```
sift/                         # repo root (currently C:\Projects\email-website; rename when convenient)
├─ Cargo.toml                 # [workspace] members
├─ Cargo.lock                 # commit this
├─ BUILD_PLAN.md
├─ THIRD_PARTY_LICENSES.md
├─ assets/
│  ├─ fonts/                  # Inter (bundle; don't rely on system)
│  └─ icons/
└─ crates/
   ├─ mail-core/              # NO UI. All correctness lives here.
   │  └─ src/
   │     ├─ lib.rs
   │     ├─ model.rs          # Account, Mailbox, Thread, Message, Address
   │     ├─ store.rs          # rusqlite, migrations, FTS, queries
   │     ├─ imap.rs           # connect, list, raw UID FETCH, IDLE
   │     ├─ smtp.rs           # lettre send + APPEND to Sent
   │     ├─ sync.rs           # orchestration, incremental sync
   │     ├─ sanitize.rs       # ammonia + remote-image policy
   │     ├─ thread.rs         # thread-id grouping logic
   │     └─ error.rs
   ├─ mail-render/            # HTML -> blocks (v1); Blitz integration (later)
   │  └─ src/
   │     ├─ lib.rs
   │     ├─ blocks.rs         # Block model: Heading/Paragraph/List/Quote/Table/Image
   │     └─ html_to_blocks.rs
   └─ app/                    # package `sift` — GPUI binary
      └─ src/
         ├─ main.rs
         ├─ state.rs          # AppState + child entities
         ├─ theme.rs          # Slate tokens -> GPUI/gpui-component theme
         ├─ keymap.rs         # actions! + bindings
         ├─ async_bridge.rs   # tokio tasks -> entity notify
         └─ views/
            ├─ root.rs        # three-pane shell
            ├─ sidebar.rs
            ├─ thread_list.rs
            ├─ reader.rs
            ├─ composer.rs
            ├─ command_palette.rs
            ├─ setup.rs       # first-run connect flow
            └─ settings.rs
```

**Rule:** `mail-core` and `mail-render` must not depend on `app` or GPUI. They build and test headlessly.

---

## 5. Setup & prerequisites (Windows)

1. Install **Rust (stable, MSVC toolchain)**:
   ```
   rustup default stable-x86_64-pc-windows-msvc
   ```
2. Install **Visual Studio Build Tools** with **"Desktop development with C++"** and the **Windows 10/11 SDK**.
3. GPUI on Windows uses **Win32 + Direct3D 11 + DirectWrite**. No extra runtime needed; **do not bundle Chromium**.
4. Build & run:
   ```
   cargo build
   cargo run -p sift
   cargo test --workspace
   ```

**Sanity check before anything else:** get a minimal GPUI window rendering on Windows. If the toolchain fails here, fix it before touching mail code.

---

## 6. Checkpoint 0 — The spike (do this first)

Goal: kill the two biggest unknowns before committing.

**A. Toolchain:** GPUI hello-world window on Windows builds and runs.

**B. HTML rendering path.** Evaluate, in order:
1. **Block renderer** (guaranteed): parse a real newsletter HTML into blocks and paint with GPUI text. If this works, v1 has a reader.
2. **Blitz** (optional, time-boxed to ~1–2 days): can Blitz render HTML to a texture/surface that GPUI can composite? If it's a swamp, stop — do not sink the project into it.

**Deliverable:** a short note in the repo (`docs/spike.md`) stating: toolchain OK?, block renderer OK?, Blitz viable (yes/no)? Record pinned dependency versions.

**Decision rule:** Block renderer is the v1 baseline. Blitz is an enhancement added later only if the spike says it's clean. **Never** use the GPUI WebView2 path for v1 (experimental on Windows: composites above the GPU surface, breaks overlays/clipping, needs DirectComposition disabled).

---

## 7. Data model (SQLite)

Use `rusqlite` with `bundled`. Enable **FTS5** (verify availability). Run migrations on startup.

```sql
CREATE TABLE accounts (
  id           INTEGER PRIMARY KEY,
  email        TEXT NOT NULL UNIQUE,
  display_name TEXT,
  created_at   INTEGER NOT NULL
);

CREATE TABLE mailboxes (
  id             INTEGER PRIMARY KEY,
  account_id     INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  name           TEXT NOT NULL,           -- e.g. "[Gmail]/All Mail", "INBOX"
  delimiter      TEXT,
  role           TEXT,                    -- inbox|sent|drafts|trash|spam|archive|all|label
  uidvalidity    INTEGER,
  uidnext        INTEGER,
  last_synced_at INTEGER,
  UNIQUE(account_id, name)
);

CREATE TABLE threads (
  id              INTEGER PRIMARY KEY,
  account_id      INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  gmail_thread_id INTEGER,
  subject         TEXT,
  last_message_at INTEGER,
  unread_count    INTEGER NOT NULL DEFAULT 0,
  starred         INTEGER NOT NULL DEFAULT 0,
  UNIQUE(account_id, gmail_thread_id)
);

CREATE TABLE messages (
  id             INTEGER PRIMARY KEY,
  account_id     INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  thread_id      INTEGER REFERENCES threads(id) ON DELETE CASCADE,
  mailbox_id     INTEGER REFERENCES mailboxes(id),
  uid            INTEGER,
  gmail_msg_id   INTEGER,
  gmail_thread_id INTEGER,
  message_id     TEXT,                   -- Message-ID header
  in_reply_to    TEXT,
  references_hdr TEXT,                   -- raw References header
  from_addr      TEXT,
  to_addrs       TEXT,                   -- JSON array
  cc_addrs       TEXT,
  bcc_addrs      TEXT,
  subject        TEXT,
  sent_at        INTEGER,
  internal_date  INTEGER,
  snippet        TEXT,
  flags          TEXT,                   -- JSON array, e.g. ["\\Seen","\\Flagged"]
  labels         TEXT,                   -- JSON array (X-GM-LABELS)
  has_attachments INTEGER NOT NULL DEFAULT 0,
  body_fetched   INTEGER NOT NULL DEFAULT 0,
  body_text      TEXT,
  body_html      TEXT,                   -- SANITIZED html only
  raw_path       TEXT,                   -- optional .eml cache path
  UNIQUE(account_id, mailbox_id, uid)
);

CREATE INDEX idx_messages_thread        ON messages(thread_id);
CREATE INDEX idx_messages_mailbox_date  ON messages(mailbox_id, internal_date DESC);
CREATE INDEX idx_messages_gmail_thrid   ON messages(account_id, gmail_thread_id);

CREATE VIRTUAL TABLE messages_fts USING fts5(
  subject, from_addr, to_addrs, body_text,
  content='messages', content_rowid='id'
);
-- Keep FTS in sync with triggers on INSERT/UPDATE/DELETE, or upsert explicitly.
-- If triggers are fiddly, use a contentless FTS table and write to it manually.

CREATE TABLE sync_state (
  account_id INTEGER NOT NULL,
  mailbox_id INTEGER NOT NULL,
  uidvalidity INTEGER,
  last_uid    INTEGER,
  PRIMARY KEY (account_id, mailbox_id)
);
```

Notes:
- **Never store the app password in SQLite.** Use `keyring` (§13).
- Prefer storing parsed body text + sanitized HTML; optionally cache raw `.eml` under the app data dir.
- Gmail labels double as IMAP folders; keep `mailboxes` as the folder/label registry and `messages.labels` for per-message label sets.

---

## 8. Sync design (IMAP)

### Connection
- `imap.gmail.com:993`, TLS.
- Login: email + **app password**.
- Send `ID` command (RFC 2971) with a client name/contact — Gmail recommends it.
- Check `CAPABILITY` for `X-GM-EXT-1`.

### Discover folders/labels
- Use `LIST` (and special-use / XLIST where available) to find:
  `INBOX`, `[Gmail]/All Mail`, `[Gmail]/Sent Mail`, `[Gmail]/Drafts`, `[Gmail]/Trash`, `[Gmail]/Spam`, `[Gmail]/Starred`, `[Gmail]/Important`, plus user labels.
- Map special folders to `mailboxes.role`.

### Initial sync (recent window)
- Default: **last 90 days** from `[Gmail]/All Mail` (configurable 30/90/365 in first-run).
- `SELECT` the mailbox; record `UIDVALIDITY` and `UIDNEXT`.
- Fetch **envelopes only** (no bodies) for the window:
  ```
  UID FETCH <set> (UID FLAGS INTERNALDATE RFC822.SIZE ENVELOPE
                   BODY.PEEK[HEADER.FIELDS (MESSAGE-ID IN-REPLY-TO REFERENCES
                                            FROM TO CC SUBJECT DATE)]
                   X-GM-MSGID X-GM-THRID X-GM-LABELS)
  ```
- `async-imap`'s high-level `Fetch` **does not expose `X-GM-THRID`.** Drive the raw `UID FETCH` and parse the response attributes yourself; `X-GM-MSGID` and `X-GM-LABELS` are available, but reading them in the same raw call is simplest and cheapest. Use `BODY.PEEK` so fetching never marks mail `\Seen`.

### Threading
- Primary key: `X-GM-THRID` (Gmail-native, accurate).
- Fallback when absent: group by normalized `Subject` + `References`/`In-Reply-To`.
- One row in `threads` per `gmail_thread_id` per account; messages reference `thread_id`.

### Lazy bodies
- Do **not** download bodies during initial sync.
- On open: fetch `BODY.PEEK[]` for that UID, parse with `mail-parser`, extract text/html, sanitize HTML, store, set `body_fetched=1`.
- Inline `cid:` images: resolve against parts only when fetched; cap size.

### Incremental sync
- Poll or `IDLE`. On new mail: `UID FETCH <last_uid+1>:*` for envelopes.
- On flag/label changes: re-fetch `FLAGS` and `X-GM-LABELS` for affected UIDs.
- Handle `UIDVALIDITY` change by invalidating that mailbox and resyncing.
- Handle deletions best-effort (compare UID sets); don't block on `VANISHED`.

### Limits & backoff
- Gmail: ~**15 simultaneous IMAP connections**, daily bandwidth caps. Use **1–2 connections per account**, sequential fetches, exponential backoff on errors.
- Never hammer retries. Surface a clear "reconnecting…" state.

### App password setup (document in UI)
1. Google Account → Security → enable **2-Step Verification**.
2. Go to **App passwords**, generate one for "Mail".
3. Paste the 16-character password into the app.
- If the account uses **Advanced Protection**, app passwords are unavailable — surface a precise error.

---

## 9. Sending (SMTP)

- `smtp.gmail.com:465` (implicit TLS) via `lettre`, rustls.
- Build MIME with `mail-parser`/`lettre` builders; set:
  - `From`, `To`, `Cc`, `Bcc`, `Subject`, `Date`, `Message-ID` (generate if new)
  - `In-Reply-To: <parent Message-ID>`
  - `References: <parent References…> <parent Message-ID>`
- Send.
- **Append a copy** to `[Gmail]/Sent Mail` via IMAP `APPEND` with `\Seen`.
- Insert locally into the thread immediately (optimistic), then reconcile with server on next sync.
- **v1 compose is plain text** with auto-linked URLs. Do not build a rich-text engine yet; it affects sanitization and MIME complexity.

---

## 10. HTML rendering

### v1 — block renderer (baseline)
Pipeline: **sanitize → parse → blocks → GPUI elements.**

1. Sanitize with `ammonia`: strip `<script>`, `<iframe>`, `<object>`, event handlers, `javascript:` URLs, and their subtrees.
2. Remove remote images by default (`http(s)`/protocol-relative `src`); keep `cid:` references for inline parts already fetched. Provide a per-message **"Load images"** action.
3. Parse into a neutral `Block` model:
   `Heading(level)`, `Paragraph`, `Quote`, `List{ordered, items}`, `Code`, `Rule`, `Image{src, alt}`, `Table{rows}`, `Link`.
4. Render blocks with GPUI text/layout. Text must be selectable; links clickable via `cx.open_url` (external browser only).

**Tables:** many newsletters are nested layout tables. Heuristic: treat a table as a real table only if it has an explicit header row or ≥2 consistent rows × ≥2 columns; otherwise unwrap its contents. Drop rows whose cells are all empty.

**Hidden content:** skip elements with `display:none`, `visibility:hidden`, `mso-hide:all`, or the `hidden` attribute, including subtrees. Decode and drop zero-width padding characters used to prop up preheaders.

### Later — Blitz (optional)
If Checkpoint 0 proves Blitz↔GPUI compositing is clean, add it as a **"Rich view"** reader mode. Keep the block renderer as the default/fallback. Do not make Blitz a hard dependency of the app until it's proven.

---

## 11. UI specification — "Slate"

### Tokens

| Role | Value | Notes |
|---|---|---|
| App canvas | `#FAFAF9` | warm-neutral, not pure white |
| Panes | `#FFFFFF` | list + reader |
| Hairline | `#EDEDEB` | 1px dividers only |
| Text primary | `#1F1F1E` | |
| Text secondary | `#6B6B69` | snippets, timestamps |
| Text tertiary | `#9A9A97` | counts, placeholders |
| Hover | `#F3F3F1` | row hover |
| Selected | `#ECECEA` | active row |
| Accent | `#2F6FEB` | unread dot, links, focus ring |
| Accent tint | `#EAF1FD` | |
| Radius | 6px controls, 8px panes | |
| Shadow | `0 4px 16px rgba(0,0,0,.08)` | **only** popovers/menus |
| Type | Inter; UI 13px; body 15px/1.6; reader subject 20px semibold | bundle the font |
| Motion | 120–160ms ease-out | subtle only |

**Discipline:** one accent; hairline dividers instead of cards; shadows only for floating surfaces.

### Layout

```
┌────┬──────────────┬───────────────────────────┐
│rail│  list (360)  │  reader (fills)           │
│ 56 │  view title  │  subject · participants   │
│    │  ──────────  │  body (safe render)       │
│    │  rows…       │  ──────────               │
│    │              │  reply box                │
└────┴──────────────┴───────────────────────────┘
```

- **Rail (56px):** account avatar, Inbox, Search, Settings (bottom).
- **List (360px, resizable 320–420):** view title + count, view tabs, virtualized rows.
- **Reader:** subject, participant line, body, inline reply.
- **Narrow (<900px):** collapse to list-only, push to reader.

### Row anatomy
- sender (semibold if unread) · subject · muted snippet · right-aligned time
- 2px accent dot at left when unread
- star + archive appear on hover
- attachment/thread-count indicators if present

### Navigation (sidebar)
Fixed minimal views: **Inbox, Unread, Starred, Sent, Drafts, All Mail**, plus a **Labels** section listing Gmail user labels. Do not mirror every Gmail system folder.

### Keyboard map
| Key | Action |
|---|---|
| `j` / `k` | next / previous thread |
| `Enter` or `o` | open selected |
| `e` | archive |
| `s` | star |
| `u` | toggle unread |
| `r` | reply |
| `a` | reply all |
| `f` | forward |
| `c` | compose |
| `/` | search |
| `Cmd/Ctrl+K` | command palette |
| `Esc` | close/back |

Actions are **optimistic** with a 5-second **Undo** toast (archive/star/label).

### First-run flow
1. Welcome; one line: "Your mail stays on this machine."
2. Email + app password (inline link to Google app passwords; show/hide toggle).
3. Validate login with **precise** errors: wrong password / IMAP disabled / app password missing / Advanced Protection.
4. Import range: 30 / **90** / 365 days.
5. Cancellable progress ("syncing 1,204 of ~3,800…").
6. Land in Inbox with a calm "syncing the rest in the background" note — never a blocking spinner.

### States to design
Empty inbox, empty search, loading thread, offline (cached mail still readable), sync error with retry, sending/sent/failed, no-results, first-run.

### Compose
Floating panel: To / Cc / Bcc chips, Subject, plain-text body (auto-link), Send. Plain text in v1.

### Dark mode
Light-only in v1, but structure tokens/theme so a dark variant is a toggle later, not a rewrite.

---

## 12. GPUI implementation notes

> GPUI / gpui-kit APIs are pre-1.0 and change. Treat the snippets below as **patterns**, and confirm exact signatures against the pinned version's docs and examples.

### App structure
- Root entity `AppState` owns child entities: `Sidebar`, `ThreadList`, `Reader`, `Composer`, `CommandPalette`, `Settings`.
- Each screen implements `Render` and renders from its own state; call `cx.notify()` after mutations.
- Follow gpui-kit's `init`/`open_window` setup (see gpui-kit docs), not raw `Application::new()` unless that's what the pinned version expects.

### Illustrative pattern
```rust
// Pattern only — verify against pinned gpui/gpui-kit.
use gpui::*;

struct ThreadList { /* ... */ }

impl Render for ThreadList {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().flex().flex_col().gap_1().children(self.rows.iter().map(|r| {
            div().h_flex().gap_2().px_3().py_2().hover(|s| s.bg(...))
               .on_click(cx.listener(move |this, _ev, _w, cx| { this.select(r.id); cx.notify(); }))
               .child(r.subject.clone())
        }))
    }
}
```

### Lists
- Use GPUI's virtualized list (`uniform_list` or gpui-component's list) for the thread list. Never render thousands of rows eagerly.
- If hover/scroll degrades at scale, promote each row to its own `Entity` — this is the documented GPUI performance lever (GPUI caches at the **view** boundary, not the row).

### Keyboard
- Declare `actions!(mail, [NextThread, PrevThread, OpenThread, Archive, Star, ToggleUnread, Reply, ReplyAll, Forward, Compose, Search, CommandPalette, Close]);`
- Bind keys centrally in `keymap.rs`; handle with `on_action(...)`.
- Ensure keybindings only fire when the list (not a text field) has focus.

### Async bridge
- Run IMAP/SMTP/DB work on `tokio` tasks off the UI thread.
- Push results back via a channel or `cx.spawn(...)` and update entities with `cx.notify()`.
- Never block the render thread on network or disk.

### Theme
- Map Slate tokens into a `theme.rs` struct (or gpui-component's theme system).
- Bundle Inter; set UI/body/subject sizes per §11.
- Prefer flex helpers (`h_flex`, `v_flex`, `gap_*`, `rounded_md`) matching the token scale.

### Links & external content
- Always `cx.open_url(...)` for links; never navigate in-app.
- No network fetch during render. Loading images is an explicit user click.

---

## 13. Security checklist

- [ ] Sanitize all HTML with `ammonia` before it reaches the renderer.
- [ ] Never execute scripts; no JS engine in the reader.
- [ ] Block remote images (and remote CSS/fonts) by default; per-message consent to load.
- [ ] Strip `javascript:`, `data:` (except known inline `cid` images), and `file:` URLs.
- [ ] Open links only via the system browser.
- [ ] Store the app password in the OS keychain (`keyring`); never in SQLite, logs, or crash output.
- [ ] Use TLS for IMAP (993) and SMTP (465); never disable certificate validation.
- [ ] Cap HTML/attachment sizes; guard against deeply nested/billion-laughs-style structures.
- [ ] No telemetry. Private tool.
- [ ] Redact secrets in all error messages surfaced to UI/logs.

---

## 14. Testing strategy

- **`mail-core` (headless, required):**
  - store migrations, upsert, FTS search
  - MIME parsing fixtures (multipart, CID, quoted-printable, UTF-7 labels)
  - threading: X-GM-THRID grouping + References fallback
  - MIME building for replies (In-Reply-To/References correctness)
  - sanitizer: hostile-corpus tests (no script/handler/remote URL/`file:` survives)
- **`mail-render`:**
  - golden tests: HTML fixture → expected `Block` tree
  - hidden-content, preheader padding, nested layout tables
- **Integration:**
  - if practical, run against a local IMAP test server or recorded fixtures; otherwise keep network code behind a trait and test the pure parts.
- **Manual UI checklist** per checkpoint (keyboard, optimistic undo, offline, first-run, error states).

---

## 15. Build checkpoints (one continuous build, verifiable gates)

> "Full client in one push" means one overall effort — but each checkpoint must pass before moving on.

**C0 — Spike (go/no-go).**
Toolchain renders a window; block renderer proven on a real email; Blitz viability noted.
*Accept:* `docs/spike.md` written; pinned deps committed.

**C1 — `mail-core` sync to CLI.**
Connect, discover folders, initial envelope sync (90 days), thread IDs stored, FTS populated for subjects/senders.
*Accept:* a CLI/test prints correctly threaded recent mail; `cargo test -p mail-core` green.

**C2 — GPUI shell on mock data.**
Three-pane, Slate theme, virtualized list, keyboard nav, command palette skeleton.
*Accept:* app runs on Windows; `j/k/Enter` work; visual matches §11.

**C3 — Real read + search.**
Wire `mail-core` to UI; list + reader (block renderer); lazy body fetch; FTS search.
*Accept:* open real threads, read text + basic HTML, search across synced mail; offline read works.

**C4 — Actions.**
Mark read/unread, star, archive, apply labels → IMAP; optimistic + undo; reconcile on sync.
*Accept:* actions persist to Gmail and survive restart.

**C5 — Compose / reply / send.**
Plain-text composer; SMTP send; `APPEND` to Sent; correct threading headers.
*Accept:* a reply appears in the right thread in Gmail and in-app.

**C6 — HTML fidelity.**
Improve block renderer; add Blitz reader only if C0 approved it; image consent flow.
*Accept:* representative newsletters render legibly; remote images blocked until clicked.

**C7 — Hardening & polish.**
Keychain, settings, precise errors, loading/empty/offline states, focus handling, performance at scale.
*Accept:* §13 checklist complete; no secrets logged; smooth at 5k+ threads.

---

## 16. Definition of done — v1

- Connects to a Gmail account with an app password; credentials in the OS keychain.
- Syncs ~90 days, threads correctly (Gmail thread IDs), reads cached mail offline.
- Three-pane Slate UI, keyboard-first, command palette.
- Reads text and HTML safely (sanitized, scripts impossible, images blocked by default).
- Searches locally (FTS5).
- Composes/replies/forwards and sends; sent copy appears in Gmail's Sent.
- Read/unread, star, archive, labels work and persist.
- Clear first-run, loading, empty, offline, and error states.
- Core logic unit-tested; hostile-HTML corpus test passes.
- No Electron, no bundled Chromium.

---

## 17. Risks & gotchas

| Risk | Reality | Mitigation |
|---|---|---|
| GPUI pre-1.0 churn / fragmented forks | Breaking changes; ecosystem split into `gpui-kit`, `gpui-ce`, `gpui-unofficial` | Pin exact versions; keep UI thin; use gpui-kit; read its docs/examples |
| Blitz↔GPUI integration undocumented | Blitz is beta; GPU compositing path isn't a public recipe | Time-box spike; block renderer is the fallback |
| Windows build friction | Needs MSVC + Windows SDK; D3D11; DirectComposition quirks | Prove toolchain in C0 |
| `X-GM-THRID` missing from `async-imap` Fetch API | Parsed internally but not exposed | Raw `UID FETCH` + custom response parsing |
| Gmail limits | ~15 IMAP connections, daily bandwidth caps | 1–2 connections, sequential fetches, backoff |
| App passwords blocked by Advanced Protection | No app password possible | Detect at login; show precise error; OAuth is a later path |
| HTML email is messy | Broken markup, nested tables, tracking pixels | Robust sanitizer + block heuristics; text fallback |
| Large mailboxes | Memory/CPU blowups | Lazy bodies, virtualization, pagination |
| Accessibility | GPUI a11y immature | Accept for personal v1; revisit with gpui-ce/AccessKit |
| Licensing traps | Zed's `ui` crate is GPL | Use gpui-component / own widgets; track licenses |
| Testing difficulty | GPUI UI is hard to test | All logic in `mail-core` with unit tests |

---

## 18. Assumptions & open items

Assumed unless the user says otherwise:

- **One Gmail account**, single user.
- **Windows-first**; macOS/Linux best-effort.
- **Plain-text compose** in v1 (rich text later).
- **Light theme** in v1, dark-ready tokens.
- **Attachments** are a fast-follow after v1 (view + send).
- **No notifications, no snooze, no AI, no calendar** in v1.
- Fixed minimal sidebar + a Labels section (not full Gmail folder mirroring).

Open items to confirm with the user before/while building:

1. Attachment handling timing (v1 vs fast-follow).
2. Whether to invest in the Blitz rich-view once the spike result is known.
3. Desktop packaging/installer (portable `.exe` vs installer) — post-v1.

---

## 19. Useful references

- **GPUI (upstream):** https://gpui.rs · Zed repo `crates/gpui`
- **gpui-kit (chosen base):** https://gpui-kit.com — docs, components, webview notes
- **GPUI CE (alt):** https://gpui-ce.github.io/ — community fork, Windows+web, AccessKit
- **Blitz:** https://blitz.is/status/css · https://github.com/dioxuslabs/blitz
- **async-imap:** https://docs.rs/async-imap · https://github.com/async-email/async-imap
- **Gmail IMAP extensions:** https://developers.google.com/gmail/imap/imap-extensions
- **Reference implementations (read these):**
  - Spool (GPUI email client, macOS): https://github.com/wes/spool
  - Aviary (GPUI Kit, Gmail/IMAP/SMTP, Blitz): https://github.com/Catvert/aviary
  - msgvault-gpui (gpui-kit, three-pane, labels): https://github.com/penso/msgvault-gpui

---

## 20. Builder agent — first actions

1. Read this document fully.
2. Confirm toolchain (§5) with a minimal GPUI window.
3. Run Checkpoint 0 (§6) and write `docs/spike.md`.
4. Scaffold the workspace (§4) and pin dependencies.
5. Build `mail-core` headlessly to Checkpoint 1 before touching the UI.
6. Proceed checkpoint by checkpoint (§15); commit at each gate.
7. If any non-negotiable (§2) is blocked, stop and report — do not substitute.

---
