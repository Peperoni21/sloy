//! Doing what was asked for.
use crate::app::{App, Tick};
use crate::jobs;
use crate::overlay::{grows_from, panel_owner, Slot};
use crate::state::*;
use crate::surface::{Poke, STEP};
use crate::views::topic;
use smooth_core::edit::TextBox;
use smooth_core::i18n::tr;
use smooth_core::removal::Remove;
use smooth_core::start::{Board, Edit, StartTile};
use smooth_core::stash::StashKind;
use smooth_core::store::{OwnEvent, Todo};
use smooth_core::{quickadd, Rect};
use smooth_platform::{apps, audio, clipboard, media, net, notify, power, taskbar, tray, util, wallpaper, wins};
use std::time::{Duration, Instant};

/// Where an action was started.
#[derive(Clone, Copy)]
pub struct At {
    pub monitor: isize,
    pub slot: Slot,
    pub from: Rect,
    pub x: f32,
    pub y: f32,
}

impl App {
    pub(crate) fn complete_gesture(&mut self, gesture: Gesture) {
        if self.panel() != Some(&What::Welcome(SetupStep::Guide)) {
            return;
        }
        self.st.practice.active = Some(gesture);
        self.st.practice.done[gesture as usize] = true;
        if self.st.cfg.general.startup_sound && !self.run.hands_off {
            crate::brand::play(if gesture == Gesture::Move { crate::brand::Cue::Snap } else { crate::brand::Cue::Tap });
        }
        self.dirty |= topic::VIEW;
    }

    fn demonstrate_gesture(&mut self, gesture: Gesture) {
        if gesture == Gesture::Move {
            self.st.practice.offset = if self.st.practice.offset.0 > 0. { (-48., -9.) } else { (60., 12.) };
        }
        self.complete_gesture(gesture);
    }

    pub fn act(&mut self, a: Act, at: At) {
        // A menu is gone once something was chosen from it.
        if at.slot == Slot::Menu {
            // A new notification or copy can arrive while the question is open.
            if let Some(What::Menu(Menu::Clear(tab, n))) = self.shown.menu.as_ref().map(|p| &p.what) {
                if !matches!(a, Act::None) && self.st.clear_count(*tab) != *n {
                    let tab = *tab;
                    self.close_menu();
                    let count = self.st.clear_count(tab);
                    if count > 0 {
                        self.open_menu(What::Menu(Menu::Clear(tab, count)), at.monitor, at.x, at.y);
                    }
                    return;
                }
            }
            self.close_menu();
        }
        match a {
            Act::None | Act::Slide(_) => {}
            Act::Open(What::Menu(m)) => {
                // A menu of the bar has nothing to do with the panel that is open next to it.
                if matches!(at.slot, Slot::Bar(i) if self.panel().is_some_and(|p| grows_from(&self.st, at.monitor, p) != Some(i))) {
                    self.close(false);
                }
                let (x, y) = if m == Menu::Material { (at.from.x, at.from.bottom() + 4.0) } else { (at.x, at.y) };
                self.open_menu(What::Menu(m), at.monitor, x, y)
            }
            // It must not take the keyboard from whatever the screenshot is for.
            Act::Open(What::Shot) => self.open_soft(What::Shot, at.monitor, at.from),
            Act::Open(w) => {
                if matches!(w, What::Settings(_)) {
                    self.st.drafts.remove(&Field::Settings);
                    self.st.setting = None;
                    self.st.search_return = None;
                }
                let anchor = self.st.cfg.bar.floating_panels && matches!(at.slot, Slot::Bar(_)) && matches!(w, What::Quick(Quick::Connections | Quick::Sound));
                let from = (anchor || matches!(w, What::Windows(_))).then_some(at.from);
                self.open(w, Some(at.monitor), from)
            }
            Act::EditDisplay(key) => {
                self.st.editing_display = key;
                self.st.setting = None;
                self.dirty |= topic::VIEW;
            }
            Act::Setting(page, area) => {
                let query = self.st.draft(Field::Settings).to_owned();
                let back = self.front().and_then(|(n, slot)| {
                    let s = self.screens[n].surface(slot)?;
                    let What::Settings(from) = s.what else { return None };
                    let row = s.page.order().into_iter().filter_map(|p| s.page.spot(p)).find(|s| matches!(s.act, Act::Setting(target, r) if target == page && r == area))?;
                    Some((from, query, row.r))
                });
                self.st.drafts.remove(&Field::Settings);
                self.open(What::Settings(page), Some(at.monitor), None);
                self.st.setting = Some((page, area));
                self.st.search_return = back;
            }
            Act::BackToSearch => {
                if let Some((page, query, row)) = self.st.search_return.take() {
                    self.open(What::Settings(page), Some(at.monitor), None);
                    self.st.drafts.insert(Field::Settings, TextBox::new(&query));
                    self.st.setting = Some((page, row));
                    self.set_field(Some(Field::Settings));
                    self.dirty |= topic::VIEW;
                }
            }
            Act::OpenSpace(i) => self.open_space(i),
            Act::RemoveSpace(i) => self.set(|c| {
                if i < c.spaces.len() {
                    c.spaces.remove(i);
                }
            }),
            Act::Toggle(w) => {
                if self.is_open(&w, at.monitor) && !self.soft {
                    self.close(true)
                } else {
                    let from = (self.st.cfg.bar.floating_panels && panel_owner(&w).is_some() || matches!(w, What::Widget(smooth_core::config::Island::Apps))).then_some(at.from);
                    self.open(w, Some(at.monitor), from)
                }
            }
            Act::Mod(action) => self.mods_action(action, at),
            Act::Music(command) => self.music_command(command),
            Act::FinishSetup => self.finish_setup(),
            Act::Practice(gesture) => self.demonstrate_gesture(gesture),
            Act::DragPracticeWidget { .. } => self.demonstrate_gesture(Gesture::Move),
            Act::ResetPractice => {
                self.st.practice = Default::default();
                self.dirty |= topic::VIEW;
            }
            Act::SetupGlass => {
                self.st.setup_glass ^= true;
                self.dirty |= topic::VIEW;
            }
            Act::Close if matches!(at.slot, Slot::Pinned(_)) => self.close_pinned(at.slot),
            Act::Close => self.close(true),

            Act::App(id) => self.app(&id, at.monitor),
            Act::Windows(id) => self.open(What::Windows(id), Some(at.monitor), Some(at.from)),
            Act::Launch(id) => self.launch(id, false),
            Act::Admin(id) => self.launch(id, true),
            Act::NewWindow(id) => self.launch(id, false),
            Act::Pin(id) => {
                let mut v = self.st.pins().to_vec();
                if !v.contains(&id) {
                    v.push(id);
                }
                self.set(|c| c.bar.pins = Some(v));
            }
            Act::Unpin(id) => {
                let mut v = self.st.pins().to_vec();
                v.retain(|p| *p != id);
                self.set(|c| c.bar.pins = Some(v));
            }
            Act::StartPin(id, on) => self.organize(Edit::Pin(id, on)),
            Act::StartTile(StartTile::App(id)) => self.launch(id, false),
            Act::StartTile(StartTile::Folder(id)) => {
                self.st.start.scroll = self.screen(at.monitor).and_then(|s| s.surface(Slot::Pop)).map_or(0., |s| s.page.scroll_position());
                self.st.start.folder = Some(id);
                self.st.start.naming = None;
                self.set_field(None);
                self.show_focus(None);
                self.dirty |= topic::VIEW;
            }
            Act::FolderBack => {
                if self.st.start.naming.take().is_none() {
                    self.st.start.restore = self.st.start.folder.take();
                }
                self.show_focus(None);
                self.set_field(if self.st.folder().is_some() { None } else { Some(Field::Search) });
                self.dirty |= topic::VIEW;
            }
            Act::Organize(edit) => self.organize(edit),
            Act::Uninstall(id) => {
                self.expect();
                self.close(false);
                if let Some(a) = self.st.app(&id).cloned() {
                    if matches!(a.remove, Remove::Package(_)) {
                        self.say(&tr("Uninstalling {}").replace("{}", &a.name), "");
                    }
                    jobs::uninstall(&self.link, a);
                }
            }
            Act::HideApp(id) => self.set(|c| c.bar.hidden_apps.push(id)),
            Act::ChooseIcon(id) => {
                self.close(false);
                jobs::choose_icon(&self.link, id);
            }
            Act::ResetIcon(id) => self.set(|c| {
                c.bar.icons.remove(&id);
            }),
            Act::CloseApp(id) => {
                for h in self.windows_of(&id, at.monitor) {
                    wins::close(h);
                }
            }
            Act::EndTask(id) => {
                let mut pids: Vec<u32> = self.st.wins.iter().filter(|w| self.st.owner.get(&w.hwnd) == Some(&id)).map(|w| w.pid).collect();
                pids.sort_unstable();
                pids.dedup();
                let failed = pids.into_iter().filter(|p| !wins::end_task(*p)).count();
                if failed > 0 {
                    self.say(tr("Windows did not allow it"), &self.st.app_name(&id));
                }
            }
            Act::EndProcess(pid) => {
                if !wins::end_task(pid) {
                    self.say(tr("Windows did not allow it"), "");
                }
            }
            Act::RetryPalette => {
                self.st.palette_key.error = None;
                self.sync_palette();
            }
            Act::SearchWindow(h, pid) => {
                if crate::search::activate_window(h, pid) {
                    self.close(false);
                } else {
                    self.st.selected = usize::MAX;
                    self.windows();
                    self.dirty |= topic::SEARCH;
                }
            }
            Act::Window(h) => {
                self.close(false);
                wins::activate(h);
            }
            Act::CloseWindow(h) => {
                wins::close(h);
                self.after(Tick::Windows, 200);
            }

            Act::DeviceInfo(_) => {}
            Act::Charge(id) => {
                let key = id.or_else(|| self.st.net.devices.iter().filter(|d| d.connected && d.battery.is_some()).min_by_key(|d| d.battery).map(DeviceRow::of));
                self.open(What::Quick(Quick::Bluetooth), Some(at.monitor), None);
                self.st.locate = Some(PanelFocus::Battery(key));
            }
            Act::LocateMic => {
                self.open(What::Quick(Quick::Sound), Some(at.monitor), None);
                self.st.locate = Some(PanelFocus::Microphone);
            }
            Act::Mic(request) => {
                if !self.st.mic.begin(&request) {
                    return;
                }
                let _ = self.to.audio.send(audio::Cmd::Mic(request, std::time::Instant::now() + std::time::Duration::from_secs(2)));
                self.later(Tick::MicTimeout, 2000);
                self.dirty |= topic::SOUND;
            }
            Act::Media(c) => {
                let select = matches!(c, media::Cmd::Select(_) | media::Cmd::Other);
                if self.to.media.send(c).is_err() {
                    self.say(tr("Player did not accept the command"), "");
                }
                if select && self.panel() == Some(&What::MediaSources) {
                    self.back_from_sources();
                }
            }
            Act::Timer(s) => self.timer(s, false),
            Act::Focus => self.timer(self.st.cfg.home.focus_minutes * 60, true),
            Act::TimerPause => {
                if let Some(t) = &mut self.st.timer {
                    match t.paused.take() {
                        Some(left) => t.ends = Instant::now() + left,
                        None => t.paused = Some(t.left()),
                    }
                }
                self.cancel(Tick::Second);
                self.dirty |= topic::TIMER;
            }
            Act::TimerStop => {
                self.st.timer = None;
                self.cancel(Tick::Second);
                self.dirty |= topic::TIMER;
            }

            Act::Tab(t) => {
                self.set_field(None);
                self.st.tab = t;
                self.dirty |= topic::VIEW;
            }
            Act::Agenda(open) => {
                self.set_field(None);
                self.show_focus(None);
                self.st.calendar_page = None;
                self.st.agenda_open = open;
                self.dirty |= topic::VIEW;
            }
            Act::KeepTask => {
                let text = self.st.draft(Field::Todo).trim().to_owned();
                if !text.is_empty() {
                    self.st.todos.push(Todo { text, day: self.st.today(), done: false });
                    self.st.drafts.insert(Field::Todo, TextBox::default());
                    self.todos_changed();
                    self.dirty |= topic::EDIT;
                }
            }
            Act::Paste(id) => self.paste(id),
            Act::StashCopy(id) => self.copy_item(id),
            Act::Sort(s) => self.sort_clips(s),
            Act::Edit(p) => self.draw_on(p),
            Act::StashPin(id) => {
                if let Some(i) = self.st.stash.items.iter_mut().find(|i| i.id == id) {
                    i.pinned ^= true;
                }
                self.forget_pictures(vec![]);
            }
            Act::StashDelete(id) => {
                let gone = self.st.stash.remove(id);
                self.forget_pictures(gone);
            }
            Act::StashClear => {
                if self.panel() != Some(&What::Clips) || crate::views::clips::can_clear(&self.st) {
                    let gone = self.st.stash.clear();
                    self.forget_pictures(gone);
                }
            }
            Act::TodoDone(i) => {
                if let Some(t) = self.st.todos.get_mut(i) {
                    t.done ^= true;
                }
                self.todos_changed();
            }
            Act::TodoDelete(i) => {
                if i < self.st.todos.len() {
                    self.st.todos.remove(i);
                }
                self.todos_changed();
            }
            Act::TodoClear => {
                self.st.todos.retain(|t| !t.done);
                self.todos_changed();
            }
            Act::Agent(id) => {
                if self.st.toast.as_ref().is_some_and(|t| t.to == To::Thread(id.clone())) {
                    self.st.toast = None;
                    self.dirty |= topic::NOTES;
                }
                if let Some(link) = smooth_platform::agents::root().and_then(|r| smooth_platform::agents::link(&r, &id)) {
                    self.act(Act::Url(link), at);
                }
            }
            Act::NoteOpen(id) => {
                let note = self.st.notes.iter().find(|n| n.id == id).or(self.st.toast.as_ref().map(|t| &t.note)).cloned();
                self.dismiss(id);
                match note {
                    Some(notify::Note { link: Some(l), .. }) => self.act(Act::Url(l), at),
                    Some(n) if !n.aumid.is_empty() => self.show(&self.st.sender(&n)),
                    _ => {}
                }
            }
            Act::NoteDismiss(id) => self.dismiss(id),
            Act::NotesClear => {
                let _ = self.to.notes.send(notify::Cmd::Clear);
                self.st.notes.clear();
                self.st.toast = None;
                self.dirty |= topic::NOTES;
            }
            Act::CopyCode => {
                if let Some(c) = self.st.code.clone() {
                    if self.copy(&c.digits) {
                        self.st.code = Some(Code { copied: true, until: Instant::now() + Duration::from_millis(1800), ..c });
                        self.dirty |= topic::PILL;
                    }
                }
            }

            Act::Day(d) => {
                self.st.day = d;
                self.st.calendar_page = None;
                self.dirty |= topic::VIEW;
            }
            Act::Month => {
                self.st.calendar_page = None;
                self.st.month ^= true;
                self.dirty |= topic::VIEW;
            }
            Act::PickDate(page, months) => {
                self.set_field(None);
                self.st.day = self.st.day.add_months(months);
                self.st.calendar_page = page;
                self.dirty |= topic::VIEW;
            }
            Act::EventDelete(i) => {
                if i < self.st.own.len() {
                    self.st.own.remove(i);
                }
                self.events_changed();
            }
            Act::Field(f) => self.set_field(Some(f)),
            Act::Submit(f) => self.submit(f),
            Act::Result(i, rev) => {
                if rev != self.st.result_revision {
                    return;
                }
                if let Some(h) = self.st.results.get(i).cloned() {
                    self.act(h.act, at);
                }
            }

            Act::Session(s) => {
                self.close(false);
                self.save();
                match s {
                    Session::Lock => util::session::lock(),
                    Session::Sleep => util::session::sleep(),
                    Session::SignOut => util::session::sign_out(),
                    Session::Restart => util::session::restart(),
                    Session::ShutDown => util::session::shut_down(),
                }
            }

            Act::Wifi(on) => {
                self.st.net.wifi = Some(on);
                let _ = self.to.net.send(net::Cmd::WifiPower(on));
                self.dirty |= topic::NET;
            }
            Act::Bluetooth(on) => {
                self.st.net.bluetooth = Some(on);
                let _ = self.to.net.send(net::Cmd::BluetoothPower(on));
                self.dirty |= topic::NET;
            }
            Act::BluetoothDevice(action) => {
                let _ = self.to.net.send(net::Cmd::BluetoothDevice(action));
            }
            Act::Connect(ssid, ask) => {
                if ask {
                    self.st.drafts.insert(Field::WifiPassword, TextBox::default());
                    self.st.wifi_ask = Some(ssid);
                    self.set_field(Some(Field::WifiPassword));
                    self.dirty |= topic::VIEW;
                } else {
                    self.st.wifi_ask = None;
                    let _ = self.to.net.send(net::Cmd::Connect(ssid, None));
                }
            }
            Act::Disconnect => {
                let _ = self.to.net.send(net::Cmd::Disconnect);
            }
            Act::Output(id) => {
                self.st.sound.device.clone_from(&id);
                let _ = self.to.audio.send(audio::Cmd::Device(id));
                self.dirty |= topic::SOUND;
            }
            Act::Mixer => {
                self.st.mixer ^= true;
                let _ = self.to.audio.send(audio::Cmd::Watch(self.st.mixer || self.st.side_by_side));
                self.dirty |= topic::SOUND;
            }
            Act::PreviewPreset(preset) => {
                self.st.appearance.draft = preset;
                self.dirty |= topic::VIEW;
            }
            Act::ApplyPreset => {
                if let Some(next) = self.st.appearance.apply(&self.st.cfg.look) {
                    let undo = self.st.appearance.undo.take();
                    self.set(|c| next.restore(&mut c.look));
                    self.st.appearance.undo = undo;
                }
                self.dirty |= topic::VIEW;
            }
            Act::UndoPreset => {
                self.st.appearance.cancel();
                if let Some(last) = self.st.appearance.undo.take() {
                    self.set(|c| last.restore(&mut c.look));
                }
                self.dirty |= topic::VIEW;
            }
            Act::EditTiles => {
                self.st.edit_tiles ^= true;
                self.dirty |= topic::VIEW;
            }
            Act::QuickMod(id) => {
                if !self.st.bar_on(at.monitor).quick.mod_ids.contains(&id) {
                    return;
                }
                let Some(slot) = self.st.mods.shortcut(&id) else { return };
                if crate::mods::package::is_player(&id) {
                    self.act(Act::Open(What::Music), at);
                } else {
                    self.mods_action(crate::mods::Action::Click(slot), at);
                }
            }
            Act::HideQuick(item) => {
                let key = if matches!(at.slot, Slot::Sheet | Slot::Pinned(_)) { self.st.editing_display.clone() } else { self.st.edit_key(at.monitor) };
                let inherited = key.as_ref().is_some_and(|k| !self.st.cfg.bar.displays.contains_key(k));
                self.set(|cfg| cfg.bar.edit(key.as_deref()).quick.set_visible(item, false));
                self.open_menu(What::Menu(Menu::RestoreQuick { item, key, inherited }), at.monitor, at.x, at.y);
            }
            Act::HideCapsule(island) => {
                use smooth_core::config::Island;
                let key = self.st.edit_key(at.monitor);
                let inherited = key.as_ref().is_some_and(|k| !self.st.cfg.bar.displays.contains_key(k));
                let icons_only = self.st.cfg.bar.for_display(key.as_deref()).icons_only;
                let package = if let Island::Mod(n) = island {
                    let Some(m) = self.st.mods.get(n) else { return };
                    Some(m.id().to_owned())
                } else {
                    None
                };
                self.set(|cfg| {
                    let bar = cfg.bar.edit(key.as_deref());
                    if let Some(id) = &package {
                        if !bar.hidden_mods.contains(id) {
                            bar.hidden_mods.push(id.clone());
                        }
                    } else {
                        if island == Island::Apps {
                            bar.icons_only = false;
                        }
                        cfg.bar.set_island_for(key.as_deref(), island, false);
                    }
                });
                self.open_menu(What::Menu(Menu::RestoreCapsule { island, key, package, icons_only, inherited }), at.monitor, at.x, at.y);
            }
            Act::CustomizeBar(_) | Act::CustomizeQuick => {
                let page = if let Act::CustomizeBar(p) = a { p } else { Page::Quick };
                self.st.editing_display = self.st.edit_key(at.monitor);
                self.st.drafts.remove(&Field::Settings);
                self.st.setting = None;
                self.st.search_return = None;
                self.open(What::Settings(page), Some(at.monitor), None);
            }
            Act::MoreQuick => {
                if self.st.mixer {
                    self.st.mixer = false;
                    self.st.more_quick = true;
                    let _ = self.to.audio.send(audio::Cmd::Watch(self.st.side_by_side));
                } else {
                    self.st.more_quick ^= true;
                }
                self.dirty |= topic::VIEW;
            }
            Act::SideBySide => self.toggle_side_panels(),
            Act::Mute => {
                self.st.sound.muted ^= true;
                let _ = self.to.audio.send(audio::Cmd::ToggleMute);
                self.dirty |= topic::SOUND;
            }
            Act::MuteApp(exe, on) => {
                for s in self.st.sound.sessions.iter_mut().filter(|s| s.exe == exe) {
                    s.muted = on;
                }
                let _ = self.to.audio.send(audio::Cmd::SessionMute(exe, on));
                self.dirty |= topic::SOUND;
            }
            Act::Mode(m) => {
                power::set_mode(m);
                self.st.mode = power::mode();
                self.dirty |= topic::POWER;
            }
            Act::Plan(id) => {
                power::set_plan(id);
                self.st.plans = power::plans();
                self.st.mode = power::mode();
                self.dirty |= topic::POWER;
            }

            Act::Tray(i) => {
                let again = self.tray_click.take().is_some_and(|(k, t)| k == i && t.elapsed() < tray::double_click_time());
                if !again {
                    self.tray_click = Some((i, Instant::now()));
                    self.later(Tick::TrayClick, tray::double_click_time().as_millis() as u64);
                }
                self.tray_icon(i, at, if again { tray::Click::Double } else { tray::Click::Left });
            }
            Act::TrayMenu(i) => self.tray_icon(i, at, tray::Click::Right),

            Act::Wallpaper(p) => util::thread("set wallpaper", move || {
                wallpaper::set(&p);
            }),
            Act::ScreenDay(d) => {
                self.st.screen_day = d.clamp(-59, 0);
                self.dirty |= topic::VIEW | topic::SCREEN;
            }
            Act::Url(u) => {
                self.expect();
                self.close(false);
                let shot = u.starts_with("ms-screenclip:");
                util::thread("open", move || {
                    if shot {
                        // Our own panel should not be in the picture.
                        std::thread::sleep(Duration::from_millis(350));
                    }
                    util::open(&u);
                });
            }
            Act::Reveal(p) => {
                self.expect();
                self.close(false);
                util::thread("open", move || util::reveal(&p));
            }
            Act::Copy(t) => {
                if self.copy(&t) {
                    self.close(true);
                    self.say(tr("Copied"), &t);
                }
            }
            Act::Town(t) => {
                self.st.drafts.insert(Field::Town, TextBox::default());
                self.set_field(None);
                self.set(|c| c.weather.town = Some(t));
            }
            Act::Set(f) => self.set(|c| f(c)),
            Act::MeasureResources => self.measure_resources(),
            Act::DesktopPin(id, desktop) => self.desktop_pin(Slot::Pinned(id), desktop),
            Act::PinSettings => {
                if let Some(screen) = self.screen(at.monitor) {
                    let ctx = screen.ctx;
                    if let Some(r) = screen.surface(Slot::Sheet).filter(|s| matches!(s.what, What::Settings(_))).map(|s| s.rect) {
                        self.shown.detach(&self.st, ctx, r);
                        self.hide_side_panels();
                        self.show_focus(None);
                        self.hover = None;
                        self.dirty |= topic::VIEW;
                    }
                }
            }
            Act::CenterSettings => {
                if let Some(pin) = self.shown.settings_pin() {
                    let (slot, panel) = (pin.slot, pin.panel.clone());
                    let query = self.st.drafts.remove(&Field::Settings);
                    let setting = self.st.setting;
                    let back = self.st.search_return.take();
                    let display = self.st.editing_display.clone();
                    self.close_pinned(slot);
                    self.open(panel.what, Some(panel.monitor), None);
                    self.st.setting = setting;
                    self.st.editing_display = display;
                    self.st.search_return = back;
                    if let Some(query) = query {
                        self.st.drafts.insert(Field::Settings, query);
                    }
                }
            }
            Act::Autostart(on) => {
                if let Err(e) = crate::install::set_autostart(on) {
                    self.say(tr("That did not work"), &e.message());
                }
                self.st.autostart = crate::install::autostart();
                self.dirty |= topic::VIEW;
            }
            Act::ClaudeSetup => {
                match crate::install::claude_setup() {
                    Ok(()) => self.say("Claude Code", tr("Connected. The limits appear after its next answer.")),
                    Err(e) => self.say(tr("That did not work"), &e),
                }
                self.st.claude_ready = crate::install::claude_ready();
                self.dirty |= topic::VIEW | topic::LIMITS;
            }
            Act::LookForUpdate => self.look_for_update(),
            Act::Update => self.fetch_update(false),
            Act::ColorPicker => {
                self.close(false);
                crate::pick::colour(&self.link);
            }
            Act::Quit => self.quit(),
            Act::RestartExplorer => util::thread("explorer", || {
                let mut pids: Vec<u32> = taskbar::explorer_bars().into_iter().map(wins::pid).collect();
                pids.dedup();
                for p in pids {
                    wins::end(p);
                }
                // Windows usually starts it again by itself.
                std::thread::sleep(Duration::from_secs(3));
                if taskbar::explorer_bars().is_empty() {
                    util::run("explorer.exe", "", false);
                }
            }),
        }
    }

    fn windows_of(&self, id: &str, monitor: isize) -> Vec<isize> {
        self.st.windows_on(id, monitor).iter().map(|w| w.hwnd).collect()
    }
    /// A click on an app: start it, bring it forward, put it away, or go to its next window.
    fn app(&mut self, id: &str, monitor: isize) {
        let w = self.windows_of(id, monitor);
        let front = w.iter().position(|h| *h == self.st.active);
        let away = front.is_some_and(|i| self.st.wins.iter().any(|x| x.hwnd == w[i] && x.minimized));
        let Some(first) = w.first().copied() else {
            return self.launch(id.to_string(), false);
        };
        match front.filter(|_| !away) {
            Some(i) if w.len() == 1 => {
                self.close(false);
                self.poke(id, Poke::Dip);
                wins::minimize(w[i]);
            }
            Some(_) => {
                self.close(false);
                self.poke(id, Poke::Hop(STEP));
                // The one at the very back comes next, so clicking again goes through all of them.
                wins::activate(*w.last().unwrap());
            }
            None => {
                self.close(false);
                self.poke(id, Poke::Hop(STEP));
                wins::activate(first);
            }
        }
    }
    /// A click on something an app said: bring it forward. Unlike a click on its icon, this never puts it away.
    fn show(&mut self, id: &str) {
        // On whatever screen it is.
        let all: Vec<isize> = self.st.wins.iter().filter(|w| self.st.owner.get(&w.hwnd).is_some_and(|o| o == id)).map(|w| w.hwnd).collect();
        let Some(w) = smooth_core::tasks::to_show(&all, self.st.active) else {
            return self.launch(id.to_string(), false);
        };
        self.close(false);
        self.poke(id, Poke::Hop(STEP));
        wins::activate(w);
    }
    fn launch(&mut self, id: String, admin: bool) {
        self.expect();
        self.close(false);
        self.starts(&id);
        util::thread("launch", move || {
            apps::launch(&id, admin);
        });
    }
    fn timer(&mut self, secs: i64, focus: bool) {
        self.st.timer = Some(Timer { total: secs, ends: Instant::now() + Duration::from_secs(secs.max(1) as u64), paused: None, focus });
        self.cancel(Tick::Second);
        self.dirty |= topic::TIMER;
        if matches!(self.panel(), Some(What::Start | What::Palette)) {
            self.close(true);
        }
    }
    fn dismiss(&mut self, id: u32) {
        if id != 0 {
            let _ = self.to.notes.send(notify::Cmd::Remove(id));
            self.st.notes.retain(|n| n.id != id);
        }
        if self.st.toast.as_ref().is_some_and(|t| t.note.id == id) {
            self.st.toast = None;
        }
        self.dirty |= topic::NOTES;
    }
    fn tray_icon(&mut self, i: usize, at: At, c: tray::Click) {
        // Keyboard users can have their pointer on an entirely different monitor.
        if let (Some(t), Some(screen)) = (self.st.tray.get(i).cloned(), self.screen(at.monitor)) {
            let x = screen.m.x + (at.x * screen.scale).round() as i32;
            let y = screen.m.y + (at.y * screen.scale).round() as i32;
            // Some programs open their menu with the left button too.
            if c == tray::Click::Right || self.shown.panel.is_none() {
                self.begin_tray_menu(screen.input, t.hwnd, tray::owner_pid(&t));
            }
            tray::click(&t, c, x, y);
        }
    }
    pub fn copy(&self, t: &str) -> bool {
        // Automatic checks leave the user's clipboard alone.
        if self.run.hands_off {
            return true;
        }
        clipboard::write(self.link_host(), &clipboard::Clip::Text(t.into()))
    }
    fn todos_changed(&mut self) {
        self.unsaved.todos = true;
        self.after(Tick::Save, 500);
        self.dirty |= topic::LISTS;
    }
    fn events_changed(&mut self) {
        self.unsaved.own = true;
        self.after(Tick::Save, 500);
        self.dirty |= topic::AGENDA;
    }

    /// Enter in a field, or the button next to it.
    pub fn submit(&mut self, f: Field) {
        let text = self.st.draft(f).trim().to_string();
        let clear = |a: &mut App| {
            a.st.drafts.insert(f, TextBox::default());
            a.dirty |= topic::EDIT;
        };
        match f {
            Field::Search | Field::Filter | Field::Clips | Field::Settings => {}
            Field::FolderName => {
                if text.is_empty() {
                    return;
                }
                let Some(mut edit) = self.st.start.naming.clone() else { return };
                match &mut edit {
                    Edit::Rename(_, s) | Edit::Create(_, _, s) => *s = text,
                    _ => return,
                }
                self.organize(edit);
            }
            Field::SpaceName => {
                if !text.is_empty() {
                    self.save_space(text);
                }
            }
            Field::Todo | Field::Agenda => {
                let today = self.st.today();
                let Some(e) = quickadd::parse(&text, today) else { return };
                // On another day's page a day has to be named only to mean a different one.
                let day = if f == Field::Agenda && e.day == today { self.st.day } else { e.day };
                match (f, e.minutes) {
                    (Field::Todo, None) => {
                        self.st.todos.push(Todo { text: e.title, done: false, day });
                        self.todos_changed();
                    }
                    (_, m) => {
                        self.st.own.push(OwnEvent { title: e.title, start: day.at(m.unwrap_or(0)) });
                        self.events_changed();
                        if f == Field::Todo {
                            self.st.day = day;
                        }
                    }
                }
                clear(self);
            }
            Field::Timer => {
                if let Some(s) = quickadd::duration(&text) {
                    clear(self);
                    self.set_field(None);
                    self.timer(s, false);
                }
            }
            Field::WifiPassword => {
                if let Some(ssid) = self.st.wifi_ask.take() {
                    let _ = self.to.net.send(net::Cmd::Connect(ssid, Some(self.st.draft(f).to_string())));
                }
                clear(self);
                self.set_field(None);
                self.dirty |= topic::VIEW;
            }
            Field::Town => {
                if let Some(t) = self.st.towns.first().cloned() {
                    clear(self);
                    self.set_field(None);
                    self.set(|c| c.weather.town = Some(t));
                }
            }
            Field::Calendar => {
                let url = text.replacen("webcal://", "https://", 1);
                if url.starts_with("http://") {
                    self.say(tr("Only addresses that start with https:// work"), "");
                } else if url.starts_with("https://") {
                    clear(self);
                    self.set_field(None);
                    self.set(|c| {
                        if !c.feeds.calendars.contains(&url) {
                            c.feeds.calendars.push(url)
                        }
                    });
                }
            }
            Field::Limits => {
                // Explorer copies paths in quotes.
                let from = text.trim().trim_matches('"').to_string();
                if from.starts_with("http://") {
                    self.say(tr("Only addresses that start with https:// work"), "");
                } else if from.starts_with("https://") || std::path::Path::new(&from).is_file() {
                    clear(self);
                    self.set_field(None);
                    self.set(|c| {
                        if !c.ai.sources.contains(&from) {
                            c.ai.sources.push(from)
                        }
                    });
                } else if !from.is_empty() {
                    self.say(tr("There is no such file"), &from);
                }
            }
            Field::Name | Field::Font | Field::Github => self.set_field(None),
        }
    }
    /// Fields that hold a setting take effect when they are left.
    pub fn commit_field(&mut self) {
        let Some(f) = self.st.field else { return };
        let t = self.st.draft(f).trim().to_string();
        match f {
            Field::Name => self.set(|c| c.general.name = t),
            Field::Font => self.set(|c| c.look.font = t),
            Field::Github => {
                // A pasted address of the profile is fine too.
                let name = t.trim_end_matches('/').rsplit(['/', '@']).next().unwrap_or("").to_string();
                self.set(|c| c.feeds.github = name)
            }
            _ => {}
        }
    }

    /// The colour under the pointer, and the click that takes it.
    pub fn picked(&mut self, p: Option<(smooth_core::color::Color, i32, i32, bool)>) {
        self.shown.picker = None;
        self.dirty |= topic::VIEW;
        let Some((c, x, y, taken)) = p else { return };
        let hex = c.hex();
        if taken {
            self.copy(&hex);
            self.keep(StashKind::Text(hex.clone()));
            self.say(tr("Copied"), &hex);
        } else {
            self.cursor_tip(hex, x, y);
        }
    }

    /// To-dos ticked off before today have done their duty.
    pub fn tidy(&mut self) {
        let today = self.st.today();
        self.st.todos.retain(|t| !(t.done && t.day < today));
        let old = self.st.now - 90 * 86400;
        self.st.own.retain(|e| e.start > old);
    }
}

impl App {
    pub fn organize(&mut self, edit: Edit) {
        let folders = &self.st.cfg.bar.start_folders;
        let initial = match &edit {
            Edit::Create(_, _, s) if s.is_empty() => Some(tr("New folder").to_string()),
            Edit::Rename(id, s) if s.is_empty() => folders.iter().find(|f| &f.id == id).map(|f| f.name.clone()),
            _ => None,
        };
        if let Some(label) = initial {
            self.st.start.naming = Some(edit);
            let mut field = TextBox::new(&label);
            field.select_all();
            self.st.drafts.insert(Field::FolderName, field);
            self.set_field(Some(Field::FolderName));
            self.show_focus(None);
            self.dirty |= topic::VIEW;
            return;
        }
        let mut b = Board::new(&crate::views::start::pinned(&self.st), folders);
        if b.apply(edit) {
            let mut draft = self.st.cfg.clone();
            (draft.bar.start_pins, draft.bar.start_folders) = (Some(b.pins), b.folders);
            if draft.save(&crate::app::file("config.toml")).is_err() {
                self.say(tr("Could not save pins. Try again."), "");
                return;
            }
            self.set(|c| *c = draft);
        }
        self.st.start.naming = None;
        if self.st.folder().is_none() {
            self.st.start.folder = None;
        }
        self.set_field(if self.st.folder().is_some() { None } else { Some(Field::Search) });
        self.show_focus(None);
        self.dirty |= topic::VIEW;
    }
}
