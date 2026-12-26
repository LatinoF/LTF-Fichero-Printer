//! The window: its state and what every action does. Pages are in `views`.

use crate::{
    bluetooth::{self, Device},
    editor::{Change, Editor},
    fonts, instance,
    label::{self, Item, Kind, Label},
    layout, library,
    link::{self, Command, State},
    picture,
    printer::Job,
    raster,
    settings::{self, AppSettings},
    startup, text, window_state,
};
use std::path::PathBuf;
use std::time::Duration;
use windows_reactor::*;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_MENU, VK_SHIFT};

// Generated: every library has the same icons, not all of them in use.
#[allow(dead_code)]
mod icon_data;
mod editor_page;
mod icons;
mod picker;
mod views;
// Shared with the other LTF apps, so not all of it is in use.
#[allow(dead_code)]
mod widgets;

use icons::Icon;

pub const APP_NAME: &str = "LTF Fichero Printer";
/// Title of the main window, including the version.
pub const WINDOW_TITLE: &str = concat!("LTF Fichero Printer (", env!("CARGO_PKG_VERSION"), ")");

/// Recognizes the main window of any version, whose title may differ.
pub fn is_window_title(title: &str) -> bool {
    title.strip_prefix(APP_NAME).is_some_and(|rest| rest.is_empty() || rest.starts_with(" ("))
}

const DEFAULT_ACCENT: (u8, u8, u8) = (0x28, 0x78, 0xD8);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Page {
    Editor,
    Labels,
    Printer,
    Settings,
}

impl Page {
    const ALL: [Page; 4] = [Page::Editor, Page::Labels, Page::Printer, Page::Settings];
    /// All pages except Settings, which is a pinned button below them.
    const MENU: [Page; 3] = [Page::Editor, Page::Labels, Page::Printer];

    /// The name in the navigation.
    fn tag(self) -> &'static str {
        match self {
            Page::Editor => "Editor",
            Page::Labels => "Labels",
            Page::Printer => "Printer",
            Page::Settings => "Settings",
        }
    }

    fn from_tag(tag: &str) -> Option<Page> {
        Page::ALL.into_iter().find(|page| page.tag() == tag)
    }

    fn icon(self) -> Icon {
        match self {
            Page::Editor => Icon::Tag,
            Page::Labels => Icon::Folder,
            Page::Printer => Icon::Printer,
            Page::Settings => Icon::Settings,
        }
    }
}

#[derive(Clone)]
pub enum Message {
    Nothing,

    /// Opens the settings of something new, by the name on its button.
    Make(&'static str),
    /// Puts it on the label.
    AddDraft,
    CancelDraft,
    PictureChosen(Option<Result<Kind, String>>),
    /// Files that were dragged onto the page.
    Dropped(Vec<PathBuf>),
    PicturesDropped(Vec<Result<Kind, String>>),
    Edit(u64, Change),
    Rename(String),
    Select(Option<u64>),
    Duplicate,
    Remove(u64),
    /// One step to the front, or to the back.
    Reorder(bool),
    /// What a key does to the selected item.
    Delete,
    Copy,
    Cut,
    Paste,
    Nudge(i32, i32),
    /// The same as a click on a button, but by a key.
    Shortcut(Box<Message>),
    Undo,
    Redo,
    /// Area and position of the pointer in it, not a number when it is let go.
    Pointer((String, f64, f64)),
    NewLabel,
    SaveLabel,
    Fonts(Vec<String>),

    OpenLabel(String),
    DuplicateLabel(String),
    RenameLabel(String),
    /// What is in the field for the new name.
    NewName(String),
    /// Whether to keep it.
    NameDone(bool),
    DeleteLabel(String),
    DeleteDialogClosed(ContentDialogResult),

    Copies(Option<f64>),
    Print,
    CancelPrint,
    Paired(Vec<Device>),
    SetPrinter(Option<usize>),
    CheckPrinter,
    PairPrinter,
    SetDensity(&'static str),
    SetAutoOff(&'static str),
    MoveRight(f64),
    MoveDown(f64),

    NavSelection(Option<String>),
    Navigate(&'static str),
    PaneChanged(bool),
    WindowResized(WindowSize),
    ColorScheme(bool),

    /// From the background process.
    State(State),
    /// Follows the window and finds the background process; tries again by
    /// itself, since neither may be there right after the start.
    Connect,
    StatusExpired(u64),

    SettingsTabSelected(&'static str),
    SetStartWithWindows(bool),
    SetStartMinimized(bool),
    SetCloseToTray(bool),
    SetMinimizeToTray(bool),
    SetCheckUpdates(bool),
    SetAutoUpdate(bool),
    CheckUpdates,
    InstallUpdate,

    SetTheme(&'static str),
    SetFont(&'static str),
    SetIconLibrary(&'static str),
    SetIconType(&'static str),
    SetAccent(Color),
    OpenColorPicker,
    ColorPicked(Option<Color>),
    /// Saves a changed accent and follows high contrast.
    AppearanceTick(Option<Color>),

    OpenDataFolder,
    ResetPreferences,
    ResetDialogClosed(ContentDialogResult),
}

pub struct MainWindow {
    page: Page,
    pane_open: bool,
    window_width: f64,
    is_dark: bool,

    settings: AppSettings,
    settings_writable: bool,
    /// Beside the title of the page, for a few seconds.
    status: String,
    /// The status that is about to disappear, and the number of that wait.
    expiring: String,
    status_round: u64,
    start_with_windows: bool,

    /// What the background process said last.
    state: State,
    /// Its window, null while there is none.
    background: isize,
    /// The user knows about the update that can be installed.
    update_known: bool,

    editor: Editor,
    draft: Option<Draft>,
    /// Number of the last draft.
    drafts: u64,
    /// Pixels of the screen for each unit of the window.
    screen_scale: f64,
    /// The selected picture in every look.
    looks: Vec<EncodedImage>,
    /// Copied with the keyboard, for this label or another one.
    copied: Option<Item>,
    /// The dots of the label, for the screen.
    preview: EncodedImage,
    preview_pixels: i32,
    /// The label has something to print.
    has_ink: bool,
    /// What is wrong with the selected item.
    item_problem: &'static str,
    /// A change is about to be saved.
    saving: bool,
    /// The label changed last comes first.
    labels: Vec<Saved>,
    /// The label that gets a new name, and what is entered.
    renaming: Option<(String, String)>,
    /// The label that is deleted if the user agrees.
    deleting: Option<String>,
    fonts: Vec<String>,
    copies: u32,
    paired: Vec<Device>,

    settings_tab: &'static str,
    high_contrast_color: Option<Color>,
    /// The accent was changed and is saved with the next appearance check.
    accent_changed: bool,
    /// Color the picker starts with; open while there is one.
    color_pick: Option<(u8, u8, u8)>,
    confirm_reset: bool,
}

/// Something new that is not on the label yet.
struct Draft {
    /// The label as it would be with it.
    editor: Editor,
    /// The name on its button.
    tool: &'static str,
    /// Its first choice was made, for what has nothing to enter.
    decided: bool,
    /// There is something to see.
    visible: bool,
}

/// A label on the page of all labels.
struct Saved {
    label: Label,
    picture: EncodedImage,
}

impl Saved {
    fn new(label: Label) -> Self {
        let picture = EncodedImage::new(raster::draw(&label).png(2));
        Self { label, picture }
    }
}

/// What a key does in the editor. Text fields keep what they need for writing,
/// and other controls the arrows.
fn shortcut(key: i32, control: bool, shift: bool, focused: Focused) -> Option<Message> {
    let writing = focused == Focused::Text;
    let step = if shift { 8 } else { 1 };
    Some(match (key, control) {
        (0x0d, true) => Message::AddDraft,
        (0x5a, true) if shift => Message::Redo,
        (0x5a, true) => Message::Undo,
        (0x59, true) => Message::Redo,
        (0x44, true) => Message::Duplicate,
        (0x1b, false) => Message::Select(None),
        _ if writing => return None,
        (0x43, true) => Message::Copy,
        (0x58, true) => Message::Cut,
        (0x56, true) => Message::Paste,
        (0x2e | 0x08, false) => Message::Delete,
        _ if focused == Focused::Control => return None,
        (0x25, false) => Message::Nudge(-step, 0),
        (0x26, false) => Message::Nudge(0, -step),
        (0x27, false) => Message::Nudge(step, 0),
        (0x28, false) => Message::Nudge(0, step),
        _ => return None,
    })
}

const NO_FILE: &str = "The label could not be saved";

fn configured_accent(settings: &AppSettings) -> Color {
    let (r, g, b) = AppSettings::parse_accent(&settings.accent_color).unwrap_or(DEFAULT_ACCENT);
    Color::rgb(r, g, b)
}

fn apply_font(id: &str) -> Result<(), String> {
    let font = fonts::find(id);
    crate::accent::set_font(font.source()?.as_deref())?;
    layout::set_text_scale(font.width);
    Ok(())
}

impl MainWindow {
    fn save_settings(&mut self) {
        if !self.settings_writable {
            self.status = "Settings could not be loaded; the existing file was not overwritten.".into();
        } else if let Err(error) = settings::save(&self.settings) {
            self.status = error;
        }
        self.tell(&Command::Settings(Box::new(self.settings.clone())));
    }

    /// Changes one setting. Controls also report values they were just given,
    /// which are not worth a write.
    fn change<T: PartialEq>(&mut self, field: impl Fn(&mut AppSettings) -> &mut T, value: T) -> bool {
        let field = field(&mut self.settings);
        if *field == value {
            return false;
        }
        *field = value;
        self.save_settings();
        window_state::set_hiding(self.settings.closes_to_tray(), self.settings.minimizes_to_tray());
        true
    }

    /// Tells the background process something; nothing in a preview.
    fn tell(&self, command: &Command) {
        if self.background != 0 {
            link::send(self.background as HWND, command);
        }
    }

    /// Takes over what the background process says.
    fn follow(&mut self, state: State) {
        self.state = state;
        if let Some(version) = &self.state.update
            && !std::mem::replace(&mut self.update_known, true)
            && !self.settings.auto_update
        {
            self.status = format!("Version {version} is available: install it in Settings, General");
        }
    }

    fn connect(&mut self, context: &ComponentContext<Self>) {
        let (sender, files) = (context.sender(), context.sender());
        let attached = window_state::attach(
            move |state| {
                sender.send(Message::State(state));
            },
            move |dropped| {
                files.send(Message::Dropped(dropped));
            },
        );
        self.background = if attached { link::background() as isize } else { 0 };
        if self.background != 0 {
            self.check_printer();
            self.tell(&Command::Hello(window_state::window() as isize));
        } else {
            context.spawn_background(|_| {
                std::thread::sleep(Duration::from_millis(50));
                Message::Connect
            });
        }
    }

    /// Clears the status a few seconds after it appears.
    fn expire_status(&mut self, context: &ComponentContext<Self>) {
        const SHOWN: Duration = Duration::from_secs(6);
        if self.status == self.expiring {
            return;
        }
        // Ends the earlier wait too, so a new message has its full time.
        self.status_round += 1;
        if !self.status.is_empty() {
            let round = self.status_round;
            context.spawn_background(move |_| {
                std::thread::sleep(SHOWN);
                Message::StatusExpired(round)
            });
        }
        self.expiring = self.status.clone();
    }

    fn check_printer(&self) {
        if let Some(printer) = &self.settings.printer {
            self.tell(&Command::CheckPrinter(printer.address));
        }
    }

    /// What is worked on: the new item, or else the label.
    fn active(&self) -> &Editor {
        self.draft.as_ref().map_or(&self.editor, |draft| &draft.editor)
    }

    fn active_mut(&mut self) -> &mut Editor {
        self.draft.as_mut().map_or(&mut self.editor, |draft| &mut draft.editor)
    }

    /// What the label on the screen shows.
    fn shown(&self) -> &Editor {
        self.draft.as_ref().filter(|draft| draft.visible).map_or(&self.editor, |draft| &draft.editor)
    }

    /// Draws the label again.
    fn redraw(&mut self) {
        if let Some(draft) = &mut self.draft {
            draft.visible = draft.decided
                && draft.editor.item().is_some_and(|item| raster::draw_item(item).0.ink().is_some());
        }
        let canvas = raster::draw(&self.shown().label);
        self.has_ink = canvas.ink().is_some();
        self.preview_pixels = self.label_pixels();
        self.preview = EncodedImage::new(canvas.png(self.preview_pixels));
        self.inspect();
    }

    /// What there is to know about the selected item.
    fn inspect(&mut self) {
        let item = self.active().item().filter(|item| !item.kind.is_blank());
        let problem = item.and_then(raster::problem).unwrap_or_default();
        let looks = match item.map(|item| (&item.kind, item.area)) {
            Some((Kind::Picture { data, level, .. }, area)) => editor_page::LOOKS
                .iter()
                .filter_map(|(look, _)| picture::draw(data, *look, *level, area.w, area.h))
                .map(|dots| EncodedImage::new(dots.png(1)))
                .collect(),
            _ => Vec::new(),
        };
        self.item_problem = problem;
        self.looks = looks;
    }

    fn make(&mut self, tool: &'static str, kind: Kind) {
        self.drafts += 1;
        // Nothing is shown before the user has chosen.
        let decided = !matches!(kind, Kind::Date { .. } | Kind::Shape { .. });
        self.draft = Some(Draft { editor: self.editor.with_new(kind), tool, decided, visible: false });
        self.page = Page::Editor;
        self.redraw();
    }

    /// After a change of what is worked on.
    fn active_changed(&mut self, context: &ComponentContext<Self>) {
        if self.draft.is_some() { self.redraw() } else { self.label_changed(context) }
    }

    /// After every change of the label. It is saved a moment later, so not for
    /// every letter.
    fn label_changed(&mut self, context: &ComponentContext<Self>) {
        self.redraw();
        if !std::mem::replace(&mut self.saving, true) {
            context.spawn_background(|_| {
                std::thread::sleep(Duration::from_millis(200));
                Message::SaveLabel
            });
        }
    }

    fn save_label(&mut self) {
        if !std::mem::take(&mut self.saving) {
            return;
        }
        let label = &self.editor.label;
        self.labels.retain(|saved| saved.label.id != label.id);
        let result = if label.is_empty() {
            library::delete(&label.id)
        } else {
            self.labels.insert(0, Saved::new(label.clone()));
            library::save(label)
        };
        if result.is_err() {
            self.status = NO_FILE.into();
        }
    }

    /// Ends the renaming of a label on the page of all labels.
    fn end_renaming(&mut self, keep: bool) {
        let Some((id, name)) = self.renaming.take().filter(|_| keep) else { return };
        let name = name.trim();
        let Some(saved) = self.labels.iter_mut().find(|saved| saved.label.id == id) else { return };
        // What is written on the label stays its name until there is another one.
        if name == saved.label.title() {
            return;
        }
        saved.label.name = name.into();
        if library::rename(&saved.label).is_err() {
            self.status = NO_FILE.into();
        }
        if self.editor.label.id == id {
            self.editor.rename(name.into());
        }
    }

    fn open_label(&mut self, label: Label) {
        self.save_label();
        self.draft = None;
        self.editor.open(label);
        self.redraw();
        self.page = Page::Editor;
    }

    fn find_label(&self, id: &str) -> Option<&Label> {
        self.labels.iter().map(|saved| &saved.label).find(|label| label.id == id)
    }

    /// Looks for printers that were paired meanwhile.
    fn find_printers(&self, context: &ComponentContext<Self>) {
        if self.page == Page::Printer || self.settings.printer.is_none() {
            context.spawn_background(|_| Message::Paired(bluetooth::paired()));
        }
    }

    fn use_printer(&mut self, printer: Device) {
        if self.settings.printer.as_ref() != Some(&printer) {
            self.settings.printer = Some(printer);
            self.save_settings();
            self.check_printer();
        }
    }

    fn print(&mut self) {
        let Some(printer) = &self.settings.printer else {
            self.page = Page::Printer;
            return;
        };
        // Drawn now, since the date can be another one than on the screen.
        let canvas = raster::draw(&self.editor.label);
        let job = Job {
            address: printer.address,
            lines: raster::lines(&canvas, self.settings.shift_right, self.settings.shift_down),
            copies: self.copies,
            density: self.settings.density,
        };
        self.tell(&Command::Print(job));
    }

    fn show_accent(&mut self) {
        let color = self.high_contrast_color.unwrap_or_else(|| configured_accent(&self.settings));
        if let Err(error) = crate::accent::set_accent(color) {
            self.status = error;
        }
    }

    fn handle(&mut self, message: Message, context: &ComponentContext<Self>) {
        match message {
            Message::Nothing => {}
            Message::Shortcut(message) => self.handle(*message, context),

            Message::Make(name) => {
                let style = label::Style::default();
                let kind = match name {
                    "Text" => Kind::Text { text: String::new(), style },
                    "Date" => Kind::Date { format: label::DateFormat::DayMonthYear, days: 0, style },
                    "Symbol" => Kind::Symbol { glyph: String::new() },
                    "QR code" => Kind::Qr { data: String::new() },
                    "Barcode" => {
                        Kind::Barcode { data: String::new(), symbology: label::Symbology::Code128, caption: true }
                    }
                    "Shape" => Kind::Shape { form: label::Form::Rounded, thickness: 3, filled: false },
                    _ => {
                        context.spawn_background(move |_| {
                            let file = rfd::FileDialog::new()
                                .set_title("Choose a picture")
                                .add_filter("Pictures", &picture::FILES)
                                .pick_file();
                            Message::PictureChosen(file.map(|file| picture::open(&file)))
                        });
                        return;
                    }
                };
                self.make(name, kind);
            }
            Message::AddDraft => {
                if let Some(draft) = self.draft.take_if(|draft| draft.visible) {
                    self.editor.accept(draft.editor);
                    self.label_changed(context);
                }
            }
            Message::CancelDraft => {
                self.draft = None;
                self.redraw();
            }
            Message::PictureChosen(None) => {}
            Message::PictureChosen(Some(Ok(kind))) => self.make("Picture", kind),
            Message::PictureChosen(Some(Err(error))) => self.status = error,
            Message::Dropped(files) => {
                context.spawn_background(move |_| {
                    Message::PicturesDropped(files.iter().map(|file| picture::open(file)).collect())
                });
            }
            Message::PicturesDropped(mut pictures) => {
                if pictures.len() == 1 {
                    return self.handle(Message::PictureChosen(pictures.pop()), context);
                }
                for picture in pictures {
                    match picture {
                        Ok(kind) => self.editor.add(kind),
                        Err(error) => self.status = error,
                    }
                }
                self.draft = None;
                self.label_changed(context);
            }
            Message::Edit(id, change) => {
                if let Some(draft) = &mut self.draft {
                    // Fields that are about to go can still report something.
                    if draft.editor.selected != Some(id) {
                        return;
                    }
                    draft.decided |= matches!(change, Change::Form(_) | Change::Format(_));
                }
                if self.active_mut().change(id, change) || self.draft.is_some() {
                    self.active_changed(context);
                }
            }
            Message::Rename(name) => {
                if self.editor.rename(name) {
                    self.label_changed(context);
                }
            }
            Message::Select(None) if self.draft.is_some() => self.handle(Message::CancelDraft, context),
            Message::Select(Some(id)) if self.draft.as_ref().is_some_and(|draft| !draft.visible) => {
                self.draft = None;
                self.editor.select(Some(id));
                self.redraw();
            }
            // These are for what is on the label.
            Message::Select(_)
            | Message::Duplicate
            | Message::Remove(_)
            | Message::Reorder(_)
            | Message::Delete
            | Message::Copy
            | Message::Cut
            | Message::Paste
                if self.draft.is_some() => {}
            Message::Select(id) => {
                self.editor.select(id);
                self.inspect();
            }
            Message::Duplicate => {
                self.editor.duplicate();
                self.label_changed(context);
            }
            Message::Remove(id) => {
                self.editor.remove(id);
                self.label_changed(context);
            }
            Message::Reorder(forward) => {
                self.editor.reorder(forward);
                self.label_changed(context);
            }
            Message::Delete => {
                if let Some(id) = self.editor.selected {
                    self.handle(Message::Remove(id), context);
                }
            }
            Message::Copy => {
                if let Some(item) = self.editor.item() {
                    self.copied = Some(item.clone());
                }
            }
            Message::Cut => {
                self.handle(Message::Copy, context);
                self.handle(Message::Delete, context);
            }
            Message::Paste => {
                if let Some(item) = self.copied.clone() {
                    self.editor.paste(item);
                    self.label_changed(context);
                }
            }
            Message::Nudge(dx, dy) => {
                if let Some(id) = self.active().selected {
                    self.handle(Message::Edit(id, Change::Move(dx, dy)), context);
                }
            }
            Message::Undo => {
                self.active_mut().undo();
                self.active_changed(context);
            }
            Message::Redo => {
                self.active_mut().redo();
                self.active_changed(context);
            }
            Message::Pointer((_, x, y)) => {
                if self.draft.as_ref().is_some_and(|draft| !draft.visible) {
                    return;
                }
                if x.is_nan() {
                    self.active_mut().release();
                    self.inspect();
                    return;
                }
                let at = |part: f64, size: i32| (part * f64::from(size)).round() as i32;
                let reach = self.reach();
                if self.active_mut().pointer(at(x, label::WIDTH), at(y, label::HEIGHT), reach) {
                    self.active_changed(context);
                } else {
                    self.inspect();
                }
            }
            Message::NewLabel => self.open_label(Label::new()),
            Message::SaveLabel => self.save_label(),
            Message::Fonts(fonts) => self.fonts = fonts,

            Message::OpenLabel(id) => {
                if let Some(label) = self.find_label(&id).cloned() {
                    self.open_label(label);
                }
            }
            Message::DuplicateLabel(id) => {
                if let Some(label) = self.find_label(&id).cloned() {
                    let name = if label.name.is_empty() { String::new() } else { format!("{} (copy)", label.name) };
                    let copy = Label { id: Label::new().id, name, ..label };
                    if library::save(&copy).is_err() {
                        self.status = NO_FILE.into();
                    }
                    self.labels.insert(0, Saved::new(copy));
                }
            }
            Message::RenameLabel(id) => {
                self.renaming = self.find_label(&id).map(Label::title).map(|title| (id, title));
            }
            Message::NewName(name) => {
                if let Some((_, current)) = &mut self.renaming {
                    // Lines can only come from the clipboard.
                    *current = name.replace(['\r', '\n'], " ");
                }
            }
            Message::NameDone(keep) => self.end_renaming(keep),
            Message::DeleteLabel(id) => self.deleting = Some(id),
            Message::DeleteDialogClosed(result) => {
                // Reported again after one of the buttons closed it.
                let Some(id) = self.deleting.take().filter(|_| result == ContentDialogResult::Primary) else {
                    return;
                };
                match library::delete(&id) {
                    Ok(()) => {
                        self.labels.retain(|saved| saved.label.id != id);
                        if self.editor.label.id == id {
                            self.saving = false;
                            self.draft = None;
                            self.editor.open(Label::new());
                            self.redraw();
                        }
                    }
                    Err(error) => self.status = error,
                }
            }

            Message::Copies(count) => self.copies = count.unwrap_or(1.0).clamp(1.0, 99.0) as u32,
            Message::Print => self.print(),
            Message::CancelPrint => self.tell(&Command::CancelPrint),
            Message::Paired(printers) => {
                self.paired = printers;
                if let ([only], None) = (self.paired.as_slice(), &self.settings.printer) {
                    let only = only.clone();
                    self.use_printer(only);
                }
            }
            Message::SetPrinter(index) => {
                if let Some(printer) = index.and_then(|index| self.paired.get(index)).cloned() {
                    self.use_printer(printer);
                }
            }
            Message::CheckPrinter => self.check_printer(),
            Message::PairPrinter => {
                if open::that("ms-settings:bluetooth").is_err() {
                    self.status = "Cannot open the Bluetooth settings of Windows".into();
                }
            }
            Message::SetDensity(density) => {
                let density = density.parse().unwrap_or(1);
                self.change(|settings| &mut settings.density, density);
            }
            Message::SetAutoOff(minutes) => {
                if let (Ok(minutes), Some(printer)) = (minutes.parse(), &self.settings.printer)
                    && self.state.printer.auto_off.is_some_and(|now| now != minutes)
                {
                    self.tell(&Command::AutoOff(printer.address, minutes));
                }
            }
            Message::MoveRight(dots) => {
                self.change(|settings| &mut settings.shift_right, dots.round() as i32);
            }
            Message::MoveDown(dots) => {
                self.change(|settings| &mut settings.shift_down, dots.round() as i32);
            }

            Message::NavSelection(tag) => {
                if let Some(page) = tag.as_deref().and_then(Page::from_tag) {
                    self.page = page;
                    self.find_printers(context);
                }
            }
            Message::Navigate(tag) => {
                if let Some(page) = Page::from_tag(tag) {
                    self.page = page;
                }
            }
            Message::PaneChanged(open) => {
                self.pane_open = open;
                self.redraw();
            }
            Message::WindowResized(size) => {
                self.window_width = size.width;
                self.screen_scale = window_state::scale();
                if self.preview_pixels != self.label_pixels() {
                    self.redraw();
                }
            }
            Message::ColorScheme(dark) => self.is_dark = dark,

            Message::State(state) => self.follow(state),
            Message::Connect => self.connect(context),
            Message::StatusExpired(round) => {
                if round == self.status_round {
                    self.status.clear();
                }
            }

            Message::SettingsTabSelected(tab) => {
                if self.settings_tab != tab {
                    self.settings_tab = tab;
                    self.status.clear();
                }
            }
            Message::SetStartWithWindows(value) => {
                if self.start_with_windows != value {
                    match startup::set(value) {
                        Ok(()) => self.start_with_windows = value,
                        Err(error) => self.status = error,
                    }
                }
            }
            Message::SetStartMinimized(value) => {
                self.change(|settings| &mut settings.start_minimized, value);
            }
            Message::SetCloseToTray(value) => {
                self.change(|settings| &mut settings.close_to_tray, value);
            }
            Message::SetMinimizeToTray(value) => {
                self.change(|settings| &mut settings.minimize_to_tray, value);
            }
            Message::SetCheckUpdates(value) => {
                self.change(|settings| &mut settings.check_updates, value);
            }
            Message::SetAutoUpdate(value) => {
                self.change(|settings| &mut settings.auto_update, value);
            }
            Message::CheckUpdates => {
                // The answer appears next to the button.
                self.update_known = true;
                self.tell(&Command::CheckUpdate);
            }
            Message::InstallUpdate => self.tell(&Command::InstallUpdate),

            Message::SetTheme(theme) => {
                if AppSettings::is_valid_theme(theme) {
                    self.change(|settings| &mut settings.theme, theme.into());
                }
            }
            Message::SetFont(font) => {
                if self.settings.font != font {
                    match apply_font(font) {
                        Ok(()) => {
                            self.change(|settings| &mut settings.font, font.into());
                        }
                        Err(error) => self.status = error,
                    }
                }
            }
            Message::SetIconLibrary(library) => {
                if self.change(|settings| &mut settings.icon_pack, library.into()) {
                    icons::select(library, &self.settings.icon_type);
                }
            }
            Message::SetIconType(kind) => {
                if icons::has_both_types(&self.settings.icon_pack)
                    && self.change(|settings| &mut settings.icon_type, kind.into())
                {
                    icons::select(&self.settings.icon_pack, kind);
                }
            }
            Message::SetAccent(color) => {
                let value = crate::color::to_hex((color.r, color.g, color.b));
                if self.settings.accent_color != value {
                    self.settings.accent_color = value;
                    self.accent_changed = true;
                    self.show_accent();
                }
            }
            Message::OpenColorPicker => {
                self.color_pick =
                    Some(AppSettings::parse_accent(&self.settings.accent_color).unwrap_or(DEFAULT_ACCENT));
            }
            Message::ColorPicked(color) => {
                self.color_pick = None;
                if let Some(color) = color {
                    self.handle(Message::SetAccent(color), context);
                }
            }
            Message::AppearanceTick(high_contrast) => {
                self.find_printers(context);
                // Should the background process ever be gone, start it again.
                if !settings::is_preview() && !window_state::is_leaving() {
                    let background = link::background();
                    if background.is_null() {
                        instance::start_background();
                    }
                    // Without one, `connect` is still trying.
                    if self.background != 0 && background as isize != self.background {
                        self.connect(context);
                    }
                }
                if std::mem::take(&mut self.accent_changed) {
                    self.save_settings();
                }
                if high_contrast != self.high_contrast_color {
                    self.high_contrast_color = high_contrast;
                    self.show_accent();
                }
                context.spawn_background(|_| {
                    std::thread::sleep(Duration::from_secs(3));
                    Message::AppearanceTick(crate::accent::high_contrast_color())
                });
            }

            Message::OpenDataFolder => {
                let opened = settings::config_path().and_then(|path| {
                    let folder = path.parent().ok_or("Cannot locate the app data folder")?;
                    std::fs::create_dir_all(folder).map_err(|_| "Cannot create the app data folder")?;
                    open::that(folder).map_err(|_| "Cannot open the app data folder".to_owned())
                });
                self.status = opened.err().unwrap_or_default();
            }
            Message::ResetPreferences => self.confirm_reset = true,
            Message::ResetDialogClosed(result) => {
                // Reported again after one of the buttons closed it.
                if !std::mem::take(&mut self.confirm_reset) || result != ContentDialogResult::Primary {
                    return;
                }
                // The printer is not a preference.
                self.settings = AppSettings { printer: self.settings.printer.take(), ..AppSettings::default() };
                self.settings_writable = true;
                self.status = "Settings restored to defaults".into();
                icons::select(&self.settings.icon_pack, &self.settings.icon_type);
                if let Err(error) = apply_font(&self.settings.font) {
                    self.status = error;
                }
                self.show_accent();
                self.save_settings();
                window_state::set_hiding(self.settings.closes_to_tray(), self.settings.minimizes_to_tray());
            }
        }
    }
}

impl Component for MainWindow {
    type Input = ();
    type Message = Message;

    fn create(_input: &(), context: &ComponentContext<Self>) -> Self {
        let loaded = settings::load();
        let settings_writable = loaded.is_ok();
        let settings_error = loaded.as_ref().err().cloned();
        let settings = loaded.unwrap_or_default();
        let font_error = apply_font(&settings.font).err();
        set_font_previews(fonts::previews());
        icons::select(&settings.icon_pack, &settings.icon_type);
        let high_contrast_color = crate::accent::high_contrast_color();
        let accent_error =
            crate::accent::set_accent(high_contrast_color.unwrap_or_else(|| configured_accent(&settings))).err();

        let preview = settings::is_preview();
        window_state::set_hiding(settings.closes_to_tray(), settings.minimizes_to_tray());
        if !preview {
            context.spawn_background(|_| Message::Connect);
            context.spawn_background(|_| Message::Paired(bluetooth::paired()));
        }
        context.spawn_background(|_| Message::Fonts(text::fonts()));
        context.spawn_background(|_| {
            // Drawn before they are needed, which takes a moment.
            editor_page::symbol_pictures();
            Message::Nothing
        });
        let labels: Vec<_> = library::load().into_iter().map(Saved::new).collect();
        let mut editor = Editor::default();
        editor.open(labels.first().map_or_else(Label::new, |saved| saved.label.clone()));
        if preview {
            editor.select(std::env::var("LTF_SELECT").ok().and_then(|id| id.parse().ok()));
        }
        context.spawn_background(|_| {
            std::thread::sleep(Duration::from_secs(3));
            Message::AppearanceTick(crate::accent::high_contrast_color())
        });

        // Debug previews can open on another page or tab, by its name in small
        // letters, or with a dialog.
        let wanted = std::env::var("LTF_START_PAGE").ok().filter(|_| preview).unwrap_or_default();
        let tab = views::SETTINGS_TABS.into_iter().map(|(name, ..)| name).find(|name| name.to_lowercase() == wanted);
        let page = Page::ALL.into_iter().find(|page| page.tag().to_lowercase() == wanted);
        let mut window = Self {
            page: if tab.is_some() || matches!(wanted.as_str(), "picker" | "reset") {
                Page::Settings
            } else {
                page.unwrap_or(Page::Editor)
            },
            pane_open: false,
            window_width: 960.0,
            is_dark: true,
            color_pick: (wanted == "picker").then_some(DEFAULT_ACCENT),
            confirm_reset: wanted == "reset",
            settings,
            settings_writable,
            status: settings_error.or(font_error).or(accent_error).unwrap_or_default(),
            expiring: String::new(),
            status_round: 0,
            start_with_windows: startup::is_enabled(),
            state: State::default(),
            background: 0,
            update_known: false,
            editor,
            draft: None,
            drafts: 0,
            screen_scale: window_state::scale(),
            looks: Vec::new(),
            copied: None,
            preview: EncodedImage::from_static(&[]),
            preview_pixels: 0,
            has_ink: false,
            item_problem: "",
            saving: false,
            labels,
            renaming: None,
            deleting: None,
            fonts: Vec::new(),
            copies: 1,
            paired: Vec::new(),
            settings_tab: tab.unwrap_or("General"),
            high_contrast_color,
            accent_changed: false,
        };
        window.redraw();
        window
    }

    fn update(&mut self, message: Message, context: &ComponentContext<Self>) {
        // These remove or disable the control that was used for them.
        let leaves = |message: &Message| {
            matches!(
                message,
                Message::Select(_)
                    | Message::Remove(_)
                    | Message::AddDraft
                    | Message::CancelDraft
                    | Message::RenameLabel(_)
                    | Message::NameDone(_)
            )
        };
        if match &message {
            Message::Shortcut(message) => leaves(message),
            Message::Undo | Message::Redo | Message::Reorder(_) => true,
            message => leaves(message),
        } {
            focus_page();
        }
        // Doing something else keeps the name that was entered.
        if matches!(
            message,
            Message::NavSelection(_)
                | Message::Navigate(_)
                | Message::NewLabel
                | Message::OpenLabel(_)
                | Message::DuplicateLabel(_)
                | Message::RenameLabel(_)
                | Message::DeleteLabel(_)
        ) {
            self.end_renaming(true);
        }
        self.handle(message, context);
        self.expire_status(context);
        window_state::accept_files(self.page == Page::Editor);
    }

    fn view(&self, _input: &(), context: &mut ViewContext<Self>) -> View {
        context.window_title(WINDOW_TITLE);
        // The color picker uses the same callback while it is open.
        if self.color_pick.is_none() {
            on_followed(context.callback(Message::Pointer));
        }
        let (editing, pressed) = (self.page == Page::Editor && self.color_pick.is_none(), context.callback(|message| message));
        let renaming = self.page == Page::Labels && self.renaming.is_some();
        on_key(move |key, focused| {
            let held = |key| unsafe { GetKeyState(i32::from(key)) } < 0;
            if renaming {
                return match key {
                    // On a button it presses that one.
                    0x0d if focused == Focused::Text => pressed.call(Message::NameDone(true)),
                    0x1b => pressed.call(Message::NameDone(false)),
                    _ => false,
                };
            }
            // Alt Gr counts as Ctrl and Alt, and writes signs.
            if !editing || held(VK_MENU) {
                return false;
            }
            let message = shortcut(key, held(VK_CONTROL), held(VK_SHIFT), focused);
            message.is_some_and(|message| pressed.call(Message::Shortcut(Box::new(message))))
        });
        context.on_window_size(context.callback(Message::WindowResized));
        context.window_visuals(
            WindowVisuals::new()
                .client_size(1200.0, 720.0)
                .constraints(WindowConstraints {
                    min_width: Some(760.0),
                    min_height: Some(480.0),
                    ..Default::default()
                })
                .theme(match self.settings.theme.as_str() {
                    "light" => WindowTheme::Light,
                    "system" => WindowTheme::System,
                    _ => WindowTheme::Dark,
                })
                .backdrop(WindowBackdrop::Mica),
        );
        context.on_color_scheme(
            context.callback(|scheme| Message::ColorScheme(scheme == ColorScheme::Dark)),
        );

        let items = Page::MENU.into_iter().map(|page| {
            KeyedView::new(
                page.tag(),
                NavigationViewItem::new()
                    .tag(page.tag())
                    .is_selected(self.page == page)
                    .slots([
                        SlotView::new(NavigationViewItemSlot::Content, page.tag()),
                        SlotView::new(NavigationViewItemSlot::Icon, page.icon().view()),
                    ]),
            )
        });

        let editing_page = self.page == Page::Editor;
        let content = ScrollViewer::new()
            .automation_id(format!("scroll-{}", self.page.tag()))
            .vertical_scroll_bar_visibility(ScrollBarVisibility::Auto)
            .horizontal_scroll_bar_visibility(ScrollBarVisibility::Disabled)
            .content(
                // Transparent instead of empty, so clicks on free space register.
                Border::new()
                    .background(Color::transparent())
                    .padding(if editing_page {
                        let side = layout::CONTENT_PADDING;
                        Thickness::new(side, side, side, widgets::CARD_GAP)
                    } else {
                        Thickness::uniform(layout::CONTENT_PADDING)
                    })
                    .content(self.page_view(context)),
            );
        // Below the part that scrolls, so it is always there.
        let bar = Border::new().grid_row(1).content(if editing_page {
            Border::new()
                .margin(Thickness::new(layout::CONTENT_PADDING, 0.0, layout::CONTENT_PADDING, 20.0))
                .content(self.print_bar(context))
        } else {
            View::empty()
        });
        let content = Grid::new()
            .rows([GridLength::STAR, GridLength::Auto])
            .children((Border::new().grid_row(0).content(content), bar));

        let settings_active = self.page == Page::Settings;
        let footer = Button::new()
            .style(ButtonStyle::Subtle)
            .automation_name(Page::Settings.tag())
            .width(if self.pane_open {
                layout::OPEN_NAVIGATION_WIDTH - 8.0
            } else {
                layout::CLOSED_NAVIGATION_WIDTH - 8.0
            })
            .height(36.0)
            .margin(Thickness::new(4.0, 2.0, 4.0, 4.0))
            .horizontal_alignment(HorizontalAlignment::Left)
            .horizontal_content_alignment(HorizontalAlignment::Left)
            .on_click(context.message(Message::Navigate(Page::Settings.tag())))
            .content(widgets::padded(
                0.0,
                StackPanel::new().orientation(Orientation::Horizontal).children((
                    Border::new()
                        .width(3.0)
                        .height(16.0)
                        .corner_radius(2.0)
                        .background(if settings_active {
                            Brush::Theme(ThemeBrush::Accent)
                        } else {
                            Brush::Solid(Color::transparent())
                        })
                        .content(View::empty()),
                    Border::new()
                        .margin(Thickness::new(8.0, 0.0, if self.pane_open { 16.0 } else { 0.0 }, 0.0))
                        .content(widgets::small_icon(Icon::Settings)),
                    widgets::middle(if self.pane_open { "Settings" } else { "" }),
                )),
            ));

        let navigation = NavigationView::new()
            .pane_display_mode(NavigationViewPaneDisplayMode::Left)
            .open_pane_length(layout::OPEN_NAVIGATION_WIDTH)
            .is_back_button_visible(NavigationViewBackButtonVisible::Collapsed)
            .is_settings_visible(false)
            .always_show_header(false)
            .is_pane_open(self.pane_open)
            .on_is_pane_open_changed(context.callback(Message::PaneChanged))
            .on_selected_tag_changed(context.callback(Message::NavSelection))
            .slots([
                SlotView::collection(NavigationViewSlot::MenuItems, items),
                SlotView::new(NavigationViewSlot::PaneFooter, footer),
                SlotView::new(NavigationViewSlot::Content, content),
            ]);
        let mut layers = vec![navigation];
        layers.extend(self.dialogs(context));
        Grid::new().keyed_children(
            layers
                .into_iter()
                .enumerate()
                // Keyed by font, which applies to new controls only.
                .map(|(index, layer)| KeyedView::new(format!("{index}-{}", self.settings.font), layer)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_do_what_the_focus_allows() {
        let is = |key, control, shift, focused, wanted: &str| {
            let found = match shortcut(key, control, shift, focused) {
                Some(Message::Undo) => "undo",
                Some(Message::Redo) => "redo",
                Some(Message::Delete) => "delete",
                Some(Message::Nudge(8, 0)) => "right 8",
                None => "",
                _ => "other",
            };
            assert_eq!(found, wanted, "{key} {focused:?}");
        };
        for focused in [Focused::Text, Focused::Page, Focused::Control] {
            is(0x5a, true, false, focused, "undo");
            is(0x5a, true, true, focused, "redo");
            is(0x59, true, false, focused, "redo");
            is(0x5a, false, false, focused, "");
            is(0x0d, false, false, focused, "");
            is(0x0d, true, false, focused, "other");
        }
        is(0x2e, false, false, Focused::Text, "");
        is(0x2e, false, false, Focused::Page, "delete");
        is(0x27, false, true, Focused::Page, "right 8");
        is(0x27, false, true, Focused::Control, "");
        is(0x56, true, false, Focused::Text, "");
    }

    #[test]
    fn window_titles_of_other_apps_are_not_taken() {
        assert!(is_window_title(WINDOW_TITLE));
        assert!(!is_window_title(&format!("{APP_NAME} Pro")));
    }
}
