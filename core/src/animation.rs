use crate::{Result, err, protocol};
use image::{
    AnimationDecoder, DynamicImage, ImageDecoder, ImageFormat, ImageReader,
    codecs::{gif::GifDecoder, png::PngDecoder},
    metadata::LoopCount,
};
use serde::{Deserialize, Serialize};
use std::{io::Cursor, path::Path};

const MAX_FRAMES: usize = 600;
const MAX_PIXELS: u64 = 128 * 1024 * 1024;
const MAX_BYTES: usize = 16 * 1024 * 1024;
fn limits() -> image::Limits {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(96 * 1024 * 1024);
    limits
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Animation {
    pub frames: Vec<AnimationFrame>,
    /// None repeats forever. A finite value is the total number of plays.
    pub repeat: Option<u32>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct AnimationFrame {
    pub jpeg: Vec<u8>,
    pub delay_ms: u32,
}
impl Animation {
    pub fn validate(&self) -> Result<()> {
        if !(2..=MAX_FRAMES).contains(&self.frames.len()) || self.repeat == Some(0) {
            return Err("アニメーションのフレーム数または繰り返し回数が不正です".into());
        }
        for frame in &self.frames {
            if !(20..=60_000).contains(&frame.delay_ms) {
                return Err("アニメーションの表示時間が不正です".into());
            }
            protocol::validate_icon(&frame.jpeg)?;
        }
        Ok(())
    }
}
fn frames<'a>(decoder: impl AnimationDecoder<'a>) -> Result<(Vec<u8>, Option<Animation>)> {
    let repeat = match decoder.loop_count() {
        LoopCount::Infinite => None,
        LoopCount::Finite(n) => Some(n.get()),
    };
    let mut result = Vec::new();
    let mut pixels = 0u64;
    for frame in decoder.into_frames() {
        if result.len() >= MAX_FRAMES {
            return Err("アニメーションは600フレーム以下にしてください".into());
        }
        let frame = frame.map_err(err)?;
        pixels += u64::from(frame.buffer().width()) * u64::from(frame.buffer().height());
        if pixels > MAX_PIXELS {
            return Err("アニメーションの合計画素数が上限を超えています".into());
        }
        let (num, den) = frame.delay().numer_denom_ms();
        let delay_ms = (u64::from(num).div_ceil(u64::from(den).max(1))).clamp(20, 60_000) as u32;
        let jpeg = protocol::thumbnail_image(DynamicImage::ImageRgba8(frame.into_buffer()))?;
        result.push(AnimationFrame { jpeg, delay_ms });
    }
    let first = result
        .first()
        .ok_or("画像にフレームがありません")?
        .jpeg
        .clone();
    let animation = (result.len() > 1).then_some(Animation {
        frames: result,
        repeat,
    });
    Ok((first, animation))
}
// GIF has no loop extension for a single play. Netscape's count is the
// number of repetitions after the first play; zero means forever.
fn gif_repeat(data: &[u8]) -> Result<Option<u32>> {
    fn take<'a>(data: &'a [u8], pos: &mut usize, n: usize) -> Result<&'a [u8]> {
        let bytes = data
            .get(*pos..pos.saturating_add(n))
            .ok_or("GIF が不完全です")?;
        *pos += n;
        Ok(bytes)
    }
    fn blocks(data: &[u8], pos: &mut usize) -> Result<Vec<u8>> {
        let mut first = Vec::new();
        loop {
            let size = take(data, pos, 1)?[0] as usize;
            if size == 0 {
                return Ok(first);
            }
            let block = take(data, pos, size)?;
            if first.is_empty() {
                first.extend_from_slice(block);
            }
        }
    }
    let mut pos = 0;
    let header = take(data, &mut pos, 13)?;
    let table_size = |packed: u8| {
        if packed & 0x80 != 0 {
            3 * (1usize << ((packed & 7) + 1))
        } else {
            0
        }
    };
    take(data, &mut pos, table_size(header[10]))?;
    let mut repeat = Some(1);
    loop {
        match take(data, &mut pos, 1)?[0] {
            0x3b => return Ok(repeat),
            0x21 => {
                let label = take(data, &mut pos, 1)?[0];
                if label == 0xff {
                    let size = take(data, &mut pos, 1)?[0] as usize;
                    let name = take(data, &mut pos, size)?;
                    let block = blocks(data, &mut pos)?;
                    if (name == b"NETSCAPE2.0" || name == b"ANIMEXTS1.0")
                        && block.len() >= 3
                        && block[0] == 1
                    {
                        let count = u16::from_le_bytes([block[1], block[2]]);
                        repeat = (count != 0).then_some(u32::from(count) + 1);
                    }
                } else {
                    blocks(data, &mut pos)?;
                }
            }
            0x2c => {
                let descriptor = take(data, &mut pos, 9)?;
                take(data, &mut pos, table_size(descriptor[8]))?;
                take(data, &mut pos, 1)?;
                blocks(data, &mut pos)?;
            }
            _ => return Err("GIF のブロックが不正です".into()),
        }
    }
}
pub fn load_image(data: &[u8]) -> Result<(Vec<u8>, Option<Animation>)> {
    if data.len() > MAX_BYTES {
        return Err("画像は16 MiB以下にしてください".into());
    }
    let reader = ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .map_err(err)?;
    let format = reader.format();
    if format.is_none() {
        return Ok((protocol::thumbnail(data)?, None));
    }
    let (w, h) = reader.into_dimensions().map_err(err)?;
    if w == 0 || h == 0 || w > 4096 || h > 4096 {
        return Err("画像の寸法が範囲外です".into());
    }
    match format {
        Some(ImageFormat::Gif) => {
            let repeat = gif_repeat(data)?;
            let mut gif = GifDecoder::new(Cursor::new(data)).map_err(err)?;
            gif.set_limits(limits()).map_err(err)?;
            let (first, mut animation) = frames(gif)?;
            if let Some(a) = &mut animation {
                a.repeat = repeat;
            }
            Ok((first, animation))
        }
        Some(ImageFormat::Png) => {
            let mut png = PngDecoder::new(Cursor::new(data)).map_err(err)?;
            png.set_limits(limits()).map_err(err)?;
            if png.is_apng().map_err(err)? {
                frames(png.apng().map_err(err)?)
            } else {
                Ok((protocol::thumbnail(data)?, None))
            }
        }
        _ => Ok((protocol::thumbnail(data)?, None)),
    }
}
pub fn load_icon(path: &Path) -> Result<(Vec<u8>, Option<Animation>)> {
    use std::io::Read;
    let mut data = Vec::new();
    std::fs::File::open(path)
        .map_err(err)?
        .take((MAX_BYTES + 1) as u64)
        .read_to_end(&mut data)
        .map_err(err)?;
    load_image(&data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Delay, Frame, Rgba, RgbaImage, codecs::gif::GifEncoder};

    #[test]
    fn gif_and_apng_keep_frames_and_timing() {
        let mut gif = Vec::new();
        {
            let mut encoder = GifEncoder::new(&mut gif);
            for color in [[255, 0, 0, 255], [0, 255, 0, 255]] {
                encoder
                    .encode_frame(Frame::from_parts(
                        RgbaImage::from_pixel(4, 4, Rgba(color)),
                        0,
                        0,
                        Delay::from_numer_denom_ms(100, 1),
                    ))
                    .unwrap();
            }
        }
        for data in [
            gif.as_slice(),
            include_bytes!("../tests/fixtures/two-frame.png"),
        ] {
            let (first, animation) = load_image(data).unwrap();
            let animation = animation.unwrap();
            animation.validate().unwrap();
            assert_eq!(first, animation.frames[0].jpeg);
            assert_ne!(animation.frames[0].jpeg, animation.frames[1].jpeg);
            assert!(animation.frames.iter().all(|f| f.delay_ms == 100));
        }
    }

    #[test]
    fn rejects_invalid_animation() {
        assert!(
            Animation {
                frames: vec![],
                repeat: None
            }
            .validate()
            .is_err()
        );
        assert!(load_image(&vec![0; MAX_BYTES + 1]).is_err());
    }

    #[test]
    fn gif_loop_extension_distinguishes_once_finite_and_infinite() {
        use image::codecs::gif::Repeat;
        for (setting, expected) in [
            (None, Some(1)),
            (Some(Repeat::Finite(2)), Some(3)),
            (Some(Repeat::Infinite), None),
        ] {
            let mut gif = Vec::new();
            {
                let mut encoder = GifEncoder::new(&mut gif);
                if let Some(setting) = setting {
                    encoder.set_repeat(setting).unwrap();
                }
                for color in [[255, 0, 0, 255], [0, 255, 0, 255]] {
                    encoder
                        .encode_frame(Frame::from_parts(
                            RgbaImage::from_pixel(4, 4, Rgba(color)),
                            0,
                            0,
                            Delay::from_numer_denom_ms(100, 1),
                        ))
                        .unwrap();
                }
            }
            assert_eq!(load_image(&gif).unwrap().1.unwrap().repeat, expected);
        }
        assert_eq!(
            load_image(include_bytes!("../tests/fixtures/two-frame.png"))
                .unwrap()
                .1
                .unwrap()
                .repeat,
            None
        );
    }
}
