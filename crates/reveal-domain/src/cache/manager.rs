use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::super::decode::{Decoded, DecoderSet};
use super::super::directory::Directory;
use super::super::geometry::RenderConfig;
use super::super::tiles::TileRequest;
use super::{
    CacheStore, CachedImage, DEFAULT_CAPACITY_BYTES, DisplayCache, LoadOutcome, LoadPayload, Loader, Priority, RequestId, TaskKind,
};

pub const PREFETCH_RADIUS: isize = 3;

struct Inflight {
    path: PathBuf,
    id: RequestId,
    kind: TaskKind,
    index: usize,
    bytes: usize,
}

pub struct ImageCache {
    store: CacheStore,
    loader: Arc<Loader>,
    inflight: Vec<Inflight>,
    display_requests: HashMap<PathBuf, RequestId>,
    detail_requests: HashMap<PathBuf, (RequestId, TileRequest)>,
    render: RenderConfig,
    current: usize,
    last_index: Option<usize>,
    length: usize,
}

impl ImageCache {
    pub fn new(capacity_bytes: usize, threads: usize, decoders: Arc<DecoderSet>) -> Self {
        let render = RenderConfig::default();
        Self {
            store: CacheStore::new(capacity_bytes),
            loader: Arc::new(Loader::new(threads, decoders, render)),
            inflight: Vec::new(),
            display_requests: HashMap::new(),
            detail_requests: HashMap::new(),
            render,
            current: 0,
            last_index: None,
            length: 0,
        }
    }

    pub fn default(decoders: Arc<DecoderSet>) -> Self {
        Self::new(DEFAULT_CAPACITY_BYTES, default_threads(), decoders)
    }

    pub fn set_render_config(&mut self, render: RenderConfig) {
        if self.render == render {
            return;
        }
        self.render = render;
        self.loader.set_render(render);
        let display_ids: Vec<RequestId> =
            self.inflight.iter().filter(|entry| entry.kind == TaskKind::Display).map(|entry| entry.id).collect();
        for id in display_ids {
            self.loader.cancel(id);
        }
        self.inflight.retain(|entry| entry.kind != TaskKind::Display);
        self.display_requests.clear();
    }

    pub fn render_config(&self) -> RenderConfig {
        self.render
    }

    pub fn loader_handle(&self) -> Arc<Loader> {
        Arc::clone(&self.loader)
    }

    pub fn insert_memory(&mut self, path: PathBuf, output: Arc<super::super::decode::DecodeOutput>) {
        let image = CachedImage { path: path.clone(), output, display: None, bytes: 0, stamp: None };
        let bytes = super::measure(&image.output, None);
        let image = CachedImage { bytes, ..image };
        self.store.insert(image, self.current, self.current);
        self.request_display_path(&path);
    }

    pub fn get(&self, path: &Path) -> Option<&CachedImage> {
        self.store.get(path)
    }

    pub fn contains(&self, path: &Path) -> bool {
        self.store.contains(path)
    }

    pub fn needs_display(&self, path: &Path) -> bool {
        let Some(entry) = self.store.get(path) else {
            return false;
        };
        matches!(entry.output.decoded, Decoded::Still(_)) && entry.display.as_ref().is_none_or(|cached| cached.render != self.render)
    }

    pub fn request(&mut self, path: &Path) {
        if self.store.contains(path) {
            if self.needs_display(path) {
                self.request_display_path(path);
            }
            return;
        }
        if let Some(existing) = self.inflight.iter().find(|entry| entry.path == path && entry.kind == TaskKind::Decode) {
            let id = existing.id;
            self.loader.promote(id);
            return;
        }
        self.request_new(path, self.current, true);
    }

    fn request_display_path(&mut self, path: &Path) {
        let Some(entry) = self.store.get(path) else {
            return;
        };
        if !matches!(entry.output.decoded, Decoded::Still(_)) {
            return;
        }
        if entry.display.as_ref().is_some_and(|cached| cached.render == self.render) {
            return;
        }
        if self.display_requests.contains_key(path) {
            return;
        }
        if self.inflight.iter().any(|entry| entry.path == path && entry.kind == TaskKind::Decode) {
            return;
        }
        let index = self.store.index_of(path).unwrap_or(self.current);
        let output = entry.output.clone();
        let id = self.loader.request_display(path.to_path_buf(), index, output, self.render);
        self.inflight.push(Inflight { path: path.to_path_buf(), id, kind: TaskKind::Display, index, bytes: 0 });
        self.display_requests.insert(path.to_path_buf(), id);
    }

    pub fn request_detail(&mut self, path: &Path, request: TileRequest) {
        let Some(entry) = self.store.get(path) else {
            return;
        };
        let Some(tiled) = entry.output.tiled.clone() else {
            return;
        };
        if let Some((id, existing)) = self.detail_requests.get(path) {
            if *existing == request {
                return;
            }
            let old = *id;
            self.loader.cancel(old);
            self.inflight.retain(|entry| entry.id != old);
        }
        let index = self.store.index_of(path).unwrap_or(self.current);
        let id = self.loader.request_detail(path.to_path_buf(), index, tiled, request);
        self.inflight.push(Inflight { path: path.to_path_buf(), id, kind: TaskKind::Detail, index, bytes: 0 });
        self.detail_requests.insert(path.to_path_buf(), (id, request));
    }

    fn request_new_decoded(&mut self, path: &Path, index: usize) {
        if self.inflight.iter().any(|entry| entry.path == path) {
            return;
        }
        let estimated = estimate_decoded_bytes(path).unwrap_or(0);
        let id = self.loader.request_decode(path.to_path_buf(), index, self.render, Priority::Explicit);
        self.inflight.push(Inflight { path: path.to_path_buf(), id, kind: TaskKind::Decode, index, bytes: estimated });
    }

    fn request_new(&mut self, path: &Path, index: usize, explicit: bool) {
        if self.store.contains(path) || self.inflight.iter().any(|entry| entry.path == path) {
            return;
        }
        let estimated = estimate_decoded_bytes(path).or_else(|| std::fs::metadata(path).ok().map(|meta| meta.len() as usize)).unwrap_or(0);
        if !explicit {
            let inflight: usize = self.inflight.iter().filter(|entry| entry.kind == TaskKind::Decode).map(|entry| entry.bytes).sum();
            let remaining = self.store.capacity_bytes().saturating_sub(self.store.used_bytes()).saturating_sub(inflight);
            if estimated > remaining {
                return;
            }
        }
        let priority = if explicit { Priority::Explicit } else { Priority::Prefetch };
        let id = self.loader.request_decode(path.to_path_buf(), index, self.render, priority);
        self.inflight.push(Inflight { path: path.to_path_buf(), id, kind: TaskKind::Decode, index, bytes: estimated });
    }

    pub fn prefetch_neighbours(&mut self, dir: &Directory) {
        self.prefetch_around(dir, PREFETCH_RADIUS);
    }

    pub fn prefetch_around(&mut self, dir: &Directory, radius: isize) {
        let current_index = dir.current_index();
        let mut seen: Vec<usize> = Vec::new();
        for step in 1..=radius.max(0) {
            for offset in [step, -step] {
                let Some(index) = dir.offset_index(offset) else {
                    continue;
                };
                if index == current_index || seen.contains(&index) {
                    continue;
                }
                seen.push(index);
                let Some(path) = dir.path_at(index) else {
                    continue;
                };
                let path = path.to_path_buf();
                if self.store.contains(&path) {
                    if self.needs_display(&path) {
                        self.request_display_path(&path);
                    }
                } else if index.abs_diff(current_index) <= PREFETCH_RADIUS.max(0) as usize {
                    self.request_new(&path, index, false);
                }
            }
        }
    }

    fn set_current_index(&mut self, index: usize) {
        self.current = index;
        let direction = super::store::NavigationDirection::from_transition(self.last_index, index, self.length);
        self.last_index = Some(index);
        self.store.set_direction(direction);
        self.loader.set_current_index(index);
    }

    pub fn cancel_outside_window(&mut self) {
        let index = self.current;
        let radius = PREFETCH_RADIUS.max(0) as usize;
        let far_ids: Vec<RequestId> =
            self.inflight.iter().filter(|entry| entry.index.abs_diff(index) > radius).map(|entry| entry.id).collect();
        for id in &far_ids {
            self.loader.cancel(*id);
        }
        let far_set: HashSet<RequestId> = far_ids.iter().copied().collect();
        self.inflight.retain(|entry| !far_set.contains(&entry.id));
        self.display_requests.retain(|_, id| !far_set.contains(id));
        self.detail_requests.retain(|_, (id, _)| !far_set.contains(id));
        let dropped: HashSet<RequestId> = self.loader.cancel_far_from(index, radius).into_iter().collect();
        if !dropped.is_empty() {
            self.inflight.retain(|entry| !dropped.contains(&entry.id));
            self.display_requests.retain(|_, id| !dropped.contains(id));
            self.detail_requests.retain(|_, (id, _)| !dropped.contains(id));
        }
    }

    pub fn focus(&mut self, dir: &Directory) {
        self.sync_to_directory(dir);
        let index = dir.current_index();
        self.set_current_index(index);
        self.cancel_outside_window();
        if let Some(path) = dir.current().map(Path::to_path_buf)
            && self.needs_display(&path)
        {
            self.request_display_path(&path);
        }
    }

    pub fn refresh_displays(&mut self, dir: &Directory) {
        self.focus(dir);
        self.prefetch_neighbours(dir);
    }

    pub fn cancel_all_inflight(&mut self) {
        self.loader.cancel_everything();
        self.inflight.clear();
        self.display_requests.clear();
        self.detail_requests.clear();
    }

    pub fn absorb(&mut self, result: super::LoadResult) -> LoadOutcome {
        let id = result.id;
        self.inflight.retain(|entry| entry.id != id);
        if result.kind == TaskKind::Display && self.display_requests.get(&result.path) == Some(&id) {
            self.display_requests.remove(&result.path);
        }
        if result.kind == TaskKind::Detail && self.detail_requests.get(&result.path).is_some_and(|(request_id, _)| *request_id == id) {
            self.detail_requests.remove(&result.path);
        }
        match result.outcome {
            Ok(LoadPayload::Image(mut image)) => {
                let path = image.path.clone();
                let stale = result.render != self.render;
                if stale {
                    image.display = None;
                }
                if stale && image.output.resolution_dependent {
                    self.store.remove(&path);
                    self.request_new_decoded(&path, result.index);
                    return LoadOutcome::Loaded(path, Ok(()));
                }
                self.store.insert(*image, result.index, self.current);
                if self.needs_display(&path) {
                    self.request_display_path(&path);
                }
                LoadOutcome::Loaded(path, Ok(()))
            }
            Ok(LoadPayload::Display { display, render }) => {
                if render != self.render {
                    return LoadOutcome::Ignored;
                }
                let Some(display) = display else {
                    return LoadOutcome::Ignored;
                };
                if self.store.set_display(&result.path, DisplayCache { display, render }) {
                    LoadOutcome::Display(result.path)
                } else {
                    LoadOutcome::Ignored
                }
            }
            Ok(LoadPayload::Detail { request, display }) => LoadOutcome::Detail(result.path, request, display),
            Err(e) => {
                if result.kind == TaskKind::Decode {
                    LoadOutcome::Loaded(result.path, Err(e))
                } else {
                    log::warn!("display rebuild failed: {e}");
                    LoadOutcome::Ignored
                }
            }
        }
    }

    pub fn drain_one(&mut self) -> Option<LoadOutcome> {
        if self.inflight.is_empty() {
            return None;
        }
        let result = self.loader.recv()?;
        Some(self.absorb(result))
    }

    pub fn sync_to_directory(&mut self, dir: &Directory) {
        self.length = dir.len();
        self.store.reindex(|p| dir.index_of_path(p));
    }

    pub fn forget(&mut self, path: &Path) {
        if let Some(id) = self.display_requests.remove(path) {
            self.loader.cancel(id);
            self.inflight.retain(|entry| entry.id != id);
        }
        if let Some((id, _)) = self.detail_requests.remove(path) {
            self.loader.cancel(id);
            self.inflight.retain(|entry| entry.id != id);
        }
        self.store.remove(path);
    }
}

fn estimate_decoded_bytes(path: &Path) -> Option<usize> {
    super::super::decode::probe_dimensions(path).map(|(width, height)| (width as usize).saturating_mul(height as usize).saturating_mul(4))
}

pub fn default_threads() -> usize {
    std::thread::available_parallelism().map_or(1, |n| (n.get() / 2).clamp(2, 4))
}
