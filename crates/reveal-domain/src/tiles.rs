use std::collections::HashMap;
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use super::decode::{DecodedImage, Orientation};
use super::geometry::Resample;
use super::image_ops::{Display, Downscaler, oriented_size, source_coords};
use ukiyo::image::{Dtype, ImageView, ImageViewMut, Layout};
use ukiyo::{Rect, crop_into};

pub const TILE_SIZE: u32 = 512;
pub const TILE_CACHE_BYTES: usize = 64 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TileFormat {
    Png,
    Jpeg,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TileRequest {
    pub crop: (u32, u32, u32, u32),
    pub out_width: u32,
    pub out_height: u32,
    pub resample: Resample,
}

#[derive(Debug)]
struct Tile {
    pixels: Vec<u8>,
    width: u32,
    height: u32,
    channels: u8,
}

#[derive(Debug, Default)]
struct TileStore {
    tiles: HashMap<(u32, u32), (Tile, u64)>,
    used: usize,
    clock: u64,
}

impl TileStore {
    fn get(&self, key: (u32, u32)) -> Option<&Tile> {
        self.tiles.get(&key).map(|(tile, _)| tile)
    }

    fn insert(&mut self, key: (u32, u32), tile: Tile) {
        self.clock = self.clock.wrapping_add(1);
        if let Some((old, _)) = self.tiles.insert(key, (tile, self.clock)) {
            self.used = self.used.saturating_sub(old.pixels.len());
        }
        if let Some((tile, _)) = self.tiles.get(&key) {
            self.used = self.used.saturating_add(tile.pixels.len());
        }
        while self.used > TILE_CACHE_BYTES {
            let Some(victim) = self.tiles.iter().min_by_key(|(_, (_, age))| *age).map(|(key, _)| *key) else {
                break;
            };
            if victim == key {
                break;
            }
            if let Some((tile, _)) = self.tiles.remove(&victim) {
                self.used = self.used.saturating_sub(tile.pixels.len());
            }
        }
    }
}

#[derive(Debug)]
pub struct TiledImage {
    path: PathBuf,
    format: TileFormat,
    width: u32,
    height: u32,
    orientation: Orientation,
    bytes: Mutex<Option<Arc<[u8]>>>,
    cache: Mutex<TileStore>,
}

impl TiledImage {
    pub fn new(path: PathBuf, format: TileFormat, width: u32, height: u32, orientation: Orientation) -> Self {
        Self { path, format, width, height, orientation, bytes: Mutex::new(None), cache: Mutex::new(TileStore::default()) }
    }

    pub fn source_size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    pub fn render_request(&self, request: TileRequest) -> Option<Display> {
        let TileRequest { crop, out_width, out_height, resample } = request;
        if out_width == 0 || out_height == 0 {
            return None;
        }
        let (oriented_width, oriented_height) = oriented_size((self.width, self.height), self.orientation);
        let x = crop.0.min(oriented_width);
        let y = crop.1.min(oriented_height);
        let width = crop.2.min(oriented_width - x);
        let height = crop.3.min(oriented_height - y);
        if width == 0 || height == 0 {
            return None;
        }
        let rect = self.oriented_to_source_rect((x, y, width, height))?;
        let keys = tile_keys(rect, self.width, self.height);
        let missing = {
            let cache = self.cache.lock().unwrap_or_else(|error| error.into_inner());
            keys.iter().copied().filter(|key| cache.get(*key).is_none()).collect::<Vec<_>>()
        };
        let decoded = if missing.is_empty() { HashMap::new() } else { self.decode_tiles(&missing)? };
        let region = {
            let cache = self.cache.lock().unwrap_or_else(|error| error.into_inner());
            compose_region(rect, &keys, &decoded, &cache)?
        };
        {
            let mut cache = self.cache.lock().unwrap_or_else(|error| error.into_inner());
            for (key, tile) in decoded {
                cache.insert(key, tile);
            }
        }
        let (raw_width, raw_height) = if self.orientation.swaps_axes() { (out_height, out_width) } else { (out_width, out_height) };
        let mut downscaler = Downscaler::new();
        let bgra = downscaler.resize_bgra_oriented(&region, raw_width, raw_height, resample, self.orientation)?;
        Some(Display { bgra, width: out_width, height: out_height, source: (oriented_width, oriented_height), resample })
    }

    fn oriented_to_source_rect(&self, rect: (u32, u32, u32, u32)) -> Option<(u32, u32, u32, u32)> {
        let sw = self.width as usize;
        let sh = self.height as usize;
        let x0 = rect.0 as usize;
        let y0 = rect.1 as usize;
        let x1 = (rect.0 + rect.2).checked_sub(1)? as usize;
        let y1 = (rect.1 + rect.3).checked_sub(1)? as usize;
        let corners = [(x0, y0), (x1, y0), (x0, y1), (x1, y1)];
        let mut min_x = u32::MAX;
        let mut min_y = u32::MAX;
        let mut max_x = 0u32;
        let mut max_y = 0u32;
        for (ox, oy) in corners {
            let (sx, sy) = source_coords(self.orientation, sw, sh, ox, oy);
            let (sx, sy) = (sx as u32, sy as u32);
            min_x = min_x.min(sx);
            min_y = min_y.min(sy);
            max_x = max_x.max(sx);
            max_y = max_y.max(sy);
        }
        let width = max_x - min_x + 1;
        let height = max_y - min_y + 1;
        Some((min_x, min_y, width, height))
    }

    fn decode_tiles(&self, keys: &[(u32, u32)]) -> Option<HashMap<(u32, u32), Tile>> {
        let bytes = self.load_bytes()?;
        match self.format {
            TileFormat::Png => decode_png_tiles(&bytes, self.width, self.height, keys),
            TileFormat::Jpeg => decode_jpeg_tiles(&bytes, self.width, self.height, keys),
        }
    }

    fn load_bytes(&self) -> Option<Arc<[u8]>> {
        let mut guard = self.bytes.lock().unwrap_or_else(|error| error.into_inner());
        if let Some(bytes) = guard.as_ref() {
            return Some(Arc::clone(bytes));
        }
        let bytes: Arc<[u8]> = std::fs::read(&self.path).ok()?.into();
        *guard = Some(Arc::clone(&bytes));
        Some(bytes)
    }
}

fn tile_keys(rect: (u32, u32, u32, u32), width: u32, height: u32) -> Vec<(u32, u32)> {
    let tx0 = rect.0 / TILE_SIZE;
    let ty0 = rect.1 / TILE_SIZE;
    let tx1 = ((rect.0 + rect.2 - 1) / TILE_SIZE).min(width.saturating_sub(1) / TILE_SIZE);
    let ty1 = ((rect.1 + rect.3 - 1) / TILE_SIZE).min(height.saturating_sub(1) / TILE_SIZE);
    let mut keys = Vec::new();
    for ty in ty0..=ty1 {
        for tx in tx0..=tx1 {
            keys.push((tx, ty));
        }
    }
    keys
}

fn tile_dimensions(key: (u32, u32), width: u32, height: u32) -> (u32, u32, u32, u32) {
    let x = key.0 * TILE_SIZE;
    let y = key.1 * TILE_SIZE;
    (x, y, TILE_SIZE.min(width - x), TILE_SIZE.min(height - y))
}

fn compose_region(
    rect: (u32, u32, u32, u32),
    keys: &[(u32, u32)],
    decoded: &HashMap<(u32, u32), Tile>,
    cache: &TileStore,
) -> Option<DecodedImage> {
    let (rx, ry, rw, rh) = rect;
    let first = keys.first()?;
    let channels = decoded.get(first).or_else(|| cache.get(*first))?.channels;
    let total = (rw as usize).checked_mul(rh as usize)?.checked_mul(channels as usize)?;
    let mut pixels = vec![0u8; total];
    let row_bytes = rw as usize * channels as usize;
    for &key in keys {
        let tile = decoded.get(&key).or_else(|| cache.get(key))?;
        if tile.channels != channels {
            return None;
        }
        let key_x = key.0 * TILE_SIZE;
        let key_y = key.1 * TILE_SIZE;
        let x0 = rx.max(key_x);
        let y0 = ry.max(key_y);
        let x1 = (rx + rw).min(key_x + tile.width);
        let y1 = (ry + rh).min(key_y + tile.height);
        if x1 <= x0 || y1 <= y0 {
            continue;
        }
        let source_layout = Layout::new(tile.width, tile.height, u32::from(channels), Dtype::U8).ok()?;
        let source = ImageView::from_bytes(&tile.pixels, source_layout).ok()?;
        let region = Rect::new(x0 - key_x, y0 - key_y, x1 - key_x, y1 - key_y).ok()?;
        let destination_layout = Layout::with_stride(x1 - x0, y1 - y0, u32::from(channels), row_bytes, Dtype::U8).ok()?;
        let offset = ((y0 - ry) as usize * rw as usize + (x0 - rx) as usize) * channels as usize;
        let mut destination = ImageViewMut::from_bytes(&mut pixels[offset..], destination_layout).ok()?;
        crop_into(&source, region, &mut destination).ok()?;
    }
    Some(DecodedImage::new(pixels, rw, rh, channels))
}

fn decode_png_tiles(bytes: &[u8], width: u32, height: u32, keys: &[(u32, u32)]) -> Option<HashMap<(u32, u32), Tile>> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let info = reader.info();
    if info.animation_control().is_some() || info.interlaced {
        return None;
    }
    let (decoded_width, decoded_height) = info.size();
    if decoded_width != width || decoded_height != height {
        return None;
    }
    let (color, bit_depth) = reader.output_color_type();
    if bit_depth != png::BitDepth::Eight {
        return None;
    }
    let channels = color.samples();
    let mut tiles = HashMap::new();
    let mut rows_needed = 0u32;
    for &key in keys {
        let (_, tile_y, tile_width, tile_height) = tile_dimensions(key, width, height);
        rows_needed = rows_needed.max(tile_y + tile_height);
        let mut pixels = Vec::new();
        pixels.try_reserve_exact(tile_width as usize * tile_height as usize * channels).ok()?;
        pixels.resize(tile_width as usize * tile_height as usize * channels, 0);
        tiles.insert(key, (Tile { pixels, width: tile_width, height: tile_height, channels: channels as u8 }, 0u32));
    }
    let mut y = 0u32;
    while y < rows_needed {
        let row = reader.next_row().ok()??;
        let data = row.data();
        let expected = width as usize * channels;
        if data.len() < expected {
            return None;
        }
        let tile_row = y / TILE_SIZE;
        for (&key, (tile, filled)) in tiles.iter_mut() {
            let (key_x, key_y, tile_width, _) = tile_dimensions(key, width, height);
            if key_y <= y && y < key_y + TILE_SIZE && key.1 == tile_row {
                let local_y = y - key_y;
                let src_start = key_x as usize * channels;
                let dst_start = (local_y as usize * tile_width as usize) * channels;
                let len = tile_width as usize * channels;
                if src_start + len <= data.len() && dst_start + len <= tile.pixels.len() {
                    tile.pixels[dst_start..dst_start + len].copy_from_slice(&data[src_start..src_start + len]);
                    *filled += 1;
                }
            }
        }
        y += 1;
    }
    let mut result = HashMap::new();
    for (key, (tile, filled)) in tiles {
        let (_, _, _, tile_height) = tile_dimensions(key, width, height);
        if filled != tile_height {
            return None;
        }
        result.insert(key, tile);
    }
    Some(result)
}

fn decode_jpeg_tiles(bytes: &[u8], width: u32, height: u32, keys: &[(u32, u32)]) -> Option<HashMap<(u32, u32), Tile>> {
    let mut decoder = jpeg_decoder::Decoder::new(Cursor::new(bytes));
    let pixels = decoder.decode().ok()?;
    let info = decoder.info()?;
    let channels = match info.pixel_format {
        jpeg_decoder::PixelFormat::L8 => 1usize,
        jpeg_decoder::PixelFormat::RGB24 => 3usize,
        _ => return None,
    };
    if info.width as u32 != width || info.height as u32 != height {
        return None;
    }
    let mut result = HashMap::new();
    for &key in keys {
        let (key_x, key_y, tile_width, tile_height) = tile_dimensions(key, width, height);
        let mut tile_pixels = vec![0u8; tile_width as usize * tile_height as usize * channels];
        for row in 0..tile_height {
            let src_start = ((key_y + row) as usize * width as usize + key_x as usize) * channels;
            let dst_start = row as usize * tile_width as usize * channels;
            let len = tile_width as usize * channels;
            tile_pixels[dst_start..dst_start + len].copy_from_slice(&pixels[src_start..src_start + len]);
        }
        result.insert(key, Tile { pixels: tile_pixels, width: tile_width, height: tile_height, channels: channels as u8 });
    }
    Some(result)
}
