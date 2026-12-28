//! The WebView is a child of the same composition tree as the moving glass.
//! Its small, transparent HWND only receives input at the resting position.
use super::Player;
use smooth_core::Rect;
use std::cell::RefCell;
use std::rc::{Rc, Weak};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{ScreenToClient, ValidateRect};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Composition::{Compositor, ContainerVisual};
use windows_numerics::{Vector2, Vector3};

// Multiple independently hosted panels can coexist with the parked music player.
thread_local! { static OWNERS: RefCell<std::collections::BTreeMap<isize,Weak<Player>>> = const { RefCell::new(std::collections::BTreeMap::new()) }; }

pub(super) struct Live {
    web: ICoreWebView2CompositionController,
    frame: ContainerVisual,
}

// A windowed WebView sends WM_PARENTNOTIFY to this same host.
pub(super) fn watch(player: &Rc<Player>) -> Result<()> {
    unsafe { SetWindowSubclass(player.hwnd, Some(pointer), 1, 0).ok()? };
    OWNERS.with_borrow_mut(|map| map.insert(player.hwnd.0 as isize, Rc::downgrade(player)));
    Ok(())
}

pub(super) fn forget(hwnd: HWND) {
    OWNERS.with_borrow_mut(|map| map.remove(&(hwnd.0 as isize)));
    unsafe {
        let _ = RemoveWindowSubclass(hwnd, Some(pointer), 1);
    }
}

impl Live {
    pub fn new(compositor: &Compositor, web: ICoreWebView2CompositionController) -> Result<Self> {
        let frame = compositor.CreateContainerVisual()?;
        let root = compositor.CreateContainerVisual()?;
        frame.Children()?.InsertAtTop(&root)?;
        unsafe { web.SetRootVisualTarget(&root)? };
        Ok(Self { web, frame })
    }

    pub fn mount(&self, parent: &ContainerVisual, area: Rect, radius: f32) -> Result<()> {
        let size = Vector2 { X: area.w, Y: area.h };
        let offset = Vector3 { X: area.x, Y: area.y, Z: 0. };
        if self.frame.Size()? != size || self.frame.Offset()? != offset {
            let c = self.frame.Compositor()?;
            let round = c.CreateRoundedRectangleGeometry()?;
            round.SetSize(size)?;
            round.SetCornerRadius(Vector2 { X: radius, Y: radius })?;
            self.frame.SetClip(&c.CreateGeometricClipWithGeometry(&round)?)?;
            self.frame.SetSize(size)?;
            self.frame.SetOffset(offset)?;
        }
        if self.frame.Parent().as_ref().ok() != Some(parent) {
            self.unmount();
            parent.Children()?.InsertAtTop(&self.frame)?;
        }
        Ok(())
    }

    pub fn unmount(&self) {
        let _ = self.frame.Parent().and_then(|p| p.Children()).and_then(|v| v.Remove(&self.frame));
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        self.unmount();
        unsafe {
            let _ = self.web.SetRootVisualTarget(None::<&IUnknown>);
        }
    }
}

unsafe extern "system" fn pointer(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    unsafe {
        let Some(p) = OWNERS.with_borrow(|map| map.get(&(hwnd.0 as isize)).and_then(Weak::upgrade)) else { return DefSubclassProc(hwnd, msg, w, l) };
        let notified = msg == WM_PARENTNOTIFY && w.0 as u16 as u32 == WM_MBUTTONDOWN;
        if (notified || matches!(msg, WM_MBUTTONDOWN | WM_MBUTTONDBLCLK | WM_MBUTTONUP)) && p.visible.get() && p.detachable.get() {
            if let Some((parent, area, _)) = p.placed.get() {
                let x = area.x as i32 + l.0 as i16 as i32;
                let y = area.y as i32 + (l.0 >> 16) as i16 as i32;
                let event = if msg == WM_MBUTTONUP { crate::win::Ev::Release } else { crate::win::Ev::Press };
                crate::win::push(event(parent, crate::win::Button::Middle, x, y));
                return LRESULT(0);
            }
        }
        let Some(live) = p.live.get() else { return DefSubclassProc(hwnd, msg, w, l) };
        match msg {
            WM_NCHITTEST => return LRESULT(HTCLIENT as isize),
            WM_ERASEBKGND => return LRESULT(1),
            WM_PAINT => {
                let _ = ValidateRect(Some(hwnd), None);
                return LRESULT(0);
            }
            WM_SETCURSOR => {
                let mut cursor = HCURSOR::default();
                if live.web.Cursor(&mut cursor).is_ok() {
                    SetCursor(Some(cursor));
                    return LRESULT(1);
                }
            }
            WM_MOUSEMOVE..=WM_MOUSEHWHEEL | 0x02A3 => {
                // WebView2 uses Win32 mouse message values and client pixels.
                let mut point = POINT { x: l.0 as i16 as i32, y: (l.0 >> 16) as i16 as i32 };
                let keys = (w.0 & 0x7f) as i32;
                let data = match msg {
                    WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
                        let _ = ScreenToClient(hwnd, &mut point);
                        (w.0 >> 16) as i16 as i32 as u32
                    }
                    WM_XBUTTONDOWN | WM_XBUTTONUP | WM_XBUTTONDBLCLK => (w.0 >> 16) as u16 as u32,
                    _ => 0,
                };
                match msg {
                    WM_MOUSEMOVE => {
                        let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                        let _ = TrackMouseEvent(&mut t);
                    }
                    WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN => {
                        if let Ok(c) = live.web.cast::<ICoreWebView2Controller>() {
                            let _ = c.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
                        }
                        SetCapture(hwnd);
                    }
                    WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP | WM_XBUTTONUP if keys & 0x73 == 0 && GetCapture() == hwnd => {
                        let _ = ReleaseCapture();
                    }
                    _ => {}
                }
                let _ = live.web.SendMouseInput(COREWEBVIEW2_MOUSE_EVENT_KIND(msg as i32), COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS(keys), data, point);
                return LRESULT(0);
            }
            _ => {}
        }
        DefSubclassProc(hwnd, msg, w, l)
    }
}
