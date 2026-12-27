//! Settings. One TOML file; anything missing or wrong falls back to its default.
use crate::color::Color;
use crate::feeds::Town;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

macro_rules! choice {
    ($(#[$m:meta])* $n:ident { $($v:ident),+ }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "kebab-case")]
        pub enum $n { #[default] $($v),+ }
        impl $n { pub const ALL: &'static [$n] = &[$($n::$v),+]; }
    };
}

choice!(Edge { Bottom, Top });
choice!(
    /// Which open apps the bar of a screen shows, when there is one on every screen. `MainAndOwn`: all of them on the
    /// main one, elsewhere those with a window there. `Own`: on each those with a window there; pins stay on the main one.
    AppsOn { Everywhere, MainAndOwn, Own }
);
choice!(
    /// When the bar leaves by itself.
    Hide { Never, Covered, Always }
);
choice!(
    /// Which limit of an account stands for all of them.
    Number { Fullest, Session, Week }
);
choice!(
    /// What the numbers and rings of the AI limits stand for.
    Count { Left, Used }
);
choice!(
    /// How much of the AI limits the bar shows: only rings, one inside the other, or also words.
    Detail { Rings, Numbers, Names }
);
choice!(
    /// Which news of the agents in T3 Code the pill tells: none, only when one cannot go on alone, or also when one is done.
    Agents { Off, Needed, All }
);
choice!(
    /// Where an AI account is shown.
    Seat { Bar, Panel, Hidden }
);
choice!(
    /// What the disk island tells: the space that is left, or how busy the drive is.
    DiskShows { Free, Activity }
);
choice!(Glass { Live, Wallpaper, Solid, Liquid });
choice!(Theme { Dark, Light, Auto });
choice!(MotionStyle { Springy, Calm });
choice!(MotionSpeed { Normal, Relaxed, Snappy });
choice!(Clock { Auto, H24, H12 });
choice!(Units { Celsius, Fahrenheit });
choice!(Lang { Auto, En, Pl, Ru });
choice!(Size { Normal, Small, Large, Larger });
choice!(Engine { Google, DuckDuckGo, Bing, Brave });

impl Size {
    pub fn factor(self) -> f32 {
        match self {
            Size::Small => 0.88,
            Size::Normal => 1.0,
            Size::Large => 1.14,
            Size::Larger => 1.3,
        }
    }
}

impl Engine {
    pub fn url(self, q: &str) -> String {
        let base = match self {
            Engine::Google => "https://www.google.com/search?q=",
            Engine::DuckDuckGo => "https://duckduckgo.com/?q=",
            Engine::Bing => "https://www.bing.com/search?q=",
            Engine::Brave => "https://search.brave.com/search?q=",
        };
        format!("{base}{}", crate::search::encode(q))
    }
    pub fn name(self) -> &'static str {
        match self {
            Engine::Google => "Google",
            Engine::DuckDuckGo => "DuckDuckGo",
            Engine::Bing => "Bing",
            Engine::Brave => "Brave",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Island {
    Status,
    Pill,
    Apps,
    Memory,
    Cpu,
    Disk,
    Network,
    Ai,
    Github,
    ScreenTime,
    Wallpaper,
    #[serde(skip)]
    Mod(u16),
    Tray,
}

impl Island {
    pub const ALL: &'static [Island] =
        &[Island::Status, Island::Pill, Island::Apps, Island::Memory, Island::Cpu, Island::Disk, Island::Network, Island::Ai, Island::Github, Island::ScreenTime, Island::Wallpaper, Island::Tray];
    /// The pill and the apps are the bar itself; the rest can be switched off.
    pub fn fixed(self) -> bool {
        matches!(self, Island::Pill | Island::Apps | Island::Status)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub general: General,
    pub look: Look,
    pub bar: Bar,
    pub home: Home,
    pub weather: WeatherCfg,
    pub search: SearchCfg,
    pub alerts: Alerts,
    pub games: Games,
    pub feeds: Feeds,
    pub ai: Ai,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub mods: std::collections::BTreeMap<String, crate::mods::Preference>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct General {
    pub language: Lang,
    pub name: String,
    pub size: Size,
    pub replace_taskbar: bool,
    pub win_key: bool,
    pub alt_tab: bool,
    pub media_keys: bool,
    /// Win+V opens our list of copied things.
    pub clips_key: bool,
    pub clock: Clock,
    pub week_starts_monday: bool,
    /// Kept for older Smooth builds sharing this profile.
    pub welcomed: bool,
    pub setup_complete: bool,
    pub startup_sound: bool,
    /// Ask GitHub for new versions.
    pub updates: bool,
    /// Download in the background and install on the next launch.
    pub auto_update: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub theme: Theme,
    pub glass: Glass,
    /// Only Liquid may use the monitor as its background. Always opt in.
    pub refract_windows: bool,
    /// Depth of the lens from 0 (flat) to 1 (strong).
    pub refraction: f32,
    /// 0.3 (clear) – 0.95 (nearly solid).
    pub tint: f32,
    /// `#rrggbb`; empty follows the wallpaper.
    pub accent: String,
    pub font: String,
    pub style: MotionStyle,
    pub speed: MotionSpeed,
    pub marquee: bool,
    pub album_colour: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bar {
    pub edge: Edge,
    #[serde(deserialize_with = "supported_bar_order")]
    pub order: Vec<Island>,
    pub all_screens: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hidden_monitors: Vec<String>,
    /// Only with a bar on every screen.
    pub apps_on: AppsOn,
    /// Open panels beside the bar without moving its islands.
    pub floating_panels: bool,
    pub hide: Hide,
    /// Only while the bar never hides.
    pub reserve_space: bool,
    /// App icon size in device-independent pixels.
    pub icon_size: f32,
    pub magnify: bool,
    pub middle_click_closes: bool,
    pub labels: bool,
    pub music_star: bool,
    pub show_track: bool,
    pub track_title: bool,
    pub track_cover: bool,
    pub track_wave: bool,
    pub disk: DiskShows,
    /// App ids. `None` until the first change: then the taskbar's own pins are used.
    pub pins: Option<Vec<String>>,
    pub hidden_apps: Vec<String>,
    pub icons: BTreeMap<String, String>,
    pub start_pins: Option<Vec<String>>,
    /// Persistent notification icon identities, in the order they were pinned.
    pub tray_pins: Vec<String>,
}

// Keep the supported islands in their original order when opening a profile
// from an edition with different built-in islands.
fn supported_bar_order<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Vec<Island>, D::Error> {
    Ok(Vec::<toml::Value>::deserialize(deserializer)?.into_iter().filter_map(|value| value.try_into().ok()).collect())
}

impl Bar {
    pub fn shows_track(&self) -> bool {
        self.show_track && (self.track_title || self.track_cover || self.track_wave)
    }

    /// Connected display keys, primary first. Temporarily show the primary bar
    /// when every preferred display is unplugged, without changing preferences.
    pub fn screen_mask(&self, keys: &[String]) -> Vec<bool> {
        let mut mask: Vec<_> = keys.iter().map(|key| self.all_screens && !self.hidden_monitors.contains(key)).collect();
        if !mask.is_empty() && !mask.contains(&true) {
            mask[0] = true;
        }
        mask
    }

    pub fn toggle_screen(&mut self, keys: &[String], index: usize) {
        let mut mask = self.screen_mask(keys);
        if index >= mask.len() {
            return;
        }
        mask[index] ^= true;
        if !mask.contains(&true) {
            return;
        }
        self.all_screens = true;
        self.hidden_monitors.retain(|key| !keys.contains(key));
        self.hidden_monitors.extend(keys.iter().zip(mask).filter(|(_, on)| !on).map(|(key, _)| key.clone()));
    }

    pub fn toggle_tray_pin(&mut self, key: &str) {
        if self.tray_pins.iter().any(|k| k == key) {
            self.tray_pins.retain(|k| k != key);
        } else {
            self.tray_pins.push(key.to_owned());
            if !self.order.contains(&Island::Tray) {
                let at = self.order.iter().position(|i| *i == Island::Status).unwrap_or(0);
                self.order.insert(at, Island::Tray);
            }
        }
    }
}

impl Bar {
    pub const ICON_SIZE_MIN: f32 = 16.0;
    pub const ICON_SIZE_MAX: f32 = 32.0;
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Home {
    pub media: bool,
    pub timer: bool,
    pub stash: bool,
    pub todo: bool,
    pub notifications: bool,
    pub calendar: bool,
    pub focus_minutes: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WeatherCfg {
    pub town: Option<Town>,
    pub units: Units,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchCfg {
    pub engine: Engine,
    pub files: bool,
    pub recent: bool,
    /// Every app below the pins in Start; without it the search still finds them.
    pub all_apps: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Alerts {
    pub do_not_disturb: bool,
    pub in_pill: bool,
    pub codes: bool,
    pub seconds: u32,
    pub agents: Agents,
    /// Screenshots wait in the pill for a moment, to be dragged somewhere.
    pub shots: bool,
    pub muted: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Games {
    pub step_aside: bool,
    pub exes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Feeds {
    pub github: String,
    pub calendars: Vec<String>,
    pub clipboard: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ai {
    /// Read what T3 Code knows.
    pub t3: bool,
    pub codex: bool,
    /// Files and https addresses with numbers of one's own.
    pub sources: Vec<String>,
    pub number: Number,
    pub count: Count,
    pub detail: Detail,
    pub warn: bool,
    /// By account. For the others see `usage::seats`.
    pub accounts: BTreeMap<String, Seat>,
}

impl Default for General {
    fn default() -> Self {
        Self {
            language: Lang::Auto,
            name: String::new(),
            size: Size::Normal,
            replace_taskbar: true,
            win_key: true,
            alt_tab: true,
            media_keys: true,
            clips_key: true,
            clock: Clock::Auto,
            week_starts_monday: true,
            welcomed: false,
            setup_complete: false,
            startup_sound: true,
            updates: true,
            auto_update: false,
        }
    }
}
impl General {
    /// Old profiles already made this choice in their original wizard.
    pub fn desktop_ready(&self) -> bool {
        self.welcomed || self.setup_complete
    }
}
impl Default for Look {
    fn default() -> Self {
        Self {
            theme: Theme::Auto,
            glass: Glass::Liquid,
            refract_windows: false,
            refraction: 0.65,
            tint: 0.62,
            accent: String::new(),
            font: String::new(),
            style: MotionStyle::Springy,
            speed: MotionSpeed::Normal,
            marquee: true,
            album_colour: true,
        }
    }
}
impl Default for Bar {
    fn default() -> Self {
        use Island::*;
        Self {
            edge: Edge::Bottom,
            order: vec![Disk, Memory, Cpu, Apps, Ai, Pill, Status],
            all_screens: true,
            hidden_monitors: vec![],
            apps_on: AppsOn::Everywhere,
            floating_panels: false,
            hide: Hide::Never,
            reserve_space: true,
            icon_size: 26.0,
            magnify: true,
            middle_click_closes: false,
            labels: true,
            music_star: true,
            show_track: true,
            track_title: true,
            track_cover: true,
            track_wave: true,
            disk: DiskShows::Free,
            pins: None,
            hidden_apps: vec![],
            icons: BTreeMap::new(),
            start_pins: None,
            tray_pins: vec![],
        }
    }
}
impl Default for Home {
    fn default() -> Self {
        Self { media: true, timer: true, stash: true, todo: true, notifications: true, calendar: true, focus_minutes: 25 }
    }
}
impl Default for WeatherCfg {
    fn default() -> Self {
        Self { town: None, units: Units::Celsius }
    }
}
impl Default for SearchCfg {
    fn default() -> Self {
        Self { engine: Engine::Google, files: true, recent: true, all_apps: true }
    }
}
impl Default for Alerts {
    fn default() -> Self {
        Self { do_not_disturb: false, in_pill: true, codes: true, seconds: 6, agents: Agents::Off, shots: true, muted: vec![] }
    }
}
impl Default for Games {
    fn default() -> Self {
        Self { step_aside: true, exes: vec![] }
    }
}
impl Default for Feeds {
    fn default() -> Self {
        Self { github: String::new(), calendars: vec![], clipboard: true }
    }
}

impl Default for Ai {
    fn default() -> Self {
        Self { t3: true, codex: true, sources: vec![], number: Number::Fullest, count: Count::Left, detail: Detail::Rings, warn: true, accounts: BTreeMap::new() }
    }
}
impl Ai {
    /// What to show for a limit of which this share, 0–1, is used.
    pub fn shown(&self, used: f32) -> f32 {
        match self.count {
            Count::Left => 1.0 - used,
            Count::Used => used,
        }
    }
}
impl Config {
    /// One bad value must not throw away the whole file, so each section is read on its own.
    pub fn parse(text: &str) -> Config {
        let Ok(t) = text.parse::<toml::Table>() else { return Config::default() };
        fn section<T: for<'a> Deserialize<'a> + Default + Serialize>(t: &toml::Table, k: &str) -> T {
            let Some(v) = t.get(k) else { return T::default() };
            if let Ok(x) = v.clone().try_into() {
                return x;
            }
            // Drop the keys that do not parse, keep the rest.
            let mut good = toml::Table::new();
            for (key, val) in v.as_table().into_iter().flatten() {
                let mut one = toml::Table::new();
                one.insert(key.clone(), val.clone());
                if toml::Value::Table(one).try_into::<T>().is_ok() {
                    good.insert(key.clone(), val.clone());
                }
            }
            toml::Value::Table(good).try_into().unwrap_or_default()
        }
        let mut c = Config {
            general: section(&t, "general"),
            look: section(&t, "look"),
            bar: section(&t, "bar"),
            home: section(&t, "home"),
            weather: section(&t, "weather"),
            search: section(&t, "search"),
            alerts: section(&t, "alerts"),
            games: section(&t, "games"),
            feeds: section(&t, "feeds"),
            ai: section(&t, "ai"),
            mods: section(&t, "mods"),
        };
        c.repair();
        c
    }
    pub fn repair(&mut self) {
        self.general.auto_update &= self.general.updates;
        let mut seen = std::collections::HashSet::new();
        self.bar.order.retain(|i| seen.insert(*i));
        for (must, at) in [(Island::Pill, self.bar.order.len() / 2), (Island::Status, 0), (Island::Apps, usize::MAX)] {
            if !self.bar.order.contains(&must) {
                self.bar.order.insert(at.min(self.bar.order.len()), must);
            }
        }
        self.look.tint = if self.look.tint.is_finite() { self.look.tint.clamp(0.3, 0.95) } else { 0.62 };
        self.look.refraction = if self.look.refraction.is_finite() { self.look.refraction.clamp(0.0, 1.0) } else { Look::default().refraction };
        if self.look.glass != Glass::Liquid {
            self.look.refract_windows = false;
        }
        self.bar.icon_size = if self.bar.icon_size.is_finite() { self.bar.icon_size.clamp(Bar::ICON_SIZE_MIN, Bar::ICON_SIZE_MAX).round() } else { 26.0 };
        if !matches!(self.look.accent.as_str(), "" | "windows") && Color::parse(&self.look.accent).is_none() {
            self.look.accent.clear();
        }
        self.alerts.seconds = self.alerts.seconds.clamp(2, 60);
        self.home.focus_minutes = self.home.focus_minutes.clamp(1, 240);
    }
    /// Only upgrade a pre-Liquid live background. Once saved, the user's
    /// explicit choice (including switching back to Live) always wins.
    pub fn apply_liquid_preset(&mut self, path: &Path, preset: &Path) {
        if self.look.glass != Glass::Live || !preset.is_file() {
            return;
        }
        let Some(old) = crate::store::read(path).and_then(|s| s.parse::<toml::Table>().ok()) else { return };
        let Some(look) = old.get("look").and_then(toml::Value::as_table) else { return };
        if look.contains_key("refraction") || look.contains_key("refract_windows") || look.get("glass").and_then(toml::Value::as_str) != Some("live") {
            return;
        }
        let Some(data) = crate::store::read(preset).and_then(|s| s.parse::<toml::Table>().ok()) else { return };
        let Some(next) = data.get("look").and_then(toml::Value::as_table) else { return };
        if next.get("glass").and_then(toml::Value::as_str) != Some("liquid") {
            return;
        }
        let Some(strength) = next.get("refraction").and_then(toml::Value::as_float).filter(|x| (0.0..=1.0).contains(x)) else { return };
        self.look.glass = Glass::Liquid;
        self.look.refraction = strength as f32;
        self.look.refract_windows = next.get("refract_windows").and_then(toml::Value::as_bool).unwrap_or(false);
    }

    pub fn load(path: &Path) -> Config {
        let Some(t) = crate::store::read(path) else { return Config::default() };
        if t.parse::<toml::Table>().is_err() {
            // A slip made by hand would otherwise be lost for good with the next change.
            let _ = std::fs::copy(path, path.with_extension("broken.toml"));
        }
        Config::parse(&t)
    }
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let mut stock = self.clone();
        for pref in stock.mods.values_mut() {
            if let Some(slot) = pref.slot {
                if let Some(at) = self.bar.order.iter().position(|i| *i == Island::Mod(slot)) {
                    pref.position = Some(at);
                }
            }
        }
        stock.bar.order.retain(|i| !matches!(i, Island::Mod(_)));
        let text = toml::to_string_pretty(&stock).map_err(std::io::Error::other)?;
        crate::store::write_atomic(path, text.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn monitor_visibility_follows_the_device_and_never_strands_the_bar() {
        let b = Config::parse("[bar]\nhidden_monitors=['monitor-A', 'monitor-C']").bar;
        let keys = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        assert_eq!(b.screen_mask(&keys(&["monitor-A", "monitor-B", "monitor-C"])), [false, true, false]);
        assert_eq!(b.screen_mask(&keys(&["monitor-C", "monitor-B", "monitor-D"])), [false, true, true]);
        assert_eq!(b.screen_mask(&keys(&["monitor-C", "monitor-A"])), [true, false]);
        assert_eq!(b.screen_mask(&keys(&["monitor-A"])), [true]);
        assert!(b.screen_mask(&[]).is_empty());
        let mut legacy = Config::parse("[bar]\nall_screens=false").bar;
        let all = keys(&["monitor-A", "monitor-B", "monitor-C"]);
        assert_eq!(legacy.screen_mask(&all), [true, false, false]);
        legacy.toggle_screen(&all, 2);
        assert_eq!(legacy.screen_mask(&all), [true, false, true]);
        legacy.toggle_screen(&all, 0);
        legacy.toggle_screen(&all, 2);
        assert_eq!(legacy.screen_mask(&all), [false, false, true]);
        legacy.toggle_screen(&all[..2], 1);
        assert_eq!(legacy.screen_mask(&all), [true, true, true]);
    }

    #[test]
    fn auto_update_requires_opt_in_and_checks() {
        let legacy = Config::parse("[general]\nupdates=true");
        assert!(legacy.general.updates && !legacy.general.auto_update);
        assert!(Config::parse("[general]\nauto_update=true").general.auto_update);
        assert!(!Config::parse("[general]\nupdates=false\nauto_update=true").general.auto_update);
    }

    #[test]
    fn hidden_monitors_survive_a_profile_reload() {
        let path = std::env::temp_dir().join(format!("smooth-monitors-{}.toml", std::process::id()));
        let cfg = Config::parse("[bar]\nhidden_monitors=['monitor-A', 'monitor-C']");
        cfg.save(&path).unwrap();
        let saved = Config::load(&path);
        std::fs::remove_file(path).unwrap();
        assert_eq!(saved.bar.hidden_monitors, ["monitor-A", "monitor-C"]);
    }

    #[test]
    fn local_profile_keeps_liquid_and_bar_options() {
        let path = std::env::temp_dir().join(format!("smooth-local-050-{}.toml", std::process::id()));
        let mut c = Config::parse("[general]\nlanguage='ru'\n[look]\nglass='liquid'\nrefraction=0.73\n[bar]\norder=['cpu','apps','pill','status']");
        c.bar.toggle_tray_pin("app:chat:1");
        c.bar.floating_panels = true;
        c.bar.apps_on = AppsOn::Own;
        c.bar.icon_size = 32.;
        c.bar.disk = DiskShows::Activity;
        assert!(c.bar.shows_track() && c.bar.music_star && c.bar.track_title && c.bar.track_cover && c.bar.track_wave);
        c.bar.track_title = false;
        c.bar.track_cover = false;
        c.bar.music_star = false;
        c.look.accent = "windows".into();
        c.save(&path).unwrap();
        let saved = Config::load(&path);
        std::fs::remove_file(path).unwrap();
        assert_eq!(saved, c);
        assert_eq!(saved.look.glass, Glass::Liquid);
        assert_eq!(saved.general.language, Lang::Ru);
        assert_eq!(saved.bar.order, [Island::Cpu, Island::Apps, Island::Pill, Island::Tray, Island::Status]);
    }

    #[test]
    fn russian_survives_reload_with_custom_bar_order() {
        let path = std::env::temp_dir().join(format!("smooth-ru-{}.toml", std::process::id()));
        let cfg = Config::parse("[general]\nlanguage='ru'\n[bar]\norder=['cpu','apps','pill','status']");
        assert_eq!(cfg.general.language, Lang::Ru);
        assert_eq!(cfg.bar.order[0], Island::Cpu);
        cfg.save(&path).unwrap();
        assert_eq!(Config::load(&path), cfg);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn retired_islands_do_not_discard_the_saved_order() {
        let c = Config::parse("[bar]\norder=['network','retired-widget','status','pill','apps']\nall_screens=false");
        assert_eq!(c.bar.order, [Island::Network, Island::Status, Island::Pill, Island::Apps]);
        assert!(!c.bar.all_screens);
    }
    #[test]
    fn middle_click_keeps_the_old_default_and_remembers_the_choice() {
        let mut c = Config::parse("[bar]\nmagnify = false");
        assert!(!c.bar.middle_click_closes);
        c.bar.middle_click_closes = true;
        let saved = Config::parse(&toml::to_string_pretty(&c).unwrap());
        assert!(saved.bar.middle_click_closes);
        assert!(!saved.bar.magnify);
    }

    #[test]
    fn round_trip() {
        let mut c = Config::default();
        c.bar.icons.insert("app".into(), "C:\\x.png".into());
        c.weather.town = Some(Town { name: "Łódź".into(), region: "PL".into(), lat: 51.7, lon: 19.4 });
        c.bar.pins = Some(vec!["a".into()]);
        assert!(!Config::parse("[bar]\nall_screens = false").bar.floating_panels);
        c.bar.floating_panels = true;
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
    }

    #[test]
    fn tray_pins_keep_their_order_and_their_place_on_the_bar() {
        let mut c = Config::parse("[bar]\norder = [\"status\", \"pill\", \"apps\"]");
        assert!(c.bar.tray_pins.is_empty() && !c.bar.order.contains(&Island::Tray));
        c.bar.toggle_tray_pin("app:chat:1");
        c.bar.toggle_tray_pin("guid:2222");
        assert_eq!(c.bar.tray_pins, ["app:chat:1", "guid:2222"]);
        assert!(c.bar.order.windows(2).any(|pair| pair == [Island::Tray, Island::Status]));
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
        c.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(c.bar.tray_pins, ["guid:2222"]);
        // Move the tray and keep the first island in place.
        let tray = c.bar.order.iter().position(|i| *i == Island::Tray).unwrap();
        c.bar.order[tray..].rotate_left(1);
        c.bar.toggle_tray_pin("guid:2222");
        c.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(c.bar.order.last(), Some(&Island::Tray));
        assert_eq!(c.bar.order.first(), Some(&Island::Status));
        assert_eq!(c.bar.order.iter().filter(|i| **i == Island::Tray).count(), 1);
    }
    #[test]
    fn upgrade_keeps_release_preferences_and_respects_later_changes() {
        let dir = std::env::temp_dir().join(format!("smooth-upgrade-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        let preset = dir.join("liquid-preset.toml");
        std::fs::write(&path, "[look]\nglass='live'\ntint=0.48\n[bar]\nedge='bottom'\nall_screens=true").unwrap();
        std::fs::write(&preset, "[look]\nglass='liquid'\nrefraction=0.77\nrefract_windows=true\n[bar]\nedge='top'").unwrap();
        let mut cfg = Config::load(&path);
        let before = cfg.clone();
        cfg.apply_liquid_preset(&path, &preset);
        assert_eq!(cfg.look.glass, Glass::Liquid);
        assert_eq!(cfg.look.refraction, 0.77);
        assert!(cfg.look.refract_windows);
        assert_eq!(cfg.bar, before.bar);
        assert_eq!(cfg.look.tint, before.look.tint);
        assert_eq!(Config::load(&path), before);
        cfg.look.glass = Glass::Live;
        cfg.repair();
        cfg.save(&path).unwrap();
        cfg.apply_liquid_preset(&path, &preset);
        assert_eq!(cfg.look.glass, Glass::Live);
        assert!(!cfg.look.refract_windows);
        let _ = std::fs::remove_file(path);
        let _ = std::fs::remove_file(preset);
        let _ = std::fs::remove_dir(dir);
    }
    #[test]
    fn liquid_uses_wallpaper_until_requested_and_keeps_old_background_choices() {
        let look = |s: &str| Config::parse(s).look;
        assert_eq!(look("").glass, Glass::Liquid);
        assert!(!look("").refract_windows);
        for (value, kind) in [("live", Glass::Live), ("solid", Glass::Solid), ("wallpaper", Glass::Wallpaper)] {
            let l = look(&format!("[look]\nglass='{value}'\nrefract_windows=true"));
            assert_eq!(l.glass, kind);
            assert!(!l.refract_windows);
        }
        assert!(look("[look]\nglass='liquid'\nrefract_windows=true").refract_windows);
        assert_eq!(look("[look]\nrefraction=nan").refraction, Look::default().refraction);
        assert_eq!(look("[look]\nrefraction=10").refraction, 1.0);
        assert_eq!(look("[look]\nrefraction=-5").refraction, 0.0);
    }
    #[test]
    fn one_bad_value_costs_one_value() {
        let c = Config::parse("[look]\ntint = \"lots\"\nglass = \"solid\"\n[general]\nname = \"Ola\"\nsize = \"gigantic\"\n[bar]\norder = [\"cpu\", \"cpu\"]\n");
        assert_eq!((c.look.glass, c.look.tint, c.general.name.as_str(), c.general.size), (Glass::Solid, 0.62, "Ola", Size::Normal));
        for must in [Island::Pill, Island::Apps, Island::Status] {
            assert_eq!(c.bar.order.iter().filter(|i| **i == must).count(), 1);
        }
        assert_eq!(Config::parse("not toml ["), Config::default());
    }
    #[test]
    fn limits_count_down_unless_told_otherwise() {
        let ai = |s: &str| Config::parse(s).ai;
        assert_eq!((ai("").shown(0.25), ai("[ai]\ncount = \"used\"\n").shown(0.25)), (0.75, 0.25));
    }
    #[test]
    fn a_broken_file_is_kept() {
        let p = std::env::temp_dir().join(format!("smooth-{}.toml", std::process::id()));
        std::fs::write(&p, "[look\ntint = 0.5").unwrap();
        assert_eq!(Config::load(&p), Config::default());
        let copy = p.with_extension("broken.toml");
        assert_eq!(std::fs::read_to_string(&copy).unwrap(), "[look\ntint = 0.5");
        let _ = (std::fs::remove_file(p), std::fs::remove_file(copy));
    }
    #[test]
    fn values_are_clamped() {
        let c = Config::parse("[look]\ntint = 9.0\naccent = \"red\"\n[alerts]\nseconds = 0\n");
        assert_eq!((c.look.tint, c.look.accent.as_str(), c.alerts.seconds), (0.95, "", 2));
        assert_eq!(Config::parse("[look]\naccent = \"windows\"\n").look.accent, "windows");
    }
}
