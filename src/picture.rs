//! Pictures of the user in black and white.

use crate::raster::Bitmap;
use base64::{Engine, engine::general_purpose::STANDARD};
use image::{DynamicImage, GrayImage, ImageDecoder, ImageEncoder, Luma, codecs::png, imageops};
use std::path::Path;
use std::sync::Arc;

/// Endings of the files that can be opened.
pub const FILES: [&str; 6] = ["png", "jpg", "jpeg", "webp", "bmp", "gif"];
/// Twice the size of the label is all a label ever needs.
const LARGEST: (u32, u32) = (480, 224);

/// Reads a file and keeps a small gray copy of it.
pub fn import(file: &Path) -> Result<Arc<str>, String> {
    const OTHER: &str = "This file is not a picture that can be opened";
    let mut decoder = image::ImageReader::open(file)
        .and_then(|reader| reader.with_guessed_format())
        .map_err(|_| "Cannot read the picture")?
        .into_decoder()
        .map_err(|_| OTHER)?;
    // Phones store photos as the camera was held, and how to turn them.
    let turned = decoder.orientation();
    let mut picture = DynamicImage::from_decoder(decoder).map_err(|_| OTHER)?;
    if let Ok(turned) = turned {
        picture.apply_orientation(turned);
    }
    let picture = picture.to_rgba8();
    // Transparent is white, like the label.
    let mut gray = GrayImage::from_fn(picture.width(), picture.height(), |x, y| {
        let [r, g, b, a] = picture.get_pixel(x, y).0.map(u32::from);
        let light = (r * 299 + g * 587 + b * 114) / 1000;
        Luma([((light * a + 255 * (255 - a)) / 255) as u8])
    });
    let scale = (f64::from(LARGEST.0) / f64::from(gray.width()))
        .min(f64::from(LARGEST.1) / f64::from(gray.height()));
    if scale < 1.0 {
        let small = |side: u32| ((f64::from(side) * scale).round() as u32).max(1);
        gray = imageops::resize(
            &gray,
            small(gray.width()),
            small(gray.height()),
            imageops::FilterType::Lanczos3,
        );
    }
    let mut data = Vec::new();
    png::PngEncoder::new(&mut data)
        .write_image(&gray, gray.width(), gray.height(), image::ExtendedColorType::L8)
        .map_err(|_| "Cannot convert the picture")?;
    Ok(STANDARD.encode(data).into())
}

/// The whole picture, as large as the box allows. `level` is how dark it gets,
/// from 0 to 100; a photo gets dots of different density instead of plain
/// black and white.
pub fn draw(data: &str, photo: bool, level: i32, w: i32, h: i32) -> Option<Bitmap> {
    let picture = image::load_from_memory(&STANDARD.decode(data).ok()?).ok()?.to_luma8();
    let scale = (f64::from(w) / f64::from(picture.width())).min(f64::from(h) / f64::from(picture.height()));
    let side = |length: u32, most: i32| ((f64::from(length) * scale).round() as i32).clamp(1, most.max(1));
    let (width, height) = (side(picture.width(), w), side(picture.height(), h));
    let small = imageops::resize(&picture, width as u32, height as u32, imageops::FilterType::Triangle);
    let (left, top) = ((w - width) / 2, (h - height) / 2);
    // How far the values move towards black.
    let shift = (level.clamp(0, 100) - 50) as f32 * 2.2;
    let mut values: Vec<f32> = small.pixels().map(|pixel| f32::from(pixel[0]) - shift).collect();
    let mut bitmap = Bitmap::new(w, h);
    for y in 0..height {
        for x in 0..width {
            let at = (y * width + x) as usize;
            let value = values[at];
            let black = value < 128.0;
            if black {
                bitmap.set(left + x, top + y, true);
            }
            if photo {
                // Floyd-Steinberg: the neighbours make up for the difference.
                let rest = (value - if black { 0.0 } else { 255.0 }).clamp(-255.0, 255.0) / 16.0;
                for (dx, dy, part) in [(1, 0, 7.0), (-1, 1, 3.0), (0, 1, 5.0), (1, 1, 1.0)] {
                    let (nx, ny) = (x + dx, y + dy);
                    if nx >= 0 && nx < width && ny < height {
                        values[(ny * width + nx) as usize] += rest * part;
                    }
                }
            }
        }
    }
    Some(bitmap)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn black_dots(bitmap: &Bitmap) -> i32 {
        (0..bitmap.h).flat_map(|y| (0..bitmap.w).map(move |x| (x, y))).filter(|(x, y)| bitmap.get(*x, *y)).count()
            as i32
    }

    fn gray(value: u8, alpha: u8, w: u32, h: u32) -> Arc<str> {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("picture.png");
        image::RgbaImage::from_pixel(w, h, image::Rgba([value, value, value, alpha])).save(&file).unwrap();
        import(&file).unwrap()
    }

    #[test]
    fn a_photo_keeps_its_brightness() {
        let half = draw(&gray(128, 255, 900, 900), true, 50, 60, 60).unwrap();
        assert!((black_dots(&half) - 1800).abs() < 120, "{}", black_dots(&half));
        let darker = draw(&gray(128, 255, 900, 900), true, 80, 60, 60).unwrap();
        assert!(black_dots(&darker) > black_dots(&half) + 400);
    }

    #[test]
    fn the_shape_is_kept_and_transparent_is_white() {
        let wide = draw(&gray(0, 255, 200, 50), false, 50, 60, 60).unwrap();
        let ink = wide.ink().unwrap();
        assert_eq!((ink.w, ink.h, ink.y), (60, 15, 22));
        assert!(draw(&gray(0, 0, 20, 20), false, 50, 60, 60).unwrap().ink().is_none());
    }

    #[test]
    fn a_photo_of_a_turned_phone_is_upright() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("photo.jpg");
        image::RgbImage::new(40, 20).save(&file).unwrap();
        let plain = std::fs::read(&file).unwrap();
        // Right after the start of the file: a quarter turn, as Exif tells it.
        let exif = b"\xff\xe1\x00\x22Exif\0\0MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0";
        std::fs::write(&file, [&plain[..2], exif, &plain[2..]].concat()).unwrap();
        let data = STANDARD.decode(&*import(&file).unwrap()).unwrap();
        let picture = image::load_from_memory(&data).unwrap();
        assert_eq!((picture.width(), picture.height()), (20, 40));
    }

    #[test]
    fn other_files_are_refused() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("text.png");
        std::fs::write(&file, "text").unwrap();
        assert!(import(&file).is_err());
        assert!(draw("broken", true, 50, 10, 10).is_none());
    }
}
