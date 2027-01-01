//! Draws any view into a file, without touching the screen: `layers.exe --render home out.png`.
//! Used to look at the interface while working on it, and for the pictures in the docs.
use crate::state::*;
use crate::ui::*;
use crate::{layout, views};
use smooth_compose::{Bitmap, Gfx, Painter};
use smooth_core::agents::{Agent, Phase};
use smooth_core::color::{rgb, Color, Palette};
use smooth_core::config::{Agents, Config, Island};
use smooth_core::date::Date;
use smooth_core::edit::TextBox;
use smooth_core::feeds::{Sky, Town, Weather};
use smooth_core::i18n::tr;
use smooth_core::ics::Event;
use smooth_core::release::{Note, Release, Version};
use smooth_core::removal::{Entry, Remove};
use smooth_core::stash::{Picture, Sort, StashKind};
use smooth_core::store::{OwnEvent, Todo};
use smooth_core::tasks::Task;
use smooth_core::usage::{Plan, Window};
use smooth_core::{rect, Rect};
use smooth_platform as os;
use smooth_platform::image::Pixels;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Win32::System::WinRT::*;

mod headless;

/// `what out.png [liquid] [refraction=0.65] [light] [pl|ru] [scale=1.5] [wall=picture.jpg] [cover=art.png] [accent=#rrggbb]`; with an accent the
/// picture is used as it is, so that several views can be put back into one scene.
pub fn run(headless: bool, args: &[String]) -> Result<()> {
    unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        let _queue = CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?;
        if headless {
            return headless::run(args);
        }
        let has = |f: &str| args.iter().any(|a| a == f);
        let val = |f: &str| args.iter().find_map(|a| a.strip_prefix(f)?.strip_prefix('='));
        use smooth_core::config::Lang;
        let language = if has("ru") {
            Lang::Ru
        } else if has("pl") {
            Lang::Pl
        } else {
            Lang::En
        };
        smooth_core::i18n::set_language(language);
        let gfx = Gfx::new()?;
        let scale: f32 = val("scale").and_then(|s| s.parse().ok()).unwrap_or(1.0);
        let mut st = demo(!has("light"), val("wall"), val("accent").and_then(Color::parse));
        st.cfg.bar.icons_only = has("icons-only");
        if has("prism") {
            st.cfg.look.start_icon = smooth_core::config::StartIcon::Prism;
        }
        if has("no-background") {
            st.cfg.bar.hidden_parts.push(smooth_core::config::BarPart::Background);
        }
        if has("liquid") {
            if has("smooth") {
                st.cfg.look.liquid_preset = smooth_core::config::LiquidPreset::Smooth;
            }
            if let Some(depth) = val("refraction").and_then(|v| v.parse::<f32>().ok()).filter(|v| v.is_finite()) {
                st.cfg.look.refraction = depth.clamp(0.0, 1.0);
            }
            if let Some(path) = val("wall") {
                let wall = os::image::load(path, 4096)?;
                st.wallpaper = Some(Bitmap::new(wall.w, wall.h, wall.bgra));
            }
        } else {
            st.cfg.look.glass = smooth_core::config::Glass::Live;
        }
        st.cfg.general.language = language;
        st.cfg.look.theme = if has("light") { smooth_core::config::Theme::Light } else { smooth_core::config::Theme::Dark };
        if let Some(hex) = val("accent").and_then(Color::parse) {
            st.cfg.look.accent = hex.hex();
        }
        st.apply_optics();
        let name = args.first().map_or("bar", |s| s.as_str());
        if matches!(name, "welcome" | "welcome0") {
            st.cfg.general.startup_sound = false;
        }
        if matches!(name, "settings-mods" | "settings-modgallery" | "welcome-music" | "welcome-spotify" | "welcome2") {
            st.mods = crate::mods::Registry::scan(&mut st.cfg, &crate::mods::package::directory());
            for m in &mut st.mods.items {
                m.active = if name == "welcome-spotify" { m.id() == crate::mods::package::SPOTIFY } else { st.cfg.mods[m.id()].enabled && !m.needs_grant() };
            }
        }
        if name == "layers" {
            let dir = std::path::PathBuf::from(args.get(1).map_or(".", |s| s.as_str()));
            let names: Vec<_> = args[2.min(args.len())..].iter().filter(|a| *a != "light" && *a != "pl" && *a != "ru" && !a.contains('=')).collect();
            // Sharp enough to be seen from up close.
            crate::icons::SIZE.store(256, std::sync::atomic::Ordering::Relaxed);
            let picture = |f: &str| val(f).and_then(|p| os::image::load(p, 512).ok()).map(|p| Bitmap::new(p.w, p.h, p.bgra));
            let mut icons = std::collections::HashMap::from([("Notes".to_string(), picture("icon"))]);
            icons.insert(format!("{}{}", crate::icons::FACE, val("face").unwrap_or("")), picture("face"));
            let staged = || {
                let mut st = demo(!has("light"), None, val("accent").and_then(Color::parse));
                st.notes[0].face = val("face").map(|f| smooth_core::toast::Face { path: f.into(), round: true });
                if let Some(p) = val("cover").and_then(|p| os::image::load(p, 640).ok()) {
                    let tint = smooth_core::color::accent(&p.rgba());
                    st.cover = Some((Arc::new(p.clone()), Bitmap::new(p.w, p.h, p.bgra), tint));
                }
                st
            };
            return layers(&gfx, staged, icons, &dir, &names, scale);
        }
        if let Some(path) = val("cover") {
            let px = os::image::load(path, 640)?;
            let tint = smooth_core::color::accent(&px.rgba());
            st.cover = Some((Arc::new(px.clone()), Bitmap::new(px.w, px.h, px.bgra), tint));
        }
        let Some(list) = pick(&mut st, name) else {
            eprintln!("unknown view: {name}");
            std::process::exit(2);
        };
        let out = args.get(1).cloned().unwrap_or("out.png".into());
        // The first pass finds out which pictures are needed.
        for _ in 0..2 {
            let (w, h, px) = paint(&gfx, &st, &list, scale)?;
            let wanted: Vec<String> = st.wanted.borrow_mut().drain().collect();
            for k in wanted {
                let i = crate::icons::load(&k).map(|p| Bitmap::new(p.w, p.h, p.bgra));
                st.icons.borrow_mut().insert(k, i);
            }
            os::image::save_png(std::path::Path::new(&out), &Pixels { w, h, bgra: px })?;
        }
        Ok(())
    }
}

fn pick(st: &mut State, name: &str) -> Option<Vec<What>> {
    let page = |s: &str| views::settings::pages().find(|p| format!("{p:?}").to_lowercase() == s);
    let island = |s: &str| Island::ALL.iter().copied().find(|i| format!("{i:?}").to_lowercase() == s);
    Some(vec![match name {
        "bar" => return Some(vec![]),
        "desktop" => {
            st.side_by_side = true;
            st.cfg.bar.order = vec![Island::Memory, Island::Cpu, Island::Apps, Island::Pill, Island::Status];
            st.code = None;
            st.events.clear();
            st.now = st.today().at(19 * 60 + 42);
            st.sound.volume = 0.4;
            st.screens[0].level = 0.75;
            st.tasks.clear();
            pick(st, "tray-pins")?;
            st.tasks = st.tray.iter().map(|t| Task { id: t.pin_key.clone(), pinned: true, ..Default::default() }).collect();
            st.tray.clear();
            return Some(vec![What::Settings(Page::Look), What::Player, What::Quick(Quick::Main)]);
        }
        "home" | "agenda" => {
            st.tab = st.cfg.home.first_tab().unwrap_or_default();
            st.agenda_open = name == "agenda";
            What::Home(Island::Status)
        }
        "stash" => What::Home(Island::Status),
        "player" => What::Player,
        "materials" => What::Menu(Menu::Material),
        "quick-more" => {
            st.more_quick = true;
            What::Quick(Quick::Main)
        }
        "music" => What::Music,
        "month" => {
            st.month = true;
            st.tab = Tab::Todo;
            What::Home(Island::Status)
        }
        "notes" => {
            st.tab = Tab::Notes;
            What::Home(Island::Status)
        }
        "start" => What::Start,
        "search" => {
            st.drafts.insert(Field::Search, TextBox::new("no"));
            st.field = Some(Field::Search);
            st.results = crate::search::results(st, "no");
            What::Start
        }
        "code" => What::Code,
        "update" | "updating" | "updated" | "stuck" => {
            st.update = new_version(name != "updated");
            match name {
                "updating" => st.update.stage = Stage::Fetching(0.46),
                "stuck" => st.update.stage = Stage::Failed(tr("What arrived is not what was published").into()),
                _ => {}
            }
            What::Update
        }
        "clips" | "clips-pictures" | "clips-search" | "clips-empty" | "shot" | "pill-shot" => {
            copy(st);
            if name.ends_with("pictures") {
                st.sort = Sort::Pictures;
            }
            if name.ends_with("search") {
                st.drafts.insert(Field::Clips, TextBox::new("the"));
            }
            if name.ends_with("empty") {
                st.stash = Default::default();
            }
            st.field = Some(Field::Clips);
            st.clips = st.stash.find(st.draft(Field::Clips), st.sort);
            st.selected = st.newest();
            match name {
                "shot" => What::Shot,
                "pill-shot" => {
                    (st.track, st.code) = (None, None);
                    What::Island(Island::Pill)
                }
                _ => What::Clips,
            }
        }
        "about" => {
            st.update = new_version(true);
            What::Settings(Page::About)
        }
        "newer" => {
            st.update = new_version(true);
            What::Home(Island::Status)
        }
        "switcher" => What::Switcher,
        "windows" => What::Windows("Notes".into()),
        "media-preview" | "media-paused" => {
            let id = "MSEdge";
            st.players.push(os::media::Player { title: String::new(), key: 1, app: id.into(), playing: name == "media-preview", can_play_pause: true, can_prev: true, can_next: true });
            st.owner.insert(401, id.into());
            st.wins.push(os::wins::Win { hwnd: 401, title: "Northern Lights – The Quiet Hours".into(), aumid: id.into(), exe: String::new(), pid: 1, minimized: true, monitor: 1 });
            What::Windows(id.into())
        }
        "carried" => What::Carried(61),
        "quick" => What::Quick(Quick::Main),
        "tray-quick" | "tray-pins" | "tray-bar" => {
            for (id, label) in [
                ("Microsoft.Windows.Explorer", "Explorer"),
                (r"C:\Windows\System32\notepad.exe", "Notepad"),
                (r"C:\Windows\System32\Taskmgr.exe", "Task Manager"),
                ("MSEdge", "Microsoft Edge"),
                (r"C:\Windows\System32\SnippingTool.exe", "Snipping Tool"),
                (r"C:\Windows\System32\mstsc.exe", "Remote Desktop"),
            ] {
                let Some(p) = crate::icons::load(id) else { continue };
                let i = st.tray.len();
                st.icons.borrow_mut().insert(format!("tray:{i}"), Some(Bitmap::new(p.w, p.h, p.bgra.clone())));
                let mut icon = os::tray::Icon::default();
                icon.tip = label.into();
                icon.pin_key = id.into();
                icon.image = Some(Arc::new(p));
                st.tray.push(icon);
                if matches!(i, 0 | 2 | 3) {
                    st.cfg.bar.toggle_tray_pin(id);
                }
            }
            match name {
                "tray-bar" => {
                    st.cfg.bar.order.retain(|i| !matches!(i, Island::Wallpaper | Island::Github | Island::Ai));
                    st.tasks.retain(|t| matches!(t.id.as_str(), "Microsoft.Windows.Explorer" | "MSEdge" | "Notes"));
                    st.code = None;
                    return Some(vec![]);
                }
                "tray-quick" => What::Quick(Quick::Main),
                _ => What::Quick(Quick::Tray),
            }
        }
        "wifi" => What::Quick(Quick::Wifi),
        "connections" => What::Quick(Quick::Connections),
        "bluetooth" => What::Quick(Quick::Bluetooth),
        "mixer" | "mixer-empty" => {
            st.mixer = true;
            if name == "mixer-empty" {
                st.sound.sessions.clear();
            }
            What::Quick(Quick::Main)
        }
        "sound" => What::Quick(Quick::Sound),
        "power" => What::Quick(Quick::Power),
        "weather" => What::Weather,
        "menu" => What::Menu(Menu::App("Notes".into())),
        "menu-start" => What::Menu(Menu::StartApp("Notes".into())),
        "menu-uninstall" => What::Menu(Menu::Uninstall("Notes".into())),
        "tip" => What::Tip("Visual Studio Code".into()),
        "welcome-splash" => {
            st.intro_started = Some(Instant::now() - Duration::from_millis(1050));
            What::Welcome(SetupStep::Splash)
        }
        "welcome0" | "welcome" => What::Welcome(SetupStep::Intro),
        "welcome1" | "welcome-look" => What::Welcome(SetupStep::Appearance),
        "welcome-guide" => What::Welcome(SetupStep::Guide),
        "welcome-panel" => What::Welcome(SetupStep::Panel),
        "welcome-resources" => {
            st.resources.hardware = crate::app::resources::Hardware::detect(false);
            What::Welcome(SetupStep::Resources)
        }
        "welcome2" | "welcome-music" | "welcome-spotify" => What::Welcome(SetupStep::Music),
        "welcome-windows" => What::Welcome(SetupStep::Windows),
        _ => match name.split_once('-') {
            Some(("settings", p)) => What::Settings(page(p)?),
            Some(("widget", i)) => What::Widget(island(i)?),
            Some(("pill", mode)) => {
                if mode != "music" {
                    st.track = None;
                }
                let soon = Instant::now() + Duration::from_secs(60);
                match mode {
                    "idle" => st.events.clear(),
                    "toast" => st.toast = st.notes.first().map(|n| Toast { note: n.clone(), until: soon, to: To::Sender }),
                    "agent" => st.agents = Some(vec![agent("Dark theme for the settings", Phase::Question)]),
                    "agents" => st.agents = Some(vec![agent("Dark theme for the settings", Phase::Working), agent("Release notes", Phase::Working)]),
                    "code" => {}
                    "volume" => st.volume_until = Some(soon),
                    "timer" => st.timer = Some(Timer { total: 1500, ends: Instant::now() + Duration::from_secs(1112), paused: None, focus: true }),
                    _ => {}
                }
                st.cfg.alerts.agents = Agents::All;
                if mode != "code" {
                    st.code = None;
                }
                if mode == "next" {
                    st.events[0].start = st.now + 720;
                }
                What::Island(Island::Pill)
            }
            _ => return None,
        },
    }])
}

/// Somebody has been copying for a while; the pictures are the ones Windows comes with.
fn copy(st: &mut State) {
    let utc = os::util::now();
    let mut put = |k, ago, p| {
        st.stash.push(k, utc - ago, p);
    };
    let mut at = 86400 * 3;
    for (i, name) in [
        "Screen\\img105",
        "Wallpaper\\ThemeB\\img25",
        "Wallpaper\\ThemeC\\img30",
        "Screen\\img104",
        "Wallpaper\\ThemeD\\img33",
        "Wallpaper\\ThemeA\\img21",
        "Wallpaper\\Windows\\img19",
        "Screen\\img101",
    ]
    .into_iter()
    .enumerate()
    {
        let path = format!("C:\\Windows\\Web\\{name}.jpg");
        if let Ok(Pixels { w, h, .. }) = os::image::load(&path, 4096) {
            let bytes = std::fs::metadata(&path).map_or(0, |m| m.len());
            put(StashKind::Image(path), at, Some(Picture { w, h, bytes, shot: i % 2 == 1 }));
            at /= 3;
        }
    }
    put(StashKind::Text("#2f7cf6".into()), 400, None);
    put(
        StashKind::Text("The harbour office opens at eight. Bring the blue folder and both sets of keys, and ask for the tide table at the desk.\n\nThe boat leaves from the second pier.".into()),
        200,
        None,
    );
    put(StashKind::Files(vec![r"C:\Windows\notepad.exe".into(), r"C:\Windows\win.ini".into()]), 120, None);
    put(StashKind::Text("https://www.rust-lang.org/learn".into()), 50, None);
    if let Some(i) = st.stash.items.iter().find(|i| i.shot()) {
        st.shot = Some(Shot { id: i.id, until: Instant::now() + Duration::from_secs(60), away: false });
    }
}

/// The parts of views, each in a file of its own and without the glass, for putting them together elsewhere.
/// `layers.json` says where everything goes. A view can have a value: `pill-volume:0.4`, `search:timer 10`.
fn layers(gfx: &Rc<Gfx>, demo: impl Fn() -> State, mut icons: std::collections::HashMap<String, Option<Rc<Bitmap>>>, dir: &std::path::Path, names: &[&String], scale: f32) -> Result<()> {
    let _ = std::fs::create_dir_all(dir);
    let sh = &gfx.shared;
    let four = |r: Rect| serde_json::json!([r.x, r.y, r.w, r.h]);
    let hex = |c: Color| serde_json::json!([c.r, c.g, c.b, c.a]);
    let mut all = serde_json::Map::new();
    for (n, full) in names.iter().enumerate() {
        let (name, value) = full.split_once(':').unwrap_or((full, ""));
        let mut st = demo();
        let Some(list) = pick(&mut st, name) else {
            eprintln!("unknown view: {name}");
            continue;
        };
        let number = value.parse::<f32>().ok();
        match (name, number) {
            ("pill-volume", Some(v)) => st.sound.volume = v,
            ("pill-timer", Some(v)) => st.timer = Some(Timer { total: 600, ends: Instant::now(), paused: None, focus: false }).map(|t| Timer { ends: t.ends + Duration::from_secs_f32(v), ..t }),
            ("switcher", Some(v)) => {
                st.selected = v as usize;
                st.switch.truncate(6);
            }
            ("search", _) if !value.is_empty() => {
                st.drafts.insert(Field::Search, TextBox::new(value));
                st.results = crate::search::results(&st, value);
                st.selected = 0;
            }
            _ => {}
        }
        let mut ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
        let whole = list.is_empty();
        let parts: Vec<(What, Rect)> = if whole {
            layout::islands(&st, sh, &mut ctx, None).into_iter().map(|(i, r)| (What::Island(i), r)).collect()
        } else {
            let s = views::size(&st, sh, ctx, &list[0]);
            vec![(list[0].clone(), rect(0.0, 0.0, s.0, s.1))]
        };
        for (what, r) in parts {
            let key = match &what {
                What::Island(i) if whole => format!("{full}/{}", format!("{i:?}").to_lowercase()),
                _ => full.to_string(),
            };
            let file = |k: &str| format!("{n}{}{k}.png", if whole { key.rsplit('/').next().unwrap_or("") } else { "" });
            let mut out = Out::default();
            // Twice: the first time finds out which pictures are needed.
            for _ in 0..2 {
                st.icons.borrow_mut().extend(icons.clone());
                let (w, h) = ((r.w * scale).ceil() as u32, (r.h * scale).ceil() as u32);
                let bgra = gfx.offscreen(w, h, scale, |p| {
                    p.inner(rect(0.0, 0.0, r.w, r.h), |p| {
                        let mut ui = Ui::new(p, &st, ctx);
                        views::draw(&mut ui, &what);
                        out = ui.out;
                    });
                    if let Some((a, h)) = out.body {
                        p.clip(a);
                        p.inner(rect(a.x, a.y, a.w, h), |p| views::body(&mut Ui::new(p, &st, ctx), &what));
                        p.unclip();
                    }
                })?;
                os::image::save_png(&dir.join(file("")), &Pixels { w, h, bgra })?;
                for k in st.wanted.borrow_mut().drain() {
                    icons.entry(k.clone()).or_insert_with(|| crate::icons::load(&k).map(|p| Bitmap::new(p.w, p.h, p.bgra)));
                }
            }
            let mut sprites = vec![];
            for (i, s) in out.sprites.iter().enumerate() {
                let (w, h) = ((s.r.w * scale * 1.5).ceil() as u32, (s.r.h * scale * 1.5).ceil() as u32);
                let bgra = gfx.offscreen(w, h, scale * 1.5, |p| draw_sprite(p, &st, &s.draw, p.area()))?;
                let name = file(&format!("-{i}"));
                os::image::save_png(&dir.join(&name), &Pixels { w, h, bgra })?;
                sprites.push(serde_json::json!({ "key": s.key, "at": four(s.r), "file": name }));
            }
            let view = serde_json::json!({
                "file": file(""), "at": four(r), "radius": views::radius(&what, r.h), "sprites": sprites,
                "ring": out.ring.map(|(r, q)| serde_json::json!([r.x, r.y, r.w, r.h, q])),
                "wave": out.wave.map(|(r, c)| serde_json::json!({ "at": four(r), "colour": hex(c) })),
                "caret": out.caret.map(four),
                "windows": out.thumbs.iter().map(|(h, r)| serde_json::json!({ "id": h, "at": four(*r) })).collect::<Vec<_>>(),
                "spots": out.spots.iter().map(|s| serde_json::json!({ "name": s.label, "at": four(s.r) })).collect::<Vec<_>>(),
            });
            all.insert(key, view);
        }
        let p = &st.pal;
        all.insert("palette".into(), serde_json::json!({ "accent": hex(p.accent), "text": hex(p.text), "dim": hex(p.dim), "rim": hex(p.rim), "top": hex(p.tint.0), "bottom": hex(p.tint.1) }));
    }
    let _ = std::fs::write(dir.join("layers.json"), serde_json::Value::Object(all).to_string());
    Ok(())
}

fn new_version(newer: bool) -> Update {
    let own = Version::own();
    let item = |t: &str| Note::Item(t.into());
    let notes = vec![
        Note::Head("New".into()),
        item("Layers can install updates on the next launch. Turn it on in Settings → About."),
        item("Windows can be moved to another screen by dragging their preview."),
        Note::Head("Better".into()),
        item("Alt+Tab lays windows out wider than tall."),
        item("Notifications show the picture of whoever wrote."),
    ];
    let version = if newer { Version(own.0, own.1 + 1, 0) } else { own };
    let release = Release { version, notes, url: String::new(), api: String::new(), size: 1, sum: String::new(), page: String::new() };
    Update { release: Some(release), stage: Stage::Rest, looked: Some(Date::new(2026, 5, 14).at(16 * 60)) }
}

fn agent(title: &str, phase: Phase) -> Agent {
    Agent { id: title.into(), title: title.into(), project: "Notes".into(), run: String::new(), phase }
}

fn glass(p: &mut Painter, st: &State, r: Rect, radius: f32, lens: Option<&Bitmap>) {
    shadow(p, st, r, radius);
    if let Some(image) = lens {
        p.image(image, r, radius, 1.0);
    } else {
        tint(p, st, r, radius);
    }
}

fn shadow(p: &Painter, st: &State, r: Rect, radius: f32) {
    if st.flat() {
        return;
    }
    for i in (1..=14).rev() {
        let g = i as f32 * 1.6;
        p.fill(rect(r.x - g, r.y - g + 3.0, r.w + 2.0 * g, r.h + 2.0 * g), radius + g, Color::BLACK.alpha(if st.pal.dark { 0.010 } else { 0.005 }));
    }
}

fn tint(p: &Painter, st: &State, r: Rect, radius: f32) {
    if st.material() == smooth_core::config::Glass::Solid {
        p.fill(r, radius, st.pal.solid);
        return;
    }
    p.fill_gradient(r, radius, &[(0.0, st.pal.tint.0), (1.0, st.pal.tint.1)], false);
    p.stroke(r, radius, 1.0, st.pal.rim);
}

/// One view the way the compositor would show it.
pub fn view(p: &mut Painter, st: &State, ctx: Ctx, w: &What, r: Rect) -> Out {
    view_at(p, st, ctx, w, r, &FrameView::default())
}

#[derive(Default)]
struct FrameView<'a> {
    pointer: Option<(f32, f32)>,
    scroll: f32,
    thumbs: Option<&'a std::collections::HashMap<isize, Rc<Bitmap>>>,
}

fn view_at(p: &mut Painter, st: &State, ctx: Ctx, w: &What, r: Rect, frame: &FrameView) -> Out {
    let mut out = Out::default();
    p.inner(r, |p| {
        let mut ui = Ui::new(p, st, ctx);
        views::draw(&mut ui, w);
        out = ui.out;
        let pointer = frame.pointer.map(|(x, y)| (x - r.x, y - r.y));
        if let Some((x, y)) = pointer {
            if let Some(s) = out.spots.iter().rev().find(|s| s.r.contains(x, y)) {
                if let Some(q) = s.glow {
                    p.fill(s.r, q, st.pal.glow);
                }
            }
        }
        if let Some((r, q)) = out.ring {
            p.stroke(r, q, 2.0, st.pal.accent);
        }
        for s in &out.sprites {
            let mut a = s.r;
            if s.magnify && st.bar_on(ctx.monitor).magnify && st.animations() {
                if let Some((x, _)) = pointer.filter(|&(x, y)| p.area().contains(x, y)) {
                    let near = (1.0 - (x - a.cx()).abs() / crate::surface::REACH).max(0.0);
                    let k = 1.0 + (crate::surface::GROWTH - 1.0) * near * near * (3.0 - 2.0 * near);
                    let dy = (k - 1.0) * a.h * 0.5;
                    let offset = if st.bar_on(ctx.monitor).edge == smooth_core::config::Edge::Top { dy } else { -dy };
                    a = a.center(a.w * k, a.h * k).offset(0., offset);
                }
            }
            draw_sprite(p, st, &s.draw, a);
        }
        if let Some((r, c)) = out.wave {
            for i in 0..5 {
                let level = match st.frame_time {
                    Some(t) if st.animations() => 0.55 + 0.4 * (t.as_secs_f32() * 8.0 + i as f32 * 1.7).sin(),
                    _ => [0.45, 0.8, 1.0, 0.6, 0.3][i],
                };
                let h = r.h * level;
                p.fill(rect(r.x + i as f32 * 5.6, r.cy() - h / 2.0, 3.4, h), 1.7, c);
            }
        }
        if let Some((r, t, s)) = &out.marquee {
            p.text(t, *r, *s);
        }
        if let Some(r) = out.caret {
            p.fill(r, 0.8, st.pal.accent);
        }
        for (hwnd, r) in &out.thumbs {
            if let Some(image) = frame.thumbs.and_then(|images| images.get(hwnd)) {
                p.image(image, *r, 9.0, 1.0);
            } else if frame.thumbs.is_none() {
                p.fill_gradient(*r, 9.0, &[(0.0, rgb(0x2b3350)), (1.0, rgb(0x10131f))], false);
            }
        }
        if let Some((r, h)) = out.body {
            p.clip(r);
            let scroll = frame.scroll.clamp(0.0, (h - r.h).max(0.0));
            let mut preview = None;
            p.inner(rect(r.x, r.y - scroll, r.w, h), |p| {
                let mut ui = Ui::new(p, st, ctx);
                views::body(&mut ui, w);
                let o = ui.out;
                if let Some((x, y)) = pointer.filter(|&(x, y)| r.contains(x, y)) {
                    if let Some(s) = o.spots.iter().rev().find(|s| s.r.contains(x - r.x, y - r.y + scroll)) {
                        preview = out.preview_rect(s);
                        if let Some(q) = s.glow {
                            p.fill(s.r, q, st.pal.glow);
                        }
                    }
                }
                if let Some((r, q)) = o.ring {
                    p.stroke(r, q, 2.0, st.pal.accent);
                }
                if let Some(c) = o.caret {
                    p.fill(c, 0.8, st.pal.accent);
                }
            });
            p.unclip();
            if let Some(r) = preview {
                p.stroke(r.inset(1., 1.), 10., 2., st.pal.accent);
            }
        }
    });
    out
}
fn paint(gfx: &Rc<Gfx>, st: &State, list: &[What], scale: f32) -> Result<(u32, u32, Vec<u8>)> {
    let sh = &gfx.shared;
    let mut ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
    let (w, h) = match list.first() {
        _ if st.side_by_side => {
            ctx.w = 1504.0;
            ctx.h = 884.0;
            (ctx.w, ctx.h)
        }
        None => (1920.0, 130.0),
        Some(x) => {
            let s = views::size(st, sh, ctx, x);
            (s.0 + 80.0, s.1 + 80.0)
        }
    };
    let (pw, ph) = ((w * scale) as u32, (h * scale) as u32);
    let liquid = st.material() == smooth_core::config::Glass::Liquid;
    let background = |p: &mut Painter| {
        match &st.wallpaper {
            Some(b) => p.image(b, p.area(), 0.0, 1.0),
            None if liquid => {
                // A fixed set of curves makes the bending visible even without a wallpaper.
                p.fill_gradient(p.area(), 0., &[(0., rgb(0x134564)), (0.32, rgb(0x16a8be)), (0.69, rgb(0x5360d8)), (1., rgb(0x281e68))], true);
                let arc = w * 0.41;
                let disc = rect(w * 0.45, h * 0.34 - arc * 0.5, arc, arc);
                p.fill_gradient(disc, arc / 2., &[(0., rgb(0xffcca2)), (0.37, rgb(0xfa6476)), (1., rgb(0x8c316b))], false);
                for i in 0..5 {
                    let a = disc.inset(-9.0 - i as f32 * 9.0, -9.0 - i as f32 * 9.0);
                    p.stroke(a, a.w / 2.0, 1.4, Color::WHITE.alpha(0.58 - i as f32 * 0.07));
                }
            }
            None => p.fill_gradient(p.area(), 0.0, &[(0.0, rgb(0x3a4a7a)), (1.0, rgb(0xb0688c))], true),
        }
    };
    let parts: Vec<_> = match list.first() {
        _ if st.side_by_side => {
            let windows = layout::appearance_windows(st, ctx).unwrap();
            let islands = layout::islands(st, sh, &mut ctx, None).into_iter().map(|(i, r)| (What::Island(i), r));
            list.iter().cloned().zip(windows).chain(islands).collect()
        }
        None => layout::islands(st, sh, &mut ctx, None).into_iter().map(|(i, r)| (What::Island(i), r.offset(0.0, h - ctx.h))).collect(),
        Some(x) => vec![(x.clone(), rect(40.0, 40.0, w - 80.0, h - 80.0))],
    };
    let has_background = |w: &What| !matches!(w, What::Island(i) if !st.bar_background(ctx.monitor, *i));
    let mut lenses = Vec::new();
    if liquid && parts.iter().any(|(what, _)| has_background(what)) {
        let wall = Bitmap::new(pw, ph, gfx.offscreen(pw, ph, scale, background)?);
        let mut engine = smooth_compose::liquid::Liquid::new(gfx, &wall, pw as i32, ph as i32)?;
        engine.strength(st.cfg.look.refraction);
        for (what, r) in &parts {
            if !has_background(what) {
                lenses.push(None);
                continue;
            }
            let shape = smooth_compose::Shape { rect: r.scale(scale), radius: views::radius(what, r.h) * scale };
            lenses.push(Some(engine.preview(shape, scale, &st.pal)?));
        }
    }
    let px = gfx.offscreen(pw, ph, scale, |p| {
        background(p);
        for (i, (what, r)) in parts.iter().enumerate() {
            if has_background(what) {
                glass(p, st, *r, views::radius(what, r.h), lenses.get(i).and_then(Option::as_deref));
            }
            view(p, st, ctx, what, *r);
        }
    })?;
    Ok((pw, ph, px))
}

/// A made-up day, so that every view has something to show.
fn demo(dark: bool, wall: Option<&str>, accent: Option<Color>) -> State {
    let mut st = sample(dark, wall, accent);
    st.wallpapers = os::wallpaper::choices(12);
    st
}

fn sample(dark: bool, wall: Option<&str>, accent: Option<Color>) -> State {
    let mut cfg = Config::default();
    cfg.general.name = "Ada".into();
    cfg.bar.order = vec![Island::Wallpaper, Island::Github, Island::Cpu, Island::Memory, Island::Status, Island::Pill, Island::Apps, Island::Ai, Island::Disk];
    cfg.weather.town = Some(Town { name: "Kraków".into(), region: "Małopolskie, Polska".into(), lat: 50.0, lon: 20.0 });
    cfg.feeds.github = "ada".into();
    cfg.bar.hidden_apps = vec!["Hidden".into()];
    let mut st = State::new(cfg, os::util::SystemLook { dark, transparency: true, animations: true, h24: true, language: smooth_core::config::Lang::En, accent: None });
    st.input_language = "RU".into();
    for (id, w, h) in [(1, 2560, 1440), (2, 1920, 1080)] {
        let key = format!(r"\\.\DISPLAY{id}");
        let monitor = os::util::Monitor { id, name: key.clone(), x: if id == 1 { 0 } else { 2560 }, y: 0, w, h, primary: id == 1, scale: 1.0 };
        st.displays.push(BarDisplay { monitor, key, enabled: true, refresh_hz: if id == 1 { 240. } else { 400. } });
    }
    let day = Date::new(2026, 5, 14);
    (st.now, st.day) = (day.at(16 * 60 + 29), day);
    st.user = "Ada Nowak".into();
    let picture = match wall {
        Some(f) => os::image::load(f, if accent.is_some() { 4096 } else { 480 }).ok(),
        None => None,
    };
    if let (None, Some(a)) = (&picture, accent) {
        st.accent = a;
        st.cfg.bar.order.retain(|i| *i != Island::Wallpaper);
    }
    if let Some(mut p) = picture {
        match accent {
            Some(a) => {
                st.accent = a;
                st.cfg.bar.order.retain(|i| *i != Island::Wallpaper);
            }
            None => {
                st.accent = smooth_core::color::accent(&p.rgba()).unwrap_or(st.accent);
                p.blur(9);
            }
        }
        st.wallpaper = Some(Bitmap::new(p.w, p.h, p.bgra));
    }
    st.pal = Palette::new(dark, st.accent, st.cfg.look.tint);
    let app = |id: &str, name: &str, t: &str| os::apps::App { id: id.into(), name: name.into(), target: t.into(), ..Default::default() };
    st.apps = vec![
        app("Microsoft.Windows.Explorer", "Explorer", ""),
        app("Microsoft.WindowsNotepad_8wekyb3d8bbwe!App", "Notepad", ""),
        app("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", "Calculator", ""),
        app("Microsoft.Paint_8wekyb3d8bbwe!App", "Paint", ""),
        app("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App", "Terminal", ""),
        app("MSEdge", "Microsoft Edge", ""),
        app("Notes", "Notes", ""),
        app("windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel", "Settings", ""),
    ];
    let notes = &mut st.apps[6];
    (notes.target, notes.remove) = (r"C:\Program Files\Notes\notes.exe".into(), Remove::Entry(Entry { name: "Notes".into(), ..Default::default() }));
    let ids: Vec<String> = st.apps.iter().map(|a| a.id.clone()).collect();
    st.taskbar_pins = ids[..5].to_vec();
    st.tasks = ids
        .iter()
        .enumerate()
        .map(|(i, id)| Task { id: id.clone(), windows: if i % 2 == 0 { (0..1 + i as isize / 3).map(|k| (i * 10) as isize + k + 1).collect() } else { vec![] }, pinned: i < 5 })
        .collect();
    for t in &st.tasks {
        for w in &t.windows {
            st.owner.insert(*w, t.id.clone());
            let title = match w {
                1 => "Pictures",
                21 => "Calculator",
                41 => "cargo build",
                42 => "~/projects",
                61 => "Packing list",
                62 => "Recipes",
                _ => "Ideas for the garden",
            };
            st.wins.push(os::wins::Win { hwnd: *w, title: title.into(), aumid: t.id.clone(), exe: String::new(), pid: 1, minimized: w % 4 == 3, monitor: 1 });
        }
    }
    st.active = 21;
    st.attention.insert(61);
    st.switch = st.wins.iter().map(|w| w.hwnd).collect();
    st.selected = 1;
    let mut cover = vec![];
    for y in 0..96u32 {
        for x in 0..96u32 {
            let d = ((x as f32 - 60.0).hypot(y as f32 - 38.0) / 26.0).min(1.0);
            cover.extend_from_slice(&[(150.0 - 70.0 * d) as u8, (120.0 + 60.0 * (1.0 - d)) as u8, (240.0 - 60.0 * d - y as f32 * 0.6) as u8, 255]);
        }
    }
    let cover = Arc::new(Pixels { w: 96, h: 96, bgra: cover });
    let tint = smooth_core::color::accent(&cover.rgba());
    st.cover = Some((cover.clone(), Bitmap::new(96, 96, cover.bgra.clone()), tint));
    st.track = Some(os::media::Track {
        app: "MSEdge".into(),
        title: "Northern Lights".into(),
        artist: "The Quiet Hours".into(),
        cover: Some(cover),
        playing: true,
        position: 83.0,
        duration: 214.0,
        at: Instant::now(),
        can_next: true,
        can_prev: true,
        can_seek: true,
        sources: 2,
    });
    let dev = |id: &str, name: &str, h| os::audio::Device { id: id.into(), name: name.into(), headphones: h };
    let ses = |exe: &str, volume, muted| os::audio::Session { exe: exe.into(), volume, muted, playing: true };
    st.sound = os::audio::Sound {
        adjusted: None,
        volume: 0.62,
        muted: false,
        device: "a".into(),
        devices: vec![dev("a", "Headphones", true), dev("b", "Desk speakers", false)],
        sessions: vec![ses(r"C:\Windows\explorer.exe", 0.8, false), ses(r"C:\Windows\notepad.exe", 0.4, true), ses("", 0.5, false)],
    };
    let wifi = |s: &str, signal, secure, known, connected| os::net::Wifi { ssid: s.into(), signal, secure, known, connected, profile: String::new() };
    let bt = |n: &str, address, connected, battery| os::net::Bluetooth { name: n.into(), address: Some(address), connected, battery, ..Default::default() };
    st.net = os::net::Net {
        alert_epoch: 0,
        online: true,
        name: "Lighthouse".into(),
        wireless: true,
        bars: 3,
        wifi: Some(true),
        bluetooth: Some(true),
        networks: vec![wifi("Lighthouse", 90, true, true, true), wifi("Harbour Guest", 70, false, false, false), wifi("Library", 40, true, false, false)],
        blocked: false,
        failed: Some("Harbour Guest".into()),
        devices: vec![bt("Headphones", 1, true, Some(80)), bt("Keyboard", 2, false, None)],
        bluetooth_change: None,
    };
    st.wifi_ask = Some("Library".into());
    st.battery = Some(os::power::Battery { percent: 78, charging: false, plugged: false, saver: false, minutes: Some(312) });
    st.screens = vec![os::power::Screen { monitor: 1, level: 0.7 }];
    st.mode = Some(os::power::Mode::Balanced);
    st.plans = vec![os::power::Plan { id: 1, name: "Balanced".into(), active: true }, os::power::Plan { id: 2, name: "High performance".into(), active: false }];
    const GB: u64 = 1 << 30;
    let disk = |letter, label: &str, free, total, busy| os::stats::Disk { letter, label: label.into(), free: free * GB, total: total * GB, busy };
    st.stats = os::stats::Stats { cpu: 0.41, mem_used: 27 * GB, mem_total: 32 * GB, disks: vec![disk('C', "", 296, 953, 0.23), disk('D', "Games", 120, 1862, 0.04)], down: 1.4e6, up: 9.2e4 };
    st.cpu = (0..60).map(|i| 0.25 + 0.2 * (i as f32 * 0.35).sin().abs() + if i % 13 == 0 { 0.25 } else { 0.0 }).collect();
    st.traffic = (0..60).map(|i| (6e5 + 5e5 * (i as f32 * 0.3).sin(), 1e5 + 8e4 * (i as f32 * 0.5).cos())).collect();
    st.top = [("explorer", 0.12, 900), ("notepad", 0.06, 420), ("regedit", 0.02, 300), ("write", 0.01, 210), ("hh", 0.01, 120), ("splwow64", 0.0, 80)]
        .iter()
        .map(|p| os::stats::Process { exe: format!(r"C:\Windows\{}.exe", p.0), cpu: p.1, memory: p.2 << 20 })
        .collect();
    let utc = os::util::now();
    let note = |id, app: &str, aumid: &str, title: &str, body: &str, ago| os::notify::Note {
        id,
        app: app.into(),
        aumid: aumid.into(),
        title: title.into(),
        body: body.into(),
        at: utc - ago,
        face: None,
        link: None,
    };
    st.notes = vec![
        note(1, "Mail", "MSEdge", "Olek Kowal", "Are we still on for tomorrow? I can bring the prints.", 240),
        note(2, "Calendar", "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App", "Design review", "Starts in 15 minutes in the small room", 3000),
    ];
    st.code = Some(Code { digits: "482913".into(), from: "Messages".into(), copied: false, until: Instant::now() + Duration::from_secs(60) });
    for (t, k) in [
        (500, StashKind::Text("https://www.rust-lang.org/learn".into())),
        (90, StashKind::Files(vec![r"C:\Windows\notepad.exe".into(), "b".into()])),
        (40, StashKind::Text("Meet at the north entrance, 13:00".into())),
        (5, StashKind::Code { code: "482913".into(), from: "Messages".into() }),
    ] {
        st.stash.push(k, utc - t, None);
    }
    st.stash.items[1].pinned = true;
    st.todos = [("Send the invoice", false), ("Water the plants", false), ("Book train tickets", true)].iter().map(|t| Todo { text: t.0.into(), done: t.1, day }).collect();
    let ev = |t: &str, place: &str, d: i64, m: i64, len: i64| Event { title: t.into(), place: place.into(), start: day.add(d).at(m), end: day.add(d).at(m + len), all_day: false };
    st.events = vec![ev("Design review", "Small room", 0, 990, 45), ev("Dinner with Ola", "", 0, 1140, 90), ev("Dentist", "", 2, 600, 30), ev("Release day", "", 4, 540, 60)];
    st.own = vec![OwnEvent { title: "Call the bank".into(), start: day.at(17 * 60 + 30) }];
    st.weather = Some(Weather {
        temp: 17.0,
        feels: 15.4,
        wind: 14.0,
        humidity: 62.0,
        sky: Sky::Partly,
        day: true,
        hours: (0..24).map(|i| (((16 + i) % 24) as u8, 17.0 - i as f32 * 0.4, if i % 5 == 3 { Sky::Rain } else { Sky::Partly }, i as f32 * 7.0 % 60.0)).collect(),
        days: (0..7).map(|i| (day.add(i), 6.0 + i as f32, 15.0 + (i % 3) as f32 * 2.0, [Sky::Partly, Sky::Rain, Sky::Clear][i as usize % 3])).collect(),
    });
    let win = |label: &str, used, left, length| Window { label: label.into(), used, resets_at: utc + left, length };
    let plan = |id: &str, name: &str, maker: &str, windows, ago| Plan { id: id.into(), name: name.into(), maker: maker.into(), windows, seen: utc - ago, spare: 0 };
    st.accounts = vec![
        plan("claude", "Claude", "Claude", vec![win("", 58.0, 7200, 18000), win("", 34.0, 4 * 86400, 7 * 86400)], 0),
        plan("codex", "Codex", "Codex", vec![win("", 81.0, 9000, 18000), win("", 61.0, 2 * 86400, 7 * 86400)], 4000),
    ];
    st.found = crate::jobs::Found { t3: Some(2), own: vec![] };
    st.github = (0..200).map(|i| (day.add(i - 199), [0, 2, 1, 3, 4, 0, 1][(i * i) as usize % 7], (i * i) as u32 % 7 * 2)).map(|(d, l, n)| (d, l, if l == 0 { 0 } else { n.max(1) })).collect();
    for d in 0..7 {
        for (i, a) in ids.iter().enumerate().take(5) {
            st.screen.add(day.add(-d), a, 900 * (5 - i as i64) + d * 700);
        }
    }
    st.recent = vec![("notepad.exe".into(), r"C:\Windows\notepad.exe".into()), ("win.ini".into(), r"C:\Windows\win.ini".into())];
    st.towns = vec![];
    st
}

#[test]
fn bar_settings_can_hide_and_restore_the_primary_display() -> Result<()> {
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let gfx = Gfx::new()?;
    let ctx = Ctx { apps: 0, monitor: 1, w: 1280.0, h: 800.0 };
    let mut st = demo(true, None, None);
    for on in [true, false] {
        let mut out = Out::default();
        gfx.offscreen(620, 960, 1.0, |p| {
            let mut ui = Ui::new(p, &st, ctx);
            views::settings::body(&mut ui, Page::Displays);
            out = ui.out;
        })?;
        let display = out.spots.iter().find(|s| s.label.contains("2560")).expect("primary monitor switch");
        assert_eq!(display.role, Role::Toggle(on));
        let Act::Set(change) = &display.act else { panic!("no display action") };
        change(&mut st.cfg);
        assert_eq!(st.cfg.bar.screen_mask(&[r"\\.\DISPLAY1".into(), r"\\.\DISPLAY2".into()]), [!on, true]);
        st.displays[0].enabled = !on;
    }
    Ok(())
}

#[test]
fn resource_modes_respect_monitor_and_manual_limits() {
    let mut st = sample(true, None, None);
    for (mode, full, quarter) in [("performance", 60., 60.), ("balanced", 120., 100.), ("quality", 400., 100.), ("super-performance", 60., 60.)] {
        st.cfg = Config::parse(&format!("[general]\nresource_mode='{mode}'"));
        assert_eq!(st.glass_rate(2), full, "{mode}");
        st.cfg.look.frame_rate = smooth_core::config::FrameRate::Quarter;
        assert_eq!(st.glass_rate(2), quarter);
        assert_eq!(st.glass_rate(1), 60.);
        assert_eq!(st.animations(), mode != "super-performance");
        assert!(!st.cfg.look.refract_windows);
    }
}

#[test]
fn prism_is_selectable_and_preserved() {
    let cfg = Config::parse("[look]\nstart_icon='prism'");
    use smooth_core::config::StartIcon;
    assert_eq!(cfg.look.start_icon, StartIcon::Prism);
    assert_eq!(Config::parse("[look]").look.start_icon, StartIcon::Layers);
    let path = std::env::temp_dir().join(format!("layers-prism-{}.toml", std::process::id()));
    cfg.save(&path).unwrap();
    assert_eq!(Config::load(&path).look.start_icon, StartIcon::Prism);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn practice_hints_fit_scrollable_body() -> Result<()> {
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let gfx = Gfx::new()?;
    let st = sample(true, None, None);
    let ctx = Ctx { apps: 0, monitor: 1, w: 1000., h: 800. };
    let guide = What::Welcome(SetupStep::Guide);
    for width in [340, 640, 666, 860] {
        let mut body = None;
        gfx.offscreen(width, 480, 1., |p| {
            let mut ui = Ui::new(p, &st, ctx);
            views::welcome::draw(&mut ui, SetupStep::Guide);
            body = ui.out.body;
        })?;
        let (area, height) = body.unwrap();
        gfx.offscreen(area.w as u32, height as u32, 1., |p| {
            let mut ui = Ui::new(p, &st, ctx);
            views::body(&mut ui, &guide);
            for s in &ui.out.spots {
                if matches!(s.role, Role::Toggle(_)) {
                    assert!(s.r.h >= 67., "width {width}, clipped hint {}: {:?}", s.label, s.r);
                }
                assert!(s.r.x >= 0. && s.r.y >= 0. && s.r.right() <= area.w && s.r.bottom() <= height, "width {width}, {} extends outside scrollable body: {:?} vs {height}", s.label, s.r);
            }
        })?;
    }
    Ok(())
}

#[test]
fn resource_modes_can_be_compared_and_selected_in_both_flows() -> Result<()> {
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let gfx = Gfx::new()?;
    let ctx = Ctx { apps: 0, monitor: 1, w: 1280., h: 800. };
    let mut st = sample(true, None, None);
    for name in ["welcome-resources", "settings-resources"] {
        let target = pick(&mut st, name).expect("resource screen").remove(0);
        for width in [260, 340, 640] {
            let mut out = Out::default();
            gfx.offscreen(width, 1200, 1., |p| {
                let mut ui = Ui::new(p, &st, ctx);
                views::body(&mut ui, &target);
                out = ui.out;
            })?;
            let cards: Vec<_> = out.spots.iter().filter(|s| matches!(s.role, Role::Radio(_))).collect();
            assert_eq!(cards.len(), 4);
            assert_eq!(cards.iter().filter(|s| s.role == Role::Radio(true)).count(), 1);
            let original = st.cfg.general.resource_mode;
            for (label, rate) in [("Quality mode", 240.), ("Balanced", 120.), ("Performance mode", 60.), ("Super performance", 60.)] {
                let card = cards.iter().find(|s| s.label == tr(label)).expect("selectable profile");
                assert!(card.r.right() <= width as f32);
                if rate > 60. {
                    assert!(card.detail.contains(&format!("{rate:.0}")));
                }
                if card.role == Role::Radio(true) {
                    assert!(matches!(card.act, Act::MeasureResources), "selecting the current mode should retry a failed reading");
                } else {
                    let Act::Set(change) = &card.act else { panic!("missing profile action") };
                    change(&mut st.cfg);
                }
                assert_eq!(st.glass_rate(1), rate);
                if rate == 60. {
                    assert_eq!(st.material(), smooth_core::config::Glass::Solid);
                }
                assert_eq!(st.flat(), label == "Super performance");
                st.cfg.general.resource_mode = original;
            }
            st.cfg.general.resource_mode = smooth_core::config::ResourceMode::Balanced;
        }
    }
    Ok(())
}

#[test]
fn settings_routes_and_search_reach_nested_controls() -> Result<()> {
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let gfx = Gfx::new()?;
    let mut st = sample(true, None, None);
    let draw = |st: &State, ctx: Ctx, page: Page, body: bool| -> Result<Out> {
        let w = What::Settings(page);
        let (width, height) = views::size(st, &gfx.shared, ctx, &w);
        let mut out = Out::default();
        gfx.offscreen(width as u32, height as u32, 1., |p| {
            let mut ui = Ui::new(p, st, ctx);
            views::draw(&mut ui, &w);
            let (area, total) = ui.out.body.unwrap();
            assert!(area.h >= 40. && area.w > 250., "{page:?}: {area:?}");
            for s in &ui.out.spots {
                assert!(s.r.x >= 0. && s.r.y >= 0. && s.r.right() <= width + 0.01 && s.r.bottom() <= height + 0.01, "{} {:?}", s.label, s.r);
            }
            if body {
                p.inner(rect(0., 0., area.w, total), |p| {
                    let mut ui = Ui::new(p, st, ctx);
                    views::body(&mut ui, &w);
                    out = ui.out;
                });
            } else {
                out = ui.out;
            }
        })?;
        Ok(out)
    };
    for (w, h) in [(1280., 720.), (800., 540.), (620., 360.)] {
        let ctx = Ctx { apps: 0, monitor: 1, w, h };
        let mut queue = vec![Page::Overview];
        let mut i = 0;
        while i < queue.len() {
            for s in draw(&st, ctx, queue[i], false)?.spots {
                if let Act::Open(What::Settings(p)) = s.act {
                    if !queue.contains(&p) {
                        queue.push(p);
                    }
                }
            }
            i += 1;
        }
        assert_eq!(queue.len(), views::settings::pages().count());
        for page in views::settings::pages() {
            assert!(queue.contains(&page), "{page:?} unreachable");
        }
        let overview = draw(&st, ctx, Page::Overview, true)?;
        assert!(overview.spots.iter().any(|s| matches!(s.act, Act::Open(What::Welcome(SetupStep::Intro)))));
        assert!(overview.spots.iter().any(|s| matches!(s.act, Act::Open(What::Settings(Page::Displays)))));
    }
    let ctx = Ctx { apps: 0, monitor: 1, w: 1280., h: 720. };
    for (q, target, label) in [
        ("Wi-Fi", Page::Quick, "Network"),
        (tr("Autostart"), Page::Startup, "Start with Windows"),
        (tr("Bar width"), Page::Bar, "Bar width"),
        (tr("Performance mode"), Page::Resources, "Performance mode"),
    ] {
        st.drafts.insert(Field::Settings, TextBox::new(q));
        let out = draw(&st, ctx, Page::Overview, true)?;
        let hit = out.spots.iter().find(|s| matches!(s.act, Act::Setting(_, _))).expect("search hit");
        let Act::Setting(page, r) = &hit.act else { unreachable!() };
        assert_eq!((*page, hit.label.as_str()), (target, tr(label)));
        st.drafts.remove(&Field::Settings);
        let body = draw(&st, ctx, target, true)?;
        assert!(body.spots.iter().any(|s| s.label == tr(label) && (s.r.cy() - r.cy()).abs() < 1.), "incorrect search destination {label}");
    }
    st.cfg.general.resource_mode = smooth_core::config::ResourceMode::Performance;
    st.cfg.bar.set_island(Island::Status, false);
    st.cfg.bar.show_track = false;
    for icons_only in [false, true] {
        st.cfg.bar.icons_only = icons_only;
        for (query, target, label) in [
            (tr("Blur"), Page::Effects, tr("Blur")),
            (tr("Clock and status"), Page::BarIslands, tr("Clock and status")),
            (tr("Equalizer"), Page::BarDetails, tr("Equalizer")),
            (tr("Prism"), Page::Search, tr("Start icon")),
            ("Win+V", Page::Keys, "Win+V"),
        ] {
            st.drafts.insert(Field::Settings, TextBox::new(query));
            let out = draw(&st, ctx, Page::Overview, true)?;
            let mut hits = out.spots.iter().filter(|s| matches!(s.act, Act::Setting(_, _))).take(3);
            assert!(hits.any(|s| matches!(s.act, Act::Setting(p, _) if p == target) && s.label == label), "missing {label} in {query}");
            st.drafts.remove(&Field::Settings);
        }
        let body = draw(&st, ctx, Page::Effects, true)?;
        assert!(body.spots.iter().any(|s| matches!(s.act, Act::Open(What::Settings(Page::Resources)))));
        assert_eq!(st.cfg.general.resource_mode, smooth_core::config::ResourceMode::Performance);
        assert!(!st.cfg.bar.shows_island(Island::Status));
    }
    st.cfg.bar.icons_only = false;
    st.cfg.bar.set_island(Island::Pill, false);
    st.drafts.insert(Field::Settings, TextBox::new(tr("Equalizer")));
    let out = draw(&st, ctx, Page::Overview, true)?;
    let hit = out.spots.iter().find(|s| s.label == tr("Equalizer")).unwrap();
    let Act::Setting(Page::BarDetails, r) = &hit.act else { panic!("no way to restore music") };
    assert!(hit.detail.contains(tr("Hidden from the bar")));
    st.drafts.remove(&Field::Settings);
    let body = draw(&st, ctx, Page::BarDetails, true)?;
    assert!(body.spots.iter().any(|s| s.label == tr("Show again") && (s.r.cy() - r.cy()).abs() < 1.));
    Ok(())
}

#[test]
#[ignore = "Russian locale applies to the whole process. Run separately."]
fn russian_settings_queries_surface_the_controls() -> Result<()> {
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let gfx = Gfx::new()?;
    let ctx = Ctx { apps: 0, monitor: 1, w: 1280., h: 720. };
    let mut st = sample(true, None, None);
    smooth_core::i18n::set_language(smooth_core::config::Lang::Ru);
    st.mods = crate::mods::Registry::scan(&mut st.cfg, &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mods"));
    let mut failures = Vec::new();
    for limited in [false, true] {
        if limited {
            st.cfg.general.resource_mode = smooth_core::config::ResourceMode::Performance;
            st.cfg.bar.set_island(Island::Status, false);
            st.cfg.bar.show_track = false;
            st.cfg.feeds.clipboard = false;
        }
        for (queries, page, label) in [
            ("положение капсулы|плавающая", Page::BarIslands, "Положение капсулы"),
            ("видимость капсулы", Page::BarIslands, "Видимость капсулы"),
            ("вид меню|компактный", Page::Quick, "Вид меню"),
            ("редактировать плитки", Page::QuickActions, "Редактировать плитки"),
            ("кристалл", Page::Look, "Кристалл"),
            ("добрый день|имя|приветствие", Page::General, "Ваше имя"),
            ("вернуть часы|дата справа", Page::BarIslands, "Часы и индикаторы"),
            ("пуск|призма|значок Windows", Page::Search, "Значок «Пуска»"),
            ("размытие|стекло|блюр", Page::Effects, "Размытие"),
            ("буфер|история|Win+V", Page::Home, "Показывать вкладку «Буфер обмена»"),
            ("буфер|история|Win+V", Page::Privacy, "Сохранять историю буфера обмена"),
            ("буфер|история|Win+V", Page::Keys, "Win+V"),
            ("музыка|звезда|Яндекс", Page::Mods, "Яндекс Музыка"),
            ("тормозит|нагрузка|видеопамять", Page::Resources, ""),
        ] {
            for query in queries.split('|') {
                st.drafts.insert(Field::Settings, TextBox::new(query));
                gfx.offscreen(620, 480, 1., |p| {
                    let mut ui = Ui::new(p, &st, ctx);
                    views::settings::body(&mut ui, Page::Overview);
                    let hits = ui
                        .out
                        .spots
                        .iter()
                        .filter_map(|s| match s.act {
                            Act::Setting(page, _) => Some((page, s.label.as_str())),
                            _ => None,
                        })
                        .take(3)
                        .collect::<Vec<_>>();
                    if !hits.iter().any(|&(p, name)| p == page && (label.is_empty() || name == label)) {
                        failures.push(format!("{query} → {page:?} {label}: {hits:?}"));
                    }
                })?;
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    Ok(())
}

#[test]
fn today_keeps_all_seven_events_and_the_input_accessible_on_short_screens() -> Result<()> {
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let gfx = Gfx::new()?;
    let mut st = sample(true, None, None);
    st.events.clear();
    st.day = Date::new(2026, 8, 1);
    st.cfg.general.week_starts_monday = true;
    st.month = true;
    st.tab = Tab::Todo;
    st.timer = Some(Timer { total: 60, ends: Instant::now() + Duration::from_secs(60), paused: None, focus: false });
    st.own = (1..=7).map(|i| OwnEvent { start: st.day.at(600 + 30 * i), title: format!("Meeting {i}") }).collect();
    assert_eq!(st.event_dots(st.day), 3);
    st.drafts.insert(Field::Todo, TextBox::new("Lunch 13:00"));
    for (height, scale) in [(720., 1.), (720., 1.25), (600., 1.5), (540., 2.)] {
        let ctx = Ctx { apps: 0, monitor: 1, w: 960., h: height };
        for floating in [false, true] {
            st.cfg.bar.floating_panels = floating;
            for open in [false, true] {
                st.agenda_open = open;
                let (w, h) = views::home::size(&st, ctx);
                gfx.offscreen((w * scale) as u32, (h * scale) as u32, scale, |p| {
                    let mut ui = Ui::new(p, &st, ctx);
                    views::home::draw(&mut ui);
                    let controls = &ui.out.spots;
                    assert!(controls.iter().any(|s| matches!(s.act, Act::Field(Field::Agenda)) && s.r.h >= 36. && s.r.bottom() <= h));
                    assert!(controls.iter().any(|s| matches!(s.act, Act::Agenda(v) if v != open) && s.r.h >= 32.));
                    if open {
                        let (area, total) = ui.out.body.unwrap();
                        p.inner(rect(0., 0., area.w, total), |p| {
                            let mut body = Ui::new(p, &st, ctx);
                            views::home::body(&mut body);
                            assert_eq!(body.out.spots.iter().filter(|s| matches!(s.act, Act::EventDelete(_))).count(), 7);
                            assert!(body.out.spots.iter().all(|s| s.r.bottom() <= total));
                        });
                    } else {
                        let days: Vec<_> = controls.iter().filter(|s| matches!(s.role, crate::ui::Role::Radio(_)) && matches!(s.act, Act::Day(_))).collect();
                        assert_eq!(days.len(), 42);
                        assert!(days.iter().all(|s| s.r.h >= 25.));
                        if controls.iter().any(|s| matches!(s.act, Act::Field(Field::Todo))) {
                            assert!(controls.iter().any(|s| matches!(s.act, Act::KeepTask)));
                            assert!(controls.iter().any(|s| matches!(s.act, Act::Submit(Field::Todo))));
                        }
                    }
                })?;
            }
        }
    }
    Ok(())
}

#[test]
fn quick_items_have_context_menus_and_match_the_fixed_preview() -> Result<()> {
    use smooth_core::config::{Edge, QuickItem, QuickTile};
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let gfx = Gfx::new()?;
    let mut st = sample(true, None, None);
    let mut icon = os::tray::Icon::default();
    icon.image = Some(Arc::new(Pixels { w: 1, h: 1, bgra: vec![255; 4] }));
    st.tray.push(icon);
    st.more_quick = true;
    let render = |st: &State, ctx: Ctx, what: What, scale: f32| -> Result<(Out, Out)> {
        let (w, h) = views::size(st, &gfx.shared, ctx, &what);
        let mut result = (Out::default(), Out::default());
        gfx.offscreen((w * scale).ceil() as u32, (h * scale).ceil() as u32, scale, |p| {
            let mut ui = Ui::new(p, st, ctx);
            views::draw(&mut ui, &what);
            result.0 = ui.out;
            if let Some((r, height)) = result.0.body {
                p.inner(rect(0., 0., r.w, height), |p| {
                    let mut ui = Ui::new(p, st, ctx);
                    views::body(&mut ui, &what);
                    result.1 = ui.out;
                });
            }
        })?;
        Ok(result)
    };
    let ctx = Ctx { apps: 0, monitor: 1, w: 1920., h: 1080. };
    let items = || QuickItem::CONTROLS.into_iter().chain(QuickTile::ALL.iter().copied().map(QuickItem::Action));
    for (w, h, scale, edge, floating) in [(1920., 1080., 1., Edge::Bottom, false), (800., 540., 1.25, Edge::Top, true), (640., 360., 2., Edge::Bottom, true)] {
        let ctx = Ctx { w, h, ..ctx };
        st.cfg.bar.floating_panels = floating;
        st.cfg.bar.edge = edge;
        let (mut main, body) = render(&st, ctx, What::Quick(Quick::Main), scale)?;
        main.spots.extend(body.spots);
        let (preview, settings) = render(&st, ctx, What::Settings(Page::QuickActions), scale)?;
        let list = preview.body.unwrap().0;
        for item in items() {
            assert!(main.spots.iter().any(|s| matches!(s.alt, Act::Open(What::Menu(Menu::QuickItem(i))) if item == i)), "{item:?} at {w}×{h}");
            let cell = preview.spots.iter().find(|s| matches!(s.act, Act::HideQuick(i) if i == item)).unwrap();
            assert!(cell.r.w > 0. && cell.r.h > 0. && (cell.r.x >= list.right() || cell.r.bottom() <= list.y));
            if matches!(item, QuickItem::Action(_)) {
                let row = settings.spots.iter().find(|s| s.preview == Some(PreviewTarget::Quick(item)) && s.role == Role::Toggle(true)).unwrap();
                assert_eq!(preview.preview_rect(row), Some(cell.r));
            }
        }
        assert!(main.spots.iter().any(|s| matches!(s.alt, Act::TrayMenu(_))));
        for s in &main.spots {
            let item = match s.act {
                Act::Wifi(_) | Act::Open(What::Quick(Quick::Wifi)) => QuickItem::Network,
                Act::Bluetooth(_) | Act::Open(What::Quick(Quick::Bluetooth)) => QuickItem::Bluetooth,
                Act::Mute | Act::Slide(Slide::Volume) => QuickItem::Volume,
                Act::Slide(Slide::Brightness(_)) => QuickItem::Brightness,
                _ => continue,
            };
            assert!(matches!(s.alt, Act::Open(What::Menu(Menu::QuickItem(i))) if item == i));
        }
    }
    for item in items() {
        let (menu, _) = render(&st, ctx, What::Menu(Menu::QuickItem(item)), 1.)?;
        assert!(menu.spots.iter().any(|s| matches!(s.act, Act::HideQuick(i) if item == i)));
        assert_eq!(menu.spots.iter().any(|s| matches!(s.act, Act::Open(What::Quick(Quick::Sound)))), item == QuickItem::Volume);
        assert_eq!(menu.spots.iter().any(|s| matches!(s.act, Act::Open(What::Quick(Quick::Connections)))), matches!(item, QuickItem::Network | QuickItem::Bluetooth));
    }
    let second = st.displays[1].key.clone();
    st.editing_display = Some(second.clone());
    let item = QuickItem::Action(QuickTile::Focus);
    st.cfg.bar.edit(Some(&second)).quick.set_visible(item, false);
    let (preview, rows) = render(&st, ctx, What::Settings(Page::QuickActions), 1.)?;
    assert!(!preview.spots.iter().any(|s| matches!(s.act, Act::HideQuick(i) if i == item)));
    let restore = rows.spots.iter().find(|s| s.label == tr("Focus") && s.role == Role::Toggle(false)).unwrap();
    let Act::Set(change) = &restore.act else { panic!("missing restore action") };
    change(&mut st.cfg);
    assert_eq!(st.edited_bar().quick, st.cfg.bar.quick);
    st.cfg.bar.edit(Some(&second)).quick.set_visible(item, false);
    let undo = What::Menu(Menu::RestoreQuick { item, key: Some(second), inherited: true });
    let (menu, _) = render(&st, ctx, undo, 1.)?;
    let Act::Set(restore) = &menu.spots[0].act else { panic!("missing undo action") };
    restore(&mut st.cfg);
    assert!(st.cfg.bar.displays.is_empty());
    Ok(())
}

#[test]
#[ignore = "requires an interactive desktop and a fresh SLOY_HOME"]
fn quick_right_click_hides_and_restores_without_activating_the_action() -> Result<()> {
    use crate::app::{App, Run};
    use crate::overlay::Slot;
    use crate::win::{Button, Ev};
    use smooth_core::config::{Edge, QuickItem, QuickTile};
    let profile = os::util::data_dir();
    assert!(os::util::home_override().is_some() && !profile.exists());
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        windows::Win32::System::Ole::OleInitialize(None)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let mut app = App::new(Run { trial: true, hands_off: true, screens: 0 })?;
    app.motion.reduced = true;
    let monitor = app.screens[0].m.id;
    let key = app.st.edit_key(monitor);
    let item = QuickItem::Action(QuickTile::Quiet);
    let click = |app: &mut App, slot: Slot, button: Button, find: fn(&Spot) -> bool| -> Result<()> {
        let screen = &mut app.screens[0];
        screen.refresh(&app.st, app.motion, &app.shown, views::topic::ALL)?;
        let surface = screen.surface(slot).unwrap();
        let place = surface.page.order().into_iter().find(|&p| surface.page.spot(p).is_some_and(find)).expect("control missing");
        let (_, r) = screen.spot(slot, place).unwrap();
        let (x, y) = ((r.cx() * screen.scale).round() as i32, (r.cy() * screen.scale).round() as i32);
        let input = screen.input;
        app.input(Ev::Press(input, button, x, y));
        app.input(Ev::Release(input, button, x, y));
        Ok(())
    };
    for (edge, floating) in [(Edge::Bottom, false), (Edge::Top, true)] {
        app.st.cfg.bar.edge = edge;
        app.st.cfg.bar.floating_panels = floating;
        let before = app.st.cfg.clone();
        let slot = if floating { Slot::Pop } else { Slot::Bar(Island::Status) };
        app.open(What::Quick(Quick::Main), Some(monitor), None);
        click(&mut app, slot, Button::Right, |s| s.label == tr("Do not disturb"))?;
        assert_eq!(app.shown.menu.as_ref().unwrap().what, What::Menu(Menu::QuickItem(item)));
        assert_eq!(app.st.cfg, before);
        click(&mut app, Slot::Menu, Button::Left, |s| matches!(s.act, Act::HideQuick(_)))?;
        assert_eq!(app.panel(), Some(&What::Quick(Quick::Main)));
        assert_eq!(app.st.cfg.alerts, before.alerts);
        assert!(!app.st.bar_on(monitor).quick.shows(item));
        app.save();
        assert!(!Config::load(&profile.join("config.toml")).bar.for_display(key.as_deref()).quick.shows(item));
        click(&mut app, Slot::Menu, Button::Left, |s| s.label == tr("Show again"))?;
        assert_eq!(app.st.cfg, before);
        app.close(false);
    }
    Ok(())
}

#[test]
fn custom_bar_and_quick_actions_follow_the_selected_display() -> Result<()> {
    use smooth_core::config::{BarPart, BarSize, Edge, QuickTile};
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let gfx = Gfx::new()?;
    let mut st = sample(true, None, None);
    let ctx = Ctx { apps: 0, monitor: 1, w: 1920., h: 1080. };
    let render = |st: &State, ctx: Ctx, what: What, body: bool| -> Result<Out> {
        let mut out = Out::default();
        let (w, h) = if body { (600., 1500.) } else { views::size(st, &gfx.shared, ctx, &what) };
        gfx.offscreen(w as u32, h as u32, 1., |p| {
            let mut ui = Ui::new(p, st, ctx);
            if body {
                views::body(&mut ui, &what);
            } else {
                views::draw(&mut ui, &what);
            }
            out = ui.out;
        })?;
        Ok(out)
    };
    let original = st.cfg.bar.style.clone();
    let setup = What::Welcome(SetupStep::Panel);
    let second_key = st.displays[1].key.clone();
    st.editing_display = Some(second_key.clone());
    let panel = render(&st, ctx, setup, true)?;
    let spacious = panel.spots.iter().find(|s| s.label == tr("Spacious")).unwrap();
    let Act::Set(change) = &spacious.act else { panic!("missing panel preset") };
    change(&mut st.cfg);
    assert_eq!(st.bar_on(1), &original);
    assert_eq!(st.bar_on(2).height, 52.);
    st.editing_display = None;
    st.cfg.bar.displays.clear();
    let header = render(&st, ctx, What::Settings(Page::Bar), false)?;
    let second = st.displays[1].key.clone();
    assert!(header.spots.iter().any(|s| matches!(&s.act, Act::EditDisplay(Some(k)) if k == &second)));
    st.editing_display = Some(second.clone());
    let basics = render(&st, ctx, What::Settings(Page::Bar), true)?;
    for size in [BarSize::Span, BarSize::Apps, BarSize::Height, BarSize::Icon] {
        assert!(basics.spots.iter().any(|s| matches!(&s.act, Act::Slide(Slide::Bar(id, Some(k))) if *id == size && k == &second)));
    }
    let change = |st: &mut State, out: &Out, label: &str| {
        let spot = out.spots.iter().find(|s| s.label == label).unwrap();
        let Act::Set(change) = &spot.act else { panic!("no change for {label}") };
        change(&mut st.cfg);
        st.cfg.repair();
    };
    change(&mut st, &basics, tr("Top"));
    change(&mut st, &basics, tr("Bar background"));
    let controls = render(&st, ctx, What::Settings(Page::Quick), true)?;
    change(&mut st, &controls, tr("Network"));
    change(&mut st, &controls, tr("Volume"));
    let actions = render(&st, ctx, What::Settings(Page::QuickActions), true)?;
    change(&mut st, &actions, tr("Move down"));
    change(&mut st, &actions, tr("Do not disturb"));
    let style = st.cfg.bar.edit(Some(&second));
    style.quick.width = 368.;
    style.app_width = 140.;
    assert_eq!(style.quick.order[0], QuickTile::Focus);
    assert!(!style.shows(BarPart::Background));
    assert_eq!(style.edge, Edge::Top);
    assert_eq!(st.bar_on(1), &original);
    // Windows can change both enumeration order and HMONITOR on reconnect.
    st.displays.reverse();
    st.displays[0].monitor.id = 42;
    let other = Ctx { monitor: 42, ..ctx };
    let quick = What::Quick(Quick::Main);
    assert_eq!(views::size(&st, &gfx.shared, other, &quick).0, 368.);
    assert_eq!(crate::overlay::grows_from(&st, 42, &quick), None);
    let menu = render(&st, other, quick.clone(), false)?;
    assert!(menu.spots.iter().any(|s| matches!(s.act, Act::CustomizeQuick)));
    assert!(menu.spots.iter().any(|s| matches!(s.act, Act::ColorPicker)));
    assert!(!menu.spots.iter().any(|s| matches!(s.act, Act::Wifi(_) | Act::Mute | Act::Slide(Slide::Volume)) || s.label == tr("Do not disturb")));
    let first = render(&st, ctx, quick.clone(), false)?;
    assert!(first.spots.iter().any(|s| matches!(s.act, Act::Mute)));
    assert!(first.spots.iter().any(|s| s.label == tr("Do not disturb")));
    let q = &mut st.cfg.bar.edit(Some(&second)).quick;
    q.hidden = QuickTile::ALL.to_vec();
    q.bluetooth = false;
    q.brightness = false;
    q.tray = false;
    let menu = render(&st, other, quick, false)?;
    assert!(menu.spots.iter().any(|s| matches!(s.act, Act::CustomizeQuick)));
    assert!(!menu.spots.iter().any(|s| matches!(s.act, Act::MoreQuick | Act::Bluetooth(_))));
    change(&mut st, &controls, tr("Restore defaults"));
    let q = &st.bar_on(42).quick;
    assert!(q.network && q.volume && q.tray);
    assert_eq!(q.order[0], QuickTile::Focus);
    assert_eq!(q.hidden, QuickTile::ALL);
    let controls = render(&st, other, What::Settings(Page::Quick), true)?;
    change(&mut st, &controls, tr("Volume"));
    change(&mut st, &actions, tr("Restore defaults"));
    let q = &st.bar_on(42).quick;
    assert!(q.hidden.is_empty() && !q.volume);
    assert_eq!(q.order, QuickTile::ALL);
    let reset = controls.spots.iter().find(|s| s.label == tr("Use shared settings")).unwrap();
    let Act::Open(What::Menu(Menu::ResetDisplay(key, number))) = &reset.act else { panic!("reset must ask first") };
    assert_eq!(key, &second);
    let dialog = render(&st, other, What::Menu(Menu::ResetDisplay(key.clone(), *number)), false)?;
    assert_eq!(dialog.spots[0].label, tr("Cancel"));
    assert!(st.cfg.bar.displays.contains_key(&second));
    change(&mut st, &dialog, tr("Use shared settings"));
    assert_eq!(st.bar_on(42), &original);
    assert!(st.cfg.bar.displays.is_empty());
    Ok(())
}

#[test]
fn custom_bar_settings_preserve_apps_and_remove_empty_targets() -> Result<()> {
    use smooth_core::config::BarPart;
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let gfx = Gfx::new()?;
    let mut st = demo(true, None, None);
    let mut ctx = Ctx { apps: 0, monitor: 1, w: 1920., h: 1080. };
    let before = st.cfg.clone();
    assert_eq!(st.tasks_on(1), st.tasks);
    for on in [false, true] {
        let mut out = Out::default();
        gfx.offscreen(620, 960, 1., |p| {
            let mut ui = Ui::new(p, &st, ctx);
            views::settings::body(&mut ui, Page::Bar);
            out = ui.out;
        })?;
        let toggle = out.spots.iter().find(|s| s.label == tr("Icons only")).unwrap();
        assert_eq!(toggle.role, Role::Toggle(on));
        let Act::Set(change) = &toggle.act else { panic!() };
        change(&mut st.cfg);
        st.cfg.repair();
        if !on {
            let row = layout::islands(&st, &gfx.shared, &mut ctx, None);
            assert_eq!(row.len(), 1);
            let (i, r) = row[0];
            assert_eq!(i, Island::Apps);
            assert_eq!(r.w, views::bar::size(&st, &gfx.shared, ctx, i).0);
            let mut icons = Out::default();
            gfx.offscreen(r.w as u32, r.h as u32, 1., |p| icons = view(p, &st, ctx, &What::Island(i), p.area()))?;
            assert_eq!(icons.spots.len(), st.tasks.len());
            assert_eq!(icons.sprites.len(), st.tasks.len());
            assert!(icons.spots.iter().all(|s| matches!(s.act, Act::App(_)) && s.tip.is_none() && s.glow.is_none()));
        }
    }
    assert_eq!(st.cfg, before);
    st.cfg.bar.hidden_parts = BarPart::ALL.to_vec();
    st.cfg.bar.music_star = false;
    st.cfg.bar.show_track = false;
    st.code = None;
    for i in [Island::Status, Island::Apps, Island::Pill, Island::Memory, Island::Cpu, Island::Disk, Island::Network, Island::Github, Island::ScreenTime] {
        assert_eq!(views::bar::size(&st, &gfx.shared, ctx, i).0, 0., "{i:?}");
    }
    st.cfg.bar.hidden_parts.retain(|p| *p != BarPart::Clock);
    let (w, h) = views::bar::size(&st, &gfx.shared, ctx, Island::Status);
    let mut clock = Out::default();
    gfx.offscreen(w as u32, h as u32, 1., |p| clock = view(p, &st, ctx, &What::Island(Island::Status), p.area()))?;
    assert_eq!(clock.spots.len(), 1);
    assert!(matches!(clock.spots[0].act, Act::Toggle(What::Home(Island::Status))));
    Ok(())
}

#[test]
fn status_shortcuts_follow_visible_icons_and_handle_missing_hardware() -> Result<()> {
    use smooth_core::config::BarPart;
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let gfx = Gfx::new()?;
    let mut st = sample(true, None, None);
    let ctx = Ctx { apps: 0, monitor: 1, w: 800., h: 360. };
    st.cfg.bar.quick.width = 368.;
    for (network, volume) in [(true, true), (true, false), (false, true), (false, false)] {
        st.cfg.bar.hidden_parts = BarPart::ALL.iter().copied().filter(|p| !matches!(p, BarPart::Clock) && !(network && *p == BarPart::Network || volume && *p == BarPart::Volume)).collect();
        let what = What::Island(Island::Status);
        let (w, h) = views::size(&st, &gfx.shared, ctx, &what);
        gfx.offscreen(w.ceil() as u32, h.ceil() as u32, 1., |p| {
            let out = view(p, &st, ctx, &what, p.area());
            assert_eq!(out.spots.len(), 1 + usize::from(network) + usize::from(volume));
            assert!(out.spots.windows(2).all(|s| s[0].r.right() <= s[1].r.x));
            for (page, visible) in [(Quick::Connections, network), (Quick::Sound, volume)] {
                let hit = out.spots.iter().find(|s| matches!(s.alt, Act::Open(What::Quick(q)) if q == page));
                assert_eq!(hit.is_some(), visible);
                if let Some(s) = hit {
                    assert!(matches!(s.act, Act::Toggle(What::Quick(Quick::Main))));
                    assert!(s.r.w >= 24. && s.tip.is_some());
                }
            }
        })?;
    }
    st.sound = Default::default();
    st.net = os::net::Net { alert_epoch: 0, name: "Wired network".into(), online: true, ..Default::default() };
    for q in [Quick::Sound, Quick::Connections] {
        let what = What::Quick(q);
        let (w, h) = views::size(&st, &gfx.shared, ctx, &what);
        assert!(h <= ctx.h);
        gfx.offscreen(w.ceil() as u32, h.ceil() as u32, 1., |p| {
            let mut ui = Ui::new(p, &st, ctx);
            views::draw(&mut ui, &what);
            let (r, height) = ui.out.body.unwrap();
            let mut spots = ui.out.spots;
            p.inner(rect(0., 0., r.w, height), |p| {
                let mut ui = Ui::new(p, &st, ctx);
                views::body(&mut ui, &what);
                assert!(ui.out.spots.iter().all(|s| s.r.bottom() <= height && s.r.right() <= r.w));
                spots.extend(ui.out.spots);
            });
            let link = |url| spots.iter().any(|s| matches!(&s.act, Act::Url(u) if u == url));
            assert!(!spots.iter().any(|s| matches!(s.act, Act::Wifi(_) | Act::Bluetooth(_) | Act::Output(_) | Act::Slide(Slide::App(_)))));
            if q == Quick::Sound {
                assert!(link("ms-settings:sound"));
            } else {
                assert!(link("ms-settings:network") && link("ms-settings:bluetooth"));
            }
        })?;
    }
    Ok(())
}

#[test]
fn status_shows_keyboard_language_beside_the_clock() -> Result<()> {
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let gfx = Gfx::new()?;
    let ctx = Ctx { apps: 0, monitor: 1, w: 1280.0, h: 800.0 };
    let mut st = demo(true, None, None);
    let mut clock_x = None;
    for language in ["RU", "EN", "FIL"] {
        st.input_language = language.into();
        let what = What::Island(Island::Status);
        let (w, h) = views::size(&st, &gfx.shared, ctx, &what);
        let mut out = Out::default();
        gfx.offscreen(w.ceil() as u32, h.ceil() as u32, 1.0, |p| out = view(p, &st, ctx, &what, rect(0.0, 0.0, w, h)))?;
        let home = out.spots.iter().find(|s| s.label == tr("Today")).unwrap();
        assert!(home.tip.is_some());
        let Act::Toggle(panel) = &home.act else { panic!("clock must toggle its panel") };
        assert_eq!(crate::overlay::grows_from(&st, ctx.monitor, panel), Some(Island::Status), "clicking the clock expanded a different capsule");
        assert!(home.detail.contains(language), "Missing {language} in {}", home.detail);
        assert_eq!(*clock_x.get_or_insert(home.r.x), home.r.x);
    }
    Ok(())
}

#[test]
fn liquid_preview_bends_the_picture_at_the_selected_edge() -> Result<()> {
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let gfx = Gfx::new()?;
    let mut st = demo(true, None, None);
    st.look.animations = false;
    let mut pixels = vec![0_u8; 480 * 200 * 4];
    for (i, p) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        // A stripe just inside the first miniature, well clear of the sampled edge.
        let red = if (21..29).contains(&(i % 480)) { 248 } else { 6 };
        p.copy_from_slice(&[6, 6, red, 255]);
    }
    assert!(st.preview_art.set(Some(Bitmap::new(480, 200, pixels))).is_ok());
    let ctx = Ctx { apps: 5, monitor: 1, w: 1280., h: 720. };
    for (edge, y) in [(smooth_core::config::Edge::Top, 27), (smooth_core::config::Edge::Bottom, 173)] {
        st.cfg.bar.edge = edge;
        let mut sample = |strength| -> Result<i32> {
            st.cfg.look.refraction = strength;
            let image = gfx.offscreen(480, 200, 1., |p| {
                let area = p.area();
                views::appearance::desktop(&Ui::new(p, &st, ctx), area);
            })?;
            let i = (480 * y + 13) * 4;
            Ok(image[i + 2] as i32 - image[i + 1] as i32)
        };
        let (flat, bent) = (sample(0.)?, sample(0.85)?);
        eprintln!("preview at {edge:?}: red-green {flat} -> {bent}");
        assert!(bent - flat > 45, "preview at {edge:?}: red-green {flat} -> {bent}");
    }
    Ok(())
}

#[test]
fn liquid_controls_keep_tint_and_refraction_in_view() -> Result<()> {
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let gfx = Gfx::new()?;
    let mut st = demo(true, None, None);
    st.cfg.look.tint = 0.82;
    st.cfg.look.refraction = 0.43;
    let look = What::Settings(Page::Look);
    for (width, height, scale) in [(1280., 720., 1.), (1366., 768., 1.25), (1920., 1080., 1.5), (2560., 1440., 2.), (520., 720., 1.), (440., 720., 1.)] {
        let ctx = Ctx { apps: 4, monitor: 1, w: width / scale, h: height / scale };
        let (w, h) = views::size(&st, &gfx.shared, ctx, &look);
        let mut output = Out::default();
        let mut visible = Rect::default();
        gfx.offscreen((w * scale) as u32, (h * scale) as u32, scale, |p| {
            let mut ui = Ui::new(p, &st, ctx);
            views::draw(&mut ui, &look);
            let (area, total) = ui.out.body.unwrap();
            visible = area;
            p.inner(rect(0., 0., area.w, total), |p| {
                let mut ui = Ui::new(p, &st, ctx);
                views::body(&mut ui, &look);
                output = ui.out;
            });
        })?;
        let mut sliders = output.spots.iter().filter(|s| matches!(s.act, Act::Slide(Slide::Tint | Slide::Refraction)));
        let first = sliders.next().unwrap();
        let second = sliders.next().unwrap();
        assert!(matches!(first.act, Act::Slide(Slide::Tint)) && matches!(second.act, Act::Slide(Slide::Refraction)));
        assert!(sliders.next().is_none());
        for s in [first, second] {
            assert!(s.r.x >= 0. && s.r.right() <= visible.w && s.r.bottom() <= visible.h, "slider below preview at {width}x{height}: {:?}, viewport {:?}", s.r, visible);
            let expected = if matches!(s.act, Act::Slide(Slide::Tint)) { 0.8 } else { 0.43 };
            assert!(s.role == Role::Slider && (s.value - expected).abs() < 0.001 && s.r.w > 120.);
        }
        if width == 440. {
            assert!(first.r.bottom() <= second.r.y, "stack controls on a narrow panel");
        } else {
            assert!(first.r.bottom() <= second.r.y || first.r.right() <= second.r.x);
        }
    }
    Ok(())
}

#[test]
fn liquid_quick_levels_have_a_readable_fill_and_preserve_the_hit_target() -> Result<()> {
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let gfx = Gfx::new()?;
    let ctx = Ctx { apps: 1, monitor: 1, w: 1280., h: 720. };
    for dark in [true, false] {
        let st = demo(dark, None, None);
        for slide in [Slide::Volume, Slide::Brightness(1)] {
            for level in [0., 0.25, 0.75, 1.] {
                let image = gfx.offscreen(260, 52, 1., |p| {
                    let area = p.area();
                    p.fill(area, 0., rgb(if dark { 0x393846 } else { 0xdcdbe4 }));
                    let mut ui = Ui::new(p, &st, ctx);
                    ui.slider(area, level, "Level", slide.clone());
                    let s = &ui.out.spots[0];
                    assert!(matches!(&s.act, Act::Slide(target) if target == &slide));
                    assert!(s.r == area && s.role == Role::Slider && s.value == level);
                })?;
                let sample = |x: usize, y: usize| {
                    let i = 4 * (260 * y + x);
                    rgb(u32::from_le_bytes(image[i..i + 4].try_into().unwrap()))
                };
                // Away from the thumb the level should still be distinguishable
                // at both sides of the rail, even with no colour perception.
                if level == 0.25 || level == 0.75 {
                    for y in [19, 26, 33] {
                        let contrast = sample(32, y).contrast(sample(228, y));
                        assert!(contrast >= 2., "indistinct liquid level at y={y}: {contrast}");
                    }
                }
            }
        }
    }
    Ok(())
}

#[test]
fn appearance_materials_sliders_and_quick_actions_work_at_both_scales() -> Result<()> {
    use smooth_core::config::{Glass, Theme};
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let gfx = Gfx::new()?;
    for (width, height, scale) in [(1280.0, 720.0, 1.0), (1920.0, 1080.0, 1.5)] {
        let ctx = Ctx { apps: 5, monitor: 1, w: width, h: height };
        let mut st = demo(true, None, None);
        let [sheet, _, quick] = layout::appearance_windows(&st, ctx).unwrap();
        let draw = |st: &State, w: What, r: Rect, body: bool| -> Result<Out> {
            let mut out = Out::default();
            gfx.offscreen((r.w * scale).ceil() as u32, (r.h * scale).ceil() as u32, scale, |p| {
                let mut ui = Ui::new(p, st, ctx);
                if body {
                    views::body(&mut ui, &w);
                } else {
                    views::draw(&mut ui, &w);
                }
                out = ui.out;
            })?;
            Ok(out)
        };
        let look = What::Settings(Page::Look);
        let header = draw(&st, look.clone(), sheet, false)?;
        assert!(header.spots.iter().any(|s| matches!(s.act, Act::SideBySide)));
        assert!(header.spots.iter().any(|s| matches!(s.act, Act::Open(What::Settings(Page::Motion)))));
        let (body, total) = header.body.unwrap();
        let content = rect(0., 0., body.w, total);
        let choices = draw(&st, look.clone(), content, true)?;
        let motion = What::Settings(Page::Motion);
        let animation_options = draw(&st, motion.clone(), content, true)?;
        let animation = animation_options.spots.iter().find(|s| s.label == tr("Interface animations")).expect("missing animation switch");
        assert_eq!(animation.role, Role::Toggle(true));
        let Act::Set(toggle) = &animation.act else { panic!("no animation action") };
        toggle(&mut st.cfg);
        assert!(draw(&st, motion.clone(), content, true)?.spots.iter().any(|s| s.label == animation.label && s.role == Role::Toggle(false)));
        toggle(&mut st.cfg);
        let rates = |out: &Out| out.spots.iter().filter(|s| s.detail == tr("Glass frame rate")).map(|s| (s.label.clone(), s.role)).collect::<Vec<_>>();
        let options = rates(&animation_options);
        assert_eq!(options.len(), 4);
        assert_eq!(options[3].1, Role::Radio(true));
        for option in animation_options.spots.iter().filter(|s| s.detail == tr("Glass frame rate")) {
            let Act::Set(change) = &option.act else { panic!("no refresh action") };
            change(&mut st.cfg);
            let selected = rates(&draw(&st, motion.clone(), content, true)?);
            assert_eq!(selected.iter().filter(|s| s.1 == Role::Radio(true)).count(), 1);
            assert!(selected.contains(&(option.label.clone(), Role::Radio(true))));
        }
        let theme = choices.spots.iter().find(|s| s.label == tr("Light")).unwrap();
        let Act::Set(change) = &theme.act else { panic!("no theme action") };
        change(&mut st.cfg);
        assert_eq!(st.cfg.look.theme, Theme::Light);
        let accent = choices.spots.iter().find(|s| s.label == "#9592ff").unwrap();
        assert!(accent.r.bottom() <= body.h);
        let Act::Set(change) = &accent.act else { panic!("no colour action") };
        change(&mut st.cfg);
        assert_eq!(st.cfg.look.accent, "#9592ff");
        assert!(choices.spots.iter().any(|s| matches!(s.act, Act::Open(What::Menu(Menu::Material)))));
        let menu = draw(&st, What::Menu(Menu::Material), rect(0., 0., 200., 150.), false)?;
        assert_eq!(menu.spots.len(), 4);
        assert_eq!(menu.spots.iter().filter(|s| s.role == Role::Radio(true)).count(), 1);
        for s in &menu.spots {
            let Act::Set(change) = &s.act else { panic!("no material action") };
            change(&mut st.cfg);
            assert_eq!(s.label, views::appearance::material_name(st.cfg.look.glass));
            let out = draw(&st, look.clone(), content, true)?;
            assert_eq!(out.spots.iter().any(|s| matches!(s.act, Act::Slide(Slide::Refraction))), st.cfg.look.glass == Glass::Liquid);
        }
        st.cfg.look.glass = Glass::Liquid;
        st.look.transparency = false;
        assert!(!draw(&st, look, content, true)?.spots.iter().any(|s| matches!(s.act, Act::Slide(Slide::Refraction))));
        st.side_by_side = true;
        let main = What::Quick(Quick::Main);
        let out = draw(&st, main.clone(), quick, false)?;
        let slider = |out: &Out| out.spots.iter().find(|s| matches!(s.act, Act::Slide(Slide::Volume))).unwrap().r;
        assert!(out.spots.iter().any(|s| matches!(s.act, Act::Mute)));
        assert!(out.spots.iter().any(|s| matches!(s.act, Act::Open(What::Quick(Quick::Sound)))));
        assert!(out.spots.iter().any(|s| matches!(s.act, Act::Open(What::Quick(Quick::Power)))));
        assert!(out.spots.iter().any(|s| matches!(s.act, Act::Focus)));
        assert!(out.spots.iter().any(|s| matches!(s.act, Act::MoreQuick)));
        assert!(out.spots.iter().all(|s| s.r.bottom() <= quick.h && s.r.right() <= quick.w));
        st.more_quick = true;
        let expanded = draw(&st, main.clone(), quick, false)?;
        let (view, total) = expanded.body.unwrap();
        assert!(total > view.h);
        let extra = draw(&st, main.clone(), rect(0., 0., view.w, total), true)?;
        assert!(extra.spots.iter().any(|s| matches!(s.act, Act::ColorPicker)));
        st.mixer = true;
        assert_eq!(slider(&out), slider(&draw(&st, main, quick, false)?));
        st.side_by_side = false;
        let bluetooth = What::Quick(Quick::Bluetooth);
        let list = draw(&st, bluetooth.clone(), rect(0., 0., 384., 96.), true)?;
        let actions: Vec<_> = list.spots.iter().filter_map(|s| if let Act::BluetoothDevice(action) = s.act { Some((action.address, action.connect)) } else { None }).collect();
        assert_eq!(actions, [(1, false), (2, true)]);
        let request = os::net::BluetoothAction { address: 2, connect: true };
        st.net.bluetooth_change = Some(os::net::BluetoothChange::Pending(request));
        let waiting = draw(&st, bluetooth.clone(), rect(0., 0., 384., 96.), true)?;
        assert!(waiting.spots.is_empty());
        st.net.bluetooth_change = Some(os::net::BluetoothChange::Failed(request));
        let retry = draw(&st, bluetooth, rect(0., 0., 384., 96.), true)?;
        assert!(retry.spots.iter().any(|s| matches!(s.act, Act::BluetoothDevice(action) if action == request)));
        let (w, h) = views::home::size(&st, ctx);
        let home = draw(&st, What::Home(Island::Status), rect(0., 0., w, h), false)?;
        let agenda = home.spots.iter().find(|s| matches!(s.act, Act::Field(Field::Agenda))).unwrap();
        assert!(agenda.r.h >= 36.0 && agenda.r.bottom() <= h);
    }
    Ok(())
}

#[test]
fn music_launcher_has_its_own_hit_target_in_the_pill_and_home() -> Result<()> {
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let gfx = Gfx::new()?;
    let ctx = Ctx { apps: 0, monitor: 1, w: 1280.0, h: 800.0 };
    let draw = |st: &State, what: What| -> Result<Out> {
        let (w, h) = views::size(st, &gfx.shared, ctx, &what);
        let mut out = Out::default();
        gfx.offscreen(w.ceil() as u32, h.ceil() as u32, 1.0, |p| out = view(p, st, ctx, &what, rect(0.0, 0.0, w, h)))?;
        Ok(out)
    };
    let mut st = demo(true, None, None);
    st.events.clear();
    st.code = None;
    for playing in [Some(true), Some(false), None] {
        if let Some(on) = playing {
            st.track.as_mut().unwrap().playing = on;
        } else {
            st.track = None;
        }
        let pill = draw(&st, What::Island(Island::Pill))?;
        let hit = |x: f32| pill.spots.iter().rev().find(|s| s.r.contains(x, 23.0)).unwrap();
        assert_eq!(hit(22.0).label, tr("Yandex Music"));
        assert!(matches!(hit(22.0).act, Act::Open(What::Music)));
        assert!(matches!(hit(90.0).act, Act::Toggle(What::Home(Island::Pill))));
        let player = draw(&st, What::Player)?;
        assert_eq!(player.spots.iter().any(|s| matches!(s.act, Act::Media(os::media::Cmd::Press(_, os::media::Button::Play | os::media::Button::Pause)))), playing.is_some());
        if playing.is_some() {
            assert!(matches!(hit(58.0).act, Act::Toggle(What::Player)));
            assert!(player.spots.iter().any(|s| matches!(s.act, Act::Slide(Slide::Seek(_)))));
            assert!(player.spots.iter().any(|s| matches!(s.act, Act::Open(What::MediaSources))));
            assert!(player.spots.iter().any(|s| matches!(s.act, Act::Open(What::Home(Island::Pill)))));
        }
        assert!(player.spots.iter().any(|s| matches!(s.act, Act::Close)));
        let home = draw(&st, What::Home(Island::Pill))?;
        let music = draw(&st, What::Music)?;
        assert!(music.spots.iter().any(|s| matches!(s.act, Act::Close)));
        assert!(music.spots.iter().any(|s| matches!(s.act, Act::Open(What::Home(Island::Pill)))));
        assert_eq!(music.spots.iter().any(|s| matches!(s.act, Act::Media(os::media::Cmd::Press(_, os::media::Button::Play | os::media::Button::Pause)))), playing.is_some());
        assert!(music.spots.iter().all(|s| s.r.bottom() <= views::music::body(rect(0.0, 0.0, 864.0, 644.0)).y));
        assert_eq!(home.spots.iter().filter(|s| matches!(s.act, Act::Open(What::Music))).count(), 1);
        assert_eq!(home.spots.iter().any(|s| matches!(s.act, Act::Media(os::media::Cmd::Press(_, os::media::Button::Play | os::media::Button::Pause)))), playing.is_some());
    }
    let mut st = demo(true, None, None);
    st.events.clear();
    st.code = None;
    let pill = What::Island(Island::Pill);
    let width = |st: &State| views::size(st, &gfx.shared, ctx, &pill).0;
    let full = width(&st);
    st.cfg.bar.track_title = false;
    st.cfg.bar.track_cover = false;
    let compact = draw(&st, pill.clone())?;
    assert!(width(&st) < full && compact.wave.is_some() && compact.marquee.is_none());
    assert!(compact.spots.iter().any(|s| matches!(s.act, Act::Open(What::Music))));
    assert!(compact.spots.iter().any(|s| matches!(s.act, Act::Toggle(What::Player))));
    assert!(compact.spots.iter().all(|s| !s.label.contains(&st.track.as_ref().unwrap().title)));
    st.cfg.bar.show_track = false;
    let star = draw(&st, pill.clone())?;
    assert_eq!(width(&st), 44.);
    assert!(star.wave.is_none() && star.spots.iter().any(|s| matches!(s.act, Act::Open(What::Music))));
    st.cfg.bar.music_star = false;
    assert_eq!(st.pill(0), Pill::Idle);
    assert!(draw(&st, What::Home(Island::Status))?.spots.iter().any(|s| matches!(s.act, Act::Open(What::Music))));
    st.cfg.bar.show_track = true;
    assert!(draw(&st, pill)?.wave.is_some());
    for mode in ["pill-timer", "pill-toast", "pill-shot"] {
        let mut st = demo(true, None, None);
        let what = pick(&mut st, mode).unwrap().remove(0);
        let out = draw(&st, what)?;
        assert!(out.spots.iter().any(|s| matches!(s.act, Act::TimerPause | Act::NoteDismiss(_) | Act::Open(What::Shot))), "{mode}");
    }
    Ok(())
}

#[test]
#[ignore = "requires an interactive desktop and a fresh SMOOTH_HOME"]
fn interface_size_keeps_the_same_monitor_windows() -> Result<()> {
    use crate::app::{App, Run};
    use smooth_core::config::Size;

    assert!(os::util::home_override().is_some() && !os::util::data_dir().exists());
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        windows::Win32::System::Ole::OleInitialize(None)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let mut app = App::new(Run { trial: true, hands_off: true, screens: 0 })?;
    let handles = |a: &App| a.screens.iter().map(|s| (s.m.id, s.show, s.input)).collect::<Vec<_>>();
    let before = handles(&app);
    assert!(!before.is_empty());
    app.open(What::Settings(Page::General), None, None);
    for (size, icon) in [(Size::Large, 32.0), (Size::Larger, 31.0), (Size::Small, 16.0), (Size::Normal, 26.0)] {
        app.set(|cfg| cfg.general.size = size);
        assert_eq!(before, handles(&app), "resizing Layers recreated an overlay");
        app.set(|cfg| cfg.bar.icon_size = icon);
        for s in &mut app.screens {
            s.refresh(&app.st, app.motion, &app.shown, views::topic::ALL)?;
            assert_eq!(s.scale, s.m.scale * size.factor());
            assert!(s.island(Island::Pill).is_some());
        }
        assert_eq!(before, handles(&app), "resizing the app icons recreated an overlay");
        assert_eq!(app.panel(), Some(&What::Settings(Page::General)));
    }
    Ok(())
}

#[test]
#[ignore = "requires an interactive desktop and a fresh SMOOTH_HOME"]
fn player_drag_crosses_apps_keeps_grip_and_saves_the_drop() -> Result<()> {
    use crate::app::{App, Run};
    use crate::win::{Button, Ev};
    use smooth_core::config::{Edge, Island::*};
    let profile = os::util::data_dir();
    assert!(std::env::var_os("SMOOTH_HOME").is_some() && !profile.exists(), "set SMOOTH_HOME to a new test folder");
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        windows::Win32::System::Ole::OleInitialize(None)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let mut app = App::new(Run { trial: true, hands_off: true, screens: 0 })?;
    let draw = |app: &mut App| -> Result<()> {
        for screen in &mut app.screens {
            screen.refresh(&app.st, app.motion, &app.shown, views::topic::ALL)?;
        }
        Ok(())
    };
    app.st.track = demo(true, None, None).track;
    app.st.cfg.bar.order = vec![Pill, Apps, Status];
    for (edge, grip, expected) in [(Edge::Top, 22., [Apps, Pill, Status]), (Edge::Bottom, 87., [Pill, Apps, Status])] {
        let before = app.st.cfg.bar.order.clone();
        app.st.cfg.bar.edge = edge;
        draw(&mut app)?;
        let screen = &app.screens[0];
        let input = screen.input;
        let px = |x: f32| (x * screen.scale).round() as i32;
        let start = screen.island(Pill).unwrap();
        let (x, y) = (px(start.x + grip), px(start.cy()));
        let target = screen.island(Apps).unwrap().cx() + if edge == Edge::Top { 64. } else { -64. };
        let end = px(target);
        app.input(Ev::Press(input, Button::Left, x, y));
        app.input(Ev::Move(input, end, y));
        assert!(app.shown.held.is_some(), "moving a pressed player must begin a drag");
        draw(&mut app)?;
        assert_eq!(app.st.cfg.bar.order, before);
        assert_eq!(app.shown.held.as_ref().unwrap().order, expected);
        assert!((app.screens[0].island(Pill).unwrap().x + grip - target).abs() < 2.);
        for other in app.screens.iter().skip(1) {
            let r = other.island(Pill).unwrap();
            assert_eq!(r.cx() > other.island(Apps).unwrap().cx(), edge == Edge::Top);
        }
        app.input(Ev::Release(input, Button::Left, end, y));
        draw(&mut app)?;
        assert!(app.shown.held.is_none() && app.panel().is_none());
        app.save();
        assert_eq!(Config::load(&profile.join("config.toml")).bar.order, expected);
    }
    // The idle pill can also be dragged. Cancellation must discard the preview.
    app.st.track = None;
    draw(&mut app)?;
    let screen = &app.screens[0];
    let input = screen.input;
    let start = screen.island(Pill).unwrap();
    let px = |x: f32| (x * screen.scale).round() as i32;
    let (x, y, end) = (px(start.x + 60.), px(start.cy()), px(screen.island(Apps).unwrap().cx() + 64.));
    for cancel_by_click in [false, true] {
        app.input(Ev::Press(input, Button::Left, x, y));
        app.input(Ev::Move(input, end, y));
        draw(&mut app)?;
        assert_eq!(app.shown.held.as_ref().unwrap().order, [Apps, Pill, Status]);
        if cancel_by_click {
            app.input(Ev::Press(input, Button::Right, end, y));
        } else {
            crate::win::capture(None);
            app.input(Ev::Lost);
        }
        assert!(app.shown.held.is_none());
        draw(&mut app)?;
        assert_eq!(app.screens[0].island(Pill), Some(start));
        assert_eq!(app.st.cfg.bar.order, [Pill, Apps, Status]);
    }
    app.input(Ev::Press(input, Button::Left, x, y));
    app.input(Ev::Move(input, x + 3, y));
    app.input(Ev::Release(input, Button::Left, x + 3, y));
    assert_eq!(app.panel(), Some(&What::Home(Island::Pill)));
    Ok(())
}

#[test]
#[ignore = "Windows composition and mouse input in a fresh profile"]
fn clock_home_opens_and_folds_at_the_clicked_capsule() -> Result<()> {
    use crate::app::{App, Run};
    use crate::overlay::{Shown, Slot};
    use crate::win::{Button, Ev};
    use smooth_core::config::{Edge, Island::*, Size};
    assert!(os::util::home_override().is_some() && !os::util::data_dir().exists());
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        windows::Win32::System::Ole::OleInitialize(None)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let mut app = App::new(Run { trial: true, hands_off: true, screens: 0 })?;
    app.shown = Shown::default();
    app.st.cfg.bar.order = vec![Apps, Pill, Status];
    app.st.track = demo(true, None, None).track;
    let draw = |app: &mut App| app.screens[0].refresh(&app.st, app.motion, &app.shown, views::topic::ALL);
    for (edge, size) in [(Edge::Bottom, Size::Normal), (Edge::Top, Size::Large)] {
        app.set(|cfg| {
            cfg.bar.edge = edge;
            cfg.general.size = size;
        });
        for (floating, hidden, bare) in [(false, false, false), (true, false, false), (false, true, false), (false, false, true)] {
            app.st.cfg.bar.floating_panels = floating;
            app.st.cfg.bar.hidden_islands = if hidden { vec![Pill] } else { vec![] };
            app.st.cfg.bar.bare_islands = if bare { vec![Status] } else { vec![] };
            draw(&mut app)?;
            let s = &app.screens[0];
            let clock = s.island(Status).unwrap();
            let input = s.input;
            let x = ((clock.right() - 24.) * s.scale).round() as i32;
            let y = (clock.cy() * s.scale).round() as i32;
            app.input(Ev::Press(input, Button::Left, x, y));
            app.input(Ev::Release(input, Button::Left, x, y));
            draw(&mut app)?;
            let slot = if floating || bare { Slot::Pop } else { Slot::Bar(Status) };
            assert_eq!(app.front(), Some((0, slot)), "focus must follow the panel opened by the clock");
            let s = &app.screens[0];
            let home = s.surface(slot).unwrap();
            assert_eq!(views::title(&app.st, &home.what), tr("Today"));
            assert_eq!(app.st.tab, Tab::Todo);
            if floating || bare {
                assert_eq!(s.island(Status), Some(clock));
                assert!(home.rect.x <= clock.cx() && clock.cx() <= home.rect.right());
            } else {
                assert!(home.rect.h > clock.h);
                assert!((home.rect.right() - clock.right()).abs() < 1.);
            }
            if !hidden {
                assert_eq!(s.surface(Slot::Bar(Pill)).unwrap().what, What::Island(Pill));
            }
            app.close(false);
            draw(&mut app)?;
            assert_eq!(app.screens[0].island(Status), Some(clock));
        }
    }
    Ok(())
}

#[test]
#[ignore = "Windows composition, simulated pressure and cancellation in a fresh profile"]
fn capsule_pressure_respects_the_click_position_and_leaves_the_row_in_place() -> Result<()> {
    use crate::app::{App, Run};
    use crate::overlay::{Shown, Slot};
    use crate::win::{Button, Ev};
    use smooth_core::config::Island::*;
    assert!(os::util::home_override().is_some() && !os::util::data_dir().exists());
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        windows::Win32::System::Ole::OleInitialize(None)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let mut app = App::new(Run { trial: true, hands_off: true, screens: 0 })?;
    app.st.cfg.bar.order = vec![Memory, Cpu, Apps, Pill, Status];
    // Both counters start hidden in a new profile, independently of their order.
    app.st.cfg.bar.set_island(Memory, true);
    app.st.cfg.bar.set_island(Cpu, true);
    app.st.cfg.look.refract_windows = false;
    app.st.look.animations = true;
    app.shown = Shown::default();
    let wall = Bitmap::new(48, 36, [70, 50, 30, 255].repeat(48 * 36));
    for enabled in [true, false] {
        app.st.cfg.look.animations = enabled;
        app.look();
        let s = &mut app.screens[0];
        s.restyle(&app.st, app.motion, false, Some(&wall))?;
        s.refresh(&app.st, app.motion, &app.shown, views::topic::ALL)?;
        s.tick(Instant::now(), &app.st, true, None);
        let r = s.island(Memory).unwrap();
        let scale = s.scale;
        let x = ((r.x + 0.26 * r.w) * scale).round() as i32;
        let y = (r.cy() * scale).round() as i32;
        let input = s.input;
        let lens = |i| app.screens[0].surface(Slot::Bar(i)).unwrap().glass.target();
        let before = [Memory, Cpu].map(lens);
        app.input(Ev::Press(input, Button::Left, x, y));
        let now = Instant::now() + Duration::from_millis(52);
        let s = &mut app.screens[0];
        s.tick(now, &app.st, true, None);
        let g = &s.surface(Slot::Bar(Memory)).unwrap().glass;
        assert!(g.refractive());
        assert_eq!(g.content.Scale()?.Y < 0.99, enabled, "no tactile response to an actual click");
        if enabled {
            assert!(g.content.CenterPoint()?.X < before[0].rect.cx());
        }
        assert_eq!(s.surface(Slot::Bar(Cpu)).unwrap().glass.content.Scale()?.Y, 1.);
        assert_eq!([Memory, Cpu].map(|i| s.surface(Slot::Bar(i)).unwrap().glass.shape(now)), before);
        crate::win::capture(None);
        app.input(Ev::Lost);
        let s = &mut app.screens[0];
        s.tick(now + Duration::from_millis(350), &app.st, true, None);
        assert_eq!(s.surface(Slot::Bar(Memory)).unwrap().glass.content.Scale()?.Y, 1.);
    }
    Ok(())
}

#[test]
#[ignore = "release performance probe, off-screen Windows compositor"]
fn bar_workload() -> Result<()> {
    use crate::overlay::{Overlay, Shown};
    use std::hint::black_box;
    fn time<T>(label: &str, count: u32, mut run: impl FnMut() -> T) -> u128 {
        let mut batches = Vec::new();
        for i in 0..22 {
            let start = Instant::now();
            for _ in 0..count {
                black_box(run());
            }
            if i >= 2 {
                batches.push(start.elapsed().as_nanos() / count as u128);
            }
        }
        batches.sort_unstable();
        eprintln!("bar-work {label} ns/op median={} p95={}", batches[10], batches[18]);
        batches[10]
    }

    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    crate::win::register()?;
    let gfx = Gfx::new()?;
    let mut st = demo(true, None, None);
    st.cfg.bar.order = Config::default().bar.order;
    st.code = None;
    let motion = smooth_motion::Motion::default();
    let wall = Bitmap::new(64, 36, [112, 90, 60, 255].repeat(64 * 36));
    let screen = os::util::Monitor { id: 1, name: "test".into(), x: -22000, y: -22000, w: 1920, h: 1080, primary: false, scale: 1. };
    let mut overlay = Overlay::new(&gfx, &st, &screen)?;
    let shown = Shown::default();
    overlay.restyle(&st, motion, false, Some(&wall))?;
    overlay.refresh(&st, motion, &shown, views::topic::ALL)?;
    let now = Instant::now() + Duration::from_secs(2);
    overlay.tick(now, &st, true, None);
    let r = overlay.island(Island::Apps).unwrap();
    let mut ctx = overlay.ctx;
    time("hit", 5000, || overlay.hit(&st, black_box(r.cx()), r.cy()));
    time("idle-tick", 2000, || overlay.tick(now, &st, true, None));
    time("unchanged-refresh", 200, || overlay.refresh(&st, motion, &shown, 0).unwrap());
    time("layout-8", 500, || layout::islands(&st, &gfx.shared, &mut ctx, None));
    st.tasks.extend((0..56).map(|i| Task { id: format!("app-{i}"), windows: vec![i], pinned: false }));
    time("layout-64", 500, || layout::islands(&st, &gfx.shared, &mut ctx, None));
    time("wrapped-hint", 200, || gfx.shared.measure(black_box("Show only app icons. Turn off to restore your layout."), 12., 400, Some(360.)));
    let mut sampler = os::stats::Sampler::default();
    let full = time("all-stats", 8, || sampler.sample());
    let bar = time("bar-stats", 8, || sampler.sample_for(os::stats::Measures { cpu: true, memory: true, disks: true, ..Default::default() }));
    time("cpu-ram", 64, || sampler.sample_for(os::stats::Measures { cpu: true, memory: true, ..Default::default() }));
    assert!(bar * 2 < full, "a warm CPU/RAM/free-space badge costs {bar} ns, budget is half of a full sample ({full} ns)");
    Ok(())
}

#[test]
#[ignore = "requires an interactive desktop for off-screen composition"]
fn two_monitor_transitions() -> Result<()> {
    use crate::overlay::{Overlay, Panel, Shown, Slot};
    use smooth_motion::Motion;
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    crate::win::register()?;
    let gfx = Gfx::new()?;
    let mut st = demo(true, None, None);
    st.cfg.bar.order = vec![Island::Memory, Island::Cpu, Island::Apps, Island::Ai, Island::Pill, Island::Status];
    st.tasks.truncate(7);
    st.events.clear();
    st.code = None;
    let motion = Motion::default();
    let frame = Bitmap::new(84, 57, [16, 48, 216, 255].repeat(84 * 57));
    let palette = vec![rgb(0x9a42ee).alpha(0.65); 28];
    let still = Rc::new(crate::music::fold::Still { image: frame.clone(), palette: palette.clone() });
    st.music_preview = Rc::downgrade(&still);
    for (w, h, scale) in [(1920, 1080, 1.0), (3840, 2160, 1.5)] {
        let monitor = os::util::Monitor { id: 1, name: "test".into(), x: -22000, y: -22000, w, h, primary: false, scale };
        let mut screen = Overlay::new(&gfx, &st, &monitor)?;
        // The fake monitor cannot be duplicated. Exercise the wallpaper
        // fallback on a real composition target, including the music morph.
        let wall = Bitmap::new(64, 36, [112, 90, 60, 255].repeat(64 * 36));
        st.cfg.look.refract_windows = true;
        screen.restyle(&st, motion, false, Some(&wall))?;
        let mut shown = Shown::default();
        screen.refresh(&st, motion, &shown, views::topic::ALL)?;
        screen.tick(Instant::now(), &st, true, None);
        assert!(screen.liquid_warning().is_some_and(|s| s.starts_with("Live capture")));
        st.cfg.look.refract_windows = false;
        screen.restyle(&st, motion, false, Some(&wall))?;
        screen.tick(Instant::now(), &st, true, None);
        assert!(screen.liquid_warning().is_none());
        let selected = st.cfg.look.clone();
        use smooth_core::config::ResourceMode::*;
        for mode in [Performance, SuperPerformance, Balanced, Quality] {
            st.cfg.general.resource_mode = mode;
            let current = st.apply_look();
            screen.restyle(&st, current, mode.opaque(), Some(&wall))?;
            screen.refresh(&st, current, &shown, views::topic::ALL)?;
            screen.tick(Instant::now(), &st, true, None);
            assert_eq!(screen.surface(Slot::Bar(Island::Pill)).unwrap().glass.refractive(), !mode.opaque());
            assert_eq!(st.cfg.look, selected);
        }
        let from = screen.island(Island::Pill).unwrap();
        let limits = screen.island(Island::Ai).unwrap();
        shown.panel = Some(Panel { what: What::Settings(Page::Look), monitor: 1, from });
        for edge in [smooth_core::config::Edge::Top, smooth_core::config::Edge::Bottom] {
            st.cfg.bar.edge = edge;
            st.side_by_side = true;
            screen.refresh(&st, motion, &shown, views::topic::ALL)?;
            let areas = layout::appearance_windows(&st, screen.ctx).unwrap();
            for (slot, expected) in [Slot::Sheet, Slot::Player, Slot::Pop].into_iter().zip(areas) {
                let surface = screen.surface(slot).unwrap();
                assert_eq!(surface.rect, expected);
                let p = surface.page.order()[0];
                let (_, button) = screen.spot(slot, p).unwrap();
                assert_eq!(screen.hit(&st, button.cx(), button.cy()), Some((slot, Some(p))));
            }
            st.side_by_side = false;
            screen.refresh(&st, motion, &shown, views::topic::VIEW)?;
            assert!(screen.surface(Slot::Player).is_none() && screen.surface(Slot::Pop).is_none());
        }
        let start = Slot::Bar(Island::Apps);
        st.cfg.look.start_icon = smooth_core::config::StartIcon::Prism;
        screen.refresh(&st, motion, &shown, views::topic::ALL)?;
        assert!(st.prism_art.get().is_some_and(Option::is_some));
        assert_eq!(screen.surface(start).unwrap().page.start_spread(), Some(false));
        screen
            .with(&st, motion, start, |cx, panel| {
                panel.page.focus(cx, &panel.what, Some(crate::surface::Place::Chrome(0)))?;
                panel.page.focus(cx, &panel.what, None)
            })
            .unwrap()?;
        shown.panel = Some(Panel { what: What::Start, monitor: 1, from });
        st.drafts.remove(&Field::Search);
        for q in ["", "calc"] {
            st.drafts.insert(Field::Search, TextBox::new(q));
            screen.refresh(&st, motion, &shown, views::topic::ALL)?;
            assert_eq!(screen.surface(start).unwrap().page.start_spread(), Some(true));
            let panel = screen.surface(Slot::Pop).unwrap().rect;
            screen.tick(Instant::now(), &st, true, Some((panel.cx() * scale, panel.y * scale)));
            assert!(screen.liquid_warning().is_none());
            assert_eq!(panel.cx(), screen.ctx.w / 2.0);
            assert!(panel.bottom() < from.y);
            assert_eq!(screen.island(Island::Pill).unwrap(), from);
            eprintln!("{w} Start {panel:?}");
        }
        // Reverse twice before the staggered springs have settled.
        let menu = shown.panel.take();
        screen.refresh(&st, motion, &shown, views::topic::VIEW)?;
        assert_eq!(screen.surface(start).unwrap().page.start_spread(), Some(false));
        shown.panel = menu;
        screen.refresh(&st, motion, &shown, views::topic::VIEW)?;
        assert_eq!(screen.surface(start).unwrap().page.start_spread(), Some(true));
        st.cfg.bar.floating_panels = true;
        shown.panel = Some(Panel { what: What::Music, monitor: 1, from });
        screen.refresh(&st, motion, &shown, views::topic::ALL)?;
        assert_eq!(screen.surface(start).unwrap().page.start_spread(), Some(false));
        let floating = screen.surface(Slot::music(&st)).unwrap();
        assert_eq!(floating.what, What::Music);
        assert!(floating.page.music_host.is_some());
        assert_eq!(floating.page.reflection.as_ref().unwrap().palette(), palette);
        assert!(floating.rect.bottom() < from.y);
        assert_eq!(screen.island(Island::Pill), Some(from));
        assert!(screen.island(Island::Memory).is_some());
        st.cfg.bar.floating_panels = false;
        screen.refresh(&st, motion, &shown, views::topic::ALL)?;
        screen.tick(Instant::now(), &st, true, None);
        let at = screen.island(Island::Pill).unwrap();
        let panel = screen.surface(Slot::Bar(Island::Pill)).unwrap();
        let light = panel.page.reflection.as_ref().unwrap();
        assert_eq!(light.palette(), palette, "first frame should already light the glass");
        eprintln!("{w} Music {at:?} Limits {:?} -> {:?}", limits, screen.island(Island::Ai));
        let opened = Instant::now() + motion.music_open().duration + Duration::from_millis(8);
        while Instant::now() < opened {
            screen.tick(Instant::now(), &st, true, None);
            std::thread::sleep(Duration::from_millis(16));
        }
        screen.tick(Instant::now(), &st, true, None);
        assert!(screen.liquid_warning().is_none());
        let scale = screen.scale;
        let s = &mut screen.bar.iter_mut().find(|(i, _)| *i == Island::Pill).unwrap().1;
        s.stage_music(&gfx, scale, &frame)?;
        s.slide_music(scale, motion.music_slide(), views::bar::pill_height(&st, 0))?;
        std::thread::sleep(motion.music_narrow_at());
        shown.panel = None;
        let now = Instant::now();
        loop {
            screen.refresh(&st, motion, &shown, views::topic::VIEW)?;
            screen.tick(Instant::now(), &st, true, None);
            assert!(screen.liquid_warning().is_none());
            let s = screen.surface(Slot::Bar(Island::Pill)).unwrap();
            let at = s.glass.shape(Instant::now()).rect;
            if now.elapsed() < motion.music_narrow().duration / 3 {
                assert!(screen.limits_rejoining(), "limits should be animated with the shrinking pill");
            }
            if let Some(ai) = screen.island(Island::Ai) {
                let current = screen.surface(Slot::Bar(Island::Ai)).unwrap().glass.shape(Instant::now()).rect;
                assert!(current.right() <= at.x, "{current:?} and {at:?}");
                if screen.restore_at().is_none() {
                    assert!(!screen.limits_rejoining());
                    assert_eq!(limits, ai);
                    eprintln!("{w} Limits returned after {:?}, panel left={}, limits right={}", now.elapsed(), at.x, current.right());
                    break;
                }
            }
            assert!(now.elapsed() < Duration::from_millis(650));
            std::thread::sleep(s.glass.settles_at().saturating_duration_since(Instant::now()));
        }
    }
    Ok(())
}

#[test]
fn music_unfolds_diagonally_and_releases_the_mask_before_enabling_input() -> Result<()> {
    use crate::surface::{Cx, Surface};
    use smooth_compose::{parts::Lens, Backdrop, GlassStyle};
    use smooth_motion::Motion;
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let gfx = Gfx::new()?;
    let mut st = demo(true, None, None);
    let motion = Motion::default();
    let lens = Lens::new(&gfx)?;
    let ctx = Ctx { apps: 0, monitor: 1, w: 1280., h: 800. };
    let scale = 1.0;
    let style = GlassStyle::new(&gfx, Backdrop::Solid, scale, 1.)?;
    let image = Bitmap::new(8, 8, [16, 48, 216, 255].repeat(64));
    let frame = Rc::new(crate::music::fold::Still { image, palette: vec![rgb(0x9a42ee).alpha(0.65); 28] });
    st.music_preview = Rc::downgrade(&frame);
    for (anchor, y) in [(1.0, 148.), (0., 8.)] {
        let cx = Cx { gfx: &gfx, st: &st, motion, ctx, scale, lens: &lens };
        let full = rect(200., y, 864., 644.);
        let pill = rect(764., y + 598. * anchor, 300., 46.);
        let mut panel = Surface::new(&cx, &style, (1280., 800.), &What::Island(Island::Pill), pill, (0.5, anchor))?;
        panel.update(&cx, &What::Music, full, views::topic::ALL, motion.panel(), false)?;
        assert_eq!(panel.page.reflection.as_ref().unwrap().palette(), frame.palette);
        let now = Instant::now();
        let mut last = pill;
        for i in 1..=16 {
            let r = panel.glass.shape(now + motion.music_open().duration * i / 16).rect;
            assert!(r.w >= last.w && r.h >= last.h && r.w <= full.w && r.h <= full.h, "{last:?} -> {r:?}");
            let dx = (r.w - pill.w) / (full.w - pill.w);
            let dy = (r.h - pill.h) / (full.h - pill.h);
            if i == 8 {
                assert!((0.76..0.86).contains(&dy), "halfway through the reveal: {dy}");
            }
            assert!((dx - dy).abs() < 0.001, "diagonal drift: {dx} vs {dy}");
            assert!((r.right() - pill.right()).abs() < 0.01);
            assert!((r.y + r.h * anchor - (full.y + full.h * anchor)).abs() < 0.01);
            last = r;
        }
        assert_eq!(last, full);
        assert!(panel.glass.settled(now + motion.music_open().duration));
        // Once the outgoing pill is gone, retain a wake-up for removing
        // the preview slice before handing the glass to the live player.
        let end = panel.glass.settles_at();
        assert_eq!(panel.tick(end - Duration::from_millis(1)), Some(end));
        assert_eq!(panel.tick(end), None);
    }
    // The preview should fill the clipped body on the very first paint.
    let px = gfx.offscreen(864, 644, 1.0, |p| {
        view(p, &st, ctx, &What::Music, rect(0., 0., 864., 644.));
    })?;
    let center = (322 * 864 + 432) * 4;
    assert_eq!(&px[center..center + 4], &[16, 48, 216, 255]);
    drop(frame);
    assert!(st.music_preview.upgrade().is_none());
    Ok(())
}

#[test]
fn music_folds_vertically_before_changing_width_and_can_reopen() -> Result<()> {
    use crate::surface::{Cx, Surface};
    use smooth_compose::{parts::Lens, Backdrop, GlassStyle};
    use smooth_motion::Motion;
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let gfx = Gfx::new()?;
    let st = demo(true, None, None);
    let motion = Motion::default();
    let lens = Lens::new(&gfx)?;
    let ctx = Ctx { apps: 0, monitor: 1, w: 1280., h: 800. };
    for (anchor, y) in [(1.0, 148.), (0., 8.)] {
        let scale = 1.25;
        let cx = Cx { gfx: &gfx, st: &st, motion, ctx, scale, lens: &lens };
        let style = GlassStyle::new(&gfx, Backdrop::Solid, scale, 1.)?;
        let full = rect(200., y, 864., 644.);
        let mut panel = Surface::new(&cx, &style, (1600., 1000.), &What::Music, full, (0.5, anchor))?;
        let frame = Bitmap::new(16, 10, vec![255; 16 * 10 * 4]);
        panel.stage_music(&gfx, scale, &frame)?;
        panel.slide_music(scale, motion.music_slide(), views::bar::PILL_H)?;
        let lip = panel.glass.target().rect;
        assert_eq!(lip.w, full.w * scale);
        assert!((lip.h - views::bar::PILL_H * scale).abs() <= 0.5);
        assert_eq!(lip.y + lip.h * anchor, (full.y + full.h * anchor) * scale);
        panel.update(&cx, &What::Music, full, views::topic::ALL, motion.panel(), false)?;
        assert_eq!(panel.glass.target().rect.h, full.h * scale);
        assert_eq!(panel.rect, full);
    }
    Ok(())
}

#[test]
fn music_expands_in_place_and_fits_between_the_other_islands() {
    use smooth_core::config::Edge;
    let sh = Gfx::fonts().unwrap();
    let mut st = demo(true, None, None);
    assert_eq!(crate::overlay::grows_from(&st, 0, &What::Music), Some(Island::Pill));
    st.cfg.bar.order = smooth_core::config::Bar::default().order;
    for edge in [Edge::Top, Edge::Bottom] {
        st.cfg.bar.edge = edge;
        for w in [540.0, 640.0, 800.0, 1024.0, 1280.0, 1920.0] {
            let mut ctx = Ctx { apps: 0, monitor: 1, w, h: 720.0 };
            let size = views::size(&st, &sh, ctx, &What::Music);
            let row = layout::islands(&st, &sh, &mut ctx, Some((Island::Pill, size)));
            assert!(row.windows(2).all(|pair| pair[0].1.right() + layout::GAP <= pair[1].1.x), "{w} {row:?}");
            assert!(row.iter().all(|(_, r)| r.x >= 0.0 && r.right() <= w && r.y >= 0.0 && r.bottom() <= ctx.h), "{w} {row:?}");
            let panel = row.iter().find(|(i, _)| *i == Island::Pill).unwrap().1;
            let body = views::music::body(panel);
            assert!(body.x > panel.x && body.y > panel.y + 40.0 && body.right() < panel.right() && body.bottom() < panel.bottom());
        }
    }
}
#[test]
fn own_event_but_music_still_wins() {
    let mut st = demo(true, None, None);
    st.code = None;
    st.events.clear();
    st.own = vec![OwnEvent { title: "Звонок".into(), start: st.now + 900 }];
    assert_eq!(st.pill(0), Pill::Media);
    st.track = None;
    assert!(matches!(st.pill(0), Pill::Next(..)), "own event missing");
    st.own[0].start = st.day.add(1).at(0);
    st.now = st.own[0].start - 600;
    assert!(!matches!(st.pill(0), Pill::Next(..)), "untimed event shown at midnight");
}

#[test]
fn clips_actions_keep_target_and_pins() -> Result<()> {
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let gfx = Gfx::new()?;
    let ctx = Ctx { apps: 0, monitor: 1, w: 1280., h: 720. };
    let mut st = demo(true, None, None);
    st.stash = Default::default();
    for s in ["a", "b", "c"] {
        st.stash.push(StashKind::Text(s.into()), st.now, None);
    }
    st.stash.items[0].pinned = true;
    st.clips = st.stash.find("", Sort::All);
    let pinned = st.clips[0];
    for scale in [1., 1.5, 2.] {
        for selected in 0..3 {
            st.selected = selected;
            let id = st.clips[selected];
            gfx.offscreen((420. * scale) as u32, (300. * scale) as u32, scale, |p| {
                let mut ui = Ui::new(p, &st, ctx);
                views::clips::body(&mut ui);
                let mut ids = vec![];
                for s in &ui.out.spots {
                    match s.act {
                        Act::StashCopy(x) | Act::StashPin(x) | Act::StashDelete(x) => {
                            ids.push(x);
                            let hit = ui.out.spots.iter().rev().find(|q| q.r.contains(s.r.cx(), s.r.cy())).unwrap();
                            assert!(std::ptr::eq(s, hit));
                        }
                        _ => {}
                    }
                }
                assert_eq!(ids, [id; 3]);
                assert_eq!(ui.out.spots.iter().filter(|s| matches!(s.act, Act::Paste(_))).count(), 3);
            })?;
        }
    }
    st.stash.clear();
    assert_eq!(st.stash.find("", Sort::All), [pinned]);
    Ok(())
}

#[test]
fn switcher_last_row_and_minimized() -> Result<()> {
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let gfx = Gfx::new()?;
    let ctx = Ctx { apps: 5, monitor: 1, w: 1920., h: 1080. };
    let mut st = demo(true, None, None);
    st.wins.clear();
    st.switch.clear();
    for hwnd in 1..=5 {
        st.wins.push(os::wins::Win { hwnd, title: "App".into(), aumid: String::new(), exe: String::new(), pid: 0, minimized: hwnd == 5, monitor: 1 });
        st.switch.push(hwnd);
    }
    let (w, h) = views::switcher::size(&st, ctx);
    gfx.offscreen(w.ceil() as u32, h.ceil() as u32, 1., |p| {
        p.inner(rect(0., 0., w, h), |p| {
            let mut ui = Ui::new(p, &st, ctx);
            views::switcher::draw(&mut ui);
            assert_eq!(ui.out.thumbs.len(), 5);
            let x = ui.out.thumbs[3].1.cx() + ui.out.thumbs[4].1.cx();
            assert!((x - w).abs() < 0.1);
        })
    })?;
    Ok(())
}

#[test]
fn no_bulk_clear_when_filtered() -> Result<()> {
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let gfx = Gfx::new()?;
    let ctx = Ctx { apps: 0, monitor: 1, w: 1280., h: 720. };
    let mut st = demo(true, None, None);
    st.stash = Default::default();
    for s in ["First", "Second"] {
        st.stash.push(StashKind::Text(s.into()), st.now, None);
    }
    st.stash.push(StashKind::Files(vec!["fixture.txt".into()]), st.now, None);
    for (sort, query, pinned_only, expected) in [(Sort::All, "", false, true), (Sort::All, "First", false, false), (Sort::Texts, "", false, false), (Sort::All, "", true, false)] {
        for entry in &mut st.stash.items {
            entry.pinned = pinned_only;
        }
        st.drafts.insert(Field::Clips, TextBox::new(query));
        st.sort = sort;
        st.clips = st.stash.find(query, sort);
        st.selected = 0;
        gfx.offscreen(800, 600, 1., |p| {
            let mut ui = Ui::new(p, &st, ctx);
            views::clips::draw(&mut ui);
            assert_eq!(ui.out.spots.iter().any(|s| matches!(s.act, Act::Open(What::Menu(Menu::Clear(Tab::Stash, _))))), expected, "rows visible {} / {}", st.clips.len(), st.stash.items.len());
        })?;
    }
    Ok(())
}

#[test]
#[ignore = "release offscreen timings, run alone"]
fn mod_center_frames() -> Result<()> {
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let gfx = Gfx::new()?;
    let ctx = Ctx { apps: 0, monitor: 1, w: 1280., h: 800. };
    smooth_core::i18n::set_language(smooth_core::config::Lang::Ru);
    for total in [4, 24, 96] {
        let mut st = sample(true, None, None);
        let (mut packages, errors) = crate::mods::package::discover(&std::path::PathBuf::from(std::env::var("SMOOTH_TEST_MODS").unwrap()));
        assert!(errors.is_empty() && packages.len() == 4);
        for n in 4..total {
            let mut p = crate::mods::package::Package::load(&crate::mods::examples().join("counter")).unwrap();
            p.spec.id = format!("sample-{n}");
            p.spec.name = format!("Мод {n}");
            packages.push(p);
        }
        st.mods = crate::mods::Registry::from_packages(&mut st.cfg, packages, errors);
        for (page, query, offset) in [(Page::Mods, "", 0.), (Page::Mods, "Яндекс", 0.), (Page::Mods, "", 240.), (Page::ModGallery, "", 0.)] {
            st.drafts.insert(Field::Settings, TextBox::new(query));
            let mut times = vec![];
            for _ in 0..34 {
                let t = std::time::Instant::now();
                gfx.offscreen(1000, 750, 1.25, |p| {
                    let mut ui = Ui::new(p, &st, ctx);
                    views::settings::draw(&mut ui, page);
                    let (area, total) = ui.out.body.unwrap();
                    p.inner(rect(0., -offset, area.w, total), |p| {
                        let mut ui = Ui::new(p, &st, ctx);
                        views::settings::body(&mut ui, page);
                        assert!(!ui.out.spots.is_empty());
                    });
                })?;
                times.push(t.elapsed().as_secs_f64() * 1000.);
            }
            times.drain(0..4);
            times.sort_by(f64::total_cmp);
            println!("FRAME {total} {page:?} {query:?} {offset} {:.3} {:.3}", (times[14] + times[15]) / 2., times[28]);
        }
    }
    Ok(())
}
