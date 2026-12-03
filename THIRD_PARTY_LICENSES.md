# Third-Party Licenses

Tracked per `BUILD_PLAN.md` §3. All dependencies in use are permissive (Apache-2.0 / MIT / ISC). Zed's GPL `ui` crate is not used.

| Crate | Version | License | Role |
|---|---|---|---|
| `gpui-kit` | `0.12.0` | `Apache-2.0` | Umbrella UI facade (`gpui-pre 0.3.15`, `gpui-base 0.12.0`, `gpui-component 0.12.0`, `gpui-kit-assets 0.12.0` — all `Apache-2.0`) |
| `rusqlite` | `0.43.0` | `MIT` | SQLite bindings + bundled SQLite / FTS5 |
| `ammonia` | `4.2.5` | `MIT OR Apache-2.0` | HTML sanitization |
| `scraper` | `0.29.0` | `ISC` | HTML5 DOM parsing (`html5ever` `MIT OR Apache-2.0`) |
| `serde` | `1.0.229` | `MIT OR Apache-2.0` | Serialization |
| `thiserror` | `2.0.21` | `MIT OR Apache-2.0` | Library error types |
| `anyhow` | `1.0.105` | `MIT OR Apache-2.0` | Application error handling |
| `tracing` | `0.1.44` | `MIT` | Structured logging |
| `tracing-subscriber` | `0.3.23` | `MIT` | Log formatting |
| `url` | `2.5.9` | `MIT OR Apache-2.0` | URL parsing and scheme validation |
