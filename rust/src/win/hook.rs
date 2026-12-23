//! Hold-to-whip. The mouse hook only exists while Claude or a terminal is in front, so
//! games and everything else are never touched. It has its own thread so that drawing
//! can never make the mouse stutter.

use super::input;
use crate::gesture::{Button, Effect, Gesture};
use std::cell::RefCell;
use std::ptr::null_mut;
use std::sync::mpsc;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const HOLD_MS: u32 = 170;
const MSG_CONFIGURE: u32 = WM_APP + 20;
const MSG_REPLAY: u32 = WM_APP + 21;

#[derive(Default)]
struct State {
    gesture: Gesture,
    mask: u8,
    /// The one window the hold works over.
    window: isize,
    hook: isize,
    timer: usize,
    thread: u32,
    notify: isize,
    message: u32,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

impl State {
    fn stop_timer(&mut self) {
        if self.timer != 0 {
            // SAFETY: a thread timer we created.
            unsafe { KillTimer(null_mut(), self.timer) };
            self.timer = 0;
        }
    }

    /// Tell the app to take the whip out (true) or drop it (false).
    fn notify(&self, grab: bool) {
        // SAFETY: posting to a window of this process.
        unsafe { PostMessageW(self.notify as HWND, self.message, usize::from(grab), 0) };
    }

    fn install_or_remove(&mut self) {
        // SAFETY: the hook procedure is 'static and unhooked on the thread that set it.
        unsafe {
            if self.mask != 0 && self.hook == 0 {
                let module = GetModuleHandleW(null_mut());
                self.hook = SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), module, 0) as isize;
            } else if self.mask == 0 && self.hook != 0 && self.gesture.is_idle() {
                UnhookWindowsHookEx(self.hook as HHOOK);
                self.hook = 0;
            }
        }
    }
}

fn pointer_over(window: isize, data: &MSLLHOOKSTRUCT) -> bool {
    // SAFETY: no arguments.
    if unsafe { GetForegroundWindow() } as isize != window {
        return false;
    }
    let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    // SAFETY: reads a window rectangle; no messages are sent to it.
    let ok = unsafe { GetWindowRect(window as HWND, &mut r) };
    ok != 0 && data.pt.x >= r.left && data.pt.x < r.right && data.pt.y >= r.top && data.pt.y < r.bottom
}

unsafe extern "system" fn on_mouse(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let message = wparam as u32;
    let buttons = [WM_MBUTTONDOWN, WM_MBUTTONUP, WM_XBUTTONDOWN, WM_XBUTTONUP];
    if code >= 0 && buttons.contains(&message) {
        // SAFETY: for WH_MOUSE_LL, lparam points to an MSLLHOOKSTRUCT.
        let data = unsafe { &*(lparam as *const MSLLHOOKSTRUCT) };
        if data.dwExtraInfo != input::OUR_INPUT && handle(message, data) {
            return 1; // swallowed
        }
    }
    // SAFETY: passing the event on unchanged.
    unsafe { CallNextHookEx(null_mut(), code, wparam, lparam) }
}

/// Returns true if the event must not reach the app underneath.
fn handle(message: u32, data: &MSLLHOOKSTRUCT) -> bool {
    let button = match message {
        WM_MBUTTONDOWN | WM_MBUTTONUP => Button::Middle,
        _ if data.mouseData >> 16 == 1 => Button::Back,
        _ => Button::Forward,
    };
    STATE.with_borrow_mut(|state| {
        let down = matches!(message, WM_MBUTTONDOWN | WM_XBUTTONDOWN);
        let effect = if down {
            let eligible = state.mask & button.bit() != 0 && pointer_over(state.window, data);
            state.gesture.down(button, eligible)
        } else {
            state.gesture.up(button)
        };
        match effect {
            Effect::Pass => return false,
            Effect::Wait => {
                state.stop_timer();
                // SAFETY: a thread timer; WM_TIMER arrives in our own message loop.
                state.timer = unsafe { SetTimer(null_mut(), 0, HOLD_MS, None) };
            }
            Effect::Replay(b) => {
                state.stop_timer();
                // Replay outside the hook callback.
                // SAFETY: posting to our own thread.
                unsafe { PostThreadMessageW(state.thread, MSG_REPLAY, b as usize, 0) };
            }
            Effect::Release => {
                state.stop_timer();
                state.notify(false);
            }
        }
        true
    })
}

pub struct Hook {
    thread: u32,
}

impl Hook {
    /// `message` is posted to `notify` with wparam 1 to take the whip out, 0 to drop it.
    pub fn start(notify: isize, message: u32) -> Hook {
        let (ready, id) = mpsc::channel();
        std::thread::spawn(move || run(notify, message, ready));
        Hook { thread: id.recv().unwrap_or(0) }
    }

    /// Bit mask of the buttons to watch over `window`; 0 removes the hook entirely.
    pub fn watch(&self, mask: u8, window: isize) {
        // SAFETY: posting to the hook thread's queue.
        unsafe { PostThreadMessageW(self.thread, MSG_CONFIGURE, usize::from(mask), window) };
    }
}

fn run(notify: isize, message: u32, ready: mpsc::Sender<u32>) {
    // SAFETY: an ordinary thread message loop.
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        // Creates the queue before anyone posts to it.
        PeekMessageW(&mut msg, null_mut(), 0, 0, PM_NOREMOVE);
        let thread = GetCurrentThreadId();
        STATE.with_borrow_mut(|s| {
            s.thread = thread;
            s.notify = notify;
            s.message = message;
        });
        let _ = ready.send(thread);

        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            match msg.message {
                MSG_CONFIGURE => STATE.with_borrow_mut(|s| {
                    s.mask = msg.wParam as u8;
                    s.window = msg.lParam;
                    s.install_or_remove();
                }),
                MSG_REPLAY => {
                    if let Some(button) = Button::ALL.into_iter().find(|b| *b as usize == msg.wParam) {
                        input::click(button);
                    }
                    STATE.with_borrow_mut(State::install_or_remove);
                }
                WM_TIMER => STATE.with_borrow_mut(|s| {
                    s.stop_timer();
                    if s.gesture.held_long_enough() {
                        s.notify(true);
                    }
                }),
                _ => {
                    DispatchMessageW(&msg);
                }
            }
        }
    }
}
