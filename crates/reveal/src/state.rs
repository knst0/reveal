use std::collections::{HashMap, HashSet, VecDeque};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

use futures::StreamExt;
use gpui::{AppContext, Context, FocusHandle, RenderImage, Subscription, Window, WindowBounds, WindowHandle};
use reveal_domain::cache::{LoadResult, Loader};
use reveal_domain::color::RgbaColor;
use reveal_domain::config::{Cache, Configuration, MenuComponent, Paths, default_menu};
use reveal_domain::decode::DecoderSet;
use reveal_domain::directory::Directory;
use reveal_domain::geometry::{ThemePreference, Toolbar, UiScale};
use reveal_domain::image_ops::Display;
use reveal_domain::input::{Action, Binding, Bindings, Modifiers};
use reveal_domain::locale::{Catalog, Language, Localizer};
use reveal_domain::panes::{MAX_PANES, Panes};
use reveal_domain::playback::PlaybackState;
use reveal_domain::touch::{PinchTracker, TapDetector};
use reveal_domain::update::{self, UpdateNotice, UpdateStatus};
use reveal_domain::viewer::Viewer;
use reveal_theme::{Palette, Theme};
use reveal_ui::PaintedTextures;

use crate::views::settings::SettingsWindow;

pub const POLL_INTERVAL: Duration = Duration::from_millis(250);
pub const REPREPARE_DEBOUNCE: Duration = Duration::from_millis(120);
pub const QUICK_THUMB_INFLIGHT: usize = 8;
pub const QUICK_PROBE_WORKERS: usize = 2;
pub const QUICK_TEXTURE_LIMIT: usize = 192;
pub const MAGNIFIER_LOGICAL: f32 = 138.0;
pub const MAGNIFIER_RELATIVE: f32 = 8.0;
pub const MAX_LOUPE_CELLS: u32 = 2048;

pub enum Wake {
    Cache(usize, LoadResult),
    Scan(usize, u64, io::Result<Directory>),
    Thumb(u64, PathBuf, Result<(Arc<RenderImage>, Arc<Display>), String>),
    ThumbSkipped(u64, PathBuf),
    Probe(u64, PathBuf, Option<(u32, u32)>),
    Poll,
    Refresh,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum QuickPhase {
    #[default]
    Closed,
    Opening,
    Open,
    Closing,
}

#[derive(Clone, Copy)]
pub enum ThumbState {
    Pending,
    Ready(u32, u32),
    Failed,
}

#[derive(Clone, Copy, Debug)]
pub struct QuickLayoutAnchor {
    pub index: usize,
    pub content_y: f32,
    pub scroll_y: f32,
}

#[derive(Default)]
pub struct QuickSelectState {
    pub open: bool,
    pub phase: QuickPhase,
    pub pane: usize,
    pub directory: Option<PathBuf>,
    pub selected: usize,
    pub all: Vec<PathBuf>,
    pub thumbs: HashMap<PathBuf, ThumbState>,
    pub textures: HashMap<PathBuf, Arc<RenderImage>>,
    pub thumb_displays: HashMap<PathBuf, Arc<Display>>,
    pub texture_order: VecDeque<PathBuf>,
    pub thumb_priority: VecDeque<PathBuf>,
    pub scroll: gpui::ScrollHandle,
    pub scroll_drag: Option<reveal_ui::ScrollDrag>,
    pub auto_scroll: Option<reveal_ui::AutoScroll>,
    pub auto_scroll_token: u64,
    pub layout_anchor: Option<QuickLayoutAnchor>,
    pub columns: usize,
    pub tile_width: f32,
    pub viewport_height: f32,
    pub anim_started: Option<Instant>,
    pub anim_duration: Duration,
    pub anim_token: u64,
    pub close_target: Option<PathBuf>,
    pub keyboard_nav: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoupeKey {
    pub content: (usize, usize),
    pub center: (u32, u32),
    pub cells: u32,
    pub out_px: u32,
}

pub struct MagnifierState {
    pub enabled: bool,
    pub key: Option<LoupeKey>,
    pub display: Option<Arc<Display>>,
    pub texture: Option<Arc<RenderImage>>,
    pub logical: f32,
}

impl Default for MagnifierState {
    fn default() -> Self {
        Self { enabled: false, key: None, display: None, texture: None, logical: MAGNIFIER_LOGICAL }
    }
}

pub struct ColorSample {
    pub pointer: (f32, f32),
    pub pane: usize,
    pub pixel: (u32, u32),
    pub color: RgbaColor,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum ColorFormat {
    #[default]
    Hex,
    Rgb,
    Hsl,
}

impl ColorFormat {
    pub fn label(self) -> &'static str {
        match self {
            Self::Hex => "HEX",
            Self::Rgb => "RGB",
            Self::Hsl => "HSL",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Hex => Self::Rgb,
            Self::Rgb => Self::Hsl,
            Self::Hsl => Self::Hex,
        }
    }

    pub fn format(self, color: RgbaColor) -> String {
        match self {
            Self::Hex => color.hex(),
            Self::Rgb => color.rgb_label(),
            Self::Hsl => color.hsl_label(),
        }
    }
}

#[derive(Default)]
pub struct ColorPickerState {
    pub enabled: bool,
    pub sample: Option<ColorSample>,
    pub recent: Vec<RgbaColor>,
    pub format: ColorFormat,
    pub copied_at: Option<Instant>,
}

pub struct AppInit {
    pub config: Configuration,
    pub bindings: Bindings,
    pub viewer: Viewer,
    pub cache: Cache,
    pub paths: Paths,
    pub decoders: Arc<DecoderSet>,
    pub catalog: Catalog,
    pub tiling_session: bool,
    pub initial_path: Option<PathBuf>,
}

pub(crate) struct TouchDrag {
    pub(crate) pane: usize,
    pub(crate) last: (f32, f32),
}

pub struct RevealApp {
    pub(crate) focus: FocusHandle,
    pub(crate) paths: Paths,
    pub(crate) catalog: Catalog,
    pub(crate) config: Configuration,
    pub(crate) bindings: Bindings,
    pub(crate) system_dark: bool,
    pub(crate) palette_external: Option<(Palette, Palette)>,
    pub(crate) palette_stamp: Option<SystemTime>,
    pub(crate) panes: Panes,
    pub(crate) textures: PaintedTextures,
    pub(crate) cache: Cache,
    pub(crate) settings_window: Option<WindowHandle<SettingsWindow>>,
    pub(crate) settings_release: Option<Subscription>,
    pub(crate) settings_baseline: Option<(Configuration, Bindings)>,
    pub(crate) zoom_menu_open: bool,
    pub(crate) context_menu: Option<(f32, f32)>,
    pub(crate) canvas_menu: Option<(f32, f32)>,
    pub(crate) confirm_delete: Option<PathBuf>,
    pub(crate) notice: Option<String>,
    pub(crate) drag_from: Option<(f32, f32)>,
    pub(crate) drag_pane: usize,
    pub(crate) touch_drag: Option<TouchDrag>,
    pub(crate) tap_detector: TapDetector,
    pub(crate) touch_epoch: Instant,
    pub(crate) pinch_tracker: PinchTracker,
    pub(crate) pinch_last_position: Option<(f32, f32)>,
    pub(crate) toolbar_visible: bool,
    pub(crate) tiling_session: bool,
    pub(crate) window_title: String,
    pub(crate) drop_hover: bool,
    pub(crate) dialog_open: bool,
    pub(crate) pending_open: Option<PathBuf>,
    pub(crate) pointer: Option<(f32, f32)>,
    pub(crate) scale_factor: f32,
    pub(crate) magnifier: MagnifierState,
    pub(crate) color_picker: ColorPickerState,
    pub(crate) quick: QuickSelectState,
    pub(crate) quick_inflight: usize,
    pub(crate) pending_quick_drops: Vec<Arc<RenderImage>>,
    pub(crate) thumb_pause: Arc<AtomicBool>,
    pub(crate) thumb_tx: crossbeam_channel::Sender<(u64, PathBuf)>,
    pub(crate) probe_tx: crossbeam_channel::Sender<(u64, PathBuf)>,
    pub(crate) quick_generation: u64,
    pub(crate) directory_probes: HashMap<PathBuf, Option<(u32, u32)>>,
    pub(crate) probe_generation: u64,
    pub(crate) update_notice: Option<UpdateNotice>,
    pub(crate) update_busy: bool,
    pub(crate) wake: Option<futures::channel::mpsc::UnboundedSender<Wake>>,
    resize_generation: u64,
    resize_settling: bool,
    pub(crate) timer_active: bool,
    scan_forwarded: [u64; MAX_PANES],
}

pub(crate) fn appearance_is_dark(appearance: gpui::WindowAppearance) -> bool {
    matches!(appearance, gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark)
}

impl RevealApp {
    pub fn new(init: AppInit, cx: &mut Context<Self>) -> Self {
        let AppInit { config, bindings, viewer, cache, paths, decoders, catalog, tiling_session, initial_path } = init;
        let toolbar_visible = config.toolbar.visible(tiling_session);
        let (thumb_tx, thumb_rx) = crossbeam_channel::unbounded::<(u64, PathBuf)>();
        let (probe_tx, probe_rx) = crossbeam_channel::unbounded::<(u64, PathBuf)>();
        let (wake_tx, wake_rx) = futures::channel::mpsc::unbounded::<Wake>();
        let mut app = Self {
            focus: cx.focus_handle(),
            paths,
            catalog,
            config,
            bindings,
            system_dark: appearance_is_dark(cx.window_appearance()),
            palette_external: None,
            palette_stamp: None,
            panes: Panes::new(viewer, Arc::clone(&decoders)),
            textures: PaintedTextures::new(),
            cache,
            settings_window: None,
            settings_release: None,
            settings_baseline: None,
            zoom_menu_open: false,
            context_menu: None,
            canvas_menu: None,
            confirm_delete: None,
            notice: None,
            drag_from: None,
            drag_pane: 0,
            touch_drag: None,
            tap_detector: TapDetector::default(),
            touch_epoch: Instant::now(),
            pinch_tracker: PinchTracker::default(),
            pinch_last_position: None,
            toolbar_visible,
            tiling_session,
            window_title: String::new(),
            drop_hover: false,
            dialog_open: false,
            pending_open: initial_path,
            pointer: None,
            scale_factor: 1.0,
            magnifier: MagnifierState::default(),
            color_picker: ColorPickerState::default(),
            quick: QuickSelectState::default(),
            quick_inflight: 0,
            pending_quick_drops: Vec::new(),
            thumb_pause: Arc::new(AtomicBool::new(true)),
            thumb_tx,
            probe_tx,
            quick_generation: 0,
            directory_probes: HashMap::new(),
            probe_generation: 0,
            update_notice: None,
            update_busy: false,
            wake: Some(wake_tx.clone()),
            resize_generation: 0,
            resize_settling: false,
            timer_active: false,
            scan_forwarded: [0; MAX_PANES],
        };
        app.sync_palette();
        let smooth_scaling = app.config.smooth_scaling;
        app.pane_mut(0).set_antialias(smooth_scaling);
        app.start_ticker(wake_rx, wake_tx.clone(), cx);
        app.start_probe_workers(probe_rx, wake_tx.clone());
        app.start_thumb_workers(thumb_rx, wake_tx, decoders);
        app.forward_loader(0);
        app.sync_scan_forwarder();
        app.start_update_check(cx);
        app
    }

    pub(crate) fn start_update_check(&mut self, cx: &mut Context<Self>) {
        if let Some(notice) = update::take_upgrade_notice(&mut self.cache) {
            self.update_notice = Some(notice);
        }
        self.save_cache();
        if !update::should_run_check(&self.config.updates, &self.cache) {
            return;
        }
        let auto = self.config.updates.should_auto_install();
        cx.spawn(async move |this, cx| {
            let status = cx.background_spawn(async move { if auto { update::install() } else { update::check() } }).await;
            this.update(cx, |this, cx| {
                update::record_check(&mut this.cache);
                match status {
                    UpdateStatus::Available { version } => {
                        if !update::is_skipped(&this.cache, &version) {
                            let by = update::detect_install();
                            this.update_notice = Some(if by.can_self_update() {
                                UpdateNotice::Available { version }
                            } else {
                                UpdateNotice::Managed { version, by }
                            });
                        }
                    }
                    UpdateStatus::Managed { version, by } => {
                        if !update::is_skipped(&this.cache, &version) {
                            this.update_notice = Some(UpdateNotice::Managed { version, by });
                        }
                    }
                    UpdateStatus::Installed { version } => {
                        this.cache.update_pending_version = Some(version.clone());
                        this.update_notice = Some(UpdateNotice::Installed { version });
                    }
                    UpdateStatus::Failed { error } => log::warn!("update check failed: {error}"),
                    UpdateStatus::UpToDate | UpdateStatus::Disabled => {}
                }
                this.save_cache();
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn install_update_now(&mut self, cx: &mut Context<Self>) {
        if self.update_busy {
            return;
        }
        self.update_busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let status = cx.background_spawn(async move { update::install() }).await;
            this.update(cx, |this, cx| {
                this.update_busy = false;
                match status {
                    UpdateStatus::Installed { version } => {
                        this.cache.update_pending_version = Some(version.clone());
                        this.update_notice = Some(UpdateNotice::Installed { version });
                        this.save_cache();
                    }
                    UpdateStatus::Managed { version, by } => {
                        this.update_notice = Some(UpdateNotice::Managed { version, by });
                    }
                    UpdateStatus::Failed { error } => {
                        log::warn!("update failed: {error}");
                        this.update_notice = None;
                    }
                    _ => this.update_notice = None,
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn disable_update_checks(&mut self) {
        self.config.updates.check = false;
        self.config.updates.auto_install = false;
        if let Some(UpdateNotice::Available { version } | UpdateNotice::Managed { version, .. }) = &self.update_notice {
            let version = version.clone();
            update::skip_version(&mut self.cache, &version);
        }
        self.save_cache();
        if let Err(e) = self.config.save(&self.paths) {
            log::warn!("failed to save config: {e}");
        }
        self.update_notice = None;
    }

    pub(crate) fn dismiss_update_notice(&mut self) {
        self.update_notice = None;
    }

    pub(crate) fn is_dark(&self) -> bool {
        self.config.theme.is_dark(self.system_dark)
    }

    pub fn palette(&self) -> Palette {
        reveal_theme::resolve(Theme::from_dark(self.is_dark()), self.palette_external.as_ref())
    }

    pub fn sync_palette(&mut self) -> bool {
        let path = self.paths.palette_file();
        let stamp = std::fs::metadata(&path).ok().and_then(|meta| meta.modified().ok());
        if stamp == self.palette_stamp {
            return false;
        }
        self.palette_stamp = stamp;
        self.palette_external = match (stamp, std::fs::read_to_string(&path).ok()) {
            (Some(_), Some(text)) => {
                let parsed = reveal_theme::parse_palettes(&text);
                if parsed.is_none() {
                    log::warn!("{}: not a valid palette; using built-in colours", path.display());
                }
                parsed
            }
            _ => None,
        };
        true
    }

    pub fn open_dropped(&mut self, paths: &[PathBuf]) {
        let Some(target) = paths.iter().find(|path| is_droppable(path)).cloned() else {
            return;
        };
        self.drop_hover = false;
        self.active_viewer_mut().open(&target);
        self.context_menu = None;
        self.zoom_menu_open = false;
    }

    pub fn apply_config(&mut self, config: Configuration, bindings: Bindings) {
        for pane in 0..self.existing_panes() {
            self.pane_mut(pane).set_antialias(config.smooth_scaling);
        }
        self.bindings = bindings;
        self.toolbar_visible = config.toolbar.visible(self.tiling_session);
        if self.config.language != config.language {
            self.notice = None;
        }
        self.config = config;
    }

    pub(crate) fn localizer(&self) -> Localizer {
        self.catalog.localizer(self.config.language)
    }

    pub fn compute_title(&self) -> String {
        match self.active_viewer().display_name() {
            Some(name) => format!("{name} \u{2014} Reveal"),
            None => "Reveal".to_owned(),
        }
    }

    pub fn existing_panes(&self) -> usize {
        self.panes.existing_count()
    }

    pub fn visible_panes(&self) -> usize {
        self.panes.visible_count()
    }

    pub fn active_pane(&self) -> usize {
        self.panes.active_index()
    }

    pub fn pane(&self, pane: usize) -> &Viewer {
        self.panes.viewer(pane)
    }

    pub fn pane_mut(&mut self, pane: usize) -> &mut Viewer {
        self.panes.viewer_mut(pane)
    }

    pub fn active_viewer(&self) -> &Viewer {
        self.panes.active()
    }

    pub fn active_viewer_mut(&mut self) -> &mut Viewer {
        self.panes.active_mut()
    }

    pub fn targets(&self, only: Option<usize>) -> Vec<usize> {
        self.panes.targets(only)
    }

    pub fn pane_rects(&self) -> [reveal_domain::compare::Rect; 2] {
        self.panes.pane_rects()
    }

    pub fn pane_at(&self, point: (f32, f32)) -> usize {
        self.panes.pane_at(point)
    }

    pub fn pane_local(&self, pane: usize, point: (f32, f32)) -> (f32, f32) {
        self.panes.pane_local(pane, point)
    }

    pub fn hover_pane(&mut self, point: (f32, f32)) -> bool {
        self.panes.hover_pane(point)
    }

    pub fn layout(&self) -> Option<reveal_domain::compare::Layout> {
        self.panes.layout()
    }

    pub fn next_time_based_delay(&self) -> Option<Duration> {
        (0..self.visible_panes()).filter_map(|pane| self.pane(pane).next_time_based_delay()).min()
    }

    fn tick_panes(&mut self) -> bool {
        let now = Instant::now();
        let mut redraw = false;
        for pane in 0..self.existing_panes() {
            redraw |= self.pane_mut(pane).tick(now);
        }
        redraw
    }

    fn start_ticker(
        &mut self,
        mut rx: futures::channel::mpsc::UnboundedReceiver<Wake>,
        tx: futures::channel::mpsc::UnboundedSender<Wake>,
        cx: &mut Context<Self>,
    ) {
        {
            std::thread::spawn(move || {
                loop {
                    std::thread::sleep(POLL_INTERVAL);
                    if tx.unbounded_send(Wake::Poll).is_err() {
                        break;
                    }
                }
            });
        }
        cx.spawn(async move |this, cx| {
            loop {
                let timeout = this.update(cx, |this, _| this.next_time_based_delay()).ok().flatten();
                let fired = match timeout {
                    Some(duration) => {
                        let next = rx.next();
                        let timer = cx.background_executor().timer(duration);
                        futures::pin_mut!(next, timer);
                        match futures::future::select(next, timer).await {
                            futures::future::Either::Left((wake, _)) => wake,
                            futures::future::Either::Right((_, _)) => None,
                        }
                    }
                    None => rx.next().await,
                };
                let alive = this
                    .update(cx, |this, cx| match fired {
                        Some(wake) => this.handle_wake(wake, cx),
                        None => {
                            if this.tick_panes() {
                                cx.notify();
                            }
                        }
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            }
        })
        .detach();
    }

    fn start_probe_workers(&self, rx: crossbeam_channel::Receiver<(u64, PathBuf)>, tx: futures::channel::mpsc::UnboundedSender<Wake>) {
        for index in 0..QUICK_PROBE_WORKERS {
            let rx = rx.clone();
            let tx = tx.clone();
            let _ = std::thread::Builder::new().name(format!("reveal-probe-{index}")).spawn(move || {
                while let Ok((generation, path)) = rx.recv() {
                    let dimensions = reveal_domain::decode::probe_dimensions(&path);
                    if tx.unbounded_send(Wake::Probe(generation, path, dimensions)).is_err() {
                        break;
                    }
                }
            });
        }
    }

    fn start_thumb_workers(
        &self,
        rx: crossbeam_channel::Receiver<(u64, PathBuf)>,
        tx: futures::channel::mpsc::UnboundedSender<Wake>,
        decoders: Arc<DecoderSet>,
    ) {
        let workers = decoders.thumbnail_workers().max(1);
        for index in 0..workers {
            let rx = rx.clone();
            let tx = tx.clone();
            let decoders = Arc::clone(&decoders);
            let pause = Arc::clone(&self.thumb_pause);
            let _ = std::thread::Builder::new().name(format!("reveal-thumb-{index}")).spawn(move || {
                let mut downscaler = reveal_domain::image_ops::Downscaler::new();
                while let Ok((generation, path)) = rx.recv() {
                    if pause.load(Ordering::Relaxed) {
                        if tx.unbounded_send(Wake::ThumbSkipped(generation, path)).is_err() {
                            break;
                        }
                        continue;
                    }
                    let result = reveal_domain::thumbnail::thumbnail(&decoders, &path, &mut downscaler).and_then(|display| {
                        let texture = reveal_ui::texture_for_display(&display).ok_or_else(|| "thumbnail texture failed".to_owned())?;
                        Ok((texture, display))
                    });
                    if tx.unbounded_send(Wake::Thumb(generation, path, result)).is_err() {
                        break;
                    }
                }
            });
        }
    }

    pub(crate) fn forward_loader(&self, pane: usize) {
        let Some(tx) = self.wake.clone() else {
            return;
        };
        let loader: Arc<Loader> = self.pane(pane).loader_handle();
        std::thread::spawn(move || {
            while let Some(result) = loader.recv() {
                if tx.unbounded_send(Wake::Cache(pane, result)).is_err() {
                    break;
                }
            }
        });
    }

    fn start_scan_forwarder(&mut self, pane: usize) {
        let Some((receiver, generation)) = self.pane(pane).scan_receiver() else {
            return;
        };
        let Some(tx) = self.wake.clone() else {
            return;
        };
        std::thread::spawn(move || {
            while let Ok(result) = receiver.recv() {
                if tx.unbounded_send(Wake::Scan(pane, generation, result)).is_err() {
                    break;
                }
            }
        });
    }

    pub(crate) fn sync_scan_forwarder(&mut self) {
        for pane in 0..self.existing_panes() {
            let generation = self.pane(pane).scan_generation();
            if generation != self.scan_forwarded[pane] {
                self.scan_forwarded[pane] = generation;
                self.start_scan_forwarder(pane);
            }
        }
    }

    pub(crate) fn wake(&self) {
        if let Some(tx) = self.wake.as_ref() {
            let _ = tx.unbounded_send(Wake::Refresh);
        }
    }

    fn handle_wake(&mut self, wake: Wake, cx: &mut Context<Self>) {
        let mut changed = match wake {
            Wake::Cache(pane, result) => self.pane_mut(pane.min(MAX_PANES - 1)).apply_load(result),
            Wake::Scan(pane, generation, result) => self.pane_mut(pane.min(MAX_PANES - 1)).apply_scan(generation, result),
            Wake::Thumb(generation, path, result) => {
                if generation == self.quick_generation && self.quick.open {
                    self.quick_inflight = self.quick_inflight.saturating_sub(1);
                    match result {
                        Ok((texture, display)) => {
                            let width = display.width;
                            let height = display.height;
                            self.quick.textures.insert(path.clone(), texture);
                            self.quick.thumb_displays.insert(path.clone(), display);
                            self.quick.thumbs.insert(path.clone(), ThumbState::Ready(width, height));
                            self.quick.texture_order.retain(|entry| entry != &path);
                            self.quick.texture_order.push_back(path);
                            self.evict_quick_textures();
                        }
                        Err(_) => {
                            self.quick.thumbs.insert(path, ThumbState::Failed);
                        }
                    }
                    self.request_quick_thumbs();
                    self.quick.open && matches!(self.quick.phase, QuickPhase::Opening | QuickPhase::Open)
                } else {
                    false
                }
            }
            Wake::ThumbSkipped(generation, path) => {
                if generation == self.quick_generation && self.quick.open {
                    self.quick_inflight = self.quick_inflight.saturating_sub(1);
                    if matches!(self.quick.thumbs.get(&path), Some(ThumbState::Pending)) {
                        self.quick.thumbs.remove(&path);
                    }
                    self.request_quick_thumbs();
                    self.quick.open && matches!(self.quick.phase, QuickPhase::Opening | QuickPhase::Open)
                } else {
                    false
                }
            }
            Wake::Probe(generation, path, dimensions) => {
                if generation == self.probe_generation {
                    self.directory_probes.insert(path, dimensions);
                    self.quick.open && matches!(self.quick.phase, QuickPhase::Opening | QuickPhase::Open)
                } else {
                    false
                }
            }
            Wake::Poll => {
                let mut changed = self.sync_palette();
                let mut directory_changed = false;
                for pane in 0..self.existing_panes() {
                    directory_changed |= self.pane_mut(pane).reload_if_directory_changed();
                    changed |= self.pane_mut(pane).reload_if_source_changed();
                }
                if directory_changed {
                    if self.quick.open {
                        self.sync_quick_directory();
                    }
                    changed = true;
                }
                changed
            }
            Wake::Refresh => false,
        };
        changed |= self.tick_panes();
        if changed {
            cx.notify();
        }
    }

    fn evict_quick_textures(&mut self) {
        while self.quick.texture_order.len() > QUICK_TEXTURE_LIMIT {
            let Some(oldest) = self.quick.texture_order.pop_front() else {
                break;
            };
            if let Some(texture) = self.quick.textures.remove(&oldest) {
                self.pending_quick_drops.push(texture);
            }
            self.quick.thumb_displays.remove(&oldest);
            if matches!(self.quick.thumbs.get(&oldest), Some(ThumbState::Ready(_, _))) {
                self.quick.thumbs.remove(&oldest);
            }
        }
    }

    fn sync_quick_directory(&mut self) -> bool {
        let pane = self.quick.pane.min(self.panes.existing_count().saturating_sub(1));
        let (directory, all) = {
            let viewer = self.pane(pane);
            (viewer.directory_path().to_path_buf(), viewer.directory_entries().to_vec())
        };
        if self.quick.directory.as_deref() == Some(directory.as_path()) && self.quick.all == all {
            return false;
        }
        let selected_path = self.quick.all.get(self.quick.selected).cloned();
        let selected = selected_path
            .as_ref()
            .and_then(|path| all.iter().position(|candidate| candidate == path))
            .unwrap_or_else(|| self.quick.selected.min(all.len().saturating_sub(1)));
        let same_directory = self.quick.directory.as_deref() == Some(directory.as_path());
        self.quick.directory = Some(directory);
        self.quick.all = all;
        if same_directory {
            let keep: HashSet<PathBuf> = self.quick.all.iter().cloned().collect();
            self.quick.thumbs.retain(|path, _| keep.contains(path));
            self.quick.thumb_displays.retain(|path, _| keep.contains(path));
            let mut removed = Vec::new();
            self.quick.textures.retain(|path, texture| {
                if keep.contains(path) {
                    true
                } else {
                    removed.push(Arc::clone(texture));
                    false
                }
            });
            self.pending_quick_drops.extend(removed);
            self.quick.thumb_priority.retain(|path| keep.contains(path));
            self.quick.texture_order.retain(|path| keep.contains(path));
            self.directory_probes.retain(|path, _| keep.contains(path));
        } else {
            self.quick_generation = self.quick_generation.wrapping_add(1);
            self.quick_inflight = 0;
            self.quick.thumbs.clear();
            self.quick.thumb_displays.clear();
            self.pending_quick_drops.extend(self.quick.textures.drain().map(|(_, texture)| texture));
            self.quick.thumb_priority.clear();
            self.quick.texture_order.clear();
            self.quick.scroll = gpui::ScrollHandle::new();
            self.quick.scroll_drag = None;
            self.quick.auto_scroll = None;
            self.quick.auto_scroll_token = self.quick.auto_scroll_token.wrapping_add(1);
            self.probe_generation = self.probe_generation.wrapping_add(1);
            self.directory_probes.clear();
        }
        self.quick.selected = selected;
        true
    }

    pub(crate) fn request_quick_probes_for(&mut self, paths: &[PathBuf]) {
        for path in paths {
            if self.directory_probes.contains_key(path) || matches!(self.quick.thumbs.get(path), Some(ThumbState::Ready(_, _))) {
                continue;
            }
            if self.probe_tx.send((self.probe_generation, path.clone())).is_ok() {
                self.directory_probes.insert(path.clone(), None);
            }
        }
    }

    pub fn request_quick_thumbs(&mut self) {
        if !self.quick.open {
            return;
        }
        while self.quick_inflight < QUICK_THUMB_INFLIGHT {
            let Some(path) = self.quick.thumb_priority.pop_front() else {
                break;
            };
            if self.quick.thumbs.contains_key(&path) {
                continue;
            }
            self.quick.thumbs.insert(path.clone(), ThumbState::Pending);
            if self.thumb_tx.send((self.quick_generation, path.clone())).is_ok() {
                self.quick_inflight += 1;
            } else {
                self.quick.thumbs.insert(path, ThumbState::Failed);
            }
        }
    }

    pub(crate) fn request_quick_thumbs_for(&mut self, paths: &[PathBuf]) {
        if !self.quick.open {
            return;
        }
        self.quick.thumb_priority.clear();
        for path in paths {
            if !self.quick.thumbs.contains_key(path) {
                self.quick.thumb_priority.push_back(path.clone());
            }
        }
        self.request_quick_thumbs();
    }

    pub fn schedule_reprepare(&mut self, cx: &mut Context<Self>) {
        self.resize_generation = self.resize_generation.wrapping_add(1);
        if self.resize_settling {
            return;
        }
        self.resize_settling = true;
        let mut seen = self.resize_generation;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(REPREPARE_DEBOUNCE).await;
                let current = this.update(cx, |this, _| this.resize_generation).unwrap_or(seen);
                if current == seen {
                    break;
                }
                seen = current;
            }
            this.update(cx, |this, _| {
                this.resize_settling = false;
                for pane in 0..this.existing_panes() {
                    this.pane_mut(pane).flush_display_refresh();
                }
                this.wake();
            })
            .ok();
        })
        .detach();
    }

    pub fn save_cache(&self) {
        if let Err(e) = self.cache.save(&self.paths) {
            log::warn!("failed to save cache: {e}");
        }
    }

    pub fn record_window_geometry(&mut self, window: &Window) {
        let fullscreen = window.is_fullscreen();
        let maximized = window.is_maximized();
        self.cache.window.fullscreen = fullscreen;
        self.cache.window.maximized = maximized;
        if fullscreen || maximized {
            return;
        }
        if let WindowBounds::Windowed(bounds) = window.window_bounds() {
            self.cache.window.x = f32::from(bounds.origin.x) as i32;
            self.cache.window.y = f32::from(bounds.origin.y) as i32;
            self.cache.window.w = f32::from(bounds.size.width).max(1.0) as u32;
            self.cache.window.h = f32::from(bounds.size.height).max(1.0) as u32;
        }
    }

    pub fn toolbar_height(&self) -> f32 {
        if self.toolbar_visible { reveal_theme::TOOLBAR_HEIGHT } else { 0.0 }
    }

    pub fn to_image_area(&self, position: gpui::Point<gpui::Pixels>) -> (f32, f32) {
        let toolbar = self.toolbar_height() * self.config.ui_scale.factor();
        (f32::from(position.x), f32::from(position.y) - toolbar)
    }

    pub(crate) fn apply_pending_previews(&mut self) {
        for pane in 0..self.existing_panes() {
            let viewer = self.pane(pane);
            let pending = viewer.pending_file().map(Path::to_path_buf);
            let current = viewer.current_file().map(Path::to_path_buf);
            let target = match pending {
                Some(path) if current.as_deref() != Some(path.as_path()) => Some(path),
                _ => current.filter(|path| !self.pane(pane).is_renderable() && self.quick.thumb_displays.contains_key(path)),
            };
            let Some(path) = target else {
                continue;
            };
            let Some(display) = self.quick.thumb_displays.get(&path).cloned() else {
                continue;
            };
            self.pane_mut(pane).preview_thumbnail(&path, display, reveal_domain::viewer::Origin::File);
        }
    }

    pub fn selected_quick_path(&self) -> Option<PathBuf> {
        self.quick.all.get(self.quick.selected).cloned()
    }

    pub fn push_recent_color(&mut self, color: RgbaColor) {
        self.color_picker.recent.retain(|existing| *existing != color);
        self.color_picker.recent.insert(0, color);
        self.color_picker.recent.truncate(10);
    }

    pub fn stop_playback(&mut self) {
        for pane in self.targets(None) {
            self.pane_mut(pane).set_playback(PlaybackState::Paused);
        }
    }
}

fn is_droppable(path: &Path) -> bool {
    path.is_dir() || DecoderSet::is_supported(path)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    Menu,
    Keys,
    Changelog,
    About,
}

pub const SETTINGS_TABS: &[SettingsTab] =
    &[SettingsTab::General, SettingsTab::Menu, SettingsTab::Keys, SettingsTab::Changelog, SettingsTab::About];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToggleField {
    SmoothScaling,
    StartFullscreen,
    UpdateCheck,
    UpdateAutoInstall,
}

impl ToggleField {
    pub fn get(self, config: &Configuration) -> bool {
        match self {
            Self::SmoothScaling => config.smooth_scaling,
            Self::StartFullscreen => config.start_fullscreen,
            Self::UpdateCheck => config.updates.check,
            Self::UpdateAutoInstall => config.updates.auto_install,
        }
    }

    pub fn set(self, config: &mut Configuration, value: bool) {
        match self {
            Self::SmoothScaling => config.smooth_scaling = value,
            Self::StartFullscreen => config.start_fullscreen = value,
            Self::UpdateCheck => config.updates.check = value,
            Self::UpdateAutoInstall => config.updates.auto_install = value,
        }
    }

    pub fn enabled(self, config: &Configuration) -> bool {
        match self {
            Self::UpdateAutoInstall => config.updates.check,
            _ => true,
        }
    }
}

pub const APPEARANCE_TOGGLES: &[ToggleField] = &[ToggleField::SmoothScaling, ToggleField::StartFullscreen];
pub const UPDATE_TOGGLES: &[ToggleField] = &[ToggleField::UpdateCheck, ToggleField::UpdateAutoInstall];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptureTarget {
    pub action: Action,
    pub replacing: Option<Binding>,
}

#[derive(Debug, Clone)]
pub struct SettingsState {
    pub tab: SettingsTab,
    pub config: Configuration,
    pub bindings: Bindings,
    pub capturing: Option<CaptureTarget>,
    pub notice: Option<String>,
    pub displaced: Option<Action>,
    dirty: bool,
}

impl SettingsState {
    pub fn new(config: Configuration, bindings: Bindings) -> Self {
        Self { tab: SettingsTab::General, config, bindings, capturing: None, notice: None, displaced: None, dirty: false }
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub fn select_tab(&mut self, tab: SettingsTab) {
        self.tab = tab;
        self.capturing = None;
        self.notice = None;
        self.displaced = None;
    }

    pub fn toggle(&mut self, field: ToggleField) {
        if !field.enabled(&self.config) {
            return;
        }
        let value = !field.get(&self.config);
        field.set(&mut self.config, value);
        self.notice = None;
        if field == ToggleField::UpdateCheck && !value {
            self.config.updates.auto_install = false;
        }
        self.dirty = true;
    }

    pub fn toggle_menu_component(&mut self, component: MenuComponent) {
        if let Some(entry) = self.config.menu.iter_mut().find(|entry| entry.component == component) {
            entry.enabled = !entry.enabled;
            self.dirty = true;
            self.notice = None;
        }
    }

    pub fn move_menu_component(&mut self, from: usize, to: usize) {
        if from == to || from >= self.config.menu.len() || to >= self.config.menu.len() {
            return;
        }
        let entry = self.config.menu.remove(from);
        self.config.menu.insert(to, entry);
        self.dirty = true;
        self.notice = None;
    }

    pub fn reset_general(&mut self, notice: String) {
        let defaults = Configuration::default();
        self.config.language = defaults.language;
        self.config.theme = defaults.theme;
        self.config.smooth_scaling = defaults.smooth_scaling;
        self.config.start_fullscreen = defaults.start_fullscreen;
        self.config.ui_scale = defaults.ui_scale;
        self.config.toolbar = defaults.toolbar;
        self.config.updates = defaults.updates;
        self.dirty = true;
        self.notice = Some(notice);
    }

    pub fn reset_menu(&mut self) {
        self.config.menu = default_menu();
        self.dirty = true;
        self.notice = None;
    }

    pub fn set_language(&mut self, language: Language) {
        if self.config.language != language {
            self.config.language = language;
            self.notice = None;
            self.dirty = true;
        }
    }

    pub fn set_theme(&mut self, theme: ThemePreference) {
        if self.config.theme != theme {
            self.config.theme = theme;
            self.dirty = true;
        }
    }

    pub fn set_ui_scale(&mut self, scale: UiScale) {
        if self.config.ui_scale != scale {
            self.config.ui_scale = scale;
            self.dirty = true;
        }
    }

    pub fn set_toolbar(&mut self, toolbar: Toolbar) {
        if self.config.toolbar != toolbar {
            self.config.toolbar = toolbar;
            self.dirty = true;
        }
    }

    pub fn begin_capture(&mut self, action: Action) {
        self.capturing = Some(CaptureTarget { action, replacing: None });
        self.notice = None;
        self.displaced = None;
    }

    pub fn begin_recapture(&mut self, action: Action, existing: Binding) {
        self.capturing = Some(CaptureTarget { action, replacing: Some(existing) });
        self.notice = None;
        self.displaced = None;
    }

    pub fn capture_key(&mut self, key: &str, modifiers: Modifiers) -> bool {
        let Some(target) = self.capturing.clone() else {
            return false;
        };
        if key.eq_ignore_ascii_case("escape") {
            self.capturing = None;
            return true;
        }
        if is_modifier_key(key) {
            return true;
        }
        let binding = Binding::new(key, modifiers);
        if let Some(previous) = target.replacing {
            self.bindings.remove_binding(&previous);
        }
        self.displaced = self.bindings.set_binding(target.action, binding);
        self.capturing = None;
        self.notice = None;
        self.dirty = true;
        true
    }

    pub fn remove_binding(&mut self, binding: &Binding) {
        self.bindings.remove_binding(binding);
        self.capturing = None;
        self.dirty = true;
    }

    pub fn reset_bindings(&mut self, notice: String) {
        self.bindings.reset_to_defaults();
        self.capturing = None;
        self.notice = Some(notice);
        self.dirty = true;
    }

    pub fn persist(&mut self, paths: &Paths) -> io::Result<()> {
        self.config.bindings = self.bindings.differs_from_defaults().then(|| self.bindings.to_overrides());
        self.config.save(paths)?;
        self.dirty = false;
        Ok(())
    }
}

fn is_modifier_key(key: &str) -> bool {
    matches!(key.to_ascii_lowercase().as_str(), "shift" | "control" | "ctrl" | "alt" | "cmd" | "platform" | "function")
}
