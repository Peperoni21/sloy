//! Everything the interface can show, and everything it can ask for.
use smooth_compose::Bitmap;
use smooth_core::agents::{Agent, Phase};
use smooth_core::color::{Color, Palette};
use smooth_core::config::{Agents, AppsOn, BarPart, BarSize, BarStyle, Config, Island, QuickItem};
use smooth_core::date::{minutes, Date};
use smooth_core::edit::TextBox;
use smooth_core::feeds::{Town, Weather};
use smooth_core::ics::Event;
use smooth_core::release::{Release, Version};
use smooth_core::stash::{Sort, Stash};
use smooth_core::store::{OwnEvent, ScreenTime, Todo};
use smooth_core::tasks::Task;
use smooth_core::usage::Plan;
use smooth_core::Rect;
use smooth_platform as os;
use smooth_platform::image::Pixels;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Something that can be shown in a piece of glass.
#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Island(Island),
    /// Keep the opening capsule through relayouts, focus changes and folding.
    Home(Island),
    Player,
    MediaSources,
    Music,
    Start,
    Palette,
    Code,
    /// What was copied, to choose from.
    Clips,
    /// The screenshot that was just taken.
    Shot,
    /// A new version, and what is new in it.
    Update,
    Switcher,
    Quick(Quick),
    Widget(Island),
    Weather,
    /// The windows of one app.
    Windows(String),
    /// One of them, taken from there by the pointer.
    Carried(isize),
    Menu(Menu),
    Tip(String),
    Settings(Page),
    Welcome(SetupStep),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupStep {
    Splash,
    Intro,
    Guide,
    Appearance,
    Panel,
    Resources,
    Music,
    SignIn,
    Windows,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Gesture {
    Move,
    Quick,
    Mixer,
    Today,
}

#[derive(Default)]
pub struct Practice {
    pub offset: (f32, f32),
    pub done: [bool; 4],
    pub active: Option<Gesture>,
}

impl SetupStep {
    pub fn next(self) -> Act {
        Act::Open(What::Welcome(match self {
            Self::Splash => Self::Intro,
            Self::Intro => Self::Guide,
            Self::Guide => Self::Resources,
            Self::Appearance => Self::Panel,
            Self::Panel => Self::Music,
            Self::Resources => Self::Appearance,
            Self::Music => Self::Windows,
            Self::SignIn => Self::Music,
            Self::Windows => return Act::FinishSetup,
        }))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quick {
    Main,
    Tray,
    Connections,
    Wifi,
    Bluetooth,
    Sound,
    Power,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Menu {
    Material,
    Clear(Tab, usize),
    ResetDisplay(String, usize),
    QuickItem(QuickItem),
    RestoreQuick {
        item: QuickItem,
        key: Option<String>,
        inherited: bool,
    },
    Island(Island, Box<Menu>),
    RestoreCapsule {
        island: Island,
        key: Option<String>,
        package: Option<String>,
        icons_only: bool,
        inherited: bool,
    },
    Dock(usize, bool),
    App(String),
    StartApp(String),
    StartFolder(String),
    StartTargets(String, bool, usize),
    /// Asks first: many uninstallers do not.
    Uninstall(String),
    File(String),
    Bar,
    Power,
    Stash(u64),
    /// A program that may have nothing but its icon in the notification area.
    Tray(Option<u32>, String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Overview,
    General,
    Resources,
    Startup,
    Look,
    Effects,
    Motion,
    Bar,
    BarIslands,
    BarDetails,
    BarBehavior,
    Displays,
    Quick,
    QuickActions,
    Home,
    Search,
    Alerts,
    Keys,
    Ai,
    Feeds,
    Privacy,
    Mods,
    ModGallery,
    Spaces,
    About,
}

pub use smooth_core::config::HomeTab as Tab;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalendarPage {
    Months,
    Years,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Field {
    FolderName,
    Search,
    Settings,
    SpaceName,
    Todo,
    Agenda,
    Timer,
    WifiPassword,
    Town,
    Github,
    Calendar,
    /// A file or address with limits.
    Limits,
    Name,
    Font,
    Filter,
    /// The search in what was copied.
    Clips,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Axis {
    #[default]
    Horizontal,
    Vertical,
}
impl Axis {
    pub fn value(self, r: Rect, x: f32, y: f32) -> f32 {
        match self {
            Self::Horizontal if r.w > 0. => (x - r.x) / r.w,
            Self::Vertical if r.h > 0. => (r.bottom() - y) / r.h,
            _ => 0.,
        }
        .clamp(0., 1.)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Slide {
    Volume,
    PlayerVolume,
    Brightness(isize),
    App(String),
    Seek(smooth_core::media::Target),
    Tint,
    Refraction,
    Blur,
    Fringe,
    Stretch,
    Bar(BarSize, Option<String>),
}

impl Slide {
    /// Keep a generous hit target even on the slim seek and mixer controls.
    /// The pointer and the painted thumb use the same endpoints in DIPs.
    pub fn rail(&self, hit: Rect) -> Rect {
        let half: f32 = match self {
            Self::Seek(_) => 6.0,
            Self::App(_) | Self::PlayerVolume => 7.0,
            _ => 10.0,
        };
        hit.inset(half.min(hit.w * 0.25), 0.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Session {
    Lock,
    Sleep,
    SignOut,
    Restart,
    ShutDown,
}

/// A change to the settings.
pub type Change = Rc<dyn Fn(&mut Config)>;

/// What happens when something is clicked.
#[derive(Clone)]
pub enum Act {
    None,
    Mod(crate::mods::Action),
    Music(crate::music::Command),
    MeasureResources,
    DesktopPin(usize, bool),
    PinSettings,
    CenterSettings,
    FinishSetup,
    SetupGlass,
    Practice(Gesture),
    DragPracticeWidget {
        max_x: f32,
        max_y: f32,
    },
    ResetPractice,
    Open(What),
    Setting(Page, Rect),
    BackToSearch,
    EditDisplay(Option<String>),
    CustomizeBar(Page),
    HideCapsule(Island),
    OpenSpace(usize),
    RemoveSpace(usize),
    Toggle(What),
    Close,
    App(String),
    Windows(String),
    Launch(String),
    Admin(String),
    NewWindow(String),
    Pin(String),
    Unpin(String),
    StartPin(String, bool),
    StartTile(smooth_core::start::StartTile),
    Organize(smooth_core::start::Edit),
    FolderBack,
    Uninstall(String),
    HideApp(String),
    ChooseIcon(String),
    ResetIcon(String),
    CloseApp(String),
    EndTask(String),
    EndProcess(u32),
    Window(isize),
    CloseWindow(isize),
    Media(os::media::Cmd),
    Timer(i64),
    Focus,
    TimerPause,
    TimerStop,
    Tab(Tab),
    Agenda(bool),
    KeepTask,
    /// Copy it and put it where the user was writing.
    Paste(u64),
    StashCopy(u64),
    StashPin(u64),
    StashDelete(u64),
    StashClear,
    Sort(Sort),
    /// Draw on a picture.
    Edit(String),
    TodoDone(usize),
    TodoDelete(usize),
    TodoClear,
    NoteOpen(u32),
    /// Show a thread of T3 Code.
    Agent(String),
    NoteDismiss(u32),
    NotesClear,
    CopyCode,
    Day(Date),
    Month,
    PickDate(Option<CalendarPage>, i32),
    EventDelete(usize),
    Field(Field),
    Submit(Field),
    Slide(Slide),
    RetryPalette,
    SearchWindow(isize, u32),
    Result(usize, u64),
    Session(Session),
    Wifi(bool),
    Bluetooth(bool),
    BluetoothDevice(os::net::BluetoothAction),
    DeviceInfo(Option<DeviceRow>),
    Charge(Option<DeviceRow>),
    Connect(String, bool),
    Disconnect,
    Output(String),
    Mic(smooth_core::microphone::Request),
    LocateMic,
    Mixer,
    MoreQuick,
    CustomizeQuick,
    HideQuick(QuickItem),
    QuickMod(String),
    EditTiles,
    PreviewPreset(Option<smooth_core::appearance::AppearancePreset>),
    ApplyPreset,
    UndoPreset,
    SideBySide,
    Mute,
    MuteApp(String, bool),
    Mode(os::power::Mode),
    Plan(u128),
    Tray(usize),
    TrayMenu(usize),
    Wallpaper(String),
    ScreenDay(i64),
    Url(String),
    Reveal(String),
    Copy(String),
    Town(Town),
    Set(Change),
    Autostart(bool),
    ClaudeSetup,
    /// Ask for a new version now.
    LookForUpdate,
    Update,
    ColorPicker,
    Quit,
    RestartExplorer,
}

#[derive(Clone, Debug, PartialEq)]
pub enum IconRef {
    Glyph(char),
    App(String),
    File(String),
}

#[derive(Clone)]
pub struct Hit {
    pub title: String,
    pub sub: String,
    pub icon: IconRef,
    pub act: Act,
    pub kind: &'static str,
    /// Further things to do: glyph, name, action.
    pub more: Vec<(char, &'static str, Act)>,
    pub score: i32,
}

#[derive(Clone, Debug)]
pub struct Timer {
    pub total: i64,
    pub ends: Instant,
    pub paused: Option<Duration>,
    pub focus: bool,
}
impl Timer {
    pub fn left(&self) -> Duration {
        self.paused.unwrap_or_else(|| self.ends.saturating_duration_since(Instant::now()))
    }
}

/// Something the pill says for a few seconds.
#[derive(Clone, Debug)]
pub struct Toast {
    pub note: os::notify::Note,
    pub until: Instant,
    /// Where a click leads.
    pub to: To,
}
#[derive(Clone, Debug, PartialEq)]
pub enum To {
    /// Whoever sent it.
    Sender,
    /// A thread of T3 Code.
    Thread(String),
    Update,
}

/// What is known about new versions.
#[derive(Clone, Debug, Default)]
pub struct Update {
    /// The newest one, which may be the one that is running.
    pub release: Option<Release>,
    pub stage: Stage,
    /// When GitHub answered last, in local time.
    pub looked: Option<i64>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Stage {
    #[default]
    Rest,
    Looking,
    Fetching(f32),
    /// Verified archive waiting for the next launch.
    Downloaded,
    /// In place; this copy is about to end.
    Ready,
    Failed(String),
}
impl Update {
    /// A version newer than this one.
    pub fn newer(&self) -> Option<&Release> {
        self.release.as_ref().filter(|r| r.version > Version::own())
    }
    pub fn busy(&self) -> bool {
        matches!(self.stage, Stage::Fetching(_) | Stage::Ready)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Code {
    pub digits: String,
    pub from: String,
    pub copied: bool,
    pub until: Instant,
}

/// A screenshot the pill has on offer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    pub id: u64,
    pub until: Instant,
    /// Its picture is still on the way there.
    pub away: bool,
}

/// What the pill is showing while closed; the first that applies.
#[derive(Clone, Debug, PartialEq)]
pub enum Pill {
    /// Agents that wait or work, when there is nothing else to tell.
    Agents,
    DeviceLow,
    Volume,
    Toast,
    Shot,
    Code,
    Timer,
    Media,
    Next(i64, String),
    Idle,
}

#[derive(PartialEq)]
pub struct BarDisplay {
    pub monitor: os::util::Monitor,
    pub refresh_hz: f64,
    pub key: String,
    pub enabled: bool,
}

/// Only for moving focus inside the current list. Never a pairing or alert identity.
#[derive(Clone, PartialEq, Eq)]
pub enum DeviceRow {
    Container(u128),
    Address(u64),
    Name(String),
}
impl DeviceRow {
    pub fn of(d: &os::net::Bluetooth) -> Self {
        d.container.map(Self::Container).or_else(|| d.address.map(Self::Address)).unwrap_or_else(|| Self::Name(d.name.clone()))
    }
}
pub enum PanelFocus {
    Source,
    Microphone,
    Battery(Option<DeviceRow>),
}

pub struct DeviceLow {
    pub key: u128,
    pub name: String,
    pub level: u8,
    pub others: usize,
    pub until: Instant,
}
impl DeviceLow {
    pub fn value(&self) -> String {
        let extra = if self.others == 0 { String::new() } else { format!("  +{}", self.others) };
        format!("{} %{}", self.level, extra)
    }
}
pub struct State {
    /// Elapsed time in a rendered scene. The live shell uses the system clocks.
    pub frame_time: Option<Duration>,
    pub cfg: Config,
    pub appearance: smooth_core::appearance::AppearanceEdit,
    pub resources: crate::app::resources::Comparison,
    pub mods: crate::mods::Registry,
    pub web_errors: Vec<u16>,
    pub look: os::util::SystemLook,
    pub intro_started: Option<Instant>,
    pub preview_edge: smooth_motion::Animated,
    pub welcome_art: std::cell::OnceCell<Option<Rc<Bitmap>>>,
    pub preview_art: std::cell::OnceCell<Option<Rc<Bitmap>>>,
    pub prism_art: std::cell::OnceCell<Option<Rc<Bitmap>>>,
    pub pal: Palette,
    /// Taken from the wallpaper.
    pub accent: Color,
    /// Local time in seconds.
    pub now: i64,
    pub user: String,
    pub input_language: String,

    pub apps: Vec<os::apps::App>,
    pub wins: Vec<os::wins::Win>,
    /// Window → app id.
    pub owner: HashMap<isize, String>,
    pub names: HashMap<String, String>,
    pub active: isize,
    pub attention: HashSet<isize>,
    pub tasks: Vec<Task>,
    pub order: Vec<String>,
    pub taskbar_pins: Vec<String>,
    /// The same pins as Windows keeps them.
    pub shortcuts: Vec<smooth_core::tasks::Shortcut>,
    pub icons: RefCell<HashMap<String, Option<Rc<Bitmap>>>>,
    pub wanted: RefCell<HashSet<String>>,

    pub track: Option<os::media::Track>,
    pub music_failed: bool,
    /// Only the current WebView may keep its last music frame alive.
    pub music_preview: std::rc::Weak<crate::music::fold::Still>,
    pub media_target: smooth_core::media::Target,
    pub selection: smooth_core::media::Selection,
    pub source_back: Option<What>,
    pub players: Vec<os::media::Player>,
    pub cover: Option<(Arc<Pixels>, Rc<Bitmap>, Option<Color>)>,
    pub levels: [f32; os::audio::BANDS],
    pub mic: smooth_core::microphone::Control,
    pub locate: Option<PanelFocus>,
    pub sound: os::audio::Sound,
    pub mixer: bool,
    pub from_connections: bool,
    pub more_quick: bool,
    /// Only while the Appearance page is open. Never written to the profile.
    pub side_by_side: bool,
    pub edit_tiles: bool,
    pub drag: crate::input::drag_hover::Hover,
    pub start: StartView,
    pub tile_drop: Option<(smooth_core::config::QuickTile, bool)>,
    pub charge: smooth_core::charge::Monitor,
    pub device_low: Option<DeviceLow>,
    pub net: os::net::Net,
    pub battery: Option<os::power::Battery>,
    pub screens: Vec<os::power::Screen>,
    /// Settings also list monitors without a bar or brightness controls.
    pub displays: Vec<BarDisplay>,
    pub mode: Option<os::power::Mode>,
    pub plans: Vec<os::power::Plan>,
    pub in_use: os::privacy::InUse,

    pub stats: os::stats::Stats,
    pub cpu: VecDeque<f32>,
    pub traffic: VecDeque<(f32, f32)>,
    pub top: Vec<os::stats::Process>,

    pub notes: Vec<os::notify::Note>,
    pub notes_denied: bool,
    pub toast: Option<Toast>,
    /// The threads of T3 Code, once they are known.
    pub agents: Option<Vec<Agent>>,
    pub code: Option<Code>,
    pub shot: Option<Shot>,
    pub volume_until: Option<Instant>,
    pub volume_of: Option<(String, f32)>,
    pub tray: Vec<os::tray::Icon>,

    pub weather: Option<Weather>,
    pub towns: Vec<Town>,
    pub events: Vec<Event>,
    pub own: Vec<OwnEvent>,
    pub todos: Vec<Todo>,
    pub stash: Stash,
    pub screen: ScreenTime,
    pub accounts: Vec<Plan>,
    pub found: crate::jobs::Found,
    pub github: Vec<(Date, u8, u32)>,
    pub update: Update,
    pub wallpaper: Option<Rc<Bitmap>>,
    pub liquid_warning: Option<&'static str>,
    pub wallpapers: Vec<String>,
    pub recent: Vec<(String, String)>,
    pub timer: Option<Timer>,

    // The interface itself.
    pub tab: Tab,
    pub day: Date,
    pub month: bool,
    pub calendar_page: Option<CalendarPage>,
    pub agenda_open: bool,
    pub drafts: BTreeMap<Field, TextBox>,
    pub setting: Option<(Page, Rect)>,
    pub search_return: Option<(Page, String, Rect)>,
    pub editing_display: Option<String>,
    pub setup_glass: bool,
    pub practice: Practice,
    pub field: Option<Field>,
    pub query_generation: u64,
    pub result_revision: u64,
    pub palette_key: crate::win::PaletteKey,
    pub palette: bool,
    pub search_top: usize,
    pub results: Vec<Hit>,
    /// What the list of copied things shows, and which part of them.
    pub clips: Vec<u64>,
    pub sort: Sort,
    /// Which of them, in search, in that list and in the switcher.
    pub selected: usize,
    pub screen_day: i64,
    pub wifi_ask: Option<String>,
    pub switch: Vec<isize>,
    pub monitor: isize,
    /// The main one of the screens with a bar.
    pub main: isize,
    pub claude_ready: bool,
    pub autostart: bool,
}

impl State {
    pub fn flat(&self) -> bool {
        self.cfg.general.resource_mode == smooth_core::config::ResourceMode::SuperPerformance
    }

    /// Keep the user's material and optical settings intact when changing profiles.
    pub fn material(&self) -> smooth_core::config::Glass {
        use smooth_core::config::Glass;
        if self.cfg.general.resource_mode.opaque() || !self.look.transparency {
            Glass::Solid
        } else {
            self.cfg.look.glass
        }
    }

    pub fn apply_optics(&mut self) {
        use smooth_core::config::{Glass, LiquidPreset, MotionStyle};
        let look = &self.cfg.look;
        let liquid = self.material() == Glass::Liquid;
        let smooth = liquid && look.liquid_preset == LiquidPreset::Smooth;
        let stretch = if smooth && self.animations() && look.style == MotionStyle::Springy { look.stretch } else { 0. };
        self.pal.optics = if liquid {
            smooth_core::color::Optics {
                ultra: look.ultra_glass,
                rtx: look.rtx_glass,
                adaptive: self.cfg.general.resource_mode == smooth_core::config::ResourceMode::Balanced,
                smooth,
                blur: look.blur,
                fringe: look.fringe,
                stretch,
            }
        } else {
            Default::default()
        };
    }

    pub fn apply_look(&mut self) -> smooth_motion::Motion {
        use smooth_core::config::{Lang, Theme};
        let (cfg, sys) = (&self.cfg, self.look);
        smooth_core::i18n::set_language(match cfg.general.language {
            Lang::Auto => sys.language,
            selected => selected,
        });
        let dark = match cfg.look.theme {
            Theme::Dark => true,
            Theme::Light => false,
            Theme::Auto => sys.dark,
        };
        let accent = match cfg.look.accent.as_str() {
            "windows" => sys.accent.map(|c| smooth_core::color::readable(smooth_core::color::rgb(c))),
            c => Color::parse(c),
        };
        self.pal = Palette::new(dark, accent.unwrap_or(self.accent), cfg.look.tint);
        self.apply_optics();
        self.motion()
    }

    pub fn motion(&self) -> smooth_motion::Motion {
        use smooth_core::config::{MotionSpeed, MotionStyle};
        use smooth_motion::{Motion, Speed, Style};
        let cfg = &self.cfg;
        Motion {
            style: if cfg.look.style == MotionStyle::Calm { Style::Calm } else { Style::Springy },
            speed: match cfg.look.speed {
                MotionSpeed::Relaxed => Speed::Relaxed,
                MotionSpeed::Normal => Speed::Normal,
                MotionSpeed::Snappy => Speed::Snappy,
            },
            reduced: !self.animations(),
        }
    }

    pub fn track_position(&self, track: &os::media::Track) -> f64 {
        let Some(elapsed) = self.frame_time else { return track.now() };
        let position = track.position + if track.playing { elapsed.as_secs_f64() } else { 0.0 };
        if track.duration > 0.0 {
            position.min(track.duration)
        } else {
            position
        }
    }

    pub fn animations(&self) -> bool {
        !self.flat() && self.look.animations && self.cfg.look.animations
    }

    pub fn glass_rate(&self, monitor: isize) -> f64 {
        self.cfg.general.resource_mode.glass_hz(self.requested_glass_rate(monitor))
    }

    pub fn requested_glass_rate(&self, monitor: isize) -> f64 {
        use smooth_core::config::FrameRate;
        let hz = self.displays.iter().find(|d| d.monitor.id == monitor).map_or(60., |d| d.refresh_hz);
        match self.cfg.look.frame_rate {
            FrameRate::Full => hz,
            FrameRate::Half => hz / 2.,
            FrameRate::Quarter => hz / 4.,
            FrameRate::Fixed60 => hz.min(60.),
        }
    }

    pub fn new(cfg: Config, look: os::util::SystemLook) -> State {
        let accent = smooth_core::color::rgb(0x7aa2f7);
        let now = os::util::local_now();
        State {
            frame_time: None,
            pal: Palette::new(true, accent, cfg.look.tint),
            intro_started: None,
            preview_edge: smooth_motion::Animated::new(if cfg.bar.edge == smooth_core::config::Edge::Top { 0.0 } else { 1.0 }),
            welcome_art: Default::default(),
            preview_art: Default::default(),
            prism_art: Default::default(),
            cfg,
            appearance: Default::default(),
            resources: Default::default(),
            mods: Default::default(),
            web_errors: vec![],
            look,
            accent,
            now,
            user: String::new(),
            input_language: String::new(),
            apps: vec![],
            wins: vec![],
            owner: Default::default(),
            names: Default::default(),
            active: 0,
            attention: Default::default(),
            agents: None,
            tasks: vec![],
            order: vec![],
            taskbar_pins: vec![],
            shortcuts: vec![],
            icons: Default::default(),
            wanted: Default::default(),
            track: None,
            music_failed: false,
            music_preview: Default::default(),
            media_target: Default::default(),
            selection: Default::default(),
            source_back: None,
            players: vec![],
            cover: None,
            levels: Default::default(),
            mic: Default::default(),
            locate: None,
            sound: Default::default(),
            mixer: false,
            from_connections: false,
            more_quick: false,
            side_by_side: false,
            edit_tiles: false,
            drag: Default::default(),
            start: Default::default(),
            tile_drop: None,
            charge: Default::default(),
            device_low: None,
            net: Default::default(),
            battery: None,
            screens: vec![],
            displays: vec![],
            mode: None,
            plans: vec![],
            in_use: Default::default(),
            stats: Default::default(),
            cpu: Default::default(),
            traffic: Default::default(),
            top: vec![],
            notes: vec![],
            notes_denied: false,
            toast: None,
            code: None,
            shot: None,
            volume_until: None,
            volume_of: None,
            tray: vec![],
            weather: None,
            towns: vec![],
            events: vec![],
            own: vec![],
            todos: vec![],
            stash: Default::default(),
            screen: Default::default(),
            accounts: vec![],
            found: Default::default(),
            github: vec![],
            update: Update::default(),
            wallpaper: None,
            liquid_warning: None,
            wallpapers: vec![],
            recent: vec![],
            timer: None,
            tab: Tab::Stash,
            day: Date::of(now),
            month: false,
            calendar_page: None,
            agenda_open: false,
            drafts: Default::default(),
            setting: None,
            search_return: None,
            editing_display: None,
            setup_glass: false,
            practice: Default::default(),
            field: None,
            query_generation: 0,
            result_revision: 0,
            palette_key: Default::default(),
            palette: false,
            search_top: 0,
            results: vec![],
            clips: vec![],
            sort: Sort::All,
            selected: 0,
            screen_day: 0,
            wifi_ask: None,
            switch: vec![],
            monitor: 0,
            main: 0,
            claude_ready: false,
            autostart: false,
        }
    }
    pub fn today(&self) -> Date {
        Date::of(self.now)
    }
    pub fn h24(&self) -> bool {
        use smooth_core::config::Clock;
        match self.cfg.general.clock {
            Clock::Auto => self.look.h24,
            Clock::H24 => true,
            Clock::H12 => false,
        }
    }
    pub fn clock(&self, minutes: i64) -> String {
        smooth_core::date::clock(minutes, self.h24())
    }
    pub fn draft(&self, f: Field) -> &str {
        self.drafts.get(&f).map_or("", |t| t.text.as_str())
    }
    /// Which of the listed clips to begin with: the one copied last. Those kept for good stand above
    /// it. In a search the best is always the first.
    pub fn newest(&self) -> usize {
        let kept = |id: &u64| self.stash.get(*id).is_some_and(|i| i.pinned);
        self.clips.iter().position(|id| !kept(id)).filter(|_| self.draft(Field::Clips).trim().is_empty()).unwrap_or(0)
    }
    /// The picture for an app or file, or nothing yet; a missing one is asked for.
    pub fn icon(&self, key: &str) -> Option<Rc<Bitmap>> {
        let icons = self.icons.borrow();
        match icons.get(key) {
            Some(i) => i.clone(),
            None => {
                self.wanted.borrow_mut().insert(key.to_string());
                None
            }
        }
    }
    /// The app behind a notification. Some programs send theirs under a name of their own.
    pub fn sender(&self, n: &os::notify::Note) -> String {
        let (id, name) = (&n.aumid, &n.app);
        let under = |a: &str| id.strip_prefix(a).is_some_and(|r| r.starts_with('.'));
        let app = self.apps.iter().find(|a| a.id == *id).or_else(|| self.apps.iter().filter(|a| under(&a.id)).max_by_key(|a| a.id.len()));
        app.or_else(|| self.apps.iter().find(|a| !name.is_empty() && a.name == *name)).map_or(id, |a| &a.id).clone()
    }
    pub fn app_name(&self, id: &str) -> String {
        if let Some(a) = self.app(id) {
            return a.name.clone();
        }
        self.names.get(id).cloned().unwrap_or_else(|| os::util::file_stem(id))
    }
    pub fn app(&self, id: &str) -> Option<&os::apps::App> {
        self.apps.iter().find(|a| a.id == id)
    }
    pub fn programs(&self, app: &str) -> Vec<String> {
        let installed = self.app(app).map(|a| &a.target);
        let open = self.wins.iter().filter(|w| w.aumid.eq_ignore_ascii_case(app) || self.owner.get(&w.hwnd).is_some_and(|id| id == app)).map(|w| &w.exe);
        installed.into_iter().chain(open).filter(|p| !p.is_empty()).cloned().collect()
    }
    pub fn player_can_toggle(&self) -> bool {
        self.players.iter().find(|p| p.key == self.media_target.0).is_none_or(|p| p.can_play_pause)
    }
    pub fn player_session(&self) -> Option<&os::audio::Session> {
        let source = &self.track.as_ref()?.app;
        let windows = self.wins.iter().filter_map(|w| Some((self.owner.get(&w.hwnd)?.as_str(), w.aumid.as_str(), w.exe.as_str())));
        let app = smooth_core::tasks::media_owner(source, windows).unwrap_or(source);
        let exes: Vec<_> = self.sound.sessions.iter().map(|s| s.exe.as_str()).collect();
        let index = smooth_core::tasks::audio_session(app, &self.programs(app), &exes)?;
        self.sound.sessions.get(index)
    }
    pub fn pins(&self) -> &[String] {
        self.cfg.bar.pins.as_deref().unwrap_or(&self.taskbar_pins)
    }
    /// Whether the bar of a screen leaves out what is on the others.
    fn own_only(&self, monitor: isize) -> bool {
        let b = &self.cfg.bar;
        b.all_screens && (b.apps_on == AppsOn::Own || b.apps_on == AppsOn::MainAndOwn && monitor != self.main)
    }
    // Keep windows on disabled displays reachable from the first remaining bar.
    fn on_bar(&self, window: isize, bar: isize) -> bool {
        window == bar || bar == self.main && self.displays.iter().any(|d| d.monitor.id == window && !d.enabled)
    }
    pub fn bar_on(&self, monitor: isize) -> &BarStyle {
        let bar = &self.cfg.bar;
        if bar.displays.is_empty() {
            return &bar.style;
        }
        let key = self.displays.iter().find(|d| d.monitor.id == monitor).map(|d| d.key.as_str());
        bar.for_display(key)
    }

    pub fn edited_bar(&self) -> &BarStyle {
        self.cfg.bar.for_display(self.editing_display.as_deref())
    }

    /// Direct edits and the pencil use the same display, even if a pinned
    /// Settings window is currently editing a different one.
    pub fn edit_key(&self, monitor: isize) -> Option<String> {
        self.displays.iter().find(|d| d.monitor.id == monitor && (self.displays.len() > 1 || self.cfg.bar.displays.contains_key(&d.key))).map(|d| d.key.clone())
    }

    /// The app buttons of one screen.
    pub fn tasks_on(&self, monitor: isize) -> std::borrow::Cow<'_, [Task]> {
        use std::borrow::Cow;
        let bar = self.bar_on(monitor);
        let (pinned, running) = (bar.shows(BarPart::Pinned), bar.shows(BarPart::Running));
        if !pinned && !running {
            return Cow::Borrowed(&[]);
        }
        let visible = |t: &Task| t.pinned && pinned || !t.windows.is_empty() && running;
        if !self.own_only(monitor) {
            return if pinned && running { Cow::Borrowed(&self.tasks) } else { Cow::Owned(self.tasks.iter().filter(|t| visible(t)).cloned().collect()) };
        }
        let mut own = smooth_core::tasks::only(&self.tasks, monitor == self.main, |h| self.wins.iter().any(|w| w.hwnd == h && self.on_bar(w.monitor, monitor)));
        own.retain(visible);
        Cow::Owned(own)
    }

    pub fn bar_background(&self, monitor: isize, i: Island) -> bool {
        let bar = self.bar_on(monitor);
        match i {
            Island::Mod(slot) => bar.shows(BarPart::Background) && self.mods.get(slot).is_some_and(|m| !bar.bare_mods.iter().any(|id| id == m.id())),
            _ => bar.background(i),
        }
    }

    pub fn detached_pill(&self, monitor: isize) -> bool {
        self.bar_on(monitor).pill.placement != smooth_core::config::PillPlacement::Bar && self.bar_island(monitor, Island::Pill)
    }

    pub fn bar_island(&self, monitor: isize, i: Island) -> bool {
        let bar = self.bar_on(monitor);
        bar.visible(i, &self.cfg.bar.order)
            && self.mods.island_enabled(i)
            && match i {
                Island::Mod(slot) => self.mods.get(slot).is_some_and(|m| !bar.hidden_mods.iter().any(|id| id == m.id())),
                _ => true,
            }
    }
    /// The windows an app button of that screen stands for, front to back. If they are all elsewhere, those.
    pub fn windows_on(&self, id: &str, monitor: isize) -> Vec<&os::wins::Win> {
        let all: Vec<_> = self.wins.iter().filter(|w| self.owner.get(&w.hwnd).is_some_and(|o| o == id)).collect();
        let own: Vec<_> = all.iter().copied().filter(|w| self.on_bar(w.monitor, monitor)).collect();
        if own.is_empty() || !self.own_only(monitor) {
            all
        } else {
            own
        }
    }
    pub fn pill_star(&self, monitor: isize) -> bool {
        self.bar_on(monitor).music_star && self.mods.music()
    }

    pub fn low_visible(&self, monitor: isize, now: Instant) -> bool {
        self.device_low.as_ref().is_some_and(|d| d.until > now) && self.bar_island(monitor, Island::Pill) && self.bar_on(monitor).quick.bluetooth
    }

    pub fn pill_active(&self, monitor: isize) -> bool {
        match self.pill(monitor) {
            Pill::Media => self.track.as_ref().is_some_and(|t| t.playing),
            Pill::Timer | Pill::Next(..) | Pill::Agents => true,
            _ => false,
        }
    }

    pub fn pill(&self, monitor: isize) -> Pill {
        self.pill_at(monitor, Instant::now())
    }

    fn pill_at(&self, monitor: isize, now: Instant) -> Pill {
        let bar = self.bar_on(monitor);
        let track = self.track.as_ref().filter(|_| bar.shows_track() || bar.music_star && self.mods.music());
        let toast = self.toast.as_ref().map(|t| t.until).filter(|t| *t > now);
        let shot = self.shot.map(|s| s.until).filter(|t| *t > now);
        if bar.shows(BarPart::VolumePopup) && self.volume_until.is_some_and(|t| t > now) {
            Pill::Volume
        } else if shot.is_some() && shot > toast {
            // Of these two whichever came last.
            Pill::Shot
        } else if toast.is_some() {
            Pill::Toast
        } else if self.code.as_ref().is_some_and(|c| c.until > now) {
            Pill::Code
        } else if self.low_visible(monitor, now) {
            Pill::DeviceLow
        } else if bar.shows(BarPart::Timer) && self.timer.is_some() {
            Pill::Timer
        } else if track.is_some_and(|t| t.playing) {
            Pill::Media
        } else if let Some((start, title)) = self.next_event().filter(|_| bar.shows(BarPart::Event)) {
            Pill::Next(start, title.into())
        } else if bar.shows(BarPart::Agents) && !self.busy_agents().is_empty() {
            Pill::Agents
        } else if track.is_some() {
            Pill::Media
        } else {
            Pill::Idle
        }
    }
    /// T3 Code, if it is installed.
    pub fn t3(&self) -> Option<&os::apps::App> {
        self.apps.iter().find(|a| a.name.starts_with("T3 Code"))
    }
    /// The agents that wait for the user, or else those at work, if that is of interest.
    pub fn busy_agents(&self) -> Vec<&Agent> {
        let all = || self.agents.iter().flatten();
        let waiting: Vec<_> = all().filter(|a| a.phase.waits()).collect();
        if waiting.is_empty() && self.cfg.alerts.agents == Agents::All {
            all().filter(|a| a.phase == Phase::Working).collect()
        } else {
            waiting
        }
    }
    /// Does a program want the user?
    pub fn alert(&self, t: &Task) -> bool {
        t.windows.iter().any(|w| self.attention.contains(w)) || !t.windows.is_empty() && self.t3().is_some_and(|a| a.id == t.id) && self.agents.iter().flatten().any(|a| a.phase.waits())
    }
    /// The first event starting within the hour, own ones included.
    fn next_event(&self) -> Option<(i64, &str)> {
        let events = self.events.iter().filter(|e| !e.all_day).map(|e| (e.start, e.title.as_str()));
        // Without a time they are kept at midnight.
        let own = self.own.iter().filter(|e| minutes(e.start) != 0).map(|e| (e.start, e.title.as_str()));
        events.chain(own).filter(|e| (self.now - 300..=self.now + 3600).contains(&e.0)).min_by_key(|e| e.0)
    }
    /// Events of one day, own ones included, in order: start, end, title, place, index of an own event.
    pub fn agenda(&self, day: Date) -> Vec<(i64, i64, String, String, Option<usize>)> {
        let (a, b) = (day.at(0), day.add(1).at(0));
        let mut v: Vec<_> = self
            .events
            .iter()
            .filter(|e| e.start < b && e.end.max(e.start + 1) > a)
            .map(|e| (if e.all_day { a } else { e.start }, if e.all_day { b } else { e.end }, e.title.clone(), e.place.clone(), None))
            .collect();
        v.extend(self.own.iter().enumerate().filter(|(_, e)| e.start >= a && e.start < b).map(|(i, e)| (e.start, e.start, e.title.clone(), String::new(), Some(i))));
        v.sort_by(|a, b| a.0.cmp(&b.0).then(a.2.cmp(&b.2)));
        v
    }
    pub fn unread(&self) -> usize {
        self.notes.len()
    }

    pub fn clear_count(&self, tab: Tab) -> usize {
        match tab {
            Tab::Stash => self.stash.items.iter().filter(|i| !i.pinned).count(),
            Tab::Todo => self.todos.iter().filter(|t| t.done).count(),
            Tab::Notes => self.notes.len(),
        }
    }

    pub fn event_dots(&self, day: Date) -> usize {
        let (a, b) = (day.at(0), day.add(1).at(0));
        let external = self.events.iter().filter(|e| e.start < b && e.end.max(e.start + 1) > a).take(3).count();
        external + self.own.iter().filter(|e| (a..b).contains(&e.start)).take(3 - external).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn v13_visibility_sequence() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: smooth_core::config::Lang::En, accent: None });
        let now = Instant::now();
        let at = |ms| now + Duration::from_millis(ms);
        st.track = Some(os::media::Track {
            app: "test".into(),
            title: "test".into(),
            artist: String::new(),
            cover: None,
            playing: true,
            position: 0.,
            duration: 30.,
            at: now,
            can_next: true,
            can_prev: true,
            can_seek: true,
            sources: 1,
        });
        assert_eq!(st.pill_at(0, now), Pill::Media);
        st.timer = Some(Timer { total: 60, ends: at(60000), paused: None, focus: false });
        assert_eq!(st.pill_at(0, now), Pill::Timer);
        st.volume_until = Some(at(350));
        assert_eq!(st.pill_at(0, at(349)), Pill::Volume);
        assert_eq!(st.pill_at(0, at(350)), Pill::Timer);
        st.timer = None;
        assert_eq!(st.pill_at(0, at(351)), Pill::Media);
        st.track.as_mut().unwrap().playing = false;
        st.volume_until = None;
        assert!(!st.pill_active(0));
        st.track = None;
        st.shot = Some(Shot { id: 1, until: at(500), away: false });
        assert_eq!(st.pill_at(0, at(360)), Pill::Shot);
        st.toast = Some(Toast {
            note: os::notify::Note { id: 1, app: String::new(), aumid: String::new(), title: String::new(), body: String::new(), at: 0, face: None, link: None },
            until: at(600),
            to: To::Sender,
        });
        assert_eq!(st.pill_at(0, at(370)), Pill::Toast);
        assert_eq!(st.pill_at(0, at(600)), Pill::Idle);
    }
    #[test]
    fn a_second_screen_shows_what_is_on_it() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: smooth_core::config::Lang::En, accent: None });
        st.main = 1;
        for (hwnd, id, monitor) in [(10, "a", 1), (11, "a", 2), (12, "b", 1)] {
            st.wins.push(os::wins::Win { hwnd, title: "x".into(), aumid: id.into(), exe: String::new(), pid: 1, minimized: false, monitor });
            st.owner.insert(hwnd, id.into());
        }
        let task = |id: &str, windows: &[isize], pinned| Task { id: id.into(), windows: windows.to_vec(), pinned };
        st.tasks = vec![task("pin", &[], true), task("a", &[10, 11], false), task("b", &[12], false)];
        assert!(matches!(st.tasks_on(1), std::borrow::Cow::Borrowed(_)));
        let shown = |st: &State, m| st.tasks_on(m).iter().map(|t| format!("{}{}", t.id, t.windows.len())).collect::<Vec<_>>().join(" ");
        let windows = |st: &State, id, m| st.windows_on(id, m).iter().map(|w| w.hwnd).collect::<Vec<_>>();
        assert_eq!((shown(&st, 1), shown(&st, 2)), ("pin0 a2 b1".into(), "pin0 a2 b1".into()));
        st.cfg.bar.apps_on = AppsOn::MainAndOwn;
        assert_eq!((shown(&st, 1), shown(&st, 2)), ("pin0 a2 b1".into(), "a1".into()));
        assert_eq!((windows(&st, "a", 1), windows(&st, "a", 2)), (vec![10, 11], vec![11]));
        assert_eq!(windows(&st, "b", 2), [12], "better the one elsewhere than a second one");
        st.cfg.bar.apps_on = AppsOn::Own;
        assert_eq!((shown(&st, 1), shown(&st, 2)), ("pin0 a1 b1".into(), "a1".into()));
        // A disabled screen's windows remain reachable on the remaining bar.
        let monitor = os::util::Monitor { id: 1, name: "test".into(), x: 0, y: 0, w: 1920, h: 1080, scale: 1., primary: true };
        st.displays.push(BarDisplay { monitor, key: "test".into(), enabled: false, refresh_hz: 60. });
        st.main = 2;
        assert_eq!(shown(&st, 2), "pin0 a2 b1");
        assert_eq!(windows(&st, "a", 2), [10, 11]);
        // With a single bar nothing may go missing.
        st.cfg.bar.all_screens = false;
        assert_eq!(shown(&st, 1), "pin0 a2 b1");
    }
    #[test]
    fn a_holiday_lasts_all_day() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: smooth_core::config::Lang::En, accent: None });
        let d = Date::new(2026, 12, 24);
        st.events = vec![Event { title: "Holiday".into(), place: String::new(), start: d.at(0), end: d.add(2).at(0), all_day: true }];
        for day in [d, d.add(1)] {
            let v = st.agenda(day);
            assert_eq!((v.len(), v[0].0, v[0].1), (1, day.at(0), day.add(1).at(0)));
        }
        assert!(st.agenda(d.add(2)).is_empty());
    }
    #[test]
    fn the_pill_shows_events_of_your_own() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: smooth_core::config::Lang::En, accent: None });
        let d = Date::new(2026, 12, 24);
        let own = |title: &str, start| OwnEvent { title: title.into(), start };
        st.now = d.at(14 * 60 + 30);
        st.own = vec![own("Later", d.at(16 * 60)), own("Dentist", d.at(15 * 60))];
        assert_eq!(st.pill(0), Pill::Next(d.at(15 * 60), "Dentist".into()));
        st.events = vec![Event { title: "Call".into(), place: String::new(), start: d.at(14 * 60 + 45), end: d.at(15 * 60), all_day: false }];
        assert_eq!(st.pill(0), Pill::Next(d.at(14 * 60 + 45), "Call".into()));
        // One without a time is kept at midnight, and does not start then.
        st.now = d.at(23 * 60 + 30);
        st.own = vec![own("Birthday", d.add(1).at(0))];
        assert_eq!(st.next_event(), None);
    }
}

impl Hit {
    /// Compare the payload, never the localized label or rank.
    pub fn same_action(&self, other: &Self) -> bool {
        use Act::*;
        match (&self.act, &other.act) {
            (Launch(a), Launch(b)) | (Copy(a), Copy(b)) => a == b,
            (Url(a), Url(b)) => a == b && self.kind == other.kind,
            (SearchWindow(a, p), SearchWindow(b, q)) => a == b && p == q,
            (Timer(a), Timer(b)) => a == b,
            (Open(a), Open(b)) => a == b,
            (OpenSpace(a), OpenSpace(b)) => a == b && self.title == other.title,
            (Session(a), Session(b)) => a == b,
            (Focus, Focus) | (ColorPicker, ColorPicker) => true,
            _ => false,
        }
    }
}
impl State {
    pub fn reveal_result(&mut self) {
        self.search_top = self.search_top.min(self.results.len().saturating_sub(1));
        if self.selected < self.results.len() {
            self.search_top = self.search_top.min(self.selected).max((self.selected + 1).saturating_sub(crate::views::start::ROWS));
        }
    }
}

#[derive(Default)]
pub struct StartView {
    pub folder: Option<String>,
    pub naming: Option<smooth_core::start::Edit>,
    pub target: Option<smooth_core::start::Edit>,
    pub ready: bool,
    pub restore: Option<String>,
    pub scroll: f32,
}
impl State {
    pub fn folder(&self) -> Option<&smooth_core::start::StartFolder> {
        self.cfg.bar.start_folders.iter().find(|f| Some(&f.id) == self.start.folder.as_ref())
    }
}
