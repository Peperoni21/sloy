//! Wake the UI through GetMessageW so the compositor still commits changes.
use smooth_platform::util;
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, INVALID_HANDLE_VALUE, LPARAM, WPARAM};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub struct FrameClock {
    host: isize,
    fast: Option<Wake>,
}

// One auto-reset timer per UI thread. The callback never touches shell state.
// No process-wide timer resolution change and no repeating animation timer.
struct Wake {
    timer: HANDLE,
    wait: HANDLE,
}

impl Wake {
    fn new(host: isize) -> Option<Self> {
        unsafe extern "system" fn wake(host: *mut std::ffi::c_void, _: bool) {
            let _ = unsafe { PostMessageW(Some(HWND(host)), WM_NULL, WPARAM(0), LPARAM(0)) };
        }
        unsafe {
            let timer = CreateWaitableTimerExW(None, PCWSTR::null(), CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS.0).ok()?;
            let mut wait = HANDLE::default();
            if RegisterWaitForSingleObject(&mut wait, timer, Some(wake), Some(host as _), INFINITE, WT_EXECUTEDEFAULT).is_err() {
                let _ = CloseHandle(timer);
                return None;
            }
            Some(Self { timer, wait })
        }
    }
}

impl Drop for Wake {
    fn drop(&mut self) {
        unsafe {
            let _ = CancelWaitableTimer(self.timer);
            let _ = UnregisterWaitEx(self.wait, Some(INVALID_HANDLE_VALUE));
            let _ = CloseHandle(self.timer);
        }
    }
}

impl FrameClock {
    pub fn new(host: isize) -> Self {
        Self { host, fast: Wake::new(host) }
    }

    pub fn arm(&self, next: Option<Instant>) {
        let delay = next.map_or(Duration::from_secs(60), |t| t.saturating_duration_since(Instant::now()));
        unsafe {
            if let Some(wake) = &self.fast {
                if delay <= Duration::from_millis(32) {
                    let ticks = -(delay.as_nanos().div_ceil(100).max(1) as i64);
                    if SetWaitableTimer(wake.timer, &ticks, 0, None, None, false).is_ok() {
                        let _ = KillTimer(Some(util::hwnd(self.host)), 1);
                        return;
                    }
                } else {
                    let _ = CancelWaitableTimer(wake.timer);
                }
            }
            SetTimer(Some(util::hwnd(self.host)), 1, delay.as_millis().min(60_000) as u32 + 1, None);
        }
    }
}

#[test]
#[ignore = "measures the Windows message pump in an interactive session"]
fn high_refresh_frame_wakeups() -> windows::core::Result<()> {
    use crate::win;
    win::register()?;
    let host = win::host()?;
    let clock = FrameClock::new(host);
    for screen in util::monitors() {
        eprintln!("Windows display {}x{} at {:.2} Hz", screen.w, screen.h, smooth_platform::power::refresh_hz(&screen.name));
    }
    for hz in [240, 400] {
        let interval = Duration::from_secs_f64(1. / hz as f64);
        let mut late = Vec::new();
        let mut due = Instant::now() + interval;
        for _ in 0..96 {
            while Instant::now() < due {
                clock.arm(Some(due));
                unsafe {
                    let mut msg = MSG::default();
                    assert!(GetMessageW(&mut msg, None, 0, 0).as_bool());
                    DispatchMessageW(&msg);
                }
            }
            let now = Instant::now();
            late.push(now - due);
            due = if now - due > interval / 2 { now + interval } else { due + interval };
        }
        late.sort_unstable();
        eprintln!("{hz} Hz, 96 wakeups, late by p50 {:?}, p95 {:?}, worst {:?}", late[48], late[91], late[95]);
        assert!(late[48] < interval / 2 && late[91] < interval, "message pump too slow for {hz} Hz");
    }
    drop(clock);
    win::destroy(host);
    Ok(())
}
