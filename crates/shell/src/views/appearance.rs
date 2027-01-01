//! The same desktop preview is used during setup and on the Appearance page.
use crate::ui::{g, Ui};
use smooth_compose::Painter;
use smooth_core::appearance::AppearancePreset;
use smooth_core::color::{rgb, Color};
use smooth_core::config::{BarPart, Edge, Glass, Island};
use smooth_core::config::{LiquidPreset, Look, PillPlacement};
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

pub fn preset_name(p: AppearancePreset) -> &'static str {
    match p {
        AppearancePreset::Original => tr("Original"),
        AppearancePreset::Crystal => tr("Crystal"),
        AppearancePreset::Frost => tr("Frost"),
        AppearancePreset::Focus => tr("Focus"),
    }
}

fn palette(ui: &Ui, l: &Look) -> smooth_core::color::Palette {
    let mut c = smooth_core::color::Palette::new(ui.c.dark, ui.c.accent, l.tint);
    if ui.st.look.transparency && !ui.st.cfg.general.resource_mode.opaque() && l.glass == Glass::Liquid {
        c.optics = smooth_core::color::Optics {
            ultra: l.ultra_glass,
            rtx: l.rtx_glass,
            adaptive: false,
            smooth: l.liquid_preset == LiquidPreset::Smooth,
            blur: l.blur,
            fringe: l.fringe,
            stretch: if ui.st.animations() { l.stretch } else { 0. },
        };
    }
    c
}

pub fn card(ui: &mut Ui, r: Rect, preset: AppearancePreset, on: bool) {
    // Keep reading order stable when only part of the list is repainted.
    let label = preset_name(preset);
    let spot = ui.spot(r, label, 15., crate::state::Act::PreviewPreset(Some(preset)));
    spot.role = crate::ui::Role::Toggle(on);
    spot.tip = Some(format!("{} · {label}", tr("Preview")));
    if !ui.p.sees(r) {
        return;
    }
    let mut l = ui.st.cfg.look.clone();
    preset.apply_to(&mut l);
    let c = palette(ui, &l);
    let mut art = r.inset(3., 3.);
    let caption = art.cut_bottom(30.);
    let sky = |p: &Painter, rad| {
        if let Some(Some(image)) = ui.st.preview_art.get() {
            p.image(image, art, rad, 1.);
        } else {
            p.fill_gradient(art, rad, &[(0., rgb(0x4666bd)), (1., rgb(0xcf8795))], true);
        }
    };
    ui.tile(r, 15., if on { c.accent.alpha(0.18) } else { c.card });
    sky(ui.p, 12.);
    let image = if ui.st.look.transparency && !ui.st.cfg.general.resource_mode.opaque() { ui.p.liquid_preview(art, |p| sky(p, 0.)).ok() } else { None };
    let mut inner = art.inset(9., 7.);
    let pill = inner.cut_top(23.).inset(5., 0.);
    inner.cut_top(5.);
    for a in [pill, inner] {
        if !image.as_ref().is_some_and(|im| ui.p.preview_lens(im, a, 11., &c, l.refraction).is_ok()) {
            ui.p.fill(a, 11., c.solid);
        }
    }
    ui.center("18:42", pill, 11., 650, c.text);
    for (i, (a, glyph)) in inner.inset(4., 3.).columns(3, 3.).into_iter().zip([g::WIFI[4], g::SUN, g::SPEAKER]).enumerate() {
        ui.p.fill(a, 8., if i == 0 { c.accent } else { c.card });
        ui.p.icon(glyph, a, 13., if i == 0 { c.on_accent } else { c.text });
    }
    if on {
        ui.p.stroke(r, 15., 2., c.accent);
        let x = art.right() - 7.;
        ui.p.circle(x, art.y + 7., 10., c.accent);
        ui.p.icon(g::CHECK, rect(x - 9., art.y - 2., 18., 18.), 11., c.on_accent);
    }
    ui.center(label, caption, 12.5, 650, c.text);
}

pub fn desktop(ui: &Ui, r: Rect) {
    preview(ui, r, ui.st.bar_on(ui.ctx.monitor));
}

pub(super) fn preview(ui: &Ui, r: Rect, cfg: &smooth_core::config::BarStyle) {
    if !ui.p.sees(r) {
        return;
    }
    let look = &ui.st.appearance.preview(&ui.st.cfg.look);
    let c = palette(ui, look);
    let material = if ui.st.cfg.general.resource_mode.opaque() || !ui.st.look.transparency { Glass::Solid } else { look.glass };
    let backdrop = rgb(0x171a38);
    let lilac = rgb(0x8476d5);
    let art = ui.st.preview_art.get_or_init(|| {
        let px = smooth_platform::image::decode(include_bytes!("../../res/dusk.png"), 1280).ok()?;
        Some(smooth_compose::Bitmap::new(px.w, px.h, px.bgra))
    });
    let sky = |p: &Painter, radius| {
        if let Some(b) = art {
            p.image(b, r, radius, 1.0);
        } else {
            p.fill_gradient(r, radius, &[(0.0, backdrop), (0.50, lilac), (1.0, rgb(0x171b36))], false);
        }
    };
    sky(ui.p, 20.0);
    ui.p.stroke(r, 20.0, 1.0, Color::WHITE.alpha(0.35));

    // The setup wizard animates the edge while the user changes its position.
    let top = cfg.edge == Edge::Top;
    let edge = if !ui.st.animations() || (ui.st.preview_edge.target() < 0.5) != top {
        if top {
            0.0
        } else {
            1.0
        }
    } else {
        ui.st.preview_edge.value(Instant::now()).clamp(0.0, 1.0)
    };
    let h = (cfg.row_height() * 0.85).clamp(29., 48.);
    let depth = match material {
        _ if !ui.st.look.transparency => 0.0,
        Glass::Liquid => look.refraction,
        Glass::Live => 0.22,
        Glass::Wallpaper => 0.1,
        Glass::Solid => 0.0,
    };
    let size = (r.h - 60.0).min(r.w * 0.40).max(1.0);
    let liquid = ui.st.look.transparency && material == Glass::Liquid;
    let windows = liquid && (look.refract_windows || c.optics.smooth);
    let separate = cfg.pill.placement == PillPlacement::Top && cfg.visible(Island::Pill, &ui.st.cfg.bar.order);
    let size = if separate { size.min((r.h - 2. * h - 32.).max(1.)) } else { size };
    let mark = if separate { r.center(size, size).offset(0., if top { h + 4. } else { 0. }) } else { r.center(size, size).offset(0.0, (0.5 - edge) * if windows { -8.0 } else { h + 8.0 }) };
    let logo = |p: &Painter| {
        if size < 16. {
            return;
        }
        if !ui.st.flat() {
            p.glow(mark.center(size * 1.75, size * 0.95), c.accent.alpha(0.34));
        }
        crate::brand::panes(p, mark, &c, depth, look.tint);
    };
    logo(ui.p);

    let y = r.y + 10.0 + edge * (r.h - h - 20.0);
    let width = ((r.w - 24.) * cfg.span / 100.).max(230.).min(r.w - 24.);
    let bar = rect(r.cx() - width / 2., y, width, h);
    let visible = |i| cfg.visible(i, &ui.st.cfg.bar.order);
    if cfg.icons_only {
        let mut apps = bar.center(96., h);
        for glyph in [g::FOLDER, g::SEARCH, g::PLAY] {
            ui.p.icon(glyph, apps.cut_left(32.), 17., c.text);
        }
        return;
    }
    let start = cfg.shows(BarPart::Start);
    let icons = cfg.shows(BarPart::Pinned) || cfg.shows(BarPart::Running);
    let apps = visible(Island::Apps) && (start || icons);
    let language = cfg.shows(BarPart::Language);
    let time = cfg.shows(BarPart::Clock);
    let status = visible(Island::Status) && (language || time);
    let pill = visible(Island::Pill) && (cfg.shows_track() || ui.st.pill_star(ui.ctx.monitor) || cfg.shows(BarPart::Greeting));
    // The logo plays the role of a window. Even in window mode this preview
    // only samples the built-in illustration, never a user's desktop.
    let preview = if liquid && (apps && cfg.background(Island::Apps) || status && cfg.background(Island::Status) || pill && cfg.background(Island::Pill)) {
        let margin = if c.optics.smooth { 64. + 38. * c.optics.blur } else { 32. };
        let start = (y - margin).max(r.y);
        let strip = if cfg.pill.placement != PillPlacement::Bar { r } else { rect(r.x, start, r.w, (bar.bottom() + margin).min(r.bottom()) - start) };
        ui.p.liquid_preview(strip, |p| {
            sky(p, 0.);
            if windows {
                logo(p);
            }
        })
        .ok()
    } else {
        None
    };
    let draw_glass = |i, a: Rect| {
        if !cfg.background(i) {
            return;
        }
        let q = a.h / 2.0;
        if !ui.st.flat() && cfg.shows(BarPart::Shadow) {
            ui.p.fill(a.offset(0.0, 3.0), q, Color::BLACK.alpha(0.24));
        }
        if let Some(image) = &preview {
            if ui.p.preview_lens(image, a, q, &c, depth).is_ok() {
                return;
            }
        }
        match material {
            _ if !ui.st.look.transparency => ui.p.fill(a, q, c.solid),
            Glass::Solid => ui.p.fill(a, q, c.solid),
            Glass::Wallpaper => {
                ui.p.fill(a, q, backdrop);
                ui.p.fill_gradient(a, q, &[(0.0, c.tint.0), (1.0, c.tint.1)], false);
            }
            Glass::Live | Glass::Liquid => {
                ui.p.fill(a, q, backdrop.mix(lilac, 0.17));
                ui.p.fill_gradient(a, q, &[(0.0, c.tint.0), (1.0, c.tint.1)], false);
                ui.p.stroke(a, q, 1.0, c.rim);
            }
        }
    };
    let mut row = bar;
    if apps {
        let w = match (start, icons && bar.w >= 360.) {
            (true, true) => 103.,
            (false, true) => 64.,
            _ => 37.,
        };
        let identity = row.cut_left(w).inset(0.0, 2.0);
        draw_glass(Island::Apps, identity);
        let mut app = identity.inset(8.0, 0.0);
        if start {
            crate::brand::start(ui.p, app.cut_left(18.0).center(18.0, 18.0), ui.st, look.start_icon);
            app.cut_left(5.0);
        }
        if icons && app.w > 16.0 {
            ui.p.icon(g::FOLDER, app.cut_left(24.0), 12.0, c.text);
            if app.w >= 24. {
                ui.p.icon(g::SEARCH, app.cut_left(24.0), 12.0, c.dim);
            }
        }
    }
    if status {
        let clock = row
            .cut_right(if !(language && time) {
                59.
            } else if bar.w >= 360.0 {
                98.0
            } else {
                75.0
            })
            .inset(0.0, 2.0);
        draw_glass(Island::Status, clock);
        let mut text = String::new();
        if language {
            text = if ui.st.input_language.is_empty() { smooth_core::i18n::code().to_ascii_uppercase() } else { ui.st.input_language.clone() };
        }
        if time {
            if language {
                text.extend([' '; 3]);
            }
            text.push_str(&ui.st.clock(18 * 60 + 42));
        }
        ui.center(&text, clock.inset(6.0, 0.0), 11.5, 650, c.text);
    }
    if !pill {
        return;
    }

    let mut pill = if cfg.pill.placement == PillPlacement::Bar {
        row.inset(7., 0.)
    } else {
        let mut b = r.inset(12., 8.);
        if top {
            b.cut_top(h + 8.);
        } else {
            b.cut_bottom(h + 8.);
        }
        crate::layout::detached_pill_rect(b, (180., h), &cfg.pill)
    };
    if pill.w > 0.0 {
        pill = pill.center(pill.w.min(234.0), h);
        draw_glass(Island::Pill, pill);
        let mut content = pill.inset(9.0, 0.0);
        if ui.st.pill_star(ui.ctx.monitor) && content.w >= 75.0 {
            let star = content.cut_left(19.0);
            if ui.st.mods.spotify() {
                super::music::service_mark(ui, star.center(17., 17.), true);
            } else {
                ui.p.circle(star.cx(), star.cy(), 8.5, rgb(0x141318));
                ui.center("✦", star, 13.0, 750, rgb(0xffcc00));
            }
            content.cut_left(7.0);
        }
        if cfg.shows_track() && content.w >= 102.0 {
            let play = content.cut_right(19.0);
            ui.p.icon(g::PLAY, play, 10.5, c.accent);
        }
        if cfg.shows_track() && cfg.track_title {
            ui.center(tr("Your music"), content, 12.0, 700, c.text);
        } else if !cfg.shows_track() && !ui.st.pill_star(ui.ctx.monitor) {
            ui.center(&super::bar::greeting(ui.st), content, 12.0, 700, c.text);
        }
    }
}
