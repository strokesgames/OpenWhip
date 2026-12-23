//! Turns a crack into "Esc, phrase, Enter" in one specific window, or into nothing.

use crate::config::Config;
use crate::targets::{self, Kind};
use std::time::{Duration, Instant};

/// Time the app needs after Esc to stop and return to its input box.
const AFTER_INTERRUPT_MS: u64 = 350;
const BEFORE_ENTER_MS: u64 = 60;
/// Never closer together than this, even once Claude has replied.
const MIN_GAP: Duration = Duration::from_secs(2);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Escape,
    Enter,
}

pub trait Keyboard {
    fn foreground(&mut self) -> Option<isize>;
    fn activate(&mut self, window: isize);
    fn press(&mut self, key: Key);
    fn type_text(&mut self, text: &str);
    fn modifiers_down(&mut self) -> bool;
    fn wait(&mut self, ms: u64);
    /// Note where Claude's logs end, just before a message is sent.
    fn mark_log(&mut self) {}
    /// Has Claude started replying to `phrase`, sent since the last mark?
    fn replied(&mut self, _phrase: &str) -> bool {
        false
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Sent(String),
    Practice(String),
    /// Too soon after the last message; holds the seconds left.
    Cooldown(u64),
    NoTarget,
    ModifierHeld,
    FocusLost,
}

#[derive(Default)]
pub struct Striker {
    last: Option<Instant>,
    /// The last phrase that actually got sent.
    sent: Option<String>,
}

impl Striker {
    pub fn strike(
        &mut self,
        keys: &mut impl Keyboard,
        target: Option<(isize, Kind)>,
        config: &Config,
        now: Instant,
        roll: u64,
    ) -> Outcome {
        // Practice mode sends nothing, so it has nothing to protect.
        let cooldown =
            if config.practice { MIN_GAP } else { Duration::from_millis(config.cooldown_ms) };
        if let Some(last) = self.last {
            let since = now.duration_since(last);
            // Once Claude has replied, Esc no longer puts anything back: skip the wait.
            let answered = since >= MIN_GAP
                && since < cooldown
                && self.sent.as_deref().is_some_and(|phrase| keys.replied(phrase));
            if since < cooldown && !answered {
                return Outcome::Cooldown((cooldown - since).as_secs_f32().ceil() as u64);
            }
        }
        let Some((window, kind)) = target else {
            return Outcome::NoTarget;
        };
        if !targets::allowed(Some(kind), config.include_editors) || config.phrases.is_empty() {
            return Outcome::NoTarget;
        }
        let phrase = config.phrases[(roll % config.phrases.len() as u64) as usize].clone();
        if config.practice {
            self.last = Some(now);
            return Outcome::Practice(phrase);
        }
        if keys.modifiers_down() {
            return Outcome::ModifierHeld;
        }
        if keys.foreground() != Some(window) {
            keys.activate(window);
            keys.wait(80);
            if keys.foreground() != Some(window) {
                return Outcome::FocusLost;
            }
        }

        self.last = Some(now);
        self.sent = None;
        keys.press(Key::Escape);
        keys.wait(AFTER_INTERRUPT_MS);
        if keys.foreground() != Some(window) {
            return Outcome::FocusLost;
        }
        keys.type_text(&phrase);
        keys.wait(BEFORE_ENTER_MS);
        if keys.foreground() != Some(window) {
            return Outcome::FocusLost;
        }
        keys.mark_log();
        keys.press(Key::Enter);
        self.sent = Some(phrase.clone());
        Outcome::Sent(phrase)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Fake {
        log: Vec<String>,
        foreground: isize,
        can_activate: bool,
        steal_focus_while_typing: bool,
        modifiers: bool,
        claude_replied: bool,
    }

    impl Keyboard for Fake {
        fn foreground(&mut self) -> Option<isize> {
            Some(self.foreground)
        }
        fn activate(&mut self, window: isize) {
            if self.can_activate {
                self.foreground = window;
            }
        }
        fn press(&mut self, key: Key) {
            self.log.push(format!("{key:?}"));
        }
        fn type_text(&mut self, text: &str) {
            self.log.push(format!("type:{text}"));
            if self.steal_focus_while_typing {
                self.foreground = 99;
                self.can_activate = false;
            }
        }
        fn modifiers_down(&mut self) -> bool {
            self.modifiers
        }
        fn wait(&mut self, _ms: u64) {}
        fn replied(&mut self, _phrase: &str) -> bool {
            self.claude_replied
        }
    }

    fn config() -> Config {
        Config { phrases: vec!["GO".into()], ..Config::default() }
    }

    fn fake() -> Fake {
        Fake { foreground: 1, can_activate: true, ..Fake::default() }
    }

    const CLAUDE: Option<(isize, Kind)> = Some((1, Kind::Desktop));

    #[test]
    fn sends_escape_phrase_enter() {
        let mut keys = fake();
        let out = Striker::default().strike(&mut keys, CLAUDE, &config(), Instant::now(), 7);
        assert_eq!(out, Outcome::Sent("GO".into()));
        assert_eq!(keys.log, ["Escape", "type:GO", "Enter"]);
    }

    #[test]
    fn whips_within_ten_seconds_do_not_interrupt_again() {
        let (mut keys, mut striker, start) = (fake(), Striker::default(), Instant::now());
        striker.strike(&mut keys, CLAUDE, &config(), start, 0);
        let soon = start + Duration::from_millis(1000);
        assert_eq!(striker.strike(&mut keys, CLAUDE, &config(), soon, 0), Outcome::Cooldown(9));
        assert_eq!(keys.log.len(), 3, "no Esc while the last message may be unanswered");
        let later = start + Duration::from_secs(10);
        assert!(matches!(striker.strike(&mut keys, CLAUDE, &config(), later, 0), Outcome::Sent(_)));
        assert_eq!(keys.log.len(), 6);
    }

    #[test]
    fn a_reply_skips_the_wait() {
        let (mut keys, mut striker, start) = (fake(), Striker::default(), Instant::now());
        striker.strike(&mut keys, CLAUDE, &config(), start, 0);
        keys.claude_replied = true;
        let at = |secs| start + Duration::from_secs(secs);
        let too_soon = striker.strike(&mut keys, CLAUDE, &config(), at(1), 0);
        assert_eq!(too_soon, Outcome::Cooldown(9));
        assert!(matches!(striker.strike(&mut keys, CLAUDE, &config(), at(3), 0), Outcome::Sent(_)));
        keys.claude_replied = false;
        assert_eq!(striker.strike(&mut keys, CLAUDE, &config(), at(6), 0), Outcome::Cooldown(7));
    }

    #[test]
    fn nothing_is_typed_without_a_valid_target() {
        let mut keys = fake();
        for target in [None, Some((1, Kind::Editor))] {
            let out = Striker::default().strike(&mut keys, target, &config(), Instant::now(), 0);
            assert_eq!(out, Outcome::NoTarget);
        }
        assert!(keys.log.is_empty());
    }

    #[test]
    fn enter_is_not_pressed_if_focus_moves() {
        let mut keys = Fake { steal_focus_while_typing: true, ..fake() };
        let out = Striker::default().strike(&mut keys, CLAUDE, &config(), Instant::now(), 0);
        assert_eq!(out, Outcome::FocusLost);
        assert_eq!(keys.log, ["Escape", "type:GO"]);
    }

    #[test]
    fn practice_and_held_modifiers_press_nothing() {
        let mut keys = fake();
        let practice = Config { practice: true, ..config() };
        let out = Striker::default().strike(&mut keys, CLAUDE, &practice, Instant::now(), 0);
        assert_eq!(out, Outcome::Practice("GO".into()));
        keys.modifiers = true;
        let out = Striker::default().strike(&mut keys, CLAUDE, &config(), Instant::now(), 0);
        assert_eq!(out, Outcome::ModifierHeld);
        assert!(keys.log.is_empty());
    }
}
