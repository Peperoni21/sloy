use super::*;
use crate::mods::{gallery, library, library::Op, Action as A, Entry};
use smooth_core::mods::{Manifest, Panel, Placement};

fn place(s: &Manifest) -> &'static str {
    match s.placement {
        Placement::Left => tr("Button to the left of apps"),
        Placement::Right => tr("Button to the right of apps"),
        Placement::Pill => tr("Pill"),
        Placement::Both => tr("Pill and Today"),
        Placement::Home => tr("Today"),
    }
}
fn access(s: &Manifest) -> &'static str {
    if s.helper.is_some() {
        tr("Windows helper")
    } else if s.windows {
        tr("Window controls")
    } else if s.media {
        tr("Current track")
    } else if s.panel == Panel::Web {
        tr("Websites")
    } else {
        tr("No additional permissions")
    }
}
fn permissions(l: &mut List, s: &Manifest) {
    if s.windows {
        l.note(tr("Move, resize or minimize the active window when you press a Layers button."))
    }
    if let Some(exe) = &s.helper {
        l.note(&format!("bin/{exe} · {}", tr("This EXE runs with your Windows account permissions. Only run software you trust.")))
    }
    if s.media {
        l.note(tr("Read the title, artist and playback status"))
    }
    if s.panel == Panel::Web {
        l.note(s.url.as_deref().unwrap_or(""));
        for d in &s.domains {
            l.note(d)
        }
        if s.settings.contains_key("preload") {
            l.note(tr("Loading on hover connects to the website before you click."))
        }
    }
}
fn backup_warning(l: &mut List, id: &str) {
    if let Some(b) = l.ui.st.mods.records.get(id).and_then(|h| h.backup.as_ref()) {
        l.note(&format!("{} · {} · {} B", tr("The previous backup will be replaced."), b.record.version, b.record.files.values().map(|x| x.0).sum::<u64>()));
    }
}
fn status(st: &State, m: &Entry) -> &'static str {
    if st.mods.conflicts.contains(m.id()) {
        tr("Changed manually")
    } else if m.error.is_some() {
        tr("Could not start")
    } else if m.active {
        tr("Enabled")
    } else if m.needs_grant() && st.cfg.mods[m.id()].grant != m.package.digest {
        tr("Permission required")
    } else {
        tr("Installed · off")
    }
}
fn badge(ui: &Ui, id: &str, r: Rect) {
    let c = ui.c;
    let (glyph, dark, light) = match id {
        "window-tools" => (g::WINDOW, 0x99ccff, 0x165ca4),
        "stopwatch" => (g::TIMER, 0x72eed7, 0x006e64),
        "counter" => (g::CALC, 0xe2b5ff, 0x7539a7),
        "focus" => (g::FOCUS, 0xffd497, 0x915109),
        "deepl" => (g::GLOBE, 0xa6ceff, 0x145998),
        "yandex-music" => (g::HEADPHONES, 0xffda73, 0x875205),
        "layers-spotify" => (g::SPEAKER, 0x81edaf, 0x096539),
        _ => (g::CODE, 0xc3d3f4, 0x365482),
    };
    let ink = rgb(if c.dark { dark } else { light });
    let q = r.w * 0.31;
    ui.p.fill(r, q, if c.dark { rgb(0x0b1020).alpha(0.52) } else { Color::WHITE.alpha(0.64) });
    ui.p.fill_gradient(r, q, &[(0., ink.alpha(0.22)), (1., ink.alpha(0.06))], false);
    ui.p.stroke(r, q, 1., ink.alpha(0.32));
    ui.p.icon(glyph, r, r.w * 0.51, ink);
}

/// Keep all text (including permission and position) in the search index
/// and in the accessible description of the matching Details button.
fn mod_row(l: &mut List, id: &str, name: &str, description: &str, meta: &str, toggle: Option<(bool, Act)>) {
    let label = tr("Details");
    let width = l.ui.p.measure(label, 13., 600).ceil() + 30.;
    let controls = width + if toggle.is_some() { 58. } else { 0. };
    let inset = if l.a.w - controls >= 325. { 58. } else { 0. };
    let w = (l.a.w - 2. * ROW_PAD - inset - controls - 12.).max(1.);
    let h = |s: &str, size, weight| if s.is_empty() { 0. } else { l.ui.p.height(s, size, weight, w).ceil() };
    let title_h = h(name, 15., 650).max(21.);
    let desc_h = h(description, 12.5, 400);
    let meta_h = h(meta, 12., 500);
    let r = l.a.cut_top(42. + title_h + desc_h + meta_h).inset(0., 4.);
    let hint = format!("{description}\n{meta}");
    l.record(name, &hint, r);
    if l.dry {
        return;
    }
    let ui = &mut l.ui;
    let c = ui.c;
    let fade = if c.dark { 0.86 } else { 0.82 };
    ui.p.fill_gradient(r, ROW_RADIUS, &[(0., c.card.alpha(c.card.a * 1.24)), (1., c.card.alpha(c.card.a * fade))], false);
    ui.p.stroke(r, ROW_RADIUS, 1., c.line);
    let q = r.inset(ROW_PAD, 0.);
    if inset > 0. {
        badge(ui, id, rect(q.x, q.cy() - 21., 42., 42.));
    }
    let x = q.x + inset;
    let wrap = |size, weight, color| smooth_compose::TextStyle { size, weight, color, wrap: true, align: smooth_compose::Align::Left };
    ui.p.text(name, rect(x, q.y + 12., w, title_h), wrap(15., 650, c.text));
    if desc_h > 0. {
        ui.para(description, rect(x, q.y + 15. + title_h, w, desc_h), 12.5, c.dim);
    }
    ui.p.text(meta, rect(x, q.bottom() - 12. - meta_h, w, meta_h), wrap(12., 500, c.text.mix(c.accent, 0.24)));
    let details = rect(q.right() - controls, q.cy() - 16., width, 32.);
    ui.button(details, None, label, Kind::Normal, Act::Mod(A::Details(ui.st.mods.generation, id.into()))).detail = format!("{name} · {hint}");
    if let Some((on, act)) = toggle {
        ui.toggle(rect(q.right() - 50., q.y, 50., q.h), 0., ROW_RADIUS, on, name, act);
    }
}

fn preview(l: &mut List, id: &str) {
    let (title, buttons) = match id {
        "window-tools" => (tr("Window tools"), vec![tr("Left half"), tr("Right half"), tr("Center"), tr("Minimize"), tr("Maximize"), tr("Restore")]),
        "stopwatch" => ("00:27", vec![tr("Pause"), tr("Lap")]),
        _ => ("12", vec!["−", "0", "+"]),
    };
    let mut a = l.a.cut_top(if buttons.len() > 3 { 144. } else { 104. }).inset(0., 3.);
    if l.dry {
        return;
    }
    let ui = &mut l.ui;
    let c = ui.c;
    ui.p.fill_gradient(a, ROW_RADIUS, &[(0., c.accent.alpha(if c.dark { 0.18 } else { 0.11 })), (1., c.well)], true);
    ui.p.stroke(a, ROW_RADIUS, 1., c.accent.alpha(0.31));
    a = a.inset(14., 8.);
    let mut top = a.cut_top(36.);
    badge(ui, id, top.cut_left(32.).center(26., 26.));
    ui.text(title, top, 16., 680, c.text);
    let demo = if id == "stopwatch" { format!("{} 2 · 00:15", tr("Lap")) } else { tr("Preview").to_owned() };
    ui.right(&demo, rect(top.x + top.w * 0.57, top.y, top.w * 0.43 - 4., top.h), 13., 500, c.dim);
    for row in buttons.chunks(3) {
        let r = a.cut_top(42.);
        let w = r.w / row.len() as f32;
        for (i, label) in row.iter().enumerate() {
            let b = rect(r.x + w * i as f32, r.y, w, 38.).inset(3., 2.);
            ui.p.fill(b, 10., c.track);
            ui.p.stroke(b, 10., 1., c.line);
            ui.center(label, b, (13. * (b.w - 6.) / ui.p.measure(label, 13., 550)).clamp(10., 13.), 550, c.text);
        }
    }
}
pub(super) fn rows(l: &mut List, page: Page) {
    let st = l.ui.st;
    let reg = &st.mods;
    if l.index.is_none() {
        if let Some(m) = reg.confirm.and_then(|n| reg.get(n)) {
            let spec = &m.package.spec;
            let name = gallery::find(m.id()).filter(|o| o.digest == m.package.digest).map_or(spec.name.as_str(), |o| o.name());
            let bound = |a| Act::Mod(reg.bind(m, a));
            l.button(name, &format!("{} · {}", m.id(), spec.version), tr("Cancel"), bound(A::Cancel));
            permissions(l, spec);
            if let Some(exe) = &spec.helper {
                l.note(&m.package.root.join("bin").join(exe).display().to_string());
            }
            l.button(tr("Permission required"), &format!("SHA-256 · {:.16}…", m.package.digest), tr("Allow and enable"), bound(A::Grant(m.slot, m.package.digest.clone())));
            return;
        }
        if let Some((id, op)) = &reg.pending {
            let label = match op {
                Op::Replace => tr("Replace version"),
                Op::Return => tr("Restore"),
                Op::Remove => tr("Remove from installed"),
                Op::Purge => tr("Delete backup"),
                Op::Install => tr("Install"),
            };
            l.button(label, id, tr("Cancel"), Act::Mod(A::Back));
            if let Some(h) = reg.records.get(id) {
                if let Some(r) = &h.current {
                    l.note(&format!("{} · {} B", r.version, r.files.values().map(|x| x.0).sum::<u64>()))
                }
                if let Some(b) = &h.backup {
                    l.note(&format!("{} · {} · {} B", tr("Backup"), b.record.version, b.record.files.values().map(|x| x.0).sum::<u64>()));
                    if *op == Op::Return {
                        l.note(&b.permissions.join(" · "));
                        if let Some(m) = reg.find(id) {
                            diff(l, &m.package.spec, &b.permissions);
                        }
                    } else if *op != Op::Purge {
                        l.note(tr("The previous backup will be replaced."))
                    }
                }
            }
            if let Some(v) = &reg.candidate {
                l.note(&format!("{} · {}", v.spec.name, v.spec.version));
                permissions(l, &v.spec)
            }
            if *op != Op::Purge {
                l.note(tr("The mod will be disabled and permissions cleared."))
            }
            l.button(id, "", tr("Confirm"), Act::Mod(A::Manage(reg.generation, id.clone(), *op, true)));
            return;
        }
        if reg.checking.is_some() {
            l.button(tr("Checking ZIP…"), "", tr("Cancel"), Act::Mod(A::Back));
            return;
        }
        if let Some(v) = &reg.candidate {
            let s = &v.spec;
            let id = &s.id;
            l.button(&s.name, &s.description, tr("Cancel"), Act::Mod(A::Back));
            l.note(&format!("{} · {id} · {} · API 1 · {:?} · {} B", tr("Local ZIP"), s.version, s.panel, v.record.files.values().map(|(n, _)| n).sum::<u64>()));
            l.section(place(s));
            l.note(access(s));
            permissions(l, s);
            if let Some(current) = reg.find(id) {
                if current.package.digest == v.record.digest && reg.records.get(id).and_then(|h| h.current.as_ref()).is_none_or(|r| r.same_content(&v.record)) {
                    l.button(tr("Already installed"), "", tr("Details"), Act::Mod(A::Details(reg.generation, id.clone())));
                } else {
                    l.note(&format!("{} → {}", current.package.spec.version, s.version));
                    if reg.records.get(id).is_some_and(|h| h.current.is_some()) && !reg.conflicts.contains(id) {
                        let old = &current.package.spec;
                        let label = if old.version == s.version {
                            tr("Package contents changed")
                        } else {
                            match smooth_core::mods::compare_versions(&old.version, &s.version) {
                                Some(std::cmp::Ordering::Less) => tr("Update mod"),
                                Some(std::cmp::Ordering::Greater) => tr("Downgrade"),
                                _ => tr("Replace version"),
                            }
                        };
                        diff(l, old, &library::rights(s));
                        if old.placement != s.placement {
                            l.note(&format!("{} → {}", place(old), place(s)))
                        }
                        l.button(label, &s.version, tr("Review"), Act::Mod(A::Manage(reg.generation, id.clone(), Op::Replace, false)));
                    } else {
                        l.note(tr(library::CONFLICT));
                        l.note(&current.package.root.display().to_string())
                    }
                }
            } else {
                backup_warning(l, id);
                l.button(&s.name, &s.version, tr("Install"), Act::Mod(A::Publish(reg.operation, v.record.digest.clone())));
            }
            l.section(tr("Package details"));
            for (name, (bytes, _)) in &v.record.files {
                l.note(&format!("{name} · {bytes} B"))
            }
            l.note(&format!("SHA-256 · {}", v.record.digest));
            l.note(&format!("ZIP SHA-256 · {}", v.archive_hash));
            return;
        }
        if let Some(e) = &reg.notice {
            l.button(tr("Mods"), e, tr("Back"), Act::Mod(A::Back))
        }
        if let Some(id) = &reg.detail {
            let m = reg.find(id);
            let offer = gallery::find(id);
            let Some(spec) = m.map(|m| &m.package.spec).or_else(|| offer.map(|o| &o.spec)) else { return };
            let o = offer.filter(|o| m.is_none_or(|m| m.package.digest == o.digest));
            let name = o.map_or(spec.name.as_str(), |o| o.name());
            let desc = o.map_or(spec.description.as_str(), |o| o.description());
            l.button(name, desc, tr("Back"), Act::Mod(A::Back));
            if let Some(o) = o {
                preview(l, id);
                if m.is_none() {
                    backup_warning(l, id);
                    l.button(place(spec), access(spec), tr("Install"), Act::Mod(A::Install(reg.generation, id.clone(), o.digest.clone())));
                    permissions(l, spec);
                }
            }
            if let Some(m) = m {
                if o.is_none() && offer.is_some() && !reg.records.contains_key(id) {
                    l.note(tr("Local version"));
                    l.note(tr(library::CONFLICT))
                }
                if matches!(spec.placement, Placement::Left | Placement::Right) {
                    let order = &st.cfg.bar.order;
                    if let Some(pos) = order.iter().position(|x| *x == Island::Mod(m.slot)) {
                        let right = order.iter().position(|x| *x == Island::Apps).is_some_and(|x| pos > x);
                        l.note(&format!("{} {} · {}", tr("Bar position"), pos + 1, if right { tr("Right of apps") } else { tr("Left of apps") }));
                    }
                    if m.active {
                        if st.bar_island(st.monitor, Island::Mod(m.slot)) {
                            l.note(tr("Visible on this display"))
                        } else {
                            l.button(tr("Hidden from the bar"), "", tr("Capsules"), Act::Open(What::Settings(Page::BarIslands)))
                        }
                    }
                } else {
                    l.note(place(spec))
                }
                if spec.panel == Panel::None {
                    l.note(tr("No panel. Clicking runs the action."))
                }
                installed(l, m, true);
                if let Some(h) = reg.records.get(id).filter(|h| h.current.is_some() && !reg.conflicts.contains(id)) {
                    let action = |op| Act::Mod(A::Manage(reg.generation, id.clone(), op, false));
                    if let Some(b) = &h.backup {
                        l.button(tr("Return to version"), &b.record.version, tr("Restore"), action(Op::Return));
                        l.button(tr("Delete backup"), &b.record.version, tr("Review"), action(Op::Purge));
                    }
                    l.button(tr("Remove from installed"), "ModLibrary", tr("Review"), action(Op::Remove));
                    if let Some(r) = &h.current {
                        l.note(&r.files.keys().cloned().collect::<Vec<_>>().join(" · "))
                    }
                }
                l.note(&m.package.root.display().to_string());
                l.button(tr("Mods folder"), "", tr("Open folder"), Act::Mod(A::Folder));
            }
            let source = if let Some(r) = reg.records.get(id).and_then(|h| h.current.as_ref()) {
                if r.origin == "gallery" {
                    tr("Gallery")
                } else {
                    tr("Local ZIP")
                }
            } else if m.is_none() {
                tr("Gallery")
            } else if library::allowed(id) {
                tr("Local version")
            } else {
                tr("Included with Layers")
            };
            l.section(tr("Package details"));
            l.note(&format!("{id} · {} · {source} · API 1 · {:?}", spec.version, spec.panel));
            if let Some(m) = m {
                if let Some(r) = reg.records.get(id).and_then(|h| h.current.as_ref()) {
                    l.note(&r.files.keys().cloned().collect::<Vec<_>>().join(" · "));
                }
                permissions(l, spec);
                l.note(&format!("SHA-256 · {}", m.package.digest));
            } else if let Some(o) = o {
                l.note(&o.files.iter().map(|x| x.0).collect::<Vec<_>>().join(" · "));
                l.note(&format!("SHA-256 · {}", o.digest));
            }
            return;
        }
    }
    l.button(tr("Local ZIP"), "", tr("Install from ZIP…"), Act::Mod(A::ChooseZip));
    if page == Page::ModGallery {
        for o in gallery::offers() {
            let id = &o.spec.id;
            let state = reg.find(id).map_or(access(&o.spec), |m| if m.package.digest == o.digest { tr("Already installed") } else { tr("Local version") });
            mod_row(l, id, o.name(), o.description(), &format!("{} · {}", place(&o.spec), state), None);
        }
        return;
    }
    l.button(tr("Mods folder"), "", tr("Open folder"), Act::Mod(A::Folder));
    l.button(tr("Installed mods"), "", tr("Refresh list"), Act::Mod(A::Scan));
    for e in &reg.errors {
        l.note(e)
    }
    for m in &reg.items {
        installed(l, m, false);
    }
    let mut header = false;
    for (id, h) in &reg.records {
        if h.current.is_some() || reg.find(id).is_some() {
            continue;
        }
        if let Some(b) = &h.backup {
            if !header {
                l.section(tr("Recently removed"));
                header = true
            }
            let action = |op| Act::Mod(A::Manage(reg.generation, id.clone(), op, false));
            l.button(id, &format!("ModLibrary · {} · {} B", b.record.version, b.record.files.values().map(|x| x.0).sum::<u64>()), tr("Restore"), action(Op::Return));
            l.button(tr("Delete backup"), id, tr("Review"), action(Op::Purge));
        }
    }
    if reg.items.is_empty() {
        l.note(tr("No mods installed"))
    }
}
fn installed(l: &mut List, m: &Entry, detail: bool) {
    let st = l.ui.st;
    let reg = &st.mods;
    let bound = |a| Act::Mod(reg.bind(m, a));
    let n = m.slot;
    let spec = &m.package.spec;
    let spotify = m.id() == crate::mods::package::SPOTIFY;
    let description = if spotify { tr("Spotifast opens inside Layers. First sign-in needs a Spotify Client ID and a browser. Playback requires Premium.") } else { &spec.description };
    if detail {
        l.button(
            if !m.active && m.error.is_none() { tr("Installed · off") } else { status(st, m) },
            if m.needs_grant() && !m.active && st.cfg.mods[m.id()].grant != m.package.digest { tr("Permission required") } else { access(spec) },
            if m.active { tr("Disable") } else { tr("Enable") },
            bound(A::Toggle(n)),
        );
    } else {
        let offer = gallery::find(m.id()).filter(|o| o.digest == m.package.digest);
        let name = offer.map_or(spec.name.as_str(), |o| o.name());
        let description = offer.map_or(description, |o| o.description());
        let where_ = match spec.placement {
            Placement::Left | Placement::Right => {
                let order = &st.cfg.bar.order;
                match (order.iter().position(|x| *x == Island::Mod(n)), order.iter().position(|x| *x == Island::Apps)) {
                    (Some(i), Some(j)) if i < j => tr("Left of apps"),
                    (Some(_), Some(_)) => tr("Right of apps"),
                    _ => place(spec),
                }
            }
            _ => place(spec),
        };
        mod_row(l, m.id(), name, description, &format!("{where_} · {}", status(st, m)), Some((m.active, bound(A::Toggle(n)))));
    }
    if spotify && m.active {
        l.button("Spotify", "", tr("Open Spotifast"), Act::Open(What::Music));
    }
    let granted = st.cfg.mods.get(m.id()).is_some_and(|p| p.grant == m.package.digest);
    if let Some(err) = &m.error {
        l.note(err)
    }
    if m.needs_grant() && granted {
        l.button(tr("Permissions"), "", tr("Revoke"), bound(A::Revoke(n)));
    }
    if m.active && !crate::mods::package::is_player(m.id()) && spec.panel != Panel::None && (detail || matches!(spec.placement, Placement::Pill | Placement::Home | Placement::Both)) {
        // A fourth shortcut may not fit in the compact header.
        l.button(&spec.name, "", tr("Open"), bound(A::Click(n)));
    }
    for (key, s) in &spec.settings {
        let label = if spotify && key == "home" {
            tr("Show player on Today")
        } else if key == "preload" && s.label == "Load on hover" {
            tr("Load on hover")
        } else {
            &s.label
        };
        let note = match key.as_str() {
            "preload" if !m.active => tr("This preference takes effect when the mod is enabled."),
            "preload" => crate::views::resources::preload_note(st),
            _ => "",
        };
        l.switch(label, note, m.option(key), bound(A::Option(n, key.clone())));
    }
}

fn diff(l: &mut List, old: &Manifest, new: &[String]) {
    let before = library::rights(old);
    for (set, other, label) in [(new, before.as_slice(), tr("Added")), (before.as_slice(), new, tr("Removed"))] {
        for right in set.iter().filter(|r| !other.contains(r)) {
            let value = match right.as_str() {
                "media" => tr("Current track"),
                "windows" => tr("Window controls"),
                s => s,
            };
            l.note(&format!("{label} · {value}"));
        }
    }
}
