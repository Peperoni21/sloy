//! The native client occupies the same slot as the Yandex WebView.
//! Only the portable process launched for this profile can be mounted.
use super::{App, Command, Tick, What};
use crate::{jobs::Msg, mods::package, overlay::Slot, surface, views, win};
use smooth_core::Rect;
use smooth_platform::util::{self, hwnd, id};
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::{fs::OpenOptionsExt, io::OwnedHandle, process::CommandExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command as Process, Stdio};
use std::time::{Duration, Instant};
use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::UI::WindowsAndMessaging::*;

// Official v0.19.0 x86_64-pc-windows-msvc release, also pinned in Stage-Mods.
const IMAGE: &str = "321aceef8561ee4c03fd963fb558995fca00b77988d41e775cc5cba6bfd65711";
const EXE: &str = "spotifast.exe";
const MARKER: &[u8] = b"spotifast-portable-v1\n";

fn check(path: &Path) -> io::Result<File> {
    package::regular(path, false).map_err(io::Error::other)?;
    let mut lock = OpenOptions::new().read(true).share_mode(1).open(path)?;
    if lock.metadata()?.len() != 42_224_744 {
        return Err(io::Error::other("Unexpected Spotifast size"));
    }
    let mut bytes = Vec::new();
    lock.read_to_end(&mut bytes)?;
    if util::sha256(&bytes) != IMAGE {
        return Err(io::Error::other("Spotifast build mismatch"));
    }
    Ok(lock)
}

// Keep all portable state out of the installation and release archive.
fn portable(source: &Path, root: &Path) -> io::Result<(PathBuf, File)> {
    let dir = root.join("Spotifast");
    std::fs::create_dir_all(&dir)?;
    package::regular(&dir, true).map_err(io::Error::other)?;
    let marker = dir.join("spotifast-portable.txt");
    if !marker.exists() {
        File::create_new(&marker)?.write_all(MARKER)?;
    }
    package::regular(&marker, false).map_err(io::Error::other)?;
    if std::fs::read(marker)? != MARKER {
        return Err(io::Error::other("Spotifast portable marker"));
    }
    let path = dir.join(EXE);
    if let Ok(lock) = check(&path) {
        return Ok((path, lock));
    }
    let original = source.join(EXE);
    let _source_lock = check(&original)?;
    let tmp = dir.join(format!("client-{}-{}.tmp", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos()));
    let mut out = File::create_new(&tmp)?;
    let result = io::copy(&mut File::open(original)?, &mut out);
    drop(out);
    if let Err(e) = result.and_then(|_| std::fs::rename(&tmp, &path)) {
        let _ = std::fs::remove_file(tmp);
        return Err(e);
    }
    let lock = check(&path)?;
    Ok((path, lock))
}

#[derive(Default)]
pub struct Host {
    pending: Option<Instant>,
    lifetime: std::sync::Arc<()>,
    client: Option<Client>,
}

pub struct Client {
    child: Child,
    _job: OwnedHandle,
    lock: File,
    path: PathBuf,
    window: isize,
    layout: Option<(isize, Rect, f32, Vec<win::RoundBox>)>,
}

fn owned(window: HWND, pid: u32) -> bool {
    let mut owner = 0;
    unsafe {
        GetWindowThreadProcessId(window, Some(&mut owner));
    }
    owner == pid
}

fn find_window(pid: u32) -> Option<isize> {
    unsafe extern "system" fn visit(w: HWND, arg: LPARAM) -> BOOL {
        let (pid, found) = &mut *(arg.0 as *mut (u32, Option<isize>));
        if owned(w, *pid) && GetWindow(w, GW_OWNER).is_err() {
            let mut r = RECT::default();
            let mut class = [0; 64];
            let n = GetClassNameW(w, &mut class) as usize;
            if String::from_utf16_lossy(&class[..n]) == "Window Class" && GetClientRect(w, &mut r).is_ok() && r.right > 300 && r.bottom > 200 {
                *found = Some(id(w));
                return BOOL(0);
            }
        }
        BOOL(1)
    }
    let mut query: (u32, Option<isize>) = (pid, None);
    unsafe {
        let _ = EnumWindows(Some(visit), LPARAM(std::ptr::addr_of_mut!(query) as isize));
    }
    query.1
}

// Catch the winit window before its first frame, while it is still hidden.
// Prevent a separate taskbar button or a focus switch during startup.
fn cloak(w: HWND, hidden: bool) {
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CLOAK};
    let value = BOOL::from(hidden);
    unsafe {
        let _ = DwmSetWindowAttribute(w, DWMWA_CLOAK, std::ptr::addr_of!(value).cast(), size_of::<BOOL>() as u32);
    }
}

impl Client {
    fn launch(source: PathBuf, root: PathBuf, lifetime: std::sync::Weak<()>) -> Option<Self> {
        let (path, lock) = portable(&source, &root).ok()?;
        lifetime.upgrade()?;
        let mut child = Process::new(&path).current_dir(path.parent()?).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(0x08000000).spawn().ok()?;
        let Ok(job) = crate::mods::process::supervise(&child) else {
            let _ = child.kill();
            return None;
        };
        let start = Instant::now();
        let mut prepared = None;
        while lifetime.strong_count() > 0 && start.elapsed() < Duration::from_secs(15) && child.try_wait().ok()?.is_none() {
            if let Some(window) = find_window(child.id()) {
                let w = hwnd(window);
                unsafe {
                    if prepared != Some(window) {
                        let style = GetWindowLongW(w, GWL_EXSTYLE) as u32;
                        let flags = WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
                        SetWindowLongW(w, GWL_EXSTYLE, ((style & !WS_EX_APPWINDOW.0) | flags.0) as i32);
                        cloak(w, true);
                        prepared = Some(window);
                    }
                    if !IsWindowVisible(w).as_bool() {
                        std::thread::sleep(Duration::from_millis(8));
                        continue;
                    }
                    let _ = ShowWindowAsync(w, SW_HIDE);
                }
                return Some(Self { child, _job: job, lock, path, window, layout: None });
            }
            std::thread::sleep(Duration::from_millis(12));
        }
        None
    }

    fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None)) && owned(hwnd(self.window), self.child.id())
    }

    fn mount(&mut self, parent: isize, area: Rect, scale: f32, holes: Vec<win::RoundBox>) -> bool {
        if !self.alive() {
            return false;
        }
        let w = hwnd(self.window);
        let placement = (parent, area, scale, holes);
        unsafe {
            let style = GetWindowLongW(w, GWL_STYLE) as u32;
            if self.layout.as_ref() == Some(&placement) && style & WS_CHILD.0 != 0 && GetParent(w).ok() == Some(hwnd(parent)) && IsWindowVisible(w).as_bool() {
                return true;
            }
            if style & WS_CHILD.0 == 0 {
                cloak(w, false);
                let ex = GetWindowLongW(w, GWL_EXSTYLE) as u32;
                SetWindowLongW(w, GWL_EXSTYLE, ((ex & !(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_APPWINDOW).0) | WS_EX_LAYERED.0) as i32);
                // The overlay has WS_EX_NOREDIRECTIONBITMAP. Give the
                // native child a separate surface or only the placeholder paints.
                if SetLayeredWindowAttributes(w, windows::Win32::Foundation::COLORREF(0), 255, LWA_ALPHA).is_err() {
                    return false;
                }
                let frame = WS_POPUP | WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_MAXIMIZE | WS_MINIMIZE;
                SetWindowLongW(w, GWL_STYLE, ((style & !frame.0) | WS_CHILD.0 | WS_CLIPSIBLINGS.0) as i32);
            }
            if GetParent(w).ok() != Some(hwnd(parent)) {
                // A top-level window has a null previous parent on success too.
                win::mount_child(w, parent);
                if GetParent(w).ok() != Some(hwnd(parent)) {
                    return false;
                }
            }
            let (width, height) = (area.w as i32, area.h as i32);
            win::region_except(self.window, &[(0, 0, width - 1, height - 1, (views::music::RADIUS * scale) as i32)], &placement.3);
            if SetWindowPos(w, Some(HWND_TOP), area.x as i32, area.y as i32, width, height, SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_SHOWWINDOW).is_err() {
                return false;
            }
        }
        self.layout = Some(placement);
        true
    }
}

impl Host {
    pub fn transferring_focus(&self, parent: isize) -> bool {
        let front = smooth_platform::wins::foreground();
        self.pending.is_some() || front == parent || self.pid().is_some_and(|pid| owned(hwnd(front), pid))
    }

    pub fn park(&mut self, host: isize) {
        if let Some(c) = self.client.as_mut() {
            if c.alive() && c.layout.take().is_some() {
                unsafe {
                    let _ = ShowWindow(hwnd(c.window), SW_HIDE);
                    let _ = SetParent(hwnd(c.window), Some(hwnd(host)));
                }
            }
        }
    }

    #[cfg(test)]
    pub fn test_window(&self) -> HWND {
        hwnd(self.client.as_ref().unwrap().window)
    }

    pub fn pid(&self) -> Option<u32> {
        self.client.as_ref().map(|c| c.child.id())
    }
}

impl App {
    pub fn stop_spotify(&mut self) {
        self.cancel(Tick::Spotify);
        self.spotify = Host::default();
    }

    pub(super) fn prepare_spotify(&mut self) {
        self.st.music_failed = false;
        if self.spotify.pending.is_some() || self.spotify.client.as_mut().is_some_and(Client::alive) {
            return;
        }
        self.spotify.client = None;
        let Some(m) = self.st.mods.find(package::SPOTIFY).filter(|m| m.active) else { return };
        let source = m.package.root.clone();
        let link = self.link.clone();
        let request = Instant::now();
        self.spotify.pending = Some(request);
        let lifetime = std::sync::Arc::downgrade(&self.spotify.lifetime);
        util::thread("spotifast-start", move || {
            link.send(Msg::Spotify(request, Client::launch(source, util::data_dir(), lifetime)));
        });
    }

    pub fn spotify_ready(&mut self, request: Instant, client: Option<Client>) {
        if self.spotify.pending != Some(request) || !self.st.mods.spotify() {
            return;
        }
        self.spotify.pending = None;
        self.st.music_failed = client.is_none();
        self.spotify.client = client;
        if !self.run.hands_off && self.panel() == Some(&What::Music) {
            let front = smooth_platform::wins::foreground();
            if let Some(screen) = self.screen(self.st.monitor) {
                if front == 0 || front == self.before() || front == screen.input || self.spotify.pid().is_some_and(|p| owned(hwnd(front), p)) {
                    win::focus(screen.input);
                } else {
                    self.close(false);
                }
            }
        }
        self.dirty |= views::topic::VIEW;
    }

    pub fn sync_spotify(&mut self) {
        if self.spotify.client.is_none() {
            if self.spotify.pending.is_some() && !self.shown.showing(&What::Music) && !self.panel().is_some_and(views::welcome::is_sign_in) {
                self.stop_spotify();
            }
            return;
        }
        let pin = self.shown.pin_for(&What::Music);
        let active = self.shown.panel.as_ref().filter(|p| p.what == What::Music || views::welcome::is_sign_in(&p.what)).or_else(|| pin.map(|p| &p.panel));
        let target = active.and_then(|p| {
            let screen = self.screen(p.monitor)?;
            let slot = if p.what == What::Music { pin.map_or_else(|| Slot::music(&self.st), |p| p.slot) } else { Slot::Sheet };
            let panel = screen.surface(slot).filter(|s| s.what == p.what)?;
            let bounds = if p.what == What::Music { views::music::body(panel.rect) } else { views::welcome::sign_in_area(panel.rect) };
            let area = surface::px(bounds, screen.scale);
            Some((screen.input_for(slot), area, screen.scale, screen.web_occlusion(slot, area), panel.glass.settles_at()))
        });
        let Some((parent, area, scale, holes, ready)) = target else {
            self.spotify.park(self.link_host());
            self.cancel(Tick::Spotify);
            return;
        };
        if !self.motion.reduced && Instant::now() < ready && self.spotify.client.as_ref().is_some_and(|c| c.layout.is_none()) {
            self.at(Tick::Spotify, ready);
            return;
        }
        if self.spotify.client.as_mut().unwrap().mount(parent, area, scale, holes) {
            self.later(Tick::Spotify, 1000);
        } else {
            self.stop_spotify();
            self.st.music_failed = true;
            self.dirty |= views::topic::VIEW;
        }
    }

    pub(super) fn spotify_command(&mut self, command: Command) {
        let args: &[&str] = match command {
            Command::Browser => {
                util::open("https://open.spotify.com/");
                return;
            }
            Command::Reload => {
                self.prepare_spotify();
                self.dirty |= views::topic::VIEW;
                return;
            }
            Command::Toggle => &["play-pause"],
            Command::Next => &["next"],
            Command::Previous => &["previous"],
            Command::Like => &["like"],
            Command::Louder => &["volume-up"],
            Command::Quieter => &["volume-down"],
            Command::Ahead => &["seek", "10"],
            Command::Rewind => &["seek", "-10"],
            _ => return,
        };
        let Some(c) = self.spotify.client.as_ref() else { return };
        let path = c.path.clone();
        let Ok(lock) = c.lock.try_clone() else { return };
        util::thread("spotifast-control", move || {
            let _lock = lock;
            let _ = Process::new(&path).current_dir(path.parent().unwrap()).args(args).creation_flags(0x08000000).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
        });
    }
}

#[test]
fn portable_rejects_missing_or_substituted_client() {
    let dir = std::env::temp_dir().join(format!("layers-spotifast-check-{}", std::process::id()));
    let bundled = dir.join("bundle");
    std::fs::create_dir_all(&bundled).unwrap();
    assert!(portable(&bundled, &dir).is_err());
    std::fs::write(bundled.join(EXE), b"invalid image").unwrap();
    assert!(portable(&bundled, &dir).is_err());
    assert!(!dir.join("Spotifast").join(EXE).exists());
    std::fs::remove_dir_all(dir).unwrap();
}
