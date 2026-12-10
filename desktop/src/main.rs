mod app;
mod assets;
mod insert;
mod math;
mod math_dialog;
mod roundtrip;
mod todos;
mod view;

use std::path::PathBuf;

use gpui_kit::component::{Theme, ThemeRegistry};
use gpui_kit::*;
use memo_core::{Store, SystemEnvironment};

const THEMES: &str = include_str!("../themes/tokyonight.json");
const THEME: &str = "Tokyo Night";
const MONO_FONTS: &[&str] = &[
    "JetBrainsMono Nerd Font Mono",
    "JetBrains Mono",
    "Fira Code",
    "Source Code Pro",
];

fn data_dir() -> PathBuf {
    std::env::var_os("MEMO_DATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("XDG_DATA_HOME").map(|home| PathBuf::from(home).join("memo")))
        .or_else(|| {
            std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share/memo"))
        })
        .expect("HOME is set")
}

fn apply_theme(cx: &mut App) {
    let registry = ThemeRegistry::global_mut(cx);
    registry
        .load_themes_from_str(THEMES)
        .expect("bundled theme parses");
    let config = ThemeRegistry::global(cx)
        .themes()
        .get(THEME)
        .cloned()
        .expect("bundled theme exists");
    Theme::update(cx, |theme| theme.apply_config(&config));
    let installed = cx.text_system().all_font_names();
    if let Some(family) = MONO_FONTS
        .iter()
        .find(|family| installed.iter().any(|name| name == *family))
    {
        Theme::update(cx, |theme| theme.mono_font_family = (*family).into());
    }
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
            apply_theme(cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::centered(None, size(px(1180.), px(760.)), cx)),
                app_id: Some("memo".into()),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, move |window, cx| {
                cx.new(|cx| app::MemoApp::new(store, window, cx))
            })
            .detach_and_log_err(cx);
        });
}
