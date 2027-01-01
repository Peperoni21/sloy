//! The bar: the islands and the pill at rest.
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_compose::Align;
use smooth_core::agents::Phase;
use smooth_core::color::{Color, Palette};
use smooth_core::config::{Ai, BarPart as Part, BarStyle, Count, Detail, DiskShows, Island};
use smooth_core::date::{countdown, minutes, span, Date};
use smooth_core::feeds::Sky;
use smooth_core::i18n::{plural, tr, weekday_short};
use smooth_core::{rect, Rect};

pub const H: f32 = 40.0;
pub const PILL_H: f32 = 46.0;
pub const SLOT: f32 = 42.0;

pub fn slot(style: &BarStyle) -> f32 {
    (SLOT * style.app_width / 100.).round()
}

/// The sprite of the mark, among those of the apps.
const START: &str = "start:";
/// The picture of a screenshot in the pill.
const SHOT_H: f32 = 34.0;
const SHOT_GAP: f32 = 6.0;
pub const SHOT_ROUND: f32 = 10.0;
pub const CODE_SIZE: (f32, f32) = (400.0, 196.0);

/// Lays things out from left to right. Without a painter it only measures.
struct Flow<'u, 'a, 'p> {
    ui: Option<&'u mut Ui<'a, 'p>>,
    sh: &'u Shared,
    c: Palette,
    x: f32,
    h: f32,
}
impl<'a, 'p> Flow<'_, 'a, 'p> {
    fn add(&mut self, w: f32, f: impl FnOnce(&mut Ui<'a, 'p>, Rect)) {
        let r = rect(self.x, 0.0, w, self.h);
        if let Some(ui) = &mut self.ui {
            f(ui, r);
        }
        self.x += w;
    }
    fn gap(&mut self, w: f32) {
        self.x += w;
    }
    fn between(&mut self, start: f32, w: f32) {
        if self.x > start {
            self.gap(w);
        }
    }
    fn text(&mut self, s: &str, size: f32, weight: u16, col: Color) {
        self.sized(s, s, size, weight, col);
    }
    /// Text in the space `like` would take, so that the island does not twitch with every digit.
    fn sized(&mut self, s: &str, like: &str, size: f32, weight: u16, col: Color) {
        let width = self.sh.measure(s, size, weight, None).0;
        let w = if like == s { width } else { width.max(self.sh.measure(like, size, weight, None).0) }.ceil() + 1.;
        self.add(w, |ui, r| ui.text(s, r, size, weight, col));
    }
    fn icon(&mut self, glyph: char, size: f32, col: Color) {
        self.add(size + 2.0, |ui, r| ui.p.icon(glyph, r, size, col));
    }
}

pub fn size(st: &State, sh: &Shared, ctx: Ctx, i: Island) -> (f32, f32) {
    let h = if i == Island::Pill { pill_height(st, ctx.monitor) } else { st.bar_on(ctx.monitor).row_height() };
    let mut f = Flow { ui: None, sh, c: st.pal, x: 0.0, h };
    island(&mut f, st, ctx, i);
    (f.x.ceil(), h)
}
pub(crate) fn pill_height(st: &State, monitor: isize) -> f32 {
    let h = crate::layout::resting_pill_height(st, monitor);
    if st.pill(monitor) == Pill::Toast {
        h.max(62.)
    } else {
        h
    }
}
pub fn draw(ui: &mut Ui, i: Island) {
    let (st, ctx, c, h) = (ui.st, ui.ctx, ui.c, ui.p.area().h);
    let sh = ui.p.shared();
    if let Some(whole) = whole(st, ctx, i) {
        let a = ui.p.area();
        let s = ui.spot(a, &whole.0, a.h / 2.0, whole.1);
        s.alt = Act::Open(What::Menu(Menu::Bar));
        s.detail = detail(st, ctx, i);
        s.take = st.shot.map(|s| s.id).filter(|_| i == Island::Pill && st.pill(ctx.monitor) == Pill::Shot);
        // Without words on it, it says them when pointed at.
        s.tip = if matches!(s.act, Act::Toggle(What::Home(_))) { Some(tr("Open Today").into()) } else { (i == Island::Ai && st.cfg.ai.detail == Detail::Rings).then(|| s.detail.clone()) };
    }
    island(&mut Flow { ui: Some(ui), sh, c, x: 0.0, h }, st, ctx, i);
    if !st.bar_background(ctx.monitor, i) {
        for spot in &mut ui.out.spots {
            spot.glow = None;
        }
    }
}

/// What an island says, in words.
fn detail(st: &State, ctx: Ctx, i: Island) -> String {
    let s = &st.stats;
    match i {
        Island::Memory if s.mem_total > 0 => format!("{}, {}", percent(s.mem_used as f32 / s.mem_total as f32), bytes(s.mem_used)),
        Island::Cpu => percent(s.cpu),
        Island::Disk => s.disks.first().map_or(String::new(), |d| match st.bar_on(ctx.monitor).disk {
            DiskShows::Free => format!("{}: {} {}", d.letter, bytes(d.free), tr("free")),
            DiskShows::Activity => format!("{}: {} {}", d.letter, percent(d.busy), tr("active")),
        }),
        Island::Network => format!("{} {}, {} {}", tr("Download"), speed(s.down), tr("Upload"), speed(s.up)),
        Island::Ai => {
            let all: Vec<_> = on_bar(st).map(|(p, w)| format!("{} {}", p.name, percent(st.cfg.ai.shown(w.used / 100.0)))).collect();
            let what = if st.cfg.ai.count == Count::Left && !all.is_empty() { format!("{} ", tr("Left:")) } else { String::new() };
            what + &all.join(", ")
        }
        Island::ScreenTime => span(st.screen.total(Date::of(st.now))),
        _ => String::new(),
    }
}

/// Islands that are one big button: what they are called and what they open.
fn whole(st: &State, ctx: Ctx, i: Island) -> Option<(String, Act)> {
    let w = |s: &'static str| Some((tr(s).to_string(), Act::Toggle(What::Widget(i))));
    match i {
        Island::Pill => Some(match st.pill(ctx.monitor) {
            Pill::DeviceLow => {
                let d = st.device_low.as_ref()?;
                (format!("{} · {}", d.name, d.value()), Act::Charge(Some(DeviceRow::Container(d.key))))
            }
            Pill::Toast => {
                let t = st.toast.as_ref()?;
                (
                    format!("{}: {}. {}", t.note.app, t.note.title, t.note.body),
                    match &t.to {
                        To::Sender => Act::NoteOpen(t.note.id),
                        To::Thread(id) => Act::Agent(id.clone()),
                        To::Update => Act::Open(What::Update),
                    },
                )
            }
            Pill::Agents => match st.busy_agents()[..] {
                [a] => (format!("{}: {}", a.title, doing(a.phase)), Act::Agent(a.id.clone())),
                _ => ("T3 Code".into(), st.t3().map_or(Act::Toggle(What::Home(i)), |a| Act::App(a.id.clone()))),
            },
            Pill::Shot => (tr("Screenshot").into(), Act::Open(What::Shot)),
            Pill::Code => (format!("{}: {}", tr("Copy"), st.code.as_ref()?.digits), Act::CopyCode),
            Pill::Media if st.bar_on(ctx.monitor).show_track && st.bar_on(ctx.monitor).track_title => (st.track.as_ref().map(|t| format!("{} – {}", t.title, t.artist))?, Act::Toggle(What::Home(i))),
            _ => (tr("Today").to_string(), Act::Toggle(What::Home(i))),
        }),
        Island::Memory => w("Memory"),
        Island::Cpu => w("Processor"),
        Island::Disk => w("Disks"),
        Island::Network => w("Network"),
        Island::Ai => w("AI limits"),
        Island::Github => w("GitHub"),
        Island::ScreenTime => w("Screen time"),
        Island::Wallpaper => w("Wallpaper"),
        Island::Mod(id) => Some((st.mods.get(id)?.package.spec.name.clone(), Act::Mod(crate::mods::Action::Click(id)))),
        Island::Status | Island::Apps | Island::Tray => None,
    }
}

/// The AI accounts on the bar, each with the limit that stands for it.
fn on_bar(st: &State) -> impl Iterator<Item = (&smooth_core::usage::Plan, smooth_core::usage::Window)> {
    let seats = smooth_core::usage::seats(&st.cfg.ai, &st.accounts);
    st.accounts.iter().zip(seats).filter(|x| x.1 == smooth_core::config::Seat::Bar).filter_map(|(p, _)| Some((p, p.main(st.cfg.ai.number, utc(st))?)))
}

pub fn percent(v: f32) -> String {
    format!("{}%", (v.clamp(0.0, 1.0) * 100.0).round() as u32)
}
pub fn load_color(c: &Palette, v: f32) -> Color {
    if v > 0.92 {
        c.bad
    } else if v > 0.8 {
        c.warn
    } else {
        c.accent
    }
}
/// The empty part next to it. That is all there is to see of a limit with nothing left, so it has to say so.
pub fn load_track(c: &Palette, v: f32) -> Color {
    if v > 0.8 {
        load_color(c, v).alpha(0.3)
    } else {
        c.track
    }
}
/// How far a limit is used, in words.
pub fn limit(ai: &Ai, used: f32) -> String {
    let p = percent(ai.shown(used / 100.0));
    match ai.count {
        Count::Left => tr("{} left").replace("{}", &p),
        Count::Used => p,
    }
}
pub fn speed(v: f64) -> String {
    format!("{}{}", bytes(v as u64), tr("/s"))
}

fn gauge(f: &mut Flow, v: f32, glyph: char) {
    let c = f.c;
    f.add(24.0, |ui, r| {
        ui.p.ring(r.cx(), r.cy(), 11.0, 2.4, v, load_color(&c, v), c.track);
        ui.p.icon(glyph, r, 10.0, c.dim);
    });
}

pub fn sky_glyph(s: Sky, day: bool) -> &'static str {
    match s {
        Sky::Clear if day => "☀️",
        Sky::Clear => "🌙",
        Sky::Partly if day => "⛅",
        Sky::Partly | Sky::Cloudy => "☁️",
        Sky::Fog => "🌫️",
        Sky::Rain => "🌧️",
        Sky::Snow => "🌨️",
        Sky::Storm => "⛈️",
    }
}
pub fn degrees(st: &State, t: f32) -> String {
    let t = if st.cfg.weather.units == smooth_core::config::Units::Fahrenheit { t * 1.8 + 32.0 } else { t };
    format!("{}°", t.round() as i32)
}
pub fn net_glyph(st: &State) -> char {
    let n = &st.net;
    if n.name.is_empty() {
        g::OFFLINE
    } else if n.wireless {
        g::WIFI[n.bars.min(4) as usize]
    } else {
        g::ETHERNET
    }
}
pub fn volume_glyph(st: &State) -> char {
    level_glyph(st.sound.volume, st.sound.muted)
}
pub fn level_glyph(volume: f32, muted: bool) -> char {
    match (volume * 100.0) as u32 {
        _ if muted => g::MUTE,
        0 => g::VOLUME[0],
        1..=33 => g::VOLUME[1],
        34..=66 => g::VOLUME[2],
        _ => g::VOLUME[3],
    }
}
pub fn battery_glyph(b: &smooth_platform::power::Battery) -> char {
    let i = (b.percent as usize + 5) / 10;
    if b.plugged {
        g::CHARGING[i.min(10)]
    } else {
        g::BATTERY[i.min(10)]
    }
}

fn pinned_tray(st: &State) -> impl Iterator<Item = usize> + '_ {
    st.cfg.bar.tray_pins.iter().filter_map(|key| st.tray.iter().position(|t| t.available() && t.pin_key == *key))
}

fn tray(f: &mut Flow, st: &State, ctx: Ctx) {
    let pins: Vec<_> = pinned_tray(st).collect();
    if pins.is_empty() {
        return;
    }
    let slots = ((ctx.w * 0.18 / 32.0) as usize).max(2);
    let visible = if pins.len() > slots { slots - 1 } else { pins.len() };
    f.gap(5.0);
    for &i in &pins[..visible] {
        f.add(32.0, |ui, r| super::quick::tray_icon(ui, i, r.center(32.0, 32.0)));
    }
    if visible < pins.len() {
        f.add(36.0, |ui, r| {
            let q = r.center(36.0, 32.0);
            ui.center(&format!("+{}", pins.len() - visible), q, 12.0, 600, ui.c.dim);
            ui.spot(q, tr("In the background"), 11.0, Act::Open(What::Quick(Quick::Main)));
        });
    }
    f.gap(5.0);
}

// Share the gap between neighbouring icons. On a compact bar every pixel
// belongs to a single target, even when some status icons are hidden.
fn quick_icons(f: &mut Flow, st: &State, bar: &BarStyle) {
    let c = f.c;
    let mic = bar.shows(Part::Microphone) && !st.in_use.microphone.is_empty();
    let camera = bar.shows(Part::Camera) && !st.in_use.camera.is_empty();
    let network = bar.shows(Part::Network);
    let volume = bar.shows(Part::Volume);
    let battery = st.battery.as_ref().filter(|_| bar.shows(Part::Battery) || bar.shows(Part::Charge));
    let mut before = 9.;
    let mut part = |target, after: f32, draw: &mut dyn FnMut(&mut Flow)| {
        let start = f.x;
        f.gap(before);
        draw(f);
        f.gap(after);
        before = after;
        let Some(ui) = &mut f.ui else { return };
        let (label, detail, hint, alt) = match target {
            Quick::Sound => {
                let level = if st.sound.muted { tr("Muted").into() } else { percent(st.sound.volume) };
                (tr("Volume"), level, tr("Right-click for the mixer and output devices"), Act::Open(What::Quick(target)))
            }
            Quick::Connections => {
                let name = if st.net.name.is_empty() { tr("Not connected") } else { &st.net.name };
                (tr("Network"), name.to_string(), tr("Right-click for Internet and Bluetooth"), Act::Open(What::Quick(target)))
            }
            _ => (tr("Quick settings"), String::new(), "", Act::Open(What::Menu(Menu::Bar))),
        };
        let r = rect(start, 4., f.x - start, f.h - 8.);
        let spot = ui.spot(r, label, 12., Act::Toggle(What::Quick(Quick::Main)));
        spot.alt = alt;
        spot.tip = Some(if hint.is_empty() { label.into() } else { format!("{detail} · {hint}") });
        spot.detail = detail;
        if target == Quick::Main && (mic || camera) {
            let mut labels = Vec::new();
            if mic {
                labels.push(format!("{} · {}", tr("Microphone"), st.in_use.microphone.iter().map(|a| st.app_name(a)).collect::<Vec<_>>().join(", ")));
                if st.mic.pending.is_none() && matches!(st.mic.state, smooth_core::microphone::MicState::Ready { muted: true, .. }) {
                    labels.push(tr("Communications microphone muted").into());
                }
                spot.alt = Act::Url("ms-settings:privacy-microphone".into());
            }
            if camera {
                labels.push(tr("Camera").into());
            }
            spot.detail = labels.join(" · ");
            spot.tip = Some(spot.detail.clone());
        }
    };
    let power_gap = if battery.is_some() { 6. } else { 9. };
    let audio_gap = if volume { 4. } else { power_gap };
    if mic || camera {
        part(Quick::Main, if network { 3.5 } else { audio_gap }, &mut |f| {
            if mic {
                f.icon(g::MIC, 13., c.warn);
            }
            if mic && camera {
                f.gap(7.);
            }
            if camera {
                f.icon(g::CAMERA, 13., c.good);
            }
        });
    }
    if network {
        part(Quick::Connections, audio_gap, &mut |f| f.icon(net_glyph(st), 15., if st.net.online { c.text } else { c.dim }));
    }
    if volume {
        part(Quick::Sound, power_gap, &mut |f| f.icon(volume_glyph(st), 15., if st.sound.muted { c.dim } else { c.text }));
    }
    if let Some(b) = battery {
        part(Quick::Main, 9., &mut |f| {
            if bar.shows(Part::Battery) {
                f.icon(battery_glyph(b), 17., if b.percent <= 10 && !b.plugged { c.bad } else { c.text });
                if bar.shows(Part::Charge) {
                    f.gap(3.);
                }
            }
            if bar.shows(Part::Charge) {
                f.sized(&format!("{}%", b.percent), "88%", 12.5, 400, c.dim);
            }
        });
    }
}

fn island(f: &mut Flow, st: &State, ctx: Ctx, i: Island) {
    let c = f.c;
    let bar = st.bar_on(ctx.monitor);
    let show = |part| bar.shows(part);
    let day = Date::of(st.now);
    match i {
        Island::Pill => return pill(f, st, ctx, st.pill(ctx.monitor)),
        Island::Apps => return apps(f, st, ctx),
        Island::Mod(id) => {
            let Some(m) = st.mods.get(id) else { return };
            f.gap(12.);
            if let Some(image) = &m.preview_icon {
                f.add(22., |ui, r| ui.p.image_fit(image, r.center(22., 22.), 1.));
                if show(Part::ModLabels) {
                    f.gap(7.);
                }
            } else if !show(Part::ModLabels) {
                let icon = &m.package.spec.icon;
                let fallback = m.package.spec.name.chars().take(1).collect::<String>();
                f.text(if icon.is_empty() { &fallback } else { icon }, 16., 700, c.accent);
            } else if !m.package.spec.icon.is_empty() {
                f.text(&m.package.spec.icon, 16., 700, c.accent);
                f.gap(7.)
            }
            if !show(Part::ModLabels) {
                f.gap(12.);
                return;
            }
            let text = crate::mods::label(st, id);
            let width = (f.sh.measure(text, 13.5, 650, None).0.ceil() + 2.).min(232.);
            f.add(width, |ui, r| ui.text(text, r, 13.5, 650, c.text));
            f.gap(12.);
            return;
        }
        Island::Tray => return tray(f, st, ctx),
        Island::Status => {
            f.gap(6.);
            let chunk = |f: &mut Flow, label: &str, detail: &dyn Fn() -> String, act: Act, draw: &mut dyn FnMut(&mut Flow, f32)| {
                let from = f.x;
                f.gap(9.);
                let start = f.x;
                draw(f, start);
                if f.x == start {
                    f.x = from;
                    return;
                }
                f.gap(9.);
                let r = rect(from, 4., f.x - from, f.h - 8.);
                if let Some(ui) = &mut f.ui {
                    let s = ui.spot(r, label, 16., act);
                    s.alt = Act::Open(What::Menu(Menu::Bar));
                    s.detail = detail();
                    s.tip = Some(if matches!(s.act, Act::Toggle(What::Home(_))) { tr("Today · Calendar, tasks and notifications").into() } else { format!("{label} · {}", s.detail) });
                }
            };
            if let Some(w) = &st.weather {
                chunk(f, tr("Weather"), &|| degrees(st, w.temp), Act::Toggle(What::Weather), &mut |f, start| {
                    if show(Part::Weather) {
                        f.text(sky_glyph(w.sky, w.day), 14., 400, c.text);
                    }
                    if show(Part::Temperature) {
                        f.between(start, 5.);
                        f.text(&degrees(st, w.temp), 13., 600, c.text);
                    }
                });
            }
            quick_icons(f, st, bar);
            let language = show(Part::Language) && !st.input_language.is_empty();
            let home = || {
                let mut now = smooth_core::i18n::long_date(day) + ", " + &st.clock(minutes(st.now));
                if language {
                    now.push_str(&format!(", {} {}", tr("Keyboard layout"), st.input_language));
                }
                now
            };
            chunk(f, tr("Today"), &home, Act::Toggle(What::Home(i)), &mut |f, start| {
                if language {
                    f.add(32., |ui, r| ui.center(&st.input_language, r, 12., 580, c.text));
                }
                if show(Part::Date) {
                    f.between(start, 10.);
                    use smooth_core::config::DateStyle;
                    let date = match st.cfg.general.date_style {
                        DateStyle::Weekday => format!("{} {}", weekday_short(day.weekday()), day.d),
                        DateStyle::DayMonth => format!("{:02}/{:02}/{:02}", day.d, day.m, day.y.rem_euclid(100)),
                        DateStyle::MonthDay => format!("{:02}/{:02}/{:02}", day.m, day.d, day.y.rem_euclid(100)),
                    };
                    f.text(&date, 13., 400, c.dim);
                }
                if show(Part::Clock) {
                    f.between(start, 7.);
                    f.sized(&st.clock(minutes(st.now)), &st.clock(20 * 60), 13.5, 600, c.text);
                }
            });
            f.x = if f.x > 6. { f.x + 6. } else { 0. };
            return;
        }
        _ => {}
    }
    f.gap(10.);
    let start = f.x;
    match i {
        Island::Memory => {
            let s = &st.stats;
            let v = if s.mem_total > 0 { s.mem_used as f32 / s.mem_total as f32 } else { 0. };
            if show(Part::MemoryGauge) {
                gauge(f, v, g::MEMORY);
            }
            if show(Part::MemoryPercent) {
                f.between(start, 8.);
                f.sized(&percent(v), "88%", 13., 600, c.text);
            }
            if show(Part::MemoryAmount) {
                f.between(start, 6.);
                f.sized(&bytes(s.mem_used), &bytes(s.mem_total), 12.5, 400, c.dim);
            }
        }
        Island::Cpu => {
            let v = st.stats.cpu;
            if show(Part::CpuIcon) {
                f.icon(g::CPU, 15., c.dim);
            }
            if show(Part::CpuValue) {
                f.between(start, 7.);
                f.sized(&percent(v), "88%", 13., 600, c.text);
            }
            if show(Part::CpuChart) {
                f.between(start, 8.);
                f.add(52., |ui, r| {
                    let mut h = [0.; 30];
                    for (dst, src) in h.iter_mut().rev().zip(st.cpu.iter().rev()) {
                        *dst = *src;
                    }
                    ui.p.chart(rect(r.x, 11., r.w, r.h - 22.), &h, 1.6, load_color(&c, v), true);
                });
            }
        }
        Island::Disk => {
            let d = st.stats.disks.first().cloned().unwrap_or_default();
            if show(Part::DiskGauge) {
                let v = match bar.disk {
                    DiskShows::Free if d.total > 0 => 1. - d.free as f32 / d.total as f32,
                    DiskShows::Free => 0.,
                    DiskShows::Activity => d.busy,
                };
                gauge(f, v, g::DISK);
            }
            if show(Part::DiskValue) {
                f.between(start, 8.);
                match bar.disk {
                    DiskShows::Free => {
                        f.text(&bytes(d.free), 13., 600, c.text);
                        f.gap(5.);
                        f.text(tr("free"), 12.5, 400, c.dim);
                    }
                    DiskShows::Activity => f.sized(&percent(d.busy), "88%", 13., 600, c.text),
                }
            }
        }
        Island::Network => {
            for (part, glyph, v) in [(Part::Download, "↓", st.stats.down), (Part::Upload, "↑", st.stats.up)] {
                if show(part) {
                    f.between(start, 8.);
                    f.text(glyph, 13., 600, c.accent);
                    f.gap(4.);
                    f.sized(&speed(v), &format!("88.8 {}{}", tr("MB"), tr("/s")), 12.5, 400, c.text);
                }
            }
        }
        Island::Ai => {
            let mut any = false;
            let cfg = &st.cfg.ai;
            if cfg.detail == Detail::Rings && on_bar(st).next().is_some() {
                // One small thing, quiet until a limit is nearly used up. The rest is a click away.
                f.x = (f.h - 24.0) / 2.0;
                f.add(24.0, |ui, r| {
                    for (i, (_, w)) in on_bar(st).take(3).enumerate() {
                        let v = w.used / 100.0;
                        ui.p.ring(r.cx(), r.cy(), 10.6 - 3.7 * i as f32, 2.3, cfg.shown(v), if v > 0.8 { load_color(&c, v) } else { c.dim }, load_track(&c, v));
                    }
                });
                f.x += (f.h - 24.0) / 2.0;
                return;
            }
            for (p, w) in on_bar(st) {
                let v = w.used / 100.0;
                let shown = cfg.shown(v);
                f.gap(if any { 12.0 } else { 0.0 });
                any = true;
                f.add(20.0, |ui, r| ui.p.ring(r.cx(), r.cy(), 8.5, 3.0, shown, load_color(&c, v), load_track(&c, v)));
                f.gap(7.0);
                if cfg.detail == Detail::Names {
                    f.text(&p.name, 12.5, 400, c.dim);
                    f.gap(5.0);
                }
                f.sized(&percent(shown), "88%", 13.0, 600, c.text);
            }
            if !any {
                f.icon(g::BOLT, 14.0, c.dim);
                f.gap(7.0);
                f.text(tr("AI limits"), 12.5, 400, c.dim);
            }
        }
        Island::Github => {
            if show(Part::GithubIcon) {
                f.icon(g::CODE, 14., c.dim);
            }
            if show(Part::GithubCount) {
                let today = st.github.iter().find(|d| d.0 == day).map_or(0, |d| d.2);
                f.between(start, 8.);
                f.text(&today.to_string(), 13., 600, c.text);
                f.gap(5.);
                f.text(tr("today"), 12.5, 400, c.dim);
            }
            if show(Part::GithubChart) {
                f.between(start, 9.);
                for i in (0..7).rev() {
                    let level = st.github.iter().find(|d| d.0 == day.add(-i)).map_or(0, |d| d.1);
                    f.add(10., |ui, r| ui.p.fill(r.center(10., 10.), 3., level_color(&c, level)));
                    f.gap(if i > 0 { 3. } else { 0. });
                }
            }
        }
        Island::ScreenTime => {
            if show(Part::RecentApps) {
                for (id, _) in st.screen.top(day, 3) {
                    f.between(start, 3.);
                    f.add(20., |ui, r| ui.picture(&IconRef::App(id), r.center(20., 20.)));
                }
            }
            if show(Part::ScreenTotal) {
                f.gap(if f.x > start {
                    8.
                } else if show(Part::RecentApps) {
                    5.
                } else {
                    0.
                });
                f.text(&span(st.screen.total(day)), 13., 600, c.text);
            }
        }
        Island::Wallpaper => {
            f.x = 5.0;
            f.add(74.0, |ui, r| {
                let r = r.inset(0.0, 5.0);
                match &st.wallpaper {
                    Some(b) => ui.p.image(b, r, r.h / 2.0, 1.0),
                    None => ui.p.fill(r, r.h / 2.0, c.track),
                }
            });
            f.gap(5.0);
            return;
        }
        _ => {}
    }
    f.x = if f.x > start { f.x + 14. } else { 0. };
}

/// Seconds since 1970 in UTC; the state keeps local time.
pub fn utc(_: &State) -> i64 {
    smooth_platform::util::now()
}
pub fn level_color(c: &Palette, level: u8) -> Color {
    match level {
        0 => c.track,
        n => c.accent.alpha([0.35, 0.55, 0.78, 1.0][(n as usize - 1).min(3)]),
    }
}

fn apps(f: &mut Flow, st: &State, ctx: Ctx) {
    let c = f.c;
    let bar = st.bar_on(ctx.monitor);
    let slot = slot(bar);
    let icon = bar.icon_size;
    let tasks = st.tasks_on(ctx.monitor);
    let start = bar.shows(Part::Start);
    if tasks.is_empty() && !start {
        return;
    }
    f.gap(5.0);
    if start {
        f.add(slot, |ui, r| {
            let a = r.center((slot - 6.).max(icon), (r.h - 8.).max(32.));
            ui.out.sprites.push(Sprite { key: START.into(), r: a.center(icon, icon), draw: Drawn::Mark(st.cfg.look.start_icon), magnify: true });
            let s = ui.spot(a, tr("Start"), 11.0, Act::Toggle(What::Start));
            s.alt = Act::Open(What::Menu(Menu::Power));
            s.pic = Some(START.into());
        });
    }
    let n = tasks.len().min(ctx.apps);
    if start && !tasks.is_empty() && bar.shows(Part::Divider) {
        if let Some(ui) = &f.ui {
            ui.p.fill(rect(f.x - 0.5, f.h * 0.26, 1.0, f.h * 0.48), 0.5, c.text.alpha(0.26));
        }
    }
    for t in &tasks[..n] {
        f.add(slot, |ui, r| {
            let name = st.app_name(&t.id);
            let on = t.windows.contains(&st.active);
            let alert = st.alert(t);
            let open = if t.windows.is_empty() {
                String::new()
            } else {
                format!(", {}", plural(t.windows.len() as u64, "window", "windows", ["okno", "okna", "okien"], ["окно", "окна", "окон"]))
            };
            if st.drag.highlights(ctx.monitor, &t.id) {
                ui.p.fill(r.inset(1., 2.), 11., c.accent.alpha(0.35));
            } else if on && bar.shows(Part::Indicators) {
                let area = r.inset(2., 2.);
                let tint = c.accent.alpha(if c.dark { 0.20 } else { 0.14 });
                ui.p.fill_gradient(area, 10., &[(0., c.track.alpha(0.06)), (1., tint)], false);
                ui.p.stroke(area, 10., 1., c.accent.alpha(0.18));
            }
            let s = ui.spot(r.center((slot - 4.).max(icon), (r.h - 6.).max(32.)), &format!("{name}{open}"), 11.0, Act::App(t.id.clone()));
            s.alt = Act::Open(What::Menu(Menu::App(t.id.clone())));
            s.tip = (bar.labels && !bar.icons_only).then(|| name.clone());
            s.drag = Some(t.id.clone());
            s.pic = s.drag.clone();
            let indicators = bar.shows(Part::Indicators);
            let icon = rect(r.cx() - icon / 2.0, r.cy() - icon / 2.0 - if indicators { 1. } else { 0. }, icon, icon);
            let key = st.cfg.bar.icons.get(&t.id).unwrap_or(&t.id);
            let draw = match ui.st.icon(key) {
                Some(b) => Drawn::Icon(b, 1.0),
                None => Drawn::Letter(name),
            };
            ui.out.sprites.push(Sprite { key: t.id.clone(), r: icon, draw, magnify: true });
            if indicators && !t.windows.is_empty() {
                let w = if on {
                    16.0
                } else if t.windows.len() > 1 {
                    9.0
                } else {
                    4.0
                };
                let col = if alert {
                    c.warn
                } else if on {
                    c.accent
                } else {
                    c.faint
                };
                ui.out.sprites.push(Sprite {
                    key: format!("dot:{}", t.id),
                    r: rect(r.cx() - w / 2.0, r.cy() + (icon.h * 0.5 + 1.).min(r.h * 0.5 - 4.5), w, 3.4),
                    draw: Drawn::Dot(col),
                    magnify: false,
                });
            }
        });
    }
    if n < tasks.len() {
        f.add(slot, |ui, r| {
            let alert = tasks[n..].iter().any(|t| st.alert(t));
            ui.p.icon(g::MORE, r, 16.0, if alert { c.warn } else { c.dim });
            ui.spot(r.center((slot - 6.).max(icon), (r.h - 8.).max(32.)), tr("More apps"), 11.0, Act::Toggle(What::Widget(Island::Apps)));
        });
    }
    f.gap(5.0);
}

/// What an agent is up to.
pub fn doing(p: Phase) -> &'static str {
    match p {
        Phase::Question => tr("Waiting for your answer"),
        Phase::Approval => tr("Waiting for your permission"),
        Phase::Failed => tr("Stopped by an error"),
        Phase::Done => tr("Finished"),
        Phase::Working | Phase::Idle => tr("At work"),
    }
}
pub fn greeting(st: &State) -> String {
    let hello = match minutes(st.now) / 60 {
        5..=11 => tr("Good morning"),
        12..=17 => tr("Good afternoon"),
        18..=22 => tr("Good evening"),
        _ => tr("Good night"),
    };
    let name = if st.cfg.general.name.is_empty() { st.user.split(' ').next().unwrap_or("") } else { &st.cfg.general.name };
    if name.is_empty() {
        hello.into()
    } else {
        format!("{hello}, {name}")
    }
}
/// The colour of the album cover, if that is wanted and there is one.
pub fn music_color(st: &State) -> Color {
    st.cover.as_ref().and_then(|c| c.2).filter(|_| st.cfg.look.album_colour).unwrap_or(st.pal.accent)
}

/// Where the picture of a screenshot sits in the pill.
pub fn shot_place(st: &State, monitor: isize) -> Option<Rect> {
    let p = st.stash.get(st.shot?.id)?.picture?;
    let w = (SHOT_H * p.w as f32 / p.h.max(1) as f32).clamp(SHOT_H, 64.0).round();
    Some(rect(SHOT_GAP, (pill_height(st, monitor) - SHOT_H) / 2.0, w, SHOT_H))
}

pub use super::music::music_button;

pub fn mod_button(ui: &mut Ui, m: &crate::mods::Entry, r: Rect) {
    let spec = &m.package.spec;
    let icon = if spec.icon.is_empty() { spec.name.chars().take(1).collect::<String>() } else { spec.icon.clone() };
    if let Some(image) = &m.preview_icon {
        ui.p.image_fit(image, r.center(24., 24.), 1.);
    } else {
        ui.p.circle(r.cx(), r.cy(), 14., ui.c.card);
        ui.center(&icon, r, 15., 700, ui.c.accent);
    }
    ui.spot(r, &spec.name, 16., Act::Mod(crate::mods::Action::Click(m.slot))).tip = Some(spec.name.clone());
}

/// Preview the resting capsule, never a transient notification, login code or screenshot.
pub(super) fn preview_pill(st: &State, sh: &Shared, ctx: Ctx, ui: Option<&mut Ui>) -> f32 {
    let mode = if st.track.is_some() && st.bar_on(ctx.monitor).shows_track() { Pill::Media } else { Pill::Idle };
    let mut f = Flow { ui, sh, c: st.pal, x: 0., h: crate::layout::resting_pill_height(st, ctx.monitor) };
    pill(&mut f, st, ctx, mode);
    f.x.ceil()
}

fn pill(f: &mut Flow, st: &State, ctx: Ctx, mode: Pill) {
    let bar = st.bar_on(ctx.monitor);
    let star = st.pill_star(ctx.monitor);
    let c = f.c;
    if matches!(mode, Pill::Idle | Pill::Media | Pill::Timer | Pill::Next(..) | Pill::Agents) {
        f.gap(5.0);
        if star {
            f.add(34.0, |ui, r| music_button(ui, r.center(34.0, 34.0)));
        }
        for m in st.mods.buttons(smooth_core::mods::Placement::Pill).filter(|m| !bar.hidden_mods.iter().any(|id| id == m.id())).take(3) {
            f.add(34., |ui, r| mod_button(ui, m, r.center(34., 34.)));
        }
    }
    match mode {
        Pill::Idle if !bar.shows(Part::Greeting) => f.x = if f.x > 5. { f.x + 5. } else { 0. },
        Pill::Idle | Pill::Media if star && !bar.shows_track() => f.gap(5.0),
        Pill::Idle => {
            f.gap(6.0);
            f.text(&greeting(st), 13.5, 600, c.text);
            f.gap(20.0);
        }
        Pill::Agents => {
            let list = st.busy_agents();
            let Some(a) = list.first() else { return };
            let waits = a.phase.waits();
            f.gap(11.0);
            f.add(26.0, |ui, r| match st.t3() {
                Some(a) => ui.picture(&IconRef::App(a.id.clone()), r.center(26.0, 26.0)),
                None => ui.p.icon(g::CODE, r, 16.0, c.dim),
            });
            f.gap(10.0);
            let n = list.len() as u64;
            let title = match n {
                1 => a.title.clone(),
                _ if waits => plural(
                    n,
                    "agent waits for you",
                    "agents wait for you",
                    ["agent czeka na Ciebie", "agenci czekają na Ciebie", "agentów czeka na Ciebie"],
                    ["агент ждёт ответа", "агента ждут ответа", "агентов ждут ответа"],
                ),
                _ => plural(n, "agent at work", "agents at work", ["agent pracuje", "agenci pracują", "agentów pracuje"], ["агент работает", "агента работают", "агентов работают"]),
            };
            let w = f.sh.measure(&title, 13.0, 600, None).0.ceil() + 2.0;
            f.add(w.clamp(60.0, 230.0), |ui, r| {
                if n > 1 {
                    return ui.text(&title, r, 13.0, 600, if waits { c.warn } else { c.text });
                }
                ui.text(&title, rect(r.x, r.cy() - 17.0, r.w, 18.0), 13.0, 600, c.text);
                ui.text(doing(a.phase), rect(r.x, r.cy(), r.w, 16.0), 11.5, 400, if waits { c.warn } else { c.dim });
            });
            f.gap(18.0);
        }
        Pill::Media => {
            let Some(t) = &st.track else { return };
            f.gap(4.0);
            if bar.track_cover {
                f.add(34.0, |ui, r| {
                    let r = r.center(34.0, 34.0);
                    match &st.cover {
                        Some(k) => ui.p.image(&k.1, r, 9.0, 1.0),
                        None => ui.picture(&IconRef::App(t.app.clone()), r),
                    }
                    let label = tr("Mini player");
                    ui.spot(r, label, 9.0, Act::Toggle(What::Player)).tip = Some(label.into());
                });
            }
            if bar.track_title {
                if bar.track_cover {
                    f.gap(10.0);
                }
                let w = f.sh.measure(&t.title, 13.0, 600, None).0.max(f.sh.measure(&t.artist, 11.5, 400, None).0).ceil() + 2.0;
                let shown = w.clamp(60.0, 210.0);
                f.add(shown, |ui, r| {
                    let full = ui.p.measure(&t.title, 13.0, 600);
                    let (title, artist) = if t.artist.is_empty() { (r, None) } else { (rect(r.x, r.cy() - 17.0, r.w, 18.0), Some(rect(r.x, r.cy(), r.w, 16.0))) };
                    let style = Ui::style(13.0, 600, c.text, Align::Left);
                    if full > r.w && st.cfg.look.marquee && st.animations() {
                        ui.out.marquee = Some((title, t.title.clone(), style));
                    } else {
                        ui.p.text(&t.title, title, style);
                    }
                    if let Some(a) = artist {
                        ui.text(&t.artist, a, 11.5, 400, c.dim);
                    }
                });
            }
            if bar.track_wave {
                if bar.track_cover || bar.track_title {
                    f.gap(14.0);
                }
                f.add(26.0, |ui, r| {
                    let tint = music_color(st);
                    if !st.flat() {
                        ui.p.glow(r.center(54.0, r.h - 4.0), tint.alpha(0.18));
                    }
                    ui.out.wave = Some((r.center(26.0, 20.0), tint));
                    if !bar.track_cover {
                        let label = tr("Mini player");
                        ui.spot(r, label, 9.0, Act::Toggle(What::Player)).tip = Some(label.into());
                    }
                });
            }
            f.gap(16.0);
        }
        Pill::Timer => {
            let Some(t) = &st.timer else { return };
            let left = t.left().as_secs_f32();
            f.gap(10.0);
            f.add(28.0, |ui, r| {
                ui.p.ring(r.cx(), r.cy(), 12.0, 3.0, left / t.total.max(1) as f32, c.accent, c.track);
                ui.p.icon(if t.focus { g::FOCUS } else { g::TIMER }, r, 11.0, c.dim);
            });
            f.gap(10.0);
            f.sized(&countdown(left.ceil() as i64), &countdown(t.total), 15.0, 600, c.text);
            f.gap(8.0);
            f.text(
                if t.paused.is_some() {
                    tr("Paused")
                } else if t.focus {
                    tr("Focus")
                } else {
                    tr("Timer")
                },
                12.5,
                400,
                c.dim,
            );
            f.gap(10.0);
            f.add(30.0, |ui, r| {
                let r = r.center(30.0, 30.0);
                let (gl, l) = if t.paused.is_some() { (g::PLAY, tr("Resume")) } else { (g::PAUSE, tr("Pause")) };
                ui.icon_button(r, gl, l, Act::TimerPause);
            });
            f.gap(8.0);
        }
        Pill::DeviceLow => {
            let Some(d) = &st.device_low else {
                return;
            };
            f.gap(16.);
            f.icon(g::BLUETOOTH, 16., c.warn);
            f.gap(8.);
            let width = f.sh.measure(&d.name, 13.5, 600, None).0.ceil().min(190.) + 2.;
            f.add(width, |ui, r| ui.text(&d.name, r, 13.5, 600, c.text));
            f.text(&format!(" · {}", d.value()), 13.5, 650, c.text);
            f.gap(16.);
        }
        Pill::Toast => {
            let Some(Toast { note: n, .. }) = &st.toast else { return };
            f.gap(16.0);
            f.add(32.0, |ui, r| match smooth_core::color::Color::parse(&n.body) {
                _ if !n.aumid.is_empty() || n.face.is_some() => ui.sender(n, r.center(34.0, 34.0)),
                Some(picked) => ui.p.fill(r.center(30.0, 30.0), 9.0, picked),
                None if n.app == smooth_core::APP => super::welcome::mark(ui, r.center(26.0, 26.0)),
                None => ui.p.icon(g::BELL, r, 20.0, c.dim),
            });
            f.gap(13.0);
            let body = n.body.replace('\n', " · ");
            let w = f.sh.measure(&n.title, 13.5, 600, None).0.max(f.sh.measure(&body, 12.5, 400, None).0).clamp(150.0, 330.0).ceil() + 2.0;
            f.add(w, |ui, r| {
                ui.text(if n.title.is_empty() { &n.app } else { &n.title }, rect(r.x, 11.0, r.w, 20.0), 13.5, 600, c.text);
                ui.text(if body.is_empty() { &n.app } else { &body }, rect(r.x, 31.0, r.w, 18.0), 12.5, 400, c.dim);
            });
            f.gap(8.0);
            f.add(30.0, |ui, r| {
                ui.icon_button(r.center(28.0, 28.0), g::CLOSE, tr("Dismiss"), Act::NoteDismiss(n.id));
            });
            f.gap(12.0);
        }
        Pill::Shot => {
            let Some((shot, item, place)) = st.shot.and_then(|s| Some((s, st.stash.get(s.id)?, shot_place(st, ctx.monitor)?))) else { return };
            f.gap(SHOT_GAP);
            f.add(place.w, |ui, r| {
                let r = r.center(place.w, place.h);
                match item.face().and_then(|p| st.icon(&format!("{}{p}", crate::icons::BIG))) {
                    Some(b) if !shot.away => {
                        ui.p.image(&b, r, SHOT_ROUND, 1.0);
                        ui.p.stroke(r, SHOT_ROUND, 1.0, c.line);
                    }
                    // Its place, until it is there.
                    _ => ui.p.fill(r, SHOT_ROUND, c.track),
                }
            });
            f.gap(11.0);
            let (title, sub) = (tr("Screenshot"), tr("Drag it anywhere"));
            let w = f.sh.measure(title, 13.0, 600, None).0.max(f.sh.measure(sub, 11.5, 400, None).0).ceil() + 2.0;
            f.add(w, |ui, r| {
                ui.text(title, rect(r.x, r.cy() - 17.0, r.w, 18.0), 13.0, 600, c.text);
                ui.text(sub, rect(r.x, r.cy(), r.w, 16.0), 11.5, 400, c.dim);
            });
            f.gap(20.0);
        }
        Pill::Code => {
            let Some(k) = &st.code else { return };
            f.gap(18.0);
            f.icon(g::KEY, 14.0, c.dim);
            f.gap(9.0);
            f.text(&spaced(&k.digits), 16.0, 600, c.text);
            f.gap(10.0);
            f.icon(if k.copied { g::CHECK } else { g::COPY }, 14.0, if k.copied { c.good } else { c.dim });
            f.gap(18.0);
        }
        Pill::Volume => {
            f.gap(16.0);
            let v = if let Some((app, value)) = &st.volume_of {
                f.add(20., |ui, r| ui.picture(&IconRef::App(app.clone()), r));
                *value
            } else {
                f.icon(volume_glyph(st), 16.0, c.text);
                if st.sound.muted {
                    0.0
                } else {
                    st.sound.volume
                }
            };
            f.gap(12.0);
            f.add(130.0, |ui, r| {
                let b = rect(r.x, r.cy() - 3.0, r.w, 6.0);
                ui.p.fill(b, 3.0, c.track);
                ui.p.fill(rect(b.x, b.y, (b.w * v).max(if v > 0.0 { 6.0 } else { 0.0 }), b.h), 3.0, c.accent);
            });
            f.gap(12.0);
            f.sized(&percent(v), "100%", 13.0, 600, c.text);
            f.gap(16.0);
        }
        Pill::Next(start, title) => {
            let min = (start - st.now + 59) / 60;
            f.gap(16.0);
            f.icon(g::CALENDAR, 15.0, c.accent);
            f.gap(10.0);
            let w = f.sh.measure(&title, 13.0, 600, None).0.min(210.0).ceil() + 1.0;
            f.add(w, |ui, r| ui.text(&title, r, 13.0, 600, c.text));
            f.gap(8.0);
            f.text(&if min > 0 { format!("{} {min} {}", tr("in"), tr("min")) } else { tr("now").to_string() }, 12.5, 400, c.dim);
            f.gap(18.0);
        }
    }
}

/// `482913` → `482 913`.
pub fn spaced(d: &str) -> String {
    let n = d.chars().count();
    if n < 5 || d.contains(['-', ' ']) {
        return d.into();
    }
    d.chars().take(n / 2).chain([' ']).chain(d.chars().skip(n / 2)).collect()
}

/// A one-time code from a notification.
pub fn code(ui: &mut Ui) {
    let Some(k) = &ui.st.code else { return };
    let c = ui.c;
    let mut a = ui.p.area().inset(22.0, 20.0);
    let mut head = a.cut_top(22.0);
    ui.icon_button(head.cut_right(24.0), g::CLOSE, tr("Close"), Act::Close);
    ui.p.icon(g::KEY, head.cut_left(18.0), 14.0, c.dim);
    head.cut_left(8.0);
    ui.text(&format!("{} {}", tr("Code from"), k.from), head, 13.0, 400, c.dim);
    a.cut_top(16.0);
    let row = a.cut_top(60.0);
    let n = k.digits.chars().count();
    let half = if n >= 5 { n / 2 } else { n };
    let (w, gap, mid) = (((row.w - 16.0) / n as f32 - 6.0).min(48.0), 6.0, 14.0);
    let total = n as f32 * w + (n as f32 - 1.0) * gap + if half < n { mid - gap } else { 0.0 };
    let mut x = row.cx() - total / 2.0;
    for (i, ch) in k.digits.chars().enumerate() {
        let r = rect(x, row.y, w, row.h);
        ui.p.fill(r, 13.0, if k.copied { c.good.alpha(0.22) } else { c.card });
        ui.center(&ch.to_string(), r, 28.0, 600, if k.copied { c.good } else { c.text });
        x += w + if i + 1 == half { mid } else { gap };
    }
    let b = a.cut_bottom(38.0);
    let (gl, l) = if k.copied { (g::CHECK, tr("Copied")) } else { (g::COPY, tr("Copy")) };
    ui.button(b, Some(gl), l, if k.copied { Kind::Normal } else { Kind::Primary }, Act::CopyCode);
}

#[cfg(test)]
mod tests {
    #[test]
    fn codes_are_split_in_half() {
        assert_eq!(super::spaced("482913"), "482 913");
        assert_eq!(super::spaced("1234"), "1234");
        assert_eq!(super::spaced("AB-12-CD"), "AB-12-CD");
    }
}
