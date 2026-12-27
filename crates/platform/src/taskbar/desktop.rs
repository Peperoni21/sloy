//! Explorer can reflow desktop icons when an AppBar changes the work area.
//! Keep the desktop's own item IDs in memory for just that transition.
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::{Common::ITEMIDLIST, *};
use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;

struct Icon(*mut ITEMIDLIST);
impl Drop for Icon {
    fn drop(&mut self) {
        unsafe { CoTaskMemFree(Some(self.0.cast())) }
    }
}

pub(super) struct Snapshot {
    view: IFolderView2,
    window: HWND,
    origin: RECT,
    spacing: POINT,
    monitors: Vec<crate::util::Monitor>,
    icons: Vec<(Icon, POINT)>,
}

fn grid(view: &IFolderView2) -> Result<POINT> {
    unsafe {
        if view.GetCurrentFolderFlags()? & FWF_AUTOARRANGE.0 as u32 != 0 {
            return Err(E_FAIL.into());
        }
        let mut spacing = POINT::default();
        view.GetSpacing(&mut spacing)?;
        Ok(spacing)
    }
}

fn bounds(window: HWND) -> Result<RECT> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(window, &mut r)? };
    Ok(r)
}

impl Snapshot {
    pub(super) fn capture() -> Option<Self> {
        Self::read().ok()
    }

    fn read() -> Result<Self> {
        unsafe {
            let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
            let empty = VARIANT::default();
            let desktop = windows.FindWindowSW(&empty, &empty, SWC_DESKTOP, &mut 0, SWFO_NEEDDISPATCH)?;
            let browser: IShellBrowser = desktop.cast::<IServiceProvider>()?.QueryService(&SID_STopLevelBrowser)?;
            let shell = browser.QueryActiveShellView()?;
            let window = shell.GetWindow()?;
            let view: IFolderView2 = shell.cast()?;
            let spacing = grid(&view)?;
            let origin = bounds(window)?;
            let monitors = crate::util::monitors();
            let count = view.ItemCount(SVGIO_ALLVIEW)?;
            if !(1..=4096).contains(&count) {
                return Err(E_FAIL.into());
            }
            let mut icons = Vec::new();
            for index in 0..count {
                let id = Icon(view.Item(index)?);
                if !id.0.is_null() {
                    if let Ok(p) = view.GetItemPosition(id.0) {
                        icons.push((id, p));
                    }
                }
            }
            Ok(Self { view, window, origin, spacing, monitors, icons })
        }
    }

    fn unchanged(&self) -> bool {
        // Explorer rounds vertical grid spacing again after the taskbar returns.
        // A one-pixel difference is normal even with the same icon size.
        bounds(self.window).ok() == Some(self.origin)
            && grid(&self.view).is_ok_and(|s| s.x.abs_diff(self.spacing.x) <= 2 && s.y.abs_diff(self.spacing.y) <= 2)
            && self.monitors == crate::util::monitors()
    }

    pub(super) fn repair(&self) {
        if !self.unchanged() {
            return;
        }
        let mut ids = Vec::new();
        let mut points = Vec::new();
        for (id, before) in &self.icons {
            let Ok(now) = (unsafe { self.view.GetItemPosition(id.0) }) else { continue };
            if now != *before && crossed(&self.monitors, self.origin, self.spacing, *before, now) {
                ids.push(id.0 as *const ITEMIDLIST);
                points.push(*before);
            }
        }
        if !ids.is_empty() && self.unchanged() {
            unsafe {
                let _ = self.view.SelectAndPositionItems(ids.len() as u32, ids.as_ptr(), Some(points.as_ptr()), SVSI_POSITIONITEM.0 as u32);
            }
        }
    }
}

fn crossed(monitors: &[crate::util::Monitor], origin: RECT, spacing: POINT, before: POINT, now: POINT) -> bool {
    let screen = |p: POINT| {
        let x = origin.left + p.x + spacing.x / 2;
        let y = origin.top + p.y + spacing.y / 2;
        monitors.iter().position(|m| (m.x..m.x + m.w).contains(&x) && (m.y..m.y + m.h).contains(&y))
    };
    matches!((screen(before),screen(now)), (Some(a), Some(b)) if a != b)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_fix_cross_monitor_moves_in_desktop_coordinates() {
        let monitor = |x, y, w, h| crate::util::Monitor { id: 1, name: String::new(), x, y, w, h, scale: 1., primary: x == 0 };
        let screens = [monitor(0, 0, 1920, 1080), monitor(1920, -500, 2560, 1440)];
        let before = POINT { x: 15, y: 525 };
        let moved = |x, y| crossed(&screens, RECT { top: -500, ..Default::default() }, POINT { x: 75, y: 90 }, before, POINT { x, y });
        assert!(moved(1980, 20));
        assert!(!moved(330, 900));
        assert!(!moved(30, 30));
    }

    #[test]
    #[ignore = "read-only check of the Explorer desktop view"]
    fn desktop_view_probe() -> Result<()> {
        use windows::Win32::UI::HiDpi::*;
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
        let s = Snapshot::read()?;
        assert!(s.unchanged());
        let mut counts = vec![0; s.monitors.len()];
        for (_, p) in &s.icons {
            for (i, m) in s.monitors.iter().enumerate() {
                if (m.x..m.x + m.w).contains(&(p.x + s.origin.left + s.spacing.x / 2)) && (m.y..m.y + m.h).contains(&(p.y + s.origin.top + s.spacing.y / 2)) {
                    counts[i] += 1;
                }
            }
        }
        println!("{} desktop items, distribution {:?}, origin {:?}, grid {:?}", s.icons.len(), counts, s.origin, s.spacing);
        let mut points = s.icons.iter().map(|(_, p)| (p.x, p.y)).collect::<Vec<_>>();
        points.sort_unstable();
        println!("Position checksum {}", crate::util::sha256(format!("{points:?}").as_bytes()));
        Ok(())
    }
}
