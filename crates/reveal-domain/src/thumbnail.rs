use std::sync::Arc;

use super::decode::{Decoded, DecoderSet};
use super::geometry::Resample;
use super::image_ops::{Display, Downscaler, prepare_thumbnail};

pub const THUMBNAIL_MAX_SIDE: u32 = 384;

pub fn thumbnail(decoders: &DecoderSet, path: &std::path::Path, downscaler: &mut Downscaler) -> Result<Arc<Display>, String> {
    decoders.install_thumbnail(|| {
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        let output = decoders
            .decode_inner(&super::decode::DecodeRequest {
                path,
                bytes: &bytes,
                target_width: THUMBNAIL_MAX_SIDE,
                target_height: THUMBNAIL_MAX_SIDE,
            })
            .map_err(|e| e.to_string())?;
        let image = match &output.decoded {
            Decoded::Still(image) => image,
            Decoded::Animation(frames) => frames.first().map(|f| &f.image).ok_or_else(|| "animation has no frames".to_owned())?,
        };
        let display = prepare_thumbnail(image, output.orientation, THUMBNAIL_MAX_SIDE, Resample::Filtered, downscaler);
        Ok(Arc::new(display))
    })
}
