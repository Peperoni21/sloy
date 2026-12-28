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
