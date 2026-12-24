use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use reveal_domain::decode::{DecodedImage, DecoderSet};
use reveal_domain::input::{Action, Binding, Modifiers};
use reveal_domain::viewer::ViewerStatus;

pub fn modifiers_of(modifiers: &gpui::Modifiers) -> Modifiers {
    Modifiers { alt: modifiers.alt, cmd_ctrl: modifiers.control || modifiers.platform, shift: modifiers.shift }
}

pub fn held_ctrl(modifiers: &gpui::Modifiers) -> bool {
    modifiers.control || modifiers.platform
}

pub fn format_binding(binding: &Binding) -> String {
    let mut s = String::new();
    if binding.modifiers.cmd_ctrl {
        s.push_str("Ctrl+");
    }
    if binding.modifiers.alt {
        s.push_str("Alt+");
    }
    if binding.modifiers.shift {
        s.push_str("Shift+");
    }
    s.push_str(&pretty_key(&binding.key));
    s
}

pub fn pretty_key(key: &str) -> String {
    match key {
        "left" => "\u{2190}".to_owned(),
        "right" => "\u{2192}".to_owned(),
        "up" => "\u{2191}".to_owned(),
        "down" => "\u{2193}".to_owned(),
        "enter" | "return" => "Enter".to_owned(),
        "escape" => "Esc".to_owned(),
        "pagedown" => "PgDn".to_owned(),
        "pageup" => "PgUp".to_owned(),
        "delete" => "Del".to_owned(),
        "plus" => "+".to_owned(),
        "minus" => "-".to_owned(),
        "space" => "Space".to_owned(),
        "tab" => "Tab".to_owned(),
        other => {
            let mut chars = other.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        }
    }
}

pub fn copy_image_to_clipboard(image: &DecodedImage) -> Result<(), String> {
    let mut clipboard = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    let data =
        arboard::ImageData { width: image.width as usize, height: image.height as usize, bytes: std::borrow::Cow::Borrowed(&image.rgba) };
    clipboard.set_image(data).map_err(|e| e.to_string())
}

pub fn paste_image_from_clipboard() -> Result<DecodedImage, String> {
    let mut clipboard = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    let image = clipboard.get_image().map_err(|e| e.to_string())?;
    let (width, height) = (image.width as u32, image.height as u32);
    if width == 0 || height == 0 {
        return Err("clipboard has no image".to_owned());
    }
    let expected = (width as usize).saturating_mul(height as usize).saturating_mul(4);
    let mut rgba = image.bytes.into_owned();
    rgba.resize(expected, 0);
    Ok(DecodedImage { width, height, rgba })
}

pub fn copy_text_to_clipboard(text: &str) -> Result<(), String> {
    let mut clipboard = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    clipboard.set_text(text).map_err(|e| e.to_string())
}

pub fn move_to_trash(path: &Path) -> Result<(), String> {
    trash::delete(path).map_err(|e| e.to_string())
}

pub fn reveal_in_folder(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        use std::process::{Command, Stdio};
        let mut command = Command::new("explorer.exe");
        command.raw_arg(format!("/select,\"{}\"", path.display()));
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        command.spawn().map(|_| ()).map_err(|e| e.to_string())
    }
    #[cfg(target_os = "macos")]
    {
        use std::process::{Command, Stdio};
        Command::new("open")
            .arg("-R")
            .arg(path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let parent = path.parent().unwrap_or(path);
        open::that_detached(parent).map_err(|e| e.to_string())
    }
}

pub fn start_directory(current: Option<&Path>) -> Option<PathBuf> {
    current?.parent().map(Path::to_path_buf)
}

pub async fn pick_image(start_in: Option<PathBuf>, title: String, images: String, all_files: String) -> Option<PathBuf> {
    let extensions = DecoderSet::supported_extensions();
    let mut dialog = rfd::AsyncFileDialog::new().set_title(title).add_filter(images, &extensions).add_filter(all_files, &["*"]);
    if let Some(dir) = start_in.as_deref().filter(|d| d.is_dir()) {
        dialog = dialog.set_directory(dir);
    }
    dialog.pick_file().await.map(|handle| handle.path().to_path_buf())
}

pub async fn pick_folder(start_in: Option<PathBuf>, title: String) -> Option<PathBuf> {
    let mut dialog = rfd::AsyncFileDialog::new().set_title(title);
    if let Some(dir) = start_in.as_deref().filter(|d| d.is_dir()) {
        dialog = dialog.set_directory(dir);
    }
    dialog.pick_folder().await.map(|handle| handle.path().to_path_buf())
}

pub fn paths_from_urls(urls: impl IntoIterator<Item = impl AsRef<str>>) -> Vec<PathBuf> {
    urls.into_iter().filter_map(|url| path_from_url(url.as_ref())).collect()
}

fn percent_decode(input: &str) -> Option<String> {
    let mut out = Vec::with_capacity(input.len());
    let mut bytes = input.bytes();
    while let Some(byte) = bytes.next() {
        if byte != b'%' {
            out.push(byte);
            continue;
        }
        let hex = [bytes.next()?, bytes.next()?];
        out.push(u8::from_str_radix(std::str::from_utf8(&hex).ok()?, 16).ok()?);
    }
    String::from_utf8(out).ok()
}

fn path_from_url(url: &str) -> Option<PathBuf> {
    let rest = match url.strip_prefix("file://") {
        Some(rest) => rest.split_once('/').map(|(_, path)| path)?,
        None if !url.contains("://") => return Some(PathBuf::from(url)),
        None => return None,
    };
    let decoded = percent_decode(rest)?;
    if decoded.is_empty() {
        return None;
    }
    let path = if cfg!(windows) && decoded.as_bytes().get(1) == Some(&b':') { decoded } else { format!("/{decoded}") };
    Some(PathBuf::from(path))
}

use gpui::{AppContext, Bounds, Context, Window, WindowBounds, WindowDecorations, WindowOptions, px};
use reveal_domain::compare::{Align, Layout};
use reveal_domain::viewer::Origin;

use crate::state::{ColorSample, LoupeKey, MAGNIFIER_LOGICAL, MAGNIFIER_RELATIVE, MAX_LOUPE_CELLS, RevealApp};
use crate::views::settings::{SettingsWindow, WINDOW_HEIGHT, WINDOW_WIDTH};

impl RevealApp {
    pub(crate) fn keys_for(&self, action: Action) -> Option<String> {
        self.bindings.keys_for(action).first().map(|binding| format_binding(binding))
    }

    pub(crate) fn run(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_action(action, None, window, cx);
        cx.notify();
    }

    pub(crate) fn on_key(&mut self, event: &gpui::KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.quick.open {
            self.handle_quick_key(event, window, cx);
            return;
        }
        let modifiers = modifiers_of(&event.keystroke.modifiers);
        let key = &event.keystroke.key;
        let (action, only) = match self.bindings.action_for(key, modifiers) {
            Some(action) => (action, None),
            None if modifiers.cmd_ctrl && self.layout().is_some() => {
                let plain = Modifiers { cmd_ctrl: false, ..modifiers };
                match self.bindings.action_for(key, plain) {
                    Some(action) if action.pane_action().is_some() => (action, Some(self.active_pane())),
                    _ => return,
                }
            }
            None => return,
        };
        self.apply_action(action, only, window, cx);
        cx.notify();
    }

    pub(crate) fn apply_action(&mut self, action: Action, only: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        if action != Action::ImgDel {
            self.confirm_delete = None;
        }
        if action != Action::Escape {
            self.context_menu = None;
            self.canvas_menu = None;
            self.zoom_menu_open = false;
        }
        if !matches!(action, Action::CopyColor) {
            self.notice = None;
        }
        if let Some(pane_action) = action.pane_action() {
            for pane in self.targets(only) {
                self.pane_mut(pane).apply_pane_action(pane_action);
            }
            if self.magnifier.enabled || self.color_picker.enabled {
                self.refresh_sampling(window, cx);
            }
            return;
        }
        match action {
            Action::FileOpen => self.open_via_dialog(false, window, cx),
            Action::FolderOpen => self.open_via_dialog(true, window, cx),
            Action::ToggleFullscreen => window.toggle_fullscreen(),
            Action::ImgCopy => self.copy_current(cx),
            Action::ImgPaste => self.paste_image(window, cx),
            Action::ImgDel => self.delete_current(cx),
            Action::ToggleAntialias => {
                let antialias = !self.panes.main().antialias();
                self.config.smooth_scaling = antialias;
                for pane in 0..self.existing_panes() {
                    self.pane_mut(pane).set_antialias(antialias);
                }
                self.save_config();
            }
            Action::ToggleTheme => {
                self.config.theme = if self.is_dark() {
                    reveal_domain::geometry::ThemePreference::Light
                } else {
                    reveal_domain::geometry::ThemePreference::Dark
                };
                self.save_config();
            }
            Action::ToggleMagnifier => {
                self.magnifier.enabled = !self.magnifier.enabled;
                if !self.magnifier.enabled {
                    self.clear_loupe(window, cx);
                } else {
                    self.refresh_sampling(window, cx);
                }
            }
            Action::ToggleColorPicker => {
                self.color_picker.enabled = !self.color_picker.enabled;
                if !self.color_picker.enabled {
                    self.color_picker.sample = None;
                } else {
                    self.refresh_sampling(window, cx);
                }
            }
            Action::CopyColor => self.copy_current_color(window, cx),
            Action::QuickSelect => self.toggle_quick_select(window, cx),
            Action::CompareTiles => self.toggle_compare(Layout::Tiles),
            Action::CompareSlider => self.toggle_compare(Layout::Slider),
            Action::CompareFlip => self.flip_compare(),
            Action::CompareAlign => self.align_compare(Align::Frame),
            Action::CompareAlignPixels => self.align_compare(Align::Pixels),
            Action::Settings => {
                if self.settings_window.is_some() {
                    self.close_settings(cx);
                } else {
                    self.open_settings(cx);
                }
            }
            Action::Quit => cx.quit(),
            Action::Escape => {
                if self.context_menu.is_some() {
                    self.context_menu = None;
                } else if self.canvas_menu.is_some() {
                    self.canvas_menu = None;
                } else if self.zoom_menu_open {
                    self.zoom_menu_open = false;
                } else if self.color_picker.enabled {
                    self.color_picker.enabled = false;
                    self.color_picker.sample = None;
                } else if self.magnifier.enabled {
                    self.magnifier.enabled = false;
                    self.clear_loupe(window, cx);
                } else {
                    self.stop_playback();
                }
            }
            _ => {}
        }
    }

    fn save_config(&self) {
        if let Err(e) = self.config.save(&self.paths) {
            log::warn!("failed to save config: {e}");
        }
    }

    fn open_via_dialog(&mut self, folder: bool, window: &mut Window, cx: &mut Context<Self>) {
        let _ = window;
        if self.dialog_open {
            return;
        }
        self.dialog_open = true;
        let pane = self.active_pane();
        let start_in = start_directory(self.active_viewer().current_file());
        let localizer = self.localizer();
        let title = if folder { localizer.dialog_open_folder() } else { localizer.dialog_open_image() };
        let images = localizer.filter_images();
        let all_files = localizer.filter_all_files();
        cx.spawn(async move |this, cx| {
            let picked = if folder { pick_folder(start_in, title).await } else { pick_image(start_in, title, images, all_files).await };
            this.update(cx, |this, cx| {
                this.dialog_open = false;
                if let Some(picked) = picked {
                    this.panes.set_active(pane);
                    this.open_dropped(std::slice::from_ref(&picked));
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn copy_current(&mut self, cx: &mut Context<Self>) {
        let Some(image) = self.active_viewer().current_oriented_image() else {
            let notice = self.localizer().notice_no_image();
            self.notice = Some(notice);
            cx.notify();
            return;
        };
        let notice = match copy_image_to_clipboard(&image) {
            Ok(()) => self.localizer().notice_image_copied(),
            Err(e) => {
                log::error!("copy failed: {e}");
                self.localizer().notice_copy_failed(&e)
            }
        };
        self.notice = Some(notice);
    }

    fn paste_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match paste_image_from_clipboard() {
            Ok(image) => {
                self.clear_sampling(window, cx);
                self.active_viewer_mut().show_memory(image, Origin::Clipboard);
                let notice = self.localizer().notice_pasted();
                self.notice = Some(notice);
            }
            Err(e) => {
                log::warn!("paste failed: {e}");
                let notice = self.localizer().notice_paste_failed(&e);
                self.notice = Some(notice);
            }
        }
    }

    fn delete_current(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.active_viewer().current_file().map(std::path::Path::to_path_buf) else {
            self.active_viewer_mut().set_status(Some(ViewerStatus::NoFileToDelete));
            return;
        };
        if self.delete_confirmed() {
            self.confirm_delete = None;
            match move_to_trash(&path) {
                Ok(()) => self.active_viewer_mut().file_removed(&path),
                Err(e) => self.active_viewer_mut().set_status(Some(ViewerStatus::DeleteFailed(e.to_string()))),
            }
        } else {
            self.confirm_delete = Some(path);
        }
        cx.notify();
    }

    fn toggle_compare(&mut self, layout: Layout) {
        if self.panes.has_second() {
            self.panes.toggle_compare(layout);
            return;
        }
        let mut viewer = reveal_domain::viewer::Viewer::new(self.panes.decoders());
        {
            let main = self.panes.main();
            viewer.inherit_view(main);
            if let Some(path) = main.directory_current().map(std::path::PathBuf::from) {
                viewer.open(&path);
            }
        }
        self.panes.install_second(viewer, layout);
        self.forward_loader(1);
        self.sync_scan_forwarder();
    }

    fn flip_compare(&mut self) {
        if self.panes.is_comparing() {
            self.panes.flip();
        }
    }

    fn align_compare(&mut self, align: Align) {
        if self.panes.is_comparing() {
            self.panes.align_active_to_other(align);
        }
    }

    pub(crate) fn open_settings(&mut self, cx: &mut Context<Self>) {
        self.open_settings_tab(crate::state::SettingsTab::General, cx);
    }

    pub(crate) fn open_settings_tab(&mut self, tab: crate::state::SettingsTab, cx: &mut Context<Self>) {
        self.context_menu = None;
        self.canvas_menu = None;
        self.zoom_menu_open = false;
        if let Some(handle) = self.settings_window.as_ref() {
            handle
                .update(cx, |view, window, cx| {
                    view.show_tab(tab, cx);
                    window.activate_window();
                })
                .ok();
            return;
        }
        let config = self.config.clone();
        self.settings_baseline = Some((config.clone(), self.bindings.clone()));
        let mut state = crate::state::SettingsState::new(config, self.bindings.clone());
        state.select_tab(tab);
        let owner = cx.weak_entity();
        let paths = self.paths.clone();
        let catalog = self.catalog.clone();
        let title = self.localizer().settings_title();
        let external = self.palette_external;
        let bounds = Bounds::centered(None, gpui::size(px(WINDOW_WIDTH), px(WINDOW_HEIGHT)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(crate::views::chrome::titlebar_options(&title)),
            window_decorations: Some(WindowDecorations::Client),
            app_owns_titlebar_drag: true,
            window_min_size: Some(gpui::size(px(WINDOW_WIDTH), px(360.))),
            ..Default::default()
        };
        let opening = cx.open_window(options, move |window, cx| {
            let view = cx.new(|cx| SettingsWindow::new(state, owner, paths, external, catalog, cx));
            window.focus(&view.read(cx).focus.clone(), cx);
            let appearance_view = view.clone();
            window
                .observe_window_appearance(move |_window, cx| {
                    appearance_view.update(cx, |_view, cx| cx.notify());
                })
                .detach();
            view
        });
        cx.spawn(async move |this, cx| {
            let handle = match opening.await {
                Ok(handle) => handle,
                Err(e) => {
                    log::warn!("failed to open settings window: {e}");
                    return;
                }
            };
            this.update(cx, |this, cx| {
                if let Ok(view) = handle.entity(cx) {
                    this.settings_release = Some(cx.observe_release(&view, |this, _, cx| {
                        this.settings_window = None;
                        if let Some((config, bindings)) = this.settings_baseline.take() {
                            this.apply_config(config, bindings);
                            cx.notify();
                        }
                    }));
                }
                this.settings_window = Some(handle);
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn close_settings(&mut self, cx: &mut Context<Self>) {
        if let Some(handle) = self.settings_window.take() {
            handle.update(cx, |_, window, _| window.remove_window()).ok();
        }
    }

    pub(crate) fn set_pointer(&mut self, point: (f32, f32), window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.pointer = Some(point);
        let mut changed = self.hover_pane(point);
        changed |= self.refresh_sampling(window, cx);
        changed
    }

    pub(crate) fn refresh_sampling(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(point) = self.pointer else {
            return self.clear_sampling(window, cx);
        };
        if !self.panes.in_image_area(point) || (!self.color_picker.enabled && !self.magnifier.enabled) {
            return self.clear_sampling(window, cx);
        }
        let pane = self.pane_at(point);
        let local = self.pane_local(pane, point);
        let sample = self.pane_mut(pane).sample_at(local);
        match sample {
            Some((px, py, color)) => {
                let mut changed = false;
                if self.color_picker.enabled {
                    let next = ColorSample { pointer: point, pane, pixel: (px, py), color };
                    let differs = match &self.color_picker.sample {
                        Some(previous) => previous.pixel != next.pixel || previous.pane != next.pane || previous.pointer != next.pointer,
                        None => true,
                    };
                    if differs {
                        self.color_picker.sample = Some(next);
                        changed = true;
                    }
                } else if self.color_picker.sample.is_some() {
                    self.color_picker.sample = None;
                    changed = true;
                }
                if self.magnifier.enabled {
                    changed |= self.rebuild_loupe(pane, (px, py), window, cx);
                }
                changed
            }
            None => self.clear_sampling(window, cx),
        }
    }

    fn rebuild_loupe(&mut self, pane: usize, center: (u32, u32), window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(content) = self.pane(pane).content_key() else {
            return self.clear_loupe(window, cx);
        };
        let dpr = self.scale_factor.max(1.0);
        let zoom = self.pane(pane).source_zoom();
        let out_px = (MAGNIFIER_LOGICAL * dpr).round().max(1.0) as u32;
        let lens_scale = (MAGNIFIER_RELATIVE * zoom).max(0.001);
        let cells = (out_px as f32 / lens_scale).round().clamp(1.0, MAX_LOUPE_CELLS as f32) as u32;
        let key = LoupeKey { content, center, cells, out_px };
        if self.magnifier.key == Some(key) && self.magnifier.texture.is_some() {
            return false;
        }
        let display = self.pane_mut(pane).loupe_at(center, cells, out_px);
        match display.and_then(|display| reveal_ui::texture_for_display(&display).map(|texture| (display, texture))) {
            Some((display, texture)) => {
                if let Some(old) = self.magnifier.texture.take() {
                    cx.drop_image(old, Some(window));
                }
                self.magnifier.key = Some(key);
                self.magnifier.display = Some(display);
                self.magnifier.texture = Some(texture);
                self.magnifier.logical = out_px as f32 / dpr;
                true
            }
            None => self.clear_loupe(window, cx),
        }
    }

    pub(crate) fn clear_loupe(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let had = self.magnifier.texture.is_some() || self.magnifier.key.is_some();
        if let Some(old) = self.magnifier.texture.take() {
            cx.drop_image(old, Some(window));
        }
        self.magnifier.key = None;
        self.magnifier.display = None;
        had
    }

    pub(crate) fn clear_sampling(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let mut changed = self.color_picker.sample.take().is_some();
        changed |= self.clear_loupe(window, cx);
        changed
    }

    pub(crate) fn copy_color_value(&mut self, color: reveal_domain::color::RgbaColor, cx: &mut Context<Self>) {
        let text = self.color_picker.format.format(color);
        match copy_text_to_clipboard(&text) {
            Ok(()) => {
                self.push_recent_color(color);
                let notice = self.localizer().notice_copied_value(&text);
                self.notice = Some(notice);
                let mark = Instant::now();
                self.color_picker.copied_at = Some(mark);
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(Duration::from_millis(1200)).await;
                    this.update(cx, |this, cx| {
                        if this.color_picker.copied_at == Some(mark) {
                            this.color_picker.copied_at = None;
                            cx.notify();
                        }
                    })
                    .ok();
                })
                .detach();
            }
            Err(e) => {
                let notice = self.localizer().notice_copy_failed(&e);
                self.notice = Some(notice);
            }
        }
        cx.notify();
    }

    fn copy_current_color(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.color_picker.sample.is_none()
            || self.color_picker.sample.as_ref().is_some_and(|sample| self.pointer.is_some_and(|pointer| sample.pointer != pointer))
        {
            self.refresh_sampling(window, cx);
        }
        if let Some(sample) = self.color_picker.sample.as_ref().map(|sample| sample.color) {
            self.copy_color_value(sample, cx);
        } else {
            let notice = self.localizer().notice_no_color();
            self.notice = Some(notice);
        }
    }
}
