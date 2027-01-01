//! Start and search are one panel: typing turns the first into the second.
use crate::state::*;
use crate::ui::*;
use smooth_core::i18n::tr;
use smooth_core::start::{self, Edit, StartTile};
use smooth_core::{rect, Rect};

const PAD: f32 = 18.0;
const COLS: usize = 6;
const TILE: f32 = 92.0;
pub const ROWS: usize = 7;
const ROW: f32 = 50.0;
/// The card next to the results: its picture, names and button, and a line for everything else that can be done.
const CARD: f32 = 198.0;
const LINE: f32 = 34.0;

/// What is pinned in Start: the user's choice, or else the taskbar's pins.
pub fn pinned(st: &State) -> Vec<String> {
    match &st.cfg.bar.start_pins {
        Some(p) => p.clone(),
        None => st.pins().to_vec(),
    }
}
/// The apps listed below the pins.
fn listed(st: &State) -> &[smooth_platform::apps::App] {
    if st.cfg.search.all_apps {
        &st.apps
    } else {
        &[]
    }
}
fn searching(st: &State) -> bool {
    st.start.naming.is_none() && !st.draft(Field::Search).trim().is_empty()
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    if searching(st) {
        let list = (st.results.len().min(ROWS) as f32 * ROW).max(CARD + 3.0 * LINE);
        // Enough for any of them, so that it stays as it is while going through the list.
        let list = st.results.iter().take(ROWS).map(|h| CARD + h.more.len() as f32 * LINE).fold(list, f32::max);
        return (800.0f32.min(ctx.w - 24.0), PAD + 48.0 + 12.0 + list + 12.0 + 20.0 + PAD);
    }
    if let Some(f) = st.folder() {
        return (640f32.min(ctx.w - 24.), (116. + TILE * f.members.len().div_ceil(COLS).clamp(1, 4) as f32).min(ctx.h - 24.));
    }
    let pins = start::tiles(&pinned(st), &st.cfg.bar.start_folders).len().div_ceil(COLS).clamp(1, 3) as f32;
    let recent = if st.cfg.search.recent { st.recent.len().min(6).div_ceil(2) as f32 } else { 0.0 };
    // Pins, recent files and the beginning of all apps, so that it is clear there is more below.
    let apps = if listed(st).is_empty() { 0.0 } else { 34.0 + 2.4 * TILE };
    let list = 30.0 + pins * TILE + if recent > 0.0 { 34.0 + recent * 48.0 } else { 0.0 } + apps;
    (640.0, (PAD + 48.0 + 12.0 + list + 10.0 + 40.0 + PAD).min(ctx.h - 24.0))
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    let mut top = a.cut_top(48.0);
    if st.start.naming.is_some() {
        ui.icon_button(top.cut_right(44.), g::CHECK, tr("Save folder"), Act::Submit(Field::FolderName));
        ui.icon_button(top.cut_left(44.), g::BACK, tr("Cancel"), Act::FolderBack);
        ui.field(top.inset(6., 0.), Field::FolderName, tr("Folder name"), Some(g::FOLDER), 15.);
    } else if let Some(f) = st.folder() {
        ui.icon_button(top.cut_left(44.), g::BACK, tr("Back"), Act::FolderBack);
        ui.icon_button(top.cut_right(44.), g::EDIT, tr("Rename"), Act::Organize(Edit::Rename(f.id.clone(), String::new())));
        ui.text(&f.name, top.inset(10., 0.), 17., 600, c.text);
    } else {
        let quick = top.cut_right(48.);
        top.cut_right(8.);
        let label = tr("Open quick search");
        ui.icon_button(quick, g::SEARCH, label, Act::Open(What::Palette)).tip = Some(label.into());
        ui.field(top, Field::Search, tr("Search apps, files and the web"), Some(g::SEARCH), 15.0);
    }
    a.cut_top(12.0);
    if let Some(f) = st.folder() {
        ui.out.body = Some((a, 30. + f.members.len().div_ceil(COLS) as f32 * TILE));
        return;
    }
    if searching(st) {
        return results(ui, a);
    }
    let mut foot = a.cut_bottom(40.0);
    a.cut_bottom(10.0);
    let list = 30.0
        + start::tiles(&pinned(st), &st.cfg.bar.start_folders).len().div_ceil(COLS).max(1) as f32 * TILE
        + if recent(st) > 0 { 34.0 + recent(st).div_ceil(2) as f32 * 48.0 } else { 0.0 }
        + if listed(st).is_empty() { 0.0 } else { 34.0 + listed(st).len().div_ceil(COLS) as f32 * TILE };
    ui.out.body = Some((a, list));

    let me = foot.cut_left(260.0);
    let pic = rect(me.x, me.cy() - 15.0, 30.0, 30.0);
    ui.p.fill(pic, 15.0, c.accent);
    let name = if st.user.is_empty() { &st.cfg.general.name } else { &st.user };
    let initial: String = name.chars().next().unwrap_or('S').to_uppercase().collect();
    ui.center(&initial, pic, 13.5, 600, c.on_accent);
    ui.text(name, rect(pic.right() + 10.0, me.y, me.w - 40.0, me.h), 13.0, 600, c.text);
    ui.spot(me.inset(-4.0, 1.0), tr("Account settings"), 16.0, Act::Url("ms-settings:yourinfo".into()));
    for (gl, l, act) in [
        // Behind a menu, so that no single click turns the computer off.
        (g::POWER, tr("Power"), Act::Open(What::Menu(Menu::Power))),
        (g::LOCK, tr("Lock"), Act::Session(Session::Lock)),
        (g::SETTINGS, tr("Windows settings"), Act::Url("ms-settings:".into())),
    ] {
        let b = foot.cut_right(40.0);
        ui.icon_button(b.center(36.0, 36.0), gl, l, act).tip = Some(l.into());
    }
}
fn recent(st: &State) -> usize {
    if st.cfg.search.recent {
        st.recent.len().min(6)
    } else {
        0
    }
}

fn tile(ui: &mut Ui, r: Rect, id: &str, pin: bool) {
    let name = ui.st.app_name(id);
    let q = r.inset(4.0, 3.0);
    ui.spot(q, &name, 16.0, if pin { Act::StartTile(StartTile::App(id.into())) } else { Act::Launch(id.into()) }).alt = Act::Open(What::Menu(Menu::StartApp(id.into())));
    let key = ui.st.cfg.bar.icons.get(id).map_or(id, |s| s.as_str());
    ui.picture(&IconRef::App(key.into()), rect(q.cx() - 20.0, q.y + 12.0, 40.0, 40.0));
    ui.center(&name, rect(q.x + 5.0, q.bottom() - 28.0, q.w - 10.0, 20.0), 12.0, 400, ui.c.text);
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    let folder = st.folder();
    let pins = if let Some(f) = folder { f.members.iter().cloned().map(StartTile::App).collect() } else { start::tiles(&pinned(st), &st.cfg.bar.start_folders) };
    let title = if folder.is_some() { format!("{} · {}", tr("Apps"), pins.len()) } else { tr("Pinned").into() };
    ui.text(&title, a.cut_top(30.0).inset(6.0, 0.0), 13.0, 600, c.dim);
    if pins.is_empty() {
        ui.text(tr("Right-click an app to pin it here"), a.cut_top(TILE).inset(6.0, 0.0), 13.0, 400, c.faint);
    }
    for row in pins.chunks(COLS) {
        for (t, r) in row.iter().zip(a.cut_top(TILE).columns(COLS, 0.)) {
            let q = r.inset(4., 3.);
            match &st.start.target {
                Some(Edit::Place(_, target, after)) if target == t => {
                    let x = if *after { q.right() + 1. } else { q.x - 4. };
                    ui.p.fill(rect(x, q.y + 8., 3., q.h - 16.), 1.5, c.accent);
                }
                Some(Edit::Create(_, id, _)) if st.start.ready && t == &StartTile::App(id.clone()) => ui.p.stroke(q, 16., 2., c.accent),
                Some(Edit::Add(_, id)) if t == &StartTile::Folder(id.clone()) => ui.p.stroke(q, 16., 2., c.accent),
                _ => {}
            }
            match t {
                StartTile::App(id) => tile(ui, r, id, true),
                StartTile::Folder(id) => {
                    let Some(f) = st.cfg.bar.start_folders.iter().find(|f| &f.id == id) else { continue };
                    let list = f.members.iter().map(|m| st.app_name(m)).collect::<Vec<_>>().join(", ");
                    let label = format!("{} · {} · {} · {}", tr("Folder"), f.name, f.members.len(), list);
                    let spot = ui.spot(q, &label, 16., Act::StartTile(t.clone()));
                    spot.alt = Act::Open(What::Menu(Menu::StartFolder(id.clone())));
                    spot.tip = Some(f.name.clone());
                    let base = rect(q.cx() - 23., q.y + 8., 46., 46.);
                    ui.p.fill(base, 12., c.track);
                    for (i, m) in f.members.iter().take(4).enumerate() {
                        let icon = st.cfg.bar.icons.get(m).unwrap_or(m);
                        ui.picture(&IconRef::App(icon.clone()), rect(base.x + 4. + (i % 2) as f32 * 20., base.y + 4. + (i / 2) as f32 * 20., 18., 18.));
                    }
                    ui.center(&f.name, rect(q.x + 4., q.bottom() - 28., q.w - 8., 20.), 12., 500, c.text);
                }
            }
        }
    }
    if folder.is_some() {
        return;
    }
    if recent(st) > 0 {
        ui.text(tr("Recent"), a.cut_top(34.0).inset(6.0, 0.0), 13.0, 600, c.dim);
        for row in st.recent[..recent(st)].chunks(2) {
            for ((name, path), mut r) in row.iter().zip(a.cut_top(48.0).columns(2, 6.0)) {
                r = r.inset(2.0, 2.0);
                ui.spot(r, name, 12.0, Act::Url(path.clone())).alt = Act::Open(What::Menu(Menu::File(path.clone())));
                r.cut_left(8.0);
                ui.picture(&IconRef::File(path.clone()), r.cut_left(28.0).center(26.0, 26.0));
                r.cut_left(10.0);
                ui.text(name, r, 12.5, 400, c.text);
            }
        }
    }
    // The list takes a moment after the start.
    if !listed(st).is_empty() {
        ui.text(tr("All apps"), a.cut_top(34.0).inset(6.0, 0.0), 13.0, 600, c.dim);
    }
    for row in listed(st).chunks(COLS) {
        for (app, r) in row.iter().zip(a.cut_top(TILE).columns(COLS, 0.0)) {
            tile(ui, r, &app.id, false);
        }
    }
}

fn results(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let mut foot = a.cut_bottom(20.0);
    for (key, what) in [("Enter", tr("Open")), ("Ctrl + Enter", tr("As administrator")), ("↑ ↓", tr("Choose")), ("Esc", tr("Close"))] {
        let w = ui.p.measure(key, 11.0, 600) + 12.0;
        let k = foot.cut_left(w);
        ui.p.fill(k, 6.0, c.track);
        ui.center(key, k, 11.0, 600, c.dim);
        foot.cut_left(7.0);
        let w = ui.p.measure(what, 11.5, 400) + 18.0;
        ui.text(what, foot.cut_left(w), 11.5, 400, c.faint);
    }
    a.cut_bottom(12.0);
    let mut side = a.cut_right(a.w * 0.4);
    a.cut_right(14.0);
    if st.results.is_empty() {
        ui.empty(a, g::SEARCH, tr("Nothing found"), st.draft(Field::Search));
        return;
    }
    for (i, h) in st.results.iter().enumerate().skip(st.search_top).take(ROWS) {
        let r = a.cut_top(ROW);
        let q = r.inset(0.0, 1.5);
        if i == st.selected {
            ui.out.ring = Some((q, 13.0));
        }
        let s = ui.spot(q, &format!("{}. {}", h.title, h.kind), 13.0, Act::Result(i, st.result_revision));
        s.role = Role::Radio(i == st.selected);
        s.alt = match (&h.act, &h.icon) {
            (Act::Launch(id), _) => Act::Open(What::Menu(Menu::StartApp(id.clone()))),
            (_, IconRef::File(p)) => Act::Open(What::Menu(Menu::File(p.clone()))),
            _ => Act::None,
        };
        let mut r = q.inset(10.0, 0.0);
        ui.picture(&h.icon, r.cut_left(30.0).center(28.0, 28.0));
        r.cut_left(12.0);
        let w = ui.p.measure(h.kind, 11.5, 400) + 4.0;
        ui.right(h.kind, r.cut_right(w), 11.5, 400, c.faint);
        r.cut_right(8.0);
        if h.sub.is_empty() {
            ui.text(&h.title, r, 13.5, 600, c.text);
        } else {
            ui.text(&h.title, rect(r.x, r.y + 5.0, r.w, 20.0), 13.5, 600, c.text);
            ui.text(&h.sub, rect(r.x, r.y + 24.0, r.w, 17.0), 11.5, 400, c.dim);
        }
    }
    let Some(h) = st.results.get(st.selected) else {
        ui.text(tr("Results changed. Select again."), side, 13., 500, c.dim);
        return;
    };
    ui.card(side);
    side = side.inset(14.0, 16.0);
    let file = matches!(h.icon, IconRef::File(_));
    let pic = side.cut_top(if file { 76.0 } else { 62.0 });
    match &h.icon {
        IconRef::File(p) => ui.picture(&IconRef::File(format!("preview:{p}")), pic.center(110.0, 72.0)),
        i => ui.picture(i, pic.center(58.0, 58.0)),
    }
    side.cut_top(10.0);
    ui.center(&h.title, side.cut_top(24.0), 16.0, 600, c.text);
    ui.center(if h.sub.is_empty() { h.kind } else { &h.sub }, side.cut_top(20.0), 12.0, 400, c.dim);
    side.cut_top(12.0);
    ui.button(side.cut_top(36.0), None, tr("Open"), Kind::Primary, Act::Result(st.selected, st.result_revision));
    for (gl, l, act) in &h.more {
        if side.h < LINE {
            break;
        }
        side.cut_top(2.0);
        let mut r = side.cut_top(32.0);
        let bad = *gl == g::DELETE;
        ui.spot(r, l, 10.0, act.clone());
        r.cut_left(10.0);
        ui.p.icon(*gl, r.cut_left(18.0), 14.0, if bad { c.bad } else { c.dim });
        r.cut_left(10.0);
        ui.text(l, r, 13.0, 400, if bad { c.bad } else { c.text });
    }
}

#[test]
fn start_folder_inheritance_and_order() {
    let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: smooth_core::config::Lang::En, accent: None };
    let mut st = State::new(Default::default(), look);
    st.cfg.bar.pins = Some(vec!["A".into(), "B".into()]);
    assert_eq!(pinned(&st), ["A", "B"]);
    assert!(st.cfg.bar.start_pins.is_none());
    st.cfg.bar.pins.as_mut().unwrap().push("C".into());
    assert_eq!(pinned(&st), ["A", "B", "C"]);
    st.cfg.bar.start_pins = Some(vec![]);
    assert!(pinned(&st).is_empty());
}
