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
        let exponent = -eps.ln();
        if (self.zeta - 1.).abs() < 1e-3 {
            // Critical damping has a polynomial tail, (1 + omega*t) exp(-omega*t)
            // from rest. Include headroom for incoming velocity on reversals.
            return (exponent + (2. * (1. + exponent)).ln()) / self.omega;
        }
        let decay = if self.zeta <= 1.0 { self.zeta * self.omega } else { self.omega * (self.zeta - (self.zeta * self.zeta - 1.0).sqrt()) };
        exponent / decay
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
    pub fn narrow_at(self) -> Duration {
        self.duration.mul_f32(0.84)
    }

    /// Scale by the distance left to travel in DIPs. A reversal near the
    /// origin needs less time, but still has a visible braking phase.
    pub fn for_distance(self, travel: f32, reference: f32) -> Self {
        let fraction = (travel.abs() / reference.max(1.)).sqrt().min(1.12);
        Self { duration: self.duration.mul_f32(0.32 + 0.68 * fraction), ..self }
    }

    /// Delay for labels inside a growing clip.
    pub fn content_delay(self) -> Duration {
        // At t = 0.84 the Bézier has traversed 93% of the distance.
        // Use its x coordinate so a slower start doesn't expose cut digits.
        let t = 0.84;
        let a = 1. - t;
        self.duration.mul_f32(3. * t * a * (a * self.x1 + t * self.x2) + t * t * t)
    }

    /// Progress and velocity per second. Invert x(t) to get the same position
    /// as the compositor at the instant a new target interrupts this one.
    pub fn sample(self, elapsed: Duration) -> (f32, f32) {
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
    brake: f32,
    rebound: f32,
    target: f32,
    start: Instant,
    instant: bool,
    tween: Option<Tween>,
}

impl Animated {
    pub fn new(value: f32) -> Self {
        Self { spring: Spring::new(15.0, 1.0), from: value, velocity: 0.0, brake: 0., rebound: 0., target: value, start: Instant::now(), instant: true, tween: None }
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
            let (progress, speed) = if self.rebound > 0. {
                let duration = tween.duration.as_secs_f32();
                let (p, v) = liquid_spring(elapsed.as_secs_f32() / duration, self.rebound);
                (p, v / duration)
            } else {
                tween.sample(elapsed)
            };
            let change = self.target - self.from;
            let (mut value, mut v) = (self.from + change * progress, change * speed);
            let t = elapsed.as_secs_f32();
            if t < self.brake {
                let u = t / self.brake;
                let left = 1. - u;
                value += self.velocity * t * left.powi(3);
                v += self.velocity * left.powi(2) * (1. - 4. * u);
            }
            return (value, v);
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
        self.flow_to(now, target, tween, 0.);
    }
    /// Match the outgoing velocity and let its contribution vanish with
    /// zero slope and curvature. All axes brake together, within 5 pixels.
    pub fn flow_to(&mut self, now: Instant, target: f32, tween: Tween, peak_speed: f32) {
        let (from, velocity) = self.at(now);
        let brake = (tween.duration.as_secs_f32() * 0.48).min(0.060).min(45. / peak_speed.max(velocity.abs()).max(1.));
        *self = Self { from, velocity, target, brake, rebound: 0., start: now, instant: tween.duration.is_zero(), tween: Some(tween), ..*self };
    }

    /// Smooth's opening spring, fitted to the shared panel deadline. The
    /// final segment settles exactly so the clip and its contents land together.
    pub fn liquid_to(&mut self, now: Instant, target: f32, tween: Tween, peak_speed: f32, stretch: f32, limit: f32) {
        self.flow_to(now, target, tween, peak_speed);
        let distance = (self.from - target).abs();
        let overshoot = Spring::new(9., 0.72).overshoot();
        self.rebound = stretch.min(limit / (distance * overshoot).max(0.001));
    }
    /// Head for `target`, keeping position and velocity. Returns the starting velocity.
    pub fn go(&mut self, now: Instant, target: f32, spring: Option<Spring>) -> f32 {
        let Some(spring) = spring else {
            self.set(target);
            return 0.0;
        };
        let (x, v) = self.at(now);
        *self = Self { spring, from: x, velocity: v, brake: 0., rebound: 0., target, start: now, instant: (x - target).abs() < 1e-4 && v.abs() < 1e-3, tween: None };
        v
    }
}

/// Position and derivative in units of one transition. Blend the spring's
/// tail into the target over the last fifth, with zero velocity at both ends.
pub fn liquid_spring(t: f32, stretch: f32) -> (f32, f32) {
    let t = t.clamp(0., 1.);
    let spring = Spring::new(9., 0.72);
    let (p, v) = spring.sample(0., 0., 1., t);
    let u = ((t - 0.8) * 5.).clamp(0., 1.);
    let weight = 1. - u * u * (3. - 2. * u);
    let speed = v * weight - 30. * u * (1. - u) * (p - 1.);
    let excess = (p - 1.) * weight;
    if excess <= 0. {
        return (1. + excess, speed);
    }
    // Scale the peak while preserving the original velocity at the crossing.
    let fraction = excess / spring.overshoot();
    if stretch < 1. {
        let gain = stretch / (stretch + fraction * (1. - stretch));
        (1. + excess * gain, speed * gain * gain)
    } else {
        let gain = (stretch - 1.) * fraction;
        (1. + excess * (1. + gain), speed * (1. + 2. * gain))
    }
}

/// Elastic strain of the rim, measured separately from the page's travel.
/// A new impulse inherits position and velocity, even on a quick reversal.
#[derive(Clone, Copy, Debug)]
pub struct GlassInertia {
    start: Instant,
    end: Instant,
    duration: Duration,
    from: f32,
    velocity: f32,
    amplitude: f32,
}

impl GlassInertia {
    const END: f32 = 1.65;

    pub fn begin(previous: Option<Self>, start: Instant, duration: Duration, amplitude: f32) -> Option<Self> {
        let (from, velocity) = previous.map_or((0., 0.), |p| p.state(start));
        if duration.is_zero() || amplitude == 0. && from.abs() < 0.001 && velocity.abs() < 0.01 {
            return None;
        }
        let end = start + duration.mul_f32(if amplitude == 0. { 0.36 } else { Self::END });
        Some(Self { start, end, duration, from, velocity, amplitude })
    }

    pub fn moving(self, now: Instant) -> bool {
        now < self.end
    }

    pub fn sample(self, now: Instant) -> f32 {
        self.state(now).0
    }

    fn state(self, now: Instant) -> (f32, f32) {
        if !self.moving(now) {
            return (0., 0.);
        }
        let duration = self.duration.as_secs_f32();
        let t = now.saturating_duration_since(self.start).as_secs_f32() / duration;
        // Blend the inherited tangent out before maximum compression.
        // A shorter carry on fast reversals keeps the contour close to the clip.
        let carry = (0.36 * duration).min(4. / self.velocity.abs().max(1.));
        let u = (t * duration / carry).min(1.);
        let left = 1. - u;
        let (p, v) = Self::segment(t, self.from, self.amplitude);
        (p + self.velocity * carry * u * left.powi(3), v / duration + self.velocity * left.powi(2) * (1. - 4. * u))
    }

    /// Compress under acceleration, extend as the page brakes, then relax
    /// through a single small counter-movement. Each turn has zero velocity.
    pub fn strain(t: f32) -> f32 {
        Self::segment(t, 0., 1.).0
    }

    fn segment(t: f32, from: f32, a: f32) -> (f32, f32) {
        let (start, span, x, y) = if t < 0.36 {
            (0., 0.36, from, -0.85 * a)
        } else if t < 0.96 {
            (0.36, 0.60, -0.85 * a, 0.85 * a)
        } else if t < 1.29 {
            (0.96, 0.33, 0.85 * a, -0.22 * a)
        } else {
            (1.29, Self::END - 1.29, -0.22 * a, 0.)
        };
        let u = ((t - start) / span).clamp(0., 1.);
        (x + (y - x) * u * u * (3. - 2. * u), (y - x) * 6. * u * (1. - u) / span)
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
        self.spring(20., 0.83)
    }
    /// Shrinking back never overshoots: a bounce on the way out reads as a glitch.
    pub fn retreat(&self) -> Option<Spring> {
        self.spring(27., 1.)
    }
    /// A quick response to the click, then a long, gentle arrival.
    pub fn music_open(&self) -> Tween {
        Tween { duration: self.time(290.), x1: 0.17, x2: 0.29 }
    }
    pub fn music_slide(&self) -> Tween {
        Tween { duration: self.time(182.), x1: 0.50, x2: 0.55 }
    }
    /// Begin narrowing during the last few pixels of the descent.
    pub fn music_narrow_at(&self) -> Duration {
        self.music_slide().narrow_at()
    }
    pub fn music_narrow(&self) -> Tween {
        Tween { duration: self.time(172.), x1: 0.23, x2: 0.36 }
    }
    /// Selection rings, dragged things finding their place, icon magnification.
    pub fn follow(&self) -> Option<Spring> {
        self.spring(31., 0.87)
    }
    pub fn content_in(&self) -> Duration {
        self.time(138.)
    }
    pub fn content_out(&self) -> Duration {
        self.time(90.)
    }
    pub fn popover(&self) -> Duration {
        self.time(155.)
    }
    pub fn intro(&self) -> Tween {
        Tween { duration: self.time(490.), x1: 0.18, x2: 0.36 }
    }
    pub fn level(&self, stopping: bool) -> Duration {
        self.time(if stopping { 190. } else { 54. })
    }
    pub fn reflection(&self, starting: bool) -> Duration {
        self.time(if starting { 105. } else { 195. })
    }
    /// A drop stretches out of the bar quickly and eases back into it on close.
    pub fn unfold(&self) -> Tween {
        Tween { duration: self.time(225.), x1: 0.16, x2: 0.30 }
    }
    /// Rim travel in DIPs. A lift off the bar has less momentum than an opening.
    pub fn glass_pull(&self, growth: f32, lift: f32) -> f32 {
        if self.reduced || self.style == Style::Calm {
            return 0.;
        }
        // Apply the gain before the limit so even a wide panel stays within
        // 4.5 DIPs of the resting rim at peak strain (0.85).
        ((growth * 0.015).max((lift * 0.075).min(2.4)) * 1.15).clamp(0., 5.2)
    }
    pub fn fold(&self) -> Tween {
        Tween { duration: self.time(155.), x1: 0.27, x2: 0.46 }
    }
    pub fn rejoin(&self) -> Tween {
        Tween { duration: self.time(224.), x1: 0.20, x2: 0.32 }
    }
    /// Coming over the edge of the screen. `near` is 1 at the pointer and falls to 0 far from it:
    /// what is close swings the most, so the bar looks fullest where the pointer is.
    pub fn emerge(&self, near: f32) -> Option<Spring> {
        self.spring(26. + 7. * near, 0.88 - 0.17 * near)
    }
    /// Going back over it.
    pub fn sink(&self) -> Option<Spring> {
        self.spring(31., 1.)
    }
    /// When the wave that starts at the pointer gets `far` away from it.
    pub fn wave(&self, far: f32) -> Duration {
        // The leading edge moves quickly across nearby items. Compress the
        // spacing at the far end without starting a whole wide monitor at once.
        self.time(96. * (1. - (-far.max(0.) / 680.).exp()))
    }
    /// Something small that was let go, or has just appeared.
    pub fn bounce(&self) -> Option<Spring> {
        self.spring(33., 0.66)
    }
    /// What hangs on the pointer swings back.
    pub fn swing(&self) -> Option<Spring> {
        self.spring(18., 0.68)
    }
    /// One hop of an icon, from the ground to the ground.
    pub fn hop(&self) -> Duration {
        if self.style == Style::Calm {
            Duration::ZERO
        } else {
            self.time(425.)
        }
    }
    /// Light spreading from a click.
    pub fn bloom(&self) -> Duration {
        self.time(330.)
    }
    /// A picture on its way across the screen; not at all for those who like it calm.
    pub fn flight(&self) -> Duration {
        if self.style == Style::Calm {
            Duration::ZERO
        } else {
            self.time(465.)
        }
    }
    /// Hover and press feedback drawn by the app itself.
    pub fn feedback(&self) -> Option<Spring> {
        self.spring(54., 1.)
    }
}

/// The local indentation is independent of window geometry. Retain the
/// incoming spring until release so a tap between two frames is still felt.
#[derive(Clone, Copy, Default)]
pub struct Pressure {
    down: Option<Animated>,
    release: Option<Animated>,
    from: (f32, f32),
    to: (f32, f32),
    shift: Duration,
}

impl Pressure {
    pub fn update(&mut self, now: Instant, point: Option<(f32, f32)>, motion: Motion) {
        if motion.reduced {
            *self = Self::default();
        } else if let Some(point) = point {
            let ([x, y, depth], _) = self.sample(now);
            let mut down = self.current(now).unwrap_or_else(|| Animated::new(0.));
            down.go(now, if motion.style == Style::Calm { 0.8 } else { 1. }, motion.spring(78., 1.));
            let from = if depth.abs() < 0.001 { point } else { (x, y) };
            *self = Self { down: Some(down), release: None, from, to: point, shift: motion.time(52.) };
        } else if let (Some(mut held), None) = (self.down, self.release) {
            let at = now.max(held.start + motion.time(43.));
            held.go(at, 0., motion.spring(57., 0.64));
            self.release = Some(held);
        }
    }

    fn current(self, now: Instant) -> Option<Animated> {
        self.release.filter(|a| now >= a.start).or(self.down)
    }

    /// Normalized contact point, signed deformation and whether to wake again.
    pub fn sample(self, now: Instant) -> ([f32; 3], bool) {
        let Some(a) = self.current(now) else { return ([0.; 3], false) };
        let moving = !a.settled(now);
        if !moving && a.target() == 0. {
            return ([0.; 3], false);
        }
        let elapsed = now.saturating_duration_since(self.down.unwrap().start);
        let (x, y) = if elapsed >= self.shift {
            self.to
        } else {
            let t = elapsed.as_secs_f32() / self.shift.as_secs_f32();
            let u = t * t * (3. - 2. * t);
            (self.from.0 + u * (self.to.0 - self.from.0), self.from.1 + u * (self.to.1 - self.from.1))
        };
        ([x, y, a.value(now)], moving || elapsed < self.shift)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feedback_precedes_selection_and_panel_travel() {
        let m = Motion::default();
        let position = |spring: Option<Spring>, t| spring.unwrap().sample(0., 0., 1., t).0;
        assert!(position(m.feedback(), 1. / 60.) > 0.20);
        assert!(position(m.feedback(), 0.080) > 0.9);
        assert!(position(m.follow(), 0.120) > 0.9);
        assert!(position(m.panel(), 0.120) < position(m.follow(), 0.120));
        assert!(m.bounce().unwrap().overshoot() < 0.08);
        assert!(m.emerge(1.).unwrap().overshoot() < 0.07);
        assert!(m.wave(1000.) < Duration::from_millis(100));
        assert!(m.wave(1400.) > m.wave(1000.));
    }

    #[test]
    fn reversing_a_plain_tween_and_the_rim_keeps_both_velocities() {
        let start = Instant::now();
        for speed in [Speed::Relaxed, Speed::Normal, Speed::Snappy] {
            let m = Motion { speed, ..Motion::default() };
            let travel = m.unfold().duration;
            let p = GlassInertia::begin(None, start, travel, m.glass_pull(500., 0.)).unwrap();
            for percent in [15, 58, 112] {
                let cut = start + travel * percent / 100;
                let step = Duration::from_micros(50);
                let next = GlassInertia::begin(Some(p), cut, m.fold().duration, 0.).unwrap();
                let before = (p.sample(cut) - p.sample(cut - step)) / step.as_secs_f32();
                let after = (next.sample(cut + step) - next.sample(cut)) / step.as_secs_f32();
                assert!((before - after).abs() < 1., "{speed:?} {percent}%: {before} -> {after}");
                assert_eq!(next.sample(cut + travel), 0.);
            }
            let mut width = Animated::new(44.);
            width.smooth_to(start, 440., m.unfold());
            let cut = start + travel / 4;
            let state = width.at(cut);
            width.smooth_to(cut, 44., m.fold());
            assert_eq!(width.at(cut), state);
            assert_eq!(width.at(width.end()), (44., 0.));
        }
    }

    #[test]
    fn glass_lands_softly_then_returns_to_rest_at_any_frame_rate() {
        let start = Instant::now();
        for speed in [Speed::Relaxed, Speed::Normal, Speed::Snappy] {
            let m = Motion { speed, ..Motion::default() };
            let travel = m.unfold().duration;
            let p = GlassInertia::begin(None, start, travel, m.glass_pull(900., 0.)).unwrap();
            assert_eq!(p.sample(start), 0.);
            assert!(p.sample(start + travel) > 3.);
            for hz in [30., 60., 120., 144., 240.] {
                let mut high = 0_f32;
                let mut low = 0_f32;
                for frame in 0..=hz as u32 {
                    let now = start + Duration::from_secs_f32(frame as f32 / hz);
                    let y = p.sample(now);
                    assert!(y.abs() < 4.5);
                    high = high.max(y);
                    if now >= start + travel {
                        low = low.min(y);
                    }
                }
                assert!(high > 3. && (-1.2..-0.5).contains(&low), "{speed:?} {hz}Hz {high} {low}");
            }
            let end = start + travel.mul_f32(1.7);
            assert!(!p.moving(end));
            assert_eq!(p.sample(end), 0.);
            let cut = start + travel.mul_f32(0.9);
            let reverse = GlassInertia::begin(Some(p), cut, m.fold().duration, 0.).unwrap();
            assert_eq!(p.sample(cut), reverse.sample(cut));
            assert!(!reverse.moving(cut + m.fold().duration));
        }
    }

    #[test]
    fn glass_respects_calm_and_disabled_animations() {
        for m in [Motion { style: Style::Calm, ..Motion::default() }, Motion { reduced: true, ..Motion::default() }] {
            let pull = m.glass_pull(500., 32.);
            assert_eq!(pull, 0.);
            assert!(GlassInertia::begin(None, Instant::now(), m.unfold().duration, pull).is_none());
        }
    }

    #[test]
    fn glass_pressure_survives_short_taps_reversals_and_a_long_hold() {
        let start = Instant::now();
        let xy = (0.25, 0.6);
        for style in [Style::Springy, Style::Calm] {
            let m = Motion { style, ..Motion::default() };
            for hz in [60., 100., 120., 144., 200., 240., 400.] {
                let mut p = Pressure::default();
                p.update(start, Some(xy), m);
                p.update(start + Duration::from_millis(3), None, m);
                let (mut high, mut low, mut last) = (0_f32, 0_f32, 0_f32);
                for i in 0..=(hz as usize / 3) {
                    let at = start + Duration::from_secs_f64(i as f64 / hz);
                    let ([_, _, v], _) = p.sample(at);
                    high = high.max(v);
                    low = low.min(v);
                    assert!((v - last).abs() * (hz as f32) < 33.);
                    last = v;
                }
                assert!(high > 0.60 && high <= 1.01, "tap peak {high} at {hz}Hz");
                if style == Style::Calm {
                    assert!(low >= 0.);
                } else {
                    assert!((-0.11..-0.02).contains(&low));
                }
                assert_eq!(p.sample(start + Duration::from_millis(300)), ([0.; 3], false));
            }
        }
        let m = Motion::default();
        let mut p = Pressure::default();
        p.update(start, Some(xy), m);
        let held = start + Duration::from_secs(2);
        assert_eq!(p.sample(held), ([xy.0, xy.1, 1.], false));
        p.update(held, None, m);
        let again = held + Duration::from_millis(16);
        let before = p.sample(again);
        p.update(again, Some((0.8, 0.3)), m);
        assert_eq!(p.sample(again), before);
        assert_eq!(p.sample(again + Duration::from_secs(1)), ([0.8, 0.3, 1.], false));
        p.update(again, Some(xy), Motion { reduced: true, ..m });
        assert_eq!(p.sample(again), ([0.; 3], false));
    }

    #[test]
    fn interrupted_glass_brakes_briefly_and_returns_without_a_jump() {
        let m = Motion::default();
        let now = Instant::now();
        let mut a = Animated::new(40.);
        a.smooth_to(now, 440., m.unfold());
        for ms in [5, 25, 55, 100, 160, 220] {
            let mut w = a;
            let at = now + Duration::from_millis(ms);
            let (x, v) = w.at(at);
            let timing = m.fold().for_distance(x - 40., 400.);
            w.flow_to(at, 40., timing, v.abs());
            assert_eq!(w.at(at), (x, v));
            let mut max = x;
            let mut turns = 0;
            let mut prev = v;
            for step in 1..=200 {
                let (p, speed) = w.at(at + timing.duration * step / 200);
                max = max.max(p);
                assert!(p >= 39.999);
                turns += usize::from(prev * speed < 0.);
                prev = speed;
            }
            assert!(max - x < 5.);
            assert_eq!(turns, 1);
            assert_eq!(w.at(w.end()), (40., 0.));
        }
        assert!(m.fold().for_distance(30., 400.).duration < m.fold().duration * 2 / 3);
        assert!(Motion { reduced: true, ..m }.fold().for_distance(40., 400.).duration.is_zero());
    }

    #[test]
    fn glass_moves_with_a_clear_peak_and_no_stalling_or_second_bounce() {
        let m = Motion::default();
        assert!(m.unfold().duration <= Duration::from_millis(260));
        assert!(m.fold().duration < m.unfold().duration && m.fold().duration <= Duration::from_millis(185));
        assert!(m.music_narrow_at() + m.music_narrow().duration < Duration::from_millis(380));
        for t in [m.fold(), m.unfold(), m.music_open(), m.music_slide(), m.music_narrow(), m.rejoin()] {
            for hz in [60., 120., 144., 240., 400.] {
                let frames = (t.duration.as_secs_f64() * hz).round() as u32;
                let (mut last, mut peak, mut slowing) = (0., 0_f32, false);
                for frame in 1..=frames {
                    let (p, v) = t.sample(t.duration * frame / frames);
                    assert!(p > last && p <= 1. && v >= 0.);
                    if v < peak {
                        slowing = true;
                    }
                    assert!(!slowing || v <= peak);
                    peak = peak.max(v);
                    last = p;
                }
                assert!(peak * t.duration.as_secs_f32() > 1.4);
                assert_eq!(t.sample(t.duration), (1., 0.));
            }
        }
    }

    #[test]
    fn glass_reveals_labels_only_when_their_insets_fit() {
        for speed in [Speed::Relaxed, Speed::Normal, Speed::Snappy] {
            let m = Motion { speed, ..Motion::default() };
            for tween in [m.rejoin(), m.unfold()] {
                let delay = tween.content_delay();
                let p = tween.sample(delay).0;
                let width = 18. + (140. - 18.) * p;
                assert!(width >= 128., "label still clipped on both sides at {width} DIP");
                assert!(tween.duration - delay > Duration::from_millis(45), "instant label instead of fade");
            }
            let reduced = Motion { reduced: true, ..m };
            assert!(reduced.rejoin().content_delay().is_zero());
            assert!(reduced.unfold().content_delay().is_zero());
        }
    }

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
    fn liquid_motion_rebounds_and_keeps_velocity_on_reversal() {
        let now = Instant::now();
        let tween = Motion::default().unfold();
        let mut a = Animated::new(48.);
        a.liquid_to(now, 540., tween, 0., 1., 12.);
        let peak = a.value(now + tween.duration / 2);
        assert!(peak > 540. && peak <= 552.);
        assert_eq!(a.at(now + tween.duration), (540., 0.));
        let mid = now + tween.duration / 3;
        let before = a.at(mid);
        a.liquid_to(mid, 48., tween, before.1.abs(), 1., 4.);
        assert_eq!(a.at(mid), before);
        assert!(a.value(mid + tween.duration / 2) >= 44.);
        assert_eq!(a.at(mid + tween.duration), (48., 0.));
    }
    #[test]
    fn liquid_stretch_preserves_the_speed_as_the_panel_passes_its_target() {
        let crossing = (std::f32::consts::PI - 0.72_f32.acos()) / (9. * (1. - 0.72_f32.powi(2)).sqrt());
        for stretch in [0.25, 1., 2.] {
            let (before, entering) = liquid_spring(crossing - 0.00001, stretch);
            let (after, leaving) = liquid_spring(crossing + 0.00001, stretch);
            assert!(before < 1. && after > 1.);
            assert!((entering - leaving).abs() < 0.004, "{stretch}: {entering} to {leaving}");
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
        assert!(m.intro().duration.is_zero() && m.reflection(false).is_zero() && m.level(true).is_zero());
        assert!(m.bloom().is_zero() && m.flight().is_zero() && m.popover().is_zero());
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
    fn calm_panel_lands_within_half_a_pixel_over_a_thousand_pixels() {
        let m = Motion { style: Style::Calm, ..Motion::default() };
        for s in [m.panel(), m.retreat(), m.follow()].into_iter().flatten() {
            let t = s.settle(0.0005);
            let last = s.sample(0., 1000. * s.omega * -0.5, 1000., t).0;
            assert!((1000. - last).abs() <= 0.5, "jump of {} pixels at {t}s", 1000. - last);
        }
    }

    #[test]
    fn calm_never_overshoots() {
        let m = Motion { style: Style::Calm, ..Default::default() };
        assert_eq!(m.panel().unwrap().overshoot(), 0.0);
        assert_eq!(m.emerge(1.0).unwrap().overshoot(), 0.0);
        assert!(m.hop().is_zero());
    }
}
