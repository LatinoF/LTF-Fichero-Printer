//! The serial connection over classic Bluetooth, without a COM port.

use crate::printer::Link;
use serde::{Deserialize, Serialize};
use std::sync::Once;
use std::time::Duration;
use windows_sys::Win32::Devices::Bluetooth::{
    AF_BTH, BLUETOOTH_DEVICE_INFO, BLUETOOTH_DEVICE_SEARCH_PARAMS, BTHPROTO_RFCOMM,
    BluetoothFindDeviceClose, BluetoothFindFirstDevice, BluetoothFindNextDevice,
};
use windows_sys::Win32::Networking::WinSock::*;
use windows_sys::core::GUID;

/// A printer that is paired with this PC.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Device {
    pub name: String,
    pub address: u64,
}

/// Names the printer uses, in capitals.
const NAMES: [&str; 2] = ["FICHERO", "D11S"];

fn is_printer(name: &str) -> bool {
    let name = name.to_uppercase();
    NAMES.iter().any(|start| name.starts_with(start))
}

/// All paired printers, also while they are off.
pub fn paired() -> Vec<Device> {
    #[cfg(debug_assertions)]
    if crate::printer::fake::is_wanted() {
        return vec![Device { name: "FICHERO_0000".into(), address: 1 }];
    }
    let mut found = Vec::new();
    unsafe {
        let mut search: BLUETOOTH_DEVICE_SEARCH_PARAMS = std::mem::zeroed();
        search.dwSize = size_of::<BLUETOOTH_DEVICE_SEARCH_PARAMS>() as u32;
        search.fReturnAuthenticated = 1;
        search.fReturnRemembered = 1;
        search.fReturnConnected = 1;
        let mut device: BLUETOOTH_DEVICE_INFO = std::mem::zeroed();
        device.dwSize = size_of::<BLUETOOTH_DEVICE_INFO>() as u32;
        let handle = BluetoothFindFirstDevice(&search, &mut device);
        if handle.is_null() {
            return found;
        }
        loop {
            let length = device.szName.iter().position(|c| *c == 0).unwrap_or(device.szName.len());
            let name = String::from_utf16_lossy(&device.szName[..length]);
            if is_printer(&name) {
                found.push(Device { name, address: device.Address.Anonymous.ullLong });
            }
            if BluetoothFindNextDevice(handle, &mut device) == 0 {
                break;
            }
        }
        BluetoothFindDeviceClose(handle);
    }
    found.sort_by(|a, b| a.name.cmp(&b.name));
    found.dedup_by_key(|device| device.address);
    found
}

/// The address as Windows wants it, without the gaps Rust would leave.
#[repr(C, packed)]
struct Address {
    family: u16,
    device: u64,
    service: GUID,
    port: u32,
}

const SERIAL_PORT: GUID = GUID::from_u128(0x00001101_0000_1000_8000_00805f9b34fb);

struct Socket(SOCKET);

impl Drop for Socket {
    fn drop(&mut self) {
        unsafe {
            shutdown(self.0, SD_BOTH);
            closesocket(self.0);
        }
    }
}

/// Connects to a printer. Takes some seconds when it is off.
pub fn connect(address: u64) -> Result<Box<dyn Link>, String> {
    #[cfg(debug_assertions)]
    if crate::printer::fake::is_wanted() {
        return Ok(Box::new(crate::printer::fake::Printer::with_files()));
    }
    // Tests must never reach a real printer.
    if crate::settings::is_separate() {
        return Err("Not in a test".into());
    }
    static START: Once = Once::new();
    START.call_once(|| unsafe {
        let mut data: WSADATA = std::mem::zeroed();
        WSAStartup(0x0202, &mut data);
    });
    // The printer answers on its first channels but does not tell Windows about
    // its service, which only other models may do. While it wakes up, the first
    // attempt can fail.
    let nothing = GUID::from_u128(0);
    let mut error = 0;
    for (service, port) in [(nothing, 1), (nothing, 2), (SERIAL_PORT, 0)] {
        match open(&Address { family: AF_BTH, device: address, service, port }) {
            Ok(socket) => return Ok(Box::new(socket)),
            Err(new) => {
                crate::log::line(&format!("Channel {port} did not connect: error {new}"));
                // The first two say more than a service that is not found.
                if port != 0 || error == 0 {
                    error = new;
                }
                if matches!(new, WSAENETDOWN | WSAENETUNREACH | WSAEAFNOSUPPORT) || port == 2 && new == WSAETIMEDOUT {
                    break;
                }
            }
        }
    }
    Err(match error {
        WSAENETDOWN | WSAENETUNREACH | WSAEAFNOSUPPORT => "Bluetooth is off or missing",
        WSAEACCES | WSAECONNREFUSED => "The printer refused: pair it again",
        WSAEADDRINUSE | WSAEISCONN => "Another app uses the printer",
        _ => "Printer is off or too far away",
    }
    .into())
}

fn open(target: &Address) -> Result<Socket, WSA_ERROR> {
    unsafe {
        let handle = socket(i32::from(AF_BTH), SOCK_STREAM, BTHPROTO_RFCOMM as i32);
        if handle == INVALID_SOCKET {
            return Err(WSAGetLastError());
        }
        let socket = Socket(handle);
        let target: *const Address = target;
        if windows_sys::Win32::Networking::WinSock::connect(socket.0, target.cast(), size_of::<Address>() as i32) != 0 {
            return Err(WSAGetLastError());
        }
        Ok(socket)
    }
}

const LOST: &str = "The connection to the printer was lost";

impl Link for Socket {
    fn send(&mut self, data: &[u8]) -> Result<(), String> {
        let mut rest = data;
        while !rest.is_empty() {
            let sent = unsafe { send(self.0, rest.as_ptr(), rest.len() as i32, 0) };
            if sent <= 0 {
                return Err(LOST.into());
            }
            rest = &rest[sent as usize..];
        }
        Ok(())
    }

    fn receive(&mut self, wait: Duration) -> Result<Vec<u8>, String> {
        unsafe {
            let mut set: FD_SET = std::mem::zeroed();
            set.fd_count = 1;
            set.fd_array[0] = self.0;
            let time = TIMEVAL { tv_sec: wait.as_secs() as i32, tv_usec: wait.subsec_micros() as i32 };
            match select(0, &mut set, std::ptr::null_mut(), std::ptr::null_mut(), &time) {
                0 => return Ok(Vec::new()),
                SOCKET_ERROR => return Err(LOST.into()),
                _ => {}
            }
            let mut data = vec![0; 512];
            let length = recv(self.0, data.as_mut_ptr(), data.len() as i32, 0);
            if length <= 0 {
                return Err(LOST.into());
            }
            data.truncate(length as usize);
            Ok(data)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_printers_are_offered() {
        assert!(is_printer("FICHERO_1234") && is_printer("D11s_1234") && is_printer("Fichero 1234"));
        assert!(!is_printer("Headphones") && !is_printer(""));
    }

    #[test]
    fn the_address_has_the_size_windows_expects() {
        assert_eq!(size_of::<Address>(), 30);
    }
}
