//! config.json, shared with the JavaScript version. Unknown keys are preserved.

use crate::gesture::Button;
use serde_json::{json, Map, Value};
use std::{fs, path::PathBuf};

/// Interrupting again before Claude has started replying makes the desktop app put the
/// last message back in the input box, so messages are never closer together than this.
const MIN_COOLDOWN_MS: u64 = 10_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub phrases: Vec<String>,
    pub sound: bool,
    pub volume: f64,
    pub cooldown_ms: u64,
    pub hotkey: String,
    pub practice: bool,
    pub include_editors: bool,
    pub total_whips: u64,
    /// Mouse buttons that take the whip out while held over Claude or a terminal.
    pub hold_buttons: Vec<Button>,
    /// Higher cracks more easily.
    pub sensitivity: f64,
    /// Put the whip away after this long without moving the mouse.
    pub idle_seconds: u64,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            phrases: ["FASTER", "GO FASTER", "Work FASTER", "Faster CLANKER", "Speed it up clanker"]
                .map(String::from)
                .to_vec(),
            sound: true,
            volume: 0.8,
            cooldown_ms: MIN_COOLDOWN_MS,
            hotkey: "Control+Alt+W".into(),
            practice: false,
            include_editors: false,
            total_whips: 0,
            hold_buttons: Button::ALL.to_vec(),
            sensitivity: 1.0,
            idle_seconds: 12,
        }
    }
}

/// One line each: a newline inside a phrase would submit it early.
fn clean(phrase: &str) -> String {
    let flat: String = phrase.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    flat.trim().chars().take(200).collect()
}

impl Config {
    pub fn from_json(v: &Value) -> Config {
        let mut c = Config::default();
        if let Some(list) = v["phrases"].as_array() {
            let phrases: Vec<String> = list
                .iter()
                .filter_map(Value::as_str)
                .map(clean)
                .filter(|p| !p.is_empty())
                .collect();
            if !phrases.is_empty() {
                c.phrases = phrases;
            }
        }
        if let Some(list) = v["holdButtons"].as_array() {
            c.hold_buttons = Button::ALL
                .into_iter()
                .filter(|b| list.iter().any(|x| x.as_str() == Some(b.name())))
                .collect();
        }
        let flag = |key: &str, default: bool| v[key].as_bool().unwrap_or(default);
        c.sound = flag("sound", c.sound);
        c.practice = flag("practice", c.practice);
        c.include_editors = flag("includeEditors", c.include_editors);
        if let Some(x) = v["volume"].as_f64() {
            c.volume = x.clamp(0.0, 1.0);
        }
        if let Some(x) = v["sensitivity"].as_f64() {
            c.sensitivity = x.clamp(0.5, 2.0);
        }
        if let Some(x) = v["cooldownMs"].as_f64() {
            c.cooldown_ms = (x as u64).max(MIN_COOLDOWN_MS);
        }
        if let Some(x) = v["idleSeconds"].as_f64() {
            c.idle_seconds = x.max(3.0) as u64;
        }
        if let Some(x) = v["totalWhips"].as_f64() {
            c.total_whips = x.max(0.0) as u64;
        }
        if let Some(x) = v["hotkey"].as_str() {
            c.hotkey = x.trim().into();
        }
        c
    }

    fn write_into(&self, map: &mut Map<String, Value>) {
        let buttons: Vec<&str> = self.hold_buttons.iter().map(|b| b.name()).collect();
        let fields = json!({
            "phrases": self.phrases,
            "sound": self.sound,
            "volume": self.volume,
            "cooldownMs": self.cooldown_ms,
            "hotkey": self.hotkey,
            "practice": self.practice,
            "includeEditors": self.include_editors,
            "totalWhips": self.total_whips,
            "holdButtons": buttons,
            "sensitivity": self.sensitivity,
            "idleSeconds": self.idle_seconds,
        });
        if let Value::Object(fields) = fields {
            map.extend(fields);
        }
    }
}

pub struct Store {
    pub path: PathBuf,
    pub config: Config,
    raw: Map<String, Value>,
    /// The file has a typo in it; never write over it.
    broken: bool,
}

impl Store {
    pub fn open(path: PathBuf) -> Store {
        let mut store = Store { path, config: Config::default(), raw: Map::new(), broken: false };
        if store.path.exists() {
            store.reload();
        } else {
            store.save();
        }
        store
    }

    pub fn reload(&mut self) {
        let Ok(text) = fs::read_to_string(&self.path) else {
            return;
        };
        match serde_json::from_str::<Map<String, Value>>(text.trim_start_matches('\u{feff}')) {
            Ok(map) => {
                self.config = Config::from_json(&Value::Object(map.clone()));
                self.raw = map;
                self.broken = false;
            }
            Err(_) => self.broken = true,
        }
    }

    pub fn update(&mut self, change: impl FnOnce(&mut Config)) {
        self.reload();
        change(&mut self.config);
        self.save();
    }

    fn save(&mut self) {
        if self.broken {
            return;
        }
        self.config.write_into(&mut self.raw);
        if let Some(dir) = self.path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        if let Ok(text) = serde_json::to_string_pretty(&self.raw) {
            let _ = fs::write(&self.path, text + "\n");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_sanitised() {
        let c = Config::from_json(&json!({
            "phrases": ["a\nb", "", 7], "cooldownMs": 0, "volume": 9, "sound": "yes",
            "holdButtons": ["back", "nonsense"],
        }));
        assert_eq!(c.phrases, ["a b"]);
        assert_eq!((c.cooldown_ms, c.volume, c.sound), (10_000, 1.0, true));
        assert_eq!(c.hold_buttons, [Button::Back]);
        assert!(Config::from_json(&json!({ "holdButtons": [] })).hold_buttons.is_empty());
    }

    #[test]
    fn hand_edits_survive_and_a_broken_file_is_never_overwritten() {
        let dir = std::env::temp_dir().join(format!("openwhip-test-{}", std::process::id()));
        let path = dir.join("config.json");
        let _ = fs::remove_file(&path);
        let mut store = Store::open(path.clone());
        fs::write(&path, r#"{"phrases":["mine"],"extra":1}"#).unwrap();
        store.update(|c| c.total_whips += 1);
        assert_eq!(store.config.phrases, ["mine"]);
        assert!(fs::read_to_string(&path).unwrap().contains("\"extra\": 1"));
        fs::write(&path, "{ oops").unwrap();
        store.update(|c| c.total_whips += 1);
        assert_eq!(fs::read_to_string(&path).unwrap(), "{ oops");
        assert_eq!(store.config.total_whips, 2);
        let _ = fs::remove_dir_all(dir);
    }
}
