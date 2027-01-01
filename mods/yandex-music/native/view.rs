//! Smooth draws the frame, controls and startup state. The live player occupies
//! exactly the same inset as the placeholder, in the overlay's input window.
use super::bar;
use crate::layout;
use crate::music::Command;
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_core::config::{Edge, Island};
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};

pub const RADIUS: f32 = 18.0;
const INSET: f32 = 10.0;
pub const HEAD: f32 = 60.0;

pub fn name(st: &State) -> &'static str {
    if st.mods.spotify() {
        "Spotify"
    } else {
        tr("Yandex Music")
    }
}
pub fn error(st: &State) -> &'static str {
    if st.mods.spotify() {
        tr("Could not start Spotifast")
    } else {
        tr("Could not open Yandex Music")
    }
}

pub fn size(st: &State, sh: &Shared, ctx: Ctx) -> (f32, f32) {
    if st.mods.spotify() {
        let w = 1024_f32.min(ctx.w - 24.);
        let h = 730_f32.min(ctx.h - 24.);
        if st.cfg.bar.floating_panels {
            let r = layout::popover(st, ctx, Rect::default(), (w, h));
            return (r.w, r.h);
        }
        let status = bar::size(st, sh, ctx, Island::Status).0;
        let room = ctx.w - status - 10. - 2. * (bar::slot(st.bar_on(ctx.monitor)) + layout::MARGIN + layout::GAP);
        return (if room >= 790. { w.min(room) } else { w }, h);
    }
    if st.cfg.bar.floating_panels {
        let r = layout::popover(st, ctx, Rect::default(), (864.0, 644.0));
        return (r.w, r.h);
    }
    // Keep room for the tray, Start and the app overflow control.
    let status = bar::size(st, sh, ctx, Island::Status).0;
    let other = status + 10.0 + 2.0 * bar::slot(st.bar_on(ctx.monitor)) + 2.0 * (layout::MARGIN + layout::GAP);
    let room = ctx.w - other;
    let width = if room < 460.0 { ctx.w - 2.0 * layout::MARGIN } else { room.min(864.0) };
    (width, (ctx.h - 2.0 * layout::MARGIN).min(644.0))
}

pub fn body(r: Rect) -> Rect {
    rect(r.x + INSET, r.y + HEAD, r.w - INSET * 2.0, r.h - HEAD - INSET)
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let area = ui.p.area();
    let mut head = rect(16.0, 0.0, area.w - 32.0, HEAD);
    let gold = smooth_core::color::rgb(if st.mods.spotify() { 0x1ed760 } else { 0xffcc00 });
    if c.dark {
        let shade = smooth_core::color::rgb(0x121214);
        ui.p.fill_gradient(area, 28.0, &[(0.0, shade.alpha(0.44)), (HEAD * 0.5 / area.h, shade.alpha(0.60)), (HEAD / area.h, shade.alpha(0.28)), (1.0, shade.alpha(0.08))], false);
    }
    music_mark(ui, head.cut_left(32.0));
    head.cut_left(8.0);
    let collapse = if st.bar_on(ui.ctx.monitor).edge == Edge::Top { '\u{E70E}' } else { g::DOWN };
    ui.icon_button(head.cut_right(36.0).center(34.0, 34.0), collapse, tr("Collapse"), Act::Close);
    ui.icon_button(head.cut_right(36.0).center(34.0, 34.0), g::HOME, tr("Home"), Act::Open(What::Home(Island::Pill)));
    if st.mods.spotify() {
        ui.icon_button(head.cut_right(36.).center(32., 32.), g::GLOBE, tr("Open Spotify in browser"), Act::Music(Command::Browser));
    } else if head.w > 220.0 {
        head.cut_right(10.0);
        let mut nav = head.cut_right(106.0).center(106.0, 32.0);
        ui.p.fill(nav, 16.0, c.card);
        nav.cut_left(2.0);
        for (glyph, name, cmd) in [(g::LEFT, "Back", Command::Back), (g::RIGHT, "Forward", Command::Forward), ('\u{E72C}', "Refresh", Command::Reload)] {
            ui.icon_button(nav.cut_left(34.0), glyph, tr(name), Act::Music(cmd));
        }
        head.cut_right(12.0);
    }
    let title = name(st);
    let w = ui.p.measure(title, 18.0, 600).ceil() + 4.0;
    ui.text(title, head.cut_left(w.min(head.w)), 18.0, 600, c.text);
    if st.mods.spotify() && head.w >= 150. && !st.music_failed {
        let controls = [
            (g::PREV, tr("Previous"), Command::Previous),
            ('\u{E7A7}', tr("Back 10 seconds"), Command::Rewind),
            ('\u{E768}', tr("Play or pause"), Command::Toggle),
            ('\u{E7A6}', tr("Forward 10 seconds"), Command::Ahead),
            (g::NEXT, tr("Next"), Command::Next),
            ('\u{EB51}', tr("Save or remove track"), Command::Like),
            (g::VOLUME[1], tr("Volume down"), Command::Quieter),
            (g::VOLUME[3], tr("Volume up"), Command::Louder),
        ];
        let count = if head.w >= 304. { 8 } else { 3 };
        let mut row = head.center(count as f32 * 36. + 8., 40.);
        ui.p.fill(row, 20., c.card);
        row.cut_left(4.);
        for (i, (glyph, label, cmd)) in controls.into_iter().enumerate() {
            if count == 3 && !matches!(i, 0 | 2 | 4) {
                continue;
            }
            let r = row.cut_left(36.).center(32., 32.);
            if i == 2 {
                ui.p.fill(r, 16., gold);
                ui.p.icon(glyph, r, 15., smooth_core::color::Color::BLACK);
                ui.spot(r, label, 16., Act::Music(cmd)).tip = Some(label.into());
            } else {
                ui.icon_button(r, glyph, label, Act::Music(cmd));
            }
        }
    } else if !st.mods.spotify() && head.w > 222.0 {
        if let Some(t) = &st.track {
            use smooth_platform::media::{Button, Cmd};
            let mut row = head.center((head.w - 24.0).min(348.0), 42.0);
            let tint = bar::music_color(st);
            ui.p.fill_gradient(row, 17.0, &[(0.0, tint.alpha(0.22)), (1.0, c.card)], true);
            row = row.inset(6.0, 5.0);
            if let Some((_, cover, _)) = &st.cover {
                ui.p.image(cover, row.cut_left(32.0), 11.0, 1.0);
            }
            row.cut_left(8.0);
            if t.can_next {
                ui.icon_button(row.cut_right(30.0), g::NEXT, tr("Next"), Act::Media(Cmd::Press(st.media_target, Button::Next)));
            }
            if st.player_can_toggle() {
                let play = row.cut_right(34.0).center(30.0, 30.0);
                ui.p.circle(play.cx(), play.cy(), 15.0, gold);
                ui.p.icon(if t.playing { g::PAUSE } else { g::PLAY }, play, 13.0, smooth_core::color::Color::BLACK);
                ui.spot(play, if t.playing { tr("Pause") } else { tr("Play") }, 15.0, Act::Media(Cmd::Press(st.media_target, if t.playing { Button::Pause } else { Button::Play })));
            }
            if t.can_prev {
                ui.icon_button(row.cut_right(30.0), g::PREV, tr("Previous"), Act::Media(Cmd::Press(st.media_target, Button::Previous)));
            }
            row.cut_right(5.0);
            if t.artist.is_empty() {
                ui.text(&t.title, row, 12.5, 600, c.text);
            } else {
                ui.text(&t.title, row.cut_top(17.0), 12.5, 600, c.text);
                ui.text(&t.artist, row, 11.0, 400, c.dim);
            }
        }
    }
    let r = body(area);
    if let Some(frame) = st.music_preview.upgrade().filter(|_| !st.music_failed) {
        ui.p.image(&frame.image, r, RADIUS, 1.0);
        return;
    }
    ui.p.fill(r, RADIUS, c.card);
    ui.p.fill_gradient(r, RADIUS, &[(0.0, gold.alpha(0.08)), (1.0, gold.alpha(0.0))], false);
    if st.music_failed {
        ui.center(error(st), r.center(r.w, 26.0).offset(0.0, -23.0), 16.0, 600, c.text);
        ui.button(r.center(138.0, 36.0).offset(0.0, 24.0), None, tr("Try again"), Kind::Normal, Act::Music(Command::Reload));
    } else {
        let ink = if c.dark { gold } else { c.text };
        for (i, h) in [12.0, 29.0, 46.0, 23.0, 35.0, 19.0, 9.0].into_iter().enumerate() {
            ui.p.fill(rect(r.cx() + (i as f32 - 3.0) * 9.0 - 2.5, r.cy() - 13.0 - h / 2.0, 5.0, h), 2.5, ink);
        }
        ui.center(tr("Loading music…"), r.center(r.w, 24.0).offset(0.0, 35.0), 13.0, 500, c.dim);
    }
}

/// The same independent target in the pill and the Home header.
pub fn music_mark(ui: &Ui, r: Rect) {
    service_mark(ui, r, ui.st.mods.spotify());
}

pub fn service_mark(ui: &Ui, r: Rect, spotify: bool) {
    if spotify {
        let (x, y) = r.center_point();
        let k = (r.w.min(r.h) / 28.).min(1.);
        ui.p.circle(x, y, 14. * k, smooth_core::color::rgb(0x1ed760));
        for (dy, radius, thick) in [(16., 21., 2.4), (17.5, 18., 2.0), (19., 15., 1.7)] {
            ui.p.arc(x - 1.5 * k, y + dy * k, radius * k, thick * k, -0.055, 0.084, smooth_core::color::rgb(0x111412));
        }
        return;
    }
    let (x, y) = r.center_point();
    ui.p.circle(x, y, 14.0, smooth_core::color::rgb(0x121214));
    let rays = [10.5, 8.0, 10.0, 7.5, 11.0, 9.0, 10.5, 8.5, 10.5, 8.0, 10.0, 8.5];
    let points: [_; 24] = std::array::from_fn(|i| {
        let angle = i as f32 * std::f32::consts::TAU / 24.0 - 0.19;
        let len = if i % 2 == 0 { rays[i / 2] } else { 4.3 };
        (x + angle.cos() * len, y + angle.sin() * len)
    });
    ui.p.polygon(&points, smooth_core::color::rgb(0xffcc00));
}

pub fn music_button(ui: &mut Ui, r: Rect) {
    music_mark(ui, r);
    let name = name(ui.st);
    ui.spot(r, name, r.h / 2.0, Act::Open(What::Music)).tip = Some(name.into());
}
