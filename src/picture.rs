//! Pictures of the user in black and white.

use crate::label::{Kind, Look};
use crate::raster::Bitmap;
use base64::{Engine, engine::general_purpose::STANDARD};
use image::{DynamicImage, GrayImage, ImageDecoder, ImageEncoder, Luma, codecs::png, imageops};
use std::path::Path;
use std::sync::Arc;

/// Endings of the files that can be opened.
pub const FILES: [&str; 6] = ["png", "jpg", "jpeg", "webp", "bmp", "gif"];
/// Pixels for each dot when a picture is turned into dots.
const FINE: i32 = 4;
/// All a label ever needs: what can be printed, that fine.
const LARGEST: (u32, u32) = (832, 352);

/// A file as an item, in the look that suits it.
pub fn open(file: &Path) -> Result<Kind, String> {
    let data = import(file)?;
    let look = decode(&data).map_or(Look::Photo, |picture| guess(&picture));
    Ok(Kind::Picture { data, look, level: 50 })
}

/// Drawings have few shades, photos have all of them.
fn guess(picture: &GrayImage) -> Look {
    let mut shades = [0u32; 256];
    for pixel in picture.pixels() {
        shades[usize::from(pixel[0])] += 1;
    }
    shades.sort_unstable_by(|a, b| b.cmp(a));
    let most: u32 = shades[..40].iter().sum();
    if most * 3 >= picture.width() * picture.height() * 2 { Look::Drawing } else { Look::Photo }
}

fn decode(data: &str) -> Option<GrayImage> {
    Some(image::load_from_memory(&STANDARD.decode(data).ok()?).ok()?.to_luma8())
}

pub fn size(data: &str) -> Option<(i32, i32)> {
    let data = STANDARD.decode(data).ok()?;
    let reader = image::ImageReader::new(std::io::Cursor::new(data)).with_guessed_format().ok()?;
    let (w, h) = reader.into_dimensions().ok()?;
    Some((w as i32, h as i32))
}

/// Without the empty edge, which would only make the rest smaller.
fn trimmed(picture: GrayImage) -> GrayImage {
    let (mut left, mut top, mut right, mut bottom) = (u32::MAX, u32::MAX, 0, 0);
    for (x, y, pixel) in picture.enumerate_pixels() {
        if pixel[0] < 245 {
            (left, top, right, bottom) = (left.min(x), top.min(y), right.max(x + 1), bottom.max(y + 1));
        }
    }
    if right == 0 {
        return picture;
    }
    imageops::crop_imm(&picture, left, top, right - left, bottom - top).to_image()
}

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
    gray = trimmed(gray);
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

/// Shades from 0, black, to 255.
struct Shades {
    w: usize,
    h: usize,
    values: Vec<f32>,
}

impl Shades {
    fn blurred(&self, sigma: f32) -> Self {
        let reach = (sigma * 3.0).ceil() as usize;
        let mut weights: Vec<f32> = (0..=reach).map(|at| (-((at * at) as f32) / (2.0 * sigma * sigma)).exp()).collect();
        let sum = weights[0] + weights[1..].iter().sum::<f32>() * 2.0;
        weights.iter_mut().for_each(|weight| *weight /= sum);
        // Across and turned, twice.
        let pass = |from: &[f32], w: usize, h: usize| {
            let mut to = vec![0.0; from.len()];
            for y in 0..h {
                let row = &from[y * w..][..w];
                for x in 0..w {
                    let mut value = row[x] * weights[0];
                    for (at, weight) in weights.iter().enumerate().skip(1) {
                        value += (row[x.saturating_sub(at)] + row[(x + at).min(w - 1)]) * weight;
                    }
                    to[x * h + y] = value;
                }
            }
            to
        };
        let turned = pass(&self.values, self.w, self.h);
        Self { w: self.w, h: self.h, values: pass(&turned, self.h, self.w) }
    }

    /// One value for each dot.
    fn dots(&self) -> Self {
        let fine = FINE as usize;
        let (w, h) = (self.w / fine, self.h / fine);
        let mut values = vec![0.0; w * h];
        for (at, value) in self.values.iter().enumerate() {
            values[at / self.w / fine * w + at % self.w / fine] += value / (fine * fine) as f32;
        }
        Self { w, h, values }
    }

    /// From black to white, and with clear edges.
    fn clear(mut self) -> Self {
        let mut sorted = self.values.clone();
        sorted.sort_unstable_by(f32::total_cmp);
        let (low, high) = (sorted[sorted.len() / 100].min(96.0), sorted[(sorted.len() - 1) * 99 / 100].max(160.0));
        self.values.iter_mut().for_each(|value| *value = (*value - low) * 255.0 / (high - low));
        let soft = self.blurred(1.0);
        for (value, soft) in self.values.iter_mut().zip(&soft.values) {
            *value = (*value + (*value - soft) * 1.8).clamp(0.0, 255.0);
        }
        self
    }
}

/// Dots of different density; Atkinson's way loses some of the difference,
/// which keeps light parts clean and dark ones solid.
fn dithered(shades: Shades) -> Vec<bool> {
    let Shades { w, h, mut values } = shades;
    let mut dots = vec![false; w * h];
    for y in 0..h {
        for step in 0..w {
            // Back and forth, so no pattern leans to one side.
            let (x, ahead) = if y % 2 == 0 { (step, 1) } else { (w - 1 - step, -1) };
            let value = values[y * w + x];
            dots[y * w + x] = value < 128.0;
            let rest = (value - if value < 128.0 { 0.0 } else { 255.0 }) / 8.0;
            for (dx, dy) in [(1, 0), (2, 0), (-1, 1), (0, 1), (1, 1), (0, 2)] {
                let at = x as i32 + dx * ahead;
                if at >= 0 && at < w as i32 && y + dy < h {
                    values[(y + dy) * w + at as usize] += rest;
                }
            }
        }
    }
    dots
}

/// What is darker than its surroundings, and what is dark altogether.
fn lined(fine: &Shades, level: f32) -> Vec<bool> {
    let (near, around) = (fine.blurred(1.2), fine.blurred(4.8));
    let least = 6.0 * 2f32.powf(-level / 20.0);
    let dark = 70.0 + level * 1.4;
    let values = near.values.iter().zip(&around.values);
    let values = values.map(|(near, around)| if around - near > least || *near < dark { 1.0 } else { 0.0 }).collect();
    Shades { values, ..*fine }.dots().values.iter().map(|part| *part > 0.4).collect()
}

/// The whole picture, as large as the box allows. `level` is how dark it gets,
/// from 0 to 100.
pub fn draw(data: &Arc<str>, look: Look, level: i32, w: i32, h: i32) -> Option<Bitmap> {
    type Drawn = (Arc<str>, Look, [i32; 3], Option<Bitmap>);
    thread_local! {
        // Moving an item, or changing another one, draws everything again.
        static LAST: std::cell::RefCell<Vec<Drawn>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    let same = |one: &&Drawn| Arc::ptr_eq(&one.0, data) && one.1 == look && one.2 == [level, w, h];
    if let Some(drawn) = LAST.with_borrow(|last| last.iter().find(same).map(|one| one.3.clone())) {
        return drawn;
    }
    let drawn = draw_new(data, look, level, w, h);
    LAST.with_borrow_mut(|last| {
        last.truncate(15);
        last.insert(0, (data.clone(), look, [level, w, h], drawn.clone()));
    });
    drawn
}

fn draw_new(data: &str, look: Look, level: i32, w: i32, h: i32) -> Option<Bitmap> {
    let picture = decode(data)?;
    let scale = (f64::from(w) / f64::from(picture.width())).min(f64::from(h) / f64::from(picture.height()));
    let side = |length: u32, most: i32| ((f64::from(length) * scale).round() as i32).clamp(1, most.max(1));
    let (width, height) = (side(picture.width(), w), side(picture.height(), h));
    let (fine_w, fine_h) = ((width * FINE) as u32, (height * FINE) as u32);
    let fine = imageops::resize(&picture, fine_w, fine_h, imageops::FilterType::CatmullRom);
    let fine = Shades {
        w: fine_w as usize,
        h: fine_h as usize,
        values: fine.pixels().map(|pixel| f32::from(pixel[0])).collect(),
    };
    let level = (level.clamp(0, 100) - 50) as f32;
    let dots = match look {
        Look::Drawing => lined(&fine, level),
        Look::Photo => {
            let mut shades = fine.dots().clear();
            let power = 0.75 * 2f32.powf(level / 25.0);
            shades.values.iter_mut().for_each(|value| *value = 255.0 * (*value / 255.0).powf(power));
            dithered(shades)
        }
        Look::Solid => fine.dots().clear().values.iter().map(|value| *value < 128.0 + level * 2.2).collect(),
    };
    let (left, top) = ((w - width) / 2, (h - height) / 2);
    Some(Bitmap::from_fn(w, h, |x, y| {
        let (x, y) = (x - left, y - top);
        x >= 0 && y >= 0 && x < width && y < height && dots[(y * width + x) as usize]
    }))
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
    fn a_darker_photo_has_more_dots() {
        let photo = gray(128, 255, 900, 900);
        let [light, half, dark] = [20, 50, 80].map(|level| black_dots(&draw(&photo, Look::Photo, level, 60, 60).unwrap()));
        assert!(light + 300 < half && half + 300 < dark, "{light} {half} {dark}");
        assert!((900..1800).contains(&half), "{half}");
    }

    #[test]
    fn thin_lines_of_a_drawing_are_kept() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("lines.png");
        // Lines of 5 pixels, which are half a dot, between two light shades.
        image::GrayImage::from_fn(880, 880, |x, y| {
            Luma([if (438..443).contains(&x) { 60 } else if y < 440 { 200 } else { 160 }])
        })
        .save(&file)
        .unwrap();
        let Kind::Picture { data, look, level } = open(&file).unwrap() else { panic!() };
        assert_eq!(look, Look::Drawing);
        let drawn = draw(&data, look, level, 88, 88).unwrap();
        assert!((0..88).all(|y| (42..46).any(|x| drawn.get(x, y))));
        assert!(black_dots(&drawn) < 88 * 5, "{}", black_dots(&drawn));
        assert_eq!(size(&data), Some((352, 352)));
    }

    #[test]
    fn a_photo_is_recognized_and_empty_edges_are_cut() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("photo.png");
        image::GrayImage::from_fn(300, 200, |x, y| {
            Luma([if (20..276).contains(&x) && y >= 50 { (x - 20) as u8 } else { 255 }])
        })
        .save(&file)
        .unwrap();
        let Kind::Picture { data, look, .. } = open(&file).unwrap() else { panic!() };
        assert_eq!((look, size(&data)), (Look::Photo, Some((245, 150))));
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
        assert!(draw(&"broken".into(), Look::Photo, 50, 10, 10).is_none());
    }
}
