//! Frequent destinations with the current values, not a second set of controls.
use super::*;

pub(super) fn draw(l: &mut List) {
    let st = l.ui.st;
    let mode = super::super::resources::label(st.cfg.general.resource_mode);
    let banner = l.a.cut_top(108.);
    if !l.dry {
        let ui = &mut l.ui;
        ui.p.fill(banner, 19., crate::brand::HERO);
        if let Some(art) = super::super::welcome::artwork(ui.st) {
            ui.p.image(art, banner, 19., 1.);
        }
        let navy = rgb(0x10142b);
        ui.p.fill_gradient(banner, 19., &[(0., navy.alpha(0.94)), (0.5, navy.alpha(0.73)), (1., navy.alpha(0.02))], true);
        ui.p.stroke(banner, 19., 1., Color::WHITE.alpha(0.16));
        let mut a = banner.inset(22., 12.);
        ui.text(tr("Graphics and performance"), a.cut_top(20.), 13., 540, rgb(0xe4e7fc));
        ui.text(mode, a.cut_top(35.), 22., 740, Color::WHITE);
        let label = tr("Compare modes");
        let w = ui.p.measure(label, 13., 600) + 48.;
        let b = a.cut_left(w);
        ui.p.fill(b, 12., Color::WHITE.alpha(0.16));
        ui.center(label, b.inset(8., 0.), 13., 600, Color::WHITE);
        ui.spot(banner, label, 19., Act::Open(What::Settings(Page::Resources))).detail = mode.into();
    }
    l.a.cut_top(12.);
    l.section(tr("Frequently used"));
    let bar = st.edited_bar();
    let edge = if bar.edge == Edge::Top { tr("Top") } else { tr("Bottom") };
    let yes = |b: bool| if b { tr("On") } else { tr("Off") };
    let material = super::super::appearance::material_name(st.material());
    let start = match st.cfg.home.first_tab() {
        Some(Tab::Todo) => tr("To do"),
        Some(Tab::Notes) => tr("Notifications"),
        Some(Tab::Stash) => tr("Stash"),
        None => tr("Contents"),
    };
    let links = [
        (Page::Bar, g::APPS, "Bar", format!("{edge}  ·  {:.0}%  ·  {:.0} px", bar.span, bar.row_height())),
        (Page::Look, g::BRUSH, "Appearance", format!("{}  ·  {material}", if l.ui.c.dark { tr("Dark") } else { tr("Light") })),
        (Page::BarIslands, g::WINDOW, "Capsules", tr("Show hidden capsules").into()),
        (Page::Home, g::CALENDAR, "Customize Today", start.into()),
        (Page::Quick, '\u{E9E9}', "Quick settings", format!("{:.0} px  ·  {}", bar.quick.width, tr("{} actions enabled").replace("{}", &bar.quick.tiles().count().to_string()))),
        (Page::Displays, g::WINDOW, "Displays", tr("Bar on {} of {}").replacen("{}", &st.displays.iter().filter(|d| d.enabled).count().to_string(), 1).replace("{}", &st.displays.len().to_string())),
        (Page::Startup, g::POWER, "Startup and Windows", format!("{}  ·  {}", tr("Autostart"), yes(st.autostart))),
        (Page::Keys, g::KEYBOARD, "Shortcuts", format!("Win  ·  {}     Alt+Tab  ·  {}", yes(st.cfg.general.win_key), yes(st.cfg.general.alt_tab))),
    ];
    let cols = if l.a.w < 512. { 1 } else { 2 };
    for pair in links.chunks(cols) {
        let row = l.a.cut_top(86.).inset(0., 4.);
        if l.dry {
            continue;
        }
        let ui = &mut l.ui;
        let c = ui.c;
        for ((target, icon, label, value), r) in pair.iter().zip(row.columns(cols, 10.)) {
            ui.tile(r, 16., c.card);
            let mut field = r.inset(14., 0.);
            let glyph = field.cut_left(38.).center(38., 38.);
            ui.p.fill(glyph, 13., c.accent.alpha(if c.dark { 0.19 } else { 0.15 }));
            ui.p.icon(*icon, glyph, 18., if c.dark { c.accent.mix(Color::WHITE, 0.34) } else { c.text });
            field.cut_left(12.);
            ui.p.icon(g::RIGHT, field.cut_right(16.), 11., c.dim);
            let title = tr(label);
            let size = (14.5 * (field.w - 6.) / ui.p.measure(title, 14.5, 650).max(1.)).clamp(12., 14.5);
            ui.text(title, field.offset(0., -11.), size, 650, c.text);
            ui.text(value, field.offset(0., 11.), 12.5, 450, c.dim);
            let spot = ui.spot(r, title, 16., Act::Open(What::Settings(*target)));
            spot.detail = value.clone();
        }
    }
    l.a.cut_top(8.);
    l.button(tr("Setup wizard"), "", tr("Run setup"), Act::Open(What::Welcome(SetupStep::Intro)));
    l.note(tr("Changes are saved automatically. Press Ctrl + F to find a setting."));
}
