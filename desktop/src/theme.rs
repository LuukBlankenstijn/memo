use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::{Theme, ThemeConfig, ThemeRegistry};
use gpui_kit::*;

const THEMES: &str = include_str!("../themes/tokyonight.json");
const FALLBACK: &str = "Tokyo Night";
const ROLE_THEME: &str = "memo";
const WATCH: Duration = Duration::from_secs(1);
const FC_MATCH: &str = match option_env!("MEMO_FC_MATCH") {
    Some(path) => path,
    None => "fc-match",
};
const BAD_MONO_METRICS: &[&str] = &["DejaVu Sans Mono"];
const MONO_FONTS: &[&str] = &[
    "JetBrainsMono Nerd Font Mono",
    "JetBrains Mono",
    "Fira Code",
    "Source Code Pro",
];

struct SystemFonts {
    ui: Option<SharedString>,
    mono: Option<SharedString>,
}

impl Global for SystemFonts {}

fn fontconfig_family(pattern: &str) -> Option<String> {
    let output = std::process::Command::new(FC_MATCH)
        .args(["-f", "%{family[0]}", pattern])
        .output()
        .ok()?;
    let family = String::from_utf8(output.stdout).ok()?.trim().to_string();
    (output.status.success() && !family.is_empty()).then_some(family)
}

fn system_fonts(cx: &App) -> SystemFonts {
    let installed = cx.text_system().all_font_names();
    let usable = |family: &String| installed.iter().any(|name| name == family);
    let ui = fontconfig_family("sans-serif").filter(usable);
    let mono = fontconfig_family("monospace")
        .filter(|family| usable(family) && !BAD_MONO_METRICS.contains(&family.as_str()))
        .or_else(|| {
            MONO_FONTS
                .iter()
                .map(|family| family.to_string())
                .find(usable)
        });
    SystemFonts {
        ui: ui.map(Into::into),
        mono: mono.map(Into::into),
    }
}

const ROLES: &[(&str, &str, &str)] = &[
    ("background", "background", ""),
    ("foreground", "on_surface", ""),
    ("border", "outline_variant", ""),
    ("window_border", "outline_variant", ""),
    ("ring", "primary", ""),
    ("caret", "primary", ""),
    ("selection.background", "primary", "40"),
    ("accent.background", "surface_container_high", ""),
    ("accent.foreground", "on_surface", ""),
    ("link.foreground", "primary", ""),
    ("link.hover.foreground", "primary", ""),
    ("link.active.foreground", "primary", ""),
    ("list.background", "background", ""),
    ("list.active.background", "primary", "22"),
    ("list.active.border", "primary", ""),
    ("list.even.background", "surface_container_low", ""),
    ("list.hover.background", "surface_container_high", ""),
    ("list.head.background", "surface_container", ""),
    ("muted.background", "surface_container", ""),
    ("muted.foreground", "on_surface_variant", ""),
    ("panel.background", "surface_container", ""),
    ("popover.background", "surface_container", ""),
    ("popover.foreground", "on_surface", ""),
    ("primary.background", "primary", ""),
    ("primary.foreground", "on_primary", ""),
    ("secondary.background", "surface_container_high", ""),
    (
        "secondary.hover.background",
        "surface_container_highest",
        "",
    ),
    (
        "secondary.active.background",
        "surface_container_highest",
        "",
    ),
    ("secondary.foreground", "on_surface", ""),
    ("input.border", "outline_variant", ""),
    ("title_bar.background", "surface_container_low", ""),
    ("title_bar.border", "outline_variant", ""),
    ("scrollbar.thumb.background", "outline_variant", ""),
    ("sidebar.background", "surface_container_low", ""),
    ("sidebar.foreground", "on_surface", ""),
    ("sidebar.border", "outline_variant", ""),
    ("sidebar.accent.background", "surface_container_high", ""),
    ("sidebar.accent.foreground", "on_surface", ""),
    ("sidebar.primary.background", "primary", ""),
    ("sidebar.primary.foreground", "on_primary", ""),
    ("tab_bar.background", "surface_container_low", ""),
    ("tab_bar.segmented.background", "surface_container", ""),
    ("tab.background", "surface_container_low", ""),
    ("tab.foreground", "on_surface_variant", ""),
    ("tab.active.background", "background", ""),
    ("tab.active.foreground", "on_surface", ""),
    ("table.background", "background", ""),
    ("table.head.background", "surface_container", ""),
    ("table.head.foreground", "on_surface", ""),
    ("table.even.background", "surface_container_low", ""),
    ("table.hover.background", "surface_container_high", ""),
    ("table.active.background", "primary", "22"),
    ("table.active.border", "primary", ""),
    ("table.row.border", "outline_variant", ""),
    ("danger.background", "error", ""),
    ("danger.foreground", "on_error", ""),
    ("danger.hover.background", "error", "e6"),
    ("danger.active.background", "error", "cc"),
    ("drop_target.background", "primary", "33"),
    ("base.red", "error", ""),
    ("base.blue", "primary", ""),
    ("base.magenta", "tertiary", ""),
    ("base.cyan", "secondary", ""),
];

#[derive(Default)]
pub struct Palette(HashMap<String, String>);

impl Global for Palette {}

impl Palette {
    pub fn color(&self, role: &str) -> Option<Hsla> {
        parse_hex(self.0.get(role)?)
    }
}

fn colors_file() -> Option<std::path::PathBuf> {
    crate::app::config_file("colors.toml")
}

fn read_colors() -> Option<String> {
    std::fs::read_to_string(colors_file()?).ok()
}

fn parse_palette(source: Option<&str>) -> Palette {
    let table: toml::Table = source
        .and_then(|source| source.parse().ok())
        .unwrap_or_default();
    Palette(
        table
            .into_iter()
            .filter_map(|(role, value)| {
                let hex = value.as_str()?.to_string();
                parse_hex(&hex)?;
                Some((role, hex))
            })
            .collect(),
    )
}

fn parse_hex(hex: &str) -> Option<Hsla> {
    let digits = hex.strip_prefix('#')?;
    let value = u32::from_str_radix(digits, 16).ok()?;
    match digits.len() {
        6 => Some(rgb(value).into()),
        8 => Some(rgba(value).into()),
        _ => None,
    }
}

fn role_theme(palette: &Palette) -> Option<ThemeConfig> {
    if palette.0.is_empty() {
        return None;
    }
    let themes: serde_json::Value = serde_json::from_str(THEMES).ok()?;
    let mut theme = themes["themes"]
        .as_array()?
        .iter()
        .find(|theme| theme["name"] == FALLBACK)?
        .clone();
    theme["name"] = ROLE_THEME.into();
    if let Some(background) = palette.color("background") {
        theme["mode"] = if background.l > 0.5 { "light" } else { "dark" }.into();
    }
    let colors = theme["colors"].as_object_mut()?;
    for (key, role, alpha) in ROLES {
        if let Some(hex) = palette.0.get(*role) {
            colors.insert((*key).to_string(), format!("{}{alpha}", &hex[..7]).into());
        }
    }
    serde_json::from_value(theme).ok()
}

fn apply(source: Option<&str>, cx: &mut App) {
    let palette = parse_palette(source);
    let config = role_theme(&palette)
        .map(Rc::new)
        .or_else(|| ThemeRegistry::global(cx).themes().get(FALLBACK).cloned());
    if let Some(config) = config {
        Theme::update(cx, |theme| {
            theme.mode = config.mode;
            theme.apply_config(&config);
        });
    }
    cx.set_global(palette);
    let fonts = cx.global::<SystemFonts>();
    let (ui, mono) = (fonts.ui.clone(), fonts.mono.clone());
    Theme::update(cx, |theme| {
        if let Some(ui) = ui {
            theme.font_family = ui;
        }
        if let Some(mono) = mono {
            theme.mono_font_family = mono;
        }
    });
}

pub fn init(cx: &mut App) {
    ThemeRegistry::global_mut(cx)
        .load_themes_from_str(THEMES)
        .expect("bundled theme parses");
    let fonts = system_fonts(cx);
    cx.set_global(fonts);
    let colors = read_colors();
    apply(colors.as_deref(), cx);
    cx.spawn(async move |cx| {
        let mut last = colors;
        loop {
            cx.background_executor().timer(WATCH).await;
            let current = read_colors();
            if current == last {
                continue;
            }
            last = current.clone();
            cx.update(|cx| {
                apply(current.as_deref(), cx);
                cx.refresh_windows();
            });
        }
    })
    .detach();
}
