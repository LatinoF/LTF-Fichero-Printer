//! QR codes and barcodes, with bars and squares of whole dots.

use crate::label::{Style, Symbology};
use crate::raster::Bitmap;
use crate::text;
use barcoders::sym::{code128::Code128, ean8::EAN8, ean13::EAN13};
use qrcodegen::{QrCode, QrCodeEcc};

const FINE: &str = "Small print: it may not scan";

type Drawn = (Bitmap, Option<&'static str>);

/// A code as large as the box allows, in its middle.
pub fn qr(data: &str, w: i32, h: i32) -> Drawn {
    let empty = Bitmap::new(w, h);
    if data.is_empty() {
        return (empty, None);
    }
    let Ok(code) = QrCode::encode_text(data, QrCodeEcc::Low) else {
        return (empty, Some("Too long for a QR code"));
    };
    let size = code.size();
    let scale = w.min(h) / size;
    if scale == 0 {
        return (empty, Some("Too long for this size"));
    }
    let (left, top) = ((w - size * scale) / 2, (h - size * scale) / 2);
    let bitmap = Bitmap::from_fn(w, h, |x, y| {
        // Outside of the code is white.
        code.get_module((x - left).div_euclid(scale), (y - top).div_euclid(scale))
    });
    (bitmap, (scale < 2).then_some(FINE))
}

/// The bars of a code, and the text that belongs under them.
fn bars(data: &str, symbology: Symbology) -> Result<(Vec<u8>, String), &'static str> {
    let data = data.trim();
    match symbology {
        Symbology::Code128 => {
            if !data.bytes().all(|c| (b' '..=b'~').contains(&c)) {
                return Err("Only plain letters, digits, and signs");
            }
            // Pairs of digits take half the room.
            let digits = data.len().is_multiple_of(2) && data.bytes().all(|c| c.is_ascii_digit());
            let start = if digits { '\u{0106}' } else { '\u{0181}' };
            let code = Code128::new(format!("{start}{data}")).map_err(|_| "This cannot be a barcode")?;
            Ok((code.encode(), data.to_owned()))
        }
        Symbology::Ean13 | Symbology::Ean8 => {
            let (length, wrong) = if symbology == Symbology::Ean13 {
                (12, "Needs 12 digits, or 13 with the check digit")
            } else {
                (7, "Needs 7 digits, or 8 with the check digit")
            };
            if !data.bytes().all(|c| c.is_ascii_digit()) || !(length..=length + 1).contains(&data.len()) {
                return Err(wrong);
            }
            let bars = if symbology == Symbology::Ean13 {
                EAN13::new(data).map(|code| code.encode())
            } else {
                EAN8::new(data).map(|code| code.encode())
            };
            let bars = bars.map_err(|_| "The check digit is wrong")?;
            Ok((bars, format!("{}{}", &data[..length], check_digit(&data[..length]))))
        }
    }
}

/// The last digit of an EAN code: weights 3 and 1 in turn, from the right.
fn check_digit(digits: &str) -> u32 {
    let sum: u32 = digits
        .bytes()
        .rev()
        .enumerate()
        .map(|(index, digit)| u32::from(digit - b'0') * if index % 2 == 0 { 3 } else { 1 })
        .sum();
    (10 - sum % 10) % 10
}

pub fn barcode(data: &str, symbology: Symbology, caption: bool, w: i32, h: i32) -> Drawn {
    let empty = Bitmap::new(w, h);
    if data.trim().is_empty() {
        return (empty, None);
    }
    let (bars, written) = match bars(data, symbology) {
        Ok(found) => found,
        Err(problem) => return (empty, Some(problem)),
    };
    let count = bars.len() as i32;
    let scale = w / count;
    if scale == 0 {
        return (empty, Some("Too long for this width"));
    }
    let left = (w - count * scale) / 2;
    let below = if caption { (h / 4).clamp(10, 20) } else { 0 };
    let height = (h - below - i32::from(caption) * 2).max(1);
    let mut bitmap = Bitmap::from_fn(w, h, |x, y| {
        let bar = (x - left).div_euclid(scale);
        y < height && bar >= 0 && bar < count && bars[bar as usize] == 1
    });
    if caption && below < h {
        let style = Style { font: "Arial".into(), bold: false, ..Style::default() };
        let (line, _) = text::draw(&written, &style, w, below);
        for y in 0..below {
            for x in 0..w {
                if line.get(x, y) {
                    bitmap.set(x, h - below + y, true);
                }
            }
        }
    }
    (bitmap, (scale < 2).then_some(FINE))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_qr_code_is_square_and_in_the_middle() {
        let (bitmap, problem) = qr("https://example.com", 120, 96);
        let ink = bitmap.ink().unwrap();
        assert_eq!(problem, None);
        assert_eq!(ink.w, ink.h);
        assert!(ink.w >= 75 && (ink.x - (120 - ink.right())).abs() <= 1);
        assert!(qr(&"x".repeat(4000), 96, 96).1.is_some());
        assert_eq!(qr(&"x".repeat(250), 96, 96).1, Some(FINE));
    }

    #[test]
    fn check_digits_are_added_and_checked() {
        assert_eq!(bars("400638133393", Symbology::Ean13).unwrap().1, "4006381333931");
        assert!(bars("4006381333931", Symbology::Ean13).is_ok());
        assert_eq!(bars("4006381333932", Symbology::Ean13), Err("The check digit is wrong"));
        assert_eq!(bars("9638507", Symbology::Ean8).unwrap().1, "96385074");
        assert!(bars("12", Symbology::Ean8).is_err());
        assert!(bars("12345678901x", Symbology::Ean13).is_err());
    }

    #[test]
    fn digits_make_a_shorter_barcode() {
        let digits = bars("12345678", Symbology::Code128).unwrap().0.len();
        let letters = bars("abcdefgh", Symbology::Code128).unwrap().0.len();
        assert!(digits < letters);
        assert!(bars("né", Symbology::Code128).is_err());
    }

    #[test]
    fn the_bars_leave_room_for_the_text() {
        let (plain, _) = barcode("LTF-1", Symbology::Code128, false, 220, 60);
        let (named, _) = barcode("LTF-1", Symbology::Code128, true, 220, 60);
        let first = plain.ink().unwrap().x;
        assert!(plain.get(first, 59) && !named.get(first, 59));
        assert!(barcode(&"x".repeat(60), Symbology::Code128, false, 220, 60).1.is_some());
    }
}
