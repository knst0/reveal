use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use std::sync::Arc;

use super::super::decode::DecodeOutput;
use super::super::image_ops::Display;
use super::{CachedImage, DisplayCache, display_bytes, measure};

const FULL_RETENTION_BYTES: usize = 128 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NavigationDirection {
    Forward,
    Backward,
    #[default]
    Unknown,
}

impl NavigationDirection {
    pub fn from_transition(previous: Option<usize>, current: usize, length: usize) -> Self {
        let Some(prev) = previous else {
            return Self::Unknown;
        };
        if length > 1 && prev == length - 1 && current == 0 {
            return Self::Forward;
        }
        if length > 1 && prev == 0 && current == length - 1 {
            return Self::Backward;
        }
        match prev.cmp(&current) {
            Ordering::Less => Self::Forward,
            Ordering::Greater => Self::Backward,
            Ordering::Equal => Self::Unknown,
        }
    }
}

const AHEAD_BASE: i64 = 1 << 40;

fn keep_cost(index: usize, current: usize, direction: NavigationDirection) -> i64 {
    let d = index as i64 - current as i64;
    match direction {
        NavigationDirection::Forward => {
            if d < 0 {
                d
            } else {
                AHEAD_BASE - d
            }
        }
        NavigationDirection::Backward => {
            if d > 0 {
                -d
            } else {
                AHEAD_BASE + d
            }
        }
        NavigationDirection::Unknown => -d.abs(),
    }
}

#[derive(Debug)]
pub struct CacheStore {
    capacity_bytes: usize,
    used_bytes: usize,
    direction: NavigationDirection,
    entries: HashMap<PathBuf, Entry>,
    pending_demotes: HashSet<PathBuf>,
}

pub struct DemoteJob {
    pub path: PathBuf,
    pub index: usize,
    pub display: Arc<Display>,
}

#[derive(Debug)]
struct Entry {
    image: CachedImage,
    index: usize,
}

impl CacheStore {
    pub fn new(capacity_bytes: usize) -> Self {
        Self {
            capacity_bytes,
            used_bytes: 0,
            direction: NavigationDirection::Unknown,
            entries: HashMap::new(),
            pending_demotes: HashSet::new(),
        }
    }

    pub fn set_direction(&mut self, direction: NavigationDirection) {
        self.direction = direction;
    }

    pub fn used_bytes(&self) -> usize {
        self.used_bytes
    }

    pub fn capacity_bytes(&self) -> usize {
        self.capacity_bytes
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn contains(&self, path: &Path) -> bool {
        self.entries.contains_key(path)
    }

    pub fn get(&self, path: &Path) -> Option<&CachedImage> {
        self.entries.get(path).map(|e| &e.image)
    }

    pub fn index_of(&self, path: &Path) -> Option<usize> {
        self.entries.get(path).map(|e| e.index)
    }

    pub fn displays(&self) -> Vec<(usize, Arc<Display>)> {
        self.entries
            .values()
            .filter_map(|entry| entry.image.display.as_ref().map(|cached| (entry.index, Arc::clone(&cached.display))))
            .collect()
    }

    pub fn insert(&mut self, image: CachedImage, index: usize, current_index: usize) {
        if let Some(previous) = self.entries.remove(&image.path) {
            self.used_bytes = self.used_bytes.saturating_sub(previous.image.bytes);
        }
        self.used_bytes = self.used_bytes.saturating_add(image.bytes);
        self.entries.insert(image.path.clone(), Entry { image, index });
        self.evict_to_fit(current_index);
    }

    pub fn set_display(&mut self, path: &Path, display: DisplayCache) -> bool {
        let new_bytes = display_bytes(&display.display);
        let Some(entry) = self.entries.get_mut(path) else {
            return false;
        };
        let old_bytes = entry.image.display.as_ref().map_or(0, |d| display_bytes(&d.display));
        entry.image.display = Some(display);
        entry.image.bytes = entry.image.bytes.saturating_sub(old_bytes).saturating_add(new_bytes);
        self.used_bytes = self.used_bytes.saturating_sub(old_bytes).saturating_add(new_bytes);
        true
    }

    pub fn refresh_bytes(&mut self, path: &Path) -> bool {
        let Some(entry) = self.entries.get_mut(path) else {
            return false;
        };
        let previous = entry.image.bytes;
        let next = measure(&entry.image.output, entry.image.display.as_ref().map(|d| d.display.as_ref()));
        entry.image.bytes = next;
        self.used_bytes = self.used_bytes.saturating_sub(previous).saturating_add(next);
        true
    }

    pub fn remove(&mut self, path: &Path) {
        self.pending_demotes.remove(path);
        if let Some(entry) = self.entries.remove(path) {
            self.used_bytes = self.used_bytes.saturating_sub(entry.image.bytes);
        }
    }

    pub fn clear_pending_demotes(&mut self) {
        self.pending_demotes.clear();
    }

    pub fn next_demote(&mut self, current_index: usize) -> Option<DemoteJob> {
        if self.full_bytes() <= FULL_RETENTION_BYTES {
            return None;
        }
        let candidate = self
            .entries
            .iter()
            .filter(|(path, entry)| {
                entry.index != current_index
                    && !entry.image.output.is_preview
                    && entry.image.display.is_some()
                    && !self.pending_demotes.contains(*path)
            })
            .min_by_key(|(_, entry)| keep_cost(entry.index, current_index, self.direction))
            .and_then(|(path, entry)| {
                let display = entry.image.display.as_ref()?;
                Some((path.clone(), entry.index, Arc::clone(&display.display)))
            });
        let (path, index, display) = candidate?;
        self.pending_demotes.insert(path.clone());
        Some(DemoteJob { path, index, display })
    }

    pub fn apply_demote(&mut self, path: &Path, display: &Arc<Display>, output: Arc<DecodeOutput>, current_index: usize) -> bool {
        self.pending_demotes.remove(path);
        let Some(entry) = self.entries.get_mut(path) else {
            return false;
        };
        if entry.index == current_index || entry.image.output.is_preview {
            return false;
        }
        let Some(cached) = entry.image.display.as_ref() else {
            return false;
        };
        if !Arc::ptr_eq(&cached.display, display) {
            return false;
        }
        let previous = entry.image.bytes;
        let next = measure(&output, Some(display.as_ref()));
        entry.image.output = output;
        entry.image.bytes = next;
        self.used_bytes = self.used_bytes.saturating_sub(previous).saturating_add(next);
        true
    }

    pub fn reindex(&mut self, index_of: impl Fn(&Path) -> Option<usize>) {
        let stale: Vec<PathBuf> = self.entries.keys().filter(|p| index_of(p).is_none()).cloned().collect();
        for path in stale {
            self.remove(&path);
        }
        self.pending_demotes.retain(|path| self.entries.contains_key(path));
        for entry in self.entries.values_mut() {
            if let Some(index) = index_of(&entry.image.path) {
                entry.index = index;
            }
        }
    }

    pub fn evict_to_fit(&mut self, current_index: usize) {
        if self.full_bytes() > FULL_RETENTION_BYTES {
            return;
        }
        loop {
            if self.used_bytes <= self.capacity_bytes {
                break;
            }
            let victim = self
                .entries
                .iter()
                .filter(|(path, e)| e.index != current_index && !self.pending_demotes.contains(*path))
                .min_by_key(|(_, e)| keep_cost(e.index, current_index, self.direction))
                .map(|(path, _)| path.clone());
            let Some(path) = victim else {
                break;
            };
            self.remove(&path);
        }
    }

    fn full_bytes(&self) -> usize {
        self.entries.values().filter(|entry| !entry.image.output.is_preview).map(|entry| entry.image.bytes).sum()
    }
}
