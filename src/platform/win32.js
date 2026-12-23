const path = require('path');
const koffi = require('koffi');

const user32 = koffi.load('user32.dll');
const kernel32 = koffi.load('kernel32.dll');

const KEYBDINPUT = koffi.struct('KEYBDINPUT', {
  wVk: 'uint16', wScan: 'uint16', dwFlags: 'uint32', time: 'uint32', dwExtraInfo: 'uintptr_t',
});
// MOUSEINPUT is the largest member of the union; without it SendInput rejects the struct size.
const MOUSEINPUT = koffi.struct('MOUSEINPUT', {
  dx: 'int32', dy: 'int32', mouseData: 'uint32', dwFlags: 'uint32', time: 'uint32', dwExtraInfo: 'uintptr_t',
});
const INPUT = koffi.struct('INPUT', {
  type: 'uint32',
  u: koffi.union({ ki: KEYBDINPUT, mi: MOUSEINPUT }),
});

const SendInput = user32.func('uint32_t __stdcall SendInput(uint32_t n, INPUT *inputs, int size)');
const MapVirtualKeyW = user32.func('uint32_t __stdcall MapVirtualKeyW(uint32_t code, uint32_t type)');
const GetAsyncKeyState = user32.func('int16_t __stdcall GetAsyncKeyState(int vk)');
const GetForegroundWindow = user32.func('uintptr_t __stdcall GetForegroundWindow()');
const SetForegroundWindow = user32.func('bool __stdcall SetForegroundWindow(uintptr_t hwnd)');
const IsWindow = user32.func('bool __stdcall IsWindow(uintptr_t hwnd)');
const IsIconic = user32.func('bool __stdcall IsIconic(uintptr_t hwnd)');
const ShowWindow = user32.func('bool __stdcall ShowWindow(uintptr_t hwnd, int cmd)');
const GetClassNameW = user32.func('int __stdcall GetClassNameW(uintptr_t hwnd, _Out_ uint16_t *name, int max)');
const GetWindowThreadProcessId = user32.func('uint32_t __stdcall GetWindowThreadProcessId(uintptr_t hwnd, _Out_ uint32_t *pid)');
const OpenProcess = kernel32.func('uintptr_t __stdcall OpenProcess(uint32_t access, bool inherit, uint32_t pid)');
const CloseHandle = kernel32.func('bool __stdcall CloseHandle(uintptr_t handle)');
const QueryFullProcessImageNameW = kernel32.func(
  'bool __stdcall QueryFullProcessImageNameW(uintptr_t process, uint32_t flags, _Out_ uint16_t *name, _Inout_ uint32_t *size)'
);

const PROCESS_QUERY_LIMITED_INFORMATION = 0x1000;
const KEYUP = 0x0002;
const UNICODE = 0x0004;
const VK = { escape: 0x1b, enter: 0x0d };
const MODIFIERS = [0x10, 0x11, 0x12, 0x5b, 0x5c]; // Shift, Ctrl, Alt, both Windows keys

// Taskbar, tray overflow, desktop and Start: where the pointer goes on the way to our icon.
const SHELL_CLASSES = new Set([
  'Shell_TrayWnd', 'Shell_SecondaryTrayWnd', 'NotifyIconOverflowWindow',
  'TopLevelWindowForOverflowXamlIsland', 'Progman', 'WorkerW',
  'XamlExplorerHostIslandWindow', 'ForegroundStaging',
]);
const SHELL_APPS = new Set(['shellexperiencehost', 'startmenuexperiencehost', 'searchhost', 'searchapp']);

const utf16 = (buffer, length) => String.fromCharCode(...buffer.subarray(0, length));

function processName(pid) {
  const handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid);
  if (!handle) return '';
  try {
    const buffer = new Uint16Array(1024);
    const size = [buffer.length];
    if (!QueryFullProcessImageNameW(handle, 0, buffer, size)) return '';
    return path.win32.basename(utf16(buffer, size[0])).replace(/\.exe$/i, '');
  } finally {
    CloseHandle(handle);
  }
}

function getForeground() {
  const hwnd = GetForegroundWindow();
  if (!hwnd) return null;
  const pid = [0];
  GetWindowThreadProcessId(hwnd, pid);
  const buffer = new Uint16Array(256);
  const className = utf16(buffer, GetClassNameW(hwnd, buffer, buffer.length));
  const app = processName(pid[0]);
  return {
    id: String(hwnd),
    hwnd,
    app,
    className,
    own: pid[0] === process.pid,
    shell: SHELL_CLASSES.has(className) || SHELL_APPS.has(app.toLowerCase()),
  };
}

function activate(win) {
  if (!IsWindow(win.hwnd)) return false;
  if (IsIconic(win.hwnd)) ShowWindow(win.hwnd, 9); // SW_RESTORE
  return SetForegroundWindow(win.hwnd);
}

const keyInput = (wVk, wScan, dwFlags) => ({
  type: 1, // INPUT_KEYBOARD
  u: { ki: { wVk, wScan, dwFlags, time: 0, dwExtraInfo: 0 } },
});

function send(inputs) {
  if (SendInput(inputs.length, inputs, koffi.sizeof(INPUT)) !== inputs.length) {
    throw new Error('SendInput was blocked (is the target running as administrator?)');
  }
}

function pressKey(name) {
  const vk = VK[name];
  const scan = MapVirtualKeyW(vk, 0);
  send([keyInput(vk, scan, 0), keyInput(vk, scan, KEYUP)]);
}

/** Sends characters directly, so it works on any keyboard layout. */
function typeText(text) {
  const inputs = [];
  for (let i = 0; i < text.length; i++) {
    const unit = text.charCodeAt(i);
    inputs.push(keyInput(0, unit, UNICODE), keyInput(0, unit, UNICODE | KEYUP));
  }
  if (inputs.length) send(inputs);
}

const modifiersDown = () => MODIFIERS.some(vk => GetAsyncKeyState(vk) < 0);

module.exports = { getForeground, activate, pressKey, typeText, modifiersDown, inputSize: koffi.sizeof(INPUT) };
