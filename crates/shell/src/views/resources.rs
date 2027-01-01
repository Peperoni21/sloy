//! The same choices, effective limits and hit targets in setup and Settings.
use crate::state::{Act, State};
use crate::ui::{g, Kind, Role, Ui};
use smooth_core::config::ResourceMode::{self, *};
use smooth_core::i18n::{decimal_comma, tr};
use smooth_core::Rect;
use std::rc::Rc;

pub fn label(mode: ResourceMode) -> &'static str {
    match mode {
        Quality => tr("Quality mode"),
        Balanced => tr("Balanced"),
        Performance => tr("Performance mode"),
        SuperPerformance => tr("Super performance"),
    }
}

pub fn preload_note(st: &State) -> &'static str {
    if st.cfg.general.resource_mode.preload_ms().is_none() {
        tr("Paused in this mode")
    } else {
        ""
    }
}

fn sizes(width: f32) -> (f32, f32, f32) {
    if width < 350. {
        (114., 150., 108.)
    } else if width < 510. {
        (100., 128., 88.)
    } else {
        (60., 86., 34.)
    }
}

pub fn height(width: f32) -> f32 {
    let (header, row, foot) = sizes(width);
    header + row * ResourceMode::ALL.len() as f32 + foot
}

pub fn cards(mut area: Rect) -> impl Iterator<Item = (ResourceMode, Rect)> {
    let (header, row, _) = sizes(area.w);
    area.cut_top(header);
    ResourceMode::ALL.iter().copied().map(move |mode| (mode, area.cut_top(row).inset(1., 4.)))
}

fn consumption(st: &State, mode: ResourceMode) -> (String, String) {
    let meter = &st.resources;
    if st.cfg.general.resource_mode == mode && meter.pending {
        return (tr("Measuring…").into(), String::new());
    }
    let Some((_, reading)) = meter.results.iter().find(|(m, _)| *m == mode) else {
        let action = if st.cfg.general.resource_mode == mode { tr("Measure again") } else { tr("Apply and measure") };
        return (action.into(), String::new());
    };
    let Some(m) = reading else { return (tr("Retry measurement").into(), String::new()) };
    let mib = tr("MiB");
    let (gpu, vram) = m.usage.gpu.map_or_else(|| ("—".into(), "—".into()), |g| (format!("{:.2}%", g.percent), format!("{:.1} {mib}", g.dedicated as f64 / 1048576.)));
    let frame = m.cpu_p95.map_or_else(|| "—".into(), |ms| format!("{ms:.2} {}", tr("ms")));
    let mut load = format!("GPU {gpu}   ·   CPU {:.2}%", m.usage.cpu_percent);
    let mut memory = format!("VRAM {vram}   ·   RAM {:.1} {mib}   ·   {:.1} FPS   ·   p95 {frame}", m.usage.private_bytes as f64 / 1048576., m.fps);
    if decimal_comma() {
        load = load.replace('.', ",");
        memory = memory.replace('.', ",");
    }
    (load, memory)
}

/// A miniature of the selected material, painted with simple shapes even
/// when all four choices are visible. Never allocate a preview GPU here.
fn swatch(ui: &Ui, r: Rect, mode: ResourceMode) {
    use smooth_core::color::{rgb, Color};
    use smooth_core::rect;
    let c = ui.c;
    let flat = mode == SuperPerformance;
    let glass = !mode.opaque() && ui.st.look.transparency && ui.st.cfg.look.glass != smooth_core::config::Glass::Solid;
    ui.p.fill_gradient(r, 9., &[(0., rgb(0x148cb8)), (0.52, rgb(0x936bde)), (1., rgb(0xfa9190))], true);
    for (x, w, n) in [(6., 23., 1), (32., 43., 3), (78., 20., 1)] {
        let pill = rect(r.x + x, r.cy() - 8., w, 16.);
        if !flat {
            ui.p.fill(pill.offset(0., 2.), 8., Color::BLACK.alpha(0.18));
        }
        ui.p.fill(pill, 8., c.solid.alpha(if glass { 0.40 } else { 1. }));
        if !flat {
            ui.p.stroke(pill, 8., 1., Color::WHITE.alpha(if glass { 0.75 } else { 0.32 }));
        }
        for i in 0..n {
            let dx = 9. * (i as f32 - (n - 1) as f32 * 0.5);
            ui.p.fill(pill.center(if n == 3 { 5. } else { 9. }, 4.).offset(dx, 0.), 2., c.text.alpha(0.90));
        }
    }
}

pub fn draw(ui: &mut Ui, mut area: Rect) {
    let c = ui.c;
    let narrow = area.w < 350.;
    let compact = area.w < 510.;
    let rows = cards(area);
    let (header, row, foot) = sizes(area.w);
    let mut head = area.cut_top(header).inset(4., 0.);
    let mut title = head.cut_top(32.);
    let refresh = title.cut_right(if compact { 32. } else { 135. });
    ui.text(tr("Operating mode"), title, 22., 760, c.text);
    if compact {
        ui.icon_button(refresh, g::RESTART, tr("Measure again"), Act::MeasureResources);
    } else {
        ui.button(refresh, Some(g::RESTART), tr("Measure again"), Kind::Normal, Act::MeasureResources);
    }
    head.cut_top(3.);
    ui.para(tr("Move the pointer along the bar for 3 s. Includes mods and WebView2."), head, 12.5, c.dim);
    let requested = ui.st.requested_glass_rate(ui.ctx.monitor);
    for (mode, r) in rows {
        let selected = mode == ui.st.cfg.general.resource_mode;
        let ink = if selected { c.accent } else { c.dim };
        ui.tile(r, 16., if selected { c.accent.alpha(if c.dark { 0.16 } else { 0.10 }) } else { c.card });
        if selected {
            ui.p.stroke(r, 16., 1.5, c.accent);
        }
        let mut a = r.inset(if compact { 12. } else { 17. }, 5.);
        let mut top = a.cut_top(29.);
        let radio = top.cut_right(22.).center(19., 19.);
        if selected {
            ui.p.fill(radio, 10., c.accent);
            ui.p.icon(g::CHECK, radio, 11., c.on_accent);
        } else {
            ui.p.stroke(radio, 10., 1.25, c.dim.alpha(0.65));
        }
        let icon = match mode {
            Quality => g::SCREEN,
            Balanced => g::SPEED,
            Performance => g::LEAF,
            SuperPerformance => g::WINDOW,
        };
        if area.w >= 300. {
            ui.p.icon(icon, top.cut_left(22.), 17., ink);
            top.cut_left(8.);
        }
        let (load, memory) = consumption(ui.st, mode);
        let color = if selected { c.text } else { c.dim };
        if compact {
            ui.text(&load, a.cut_top(22.), 12.5, 550, color);
        } else {
            let w = ui.p.measure(&load, 12.5, 600) + 12.;
            ui.right(&load, top.cut_right(w + 10.).inset(5., 0.), 12.5, 600, color);
        }
        let size = (16. * top.w / ui.p.measure(label(mode), 16., 700).max(1.)).clamp(10., 16.);
        ui.text(label(mode), top, size, 700, c.text);
        let material = match mode {
            Quality | Balanced if !ui.st.look.transparency => tr("Solid").into(),
            Quality | Balanced if ui.st.cfg.look.glass != smooth_core::config::Glass::Liquid => super::appearance::material_name(ui.st.cfg.look.glass).into(),
            Quality | Balanced => format!("Liquid Glass · {:.0} {}", mode.glass_hz(requested), tr("Hz")),
            Performance => tr("Solid with shadows").into(),
            SuperPerformance => tr("Flat, no effects").into(),
        };
        let counters = format!("{} {} {}", tr("Bar counters"), 60_000 / mode.counter_ms(), tr("per minute"));
        let hover = mode.preload_ms().map_or_else(|| tr("On click").to_lowercase(), |ms| format!("{} {} {}", tr("Hover").to_lowercase(), ms, tr("ms")));
        let settings = format!("{material}   ·   {counters}   ·   WebView2 {hover}");
        let detail = format!("{load}. {memory}. {settings}.");
        let lines = if memory.is_empty() {
            match mode {
                Quality => tr("Full refresh rate and all selected effects"),
                Balanced => tr("Later preload and fewer counter updates"),
                Performance => tr("No blur or refraction. Animations stay on."),
                SuperPerformance => tr("No glass, shadows or motion"),
            }
        } else {
            &memory
        };
        if a.w >= 600. {
            swatch(ui, a.cut_right(104.).center(104., 32.), mode);
            a.cut_right(10.);
        }
        for (text, ink) in [(lines, color), (settings.as_str(), c.dim)] {
            if compact {
                ui.para(text, a.cut_top(if narrow { 38. } else { 30. }), 11.5, ink);
            } else {
                let size = (12.5 * a.w / ui.p.measure(text, 12.5, 520).max(1.)).clamp(10., 12.5);
                ui.text(text, a.cut_top(20.), size, 520, ink);
            }
        }
        let action = if selected { Act::MeasureResources } else { Act::Set(Rc::new(move |cfg| cfg.general.resource_mode = mode)) };
        let spot = ui.spot(r, label(mode), 16., action);
        spot.tip = Some(if selected { tr("Measure again") } else { tr("Apply and measure") }.into());
        spot.role = Role::Radio(selected);
        spot.detail = detail;
    }
    area.cut_top(ResourceMode::ALL.len() as f32 * row);
    let foot = area.cut_top(foot).inset(4., 6.);
    ui.para(tr("FPS counts redraws. p95 is the CPU time within which 95% of frames are ready."), foot, 12., c.dim);
}

pub fn setup_height(w: f32) -> f32 {
    if w < 600. {
        744.
    } else {
        464.
    }
}

pub fn setup(ui: &mut Ui, mut a: Rect) {
    use smooth_core::rect;
    let st = ui.st;
    let meter = &st.resources;
    let hw = meter.hardware;
    let current = st.cfg.general.resource_mode;
    let hz = st.requested_glass_rate(ui.ctx.monitor);
    let sample = meter.results.iter().find(|(m, _)| *m == current);
    let measured = sample.and_then(|(_, v)| v.as_ref()).filter(|_| !meter.pending);
    let (pick, why) = hw.advice(measured, current, hz);
    let c = ui.c;
    let narrow = a.w < 600.;
    let mut top = a.cut_top(38.);
    let refresh = top.cut_right(if narrow { 36. } else { 164. });
    ui.button(refresh, Some(g::RESTART), if narrow { "" } else { tr("Test again") }, Kind::Normal, Act::MeasureResources).label = tr("Test again").into();
    ui.text(tr("Your PC"), top, 26., 800, c.text);
    a.cut_top(9.);
    let panel = a.cut_top(if narrow { 204. } else { 138. });
    ui.tile(panel, 18., c.accent.alpha(if c.dark { 0.14 } else { 0.10 }));
    let mut inner = panel.inset(16., 10.);
    let mut head = inner.cut_top(24.);
    let hardware =
        if hw.gib == 0 || hw.threads == 0 { tr("System information unavailable").to_string() } else { format!("{}  {}   ·   {}  {} {}", tr("CPU threads"), hw.threads, tr("RAM"), hw.gib, tr("GB")) };
    ui.text(&hardware, head, 12., 640, c.dim);
    let status = if meter.pending {
        tr("Testing Layers for 3 seconds…")
    } else if sample.is_some() && measured.is_none() {
        tr("Retry measurement")
    } else {
        tr("Recommended")
    };
    if !narrow {
        ui.right(status, head.cut_right(head.w * 0.52), 12., 700, c.text);
    }
    let mut rec = inner.cut_top(34.);
    if pick != current && !narrow && !meter.pending {
        ui.button(rec.cut_right(132.), None, tr("Apply"), Kind::Primary, Act::Set(Rc::new(move |cfg| cfg.general.resource_mode = pick)));
    }
    let text = if narrow { format!("{} · {}", tr("Recommended"), label(pick)) } else { label(pick).into() };
    let font = (21. * rec.w / ui.p.measure(&text, 21., 780).max(1.)).clamp(11., 21.);
    ui.text(&text, rec, font, 780, c.text);
    let reason = if meter.pending { tr("Preliminary choice based on memory, CPU and power.") } else { tr(why) };
    ui.para(reason, inner.cut_top(if narrow { 43. } else { 23. }), 12.5, c.dim);
    if meter.pending {
        if narrow {
            ui.para(status, inner.cut_top(38.), 12., c.text);
        }
        let mut track = inner.center(inner.w, 6.);
        ui.p.fill(track, 3., c.line);
        ui.p.fill(track.cut_left(track.w * meter.progress()), 3., c.accent);
    } else if let Some(m) = measured {
        let gpu = m.usage.gpu.map_or("—".into(), |g| format!("{:.1}%", g.percent));
        let p95 = m.cpu_p95.map_or("—".into(), |ms| format!("{ms:.2} {}", tr("ms")));
        let mut stats = format!("CPU {:.1}%   ·   GPU {gpu}   ·   RAM {:.0} {}   ·   p95 {p95}", m.usage.cpu_percent, m.usage.private_bytes as f64 / 1048576., tr("MiB"));
        if decimal_comma() {
            stats = stats.replace('.', ",");
        }
        ui.para(&stats, inner, 13., c.text);
    } else {
        ui.para(if sample.is_some() { tr("No reading. The recommendation uses hardware only.") } else { tr("Run the test to check this mode.") }, inner, 12.5, c.text);
    }
    a.cut_top(10.);
    let mut pair = Vec::new();
    for (i, mode) in ResourceMode::ALL.iter().copied().enumerate() {
        let r = if narrow {
            a.cut_top(102.).inset(0., 3.)
        } else {
            if i % 2 == 0 {
                pair = a.cut_top(104.).inset(0., 4.).columns(2, 10.);
            }
            pair[i % 2]
        };
        let on = mode == current;
        ui.tile(r, 16., if on { c.accent.alpha(0.13) } else { c.card });
        if on {
            ui.p.stroke(r, 16., 1.5, c.accent);
        }
        let mut row = r.inset(13., 10.);
        let mut title = row.cut_top(30.);
        if on {
            ui.p.icon(g::CHECK, title.cut_right(22.), 15., c.accent);
        }
        if pick == mode {
            ui.p.icon(g::BOLT, title.cut_right(23.), 15., c.text);
        }
        let font = (16. * title.w / ui.p.measure(label(mode), 16., 730).max(1.)).clamp(11., 16.);
        ui.text(label(mode), title, font, 730, c.text);
        let note = match mode {
            Quality => tr("Full refresh rate and all selected effects"),
            Balanced => tr("Later preload and fewer counter updates"),
            Performance => tr("No blur or refraction. Animations stay on."),
            SuperPerformance => tr("No glass, shadows or motion"),
        };
        if row.w > 330. {
            swatch(ui, row.cut_right(104.).center(104., 32.), mode);
            row.cut_right(8.);
        }
        ui.para(note, rect(row.x, row.y + 3., row.w, row.h - 1.), 12.5, c.dim);
        let act = if on { Act::MeasureResources } else { Act::Set(Rc::new(move |cfg| cfg.general.resource_mode = mode)) };
        let spot = ui.spot(r, label(mode), 16., act);
        spot.role = Role::Radio(on);
        spot.detail = format!("{note} · {:.0} {} · {}", mode.glass_hz(hz), tr("Hz"), if on { tr("Measure again") } else { tr("Apply and measure") });
    }
    a.cut_top(6.);
    ui.para(tr("Select a mode to apply and test it. The test measures Layers, including active players and mods."), a.cut_top(if narrow { 56. } else { 32. }), 12., c.dim);
    if measured.is_some() && !narrow {
        ui.para(tr("FPS counts redraws. p95 is the CPU time within which 95% of frames are ready."), a, 12., c.dim);
    }
}
