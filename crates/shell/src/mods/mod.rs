//! Runtime registry and lifecycle. Numeric slots live only for one scan.
//! Long-lived settings and placement use the folder ID.
pub mod archive;
pub mod gallery;
pub mod js;
pub mod library;
pub mod package;
pub(crate) mod process;
#[cfg(test)]
mod tests;
#[cfg(test)]
pub(crate) fn examples() -> std::path::PathBuf {
    let staged = std::env::var_os("SMOOTH_TEST_MODS").map(std::path::PathBuf::from).and_then(|root| Some(root.parent()?.join("examples/mods")));
    staged.filter(|p| p.is_dir()).unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/mods"))
}
use crate::app::{App, Tick};
use crate::state::{State, What};
use crate::views::topic;
use package::{is_player, Package, MUSIC, SPOTIFY};
use process::Pipe;
use serde::Deserialize;
use serde_json::{json, Value};
use smooth_core::config::{Config, Island};
use smooth_core::mods::{Activation, Panel, Placement, Preference, WindowAction};
use smooth_platform::wins;
use std::collections::BTreeMap;
use std::process::Command;
use std::time::{Duration, Instant};

fn worker_exe() -> Result<std::path::PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    // The Rust test harness does not implement --mod-host.
    #[cfg(test)]
    if let Some(path) = std::env::var_os("SMOOTH_TEST_WORKER") {
        return Ok(path.into());
    }
    Ok(exe)
}

#[derive(Clone, Debug, PartialEq, Default, Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct View {
    pub label: String,
    pub title: String,
    pub body: String,
    pub progress: Option<f32>,
    pub buttons: Vec<Button>,
}
#[derive(Clone, Debug, PartialEq, Deserialize, serde::Serialize)]
pub struct Button {
    pub id: String,
    #[serde(default)]
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window: Option<WindowAction>,
}
#[derive(Clone)]
pub enum Action {
    Manage(u64, String, library::Op, bool),
    ChooseZip,
    Publish(u64, String),
    Details(u64, String),
    Back,
    Install(u64, String, String),
    Bound(u64, String, String, Box<Action>),
    Scan,
    Folder,
    Toggle(u16),
    Grant(u16, String),
    Revoke(u16),
    Cancel,
    Option(u16, String),
    Click(u16),
    Button(u16, String),
    Window(u16, String, WindowAction),
}
pub struct Entry {
    pub package: Package,
    pub slot: u16,
    pub view: View,
    /// Optional artwork supplied by the offline renderer.
    pub preview_icon: Option<std::rc::Rc<smooth_compose::Bitmap>>,
    pub preview_panel: Option<std::rc::Rc<smooth_compose::Bitmap>>,
    pub error: Option<String>,
    pub active: bool,
    js: Option<Pipe>,
    helper: Option<Pipe>,
    visible: bool,
    panel_open: bool,
    media_sent: bool,
    next: Option<Instant>,
    options: BTreeMap<String, bool>,
}
impl Entry {
    pub fn id(&self) -> &str {
        &self.package.spec.id
    }
    pub fn needs_grant(&self) -> bool {
        let spec = &self.package.spec;
        spec.helper.is_some() || spec.media || spec.windows || (spec.panel == Panel::Web && !is_player(self.id()))
    }
    pub fn option(&self, key: &str) -> bool {
        self.options.get(key).copied().unwrap_or(true)
    }
    pub fn preload(&self) -> bool {
        self.active && !is_player(self.id()) && self.options.get("preload") == Some(&true)
    }
    pub fn web_panel(&self) -> bool {
        matches!(self.package.spec.panel, Panel::Html | Panel::Web)
    }
    fn allows_window_button(&self, p: &Preference, id: &str, action: WindowAction) -> bool {
        self.active
            && self.package.spec.windows
            && self.package.spec.panel == Panel::Native
            && p.enabled
            && p.grant == self.package.digest
            && self.view.buttons.iter().any(|b| b.id == id && b.window == Some(action))
    }
    fn settings(&mut self, p: &Preference) {
        self.options = self.package.spec.settings.iter().map(|(k, s)| (k.clone(), p.options.get(k).copied().unwrap_or(s.default))).collect();
    }
    fn check_grant(&self, p: &Preference) -> Result<(), String> {
        if self.needs_grant() && p.grant != self.package.digest {
            return Err("Требуется разрешение".into());
        }
        Ok(())
    }
    fn start(&mut self, p: &Preference) -> Result<(), String> {
        self.settings(p);
        if self.package.spec.activation == Activation::Enable {
            self.wake(p)?;
        } else {
            self.check_grant(p)?;
        }
        self.active = true;
        self.error = None;
        Ok(())
    }
    fn wake(&mut self, p: &Preference) -> Result<(), String> {
        self.check_grant(p)?;
        if !is_player(self.id()) && self.js.is_none() {
            let mut pipe = Pipe::spawn(Command::new(worker_exe()?).arg("--mod-host"))?;
            pipe.send(json!(self.package.script))?;
            if self.package.spec.helper.is_some() {
                self.helper = Some(self.package.helper(&p.grant)?)
            }
            self.js = Some(pipe);
            self.emit("start", Value::Null, "")?;
        }
        Ok(())
    }
    fn stop(&mut self, err: Option<String>) {
        self.active = false;
        self.visible = false;
        self.panel_open = false;
        self.media_sent = false;
        self.next = None;
        self.js.take();
        self.helper.take();
        self.error = err;
        self.view = View::default();
    }
    pub(crate) fn emit(&mut self, kind: &str, data: Value, action: &str) -> Result<(), String> {
        if let Some(proc) = self.js.as_mut() {
            proc.send(json!({"api":1,"type":kind,"data":data,"action":action,"settings":self.options,
                "language":smooth_core::i18n::code()}))?;
        }
        Ok(())
    }
    fn poll(&mut self, visible: bool) -> Result<bool, String> {
        let now = Instant::now();
        if self.visible != visible {
            self.visible = visible;
            self.emit(if visible { "visible" } else { "hidden" }, Value::Null, "")?;
            self.next = None;
        }
        let interval = self.package.spec.interval_ms;
        if interval > 0 && visible && self.next.is_none_or(|t| t <= now) {
            if self.next.is_some() {
                self.emit("tick", Value::Null, "")?
            }
            self.next = Some(now + Duration::from_millis(interval));
        }
        if let Some(data) = self.helper.as_mut().map(Pipe::read).transpose()?.flatten() {
            if data.to_string().len() > 32768 {
                return Err("Слишком большой ответ помощника".into());
            }
            self.emit("helper", data, "")?;
        }
        let mut changed = false;
        while let Some(mut out) = self.js.as_mut().unwrap().read()? {
            let obj = out.as_object_mut().ok_or("Ожидается объект")?;
            if let Some(err) = obj.get("error").and_then(Value::as_str) {
                return Err(err.chars().take(100).collect());
            }
            if let Some(req) = obj.remove("helper") {
                self.helper.as_mut().ok_or("Не объявлен помощник")?.send(req)?;
            }
            if obj.is_empty() {
                continue;
            }
            let v: View = serde_json::from_value(out).map_err(|e| e.to_string())?;
            self.validate_view(&v)?;
            if self.view != v {
                self.view = v;
                changed = true;
            }
        }
        Ok(changed)
    }
    pub(crate) fn validate_view(&self, v: &View) -> Result<(), String> {
        if v.buttons.iter().any(|b| b.window.is_some()) && !self.package.spec.windows {
            return Err("Для управления окнами требуется windows = true".into());
        }
        if v.label.chars().count() > 32
            || v.title.chars().count() > 64
            || v.body.len() > 1024
            || v.progress.is_some_and(|p| !(0.0..=1.0).contains(&p))
            || v.buttons.len() > 6
            || v.buttons
                .iter()
                .enumerate()
                .any(|(i, b)| b.label.chars().count() > 24 || (b.window.is_none() && b.label.trim().is_empty()) || !smooth_core::mods::valid_id(&b.id) || v.buttons[..i].iter().any(|a| a.id == b.id))
        {
            return Err("Превышен размер интерфейса мода".into());
        }
        Ok(())
    }
}
#[derive(Clone, Copy)]
pub(crate) struct Hover {
    pub slot: u16,
    pub ready: bool,
}
#[derive(Default)]
pub struct Registry {
    pub operation: u64,
    pub checking: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    pub candidate: Option<Box<library::Candidate>>,
    pub epoch: u32,
    pub generation: u64,
    pub detail: Option<String>,
    pub notice: Option<String>,
    pub scroll: f32,
    confirm_scroll: f32,
    pub restore: Option<f32>,
    pub records: BTreeMap<String, library::History>,
    pub conflicts: std::collections::BTreeSet<String>,
    pub pending: Option<(String, library::Op)>,
    pub items: Vec<Entry>,
    pub errors: Vec<String>,
    pub confirm: Option<u16>,
    pub(crate) hover: Option<Hover>,
    pub(crate) target: Option<wins::WindowTarget>,
    pub(crate) pinned_targets: BTreeMap<u16, (isize, wins::WindowTarget)>,
    loaded: bool,
}
impl Registry {
    pub fn bind(&self, m: &Entry, a: Action) -> Action {
        Action::Bound(self.generation, m.id().into(), m.package.digest.clone(), Box::new(a))
    }
    pub fn new_layout(&mut self) {
        self.epoch = self.epoch.wrapping_add(1).max(1);
    }
    pub fn reset_card(&mut self) {
        self.new_layout();
        if let Some(flag) = self.checking.take() {
            flag.store(true, std::sync::atomic::Ordering::Relaxed)
        }
        self.pending = None;
        self.candidate = None;
        self.confirm = None;
        self.detail = None;
        self.notice = None;
        self.restore = None;
    }
    pub fn worker_pids(&self) -> impl Iterator<Item = u32> + '_ {
        self.items.iter().flat_map(|m| m.js.iter().chain(&m.helper)).map(Pipe::pid)
    }

    pub fn get(&self, slot: u16) -> Option<&Entry> {
        self.items.get(slot as usize)
    }
    pub fn find(&self, id: &str) -> Option<&Entry> {
        self.items.iter().find(|m| m.id() == id)
    }
    pub fn shortcut(&self, id: &str) -> Option<u16> {
        self.find(id).filter(|m| m.active).map(|m| m.slot)
    }
    pub fn enabled(&self, id: &str) -> bool {
        // Static renderer fixtures have no live registry or workers.
        !self.loaded || self.find(id).is_some_and(|m| m.active)
    }
    pub fn music(&self) -> bool {
        self.enabled(MUSIC) || self.spotify()
    }
    pub fn spotify(&self) -> bool {
        self.find(SPOTIFY).is_some_and(|m| m.active)
    }
    pub fn player_id(&self) -> &'static str {
        if self.spotify() {
            SPOTIFY
        } else {
            MUSIC
        }
    }
    pub fn music_option(&self, key: &str) -> bool {
        self.music() && self.find(self.player_id()).is_none_or(|m| m.package.spec.settings.contains_key(key) && m.option(key))
    }
    pub fn island_enabled(&self, island: Island) -> bool {
        match island {
            Island::Mod(n) => self.get(n).is_some_and(|m| m.active),
            _ => true,
        }
    }
    pub fn buttons(&self, placement: Placement) -> impl Iterator<Item = &Entry> {
        self.items.iter().filter(move |m| m.active && !is_player(m.id()) && (m.package.spec.placement == placement || m.package.spec.placement == Placement::Both))
    }
    pub fn scan(cfg: &mut Config, dir: &std::path::Path) -> Self {
        let (packages, errors) = package::discover(dir);
        Self::from_packages(cfg, packages, errors)
    }
    pub(crate) fn from_packages(cfg: &mut Config, packages: Vec<Package>, errors: Vec<String>) -> Self {
        let mut reg = Self { loaded: true, errors, ..Self::default() };
        // Snapshot visible and temporarily disabled positions before a rescan.
        for pref in cfg.mods.values_mut() {
            if let Some(slot) = pref.slot.take() {
                pref.position = cfg.bar.order.iter().position(|i| *i == Island::Mod(slot)).or(pref.position);
            }
        }
        cfg.bar.order.retain(|i| !matches!(i, Island::Mod(_)));
        // Old profiles keep their original Yandex choice. A profile restored
        // with both switches on has a single deterministic source.
        let spotify = packages.iter().any(|m| m.spec.id == SPOTIFY) && cfg.mods.get(SPOTIFY).is_some_and(|p| p.enabled);
        if spotify {
            cfg.mods.entry(MUSIC.into()).or_default().enabled = false;
        }
        let mut positions = Vec::new();
        for package in packages {
            let spec = &package.spec;
            let slot = reg.items.len() as u16;
            let pref = cfg.mods.entry(spec.id.clone()).or_insert_with(|| Preference { enabled: spec.id == MUSIC, ..Default::default() });
            if matches!(spec.placement, Placement::Left | Placement::Right) {
                pref.slot = Some(slot);
                positions.push((pref.position, slot, spec.placement));
            }
            let mut item = Entry {
                package,
                slot,
                view: View::default(),
                preview_icon: None,
                preview_panel: None,
                error: None,
                active: false,
                js: None,
                helper: None,
                visible: false,
                panel_open: false,
                media_sent: false,
                next: None,
                options: BTreeMap::new(),
            };
            item.settings(pref);
            reg.items.push(item);
        }
        // Restore known positions before placing newly discovered widgets.
        positions.sort_by_key(|(pos, _, _)| pos.unwrap_or(usize::MAX));
        for (pos, slot, side) in positions {
            let order = &mut cfg.bar.order;
            let at = pos.unwrap_or_else(|| order.iter().position(|&i| i == if side == Placement::Left { Island::Apps } else { Island::Status }).unwrap_or(order.len()));
            order.insert(at.min(order.len()), Island::Mod(slot));
        }
        reg
    }
}

impl App {
    pub fn load_mods(&mut self) {
        let previous = self.st.cfg.mods.clone();
        let profile = smooth_platform::util::data_dir();
        let recovery = library::recover(&profile, &mut self.st.cfg);
        let blocked = recovery.is_err().then(|| library::blocked_id(&profile)).flatten();
        let (mut packages, mut errors) = if recovery.is_ok() {
            package::catalog(&mut self.st.cfg, &package::directory(), &profile)
        } else if let Some(id) = &blocked {
            package::catalog_except(&mut self.st.cfg, &package::directory(), &profile, Some(id))
        } else {
            package::discover(&package::directory())
        };
        if let Err(e) = recovery {
            if blocked.is_none() {
                packages.retain(|p| !library::allowed(&p.spec.id));
            }
            errors.push(format!("ModLibrary · {} · {} · {e}", blocked.as_deref().unwrap_or("?"), smooth_core::i18n::tr("Recovery needs attention. Files kept.")));
        }
        if self.st.cfg.mods != previous {
            self.unsaved.config = true;
            self.after(Tick::Save, 400);
        }
        // Keep existing slots where possible. New entries are appended after live panels.
        packages.sort_by_key(|pkg| self.st.mods.find(&pkg.spec.id).map_or(u16::MAX, |m| m.slot));
        let mut reg = Registry::from_packages(&mut self.st.cfg, packages, errors);
        match library::inventory(&profile) {
            Ok(records) => reg.records = records,
            Err(e) => reg.errors.push(format!("ModLibrary · {e}")),
        }
        for (id, h) in &reg.records {
            if let Some(r) = &h.current {
                if reg.find(id).is_none_or(|m| r.verify(&m.package.root).is_err()) {
                    reg.conflicts.insert(id.clone());
                    reg.errors.push(format!("{id} · {}", smooth_core::i18n::tr(library::CONFLICT)));
                }
            }
        }
        self.replace_mods(reg);
    }
    #[cfg(test)]
    pub fn load_mods_from(&mut self, dir: &std::path::Path) {
        let reg = Registry::scan(&mut self.st.cfg, dir);
        self.replace_mods(reg);
    }
    fn replace_mods(&mut self, mut reg: Registry) {
        reg.generation = self.st.mods.generation.wrapping_add(1);
        reg.epoch = self.st.mods.epoch;
        reg.new_layout();
        self.show_focus(None);
        if matches!(self.grab, crate::input::Grab::Press { .. }) {
            self.grab = crate::input::Grab::None;
        }
        // A numeric slot may belong to a different package after a rescan.
        let same = |old: &Registry, n| old.get(n).zip(reg.items.get(n as usize)).is_some_and(|(a, b)| a.id() == b.id() && a.package.digest == b.package.digest);
        if self.st.mods.hover.is_some_and(|h| same(&self.st.mods, h.slot)) {
            reg.hover = self.st.mods.hover.take();
        } else {
            self.cancel_mod_hover();
        }
        if let Some(What::Widget(Island::Mod(n))) = self.panel() {
            if same(&self.st.mods, *n) {
                reg.target = self.st.mods.target.take();
            } else {
                self.close(false);
                self.drop_mod_web();
            }
        }
        while let Some(p) = self.shown.pinned.iter().find(|p| {
            let What::Widget(Island::Mod(n)) = p.panel.what else { return false };
            !self.st.mods.get(n).zip(reg.get(n)).is_some_and(|(old, new)| old.id() == new.id() && old.package.digest == new.package.digest)
        }) {
            self.close_pinned(p.slot);
        }
        reg.pinned_targets = std::mem::take(&mut self.st.mods.pinned_targets);
        // Keep a playing session and live JS instances on a no-op rescan.
        for item in &mut reg.items {
            let pref = &self.st.cfg.mods[item.id()];
            if !pref.enabled {
                continue;
            }
            if let Some(old) = self.st.mods.items.iter_mut().find(|o| o.active && o.id() == item.id() && o.package.digest == item.package.digest) {
                std::mem::swap(&mut item.slot, &mut old.slot);
                std::mem::swap(item, old);
            } else if let Some(old) = self.st.mods.items.iter().find(|o| o.id() == item.id() && o.package.digest == item.package.digest && o.error.is_some()) {
                item.error = old.error.clone();
            } else if let Err(e) = item.start(pref) {
                item.stop(Some(e));
            }
        }
        self.st.mods = reg;
        self.mod_state_changed();
    }
    fn mod_state_changed(&mut self) {
        while let Some(pin) = self.shown.pinned.iter().find(|p| match p.panel.what {
            What::Widget(i) => !self.st.mods.island_enabled(i),
            What::Music => !self.st.mods.music(),
            _ => false,
        }) {
            self.close_pinned(pin.slot);
        }
        if self.st.mods.hover.is_some_and(|h| !self.st.mods.get(h.slot).is_some_and(Entry::preload)) {
            self.cancel_mod_hover();
        }
        if matches!(self.panel(), Some(What::Widget(Island::Mod(n))) if !self.st.mods.island_enabled(Island::Mod(*n))) {
            self.close(false);
            self.drop_mod_web();
        }
        if !self.st.mods.spotify() {
            self.stop_spotify();
        }
        if !self.st.mods.music() {
            if self.panel() == Some(&What::Music) {
                self.close(false)
            } else if self.panel() == Some(&What::Welcome(crate::state::SetupStep::SignIn)) {
                self.open(What::Welcome(crate::state::SetupStep::Music), None, None);
            }
        }
        if !self.st.mods.enabled(MUSIC) {
            self.cancel_music_fold();
            self.hover_music(false);
            for t in [Tick::Music, Tick::MusicLight, Tick::MusicRestore] {
                self.cancel(t)
            }
            self.music.hide();
            self.music = Default::default();
            self.st.music_preview = Default::default();
        } else if !self.st.mods.music_option("preload") {
            self.hover_music(false)
        }
        self.dirty |= topic::ALL;
        self.after(Tick::Mods, 0);
    }
    fn change_package(&mut self, id: String, op: library::Op, candidate: Option<&library::Candidate>) {
        let profile = smooth_platform::util::data_dir();
        let r = &self.st.mods;
        let history = r.records.get(&id).cloned().unwrap_or_default();
        let result = library::begin(&profile, &self.st.cfg, &id, &history, op, candidate, r.items.len());
        self.st.mods.pending = None;
        let result = result.and_then(|tx| {
            if op != library::Op::Purge {
                if let Some(slot) = self.st.mods.find(&id).map(|m| m.slot) {
                    if self.st.mods.hover.is_some_and(|h| h.slot == slot) {
                        self.cancel_mod_hover()
                    }
                    self.st.mods.items[slot as usize].stop(None);
                    self.st.mods.confirm = None;
                    self.mod_state_changed();
                }
            }
            tx.commit(&mut self.st.cfg)
        });
        if let Err(e) = result {
            self.st.mods.notice = Some(if e == library::CONFLICT {
                smooth_core::i18n::tr(library::CONFLICT).into()
            } else {
                format!("{} · {e}", smooth_core::i18n::tr("Check free space and file access, then try again."))
            });
        } else {
            let scroll = self.st.mods.scroll;
            self.load_mods();
            self.st.mods.scroll = scroll;
            if self.st.mods.find(&id).is_some() {
                self.st.mods.detail = Some(id)
            } else {
                self.st.mods.detail = None;
            }
        }
        self.show_focus(None);
        self.st.mods.restore = Some(0.);
        self.dirty |= topic::VIEW;
    }
    pub fn mods_action(&mut self, action: Action, at: crate::acts::At) {
        use Action::*;
        if !matches!(action, Bound(..) | Button(..) | Window(..)) {
            self.st.mods.new_layout();
        }
        let slot = match action {
            Bound(g, id, digest, inner) => {
                if self.st.mods.generation == g && self.st.mods.find(&id).is_some_and(|m| m.package.digest == digest) {
                    self.mods_action(*inner, at);
                }
                return;
            }
            Manage(g, id, op, confirmed) => {
                if g != self.st.mods.generation {
                    return;
                }
                if confirmed {
                    if self.st.mods.pending.as_ref() != Some(&(id.clone(), op)) {
                        return;
                    }
                    let candidate = self.st.mods.candidate.take();
                    self.change_package(id, op, candidate.as_deref());
                } else {
                    self.st.mods.pending = Some((id, op));
                    self.st.mods.restore = Some(0.);
                    self.show_focus(None);
                    self.dirty |= topic::VIEW;
                }
                return;
            }
            ChooseZip => {
                if self.st.mods.checking.is_some() {
                    return;
                }
                static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
                let op = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let flag = std::sync::Arc::default();
                self.st.mods.reset_card();
                self.st.mods.scroll = self.front().and_then(|(n, s)| self.screens[n].surface(s)).map_or(0., |s| s.page.scroll_position());
                self.st.mods.operation = op;
                crate::jobs::choose_mod(&self.link, op, std::sync::Arc::clone(&flag));
                self.st.mods.checking = Some(flag);
                self.st.mods.restore = Some(0.);
                self.show_focus(None);
                self.dirty |= topic::VIEW;
                return;
            }
            Publish(op, digest) => {
                if self.st.mods.operation != op {
                    return;
                }
                let Some(v) = self.st.mods.candidate.take().filter(|v| v.record.digest == digest) else { return };
                let id = v.spec.id.clone();
                if self.st.mods.find(&id).is_some() {
                    return;
                }
                self.change_package(id, library::Op::Install, Some(&v));
                return;
            }
            Details(g, id) => {
                if g != self.st.mods.generation {
                    return;
                }
                if !matches!(self.panel(), Some(What::Settings(crate::state::Page::Mods | crate::state::Page::ModGallery))) {
                    self.act(crate::state::Act::Open(What::Settings(crate::state::Page::ModGallery)), at);
                }
                self.st.mods.scroll = self.front().and_then(|(n, s)| self.screens[n].surface(s)).map_or(0., |s| s.page.scroll_position());
                self.st.mods.reset_card();
                self.st.mods.detail = Some(id);
                self.st.mods.restore = Some(0.);
                self.show_focus(None);
                self.dirty |= topic::VIEW;
                return;
            }
            Back => {
                if self.st.mods.confirm.take().is_some() {
                    self.st.mods.restore = Some(self.st.mods.confirm_scroll);
                } else if self.st.mods.pending.take().is_none() {
                    self.st.mods.reset_card();
                    self.st.mods.restore = Some(self.st.mods.scroll);
                } else {
                    self.st.mods.restore = Some(0.);
                }
                self.show_focus(None);
                self.dirty |= topic::VIEW;
                return;
            }
            Install(g, id, digest) => {
                if g != self.st.mods.generation || self.st.mods.detail.as_ref() != Some(&id) || self.st.mods.find(&id).is_some() {
                    return;
                }
                let Some(o) = gallery::find(&id).filter(|o| o.digest == digest) else { return };
                match library::Candidate::gallery(o) {
                    Ok(v) => self.change_package(id, library::Op::Install, Some(&v)),
                    Err(e) => {
                        self.st.mods.notice = Some(e);
                        self.dirty |= topic::VIEW;
                    }
                }
                return;
            }
            Folder => {
                let dir = package::user_directory();
                if std::fs::create_dir_all(&dir).is_ok() {
                    let _ = Command::new("explorer.exe").arg(dir).spawn();
                }
                return;
            }
            Scan => {
                self.load_mods();
                return;
            }
            Cancel => {
                if self.st.mods.confirm.is_some() {
                    self.mods_action(Back, at);
                }
                return;
            }
            Toggle(n) | Revoke(n) | Grant(n, _) | Option(n, _) | Click(n) | Button(n, _) | Window(n, ..) => n,
        };
        let Some(item) = self.st.mods.get(slot) else { return };
        let id = item.id().to_owned();
        if let Window(_, ref button, command) = action {
            self.mod_window_action(slot, button, command);
            return;
        }
        if matches!(action, Click(_) | Button(..)) {
            if !item.active {
                return;
            }
            let panel = item.package.spec.panel;
            if matches!(action, Click(_)) && self.st.mods.hover.is_some_and(|h| h.slot == slot) {
                self.st.mods.hover = None;
                self.cancel(Tick::ModPrime);
            }
            let m = &mut self.st.mods.items[slot as usize];
            let res = match &action {
                Button(_, b) => m.emit("button", Value::Null, b),
                _ => m.wake(&self.st.cfg.mods[&id]).and_then(|_| m.emit("click", Value::Null, "")),
            };
            if let Err(err) = res {
                m.stop(Some(err));
                self.mod_state_changed();
                return;
            }
            self.after(Tick::Mods, 15);
            if matches!(action, Click(_)) {
                if panel != Panel::None {
                    self.act(crate::state::Act::Toggle(What::Widget(Island::Mod(slot))), at);
                } else {
                    self.close(false)
                }
            }
            return;
        }
        let switching = is_player(&id) && !matches!(action, Option(..));
        let mut pref = self.st.cfg.mods[&id].clone();
        if let Option(_, ref key) = action {
            if !item.package.spec.settings.contains_key(key) {
                return;
            }
            pref.options.insert(key.clone(), !item.option(key));
            let m = &mut self.st.mods.items[slot as usize];
            m.settings(&pref);
            if let Err(err) = m.emit("settings", Value::Null, "") {
                m.stop(Some(err))
            }
        } else {
            let enable = match action {
                Revoke(_) => {
                    pref.grant.clear();
                    false
                }
                Grant(_, digest) if self.st.mods.confirm == Some(slot) && item.package.digest == digest => {
                    pref.grant = digest;
                    true
                }
                Toggle(_) if item.active => false,
                Toggle(_) if item.needs_grant() && pref.grant != item.package.digest => {
                    self.st.mods.confirm_scroll = self.front().and_then(|(n, s)| self.screens[n].surface(s)).map_or(0., |s| s.page.scroll_position());
                    self.st.mods.confirm = Some(slot);
                    self.st.mods.restore = Some(0.);
                    self.show_focus(None);
                    self.dirty |= topic::VIEW;
                    return;
                }
                Toggle(_) => true,
                _ => return,
            };
            if enable && !Package::load(&item.package.root).is_ok_and(|p| p.digest == item.package.digest) {
                self.st.mods.confirm = None;
                self.st.mods.restore = Some(0.);
                self.st.mods.notice = Some(smooth_core::i18n::tr(library::CONFLICT).into());
                self.dirty |= topic::VIEW;
                return;
            }
            if self.st.mods.confirm.take().is_some() {
                self.st.mods.restore = Some(self.st.mods.confirm_scroll);
                self.show_focus(None);
            }
            let m = &mut self.st.mods.items[slot as usize];
            m.stop(None);
            pref.enabled = enable;
            if enable {
                if let Err(err) = m.start(&pref) {
                    m.stop(Some(err));
                }
            }
        }
        if switching {
            if let Some(slot) = self.shown.pin_for(&What::Music).map(|p| p.slot) {
                self.close_pinned(slot);
            }
            self.st.music_failed = false;
        }
        let other = if pref.enabled && switching {
            let other = if id == SPOTIFY { MUSIC } else { SPOTIFY };
            if let Some(m) = self.st.mods.items.iter_mut().find(|m| m.id() == other) {
                m.stop(None);
            }
            Some(other)
        } else {
            None
        };
        self.set(|cfg| {
            if let Some(other) = other {
                cfg.mods.entry(other.into()).or_default().enabled = false;
            }
            cfg.mods.insert(id, pref);
        });
        self.mod_state_changed();
    }
    // This action is only constructed by the native UI. A worker reply, a timer
    // or an HTML button with the same ID cannot invoke a Windows command.
    fn mod_window_action(&mut self, slot: u16, id: &str, command: WindowAction) {
        let Some(m) = self.st.mods.get(slot) else { return };
        let what = What::Widget(Island::Mod(slot));
        if !self.shown.showing(&what) || !m.allows_window_button(&self.st.cfg.mods[m.id()], id, command) {
            return;
        }
        let pinned = self.shown.pin_for(&what).is_some();
        let target = if pinned { self.st.mods.pinned_targets.get(&slot).map(|(h, target)| (*h, target)) } else { self.st.mods.target.as_ref().map(|t| (self.before(), t)) };
        let front = wins::foreground();
        let ok = target.is_some_and(|(h, target)| (front == h || self.screens.iter().any(|s| s.input == front)) && target.apply(h, command));
        if !ok {
            self.say(&m.package.spec.name.clone(), smooth_core::i18n::tr("Cannot change this window. Select another app and try again."));
        }
        let m = &mut self.st.mods.items[slot as usize];
        if let Err(err) = m.emit("window-result", json!({"command":command, "ok":ok}), id) {
            m.stop(Some(err));
            self.mod_state_changed();
            if !pinned {
                self.close(false);
            }
        } else if ok && !pinned {
            self.close(command != WindowAction::Minimize);
        }
        self.after(Tick::Mods, 0);
    }
    pub(crate) fn mod_preload_event(&mut self, slot: u16, start: bool) -> bool {
        let m = &mut self.st.mods.items[slot as usize];
        if !m.active {
            return false;
        }
        let result = if start { m.wake(&self.st.cfg.mods[m.id()]).and_then(|_| m.emit("preload", Value::Null, "")) } else { m.emit("preload-cancel", Value::Null, "") };
        if let Err(err) = result {
            m.stop(Some(err));
            self.mod_state_changed();
            return false;
        }
        self.after(Tick::Mods, 0);
        true
    }
    pub fn mods_media(&mut self) {
        let mut changed = false;
        for m in &mut self.st.mods.items {
            if m.active && m.package.spec.media {
                m.media_sent = false;
                changed = true;
            }
        }
        if changed {
            self.after(Tick::Mods, 0)
        }
    }
    pub fn sync_mod_panels(&mut self) {
        if self.st.mods.items.iter().any(|m| m.active && m.panel_open != self.shown.showing(&What::Widget(Island::Mod(m.slot)))) {
            self.after(Tick::Mods, 0);
        }
    }
    pub fn poll_mods(&mut self) {
        let mut delay = 1000;
        let mut more = false;
        let mut failed = false;
        for m in &mut self.st.mods.items {
            if !m.active || m.js.is_none() {
                continue;
            }
            more = true;
            let island = Island::Mod(m.slot);
            let open = self.shown.showing(&What::Widget(island));
            let visible = open || !matches!(m.package.spec.placement, Placement::Left | Placement::Right) || self.screens.iter().any(|s| s.island(island).is_some());
            let mut update = || {
                if m.package.spec.media && !m.media_sent {
                    let data =
                        self.st.track.as_ref().map(|t| json!({"title":t.title.chars().take(512).collect::<String>(),"artist":t.artist.chars().take(512).collect::<String>(),"playing":t.playing}));
                    m.emit("media", json!(data), "")?;
                    m.media_sent = true;
                }
                if m.panel_open != open {
                    m.panel_open = open;
                    m.emit(if m.panel_open { "panel-open" } else { "panel-close" }, Value::Null, "")?;
                }
                m.poll(visible)
            };
            match update() {
                Ok(true) => {
                    self.dirty |= topic::MODS;
                }
                Err(e) => {
                    m.stop(Some(e));
                    failed = true;
                }
                _ => {}
            }
            if m.js.as_ref().is_some_and(Pipe::waiting) || m.helper.as_ref().is_some_and(Pipe::waiting) {
                delay = 16;
            }
            if let Some(t) = m.next {
                delay = delay.min(t.saturating_duration_since(Instant::now()).as_millis() as u64 + 1)
            }
        }
        if failed {
            self.mod_state_changed();
        }
        if more {
            self.after(Tick::Mods, delay)
        }
    }
}
pub fn label(st: &State, n: u16) -> &str {
    st.mods.get(n).map_or("Mod", |m| if m.view.label.is_empty() { &m.package.spec.name } else { &m.view.label })
}
