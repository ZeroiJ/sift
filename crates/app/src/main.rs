mod keymap;
mod state;
mod theme;
mod views;
mod workers;

use std::path::PathBuf;

use gpui_kit::*;
use mail_core::store::default_db_path;
use theme::{SiftAssets, apply_slate_theme};
use views::root::AppRoot;
use workers::{credentials_from_env, spawn_workers};

fn resolve_db_path() -> anyhow::Result<PathBuf> {
    if let Some(custom) = std::env::var_os("SIFT_DB_PATH") {
        let p = PathBuf::from(custom);
        if !p.as_os_str().is_empty() {
            return Ok(p);
        }
    }
    Ok(default_db_path()?)
}

fn main() {
    tracing_subscriber::fmt::init();

    let db_path = resolve_db_path().expect("failed to resolve Sift SQLite database path");
    let creds = credentials_from_env();
    let sync_days: u16 = std::env::var("SIFT_SYNC_DAYS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(90);

    let (workers, event_rx) =
        spawn_workers(&db_path, creds).expect("failed to open Sift database and workers");

    gpui_kit::application()
        .with_assets(SiftAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            apply_slate_theme(cx);
            keymap::register(cx);

            let bounds = Bounds::centered(None, size(px(1180.), px(780.)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Sift".into()),
                    ..Default::default()
                }),
                ..Default::default()
            };

            let mut workers = Some(workers);
            let mut event_rx = Some(event_rx);
            gpui_kit::open_window(options, cx, move |window, cx| {
                let w = workers.take().expect("single window startup");
                let rx = event_rx.take().expect("single window startup");
                cx.new(|cx| AppRoot::new(w, rx, sync_days, window, cx))
            })
            .expect("failed to open GPUI window");
        });
}
