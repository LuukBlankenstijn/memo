mod app;
mod assets;
mod insert;
mod math;
mod math_dialog;
mod math_edit;
mod mute;
mod roundtrip;
mod theme;
mod todos;
mod view;

use std::path::PathBuf;

use gpui_kit::*;
use memo_core::{Store, SystemEnvironment};

fn data_dir() -> PathBuf {
    std::env::var_os("MEMO_DATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("XDG_DATA_HOME").map(|home| PathBuf::from(home).join("memo")))
        .or_else(|| {
            std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share/memo"))
        })
        .expect("HOME is set")
}

fn main() {
    let store = Store::open(data_dir(), Box::new(SystemEnvironment)).expect("data folder opens");
    if std::env::args().any(|argument| argument == "--check-roundtrip") {
        std::process::exit(roundtrip::report(&store));
    }
    gpui_kit::application()
        .with_assets(assets::AppAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            markdown_editor::init(cx);
            insert::bind_keys(cx);
            theme::init(cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::centered(None, size(px(1180.), px(760.)), cx)),
                app_id: Some("memo-desktop".into()),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, move |window, cx| {
                cx.new(|cx| app::MemoApp::new(store, window, cx))
            })
            .detach_and_log_err(cx);
        });
}
