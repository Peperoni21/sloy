//! One row per live Windows session. Row positions are never command targets.
use crate::state::*;
use crate::ui::*;
use smooth_core::{i18n::tr, media::Selection};
use smooth_platform::media::Cmd;

const ROW: f32 = 55.;
pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    let w = 424f32.min(ctx.w - 24.);
    let fixed = 92. + if st.players.len() > 1 { 46. } else { 0. };
    let available = crate::layout::quick_height(st, ctx, w).min(ctx.h - 86.);
    let rows = ((available - fixed) / ROW).floor().clamp(1., st.players.len().clamp(1, 6) as f32);
    (w, fixed + ROW * rows)
}
pub fn draw(ui: &mut Ui) {
    let mut a = ui.p.area().inset(14., 12.);
    let mut head = a.cut_top(30.);
    ui.text(tr("Choose player"), head.cut_left(head.w - 34.).inset(8., 0.), 17., 650, ui.c.text);
    ui.icon_button(head.center(29., 29.), g::CLOSE, tr("Close"), Act::Close);
    let r = a.cut_top(38.).inset(0., 2.);
    let chosen = ui.st.selection == Selection::Auto;
    let label = tr("Automatic · Windows choice");
    ui.p.fill(r, 12., ui.c.card);
    ui.spot(r, label, 12., Act::Media(Cmd::Select(Selection::Auto))).role = Role::Radio(chosen);
    let mut line = r.inset(12., 0.);
    let check = line.cut_right(24.);
    ui.text(label, line, 13., 550, ui.c.text);
    if chosen {
        ui.p.icon(g::CHECK, check, 16., ui.c.accent);
    }
    if ui.st.players.len() > 1 {
        ui.button(a.cut_bottom(46.).inset(0., 4.), Some(g::CAST), tr("Next player"), Kind::Normal, Act::Media(Cmd::Other));
    }
    if ui.st.players.is_empty() {
        ui.center(tr("Play music in any app to see it here."), a, 13., 400, ui.c.dim);
    } else {
        ui.out.body = Some((a, ROW * ui.st.players.len() as f32));
    }
}

pub fn body(ui: &mut Ui) {
    let st = ui.st;
    let mut a = ui.p.area();
    for player in &st.players {
        let r = a.cut_top(ROW).inset(0., 2.);
        let choice = Selection::Selected(player.key);
        let on = st.selection == choice;
        let name = st.app_name(&player.app);
        let same = st.players.iter().filter(|p| p.app == player.app && p.title == player.title).count() > 1;
        let title = if same {
            format!("{} {} · {}", tr("Source"), player.key, player.title)
        } else if player.title.is_empty() {
            tr("No title").into()
        } else {
            player.title.clone()
        };
        let status = if player.playing { tr("Playing") } else { tr("Paused") };
        let label = format!("{name} · {title} · {status}");
        ui.p.fill(r, 13., if on { ui.c.accent.alpha(0.16) } else { ui.c.card });
        let spot = ui.spot(r, &label, 13., Act::Media(Cmd::Select(choice)));
        spot.role = Role::Radio(on);
        spot.tip = Some(label);
        let mut line = r.inset(11., 4.);
        ui.picture(&IconRef::App(player.app.clone()), line.cut_left(42.).center(30., 30.));
        let check = line.cut_right(20.);
        if on {
            ui.p.icon(g::CHECK, check, 16., ui.c.accent);
        }
        let mut top = line.cut_top(21.);
        ui.right(status, top.cut_right(102.).inset(6., 0.), 12., 500, ui.c.dim);
        ui.text(&name, top, 14., 600, ui.c.text);
        ui.text(&title, line, 12.5, 400, ui.c.dim);
    }
}
