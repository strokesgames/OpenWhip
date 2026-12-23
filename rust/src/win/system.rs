//! Start with Windows, opening the settings file, and only running once.

use super::wide;
use std::path::Path;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const VALUE: &str = "OpenWhip";

/// False if another copy is already running. The mutex lives until the process exits.
pub fn claim_single_instance(name: &str) -> bool {
    // SAFETY: a named mutex with default security.
    unsafe {
        let handle = CreateMutexW(null(), 0, wide(name).as_ptr());
        !handle.is_null() && GetLastError() != ERROR_ALREADY_EXISTS
    }
}

pub fn starts_with_windows() -> bool {
    // SAFETY: asks only whether the value exists.
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(RUN_KEY).as_ptr(),
            wide(VALUE).as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            null_mut(),
            null_mut(),
        ) == 0
    }
}

pub fn set_starts_with_windows(on: bool) {
    let (key, value) = (wide(RUN_KEY), wide(VALUE));
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let command = wide(&format!("\"{}\"", exe.display()));
    // SAFETY: writes or removes one value under the current user's Run key.
    unsafe {
        if on {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                value.as_ptr(),
                REG_SZ,
                command.as_ptr().cast(),
                (command.len() * 2) as u32,
            );
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr());
        }
    }
}

pub fn edit_file(path: &Path) {
    let file = wide(&format!("\"{}\"", path.display()));
    // SAFETY: all strings are NUL-terminated and live through the call.
    unsafe {
        ShellExecuteW(
            null_mut(),
            wide("open").as_ptr(),
            wide("notepad.exe").as_ptr(),
            file.as_ptr(),
            null(),
            SW_SHOWNORMAL,
        );
    }
}
