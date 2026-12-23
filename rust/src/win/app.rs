//! The application: asleep in GetMessage until you want the whip.

use super::canvas::{self, Canvas, Label, Scene, Spark};
use super::hook::Hook;
use super::input::{self, Desktop, Window};
use super::sound::Sounds;
use super::system;
use super::tray::{Entry, Tray};
use super::wide;
use crate::config::{Config, Store};
use crate::gesture::Button;
use crate::hotkey;
use crate::physics::{Bounds, Whip, STEP_SECS};
use crate::striker::{Outcome, Striker};
use crate::targets::{self, Kind};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::mpsc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::DwmFlush;
use windows_sys::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTONEAREST};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, MOD_NOREPEAT};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CONTROLLER_CLASS: &str = "OpenWhipController";
const OVERLAY_CLASS: &str = "OpenWhipOverlay";

const MSG_TRAY: u32 = WM_APP + 1;
const MSG_TOGGLE: u32 = WM_APP + 2;
const MSG_GRAB: u32 = WM_APP + 3;

const CMD_WHIP: usize = 1;
const CMD_SOUND: usize = 2;
const CMD_PRACTICE: usize = 3;
const CMD_HOLD: usize = 4;
const CMD_EDITORS: usize = 5;
const CMD_STARTUP: usize = 6;
const CMD_SETTINGS: usize = 7;
const CMD_QUIT: usize = 8;

const TIMER_HOTKEY: usize = 1;

enum Event {
    Toggle,
    Grab,
    Release,
    Drop,
    Menu,
    Foreground(isize),
    TaskbarCreated,
    RetryHotkey,
}

thread_local! {
    // Window procedures only queue events, so nothing ever re-enters the app state.
    static EVENTS: RefCell<VecDeque<Event>> = const { RefCell::new(VecDeque::new()) };
    static CONTROLLER: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
    static TASKBAR_CREATED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

fn push(event: Event) {
    EVENTS.with_borrow_mut(|q| q.push_back(event));
    wake(CONTROLLER.get());
}

/// Gets the main loop out of GetMessage.
fn wake(controller: isize) {
    // SAFETY: WM_NULL is ignored by every window.
    unsafe { PostMessageW(controller as HWND, WM_NULL, 0, 0) };
}

unsafe extern "system" fn controller_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_HOTKEY | MSG_TOGGLE => push(Event::Toggle),
        MSG_GRAB => push(if wparam == 1 { Event::Grab } else { Event::Release }),
        MSG_TRAY => match lparam as u32 {
            WM_LBUTTONUP => push(Event::Toggle),
            WM_RBUTTONUP => push(Event::Menu),
            _ => {}
        },
        WM_TIMER => push(Event::RetryHotkey),
        // SAFETY: ends this thread's message loop.
        WM_CLOSE => unsafe { PostQuitMessage(0) },
        m if m != 0 && m == TASKBAR_CREATED.get() => push(Event::TaskbarCreated),
        // SAFETY: default handling with the arguments we were given.
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    0
}

unsafe extern "system" fn overlay_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_SETCURSOR => {
            // SAFETY: the whip is the cursor.
            unsafe { SetCursor(null_mut()) };
            1
        }
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
            push(Event::Drop);
            0
        }
        // SAFETY: default handling with the arguments we were given.
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}

unsafe extern "system" fn on_foreground(
    _hook: HWINEVENTHOOK,
    _event: u32,
    window: HWND,
    _object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    push(Event::Foreground(window as isize));
}

type WindowProc = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

fn create_window(class: &str, procedure: WindowProc, style: u32, extended: u32) -> HWND {
    let name = wide(class);
    // SAFETY: the class name outlives registration and creation.
    unsafe {
        let instance = GetModuleHandleW(null());
        let mut info: WNDCLASSW = std::mem::zeroed();
        info.lpfnWndProc = Some(procedure);
        info.hInstance = instance;
        info.lpszClassName = name.as_ptr();
        RegisterClassW(&info);
        CreateWindowExW(
            extended,
            name.as_ptr(),
            name.as_ptr(),
            style,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            instance,
            null(),
        )
    }
}

fn config_path() -> PathBuf {
    // OPENWHIP_CONFIG lets the end-to-end test run against a throwaway file.
    if let Some(path) = std::env::var_os("OPENWHIP_CONFIG") {
        return path.into();
    }
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("openwhip").join("config.json")
}

fn cursor() -> POINT {
    let mut at = POINT { x: 0, y: 0 };
    // SAFETY: writes one POINT.
    unsafe { GetCursorPos(&mut at) };
    at
}

fn scale_at(at: POINT) -> f32 {
    let (mut x, mut y) = (96, 96);
    // SAFETY: both outputs are valid; on failure they keep 96.
    unsafe {
        let monitor = MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST);
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y);
    }
    x as f32 / 96.0
}

/// All monitors together, in whip units.
fn screen_bounds(scale: f32) -> Bounds {
    // SAFETY: GetSystemMetrics has no preconditions.
    let metric = |m| unsafe { GetSystemMetrics(m) } as f32 / scale;
    let (left, top) = (metric(SM_XVIRTUALSCREEN), metric(SM_YVIRTUALSCREEN));
    Bounds {
        left,
        top,
        right: left + metric(SM_CXVIRTUALSCREEN),
        bottom: top + metric(SM_CYVIRTUALSCREEN),
    }
}

/// The hand position in whip units (physical pixels divided by the monitor's scale).
fn hand(scale: f32) -> (f32, f32) {
    let at = cursor();
    (at.x as f32 / scale, at.y as f32 / scale)
}

struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn unit(&mut self) -> f32 {
        (self.next() % 10_000) as f32 / 10_000.0
    }
}

struct Text {
    text: String,
    x: f32,
    y: f32,
    life: f32,
}

/// Everything that exists only while the whip is out.
struct Session {
    whip: Whip,
    scale: f32,
    held: bool,
    /// Locked when the whip comes out; switching apps mid-swing does not redirect it.
    target: Option<(isize, Kind)>,
    bounds: Bounds,
    last_tick: Instant,
    pending: f32,
    last_hand: (f32, f32),
    last_moved: Instant,
    crack_at: (f32, f32),
    sparks: Vec<Spark>,
    shout: Option<Text>,
    status: Option<Text>,
    canvas: Option<Canvas>,
    drawn_at_rest: bool,
}

struct Job {
    target: Option<(isize, Kind)>,
    config: Config,
    roll: u64,
}

struct App {
    controller: HWND,
    overlay: HWND,
    tray: Tray,
    store: Store,
    hook: Hook,
    sounds: Sounds,
    random: Random,
    target: Option<Window>,
    session: Option<Session>,
    jobs: mpsc::Sender<Job>,
    outcomes: mpsc::Receiver<Outcome>,
    striking: bool,
    /// Set while another program still holds our hotkey.
    wanted_hotkey: Option<(u32, u32)>,
}

impl App {
    fn target_kind(&self) -> Option<Kind> {
        self.target.as_ref().and_then(|w| targets::classify(&w.app, &w.class))
    }

    /// Remember the last real window, so a tray click does not lose it.
    fn saw_window(&mut self, id: isize) {
        let Some(window) = input::describe(id) else {
            return;
        };
        if window.own {
            return;
        }
        if targets::is_shell(&window.app, &window.class) {
            self.hook.watch(0, 0);
            return;
        }
        self.target = Some(window);
        self.store.reload();
        self.watch_buttons();
    }

    fn watch_buttons(&self) {
        let config = &self.store.config;
        let eligible = targets::allowed(self.target_kind(), config.include_editors);
        let mask = config.hold_buttons.iter().fold(0, |m, b| m | b.bit());
        match &self.target {
            Some(w) if eligible => self.hook.watch(mask, w.id),
            _ => self.hook.watch(0, 0),
        }
    }

    fn summon(&mut self, held: bool) {
        if self.session.as_ref().is_some_and(|s| !s.whip.is_dropping()) {
            return;
        }
        // In case a focus change went unnoticed; while whipping the target stays put.
        if let Some(id) = input::foreground_id() {
            self.saw_window(id);
        }
        self.store.reload();
        let config = &self.store.config;
        let at = cursor();
        let scale = scale_at(at);
        let now = Instant::now();
        let start = (at.x as f32 / scale, at.y as f32 / scale);
        if config.sound {
            self.sounds.load();
        }

        let kind = self.target_kind();
        let message = match kind.filter(|k| targets::allowed(Some(*k), config.include_editors)) {
            None => "Click into Claude or a terminal first".to_string(),
            Some(k) if config.practice => format!("Practice: {}", targets::label(k)),
            Some(k) => format!("Whipping: {}", targets::label(k)),
        };
        if let Some(window) = &self.target {
            if input::foreground_id() != Some(window.id) {
                input::activate(window.id); // give the keyboard back after a tray click
            }
        }

        self.session = Some(Session {
            whip: Whip::new(start, config.sensitivity as f32),
            scale,
            held,
            target: self.target.as_ref().zip(kind).map(|(w, k)| (w.id, k)),
            bounds: screen_bounds(scale),
            last_tick: now,
            pending: STEP_SECS,
            last_hand: start,
            last_moved: now,
            crack_at: start,
            sparks: Vec::new(),
            shout: None,
            status: Some(Text { text: message, x: 0.0, y: 0.0, life: 1.0 }),
            canvas: None,
            drawn_at_rest: false,
        });
        // SAFETY: our own window; shown without taking focus.
        unsafe {
            SetWindowPos(
                self.overlay,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
        self.tick();
        // SAFETY: as above.
        unsafe { ShowWindow(self.overlay, SW_SHOWNOACTIVATE) };
    }

    fn let_go(&mut self) {
        if let Some(s) = &mut self.session {
            s.whip.let_go();
            s.drawn_at_rest = false;
        }
    }

    fn toggle(&mut self) {
        match &self.session {
            Some(s) if !s.whip.is_dropping() => self.let_go(),
            _ => self.summon(false),
        }
    }

    fn put_away(&mut self) {
        // SAFETY: our own window.
        unsafe { ShowWindow(self.overlay, SW_HIDE) };
        self.session = None; // frees the bitmap too
    }

    fn status(&mut self, text: &str) {
        if let Some(s) = &mut self.session {
            s.status = Some(Text { text: text.into(), x: 0.0, y: 0.0, life: 1.0 });
            s.drawn_at_rest = false;
        }
    }

    fn crack(&mut self, x: f32, y: f32) {
        if self.store.config.sound {
            let roll = self.random.next();
            self.sounds.play(roll, self.store.config.volume);
        }
        if let Some(s) = &mut self.session {
            let (x, y) = (x * s.scale, y * s.scale);
            s.crack_at = (x, y);
            for _ in 0..18 {
                let angle = self.random.unit() * std::f32::consts::TAU;
                let speed = (3.0 + self.random.unit() * 9.0) * s.scale;
                let (vy, vx) = angle.sin_cos();
                s.sparks.push(Spark { x, y, vx: vx * speed, vy: vy * speed, life: 1.0 });
            }
        }
        if !self.striking {
            let job = Job {
                target: self.session.as_ref().and_then(|s| s.target),
                config: self.store.config.clone(),
                roll: self.random.next(),
            };
            self.striking = self.jobs.send(job).is_ok();
        }
    }

    fn finished_strikes(&mut self) {
        while let Ok(outcome) = self.outcomes.try_recv() {
            self.striking = false;
            match outcome {
                Outcome::Sent(phrase) => {
                    self.store.update(|c| c.total_whips += 1);
                    self.shout(phrase);
                }
                Outcome::Practice(phrase) => self.shout(phrase),
                Outcome::NoTarget => self.status("Click into Claude or a terminal first"),
                Outcome::FocusLost => self.status("Window changed, nothing sent"),
                Outcome::Cooldown(seconds) => {
                    self.status(&format!("Let it answer ({seconds}s)"));
                }
                Outcome::ModifierHeld => {}
            }
        }
    }

    fn shout(&mut self, phrase: String) {
        if let Some(s) = &mut self.session {
            let (x, y) = s.crack_at;
            s.shout = Some(Text { text: phrase, x, y, life: 1.0 });
            s.drawn_at_rest = false;
        }
    }

    /// Advance the physics to now and put the result on screen.
    fn tick(&mut self) {
        let idle_limit = self.store.config.idle_seconds;
        let Some(s) = &mut self.session else {
            return;
        };
        let now = Instant::now();
        s.pending = (s.pending + now.duration_since(s.last_tick).as_secs_f32()).min(STEP_SECS * 4.0);
        s.last_tick = now;

        let mut cracks = Vec::new();
        while s.pending >= STEP_SECS {
            s.pending -= STEP_SECS;
            let hand = hand(s.scale);
            if (hand.0 - s.last_hand.0).abs() + (hand.1 - s.last_hand.1).abs() > 2.0 {
                s.last_moved = now;
            }
            s.last_hand = hand;
            cracks.extend(s.whip.step(hand, &s.bounds));

            for p in &mut s.sparks {
                p.x += p.vx;
                p.y += p.vy;
                p.vx *= 0.9;
                p.vy = p.vy * 0.9 + 0.3 * s.scale;
                p.life -= 0.05;
            }
            s.sparks.retain(|p| p.life > 0.0);
            if let Some(t) = &mut s.shout {
                t.y -= 1.2 * s.scale;
                t.life -= 0.014;
            }
            s.shout = s.shout.take().filter(|t| t.life > 0.0);
            if let Some(t) = &mut s.status {
                t.life -= 0.009;
            }
            s.status = s.status.take().filter(|t| t.life > 0.0);
        }

        if !s.whip.is_dropping() && s.last_moved.elapsed().as_secs() >= idle_limit {
            s.whip.let_go();
        }
        for (x, y) in cracks {
            self.crack(x, y);
        }
        self.draw();
    }

    fn draw(&mut self) {
        let Some(s) = &mut self.session else {
            return;
        };
        if s.whip.has_fallen(&s.bounds) && s.sparks.is_empty() && s.shout.is_none() {
            self.put_away();
            return;
        }
        // Nothing moving: leave the last picture up and save the work.
        let resting = s.whip.motion() < 0.05
            && s.sparks.is_empty()
            && s.shout.is_none()
            && s.status.is_none();
        if resting && s.drawn_at_rest {
            return;
        }
        s.drawn_at_rest = resting;

        // Blend between physics steps so it is smooth on fast monitors.
        let blend = (s.pending / STEP_SECS).clamp(0.0, 1.0);
        let rope: Vec<(f32, f32)> = s
            .whip
            .points
            .iter()
            .map(|p| {
                let x = p.px + (p.x - p.px) * blend;
                let y = p.py + (p.y - p.py) * blend;
                (x * s.scale, y * s.scale)
            })
            .collect();
        let grip = (!s.whip.is_dropping()).then(|| {
            let at = cursor();
            (at.x as f32, at.y as f32)
        });

        let mut labels = Vec::new();
        if let Some(t) = &s.shout {
            labels.push(Label {
                text: t.text.clone(),
                x: t.x,
                y: t.y,
                size: 34.0 * s.scale,
                color: 0xFF_D23F,
                alpha: (t.life * 2.0).min(1.0),
            });
        }
        if let Some(t) = &s.status {
            labels.push(Label {
                text: t.text.clone(),
                x: rope[0].0,
                y: rope[0].1 + 46.0 * s.scale,
                size: 18.0 * s.scale,
                color: 0xFF_FFFF,
                alpha: (t.life * 3.0).min(1.0),
            });
        }

        let scene =
            Scene { rope: &rope, sparks: &s.sparks, labels: &labels, scale: s.scale, grip };
        let frame = Canvas::bounds(&scene);
        if !s.canvas.as_ref().is_some_and(|c| c.fits(&frame)) {
            // Grow in big steps so this happens rarely.
            let round = |v: i32| (v + 255) / 256 * 256;
            let old = s.canvas.take();
            let (w, h) = old.map_or((0, 0), |_| (frame.width + 256, frame.height + 256));
            s.canvas = Canvas::new(round(frame.width.max(w)), round(frame.height.max(h)));
        }
        if let Some(c) = &mut s.canvas {
            c.draw(&scene, &frame, 0);
            c.present(self.overlay, &frame);
        }
    }

    fn menu(&mut self) {
        self.store.reload();
        let c = &self.store.config;
        let item = |id, text: &str, checked| Entry::Item { id, text: text.into(), checked };
        let entries = [
            item(CMD_WHIP, &format!("Whip!\t{}", c.hotkey), false),
            Entry::Info(format!("Whips delivered: {}", c.total_whips)),
            Entry::Separator,
            item(CMD_HOLD, "Hold middle / thumb button to whip", !c.hold_buttons.is_empty()),
            item(CMD_SOUND, "Sound", c.sound),
            item(CMD_PRACTICE, "Practice mode (type nothing)", c.practice),
            item(CMD_EDITORS, "Also whip VS Code / Cursor", c.include_editors),
            item(CMD_STARTUP, "Start with Windows", system::starts_with_windows()),
            item(CMD_SETTINGS, "Edit phrases and settings", false),
            Entry::Separator,
            item(CMD_QUIT, "Quit", false),
        ];
        match self.tray.menu(&entries) {
            CMD_WHIP => self.toggle(),
            CMD_SOUND => self.store.update(|c| c.sound = !c.sound),
            CMD_PRACTICE => self.store.update(|c| c.practice = !c.practice),
            CMD_EDITORS => self.store.update(|c| c.include_editors = !c.include_editors),
            CMD_HOLD => self.store.update(|c| {
                c.hold_buttons =
                    if c.hold_buttons.is_empty() { Button::ALL.to_vec() } else { Vec::new() };
            }),
            CMD_STARTUP => system::set_starts_with_windows(!system::starts_with_windows()),
            CMD_SETTINGS => system::edit_file(&self.store.path),
            // SAFETY: our own window.
            CMD_QUIT => unsafe {
                PostMessageW(self.controller, WM_CLOSE, 0, 0);
            },
            _ => {}
        }
        self.watch_buttons();
    }

    /// True if this call got us the hotkey.
    fn claim_hotkey(&mut self) -> bool {
        let Some((modifiers, key)) = self.wanted_hotkey else {
            return false;
        };
        // SAFETY: a hotkey and a timer owned by our own window.
        unsafe {
            if RegisterHotKey(self.controller, 1, modifiers | MOD_NOREPEAT, key) == 0 {
                return false;
            }
            KillTimer(self.controller, TIMER_HOTKEY);
        }
        self.wanted_hotkey = None;
        true
    }

    fn handle(&mut self, event: Event) {
        match event {
            Event::Toggle => self.toggle(),
            Event::Grab => self.summon(true),
            Event::Release => {
                if self.session.as_ref().is_some_and(|s| s.held) {
                    self.let_go();
                }
            }
            Event::Drop => self.let_go(),
            Event::Menu => self.menu(),
            Event::Foreground(id) => self.saw_window(id),
            Event::TaskbarCreated => self.tray.add(),
            Event::RetryHotkey => {
                if self.claim_hotkey() {
                    let hotkey = &self.store.config.hotkey;
                    self.tray.notify(&format!("{hotkey} is free now and works."));
                }
            }
        }
    }

    fn run(&mut self) {
        // SAFETY: a standard message loop that paces itself to the display while whipping.
        unsafe {
            let mut msg: MSG = std::mem::zeroed();
            loop {
                if self.session.is_some() {
                    while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                        if msg.message == WM_QUIT {
                            return;
                        }
                        DispatchMessageW(&msg);
                    }
                } else {
                    if GetMessageW(&mut msg, null_mut(), 0, 0) <= 0 {
                        return;
                    }
                    DispatchMessageW(&msg);
                }
                while let Some(event) = EVENTS.with_borrow_mut(VecDeque::pop_front) {
                    self.handle(event);
                }
                self.finished_strikes();
                if self.session.is_some() {
                    let before = Instant::now();
                    self.tick();
                    DwmFlush();
                    // If there is no vsync to wait for, do not spin.
                    if before.elapsed().as_millis() < 3 {
                        std::thread::sleep(std::time::Duration::from_millis(5));
                    }
                }
            }
        }
    }
}

pub fn run() {
    // SAFETY: called before any window exists.
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };

    // A test run with its own settings file may sit beside your normal copy.
    let instance = if std::env::var_os("OPENWHIP_CONFIG").is_some() {
        "Local\\OpenWhipNativeTest"
    } else {
        "Local\\OpenWhipNative"
    };
    if !system::claim_single_instance(instance) {
        // SAFETY: asks the running copy to toggle its whip.
        unsafe {
            let other = FindWindowW(wide(CONTROLLER_CLASS).as_ptr(), null());
            if !other.is_null() {
                PostMessageW(other, MSG_TOGGLE, 0, 0);
            }
        }
        return;
    }
    canvas::startup();

    let controller = create_window(CONTROLLER_CLASS, controller_proc, WS_POPUP, WS_EX_TOOLWINDOW);
    let overlay = create_window(
        OVERLAY_CLASS,
        overlay_proc,
        WS_POPUP,
        WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
    );
    CONTROLLER.set(controller as isize);
    // SAFETY: registers a message number and an out-of-context event hook on this thread.
    unsafe {
        TASKBAR_CREATED.set(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()));
        SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            null_mut(),
            Some(on_foreground),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
    }

    let (jobs, job_queue) = mpsc::channel::<Job>();
    let (results, outcomes) = mpsc::channel();
    let notify = controller as isize;
    // Typing takes half a second of waiting, so it happens off the drawing thread.
    std::thread::spawn(move || {
        let mut striker = Striker::default();
        let mut keys = Desktop::default();
        for job in job_queue {
            let outcome =
                striker.strike(&mut keys, job.target, &job.config, Instant::now(), job.roll);
            if results.send(outcome).is_err() {
                break;
            }
            wake(notify);
        }
    });

    let seed = SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64);
    let mut app = App {
        controller,
        overlay,
        tray: Tray::new(controller, MSG_TRAY),
        store: Store::open(config_path()),
        hook: Hook::start(controller as isize, MSG_GRAB),
        sounds: Sounds::default(),
        random: Random(seed | 1),
        target: None,
        session: None,
        jobs,
        outcomes,
        striking: false,
        wanted_hotkey: None,
    };

    let hotkey_text = app.store.config.hotkey.clone();
    if !hotkey_text.is_empty() {
        app.wanted_hotkey = hotkey::parse(&hotkey_text);
        if app.wanted_hotkey.is_none() {
            app.tray.notify(&format!("\"{hotkey_text}\" is not a hotkey I understand."));
        } else if !app.claim_hotkey() {
            app.tray.notify(&format!(
                "{hotkey_text} is taken, probably by the old OpenWhip. Quit that one and it will start working by itself."
            ));
            // SAFETY: a timer on our own window, stopped once the hotkey is ours.
            unsafe { SetTimer(controller, TIMER_HOTKEY, 2000, None) };
        }
    }
    if let Some(id) = input::foreground_id() {
        app.saw_window(id);
    }

    app.run();
    app.tray.remove();
}
