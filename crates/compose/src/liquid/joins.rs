//! Short-lived contacts between lenses in the same overlay, in physical pixels.
use crate::{Glass, Shape};
use std::time::{Duration, Instant};

type Contact = (f32, Option<f32>);

#[derive(Clone, Copy)]
pub(crate) struct Pulse {
    pub start: Instant,
    pub duration: Duration,
    pub track: Option<(f32, f32)>,
    pub initial: f32,
    pub peer: Option<usize>,
}

impl Pulse {
    pub fn sample(self, now: Instant) -> Option<Contact> {
        let elapsed = now.saturating_duration_since(self.start);
        if elapsed >= self.duration {
            return None;
        }
        let t = elapsed.as_secs_f32() / self.duration.as_secs_f32();
        let ease = |v: f32| {
            let x = v.clamp(0., 1.);
            x * x * (3. - 2. * x)
        };
        let (rise, fall) = if self.peer.is_some() {
            // A lateral handoff crests just before the new label appears.
            // On a quick reversal the glass may already be nearly joined.
            let crest = 0.42 * (1. - 0.85 * self.initial);
            (crest, 1. - crest)
        } else {
            (0.14, 0.55)
        };
        let strength = (self.initial + (1. - self.initial) * ease(t / rise)) * ease((1. - t) / fall);
        Some((strength, self.track.map(|(a, b)| a + (b - a) * ease(t / 0.61))))
    }
}

#[cfg(test)]
pub(super) fn frame(shapes: impl Iterator<Item = (Shape, Option<Contact>)>, scale: f32) -> Vec<Joins> {
    pairs(&shapes.map(|(shape, pulse)| (shape, pulse, ())).collect::<Vec<_>>(), scale, |_, _| true)
}

pub(super) fn for_panes<'a>(panes: impl Iterator<Item = &'a Glass>, now: Instant, scale: f32) -> Vec<Joins> {
    let inputs: Vec<_> = panes.map(|g| (g.lens_shape(now), g.pulse.get().and_then(|p| p.sample(now)), g)).collect();
    let mut result = pairs(&inputs, scale, |a, b| a.accepts(b, now) && b.accepts(a, now));
    for (out, (_, contact, g)) in result.iter_mut().zip(inputs) {
        if g.separate.get() {
            if let Some((strength, Some(x))) = contact {
                out.travel = [x, if g.anchor().1 > 0.5 { strength } else { -strength }];
            }
        }
    }
    result
}

fn pairs<T: Copy>(shapes: &[(Shape, Option<Contact>, T)], scale: f32, allowed: impl Fn(T, T) -> bool) -> Vec<Joins> {
    let mut result = vec![Joins::default(); shapes.len()];
    for (i, &(shape, own, a)) in shapes.iter().enumerate() {
        for (j, &(other, peer, b)) in shapes.iter().enumerate().skip(i + 1) {
            // Both shaders need the same contact, or neither may draw it.
            if result[i].count == 4 || result[j].count == 4 || !allowed(a, b) {
                continue;
            }
            let pulse = own.into_iter().chain(peer).max_by(|a, b| a.0.total_cmp(&b.0).then(a.1.is_some().cmp(&b.1.is_some())));
            if let Some(contact) = pulse.and_then(|p| contact(shape, other, scale, p)) {
                result[i].push(other, contact);
                result[j].push(shape, contact);
            }
        }
    }
    result
}

#[derive(Clone, Copy, Default, PartialEq)]
pub(super) struct Joins {
    pub count: usize,
    pub travel: [f32; 2],
    pub pressure: [f32; 3],
    pub data: [[f32; 4]; 8],
}

fn contact(a: Shape, b: Shape, scale: f32, (strength, focus): Contact) -> Option<[f32; 3]> {
    let (r, s) = (a.rect, b.rect);
    let (x0, x1) = (r.x.max(s.x), r.right().min(s.right()));
    let (y0, y1) = (r.y.max(s.y), r.bottom().min(s.bottom()));
    let (dx, dy) = (x0 - x1, y0 - y1);
    let gap = dx.max(dy) / scale;
    if !(-16.0..26.0).contains(&gap) || dx.min(dy) > -6. * scale {
        return None;
    }
    let (mut x, y) = ((x0 + x1) * 0.5, (y0 + y1) * 0.5);
    let vertical = dy > dx;
    let mut power = strength;
    if let Some(at) = focus.filter(|_| vertical) {
        x = at.clamp(x0, x1);
        power *= (1. - (x - at).abs() / (46. * scale)).max(0.);
    }
    power *= ((26. - gap) / 8.).min(1.) * ((16. + gap) / 12.).min(1.);
    (power > 0.001).then_some([x, y, power * scale * if vertical { 54. } else { 35. }])
}

impl Joins {
    fn push(&mut self, other: Shape, [x, y, blend]: [f32; 3]) {
        let s = other.rect;
        self.data[2 * self.count] = [s.cx(), s.cy(), s.w * 0.5, s.h * 0.5];
        self.data[2 * self.count + 1] = [other.radius, x, y, blend];
        self.count += 1;
    }
}
