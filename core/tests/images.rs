use image::{DynamicImage, ImageFormat, Rgb, RgbImage, Rgba, RgbaImage};
use mikandock_core::protocol;
use std::io::Cursor;

fn encode(img: &DynamicImage, format: ImageFormat) -> Vec<u8> {
    let mut bytes = Cursor::new(Vec::new());
    img.write_to(&mut bytes, format).unwrap();
    bytes.into_inner()
}

fn thumbnail(img: &DynamicImage, format: ImageFormat) -> DynamicImage {
    let bytes = protocol::thumbnail(&encode(img, format)).unwrap();
    protocol::validate_icon(&bytes).unwrap();
    assert!(bytes.starts_with(&[0xff, 0xd8]));
    assert!(bytes.ends_with(&[0xff, 0xd9]));
    assert!(bytes.len() <= 3000);
    let decoded = image::load_from_memory(&bytes).unwrap();
    assert_eq!((decoded.width(), decoded.height()), (64, 64));
    decoded
}

fn assert_pixel_near(img: &DynamicImage, x: u32, y: u32, expected: [u8; 3], tolerance: u8) {
    let actual = img.to_rgb8().get_pixel(x, y).0;
    for (a, b) in actual.into_iter().zip(expected) {
        assert!(
            a.abs_diff(b) <= tolerance,
            "pixel ({x},{y}): {actual:?}, expected {expected:?}"
        );
    }
}

#[test]
fn transparent_png_is_composited_on_black() {
    for (pixel, expected) in [
        ([255, 255, 255, 0], [0, 0, 0]),
        ([255, 255, 255, 128], [128, 128, 128]),
        ([40, 120, 200, 255], [40, 120, 200]),
    ] {
        let input = DynamicImage::ImageRgba8(RgbaImage::from_pixel(64, 64, Rgba(pixel)));
        let output = thumbnail(&input, ImageFormat::Png);
        assert_pixel_near(&output, 32, 32, expected, 8);
    }
    let input = DynamicImage::ImageRgba8(RgbaImage::from_fn(64, 64, |x, _| {
        Rgba([
            255,
            255,
            255,
            if x < 24 {
                0
            } else if x < 40 {
                128
            } else {
                255
            },
        ])
    }));
    let output = thumbnail(&input, ImageFormat::Png);
    assert_pixel_near(&output, 8, 32, [0; 3], 12);
    assert_pixel_near(&output, 32, 32, [128; 3], 12);
    assert_pixel_near(&output, 56, 32, [255; 3], 12);
}

#[test]
fn downsampling_transparent_white_does_not_create_a_white_halo() {
    let input = DynamicImage::ImageRgba8(RgbaImage::from_fn(128, 128, |x, _| {
        if x < 64 {
            Rgba([255, 255, 255, 0])
        } else {
            Rgba([255, 0, 0, 255])
        }
    }));
    let output = thumbnail(&input, ImageFormat::Png);
    assert_pixel_near(&output, 8, 32, [0, 0, 0], 8);
    assert_pixel_near(&output, 56, 32, [255, 0, 0], 12);
    let rgb = output.to_rgb8();
    for x in 27..=37 {
        let [_, green, blue] = rgb.get_pixel(x, 32).0;
        assert!(
            green <= 25 && blue <= 25,
            "white halo at x={x}: {green}, {blue}"
        );
    }
}

#[test]
fn supported_formats_produce_valid_jpeg_icons() {
    let rgb = DynamicImage::ImageRgb8(RgbImage::from_pixel(96, 48, Rgb([32, 128, 220])));
    for format in [
        ImageFormat::Png,
        ImageFormat::Jpeg,
        ImageFormat::Bmp,
        ImageFormat::Gif,
        ImageFormat::WebP,
        ImageFormat::Ico,
        ImageFormat::Tiff,
    ] {
        let input = if format == ImageFormat::Ico {
            DynamicImage::ImageRgba8(rgb.to_rgba8())
        } else {
            rgb.clone()
        };
        let output = thumbnail(&input, format);
        assert_pixel_near(&output, 32, 32, [32, 128, 220], 30);
        assert!(
            protocol::thumbnail(&encode(&rgb, format)[..8]).is_err(),
            "{format:?}"
        );
    }
    assert!(protocol::thumbnail(b"not an image").is_err());
    assert!(protocol::validate_icon(b"not an image").is_err());
}

#[test]
fn svg_is_rendered_with_transparency_and_center_crop() {
    let svg = br##"<?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 100"><rect x="50" width="100" height="100" fill="red" fill-opacity="0.5"/><rect x="100" width="50" height="100" fill="blue"/></svg>"##;
    let (jpeg, animation) = protocol::load_image(svg).unwrap();
    assert!(animation.is_none());
    protocol::validate_icon(&jpeg).unwrap();
    let image = image::load_from_memory(&jpeg).unwrap();
    assert_pixel_near(&image, 16, 32, [128, 0, 0], 15);
    assert_pixel_near(&image, 48, 32, [0, 0, 255], 15);
    assert!(protocol::load_image(b"<svg broken").is_err());
}

#[test]
fn svg_cannot_read_linked_local_files() {
    let png = encode(
        &DynamicImage::ImageRgba8(RgbaImage::from_pixel(1, 1, Rgba([255, 0, 0, 255]))),
        ImageFormat::Png,
    );
    let path = std::env::temp_dir().join(format!("mikandock-svg-test-{}.png", std::process::id()));
    std::fs::write(&path, png).unwrap();
    let uri = path.to_string_lossy().replace('\\', "/");
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><image href="{uri}" width="64" height="64"/></svg>"#
    );
    let image = image::load_from_memory(&protocol::thumbnail(svg.as_bytes()).unwrap()).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_pixel_near(&image, 32, 32, [0, 0, 0], 5);
}
