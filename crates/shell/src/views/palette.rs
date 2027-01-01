//! One keyboard-first surface. Only visible rows need spots or icons.
use crate::search::{filter, Mode};
use crate::state::*;
use crate::ui::*;
use smooth_core::{i18n::tr, rect};

const HEADER: f32 = 104.;
const ROW: f32 = 54.;

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    let available = crate::layout::palette(st, ctx, (640., HEADER + 7. * ROW));
    let n = st.results.len().clamp(1, 7).min(((available.h - HEADER) / ROW) as usize);
    (available.w, HEADER + n.max(1) as f32 * ROW)
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(14., 12.);
    ui.field(a.cut_top(46.), Field::Search, tr("Quick search"), Some(g::SEARCH), 16.);
    let (mode, _) = filter(st, st.draft(Field::Search));
    let mut info = a.cut_top(34.).inset(10., 0.);
    let caption = if st.selected == usize::MAX {
        tr("Results changed. Select again.")
    } else {
        match mode {
            Mode::Windows => tr("Windows · Esc to reset"),
            Mode::Commands => tr("Commands · Esc to reset"),
            Mode::All => tr("↑ ↓ Choose    Enter Open    Esc Clear or close"),
        }
    };
    if st.selected < st.results.len() {
        ui.right(&format!("{} / {}", st.selected + 1, st.results.len()), info.cut_right(90.), 12., 500, c.dim);
    }
    ui.text(caption, info, 12., 500, c.dim);
    if st.results.is_empty() {
        let text = if st.draft(Field::Search).trim().is_empty() { tr("@window      >sound      timer 15") } else { tr("Nothing found") };
        ui.center(text, a, 14., 500, c.text);
        return;
    }
    let count = (a.h / ROW).round().clamp(1., 7.) as usize;
    let top = if st.selected < st.results.len() { st.search_top.max((st.selected + 1).saturating_sub(count)) } else { st.search_top };
    for (i, h) in st.results.iter().enumerate().skip(top).take(count) {
        let q = a.cut_top(ROW).inset(0., 1.5);
        let on = st.selected == i;
        if on {
            ui.out.ring = Some((q, 13.));
        }
        let spot = ui.spot(q, &format!("{}, {}, {}", h.title, h.kind, h.sub), 13., Act::Result(i, st.result_revision));
        spot.role = Role::Radio(on);
        let mut r = q.inset(12., 0.);
        ui.picture(&h.icon, r.cut_left(32.).center(30., 30.));
        r.cut_left(12.);
        let sub = if h.sub.is_empty() { h.kind.into() } else { format!("{} · {}", h.kind, h.sub) };
        ui.text(&h.title, rect(r.x, r.y + 4., r.w, 22.), 14., 600, c.text);
        ui.text(&sub, rect(r.x, r.y + 26., r.w, 19.), 12., 400, c.dim);
    }
}
