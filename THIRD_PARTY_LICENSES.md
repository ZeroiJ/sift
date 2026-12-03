# Third-Party Licenses

Tracked per `BUILD_PLAN.md` §3. All dependencies in use are permissive (Apache-2.0 / MIT / ISC / CDLA-Permissive-2.0). Zed's GPL `ui` crate is not used.

| Crate | Version | License | Role |
|---|---|---|---|
| `gpui-kit` | `0.12.0` | `Apache-2.0` | Umbrella UI facade (`gpui-pre 0.3.15`, `gpui-base 0.12.0`, `gpui-component 0.12.0`, `gpui-kit-assets 0.12.0` — all `Apache-2.0`) |
| `async-imap` | `0.12.0` | `MIT OR Apache-2.0` | Async IMAP client |
| `imap-proto` | `0.17.0` | `MIT OR Apache-2.0` | IMAP wire parser (`GmailThrId`, `GmailMsgId`, `GmailLabels`) |
| `mail-parser` | `1.0.3` | `Apache-2.0 OR MIT` | RFC 5322 / RFC 2047 / MIME parsing |
| `rusqlite` | `0.43.0` | `MIT` | SQLite bindings + bundled SQLite / FTS5 |
| `ammonia` | `4.2.5` | `MIT OR Apache-2.0` | HTML sanitization |
| `scraper` | `0.29.0` | `ISC` | HTML5 DOM parsing (`html5ever` `MIT OR Apache-2.0`) |
| `tokio` | `1.54.1` | `MIT` | Async runtime and TCP networking |
| `tokio-rustls` | `0.26.6` | `MIT OR Apache-2.0` | Async TLS wrapper |
| `rustls` | `0.23.47` | `Apache-2.0 OR ISC OR MIT` | TLS 1.2/1.3 (`ring` crypto provider) |
| `rustls-pki-types` | `1.16.0` | `MIT OR Apache-2.0` | TLS server name / certificate types |
| `webpki-roots` | `1.0.12` | `CDLA-Permissive-2.0` | Mozilla root CA certificates |
| `futures-util` | `0.3.34` | `MIT OR Apache-2.0` | Async stream utilities |
| `chrono` | `0.4.45` | `MIT OR Apache-2.0` | Timestamps and RFC 3501 search dates |
| `directories` | `6.0.0` | `MIT OR Apache-2.0` | Per-user app data directory lookup |
| `serde` | `1.0.229` | `MIT OR Apache-2.0` | Serialization |
| `serde_json` | `1.0.154` | `MIT OR Apache-2.0` | JSON arrays for flags/labels/recipients |
| `thiserror` | `2.0.21` | `MIT OR Apache-2.0` | Library error types |
| `anyhow` | `1.0.105` | `MIT OR Apache-2.0` | CLI / app error handling |
| `tracing` | `0.1.44` | `MIT` | Structured logging |
| `tracing-subscriber` | `0.3.23` | `MIT` | Log formatting |
| `url` | `2.5.9` | `MIT OR Apache-2.0` | URL parsing and scheme validation |
| `winres` | `0.1.12` | `MIT` | Build-time Windows resource embedding (executable icon) |
| `toml` | `0.5.11` | `MIT OR Apache-2.0` | Transitive build dependency of `winres` |

## Assets

- **App icon** (`assets/icons/sift.png`, `assets/icons/sift.ico`): placeholder artwork sourced from [Pinterest](https://pin.it/4HcoAT1Vx). It is not original to this project and is **not** covered by the code license. Replace with original artwork before any public, commercial, or redistributable release.
