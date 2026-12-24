use std::collections::BTreeMap;

use serde::Deserialize;

use super::config::{Configuration, Paths, Updates, default_menu};
use super::geometry::{ThemePreference, Toolbar, UiScale};
use super::input::Bindings;
use super::locale::Language;

#[derive(Debug, Deserialize)]
#[serde(default)]
struct LegacyWindow {
    dark: bool,
    antialias: bool,
    start_fullscreen: bool,
    ui_scale: UiScale,
    toolbar: Toolbar,
}

impl Default for LegacyWindow {
    fn default() -> Self {
        Self { dark: true, antialias: false, start_fullscreen: false, ui_scale: UiScale::Normal, toolbar: Toolbar::Auto }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct LegacyConfiguration {
    window: LegacyWindow,
    bindings: Option<BTreeMap<String, Vec<String>>>,
    updates: Updates,
}

pub fn migrate(paths: &Paths) -> Option<Configuration> {
    let legacy_path = paths.legacy_config_file();
    let text = std::fs::read_to_string(&legacy_path).ok()?;
    let legacy: LegacyConfiguration = match serde_json::from_str(&text) {
        Ok(value) => value,
        Err(e) => {
            log::warn!("{}: {e}; skipping v0.6 migration", legacy_path.display());
            return None;
        }
    };
    let mut bindings = Bindings::default();
    if let Some(overrides) = legacy.bindings.as_ref() {
        bindings.apply_overrides(overrides);
    }
    let bindings = bindings.differs_from_defaults().then(|| bindings.to_overrides());
    Some(Configuration {
        language: Language::System,
        theme: if legacy.window.dark { ThemePreference::Dark } else { ThemePreference::Light },
        smooth_scaling: legacy.window.antialias,
        start_fullscreen: legacy.window.start_fullscreen,
        ui_scale: legacy.window.ui_scale,
        toolbar: legacy.window.toolbar,
        updates: legacy.updates,
        bindings,
        menu: default_menu(),
    })
}
