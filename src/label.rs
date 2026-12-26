//! What a label consists of. All positions and sizes are in printer dots, 8 to
//! the millimetre, measured from the top left corner of the label.

use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// A label of 30 by 14 mm.
pub const WIDTH: i32 = 240;
pub const HEIGHT: i32 = 112;

/// The part that can be printed: the head is 12 mm wide, and a print must be
/// 4 mm shorter than its label. A longer one reaches the gap by which the
/// printer finds the next label, which is then shifted. The head sits above the
/// middle of the label, so a part of it stays unused to keep both sides equal.
pub const PRINTABLE: Area = Area { x: 16, y: 12, w: 208, h: 88 };

/// Smallest width and height of an item.
pub const SMALLEST: i32 = 8;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Area {
    pub const fn right(self) -> i32 {
        self.x + self.w
    }

    pub const fn bottom(self) -> i32 {
        self.y + self.h
    }

    pub const fn contains(self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.right() && y < self.bottom()
    }

    pub const fn covers(self, other: Self) -> bool {
        self.x <= other.x && self.y <= other.y && self.right() >= other.right() && self.bottom() >= other.bottom()
    }

    pub const fn touches(self, other: Self) -> bool {
        self.x < other.right() && other.x < self.right() && self.y < other.bottom() && other.y < self.bottom()
    }

    /// The largest area of this shape in the middle of it.
    pub fn fit(self, (w, h): (i32, i32)) -> Self {
        let (w, h) = if w * self.h > h * self.w {
            (self.w, (self.w * h / w).max(SMALLEST))
        } else {
            ((self.h * w / h).max(SMALLEST), self.h)
        };
        Self { x: self.x + (self.w - w) / 2, y: self.y + (self.h - h) / 2, w, h }
    }

    /// The part of it that keeps this distance from the edge of the print.
    fn inside(self, distance: i32) -> Self {
        let all = PRINTABLE;
        let (x, y) = (self.x.max(all.x + distance), self.y.max(all.y + distance));
        let w = self.right().min(all.right() - distance) - x;
        let h = self.bottom().min(all.bottom() - distance) - y;
        Self { x, y, w, h }.on_label()
    }

    /// The same area with a valid size, inside of the label.
    pub fn on_label(self) -> Self {
        let w = self.w.clamp(SMALLEST, WIDTH);
        let h = self.h.clamp(SMALLEST, HEIGHT);
        Self { x: self.x.clamp(0, WIDTH - w), y: self.y.clamp(0, HEIGHT - h), w, h }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Align {
    Left,
    #[default]
    Center,
    Right,
}

/// How text looks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Style {
    pub font: String,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub align: Align,
    /// As large as its box allows, instead of `size`.
    pub fit: bool,
    /// Height of a line in dots.
    pub size: i32,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            font: "Segoe UI".into(),
            bold: true,
            italic: false,
            underline: false,
            align: Align::Center,
            fit: true,
            size: 32,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Symbology {
    Code128,
    Ean13,
    Ean8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Form {
    Rectangle,
    Rounded,
    Ellipse,
    Line,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DateFormat {
    DayMonthYear,
    MonthDayYear,
    YearMonthDay,
    Words,
}

/// How a picture is turned into black dots.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Look {
    /// Only its lines and dark parts.
    Drawing,
    /// Dots of different density for its shades.
    Photo,
    /// Every part either black or white.
    Solid,
}

/// Until 1.1.0 it was only a photo or not.
fn look<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Look, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Stored {
        Photo(bool),
        Look(Look),
    }
    Ok(match Stored::deserialize(from)? {
        Stored::Photo(true) => Look::Photo,
        Stored::Photo(false) => Look::Solid,
        Stored::Look(look) => look,
    })
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Kind {
    Text { text: String, style: Style },
    /// The date of the print, or some days after it.
    Date { format: DateFormat, days: i32, style: Style },
    Symbol { glyph: String },
    Qr { data: String },
    Barcode { data: String, symbology: Symbology, caption: bool },
    /// A gray PNG in base64, so a label is one file.
    Picture {
        data: Arc<str>,
        #[serde(alias = "photo", deserialize_with = "look")]
        look: Look,
        level: i32,
    },
    Shape { form: Form, thickness: i32, filled: bool },
}

impl Kind {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Text { .. } => "Text",
            Self::Date { .. } => "Date",
            Self::Symbol { .. } => "Symbol",
            Self::Qr { .. } => "QR code",
            Self::Barcode { .. } => "Barcode",
            Self::Picture { .. } => "Picture",
            Self::Shape { .. } => "Shape",
        }
    }

    /// Whether what it shows was not entered yet.
    pub fn is_blank(&self) -> bool {
        match self {
            Self::Text { text: data, .. } | Self::Qr { data } | Self::Barcode { data, .. } | Self::Symbol { glyph: data } => {
                data.trim().is_empty()
            }
            _ => false,
        }
    }

    /// Width and height of what has a shape of its own.
    fn shape(&self) -> (i32, i32) {
        match self {
            Self::Picture { data, .. } => crate::picture::size(data).unwrap_or((1, 1)),
            _ => (1, 1),
        }
    }

    pub fn style_mut(&mut self) -> Option<&mut Style> {
        match self {
            Self::Text { style, .. } | Self::Date { style, .. } => Some(style),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub id: u64,
    pub area: Area,
    /// Quarter turns clockwise.
    #[serde(default)]
    pub turns: u8,
    /// White on black.
    #[serde(default)]
    pub inverted: bool,
    pub kind: Kind,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Label {
    pub id: String,
    #[serde(default)]
    pub name: String,
    /// From back to front.
    #[serde(default)]
    pub items: Vec<Item>,
}

impl Label {
    pub fn new() -> Self {
        let time = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |time| time.as_micros());
        Self { id: format!("{time:x}"), ..Self::default() }
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn item(&self, id: u64) -> Option<&Item> {
        self.items.iter().find(|item| item.id == id)
    }

    pub fn item_mut(&mut self, id: u64) -> Option<&mut Item> {
        self.items.iter_mut().find(|item| item.id == id)
    }

    /// The name given to it, otherwise what is written on it.
    pub fn title(&self) -> String {
        if !self.name.trim().is_empty() {
            return self.name.trim().to_owned();
        }
        // Text says more than what is in a code.
        let find = |codes: bool| {
            self.items.iter().find_map(|item| match &item.kind {
                Kind::Text { text: data, .. } if !codes => Some(data),
                Kind::Qr { data } | Kind::Barcode { data, .. } if codes => Some(data),
                _ => None,
            }.map(|data| data.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|words| !words.is_empty()))
        };
        find(false).or_else(|| find(true)).unwrap_or_else(|| "Untitled".into())
    }

    /// Adds an item where there is room for it and returns its number.
    pub fn add(&mut self, kind: Kind) -> u64 {
        let id = self.items.iter().map(|item| item.id).max().unwrap_or_default() + 1;
        let shape = matches!(kind, Kind::Shape { .. });
        let area = self.make_room(&kind).unwrap_or_else(|| if shape { PRINTABLE } else { self.place(&kind) });
        let area = if matches!(kind, Kind::Picture { .. }) { area.fit(kind.shape()) } else { area };
        let item = Item { id, area, turns: 0, inverted: false, kind };
        // A frame goes around the others, and behind them they can be clicked.
        self.items.insert(if shape { 0 } else { self.items.len() }, item);
        id
    }

    /// Text as high as the label gives some of its place to a new item. Returns
    /// that place, or nothing if there is no such text or enough room elsewhere.
    /// For a shape, which can be a frame, everything moves away from the edge.
    fn make_room(&mut self, kind: &Kind) -> Option<Area> {
        let all = PRINTABLE;
        if matches!(kind, Kind::Shape { .. }) {
            for item in &mut self.items {
                if !matches!(item.kind, Kind::Shape { .. }) {
                    // Close, but a QR code still gets three dots for each of its squares.
                    item.area = item.area.inside(6);
                }
            }
            return None;
        }
        let is_text = |kind: &Kind| matches!(kind, Kind::Text { .. } | Kind::Date { .. });
        let item = self.items.iter_mut().rev().find(|item| {
            is_text(&item.kind) && item.turns == 0 && item.area.y == all.y && item.area.h == all.h && item.area.w >= 80
        })?;
        let area = item.area;
        match kind {
            Kind::Symbol { .. } | Kind::Qr { .. } | Kind::Picture { .. } => {
                if area != all {
                    return None;
                }
                item.area = Area { x: all.x + all.h + 6, w: all.w - all.h - 6, ..all };
                Some(Area { w: all.h, ..all })
            }
            _ => {
                item.area.h = 48;
                Some(Area { y: area.y + 52, h: area.h - 52, ..area })
            }
        }
    }

    /// The first item gets the middle of the label, the others the largest gap
    /// at the left or right of what is there,
    /// if it is wide enough, or the place below one of them.
    fn place(&self, kind: &Kind) -> Area {
        let wide = matches!(kind, Kind::Text { .. } | Kind::Date { .. } | Kind::Barcode { .. });
        let least = if wide { 60 } else { 40 };
        let others = || self.items.iter().filter(|item| !matches!(item.kind, Kind::Shape { .. })).map(|item| item.area);
        let left = others().map(|area| area.x).min();
        let right = others().map(Area::right).max();
        let mut free = PRINTABLE;
        if let (Some(left), Some(right)) = (left, right) {
            const GAP: i32 = 6;
            let before = left - GAP - PRINTABLE.x;
            let after = PRINTABLE.right() - right - GAP;
            if after >= least && after >= before {
                free = Area { x: right + GAP, w: after, ..PRINTABLE };
            } else if before >= least {
                free = Area { w: before, ..PRINTABLE };
            } else if let Some(below) = others()
                .map(|area| Area { y: area.bottom() + 4, h: PRINTABLE.bottom() - area.bottom() - 4, ..area })
                .find(|below| wide && below.w >= least && below.h >= 24 && !others().any(|area| area.touches(*below)))
            {
                return below;
            } else {
                // No room beside the others: a smaller one on top of them.
                let (w, h) = if wide { (110, 40) } else { (48, 48) };
                free = Area { x: (WIDTH - w) / 2, y: (HEIGHT - h) / 2, w, h };
            }
        }
        if wide {
            return free;
        }
        free.fit(kind.shape())
    }
}

/// Days since 1970 of a date, and back; both for the Gregorian calendar.
fn to_days(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year.rem_euclid(400);
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
}

fn from_days(days: i64) -> (i64, i64, i64) {
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let of_era = days.rem_euclid(146_097);
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * of_year + 2) / 153;
    let day = of_year - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    (year + era * 400 + i64::from(month <= 2), month, day)
}

/// A date as text, `later` days after the given one.
pub fn date_text(today: (i64, i64, i64), later: i32, format: DateFormat) -> String {
    const MONTHS: [&str; 12] =
        ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let (year, month, day) = from_days(to_days(today.0, today.1, today.2) + i64::from(later));
    match format {
        DateFormat::DayMonthYear => format!("{day:02}/{month:02}/{year}"),
        DateFormat::MonthDayYear => format!("{month:02}/{day:02}/{year}"),
        DateFormat::YearMonthDay => format!("{year}-{month:02}-{day:02}"),
        DateFormat::Words => format!("{day} {} {year}", MONTHS[(month - 1) as usize]),
    }
}

/// Year, month, and day on the clock of the user.
pub fn today() -> (i64, i64, i64) {
    let mut time: windows_sys::Win32::Foundation::SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut time) };
    (time.wYear.into(), time.wMonth.into(), time.wDay.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(text: &str) -> Kind {
        Kind::Text { text: text.into(), style: Style::default() }
    }

    #[test]
    fn dates_cross_months_and_leap_years() {
        let format = DateFormat::YearMonthDay;
        assert_eq!(date_text((2026, 12, 25), 0, format), "2026-12-25");
        assert_eq!(date_text((2026, 12, 25), 7, format), "2027-01-01");
        assert_eq!(date_text((2028, 2, 28), 1, format), "2028-02-29");
        assert_eq!(date_text((2027, 2, 28), 1, format), "2027-03-01");
        assert_eq!(date_text((2027, 1, 1), -1, format), "2026-12-31");
        assert_eq!(date_text((2026, 3, 5), 0, DateFormat::Words), "5 Mar 2026");
        assert_eq!(date_text((2026, 3, 5), 0, DateFormat::DayMonthYear), "05/03/2026");
        assert_eq!(date_text((2026, 3, 5), 0, DateFormat::MonthDayYear), "03/05/2026");
        for days in (-200_000..200_000).step_by(97) {
            let (year, month, day) = from_days(days);
            assert_eq!(to_days(year, month, day), days);
        }
    }

    #[test]
    fn new_items_do_not_cover_the_others_while_there_is_room() {
        let mut label = Label::new();
        let code = label.add(Kind::Qr { data: "x".into() });
        assert_eq!(label.item(code).unwrap().area, Area { x: 76, y: 12, w: 88, h: 88 });
        label.item_mut(code).unwrap().area.x = PRINTABLE.x;
        let words = label.add(text("Milk"));
        let (code, words) = (label.item(code).unwrap().area, label.item(words).unwrap().area);
        assert!(words.x >= code.right() && words.right() == PRINTABLE.right());
        let third = label.add(text("More"));
        assert_eq!(label.item(third).unwrap().area.x, words.x);
        let fourth = label.add(Kind::Symbol { glyph: "x".into() });
        assert_eq!(label.item(fourth).unwrap().area.w, 48);
        assert_eq!(label.title(), "Milk");
        label.items.truncate(1);
        assert_eq!(label.title(), "x");
    }

    #[test]
    fn text_makes_room_for_the_next_item() {
        let areas = |kind: Kind| {
            let mut label = Label::new();
            let words = label.add(text("Milk"));
            let new = label.add(kind);
            (label.item(words).unwrap().area, label.item(new).unwrap().area)
        };
        let (words, code) = areas(Kind::Qr { data: "x".into() });
        assert_eq!(code, Area { x: 16, y: 12, w: 88, h: 88 });
        assert!(words.x > code.right() && words.right() == PRINTABLE.right());
        let (first, second) = areas(text("Eggs"));
        assert!(second.y > first.bottom() && second.bottom() == PRINTABLE.bottom());
        // A code, text beside it, and a date below that text.
        let mut label = Label::new();
        for kind in [text("Milk"), Kind::Qr { data: "x".into() }, text("2027")] {
            label.add(kind);
        }
        let [words, code, date] = [0, 1, 2].map(|index| label.items[index].area);
        assert!(date.x == words.x && date.y > words.bottom() && date.x > code.right());
        // The place of something deleted is used again.
        label.items.pop();
        let id = label.add(text("2028"));
        assert_eq!(label.item(id).unwrap().area, date);
        let (words, frame) = areas(Kind::Shape { form: Form::Rounded, thickness: 3, filled: false });
        assert_eq!(frame, PRINTABLE);
        assert_eq!(words, Area { x: 22, y: 18, w: 196, h: 76 });
        // Several items move away from a frame as well.
        label.add(Kind::Shape { form: Form::Rounded, thickness: 3, filled: false });
        assert!(label.items[1..].iter().all(|item| item.area.inside(6) == item.area));
    }

    #[test]
    fn areas_stay_on_the_label() {
        assert_eq!(
            Area { x: 235, y: -20, w: 50, h: 2 }.on_label(),
            Area { x: 190, y: 0, w: 50, h: SMALLEST }
        );
    }

    #[test]
    fn a_label_survives_its_file() {
        let mut label = Label::new();
        label.add(text("Ñandú\n2"));
        label.add(Kind::Picture { data: "aGk=".into(), look: Look::Photo, level: 50 });
        let file = serde_json::to_string(&label).unwrap();
        assert_eq!(serde_json::from_str::<Label>(&file).unwrap(), label);
        // As older versions wrote it.
        let old = file.replace(r#""look":"Photo""#, r#""photo":true"#);
        assert!(old != file && serde_json::from_str::<Label>(&old).unwrap() == label);
    }
}
