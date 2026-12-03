<div align="center">

<img src="assets/icons/sift.png" alt="Sift app icon" width="112" />

# Sift

**A quiet, native Gmail client — written in Rust with GPUI.**

</div>

Sift is a personal, single-user desktop email client for Gmail. It syncs over IMAP, keeps mail locally in SQLite (with FTS5 full-text search), and renders HTML safely. The app is native and GPU-rendered with [GPUI](https://gpui.rs) via [gpui-kit](https://gpui-kit.com) — **no Electron, no bundled Chromium.**

> **Status:** early. Checkpoint 0 (toolchain + rendering spike) and Checkpoint 1 (`mail-core` IMAP sync + headless CLI) are complete. The GPUI three-pane UI is next.

## Why

- **Native, not a web app in a browser shell.** Rust + GPUI, low memory, fast startup.
- **Local-first.** Mail is cached in SQLite; search works offline.
- **Safe by default.** Email HTML is sanitized, scripts cannot run, and remote images (tracking pixels) are blocked until you ask for them.
- **Calm UI.** Three-pane, keyboard-first, one accent color — the "Slate" design language.

## Status & roadmap

| Checkpoint | Scope | State |
|---|---|---|
| C0 | Windows toolchain, block HTML renderer, Blitz feasibility | Done |
| C1 | `mail-core`: SQLite schema, Gmail IMAP sync, threading, headless CLI | Done |
| C2 | GPUI three-pane shell, Slate theme, keyboard nav | Next |
| C3 | Real list + reader, lazy bodies, FTS search | Planned |
| C4 | Read/star/archive/labels with optimistic undo | Planned |
| C5 | Compose / reply / forward / send (SMTP + Sent append) | Planned |
| C6 | HTML fidelity (optional Blitz "rich view") | Planned |
| C7 | Keychain credentials, settings, packaging | Planned |

Full spec: [BUILD_PLAN.md](BUILD_PLAN.md).

## Requirements

- **Windows 10/11** (primary; macOS/Linux best-effort)
- **Rust** stable with the MSVC toolchain (`rustup default stable-x86_64-pc-windows-msvc`)
- **Visual Studio Build Tools** with "Desktop development with C++" and the Windows 10/11 SDK
- A **Gmail account** with 2-Step Verification and an **App Password**

## Getting started

```powershell
# Build everything
cargo build

# Run the app (currently the Checkpoint 0 reader spike)
cargo run -p sift

# Run tests
cargo test --workspace
```

### Headless Gmail sync (Checkpoint 1)

Set an app password and sync ~90 days of envelope metadata, then print recent threads:

```powershell
$env:GMAIL_USER = "you@gmail.com"
$env:GMAIL_APP_PASSWORD = "xxxx xxxx xxxx xxxx"
cargo run -p mail-core --bin sift-cli
```

This creates a local database under `%LOCALAPPDATA%\sift\SiftMail\data\sift.db` by default. See [docs/c1-sync.md](docs/c1-sync.md) for details. **Never commit credentials.**

> App password: Google Account → Security → 2-Step Verification → App passwords. Unavailable if the account uses Advanced Protection.

## Project layout

```
crates/
├─ mail-core/    # Domain models, SQLite store + FTS5, IMAP/SMTP, sync, sanitization (headless, tested)
├─ mail-render/  # Neutral HTML → Block AST for safe reading
└─ app/          # GPUI binary (`sift`): views, Slate theme, keybindings
assets/icons/    # App icon (PNG + Windows ICO)
docs/            # Spike and checkpoint reports
```

## Design — "Slate"

| Token | Value |
|---|---|
| Canvas | `#FAFAF9` |
| Panes | `#FFFFFF` |
| Hairline | `#EDEDEB` |
| Text | `#1F1F1E` / `#6B6B69` / `#9A9A97` |
| Accent | `#2F6FEB` · tint `#EAF1FD` |
| Type | Inter · UI 13px · body 15/1.6 |

One accent, hairline dividers instead of cards, shadows only for floating menus.

## Documentation

- [BUILD_PLAN.md](BUILD_PLAN.md) — authoritative specification and roadmap
- [docs/spike.md](docs/spike.md) — Checkpoint 0 report
- [docs/c1-sync.md](docs/c1-sync.md) — Checkpoint 1 report
- [CHANGELOG.md](CHANGELOG.md) — notable changes
- [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md) — dependency and asset licensing

## Security

- Email HTML is sanitized with `ammonia` before rendering; scripts are stripped.
- Remote images are blocked by default; loading them is an explicit, per-message action.
- Links open in the system browser — the app never navigates.
- Credentials are never stored in SQLite or logs. The sync CLI reads them from environment variables; OS keychain storage lands in C7.
- TLS is required for IMAP (993) and SMTP (465).

## License

Code is licensed under **MIT OR Apache-2.0**. See [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md) for dependencies and asset notes.

## Credits

- Built on [GPUI](https://gpui.rs), [gpui-kit](https://gpui-kit.com), and the Rust mail ecosystem.
- **App icon** is placeholder artwork sourced from [Pinterest](https://pin.it/4HcoAT1Vx). It is not original to this project and is not covered by the code license — replace it with original artwork before any public, commercial, or redistributable use.
