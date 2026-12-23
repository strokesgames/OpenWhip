//! "Control+Alt+W" -> the modifier bits and virtual key RegisterHotKey wants.

pub const ALT: u32 = 1;
pub const CONTROL: u32 = 2;
pub const SHIFT: u32 = 4;
pub const WIN: u32 = 8;

pub fn parse(text: &str) -> Option<(u32, u32)> {
    let mut modifiers = 0;
    let mut key = None;
    for part in text.split('+').map(|p| p.trim().to_ascii_lowercase()) {
        match part.as_str() {
            "control" | "ctrl" | "commandorcontrol" => modifiers |= CONTROL,
            "alt" => modifiers |= ALT,
            "shift" => modifiers |= SHIFT,
            "super" | "win" | "meta" => modifiers |= WIN,
            name => {
                if key.is_some() {
                    return None;
                }
                key = Some(virtual_key(name)?);
            }
        }
    }
    let key = key?;
    // A bare letter as a global hotkey would swallow it everywhere.
    let function_key = (0x70..=0x87).contains(&key);
    (modifiers != 0 || function_key).then_some((modifiers, key))
}

fn virtual_key(name: &str) -> Option<u32> {
    if name == "space" {
        return Some(0x20);
    }
    if let Some(n) = name.strip_prefix('f').and_then(|n| n.parse::<u32>().ok()) {
        return (1..=24).contains(&n).then(|| 0x6F + n);
    }
    let mut chars = name.chars();
    let c = chars.next()?;
    (chars.next().is_none() && c.is_ascii_alphanumeric()).then(|| c.to_ascii_uppercase() as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hotkeys() {
        assert_eq!(parse("Control+Alt+W"), Some((CONTROL | ALT, 'W' as u32)));
        assert_eq!(parse("F8"), Some((0, 0x77)));
        assert_eq!(parse("w"), None);
        assert_eq!(parse(""), None);
        assert_eq!(parse("Ctrl+Foo"), None);
    }
}
