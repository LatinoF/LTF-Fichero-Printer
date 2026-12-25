//! The part of the app that always runs: tray icon, updates, and whatever has
//! to go on without the window. It has no user interface of its own; see
//! `link`.

use crate::events::{self, AppEvent};
use crate::link::{self, Command, State};
use crate::settings::{self, AppSettings};
use crate::printer::{Phase, Printer, Task};
use crate::{instance, log, startup, tray, update};
use std::cell::RefCell;
use std::time::Duration;
use windows_sys::Win32::{
    Foundation::{CloseHandle, HWND, LPARAM, LRESULT, WPARAM},
    System::{
        LibraryLoader::GetModuleHandleW,
        Threading::{INFINITE, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
    },
    UI::WindowsAndMessaging::*,
};

/// Tries again to show the tray icon.
const TRAY_TIMER: usize = 1;
/// Tries again to reach the window.
const WINDOW_TIMER: usize = 2;
/// Gives unused memory back once the start is over.
const MEMORY_TIMER: usize = 3;
/// Without a tray icon there must be a window by then.
const ALONE_TIMER: usize = 4;

struct Background {
    hwnd: HWND,
    settings: AppSettings,
    state: State,
    /// The state the window knows.
    told: Option<State>,
    /// The window of the app while it is open.
    window: HWND,
    /// The process of a window that did not say hello yet.
    opening: Option<std::process::Child>,
    update: Option<update::Release>,
    printer: Printer,
    /// The app ends as soon as the last label is out.
    leaving: bool,
}

thread_local! {
    static BACKGROUND: RefCell<Option<Background>> = const { RefCell::new(None) };
}

/// Runs until the app ends. `by_windows` tells a start with Windows from one
/// by the user, who gets a window anyway.
pub fn run(by_windows: bool) {
    if !instance::claim() {
        return;
    }
    log::start();
    let settings = settings::load().unwrap_or_default();
    let Some(hwnd) = create_window() else {
        log::line("The background window could not be created");
        return;
    };
    events::wake(hwnd);
    if !settings::is_separate() {
        startup::update();
    }
    let open = by_windows && !settings.start_minimized;
    if settings.check_updates {
        // After the start, so it never slows it down.
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(5));
            events::send(AppEvent::UpdateChecked(false, update::check()));
        });
    }
    let mut background = Background {
        hwnd,
        settings,
        state: State::default(),
        told: None,
        window: std::ptr::null_mut(),
        opening: None,
        update: None,
        printer: Printer::new(),
        leaving: false,
    };
    background.show_tray();
    if open {
        background.open();
    }
    BACKGROUND.set(Some(background));
    unsafe {
        SetTimer(hwnd, MEMORY_TIMER, 20_000, None);
        if !settings::TRAY {
            SetTimer(hwnd, ALONE_TIMER, 30_000, None);
        }
        let mut message: MSG = std::mem::zeroed();
        while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
            DispatchMessageW(&message);
        }
    }
}

/// A window that is never shown. It is a normal one, since Windows tells only
/// those about a new taskbar and the end of the session.
fn create_window() -> Option<HWND> {
    use windows_sys::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
    };
    let class: Vec<u16> = link::CLASS.encode_utf16().collect();
    let title: Vec<u16> = "LTF Fichero Printer background\0".encode_utf16().collect();
    unsafe {
        // For a tray icon in the right size.
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let module = GetModuleHandleW(std::ptr::null());
        let mut description: WNDCLASSW = std::mem::zeroed();
        description.lpfnWndProc = Some(procedure);
        description.hInstance = module;
        description.lpszClassName = class.as_ptr();
        RegisterClassW(&description);
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            module,
            std::ptr::null(),
        );
        (!hwnd.is_null()).then_some(hwnd)
    }
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        events::WAKE => handle_events(),
        // Only noted here: this can come in the middle of something else.
        WM_COPYDATA => {
            return match unsafe { link::receive::<Command>(lparam) } {
                Some(command) => {
                    events::send(AppEvent::Command(command));
                    1
                }
                None => 0,
            };
        }
        WM_TIMER => events::send(AppEvent::Timer(wparam)),
        link::SHOW => events::send(AppEvent::Tray(tray::Event::Open)),
        tray::MESSAGE => {
            if let Some(event) = tray::clicked(hwnd, lparam) {
                events::send(AppEvent::Tray(event));
            }
        }
        // Windows shuts down or the user signs out: the app is ended right
        // after this. Undo here what must not outlive it.
        WM_ENDSESSION => {}
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        _ if msg == tray::taskbar_created() => tray::restore(hwnd),
        _ => return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
    0
}

fn handle_events() {
    while let Some(event) = events::next() {
        let busy = BACKGROUND.with(|background| match background.try_borrow_mut() {
            Ok(mut background) => {
                if let Some(background) = background.as_mut() {
                    background.handle(event);
                    background.tell_window();
                }
                None
            }
            Err(_) => Some(event),
        });
        if let Some(event) = busy {
            events::put_back(event);
            return;
        }
    }
}

impl Background {
    fn handle(&mut self, event: AppEvent) {
        match event {
            AppEvent::Tray(tray::Event::Open) => self.open(),
            AppEvent::Tray(tray::Event::Exit) => self.exit(),
            AppEvent::Command(command) => self.obey(command),
            AppEvent::WindowEnded(window) => {
                // Nothing would be left to end the app with.
                if !settings::TRAY && window == self.window as isize {
                    self.exit();
                }
            }
            AppEvent::Timer(id) => {
                unsafe { KillTimer(self.hwnd, id) };
                match id {
                    TRAY_TIMER => self.show_tray(),
                    MEMORY_TIMER => release_memory(),
                    ALONE_TIMER if self.window.is_null() => self.exit(),
                    _ => {}
                }
            }
            AppEvent::UpdateChecked(asked, result) => self.update_checked(asked, result),
            AppEvent::UpdateReady(result) => {
                self.state.update_busy = false;
                if let Err(error) = result.and_then(|file| self.restart_into_update(&file)) {
                    self.state.update_note = error;
                }
                self.release_memory_soon();
            }
            AppEvent::Printer(status) => {
                self.state.printer = status;
                if self.leaving && !self.state.printer.is_busy() {
                    self.exit();
                }
            }
        }
    }

    fn give(&mut self, task: Task) {
        self.printer.send(task, |status| events::send(AppEvent::Printer(status)));
    }

    fn obey(&mut self, command: Command) {
        match command {
            Command::Hello(window) => {
                self.window = window as HWND;
                self.leaving = false;
                self.opening = None;
                self.told = None;
                watch(self.window);
            }
            Command::Settings(settings) => self.settings = *settings,
            Command::CheckUpdate => {
                if !std::mem::replace(&mut self.state.update_busy, true) {
                    self.state.update_note = "Checking for updates…".into();
                    std::thread::spawn(|| events::send(AppEvent::UpdateChecked(true, update::check())));
                }
            }
            Command::InstallUpdate => self.install_update(),
            Command::CheckPrinter(address) => self.give(Task::Check(address)),
            Command::AutoOff(address, minutes) => self.give(Task::AutoOff(address, minutes)),
            Command::Print(job) => {
                // Known at once, so closing the window does not end the app before.
                self.state.printer.phase = Phase::Printing { done: 0, total: job.copies };
                self.give(Task::Print(job));
            }
            Command::CancelPrint => self.printer.cancel(),
            Command::Exit => self.exit(),
        }
    }

    fn show_tray(&self) {
        if settings::TRAY && !tray::show(self.hwnd) {
            // The taskbar may not be ready yet right after signing in.
            unsafe { SetTimer(self.hwnd, TRAY_TIMER, 3000, None) };
        }
    }

    /// Tells the window what changed since the last time.
    fn tell_window(&mut self) {
        if self.window.is_null() || self.told.as_ref() == Some(&self.state) {
            return;
        }
        if link::send(self.window, &self.state) {
            self.told = Some(self.state.clone());
        } else if unsafe { IsWindow(self.window) } == 0 {
            self.window = std::ptr::null_mut();
        } else {
            // Busy: as soon as it can.
            unsafe { SetTimer(self.hwnd, WINDOW_TIMER, 500, None) };
        }
    }

    fn window_open(&self) -> bool {
        !self.window.is_null() && unsafe { IsWindow(self.window) } != 0
    }

    /// Opens the window, or brings it to the front.
    fn open(&mut self) {
        // One that fades out is not visible: the new one waits for its end.
        if self.window_open() && unsafe { IsWindowVisible(self.window) } != 0 {
            instance::bring_to_front(self.window);
            return;
        }
        // A second click while it starts.
        if self.opening.as_mut().is_some_and(|window| matches!(window.try_wait(), Ok(None))) {
            return;
        }
        let opened = std::env::current_exe().and_then(|app| std::process::Command::new(app).spawn());
        match opened {
            Ok(window) => {
                unsafe { AllowSetForegroundWindow(window.id()) };
                self.opening = Some(window);
            }
            Err(error) => log::line(&format!("The window could not be opened: {error}")),
        }
    }

    /// Closes the window and waits for its process, for a moment.
    fn close_window(&mut self) {
        if !self.window_open() {
            return;
        }
        unsafe {
            let mut id = 0;
            GetWindowThreadProcessId(self.window, &mut id);
            let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, id);
            PostMessageW(self.window, link::LEAVE, 0, 0);
            if !process.is_null() {
                WaitForSingleObject(process, 5000);
                CloseHandle(process);
            }
        }
        self.window = std::ptr::null_mut();
    }

    fn exit(&mut self) {
        // Labels that were sent are still printed.
        if self.state.printer.is_busy() {
            self.leaving = true;
            return;
        }
        if self.window_open() {
            unsafe { PostMessageW(self.window, link::LEAVE, 0, 0) };
        }
        tray::remove(self.hwnd);
        unsafe { DestroyWindow(self.hwnd) };
    }

    fn update_checked(&mut self, asked: bool, result: Result<Option<update::Release>, String>) {
        self.state.update_busy = false;
        match result {
            Ok(Some(release)) => {
                self.state.update_note = format!("Version {} is available", release.version);
                self.state.update = Some(release.version.clone());
                self.update = Some(release);
                if !asked && self.settings.auto_update {
                    self.install_update();
                }
            }
            Ok(None) => {
                self.update = None;
                self.state.update = None;
                // Nobody asked, so nothing to answer.
                if asked {
                    self.state.update_note = "You have the latest version".into();
                }
            }
            Err(error) => self.state.update_note = error,
        }
        self.release_memory_soon();
    }

    fn install_update(&mut self) {
        // The new version cannot take over a print.
        if self.state.printer.is_busy() {
            self.state.update_note = "The printer is busy: try again when it is done".into();
            return;
        }
        let Some(release) = self.update.clone().filter(|_| !self.state.update_busy) else {
            return;
        };
        let Ok(executable) = std::env::current_exe() else {
            self.state.update_note = "Cannot locate the app to update it".into();
            return;
        };
        self.state.update_busy = true;
        self.state.update_note = format!("Downloading version {}…", release.version);
        std::thread::spawn(move || {
            events::send(AppEvent::UpdateReady(update::download(&release, &executable)));
        });
    }

    /// Puts the downloaded version in place and starts it as this one is now:
    /// with the window if it is open, otherwise in the tray.
    fn restart_into_update(&mut self, downloaded: &std::path::Path) -> Result<(), String> {
        let app = std::env::current_exe().map_err(|_| "Cannot locate the app to update it")?;
        update::install(downloaded, &app)?;
        let mut command = std::process::Command::new(&app);
        command.arg(update::ARGUMENT).arg(std::process::id().to_string());
        if self.window_open() {
            self.close_window();
        } else {
            command.arg(update::HIDDEN);
        }
        let started = command
            .spawn()
            .map_err(|_| "The update is installed. Close and start the app again to use it.")?;
        unsafe { AllowSetForegroundWindow(started.id()) };
        self.exit();
        Ok(())
    }

    fn release_memory_soon(&self) {
        unsafe { SetTimer(self.hwnd, MEMORY_TIMER, 5000, None) };
    }
}

/// Reports the end of the window's process, also when it crashed.
fn watch(window: HWND) {
    if settings::TRAY {
        return;
    }
    let mut id = 0;
    unsafe { GetWindowThreadProcessId(window, &mut id) };
    let window = window as isize;
    std::thread::spawn(move || {
        unsafe {
            let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, id);
            if !process.is_null() {
                WaitForSingleObject(process, INFINITE);
                CloseHandle(process);
            }
        }
        events::send(AppEvent::WindowEnded(window));
    });
}

/// Hands the memory the process is not using back to Windows: its working
/// set shrinks to what it touches next.
fn release_memory() {
    use windows_sys::Win32::System::{
        Memory::{GetProcessHeaps, HeapCompact},
        Threading::{GetCurrentProcess, SetProcessWorkingSetSize},
    };
    unsafe {
        // Free blocks at the end of each heap go back first.
        let mut heaps = [std::ptr::null_mut(); 64];
        let count = GetProcessHeaps(heaps.len() as u32, heaps.as_mut_ptr()) as usize;
        for heap in heaps.iter().take(count.min(heaps.len())) {
            HeapCompact(*heap, 0);
        }
        SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}
