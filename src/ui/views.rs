//! Page layouts. State changes live in the parent module.

use super::icons::{self, Icon};
use super::picker::{ColorPicker, PickerInput};
use super::widgets::*;
use super::*;
use crate::printer::Phase;

/// Name, symbol, and text width of the tabs in Settings.
pub(super) const SETTINGS_TABS: [(&str, Icon, f64); 3] = [
    ("General", Icon::Tune, 48.0),
    ("Customization", Icon::Palette, 89.0),
    ("Data", Icon::Database, 29.0),
];
/// Height of the accent buttons.
const SWATCH: f64 = 40.0;

impl MainWindow {
    pub(super) fn content_width(&self) -> f64 {
        layout::content_width(self.window_width, self.pane_open)
    }

    pub(super) fn page_view(&self, ctx: &Ctx) -> View {
        match self.page {
            Page::Editor => self.editor_page(ctx),
            Page::Labels => self.labels_page(ctx),
            Page::Printer => self.printer_page(ctx),
            Page::Settings => self.settings_page(ctx),
        }
    }

    // ------------------------------------------------------------ Labels

    fn labels_page(&self, ctx: &Ctx) -> View {
        const NARROWEST: f64 = 250.0;
        let width = self.content_width();
        let count = ((width / NARROWEST) as usize).clamp(1, 6);
        let tile = (width - CARD_GAP * (count - 1) as f64) / count as f64 - 40.0;
        let tiles: Vec<_> = self
            .labels
            .iter()
            .enumerate()
            .map(|(index, saved)| {
                KeyedView::new(
                    saved.label.id.clone(),
                    Border::new()
                        .grid_column((index % count) as i32)
                        .grid_row((index / count) as i32)
                        .content(self.label_tile(ctx, saved, tile)),
                )
            })
            .collect();
        let rows = tiles.len().div_ceil(count);
        let header = split_row(
            page_header("Labels", &self.status),
            command(ctx, Icon::Add, "New label", Some(ButtonStyle::Accent), true, Message::NewLabel),
        );
        stack(vec![
            header,
            Grid::new()
                .columns(vec![GridLength::STAR; count])
                .rows(vec![GridLength::Auto; rows])
                .column_spacing(CARD_GAP)
                .row_spacing(CARD_GAP)
                .keyed_children(tiles),
        ])
    }

    fn label_tile(&self, ctx: &Ctx, saved: &Saved, width: f64) -> View {
        let title = saved.label.title();
        let id = &saved.label.id;
        let open = Button::new()
            .style(ButtonStyle::Subtle)
            .automation_name(format!("Open {title}"))
            .horizontal_alignment(HorizontalAlignment::Stretch)
            .on_click(ctx.message(Message::OpenLabel(id.clone())))
            .content(padded(0.0, paper(&saved.picture, width, Vec::new())));
        // Keyed, so the field is a new one with the focus each time.
        let bottom = match &self.renaming {
            Some((renamed, name)) if renamed == id => {
                let written = Label { name: String::new(), ..saved.label.clone() }.title();
                let field = TextBox::new()
                    .automation_name("New name")
                    .automation_id("rename")
                    // Hides its button to clear it, which looks like Cancel. Enter saves.
                    .accepts_return(true)
                    .placeholder_text(written)
                    .text(name.as_str())
                    .on_text_changed(ctx.callback(Message::NewName));
                let buttons = vec![
                    icon_button(ctx, Icon::Check, "Save name", true, false, Message::NameDone(true)),
                    icon_button(ctx, Icon::Cancel, "Cancel", true, false, Message::NameDone(false)),
                ];
                KeyedView::new("rename", split_row(field.into(), horizontal(4.0, buttons)))
            }
            _ => {
                let buttons = vec![
                    icon_button(ctx, Icon::Rename, "Rename", true, false, Message::RenameLabel(id.clone())),
                    icon_button(ctx, Icon::Copy, "Duplicate", true, false, Message::DuplicateLabel(id.clone())),
                    icon_button(ctx, Icon::Delete, "Delete", true, false, Message::DeleteLabel(id.clone())),
                ];
                KeyedView::new("name", split_row(middle(title).into(), horizontal(4.0, buttons)))
            }
        };
        card(stack_spaced(10.0, vec![open, StackPanel::new().keyed_children([bottom])]))
    }

    // ----------------------------------------------------------- Printer

    fn printer_page(&self, ctx: &Ctx) -> View {
        let settings = &self.settings;
        let state = &self.state.printer;
        let chosen = settings.printer.as_ref();
        // Also shows one that is not paired any more.
        let mut names: Vec<_> = self.paired.iter().map(|printer| printer.name.clone()).collect();
        let mut selected = chosen.and_then(|chosen| self.paired.iter().position(|one| one.address == chosen.address));
        if let (Some(chosen), None) = (chosen, selected) {
            selected = Some(names.len());
            names.push(chosen.name.clone());
        }
        let printers = StackPanel::new().keyed_children([KeyedView::new(
            names.join("|"),
            ComboBox::new()
                .automation_name("Printer")
                .placeholder_text(if names.is_empty() { "None paired" } else { "Choose one" })
                .width(CONTROL_WIDTH)
                .is_enabled(!names.is_empty() && !state.is_busy())
                .items_source(names)
                .selected_index(selected)
                .on_selection_changed(ctx.callback(Message::SetPrinter)),
        )]);
        const MINUTES: &[(&str, &str)] = &[
            ("5", "5 minutes"),
            ("10", "10 minutes"),
            ("20", "20 minutes"),
            ("30", "30 minutes"),
            ("60", "1 hour"),
            ("0", "Never"),
        ];
        // The printer keeps it, so it is known only after connecting.
        let known = state.auto_off.is_some();
        let minutes = state.auto_off.map(|minutes| minutes.to_string()).unwrap_or_default();
        let auto_off = StackPanel::new().keyed_children([KeyedView::new(
            u64::from(known),
            choice(
                ctx,
                "Turn off printer after",
                if known { MINUTES } else { &[("", "Connect first")] },
                &minutes,
                known && !state.is_busy(),
                Message::SetAutoOff,
            ),
        )]);
        let density = settings.density.to_string();
        let slider = |name: &str, value: i32, moved: fn(f64) -> Message| {
            let note = format!("{:.1} mm", f64::from(value) / 8.0);
            let control = Slider::new()
                .automation_name(name)
                .width(CONTROL_WIDTH)
                .minimum(-16.0)
                .maximum(16.0)
                .step_frequency(1.0)
                .value(f64::from(value))
                .on_value_changed(ctx.callback(moved));
            setting_with_note(name, &note, control)
        };
        let items = vec![
            setting("Printer", printers),
            setting("Pair a printer", button(ctx, Icon::External, "Bluetooth settings", Message::PairPrinter)),
            setting(
                "Print darkness",
                choice(
                    ctx,
                    "Print darkness",
                    &[("0", "Light"), ("1", "Normal"), ("2", "Dark")],
                    &density,
                    true,
                    Message::SetDensity,
                ),
            ),
            setting("Turn off printer after", auto_off),
            slider("Move print right", settings.shift_right, Message::MoveRight),
            slider("Move print down", settings.shift_down, Message::MoveDown),
        ];
        let connection = setting_with_note(
            "Connection",
            &self.printer_note(),
            command(
                ctx,
                Icon::Refresh,
                if state.phase == Phase::Ready { "Check" } else { "Connect" },
                None,
                chosen.is_some() && !state.is_busy(),
                Message::CheckPrinter,
            ),
        );
        // One column before the longest name would be cut.
        let needed = (CONTROL_WIDTH + layout::text_width(150.0) + 48.0) * 2.0 + CARD_GAP;
        let most = if self.content_width() < needed { 1 } else { 2 };
        stack(vec![
            page_header("Printer", &self.status),
            connection,
            columns(self.content_width(), most, items),
        ])
    }

    /// How the printer is, in a few words.
    pub(super) fn printer_note(&self) -> String {
        let state = &self.state.printer;
        match state.phase {
            Phase::Connecting => "Connecting…".into(),
            Phase::Printing { done, total } => format!("Printing {} of {total}", done + 1),
            _ if self.settings.printer.is_none() => "No printer chosen".into(),
            _ if !state.problem.is_empty() => state.problem.clone(),
            Phase::Apart => "Not connected".into(),
            Phase::Ready => match state.battery {
                Some(percent) => format!("Ready · Battery {percent} %"),
                None => "Ready".into(),
            },
        }
    }

    // ---------------------------------------------------------- Settings

    fn settings_page(&self, ctx: &Ctx) -> View {
        let tabs = SETTINGS_TABS.map(|(id, icon, text)| Tab {
            id,
            label: id.into(),
            name: format!("{id} settings"),
            icon,
            text,
        });
        let tabs = tab_bar(
            ctx,
            &tabs,
            self.settings_tab,
            self.content_width(),
            Message::SettingsTabSelected,
            self.is_dark,
            true,
        );
        let body = match self.settings_tab {
            "Customization" => self.customization_settings(ctx),
            "Data" => self.data_settings(ctx),
            _ => self.general_settings(ctx),
        };
        stack(vec![
            page_header("Settings", &self.status),
            tabs,
            // Built anew for each tab, so a field never shows the value of
            // another tab's field.
            StackPanel::new().keyed_children([KeyedView::new(self.settings_tab, body)]),
        ])
    }

    fn general_settings(&self, ctx: &Ctx) -> View {
        let settings = &self.settings;
        let row = |name: &str, value: bool, message: fn(bool) -> Message| {
            setting(name, switch(name, value, ctx.callback(message)))
        };
        let mut switches = Vec::new();
        if settings::TRAY {
            switches.extend([
                row("Start with Windows", self.start_with_windows, Message::SetStartWithWindows),
                row("Start minimized", settings.start_minimized, Message::SetStartMinimized),
                row("Close to tray", settings.close_to_tray, Message::SetCloseToTray),
                row("Minimize to tray", settings.minimize_to_tray, Message::SetMinimizeToTray),
            ]);
        }
        switches.extend([
            row("Check for updates", settings.check_updates, Message::SetCheckUpdates),
            row("Install updates automatically", settings.auto_update, Message::SetAutoUpdate),
        ]);
        stack(vec![columns(self.content_width(), 2, switches), self.update_setting(ctx)])
    }

    fn update_setting(&self, ctx: &Ctx) -> View {
        let current = env!("CARGO_PKG_VERSION");
        let note = if self.state.update_note.is_empty() {
            format!("Version {current}")
        } else {
            format!("Version {current} · {}", self.state.update_note)
        };
        let action = match &self.state.update {
            Some(version) => command(
                ctx,
                Icon::Download,
                &format!("Install {version}"),
                Some(ButtonStyle::Accent),
                !self.state.update_busy,
                Message::InstallUpdate,
            ),
            None => command(ctx, Icon::Refresh, "Check now", None, !self.state.update_busy, Message::CheckUpdates),
        };
        setting_with_note("Updates", &note, action)
    }

    fn customization_settings(&self, ctx: &Ctx) -> View {
        let modes = [
            ("light", "Light", Icon::Light, 30.0),
            ("system", "System", Icon::System, 46.0),
            ("dark", "Dark", Icon::Dark, 29.0),
        ]
        .map(|(id, label, icon, text)| Tab {
            id,
            label: label.into(),
            name: format!("{label} mode"),
            icon,
            text,
        });
        // As wide as its names need in the chosen font.
        let bar = 104.0 + layout::text_width(105.0) + 32.0;
        let appearance = Border::new().width(bar).content(tab_bar(
            ctx,
            &modes,
            &self.settings.theme,
            bar,
            Message::SetTheme,
            self.is_dark,
            false,
        ));
        let fonts = &crate::fonts::FONTS;
        let selected = fonts.iter().position(|font| font.id == self.settings.font).unwrap_or_default();
        // Filled by the framework, so every name is shown in its own font. The
        // box hides its own text, see windows-reactor; the app's font is the
        // chosen one.
        let font = Grid::new().width(CONTROL_WIDTH).children((
            ComboBox::new()
                .automation_id(format!("fonts-{selected}"))
                .automation_name("Font")
                .width(CONTROL_WIDTH)
                .on_selection_changed(ctx.callback(move |index: Option<usize>| {
                    index
                        .and_then(|index| fonts.get(index))
                        .map_or(Message::Nothing, |font| Message::SetFont(font.id))
                })),
            Border::new()
                .automation_id("overlay")
                .margin(Thickness::new(12.0, 0.0, 36.0, 0.0))
                .horizontal_alignment(HorizontalAlignment::Left)
                .vertical_alignment(VerticalAlignment::Center)
                .content(middle(fonts.get(selected).map_or("", |font| font.name))),
        ));
        let library = self.settings.icon_pack.as_str();
        let both = icons::has_both_types(library);
        // One column before the longest name would be cut: the bar, the name, and
        // the padding of a card and its columns, twice.
        let needed = (bar + layout::text_width(76.0) + 48.0) * 2.0 + CARD_GAP;
        let most = if self.content_width() < needed { 1 } else { 2 };
        stack(vec![
            columns(
                self.content_width(),
                most,
                vec![
                    setting("Appearance", appearance),
                    setting("Font", font),
                    setting(
                        "Icon library",
                        choice(ctx, "Icon library", &icons::LIBRARIES, library, true, Message::SetIconLibrary),
                    ),
                    setting(
                        "Icon type",
                        choice(
                            ctx,
                            "Icon type",
                            &icons::TYPES,
                            if both { &self.settings.icon_type } else { "outline" },
                            both,
                            Message::SetIconType,
                        ),
                    ),
                ],
            ),
            self.accent_colors(ctx),
        ])
    }

    /// Card with a name and one button per choice, spread over the width;
    /// `most` is the number of them in a row that has the room.
    fn swatches(&self, ctx: &Ctx, title: &str, most: usize, choices: Vec<Swatch>) -> View {
        const NARROWEST: f64 = 44.0;
        let name_width = layout::text_width(66.0);
        let width = self.content_width() - 42.0 - name_width - 24.0;
        let per_row = if width >= NARROWEST * most as f64 { most } else { most.div_ceil(2) };
        card(
            Grid::new()
                .columns([GridLength::Pixel(name_width), GridLength::STAR])
                .column_spacing(24.0)
                .children((
                    cell(0, middle(title)),
                    Border::new().grid_column(1).content(swatch_grid(ctx, per_row, true, choices)),
                )),
        )
    }

    /// All accent colors and the custom one.
    fn accent_colors(&self, ctx: &Ctx) -> View {
        let current = configured_accent(&self.settings);
        let mut custom = true;
        let mut choices = Vec::new();
        for (name, value) in settings::ACCENT_PRESETS {
            let (r, g, b) = AppSettings::parse_accent(value).unwrap_or_default();
            let color = Color::rgb(r, g, b);
            let active = color == current;
            custom &= !active;
            choices.push(Swatch {
                name: name.to_owned(),
                active,
                message: Message::SetAccent(color),
                look: color_look(color, self.is_dark),
            });
        }
        choices.push(Swatch {
            name: "Custom color".into(),
            active: custom,
            message: Message::OpenColorPicker,
            look: rainbow_look(),
        });
        self.swatches(ctx, "Accent", choices.len(), choices)
    }

    fn data_settings(&self, ctx: &Ctx) -> View {
        stack(vec![
            setting(
                "App data folder",
                button(ctx, Icon::Folder, "Open folder", Message::OpenDataFolder),
            ),
            setting(
                "Reset settings",
                button(ctx, Icon::Refresh, "Reset", Message::ResetPreferences),
            ),
        ])
    }

    // ----------------------------------------------------------- Dialogs

    pub(super) fn dialogs(&self, ctx: &Ctx) -> Vec<View> {
        vec![
            dialog(Dialog {
                open: self.confirm_reset,
                title: "Reset settings?",
                width: 400.0,
                content: label("All preferences will be restored to their defaults. This cannot be undone."),
                primary: Some((Icon::Refresh, "Reset", true)),
                close: "Cancel",
                closed: ctx.callback(Message::ResetDialogClosed),
            }),
            dialog(Dialog {
                open: self.deleting.is_some(),
                title: "Delete label?",
                width: 400.0,
                content: label(format!(
                    "\u{201c}{}\u{201d} will be deleted. This cannot be undone.",
                    self.deleting.as_deref().and_then(|id| self.find_label(id)).map(Label::title).unwrap_or_default()
                )),
                primary: Some((Icon::Delete, "Delete", true)),
                close: "Cancel",
                closed: ctx.callback(Message::DeleteDialogClosed),
            }),
            View::component::<ColorPicker>(PickerInput {
                color: self.color_pick,
                closed: ctx.callback(Message::ColorPicked),
            }),
        ]
    }
}

/// One of several looks to choose from.
struct Swatch {
    name: String,
    active: bool,
    message: Message,
    look: View,
}
fn color_look(color: Color, dark: bool) -> View {
    let look = Border::new().corner_radius(6.0).background(color);
    if crate::color::blends_in((color.r, color.g, color.b), dark) {
        look.border_brush(Color::rgb(128, 128, 128)).border_thickness(1.0).content(View::empty())
    } else {
        look.content(View::empty())
    }
}

/// Every color at once, for the custom one.
fn rainbow_look() -> View {
    Border::new().corner_radius(6.0).content(
        Image::new()
            .source_data(EncodedImage::from_static(include_bytes!("../../assets/images/rainbow.png")))
            .height(SWATCH)
            .stretch(Stretch::Fill),
    )
}

/// `tips` shows the names under the pointer; not in a dialog, where the
/// framework fails on them.
fn swatch_grid(ctx: &Ctx, per_row: usize, tips: bool, choices: Vec<Swatch>) -> View {
    let rows = choices.len().div_ceil(per_row);
    let swatches = choices
        .into_iter()
        .enumerate()
        .map(|(index, Swatch { name, active, message, look })| {
            // The ring lies on top, so the picture keeps its size.
            let ring = Border::new()
                .automation_id("overlay")
                .corner_radius(6.0)
                .border_brush(ThemeBrush::PrimaryText)
                .border_thickness(if active { 2.0 } else { 0.0 })
                .content(
                    // Keeps the ring apart from a color like its own.
                    Border::new()
                        .automation_id("overlay")
                        .corner_radius(4.0)
                        .border_brush(ThemeBrush::SolidBackground)
                        .border_thickness(if active { 2.0 } else { 0.0 })
                        .content(View::empty()),
                );
            let button = Button::new()
                .style(ButtonStyle::Subtle)
                .automation_name(if active { format!("{name}, selected") } else { name.clone() })
                .min_width(0.0)
                .height(SWATCH)
                .horizontal_alignment(HorizontalAlignment::Stretch)
                .horizontal_content_alignment(HorizontalAlignment::Stretch)
                .on_click(ctx.message(message))
                .content(
                    Border::new()
                        // Covers the padding and border of the button.
                        .margin(Thickness::new(-12.0, -6.0, -12.0, -7.0))
                        .height(SWATCH)
                        .content(Grid::new().children((look, ring))),
                );
            let button = if tips { button.tooltip(name) } else { button };
            KeyedView::new(
                index as u64,
                Border::new()
                    .grid_column((index % per_row) as i32)
                    .grid_row((index / per_row) as i32)
                    .content(button),
            )
        })
        .collect::<Vec<_>>();
    Grid::new()
        .columns(vec![GridLength::STAR; per_row])
        .rows(vec![GridLength::Auto; rows])
        .column_spacing(8.0)
        .row_spacing(8.0)
        .keyed_children(swatches)
}
