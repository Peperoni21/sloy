//! Optional, per-monitor desktop source. The duplication API returns a GPU
//! resource for the monitor. Copy only the padded area behind the panes into
//! a reusable texture. No CPU readback, file, background service or network.
use super::gpu::{Gpu, Texture};
use smooth_shapes::{rect, Rect};
use windows::core::*;
use windows::Win32::Foundation::{E_FAIL, HWND, RECT};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_MODE_ROTATION_IDENTITY;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::UI::WindowsAndMessaging::{SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE};

#[cfg(test)]
pub(super) fn region(screen: Rect, scale: f32, panes: impl Iterator<Item = Rect>) -> Option<Rect> {
    region_with_margin(screen, scale, panes, Default::default())
}

pub(super) fn region_with_margin(screen: Rect, scale: f32, panes: impl Iterator<Item = Rect>, optics: smooth_shapes::color::Optics) -> Option<Rect> {
    let padded = panes.map(|pane| {
        // The soft interior samples nine 8 DIP steps plus a filter margin.
        // Keep the original small crop on monitors with only a narrow bar.
        let wide = pane.w.min(pane.h) > 56. * scale;
        let margin = if optics.smooth {
            64. + 38. * optics.blur
        } else if wide {
            80. * optics.blur.max(1.)
        } else {
            32.
        };
        let pad = (margin * scale).ceil();
        pane.inset(-pad, -pad)
    });
    let area = padded.reduce(|a, b| {
        let (x, y) = (a.x.min(b.x), a.y.min(b.y));
        rect(x, y, a.right().max(b.right()) - x, a.bottom().max(b.bottom()) - y)
    })?;
    // Align the mip grid while the island moves.
    let low = |a: f32| (a / 32.).floor().max(0.) * 32.;
    let high = |a: f32, max: f32| ((a / 32.).ceil() * 32.).min(max);
    let (x, y) = (low(area.x), low(area.y));
    let (w, h) = (high(area.right(), screen.w) - x, high(area.bottom(), screen.h) - y);
    (w > 0. && h > 0.).then_some(rect(x, y, w, h))
}

pub(super) fn covers(outer: Rect, inner: Rect) -> bool {
    inner.x >= outer.x && inner.y >= outer.y && inner.right() <= outer.right() && inner.bottom() <= outer.bottom()
}

struct Exclusion(HWND);
impl Drop for Exclusion {
    fn drop(&mut self) {
        unsafe {
            let _ = SetWindowDisplayAffinity(self.0, WDA_NONE);
        }
    }
}

pub(super) struct Desktop {
    duplication: IDXGIOutputDuplication,
    _exclude: Exclusion,
    pub image: Option<Texture>,
}

struct Frame<'a>(&'a IDXGIOutputDuplication);
impl Drop for Frame<'_> {
    fn drop(&mut self) {
        unsafe {
            let _ = self.0.ReleaseFrame();
        }
    }
}

impl Desktop {
    pub fn open(gpu: &Gpu, monitor: isize, show: isize, screen: Rect) -> Result<Self> {
        unsafe {
            let adapter = gpu.device.cast::<IDXGIDevice>()?.GetAdapter()?;
            let mut index = 0;
            let output = loop {
                let output = adapter.EnumOutputs(index)?;
                let desc = output.GetDesc()?;
                if desc.Monitor.0 as isize == monitor {
                    if desc.Rotation != DXGI_MODE_ROTATION_IDENTITY {
                        return Err(E_FAIL.into());
                    }
                    break output.cast::<IDXGIOutput1>()?;
                }
                index += 1;
            };
            // Without exclusion the shell would refract its own previous frame.
            let hwnd = HWND(show as _);
            SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE)?;
            let exclusion = Exclusion(hwnd);
            let duplication = output.DuplicateOutput(&gpu.device)?;
            let mode = duplication.GetDesc().ModeDesc;
            if mode.Width != screen.w as u32 || mode.Height != screen.h as u32 {
                return Err(E_FAIL.into());
            }
            Ok(Self { duplication, _exclude: exclusion, image: None })
        }
    }

    pub fn update(&mut self, gpu: &Gpu, mut area: Rect, moving: bool) -> Result<bool> {
        if let Some(old) = &self.image {
            // Keep the larger buffer while shrinking. Trim it on the first
            // available frame after the spring has settled.
            if moving && covers(old.rect, area) {
                area = old.rect;
            }
        }
        let (mut info, mut resource) = (DXGI_OUTDUPL_FRAME_INFO::default(), None);
        unsafe {
            match self.duplication.AcquireNextFrame(0, &mut info, &mut resource) {
                // A quiet desktop may have no new frame, even after opening.
                Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(false),
                result => result?,
            }
            let _frame = Frame(&self.duplication);
            let changed = self.image.as_ref().is_none_or(|t| t.rect != area);
            if !changed && (info.LastPresentTime == 0 || !self.touches(area)) {
                return Ok(false);
            }
            let source: ID3D11Texture2D = resource.ok_or(E_FAIL)?.cast()?;
            copy_region(gpu, &source, area, &mut self.image)?;
            Ok(true)
        }
    }

    // Large or unknown damage lists are cheaper to treat as a full update.
    fn touches(&self, area: Rect) -> bool {
        let touches = |r: &RECT| r.left < area.right() as i32 && r.top < area.bottom() as i32 && r.right > area.x as i32 && r.bottom > area.y as i32;
        let mut dirty = [RECT::default(); 64];
        let mut moves = [DXGI_OUTDUPL_MOVE_RECT::default(); 32];
        let mut n = 0;
        unsafe {
            if self.duplication.GetFrameDirtyRects(size_of_val(&dirty) as u32, dirty.as_mut_ptr(), &mut n).is_err() || dirty.iter().take(n as usize / size_of::<RECT>()).any(touches) {
                return true;
            }
            self.duplication.GetFrameMoveRects(size_of_val(&moves) as u32, moves.as_mut_ptr(), &mut n).is_err()
                || moves.iter().take(n as usize / size_of::<DXGI_OUTDUPL_MOVE_RECT>()).any(|m| touches(&m.DestinationRect))
        }
    }
}

/// Both textures live on the same D3D11 device. Only the small crop needs mips.
pub(super) fn copy_region(gpu: &Gpu, source: &ID3D11Texture2D, area: Rect, image: &mut Option<Texture>) -> Result<()> {
    if image.as_ref().is_none_or(|t| t.rect.w != area.w || t.rect.h != area.h) {
        *image = Some(gpu.texture(area.w as u32, area.h as u32, area)?);
    }
    let target = image.as_mut().ok_or(E_FAIL)?;
    target.rect = area;
    let region = D3D11_BOX { left: area.x as u32, top: area.y as u32, right: area.right() as u32, bottom: area.bottom() as u32, front: 0, back: 1 };
    unsafe {
        gpu.context.CopySubresourceRegion(&target.image, 0, 0, 0, 0, source, 0, Some(&region));
    }
    target.refresh(gpu);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_padded_bar_is_copied_and_clipped() {
        let screen = rect(0., 0., 1920., 1080.);
        let at = |r| region(screen, 1., [r].into_iter());
        assert_eq!(at(rect(0., 0., 40., 40.)), Some(rect(0., 0., 96., 96.)));
        assert_eq!(at(rect(-200., 0., 40., 40.)), None);
        assert_eq!(region(screen, 1., std::iter::empty()), None);
        let row = [rect(600., 1026., 150., 46.), rect(750., 1026., 500., 46.)];
        assert_eq!(region(screen, 1., row.into_iter()), Some(rect(544., 992., 768., 88.)));
    }
}
