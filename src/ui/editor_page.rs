//! The page where a label is made: what can be added, the label itself, the
//! properties of what is selected, and the button to print.

use super::icons::Icon;
use super::widgets::*;
use super::*;
use crate::{editor, label::*};

/// Width of the card with the properties.
const PANEL: f64 = 266.0;
/// Width of the column with the layers.
const LAYERS: f64 = 196.0;
/// Least width for three columns; with less, the layers are below the label.
const THREE_COLUMNS: f64 = 960.0;
/// Space around the label in its card.
const AROUND: f64 = 16.0;

/// Symbols to choose from; they print in black, as the preview shows.
pub(super) const SYMBOLS: [&str; 49] = [
    "❤", "⭐", "🙂", "✔", "✖", "⚠", "☎", "✉", "✂", "🔑", "🔒", "💡", "🔧", "🔌", "🔋", "🔥", "❄", "☀", "💧", "⚡",
    "♻", "🗑", "📦", "🎁", "🎂", "🎄", "🎵", "📷", "🏠", "🚗", "🚲", "✈", "👕", "👶", "🐶", "🐱", "🌿", "🌸", "🍎", "🥕",
    "🍞", "🧀", "🥚", "🐟", "🍷", "☕", "💊", "🧹", "💻",
];

pub(super) fn symbol_pictures() -> &'static [EncodedImage] {
    static PICTURES: std::sync::OnceLock<Vec<EncodedImage>> = std::sync::OnceLock::new();
    PICTURES.get_or_init(|| {
        let area = Area { x: 0, y: 0, w: 48, h: 48 };
        SYMBOLS
            .iter()
            .map(|glyph| {
                let kind = Kind::Symbol { glyph: (*glyph).into() };
                let item = Item { id: 0, area, turns: 0, inverted: false, kind };
                EncodedImage::new(raster::draw_item(&item).0.png(1))
            })
            .collect()
    })
}

/// A list that fills the width of its card.
fn pick<T: Copy + PartialEq + 'static>(
    ctx: &Ctx,
    name: &str,
    options: &'static [(T, &'static str)],
    selected: T,
    message: impl Fn(T) -> Message + 'static,
) -> View {
    ComboBox::new()
        .automation_name(name)
        .horizontal_alignment(HorizontalAlignment::Stretch)
        .items_source(options.iter().map(|(_, name)| *name).collect::<Vec<_>>())
        .selected_index(options.iter().position(|(value, _)| *value == selected))
        .on_selection_changed(ctx.callback(move |index: Option<usize>| {
            index.and_then(|index| options.get(index)).map_or(Message::Nothing, |(value, _)| message(*value))
        }))
        .into()
}

fn slide(
    ctx: &Ctx,
    name: &str,
    (least, most): (i32, i32),
    value: i32,
    message: impl Fn(i32) -> Message + 'static,
) -> View {
    named(
        name,
        Slider::new()
            .automation_name(name)
            .horizontal_alignment(HorizontalAlignment::Stretch)
            .minimum(f64::from(least))
            .maximum(f64::from(most))
            .step_frequency(1.0)
            .value(f64::from(value))
            .on_value_changed(ctx.callback(move |value: f64| message(value.round() as i32))),
    )
}

impl MainWindow {
    /// How close to a handle the pointer takes it, in dots.
    pub(super) fn reach(&self) -> i32 {
        (12.0 / self.label_scale()).ceil() as i32
    }

    fn three_columns(&self) -> bool {
        self.content_width() >= THREE_COLUMNS
    }

    /// Width of the column with the label.
    fn label_column(&self) -> f64 {
        let layers = if self.three_columns() { LAYERS + CARD_GAP } else { 0.0 };
        self.content_width() - PANEL - CARD_GAP - layers
    }

    /// Pixels of the screen for each dot of the label: whole ones, as otherwise
    /// some dots look larger than others.
    pub(super) fn label_pixels(&self) -> i32 {
        let width = self.label_column() - AROUND * 2.0 - 2.0;
        ((width * self.screen_scale / f64::from(WIDTH)) as i32).clamp(1, 8)
    }

    /// Units of the window for each dot of the label.
    pub(super) fn label_scale(&self) -> f64 {
        f64::from(self.label_pixels()) / self.screen_scale
    }

    /// Every part has its own place: what can be added, the layers, the label,
    /// the settings of one thing, and below all of it `print_bar`.
    pub(super) fn editor_page(&self, ctx: &Ctx) -> View {
        let header = split_row(
            page_header("Editor", &self.status),
            command(ctx, Icon::Add, "New label", None, !self.editor.label.is_empty(), Message::NewLabel),
        );
        let tools = [
            ("Text", Icon::Text, 26.0),
            ("Date", Icon::Calendar, 29.0),
            ("Symbol", Icon::Smile, 47.0),
            ("QR code", Icon::Qr, 50.0),
            ("Barcode", Icon::Barcode, 51.0),
            ("Picture", Icon::Picture, 44.0),
            ("Shape", Icon::Shape, 39.0),
        ]
        .map(|(id, icon, text)| Tab { id, label: id.into(), name: format!("New {id}"), icon, text });
        let making = self.draft.as_ref().map_or("", |draft| draft.tool);
        let word = layout::text_width(26.0);
        let tools = tab_bar(ctx, &tools, making, self.content_width() - word - 12.0, Message::Make, self.is_dark, false);
        let tools = Grid::new()
            .columns([GridLength::Pixel(word), GridLength::STAR])
            .column_spacing(12.0)
            .children((cell(0, middle("Add")), cell(1, tools)));
        let active = self.active();
        let selected = active.item();
        let label = &self.editor.label.id;
        // Built anew for each item, so no field shows the value of another.
        let key = match (&self.draft, selected) {
            (Some(_), _) => format!("new-{}", self.drafts),
            (None, Some(item)) => format!("{label}-{}", item.id),
            (None, None) => label.clone(),
        };
        let panel = StackPanel::new().keyed_children([KeyedView::new(
            key,
            match selected {
                Some(item) => self.item_panel(ctx, item),
                None => self.no_item_panel(),
            },
        )]);
        // The same three cards in both arrangements, so no field is built anew.
        let wide = self.three_columns();
        let part = |column: i32, row: i32, rows: i32, content: View| {
            Border::new()
                .grid_column(column)
                .grid_row(row)
                .grid_row_span(rows)
                .vertical_alignment(VerticalAlignment::Top)
                .content(content)
        };
        let (layers, label, settings) = if wide { ((0, 0), 1, 2) } else { ((0, 1), 0, 1) };
        let columns = if wide {
            vec![GridLength::Pixel(LAYERS), GridLength::STAR, GridLength::Pixel(PANEL)]
        } else {
            vec![GridLength::STAR, GridLength::Pixel(PANEL)]
        };
        let rows = if wide { vec![GridLength::Auto] } else { vec![GridLength::Auto, GridLength::STAR] };
        let parts = Grid::new()
            .columns(columns)
            .rows(rows)
            .column_spacing(CARD_GAP)
            .row_spacing(CARD_GAP)
            .children((
                part(layers.0, layers.1, 1, self.layers_card(ctx)),
                part(label, 0, 1, self.label_card(ctx)),
                part(settings, 0, if wide { 1 } else { 2 }, panel),
            ));
        stack(vec![header, tools, parts])
    }

    /// The label, on which items are selected, moved, and resized.
    fn label_card(&self, ctx: &Ctx) -> View {
        let scale = self.label_scale();
        let place = |area: Area, content: Border| {
            content
                .automation_id("overlay")
                .width(f64::from(area.w) * scale)
                .height(f64::from(area.h) * scale)
                .horizontal_alignment(HorizontalAlignment::Left)
                .vertical_alignment(VerticalAlignment::Top)
                .margin(Thickness::new(f64::from(area.x) * scale, f64::from(area.y) * scale, 0.0, 0.0))
                .content(View::empty())
        };
        let mut layers = vec![
            place(PRINTABLE, Border::new().border_brush(Color::rgb(222, 222, 222)).border_thickness(1.0)),
            place(Area::default(), Border::new()),
        ];
        let mut handles = Vec::new();
        let shown = self.draft.as_ref().is_none_or(|draft| draft.visible);
        if let Some(item) = self.shown().item().filter(|_| shown) {
            const HANDLE: f64 = 10.0;
            layers[1] = place(item.area, Border::new().border_brush(ThemeBrush::Accent).border_thickness(1.5));
            let reach = self.reach();
            let handled = editor::handles(item.area).into_iter().filter(|((across, down), _)| {
                (*across != 0 || editor::has_middle_handles(item.area, reach, true))
                    && (*down != 0 || editor::has_middle_handles(item.area, reach, false))
            });
            handles.extend(handled.map(|(sides, (x, y))| KeyedView::new(format!("{sides:?}"), Border::new()
                .automation_id("overlay")
                .width(HANDLE)
                .height(HANDLE)
                .corner_radius(HANDLE / 2.0)
                .horizontal_alignment(HorizontalAlignment::Left)
                .vertical_alignment(VerticalAlignment::Top)
                .margin(Thickness::new(
                    f64::from(x) * scale - HANDLE / 2.0,
                    f64::from(y) * scale - HANDLE / 2.0,
                    -HANDLE,
                    -HANDLE,
                ))
                .border_brush(Color::rgb(255, 255, 255))
                .border_thickness(1.5)
                .background(ThemeBrush::Accent)
                .content(View::empty()))));
        }
        layers.push(Grid::new().automation_id("overlay").keyed_children(handles));
        layers.push(
            Border::new()
                .automation_id("follow-track-label")
                .automation_name("Label")
                .background(Color::transparent())
                .content(View::empty()),
        );
        let paper = Border::new()
            .horizontal_alignment(HorizontalAlignment::Center)
            .content(paper(&self.preview, f64::from(WIDTH) * scale, layers));
        let (label, active) = (&self.editor.label, self.active());
        let name = StackPanel::new().keyed_children([KeyedView::new(
            label.id.clone(),
            TextBox::new()
                .automation_name("Name of the label")
                .placeholder_text(if label.is_empty() { "Name of the label".into() } else { label.title() })
                .text(label.name.as_str())
                .on_text_changed(ctx.callback(Message::Rename))
                .tooltip("Name of the label"),
        )]);
        let steps = horizontal(
            4.0,
            vec![
                key_button(ctx, Icon::Undo, "Undo", "Ctrl+Z", active.can_undo(), false, Message::Undo),
                key_button(ctx, Icon::Redo, "Redo", "Ctrl+Y", active.can_redo(), false, Message::Redo),
            ],
        );
        card(stack_spaced(16.0, vec![split_row(name, steps), paper]))
    }

    /// All about printing, always visible at the bottom of the window.
    pub(super) fn print_bar(&self, ctx: &Ctx) -> View {
        let state = &self.state.printer;
        let action = if state.is_printing() {
            command(ctx, Icon::Cancel, "Stop", None, true, Message::CancelPrint)
        } else if self.settings.printer.is_none() {
            command(ctx, Icon::Printer, "Choose printer", Some(ButtonStyle::Accent), true, Message::Print)
        } else {
            let ready = self.has_ink && !state.is_busy() && self.draft.is_none();
            command(ctx, Icon::Printer, "Print", Some(ButtonStyle::Accent), ready, Message::Print)
        };
        let copies = NumberBox::new()
            .automation_name("Copies")
            .width(64.0)
            .minimum(1.0)
            .maximum(99.0)
            .value(f64::from(self.copies))
            .on_value_changed(ctx.callback(Message::Copies));
        let name = self.settings.printer.as_ref().map_or("Printer", |printer| printer.name.as_str());
        let controls = horizontal(10.0, vec![middle("Copies").into(), copies.into(), action]);
        setting_with_note(name, &self.printer_note(), controls)
    }

    fn no_item_panel(&self) -> View {
        let note = if self.editor.label.is_empty() {
            "Choose above what to add, or drag a picture here."
        } else {
            "Select something on the label or in the layers to change it."
        };
        card(stack_spaced(6.0, vec![card_title("Settings"), dim(note)]))
    }

    /// Everything on the label, the one in front first.
    fn layers_card(&self, ctx: &Ctx) -> View {
        let items = &self.editor.label.items;
        // While something new is made, it is not one of them yet.
        let free = self.draft.is_none();
        let one = free && self.editor.selected.is_some();
        let header = split_row(
            middle("Layers").font_weight(FontWeight::SEMI_BOLD).into(),
            horizontal(
                0.0,
                vec![
                    icon_button(ctx, Icon::Forward, "Move forward", free && self.editor.can_reorder(true), false, Message::Reorder(true)),
                    icon_button(ctx, Icon::Backward, "Move backward", free && self.editor.can_reorder(false), false, Message::Reorder(false)),
                    key_button(ctx, Icon::Copy, "Duplicate", "Ctrl+D", one, false, Message::Duplicate),
                ],
            ),
        );
        if items.is_empty() {
            return card(stack_spaced(6.0, vec![header, dim("Nothing on the label yet.")]));
        }
        // Nothing that can be seen already is lost by a click on a layer.
        let can_select = self.draft.as_ref().is_none_or(|draft| !draft.visible);
        let column = if self.three_columns() { LAYERS } else { self.label_column() };
        let rows = items.iter().rev().map(|item| {
            let active = free && self.editor.selected == Some(item.id);
            let icon = match item.kind {
                Kind::Text { .. } => Icon::Text,
                Kind::Date { .. } => Icon::Calendar,
                Kind::Symbol { .. } => Icon::Smile,
                Kind::Qr { .. } => Icon::Qr,
                Kind::Barcode { .. } => Icon::Barcode,
                Kind::Picture { .. } => Icon::Picture,
                Kind::Shape { .. } => Icon::Shape,
            };
            let text = match &item.kind {
                Kind::Text { text: data, .. } | Kind::Qr { data } | Kind::Barcode { data, .. }
                    if !data.trim().is_empty() =>
                {
                    data.split_whitespace().collect::<Vec<_>>().join(" ")
                }
                Kind::Symbol { glyph } => glyph.clone(),
                kind => kind.name().into(),
            };
            let name = item.kind.name();
            let select = Button::new()
                .style(if active { ButtonStyle::Accent } else { ButtonStyle::Subtle })
                .automation_name(format!("Select {name}{}", if active { ", selected" } else { "" }))
                .height(32.0)
                .is_enabled(can_select)
                .horizontal_alignment(HorizontalAlignment::Stretch)
                .horizontal_content_alignment(HorizontalAlignment::Left)
                .on_click(ctx.message(Message::Select(Some(item.id))))
                .content(padded_xy(8.0, 0.0, horizontal(10.0, vec![small_icon(icon), middle(text).max_width(column - 114.0).into()])));
            let delete = key_button(ctx, Icon::Delete, &format!("Delete {name}"), "Del", free, false, Message::Remove(item.id));
            // A new one for each state, as an existing icon keeps its color.
            KeyedView::new(
                format!("{}-{active}", item.id),
                Grid::new().columns([GridLength::STAR, GridLength::Auto]).column_spacing(2.0).children((cell(0, select), cell(1, delete))),
            )
        });
        // Many of them scroll by themselves, so the label stays in sight.
        const MOST: usize = 9;
        let rows = StackPanel::new().spacing(2.0).keyed_children(rows);
        let rows = if items.len() > MOST {
            ScrollViewer::new()
                .vertical_scroll_bar_visibility(ScrollBarVisibility::Auto)
                .horizontal_scroll_bar_visibility(ScrollBarVisibility::Disabled)
                .max_height(MOST as f64 * 34.0)
                .content(rows)
        } else {
            rows
        };
        card(stack_spaced(6.0, vec![header, rows]))
    }

    /// Properties of the selected item.
    fn item_panel(&self, ctx: &Ctx, item: &Item) -> View {
        let id = item.id;
        let edit = move |change: Change| Message::Edit(id, change);
        let on = |icon: Icon, name: &str, active: bool, change: Change| {
            icon_button(ctx, icon, name, true, active, edit(change))
        };
        let toggle = |name: &str, value: bool, change: fn(bool) -> Change| {
            split_row(middle(name).into(), switch(name, value, ctx.callback(move |value| edit(change(value)))))
        };
        // A new field can be written in at once.
        let hint = if self.draft.is_some() { "focus" } else { "field" };
        let text = |name: &str, example: &str, value: &str| -> View {
            TextBox::new()
                .automation_name(name)
                .automation_id(hint)
                .placeholder_text(example)
                .text(value)
                .on_text_changed(ctx.callback(move |text| edit(Change::Text(text))))
                .into()
        };
        let decided = self.draft.as_ref().is_none_or(|draft| draft.decided);
        // With a name each: when a line comes or goes, the controls below it must
        // stay the same ones. New ones report their value as a change, which can
        // bring the line back, and so on without end.
        let title = match (&self.draft, item.kind.name()) {
            (None, name) => name.to_owned(),
            (_, "QR code") => "New QR code".into(),
            (_, name) => format!("New {}", name.to_lowercase()),
        };
        let mut parts = vec![("name", card_title(title))];
        if !self.item_problem.is_empty() {
            parts.push(("problem", dim(self.item_problem)));
        }
        // Something new is confirmed right below its settings.
        let finish = |mut parts: Vec<(&'static str, View)>| {
            if let Some(draft) = &self.draft {
                let action = |column: i32, icon: Icon, name: &str, main: bool, enabled: bool, message: Message| {
                    Border::new().grid_column(column).content(
                        Button::new()
                            .style(accent_if(main))
                            .is_enabled(enabled)
                            .automation_name(name)
                            .horizontal_alignment(HorizontalAlignment::Stretch)
                            .on_click(ctx.message(message))
                            .content(horizontal(8.0, vec![small_icon(icon), middle(name).into()])),
                    )
                };
                parts.push(("confirm", Grid::new()
                    .columns([GridLength::STAR, GridLength::STAR])
                    .column_spacing(8.0)
                    .children((
                        action(0, Icon::Cancel, "Cancel", false, true, Message::CancelDraft),
                        action(1, Icon::Add, "Add", true, draft.visible, Message::AddDraft),
                    ))));
            }
            card(
                StackPanel::new()
                    .spacing(12.0)
                    .keyed_children(parts.into_iter().map(|(key, part)| KeyedView::new(key.to_owned(), part))),
            )
        };
        match &item.kind {
            Kind::Text { text, style } => {
                parts.push(("text", TextBox::new()
                        .automation_name("Text")
                        .automation_id(hint)
                        .placeholder_text("Write here")
                        .accepts_return(true)
                        .text_wrapping(TextWrapping::Wrap)
                        .min_height(56.0)
                        .max_height(120.0)
                        // The control ends its lines with a return only.
                        .text(text.replace('\n', "\r"))
                        .on_text_changed(ctx.callback(move |text: String| {
                            edit(Change::Text(text.replace("\r\n", "\n").replace('\r', "\n")))
                        }))
                        .into()));
                parts.extend(self.style_parts(ctx, id, style));
            }
            Kind::Date { format, days, style } => {
                const FORMATS: [DateFormat; 4] =
                    [DateFormat::DayMonthYear, DateFormat::MonthDayYear, DateFormat::YearMonthDay, DateFormat::Words];
                let tiles = FORMATS.map(|one| {
                    let text = date_text(today(), *days, one);
                    Tile { name: text.clone(), active: decided && one == *format, change: Change::Format(one), content: middle(text).into() }
                });
                parts.push(("format", tile_grid(ctx, id, 2, (114.0, 34.0), None, tiles)));
                if !decided {
                    return finish(parts);
                }
                parts.push(("days", split_row(middle("Days from today").into(),
                    NumberBox::new()
                        .automation_name("Days from today")
                        .width(84.0)
                        .minimum(-3650.0)
                        .maximum(3650.0)
                        .value(f64::from(*days))
                        .on_value_changed(ctx.callback(move |value: Option<f64>| {
                            edit(Change::Days(value.unwrap_or_default().round() as i32))
                        }))
                        .into(),
                )));
                parts.extend(self.style_parts(ctx, id, style));
            }
            Kind::Symbol { glyph } => parts.push(("symbols", symbol_grid(ctx, id, glyph))),
            Kind::Qr { data } => parts.push(("text", text("Link or text", "https://…", data))),
            Kind::Barcode { data, symbology, caption } => {
                const KINDS: &[(Symbology, &str)] = &[
                    (Symbology::Code128, "Code 128"),
                    (Symbology::Ean13, "EAN-13"),
                    (Symbology::Ean8, "EAN-8"),
                ];
                parts.push(("text", text("Number or text", "Number or text", data)));
                parts.push(("kind", pick(ctx, "Kind of barcode", KINDS, *symbology, move |value| edit(Change::Symbology(value)))));
                parts.push(("caption", toggle("Text below", *caption, Change::Caption)));
            }
            Kind::Picture { look, level, .. } => {
                let tiles = LOOKS.iter().zip(&self.looks).map(|((one, name), picture)| Tile {
                    name: (*name).into(),
                    active: one == look,
                    change: Change::Look(*one),
                    content: stack_spaced(
                        2.0,
                        vec![
                            Image::new().source_data(picture.clone()).width(64.0).height(58.0).stretch(Stretch::Uniform).into(),
                            TextBlock::new()
                                .text(*name)
                                .font_size(12.0)
                                .foreground(Color::rgb(20, 20, 20))
                                .horizontal_alignment(HorizontalAlignment::Center)
                                .into(),
                        ],
                    ),
                });
                parts.push(("look", tile_grid(ctx, id, 3, (75.0, 84.0), Some(PAPER), tiles)));
                parts.push(("level", slide(ctx, "Darkness", (0, 100), *level, move |value| edit(Change::Level(value)))));
            }
            Kind::Shape { form, thickness, filled } => {
                const FORMS: [(Form, &str); 4] = [
                    (Form::Rounded, "Rounded frame"),
                    (Form::Rectangle, "Frame"),
                    (Form::Ellipse, "Ellipse"),
                    (Form::Line, "Line"),
                ];
                let tiles = FORMS.iter().zip(form_pictures()).map(|((one, name), picture)| Tile {
                    name: (*name).into(),
                    active: decided && one == form,
                    change: Change::Form(*one),
                    content: Image::new().source_data(picture.clone()).width(36.0).height(24.0).stretch(Stretch::Uniform).into(),
                });
                parts.push(("form", tile_grid(ctx, id, 4, (55.0, 40.0), Some(PAPER), tiles)));
                if !decided {
                    return finish(parts);
                }
                if *form != Form::Line {
                    parts.push(("filled", toggle("Filled", *filled, Change::Filled)));
                }
                if *form == Form::Line || !filled {
                    parts.push(("thickness", slide(ctx, "Thickness", (1, 24), *thickness, move |value| edit(Change::Thickness(value)))));
                }
            }
        }
        parts.push(("place", horizontal(
            4.0,
            vec![
                on(Icon::Rotate, "Rotate", false, Change::Turn),
                on(Icon::CenterAcross, "Center across", false, Change::CenterAcross),
                on(Icon::CenterDown, "Center down", false, Change::CenterDown),
                on(Icon::Invert, "White on black", item.inverted, Change::Invert),
            ],
        )));
        finish(parts)
    }

    /// Font, size, and alignment.
    fn style_parts(&self, ctx: &Ctx, id: u64, style: &Style) -> Vec<(&'static str, View)> {
        let edit = move |change: Change| Message::Edit(id, change);
        let on = |icon: Icon, name: &str, active: bool, change: Change| {
            icon_button(ctx, icon, name, true, active, edit(change))
        };
        let fonts = self.fonts.clone();
        let font = StackPanel::new().keyed_children([KeyedView::new(
            self.fonts.len() as u64,
            ComboBox::new()
                .automation_name("Font")
                .placeholder_text(style.font.as_str())
                .horizontal_alignment(HorizontalAlignment::Stretch)
                .items_source(self.fonts.clone())
                .selected_index(self.fonts.iter().position(|font| *font == style.font))
                .on_selection_changed(ctx.callback(move |index: Option<usize>| {
                    index
                        .and_then(|index| fonts.get(index))
                        .map_or(Message::Nothing, |font| edit(Change::Font(font.clone())))
                })),
        )]);
        let align = |icon: Icon, name: &str, align: Align| on(icon, name, style.align == align, Change::Align(align));
        let mut parts = vec![
            ("font", font),
            ("style", horizontal(
                4.0,
                vec![
                    on(Icon::Bold, "Bold", style.bold, Change::Bold(!style.bold)),
                    on(Icon::Italic, "Italic", style.italic, Change::Italic(!style.italic)),
                    Border::new().width(12.0).content(View::empty()),
                    align(Icon::AlignLeft, "Align left", Align::Left),
                    align(Icon::AlignCenter, "Center", Align::Center),
                    align(Icon::AlignRight, "Align right", Align::Right),
                ],
            )),
            ("fit", split_row(
                middle("Fill the box").into(),
                switch("Fill the box", style.fit, ctx.callback(move |value| edit(Change::Fit(value)))),
            )),
        ];
        if !style.fit {
            parts.push(("size", slide(ctx, "Size", (8, 120), style.size, move |value| edit(Change::Size(value)))));
        }
        parts
    }
}

/// The looks of a picture, with their names.
pub(super) const LOOKS: [(Look, &str); 3] =
    [(Look::Drawing, "Drawing"), (Look::Photo, "Photo"), (Look::Solid, "Solid")];

/// Title of a card, as high as the ones with buttons beside it.
fn card_title(title: impl Into<String>) -> View {
    Border::new().height(32.0).content(middle(title).font_weight(FontWeight::SEMI_BOLD))
}

const PAPER: Color = Color::rgb(255, 255, 255);

fn form_pictures() -> &'static [EncodedImage] {
    static PICTURES: std::sync::OnceLock<Vec<EncodedImage>> = std::sync::OnceLock::new();
    PICTURES.get_or_init(|| {
        [Form::Rounded, Form::Rectangle, Form::Ellipse, Form::Line]
            .into_iter()
            .map(|form| {
                let kind = Kind::Shape { form, thickness: 4, filled: false };
                let item = Item { id: 0, area: Area { x: 0, y: 0, w: 72, h: 48 }, turns: 0, inverted: false, kind };
                EncodedImage::new(raster::draw_item(&item).0.png(1))
            })
            .collect()
    })
}

/// One of several choices that are shown instead of named.
struct Tile {
    name: String,
    active: bool,
    change: Change,
    content: View,
}

fn tile_grid(
    ctx: &Ctx,
    id: u64,
    columns: usize,
    (width, height): (f64, f64),
    background: Option<Color>,
    tiles: impl IntoIterator<Item = Tile>,
) -> View {
    let tiles: Vec<_> = tiles.into_iter().collect();
    let rows = tiles.len().div_ceil(columns);
    let tiles = tiles.into_iter().enumerate().map(|(index, tile)| {
        let look = Border::new()
            .width(width)
            .height(height)
            .corner_radius(4.0)
            .background(match background {
                Some(color) => Brush::Solid(color),
                None => Brush::Theme(ThemeBrush::CardBackground),
            })
            .border_brush(if tile.active { ThemeBrush::Accent } else { ThemeBrush::CardStroke })
            .border_thickness(if tile.active { 2.0 } else { 1.0 })
            // Covers the padding and border of the button.
            .margin(Thickness::new(-12.0, -6.0, -12.0, -7.0))
            .content(
                Border::new()
                    .horizontal_alignment(HorizontalAlignment::Center)
                    .vertical_alignment(VerticalAlignment::Center)
                    .content(tile.content),
            );
        KeyedView::new(
            index as u64,
            Border::new().grid_column((index % columns) as i32).grid_row((index / columns) as i32).content(
                Button::new()
                    .style(ButtonStyle::Subtle)
                    .automation_name(if tile.active { format!("{}, selected", tile.name) } else { tile.name.clone() })
                    .min_width(0.0)
                    .width(width)
                    .height(height)
                    .on_click(ctx.message(Message::Edit(id, tile.change)))
                    .content(look)
                    .tooltip(tile.name),
            ),
        )
    });
    Grid::new()
        .columns(vec![GridLength::Auto; columns])
        .column_spacing(4.0)
        .rows(vec![GridLength::Auto; rows])
        .row_spacing(4.0)
        .keyed_children(tiles)
}

/// All symbols, drawn as they print.
fn symbol_grid(ctx: &Ctx, id: u64, selected: &str) -> View {
    let tiles = SYMBOLS.iter().zip(symbol_pictures()).map(|(glyph, picture)| Tile {
        name: (*glyph).into(),
        active: *glyph == selected,
        change: Change::Glyph((*glyph).into()),
        content: Image::new().source_data(picture.clone()).width(20.0).height(20.0).stretch(Stretch::Uniform).into(),
    });
    tile_grid(ctx, id, 7, (30.0, 30.0), Some(PAPER), tiles)
}
