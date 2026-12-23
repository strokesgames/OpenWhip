//! "Hold to whip": a quick click of the button still does its normal job, holding it
//! takes the whip out, letting go drops it.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Middle,
    Back,
    Forward,
}

impl Button {
    pub const ALL: [Button; 3] = [Button::Middle, Button::Back, Button::Forward];

    pub fn name(self) -> &'static str {
        match self {
            Button::Middle => "middle",
            Button::Back => "back",
            Button::Forward => "forward",
        }
    }

    pub fn bit(self) -> u8 {
        1 << self as u8
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Not ours: let the event through.
    Pass,
    /// Swallow it and start the hold timer.
    Wait,
    /// It was only a click: swallow this release and replay the click.
    Replay(Button),
    /// Swallow the release and drop the whip.
    Release,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum State {
    #[default]
    Idle,
    Pending(Button),
    Holding(Button),
}

#[derive(Default)]
pub struct Gesture {
    state: State,
}

impl Gesture {
    pub fn is_idle(&self) -> bool {
        self.state == State::Idle
    }

    pub fn down(&mut self, button: Button, eligible: bool) -> Effect {
        let same = matches!(self.state, State::Pending(b) | State::Holding(b) if b == button);
        // A second "down" for the same button means we missed its "up"; start over.
        if eligible && (self.is_idle() || same) {
            self.state = State::Pending(button);
            Effect::Wait
        } else {
            Effect::Pass
        }
    }

    pub fn up(&mut self, button: Button) -> Effect {
        match self.state {
            State::Pending(b) if b == button => {
                self.state = State::Idle;
                Effect::Replay(button)
            }
            State::Holding(b) if b == button => {
                self.state = State::Idle;
                Effect::Release
            }
            _ => Effect::Pass,
        }
    }

    /// The hold timer fired. Returns true if the whip should come out now.
    pub fn held_long_enough(&mut self) -> bool {
        match self.state {
            State::Pending(b) => {
                self.state = State::Holding(b);
                true
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quick_click_is_replayed() {
        let mut g = Gesture::default();
        assert_eq!(g.down(Button::Middle, true), Effect::Wait);
        assert_eq!(g.up(Button::Middle), Effect::Replay(Button::Middle));
        assert!(!g.held_long_enough());
    }

    #[test]
    fn holding_summons_and_releasing_drops() {
        let mut g = Gesture::default();
        g.down(Button::Back, true);
        assert!(g.held_long_enough());
        assert_eq!(g.up(Button::Back), Effect::Release);
        assert!(g.is_idle());
    }

    #[test]
    fn other_buttons_and_other_apps_are_left_alone() {
        let mut g = Gesture::default();
        assert_eq!(g.down(Button::Middle, false), Effect::Pass);
        assert_eq!(g.up(Button::Middle), Effect::Pass);
        g.down(Button::Middle, true);
        assert_eq!(g.down(Button::Back, true), Effect::Pass);
        assert_eq!(g.up(Button::Back), Effect::Pass);
    }
}
