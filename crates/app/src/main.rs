mod keymap;
mod mock;
mod state;
mod theme;
mod views;

use gpui_kit::*;
use theme::{SiftAssets, apply_slate_theme};
use views::root::AppRoot;

fn main() {
    tracing_subscriber::fmt::init();

    gpui_kit::application()
        .with_assets(SiftAssets)
        .run(|cx| {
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

            gpui_kit::open_window(options, cx, |window, cx| {
                cx.new(|cx| AppRoot::new(window, cx))
            })
            .expect("failed to open GPUI window");
        });
}
