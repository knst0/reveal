use std::io::Cursor;

use super::DecodedImage;

const PREVIEW_MIN_PIXELS: u64 = 16_000_000;
const SAMPLE_GRID: usize = 2;

fn horizontal_sample<const C: usize>(width: usize, out_width: usize, scale: f64, data: &[u8], output: &mut [f32]) {
    let rows = data.as_chunks::<C>().0;
    let step_base = scale / SAMPLE_GRID as f64;
    let inv = 1.0 / SAMPLE_GRID as f32;
    for out_x in 0..out_width {
        let left = out_x as f64 * scale;
        let mut accum = [0.0f32; C];
        for sample in 0..SAMPLE_GRID {
            let index = ((left + (sample as f64 + 0.5) * step_base).floor() as usize).min(width - 1);
            let pixel = rows[index];
            for channel in 0..C {
                accum[channel] += f32::from(pixel[channel]);
            }
        }
        let dst = out_x * C;
        for channel in 0..C {
            output[dst + channel] = accum[channel] * inv;
        }
    }
}

fn horizontal_dispatch(width: usize, out_width: usize, scale: f64, data: &[u8], channels: usize, output: &mut [f32]) {
    match channels {
        1 => horizontal_sample::<1>(width, out_width, scale, data, output),
        2 => horizontal_sample::<2>(width, out_width, scale, data, output),
        3 => horizontal_sample::<3>(width, out_width, scale, data, output),
        _ => horizontal_sample::<4>(width, out_width, scale, data, output),
    }
}

pub fn eligible_png(width: u32, height: u32, target: (u32, u32)) -> bool {
    let pixels = u64::from(width) * u64::from(height);
    pixels >= PREVIEW_MIN_PIXELS && (target.0 < width || target.1 < height)
}

pub fn eligible_jpeg(width: u32, height: u32, target: (u32, u32)) -> bool {
    eligible_png(width, height, target)
}

pub fn png(bytes: &[u8], out_width: u32, out_height: u32) -> Option<DecodedImage> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let info = reader.info();
    if info.animation_control().is_some() || info.interlaced {
        return None;
    }
    let (width, height) = info.size();
    let (color, bit_depth) = reader.output_color_type();
    if bit_depth != png::BitDepth::Eight {
        return None;
    }
    let channels = color.samples();
    let out_width = out_width.max(1).min(width);
    let out_height = out_height.max(1).min(height);
    if out_width >= width && out_height >= height {
        return None;
    }
    let horizontal_scale = width as f64 / out_width as f64;
    let vertical_scale = height as f64 / out_height as f64;
    let row_len = out_width as usize * channels;
    let mut sample_rows = Vec::with_capacity(out_height as usize * SAMPLE_GRID);
    for out_y in 0..out_height {
        for sample in 0..SAMPLE_GRID {
            let row = ((out_y as f64 + (sample as f64 + 0.5) / SAMPLE_GRID as f64) * vertical_scale).floor() as u32;
            sample_rows.push(row.min(height - 1));
        }
    }
    let mut row_source = vec![0.0f32; row_len];
    let mut accum = vec![0.0f32; row_len];
    let mut output = vec![0u8; row_len * out_height as usize];
    let mut sample_index = 0usize;
    let mut current_out_y: Option<usize> = None;
    let mut y = 0usize;
    while let Ok(Some(row)) = reader.next_row() {
        let data = row.data();
        let expected = width as usize * channels;
        if data.len() < expected {
            return None;
        }
        while sample_index < sample_rows.len() && sample_rows[sample_index] as usize == y {
            let out_y = sample_index / SAMPLE_GRID;
            if current_out_y.is_some_and(|current| current != out_y) {
                if let Some(previous) = current_out_y {
                    let scale = 1.0 / SAMPLE_GRID as f32;
                    for (slot, value) in output[previous * row_len..(previous + 1) * row_len].iter_mut().zip(&accum) {
                        *slot = (value * scale + 0.5).clamp(0.0, 255.0) as u8;
                    }
                }
                accum.fill(0.0);
            }
            current_out_y = Some(out_y);
            horizontal_dispatch(width as usize, out_width as usize, horizontal_scale, data, channels, &mut row_source);
            for (slot, value) in accum.iter_mut().zip(&row_source) {
                *slot += *value;
            }
            sample_index += 1;
            if sample_index.is_multiple_of(SAMPLE_GRID) {
                let scale = 1.0 / SAMPLE_GRID as f32;
                for (slot, value) in output[out_y * row_len..(out_y + 1) * row_len].iter_mut().zip(&accum) {
                    *slot = (value * scale + 0.5).clamp(0.0, 255.0) as u8;
                }
                accum.fill(0.0);
                current_out_y = None;
            }
        }
        if sample_index >= sample_rows.len() {
            break;
        }
        y += 1;
    }
    if sample_index < sample_rows.len() {
        return None;
    }
    Some(DecodedImage::new(output, out_width, out_height, channels as u8))
}

pub fn jpeg(bytes: &[u8], requested_width: u16, requested_height: u16) -> Option<DecodedImage> {
    let mut decoder = jpeg_decoder::Decoder::new(Cursor::new(bytes));
    let (out_width, out_height) = decoder.scale(requested_width, requested_height).ok()?;
    let pixels = decoder.decode().ok()?;
    let info = decoder.info()?;
    let channels = match info.pixel_format {
        jpeg_decoder::PixelFormat::L8 => 1u8,
        jpeg_decoder::PixelFormat::RGB24 => 3u8,
        _ => return None,
    };
    Some(DecodedImage::new(pixels, u32::from(out_width), u32::from(out_height), channels))
}
