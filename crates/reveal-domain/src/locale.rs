use std::rc::Rc;

use fluent_bundle::{FluentArgs, FluentBundle, FluentResource};
use serde::{Deserialize, Serialize};
use unic_langid::LanguageIdentifier;

use crate::associations::{ActionNeeded, Error, Outcome};
use crate::geometry::{ThemePreference, Toolbar};
use crate::input::Action;
use crate::update::Install;
use crate::viewer::ViewerStatus;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    System,
    English,
    German,
    Spanish,
    French,
    Russian,
}

pub const LANGUAGES: &[Language] =
    &[Language::System, Language::English, Language::German, Language::Spanish, Language::French, Language::Russian];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Locale {
    English,
    German,
    Spanish,
    French,
    Russian,
}

impl Locale {
    fn from_tag(tag: Option<&str>) -> Self {
        let tag = tag.unwrap_or_default();
        let primary = tag.split(['-', '_']).next().unwrap_or_default().to_ascii_lowercase();
        match primary.as_str() {
            "de" => Self::German,
            "es" => Self::Spanish,
            "fr" => Self::French,
            "ru" => Self::Russian,
            _ => Self::English,
        }
    }

    fn langid(self) -> LanguageIdentifier {
        let tag = match self {
            Self::English => "en-US",
            Self::German => "de",
            Self::Spanish => "es",
            Self::French => "fr",
            Self::Russian => "ru",
        };
        tag.parse().unwrap_or_default()
    }
}

impl Language {
    fn resolve(self, system: Locale) -> Locale {
        match self {
            Self::System => system,
            Self::English => Locale::English,
            Self::German => Locale::German,
            Self::Spanish => Locale::Spanish,
            Self::French => Locale::French,
            Self::Russian => Locale::Russian,
        }
    }
}

struct CatalogInner {
    system: Locale,
    english: FluentBundle<FluentResource>,
    german: FluentBundle<FluentResource>,
    spanish: FluentBundle<FluentResource>,
    french: FluentBundle<FluentResource>,
    russian: FluentBundle<FluentResource>,
}

#[derive(Clone)]
pub struct Catalog {
    inner: Rc<CatalogInner>,
}

impl Catalog {
    pub fn load(system_locale: Option<&str>) -> Self {
        Self {
            inner: Rc::new(CatalogInner {
                system: Locale::from_tag(system_locale),
                english: load_bundle(Locale::English, include_str!("../../../assets/locales/en.ftl")),
                german: load_bundle(Locale::German, include_str!("../../../assets/locales/de.ftl")),
                spanish: load_bundle(Locale::Spanish, include_str!("../../../assets/locales/es.ftl")),
                french: load_bundle(Locale::French, include_str!("../../../assets/locales/fr.ftl")),
                russian: load_bundle(Locale::Russian, include_str!("../../../assets/locales/ru.ftl")),
            }),
        }
    }

    pub fn localizer(&self, language: Language) -> Localizer {
        Localizer { catalog: self.clone(), locale: language.resolve(self.inner.system) }
    }

    fn bundle(&self, locale: Locale) -> &FluentBundle<FluentResource> {
        match locale {
            Locale::English => &self.inner.english,
            Locale::German => &self.inner.german,
            Locale::Spanish => &self.inner.spanish,
            Locale::French => &self.inner.french,
            Locale::Russian => &self.inner.russian,
        }
    }
}

fn load_bundle(locale: Locale, source: &str) -> FluentBundle<FluentResource> {
    let mut bundle = FluentBundle::new(vec![locale.langid()]);
    bundle.set_use_isolating(false);
    let resource = match FluentResource::try_new(source.to_owned()) {
        Ok(resource) => resource,
        Err((resource, errors)) => {
            log::warn!("failed to parse {locale:?} localization: {errors:?}");
            resource
        }
    };
    if let Err(errors) = bundle.add_resource(resource) {
        log::warn!("failed to load {locale:?} localization: {errors:?}");
    }
    bundle
}

#[derive(Clone)]
pub struct Localizer {
    catalog: Catalog,
    locale: Locale,
}

fn format_in(bundle: &FluentBundle<FluentResource>, id: &str, args: Option<&FluentArgs>) -> Option<String> {
    let message = bundle.get_message(id)?;
    let pattern = message.value()?;
    let mut errors = Vec::new();
    let text = bundle.format_pattern(pattern, args, &mut errors);
    if !errors.is_empty() {
        log::warn!("localization error in {id}: {errors:?}");
    }
    Some(text.into_owned())
}

impl Localizer {
    fn format(&self, id: &'static str, args: Option<&FluentArgs>) -> String {
        if let Some(text) = format_in(self.catalog.bundle(self.locale), id, args) {
            return text;
        }
        if self.locale != Locale::English
            && let Some(text) = format_in(self.catalog.bundle(Locale::English), id, args)
        {
            return text;
        }
        id.to_owned()
    }

    fn text(&self, id: &'static str) -> String {
        self.format(id, None)
    }

    fn arg_text(&self, id: &'static str, key: &'static str, value: &str) -> String {
        let mut args = FluentArgs::new();
        args.set(key, value);
        self.format(id, Some(&args))
    }
}

macro_rules! localized {
    ($($method:ident => $id:literal),* $(,)?) => {
        impl Localizer {
            $(
                pub fn $method(&self) -> String {
                    self.text($id)
                }
            )*
        }
    };
}

localized! {
    action_open_image => "action-open-image",
    action_open_folder => "action-open-folder",
    action_next_image => "action-next-image",
    action_previous_image => "action-previous-image",
    action_original_size => "action-original-size",
    action_fit_window => "action-fit-window",
    action_fit_best => "action-fit-best",
    action_move_trash => "action-move-trash",
    action_copy_image => "action-copy-image",
    action_paste_image => "action-paste-image",
    action_pan_up => "action-pan-up",
    action_pan_down => "action-pan-down",
    action_pan_left => "action-pan-left",
    action_pan_right => "action-pan-right",
    action_zoom_in => "action-zoom-in",
    action_zoom_out => "action-zoom-out",
    action_play_pause => "action-play-pause",
    action_slideshow => "action-slideshow",
    action_slideshow_random => "action-slideshow-random",
    action_fullscreen => "action-fullscreen",
    action_smoothing => "action-smoothing",
    action_theme => "action-theme",
    action_magnifier => "action-magnifier",
    action_color_picker => "action-color-picker",
    action_copy_color => "action-copy-color",
    action_all_images => "action-all-images",
    action_compare_tiles => "action-compare-tiles",
    action_compare_slider => "action-compare-slider",
    action_compare_flip => "action-compare-flip",
    action_compare_align => "action-compare-align",
    action_compare_align_pixels => "action-compare-align-pixels",
    action_settings => "action-settings",
    action_cancel => "action-cancel",
    action_quit => "action-quit",
    menu_open_hint => "menu-open-hint",
    menu_play_animation => "menu-play-animation",
    menu_pause_animation => "menu-pause-animation",
    menu_reveal_folder => "menu-reveal-folder",
    status_delete_confirm => "status-delete-confirm",
    drop_title => "drop-title",
    drop_subtitle => "drop-subtitle",
    update_available => "update-available",
    update_dont_show => "update-dont-show",
    common_close => "common-close",
    update_busy => "update-busy",
    update_button => "update-button",
    update_release_notes => "update-release-notes",
    update_installed => "update-installed",
    common_ok => "common-ok",
    update_whats_new => "update-whats-new",
    install_hint_macos => "install-hint-macos",
    install_hint_windows => "install-hint-windows",
    install_hint_flatpak => "install-hint-flatpak",
    viewer_drop_hint => "viewer-drop-hint",
    color_hint => "color-hint",
    color_copied => "color-copied",
    color_copy => "color-copy",
    color_empty => "color-empty",
    notice_no_image => "notice-no-image",
    notice_image_copied => "notice-image-copied",
    notice_pasted => "notice-pasted",
    notice_no_color => "notice-no-color",
    notice_quick_empty => "notice-quick-empty",
    quick_unreadable => "quick-unreadable",
    settings_title => "settings-title",
    tab_general => "tab-general",
    tab_menu => "tab-menu",
    tab_keys => "tab-keys",
    tab_changelog => "tab-changelog",
    tab_about => "tab-about",
    reset_general => "reset-general",
    reset_menu => "reset-menu",
    reset_keys => "reset-keys",
    settings_cancel => "settings-cancel",
    settings_save => "settings-save",
    settings_saved => "settings-saved",
    settings_general_reset => "settings-general-reset",
    settings_shortcuts_reset => "settings-shortcuts-reset",
    section_appearance => "section-appearance",
    setting_language => "setting-language",
    language_system => "language-system",
    setting_theme => "setting-theme",
    theme_system => "theme-system",
    theme_light => "theme-light",
    theme_dark => "theme-dark",
    setting_scale => "setting-scale",
    setting_top_bar => "setting-top-bar",
    setting_top_bar_hint => "setting-top-bar-hint",
    toolbar_auto => "toolbar-auto",
    toolbar_show => "toolbar-show",
    toolbar_hide => "toolbar-hide",
    section_updates => "section-updates",
    section_associations => "section-associations",
    setting_default_viewer => "setting-default-viewer",
    assoc_hint_windows => "assoc-hint-windows",
    assoc_hint_macos => "assoc-hint-macos",
    assoc_hint_linux => "assoc-hint-linux",
    assoc_set_defaults => "assoc-set-defaults",
    assoc_setting => "assoc-setting",
    toggle_smooth_scaling => "toggle-smooth-scaling",
    toggle_smooth_scaling_desc => "toggle-smooth-scaling-desc",
    toggle_start_fullscreen => "toggle-start-fullscreen",
    toggle_start_fullscreen_desc => "toggle-start-fullscreen-desc",
    toggle_update_check => "toggle-update-check",
    toggle_update_check_desc => "toggle-update-check-desc",
    toggle_update_auto => "toggle-update-auto",
    toggle_update_auto_desc => "toggle-update-auto-desc",
    common_on => "common-on",
    common_off => "common-off",
    keys_hint_click => "keys-hint-click",
    keys_press => "keys-press",
    keys_unassigned => "keys-unassigned",
    changelog_added => "changelog-added",
    changelog_changed => "changelog-changed",
    changelog_fixed => "changelog-fixed",
    about_tagline => "about-tagline",
    about_repository => "about-repository",
    about_report => "about-report",
    section_locations => "section-locations",
    about_configuration => "about-configuration",
    about_cache => "about-cache",
    section_credits => "section-credits",
    dialog_open_image => "dialog-open-image",
    dialog_open_folder => "dialog-open-folder",
    filter_images => "filter-images",
    filter_all_files => "filter-all-files",
    status_no_file_to_delete => "status-no-file-to-delete",
    assoc_unsupported => "assoc-unsupported",
    assoc_not_bundled => "assoc-not-bundled",
    assoc_no_applications_dir => "assoc-no-applications-dir",
    assoc_windows_opened => "assoc-windows-opened",
    assoc_windows_manual => "assoc-windows-manual",
    assoc_mac_bundle_opened => "assoc-mac-bundle-opened",
    assoc_mac_bundle_closed => "assoc-mac-bundle-closed",
    assoc_mac_defaults_opened => "assoc-mac-defaults-opened",
    assoc_mac_defaults_closed => "assoc-mac-defaults-closed",
}

impl Localizer {
    pub fn action_label(&self, action: Action) -> String {
        match action {
            Action::FileOpen => self.action_open_image(),
            Action::FolderOpen => self.action_open_folder(),
            Action::ImgNext => self.action_next_image(),
            Action::ImgPrev => self.action_previous_image(),
            Action::ImgOrig => self.action_original_size(),
            Action::ImgFit => self.action_fit_window(),
            Action::ImgFitBest => self.action_fit_best(),
            Action::ImgDel => self.action_move_trash(),
            Action::ImgCopy => self.action_copy_image(),
            Action::ImgPaste => self.action_paste_image(),
            Action::PanUp => self.action_pan_up(),
            Action::PanDown => self.action_pan_down(),
            Action::PanLeft => self.action_pan_left(),
            Action::PanRight => self.action_pan_right(),
            Action::ZoomIn => self.action_zoom_in(),
            Action::ZoomOut => self.action_zoom_out(),
            Action::PlayAnim => self.action_play_pause(),
            Action::PlayPresent => self.action_slideshow(),
            Action::PlayPresentRandom => self.action_slideshow_random(),
            Action::ToggleFullscreen => self.action_fullscreen(),
            Action::ToggleAntialias => self.action_smoothing(),
            Action::ToggleTheme => self.action_theme(),
            Action::ToggleMagnifier => self.action_magnifier(),
            Action::ToggleColorPicker => self.action_color_picker(),
            Action::CopyColor => self.action_copy_color(),
            Action::QuickSelect => self.action_all_images(),
            Action::CompareTiles => self.action_compare_tiles(),
            Action::CompareSlider => self.action_compare_slider(),
            Action::CompareFlip => self.action_compare_flip(),
            Action::CompareAlign => self.action_compare_align(),
            Action::CompareAlignPixels => self.action_compare_align_pixels(),
            Action::Settings => self.action_settings(),
            Action::Escape => self.action_cancel(),
            Action::Quit => self.action_quit(),
        }
    }

    pub fn status_position(&self, index: usize, total: usize) -> String {
        let mut args = FluentArgs::new();
        args.set("index", index);
        args.set("total", total);
        self.format("status-position", Some(&args))
    }

    pub fn pane_title(&self, name: &str, index: usize, total: usize) -> String {
        let mut args = FluentArgs::new();
        args.set("name", name);
        args.set("index", index);
        args.set("total", total);
        self.format("pane-title", Some(&args))
    }

    pub fn color_pixel(&self, x: u32, y: u32) -> String {
        let mut args = FluentArgs::new();
        args.set("x", x);
        args.set("y", y);
        self.format("color-pixel", Some(&args))
    }

    pub fn notice_reveal_failed(&self, error: &str) -> String {
        self.arg_text("notice-reveal-failed", "error", error)
    }

    pub fn notice_copy_failed(&self, error: &str) -> String {
        self.arg_text("notice-copy-failed", "error", error)
    }

    pub fn notice_paste_failed(&self, error: &str) -> String {
        self.arg_text("notice-paste-failed", "error", error)
    }

    pub fn notice_copied_value(&self, value: &str) -> String {
        self.arg_text("notice-copied-value", "value", value)
    }

    pub fn update_ready(&self, version: &str) -> String {
        self.arg_text("update-ready", "version", version)
    }

    pub fn update_managed(&self, version: &str, hint: &str) -> String {
        let mut args = FluentArgs::new();
        args.set("version", version);
        args.set("hint", hint);
        self.format("update-managed", Some(&args))
    }

    pub fn update_installed_body(&self, version: &str) -> String {
        self.arg_text("update-installed-body", "version", version)
    }

    pub fn update_upgraded_from(&self, from: &str, to: &str) -> String {
        let mut args = FluentArgs::new();
        args.set("from", from);
        args.set("to", to);
        self.format("update-upgraded-from", Some(&args))
    }

    pub fn update_upgraded_to(&self, to: &str) -> String {
        self.arg_text("update-upgraded-to", "to", to)
    }

    pub fn update_welcome(&self, version: &str) -> String {
        self.arg_text("update-welcome", "version", version)
    }

    pub fn settings_save_failed(&self, error: &str) -> String {
        self.arg_text("settings-save-failed", "error", error)
    }

    pub fn keys_hint_capture(&self, action: &str) -> String {
        self.arg_text("keys-hint-capture", "action", action)
    }

    pub fn keys_hint_rebound(&self, action: &str) -> String {
        self.arg_text("keys-hint-rebound", "action", action)
    }

    pub fn changelog_version(&self, version: &str) -> String {
        self.arg_text("changelog-version", "version", version)
    }

    pub fn about_version(&self, version: &str) -> String {
        self.arg_text("about-version", "version", version)
    }

    pub fn about_version_commit(&self, version: &str, commit: &str) -> String {
        let mut args = FluentArgs::new();
        args.set("version", version);
        args.set("commit", commit);
        self.format("about-version-commit", Some(&args))
    }

    pub fn status_read_folder_failed(&self, error: &str) -> String {
        self.arg_text("status-read-folder-failed", "error", error)
    }

    pub fn status_no_supported_images(&self, path: &str) -> String {
        self.arg_text("status-no-supported-images", "path", path)
    }

    pub fn status_load_failed(&self, path: &str, error: &str) -> String {
        let mut args = FluentArgs::new();
        args.set("path", path);
        args.set("error", error);
        self.format("status-load-failed", Some(&args))
    }

    pub fn status_delete_failed(&self, error: &str) -> String {
        self.arg_text("status-delete-failed", "error", error)
    }

    pub fn viewer_status(&self, status: &ViewerStatus) -> String {
        match status {
            ViewerStatus::DirectoryReadFailed(error) => self.status_read_folder_failed(error),
            ViewerStatus::NoSupportedImages(path) => self.status_no_supported_images(&path.display().to_string()),
            ViewerStatus::LoadFailed { path, error } => self.status_load_failed(&path.display().to_string(), error),
            ViewerStatus::NoFileToDelete => self.status_no_file_to_delete(),
            ViewerStatus::DeleteFailed(error) => self.status_delete_failed(error),
        }
    }

    pub fn install_hint(&self, install: Install) -> String {
        match install {
            Install::Standalone => String::new(),
            Install::MacosBundle => self.install_hint_macos(),
            Install::WindowsInstaller => self.install_hint_windows(),
            Install::Flatpak => self.install_hint_flatpak(),
        }
    }

    pub fn theme_label(&self, theme: ThemePreference) -> String {
        match theme {
            ThemePreference::System => self.theme_system(),
            ThemePreference::Light => self.theme_light(),
            ThemePreference::Dark => self.theme_dark(),
        }
    }

    pub fn toolbar_label(&self, toolbar: Toolbar) -> String {
        match toolbar {
            Toolbar::Auto => self.toolbar_auto(),
            Toolbar::Show => self.toolbar_show(),
            Toolbar::Hide => self.toolbar_hide(),
        }
    }

    pub fn language_label(&self, language: Language) -> String {
        match language {
            Language::System => self.language_system(),
            Language::English => "English".to_owned(),
            Language::German => "Deutsch".to_owned(),
            Language::Spanish => "Español".to_owned(),
            Language::French => "Français".to_owned(),
            Language::Russian => "Русский".to_owned(),
        }
    }

    pub fn associations_notice(&self, result: &Result<Outcome, Error>) -> String {
        match result {
            Ok(outcome) => {
                let mut text = self.assoc_registered(outcome.registered);
                if let Some(action) = &outcome.action {
                    text.push(' ');
                    text.push_str(&self.association_action(action));
                }
                text
            }
            Err(error) => self.assoc_could_not_set(&self.associations_error(error)),
        }
    }

    fn associations_error(&self, error: &Error) -> String {
        match error {
            Error::Unsupported => self.assoc_unsupported(),
            Error::NotBundled => self.assoc_not_bundled(),
            Error::NoApplicationsDirectory => self.assoc_no_applications_dir(),
            Error::Io(error) => error.to_string(),
            Error::Failed(message) => message.clone(),
        }
    }

    fn association_action(&self, action: &ActionNeeded) -> String {
        match action {
            ActionNeeded::WindowsConfirm { opened } => {
                if *opened {
                    self.assoc_windows_opened()
                } else {
                    self.assoc_windows_manual()
                }
            }
            ActionNeeded::MacBundle { opened } => {
                if *opened {
                    self.assoc_mac_bundle_opened()
                } else {
                    self.assoc_mac_bundle_closed()
                }
            }
            ActionNeeded::MacLaunchServices { error, opened } => {
                if *opened {
                    self.assoc_mac_launch_opened(error)
                } else {
                    self.assoc_mac_launch_closed(error)
                }
            }
            ActionNeeded::MacDefaults { opened } => {
                if *opened {
                    self.assoc_mac_defaults_opened()
                } else {
                    self.assoc_mac_defaults_closed()
                }
            }
            ActionNeeded::LinuxClaimOpened { failed } => self.assoc_linux_claim_opened(*failed),
            ActionNeeded::LinuxClaimSet { failed } => self.assoc_linux_claim_set(*failed),
            ActionNeeded::LinuxClaimManual { failed } => self.assoc_linux_claim_manual(*failed),
        }
    }

    fn assoc_registered(&self, count: usize) -> String {
        let mut args = FluentArgs::new();
        args.set("count", count);
        self.format("assoc-registered", Some(&args))
    }

    fn assoc_could_not_set(&self, error: &str) -> String {
        self.arg_text("assoc-could-not-set", "error", error)
    }

    fn assoc_mac_launch_opened(&self, error: &str) -> String {
        self.arg_text("assoc-mac-launch-opened", "error", error)
    }

    fn assoc_mac_launch_closed(&self, error: &str) -> String {
        self.arg_text("assoc-mac-launch-closed", "error", error)
    }

    fn assoc_linux_claim_opened(&self, failed: usize) -> String {
        let mut args = FluentArgs::new();
        args.set("failed", failed);
        self.format("assoc-linux-claim-opened", Some(&args))
    }

    fn assoc_linux_claim_set(&self, failed: usize) -> String {
        let mut args = FluentArgs::new();
        args.set("failed", failed);
        self.format("assoc-linux-claim-set", Some(&args))
    }

    fn assoc_linux_claim_manual(&self, failed: usize) -> String {
        let mut args = FluentArgs::new();
        args.set("failed", failed);
        self.format("assoc-linux-claim-manual", Some(&args))
    }
}
