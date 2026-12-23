//! What kind of window is this? We only ever type into the right ones.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Desktop,
    Terminal,
    Editor,
}

const TERMINAL_APPS: &[&str] = &[
    "windowsterminal", "cmd", "powershell", "pwsh", "conhost", "mintty", "wezterm-gui",
    "wezterm", "alacritty", "hyper", "tabby", "warp", "kitty", "ghostty", "rio",
];
const TERMINAL_CLASSES: &[&str] = &[
    "cascadia_hosting_window_class", "consolewindowclass", "mintty", "virtualconsoleclass",
];
const EDITOR_APPS: &[&str] = &["code", "code - insiders", "cursor", "windsurf", "vscodium"];

/// Taskbar, tray overflow, desktop and Start: where the pointer goes on the way to our icon.
const SHELL_CLASSES: &[&str] = &[
    "Shell_TrayWnd", "Shell_SecondaryTrayWnd", "NotifyIconOverflowWindow",
    "TopLevelWindowForOverflowXamlIsland", "Progman", "WorkerW",
    "XamlExplorerHostIslandWindow", "ForegroundStaging",
];
const SHELL_APPS: &[&str] =
    &["shellexperiencehost", "startmenuexperiencehost", "searchhost", "searchapp"];

pub fn classify(app: &str, class: &str) -> Option<Kind> {
    let app = app.to_ascii_lowercase();
    let app = app.strip_suffix(".exe").unwrap_or(&app);
    let class = class.to_ascii_lowercase();

    // A console window can belong to the claude CLI process, so check classes first.
    if TERMINAL_CLASSES.contains(&class.as_str()) {
        Some(Kind::Terminal)
    } else if app == "claude" {
        Some(Kind::Desktop)
    } else if EDITOR_APPS.contains(&app) {
        Some(Kind::Editor)
    } else if TERMINAL_APPS.contains(&app) {
        Some(Kind::Terminal)
    } else {
        None
    }
}

pub fn is_shell(app: &str, class: &str) -> bool {
    SHELL_CLASSES.contains(&class) || SHELL_APPS.contains(&app.to_ascii_lowercase().as_str())
}

pub fn allowed(kind: Option<Kind>, include_editors: bool) -> bool {
    matches!(kind, Some(Kind::Desktop | Kind::Terminal))
        || (include_editors && kind == Some(Kind::Editor))
}

pub fn label(kind: Kind) -> &'static str {
    match kind {
        Kind::Desktop => "Claude desktop app",
        Kind::Terminal => "terminal",
        Kind::Editor => "code editor",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_windows() {
        assert_eq!(classify("Claude", "Chrome_WidgetWin_1"), Some(Kind::Desktop));
        assert_eq!(classify("claude", "ConsoleWindowClass"), Some(Kind::Terminal));
        assert_eq!(
            classify("WindowsTerminal", "CASCADIA_HOSTING_WINDOW_CLASS"),
            Some(Kind::Terminal)
        );
        assert_eq!(classify("Code", "Chrome_WidgetWin_1"), Some(Kind::Editor));
        assert_eq!(classify("firefox", "MozillaWindowClass"), None);
        assert!(is_shell("explorer", "Shell_TrayWnd"));
        assert!(!allowed(Some(Kind::Editor), false));
        assert!(allowed(Some(Kind::Editor), true));
    }
}
