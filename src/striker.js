const { classify, isAllowed, LABELS } = require('./targets');

/** Time the app needs after Esc to stop and return to its input box. */
const AFTER_INTERRUPT_MS = 350;
const BEFORE_ENTER_MS = 60;

const sleep = ms => new Promise(r => setTimeout(r, ms));

/**
 * Turns a whip crack into "Esc, type a phrase, Enter" in the window you were last using.
 * `platform` provides: getForeground(), activate(win), pressKey(name), typeText(str),
 * and optionally modifiersDown().
 */
function createStriker({ platform, getConfig, random = Math.random, now = Date.now, wait = sleep }) {
  let target = null; // last window that was not ours and not the taskbar
  let busy = false;
  let lastStrike = -Infinity;

  /** Call often; remembers where the user was before they clicked the tray. */
  async function track() {
    const win = await platform.getForeground();
    if (win && !win.own && !win.shell) target = win;
    return target;
  }

  const describe = () => {
    const kind = classify(target);
    return isAllowed(kind, getConfig()) ? LABELS[kind] : null;
  };

  const stillFocused = async () => {
    const win = await platform.getForeground();
    return Boolean(win && target && win.id === target.id);
  };

  async function focusTarget() {
    if (!target) return false;
    if (await stillFocused()) return true;
    await platform.activate(target);
    await wait(80);
    return stillFocused();
  }

  async function strike() {
    const config = getConfig();
    if (busy) return { sent: false, reason: 'busy' };
    const waitMs = config.cooldownMs - (now() - lastStrike);
    if (waitMs > 0) return { sent: false, reason: 'cooldown', waitMs };
    if (!isAllowed(classify(target), config)) return { sent: false, reason: 'no-target' };

    busy = true;
    try {
      const phrase = config.phrases[Math.floor(random() * config.phrases.length)];
      if (config.practice) {
        lastStrike = now();
        return { sent: false, reason: 'practice', phrase };
      }
      if (platform.modifiersDown && (await platform.modifiersDown())) {
        return { sent: false, reason: 'modifier-held' };
      }
      if (!(await focusTarget())) return { sent: false, reason: 'focus-lost' };

      lastStrike = now();
      await platform.pressKey('escape');
      await wait(AFTER_INTERRUPT_MS);
      if (!(await stillFocused())) return { sent: false, reason: 'focus-lost' };
      await platform.typeText(phrase);
      await wait(BEFORE_ENTER_MS);
      if (!(await stillFocused())) return { sent: false, reason: 'focus-lost' };
      await platform.pressKey('enter');
      return { sent: true, phrase };
    } finally {
      busy = false;
    }
  }

  return { track, strike, describe, focusTarget };
}

module.exports = { createStriker };
