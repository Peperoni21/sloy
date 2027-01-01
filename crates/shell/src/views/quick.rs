//! Quick settings: what the status island grows into.
use super::bar::{battery_glyph, net_glyph, percent, volume_glyph};
use crate::state::*;
use crate::ui::*;
use smooth_core::color::Color;
#[cfg(test)]
use smooth_core::config::QuickLayout;
use smooth_core::config::{QuickItem, QuickStyle, QuickTile};
pub(super) mod layout;
use layout::{Cell, Content, Plan};
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};
use smooth_platform::net::{BluetoothAction, BluetoothChange};
use smooth_platform::power::Mode;
use std::rc::Rc;

pub(crate) const W: f32 = 424.0;
const PAD: f32 = 20.0;
const CONNECTIONS: f32 = 72.0;
const LEVEL: f32 = 52.0;
const TILES: f32 = 80.0;
const SESSION: f32 = 56.0;
const CONNECTIONS_BODY: f32 = 2. * CONNECTIONS + 10. + 46. + 2. * 44.;
const FOOT: f32 = 52.0;
const TRAY_COLS: usize = 8;

fn main_tray(st: &State, ctx: Ctx) -> Vec<usize> {
    if st.bar_on(ctx.monitor).quick.tray && (!st.side_by_side || st.more_quick) {
        tray(st)
    } else {
        Vec::new()
    }
}

fn battery(st: &State) -> Option<(&smooth_platform::net::Bluetooth, u8, usize)> {
    let devices = st.net.devices.iter().filter(|d| d.connected).filter_map(|d| Some((d, d.battery?)));
    let (device, level) = devices.clone().min_by_key(|d| d.1)?;
    Some((device, level, devices.count() - 1))
}

pub(super) fn content(st: &State, ctx: Ctx) -> Content {
    let mods = st.bar_on(ctx.monitor).quick.mod_ids.iter().filter(|id| st.mods.shortcut(id).is_some()).count();
    Content { mods, brightness: brightness(st, ctx).is_some(), media: st.track.is_some(), charge: battery(st).is_some(), tray: main_tray(st, ctx).len(), mixer: st.mixer.then(|| session_height(st)) }
}

fn geometry(st: &State, ctx: Ctx, area: Rect) -> Plan {
    layout::plan(area, &st.bar_on(ctx.monitor).quick, st.more_quick, content(st, ctx))
}

fn tray_height(count: usize) -> f32 {
    if count == 0 {
        0.0
    } else {
        42.0 + count.div_ceil(TRAY_COLS) as f32 * 42.0
    }
}

fn tray(st: &State) -> Vec<usize> {
    st.tray.iter().enumerate().filter(|(_, i)| i.available()).map(|(i, _)| i).collect()
}

fn tray_label(st: &State, i: usize) -> String {
    let tip = &st.tray[i].tip;
    if tip.is_empty() {
        tr("App in the background").to_string()
    } else {
        tip.replace(['\r', '\n'], " ")
    }
}

pub(super) fn toggle_pin(key: String) -> Act {
    Act::Set(Rc::new(move |cfg| cfg.bar.toggle_tray_pin(&key)))
}

pub(super) fn tray_icon(ui: &mut Ui, i: usize, q: Rect) {
    let tip = tray_label(ui.st, i);
    let s = ui.spot(q, &tip, 11.0, Act::Tray(i));
    s.alt = Act::TrayMenu(i);
    s.tip = Some(tip);
    ui.picture(&IconRef::File(format!("tray:{i}")), q.center(16.0, 16.0));
}
fn brightness(st: &State, ctx: Ctx) -> Option<&smooth_platform::power::Screen> {
    st.screens.iter().find(|s| s.monitor == ctx.monitor)
}

#[test]
fn brightness_never_controls_a_different_screen() {
    let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: smooth_core::config::Lang::En, accent: None };
    let mut st = State::new(Default::default(), look);
    let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
    st.screens.push(smooth_platform::power::Screen { monitor: 2, level: 0.5 });
    assert!(brightness(&st, ctx).is_none());
    st.screens.push(smooth_platform::power::Screen { monitor: 1, level: 0.3 });
    assert_eq!(brightness(&st, ctx).unwrap().level, 0.3);
}

fn sound_height(st: &State) -> f32 {
    LEVEL + 98. + 32. + st.sound.devices.len().max(1) as f32 * 44. + 44. + session_height(st)
}

pub fn size(st: &State, ctx: Ctx, q: Quick) -> (f32, f32) {
    let h = match q {
        Quick::Main => PAD * 2. + geometry(st, ctx, rect(0., 0., st.bar_on(ctx.monitor).quick.width - 2. * PAD, ctx.h)).preferred + 16. + FOOT,
        Quick::Wifi | Quick::Bluetooth => 440.0,
        Quick::Connections => PAD * 2. + 48. + CONNECTIONS_BODY,
        Quick::Tray => (PAD * 2.0 + 48.0 + tray(st).len().max(1) as f32 * 46.0).min(500.0),
        Quick::Sound => (PAD * 2. + 48. + sound_height(st)).min(620.),
        Quick::Power => PAD * 2.0 + 48.0 + if st.battery.is_some() { 76.0 } else { 0.0 } + if st.mode.is_some() { 28.0 + 40.0 + 12.0 } else { 0.0 } + 28.0 + st.plans.len() as f32 * 42.0 + 44.0,
    };
    let width = st.bar_on(ctx.monitor).quick.width.min(ctx.w - 24.);
    let available = crate::layout::quick_height(st, ctx, width);
    (width, h.min(available))
}

pub fn draw(ui: &mut Ui, q: Quick) {
    let a = ui.p.area().inset(PAD, PAD);
    match q {
        Quick::Main => main(ui, a),
        Quick::Tray => {
            let mut a = a;
            head(ui, &mut a, tr("Show on the bar"), None);
            let n = tray(ui.st).len();
            if n == 0 {
                ui.center(tr("No tray icons"), a, 13.0, 400, ui.c.dim);
            } else {
                ui.out.body = Some((a, n as f32 * 46.0));
            }
        }
        Quick::Wifi => wifi(ui, a),
        Quick::Bluetooth => bluetooth(ui, a),
        Quick::Connections => {
            let mut a = a;
            head(ui, &mut a, tr("Internet and Bluetooth"), None);
            ui.out.body = Some((a, CONNECTIONS_BODY));
        }
        Quick::Sound => {
            let mut a = a;
            let settings = rect(a.right() - 34., a.y, 34., 36.);
            head(ui, &mut a, tr("Volume mixer"), None);
            let label = tr("Windows sound settings");
            ui.icon_button(settings, g::SETTINGS, label, Act::Url("ms-settings:sound".into())).tip = Some(label.into());
            ui.out.body = Some((a, sound_height(ui.st)));
        }
        Quick::Power => power(ui, a),
    }
}

fn head(ui: &mut Ui, a: &mut Rect, title: &str, switch: Option<(bool, Act)>) -> Rect {
    let mut h = a.cut_top(36.0);
    a.cut_top(12.0);
    let parent = if ui.st.from_connections { Quick::Connections } else { Quick::Main };
    ui.icon_button(h.cut_left(34.0).center(32.0, 32.0), g::BACK, tr("Back"), Act::Open(What::Quick(parent)));
    h.cut_left(8.0);
    if let Some((on, act)) = switch {
        ui.toggle(h.cut_right(46.0), 0.0, 12.0, on, title, act);
    }
    ui.text(title, h, 15.0, 600, ui.c.text);
    h
}

/// A wide tile: the left part switches, the arrow leads further.
#[allow(clippy::too_many_arguments)]
fn wide(ui: &mut Ui, r: Rect, glyph: char, title: &str, sub: &str, on: bool, act: Act, more: Option<Act>) {
    let c = ui.c;
    tile_surface(ui, r, 18., on);
    let mut hit = r;
    if more.is_some() {
        hit.cut_right(if r.w < 180. { 36. } else { 40. });
    }
    let charge = (glyph == g::BLUETOOTH && ui.st.bar_on(ui.ctx.monitor).quick.layout != QuickStyle::Glass && on).then(|| battery(ui.st)).flatten();
    let mut toggle = hit;
    if charge.is_some() {
        toggle.h *= 0.5;
    }
    let s = ui.spot(toggle, &format!("{title}: {sub}"), 17.0, act);
    s.tip = Some(format!("{title} · {sub}"));
    if matches!(s.act, Act::Wifi(_) | Act::Bluetooth(_)) {
        s.role = Role::Toggle(on);
    }
    let compact = r.w < 180.;
    let mut a = r.inset(if compact { 8. } else { 12. }, 0.);
    let side = if compact { 32. } else { 40. };
    let i = a.cut_left(side).center(side, side);
    if on {
        ui.p.fill_gradient(i, 20.0, &[(0.0, c.accent.mix(Color::WHITE, 0.10)), (1.0, c.accent)], false);
        ui.p.stroke(i, 20.0, 1.0, Color::WHITE.alpha(0.37));
    } else {
        ui.p.fill(i, 20.0, c.track);
    }
    ui.p.icon(glyph, i, 19.0, if on { c.on_accent } else { c.text });
    a.cut_left(if compact { 6. } else { 10. });
    if let Some(m) = more {
        let b = a.cut_right(24.);
        let label = if matches!(m, Act::Open(What::Quick(Quick::Wifi))) { tr("Choose network") } else { tr("Bluetooth devices") };
        ui.p.fill(rect(b.x - 4., r.y + 11., 1., r.h - 22.), 0.5, c.dim.alpha(0.28));
        a.cut_right(8.);
        ui.p.icon(g::RIGHT, b, 13.0, c.text);
        let arrow = ui.spot(rect(hit.right(), r.y, r.right() - hit.right(), r.h), label, 12., m);
        arrow.tip = Some(label.into());
    }
    ui.text(title, rect(a.x, a.cy() - 21.0, a.w, 21.0), 14.0, 620, c.text);
    let caption = rect(a.x, a.cy() + 1.0, a.w, 19.0);
    if let Some((device, level, others)) = charge {
        let name = &device.name;
        let extra = if others == 0 { String::new() } else { format!(" +{others}") };
        let text = format!("{level}%{extra} · {name}");
        let full = format!("{} · {text}", tr("Device battery"));
        ui.text(&text, caption, 12., 550, if level <= ui.st.cfg.alerts.bluetooth_threshold { c.warn } else { c.dim });
        let key = Some(DeviceRow::of(device));
        ui.spot(rect(hit.x, hit.cy(), hit.w, hit.h / 2.), &full, 10., Act::Charge(key)).tip = Some(full.clone());
    } else {
        ui.text(sub, caption, 12.5, 400, c.dim);
    }
}

fn tile_surface(ui: &Ui, r: Rect, radius: f32, on: bool) {
    let c = ui.c;
    let base = if on { c.active_tile(ui.liquid()) } else { c.card };
    let light = base.alpha((base.a * 1.24).min(1.));
    ui.p.fill_gradient(r, radius, &[(0., light), (1., base.alpha(base.a * 0.82))], false);
    ui.p.stroke(r, radius, 1., if on { c.accent.alpha(0.58) } else { c.line });
}

fn small(ui: &mut Ui, r: Rect, tile: QuickTile, on: Option<bool>, act: Act) {
    let mic = mic_info(ui.st);
    let (mut glyph, mut label) = tile_info(tile);
    if tile == QuickTile::Microphone {
        label = mic.1;
        glyph = match on {
            Some(true) => g::MIC,
            Some(false) => '\u{F781}',
            None => g::INFO,
        };
    }
    let c = ui.c;
    let lit = on == Some(true);
    tile_surface(ui, r, 17., lit);
    if r.h < 56. {
        ui.p.icon(glyph, r, 19., c.text);
        if lit {
            ui.p.circle(r.cx(), r.bottom() - 4., 2., c.accent);
        }
    } else {
        ui.p.icon(glyph, rect(r.x, r.cy() - 26.0, r.w, 26.0), 21.0, c.text);
        let size = if ui.p.measure(label, 12.0, 480) > r.w - 6.0 { 10.5 } else { 12.0 };
        if ui.p.measure(label, size, 480) > r.w - 6. {
            ui.p.text(label, rect(r.x + 3., r.cy() + 3., r.w - 6., 32.), smooth_compose::TextStyle { size, weight: 480, align: smooth_compose::Align::Center, color: c.text, wrap: true });
        } else {
            ui.center(label, rect(r.x + 3.0, r.cy() + 8.0, r.w - 6.0, 19.0), size, 480, c.text);
        }
    }
    let s = ui.spot(r, label, 17.0, act);
    s.alt = item_menu(QuickItem::Action(tile));
    s.tip = Some(
        match glyph {
            g::MOON => tr("Do not disturb"),
            g::BRUSH => {
                if c.dark {
                    tr("Light")
                } else {
                    tr("Dark")
                }
            }
            '\u{E8C6}' => tr("Screenshot"),
            _ => label,
        }
        .into(),
    );
    if let Some(v) = on {
        s.role = Role::Toggle(v);
    }
    if tile == QuickTile::Microphone {
        let (name, status, action) = mic;
        if on.is_none() {
            s.role = Role::Text;
        }
        s.label = [tr("Communications microphone"), status, name, action].into_iter().filter(|v| !v.is_empty()).collect::<Vec<_>>().join(" · ");
        s.tip = Some(format!("{} · {}", s.label, tr("Apps using another input are unaffected")));
    }
}

pub fn mode_name(m: Mode) -> &'static str {
    match m {
        Mode::Efficiency => tr("Efficiency"),
        Mode::Balanced => tr("Balanced"),
        Mode::Performance => tr("Performance"),
    }
}

fn item_menu(item: QuickItem) -> Act {
    Act::Open(What::Menu(Menu::QuickItem(item)))
}

// Include arrows, slider tracks and mute buttons without changing their
// primary actions or the controls on the dedicated mixer page.
fn attach_menu(ui: &mut Ui, start: usize, item: QuickItem) {
    for spot in &mut ui.out.spots[start..] {
        spot.alt = item_menu(item);
    }
}

fn paint(ui: &mut Ui, plan: &Plan, origin: Rect, from: f32, to: f32) {
    let st = ui.st;
    let q = &st.bar_on(ui.ctx.monitor).quick;
    for &(cell, r) in &plan.cells {
        if r.y < from || r.y >= to {
            continue;
        }
        let r = r.offset(origin.x, origin.y - from);
        match cell {
            Cell::Item(item) => {
                let start = ui.out.spots.len();
                match item {
                    QuickItem::Action(tile) => shortcut(ui, r, tile),
                    QuickItem::Tray => background_apps(ui, r, &main_tray(st, ui.ctx)),
                    QuickItem::Brightness | QuickItem::Volume if q.layout == QuickStyle::Glass => vertical(ui, r, item),
                    _ => control(ui, r, item),
                }
                if item != QuickItem::Tray {
                    attach_menu(ui, start, item);
                }
            }
            Cell::Mods => ui.text(tr("Mods"), r.inset(4., 0.), 13., 640, ui.c.dim),
            Cell::Mod(index) => {
                let Some(m) = q.mod_ids.iter().filter_map(|id| st.mods.find(id).filter(|m| m.active)).nth(index) else { continue };
                let mut row = r.inset(5., 3.);
                ui.tile(r, 14., ui.c.card);
                let icon = row.cut_left(40.).center(36., 36.);
                if crate::mods::package::is_player(m.id()) {
                    super::bar::music_button(ui, icon);
                } else {
                    super::bar::mod_button(ui, m, icon);
                }
                let name = &m.package.spec.name;
                ui.text(name, row, 13., 550, ui.c.text);
                let s = ui.out.spots.last_mut().unwrap();
                s.r = r;
                s.act = Act::QuickMod(m.id().to_owned());
                s.detail = m.id().to_owned();
                s.alt = Act::CustomizeBar(Page::QuickActions);
            }
            Cell::Mixer => sessions(ui, r),
            Cell::Player => player(ui, r),
            Cell::Charge => {
                if let Some((device, level, others)) = battery(st) {
                    let name = &device.name;
                    let extra = if others == 0 { String::new() } else { format!("   +{others}") };
                    let title = format!("{} · {name}", tr("Device battery"));
                    ui.tile(r, 15., ui.c.card);
                    let mut a = r.inset(12., 0.);
                    ui.p.icon(g::BLUETOOTH, a.cut_left(26.), 16., ui.c.text);
                    let value = format!("{level}%{extra}");
                    ui.right(&value, a.cut_right(94.), 13., 640, if level <= st.cfg.alerts.bluetooth_threshold { ui.c.warn } else { ui.c.text });
                    ui.text(&title, a, 13., 540, ui.c.text);
                    let label = format!("{title} · {value}");
                    ui.spot(r, &label, 15., Act::Charge(Some(DeviceRow::of(device)))).tip = Some(label.clone());
                    attach_menu(ui, ui.out.spots.len() - 1, QuickItem::Bluetooth);
                }
            }
        }
    }
}

fn player(ui: &mut Ui, r: Rect) {
    let Some(t) = &ui.st.track else { return };
    ui.tile(r, 18., ui.c.card);
    let mut a = r.inset(10., 10.);
    let keys = a.cut_bottom(46.);
    let cover = a.cut_top(36.).cut_left(36.);
    if let Some((_, image, _)) = &ui.st.cover {
        ui.p.image(image, cover, 9., 1.);
    } else {
        ui.picture(&IconRef::App(t.app.clone()), cover);
    }
    a.cut_top(3.);
    ui.text(&t.title, a.cut_top(21.), 14., 650, ui.c.text);
    ui.text(&t.artist, a, 12., 440, ui.c.dim);
    let label = format!("{} · {} · {}", tr("Mini player"), t.title, t.artist);
    ui.spot(rect(r.x, r.y, r.w, keys.y - r.y), &label, 16., Act::Open(What::Player)).tip = Some(label.clone());
    super::home::track_keys(ui, keys, t);
}

fn vertical(ui: &mut Ui, r: Rect, item: QuickItem) {
    let st = ui.st;
    let c = ui.c;
    let (glyph, label) = item_info(item);
    let (v, slide) = if item == QuickItem::Brightness {
        let Some(s) = brightness(st, ui.ctx) else { return };
        (s.level, Slide::Brightness(s.monitor))
    } else {
        (if st.sound.muted { 0. } else { st.sound.volume }, Slide::Volume)
    };
    ui.tile(r, 18., c.card);
    let mut a = r.inset(4., 4.);
    let text = a.cut_top(23.);
    ui.center(&percent(v), text, 14., 650, c.text);
    let icon = a.cut_bottom(36.).center(36., 36.);
    if item == QuickItem::Volume {
        ui.icon_button(icon, volume_glyph(st), if st.sound.muted { tr("Unmute") } else { tr("Mute") }, Act::Mute).role = Role::Toggle(st.sound.muted);
    } else {
        ui.p.icon(glyph, icon, 18., c.text);
    }
    let mut rail = a.center(28., a.h);
    ui.p.fill(rail, 14., c.track);
    if v > 0. {
        let lit = rail.cut_bottom(a.h * v);
        ui.p.fill_gradient(lit, 14f32.min(lit.h / 2.), &[(0., c.accent.mix(Color::WHITE, 0.3)), (1., c.accent)], true);
    }
    ui.p.fill(rect(a.cx() - 8., (rail.bottom() - 2.).clamp(a.y, a.bottom() - 4.), 16., 4.), 2., c.text);
    let s = ui.spot(a, label, 14., Act::Slide(slide));
    s.role = Role::Slider;
    s.axis = Axis::Vertical;
    s.value = v;
    s.tip = Some(format!("{label} · {}", percent(v)));
}

fn control(ui: &mut Ui, r: Rect, item: QuickItem) {
    let (st, c) = (ui.st, ui.c);
    let n = &st.net;
    match item {
        QuickItem::Network => {
            let name = if n.name.is_empty() { tr("Not connected") } else { &n.name };
            match n.wifi {
                Some(on) if n.wireless || n.name.is_empty() => {
                    wide(ui, r, if on { net_glyph(st) } else { g::WIFI[0] }, "Wi-Fi", if on { name } else { tr("Off") }, on, Act::Wifi(!on), Some(Act::Open(What::Quick(Quick::Wifi))))
                }
                w => wide(
                    ui,
                    r,
                    net_glyph(st),
                    tr("Network"),
                    name,
                    n.online,
                    if w.is_some() { Act::Open(What::Quick(Quick::Wifi)) } else { Act::Url("ms-settings:network".into()) },
                    w.map(|_| Act::Open(What::Quick(Quick::Wifi))),
                ),
            }
        }
        QuickItem::Bluetooth => {
            let bt = n.bluetooth.unwrap_or(false);
            let sub = match n.devices.iter().find(|d| d.connected) {
                _ if n.bluetooth.is_none() => tr("Not available"),
                _ if !bt => tr("Off"),
                Some(d) => &d.name,
                None => tr("On"),
            };
            let change = n.bluetooth.map_or_else(|| Act::Url("ms-settings:bluetooth".into()), |on| Act::Bluetooth(!on));
            wide(ui, r, g::BLUETOOTH, "Bluetooth", sub, bt, change, n.bluetooth.map(|_| Act::Open(What::Quick(Quick::Bluetooth))));
        }
        QuickItem::Brightness => {
            let Some(s) = brightness(st, ui.ctx) else { return };
            let mut row = r;
            let label = tr("Customize · {}").replace("{}", tr("Brightness"));
            ui.spot(rect(row.x, row.y, 38., row.h), &label, 14., item_menu(QuickItem::Brightness));
            ui.spot(rect(row.right() - 60., row.y, 60., row.h), &label, 14., item_menu(QuickItem::Brightness));
            ui.p.icon(g::SUN, row.cut_left(38.0), 20.0, c.text);
            ui.right(&percent(s.level), row.cut_right(60.0).inset(5.0, 0.0), 14.0, 540, c.text);
            ui.slider(row, s.level, tr("Brightness"), Slide::Brightness(s.monitor));
        }
        QuickItem::Volume => {
            let row = r;
            let label = tr("Customize · {}").replace("{}", tr("Volume"));
            ui.spot(rect(row.right() - 60., row.y, 60., row.h), &label, 14., item_menu(QuickItem::Volume));
            master_volume(ui, row);
        }
        _ => {}
    }
}

fn master_volume(ui: &mut Ui, mut row: Rect) {
    let (st, c) = (ui.st, ui.c);
    let speaker = row.cut_left(38.0).center(38.0, 38.0);
    let mute = if st.sound.muted { tr("Unmute") } else { tr("Mute") };
    ui.p.icon(volume_glyph(st), speaker, 20.0, c.text);
    let s = ui.spot(speaker, mute, 19.0, Act::Mute);
    s.tip = Some(mute.into());
    s.alt = Act::Open(What::Quick(Quick::Sound));
    s.role = Role::Toggle(st.sound.muted);
    let level = if st.sound.muted { 0.0 } else { st.sound.volume };
    ui.right(&percent(level), row.cut_right(60.0).inset(5.0, 0.0), 14.0, 540, c.text);
    ui.slider(row, level, tr("Volume"), Slide::Volume);
}

fn fixed_header(st: &State, ctx: Ctx, plan: &Plan) -> f32 {
    if st.side_by_side && st.bar_on(ctx.monitor).quick.layout == QuickStyle::Classic {
        plan.header
    } else {
        0.
    }
}

fn main(ui: &mut Ui, a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let plan = geometry(st, ui.ctx, a);
    let mut foot = plan.footer;
    let mut view = plan.viewport;
    let fixed = fixed_header(st, ui.ctx, &plan);
    let slack = (plan.total - view.h).max(0.);
    if slack <= 0.5 || (fixed > 0. && slack <= 32. && !st.more_quick && !st.mixer) {
        paint(ui, &plan, view, 0., f32::INFINITY);
    } else {
        if fixed > 0. {
            paint(ui, &plan, view.cut_top(fixed), 0., fixed);
        }
        ui.out.body = Some((view, plan.total - fixed));
    }
    ui.p.fill(foot.cut_top(1.0), 0.0, c.line);
    foot.cut_top(11.0);
    let button_w = (foot.w / 10.).clamp(36., 38.);
    for (glyph, name, act) in [
        (g::POWER, tr("Power"), Act::Open(What::Menu(Menu::Power))),
        (g::SETTINGS, tr("Layers settings"), Act::Open(What::Settings(Page::Overview))),
        (g::LOCK, tr("Lock"), Act::Session(Session::Lock)),
        (g::EDIT, tr("Customize quick settings"), Act::CustomizeQuick),
    ] {
        ui.icon_button(foot.cut_right(button_w), glyph, name, act).tip = Some(name.into());
    }
    let battery = foot.cut_left(if st.battery.is_some() { 76f32.min(foot.w - 108.) } else { 48. });
    let mut source = battery;
    let power_plan = st.mode.map(mode_name).or(st.plans.iter().find(|p| p.active).map(|p| p.name.as_str())).unwrap_or("");
    let power = if let Some(b) = &st.battery {
        let ink = if b.percent <= 10 && !b.plugged { c.bad } else { c.text };
        ui.p.icon(battery_glyph(b), source.cut_left(28.0), 20.0, ink);
        source.cut_left(5.0);
        ui.text(&format!("{}%", b.percent), source, 13.5, 550, ink);
        let left = b.minutes.map(|m| format!(" · {}", smooth_core::date::span(m as i64 * 60))).unwrap_or_default();
        format!("{} · {}%{left}", tr("Power"), b.percent)
    } else {
        ui.p.icon(if st.mode == Some(Mode::Efficiency) { g::LEAF } else { g::SPEED }, source.cut_left(30.0), 17.0, c.text);
        ui.p.icon(g::RIGHT, source.cut_left(16.0), 10.0, c.dim);
        tr("Power").to_owned()
    };
    let s = ui.spot(battery, &power, 14.0, Act::Open(What::Quick(Quick::Power)));
    s.tip = Some(if power_plan.is_empty() { power } else { format!("{power} · {power_plan}") });
    if let Some(m) = st.in_use.microphone.first().filter(|_| foot.w >= 138.) {
        let mic = foot.cut_left(24.0);
        let label = format!("{} {}", st.app_name(m), tr("is listening"));
        ui.p.icon(g::MIC, mic, 15.0, c.warn);
        let s = ui.spot(mic, &label, 11.0, Act::Url("ms-settings:privacy-microphone".into()));
        s.tip = Some(label);
    }
    let device = st.sound.devices.iter().find(|d| d.id == st.sound.device);
    let glyph = if device.is_some_and(|d| d.headphones) { g::HEADPHONES } else { g::SPEAKER };
    let name = format!("{} · {}", tr("Sound"), device.map_or(tr("No output"), |d| &d.name));
    let q = &st.bar_on(ui.ctx.monitor).quick;
    let more = plan.more || st.side_by_side && q.tray && !tray(st).is_empty();
    let buttons = foot.center(foot.w.min(if more { 128. } else { 84. }), 38.0).columns(if more { 3 } else { 2 }, if foot.w < 114. { 0. } else { 3. });
    let output = ui.icon_button(buttons[0], glyph, &name, Act::Open(What::Quick(Quick::Sound)));
    output.tip = Some(name);
    output.alt = Act::Open(What::Quick(Quick::Sound));
    for (&button, (glyph, label, on, act)) in buttons[1..]
        .iter()
        .zip([('\u{E9E9}', tr("Volume mixer"), st.mixer, Act::Mixer), (if st.more_quick && !st.mixer { g::UP } else { g::MORE }, tr("More controls"), st.more_quick && !st.mixer, Act::MoreQuick)])
    {
        if on {
            ui.tile(button, 14.0, c.accent.alpha(0.24));
        }
        let s = ui.icon_button(button, glyph, label, act);
        s.role = Role::Toggle(on);
        s.tip = Some(if on { tr("Collapse") } else { label }.into());
    }
}

fn background_apps(ui: &mut Ui, mut a: Rect, icons: &[usize]) {
    if icons.is_empty() {
        return;
    }
    a.cut_top(14.0);
    let mut heading = a.cut_top(28.0).inset(4.0, 0.0);
    let label = tr("Pin icons");
    let width = ui.p.measure(label, 13.0, 600).ceil() + 46.0;
    let button = heading.cut_right(width);
    ui.button(button, Some(g::PIN), label, Kind::Normal, Act::Open(What::Quick(Quick::Tray))).alt = item_menu(QuickItem::Tray);
    ui.text(tr("In the background"), heading, 12.5, 600, ui.c.dim);
    ui.spot(heading, tr("Background app icons"), 9., item_menu(QuickItem::Tray)).alt = item_menu(QuickItem::Tray);
    for row in icons.chunks(TRAY_COLS) {
        for (i, r) in row.iter().zip(a.cut_top(42.0).columns(TRAY_COLS, 0.0)) {
            tray_icon(ui, *i, r.center(38.0, 38.0));
        }
    }
}

pub(super) fn item_info(item: QuickItem) -> (char, &'static str) {
    match item {
        QuickItem::Network => (g::WIFI[4], tr("Network")),
        QuickItem::Bluetooth => (g::BLUETOOTH, "Bluetooth"),
        QuickItem::Brightness => (g::SUN, tr("Brightness")),
        QuickItem::Volume => (g::VOLUME[3], tr("Volume")),
        QuickItem::Tray => (g::APPS, tr("Background app icons")),
        QuickItem::Action(tile) => tile_info(tile),
    }
}

pub(super) fn tile_info(tile: QuickTile) -> (char, &'static str) {
    match tile {
        QuickTile::Quiet => (g::MOON, tr("Do not disturb")),
        QuickTile::Focus => (g::FOCUS, tr("Focus")),
        QuickTile::Snip => ('\u{E8C6}', tr("Snip")),
        QuickTile::Theme => (g::BRUSH, tr("Theme")),
        QuickTile::Picker => (g::PICKER, tr("Colour picker")),
        QuickTile::Night => (g::NIGHT, tr("Night light")),
        QuickTile::Cast => (g::CAST, tr("Cast")),
        QuickTile::Microphone => (g::MIC, tr("Microphone")),
        QuickTile::Access => (g::ACCESS, tr("Accessibility")),
    }
}

fn shortcut(ui: &mut Ui, r: Rect, tile: QuickTile) {
    let (st, c) = (ui.st, ui.c);
    let focus = st.timer.as_ref().is_some_and(|t| t.focus);
    let (on, act) = match tile {
        QuickTile::Quiet => (Some(st.cfg.alerts.do_not_disturb), Act::Set(Rc::new(|c| c.alerts.do_not_disturb ^= true))),
        QuickTile::Focus => (Some(focus), if focus { Act::TimerStop } else { Act::Focus }),
        QuickTile::Snip => (None, Act::Url("ms-screenclip:".into())),
        QuickTile::Theme => (Some(c.dark), {
            let dark = c.dark;
            Act::Set(Rc::new(move |c| c.look.theme = if dark { smooth_core::config::Theme::Light } else { smooth_core::config::Theme::Dark }))
        }),
        QuickTile::Picker => (None, Act::ColorPicker),
        QuickTile::Night => (None, Act::Url("ms-settings:nightlight".into())),
        QuickTile::Cast => (None, Act::Url("ms-settings-connectabledevices:devicediscovery".into())),
        QuickTile::Microphone => {
            let req = st.mic.request();
            (req.as_ref().map(|r| r.muted), req.map_or(Act::None, Act::Mic))
        }
        QuickTile::Access => (None, Act::Url("ms-settings:easeofaccess".into())),
    };
    small(ui, r, tile, on, act);
}

fn connections(ui: &mut Ui, mut a: Rect) {
    let (n, c) = (&ui.st.net, ui.c);
    let wifi = match n.wifi {
        None => tr("Not available"),
        Some(false) => tr("Off"),
        Some(true) if n.wireless && !n.name.is_empty() => &n.name,
        Some(true) => tr("Choose network"),
    };
    let bt = match n.bluetooth {
        None => tr("Not available"),
        Some(false) => tr("Off"),
        Some(true) => n.devices.iter().find(|d| d.connected).map_or(tr("Bluetooth devices"), |d| &d.name),
    };
    for (page, title, sub, glyph, radio, settings) in
        [(Quick::Wifi, "Wi-Fi", wifi, g::WIFI[4], n.wifi, "ms-settings:network"), (Quick::Bluetooth, "Bluetooth", bt, g::BLUETOOTH, n.bluetooth, "ms-settings:bluetooth")]
    {
        if page == Quick::Bluetooth {
            a.cut_top(10.);
        }
        let mut row = a.cut_top(CONNECTIONS);
        let on = radio == Some(true);
        ui.tile(row, 18., if on { c.active_tile(ui.liquid()) } else { c.card });
        let switch = radio.map(|on| (row.cut_right(74.).inset(5., 10.), on));
        let open = if radio.is_some() { Act::Open(What::Quick(page)) } else { Act::Url(settings.into()) };
        let spot = ui.spot(row, title, 14., open);
        spot.detail = sub.into();
        spot.tip = Some(format!("{title} · {sub}"));
        let mut content = row.inset(14., 0.);
        let icon = content.cut_left(38.).center(38., 38.);
        ui.p.fill(icon, 19., if on { c.accent } else { c.track });
        ui.p.icon(glyph, icon, 18., if on { c.on_accent } else { c.text });
        content.cut_left(12.);
        ui.p.icon(g::RIGHT, content.cut_right(20.), 13., c.dim);
        content.cut_right(6.);
        ui.text(title, rect(content.x, row.cy() - 22., content.w, 22.), 14., 620, c.text);
        ui.text(sub, rect(content.x, row.cy() + 1., content.w, 19.), 12.5, 400, c.dim);
        if let Some((r, on)) = switch {
            ui.p.fill(rect(row.right(), row.y + 16., 1., row.h - 32.), 0.5, c.dim.alpha(0.3));
            let change = if page == Quick::Wifi { Act::Wifi(!on) } else { Act::Bluetooth(!on) };
            ui.toggle(r, 11., 14., on, title, change);
        }
    }
    a.cut_top(10.);
    ui.text(tr("Windows settings"), a.cut_top(36.).inset(4., 0.), 12.5, 600, c.dim);
    for (glyph, name, url) in [(g::NETWORK, tr("Network and internet"), "ms-settings:network"), (g::BLUETOOTH, tr("Bluetooth devices"), "ms-settings:bluetooth")] {
        let row = a.cut_top(44.).inset(0., 2.);
        ui.tile(row, 12., c.card);
        let mut inside = row.inset(14., 0.);
        ui.p.icon(glyph, inside.cut_left(22.), 15., c.dim);
        inside.cut_left(9.);
        ui.p.icon(g::RIGHT, inside.cut_right(16.), 12., c.dim);
        if url == "ms-settings:network" && !n.wireless && !n.name.is_empty() && inside.w > 220. {
            let width = (inside.w - ui.p.measure(name, 13., 580) - 16.).clamp(0., 110.);
            ui.right(&n.name, inside.cut_right(width), 12., 400, c.dim);
        }
        ui.text(name, inside, 13., 580, c.text);
        ui.spot(row, name, 12., Act::Url(url.into())).detail = tr("Windows settings").into();
    }
}

fn wifi(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    let on = st.net.wifi.unwrap_or(false);
    head(ui, &mut a, "Wi-Fi", st.net.wifi.map(|on| (on, Act::Wifi(!on))));
    let foot = a.cut_bottom(36.0);
    ui.button(foot, None, tr("Network settings"), Kind::Normal, Act::Url("ms-settings:network-wifi".into()));
    a.cut_bottom(10.0);
    if !on {
        ui.empty(a, g::WIFI[0], tr("Wi-Fi is off"), "");
    } else if st.net.blocked {
        ui.empty(rect(a.x, a.y, a.w, a.h - 40.0), g::PLACE, tr("Windows hides the network list"), tr("Allow location access for desktop apps"));
        ui.button(rect(a.cx() - 90.0, a.bottom() - 110.0, 180.0, 34.0), None, tr("Open settings"), Kind::Normal, Act::Url("ms-settings:privacy-location".into()));
    } else if st.net.networks.is_empty() {
        ui.empty(a, g::WIFI[4], tr("Looking for networks…"), "");
    } else {
        let ask = st.wifi_ask.is_some() as u8 as f32 * 46.0;
        ui.out.body = Some((a, st.net.networks.len() as f32 * 48.0 + ask));
    }
}

fn bluetooth(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    let on = st.net.bluetooth.unwrap_or(false);
    let title = head(ui, &mut a, "Bluetooth", st.net.bluetooth.map(|on| (on, Act::Bluetooth(!on))));
    let status = match st.net.bluetooth {
        Some(true) => "Bluetooth",
        Some(false) => tr("Bluetooth is off"),
        None => tr("Bluetooth unavailable"),
    };
    ui.spot(title, status, 9., Act::DeviceInfo(None)).role = Role::Text;
    let foot = a.cut_bottom(36.0);
    ui.button(foot, Some(g::ADD), tr("Devices"), Kind::Normal, Act::Url("ms-settings:bluetooth".into()));
    a.cut_bottom(10.0);
    if !on {
        ui.empty(a, g::BLUETOOTH, if st.net.bluetooth.is_none() { tr("Bluetooth unavailable") } else { tr("Bluetooth is off") }, "");
    } else if st.net.devices.is_empty() {
        ui.empty(a, g::BLUETOOTH, tr("No paired devices"), "");
    } else {
        ui.out.body = Some((a, st.net.devices.len() as f32 * 48.0));
    }
}

fn power(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    head(ui, &mut a, tr("Power"), None);
    if let Some(b) = &st.battery {
        let mut r = a.cut_top(64.0);
        a.cut_top(12.0);
        ui.card(r);
        r = r.inset(16.0, 0.0);
        let ring = r.cut_left(44.0);
        let col = if b.percent <= 15 && !b.plugged { c.bad } else { c.good };
        ui.p.ring(ring.cx(), ring.cy(), 18.0, 4.5, b.percent as f32 / 100.0, col, c.track);
        r.cut_left(12.0);
        ui.text(&format!("{}%", b.percent), rect(r.x, r.cy() - 21.0, r.w, 22.0), 17.0, 600, c.text);
        let sub = if b.charging {
            tr("Charging").to_string()
        } else if b.plugged {
            tr("Plugged in").to_string()
        } else {
            b.minutes.map_or(tr("On battery").to_string(), |m| tr("{} left").replace("{}", &smooth_core::date::span(m as i64 * 60)))
        };
        ui.text(&sub, rect(r.x, r.cy() + 2.0, r.w, 18.0), 12.5, 400, c.dim);
    }
    if let Some(m) = st.mode {
        ui.text(tr("Mode"), a.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
        let items: Vec<_> = [Mode::Efficiency, Mode::Balanced, Mode::Performance].into_iter().map(|x| (mode_name(x).to_string(), x == m, Act::Mode(x))).collect();
        ui.segments(a.cut_top(40.0), &items);
        a.cut_top(12.0);
    }
    ui.text(tr("Plan"), a.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
    for p in &st.plans {
        let r = a.cut_top(42.0).inset(0.0, 2.0);
        choice(ui, r, &p.name, p.active, Act::Plan(p.id), None);
    }
    a.cut_top(8.0);
    ui.button(a.cut_top(36.0), None, tr("Power settings"), Kind::Normal, Act::Url("ms-settings:powersleep".into()));
}

fn choice(ui: &mut Ui, r: Rect, label: &str, on: bool, act: Act, glyph: Option<char>) {
    let c = ui.c;
    ui.p.fill(r, 12.0, if on { c.accent.alpha(0.22) } else { c.card });
    let mut a = r.inset(14.0, 0.0);
    if let Some(icon) = glyph {
        ui.p.icon(icon, a.cut_left(22.), 16., if on { c.accent } else { c.dim });
        a.cut_left(9.);
    }
    if on {
        ui.p.icon(g::CHECK, a.cut_right(20.0), 13.0, c.accent);
    }
    ui.text(label, a, 13.0, if on { 600 } else { 400 }, c.text);
    let truncated = ui.p.measure(label, 13., 600) > a.w;
    let s = ui.spot(r, label, 12.0, act);
    s.role = Role::Radio(on);
    if truncated {
        s.tip = Some(label.into());
    }
}

pub fn body(ui: &mut Ui, q: Quick) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    match q {
        Quick::Tray => {
            for i in tray(st) {
                let r = a.cut_top(46.0).inset(0.0, 2.0);
                let key = st.tray[i].pin_key.clone();
                let label = tray_label(st, i);
                let on = st.cfg.bar.tray_pins.contains(&key);
                ui.p.fill(r, 13.0, c.card);
                ui.toggle(r, 12.0, 13.0, on, &label, toggle_pin(key));
                let mut row = r.inset(12.0, 0.0);
                ui.picture(&IconRef::File(format!("tray:{i}")), row.cut_left(22.0).center(16.0, 16.0));
                row.cut_left(10.0);
                row.cut_right(54.0);
                ui.text(&label, row, 13.0, 500, c.text);
            }
        }
        Quick::Wifi => {
            for w in &st.net.networks {
                let r = a.cut_top(48.0).inset(0.0, 2.0);
                let ask = w.secure && !w.known;
                ui.spot(r, &w.ssid, 12.0, if w.connected { Act::Disconnect } else { Act::Connect(w.ssid.clone(), ask) }).role = Role::Radio(w.connected);
                let mut r = r.inset(12.0, 0.0);
                ui.p.icon(g::WIFI[(w.signal as usize / 25).clamp(1, 4)], r.cut_left(20.0), 16.0, if w.connected { c.accent } else { c.text });
                r.cut_left(12.0);
                if w.secure {
                    ui.p.icon(g::LOCK, r.cut_right(18.0), 11.0, c.faint);
                }
                if w.connected {
                    ui.text(&w.ssid, rect(r.x, r.y + 4.0, r.w, 20.0), 13.0, 600, c.text);
                    ui.text(tr("Connected"), rect(r.x, r.y + 22.0, r.w, 16.0), 11.5, 400, c.dim);
                } else if st.net.failed.as_deref() == Some(&w.ssid) {
                    ui.text(&w.ssid, rect(r.x, r.y + 4.0, r.w, 20.0), 13.0, 400, c.text);
                    ui.text(tr("Could not connect"), rect(r.x, r.y + 22.0, r.w, 16.0), 11.5, 400, c.warn);
                } else {
                    ui.text(&w.ssid, r, 13.0, 400, c.text);
                }
                if st.wifi_ask.as_deref() == Some(&w.ssid) {
                    let mut f = a.cut_top(46.0).inset(0.0, 4.0);
                    ui.button(f.cut_right(90.0), None, tr("Connect"), Kind::Primary, Act::Submit(Field::WifiPassword));
                    f.cut_right(8.0);
                    ui.field(f, Field::WifiPassword, tr("Password"), Some(g::KEY), 13.0);
                }
            }
        }
        Quick::Bluetooth => {
            let change = st.net.bluetooth_change;
            for d in &st.net.devices {
                let mut r = a.cut_top(48.0).inset(12.0, 2.0);
                ui.p.icon(g::BLUETOOTH, r.cut_left(20.0), 15.0, if d.connected { c.accent } else { c.dim });
                r.cut_left(12.0);
                if let Some(address) = d.address.filter(|_| !matches!(change, Some(BluetoothChange::Pending(_)))) {
                    let action = BluetoothAction { address, connect: !d.connected };
                    let label = if d.connected { tr("Disconnect") } else { tr("Connect device") };
                    let width = ui.p.measure(label, 13.0, 600).ceil() + 24.0;
                    ui.button(r.cut_right(width).center(width, 32.0), None, label, Kind::Normal, Act::BluetoothDevice(action)).label = format!("{label} · {}", d.name);
                    r.cut_right(10.0);
                }
                let (status, color) = match change {
                    Some(BluetoothChange::Pending(action)) if d.address == Some(action.address) => (if action.connect { tr("Connecting…") } else { tr("Disconnecting…") }.into(), c.dim),
                    Some(BluetoothChange::Failed(action)) if d.address == Some(action.address) => (if action.connect { tr("Could not connect") } else { tr("Could not disconnect") }.into(), c.warn),
                    _ if d.connected => match d.battery {
                        Some(b) if b <= st.cfg.alerts.bluetooth_threshold => (format!("{} · {b} %", tr("Low battery")), c.warn),
                        Some(b) => (format!("{} · {b} %", tr("Connected")), c.accent),
                        None => (tr("Battery unknown").into(), c.dim),
                    },
                    _ => (tr("Paired").into(), c.dim),
                };
                let label = format!("{} · {status}", d.name);
                if !matches!(change, Some(BluetoothChange::Pending(_))) {
                    let info = ui.spot(r, &label, 9., Act::DeviceInfo(Some(DeviceRow::of(d))));
                    info.role = Role::Text;
                    info.tip = Some(label);
                }
                ui.text(&d.name, rect(r.x, r.y + 4.0, r.w, 20.0), 13.0, 600, c.text);
                ui.text(&status, rect(r.x, r.y + 22.0, r.w, 16.0), 11.5, 500, color);
            }
        }
        Quick::Connections => connections(ui, a),
        Quick::Sound => {
            master_volume(ui, a.cut_top(LEVEL));
            mic_card(ui, a.cut_top(98.).inset(0., 3.));
            ui.text(tr("Play through"), a.cut_top(32.0).inset(4.0, 0.0), 12.5, 600, c.dim);
            if st.sound.devices.is_empty() {
                ui.text(tr("No output"), a.cut_top(44.).inset(4., 0.), 13., 400, c.dim);
            }
            for d in &st.sound.devices {
                let r = a.cut_top(44.0).inset(0.0, 2.0);
                let glyph = if d.headphones { g::HEADPHONES } else { g::SPEAKER };
                choice(ui, r, &d.name, d.id == st.sound.device, Act::Output(d.id.clone()), Some(glyph));
            }
            a.cut_top(12.0);
            ui.text(tr("Apps"), a.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
            a.cut_top(4.0);
            sessions(ui, a);
        }
        Quick::Main => {
            let plan = geometry(st, ui.ctx, a);
            let fixed = fixed_header(st, ui.ctx, &plan);
            paint(ui, &plan, a, fixed, f32::INFINITY);
        }
        _ => {}
    }
}

fn session_height(st: &State) -> f32 {
    st.sound.sessions.len().max(1) as f32 * SESSION
}

fn sessions(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    if st.sound.sessions.is_empty() {
        ui.text(tr("Nothing is playing"), a.cut_top(40.0).inset(4.0, 0.0), 13.0, 400, c.faint);
    }
    for s in &st.sound.sessions {
        let mut r = a.cut_top(SESSION).inset(4.0, 2.0);
        let name = if s.exe.is_empty() { tr("System sounds").to_string() } else { st.app_name(&s.exe) };
        let i = r.cut_left(32.0).center(30.0, 30.0);
        if s.exe.is_empty() {
            ui.p.icon(g::SPEAKER, i, 18.0, c.dim);
        } else {
            ui.picture(&IconRef::App(s.exe.clone()), i);
        }
        ui.spot(i, &format!("{} {name}", if s.muted { tr("Unmute") } else { tr("Mute") }), 9.0, Act::MuteApp(s.exe.clone(), !s.muted)).role = Role::Toggle(s.muted);
        r.cut_left(12.0);
        let mut top = r.cut_top(24.0);
        let level = if s.muted { tr("Muted").to_string() } else { percent(s.volume) };
        let width = (ui.p.measure(&level, 11.5, 400).ceil() + 8.0).max(64.0);
        ui.right(&level, top.cut_right(width), 11.5, 400, c.dim);
        ui.text(&name, top, 12.5, 600, c.text);
        let line = r.cut_top(18.0);
        let v = if s.muted { 0.0 } else { s.volume };
        ui.slider(line, v, &name, Slide::App(s.exe.clone()));
    }
}

pub(super) fn mic_info(st: &State) -> (&str, &'static str, &'static str) {
    use smooth_core::microphone::MicState::*;
    let (name, muted) = match &st.mic.state {
        Missing => return ("", tr("No input"), ""),
        Unavailable => return ("", tr("Not available"), ""),
        Ready { name, muted, .. } => (name.as_str(), *muted),
    };
    if st.mic.pending.is_some() {
        (name, tr("Checking…"), "")
    } else if muted {
        (name, tr("Mic off"), tr("Unmute microphone"))
    } else {
        (name, tr("Mic on"), tr("Mute microphone"))
    }
}

fn mic_card(ui: &mut Ui, r: Rect) {
    let st = ui.st;
    let (name, status, action) = mic_info(st);
    ui.card(r);
    let mut a = r.inset(12., 5.);
    let mut header = a.cut_top(23.);
    ui.p.icon(g::MIC, header.cut_left(24.), 15., ui.c.text);
    ui.text(tr("Communications microphone"), header, 13., 600, ui.c.text);
    let mut row = a.cut_bottom(35.);
    let label = format!("{} · {status} · {name}", tr("Communications microphone"));
    ui.text(name, a, 12., 400, ui.c.dim);
    let hint = format!("{label} · {}", tr("Apps using another input are unaffected"));
    if let Some(req) = st.mic.request() {
        let w = (ui.p.measure(action, 12.5, 550) + 30.).min(row.w * 0.68);
        let b = row.cut_right(w);
        let muted = !req.muted;
        let spot = ui.button(b, None, action, Kind::Normal, Act::Mic(req));
        spot.role = Role::Toggle(!muted);
        spot.label = format!("{action} · {label}");
        spot.tip = Some(hint.clone());
    }
    ui.text(status, row, 12., 550, ui.c.text);
    let spot = ui.spot(r.inset(0., 1.).cut_top(50.), &label, 12., Act::Url("ms-settings:privacy-microphone".into()));
    spot.tip = Some(hint);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v13_editor_hidden_mod() {
        use crate::mods::{package::Package, Registry};
        let mut cfg = smooth_core::config::Config::default();
        let load = |name: &str| Package::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mods").join(name)).unwrap();
        let mut reg = Registry::from_packages(&mut cfg, vec![load("focus")], vec![]);
        reg.items[0].active = true;
        let old = "focus";
        assert_eq!(reg.shortcut(old), Some(0));
        reg.items[0].active = false;
        assert_eq!(reg.shortcut(old), None);
        let mut reg = Registry::from_packages(&mut cfg, vec![load("yandex-music")], vec![]);
        reg.items[0].active = true;
        assert_eq!(reg.shortcut("yandex-music"), Some(0));
        assert_eq!(reg.shortcut(old), None);
    }

    #[test]
    fn v13_quick_layout() {
        use layout::{plan, Cell, Content};
        use smooth_core::config::QuickStyle;
        for &style in QuickStyle::ALL {
            for width in [368., 424., 560.] {
                for count in [0, 1, 4, 8, 9] {
                    let q = QuickLayout { layout: style, width, hidden: QuickTile::ALL[count..].to_vec(), ..Default::default() };
                    for available in [false, true] {
                        for more in [false, true] {
                            let p = plan(rect(0., 0., width - 2. * PAD, 360. - 2. * PAD), &q, more, Content { brightness: available, media: available, charge: true, tray: 4, ..Default::default() });
                            assert!(p.footer.bottom() <= 320. && p.footer.h >= 36. && p.viewport.bottom() <= p.footer.y);
                            let mut actions = vec![];
                            for (i, (cell, r)) in p.cells.iter().enumerate() {
                                assert!(r.w >= 36. && r.h >= 36. && r.right() <= width - 2. * PAD + 0.01 && r.bottom() <= p.total + 0.01);
                                for (_, other) in &p.cells[..i] {
                                    assert!(other.right() <= r.x + 0.01 || r.right() <= other.x + 0.01 || other.bottom() <= r.y + 0.01 || r.bottom() <= other.y + 0.01);
                                }
                                if let Cell::Item(QuickItem::Action(t)) = cell {
                                    actions.push(*t);
                                }
                            }
                            assert_eq!(actions, QuickTile::ALL[..if more { count } else { count.min(4) }]);
                            assert_eq!(p.cells.iter().any(|(c, _)| *c == Cell::Item(QuickItem::Brightness)), available);
                        }
                    }
                }
            }
        }
        let mut q = QuickLayout::default();
        let content = Content { brightness: true, ..Default::default() };
        let classic = plan(Rect::default(), &q, false, content).total;
        q.layout = QuickStyle::Compact;
        assert!(plan(Rect::default(), &q, false, content).total < classic);
    }

    #[test]
    fn v13_quick_slider() {
        let r = rect(30., 10., 46., 120.);
        for (y, v) in [(200., 0.), (130., 0.), (70., 0.5), (10., 1.), (-5., 1.)] {
            assert_eq!(Axis::Vertical.value(r, -3., y), v);
        }
        assert_eq!(Axis::Horizontal.value(r, 53., 15.), 0.5);
        assert!(Axis::Vertical.value(Rect::default(), 0., 0.).is_finite());
    }

    #[test]
    fn mixer_keeps_volume_and_tray_in_place() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: smooth_core::config::Lang::En, accent: None };
        let mut st = State::new(Default::default(), look);
        let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
        let closed = size(&st, ctx, Quick::Main);
        st.mixer = true;
        assert_eq!(size(&st, ctx, Quick::Main), closed);
        assert_eq!(session_height(&st), 56.0);
        st.sound.sessions = vec![smooth_platform::audio::Session { exe: String::new(), volume: 0.5, muted: false, playing: true }; 10];
        assert_eq!(size(&st, ctx, Quick::Main), closed);
        assert_eq!(session_height(&st), 560.0);
    }
}
