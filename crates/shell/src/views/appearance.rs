//! The same desktop preview is used during setup and on the Appearance page.
use crate::ui::{g, Ui};
use smooth_core::color::{rgb, Color};
use smooth_core::config::{Edge, Glass};
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};
use std::time::Instant;

pub fn materials() -> [(Glass, &'static str); 4] {
    [Glass::Liquid, Glass::Live, Glass::Wallpaper, Glass::Solid].map(|kind| (kind, material_name(kind)))
}

pub fn material_name(kind: Glass) -> &'static str {
    match kind {
        Glass::Liquid => "Liquid Glass",
        Glass::Live => tr("Live"),
        Glass::Wallpaper => tr("Wallpaper"),
        Glass::Solid => tr("Solid"),
    }
}

pub fn desktop(ui: &Ui, r: Rect) {
    if !ui.p.sees(r) {
        return;
    }
    let c = ui.c;
    let look = &ui.st.cfg.look;
    let backdrop = rgb(0x171a38);
    let lilac = rgb(0x8476d5);
    let art = ui.st.preview_art.get_or_init(|| {
        let px = smooth_platform::image::decode(include_bytes!("../../res/dusk.png"), 1280).ok()?;
        Some(smooth_compose::Bitmap::new(px.w, px.h, px.bgra))
    });
    if let Some(b) = art {
        ui.p.image(b, r, 20.0, 1.0);
    } else {
        ui.p.fill_gradient(r, 20.0, &[(0.0, backdrop), (0.50, lilac), (1.0, rgb(0x171b36))], false);
    }
    ui.p.stroke(r, 20.0, 1.0, Color::WHITE.alpha(0.35));

    // The setup wizard animates the edge while the user changes its position.
    let top = ui.st.cfg.bar.edge == Edge::Top;
    let edge = if !ui.st.look.animations || (ui.st.preview_edge.target() < 0.5) != top {
        if top {
            0.0
        } else {
            1.0
        }
    } else {
        ui.st.preview_edge.value(Instant::now()).clamp(0.0, 1.0)
    };
    let h = 34.0;
    let depth = match look.glass {
        _ if !ui.st.look.transparency => 0.0,
        Glass::Liquid => look.refraction,
        Glass::Live => 0.22,
        Glass::Wallpaper => 0.1,
        Glass::Solid => 0.0,
    };
    let size = (r.h - 60.0).min(r.w * 0.40).max(1.0);
    let mark = r.center(size, size).offset(0.0, (0.5 - edge) * (h + 8.0));
    ui.p.glow(mark.center(size * 1.75, size * 0.95), c.accent.alpha(0.34));
    crate::brand::panes(ui.p, mark, &c, depth, look.tint);

    let y = r.y + 10.0 + edge * (r.h - h - 20.0);
    let bar = rect(r.x + 12.0, y, r.w - 24.0, h);
    let draw_glass = |a: Rect| {
        let q = a.h / 2.0;
        ui.p.fill(a.offset(0.0, 3.0), q, Color::BLACK.alpha(0.24));
        match look.glass {
            _ if !ui.st.look.transparency => ui.p.fill(a, q, c.solid),
            Glass::Solid => ui.p.fill(a, q, c.solid),
            Glass::Wallpaper => {
                ui.p.fill(a, q, backdrop);
                ui.p.fill_gradient(a, q, &[(0.0, c.tint.0), (1.0, c.tint.1)], false);
            }
            Glass::Live => {
                ui.p.fill(a, q, backdrop.mix(lilac, 0.17));
                ui.p.fill_gradient(a, q, &[(0.0, c.tint.0), (1.0, c.tint.1)], false);
                ui.p.stroke(a, q, 1.0, c.rim);
            }
            Glass::Liquid => {
                let highlight = 0.24 + look.refraction * 0.34;
                let over_window = (a.cx() - mark.cx()).abs() < mark.w * 0.5;
                if over_window {
                    let colors = if look.refract_windows { [c.solid, c.accent, rgb(0x8173cd)] } else { [rgb(0x3261b4), rgb(0x513f86), rgb(0x995cd7)] };
                    ui.p.fill_gradient(a, q, &[(0.0, colors[0]), (0.46 - 0.22 * look.refraction, colors[1]), (1.0, colors[2])], true);
                }
                ui.p.fill_gradient(a, q, &[(0.0, c.tint.1), (0.48, c.tint.0), (1.0, c.tint.1)], true);
                ui.p.stroke(a, q, 1.0, Color::WHITE.alpha(highlight));
                ui.p.fill_gradient(a.inset(2.0, 2.0), q - 2.0, &[(0.0, lilac.alpha(0.15)), (0.29, Color::WHITE.alpha(0.0)), (1.0, Color::WHITE.alpha(0.0))], false);
            }
        }
    };
    let mut row = bar;
    let identity = row.cut_left(if r.w >= 360.0 { 103.0 } else { 37.0 }).inset(0.0, 2.0);
    draw_glass(identity);
    let mut app = identity.inset(8.0, 0.0);
    crate::brand::mark(ui.p, app.cut_left(18.0).center(16.0, 16.0), &c);
    if app.w > 38.0 {
        app.cut_left(5.0);
        ui.p.icon(g::FOLDER, app.cut_left(24.0), 12.0, c.text);
        ui.p.icon(g::SEARCH, app.cut_left(24.0), 12.0, c.dim);
    }
    let clock = row.cut_right(if r.w >= 360.0 { 98.0 } else { 75.0 }).inset(0.0, 2.0);
    draw_glass(clock);
    let time = ui.st.clock(18 * 60 + 42);
    let language = if ui.st.input_language.is_empty() { smooth_core::i18n::code().to_ascii_uppercase() } else { ui.st.input_language.clone() };
    ui.center(&format!("{language}   {time}"), clock.inset(6.0, 0.0), 11.5, 650, c.text);

    let mut pill = row.inset(7.0, 0.0);
    if pill.w > 0.0 {
        pill = pill.center(pill.w.min(234.0), h);
        draw_glass(pill);
        let mut content = pill.inset(9.0, 0.0);
        if ui.st.mods.music() && content.w >= 75.0 {
            let star = content.cut_left(19.0);
            ui.p.circle(star.cx(), star.cy(), 8.5, rgb(0x141318));
            ui.center("✦", star, 13.0, 750, rgb(0xffcc00));
            content.cut_left(7.0);
        }
        if content.w >= 102.0 {
            let play = content.cut_right(19.0);
            ui.p.icon(g::PLAY, play, 10.5, c.accent);
        }
        ui.center(tr("Your music"), content, 12.0, 700, c.text);
    }
}
