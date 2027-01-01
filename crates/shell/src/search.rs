//! What typing in Start finds.
use crate::state::*;
use crate::ui::g;
use smooth_core::i18n::tr;
use smooth_core::removal::Remove;
use smooth_core::{calc, quickadd, search};

/// Pages of Windows settings people look for, with words they might type.
const PAGES: &[(&str, &str, char)] = &[
    ("Display", "ms-settings:display", g::SCREEN),
    ("Sound", "ms-settings:sound", g::SPEAKER),
    ("Bluetooth and devices", "ms-settings:bluetooth", g::BLUETOOTH),
    ("Wi-Fi", "ms-settings:network-wifi", g::WIFI[4]),
    ("Network and internet", "ms-settings:network", g::NETWORK),
    ("Wallpaper", "ms-settings:personalization-background", g::PICTURE),
    ("Colours", "ms-settings:personalization-colors", g::BRUSH),
    ("Installed apps", "ms-settings:appsfeatures", g::APPS),
    ("Default apps", "ms-settings:defaultapps", g::APPS),
    ("Startup apps", "ms-settings:startupapps", g::APPS),
    ("Windows Update", "ms-settings:windowsupdate", g::RESTART),
    ("Power and sleep", "ms-settings:powersleep", g::POWER),
    ("Storage", "ms-settings:storagesense", g::DISK),
    ("Mouse", "ms-settings:mousetouchpad", g::SETTINGS),
    ("Keyboard", "ms-settings:easeofaccess-keyboard", g::KEYBOARD),
    ("Language and region", "ms-settings:regionlanguage", g::GLOBE),
    ("Date and time", "ms-settings:dateandtime", g::CLOCK),
    ("Printers and scanners", "ms-settings:printers", g::FILE),
    ("Accounts", "ms-settings:yourinfo", g::PERSON),
    ("Privacy and security", "ms-settings:privacy", g::SHIELD),
    ("Windows Security", "windowsdefender:", g::SHIELD),
    ("Night light", "ms-settings:nightlight", g::NIGHT),
    ("Taskbar", "ms-settings:taskbar", g::APPS),
    ("About this PC", "ms-settings:about", g::INFO),
];

fn hit(title: &str, sub: &str, icon: IconRef, kind: &'static str, act: Act, score: i32) -> Hit {
    Hit { title: title.into(), sub: sub.into(), icon, act, kind, more: vec![], score }
}

pub fn app_hit(st: &State, id: &str, score: i32) -> Hit {
    let key = st.cfg.bar.icons.get(id).cloned().unwrap_or(id.into());
    let game = id.starts_with("steam:");
    let mut h = hit(&st.app_name(id), "", IconRef::App(key), if game { tr("Game") } else { tr("App") }, Act::Launch(id.into()), score);
    if !st.palette {
        h.more = with_app(st, id).concat();
    }
    h
}
/// Where the program of an app is.
pub fn place(st: &State, id: &str) -> Option<(char, &'static str, Act)> {
    let a = st.app(id);
    let act = match a {
        // A pinned program goes by its path.
        None if id.contains(":\\") => Act::Reveal(id.into()),
        Some(a) if a.target.contains(":\\") => Act::Reveal(a.target.clone()),
        Some(a) if !a.place.is_empty() => Act::Url(a.place.clone()),
        _ => return None,
    };
    Some((g::FOLDER, tr("Open file location"), act))
}
/// What else can be done with an app: to run it, to have it at hand, to be rid of it.
pub fn with_app(st: &State, id: &str) -> [Vec<(char, &'static str, Act)>; 3] {
    let mut run = vec![];
    if !id.starts_with("steam:") {
        run.push((g::SHIELD, tr("Run as administrator"), Act::Admin(id.into())));
    }
    run.extend(place(st, id));
    if let Some((family, _)) = id.split_once('!') {
        run.push((g::SETTINGS, tr("App settings"), Act::Url(format!("ms-settings:appsfeatures-app?{family}"))));
    }
    let mut v = vec![];
    let start = crate::views::start::pinned(st).iter().any(|p| p == id);
    v.push(if start { (g::UNPIN, tr("Unpin from Start"), Act::StartPin(id.into(), false)) } else { (g::PIN, tr("Pin to Start"), Act::StartPin(id.into(), true)) });
    let bar = st.pins().iter().any(|p| p == id);
    v.push(if bar { (g::UNPIN, tr("Unpin from the bar"), Act::Unpin(id.into())) } else { (g::PIN, tr("Pin to the bar"), Act::Pin(id.into())) });
    let gone = match st.app(id).map_or(&Remove::No, |a| &a.remove) {
        Remove::No => vec![],
        // Steam asks by itself, and the list of Windows has a button of its own.
        Remove::Steam(_) => vec![(g::DELETE, tr("Uninstall…"), Act::Uninstall(id.into()))],
        Remove::List => vec![(g::DELETE, tr("Uninstall…"), Act::Url("ms-settings:appsfeatures".into()))],
        Remove::Package(_) | Remove::Entry(_) => vec![(g::DELETE, tr("Uninstall…"), Act::Open(What::Menu(Menu::Uninstall(id.into()))))],
    };
    [run, v, gone]
}
/// After something was pinned or unpinned, with the results still on the screen.
pub fn pins_changed(st: &mut State) {
    if st.palette {
        return;
    }
    let more: Vec<_> = st.results.iter().map(|h| if let Act::Launch(id) = &h.act { Some(with_app(st, id).concat()) } else { None }).collect();
    for (h, more) in st.results.iter_mut().zip(more) {
        h.more = more.unwrap_or(std::mem::take(&mut h.more));
    }
}
pub fn file_hit(f: &smooth_platform::files::Hit) -> Hit {
    let dir = std::path::Path::new(&f.path).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let mut h = hit(&f.name, &dir, IconRef::File(f.path.clone()), if f.folder { tr("Folder") } else { tr("File") }, Act::Url(f.path.clone()), 60);
    h.more = vec![(g::FOLDER, tr("Show in folder"), Act::Reveal(f.path.clone())), (g::COPY, tr("Copy the path"), Act::Copy(f.path.clone()))];
    h
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    All,
    Windows,
    Commands,
}
pub fn filter<'a>(st: &State, q: &'a str) -> (Mode, &'a str) {
    let q = q.trim();
    if st.palette {
        if let Some(s) = q.strip_prefix('@') {
            return (Mode::Windows, s.trim());
        }
        if let Some(s) = q.strip_prefix('>') {
            return (Mode::Commands, s.trim());
        }
    }
    (Mode::All, q)
}
pub fn wants_files(st: &State) -> bool {
    let (mode, q) = filter(st, st.draft(Field::Search));
    mode == Mode::All && st.cfg.search.files && q.chars().count() >= 2
}
pub fn invalidate(st: &mut State) {
    st.result_revision = st.result_revision.wrapping_add(1);
    st.query_generation = st.query_generation.wrapping_add(1);
    crate::jobs::cancel_files();
}
pub fn edited(st: &mut State) {
    invalidate(st);
    st.results = results(st, st.draft(Field::Search));
    st.selected = 0;
    st.search_top = 0;
}
pub fn receive(st: &mut State, generation: u64, q: &str, files: &[smooth_platform::files::Hit]) -> bool {
    if st.query_generation != generation || st.draft(Field::Search).trim() != q || !wants_files(st) {
        return false;
    }
    let mut v: Vec<_> = st.results.iter().filter(|h| !matches!(h.icon, IconRef::File(_))).cloned().collect();
    let mut seen = std::collections::HashSet::new();
    v.extend(files.iter().filter(|f| seen.insert(&f.path)).take(8).map(file_hit));
    sort(&mut v);
    replace(st, v);
    true
}
pub fn replace(st: &mut State, next: Vec<Hit>) {
    let selected = st.results.get(st.selected);
    st.selected = selected.and_then(|old| next.iter().position(|h| old.same_action(h))).unwrap_or(if st.results.is_empty() && st.selected == 0 { 0 } else { usize::MAX });
    st.result_revision = st.result_revision.wrapping_add(1);
    st.results = next;
    st.reveal_result();
}

/// Everything that can be answered at once. Files arrive later, from `file_hit`.
pub fn results(st: &State, query: &str) -> Vec<Hit> {
    let q = query.trim();
    if q.is_empty() {
        return vec![];
    }
    let mut v = vec![];
    let (mode, q) = filter(st, q);
    if mode == Mode::Commands {
        let lower = q.to_lowercase();
        let (prefix, term) = lower.split_once(char::is_whitespace).unwrap_or((&lower, ""));
        if matches!(prefix, "моды" | "mods" | "mody") {
            if term.trim().is_empty() {
                return vec![hit(tr("Mods"), tr("Gallery"), IconRef::Glyph(g::SETTINGS), tr("Command"), Act::Open(What::Settings(Page::ModGallery)), 5000)];
            }
            for o in crate::mods::gallery::offers() {
                let aliases = match o.spec.id.as_str() {
                    "window-tools" => "окна windows okna window-tools",
                    "counter" => "счётчик счетчик counter licznik",
                    _ => "секундомер stopwatch stoper",
                };
                if aliases.contains(term.trim()) || o.name().to_lowercase().contains(term.trim()) {
                    v.push(hit(o.name(), tr("Gallery"), IconRef::Glyph(g::SETTINGS), tr("Mods"), Act::Mod(crate::mods::Action::Details(st.mods.generation, o.spec.id.clone())), 5000));
                }
            }
            return v;
        }
    }
    let alternative = search::layout_variant(q);
    let original = alternative.as_ref().map(|_| q.to_lowercase());
    let rank = |name: &str| {
        let direct = search::score(q, name);
        // An exact original title outranks even a corrected running app.
        if direct.is_some() && original.as_ref().is_some_and(|s| *s == name.to_lowercase()) {
            return direct.map(|s| (s.max(2000), false));
        }
        let alt = alternative.as_ref().and_then(|other| search::score(other, name)).map(|s| s - 35);
        if alt > direct {
            alt.map(|s| (s, true))
        } else {
            direct.map(|s| (s, false))
        }
    };
    let explain = || format!("{} · {}", tr("In another keyboard layout"), alternative.as_deref().unwrap_or(""));
    if mode == Mode::All {
        if let Some(x) = calc::eval(q) {
            let s = calc::show(x);
            v.push(hit(&s, q, IconRef::Glyph(g::CALC), tr("Result"), Act::Copy(s.replace(' ', "")), 1000));
        }
        let words: Vec<&str> = q.split_whitespace().collect();
        if words.len() > 1 && ["timer", "minutnik", "таймер"].contains(&words[0].to_lowercase().as_str()) {
            if let Some(s) = quickadd::duration(&words[1..].join(" ")) {
                v.push(hit(&format!("{} {}", tr("Timer"), smooth_core::date::exact(s)), "", IconRef::Glyph(g::TIMER), tr("Command"), Act::Timer(s), 990));
            }
        }
        if let Some((name, url)) = search::shortcut(q) {
            v.push(hit(&format!("{}: {}", name, words[1..].join(" ")), "", IconRef::Glyph(g::GLOBE), tr("Web"), Act::Url(url), 950));
        }
        let mut seen = std::collections::HashSet::new();
        for a in &st.apps {
            if let Some((s, corrected)) = rank(&a.name) {
                if !seen.insert(&a.id) {
                    continue;
                }
                let known = st.tasks.iter().any(|t| t.id == a.id) as i32 * 25;
                let mut h = app_hit(st, &a.id, s + known);
                if corrected {
                    h.sub = explain();
                }
                v.push(h);
            }
        }
        for (i, space) in st.cfg.spaces.iter().enumerate() {
            if let Some(score) = search::score(q, &space.name) {
                v.push(hit(&space.name, "", IconRef::Glyph(g::WINDOW), tr("Workspace"), Act::OpenSpace(i), score));
            }
        }
    }
    if mode != Mode::Windows {
        let commands: [(&'static str, char, Act); 16] = [
            ("Charge", g::BLUETOOTH, Act::Charge(None)),
            ("Microphone", g::MIC, Act::LocateMic),
            ("Players", g::CAST, Act::Open(What::MediaSources)),
            ("Settings", g::SETTINGS, Act::Open(What::Settings(Page::Overview))),
            ("Lock", g::LOCK, Act::Session(Session::Lock)),
            ("Sleep", g::MOON, Act::Session(Session::Sleep)),
            ("Restart", g::RESTART, Act::Session(Session::Restart)),
            ("Shut down", g::POWER, Act::Session(Session::ShutDown)),
            ("Sign out", g::SIGN_OUT, Act::Session(Session::SignOut)),
            ("Focus", g::FOCUS, Act::Focus),
            ("Quick settings", g::SETTINGS, Act::Open(What::Quick(Quick::Main))),
            ("Screenshot", g::PICTURE, Act::Url("ms-screenclip:".into())),
            ("Clipboard", g::STASH, Act::Open(What::Clips)),
            ("Colour picker", g::PICKER, Act::ColorPicker),
            ("Task Manager", g::SPEED, Act::Url("taskmgr.exe".into())),
            ("Weather", g::SUN, Act::Open(What::Weather)),
        ];
        for (name, glyph, act) in commands {
            if st.palette && matches!(act, Act::Session(_)) {
                continue;
            }
            if name == "Weather" && st.weather.is_none() {
                continue;
            }
            if let Some(s) = search::score(q, tr(name)).max(search::score(q, name)).or_else(|| q.is_empty().then_some(100)) {
                v.push(hit(tr(name), smooth_core::APP, IconRef::Glyph(glyph), tr("Command"), act, s - 30));
            }
        }
        for (name, url, glyph) in PAGES {
            if let Some(s) = search::score(q, tr(name)).max(search::score(q, name)).or_else(|| q.is_empty().then_some(100)) {
                v.push(hit(tr(name), tr("Windows settings"), IconRef::Glyph(*glyph), tr("Settings"), Act::Url(url.to_string()), s - 45));
            }
        }
    }
    if mode == Mode::Windows || mode == Mode::All && q.chars().count() >= 3 {
        for (i, w) in st.wins.iter().enumerate() {
            let id = st.owner.get(&w.hwnd).cloned().unwrap_or_default();
            let app = st.app_name(&id);
            let mut found = rank(&w.title);
            if mode == Mode::Windows {
                let by_app = search::score(q, &app).or_else(|| q.is_empty().then_some(100)).map(|s| (s, false));
                found = found.max(by_app);
            }
            if let Some((score, corrected)) = found.filter(|(s, _)| mode == Mode::Windows || *s > 100) {
                let mut sub = if corrected { format!("{} · {}", explain(), app) } else { app };
                if st.wins.iter().any(|other| other.hwnd != w.hwnd && other.title == w.title) {
                    sub.push_str(&format!(" · #{}", i + 1));
                }
                v.push(hit(&w.title, &sub, IconRef::App(id), tr("Open window"), Act::SearchWindow(w.hwnd, w.pid), score - 70));
            }
        }
    }
    if mode == Mode::All {
        if let Some(u) = search::as_url(q) {
            v.push(hit(q, tr("Open in the browser"), IconRef::Glyph(g::GLOBE), tr("Web"), Act::Url(u), 940));
        }
        let e = st.cfg.search.engine;
        v.push(hit(q, &format!("{} {}", tr("Search with"), e.name()), IconRef::Glyph(g::GLOBE), tr("Web"), Act::Url(e.url(q)), 40));
    }
    sort(&mut v);
    v
}
pub fn sort(v: &mut [Hit]) {
    v.sort_by(|a, b| b.score.cmp(&a.score).then(a.title.len().cmp(&b.title.len())));
}
/// Recompute search results after the app list changed, keeping file hits that arrived earlier.
pub fn refresh(st: &State, query: &str, previous: &[Hit]) -> Vec<Hit> {
    let mut v = results(st, query);
    if !v.is_empty() {
        v.extend(previous.iter().filter(|h| matches!(h.icon, IconRef::File(_))).cloned());
        sort(&mut v);
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    fn state() -> State {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: smooth_core::config::Lang::En, accent: None };
        let mut st = State::new(Default::default(), look);
        st.apps = ["Notepad", "Notion", "Steam", "Calculator"].iter().map(|n| smooth_platform::apps::App { id: n.to_lowercase(), name: n.to_string(), ..Default::default() }).collect();
        st
    }
    #[test]
    fn palette_query_layout_and_direct_matches() {
        let mut st = state();
        st.apps.push(smooth_platform::apps::App { id: "files".into(), name: "Проводник".into(), ..Default::default() });
        for (q, name) in [("ыеуфь", "Steam"), ("ghjdjlybr", "Проводник")] {
            st.drafts.insert(Field::Search, smooth_core::edit::TextBox::new(q));
            let v = results(&st, st.draft(Field::Search));
            assert_eq!(v[0].title, name);
            assert_eq!(st.draft(Field::Search), q);
        }
        st.apps.push(smooth_platform::apps::App { id: "direct".into(), name: "Ыеуфь".into(), ..Default::default() });
        assert_eq!(results(&st, "ыеуфь")[0].title, "Ыеуфь");
        assert!(matches!(&results(&st,"2+2*3")[0].act, Act::Copy(x) if x=="8"));
        assert!(matches!(&results(&st, "таймер 15")[0].act, Act::Timer(900)));
        assert!(matches!(&results(&st,"yt lofi beats")[0].act,Act::Url(x) if x=="https://www.youtube.com/results?search_query=lofi%20beats"));
    }
    #[test]
    fn palette_query_exact_window_precedes_corrected_app() {
        let mut st = state();
        st.palette = true;
        st.wins.push(smooth_platform::wins::Win { hwnd: 10, pid: 20, title: "Ыеуфь".to_string(), aumid: String::new(), exe: String::new(), monitor: 1, minimized: false });
        assert!(matches!(results(&st, "ыеуфь")[0].act, Act::SearchWindow(10, 20)));
    }
    #[test]
    fn palette_query_windows_and_commands() {
        let mut st = state();
        st.palette = true;
        assert!(results(&st, "@").is_empty());
        for (i, title) in ["Проект — план", "Проект — макет", "Downloads"].iter().enumerate() {
            let hwnd = i as isize + 1;
            st.owner.insert(hwnd, "notepad".into());
            st.wins.push(smooth_platform::wins::Win { hwnd, pid: 17, title: title.to_string(), aumid: String::new(), exe: String::new(), monitor: 1, minimized: false });
        }
        assert_eq!(results(&st, "@").len(), 3);
        assert_eq!(results(&st, "@Notepad").len(), 3);
        let v = results(&st, " @проект ");
        assert_eq!(v.len(), 2);
        assert_eq!(v[1].title, "Проект — макет");
        assert_eq!(results(&st, "@ghjtrn").len(), 2);
        let cmds = results(&st, ">");
        assert!(cmds.len() > 8 && cmds.iter().all(|h| !matches!(h.act, Act::Launch(_) | Act::Session(_) | Act::Admin(_) | Act::Uninstall(_))));
        assert!(results(&st, "steam")[0].more.is_empty());
        assert!(matches!(&results(&st,">sound")[0].act,Act::Url(x) if x=="ms-settings:sound"));
    }
    #[test]
    fn the_obvious_answer_comes_first() {
        let st = state();
        let first = |q: &str| results(&st, q)[0].title.clone();
        assert_eq!(first("notep"), "Notepad");
        assert_eq!(first("2+2*3"), "8");
        assert_eq!(first("timer 10"), "Timer 10m");
        assert_eq!(first("Таймер 1 ч 30 мин"), "Timer 1h 30m");
        assert!(search::score("расчет", "Расчёт").is_some());
        assert_eq!(first("yt lofi beats"), "YouTube: lofi beats");
        assert_eq!(first("rust-lang.org"), "rust-lang.org");
        assert_eq!(first("shut"), "Shut down");
        assert_eq!(first("how tall is the eiffel tower"), "how tall is the eiffel tower");
        assert!(results(&st, "  ").is_empty());
    }
    #[test]
    fn pinning_from_the_results_can_be_taken_back() {
        let mut st = state();
        st.results = results(&st, "notep");
        let can = |st: &State, on: bool| st.results[0].more.iter().any(|m| matches!(&m.2, Act::StartPin(id, x) if id == "notepad" && *x == on));
        assert!(can(&st, true) && !can(&st, false));
        st.cfg.bar.start_pins = Some(vec!["notepad".into()]);
        pins_changed(&mut st);
        assert!(can(&st, false) && !can(&st, true));
        assert!(st.results.iter().filter(|h| !matches!(h.act, Act::Launch(_))).all(|h| h.more.is_empty()));
    }
    #[test]
    fn an_app_can_be_found_and_removed() {
        let mut st = state();
        let what = |st: &State, id: &str| with_app(st, id).concat().iter().map(|m| m.1).collect::<Vec<_>>();
        let (at, off) = ("Open file location", "Uninstall…");
        assert!(![at, off].iter().any(|t| what(&st, "notepad").contains(t)));
        (st.apps[0].target, st.apps[0].remove) = (r"C:\Notes\n.exe".into(), Remove::Entry(Default::default()));
        assert!([at, off].iter().all(|t| what(&st, "notepad").contains(t)));
        // Nothing goes without a question.
        assert!(with_app(&st, "notepad")[2].iter().all(|m| matches!(&m.2, Act::Open(What::Menu(Menu::Uninstall(id))) if id == "notepad")));
        (st.apps[1].id, st.apps[1].place) = ("Notion_x!App".into(), r"C:\Apps\Notion".into());
        assert!([at, "App settings"].iter().all(|t| what(&st, "Notion_x!App").contains(t)));
        assert!(what(&st, r"D:\tool.exe").contains(&at));
    }
    /// Reads the sources, so that no text of the interface is forgotten.
    #[test]
    fn everything_has_a_translation() {
        fn walk(dir: &std::path::Path, out: &mut Vec<String>) {
            for f in std::fs::read_dir(dir).unwrap().flatten() {
                if f.path().is_dir() {
                    walk(&f.path(), out);
                } else if f.path().extension().is_some_and(|e| e == "rs") {
                    let s = std::fs::read_to_string(f.path()).unwrap();
                    out.extend(s.split("tr(\"").skip(1).filter_map(|t| Some(t[..t.find("\")")?].to_string())));
                }
            }
        }
        let mut all: Vec<String> = PAGES.iter().map(|p| p.0.to_string()).collect();
        walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut all);
        all.retain(|t| !t.contains("\").skip"));
        assert!(all.len() > 300);
        let missing: Vec<_> = all.iter().filter(|t| !smooth_core::i18n::known(t)).collect();
        assert!(missing.is_empty(), "{missing:?}");
    }
    #[test]
    fn the_web_is_always_an_option() {
        assert!(results(&state(), "zzzz").iter().any(|h| matches!(&h.act, Act::Url(u) if u.contains("zzzz"))));
    }
    #[test]
    fn refresh_drops_uninstalled_apps_and_keeps_files() {
        let mut st = state();
        let mut prev = results(&st, "notep");
        prev.push(file_hit(&smooth_platform::files::Hit { name: "notes.txt".into(), path: r"C:\notes.txt".into(), folder: false }));
        st.apps.retain(|a| a.id != "notepad");
        let after = refresh(&st, "notep", &prev);
        assert!(!after.iter().any(|h| matches!(&h.act, Act::Launch(id) if id == "notepad")));
        assert!(after.iter().any(|h| matches!(&h.icon, IconRef::File(p) if p == r"C:\notes.txt")));
    }
}

pub fn activate_checked(expected: u32, owner: impl FnOnce() -> u32, activate: impl FnOnce()) -> bool {
    if expected == 0 || owner() != expected {
        return false;
    }
    activate();
    true
}
pub fn activate_window(h: isize, pid: u32) -> bool {
    use smooth_platform::{util, wins};
    wins::exists(h) && activate_checked(pid, || wins::pid(util::hwnd(h)), || wins::activate(h))
}

#[test]
fn palette_ui_eighth_row_and_short_screen() {
    let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: smooth_core::config::Lang::En, accent: None };
    let mut st = State::new(Default::default(), look);
    st.palette = true;
    st.results = results(&st, ">");
    st.selected = 7;
    st.reveal_result();
    assert_eq!(st.search_top, 1);
    let ctx = crate::ui::Ctx { apps: 0, monitor: 1, w: 640., h: 360. };
    let r = crate::layout::palette(&st, ctx, (640., 480.));
    assert!(r.x >= 12. && r.right() <= 628. && r.bottom() <= 348.);
}
