//! First run and the setup wizard reopened from Settings.
use super::{appearance, music};
use crate::mods::{package::MUSIC, Action};
use crate::state::*;
use crate::ui::*;
use smooth_compose::Bitmap;
use smooth_core::color::{rgb, Color, Palette};
use smooth_core::config::{Edge, Glass, Lang, Theme};
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};
use std::rc::Rc;
use std::time::Duration;

pub const SPLASH_TIME: Duration = Duration::from_millis(1440);
pub const SPLASH_FADE: Duration = Duration::from_millis(440);
pub const INTRO_TIME: Duration = Duration::from_millis(580);

pub fn is_sign_in(w: &What) -> bool {
    *w == What::Welcome(SetupStep::SignIn)
}

pub fn title(step: SetupStep) -> &'static str {
    match step {
        SetupStep::Splash | SetupStep::Intro => tr("Welcome"),
        SetupStep::Appearance => tr("Appearance"),
        SetupStep::Music | SetupStep::SignIn => tr("Yandex Music"),
        SetupStep::Windows => "Windows",
    }
}

pub fn size(ctx: Ctx, step: SetupStep) -> (f32, f32) {
    let (w, h): (f32, f32) = match step {
        SetupStep::SignIn => (940.0, 680.0),
        SetupStep::Appearance => (816.0, 606.0),
        SetupStep::Windows => (816.0, 472.0),
        _ => (816.0, 546.0),
    };
    (w.min(ctx.w - 24.0), h.min(ctx.h - 36.0))
}

pub fn mark(ui: &Ui, r: Rect) {
    crate::brand::mark(ui.p, r, &ui.c);
}

/// The same coordinates are used for the placeholder, composition visual and input.
pub fn sign_in_area(a: Rect) -> Rect {
    rect(a.x + 18.0, a.y + 120.0, a.w - 36.0, a.h - 184.0)
}

fn artwork(st: &State) -> Option<&Bitmap> {
    st.welcome_art.get_or_init(|| smooth_platform::image::decode(include_bytes!("../../res/welcome.png"), 1600).ok().map(|px| Bitmap::new(px.w, px.h, px.bgra))).as_deref()
}

pub fn draw(ui: &mut Ui, step: SetupStep) {
    use SetupStep::*;
    let c = ui.c;
    let surface = ui.p.area();
    if step == Splash {
        // Decode the next page before starting the clock so the fade has no pause.
        artwork(ui.st);
        let seconds = ui.st.intro_started.map_or(0.0, |t| t.elapsed().as_secs_f32());
        let (wordmark, alpha) = crate::brand::opening_mark(ui.p, surface, seconds);
        ui.center(smooth_core::APP, wordmark, wordmark.h * 0.78, 825, Color::WHITE.alpha(alpha));
        ui.spot(surface, tr("Continue"), 28.0, step.next()).glow = None;
        return;
    }
    let mut a = surface.inset(if surface.w < 560.0 { 14.0 } else { 23.0 }, 16.0);
    let mut top = a.cut_top(30.0);
    mark(ui, top.cut_left(26.0).center(23.0, 23.0));
    top.cut_left(6.0);
    ui.icon_button(top.cut_right(30.0), g::CLOSE, tr("Close"), if step == SignIn { step.next() } else { Act::Close });
    ui.text(smooth_core::APP, top, 17.0, 800, c.text);
    a.cut_top(12.0);
    let trail = a.cut_top(32.0);
    for (item, cell) in [Intro, Appearance, Music, Windows].into_iter().zip(trail.columns(4, 8.0)) {
        let on = item == step || item == Music && step == SignIn;
        ui.p.fill(cell, 10.0, if on { c.accent.alpha(if c.dark { 0.19 } else { 0.12 }) } else { c.well });
        ui.center(title(item), cell.inset(4.0, 0.0), 11.5, if on { 750 } else { 550 }, if on { c.text } else { c.dim });
        ui.spot(cell, title(item), 10.0, if on { Act::None } else { Act::Open(What::Welcome(item)) }).role = Role::Radio(on);
    }
    a.cut_top(12.0);
    let mut foot = a.cut_bottom(38.0);
    a.cut_bottom(12.0);
    ui.p.fill(rect(foot.x, foot.y - 7.0, foot.w, 1.0), 0.0, c.line);
    let next = match step {
        Windows => tr("Start using SLOY"),
        SignIn => tr("Back to setup"),
        _ => tr("Continue"),
    };
    let next_width = (ui.p.measure(next, 13.0, 600) + 32.0).max(116.0).min(foot.w * 0.54);
    if let Some(back) = match step {
        Appearance => Some(Intro),
        Music => Some(Appearance),
        Windows => Some(Music),
        _ => None,
    } {
        ui.button(foot.cut_left(84.0), None, tr("Back"), Kind::Quiet, Act::Open(What::Welcome(back)));
    } else if step == Intro {
        let label = tr("Set up later");
        let w = (ui.p.measure(label, 13.0, 600) + 28.0).min(foot.w * 0.42);
        ui.button(foot.cut_left(w), None, label, Kind::Quiet, Act::Close);
    }
    ui.button(foot.cut_right(next_width), None, next, Kind::Primary, step.next());

    if step == SignIn {
        let mut info = rect(a.x, a.y - 6.0, a.w, 24.0);
        ui.icon_button(info.cut_right(27.0), '\u{E72C}', tr("Refresh"), Act::Music(crate::music::Command::Reload));
        ui.icon_button(info.cut_right(27.0), g::RIGHT, tr("Forward"), Act::Music(crate::music::Command::Forward));
        ui.icon_button(info.cut_right(27.0), g::LEFT, tr("Back"), Act::Music(crate::music::Command::Back));
        ui.text(tr("Your account stays with Yandex"), info, 12.0, 550, c.dim);
        let web = sign_in_area(surface);
        ui.p.fill(web, 18.0, c.card);
        if ui.st.music_failed {
            ui.center(tr("Could not open Yandex Music"), web.center(web.w - 20.0, 26.0).offset(0.0, -22.0), 16.0, 750, c.text);
            ui.button(web.center(132.0, 34.0).offset(0.0, 20.0), None, tr("Try again"), Kind::Normal, Act::Music(crate::music::Command::Reload));
        } else {
            music::music_mark(ui, web.center(34.0, 34.0).offset(0.0, -16.0));
            ui.center(tr("Loading music…"), web.center(web.w, 24.0).offset(0.0, 22.0), 13.0, 550, c.dim);
        }
    } else {
        // Keep navigation and the primary action visible on short/high-DPI displays.
        let content = match step {
            Intro => intro_height(a.w) + 140.0,
            Appearance => look_height(ui, a.w),
            Music => 366.0,
            Windows => 286.0,
            Splash | SignIn => unreachable!(),
        };
        ui.out.body = Some((a, content));
    }
}

pub fn body(ui: &mut Ui, step: SetupStep) {
    let mut area = ui.p.area();
    match step {
        SetupStep::Intro => intro(ui, &mut area),
        SetupStep::Appearance => look(ui, &mut area),
        SetupStep::Music => yandex(ui, &mut area),
        SetupStep::Windows => windows(ui, &mut area),
        SetupStep::Splash | SetupStep::SignIn => {}
    }
}

fn intro_height(width: f32) -> f32 {
    (width / 2.8).clamp(170.0, 224.0)
}

fn intro(ui: &mut Ui, a: &mut Rect) {
    let width = a.w;
    let r = a.cut_top(intro_height(width));
    let p = &ui.p;
    let time = ui.st.intro_started.filter(|_| ui.st.look.animations).map_or(1.0, |t| (t.elapsed().as_secs_f32() / INTRO_TIME.as_secs_f32()).min(1.0));
    let ease = |v: f32| 1.0 - (1.0 - v.clamp(0.0, 1.0)).powi(3);
    let image = ease(time / 0.82);
    let reveal = ease((time - 0.12) / 0.88);
    p.fill(r, 18.0, crate::brand::HERO);
    if let Some(b) = artwork(ui.st) {
        p.image(b, r, 18.0, image);
    }
    p.fill_gradient(r, 18.0, &[(0.0, rgb(0x0b0c1a).alpha(0.92)), (0.50, rgb(0x0b0c1a).alpha(if width < 470.0 { 0.74 } else { 0.17 })), (1.0, rgb(0x0b0c1a).alpha(0.0))], true);
    p.stroke(r, 18.0, 1.0, Color::WHITE.alpha(0.13));
    let w = if width < 500.0 { r.w * 0.73 } else { (r.w * 0.48).min(340.0) };
    let start = r.y + r.h * 0.19 + 10.0 * (1.0 - reveal);
    let x = r.x + if width < 480.0 { 18.0 } else { 26.0 };
    ui.text(smooth_core::APP, rect(x, start, w, 62.0), if width < 500.0 { 44.0 } else { 56.0 }, 825, Color::WHITE.alpha(reveal));
    ui.para(tr("Your Windows desktop with glass islands, music and mods."), rect(x + 2.0, start + 65.0, w - 4.0, 60.0), 15.0, rgb(0xdcdff9).alpha(reveal));
    a.cut_top(14.0);

    let lang = ui.st.cfg.general.language;
    ui.text(tr("Language"), a.cut_top(21.0), 12.5, 720, ui.c.dim);
    let labs = [(tr("Automatic"), Lang::Auto), ("Русский", Lang::Ru), ("English", Lang::En), ("Polski", Lang::Pl)];
    ui.segments(a.cut_top(36.0), &labs.map(|(label, value)| choice(label, lang, value, |c, v| c.general.language = v)));
    a.cut_top(8.0);
    let audio = a.cut_top(47.0);
    toggle(ui, audio, tr("Startup sounds"), "", ui.st.cfg.general.startup_sound, Act::Set(Rc::new(|c| c.general.startup_sound ^= true)));
}

fn choice<T: Copy + PartialEq + 'static>(label: &str, current: T, value: T, set: fn(&mut smooth_core::config::Config, T)) -> (String, bool, Act) {
    (label.into(), current == value, Act::Set(Rc::new(move |cfg| set(cfg, value))))
}

fn heading(ui: &Ui, a: &mut Rect, title: &str, sub: &str) {
    let font = if a.w < 490.0 { 24.0 } else { 28.0 };
    ui.text(title, a.cut_top(35.0), font, 800, ui.c.text);
    ui.para(sub, a.cut_top(36.0), 13.5, ui.c.dim);
}

fn group(ui: &mut Ui, mut r: Rect, title: &'static str, cells: &[(String, bool, Act)]) {
    ui.text(tr(title), r.cut_top(22.0), 12.5, 700, ui.c.dim);
    ui.segments(r.cut_top(35.0), cells);
}

const COMPACT_LOOK: f32 = 716.0;

fn liquid_height(ui: &Ui, width: f32) -> f32 {
    if ui.st.cfg.look.glass != Glass::Liquid {
        return 0.0;
    }
    if !ui.st.look.transparency {
        return 58.0;
    }
    let rows = if width < COMPACT_LOOK { 192.0 } else { 107.0 };
    rows + if ui.st.liquid_warning.is_some() { 40.0 } else { 0.0 }
}

fn look_height(ui: &Ui, width: f32) -> f32 {
    let controls = if width < COMPACT_LOOK { 196.0 } else { 60.0 };
    42.0 + 126.0 + 10.0 + 60.0 + 8.0 + liquid_height(ui, width) + controls
}

fn liquid(ui: &mut Ui, mut area: Rect) {
    if !ui.st.look.transparency {
        ui.para(tr("Turn on transparency effects in Windows to use Liquid Glass."), area.inset(4.0, 6.0), 12.5, ui.c.warn);
        return;
    }
    let look = &ui.st.cfg.look;
    let compact = area.w < COMPACT_LOOK;
    area.cut_bottom(8.0);
    ui.card(area);
    let mut inner = area.inset(14.0, 8.0);
    let mut row = inner.cut_top(57.0);
    let modes = [(tr("Wallpaper only"), false), (tr("Windows and wallpaper"), true)];
    let source = if compact { row } else { row.cut_left((row.w - 24.0) / 2.0) };
    group(ui, source, "Liquid Glass mode", &modes.map(|(l, value)| choice(l, look.refract_windows, value, |c, v| c.look.refract_windows = v)));
    let mut strength = if compact {
        inner.cut_top(6.0);
        inner.cut_top(57.0)
    } else {
        row.cut_left(24.0);
        row
    };
    let label = tr("Refraction");
    let mut top = strength.cut_top(22.0);
    ui.right(&format!("{:.0}%", look.refraction * 100.0), top.cut_right(54.0), 12.5, 700, ui.c.text);
    ui.text(label, top, 12.5, 700, ui.c.dim);
    ui.slider(strength.inset(0.0, 2.0), look.refraction, label, Slide::Refraction);
    inner.cut_top(6.0);
    ui.para(tr("Window refraction captures the display and hides SLOY from screen recordings."), inner.cut_top(if compact { 42.0 } else { 20.0 }), 11.5, ui.c.dim);
    if let Some(message) = ui.st.liquid_warning {
        ui.para(tr(message), inner, 11.5, ui.c.warn);
    }
}

fn look(ui: &mut Ui, a: &mut Rect) {
    let compact = a.w < COMPACT_LOOK;
    ui.text(tr("Make the bar yours"), a.cut_top(42.0), if compact { 21.0 } else { 26.0 }, 800, ui.c.text);
    appearance::desktop(ui, a.cut_top(126.0));
    a.cut_top(10.0);
    let cfg = &ui.st.cfg;
    let theme = [(tr("Dark"), Theme::Dark), (tr("Light"), Theme::Light), (tr("Like Windows"), Theme::Auto)];
    let glass = appearance::materials();
    let edge = [(tr("Top"), Edge::Top), (tr("Bottom"), Edge::Bottom)];
    group(ui, a.cut_top(60.0), "Material", &glass.map(|(v, l)| choice(l, cfg.look.glass, v, |c, t| c.look.glass = t)));
    a.cut_top(8.0);
    if cfg.look.glass == Glass::Liquid {
        liquid(ui, a.cut_top(liquid_height(ui, a.w)));
    }
    let mut row = a.cut_top(60.0);
    let (theme_row, edge_row, mut accent_row) = if compact {
        a.cut_top(8.0);
        let edge_row = a.cut_top(60.0);
        a.cut_top(8.0);
        (row, edge_row, a.cut_top(60.0))
    } else {
        let accent = row.cut_right(200.0);
        row.cut_right(16.0);
        let theme = row.cut_left(row.w * 0.58);
        row.cut_left(16.0);
        (theme, row, accent)
    };
    group(ui, theme_row, "Theme", &theme.map(|(l, v)| choice(l, cfg.look.theme, v, |c, t| c.look.theme = t)));
    group(ui, edge_row, "Place on the screen", &edge.map(|(l, v)| choice(l, cfg.bar.edge, v, |c, e| c.bar.edge = e)));
    ui.text(tr("Accent"), accent_row.cut_top(22.0), 12.5, 700, ui.c.dim);
    let colors = [
        ("", tr("Automatic"), ui.st.accent),
        ("#7aa2f7", tr("Blue"), rgb(0x7aa2f7)),
        ("#a78bfa", tr("Violet"), rgb(0xa78bfa)),
        ("#2dd4bf", tr("Mint"), rgb(0x2dd4bf)),
        ("#fb923c", tr("Amber"), rgb(0xfb923c)),
    ];
    for (hex, name, color) in colors {
        let selected = cfg.look.accent == hex;
        let r = accent_row.cut_left(40.0).center(34.0, 34.0);
        ui.p.circle(r.cx(), r.cy(), 12.0, color);
        if selected {
            ui.p.stroke(r.inset(1.5, 1.5), 16.0, 2.0, ui.c.text);
        }
        if hex.is_empty() {
            ui.p.icon(g::PICTURE, r, 11.0, rgb(0x171728));
        }
        let spot = ui.spot(r, name, 17.0, Act::Set(Rc::new(move |c| c.look.accent = hex.into())));
        spot.role = Role::Radio(selected);
        spot.tip = Some(name.into());
    }
}

fn yandex(ui: &mut Ui, a: &mut Rect) {
    let c = ui.c;
    let entry = ui.st.mods.find(MUSIC);
    let card = a.cut_top(138.0);
    ui.p.fill_gradient(card, 18.0, &[(0.0, rgb(0x28200c)), (0.52, rgb(0x1a1618)), (1.0, rgb(0x15141d))], true);
    ui.p.stroke(card, 18.0, 1.0, rgb(0xffcc00).alpha(0.24));
    let mut card = card.inset(16.0, 10.0);
    let on = entry.is_some_and(|m| m.active);
    if card.w > 594.0 && on {
        let mut sample = card.cut_right(208.0).center(208.0, 46.0);
        card.cut_right(18.0);
        ui.p.fill(sample, 23.0, rgb(0x30291f));
        ui.p.stroke(sample, 23.0, 1.0, rgb(0xffcc00).alpha(0.25));
        sample.cut_left(8.0);
        music::music_mark(ui, sample.cut_left(30.0));
        sample.cut_left(8.0);
        for (i, h) in [7.0, 13.0, 19.0, 11.0, 7.0].into_iter().enumerate() {
            ui.p.fill(rect(sample.right() - 40.0 + i as f32 * 5.0, sample.cy() - h / 2.0, 3.0, h), 1.5, rgb(0xffcc00).alpha(0.74));
        }
        sample.cut_right(49.0);
        ui.text(tr("Your music"), sample, 13.0, 700, Color::WHITE);
    }
    let mut top = card.cut_top(42.0);
    music::music_mark(ui, top.cut_left(34.0));
    top.cut_left(9.0);
    ui.text(tr("Yandex Music"), top, if top.w < 295.0 { 20.0 } else { 25.0 }, 800, Color::WHITE);
    ui.para(
        if on {
            tr("Open the player and choose Sign in on the Yandex page.")
        } else if entry.is_some() {
            tr("Enable the mod to open the player here.")
        } else {
            tr("The bundled Yandex Music mod could not be loaded.")
        },
        card.cut_top(36.0),
        13.0,
        rgb(0xe4ddbb),
    );
    if on {
        let label = tr("Open Yandex Music");
        let width = (ui.p.measure(label, 13.0, 600) + 54.0).min(card.w);
        let before = ui.c;
        ui.c = Palette::new(true, rgb(0xffcc00), 0.62);
        ui.button(card.cut_top(33.0).cut_left(width), Some(g::RIGHT), label, Kind::Primary, Act::Open(What::Welcome(SetupStep::SignIn)));
        ui.c = before;
    }
    a.cut_top(13.0);
    if let Some(m) = entry {
        toggle(ui, a.cut_top(50.0), tr("Yandex Music in the pill"), "", on, Act::Mod(Action::Toggle(m.slot)));
        a.cut_top(5.0);
        for (key, label) in [("preload", "Load on hover"), ("home", "Show the star on the Home panel")] {
            toggle(ui, a.cut_top(50.0), tr(label), "", m.option(key), Act::Mod(Action::Option(m.slot, key.into())));
            a.cut_top(5.0);
        }
    }
    ui.para(tr("You can continue setup without signing in. The player remembers your account."), a.cut_top(42.0).inset(5.0, 2.0), 12.5, c.dim);
}

fn windows(ui: &mut Ui, a: &mut Rect) {
    let g = &ui.st.cfg.general;
    heading(ui, a, tr("How SLOY works with Windows"), tr("Choose how the panel fits into your desktop."));
    let shortcuts = !(g.win_key && g.alt_tab);
    for (label, note, on, act) in [
        (tr("Replace the taskbar"), tr("The Windows taskbar hides while this runs"), g.replace_taskbar, Act::Set(Rc::new(|c| c.general.replace_taskbar ^= true))),
        (
            tr("Windows key and Alt+Tab"),
            tr("Open Start and the window switcher from here"),
            g.win_key && g.alt_tab,
            Act::Set(Rc::new(move |c| (c.general.win_key, c.general.alt_tab) = (shortcuts, shortcuts))),
        ),
        (tr("Start with Windows"), tr("Be there right after signing in"), ui.st.autostart, Act::Autostart(!ui.st.autostart)),
    ] {
        toggle(ui, a.cut_top(61.0).inset(0.0, 3.0), label, note, on, act);
    }
    ui.para(tr("Drag a capsule by its title to arrange the bar."), a.cut_top(30.0).inset(5.0, 2.0), 12.5, ui.c.dim);
}

fn toggle(ui: &mut Ui, r: Rect, label: &str, note: &str, on: bool, action: Act) {
    ui.card(r);
    let mut field = r.inset(13.0, 0.0);
    field.cut_right(51.0);
    if note.is_empty() {
        ui.text(label, field, 13.5, 720, ui.c.text);
    } else {
        field.cut_top(5.0);
        ui.text(label, field.cut_top(21.0), 13.5, 720, ui.c.text);
        ui.para(note, field.inset(0.0, 2.0), 11.5, ui.c.dim);
    }
    ui.toggle(r, 13.0, 16.0, on, label, action);
}
