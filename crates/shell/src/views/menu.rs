//! Right-click menus.
use crate::search;
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_core::config::QuickItem;
use smooth_core::i18n::tr;
use smooth_core::rect;
use smooth_core::removal::{self, Remove};
use smooth_core::start::{Edit, StartTile};
use smooth_core::stash::StashKind;
use std::rc::Rc;

struct Item {
    glyph: char,
    label: String,
    act: Act,
    bad: bool,
}
const ROW: f32 = 34.0;
const GAP: f32 = 9.0;
/// Marks a line that only says something.
const QUESTION: char = ' ';

pub fn clear_label(tab: Tab, count: usize) -> String {
    let action = match tab {
        Tab::Stash => tr("Clear unpinned items"),
        Tab::Todo => tr("Clear completed tasks"),
        Tab::Notes => tr("Clear notifications in Windows"),
    };
    format!("{action} · {count}")
}

/// Names what the uninstaller belongs to, which may be more than the app that was clicked.
pub fn question(st: &State, id: &str) -> String {
    let name = match st.app(id).map(|a| &a.remove) {
        Some(Remove::Entry(e)) => removal::title(&st.app_name(id), e),
        _ => st.app_name(id),
    };
    tr("Uninstall {}?").replace("{}", &name)
}
fn items(st: &State, monitor: isize, m: &Menu) -> Vec<Option<Item>> {
    let i = |glyph, label: &str, act| Some(Item { glyph, label: label.into(), act, bad: false });
    let bad = |glyph, label: &str, act| Some(Item { glyph, label: label.into(), act, bad: true });
    match m {
        Menu::QuickItem(item) => {
            let (_, name) = super::quick::item_info(*item);
            let mut rows = vec![i(QUESTION, name, Act::None)];
            match item {
                QuickItem::Network | QuickItem::Bluetooth => rows.push(i(g::NETWORK, tr("Internet and Bluetooth"), Act::Open(What::Quick(Quick::Connections)))),
                QuickItem::Volume => rows.push(i(g::SPEAKER, tr("Volume mixer"), Act::Open(What::Quick(Quick::Sound)))),
                _ => {}
            }
            let edit = if matches!(item, QuickItem::Action(_)) { Act::CustomizeBar(Page::QuickActions) } else { Act::CustomizeQuick };
            rows.extend([i(g::HIDE, tr("Remove from quick settings"), Act::HideQuick(*item)), None, i(g::EDIT, tr("Customize quick settings"), edit)]);
            rows
        }
        Menu::RestoreQuick { item, key, inherited } => {
            let (item, key, inherited) = (*item, key.clone(), *inherited);
            let restore = Act::Set(Rc::new(move |cfg| {
                cfg.bar.edit(key.as_deref()).quick.set_visible(item, true);
                // Undoing a first edit must also restore automatic inheritance.
                if let Some(k) = key.as_ref().filter(|k| inherited && cfg.bar.displays.get(*k) == Some(&cfg.bar.style)) {
                    cfg.bar.displays.remove(k);
                }
            }));
            let (_, name) = super::quick::item_info(item);
            vec![i(QUESTION, &tr("Hidden · {}").replace("{}", name), Act::None), i(g::BACK, tr("Show again"), restore)]
        }
        Menu::Clear(tab, n) => {
            let action = match tab {
                Tab::Stash => Act::StashClear,
                Tab::Todo => Act::TodoClear,
                Tab::Notes => Act::NotesClear,
            };
            let label = clear_label(*tab, *n);
            vec![i(QUESTION, &format!("{label}?"), Act::None), None, i(g::CLOSE, tr("Cancel"), Act::None), bad(g::DELETE, &label, action)]
        }
        Menu::ResetDisplay(key, number) => {
            let key = key.clone();
            let title = format!("{} {number} · {}", tr("Display"), tr("Use shared settings"));
            vec![
                i(QUESTION, &title, Act::None),
                i(QUESTION, tr("Reset this bar and quick settings together?"), Act::None),
                None,
                i(g::CLOSE, tr("Cancel"), Act::None),
                bad(
                    g::RESTART,
                    tr("Use shared settings"),
                    Act::Set(Rc::new(move |cfg| {
                        cfg.bar.displays.remove(&key);
                    })),
                ),
            ]
        }
        Menu::Dock(slot, desktop) => vec![i(if *desktop { g::PIN } else { g::SCREEN }, if *desktop { tr("Keep above windows") } else { tr("Pin to desktop") }, Act::DesktopPin(*slot, !desktop))],
        Menu::RestoreCapsule { island, key, package, icons_only, inherited } => {
            let (island, key, package, icons_only, inherited) = (*island, key.clone(), package.clone(), *icons_only, *inherited);
            let restore = Act::Set(Rc::new(move |cfg| {
                if let Some(id) = &package {
                    cfg.bar.edit(key.as_deref()).hidden_mods.retain(|v| v != id);
                } else {
                    cfg.bar.set_island_for(key.as_deref(), island, true);
                    cfg.bar.edit(key.as_deref()).icons_only = icons_only;
                }
                if let Some(k) = key.as_ref().filter(|k| inherited && cfg.bar.displays.get(*k) == Some(&cfg.bar.style)) {
                    cfg.bar.displays.remove(k);
                }
            }));
            vec![i(QUESTION, tr("Capsule hidden"), Act::None), i(g::BACK, tr("Show again"), restore)]
        }
        Menu::Island(island, base) => {
            use smooth_core::config::Island;
            let mut rows = items(st, monitor, base);
            let island = *island;
            if island == Island::Pill && st.detached_pill(monitor) {
                for (label, reset) in [(tr("Return to bar"), false), (tr("Reset position"), true)] {
                    let key = st.edit_key(monitor);
                    rows.push(i(
                        g::BACK,
                        label,
                        Act::Set(Rc::new(move |c| {
                            let pill = &mut c.bar.edit(key.as_deref()).pill;
                            if reset {
                                pill.x = 0.5;
                                pill.y = 0.;
                            } else {
                                pill.placement = smooth_core::config::PillPlacement::Bar;
                            }
                        })),
                    ));
                }
            }
            let name = match island {
                Island::Mod(slot) => crate::mods::label(st, slot),
                _ => super::settings::island_name(island),
            };
            let page = match island {
                Island::Mod(_) => Page::Mods,
                Island::Wallpaper | Island::Tray => Page::BarIslands,
                _ => Page::BarDetails,
            };
            let hide = tr("Hide entire capsule · {}").replace("{}", name);
            let configure = tr("Customize · {}").replace("{}", name);
            let commands = [i(g::SETTINGS, &configure, Act::CustomizeBar(page)), i(g::HIDE, &hide, Act::HideCapsule(island))];
            if **base == Menu::Bar {
                rows.splice(0..0, commands.into_iter().chain([None]));
            } else {
                rows.push(None);
                rows.extend(commands);
            }
            rows
        }
        Menu::Material => super::appearance::materials()
            .into_iter()
            .map(|(value, label)| i(if value == st.cfg.look.glass { g::CHECK } else { g::BRUSH }, label, Act::Set(Rc::new(move |cfg| cfg.look.glass = value))))
            .collect(),
        Menu::App(id) => {
            let t = st.tasks.iter().find(|t| t.id == *id);
            let windows = st.windows_on(id, monitor).len();
            let open = windows > 0;
            let game = id.starts_with("steam:");
            let mut v = vec![];
            if open && !game {
                v.push(i(g::ADD, tr("New window"), Act::NewWindow(id.clone())));
            } else if !open {
                v.push(i(g::WINDOW, tr("Open"), Act::Launch(id.clone())));
            }
            if !game {
                v.push(i(g::SHIELD, tr("Run as administrator"), Act::Admin(id.clone())));
            }
            v.extend(search::place(st, id).map(|(glyph, label, act)| i(glyph, label, act)));
            if windows > 1 {
                // The way to them without a mouse to hover with.
                v.push(i(g::APPS, tr("All windows"), Act::Windows(id.clone())));
            }
            v.push(None);
            v.push(if t.is_some_and(|t| t.pinned) { i(g::UNPIN, tr("Unpin from the bar"), Act::Unpin(id.clone())) } else { i(g::PIN, tr("Pin to the bar"), Act::Pin(id.clone())) });
            v.push(if st.cfg.bar.icons.contains_key(id) { i(g::RESTART, tr("Original icon"), Act::ResetIcon(id.clone())) } else { i(g::PICTURE, tr("Change icon…"), Act::ChooseIcon(id.clone())) });
            v.push(i(g::HIDE, tr("Hide from the bar"), Act::HideApp(id.clone())));
            if open {
                v.push(None);
                v.push(i(g::CLOSE, if windows > 1 { tr("Close all windows") } else { tr("Close") }, Act::CloseApp(id.clone())));
                // Explorer is also the desktop.
                if !id.eq_ignore_ascii_case(smooth_core::tasks::EXPLORER) {
                    v.push(bad(g::STOP, tr("End task"), Act::EndTask(id.clone())));
                }
            }
            v
        }
        Menu::StartFolder(id) => {
            let t = StartTile::Folder(id.clone());
            vec![
                i(g::FOLDER, tr("Open"), Act::StartTile(t.clone())),
                i(g::EDIT, tr("Rename"), Act::Organize(Edit::Rename(id.clone(), String::new()))),
                i(g::LEFT, tr("Earlier"), Act::Organize(Edit::Step(t.clone(), -1))),
                i(g::RIGHT, tr("Later"), Act::Organize(Edit::Step(t, 1))),
                i(g::APPS, tr("Ungroup"), Act::Organize(Edit::Ungroup(id.clone()))),
            ]
        }
        Menu::StartTargets(src, group, offset) => {
            let pins = super::start::pinned(st);
            let mut list = vec![];
            if *group {
                for tile in smooth_core::start::tiles(&pins, &st.cfg.bar.start_folders) {
                    if let StartTile::App(id) = tile {
                        if &id != src {
                            list.push(i(g::ADD, &st.app_name(&id), Act::Organize(Edit::Create(src.clone(), id, String::new()))));
                        }
                    }
                }
            } else {
                for f in &st.cfg.bar.start_folders {
                    if !f.members.contains(src) {
                        list.push(i(g::FOLDER, &f.name, Act::Organize(Edit::Add(src.clone(), f.id.clone()))));
                    }
                }
            }
            let mut page = vec![];
            let link = |n| Act::Open(What::Menu(Menu::StartTargets(src.clone(), *group, n)));
            if *offset > 0 {
                page.push(i(g::LEFT, tr("Back"), link(offset.saturating_sub(6))));
            }
            let more = list.len() > offset + 6;
            page.extend(list.into_iter().skip(*offset).take(6));
            if more {
                page.push(i(g::RIGHT, tr("Next"), link(offset + 6)));
            }
            page
        }
        Menu::StartApp(id) => {
            let [run, pins, gone] = search::with_app(st, id);
            let mut v = vec![i(g::WINDOW, tr("Open"), Act::Launch(id.clone()))];
            v.extend(run.into_iter().map(|(glyph, label, act)| i(glyph, label, act)));
            v.push(None);
            v.extend(pins.into_iter().map(|(glyph, label, act)| i(glyph, label, act)));
            let flat = super::start::pinned(st);
            if flat.contains(id) {
                let groups = &st.cfg.bar.start_folders;
                let t = StartTile::App(id.clone());
                if groups.iter().any(|f| f.members.contains(id)) {
                    v.push(i(g::UP, tr("Move out of folder"), Act::Organize(Edit::Out(id.clone()))));
                } else if smooth_core::start::tiles(&flat, groups).iter().any(|t| matches!(t,StartTile::App(other) if other!=id)) {
                    v.push(i(g::FOLDER, tr("Create folder with…"), Act::Open(What::Menu(Menu::StartTargets(id.clone(), true, 0)))));
                }
                if groups.iter().any(|f| !f.members.contains(id)) {
                    v.push(i(g::FOLDER, tr("Move to…"), Act::Open(What::Menu(Menu::StartTargets(id.clone(), false, 0)))));
                }
                v.push(i(g::LEFT, tr("Earlier"), Act::Organize(Edit::Step(t.clone(), -1))));
                v.push(i(g::RIGHT, tr("Later"), Act::Organize(Edit::Step(t, 1))));
            }
            if !gone.is_empty() {
                v.push(None);
                v.extend(gone.into_iter().map(|(glyph, label, act)| bad(glyph, label, act)));
            }
            v
        }
        Menu::Uninstall(id) => {
            // The question comes first, right under the pointer, so a second click hits nothing.
            let first = Item { glyph: QUESTION, label: question(st, id), act: Act::None, bad: false };
            vec![Some(first), None, bad(g::DELETE, tr("Uninstall"), Act::Uninstall(id.clone())), i(g::CLOSE, tr("Cancel"), Act::None)]
        }
        Menu::File(path) => {
            vec![i(g::WINDOW, tr("Open"), Act::Url(path.clone())), i(g::FOLDER, tr("Show in folder"), Act::Reveal(path.clone())), i(g::COPY, tr("Copy the path"), Act::Copy(path.clone()))]
        }
        Menu::Bar => {
            let mut v = vec![];
            if st.update.newer().is_some() {
                v = vec![i(g::DOWNLOAD, tr("Update Layers"), Act::Open(What::Update)), None];
            }
            v.extend([
                i(g::SETTINGS, tr("Layers settings"), Act::Open(What::Settings(Page::Overview))),
                i(g::APPS, tr("Capsules"), Act::CustomizeBar(Page::BarIslands)),
                None,
                i(g::SPEED, tr("Task Manager"), Act::Url("taskmgr.exe".into())),
                None,
                bad(g::RESTART, tr("Restart Explorer"), Act::RestartExplorer),
                bad(g::CLOSE, tr("Quit"), Act::Quit),
            ]);
            v
        }
        Menu::Power => vec![
            i(g::LOCK, tr("Lock"), Act::Session(Session::Lock)),
            i(g::MOON, tr("Sleep"), Act::Session(Session::Sleep)),
            i(g::SIGN_OUT, tr("Sign out"), Act::Session(Session::SignOut)),
            None,
            i(g::RESTART, tr("Restart"), Act::Session(Session::Restart)),
            i(g::POWER, tr("Shut down"), Act::Session(Session::ShutDown)),
        ],
        Menu::Tray(pid, key) => {
            let (glyph, label) = if st.cfg.bar.tray_pins.contains(key) { (g::UNPIN, tr("Unpin from the bar")) } else { (g::PIN, tr("Pin to the bar")) };
            let mut rows = vec![i(glyph, label, super::quick::toggle_pin(key.clone()))];
            if let Some(pid) = pid {
                rows.push(bad(g::STOP, tr("End task"), Act::EndProcess(*pid)));
            }
            rows
        }
        Menu::Stash(id) => {
            let Some(x) = st.stash.items.iter().find(|i| i.id == *id) else { return vec![] };
            let mut v = vec![
                i(g::PASTE, tr("Paste"), Act::Paste(*id)),
                i(g::COPY, tr("Copy"), Act::StashCopy(*id)),
                i(if x.pinned { g::UNPIN } else { g::PIN }, if x.pinned { tr("Unpin") } else { tr("Keep") }, Act::StashPin(*id)),
                None,
            ];
            match &x.kind {
                StashKind::Files(f) => {
                    if let Some(f) = f.first() {
                        v.push(i(g::WINDOW, tr("Open"), Act::Url(f.clone())));
                        v.push(i(g::FOLDER, tr("Show in folder"), Act::Reveal(f.clone())));
                    }
                }
                StashKind::Text(_) if x.link().is_some() => v.extend(x.link().map(|l| i(g::GLOBE, tr("Open link"), Act::Url(l.into())))),
                StashKind::Image(p) => {
                    v.extend([i(g::WINDOW, tr("Open"), Act::Url(p.clone())), i(g::EDIT, tr("Draw on it"), Act::Edit(p.clone())), i(g::FOLDER, tr("Show in folder"), Act::Reveal(p.clone()))])
                }
                _ => {}
            }
            if v.last().is_some_and(|l| l.is_some()) {
                v.push(None);
            }
            v.push(bad(g::DELETE, tr("Delete"), Act::StashDelete(*id)));
            v
        }
    }
}

pub fn size(st: &State, sh: &Shared, ctx: Ctx, m: &Menu) -> (f32, f32) {
    let v = items(st, ctx.monitor, m);
    let w = v.iter().flatten().map(|i| sh.measure(&i.label, 13.0, if i.glyph == QUESTION { 600 } else { 400 }, None).0 - if i.glyph == QUESTION { 28.0 } else { 0.0 });
    let w = w.fold(120.0, f32::max).min(320.0);
    (w.ceil() + 68.0, v.iter().map(|i| if i.is_some() { ROW } else { GAP }).sum::<f32>() + 14.0)
}

pub fn draw(ui: &mut Ui, m: &Menu) {
    let c = ui.c;
    let mut a = ui.p.area().inset(7.0, 7.0);
    for i in items(ui.st, ui.ctx.monitor, m) {
        let Some(i) = i else {
            let r = a.cut_top(GAP);
            ui.p.fill(rect(r.x + 8.0, r.cy() - 0.5, r.w - 16.0, 1.0), 0.0, c.line);
            continue;
        };
        let r = a.cut_top(ROW);
        if i.glyph == QUESTION {
            ui.text(&i.label, r.inset(11.0, 0.0), 13.0, 600, c.text);
            continue;
        }
        let s = ui.spot(r, &i.label, 11.0, i.act);
        if *m == Menu::Material {
            let on = i.glyph == g::CHECK;
            s.role = Role::Radio(on);
            if on {
                ui.p.fill(r, 11.0, c.accent.alpha(0.2));
            }
        }
        let mut q = r.inset(11.0, 0.0);
        let col = if i.bad { c.bad } else { c.text };
        ui.p.icon(i.glyph, q.cut_left(16.0), 14.0, if i.bad { c.bad } else { c.dim });
        q.cut_left(12.0);
        ui.text(&i.label, q, 13.0, 400, col);
    }
}
