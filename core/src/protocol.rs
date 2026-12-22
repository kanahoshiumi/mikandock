use crate::{Profile, Result, err};
use image::{
    DynamicImage, ImageReader, Rgb, RgbImage, codecs::jpeg::JpegEncoder, imageops::FilterType,
};
use std::{io::Cursor, path::Path};
#[path = "animation.rs"]
mod animation;
pub use animation::{Animation, AnimationFrame, load_icon, load_image};
pub const CODES: [u8; 18] = [
    1, 2, 3, 4, 5, 6, 0x35, 0x33, 0x34, 0x25, 0x30, 0x31, 0x50, 0x51, 0x90, 0x91, 0x60, 0x61,
];
pub fn parse(raw: &[u8]) -> Option<(usize, bool)> {
    let data = match raw {
        [0, rest @ ..] if rest.len() == 512 => rest,
        _ if raw.len() == 512 => raw,
        _ => return None,
    };
    if &data[..9] != b"ACK\0\0OK\0\0" {
        return None;
    }
    let i = CODES.iter().position(|&v| v == data[9])?;
    match (i, data[10]) {
        (0..12, v @ 0..=1) => Some((i, v == 1)),
        (12.., 0) => Some((i, true)),
        _ => None,
    }
}
#[derive(Default)]
pub struct Edges([bool; 12]);
impl Edges {
    pub fn accept(&mut self, raw: &[u8]) -> Option<usize> {
        let (i, down) = parse(raw)?;
        if i >= 12 {
            return Some(i);
        }
        let prev = std::mem::replace(&mut self.0[i], down);
        (down && !prev).then_some(i)
    }
}
pub type Packet = [u8; 1025];
fn packet(bytes: &[u8]) -> Packet {
    let mut out = [0; 1025];
    out[1..1 + bytes.len()].copy_from_slice(bytes);
    out
}
pub fn brightness(value: u8) -> Result<Packet> {
    if value > crate::brightness::MAX {
        return Err("輝度が範囲外です".into());
    }
    let mut frame = packet(b"CRT\0\0LIG");
    frame[11] = value;
    Ok(frame)
}
pub fn wake() -> Packet {
    packet(b"CRT\0\0DIS")
}
pub fn idle() -> Packet {
    packet(b"CRT\0\0CLE\0\0DC")
}
pub fn heartbeat() -> Packet {
    packet(b"CRT\0\0CONNECT")
}
fn decode(raw: &[u8]) -> Result<DynamicImage> {
    let mut reader = ImageReader::new(Cursor::new(raw))
        .with_guessed_format()
        .map_err(err)?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);
    reader.decode().map_err(err)
}
pub fn encode(img: &DynamicImage) -> Result<Vec<u8>> {
    let mut buf = Vec::new();
    for q in (40..=96).rev().step_by(4) {
        buf.clear();
        JpegEncoder::new_with_quality(&mut buf, q)
            .encode_image(img)
            .map_err(err)?;
        if buf.len() <= 3000 {
            return Ok(buf);
        }
    }
    Err("画像が複雑すぎます".into())
}
pub fn icon(path: &Path) -> Result<Vec<u8>> {
    use std::io::Read;
    let mut buf = Vec::new();
    std::fs::File::open(path)
        .map_err(err)?
        .take(16777217)
        .read_to_end(&mut buf)
        .map_err(err)?;
    if buf.len() > 16777216 {
        return Err("画像は16 MiB以下にしてください".into());
    }
    thumbnail(&buf)
}
pub fn thumbnail(buf: &[u8]) -> Result<Vec<u8>> {
    if image::guess_format(buf).is_ok() {
        thumbnail_image(decode(buf)?)
    } else {
        svg_thumbnail(buf)
    }
}
fn svg_thumbnail(buf: &[u8]) -> Result<Vec<u8>> {
    use resvg::{tiny_skia, usvg};
    use std::sync::{Arc, OnceLock};

    if buf.len() > 16 * 1024 * 1024 {
        return Err("画像は16 MiB以下にしてください".into());
    }
    if !std::str::from_utf8(buf).is_ok_and(|text| {
        text.trim_start_matches('\u{feff}')
            .trim_start()
            .starts_with('<')
    }) {
        return Err("画像形式を認識できません".into());
    }
    static FONTS: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
    let mut options = usvg::Options {
        fontdb: FONTS
            .get_or_init(|| {
                let mut fonts = usvg::fontdb::Database::new();
                fonts.load_system_fonts();
                Arc::new(fonts)
            })
            .clone(),
        ..Default::default()
    };
    // Do not let an SVG read arbitrary paths on the user's computer.
    options.image_href_resolver.resolve_string = Box::new(|_, _| None);
    let tree = usvg::Tree::from_data(buf, &options).map_err(err)?;
    let size = tree.size();
    let (width, height) = (size.width(), size.height());
    let scale = (256.0 / width).max(256.0 / height);
    if !scale.is_finite() || !(width * scale).is_finite() || !(height * scale).is_finite() {
        return Err("SVG の寸法が範囲外です".into());
    }
    let mut pixmap = tiny_skia::Pixmap::new(256, 256).ok_or("SVG を描画できません")?;
    pixmap.fill(tiny_skia::Color::BLACK);
    let transform = tiny_skia::Transform::from_row(
        scale,
        0.0,
        0.0,
        scale,
        (256.0 - width * scale) / 2.0,
        (256.0 - height * scale) / 2.0,
    );
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    let rgb = RgbImage::from_fn(256, 256, |x, y| {
        let i = ((y * 256 + x) * 4) as usize;
        Rgb([pixmap.data()[i], pixmap.data()[i + 1], pixmap.data()[i + 2]])
    });
    thumbnail_image(DynamicImage::ImageRgb8(rgb))
}
fn thumbnail_image(image: DynamicImage) -> Result<Vec<u8>> {
    // JPEG cannot retain transparency. Composite against black before resizing so
    // hidden RGB values and transparent edges cannot bleed into visible pixels.
    let rgba = image.into_rgba8();
    let mut rgb = RgbImage::new(rgba.width(), rgba.height());
    for (dst, src) in rgb.pixels_mut().zip(rgba.pixels()) {
        let alpha = u16::from(src[3]);
        for channel in 0..3 {
            dst[channel] = ((u16::from(src[channel]) * alpha + 127) / 255) as u8;
        }
    }
    let img = DynamicImage::ImageRgb8(rgb).resize_to_fill(64, 64, FilterType::Lanczos3);
    encode(&img)
}
pub fn validate_icon(data: &[u8]) -> Result<()> {
    if data.len() > 3000 || !data.starts_with(&[255, 216]) || !data.ends_with(&[255, 217]) {
        return Err("設定画像が不正です".into());
    }
    let img = decode(data)?;
    if img.width() != 64 || img.height() != 64 {
        return Err("設定画像の寸法が不正です".into());
    }
    Ok(())
}
pub fn preview(p: &Profile, i: usize) -> Result<DynamicImage> {
    if let Some(data) = &p.icons[i] {
        return decode(data);
    }
    if let Ok(a @ 1..=7) = crate::action(&p.bindings[i]) {
        return Ok(crate::symbol::media(a));
    }
    let active = p.bindings[i] != "none";
    let bg = if active { [25, 73, 124] } else { [32, 40, 53] };
    let mut img = RgbImage::from_pixel(64, 64, Rgb(bg));
    let bits = [6, 91, 79, 102, 109, 125][i];
    for (n, (x, y, w, h)) in [
        (22, 12, 20, 5),
        (39, 14, 5, 18),
        (39, 32, 5, 18),
        (22, 47, 20, 5),
        (19, 32, 5, 18),
        (19, 14, 5, 18),
        (22, 29, 20, 5),
    ]
    .into_iter()
    .enumerate()
    {
        if bits & (1 << n) != 0 {
            for a in x..x + w {
                for b in y..y + h {
                    img.put_pixel(a, b, Rgb([235, 243, 255]))
                }
            }
        }
    }
    Ok(DynamicImage::ImageRgb8(img))
}
/// Split a virtual video canvas, omitting the areas between physical keys.
pub fn video_tiles(rgb: &[u8], gap_x: u8, gap_y: u8) -> Result<[Vec<u8>; 6]> {
    if gap_x > 64 || gap_y > 64 {
        return Err("動画の隙間補正が範囲外です".into());
    }
    let width = 192 + 2 * u32::from(gap_x);
    let height = 128 + u32::from(gap_y);
    let image =
        RgbImage::from_raw(width, height, rgb.to_vec()).ok_or("動画フレームの寸法が不正です")?;
    let mut tiles: [Vec<u8>; 6] = Default::default();
    for (i, tile) in tiles.iter_mut().enumerate() {
        let x = (i % 3) as u32 * (64 + u32::from(gap_x));
        let y = (i / 3) as u32 * (64 + u32::from(gap_y));
        let part = image::imageops::crop_imm(&image, x, y, 64, 64).to_image();
        *tile = encode(&DynamicImage::ImageRgb8(part))?;
    }
    Ok(tiles)
}
pub fn plugin_frame(i: usize, jpeg: &[u8]) -> Result<Vec<Packet>> {
    validate_icon(jpeg)?;
    let mut frames = split(i, &encode(&decode(jpeg)?.rotate90())?);
    frames.push(packet(b"CRT\0\0STP"));
    Ok(frames)
}
fn split(i: usize, jpeg: &[u8]) -> Vec<Packet> {
    let mut head = packet(b"CRT\0\0BAT");
    head[11..13].copy_from_slice(&(jpeg.len() as u16).to_be_bytes());
    head[13] = i as u8 + 1;
    std::iter::once(head)
        .chain(jpeg.chunks(1024).map(packet))
        .collect()
}
pub fn display(p: &Profile) -> Result<Vec<Packet>> {
    let mut frames = vec![];
    for i in 0..6 {
        let img = preview(p, i)?.rotate90();
        frames.extend(split(i, &encode(&img)?))
    }
    frames.push(packet(b"CRT\0\0STP"));
    Ok(frames)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replay() {
        let mut edges = Edges::default();
        let mut got = [0; 18];
        let mut total = 0;
        for l in include_str!("../events.txt").lines() {
            let mut fields = l.split_whitespace().skip(1);
            let mut buf = [0; 513];
            buf[1..10].copy_from_slice(b"ACK\0\0OK\0\0");
            for b in &mut buf[10..12] {
                *b = u8::from_str_radix(fields.next().unwrap(), 16).unwrap();
            }
            assert!(parse(&buf).is_some());
            assert_eq!(parse(&buf), parse(&buf[1..]));
            if let Some(i) = edges.accept(&buf) {
                got[i] += 1;
            }
            total += 1;
        }
        assert_eq!(total, 42);
        assert_eq!(got, [1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 3, 3, 3, 7, 1, 1]);
    }
    #[test]
    fn malformed() {
        for n in 0..515 {
            assert_eq!(parse(&vec![0; n]), None)
        }
    }
    #[test]
    fn frames() {
        for n in [1, 1023, 1024, 1025, 2048, 3000] {
            let raw = vec![67; n];
            let frames = split(5, &raw);
            assert_eq!(frames.len(), 1 + n.div_ceil(1024));
            assert_eq!(frames[0][13], 6);
            assert_eq!(
                u16::from_be_bytes([frames[0][11], frames[0][12]]) as usize,
                n
            );
            let bytes: Vec<_> = frames[1..].iter().flat_map(|b| &b[1..]).copied().collect();
            assert_eq!(&bytes[..n], raw);
            assert!(bytes[n..].iter().all(|v| *v == 0));
        }
        let frames = display(&Profile::new("test".into())).unwrap();
        assert_eq!(frames.iter().filter(|f| &f[6..9] == b"BAT").count(), 6);
        assert_eq!(&frames.last().unwrap()[6..9], b"STP");
        assert_eq!(&idle()[11..13], b"DC");
        assert_eq!(wake()[11], 0);
    }
}
#[cfg(test)]
mod video_tests {
    use super::*;
    #[test]
    fn video_split_skips_horizontal_and_vertical_gaps() {
        let (gap_x, gap_y) = (9u8, 7u8);
        let width = 192 + 2 * usize::from(gap_x);
        let height = 128 + usize::from(gap_y);
        let mut rgb = vec![255; width * height * 3];
        for i in 0..6 {
            let x0 = (i % 3) * (64 + usize::from(gap_x));
            let y0 = (i / 3) * (64 + usize::from(gap_y));
            for y in y0..y0 + 64 {
                for x in x0..x0 + 64 {
                    let pos = (y * width + x) * 3;
                    rgb[pos..pos + 3].copy_from_slice(&[(i * 35) as u8, 0, 0]);
                }
            }
        }
        let tiles = video_tiles(&rgb, gap_x, gap_y).unwrap();
        for (i, tile) in tiles.iter().enumerate() {
            let img = decode(tile).unwrap().to_rgb8();
            for (x, y) in [(0, 0), (63, 0), (0, 63), (63, 63)] {
                let px = img.get_pixel(x, y);
                assert!((i16::from(px[0]) - i as i16 * 35).abs() < 5);
                assert!(px[1] < 5 && px[2] < 5, "gap leaked into tile {i}");
            }
        }
        assert!(video_tiles(&rgb, 65, 0).is_err());
    }
    #[test]
    fn video_frame_is_split_into_six_ordered_tiles() {
        let mut rgb = vec![0; 192 * 128 * 3];
        for y in 0..128 {
            for x in 0..192 {
                let tile = (y / 64) * 3 + x / 64;
                let offset = (y * 192 + x) * 3;
                rgb[offset] = (tile * 40) as u8;
            }
        }
        let tiles = video_tiles(&rgb, 0, 0).unwrap();
        for (i, tile) in tiles.iter().enumerate() {
            let img = decode(tile).unwrap().to_rgb8();
            assert!((i16::from(img.get_pixel(32, 32)[0]) - i as i16 * 40).abs() < 5);
        }
        assert!(video_tiles(&rgb[..10], 0, 0).is_err());
    }
}
