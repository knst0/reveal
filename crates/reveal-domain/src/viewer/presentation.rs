use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::super::cache::CachedImage;
use super::super::color::RgbaColor;
use super::super::decode::{DecodeOutput, Decoded, DecodedImage, Orientation};
use super::super::geometry::{RenderConfig, Resample, ViewState};
use super::super::image_ops::{
    Display, fit_factor_to_budget, loupe_oriented, magnify_aligned_crop, magnify_crop_oriented, oriented_size, sample_color,
    scale_crop_to_base,
};
use super::super::tiles::TileRequest;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    File,
    Clipboard,
}

pub struct Magnified {
    factor: u32,
    crop: (f32, f32, f32, f32),
    source_crop: (u32, u32, u32, u32),
    display: Arc<Display>,
}

pub struct Detail {
    request: TileRequest,
    crop: (f32, f32, f32, f32),
    display: Arc<Display>,
}

pub struct Prepared {
    pub path: PathBuf,
    pub output: Arc<DecodeOutput>,
    pub origin: Origin,
    pub display: Option<Arc<Display>>,
    pub display_render: Option<RenderConfig>,
    pub intrinsic: (f32, f32),
    pub source: (u32, u32),
    preview: bool,
    magnified: Option<Magnified>,
    detail: Option<Detail>,
    detail_pending: Option<(TileRequest, (f32, f32, f32, f32))>,
}

impl Prepared {
    fn from_cached(path: &Path, entry: &CachedImage, origin: Origin, view: &ViewState) -> Self {
        let output = entry.output.clone();
        let source = oriented_size(output.source_size, output.orientation);
        let dpr = view.dpr();
        let (display, display_render) = match (&output.decoded, entry.display.as_ref()) {
            (Decoded::Still(_), Some(cached)) => (Some(cached.display.clone()), Some(cached.render)),
            _ => (None, None),
        };
        let intrinsic = match &display {
            Some(display) => (display.width as f32 / dpr, display.height as f32 / dpr),
            None => (source.0 as f32 / dpr, source.1 as f32 / dpr),
        };
        let preview = output.is_preview;
        Self {
            path: path.to_path_buf(),
            output,
            origin,
            display,
            display_render,
            intrinsic,
            source,
            preview,
            magnified: None,
            detail: None,
            detail_pending: None,
        }
    }

    fn set_display(&mut self, display: Arc<Display>, render: RenderConfig, dpr: f32) {
        self.intrinsic = (display.width as f32 / dpr, display.height as f32 / dpr);
        self.display = Some(display);
        self.display_render = Some(render);
        self.preview = self.output.is_preview;
        self.magnified = None;
        self.detail = None;
        self.detail_pending = None;
    }
}

pub struct Presentation {
    current: Option<Prepared>,
}

impl Default for Presentation {
    fn default() -> Self {
        Self::new()
    }
}

impl Presentation {
    pub fn new() -> Self {
        Self { current: None }
    }

    pub fn current_path(&self) -> Option<&Path> {
        self.current.as_ref().map(|c| c.path.as_path())
    }

    pub fn current_file(&self) -> Option<&Path> {
        self.current.as_ref().filter(|c| c.origin == Origin::File).map(|c| c.path.as_path())
    }

    pub fn current_origin(&self) -> Option<Origin> {
        self.current.as_ref().map(|c| c.origin.clone())
    }

    pub fn has_current(&self) -> bool {
        self.current.is_some()
    }

    pub fn clear_current(&mut self) {
        self.current = None;
    }

    pub fn drop_magnification(&mut self) {
        if let Some(current) = self.current.as_mut() {
            current.magnified = None;
            current.detail = None;
            current.detail_pending = None;
        }
    }

    pub fn current_output(&self) -> Option<Arc<DecodeOutput>> {
        self.current.as_ref().map(|c| c.output.clone())
    }

    pub fn current_intrinsic(&self) -> (f32, f32) {
        self.current.as_ref().map_or((0.0, 0.0), |c| c.intrinsic)
    }

    pub fn current_source_size(&self) -> (u32, u32) {
        self.current.as_ref().map_or((0, 0), |c| c.source)
    }

    pub fn current_display(&self) -> Option<Arc<Display>> {
        self.current.as_ref().and_then(|c| c.display.clone())
    }

    pub fn is_renderable(&self) -> bool {
        match self.current.as_ref() {
            None => false,
            Some(current) => match &current.output.decoded {
                Decoded::Still(_) => current.display.is_some(),
                Decoded::Animation(_) => true,
            },
        }
    }

    pub fn is_animated(&self) -> bool {
        matches!(self.current.as_ref().map(|c| &c.output.decoded), Some(Decoded::Animation(frames)) if frames.len() > 1)
    }

    pub fn original_zoom(&self, view: &ViewState) -> f32 {
        let Some(current) = self.current.as_ref() else {
            return 1.0;
        };
        if current.intrinsic.0 <= 0.0 || current.source.0 == 0 {
            return 1.0;
        }
        current.source.0 as f32 / (current.intrinsic.0 * view.dpr())
    }

    pub fn present(&mut self, path: &Path, entry: Option<&CachedImage>, origin: Origin, view: &ViewState) -> bool {
        let Some(entry) = entry else {
            return false;
        };
        self.current = Some(Prepared::from_cached(path, entry, origin, view));
        true
    }

    pub fn present_preview(&mut self, path: &Path, display: Arc<Display>, source: (u32, u32), origin: Origin, view: &ViewState) -> bool {
        if display.width == 0 || display.height == 0 {
            return false;
        }
        let mut rgba = vec![0u8; display.bgra.len()];
        for (dst, src) in rgba.as_chunks_mut::<4>().0.iter_mut().zip(display.bgra.as_chunks::<4>().0) {
            dst[0] = src[2];
            dst[1] = src[1];
            dst[2] = src[0];
            dst[3] = src[3];
        }
        let (width, height) = (display.width, display.height);
        let output = Arc::new(DecodeOutput::preview(DecodedImage::new(rgba, width, height, 4), Orientation::Normal, source, None));
        let dpr = view.dpr();
        let intrinsic = (width as f32 / dpr, height as f32 / dpr);
        let display_render = view.render_config();
        self.current = Some(Prepared {
            path: path.to_path_buf(),
            output,
            origin,
            display: Some(display),
            display_render: Some(display_render),
            intrinsic,
            source,
            preview: true,
            magnified: None,
            detail: None,
            detail_pending: None,
        });
        true
    }

    pub fn current_is_preview(&self) -> bool {
        self.current.as_ref().is_some_and(|current| current.preview)
    }

    pub fn mark_current_preview(&mut self) -> bool {
        let Some(current) = self.current.as_mut() else {
            return false;
        };
        current.preview = true;
        true
    }

    pub fn current_mut(&mut self) -> Option<&mut Prepared> {
        self.current.as_mut()
    }

    pub fn adopt_entry(&mut self, output: Arc<DecodeOutput>, display: Arc<Display>, render: RenderConfig, dpr: f32) -> bool {
        let Some(current) = self.current.as_mut() else {
            return false;
        };
        let same_output = Arc::ptr_eq(&current.output, &output);
        if same_output && current.display_render == Some(render) && current.display.as_ref().is_some_and(|d| Arc::ptr_eq(d, &display)) {
            return false;
        }
        current.source = oriented_size(output.source_size, output.orientation);
        current.output = output;
        current.set_display(display, render, dpr);
        true
    }

    pub fn render_crop(&self) -> Option<(f32, f32, f32, f32)> {
        self.current.as_ref()?.magnified.as_ref().map(|m| m.crop)
    }

    fn sync_magnification(&mut self, view: &ViewState) {
        let zoom = view.transform.zoom * view.dpr();
        let transform = view.transform;
        let viewport = view.viewport;
        let resample = view.resample;
        let Some(current) = self.current.as_mut() else {
            return;
        };
        let Decoded::Still(image) = &current.output.decoded else {
            current.magnified = None;
            return;
        };
        if current.preview || current.display.is_none() || current.intrinsic.0 <= 0.0 || current.source.0 == 0 {
            current.magnified = None;
            return;
        }
        let Some(crop) = transform.visible_source_rect(current.intrinsic, viewport) else {
            current.magnified = None;
            return;
        };
        if view.transform.zoom <= 1.0 {
            current.magnified = None;
            return;
        }
        let base_scale = (current.source.0 as f32 / current.intrinsic.0).max(1.0);
        let needed = zoom / base_scale;
        let factor = if resample == Resample::Nearest && needed.is_finite() && needed > 0.0 {
            (needed.ceil() as u32).clamp(1, u32::from(u16::MAX))
        } else {
            1
        };
        let src_crop = scale_crop_to_base(crop, current.intrinsic, current.source);
        let factor = fit_factor_to_budget(src_crop, factor);
        if current.magnified.as_ref().is_some_and(|m| {
            m.factor == factor
                && src_crop.0 >= m.source_crop.0
                && src_crop.1 >= m.source_crop.1
                && src_crop.0 + src_crop.2 <= m.source_crop.0 + m.source_crop.2
                && src_crop.1 + src_crop.3 <= m.source_crop.1 + m.source_crop.3
        }) {
            return;
        }
        let source = current.source;
        let aligned = magnify_aligned_crop(src_crop, source, factor);
        match magnify_crop_oriented(image, current.output.orientation, aligned, factor) {
            Some(mut display) => {
                display.resample = resample;
                let intrinsic = current.intrinsic;
                let scale_x = intrinsic.0 / source.0 as f32;
                let scale_y = intrinsic.1 / source.1 as f32;
                let crop = (aligned.0 as f32 * scale_x, aligned.1 as f32 * scale_y, aligned.2 as f32 * scale_x, aligned.3 as f32 * scale_y);
                current.magnified = Some(Magnified { factor, crop, source_crop: aligned, display: Arc::new(display) });
            }
            None => current.magnified = None,
        }
    }

    fn detail_target(current: &Prepared, view: &ViewState) -> Option<(TileRequest, (f32, f32, f32, f32))> {
        current.output.tiled.as_ref()?;
        let Decoded::Still(image) = &current.output.decoded else {
            return None;
        };
        if current.display.is_none() || current.intrinsic.0 <= 0.0 || current.intrinsic.1 <= 0.0 {
            return None;
        }
        let dpr = view.dpr();
        let preview_oriented = oriented_size((image.width, image.height), current.output.orientation);
        let render_width = current.intrinsic.0 * view.transform.zoom * dpr;
        let render_height = current.intrinsic.1 * view.transform.zoom * dpr;
        let ratio = (render_width / preview_oriented.0.max(1) as f32).max(render_height / preview_oriented.1.max(1) as f32);
        if ratio <= 1.15 {
            return None;
        }
        let crop = view.transform.visible_source_rect(current.intrinsic, view.viewport)?;
        let src_crop = scale_crop_to_base(crop, current.intrinsic, current.source);
        if u64::from(src_crop.2) * u64::from(src_crop.3) > 16_000_000 {
            return None;
        }
        let out_width = (crop.2 as f32 * view.transform.zoom * dpr).round().max(1.0) as u32;
        let out_height = (crop.3 as f32 * view.transform.zoom * dpr).round().max(1.0) as u32;
        let request = TileRequest { crop: src_crop, out_width, out_height, resample: view.resample };
        Some((request, (crop.0 as f32, crop.1 as f32, crop.2 as f32, crop.3 as f32)))
    }

    pub fn detail_need(&mut self, view: &ViewState) -> Option<TileRequest> {
        let current = self.current.as_mut()?;
        let Some((request, crop)) = Self::detail_target(current, view) else {
            current.detail = None;
            current.detail_pending = None;
            return None;
        };
        if current.detail.as_ref().is_some_and(|detail| detail.request == request) {
            current.detail_pending = None;
            return None;
        }
        if current.detail_pending.as_ref().is_some_and(|(pending, _)| *pending == request) {
            return None;
        }
        current.detail = None;
        current.detail_pending = Some((request, crop));
        Some(request)
    }

    pub fn apply_detail(&mut self, path: &Path, request: TileRequest, display: Arc<Display>) -> bool {
        let Some(current) = self.current.as_mut() else {
            return false;
        };
        if current.path != path {
            return false;
        }
        let Some((pending, crop)) = current.detail_pending else {
            return false;
        };
        if pending != request {
            return false;
        }
        current.detail_pending = None;
        current.detail = Some(Detail { request, crop, display });
        true
    }

    pub fn clear_detail_pending(&mut self, path: &Path, request: TileRequest) {
        if let Some(current) = self.current.as_mut()
            && current.path == path
            && current.detail_pending.as_ref().is_some_and(|(pending, _)| *pending == request)
        {
            current.detail_pending = None;
        }
    }

    pub fn render_display(&mut self, view: &ViewState) -> Option<RenderFrame> {
        self.sync_magnification(view);
        let current = self.current.as_ref()?;
        match &current.output.decoded {
            Decoded::Still(_) => {
                let (display, crop) = if let Some(detail) = &current.detail {
                    (detail.display.clone(), Some(detail.crop))
                } else {
                    match &current.magnified {
                        Some(m) => (m.display.clone(), Some(m.crop)),
                        None => (current.display.clone()?, None),
                    }
                };
                Some(RenderFrame {
                    source: RenderSource::Still(display),
                    intrinsic: current.intrinsic,
                    transform: view.transform,
                    crop,
                    frame_index: 0,
                })
            }
            Decoded::Animation(_) => Some(RenderFrame {
                source: RenderSource::Animation { output: current.output.clone(), frame_index: 0 },
                intrinsic: current.intrinsic,
                transform: view.transform,
                crop: None,
                frame_index: 0,
            }),
        }
    }

    fn current_frame(&self, frame_index: usize) -> Option<(&DecodedImage, Orientation)> {
        let current = self.current.as_ref()?;
        match &current.output.decoded {
            Decoded::Still(image) => Some((image, current.output.orientation)),
            Decoded::Animation(frames) => {
                let frame = frames.get(frame_index.min(frames.len().saturating_sub(1)))?;
                Some((&frame.image, current.output.orientation))
            }
        }
    }

    pub fn sample_color(&self, ox: u32, oy: u32, frame_index: usize) -> Option<RgbaColor> {
        let (image, orientation) = self.current_frame(frame_index)?;
        let (iw, ih) = oriented_size((image.width, image.height), orientation);
        let source = self.current.as_ref().map_or((iw, ih), |current| current.source);
        let sx = ox.min(source.0.saturating_sub(1)).saturating_mul(iw) / source.0.max(1);
        let sy = oy.min(source.1.saturating_sub(1)).saturating_mul(ih) / source.1.max(1);
        sample_color(image, orientation, sx, sy)
    }

    pub fn loupe(&self, center: (u32, u32), cells: u32, out_px: u32, frame_index: usize) -> Option<Arc<Display>> {
        let (image, orientation) = self.current_frame(frame_index)?;
        let (iw, ih) = oriented_size((image.width, image.height), orientation);
        let source = self.current.as_ref().map_or((iw, ih), |current| current.source);
        let cx = center.0.min(source.0.saturating_sub(1)).saturating_mul(iw) / source.0.max(1);
        let cy = center.1.min(source.1.saturating_sub(1)).saturating_mul(ih) / source.1.max(1);
        let cell_pixels = cells.max(1).saturating_mul(iw.max(ih)) / source.0.max(source.1).max(1);
        loupe_oriented(image, orientation, (cx, cy), cell_pixels.max(1), out_px).map(Arc::new)
    }

    pub fn current_oriented_image(&self, frame_index: usize) -> Option<DecodedImage> {
        let (image, orientation) = self.current_frame(frame_index)?;
        Some(super::super::image_ops::orient_rgba(image, orientation))
    }
}

pub enum RenderSource {
    Still(Arc<Display>),
    Animation { output: Arc<DecodeOutput>, frame_index: usize },
}

pub struct RenderFrame {
    pub source: RenderSource,
    pub intrinsic: (f32, f32),
    pub transform: super::super::geometry::ViewTransform,
    pub crop: Option<(f32, f32, f32, f32)>,
    pub frame_index: usize,
}
