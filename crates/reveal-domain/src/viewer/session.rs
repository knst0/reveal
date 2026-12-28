use std::path::{Path, PathBuf};
use std::sync::Arc;

use rand::seq::IndexedRandom;

use super::super::cache::{ImageCache, LoadOutcome};
use super::super::decode::DecoderSet;
use super::super::directory::{Directory, Navigation, PendingScan};
use super::super::geometry::RenderConfig;

pub struct ScanOutcome {
    pub realigned: Option<PathBuf>,
    pub first: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ViewerStatus {
    DirectoryReadFailed(String),
    NoSupportedImages(PathBuf),
    LoadFailed { path: PathBuf, error: String },
    NoFileToDelete,
    DeleteFailed(String),
}

pub struct Session {
    pub directory: Directory,
    pub cache: ImageCache,
    status: Option<ViewerStatus>,
    pending: Option<PathBuf>,
    scan_generation: u64,
    scan: Option<PendingScan>,
}

impl Session {
    pub fn new(decoders: Arc<DecoderSet>) -> Self {
        Self {
            directory: Directory::empty(),
            cache: ImageCache::default(decoders),
            status: None,
            pending: None,
            scan_generation: 0,
            scan: None,
        }
    }

    pub fn status(&self) -> Option<&ViewerStatus> {
        self.status.as_ref()
    }

    pub fn set_status(&mut self, status: Option<ViewerStatus>) {
        self.status = status;
    }

    pub fn pending(&self) -> Option<&Path> {
        self.pending.as_deref()
    }

    pub fn set_pending(&mut self, pending: Option<PathBuf>) {
        self.pending = pending;
    }

    pub fn scan_generation(&self) -> u64 {
        self.scan_generation
    }

    pub fn scan_receiver(&self) -> Option<(crossbeam_channel::Receiver<std::io::Result<Directory>>, u64)> {
        self.scan.as_ref().map(|scan| (scan.results(), self.scan_generation))
    }

    pub fn begin_scan(&mut self, path: &Path) -> Option<PathBuf> {
        self.cache.cancel_all_inflight();
        self.pending = None;
        self.status = None;
        self.scan_generation = self.scan_generation.wrapping_add(1);
        let scan = PendingScan::spawn(path);
        let target = scan.target().map(Path::to_path_buf);
        self.directory = match target.as_deref() {
            Some(target) => Directory::single(target),
            None => Directory::empty(),
        };
        self.scan = Some(scan);
        target
    }

    pub fn take_scan(&mut self, blocking: bool) -> Option<std::io::Result<Directory>> {
        let scan = self.scan.as_mut()?;
        let result = if blocking { Some(scan.wait()) } else { scan.take() };
        if result.is_some() {
            self.scan = None;
        }
        result
    }

    pub fn discard_scan(&mut self, generation: u64) -> bool {
        if generation != self.scan_generation {
            return false;
        }
        self.scan = None;
        true
    }

    pub fn request(&mut self, path: &Path) {
        self.pending = Some(path.to_path_buf());
        self.cache.request(path);
    }

    pub fn focus(&mut self) {
        self.cache.focus(&self.directory);
    }

    pub fn prefetch(&mut self) {
        self.cache.prefetch_neighbours(&self.directory);
    }

    pub fn refresh_displays(&mut self) {
        self.cache.refresh_displays(&self.directory);
    }

    pub fn cached(&self, path: &Path) -> Option<super::super::cache::CachedImage> {
        self.cache.get(path).cloned()
    }

    pub fn cached_displays(&self) -> Vec<Arc<super::super::image_ops::Display>> {
        self.cache.cached_displays()
    }

    pub fn is_cached(&self, path: &Path) -> bool {
        self.cache.get(path).is_some()
    }

    pub fn needs_display(&self, path: &Path) -> bool {
        self.cache.needs_display(path)
    }

    pub fn drain_one_blocking(&mut self) -> Option<LoadOutcome> {
        self.cache.drain_one()
    }

    pub fn absorb_load(&mut self, result: super::super::cache::LoadResult) -> LoadOutcome {
        self.cache.absorb(result)
    }

    fn realign_pending(&mut self, scanned: &Directory) -> Option<PathBuf> {
        let pending = self.pending.as_deref()?;
        let scanned_path = scanned.current()?;
        if pending == scanned_path || !super::super::directory::same_file(pending, scanned_path) {
            return None;
        }
        let realigned = scanned_path.to_path_buf();
        if let Some(stale) = self.pending.take() {
            self.cache.forget(&stale);
        }
        Some(realigned)
    }

    pub fn adopt_scan(&mut self, result: std::io::Result<Directory>, current: Option<&Path>) -> Option<ScanOutcome> {
        let has_current = current.is_some();
        let mut scanned = match result {
            Ok(scanned) => scanned,
            Err(e) => {
                if !has_current {
                    self.status = Some(ViewerStatus::DirectoryReadFailed(e.to_string()));
                }
                return None;
            }
        };
        if scanned.is_empty() && !has_current {
            self.status = Some(ViewerStatus::NoSupportedImages(scanned.dir().to_path_buf()));
        }
        let anchor = current.or(self.pending.as_deref()).or_else(|| self.directory.current()).map(Path::to_path_buf);
        if let Some(anchor) = anchor.as_deref() {
            scanned.jump_to(anchor);
        }
        let realigned = self.realign_pending(&scanned);
        self.directory = scanned;
        self.cache.focus(&self.directory);
        let first = self.directory.current().map(Path::to_path_buf);
        Some(ScanOutcome { realigned, first })
    }

    pub fn forget(&mut self, path: &Path) {
        self.cache.forget(path);
    }

    pub fn refresh_directory(&mut self) -> std::io::Result<Option<PathBuf>> {
        self.directory.refresh()?;
        self.cache.sync_to_directory(&self.directory);
        Ok(self.directory.current().map(Path::to_path_buf))
    }

    pub fn clear_directory(&mut self) {
        self.directory.clear();
        self.cache.sync_to_directory(&self.directory);
    }

    pub fn navigate(&mut self, nav: Navigation) -> Option<PathBuf> {
        self.directory.navigate(nav).map(Path::to_path_buf)
    }

    pub fn jump_random(&mut self) -> Option<PathBuf> {
        let mut rng = rand::rng();
        let path = self.directory.entries().choose(&mut rng).cloned()?;
        self.directory.jump_to(&path);
        Some(path)
    }

    pub fn set_render_config(&mut self, config: RenderConfig) {
        self.cache.set_render_config(config);
    }
}
