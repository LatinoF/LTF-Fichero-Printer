//! The page where a label is made: what can be added, the label itself, the
//! properties of what is selected, and the button to print.

use super::icons::Icon;
use super::widgets::*;
use super::*;
use crate::{editor, label::*};

/// Width of the card with the properties.
const PANEL: f64 = 266.0;
/// Space around the label in its card.
const AROUND: f64 = 16.0;

/// Symbols to choose from; they print in black, as the preview shows.
pub(super) const SYMBOLS: [&str; 49] = [
    "❤", "⭐", "🙂", "✔", "✖", "⚠", "☎", "✉", "✂", "🔑", "🔒", "💡", "🔧", "🔌", "🔋", "🔥", "❄", "☀", "💧", "⚡",
    "♻", "🗑", "📦", "🎁", "🎂", "🎄", "🎵", "📷", "🏠", "🚗", "🚲", "✈", "👕", "👶", "🐶", "🐱", "🌿", "🌸", "🍎", "🥕",
    "🍞", "🧀", "🥚", "🐟", "🍷", "☕", "💊", "🧹", "💻",
];

fn symbol_pictures() -> &'static [EncodedImage] {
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

    /// Pixels on the screen for each dot of the label.
    pub(super) fn label_scale(&self) -> f64 {
        // A little less, so rounding never cuts the edge of the paper.
        let width = self.content_width() - PANEL - CARD_GAP - AROUND * 2.0 - 8.0;
        (width / f64::from(WIDTH)).clamp(0.5, 4.0)
    }

    pub(super) fn editor_page(&self, ctx: &Ctx) -> View {
        let header = split_row(
            page_header("Editor", &self.status),
            horizontal(
                4.0,
                vec![
                    key_button(ctx, Icon::Undo, "Undo", "Ctrl+Z", self.editor.can_undo(), false, Message::Undo),
                    key_button(ctx, Icon::Redo, "Redo", "Ctrl+Y", self.editor.can_redo(), false, Message::Redo),
                    icon_button(ctx, Icon::Add, "New label", !self.editor.label.is_empty(), false, Message::NewLabel),
                ],
            ),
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
        .map(|(id, icon, text)| Tab { id, label: id.into(), name: format!("Add {id}"), icon, text });
        let tools = tab_bar(ctx, &tools, "", self.content_width(), Message::Add, self.is_dark, false);
        let left = stack(vec![self.label_card(), self.print_card(ctx)]);
        let selected = self.editor.item();
        // Built anew for each item, so no field shows the value of another.
        let panel = StackPanel::new().keyed_children([KeyedView::new(
            selected.map_or_else(|| self.editor.label.id.clone(), |item| format!("{}-{}", self.editor.label.id, item.id)),
            match selected {
                Some(item) => self.item_panel(ctx, item),
                None => self.label_panel(ctx),
            },
        )]);
        stack(vec![
            header,
            tools,
            Grid::new()
                .columns([GridLength::STAR, GridLength::Pixel(PANEL)])
                .column_spacing(CARD_GAP)
                .children((
                    Border::new().grid_column(0).vertical_alignment(VerticalAlignment::Top).content(left),
                    Border::new().grid_column(1).vertical_alignment(VerticalAlignment::Top).content(stack(vec![self.layers_card(ctx), panel])),
                )),
        ])
    }

    /// The label, on which items are selected, moved, and resized.
    fn label_card(&self) -> View {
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
        if let Some(item) = self.editor.item() {
            const HANDLE: f64 = 10.0;
            layers[1] = place(item.area, Border::new().border_brush(ThemeBrush::Accent).border_thickness(1.5));
            let reach = self.reach();
            let shown = editor::handles(item.area).into_iter().filter(|((across, down), _)| {
                (*across != 0 || editor::has_middle_handles(item.area, reach, true))
                    && (*down != 0 || editor::has_middle_handles(item.area, reach, false))
            });
            handles.extend(shown.map(|(sides, (x, y))| KeyedView::new(format!("{sides:?}"), Border::new()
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
        card(
            Border::new()
                .horizontal_alignment(HorizontalAlignment::Center)
                .content(paper(&self.preview, f64::from(WIDTH) * scale, layers)),
        )
    }

    fn print_card(&self, ctx: &Ctx) -> View {
        let state = &self.state.printer;
        let printer = self.settings.printer.as_ref();
        let name = printer.map_or("Printer", |printer| printer.name.as_str());
        let action = if state.is_printing() {
            command(ctx, Icon::Cancel, "Stop", None, true, Message::CancelPrint)
        } else if printer.is_none() {
            command(ctx, Icon::Printer, "Choose printer", Some(ButtonStyle::Accent), true, Message::Print)
        } else {
            let ready = self.has_ink && !state.is_busy();
            command(ctx, Icon::Printer, "Print", Some(ButtonStyle::Accent), ready, Message::Print)
        };
        let copies = NumberBox::new()
            .automation_name("Copies")
            .width(64.0)
            .minimum(1.0)
            .maximum(99.0)
            .value(f64::from(self.copies))
            .on_value_changed(ctx.callback(Message::Copies));
        setting_with_note(
            name,
            &self.printer_note(),
            horizontal(10.0, vec![middle("Copies").into(), copies.into(), action]),
        )
    }

    fn label_panel(&self, ctx: &Ctx) -> View {
        let label = &self.editor.label;
        card(named(
            "Name of the label",
            text_field("Name of the label", &label.title(), &label.name, ctx.callback(Message::Rename)),
        ))
    }

    /// Everything on the label, the one in front first.
    fn layers_card(&self, ctx: &Ctx) -> View {
        let items = &self.editor.label.items;
        if items.is_empty() {
            return card(dim("Add something from the bar above, or drag a picture here."));
        }
        let one = self.editor.selected.is_some();
        let header = split_row(
            middle("Layers").font_weight(FontWeight::SEMI_BOLD).into(),
            horizontal(
                0.0,
                vec![
                    icon_button(ctx, Icon::Forward, "Move forward", self.editor.can_reorder(true), false, Message::Reorder(true)),
                    icon_button(ctx, Icon::Backward, "Move backward", self.editor.can_reorder(false), false, Message::Reorder(false)),
                    key_button(ctx, Icon::Copy, "Duplicate", "Ctrl+D", one, false, Message::Duplicate),
                ],
            ),
        );
        let rows = items.iter().rev().map(|item| {
            let active = self.editor.selected == Some(item.id);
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
                .horizontal_alignment(HorizontalAlignment::Stretch)
                .horizontal_content_alignment(HorizontalAlignment::Left)
                .on_click(ctx.message(Message::Select(Some(item.id))))
                .content(padded_xy(8.0, 0.0, horizontal(10.0, vec![small_icon(icon), middle(text).max_width(150.0).into()])));
            let delete = key_button(ctx, Icon::Delete, &format!("Delete {name}"), "Del", true, false, Message::Remove(item.id));
            // A new one for each state, as an existing icon keeps its color.
            KeyedView::new(
                format!("{}-{active}", item.id),
                Grid::new().columns([GridLength::STAR, GridLength::Auto]).column_spacing(2.0).children((cell(0, select), cell(1, delete))),
            )
        });
        let rows = StackPanel::new().spacing(2.0).keyed_children(rows);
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
        let text = |name: &str, value: &str| -> View {
            TextBox::new()
                .automation_name(name)
                .text(value)
                .on_text_changed(ctx.callback(move |text| edit(Change::Text(text))))
                .into()
        };
        // With a name each: when a line comes or goes, the controls below it must
        // stay the same ones. New ones report their value as a change, which can
        // bring the line back, and so on without end.
        let mut parts = Vec::new();
        if !self.item_problem.is_empty() {
            parts.push(("problem", dim(self.item_problem)));
        }
        match &item.kind {
            Kind::Text { text, style } => {
                parts.push(("text", TextBox::new()
                        .automation_name("Text")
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
                const FORMATS: &[(DateFormat, &str)] = &[
                    (DateFormat::DayMonthYear, "Day / month / year"),
                    (DateFormat::MonthDayYear, "Month / day / year"),
                    (DateFormat::YearMonthDay, "Year - month - day"),
                    (DateFormat::Words, "With the month's name"),
                ];
                parts.push(("format", pick(ctx, "Date format", FORMATS, *format, move |value| edit(Change::Format(value)))));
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
            Kind::Qr { data } => parts.push(("text", text("Link or text", data))),
            Kind::Barcode { data, symbology, caption } => {
                const KINDS: &[(Symbology, &str)] = &[
                    (Symbology::Code128, "Code 128"),
                    (Symbology::Ean13, "EAN-13"),
                    (Symbology::Ean8, "EAN-8"),
                ];
                parts.push(("text", text("Number or text", data)));
                parts.push(("kind", pick(ctx, "Kind of barcode", KINDS, *symbology, move |value| edit(Change::Symbology(value)))));
                parts.push(("caption", toggle("Text below", *caption, Change::Caption)));
            }
            Kind::Picture { photo, level, .. } => {
                const KINDS: &[(bool, &str)] = &[(true, "Photo"), (false, "Drawing")];
                parts.push(("picture", button(ctx, Icon::Picture, "Another picture", Message::ChoosePicture(Some(id)))));
                parts.push(("kind", pick(ctx, "Kind of picture", KINDS, *photo, move |value| edit(Change::Photo(value)))));
                parts.push(("level", slide(ctx, "Darkness", (0, 100), *level, move |value| edit(Change::Level(value)))));
            }
            Kind::Shape { form, thickness, filled } => {
                const FORMS: &[(Form, &str)] = &[
                    (Form::Rounded, "Rounded frame"),
                    (Form::Rectangle, "Frame"),
                    (Form::Ellipse, "Ellipse"),
                    (Form::Line, "Line"),
                ];
                parts.push(("form", pick(ctx, "Form", FORMS, *form, move |value| edit(Change::Form(value)))));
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
        card(
            StackPanel::new()
                .spacing(12.0)
                .keyed_children(parts.into_iter().map(|(key, part)| KeyedView::new(key.to_owned(), part))),
        )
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

/// All symbols, drawn as they print.
fn symbol_grid(ctx: &Ctx, id: u64, selected: &str) -> View {
    const COLUMNS: usize = 7;
    const TILE: f64 = 30.0;
    let tiles = SYMBOLS.iter().zip(symbol_pictures()).enumerate().map(|(index, (glyph, picture))| {
        let active = *glyph == selected;
        let look = Border::new()
            .width(TILE)
            .height(TILE)
            .corner_radius(4.0)
            .background(Color::rgb(255, 255, 255))
            .border_brush(ThemeBrush::Accent)
            .border_thickness(if active { 2.0 } else { 0.0 })
            // Covers the padding and border of the button.
            .margin(Thickness::new(-12.0, -6.0, -12.0, -7.0))
            .content(Image::new().source_data(picture.clone()).width(20.0).height(20.0).stretch(Stretch::Uniform));
        KeyedView::new(
            index as u64,
            Border::new().grid_column((index % COLUMNS) as i32).grid_row((index / COLUMNS) as i32).content(
                Button::new()
                    .style(ButtonStyle::Subtle)
                    .automation_name(if active { format!("{glyph}, selected") } else { (*glyph).to_owned() })
                    .min_width(0.0)
                    .width(TILE)
                    .height(TILE)
                    .on_click(ctx.message(Message::Edit(id, Change::Glyph((*glyph).into()))))
                    .content(look),
            ),
        )
    });
    Grid::new()
        .columns(vec![GridLength::Auto; COLUMNS])
        .column_spacing(3.0)
        .rows(vec![GridLength::Auto; SYMBOLS.len().div_ceil(COLUMNS)])
        .row_spacing(3.0)
        .keyed_children(tiles)
}
