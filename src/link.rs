//! The app runs as two processes. The small one in the background owns the
//! tray icon, the updates, and all work that goes on without the window. The
//! window is a process of its own that ends when it is closed, so none of its
//! memory stays behind. They talk through window messages.

use crate::printer::{Job, Status};
use crate::settings::AppSettings;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM},
    System::DataExchange::COPYDATASTRUCT,
    UI::WindowsAndMessaging::{
        FindWindowW, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_APP, WM_COPYDATA,
    },
};

/// Asks a window to come to the front.
pub const SHOW: u32 = WM_APP + 0x393;
/// Asks the window to close because the whole app ends.
pub const LEAVE: u32 = WM_APP + 0x394;

/// From the window to the background.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Command {
    /// The window is there, with its handle.
    Hello(isize),
    Settings(Box<AppSettings>),
    CheckUpdate,
    InstallUpdate,
    /// Connects to the printer with this address and looks how it is.
    CheckPrinter(u64),
    /// Minutes until the printer turns itself off.
    AutoOff(u64, u16),
    Print(Job),
    CancelPrint,
    Exit,
}

/// From the background to the window, after every change.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct State {
    /// Version of the update that can be installed.
    pub update: Option<String>,
    /// A check or a download of an update is running.
    pub update_busy: bool,
    /// Result of the last update check.
    pub update_note: String,
    pub printer: Status,
}

/// Class of the background window.
pub const CLASS: &str = "LTF.Fichero.Printer.Background\0";
const MARK: usize = 0x4c54_5353;

/// The background window, null while it does not run.
pub fn background() -> HWND {
    let class: Vec<u16> = CLASS.encode_utf16().collect();
    unsafe { FindWindowW(class.as_ptr(), std::ptr::null()) }
}

/// Hands data to the other process. False when it did not take it.
pub fn send(window: HWND, data: &impl Serialize) -> bool {
    let Ok(text) = serde_json::to_vec(data) else { return false };
    let package = COPYDATASTRUCT {
        dwData: MARK,
        cbData: text.len() as u32,
        lpData: text.as_ptr() as *mut _,
    };
    let mut taken = 0;
    !window.is_null()
        && unsafe {
            SendMessageTimeoutW(
                window,
                WM_COPYDATA,
                0,
                (&raw const package) as LPARAM,
                SMTO_ABORTIFHUNG,
                1000,
                &mut taken,
            )
        } != 0
        && taken == 1
}

/// Reads what a `WM_COPYDATA` message brought.
///
/// # Safety
///
/// `lparam` must be the one of such a message.
pub unsafe fn receive<T: DeserializeOwned>(lparam: LPARAM) -> Option<T> {
    let package = unsafe { (lparam as *const COPYDATASTRUCT).as_ref() }?;
    if package.dwData != MARK || package.lpData.is_null() {
        return None;
    }
    let text = unsafe { std::slice::from_raw_parts(package.lpData.cast::<u8>(), package.cbData as usize) };
    serde_json::from_slice(text).ok()
}
