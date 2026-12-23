//! Which window is in front, and pressing keys in it.

use crate::gesture::Button;
use crate::replies;
use crate::striker::{Key, Keyboard};
use windows_sys::Win32::Foundation::{CloseHandle, HWND};
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetForegroundWindow, GetWindowThreadProcessId, IsIconic, IsWindow,
    SetForegroundWindow, ShowWindow, SW_RESTORE,
};

/// Marks the clicks we replay, so our own mouse hook lets them through.
pub const OUR_INPUT: usize = 0x0057_4850;

#[derive(Clone, Debug)]
pub struct Window {
    pub id: isize,
    pub app: String,
    pub class: String,
    /// Belongs to this process.
    pub own: bool,
}

fn process_name(pid: u32) -> String {
    let mut buffer = [0u16; 1024];
    let mut size = buffer.len() as u32;
    // SAFETY: the buffer and its length are passed together; the handle is closed below.
    let ok = unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return String::new();
        }
        let ok = QueryFullProcessImageNameW(process, 0, buffer.as_mut_ptr(), &mut size);
        CloseHandle(process);
        ok
    };
    if ok == 0 {
        return String::new();
    }
    let path = String::from_utf16_lossy(&buffer[..size as usize]);
    let file = path.rsplit('\\').next().unwrap_or_default();
    file.strip_suffix(".exe").or(file.strip_suffix(".EXE")).unwrap_or(file).to_string()
}

pub fn describe(id: isize) -> Option<Window> {
    let hwnd = id as HWND;
    let mut pid = 0;
    let mut class = [0u16; 256];
    // SAFETY: both functions tolerate stale handles and write within the given buffers.
    let length = unsafe {
        if IsWindow(hwnd) == 0 {
            return None;
        }
        GetWindowThreadProcessId(hwnd, &mut pid);
        GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32)
    };
    Some(Window {
        id,
        app: process_name(pid),
        class: String::from_utf16_lossy(&class[..length.max(0) as usize]),
        own: pid == std::process::id(),
    })
}

pub fn foreground_id() -> Option<isize> {
    // SAFETY: no arguments.
    let hwnd = unsafe { GetForegroundWindow() };
    (!hwnd.is_null()).then_some(hwnd as isize)
}

pub fn activate(id: isize) {
    let hwnd = id as HWND;
    // SAFETY: stale handles are rejected by these functions.
    unsafe {
        if IsWindow(hwnd) == 0 {
            return;
        }
        if IsIconic(hwnd) != 0 {
            ShowWindow(hwnd, SW_RESTORE);
        }
        SetForegroundWindow(hwnd);
    }
}

fn send(inputs: &[INPUT]) {
    if !inputs.is_empty() {
        // SAFETY: pointer and count come from the same slice.
        unsafe {
            SendInput(inputs.len() as u32, inputs.as_ptr(), size_of::<INPUT>() as i32);
        }
    }
}

fn key_input(vk: u16, scan: u16, flags: u32) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: OUR_INPUT },
        },
    }
}

fn mouse_input(flags: u32, data: u32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: data,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: OUR_INPUT,
            },
        },
    }
}

/// Perform the ordinary click we held back while deciding whether it was a hold.
pub fn click(button: Button) {
    let (down, up, data) = match button {
        Button::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, 0),
        Button::Back => (MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, 1),
        Button::Forward => (MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, 2),
    };
    send(&[mouse_input(down, data), mouse_input(up, data)]);
}

/// Types into whatever has focus, so callers check the foreground window first.
#[derive(Default)]
pub struct Desktop {
    mark: replies::Mark,
}

impl Keyboard for Desktop {
    fn foreground(&mut self) -> Option<isize> {
        foreground_id()
    }

    fn activate(&mut self, window: isize) {
        activate(window);
    }

    fn press(&mut self, key: Key) {
        let vk = match key {
            Key::Escape => VK_ESCAPE,
            Key::Enter => VK_RETURN,
        };
        // SAFETY: pure lookup.
        let scan = unsafe { MapVirtualKeyW(u32::from(vk), MAPVK_VK_TO_VSC) } as u16;
        send(&[key_input(vk, scan, 0), key_input(vk, scan, KEYEVENTF_KEYUP)]);
    }

    /// Sends characters directly, so it works on any keyboard layout.
    fn type_text(&mut self, text: &str) {
        let inputs: Vec<INPUT> = text
            .encode_utf16()
            .flat_map(|unit| {
                [
                    key_input(0, unit, KEYEVENTF_UNICODE),
                    key_input(0, unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP),
                ]
            })
            .collect();
        send(&inputs);
    }

    fn modifiers_down(&mut self) -> bool {
        [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN]
            .into_iter()
            // SAFETY: reads key state only.
            .any(|vk| unsafe { GetAsyncKeyState(i32::from(vk)) } < 0)
    }

    fn wait(&mut self, ms: u64) {
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }

    fn mark_log(&mut self) {
        if let Some(dir) = replies::default_dir() {
            self.mark = replies::mark(&dir);
        }
    }

    fn replied(&mut self, phrase: &str) -> bool {
        replies::default_dir().is_some_and(|dir| replies::replied(&dir, &self.mark, phrase))
    }
}
