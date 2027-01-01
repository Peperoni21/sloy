//! Practice takes place entirely in a miniature desktop. Never change the
//! real volume, layout, or focus in response to a demonstration.
use super::*;

pub fn height(w: f32) -> f32 {
    if w < 620. {
        36. + 52. + 220. + 10. + 4. * 73.
    } else {
        466.
    }
}

pub fn draw(ui: &mut Ui, mut a: Rect) {
    use Gesture::*;
    let c = ui.c;
    let practice = &ui.st.practice;
    let wide = a.w >= 620.;
    let done = practice.done.iter().filter(|v| **v).count();
    let mut top = a.cut_top(36.);
    let reset = top.cut_right(36.);
    ui.icon_button(reset, g::RESTART, tr("Start over"), Act::ResetPractice).tip = Some(tr("Start over").into());
    ui.right(&format!("{done} / 4"), top.cut_right(60.), 14., 700, c.dim);
    ui.text(if done == 4 { tr("You’re ready") } else { tr("Try it here") }, top, 26., 800, c.text);
    ui.para(tr("Use the preview or click a hint to see what happens. Your desktop stays as it is."), a.cut_top(if wide { 32. } else { 52. }), 13., c.dim);
    let desk = a.cut_top(220.);
    ui.p.fill_gradient(desk, 20., &[(0., rgb(0x1d254e)), (0.55, rgb(0x6657ae)), (1., rgb(0x3887ba))], true);
    if let Some(b) = artwork(ui.st) {
        ui.p.image(b, desk, 20., 0.74);
    }
    ui.p.stroke(desk, 20., 1., Color::WHITE.alpha(0.23));
    let white = Color::WHITE;
    let mint = rgb(0x87f5cf);
    let dark = rgb(0x12152b);
    let mut area = desk.inset(14., 14.);
    let mut bar = area.cut_bottom(42.);
    let clock = bar.cut_right(82.);
    bar.cut_right(6.);
    let audio = bar.cut_right(84.);
    let chip = |r: Rect, rad: f32, on: bool| {
        ui.p.fill(r.offset(0., 3.), rad, Color::BLACK.alpha(0.14));
        ui.p.fill_gradient(r, rad, &[(0., dark.alpha(0.91)), (1., rgb(0x20243f).alpha(0.87))], true);
        ui.p.stroke(r, rad, 1.3, if on { mint } else { white.alpha(0.26) });
    };
    chip(clock, 21., practice.active == Some(Today));
    chip(audio, 21., matches!(practice.active, Some(Quick | Mixer)));
    ui.center("18:42", clock, 15., 700, white);
    ui.p.icon(g::WIFI[4], audio.offset(-17., 0.), 16., white);
    ui.p.icon(g::VOLUME[3], audio.offset(17., 0.), 17., white);
    if bar.w > 60. {
        let start = bar.cut_left(46.);
        chip(start, 21., false);
        mark(ui, start.center(22., 22.));
    }
    if bar.w > 130. {
        let strip = bar.center(116., 42.);
        chip(strip, 21., false);
        for (r, icon) in strip.inset(9., 0.).columns(3, 3.).into_iter().zip([g::SEARCH, g::FOLDER, g::CALENDAR]) {
            ui.p.icon(icon, r, 16., white);
        }
    }
    area.cut_bottom(10.);
    let w = 222_f32.min(area.w);
    let dx = ((area.w - w) / 2.).max(0.);
    let dy = (area.h - 84.) / 2.;
    let (x, y) = practice.offset;
    let card = area.center(w, 84.).offset(x.clamp(-dx, dx), y.clamp(-dy, dy));
    chip(card, 19., practice.active == Some(Move));
    let mut row = card.inset(14., 12.);
    let icon = row.cut_left(50.).center(46., 46.);
    ui.p.fill_gradient(icon, 15., &[(0., rgb(0x9078fc)), (1., rgb(0x5195ef))], false);
    ui.p.icon(g::FOCUS, icon, 24., white);
    row.cut_left(10.);
    ui.text(tr("Focus"), row.cut_top(22.), 13., 640, white.alpha(0.78));
    ui.text("24:58", row, 25., 780, white);
    ui.spot(card, tr("Move the widget"), 19., Act::DragPracticeWidget { max_x: dx, max_y: dy });
    ui.spot(audio, tr("Quick settings"), 21., Act::Practice(Quick)).alt = Act::Practice(Mixer);
    ui.spot(clock, tr("Today"), 21., Act::Practice(Today));
    if let Some(action) = practice.active.filter(|v| *v != Move) {
        let w = area.w.min(186.);
        let pop = rect(area.right() - w, area.bottom() - 104., w, 104.);
        ui.p.fill(pop, 18., dark);
        ui.p.stroke(pop, 18., 1., mint.alpha(0.68));
        let mut inner = pop.inset(14., 10.);
        let label = match action {
            Quick => tr("Quick settings"),
            Mixer => tr("Volume mixer"),
            _ => tr("Today"),
        };
        ui.text(label, inner.cut_top(28.), 13., 720, white);
        if action == Quick {
            for (r, icon) in inner.inset(0., 8.).columns(3, 6.).into_iter().zip([g::WIFI[4], g::BLUETOOTH, g::SUN]) {
                ui.p.fill(r, 12., white.alpha(0.14));
                ui.p.icon(icon, r, 16., mint);
            }
        } else {
            for (i, icon) in (if action == Mixer { [g::HEADPHONES, g::VOLUME[2]] } else { [g::CALENDAR, g::TODO] }).into_iter().enumerate() {
                let mut line = inner.cut_top(26.);
                ui.p.icon(icon, line.cut_left(24.), 14., white);
                line.cut_left(6.);
                let mut track = line.center(line.w, 5.);
                ui.p.fill(track, 2.5, white.alpha(0.18));
                ui.p.fill(track.cut_left(track.w * if i == 0 { 0.72 } else { 0.44 }), 2.5, mint);
            }
        }
    }
    a.cut_top(10.);
    let hints = [
        (Move, tr("Hold the wheel and drag"), tr("Move an open widget or Settings."), 1),
        (Quick, tr("Click the speaker"), tr("Open quick settings."), 0),
        (Mixer, tr("Right-click the speaker"), tr("Choose an output or adjust app volume."), 2),
        (Today, tr("Click the clock"), tr("See your calendar, tasks and music."), 0),
    ];
    let mut pair = Vec::new();
    for (i, (action, title, subtitle, key)) in hints.into_iter().enumerate() {
        let r = if wide {
            if i % 2 == 0 {
                pair = a.cut_top(77.).inset(0., 3.).columns(2, 8.);
            }
            pair[i % 2]
        } else {
            a.cut_top(73.).inset(0., 3.)
        };
        let on = practice.done[i];
        ui.tile(r, 15., if on { c.accent.alpha(0.13) } else { c.card });
        let mut text = r.inset(11., 9.);
        let m = text.cut_left(36.).center(24., 36.);
        ui.p.stroke(m, 12., 1.5, c.dim);
        let button = if key == 1 { m.center(5., 13.).offset(0., -7.) } else { m.center(8., 13.).offset(if key == 0 { -5. } else { 5. }, -7.) };
        ui.p.fill(button, 4., c.accent);
        text.cut_left(7.);
        if on {
            ui.p.icon(g::CHECK, text.cut_right(20.), 13., c.accent);
        }
        let font = (14. * text.w / ui.p.measure(title, 14., 720).max(1.)).clamp(10., 14.);
        ui.text(title, text.cut_top(24.), font, 720, c.text);
        ui.para(subtitle, text, 12., c.dim);
        let spot = ui.spot(r, title, 15., Act::Practice(action));
        spot.detail = subtitle.into();
        spot.role = Role::Toggle(on);
    }
}
