const fs = require('fs');
const { execFile } = require('child_process');

// X11 only: xdotool cannot see or type into native Wayland windows.
const xdotool = args =>
  new Promise((resolve, reject) => {
    execFile('xdotool', args, { timeout: 4000 }, (err, stdout) => (err ? reject(err) : resolve(stdout.trim())));
  });

async function getForeground() {
  try {
    const id = await xdotool(['getactivewindow']);
    const pid = Number(await xdotool(['getwindowpid', id]));
    let app = '';
    try {
      app = fs.readFileSync(`/proc/${pid}/comm`, 'utf8').trim();
    } catch { /* process already gone */ }
    return { id, app, own: pid === process.pid, shell: /^(plasmashell|gnome-shell|xfce4-panel)$/.test(app) };
  } catch (e) {
    console.warn('openwhip: install xdotool:', e.message);
    return null;
  }
}

const activate = win => xdotool(['windowactivate', '--sync', win.id]);
const pressKey = name => xdotool(['key', '--clearmodifiers', name === 'escape' ? 'Escape' : 'Return']);
const typeText = text => xdotool(['type', '--delay', '1', '--clearmodifiers', '--', text]);

module.exports = { getForeground, activate, pressKey, typeText, pollMs: 1000 };
