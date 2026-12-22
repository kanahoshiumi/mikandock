//! Draw default media controls at 4x resolution before downsampling.
use image::{DynamicImage, Rgb, RgbImage, imageops::FilterType};
pub fn media(action: usize) -> DynamicImage {
    let canvas = RgbImage::from_fn(256, 256, |x, y| {
        let x = x as f32 / 4. - 32.;
        let y = y as f32 / 4. - 32.;
        let u = if action == 1 { -x } else { x };
        let speaker = ((-22. ..=-14.).contains(&x) && y.abs() < 7.)
            || ((-14. ..=-2.).contains(&x) && y.abs() < x + 21.);
        let lit = match action {
            1 | 3 => {
                (u >= -15. && y.abs() < (10. - u) * 0.68)
                    || ((12. ..=17.).contains(&u) && y.abs() < 16.)
            }
            2 => {
                (x >= -17. && y.abs() < (3. - x) * 0.78)
                    || ((6. ..=10.).contains(&x) && y.abs() < 15.)
                    || ((14. ..=18.).contains(&x) && y.abs() < 15.)
            }
            4 => x.abs() < 14. && y.abs() < 14.,
            5 => speaker || ((x - 13.).abs() < 9. && ((x - 13.).abs() - y.abs()).abs() < 3.),
            _ => {
                speaker
                    || ((x - 13.).abs() < 10. && y.abs() < 2.5)
                    || (action == 7 && (x - 13.).abs() < 2.5 && y.abs() < 10.)
            }
        };
        if lit {
            Rgb([243, 248, 255])
        } else if action < 5 {
            Rgb([25, 73, 146])
        } else {
            Rgb([9, 100, 102])
        }
    });
    DynamicImage::ImageRgb8(canvas).resize_exact(64, 64, FilterType::Lanczos3)
}
