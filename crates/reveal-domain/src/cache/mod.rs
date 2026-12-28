mod manager;
mod store;
mod worker;

use std::path::PathBuf;
use std::sync::Arc;

pub use manager::ImageCache;
pub use store::{CacheStore, NavigationDirection};
pub use worker::{Loader, Priority, RequestId};

use super::decode::{DecodeError, DecodeOutput, Decoded};
use super::geometry::RenderConfig;
use super::image_ops::Display;
use super::tiles::TileRequest;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestKind {
    Explicit,
    Prefetch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskKind {
    Decode,
    Display,
    Detail,
    Demote,
}

#[derive(Debug, Clone)]
pub struct DisplayCache {
    pub display: Arc<Display>,
    pub render: RenderConfig,
}

#[derive(Debug, Clone)]
pub struct CachedImage {
    pub path: PathBuf,
    pub output: Arc<DecodeOutput>,
    pub display: Option<DisplayCache>,
    pub bytes: usize,
    pub stamp: Option<super::directory::FileStamp>,
}

pub enum LoadPayload {
    Image(Box<CachedImage>),
    Display { display: Option<Arc<Display>>, render: RenderConfig },
    Detail { request: TileRequest, display: Option<Arc<Display>> },
    Demoted { display: Arc<Display>, output: Arc<DecodeOutput> },
}

pub struct LoadResult {
    pub id: RequestId,
    pub index: usize,
    pub path: PathBuf,
    pub kind: TaskKind,
    pub render: RenderConfig,
    pub outcome: Result<LoadPayload, DecodeError>,
}

pub enum LoadOutcome {
    Loaded(PathBuf, Result<(), DecodeError>),
    Display(PathBuf),
    Detail(PathBuf, TileRequest, Option<Arc<Display>>),
    Ignored,
}

pub const DEFAULT_CAPACITY_BYTES: usize = 512 * 1024 * 1024;

pub(super) fn window_distance(index: usize, current: usize, length: usize) -> usize {
    let diff = index.abs_diff(current);
    if length == 0 { diff } else { diff.min(length - diff) }
}

pub fn display_bytes(display: &Display) -> usize {
    (display.width as usize).saturating_mul(display.height as usize).saturating_mul(4)
}

pub fn measure(output: &DecodeOutput, display: Option<&Display>) -> usize {
    let decoded = match &output.decoded {
        Decoded::Still(img) => img.pixels.len(),
        Decoded::Animation(frames) => frames.iter().map(|f| f.image.pixels.len()).sum(),
    };
    let display = display.map_or(0, display_bytes);
    decoded.saturating_add(display)
}
