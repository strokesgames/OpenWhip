/** Decide what kind of window we are looking at, so we only ever type into the right ones. */

const TERMINAL_APPS = new Set([
  'windowsterminal', 'cmd', 'powershell', 'pwsh', 'conhost', 'mintty', 'wezterm-gui',
  'wezterm', 'alacritty', 'hyper', 'tabby', 'warp', 'kitty', 'ghostty', 'rio',
  'terminal', 'iterm2', 'gnome-terminal-server', 'gnome-terminal', 'konsole',
  'xfce4-terminal', 'tilix', 'terminator', 'xterm', 'foot',
]);
const TERMINAL_CLASSES = new Set([
  'cascadia_hosting_window_class', 'consolewindowclass', 'mintty', 'virtualconsoleclass',
]);
const EDITOR_APPS = new Set(['code', 'code - insiders', 'cursor', 'windsurf', 'vscodium']);

/**
 * @param {{ app?: string, className?: string } | null} win
 * @returns {'desktop' | 'terminal' | 'editor' | null}
 */
function classify(win) {
  if (!win) return null;
  const app = String(win.app || '').toLowerCase().replace(/\.exe$/, '');
  const cls = String(win.className || '').toLowerCase();

  // A console window can belong to the claude CLI process, so check classes first.
  if (TERMINAL_CLASSES.has(cls)) return 'terminal';
  if (app === 'claude' || app === 'claude-desktop') return 'desktop';
  if (EDITOR_APPS.has(app)) return 'editor';
  if (TERMINAL_APPS.has(app)) return 'terminal';
  return null;
}

function isAllowed(kind, config) {
  if (kind === 'desktop' || kind === 'terminal') return true;
  return kind === 'editor' && Boolean(config.includeEditors);
}

const LABELS = { desktop: 'Claude desktop app', terminal: 'terminal', editor: 'code editor' };

module.exports = { classify, isAllowed, LABELS };
