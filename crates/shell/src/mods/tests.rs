use super::*;
use crate::acts::At;
use crate::app::Run;
use crate::overlay::Slot;
use crate::state::{Act, Page};
use crate::win::{Button, Ev};
use smooth_core::Rect;
use std::path::Path;
use windows::Win32::System::WinRT::*;

fn source() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn profile_keeps_custom_mod_settings_and_position_across_release_folders() {
    let profile = std::env::temp_dir().join(format!("sloy-mod-upgrade-{}", std::process::id()));
    let v1 = profile.join("old");
    let v2 = profile.join("new");
    std::fs::create_dir_all(&v2).unwrap();
    package::install(&source().join("examples/mods"), &v1).unwrap();
    let original = Package::load(&v1.join("window-tools")).unwrap();
    let mut cfg = Config::parse("[bar]\norder=['apps','pill','status']");
    let mut pref = Preference { enabled: true, grant: original.digest.clone(), position: Some(1), ..Default::default() };
    pref.options.insert("preload".into(), false);
    cfg.mods.insert("window-tools".into(), pref);
    let scan = |cfg: &mut Config, dir: &Path| {
        let (items, errors) = package::catalog(cfg, dir, &profile);
        assert!(errors.is_empty(), "{errors:?}");
        Registry::from_packages(cfg, items, errors)
    };
    let reg = scan(&mut cfg, &v1);
    let slot = reg.find("window-tools").unwrap().slot;
    assert!(cfg.mods["window-tools"].in_profile);
    cfg.bar.order.retain(|i| *i != Island::Mod(slot));
    cfg.bar.order.insert(1, Island::Mod(slot));
    cfg.bar.bare_mods.push("window-tools".into());
    let file = profile.join("config.toml");
    cfg.save(&file).unwrap();
    let mut cfg = Config::load(&file);
    // A new release has a different slot ordering and no custom packages.
    std::fs::rename(profile.join("mods/counter"), profile.join("removed-counter")).unwrap();
    let mut reg = scan(&mut cfg, &v2);
    let m = reg.items.iter_mut().find(|m| m.id() == "window-tools").unwrap();
    assert_ne!(m.slot, slot);
    assert_eq!(cfg.bar.order[1], Island::Mod(m.slot));
    assert_eq!(cfg.bar.bare_mods, ["window-tools"]);
    let p = &cfg.mods["window-tools"];
    assert!(p.enabled && !m.option("preload"));
    m.start(p).unwrap();
    assert!(m.active && m.js.is_none());
    assert_eq!(m.package.digest, original.digest);
    let restored = m.slot;
    let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: smooth_core::config::Lang::En, accent: None };
    let mut st = crate::state::State::new(cfg.clone(), look);
    st.mods = reg;
    assert!(st.bar_island(0, Island::Mod(restored)));
    assert!(!st.bar_background(0, Island::Mod(restored)));
    assert!(st.bar_background(0, Island::Apps));
    st.cfg.bar.hidden_mods.push("window-tools".into());
    assert!(!st.bar_island(0, Island::Mod(restored)));
    std::fs::write(profile.join("mods/window-tools/main.js"), "function onEvent() {}").unwrap();
    let mut again = scan(&mut cfg, &v1);
    assert!(again.find("counter").is_none());
    let changed = again.items.iter_mut().find(|m| m.id() == "window-tools").unwrap();
    assert!(changed.start(&cfg.mods["window-tools"]).is_err());
    assert!(!changed.active && changed.js.is_none());
}

#[test]
fn discovery_never_launches_packages_or_drops_a_saved_position() {
    let mut cfg = Config::parse("[bar]\norder=['apps','ai','pill','status']\n[mods.focus]\nenabled=true\nposition=2");
    let r = Registry::scan(&mut cfg, &source().join("mods"));
    let idx = r.find("focus").unwrap().slot;
    assert!(!r.enabled("focus"));
    assert_eq!(cfg.bar.order[2], Island::Mod(idx));
    assert_eq!(cfg.bar.order[3], Island::Pill);
    let _ = Registry::scan(&mut cfg, &source().join("examples/mods"));
    assert_eq!(cfg.mods["focus"].position, Some(2));
    assert!(cfg.mods["focus"].slot.is_none());
    let r = Registry::scan(&mut cfg, &source().join("mods"));
    assert_eq!(cfg.bar.order[2], Island::Mod(r.find("focus").unwrap().slot));
}
#[test]
fn example_panels_are_available_to_third_parties() {
    let mut cfg = Config::default();
    let r = Registry::scan(&mut cfg, &source().join("examples/mods"));
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let local = r.find("counter").unwrap();
    assert!(local.package.html.as_ref().unwrap().contains("chrome.webview"));
    assert!(!local.needs_grant());
    assert!(r.find("web-example").unwrap().needs_grant());
}

#[test]
fn window_buttons_are_bound_to_the_grant_and_current_view() {
    let mut cfg = Config::default();
    let mut reg = Registry::scan(&mut cfg, &source().join("examples/mods"));
    let slot = reg.find("window-tools").unwrap().slot;
    let view: View = serde_json::from_value(json!({"buttons":[{"id":"left","window":"snap-left"}]})).unwrap();
    assert!(reg.find("counter").unwrap().validate_view(&view).is_err());
    assert!(serde_json::from_value::<View>(json!({"buttons":[{"id":"bad","window":"close"}]})).is_err());
    assert!(serde_json::from_value::<View>(json!({"window":"maximize"})).is_err());
    let m = &mut reg.items[slot as usize];
    let p = cfg.mods.get_mut("window-tools").unwrap();
    assert!(m.needs_grant() && m.start(p).is_err());
    p.enabled = true;
    p.grant = m.package.digest.clone();
    m.start(p).unwrap();
    assert!(m.active && m.preload() && m.js.is_none());
    m.validate_view(&view).unwrap();
    m.view = view;
    assert!(m.allows_window_button(p, "left", WindowAction::SnapLeft));
    assert!(!m.allows_window_button(p, "left", WindowAction::Maximize));
    assert!(!m.allows_window_button(p, "right", WindowAction::SnapLeft));
    let mut too_many = View::default();
    for i in 0..7 {
        too_many.buttons.push(super::Button { id: format!("b{i}"), label: "Example".into(), window: None });
    }
    assert!(m.validate_view(&too_many).is_err());
    p.grant.clear();
    assert!(!m.allows_window_button(p, "left", WindowAction::SnapLeft));
    assert!(m.wake(p).is_err() && m.js.is_none());
}

#[test]
#[ignore = "runs the isolated worker, helper and native panel on a Windows desktop"]
fn mods_hover_and_native_window_buttons() -> windows::core::Result<()> {
    let profile = smooth_platform::util::data_dir();
    assert!(std::env::var_os("SMOOTH_HOME").is_some() && !profile.exists());
    assert!(std::env::var_os("SMOOTH_TEST_WORKER").is_some());
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        windows::Win32::System::Ole::OleInitialize(None)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let mut app = App::new(Run { trial: true, hands_off: true, screens: 0 })?;
    let root = profile.join("fixture");
    let lazy = root.join("lazy");
    std::fs::create_dir_all(lazy.join("bin"))?;
    std::fs::copy(std::env::var_os("SMOOTH_TEST_BRIDGE").unwrap(), lazy.join("bin/reader.exe"))?;
    std::fs::write(lazy.join("mod.toml"), "api=1\nid='lazy'\nversion='1'\nname='Lazy'\nplacement='right'\nactivation='hover'\nhelper='reader.exe'")?;
    std::fs::write(
        lazy.join("main.js"),
        r#"
        let visits = 0;
        function onEvent(e) {
            if (e.type === "preload") { visits++; return {helper:"read"}; }
            if (e.type === "helper") return {label:"read" + visits + "-" + e.data.status};
            if (e.type === "preload-cancel" || e.type === "panel-open") return {label:e.type};
        }
    "#,
    )?;
    app.st.cfg.bar.order = vec![Island::Apps, Island::Pill, Island::Status];
    app.load_mods_from(&root);
    let at = At { slot: Slot::Sheet, monitor: app.screens[0].m.id, from: Rect::default(), x: 0., y: 0. };
    let grant = |app: &mut App, n| {
        app.mods_action(Action::Toggle(n), at);
        assert_eq!(app.st.mods.confirm, Some(n));
        app.mods_action(Action::Grant(n, app.st.mods.get(n).unwrap().package.digest.clone()), at);
        assert!(app.st.mods.get(n).unwrap().active && app.st.mods.get(n).unwrap().js.is_none());
    };
    let draw = |app: &mut App| app.screens[0].refresh(&app.st, app.motion, &app.shown, topic::ALL);
    let hover = |app: &mut App, n| {
        let r = app.screens[0].island(Island::Mod(n)).unwrap();
        app.point(0, Some((r.cx(), r.cy())));
    };
    let wait = |app: &mut App, n, expected: &str| {
        let end = Instant::now() + Duration::from_secs(5);
        loop {
            app.poll_mods();
            let m = app.st.mods.get(n).unwrap();
            assert!(m.active && Instant::now() < end, "{:?} {:?}", m.error, m.view);
            if m.view.label == expected || (expected == "buttons" && m.view.buttons.len() == 6) {
                break;
            }
            std::thread::sleep(Duration::from_millis(8));
        }
    };
    let slot = app.st.mods.find("lazy").unwrap().slot;
    grant(&mut app, slot);
    draw(&mut app)?;
    // App::new sees real desktop windows even in a hands-off session. Exercise
    // the in-game guard, then model a desktop without CS2 for the preload test.
    app.st.wins.push(wins::Win { hwnd: 0, title: String::new(), aumid: String::new(), exe: "cs2.exe".into(), pid: 0, minimized: true, monitor: at.monitor });
    hover(&mut app, slot);
    assert!(!app.waiting(Tick::ModPrime));
    app.point(0, None);
    app.st.wins.retain(|w| !wins::is_cs2(&w.exe));
    hover(&mut app, slot);
    assert!(app.waiting(Tick::ModPrime));
    app.point(0, None);
    app.prime_mod();
    assert!(!app.waiting(Tick::ModPrime));
    let m = app.st.mods.get(slot).unwrap();
    assert!(m.helper.is_none() && m.js.is_none());
    hover(&mut app, slot);
    app.prime_mod();
    app.prime_mod();
    wait(&mut app, slot, "read1-ready");
    assert!(app.panel().is_none());
    let pid = app.st.mods.get(slot).unwrap().helper.as_ref().unwrap().pid();
    app.point(0, None);
    wait(&mut app, slot, "preload-cancel");
    hover(&mut app, slot);
    app.prime_mod();
    wait(&mut app, slot, "read2-ready");
    app.mods_action(Action::Click(slot), at);
    app.point(0, None);
    wait(&mut app, slot, "panel-open");
    assert_eq!(app.st.mods.get(slot).unwrap().helper.as_ref().unwrap().pid(), pid);
    app.close(false);
    app.mods_action(Action::Revoke(slot), at);
    assert!(crate::guard::ended(pid, Duration::from_secs(2)));
    app.load_mods_from(&examples());
    let n = app.st.mods.find("window-tools").unwrap().slot;
    grant(&mut app, n);
    app.mods_action(Action::Option(n, "preload".into()), at);
    draw(&mut app)?;
    hover(&mut app, n);
    app.prime_mod();
    assert!(!app.waiting(Tick::ModPrime) && app.st.mods.get(n).unwrap().js.is_none());
    app.mods_action(Action::Click(n), at);
    wait(&mut app, n, "buttons");
    draw(&mut app)?;
    let panel = app.screens[0].surface(Slot::Bar(Island::Mod(n))).unwrap();
    let buttons: Vec<_> = panel.page.out.spots.iter().filter(|s| matches!(s.act, Act::Mod(Action::Window(..)))).collect();
    assert_eq!(buttons.len(), 6);
    assert!(buttons[0].r.bottom() < buttons[3].r.y && buttons[5].r.bottom() < panel.rect.h);
    // Hands-off sessions have no target. A stale command must do nothing.
    assert!(app.st.mods.target.is_none());
    app.mods_action(Action::Window(n, "left".into(), WindowAction::Maximize), at);
    assert!(app.st.toast.is_none());
    app.mods_action(Action::Window(n, "left".into(), WindowAction::SnapLeft), at);
    assert!(app.st.toast.is_some() && app.panel().is_some());
    app.mods_action(Action::Revoke(n), at);
    assert!(app.panel().is_none() && !app.st.mods.get(n).unwrap().active);
    Ok(())
}

#[test]
#[ignore = "runs the built JS host in an isolated profile on a Windows desktop"]
fn mods_live_toggle_drag_and_preserve_music() -> windows::core::Result<()> {
    let root = std::path::PathBuf::from(std::env::var_os("SMOOTH_TEST_MODS").unwrap());
    assert!(std::env::var_os("SMOOTH_TEST_WORKER").is_some());
    let profile = smooth_platform::util::data_dir();
    assert!(std::env::var_os("SMOOTH_HOME").is_some() && !profile.exists());
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        windows::Win32::System::Ole::OleInitialize(None)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let mut app = App::new(Run { trial: true, hands_off: true, screens: 0 })?;
    app.st.cfg.bar.order = vec![Island::Apps, Island::Pill, Island::Status];
    app.load_mods_from(&root);
    assert!(app.st.mods.errors.is_empty(), "{:?}", app.st.mods.errors);
    let music = app.st.mods.find(MUSIC).unwrap().slot;
    let focus = app.st.mods.find("focus").unwrap().slot;
    let at = At { slot: Slot::Sheet, monitor: app.screens[0].m.id, from: Rect::default(), x: 0., y: 0. };
    let draw = |app: &mut App| -> windows::core::Result<()> {
        for s in &mut app.screens {
            s.refresh(&app.st, app.motion, &app.shown, topic::ALL)?
        }
        Ok(())
    };
    let wait = |app: &mut App, expected: &str| {
        let end = Instant::now() + Duration::from_secs(5);
        while label(&app.st, focus) != expected {
            app.poll_mods();
            let m = app.st.mods.get(focus).unwrap();
            assert!(m.active && Instant::now() < end, "{:?} {:?}", m.error, m.view);
            std::thread::sleep(Duration::from_millis(8));
        }
    };
    app.open(What::Settings(Page::Mods), Some(at.monitor), None);
    draw(&mut app)?;
    assert!(app.panel() == Some(&What::Settings(Page::Mods)));
    app.mods_action(Action::Toggle(focus), at);
    wait(&mut app, "25:00");
    app.mods_action(Action::Option(focus, "short".into()), at);
    wait(&mut app, "5:00");
    app.close(false);
    draw(&mut app)?;
    let pill_has_star = |app: &App| app.screens[0].surface(Slot::Bar(Island::Pill)).unwrap().page.out.spots.iter().any(|s| matches!(s.act, Act::Open(What::Music)));
    assert!(pill_has_star(&app));
    let s = &app.screens[0];
    let island = Island::Mod(focus);
    let start = s.island(island).unwrap();
    let h = s.input;
    let px = |x: f32| (x * s.scale).round() as i32;
    let (x, y, to) = (px(start.cx()), px(start.cy()), px(s.island(Island::Apps).unwrap().cx() - 60.));
    app.input(Ev::Press(h, Button::Left, x, y));
    app.input(Ev::Move(h, to, y));
    draw(&mut app)?;
    assert!(app.shown.held.is_some());
    app.input(Ev::Release(h, Button::Left, to, y));
    draw(&mut app)?;
    assert_eq!(app.st.cfg.bar.order[0], island);
    app.mods_action(Action::Click(focus), at);
    draw(&mut app)?;
    assert_eq!(app.panel(), Some(&What::Widget(island)));
    assert!(app.screens[0].surface(Slot::Bar(island)).unwrap().page.out.spots.iter().any(|s| matches!(s.act, Act::Mod(Action::Button(..)))));
    app.poll_mods();
    assert!(app.st.mods.get(focus).unwrap().panel_open);
    let panel = app.screens[0].surface(Slot::Bar(island)).unwrap();
    let (x, y) = (panel.rect.cx() * app.screens[0].scale, panel.rect.cy() * app.screens[0].scale);
    app.input(Ev::Press(h, Button::Middle, x as i32, y as i32));
    app.input(Ev::Release(h, Button::Middle, x as i32, y as i32));
    draw(&mut app)?;
    app.poll_mods();
    let slot = app.shown.pin_for(&What::Widget(island)).unwrap().slot;
    assert!(app.st.mods.get(focus).unwrap().panel_open);
    assert!(app.screens[0].surface(slot).unwrap().page.out.spots.iter().any(|s| matches!(s.act, Act::Mod(Action::Button(..)))));
    app.load_mods_from(&root);
    draw(&mut app)?;
    assert_eq!(app.shown.pin_for(&What::Widget(island)).map(|p| p.slot), Some(slot));
    app.close_pinned(slot);
    app.poll_mods();
    assert!(!app.st.mods.get(focus).unwrap().panel_open);
    app.mods_action(Action::Toggle(focus), at);
    app.mods_action(Action::Toggle(music), at);
    draw(&mut app)?;
    assert!(!pill_has_star(&app));
    assert!(app.screens[0].island(island).is_none());
    assert!(app.st.cfg.bar.order.contains(&Island::Pill));
    app.hover_music(true);
    assert!(!app.waiting(Tick::MusicPrime));
    app.save();
    let mut restored = Config::load(&profile.join("config.toml"));
    assert!(!restored.mods[MUSIC].enabled);
    assert_eq!(restored.mods["focus"].position, Some(0));
    let reg = Registry::scan(&mut restored, &root);
    assert_eq!(restored.bar.order[0], Island::Mod(reg.find("focus").unwrap().slot));
    app.mods_action(Action::Toggle(music), at);
    app.mods_action(Action::Toggle(focus), at);
    wait(&mut app, "5:00");
    draw(&mut app)?;
    assert!(pill_has_star(&app));
    assert!(app.screens[0].island(island).is_some());
    app.load_mods_from(&root);
    assert_eq!(label(&app.st, focus), "5:00");
    Ok(())
}

#[test]
#[ignore = "uses the isolated JS worker and a local test helper"]
fn mod_worker_timeout_and_approval() -> windows::core::Result<()> {
    let profile = smooth_platform::util::data_dir();
    assert!(std::env::var_os("SMOOTH_HOME").is_some() && !profile.exists());
    assert!(std::env::var_os("SMOOTH_TEST_WORKER").is_some());
    let fake = std::env::var_os("SMOOTH_TEST_BRIDGE").unwrap();
    let dir = profile.join("fixture");
    let fixture = dir.join("fixture");
    std::fs::create_dir_all(fixture.join("bin"))?;
    std::fs::copy(fake, fixture.join("bin/test-helper.exe"))?;
    std::fs::write(fixture.join("mod.toml"), "api=1\nid='fixture'\nversion='1'\nname='Helper fixture'\nplacement='right'\nhelper='test-helper.exe'")?;
    std::fs::write(fixture.join("main.js"), "function onEvent(e){if(e.type==='start')return {helper:'read'}; if(e.type==='helper')return {label:e.data.status};}")?;
    let stalled = dir.join("stalled");
    std::fs::create_dir_all(&stalled)?;
    std::fs::write(stalled.join("mod.toml"), "api=1\nid='stalled'\nversion='1'\nname='Stalled'\nplacement='right'")?;
    std::fs::write(stalled.join("main.js"), "function onEvent(){while(true){}}")?;
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        windows::Win32::System::Ole::OleInitialize(None)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let mut app = App::new(Run { trial: true, hands_off: true, screens: 0 })?;
    app.load_mods_from(&dir);
    let at = At { slot: Slot::Sheet, monitor: app.screens[0].m.id, from: Rect::default(), x: 0., y: 0. };
    let slot = app.st.mods.find("fixture").unwrap().slot;
    let wait = app.st.mods.find("stalled").unwrap().slot;
    app.mods_action(Action::Toggle(wait), at);
    let stalled_pid = app.st.mods.get(wait).unwrap().js.as_ref().unwrap().pid();
    app.mods_action(Action::Toggle(slot), at);
    assert_eq!(app.st.mods.confirm, Some(slot));
    assert!(app.st.mods.get(slot).unwrap().helper.is_none());
    app.mods_action(Action::Grant(slot, app.st.mods.get(slot).unwrap().package.digest.clone()), at);
    assert!(app.st.mods.get(slot).unwrap().helper.is_some());
    for screen in &mut app.screens {
        screen.refresh(&app.st, app.motion, &app.shown, topic::ALL)?
    }
    let start = Instant::now();
    loop {
        app.poll_mods();
        let entry = app.st.mods.get(slot).unwrap();
        assert!(entry.active && start.elapsed() < Duration::from_secs(8), "{:?} {:?}", entry.error, entry.view);
        if entry.view.label == "ready" && !app.st.mods.get(wait).unwrap().active {
            break;
        }
        std::thread::sleep(Duration::from_millis(12));
    }
    assert!(crate::guard::ended(stalled_pid, Duration::from_secs(2)), "stalled JS worker survived");
    assert!(app.st.mods.get(wait).unwrap().error.as_deref().is_some_and(|e| e.contains("не отвечает")));
    let bridge_pid = app.st.mods.get(slot).unwrap().helper.as_ref().unwrap().pid();
    app.mods_action(Action::Revoke(slot), at);
    assert!(crate::guard::ended(bridge_pid, Duration::from_secs(2)), "bridge survived revoke");
    assert!(app.st.mods.get(slot).unwrap().helper.is_none());
    assert!(!app.st.mods.enabled("fixture") && app.st.cfg.mods["fixture"].grant.is_empty());
    app.mods_action(Action::Toggle(slot), at);
    assert_eq!(app.st.mods.confirm, Some(slot));
    Ok(())
}

#[test]
fn spotify_package_cannot_override_a_profile_or_start_a_worker() {
    let source = source().join("mods");
    let mut cfg = Config::parse("");
    Registry::scan(&mut cfg, &source);
    assert!(cfg.mods[MUSIC].enabled && !cfg.mods[SPOTIFY].enabled);
    cfg.mods.get_mut(SPOTIFY).unwrap().enabled = true;
    cfg.mods.get_mut(MUSIC).unwrap().options.insert("home".into(), false);
    let mut reg = Registry::scan(&mut cfg, &source);
    assert!(!cfg.mods[MUSIC].enabled && !cfg.mods[MUSIC].options["home"]);
    let player = reg.items.iter_mut().find(|m| m.id() == SPOTIFY).unwrap();
    player.start(&cfg.mods[SPOTIFY]).unwrap();
    assert!(player.js.is_none() && player.helper.is_none());
    assert!(reg.spotify() && reg.music() && !reg.music_option("preload") && reg.music_option("home"));
    let root = std::env::temp_dir().join(format!("layers-spotifast-manifest-{}", std::process::id()));
    let folder = root.join(SPOTIFY);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::copy(source.join(SPOTIFY).join("mod.toml"), folder.join("mod.toml")).unwrap();
    std::fs::write(folder.join("main.js"), "function onEvent() {}").unwrap();
    assert!(Package::load(&folder).is_err());
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn mod_gallery_offline_and_disabled() {
    let offers = gallery::offers();
    assert_eq!(offers.len(), 3);
    let mut cfg = Config::default();
    let reg = Registry::scan(&mut cfg, &examples());
    for o in offers {
        let local = reg.find(&o.spec.id).unwrap();
        assert_eq!(local.package.digest, o.digest);
        assert!(!local.active && local.js.is_none());
    }
    assert!(gallery::find("web-example").is_none());
}
#[test]
fn mod_gallery_routes() {
    let mut st =
        State::new(Config::default(), smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: smooth_core::config::Lang::En, accent: None });
    st.palette = true;
    for q in [">моды окна", ">mods windows", ">mody okna"] {
        assert!(matches!(&crate::search::results(&st,q)[0].act, Act::Mod(Action::Details(_,id)) if id=="window-tools"));
    }
}

#[test]
#[ignore = "isolated gallery, live JS worker and native controls"]
fn mod_gallery_live_cycle() -> windows::core::Result<()> {
    let profile = smooth_platform::util::data_dir();
    assert!(!profile.exists() && std::env::var_os("SMOOTH_TEST_WORKER").is_some());
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        windows::Win32::System::Ole::OleInitialize(None)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let mut app = App::new(Run { trial: true, hands_off: true, screens: 0 })?;
    std::fs::create_dir_all(&profile)?;
    app.load_mods();
    let at = At { slot: Slot::Sheet, monitor: app.screens[0].m.id, from: Rect::default(), x: 0., y: 0. };
    app.st.cfg.look.animations = false;
    app.st.palette = true;
    let open = crate::search::results(&app.st, ">моды")[0].act.clone();
    app.act(open, at);
    app.settle();
    let h = app.screens.iter().find(|s| s.m.id == app.st.monitor).unwrap().input;
    let details = crate::uia::test_control(h, smooth_core::i18n::tr("Details"));
    app.asked(h, details, crate::uia::Ask::Focus);
    app.asked(h, details, crate::uia::Ask::Press);
    app.settle();
    assert_eq!(app.st.mods.detail.as_deref(), Some("window-tools"));
    app.asked(h, details, crate::uia::Ask::Press);
    assert!(app.st.mods.find("window-tools").is_none());
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_ESCAPE, VK_RETURN, VK_TAB};
    app.input(Ev::Key(VK_RETURN.0));
    assert!(app.st.mods.find("window-tools").is_none());
    app.input(Ev::Key(VK_TAB.0));
    app.input(Ev::Key(VK_ESCAPE.0));
    assert!(app.st.mods.detail.is_none());
    app.st.palette = true;
    for (id, term) in [("window-tools", "окна"), ("stopwatch", "секундомер"), ("counter", "счётчик")] {
        let action = crate::search::results(&app.st, &format!(">моды {term}"))[0].act.clone();
        app.act(action, at);
        assert_eq!(app.st.mods.detail.as_deref(), Some(id));
        assert!(app.st.mods.find(id).is_none());
        let digest = gallery::find(id).unwrap().digest.clone();
        app.mods_action(Action::Install(app.st.mods.generation, id.into(), digest.clone()), at);
        let m = app.st.mods.find(id).unwrap();
        let n = m.slot;
        assert!(!m.active && m.js.is_none() && app.st.cfg.mods[id].grant.is_empty());
        println!("{id}: selected by >моды {term}, installed disabled, no worker or grant");
        app.mods_action(Action::Toggle(n), at);
        if id == "window-tools" {
            app.settle();
            let cancel = crate::uia::test_control(h, smooth_core::i18n::tr("Cancel"));
            app.asked(h, cancel, crate::uia::Ask::Press);
            assert!(app.st.mods.confirm.is_none());
            assert!(!app.st.mods.get(n).unwrap().active && app.st.mods.worker_pids().count() == 0);
            app.mods_action(Action::Toggle(n), at);
            app.mods_action(Action::Grant(n, digest), at);
            assert!(app.st.mods.get(n).unwrap().active);
            app.mods_action(Action::Revoke(n), at);
            assert!(app.st.cfg.mods[id].grant.is_empty());
            println!("window-tools: UIA denial, explicit approval, enabled, revoked");
        } else {
            app.mods_action(Action::Button(n, if id == "counter" { "add" } else { "toggle" }.into()), at);
            if id == "stopwatch" {
                app.mods_action(Action::Button(n, "lap".into()), at);
            }
            for _ in 0..150 {
                app.poll_mods();
                if app.st.mods.get(n).unwrap().js.is_some() && !app.st.mods.get(n).unwrap().view.label.is_empty() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            let pid = app.st.mods.get(n).unwrap().js.as_ref().unwrap().pid();
            app.load_mods();
            assert_eq!(app.st.mods.find(id).unwrap().js.as_ref().unwrap().pid(), pid);
            println!("{id}: enabled, action sent, same worker after rescan");
        }
        app.st.palette = true;
    }
    app.save();
    let saved = Config::load(&profile.join("config.toml"));
    assert!(saved.mods["stopwatch"].enabled && saved.mods["counter"].enabled && !saved.mods["window-tools"].enabled);
    let worker = app.st.mods.find("counter").unwrap().js.as_ref().unwrap().pid();
    let manage = |app: &mut App, id: &str, op| {
        let generation = app.st.mods.generation;
        for confirm in [false, true] {
            app.mods_action(Action::Manage(generation, id.into(), op, confirm), at);
        }
        assert!(app.st.mods.notice.is_none(), "{:?}", app.st.mods.notice);
    };
    let stale = app.st.mods.bind(app.st.mods.find("window-tools").unwrap(), Action::Toggle(app.st.mods.find("window-tools").unwrap().slot));
    manage(&mut app, "window-tools", library::Op::Remove);
    app.load_mods();
    assert!(app.st.mods.find("window-tools").is_none());
    app.mods_action(stale, at);
    assert!(app.st.mods.confirm.is_none());
    manage(&mut app, "window-tools", library::Op::Return);
    assert!(!app.st.mods.find("window-tools").unwrap().active && app.st.cfg.mods["window-tools"].grant.is_empty());
    use std::io::Write;
    for id in ["demo-clock", "demo-second"] {
        for v in ["1.0.0", "1.1.0"] {
            let path = profile.join("Тест обновления.zip");
            let mut writer = zip::ZipWriter::new(std::fs::File::create(&path)?);
            let options = zip::write::SimpleFileOptions::default();
            let upgrade = v == "1.1.0";
            writer.start_file("mod.toml", options).unwrap();
            write!(writer, "api=1\nid='{id}'\nname='Demo'\nversion='{v}'\nplacement='right'\nmedia={upgrade}\n[settings.compact]\nlabel='Compact'\ndefault=false")?;
            writer.start_file("main.js", options).unwrap();
            writer.write_all(if upgrade { b"throw new Error('test failure')" } else { b"function onEvent(){return {label:'clock'}}" })?;
            writer.finish().unwrap();
            let c = archive::read(&path, &std::sync::atomic::AtomicBool::new(false)).unwrap();
            std::fs::remove_file(path)?;
            let digest = c.record.digest.clone();
            app.st.mods.candidate = Some(Box::new(c));
            if !upgrade {
                app.mods_action(Action::Publish(app.st.mods.operation, digest), at);
                let n = app.st.mods.find(id).unwrap().slot;
                let order = &mut app.st.cfg.bar.order;
                order.retain(|i| *i != Island::Mod(n));
                order.insert(1, Island::Mod(n));
                app.st.cfg.bar.displays.entry("secondary".into()).or_default().quick.mod_ids.push(id.into());
                app.mods_action(Action::Option(n, "compact".into()), at);
                app.mods_action(Action::Toggle(n), at);
                assert!(app.st.mods.find(id).unwrap().active);
            } else {
                let pid = app.st.mods.find(id).unwrap().js.as_ref().unwrap().pid();
                app.mods_action(Action::Manage(app.st.mods.generation, id.into(), library::Op::Replace, false), at);
                app.mods_action(Action::Back, at);
                assert_eq!(app.st.mods.find(id).unwrap().js.as_ref().unwrap().pid(), pid);
                manage(&mut app, id, library::Op::Replace);
                assert!(crate::guard::ended(pid, Duration::from_secs(2)));
                let n = app.st.mods.find(id).unwrap().slot;
                assert!(!app.st.mods.get(n).unwrap().active && app.st.cfg.mods[id].grant.is_empty());
                app.mods_action(Action::Toggle(n), at);
                assert!(app.st.mods.get(n).unwrap().js.is_none());
                app.mods_action(Action::Grant(n, digest), at);
                for _ in 0..200 {
                    app.poll_mods();
                    if app.st.mods.get(n).unwrap().error.is_some() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                assert!(app.st.mods.get(n).unwrap().error.is_some());
                manage(&mut app, id, library::Op::Return);
                assert!(app.st.cfg.mods[id].options["compact"] && app.st.cfg.mods[id].grant.is_empty());
                assert_eq!(app.st.cfg.bar.order[1], Island::Mod(app.st.mods.find(id).unwrap().slot));
                let saved = Config::load(&profile.join("config.toml"));
                assert!(saved.bar.displays["secondary"].quick.mod_ids.iter().any(|key| key == id));
                assert_eq!(saved.mods[id].position, Some(1));
                assert_eq!(app.st.mods.find(id).unwrap().package.spec.version, "1.0.0");
                manage(&mut app, id, library::Op::Purge);
                assert!(app.st.mods.records[id].backup.is_none());
                println!("{id} 1.0.0 -> 1.1.0, rejected JS, restored 1.0.0; compact=true, disabled, backup purged");
            }
        }
    }
    assert_eq!(app.st.mods.find("counter").unwrap().js.as_ref().unwrap().pid(), worker);
    println!("Counter worker preserved, UI Automation stale press rejected.");
    if let Some(bridge) = std::env::var_os("SMOOTH_TEST_BRIDGE") {
        let path = profile.join("fixture.zip");
        let mut writer = zip::ZipWriter::new(std::fs::File::create(&path)?);
        let options = zip::write::SimpleFileOptions::default();
        writer.start_file("mod.toml", options).unwrap();
        writer.write_all(b"api=1\nid='helper-check'\nname='Helper'\nversion='1'\nplacement='right'\nhelper='bridge.exe'")?;
        writer.start_file("main.js", options).unwrap();
        writer.write_all(b"function onEvent(e){if(e.type==='start')return {helper:'read'}; if(e.type==='helper')return {label:e.data.status};}")?;
        writer.start_file("bin/bridge.exe", options).unwrap();
        writer.write_all(&std::fs::read(bridge)?)?;
        writer.finish().unwrap();
        let count = app.st.mods.worker_pids().count();
        let c = archive::read(&path, &std::sync::atomic::AtomicBool::new(false)).unwrap();
        let digest = c.record.digest.clone();
        app.st.mods.candidate = Some(Box::new(c));
        app.mods_action(Action::Publish(app.st.mods.operation, digest.clone()), at);
        let n = app.st.mods.find("helper-check").unwrap().slot;
        app.mods_action(Action::Toggle(n), at);
        app.mods_action(Action::Cancel, at);
        assert_eq!(app.st.mods.worker_pids().count(), count);
        println!("ZIP helper: 0 new processes after preview, install, denial");
        app.mods_action(Action::Toggle(n), at);
        let script = profile.join("mods/helper-check/main.js");
        let original = std::fs::read(&script)?;
        std::fs::write(&script, "function onEvent(){}")?;
        app.mods_action(Action::Grant(n, digest.clone()), at);
        assert!(!app.st.mods.get(n).unwrap().active);
        assert_eq!(app.st.mods.worker_pids().count(), count);
        std::fs::write(script, original)?;
        app.mods_action(Action::Toggle(n), at);
        app.mods_action(Action::Grant(n, digest), at);
        for _ in 0..200 {
            app.poll_mods();
            if app.st.mods.get(n).unwrap().view.label == "ready" {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let m = app.st.mods.get(n).unwrap();
        assert_eq!(m.view.label, "ready");
        let pid = m.helper.as_ref().unwrap().pid();
        app.mods_action(Action::Revoke(n), at);
        assert!(crate::guard::ended(pid, Duration::from_secs(2)));
        println!("ZIP helper: stale grant refused, helper ready after new approval, stopped on revoke");
    }
    Ok(())
}

#[test]
#[ignore = "measure isolated settings navigation, no running mods"]
fn mod_gallery_stress() -> windows::core::Result<()> {
    use windows::Win32::System::{ProcessStatus::*, Threading::*};
    let profile = smooth_platform::util::data_dir();
    assert!(!profile.exists() && std::env::var_os("SMOOTH_TEST_WORKER").is_some());
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        windows::Win32::System::Ole::OleInitialize(None)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let mut app = App::new(Run { trial: true, hands_off: true, screens: 0 })?;
    app.st.cfg.look.animations = false;
    app.load_mods();
    let at = app.keyboard();
    let measure = |app: &App, when: &str| {
        let workers = app.st.mods.worker_pids().count();
        let helpers = app.st.mods.items.iter().filter(|m| m.helper.is_some()).count();
        let web = app.pinned_web.len() + usize::from(app.web_panel.test_has_web());
        let temp = std::env::temp_dir().read_dir().unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with(&format!("layers-{}-", std::process::id()))).count();
        assert_eq!((workers, helpers, web, temp), (0, 0, 0, 0));
        unsafe {
            let h = GetCurrentProcess();
            let mut m = PROCESS_MEMORY_COUNTERS_EX::default();
            GetProcessMemoryInfo(h, &mut m as *mut _ as _, size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32).unwrap();
            let mut t = [windows::Win32::Foundation::FILETIME::default(); 4];
            GetProcessTimes(h, &mut t[0], &mut t[1], &mut t[2], &mut t[3]).unwrap();
            let cpu = t[2..].iter().map(|t| ((t.dwHighDateTime as u64) << 32) + u64::from(t.dwLowDateTime)).sum::<u64>() as f64 / 10000.;
            println!(
                "{when} CPU={cpu}ms private={} GDI={} USER={} workers={workers} helpers={helpers} web={web} temp={temp}",
                m.PrivateUsage,
                GetGuiResources(h, GR_GDIOBJECTS),
                GetGuiResources(h, GR_USEROBJECTS)
            );
        }
    };
    // Deliver dispatcher work between frames, as App::main_loop does.
    let pump = |ms| unsafe {
        use windows::Win32::UI::WindowsAndMessaging::*;
        let end = Instant::now() + Duration::from_millis(ms);
        let mut msg = MSG::default();
        while Instant::now() < end {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            std::thread::sleep(Duration::from_millis(8));
        }
    };
    for n in 0..53 {
        if n == 3 {
            measure(&app, "warm")
        }
        app.open(What::Settings(Page::ModGallery), None, None);
        app.settle();
        app.mods_action(Action::Details(app.st.mods.generation, "window-tools".into()), at);
        app.settle();
        app.mods_action(Action::Back, at);
        app.settle();
        app.close(false);
        app.settle();
        pump(50);
    }
    let path = std::path::PathBuf::from(std::env::var_os("GALLERY_TEST_ZIP").unwrap());
    assert_eq!(archive::read(&path, &std::sync::atomic::AtomicBool::new(false)).unwrap().record.digest, gallery::find("window-tools").unwrap().digest);
    for op in 1..=20 {
        app.open(What::Settings(Page::Mods), None, None);
        let flag = std::sync::Arc::<std::sync::atomic::AtomicBool>::default();
        app.st.mods.checking = Some(flag.clone());
        app.st.mods.operation = op;
        let file = path.clone();
        let thread = std::thread::spawn(move || archive::read(&file, &flag).map(Box::new));
        app.settle();
        app.mods_action(Action::Back, at);
        app.open(What::Settings(Page::General), None, None);
        app.message(crate::jobs::Msg::ModZip(op, Some(thread.join().unwrap())));
        assert!(app.st.mods.candidate.is_none() && app.st.mods.notice.is_none());
        app.close(false);
        app.settle();
    }
    pump(500);
    measure(&app, "after50+20");
    pump(30000);
    app.settle();
    measure(&app, "idle30s");
    for _ in 0..50 {
        app.open(What::Settings(Page::ModGallery), None, None);
        app.settle();
        app.mods_action(Action::Details(app.st.mods.generation, "window-tools".into()), at);
        app.settle();
        app.mods_action(Action::Back, at);
        app.settle();
        app.close(false);
        app.settle();
        pump(50);
    }
    pump(500);
    measure(&app, "repeat50");
    Ok(())
}
#[test]
#[ignore = "copy of a synthetic 1.6 profile"]
fn mod_gallery_upgrade_profile() {
    let profile = std::path::PathBuf::from(std::env::var_os("GALLERY_COPY").unwrap());
    let path = profile.join("config.toml");
    let old = Config::load(&path);
    assert_eq!(old.bar.start_folders.len(), 1);
    assert_eq!(old.bar.displays["secondary"].quick.mod_ids.len(), 2);
    let initial = Package::load(&profile.join("mods/window-tools")).unwrap().digest;
    for _ in 0..2 {
        let mut cfg = Config::load(&path);
        library::recover(&profile, &mut cfg).unwrap();
        let (packages, errors) = package::catalog(&mut cfg, &package::directory(), &profile);
        assert!(errors.is_empty(), "{errors:?}");
        let r = Registry::from_packages(&mut cfg, packages, errors);
        assert_eq!(r.find("window-tools").unwrap().package.digest, initial);
        assert!(!library::inventory(&profile).unwrap().contains_key("window-tools"));
        cfg.save(&path).unwrap();
        let next = Config::load(&path);
        assert_eq!(old.bar.order, next.bar.order);
        assert_eq!(old.bar.style, next.bar.style);
        assert_eq!(old.bar.displays, next.bar.displays);
        assert_eq!(old.bar.pins, next.bar.pins);
        assert_eq!(old.bar.start_pins, next.bar.start_pins);
        assert_eq!(old.bar.start_folders, next.bar.start_folders);
        assert_eq!(old.search.palette_shortcut, next.search.palette_shortcut);
        for (id, p) in &old.mods {
            let new = &next.mods[id];
            assert_eq!(p.options, new.options);
            assert_eq!(p.position, new.position);
            assert_eq!(p.enabled, new.enabled);
        }
    }
}
