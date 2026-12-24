use std::path::Path;
use std::sync::LazyLock;
use std::time::Duration;

use ukiyo::image::{Dtype, Image, ImageView};
use ukiyo::{
    Animation, AnimationDecodeOptions, ImageFormat as UkiyoFormat, MirrorAxis, Orientation as UkiyoOrientation,
    decode_animation_as_with_options, decode_as, probe_animation_as, probe_as,
};

use super::{DecodeError, DecodeRequest, Decoded, DecodedImage, Frame, MAX_ANIMATION_BYTES, Orientation, has_extension};

pub struct UkiyoDecoder;

const BASE_FORMATS: &[UkiyoFormat] = &[
    UkiyoFormat::Avif,
    UkiyoFormat::Bmp,
    UkiyoFormat::Farbfeld,
    UkiyoFormat::Gif,
    UkiyoFormat::Hdr,
    UkiyoFormat::Ico,
    UkiyoFormat::Jpeg,
    UkiyoFormat::Jxl,
    UkiyoFormat::OpenExr,
    UkiyoFormat::Png,
    UkiyoFormat::Pnm,
    UkiyoFormat::Qoi,
    UkiyoFormat::Tga,
    UkiyoFormat::Tiff,
    UkiyoFormat::Webp,
];

const RAW_FORMATS: &[UkiyoFormat] = &[
    UkiyoFormat::Arw,
    UkiyoFormat::Cr2,
    UkiyoFormat::Cr3,
    UkiyoFormat::Crw,
    UkiyoFormat::Dcr,
    UkiyoFormat::Dng,
    UkiyoFormat::Erf,
    UkiyoFormat::Iiq,
    UkiyoFormat::Kdc,
    UkiyoFormat::Mos,
    UkiyoFormat::Mrw,
    UkiyoFormat::Nef,
    UkiyoFormat::Nrw,
    UkiyoFormat::Orf,
    UkiyoFormat::Pef,
    UkiyoFormat::Raf,
    UkiyoFormat::Rw2,
    UkiyoFormat::Sr2,
    UkiyoFormat::Srf,
    UkiyoFormat::Srw,
    UkiyoFormat::ThreeFr,
    UkiyoFormat::X3f,
];

static EXTENSIONS: LazyLock<Vec<&'static str>> = LazyLock::new(|| {
    let mut extensions: Vec<&'static str> =
        BASE_FORMATS.iter().chain(RAW_FORMATS.iter()).flat_map(|format| format.extensions().iter().copied()).collect();
    extensions.sort_unstable();
    extensions.dedup();
    extensions
});

fn format_for(path: &Path, bytes: &[u8]) -> Option<UkiyoFormat> {
    let format =
        UkiyoFormat::from_header(bytes).or_else(|| path.extension().and_then(|ext| ext.to_str()).and_then(UkiyoFormat::from_extension))?;
    (BASE_FORMATS.contains(&format) || RAW_FORMATS.contains(&format)).then_some(format)
}

fn request_format(req: &DecodeRequest<'_>) -> Option<UkiyoFormat> {
    format_for(req.path, req.bytes)
}

fn is_animation_format(format: UkiyoFormat) -> bool {
    matches!(format, UkiyoFormat::Avif | UkiyoFormat::Gif | UkiyoFormat::Jxl | UkiyoFormat::Png | UkiyoFormat::Webp)
}

fn map_codec_error(error: ukiyo::Error) -> DecodeError {
    DecodeError::Decode(error.to_string())
}

fn map_image_error(error: ukiyo::image::Error) -> DecodeError {
    DecodeError::Decode(error.to_string())
}

fn expand_contiguous(mut bytes: Vec<u8>, channels: usize, width: u32, height: u32) -> Result<DecodedImage, DecodeError> {
    if channels == 4 {
        return Ok(DecodedImage { width, height, rgba: bytes });
    }
    if !matches!(channels, 1..=3) {
        return Err(DecodeError::Decode(format!("unsupported channel count {channels}")));
    }
    let pixels = (width as usize).checked_mul(height as usize).ok_or_else(|| DecodeError::Decode("image dimensions overflow".into()))?;
    let expected = pixels.checked_mul(channels).ok_or_else(|| DecodeError::Decode("image dimensions overflow".into()))?;
    if bytes.len() != expected {
        return Err(DecodeError::Decode("image byte length does not match dimensions".into()));
    }
    let needed = pixels.saturating_mul(4);
    bytes.try_reserve_exact(needed.saturating_sub(bytes.len())).map_err(|_| DecodeError::Decode("image allocation failed".into()))?;
    // SAFETY: `needed` bytes are reserved and each reverse pass reads source bytes before overwriting them,
    // then writes every byte in the extended region.
    unsafe { bytes.set_len(needed) };
    for index in (0..pixels).rev() {
        let dst = index * 4;
        match channels {
            1 => {
                let gray = bytes[index];
                bytes[dst..dst + 4].copy_from_slice(&[gray, gray, gray, 255]);
            }
            2 => {
                let src = index * 2;
                let gray = bytes[src];
                let alpha = bytes[src + 1];
                bytes[dst..dst + 4].copy_from_slice(&[gray, gray, gray, alpha]);
            }
            _ => {
                let src = index * 3;
                let red = bytes[src];
                let green = bytes[src + 1];
                let blue = bytes[src + 2];
                bytes[dst..dst + 4].copy_from_slice(&[red, green, blue, 255]);
            }
        }
    }
    Ok(DecodedImage { width, height, rgba: bytes })
}

fn expand_view(view: &ImageView<'_>, channels: usize) -> Result<Vec<u8>, DecodeError> {
    let plane = view.plane::<u8>().map_err(map_image_error)?;
    let width = view.width() as usize;
    let pixels = width.checked_mul(view.height() as usize).ok_or_else(|| DecodeError::Decode("image dimensions overflow".into()))?;
    let mut rgba = Vec::new();
    rgba.try_reserve_exact(pixels.saturating_mul(4)).map_err(|_| DecodeError::Decode("image allocation failed".into()))?;
    rgba.resize(pixels.saturating_mul(4), 0);
    let (dst, _) = rgba.as_chunks_mut::<4>();
    for (row_index, row) in plane.rows().enumerate() {
        let start = row_index * width;
        let dst_row =
            dst.get_mut(start..start + width).ok_or_else(|| DecodeError::Decode("image plane has more rows than expected".into()))?;
        match channels {
            1 => {
                for (dst_px, &gray) in dst_row.iter_mut().zip(row) {
                    *dst_px = [gray, gray, gray, 255];
                }
            }
            2 => {
                for (dst_px, pixel) in dst_row.iter_mut().zip(row.as_chunks::<2>().0) {
                    *dst_px = [pixel[0], pixel[0], pixel[0], pixel[1]];
                }
            }
            3 => {
                for (dst_px, pixel) in dst_row.iter_mut().zip(row.as_chunks::<3>().0) {
                    *dst_px = [pixel[0], pixel[1], pixel[2], 255];
                }
            }
            4 => {
                for (dst_px, pixel) in dst_row.iter_mut().zip(row.as_chunks::<4>().0) {
                    *dst_px = *pixel;
                }
            }
            _ => return Err(DecodeError::Decode(format!("unsupported channel count {channels}"))),
        }
    }
    Ok(rgba)
}

fn channels_of(image: &Image) -> Result<usize, DecodeError> {
    if image.plane_count() != 1 {
        return Err(DecodeError::Decode(format!("expected a single plane, found {}", image.plane_count())));
    }
    usize::try_from(image.channels()).map_err(|_| DecodeError::Decode("channel count is too large".into()))
}

fn u8_to_decoded_image(image: Image) -> Result<DecodedImage, DecodeError> {
    let channels = channels_of(&image)?;
    let width = image.width();
    let height = image.height();
    if image.layout().is_contiguous() {
        let bytes = image.into_contiguous_bytes().ok_or_else(|| DecodeError::Decode("image is not contiguous u8 data".into()))?;
        return expand_contiguous(bytes, channels, width, height);
    }
    let rgba = expand_view(&image.as_view(), channels)?;
    Ok(DecodedImage { width, height, rgba })
}

fn to_decoded_image(image: Image) -> Result<DecodedImage, DecodeError> {
    if image.dtype() == Dtype::U8 {
        u8_to_decoded_image(image)
    } else {
        let converted = image.to_dtype(Dtype::U8).map_err(map_image_error)?;
        u8_to_decoded_image(converted)
    }
}

fn to_decoded_image_ref(image: &Image) -> Result<DecodedImage, DecodeError> {
    let channels = channels_of(image)?;
    let converted = if image.dtype() == Dtype::U8 { None } else { Some(image.to_dtype(Dtype::U8).map_err(map_image_error)?) };
    let source = converted.as_ref().unwrap_or(image);
    let view = source.as_view();
    let rgba = match source.channels() {
        4 => view.contiguous_bytes().map_or_else(|| expand_view(&view, channels), |bytes| Ok(bytes.to_vec()))?,
        _ => expand_view(&view, channels)?,
    };
    Ok(DecodedImage { width: source.width(), height: source.height(), rgba })
}

fn animation_byte_limit(info: &ukiyo::AnimationInfo) -> usize {
    let source_pixel_bytes = (info.channels as usize).saturating_mul(info.dtype.size());
    MAX_ANIMATION_BYTES.saturating_mul(source_pixel_bytes).checked_div(4).unwrap_or(0).min(MAX_ANIMATION_BYTES)
}

fn animation_to_decoded(animation: Animation) -> Result<Decoded, DecodeError> {
    let mut frames = Vec::with_capacity(animation.frame_count());
    for frame in animation.frames() {
        frames.push(Frame { image: to_decoded_image_ref(frame.image())?, delay: Duration::from_millis(u64::from(frame.delay_ms())) });
    }
    if frames.len() == 1 {
        let frame = frames.remove(0);
        Ok(Decoded::Still(frame.image))
    } else {
        Ok(Decoded::Animation(frames))
    }
}

fn to_reveal_orientation(orientation: UkiyoOrientation) -> Option<Orientation> {
    let rotation = match orientation.rotation_ccw_degrees {
        0 => Orientation::Normal,
        90 => Orientation::Rotate270,
        180 => Orientation::Rotate180,
        270 => Orientation::Rotate90,
        _ => return None,
    };
    let mapped = match (rotation, orientation.mirror) {
        (rotation, None) => rotation,
        (Orientation::Normal, Some(MirrorAxis::LeftRight)) => Orientation::FlipH,
        (Orientation::Normal, Some(MirrorAxis::TopBottom)) => Orientation::FlipV,
        (Orientation::Rotate90, Some(MirrorAxis::LeftRight)) => Orientation::Transpose,
        (Orientation::Rotate90, Some(MirrorAxis::TopBottom)) => Orientation::Transverse,
        (Orientation::Rotate180, Some(MirrorAxis::LeftRight)) => Orientation::FlipV,
        (Orientation::Rotate180, Some(MirrorAxis::TopBottom)) => Orientation::FlipH,
        (Orientation::Rotate270, Some(MirrorAxis::LeftRight)) => Orientation::Transverse,
        (Orientation::Rotate270, Some(MirrorAxis::TopBottom)) => Orientation::Transpose,
        _ => return None,
    };
    (mapped != Orientation::Normal).then_some(mapped)
}

impl UkiyoDecoder {
    pub fn extensions(&self) -> &'static [&'static str] {
        EXTENSIONS.as_slice()
    }

    pub fn probe_path(&self, path: &Path) -> bool {
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            return false;
        };
        has_extension(path, EXTENSIONS.as_slice()) && UkiyoFormat::from_extension(ext).is_some()
    }

    pub fn probe(&self, req: &DecodeRequest<'_>) -> bool {
        request_format(req).is_some()
    }

    pub fn decode(&self, req: &DecodeRequest<'_>) -> Result<Decoded, DecodeError> {
        let format = request_format(req).ok_or(DecodeError::UnsupportedFormat)?;
        if !is_animation_format(format) {
            let image = decode_as(req.bytes, format).map_err(map_codec_error)?;
            return Ok(Decoded::Still(to_decoded_image(image)?));
        }
        if matches!(format, UkiyoFormat::Avif | UkiyoFormat::Png | UkiyoFormat::Webp) {
            let info = probe_animation_as(req.bytes, format).map_err(map_codec_error)?;
            if info.frame_count <= 1 {
                let image = decode_as(req.bytes, format).map_err(map_codec_error)?;
                return Ok(Decoded::Still(to_decoded_image(image)?));
            }
            let options = AnimationDecodeOptions { max_frames: None, max_bytes: Some(animation_byte_limit(&info)) };
            let animation = decode_animation_as_with_options(req.bytes, format, options).map_err(map_codec_error)?;
            return animation_to_decoded(animation);
        }
        let options = AnimationDecodeOptions { max_frames: None, max_bytes: Some(MAX_ANIMATION_BYTES) };
        let animation = decode_animation_as_with_options(req.bytes, format, options).map_err(map_codec_error)?;
        animation_to_decoded(animation)
    }

    pub fn dimensions(&self, path: &Path, bytes: &[u8]) -> Option<(u32, u32)> {
        let format = format_for(path, bytes)?;
        let info = probe_animation_as(bytes, format).ok()?;
        let orientation = if format == UkiyoFormat::Avif {
            to_reveal_orientation(info.orientation).unwrap_or(Orientation::Normal)
        } else {
            super::exif_orientation(bytes)
        };
        if orientation.swaps_axes() { Some((info.height, info.width)) } else { Some((info.width, info.height)) }
    }

    pub fn orientation(&self, req: &DecodeRequest<'_>) -> Option<Orientation> {
        let format = request_format(req)?;
        if format != UkiyoFormat::Avif {
            return None;
        }
        let info = probe_as(req.bytes, format).ok()?;
        to_reveal_orientation(info.orientation)
    }
}
