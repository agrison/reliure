//! Colour themes (`themes/reliure.json`, gpui-component theme format). A theme lists only the
//! colours it changes; the others come from gpui-component's default theme of the same mode.
//! The palette comes from `frontend/public/style.css` (see docs/port/01-bootstrap.md).

use std::rc::Rc;

use gpui_kit::App;
use gpui_kit::component::{Theme, ThemeConfig, ThemeMode, ThemeRegistry, ThemeSet};

const THEMES_JSON: &str = include_str!("../themes/reliure.json");

pub const LIGHT: &str = "Reliure Light";
pub const DARK: &str = "Reliure Dark";

/// The user's choice, as stored in the settings (`theme`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemePreference {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemePreference {
    pub fn from_code(code: &str) -> ThemePreference {
        match code {
            "light" => ThemePreference::Light,
            "dark" => ThemePreference::Dark,
            _ => ThemePreference::System,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            ThemePreference::System => "system",
            ThemePreference::Light => "light",
            ThemePreference::Dark => "dark",
        }
    }
}

fn all_configs() -> Vec<ThemeConfig> {
    // The file is embedded and checked by a test: failing here is a programming error.
    let set: ThemeSet = serde_json::from_str(THEMES_JSON).expect("themes/reliure.json is valid");
    set.themes
}

/// `ours` over `base`: the colours `ours` lists replace those of `base`, the others stay.
fn merged(ours: &ThemeConfig, base: &ThemeConfig) -> ThemeConfig {
    let mut base = serde_json::to_value(base).expect("a theme serializes");
    let ours = serde_json::to_value(ours).expect("a theme serializes");
    if let (Some(base_colors), Some(our_colors)) =
        (base["colors"].as_object_mut(), ours["colors"].as_object())
    {
        for (key, value) in our_colors {
            if !value.is_null() {
                base_colors.insert(key.clone(), value.clone());
            }
        }
    }
    base["name"] = ours["name"].clone();
    serde_json::from_value(base).expect("a merged theme deserializes")
}

fn config(name: &str, cx: &App) -> Rc<ThemeConfig> {
    let ours = all_configs()
        .into_iter()
        .find(|theme| theme.name == name)
        .unwrap_or_else(|| panic!("theme {name} missing from themes/reliure.json"));
    let registry = ThemeRegistry::global(cx);
    let base = if ours.mode.is_dark() {
        registry.default_dark_theme()
    } else {
        registry.default_light_theme()
    };
    Rc::new(merged(&ours, base))
}

/// Applies a theme preference and repaints every window. `System` copies the current OS
/// appearance; the shell keeps following it while that preference is active.
pub fn apply(preference: ThemePreference, cx: &mut App) {
    if !cx.has_global::<Theme>() {
        Theme::change(ThemeMode::Light, None, cx);
    }
    let (light, dark) = (config(LIGHT, cx), config(DARK, cx));
    {
        let theme = Theme::global_mut(cx);
        theme.light_theme = light;
        theme.dark_theme = dark;
    }
    match preference {
        ThemePreference::Light => Theme::change(ThemeMode::Light, None, cx),
        ThemePreference::Dark => Theme::change(ThemeMode::Dark, None, cx),
        ThemePreference::System => Theme::sync_system_appearance(None, cx),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_themes_load() {
        let names: Vec<String> = all_configs().iter().map(|t| t.name.to_string()).collect();
        assert_eq!(names, [LIGHT, DARK]);
        for theme in all_configs() {
            assert_eq!(merged(&theme, &theme).name, theme.name);
        }
    }
}
