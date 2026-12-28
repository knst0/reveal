use std::cmp::Ordering;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use std::sync::Arc;

use super::super::decode::{DecodeOutput, DecodedImage, Orientation};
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
}

#[derive(Debug)]
struct Entry {
    image: CachedImage,
    index: usize,
}

impl CacheStore {
    pub fn new(capacity_bytes: usize) -> Self {
        Self { capacity_bytes, used_bytes: 0, direction: NavigationDirection::Unknown, entries: HashMap::new() }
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
        if let Some(entry) = self.entries.remove(path) {
            self.used_bytes = self.used_bytes.saturating_sub(entry.image.bytes);
        }
    }

    pub fn reindex(&mut self, index_of: impl Fn(&Path) -> Option<usize>) {
        let stale: Vec<PathBuf> = self.entries.keys().filter(|p| index_of(p).is_none()).cloned().collect();
        for path in stale {
            self.remove(&path);
        }
        for entry in self.entries.values_mut() {
            if let Some(index) = index_of(&entry.image.path) {
                entry.index = index;
            }
        }
    }

    fn evict_to_fit(&mut self, current_index: usize) {
        loop {
            let over_capacity = self.used_bytes > self.capacity_bytes;
            let over_full = self.full_bytes() > FULL_RETENTION_BYTES;
            if !over_capacity && !over_full {
                break;
            }
            let demote = self
                .entries
                .iter()
                .filter(|(_, e)| e.index != current_index && !e.image.output.is_preview && e.image.display.is_some())
                .min_by_key(|(_, e)| keep_cost(e.index, current_index, self.direction))
                .map(|(path, _)| path.clone());
            if let Some(path) = demote
                && self.demote(&path)
            {
                continue;
            }
            if !over_capacity {
                break;
            }
            let victim = self
                .entries
                .iter()
                .filter(|(_, e)| e.index != current_index)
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

    fn demote(&mut self, path: &Path) -> bool {
        let Some(entry) = self.entries.get_mut(path) else {
            return false;
        };
        if entry.image.output.is_preview {
            return false;
        }
        let Some(cached) = entry.image.display.as_ref() else {
            return false;
        };
        let display = &cached.display;
        let width = display.width;
        let height = display.height;
        let Some(pixel_count) = (width as usize).checked_mul(height as usize) else {
            return false;
        };
        let mut rgba = Vec::new();
        if rgba.try_reserve_exact(pixel_count.saturating_mul(4)).is_err() {
            return false;
        }
        rgba.resize(pixel_count.saturating_mul(4), 0);
        for (dst, src) in rgba.as_chunks_mut::<4>().0.iter_mut().zip(display.bgra.as_chunks::<4>().0) {
            *dst = [src[2], src[1], src[0], src[3]];
        }
        let preview = DecodeOutput::preview(DecodedImage::new(rgba, width, height, 4), Orientation::Normal, display.source, None);
        let previous = entry.image.bytes;
        let next = measure(&preview, Some(display));
        entry.image.output = Arc::new(preview);
        entry.image.bytes = next;
        self.used_bytes = self.used_bytes.saturating_sub(previous).saturating_add(next);
        self.entries.contains_key(path)
    }
}
