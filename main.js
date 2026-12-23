const { app, BrowserWindow, Tray, Menu, ipcMain, nativeImage, screen, globalShortcut, shell } = require('electron');
const path = require('path');
const { createStore } = require('./src/config');
const { createStriker } = require('./src/striker');

let tray, overlay, store, striker;
let overlayReady = false;
let spawnQueued = false;

function loadPlatform() {
  try {
    return require(`./src/platform/${process.platform}`);
  } catch (e) {
    console.warn('openwhip: keyboard control unavailable:', e.message);
    return { getForeground: () => null, activate() {}, pressKey() {}, typeText() {} };
  }
}

function getTrayIcon() {
  const dir = path.join(__dirname, 'icon');
  if (process.platform === 'win32') return path.join(dir, 'icon.ico');
  const img = nativeImage.createFromPath(path.join(dir, 'Template.png'));
  if (process.platform === 'darwin') img.setTemplateImage(true);
  return img;
}

// ── Overlay window ──────────────────────────────────────────────────────────
const toOverlay = (channel, data) => {
  if (overlay && overlayReady) overlay.webContents.send(channel, data);
};

function createOverlay() {
  overlay = new BrowserWindow({
    transparent: true,
    frame: false,
    alwaysOnTop: true,
    focusable: false,
    skipTaskbar: true,
    resizable: false,
    movable: false,
    hasShadow: false,
    show: false,
    webPreferences: {
      preload: path.join(__dirname, 'preload.js'),
      backgroundThrottling: false,
      autoplayPolicy: 'no-user-gesture-required',
    },
  });
  overlay.setAlwaysOnTop(true, 'screen-saver');
  overlayReady = false;
  overlay.loadFile(path.join(__dirname, 'overlay.html'));
  overlay.webContents.on('did-finish-load', () => {
    overlayReady = true;
    if (spawnQueued) spawn();
  });
  overlay.on('closed', () => {
    overlay = null;
    overlayReady = false;
    spawnQueued = false;
  });
}

async function spawn() {
  spawnQueued = false;
  const config = store.load(); // pick up hand edits
  const cursor = screen.getCursorScreenPoint();
  const { bounds } = screen.getDisplayNearestPoint(cursor);
  overlay.setBounds(bounds);
  overlay.showInactive();
  toOverlay('spawn-whip', {
    x: cursor.x - bounds.x,
    y: cursor.y - bounds.y,
    sound: config.sound,
    volume: config.volume,
    total: config.totalWhips,
  });
  try {
    await striker.focusTarget(); // give the keyboard back after a tray click
    const label = striker.describe();
    toOverlay('status', !label
      ? 'No Claude app or terminal found. Click into one first.'
      : `${config.practice ? 'Practice mode' : 'Whipping'}: ${label}`);
  } catch (e) {
    console.warn('openwhip: could not focus target:', e.message);
  }
}

function toggleOverlay() {
  if (overlay && overlay.isVisible()) {
    toOverlay('drop-whip');
    return;
  }
  if (!overlay) createOverlay();
  if (overlayReady) spawn();
  else spawnQueued = true;
}

// ── IPC ─────────────────────────────────────────────────────────────────────
ipcMain.on('whip-crack', async () => {
  try {
    const result = await striker.strike();
    if (result.sent) {
      const { totalWhips } = store.set({ totalWhips: store.get().totalWhips + 1 });
      toOverlay('hit', { phrase: result.phrase, total: totalWhips });
      updateMenu();
    } else if (result.reason === 'practice') {
      toOverlay('hit', { phrase: result.phrase, total: store.get().totalWhips });
    } else if (result.reason === 'cooldown') {
      toOverlay('status', `Let it answer (${Math.ceil(result.waitMs / 1000)}s)`);
    } else if (result.reason === 'no-target') {
      toOverlay('status', 'No Claude app or terminal found. Click into one first.');
    } else if (result.reason === 'focus-lost') {
      toOverlay('status', 'Window changed, so nothing was sent.');
    }
  } catch (err) {
    console.warn('openwhip: strike failed:', err?.message || err);
    toOverlay('status', String(err?.message || err));
  }
});
ipcMain.on('hide-overlay', () => { if (overlay) overlay.hide(); });

// ── Tray ────────────────────────────────────────────────────────────────────
function updateMenu() {
  const config = store.get();
  const toggle = (label, key) => ({
    label,
    type: 'checkbox',
    checked: config[key],
    click: item => { store.set({ [key]: item.checked }); updateMenu(); },
  });
  const items = [
    { label: 'Whip!', accelerator: config.hotkey || undefined, registerAccelerator: false, click: toggleOverlay },
    { label: `Whips delivered: ${config.totalWhips}`, enabled: false },
    { type: 'separator' },
    toggle('Sound', 'sound'),
    toggle('Practice mode (type nothing)', 'practice'),
    toggle('Also whip VS Code / Cursor', 'includeEditors'),
    { label: 'Edit phrases and settings', click: () => shell.openPath(store.file) },
  ];
  if (app.isPackaged || process.platform !== 'linux') {
    items.push({
      label: 'Start at login',
      type: 'checkbox',
      checked: app.getLoginItemSettings({ args: [app.getAppPath()] }).openAtLogin,
      click: item => app.setLoginItemSettings({ openAtLogin: item.checked, args: [app.getAppPath()] }),
    });
  }
  items.push({ type: 'separator' }, { label: 'Quit', click: () => app.quit() });
  tray.setContextMenu(Menu.buildFromTemplate(items));
}

// ── App lifecycle ───────────────────────────────────────────────────────────
function start() {
  store = createStore(path.join(app.getPath('userData'), 'config.json'));
  const config = store.load();
  const platform = loadPlatform();
  striker = createStriker({ platform, getConfig: store.get });

  let tracking = false;
  setInterval(async () => {
    // While the whip is out the target is settled; don't let it drift.
    if (tracking || (overlay && overlay.isVisible())) return;
    tracking = true;
    try { await striker.track(); } catch (e) { console.warn('openwhip:', e.message); }
    tracking = false;
  }, platform.pollMs || 250);

  tray = new Tray(getTrayIcon());
  tray.setToolTip('OpenWhip - click for whip');
  updateMenu();
  tray.on('click', toggleOverlay);

  if (config.hotkey) {
    try {
      if (!globalShortcut.register(config.hotkey, toggleOverlay)) {
        console.warn(`openwhip: hotkey ${config.hotkey} is already taken`);
      }
    } catch (e) {
      console.warn(`openwhip: invalid hotkey ${config.hotkey}:`, e.message);
    }
  }
}

if (!app.requestSingleInstanceLock()) {
  app.quit();
} else {
  app.on('second-instance', () => { if (striker) toggleOverlay(); });
  app.whenReady().then(() => {
    if (process.platform === 'darwin') app.dock?.hide();
    start();
  });
  app.on('will-quit', () => globalShortcut.unregisterAll());
  app.on('window-all-closed', () => {}); // keep alive in tray
}
