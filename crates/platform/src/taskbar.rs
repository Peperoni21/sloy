//! Hiding the Windows taskbar, and always being able to bring it back.
//!
//! Before anything is hidden the original state is written to a file. As long as that file
//! exists the taskbar is ours to restore: on exit, by the guard process, or on the next start.
mod desktop;
use crate::util::data_dir;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Threading::{GetCurrentProcessId, CREATE_NO_WINDOW};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

fn note() -> PathBuf {
    data_dir().join("taskbar.txt")
}

/// Explorer's taskbars. The tray host of this app has the same class name and must not be touched.
pub fn explorer_bars() -> Vec<HWND> {
    let mut out = vec![];
    unsafe {
        for class in [w!("Shell_TrayWnd"), w!("Shell_SecondaryTrayWnd")] {
            let mut after = None;
            while let Ok(h) = FindWindowExW(None, after, class, None) {
                let mut pid = 0;
                GetWindowThreadProcessId(h, Some(&mut pid));
                if pid != GetCurrentProcessId() && crate::util::process_path(pid).is_some_and(|p| p.to_lowercase().ends_with("\\explorer.exe")) {
                    out.push(h);
                }
                after = Some(h);
            }
        }
    }
    out
}

fn data(h: HWND) -> APPBARDATA {
    APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: h, ..Default::default() }
}
fn set_state(state: u32) {
    if let Some(h) = explorer_bars().first() {
        let mut d = data(*h);
        d.lParam = LPARAM(state as isize);
        unsafe { SHAppBarMessage(ABM_SETSTATE, &mut d) };
    }
}
fn state() -> u32 {
    unsafe { SHAppBarMessage(ABM_GETSTATE, &mut data(HWND::default())) as u32 }
}

// Keep Explorer's own bottom reservation when the Layers bar is on that
// edge too. The AppBar will ask only for the remaining height.
fn while_hidden(original: u32, share_bottom: bool) -> u32 {
    if share_bottom {
        original
    } else {
        original | ABS_AUTOHIDE
    }
}

fn auto_hide(state: u32) -> bool {
    state & ABS_AUTOHIDE != 0
}

fn apply_state(wanted: u32) {
    if auto_hide(state()) != auto_hide(wanted) {
        // Windows 11 may report zero for a fixed taskbar. Use the documented
        // always-on-top value to explicitly turn auto-hide off.
        set_state(wanted | ABS_ALWAYSONTOP);
    }
}

/// Whoever asks Explorer for something waits for its answer, and on some computers that takes very long. So a thread
/// of its own does the asking, one thing after the other, and the interface never stands still for it.
fn ask(what: impl FnOnce() + Send + 'static) {
    type Job = Box<dyn FnOnce() + Send>;
    static ASKER: OnceLock<Sender<Job>> = OnceLock::new();
    let asker = ASKER.get_or_init(|| {
        let (tx, rx) = channel::<Job>();
        // IFolderView on Explorer's desktop needs a single-threaded apartment.
        let _ = std::thread::Builder::new().name("taskbar".into()).spawn(move || {
            let initialized = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() };
            rx.into_iter().for_each(|job| job());
            if initialized {
                unsafe { CoUninitialize() }
            }
        });
        tx
    });
    let _ = asker.send(Box::new(what));
}
/// Wait until all that was asked so far is done, but not for longer than that.
pub fn finish(time: Duration) -> bool {
    let (tx, rx) = channel();
    ask(move || {
        let _ = tx.send(());
    });
    let since = Instant::now();
    loop {
        match rx.recv_timeout(Duration::from_millis(5)) {
            Ok(()) => return true,
            Err(RecvTimeoutError::Timeout) if since.elapsed() < time => unsafe {
                // Explorer may be waiting for one of our windows itself. This lets them answer, and nothing else.
                let _ = PeekMessageW(&mut MSG::default(), None, 0, 0, PM_NOREMOVE | PM_QS_SENDMESSAGE);
            },
            Err(_) => return false,
        }
    }
}

/// It is being given back, so nobody may hide it again.
static RETURNED: AtomicBool = AtomicBool::new(false);

thread_local! {
    static DESKTOP: std::cell::RefCell<Option<desktop::Snapshot>> = const { std::cell::RefCell::new(None) };
}

/// Interleave capture and repair with the same queue that talks to Explorer.
/// The snapshot never crosses threads, and expires with this transition.
pub fn begin_layout_change() {
    ask(|| DESKTOP.set(desktop::Snapshot::capture()));
}
pub fn end_layout_change() {
    ask(|| {
        if let Some(snapshot) = DESKTOP.take() {
            std::thread::sleep(Duration::from_millis(240));
            snapshot.repair();
        }
    });
}

pub fn hidden() -> bool {
    note().exists()
}
pub fn hide(share_bottom: bool) {
    ask(move || {
        if explorer_bars().is_empty() {
            return;
        }
        let original = match std::fs::read_to_string(note()) {
            Ok(s) => s.trim().parse().unwrap_or(ABS_ALWAYSONTOP),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let current = state();
                if smooth_core::store::write_atomic(&note(), current.to_string().as_bytes()).is_err() {
                    return;
                }
                current
            }
            Err(_) => return,
        };
        RETURNED.store(false, SeqCst);
        // Out of sight first: that needs no answer.
        cover();
        apply_state(while_hidden(original, share_bottom));
        cover();
    });
}
/// Hide what Explorer has shown again.
pub fn cover() {
    if RETURNED.load(SeqCst) || !hidden() {
        return;
    }
    for h in explorer_bars() {
        unsafe {
            if IsWindowVisible(h).as_bool() {
                // Secondary taskbars may ignore ShowWindowAsync while Explorer
                // is recomputing the work area. Never wait on its UI thread.
                let flags = SWP_HIDEWINDOW | SWP_ASYNCWINDOWPOS | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER;
                if SetWindowPos(h, None, 0, 0, 0, 0, flags).is_err() {
                    let _ = ShowWindowAsync(h, SW_HIDE);
                }
            }
        }
    }
}
/// Put everything back, without waiting for Explorer longer than that. The guard does what is not done by then.
pub fn give_back(time: Duration) {
    RETURNED.store(true, SeqCst);
    ask(restore_on_worker);
    if !time.is_zero() {
        finish(time);
    }
}
/// Put everything back. Safe to call at any time, from any process, but it waits for Explorer.
pub fn restore() {
    if hidden() {
        begin_layout_change();
        give_back(Duration::ZERO);
        end_layout_change();
        finish(Duration::from_secs(5));
    }
}

fn visible_on_screen(h: HWND) -> bool {
    unsafe {
        let mut r = RECT::default();
        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !IsWindowVisible(h).as_bool() || GetWindowRect(h, &mut r).is_err() || !GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut m).as_bool() {
            return false;
        }
        let s = m.rcMonitor;
        let width = (r.right.min(s.right) - r.left.max(s.left)).max(0);
        let height = (r.bottom.min(s.bottom) - r.top.max(s.top)).max(0);
        width * 2 > r.right - r.left && height * 2 > r.bottom - r.top
    }
}

fn restore_on_worker() {
    RETURNED.store(true, SeqCst);
    let Ok(t) = std::fs::read_to_string(note()) else { return };
    let original = t.trim().parse().unwrap_or(ABS_ALWAYSONTOP);
    for attempt in 0..10 {
        let bars = explorer_bars();
        if bars.is_empty() {
            return; // Leave the recovery note for the guard.
        }
        for h in &bars {
            unsafe {
                let _ = ShowWindowAsync(*h, SW_SHOWNA);
            }
        }
        if attempt == 4 && !auto_hide(original) {
            set_state(ABS_ALWAYSONTOP);
        } else {
            apply_state(original);
        }
        std::thread::sleep(Duration::from_millis(80));
        if auto_hide(state()) == auto_hide(original) && bars.iter().all(|&h| if auto_hide(original) { unsafe { IsWindowVisible(h).as_bool() } } else { visible_on_screen(h) }) {
            let _ = std::fs::remove_file(note());
            return;
        }
    }
}

/// Reserves a strip along the screen edge, so maximised windows do not go under the bar.
pub struct Strip {
    hwnd: isize,
}
impl Strip {
    pub fn new(hwnd: isize, message: u32) -> Strip {
        ask(move || {
            let mut d = data(crate::util::hwnd(hwnd));
            d.uCallbackMessage = message;
            unsafe { SHAppBarMessage(ABM_NEW, &mut d) };
        });
        Strip { hwnd }
    }
    pub fn set(&self, m: &crate::util::Monitor, top: bool, height: i32) {
        let (from, to) = if top { (m.y, m.y + height) } else { (m.y + m.h - height, m.y + m.h) };
        let edge = if top { ABE_TOP } else { ABE_BOTTOM };
        let strip = [self.hwnd as i64, edge as i64, m.x as i64, from as i64, (m.x + m.w) as i64, to as i64];
        ask(move || send_out(strip));
    }
}
impl Drop for Strip {
    fn drop(&mut self) {
        let h = self.hwnd;
        ask(move || {
            unsafe { SHAppBarMessage(ABM_REMOVE, &mut data(crate::util::hwnd(h))) };
        });
    }
}

/// How a second copy of the program is told to place a strip, see `place`.
pub const PLACE: &str = "--strip";

/// Windows gives the rectangle of a strip to the process that owns `Shell_TrayWnd`, in shared memory. But where our tray
/// host is in front that is ourselves, and to its own process it gives a mere address, which means nothing to Explorer when
/// the host passes it on. So another process has to ask.
fn send_out(strip: [i64; 6]) {
    let Ok(exe) = std::env::current_exe() else { return };
    let Ok(mut child) = Command::new(exe).arg(PLACE).args(strip.map(|n| n.to_string())).creation_flags(CREATE_NO_WINDOW.0).spawn() else { return };
    // If Explorer hangs, so does whoever asks it, and the next request must not wait for that.
    let since = Instant::now();
    while matches!(child.try_wait(), Ok(None)) {
        if since.elapsed() > Duration::from_secs(3) {
            let _ = child.kill();
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}
/// The other process: window, edge, left, top, right, bottom. The window must have its `Strip` already.
pub fn place(args: &[String]) {
    let n: Vec<i64> = args.iter().filter_map(|a| a.parse().ok()).collect();
    let [h, edge, left, top, right, bottom] = n[..] else { return };
    let mut d = data(crate::util::hwnd(h as isize));
    d.uEdge = edge as u32;
    d.rc = RECT { left: left as i32, top: top as i32, right: right as i32, bottom: bottom as i32 };
    // The total height is fixed. Never stack a second full strip on top of
    // the space already occupied by Explorer or by another AppBar.
    let desired = d.rc;
    if unsafe { SHAppBarMessage(ABM_QUERYPOS, &mut d) } != 0 {
        d.rc = available_strip(desired, d.rc);
    }
    unsafe { SHAppBarMessage(ABM_SETPOS, &mut d) };
}

fn available_strip(desired: RECT, mut available: RECT) -> RECT {
    available.top = available.top.max(desired.top).min(desired.bottom);
    available.bottom = available.bottom.min(desired.bottom).max(available.top);
    available
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bottom_bar_preserves_native_auto_hide_preference() {
        for original in [0, ABS_ALWAYSONTOP, ABS_AUTOHIDE, ABS_AUTOHIDE | ABS_ALWAYSONTOP] {
            assert_eq!(while_hidden(original, true), original);
            assert!(auto_hide(while_hidden(original, false)));
        }
    }
    #[test]
    fn existing_bottom_reservation_is_not_counted_twice() {
        for (height, strip, taskbar) in [(1080, 58, 48), (1660, 87, 72)] {
            let desired = RECT { top: height - strip, bottom: height, ..Default::default() };
            let available = RECT { top: height - strip - taskbar, bottom: height - taskbar, ..desired };
            let r = available_strip(desired, available);
            assert_eq!(r.bottom - r.top, strip - taskbar);
            assert_eq!(available_strip(desired, desired), desired);
        }
    }
    #[test]
    fn nobody_waits_for_an_explorer_that_does_not_answer() {
        let (tx, rx) = channel::<()>();
        let (done, order) = channel();
        let first = done.clone();
        ask(move || {
            let _ = rx.recv();
            let _ = first.send(1);
        });
        ask(move || {
            let _ = done.send(2);
        });
        assert!(!finish(Duration::from_millis(30)), "it is still busy, and we go on");
        drop(tx);
        assert!(finish(Duration::from_secs(5)));
        assert_eq!(order.iter().collect::<Vec<_>>(), [1, 2]);
    }
}
