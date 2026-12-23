//! `DecodedImage.rgba` is always true RGBA; BGRA exists only inside
//! `gpui::RenderImage` buffers. The clipboard path (`src/actions.rs`) passes
//! `&image.rgba` directly to `arboard`, which requires RGBA — never store BGRA
//! in `DecodedImage` or "optimize" the swap out of the display path.

mod element;
mod transform;

pub use element::ImageElement;
pub use transform::{FitMode, ViewTransform};

use std::sync::Arc;

use gpui::RenderImage;
use image::{Delay, Frame, RgbaImage};
use ukiyo::image::{Dtype, ImageView, Layout};
use ukiyo::{Flip, ResizeAlg, ResizeFilter, ResizeOptions, Rotation, flip, resize, rotate};

use crate::decode::{Decoded, DecodedImage, Orientation};

fn rgba_to_bgra(buffer: &mut [u8]) {
    for px in buffer.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
}

pub fn to_bgra(image: &DecodedImage) -> RgbaImage {
    let mut buffer = image.rgba.clone();
    rgba_to_bgra(&mut buffer);
    RgbaImage::from_raw(image.width, image.height, buffer)
        .expect("decoded buffer must match its dimensions")
}

pub fn into_render_image_still(image: DecodedImage) -> Arc<RenderImage> {
    Arc::new(RenderImage::new(vec![Frame::new(into_bgra(image))]))
}

fn into_bgra(image: DecodedImage) -> RgbaImage {
    let mut buffer = image.rgba;
    rgba_to_bgra(&mut buffer);
    RgbaImage::from_raw(image.width, image.height, buffer)
        .expect("decoded buffer must match its dimensions")
}

pub fn to_render_image(decoded: &Decoded) -> Arc<RenderImage> {
    let frames: Vec<Frame> = match decoded {
        Decoded::Still(image) => vec![Frame::new(to_bgra(image))],
        Decoded::Animation(frames) => frames
            .iter()
            .map(|f| {
                Frame::from_parts(to_bgra(&f.image), 0, 0, Delay::from_saturating_duration(f.delay))
            })
            .collect(),
    };
    Arc::new(RenderImage::new(frames))
}

pub const DOWNSCALE_SLACK: f32 = 1.25;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resample {
    Filtered,
    Nearest,
}

/// Everything needed to turn decoded pixels into a display texture.
/// Derived from the viewer's `ViewState` once per frame, then shared by the
/// cache worker and the presentation layer so the two cannot disagree.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RenderConfig {
    /// Physical target size in device pixels.
    pub physical: (u32, u32),
    /// Logical pixels per physical pixel, used to report an intrinsic size.
    pub dpr: f32,
    pub resample: Resample,
}

impl Default for RenderConfig {
    fn default() -> Self {
        Self { physical: (0, 0), dpr: 1.0, resample: Resample::Filtered }
    }
}

impl RenderConfig {
    pub fn with_target(mut self, width: u32, height: u32) -> Self {
        self.physical = (width, height);
        self
    }

    pub fn fits(&self) -> bool {
        self.physical.0 > 0 && self.physical.1 > 0
    }
}

impl Resample {
    pub fn from_antialias(antialias: bool) -> Self {
        if antialias { Resample::Filtered } else { Resample::Nearest }
    }

    fn algorithm(self) -> ResizeAlg {
        match self {
            Resample::Filtered => ResizeAlg::Convolution(ResizeFilter::Lanczos3),
            Resample::Nearest => ResizeAlg::Nearest,
        }
    }
}

pub fn needs_downscale(image: (u32, u32), display: (f32, f32)) -> bool {
    display.0 > 0.0
        && display.1 > 0.0
        && (image.0 as f32 > display.0 * DOWNSCALE_SLACK
            || image.1 as f32 > display.1 * DOWNSCALE_SLACK)
}

pub fn downscale_to_display(image: &DecodedImage, display: (f32, f32)) -> DecodedImage {
    downscale_to_display_with(image, display, Resample::Filtered)
}

pub fn downscaled<'a>(
    image: &'a DecodedImage,
    display: (f32, f32),
    resample: Resample,
) -> std::borrow::Cow<'a, DecodedImage> {
    if needs_downscale((image.width, image.height), display) {
        std::borrow::Cow::Owned(downscale_to_display_with(image, display, resample))
    } else {
        std::borrow::Cow::Borrowed(image)
    }
}

pub fn downscale_to_display_with(
    image: &DecodedImage,
    display: (f32, f32),
    resample: Resample,
) -> DecodedImage {
    let (width, height) = downscaled_size((image.width, image.height), display);
    if (width, height) == (image.width, image.height) {
        return image.clone();
    }

    resize_rgba(image, width, height, resample).unwrap_or_else(|_| DecodedImage {
        width,
        height,
        rgba: vec![0; (width * height * 4) as usize],
    })
}

fn resize_view(
    source: &ImageView<'_>,
    width: u32,
    height: u32,
    algorithm: ResizeAlg,
) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let options = ResizeOptions { algorithm, is_alpha_used: true };
    let resized = resize(source, width, height, options)?;
    match resized.into_contiguous_bytes() {
        Some(bytes) => Ok(bytes),
        None => Err("resize did not produce contiguous u8 output".into()),
    }
}

fn resize_rgba(
    image: &DecodedImage,
    width: u32,
    height: u32,
    resample: Resample,
) -> Result<DecodedImage, Box<dyn std::error::Error>> {
    let layout = Layout::new(image.width, image.height, 4, Dtype::U8)?;
    let source = ImageView::from_bytes(&image.rgba, layout)?;
    let rgba = resize_view(&source, width, height, resample.algorithm())?;
    Ok(DecodedImage { width, height, rgba })
}

pub const MAX_MAGNIFY_FACTOR: u32 = 64;

pub fn magnify_factor(zoom: f32) -> u32 {
    if !zoom.is_finite() || zoom <= 1.0 {
        return 1;
    }
    (zoom.ceil() as u32).clamp(1, MAX_MAGNIFY_FACTOR)
}

pub const MAGNIFY_BUDGET_BYTES: u64 = 96 * 1024 * 1024;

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

pub fn magnify_nearest(image: &DecodedImage, factor: u32) -> DecodedImage {
    magnify_nearest_crop(image, (0, 0, image.width, image.height), factor)
}

pub fn magnify_nearest_crop(
    image: &DecodedImage,
    crop: (u32, u32, u32, u32),
    factor: u32,
) -> DecodedImage {
    let (cx, cy, cw, ch) = crop;
    let cx = cx.min(image.width) as usize;
    let cy = cy.min(image.height) as usize;
    let cw = (cw as usize).min(image.width as usize - cx);
    let ch = (ch as usize).min(image.height as usize - cy);
    let f = factor.max(1) as usize;

    if cw == 0 || ch == 0 {
        return DecodedImage { width: 0, height: 0, rgba: Vec::new() };
    }
    if f == 1 && cx == 0 && cy == 0 && cw == image.width as usize && ch == image.height as usize {
        return image.clone();
    }

    let stride = image.width as usize * 4;
    let offset = (cy * image.width as usize + cx) * 4;
    let layout = match Layout::with_stride(cw as u32, ch as u32, 4, stride, Dtype::U8) {
        Ok(layout) => layout,
        Err(_) => return DecodedImage { width: 0, height: 0, rgba: Vec::new() },
    };
    let view = match ImageView::from_bytes(&image.rgba[offset..], layout) {
        Ok(view) => view,
        Err(_) => return DecodedImage { width: 0, height: 0, rgba: Vec::new() },
    };
    let width = (cw * f) as u32;
    let height = (ch * f) as u32;
    match resize_view(&view, width, height, ResizeAlg::Nearest) {
        Ok(rgba) => DecodedImage { width, height, rgba },
        Err(_) => DecodedImage { width: 0, height: 0, rgba: Vec::new() },
    }
}

pub fn oriented(
    image: &DecodedImage,
    orientation: Orientation,
) -> std::borrow::Cow<'_, DecodedImage> {
    if orientation == Orientation::Normal {
        std::borrow::Cow::Borrowed(image)
    } else {
        std::borrow::Cow::Owned(apply_orientation(image, orientation))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelOrder {
    Rgba,
    Bgra,
}

pub fn orient_in_order(
    image: &DecodedImage,
    orientation: Orientation,
    order: ChannelOrder,
) -> DecodedImage {
    let oriented = apply_orientation(image, orientation);
    if order == ChannelOrder::Bgra { bgra_in_place(oriented) } else { oriented }
}

fn apply_ukiyo_orientation(
    image: &DecodedImage,
    orientation: Orientation,
) -> Result<DecodedImage, ukiyo::image::Error> {
    if orientation == Orientation::Normal {
        return Ok(image.clone());
    }
    if image.width == 0 || image.height == 0 {
        let (width, height) = oriented_size((image.width, image.height), orientation);
        return Ok(DecodedImage { width, height, rgba: Vec::new() });
    }
    let layout = Layout::new(image.width, image.height, 4, Dtype::U8)?;
    let view = ImageView::from_bytes(&image.rgba, layout)?;
    let output = match orientation {
        Orientation::FlipH => flip(&view, Flip::Horizontal)?,
        Orientation::FlipV => flip(&view, Flip::Vertical)?,
        Orientation::Rotate90 => rotate(&view, Rotation::Cw90)?,
        Orientation::Rotate180 => rotate(&view, Rotation::Cw180)?,
        Orientation::Rotate270 => rotate(&view, Rotation::Cw270)?,
        Orientation::Transpose => {
            let rotated = rotate(&view, Rotation::Cw90)?;
            flip(&rotated.as_view(), Flip::Horizontal)?
        }
        Orientation::Transverse => {
            let rotated = rotate(&view, Rotation::Cw270)?;
            flip(&rotated.as_view(), Flip::Horizontal)?
        }
        Orientation::Normal => unreachable!(),
    };
    Ok(DecodedImage {
        width: output.width(),
        height: output.height(),
        rgba: output.as_bytes().to_vec(),
    })
}

pub fn apply_orientation(image: &DecodedImage, orientation: Orientation) -> DecodedImage {
    match apply_ukiyo_orientation(image, orientation) {
        Ok(oriented) => oriented,
        Err(_) => {
            let (width, height) = oriented_size((image.width, image.height), orientation);
            let len = (width as usize).saturating_mul(height as usize).saturating_mul(4);
            DecodedImage { width, height, rgba: vec![0; len] }
        }
    }
}

/// Largest display-buffer edge in pixels. A single `RenderImage` must fit the
/// GPU texture (`wgpu` default `max_texture_dimension_2d` is 8192); without
/// this a 720x30000 webtoon strip keeps its full size and never paints.
pub const MAX_DISPLAY_DIMENSION: u32 = 8192;

pub const DOWNSCALE_BUDGET_BYTES: u64 = 512 * 1024 * 1024;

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

pub fn oriented_size(size: (u32, u32), orientation: Orientation) -> (u32, u32) {
    if orientation.swaps_axes() { (size.1, size.0) } else { size }
}

fn bgra_in_place(mut image: DecodedImage) -> DecodedImage {
    rgba_to_bgra(&mut image.rgba);
    image
}

fn unoriented_target(physical: (f32, f32), orientation: Orientation) -> (f32, f32) {
    if orientation.swaps_axes() { (physical.1, physical.0) } else { physical }
}

#[derive(Clone)]
pub struct Display {
    pub render: Arc<RenderImage>,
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
    pub fn fits(
        &self,
        image: &DecodedImage,
        orientation: Orientation,
        physical: (f32, f32),
    ) -> bool {
        let target = unoriented_target(physical, orientation);
        let expected = downscaled_size((image.width, image.height), target);
        oriented_size(expected, orientation) == (self.width, self.height)
    }
}

pub fn prepare_display(
    image: &DecodedImage,
    orientation: Orientation,
    physical: (f32, f32),
    resample: Resample,
) -> Display {
    let source = oriented_size((image.width, image.height), orientation);
    let target = unoriented_target(physical, orientation);
    let scaled = downscaled(image, target, resample);
    let placed = match scaled {
        std::borrow::Cow::Owned(owned) if orientation == Orientation::Normal => {
            bgra_in_place(owned)
        }
        scaled => orient_in_order(&scaled, orientation, ChannelOrder::Bgra),
    };
    let buffer = RgbaImage::from_raw(placed.width, placed.height, placed.rgba)
        .expect("display buffer must match its dimensions");
    let render = Arc::new(RenderImage::new(vec![Frame::new(buffer)]));
    Display { render, width: placed.width, height: placed.height, source, resample }
}
