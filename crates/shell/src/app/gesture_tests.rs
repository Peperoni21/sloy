use super::*;
use crate::win::Button;
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_ESCAPE, VK_RETURN, VK_SPACE, VK_TAB};

fn with_guide(test: impl FnOnce(&mut App)) -> Result<()> {
    assert!(util::home_override().is_some() && !util::data_dir().exists(), "use a fresh SLOY_HOME");
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        windows::Win32::System::Ole::OleInitialize(None)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let mut app = App::new(Run { trial: true, hands_off: true, screens: 1 })?;
    app.open(What::Welcome(SetupStep::Guide), None, None);
    app.settle();
    test(&mut app);
    Ok(())
}

fn target(app: &App, label: &'static str) -> (isize, i32, i32) {
    let screen = app.screen(app.st.monitor).unwrap();
    let page = &screen.surface(Slot::Sheet).unwrap().page;
    let (_, r) = page.order().into_iter().filter_map(|p| screen.spot(Slot::Sheet, p)).find(|(s, _)| s.label == tr(label)).expect(label);
    (screen.input, (r.cx() * screen.scale).round() as i32, (r.cy() * screen.scale).round() as i32)
}

fn click(app: &mut App, label: &'static str, button: Button) {
    let (h, x, y) = target(app, label);
    app.input(Ev::Press(h, button, x, y));
    app.input(Ev::Release(h, button, x, y));
    app.settle();
}

#[test]
#[ignore = "interactive Windows desktop and fresh SLOY_HOME"]
fn practice_mouse_buttons_and_progress() -> Result<()> {
    with_guide(|app| {
        let initial_volume = app.st.sound.volume;
        for button in [Button::Left, Button::Right, Button::Middle] {
            click(app, "Move the widget", button);
        }
        click(app, "Today", Button::Right);
        assert_eq!(app.st.practice.done, [false; 4], "ordinary clicks cannot complete a drag");
        let (h, x, y) = target(app, "Quick settings");
        app.input(Ev::Press(h, Button::Left, x, y));
        app.input(Ev::Release(h, Button::Left, x + 160, y - 30));
        assert_eq!(app.st.practice.active, None);
        for (label, b, g, done) in [
            ("Quick settings", Button::Right, Gesture::Mixer, [false, false, true, false]),
            ("Quick settings", Button::Right, Gesture::Mixer, [false, false, true, false]),
            ("Quick settings", Button::Left, Gesture::Quick, [false, true, true, false]),
            ("Today", Button::Left, Gesture::Today, [false, true, true, true]),
        ] {
            click(app, label, b);
            assert_eq!(app.st.practice.active, Some(g));
            assert_eq!(app.st.practice.done, done);
        }
        click(app, "Start over", Button::Left);
        assert_eq!(app.st.practice.active, None);
        assert_eq!(app.st.practice.done, [false; 4]);
        assert_eq!(app.st.practice.offset, (0., 0.));
        assert_eq!(app.st.sound.volume, initial_volume);
        assert_eq!(app.panel(), Some(&What::Welcome(SetupStep::Guide)));
    })
}

#[test]
#[ignore = "interactive Windows desktop and fresh SLOY_HOME"]
fn practice_drag_cancellation_and_edges() -> Result<()> {
    with_guide(|app| {
        let (h, x, y) = target(app, "Move the widget");
        for cancel in [Ev::Key(VK_ESCAPE.0), Ev::Lost, Ev::Press(h, Button::Right, x + 30, y)] {
            app.input(Ev::Press(h, Button::Middle, x, y));
            app.input(Ev::Move(h, x + 30, y));
            assert!(app.st.practice.offset.0 > 0.);
            if matches!(cancel, Ev::Lost) {
                win::capture(None);
            }
            app.input(cancel);
            app.input(Ev::Release(h, Button::Middle, x + 30, y));
            assert_eq!(app.panel(), Some(&What::Welcome(SetupStep::Guide)));
            assert_eq!(app.st.practice.offset, (0., 0.));
            assert_eq!(app.st.practice.done, [false; 4]);
        }
        app.input(Ev::Press(h, Button::Middle, x, y));
        app.input(Ev::Release(h, Button::Middle, x + 2, y));
        assert_eq!(app.st.practice.done, [false; 4]);
        app.input(Ev::Press(h, Button::Middle, x, y));
        app.input(Ev::Release(h, Button::Middle, x + 2400, y));
        app.settle();
        assert_eq!(app.st.practice.done, [true, false, false, false]);
        let (_, edge, y) = target(app, "Move the widget");
        assert!(edge > x && edge < x + 2400);
        app.input(Ev::Press(h, Button::Middle, edge, y));
        app.input(Ev::Release(h, Button::Middle, edge - 32, y));
        app.settle();
        let (_, back, _) = target(app, "Move the widget");
        assert!((edge - back - 32).abs() <= 2, "a new drag must start at the visible edge");
    })
}

#[test]
#[ignore = "interactive Windows desktop and fresh SLOY_HOME"]
fn practice_keyboard_hints_and_navigation() -> Result<()> {
    with_guide(|app| {
        for (i, (hint, key)) in [("Hold the wheel and drag", VK_RETURN), ("Click the speaker", VK_SPACE), ("Right-click the speaker", VK_RETURN), ("Click the clock", VK_SPACE)].into_iter().enumerate()
        {
            for _ in 0..32 {
                if app.focus_name == tr(hint) {
                    break;
                }
                app.input(Ev::Key(VK_TAB.0));
            }
            assert_eq!(app.focus_name, tr(hint));
            app.input(Ev::Key(key.0));
            app.settle();
            assert!(app.st.practice.done[i]);
        }
        assert_eq!(app.st.practice.done, [true; 4]);
        click(app, "Continue", Button::Left);
        assert_eq!(app.panel(), Some(&What::Welcome(SetupStep::Resources)));
        click(app, "Back", Button::Left);
        assert_eq!(app.st.practice.done, [true; 4]);
        app.close(false);
        app.open(What::Welcome(SetupStep::Guide), None, None);
        assert_eq!(app.st.practice.done, [false; 4]);
    })
}
