use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::geometry::{ThemePreference, Toolbar, UiScale};
use super::input::Bindings;
use super::locale::Language;

pub const CONFIG_FILE: &str = "config.json";
pub const LEGACY_CONFIG_FILE: &str = "cfg.json";
pub const CACHE_FILE: &str = "cache.json";
pub const PALETTE_FILE: &str = "palette.json";

#[derive(Debug, Clone)]
pub struct Paths {
    pub config_dir: PathBuf,
}

impl Paths {
    pub fn discover() -> Self {
        let config_dir = directories::ProjectDirs::from("", "", "reveal")
            .map(|dirs| dirs.config_dir().to_path_buf())
            .unwrap_or_else(|| std::env::temp_dir().join("reveal"));
        Self { config_dir }
    }

    pub fn config_file(&self) -> PathBuf {
        self.config_dir.join(CONFIG_FILE)
    }

    pub fn legacy_config_file(&self) -> PathBuf {
        self.config_dir.join(LEGACY_CONFIG_FILE)
    }

    pub fn cache_file(&self) -> PathBuf {
        self.config_dir.join(CACHE_FILE)
    }

    pub fn palette_file(&self) -> PathBuf {
        self.config_dir.join(PALETTE_FILE)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Updates {
    pub check: bool,
    pub auto_install: bool,
}

impl Default for Updates {
    fn default() -> Self {
        Self { check: true, auto_install: false }
    }
}

impl Updates {
    pub fn should_check(&self) -> bool {
        self.check
    }

    pub fn should_auto_install(&self) -> bool {
        self.check && self.auto_install
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MenuComponent {
    OpenImage,
    OpenFolder,
    QuickSelect,
    NextImage,
    PreviousImage,
    Fit,
    FitBest,
    OriginalSize,
    ZoomIn,
    ZoomOut,
    Magnifier,
    ColorPicker,
    CopyColor,
    PlayAnimation,
    CompareTiles,
    CompareSlider,
    CompareFlip,
    CompareAlign,
    CompareAlignPixels,
    CopyImage,
    PasteImage,
    RevealInFolder,
    Fullscreen,
    Theme,
    Settings,
    Delete,
    #[serde(other)]
    Obsolete,
}

impl MenuComponent {
    pub const ALL: &[Self] = &[
        Self::OpenImage,
        Self::OpenFolder,
        Self::QuickSelect,
        Self::NextImage,
        Self::PreviousImage,
        Self::Fit,
        Self::FitBest,
        Self::OriginalSize,
        Self::ZoomIn,
        Self::ZoomOut,
        Self::Magnifier,
        Self::ColorPicker,
        Self::CopyColor,
        Self::PlayAnimation,
        Self::CompareTiles,
        Self::CompareSlider,
        Self::CompareFlip,
        Self::CompareAlign,
        Self::CompareAlignPixels,
        Self::CopyImage,
        Self::PasteImage,
        Self::RevealInFolder,
        Self::Fullscreen,
        Self::Theme,
        Self::Settings,
        Self::Delete,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MenuEntry {
    pub component: MenuComponent,
    pub enabled: bool,
}

pub fn default_menu() -> Vec<MenuEntry> {
    MenuComponent::ALL.iter().copied().map(|component| MenuEntry { component, enabled: true }).collect()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Configuration {
    pub language: Language,
    pub theme: ThemePreference,
    pub smooth_scaling: bool,
    pub start_fullscreen: bool,
    pub ui_scale: UiScale,
    pub toolbar: Toolbar,
    pub updates: Updates,
    pub bindings: Option<BTreeMap<String, Vec<String>>>,
    #[serde(default = "default_menu")]
    pub menu: Vec<MenuEntry>,
}

impl Default for Configuration {
    fn default() -> Self {
        Self {
            language: Language::System,
            theme: ThemePreference::System,
            smooth_scaling: false,
            start_fullscreen: false,
            ui_scale: UiScale::Normal,
            toolbar: Toolbar::Auto,
            updates: Updates::default(),
            bindings: None,
            menu: default_menu(),
        }
    }
}

impl Configuration {
    pub fn bindings(&self) -> Bindings {
        let mut bindings = Bindings::default();
        if let Some(overrides) = self.bindings.as_ref() {
            bindings.apply_overrides(overrides);
        }
        bindings
    }

    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        save_json(path, self)
    }

    pub fn save(&self, paths: &Paths) -> std::io::Result<()> {
        self.save_to(&paths.config_file())
    }

    pub fn load_from(path: &Path) -> Option<Self> {
        let mut config: Self = load_json(path)?;
        config.sanitize();
        Some(config)
    }

    fn sanitize(&mut self) {
        let mut seen = Vec::with_capacity(self.menu.len());
        self.menu.retain(|entry| {
            if entry.component == MenuComponent::Obsolete || seen.contains(&entry.component) {
                return false;
            }
            seen.push(entry.component);
            true
        });
    }

    pub fn load_or_migrate(paths: &Paths) -> Self {
        let current = paths.config_file();
        if current.exists() {
            return Self::load_from(&current).unwrap_or_default();
        }
        if let Some(migrated) = super::migration_v0_6::migrate(paths) {
            if let Err(e) = migrated.save(paths) {
                log::warn!("failed to save migrated config: {e}");
            }
            return migrated;
        }
        Self::default()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CacheWindow {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub maximized: bool,
    pub fullscreen: bool,
}

impl Default for CacheWindow {
    fn default() -> Self {
        Self { x: 64, y: 64, w: 1280, h: 800, maximized: false, fullscreen: false }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cache {
    pub window: CacheWindow,
    pub last_update_check: Option<u64>,
    pub update_skipped_version: Option<String>,
    pub update_pending_version: Option<String>,
    pub last_launched_version: Option<String>,
}

impl Cache {
    pub fn load_from(path: &Path) -> Self {
        load_json(path).unwrap_or_default()
    }

    pub fn load(paths: &Paths) -> Self {
        Self::load_from(&paths.cache_file())
    }

    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        save_json(path, self)
    }

    pub fn save(&self, paths: &Paths) -> std::io::Result<()> {
        self.save_to(&paths.cache_file())
    }
}

fn load_json<T: Default + for<'de> Deserialize<'de>>(path: &Path) -> Option<T> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(e) => {
            log::warn!("{}: {e}; using defaults", path.display());
            return None;
        }
    };
    match serde_json::from_str(&text) {
        Ok(value) => Some(value),
        Err(e) => {
            log::warn!("{}: {e}; using defaults", path.display());
            None
        }
    }
}

fn save_json<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut text = serde_json::to_string_pretty(value).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    text.push('\n');
    std::fs::write(path, text)
}

pub fn is_tiling_desktop(desktop: &str) -> bool {
    const TILING: &[&str] = &[
        "niri",
        "sway",
        "hyprland",
        "i3",
        "river",
        "mango",
        "dwl",
        "scroll",
        "bspwm",
        "qtile",
        "awesome",
        "dwm",
        "xmonad",
        "herbstluftwm",
        "leftwm",
        "wayfire",
        "labwc",
    ];
    desktop.split(':').any(|name| TILING.contains(&name.trim().to_ascii_lowercase().as_str()))
}

pub fn tiling_session() -> bool {
    if cfg!(any(target_os = "windows", target_os = "macos")) {
        return false;
    }
    let sockets = ["NIRI_SOCKET", "SWAYSOCK", "HYPRLAND_INSTANCE_SIGNATURE", "I3SOCK"];
    if sockets.iter().any(|var| std::env::var_os(var).is_some()) {
        return true;
    }
    is_tiling_desktop(&std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default())
}
