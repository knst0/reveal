mod presentation;
mod session;

pub use presentation::{Origin, Presentation, RenderFrame, RenderSource};
pub use session::{ScanOutcome, Session, ViewerStatus};

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Instant, SystemTime};

use super::cache::{LoadOutcome, LoadResult};
use super::color::RgbaColor;
use super::decode::{DecodedImage, DecoderSet, Orientation};
use super::directory::{Directory, FileStamp, Navigation};
use super::geometry::{FitMode, RenderConfig};
use super::image_ops::Display;
use super::input::PaneAction;
use super::playback::{FRAME_RETRY, Playback, PlaybackState};

pub struct Viewer {
    pub playback: Playback,
    pub view: super::geometry::ViewState,
    pub presentation: Presentation,
    pub session: Session,
    watch: Option<SourceWatch>,
    directory_watch: Option<DirectoryWatch>,
    display_refresh_pending: bool,
}

struct DirectoryWatch {
    path: PathBuf,
    modified: Option<SystemTime>,
}

struct SourceWatch {
    path: PathBuf,
    seen: Option<FileStamp>,
    candidate: Option<FileStamp>,
}

impl Viewer {
    pub fn new(decoders: Arc<DecoderSet>) -> Self {
        Self {
            playback: Playback::default(),
            view: super::geometry::ViewState::default(),
            presentation: Presentation::new(),
            session: Session::new(decoders),
            watch: None,
            directory_watch: None,
            display_refresh_pending: false,
        }
    }

    pub fn render_frame(&mut self) -> Option<RenderFrame> {
        if let Some(request) = self.presentation.detail_need(&self.view)
            && let Some(path) = self.presentation.current_path().map(Path::to_path_buf)
        {
            self.session.cache.request_detail(&path, request);
        }
        let mut frame = self.presentation.render_display(&self.view)?;
        if let RenderSource::Animation { .. } = &frame.source {
            frame.frame_index = self.playback.frame_index();
        }
        Some(frame)
    }

    pub fn apply_pane_action(&mut self, action: PaneAction) {
        let centre = (self.view.viewport.0 / 2.0, self.view.viewport.1 / 2.0);
        match action {
            PaneAction::Next => self.navigate(Navigation::Next),
            PaneAction::Prev => self.navigate(Navigation::Prev),
            PaneAction::Original => self.set_fit(FitMode::Original),
            PaneAction::Fit => self.set_fit(FitMode::Fit),
            PaneAction::FitBest => self.set_fit(FitMode::FitBest),
            PaneAction::PanUp => self.view.pan((0.0, 50.0)),
            PaneAction::PanDown => self.view.pan((0.0, -50.0)),
            PaneAction::PanLeft => self.view.pan((50.0, 0.0)),
            PaneAction::PanRight => self.view.pan((-50.0, 0.0)),
            PaneAction::ZoomIn => self.view.zoom_at(1.25, centre),
            PaneAction::ZoomOut => self.view.zoom_at(0.8, centre),
            PaneAction::TogglePlay => self.toggle_play(),
            PaneAction::Present => self.playback.set_state(PlaybackState::Present),
            PaneAction::PresentRandom => self.playback.set_state(PlaybackState::PresentRandom),
        }
    }

    pub fn transform(&self) -> super::geometry::ViewTransform {
        self.view.transform
    }

    pub fn intrinsic(&self) -> (f32, f32) {
        self.presentation.current_intrinsic()
    }

    pub fn source_size(&self) -> (u32, u32) {
        self.presentation.current_source_size()
    }

    pub fn antialias(&self) -> bool {
        self.view.antialias()
    }

    pub fn image_contains(&self, point: (f32, f32)) -> bool {
        self.view.transform.image_contains(self.intrinsic(), self.view.viewport, point)
    }

    pub fn pan(&mut self, delta: (f32, f32)) {
        self.view.pan(delta);
    }

    pub fn zoom_at(&mut self, factor: f32, cursor: (f32, f32)) {
        self.view.zoom_at(factor, cursor);
    }

    pub fn set_playback(&mut self, state: PlaybackState) {
        self.playback.set_state(state);
    }

    pub fn is_playing(&self) -> bool {
        self.playback.state == PlaybackState::Playing
    }

    pub fn set_transform(&mut self, transform: super::geometry::ViewTransform) {
        self.view.transform = transform;
    }

    pub fn status(&self) -> Option<&ViewerStatus> {
        self.session.status()
    }

    pub fn set_status(&mut self, status: Option<ViewerStatus>) {
        self.session.set_status(status);
    }

    pub fn current_file(&self) -> Option<&Path> {
        self.presentation.current_file()
    }

    pub fn cached_displays(&self) -> Vec<Arc<Display>> {
        self.session.cached_displays()
    }

    pub fn current_origin(&self) -> Option<Origin> {
        self.presentation.current_origin()
    }

    pub fn has_image(&self) -> bool {
        self.presentation.has_current()
    }

    pub fn is_renderable(&self) -> bool {
        self.presentation.is_renderable()
    }

    pub fn is_animated(&self) -> bool {
        self.presentation.is_animated()
    }

    pub fn current_output(&self) -> Option<Arc<super::decode::DecodeOutput>> {
        self.presentation.current_output()
    }

    pub fn position(&self) -> Option<(usize, usize)> {
        self.presentation.current_file().map(|_| (self.session.directory.current_index() + 1, self.session.directory.len().max(1)))
    }

    pub fn display_name(&self) -> Option<String> {
        match (self.current_file(), self.current_origin()) {
            (Some(path), _) => Some(path.file_name().unwrap_or_default().to_string_lossy().into_owned()),
            (None, Some(Origin::Clipboard)) => Some("Clipboard".to_owned()),
            (None, _) => None,
        }
    }

    pub fn directory_current(&self) -> Option<&Path> {
        self.session.directory.current()
    }

    pub fn directory_entries(&self) -> &[PathBuf] {
        self.session.directory.entries()
    }

    pub fn directory_index(&self) -> usize {
        self.session.directory.current_index()
    }

    pub fn directory_path(&self) -> &Path {
        self.session.directory.dir()
    }

    pub fn loader_handle(&self) -> Arc<super::cache::Loader> {
        self.session.cache.loader_handle()
    }

    pub fn scan_receiver(&self) -> Option<(crossbeam_channel::Receiver<std::io::Result<Directory>>, u64)> {
        self.session.scan_receiver()
    }

    pub fn scan_generation(&self) -> u64 {
        self.session.scan_generation()
    }

    pub fn inherit_view(&mut self, other: &Viewer) {
        self.view.resample = other.view.resample;
        self.view.scale_factor = other.view.scale_factor;
        self.view.viewport = other.view.viewport;
        self.sync_render_config();
    }

    pub fn flush_display_refresh(&mut self) {
        if !self.display_refresh_pending {
            return;
        }
        self.display_refresh_pending = false;
        self.session.refresh_displays();
    }

    fn sync_render_config(&mut self) {
        let config: RenderConfig = self.view.render_config();
        self.session.set_render_config(config);
    }

    pub fn set_viewport(&mut self, width: f32, height: f32) -> bool {
        let changed = (self.view.viewport.0 - width).abs() >= f32::EPSILON || (self.view.viewport.1 - height).abs() >= f32::EPSILON;
        self.view.viewport = (width, height);
        if !changed {
            return false;
        }
        self.sync_render_config();
        if self.presentation.has_current() {
            self.apply_current_fit();
            let intrinsic = self.presentation.current_intrinsic();
            self.view.clamp_view(intrinsic);
        }
        self.display_refresh_pending = true;
        true
    }

    pub fn set_scale_factor(&mut self, scale_factor: f32) -> bool {
        if (scale_factor - self.view.scale_factor).abs() < f32::EPSILON {
            return false;
        }
        self.view.scale_factor = scale_factor;
        self.sync_render_config();
        if self.presentation.has_current() {
            self.apply_current_fit();
        }
        self.display_refresh_pending = true;
        true
    }

    pub fn open(&mut self, path: &Path) {
        self.presentation.clear_current();
        self.playback.forget_paused();
        self.directory_watch = None;
        if let Some(target) = self.session.begin_scan(path) {
            self.show(&target);
        }
    }

    pub fn select_path(&mut self, path: &Path) -> bool {
        if !self.session.directory.jump_to(path) {
            return false;
        }
        self.session.set_pending(None);
        self.show(path);
        true
    }

    pub fn pending_file(&self) -> Option<&Path> {
        self.session.pending()
    }

    pub fn preview_thumbnail(&mut self, path: &Path, display: Arc<Display>, origin: Origin) {
        let source = display.source;
        if !self.presentation.present_preview(path, display, source, origin, &self.view) {
            return;
        }
        self.playback.reset();
        self.session.set_status(None);
        self.apply_current_fit();
    }

    pub fn wait_for_scan(&mut self) {
        self.adopt_scan(true);
    }

    pub fn apply_scan(&mut self, generation: u64, result: std::io::Result<Directory>) -> bool {
        if !self.session.discard_scan(generation) {
            return false;
        }
        self.adopt_scan_result(result)
    }

    fn adopt_scan(&mut self, blocking: bool) -> bool {
        let Some(result) = self.session.take_scan(blocking) else {
            return false;
        };
        self.adopt_scan_result(result)
    }

    fn adopt_scan_result(&mut self, result: std::io::Result<Directory>) -> bool {
        let current = self.presentation.current_file().map(Path::to_path_buf);
        let Some(outcome) = self.session.adopt_scan(result, current.as_deref()) else {
            return true;
        };
        if let Some(path) = outcome.realigned {
            self.show(&path);
        } else if !self.resolve_pending()
            && !self.presentation.has_current()
            && let Some(first) = outcome.first
        {
            self.show(&first);
        }
        self.session.prefetch();
        self.directory_watch = None;
        true
    }

    fn available(&self, path: &Path) -> bool {
        self.session.is_cached(path)
    }

    fn apply_current_fit(&mut self) {
        let intrinsic = self.presentation.current_intrinsic();
        let original = self.presentation.original_zoom(&self.view);
        self.view.apply_fit(intrinsic, original);
    }

    pub fn toggle_play(&mut self) {
        let path = self.presentation.current_file().map(Path::to_path_buf);
        self.playback.toggle_play_for(path.as_deref());
    }

    pub fn navigate(&mut self, nav: Navigation) {
        let Some(path) = self.session.navigate(nav) else {
            return;
        };
        self.show(&path);
    }

    pub fn jump_random(&mut self) {
        let Some(path) = self.session.jump_random() else {
            return;
        };
        self.show(&path);
    }

    fn show(&mut self, path: &Path) {
        self.session.focus();
        if self.available(path) {
            self.session.set_pending(None);
            self.make_current(path);
        } else {
            self.session.request(path);
        }
        self.session.prefetch();
    }

    fn make_current(&mut self, path: &Path) -> bool {
        let old_preview = self.presentation.current_path() == Some(path) && self.presentation.current_is_preview();
        let old_intrinsic = self.presentation.current_intrinsic();
        let old_fit = self.view.transform.fit;
        let old_zoom = self.view.transform.zoom;
        let old_offset = self.view.transform.offset;
        let entry = self.session.cached(path);
        if !self.presentation.present(path, entry.as_ref(), Origin::File, &self.view) {
            return false;
        }
        self.playback.reset();
        self.session.set_status(None);
        if old_preview && old_intrinsic.0 > 0.0 {
            let new_intrinsic = self.presentation.current_intrinsic();
            if new_intrinsic.0 > 0.0 {
                let ratio = new_intrinsic.0 / old_intrinsic.0;
                self.view.transform.fit = old_fit;
                self.view.transform.zoom = old_zoom / ratio;
                self.view.transform.offset = old_offset;
                self.view.transform.clamp_offset(new_intrinsic, self.view.viewport);
            }
            if !self.presentation.is_renderable() {
                self.presentation.mark_current_preview();
            }
        } else {
            self.apply_current_fit();
        }
        self.playback.restore_for(path);
        self.session.cache.request(path);
        true
    }

    fn refresh_current_display(&mut self) -> bool {
        let Some(path) = self.presentation.current_path().map(Path::to_path_buf) else {
            return false;
        };
        let render = self.view.render_config();
        let Some(entry) = self.session.cached(&path) else {
            return false;
        };
        let Some(cached) = entry.display.as_ref().filter(|cached| cached.render == render).cloned() else {
            return false;
        };
        let old_intrinsic = self.presentation.current_intrinsic();
        let old_preview = self.presentation.current_is_preview();
        let old_fit = self.view.transform.fit;
        let old_zoom = self.view.transform.zoom;
        let old_offset = self.view.transform.offset;
        let dpr = self.view.dpr();
        if !self.presentation.adopt_entry(entry.output, cached.display, render, dpr) {
            return false;
        }
        let new_intrinsic = self.presentation.current_intrinsic();
        if old_fit == FitMode::Free || old_preview {
            let ratio = if old_intrinsic.0 > 0.0 && new_intrinsic.0 > 0.0 { new_intrinsic.0 / old_intrinsic.0 } else { 1.0 };
            self.view.transform.fit = old_fit;
            self.view.transform.zoom = old_zoom / ratio;
            self.view.transform.offset = old_offset;
            self.view.transform.clamp_offset(new_intrinsic, self.view.viewport);
        } else {
            self.view.transform.fit = old_fit;
            self.apply_current_fit();
        }
        true
    }

    pub fn settle(&mut self) {
        self.flush_display_refresh();
        self.wait_for_scan();
        loop {
            let waiting_display = self.presentation.current_path().is_some_and(|path| self.session.needs_display(path));
            if self.session.pending().is_none() && !waiting_display {
                break;
            }
            let Some(outcome) = self.session.drain_one_blocking() else {
                break;
            };
            self.apply_outcome(outcome);
        }
    }

    fn resolve_pending(&mut self) -> bool {
        let Some(pending) = self.session.pending().map(Path::to_path_buf) else {
            return false;
        };
        if self.session.directory.current().is_none_or(|c| c != pending) {
            self.session.set_pending(None);
            return false;
        }
        if self.available(&pending) {
            self.session.set_pending(None);
            self.make_current(&pending);
            return true;
        }
        false
    }

    pub fn set_antialias(&mut self, antialias: bool) {
        let resample = super::geometry::Resample::from_antialias(antialias);
        if resample == self.view.resample {
            return;
        }
        self.view.resample = resample;
        self.sync_render_config();
        self.presentation.drop_magnification();
        if self.presentation.has_current() {
            self.display_refresh_pending = false;
            self.session.refresh_displays();
        }
    }

    pub fn show_memory(&mut self, image: DecodedImage, origin: Origin) {
        let path = match &origin {
            Origin::Clipboard => PathBuf::from("(clipboard)"),
            Origin::File => PathBuf::from("(memory)"),
        };
        let output = Arc::new(super::decode::DecodeOutput::full(super::decode::Decoded::Still(image), Orientation::Normal, false));
        self.session.set_pending(None);
        self.session.cache.insert_memory(path.clone(), output);
        let entry = self.session.cached(&path);
        self.presentation.present(&path, entry.as_ref(), origin, &self.view);
        self.playback.reset();
        self.session.set_status(None);
        self.view.transform.fit = FitMode::Fit;
        self.apply_current_fit();
    }

    pub fn original_zoom(&self) -> f32 {
        self.presentation.original_zoom(&self.view)
    }

    pub fn source_zoom(&self) -> f32 {
        self.view.transform.zoom / self.original_zoom()
    }

    pub fn set_fit(&mut self, fit: FitMode) {
        let intrinsic = self.presentation.current_intrinsic();
        let original = self.presentation.original_zoom(&self.view);
        self.view.set_fit(fit, intrinsic, original);
    }

    fn tick_playback(&mut self, now: Instant) -> bool {
        let mut redraw = false;
        if let Some(output) = self.presentation.current_output()
            && self.playback.advance(&output.decoded, now)
        {
            redraw = true;
        }
        if self.playback.present_due(now) {
            match self.playback.state {
                PlaybackState::PresentRandom => self.jump_random(),
                _ => self.navigate(Navigation::Next),
            }
            redraw = true;
        }
        redraw
    }

    pub fn tick(&mut self, now: Instant) -> bool {
        let mut redraw = self.resolve_pending();
        redraw |= self.refresh_current_display();
        redraw |= self.tick_playback(now);
        redraw
    }

    pub fn apply_load(&mut self, result: LoadResult) -> bool {
        let outcome = self.session.absorb_load(result);
        self.apply_outcome(outcome)
    }

    fn apply_outcome(&mut self, outcome: LoadOutcome) -> bool {
        match outcome {
            LoadOutcome::Loaded(path, Ok(())) => {
                let mut redraw = self.resolve_pending();
                if self.presentation.current_path() == Some(path.as_path()) {
                    self.session.cache.request(&path);
                    redraw |= self.refresh_current_display();
                }
                redraw
            }
            LoadOutcome::Loaded(path, Err(error)) => {
                if self.session.pending() == Some(path.as_path()) {
                    self.session.set_pending(None);
                    self.presentation.clear_current();
                    self.session.set_status(Some(ViewerStatus::LoadFailed { path: path.clone(), error: error.to_string() }));
                    true
                } else {
                    false
                }
            }
            LoadOutcome::Display(path) => {
                if self.presentation.current_path() == Some(path.as_path()) {
                    self.refresh_current_display()
                } else {
                    false
                }
            }
            LoadOutcome::Detail(path, request, Some(display)) => {
                if self.presentation.current_path() == Some(path.as_path()) {
                    self.presentation.apply_detail(&path, request, display)
                } else {
                    false
                }
            }
            LoadOutcome::Detail(path, request, None) => {
                if self.presentation.current_path() == Some(path.as_path()) {
                    self.presentation.clear_detail_pending(&path, request);
                }
                false
            }
            LoadOutcome::Ignored => false,
        }
    }

    pub fn next_time_based_delay(&self) -> Option<std::time::Duration> {
        if matches!(self.playback.state, PlaybackState::Present | PlaybackState::PresentRandom) {
            return Some(self.playback.present_interval());
        }
        if self.presentation.is_animated() && self.playback.state == PlaybackState::Playing {
            return Some(
                self.presentation.current_output().map(|output| self.playback.next_frame_delay(&output.decoded)).unwrap_or(FRAME_RETRY),
            );
        }
        None
    }

    pub fn reload_if_source_changed(&mut self) -> bool {
        let Some(path) = self.presentation.current_file().map(Path::to_path_buf) else {
            self.watch = None;
            return false;
        };
        if self.session.pending().is_some() || self.session.directory.current() != Some(&path) {
            return false;
        }
        let now = FileStamp::of(&path);
        if self.watch.as_ref().is_none_or(|watch| watch.path != path) {
            let seen = self.session.cache.get(&path).and_then(|c| c.stamp).or(now);
            self.watch = Some(SourceWatch { path: path.clone(), seen, candidate: None });
        }
        let Some(watch) = self.watch.as_mut() else {
            return false;
        };
        if now.is_none() || now == watch.seen {
            watch.candidate = None;
            return false;
        }
        if watch.candidate != now {
            watch.candidate = now;
            return false;
        }
        watch.seen = now;
        watch.candidate = None;
        self.session.forget(&path);
        self.session.request(&path);
        true
    }

    pub fn file_removed(&mut self, path: &Path) {
        self.session.forget(path);
        match self.session.refresh_directory() {
            Ok(Some(next)) => self.show(&next),
            Ok(None) | Err(_) => self.presentation.clear_current(),
        }
    }

    pub fn reload_if_directory_changed(&mut self) -> bool {
        let dir = self.session.directory.dir().to_path_buf();
        if dir.as_os_str().is_empty() {
            self.directory_watch = None;
            return false;
        }
        let modified = std::fs::metadata(&dir).ok().and_then(|meta| meta.modified().ok());
        match self.directory_watch.as_mut() {
            Some(watch) if watch.path == dir => {
                if watch.modified == modified {
                    return false;
                }
                watch.modified = modified;
            }
            _ => {
                self.directory_watch = Some(DirectoryWatch { path: dir, modified });
                return false;
            }
        }
        let current = self.presentation.current_file().map(Path::to_path_buf);
        match self.session.refresh_directory() {
            Ok(next) => {
                if current.is_some() && self.session.directory.current().is_none_or(|entry| Some(entry) != current.as_deref()) {
                    match next {
                        Some(next) => self.show(&next),
                        None => self.presentation.clear_current(),
                    }
                }
            }
            Err(error) => {
                self.session.clear_directory();
                if let Some(path) = current.as_deref() {
                    self.session.forget(path);
                }
                self.presentation.clear_current();
                self.session.set_status(Some(ViewerStatus::DirectoryReadFailed(error.to_string())));
            }
        }
        true
    }

    pub fn content_key(&self) -> Option<(usize, usize)> {
        let output = self.presentation.current_output()?;
        Some((Arc::as_ptr(&output) as usize, self.playback.frame_index()))
    }

    pub fn sample_at(&mut self, local: (f32, f32)) -> Option<(u32, u32, RgbaColor)> {
        let intrinsic = self.presentation.current_intrinsic();
        if intrinsic.0 <= 0.0 || intrinsic.1 <= 0.0 {
            return None;
        }
        let (nx, ny) = self.view.transform.normalized_point(intrinsic, self.view.viewport, local)?;
        let (sw, sh) = self.presentation.current_source_size();
        if sw == 0 || sh == 0 {
            return None;
        }
        let px = ((nx * sw as f32).floor() as u32).min(sw - 1);
        let py = ((ny * sh as f32).floor() as u32).min(sh - 1);
        let color = self.presentation.sample_color(px, py, self.playback.frame_index())?;
        Some((px, py, color))
    }

    pub fn loupe_at(&mut self, center: (u32, u32), cells: u32, out_px: u32) -> Option<Arc<Display>> {
        self.presentation.loupe(center, cells, out_px, self.playback.frame_index())
    }

    pub fn current_oriented_image(&self) -> Option<DecodedImage> {
        self.presentation.current_oriented_image(self.playback.frame_index())
    }
}
