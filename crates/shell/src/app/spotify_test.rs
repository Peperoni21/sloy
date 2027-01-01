use super::*;
use crate::mods::{
    package::{MUSIC, SPOTIFY},
    Action,
};
use windows::Win32::Foundation::{POINT, RECT};

#[test]
#[ignore = "Windows desktop, isolated profile and the pinned portable Spotifast distribution"]
fn spotify_embeds_and_parks_its_own_window() -> Result<()> {
    assert!(util::home_override().is_some() && !util::data_dir().exists());
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        windows::Win32::System::Ole::OleInitialize(None)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let mut app = App::new(Run { trial: true, hands_off: true, screens: 1 })?;
    app.load_mods_from(&std::path::PathBuf::from(std::env::var_os("SMOOTH_TEST_MODS").unwrap()));
    let spotify = app.st.mods.find(SPOTIFY).unwrap().slot;
    app.mods_action(Action::Toggle(spotify), app.keyboard());
    assert!(app.st.mods.spotify() && !app.st.mods.enabled(MUSIC));
    assert!(app.spotify.pid().is_none());
    app.load_mods_from(&std::path::PathBuf::from(std::env::var_os("SMOOTH_TEST_MODS").unwrap()));
    assert!(app.st.mods.spotify() && !app.st.mods.music_option("preload"));
    app.run.hands_off = false;
    app.settle();
    let screen = &app.screens[0];
    let pill = Slot::Bar(Island::Pill);
    let page = &screen.surface(pill).unwrap().page;
    let (spot, r) = page.order().iter().filter_map(|&p| screen.spot(pill, p)).find(|(s, _)| matches!(s.act, Act::Open(What::Music))).expect("Spotify button in the music pill");
    assert_eq!(spot.label, "Spotify");
    let (input, x, y) = (screen.input, (r.cx() * screen.scale) as i32, (r.cy() * screen.scale) as i32);
    app.input(Ev::Press(input, win::Button::Left, x, y));
    app.input(Ev::Release(input, win::Button::Left, x, y));
    assert_eq!(app.panel(), Some(&What::Music));
    let pump = |app: &mut App, ms: u64| {
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(ms) {
            unsafe {
                let mut m = MSG::default();
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
            }
            while let Some(e) = win::next() {
                app.event(e);
            }
            while let Ok(m) = app.rx.try_recv() {
                app.message(m);
            }
            app.settle();
            if app.timers.iter().any(|&(tick, at)| tick == Tick::Spotify && Instant::now() >= at) {
                app.cancel(Tick::Spotify);
                app.tick(Tick::Spotify);
            }
            assert!(!app.st.music_failed);
            std::thread::sleep(Duration::from_millis(12));
        }
    };
    let limit = Instant::now() + Duration::from_secs(20);
    while app.spotify.pid().is_none() && Instant::now() < limit {
        pump(&mut app, 100);
    }
    pump(&mut app, 1000);
    let pid = app.spotify.pid().expect("native client");
    let child = app.spotify.test_window();
    let check = |slot, app: &App| unsafe {
        let input = util::hwnd(app.screens[0].input_for(slot));
        assert_eq!(GetParent(child).unwrap(), input);
        assert!(IsWindowVisible(child).as_bool());
        assert_ne!(GetWindowLongW(child, GWL_STYLE) as u32 & WS_CHILD.0, 0);
        let mut r = windows::Win32::Foundation::RECT::default();
        GetClientRect(child, &mut r).unwrap();
        let panel = app.screens[0].surface(slot).unwrap().rect;
        let area = if slot == Slot::Sheet { welcome::sign_in_area(panel) } else { crate::views::music::body(panel) };
        let area = crate::surface::px(area, app.screens[0].scale);
        // A visible child alone is insufficient on a NOREDIRECTIONBITMAP host.
        assert_ne!(GetWindowLongW(child, GWL_EXSTYLE) as u32 & WS_EX_LAYERED.0, 0);
        let mut wr = RECT::default();
        GetWindowRect(child, &mut wr).unwrap();
        assert_eq!(WindowFromPoint(POINT { x: wr.left + r.right / 2, y: wr.top + r.bottom / 2 }), child);
        assert!((r.right - area.w as i32).abs() <= 1 && (r.bottom - area.h as i32).abs() <= 1);
    };
    assert_eq!(app.panel(), Some(&What::Music));
    check(Slot::music(&app.st), &app);
    app.close(false);
    pump(&mut app, 250);
    assert!(!unsafe { IsWindowVisible(child) }.as_bool());
    app.run.hands_off = true;
    app.open(What::Welcome(SetupStep::SignIn), None, None);
    pump(&mut app, 1100);
    check(Slot::Sheet, &app);
    app.open(What::Welcome(SetupStep::Music), None, None);
    pump(&mut app, 200);
    assert!(!unsafe { IsWindowVisible(child) }.as_bool());
    app.open(What::Music, None, None);
    pump(&mut app, 1300);
    assert_eq!(app.spotify.pid(), Some(pid));
    check(Slot::music(&app.st), &app);
    app.close(false);
    pump(&mut app, 250);
    assert!(!unsafe { IsWindowVisible(child) }.as_bool());
    app.set(|c| {
        c.bar.floating_panels = true;
        c.bar.edge = smooth_core::config::Edge::Top;
    });
    app.open(What::Music, None, None);
    pump(&mut app, 1000);
    check(Slot::Pop, &app);
    app.close(false);
    app.mods_action(Action::Toggle(app.st.mods.find(MUSIC).unwrap().slot), app.keyboard());
    assert!(app.spotify.pid().is_none() && !app.st.mods.spotify() && app.st.mods.enabled(MUSIC));
    Ok(())
}
