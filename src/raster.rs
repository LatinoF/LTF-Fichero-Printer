//! Turns a label into the dots the printer burns. The preview shows the same
//! dots, so what is on screen is what comes out.

use crate::label::*;
use crate::{codes, picture, text};
use image::{ImageEncoder, codecs::png};

/// Dots of the print head, across the label.
pub const HEAD: i32 = 96;
/// Where the head starts on the label, in dots from its left and top edge.
/// Measured on printed labels; see the test of the real printer.
const FIRST: (i32, i32) = (14, 4);
/// Lines of a print, up to the end of what can be printed.
const LINES: i32 = PRINTABLE.right() - FIRST.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Bitmap {
    pub w: i32,
    pub h: i32,
    dots: Vec<bool>,
}

impl Bitmap {
    pub fn new(w: i32, h: i32) -> Self {
        Self { w, h, dots: vec![false; (w.max(0) * h.max(0)) as usize] }
    }

    pub fn from_fn(w: i32, h: i32, mut dot: impl FnMut(i32, i32) -> bool) -> Self {
        let mut bitmap = Self::new(w, h);
        for y in 0..h {
            for x in 0..w {
                bitmap.dots[(y * w + x) as usize] = dot(x, y);
            }
        }
        bitmap
    }

    /// White outside of the picture.
    pub fn get(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && x < self.w && y < self.h && self.dots[(y * self.w + x) as usize]
    }

    pub fn set(&mut self, x: i32, y: i32, black: bool) {
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            self.dots[(y * self.w + x) as usize] = black;
        }
    }

    /// The smallest area with all black dots.
    pub fn ink(&self) -> Option<Area> {
        let (mut left, mut top, mut right, mut bottom) = (i32::MAX, i32::MAX, -1, -1);
        for y in 0..self.h {
            for x in 0..self.w {
                if self.dots[(y * self.w + x) as usize] {
                    left = left.min(x);
                    right = right.max(x);
                    top = top.min(y);
                    bottom = bottom.max(y);
                }
            }
        }
        (right >= 0).then(|| Area { x: left, y: top, w: right - left + 1, h: bottom - top + 1 })
    }

    /// Turned a quarter clockwise, `turns` times.
    fn turned(self, turns: u8) -> Self {
        (0..turns % 4).fold(self, |old, _| {
            Self::from_fn(old.h, old.w, |x, y| old.get(y, old.h - 1 - x))
        })
    }

    /// As a PNG with `scale` pixels per dot; white is transparent.
    pub fn png(&self, scale: i32) -> Vec<u8> {
        let mut pixels = Vec::with_capacity((self.w * self.h * scale * scale * 2) as usize);
        for y in 0..self.h {
            let start = pixels.len();
            for x in 0..self.w {
                for _ in 0..scale {
                    pixels.extend([0x14, if self.get(x, y) { 255 } else { 0 }]);
                }
            }
            let row = start..pixels.len();
            for _ in 1..scale {
                pixels.extend_from_within(row.clone());
            }
        }
        let mut file = Vec::new();
        let encoder = png::PngEncoder::new_with_quality(
            &mut file,
            png::CompressionType::Fast,
            png::FilterType::NoFilter,
        );
        let written = encoder.write_image(
            &pixels,
            (self.w * scale) as u32,
            (self.h * scale) as u32,
            image::ExtendedColorType::La8,
        );
        if written.is_err() {
            file.clear();
        }
        file
    }
}

/// One item in its own box, before it is turned, and what is wrong with it.
fn draw_kind(kind: &Kind, w: i32, h: i32) -> (Bitmap, Option<&'static str>) {
    const CUT: &str = "The text does not fit";
    let words = |text: &str, style: &Style| {
        let (bitmap, cut) = text::draw(text, style, w, h);
        (bitmap, cut.then_some(CUT))
    };
    match kind {
        Kind::Text { text, style } => words(text, style),
        Kind::Date { format, days, style } => words(&date_text(today(), *days, *format), style),
        Kind::Symbol { glyph } => {
            let style = Style { font: "Segoe UI Emoji".into(), bold: false, ..Style::default() };
            (text::draw(glyph, &style, w, h).0, None)
        }
        Kind::Qr { data } => codes::qr(data, w, h),
        Kind::Barcode { data, symbology, caption } => codes::barcode(data, *symbology, *caption, w, h),
        Kind::Picture { data, photo, level } => match picture::draw(data, *photo, *level, w, h) {
            Some(bitmap) => (bitmap, None),
            None => (Bitmap::new(w, h), Some("The picture cannot be read")),
        },
        Kind::Shape { form, thickness, filled } => (shape(*form, *thickness, *filled, w, h), None),
    }
}

fn shape(form: Form, thickness: i32, filled: bool, w: i32, h: i32) -> Bitmap {
    let thickness = thickness.max(1);
    if form == Form::Line {
        // Along the longer side, in the middle of the other.
        let thick = thickness.min(w.min(h));
        let (line, across) = if w >= h { (h, false) } else { (w, true) };
        let start = (line - thick) / 2;
        return Bitmap::from_fn(w, h, |x, y| {
            let at = if across { x } else { y };
            at >= start && at < start + thick
        });
    }
    // Whether the middle of a dot is inside of the form, made smaller by `inset`.
    let inside = |x: i32, y: i32, inset: i32| {
        let (width, height) = (f64::from(w - inset * 2), f64::from(h - inset * 2));
        if width <= 0.0 || height <= 0.0 {
            return false;
        }
        let (x, y) = (f64::from(x - inset) + 0.5, f64::from(y - inset) + 0.5);
        if x < 0.0 || y < 0.0 || x > width || y > height {
            return false;
        }
        match form {
            Form::Ellipse => {
                let (dx, dy) = (x / width * 2.0 - 1.0, y / height * 2.0 - 1.0);
                dx * dx + dy * dy <= 1.0
            }
            Form::Rounded => {
                let radius = (f64::from(w.min(h)) / 4.0 - f64::from(inset)).max(0.0);
                let dx = (radius - x).max(x - (width - radius)).max(0.0);
                let dy = (radius - y).max(y - (height - radius)).max(0.0);
                dx * dx + dy * dy <= radius * radius
            }
            Form::Rectangle | Form::Line => true,
        }
    };
    Bitmap::from_fn(w, h, |x, y| inside(x, y, 0) && (filled || !inside(x, y, thickness)))
}

/// The box of an item on the label, and what is wrong with it.
pub fn draw_item(item: &Item) -> (Bitmap, Option<&'static str>) {
    let (w, h) = (item.area.w, item.area.h);
    let (w, h) = if item.turns % 2 == 1 { (h, w) } else { (w, h) };
    let (bitmap, problem) = draw_kind(&item.kind, w, h);
    (bitmap.turned(item.turns), problem)
}

/// What is wrong with an item, in a few words.
pub fn problem(item: &Item) -> Option<&'static str> {
    let (bitmap, problem) = draw_item(item);
    problem.or_else(|| {
        let all = Area { x: 0, y: 0, w: bitmap.w, h: bitmap.h };
        let ink = if item.inverted { all } else { bitmap.ink()? };
        let (x, y) = (item.area.x + ink.x, item.area.y + ink.y);
        let inside = PRINTABLE.contains(x, y) && PRINTABLE.contains(x + ink.w - 1, y + ink.h - 1);
        (!inside).then_some("Outside of the frame nothing is printed")
    })
}

/// The label as it will be printed, without what the printer cannot reach.
pub fn draw(label: &Label) -> Bitmap {
    let mut canvas = Bitmap::new(WIDTH, HEIGHT);
    for item in &label.items {
        let (bitmap, _) = draw_item(item);
        for y in 0..bitmap.h {
            for x in 0..bitmap.w {
                let (at_x, at_y) = (item.area.x + x, item.area.y + y);
                if !PRINTABLE.contains(at_x, at_y) {
                    continue;
                }
                if item.inverted {
                    canvas.set(at_x, at_y, !bitmap.get(x, y));
                } else if bitmap.get(x, y) {
                    canvas.set(at_x, at_y, true);
                }
            }
        }
    }
    canvas
}

/// The lines for the print head, 12 bytes each, only as many as can be printed.
/// The label leaves the printer with its left edge first. `right` and `down`
/// move the print, in dots.
pub fn lines(canvas: &Bitmap, right: i32, down: i32) -> Vec<u8> {
    let mut data = Vec::with_capacity((LINES * HEAD / 8) as usize);
    for line in 0..LINES {
        for byte in 0..HEAD / 8 {
            let bits = (0..8).fold(0u8, |bits, bit| {
                let x = FIRST.0 + line - right;
                let y = FIRST.1 + HEAD - 1 - (byte * 8 + bit) - down;
                bits << 1 | u8::from(canvas.get(x, y))
            });
            data.push(bits);
        }
    }
    data
}

#[cfg(test)]
mod tests {
    use super::*;

    fn label(kind: Kind, area: Area) -> Label {
        Label { items: vec![Item { id: 1, area, turns: 0, inverted: false, kind }], ..Label::default() }
    }

    fn block() -> Kind {
        Kind::Shape { form: Form::Rectangle, thickness: 1, filled: true }
    }

    #[test]
    fn the_first_line_is_the_left_edge_and_the_first_dot_the_bottom() {
        // A corner at the bottom left of what can be printed.
        let canvas = draw(&label(block(), Area { x: 16, y: 92, w: 8, h: 8 }));
        let data = lines(&canvas, 0, 0);
        assert_eq!(data.len(), 210 * 12);
        let line = |number: usize| &data[number * 12..][..12];
        assert!(line(1).iter().all(|byte| *byte == 0));
        assert_eq!(line(2), [0xff, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(line(9)[0], 0xff);
        assert!(line(10).iter().all(|byte| *byte == 0));
        // Moved right by 2 and up by 3 dots.
        let data = lines(&canvas, 2, -3);
        assert_eq!(data[3 * 12], 0);
        assert_eq!(data[4 * 12..][..2], [0x1f, 0xe0]);
    }

    #[test]
    fn nothing_is_shown_that_cannot_be_printed() {
        let canvas = draw(&label(block(), Area { x: 0, y: 0, w: WIDTH, h: HEIGHT }));
        assert_eq!(canvas.ink(), Some(PRINTABLE));
        let burnt: u32 = lines(&canvas, 0, 0).iter().map(|byte| byte.count_ones()).sum();
        assert_eq!(burnt, (PRINTABLE.w * PRINTABLE.h) as u32);
    }

    #[test]
    fn it_says_when_something_is_cut_off() {
        let at = |x| problem(&label(block(), Area { x, y: 20, w: 20, h: 20 }).items[0]);
        assert_eq!(at(16), None);
        assert!(at(15).is_some());
        assert_eq!(at(204), None);
        assert!(at(205).is_some());
    }

    #[test]
    fn turning_moves_the_top_to_the_right() {
        let mut bitmap = Bitmap::new(3, 2);
        bitmap.set(0, 0, true);
        let turned = bitmap.clone().turned(1);
        assert_eq!((turned.w, turned.h), (2, 3));
        assert!(turned.get(1, 0));
        assert_eq!(bitmap.clone().turned(4), bitmap);
    }

    #[test]
    fn inverted_items_cover_what_is_below() {
        let area = Area { x: 20, y: 20, w: 20, h: 20 };
        let mut label = label(block(), area);
        label.items.push(Item { id: 2, inverted: true, ..label.items[0].clone() });
        assert_eq!(draw(&label).ink(), None);
    }

    #[test]
    fn frames_are_hollow_and_lines_follow_the_longer_side() {
        let frame = shape(Form::Ellipse, 2, false, 40, 20);
        assert!(frame.get(20, 0) && !frame.get(20, 10) && !frame.get(0, 0));
        assert!(shape(Form::Ellipse, 2, true, 40, 20).get(20, 10));
        assert!(!shape(Form::Rounded, 2, false, 40, 20).get(0, 0));
        assert_eq!(shape(Form::Line, 2, false, 40, 10).ink(), Some(Area { x: 0, y: 4, w: 40, h: 2 }));
        assert_eq!(shape(Form::Line, 2, false, 10, 40).ink(), Some(Area { x: 4, y: 0, w: 2, h: 40 }));
    }

    #[test]
    fn the_preview_is_a_picture_of_the_dots() {
        let file = draw(&label(block(), Area { x: 20, y: 20, w: 10, h: 10 })).png(2);
        let image = image::load_from_memory(&file).unwrap().to_luma_alpha8();
        assert_eq!((image.width(), image.height()), (480, 224));
        assert_eq!(image.get_pixel(41, 41)[1], 255);
        assert_eq!(image.get_pixel(39, 41)[1], 0);
    }
}
