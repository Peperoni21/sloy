//! A virtual display, driven by frame numbers. No overlay, input hooks or shell jobs.
use super::{pick, sample, shadow, tint, view_at, FrameView};
use crate::mods::{package::Package, Registry, View};
use crate::state::*;
use crate::ui::Ctx;
use crate::{layout, overlay, views};
use serde::Deserialize;
use serde_json::Value;
use smooth_compose::{Bitmap, Gfx, Painter, Shape};
use smooth_core::color::{accent, Color};
use smooth_core::config::{Bar, BarPart, Edge, General, Glass, Island, Look};
use smooth_core::mods::{Manifest, Panel, Placement};
use smooth_core::{rect, tasks, Rect};
use smooth_motion::Motion;
use smooth_platform as os;
use smooth_platform::image::Pixels;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, BufRead};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use windows::core::{Error, Result};
use windows::Win32::Foundation::E_INVALIDARG;

fn invalid(message: impl AsRef<str>) -> Error {
    Error::new(E_INVALIDARG, message)
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Scene {
    mod_preview: Option<ModPreview>,
    width: u32,
    height: u32,
    scale: f32,
    general: General,
    look: Look,
    appearance_preset: Option<smooth_core::appearance::AppearancePreset>,
    bar: Bar,
    order: Option<Vec<String>>,
    apps: Option<Vec<App>>,
    widgets: Vec<Widget>,
    tray: Vec<TrayIcon>,
    panel: String,
    selected: Option<usize>,
    insert_before: Option<String>,
    drag_hover: Option<String>,
    pointer: Option<[f32; 2]>,
    scroll: f32,
    transparent: bool,
    wallpaper: Option<String>,
    cover: Option<String>,
    media_sources: Option<Vec<Source>>,
    selected_source: Option<u64>,
    microphone: Option<Microphone>,
    bluetooth_devices: Option<Vec<Device>>,
    bluetooth: Option<bool>,
    shortcut_conflict: bool,
    track: Option<Track>,
    pill: String,
    clock: Option<String>,
    cpu: Option<f32>,
    volume: Option<f32>,
    battery: Option<u8>,
    temperature: Option<f32>,
}

impl Default for Scene {
    fn default() -> Self {
        Self {
            mod_preview: None,
            width: 1920,
            height: 1080,
            scale: 1.0,
            general: General::default(),
            look: Look::default(),
            appearance_preset: None,
            bar: Bar::default(),
            order: None,
            apps: None,
            widgets: vec![],
            tray: vec![],
            panel: "bar".into(),
            selected: None,
            insert_before: None,
            drag_hover: None,
            pointer: None,
            scroll: 0.,
            transparent: false,
            wallpaper: None,
            cover: None,
            media_sources: None,
            selected_source: None,
            microphone: None,
            bluetooth_devices: None,
            bluetooth: None,
            shortcut_conflict: false,
            track: None,
            pill: "music".into(),
            clock: None,
            cpu: None,
            volume: None,
            battery: None,
            temperature: None,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct App {
    id: String,
    name: Option<String>,
    icon: Option<String>,
    exe: Option<String>,
    #[serde(default = "pinned")]
    pinned: bool,
    #[serde(default)]
    active: bool,
    #[serde(default)]
    windows: Vec<String>,
    preview: Option<String>,
}

fn pinned() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Widget {
    id: String,
    name: Option<String>,
    placement: Option<String>,
    glyph: Option<String>,
    icon: Option<String>,
    package: Option<String>,
    panel_image: Option<String>,
    #[serde(default)]
    view: View,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TrayIcon {
    name: String,
    icon: String,
    #[serde(default = "pinned")]
    pinned: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Track {
    title: String,
    #[serde(default)]
    artist: String,
    #[serde(default)]
    position: f64,
    #[serde(default)]
    duration: f64,
}

#[derive(Deserialize)]
struct Change {
    at: u32,
    #[serde(flatten)]
    fields: serde_json::Map<String, Value>,
}

/// Pointer keyframes are interpolated independently. Replacing the whole
/// desktop at each pointer sample would finish an in-flight panel instantly.
fn split_pointer(change: &mut Change) -> Result<Option<Option<[f32; 2]>>> {
    let Some(value) = change.fields.remove("pointer") else { return Ok(None) };
    let point = serde_json::from_value::<Option<[f32; 2]>>(value).map_err(|e| invalid(e.to_string()))?;
    if point.is_some_and(|[x, y]| x.abs() > 32768. || y.abs() > 32768.) {
        return Err(invalid("Invalid pointer"));
    }
    Ok(Some(point))
}

struct Assets<'a> {
    root: &'a Path,
    images: HashMap<String, Rc<Bitmap>>,
}

impl Assets<'_> {
    fn path(&self, file: &str) -> PathBuf {
        self.root.join(file)
    }

    fn image(&mut self, file: &str) -> Result<Rc<Bitmap>> {
        if let Some(b) = self.images.get(file) {
            return Ok(b.clone());
        }
        let path = self.path(file);
        let px = os::image::load(&path.to_string_lossy(), 8192).map_err(|e| invalid(format!("{}: {e}", path.display())))?;
        let image = Bitmap::new(px.w, px.h, px.bgra);
        self.images.insert(file.to_owned(), image.clone());
        Ok(image)
    }

    fn builtin(&mut self, key: &str, data: &[u8]) -> Result<Rc<Bitmap>> {
        if let Some(b) = self.images.get(key) {
            return Ok(b.clone());
        }
        let px = os::image::decode(data, 4096)?;
        let image = Bitmap::new(px.w, px.h, px.bgra);
        self.images.insert(key.to_owned(), image.clone());
        Ok(image)
    }
}

fn apps(st: &mut State, list: &[App], assets: &mut Assets, thumbs: &mut HashMap<isize, Rc<Bitmap>>) -> Result<()> {
    st.apps.clear();
    st.tasks.clear();
    st.wins.clear();
    st.owner.clear();
    st.active = 0;
    st.attention.clear();
    st.switch.clear();
    st.selected = 0;
    st.taskbar_pins.clear();
    let mut ids = HashSet::new();
    if list.iter().filter(|app| app.active).count() > 1 {
        return Err(invalid("Only one app can be active"));
    }
    let mut order = Vec::new();
    let mut windows = Vec::new();
    for app in list {
        let id = &app.id;
        if id.trim().is_empty() || !ids.insert(id) {
            return Err(invalid(format!("Invalid or duplicate app id: {id}")));
        }
        let name = app.name.as_ref().unwrap_or(id);
        let target = app.exe.as_ref().map(|f| assets.path(f).to_string_lossy().into_owned()).unwrap_or_default();
        let image = if let Some(file) = &app.icon {
            Some(assets.image(file)?)
        } else if app.exe.is_some() {
            let px = os::apps::icon(&target, 256).ok_or_else(|| invalid(format!("Cannot extract icon: {target}")))?;
            Some(Bitmap::new(px.w, px.h, px.bgra))
        } else {
            None
        };
        if let Some(image) = image {
            st.icons.borrow_mut().insert(id.clone(), Some(image));
        }
        st.apps.push(os::apps::App { id: id.clone(), name: name.clone(), target, ..Default::default() });
        order.push(id.clone());
        if app.pinned {
            st.taskbar_pins.push(id.clone());
        }
        let mut titles = app.windows.clone();
        if titles.is_empty() && app.active {
            titles.push(name.clone());
        }
        for title in titles {
            let hwnd = st.wins.len() as isize + 1;
            if app.active && st.active == 0 {
                st.active = hwnd;
            }
            st.wins.push(os::wins::Win { hwnd, title, aumid: id.clone(), exe: String::new(), pid: 0, minimized: false, monitor: 1 });
            st.owner.insert(hwnd, id.clone());
            st.switch.push(hwnd);
            windows.push((hwnd, id.clone()));
            if let Some(file) = &app.preview {
                thumbs.insert(hwnd, assets.image(file)?);
            }
        }
    }
    st.tasks = tasks::arrange(&mut order, &st.taskbar_pins, &windows, &st.cfg.bar.hidden_apps);
    Ok(())
}

fn tray(st: &mut State, list: &[TrayIcon], assets: &mut Assets) -> Result<()> {
    for (i, item) in list.iter().enumerate() {
        let image = assets.image(&item.icon)?;
        let mut icon = os::tray::Icon::default();
        icon.tip = item.name.clone();
        icon.pin_key = format!("tray:{i}");
        icon.image = Some(Arc::new(Pixels { w: image.w, h: image.h, bgra: image.bgra.clone() }));
        st.icons.borrow_mut().insert(icon.pin_key.clone(), Some(image));
        if item.pinned {
            st.cfg.bar.toggle_tray_pin(&icon.pin_key);
        }
        st.tray.push(icon);
    }
    Ok(())
}

fn widgets(st: &mut State, list: &[Widget], assets: &mut Assets) -> Result<()> {
    if list.is_empty() {
        return Ok(());
    }
    let mut packages = Vec::new();
    let mut ids = HashSet::new();
    for widget in list {
        let id = &widget.id;
        if !ids.insert(id) || crate::mods::package::is_player(id) {
            return Err(invalid(format!("Invalid or duplicate widget id: {id}")));
        }
        let package = if let Some(dir) = &widget.package {
            let package = Package::load(&assets.path(dir)).map_err(invalid)?;
            if package.spec.id != *id {
                return Err(invalid(format!("Package ID does not match {id}")));
            }
            package
        } else {
            let spec = serde_json::json!({
                "api": 1, "id": id, "version": "1", "name": widget.name.as_ref().unwrap_or(id),
                "placement": widget.placement.as_deref().unwrap_or("right"),
                "icon": widget.glyph.as_deref().unwrap_or("")
            });
            let spec: Manifest = serde_json::from_value(spec).map_err(|e| invalid(e.to_string()))?;
            let spec = spec.validate(id).map_err(invalid)?;
            Package { spec, root: PathBuf::new(), script: String::new(), html: None, digest: String::new() }
        };
        packages.push(package);
    }
    st.mods = Registry::from_packages(&mut st.cfg, packages, vec![]);
    for (entry, widget) in st.mods.items.iter_mut().zip(list) {
        entry.validate_view(&widget.view).map_err(invalid)?;
        entry.view = widget.view.clone();
        entry.preview_icon = widget.icon.as_deref().map(|f| assets.image(f)).transpose()?;
        entry.preview_panel = widget.panel_image.as_deref().map(|f| assets.image(f)).transpose()?;
        // Only the native drawing data is used. There is no JS, helper or WebView.
        entry.active = true;
        st.cfg.mods.get_mut(&widget.id).unwrap().enabled = true;
    }
    Ok(())
}

fn order(st: &mut State, names: &[String]) -> Result<()> {
    let mut row = Vec::new();
    for name in names {
        let island = if let Some(id) = name.strip_prefix("mod:") {
            let m = st.mods.find(id).filter(|m| matches!(m.package.spec.placement, Placement::Left | Placement::Right)).ok_or_else(|| invalid(format!("Unknown bar widget: {name}")))?;
            Island::Mod(m.slot)
        } else {
            serde_json::from_value(Value::String(name.clone())).map_err(|_| invalid(format!("Unknown island: {name}")))?
        };
        if row.contains(&island) {
            return Err(invalid(format!("Duplicate island: {name}")));
        }
        row.push(island);
    }
    st.cfg.bar.order = row;
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    key: u64,
    app: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    playing: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Microphone {
    name: Option<String>,
    muted: Option<bool>,
    #[serde(default)]
    in_use_by: Vec<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Device {
    key: u64,
    name: String,
    #[serde(default)]
    connected: bool,
    battery: Option<u8>,
}

fn devices(st: &mut State, scene: &Scene) -> Result<()> {
    use smooth_core::{
        media::{Selection, Target},
        microphone::MicState,
    };
    if scene.shortcut_conflict {
        st.cfg.search.palette_hotkey = true;
        st.palette_key.error = Some(1409);
    }
    if let Some(list) = &scene.media_sources {
        let mut keys = HashSet::new();
        st.players.clear();
        for p in list {
            if !keys.insert(p.key) {
                return Err(invalid("Duplicate media key"));
            }
            st.names.insert(p.app.clone(), if p.name.is_empty() { p.app.clone() } else { p.name.clone() });
            st.players.push(os::media::Player { key: p.key, app: p.app.clone(), title: p.title.clone(), playing: p.playing, can_play_pause: true, can_prev: true, can_next: true });
        }
        st.selection = scene.selected_source.map_or(Selection::Auto, Selection::Selected);
        let source = match scene.selected_source {
            Some(k) => Some(list.iter().find(|p| p.key == k).ok_or_else(|| invalid("Unknown selected_source"))?),
            None => list.first(),
        };
        if let Some(p) = source {
            st.media_target = Target(p.key, 1);
            if let Some(t) = &mut st.track {
                t.app = p.app.clone();
                t.title = if p.title.is_empty() { st.names[&p.app].clone() } else { p.title.clone() };
                t.artist = st.names[&p.app].clone();
                t.playing = p.playing;
                t.sources = list.len();
                if scene.cover.is_none() {
                    t.cover = None;
                    st.cover = None;
                }
            }
        } else {
            st.track = None;
            st.cover = None;
        }
    } else if scene.selected_source.is_some() {
        return Err(invalid("selected_source requires media_sources"));
    }
    if let Some(m) = &scene.microphone {
        st.in_use.microphone = m.in_use_by.clone();
        st.mic.state = match (&m.name, m.muted) {
            (Some(name), Some(muted)) => MicState::Ready { id: "scene".into(), generation: 1, name: name.clone(), muted },
            (None, _) => MicState::Missing,
            _ => MicState::Unavailable,
        };
    }
    if let Some(list) = &scene.bluetooth_devices {
        let mut keys = HashSet::new();
        st.net.bluetooth = Some(scene.bluetooth.unwrap_or(true));
        st.net.devices.clear();
        for d in list {
            if !keys.insert(d.key) || d.battery.is_some_and(|v| v > 100) {
                return Err(invalid("Invalid Bluetooth key or battery"));
            }
            let connected = d.connected && st.net.bluetooth == Some(true);
            st.net.devices.push(os::net::Bluetooth { name: d.name.clone(), address: Some(d.key), container: Some(d.key.into()), confirmed: true, connected, battery: d.battery.filter(|_| connected) });
        }
        st.net.devices.sort_by_key(|d| !d.connected);
    } else if let Some(on) = scene.bluetooth {
        st.net.bluetooth = Some(on);
        if !on {
            st.net.devices.clear();
        }
    }
    if scene.pill == "device-low" {
        let (d, level) =
            st.net.devices.iter().filter(|d| d.connected && d.confirmed).filter_map(|d| Some((d, d.battery?))).min_by_key(|v| v.1).ok_or_else(|| invalid("No connected device with charge"))?;
        st.device_low = Some(DeviceLow { key: d.container.unwrap(), name: d.name.clone(), level, others: 0, until: std::time::Instant::now() + Duration::from_secs(86400) });
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ModPreview {
    id: String,
    state: String,
}
impl ModPreview {
    fn apply(&self, st: &mut State) -> Result<()> {
        use crate::mods::{gallery, library};
        use smooth_core::i18n::tr;
        let o = gallery::find(&self.id).ok_or_else(|| invalid("Unknown gallery ID"))?;
        let state = self.state.as_str();
        match state {
            "available" | "conflict" | "active" | "rollback" | "update" => {}
            "permission" if o.spec.windows => {}
            "bad-zip" => {
                st.mods.notice = Some(tr("Choose a ZIP containing one mod with no extra files.").into());
                return Ok(());
            }
            _ => return Err(invalid("Invalid gallery state")),
        }
        if state != "available" {
            let mut spec = o.spec.clone();
            let mut digest = o.digest.clone();
            if state == "conflict" {
                spec.version = "local".into();
                digest = "0".repeat(64);
            }
            let pkg = Package { spec, root: PathBuf::from("mods").join(&self.id), script: String::new(), html: None, digest };
            st.mods = Registry::from_packages(&mut st.cfg, vec![pkg], vec![]);
            let m = &mut st.mods.items[0];
            m.active = state == "active";
            m.view.label = if self.id == "stopwatch" { "00:27".into() } else { o.name().into() };
            if state == "permission" {
                st.mods.confirm = Some(0)
            }
            if matches!(state, "rollback" | "update" | "active" | "permission") {
                let (mut h, c) = library::preview(o, state == "update");
                if state != "rollback" {
                    h.backup = None;
                }
                st.mods.records.insert(self.id.clone(), h);
                st.mods.candidate = c;
            }
        }
        st.mods.detail = Some(self.id.clone());
        Ok(())
    }
}
fn panel(st: &mut State, name: &str) -> Result<Option<What>> {
    if name == "media-sources" {
        return Ok(Some(What::MediaSources));
    }
    if name == "bar" {
        return Ok(None);
    }
    if let Some(id) = name.strip_prefix("widget-mod:") {
        let m = st.mods.find(id).filter(|m| m.package.spec.panel != Panel::None).ok_or_else(|| invalid(format!("Unknown panel: {name}")))?;
        return Ok(Some(What::Widget(Island::Mod(m.slot))));
    }
    if let Some(id) = name.strip_prefix("windows:") {
        if !st.owner.values().any(|owner| owner == id) {
            return Err(invalid(format!("No windows for {id}")));
        }
        return Ok(Some(What::Windows(id.into())));
    }
    if let Some(query) = name.strip_prefix("palette:") {
        st.palette = true;
        st.drafts.insert(Field::Search, smooth_core::edit::TextBox::new(query));
        st.field = Some(Field::Search);
        st.results = crate::search::results(st, query);
        st.selected = 0;
        return Ok(Some(What::Palette));
    }
    if let Some(id) = name.strip_prefix("start-folder:") {
        st.start.folder = Some(id.into());
        if st.folder().is_none() {
            return Err(invalid(format!("Unknown Start folder: {id}")));
        }
        st.drafts.remove(&Field::Search);
        return Ok(Some(What::Start));
    }
    if let Some(query) = name.strip_prefix("search:") {
        st.drafts.insert(Field::Search, smooth_core::edit::TextBox::new(query));
        st.field = Some(Field::Search);
        st.results = crate::search::results(st, query);
        return Ok(Some(What::Start));
    }
    if let Some(island) = name.strip_prefix("widget-") {
        let i: Island = serde_json::from_value(Value::String(island.into())).map_err(|_| invalid(format!("Unknown widget: {island}")))?;
        if matches!(i, Island::Pill | Island::Tray | Island::Status) {
            return Err(invalid(format!("Unknown widget: {island}")));
        }
        return Ok(Some(What::Widget(i)));
    }
    if name == "desktop" {
        st.side_by_side = true;
        return Ok(Some(What::Settings(Page::Look)));
    }
    if name == "tray" {
        return Ok(Some(What::Quick(Quick::Tray)));
    }
    if matches!(name, "carried" | "windows" | "tray-bar" | "tray-pins" | "tray-quick" | "pill-shot") || name.starts_with("pill-") {
        return Err(invalid(format!("Unknown panel: {name}")));
    }
    let list = pick(st, name).ok_or_else(|| invalid(format!("Unknown panel: {name}")))?;
    Ok(list.into_iter().next())
}

fn clock(text: &str) -> Result<i64> {
    let parse = || {
        let (h, m) = text.split_once(':')?;
        let (h, m) = (h.parse::<u8>().ok()?, m.parse::<u8>().ok()?);
        (h < 24 && m < 60).then_some(i64::from(h) * 60 + i64::from(m))
    };
    parse().ok_or_else(|| invalid("clock must be HH:MM"))
}

struct Desktop {
    st: State,
    ctx: Ctx,
    motion: Motion,
    panes: Vec<Pane>,
    thumbs: HashMap<isize, Rc<Bitmap>>,
    scene: Scene,
    first: u32,
    elapsed: f32,
    track_start: u32,
    timer_start: Option<Duration>,
}

impl Desktop {
    fn new(gfx: &Gfx, scene: Scene, assets: &mut Assets, first: u32, anchor: &mut layout::PillAnchor) -> Result<Self> {
        let scale = scene.scale * scene.general.size.factor();
        let (w, h) = (scene.width as f32 / scale, scene.height as f32 / scale);
        if !(0.5..=4.0).contains(&scene.scale) || w < 640. || h < 360. || scene.width > 8192 || scene.height > 8192 || scene.width * scene.height > 34_000_000 {
            return Err(invalid("Expected at least 640x360 logical units, at most 8192 pixels per side, scale 0.5..4"));
        }
        if scene.scroll < 0. || scene.pointer.is_some_and(|[x, y]| x.abs() > 32768. || y.abs() > 32768.) {
            return Err(invalid("Invalid scroll or pointer"));
        }
        let mut st = sample(true, None, None);
        st.cfg.general = scene.general.clone();
        st.cfg.look = scene.look.clone();
        if let Some(preset) = scene.appearance_preset {
            preset.apply_to(&mut st.cfg.look);
        }
        st.cfg.bar = scene.bar.clone();
        st.cfg.repair();
        st.cfg.look.refract_windows = false;
        st.look.language = smooth_core::config::Lang::Ru;
        st.main = 1;
        st.monitor = 1;
        st.displays.truncate(1);
        let monitor = &mut st.displays[0].monitor;
        monitor.w = scene.width as i32;
        monitor.h = scene.height as i32;
        monitor.scale = scene.scale;
        if !st.cfg.general.name.is_empty() {
            st.user = st.cfg.general.name.clone();
        }
        if let Some(text) = &scene.clock {
            st.now = st.today().at(clock(text)?);
        }
        st.wallpaper = Some(match &scene.wallpaper {
            Some(file) => assets.image(file)?,
            None => assets.builtin("builtin:dusk", include_bytes!("../../res/dusk.png"))?,
        });
        let cover = match &scene.cover {
            Some(file) => assets.image(file)?,
            None => assets.builtin("builtin:cover", include_bytes!("../../res/welcome.png"))?,
        };
        let px = Pixels { w: cover.w, h: cover.h, bgra: cover.bgra.clone() }.shrink(320, 320);
        let tint = accent(&px.rgba());
        st.cover = Some((Arc::new(px), cover, tint));
        if let Some(track) = &scene.track {
            let t = st.track.as_mut().unwrap();
            t.title = track.title.clone();
            t.artist = track.artist.clone();
            t.position = track.position;
            t.duration = track.duration;
            if t.position < 0. || t.duration < 0. || t.duration > 86400. || t.position > 86400. {
                return Err(invalid("Invalid track position or duration"));
            }
        }
        if let Some(value) = scene.cpu {
            st.stats.cpu = fraction("cpu", value)?;
            st.cpu.pop_back();
            st.cpu.push_back(value);
        }
        if let Some(value) = scene.volume {
            st.sound.volume = fraction("volume", value)?;
        }
        if let Some(value) = scene.battery {
            if value > 100 {
                return Err(invalid("battery must be 0..100"));
            }
            st.battery.as_mut().unwrap().percent = value;
        }
        if let Some(value) = scene.temperature {
            st.weather.as_mut().unwrap().temp = value;
        }
        let mut thumbs = HashMap::new();
        if let Some(list) = &scene.apps {
            apps(&mut st, list, assets, &mut thumbs)?;
        } else {
            // Some systems cannot resolve packaged app IDs outside Explorer.
            let system = Path::new(r"C:\Windows\System32");
            for (app, file) in st.apps.iter().skip(1).zip(["notepad.exe", "calc.exe", "mspaint.exe", "cmd.exe"]) {
                if let Some(px) = os::apps::icon(&system.join(file).to_string_lossy(), 256) {
                    st.icons.borrow_mut().insert(app.id.clone(), Some(Bitmap::new(px.w, px.h, px.bgra)));
                }
            }
        }
        for (id, file) in &st.cfg.bar.icons {
            let image = assets.image(file)?;
            st.icons.borrow_mut().insert(file.clone(), Some(image.clone()));
            st.icons.borrow_mut().insert(id.clone(), Some(image));
        }
        widgets(&mut st, &scene.widgets, assets)?;
        // Preview text is captured here, before the first draw.
        let motion = st.apply_look();
        if let Some(preview) = &scene.mod_preview {
            if scene.panel != "settings-modgallery" || !scene.widgets.is_empty() {
                return Err(invalid("mod_preview needs settings-modgallery without widgets"));
            }
            preview.apply(&mut st)?;
        } else if scene.panel == "settings-mods" && scene.widgets.is_empty() {
            st.mods = Registry::scan(&mut st.cfg, &crate::mods::package::directory());
            for m in &mut st.mods.items {
                m.active = st.cfg.mods[m.id()].enabled && !m.needs_grant();
            }
        }
        tray(&mut st, &scene.tray, assets)?;
        if let Some(names) = &scene.order {
            order(&mut st, names)?;
        }
        gfx.shared.set_family(&st.cfg.look.font);
        if !matches!(scene.pill.as_str(), "device-low" | "music" | "idle" | "code" | "toast" | "timer" | "volume" | "next" | "agent" | "agents") {
            return Err(invalid(format!("Unknown pill: {}", scene.pill)));
        }
        // An explicit session continues underneath a transient pill event.
        let session =
            if (scene.track.is_some() || scene.media_sources.is_some()) && matches!(scene.pill.as_str(), "device-low" | "volume" | "timer" | "code" | "toast") { st.track.take() } else { None };
        pick(&mut st, &format!("pill-{}", scene.pill));
        if session.is_some() {
            st.track = session;
        }
        let expiry = std::time::Instant::now() + Duration::from_secs(86400);
        if let Some(code) = &mut st.code {
            code.until = expiry;
        }
        if let Some(toast) = &mut st.toast {
            toast.until = expiry;
        }
        if st.volume_until.is_some() {
            st.volume_until = Some(expiry);
        }
        devices(&mut st, &scene)?;
        let panel = panel(&mut st, &scene.panel)?;
        if let Some(n) = scene.selected {
            if n >= st.results.len() {
                return Err(invalid("Selection outside search results"));
            }
            st.selected = n;
            st.reveal_result();
        }
        if let Some(id) = &scene.insert_before {
            use smooth_core::start::{Edit, StartTile};
            st.start.target = Some(Edit::Place(StartTile::App(String::new()), StartTile::App(id.clone()), false));
        }
        if let Some(id) = &scene.drag_hover {
            use crate::input::drag_hover::{Aim, Goal};
            let goal = if let Some(window) = id.strip_prefix("window:") {
                let hwnd = window.parse::<isize>().map_err(|_| invalid("Expected window number"))?;
                if !st.wins.iter().any(|w| w.hwnd == hwnd) {
                    return Err(invalid("Unknown preview"));
                }
                Goal::Window(hwnd, 0)
            } else {
                if st.app(id).is_none() {
                    return Err(invalid("Unknown app"));
                }
                Goal::App(id.clone(), vec![])
            };
            st.drag.point(Some(Aim { gesture: 1, monitor: 1, goal }), std::time::Instant::now());
        }
        let mut ctx = Ctx { apps: 0, monitor: 1, w, h };
        let panes = arrange(gfx, &st, &mut ctx, panel, anchor)?;
        let timer_start = st.timer.as_ref().map(|t| t.left());
        Ok(Self { st, ctx, motion, panes, thumbs, scene, first, elapsed: 0., track_start: first, timer_start })
    }
}

fn fraction(name: &str, value: f32) -> Result<f32> {
    if !(0.0..=1.0).contains(&value) {
        return Err(invalid(format!("{name} must be 0..1")));
    }
    Ok(value)
}

struct Pane {
    what: What,
    owner: Option<Island>,
    target: Rect,
    origin: Rect,
}

fn arrange(gfx: &Gfx, st: &State, ctx: &mut Ctx, panel: Option<What>, anchor: &mut layout::PillAnchor) -> Result<Vec<Pane>> {
    let mut rest = layout::islands(st, &gfx.shared, ctx, None);
    let bounds = layout::pill_bounds(st, *ctx);
    if let Some((_, r)) = rest.iter_mut().find(|p| p.0 == Island::Pill) {
        *r = anchor.place(st.bar_on(ctx.monitor).pill, bounds, *r);
    }
    let at = |i| rest.iter().find(|(kind, _)| *kind == i).map(|p| p.1);
    let size = panel.as_ref().map(|what| views::size(st, &gfx.shared, *ctx, what));
    let grown = panel.as_ref().and_then(|what| overlay::grows_from(st, ctx.monitor, what)).filter(|&i| at(i).is_some());
    let mut row = if let Some(i) = grown { layout::islands(st, &gfx.shared, ctx, Some((i, size.unwrap()))) } else { rest.clone() };
    if st.detached_pill(ctx.monitor) {
        if let Some((_, r)) = row.iter_mut().find(|p| p.0 == Island::Pill) {
            let from = at(Island::Pill).unwrap_or(*r);
            *r = if grown == Some(Island::Pill) { layout::pill_panel(bounds, from, size.unwrap(), false) } else { from };
        }
    }
    let target = grown.and_then(|i| row.iter().find(|p| p.0 == i).map(|p| p.1));
    let mut panes = Vec::new();
    for (i, target) in row {
        if i == Island::Pill && st.detached_pill(ctx.monitor) && !panel.as_ref().is_some_and(|w| overlay::pill_panel(st, ctx.monitor, w)) {
            use smooth_core::config::PillVisibility;
            let visible = matches!(st.pill(ctx.monitor), Pill::DeviceLow | Pill::Volume | Pill::Code | Pill::Toast | Pill::Shot)
                || match st.bar_on(ctx.monitor).pill.visibility {
                    PillVisibility::Always => true,
                    PillVisibility::Events => st.pill_active(ctx.monitor),
                    PillVisibility::Edge => false,
                };
            if !visible {
                continue;
            }
        }
        if Some(i) != grown {
            panes.push(Pane { what: What::Island(i), owner: Some(i), target, origin: target });
        }
    }
    if st.side_by_side {
        let areas = layout::appearance_windows(st, *ctx).ok_or_else(|| invalid("The desktop layout needs a larger screen or a smaller scale"))?;
        for (what, target) in [What::Settings(Page::Look), What::Player, What::Quick(Quick::Main)].into_iter().zip(areas) {
            panes.push(Pane { what, owner: None, target, origin: target });
        }
    } else if let (Some(what), Some(size)) = (panel, size) {
        let anchor = match &what {
            w if overlay::pill_panel(st, ctx.monitor, w) => Some(Island::Pill),
            What::Widget(i) => Some(*i),
            What::Weather => Some(Island::Status),
            What::Start | What::Windows(_) => Some(Island::Apps),
            _ => overlay::panel_owner(&what),
        };
        let from = anchor.and_then(at).unwrap_or_else(|| {
            let y = if st.bar_on(ctx.monitor).edge == Edge::Top { 0. } else { ctx.h };
            rect(ctx.w / 2., y, 0., 0.)
        });
        let target = target.unwrap_or_else(|| overlay::floating_rect(st, *ctx, &what, from, size, anchor == Some(Island::Apps)));
        let origin = if grown.is_some() {
            from
        } else {
            let above = if overlay::pill_panel(st, ctx.monitor, &what) { target.cy() < from.cy() } else { st.bar_on(ctx.monitor).edge == Edge::Bottom };
            let y = if above { target.bottom() - 30. } else { target.y };
            rect(target.cx() - 40., y, 80., 30.)
        };
        panes.push(Pane { what, owner: grown, target, origin });
    }
    Ok(panes)
}

fn between(from: Rect, to: Rect, k: f32) -> Rect {
    let mix = |x: f32, y: f32| x + (y - x) * k;
    rect(mix(from.x, to.x), mix(from.y, to.y), mix(from.w, to.w).max(1.0), mix(from.h, to.h).max(1.0))
}

impl Desktop {
    fn background(&self, p: &Painter) {
        if let Some(wall) = &self.st.wallpaper {
            p.image(wall, p.area(), 0., 1.);
        }
    }

    fn draw(&self, p: &mut Painter, previous: Option<&Self>, pointer: Option<(f32, f32)>) -> Result<()> {
        let st = &self.st;
        let elapsed = self.elapsed;
        let k = |spring: Option<smooth_motion::Spring>| {
            if previous.is_none() {
                return 1.;
            }
            spring.map_or(1., |s| s.sample(0., 0., 1., elapsed).0)
        };
        let travel = |from: Rect, to: Rect, opening: bool| {
            let timing = if opening { self.motion.unfold() } else { self.motion.fold() };
            timing.for_distance(Shape { rect: from, radius: 0. }.travel_to(Shape { rect: to, radius: 0. }, 1.), 400.)
        };
        let lens_progress = |timing: smooth_motion::Tween| {
            if st.pal.optics.stretch > 0. && !timing.duration.is_zero() {
                smooth_motion::liquid_spring(elapsed / timing.duration.as_secs_f32(), st.pal.optics.stretch).0
            } else {
                timing.sample(Duration::from_secs_f32(elapsed)).0
            }
        };
        if !self.scene.transparent {
            self.background(p);
        }
        let mut lens = if matches!(st.material(), Glass::Liquid | Glass::Live) { Some(p.liquid_preview(p.area(), |p| self.background(p))?) } else { None };
        if let (Some(lens), Some((x, y))) = (&mut lens, pointer) {
            lens.point_at(x, y);
        }
        let frame = FrameView { pointer, scroll: self.scene.scroll, thumbs: Some(&self.thumbs) };
        let glass = |p: &mut Painter, Shape { rect: r, radius }: Shape| -> Result<()> {
            if st.bar_on(self.ctx.monitor).shows(BarPart::Shadow) {
                shadow(p, st, r, radius);
            }
            if let Some(lens) = &lens {
                let strength = if st.material() == Glass::Liquid { st.cfg.look.refraction } else { 0. };
                p.preview_lens(lens, r, radius, &st.pal, strength)?;
            } else if st.material() == Glass::Solid {
                p.fill(r, radius, st.pal.solid);
            } else {
                if self.scene.transparent {
                    if let Some(wall) = &st.wallpaper {
                        p.opacity(1., Some((r, radius)), |p| {
                            p.image(wall, p.area(), 0., 1.);
                            Ok(())
                        })?;
                    }
                }
                tint(p, st, r, radius);
            }
            Ok(())
        };
        let closing =
            previous.into_iter().flat_map(|old| old.panes.iter().map(move |pane| (old, pane))).filter(|(_, pane)| pane.owner.is_none() && !self.panes.iter().any(|new| new.what == pane.what));
        for pane in &self.panes {
            let island = matches!(pane.what, What::Island(_));
            let old = previous.and_then(|old| old.panes.iter().find(|other| other.what == pane.what || pane.owner.is_some() && other.owner == pane.owner));
            let from = old.map_or(pane.origin, |old| old.target);
            let opening = !island && previous.is_some() && st.material() == Glass::Liquid && !self.motion.reduced && from.h < pane.target.h;
            let folding = island && old.is_some_and(|o| o.what != pane.what);
            let timing = travel(from, pane.target, !folding);
            let progress = if opening || folding && st.material() == Glass::Liquid {
                lens_progress(timing)
            } else if folding {
                k(self.motion.retreat())
            } else if island {
                k(self.motion.follow())
            } else {
                k(self.motion.panel())
            };
            let bounds = between(from, pane.target, progress);
            let mut shape = Shape { rect: bounds, radius: views::radius(&pane.what, bounds.h).min(bounds.w.min(bounds.h) / 2.) };
            if opening {
                let source = Shape { rect: from, radius: 0. };
                let pull = source.pull_to(Shape { rect: pane.target, radius: 0. }, self.motion, 1., st.pal.optics);
                let strain = smooth_motion::GlassInertia::strain(elapsed / timing.duration.as_secs_f32());
                let anchor = if overlay::in_the_middle(&pane.what) {
                    0.5
                } else if overlay::pill_panel(st, self.ctx.monitor, &pane.what) {
                    if pane.target.cy() < pane.origin.cy() {
                        1.
                    } else {
                        0.
                    }
                } else if st.bar_on(self.ctx.monitor).edge == Edge::Bottom {
                    1.
                } else {
                    0.
                };
                shape = shape.deformed(pull * strain, anchor);
            }
            let r = shape.rect;
            let fresh = previous.is_some() && old.is_none();
            let opacity = if fresh { progress.clamp(0., 1.) } else { 1. };
            let content_reveal = if opening {
                let delay = timing.content_delay().as_secs_f32();
                let t = ((elapsed - delay) / (timing.duration.as_secs_f32() - delay).max(0.001)).clamp(0., 1.);
                t * t * (3. - 2. * t)
            } else {
                1.
            };
            if opacity == 0. {
                continue;
            }
            p.opacity(opacity, None, |p| {
                if !island || pane.owner.is_some_and(|i| st.bar_background(self.ctx.monitor, i)) {
                    glass(p, shape)?;
                }
                // During an opening the page keeps its final anchor and waits
                // for the glass to reach it, instead of drifting above the
                // temporarily shortened shape.
                let content = if opening { pane.target.center(pane.target.w, pane.target.h) } else { bounds.center(pane.target.w, pane.target.h) };
                let mask = (!island || old.is_some_and(|o| o.what != pane.what)).then_some((r, shape.radius));
                let replacing = previous.zip(old).filter(|(_, o)| o.what != pane.what);
                let fade = if replacing.is_some() || fresh && !island { (progress * 2.0 - 1.0).clamp(0., 1.) * content_reveal } else { content_reveal };
                if let Some((old_desktop, old_pane)) = replacing.filter(|_| progress < 0.5) {
                    p.opacity((1. - progress * 2.).clamp(0., 1.), mask, |p| {
                        let area = r.center(old_pane.target.w, old_pane.target.h);
                        view_at(p, &old_desktop.st, old_desktop.ctx, &old_pane.what, area, &FrameView { thumbs: Some(&old_desktop.thumbs), ..Default::default() });
                        Ok(())
                    })?;
                }
                if fade == 0. {
                    return Ok(());
                }
                p.opacity(fade, mask, |p| {
                    view_at(p, st, self.ctx, &pane.what, content, &frame);
                    Ok(())
                })
            })?;
        }
        for (old, pane) in closing {
            let progress = if st.material() == Glass::Liquid { lens_progress(travel(pane.target, pane.origin, false)) } else { k(self.motion.retreat()) };
            if progress < 1. {
                let r = between(pane.target, pane.origin, progress);
                // Fade the page at its original anchor. Following the shrinking
                // glass would drag full-size text across the mask as it folds.
                let fade = (1. - elapsed / self.motion.content_out().as_secs_f32().max(0.001)).clamp(0., 1.).powi(2);
                p.opacity(1. - progress, None, |p| {
                    glass(p, Shape { rect: r, radius: views::radius(&pane.what, r.h).min(r.w.min(r.h) / 2.) })?;
                    if fade == 0. {
                        return Ok(());
                    }
                    p.opacity(fade, Some((r, views::radius(&pane.what, r.h))), |p| {
                        view_at(p, &old.st, old.ctx, &pane.what, pane.target, &FrameView { thumbs: Some(&old.thumbs), ..Default::default() });
                        Ok(())
                    })
                })?;
            }
        }
        if let Some((x, y)) = pointer {
            let arrow = [(0., 0.), (0., 19.), (5., 14.), (9., 22.), (12., 20.), (8., 13.), (15., 13.)];
            p.polygon(&arrow.map(|(dx, dy)| (x + dx + 1., y + dy + 1.)), Color::BLACK.alpha(0.65));
            p.polygon(&arrow.map(|(dx, dy)| (x + dx, y + dy)), Color::WHITE);
        }
        Ok(())
    }

    fn paint(&mut self, gfx: &Gfx, previous: Option<&Self>, frame: u32, fps: u32, pointer: Option<[f32; 2]>) -> Result<Pixels> {
        let scale = self.scene.scale * self.scene.general.size.factor();
        let (w, h) = (self.scene.width, self.scene.height);
        self.elapsed = (frame - self.first) as f32 / fps as f32;
        self.st.frame_time = Some(Duration::from_secs_f64((frame - self.track_start) as f64 / fps as f64));
        if let (Some(timer), Some(start)) = (&mut self.st.timer, self.timer_start) {
            timer.ends = std::time::Instant::now() + start.saturating_sub(Duration::from_secs_f32(self.elapsed));
        }
        let pointer = pointer.map(|[x, y]| (x / scale, y / scale));
        // A first pass discovers shell icons used by this particular view.
        loop {
            let mut result = Ok(());
            let bgra = gfx.offscreen(w, h, scale, |p| result = self.draw(p, previous, pointer))?;
            result?;
            let wanted: Vec<_> = self.st.wanted.borrow_mut().drain().collect();
            if wanted.is_empty() {
                return Ok(Pixels { w, h, bgra });
            }
            for key in wanted {
                let icon = crate::icons::load(&key).map(|px| Bitmap::new(px.w, px.h, px.bgra));
                self.st.icons.borrow_mut().insert(key, icon);
            }
        }
    }
}

fn render(gfx: &Gfx, root: &Path, dir: &Path, mut input: Value, number: &mut u32) -> Result<()> {
    let fields = input.as_object_mut().ok_or_else(|| invalid("Expected a JSON scene"))?;
    let read = |key: &str, value: Option<Value>, default: u32| -> Result<u32> { value.map_or(Ok(default), |v| serde_json::from_value(v).map_err(|_| invalid(format!("Invalid {key}")))) };
    let fps = read("fps", fields.remove("fps"), 60)?;
    let frames = read("frames", fields.remove("frames"), 1)?;
    if !(1..=240).contains(&fps) || !(1..=100_000).contains(&frames) {
        return Err(invalid("Expected fps 1..240 and frames 1..100000"));
    }
    let mut changes: Vec<Change> = serde_json::from_value(fields.remove("timeline").unwrap_or(Value::Array(vec![]))).map_err(|e| invalid(e.to_string()))?;
    let mut last = 0;
    let mut pointers = Vec::new();
    for change in &mut changes {
        if change.at <= last || change.at >= frames {
            return Err(invalid("timeline.at must increase from 1 to frames - 1"));
        }
        last = change.at;
        if let Some(point) = split_pointer(change)? {
            pointers.push((change.at, point));
        }
    }
    let mut assets = Assets { root, images: HashMap::new() };
    let mut changes = changes.into_iter().filter(|c| !c.fields.is_empty()).peekable();
    let mut anchor = layout::PillAnchor::default();
    let mut desktop = Desktop::new(gfx, serde_json::from_value(input.clone()).map_err(|e| invalid(e.to_string()))?, &mut assets, 0, &mut anchor)?;
    let mut start = (0, desktop.scene.pointer);
    let mut pointers = pointers.into_iter().peekable();
    let mut previous = None;
    for frame in 0..frames {
        if changes.peek().is_some_and(|c| c.at == frame) {
            let change = changes.next().unwrap();
            let track_changed = change.fields.contains_key("track");
            input.as_object_mut().unwrap().extend(change.fields);
            let scene: Scene = serde_json::from_value(input.clone()).map_err(|e| invalid(format!("Frame {frame}: {e}")))?;
            if (scene.width, scene.height) != (desktop.scene.width, desktop.scene.height) {
                return Err(invalid("Frame dimensions must stay constant"));
            }
            let mut next = Desktop::new(gfx, scene, &mut assets, frame, &mut anchor)?;
            if !track_changed {
                next.track_start = desktop.track_start;
            }
            if next.st.timer.is_some() {
                next.timer_start = desktop.st.timer.as_ref().map(Timer::left).or(next.timer_start);
            }
            previous = Some(std::mem::replace(&mut desktop, next));
        }
        if pointers.peek().is_some_and(|(at, _)| *at == frame) {
            start = pointers.next().unwrap();
        }
        let pointer = match (start, pointers.peek()) {
            ((from, Some([x, y])), Some((to, Some([tx, ty])))) => {
                let t = (frame - from) as f32 / (to - from) as f32;
                Some([x + (tx - x) * t, y + (ty - y) * t])
            }
            _ => start.1,
        };
        let pixels = desktop.paint(gfx, previous.as_ref(), frame, fps, pointer)?;
        let file = dir.join(format!("frame-{number:06}.png"));
        if file.exists() {
            return Err(invalid(format!("Already exists: {}", file.display())));
        }
        os::image::save_png(&file, &pixels)?;
        *number += 1;
    }
    Ok(())
}

pub fn run(args: &[String]) -> Result<()> {
    if args.len() > 2 {
        return Err(invalid("Usage: layers.exe --headless [scene.json|-] [directory]"));
    }
    let dir = Path::new(args.get(1).map_or("frames", String::as_str));
    fs::create_dir_all(dir).map_err(|e| invalid(format!("{}: {e}", dir.display())))?;
    let gfx = Gfx::new()?;
    crate::icons::SIZE.store(256, std::sync::atomic::Ordering::Relaxed);
    let mut number = 0;
    let parse = |text: &str| serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| invalid(e.to_string()));
    match args.first().map(String::as_str) {
        Some("-") => {
            for line in io::stdin().lock().lines() {
                let line = line.map_err(|e| invalid(e.to_string()))?;
                if line.trim().is_empty() {
                    continue;
                }
                render(&gfx, Path::new("."), dir, parse(&line)?, &mut number)?;
                println!("{number}");
            }
        }
        Some(file) => {
            let path = Path::new(file);
            let text = fs::read_to_string(path).map_err(|e| invalid(format!("{file}: {e}")))?;
            render(&gfx, path.parent().unwrap_or(Path::new(".")), dir, parse(&text)?, &mut number)?;
        }
        None => render(&gfx, Path::new("."), dir, serde_json::json!({}), &mut number)?,
    }
    Ok(())
}

#[test]
fn cursor_keyframes_preserve_motion_and_validate_coordinates() {
    let split = |s: &str| {
        let mut c = serde_json::from_str::<Change>(s).unwrap();
        (split_pointer(&mut c), c.fields.is_empty())
    };
    let (pointer, cursor_only) = split(r#"{"at":5,"pointer":[4,12]}"#);
    assert!(cursor_only && pointer.unwrap() == Some(Some([4., 12.])));
    let (pointer, cursor_only) = split(r#"{"at":7,"pointer":null,"panel":"quick"}"#);
    assert!(!cursor_only && pointer.unwrap() == Some(None));
    assert!(split(r#"{"at":8,"pointer":[33000,100]}"#).0.is_err());
}

#[test]
fn palette_scene_shows_two_windows() {
    let mut st = sample(true, None, None);
    let list = serde_json::from_str::<Vec<App>>(
        r#"[{"id":"editor","name":"Редактор","windows":["Проект — план","Проект — макет"]},{"id":"files","name":"Проводник","windows":["Загрузки"]},{"id":"steam","name":"Steam"}]"#,
    )
    .unwrap();
    let mut assets = Assets { root: Path::new("."), images: HashMap::new() };
    apps(&mut st, &list, &mut assets, &mut HashMap::new()).unwrap();
    assert_eq!(panel(&mut st, "palette:@проект").unwrap(), Some(What::Palette));
    assert_eq!(st.results.iter().map(|h| h.title.as_str()).collect::<Vec<_>>(), ["Проект — план", "Проект — макет"]);
    assert!(!crate::search::wants_files(&st));
}

#[test]
fn devices_scene_rejects_invalid_keys_and_charge() {
    for json in [
        r#"{"media_sources":[],"selected_source":3}"#,
        r#"{"media_sources":[{"key":1,"app":"a"},{"key":1,"app":"b"}]}"#,
        r#"{"bluetooth_devices":[{"key":2,"name":"x","battery":101}]}"#,
        r#"{"bluetooth_devices":[{"key":2,"name":"x"},{"key":2,"name":"y"}]}"#,
    ] {
        let scene: Scene = serde_json::from_str(json).unwrap();
        assert!(devices(&mut sample(true, None, None), &scene).is_err());
    }
}

#[test]
fn devices_scene_session_and_zero() {
    let scene:Scene=serde_json::from_str(r#"{"media_sources":[{"key":2,"app":"web","title":"A"},{"key":3,"app":"web","title":"B"}],"selected_source":3,"microphone":{"name":"USB","muted":true},"bluetooth_devices":[{"key":1,"name":"x","connected":true,"battery":0}],"pill":"device-low"}"#).unwrap();
    let mut st = sample(true, None, None);
    devices(&mut st, &scene).unwrap();
    assert_eq!(st.track.unwrap().title, "B");
    assert_eq!(st.device_low.unwrap().level, 0);
    assert!(!st.mic.request().unwrap().muted);
    assert_eq!(st.players.len(), 2);
}
#[test]
fn mod_gallery_scene_validation() {
    for (id, state, ok) in [("window-tools", "permission", true), ("counter", "permission", false), ("unknown", "available", false), ("counter", "running", false)] {
        let mut st = sample(true, None, None);
        assert_eq!(ModPreview { id: id.into(), state: state.into() }.apply(&mut st).is_ok(), ok);
        assert_eq!(st.mods.worker_pids().count(), 0);
    }
}
