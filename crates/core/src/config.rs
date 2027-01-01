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

choice!(PillPlacement { Bar, Top, Floating });
choice!(PillVisibility { Always, Events, Edge });
choice!(QuickStyle { Classic, Compact, Glass });

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PillLayout {
    pub placement: PillPlacement,
    pub visibility: PillVisibility,
    /// Fractions of the available travel, independent of resolution and scale.
    pub x: f32,
    pub y: f32,
}

impl Default for PillLayout {
    fn default() -> Self {
        Self { placement: PillPlacement::Bar, visibility: PillVisibility::Always, x: 0.5, y: 0. }
    }
}

choice!(PaletteShortcut { AltSpace, CtrlShiftSpace });
impl PaletteShortcut {
    pub fn label(self) -> &'static str {
        match self {
            Self::AltSpace => "Alt+Space",
            Self::CtrlShiftSpace => "Ctrl+Shift+Space",
        }
    }
}

fn shortcut<'de, D: serde::Deserializer<'de>>(d: D) -> Result<PaletteShortcut, D::Error> {
    Ok(toml::Value::deserialize(d)?.try_into().unwrap_or_default())
}

choice!(Edge { Bottom, Top });
choice!(HomeTab { Todo, Notes, Stash });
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
choice!(LiquidPreset { Layers, Smooth });
choice!(Theme { Dark, Light, Auto });
choice!(MotionStyle { Springy, Calm });
choice!(MotionSpeed { Normal, Relaxed, Snappy });
choice!(FrameRate { Full, Half, Quarter, Fixed60 });
choice!(StartIcon { Layers, Prism });
// Missing in older profiles. Keep their uncapped refresh and hover timing.
choice!(ResourceMode { Quality, Balanced, Performance, SuperPerformance });

impl ResourceMode {
    pub fn opaque(self) -> bool {
        matches!(self, Self::Performance | Self::SuperPerformance)
    }

    pub fn glass_hz(self, requested: f64) -> f64 {
        match self {
            Self::Quality => requested,
            Self::Balanced => requested.min(120.),
            Self::Performance | Self::SuperPerformance => requested.min(60.),
        }
    }

    pub fn counter_ms(self) -> u64 {
        match self {
            Self::Quality => 2000,
            Self::Balanced => 3000,
            Self::Performance | Self::SuperPerformance => 5000,
        }
    }

    pub fn preload_ms(self) -> Option<u64> {
        match self {
            Self::Quality => Some(120),
            Self::Balanced => Some(350),
            Self::Performance | Self::SuperPerformance => None,
        }
    }
}
choice!(Clock { Auto, H24, H12 });
choice!(DateStyle { Weekday, DayMonth, MonthDay });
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
    /// Keep these anchors ahead of optional widgets when space runs out.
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
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub spaces: Vec<crate::spaces::Space>,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub mods: std::collections::BTreeMap<String, crate::mods::Preference>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct General {
    pub language: Lang,
    pub resource_mode: ResourceMode,
    pub name: String,
    pub size: Size,
    pub replace_taskbar: bool,
    pub win_key: bool,
    pub alt_tab: bool,
    pub media_keys: bool,
    /// Win+V opens our list of copied things.
    pub clips_key: bool,
    pub clock: Clock,
    pub date_style: DateStyle,
    pub space_keys: bool,
    pub week_starts_monday: bool,
    /// Kept for older Smooth builds sharing this profile.
    pub welcomed: bool,
    pub setup_complete: bool,
    pub drag_hover_windows: bool,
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
    pub start_icon: StartIcon,
    /// Only Liquid may use the monitor as its background. Always opt in.
    pub refract_windows: bool,
    /// Use the Windows compositor instead of excluding the bar from screen capture.
    pub share_glass: bool,
    #[serde(deserialize_with = "optical_switch")]
    pub ultra_glass: bool,
    #[serde(deserialize_with = "optical_switch")]
    pub rtx_glass: bool,
    /// Depth of the lens from 0 (flat) to 1 (strong).
    pub refraction: f32,
    pub liquid_preset: LiquidPreset,
    pub blur: f32,
    pub fringe: f32,
    pub stretch: f32,
    /// 0.3 (clear) – 0.95 (nearly solid).
    pub tint: f32,
    /// `#rrggbb`; empty follows the wallpaper.
    pub accent: String,
    pub font: String,
    pub animations: bool,
    pub frame_rate: FrameRate,
    pub style: MotionStyle,
    pub speed: MotionSpeed,
    pub marquee: bool,
    pub album_colour: bool,
}

/// Accept only an explicit boolean. Preserve the rest of the profile or headless scene
/// when a newer editor writes an unfamiliar value.
fn optical_switch<'de, D: serde::Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Setting {
        Bool(bool),
        Other(serde::de::IgnoredAny),
    }
    Ok(matches!(Setting::deserialize(d)?, Setting::Bool(true)))
}

choice!(BarPart {
    Background,
    Shadow,
    Start,
    Pinned,
    Running,
    Divider,
    Indicators,
    Previews,
    Weather,
    Temperature,
    Microphone,
    Camera,
    Network,
    Volume,
    Battery,
    Charge,
    Language,
    Date,
    Clock,
    Greeting,
    Timer,
    Event,
    Agents,
    VolumePopup,
    ModLabels,
    CpuIcon,
    CpuValue,
    CpuChart,
    MemoryGauge,
    MemoryPercent,
    MemoryAmount,
    DiskGauge,
    DiskValue,
    Download,
    Upload,
    GithubIcon,
    GithubCount,
    GithubChart,
    RecentApps,
    ScreenTotal
});

choice!(QuickTile { Quiet, Focus, Snip, Theme, Picker, Night, Cast, Access, Microphone });

/// A configurable part of Quick settings. The same item can be edited in the
/// panel, in its preview, or in the settings list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuickItem {
    Network,
    Bluetooth,
    Brightness,
    Volume,
    Tray,
    Action(QuickTile),
}

impl QuickItem {
    pub const CONTROLS: [Self; 5] = [Self::Network, Self::Bluetooth, Self::Brightness, Self::Volume, Self::Tray];
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct QuickLayout {
    pub layout: QuickStyle,
    #[serde(skip_serializing_if = "Vec::is_empty", deserialize_with = "known_tiles")]
    pub wide: Vec<QuickTile>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub mod_ids: Vec<String>,
    pub width: f32,
    pub network: bool,
    pub bluetooth: bool,
    pub brightness: bool,
    pub volume: bool,
    pub tray: bool,
    #[serde(deserialize_with = "known_tiles")]
    pub order: Vec<QuickTile>,
    #[serde(skip_serializing_if = "Vec::is_empty", deserialize_with = "known_tiles")]
    pub hidden: Vec<QuickTile>,
}

fn known_tiles<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<QuickTile>, D::Error> {
    let mut list = vec![];
    for t in Vec::<toml::Value>::deserialize(d)?.into_iter().filter_map(|v| v.try_into().ok()) {
        if !list.contains(&t) {
            list.push(t);
        }
    }
    Ok(list)
}

impl Default for QuickLayout {
    fn default() -> Self {
        Self {
            layout: QuickStyle::Classic,
            wide: vec![],
            mod_ids: vec![],
            width: 424.,
            network: true,
            bluetooth: true,
            brightness: true,
            volume: true,
            tray: true,
            order: QuickTile::ALL.to_vec(),
            hidden: vec![],
        }
    }
}

impl QuickLayout {
    pub const COLUMNS: usize = 4;

    pub fn span(&self, tile: QuickTile) -> usize {
        if self.layout == QuickStyle::Glass && self.wide.contains(&tile) {
            2
        } else {
            1
        }
    }

    pub fn first_count(&self) -> usize {
        let mut used = 0;
        self.tiles()
            .take_while(|&t| {
                used += self.span(t);
                used <= Self::COLUMNS
            })
            .count()
    }

    pub fn reset_controls(&mut self) {
        self.width = Self::default().width;
        for i in QuickItem::CONTROLS {
            self.set_visible(i, true);
        }
    }

    /// Move to the visible target position without touching any hidden slots.
    pub fn insert_action(&mut self, tile: QuickTile, target: QuickTile) {
        let Some(from) = self.tiles().position(|t| t == tile) else { return };
        let Some(to) = self.tiles().position(|t| t == target) else { return };
        for _ in 0..from.abs_diff(to) {
            self.move_action(tile, to > from);
        }
    }

    pub fn tiles(&self) -> impl Iterator<Item = QuickTile> + '_ {
        self.order.iter().copied().filter(|t| !self.hidden.contains(t))
    }

    pub fn shows(&self, item: QuickItem) -> bool {
        match item {
            QuickItem::Network => self.network,
            QuickItem::Bluetooth => self.bluetooth,
            QuickItem::Brightness => self.brightness,
            QuickItem::Volume => self.volume,
            QuickItem::Tray => self.tray,
            QuickItem::Action(tile) => !self.hidden.contains(&tile),
        }
    }

    pub fn set_visible(&mut self, item: QuickItem, visible: bool) {
        match item {
            QuickItem::Network => self.network = visible,
            QuickItem::Bluetooth => self.bluetooth = visible,
            QuickItem::Brightness => self.brightness = visible,
            QuickItem::Volume => self.volume = visible,
            QuickItem::Tray => self.tray = visible,
            QuickItem::Action(tile) => {
                self.hidden.retain(|t| *t != tile);
                if !visible {
                    self.hidden.push(tile);
                }
            }
        }
    }

    /// Move one visible step, leaving hidden actions in their saved slots.
    pub fn move_action(&mut self, tile: QuickTile, down: bool) {
        let visible = |t: &QuickTile| !self.hidden.contains(t);
        let Some(i) = self.order.iter().position(|t| *t == tile && visible(t)) else { return };
        let next = if down { self.order[i + 1..].iter().position(visible).map(|offset| i + 1 + offset) } else { self.order[..i].iter().rposition(visible) };
        if let Some(j) = next {
            self.order.swap(i, j);
        }
    }
}

/// Visual choices can be shared or copied for a particular display. App pins,
/// the divider and mod positions remain a single ordered list in Bar.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BarStyle {
    pub pill: PillLayout,
    pub edge: Edge,
    /// Fraction of the screen and width of app buttons, in percent.
    pub span: f32,
    pub app_width: f32,
    pub height: f32,
    pub icon_size: f32,
    pub magnify: bool,
    pub labels: bool,
    pub quick: QuickLayout,
    /// A reversible override. Keep the saved order and individual choices intact.
    pub icons_only: bool,
    #[serde(skip_serializing_if = "Vec::is_empty", deserialize_with = "supported_bar_order")]
    pub hidden_islands: Vec<Island>,
    #[serde(skip_serializing_if = "Vec::is_empty", deserialize_with = "supported_bar_order")]
    pub bare_islands: Vec<Island>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hidden_parts: Vec<BarPart>,
    /// Package IDs, never the temporary slots in the running shell.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hidden_mods: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub bare_mods: Vec<String>,
    pub music_star: bool,
    pub show_track: bool,
    pub track_title: bool,
    pub track_cover: bool,
    pub track_wave: bool,
    pub disk: DiskShows,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bar {
    // Preserve the original [bar] profile keys.
    #[serde(flatten)]
    pub style: BarStyle,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub displays: BTreeMap<String, BarStyle>,
    #[serde(deserialize_with = "supported_bar_order")]
    pub order: Vec<Island>,
    pub all_screens: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hidden_monitors: Vec<String>,
    /// Only with a bar on every screen.
    pub apps_on: AppsOn,
    pub floating_panels: bool,
    pub hide: Hide,
    pub reserve_space: bool,
    pub middle_click_closes: bool,
    /// App ids. `None` until the first change: then the taskbar's own pins are used.
    pub pins: Option<Vec<String>>,
    pub hidden_apps: Vec<String>,
    pub icons: BTreeMap<String, String>,
    pub start_pins: Option<Vec<String>>,
    #[serde(default, deserialize_with = "supported_folders", skip_serializing_if = "Vec::is_empty")]
    pub start_folders: Vec<crate::start::StartFolder>,
    /// Persistent notification icon identities, in the order they were pinned.
    pub tray_pins: Vec<String>,
}

fn supported_folders<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<crate::start::StartFolder>, D::Error> {
    let value = toml::Value::deserialize(d)?;
    Ok(value.as_array().into_iter().flatten().filter_map(|v| v.clone().try_into().ok()).collect())
}

// Keep the supported islands in their original order when opening a profile
// from an edition with different built-in islands.
fn supported_bar_order<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Vec<Island>, D::Error> {
    Ok(Vec::<toml::Value>::deserialize(deserializer)?.into_iter().filter_map(|value| value.try_into().ok()).collect())
}

// Existing single-display callers edit the shared defaults.
impl std::ops::Deref for Bar {
    type Target = BarStyle;
    fn deref(&self) -> &BarStyle {
        &self.style
    }
}
impl std::ops::DerefMut for Bar {
    fn deref_mut(&mut self) -> &mut BarStyle {
        &mut self.style
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarSize {
    Span,
    Apps,
    Height,
    Icon,
    Quick,
}

impl BarSize {
    pub fn range(self) -> (f32, f32) {
        match self {
            Self::Span => (50., 100.),
            Self::Apps => (80., 160.),
            Self::Height => (34., 60.),
            Self::Icon => (16., 32.),
            Self::Quick => (368., 560.),
        }
    }

    pub fn slider_range(self, style: &BarStyle) -> (f32, f32) {
        let (min, max) = self.range();
        // Keep the requested height on disk if a larger icon raises the minimum temporarily.
        (if self == Self::Height { min.max(style.icon_size + 6.) } else { min }, max)
    }

    pub fn get(self, style: &BarStyle) -> f32 {
        match self {
            Self::Span => style.span,
            Self::Apps => style.app_width,
            Self::Height => style.height,
            Self::Icon => style.icon_size,
            Self::Quick => style.quick.width,
        }
    }

    pub fn set(self, style: &mut BarStyle, value: f32) {
        let (min, max) = self.range();
        let value = if value.is_finite() { value.clamp(min, max).round() } else { self.get(&BarStyle::default()) };
        match self {
            Self::Span => style.span = value,
            Self::Apps => style.app_width = value,
            Self::Height => style.height = value,
            Self::Icon => style.icon_size = value,
            Self::Quick => style.quick.width = value,
        }
    }
}

impl BarStyle {
    pub fn row_height(&self) -> f32 {
        self.height.max(BarSize::Height.slider_range(self).0)
    }

    fn repair(&mut self) {
        for (v, default) in [(&mut self.pill.x, 0.5), (&mut self.pill.y, 0.)] {
            *v = if v.is_finite() { v.clamp(0., 1.) } else { default };
        }
        for size in [BarSize::Span, BarSize::Apps, BarSize::Height, BarSize::Icon, BarSize::Quick] {
            size.set(self, size.get(self));
        }
        let mut order = Vec::new();
        for &tile in self.quick.order.iter().chain(QuickTile::ALL) {
            if !order.contains(&tile) {
                order.push(tile);
            }
        }
        self.quick.order = order;
        let mut seen = std::collections::HashSet::new();
        self.quick.mod_ids.retain(|id| crate::mods::valid_id(id) && seen.insert(id.clone()));
        for list in [&mut self.hidden_islands, &mut self.bare_islands] {
            list.retain(|i| !matches!(i, Island::Mod(_)));
        }
    }

    pub fn shows(&self, part: BarPart) -> bool {
        if self.icons_only {
            return matches!(part, BarPart::Pinned | BarPart::Running);
        }
        !self.hidden_parts.contains(&part)
    }

    pub fn visible(&self, i: Island, order: &[Island]) -> bool {
        if self.icons_only {
            return i == Island::Apps;
        }
        order.contains(&i) && !self.hidden_islands.contains(&i)
    }

    pub fn background(&self, i: Island) -> bool {
        self.shows(BarPart::Background) && !self.bare_islands.contains(&i)
    }

    pub fn shows_track(&self) -> bool {
        self.show_track && (self.track_title || self.track_cover || self.track_wave)
    }
}

impl Bar {
    pub fn for_display(&self, key: Option<&str>) -> &BarStyle {
        key.and_then(|k| self.displays.get(k)).unwrap_or(&self.style)
    }

    pub fn edit(&mut self, key: Option<&str>) -> &mut BarStyle {
        match key {
            Some(k) => self.displays.entry(k.to_owned()).or_insert_with(|| self.style.clone()),
            None => &mut self.style,
        }
    }

    pub fn shows_island(&self, i: Island) -> bool {
        self.style.visible(i, &self.order)
    }

    pub fn set_island(&mut self, i: Island, visible: bool) {
        self.set_island_for(None, i, visible);
    }

    pub fn set_island_for(&mut self, key: Option<&str>, i: Island, visible: bool) {
        if matches!(i, Island::Mod(_)) {
            return;
        }
        if visible && !self.order.contains(&i) {
            // Adding a slot for one screen must not make it appear on another.
            self.order.push(i);
            for style in std::iter::once(&mut self.style).chain(self.displays.values_mut()) {
                if !style.hidden_islands.contains(&i) {
                    style.hidden_islands.push(i);
                }
            }
        }
        let hidden = &mut self.edit(key).hidden_islands;
        hidden.retain(|v| *v != i);
        if !visible {
            hidden.push(i);
        }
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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Home {
    pub start_tab: HomeTab,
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
    pub palette_hotkey: bool,
    #[serde(deserialize_with = "shortcut")]
    pub palette_shortcut: PaletteShortcut,
    pub files: bool,
    pub recent: bool,
    /// Every app below the pins in Start; without it the search still finds them.
    pub all_apps: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Alerts {
    pub bluetooth_low: bool,
    #[serde(deserialize_with = "charge_threshold")]
    pub bluetooth_threshold: u8,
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
            resource_mode: ResourceMode::default(),
            name: String::new(),
            size: Size::Normal,
            replace_taskbar: true,
            win_key: true,
            alt_tab: true,
            media_keys: true,
            clips_key: true,
            clock: Clock::Auto,
            date_style: DateStyle::Weekday,
            space_keys: false,
            week_starts_monday: true,
            welcomed: false,
            setup_complete: false,
            drag_hover_windows: false,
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
            start_icon: StartIcon::Layers,
            refract_windows: false,
            share_glass: false,
            ultra_glass: false,
            rtx_glass: false,
            refraction: 0.65,
            liquid_preset: LiquidPreset::Layers,
            blur: 1.0,
            fringe: 1.0,
            stretch: 1.0,
            tint: 0.62,
            accent: String::new(),
            font: String::new(),
            animations: true,
            frame_rate: FrameRate::Full,
            style: MotionStyle::Springy,
            speed: MotionSpeed::Normal,
            marquee: true,
            album_colour: true,
        }
    }
}
impl Default for BarStyle {
    fn default() -> Self {
        Self {
            edge: Edge::Bottom,
            span: 100.,
            app_width: 100.,
            height: 40.,
            pill: PillLayout::default(),
            quick: QuickLayout::default(),
            icons_only: false,
            hidden_islands: vec![],
            bare_islands: vec![],
            hidden_parts: vec![],
            hidden_mods: vec![],
            bare_mods: vec![],
            icon_size: 26.0,
            magnify: true,
            labels: true,
            music_star: true,
            show_track: true,
            track_title: true,
            track_cover: true,
            track_wave: true,
            disk: DiskShows::Free,
        }
    }
}

impl Default for Bar {
    fn default() -> Self {
        use Island::*;
        Self {
            style: BarStyle::default(),
            displays: BTreeMap::new(),
            order: vec![Disk, Memory, Cpu, Apps, Ai, Pill, Status],
            all_screens: true,
            hidden_monitors: vec![],
            apps_on: AppsOn::Everywhere,
            floating_panels: false,
            hide: Hide::Never,
            reserve_space: true,
            middle_click_closes: false,
            pins: None,
            hidden_apps: vec![],
            icons: BTreeMap::new(),
            start_pins: None,
            start_folders: vec![],
            tray_pins: vec![],
        }
    }
}
impl Default for Home {
    fn default() -> Self {
        Self { start_tab: HomeTab::Todo, media: true, timer: true, stash: true, todo: true, notifications: true, calendar: true, focus_minutes: 25 }
    }
}
impl Home {
    pub fn first_tab(&self) -> Option<HomeTab> {
        std::iter::once(self.start_tab).chain(HomeTab::ALL.iter().copied()).find(|t| match t {
            HomeTab::Todo => self.todo,
            HomeTab::Notes => self.notifications,
            HomeTab::Stash => self.stash,
        })
    }
}
impl Default for WeatherCfg {
    fn default() -> Self {
        Self { town: None, units: Units::Celsius }
    }
}
impl Default for SearchCfg {
    fn default() -> Self {
        Self { engine: Engine::Google, palette_hotkey: false, palette_shortcut: Default::default(), files: true, recent: true, all_apps: true }
    }
}
fn charge_threshold<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u8, D::Error> {
    Ok(match toml::Value::deserialize(d)?.as_integer() {
        Some(10) => 10,
        Some(30) => 30,
        _ => 20,
    })
}
impl Default for Alerts {
    fn default() -> Self {
        Self { bluetooth_low: false, bluetooth_threshold: 20, do_not_disturb: false, in_pill: true, codes: true, seconds: 6, agents: Agents::Off, shots: true, muted: vec![] }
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
        let Ok(mut t) = text.parse::<toml::Table>() else { return Config::default() };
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
        // Repair nested layouts before section recovery can discard all displays.
        fn layouts(style: &mut toml::Table) {
            fn clean<T: serde::de::DeserializeOwned>(style: &mut toml::Table, key: &str) {
                let Some(value) = style.get_mut(key) else { return };
                if value.clone().try_into::<T>().is_ok() {
                    return;
                }
                let Some(fields) = value.as_table_mut() else {
                    style.remove(key);
                    return;
                };
                fields.retain(|name, v| {
                    let one = toml::Table::from_iter([(name.to_owned(), v.clone())]);
                    toml::Value::Table(one).try_into::<T>().is_ok()
                });
            }
            clean::<PillLayout>(style, "pill");
            clean::<QuickLayout>(style, "quick");
        }
        if let Some(bar) = t.get_mut("bar").and_then(toml::Value::as_table_mut) {
            layouts(bar);
            if let Some(displays) = bar.get_mut("displays").and_then(toml::Value::as_table_mut) {
                displays.iter_mut().filter_map(|(_, v)| v.as_table_mut()).for_each(layouts);
            }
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
            spaces: t.get("spaces").and_then(|v| v.clone().try_into().ok()).unwrap_or_default(),
            mods: section(&t, "mods"),
        };
        // Saved 1.6 layouts always include the tile in order, even when hidden.
        let migrate = |style: &mut BarStyle, raw: Option<&toml::Value>| {
            let known = raw.and_then(|v| v.get("quick")).and_then(|v| v.get("order")).and_then(|v| v.as_array()).is_some_and(|v| v.iter().any(|k| k.as_str() == Some("microphone")));
            if !known && !style.quick.hidden.contains(&QuickTile::Microphone) {
                style.quick.hidden.push(QuickTile::Microphone);
            }
        };
        let bar = t.get("bar");
        migrate(&mut c.bar.style, bar);
        for (id, style) in &mut c.bar.displays {
            migrate(style, bar.and_then(|v| v.get("displays")).and_then(|v| v.get(id)));
        }
        c.repair();
        c
    }
    pub fn repair(&mut self) {
        if let Some(pins) = &mut self.bar.start_pins {
            let b = crate::start::Board::new(pins, &self.bar.start_folders);
            (*pins, self.bar.start_folders) = (b.pins, b.folders);
        } else {
            self.bar.start_folders.clear();
        }
        self.spaces.retain_mut(|space| {
            space.name = space.name.trim().chars().take(64).collect();
            space.windows.retain(|w| !w.app.trim().is_empty());
            space.windows.truncate(64);
            space.windows.iter_mut().for_each(|w| w.repair());
            !space.name.is_empty() && !space.windows.is_empty()
        });
        self.spaces.truncate(9);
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
        for value in [&mut self.look.blur, &mut self.look.fringe, &mut self.look.stretch] {
            *value = if value.is_finite() { value.clamp(0., 2.) } else { 1. };
        }
        if self.look.glass != Glass::Liquid {
            self.look.refract_windows = false;
        }
        self.bar.style.repair();
        self.bar.displays.values_mut().for_each(BarStyle::repair);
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

    /// First launch only. Older TOML files, including partial ones, keep their original defaults.
    pub fn load_desktop(path: &Path) -> Config {
        let mut cfg = Self::load(path);
        if matches!(path.try_exists(), Ok(false)) {
            cfg.general.resource_mode = ResourceMode::Balanced;
            cfg.look.start_icon = StartIcon::Prism;
            cfg.general.startup_sound = false;
            cfg.general.drag_hover_windows = true;
            cfg.bar.hidden_islands = vec![Island::Disk, Island::Memory, Island::Cpu, Island::Ai];
        }
        cfg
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
        stock.bar.style.repair();
        stock.bar.displays.values_mut().for_each(BarStyle::repair);
        let text = toml::to_string_pretty(&stock).map_err(std::io::Error::other)?;
        crate::store::write_atomic(path, text.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn v13_editor_order() {
        use QuickTile::*;
        let mut c = Config::parse("[bar.displays.tv.quick]\norder=['quiet','focus','snip','theme','theme']\nmod_ids=['focus','missing','focus','Bad!']\nwide=['theme','theme','unknown']");
        let q = &mut c.bar.edit(Some("tv")).quick;
        q.set_visible(QuickItem::Action(Focus), false);
        q.insert_action(Theme, Quiet);
        q.set_visible(QuickItem::Action(Focus), true);
        assert_eq!(&q.order[..4], &[Theme, Focus, Quiet, Snip]);
        assert_eq!(q.mod_ids, ["focus", "missing"]);
        assert_eq!(q.wide, [Theme]);
        q.layout = QuickStyle::Glass;
        assert_eq!(q.first_count(), 3);
        q.reset_controls();
        assert_eq!(q.first_count(), 3);
        let mut saved = Config::parse(&toml::to_string(&c).unwrap());
        assert_eq!(saved, c);
        saved.bar.displays.remove("tv");
        assert_eq!(saved.bar.for_display(Some("tv")).quick, QuickLayout { hidden: vec![Microphone], ..Default::default() });
    }

    #[test]
    fn v13_profile_legacy() {
        let c = Config::parse(LEGACY);
        let fresh = Config::load_desktop(&std::env::temp_dir().join(format!("missing-13-{}", std::process::id())));
        assert_eq!(fresh.general.resource_mode, ResourceMode::Balanced);
        assert_eq!(c.general.resource_mode, ResourceMode::Quality);
        for cfg in [fresh, c] {
            assert_eq!(cfg.bar.pill, PillLayout::default());
            assert_eq!(cfg.bar.quick.layout, QuickStyle::Classic);
        }
    }

    const LEGACY: &str = r#"
[bar]
order=['apps','pill','status']
hidden_monitors=['second']
[bar.quick]
hidden=['focus']
[bar.displays.first]
height=52.0
[bar.displays.second]
edge='top'
[bar.displays.second.quick]
width=498.0
[mods.focus]
enabled=true
grant="saved"
"#;

    #[test]
    fn v13_profile_bad_nested_value() {
        for value in ["'unknown'", "42", "false"] {
            let c = Config::parse(&LEGACY.replace("width=498.0", &format!("width=498.0\nlayout={value}\n[bar.displays.second.pill]\nplacement=12\nvisibility='edge'\nx='oops'\ny=inf")));
            let second = &c.bar.displays["second"];
            assert_eq!(second.quick.width, 498.);
            assert_eq!(second.quick.layout, QuickStyle::Classic);
            assert_eq!(second.edge, Edge::Top);
            assert_eq!(second.pill, PillLayout { visibility: PillVisibility::Edge, ..Default::default() });
            assert_eq!(c.bar.displays["first"].height, 52.);
        }
        let cfg = Config::parse("[bar.pill]\nx=nan\ny=2.0");
        assert_eq!((cfg.bar.pill.x, cfg.bar.pill.y), (0.5, 1.));
    }

    #[test]
    fn v13_profile_roundtrip() {
        let mut c = Config::parse(LEGACY);
        assert_eq!(c.bar.order, [Island::Apps, Island::Pill, Island::Status]);
        assert_eq!(c.bar.quick.hidden, [QuickTile::Focus, QuickTile::Microphone]);
        assert_eq!(c.mods["focus"].grant, "saved");
        assert_eq!(c.bar.hidden_monitors, ["second"]);
        let file = std::env::temp_dir().join(format!("layers-13-{}.toml", std::process::id()));
        for upgraded in [false, true] {
            if upgraded {
                let b = c.bar.edit(Some("first"));
                b.pill = PillLayout { placement: PillPlacement::Floating, visibility: PillVisibility::Events, x: 0.2, y: 0.8 };
                b.quick.layout = QuickStyle::Glass;
            }
            c.save(&file).unwrap();
            assert_eq!(Config::load_desktop(&file), c);
        }
        std::fs::remove_file(file).unwrap();
    }
    #[test]
    fn today_prefers_tasks_and_respects_the_saved_visible_tab() {
        let mut home = toml::from_str::<Home>("calendar = true").unwrap();
        assert_eq!(home.first_tab(), Some(HomeTab::Todo));
        home.start_tab = HomeTab::Stash;
        home.stash = false;
        assert_eq!(home.first_tab(), Some(HomeTab::Todo));
        home.todo = false;
        assert_eq!(home.first_tab(), Some(HomeTab::Notes));
        home.notifications = false;
        assert_eq!(home.first_tab(), None);
        home.stash = true;
        let loaded: Home = toml::from_str(&toml::to_string(&home).unwrap()).unwrap();
        assert_eq!(loaded.first_tab(), Some(HomeTab::Stash));
    }

    #[test]
    fn saved_workspaces_round_trip_with_other_settings() {
        use crate::spaces::{Space, Stand};
        let area = crate::rect(-1280., 40., 1280., 720.);
        let mut cfg = Config::default();
        cfg.general.space_keys = true;
        cfg.spaces.push(Space { name: "Editing".into(), windows: vec![Stand::from_window(r"C:\Tools\editor.exe".into(), "left".into(), area, area, true)] });
        let loaded = Config::parse(&toml::to_string_pretty(&cfg).unwrap());
        assert_eq!(loaded.spaces, cfg.spaces);
        assert!(loaded.general.space_keys);
        assert!(Config::parse("[general]\nname='Sam'").spaces.is_empty());
    }

    #[test]
    fn custom_bar_hiding_preserves_positions_pins_and_saved_detail_choices() {
        let mut cfg = Config::parse("[bar]\norder=['cpu','apps','pill','status']\npins=['one']\nhidden_parts=['date','start']\nbare_islands=['cpu']\nhidden_mods=['focus']");
        for i in [Island::Apps, Island::Pill, Island::Status] {
            cfg.bar.set_island(i, false);
        }
        let before = cfg.bar.clone();
        cfg.bar.icons_only = true;
        let mut restored = Config::parse(&toml::to_string(&cfg).unwrap()).bar;
        assert!(restored.shows_island(Island::Apps));
        assert!(!restored.background(Island::Apps) && !restored.shows(BarPart::Start) && !restored.shows(BarPart::Indicators));
        restored.icons_only = false;
        assert_eq!(restored, before);
        assert!(!restored.shows(BarPart::Date) && !restored.background(Island::Cpu));
        for i in [Island::Apps, Island::Pill, Island::Status] {
            assert!(!restored.shows_island(i));
            restored.set_island(i, true);
        }
        assert_eq!(restored.order, [Island::Cpu, Island::Apps, Island::Pill, Island::Status]);
        assert_eq!(restored.hidden_mods, ["focus"]);
    }

    #[test]
    fn display_styles_fall_back_to_shared_and_survive_disconnect_and_reload() {
        let path = std::env::temp_dir().join(format!("layers-display-style-{}.toml", std::process::id()));
        let mut cfg = Config::parse("[bar]\nicon_size=28.0\norder=['cpu','apps','status','pill']\nhidden_parts=['date']\nhidden_monitors=['offline']");
        let key = r"\\?\DISPLAY#second#{1234}";
        assert_eq!(cfg.bar.for_display(Some(key)), &cfg.bar.style);
        assert!(cfg.bar.displays.is_empty());
        let custom = cfg.bar.edit(Some(key));
        assert_eq!(custom.icon_size, 28.);
        assert!(!custom.shows(BarPart::Date));
        custom.span = 80.;
        custom.app_width = 140.;
        custom.edge = Edge::Top;
        custom.quick.width = 500.;
        custom.quick.hidden.push(QuickTile::Theme);
        custom.quick.order.swap(0, 5);
        cfg.bar.set_island_for(Some(key), Island::Cpu, false);
        cfg.bar.set_island_for(Some(key), Island::Memory, true);
        cfg.bar.icon_size = 22.;
        cfg.bar.toggle_screen(&["primary".into(), "spare".into()], 1);
        cfg.save(&path).unwrap();
        let mut saved = Config::load(&path);
        std::fs::remove_file(path).unwrap();
        assert_eq!(saved, cfg);
        let style = saved.bar.for_display(Some(key));
        assert!(style.visible(Island::Memory, &saved.bar.order));
        assert!(!style.visible(Island::Cpu, &saved.bar.order));
        assert_eq!(style.quick.tiles().next(), Some(QuickTile::Night));
        assert_eq!(style.icon_size, 28.);
        assert!(saved.bar.shows_island(Island::Cpu));
        assert!(!saved.bar.shows_island(Island::Memory));
        saved.bar.displays.remove(key);
        assert_eq!(saved.bar.for_display(Some(key)).icon_size, 22.);
        assert_eq!(saved.bar.for_display(Some(key)).quick, QuickLayout { hidden: vec![QuickTile::Microphone], ..Default::default() });
    }

    #[test]
    fn quick_visibility_keeps_the_saved_slots_and_only_edits_the_selected_display() {
        let mut cfg = Config::default();
        let q = &mut cfg.bar.edit(Some("second")).quick;
        for item in QuickItem::CONTROLS.into_iter().chain(QuickTile::ALL.iter().copied().map(QuickItem::Action)) {
            assert!(q.shows(item));
            q.set_visible(item, false);
            q.set_visible(item, false);
            assert!(!q.shows(item));
        }
        assert_eq!(q.hidden, QuickTile::ALL);
        assert_eq!(q.tiles().count(), 0);
        let mut cfg = Config::parse(&toml::to_string(&cfg).unwrap());
        assert_eq!(cfg.bar.quick, QuickLayout::default());
        let q = &mut cfg.bar.edit(Some("second")).quick;
        assert!(QuickItem::CONTROLS.iter().all(|i| !q.shows(*i)));
        for tile in [QuickTile::Quiet, QuickTile::Snip] {
            q.set_visible(QuickItem::Action(tile), true);
        }
        q.move_action(QuickTile::Quiet, true);
        q.move_action(QuickTile::Quiet, true);
        q.move_action(QuickTile::Focus, false);
        assert_eq!(q.tiles().collect::<Vec<_>>(), [QuickTile::Snip, QuickTile::Quiet]);
        q.set_visible(QuickItem::Action(QuickTile::Focus), true);
        assert_eq!(q.tiles().collect::<Vec<_>>(), [QuickTile::Snip, QuickTile::Focus, QuickTile::Quiet]);
    }

    #[test]
    fn repair_bar_dimensions_and_keep_each_quick_action_once() {
        let cfg = Config::parse(
            "[bar]\nspan=-3.0\napp_width=1000.0\nheight=nan\n[bar.quick]\nwidth=1.0\norder=['theme','theme','focus']\nhidden=['focus']\n[bar.displays.second]\nheight=82.0\nicon_size=inf",
        );
        assert_eq!((cfg.bar.span, cfg.bar.app_width, cfg.bar.height), (50., 160., 40.));
        assert_eq!(cfg.bar.quick.width, 368.);
        assert_eq!(cfg.bar.quick.order.len(), QuickTile::ALL.len());
        assert_eq!(cfg.bar.quick.tiles().take(2).collect::<Vec<_>>(), [QuickTile::Theme, QuickTile::Quiet]);
        let second = cfg.bar.for_display(Some("second"));
        assert_eq!((second.height, second.icon_size), (60., 26.));
    }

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
    fn animation_options_survive_an_upgrade_and_reload() {
        let legacy = Config::parse("[look]\nspeed='snappy'\nglass='liquid'");
        for rate in ["full", "half", "quarter", "fixed60"] {
            let cfg = Config::parse(&format!("[look]\nspeed='snappy'\nglass='liquid'\nanimations=false\nframe_rate='{rate}'"));
            assert_ne!(cfg.look, legacy.look, "animation preferences were ignored");
            let encoded = toml::to_string_pretty(&cfg).unwrap();
            let saved = Config::parse(&encoded);
            assert_eq!(cfg, saved);
            assert_eq!(saved.look.speed, MotionSpeed::Snappy);
            assert_eq!(saved.look.glass, Glass::Liquid);
            assert!(encoded.contains(&format!("frame_rate = \"{rate}\"")) && encoded.contains("animations = false"));
        }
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
    fn liquid_preset_keeps_old_profiles_and_limits_optical_controls() {
        let old = Config::parse("[look]\nglass='liquid'\nrefraction=0.73");
        assert_eq!(old.look.liquid_preset, LiquidPreset::Layers);
        assert_eq!((old.look.blur, old.look.fringe, old.look.stretch), (1., 1., 1.));
        let cfg = Config::parse("[look]\nliquid_preset='smooth'\nblur=nan\nfringe=-1\nstretch=3");
        assert_eq!(cfg.look.liquid_preset, LiquidPreset::Smooth);
        assert_eq!((cfg.look.blur, cfg.look.fringe, cfg.look.stretch), (1., 0., 2.));
        assert_eq!(Config::parse(&toml::to_string(&cfg).unwrap()).look, cfg.look);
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
    fn resource_mode_is_saved_without_replacing_custom_settings() {
        let fresh = Config::load_desktop(&std::env::temp_dir().join(format!("new-resource-profile-{}.toml", std::process::id())));
        let saved = |cfg: &Config| toml::Value::try_from(cfg).unwrap();
        assert_eq!(saved(&fresh)["general"]["resource_mode"].as_str(), Some("balanced"));
        let old = Config::parse("[general]\nname='Lena'\n[look]\nframe_rate='half'");
        assert_eq!(saved(&old)["general"]["resource_mode"].as_str(), Some("quality"));
        for mode in ["performance", "balanced", "quality", "unknown"] {
            let cfg = Config::parse(&format!("[general]\nname='Lena'\nresource_mode='{mode}'\n[look]\nframe_rate='half'"));
            let back = Config::parse(&toml::to_string(&cfg).unwrap());
            assert_eq!(back.look, old.look);
            assert_eq!(back.general.name, "Lena");
            assert_eq!(saved(&back)["general"]["resource_mode"].as_str(), Some(if mode == "unknown" { "quality" } else { mode }));
        }
    }

    #[test]
    fn first_launch_hides_stats_without_changing_existing_profiles() {
        let path = std::env::temp_dir().join(format!("layers-startup-{}-{}.toml", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        let mut cfg = Config::load_desktop(&path);
        assert!(!cfg.general.startup_sound);
        for id in [Island::Disk, Island::Cpu, Island::Memory, Island::Ai] {
            assert!(!cfg.bar.visible(id, &cfg.bar.order));
        }
        cfg.bar.set_island_for(None, Island::Cpu, true);
        cfg.save(&path).unwrap();
        assert_eq!(Config::load_desktop(&path), cfg);
        std::fs::write(&path, "[bar]\nspan = 83").unwrap();
        let old = Config::load_desktop(&path);
        assert!(old.general.startup_sound);
        assert!(old.bar.hidden_islands.is_empty());
        assert_eq!(old.bar.span, 83.);
        std::fs::remove_file(path).unwrap();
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
    fn ultra_migrates_independently_of_the_other_optics() {
        for (setting, expected) in [("", false), ("ultra_glass = true", true), ("ultra_glass = 'invalid'", false), ("ultra_glass = 1", false)] {
            let cfg = Config::parse(&format!("[look]\nblur = 0.75\nrefract_windows = true\nliquid_preset = 'smooth'\n{setting}"));
            assert_eq!(cfg.look.ultra_glass, expected);
            assert_eq!(cfg.look.blur, 0.75);
            assert!(cfg.look.refract_windows);
            assert_eq!(cfg.look.liquid_preset, LiquidPreset::Smooth);
            assert_eq!(Config::parse(&toml::to_string(&cfg).unwrap()), cfg);
        }
    }

    #[test]
    fn rtx_is_opt_in_and_preserves_capture_and_ultra() {
        for (setting, expected) in [("", false), ("rtx_glass = true", true), ("rtx_glass = 'invalid'", false)] {
            let cfg = Config::parse(&format!("[look]\nultra_glass = true\nshare_glass = true\n{setting}"));
            assert_eq!(cfg.look.rtx_glass, expected);
            assert!(cfg.look.ultra_glass && cfg.look.share_glass && !cfg.look.refract_windows);
            assert_eq!(Config::parse(&toml::to_string(&cfg).unwrap()), cfg);
        }
    }

    #[test]
    fn values_are_clamped() {
        let c = Config::parse("[look]\ntint = 9.0\naccent = \"red\"\n[alerts]\nseconds = 0\n");
        assert_eq!((c.look.tint, c.look.accent.as_str(), c.alerts.seconds), (0.95, "", 2));
        assert_eq!(Config::parse("[look]\naccent = \"windows\"\n").look.accent, "windows");
    }
}

#[test]
fn palette_ui_hotkey_opt_in() {
    let old: Config = toml::from_str("[search]\nfiles = false").unwrap();
    let on: Config = toml::from_str("[search]\npalette_hotkey = true").unwrap();
    assert!(!old.search.files);
    assert!(on.search.palette_hotkey && !old.search.palette_hotkey && !Config::default().search.palette_hotkey);
}

#[test]
fn start_folder_round_trip_and_bad_entry() {
    let mut cfg = Config::parse(
        r#"[bar]
pins=["B","A"]
start_pins=["A","B","C","D","unknown","C"]
start_folders=[{id="x",name="Работа",members=["A","C"]},{id=3},{id="y",name="Tools",members=["A","B","D"]}]
"#,
    );
    assert_eq!(cfg.bar.start_pins.as_ref().unwrap(), &["A", "C", "B", "D", "unknown"]);
    let text = toml::to_string(&cfg).unwrap();
    cfg = Config::parse(&text);
    assert!(text.contains("Работа") && text.contains("Tools"));
    assert_eq!(cfg.bar.pins.unwrap(), ["B", "A"]);
}

#[test]
fn drag_hover_profile_defaults() {
    let p = std::env::temp_dir().join(format!("missing-drag-{}.toml", std::process::id()));
    assert!(Config::load_desktop(&p).general.drag_hover_windows);
    assert!(!Config::parse("[general]\nstartup_sound=false").general.drag_hover_windows);
}

#[test]
fn palette_shortcut_old_and_invalid() {
    for value in ["", "palette_shortcut = 'unknown'", "palette_shortcut = 123"] {
        let cfg: Config = toml::from_str(&format!("[search]\npalette_hotkey = true\nfiles = false\n{value}")).unwrap();
        assert_eq!(cfg.search.palette_shortcut, PaletteShortcut::AltSpace);
        assert!(cfg.search.palette_hotkey && !cfg.search.files);
    }
    let cfg: Config = toml::from_str("[search]\npalette_shortcut = 'ctrl-shift-space'").unwrap();
    assert_eq!(cfg.search.palette_shortcut, PaletteShortcut::CtrlShiftSpace);
    assert!(!cfg.search.palette_hotkey);
}

#[test]
fn mic_control_migration() {
    use QuickTile::*;
    let mut cfg =
        Config::parse("[bar.quick]\norder=['focus','snip']\nwide=['focus']\nmod_ids=['focus']\n[bar.displays.tv.quick]\nhidden=['quiet','focus','snip','theme','picker','night','cast','access']\n");
    assert!(cfg.bar.quick.hidden.contains(&Microphone));
    assert_eq!(cfg.bar.quick.wide, [Focus]);
    assert_eq!(cfg.bar.quick.mod_ids, ["focus"]);
    assert_eq!(cfg.bar.displays["tv"].quick.tiles().count(), 0);
    cfg.bar.quick.set_visible(QuickItem::Action(Microphone), true);
    assert_eq!(Config::parse(&toml::to_string(&cfg).unwrap()), cfg);
    let new = Config::load_desktop(&std::env::temp_dir().join(format!("new-16-{}", std::process::id())));
    assert_eq!(new.bar.quick.tiles().last(), Some(Microphone));
}
