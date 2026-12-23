const test = require('node:test');
const assert = require('node:assert');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { classify } = require('../src/targets');
const { sanitize, createStore, DEFAULTS } = require('../src/config');
const { createStriker } = require('../src/striker');

const desktop = { id: '1', app: 'Claude', className: 'Chrome_WidgetWin_1' };
const taskbar = { id: '2', app: 'explorer', className: 'Shell_TrayWnd', shell: true };
const notepad = { id: '3', app: 'notepad', className: 'Notepad' };
const editor = { id: '4', app: 'Code', className: 'Chrome_WidgetWin_1' };

function setup(config = {}, first = desktop) {
  const log = [];
  const state = { foreground: first, clock: 100000, activates: true };
  const platform = {
    getForeground: () => state.foreground,
    activate: win => { if (state.activates) state.foreground = win; },
    pressKey: key => log.push(key),
    typeText: text => log.push(`type:${text}`),
  };
  const cfg = sanitize({ phrases: ['GO'], ...config });
  const striker = createStriker({
    platform, getConfig: () => cfg, now: () => state.clock, wait: async () => {},
  });
  return { striker, log, state, platform };
}

test('classifies windows', () => {
  assert.equal(classify(desktop), 'desktop');
  assert.equal(classify({ app: 'claude', className: 'ConsoleWindowClass' }), 'terminal');
  assert.equal(classify({ app: 'WindowsTerminal', className: 'CASCADIA_HOSTING_WINDOW_CLASS' }), 'terminal');
  assert.equal(classify(editor), 'editor');
  assert.equal(classify(notepad), null);
  assert.equal(classify(null), null);
});

test('sends Escape, phrase, Enter to the desktop app after a tray click', async () => {
  const { striker, log, state } = setup();
  await striker.track();
  state.foreground = taskbar;
  await striker.track();
  assert.deepEqual(await striker.strike(), { sent: true, phrase: 'GO' });
  assert.deepEqual(log, ['escape', 'type:GO', 'enter']);
});

test('types nothing into unrelated apps, even if Claude was used earlier', async () => {
  const { striker, log, state } = setup();
  await striker.track();
  state.foreground = notepad;
  await striker.track();
  assert.equal((await striker.strike()).reason, 'no-target');
  assert.deepEqual(log, []);
});

test('editors are opt-in', async () => {
  const off = setup({}, editor);
  await off.striker.track();
  assert.equal((await off.striker.strike()).reason, 'no-target');
  const on = setup({ includeEditors: true }, editor);
  await on.striker.track();
  assert.equal((await on.striker.strike()).sent, true);
});

test('whips within ten seconds do not interrupt again', async () => {
  const { striker, log, state } = setup();
  await striker.track();
  await striker.strike();
  state.clock += 1000;
  assert.deepEqual(await striker.strike(), { sent: false, reason: 'cooldown', waitMs: 9000 });
  assert.equal(log.length, 3, 'no Esc while the last message may be unanswered');
  state.clock += 9000;
  assert.equal((await striker.strike()).sent, true);
  assert.equal(log.length, 6);
});

test('aborts if the window changes and will not come back', async () => {
  const { striker, log, state, platform } = setup();
  await striker.track();
  state.activates = false;
  platform.typeText = text => { log.push(`type:${text}`); state.foreground = notepad; };
  assert.equal((await striker.strike()).reason, 'focus-lost');
  assert.deepEqual(log, ['escape', 'type:GO'], 'Enter must not be pressed');
});

test('practice mode and held modifiers press nothing', async () => {
  const practice = setup({ practice: true });
  await practice.striker.track();
  assert.equal((await practice.striker.strike()).reason, 'practice');
  assert.deepEqual(practice.log, []);

  const held = setup();
  held.platform.modifiersDown = () => true;
  await held.striker.track();
  assert.equal((await held.striker.strike()).reason, 'modifier-held');
  assert.deepEqual(held.log, []);
});

test('config is sanitised', () => {
  const cfg = sanitize({ phrases: ['a\nb', '', 7], cooldownMs: 0, volume: 9, sound: 'yes' });
  assert.deepEqual(cfg.phrases, ['a b']);
  assert.equal(cfg.cooldownMs, 10000);
  assert.equal(cfg.volume, 1);
  assert.equal(cfg.sound, true);
  assert.deepEqual(sanitize({ phrases: [] }).phrases, DEFAULTS.phrases);
});

test('store keeps hand edits and never overwrites a broken file on load', () => {
  const file = path.join(fs.mkdtempSync(path.join(os.tmpdir(), 'whip-')), 'config.json');
  const store = createStore(file);
  store.load();
  fs.writeFileSync(file, JSON.stringify({ phrases: ['mine'] }));
  assert.deepEqual(store.set({ totalWhips: 1 }).phrases, ['mine']);
  fs.writeFileSync(file, '{ oops');
  store.load();
  assert.equal(fs.readFileSync(file, 'utf8'), '{ oops');
});
