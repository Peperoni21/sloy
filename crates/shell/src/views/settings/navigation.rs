//! One map drives the sidebar, section tabs, search breadcrumbs and render targets.
use super::*;

struct Section {
    icon: char,
    label: &'static str,
    tabs: &'static [(Page, &'static str)],
}

use Page::*;
const SECTIONS: &[Section] = &[
    Section { icon: g::HOME, label: "Overview", tabs: &[(Overview, "Overview")] },
    Section { icon: g::APPS, label: "Bar", tabs: &[(Bar, "Size and position"), (BarIslands, "Capsules"), (BarDetails, "Capsule controls"), (BarBehavior, "Behaviour"), (Displays, "Displays")] },
    Section { icon: '\u{E9E9}', label: "Quick settings", tabs: &[(Quick, "Menu layout"), (QuickActions, "Quick actions")] },
    Section { icon: g::BRUSH, label: "Appearance", tabs: &[(Look, "Style"), (Effects, "Glass"), (Motion, "Motion")] },
    Section { icon: g::CALENDAR, label: "Today", tabs: &[(Home, "Contents"), (Alerts, "Notifications")] },
    Section { icon: g::SEARCH, label: "Start and search", tabs: &[(Search, "Start and search")] },
    Section { icon: g::KEYBOARD, label: "Controls", tabs: &[(Keys, "Shortcuts"), (Spaces, "Workspaces")] },
    Section { icon: g::GLOBE, label: "Online services", tabs: &[(Feeds, "Weather and accounts"), (Ai, "AI limits")] },
    Section { icon: '\u{EA86}', label: "Mods", tabs: &[(Mods, "Installed"), (ModGallery, "Gallery")] },
    Section { icon: g::SPEED, label: "Graphics and performance", tabs: &[(Resources, "Graphics and performance")] },
    Section { icon: g::SETTINGS, label: "General", tabs: &[(General, "Language and time"), (Startup, "Startup and Windows"), (Privacy, "Privacy")] },
    Section { icon: g::INFO, label: "About", tabs: &[(About, "About")] },
];

pub fn pages() -> impl Iterator<Item = Page> {
    SECTIONS.iter().flat_map(|s| s.tabs.iter().map(|t| t.0))
}

fn section(p: Page) -> &'static Section {
    SECTIONS.iter().find(|s| s.tabs.iter().any(|t| t.0 == p)).expect("settings page in navigation")
}

pub(super) fn path(p: Page) -> String {
    let group = section(p);
    let name = tr(group.label);
    if group.tabs.len() == 1 {
        return name.into();
    }
    let tab = group.tabs.iter().find(|t| t.0 == p).unwrap();
    format!("{name}  ›  {}", tr(tab.1))
}

fn sidebar(ui: &mut Ui, mut a: Rect, p: Page, searching: bool) -> Rect {
    let c = ui.c;
    let short = a.h < 408.;
    let compact = a.w < 700. || short;
    let rail = a.cut_left(if short {
        106.
    } else if compact {
        74.
    } else if a.w < 830. {
        207.
    } else {
        229.
    });
    let shade = if c.dark { rgb(0x080e24).alpha(0.35) } else { Color::WHITE.alpha(0.28) };
    ui.p.clip(rail);
    ui.p.fill(ui.p.area().inset(1., 1.), 27., shade);
    ui.p.unclip();
    ui.p.fill(rect(a.x, a.y + 16., 1., a.h - 32.), 0., c.line);
    let mut nav = rail.inset(12., 12.);
    let mut brand = nav.cut_top(if short {
        30.
    } else if a.h < 530. {
        42.
    } else {
        60.
    });
    if compact {
        mark(ui, brand.center(28., 28.));
    } else {
        brand.cut_left(10.);
        mark(ui, brand.cut_left(36.).center(34., 34.));
        brand.cut_left(10.);
        ui.text(smooth_core::APP, brand, 21., 780, c.text);
        ui.right(&Version::own().to_string(), brand.inset(10., 0.), 11.5, 550, c.dim);
    }
    nav.cut_top(5.);
    let labels = !compact && a.h >= 544.;
    let group_h = if labels {
        30.
    } else if short {
        0.
    } else {
        8.
    };
    let pitch = ((nav.h - group_h * 3.) / if short { 6. } else { SECTIONS.len() as f32 }).min(47.);
    let mut pair = nav;
    for (i, section) in SECTIONS.iter().enumerate() {
        let target = section.tabs[0].0;
        let heading = match target {
            Bar => Some(tr("Desktop")),
            Search => Some(tr("Tools")),
            Resources => Some(tr("System")),
            _ => None,
        };
        if let Some(title) = heading {
            let r = nav.cut_top(group_h).inset(13., 0.);
            if labels {
                ui.text(title, r.offset(0., 2.), 12., 650, c.dim);
            } else if !short {
                ui.p.fill(rect(r.x, r.cy(), r.w, 1.), 0., c.line);
            }
        }
        let r = if short {
            if i % 2 == 0 {
                pair = nav.cut_top(pitch);
            }
            pair.cut_left(nav.w / 2.).inset(1., 1.)
        } else {
            nav.cut_top(pitch).inset(0., 2.)
        };
        let on = !searching && section.tabs.iter().any(|t| t.0 == p);
        let name = tr(section.label);
        if on {
            let tint = c.accent.alpha(if c.dark { 0.29 } else { 0.16 });
            ui.p.fill_gradient(r, 12., &[(0., tint), (1., tint.alpha(tint.a * 0.43))], true);
            ui.p.stroke(r, 12., 1., c.accent.alpha(0.25));
            let h = (r.h * 0.48).min(18.);
            ui.out.ring = Some((rect(r.x + 4., r.cy() - h * 0.5, 3., h), 1.5));
        }
        let spot = ui.spot(r, name, 12., Act::Open(What::Settings(target)));
        spot.role = Role::Radio(on);
        spot.detail = section.tabs.iter().map(|t| tr(t.1)).collect::<Vec<_>>().join(", ");
        if section.tabs.len() > 1 {
            spot.tip = Some(spot.detail.clone());
        }
        let mut q = r.inset(if rail.w < 220. { 9. } else { 13. }, 0.);
        let icon = if compact {
            spot.tip = Some(if section.tabs.len() > 1 { format!("{name} · {}", spot.detail) } else { name.into() });
            r
        } else {
            let icon = q.cut_left(21.);
            q.cut_left(10.);
            let sub = match target {
                Home => Some(tr("Music and notifications")),
                Keys => Some(tr("Shortcuts and workspaces")),
                Feeds => Some(tr("Weather, calendars and AI")),
                General => Some(tr("Language, startup and data")),
                _ => None,
            };
            if let Some(sub) = sub.filter(|_| r.h >= 39.) {
                ui.text(sub, q.offset(0., 10.), 11.25, 460, c.dim);
                q = q.offset(0., -8.);
            }
            let font = (13.5 * (q.w - 3.) / ui.p.measure(name, 13.5, 680).max(1.)).clamp(11.5, 13.5);
            ui.text(name, q, font, if on { 680 } else { 480 }, c.text);
            icon
        };
        ui.p.icon(section.icon, icon, 16., if on { c.accent.mix(c.text, 0.45) } else { c.dim });
        if target == About && ui.st.update.newer().is_some() {
            ui.p.circle(r.right() - 12., r.cy(), 3.5, c.accent);
        }
    }
    a.inset(if compact { 15. } else { 23. }, if short { 9. } else { 16. })
}

fn tabs(ui: &mut Ui, r: Rect, p: Page, section: &Section) {
    let c = ui.c;
    ui.p.fill(rect(r.x, r.bottom() - 1., r.w, 1.), 0., c.line);
    let widths = |s: &'static str| ui.p.measure(tr(s), 13., 600) + 32.;
    let sum = section.tabs.iter().map(|t| widths(t.1)).sum::<f32>();
    let ratio = (r.w / sum).min(1.);
    let mut row = r;
    for &(tab, label) in section.tabs {
        let active = tab == p;
        let cell = row.cut_left((ui.p.measure(tr(label), 13., 600) + 32.) * ratio);
        let size = (13. * (ratio * 1.12).min(1.)).max(10.);
        ui.center(tr(label), cell.inset(2., 0.), size, if active { 720 } else { 500 }, if active { c.text } else { c.dim });
        if active {
            ui.out.sprites.push(Sprite { key: "settings:tab".into(), r: rect(cell.x + 8., cell.bottom() - 3., cell.w - 16., 3.), draw: Drawn::Dot(c.accent), magnify: false });
        }
        let spot = ui.spot(cell, tr(label), 9., Act::Open(What::Settings(tab)));
        spot.role = Role::Radio(active);
        if ratio < 0.9 {
            spot.tip = Some(tr(label).into());
        }
    }
}

pub(super) fn header(ui: &mut Ui, p: Page) -> Rect {
    let searching = !ui.st.draft(Field::Settings).trim().is_empty();
    let mut a = sidebar(ui, ui.p.area(), p, searching);
    let mut head = a.cut_top(if a.h < 400. { 39. } else { 48. });
    ui.icon_button(head.cut_right(34.).center(32., 32.), g::CLOSE, tr("Close"), Act::Close);
    let (glyph, name, act) =
        if ui.pinned { (g::UNPIN, tr("Unpin and center settings"), Act::CenterSettings) } else { (g::PIN, tr("Pin settings · Drag with the middle mouse button"), Act::PinSettings) };
    ui.icon_button(head.cut_right(34.).center(32., 32.), glyph, name, act).tip = Some(name.into());
    head.cut_right(8.);
    if searching {
        ui.icon_button(head.cut_right(34.).center(32., 32.), g::BACK, tr("Clear search"), Act::Open(What::Settings(p)));
    } else if let Some((_, query, _)) = &ui.st.search_return {
        let label = format!("{} · {query}", tr("Back to search"));
        let back = ui.icon_button(head.cut_left(36.).center(32., 32.), g::BACK, &label, Act::BackToSearch);
        back.tip = Some(label);
    }
    let width = if head.w < 270. { head.w } else { (head.w * 0.46).min(250.) };
    let search = head.cut_right(width);
    ui.field(search.center(width, 35.), Field::Settings, tr("Search settings"), Some(g::SEARCH), 13.);
    if let Some(spot) = ui.out.spots.last_mut() {
        spot.tip = Some("Ctrl + F".into());
    }
    let group = section(p);
    if head.w > 0. {
        let title = if searching {
            tr("Search")
        } else if p == Overview {
            tr("Settings")
        } else {
            tr(group.label)
        };
        let font = (25. * (head.w - 14.) / ui.p.measure(title, 25., 700).max(1.)).clamp(16., 25.);
        ui.text(title, head.inset(2., 0.), font, 700, ui.c.text);
    }
    if !searching {
        if group.tabs.len() > 1 {
            let mut r = a.cut_top(39.);
            if p == Look && r.w > 448. && crate::layout::appearance_windows(ui.st, ui.ctx).is_some() {
                let on = ui.st.side_by_side;
                let b = r.cut_right(138.).center(138., 31.);
                let s = ui.button(b, Some(g::WINDOW), tr("Side by side"), if on { Kind::Primary } else { Kind::Normal }, Act::SideBySide);
                s.role = Role::Toggle(on);
                s.tip = Some(if on { tr("Collapse") } else { tr("Show player and quick settings") }.into());
            }
            tabs(ui, r, p, group);
        }
        if matches!(p, Bar | BarIslands | BarDetails | Quick | QuickActions) && has_displays(ui.st) {
            a.cut_top(10.);
            display_picker(ui, a.cut_top(35.));
        }
    }
    a.cut_top(10.);
    a
}

pub fn has_displays(st: &State) -> bool {
    st.displays.len() > 1 || !st.cfg.bar.displays.is_empty()
}

pub fn display_picker(ui: &mut Ui, mut r: Rect) {
    if r.w >= 450. {
        ui.text(tr("Apply to"), r.cut_left(115.).inset(2., 0.), 13., 550, ui.c.dim);
    }
    let mut choices = vec![(tr("Shared").into(), ui.st.editing_display.is_none(), Act::EditDisplay(None))];
    for (i, d) in ui.st.displays.iter().enumerate() {
        let number = display_number(d, i);
        let name = if ui.st.displays.len() > 3 || r.w < 300. { number.to_string() } else { format!("{} {number}", tr("Display")) };
        choices.push((name, ui.st.editing_display.as_ref() == Some(&d.key), Act::EditDisplay(Some(d.key.clone()))));
    }
    let first = ui.out.spots.len();
    ui.segments(r, &choices);
    for (spot, d) in ui.out.spots[first + 1..].iter_mut().zip(&ui.st.displays) {
        let m = &d.monitor;
        let info = format!("{} × {}{}", m.w, m.h, if m.primary { format!(" · {}", tr("Primary display")) } else { String::new() });
        spot.tip = Some(info.clone());
        spot.detail = info;
    }
}
