//! A hidden magnifier can exclude this overlay from its own source, while
//! screen sharing still sees the finished window. The legacy callback is
//! optional: fail back to wallpaper if Windows does not supply a valid crop.
//! Never switch to the global DXGI exclusion in this mode.
use super::gpu::{Gpu, Texture};
use super::live::covers;
use smooth_shapes::Rect;
use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::{E_FAIL, HWND, RECT};
use windows::Win32::Graphics::Gdi::HRGN;
use windows::Win32::Graphics::Imaging::GUID_WICPixelFormat32bppRGBA;
use windows::Win32::UI::Magnification::*;
use windows::Win32::UI::WindowsAndMessaging::*;

// Exactly one buffer travels between the worker and the renderer. The callback
// owns no D3D objects and the UI never waits for a screen readback.
struct Crop {
    area: Rect,
    pixels: Vec<u8>,
    changed: Option<bool>,
}

pub(super) struct Filtered {
    send: Sender<Crop>,
    receive: Receiver<Crop>,
    pending: Option<Instant>,
    spare: Vec<u8>,
    pub image: Option<Texture>,
}

impl Filtered {
    pub fn open(show: isize, screen: Rect) -> Result<Self> {
        let mut bounds = RECT::default();
        unsafe { GetWindowRect(HWND(show as _), &mut bounds)? };
        if bounds.right - bounds.left != screen.w as i32 || bounds.bottom - bounds.top != screen.h as i32 {
            return Err(E_FAIL.into());
        }
        let (send, requests) = channel();
        let (replies, receive) = channel();
        std::thread::Builder::new()
            .name("glass-crop".into())
            .spawn(move || {
                // On any failure close the reply channel so Liquid retries with backoff.
                let _ = worker(HWND(show as _), bounds, requests, replies);
            })
            .map_err(|_| E_FAIL)?;
        Ok(Self { send, receive, pending: None, spare: Vec::new(), image: None })
    }

    pub fn update(&mut self, gpu: &Gpu, mut area: Rect, moving: bool) -> Result<Option<bool>> {
        if let Some(old) = &self.image {
            if moving && covers(old.rect, area) {
                area = old.rect;
            }
        }
        if let Some(since) = self.pending {
            let frame = match self.receive.try_recv() {
                Ok(frame) => frame,
                Err(TryRecvError::Empty) if since.elapsed() < Duration::from_secs(2) => return Ok(None),
                Err(_) => return Err(E_FAIL.into()),
            };
            self.pending = None;
            self.spare = frame.pixels;
            if frame.area == area {
                if !frame.changed.ok_or(E_FAIL)? && self.image.as_ref().is_some_and(|t| t.rect == area) {
                    return Ok(Some(false));
                }
                let (w, h) = (area.w as u32, area.h as u32);
                if self.image.as_ref().is_none_or(|t| t.rect.w != area.w || t.rect.h != area.h) {
                    // The control advertises WIC RGBA but delivers Windows DIB
                    // byte order (blue first), the same layout as the DXGI path.
                    self.image = Some(gpu.texture(w, h, area)?);
                }
                let target = self.image.as_mut().ok_or(E_FAIL)?;
                target.rect = area;
                unsafe { gpu.context.UpdateSubresource(&target.image, 0, None, self.spare.as_ptr().cast(), w * 4, 0) };
                #[cfg(feature = "gpu-timing")]
                super::count(|c| c.uploaded += u64::from(w) * u64::from(h));
                target.refresh(gpu);
                return Ok(Some(true));
            }
            // A resize overtook the sample. Never compare the next crop against
            // pixels that were not submitted to the GPU.
            self.spare.clear();
        }
        self.send.send(Crop { area, pixels: std::mem::take(&mut self.spare), changed: None }).map_err(|_| E_FAIL)?;
        self.pending = Some(Instant::now());
        Ok(None)
    }
}

struct Magnification;
impl Drop for Magnification {
    fn drop(&mut self) {
        unsafe {
            let _ = MagUninitialize();
        }
    }
}

struct WindowHandle(HWND);
impl Drop for WindowHandle {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

fn worker(mut show: HWND, bounds: RECT, requests: Receiver<Crop>, replies: Sender<Crop>) -> Result<()> {
    unsafe {
        MagInitialize().ok()?;
        let _mag = Magnification;
        let host = WindowHandle(CreateWindowExW(WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("Static"), None, WS_POPUP, 0, 0, 0, 0, None, None, None, None)?);
        let mut current: Option<((i32, i32), WindowHandle)> = None;
        while let Ok(crop) = requests.recv() {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&msg);
            }
            let r = crop.area;
            let (left, top) = (bounds.left + r.x as i32, bounds.top + r.y as i32);
            let (w, h) = (r.w as i32, r.h as i32);
            // Resizing an active control can re-enter Magnification.dll with the
            // previous source and the new stride. Give each size its own control.
            if current.as_ref().is_none_or(|(size, _)| *size != (w, h)) {
                let child = WindowHandle(CreateWindowExW(WINDOW_EX_STYLE::default(), WC_MAGNIFIER, None, WS_CHILD | WS_VISIBLE, 0, 0, w, h, Some(host.0), None, None, None)?);
                MagSetImageScalingCallback(child.0, Some(sample)).ok()?;
                MagSetWindowFilterList(child.0, MW_FILTERMODE_EXCLUDE, 1, &mut show).ok()?;
                current = Some(((w, h), child));
            }
            let (_, child) = current.as_ref().ok_or(E_FAIL)?;
            let control = child.0;
            let mut mode = MW_FILTERMODE::default();
            let mut excluded = HWND::default();
            if !IsWindow(Some(show)).as_bool() || MagGetWindowFilterList(control, &mut mode, 1, &mut excluded) != 1 || mode != MW_FILTERMODE_EXCLUDE || excluded != show {
                return Err(E_FAIL.into());
            }
            SAMPLE.with(|cell| cell.replace(Some(crop)));
            let ok = MagSetWindowSource(control, RECT { left, top, right: left + w, bottom: top + h });
            let crop = SAMPLE.with(RefCell::take).ok_or(E_FAIL)?;
            ok.ok()?;
            crop.changed.ok_or(E_FAIL)?;
            if replies.send(crop).is_err() {
                break;
            }
        }
        Ok(())
    }
}

thread_local! {
    static SAMPLE: RefCell<Option<Crop>> = const { RefCell::new(None) };
}

// Windows may pass an internal HWND. Each worker owns a single control, so
// accept only synchronous callbacks within its own MagSetWindowSource call.
unsafe extern "system" fn sample(_: HWND, src: *mut c_void, header: MAGIMAGEHEADER, _: *mut c_void, _: MAGIMAGEHEADER, _: RECT, _: RECT, _: HRGN) -> BOOL {
    SAMPLE.with(|cell| {
        let Ok(mut slot) = cell.try_borrow_mut() else { return BOOL(0) };
        let Some(crop) = slot.as_mut() else { return BOOL(0) };
        if src.is_null() || crop.changed.is_some() || !valid(&header, crop.area) {
            return BOOL(0);
        }
        // The source is owned by Windows for the duration of this call only.
        let pixels = unsafe { std::slice::from_raw_parts(src.cast::<u8>(), header.cbSize) };
        let changed = crop.pixels != pixels;
        if changed {
            crop.pixels.clear();
            crop.pixels.extend_from_slice(pixels);
        }
        crop.changed = Some(changed);
        BOOL(1)
    })
}

fn valid(h: &MAGIMAGEHEADER, area: Rect) -> bool {
    h.format == GUID_WICPixelFormat32bppRGBA
        && h.width == area.w as u32
        && h.height == area.h as u32
        && h.offset == 0
        && h.width.checked_mul(4) == Some(h.stride)
        && (h.stride as usize).checked_mul(h.height as usize) == Some(h.cbSize)
        && h.cbSize > 0
        && h.cbSize <= isize::MAX as usize
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_shapes::rect;
    use windows::Win32::Foundation::COLORREF;
    use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_WARP;
    use windows::Win32::Graphics::Gdi::{GetDC, GetPixel, ReleaseDC, UpdateWindow};

    #[test]
    fn only_accept_tightly_packed_rgba_crops() {
        let area = rect(32., 48., 96., 64.);
        let h = MAGIMAGEHEADER { width: 96, height: 64, format: GUID_WICPixelFormat32bppRGBA, stride: 384, offset: 0, cbSize: 24576 };
        assert!(valid(&h, area));
        assert!(!valid(&MAGIMAGEHEADER { stride: 385, ..h }, area));
        assert!(!valid(&MAGIMAGEHEADER { offset: 1, ..h }, area));
        assert!(!valid(&MAGIMAGEHEADER { cbSize: 24575, ..h }, area));
        assert!(!valid(&MAGIMAGEHEADER { format: GUID::zeroed(), ..h }, area));
        assert!(!valid(&h, rect(0., 0., 64., 96.)));
    }

    #[test]
    #[ignore = "requires an interactive desktop, briefly displays two test swatches"]
    fn only_the_private_sampler_omits_the_overlay() -> Result<()> {
        let gpu = Gpu::on_device(Gpu::device(D3D_DRIVER_TYPE_WARP)?, None)?;
        let screen = rect(0., 0., 144., 80.);
        let flags = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        unsafe {
            // A white static control behind a dark layered one.
            let background = WindowHandle(CreateWindowExW(flags, w!("Static"), None, WS_POPUP | WS_VISIBLE | WINDOW_STYLE(6), 150, 135, 144, 80, None, None, None, None)?);
            let overlay =
                WindowHandle(CreateWindowExW(flags | WS_EX_LAYERED | WS_EX_TRANSPARENT, w!("Static"), None, WS_POPUP | WS_VISIBLE | WINDOW_STYLE(4), 150, 135, 144, 80, None, None, None, None)?);
            SetLayeredWindowAttributes(overlay.0, COLORREF(0), 255, LWA_ALPHA)?;
            let _ = UpdateWindow(background.0);
            let _ = UpdateWindow(overlay.0);
            windows::Win32::Graphics::Dwm::DwmFlush()?;
            let HWND(hwnd) = overlay.0;
            let mut reader = Filtered::open(hwnd as isize, screen)?;
            let mut frame = |r| -> Result<_> {
                let start = Instant::now();
                loop {
                    if let Some(changed) = reader.update(&gpu, r, false)? {
                        return Ok((changed, reader.spare[0], reader.image.as_ref().unwrap().rect));
                    }
                    assert!(start.elapsed() < Duration::from_secs(3));
                    std::thread::sleep(Duration::from_millis(8));
                }
            };
            let crop = rect(12., 12., 72., 40.);
            assert_eq!(frame(crop)?, (true, 255, crop));
            assert_eq!(frame(crop)?, (false, 255, crop));
            assert_eq!(frame(screen)?, (true, 255, screen));
            for i in 0..8 {
                let next = rect(8., 4., 128., if i % 2 == 0 { 8. } else { 72. });
                assert_eq!(frame(next)?, (true, 255, next));
            }
            let mut affinity = u32::MAX;
            GetWindowDisplayAffinity(overlay.0, &mut affinity)?;
            assert_eq!(affinity, 0);
            let dc = GetDC(None);
            let visible = GetPixel(dc, 170, 155);
            ReleaseDC(None, dc);
            assert!(visible.0 & 255 < 200, "normal screen capture lost the overlay");
        }
        Ok(())
    }
}
