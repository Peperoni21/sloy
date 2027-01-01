//! Windows and their messages. A window procedure only writes down what happened; the program
//! reads it later, so nothing is ever called back in the middle of something else.
use smooth_platform::util::{hwnd, id};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::*;
use windows::Win32::System::RemoteDesktop::*;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
}

/// What happened, in the order it happened. The first number is the window, points are its pixels.
#[derive(Clone, Debug, PartialEq)]
pub enum Ev {
    Move(isize, i32, i32),
    Leave(isize),
    Press(isize, Button, i32, i32),
    Release(isize, Button, i32, i32),
    /// The mouse was taken away in the middle of a drag.
    Lost,
    Wheel(isize, i32, i32, i32),
    Palette(i32),
    Key(u16),
    Char(char),
    Active(isize, bool),
    HideMusic,
    MusicChanged,
    ModWeb(u64, Option<String>),
    MusicFrame,
    /// The shell hook: code and window.
    Shell(u32, isize),
    Clipboard,
    Settings(u32),
    Display,
    /// Woke up from sleep.
    Resumed,
    /// The screen went on or off, or the session was locked or unlocked.
    Visible(bool),
    Power,
    Explorer,
    /// The session ends; keep what must be kept.
    Ending,
    /// Another instance was started with this request.
    Call(Call),
    /// Files or text dragged over a window; `None` when it leaves.
    Drag(isize, u64, crate::drop::Kind, Option<(i32, i32)>),
    StashDrop(isize, (i32, i32), Vec<String>, Option<String>),
    /// A screen reader or another tool wants something from the place with this number.
    Ask(isize, usize, crate::uia::Ask),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Call {
    Show = 1,
    Quit = 2,
    Setup = 3,
}

thread_local! {
    static QUEUE: RefCell<VecDeque<Ev>> = const { RefCell::new(VecDeque::new()) };
    static MOUNTING: Cell<Option<(isize, isize)>> = const { Cell::new(None) };
    static TEXT_CURSOR: Cell<bool> = const { Cell::new(false) };
    static HIGH: Cell<u16> = const { Cell::new(0) };
    static CALLED: Cell<bool> = const { Cell::new(false) };
    static WATCHED: Cell<isize> = const { Cell::new(0) };
    static IDS: Cell<[u32; 3]> = const { Cell::new([0; 3]) };
}

// SetParent joins the two input queues. Windows can synchronously deactivate
// our local input even when the previous app kept the foreground throughout.
// Limit the exception to that call, never to a timer after opening a panel.
pub fn mount_child(child: HWND, parent: isize) {
    let previous = MOUNTING.replace(Some((parent, smooth_platform::wins::foreground())));
    unsafe {
        let _ = SetParent(child, Some(hwnd(parent)));
    }
    MOUNTING.set(previous);
}

fn mount_deactivation(input: isize, next: isize, front: isize) -> bool {
    next == 0 && front != 0 && front != input && MOUNTING.get() == Some((input, front))
}

pub const WAKE: u32 = WM_APP + 1;
/// Callback of the reserved strips.
pub const STRIP: u32 = WM_APP + 2;

pub fn push(e: Ev) {
    QUEUE.with_borrow_mut(|q| {
        if let (Ev::Move(a, ..), Some(Ev::Move(b, ..))) = (&e, q.back()) {
            if a == b {
                q.pop_back();
            }
        }
        q.push_back(e);
    });
    // Many messages are sent, not posted, and `GetMessageW` handles those without returning. A
    // posted one makes it return, so that the event is not left until something else happens.
    if !CALLED.replace(true) {
        unsafe {
            let _ = PostThreadMessageW(GetCurrentThreadId(), WM_NULL, WPARAM(0), LPARAM(0));
        }
    }
}
pub fn next() -> Option<Ev> {
    let e = QUEUE.with_borrow_mut(|q| q.pop_front());
    if e.is_none() {
        CALLED.set(false);
    }
    e
}
/// The pointer over text: a text cursor.
pub fn text_cursor(on: bool) {
    if TEXT_CURSOR.replace(on) != on {
        unsafe {
            if let Ok(c) = LoadCursorW(None, if on { IDC_IBEAM } else { IDC_ARROW }) {
                SetCursor(Some(c));
            }
        }
    }
}

fn call_message() -> u32 {
    unsafe { RegisterWindowMessageW(w!("SmoothShellCall")) }
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let me = id(h);
        let (x, y) = ((l.0 & 0xffff) as i16 as i32, (l.0 >> 16 & 0xffff) as i16 as i32);
        let [shell, explorer, call] = IDS.get();
        match m {
            WM_MOUSEMOVE => {
                if WATCHED.replace(me) != me {
                    let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                    let _ = TrackMouseEvent(&mut t);
                }
                push(Ev::Move(me, x, y));
            }
            // WM_MOUSELEAVE
            0x02A3 => {
                WATCHED.set(0);
                push(Ev::Leave(me));
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => push(Ev::Press(me, Button::Left, x, y)),
            WM_RBUTTONDOWN => push(Ev::Press(me, Button::Right, x, y)),
            WM_MBUTTONDOWN => push(Ev::Press(me, Button::Middle, x, y)),
            WM_LBUTTONUP => push(Ev::Release(me, Button::Left, x, y)),
            WM_RBUTTONUP => push(Ev::Release(me, Button::Right, x, y)),
            WM_MBUTTONUP => push(Ev::Release(me, Button::Middle, x, y)),
            WM_CAPTURECHANGED => push(Ev::Lost),
            WM_MOUSEWHEEL => {
                let mut p = POINT { x, y };
                let _ = ScreenToClient(h, &mut p);
                push(Ev::Wheel(me, (w.0 >> 16) as i16 as i32, p.x, p.y));
            }
            WM_SETCURSOR => {
                if let Ok(c) = LoadCursorW(None, if TEXT_CURSOR.get() { IDC_IBEAM } else { IDC_ARROW }) {
                    SetCursor(Some(c));
                }
                return LRESULT(1);
            }
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            WM_HOTKEY if (PALETTE_ID..0xc000).contains(&(w.0 as i32)) => {
                push(Ev::Palette(w.0 as i32));
                return LRESULT(0);
            }
            WM_KEYDOWN | WM_SYSKEYDOWN if w.0 == VK_RETURN.0 as usize && l.0 & (1 << 30) != 0 => return LRESULT(0),
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                push(Ev::Key(w.0 as u16));
                // Alt+F4 must reach nobody, F10 must not open a menu.
                if m == WM_KEYDOWN {
                    return LRESULT(0);
                }
            }
            WM_SYSCOMMAND | WM_CLOSE => return LRESULT(0),
            WM_CHAR => {
                let u = w.0 as u16;
                if (0xD800..0xDC00).contains(&u) {
                    HIGH.set(u);
                } else {
                    let pair = [HIGH.take(), u];
                    let s = if (0xDC00..0xE000).contains(&u) { &pair[..] } else { &pair[1..] };
                    if let Some(Ok(c)) = char::decode_utf16(s.iter().copied()).next() {
                        push(Ev::Char(c));
                    }
                }
            }
            WM_ACTIVATE => {
                let on = w.0 & 0xffff != WA_INACTIVE as usize;
                if on || !mount_deactivation(me, l.0, smooth_platform::wins::foreground()) {
                    push(Ev::Active(me, on));
                }
                // This is what gives the window the keyboard.
                return DefWindowProcW(h, m, w, l);
            }
            WM_CLIPBOARDUPDATE => push(Ev::Clipboard),
            WM_SETTINGCHANGE => push(Ev::Settings(w.0 as u32)),
            WM_DISPLAYCHANGE | WM_DPICHANGED => {
                crate::drop::stale();
                push(Ev::Display)
            }
            WM_POWERBROADCAST => match w.0 as u32 {
                PBT_APMRESUMEAUTOMATIC => push(Ev::Resumed),
                PBT_POWERSETTINGCHANGE => {
                    let s = &*(l.0 as *const POWERBROADCAST_SETTING);
                    if s.PowerSetting == windows::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE {
                        push(Ev::Visible(s.Data[0] != 0));
                    }
                }
                _ => push(Ev::Power),
            },
            WM_WTSSESSION_CHANGE => match w.0 as u32 {
                WTS_SESSION_LOCK => push(Ev::Visible(false)),
                WTS_SESSION_UNLOCK => push(Ev::Visible(true)),
                _ => {}
            },
            WM_QUERYENDSESSION => {
                push(Ev::Ending);
                return LRESULT(1);
            }
            WM_ENDSESSION if w.0 != 0 => smooth_platform::taskbar::give_back(std::time::Duration::from_secs(2)),
            WM_GETOBJECT => {
                if let Some(r) = crate::uia::answer(h, w, l) {
                    return r;
                }
                return DefWindowProcW(h, m, w, l);
            }
            // ABN_FULLSCREENAPP and friends: look at the windows again.
            STRIP => push(Ev::Shell(4, 0)),
            _ if m == shell && shell != 0 => push(Ev::Shell(w.0 as u32, l.0)),
            _ if m == explorer && explorer != 0 => push(Ev::Explorer),
            _ if m == call && call != 0 => push(Ev::Call(match w.0 {
                2 => Call::Quit,
                3 => Call::Setup,
                _ => Call::Show,
            })),
            _ => return DefWindowProcW(h, m, w, l),
        }
        LRESULT(0)
    }
}

pub const CLASS: PCWSTR = w!("SmoothShell");
const HOST: PCWSTR = w!("SmoothShellHost");

pub fn register() -> Result<()> {
    unsafe {
        let hi = GetModuleHandleW(None)?;
        IDS.set([RegisterWindowMessageW(w!("SHELLHOOK")), RegisterWindowMessageW(w!("TaskbarCreated")), call_message()]);
        for name in [CLASS, HOST] {
            let wc = WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: Some(proc), hInstance: hi.into(), lpszClassName: name, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() };
            if RegisterClassW(&wc) == 0 {
                let err = Error::from_thread();
                // Multiple desktop tests may share the process registration.
                #[cfg(test)]
                if err.code() == HRESULT::from_win32(windows::Win32::Foundation::ERROR_CLASS_ALREADY_EXISTS.0) {
                    continue;
                }
                return Err(err);
            }
        }
        Ok(())
    }
}

/// Instances with different data are different programs.
fn home() -> HSTRING {
    smooth_platform::util::data_dir().as_os_str().into()
}
/// The window that hears about the system. Never shown.
pub fn host() -> Result<isize> {
    unsafe {
        let hi = GetModuleHandleW(None)?;
        let h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, HOST, &home(), WS_POPUP, 0, 0, 0, 0, None, None, Some(hi.into()), None)?;
        let _ = RegisterShellHookWindow(h);
        let _ = RegisterPowerSettingNotification(h.into(), &windows::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE, DEVICE_NOTIFY_WINDOW_HANDLE);
        let _ = WTSRegisterSessionNotification(h, NOTIFY_FOR_THIS_SESSION);
        // Another instance may run without our rights, or with more.
        let _ = ChangeWindowMessageFilterEx(h, call_message(), MSGFLT_ALLOW, None);
        smooth_platform::clipboard::watch(id(h));
        Ok(id(h))
    }
}

/// A pair of windows covering one screen: one that shows things and lets every click through,
/// and one that is invisible and takes the clicks, but only where something is shown.
pub fn pair(x: i32, y: i32, w: i32, h: i32) -> Result<(isize, isize)> {
    unsafe {
        let hi = GetModuleHandleW(None)?;
        let common = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST;
        let show = CreateWindowExW(common | WS_EX_TRANSPARENT | WS_EX_LAYERED, CLASS, w!(""), WS_POPUP, x, y, w, h, None, None, Some(hi.into()), None)?;
        let _ = SetLayeredWindowAttributes(show, COLORREF(0), 255, LWA_ALPHA);
        let input = CreateWindowExW(common, CLASS, &HSTRING::from(smooth_core::APP), WS_POPUP, x, y, w, h, None, None, Some(hi.into()), None).inspect_err(|_| destroy(id(show)))?;
        SetWindowRgn(input, Some(CreateRectRgn(0, 0, 0, 0)), false);
        for h in [show, input] {
            let on = BOOL(1);
            use windows::Win32::Graphics::Dwm::*;
            let _ = DwmSetWindowAttribute(h, DWMWA_USE_HOSTBACKDROPBRUSH, &on as *const _ as _, 4);
            // Neither shows up in Win+Tab, and "show desktop" leaves them alone.
            let _ = DwmSetWindowAttribute(h, DWMWA_EXCLUDED_FROM_PEEK, &on as *const _ as _, 4);
        }
        Ok((id(show), id(input)))
    }
}
/// Rounded boxes (`left, top, right, bottom, radius`) in window pixels.
pub type RoundBox = (i32, i32, i32, i32, i32);

pub fn region(input: isize, boxes: &[RoundBox]) {
    region_except(input, boxes, &[]);
}

pub fn region_except(input: isize, boxes: &[RoundBox], holes: &[RoundBox]) {
    unsafe {
        let all = CreateRectRgn(0, 0, 0, 0);
        for (rects, mode) in [(boxes, RGN_OR), (holes, RGN_DIFF)] {
            for &(l, t, r, b, q) in rects {
                let one = CreateRoundRectRgn(l, t, r + 1, b + 1, q * 2, q * 2);
                CombineRgn(Some(all), Some(all), Some(one), mode);
                let _ = DeleteObject(one.into());
            }
        }
        if SetWindowRgn(hwnd(input), Some(all), false) == 0 {
            let _ = DeleteObject(all.into());
        }
    }
}
pub fn visible(h: isize, on: bool) {
    unsafe {
        let _ = ShowWindow(hwnd(h), if on { SW_SHOWNOACTIVATE } else { SW_HIDE });
    }
}
pub fn raise(h: isize) {
    unsafe {
        let _ = SetWindowPos(hwnd(h), Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
    }
}
/// Non-activating siblings, immediately above Explorer's desktop icon host.
/// The input window must follow the visible window into the lower band.
pub fn lower_pair(show: isize, input: isize) {
    unsafe {
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
        let (show, input) = (hwnd(show), hwnd(input));
        let _ = SetWindowPos(input, Some(HWND_BOTTOM), 0, 0, 0, 0, flags);
        let _ = SetWindowPos(show, Some(HWND_BOTTOM), 0, 0, 0, 0, flags);
        let mut current = GetTopWindow(None).ok();
        while let Some(h) = current {
            if FindWindowExW(Some(h), None, w!("SHELLDLL_DefView"), PCWSTR::null()).is_ok() {
                let mut name = [0u16; 64];
                let len = GetClassNameW(h, &mut name);
                if matches!(String::from_utf16_lossy(&name[..len as usize]).as_str(), "Progman" | "WorkerW") {
                    if let Ok(above) = GetWindow(h, GW_HWNDPREV) {
                        let _ = SetWindowPos(input, Some(above), 0, 0, 0, 0, flags);
                        let _ = SetWindowPos(show, Some(input), 0, 0, 0, 0, flags);
                    }
                    break;
                }
            }
            current = GetWindow(h, GW_HWNDNEXT).ok();
        }
    }
}
pub fn destroy(h: isize) {
    unsafe {
        let _ = DestroyWindow(hwnd(h));
    }
}
/// Make the thread that owns a window look at the list of events.
pub fn nudge(h: isize) {
    unsafe {
        let _ = PostMessageW(Some(hwnd(h)), WM_NULL, WPARAM(0), LPARAM(0));
    }
}
/// Does one of our windows hold the mouse?
pub fn captured() -> bool {
    unsafe { !GetCapture().is_invalid() }
}
pub fn capture(h: Option<isize>) {
    unsafe {
        match h {
            Some(h) => {
                SetCapture(hwnd(h));
            }
            None => {
                let _ = ReleaseCapture();
            }
        }
    }
}
/// Take the keyboard.
pub fn focus(h: isize) {
    unsafe {
        smooth_platform::util::earn_foreground();
        let _ = SetForegroundWindow(hwnd(h));
        let _ = SetFocus(Some(hwnd(h)));
    }
}
pub fn held(k: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(k.0 as i32) < 0 }
}
/// Tell the input method where the caret is, so its window opens next to it.
pub fn caret(h: isize, x: i32, y: i32, height: i32) {
    use windows::Win32::UI::Input::Ime::*;
    unsafe {
        let c = ImmGetContext(hwnd(h));
        if !c.is_invalid() {
            let p = POINT { x, y };
            let _ = ImmSetCompositionWindow(c, &COMPOSITIONFORM { dwStyle: CFS_POINT, ptCurrentPos: p, rcArea: Default::default() });
            let _ = ImmSetCandidateWindow(c, &CANDIDATEFORM { dwIndex: 0, dwStyle: CFS_EXCLUDE, ptCurrentPos: p, rcArea: RECT { left: x, top: y, right: x + 1, bottom: y + height } });
            let _ = ImmReleaseContext(hwnd(h), c);
        }
    }
}

/// The host is created before the compositor and the bar. Confirm startup
/// only after the shell has built its UI and is ready to process messages.
const READY: PCWSTR = w!("SLOY.Ready");

pub fn ready(host: isize) {
    unsafe {
        let _ = SetPropW(hwnd(host), READY, Some(HANDLE(hwnd(host).0)));
    }
}

pub fn there(expected: u32) -> bool {
    unsafe {
        let Ok(h) = FindWindowW(HOST, &home()) else { return false };
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        pid == expected && !GetPropW(h, READY).is_invalid()
    }
}
/// Send a request to the instance that is already running.
pub fn call(c: Call) -> Option<u32> {
    unsafe {
        let h = FindWindowW(HOST, &home()).ok()?;
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        PostMessageW(Some(h), call_message(), WPARAM(c as usize), LPARAM(0)).ok().map(|_| pid)
    }
}

use smooth_core::config::PaletteShortcut;
const PALETTE_ID: i32 = 0x150;
#[derive(Default)]
pub struct PaletteKey {
    requested: Option<PaletteShortcut>,
    pub active: Option<(i32, PaletteShortcut)>,
    pub error: Option<u32>,
    cleanup: Option<i32>,
    paused_failure: Option<(PaletteShortcut, Option<PaletteShortcut>, u32)>,
    sequence: i32,
}
impl PaletteKey {
    pub fn accepts(&self, id: i32) -> bool {
        self.requested.is_some() && self.active.is_some_and(|(current, _)| current == id)
    }
    /// Temporary suspension must not silently retry a refused replacement.
    pub fn update(&mut self, wanted: Option<PaletteShortcut>, available: bool, mut register: impl FnMut(i32, Option<PaletteShortcut>) -> std::result::Result<(), u32>) {
        if wanted.is_none() || self.paused_failure.is_some_and(|(key, _, _)| Some(key) != wanted) {
            self.paused_failure = None;
        }
        if !available {
            if let (Some(key), Some(error)) = (wanted, self.error) {
                if self.requested == wanted && self.cleanup.is_none() {
                    self.paused_failure = Some((key, self.active.map(|(_, k)| k), error));
                }
            }
            self.sync(None, register);
        } else if let Some((key, previous, error)) = self.paused_failure.take() {
            self.sync(previous, &mut register);
            self.requested = Some(key);
            self.error.get_or_insert(error);
        } else {
            self.sync(wanted, register);
        }
    }

    pub fn sync(&mut self, wanted: Option<PaletteShortcut>, mut register: impl FnMut(i32, Option<PaletteShortcut>) -> std::result::Result<(), u32>) {
        if self.requested != wanted || wanted.is_none() {
            self.error = None;
            self.requested = wanted;
        }
        if self.error.is_some() {
            return;
        }
        if let Some(id) = self.cleanup {
            self.error = register(id, None).err();
            if self.error.is_none() {
                self.cleanup = None;
            } else if wanted.is_some() {
                return;
            }
        }
        let Some(key) = wanted else {
            if let Some((id, _)) = self.active {
                match register(id, None) {
                    Ok(()) => self.active = None,
                    Err(e) => self.error = Some(e),
                }
            }
            return;
        };
        if self.active.is_some_and(|(_, key_now)| key_now == key) {
            return;
        }
        // Never reuse an ID while stale WM_HOTKEY messages could still be queued.
        let id = PALETTE_ID + self.sequence;
        if id >= 0xc000 {
            self.error = Some(8);
            return;
        }
        self.sequence += 1;
        if let Err(e) = register(id, Some(key)) {
            self.error = Some(e);
            return;
        }
        if let Some((old, _)) = self.active {
            if let Err(e) = register(old, None) {
                if register(id, None).is_err() {
                    self.cleanup = Some(id);
                }
                self.error = Some(e);
                return;
            }
        }
        self.active = Some((id, key));
    }
}
pub fn palette_key(host: isize, id: i32, take: Option<PaletteShortcut>) -> std::result::Result<(), u32> {
    unsafe {
        if let Some(key) = take {
            let mods = match key {
                PaletteShortcut::AltSpace => MOD_ALT,
                PaletteShortcut::CtrlShiftSpace => MOD_CONTROL | MOD_SHIFT,
            };
            RegisterHotKey(Some(hwnd(host)), id, mods | MOD_NOREPEAT, VK_SPACE.0 as u32)
        } else {
            UnregisterHotKey(Some(hwnd(host)), id)
        }
    }
    .map_err(|error| error.code().0 as u32 & 0xffff)
}
#[test]
fn palette_ui_hotkey_lifecycle_and_conflict() {
    let mut key = PaletteKey::default();
    let mut calls = vec![];
    for on in [false, true, true, false, true, false] {
        key.sync(on.then_some(PaletteShortcut::AltSpace), |_, take| {
            calls.push(take.is_some());
            Ok(())
        });
        assert_eq!(key.active.is_some(), on);
    }
    assert_eq!(calls, [true, false, true, false]);
    key.sync(Some(PaletteShortcut::AltSpace), |_, _| Err(1409));
    assert_eq!(key.error, Some(1409));
    key.sync(Some(PaletteShortcut::AltSpace), |_, _| panic!("retry must be explicit"));
    assert!(key.active.is_none());
}

#[test]
fn palette_shortcut_swap_and_rollback() {
    use PaletteShortcut::*;
    let mut k = PaletteKey::default();
    k.sync(Some(AltSpace), |_, _| Err(1409));
    assert_eq!(k.error, Some(1409));
    k.sync(Some(CtrlShiftSpace), |_, _| Err(1409));
    assert!(k.active.is_none());
    k.sync(Some(AltSpace), |_, _| Ok(()));
    let old = k.active.unwrap().0;
    k.sync(Some(CtrlShiftSpace), |id, on| {
        assert_ne!(id, old);
        assert!(on.is_some());
        Err(1409)
    });
    assert!(k.accepts(old));
    k.sync(Some(CtrlShiftSpace), |_, _| panic!());
    k.error = None;
    k.sync(Some(CtrlShiftSpace), |_, on| on.map_or(Err(5), |_| Ok(())));
    assert!(k.accepts(old) && k.cleanup.is_some());
    k.error = None;
    k.sync(Some(CtrlShiftSpace), |_, _| Ok(()));
    assert!(!k.accepts(old) && k.cleanup.is_none());
    k.sync(None, |_, _| Ok(()));
    assert!(k.active.is_none());
}

#[test]
fn embedding_filters_only_the_parents_synchronous_loss_with_unchanged_foreground() {
    let (parent, outside) = (18, 27);
    assert!(!mount_deactivation(parent, 0, outside));
    MOUNTING.set(Some((parent, outside)));
    assert!(mount_deactivation(parent, 0, outside));
    assert!(!mount_deactivation(parent, 0, 36));
    assert!(!mount_deactivation(parent, 36, outside));
    assert!(!mount_deactivation(36, 0, outside));
    MOUNTING.set(Some((parent, parent)));
    assert!(!mount_deactivation(parent, 0, parent));
    MOUNTING.set(None);
    assert!(!mount_deactivation(parent, 0, outside));
}

#[test]
fn palette_shortcut_conflict_survives_game() {
    use PaletteShortcut::*;
    let mut key = PaletteKey::default();
    key.update(Some(AltSpace), true, |_, _| Ok(()));
    let old = key.active.unwrap().0;
    key.update(Some(CtrlShiftSpace), true, |_, _| Err(1409));
    key.update(Some(CtrlShiftSpace), false, |id, k| {
        assert_eq!(id, old);
        assert!(k.is_none());
        Ok(())
    });
    key.update(Some(CtrlShiftSpace), true, |_, k| {
        assert_eq!(k, Some(AltSpace));
        Ok(())
    });
    assert_eq!(key.error, Some(1409));
    assert!(!key.accepts(old) && key.accepts(key.active.unwrap().0));
}
