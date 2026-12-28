//! Native mod panels. The shell owns glass, measurement, hit testing and focus.
use crate::mods::Action;
use crate::state::{Act, State};
use crate::ui::{g, Ctx, Kind, Ui};
use smooth_core::i18n::tr;
use smooth_core::mods::WindowAction;
use smooth_core::{rect, Rect};

pub const WEB_RADIUS: f32 = 16.;

pub fn size(st: &State, ctx: Ctx, n: u16) -> (f32, f32) {
    let m = st.mods.get(n);
    let preferred = if let Some(web) = m.filter(|m| m.web_panel()) {
        let spec = &web.package.spec;
        (spec.panel_width.unwrap_or(640) as f32, spec.panel_height.unwrap_or(510) as f32)
    } else {
        let windows = m.is_some_and(|m| m.package.spec.windows);
        let second = m.is_some_and(|m| m.view.buttons.len() > 3);
        (if windows { 422. } else { 348. }, 198. + if windows { 34. } else { 0. } + if second { 44. } else { 0. })
    };
    if st.cfg.bar.floating_panels {
        let r = crate::layout::popover(st, ctx, Rect::default(), preferred);
        return (r.w, r.h);
    }
    let room = ctx.w - 470.;
    let width = preferred.0.min(if room < 300. { ctx.w - 16. } else { room });
    (width, preferred.1.min(ctx.h - 16.))
}
pub fn body(r: Rect) -> Rect {
    rect(r.x + 10., r.y + 54., r.w - 20., r.h - 64.)
}
pub fn draw(ui: &mut Ui, n: u16) {
    let Some(m) = ui.st.mods.get(n) else { return };
    let v = &m.view;
    let c = ui.c;
    let area = ui.p.area();
    let mut a = area.inset(18., 12.);
    let mut row = a.cut_top(36.);
    ui.icon_button(row.cut_right(36.), g::CLOSE, tr("Close"), Act::Close);
    let title = if v.title.is_empty() { &m.package.spec.name } else { &v.title };
    ui.text(title, row, 18., 700, c.text);
    if m.web_panel() {
        let pane = body(area);
        if let Some(image) = &m.preview_panel {
            ui.p.image(image, pane, WEB_RADIUS, 1.);
            return;
        }
        ui.p.fill(pane, WEB_RADIUS, c.card);
        ui.center(if ui.st.web_errors.contains(&n) { tr("Could not connect") } else { tr("Loading…") }, pane, 14., 600, c.dim);
        return;
    }
    a.cut_top(7.);
    let reserve = if v.buttons.len() > 3 { 104. } else { 60. } + if m.package.spec.windows { 34. } else { 0. };
    ui.para(&v.body, a.cut_top((a.h - reserve).clamp(0., 62.)), 13., c.dim);
    if m.package.spec.windows {
        let info = a.cut_top(30.);
        ui.p.fill(info, 10., c.card);
        let target = if ui.pinned { ui.st.mods.pinned_targets.get(&n).map(|(_, t)| t) } else { ui.st.mods.target.as_ref() };
        let caption = target.map_or_else(|| tr("Select an app first"), |t| t.caption.as_str());
        ui.text(caption, info.inset(11., 0.), 13., 600, c.text);
        a.cut_top(4.);
    }
    if let Some(value) = v.progress {
        let track = a.cut_top(5.);
        ui.p.fill(track, 2.5, c.track);
        let width = track.w * value.clamp(0., 1.);
        if width > 0. {
            ui.p.fill(rect(track.x, track.y, width, track.h), 2.5, c.accent)
        }
    }
    a.cut_top(14.);
    let columns = if v.buttons.len() == 4 { 2 } else { 3 };
    for (row, buttons) in v.buttons.chunks(columns).enumerate() {
        let width = (a.w + 8.) / buttons.len() as f32;
        for (i, b) in buttons.iter().enumerate() {
            let r = rect(a.x + width * i as f32, a.y + 44. * row as f32, width - 8., 36.);
            let (label, action) = if let Some(cmd) = b.window { (window_label(cmd), Action::Window(n, b.id.clone(), cmd)) } else { (b.label.as_str(), Action::Button(n, b.id.clone())) };
            ui.button(r, None, label, if i == 0 && row == 0 { Kind::Primary } else { Kind::Normal }, Act::Mod(action));
        }
    }
}
fn window_label(cmd: WindowAction) -> &'static str {
    match cmd {
        WindowAction::SnapLeft => tr("Left half"),
        WindowAction::SnapRight => tr("Right half"),
        WindowAction::Center => tr("Center"),
        WindowAction::Minimize => tr("Minimize"),
        WindowAction::Maximize => tr("Maximize"),
        WindowAction::Restore => tr("Restore"),
    }
}
