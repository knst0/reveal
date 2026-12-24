use std::path::{Path, PathBuf};
use std::sync::Arc;

use resvg::tiny_skia;
use usvg::Transform;

use super::{DecodeError, DecodeRequest, Decoded, DecodedImage, has_extension};

pub struct Fonts {
    resolver: usvg::FontdbResolver,
    default_family: Option<String>,
}

struct GenericFamilies {
    serif: Option<String>,
    sans_serif: Option<String>,
    cursive: Option<String>,
    fantasy: Option<String>,
    monospace: Option<String>,
}

fn first_present(db: &usvg::fontdb::Database, candidates: &[&str]) -> Option<String> {
    let has = |name: &str| db.faces().any(|face| face.families.iter().any(|(family, _)| family.eq_ignore_ascii_case(name)));
    candidates.iter().find(|name| has(name)).map(|name| (*name).to_string())
}

fn is_text_face(face: &usvg::fontdb::FaceInfo) -> bool {
    const SYMBOL_MARKERS: &[&str] = &["symbol", "emoji", "dingbat", "ornament", "icon", "wingding", "webding"];
    !face.families.iter().any(|(family, _)| {
        let lowered = family.to_lowercase();
        SYMBOL_MARKERS.iter().any(|marker| lowered.contains(marker))
    })
}

fn any_family(db: &usvg::fontdb::Database, monospace: bool) -> Option<String> {
    db.faces()
        .find(|face| face.monospaced == monospace && is_text_face(face))
        .or_else(|| db.faces().find(|face| is_text_face(face)))
        .or_else(|| db.faces().next())
        .and_then(|face| face.families.first().map(|(family, _)| family.clone()))
}

fn resolve_generic_families(db: &usvg::fontdb::Database) -> GenericFamilies {
    let fallback = any_family(db, false);
    let mono_fallback = any_family(db, true).or_else(|| fallback.clone());
    GenericFamilies {
        serif: first_present(db, &["Times New Roman", "Times", "Liberation Serif", "DejaVu Serif", "Noto Serif", "Georgia"])
            .or_else(|| fallback.clone()),
        sans_serif: first_present(
            db,
            &["Arial", "Helvetica", "Helvetica Neue", "SF Pro Text", "SF Pro", "Liberation Sans", "DejaVu Sans", "Noto Sans", "Ubuntu"],
        )
        .or_else(|| fallback.clone()),
        cursive: first_present(db, &["Comic Sans MS", "Comic Neue", "Snell Roundhand", "Apple Chancery", "URW Chancery L"])
            .or_else(|| fallback.clone()),
        fantasy: first_present(db, &["Impact", "Papyrus", "Ubuntu"]).or_else(|| fallback.clone()),
        monospace: first_present(
            db,
            &["Courier New", "Menlo", "Monaco", "SF Mono", "Liberation Mono", "DejaVu Sans Mono", "Noto Sans Mono", "Ubuntu Mono"],
        )
        .or(mono_fallback),
    }
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
fn user_font_dirs() -> Vec<PathBuf> {
    let Some(home) = std::env::var_os("HOME") else {
        return Vec::new();
    };
    let home = PathBuf::from(home);
    vec![home.join("Library/Fonts"), home.join("Library/Application Support/Fonts")]
}

#[cfg(not(any(target_os = "macos", target_os = "ios")))]
fn user_font_dirs() -> Vec<PathBuf> {
    Vec::new()
}

fn load_user_fonts(db: &mut usvg::fontdb::Database) {
    for dir in user_font_dirs() {
        if dir.is_dir() {
            db.load_fonts_dir(dir);
        }
    }
}

impl Fonts {
    pub fn load() -> Arc<Self> {
        let mut db = usvg::fontdb::Database::new();
        db.load_system_fonts();
        load_user_fonts(&mut db);
        let families = resolve_generic_families(&db);
        if let Some(name) = families.serif.clone() {
            db.set_serif_family(name);
        }
        if let Some(name) = families.sans_serif.clone() {
            db.set_sans_serif_family(name);
        }
        if let Some(name) = families.cursive.clone() {
            db.set_cursive_family(name);
        }
        if let Some(name) = families.fantasy.clone() {
            db.set_fantasy_family(name);
        }
        if let Some(name) = families.monospace.clone() {
            db.set_monospace_family(name);
        }
        let resolver = usvg::FontdbResolver::new(move || db);
        Arc::new(Self { resolver, default_family: families.sans_serif })
    }
}

pub const SVG_EXTENSIONS: &[&str] = &["svg", "svgz"];

fn looks_like_svg(bytes: &[u8]) -> bool {
    let head_len = bytes.len().min(1024);
    let head = String::from_utf8_lossy(&bytes[..head_len]);
    head.contains("<svg")
}

fn is_gzip(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0x1f, 0x8b])
}

pub struct SvgDecoder;

impl SvgDecoder {
    pub fn probe(req: &DecodeRequest<'_>) -> bool {
        if looks_like_svg(req.bytes) || is_gzip(req.bytes) {
            return true;
        }
        has_extension(req.path, SVG_EXTENSIONS)
    }

    pub fn decode(&self, req: &DecodeRequest<'_>, fonts: &Fonts) -> Result<Decoded, DecodeError> {
        let mut options = usvg::Options { resources_dir: req.path.parent().map(Path::to_path_buf), ..usvg::Options::default() };
        if let Some(name) = fonts.default_family.clone() {
            options.font_family = name;
        }
        let resolvers = usvg::Resolvers { font: &fonts.resolver, ..usvg::Resolvers::default() };
        let tree = usvg::Tree::from_data(req.bytes, &options, &resolvers).map_err(|e| DecodeError::Decode(e.to_string()))?;

        let intrinsic = tree.size();
        if intrinsic.width() <= 0.0 || intrinsic.height() <= 0.0 {
            return Err(DecodeError::Decode("svg has zero size".into()));
        }

        let scale = if req.target_width == 0 || req.target_height == 0 {
            1.0
        } else {
            let sx = req.target_width as f32 / intrinsic.width();
            let sy = req.target_height as f32 / intrinsic.height();
            sx.min(sy).max(f32::MIN_POSITIVE)
        };
        let scale = zoom_headroom(scale, intrinsic.width(), intrinsic.height());

        let width = (intrinsic.width() * scale).round().max(1.0) as u32;
        let height = (intrinsic.height() * scale).round().max(1.0) as u32;

        let mut pixmap = tiny_skia::Pixmap::new(width, height).ok_or_else(|| DecodeError::Decode("svg raster allocation failed".into()))?;
        resvg::render(&tree, Transform::from_scale(scale, scale), &mut pixmap.as_mut());

        Ok(Decoded::Still(DecodedImage { width, height, rgba: pixmap.take_demultiplied() }))
    }
}

const ZOOM_HEADROOM: f32 = 2.0;
const MAX_RASTER_PIXELS: f32 = 96.0 * 1024.0 * 1024.0;

fn zoom_headroom(scale: f32, width: f32, height: f32) -> f32 {
    let wanted = scale * ZOOM_HEADROOM;
    let pixels = (width * wanted) * (height * wanted);
    if pixels <= MAX_RASTER_PIXELS {
        return wanted;
    }
    let budgeted = (MAX_RASTER_PIXELS / (width * height)).sqrt();
    budgeted.max(scale)
}
