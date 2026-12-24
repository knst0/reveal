use craft_psd::{PsdFile, head};

use super::{DecodeError, DecodeRequest, Decoded, DecodedImage, has_extension};

pub struct PsdDecoder;

pub const PSD_EXTENSIONS: &[&str] = &["psd", "psb", "psdt"];

fn map_error(error: craft_psd::PsdError) -> DecodeError {
    DecodeError::Decode(error.to_string())
}

impl PsdDecoder {
    pub fn probe(req: &DecodeRequest<'_>) -> bool {
        head::sniff(req.bytes) || has_extension(req.path, PSD_EXTENSIONS)
    }

    pub fn decode(&self, req: &DecodeRequest<'_>) -> Result<Decoded, DecodeError> {
        let (file, skipped) = PsdFile::from_bytes_salvaging(req.bytes).map_err(map_error)?;
        if let Some(error) = skipped {
            log::warn!("PSD layers unreadable, showing merged composite: {error}");
        }
        let image = file.composite_rgba8().map_err(map_error)?;
        Ok(Decoded::Still(DecodedImage { rgba: image.data, width: image.width, height: image.height }))
    }
}
