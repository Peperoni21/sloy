//! Each monitor owns its backdrop and optional capture. All monitors share a
//! pipeline. Pane surfaces stay in the compositor between changes.
mod filtered;
mod gpu;
mod joins;
mod live;
mod rtx;
#[cfg(test)]
mod tests;

use crate::{Bitmap, Gfx, Glass, Shape};
pub use gpu::Preview;
use gpu::Texture;
pub(crate) use gpu::{Gpu, Pane, Scene};
pub(crate) use joins::Pulse;
use live::Desktop;
use smooth_motion::Spring;
use smooth_shapes::color::Palette;
use smooth_shapes::{rect, Rect};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};

/// Compile the lens and blur shaders once on the wallpaper worker.
pub fn prepare() {
    gpu::prepare();
}

/// Per-thread counters for the opt-in graphics measurement build.
#[cfg(feature = "gpu-timing")]
#[derive(Clone, Copy, Default)]
pub struct Work {
    pub copied: u64,
    pub rtx_dispatches: u64,
    /// CPU-to-GPU transfer from the asynchronous Magnification worker.
    pub uploaded: u64,
    pub top: u64,
    pub bottom: u64,
    pub mips: u64,
    pub blurs: u64,
    pub drawn: u64,
    pub resizes: u64,
}

#[cfg(feature = "gpu-timing")]
thread_local! { static WORK: std::cell::Cell<Work> = Default::default(); }

#[cfg(feature = "gpu-timing")]
fn count(f: impl FnOnce(&mut Work)) {
    let mut work = WORK.get();
    f(&mut work);
    WORK.set(work);
}

#[cfg(feature = "gpu-timing")]
pub fn take_work() -> Work {
    WORK.take()
}

struct CaptureTiming {
    next: Instant,
    failures: usize,
}

impl CaptureTiming {
    fn new(now: Instant) -> Self {
        Self { next: now, failures: 0 }
    }

    fn failed(&mut self, now: Instant) {
        const DELAYS: [u64; 6] = [300, 1_000, 2_500, 5_000, 10_000, 30_000];
        self.next = now + Duration::from_millis(DELAYS[self.failures.min(DELAYS.len() - 1)]);
        self.failures = (self.failures + 1).min(DELAYS.len());
    }

    fn frame(&mut self, now: Instant, changed: bool, moving: bool) {
        if changed {
            self.failures = 0;
        }
        self.next = now + Duration::from_millis(if changed || moving { 33 } else { 110 });
    }
}

/// Only the DXGI path changes the visibility of the window in other recorders.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Capture {
    Duplicate { monitor: isize, show: isize },
    Filtered { show: isize },
}

enum Source {
    Duplicate(Desktop),
    Filtered(filtered::Filtered),
}

impl Source {
    fn image(&self, area: Option<Rect>) -> Option<&Texture> {
        match self {
            Self::Duplicate(d) => d.images.iter().flatten().find(|t| area.is_none_or(|r| live::covers(t.rect, r))),
            Self::Filtered(d) => d.image.as_ref().filter(|t| area.is_none_or(|r| live::covers(t.rect, r))),
        }
    }
}

pub struct Liquid {
    gpu: Rc<Gpu>,
    screen: Rect,
    wall: Texture,
    bitmap: Rc<Bitmap>,
    revision: u64,
    optics: smooth_shapes::color::Optics,
    strength: f32,
    pointer: Option<(f32, f32)>,
    gap: Option<(f32, f32)>,
    light_velocity: (f32, f32),
    light_grace: Option<Instant>,
    next_light: Instant,
    last_light: Instant,
    request: Option<Capture>,
    desktop: Option<Source>,
    capture_timing: CaptureTiming,
    frame: Duration,
    next_motion: Option<Instant>,
}

// Keep a fixed phase when dispatch runs a little late. Drop missed frames
// instead of queuing catch-up draws that compete with the next input event.
fn next_frame(due: Instant, now: Instant, period: Duration) -> Instant {
    if now.saturating_duration_since(due) > period / 2 {
        now + period
    } else {
        due + period
    }
}

impl Liquid {
    /// Only the measurement harness needs access to put timestamps on this queue.
    #[cfg(feature = "gpu-timing")]
    pub fn timing_context(&self) -> windows::Win32::Graphics::Direct3D11::ID3D11DeviceContext {
        self.gpu.context.clone()
    }

    pub fn new(gfx: &Gfx, bitmap: &Rc<Bitmap>, w: i32, h: i32) -> Result<Self> {
        let cached = gfx.liquid_gpu.borrow().upgrade();
        let gpu = match cached {
            Some(gpu) if unsafe { gpu.device.GetDeviceRemovedReason().is_ok() } => gpu,
            _ => {
                let gpu = Rc::new(Gpu::new(&gfx.compositor, D3D_DRIVER_TYPE_HARDWARE).or_else(|_| Gpu::new(&gfx.compositor, D3D_DRIVER_TYPE_WARP))?);
                *gfx.liquid_gpu.borrow_mut() = Rc::downgrade(&gpu);
                gpu
            }
        };
        let screen = rect(0., 0., w as f32, h as f32);
        let wall = gpu.upload(bitmap, screen)?;
        let now = Instant::now();
        Ok(Self {
            gpu,
            screen,
            wall,
            bitmap: bitmap.clone(),
            revision: 1,
            optics: Default::default(),
            strength: 0.65,
            pointer: None,
            gap: None,
            light_velocity: (0., 0.),
            light_grace: None,
            next_light: now,
            last_light: now,
            request: None,
            desktop: None,
            capture_timing: CaptureTiming::new(now),
            frame: Duration::from_secs_f64(1. / 60.),
            next_motion: None,
        })
    }

    pub fn frame_rate(&mut self, hz: f64) {
        let frame = Duration::from_secs_f64(1. / hz);
        if self.frame != frame {
            self.frame = frame;
            self.next_motion = None;
            self.next_light = self.last_light + frame;
        }
    }

    /// Keep the device when the theme, tint or desktop picture changes.
    pub fn configure(&mut self, bitmap: &Rc<Bitmap>, desktop: Option<Capture>) -> Result<()> {
        if !Rc::ptr_eq(bitmap, &self.bitmap) {
            self.wall = self.gpu.upload(bitmap, self.screen)?;
            self.bitmap = bitmap.clone();
        }
        if self.request != desktop {
            self.suspend();
            self.request = desktop;
        }
        self.revision += 1;
        Ok(())
    }

    #[cfg(feature = "gpu-timing")]
    pub fn capture_ready(&self) -> bool {
        self.capture_textures() != 0
    }

    #[cfg(feature = "gpu-timing")]
    pub fn capture_textures(&self) -> usize {
        match self.desktop.as_ref() {
            Some(Source::Duplicate(d)) => d.images.iter().flatten().count(),
            Some(Source::Filtered(d)) => usize::from(d.image.is_some()),
            None => 0,
        }
    }

    pub fn rtx_unavailable(&self) -> bool {
        self.optics.rtx && self.gpu.ray_unavailable()
    }

    pub fn live_unavailable(&self) -> bool {
        self.capture_timing.failures > 0
    }

    pub fn healthy(&self) -> bool {
        unsafe { self.gpu.device.GetDeviceRemovedReason().is_ok() }
    }

    pub fn strength(&mut self, amount: f32) {
        if self.strength != amount {
            self.strength = amount;
            self.revision += 1;
        }
    }

    pub fn suspend(&mut self) -> bool {
        self.pointer = None;
        self.gap = None;
        self.light_grace = None;
        self.next_motion = None;
        self.capture_timing = CaptureTiming::new(Instant::now());
        self.drop_capture()
    }

    fn drop_capture(&mut self) -> bool {
        let captured = self.desktop.take().is_some();
        if captured {
            self.revision += 1;
        }
        captured
    }

    fn capture(&mut self, now: Instant, areas: &[Rect], moving: bool) -> Result<()> {
        let Some(request) = self.request else { return Ok(()) };
        let desktop = match &mut self.desktop {
            Some(d) => d,
            None => self.desktop.insert(match request {
                Capture::Duplicate { monitor, show } => Source::Duplicate(Desktop::open(&self.gpu, monitor, show, self.screen)?),
                Capture::Filtered { show } => Source::Filtered(filtered::Filtered::open(show, self.screen)?),
            }),
        };
        let changed = match desktop {
            Source::Duplicate(d) => d.update(&self.gpu, areas, moving)?,
            Source::Filtered(d) => match d.update(&self.gpu, areas[0], moving)? {
                Some(changed) => changed,
                None => {
                    // The worker is sampling the requested crop. Leave the UI thread free.
                    self.capture_timing.next = now + Duration::from_millis(8);
                    return Ok(());
                }
            },
        };
        // Never block the UI for a new frame. Back off on a still desktop.
        self.capture_timing.frame(now, changed, moving);
        Ok(())
    }

    /// Critically damped, local to the current hover. A new monitor, a large
    /// jump or reduced motion must never send a reflection across the screen.
    fn follow_light(&mut self, now: Instant, scale: f32, pointer: Option<(f32, f32)>, max_jump: f32) -> Option<Instant> {
        if self.pointer == pointer {
            return None;
        }
        let snap = |this: &mut Self| {
            this.pointer = pointer;
            this.light_velocity = (0., 0.);
            this.last_light = now;
            this.next_light = now + this.frame;
            None
        };
        let (Some((x, y)), Some((tx, ty))) = (self.pointer, pointer) else { return snap(self) };
        if (tx - x).hypot(ty - y) > max_jump * scale {
            return snap(self);
        }
        if now < self.next_light {
            return Some(self.next_light);
        }
        let dt = now.saturating_duration_since(self.last_light).as_secs_f32().min(0.032);
        let spring = Spring::new(92., 1.);
        let (x, vx) = spring.sample(x, self.light_velocity.0, tx, dt);
        let (y, vy) = spring.sample(y, self.light_velocity.1, ty, dt);
        if (tx - x).hypot(ty - y) < 0.25 * scale {
            return snap(self);
        }
        self.pointer = Some((x, y));
        self.light_velocity = (vx, vy);
        self.last_light = now;
        self.next_light = next_frame(self.next_light, now, self.frame);
        Some(self.next_light)
    }

    pub fn bridge_gap(&mut self, left: f32, right: f32) {
        self.gap = Some((left, right));
    }

    pub fn tick<'a>(&mut self, now: Instant, scale: f32, palette: &Palette, pointer: Option<(f32, f32)>, panes: impl Iterator<Item = &'a Glass> + Clone) -> Result<Option<Instant>> {
        let gap = self.gap.take();
        if self.optics != palette.optics {
            if self.optics.smooth != palette.optics.smooth || self.optics.blur != palette.optics.blur {
                self.capture_timing.next = now;
            }
            self.optics = palette.optics;
            self.revision += 1;
            self.next_motion = None;
        }
        let mut next = None;
        if self.request.is_some() {
            if now >= self.capture_timing.next {
                // During a collapse the current pane can be larger than its target.
                let moving = panes.clone().any(|g| !g.lens_settled(now));
                let split = matches!(self.request, Some(Capture::Duplicate { .. }));
                let was_split = matches!(&self.desktop, Some(Source::Duplicate(d)) if d.images.len() > 1);
                let areas = live::plan(self.screen, scale, panes.clone().map(|g| [g.target().rect, g.lens_shape(now).rect]), self.optics, split, was_split);
                if !areas.is_empty() {
                    if let Err(error) = self.capture(now, &areas, moving) {
                        self.drop_capture();
                        // Either capture source can be invalidated while the shell is
                        // running. Switch to wallpaper while we open a fresh session.
                        if !self.healthy() {
                            return Err(error);
                        }
                        self.capture_timing.failed(now);
                    }
                } else {
                    self.suspend();
                    return Ok(None);
                }
            }
            next = Some(self.capture_timing.next);
        }
        let raw_pointer = pointer;
        let pointer = raw_pointer.filter(|&xy| gap.is_some() || panes.clone().any(|g| gpu::near_rim(g.lens_shape(now).rect, scale, xy)));
        let mut light_grace_due = None;
        let pointer = match (raw_pointer, pointer, self.pointer) {
            (Some(_), None, Some(current)) => {
                let until = *self.light_grace.get_or_insert(now + Duration::from_millis(90));
                light_grace_due = (now < until).then_some(until);
                (now < until).then_some(current)
            }
            (_, pointer, _) => {
                self.light_grace = None;
                pointer
            }
        };
        if let Some(until) = light_grace_due {
            next = Some(next.map_or(until, |t| t.min(until)));
        }
        let local_jump = self.pointer.is_some_and(|xy| panes.clone().any(|g| gpu::near_rim(g.lens_shape(now).rect, scale, xy)));
        if let Some(frame) = self.follow_light(now, scale, pointer, if local_jump { 260. } else { 94. }) {
            next = Some(next.map_or(frame, |t| t.min(frame)));
        }
        let source = &self.wall;
        let scene = Scene { gpu: &self.gpu, source, scale, palette, revision: self.revision, pointer: self.pointer, strength: self.strength, joins: Default::default() };
        let pulse = |g: &Glass| g.pulse.get().and_then(|p| p.sample(now));
        let joining = panes.clone().any(|g| pulse(g).is_some());
        let mut moving = joining;
        // Only a gesture needs the neighbours. Sample their shared geometry
        // once per frame, even when both sides of the contact are moving.
        let due = self.next_motion.unwrap_or(now);
        let contacts = if joining && now >= due { joins::for_panes(panes.clone(), now, scale) } else { Vec::new() };
        for (index, pane) in panes.enumerate() {
            let at_rest = pane.lens_settled(now);
            let ([x, y, depth], pressing) = pane.pressure.get().sample(now);
            moving |= !at_rest || pressing;
            if (at_rest && !joining && !pressing) || now >= due {
                let mut joins = contacts.get(index).copied().unwrap_or_default();
                // Capture may return no frame just as a panel
                // opens. Don't stretch old pixels over the newly exposed area.
                let r = if at_rest { pane.target() } else { pane.lens_shape(now) }.rect;
                if depth != 0. {
                    // Hand over to the expansion before the capsule becomes a full page.
                    let fade = ((104. - r.h / scale) / 42.).clamp(0., 1.);
                    if fade > 0. {
                        joins.pressure = [r.x + x * r.w, r.y + y * r.h, depth * fade * fade * (3. - 2. * fade)];
                    }
                }
                let source = self
                    .desktop
                    .as_ref()
                    .and_then(|d| {
                        let neighbours = joins.data.as_chunks::<2>().0.iter().take(joins.count).map(|p| {
                            let [x, y, w, h] = p[0];
                            rect(x - w, y - h, 2. * w, 2. * h)
                        });
                        live::region_with_margin(self.screen, scale, std::iter::once(r).chain(neighbours), self.optics).and_then(|a| d.image(Some(a)))
                    })
                    .unwrap_or(&self.wall);
                let pointer = scene.pointer.map(|xy| gap.map_or(xy, |bounds| gpu::gap_anchor(r, scale, bounds, xy)));
                pane.refract(&Scene { source, joins, pointer, ..scene }, now, at_rest)?;
            }
        }
        if moving {
            let deadline = if now >= due { next_frame(due, now, self.frame) } else { due };
            self.next_motion = Some(deadline);
            next = Some(next.map_or(deadline, |t| t.min(deadline)));
        } else {
            self.next_motion = None;
        }
        Ok(next)
    }

    /// The same shader as a real pane, on a supplied image only.
    pub fn preview(&self, shape: Shape, scale: f32, palette: &Palette) -> Result<Rc<Bitmap>> {
        let scene = Scene { gpu: &self.gpu, source: &self.wall, scale, palette, revision: 0, pointer: None, strength: self.strength, joins: Default::default() };
        self.gpu.preview(&scene, shape)
    }
}
