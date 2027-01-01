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

fn union(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    rect(x, y, a.right().max(b.right()) - x, a.bottom().max(b.bottom()) - y)
}

/// Keep both spring endpoints in the same crop. A split is eligible only
/// across a genuine gap between padded, mip-aligned regions.
pub(super) fn plan(screen: Rect, scale: f32, pairs: impl Iterator<Item = [Rect; 2]>, optics: smooth_shapes::color::Optics, split: bool, was_split: bool) -> Vec<Rect> {
    let boxes: Vec<_> = pairs.filter_map(|pair| region_with_margin(screen, scale, pair.into_iter(), optics)).collect();
    let Some(all) = boxes.iter().copied().reduce(union) else { return vec![] };
    let area = |r: Rect| r.w * r.h;
    let mut limit = area(all) - (area(all) * if was_split { 0.18 } else { 0.30 }).max(32768.);
    let mut best = None;
    if split && boxes.len() > 1 {
        for vertical in [true, false] {
            let (mut low, mut high): (Option<Rect>, Option<Rect>) = (None, None);
            for &r in &boxes {
                let first = if vertical { r.cy() < all.cy() } else { r.cx() < all.cx() };
                let group = if first { &mut low } else { &mut high };
                *group = Some(group.map_or(r, |v| union(v, r)));
            }
            if let (Some(a), Some(b)) = (low, high) {
                let gap = if vertical { b.y - a.bottom() } else { b.x - a.right() };
                let cost = area(a) + area(b);
                if gap >= 32. * scale && cost < limit {
                    best = Some([a, b]);
                    limit = cost;
                }
            }
        }
    }
    best.map_or_else(|| vec![all], Vec::from)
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
    pub images: Vec<Option<Texture>>,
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
            Ok(Self { duplication, _exclude: exclusion, images: Vec::new() })
        }
    }

    pub fn update(&mut self, gpu: &Gpu, areas: &[Rect], moving: bool) -> Result<bool> {
        let (mut info, mut resource) = (DXGI_OUTDUPL_FRAME_INFO::default(), None);
        unsafe {
            match self.duplication.AcquireNextFrame(0, &mut info, &mut resource) {
                // A quiet desktop may have no new frame, even after opening.
                Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(false),
                result => result?,
            }
            let _frame = Frame(&self.duplication);
            let source: ID3D11Texture2D = resource.ok_or(E_FAIL)?.cast()?;
            let damage = if info.LastPresentTime != 0 { Damage::read(&self.duplication) } else { Some(Damage::default()) };
            update_crops(gpu, &source, &mut self.images, areas, moving, damage.as_ref())
        }
    }
}

fn update_crops(gpu: &Gpu, source: &ID3D11Texture2D, images: &mut Vec<Option<Texture>>, areas: &[Rect], moving: bool, damage: Option<&Damage>) -> Result<bool> {
    let keep_larger = moving && images.len() == areas.len();
    images.resize_with(areas.len(), || None);
    let mut changed = false;
    for (slot, &requested) in images.iter_mut().zip(areas) {
        let area = slot.as_ref().filter(|t| keep_larger && covers(t.rect, requested) && areas.iter().all(|other| *other == requested || !overlaps(t.rect, *other))).map_or(requested, |t| t.rect);
        if slot.as_ref().is_none_or(|t| t.rect != area) || damage.is_none_or(|d| d.touches(area)) {
            copy_region(gpu, source, area, slot)?;
            changed = true;
        }
    }
    Ok(changed)
}

fn overlaps(a: Rect, b: Rect) -> bool {
    a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
}

#[derive(Default)]
struct Damage {
    rects: Vec<Rect>,
}

impl Damage {
    fn read(dup: &IDXGIOutputDuplication) -> Option<Self> {
        let mut dirty = [RECT::default(); 64];
        let mut moves = [DXGI_OUTDUPL_MOVE_RECT::default(); 32];
        let (mut nd, mut nm) = (0, 0);
        unsafe {
            dup.GetFrameDirtyRects(size_of_val(&dirty) as u32, dirty.as_mut_ptr(), &mut nd).ok()?;
            dup.GetFrameMoveRects(size_of_val(&moves) as u32, moves.as_mut_ptr(), &mut nm).ok()?;
        }
        let count = |bytes: u32, size, capacity| {
            let bytes = bytes as usize;
            (bytes.is_multiple_of(size) && bytes / size <= capacity).then_some(bytes / size)
        };
        let rect = |r: RECT| smooth_shapes::rect(r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32);
        let mut rects: Vec<_> = dirty[..count(nd, size_of::<RECT>(), dirty.len())?].iter().copied().map(rect).collect();
        for m in &moves[..count(nm, size_of::<DXGI_OUTDUPL_MOVE_RECT>(), moves.len())?] {
            let dst = rect(m.DestinationRect);
            rects.extend([dst, smooth_shapes::rect(m.SourcePoint.x as f32, m.SourcePoint.y as f32, dst.w, dst.h)]);
        }
        (!rects.is_empty()).then_some(Self { rects })
    }

    fn touches(&self, area: Rect) -> bool {
        self.rects.iter().any(|r| overlaps(*r, area))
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
    #[cfg(feature = "gpu-timing")]
    super::count(|w| {
        w.copied += area.w as u64 * area.h as u64;
        w.top += (area.y < 540.) as u64;
        w.bottom += (area.bottom() > 540.) as u64;
    });
    target.refresh(gpu);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Submit real D3D11 copies and real Composition draws against a synthetic
    /// desktop. The same fixture can force the one-crop policy for comparison.
    #[cfg(feature = "gpu-timing")]
    #[test]
    fn synthetic_desktop_copies_and_repaints_only_damaged_zones() -> Result<()> {
        use super::super::{take_work, Liquid, Scene};
        use crate::{Backdrop, Bitmap, Gfx, Glass, GlassStyle, Shape};
        use smooth_shapes::color::{rgb, Palette};
        use std::time::Instant;

        let _queue = crate::test_dispatcher()?;
        let gfx = Gfx::new()?;
        let desktop = rect(0., 0., 1920., 1080.);
        let engine = Liquid::new(&gfx, &Bitmap::new(1920, 1080, [24, 44, 68, 255].repeat(1920 * 1080)), 1920, 1080)?;
        let gpu = &engine.gpu;
        let palette = Palette::new(true, rgb(0x4477ff), 0.62);
        let style = GlassStyle::new(&gfx, Backdrop::Live, 1., 1.)?;
        let top = rect(840., 8., 240., 44.);
        let bottom = rect(360., 1026., 1200., 46.);
        let gap = rect(940., 528., 12., 16.);
        for split in [false, true] {
            let areas = plan(desktop, 1., [[top, top], [bottom, bottom]].into_iter(), palette.optics, split, false);
            let mut images = vec![];
            let make_pane = |r| -> Result<_> {
                let pane = Glass::new(&gfx, (desktop.w, desktop.h))?;
                pane.style(&style, &palette)?;
                pane.move_to(Shape { rect: r, radius: 20. }, None)?;
                pane.show()?;
                Ok(pane)
            };
            let panes = [make_pane(top)?, make_pane(bottom)?];
            for (step, dirty) in [vec![desktop], vec![gap], vec![top], vec![bottom], vec![top, bottom], vec![]].into_iter().enumerate() {
                let pixels = [12 + step as u8 * 22, 55, 96, 255].repeat(1920 * 1080);
                for r in &dirty {
                    let region = D3D11_BOX { left: r.x as u32, top: r.y as u32, right: r.right() as u32, bottom: r.bottom() as u32, front: 0, back: 1 };
                    unsafe { gpu.context.UpdateSubresource(&engine.wall.image, 0, Some(&region), pixels.as_ptr().cast(), 1920 * 4, 0) };
                }
                take_work();
                update_crops(gpu, &engine.wall.image, &mut images, &areas, false, Some(&Damage { rects: dirty }))?;
                let mut writes = [false; 2];
                for (i, pane) in panes.iter().enumerate() {
                    let before = crate::submissions();
                    let source = images.iter().flatten().find(|t| covers(t.rect, pane.target().rect)).unwrap();
                    pane.refract(&Scene { gpu, source, scale: 1., palette: &palette, revision: 1, pointer: None, strength: 0.65, joins: Default::default() }, Instant::now(), true)?;
                    writes[i] = crate::submissions() != before;
                }
                let actual = take_work();
                let expected = if split {
                    [(143360, 2, [true, true]), (0, 0, [false, false]), (30720, 1, [true, false]), (112640, 1, [false, true]), (143360, 2, [true, true]), (0, 0, [false, false])][step]
                } else if step == 5 {
                    (0, 0, [false, false])
                } else {
                    (1382400, 1, [true, true])
                };
                assert_eq!((actual.copied, actual.mips, writes), expected);
                eprintln!("ZONE split={split} step={step} copied_px={} mips={} blur_pairs={} pane_writes={writes:?}", actual.copied, actual.mips, actual.blurs);
            }
            // Same-sized relocated crop still needs fresh pixels on a cursor-only frame.
            let old = areas[0];
            let shifted = rect(old.x + 32., old.y, old.w, old.h);
            let before = images[0].as_ref().unwrap().image.clone();
            assert!(update_crops(gpu, &engine.wall.image, &mut images, &[shifted], false, Some(&Damage::default()))?);
            assert_eq!(images[0].as_ref().unwrap().image, before);
            assert!(!covers(shifted, old));
            // Missing metadata must refresh even an unchanged slot.
            assert!(update_crops(gpu, &engine.wall.image, &mut images, &[shifted], false, None)?);
        }
        Ok(())
    }

    #[test]
    fn separated_crops_cover_springs_and_ignore_gap_damage() {
        let screen = rect(0., 0., 1920., 1080.);
        let top = rect(840., 8., 240., 44.);
        let bottom = rect(360., 1026., 1200., 46.);
        let regions = |pairs: [[Rect; 2]; 2]| plan(screen, 1., pairs.into_iter(), Default::default(), true, false);
        let areas = regions([[top, top], [bottom, bottom]]);
        assert_eq!(region(screen, 1., [top, bottom].into_iter()), Some(rect(320., 0., 1280., 1080.)));
        assert_eq!(areas, [rect(800., 0., 320., 96.), rect(320., 992., 1280., 88.)]);
        for (r, expected) in [(rect(900., 512., 8., 8.), [false, false]), (top, [true, false]), (bottom, [false, true])] {
            let damage = Damage { rects: vec![r] };
            assert_eq!(areas.iter().map(|a| damage.touches(*a)).collect::<Vec<_>>(), expected);
        }
        assert_eq!(regions([[top, bottom], [bottom, bottom]]).len(), 1);
    }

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
