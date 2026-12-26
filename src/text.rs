//! Text in pure black and white, drawn by GDI: its hinting is made for few
//! dots, and it knows every font of the PC.

use crate::label::{Align, Style};
use crate::raster::Bitmap;
use std::collections::BTreeSet;
use windows_sys::Win32::Foundation::{COLORREF, LPARAM, SIZE};
use windows_sys::Win32::Graphics::Gdi::*;

const BLACK: COLORREF = 0;
const WHITE: COLORREF = 0x00ff_ffff;
/// Smallest text that still prints as letters.
const SMALLEST: i32 = 7;

/// Every font of the PC, by name.
pub fn fonts() -> Vec<String> {
    unsafe extern "system" fn each(
        font: *const LOGFONTW,
        _: *const TEXTMETRICW,
        _: u32,
        found: LPARAM,
    ) -> i32 {
        let (font, found) = unsafe { (&*font, &mut *(found as *mut BTreeSet<String>)) };
        let length = font.lfFaceName.iter().position(|c| *c == 0).unwrap_or(font.lfFaceName.len());
        let name = String::from_utf16_lossy(&font.lfFaceName[..length]);
        // The ones with an @ are for vertical text.
        if !name.starts_with('@') && !name.is_empty() {
            found.insert(name);
        }
        1
    }
    let mut found = BTreeSet::new();
    unsafe {
        let screen = GetDC(std::ptr::null_mut());
        let mut all: LOGFONTW = std::mem::zeroed();
        all.lfCharSet = DEFAULT_CHARSET;
        EnumFontFamiliesExW(screen, &all, Some(each), (&raw mut found) as LPARAM, 0);
        ReleaseDC(std::ptr::null_mut(), screen);
    }
    found.into_iter().collect()
}

/// A white picture GDI can draw on.
struct Sheet {
    context: HDC,
    bitmap: HBITMAP,
    before: HGDIOBJ,
    pixels: *mut u32,
    width: i32,
    height: i32,
}

impl Sheet {
    fn new(width: i32, height: i32) -> Option<Self> {
        unsafe {
            let context = CreateCompatibleDC(std::ptr::null_mut());
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = width;
            info.bmiHeader.biHeight = -height;
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            let mut pixels = std::ptr::null_mut();
            let bitmap =
                CreateDIBSection(context, &info, DIB_RGB_COLORS, &mut pixels, std::ptr::null_mut(), 0);
            if bitmap.is_null() || pixels.is_null() {
                DeleteDC(context);
                return None;
            }
            let before = SelectObject(context, bitmap);
            SetTextColor(context, BLACK);
            SetBkColor(context, WHITE);
            SetBkMode(context, TRANSPARENT as i32);
            Some(Self { context, bitmap, before, pixels: pixels.cast(), width, height })
        }
    }

    /// Width of the text and height of its line, in the font that is selected.
    fn measure(&self, text: &str) -> (i32, i32) {
        let text: Vec<u16> = text.encode_utf16().collect();
        let mut size = SIZE { cx: 0, cy: 0 };
        unsafe { GetTextExtentPoint32W(self.context, text.as_ptr(), text.len() as i32, &mut size) };
        (size.cx, size.cy)
    }

    /// Breaks text between words. A word that is too long gets its own line.
    fn lines(&self, text: &str, width: i32) -> Vec<String> {
        let mut lines = Vec::new();
        for paragraph in text.lines() {
            let mut line = String::new();
            for word in paragraph.split(' ') {
                let longer = if line.is_empty() { word.to_owned() } else { format!("{line} {word}") };
                if !line.is_empty() && self.measure(&longer).0 > width {
                    lines.push(std::mem::replace(&mut line, word.to_owned()));
                } else {
                    line = longer;
                }
            }
            lines.push(line);
        }
        lines
    }

    /// Draws text from `around` to the right and down, `width` wide, which large
    /// letters can leave. The second value is false when the sheet is too small
    /// for all lines. Not with `DrawText`: it drops the lines after a word that
    /// is wider than its area.
    fn draw(&self, text: &str, style: &Style, size: i32, around: i32, width: i32) -> (Bitmap, bool) {
        let mut face: Vec<u16> = style.font.encode_utf16().take(31).collect();
        face.push(0);
        let count = (self.width * self.height) as usize;
        unsafe {
            std::slice::from_raw_parts_mut(self.pixels, count).fill(0x00ff_ffff);
            let font = CreateFontW(
                -size,
                0,
                0,
                0,
                if style.bold { FW_BOLD } else { FW_NORMAL } as i32,
                u32::from(style.italic),
                u32::from(style.underline),
                0,
                u32::from(DEFAULT_CHARSET),
                u32::from(OUT_TT_PRECIS),
                u32::from(CLIP_DEFAULT_PRECIS),
                u32::from(NONANTIALIASED_QUALITY),
                u32::from(FF_DONTCARE),
                face.as_ptr(),
            );
            let old = SelectObject(self.context, font);
            let height = self.measure("A").1;
            let mut y = around;
            for line in self.lines(text, width) {
                let free = width - self.measure(&line).0;
                let x = match style.align {
                    Align::Left => 0,
                    Align::Center => free / 2,
                    Align::Right => free,
                };
                let line: Vec<u16> = line.encode_utf16().collect();
                TextOutW(self.context, around + x, y, line.as_ptr(), line.len() as i32);
                y += height;
            }
            GdiFlush();
            SelectObject(self.context, old);
            DeleteObject(font);
            let pixels = std::slice::from_raw_parts(self.pixels, count);
            let drawn = Bitmap::from_fn(self.width, self.height, |x, y| {
                pixels[(y * self.width + x) as usize] & 0xff < 0x80
            });
            (drawn, y <= self.height)
        }
    }
}

impl Drop for Sheet {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.context, self.before);
            DeleteObject(self.bitmap);
            DeleteDC(self.context);
        }
    }
}

/// Text in a box of the given size. Lines break between words. With
/// `style.fit` it is as large as the box allows; otherwise what does not fit is
/// cut off, and the second value says so.
pub fn draw(text: &str, style: &Style, width: i32, height: i32) -> (Bitmap, bool) {
    let mut result = Bitmap::new(width, height);
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let text = text.trim_end();
    if text.is_empty() || width <= 0 || height <= 0 {
        return (result, false);
    }
    // Room for letters that reach out of their box, such as italic ones.
    let around = height.max(style.size) / 2 + 8;
    let below = if style.fit { height * 2 } else { height.max(style.size) * 3 };
    let Some(sheet) = Sheet::new(width + around * 2, around * 2 + below) else {
        return (result, true);
    };
    let at = |size: i32| sheet.draw(text, style, size, around, width);
    let fits = |(drawn, whole): &(Bitmap, bool)| {
        *whole
            && drawn.ink().is_none_or(|ink| {
                ink.w <= width && ink.h <= height && ink.x >= around - 2 && ink.right() <= around + width + 2
            })
    };
    let (drawn, whole) = if style.fit {
        // Not a binary search: a size at which a line breaks can fit again.
        const STEP: i32 = 4;
        let mut size = (height * 3 / 2).max(SMALLEST);
        while size > SMALLEST && !fits(&at(size)) {
            size = (size - STEP).max(SMALLEST);
        }
        let mut best = at(size);
        for larger in size + 1..size + STEP {
            let drawn = at(larger);
            if !fits(&drawn) {
                break;
            }
            best = drawn;
        }
        best
    } else {
        at(style.size.max(SMALLEST))
    };
    let Some(ink) = drawn.ink() else {
        return (result, false);
    };
    let cut = !whole || ink.w > width || ink.h > height;
    // The middle is the one of the ink: the space fonts keep beside a letter
    // would move it. Otherwise the text stays where its alignment put it, moved
    // in if it leaves the box.
    let x = match style.align {
        Align::Center => (width - ink.w) / 2,
        _ => (ink.x - around).min(width - ink.w),
    }
    .max(0);
    let y = (height - ink.h) / 2;
    for row in 0..ink.h {
        for column in 0..ink.w {
            if drawn.get(ink.x + column, ink.y + row) {
                result.set(x + column, y + row, true);
            }
        }
    }
    (result, cut)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn style(fit: bool, size: i32) -> Style {
        Style { font: "Arial".into(), fit, size, ..Style::default() }
    }

    #[test]
    fn fitting_text_fills_its_box() {
        let (drawn, cut) = draw("Milk", &style(true, 0), 220, 96);
        let ink = drawn.ink().unwrap();
        assert!(!cut);
        assert!(ink.w > 200 || ink.h > 86, "{ink:?}");
        // In the middle, as far as whole dots allow.
        assert!((ink.x - (220 - ink.right())).abs() <= 1, "{ink:?}");
        assert!((ink.y - (96 - ink.bottom())).abs() <= 1, "{ink:?}");
    }

    #[test]
    fn long_text_breaks_into_lines() {
        let (one, _) = draw("Extra virgin olive oil", &style(false, 20), 400, 96);
        let (more, cut) = draw("Extra virgin olive oil", &style(false, 20), 90, 96);
        assert!(!cut);
        assert!(more.ink().unwrap().h > one.ink().unwrap().h * 2);
    }

    #[test]
    fn no_line_is_lost_when_text_fills_its_box() {
        for text in ["Olive\noil 1", "Olive\roil 1", "a\nb\nc\nd"] {
            let (drawn, _) = draw(text, &Style { font: "Segoe UI".into(), ..style(true, 0) }, 220, 96);
            let ink = drawn.ink().unwrap();
            // Lines without any ink are what separates the lines of text.
            let rows: Vec<_> = (0..96).map(|y| (0..220).any(|x| drawn.get(x, y))).collect();
            let blocks = rows.windows(2).filter(|two| !two[0] && two[1]).count() + usize::from(rows[0]);
            assert!(blocks >= text.split(['\n', '\r']).count(), "{text:?} {ink:?}");
        }
    }

    #[test]
    fn text_that_is_too_large_is_reported() {
        assert!(draw("Refrigerator", &style(false, 90), 60, 40).1);
        assert!(!draw("Refrigerator", &style(true, 90), 60, 40).1);
        assert!(draw("", &style(true, 0), 60, 40).0.ink().is_none());
    }

    #[test]
    fn underlined_text_has_a_line_and_still_fits() {
        // No letter here goes below the line of the text.
        let at = |underline, fit| draw("Tea", &Style { underline, ..style(fit, 40) }, 220, 90);
        let (plain, lined) = (at(false, false).0.ink().unwrap(), at(true, false).0);
        let ink = lined.ink().unwrap();
        assert!(ink.h > plain.h, "{ink:?}");
        assert!((ink.x..ink.right()).all(|x| lined.get(x, ink.bottom() - 1)));
        let (filled, cut) = at(true, true);
        assert!(!cut && filled.ink().unwrap().h <= 90);
    }

    #[test]
    fn left_and_right_are_told_apart() {
        let at = |align| draw("Tea", &Style { align, ..style(false, 24) }, 220, 40).0.ink().unwrap();
        assert!(at(Align::Left).x <= 3);
        assert!(at(Align::Right).right() >= 217);
    }

    #[test]
    fn the_fonts_of_windows_are_found() {
        assert!(fonts().iter().any(|font| font == "Arial"));
    }
}
