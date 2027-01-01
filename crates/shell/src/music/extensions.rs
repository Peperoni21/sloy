//! Public web panels share the existing composition and input implementation.
//! They never enter the signed-in player's navigation, scripting or capture path.
use super::*;
use crate::mods::{Action, Hover};
use crate::overlay::{grows_from, Slot};
use crate::state::Act;
use smooth_core::mods::web_allowed;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use webview2_com::WebMessageReceivedEventHandler;

static NEXT: AtomicU64 = AtomicU64::new(1);

pub(super) struct Source {
    pub generation: u64,
    pub profile: PathBuf,
    slot: u16,
    digest: String,
    html: Option<String>,
    url: Option<String>,
    domains: Vec<String>,
    sent: RefCell<Option<crate::mods::View>>,
    #[cfg(test)]
    serializations: Cell<u32>,
    muted: Cell<bool>,
}
impl Source {
    fn new(m: &crate::mods::Entry) -> Self {
        let package = &m.package;
        let spec = &package.spec;
        Self {
            generation: NEXT.fetch_add(1, Ordering::Relaxed),
            // The digest includes the package ID. Leave room for Edge's own subdirectories.
            profile: util::data_dir().join("ModWeb").join(&package.digest[..32]),
            slot: m.slot,
            digest: package.digest.clone(),
            html: package.html.clone(),
            url: spec.url.clone(),
            domains: spec.domains.clone(),
            sent: RefCell::default(),
            #[cfg(test)]
            serializations: Cell::new(0),
            muted: Cell::new(false),
        }
    }
    pub(super) fn configure(&self, web: &ICoreWebView2, c: &ICoreWebView2Controller, p: &Rc<Player>) -> Result<()> {
        let local = self.html.is_some();
        let hosts = self.domains.clone();
        let generation = self.generation;
        let mut token = 0;
        unsafe {
            let settings = web.Settings()?;
            settings.SetAreDefaultScriptDialogsEnabled(false)?;
            settings.SetAreDevToolsEnabled(false)?;
            settings.SetAreDefaultContextMenusEnabled(false)?;
            let navigation = Rc::new(Cell::new(0));
            let started = navigation.clone();
            web.add_NavigationStarting(
                &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                    if let Some(a) = args {
                        let mut uri = PWSTR::null();
                        a.Uri(&mut uri)?;
                        let url = util::take(uri);
                        // NavigateToString reports a data: URI during the first navigation,
                        // while the actual document and its WebMessage source are about:blank.
                        let ok = if local { started.get() == 0 && (url == "about:blank" || url.starts_with("data:text/html;charset=utf-8;base64,")) } else { web_allowed(&url, &hosts) };
                        if !ok {
                            a.SetCancel(true)?;
                            return Ok(());
                        }
                        let mut id = 0;
                        a.NavigationId(&mut id)?;
                        started.set(id);
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            web.add_NewWindowRequested(
                &NewWindowRequestedEventHandler::create(Box::new(|_, args| {
                    if let Some(a) = args {
                        a.SetHandled(true)?
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            let weak = Rc::downgrade(p);
            web.add_NavigationCompleted(
                &NavigationCompletedEventHandler::create(Box::new(move |_, args| {
                    if let (Some(p), Some(a)) = (weak.upgrade(), args) {
                        let mut id = 0;
                        a.NavigationId(&mut id)?;
                        if id != navigation.get() {
                            return Ok(());
                        }
                        let mut ok = BOOL::default();
                        a.IsSuccess(&mut ok)?;
                        p.status(if ok.as_bool() { Phase::Ready } else { Phase::Failed });
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            let weak = Rc::downgrade(p);
            web.add_ProcessFailed(
                &ProcessFailedEventHandler::create(Box::new(move |_, _| {
                    if let Some(p) = weak.upgrade() {
                        p.status(Phase::Failed)
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            c.add_AcceleratorKeyPressed(
                &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                    if let Some(a) = args {
                        let mut key = 0;
                        let mut kind = COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN;
                        a.VirtualKey(&mut key)?;
                        a.KeyEventKind(&mut kind)?;
                        if key == 27 && kind == COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN {
                            a.SetHandled(true)?;
                            win::push(win::Ev::ModWeb(generation, Some(String::new())));
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            c.SetIsVisible(false)?;
            if p.prime.get().is_some() {
                // A background navigation must not play audio or ask for device access.
                web.cast::<ICoreWebView2_8>()?.SetIsMuted(true)?;
                self.muted.set(true);
                let weak = Rc::downgrade(p);
                web.add_PermissionRequested(
                    &webview2_com::PermissionRequestedEventHandler::create(Box::new(move |_, args| {
                        if let Some(a) = args.filter(|_| weak.upgrade().is_none_or(|p| !p.visible.get())) {
                            if let Ok(request) = a.cast::<ICoreWebView2PermissionRequestedEventArgs3>() {
                                request.SetSavesInProfile(false)?;
                            }
                            a.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
                        }
                        Ok(())
                    })),
                    &mut token,
                )?;
                let weak = Rc::downgrade(p);
                web.cast::<ICoreWebView2_4>()?.add_DownloadStarting(
                    &webview2_com::DownloadStartingEventHandler::create(Box::new(move |_, args| {
                        if let Some(a) = args.filter(|_| weak.upgrade().is_none_or(|p| !p.visible.get())) {
                            a.SetCancel(true)?;
                            a.SetHandled(true)?;
                        }
                        Ok(())
                    })),
                    &mut token,
                )?;
                p.wake(c)?;
            }
            if let Some(html) = &self.html {
                // A local, self-contained document can send action names only.
                // Never attach this bridge to a network origin, even after a redirect.
                settings.SetIsWebMessageEnabled(true)?;
                let last = Cell::new(None::<Instant>);
                let weak = Rc::downgrade(p);
                web.add_WebMessageReceived(
                    &WebMessageReceivedEventHandler::create(Box::new(move |web, args| {
                        if let (Some(web), Some(a)) = (web, args) {
                            if weak.upgrade().is_none_or(|p| p.prime.get().is_some()) {
                                return Ok(());
                            }
                            if last.get().is_some_and(|t| t.elapsed() < Duration::from_millis(40)) {
                                return Ok(());
                            }
                            let mut source = PWSTR::null();
                            a.Source(&mut source)?;
                            if util::take(source) != "about:blank" {
                                return Ok(());
                            }
                            web.Source(&mut source)?;
                            if util::take(source) != "about:blank" {
                                return Ok(());
                            }
                            let mut data = PWSTR::null();
                            a.WebMessageAsJson(&mut data)?;
                            if let Ok(action) = serde_json::from_str::<String>(&util::take(data)) {
                                if smooth_core::mods::valid_id(&action) {
                                    last.set(Some(Instant::now()));
                                    win::push(win::Ev::ModWeb(generation, Some(action)));
                                }
                            }
                        }
                        Ok(())
                    })),
                    &mut token,
                )?;
                let prefix = r#"<!doctype html><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data:; base-uri 'none'; form-action 'none'; frame-src 'none'">"#;
                web.NavigateToString(&HSTRING::from(format!("{prefix}{html}")))
            } else {
                let url = self.url.as_deref().ok_or_else(|| Error::from(E_FAIL))?;
                #[cfg(test)]
                if url == "https://example.org/" && std::env::var_os("SMOOTH_TEST_WORKER").is_some() {
                    let dir = util::data_dir().join("mock-site");
                    std::fs::create_dir_all(&dir).map_err(|_| Error::from(E_FAIL))?;
                    std::fs::write(dir.join("index.html"), "<title>External</title>").map_err(|_| Error::from(E_FAIL))?;
                    web.cast::<ICoreWebView2_3>()?.SetVirtualHostNameToFolderMapping(w!("example.org"), &HSTRING::from(dir.as_os_str()), COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_DENY)?;
                    return web.Navigate(w!("https://example.org/index.html"));
                }
                web.Navigate(&HSTRING::from(url))
            }
        }
    }
}

impl App {
    pub fn drop_mod_web(&mut self) {
        if self.pinned_web.is_empty() {
            self.cancel(Tick::ModWeb);
        }
        self.web_panel.hide();
        self.web_panel = Default::default();
        self.st.web_errors.retain(|&n| self.shown.pin_for(&What::Widget(Island::Mod(n))).is_some());
    }
    fn hovered_mod(&self) -> Option<(u16, Rect)> {
        self.st.cfg.general.resource_mode.preload_ms()?;
        let (input, slot, place) = self.hover?;
        if self.shown.held.is_some() || self.shown.menu.is_some() || self.game.is_some() {
            return None;
        }
        let screen = self.screens.iter().find(|s| s.input == input)?;
        let n = match (&screen.surface(slot)?.what, self.panel()) {
            (What::Island(Island::Mod(n)), None) => *n,
            (What::Island(Island::Pill), None) | (What::Home(_), Some(What::Home(_))) => {
                let Act::Mod(Action::Click(n)) = screen.spot(slot, place?)?.0.act else { return None };
                n
            }
            _ => return None,
        };
        if self.shown.pin_for(&What::Widget(Island::Mod(n))).is_some() || !self.st.mods.get(n)?.preload() || self.st.wins.iter().any(|w| is_cs2(&w.exe)) {
            return None;
        }
        let (w, h) = views::extensions::size(&self.st, screen.ctx, n);
        let pane = views::extensions::body(smooth_core::rect(0., 0., w, h));
        Some((n, surface::px(pane, screen.scale)))
    }
    pub fn cancel_mod_hover(&mut self) {
        self.cancel(Tick::ModPrime);
        if let Some(hover) = self.st.mods.hover.take().filter(|h| h.ready) {
            self.mod_preload_event(hover.slot, false);
            if self.web_panel.0.as_ref().is_some_and(|p| p.prime.get().is_some()) {
                self.drop_mod_web();
            }
        }
    }
    pub fn hover_mod(&mut self) {
        let next = self.hovered_mod().map(|(slot, _)| slot);
        if self.st.mods.hover.map(|h| h.slot) == next {
            return;
        }
        self.cancel_mod_hover();
        if let (Some(slot), Some(delay)) = (next, self.st.cfg.general.resource_mode.preload_ms()) {
            self.st.mods.hover = Some(Hover { slot, ready: false });
            self.after(Tick::ModPrime, delay);
        }
    }
    fn create_mod_web(&self, n: u16, prime: Option<Rect>) -> Result<Music> {
        let p = Player::create(util::hwnd(self.link_host()))?;
        let _ = p.extension.set(Source::new(self.st.mods.get(n).unwrap()));
        p.detachable.set(true);
        p.prime.set(prime.map(|area| (area, 1.)));
        p.start("about:blank", Some(self.gfx.compositor.clone()))?;
        Ok(Music(Some(p)))
    }
    pub fn prime_mod(&mut self) {
        let Some(Hover { slot, ready: false }) = self.st.mods.hover else { return };
        self.cancel(Tick::ModPrime);
        let Some((_, area)) = self.hovered_mod().filter(|&(n, _)| n == slot) else {
            self.cancel_mod_hover();
            return;
        };
        if !self.mod_preload_event(slot, true) {
            self.st.mods.hover = None;
            return;
        }
        self.st.mods.hover = Some(Hover { slot, ready: true });
        if self.st.mods.get(slot).is_some_and(|m| m.web_panel()) {
            self.drop_mod_web();
            self.web_panel = self.create_mod_web(slot, Some(area)).unwrap_or_default();
        }
    }
    pub fn mod_web_event(&mut self, generation: u64, action: Option<String>) {
        let mut sources = std::iter::once(&self.web_panel).chain(self.pinned_web.values()).filter_map(|web| web.0.as_ref()?.extension.get());
        let Some(src) = sources.find(|src| src.generation == generation) else { return };
        if !self.st.mods.get(src.slot).is_some_and(|m| m.active && m.package.digest == src.digest) {
            return;
        }
        let what = What::Widget(Island::Mod(src.slot));
        if !self.shown.showing(&what) {
            return;
        }
        let slot = src.slot;
        if let Some(action) = action {
            if action.is_empty() {
                if self.panel() == Some(&what) {
                    self.close(true);
                }
                return;
            }
            if let Some(entry) = self.st.mods.items.get_mut(slot as usize) {
                let _ = entry.emit("button", serde_json::Value::Null, &action);
                self.after(Tick::Mods, 16);
            }
        } else {
            self.dirty |= views::topic::VIEW
        }
    }
    pub fn sync_mod_web(&mut self) {
        if self.st.mods.hover.is_some_and(|h| self.hovered_mod().is_none_or(|(slot, _)| h.slot != slot)) {
            self.cancel_mod_hover();
        }
        // Transfer the existing controller before preloading or opening another mod.
        if let Some(src) = self.web_panel.0.as_ref().and_then(|p| p.extension.get()) {
            if self.shown.pin_for(&What::Widget(Island::Mod(src.slot))).is_some() {
                self.pinned_web.insert(src.slot, std::mem::take(&mut self.web_panel));
            }
        }
        self.st.web_errors.retain(|&n| self.shown.showing(&What::Widget(Island::Mod(n))));
        for i in 0..self.shown.pinned.len() {
            let pin = &self.shown.pinned[i];
            let What::Widget(Island::Mod(n)) = pin.panel.what else { continue };
            if self.st.mods.get(n).is_some_and(|m| m.active && m.web_panel()) {
                self.sync_web_at(n, pin.panel.monitor, pin.slot);
            }
        }
        let active = self.shown.panel.as_ref().and_then(|panel| {
            let What::Widget(Island::Mod(n)) = panel.what else { return None };
            let m = self.st.mods.get(n)?;
            (m.active && m.web_panel()).then_some((n, panel.monitor))
        });
        let Some((n, monitor)) = active else {
            if let Some(p) = &self.web_panel.0 {
                if p.prime.get().is_some() && p.phase.get() != Phase::Failed && self.st.mods.hover.is_some_and(|h| p.extension.get().is_some_and(|src| src.slot == h.slot)) {
                    return;
                }
            }
            if self.web_panel.0.is_some() {
                self.drop_mod_web()
            }
            return;
        };
        let slot = grows_from(&self.st, monitor, &What::Widget(Island::Mod(n))).map_or(Slot::Pop, Slot::Bar);
        self.sync_web_at(n, monitor, slot);
    }

    fn sync_web_at(&mut self, n: u16, monitor: isize, slot: Slot) {
        let pinned = matches!(slot, Slot::Pinned(_));
        if self.st.web_errors.contains(&n) {
            return;
        }
        let web = if pinned { self.pinned_web.get(&n) } else { Some(&self.web_panel) };
        let player = web.and_then(|web| web.0.as_ref()).filter(|p| p.extension.get().is_some_and(|src| src.slot == n && self.st.mods.get(n).is_some_and(|m| m.package.digest == src.digest)));
        let Some(p) = player else {
            if !pinned {
                self.drop_mod_web();
            }
            match self.create_mod_web(n, None) {
                Ok(web) if pinned => {
                    self.pinned_web.insert(n, web);
                }
                Ok(web) => self.web_panel = web,
                Err(_) => {
                    self.st.web_errors.push(n);
                    self.dirty |= views::topic::VIEW;
                }
            }
            return;
        };
        p.end_prime(true);
        match p.phase.get() {
            Phase::Loading => return,
            Phase::Failed => {
                if pinned {
                    self.pinned_web.remove(&n);
                } else {
                    self.drop_mod_web();
                }
                self.st.web_errors.push(n);
                self.dirty |= views::topic::VIEW;
                return;
            }
            Phase::Ready => {}
        }
        let Some(screen) = self.screen(monitor) else { return };
        let what = What::Widget(Island::Mod(n));
        let Some(panel) = screen.surface(slot).filter(|s| s.what == what) else { return };
        let area = surface::px(views::extensions::body(panel.rect), screen.scale);
        let origin = surface::px(panel.rect, screen.scale);
        let ready = panel.glass.settles_at();
        let input = screen.input_for(slot);
        let scale = screen.scale;
        if let (Some(live), Some(host)) = (p.live.get(), panel.page.music_host.as_ref()) {
            if live.mount(host, area.offset(-origin.x, -origin.y), views::extensions::WEB_RADIUS * scale).is_err() {
                p.status(Phase::Failed);
                return;
            }
        }
        let src = p.extension.get().unwrap();
        if src.html.is_some() {
            let view = &self.st.mods.get(n).unwrap().view;
            // A pinned panel is synchronized even on unrelated animation frames.
            if src.sent.borrow().as_ref() != Some(view) {
                if let Some(web) = p.controller().and_then(|c| unsafe { c.CoreWebView2().ok() }) {
                    #[cfg(test)]
                    src.serializations.set(src.serializations.get() + 1);
                    let state = serde_json::to_string(view).unwrap_or_default();
                    if unsafe { web.PostWebMessageAsJson(&HSTRING::from(&state)) }.is_ok() {
                        src.sent.replace(Some(view.clone()));
                    }
                }
            }
        }
        if !self.motion.reduced && !p.visible.get() && Instant::now() < ready {
            if p.place(input, area, scale).is_err() {
                p.status(Phase::Failed)
            }
            self.at(Tick::ModWeb, ready);
        } else if p.present_in(screen, slot, area).is_err() {
            p.status(Phase::Failed)
        } else if src.muted.replace(false) {
            if let Some(web) = p.controller().and_then(|c| unsafe { c.CoreWebView2().ok() }) {
                let _ = unsafe { web.cast::<ICoreWebView2_8>().and_then(|audio| audio.SetIsMuted(false)) };
            }
        }
    }
}
#[cfg(test)]
#[test]
#[ignore = "uses Windows composition and WebView2 with a local HTTPS fixture"]
fn mod_web_local_and_remote_profiles() -> Result<()> {
    use crate::{acts::At, app::Run, mods::Action};
    use windows::Win32::System::WinRT::*;
    assert!(std::env::var_os("SMOOTH_TEST_WORKER").is_some());
    assert!(std::env::var_os("SMOOTH_HOME").is_some() && !util::data_dir().exists());
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        windows::Win32::System::Ole::OleInitialize(None)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let mut app = App::new(Run { trial: true, hands_off: true, screens: 0 })?;
    // This fixture needs a desktop where hover preloading is allowed.
    app.st.wins.retain(|w| !is_cs2(&w.exe));
    app.load_mods_from(&crate::mods::examples());
    let local = app.st.mods.find("counter").unwrap().slot;
    let remote = app.st.mods.find("web-example").unwrap().slot;
    let at = At { slot: Slot::Bar(Island::Pill), monitor: app.screens[0].m.id, from: Rect::default(), x: 0., y: 0. };
    let wait = |app: &mut App, n: u16, label: &str, visible: bool| -> Result<ICoreWebView2> {
        for s in &mut app.screens {
            s.refresh(&app.st, app.motion, &app.shown, views::topic::ALL)?
        }
        let until = Instant::now() + Duration::from_secs(15);
        loop {
            unsafe {
                let mut m = MSG::default();
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
            }
            while let Some(e) = win::next() {
                if let win::Ev::ModWeb(g, a) = e {
                    app.mod_web_event(g, a)
                }
            }
            app.poll_mods();
            app.sync_mod_web();
            let entry = app.st.mods.get(n).unwrap();
            assert!(
                app.st.web_errors.is_empty() && entry.active && Instant::now() < until,
                "panel {} failed {:?} {:?} {:?}",
                n,
                entry.error,
                entry.view,
                app.web_panel.0.as_ref().map(|p| (p.phase.get(), p.visible.get()))
            );
            if let Some(p) = app.web_panel.0.as_ref().filter(|p| p.phase.get() == Phase::Ready && p.visible.get() == visible && entry.view.label == label) {
                let web = unsafe { p.controller().unwrap().CoreWebView2()? };
                let mut muted = BOOL::default();
                unsafe { web.cast::<ICoreWebView2_8>()?.IsMuted(&mut muted)? };
                assert_eq!(muted.as_bool(), !visible);
                return Ok(web);
            }
            std::thread::sleep(Duration::from_millis(8));
        }
    };
    app.mods_action(Action::Toggle(local), at);
    app.screens[0].refresh(&app.st, app.motion, &app.shown, views::topic::ALL)?;
    let pill = app.screens[0].surface(Slot::Bar(Island::Pill)).unwrap();
    let button = pill.page.out.spots.iter().find(|s| matches!(s.act, Act::Mod(Action::Click(n)) if n == local)).unwrap().r;
    app.point(0, Some((pill.rect.x + button.cx(), pill.rect.y + button.cy())));
    assert!(app.waiting(Tick::ModPrime));
    assert!(!app.waiting(Tick::MusicPrime));
    app.set(|c| c.general.resource_mode = smooth_core::config::ResourceMode::Performance);
    app.hover_mod();
    app.prime_mod();
    assert!(!app.waiting(Tick::ModPrime) && app.st.mods.hover.is_none() && app.web_panel.0.is_none(), "hover started a mod in Performance mode");
    app.set(|c| c.general.resource_mode = smooth_core::config::ResourceMode::Balanced);
    app.hover_mod();
    assert!(app.waiting(Tick::ModPrime));
    app.prime_mod();
    let hidden = wait(&mut app, local, "0", false)?;
    let generation = app.web_panel.0.as_ref().unwrap().extension.get().unwrap().generation;
    app.mod_web_event(generation, Some("add".into()));
    app.mods_action(Action::Click(local), at);
    let web = wait(&mut app, local, "0", true)?;
    assert_eq!(web, hidden);
    let serializations = |app: &App| app.web_panel.0.as_ref().unwrap().extension.get().unwrap().serializations.get();
    let before = serializations(&app);
    for _ in 0..60 {
        app.sync_mod_web();
    }
    assert_eq!(serializations(&app), before, "unchanged HTML panel serialized state on every frame");
    let old = app.web_panel.0.as_ref().unwrap().extension.get().unwrap().generation;
    unsafe {
        web.ExecuteScript(w!("document.getElementById('plus').click()"), None)?;
    }
    wait(&mut app, local, "1", true)?;
    assert_eq!(serializations(&app), before + 1, "post the updated HTML state exactly once");
    // Middle-click inside the actual child HWND, not just the native title.
    let player = app.web_panel.0.as_ref().unwrap();
    unsafe {
        let point = LPARAM(32 | 32 << 16);
        if player.live.get().is_some() {
            for msg in [WM_MBUTTONDOWN, WM_MBUTTONUP] {
                SendMessageW(player.hwnd, msg, Some(WPARAM(0)), Some(point));
            }
        } else {
            SendMessageW(player.hwnd, WM_PARENTNOTIFY, Some(WPARAM(WM_MBUTTONDOWN as usize)), Some(point));
        }
    }
    while let Some(e) = win::next() {
        app.input(e);
    }
    let what = What::Widget(Island::Mod(local));
    let slot = app.shown.pin_for(&what).expect("WebView swallowed the middle click").slot;
    app.screens[0].refresh(&app.st, app.motion, &app.shown, views::topic::ALL)?;
    app.poll_mods();
    app.sync_mod_web();
    assert!(app.panel().is_none());
    app.mod_web_event(old, Some(String::new()));
    assert!(app.shown.pin_for(&what).is_some());
    app.mod_web_event(old, Some("add".into()));
    let end = Instant::now() + Duration::from_secs(3);
    while app.st.mods.get(local).unwrap().view.label != "2" {
        app.poll_mods();
        assert!(Instant::now() < end, "detachment interrupted the running mod");
        std::thread::sleep(Duration::from_millis(8));
    }
    // A native menu above a pinned WebView must receive the pointer.
    let panel = app.screens[0].surface(slot).unwrap().rect;
    let child = app.pinned_web[&local].0.as_ref().unwrap().hwnd;
    for desktop in [true, false] {
        app.desktop_pin(slot, desktop);
        app.screens[0].refresh(&app.st, app.motion, &app.shown, views::topic::ALL)?;
        app.sync_mod_web();
        let parent = app.screens[0].input_for(slot);
        assert_eq!(parent != app.screens[0].input, desktop);
        assert_eq!(unsafe { GetParent(child)? }, smooth_platform::util::hwnd(parent));
        app.screens[0].release_empty_desktop();
        assert_eq!(app.pinned_web[&local].0.as_ref().unwrap().hwnd, child);
    }
    let inside_child = |x: i32, y: i32| unsafe {
        use windows::Win32::Graphics::Gdi::*;
        let region = CreateRectRgn(0, 0, 0, 0);
        let _ = GetWindowRgn(child, region);
        let hit = PtInRegion(region, x, y).as_bool();
        let _ = DeleteObject(region.into());
        hit
    };
    app.open_menu(What::Menu(crate::state::Menu::Bar), at.monitor, panel.cx(), panel.cy());
    app.screens[0].refresh(&app.st, app.motion, &app.shown, views::topic::ALL)?;
    app.sync_mod_web();
    let screen = &app.screens[0];
    let menu = screen.surface(Slot::Menu).unwrap().rect;
    let body = views::extensions::body(panel);
    let x = ((menu.x.max(body.x) + menu.right().min(body.right())) / 2. - body.x) * screen.scale;
    let y = ((menu.y.max(body.y) + menu.bottom().min(body.bottom())) / 2. - body.y) * screen.scale;
    assert!(!inside_child(x as i32, y as i32), "a hidden web control can intercept the menu");
    app.close_menu();
    app.screens[0].refresh(&app.st, app.motion, &app.shown, views::topic::ALL)?;
    app.sync_mod_web();
    assert!(inside_child(x as i32, y as i32));
    app.close_pinned(slot);
    app.poll_mods();
    app.sync_mod_web();
    assert!(app.web_panel.0.is_none());
    app.mods_action(Action::Toggle(remote), at);
    assert_eq!(app.st.mods.confirm, Some(remote));
    app.mods_action(Action::Grant(remote, "stale".into()), at);
    assert!(!app.st.mods.get(remote).unwrap().active);
    app.mods_action(Action::Grant(remote, app.st.mods.get(remote).unwrap().package.digest.clone()), at);
    let mut ctx = app.screens[0].ctx;
    ctx.w = 1920.;
    ctx.h = 1080.;
    assert_eq!(views::extensions::size(&app.st, ctx, remote), (720., 440.));
    assert_eq!(views::extensions::size(&app.st, ctx, local), (640., 510.));
    ctx.w = 624.;
    ctx.h = 360.;
    let (w, h) = views::extensions::size(&app.st, ctx, remote);
    assert!(w < ctx.w && h < ctx.h);
    app.screens[0].refresh(&app.st, app.motion, &app.shown, views::topic::ALL)?;
    let capsule = app.screens[0].island(Island::Mod(remote)).unwrap();
    app.point(0, Some((capsule.cx(), capsule.cy())));
    app.prime_mod();
    assert!(app.web_panel.0.is_some());
    app.point(0, None);
    assert!(app.web_panel.0.is_none());
    app.point(0, Some((capsule.cx(), capsule.cy())));
    app.prime_mod();
    let hidden = wait(&mut app, remote, "Example", false)?;
    app.mods_action(Action::Click(remote), at);
    let external = wait(&mut app, remote, "Example", true)?;
    assert_eq!(hidden, external);
    unsafe {
        let mut enabled = BOOL::default();
        external.Settings()?.IsWebMessageEnabled(&mut enabled)?;
        assert!(!enabled.as_bool());
        let mut title = PWSTR::null();
        external.DocumentTitle(&mut title)?;
        assert_eq!(util::take(title), "External");
    }
    app.close(false);
    app.sync_mod_web();
    app.mods_action(Action::Revoke(remote), at);
    assert!(!app.st.mods.get(remote).unwrap().active && app.st.cfg.mods["web-example"].grant.is_empty());
    app.mods_action(Action::Click(local), at);
    wait(&mut app, local, "2", true)?;
    let current = app.web_panel.0.as_ref().unwrap().extension.get().unwrap().generation;
    assert_ne!(old, current);
    app.mod_web_event(old, Some(String::new()));
    assert_eq!(app.panel(), Some(&What::Widget(Island::Mod(local))));
    app.mod_web_event(current, Some(String::new()));
    app.sync_mod_web();
    assert!(app.web_panel.0.is_none());
    app.point(0, None);
    app.st.cfg.bar.floating_panels = true;
    app.open(What::Home(Island::Status), Some(at.monitor), None);
    app.screens[0].refresh(&app.st, app.motion, &app.shown, views::topic::ALL)?;
    let home = app.screens[0].surface(Slot::Pop).unwrap();
    let shortcut = home.page.out.spots.iter().find(|s| matches!(s.act, Act::Mod(Action::Click(n)) if n == local)).unwrap().r;
    app.point(0, Some((home.rect.x + shortcut.cx(), home.rect.y + shortcut.cy())));
    assert!(app.waiting(Tick::ModPrime));
    app.prime_mod();
    assert!(app.web_panel.0.is_some() && app.panel() == Some(&What::Home(Island::Status)));
    app.mods_action(Action::Option(local, "preload".into()), at);
    assert!(app.web_panel.0.is_none() && app.st.mods.hover.is_none());
    Ok(())
}
