use ukiyo::image::{Dtype, ImageView, Layout};
use ukiyo::{ResizeAlg, ResizeFilter, ResizeOptions, Resizer};

use super::decode::{Decoded, DecodedImage, Orientation};
use super::geometry::Resample;

pub const DOWNSCALE_SLACK: f32 = 1.25;
pub const MAX_DISPLAY_DIMENSION: u32 = 8192;
pub const DOWNSCALE_BUDGET_BYTES: u64 = 512 * 1024 * 1024;
pub const MAX_MAGNIFY_FACTOR: u32 = 64;
pub const MAGNIFY_BUDGET_BYTES: u64 = 96 * 1024 * 1024;

pub struct Downscaler {
    resizer: Resizer,
}

impl Default for Downscaler {
    fn default() -> Self {
        Self::new()
    }
}

impl Downscaler {
    pub fn new() -> Self {
        Self { resizer: Resizer::new() }
    }

    pub fn resize_rgba(&mut self, image: &DecodedImage, width: u32, height: u32, resample: Resample) -> Option<DecodedImage> {
        let layout = Layout::new(image.width, image.height, 4, Dtype::U8).ok()?;
        let view = ImageView::from_bytes(&image.rgba, layout).ok()?;
        let algorithm = match resample {
            Resample::Filtered => ResizeAlg::Convolution(ResizeFilter::Lanczos3),
            Resample::Nearest => ResizeAlg::Nearest,
        };
        let output = self.resizer.resize(&view, width, height, ResizeOptions { algorithm, is_alpha_used: true }).ok()?;
        let rgba = output.into_contiguous_bytes()?;
        Some(DecodedImage { width, height, rgba })
    }
}

#[derive(Clone)]
pub struct Display {
    pub bgra: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub source: (u32, u32),
    pub resample: Resample,
}

impl std::fmt::Debug for Display {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Display")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("source", &self.source)
            .field("resample", &self.resample)
            .finish()
    }
}

impl Display {
    pub fn fits(&self, image: &DecodedImage, orientation: Orientation, physical: (f32, f32)) -> bool {
        let target = unoriented_target(physical, orientation);
        let expected = downscaled_size((image.width, image.height), target);
        oriented_size(expected, orientation) == (self.width, self.height)
    }
}

pub fn oriented_size(size: (u32, u32), orientation: Orientation) -> (u32, u32) {
    if orientation.swaps_axes() { (size.1, size.0) } else { size }
}

fn unoriented_target(physical: (f32, f32), orientation: Orientation) -> (f32, f32) {
    if orientation.swaps_axes() { (physical.1, physical.0) } else { physical }
}

pub fn needs_downscale(image: (u32, u32), display: (f32, f32)) -> bool {
    display.0 > 0.0 && display.1 > 0.0 && (image.0 as f32 > display.0 * DOWNSCALE_SLACK || image.1 as f32 > display.1 * DOWNSCALE_SLACK)
}

pub fn downscaled_size(size: (u32, u32), display: (f32, f32)) -> (u32, u32) {
    if size.0 == 0 || size.1 == 0 {
        return size;
    }
    let mut scale = 1.0;
    if needs_downscale(size, display) {
        scale = (display.0 / size.0 as f32).max(display.1 / size.1 as f32).min(1.0);
    }
    let longest = size.0.max(size.1) as f32;
    scale = scale.min(MAX_DISPLAY_DIMENSION as f32 / longest).min(1.0);
    if scale >= 1.0 {
        return size;
    }
    let mut width = ((size.0 as f32 * scale).round() as u32).clamp(1, size.0);
    let mut height = ((size.1 as f32 * scale).round() as u32).clamp(1, size.1);
    while width > 1 && height > 1 && (width as u64) * (height as u64) * 4 > DOWNSCALE_BUDGET_BYTES {
        width = (width / 2).max(1);
        height = (height / 2).max(1);
    }
    (width, height)
}

#[inline]
fn store_pixel<const SWAP_RB: bool>(dst: &mut [u8; 4], src: &[u8; 4]) {
    if SWAP_RB {
        *dst = [src[2], src[1], src[0], src[3]];
    } else {
        *dst = *src;
    }
}

fn orientation_dims(width: u32, height: u32, orientation: Orientation) -> (u32, u32) {
    if orientation.swaps_axes() { (height, width) } else { (width, height) }
}

fn oriented_pixels<const SWAP_RB: bool>(image: &DecodedImage, orientation: Orientation) -> Vec<u8> {
    let (sw, sh) = (image.width as usize, image.height as usize);
    let (dw, dh) = orientation_dims(image.width, image.height, orientation);
    let (dw, dh) = (dw as usize, dh as usize);
    let mut out = vec![0; dw * dh * 4];
    let (src, _) = image.rgba.as_chunks::<4>();
    let (dst, _) = out.as_chunks_mut::<4>();
    match orientation {
        Orientation::Normal => {
            for (dst_px, src_px) in dst.iter_mut().zip(src) {
                store_pixel::<SWAP_RB>(dst_px, src_px);
            }
        }
        Orientation::FlipH => {
            for (dst_row, src_row) in dst.chunks_exact_mut(dw).zip(src.chunks_exact(sw)) {
                for (dst_px, src_px) in dst_row.iter_mut().zip(src_row.iter().rev()) {
                    store_pixel::<SWAP_RB>(dst_px, src_px);
                }
            }
        }
        Orientation::FlipV => {
            for (dst_row, src_row) in dst.chunks_exact_mut(dw).zip(src.chunks_exact(sw).rev()) {
                for (dst_px, src_px) in dst_row.iter_mut().zip(src_row) {
                    store_pixel::<SWAP_RB>(dst_px, src_px);
                }
            }
        }
        Orientation::Rotate180 => {
            for (dst_row, src_row) in dst.chunks_exact_mut(dw).zip(src.chunks_exact(sw).rev()) {
                for (dst_px, src_px) in dst_row.iter_mut().zip(src_row.iter().rev()) {
                    store_pixel::<SWAP_RB>(dst_px, src_px);
                }
            }
        }
        Orientation::Rotate90 => {
            for (dy, dst_row) in dst.chunks_exact_mut(dw).enumerate() {
                for (dx, dst_px) in dst_row.iter_mut().enumerate() {
                    let sx = dy;
                    let sy = sh - 1 - dx;
                    store_pixel::<SWAP_RB>(dst_px, &src[sy * sw + sx]);
                }
            }
        }
        Orientation::Rotate270 => {
            for (dy, dst_row) in dst.chunks_exact_mut(dw).enumerate() {
                for (dx, dst_px) in dst_row.iter_mut().enumerate() {
                    let sx = sw - 1 - dy;
                    let sy = dx;
                    store_pixel::<SWAP_RB>(dst_px, &src[sy * sw + sx]);
                }
            }
        }
        Orientation::Transpose => {
            for (dy, dst_row) in dst.chunks_exact_mut(dw).enumerate() {
                for (dx, dst_px) in dst_row.iter_mut().enumerate() {
                    let sx = dy;
                    let sy = dx;
                    store_pixel::<SWAP_RB>(dst_px, &src[sy * sw + sx]);
                }
            }
        }
        Orientation::Transverse => {
            for (dy, dst_row) in dst.chunks_exact_mut(dw).enumerate() {
                for (dx, dst_px) in dst_row.iter_mut().enumerate() {
                    let sx = sw - 1 - dy;
                    let sy = sh - 1 - dx;
                    store_pixel::<SWAP_RB>(dst_px, &src[sy * sw + sx]);
                }
            }
        }
    }
    out
}

pub fn orient_to_bgra(image: &DecodedImage, orientation: Orientation) -> Vec<u8> {
    oriented_pixels::<true>(image, orientation)
}

pub fn orient_rgba(image: &DecodedImage, orientation: Orientation) -> DecodedImage {
    if orientation == Orientation::Normal {
        return image.clone();
    }
    let (width, height) = orientation_dims(image.width, image.height, orientation);
    DecodedImage { rgba: oriented_pixels::<false>(image, orientation), width, height }
}

pub fn prepare_display(
    image: &DecodedImage,
    orientation: Orientation,
    physical: (f32, f32),
    resample: Resample,
    downscaler: &mut Downscaler,
) -> Display {
    let source = oriented_size((image.width, image.height), orientation);
    let target = unoriented_target(physical, orientation);
    let scaled_size = downscaled_size((image.width, image.height), target);
    let bgra = if scaled_size == (image.width, image.height) {
        orient_to_bgra(image, orientation)
    } else {
        match downscaler.resize_rgba(image, scaled_size.0, scaled_size.1, resample) {
            Some(resized) => orient_to_bgra(&resized, orientation),
            None => {
                let (w, h) = oriented_size(scaled_size, orientation);
                vec![0; (w as usize).saturating_mul(h as usize).saturating_mul(4)]
            }
        }
    };
    let (width, height) = oriented_size(scaled_size, orientation);
    Display { bgra, width, height, source, resample }
}

pub fn prepare_thumbnail(
    image: &DecodedImage,
    orientation: Orientation,
    max_side: u32,
    resample: Resample,
    downscaler: &mut Downscaler,
) -> Display {
    let source = oriented_size((image.width, image.height), orientation);
    let max_side = max_side.max(1) as f32;
    let scale = (max_side / source.0.max(1) as f32).min(max_side / source.1.max(1) as f32).min(1.0);
    let target_oriented = (((source.0 as f32 * scale).round() as u32).max(1), ((source.1 as f32 * scale).round() as u32).max(1));
    let target = if orientation.swaps_axes() { (target_oriented.1, target_oriented.0) } else { target_oriented };
    let bgra = if target == (image.width, image.height) {
        orient_to_bgra(image, orientation)
    } else {
        match downscaler.resize_rgba(image, target.0, target.1, resample) {
            Some(resized) => orient_to_bgra(&resized, orientation),
            None => vec![0; (target_oriented.0 as usize).saturating_mul(target_oriented.1 as usize).saturating_mul(4)],
        }
    };
    Display { bgra, width: target_oriented.0, height: target_oriented.1, source, resample }
}

fn source_coords(orientation: Orientation, sw: usize, sh: usize, dx: usize, dy: usize) -> (usize, usize) {
    match orientation {
        Orientation::Normal => (dx, dy),
        Orientation::FlipH => (sw - 1 - dx, dy),
        Orientation::FlipV => (dx, sh - 1 - dy),
        Orientation::Rotate180 => (sw - 1 - dx, sh - 1 - dy),
        Orientation::Rotate90 => (dy, sh - 1 - dx),
        Orientation::Rotate270 => (sw - 1 - dy, dx),
        Orientation::Transpose => (dy, dx),
        Orientation::Transverse => (sw - 1 - dy, sh - 1 - dx),
    }
}

pub fn sample_color(image: &DecodedImage, orientation: Orientation, ox: u32, oy: u32) -> Option<super::color::RgbaColor> {
    let (ow, oh) = oriented_size((image.width, image.height), orientation);
    if ox >= ow || oy >= oh {
        return None;
    }
    let (sw, sh) = (image.width as usize, image.height as usize);
    let (sx, sy) = source_coords(orientation, sw, sh, ox as usize, oy as usize);
    let index = (sy * sw + sx) * 4;
    let pixel = image.rgba.get(index..index + 4)?;
    Some(super::color::RgbaColor { r: pixel[0], g: pixel[1], b: pixel[2], a: pixel[3] })
}

fn magnify_oriented_bgra(
    image: &DecodedImage,
    orientation: Orientation,
    crop: (u32, u32, u32, u32),
    dst_w: u32,
    dst_h: u32,
) -> (Vec<u8>, u32, u32) {
    let (ow, oh) = oriented_size((image.width, image.height), orientation);
    let cx = crop.0.min(ow);
    let cy = crop.1.min(oh);
    let cw = crop.2.min(ow - cx);
    let ch = crop.3.min(oh - cy);
    if cw == 0 || ch == 0 || dst_w == 0 || dst_h == 0 {
        return (Vec::new(), 0, 0);
    }
    let mut out = vec![0; (dst_w as usize).saturating_mul(dst_h as usize).saturating_mul(4)];
    let (src, _) = image.rgba.as_chunks::<4>();
    let (dst, _) = out.as_chunks_mut::<4>();
    let (sw, sh) = (image.width as usize, image.height as usize);
    for dy in 0..dst_h {
        let oy = cy + ((dy as u64 * ch as u64) / dst_h as u64) as u32;
        let dst_row = dy as usize * dst_w as usize;
        for dx in 0..dst_w {
            let ox = cx + ((dx as u64 * cw as u64) / dst_w as u64) as u32;
            let (sx, sy) = source_coords(orientation, sw, sh, ox as usize, oy as usize);
            store_pixel::<true>(&mut dst[dst_row + dx as usize], &src[sy * sw + sx]);
        }
    }
    (out, dst_w, dst_h)
}

pub fn magnify_crop_oriented(image: &DecodedImage, orientation: Orientation, crop: (u32, u32, u32, u32), factor: u32) -> Option<Display> {
    let factor = factor.max(1);
    let (ow, oh) = oriented_size((image.width, image.height), orientation);
    let cx = crop.0.min(ow);
    let cy = crop.1.min(oh);
    let cw = crop.2.min(ow - cx);
    let ch = crop.3.min(oh - cy);
    if cw == 0 || ch == 0 {
        return None;
    }
    let dst_w = cw.saturating_mul(factor);
    let dst_h = ch.saturating_mul(factor);
    let (bgra, width, height) = magnify_oriented_bgra(image, orientation, (cx, cy, cw, ch), dst_w, dst_h);
    if width == 0 || height == 0 {
        return None;
    }
    Some(Display { bgra, width, height, source: (ow, oh), resample: Resample::Nearest })
}

pub fn loupe_oriented(image: &DecodedImage, orientation: Orientation, center: (u32, u32), cells: u32, out_px: u32) -> Option<Display> {
    let (ow, oh) = oriented_size((image.width, image.height), orientation);
    if ow == 0 || oh == 0 || out_px == 0 {
        return None;
    }
    let side = cells.max(1).min(ow).min(oh);
    let half = side / 2;
    let x0 = center.0.saturating_sub(half).min(ow - side);
    let y0 = center.1.saturating_sub(half).min(oh - side);
    let (bgra, width, height) = magnify_oriented_bgra(image, orientation, (x0, y0, side, side), out_px, out_px);
    if width == 0 || height == 0 {
        return None;
    }
    Some(Display { bgra, width, height, source: (ow, oh), resample: Resample::Nearest })
}

pub fn magnify_factor(zoom: f32) -> u32 {
    if !zoom.is_finite() || zoom <= 1.0 {
        return 1;
    }
    (zoom.ceil() as u32).clamp(1, MAX_MAGNIFY_FACTOR)
}

pub fn fit_factor_to_budget(crop: (u32, u32, u32, u32), factor: u32) -> u32 {
    let px = (crop.2 as u64) * (crop.3 as u64);
    if px == 0 {
        return 1;
    }
    let mut f = factor.max(1);
    while f > 1 && px * (f as u64) * (f as u64) * 4 > MAGNIFY_BUDGET_BYTES {
        f -= 1;
    }
    f
}

pub fn scale_crop_to_base(crop: (u32, u32, u32, u32), intrinsic: (f32, f32), base: (u32, u32)) -> (u32, u32, u32, u32) {
    if intrinsic.0 <= 0.0 || intrinsic.1 <= 0.0 || base.0 == 0 || base.1 == 0 {
        return crop;
    }
    let sx = base.0 as f32 / intrinsic.0;
    let sy = base.1 as f32 / intrinsic.1;
    let x = ((crop.0 as f32 * sx).floor() as u32).min(base.0.saturating_sub(1));
    let y = ((crop.1 as f32 * sy).floor() as u32).min(base.1.saturating_sub(1));
    let w = ((crop.2 as f32 * sx).ceil() as u32).max(1).min(base.0 - x);
    let h = ((crop.3 as f32 * sy).ceil() as u32).max(1).min(base.1 - y);
    (x, y, w, h)
}

pub fn oriented_bgra_frames(decoded: &Decoded, orientation: Orientation) -> Vec<(Vec<u8>, u32, u32, std::time::Duration)> {
    match decoded {
        Decoded::Still(image) => {
            let (w, h) = oriented_size((image.width, image.height), orientation);
            vec![(orient_to_bgra(image, orientation), w, h, std::time::Duration::ZERO)]
        }
        Decoded::Animation(frames) => frames
            .iter()
            .map(|frame| {
                let (w, h) = oriented_size((frame.image.width, frame.image.height), orientation);
                (orient_to_bgra(&frame.image, orientation), w, h, frame.delay)
            })
            .collect(),
    }
}
