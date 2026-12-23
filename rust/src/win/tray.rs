//! The notification-area icon and its menu.

use super::wide;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const ICON_FILE: &[u8] = include_bytes!("../../../icon/icon.ico");

/// Picks the best-sized image out of the .ico and turns it into an HICON.
fn load_icon() -> HICON {
    // SAFETY: GetSystemMetrics has no preconditions.
    let wanted = unsafe { GetSystemMetrics(SM_CXSMICON) };
    let u16_at = |i: usize| u16::from_le_bytes([ICON_FILE[i], ICON_FILE[i + 1]]);
    let u32_at = |i: usize| u32::from(u16_at(i)) | (u32::from(u16_at(i + 2)) << 16);
    let best = (0..usize::from(u16_at(4)))
        .map(|n| 6 + n * 16)
        .min_by_key(|&entry| {
            let width = match ICON_FILE[entry] {
                0 => 256,
                w => i32::from(w),
            };
            // Prefer the smallest image that is big enough.
            if width >= wanted { width - wanted } else { 1000 + wanted - width }
        });
    let Some(entry) = best else {
        return null_mut();
    };
    let (size, offset) = (u32_at(entry + 8), u32_at(entry + 12) as usize);
    let image = ICON_FILE[offset..offset + size as usize].to_vec();
    // SAFETY: the buffer holds one complete icon image of `size` bytes.
    unsafe {
        CreateIconFromResourceEx(image.as_ptr(), size, 1, 0x0003_0000, wanted, wanted, 0)
    }
}

fn copy_into(target: &mut [u16], text: &str) {
    let limit = target.len() - 1;
    for (slot, unit) in target.iter_mut().zip(text.encode_utf16().take(limit)) {
        *slot = unit;
    }
}

pub struct Tray {
    window: HWND,
    message: u32,
    icon: HICON,
}

pub enum Entry {
    Item { id: usize, text: String, checked: bool },
    Info(String),
    Separator,
}

impl Tray {
    pub fn new(window: HWND, message: u32) -> Tray {
        let tray = Tray { window, message, icon: load_icon() };
        tray.add();
        tray
    }

    fn data(&self) -> NOTIFYICONDATAW {
        // SAFETY: an all-zero NOTIFYICONDATAW is valid.
        let mut data: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = self.window;
        data.uID = 1;
        data
    }

    /// Also used to come back after Explorer restarts.
    pub fn add(&self) {
        let mut data = self.data();
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        data.uCallbackMessage = self.message;
        data.hIcon = self.icon;
        copy_into(&mut data.szTip, "OpenWhip (Rust) - click for whip");
        // SAFETY: data is fully initialised.
        unsafe { Shell_NotifyIconW(NIM_ADD, &data) };
    }

    pub fn notify(&self, text: &str) {
        let mut data = self.data();
        data.uFlags = NIF_INFO;
        copy_into(&mut data.szInfoTitle, "OpenWhip");
        copy_into(&mut data.szInfo, text);
        // SAFETY: data is fully initialised.
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
    }

    pub fn remove(&self) {
        // SAFETY: removes our own icon.
        unsafe { Shell_NotifyIconW(NIM_DELETE, &self.data()) };
    }

    /// Shows the menu at the pointer and returns the chosen id, or 0.
    pub fn menu(&self, entries: &[Entry]) -> usize {
        // SAFETY: the menu is created, shown and destroyed here.
        unsafe {
            let menu = CreatePopupMenu();
            for entry in entries {
                match entry {
                    Entry::Item { id, text, checked } => {
                        let flags = if *checked { MF_STRING | MF_CHECKED } else { MF_STRING };
                        AppendMenuW(menu, flags, *id, wide(text).as_ptr());
                    }
                    Entry::Info(text) => {
                        AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, wide(text).as_ptr());
                    }
                    Entry::Separator => {
                        AppendMenuW(menu, MF_SEPARATOR, 0, null());
                    }
                }
            }
            let mut at = POINT { x: 0, y: 0 };
            GetCursorPos(&mut at);
            // Without this the menu stays open when you click elsewhere.
            SetForegroundWindow(self.window);
            let chosen = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                at.x,
                at.y,
                0,
                self.window,
                null(),
            );
            DestroyMenu(menu);
            chosen as usize
        }
    }
}
