use std::path::Path;

use craft_psd::{LayerSpec, PixelData, PsdBuilder, Version};
use reveal::decode::{self, DecodeRequest, Decoded};

fn request<'a>(path: &'a Path, bytes: &'a [u8]) -> DecodeRequest<'a> {
    DecodeRequest { path, bytes, target_width: 256, target_height: 256 }
}

fn psd_bytes(width: u32, height: u32, pixels: Vec<u8>, version: Version) -> Vec<u8> {
    let mut builder = PsdBuilder::new(width, height).version(version);
    builder.composite(PixelData::Rgba8(pixels));
    builder.to_bytes().unwrap()
}

fn transparent_psd_bytes(width: u32, height: u32, pixels: Vec<u8>) -> Vec<u8> {
    let mut builder = PsdBuilder::new(width, height);
    builder.push_layer(LayerSpec::new(
        "Layer 1",
        0,
        0,
        width,
        height,
        PixelData::Rgba8(pixels.clone()),
    ));
    builder.composite(PixelData::Rgba8(pixels));
    builder.to_bytes().unwrap()
}

#[test]
fn decodes_psd_still() {
    let (width, height) = (4u32, 2u32);
    let pixel = [10u8, 20, 30, 255];
    let mut pixels = Vec::new();
    for _ in 0..width * height {
        pixels.extend_from_slice(&pixel);
    }
    let bytes = psd_bytes(width, height, pixels, Version::Psd);
    let path = Path::new("sample.psd");
    let out = decode::decode(&request(path, &bytes)).unwrap();
    match out.decoded {
        Decoded::Still(image) => {
            assert_eq!((image.width, image.height), (width, height));
            assert_eq!(image.rgba.len(), (width * height * 4) as usize);
            for pixel in image.rgba.as_chunks::<4>().0 {
                assert_eq!(pixel, &[10, 20, 30, 255]);
            }
        }
        _ => panic!("expected still"),
    }
}

#[test]
fn decodes_psb_still() {
    let (width, height) = (3u32, 2u32);
    let mut pixels = Vec::new();
    for i in 0..width * height {
        pixels.extend_from_slice(&[i as u8 * 20, 100, 50, 255]);
    }
    let bytes = psd_bytes(width, height, pixels, Version::Psb);
    let path = Path::new("sample.psb");
    let out = decode::decode(&request(path, &bytes)).unwrap();
    let Decoded::Still(image) = out.decoded else { panic!("expected still") };
    assert_eq!((image.width, image.height), (width, height));
    assert_eq!(&image.rgba[..4], &[0, 100, 50, 255]);
    assert_eq!(&image.rgba[4..8], &[20, 100, 50, 255]);
}

#[test]
fn decodes_transparent_psd_composite() {
    let bytes = transparent_psd_bytes(2, 1, vec![255, 0, 0, 128, 0, 255, 0, 64]);
    let path = Path::new("alpha.psd");
    let out = decode::decode(&request(path, &bytes)).unwrap();
    let Decoded::Still(image) = out.decoded else { panic!("expected still") };
    assert_eq!(image.width, 2);
    assert_eq!(image.height, 1);
    assert_eq!(image.rgba.len(), 8);
    assert_eq!(image.rgba[3], 128);
    assert_eq!(image.rgba[7], 64);
    assert!(
        image.rgba[0] > 200 && image.rgba[1] < 50,
        "unexpected red pixel {:?}",
        &image.rgba[..4]
    );
    assert!(
        image.rgba[5] > 200 && image.rgba[4] < 50,
        "unexpected green pixel {:?}",
        &image.rgba[4..]
    );
}

#[test]
fn sniffs_psd_content_over_unknown_extension() {
    let bytes = psd_bytes(2, 2, [1, 2, 3, 255].repeat(4), Version::Psd);
    let path = Path::new("mislabeled.dat");
    assert!(matches!(decode::decode(&request(path, &bytes)).unwrap().decoded, Decoded::Still(_)));
}

#[test]
fn psd_extensions_are_supported() {
    for ext in ["psd", "psb", "psdt"] {
        assert!(decode::is_supported(Path::new(&format!("photo.{ext}"))), "{ext} not supported");
        assert!(decode::supported_extensions().contains(&ext), "{ext} missing from extensions");
    }
}

#[test]
fn malformed_psd_reports_a_decode_error() {
    let path = Path::new("broken.psd");
    let error = decode::decode(&request(path, b"8BPS\0\x01\0\0")).unwrap_err();
    assert!(matches!(error, decode::DecodeError::Decode(_)), "unexpected error: {error}");
}
