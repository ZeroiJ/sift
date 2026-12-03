# Checkpoint 0 Spike Report

> Go/no-go evaluation for Windows GPUI toolchain, block HTML renderer, and optional Blitz compositing (`BUILD_PLAN.md` §6, §15).

## Summary

| Check | Status | Notes |
|---|---|---|
| Windows Toolchain & GPUI Window | **OK** | Compiles and opens native Win32/D3D11 window via `gpui-kit 0.12.0` (`gpui-pre 0.3.15`) with no manual toolchain hacks. |
| Bundled SQLite + FTS5 | **OK** | `rusqlite 0.43.0` (`bundled`) compiles `libsqlite3-sys` with MSVC and passes FTS5 query tests. |
| Block HTML Renderer (v1 baseline) | **OK** | `ammonia 4.2.5` + `scraper 0.29.0` -> `Block` tree -> GPUI `SelectableRichText` (`InteractiveText` + `TextSelectionHandle`) + `cx.open_url` verified. |
| Blitz Compositing (optional C6) | **VIABLE (Yes, defer to C6)** | `blitz-* 0.3.0-beta.6` + `anyrender_vello_cpu 0.19.0` compiles cleanly on Windows and rasterizes offscreen RGBA8 buffers (24ms resolve, 61ms paint in debug). Keep Block renderer as v1 baseline; add Blitz as optional "Rich view" in C6. |

---

## 1. Windows Toolchain Verification (§5, §6.A)

- **Rust:** `rustc 1.100.1 (20ddd0171 2026-11-25)` / `cargo 1.100.1`, default target `stable-x86_64-pc-windows-msvc`.
- **Visual Studio & SDK:** Visual Studio 2022 Community (`C:\Program Files\Microsoft Visual Studio\2022\Community`, `Microsoft.VisualStudio.Component.VC.Tools.x86.x64`) + Windows 10/11 SDK `10.0.26100.0`.
- **Observations:** Even though `cl.exe` and `link.exe` are not on the default shell `PATH`, Cargo's `cc` / `find-msvc-tools` discovers VS 2022 and links both `libsqlite3-sys` (`rusqlite` `bundled`) and `gpui-kit` (`gpui-pre-windows`) cleanly without running `vcvars64.bat`.
- **Runtime Check:** Built and launched `crates/app` (`gpui_kit::application()`, `gpui_kit::init(cx)`, `gpui_kit::open_window(...)`). Window `"Slate Mail — Checkpoint 0"` opened and remained active (`916x679` outer rect) with zero crashes.

---

## 2. Block HTML Renderer (§6.B.1, §10, §13)

Implemented across `crates/mail-core` (`sanitize.rs`) and `crates/mail-render` (`blocks.rs`, `html_to_blocks.rs`), rendered in `crates/app` (`block_view.rs`):

- **Sanitization boundary (`mail_core::sanitize::sanitize_html`):**
  - Enforces a 2 MiB input cap (`MAX_HTML_BYTES`).
  - Strips `<script>`, `<style>`, `<iframe>`, `<object>`, `<embed>`, `<applet>`, `<noscript>`, `<template>`, `<svg>`, `<math>`, and their subtrees via `ammonia::Builder::add_clean_content_tags`.
  - Strips `on*` event handlers, `javascript:`, `vbscript:`, `data:`, `file:`, and protocol-relative `//` URLs (`UrlRelative::Deny` + strict `attribute_filter`).
  - Blocks remote `<img src>` (`http`/`https`/`//`) by default and reports `blocked_remote_images`, while retaining validated `cid:` references and allowing remote images only when explicitly toggled (`SanitizePolicy::allow_remote_images`).
  - Collapses `style` strictly to `"display:none"` only when `display:none`, `visibility:hidden`, or `mso-hide:all` appears, dropping all other CSS.
- **Block parser (`mail_render::html_to_blocks`):**
  - Produces neutral `Block`s (`Heading`, `Paragraph`, `Quote`, `List`, `Code`, `Rule`, `Image`, `Table`, `Link`) with a `MAX_DOM_DEPTH = 128` recursion guard.
  - Skips `[hidden]` / `display:none` / `visibility:hidden` / `mso-hide:all` subtrees and strips zero-width preheader padding characters (`U+034F`, `U+200B..U+200D`, `U+2060`, `U+FEFF`, `U+00AD`).
  - Unwraps layout tables (`role="presentation"|"none"`, nested layout containers, single-column/inconsistent tables) and drops empty rows, keeping only real tables (`thead`/`th` or `>= 2` consistent rows x `>= 2` columns).
- **GPUI rendering (`crates/app/src/block_view.rs`):**
  - Renders blocks with Slate tokens (`#FAFAF9` canvas, `#FFFFFF` pane, `#EDEDEB` hairlines, `#1F1F1E` / `#6B6B69` text, `#2F6FEB` accent, `#EAF1FD` selection tint).
  - Supports text selection (`gpui_base::TextSelectionHandle`), inline styled runs, external link clicks via `cx.open_url`, and a "Load images" / "Block images" toggle.

---

## 3. Blitz Compositing Evaluation (§6.B.2)

Tested in an isolated scratch spike (`blitz-dom =0.3.0-beta.6`, `blitz-html =0.3.0-beta.6`, `blitz-paint =0.3.0-beta.6`, `blitz-traits =0.3.0-beta.6`, `anyrender =0.15.1`, `anyrender_vello_cpu =0.19.0`) without adding Blitz to the app's hard dependencies:

- **Build & Windows compatibility:** Compiled cleanly on Windows (`rustc 1.100.1`, 268 locked crates, 2m 38s cold debug build, zero extra C/C++ tools required).
- **Offscreen rasterization:** `HtmlDocument::from_html` + `doc.resolve(0.0)` + `blitz_paint::paint_scene` into `VelloCpuImageRenderer` (`640x360`) resolved layout in **24ms** and rasterized **61ms** (debug build) into a `921,600`-byte premultiplied RGBA8 buffer (`4,319` non-white rendered pixels).
- **GPUI compositing path & trade-offs:**
  - *Clean parts:* CPU rasterization via `anyrender_vello_cpu` produces pixels ready for `gpui::RenderImage` (after RGBA-to-BGRA channel swap) with zero conflict against GPUI's Win32/D3D11 surface. `blitz-dom` with `default-features = false, features = ["system-fonts", "svg"]` avoids pulling `blitz-net` or `blitz-shell`, and exposes `DocumentConfig::{net_provider, navigation_provider, shell_provider}` plus `BaseDocument::{hit, handle_ui_event}`.
  - *Integration work deferred to C6:* Forwarding GPUI pointer/scroll/keyboard events into `BaseDocument::handle_ui_event`, clipping/tiling tall newsletters so `RenderImage` allocations stay bounded, and bridging clipboard/selection highlights.
- **Decision:** **Blitz viable = Yes (for optional "Rich view" in C6).** Per §6 and §10, keep Blitz out of the hard dependency graph for C1–C5 and keep the Block renderer as the v1 baseline/fallback.

---

## 4. Pinned Versions

### Active workspace dependencies (`Cargo.toml` / `Cargo.lock`)
- `gpui-kit = "=0.12.0"` (`gpui-pre =0.3.15`, `gpui-component =0.12.0`, `gpui-base =0.12.0`, `gpui-kit-assets =0.12.0`)
- `rusqlite = "=0.43.0"` (`features = ["bundled"]`)
- `ammonia = "=4.2.5"`
- `scraper = "=0.29.0"` (`html5ever 0.40.1`)
- `serde = "=1.0.229"` (`features = ["derive"]`)
- `thiserror = "=2.0.21"`
- `anyhow = "=1.0.105"`
- `tracing = "=0.1.44"`
- `tracing-subscriber = "=0.3.23"`
- `url = "=2.5.9"`

### Evaluated / target versions for upcoming checkpoints
- **Blitz (optional C6):** `blitz-dom =0.3.0-beta.6`, `blitz-html =0.3.0-beta.6`, `blitz-paint =0.3.0-beta.6`, `blitz-traits =0.3.0-beta.6`, `anyrender =0.15.1`, `anyrender_vello_cpu =0.19.0`
- **C1+ crates verified on crates.io (to pin when added in C1):** `async-imap =0.12.0`, `lettre =0.11.25`, `mail-parser =1.0.3`, `keyring =4.2.0`, `tokio =1.54.1`, `serde_json =1.0.154`, `chrono =0.4.45`, `directories =6.0.0`, `reqwest =0.13.5`
