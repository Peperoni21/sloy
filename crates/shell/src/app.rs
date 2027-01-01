//! The program: one thread that waits, hears what happened, changes the state and repaints
//! what the change touched. Between events it sleeps.
use crate::icons::FACE;
use crate::jobs::{self, Link, Loader, Msg};
use crate::overlay::{in_the_middle, Overlay, Panel, Scene, Shown, Side, Slot};
use crate::state::*;
use crate::surface::{Place, Poke, LEAP};
use crate::update::Answer;
use crate::views::{topic, welcome};
use crate::win::{self, Call, Ev};
use smooth_compose::{Bitmap, Gfx};
use smooth_core::agents::{Agent, Phase};
use smooth_core::config::{Agents, BarPart, Config, Edge, Glass, Hide, Island, Seat};
use smooth_core::edit::TextBox;
use smooth_core::i18n::tr;
use smooth_core::release::{Memory, News, Version};
use smooth_core::stash::StashKind;
use smooth_core::store::{self, KeptTimer};
use smooth_core::tray_menu::{self, Foreground, MenuFocus};
use smooth_core::usage::{self, Turn};
use smooth_core::{rect, Rect};
use smooth_motion::Motion;
use smooth_platform as os;
use smooth_platform::{audio, keys, media, net, notify, power, taskbar, tray, util, wins};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};

#[cfg(test)]
mod gesture_tests;
pub mod resources;
mod spaces;
#[cfg(test)]
mod spotify_test;
use windows::core::Result;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Things that happen at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tick {
    MicTimeout,
    DragHover,
    DragRelease,
    FolderPreview,
    Minute,
    InputLanguage,
    Mods,
    Second,
    Stats,
    Resources,
    /// Something the pill shows has run out.
    Pill,
    PillEdge,
    Windows,
    /// Is anything covering a screen?
    Look,
    Cover,
    Tip,
    /// The pointer left a preview.
    Unhover,
    /// Nothing has come of what was started.
    Passing,
    /// Put what was chosen where the user was writing.
    Paste,
    /// The picture of a screenshot reaches the pill.
    Land,
    /// What is being dragged hangs straight again.
    Level,
    Reveal,
    /// Is the window on the pointer still wanted there?
    Haul,
    /// Icons of what is being started hop again.
    Hop,
    Switcher,
    Apps,
    Files,
    Towns,
    Rescan,
    Weather,
    Calendars,
    Github,
    Limits,
    Agents,
    /// Is there a new version?
    Update,
    /// What an update has left behind can go.
    Clean,
    Save,
    Restyle,
    Display,
    GameStart,
    Music,
    MusicLight,
    Spotify,
    ModWeb,
    ModPrime,
    MusicHover,
    MusicPrime,
    MusicCool,
    MusicFold,
    MusicRestore,
    Space,
    SetupAnimation,
    Trim,
    /// The second click of a double click on a tray icon did not come.
    TrayClick,
    /// Give a tray app time to take focus or finish exiting.
    TrayMenu,
}

struct TrayMenu {
    window: isize,
    pid: u32,
    input: isize,
    focus: MenuFocus,
}

/// After this many failures the taskbar comes back while we keep trying.
const GIVE_BACK: u32 = 3;
/// How long a login code is offered.
const CODE: Duration = Duration::from_secs(45);
/// How often to look for a new version, in milliseconds.
const LOOK: u64 = 6 * 60 * 60_000;

/// What must be written to disk.
#[derive(Default)]
pub struct Unsaved {
    pub config: bool,
    pub todos: bool,
    pub own: bool,
    pub stash: bool,
    pub screen: bool,
}

/// Something is being started. Until its window comes, the keyboard stays where it was, and that may be
/// with us. Windows lets the new window have it only sometimes: not after the next key, and that is
/// already the release of Enter; and not if a program hands the work to a copy that is running, as browsers do.
struct Passing {
    /// Who had the keyboard at the start, and who gets it back if nothing comes.
    holder: isize,
    before: isize,
    before_pid: u32,
    /// The windows that were open then.
    known: Vec<isize>,
}

pub struct Services {
    pub audio: Sender<audio::Cmd>,
    pub media: Sender<media::Cmd>,
    pub net: Sender<net::Cmd>,
    pub notes: Sender<notify::Cmd>,
    pub light: Sender<power::Cmd>,
    pub stats: Sender<(os::stats::Measures, bool)>,
    pub clips: Sender<()>,
    pub loader: Loader,
}

/// How it was started.
#[derive(Clone, Copy, Default)]
pub struct Run {
    /// Beside the Windows taskbar: no keys taken, nothing hidden.
    pub trial: bool,
    /// Never take the keyboard; for automatic checks.
    pub hands_off: bool,
    /// Only on these screens: the first is bit 0. None of them means whatever the settings say.
    pub screens: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Game {
    Cs2,
    Other,
}

pub struct App {
    pub gfx: Rc<Gfx>,
    pub st: State,
    pub motion: Motion,
    pub run: Run,
    pub link: Link,
    rx: Receiver<Msg>,
    host: isize,
    pub to: Services,
    pub screens: Vec<Overlay>,
    pub shown: Shown,
    pub music: crate::music::Music,
    pub spotify: crate::music::spotify::Host,
    pub web_panel: crate::music::Music,
    pub pinned_web: HashMap<u16, crate::music::Music>,
    pub music_fold: Option<crate::music::fold::Fold>,
    pub dirty: u32,
    timers: Vec<(Tick, Instant)>,
    pub unsaved: Unsaved,
    lister: wins::Lister,
    space_restore: Option<spaces::Restore>,
    walls: HashMap<isize, Rc<Bitmap>>,
    wall_request: u64,
    /// How full each limit was at the last look: account, limit, length.
    used_up: HashMap<(String, String, i64), f32>,
    /// When T3 Code last wrote something.
    agents_at: Option<(u64, std::time::SystemTime)>,
    // The pointer and the keyboard.
    input_language_id: Option<u16>,
    pub hover: Option<(isize, Slot, Option<Place>)>,
    /// Where it is, on which input window.
    pub pointer: Option<(isize, f32, f32)>,
    /// Where the last event had it, on the desktop.
    pub last: (i32, i32),
    /// Cursor position when the switcher opened; hover selection waits until it moves.
    pub switch_cursor: Option<(i32, i32)>,
    /// Parts of a wheel step not used yet.
    pub turned: i32,
    pub wheel_app: Option<String>,
    pub grab: crate::input::Grab,
    pub focus_tray: bool,
    pub focus: Option<(isize, Slot, Place)>,
    /// What the place with the focus is called.
    pub focus_name: String,
    /// The panel was opened by pointing, so it leaves with the pointer and never takes the keyboard.
    pub soft: bool,
    /// Whose keyboard it was before a panel took it.
    before: isize,
    before_pid: u32,
    /// Full-screen CS2 hands focus to another app while it minimises.
    pending_start: Option<(isize, Instant)>,
    active: bool,
    tray_menu: Option<TrayMenu>,
    passing: Option<Passing>,
    // The world outside.
    /// Screens covered by something that is full screen, and those where a window reaches the bar.
    pub covered: Vec<isize>,
    reached: Vec<isize>,
    /// The screen where the pointer called the bar back.
    pub revealed: Option<isize>,
    pub game: Option<Game>,
    visible: bool,
    listening: bool,
    sampling: os::stats::Measures,
    used: (String, i64),
    /// The last notification shown, and when.
    said: (String, Instant),
    /// How many times in a row the screens could not be set up.
    failed: u32,
    pub tray_click: Option<(usize, Instant)>,
    /// Apps being started, how many windows each had before, and how many hops are left.
    starting: Vec<(String, usize, u32)>,
    pub switch_all: Vec<isize>,
    // What was copied; see `clips`.
    pub pasting: Option<crate::clips::Pasting>,
    pub flight: Option<crate::clips::Flight>,
    pub shots: smooth_core::stash::ShotOffers,
    /// The last version of a screenshot that is being drawn on.
    pub sketch: Option<u64>,
    /// What is being dragged into another program.
    pub taking: Option<crate::clips::Taking>,
    /// Bring what is selected into view after the next painting.
    pub reveal: bool,
    apps_at: Option<Instant>,
    /// How long to wait before each further look at them, the next one last.
    apps_again: Vec<u64>,
    /// About updates, from one run to the next.
    memory: Memory,
    /// The pins the order of the apps was made for.
    pins_were: Vec<String>,
    quit: bool,
}

pub fn file(name: &str) -> PathBuf {
    util::data_dir().join(name)
}

impl App {
    pub fn new(run: Run) -> Result<App> {
        let _ = std::fs::create_dir_all(util::data_dir());
        let mut cfg = Config::load_desktop(&file("config.toml"));
        if !run.trial && util::home_override().is_none() {
            if let Ok(exe) = std::env::current_exe() {
                cfg.apply_liquid_preset(&file("config.toml"), &exe.with_file_name("liquid-preset.toml"));
            }
        }
        let look = util::system_look();
        win::register()?;
        let host = win::host()?;
        let (link, rx) = Link::new(host);
        let gfx = Gfx::new()?;
        gfx.shared.set_family(&cfg.look.font);
        let mut st = State::new(cfg, look);
        st.user = util::user_name();
        st.todos = store::load(&file("todos.json"));
        st.own = store::load(&file("events.json"));
        st.stash = store::load(&file("stash.json"));
        st.screen = store::load(&file("screen.json"));
        st.battery = power::battery();
        st.claude_ready = crate::install::claude_ready();
        st.autostart = crate::install::autostart();
        let to = Services {
            audio: audio::start(link.post(Msg::Sound), link.post(Msg::Mic)),
            media: media::start(link.post(Msg::Players)),
            net: net::start(link.post(Msg::Net)),
            notes: notify::start(link.post(Msg::Notes)),
            light: power::brightness(link.post(Msg::Screens)),
            stats: jobs::stats(&link),
            clips: jobs::clips(&link),
            loader: Loader::new(&link),
        };
        let mut a = App {
            gfx,
            st,
            motion: Motion::default(),
            run,
            link,
            rx,
            host,
            to,
            screens: vec![],
            shown: Shown::default(),
            music: crate::music::Music::default(),
            spotify: Default::default(),
            web_panel: Default::default(),
            pinned_web: HashMap::new(),
            music_fold: None,
            dirty: topic::ALL,
            timers: vec![],
            unsaved: Unsaved::default(),
            lister: wins::Lister::default(),
            space_restore: None,
            walls: HashMap::new(),
            wall_request: 0,
            used_up: HashMap::new(),
            agents_at: None,
            input_language_id: None,
            hover: None,
            pointer: None,
            last: (0, 0),
            switch_cursor: None,
            turned: 0,
            wheel_app: None,
            grab: crate::input::Grab::None,
            focus_tray: false,
            focus: None,
            focus_name: String::new(),
            soft: false,
            before: 0,
            before_pid: 0,
            pending_start: None,
            passing: None,
            active: false,
            tray_menu: None,
            covered: vec![],
            reached: vec![],
            revealed: None,
            game: None,
            visible: true,
            listening: false,
            sampling: Default::default(),
            used: (String::new(), util::now()),
            said: (String::new(), Instant::now()),
            failed: 0,
            tray_click: None,
            starting: vec![],
            switch_all: vec![],
            pasting: None,
            flight: None,
            shots: Default::default(),
            sketch: None,
            taking: None,
            reveal: false,
            apps_at: None,
            apps_again: vec![],
            memory: store::load(&crate::update::memory_file()),
            pins_were: vec![],
            quit: false,
        };
        if a.st.cfg.alerts.bluetooth_low {
            let _ = a.to.net.send(net::Cmd::ChargeAlerts(true));
        }
        a.load_mods();
        a.tidy();
        if a.st.stash.forget_codes() {
            a.unsaved.stash = true;
            a.after(Tick::Save, 1000);
        }
        a.look();
        a.windows();
        a.build()?;
        a.take_over();
        // Everything else arrives while the bar is already there.
        wins::watch(a.link.post(Msg::Windows));
        os::privacy::watch(a.link.post(Msg::InUse));
        os::apps::watch(a.link.post(|()| Msg::AppsChanged));
        a.refresh_apps();
        a.wallpaper();
        a.power();
        let now = Instant::now();
        for t in [Tick::Minute, Tick::Weather, Tick::Calendars, Tick::Github, Tick::Limits, Tick::Agents, Tick::Look] {
            a.at(t, now);
        }
        a.arrived();
        if !a.st.cfg.general.setup_complete && !run.hands_off {
            a.open(What::Welcome(SetupStep::Splash), None, None);
        }
        Ok(a)
    }

    // Time.

    /// Do this at `when`; an earlier appointment is kept.
    pub fn at(&mut self, t: Tick, when: Instant) {
        match self.timers.iter_mut().find(|x| x.0 == t) {
            Some(x) => x.1 = x.1.min(when),
            None => self.timers.push((t, when)),
        }
    }
    pub fn after(&mut self, t: Tick, ms: u64) {
        self.at(t, Instant::now() + Duration::from_millis(ms));
    }
    /// Do this `ms` from now, however often it was asked for before.
    pub fn later(&mut self, t: Tick, ms: u64) {
        self.cancel(t);
        self.after(t, ms);
    }
    pub fn cancel(&mut self, t: Tick) {
        self.timers.retain(|x| x.0 != t);
    }
    pub fn waiting(&self, t: Tick) -> bool {
        self.timers.iter().any(|x| x.0 == t)
    }

    pub fn main_loop(&mut self) {
        let clock = crate::frame_clock::FrameClock::new(self.host);
        let mut cue = self.st.cfg.general.startup_sound && !self.run.hands_off && self.panel() != Some(&What::Welcome(SetupStep::Splash));
        while !self.quit {
            let next = self.settle();
            if std::mem::take(&mut cue) {
                crate::brand::play(crate::brand::Cue::Start);
            }
            // The compositor sends what was changed from inside `GetMessageW`. Waiting in any
            // other way, however similar, leaves its changes lying around until something else happens.
            unsafe {
                let mut m = MSG::default();
                let due = next.is_some_and(|t| t <= Instant::now());
                if !due {
                    clock.arm(next);
                    if !GetMessageW(&mut m, None, 0, 0).as_bool() {
                        self.quit = true;
                    }
                    // Without this the key that wakes us up types nothing.
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    if m.message == WM_QUIT {
                        self.quit = true;
                    }
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
            }
            while let Some(e) = win::next() {
                self.event(e);
            }
            self.link.awake();
            while let Ok(m) = self.rx.try_recv() {
                self.message(m);
            }
            let now = Instant::now();
            let due: Vec<Tick> = self.timers.iter().filter(|t| t.1 <= now).map(|t| t.0).collect();
            for t in due {
                self.cancel(t);
                self.tick(t);
            }
        }
        drop(clock);
        self.leave();
    }

    /// Repaint what changed and find out when something happens next.
    pub(crate) fn settle(&mut self) -> Option<Instant> {
        let recording = self.st.resources.begin_frame();
        if self.dirty != 0 {
            self.aside();
            let dirty = std::mem::take(&mut self.dirty);
            self.refresh(dirty);
            // Start the soundtrack and clock together once the first frame is ready.
            if self.panel() == Some(&What::Welcome(SetupStep::Splash)) && self.st.intro_started.is_none() {
                self.st.intro_started = Some(Instant::now());
                if self.st.cfg.general.startup_sound && !self.run.hands_off {
                    crate::brand::play(crate::brand::Cue::Welcome);
                }
                self.after(Tick::SetupAnimation, 16);
            }
        }
        let now = Instant::now();
        let mut next = None::<Instant>;
        for s in &mut self.screens {
            let pointer = self.pointer.filter(|p| p.0 == s.input && !self.motion.reduced).map(|(_, x, y)| (x * s.scale, y * s.scale));
            if let Some(t) = s.tick(now, &self.st, self.visible && self.game.is_none(), pointer) {
                next = Some(next.map_or(t, |n| n.min(t)));
            }
        }
        let warning = self.screens.iter().find_map(Overlay::liquid_warning);
        if self.st.liquid_warning != warning {
            self.st.liquid_warning = warning;
            if self.shown.showing(&What::Settings(Page::Effects)) || matches!(self.panel(), Some(What::Welcome(SetupStep::Appearance | SetupStep::Panel))) {
                self.dirty |= topic::VIEW;
                next = Some(now);
            }
        }
        self.st.resources.end_frame(recording);
        self.timers.iter().map(|t| t.1).chain(next).min()
    }

    fn refresh(&mut self, dirty: u32) {
        if self.st.device_low.is_some()
            && (!self.st.cfg.alerts.in_pill
                || self.quiet()
                || self.game.is_some()
                || !self.visible
                || self.screens.iter().any(|s| matches!(self.st.pill(s.m.id), Pill::Volume | Pill::Code | Pill::Toast | Pill::Shot)))
        {
            self.st.device_low = None;
            self.dirty |= topic::PILL;
        }
        let focused_source = self.focus.and_then(|(input, slot, p)| {
            let (spot, _) = self.screens.iter().find(|s| s.input == input)?.spot(slot, p)?;
            if let Act::Media(media::Cmd::Select(key)) = spot.act {
                Some(key)
            } else {
                None
            }
        });
        let mut failed = false;
        if self.shown.panel.is_some() {
            self.cancel_music_fold();
        }
        for s in &mut self.screens {
            if self.music_fold.as_ref().is_some_and(|f| f.input == s.input) {
                continue;
            }
            failed |= s.refresh(&self.st, self.motion, &self.shown, dirty).is_err();
        }
        // The graphics device can be taken away at any time: a driver update, a crash, sleep.
        if failed && self.gfx.recover() {
            self.restyle();
            for s in &mut self.screens {
                let _ = s.refresh(&self.st, self.motion, &self.shown, topic::ALL);
            }
        }
        match self.st.locate.take() {
            Some(PanelFocus::Source) if self.panel() == Some(&What::MediaSources) => {
                let mode = self.st.selection;
                self.focus_matching(|act| matches!(act,Act::Media(media::Cmd::Select(k)) if *k==mode));
            }
            Some(PanelFocus::Battery(key)) if self.panel() == Some(&What::Quick(Quick::Bluetooth)) => {
                let key = key.filter(|k| {
                    !matches!(self.st.net.bluetooth_change, Some(net::BluetoothChange::Pending(_))) && self.st.net.devices.iter().filter(|d| d.connected && DeviceRow::of(d) == *k).count() == 1
                });
                self.focus_matching(|act| matches!(act,Act::DeviceInfo(id) if *id==key));
            }
            Some(PanelFocus::Microphone) if self.panel() == Some(&What::Quick(Quick::Sound)) => {
                if self.st.mic.request().is_some() {
                    self.focus_matching(|act| matches!(act, Act::Mic(_)));
                } else {
                    self.focus_matching(|act| matches!(act,Act::Url(v) if v=="ms-settings:privacy-microphone"));
                }
            }
            _ => {}
        }
        if let Some(key) = focused_source {
            self.focus_matching(|act| matches!(act,Act::Media(media::Cmd::Select(k)) if *k==key));
        }
        if let Some(t) = self.screens.iter().filter_map(Overlay::restore_at).min() {
            self.at(Tick::MusicRestore, t.max(Instant::now() + Duration::from_millis(16)));
        }
        if let Some(y) = self.st.mods.restore.take() {
            if let Some((n, slot)) = self.front() {
                let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.scroll(cx, &s.what, y - s.page.scroll_position()));
            }
        }
        if let Some(id) = self.st.start.restore.take() {
            if let Some((n, slot)) = self.front() {
                let scroll = self.st.start.scroll;
                let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.scroll(cx, &s.what, scroll - s.page.scroll_position()));
                let place = self.screens[n]
                    .surface(slot)
                    .and_then(|s| s.page.order().into_iter().find(|p| matches!(s.page.spot(*p).map(|s|&s.act),Some(Act::StartTile(smooth_core::start::StartTile::Folder(key))) if key==&id)));
                if let Some(p) = place {
                    self.show_focus(Some((self.screens[n].input, slot, p)));
                }
            }
        }
        self.sync_music();
        self.sync_mod_panels();
        self.sync_mod_web();
        for screen in &mut self.screens {
            screen.release_empty_desktop();
        }
        let wanted: Vec<String> = self.st.wanted.borrow_mut().drain().collect();
        self.take_off();
        if std::mem::take(&mut self.reveal) {
            if let Some((n, slot)) = self.front() {
                let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| {
                    let what = s.what.clone();
                    s.page.reveal(cx, &what)
                });
            }
        }
        if !wanted.is_empty() {
            self.thin_out();
        }
        for k in wanted {
            // Remember that it is on its way, or it would be asked for with every repaint.
            if self.st.icons.borrow_mut().insert(k.clone(), None).is_none() {
                self.to.loader.load(k);
            }
        }
        self.check_focus();
        self.demand();
        crate::uia::publish(self);
    }

    fn measures(&self) -> os::stats::Measures {
        let visible = |i| self.shown.showing(&What::Widget(i)) || self.visible && self.game.is_none() && self.screens.iter().any(|s| s.side.shows(i) && s.island(i).is_some());
        let disks = visible(Island::Disk);
        let disk_activity = disks
            && (self.screens.iter().any(|s| s.side.shows(Island::Disk) && s.island(Island::Disk).is_some() && self.st.bar_on(s.m.id).disk == smooth_core::config::DiskShows::Activity)
                || self.shown.showing(&What::Widget(Island::Disk)));
        os::stats::Measures { cpu: visible(Island::Cpu), memory: visible(Island::Memory), disks, disk_activity, network: visible(Island::Network) }
    }

    /// Start and stop whatever costs something, depending on what is on show.
    fn demand(&mut self) {
        let bar = self.visible && self.game.is_none() && self.screens.iter().any(|s| s.side.row());
        // The layout code can be the only thing in Status, so poll even before the first code arrives.
        let preview = self.shown.showing(&What::Settings(Page::Look)) || matches!(self.panel(), Some(What::Welcome(SetupStep::Appearance | SetupStep::Panel)));
        if (preview || bar) && self.screens.iter().any(|s| self.st.bar_island(s.m.id, Island::Status) && self.st.bar_on(s.m.id).shows(BarPart::Language)) {
            if !self.waiting(Tick::InputLanguage) {
                self.after(Tick::InputLanguage, 0);
            }
        } else {
            self.cancel(Tick::InputLanguage);
        }
        let widget = [Island::Cpu, Island::Memory, Island::Disk, Island::Network].iter().any(|i| self.shown.showing(&What::Widget(*i)));
        let want = self.measures();
        let stats = want != os::stats::Measures::default();
        if !stats {
            self.cancel(Tick::Stats);
            if self.sampling != want {
                self.sampling = want;
                let _ = self.to.stats.send((want, false));
            }
        } else if self.sampling != want {
            self.after(Tick::Stats, 0);
        } else if !self.waiting(Tick::Stats) {
            let ms = if widget {
                1000
            } else if want.capacity_only() {
                os::stats::CAPACITY_MS
            } else {
                self.st.cfg.general.resource_mode.counter_ms()
            };
            self.after(Tick::Stats, ms);
        }
        // The second hand: a running timer, or a song that is being looked at.
        let home = self.st.side_by_side || matches!(self.panel(), Some(What::Home(_))) || self.shown.showing(&What::Player);
        let playing = self.st.track.as_ref().is_some_and(|t| t.playing);
        let running = self.st.timer.as_ref().filter(|t| t.paused.is_none()).map(|t| t.left());
        if let Some(left) = running {
            let ms = left.subsec_millis() as u64 + 2;
            self.after(Tick::Second, if ms > 990 || left.is_zero() { 1 } else { ms });
        } else if home && playing {
            self.after(Tick::Second, 1000);
        }
        // When does what the pill shows run out?
        let now = Instant::now();
        let ends = [self.st.device_low.as_ref().map(|d| d.until), self.st.volume_until, self.st.toast.as_ref().map(|t| t.until), self.st.code.as_ref().map(|c| c.until), self.st.shot.map(|s| s.until)];
        if let Some(t) = ends.into_iter().flatten().filter(|t| *t > now).min() {
            self.cancel(Tick::Pill);
            self.at(Tick::Pill, t);
        }
        let dance = self.visible && self.game.is_none() && playing && !self.motion.reduced && self.screens.iter().any(|s| s.has_wave());
        if dance != self.listening {
            self.listening = dance;
            if dance {
                audio::listen(self.link.post(Msg::Levels));
            } else {
                audio::stop_listening();
                for s in &self.screens {
                    s.levels(&[0.0; 5], self.motion.level(true));
                }
            }
        }
    }

    fn tick(&mut self, t: Tick) {
        match t {
            Tick::Resources => self.sample_resources(),
            Tick::Mods => self.poll_mods(),
            Tick::InputLanguage => {
                if let Some(id) = util::input_language_id().filter(|id| Some(*id) != self.input_language_id) {
                    self.input_language_id = Some(id);
                    let code = util::language_code(id);
                    if self.st.input_language != code {
                        self.st.input_language = code;
                        self.dirty |= topic::INPUT_LANGUAGE;
                    }
                }
                self.after(Tick::InputLanguage, 250);
            }
            Tick::Minute => {
                self.st.now = util::local_now();
                self.dirty |= topic::CLOCK | topic::AGENDA;
                self.power();
                self.screen_time();
                self.after(Tick::Minute, (60 - self.st.now.rem_euclid(60)) as u64 * 1000 + 20);
            }
            Tick::Second => {
                if let Some(t) = self.st.timer.as_ref().filter(|t| t.paused.is_none()) {
                    if t.left().is_zero() {
                        self.timer_done();
                    }
                    self.dirty |= topic::TIMER;
                }
                if self.st.side_by_side || matches!(self.panel(), Some(What::Home(_))) || self.shown.showing(&What::Player) {
                    self.dirty |= topic::POSITION;
                }
            }
            Tick::Stats => {
                let top = self.shown.showing(&What::Widget(Island::Memory)) || self.shown.showing(&What::Widget(Island::Cpu));
                let want = self.measures();
                if want != os::stats::Measures::default() {
                    // Rates need two samples, also after a period with hidden counters.
                    let old = std::mem::replace(&mut self.sampling, want);
                    if want.cpu && !old.cpu || want.network && !old.network || want.disk_activity && !old.disk_activity {
                        self.after(Tick::Stats, 250);
                    }
                    let _ = self.to.stats.send((want, top));
                }
            }
            Tick::PillEdge => self.aside(),
            Tick::MicTimeout => {
                if self.st.mic.pending.is_some() {
                    self.st.mic.timeout();
                    self.dirty |= topic::SOUND;
                    let _ = self.to.audio.send(audio::Cmd::MicReset);
                    self.say(tr("Microphone state not confirmed"), "");
                }
            }
            Tick::Pill => {
                let now = Instant::now();
                if self.st.device_low.as_ref().is_some_and(|d| d.until <= now) {
                    self.st.device_low = None;
                }
                if self.st.toast.as_ref().is_some_and(|t| t.until <= now) {
                    self.st.toast = None;
                }
                if self.st.code.as_ref().is_some_and(|c| c.until <= now) {
                    self.st.code = None;
                    if self.soft && self.panel() == Some(&What::Code) {
                        self.close(false);
                    }
                }
                self.shot_expires();
                self.dirty |= topic::PILL | topic::NOTES;
            }
            Tick::Paste => self.go_on_pasting(),
            Tick::Land => self.land(),
            Tick::Level => self.level(),
            Tick::Windows => {
                self.update_tasks(self.lister.list());
                self.look_around();
            }
            Tick::Passing => {
                if let Some(p) = self.passing.take() {
                    let ours = self.screens.iter().any(|s| s.owns_input(p.holder));
                    if ours && wins::foreground() == p.holder && self.shown.panel.is_none() {
                        crate::search::activate_window(p.before, p.before_pid);
                    }
                }
            }
            Tick::Haul => self.haul(),
            Tick::Look => {
                self.look_around();
                self.after(Tick::Look, 2000);
            }
            Tick::Cover if self.owns_taskbar() => {
                taskbar::cover();
                // Explorer may re-show just the secondary bar without a
                // separate show notification after a work-area change.
                self.after(Tick::Cover, 1500);
            }
            Tick::Cover => {}
            Tick::Tip => self.show_tip(),
            Tick::Unhover => {
                if self.soft {
                    self.close(false);
                }
            }
            Tick::Reveal => {
                if let Some(s) = self.screens.iter().find(|s| !s.side.row() && !self.covered.contains(&s.m.id) && self.at_edge(s)) {
                    self.revealed = Some(s.m.id);
                    self.look_around();
                }
            }
            Tick::Hop => self.hop(),
            Tick::Switcher => self.open_switcher(),
            Tick::Apps => {
                self.apps_at = None;
                self.refresh_apps();
                if let Some(ms) = self.apps_again.pop() {
                    self.after(Tick::Apps, ms);
                }
            }
            Tick::DragHover => self.drag_due(),
            Tick::FolderPreview => {
                if self.st.start.target.is_some() {
                    self.st.start.ready = true;
                    self.dirty |= topic::VIEW;
                }
            }
            Tick::Files => {
                let q = self.st.draft(Field::Search).trim().to_string();
                if crate::search::wants_files(&self.st) {
                    jobs::files(&self.link, self.st.query_generation, q);
                }
            }
            Tick::Towns => {
                let q = self.st.draft(Field::Town).trim().to_string();
                if q.chars().count() >= 2 {
                    jobs::towns(&self.link, &q);
                }
            }
            Tick::Rescan => {
                if self.panel() == Some(&What::Quick(Quick::Wifi)) {
                    let _ = self.to.net.send(net::Cmd::Scan);
                    self.after(Tick::Rescan, 10_000);
                }
            }
            Tick::Weather => {
                if let Some(t) = &self.st.cfg.weather.town {
                    jobs::weather(&self.link, t);
                    self.after(Tick::Weather, 30 * 60_000);
                }
            }
            Tick::Calendars => {
                let urls = self.st.cfg.feeds.calendars.clone();
                if !urls.is_empty() {
                    jobs::calendars(&self.link, urls);
                    self.after(Tick::Calendars, 30 * 60_000);
                }
            }
            Tick::Github => {
                if !self.st.cfg.feeds.github.is_empty() {
                    jobs::github(&self.link, &self.st.cfg.feeds.github);
                    self.after(Tick::Github, 60 * 60_000);
                }
            }
            Tick::Limits => {
                jobs::limits(&self.link, &self.st.cfg.ai);
                self.after(Tick::Limits, if self.screens.iter().any(|s| self.st.bar_island(s.m.id, Island::Ai)) { 60_000 } else { 600_000 });
            }
            Tick::Agents if self.st.cfg.alerts.agents != Agents::Off => {
                let now = smooth_platform::agents::root().and_then(|r| smooth_platform::agents::stamp(&r));
                if now != self.agents_at {
                    self.agents_at = now;
                    jobs::agents(&self.link);
                }
                self.after(Tick::Agents, 2000);
            }
            Tick::Agents => {
                (self.agents_at, self.st.agents) = (None, None);
                self.dirty |= topic::APPS | topic::PILL;
            }
            Tick::Update => {
                if self.st.cfg.general.updates {
                    if !self.st.update.busy() && self.st.update.stage != Stage::Looking {
                        crate::update::look(&self.link);
                    }
                    self.after(Tick::Update, LOOK);
                }
            }
            Tick::Clean if self.st.update.busy() => {}
            Tick::Clean => crate::update::clean(),
            Tick::Save => self.save(),
            Tick::Restyle => self.restyle(),
            Tick::Space => self.restore_space(),
            Tick::Display => {
                self.rebuild();
                crate::drop::geometry_ready();
                for s in &mut self.screens {
                    s.mask(&self.st);
                }
            }
            Tick::DragRelease => {
                if crate::drop::wait_for_release() {
                    self.later(Tick::DragRelease, 60);
                }
            }
            Tick::GameStart => self.finish_game_start(),
            Tick::Music => self.sync_music(),
            Tick::Spotify => self.sync_spotify(),
            Tick::ModWeb => self.sync_mod_web(),
            Tick::ModPrime => self.prime_mod(),
            Tick::MusicRestore => self.dirty |= topic::VIEW,
            Tick::SetupAnimation => self.animate_setup(),
            Tick::MusicLight => self.sample_music_light(),
            Tick::MusicHover => self.sample_parked_music(),
            Tick::MusicPrime => self.prime_music(),
            Tick::MusicCool => self.hover_music(false),
            Tick::MusicFold => self.advance_music_fold(),
            Tick::Trim => {
                if self.shown.panel.is_none() {
                    self.st.welcome_art.take();
                    self.st.preview_art.take();
                    self.thin_out();
                    self.gfx.trim();
                    util::give_back();
                }
            }
            Tick::TrayClick => self.tray_click = None,
            Tick::TrayMenu => self.tray_foreground(true),
        }
    }

    // What the system says.

    fn event(&mut self, e: Ev) {
        match e {
            Ev::Active(h, on) => {
                if !self.screens.iter().any(|s| s.owns_input(h)) {
                    return;
                }
                self.active = on;
                if self.tray_menu.is_some() {
                    self.tray_foreground(false);
                    return;
                }
                // On first launch the client may briefly activate its own window
                // before it becomes a child. That focus change is part of opening.
                if !on && self.panel() == Some(&What::Music) && self.st.mods.spotify() && self.spotify.transferring_focus(h) {
                    self.active = true;
                    return;
                }
                // Clicking anywhere else closes what is open.
                if !on && !self.soft && self.shown.panel.is_some() && !matches!(self.panel(), Some(What::Switcher | What::Welcome(_))) {
                    self.close(false);
                } else if !on {
                    self.close_menu();
                }
            }
            Ev::Shell(code, h) => self.shell(code, h),
            Ev::Clipboard => {
                if self.st.cfg.feeds.clipboard {
                    let _ = self.to.clips.send(());
                }
            }
            Ev::Settings(what) => {
                // SPI_SETDESKWALLPAPER
                if what == 0x14 {
                    self.wallpaper();
                }
                let look = util::system_look();
                if look != self.st.look {
                    self.st.look = look;
                    self.look();
                    self.restyle();
                    self.wallpaper();
                }
                self.after(Tick::Display, 400);
            }
            Ev::Palette(id) if self.st.palette_key.accepts(id) && self.visible && self.game.is_none() => {
                if self.panel() == Some(&What::Palette) {
                    self.close(true);
                } else {
                    self.open(What::Palette, Some(self.here()), None);
                }
            }
            Ev::Display => {
                crate::drop::stale();
                self.cancel_drag_hover();
                self.later(Tick::Display, 400);
                self.dirty |= topic::VIEW;
            }
            Ev::Resumed => {
                let _ = self.to.net.send(net::Cmd::ScanBluetooth);
                self.st.mic.timeout();
                self.dirty |= topic::SOUND;
                let _ = self.to.audio.send(audio::Cmd::MicReset);
                self.sync_palette();
                self.after(Tick::Display, 800);
                self.after(Tick::Minute, 0);
                for t in [Tick::Weather, Tick::Calendars, Tick::Github] {
                    self.later(t, 8000);
                }
                let _ = self.to.net.send(net::Cmd::Refresh);
            }
            Ev::Visible(on) => {
                if !on {
                    if self.panel() == Some(&What::Welcome(SetupStep::SignIn)) {
                        self.open(What::Welcome(SetupStep::Music), None, None);
                    } else if self.panel() == Some(&What::Music) {
                        self.close(false);
                    }
                }
                self.screen_time();
                if !on {
                    self.cancel_drag_hover();
                    if self.soft {
                        self.close(false);
                    }
                }
                self.visible = on;
                if !on && self.st.palette {
                    self.close(false);
                }
                self.sync_palette();
                self.dirty |= topic::CLOCK;
            }
            Ev::Power => self.power(),
            Ev::Explorer => {
                // A new taskbar knows nothing about the old one, nor about our strips.
                if self.owns_taskbar() {
                    taskbar::begin_layout_change();
                    for s in &mut self.screens {
                        s.forget_strip();
                    }
                    self.reserve();
                    taskbar::end_layout_change();
                    self.after(Tick::Cover, 1500);
                }
            }
            Ev::Ending => {
                self.screen_time();
                self.save();
            }
            Ev::Call(Call::Quit) => self.quit(),
            Ev::Call(Call::Setup) => self.open(What::Welcome(SetupStep::Splash), None, None),
            Ev::HideMusic if self.panel() == Some(&What::Music) => self.close(true),
            Ev::HideMusic if self.panel() == Some(&What::Welcome(SetupStep::SignIn)) => self.open(What::Welcome(SetupStep::Music), None, None),
            Ev::HideMusic => {}
            Ev::MusicChanged => self.music_changed(),
            Ev::MusicFrame => self.music_frame_ready(),
            Ev::ModWeb(generation, action) => self.mod_web_event(generation, action),
            Ev::Call(Call::Show) => {
                let what = match self.panel() {
                    Some(What::Welcome(step)) => What::Welcome(*step),
                    _ => What::Settings(Page::Overview),
                };
                self.open(what, None, None);
            }
            Ev::StashDrop(h, at, files, text) => {
                self.cancel_drag_hover();
                self.dropped(h, at, files, text);
            }
            Ev::Drag(h, gesture, kind, at) => {
                if self.visible && self.game.is_none() && !(kind == crate::drop::Kind::Files && self.st.cfg.general.drag_hover_windows && self.file_hover(h, gesture, at)) {
                    self.dragged(h, at);
                }
            }
            Ev::Ask(h, n, a) => self.asked(h, n, a),
            e => self.input(e),
        }
    }

    fn shell(&mut self, code: u32, h: isize) {
        const ACTIVATED: [u32; 2] = [4, 0x8004];
        const FLASH: u32 = 0x8006;
        if code == FLASH && self.pass_to(h) {
            return;
        }
        if code == FLASH {
            if h != self.st.active && self.st.attention.insert(h) {
                self.dirty |= topic::APPS;
                if let Some(id) = self.st.owner.get(&h).cloned() {
                    self.poke(&id, Poke::Hop(LEAP));
                }
            }
            return;
        }
        if ACTIVATED.contains(&code) {
            self.activated();
            for s in &self.screens {
                // A tray app's own popup must be free to appear over Quick settings.
                if !self.tray_menu.as_ref().is_some_and(|menu| menu.input == s.input) {
                    s.raise();
                }
            }
        }
        self.after(Tick::Windows, 40);
    }
    /// Something is about to be started: its window is to have the keyboard.
    pub fn expect(&mut self) {
        let known = self.st.wins.iter().filter(|w| !w.minimized).map(|w| w.hwnd).collect();
        let holder = wins::foreground();
        self.passing = Some(Passing { holder, before: self.before, before_pid: self.before_pid, known });
        // Started from the bar, the keyboard is with another program, where somebody may go on typing.
        let ours = self.screens.iter().any(|s| s.owns_input(holder));
        self.later(Tick::Passing, if ours { 15_000 } else { 5000 });
        wins::let_forward();
    }
    /// This is the window that was started, or one that wants to come forward and may not.
    fn pass_to(&mut self, h: isize) -> bool {
        let Some(p) = self.passing.take() else { return false };
        self.cancel(Tick::Passing);
        // Somebody else has the keyboard by now, most likely the right one.
        let still = wins::foreground() == p.holder && h != p.holder;
        if still {
            wins::activate(h);
        }
        still
    }
    /// Let the icon of an app feel something, wherever it can be seen.
    pub fn poke(&mut self, id: &str, p: Poke) {
        for s in self.screens.iter_mut().filter(|s| s.side.row()) {
            let _ = s.with(&self.st, self.motion, Slot::Bar(Island::Apps), |cx, s| s.page.poke(cx, id, p));
        }
    }
    /// The icon hops until the app has a new window, or it takes too long.
    pub fn starts(&mut self, id: &str) {
        let had = self.open_windows(id);
        self.starting.retain(|s| s.0 != id);
        // An app that is open already may only come to the front.
        self.starting.push((id.into(), had, if had > 0 { 2 } else { 8 }));
        self.later(Tick::Hop, 0);
    }
    fn open_windows(&self, id: &str) -> usize {
        self.st.tasks.iter().find(|t| t.id == id).map_or(0, |t| t.windows.len())
    }
    fn hop(&mut self) {
        let mut list = std::mem::take(&mut self.starting);
        list.retain_mut(|(id, had, left)| {
            let on = *left > 0 && self.open_windows(id) <= *had;
            if on {
                *left -= 1;
                self.poke(id, Poke::Hop(LEAP));
            }
            on
        });
        self.starting = list;
        let time = self.motion.hop();
        if !self.starting.is_empty() && !time.is_zero() {
            self.after(Tick::Hop, time.as_millis() as u64 + 40);
        }
    }
    /// Another window came to the front.
    fn activated(&mut self) {
        let h = wins::root_owner(wins::foreground());
        if self.screens.iter().any(|s| s.owns_input(h)) || h == 0 {
            return;
        }
        if self.st.active != h {
            self.screen_time();
            self.st.active = h;
            self.st.attention.remove(&h);
            self.dirty |= topic::APPS;
        }
        self.used.0 = self.st.owner.get(&h).cloned().unwrap_or_default();
    }

    pub fn message(&mut self, m: Msg) {
        let st = &mut self.st;
        match m {
            Msg::Key(k) => self.key(k),
            Msg::Spotify(id, result) => self.spotify_ready(id, result),
            Msg::ResourceSample(at, sample) => self.resource_sample(at, sample),
            Msg::Players(snapshot) => {
                let changed = st.media_target != snapshot.target.unwrap_or_default() || st.selection != snapshot.selection;
                if changed || st.players != snapshot.players {
                    let can_toggle = st.player_can_toggle();
                    let empty = st.players.is_empty();
                    st.players = snapshot.players;
                    st.media_target = snapshot.target.unwrap_or_default();
                    st.selection = snapshot.selection;
                    if can_toggle != st.player_can_toggle() || empty != st.players.is_empty() {
                        self.dirty |= topic::MEDIA;
                    }
                    self.dirty |= topic::PLAYERS;
                }
                if changed || snapshot.rejected || st.track != snapshot.track {
                    self.message(Msg::Track(snapshot.track));
                }
                if snapshot.rejected {
                    self.say(tr("Player did not accept the command"), "");
                }
            }
            Msg::Track(t) => {
                let new = t.as_ref().and_then(|t| t.cover.clone());
                match new {
                    Some(p) => {
                        if !st.cover.as_ref().is_some_and(|c| std::sync::Arc::ptr_eq(&c.0, &p)) {
                            let tint = smooth_core::color::accent(&p.rgba());
                            st.cover = Some((p.clone(), Bitmap::new(p.w, p.h, p.bgra.clone()), tint));
                        }
                    }
                    None => st.cover = None,
                }
                st.track = t;
                self.mods_media();
                self.check_music_idle();
                self.dirty |= topic::MEDIA;
            }
            Msg::Levels(v) => {
                st.levels = v;
                for s in self.screens.iter().filter(|s| s.has_wave()) {
                    s.levels(&v, self.motion.level(false));
                }
            }
            Msg::Mic((state, reply)) => {
                let failed = st.mic.update(state, reply);
                if st.mic.pending.is_none() {
                    self.cancel(Tick::MicTimeout);
                }
                self.dirty |= topic::SOUND;
                if failed {
                    self.say(tr("Microphone state not confirmed"), "");
                }
            }
            Msg::Sound(mut s) => {
                if let Some(adjusted) = s.adjusted.take() {
                    st.volume_of = Some(adjusted);
                    st.volume_until = Some(Instant::now() + Duration::from_millis(1500));
                    self.dirty |= topic::PILL;
                }
                // While a slider is being dragged it knows better.
                let mine = matches!(&self.grab, crate::input::Grab::Slide(Slide::Volume | Slide::PlayerVolume | Slide::App(_), ..));
                if !mine && st.sound != s {
                    st.sound = s;
                    self.dirty |= topic::SOUND;
                }
            }
            Msg::Net(n) => self.network(n),
            Msg::Screens(v) => {
                if !matches!(&self.grab, crate::input::Grab::Slide(Slide::Brightness(_), ..)) {
                    st.screens = v;
                    self.dirty |= topic::SOUND;
                }
            }
            Msg::InUse(v) => {
                st.in_use = v;
                self.dirty |= topic::PRIVACY;
            }
            Msg::Notes(e) => self.notes(e),
            Msg::Tray(e) => self.tray(e),
            Msg::Windows(wins::Change::List) => self.after(Tick::Windows, 40),
            Msg::Windows(wins::Change::Foreground) => {
                self.tray_foreground(false);
                if self.waiting(Tick::InputLanguage) {
                    self.after(Tick::InputLanguage, 0);
                }
                self.after(Tick::Windows, 40);
            }
            Msg::Windows(wins::Change::Moved) => self.after(Tick::Look, 60),
            Msg::Windows(wins::Change::Taskbar) => {
                if !self.run.trial {
                    taskbar::cover();
                    self.after(Tick::Cover, 300);
                }
            }
            Msg::Stats(want, s, top) => {
                if want.cpu {
                    self.dirty |= topic::CPU;
                    st.stats.cpu = s.cpu;
                    st.cpu.push_back(s.cpu);
                    if st.cpu.len() > 60 {
                        st.cpu.pop_front();
                    }
                }
                if want.network {
                    self.dirty |= topic::TRAFFIC;
                    (st.stats.down, st.stats.up) = (s.down, s.up);
                    st.traffic.push_back((s.down as f32, s.up as f32));
                    if st.traffic.len() > 60 {
                        st.traffic.pop_front();
                    }
                }
                if want.memory {
                    if top.is_some() || (st.stats.mem_total, st.stats.mem_used) != (s.mem_total, s.mem_used) {
                        self.dirty |= topic::MEMORY;
                    }
                    (st.stats.mem_total, st.stats.mem_used) = (s.mem_total, s.mem_used);
                }
                if want.disks {
                    // A free-space badge does not change just because the disk is busy.
                    let space = |d: &os::stats::Disk| (d.letter, d.total, d.free);
                    let details = self.shown.showing(&What::Widget(Island::Disk));
                    let changed = if details || self.sampling.disk_activity { s.disks != st.stats.disks } else { s.disks.first().map(space) != st.stats.disks.first().map(space) };
                    if changed {
                        self.dirty |= topic::DISKS;
                    }
                    st.stats.disks = s.disks;
                }
                if let Some(t) = top {
                    st.top = t;
                }
                if self.dirty == 0 {
                    self.demand();
                }
            }
            Msg::Copied(c) => self.copied(c),
            Msg::Dragged => self.drag_on(),
            Msg::Taken(yes) => self.taken(yes),
            Msg::Icon(k, p) => {
                // Whatever is still in use will be asked for again.
                if st.icons.borrow().len() > 500 {
                    st.icons.borrow_mut().retain(|k, _| k.starts_with("tray:"));
                }
                st.icons.borrow_mut().insert(k, p.map(|p| Bitmap::new(p.w, p.h, p.bgra)));
                self.dirty |= topic::ICONS;
            }
            Msg::Apps(v) => {
                if st.apps == v {
                    return;
                }
                let gone: Vec<String> = st.apps.iter().map(|a| a.id.clone()).filter(|id| !v.iter().any(|a| a.id == *id)).collect();
                if !gone.is_empty() {
                    let mut icons = st.icons.borrow_mut();
                    for id in &gone {
                        icons.remove(id);
                    }
                    self.dirty |= topic::ICONS;
                }
                st.apps = v;
                self.mend_pins();
                self.windows();
                self.refresh_search();
                self.dirty |= topic::APPS | topic::SEARCH;
            }
            Msg::AppsChanged => {
                self.apps_changed(1200);
            }
            Msg::Uninstalled(_, name, Err(e)) => self.say(&format!("{}: {name}", tr("That did not work")), &e),
            Msg::Uninstalled(id, name, Ok(())) => {
                st.apps.retain(|a| a.id != id);
                st.icons.borrow_mut().remove(&id);
                let start = st.cfg.bar.start_pins.clone().filter(|v| v.contains(&id));
                let bar = Some(st.pins().to_vec()).filter(|v| v.contains(&id));
                if start.is_some() || bar.is_some() {
                    let without = |v: Vec<String>| v.into_iter().filter(|p| *p != id).collect::<Vec<_>>();
                    let (start, bar) = (start.map(without), bar.map(without));
                    self.set(|c| {
                        c.bar.start_pins = start.or(c.bar.start_pins.take());
                        c.bar.pins = bar.or(c.bar.pins.take());
                    });
                }
                self.windows();
                self.refresh_search();
                self.dirty |= topic::APPS | topic::SEARCH | topic::ICONS;
                // Its shortcut may go a moment later, so rescan once it has settled.
                self.apps_changed(2000);
                self.say(&tr("{} is uninstalled").replace("{}", &name), "");
            }
            Msg::Pins(v) => {
                st.taskbar_pins = v.iter().map(|p| p.id.clone()).collect();
                st.shortcuts = v;
                self.mend_pins();
                self.windows();
            }
            Msg::Name(exe, name) => {
                st.names.insert(exe, name);
                self.dirty |= topic::APPS | topic::STATS;
            }
            Msg::Recent(v) => {
                st.recent = v;
                self.dirty |= topic::SEARCH;
            }
            Msg::Files(generation, q, v) => {
                if crate::search::receive(st, generation, &q, &v) {
                    if self.shown.menu.is_none() {
                        self.show_focus(None);
                    }
                    self.dirty |= topic::SEARCH;
                }
            }
            Msg::Weather(w) => match w {
                Some(w) => {
                    st.weather = Some(w);
                    self.dirty |= topic::WEATHER;
                }
                // Perhaps there is no network yet.
                None => self.later(Tick::Weather, 60_000),
            },
            Msg::Towns(v) => {
                st.towns = v;
                self.dirty |= topic::VIEW;
            }
            Msg::Events(v) => {
                st.events = v;
                self.dirty |= topic::AGENDA;
            }
            Msg::Github(v) => {
                st.github = v;
                self.dirty |= topic::GITHUB;
            }
            Msg::Limits(accounts, found) => {
                if st.accounts != accounts || st.found != found {
                    (st.accounts, st.found) = (accounts, found);
                    self.dirty |= topic::LIMITS;
                }
                self.limits();
            }
            Msg::Release(a) => self.newest(a),
            Msg::Fetched(v) => {
                if st.update.busy() {
                    st.update.stage = Stage::Fetching(v);
                    self.dirty |= topic::UPDATE;
                }
            }
            Msg::Updated(result, automatic) => {
                self.dirty |= topic::UPDATE;
                if automatic && !st.cfg.general.auto_update {
                    crate::update::cancel();
                    st.update.stage = Stage::Rest;
                    return;
                }
                let result = result.and_then(|()| match st.update.newer() {
                    Some(r) if !automatic => crate::update::restart(r.version, self.run.trial),
                    _ => Ok(()),
                });
                if let Err(e) = result {
                    if !automatic && self.panel() != Some(&What::Update) {
                        self.say(tr("That did not work"), &e);
                    }
                    self.st.update.stage = Stage::Failed(e);
                } else if automatic {
                    st.update.stage = Stage::Downloaded;
                } else {
                    st.update.stage = Stage::Ready;
                    self.keep_timer();
                    self.quit();
                }
            }
            Msg::Agents(now) => {
                if now != st.agents {
                    self.agents(now);
                }
            }
            Msg::Wallpaper(serial, small, accent, backgrounds) => {
                if serial != self.wall_request {
                    return;
                }
                st.wallpaper = Some(Bitmap::new(small.w, small.h, small.bgra));
                self.walls = backgrounds.into_iter().map(|(id, p)| (id, Bitmap::new(p.w, p.h, p.bgra))).collect();
                let accent = accent.unwrap_or(smooth_core::color::rgb(0x7aa2f7));
                let glass = !self.walls.is_empty();
                if accent != st.accent || glass {
                    st.accent = accent;
                    self.look();
                    self.restyle();
                }
                self.dirty |= topic::WALL;
            }
            Msg::Wallpapers(v) => {
                st.wallpapers = v;
                self.dirty |= topic::WALL;
            }
            Msg::ModZip(op, result) => {
                let r = &mut self.st.mods;
                if r.checking.is_some() && r.operation == op {
                    r.checking = None;
                    r.new_layout();
                    match result {
                        Some(Ok(c)) => {
                            r.candidate = Some(c);
                            r.restore = Some(0.);
                        }
                        Some(Err(e)) => {
                            r.notice = Some(e);
                            r.restore = Some(0.);
                        }
                        None => r.restore = Some(r.scroll),
                    }
                    self.show_focus(None);
                    self.dirty |= topic::VIEW;
                }
            }
            Msg::ChosenIcon(id, path) => self.set(move |c| {
                c.bar.icons.insert(id.clone(), path.clone());
            }),
            Msg::Picked(p) => self.picked(p),
        }
    }

    // The desktop around.

    /// Everything about how it looks: language, colours, motion.
    pub fn look(&mut self) {
        self.motion = self.st.apply_look();
    }
    /// Without transparency in Windows there is nothing to blur.
    fn solid(&self) -> bool {
        !self.st.look.transparency || self.st.material() == Glass::Solid
    }
    fn wallpaper_glass(&self) -> bool {
        matches!(self.st.material(), Glass::Wallpaper | Glass::Liquid) || (self.st.material() == Glass::Live && !util::win11())
    }
    pub fn restyle(&mut self) {
        self.cancel_music_fold();
        let solid = self.solid();
        let use_wall = self.wallpaper_glass();
        for s in &mut self.screens {
            let wall = self.walls.get(&s.m.id).filter(|_| use_wall);
            let _ = s.restyle(&self.st, self.motion, solid, wall);
        }
        self.dirty = topic::ALL;
    }
    pub fn wallpaper(&mut self) {
        self.wall_request += 1;
        let mode = self.st.material();
        let v = if !self.solid() && self.wallpaper_glass() { self.screens.iter().map(|s| (s.m.id, s.m.x, s.m.y, s.m.w, s.m.h)).collect() } else { vec![] };
        let main = self.screens.first().map_or((0, 0), |s| (s.m.x + s.m.w / 2, s.m.y + s.m.h / 2));
        jobs::wallpaper(&self.link, main, v, self.wall_request, mode == Glass::Liquid);
    }

    fn monitors(&mut self) -> Vec<util::Monitor> {
        let all = util::monitors();
        let keys: Vec<_> = all.iter().map(|m| util::display_key(&m.name)).collect();
        let mask = match self.run.screens {
            0 => self.st.cfg.bar.screen_mask(&keys),
            bits => (0..all.len()).map(|n| n < 32 && bits & (1 << n) != 0).collect(),
        };
        let displays: Vec<_> = all.into_iter().zip(keys).zip(mask).map(|((monitor, key), enabled)| BarDisplay { refresh_hz: power::refresh_hz(&monitor.name), monitor, key, enabled }).collect();
        if self.st.displays != displays {
            if self.st.editing_display.as_ref().is_some_and(|key| !displays.iter().any(|d| d.key == *key)) {
                self.st.editing_display = None;
            }
            self.st.displays = displays;
            self.dirty |= topic::VIEW | topic::APPS;
        }
        self.st.displays.iter().filter(|d| d.enabled).map(|d| d.monitor.clone()).collect()
    }
    fn build(&mut self) -> Result<()> {
        self.screens.clear();
        for m in self.monitors() {
            self.screens.push(Overlay::new(&self.gfx, &self.st, &m)?);
        }
        for s in &self.screens {
            crate::drop::accept(s.input);
            if self.game.is_some() {
                s.vanish(true);
            }
        }
        self.st.monitor = self.screens.first().map_or(0, |s| s.m.id);
        self.st.main = self.st.monitor;
        self.resize_icons();
        self.restyle();
        Ok(())
    }

    fn resize_icons(&mut self) {
        let px = if self.screens.iter().any(|s| s.scale > 1.55) { 96 } else { 64 };
        if crate::icons::SIZE.swap(px, Relaxed) != px {
            self.st.icons.borrow_mut().retain(|k, _| k.starts_with("tray:"));
        }
    }
    /// Screens came, went or changed size.
    fn rebuild(&mut self) {
        let now = self.monitors();
        // Keep the desktop overlays and their AppBar registrations intact while
        // CS2 temporarily uses another resolution. Check again on focus loss.
        let front = wins::foreground();
        if !self.run.trial && self.st.cfg.games.step_aside && wins::cs2_window(front) {
            if let Some(current) = wins::fullscreen(front).and_then(|id| now.iter().find(|m| m.id == id)) {
                if let Some(old) = self.screens.iter().find(|s| s.m.name == current.name) {
                    wins::align_cs2(front, &old.m, current);
                    return;
                }
            }
        }
        let same = now.len() == self.screens.len() && now.iter().zip(&self.screens).all(|(a, b)| *a == b.m);
        if same {
            if self.gfx.recover() {
                self.restyle();
            }
            return;
        }
        // The shell itself may have started while CS2 owned the display.
        let (before, before_pid) = (self.before, self.before_pid);
        let setup = self.shown.panel.as_ref().filter(|p| matches!(p.what, What::Welcome(_))).cloned();
        let start = self.panel() == Some(&What::Start) && wins::cs2_window(before) && self.screens.iter().any(|s| s.owns_input(front));
        self.start_over();
        if start && !self.screens.is_empty() {
            self.open(What::Start, Some(self.here()), None);
            self.before = before;
            self.before_pid = before_pid;
        } else if let Some(p) = setup.filter(|_| !self.screens.is_empty()) {
            self.open(p.what, Some(p.monitor), None);
        }
        let _ = self.to.light.send(power::Cmd::Refresh);
    }
    fn fit_pins(&mut self, ratio: f32) {
        let Some(main) = self.screens.first() else { return };
        let pins = &mut self.shown.pinned;
        for i in 0..pins.len() {
            let (placed, rest) = pins.split_at_mut(i);
            let p = &mut rest[0];
            let screen = self.screens.iter().find(|s| s.m.id == p.panel.monitor).unwrap_or(main);
            p.panel.monitor = screen.m.id;
            let size = crate::views::size(&self.st, &self.gfx.shared, screen.ctx, &p.panel.what);
            if matches!(p.panel.what, What::Settings(_)) {
                p.rect = crate::layout::settings_rect(&self.st, screen.ctx, size);
                continue;
            }
            let start = crate::layout::popover(&self.st, screen.ctx, p.rect.scale(ratio), size);
            let occupied = placed.iter().filter(|o| o.panel.monitor == screen.m.id).map(|o| o.rect);
            p.rect = crate::layout::detached(&self.st, screen.ctx, start, occupied).unwrap_or(start);
        }
    }

    pub fn start_over(&mut self) {
        self.cancel_drag_hover();
        if matches!(self.panel(), Some(What::Start | What::Palette)) {
            self.close(true);
        }
        self.cancel_music_fold();
        self.spotify.park(self.link_host());
        self.music.hide();
        for web in self.pinned_web.values() {
            web.hide();
        }
        self.cancel_mod_hover();
        self.st.mods.target = None;
        self.drop_mod_web();
        let pinned = std::mem::take(&mut self.shown.pinned);
        self.shown = Shown { pinned, ..Shown::default() };
        (self.hover, self.pointer, self.focus, self.switch_cursor) = (None, None, None, None);
        self.grab = crate::input::Grab::None;
        self.gfx.recover();
        let replacing = self.owns_taskbar() && self.failed < GIVE_BACK;
        if replacing {
            taskbar::begin_layout_change();
            for s in &mut self.screens {
                s.forget_strip();
            }
            taskbar::finish(Duration::from_millis(300));
        }
        if self.build().is_ok() {
            self.fit_pins(1.);
            if self.failed >= GIVE_BACK {
                self.take_over();
            } else {
                self.reserve();
            }
            self.failed = 0;
        } else {
            self.after(Tick::Display, 2000);
            self.failed += 1;
            if self.failed == GIVE_BACK && !self.run.trial {
                // Nothing to show, so nobody should have to do without the real one.
                keys::stop();
                tray::stop();
                taskbar::give_back(Duration::ZERO);
            }
        }
        if replacing {
            taskbar::end_layout_change();
        }
        self.wallpaper();
        self.look_around();
    }

    pub fn sync_palette(&mut self) {
        let enabled = self.desktop_ready() && self.visible && self.game.is_none();
        let host = self.host;
        self.st.palette_key.update(self.st.cfg.search.palette_hotkey.then_some(self.st.cfg.search.palette_shortcut), enabled, |id, on| win::palette_key(host, id, on));
        self.dirty |= topic::VIEW;
    }
    fn take_keys(&mut self) {
        self.sync_palette();
        let g = &self.st.cfg.general;
        let on = self.desktop_ready() && self.game.is_none();
        let start = self.owns_taskbar() && self.game == Some(Game::Cs2) && g.win_key;
        keys::START_ONLY.store(start, Relaxed);
        keys::WIN.store(on && g.win_key, Relaxed);
        keys::ALT_TAB.store(on && g.alt_tab, Relaxed);
        let spaces = if on && g.space_keys { self.st.cfg.spaces.len() as u32 } else { 0 };
        keys::SPACES.store(spaces, Relaxed);
        keys::VOLUME.store(on && g.media_keys, Relaxed);
        // The list of Windows does the job when ours has nothing to show.
        let clips = g.clips_key && self.st.cfg.feeds.clipboard;
        keys::CLIPS.store(on && clips, Relaxed);
        if start || on && (g.win_key || g.alt_tab || g.media_keys || clips || spaces > 0) {
            keys::start(self.link.post(Msg::Key));
        } else {
            keys::stop();
        }
    }

    fn desktop_ready(&self) -> bool {
        !self.run.trial && self.st.cfg.general.desktop_ready()
    }

    fn owns_taskbar(&self) -> bool {
        self.desktop_ready() && self.st.cfg.general.replace_taskbar
    }

    /// Hide the taskbar, take the keys: whatever the settings say.
    pub fn take_over(&mut self) {
        self.take_keys();
        if self.owns_taskbar() {
            taskbar::begin_layout_change();
            self.reserve();
            self.after(Tick::Cover, 500);
            // Better before there is a tray host of ours in between, but not at any price.
            taskbar::finish(Duration::from_millis(300));
            taskbar::end_layout_change();
            tray::start(self.link.post(Msg::Tray));
        } else {
            if self.desktop_ready() {
                self.release_taskbar(Duration::ZERO);
                self.st.tray.clear();
            }
            self.reserve();
        }
    }

    fn release_taskbar(&mut self, timeout: Duration) {
        self.cancel(Tick::Cover);
        tray::stop();
        // ABM_REMOVE needs the original HWND. Wait for Explorer before
        // destroying any of the overlay windows used by the registrations.
        taskbar::begin_layout_change();
        for s in &mut self.screens {
            s.forget_strip();
        }
        taskbar::give_back(Duration::ZERO);
        taskbar::end_layout_change();
        if !timeout.is_zero() {
            taskbar::finish(timeout);
        }
    }
    /// Keep maximised windows off the bar, or keep an eye on whether they reach it.
    fn reserve(&mut self) {
        let c = &self.st.cfg;
        wins::FOLLOW.store(c.bar.hide == Hide::Covered, Relaxed);
        let on = c.bar.reserve_space && c.bar.hide == Hide::Never && self.owns_taskbar();
        let occupied = |id| on && c.bar.order.iter().any(|i| self.st.bar_island(id, *i));
        if self.owns_taskbar() {
            // Explorer has one auto-hide preference for the whole desktop.
            taskbar::hide(self.st.displays.iter().all(|d| occupied(d.monitor.id) && self.st.bar_on(d.monitor.id).edge == Edge::Bottom));
        }
        for s in &mut self.screens {
            s.reserve(&self.st, occupied(s.m.id));
        }
    }

    pub fn refresh_apps(&mut self) {
        if self.apps_at.is_none_or(|t| t.elapsed().as_secs() > 600) {
            self.apps_at = Some(Instant::now());
            jobs::apps(&self.link);
        }
    }
    /// Look at the apps again in `ms`, and twice more: Windows takes some seconds to put a new shortcut into its own
    /// list, or to drop one, and does not say when it has.
    fn apps_changed(&mut self, ms: u64) {
        self.apps_at = None;
        self.apps_again = vec![10_000, 4000];
        self.later(Tick::Apps, ms);
    }
    fn refresh_search(&mut self) {
        if !matches!(self.panel(), Some(What::Start | What::Palette)) {
            return;
        }
        let q = self.st.draft(Field::Search).to_string();
        if q.trim().is_empty() {
            return;
        }
        let next = crate::search::refresh(&self.st, &q, &self.st.results);
        crate::search::replace(&mut self.st, next);
        if self.shown.menu.is_none() {
            self.show_focus(None);
        }
        self.dirty |= topic::SEARCH;
    }

    /// Exchange pins that cannot be started for the apps they stand for.
    fn mend_pins(&mut self) {
        let st = &mut self.st;
        let apps: Vec<(&str, &str)> = st.apps.iter().map(|a| (a.id.as_str(), a.target.as_str())).collect();
        let mend = |v: &[String]| smooth_core::tasks::mend(v, &st.shortcuts, &apps);
        let (bar, start) = (st.cfg.bar.pins.as_deref().map(mend), st.cfg.bar.start_pins.as_deref().map(mend));
        st.taskbar_pins = mend(&st.taskbar_pins);
        let mut folders = st.cfg.bar.start_folders.clone();
        for folder in &mut folders {
            folder.members = mend(&folder.members);
        }
        self.set(|c| (c.bar.pins, c.bar.start_pins, c.bar.start_folders) = (bar, start, folders));
    }

    /// Catalog, shortcut, pin and order changes always require a fresh match.
    pub fn windows(&mut self) {
        let list = self.lister.list();
        self.match_tasks(&list);
        self.apply_windows(list);
    }

    /// Shell events often change only a title, minimization or monitor.
    /// Window order still matters for grouping and cycling through a task.
    fn update_tasks(&mut self, list: Vec<wins::Win>) {
        let same = list.len() == self.st.wins.len() && list.iter().zip(&self.st.wins).all(|(a, b)| a.hwnd == b.hwnd && a.pid == b.pid && a.aumid == b.aumid && a.exe == b.exe);
        if !same {
            self.match_tasks(&list);
        }
        self.apply_windows(list);
    }

    fn match_tasks(&mut self, list: &[wins::Win]) {
        let st = &mut self.st;
        let apps: Vec<(&str, &str)> = st.apps.iter().map(|a| (a.id.as_str(), a.target.as_str())).collect();
        let mut owner = HashMap::new();
        for w in list {
            let own = smooth_core::tasks::own_shortcut(&w.aumid, &st.shortcuts, &apps).map(str::to_string);
            let app = || smooth_core::tasks::match_app(&w.aumid, &w.exe, &apps).map(|i| st.apps[i].id.clone());
            let id = own.or_else(app).unwrap_or_else(|| {
                // A pinned program that is not in the app list goes by its path.
                if !w.exe.is_empty() {
                    w.exe.clone()
                } else {
                    w.aumid.clone()
                }
            });
            owner.insert(w.hwnd, id);
        }
        let pairs: Vec<(isize, String)> = list.iter().map(|w| (w.hwnd, owner[&w.hwnd].clone())).collect();
        let pins = st.pins().to_vec();
        if st.cfg.bar.pins.is_none() && self.pins_were != pins {
            // The taskbar's pins arrive after the first look at the windows, and again with better ids. An arrangement
            // of one's own is in the settings.
            smooth_core::tasks::pins_first(&mut st.order, &pins);
            self.pins_were.clone_from(&pins);
        }
        let tasks = smooth_core::tasks::arrange(&mut st.order, &pins, &pairs, &st.cfg.bar.hidden_apps);
        for id in owner.values() {
            if id.contains(":\\") && !st.apps.iter().any(|a| a.id == *id) && !st.names.contains_key(id) {
                st.names.insert(id.clone(), util::file_stem(id));
                jobs::describe(&self.link, id.clone());
            }
        }
        if tasks != st.tasks {
            self.dirty |= topic::APPS;
        }
        st.attention.retain(|h| owner.contains_key(h));
        (st.owner, st.tasks) = (owner, tasks);
    }

    fn apply_windows(&mut self, list: Vec<wins::Win>) {
        if self.st.wins != list {
            self.dirty |= topic::APPS;
            self.st.wins = list;
            self.refresh_search();
        }
        self.activated();
        if let Some(p) = &self.passing {
            if let Some(h) = self.st.wins.iter().find(|w| !w.minimized && !p.known.contains(&w.hwnd)).map(|w| w.hwnd) {
                self.pass_to(h);
            }
        }
    }

    fn set_game(&mut self, game: Option<Game>) {
        if self.game == game {
            return;
        }
        let previous = std::mem::replace(&mut self.game, game);
        if game.is_some() {
            self.close(false);
            self.end_switch();
        }
        if game.is_none() && previous == Some(Game::Other) {
            self.take_over();
        } else {
            self.take_keys();
        }
        if previous == Some(Game::Cs2) || game == Some(Game::Cs2) {
            // Never reserve a strip using the game's old height on the desktop.
            self.later(Tick::Display, 400);
        }
        if previous == Some(Game::Cs2) && game.is_none() && self.owns_taskbar() {
            taskbar::cover();
            self.after(Tick::Cover, 500);
        }
        for s in &self.screens {
            s.vanish(game.is_some());
        }
        self.dirty |= topic::CLOCK;
    }

    /// Opening Start first makes SDL minimise *after* our window gets focus.
    /// Windows then gives the keyboard to the next app and dismisses Start.
    pub fn start_from_game(&mut self) -> bool {
        if let Some((h, _)) = self.pending_start.take() {
            self.cancel(Tick::GameStart);
            if wins::cs2_window(h) {
                wins::activate(h);
            }
            return true;
        }
        let h = wins::foreground();
        let cfg = &self.st.cfg;
        if !self.owns_taskbar() || !cfg.games.step_aside || !cfg.general.win_key || !wins::cs2_window(h) || wins::fullscreen(h).is_none() {
            return false;
        }
        self.pending_start = Some((h, Instant::now()));
        wins::minimize(h);
        self.after(Tick::GameStart, 40);
        true
    }

    fn finish_game_start(&mut self) {
        let Some((h, since)) = self.pending_start.take() else { return };
        if self.shown.panel.is_some() || self.screens.is_empty() || !wins::cs2_window(h) {
            return;
        }
        let front = wins::foreground();
        if front == 0 || front == h || !unsafe { IsIconic(util::hwnd(h)) }.as_bool() {
            if since.elapsed() < Duration::from_secs(1) {
                self.pending_start = Some((h, since));
                self.after(Tick::GameStart, 25);
            }
            return;
        }
        self.set_game(None);
        self.open(What::Start, Some(self.here()), None);
        self.before = h;
        self.before_pid = wins::pid(util::hwnd(self.before));
    }

    /// Step aside on screens where something covers everything.
    pub fn look_around(&mut self) {
        self.check_music_idle();
        let front = wins::foreground();
        let mut covered: Vec<isize> = vec![];
        self.reached.clear();
        for s in &self.screens {
            let reaches = |w: &wins::Win| !w.minimized && wins::reaches(w.hwnd, s.m.id, s.area(&self.st));
            if self.st.cfg.bar.hide == Hide::Covered && self.st.wins.iter().any(reaches) {
                self.reached.push(s.m.id);
            }
            // What is in front on that screen decides, not only what has the keyboard.
            let top = self.st.wins.iter().find(|w| w.monitor == s.m.id && !w.minimized).map(|w| w.hwnd);
            if [Some(front), top].into_iter().flatten().any(|h| wins::fullscreen(h) == Some(s.m.id)) {
                covered.push(s.m.id);
            }
        }
        let game = if self.st.cfg.games.step_aside && !covered.is_empty() && !self.screens.iter().any(|s| s.owns_input(front)) {
            let exe = self.st.wins.iter().find(|w| w.hwnd == front).map(|w| w.exe.to_lowercase()).unwrap_or_default();
            let full = wins::fullscreen(front).is_some();
            if full && (wins::is_cs2(&exe) || exe.is_empty() && wins::cs2_window(front)) {
                Some(Game::Cs2)
            } else {
                let known = exe.contains("\\steamapps\\common\\") || self.st.cfg.games.exes.iter().any(|e| exe.ends_with(&e.to_lowercase())) || wins::listed_game(&exe);
                (full && known || wins::game_running()).then_some(Game::Other)
            }
        } else {
            None
        };
        self.set_game(game);
        if let Some(m) = self.revealed {
            // Shown by the pointer at the edge; hidden again once the pointer is elsewhere.
            let near = !covered.contains(&m) && self.screens.iter().any(|s| s.m.id == m && self.near(s));
            let busy = self.shown.panel.is_some() || self.shown.menu.is_some() || !matches!(self.grab, crate::input::Grab::None);
            if !near && !busy {
                self.revealed = None;
            } else {
                self.after(Tick::Look, 400);
            }
        }
        self.covered = covered;
        self.aside();
    }
    /// Show as much of the bar on each screen as is wanted there.
    pub fn aside(&mut self) {
        for n in 0..self.screens.len() {
            let id = self.screens[n].m.id;
            let full = self.covered.contains(&id);
            self.screens[n].keep_off(&self.st, full);
            let s = &self.screens[n];
            let away = full || self.st.cfg.bar.hide == Hide::Always || self.reached.contains(&id);
            // It does not leave from under the pointer, except for something that is full screen.
            if away && !full && s.side.row() && self.revealed.is_none() && self.near(s) {
                self.revealed = Some(id);
                self.after(Tick::Look, 400);
            }
            let s = &self.screens[n];
            let panel = self.shown.panel.as_ref().filter(|p| p.monitor == id).map(|p| in_the_middle(&p.what));
            let cargo = self.shown.cargo.as_ref().is_some_and(|c| s.concerns(c)) || self.taking.as_ref().is_some_and(|t| s.touches(t.size, t.at));
            let menu = self.shown.menu.as_ref().is_some_and(|p| p.monitor == id);
            // A screenshot preview can float above the pill while the other islands stay hidden.
            let shot = panel.is_some() && self.panel() == Some(&What::Shot);
            // Nor does the pill, while it is pointed at.
            let pointed = s.side == Side::Pill && matches!(self.hover, Some((w, Slot::Bar(Island::Pill), _)) if w == s.input);
            let mut scene = Scene {
                away,
                revealed: self.revealed == Some(id),
                used: panel == Some(false) && !shot || panel.is_none() && menu || self.music_fold.as_ref().is_some_and(|f| f.input == s.input),
                middle: panel == Some(true) || cargo || self.shown.picker.as_ref().is_some_and(|p| p.monitor == id) || !full && self.shown.pinned.iter().any(|p| p.panel.monitor == id),
                news: pointed || shot || self.news(id, full),
            };
            let side = if self.st.detached_pill(id) {
                use smooth_core::config::PillVisibility;
                let related = self.shown.panel.as_ref().is_some_and(|p| p.monitor == id && crate::overlay::pill_panel(&self.st, id, &p.what));
                let dragging = self.shown.moving_pill.is_some_and(|(h, _)| h == s.input);
                let pill_menu = self.shown.menu.as_ref().is_some_and(|p| p.monitor == id && matches!(p.what, What::Menu(Menu::Island(Island::Pill, _))));
                let (x, y) = self.pointer();
                let (dx, dy) = s.point(x - s.m.x, y - s.m.y);
                let here = util::monitor_at(x, y) == id;
                let zone = here && s.pill_zone(&self.st, dx, dy);
                let over = here && s.side.shows(Island::Pill) && s.island(Island::Pill).is_some_and(|r| r.contains(dx, dy));
                let folding = self.music_fold.as_ref().is_some_and(|f| f.input == s.input);
                let hold = related || dragging || pill_menu || folding || over || self.taking.is_some() && s.side.shows(Island::Pill);
                if related || pill_menu || folding {
                    scene.used = false;
                }
                let mut visible = scene.news
                    || !full
                        && (hold
                            || match self.st.bar_on(id).pill.visibility {
                                PillVisibility::Always => true,
                                PillVisibility::Events => self.st.pill_active(id),
                                PillVisibility::Edge => false,
                            });
                if s.manual_pill(&self.st) {
                    let until = self.screens[n].pill_edge.update(Instant::now(), zone, hold);
                    visible |= self.screens[n].pill_edge.shown;
                    if let Some(at) = until {
                        self.at(Tick::PillEdge, at);
                    }
                } else {
                    self.screens[n].pill_edge = Default::default();
                }
                Side::with_pill(scene, visible)
            } else {
                self.screens[n].pill_edge = Default::default();
                Side::of(scene)
            };
            if self.screens[n].side != side {
                let from = self.along(&self.screens[n]);
                self.screens[n].step_aside(&self.st, self.motion, side, from);
                self.dirty |= topic::CLOCK;
            }
            if pointed && !self.st.detached_pill(id) {
                self.after(Tick::Look, 400);
            }
        }
    }
    /// Has the pill something to say that is worth coming out for? Over a video only the volume is.
    fn news(&self, monitor: isize, full: bool) -> bool {
        let (st, now) = (&self.st, Instant::now());
        if !st.bar_island(monitor, Island::Pill) {
            return false;
        }
        let secs = Duration::from_secs(st.cfg.alerts.seconds as u64);
        // A code is offered for longer than anyone wants the pill in the way.
        let code = st.code.as_ref().is_some_and(|c| c.until > now && (c.copied || c.until - now + secs > CODE));
        let shot = st.shot.is_some_and(|s| s.until > now);
        st.bar_on(monitor).shows(BarPart::VolumePopup) && st.volume_until.is_some_and(|t| t > now)
            || !full && (st.low_visible(monitor, now) || shot || st.toast.as_ref().is_some_and(|t| t.until > now) || code)
    }
    /// Where the pointer is on the desktop. Automatic checks only pretend to have one.
    pub fn pointer(&self) -> (i32, i32) {
        if self.run.hands_off {
            self.last
        } else {
            util::cursor()
        }
    }
    /// How far the pointer is from the edge the bar is at, if it is on that screen.
    pub fn depth(&self, s: &Overlay) -> Option<i32> {
        let (x, y) = self.pointer();
        (util::monitor_at(x, y) == s.m.id).then_some(if self.st.bar_on(s.m.id).edge == Edge::Bottom { s.m.y + s.m.h - y } else { y - s.m.y })
    }
    /// Where along the bar the pointer is, if it is on that screen.
    fn along(&self, s: &Overlay) -> Option<f32> {
        let (x, y) = self.pointer();
        (util::monitor_at(x, y) == s.m.id).then(|| s.point(x - s.m.x, 0).0)
    }
    pub fn at_edge(&self, s: &Overlay) -> bool {
        let (x, y) = self.pointer();
        let (x, y) = s.point(x - s.m.x, y - s.m.y);
        !s.pill_zone(&self.st, x, y) && self.depth(s).is_some_and(|d| (d as f32) <= (6.0 * s.scale).max(4.0))
    }
    fn near(&self, s: &Overlay) -> bool {
        self.depth(s).is_some_and(|d| (d as f32) < 80.0 * s.scale)
    }

    fn power(&mut self) {
        let b = power::battery();
        if b != self.st.battery {
            self.st.battery = b;
            self.dirty |= topic::POWER;
        }
    }
    /// Give the time since the last look to the app that was in front, unless nobody was there.
    fn screen_time(&mut self) {
        let now = util::now();
        let secs = now - self.used.1;
        self.used.1 = now;
        if self.visible && (1..=300).contains(&secs) && util::idle_seconds() < 180 && !self.used.0.is_empty() {
            let id = self.used.0.clone();
            self.st.screen.add(self.st.today(), &id, secs);
            self.unsaved.screen = true;
            self.after(Tick::Save, 60_000);
            self.dirty |= topic::SCREEN;
        }
    }

    // Panels.

    pub fn panel(&self) -> Option<&What> {
        self.shown.panel.as_ref().map(|p| &p.what)
    }
    fn set_panel(&mut self, panel: Option<Panel>) -> Option<Panel> {
        if !panel.as_ref().is_some_and(|p| matches!(&p.what,What::Windows(id) if self.st.drag.aim.as_ref().is_some_and(|a|matches!(&a.goal,crate::input::drag_hover::Goal::App(src,_) if src==id)))) {
            self.cancel_drag_hover();
        }
        if matches!(self.panel(), Some(What::Start | What::Palette)) {
            self.st.start = Default::default();
            self.cancel(Tick::FolderPreview);
            crate::search::invalidate(&mut self.st);
            self.cancel(Tick::Files);
        }
        let sources = panel.as_ref().is_some_and(|p| p.what == What::MediaSources);
        if sources != (self.panel() == Some(&What::MediaSources)) {
            if sources {
                self.st.locate = Some(PanelFocus::Source);
                self.st.source_back = self.panel().filter(|w| matches!(w, What::Player | What::Home(_))).cloned();
            } else {
                self.st.source_back = None;
            }
            let _ = self.to.media.send(media::Cmd::List(sources));
        }
        let watching = self.panel() == Some(&What::Quick(Quick::Bluetooth));
        self.st.palette = panel.as_ref().is_some_and(|p| p.what == What::Palette);
        let previous = std::mem::replace(&mut self.shown.panel, panel);
        if resources::is_comparison(self.panel()) {
            self.measure_resources();
        } else if !self.comparing_resources() && resources::is_comparison(previous.as_ref().map(|p| &p.what)) {
            self.cancel(Tick::Resources);
            self.st.resources = Default::default();
        }
        let now = self.panel() == Some(&What::Quick(Quick::Bluetooth));
        if watching != now {
            let _ = self.to.net.send(net::Cmd::WatchBluetooth(now));
        }
        previous
    }
    /// The screen to open something on when nobody said which.
    pub fn here(&self) -> isize {
        let (x, y) = util::cursor();
        let m = util::monitor_at(x, y);
        if self.screens.iter().any(|s| s.m.id == m) {
            m
        } else {
            self.st.monitor
        }
    }
    pub fn screen(&self, id: isize) -> Option<&Overlay> {
        self.screens.iter().find(|s| s.m.id == id)
    }

    /// Open a panel. `from`: what it belongs to; found out when not given.
    pub fn open(&mut self, what: What, monitor: Option<isize>, from: Option<Rect>) {
        if matches!(what, What::Settings(_)) {
            self.st.mods.reset_card();
        }
        if self.panel() == Some(&What::Settings(Page::Look)) && what != What::Settings(Page::Look) {
            self.st.appearance.cancel();
        }
        if let What::Settings(page) = what {
            if page != Page::Look {
                self.st.appearance.cancel();
            }
            if page != Page::QuickActions {
                self.st.edit_tiles = false;
            }
            if let Some(pin) = self.shown.settings_pin() {
                let (slot, id, was) = (pin.slot, pin.panel.monitor, pin.panel.what.clone());
                if self.panel().is_some() {
                    self.close(false);
                } else {
                    self.close_menu();
                }
                self.set_field(None);
                self.show_focus(None);
                self.st.monitor = id;
                let Some(pin) = self.shown.pinned.iter_mut().find(|p| p.slot == slot) else { return };
                pin.panel.what = what.clone();
                if page == Page::Resources {
                    self.measure_resources();
                } else if resources::is_comparison(Some(&was)) {
                    self.cancel(Tick::Resources);
                    self.st.resources = Default::default();
                }
                if !self.run.hands_off {
                    if let Some(s) = self.screen(id) {
                        win::focus(s.input_for(slot));
                    }
                }
                self.dirty |= topic::VIEW;
                return;
            }
        }
        if self.shown.pin_for(&what).is_some() {
            self.close(false);
            return;
        }
        let what = match what {
            What::Welcome(SetupStep::Splash) if self.motion.reduced => What::Welcome(SetupStep::Intro),
            other => other,
        };
        if (what == What::Music || welcome::is_sign_in(&what)) && !self.st.mods.music() {
            return;
        }
        if matches!(what, What::Welcome(_)) {
            if !matches!(self.panel(), Some(What::Welcome(_))) {
                self.st.setup_glass = false;
                self.st.practice = Default::default();
                self.st.editing_display = None;
            }
            self.hover_music(false);
        }
        self.clear_tray_menu();
        self.close_menu();
        self.cancel(Tick::Unhover);
        // A screen that has just lost its bar cannot show anything.
        let monitor = monitor.filter(|m| self.screen(*m).is_some()).unwrap_or_else(|| match &self.shown.panel {
            Some(p) => p.monitor,
            None => self.here(),
        });
        let island = match &what {
            What::Widget(i) => *i,
            What::Weather => Island::Status,
            What::Start | What::Palette | What::Windows(_) => Island::Apps,
            _ => crate::overlay::panel_owner(&what).unwrap_or(Island::Pill),
        };
        let from = from.or_else(|| {
            let s = self.screen(monitor)?;
            if crate::overlay::grows_from(&self.st, monitor, &what).is_some() || crate::overlay::panel_owner(&what).is_none() {
                return if matches!(what, What::Widget(_)) { s.resting_island(&self.st, island).or_else(|| s.island(island)) } else { s.island(island) }.or_else(|| s.island(Island::Pill));
            }
            // Keyboard shortcuts and deeper Quick settings pages use the same button as a click.
            let target = if matches!(what, What::Quick(_)) { &What::Quick(Quick::Main) } else { &what };
            let bar = s.surface(Slot::Bar(island)).or_else(|| s.surface(Slot::Bar(Island::Pill)))?;
            let button = bar.page.out.spots.iter().find(|b| matches!(&b.act, Act::Toggle(w) if w == target));
            Some(button.map_or(bar.rect, |b| b.r.offset(bar.rect.x, bar.rect.y)))
        });
        let from = from.or_else(|| {
            let s = self.screen(monitor)?;
            let y = if self.st.bar_on(monitor).edge == Edge::Top { 0. } else { s.ctx.h };
            Some(smooth_core::rect(s.ctx.w / 2., y, 0., 0.))
        });
        if what == What::Settings(Page::Overview) && !matches!(self.panel(), Some(What::Settings(_))) {
            self.st.editing_display = None;
        }
        let fresh = self.panel() != Some(&what);
        if fresh {
            self.st.from_connections = self.panel() == Some(&What::Quick(Quick::Connections)) && matches!(what, What::Quick(Quick::Wifi | Quick::Bluetooth));
        }
        let was = std::mem::take(&mut self.soft);
        self.set_panel(Some(Panel { what: what.clone(), monitor, from: from.unwrap_or_default() }));
        self.passing = None;
        self.shown.tip = None;
        self.st.monitor = monitor;
        self.show_focus(None);
        self.set_field(None);
        if fresh {
            self.switch_cursor = matches!(what, What::Switcher).then(|| self.pointer());
        }
        if fresh || was {
            self.prepare(&what);
        }
        self.dirty |= topic::VIEW;
        if what != What::Switcher && !self.run.hands_off {
            if let Some(h) = self.screen(monitor).map(|s| s.input) {
                let front = wins::foreground();
                if front != h {
                    if !self.screens.iter().any(|s| s.owns_input(front)) {
                        self.before = front;
                        self.before_pid = wins::pid(util::hwnd(self.before));
                    }
                    win::focus(h);
                }
            }
        }
        self.st.mods.target = match what {
            What::Widget(Island::Mod(n)) if self.st.mods.get(n).is_some_and(|m| m.active && m.package.spec.windows) => wins::WindowTarget::capture(self.before),
            _ => None,
        };
    }
    /// Open by pointing: no keyboard, and it leaves with the pointer.
    pub fn open_soft(&mut self, what: What, monitor: isize, from: Rect) {
        self.set_panel(Some(Panel { what, monitor, from }));
        self.shown.tip = None;
        self.soft = true;
        self.dirty |= topic::VIEW;
    }
    pub fn toggle_side_panels(&mut self) {
        if let Some(pin) = self.shown.pin_for(&What::Settings(Page::Look)) {
            // The preview group has its own layout. Return the sheet to it.
            let (slot, id) = (pin.slot, pin.panel.monitor);
            self.close_pinned(slot);
            self.open(What::Settings(Page::Look), Some(id), None);
        }
        if self.panel() != Some(&What::Settings(Page::Look)) {
            return;
        }
        self.show_focus(None);
        self.set_field(None);
        if self.st.side_by_side {
            self.hide_side_panels();
        } else {
            self.st.side_by_side = true;
            self.st.more_quick = false;
            self.refresh_quick();
            let _ = self.to.net.send(net::Cmd::ScanBluetooth);
            let _ = self.to.audio.send(audio::Cmd::Watch(true));
        }
        self.dirty |= topic::VIEW;
    }
    pub(crate) fn hide_side_panels(&mut self) {
        if std::mem::take(&mut self.st.side_by_side) {
            self.st.mixer = false;
            let _ = self.to.audio.send(audio::Cmd::Watch(false));
        }
    }
    fn refresh_quick(&mut self) {
        self.st.mode = power::mode();
        self.st.plans = power::plans();
        let _ = self.to.light.send(power::Cmd::Refresh);
    }
    /// Have ready what a panel is going to show.
    fn prepare(&mut self, w: &What) {
        self.st.side_by_side = false;
        self.st.mixer = false;
        let watch = matches!(w, What::Quick(Quick::Sound) | What::Home(_) | What::Player) || self.shown.pin_for(&What::Player).is_some();
        let _ = self.to.audio.send(audio::Cmd::Watch(watch));
        match w {
            What::Start | What::Palette => {
                self.st.drafts.insert(Field::Search, TextBox::default());
                crate::search::edited(&mut self.st);
                self.set_field(Some(Field::Search));
                self.refresh_apps();
                if !self.st.palette && self.st.cfg.search.recent {
                    jobs::recent(&self.link);
                }
            }
            What::Clips => self.open_clips(),
            What::Music | What::Welcome(SetupStep::SignIn) => self.prepare_music(),
            What::Welcome(SetupStep::Splash) => self.st.intro_started = None,
            What::Welcome(SetupStep::Intro) if !self.motion.reduced => {
                self.st.intro_started = Some(Instant::now());
                self.after(Tick::SetupAnimation, 0);
            }
            What::Home(_) => {
                self.st.tab = self.st.cfg.home.first_tab().unwrap_or_default();
                self.st.agenda_open = false;
                self.st.day = self.st.today();
                self.st.calendar_page = None;
                self.st.now = util::local_now();
            }
            What::Quick(q) => {
                self.refresh_quick();
                match q {
                    Quick::Wifi | Quick::Bluetooth => {
                        self.forget_password();
                        if *q == Quick::Wifi {
                            self.after(Tick::Rescan, 0);
                        }
                    }
                    Quick::Main | Quick::Connections => {
                        self.forget_password();
                        let _ = self.to.net.send(net::Cmd::ScanBluetooth);
                    }
                    _ => {}
                }
            }
            What::Update if self.st.update.release.is_none() => self.look_for_update(),
            What::Widget(Island::Wallpaper) => jobs::wallpapers(&self.link),
            What::Widget(Island::Ai) => self.after(Tick::Limits, 0),
            What::Widget(Island::ScreenTime) => {
                self.st.screen_day = 0;
                self.screen_time();
            }
            What::Widget(Island::Memory | Island::Cpu | Island::Disk | Island::Network) => {
                if self.shown.pin_for(&What::Widget(Island::Memory)).is_none() && self.shown.pin_for(&What::Widget(Island::Cpu)).is_none() {
                    self.st.top.clear();
                }
                self.later(Tick::Stats, 0);
            }
            What::Settings(_) => {
                self.st.setting = None;
                self.st.search_return = None;
                self.st.drafts.remove(&Field::Settings);
                let c = &self.st.cfg;
                for (f, t) in [(Field::Name, &c.general.name), (Field::Font, &c.look.font), (Field::Github, &c.feeds.github)] {
                    self.st.drafts.insert(f, TextBox::new(t));
                }
                self.st.autostart = crate::install::autostart();
                self.st.claude_ready = crate::install::claude_ready();
            }
            _ => {}
        }
    }
    pub fn close_pinned(&mut self, slot: Slot) {
        let Some(index) = self.shown.pinned.iter().position(|p| p.slot == slot) else { return };
        let pin = self.shown.pinned.remove(index);
        if matches!(pin.panel.what, What::Settings(_)) {
            self.st.mods.reset_card();
            self.st.appearance.cancel();
            self.st.edit_tiles = false;
            if self.panel().is_none() {
                self.set_field(None);
            }
            if resources::is_comparison(Some(&pin.panel.what)) && !self.comparing_resources() {
                self.cancel(Tick::Resources);
                self.st.resources = Default::default();
            }
        }
        if let What::Widget(Island::Mod(n)) = pin.panel.what {
            self.st.mods.pinned_targets.remove(&n);
            if let Some(web) = self.pinned_web.remove(&n) {
                web.hide();
            }
        }
        if pin.panel.what == What::Player && !self.st.side_by_side && !matches!(self.panel(), Some(What::Quick(Quick::Sound) | What::Home(_))) {
            let _ = self.to.audio.send(audio::Cmd::Watch(false));
        }
        if self.focus.is_some_and(|f| f.1 == slot) {
            self.show_focus(None);
        }
        if self.hover.is_some_and(|h| h.1 == slot) {
            self.hover = None;
        }
        self.shown.tip = None;
        self.dirty |= topic::VIEW;
        self.later(Tick::Trim, 5000);
    }

    /// Close what is open. `back`: return the keyboard to whoever had it.
    pub fn close(&mut self, back: bool) {
        self.clear_tray_menu();
        self.close_menu();
        self.shown.tip = None;
        let Some(p) = self.set_panel(None) else { return };
        if matches!(p.what, What::Settings(_)) {
            self.st.mods.reset_card();
            self.st.appearance.cancel();
            self.st.edit_tiles = false;
        }
        self.st.mods.target = None;
        self.st.side_by_side = false;
        if p.what == What::Welcome(SetupStep::Splash) {
            self.cancel(Tick::SetupAnimation);
            self.st.intro_started = None;
            if !self.run.hands_off && self.st.cfg.general.startup_sound {
                crate::brand::stop();
            }
        }
        if p.what == What::Music {
            self.cancel(Tick::Music);
            self.cancel(Tick::MusicLight);
            if !self.start_music_fold(p.monitor) {
                self.music.hide();
            }
        } else if welcome::is_sign_in(&p.what) {
            self.music.hide();
        }
        self.commit_field();
        self.set_field(None);
        self.forget_password();
        let _ = self.to.audio.send(audio::Cmd::Watch(self.shown.pin_for(&What::Player).is_some()));
        self.show_focus(None);
        self.soft = false;
        self.switch_cursor = None;
        self.dirty |= topic::VIEW;
        self.later(Tick::Trim, 5000);
        let mine = wins::foreground();
        if back && self.before != 0 && self.screens.iter().any(|s| s.owns_input(mine)) {
            crate::search::activate_window(self.before, self.before_pid);
        }
        self.before = 0;
        self.before_pid = 0;
    }

    pub fn finish_setup(&mut self) {
        if self.panel() != Some(&What::Welcome(SetupStep::Windows)) {
            return;
        }
        self.set(|c| {
            c.general.setup_complete = true;
            c.general.welcomed = true;
        });
        self.save();
        self.close(true);
        if self.st.cfg.general.startup_sound && !self.run.hands_off {
            crate::brand::play(crate::brand::Cue::Ready);
        }
    }

    fn animate_setup(&mut self) {
        if self.panel() == Some(&What::Welcome(SetupStep::Splash)) {
            if self.motion.reduced || self.st.intro_started.is_some_and(|t| t.elapsed() >= welcome::SPLASH_TIME) {
                self.open(What::Welcome(SetupStep::Intro), None, None);
            } else {
                self.dirty |= topic::VIEW;
                self.after(Tick::SetupAnimation, 16);
            }
            return;
        }
        if self.panel() == Some(&What::Welcome(SetupStep::Resources)) && self.st.resources.pending {
            self.dirty |= topic::VIEW;
            if self.st.resources.progress() < 1. {
                self.after(Tick::SetupAnimation, 16);
            }
            return;
        }
        let opening = self.panel() == Some(&What::Welcome(SetupStep::Intro));
        let preview = self.shown.showing(&What::Settings(Page::Look)) || matches!(self.panel(), Some(What::Welcome(SetupStep::Appearance | SetupStep::Panel)));
        let intro = self.st.intro_started.is_some_and(|t| t.elapsed() < self.motion.intro().duration);
        self.dirty |= topic::VIEW;
        if !self.motion.reduced && (opening && intro || preview && !self.st.preview_edge.settled(Instant::now())) {
            self.after(Tick::SetupAnimation, 16);
        }
    }
    pub fn forget_password(&mut self) {
        self.st.wifi_ask = None;
        self.st.drafts.remove(&Field::WifiPassword);
    }
    pub fn close_menu(&mut self) {
        if self.shown.menu.take().is_some() {
            self.show_focus(None);
            self.dirty |= topic::VIEW;
        }
    }
    pub fn open_menu(&mut self, what: What, monitor: isize, x: f32, y: f32) {
        self.clear_tray_menu();
        self.shown.tip = None;
        self.cancel(Tick::Tip);
        self.show_focus(None);
        self.shown.menu = Some(Panel { what, monitor, from: rect(x, y, 0.0, 0.0) });
        self.dirty |= topic::VIEW;
        if !self.run.hands_off {
            if let Some(h) = self.screen(monitor).map(|s| s.input) {
                if wins::foreground() != h {
                    self.before = wins::foreground();
                    self.before_pid = wins::pid(util::hwnd(self.before));
                    win::focus(h);
                }
            }
        }
    }
    /// Whether this is already open, in any of its variants.
    pub fn is_open(&self, w: &What, monitor: isize) -> bool {
        self.shown.panel.as_ref().is_some_and(|p| p.monitor == monitor && (p.what == *w || matches!((&p.what, w), (What::Quick(_), What::Quick(_)))))
    }

    // Things that happen to the user.

    fn notes(&mut self, e: notify::Event) {
        match e {
            notify::Event::Denied => self.st.notes_denied = true,
            notify::Event::All(v, new) => {
                self.st.notes_denied = false;
                self.st.notes = v;
                // Pictures of people go when their messages do.
                let notes = &self.st.notes;
                self.st.icons.borrow_mut().retain(|k, _| k.strip_prefix(FACE).is_none_or(|p| notes.iter().any(|n| n.face.as_ref().is_some_and(|f| f.path == p))));
                let fresh: Vec<_> = self.st.notes.iter().filter(|n| new.contains(&n.id) && !self.st.cfg.alerts.muted.contains(&n.aumid)).cloned().collect();
                for n in fresh.into_iter().rev() {
                    self.toast(n);
                }
            }
        }
        self.dirty |= topic::NOTES;
    }
    fn network(&mut self, n: net::Net) {
        if self.st.net == n {
            return;
        }
        // The worker has just refreshed the baseline after enabling alerts or
        // changing their threshold. Earlier queued network updates were cached.
        if self.st.net.alert_epoch != n.alert_epoch {
            self.st.charge = Default::default();
        }
        self.st.net = n;
        self.dirty |= topic::NET;
        let alerts = &self.st.cfg.alerts;
        if !alerts.bluetooth_low {
            return;
        }
        let devices = &self.st.net.devices;
        if self.st.device_low.as_ref().is_some_and(|d| !devices.iter().any(|v| v.connected && v.container == Some(d.key) && v.confirmed && v.battery.is_some_and(|b| b <= alerts.bluetooth_threshold)))
        {
            self.st.device_low = None;
            self.dirty |= topic::PILL;
        }
        let mut crossed = Vec::new();
        for d in devices.iter().filter(|d| d.connected && d.confirmed) {
            if let (Some(k), Some(level)) = (d.container, d.battery) {
                if self.st.charge.observe(k, level, alerts.bluetooth_threshold) {
                    crossed.push((level, k, &d.name));
                }
            }
        }
        let Some(&(level, key, name)) = crossed.iter().min_by_key(|r| r.0) else { return };
        if !self.visible || self.game.is_some() || !alerts.in_pill || self.quiet() {
            return;
        }
        if !self
            .screens
            .iter()
            .any(|s| self.st.bar_island(s.m.id, Island::Pill) && self.st.bar_on(s.m.id).quick.bluetooth && !matches!(self.st.pill(s.m.id), Pill::Toast | Pill::Code | Pill::Shot | Pill::Volume))
        {
            return;
        }
        self.st.device_low = Some(DeviceLow { key, name: name.clone(), level, others: crossed.len() - 1, until: Instant::now() + Duration::from_secs(alerts.seconds as u64) });
        self.dirty |= topic::PILL;
    }

    pub fn quiet(&self) -> bool {
        self.st.cfg.alerts.do_not_disturb || self.st.timer.as_ref().is_some_and(|t| t.focus && t.paused.is_none())
    }
    /// Let the pill say something.
    pub fn toast(&mut self, n: notify::Note) {
        // The same thing said twice: by a program and by the phone, or as a balloon that Windows
        // turns into a notification.
        let text = format!("{}\n{}", n.title, n.body);
        let again = self.said.0 == text && self.said.1.elapsed() < Duration::from_secs(4);
        self.said = (text, Instant::now());
        if again || self.told_by_shot(&n.aumid) {
            return;
        }
        // The agents of T3 Code are told about by `agents`, which knows the thread.
        if self.st.cfg.alerts.agents != Agents::Off && self.st.t3().is_some_and(|a| a.id == self.st.sender(&n)) {
            return;
        }
        let secs = Duration::from_secs(self.st.cfg.alerts.seconds as u64);
        if self.st.cfg.alerts.codes {
            if let Some(d) = smooth_core::codes::find(&format!("{}\n{}", n.title, n.body)) {
                let from = if n.title.is_empty() { n.app.clone() } else { n.title.clone() };
                self.keep(StashKind::Code { code: d.clone(), from: from.clone() });
                self.st.code = Some(Code { digits: d, from, copied: false, until: Instant::now() + CODE });
                self.dirty |= topic::PILL;
                return;
            }
        }
        if self.st.cfg.alerts.in_pill && !self.quiet() {
            self.st.toast = Some(Toast { note: n, until: Instant::now() + secs, to: To::Sender });
            self.dirty |= topic::NOTES;
        }
    }
    /// A message of our own.
    pub fn say(&mut self, title: &str, body: &str) {
        let n = notify::Note { id: 0, app: smooth_core::APP.into(), aumid: String::new(), title: title.into(), body: body.into(), at: util::now(), face: None, link: None };
        self.st.toast = Some(Toast { note: n, until: Instant::now() + Duration::from_secs(self.st.cfg.alerts.seconds as u64), to: To::Sender });
        crate::uia::announce(self, &format!("{title} {body}"));
        self.dirty |= topic::NOTES;
    }
    /// Whether the tray icons are shown in a panel, which has the keyboard. On the bar they leave it where it is.
    fn tray_in_panel(&self) -> bool {
        self.st.side_by_side || self.panel() == Some(&What::Quick(Quick::Main))
    }
    /// A tray app can only take focus for its menu if the foreground app grants it. Until the menu is gone the bar stays
    /// below it.
    pub fn begin_tray_menu(&mut self, input: isize, window: isize, pid: u32) {
        if pid == 0 || self.run.hands_off {
            return;
        }
        let panel = self.tray_in_panel();
        if panel && wins::foreground() != input {
            win::focus(input);
        }
        self.tray_menu = Some(TrayMenu { window, pid, input, focus: MenuFocus::Waiting });
        // On the bar nothing waits to be closed, so a slow program may take its time.
        self.later(Tick::TrayMenu, if panel { 500 } else { 3000 });
    }

    pub fn resume_tray_input(&mut self, input: isize) {
        if !self.run.hands_off && self.tray_in_panel() && self.tray_menu.as_ref().is_some_and(|menu| menu.input == input) && wins::foreground() != input {
            win::focus(input);
        }
    }

    fn clear_tray_menu(&mut self) {
        self.tray_menu = None;
        self.cancel(Tick::TrayMenu);
    }

    fn tray_foreground(&mut self, settled: bool) {
        let Some(menu) = &mut self.tray_menu else { return };
        let front = wins::foreground();
        let foreground = if front == menu.input {
            Foreground::Panel
        } else if wins::pid(util::hwnd(front)) == menu.pid {
            Foreground::Owner
        } else {
            Foreground::Elsewhere
        };
        match menu.focus.change(foreground, settled, wins::exists(menu.window)) {
            tray_menu::Action::KeepWaiting => {}
            tray_menu::Action::TrackOwner => {
                menu.focus = MenuFocus::App;
                self.cancel(Tick::TrayMenu);
            }
            tray_menu::Action::WaitForExit => self.later(Tick::TrayMenu, 120),
            tray_menu::Action::Clear => self.clear_tray_menu(),
            tray_menu::Action::Close => self.close(false),
            tray_menu::Action::Restore => {
                let input = menu.input;
                self.clear_tray_menu();
                if self.tray_in_panel() {
                    win::focus(input);
                }
            }
        }
    }

    fn tray(&mut self, e: tray::Event) {
        match e {
            tray::Event::Icons(v) => {
                let mut icons = self.st.icons.borrow_mut();
                icons.retain(|k, _| !k.starts_with("tray:"));
                for (i, t) in v.iter().enumerate() {
                    let b = t.image.as_ref().map(|p| Bitmap::new(p.w, p.h, p.bgra.clone()));
                    icons.insert(format!("tray:{i}"), b);
                }
                drop(icons);
                self.st.tray = v;
                self.dirty |= topic::TRAY;
            }
            tray::Event::Balloon { hwnd, title, body } => {
                let exe = self.st.tray.iter().find(|i| i.hwnd == hwnd).and_then(|i| util::process_path(tray::owner_pid(i))).unwrap_or_default();
                let id = self.st.apps.iter().find(|a| a.target.eq_ignore_ascii_case(&exe)).map_or(exe, |a| a.id.clone());
                if !self.st.cfg.alerts.muted.contains(&id) {
                    let app = self.st.app_name(&id);
                    self.toast(notify::Note { id: 0, app, aumid: id, title, body, at: util::now(), face: None, link: None });
                }
            }
        }
    }
    /// Say when a limit is nearly used up, and when it is back.
    fn limits(&mut self) {
        let now = util::now();
        let seats = usage::seats(&self.st.cfg.ai, &self.st.accounts);
        let mut news = vec![];
        for (p, seat) in self.st.accounts.iter().zip(seats) {
            for w in &p.windows {
                let is = w.current(now);
                let was = self.used_up.insert((p.id.clone(), w.label.clone(), w.length), is.used);
                if let Some(t) = was.and_then(|was| usage::turn(was, is.used)).filter(|_| seat != Seat::Hidden) {
                    news.push((p.name.clone(), t, is));
                }
            }
        }
        if self.st.cfg.ai.warn && !self.quiet() {
            for (name, t, w) in news {
                let what = crate::views::widgets::window_name(&w);
                let limit = |used| crate::views::bar::limit(&self.st.cfg.ai, used);
                match t {
                    Turn::NearlyOut if w.resets_at > now => {
                        self.say(&format!("{name}: {}", tr("limit nearly used up")), &format!("{what}: {}, {} {}", limit(w.used), tr("resets in"), smooth_core::date::span(w.resets_at - now)))
                    }
                    Turn::NearlyOut => self.say(&format!("{name}: {}", tr("limit nearly used up")), &format!("{what}: {}", limit(w.used))),
                    Turn::Fresh => self.say(&format!("{name}: {}", tr("limit is back")), &what),
                }
            }
        }
    }
    /// Agents have moved on. What matters most is told, unless the user is looking at T3 Code anyway.
    fn agents(&mut self, now: Option<Vec<Agent>>) {
        let was = std::mem::replace(&mut self.st.agents, now);
        self.dirty |= topic::APPS | topic::PILL;
        let (Some(was), Some(now)) = (was, &self.st.agents) else { return };
        let mut news = smooth_core::agents::news(&was, now);
        news.retain(|a| a.phase.wanted(self.st.cfg.alerts.agents));
        let Some(a) = news.into_iter().max_by_key(|a| (a.phase.waits(), a.phase == Phase::Failed)).cloned() else { return };
        let app = self.st.t3().map_or(String::new(), |a| a.id.clone());
        let looking = !app.is_empty() && self.st.owner.get(&self.st.active) == Some(&app);
        if looking || self.quiet() {
            return;
        }
        let body = [crate::views::bar::doing(a.phase), a.project.as_str()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · ");
        self.say(&a.title, &body);
        if let Some(t) = &mut self.st.toast {
            (t.note.app, t.note.aumid, t.to) = ("T3 Code".into(), app, To::Thread(a.id));
        }
    }
    // New versions.

    /// The first moments of this copy. If it is an update, or one that had to be taken back, that is worth a word.
    fn arrived(&mut self) {
        let kept = file("timer.json");
        if kept.exists() {
            let t: KeptTimer = store::load(&kept);
            let _ = std::fs::remove_file(kept);
            if let Some(ms) = t.now(util::now()) {
                let left = Duration::from_millis(ms as u64);
                self.st.timer = Some(Timer { total: t.total, ends: Instant::now() + left, paused: t.paused.then_some(left), focus: t.focus });
            }
        }
        let was = self.memory.clone();
        let own = Version::own();
        let news = self.memory.begin(own);
        if self.memory != was {
            crate::install::refresh();
            let _ = store::save(&crate::update::memory_file(), &self.memory);
        }
        // Whoever has just updated may ask at once what is new. Otherwise there is no hurry, and maybe no network yet.
        if !self.run.hands_off {
            self.after(Tick::Update, if news == Some(News::Updated) { 1000 } else { 40_000 });
        }
        // By then the old copy has seen that this one is well.
        self.after(Tick::Clean, 40_000);
        let own = own.to_string();
        match news {
            Some(News::Updated) => self.say_update(&tr("Layers is now {}").replace("{}", &own), tr("Click to see what is new")),
            Some(News::Failed(v)) => self.say_update(&tr("Layers {} did not start").replace("{}", &v), &tr("So this is {} again").replace("{}", &own)),
            None => {}
        }
    }
    /// A word about a version; a click on it shows more.
    fn say_update(&mut self, title: &str, body: &str) {
        self.say(title, body);
        if let Some(t) = &mut self.st.toast {
            t.to = To::Update;
            t.until += Duration::from_secs(6);
        }
    }
    pub fn look_for_update(&mut self) {
        if !self.st.update.busy() && self.st.update.stage != Stage::Looking {
            self.st.update.stage = Stage::Looking;
            self.dirty |= topic::UPDATE;
            crate::update::look(&self.link);
        }
    }
    pub fn fetch_update(&mut self, automatic: bool) {
        let u = &mut self.st.update;
        if u.busy() || (automatic && (!self.st.cfg.general.auto_update || u.stage == Stage::Downloaded)) {
            return;
        }
        let Some(r) = u.newer().cloned() else { return };
        if automatic && self.memory.blocked == r.version.to_string() {
            return;
        }
        u.stage = Stage::Fetching(0.0);
        self.dirty |= topic::UPDATE;
        crate::update::fetch(&self.link, r, automatic);
    }
    fn newest(&mut self, a: Answer) {
        let u = &mut self.st.update;
        if u.busy() {
            return;
        }
        let asked = u.stage == Stage::Looking;
        let downloaded = u.stage == Stage::Downloaded;
        u.stage = Stage::Rest;
        match a {
            Answer::Newest(r) => {
                if downloaded && u.release.as_ref().is_some_and(|old| old.sum == r.sum) {
                    u.stage = Stage::Downloaded;
                }
                (u.release, u.looked) = (Some(r), Some(util::local_now()));
            }
            Answer::Nothing | Answer::Invalid => {
                if downloaded {
                    crate::update::cancel();
                }
                (u.release, u.looked) = (None, Some(util::local_now()));
                if matches!(a, Answer::Invalid) {
                    u.stage = Stage::Failed(tr("The release is missing a verifiable Layers archive").into());
                }
            }
            Answer::Silence => {
                if downloaded {
                    u.stage = Stage::Downloaded;
                } else if asked || u.looked.is_none() {
                    u.stage = Stage::Failed(tr("GitHub could not be reached. Try again later.").into());
                }
                self.later(Tick::Update, 30 * 60_000);
                self.dirty |= topic::UPDATE;
                return;
            }
        }
        self.dirty |= topic::UPDATE;
        // Told once for each version, and not while somebody wants quiet. A later look tells it then.
        let Some(v) = self.st.update.newer().map(|r| r.version) else { return };
        self.fetch_update(true);
        let looking = asked || matches!(self.panel(), Some(What::Update));
        if (looking || !self.quiet() && self.game.is_none()) && self.memory.tell(v) {
            let _ = store::save(&crate::update::memory_file(), &self.memory);
            if looking {
                return;
            }
            self.say_update(&tr("Layers {} is here").replace("{}", &v.to_string()), tr("Click to see what is new"));
        }
    }
    /// A timer goes on in the next copy.
    fn keep_timer(&self) {
        if let Some(t) = &self.st.timer {
            let t = KeptTimer { total: t.total, left: t.left().as_millis() as i64, at: util::now(), paused: t.paused.is_some(), focus: t.focus };
            let _ = store::save(&file("timer.json"), &t);
        }
    }

    fn timer_done(&mut self) {
        let Some(t) = self.st.timer.take() else { return };
        unsafe {
            let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(MB_ICONASTERISK);
        }
        let len = smooth_core::date::exact(t.total);
        self.say(if t.focus { tr("Focus is over") } else { tr("Time is up") }, &len);
        self.dirty |= topic::TIMER;
    }

    // Settings and files.

    /// Change the settings and do whatever follows from the change.
    pub fn set(&mut self, f: impl FnOnce(&mut Config)) {
        let mut was = self.st.cfg.clone();
        f(&mut self.st.cfg);
        self.st.cfg.repair();
        let now = self.st.cfg.clone();
        if was == now {
            return;
        }
        if smooth_core::appearance::Appearance::from(&was.look) != smooth_core::appearance::Appearance::from(&now.look) {
            self.st.appearance = Default::default();
        }
        if was.general.startup_sound && !now.general.startup_sound {
            crate::brand::stop();
        }
        if was.general.resource_mode != now.general.resource_mode {
            self.cancel(Tick::Stats);
            self.hover_music(false);
            self.cancel_mod_hover();
            self.measure_resources();
        }
        if self.st.displays.iter().any(|d| was.bar.for_display(Some(&d.key)).music_star && !now.bar.for_display(Some(&d.key)).music_star) {
            self.hover_music(false);
        }
        let editing = self.st.editing_display.as_deref();
        let edge = now.bar.for_display(editing).edge;
        if was.bar.for_display(editing).edge != edge {
            let to = if edge == Edge::Top { 0.0 } else { 1.0 };
            if self.motion.reduced {
                self.st.preview_edge.set(to);
            } else {
                self.st.preview_edge.smooth_to(Instant::now(), to, self.motion.rejoin());
                self.after(Tick::SetupAnimation, 0);
            }
        }
        self.unsaved.config = true;
        self.after(Tick::Save, 400);
        // Lens strength is a shader constant. Dragging its slider should
        // neither rebuild the glass brushes nor invalidate all text layers.
        was.look.refraction = now.look.refraction;
        was.look.blur = now.look.blur;
        was.look.fringe = now.look.fringe;
        was.look.stretch = now.look.stretch;
        was.look.liquid_preset = now.look.liquid_preset;
        if was == now {
            self.st.apply_optics();
            self.dirty |= topic::VIEW;
            return;
        }
        let change_renderer = was.general.resource_mode != now.general.resource_mode;
        if change_renderer || was.look != now.look || was.general.language != now.general.language {
            if was.look.font != now.look.font {
                self.gfx.shared.set_family(&now.look.font);
            }
            self.look();
            if change_renderer || was.look.glass != now.look.glass {
                self.walls.clear();
                self.wallpaper();
            }
            self.after(Tick::Restyle, 25);
        }
        let changed = |diff: fn(&smooth_core::config::BarStyle, &smooth_core::config::BarStyle) -> bool| {
            self.st.displays.iter().filter(|d| d.enabled).any(|d| diff(was.bar.for_display(Some(&d.key)), now.bar.for_display(Some(&d.key))))
        };
        let reflow = changed(|a, b| a.hidden_islands != b.hidden_islands || a.icons_only != b.icons_only || a.hidden_mods != b.hidden_mods || a.row_height() != b.row_height());
        let newly_enabled_ai = self.st.displays.iter().any(|d| {
            let key = Some(d.key.as_str());
            !was.bar.for_display(key).visible(Island::Ai, &was.bar.order) && now.bar.for_display(key).visible(Island::Ai, &now.bar.order)
        });
        let redecorate = changed(|a, b| {
            a.magnify != b.magnify
                || a.icon_size != b.icon_size
                || a.bare_mods != b.bare_mods
                || a.bare_islands != b.bare_islands
                || a.shows(BarPart::Background) != b.shows(BarPart::Background)
                || a.shows(BarPart::Shadow) != b.shows(BarPart::Shadow)
        });
        let topology = changed(|a, b| a.edge != b.edge) || was.bar.all_screens != now.bar.all_screens || was.bar.hidden_monitors != now.bar.hidden_monitors;
        let scale_changed = was.general.size != now.general.size;
        let scaled = !topology && scale_changed && self.screens.iter_mut().all(|s| s.rescale(&self.st).is_ok());
        if topology || scale_changed && !scaled {
            let open = self.shown.panel.clone();
            self.start_over();
            // Stay in the settings while trying things out.
            if let Some(p) = open {
                self.open(p.what, Some(p.monitor), None);
            }
        } else if scaled {
            let ratio = was.general.size.factor() / now.general.size.factor();
            self.fit_pins(ratio);
            if let Some(p) = &mut self.shown.panel {
                p.from = p.from.scale(ratio);
            }
            self.close_menu();
            self.shown.tip = None;
            self.hover = None;
            self.pointer = None;
            self.resize_icons();
            self.restyle();
        }
        let g = |c: &Config| {
            let g = &c.general;
            (g.desktop_ready(), g.replace_taskbar, g.win_key, g.alt_tab, g.media_keys, g.clips_key && c.feeds.clipboard, c.bar.reserve_space, c.bar.hide)
        };
        if g(&was) != g(&now) {
            self.take_over();
            self.look_around();
        } else if reflow || scaled || was.bar.order != now.bar.order {
            self.reserve();
        }
        if was.general.drag_hover_windows != now.general.drag_hover_windows {
            self.cancel_drag_hover();
            if self.soft && matches!(self.panel(), Some(What::Windows(_))) {
                self.close(false);
            }
            for s in &mut self.screens {
                s.mask(&self.st);
            }
            if !now.general.drag_hover_windows {
                self.later(Tick::DragRelease, 60);
            }
        }
        if (was.alerts.bluetooth_low, was.alerts.bluetooth_threshold) != (now.alerts.bluetooth_low, now.alerts.bluetooth_threshold) {
            self.st.device_low = None;
            self.st.charge = Default::default();
            let _ = self.to.net.send(net::Cmd::ChargeAlerts(now.alerts.bluetooth_low));
        }
        if was.search.palette_hotkey != now.search.palette_hotkey || was.search.palette_shortcut != now.search.palette_shortcut {
            self.sync_palette();
        }
        if was.general.space_keys != now.general.space_keys || was.spaces.len() != now.spaces.len() {
            self.take_keys();
        }
        if !now.alerts.shots || !now.feeds.clipboard {
            self.drop_shot();
        }
        if was.weather.town != now.weather.town {
            self.st.weather = None;
            self.st.towns.clear();
            self.later(Tick::Weather, 0);
        }
        if was.feeds.calendars != now.feeds.calendars {
            self.st.events.clear();
            self.later(Tick::Calendars, 0);
        }
        if was.alerts.agents != now.alerts.agents {
            self.after(Tick::Agents, 0);
        }
        if was.ai != now.ai || newly_enabled_ai {
            self.after(Tick::Limits, 0);
        }
        if was.general.auto_update && !now.general.auto_update {
            crate::update::cancel();
            if self.st.update.stage == Stage::Downloaded {
                self.st.update.stage = Stage::Rest;
            }
        }
        if now.general.updates && !was.general.updates {
            self.look_for_update();
        } else if now.general.auto_update && !was.general.auto_update {
            self.fetch_update(true);
        }
        if was.feeds.github != now.feeds.github {
            self.st.github.clear();
            self.later(Tick::Github, 0);
        }
        if was.bar.pins != now.bar.pins || was.bar.hidden_apps != now.bar.hidden_apps {
            self.windows();
        }
        if was.bar.pins != now.bar.pins || was.bar.start_pins != now.bar.start_pins {
            crate::search::pins_changed(&mut self.st);
        }
        if was.bar.icons != now.bar.icons || redecorate {
            self.after(Tick::Restyle, 0);
        }
        self.dirty = topic::ALL;
    }

    pub fn save(&mut self) {
        let u = std::mem::take(&mut self.unsaved);
        let st = &self.st;
        let mut ok = true;
        if u.config {
            ok &= st.cfg.save(&file("config.toml")).is_ok();
        }
        if u.todos {
            ok &= store::save(&file("todos.json"), &st.todos).is_ok();
        }
        if u.own {
            ok &= store::save(&file("events.json"), &st.own).is_ok();
        }
        if u.stash {
            ok &= store::save(&file("stash.json"), &st.stash).is_ok();
        }
        if u.screen {
            ok &= store::save(&file("screen.json"), &st.screen).is_ok();
        }
        if !ok {
            // The disk may be full or busy; what is not written yet is not forgotten.
            self.unsaved = u;
            self.later(Tick::Save, 30_000);
        }
    }

    pub fn quit(&mut self) {
        self.quit = true;
    }
    fn leave(&mut self) {
        self.cancel_drag_hover();
        self.st.palette_key.sync(None, |id, on| win::palette_key(self.host, id, on));
        self.drop_mod_web();
        self.pinned_web.clear();
        self.st.mods.items.clear();
        self.stop_spotify();
        self.music = Default::default();
        self.screen_time();
        self.save();
        audio::stop_listening();
        keys::stop();
        if !self.run.trial {
            self.release_taskbar(Duration::from_secs(3));
        }
        self.screens.clear();
    }

    // For the parts of the program that live in other files.

    pub fn link_host(&self) -> isize {
        self.host
    }
    /// Whose keyboard it was before a panel took it, or 0.
    pub fn before(&self) -> isize {
        self.before
    }
}

/// Start the interface and stay in it until the end.
pub fn start(run: Run, setup: bool) -> Result<()> {
    unsafe { RoInitialize(RO_INIT_SINGLETHREADED)? };
    // Animations need it for as long as the thread runs.
    let _queue =
        unsafe { CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })? };
    // For dragging things onto the bar.
    unsafe { windows::Win32::System::Ole::OleInitialize(None)? };
    let mut app = App::new(run)?;
    if setup && !matches!(app.panel(), Some(What::Welcome(_))) {
        app.open(What::Welcome(SetupStep::Splash), None, None);
    }
    win::ready(app.host);
    app.main_loop();
    Ok(())
}

#[test]
#[ignore = "Windows desktop, isolated profile, mock audio and network commands"]
fn status_right_click_targets_mixer_and_connections() -> Result<()> {
    use crate::win::Button;
    use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
    assert!(util::home_override().is_some() && !util::data_dir().exists());
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        windows::Win32::System::Ole::OleInitialize(None)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let mut app = App::new(Run { trial: true, hands_off: true, screens: 0 })?;
    let (sound, audio_commands) = std::sync::mpsc::channel();
    let (network, net_commands) = std::sync::mpsc::channel();
    app.to.audio = sound;
    app.to.net = network;
    app.shown = Shown::default();
    app.st.net = net::Net { wifi: Some(true), bluetooth: Some(false), ..Default::default() };
    app.st.sound = audio::Sound {
        device: "a".into(),
        devices: vec![audio::Device { id: "a".into(), name: "Speakers".into(), headphones: false }, audio::Device { id: "b".into(), name: "Headphones".into(), headphones: true }],
        sessions: vec![audio::Session { exe: "fixture".into(), volume: 0.1, muted: false, playing: true }],
        ..Default::default()
    };
    let bar = Slot::Bar(Island::Status);
    let click = |app: &mut App, slot: Slot, button: Button, matches: fn(&Act) -> bool| {
        let screen = &app.screens[0];
        let s = screen.surface(slot).unwrap();
        let p = s
            .page
            .order()
            .into_iter()
            .find(|&p| {
                let spot = s.page.spot(p).unwrap();
                matches(if button == Button::Right { &spot.alt } else { &spot.act })
            })
            .expect("missing action");
        let r = screen.spot(slot, p).unwrap().1;
        let (h, x, y) = (screen.input, (r.cx() * screen.scale).round() as i32, (r.cy() * screen.scale).round() as i32);
        app.input(Ev::Press(h, button, x, y));
        app.input(Ev::Release(h, button, x, y));
        app.settle();
    };
    for (edge, floating) in [(Edge::Bottom, false), (Edge::Top, true)] {
        app.set(|cfg| {
            cfg.bar.order = vec![Island::Apps, Island::Status];
            cfg.bar.edge = edge;
            cfg.bar.floating_panels = floating;
            cfg.look.animations = false;
        });
        app.settle();
        let panel = if floating { Slot::Pop } else { bar };
        click(&mut app, bar, Button::Right, |a| matches!(a, Act::Open(What::Quick(Quick::Sound))));
        assert_eq!(app.panel(), Some(&What::Quick(Quick::Sound)));
        assert!(app.shown.menu.is_none());
        assert!(audio_commands.try_iter().any(|c| matches!(c, audio::Cmd::Watch(true))));
        click(&mut app, panel, Button::Left, |a| matches!(a, Act::Output(id) if id == "b"));
        assert!(audio_commands.try_iter().any(|c| matches!(c, audio::Cmd::Device(id) if id == "b")));
        click(&mut app, panel, Button::Left, |a| matches!(a, Act::Slide(Slide::App(_))));
        assert!(audio_commands.try_iter().any(|c| matches!(c, audio::Cmd::Session(id, v) if id == "fixture" && (v - 0.5).abs() < 0.02)));
        app.close(false);
        app.settle();
        click(&mut app, bar, Button::Right, |a| matches!(a, Act::Open(What::Quick(Quick::Connections))));
        assert_eq!(app.panel(), Some(&What::Quick(Quick::Connections)));
        assert!(app.shown.menu.is_none());
        click(&mut app, panel, Button::Left, |a| matches!(a, Act::Open(What::Quick(Quick::Wifi))));
        assert_eq!(app.panel(), Some(&What::Quick(Quick::Wifi)));
        app.input(Ev::Key(VK_ESCAPE.0));
        app.settle();
        assert_eq!(app.panel(), Some(&What::Quick(Quick::Connections)));
        click(&mut app, panel, Button::Left, |a| matches!(a, Act::Open(What::Quick(Quick::Bluetooth))));
        assert_eq!(app.panel(), Some(&What::Quick(Quick::Bluetooth)));
        click(&mut app, panel, Button::Left, |a| matches!(a, Act::Open(What::Quick(Quick::Connections))));
        assert_eq!(app.panel(), Some(&What::Quick(Quick::Connections)));
        assert!(!net_commands.try_iter().any(|c| matches!(c, net::Cmd::WifiPower(_) | net::Cmd::BluetoothPower(_))));
        app.close(false);
        app.settle();
        click(&mut app, bar, Button::Left, |a| matches!(a, Act::Toggle(What::Quick(Quick::Main))));
        assert_eq!(app.panel(), Some(&What::Quick(Quick::Main)));
        app.close(false);
        app.settle();
    }
    Ok(())
}

#[test]
#[ignore = "Windows desktop, isolated profile, trial mode"]
fn settings_drag_keeps_one_live_sheet_with_search_and_navigation() -> Result<()> {
    use crate::win::Button;
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_ESCAPE, VK_RETURN};
    assert!(util::home_override().is_some() && !util::data_dir().exists());
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        windows::Win32::System::Ole::OleInitialize(None)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let mut app = App::new(Run { trial: true, hands_off: true, screens: 0 })?;
    app.set(|c| c.look.animations = false);
    app.open(What::Settings(Page::Bar), None, None);
    app.settle();
    let n = app.screens.iter().position(|s| s.m.id == app.st.monitor).unwrap();
    let screen = &app.screens[n];
    let (h, scale) = (screen.input, screen.scale);
    let sheet = screen.surface(Slot::Sheet).unwrap();
    let root = sheet.glass.root.clone();
    let r = sheet.rect;
    let (x, y) = ((r.cx() * scale) as i32, (r.cy() * scale) as i32);
    app.input(Ev::Press(h, Button::Middle, x, y));
    app.input(Ev::Move(h, x + 120, y + 34));
    app.input(Ev::Release(h, Button::Middle, x + 120, y + 34));
    app.settle();
    let pin = app.shown.settings_pin().unwrap();
    let (slot, fixed) = (pin.slot, pin.rect);
    assert!(app.panel().is_none() && app.screens[n].surface(Slot::Sheet).is_none());
    assert_eq!(app.screens[n].surface(slot).unwrap().glass.root, root);
    assert!(fixed != r && fixed.right() <= app.screens[n].ctx.w && fixed.bottom() <= app.screens[n].ctx.h);
    app.event(Ev::Active(h, false));
    app.settle();
    let click = |app: &mut App, slot, matches: fn(&Act) -> bool| {
        let s = app.screens[n].surface(slot).unwrap();
        let p = s.page.order().into_iter().find(|&p| matches(&s.page.spot(p).unwrap().act)).expect("missing control");
        let b = s.page.place(p).unwrap().offset(s.rect.x, s.rect.y);
        let (x, y) = ((b.cx() * scale).round() as i32, (b.cy() * scale).round() as i32);
        app.input(Ev::Press(h, Button::Left, x, y));
        app.input(Ev::Release(h, Button::Left, x, y));
        app.settle();
    };
    click(&mut app, slot, |a| matches!(a, Act::Open(What::Settings(Page::General))));
    assert_eq!(app.shown.settings_pin().unwrap().panel.what, What::Settings(Page::General));
    assert_eq!(app.screens[n].surface(slot).unwrap().rect, fixed);
    click(&mut app, slot, |a| matches!(a, Act::Field(Field::Settings)));
    let query = tr("Blur");
    for c in query.chars() {
        app.input(Ev::Char(c));
    }
    app.settle();
    app.input(Ev::Key(VK_RETURN.0));
    app.settle();
    assert!(matches!(app.st.setting, Some((Page::Effects, _))));
    assert_eq!(app.shown.pinned.len(), 1);
    app.input(Ev::Key(VK_ESCAPE.0));
    app.settle();
    assert_eq!(app.st.draft(Field::Settings), query);
    assert_eq!(app.shown.settings_pin().unwrap().panel.what, What::Settings(Page::General));
    click(&mut app, slot, |a| matches!(a, Act::CenterSettings));
    assert!(app.shown.pinned.is_empty());
    assert_eq!(app.st.draft(Field::Settings), query);
    click(&mut app, Slot::Sheet, |a| matches!(a, Act::PinSettings));
    let slot = app.shown.settings_pin().unwrap().slot;
    app.open(What::Quick(Quick::Main), None, None);
    app.settle();
    assert!(app.shown.settings_pin().is_some());
    app.close(false);
    app.settle();
    click(&mut app, slot, |a| matches!(a, Act::Close));
    assert!(app.shown.settings_pin().is_none() && app.panel().is_none());
    Ok(())
}

#[test]
#[ignore = "Windows desktop, isolated profile, trial mode"]
fn today_confirmations_and_timed_tasks_use_the_intended_destination() -> Result<()> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_ESCAPE, VK_RETURN};
    assert!(util::home_override().is_some() && !util::data_dir().exists());
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        windows::Win32::System::Ole::OleInitialize(None)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let mut app = App::new(Run { trial: true, hands_off: true, screens: 0 })?;
    let (mock, commands) = std::sync::mpsc::channel();
    app.to.notes = mock;
    let home = What::Home(Island::Status);
    app.open(home.clone(), None, None);
    assert_eq!(app.st.tab, Tab::Todo);
    let at = app.keyboard();
    let text = "Lunch 13:00";
    app.st.drafts.insert(Field::Todo, TextBox::new(text));
    app.act(Act::KeepTask, at);
    assert!(app.st.own.is_empty());
    assert_eq!(app.st.todos[0].text, text);
    app.st.drafts.insert(Field::Todo, TextBox::new(text));
    app.submit(Field::Todo);
    assert_eq!(app.st.own.len(), 1);
    app.act(Act::TodoDone(0), at);
    app.st.drafts.insert(Field::Todo, TextBox::new("Unsubmitted"));
    let ask = Act::Open(What::Menu(Menu::Clear(Tab::Todo, 1)));
    app.act(ask.clone(), at);
    app.settle();
    app.input(Ev::Key(VK_RETURN.0));
    app.input(Ev::Key(VK_RETURN.0));
    assert!(app.shown.menu.is_none());
    assert_eq!(app.st.draft(Field::Todo), "Unsubmitted");
    assert_eq!(app.st.todos.len(), 1);
    app.act(ask, at);
    app.act(Act::TodoClear, crate::acts::At { slot: Slot::Menu, ..at });
    assert!(app.st.todos.is_empty());
    app.st.stash.push(StashKind::Text("pinned".into()), 1, None);
    app.st.stash.items[0].pinned = true;
    app.st.stash.push(StashKind::Text("temporary".into()), 2, None);
    app.act(Act::Tab(Tab::Stash), at);
    let ask = Act::Open(What::Menu(Menu::Clear(Tab::Stash, 1)));
    app.act(ask.clone(), at);
    app.input(Ev::Key(VK_ESCAPE.0));
    assert_eq!(app.st.stash.items.len(), 2);
    app.act(ask, at);
    app.st.stash.push(StashKind::Text("late arrival".into()), 3, None);
    app.act(Act::StashClear, crate::acts::At { slot: Slot::Menu, ..at });
    assert_eq!(app.st.stash.items.len(), 3);
    assert!(matches!(app.shown.menu.as_ref().map(|m| &m.what), Some(What::Menu(Menu::Clear(Tab::Stash, 2)))));
    app.act(Act::StashClear, crate::acts::At { slot: Slot::Menu, ..at });
    assert_eq!(app.st.stash.items.len(), 1);
    assert!(app.st.stash.items[0].pinned);
    app.st.notes = vec![notify::Note { id: 1, app: "fixture".into(), aumid: String::new(), title: "Test".into(), body: String::new(), at: 1, face: None, link: None }];
    app.act(Act::Tab(Tab::Notes), at);
    let ask = Act::Open(What::Menu(Menu::Clear(Tab::Notes, 1)));
    app.act(ask.clone(), at);
    app.input(Ev::Key(VK_ESCAPE.0));
    assert!(app.shown.menu.is_none() && app.panel() == Some(&home));
    assert!(commands.try_recv().is_err() && app.st.notes.len() == 1);
    app.act(ask, at);
    app.settle();
    let menu = app.screen(at.monitor).unwrap().surface(Slot::Menu).unwrap();
    assert!(matches!(menu.page.out.spots[0].act, Act::None));
    let clear = menu.page.out.spots[1].act.clone();
    app.act(clear, crate::acts::At { slot: Slot::Menu, ..at });
    assert!(matches!(commands.try_recv(), Ok(notify::Cmd::Clear)));
    assert!(app.st.notes.is_empty());
    Ok(())
}

#[test]
#[ignore = "Windows desktop, isolated profile, trial mode"]
fn middle_click_detaches_a_widget_until_its_own_close_button_is_pressed() -> Result<()> {
    use crate::win::Button;
    assert!(util::home_override().is_some() && !util::data_dir().exists());
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        windows::Win32::System::Ole::OleInitialize(None)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let mut app = App::new(Run { trial: true, hands_off: true, screens: 0 })?;
    app.set(|c| {
        c.bar.order = vec![Island::Cpu, Island::Apps, Island::Pill, Island::Status];
        c.bar.set_island(Island::Cpu, true);
        c.look.animations = false;
    });
    app.settle();
    let (h, monitor, scale) = (app.screens[0].input, app.screens[0].m.id, app.screens[0].scale);
    let click = |app: &mut App, button, r: Rect| {
        let (h, scale) = (app.screens[0].input, app.screens[0].scale);
        let (x, y) = ((r.cx() * scale).round() as i32, (r.cy() * scale).round() as i32);
        app.input(Ev::Press(h, button, x, y));
        app.input(Ev::Release(h, button, x, y));
        app.settle();
    };
    let cpu = What::Widget(Island::Cpu);
    app.open(cpu.clone(), Some(monitor), None);
    app.settle();
    let initial = app.screens[0].surface(Slot::Pop).unwrap().rect;
    click(&mut app, Button::Middle, initial);
    assert!(app.panel().is_none(), "the pinned widget must free the ordinary panel slot");
    app.event(Ev::Active(h, false));
    app.settle();
    let (slot, _) = app.screens[0].hit(&app.st, initial.cx(), initial.cy()).expect("lost widget on focus change");
    let pinned = app.screens[0].surface(slot).unwrap();
    assert_eq!(pinned.what, cpu);
    let fixed = pinned.rect;
    let change_layer = |app: &mut App, label: &'static str| {
        let host = app.screens[0].input_for(slot);
        let (x, y) = ((fixed.cx() * scale) as i32, (fixed.y * scale + 8.) as i32);
        app.input(Ev::Press(host, Button::Right, x, y));
        app.input(Ev::Release(host, Button::Right, x, y));
        app.settle();
        let menu = app.screens[0].surface(Slot::Menu).unwrap();
        let command = menu.page.out.spots.iter().find(|p| p.label == tr(label)).unwrap().r.offset(menu.rect.x, menu.rect.y);
        click(app, Button::Left, command);
    };
    change_layer(&mut app, "Pin to desktop");
    let lower = app.screens[0].input_for(slot);
    assert_ne!(lower, h);
    assert_eq!(app.screens[0].surface(slot).unwrap().rect, fixed);
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::*;
        assert_eq!(GetWindowLongW(util::hwnd(lower), GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0, 0);
        assert_ne!(GetWindowLongW(util::hwnd(h), GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0, 0);
        use windows::Win32::Graphics::Gdi::*;
        let takes_click = |host| {
            let region = CreateRectRgn(0, 0, 0, 0);
            let _ = GetWindowRgn(util::hwnd(host), region);
            let contains = PtInRegion(region, (fixed.cx() * scale) as i32, (fixed.cy() * scale) as i32).as_bool();
            let _ = DeleteObject(region.into());
            contains
        };
        assert!(takes_click(lower));
        assert!(!takes_click(h), "upper layer would swallow clicks meant for other applications");
    }
    change_layer(&mut app, "Keep above windows");
    assert_eq!(app.screens[0].input_for(slot), h);
    let pinned = app.screens[0].surface(slot).unwrap();
    let close = pinned.page.out.spots.iter().find(|s| matches!(s.act, Act::Close)).expect("missing close button").r.offset(fixed.x, fixed.y);
    assert_eq!(app.screens[0].hit(&app.st, close.cx(), close.cy()).unwrap().0, slot);
    click(&mut app, Button::Middle, fixed);
    app.open(What::Quick(Quick::Main), Some(monitor), None);
    app.settle();
    assert_eq!(app.screens[0].surface(slot).unwrap().rect, fixed);
    app.event(Ev::Active(h, false));
    app.input(Ev::Key(windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE.0));
    app.settle();
    assert_eq!(app.screens[0].surface(slot).unwrap().rect, fixed);
    click(&mut app, Button::Left, close);
    assert!(app.screens[0].surface(slot).is_none());
    assert!(app.screens[0].hit(&app.st, fixed.cx(), fixed.cy()).is_none());
    assert_eq!(app.screens[0].surface(Slot::Bar(Island::Cpu)).unwrap().what, What::Island(Island::Cpu));
    app.open(cpu.clone(), Some(monitor), None);
    app.settle();
    let panel = app.screens[0].surface(Slot::Pop).unwrap().rect;
    click(&mut app, Button::Middle, panel);
    app.set(|c| c.general.size = smooth_core::config::Size::Larger);
    app.settle();
    let s = &app.screens[0];
    let r = s.surface(slot).unwrap().rect;
    assert!(r.right() <= s.ctx.w && r.bottom() <= s.ctx.h, "pin outside of the rescaled screen");
    app.set(|c| c.bar.edge = Edge::Top);
    app.settle();
    let s = &app.screens[0];
    let pin = s.surface(slot).expect("pin lost after moving the row to another edge");
    assert_eq!(pin.what, cpu);
    assert!(pin.rect.y > s.island(Island::Cpu).unwrap().bottom());
    assert!(pin.page.out.spots.iter().any(|s| matches!(s.act, Act::Close)));
    let row = app.screens[0].island(Island::Status).unwrap();
    click(&mut app, Button::Right, row);
    let menu = app.screens[0].surface(Slot::Menu).unwrap();
    assert!(matches!(menu.page.out.spots[0].act, Act::CustomizeBar(Page::BarDetails)));
    let remove = menu.page.out.spots.iter().find(|p| matches!(p.act, Act::HideCapsule(Island::Status))).unwrap().r.offset(menu.rect.x, menu.rect.y);
    click(&mut app, Button::Left, remove);
    assert!(!app.st.bar_island(monitor, Island::Status));
    let menu = app.screens[0].surface(Slot::Menu).unwrap();
    let restore = menu.page.out.spots[0].r.offset(menu.rect.x, menu.rect.y);
    click(&mut app, Button::Left, restore);
    assert!(app.st.bar_island(monitor, Island::Status));
    Ok(())
}

#[test]
#[ignore = "Windows desktop, isolated profile, trial mode"]
fn resource_title_changes_reuse_app_matching() -> Result<()> {
    assert!(util::home_override().is_some() && !util::data_dir().exists());
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        windows::Win32::System::Ole::OleInitialize(None)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let mut app = App::new(Run { trial: true, hands_off: true, screens: 0 })?;
    app.st.apps = (0..256).map(|i| os::apps::App { id: format!("app{i}"), target: format!(r"C:\Tool{i}\tool.exe"), ..Default::default() }).collect();
    let mut list: Vec<_> = (1..=16)
        .map(|hwnd| wins::Win { hwnd, title: format!("Document {hwnd}"), aumid: String::new(), exe: format!(r"C:\Other{hwnd}\viewer.exe"), pid: hwnd as u32, minimized: false, monitor: 1 })
        .collect();
    for w in &list {
        app.st.names.insert(w.exe.clone(), "Viewer".into());
    }
    app.update_tasks(list.clone());
    app.dirty = 0;
    let old = app.st.tasks.as_ptr();
    let now = Instant::now();
    list[0].title = "Document renamed".into();
    list[0].minimized = true;
    list[1].monitor = 2;
    app.update_tasks(list.clone());
    let kept = old == app.st.tasks.as_ptr();
    for _ in 1..50 {
        app.update_tasks(list.clone());
    }
    eprintln!("window matching (16 windows, 256 installed apps) {:?}/event", now.elapsed() / 50);
    assert_eq!(app.st.wins, list);
    assert_ne!(app.dirty & topic::APPS, 0);
    assert!(kept, "a title change rebuilt the task list");
    list[0].aumid = "app7".into();
    app.update_tasks(list.clone());
    assert_eq!(app.st.owner[&1], "app7");
    app.st.apps.clear();
    app.match_tasks(&list);
    assert_eq!(app.st.owner[&1], list[0].exe);
    assert!(!app.st.tasks.iter().any(|t| t.id == "app7"));
    Ok(())
}

#[test]
#[ignore = "Windows desktop, isolated profile, trial mode"]
fn resource_comparison_samples_once_per_selection() -> Result<()> {
    use smooth_core::config::ResourceMode;
    assert!(util::home_override().is_some() && !util::data_dir().exists());
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        windows::Win32::System::Ole::OleInitialize(None)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let mut app = App::new(Run { trial: true, hands_off: true, screens: 0 })?;
    let readings = |app: &mut App| {
        app.settle();
        let page = &app.screen(app.st.monitor).unwrap().surface(Slot::Sheet).unwrap().page;
        page.order().iter().filter_map(|&p| page.spot(p)).filter(|s| s.detail.contains('%') && s.detail.contains(tr("MiB"))).map(|s| s.label.clone()).collect::<Vec<_>>()
    };
    app.timers.clear();
    app.open(What::Settings(Page::Resources), None, None);
    let timer = Tick::Resources;
    let advance = |app: &mut App| {
        assert!(app.waiting(timer));
        app.cancel(timer);
        app.tick(timer);
        let until = Instant::now() + Duration::from_secs(8);
        loop {
            let msg = app.rx.recv_timeout(until.saturating_duration_since(Instant::now())).expect("measurement worker");
            if matches!(msg, Msg::ResourceSample(..)) {
                app.message(msg);
                break;
            }
        }
    };
    advance(&mut app);
    app.set(|c| c.general.resource_mode = ResourceMode::Performance);
    advance(&mut app);
    assert!(readings(&mut app).is_empty(), "mixed two different modes in one reading");
    std::thread::sleep(Duration::from_millis(80));
    advance(&mut app);
    assert!(!app.waiting(timer), "meter still polling");
    assert_eq!(readings(&mut app), [tr("Performance mode")]);
    let result = app.st.resources.results[0].1.as_ref().unwrap();
    assert!(result.fps > 0. && result.cpu_p95.is_some_and(|t| t > 0.));
    app.set(|c| c.general.resource_mode = ResourceMode::Quality);
    advance(&mut app);
    std::thread::sleep(Duration::from_millis(80));
    advance(&mut app);
    assert_eq!(readings(&mut app), [tr("Quality mode"), tr("Performance mode")]);
    app.open(What::Welcome(SetupStep::Resources), None, None);
    advance(&mut app);
    app.close(false);
    assert!(!app.waiting(timer));
    Ok(())
}

#[test]
#[ignore = "Windows desktop, isolated profile, trial mode"]
fn resource_timer_budgets_and_hover_are_applied_live() -> Result<()> {
    assert!(util::home_override().is_some() && !util::data_dir().exists());
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        windows::Win32::System::Ole::OleInitialize(None)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let mut app = App::new(Run { trial: true, hands_off: true, screens: 0 })?;
    app.load_mods_from(&std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../mods"));
    app.set(|c| c.bar.set_island(Island::Cpu, true));
    app.settle();
    assert!(app.st.mods.music_option("preload"));
    let delay = |app: &App, tick, from: Instant| app.timers.iter().find(|t| t.0 == tick).map(|t| t.1.saturating_duration_since(from).as_millis());
    for (mode, ms, hover) in [("quality", 2000, Some(120)), ("balanced", 3000, Some(350)), ("performance", 5000, None), ("super-performance", 5000, None)] {
        app.set(|c| c.general.resource_mode = Config::parse(&format!("[general]\nresource_mode='{mode}'")).general.resource_mode);
        assert!(!app.waiting(Tick::MusicPrime), "stale hover after changing mode");
        app.settle();
        app.sampling = app.measures();
        app.cancel(Tick::Stats);
        let start = Instant::now();
        app.demand();
        assert!(delay(&app, Tick::Stats, start).is_some_and(|t| (ms..ms + 100).contains(&t)), "{mode}");
        app.open(What::Widget(Island::Cpu), None, None);
        let start = Instant::now();
        app.settle();
        assert!(delay(&app, Tick::Stats, start).is_some_and(|t| t <= 1200), "open widget still on slow timer");
        app.close(false);
        let start = Instant::now();
        app.hover_music(true);
        let actual = delay(&app, Tick::MusicPrime, start);
        assert!(
            match hover {
                Some(ms) => actual.is_some_and(|t| (ms..ms + 100).contains(&t)),
                None => actual.is_none(),
            },
            "unexpected {mode} preload: {actual:?}"
        );
    }
    assert!(app.st.mods.music_option("preload"), "the user's mod preference was lost");
    app.set(|c| {
        c.bar.order = vec![Island::Disk, Island::Apps, Island::Pill, Island::Status];
        c.bar.set_island(Island::Cpu, false);
        c.bar.set_island(Island::Disk, true);
        c.bar.disk = smooth_core::config::DiskShows::Free;
    });
    app.settle();
    app.sampling = app.measures();
    assert_eq!(app.sampling, os::stats::Measures { disks: true, ..Default::default() });
    app.cancel(Tick::Stats);
    let start = Instant::now();
    app.demand();
    assert!(delay(&app, Tick::Stats, start).is_some_and(|t| (10000..10100).contains(&t)), "capacity-only badge woke a worker just to read the cache");
    Ok(())
}

#[test]
#[ignore = "Windows desktop, isolated profile, trial mode"]
fn perf_hidden_indicators_stop_polling_and_resume_when_needed() -> Result<()> {
    assert!(util::home_override().is_some() && !util::data_dir().exists());
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        windows::Win32::System::Ole::OleInitialize(None)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let mut app = App::new(Run { trial: true, hands_off: true, screens: 0 })?;
    app.shown = Shown::default();
    app.set(|c| c.bar.icons_only = true);
    app.settle();
    assert!(!app.waiting(Tick::Stats));
    assert!(!app.waiting(Tick::InputLanguage));
    app.open(What::Settings(Page::Look), None, None);
    app.settle();
    assert!(!app.waiting(Tick::InputLanguage), "icons-only preview woke the keyboard poller");
    app.set(|c| c.bar.icons_only = false);
    app.settle();
    assert!(app.waiting(Tick::InputLanguage));
    app.close(false);
    app.set(|c| {
        c.bar.icons_only = false;
        c.bar.order = vec![Island::Cpu, Island::Apps, Island::Pill, Island::Status];
        c.bar.set_island(Island::Cpu, true);
        c.bar.hidden_parts.push(BarPart::Language);
    });
    app.settle();
    assert!(app.waiting(Tick::Stats));
    assert_eq!(app.measures(), os::stats::Measures { cpu: true, ..Default::default() });
    assert!(!app.waiting(Tick::InputLanguage));
    app.set(|c| {
        c.bar.set_island(Island::Cpu, false);
        c.bar.hidden_parts.clear();
    });
    app.settle();
    assert!(!app.waiting(Tick::Stats));
    assert!(app.waiting(Tick::InputLanguage));
    app.open(What::Widget(Island::Cpu), None, None);
    app.settle();
    assert!(app.waiting(Tick::Stats));
    app.close(false);
    app.set(|c| c.bar.set_island(Island::Disk, true));
    app.settle();
    assert!(app.measures().disks && !app.measures().disk_activity);
    app.open(What::Widget(Island::Disk), None, None);
    app.settle();
    assert!(app.measures().disk_activity);
    app.close(false);
    app.set(|c| c.bar.disk = smooth_core::config::DiskShows::Activity);
    app.settle();
    assert!(app.measures().disk_activity);
    app.open(What::Player, None, None);
    app.settle();
    app.dirty = 0;
    app.tick(Tick::Second);
    assert_eq!(app.dirty & crate::views::topics(&What::Island(Island::Pill)), 0);
    assert_ne!(app.dirty & crate::views::topics(&What::Player), 0);
    Ok(())
}

#[test]
#[ignore = "uses the Windows desktop with a fresh profile and synthetic clipboard history"]
fn clipboard_upgrade_preserves_pins_and_rechecks_filters() -> Result<()> {
    use smooth_core::edit::TextBox;
    use smooth_core::stash::Stash;
    assert!(util::home_override().is_some() && !util::data_dir().exists());
    let path = file("stash.json");
    let history = serde_json::json!({"next": 4, "items": [
        {"id": 4, "at": 4, "pinned": false, "kind": {"Code": {"code":"313131","from":"fixture"}}},
        {"id": 3, "at": 3, "pinned": true, "kind": {"Code": {"code":"484848","from":"fixture"}}},
        {"id": 2, "at": 2, "pinned": false, "kind": {"Text":"313131"}},
        {"id": 1, "at": 1, "pinned": false, "kind": {"Files":["fixture.pdf"]}}
    ]});
    store::save(&path, &history).unwrap();
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        windows::Win32::System::Ole::OleInitialize(None)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let mut app = App::new(Run { trial: true, hands_off: true, screens: 0 })?;
    assert!(app.waiting(Tick::Save));
    app.save();
    let saved: Stash = store::load(&path);
    assert_eq!(saved.items, app.st.stash.items);
    assert_eq!(saved.items.iter().map(|i| i.id).collect::<Vec<_>>(), [3, 2, 1]);
    app.open(What::Clips, None, None);
    assert_eq!(app.panel(), Some(&What::Clips));
    app.st.drafts.insert(Field::Clips, TextBox::new("fixture.pdf"));
    app.list_clips();
    assert_eq!(app.st.clips, [1]);
    app.act(Act::StashClear, app.keyboard());
    assert_eq!(saved.items, app.st.stash.items);
    app.st.drafts.insert(Field::Clips, TextBox::default());
    app.list_clips();
    app.act(Act::StashClear, app.keyboard());
    app.save();
    assert_eq!(store::load::<Stash>(&path).items, [saved.items[0].clone()]);
    Ok(())
}

#[test]
#[ignore = "uses the Windows desktop with a fresh profile"]
fn wizard_splash_advances_once_and_respects_reduced_motion() -> Result<()> {
    assert!(util::home_override().is_some() && !util::data_dir().exists());
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        windows::Win32::System::Ole::OleInitialize(None)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let mut app = App::new(Run { trial: true, hands_off: true, screens: 0 })?;
    let splash = What::Welcome(SetupStep::Splash);
    let intro = What::Welcome(SetupStep::Intro);
    app.st.look.animations = true;
    app.set(|c| c.look.animations = false);
    assert!(app.motion.reduced && app.motion.panel().is_none());
    app.st.look.animations = false;
    app.set(|c| c.look.animations = true);
    assert!(app.motion.reduced, "Windows reduced motion wins");
    app.st.look.animations = true;
    app.look();
    assert!(!app.motion.reduced);
    app.open(splash.clone(), None, None);
    app.settle();
    assert!(app.st.intro_started.is_some() && app.waiting(Tick::SetupAnimation));
    app.animate_setup();
    assert_eq!(app.panel(), Some(&splash));
    app.st.intro_started = Some(Instant::now() - welcome::SPLASH_TIME);
    app.animate_setup();
    app.settle();
    assert_eq!(app.panel(), Some(&intro));
    app.open(What::Welcome(SetupStep::Appearance), None, None);
    app.settle();
    let art = Rc::downgrade(app.st.welcome_art.get().unwrap().as_ref().unwrap());
    let preview = Rc::downgrade(app.st.preview_art.get().unwrap().as_ref().unwrap());
    app.tick(Tick::Trim);
    assert!(art.upgrade().is_some() && preview.upgrade().is_some());
    app.close(false);
    app.tick(Tick::Trim);
    assert!(art.upgrade().is_none() && preview.upgrade().is_none(), "setup images still resident");
    app.open(splash.clone(), None, None);
    app.settle();
    let page = &app.screen(app.st.monitor).unwrap().surface(Slot::Sheet).unwrap().page;
    let skip = page.out.spots.first().unwrap().act.clone();
    app.act(skip, app.keyboard());
    app.settle();
    assert_eq!(app.panel(), Some(&intro));
    app.open(splash.clone(), None, None);
    app.settle();
    app.close(false);
    assert!(!app.waiting(Tick::SetupAnimation));
    app.motion.reduced = true;
    app.open(splash, None, None);
    assert_eq!(app.panel(), Some(&intro));
    assert!(!app.waiting(Tick::SetupAnimation));
    Ok(())
}

#[test]
#[ignore = "Windows desktop and isolated profile"]
fn v13_anchor_window() -> Result<()> {
    use crate::win::Button;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Gdi::*;
    assert!(util::home_override().is_some() && !util::data_dir().exists());
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        windows::Win32::System::Ole::OleInitialize(None)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let mut app = App::new(Run { trial: true, hands_off: true, screens: 0 })?;

    app.shown = Shown::default();
    app.set(|c| {
        c.bar.order = vec![Island::Pill, Island::Apps, Island::Status];
        c.bar.span = 100.;
    });
    app.settle();
    let pos = |app: &App| app.screens[0].island(Island::Pill).unwrap();
    let old = pos(&app);
    let s = &app.screens[0];
    let (h, k) = (s.input, s.scale);
    let receives = |r: Rect| unsafe {
        let region = CreateRectRgn(0, 0, 0, 0);
        GetWindowRgn(HWND(h as _), region);
        let hit = PtInRegion(region, (r.cx() * k) as i32, (r.cy() * k) as i32).as_bool();
        let _ = DeleteObject(region.into());
        hit
    };
    assert!(receives(old));
    app.set(|c| c.bar.pill.placement = smooth_core::config::PillPlacement::Top);
    app.settle();
    let top = pos(&app);
    assert!(receives(top) && !receives(old));
    for cancel in [true, false] {
        app.input(Ev::Press(h, Button::Middle, (top.cx() * k) as i32, (top.cy() * k) as i32));
        app.input(Ev::Move(h, 290, 300));
        app.settle();
        assert_ne!(pos(&app), top);
        if cancel {
            app.input(Ev::Key(27));
        }
        app.input(Ev::Release(h, Button::Middle, 290, 300));
        app.settle();
        assert_eq!(pos(&app) == top, cancel);
    }
    app.leave();
    Ok(())
}

#[test]
fn v13_preset_cancel() {
    use smooth_core::appearance::*;
    let path = std::env::temp_dir().join(format!("preset13-{}.toml", std::process::id()));
    let mut cfg = Config::default();
    cfg.save(&path).unwrap();
    let before = std::fs::read(&path).unwrap();
    let mut edit = AppearanceEdit { draft: Some(AppearancePreset::Frost), ..Default::default() };
    let shown = edit.preview(&cfg.look);
    assert_eq!(AppearancePreset::active(&shown), edit.draft);
    cfg.general.resource_mode = smooth_core::config::ResourceMode::Performance;
    edit.cancel();
    std::thread::sleep(Duration::from_millis(450));
    assert_eq!(std::fs::read(&path).unwrap(), before);
    assert_eq!(edit.preview(&cfg.look), Config::load(&path).look);
    assert_eq!(cfg.general.resource_mode, smooth_core::config::ResourceMode::Performance);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn v13_preset_undo() {
    use smooth_core::appearance::*;
    let mut cfg = Config::default();
    let before = cfg.look.clone();
    let mut edit = AppearanceEdit { draft: Some(AppearancePreset::Crystal), ..Default::default() };
    let next = edit.apply(&cfg.look).unwrap();
    next.restore(&mut cfg.look);
    cfg.bar.height = 59.;
    cfg.look.animations = false;
    edit.undo.take().unwrap().restore(&mut cfg.look);
    assert_eq!(cfg.look, smooth_core::config::Look { animations: false, ..before });
    assert_eq!(cfg.bar.height, 59.);
}

#[test]
#[ignore = "Windows desktop, isolated profile and mock audio commands"]
fn v13_desktop_controls() -> Result<()> {
    use crate::win::Button;
    use smooth_core::appearance::AppearancePreset;
    use smooth_core::config::{PillPlacement, QuickItem, QuickStyle, QuickTile};
    assert!(util::home_override().is_some() && !util::data_dir().exists());
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        windows::Win32::System::Ole::OleInitialize(None)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let mut app = App::new(Run { trial: true, hands_off: true, screens: 0 })?;

    app.shown = Shown::default();

    let (sound, audio_commands) = std::sync::mpsc::channel();
    app.to.audio = sound;
    app.set(|c| {
        c.bar.order = vec![Island::Apps, Island::Pill, Island::Status];
        c.bar.floating_panels = false;
        c.bar.pill.placement = PillPlacement::Top;
        c.bar.quick.layout = QuickStyle::Glass;
        c.bar.quick.hidden = vec![QuickTile::Focus];
        c.look.animations = false;
    });
    let (id, h, k) = (app.screens[0].m.id, app.screens[0].input, app.screens[0].scale);
    app.message(Msg::Track(Some(os::media::Track {
        app: "test".into(),
        title: "test".into(),
        artist: String::new(),
        cover: None,
        playing: true,
        position: 0.,
        duration: 30.,
        at: Instant::now(),
        can_next: true,
        can_prev: true,
        can_seek: true,
        sources: 1,
    })));
    app.settle();
    let mut track = app.st.track.clone().unwrap();
    track.title = "Another track".into();
    app.st.timer = Some(Timer { total: 60, ends: Instant::now() + Duration::from_secs(60), paused: None, focus: false });
    app.st.volume_until = Some(Instant::now() + Duration::from_millis(250));
    app.message(Msg::Track(Some(track)));
    assert_eq!(app.st.pill(id), Pill::Volume);
    app.open(What::Player, Some(id), None);
    app.settle();
    let panel = app.screens[0].island(Island::Pill).unwrap();
    std::thread::sleep(Duration::from_millis(255));
    app.tick(Tick::Pill);
    app.settle();
    assert_eq!(app.st.pill(id), Pill::Timer);
    assert_eq!(app.panel(), Some(&What::Player));
    assert_eq!(panel, app.screens[0].island(Island::Pill).unwrap());
    app.input(Ev::Key(27));
    app.settle();
    assert!(app.panel().is_none());
    assert!(app.st.track.as_ref().unwrap().playing);
    app.st.timer.as_mut().unwrap().ends = Instant::now() + Duration::from_millis(35);
    std::thread::sleep(Duration::from_millis(40));
    app.tick(Tick::Second);
    app.settle();
    assert!(app.st.timer.is_none());
    app.open(What::Quick(Quick::Main), Some(id), None);
    app.settle();
    let slot = Slot::Bar(Island::Status);
    let s = &app.screens[0];
    let page = &s.surface(slot).unwrap().page;
    let place = page.order().into_iter().find(|&p| matches!(page.spot(p).unwrap().act, Act::Slide(Slide::Volume))).unwrap();
    let (spot, rail) = s.spot(slot, place).unwrap();
    assert_eq!(spot.axis, Axis::Vertical);
    let px = |v: f32| (v * k).round() as i32;
    app.input(Ev::Press(h, Button::Left, px(rail.cx()), px(rail.cy())));
    assert!((app.st.sound.volume - 0.5).abs() < 0.02);
    app.message(Msg::Track(None));
    app.settle();
    app.input(Ev::Move(h, px(rail.x - 90.), px(rail.bottom() + 20.)));
    assert_eq!(app.st.sound.volume, 0.);
    app.input(Ev::Release(h, Button::Left, px(rail.x - 90.), px(rail.y - 20.)));
    app.settle();
    assert_eq!(app.st.sound.volume, 1.);
    assert!(audio_commands.try_iter().any(|c| matches!(c, audio::Cmd::Volume(1.))));
    let page = &app.screens[0].surface(slot).unwrap().page;
    let place = page.order().into_iter().find(|&p| matches!(page.spot(p).unwrap().act, Act::Slide(Slide::Volume))).unwrap();
    crate::uia::publish(&app);
    let control = crate::uia::vertical_slider(h, slot, place);
    app.asked(h, control, crate::uia::Ask::Value(0.45));
    app.asked(h, control, crate::uia::Ask::Focus);
    app.settle();
    app.input(Ev::Key(38));
    app.settle();
    assert!((app.st.sound.volume - 0.50).abs() < 0.001);
    app.input(Ev::Key(40));
    app.settle();
    assert!((app.st.sound.volume - 0.45).abs() < 0.001);
    assert_eq!(app.panel(), Some(&What::Quick(Quick::Main)));
    app.open(What::Settings(Page::QuickActions), Some(id), None);
    app.act(Act::EditTiles, app.keyboard());
    app.settle();
    let tile = |app: &App, tile| {
        let s = app.screens[0].surface(Slot::Sheet).unwrap();
        let r = s.page.out.previews.iter().find(|(t, _)| *t == crate::ui::PreviewTarget::Quick(QuickItem::Action(tile))).unwrap().1;
        (px(r.cx() + s.rect.x), px(r.cy() + s.rect.y))
    };
    let before = app.st.cfg.bar.quick.order.clone();
    for cancel in [true, false] {
        let (x, y) = tile(&app, QuickTile::Theme);
        let (tx, ty) = tile(&app, QuickTile::Quiet);
        app.input(Ev::Press(h, Button::Left, x, y));
        app.input(Ev::Move(h, tx, ty));
        app.settle();
        assert_eq!(app.st.tile_drop, Some((QuickTile::Quiet, false)));
        if cancel {
            app.input(Ev::Key(27));
        }
        app.input(Ev::Release(h, Button::Left, tx, ty));
        app.settle();
        assert_eq!(app.st.cfg.bar.quick.order == before, cancel);
        assert!(app.st.tile_drop.is_none());
    }
    assert_eq!(&app.st.cfg.bar.quick.order[..2], &[QuickTile::Theme, QuickTile::Focus]);
    let tab_enter = |app: &mut App, matches: fn(&crate::ui::Spot) -> bool| {
        app.show_focus(None);
        for _ in 0..80 {
            app.input(Ev::Key(9));
            app.settle();
            if app.focus.is_some_and(|(_, slot, p)| app.screens[0].spot(slot, p).is_some_and(|(s, _)| matches(s))) {
                app.input(Ev::Key(13));
                app.settle();
                return;
            }
        }
        panic!("control unreachable by keyboard");
    };
    tab_enter(&mut app, |s| s.label == tr("Move down") && s.preview == Some(crate::ui::PreviewTarget::Quick(QuickItem::Action(QuickTile::Theme))));
    assert_eq!(&app.st.cfg.bar.quick.order[..3], &[QuickTile::Quiet, QuickTile::Focus, QuickTile::Theme]);
    app.open(What::Settings(Page::Quick), Some(id), None);
    app.settle();
    tab_enter(&mut app, |s| s.label == tr("Compact view"));
    assert_eq!(app.st.cfg.bar.quick.layout, QuickStyle::Compact);
    tab_enter(&mut app, |s| s.label == tr("Tiles"));
    assert_eq!(app.st.cfg.bar.quick.layout, QuickStyle::Glass);
    app.open(What::Settings(Page::Look), Some(id), None);
    app.settle();
    app.save();
    let saved = std::fs::read(file("config.toml")).unwrap();
    let old = app.st.cfg.look.clone();
    tab_enter(&mut app, |s| matches!(s.act, Act::PreviewPreset(Some(AppearancePreset::Frost))));
    assert_eq!(app.st.appearance.draft, Some(AppearancePreset::Frost));
    app.settle();
    assert!(!app.unsaved.config);
    std::thread::sleep(Duration::from_millis(410));
    app.tick(Tick::Save);
    assert_eq!(std::fs::read(file("config.toml")).unwrap(), saved);
    app.input(Ev::Key(27));
    assert!(app.st.appearance.draft.is_none());
    assert_eq!(app.st.cfg.look, old);
    assert_eq!(app.panel(), Some(&What::Settings(Page::Look)));
    app.act(Act::PreviewPreset(Some(AppearancePreset::Crystal)), app.keyboard());
    app.act(Act::ApplyPreset, app.keyboard());
    assert_eq!(AppearancePreset::active(&app.st.cfg.look), Some(AppearancePreset::Crystal));
    app.set(|c| c.bar.height = 59.);
    app.act(Act::UndoPreset, app.keyboard());
    assert_eq!(app.st.cfg.look, old);
    assert_eq!(app.st.cfg.bar.height, 59.);
    app.act(Act::PreviewPreset(Some(AppearancePreset::Frost)), app.keyboard());
    app.close(false);
    assert!(app.st.appearance.draft.is_none());
    app.save();
    assert_eq!(Config::load(&file("config.toml")).bar, app.st.cfg.bar);
    app.leave();
    Ok(())
}

#[test]
fn palette_query_stale_files_and_selection() {
    let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: smooth_core::config::Lang::En, accent: None };
    let mut st = State::new(Default::default(), look);
    st.cfg.search.files = true;
    st.palette = true;
    let edit = |st: &mut State, q: &str| {
        st.drafts.insert(Field::Search, TextBox::new(q));
        crate::search::edited(st);
    };
    edit(&mut st, "abc");
    let old = st.query_generation;
    edit(&mut st, "def");
    edit(&mut st, "abc");
    let file = |n: &str| smooth_platform::files::Hit { name: n.into(), path: format!("C:/{}", n), folder: false };
    assert!(!crate::search::receive(&mut st, old, "abc", &[file("stale")]));
    let fresh = st.query_generation;
    assert!(crate::search::receive(&mut st, fresh, "abc", &[file("two")]));
    st.selected = 1;
    let title = st.results[1].title.clone();
    assert!(crate::search::receive(&mut st, fresh, "abc", &[file("a"), file("two")]));
    assert_eq!(st.selected, 2);
    assert_eq!(st.results[2].title, title);
    st.selected = 1;
    crate::search::receive(&mut st, fresh, "abc", &[file("a")]);
    assert!(st.results.get(st.selected).is_none());
    crate::search::invalidate(&mut st);
    edit(&mut st, "abc");
    assert!(!crate::search::receive(&mut st, fresh, "abc", &[file("old")]));
    for q in [" @x", ">sound", "a", ""] {
        edit(&mut st, q);
        assert!(!crate::search::wants_files(&st));
    }
    st.cfg.search.files = false;
    edit(&mut st, "abc");
    assert!(!crate::search::wants_files(&st));
}

#[test]
fn palette_query_reused_handle_is_never_activated() {
    let mut calls = 0;
    for owner in [0, 18] {
        assert!(!crate::search::activate_checked(17, || owner, || calls += 1));
    }
    assert_eq!(calls, 0);
    assert!(crate::search::activate_checked(17, || 17, || calls += 1));
    assert_eq!(calls, 1);
}

#[test]
#[ignore = "Uses a disposable Windows desktop profile"]
fn palette_ui_desktop_flow() -> Result<()> {
    assert!(util::home_override().is_some() && !util::data_dir().exists());
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        windows::Win32::System::Ole::OleInitialize(None)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let mut app = App::new(Run { trial: true, hands_off: true, screens: 0 })?;

    let monitor = app.screens[0].m.id;
    app.st.cfg.search.palette_hotkey = true;
    app.sync_palette();
    assert!(app.st.palette_key.active.is_none());
    app.open(What::Palette, Some(monitor), None);
    app.st.apps = vec![os::apps::App { id: "demo".into(), name: "Steam".into(), ..Default::default() }];
    for c in "ыеуфь".chars() {
        app.typed(c);
    }
    app.refresh(topic::ALL);
    assert_eq!(app.st.results[0].title, "Steam");
    assert_eq!(app.st.draft(Field::Search), "ыеуфь");
    app.open_menu(What::Menu(Menu::Bar), monitor, 200., 200.);
    app.input(Ev::Key(27));
    assert!(app.shown.menu.is_none() && app.st.palette);
    app.input(Ev::Key(27));
    assert!(app.st.draft(Field::Search).is_empty());
    app.typed('>');
    for _ in 0..7 {
        app.input(Ev::Key(40));
    }
    app.refresh(topic::ALL);
    assert_eq!(app.st.selected, 7);
    app.input(Ev::Key(27));
    smooth_core::i18n::set_language(smooth_core::config::Lang::Ru);
    for c in ">звук".chars() {
        app.typed(c);
    }
    assert!(matches!(&app.st.results[0].act, Act::Url(s) if s=="ms-settings:sound"));
    app.input(Ev::Key(27));
    for c in "таймер 15".chars() {
        app.typed(c);
    }
    app.input(Ev::Key(13));
    assert_eq!(app.st.timer.as_ref().unwrap().total, 900);
    assert!(app.panel().is_none() && !app.timers.iter().any(|t| t.0 == Tick::Files));
    app.open(What::Palette, Some(monitor), None);
    assert_eq!(app.st.draft(Field::Search), "");
    app.input(Ev::Key(27));
    app.leave();
    Ok(())
}
#[test]
#[ignore = "Windows hotkey registration on a disposable host"]
fn palette_ui_windows_register() -> Result<()> {
    win::register()?;
    let h = win::host()?;
    let other = win::host()?;
    for shortcut in smooth_core::config::PaletteShortcut::ALL {
        let first = win::palette_key(h, 443, Some(*shortcut));
        if first.is_ok() {
            let duplicate = win::palette_key(other, 443, Some(*shortcut));
            let release = win::palette_key(h, 443, None);
            assert!(release.is_ok());
            assert_eq!(duplicate, Err(1409));
            assert!(win::palette_key(other, 443, Some(*shortcut)).is_ok());
            assert!(win::palette_key(other, 443, None).is_ok());
        }
        if let Err(code) = first {
            assert_eq!(code, 1409);
            let mut key = win::PaletteKey::default();
            key.sync(Some(*shortcut), |_, _| Err(code));
            assert_eq!(key.error, Some(1409));
            assert!(key.active.is_none());
            eprintln!("{} conflict 1409", shortcut.label());
        } else {
            eprintln!("{} registered, conflict and release verified", shortcut.label());
        }
    }
    win::destroy(h);
    win::destroy(other);
    Ok(())
}

#[test]
#[ignore = "Disposable Windows desktop with test Start pins"]
fn start_folder_desktop_flow() -> Result<()> {
    use smooth_core::start::{Edit, StartTile};
    use win::Button;
    assert!(util::home_override().is_some() && !util::data_dir().exists());
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        windows::Win32::System::Ole::OleInitialize(None)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let mut app = App::new(Run { trial: true, hands_off: true, screens: 0 })?;

    app.set(|c| {
        c.look.animations = false;
        c.bar.pins = Some(["editor", "terminal", "browser"].map(String::from).to_vec());
        c.bar.start_pins = None;
    });
    let original = app.st.cfg.clone();
    app.open(What::Start, None, None);
    app.settle();
    let drag = |app: &mut App, src: usize, dest: usize, hold: bool| {
        let s = &app.screens[0];
        let h = s.input;
        let pos = |n| {
            let r = s.spot(Slot::Pop, Place::Body(n)).unwrap().1;
            ((r.cx() * s.scale).round() as i32, (r.cy() * s.scale).round() as i32)
        };
        let (x, y) = pos(src);
        let (a, b) = pos(dest);
        app.input(Ev::Press(h, Button::Left, x, y));
        app.input(Ev::Move(h, a, b));
        if hold {
            app.tick(Tick::FolderPreview);
        }
        app.input(Ev::Release(h, Button::Left, a, b));
        app.settle();
    };
    drag(&mut app, 0, 1, false);
    assert!(app.st.cfg.bar.start_pins.is_none());
    drag(&mut app, 0, 1, true);
    assert_eq!(app.st.field, Some(Field::FolderName));
    for c in "Работа".chars() {
        app.typed(c);
    }
    app.input(Ev::Key(13));
    app.settle();
    assert_eq!(app.st.cfg.bar.start_folders[0].name, "Работа");
    drag(&mut app, 1, 0, false);
    let id = app.st.cfg.bar.start_folders[0].id.clone();
    let path = file("config.toml");
    let mut stored = Config::load_desktop(&path);
    assert_eq!(stored.bar.start_folders[0].members, ["terminal", "editor", "browser"]);
    assert_eq!(stored.bar.pins, original.bar.pins);
    assert_eq!(stored.bar.icons, original.bar.icons);
    assert_eq!(stored.bar.displays, original.bar.displays);
    // Mod slots only exist in memory. Recreate them from the saved ID
    // positions before comparing the complete bar, as on a normal restart.
    let (packages, errors) = crate::mods::package::catalog(&mut stored, &crate::mods::package::directory(), &util::data_dir());
    let _registry = crate::mods::Registry::from_packages(&mut stored, packages, errors);
    assert_eq!(stored.bar.order, original.bar.order);
    app.act(Act::StartTile(StartTile::Folder(id.clone())), app.keyboard());
    app.settle();
    app.input(Ev::Key(27));
    app.settle();
    assert!(app.st.start.folder.is_none());
    app.organize(Edit::Ungroup(id));
    assert!(app.st.cfg.bar.start_folders.is_empty());
    assert_eq!(crate::views::start::pinned(&app.st), ["terminal", "editor", "browser"]);
    app.leave();
    Ok(())
}

#[test]
#[ignore = "Synthetic Start results and disposable profile"]
fn start_folder_name_enter_has_priority_over_results() -> Result<()> {
    use smooth_core::start::Edit;
    assert!(util::home_override().is_some() && !util::data_dir().exists());
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        windows::Win32::System::Ole::OleInitialize(None)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let mut app = App::new(Run { trial: true, hands_off: true, screens: 0 })?;

    app.st.cfg.bar.start_pins = Some(vec!["A".into(), "B".into()]);
    app.open(What::Start, None, None);
    for c in "timer 15".chars() {
        app.typed(c);
    }
    app.organize(Edit::Create("B".into(), "A".into(), String::new()));
    app.typed('X');
    app.input(Ev::Key(13));
    assert!(app.st.timer.is_none());
    assert_eq!(app.st.cfg.bar.start_folders[0].name, "X");
    app.leave();
    Ok(())
}

#[test]
#[ignore = "Synthetic replacement of a focused palette row"]
fn palette_ui_tab_no_fallthrough() -> Result<()> {
    assert!(util::home_override().is_some() && !util::data_dir().exists());
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        windows::Win32::System::Ole::OleInitialize(None)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let mut app = App::new(Run { trial: true, hands_off: true, screens: 0 })?;

    app.set(|c| c.look.animations = false);
    app.open(What::Palette, None, None);
    for c in "timer 1".chars() {
        app.typed(c);
    }
    app.settle();
    app.input(Ev::Key(9));
    let next = crate::search::results(&app.st, "timer 2");
    crate::search::replace(&mut app.st, next);
    app.dirty |= topic::ALL;
    app.settle();
    app.input(Ev::Key(13));
    assert!(app.st.timer.is_none());
    app.leave();
    Ok(())
}

#[test]
#[ignore = "Isolated Windows desktop with synthetic media, microphone and Bluetooth"]
fn devices_scene_desktop_routes_and_cycles() -> Result<()> {
    use smooth_core::{
        config::{Lang, QuickTile},
        media::{Selection, Target},
        microphone::MicState,
    };
    use std::sync::mpsc::channel;
    assert!(util::home_override().is_some() && !util::data_dir().exists());
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        windows::Win32::System::Ole::OleInitialize(None)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let mut app = App::new(Run { trial: true, hands_off: true, screens: 0 })?;
    let (a, audio) = channel();
    let (b, network) = channel();
    let (m, media) = channel();
    app.to.audio = a;
    app.to.net = b;
    app.to.media = m;
    app.shown = Shown::default();
    let id = app.screens[0].m.id;
    app.set(|cfg| {
        cfg.bar.order = vec![Island::Apps, Island::Pill, Island::Status];
        cfg.bar.quick.order.insert(0, QuickTile::Microphone);
        cfg.alerts.bluetooth_low = true;
        cfg.alerts.in_pill = true;
        cfg.general.language = Lang::Ru;
    });
    let track = media::Track {
        app: "Music".into(),
        title: "City".into(),
        artist: String::new(),
        cover: None,
        playing: true,
        position: 0.,
        duration: 300.,
        at: Instant::now(),
        can_next: true,
        can_prev: true,
        can_seek: true,
        sources: 3,
    };
    let mut snapshot = media::Snapshot {
        players: (1..=3)
            .map(|key| media::Player { key, app: if key == 1 { "Music" } else { "Browser" }.into(), title: format!("song {key}"), playing: true, can_prev: true, can_next: true, can_play_pause: true })
            .collect(),
        selection: Selection::Selected(1),
        target: Some(Target(1, 1)),
        track: Some(track),
        rejected: false,
    };
    app.message(Msg::Players(snapshot.clone()));
    let input = |generation, muted| MicState::Ready { id: "fixture".into(), name: "USB".into(), generation, muted };
    app.message(Msg::Mic((input(1, false), None)));
    let batch = |level: u8| net::Net {
        bluetooth: Some(true),
        devices: (1..=2).map(|k| net::Bluetooth { name: format!("Device {k}"), address: Some(k), container: Some(k.into()), battery: Some(level), confirmed: true, connected: true }).collect(),
        ..Default::default()
    };
    app.message(Msg::Net(batch(21)));
    app.settle();
    let route = |app: &mut App, query: &str, w: What| {
        app.open(What::Palette, Some(id), None);
        for c in query.chars() {
            app.typed(c);
        }
        app.settle();
        app.input(Ev::Key(13));
        app.settle();
        assert_eq!(app.panel(), Some(&w), "{query}");
    };
    route(&mut app, ">плееры", What::MediaSources);
    let focused = |app: &App| {
        let (input, slot, p) = app.focus?;
        let (spot, _) = app.screens.iter().find(|s| s.input == input)?.spot(slot, p)?;
        Some(spot.act.clone())
    };
    assert!(matches!(focused(&app), Some(Act::Media(media::Cmd::Select(Selection::Selected(1))))));
    assert!(!media.try_iter().any(|c| matches!(c, media::Cmd::Press(..) | media::Cmd::Select(_))));
    app.input(Ev::Key(40));
    assert!(matches!(focused(&app), Some(Act::Media(media::Cmd::Select(Selection::Selected(2))))));
    let removed = snapshot.players.remove(1);
    app.message(Msg::Players(snapshot.clone()));
    app.settle();
    assert!(app.focus.is_none());
    app.input(Ev::Key(13));
    assert!(!media.try_iter().any(|c| matches!(c, media::Cmd::Select(_))));
    snapshot.players.insert(1, removed);
    app.message(Msg::Players(snapshot.clone()));
    app.settle();
    app.focus_matching(|a| matches!(a, Act::Media(media::Cmd::Select(Selection::Selected(3)))));
    assert!(app.focus.is_some());
    snapshot.players.reverse();
    app.message(Msg::Players(snapshot.clone()));
    app.settle();
    app.input(Ev::Key(13));
    app.settle();
    assert!(media.try_iter().any(|c| c == media::Cmd::Select(Selection::Selected(3))));
    app.open(What::Player, Some(id), None);
    app.settle();
    app.open(What::MediaSources, Some(id), None);
    app.settle();
    app.input(Ev::Key(27));
    app.settle();
    assert_eq!(app.panel(), Some(&What::Player));
    app.focus_matching(|a| matches!(a, Act::Media(media::Cmd::Press(_, media::Button::Pause))));
    app.input(Ev::Key(13));
    let log = media.try_iter().filter(|c| matches!(c, media::Cmd::Press(..))).collect::<Vec<_>>();
    assert_eq!(log, [media::Cmd::Press(Target(1, 1), media::Button::Pause)]);
    assert!(app.st.track.as_ref().unwrap().playing);
    route(&mut app, ">микрофон", What::Quick(Quick::Sound));
    assert!(!audio.try_iter().any(|c| matches!(c, audio::Cmd::Mic(..))));
    app.input(Ev::Key(13));
    app.input(Ev::Key(13));
    app.settle();
    let mut requests = audio.try_iter().filter_map(|c| if let audio::Cmd::Mic(r, _) = c { Some(r) } else { None });
    let request = requests.next().expect("explicit mute");
    assert!(request.muted && requests.next().is_none());
    let confirming = Instant::now();
    app.message(Msg::Mic((input(1, true), Some(request))));
    app.settle();
    eprintln!("synthetic mic reply to settle {:?}", confirming.elapsed());
    assert!(!app.st.mic.request().unwrap().muted);
    app.open(What::Quick(Quick::Main), Some(id), None);
    app.settle();
    app.focus_matching(|a| matches!(a, Act::Mic(_)));
    assert!(matches!(focused(&app), Some(Act::Mic(_))));
    app.input(Ev::Key(13));
    let enable = audio.try_iter().find_map(|c| if let audio::Cmd::Mic(r, _) = c { Some(r) } else { None }).unwrap();
    assert!(!enable.muted);
    app.message(Msg::Mic((input(2, true), None)));
    app.message(Msg::Mic((input(1, false), Some(enable))));
    assert!(matches!(app.st.mic.state, MicState::Ready { generation: 2, muted: true, .. }));
    route(&mut app, ">заряд", What::Quick(Quick::Bluetooth));
    assert!(matches!(focused(&app), Some(Act::DeviceInfo(Some(_)))));
    assert!(!network.try_iter().any(|c| matches!(c, net::Cmd::BluetoothPower(_) | net::Cmd::BluetoothDevice(_))));
    app.close(false);
    // The failed confirmation takes priority. Do not replay a missed alert.
    app.message(Msg::Net(batch(20)));
    app.settle();
    assert_eq!(app.st.pill(id), Pill::Toast);
    assert!(app.st.device_low.is_none());
    app.st.toast.as_mut().unwrap().until = Instant::now();
    app.tick(Tick::Pill);
    assert_eq!(app.st.pill(id), Pill::Media);
    app.message(Msg::Net(batch(25)));
    app.message(Msg::Net(batch(21)));
    app.message(Msg::Net(batch(20)));
    app.settle();
    assert_eq!(app.st.pill(id), Pill::DeviceLow);
    assert_eq!(app.st.device_low.as_ref().unwrap().others, 1);
    app.st.device_low.as_mut().unwrap().until = Instant::now();
    app.tick(Tick::Pill);
    assert_eq!(app.st.pill(id), Pill::Media);
    app.message(Msg::Net(batch(25)));
    app.message(Msg::Net(batch(0)));
    app.settle();
    assert_eq!(app.st.pill(id), Pill::DeviceLow);
    let mut unplugged = batch(0);
    unplugged.devices.clear();
    app.message(Msg::Net(unplugged));
    assert!(app.st.device_low.is_none());
    app.message(Msg::Net(batch(26)));
    app.st.cfg.alerts.do_not_disturb = true;
    app.message(Msg::Net(batch(18)));
    app.st.cfg.alerts.do_not_disturb = false;
    app.message(Msg::Net(batch(17)));
    assert!(app.st.device_low.is_none());
    let _ = network.try_iter().count();
    for w in [What::MediaSources, What::Quick(Quick::Sound), What::Quick(Quick::Bluetooth)] {
        let mut ms = Vec::new();
        for j in 0..50 {
            let start = Instant::now();
            app.open(w.clone(), Some(id), None);
            app.settle();
            assert_eq!(app.panel(), Some(&w));
            if j >= 20 {
                ms.push(start.elapsed().as_secs_f64() * 1000.);
            }
            app.close(false);
            app.settle();
        }
        ms.sort_by(f64::total_cmp);
        eprintln!("{w:?}: 50 cycles, last 30 settle p95 {:.3} ms", ms[28]);
    }
    let balance = |on| if on { 1i32 } else { -1 };
    assert_eq!(network.try_iter().map(|c| if let net::Cmd::WatchBluetooth(v) = c { balance(v) } else { 0 }).sum::<i32>(), 0);
    assert_eq!(media.try_iter().map(|c| if let media::Cmd::List(v) = c { balance(v) } else { 0 }).sum::<i32>(), 0);
    assert!(!audio.try_iter().any(|c| matches!(c, audio::Cmd::Mic(..))));
    app.leave();
    Ok(())
}

#[test]
#[ignore = "Two private Windows media controls, no audio stream"]
fn media_source_windows_two_sessions() -> Result<()> {
    use smooth_core::media::Selection;
    use std::sync::{mpsc::channel, Arc};
    use windows::Foundation::TypedEventHandler;
    use windows::Media::*;
    use windows::Win32::System::WinRT::ISystemMediaTransportControlsInterop;

    unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
    }
    win::register()?;
    let factory = windows::core::factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?;
    let prefix = format!("Layers test {} ", std::process::id());
    let titles = [format!("{prefix}A"), format!("{prefix}B")];
    let (events, buttons) = channel();
    let mut fixtures = Vec::new();
    for (i, title) in titles.iter().enumerate() {
        let host = win::host()?;
        let controls: SystemMediaTransportControls = unsafe { factory.GetForWindow(util::hwnd(host))? };
        let updater = controls.DisplayUpdater()?;
        updater.SetType(MediaPlaybackType::Music)?;
        updater.MusicProperties()?.SetTitle(&windows::core::HSTRING::from(title))?;
        updater.Update()?;
        let out = events.clone();
        let token = controls.ButtonPressed(&TypedEventHandler::<SystemMediaTransportControls, SystemMediaTransportControlsButtonPressedEventArgs>::new(move |_, args| {
            if args.ok()?.Button()? == SystemMediaTransportControlsButton::Pause {
                let _ = out.send(i);
            }
            Ok(())
        }))?;
        controls.SetIsPlayEnabled(true)?;
        controls.SetIsPauseEnabled(true)?;
        controls.SetIsEnabled(true)?;
        controls.SetPlaybackStatus(MediaPlaybackStatus::Playing)?;
        fixtures.push((host, controls, token));
    }
    let (send, recv) = channel();
    let tx = media::start(Arc::new(move |s| {
        let _ = send.send(s);
    }));
    tx.send(media::Cmd::List(true)).unwrap();
    let start = Instant::now();
    let mut selected = None;
    let mut sent = false;
    let mut log = vec![];
    while start.elapsed() < Duration::from_secs(8) {
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        for snapshot in recv.try_iter() {
            if selected.is_none() && titles.iter().all(|title| snapshot.players.iter().filter(|p| &p.title == title).count() == 1) {
                let a = snapshot.players.iter().find(|p| p.title == titles[0]).unwrap().key;
                eprintln!("Both fixture titles available at {:.2} ms", start.elapsed().as_secs_f64() * 1000.);
                selected = Some(a);
                tx.send(media::Cmd::Select(Selection::Selected(a))).unwrap();
            }
            let Some(target) = snapshot.target else { continue };
            if !sent && selected == Some(target.0) && selected.map(Selection::Selected) == Some(snapshot.selection) && snapshot.track.as_ref().is_some_and(|t| t.title == titles[0]) {
                tx.send(media::Cmd::Press(target, media::Button::Pause)).unwrap();
                sent = true;
            }
        }
        log.extend(buttons.try_iter());
        if !log.is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    for (host, controls, token) in fixtures {
        controls.RemoveButtonPressed(token)?;
        controls.SetIsEnabled(false)?;
        win::destroy(host);
    }
    assert!(selected.is_some(), "Windows did not publish both fixture sessions");
    assert!(sent, "no confirmed selection");
    assert_eq!(log, [0]);
    eprintln!("Pause received by A once, B zero");
    Ok(())
}
