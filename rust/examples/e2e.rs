//! End-to-end check of the real openwhip.exe. It drives the mouse for a few seconds and
//! only ever types into its own test window (class "mintty", which counts as a terminal).
//! It stops as soon as that window loses focus.
//!
//!     cargo build --release && cargo run --release --example e2e

use openwhip::win::{canvas, input, sound::Sounds, wide};
use std::process::{Child, Command};
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Graphics::GdiPlus::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

#[derive(Default)]
struct Seen {
    escapes: u32,
    middle_downs: u32,
    middle_ups: u32,
}

fn pump(ms: u64, seen: &mut Seen) {
    let end = Instant::now() + Duration::from_millis(ms);
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    while Instant::now() < end {
        unsafe {
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                match msg.message {
                    WM_KEYDOWN if msg.wParam == VK_ESCAPE as usize => seen.escapes += 1,
                    WM_MBUTTONDOWN => seen.middle_downs += 1,
                    WM_MBUTTONUP => seen.middle_ups += 1,
                    _ => {}
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn mouse(flags: u32) {
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT { dx: 0, dy: 0, mouseData: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 },
        },
    };
    unsafe { SendInput(1, &input, size_of::<INPUT>() as i32) };
}

fn key(vk: u16, flags: u32) {
    let input = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 },
        },
    };
    unsafe { SendInput(1, &input, size_of::<INPUT>() as i32) };
}

fn overlay_visible() -> bool {
    unsafe {
        let w = FindWindowW(wide("OpenWhipOverlay").as_ptr(), null());
        !w.is_null() && IsWindowVisible(w) != 0
    }
}

fn process_stats(pid: u32) -> String {
    let script = format!(
        "$p = Get-Process -Id {pid}; '{{0:N1}} MB working set, {{1:N1}} MB private, {{2:N2}} s CPU total' -f ($p.WorkingSet64/1MB), ($p.PrivateMemorySize64/1MB), $p.CPU"
    );
    let out = Command::new("powershell").args(["-NoProfile", "-Command", &script]).output();
    out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
}

/// Copies just the test window's area of the screen, overlay included.
fn screenshot(area: RECT, path: &str) {
    const PNG: windows_sys::core::GUID =
        windows_sys::core::GUID::from_u128(0x557cf406_1a04_11d3_9a73_0000f81ef32e);
    unsafe {
        let (w, h) = (area.right - area.left, area.bottom - area.top);
        let screen = GetDC(null_mut());
        let dc = CreateCompatibleDC(screen);
        let bitmap = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(dc, bitmap);
        BitBlt(dc, 0, 0, w, h, screen, area.left, area.top, SRCCOPY | CAPTUREBLT);
        SelectObject(dc, old);
        let mut image = null_mut();
        GdipCreateBitmapFromHBITMAP(bitmap, null_mut(), &mut image);
        GdipSaveImageToFile(image.cast(), wide(path).as_ptr(), &PNG, null());
        GdipDisposeImage(image.cast());
        DeleteObject(bitmap);
        DeleteDC(dc);
        ReleaseDC(null_mut(), screen);
    }
}

macro_rules! require {
    ($ok:expr, $step:expr) => {
        if !$ok {
            let who = input::foreground_id().and_then(input::describe);
            println!("STOPPED at '{}': focus is on {:?}", $step, who.map(|w| (w.app, w.class)));
            return;
        }
    };
}

struct Running(Child);
impl Drop for Running {
    fn drop(&mut self) {
        mouse(MOUSEEVENTF_MIDDLEUP);
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn main() {
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    canvas::startup();
    let mut sounds = Sounds::default();
    sounds.load();
    println!("sounds loaded: {} of 5", sounds.count());
    drop(sounds);
    let out = std::env::args().nth(1).unwrap_or_else(|| ".".into());

    let (window, edit, area) = unsafe {
        let instance = GetModuleHandleW(null());
        let class = wide("mintty");
        let mut info: WNDCLASSW = std::mem::zeroed();
        info.lpfnWndProc = Some(DefWindowProcW);
        info.hInstance = instance;
        info.lpszClassName = class.as_ptr();
        info.hbrBackground = GetStockObject(DKGRAY_BRUSH) as HBRUSH;
        RegisterClassW(&info);
        let window = CreateWindowExW(
            WS_EX_TOPMOST,
            class.as_ptr(),
            wide("OpenWhip test window").as_ptr(),
            WS_POPUP | WS_VISIBLE,
            200,
            100,
            1100,
            800,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        let edit = CreateWindowExW(
            0,
            wide("EDIT").as_ptr(),
            null(),
            WS_CHILD | WS_VISIBLE | (ES_MULTILINE | ES_WANTRETURN) as u32,
            20,
            700,
            1060,
            80,
            window,
            null_mut(),
            instance,
            null(),
        );
        let mut area: RECT = std::mem::zeroed();
        GetWindowRect(window, &mut area);
        (window, edit, area)
    };
    let mut seen = Seen::default();
    let home = (area.left + 650, area.top + 500);
    let focused = || unsafe { GetForegroundWindow() } == window;
    let text = |edit: HWND| {
        let mut buffer = [0u16; 512];
        let n = unsafe { GetWindowTextW(edit, buffer.as_mut_ptr(), 512) };
        String::from_utf16_lossy(&buffer[..n as usize])
    };

    // Clicking our own topmost window is the reliable way to get focus.
    unsafe { SetCursorPos(area.left + 100, area.top + 740) };
    pump(200, &mut seen);
    mouse(MOUSEEVENTF_LEFTDOWN);
    mouse(MOUSEEVENTF_LEFTUP);
    pump(300, &mut seen);
    unsafe { SetFocus(edit) };
    require!(focused(), "start");

    let config = std::env::temp_dir().join("openwhip-e2e.json");
    std::fs::write(
        &config,
        r#"{"phrases":["GO FASTER ünï"],"sound":true,"volume":0,"cooldownMs":500,"hotkey":"Control+Alt+F9"}"#,
    )
    .unwrap();
    let exe = std::env::current_exe().unwrap().parent().unwrap().parent().unwrap().join("openwhip.exe");
    let app = Running(Command::new(exe).env("OPENWHIP_CONFIG", &config).spawn().unwrap());
    let pid = app.0.id();
    pump(1500, &mut seen);
    println!("idle:      {}", process_stats(pid));
    require!(focused(), "idle");

    // 1. A quick middle click still reaches the app.
    unsafe { SetCursorPos(home.0, home.1) };
    pump(100, &mut seen);
    seen = Seen::default();
    mouse(MOUSEEVENTF_MIDDLEDOWN);
    pump(40, &mut seen);
    mouse(MOUSEEVENTF_MIDDLEUP);
    pump(400, &mut seen);
    println!(
        "quick click: downs={} ups={} whip shown={}",
        seen.middle_downs, seen.middle_ups, overlay_visible()
    );

    // 2. Holding takes the whip out; flicking sends the message.
    require!(focused(), "before hold");
    seen = Seen::default();
    mouse(MOUSEEVENTF_MIDDLEDOWN);
    pump(900, &mut seen);
    println!("hold: whip shown={} click leaked through={}", overlay_visible(), seen.middle_downs > 0);
    assert!(text(edit).is_empty(), "typed before any flick");
    let glide = |from: (i32, i32), to: (i32, i32), seen: &mut Seen| {
        for i in 1..=8 {
            unsafe {
                SetCursorPos(from.0 + (to.0 - from.0) * i / 8, from.1 + (to.1 - from.1) * i / 8)
            };
            pump(14, seen);
        }
    };
    let away = (home.0 - 450, home.1 + 120);
    glide(home, away, &mut seen);
    glide(away, home, &mut seen);
    pump(60, &mut seen);
    screenshot(area, &format!("{out}\\whip.png"));
    pump(900, &mut seen);
    println!("after flick: escape presses={} text={:?}", seen.escapes, text(edit));
    println!("whipping:  {}", process_stats(pid));

    // Sustained swinging, to see what it costs.
    let cpu = |pid| {
        process_stats(pid)
            .split(", ")
            .nth(2)
            .and_then(|s| s.split(' ').next())
            .and_then(|s| s.parse::<f32>().ok())
            .unwrap_or(0.0)
    };
    let before = cpu(pid);
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(5) {
        require!(focused(), "while swinging");
        glide(home, away, &mut seen);
        glide(away, home, &mut seen);
    }
    let used = (cpu(pid) - before) / start.elapsed().as_secs_f32() * 100.0;
    println!("swinging nonstop: {used:.0}% of one CPU core, {} messages typed", text(edit).lines().count());

    // 3. Letting go drops it.
    mouse(MOUSEEVENTF_MIDDLEUP);
    pump(3500, &mut seen);
    println!("released: whip shown={}", overlay_visible());

    // 4. Toggle mode (what the hotkey and tray do), then click to put it down.
    require!(focused(), "after release");
    let hotkey = [VK_CONTROL, VK_MENU, VK_F9];
    for vk in hotkey {
        key(vk, 0);
    }
    for vk in hotkey.into_iter().rev() {
        key(vk, KEYEVENTF_KEYUP);
    }
    pump(600, &mut seen);
    println!("hotkey: whip shown={}", overlay_visible());
    mouse(MOUSEEVENTF_LEFTDOWN);
    mouse(MOUSEEVENTF_LEFTUP);
    pump(3500, &mut seen);
    println!("clicked: whip shown={} still focused={}", overlay_visible(), focused());
    println!("idle again: {}", process_stats(pid));
    pump(5000, &mut seen);
    println!("5 s later:  {}", process_stats(pid));

    // 5. In any other program the button is left completely alone.
    let other = unsafe {
        let instance = GetModuleHandleW(null());
        let class = wide("SomeGame");
        let mut info: WNDCLASSW = std::mem::zeroed();
        info.lpfnWndProc = Some(DefWindowProcW);
        info.hInstance = instance;
        info.lpszClassName = class.as_ptr();
        info.hbrBackground = GetStockObject(GRAY_BRUSH) as HBRUSH;
        RegisterClassW(&info);
        CreateWindowExW(
            WS_EX_TOPMOST, class.as_ptr(), class.as_ptr(), WS_POPUP | WS_VISIBLE,
            200, 100, 1100, 800, null_mut(), null_mut(), instance, null(),
        )
    };
    unsafe { SetCursorPos(home.0, home.1) };
    pump(200, &mut seen);
    mouse(MOUSEEVENTF_LEFTDOWN);
    mouse(MOUSEEVENTF_LEFTUP);
    pump(400, &mut seen);
    require!(unsafe { GetForegroundWindow() } == other, "second window");
    seen = Seen::default();
    mouse(MOUSEEVENTF_MIDDLEDOWN);
    pump(600, &mut seen);
    println!("other app, held: whip shown={} got the press={}", overlay_visible(), seen.middle_downs == 1);
    mouse(MOUSEEVENTF_MIDDLEUP);
    pump(200, &mut seen);

    // 6. The tray menu (opened the way a right-click on the icon does it).
    let controller = unsafe { FindWindowW(wide("OpenWhipController").as_ptr(), null()) };
    unsafe { PostMessageW(controller, WM_APP + 1, 0, WM_RBUTTONUP as isize) };
    pump(700, &mut seen);
    screenshot(area, &format!("{out}\\menu.png"));
    key(VK_ESCAPE, 0);
    key(VK_ESCAPE, KEYEVENTF_KEYUP);
    pump(300, &mut seen);
    unsafe { DestroyWindow(other) };

    println!("saved config: {}", std::fs::read_to_string(&config).unwrap().replace(['\n', ' '], ""));

    drop(app);
    unsafe { DestroyWindow(window) };
}
