//! Each monitor owns its backdrop and optional capture. All monitors share a
//! pipeline. Pane surfaces stay in the compositor between changes.
mod gpu;
mod live;
#[cfg(test)]
mod tests;

use crate::{Bitmap, Gfx, Glass, Shape};
use gpu::Texture;
pub(crate) use gpu::{Gpu, Pane, Scene};
use live::Desktop;
use smooth_shapes::color::Palette;
use smooth_shapes::{rect, Rect};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};

/// Compile the two entry points once on the wallpaper worker.
pub fn prepare() {
    gpu::prepare();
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

pub struct Liquid {
    gpu: Rc<Gpu>,
    screen: Rect,
    wall: Texture,
    bitmap: Rc<Bitmap>,
    revision: u64,
    strength: f32,
    pointer: Option<(f32, f32)>,
    next_light: Instant,
    request: Option<(isize, isize)>,
    desktop: Option<Desktop>,
    capture_timing: CaptureTiming,
    next_motion: Instant,
}

impl Liquid {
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
            strength: 0.65,
            pointer: None,
            next_light: now,
            request: None,
            desktop: None,
            capture_timing: CaptureTiming::new(now),
            next_motion: now,
        })
    }

    /// Keep the device when the theme, tint or desktop picture changes.
    pub fn configure(&mut self, bitmap: &Rc<Bitmap>, desktop: Option<(isize, isize)>) -> Result<()> {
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

    fn capture(&mut self, now: Instant, area: Rect, moving: bool) -> Result<()> {
        let Some((monitor, show)) = self.request else { return Ok(()) };
        let desktop = match &mut self.desktop {
            Some(d) => d,
            None => self.desktop.insert(Desktop::open(&self.gpu, monitor, show, self.screen)?),
        };
        let changed = desktop.update(&self.gpu, area, moving)?;
        if changed {
            self.revision += 1;
        }
        // Never block the UI for a new frame. Back off on a still desktop.
        self.capture_timing.frame(now, changed, moving);
        Ok(())
    }

    pub fn tick<'a>(&mut self, now: Instant, scale: f32, palette: &Palette, pointer: Option<(f32, f32)>, panes: impl Iterator<Item = &'a Glass> + Clone) -> Result<Option<Instant>> {
        let mut next = None;
        if self.request.is_some() {
            if now >= self.capture_timing.next {
                // During a collapse the current pane can be larger than its target.
                let moving = panes.clone().any(|g| !g.settled(now));
                let area = live::region(self.screen, scale, panes.clone().flat_map(|g| [g.target().rect, g.shape(now).rect]));
                if let Some(area) = area {
                    if let Err(error) = self.capture(now, area, moving) {
                        self.drop_capture();
                        // Desktop duplication can be invalidated while the shell is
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
        let source = self.desktop.as_ref().and_then(|d| d.image.as_ref()).unwrap_or(&self.wall);
        if self.pointer != pointer {
            if now >= self.next_light {
                self.pointer = pointer;
                self.next_light = now + Duration::from_millis(16);
            } else {
                next = Some(next.map_or(self.next_light, |t| t.min(self.next_light)));
            }
        }
        let scene = Scene { gpu: &self.gpu, source, scale, palette, revision: self.revision, pointer: self.pointer, strength: self.strength };
        let mut moving = false;
        for pane in panes {
            let at_rest = pane.settled(now);
            moving |= !at_rest;
            if at_rest || now >= self.next_motion {
                // The duplication API may return no frame just as a panel
                // opens. Don't stretch old pixels over the newly exposed area.
                let r = if at_rest { pane.target() } else { pane.shape(now) }.rect;
                if source.rect == self.screen || live::covers(source.rect, r) {
                    pane.refract(&scene, now, at_rest)?;
                } else {
                    pane.refract(&Scene { source: &self.wall, ..scene }, now, at_rest)?;
                }
            }
        }
        if moving {
            if now >= self.next_motion {
                self.next_motion = now + Duration::from_millis(16);
            }
            next = Some(next.map_or(self.next_motion, |t| t.min(self.next_motion)));
        }
        Ok(next)
    }

    /// The same shader as a real pane, on a supplied image only.
    pub fn preview(&self, shape: Shape, scale: f32, palette: &Palette) -> Result<Rc<Bitmap>> {
        let scene = Scene { gpu: &self.gpu, source: &self.wall, scale, palette, revision: 0, pointer: None, strength: self.strength };
        self.gpu.preview(&scene, shape)
    }
}
