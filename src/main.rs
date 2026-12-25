#![windows_subsystem = "windows"]
mod accent;
mod background;
mod bluetooth;
mod codes;
mod color;
mod editor;
mod events;
mod fonts;
mod instance;
mod label;
mod layout;
mod library;
mod link;
mod log;
mod picture;
mod printer;
mod raster;
mod settings;
mod startup;
mod text;
mod tray;
mod ui;
mod update;
mod window_state;

/// Write what stopped the app to crash.log in its data folder, and say so,
/// since the app has no console to show it in.
fn report_panics() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let text = format!(
            "{} — version {} — thread {}\n{info}\n{}\n\n",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|time| time.as_secs())
                .unwrap_or_default(),
            env!("CARGO_PKG_VERSION"),
            std::thread::current().name().unwrap_or("unnamed"),
            std::backtrace::Backtrace::force_capture()
        );
        let log = settings::config_path().ok().map(|path| path.with_file_name("crash.log"));
        if let Some(log) = &log
            && let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(log)
        {
            let _ = std::io::Write::write_all(&mut file, text.as_bytes());
        }
        if std::thread::current().name() == Some("main") {
            let message: Vec<u16> = format!(
                "LTF Fichero Printer stopped because of an error:\n\n{info}\n\nDetails are in {}\0",
                log.as_ref().map_or("crash.log".into(), |log| log.display().to_string())
            )
            .encode_utf16()
            .collect();
            let title: Vec<u16> = "LTF Fichero Printer\0".encode_utf16().collect();
            unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW(
                    std::ptr::null_mut(),
                    message.as_ptr(),
                    title.as_ptr(),
                    windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONERROR,
                );
            }
        }
        default(info);
    }));
}

/// After an update, the new copy starts while the old one is still closing.
fn wait_for_previous() {
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
    };
    let mut arguments = std::env::args().skip_while(|argument| argument != update::ARGUMENT).skip(1);
    if let Some(id) = arguments.next().and_then(|value| value.parse::<u32>().ok()) {
        unsafe {
            let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, id);
            if !process.is_null() {
                WaitForSingleObject(process, 15_000);
                CloseHandle(process);
            }
        }
    }
}

fn main() {
    wait_for_previous();
    report_panics();
    if !settings::is_preview() {
        if let Ok(executable) = std::env::current_exe() {
            update::clean_up(&executable);
        }
        if instance::runs_in_background() {
            background::run(std::env::args().any(|argument| argument == startup::ARGUMENT));
            return;
        }
        if !instance::claim_window() {
            return;
        }
        log::join();
    }
    if let Some(last) = window_state::load() {
        windows_reactor::set_window_placement(last.left, last.top, last.right, last.bottom, last.maximized);
    }
    match windows_reactor::App::run_component::<ui::MainWindow>(()) {
        Ok(()) if window_state::ends_app() && !settings::is_preview() => {
            link::send(link::background(), &link::Command::Exit);
        }
        Ok(()) => {}
        Err(error) => log::line(&format!("The window could not start: {error}")),
    }
}
