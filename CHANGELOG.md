# Changelog

All notable changes and checkpoint milestones for **Sift** (personal Gmail desktop client in Rust + GPUI) are documented in this file.

## [Unreleased]

### Checkpoint 0 — Spike & Toolchain Verification
- Initialized Rust workspace (`crates/mail-core`, `crates/mail-render`, `crates/app`) with exact pinned versions in `Cargo.toml` and `Cargo.lock`, plus license tracking in `THIRD_PARTY_LICENSES.md`.
- Verified Windows toolchain (`rustc 1.100.1`, VS 2022 VC++ Tools, Windows SDK `10.0.26100.0`) by building and launching a native GPUI window via `gpui-kit 0.12.0` (`gpui-pre 0.3.15`).
- Verified `rusqlite 0.43.0` (`bundled`) compiles on Windows with FTS5 enabled.
- Built hostile-HTML sanitization (`mail_core::sanitize::sanitize_html` using `ammonia 4.2.5`) with size bounds, hidden-element normalization, dangerous tag/URL stripping, and default remote image blocking.
- Built neutral HTML-to-block parser (`mail_render::html_to_blocks` using `scraper 0.29.0`) with layout-table unwrapping, hidden preheader/zero-width padding stripping, and recursion depth guards.
- Built GPUI Slate reader spike (`crates/app/src/block_view.rs`) supporting selectable text, external link clicks (`cx.open_url`), blocked-image toggle, and fixed scroll/table flex-shrink layout.
- Evaluated optional Blitz compositing (`blitz-* 0.3.0-beta.6` + `anyrender_vello_cpu 0.19.0`) in an isolated spike (`docs/spike.md`): confirmed viable for optional C6 "Rich view", keeping the Block renderer as the v1 baseline.
