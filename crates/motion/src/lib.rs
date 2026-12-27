//! Springs that can be interrupted at any moment without a jump, and the motion
//! tokens the shell is built from. No OS code.

use std::time::{Duration, Instant};

/// A mass-1 spring. `omega` is the undamped angular frequency in rad/s, `zeta` the damping ratio.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    pub omega: f32,
    pub zeta: f32,
}

impl Spring {
    pub const fn new(omega: f32, zeta: f32) -> Self {
        Self { omega, zeta }
    }

    /// What Windows calls the period of a spring animation. Despite the name it is not the time of
    /// one oscillation but the inverse of the angular frequency (measured, not documented).
    pub fn period(&self) -> Duration {
        Duration::from_secs_f32(1.0 / self.omega)
    }

    /// Position and velocity `t` seconds after starting at `x0` with velocity `v0`.
    pub fn sample(&self, x0: f32, v0: f32, target: f32, t: f32) -> (f32, f32) {
        let (w, z, d) = (self.omega, self.zeta, x0 - target);
        if t <= 0.0 {
            return (x0, v0);
        }
        if (z - 1.0).abs() < 1e-3 {
            let c = v0 + w * d;
            let e = (-w * t).exp();
            return (target + (d + c * t) * e, (c - w * (d + c * t)) * e);
        }
        if z < 1.0 {
            let wd = w * (1.0 - z * z).sqrt();
            let e = (-z * w * t).exp();
            let b = (v0 + z * w * d) / wd;
            let (s, c) = (wd * t).sin_cos();
            let x = e * (d * c + b * s);
            let v = -z * w * x + e * wd * (b * c - d * s);
            return (target + x, v);
        }
        let q = w * (z * z - 1.0).sqrt();
        let (r1, r2) = (-z * w + q, -z * w - q);
        let c2 = (v0 - r1 * d) / (r2 - r1);
        let c1 = d - c2;
        let (e1, e2) = ((r1 * t).exp(), (r2 * t).exp());
        (target + c1 * e1 + c2 * e2, c1 * r1 * e1 + c2 * r2 * e2)
    }

    /// Time until the envelope is within `eps` of the travelled distance.
    pub fn settle(&self, eps: f32) -> f32 {
        let decay = if self.zeta <= 1.0 { self.zeta * self.omega } else { self.omega * (self.zeta - (self.zeta * self.zeta - 1.0).sqrt()) };
        -eps.ln() / decay
    }

    pub fn overshoot(&self) -> f32 {
        if self.zeta >= 1.0 {
            0.0
        } else {
            (-self.zeta * std::f32::consts::PI / (1.0 - self.zeta * self.zeta).sqrt()).exp()
        }
    }
}

/// Cubic Bézier timing with horizontal tangents at each end. The compositor
/// and interrupted animations both use the same two time coordinates.
#[derive(Clone, Copy, Debug)]
pub struct Tween {
    pub duration: Duration,
    pub x1: f32,
    pub x2: f32,
}

impl Tween {
    /// Progress and velocity per second. Invert x(t) to get the same position
    /// as the compositor at the instant a new target interrupts this one.
    fn sample(self, elapsed: Duration) -> (f32, f32) {
        if elapsed >= self.duration {
            return (1.0, 0.0);
        }
        if elapsed.is_zero() {
            return (0.0, 0.0);
        }
        let seconds = self.duration.as_secs_f32();
        let x = elapsed.as_secs_f32() / seconds;
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..20 {
            let t = (lo + hi) * 0.5;
            let a = 1.0 - t;
            let at = 3.0 * t * a * (a * self.x1 + t * self.x2) + t * t * t;
            if at < x {
                lo = t;
            } else {
                hi = t;
            }
        }
        let t = (lo + hi) * 0.5;
        let a = 1.0 - t;
        let dx = a * a * self.x1 + 2.0 * t * a * (self.x2 - self.x1) + t * t * (1.0 - self.x2);
        (t * t * (3.0 - 2.0 * t), 2.0 * t * a / (dx * seconds))
    }
}

/// A value on a spring. Mirrors what the compositor runs, so a new target can start
/// from the exact position and velocity on screen.
#[derive(Clone, Copy, Debug)]
pub struct Animated {
    pub spring: Spring,
    from: f32,
    velocity: f32,
    target: f32,
    start: Instant,
    instant: bool,
    tween: Option<Tween>,
}

impl Animated {
    pub fn new(value: f32) -> Self {
        Self { spring: Spring::new(15.0, 1.0), from: value, velocity: 0.0, target: value, start: Instant::now(), instant: true, tween: None }
    }
    pub fn target(&self) -> f32 {
        self.target
    }
    pub fn at(&self, now: Instant) -> (f32, f32) {
        if self.instant {
            return (self.target, 0.0);
        }
        let elapsed = now.saturating_duration_since(self.start);
        if let Some(tween) = self.tween {
            if elapsed >= tween.duration {
                return (self.target, 0.0);
            }
            let (progress, speed) = tween.sample(elapsed);
            let change = self.target - self.from;
            return (self.from + change * progress, change * speed);
        }
        let t = elapsed.as_secs_f32();
        if t > self.spring.settle(0.0005) {
            return (self.target, 0.0);
        }
        self.spring.sample(self.from, self.velocity, self.target, t)
    }
    pub fn value(&self, now: Instant) -> f32 {
        self.at(now).0
    }
    pub fn settled(&self, now: Instant) -> bool {
        if let Some(tween) = self.tween {
            return now.saturating_duration_since(self.start) >= tween.duration;
        }
        self.instant || now.saturating_duration_since(self.start).as_secs_f32() > self.spring.settle(0.0005)
    }
    /// Deadline for work that needs the final geometry, without a per-frame timer.
    pub fn end(&self) -> Instant {
        if self.instant {
            self.start
        } else if let Some(tween) = self.tween {
            self.start + tween.duration
        } else {
            self.start + Duration::from_secs_f32(self.spring.settle(0.0005)) + Duration::from_millis(1)
        }
    }
    pub fn set(&mut self, value: f32) {
        *self = Self { target: value, from: value, velocity: 0.0, instant: true, tween: None, ..*self };
    }
    pub fn smooth_to(&mut self, now: Instant, target: f32, tween: Tween) {
        *self = Self { from: self.value(now), target, start: now, instant: tween.duration.is_zero(), tween: Some(tween), ..*self };
    }
    /// Head for `target`, keeping position and velocity. Returns the starting velocity.
    pub fn go(&mut self, now: Instant, target: f32, spring: Option<Spring>) -> f32 {
        let Some(spring) = spring else {
            self.set(target);
            return 0.0;
        };
        let (x, v) = self.at(now);
        *self = Self { spring, from: x, velocity: v, target, start: now, instant: (x - target).abs() < 1e-4 && v.abs() < 1e-3, tween: None };
        v
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Style {
    #[default]
    Springy,
    Calm,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Speed {
    Relaxed,
    #[default]
    Normal,
    Snappy,
}

/// Every duration and spring in the shell comes from here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Motion {
    pub style: Style,
    pub speed: Speed,
    /// Windows' "Animation effects" is off: everything arrives at once.
    pub reduced: bool,
}

impl Motion {
    fn k(&self) -> f32 {
        match self.speed {
            Speed::Relaxed => 0.72,
            Speed::Normal => 1.0,
            Speed::Snappy => 1.4,
        }
    }
    fn spring(&self, omega: f32, zeta: f32) -> Option<Spring> {
        if self.reduced {
            return None;
        }
        let zeta = if self.style == Style::Calm { 1.0 } else { zeta };
        Some(Spring::new(omega * self.k(), zeta))
    }
    fn time(&self, ms: f32) -> Duration {
        if self.reduced {
            Duration::ZERO
        } else {
            Duration::from_secs_f32(ms / 1000.0 / self.k())
        }
    }
    /// The pill growing into a panel, an island opening.
    pub fn panel(&self) -> Option<Spring> {
        self.spring(15.0, 0.78)
    }
    /// Shrinking back never overshoots: a bounce on the way out reads as a glitch.
    pub fn retreat(&self) -> Option<Spring> {
        self.spring(19.0, 1.0)
    }
    /// A quick response to the click, then a long, gentle arrival.
    pub fn music_open(&self) -> Tween {
        Tween { duration: self.time(400.0), x1: 0.18, x2: 0.24 }
    }
    pub fn music_slide(&self) -> Tween {
        Tween { duration: self.time(300.0), x1: 0.50, x2: 0.55 }
    }
    /// Begin narrowing during the last few pixels of the descent.
    pub fn music_narrow_at(&self) -> Duration {
        self.time(252.0)
    }
    pub fn music_narrow(&self) -> Tween {
        Tween { duration: self.time(285.0), x1: 0.28, x2: 0.32 }
    }
    /// Selection rings, dragged things finding their place, icon magnification.
    pub fn follow(&self) -> Option<Spring> {
        self.spring(22.0, 0.82)
    }
    pub fn content_in(&self) -> Duration {
        self.time(150.0)
    }
    pub fn content_out(&self) -> Duration {
        self.time(80.0)
    }
    pub fn popover(&self) -> Duration {
        self.time(140.0)
    }
    /// Coming over the edge of the screen. `near` is 1 at the pointer and falls to 0 far from it:
    /// what is close swings the most, so the bar looks fullest where the pointer is.
    pub fn emerge(&self, near: f32) -> Option<Spring> {
        self.spring(23.0 + 4.0 * near, 0.78 - 0.24 * near)
    }
    /// Going back over it.
    pub fn sink(&self) -> Option<Spring> {
        self.spring(24.0, 1.0)
    }
    /// When the wave that starts at the pointer gets `far` away from it.
    pub fn wave(&self, far: f32) -> Duration {
        self.time((far / 8.0).clamp(0.0, 120.0))
    }
    /// Something small that was let go, or has just appeared.
    pub fn bounce(&self) -> Option<Spring> {
        self.spring(25.0, 0.42)
    }
    /// What hangs on the pointer swings back.
    pub fn swing(&self) -> Option<Spring> {
        self.spring(13.0, 0.5)
    }
    /// One hop of an icon, from the ground to the ground.
    pub fn hop(&self) -> Duration {
        if self.style == Style::Calm {
            Duration::ZERO
        } else {
            self.time(520.0)
        }
    }
    /// Light spreading from a click.
    pub fn bloom(&self) -> Duration {
        self.time(420.0)
    }
    /// A picture on its way across the screen; not at all for those who like it calm.
    pub fn flight(&self) -> Duration {
        if self.style == Style::Calm {
            Duration::ZERO
        } else {
            self.time(560.0)
        }
    }
    /// Hover and press feedback drawn by the app itself.
    pub fn feedback(&self) -> Option<Spring> {
        self.spring(32.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn music_curves_are_continuous_across_speed_settings_and_interruptions() {
        for speed in [Speed::Relaxed, Speed::Normal, Speed::Snappy] {
            let m = Motion { speed, ..Motion::default() };
            let reduced = Motion { reduced: true, ..m };
            let remaining = 1.0 - m.music_slide().sample(m.music_narrow_at()).0;
            assert!((0.025..0.08).contains(&remaining));
            assert!(m.music_slide().duration < m.music_open().duration);
            assert!(reduced.music_narrow_at().is_zero());
            for t in [reduced.music_open(), reduced.music_slide(), reduced.music_narrow()] {
                assert_eq!(t.sample(Duration::ZERO), (1.0, 0.0));
            }
            for t in [m.music_open(), m.music_slide(), m.music_narrow()] {
                let mut last = 0.0;
                for i in 1..100 {
                    let at = t.duration * i / 100;
                    let (p, velocity) = t.sample(at);
                    assert!(p > last && p <= 1.0);
                    let dt = Duration::from_micros(500);
                    let slope = (t.sample(at + dt).0 - t.sample(at - dt).0) / (2.0 * dt.as_secs_f32());
                    assert!((slope - velocity).abs() < 0.01);
                    last = p;
                }
                assert_eq!(t.sample(t.duration), (1.0, 0.0));
            }
            let start = Instant::now();
            let mut width = Animated::new(280.0);
            width.smooth_to(start, 864.0, m.music_open());
            let reverse = start + m.music_open().duration / 3;
            let at = width.value(reverse);
            width.smooth_to(reverse, 280.0, m.music_narrow());
            assert_eq!(width.value(reverse), at);
            assert_eq!(width.at(width.end()), (280.0, 0.0));
        }
    }

    #[test]
    fn music_slides_with_a_late_acceleration_and_a_soft_stop() {
        let t = Instant::now();
        let motion = Motion::default();
        let d = motion.music_slide().duration;
        let mut h = Animated::new(644.);
        h.smooth_to(t, 60., motion.music_slide());
        assert_eq!(h.end(), t + d);
        assert_eq!(h.at(t), (644., 0.));
        assert!(h.value(t + d / 10) > 620.);
        assert!(h.value(t + d / 2) > 365.);
        assert!(h.at(t + d / 2).1.abs() > 4.0 * h.at(t + d / 10).1.abs());
        for i in 1..=100 {
            assert!(h.value(t + d * i / 100) <= h.value(t + d * (i - 1) / 100));
        }
        assert_eq!(h.at(t + d), (60., 0.));
        assert!(h.settled(t + d));
        assert!(Motion { reduced: true, ..motion }.music_slide().duration.is_zero());
        assert!(Motion { speed: Speed::Snappy, ..motion }.music_slide().duration < d);
        h.smooth_to(t + d, 644., motion.music_open());
        let p = t + d + d / 3;
        let at = h.at(p);
        h.go(p, 44., motion.retreat());
        assert!(h.settled(h.end()));
        assert_eq!(h.at(p), at);
    }

    #[test]
    fn arrives_and_overshoots_as_configured() {
        let s = Spring::new(15.0, 0.7);
        let peak = (0..2000).map(|i| s.sample(0.0, 0.0, 1.0, i as f32 / 1000.0).0).fold(0.0, f32::max);
        assert!((peak - 1.0 - s.overshoot()).abs() < 1e-3);
        assert!((s.sample(0.0, 0.0, 1.0, 3.0).0 - 1.0).abs() < 1e-4);
    }

    #[test]
    fn velocity_is_the_derivative() {
        for z in [0.5, 0.8, 1.0, 1.6] {
            let s = Spring::new(12.0, z);
            let h = 1e-3;
            for t in [0.05f32, 0.2, 0.5] {
                let d = (s.sample(3.0, -4.0, 8.0, t + h).0 - s.sample(3.0, -4.0, 8.0, t - h).0) / (2.0 * h);
                assert!((d - s.sample(3.0, -4.0, 8.0, t).1).abs() < 0.05, "zeta {z} t {t}");
            }
        }
    }

    #[test]
    fn interrupting_does_not_jump() {
        let t0 = Instant::now();
        let mut a = Animated::new(0.0);
        a.go(t0, 100.0, Some(Spring::new(15.0, 0.75)));
        let mid = t0 + Duration::from_millis(90);
        let (x, v) = a.at(mid);
        a.go(mid, 20.0, Some(Spring::new(19.0, 1.0)));
        let (x2, v2) = a.at(mid);
        assert!((x - x2).abs() < 1e-3 && (v - v2).abs() < 1e-2 && v > 0.0);
    }

    #[test]
    fn reduced_motion_is_instant() {
        let m = Motion { reduced: true, ..Default::default() };
        assert!(m.panel().is_none() && m.content_in().is_zero());
        let mut a = Animated::new(0.0);
        a.go(Instant::now(), 5.0, m.panel());
        assert_eq!(a.value(Instant::now()), 5.0);
    }

    #[test]
    fn the_wave_starts_at_the_pointer() {
        let m = Motion::default();
        assert!(m.wave(0.0).is_zero() && m.wave(-5.0).is_zero());
        assert!(m.wave(100.0) < m.wave(300.0) && m.wave(1e6) <= Duration::from_millis(121));
        assert!(m.emerge(1.0).unwrap().overshoot() > m.emerge(0.0).unwrap().overshoot());
    }

    #[test]
    fn calm_never_overshoots() {
        let m = Motion { style: Style::Calm, ..Default::default() };
        assert_eq!(m.panel().unwrap().overshoot(), 0.0);
        assert_eq!(m.emerge(1.0).unwrap().overshoot(), 0.0);
        assert!(m.hop().is_zero());
    }
}
