//! Colour themes (`themes/reliure.json`, gpui-component theme format). A theme lists only the
//! colours it changes; the others come from gpui-component's default theme of the same mode.
//! The palette comes from `frontend/public/style.css` (see docs/port/01-bootstrap.md).
//!
//! "Premium" (dark: gold and silver), "Océan" (dark blue) and "Sable" (warm light) come from
//! Paraige. A colour theme is light or dark only: it replaces that side of the pair.

use std::rc::Rc;

use gpui_kit::component::{Theme, ThemeConfig, ThemeMode, ThemeRegistry, ThemeSet};
use gpui_kit::{App, Hsla};

const THEMES_JSON: &str = include_str!("../themes/reliure.json");

pub const LIGHT: &str = "Reliure Light";
pub const DARK: &str = "Reliure Dark";
pub const PREMIUM: &str = "Premium";
pub const OCEAN: &str = "Océan";
pub const SAND: &str = "Sable";

/// The user's choice, as stored in the settings (`theme`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemePreference {
    #[default]
    System,
    Light,
    Dark,
    Premium,
    Ocean,
    Sand,
}

impl ThemePreference {
    pub const ALL: [ThemePreference; 6] = [
        ThemePreference::System,
        ThemePreference::Light,
        ThemePreference::Dark,
        ThemePreference::Premium,
        ThemePreference::Ocean,
        ThemePreference::Sand,
    ];

    /// An unknown code is `System`.
    pub fn from_code(code: &str) -> ThemePreference {
        Self::ALL
            .into_iter()
            .find(|preference| preference.code() == code)
            .unwrap_or_default()
    }

    pub fn code(self) -> &'static str {
        match self {
            ThemePreference::System => "system",
            ThemePreference::Light => "light",
            ThemePreference::Dark => "dark",
            ThemePreference::Premium => "premium",
            ThemePreference::Ocean => "ocean",
            ThemePreference::Sand => "sand",
        }
    }

    pub fn i18n_key(self) -> &'static str {
        match self {
            ThemePreference::System => "settings.theme.system",
            ThemePreference::Light => "settings.theme.light",
            ThemePreference::Dark => "settings.theme.dark",
            ThemePreference::Premium => "settings.theme.premium",
            ThemePreference::Ocean => "settings.theme.ocean",
            ThemePreference::Sand => "settings.theme.sand",
        }
    }

    /// The (light, dark) themes this preference uses.
    fn names(self) -> (&'static str, &'static str) {
        match self {
            ThemePreference::System | ThemePreference::Light | ThemePreference::Dark => {
                (LIGHT, DARK)
            }
            ThemePreference::Premium => (LIGHT, PREMIUM),
            ThemePreference::Ocean => (LIGHT, OCEAN),
            ThemePreference::Sand => (SAND, DARK),
        }
    }

    /// Light or dark when the preference fixes it; `None` follows the system.
    fn mode(self) -> Option<ThemeMode> {
        match self {
            ThemePreference::Light | ThemePreference::Sand => Some(ThemeMode::Light),
            ThemePreference::Dark | ThemePreference::Premium | ThemePreference::Ocean => {
                Some(ThemeMode::Dark)
            }
            ThemePreference::System => None,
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
    let (light, dark) = preference.names();
    let (light, dark) = (config(light, cx), config(dark, cx));
    {
        let theme = Theme::global_mut(cx);
        theme.light_theme = light;
        theme.dark_theme = dark;
    }
    match preference.mode() {
        Some(mode) => Theme::change(mode, None, cx),
        None => Theme::sync_system_appearance(None, cx),
    }
}

/// Colours drawn on a theme's tile in the Settings.
#[derive(Debug, Clone, Copy)]
pub struct Preview {
    pub background: Hsla,
    pub sidebar: Hsla,
    pub foreground: Hsla,
    pub muted: Hsla,
    pub primary: Hsla,
    pub secondary: Hsla,
    pub success: Hsla,
    pub warning: Hsla,
}

/// The colours of `preference`; `dark` chooses the side shown for `System`.
pub fn preview(preference: ThemePreference, dark: bool, cx: &App) -> Preview {
    let (light, darker) = preference.names();
    let name = match preference.mode() {
        Some(ThemeMode::Light) => light,
        Some(ThemeMode::Dark) => darker,
        None if dark => darker,
        None => light,
    };
    let mut theme = cx.global::<Theme>().clone();
    theme.apply_config(&config(name, cx));
    Preview {
        background: theme.background,
        sidebar: theme.sidebar,
        foreground: theme.foreground,
        muted: theme.muted_foreground,
        primary: theme.primary,
        secondary: theme.secondary_foreground,
        success: theme.success,
        warning: theme.warning,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_theme_loads() {
        let names: Vec<String> = all_configs().iter().map(|t| t.name.to_string()).collect();
        assert_eq!(names, [LIGHT, DARK, PREMIUM, OCEAN, SAND]);
        for theme in all_configs() {
            assert_eq!(merged(&theme, &theme).name, theme.name);
        }
    }

    #[test]
    fn codes_round_trip_and_unknown_is_system() {
        for preference in ThemePreference::ALL {
            assert_eq!(ThemePreference::from_code(preference.code()), preference);
        }
        assert_eq!(ThemePreference::from_code("neon"), ThemePreference::System);
        let codes: Vec<&str> = ThemePreference::ALL.iter().map(|p| p.code()).collect();
        assert_eq!(codes, reliure_core::settings::THEMES);
    }

    #[test]
    fn colour_themes_replace_one_side_and_fix_the_mode() {
        assert_eq!(ThemePreference::Premium.names(), (LIGHT, PREMIUM));
        assert_eq!(ThemePreference::Ocean.names(), (LIGHT, OCEAN));
        assert_eq!(ThemePreference::Sand.names(), (SAND, DARK));
        assert!(matches!(
            ThemePreference::Sand.mode(),
            Some(ThemeMode::Light)
        ));
        assert!(matches!(
            ThemePreference::Ocean.mode(),
            Some(ThemeMode::Dark)
        ));
        assert!(ThemePreference::System.mode().is_none());
        let modes_match_files = all_configs().iter().all(|t| match t.name.as_ref() {
            PREMIUM | OCEAN | DARK => t.mode.is_dark(),
            _ => !t.mode.is_dark(),
        });
        assert!(modes_match_files);
    }
}
