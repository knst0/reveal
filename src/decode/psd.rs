use craft_psd::{PsdFile, head};

use super::{DecodeError, DecodeRequest, Decoded, DecodedImage, Decoder, has_extension};

pub struct PsdDecoder;

pub const PSD_EXTENSIONS: &[&str] = &["psd", "psb", "psdt"];

fn map_error(error: craft_psd::PsdError) -> DecodeError {
    DecodeError::Decode(error.to_string())
}

impl Decoder for PsdDecoder {
    fn extensions(&self) -> &'static [&'static str] {
        PSD_EXTENSIONS
    }

    fn probe(&self, req: &DecodeRequest<'_>) -> bool {
        head::sniff(req.bytes) || has_extension(req.path, PSD_EXTENSIONS)
    }

    fn decode(&self, req: &DecodeRequest<'_>) -> Result<Decoded, DecodeError> {
        let (file, skipped) = PsdFile::from_bytes_salvaging(req.bytes).map_err(map_error)?;
        if let Some(error) = skipped {
            log::warn!("PSD layers unreadable, showing merged composite: {error}");
        }
        let image = file.composite_rgba8().map_err(map_error)?;
        Ok(Decoded::Still(DecodedImage {
            rgba: image.data,
            width: image.width,
            height: image.height,
        }))
    }
}
