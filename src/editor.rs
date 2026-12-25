//! Changing a label: what is selected, dragging, and undo. Knows nothing about
//! the window, so all of it can be tested.

use crate::label::*;
use std::mem::{discriminant, take};
use std::sync::Arc;

/// Steps that can be undone.
const STEPS: usize = 100;
/// Distance in dots at which a dragged item jumps to the middle or an edge.
const SNAP: i32 = 3;

/// One change to an item.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    /// What is written, in text and in codes.
    Text(String),
    Font(String),
    Bold(bool),
    Italic(bool),
    Align(Align),
    Fit(bool),
    Size(i32),
    Format(DateFormat),
    Days(i32),
    Glyph(String),
    Symbology(Symbology),
    Caption(bool),
    Picture(Arc<str>),
    Photo(bool),
    Level(i32),
    Form(Form),
    Thickness(i32),
    Filled(bool),
    Turn,
    Invert,
    CenterAcross,
    CenterDown,
}

impl Change {
    /// Typing and sliding are one step, not one for every letter.
    fn continues(&self) -> bool {
        matches!(
            self,
            Self::Text(_) | Self::Size(_) | Self::Days(_) | Self::Level(_) | Self::Thickness(_)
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
            (Self::Text(new), Kind::Text { text, .. }) => *text = new,
            (Self::Text(new), Kind::Qr { data } | Kind::Barcode { data, .. }) => *data = new,
            (Self::Format(new), Kind::Date { format, .. }) => *format = new,
            (Self::Days(new), Kind::Date { days, .. }) => *days = new.clamp(-36_500, 36_500),
            (Self::Glyph(new), Kind::Symbol { glyph }) => *glyph = new,
            (Self::Symbology(new), Kind::Barcode { symbology, .. }) => *symbology = new,
            (Self::Caption(new), Kind::Barcode { caption, .. }) => *caption = new,
            (Self::Picture(new), Kind::Picture { data, .. }) => *data = new,
            (Self::Photo(new), Kind::Picture { photo, .. }) => *photo = new,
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
    resize: bool,
    moved: bool,
}

#[derive(Default)]
pub struct Editor {
    pub label: Label,
    pub selected: Option<u64>,
    past: Vec<Label>,
    future: Vec<Label>,
    /// The change that goes on if the next one is of the same kind.
    current: Option<(u64, std::mem::Discriminant<Change>)>,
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
        self.selected = id.filter(|id| self.label.item(*id).is_some());
        self.current = None;
    }

    pub fn add(&mut self, kind: Kind) {
        let before = self.label.clone();
        self.selected = Some(self.label.add(kind));
        self.remember(before);
    }

    pub fn duplicate(&mut self) {
        let Some(mut item) = self.item().cloned() else { return };
        let before = self.label.clone();
        item.id = self.label.items.iter().map(|item| item.id).max().unwrap_or_default() + 1;
        item.area = Area { x: item.area.x + 8, y: item.area.y + 8, ..item.area }.on_label();
        self.selected = Some(item.id);
        self.label.items.push(item);
        self.remember(before);
    }

    pub fn remove(&mut self) {
        let Some(id) = self.selected.take() else { return };
        let before = self.label.clone();
        self.label.items.retain(|item| item.id != id);
        self.remember(before);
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
        if same.is_none() || self.current != same {
            self.remember(before);
            self.current = same;
        }
        true
    }

    pub fn rename(&mut self, name: String) -> bool {
        let changed = self.label.name != name;
        self.label.name = name;
        changed
    }

    /// The name is not part of the steps.
    fn step(&mut self, mut to: Label) -> Label {
        to.name.clone_from(&self.label.name);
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

    /// The pointer is held down at this place, in dots. `reach` is how close to
    /// the corner of the selected item it changes the size. True when the label
    /// changed.
    pub fn pointer(&mut self, x: i32, y: i32, reach: i32) -> bool {
        if self.drag.is_none() {
            let corner = self.item().map(|item| (item.area.right(), item.area.bottom()));
            let resize = corner.is_some_and(|(right, bottom)| (x - right).abs() <= reach && (y - bottom).abs() <= reach);
            if !resize {
                // The one in front.
                let hit = self.label.items.iter().rev().find(|item| item.area.contains(x, y));
                self.select(hit.map(|item| item.id));
            }
            self.drag = Some(Drag {
                from: (x, y),
                area: self.item().map(|item| item.area).unwrap_or_default(),
                resize,
                moved: false,
            });
            return false;
        }
        let (Some(id), Some(drag)) = (self.selected, &mut self.drag) else { return false };
        let (dx, dy) = (x - drag.from.0, y - drag.from.1);
        // A click with an unsteady hand moves nothing.
        if !drag.moved && dx.abs() < 2 && dy.abs() < 2 {
            return false;
        }
        let first = !drag.moved;
        let area = if drag.resize { resized(drag.area, dx, dy) } else { moved(drag.area, dx, dy) };
        drag.moved = true;
        let before = first.then(|| self.label.clone());
        let Some(item) = self.label.item_mut(id) else { return false };
        let changed = item.area != area;
        item.area = area;
        if let Some(before) = before {
            self.remember(before);
        }
        changed
    }

    /// The pointer was let go.
    pub fn release(&mut self) {
        if let Some(drag) = take(&mut self.drag)
            && drag.moved
            && self.past.last() == Some(&self.label)
        {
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

fn resized(area: Area, dx: i32, dy: i32) -> Area {
    let right = snap(area.right() + dx, [PRINTABLE.right(); 3]);
    let bottom = snap(area.bottom() + dy, [PRINTABLE.bottom(); 3]);
    Area {
        w: (right - area.x).clamp(SMALLEST, WIDTH - area.x),
        h: (bottom - area.y).clamp(SMALLEST, HEIGHT - area.y),
        ..area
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
        editor.remove();
        assert_eq!(editor.label.items.len(), 1);
    }
}
