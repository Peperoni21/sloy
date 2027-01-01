//! One WebView2 player, drawn inside the pill's moving composition tree.
//! While folded it can warm up in the hidden host, except during CS2.
mod extensions;
pub mod fold;
mod live;
pub mod reflection;
pub mod spotify;
use crate::app::{App, Tick};
use crate::state::{SetupStep, What};
use crate::{surface, views, win};
use smooth_core::{config::Island, Rect};
use smooth_platform::{util, wins::is_cs2};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};
use webview2_com::{
    AcceleratorKeyPressedEventHandler, CreateCoreWebView2ControllerCompletedHandler, CreateCoreWebView2EnvironmentCompletedHandler, IsDocumentPlayingAudioChangedEventHandler,
    Microsoft::Web::WebView2::Win32::*, NavigationCompletedEventHandler, NavigationStartingEventHandler, NewWindowRequestedEventHandler, ProcessFailedEventHandler,
};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*};
use windows::UI::Composition::Compositor;

#[path = "../../../mods/yandex-music/native/policy.rs"]
mod policy;
use policy::{allowed, WIDGET_SCRIPT};
const CS2_IDLE: Duration = Duration::from_secs(180);
const UNUSED_PRELOAD: Duration = Duration::from_secs(30);
const HOVER_WINDOW: Duration = Duration::from_millis(200);
const HOVER_STEP_MS: u64 = 40;

#[derive(Default)]
struct GameIdle(Cell<Option<(u32, Instant)>>);

impl GameIdle {
    fn reset(&self) {
        self.0.set(None);
    }

    fn due(&self, now: Instant, game: Option<u32>, paused: bool) -> bool {
        let Some(pid) = game.filter(|_| paused) else {
            self.reset();
            return false;
        };
        match self.0.get() {
            Some((previous, since)) if pid == previous => now.saturating_duration_since(since) >= CS2_IDLE,
            _ => {
                self.0.set(Some((pid, now)));
                false
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    Loading,
    Ready,
    Failed,
}

#[derive(Clone, Copy)]
pub enum Command {
    Back,
    Forward,
    Reload,
    Browser,
    Previous,
    Toggle,
    Next,
    Like,
    Louder,
    Quieter,
    Rewind,
    Ahead,
}

impl App {
    // Reuse Smooth's window list and existing foreground check. No extra poller
    // or WebView calls during normal desktop use. Minimized games count too.
    pub fn check_music_idle(&mut self) {
        if self.music.0.is_none() {
            return;
        }
        let game = self.st.wins.iter().find(|w| is_cs2(&w.exe)).map(|w| w.pid);
        if game.is_some() && self.waiting(Tick::MusicCool) {
            self.hover_music(false);
        }
        let open = self.shown.showing(&What::Music) || self.panel().is_some_and(views::welcome::is_sign_in);
        // A silent segment may not set IsDocumentPlayingAudio.
        let playing = self.st.track.as_ref().is_some_and(|t| t.playing && std::path::Path::new(&t.app).file_name().is_some_and(|name| name.eq_ignore_ascii_case("msedgewebview2.exe")));
        self.music.release_if_idle(Instant::now(), game, open || playing, |pid| util::process_path(pid).is_some_and(|path| is_cs2(&path)));
    }

    pub fn prepare_music(&mut self) {
        if !self.st.mods.music() {
            return;
        }
        if self.st.mods.spotify() {
            self.prepare_spotify();
            return;
        }
        self.cancel(Tick::MusicPrime);
        self.cancel(Tick::MusicHover);
        self.cancel(Tick::MusicCool);
        if let Some(p) = &self.music.0 {
            // Transfer a running controller without suspending it between the
            // pointer-down and the first frame of the reveal.
            p.hover.take();
            p.end_prime(p.phase.get() == Phase::Ready);
        }
        self.st.music_failed = self.music.begin(self.link_host(), policy::home(), Some(self.gfx.compositor.clone())).is_err();
        if let Some(p) = &self.music.0 {
            p.unopened_until.set(None);
        }
        self.st.music_preview = self.music.0.as_ref().and_then(|p| p.last_frame.borrow().as_ref().map(Rc::downgrade)).unwrap_or_default();
        self.cancel(Tick::Music);
    }

    pub fn hover_music(&mut self, over: bool) {
        let delay = self.st.cfg.general.resource_mode.preload_ms();
        if !over || delay.is_none() || matches!(self.panel(), Some(What::Welcome(_))) || !self.st.mods.music() || !self.st.mods.music_option("preload") {
            self.cancel(Tick::MusicHover);
            self.cancel(Tick::MusicPrime);
            self.cancel(Tick::MusicCool);
            if let Some(p) = &self.music.0 {
                p.stop_hover();
                p.end_prime(false);
            }
            return;
        }
        if self.music.0.is_none() || self.st.cfg.general.resource_mode == smooth_core::config::ResourceMode::Balanced {
            // Crossing the taskbar briefly should not launch or wake a browser.
            if let Some(ms) = delay {
                self.later(Tick::MusicPrime, ms);
            }
        } else {
            self.prime_music();
        }
    }

    pub fn prime_music(&mut self) {
        if self.st.cfg.general.resource_mode.preload_ms().is_none() || !self.st.mods.music() || !self.st.mods.music_option("preload") {
            return;
        }
        let Some((win, crate::overlay::Slot::Bar(Island::Pill), _)) = self.hover else { return };
        if self.music_fold.is_some() || self.shown.showing(&What::Music) || matches!(self.panel(), Some(What::Welcome(_))) || self.st.wins.iter().any(|w| is_cs2(&w.exe)) {
            return;
        }
        let Some(screen) = self.screens.iter().find(|s| s.input == win) else { return };
        if !self.st.pill_star(screen.m.id) || !screen.surface(crate::overlay::Slot::Bar(Island::Pill)).is_some_and(|s| s.what == What::Island(Island::Pill)) {
            return;
        }
        let (w, h) = views::music::size(&self.st, &self.gfx.shared, screen.ctx);
        let body = surface::px(views::music::body(smooth_core::rect(0., 0., w, h)), screen.scale);
        // Do not call begin for a parked player: that would reset CS2 idle.
        if self.music.0.is_none() && self.music.begin(self.link_host(), policy::home(), Some(self.gfx.compositor.clone())).is_err() {
            return;
        }
        let Some(p) = &self.music.0 else { return };
        if p.placed.get().is_some() || p.phase.get() == Phase::Failed {
            return;
        }
        let zoom = unsafe { (body.w as f64 * 96.0 / GetDpiForWindow(util::hwnd(win)).max(96) as f64 / 1080.).clamp(0.42, 1.) };
        p.prime.set(Some((body, zoom)));
        if p.unopened_until.get().is_some() {
            p.unopened_until.set(Some(Instant::now() + UNUSED_PRELOAD));
        }
        if let Some(c) = p.controller() {
            let _ = p.wake(&c);
        }
        self.later(Tick::MusicCool, 8000);
        if self.motion.reduced || !self.st.look.transparency || self.st.material() == smooth_core::config::Glass::Solid {
            return;
        }
        let Some(p) = &self.music.0 else { return };
        if !p.can_sample_parked() {
            return;
        }
        let Some(web) = fold::music_source(p) else { return };
        if p.start_hover(&web, reflection::WAVE).is_ok() {
            self.later(Tick::MusicHover, HOVER_STEP_MS);
        }
    }

    pub fn sample_parked_music(&mut self) {
        let Some(p) = &self.music.0 else { return };
        let Some(start) = p.hover.get() else { return };
        if p.can_sample_parked() && start.elapsed() < HOVER_WINDOW {
            if let Some(web) = fold::music_source(p) {
                if p.read_hover(&web, reflection::WAVE, self.st.pal.dark).is_ok() {
                    self.after(Tick::MusicHover, HOVER_STEP_MS);
                    return;
                }
            }
        }
        p.stop_hover();
    }

    pub fn music_command(&mut self, command: Command) {
        if self.st.mods.spotify() {
            self.spotify_command(command);
            return;
        }
        if self.st.music_failed {
            self.prepare_music();
            self.dirty |= views::topic::VIEW;
        } else if let Some(p) = &self.music.0 {
            if p.navigate(command).is_err() {
                p.status(Phase::Failed);
            }
        }
    }

    pub fn sync_music(&mut self) {
        if self.st.mods.spotify() {
            self.sync_spotify();
            return;
        }
        if self.music_fold.is_some() {
            return;
        }
        let pinned = self.shown.pin_for(&What::Music);
        let active = self.shown.panel.as_ref().filter(|p| p.what == What::Music || views::welcome::is_sign_in(&p.what)).or_else(|| pinned.map(|pin| &pin.panel));
        let target = active.and_then(|p| {
            use crate::overlay::Slot;
            let (slot, bounds): (_, fn(Rect) -> Rect) = match p.what {
                What::Music => (pinned.map_or_else(|| Slot::music(&self.st), |pin| pin.slot), views::music::body),
                What::Welcome(SetupStep::SignIn) => (Slot::Sheet, views::welcome::sign_in_area),
                _ => return None,
            };
            let screen = self.screen(p.monitor)?;
            let panel = screen.surface(slot).filter(|s| s.what == p.what)?;
            let r = bounds(panel.rect);
            let body = surface::px(r, screen.scale);
            let origin = surface::px(panel.rect, screen.scale);
            let host = panel.page.music_host.clone()?;
            Some((screen, slot, body, panel.glass.settles_at(), host, body.offset(-origin.x, -origin.y)))
        });
        let Some((screen, slot, area, ready_at, host, local)) = target else {
            self.cancel(Tick::Music);
            self.cancel(Tick::MusicLight);
            self.music.hide();
            return;
        };
        let (parent, scale) = (screen.input_for(slot), screen.scale);
        let Some(p) = &self.music.0 else { return };
        p.detachable.set(active.is_some_and(|panel| panel.what == What::Music));
        if p.phase.get() == Phase::Ready {
            if p.placed.get().is_some_and(|(input, _, _)| input != parent) {
                self.music.hide();
            }
            // The live visual moves with the glass from the first paint.
            // Keep the rectangular input window away until the motion ends.
            if let Some(live) = p.live.get() {
                if live.mount(&host, local, views::music::RADIUS * scale).is_err() {
                    p.status(Phase::Failed);
                    return;
                }
            }
            if !self.motion.reduced && Instant::now() < ready_at && !p.visible.get() {
                if p.place(parent, area, scale).is_err() {
                    p.status(Phase::Failed);
                } else {
                    self.at(Tick::Music, ready_at);
                    if !self.waiting(Tick::MusicLight) {
                        self.sample_music_light();
                    }
                }
                return;
            }
            if p.present_in(screen, slot, area).is_err() {
                p.status(Phase::Failed);
            } else if !self.waiting(Tick::MusicLight) {
                self.sample_music_light();
            }
        } else {
            self.music.hide();
        }
    }

    pub fn sample_music_light(&mut self) {
        let Some(p) = &self.music.0 else { return };
        let Some((parent, _, _)) = p.placed.get() else { return };
        if p.phase.get() != Phase::Ready || !self.shown.showing(&What::Music) || !p.detachable.get() {
            return;
        }
        let Some(screen) = self.screens.iter().find(|s| s.owns_input(parent)) else { return };
        let slot = self.shown.pin_for(&What::Music).map_or_else(|| crate::overlay::Slot::music(&self.st), |pin| pin.slot);
        let Some(light) = screen.surface(slot).and_then(|s| s.page.reflection.as_ref()) else { return };
        let Some(web) = p.controller().and_then(|c| unsafe { c.CoreWebView2().ok() }) else { return };
        let delay = light.sample(&web).unwrap_or(800);
        self.after(Tick::MusicLight, delay);
    }

    pub fn music_changed(&mut self) {
        if !self.st.mods.enabled(crate::mods::package::MUSIC) {
            return;
        }
        self.st.music_failed = self.music.0.as_ref().is_none_or(|p| p.phase.get() == Phase::Failed);
        if self.shown.showing(&What::Music) || self.panel().is_some_and(views::welcome::is_sign_in) {
            self.dirty |= views::topic::VIEW;
        }
    }
}

#[derive(Default)]
pub struct Music(Option<Rc<Player>>);

struct Player {
    extension: std::cell::OnceCell<extensions::Source>,
    live: std::cell::OnceCell<live::Live>,
    idle: GameIdle,
    /// Only speculative loads can expire. An explicit open clears this permanently.
    unopened_until: Cell<Option<Instant>>,
    hwnd: HWND,
    host: HWND,
    phase: Cell<Phase>,
    view: RefCell<Option<ICoreWebView2Controller>>,
    placed: Cell<Option<(isize, Rect, f32)>>,
    occlusion: RefCell<Vec<win::RoundBox>>,
    visible: Cell<bool>,
    detachable: Cell<bool>,
    hover: Cell<Option<Instant>>,
    prime: Cell<Option<(Rect, f64)>>,
    last_frame: RefCell<Option<Rc<fold::Still>>>,
}

impl Music {
    #[cfg(test)]
    pub(crate) fn test_has_web(&self) -> bool {
        self.0.is_some()
    }
    fn release_if_idle(&mut self, now: Instant, game: Option<u32>, busy: bool, still_running: impl FnOnce(u32) -> bool) {
        let Some(p) = &self.0 else { return };
        if game.is_none() && !busy && p.prime.get().is_none() && p.placed.get().is_none() && p.unopened_until.get().is_some_and(|t| now >= t) && p.paused() {
            self.0 = None;
            return;
        }
        let paused = game.is_some() && !busy && p.placed.get().is_none() && p.paused();
        if p.idle.due(now, game, paused) {
            // The window list may lag process exit. Recheck before closing the
            // only controller. Drop does not delete the user's WebView profile.
            if game.is_some_and(still_running) {
                self.0 = None;
            } else {
                p.idle.reset();
            }
        }
    }

    fn begin(&mut self, host: isize, url: &'static str, compositor: Option<Compositor>) -> Result<()> {
        if let Some(p) = self.0.as_ref().filter(|p| p.phase.get() != Phase::Failed) {
            p.idle.reset();
            return Ok(());
        }
        self.0 = None;
        let p = Player::create(util::hwnd(host))?;
        p.start(url, compositor)?;
        self.0 = Some(p);
        Ok(())
    }

    pub fn hide(&self) {
        let Some(p) = &self.0 else { return };
        if let Some(live) = p.live.get() {
            live.unmount();
        }
        if p.placed.take().is_none() {
            return;
        }
        p.visible.set(false);
        unsafe {
            let _ = ShowWindow(p.hwnd, SW_HIDE);
            if let Some(c) = p.controller() {
                let _ = p.visibility(&c, false);
            }
            // The input window can be destroyed on a display change.
            if SetParent(p.hwnd, Some(p.host)).is_err() {
                p.status(Phase::Failed);
            }
        }
    }
}

impl Player {
    fn create(host: HWND) -> Result<Rc<Self>> {
        // This is a clipping container *inside* the existing bar. It has no
        // desktop position, title bar, activation policy or independent life.
        let hwnd = unsafe { CreateWindowExW(WS_EX_NOPARENTNOTIFY, w!("STATIC"), w!(""), WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS, 0, 0, 1, 1, Some(host), None, None, None)? };
        let player = Rc::new(Self {
            extension: std::cell::OnceCell::new(),
            live: std::cell::OnceCell::new(),
            hwnd,
            host,
            idle: GameIdle::default(),
            unopened_until: Cell::new(Some(Instant::now() + UNUSED_PRELOAD)),
            phase: Cell::new(Phase::Loading),
            view: RefCell::new(None),
            placed: Cell::new(None),
            occlusion: RefCell::default(),
            visible: Cell::new(false),
            detachable: Cell::new(false),
            hover: Cell::new(None),
            prime: Cell::new(None),
            last_frame: RefCell::default(),
        });
        live::watch(&player)?;
        Ok(player)
    }

    // Keep playback, sign-in and the document alive. Older runtimes can
    // still hide the controller even if they lack the memory hint.
    fn visibility(&self, c: &ICoreWebView2Controller, visible: bool) -> Result<()> {
        unsafe {
            c.SetIsVisible(visible)?;
            if self.extension.get().is_none() {
                if let Ok(web) = c.CoreWebView2().and_then(|w| w.cast::<ICoreWebView2_19>()) {
                    let level = if visible { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL } else { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW };
                    let _ = web.SetMemoryUsageTargetLevel(level);
                }
            }
        }
        Ok(())
    }

    fn wake(&self, c: &ICoreWebView2Controller) -> Result<()> {
        let Some((r, zoom)) = self.prime.get() else { return Ok(()) };
        unsafe {
            c.SetBoundsAndZoomFactor(RECT { right: r.w as i32, bottom: r.h as i32, ..Default::default() }, zoom)?;
            self.visibility(c, true)
        }
    }

    fn end_prime(&self, opening: bool) {
        if self.prime.take().is_some() && !opening && self.placed.get().is_none() {
            if let Some(c) = self.controller() {
                let _ = self.visibility(&c, false);
            }
        }
    }

    fn can_sample_parked(&self) -> bool {
        self.phase.get() == Phase::Ready && self.placed.get().is_none() && !self.visible.get() && self.last_frame.borrow().is_some()
    }

    // Let the canvas draw under the hidden host. Neither the child window nor
    // its parent is shown, moved, focused or attached to the bar here.
    fn start_hover(&self, web: &ICoreWebView2, script: &str) -> Result<()> {
        let controller = self.controller().ok_or_else(|| Error::from(E_FAIL))?;
        unsafe {
            self.visibility(&controller, true)?;
            self.hover.set(Some(Instant::now()));
            let call = web.ExecuteScript(&HSTRING::from(script), None);
            if call.is_err() {
                self.stop_hover();
            }
            call
        }
    }

    fn read_hover(self: &Rc<Self>, web: &ICoreWebView2, script: &str, dark: bool) -> Result<()> {
        let Some(start) = self.hover.get() else { return Ok(()) };
        let weak = Rc::downgrade(self);
        let done = webview2_com::ExecuteScriptCompletedHandler::create(Box::new(move |result, json| {
            let Some(p) = weak.upgrade() else { return Ok(()) };
            if p.hover.get() != Some(start) || start.elapsed() > HOVER_WINDOW || !p.can_sample_parked() {
                return Ok(());
            }
            if let Some(palette) = result.ok().and_then(|_| reflection::hover_palette(&json, dark)) {
                if let Some(still) = p.last_frame.borrow_mut().as_mut() {
                    *still = Rc::new(fold::Still { image: still.image.clone(), palette });
                }
                p.stop_hover();
            }
            Ok(())
        }));
        unsafe { web.ExecuteScript(&HSTRING::from(script), &done) }
    }

    fn stop_hover(&self) {
        if self.hover.take().is_some() && self.placed.get().is_none() && self.prime.get().is_none() {
            if let Some(c) = self.controller() {
                let _ = self.visibility(&c, false);
            }
        }
    }

    fn paused(&self) -> bool {
        let Some(c) = self.controller() else { return self.phase.get() == Phase::Failed };
        // Unknown audio state must never close a potentially active player.
        unsafe {
            let Ok(web) = c.CoreWebView2().and_then(|w| w.cast::<ICoreWebView2_8>()) else { return false };
            let mut active = BOOL::default();
            web.IsDocumentPlayingAudio(&mut active).is_ok() && !active.as_bool()
        }
    }

    fn controller(&self) -> Option<ICoreWebView2Controller> {
        self.view.borrow().clone()
    }

    fn place(&self, parent: isize, area: Rect, scale: f32) -> Result<()> {
        let next = Some((parent, area, scale));
        if self.placed.get() == next {
            return Ok(());
        }
        let c = self.controller().ok_or_else(|| Error::from(E_FAIL))?;
        let (w, h) = (area.w as i32, area.h as i32);
        unsafe {
            if self.placed.get().map(|p| p.0) != Some(parent) {
                SetParent(self.hwnd, Some(util::hwnd(parent)))?;
            }
            self.placed.set(next);
            self.unopened_until.set(None);
            SetWindowPos(self.hwnd, Some(HWND_TOP), area.x as i32, area.y as i32, w, h, SWP_NOACTIVATE)?;
            self.occlusion.borrow_mut().clear();
            self.clip(area, scale, &[]);
            let dip = area.w as f64 * 96.0 / GetDpiForWindow(self.hwnd).max(96) as f64;
            c.NotifyParentWindowPositionChanged()?;
            c.SetBoundsAndZoomFactor(RECT { right: w, bottom: h, ..Default::default() }, if self.extension.get().is_some() { 1.0 } else { (dip / 1080.0).clamp(0.42, 1.0) })?;
            self.visibility(&c, true)?;
        }
        Ok(())
    }

    fn clip(&self, area: Rect, scale: f32, holes: &[win::RoundBox]) {
        let radius = if self.extension.get().is_some() { views::extensions::WEB_RADIUS } else { views::music::RADIUS };
        let bounds = (0, 0, area.w as i32 - 1, area.h as i32 - 1, (radius * scale).round() as i32);
        win::region_except(util::id(self.hwnd), &[bounds], holes);
    }

    fn present_in(&self, screen: &crate::overlay::Overlay, slot: crate::overlay::Slot, area: Rect) -> Result<()> {
        self.present(screen.input_for(slot), area, screen.scale)?;
        let holes = screen.web_occlusion(slot, area);
        if holes != *self.occlusion.borrow() {
            self.clip(area, screen.scale, &holes);
            self.occlusion.replace(holes);
        }
        Ok(())
    }

    fn present(&self, parent: isize, area: Rect, scale: f32) -> Result<()> {
        self.place(parent, area, scale)?;
        if self.visible.replace(true) {
            return Ok(());
        }
        self.last_frame.take();
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            if GetForegroundWindow() == util::hwnd(parent) {
                if let Some(c) = self.controller() {
                    let _ = c.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
                }
            }
        }
        Ok(())
    }

    fn status(&self, phase: Phase) {
        if self.phase.replace(phase) != phase {
            if let Some(ext) = self.extension.get() {
                win::push(win::Ev::ModWeb(ext.generation, None));
            } else {
                win::push(win::Ev::MusicChanged);
            }
        }
    }

    fn navigate(&self, command: Command) -> Result<()> {
        let Some(c) = self.controller() else { return Ok(()) };
        unsafe {
            let web = c.CoreWebView2()?;
            let mut can = BOOL::default();
            match command {
                Command::Back => {
                    web.CanGoBack(&mut can)?;
                    if can.as_bool() {
                        web.GoBack()?;
                    }
                }
                Command::Forward => {
                    web.CanGoForward(&mut can)?;
                    if can.as_bool() {
                        web.GoForward()?;
                    }
                }
                Command::Reload => web.Reload()?,
                _ => return Ok(()),
            }
        }
        Ok(())
    }

    fn start(self: &Rc<Self>, url: &'static str, compositor: Option<Compositor>) -> Result<()> {
        let profile = self.extension.get().map_or_else(|| util::data_dir().join("YandexMusic"), |s| s.profile.clone());
        std::fs::create_dir_all(&profile)?;
        let weak = Rc::downgrade(self);
        let done = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |result, env| {
            let Some(p) = weak.upgrade() else { return Ok(()) };
            let init = result.and_then(|_| env.ok_or_else(|| Error::from(E_FAIL))).and_then(|env| p.attach(&env, url, compositor));
            if init.is_err() {
                p.status(Phase::Failed);
            }
            Ok(())
        }));
        unsafe { CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &HSTRING::from(profile.as_os_str()), None, &done) }
    }

    fn attach(self: &Rc<Self>, env: &ICoreWebView2Environment, url: &'static str, compositor: Option<Compositor>) -> Result<()> {
        if let (Some(compositor), Ok(env3)) = (compositor, env.cast::<ICoreWebView2Environment3>()) {
            let fallback = env.clone();
            let weak = Rc::downgrade(self);
            let done = webview2_com::CreateCoreWebView2CompositionControllerCompletedHandler::create(Box::new(move |result, controller| {
                let Some(p) = weak.upgrade() else { return Ok(()) };
                let live = result.and_then(|_| controller.ok_or_else(|| Error::from(E_FAIL))).and_then(|web| {
                    let c = web.cast::<ICoreWebView2Controller>()?;
                    match live::Live::new(&compositor, web) {
                        Ok(layer) => {
                            let _ = p.live.set(layer);
                            Ok(c)
                        }
                        Err(e) => {
                            let _ = unsafe { c.Close() };
                            Err(e)
                        }
                    }
                });
                let init = match live {
                    Ok(c) => {
                        *p.view.borrow_mut() = Some(c.clone());
                        p.configure(&c, url)
                    }
                    Err(_) => p.attach_window(&fallback, url),
                };
                if init.is_err() {
                    p.status(Phase::Failed);
                }
                Ok(())
            }));
            if unsafe { env3.CreateCoreWebView2CompositionController(self.hwnd, &done) }.is_ok() {
                return Ok(());
            }
        }
        self.attach_window(env, url)
    }

    fn attach_window(self: &Rc<Self>, env: &ICoreWebView2Environment, url: &'static str) -> Result<()> {
        let weak = Rc::downgrade(self);
        let done = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |result, controller| {
            let Some(p) = weak.upgrade() else { return Ok(()) };
            let init = result.and_then(|_| controller.ok_or_else(|| Error::from(E_FAIL))).and_then(|c| {
                *p.view.borrow_mut() = Some(c.clone());
                p.configure(&c, url)
            });
            if init.is_err() {
                p.status(Phase::Failed);
            }
            Ok(())
        }));
        unsafe { env.CreateCoreWebView2Controller(self.hwnd, &done) }
    }

    fn configure(self: &Rc<Self>, c: &ICoreWebView2Controller, url: &'static str) -> Result<()> {
        unsafe {
            let web = c.CoreWebView2()?;
            let settings = web.Settings()?;
            settings.SetIsWebMessageEnabled(false)?;
            settings.SetAreHostObjectsAllowed(false)?;
            settings.SetIsStatusBarEnabled(false)?;
            if let Some(src) = self.extension.get() {
                return src.configure(&web, c, self);
            }
            if let Ok(c2) = c.cast::<ICoreWebView2Controller2>() {
                let _ = c2.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR { A: 255, R: 18, G: 18, B: 18 });
            }
            // Events belong to this controller. Weak captures allow teardown even
            // when the user quits the shell in the middle of initialization.
            let mut token = 0;
            // Even a short play/pause between two shell checks restarts the delay.
            if let Ok(audio) = web.cast::<ICoreWebView2_8>() {
                let weak = Rc::downgrade(self);
                let _ = audio.add_IsDocumentPlayingAudioChanged(
                    &IsDocumentPlayingAudioChangedEventHandler::create(Box::new(move |_, _| {
                        if let Some(p) = weak.upgrade() {
                            p.idle.reset();
                        }
                        Ok(())
                    })),
                    &mut token,
                );
            }
            let latest = Rc::new(Cell::new(0));
            let started = latest.clone();
            let weak = Rc::downgrade(self);
            web.add_NavigationStarting(
                &NavigationStartingEventHandler::create(Box::new(move |_, arg| {
                    if let Some(a) = arg {
                        let mut id = 0;
                        a.NavigationId(&mut id)?;
                        started.set(id);
                        let mut uri = PWSTR::null();
                        a.Uri(&mut uri)?;
                        let uri = util::take(uri);
                        if let Some(p) = weak.upgrade() {
                            p.stop_hover();
                            p.last_frame.take();
                        }
                        if !allowed(&uri) {
                            a.SetCancel(true)?;
                            // A cancelled first navigation may never fire NavigationCompleted.
                            if let Some(p) = weak.upgrade().filter(|p| p.phase.get() == Phase::Loading) {
                                p.status(Phase::Failed);
                            }
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            web.add_NewWindowRequested(
                &NewWindowRequestedEventHandler::create(Box::new(|web, arg| {
                    if let Some(a) = arg {
                        a.SetHandled(true)?;
                        let mut uri = PWSTR::null();
                        a.Uri(&mut uri)?;
                        let uri = util::take(uri);
                        // A link requesting a new tab stays in the expanded pill.
                        // Do not let an empty popup replace a playing document.
                        if let Some(web) = web.filter(|_| uri != "about:blank" && allowed(&uri)) {
                            web.Navigate(&HSTRING::from(uri))?;
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            let weak = Rc::downgrade(self);
            web.add_NavigationCompleted(
                &NavigationCompletedEventHandler::create(Box::new(move |web, arg| {
                    if let (Some(p), Some(a)) = (weak.upgrade(), arg) {
                        // A superseded navigation can finish after its replacement starts.
                        let mut id = 0;
                        a.NavigationId(&mut id)?;
                        if id != latest.get() {
                            return Ok(());
                        }
                        let mut success = BOOL::default();
                        a.IsSuccess(&mut success)?;
                        let mut status = COREWEBVIEW2_WEB_ERROR_STATUS_UNKNOWN;
                        a.WebErrorStatus(&mut status)?;
                        if success.as_bool() {
                            if let Some(web) = web {
                                let mut uri = PWSTR::null();
                                if web.Source(&mut uri).is_ok() && reflection::on_music(&util::take(uri)) {
                                    let _ = web.ExecuteScript(&HSTRING::from(WIDGET_SCRIPT), None);
                                }
                            }
                            p.status(Phase::Ready);
                        } else if p.phase.get() == Phase::Loading || status != COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED {
                            p.status(Phase::Failed);
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            let weak = Rc::downgrade(self);
            web.add_ProcessFailed(
                &ProcessFailedEventHandler::create(Box::new(move |_, arg| {
                    if let (Some(p), Some(a)) = (weak.upgrade(), arg) {
                        let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED;
                        a.ProcessFailedKind(&mut kind)?;
                        if matches!(kind, COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED | COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED) {
                            p.status(Phase::Failed);
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            let weak = Rc::downgrade(self);
            c.add_AcceleratorKeyPressed(
                &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, arg| {
                    if let (Some(_), Some(a)) = (weak.upgrade(), arg) {
                        let mut key = 0;
                        let mut kind = COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN;
                        a.VirtualKey(&mut key)?;
                        a.KeyEventKind(&mut kind)?;
                        if key == 27 && kind == COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN {
                            a.SetHandled(true)?;
                            win::push(win::Ev::HideMusic);
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            c.SetIsVisible(false)?;
            self.wake(c)?;
            web.Navigate(&HSTRING::from(url))
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        live::forget(self.hwnd);
        self.live.take();
        unsafe {
            if let Some(c) = self.view.take() {
                let _ = c.Close();
            }
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "isolated, offline WebView2 memory probe"]
    fn resource_parked_webview_keeps_document_and_releases_caches() -> Result<()> {
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
        use windows::Win32::System::ProcessStatus::*;
        use windows::Win32::System::Threading::*;
        assert!(util::home_override().is_some() && !util::data_dir().exists());
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
            win::register()?;
            let host = win::host()?;
            let (show, input) = win::pair(-20000, -20000, 640, 480)?;
            let mut music = Music::default();
            music.begin(host, "about:blank", None)?;
            let player = music.0.as_ref().unwrap();
            let deadline = Instant::now() + Duration::from_secs(30);
            let pump = |ms| {
                let end = Instant::now() + Duration::from_millis(ms);
                while Instant::now() < end {
                    let mut msg = MSG::default();
                    while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                    assert!(Instant::now() < deadline, "WebView2 timed out");
                    std::thread::sleep(Duration::from_millis(10));
                }
            };
            while player.phase.get() == Phase::Loading {
                pump(20);
            }
            assert_eq!(player.phase.get(), Phase::Ready);
            let now = Instant::now();
            let report = |web: &ICoreWebView2, stage: &str| -> Result<Vec<u32>> {
                let processes = web.cast::<ICoreWebView2_2>()?.Environment()?.cast::<ICoreWebView2Environment8>()?.GetProcessInfos()?;
                let (mut count, mut private, mut resident) = (0, 0, 0);
                let mut pids = Vec::new();
                processes.Count(&mut count)?;
                for i in 0..count {
                    let mut pid = 0;
                    processes.GetValueAtIndex(i)?.ProcessId(&mut pid)?;
                    pids.push(pid as u32);
                    let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid as u32)?;
                    let mut c = PROCESS_MEMORY_COUNTERS_EX::default();
                    let result = GetProcessMemoryInfo(h, &mut c as *mut _ as _, size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32);
                    CloseHandle(h)?;
                    result?;
                    private += c.PrivateUsage;
                    resident += c.WorkingSetSize;
                }
                eprintln!("WebView2 {stage} processes={count} private={:.1} MiB summed WS={:.1} MiB", private as f64 / 1048576., resident as f64 / 1048576.);
                Ok(pids)
            };
            pump(1000);
            let pids = report(&player.controller().unwrap().CoreWebView2()?, "unused")?;
            assert!(!pids.is_empty());
            let handles = pids.into_iter().map(|pid| OpenProcess(PROCESS_SYNCHRONIZE, false, pid)).collect::<Result<Vec<_>>>()?;
            music.release_if_idle(now + Duration::from_secs(25), None, false, |_| unreachable!());
            assert!(music.0.is_some(), "do not discard a recent preload");
            music.release_if_idle(now + Duration::from_secs(31), None, true, |_| unreachable!());
            assert!(music.0.is_some(), "busy player discarded");
            music.release_if_idle(now + Duration::from_secs(32), None, false, |_| unreachable!());
            assert!(music.0.is_none(), "an unused hover retained the browser");
            for h in handles {
                while WaitForSingleObject(h, 0) == WAIT_TIMEOUT {
                    pump(20);
                }
                assert_eq!(WaitForSingleObject(h, 0), WAIT_OBJECT_0);
                CloseHandle(h)?;
            }
            eprintln!("WebView2 unused after expiry: all processes exited");
            music.begin(host, "about:blank", None)?;
            let player = music.0.as_ref().unwrap();
            while player.phase.get() == Phase::Loading {
                pump(20);
            }
            assert_eq!(player.phase.get(), Phase::Ready);
            let area = smooth_core::rect(0., 0., 640., 480.);
            player.present(input, area, 1.)?;
            let web = player.controller().unwrap().CoreWebView2()?;
            let engine = web.cast::<ICoreWebView2_19>()?;
            let target = || -> Result<_> {
                let mut level = COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL;
                engine.MemoryUsageTargetLevel(&mut level)?;
                Ok(level)
            };
            web.ExecuteScript(w!("document.title='retained'; document.body.textContent='Layers'"), None)?;
            pump(2500);
            report(&web, "open")?;
            assert_eq!(target()?, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL);
            music.hide();
            pump(4000);
            report(&web, "hidden")?;
            assert_eq!(target()?, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW);
            let mut opened = Music(Some(player.clone()));
            opened.release_if_idle(now + Duration::from_secs(1800), None, false, |_| unreachable!());
            assert!(opened.0.is_some(), "a deliberately opened document must survive");
            player.present(input, area, 1.)?;
            assert_eq!(target()?, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL);
            let mut title = PWSTR::null();
            web.DocumentTitle(&mut title)?;
            assert_eq!(util::take(title), "retained");
            drop(opened);
            drop(music);
            win::destroy(input);
            win::destroy(show);
            win::destroy(host);
        }
        Ok(())
    }

    #[test]
    #[ignore = "uses the Windows desktop and a fresh profile with an offline WebView fixture"]
    fn setup_wizard_reuses_player_and_saves_choices() -> Result<()> {
        use crate::{app::Run, overlay::Slot};
        use smooth_core::config::{Config, Edge, Glass, Lang, Theme};
        use smooth_core::i18n::tr;
        use windows::Win32::System::WinRT::*;

        assert!(util::home_override().is_some() && !util::data_dir().exists());
        let _queue = unsafe {
            RoInitialize(RO_INIT_SINGLETHREADED)?;
            windows::Win32::System::Ole::OleInitialize(None)?;
            CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
        };
        let path = crate::app::file("config.toml");
        std::fs::create_dir_all(util::data_dir())?;
        std::fs::write(&path, "[general]\nwelcomed=true\nlanguage='en'\n[look]\naccent='#2dd4bf'\n")?;
        let mut app = App::new(Run { trial: true, hands_off: true, screens: 0 })?;
        let mods = std::path::PathBuf::from(std::env::var_os("SMOOTH_TEST_MODS").unwrap());
        app.load_mods_from(&mods);
        assert!(app.st.mods.music() && !app.st.cfg.general.setup_complete);
        assert_eq!(app.st.cfg.look.accent, "#2dd4bf");
        app.open(What::Welcome(SetupStep::Intro), None, None);
        let draw = |app: &mut App| -> Result<()> {
            for screen in &mut app.screens {
                screen.refresh(&app.st, app.motion, &app.shown, views::topic::ALL)?;
            }
            Ok(())
        };
        let press = |app: &mut App, label: &str| -> Result<()> {
            draw(app)?;
            let screen = app.screen(app.st.monitor).unwrap();
            let page = &screen.surface(Slot::Sheet).unwrap().page;
            let action = page.order().iter().filter_map(|&p| page.spot(p)).find(|s| s.label == label).unwrap_or_else(|| panic!("missing control {label}")).act.clone();
            app.act(action, app.keyboard());
            Ok(())
        };
        press(&mut app, "Русский")?;
        assert_eq!(app.st.cfg.general.language, Lang::Ru);
        press(&mut app, tr("Startup sounds"))?;
        assert!(!app.st.cfg.general.startup_sound);
        press(&mut app, tr("Continue"))?;
        assert_eq!(app.panel(), Some(&What::Welcome(SetupStep::Guide)));
        use crate::state::{Act, Gesture};
        use crate::win::{Button, Ev};
        for (gesture, button, dx) in [(Gesture::Move, Button::Middle, 52), (Gesture::Quick, Button::Left, 0), (Gesture::Quick, Button::Right, 0), (Gesture::Today, Button::Left, 0)] {
            draw(&mut app)?;
            let screen = app.screen(app.st.monitor).unwrap();
            let page = &screen.surface(Slot::Sheet).unwrap().page;
            let (_, r) = page
                .order()
                .iter()
                .filter_map(|&p| screen.spot(Slot::Sheet, p))
                .find(|(s, _)| match s.act {
                    Act::DragPracticeWidget { .. } => gesture == Gesture::Move,
                    Act::Practice(g) => g == gesture,
                    _ => false,
                })
                .unwrap();
            let (h, x, y) = (screen.input, (r.cx() * screen.scale) as i32, (r.cy() * screen.scale) as i32);
            app.input(Ev::Press(h, button, x, y));
            app.input(Ev::Release(h, button, x + dx, y));
        }
        assert_eq!(app.st.practice.done, [true; 4]);
        assert!(app.st.practice.offset.0 > 0.);
        press(&mut app, tr("Start over"))?;
        assert_eq!(app.st.practice.done, [false; 4]);
        press(&mut app, tr("Continue"))?;
        assert_eq!(app.panel(), Some(&What::Welcome(SetupStep::Resources)));
        press(&mut app, tr("Continue"))?;
        press(&mut app, tr("Live"))?;
        assert_eq!(app.st.cfg.look.glass, Glass::Live);
        press(&mut app, "Liquid Glass")?;
        assert_eq!(app.st.cfg.look.glass, Glass::Liquid);
        let transparent = app.st.look.transparency;
        if transparent {
            press(&mut app, tr("Glass options"))?;
            press(&mut app, tr("Windows and wallpaper"))?;
            assert!(app.st.cfg.look.refract_windows);
            press(&mut app, tr("Wallpaper only"))?;
            assert!(!app.st.cfg.look.refract_windows);
            press(&mut app, tr("Windows and wallpaper"))?;
            app.slide_to(&crate::state::Slide::Refraction, 0.43);
        }
        press(&mut app, tr("Light"))?;
        assert_eq!(app.panel(), Some(&What::Welcome(SetupStep::Appearance)));
        press(&mut app, tr("Continue"))?;
        assert_eq!(app.panel(), Some(&What::Welcome(SetupStep::Panel)));
        press(&mut app, tr("Compact"))?;
        assert_eq!((app.st.cfg.bar.span, app.st.cfg.bar.height, app.st.cfg.bar.icon_size), (76., 34., 22.));
        press(&mut app, tr("Top"))?;
        press(&mut app, tr("Back"))?;
        press(&mut app, tr("Continue"))?;
        assert_eq!(app.st.cfg.bar.height, 34.);
        assert_eq!(app.st.cfg.look.theme, Theme::Light);
        assert_eq!(app.st.cfg.bar.edge, Edge::Top);
        press(&mut app, tr("Resources"))?;
        press(&mut app, tr("Performance mode"))?;
        assert_eq!(app.st.glass_rate(app.st.monitor), app.st.requested_glass_rate(app.st.monitor).min(60.));
        press(&mut app, tr("Music"))?;
        press(&mut app, "Spotify")?;
        assert!(app.st.mods.spotify() && !app.st.mods.enabled(crate::mods::package::MUSIC));
        assert!(app.spotify.pid().is_none());
        press(&mut app, tr("System player"))?;
        assert!(!app.st.mods.music());
        press(&mut app, tr("Yandex Music"))?;
        assert!(app.st.mods.music());
        press(&mut app, tr("Load on hover"))?;
        assert!(!app.st.mods.music_option("preload"));

        // The player is already loaded with a local document. Opening sign-in
        // must reuse its controller and must not navigate away or send a cookie.
        app.music.begin(app.link_host(), "about:blank", Some(app.gfx.compositor.clone()))?;
        let player = app.music.0.as_ref().unwrap().clone();
        press(&mut app, tr("Open Yandex Music"))?;
        draw(&mut app)?;
        let until = Instant::now() + Duration::from_secs(12);
        while !player.visible.get() {
            unsafe {
                let mut m = MSG::default();
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
            }
            app.sync_music();
            assert!(player.phase.get() != Phase::Failed && Instant::now() < until, "setup player did not mount");
            std::thread::sleep(Duration::from_millis(8));
        }
        assert!(util::data_dir().join("YandexMusic").is_dir());
        assert!(Rc::ptr_eq(app.music.0.as_ref().unwrap(), &player));
        press(&mut app, tr("Back to setup"))?;
        draw(&mut app)?;
        app.sync_music();
        assert!(!player.visible.get());
        assert!(Rc::ptr_eq(app.music.0.as_ref().unwrap(), &player));
        press(&mut app, tr("Continue"))?;
        assert!(matches!(app.panel(), Some(What::Welcome(SetupStep::Windows))));
        app.close(false);
        assert!(!app.st.cfg.general.setup_complete);
        app.open(What::Welcome(SetupStep::Windows), None, None);
        press(&mut app, tr("Start using Layers"))?;
        assert!(app.panel().is_none());
        let cfg = Config::load(&path);
        assert!(cfg.general.setup_complete);
        assert_eq!(cfg.general.resource_mode, smooth_core::config::ResourceMode::Performance);
        assert!(!cfg.general.startup_sound);
        assert_eq!(cfg.look.theme, Theme::Light);
        assert_eq!(cfg.look.glass, Glass::Liquid);
        if transparent {
            assert!(cfg.look.refract_windows);
            assert_eq!(cfg.look.refraction, 0.43);
        }
        assert_eq!(cfg.bar.edge, Edge::Top);
        assert_eq!((cfg.bar.span, cfg.bar.height, cfg.bar.icon_size, cfg.bar.app_width), (76., 34., 22., 88.));
        assert!(!cfg.mods["yandex-music"].options["preload"]);
        Ok(())
    }

    #[test]
    fn music_only_counts_continuous_idle_in_one_cs2_session() {
        let start = Instant::now();
        let idle = GameIdle::default();
        let due = |seconds, pid, paused| idle.due(start + Duration::from_secs(seconds), pid, paused);
        assert!(!due(0, None, true));
        assert!(!due(3600, None, true)); // no normal-mode timeout
        assert!(!due(3601, Some(10), true));
        assert!(!due(3780, Some(10), true));
        assert!(!due(3781, Some(10), false)); // playing at the deadline
        assert!(!due(4000, Some(10), false));
        assert!(!due(4001, Some(10), true));
        assert!(!due(4181, None, true)); // quit the game
        assert!(!due(4500, Some(11), true));
        assert!(!due(4680, Some(12), true)); // restarted between checks
        idle.reset(); // reopened the panel or resumed briefly
        assert!(!due(4860, Some(12), true));
        assert!(!due(5039, Some(12), true));
        assert!(due(5040, Some(12), true));
    }

    #[test]
    fn music_matches_cs2_by_exact_executable() {
        assert!(is_cs2(r"D:\Steam\Counter-Strike Global Offensive\game\bin\win64\CS2.EXE"));
        assert!(is_cs2("cs2.exe"));
        for path in ["", "cs2.exe.bak", "notcs2.exe", "csgo.exe", r"C:\cs2.exe\steam.exe"] {
            assert!(!is_cs2(path));
        }
    }

    #[test]
    fn music_allows_passport_sso_return_to_music() {
        for uri in ["https://passport.yandex.ru/auth", "https://sso.passport.yandex.ru/push?retpath=https%3A%2F%2Fmusic.yandex.ru%2F", "https://sso.ya.ru/", "https://music.yandex.ru/"] {
            assert!(allowed(uri), "{uri}");
        }
    }

    #[test]
    fn music_rejects_untrusted_sso_destinations() {
        for uri in [
            "http://sso.passport.yandex.ru/",
            "https://sso.passport.yandex.ru.evil.org/",
            "https://sso.passport.yandex.com@evil.org/",
            "https://sso.passport.yandex.ru:444/",
            "https://sso.ya.ru.evil.org/",
            "https://sso.ya.ru@evil.org/",
            "https://unrelated.passport.yandex.ru/",
            "https://evil.org/?retpath=https://sso.passport.yandex.ru/",
        ] {
            assert!(!allowed(uri), "{uri}");
        }
    }

    #[test]
    fn music_restricts_top_level_navigation_to_yandex() {
        assert!(allowed("https://music.yandex.ru/"));
        assert!(allowed("https://passport.yandex.ru/auth?retpath=..."));
        assert!(allowed("https://id.yandex.ru/"));
        for uri in ["http://music.yandex.ru", "https://music.yandex.ru.evil.org/", "https://yandex.ru@evil.org/", "javascript:alert(1)", "file:///C:/"] {
            assert!(!allowed(uri), "{uri}");
        }
    }

    #[test]
    #[ignore = "requires an interactive desktop and WebView2"]
    fn music_live_frames_move_before_input_is_shown() -> Result<()> {
        use smooth_compose::{Gfx, Glass, Shape};
        use smooth_core::rect;
        use windows::Win32::System::WinRT::{Composition::ICompositorDesktopInterop, *};
        use windows::Win32::UI::WindowsAndMessaging::SendMessageW;
        unsafe {
            RoInitialize(RO_INIT_SINGLETHREADED)?;
            let _queue =
                CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?;
            win::register()?;
            let gfx = Gfx::new()?;
            let c = &gfx.compositor;
            let host = win::host()?;
            let (show, input) = win::pair(-22000, -22000, 920, 680)?;
            let target = c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(util::hwnd(show), false)?;
            let glass = Glass::new(&gfx, (920., 680.))?;
            target.SetRoot(&glass.root)?;
            glass.set_anchor(1., 1.)?;
            glass.move_to(Shape { rect: rect(580., 602., 300., 46.), radius: 23. }, None)?;
            glass.show()?;
            let page = c.CreateContainerVisual()?;
            glass.content.Children()?.InsertAtTop(&page)?;
            glass.pin(&page, 864., 644.)?;
            let chrome = gfx.layer()?;
            chrome.paint(864., 644., 1., |_| {})?;
            page.Children()?.InsertAtTop(&chrome.visual)?;
            let area = rect(10., 60., 844., 574.);
            let mut music = Music::default();
            music.begin(host, "about:blank", Some(c.clone()))?;
            let p = music.0.as_ref().unwrap();
            let deadline = Instant::now() + Duration::from_secs(12);
            let pump = || {
                let mut m = MSG::default();
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
                assert!(Instant::now() < deadline, "WebView timeout");
                std::thread::sleep(Duration::from_millis(5));
            };
            while p.phase.get() == Phase::Loading {
                pump();
            }
            assert_eq!(p.phase.get(), Phase::Ready);
            let live = p.live.get().expect("expected composition controller");
            let web = p.controller().unwrap().CoreWebView2()?;
            let run = |js: &str| {
                let (tx, rx) = std::sync::mpsc::channel();
                let done = webview2_com::ExecuteScriptCompletedHandler::create(Box::new(move |_, s| {
                    let _ = tx.send(s);
                    Ok(())
                }));
                web.ExecuteScript(&HSTRING::from(js), &done).unwrap();
                webview2_com::wait_with_pump(rx).unwrap()
            };
            let input_area = area.offset(16., 4.);
            p.prime.set(Some((area, 844. / 1080.)));
            p.wake(&p.controller().unwrap())?;
            run("window.n=0; window.hit=false; document.body.innerHTML='<input style=\"position:fixed;inset:0;width:400px;height:130px\">'; document.onclick=()=>window.hit=true; function next(){document.body.style.background=(++window.n%2?'#24cc44':'#e03575');requestAnimationFrame(next)};next()");
            // A cold WebView may deliver its first animation frame later than
            // fifteen message pumps. Observe the actual frame before timing the reveal.
            let prewarm = Instant::now();
            let warm = loop {
                pump();
                assert!(!IsWindowVisible(p.hwnd).as_bool(), "input became visible during prewarm");
                let frames = run("window.n").parse::<u32>().unwrap();
                assert!(prewarm.elapsed() < Duration::from_millis(500), "hidden prewarm didn't advance");
                if frames > 1 {
                    eprintln!("First hidden animation frame after {:?}", prewarm.elapsed());
                    break frames;
                }
            };
            p.end_prime(true);
            win::visible(show, true);
            win::visible(input, true);
            let moving = glass.reveal_body(&page, &chrome.visual, area, 18.)?;
            let anchor = c.CreateContainerVisual()?;
            moving.Children()?.InsertAtTop(&anchor)?;
            live.mount(&anchor, area, 18.)?;
            p.place(input, input_area, 1.)?;
            glass.reveal_page(&page)?;
            glass.morph(Shape { rect: rect(16., 4., 864., 644.), radius: 28. }, smooth_motion::Motion::default().music_open())?;
            let start = Instant::now();
            while start.elapsed() < Duration::from_millis(220) {
                pump();
            }
            let frames = run("window.n").parse::<u32>().unwrap() - warm;
            eprintln!("Live frame count before end of motion: {frames}");
            assert!(frames >= 3 && !p.visible.get() && !IsWindowVisible(p.hwnd).as_bool());
            assert!(!glass.settled(Instant::now()));
            while !glass.settled(Instant::now()) {
                pump();
            }
            moving.Children()?.Remove(&anchor)?;
            page.Children()?.InsertAtTop(&anchor)?;
            p.present(input, input_area, 1.)?;
            for _ in 0..5 {
                pump();
            }
            for (msg, key) in [(WM_MOUSEMOVE, 0), (WM_LBUTTONDOWN, 1), (WM_LBUTTONUP, 0)] {
                SendMessageW(p.hwnd, msg, Some(WPARAM(key)), Some(LPARAM((30 << 16) | 50)));
            }
            for _ in 0..12 {
                pump();
            }
            assert_eq!(run("window.hit && document.activeElement.tagName === 'INPUT'"), "true");
            // The close hand-off must work for the composition controller too.
            let shot = fold::preview(&web)?;
            let frame = loop {
                if let Some(result) = shot.take() {
                    break result?;
                }
                pump();
            };
            assert_eq!((frame.w, frame.h), (844, 574));
            music.hide();
            assert_eq!(anchor.Children()?.Count()?, 0);
            drop(music);
            win::destroy(input);
            win::destroy(show);
            win::destroy(host);
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires an interactive desktop and WebView2"]
    fn music_webview_keeps_the_same_document_when_hidden() {
        use std::time::{Duration, Instant};
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
            win::register().unwrap();
            let host = win::host().unwrap();
            let (show, input) = win::pair(0, 0, 640, 480).unwrap();
            let area = smooth_core::rect(8.0, 60.0, 600.0, 390.0);
            let mut music = Music::default();
            music.begin(host, "about:blank", None).unwrap();
            let popup = music.0.as_ref().unwrap().clone();
            music.hide();
            music.begin(host, "about:blank", None).unwrap();
            assert!(Rc::ptr_eq(&popup, music.0.as_ref().unwrap()));
            assert!(!IsWindowVisible(popup.hwnd).as_bool());
            let until = Instant::now() + Duration::from_secs(20);
            let pump = || {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                assert!(Instant::now() < until, "WebView2 timed out");
                std::thread::sleep(Duration::from_millis(10));
            };
            while popup.phase.get() == Phase::Loading {
                pump();
            }
            assert_eq!(popup.phase.get(), Phase::Ready);
            assert!(!IsWindowVisible(popup.hwnd).as_bool());
            win::visible(input, true);
            popup.present(input, area, 1.0).unwrap();
            assert_eq!(GetParent(popup.hwnd).unwrap(), util::hwnd(input));
            assert_ne!(GetWindowLongW(popup.hwnd, GWL_STYLE) as u32 & WS_CHILD.0, 0);
            let view = popup.controller().unwrap().CoreWebView2().unwrap();
            view.ExecuteScript(w!("document.title = 'Document retained'"), None).unwrap();
            let title = || {
                let mut t = PWSTR::null();
                view.DocumentTitle(&mut t).unwrap();
                util::take(t)
            };
            while title() != "Document retained" {
                pump();
            }
            music.hide();
            assert!(!IsWindowVisible(popup.hwnd).as_bool());
            win::visible(input, true);
            let last = Rc::new(fold::Still { image: smooth_compose::Bitmap::new(1, 1, vec![0; 4]), palette: vec![] });
            let weak_frame = Rc::downgrade(&last);
            popup.last_frame.replace(Some(last));
            popup.place(input, area, 1.0).unwrap();
            assert!(!popup.visible.get() && !IsWindowVisible(popup.hwnd).as_bool());
            assert!(weak_frame.upgrade().is_some());
            popup.present(input, area, 1.0).unwrap();
            assert!(weak_frame.upgrade().is_none());
            assert_eq!(GetParent(popup.hwnd).unwrap(), util::hwnd(input));
            assert_ne!(GetWindowLongW(popup.hwnd, GWL_STYLE) as u32 & WS_CHILD.0, 0);
            for _ in 0..15 {
                pump();
            }
            assert!(IsWindowVisible(popup.hwnd).as_bool());
            assert!(Rc::ptr_eq(&popup, music.0.as_ref().unwrap()));
            assert_eq!(title(), "Document retained");
            test_wave_light(&view, &pump, &music, input, area);
            let shot = fold::preview(&view).unwrap();
            let frame = loop {
                if let Some(result) = shot.take() {
                    break result.unwrap();
                }
                pump();
            };
            assert_eq!((frame.w, frame.h), (area.w as u32, area.h as u32));
            drop(frame);
            let (tx, rx) = std::sync::mpsc::channel();
            let done = webview2_com::ExecuteScriptCompletedHandler::create(Box::new(move |_, s| {
                let _ = tx.send(s);
                Ok(())
            }));
            view.ExecuteScript(w!("window.open('about:blank') === null"), &done).unwrap();
            assert_eq!(webview2_com::wait_with_pump(rx).unwrap(), "true", "a link opened a separate window");
            let script = r#"(() => {
                const b = new ArrayBuffer(96044), v = new DataView(b);
                for(const [at,text] of [[0,"RIFF"],[8,"WAVEfmt "],[36,"data"]]){
                    for(let i=0;i<text.length;i++) v.setUint8(at+i,text.charCodeAt(i));
                }
                for(const [at,n] of [[4,96036],[16,16],[24,8000],[28,16000],[40,96000]])v.setUint32(at,n,true);
                for(const [at,n] of [[20,1],[22,1],[32,2],[34,16]]) v.setUint16(at,n,true);
                window.silent = new Audio(URL.createObjectURL(new Blob([b],{type:"audio/wav"})));
                navigator.mediaSession.metadata = new MediaMetadata({title:"Smooth silent fixture",artist:"Smooth"});
                window.silent.play().catch(e=>{document.title = e.name});
            })()"#;
            view.ExecuteScript(&HSTRING::from(script), None).unwrap();
            for _ in 0..60 {
                pump();
            }
            music.hide();
            for _ in 0..150 {
                pump();
            }
            let (tx, rx) = std::sync::mpsc::channel();
            let done = webview2_com::ExecuteScriptCompletedHandler::create(Box::new(move |_, s| {
                let _ = tx.send(s);
                Ok(())
            }));
            view.ExecuteScript(w!("window.silent.currentTime"), &done).unwrap();
            let secs = webview2_com::wait_with_pump(rx).unwrap();
            eprintln!("Hidden progress: {secs} title={}", title());
            assert!(secs.parse::<f64>().unwrap() > 1.0);
            let start = Instant::now();
            let at = |s| start + Duration::from_secs(s);
            let game = Some(42);
            music.release_if_idle(at(0), game, true, |_| panic!("playing"));
            music.release_if_idle(at(200), game, true, |_| panic!("playing"));
            assert!(music.0.is_some());
            view.ExecuteScript(w!("window.silent.pause(); document.title = window.silent.paused ? 'Paused' : 'Playing'"), None).unwrap();
            while title() != "Paused" || !popup.paused() {
                pump();
            }
            assert_eq!(GetParent(popup.hwnd).unwrap(), util::hwnd(host));
            music.release_if_idle(at(201), None, false, |_| panic!("no game"));
            music.release_if_idle(at(3801), None, false, |_| panic!("no game"));
            music.release_if_idle(at(3802), game, false, |_| panic!("too early"));
            music.release_if_idle(at(3982), game, false, |_| false); // stale window, process exited
            assert!(music.0.is_some());
            music.release_if_idle(at(4000), game, false, |_| panic!("too early"));
            music.begin(host, "about:blank", None).unwrap(); // reopened, then hidden again
            music.release_if_idle(at(4180), game, false, |_| panic!("reopened"));
            music.release_if_idle(at(4359), game, false, |_| panic!("too early"));
            use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
            let mut pid = 0;
            view.BrowserProcessId(&mut pid).unwrap();
            let browser = OpenProcess(PROCESS_SYNCHRONIZE, false, pid).unwrap();
            let weak = Rc::downgrade(&popup);
            drop(view);
            drop(popup);
            music.release_if_idle(at(4360), game, false, |p| p == 42);
            assert!(music.0.is_none() && weak.upgrade().is_none());
            while WaitForSingleObject(browser, 0) == WAIT_TIMEOUT {
                pump();
            }
            assert_eq!(WaitForSingleObject(browser, 0), WAIT_OBJECT_0);
            CloseHandle(browser).unwrap();
            eprintln!("Idle player released, WebView2 PID {pid} exited");
            music.begin(host, "about:blank", None).unwrap();
            let reopened = music.0.as_ref().unwrap();
            while reopened.phase.get() == Phase::Loading {
                pump();
            }
            assert_eq!(reopened.phase.get(), Phase::Ready);
            drop(music);
            let mut retry = Music::default();
            retry.begin(host, "https://blocked.invalid/", None).unwrap();
            let wait_for_page = |player: &Music| {
                let until = Instant::now() + Duration::from_secs(8);
                while Instant::now() < until && player.0.as_ref().unwrap().phase.get() == Phase::Loading {
                    let mut msg = MSG::default();
                    while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                player.0.as_ref().unwrap().phase.get()
            };
            assert_eq!(wait_for_page(&retry), Phase::Failed);
            retry.begin(host, "about:blank", None).unwrap();
            assert_eq!(wait_for_page(&retry), Phase::Ready);
            drop(retry);
            win::destroy(input);
            win::destroy(show);
            win::destroy(host);
        }
    }

    // Test the production scripts in a local document. Never request media or
    // connect to the service. Only the fixture substitutes an origin.
    fn test_wave_light(web: &ICoreWebView2, pump: &impl Fn(), music: &Music, input: isize, area: Rect) {
        let run = |js: &str| {
            let (tx, rx) = std::sync::mpsc::channel();
            let done = webview2_com::ExecuteScriptCompletedHandler::create(Box::new(move |_, s| {
                let _ = tx.send(s);
                Ok(())
            }));
            unsafe {
                web.ExecuteScript(&HSTRING::from(js), &done).unwrap();
            }
            webview2_com::wait_with_pump(rx).unwrap()
        };
        let wave = include_str!("../../../mods/yandex-music/wave.js");
        let local = |s: &str| s.replace("location.origin", "'https://music.yandex.ru'");
        run(
            r#"document.body.innerHTML='<div class="NavbarDesktop_logoWrapper__test"></div><button>Search</button><div class="VibeWidgetAnimation_test"><canvas width="500" height="300"></canvas></div>'"#,
        );
        run(WIDGET_SCRIPT);
        assert_eq!(run(wave), "null");
        assert_eq!(run("document.getElementById('smooth-music-nav')"), "null");
        run(&local(WIDGET_SCRIPT));
        assert_eq!(run("getComputedStyle(document.body.firstChild).display === 'none' && document.querySelector('button').offsetWidth > 0"), "true");
        run(r#"document.body.insertAdjacentHTML('beforeend', `
            <section class="SideAdvertBanner_root__abc">banner</section>
            <div class="VideoAd_root__def"><div class="AdContainer_root__test">ad</div></div>
            <nav class="NavbarDesktop_root__xyz">
              <button id="artist">Артист</button>
              <div class="NavbarDesktopAnimatedBar_root__test">
                <div id="promo" class="NavbarDesktopAnimatedDownloadBarEnlarged_root__test"><span>Музыка на Windows</span><button>Скачать</button></div>
                <button class="NavbarDesktopUnauthorizedBar_root__test" id="login">Войти</button>
              </div>
              <button id="other">Скачать</button>
            </nav>
            <div class="PaywallModal_root__test">Subscription</div>
        `)"#);
        assert_eq!(run(r#"['section', '.VideoAd_root__def', '#promo'].every(s=>document.querySelector(s).offsetWidth===0)"#), "true");
        assert_eq!(run(r#"['#login', '#artist', '#other', '.PaywallModal_root__test'].every(s=>document.querySelector(s).offsetWidth>0)"#), "true");
        for (color, channel) in [("magenta", 0), ("lime", 1)] {
            run(&format!("{{let g=document.querySelector('canvas').getContext('2d'); g.fillStyle='{color}'; g.fillRect(0,0,500,300);}}"));
            loop {
                let frame = serde_json::from_str::<Vec<u8>>(&run(&local(wave))).unwrap();
                if frame.len() == 16 * 10 * 4 && frame.as_chunks::<4>().0.iter().any(|p| p[channel] > 200) {
                    break;
                }
                pump();
            }
        }
        // A hover should pick up a new colour without showing the parked
        // window. The previous frame was green, the next one is blue.
        let p = music.0.as_ref().unwrap();
        assert!(!p.can_sample_parked());
        music.hide();
        assert!(!p.can_sample_parked());
        let image = smooth_compose::Bitmap::new(1, 1, vec![0; 4]);
        p.last_frame.replace(Some(Rc::new(fold::Still { image: image.clone(), palette: vec![] })));
        assert!(p.can_sample_parked());
        run("{let g=document.querySelector('canvas').getContext('2d'); g.fillStyle='blue'; g.fillRect(0,0,500,300);}");
        let start = Instant::now();
        p.start_hover(web, &local(wave)).unwrap();
        for _ in 0..4 {
            for _ in 0..3 {
                pump();
            }
            assert!(!unsafe { IsWindowVisible(p.hwnd) }.as_bool());
            if p.hover.get().is_none() {
                break;
            }
            p.read_hover(web, &local(wave), true).unwrap();
        }
        for _ in 0..3 {
            if p.hover.get().is_none() {
                break;
            }
            pump();
        }
        eprintln!("Parked colour check finished after {:?}", start.elapsed());
        assert!(p.hover.get().is_none(), "no colour received under the hidden host");
        {
            let frame = p.last_frame.borrow();
            let still = frame.as_ref().unwrap();
            assert!(Rc::ptr_eq(&still.image, &image));
            assert!(still.palette.iter().any(|c| c.b > 0.9 && c.g < 0.1 && c.a > 0.05));
        }
        p.start_hover(web, &local(wave)).unwrap();
        p.read_hover(web, &local(wave), true).unwrap();
        p.stop_hover();
        p.present(input, area, 1.).unwrap();
        for _ in 0..3 {
            pump();
        }
        assert!(p.visible.get() && p.last_frame.borrow().is_none());
        assert_eq!(run("document.hidden"), "false");
        run("document.body.innerHTML=''");
        assert_eq!(run(&local(wave)), "null");
    }
}
