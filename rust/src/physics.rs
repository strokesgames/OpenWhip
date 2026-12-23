//! The whip: a Verlet rope pinned to the hand. Tuned like the original, but stepped at a
//! fixed 60 Hz, and it only cracks when you actually flick.

pub const STEP_SECS: f32 = 1.0 / 60.0;
pub const SEGMENTS: usize = 28;

const SEGMENT_LENGTH: f32 = 25.0;
const TAPER: f32 = 0.6;
const GRAVITY: f32 = 1.2;
const DROP_GRAVITY: f32 = 0.95;
const DAMPING: f32 = 0.96;
const CONSTRAINT_ITERS: usize = 20;
const MAX_STRETCH: f32 = 1.2;
const BASE_ANGLE: f32 = -1.12;
const AIM_BY_X: f32 = 0.4;
const AIM_BY_Y: f32 = 0.2;
const AIM_CLAMP: f32 = 2.0;
const HANDLE_SPRING: f32 = 0.7;
const ANGULAR_DAMPING: f32 = 0.078;
const POSE_SEGMENTS: usize = 2;
const POSE_STIFF_START: f32 = 0.9;
const POSE_STIFF_END: f32 = 0.8;
const HANDLE_BEND_DEG: f32 = 16.0;
const TIP_BEND_DEG: f32 = 130.0;
const RIGIDITY_START: f32 = 0.8;
const RIGIDITY_END: f32 = 0.12;
const WALL_BOUNCE: f32 = 0.42;
const WALL_FRICTION: f32 = 0.86;
const ARC_WIDTH: f32 = 260.0;
const ARC_HEIGHT: f32 = 185.0;

/// Tip speed (px per step) that counts as a crack, at sensitivity 1.
const CRACK_SPEED: f32 = 150.0;
/// Hand speed (px per step) that counts as a flick, at sensitivity 1.
const FLICK_SPEED: f32 = 32.0;
/// A crack must follow a flick within this many steps.
const FLICK_MEMORY: u32 = 24;
const GRACE_STEPS: u32 = 18;
const CRACK_GAP_STEPS: u32 = 12;

#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Point {
    pub x: f32,
    pub y: f32,
    pub px: f32,
    pub py: f32,
}

pub struct Whip {
    pub points: [Point; SEGMENTS],
    angle: f32,
    spin: f32,
    hand: (f32, f32),
    since_flick: u32,
    since_crack: u32,
    age: u32,
    crack_speed: f32,
    flick_speed: f32,
    dropping: bool,
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn segment_length(i: usize) -> f32 {
    let t = i as f32 / (SEGMENTS - 1) as f32;
    SEGMENT_LENGTH * (1.0 - t * (1.0 - TAPER))
}

fn wrap_angle(a: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    (a + PI).rem_euclid(TAU) - PI
}

impl Whip {
    pub fn new(hand: (f32, f32), sensitivity: f32) -> Whip {
        let mut points = [Point::default(); SEGMENTS];
        for (i, p) in points.iter_mut().enumerate() {
            let t = i as f32 / (SEGMENTS - 1) as f32;
            p.x = hand.0 + t * ARC_WIDTH;
            p.y = hand.1 - (t * std::f32::consts::PI * 0.75).sin() * ARC_HEIGHT;
            p.px = p.x;
            p.py = p.y;
        }
        Whip {
            points,
            angle: BASE_ANGLE,
            spin: 0.0,
            hand,
            since_flick: u32::MAX,
            since_crack: u32::MAX,
            age: 0,
            crack_speed: CRACK_SPEED / sensitivity,
            flick_speed: FLICK_SPEED / sensitivity,
            dropping: false,
        }
    }

    /// Let go. The handle keeps the hand's momentum, so a release mid-swing throws it.
    pub fn let_go(&mut self) {
        self.dropping = true;
    }

    pub fn is_dropping(&self) -> bool {
        self.dropping
    }

    pub fn has_fallen(&self, bounds: &Bounds) -> bool {
        self.dropping && self.points.iter().all(|p| p.y > bounds.bottom + 60.0)
    }

    pub fn tip_speed(&self) -> f32 {
        let tip = &self.points[SEGMENTS - 1];
        (tip.x - tip.px).hypot(tip.y - tip.py)
    }

    /// Largest movement of any link in the last step; near zero means the whip is at rest.
    pub fn motion(&self) -> f32 {
        self.points
            .iter()
            .fold(0.0, |m, p| m.max((p.x - p.px).abs()).max((p.y - p.py).abs()))
    }

    /// Advance 1/60 s. Returns where the tip was if it cracked.
    pub fn step(&mut self, hand: (f32, f32), bounds: &Bounds) -> Option<(f32, f32)> {
        let moved = (hand.0 - self.hand.0, hand.1 - self.hand.1);
        self.age = self.age.saturating_add(1);
        self.since_crack = self.since_crack.saturating_add(1);
        self.since_flick = self.since_flick.saturating_add(1);
        if moved.0.hypot(moved.1) >= self.flick_speed {
            self.since_flick = 0;
        }

        if !self.dropping {
            self.aim(moved);
        }
        let gravity = if self.dropping { DROP_GRAVITY } else { GRAVITY };
        let first_free = usize::from(!self.dropping);
        for p in self.points.iter_mut().skip(first_free) {
            let vx = (p.x - p.px) * DAMPING;
            let vy = (p.y - p.py) * DAMPING;
            p.px = p.x;
            p.py = p.y;
            p.x += vx;
            p.y += vy + gravity;
        }
        if !self.dropping {
            self.points[0] = Point { x: hand.0, y: hand.1, px: self.hand.0, py: self.hand.1 };
        }
        self.hand = hand;

        self.cap_stretch();
        self.hit_walls(bounds);
        self.pose_handle();
        for _ in 0..CONSTRAINT_ITERS {
            self.hold_lengths();
            self.limit_bends();
            self.pose_handle();
            self.cap_stretch();
            self.hit_walls(bounds);
        }

        let cracked = !self.dropping
            && self.age >= GRACE_STEPS
            && self.since_crack >= CRACK_GAP_STEPS
            && self.since_flick <= FLICK_MEMORY
            && self.tip_speed() >= self.crack_speed;
        cracked.then(|| {
            self.since_crack = 0;
            let tip = &self.points[SEGMENTS - 1];
            (tip.x, tip.y)
        })
    }

    /// The handle springs towards an angle that follows how the hand is moving.
    fn aim(&mut self, moved: (f32, f32)) {
        let swing = (moved.0 * AIM_BY_X + moved.1 * AIM_BY_Y).clamp(-AIM_CLAMP, AIM_CLAMP);
        let error = wrap_angle(BASE_ANGLE + swing - self.angle);
        self.spin = (self.spin + error * HANDLE_SPRING) * ANGULAR_DAMPING;
        self.angle = wrap_angle(self.angle + self.spin);
    }

    fn pose_handle(&mut self) {
        if self.dropping {
            return;
        }
        let (dy, dx) = self.angle.sin_cos();
        for i in 1..=POSE_SEGMENTS {
            let t = (i - 1) as f32 / (POSE_SEGMENTS - 1).max(1) as f32;
            let stiffness = lerp(POSE_STIFF_START, POSE_STIFF_END, t);
            let prev = self.points[i - 1];
            let length = segment_length(i - 1);
            let p = &mut self.points[i];
            p.x = lerp(p.x, prev.x + dx * length, stiffness);
            p.y = lerp(p.y, prev.y + dy * length, stiffness);
        }
    }

    fn hold_lengths(&mut self) {
        for i in 0..SEGMENTS - 1 {
            let (a, b) = (self.points[i], self.points[i + 1]);
            let (dx, dy) = (b.x - a.x, b.y - a.y);
            let dist = dx.hypot(dy).max(0.0001);
            let diff = (dist - segment_length(i)) / dist * 0.5;
            let (ox, oy) = (dx * diff, dy * diff);
            if i == 0 && !self.dropping {
                self.points[1].x -= ox * 2.0;
                self.points[1].y -= oy * 2.0;
            } else {
                self.points[i].x += ox;
                self.points[i].y += oy;
                self.points[i + 1].x -= ox;
                self.points[i + 1].y -= oy;
            }
        }
    }

    /// Stiff near the handle, floppy at the tip.
    fn limit_bends(&mut self) {
        use std::f32::consts::PI;
        for i in 1..SEGMENTS - 1 {
            let (a, b, c) = (self.points[i - 1], self.points[i], self.points[i + 1]);
            let l1 = (a.x - b.x).hypot(a.y - b.y).max(0.0001);
            let l2 = (c.x - b.x).hypot(c.y - b.y).max(0.0001);
            let (n1x, n1y) = ((a.x - b.x) / l1, (a.y - b.y) / l1);
            let (n2x, n2y) = ((c.x - b.x) / l2, (c.y - b.y) / l2);
            let angle = (n1x * n2x + n1y * n2y).clamp(-1.0, 1.0).acos();
            let t = i as f32 / (SEGMENTS - 2) as f32;
            let max_bend = lerp(HANDLE_BEND_DEG, TIP_BEND_DEG, t).to_radians();
            if PI - angle <= max_bend {
                continue;
            }
            let side = if n1x * n2y - n1y * n2x >= 0.0 { 1.0 } else { -1.0 };
            let (sin, cos) = (n1y.atan2(n1x) + side * (PI - max_bend)).sin_cos();
            let rigidity = lerp(RIGIDITY_START, RIGIDITY_END, t);
            let p = &mut self.points[i + 1];
            p.x = lerp(p.x, b.x + cos * l2, rigidity);
            p.y = lerp(p.y, b.y + sin * l2, rigidity);
        }
    }

    fn cap_stretch(&mut self) {
        for i in 0..SEGMENTS - 1 {
            let a = self.points[i];
            let b = &mut self.points[i + 1];
            let (dx, dy) = (b.x - a.x, b.y - a.y);
            let dist = dx.hypot(dy).max(0.0001);
            let max = segment_length(i) * MAX_STRETCH;
            if dist > max {
                b.x = a.x + dx * (max / dist);
                b.y = a.y + dy * (max / dist);
            }
        }
    }

    fn hit_walls(&mut self, bounds: &Bounds) {
        if self.dropping {
            return;
        }
        for p in self.points.iter_mut().skip(1) {
            let (mut vx, mut vy) = (p.x - p.px, p.y - p.py);
            let mut hit = false;
            if p.x < bounds.left || p.x > bounds.right {
                let inward = if p.x < bounds.left { 1.0 } else { -1.0 };
                p.x = p.x.clamp(bounds.left, bounds.right);
                if vx * inward < 0.0 {
                    vx = -vx * WALL_BOUNCE;
                }
                vy *= WALL_FRICTION;
                hit = true;
            }
            if p.y < bounds.top || p.y > bounds.bottom {
                let inward = if p.y < bounds.top { 1.0 } else { -1.0 };
                p.y = p.y.clamp(bounds.top, bounds.bottom);
                if vy * inward < 0.0 {
                    vy = -vy * WALL_BOUNCE;
                }
                vx *= WALL_FRICTION;
                hit = true;
            }
            if hit {
                p.px = p.x - vx;
                p.py = p.y - vy;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Bounds = Bounds { left: 0.0, top: 0.0, right: 1920.0, bottom: 1080.0 };
    const HOME: (f32, f32) = (800.0, 600.0);

    /// Settle, then move the hand along `path(t_seconds)` and count cracks.
    fn cracks(seconds: f32, path: impl Fn(f32) -> (f32, f32)) -> (u32, f32) {
        let mut whip = Whip::new(HOME, 1.0);
        for _ in 0..90 {
            whip.step(HOME, &SCREEN);
        }
        let (mut count, mut fastest) = (0, 0.0f32);
        for i in 0..(seconds / STEP_SECS) as u32 {
            let (dx, dy) = path(i as f32 * STEP_SECS);
            count += u32::from(whip.step((HOME.0 + dx, HOME.1 + dy), &SCREEN).is_some());
            fastest = fastest.max(whip.tip_speed());
        }
        (count, fastest)
    }

    /// Out and back, `reach` pixels, one way taking `secs`.
    fn flick(reach: f32, secs: f32) -> impl Fn(f32) -> (f32, f32) {
        move |t| {
            let phase = (t / secs).min(2.0);
            let k = if phase <= 1.0 { phase } else { 2.0 - phase };
            (-reach * k, reach * 0.3 * k)
        }
    }

    #[test]
    fn a_still_hand_never_cracks() {
        assert_eq!(cracks(3.0, |_| (0.0, 0.0)).0, 0);
    }

    #[test]
    fn ordinary_pointing_never_cracks() {
        let (slow, v1) = cracks(3.0, |t| (200.0 * (t * 2.0).sin(), 80.0 * t.sin()));
        let (normal, v2) = cracks(2.0, |t| (600.0 * (t / 0.6).min(1.0), 0.0));
        println!("gentle tip {v1:.0}, point-and-stop tip {v2:.0}");
        assert_eq!((slow, normal), (0, 0));
    }

    #[test]
    fn a_wrist_flick_cracks() {
        for (reach, secs) in [(300.0, 0.1), (400.0, 0.12), (500.0, 0.1)] {
            let (count, fastest) = cracks(1.0, flick(reach, secs));
            println!("flick {reach}px/{secs}s: tip {fastest:.0}, cracks {count}");
            assert!(count >= 1, "flick of {reach}px in {secs}s did not crack");
        }
    }

    #[test]
    fn let_go_falls_off_the_screen() {
        let mut whip = Whip::new(HOME, 1.0);
        whip.let_go();
        for _ in 0..600 {
            assert!(whip.step(HOME, &SCREEN).is_none());
        }
        assert!(whip.has_fallen(&SCREEN));
    }

    #[test]
    fn stays_inside_the_screen_and_finite() {
        let mut whip = Whip::new((5.0, 5.0), 2.0);
        for i in 0..600 {
            let hand = if i % 8 < 4 { (5.0, 5.0) } else { (1900.0, 1060.0) };
            whip.step(hand, &SCREEN);
            for p in &whip.points {
                assert!(p.x.is_finite() && p.y.is_finite());
                assert!(p.x > -200.0 && p.x < 2120.0, "x = {}", p.x);
            }
        }
    }
}
