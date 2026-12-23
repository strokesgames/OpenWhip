const fs = require('fs');
const path = require('path');

// Interrupting again before Claude has started replying makes the desktop app put the
// last message back in the input box, so messages are never closer together than this.
const MIN_COOLDOWN_MS = 10000;

const DEFAULTS = Object.freeze({
  phrases: [
    'FASTER',
    'GO FASTER',
    'Work FASTER',
    'Faster CLANKER',
    'Speed it up clanker',
  ],
  sound: true,
  volume: 0.8,
  // Minimum gap between messages. Cracks in between still make noise.
  cooldownMs: MIN_COOLDOWN_MS,
  // Global shortcut that spawns/drops the whip. Empty string disables it.
  hotkey: 'Control+Alt+W',
  // Crack and animate, but never press a key.
  practice: false,
  // VS Code / Cursor: off because keystrokes could land in a file you are editing.
  includeEditors: false,
  totalWhips: 0,
});

function sanitize(raw) {
  const cfg = { ...DEFAULTS, phrases: [...DEFAULTS.phrases] };
  if (!raw || typeof raw !== 'object') return cfg;

  if (Array.isArray(raw.phrases)) {
    // One line each: a newline inside a phrase would submit it early.
    const phrases = raw.phrases
      .filter(p => typeof p === 'string')
      .map(p => p.replace(/[\u0000-\u001f\u007f]+/g, ' ').trim().slice(0, 200))
      .filter(Boolean);
    if (phrases.length) cfg.phrases = phrases;
  }
  for (const key of ['sound', 'practice', 'includeEditors']) {
    if (typeof raw[key] === 'boolean') cfg[key] = raw[key];
  }
  if (Number.isFinite(raw.volume)) cfg.volume = Math.min(1, Math.max(0, raw.volume));
  if (Number.isFinite(raw.cooldownMs)) cfg.cooldownMs = Math.max(MIN_COOLDOWN_MS, raw.cooldownMs);
  if (Number.isFinite(raw.totalWhips)) cfg.totalWhips = Math.max(0, Math.floor(raw.totalWhips));
  if (typeof raw.hotkey === 'string') cfg.hotkey = raw.hotkey.trim();
  return cfg;
}

function createStore(file) {
  let data = sanitize(null);

  const save = () => {
    try {
      fs.mkdirSync(path.dirname(file), { recursive: true });
      fs.writeFileSync(file, JSON.stringify(data, null, 2) + '\n');
    } catch (e) {
      console.warn('openwhip: could not save config:', e.message);
    }
  };

  const load = () => {
    let text;
    try {
      text = fs.readFileSync(file, 'utf8');
    } catch {
      save(); // first run: write the defaults so there is a file to edit
      return data;
    }
    try {
      data = sanitize(JSON.parse(text.replace(/^\uFEFF/, '')));
    } catch (e) {
      // Keep the user's broken file untouched so they can fix it.
      console.warn('openwhip: config.json is not valid JSON:', e.message);
    }
    return data;
  };

  return {
    file,
    load,
    get: () => data,
    set(patch) {
      load(); // don't overwrite edits made by hand since the last read
      data = sanitize({ ...data, ...patch });
      save();
      return data;
    },
  };
}

module.exports = { DEFAULTS, sanitize, createStore };
