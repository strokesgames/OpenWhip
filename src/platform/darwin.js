const { execFile } = require('child_process');

const run = lines =>
  new Promise((resolve, reject) => {
    const args = lines.flatMap(line => ['-e', line]);
    execFile('osascript', args, { timeout: 4000 }, (err, stdout) => (err ? reject(err) : resolve(stdout.trim())));
  });

const quote = text => `"${text.replace(/\\/g, '\\\\').replace(/"/g, '\\"')}"`;

async function getForeground() {
  try {
    const out = await run([
      'tell application "System Events"',
      'set p to first application process whose frontmost is true',
      'return (unix id of p as text) & linefeed & (name of p)',
      'end tell',
    ]);
    const [pid, app] = out.split(/\r?\n/);
    return {
      id: pid,
      pid: Number(pid),
      app,
      own: Number(pid) === process.pid,
      shell: app === 'Dock' || app === 'SystemUIServer' || app === 'ControlCenter',
    };
  } catch (e) {
    console.warn('openwhip: allow Accessibility access for OpenWhip:', e.message);
    return null;
  }
}

const activate = win =>
  run([`tell application "System Events" to set frontmost of (first process whose unix id is ${Number(win.pid)}) to true`]);

const pressKey = name =>
  run([`tell application "System Events" to key code ${name === 'escape' ? 53 : 36}`]);

const typeText = text => run([`tell application "System Events" to keystroke ${quote(text)}`]);

module.exports = { getForeground, activate, pressKey, typeText, pollMs: 1000 };
