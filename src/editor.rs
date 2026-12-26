//! Changing a label: what is selected, dragging, and undo. Knows nothing about
//! the window, so all of it can be tested.

use crate::label::*;
use std::mem::{discriminant, take};
use std::time::{Duration, Instant};

/// Steps that can be undone.
const STEPS: usize = 100;
/// Distance in dots at which a dragged item jumps to the middle or an edge.
const SNAP: i32 = 3;
/// After a pause this long, typing on is a new step.
const PAUSE: Duration = Duration::from_millis(800);

/// One change to an item.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    /// What is written, in text and in codes.
    Text(String),
    Font(String),
    Bold(bool),
    Italic(bool),
    Underline(bool),
    Align(Align),
    Fit(bool),
    Size(i32),
    Format(DateFormat),
    Days(i32),
    Glyph(String),
    Symbology(Symbology),
    Caption(bool),
    Look(Look),
    Level(i32),
    Form(Form),
    Thickness(i32),
    Filled(bool),
    Turn,
    Invert,
    CenterAcross,
    CenterDown,
    /// By this many dots, with the arrow keys.
    Move(i32, i32),
}

impl Change {
    /// Typing and sliding are one step, not one for every letter.
    fn continues(&self) -> bool {
        matches!(
            self,
            Self::Text(_) | Self::Size(_) | Self::Days(_) | Self::Level(_) | Self::Thickness(_) | Self::Move(..)
        )
    }

    fn apply(self, item: &mut Item) {
        match (self, &mut item.kind) {
            (Self::Turn, _) => {
                item.turns = (item.turns + 1) % 4;
                // The box turns around its middle.
                let area = item.area;
                item.area = Area {
                    x: area.x + (area.w - area.h) / 2,
                    y: area.y + (area.h - area.w) / 2,
                    w: area.h,
                    h: area.w,
                }
                .on_label();
            }
            (Self::Invert, _) => item.inverted = !item.inverted,
            (Self::CenterAcross, _) => item.area.x = (WIDTH - item.area.w) / 2,
            (Self::CenterDown, _) => item.area.y = (HEIGHT - item.area.h) / 2,
            (Self::Move(dx, dy), _) => {
                item.area = Area { x: item.area.x + dx, y: item.area.y + dy, ..item.area }.on_label();
            }
            (Self::Text(new), Kind::Text { text, .. }) => *text = new,
            (Self::Text(new), Kind::Qr { data } | Kind::Barcode { data, .. }) => *data = new,
            (Self::Format(new), Kind::Date { format, .. }) => *format = new,
            (Self::Days(new), Kind::Date { days, .. }) => *days = new.clamp(-36_500, 36_500),
            (Self::Glyph(new), Kind::Symbol { glyph }) => *glyph = new,
            (Self::Symbology(new), Kind::Barcode { symbology, .. }) => *symbology = new,
            (Self::Caption(new), Kind::Barcode { caption, .. }) => *caption = new,
            (Self::Look(new), Kind::Picture { look, .. }) => *look = new,
            (Self::Level(new), Kind::Picture { level, .. }) => *level = new.clamp(0, 100),
            (Self::Form(new), Kind::Shape { form, .. }) => *form = new,
            (Self::Thickness(new), Kind::Shape { thickness, .. }) => *thickness = new.clamp(1, 56),
            (Self::Filled(new), Kind::Shape { filled, .. }) => *filled = new,
            (change, kind) => {
                let Some(style) = kind.style_mut() else { return };
                match change {
                    Self::Font(new) => style.font = new,
                    Self::Bold(new) => style.bold = new,
                    Self::Italic(new) => style.italic = new,
                    Self::Underline(new) => style.underline = new,
                    Self::Align(new) => style.align = new,
                    Self::Fit(new) => style.fit = new,
                    Self::Size(new) => style.size = new.clamp(7, 160),
                    _ => {}
                }
            }
        }
    }
}

struct Drag {
    /// Where it was taken, in dots.
    from: (i32, i32),
    area: Area,
    /// The sides that are pulled: -1 is the left or top one, 1 the right or
    /// bottom one. None of them moves the item.
    sides: (i32, i32),
    moved: bool,
    /// It began beside the only item, so nothing moves.
    idle: bool,
    /// What a click without a movement selects.
    click: Option<u64>,
}

#[derive(Default)]
pub struct Editor {
    pub label: Label,
    pub selected: Option<u64>,
    /// The only item that can be selected and changed, while it is being made.
    only: Option<u64>,
    past: Vec<Label>,
    future: Vec<Label>,
    /// The change that goes on if the next one is of the same kind.
    current: Option<(u64, std::mem::Discriminant<Change>)>,
    changed: Option<Instant>,
    drag: Option<Drag>,
}

impl Editor {
    pub fn open(&mut self, label: Label) {
        *self = Self { label, ..Self::default() };
    }

    pub fn item(&self) -> Option<&Item> {
        self.label.item(self.selected?)
    }

    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    /// Keeps the label as it was before a change.
    fn remember(&mut self, before: Label) {
        if self.past.len() == STEPS {
            self.past.remove(0);
        }
        self.past.push(before);
        self.future.clear();
        self.current = None;
    }

    pub fn select(&mut self, id: Option<u64>) {
        self.selected = self.only.or(id).filter(|id| self.label.item(*id).is_some());
        self.current = None;
    }

    pub fn add(&mut self, kind: Kind) {
        let before = self.label.clone();
        self.selected = Some(self.label.add(kind));
        self.remember(before);
    }

    /// The label with one more item, to try it out.
    pub fn with_new(&self, kind: Kind) -> Self {
        let mut label = self.label.clone();
        let id = Some(label.add(kind));
        Self { label, selected: id, only: id, ..Self::default() }
    }

    /// Takes over the label with the new item, as one step.
    pub fn accept(&mut self, mut new: Self) {
        // It can have been given a name meanwhile.
        new.label.name.clone_from(&self.label.name);
        let before = std::mem::replace(&mut self.label, new.label);
        self.remember(before);
        self.select(new.only);
    }

    /// Puts a copy in front, a little beside what is at its place.
    pub fn paste(&mut self, mut item: Item) {
        let before = self.label.clone();
        item.id = self.label.items.iter().map(|item| item.id).max().unwrap_or_default() + 1;
        while self.label.items.iter().any(|other| other.area == item.area) {
            let area = Area { x: item.area.x + 8, y: item.area.y + 8, ..item.area }.on_label();
            if area == item.area {
                break;
            }
            item.area = area;
        }
        self.selected = Some(item.id);
        self.label.items.push(item);
        self.remember(before);
    }

    pub fn duplicate(&mut self) {
        if let Some(item) = self.item().cloned() {
            self.paste(item);
        }
    }

    pub fn remove(&mut self, id: u64) {
        if self.label.item(id).is_none() {
            return;
        }
        let before = self.label.clone();
        self.label.items.retain(|item| item.id != id);
        self.selected = self.selected.filter(|selected| *selected != id);
        self.drag = None;
        self.remember(before);
    }

    /// The place among the items to which the selected one would go, one step
    /// to the front or to the back.
    fn next_place(&self, forward: bool) -> Option<(usize, usize)> {
        let at = self.label.items.iter().position(|item| Some(item.id) == self.selected)?;
        let to = if forward { at + 1 } else { at.checked_sub(1)? };
        (to < self.label.items.len()).then_some((at, to))
    }

    pub fn can_reorder(&self, forward: bool) -> bool {
        self.next_place(forward).is_some()
    }

    pub fn reorder(&mut self, forward: bool) {
        if let Some((at, to)) = self.next_place(forward) {
            let before = self.label.clone();
            self.label.items.swap(at, to);
            self.remember(before);
        }
    }

    /// Changes an item. False when it was like that already: controls also
    /// report what they were just given.
    pub fn change(&mut self, id: u64, change: Change) -> bool {
        let before = self.label.clone();
        let same = change.continues().then(|| (id, discriminant(&change)));
        let Some(item) = self.label.item_mut(id) else { return false };
        change.apply(item);
        if self.label == before {
            return false;
        }
        self.changed(before, same);
        true
    }

    /// One more change, which can go on with the last step.
    fn changed(&mut self, before: Label, same: Option<(u64, std::mem::Discriminant<Change>)>) {
        let now = Instant::now();
        let paused = self.changed.replace(now).is_none_or(|last| now - last > PAUSE);
        if paused || same.is_none() || self.current != same {
            self.remember(before);
            self.current = same;
        }
    }

    pub fn rename(&mut self, name: String) -> bool {
        if self.label.name == name {
            return false;
        }
        let before = self.label.clone();
        self.label.name = name;
        // No item has this number.
        self.changed(before, Some((0, discriminant(&Change::Text(String::new())))));
        true
    }

    fn step(&mut self, to: Label) -> Label {
        let from = std::mem::replace(&mut self.label, to);
        self.select(self.selected);
        self.drag = None;
        from
    }

    pub fn undo(&mut self) {
        if let Some(to) = self.past.pop() {
            let from = self.step(to);
            self.future.push(from);
        }
    }

    pub fn redo(&mut self) {
        if let Some(to) = self.future.pop() {
            let from = self.step(to);
            self.past.push(from);
        }
    }

    /// What is at this place: the one in front, but a frame only at its line or
    /// if there is nothing in it, and at last something that is close.
    fn hit(&self, x: i32, y: i32, reach: i32) -> Option<&Item> {
        let items = || self.label.items.iter().rev().filter(|item| self.only.is_none_or(|only| only == item.id));
        items()
            .find(|item| item.area.contains(x, y) && on_ink(item, x, y, reach))
            .or_else(|| items().find(|item| item.area.contains(x, y)))
            .or_else(|| {
                items().find(|item| {
                    let Area { x: left, y: top, w, h } = item.area;
                    Area { x: left - reach, y: top - reach, w: w + reach * 2, h: h + reach * 2 }.contains(x, y)
                })
            })
    }

    /// The pointer is held down at this place, in dots. `reach` is how close to
    /// a handle of the selected item it changes the size. True when the label
    /// changed.
    pub fn pointer(&mut self, x: i32, y: i32, reach: i32) -> bool {
        if self.drag.is_none() {
            let sides = self.item().and_then(|item| handle(item.area, x, y, reach));
            let mut click = self.selected;
            if sides.is_none() {
                let hit = self.hit(x, y, reach);
                click = hit.map(|item| item.id);
                // One that was chosen in the list can be moved, though another one
                // covers it. Only a click selects that one.
                let covered = hit.zip(self.item()).is_some_and(|(hit, item)| {
                    item.area.contains(x, y) && hit.area.covers(item.area) && on_ink(hit, x, y, reach)
                });
                if !covered {
                    self.select(click);
                }
            }
            self.drag = Some(Drag {
                from: (x, y),
                area: self.item().map(|item| item.area).unwrap_or_default(),
                sides: sides.unwrap_or_default(),
                moved: false,
                idle: self.only.is_some() && sides.is_none() && click.is_none(),
                click,
            });
            return false;
        }
        let (Some(id), Some(drag)) = (self.selected, &mut self.drag) else { return false };
        let (dx, dy) = (x - drag.from.0, y - drag.from.1);
        // A click with an unsteady hand moves nothing.
        if drag.idle || !drag.moved && dx.abs() < 2 && dy.abs() < 2 {
            return false;
        }
        let first = !drag.moved;
        let (old, sides) = (drag.area, drag.sides);
        let mut area = if sides == (0, 0) { moved(old, dx, dy) } else { resized(old, sides, dx, dy) };
        drag.moved = true;
        let before = first.then(|| self.label.clone());
        let Some(item) = self.label.item_mut(id) else { return false };
        // At its corners a picture keeps its shape.
        if sides.0 != 0 && sides.1 != 0 && matches!(item.kind, Kind::Picture { .. }) {
            let Area { w, h, .. } = area.fit((old.w, old.h));
            let x = if sides.0 < 0 { area.right() - w } else { area.x };
            let y = if sides.1 < 0 { area.bottom() - h } else { area.y };
            area = Area { x, y, w, h };
        }
        let changed = item.area != area;
        item.area = area;
        if let Some(before) = before {
            self.remember(before);
        }
        changed
    }

    /// The pointer was let go.
    pub fn release(&mut self) {
        let Some(drag) = take(&mut self.drag) else { return };
        if !drag.moved {
            self.select(drag.click);
        } else if self.past.last() == Some(&self.label) {
            // Back where it was: nothing to undo.
            self.past.pop();
        }
    }
}

/// Jumps to the first target that is near.
fn snap(value: i32, targets: [i32; 3]) -> i32 {
    targets.into_iter().find(|target| (value - target).abs() <= SNAP).unwrap_or(value)
}

fn moved(area: Area, dx: i32, dy: i32) -> Area {
    let x = snap(area.x + dx, [(WIDTH - area.w) / 2, PRINTABLE.x, PRINTABLE.right() - area.w]);
    let y = snap(area.y + dy, [(HEIGHT - area.h) / 2, PRINTABLE.y, PRINTABLE.bottom() - area.h]);
    Area { x, y, ..area }.on_label()
}

/// Both ends of one direction, after pulling at one of them.
fn pulled((start, end): (i32, i32), side: i32, by: i32, print: (i32, i32), label: i32) -> (i32, i32) {
    match side {
        -1 => (snap(start + by, [print.0; 3]).min(end - SMALLEST).max(0), end),
        1 => (start, snap(end + by, [print.1; 3]).max(start + SMALLEST).min(label)),
        _ => (start, end),
    }
}

fn resized(area: Area, sides: (i32, i32), dx: i32, dy: i32) -> Area {
    let (print, all) = (PRINTABLE, (area.right(), area.bottom()));
    let (left, right) = pulled((area.x, all.0), sides.0, dx, (print.x, print.right()), WIDTH);
    let (top, bottom) = pulled((area.y, all.1), sides.1, dy, (print.y, print.bottom()), HEIGHT);
    Area { x: left, y: top, w: right - left, h: bottom - top }
}

/// The handles of an item: the sides each one pulls, and where it is.
pub fn handles(area: Area) -> [((i32, i32), (i32, i32)); 8] {
    [(1, 1), (-1, -1), (1, -1), (-1, 1), (1, 0), (-1, 0), (0, 1), (0, -1)]
        .map(|(across, down)| ((across, down), (area.x + area.w * (across + 1) / 2, area.y + area.h * (down + 1) / 2)))
}

/// Whether there is room for the handles in the middle of its sides.
pub fn has_middle_handles(area: Area, reach: i32, across: bool) -> bool {
    (if across { area.w } else { area.h }) >= reach * 5
}

/// The sides that are pulled at this place, if a handle is there.
fn handle(area: Area, x: i32, y: i32, reach: i32) -> Option<(i32, i32)> {
    // Inside of a small item they reach less, so it can still be moved.
    let near = |distance: i32, side: i32, size: i32| {
        let inner = if side == 0 { reach } else { reach.min(size / 4) };
        let out = if side == 0 { distance.abs() } else { distance * side };
        out <= reach && out >= -inner
    };
    handles(area)
        .into_iter()
        .filter(|((across, down), _)| {
            (*across != 0 || has_middle_handles(area, reach, true)) && (*down != 0 || has_middle_handles(area, reach, false))
        })
        .find(|((across, down), (at_x, at_y))| near(x - at_x, *across, area.w) && near(y - at_y, *down, area.h))
        .map(|(sides, _)| sides)
}

/// False in the empty middle of a frame.
fn on_ink(item: &Item, x: i32, y: i32, reach: i32) -> bool {
    let Kind::Shape { form, thickness, filled: false } = &item.kind else { return true };
    let (area, line) = (item.area, thickness + reach / 2);
    match form {
        Form::Line => true,
        Form::Ellipse => {
            let (a, b) = (f64::from(area.w) / 2.0, f64::from(area.h) / 2.0);
            let (dx, dy) = (f64::from(x - area.x) - a, f64::from(y - area.y) - b);
            let inner = ((a - f64::from(line)).max(0.1), (b - f64::from(line)).max(0.1));
            (dx / inner.0).powi(2) + (dy / inner.1).powi(2) >= 1.0
        }
        Form::Rectangle | Form::Rounded => {
            x - area.x < line || y - area.y < line || area.right() - x <= line || area.bottom() - y <= line
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor() -> Editor {
        let mut editor = Editor::default();
        editor.open(Label::new());
        editor.add(Kind::Text { text: "a".into(), style: Style::default() });
        editor.label.items[0].area = Area { x: 40, y: 30, w: 60, h: 40 };
        editor
    }

    #[test]
    fn typing_is_one_step() {
        let mut editor = editor();
        for text in ["ab", "abc", "abc"] {
            editor.change(1, Change::Text(text.into()));
        }
        assert!(editor.change(1, Change::Bold(false)));
        assert!(!editor.change(1, Change::Bold(false)));
        editor.undo();
        editor.undo();
        assert!(matches!(&editor.label.items[0].kind, Kind::Text { text, .. } if text == "a"));
        editor.redo();
        assert!(matches!(&editor.label.items[0].kind, Kind::Text { text, .. } if text == "abc"));
        editor.undo();
        editor.undo();
        assert!(editor.label.is_empty() && editor.selected.is_none() && !editor.can_undo());
    }

    #[test]
    fn dragging_moves_and_is_one_step() {
        let mut editor = editor();
        assert!(!editor.pointer(50, 40, 4));
        assert!(!editor.pointer(51, 40, 4));
        assert!(editor.pointer(60, 41, 4));
        assert!(editor.pointer(75, 60, 4));
        editor.release();
        assert_eq!(editor.label.items[0].area, Area { x: 65, y: 50, w: 60, h: 40 });
        editor.undo();
        assert_eq!(editor.label.items[0].area.x, 40);
    }

    #[test]
    fn it_snaps_and_stays_on_the_label() {
        let mut editor = editor();
        editor.pointer(50, 40, 4);
        editor.pointer(50 + 48, 40 + 8, 4);
        assert_eq!(editor.label.items[0].area, Area { x: 90, y: 36, w: 60, h: 40 });
        editor.pointer(900, -900, 4);
        assert_eq!(editor.label.items[0].area, Area { x: 180, y: 0, w: 60, h: 40 });
    }

    #[test]
    fn the_corner_changes_the_size() {
        let mut editor = editor();
        editor.pointer(101, 69, 4);
        editor.pointer(141, 79, 4);
        editor.release();
        assert_eq!(editor.label.items[0].area, Area { x: 40, y: 30, w: 100, h: 50 });
        editor.pointer(140, 80, 4);
        editor.pointer(0, 0, 4);
        assert_eq!(editor.label.items[0].area, Area { x: 40, y: 30, w: SMALLEST, h: SMALLEST });
    }

    #[test]
    fn a_click_beside_everything_selects_nothing() {
        let mut editor = editor();
        editor.pointer(200, 100, 4);
        assert_eq!(editor.selected, None);
        assert!(!editor.pointer(100, 50, 4));
        editor.release();
        editor.pointer(50, 40, 4);
        assert_eq!(editor.selected, Some(1));
    }

    #[test]
    fn turning_keeps_the_middle() {
        let mut editor = editor();
        editor.change(1, Change::Turn);
        assert_eq!(editor.label.items[0].area, Area { x: 50, y: 20, w: 40, h: 60 });
        editor.duplicate();
        assert_eq!(editor.label.items[1].turns, 1);
        editor.remove(2);
        assert_eq!((editor.label.items.len(), editor.selected), (1, None));
        editor.remove(2);
        editor.undo();
        assert_eq!(editor.label.items.len(), 2);
    }

    #[test]
    fn typing_after_a_pause_is_a_new_step() {
        let mut editor = editor();
        editor.change(1, Change::Text("ab".into()));
        editor.changed = Instant::now().checked_sub(PAUSE * 2);
        editor.change(1, Change::Text("abc".into()));
        editor.undo();
        assert!(matches!(&editor.label.items[0].kind, Kind::Text { text, .. } if text == "ab"));
    }

    #[test]
    fn something_new_is_tried_before_it_is_added() {
        let mut editor = editor();
        let before = editor.label.clone();
        let mut new = editor.with_new(Kind::Qr { data: "a".into() });
        new.label.items[1].area = Area { x: 120, y: 30, w: 60, h: 60 };
        // Only the new one can be moved, and only when it is taken.
        for (from, to) in [((50, 40), (60, 50)), ((150, 60), (160, 60))] {
            new.pointer(from.0, from.1, 4);
            new.pointer(to.0, to.1, 4);
            new.release();
        }
        assert_eq!((new.selected, new.label.items[0].area.x, new.label.items[1].area.x), (Some(2), 40, 130));
        assert!(editor.label == before);
        editor.rename("Name".into());
        editor.accept(new);
        assert_eq!(editor.label.name, "Name");
        assert_eq!((editor.selected, editor.label.items.len()), (Some(2), 2));
        editor.undo();
        editor.undo();
        assert!(editor.label == before);
        editor.select(None);
        assert_eq!(editor.selected, None);
    }

    #[test]
    fn a_picture_keeps_its_shape_at_the_corners() {
        let mut editor = Editor::default();
        editor.open(Label::new());
        editor.add(Kind::Picture { data: "".into(), look: Look::Photo, level: 50 });
        editor.label.items[0].area = Area { x: 40, y: 30, w: 80, h: 40 };
        editor.pointer(40, 30, 4);
        editor.pointer(80, 30, 4);
        editor.release();
        assert_eq!(editor.label.items[0].area, Area { x: 80, y: 50, w: 40, h: 20 });
        editor.pointer(120, 60, 4);
        editor.pointer(140, 60, 4);
        assert_eq!(editor.label.items[0].area, Area { x: 80, y: 50, w: 60, h: 20 });
    }

    #[test]
    fn the_name_can_be_undone() {
        let mut editor = editor();
        assert!(editor.rename("A".into()) && editor.rename("AB".into()) && !editor.rename("AB".into()));
        editor.undo();
        assert_eq!(editor.label.name, "");
        assert_eq!(editor.label.items.len(), 1);
    }

    #[test]
    fn every_side_can_be_pulled() {
        let mut editor = editor();
        for (from, to, area) in [
            ((40, 30), (30, 20), Area { x: 30, y: 20, w: 70, h: 50 }),
            ((65, 20), (65, 30), Area { x: 30, y: 30, w: 70, h: 40 }),
            ((100, 50), (120, 90), Area { x: 30, y: 30, w: 90, h: 40 }),
            ((30, 70), (200, 0), Area { x: 112, y: 30, w: SMALLEST, h: SMALLEST }),
        ] {
            editor.pointer(from.0, from.1, 4);
            editor.pointer(to.0, to.1, 4);
            editor.release();
            assert_eq!(editor.label.items[0].area, area);
        }
        // Small, but its middle still moves it.
        editor.pointer(116, 34, 4);
        editor.pointer(96, 44, 4);
        assert_eq!(editor.label.items[0].area, Area { x: 92, y: 40, w: SMALLEST, h: SMALLEST });
    }

    #[test]
    fn a_frame_in_front_does_not_cover_what_is_in_it() {
        let mut editor = editor();
        let mut frame = |form| {
            editor.open(Label::new());
            editor.add(Kind::Text { text: "a".into(), style: Style::default() });
            editor.label.items[0].area = Area { x: 80, y: 40, w: 60, h: 30 };
            editor.add(Kind::Shape { form, thickness: 3, filled: false });
            editor.reorder(true);
            assert_eq!(editor.label.items[1].id, 2);
            let mut click = |x, y| {
                editor.select(None);
                editor.pointer(x, y, 4);
                editor.release();
                editor.selected
            };
            [click(110, 55), click(17, 56), click(50, 50)]
        };
        // In the frame, where nothing else is, it is meant too.
        assert_eq!(frame(Form::Rectangle), [Some(1), Some(2), Some(2)]);
        assert_eq!(frame(Form::Ellipse), [Some(1), Some(2), Some(2)]);
    }

    #[test]
    fn a_covered_item_can_be_moved_and_reordered() {
        let mut editor = editor();
        editor.add(Kind::Qr { data: "a".into() });
        editor.label.items[1].area = Area { x: 30, y: 20, w: 80, h: 60 };
        editor.select(Some(1));
        editor.pointer(70, 50, 4);
        editor.pointer(75, 50, 4);
        editor.release();
        assert_eq!((editor.label.items[0].area.x, editor.selected), (45, Some(1)));
        // A click means the one that is seen.
        editor.pointer(70, 50, 4);
        editor.release();
        assert_eq!(editor.selected, Some(2));
        assert!(!editor.can_reorder(true) && editor.can_reorder(false));
        editor.reorder(false);
        assert_eq!(editor.label.items[0].id, 2);
        editor.undo();
        assert_eq!(editor.label.items[0].id, 1);
    }

    #[test]
    fn copies_are_put_beside_each_other() {
        let mut editor = editor();
        let item = editor.item().unwrap().clone();
        editor.paste(item.clone());
        editor.paste(item);
        assert_eq!(editor.label.items.iter().map(|item| (item.id, item.area.x)).collect::<Vec<_>>(), [(1, 40), (2, 48), (3, 56)]);
        assert!(editor.change(3, Change::Move(-1, 0)) && editor.change(3, Change::Move(-1, 0)));
        editor.undo();
        assert_eq!(editor.label.items[2].area.x, 56);
    }
}
