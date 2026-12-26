mod preview;
mod psd;
mod svg;
mod ukiyo_decoder;

use std::borrow::Cow;
use std::io::Read;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use super::tiles::TiledImage;

pub use svg::Fonts;

pub const MAX_ANIMATION_BYTES: usize = 512 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct DecodedImage {
    pub pixels: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub channels: u8,
}

impl DecodedImage {
    pub fn new(pixels: Vec<u8>, width: u32, height: u32, channels: u8) -> Self {
        Self { pixels, width, height, channels }
    }

    pub fn rgba_cow(&self) -> Cow<'_, [u8]> {
        if self.channels == 4 {
            return Cow::Borrowed(&self.pixels);
        }
        let pixels = (self.width as usize).saturating_mul(self.height as usize);
        let mut rgba = Vec::with_capacity(pixels.saturating_mul(4));
        match self.channels {
            1 => {
                for &gray in &self.pixels {
                    rgba.extend_from_slice(&[gray, gray, gray, 255]);
                }
            }
            2 => {
                for pixel in self.pixels.as_chunks::<2>().0 {
                    rgba.extend_from_slice(&[pixel[0], pixel[0], pixel[0], pixel[1]]);
                }
            }
            3 => {
                for pixel in self.pixels.as_chunks::<3>().0 {
                    rgba.extend_from_slice(&[pixel[0], pixel[1], pixel[2], 255]);
                }
            }
            _ => rgba.extend_from_slice(&self.pixels),
        }
        Cow::Owned(rgba)
    }
}

#[derive(Debug, Clone)]
pub struct Frame {
    pub image: DecodedImage,
    pub delay: Duration,
}

#[derive(Debug, Clone)]
pub enum Decoded {
    Still(DecodedImage),
    Animation(Vec<Frame>),
}

impl Decoded {
    pub fn still(image: DecodedImage) -> Self {
        Self::Still(image)
    }

    pub fn frame_count(&self) -> usize {
        match self {
            Self::Still(_) => 1,
            Self::Animation(frames) => frames.len(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Orientation {
    Normal,
    FlipH,
    Rotate180,
    FlipV,
    Transpose,
    Rotate90,
    Transverse,
    Rotate270,
}

impl Orientation {
    pub fn swaps_axes(self) -> bool {
        matches!(self, Self::Rotate90 | Self::Rotate270 | Self::Transpose | Self::Transverse)
    }
}

#[derive(Debug, Clone)]
pub struct DecodeRequest<'a> {
    pub path: &'a Path,
    pub bytes: &'a [u8],
    pub target_width: u32,
    pub target_height: u32,
}

#[derive(Debug, Clone)]
pub struct DecodeOutput {
    pub decoded: Decoded,
    pub orientation: Orientation,
    pub resolution_dependent: bool,
    pub source_size: (u32, u32),
    pub is_preview: bool,
    pub tiled: Option<Arc<TiledImage>>,
}

impl DecodeOutput {
    pub fn full(decoded: Decoded, orientation: Orientation, resolution_dependent: bool) -> Self {
        let source_size = match &decoded {
            Decoded::Still(image) => (image.width, image.height),
            Decoded::Animation(frames) => frames.first().map_or((0, 0), |frame| (frame.image.width, frame.image.height)),
        };
        Self { decoded, orientation, resolution_dependent, source_size, is_preview: false, tiled: None }
    }

    pub fn preview(decoded: DecodedImage, orientation: Orientation, source_size: (u32, u32), tiled: Option<Arc<TiledImage>>) -> Self {
        Self { decoded: Decoded::Still(decoded), orientation, resolution_dependent: true, source_size, is_preview: true, tiled }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum DecodeError {
    #[error("unsupported image format")]
    UnsupportedFormat,
    #[error("no decoder matched this file")]
    NoDecoder,
    #[error("{0}")]
    Decode(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

pub fn has_extension(path: &Path, allowed: &[&str]) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    allowed.iter().any(|want| ext.eq_ignore_ascii_case(want))
}

pub struct DecoderSet {
    fonts: Arc<Fonts>,
    pool: Option<rayon::ThreadPool>,
    thumb_pool: Option<rayon::ThreadPool>,
}

fn decoder_pool_threads() -> usize {
    std::thread::available_parallelism().map_or(1, |n| (n.get() / 2).clamp(2, 4))
}

fn thumbnail_pool_threads() -> usize {
    std::thread::available_parallelism().map_or(1, |n| (n.get() / 4).clamp(1, 2))
}

fn build_pool(threads: usize, prefix: &str) -> Option<rayon::ThreadPool> {
    rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .thread_name({
            let prefix = prefix.to_owned();
            move |index| format!("{prefix}-{index}")
        })
        .build()
        .map_err(|e| log::warn!("failed to build {prefix} thread pool: {e}"))
        .ok()
}

impl DecoderSet {
    pub fn new(fonts: Arc<Fonts>) -> Self {
        let pool = build_pool(decoder_pool_threads(), "reveal-decode");
        let thumb_pool = build_pool(thumbnail_pool_threads(), "reveal-thumb-decode");
        Self { fonts, pool, thumb_pool }
    }

    pub fn parallelism(&self) -> usize {
        if self.pool.is_some() { decoder_pool_threads() } else { 1 }
    }

    pub fn thumbnail_workers(&self) -> usize {
        if self.thumb_pool.is_some() { thumbnail_pool_threads() } else { 1 }
    }

    pub fn install<R: Send>(&self, f: impl FnOnce() -> R + Send) -> R {
        match self.pool.as_ref() {
            Some(pool) => pool.install(f),
            None => f(),
        }
    }

    pub(crate) fn install_thumbnail<R: Send>(&self, f: impl FnOnce() -> R + Send) -> R {
        match self.thumb_pool.as_ref() {
            Some(pool) => pool.install(f),
            None => f(),
        }
    }

    pub(crate) fn decode_inner(&self, req: &DecodeRequest<'_>) -> Result<DecodeOutput, DecodeError> {
        if svg::SvgDecoder::probe(req) {
            let decoded = svg::SvgDecoder.decode(req, &self.fonts)?;
            let orientation = exif_orientation(req.bytes);
            return Ok(DecodeOutput::full(decoded, orientation, true));
        }
        if ukiyo_decoder::UkiyoDecoder.probe(req) {
            if let Some(output) = ukiyo_decoder::UkiyoDecoder.preview(req) {
                return Ok(output);
            }
            let decoded = ukiyo_decoder::UkiyoDecoder.decode(req)?;
            let orientation = ukiyo_decoder::UkiyoDecoder.orientation(req).unwrap_or_else(|| exif_orientation(req.bytes));
            return Ok(DecodeOutput::full(decoded, orientation, false));
        }
        if psd::PsdDecoder::probe(req) {
            let decoded = psd::PsdDecoder.decode(req)?;
            let orientation = exif_orientation(req.bytes);
            return Ok(DecodeOutput::full(decoded, orientation, false));
        }
        Err(DecodeError::NoDecoder)
    }

    pub fn decode(&self, req: &DecodeRequest<'_>) -> Result<DecodeOutput, DecodeError> {
        self.install(|| self.decode_inner(req))
    }

    pub fn is_supported(path: &Path) -> bool {
        has_extension(path, svg::SVG_EXTENSIONS) || has_extension(path, psd::PSD_EXTENSIONS) || ukiyo_decoder::UkiyoDecoder.probe_path(path)
    }

    pub fn supported_extensions() -> Vec<&'static str> {
        let mut list: Vec<&'static str> = svg::SVG_EXTENSIONS
            .iter()
            .chain(psd::PSD_EXTENSIONS.iter())
            .chain(ukiyo_decoder::UkiyoDecoder.extensions().iter())
            .copied()
            .collect();
        list.sort_unstable();
        list.dedup();
        list
    }
}

fn orientation_from_exif(exif: &exif::Exif) -> Orientation {
    let Some(field) = exif.get_field(exif::Tag::Orientation, exif::In::PRIMARY) else {
        return Orientation::Normal;
    };
    match field.value.get_uint(0) {
        Some(2) => Orientation::FlipH,
        Some(3) => Orientation::Rotate180,
        Some(4) => Orientation::FlipV,
        Some(5) => Orientation::Transpose,
        Some(6) => Orientation::Rotate90,
        Some(7) => Orientation::Transverse,
        Some(8) => Orientation::Rotate270,
        _ => Orientation::Normal,
    }
}

pub fn exif_orientation(bytes: &[u8]) -> Orientation {
    let mut cursor = std::io::Cursor::new(bytes);
    let reader = exif::Reader::new();
    let Ok(exif) = reader.read_from_container(&mut cursor) else {
        return Orientation::Normal;
    };
    orientation_from_exif(&exif)
}

const PROBE_READ_LIMIT: u64 = 512 * 1024;

fn read_probe_bytes(path: &Path) -> Option<Vec<u8>> {
    let file = std::fs::File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take(PROBE_READ_LIMIT).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

fn svg_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let text = String::from_utf8_lossy(&bytes[..bytes.len().min(64 * 1024)]);
    let start = text.find("<svg")?;
    let end = start + text[start..].find('>')?;
    let tag = &text[start..end];
    let attr = |name: &str| -> Option<&str> {
        let needle = format!("{name}=");
        let pos = tag.find(&needle)? + needle.len();
        let rest = tag[pos..].trim_start();
        let quote = rest.chars().next()?;
        if quote != '"' && quote != '\'' {
            return None;
        }
        let value = &rest[1..];
        let close = value.find(quote)?;
        Some(&value[..close])
    };
    let number = |value: &str| -> Option<f32> {
        let end = value.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == '+')).unwrap_or(value.len());
        value[..end].parse::<f32>().ok().filter(|n| n.is_finite() && *n > 0.0)
    };
    if let Some(view_box) = attr("viewBox") {
        let values: Vec<f32> =
            view_box.split(|c: char| c == ',' || c.is_whitespace()).filter_map(|part| part.parse::<f32>().ok()).collect();
        if values.len() == 4 && values[2] > 0.0 && values[3] > 0.0 {
            let scale = 10_000.0 / values[2].max(values[3]);
            return Some(((values[2] * scale).round().max(1.0) as u32, (values[3] * scale).round().max(1.0) as u32));
        }
    }
    let width = attr("width").and_then(number)?;
    let height = attr("height").and_then(number)?;
    Some(((width * 100.0).round().max(1.0) as u32, (height * 100.0).round().max(1.0) as u32))
}

fn psd_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 22 || &bytes[..4] != b"8BPS" {
        return None;
    }
    let height = u32::from_be_bytes([bytes[14], bytes[15], bytes[16], bytes[17]]);
    let width = u32::from_be_bytes([bytes[18], bytes[19], bytes[20], bytes[21]]);
    (width > 0 && height > 0).then_some((width, height))
}

fn tiff_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 8 {
        return None;
    }
    let little = match &bytes[..2] {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let read_u16 = |offset: usize| -> Option<u32> {
        let data: [u8; 2] = bytes.get(offset..offset + 2)?.try_into().ok()?;
        Some(if little { u16::from_le_bytes(data) } else { u16::from_be_bytes(data) } as u32)
    };
    let read_u32 = |offset: usize| -> Option<u32> {
        let data: [u8; 4] = bytes.get(offset..offset + 4)?.try_into().ok()?;
        Some(if little { u32::from_le_bytes(data) } else { u32::from_be_bytes(data) })
    };
    if read_u16(2)? != 42 {
        return None;
    }
    let ifd = read_u32(4)? as usize;
    let count = read_u16(ifd)? as usize;
    let mut width = None;
    let mut height = None;
    let mut orientation = 1u32;
    for index in 0..count {
        let entry = ifd + 2 + index * 12;
        if entry + 12 > bytes.len() {
            break;
        }
        let tag = read_u16(entry)?;
        let kind = read_u16(entry + 2)?;
        let value = if kind == 3 { read_u16(entry + 8)? } else { read_u32(entry + 8)? };
        match tag {
            256 => width = Some(value),
            257 => height = Some(value),
            274 => orientation = value,
            _ => {}
        }
    }
    let (width, height) = (width?, height?);
    if width == 0 || height == 0 {
        return None;
    }
    if matches!(orientation, 5..=8) { Some((height, width)) } else { Some((width, height)) }
}

fn slow_probe_extension(path: &Path) -> bool {
    let extension = path.extension().and_then(|ext| ext.to_str()).unwrap_or_default().to_ascii_lowercase();
    matches!(
        extension.as_str(),
        "tif"
            | "tiff"
            | "arw"
            | "cr2"
            | "cr3"
            | "crw"
            | "dcr"
            | "dng"
            | "erf"
            | "iiq"
            | "kdc"
            | "mos"
            | "mrw"
            | "nef"
            | "nrw"
            | "orf"
            | "pef"
            | "raf"
            | "rw2"
            | "sr2"
            | "srf"
            | "srw"
            | "3fr"
            | "x3f"
            | "exr"
            | "jxl"
    )
}

fn is_tiff_like(path: &Path) -> bool {
    let extension = path.extension().and_then(|ext| ext.to_str()).unwrap_or_default().to_ascii_lowercase();
    matches!(
        extension.as_str(),
        "tif"
            | "tiff"
            | "arw"
            | "cr2"
            | "dcr"
            | "dng"
            | "erf"
            | "iiq"
            | "kdc"
            | "mos"
            | "mrw"
            | "nef"
            | "nrw"
            | "pef"
            | "rw2"
            | "sr2"
            | "srf"
            | "srw"
    )
}

pub fn probe_dimensions(path: &Path) -> Option<(u32, u32)> {
    let bytes = read_probe_bytes(path)?;
    let (width, height) = if has_extension(path, svg::SVG_EXTENSIONS) {
        svg_dimensions(&bytes)?
    } else if has_extension(path, psd::PSD_EXTENSIONS) || bytes.get(..4) == Some(b"8BPS") {
        psd_dimensions(&bytes)?
    } else if is_tiff_like(path) || bytes.get(..4).is_some_and(|magic| magic == b"II*\0" || magic == b"MM\0*") {
        tiff_dimensions(&bytes)?
    } else if slow_probe_extension(path) {
        return None;
    } else {
        ukiyo_decoder::UkiyoDecoder.dimensions(path, &bytes)?
    };
    (width > 0 && height > 0).then_some((width, height))
}
