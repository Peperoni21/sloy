//! Settings. Each page is a list of rows; every change applies at once.
use super::bar::{limit, percent, utc};
use super::welcome::mark;
use crate::state::*;
use crate::ui::*;
use smooth_core::color::{rgb, Color};
use smooth_core::config::*;
use smooth_core::date::minutes;
use smooth_core::i18n::{plural, tr};
use smooth_core::release::Version;
use smooth_core::usage::seats;
use smooth_core::{rect, Rect};
use std::rc::Rc;

mod navigation;
mod overview;
mod preview;
pub use navigation::{display_picker, has_displays, pages};

pub const W: f32 = 948.;
pub const H: f32 = 696.;
const ROW_PAD: f32 = 16.;
const ROW_RADIUS: f32 = 13.;

pub fn draw(ui: &mut Ui, p: Page) {
    let a = navigation::header(ui, p);
    let a = if ui.st.draft(Field::Settings).trim().is_empty() { preview::draw(ui, p, a) } else { a };
    // Measure the page by laying it out without painting.
    let h = {
        let mut l = List::new(ui, rect(0.0, 0.0, a.w, 1e5), true);
        content(&mut l, p);
        1e5 - l.a.h
    };
    ui.out.body = Some((a, h + 12.0));
}

pub fn body(ui: &mut Ui, p: Page) {
    let a = ui.p.area();
    content(&mut List::new(ui, a, false), p);
}

/// Also match the terms people use before they know the labels in Layers.
fn keywords(page: Page, title: &str) -> &'static str {
    match page {
        Page::General if title == tr("What to call you") => tr("Name greeting good morning good afternoon good evening"),
        Page::BarIslands if title == tr("Clock and status") => tr("Restore clock date on the right time widgets"),
        Page::BarIslands if title == tr("Music and events") => tr("Music pill widgets player"),
        Page::Search if title == tr("Start icon") => tr("Windows icon Start Prism"),
        Page::Effects if title == tr("Blur") => tr("Blur glass transparency"),
        Page::Resources => tr("Graphics resources slow lag load video memory"),
        Page::Home if title == tr("Show clipboard tab") => tr("Clipboard history Win+V"),
        Page::Privacy if title == tr("Remember what I copy") => tr("Clipboard history Win+V"),
        Page::Keys if title == "Win+V" => tr("Clipboard history Win+V"),
        Page::Home if title == tr("Open on tab") => tr("Home panel greeting good afternoon"),
        Page::BarDetails if title == tr("Current track") => tr("Music track equalizer cover details"),
        Page::Mods if title == "Яндекс Музыка" || title == "Yandex Music" => tr("Yandex music star"),
        Page::Startup if title == tr("Start with Windows") => tr("Autostart start at login"),
        Page::Bar if title == tr("Bar width") => tr("Taskbar length and size"),
        Page::Bar if title == tr("App group width") || title == tr("App icon size") => tr("Icons spacing"),
        Page::Bar if title == tr("Bar height") => tr("Taskbar thickness"),
        Page::BarBehavior if title == tr("Hide by itself") => tr("Hide automatically"),
        Page::Quick if title == tr("Network") => tr("Wi-Fi internet wireless"),
        Page::Quick if title == tr("Volume") => tr("Sound audio speakers"),
        Page::Look if title == tr("Glass tint") || title == tr("Material") => tr("Colour transparency"),
        Page::Displays => tr("Screen monitor"),
        _ => "",
    }
}

fn content(l: &mut List, p: Page) {
    let query = l.ui.st.draft(Field::Settings).trim();
    if query.is_empty() {
        rows(l, p);
        if !l.dry {
            if let Some((_, area)) = l.ui.st.setting.filter(|(page, _)| *page == p) {
                l.ui.out.ring = Some((area, ROW_RADIUS));
            }
        }
        return;
    }
    // Measure the real pages, including the user's installed mods, just as
    // Smooth does. The dry pass never runs actions or draws hidden controls.
    let mut hits = Vec::new();
    for page in pages().filter(|p| *p != Page::Overview) {
        let mut list = List::new(l.ui, rect(0., 0., preview::list_width(page, l.a.w), 1e5), true);
        list.index = Some(Vec::new());
        rows(&mut list, page);
        let name = navigation::path(page);
        for (title, section, hint, area) in list.index.unwrap() {
            let score = |text: &str| smooth_core::search::score(query, text);
            let words = keywords(page, &title);
            let rank = score(&title).max(score(words).map(|s| s - 350)).or_else(|| score(&format!("{name} {section} {title} {hint} {words}")).map(|s| s - 1000));
            if let Some(rank) = rank {
                let mut path = if section.is_empty() || name.ends_with(&section) { name.clone() } else { format!("{name}  ›  {section}") };
                let st = l.ui.st;
                if matches!(page, Page::Bar | Page::BarDetails | Page::BarIslands | Page::Quick | Page::QuickActions) && has_displays(st) {
                    let display = st.displays.iter().enumerate().find(|(_, d)| Some(&d.key) == st.editing_display.as_ref());
                    let profile = display.map_or_else(|| tr("Shared").to_string(), |(i, d)| format!("{} {}", tr("Display"), display_number(d, i)));
                    path.push_str(&format!(" · {profile}"));
                }
                if page == Page::Effects && st.cfg.general.resource_mode.opaque() {
                    path.push_str(&format!(" · {}", tr("Paused in this mode")));
                } else if matches!(page, Page::BarIslands | Page::BarDetails) && st.edited_bar().icons_only {
                    path.push_str(&format!(" · {}", tr("Icons only")));
                } else if hint == tr("Hidden from the bar") {
                    path.push_str(&format!(" · {hint}"));
                }
                hits.push((rank, title, path, page, area));
            }
        }
    }
    hits.sort_by_key(|h| std::cmp::Reverse(h.0));
    if hits.is_empty() {
        l.note(tr("Nothing found. Try a shorter word, like “width” or “sound”."));
    }
    for (_, title, path, page, area) in hits {
        if let Some(r) = l.card(&title, &path, 24.) {
            if l.ui.st.setting.is_some_and(|(page, area)| page == p && area == r) {
                l.ui.out.ring = Some((r, ROW_RADIUS));
            }
            l.ui.p.icon(g::RIGHT, rect(r.right() - 34., r.y, 20., r.h), 12., l.ui.c.dim);
            l.ui.spot(r, &title, ROW_RADIUS, Act::Setting(page, area)).detail = path;
        }
    }
}

struct List<'u, 'a, 'p> {
    ui: &'u mut Ui<'a, 'p>,
    a: Rect,
    dry: bool,
    index: Option<Vec<Setting>>,
    section: String,
}

type Pick<'x> = (&'x str, bool, Change);
type Setting = (String, String, String, Rect);

impl<'u, 'a, 'p> List<'u, 'a, 'p> {
    fn new(ui: &'u mut Ui<'a, 'p>, a: Rect, dry: bool) -> Self {
        List { ui, a, dry, index: None, section: String::new() }
    }

    fn record(&mut self, title: &str, sub: &str, r: Rect) {
        if let Some(index) = &mut self.index {
            index.push((title.to_owned(), self.section.clone(), sub.to_owned(), r));
        }
    }

    fn link(&mut self, start: usize, target: PreviewTarget) {
        for spot in &mut self.ui.out.spots[start..] {
            spot.preview = Some(target);
        }
    }

    fn section(&mut self, s: &str) {
        if self.index.is_some() {
            self.section = s.to_owned();
        }
        self.a.cut_top(7.0);
        let r = self.a.cut_top(29.0);
        if !self.dry {
            self.ui.text(s, r.inset(4.0, 0.0), 14., 670, self.ui.c.text);
        }
    }
    /// Inline controls use the padded content area. A switch uses the entire card.
    fn row(&mut self, title: &str, sub: &str, ctl: f32) -> Option<Rect> {
        self.card(title, sub, ctl).map(|r| r.inset(ROW_PAD, 0.0))
    }
    fn card(&mut self, title: &str, sub: &str, ctl: f32) -> Option<Rect> {
        // Use the same line breaks in the measuring and painting passes.
        let w = (self.a.w - 2.0 * ROW_PAD - ctl - 14.0).max(1.0);
        let hint_h = if sub.is_empty() { 0.0 } else { self.ui.p.shared().measure(sub, 12.5, 400, Some(w)).1.max(18.) };
        let weight = if sub.is_empty() { 480 } else { 560 };
        let size = (14. * (w - 2.) / self.ui.p.measure(title, 14., weight).max(1.)).clamp(12.5, 14.);
        let wrap = size == 12.5 && self.ui.p.measure(title, size, weight) > w;
        let title_h = if wrap { self.ui.p.height(title, size, weight, w).ceil().max(20.) } else { 20. };
        let r = self.a.cut_top(title_h + if sub.is_empty() { 30.0 } else { 24.0 + hint_h }).inset(0.0, 3.0);
        self.record(title, sub, r);
        if self.dry {
            return None;
        }
        let c = self.ui.c;
        self.ui.tile(r, ROW_RADIUS, c.card);
        let q = r.inset(ROW_PAD, 0.0);
        let y = if sub.is_empty() { q.cy() - title_h / 2. } else { q.y + 9. };
        let text = smooth_compose::TextStyle { size, weight, align: smooth_compose::Align::Left, color: c.text, wrap };
        self.ui.p.text(title, rect(q.x, y, w, title_h), text);
        if !sub.is_empty() {
            self.ui.para(sub, rect(q.x, y + title_h, w, hint_h), 12.5, c.dim);
        }
        Some(r)
    }
    fn toggle(&mut self, title: &str, sub: &str, on: bool, f: fn(&mut Config)) {
        self.switch(title, sub, on, Act::Set(Rc::new(f)));
    }
    fn style_switch(&mut self, title: &str, sub: &str, on: bool, change: fn(&mut BarStyle)) {
        self.switch(title, sub, on, Act::Set(edit_style(self.ui.st, change)));
    }
    fn dimension(&mut self, title: &str, size: BarSize) {
        let style = self.ui.st.edited_bar();
        let (min, max) = size.slider_range(style);
        let value = size.get(style).max(min);
        let width = (self.a.w * 0.46).min(260.);
        if let Some(mut q) = self.row(title, "", width) {
            let mut ctl = q.cut_right(width);
            let label = ctl.cut_right(62.);
            let unit = if matches!(size, BarSize::Span | BarSize::Apps) { "%" } else { " px" };
            self.ui.slider(ctl.center(ctl.w, 28.), (value - min) / (max - min), title, Slide::Bar(size, self.ui.st.editing_display.clone()));
            self.ui.right(&format!("{value:.0}{unit}"), label, 12.5, 550, self.ui.c.text);
        }
    }
    fn parts(&mut self, items: &[(BarPart, &str)]) {
        let cols = if self.a.w >= 540. { 2 } else { 1 };
        for pair in items.chunks(cols) {
            let row = self.a.cut_top(50.).inset(0., 3.);
            if self.index.is_some() {
                for (&(_, label), r) in pair.iter().zip(row.columns(cols, 6.)) {
                    self.record(label, "", r);
                }
            }
            if self.dry {
                continue;
            }
            for (&(part, label), r) in pair.iter().zip(row.columns(cols, 6.)) {
                let on = self.ui.st.edited_bar().shows(part);
                self.ui.tile(r, ROW_RADIUS, self.ui.c.card);
                let mut text = r.inset(ROW_PAD, 0.);
                text.cut_right(50.);
                self.ui.text(label, text, 13.5, 400, self.ui.c.text);
                let act = Act::Set(edit_style(self.ui.st, move |bar| {
                    bar.hidden_parts.retain(|v| *v != part);
                    if on {
                        bar.hidden_parts.push(part);
                    }
                }));
                self.ui.toggle(r, ROW_PAD, ROW_RADIUS, on, label, act);
            }
        }
    }
    fn switch(&mut self, title: &str, sub: &str, on: bool, act: Act) {
        if let Some(r) = self.card(title, sub, 44.0) {
            self.ui.toggle(r, ROW_PAD, ROW_RADIUS, on, title, act);
        }
    }
    fn pick(&mut self, title: &str, sub: &str, items: &[Pick]) {
        let n = items.len() as f32;
        let longest = items.iter().map(|i| self.ui.p.measure(i.0, 12.5, 600)).fold(0., f32::max);
        let space = self.a.w - 2. * ROW_PAD;
        let label = self.ui.p.measure(title, 14., 560) + 22.;
        let limit = (space - label).min(space * if sub.is_empty() { 0.8 } else { 0.62 });
        let ctl = if (longest + 14.) * n > limit {
            // Keep long translated options out of the label column.
            let hint = if sub.is_empty() { 0. } else { self.ui.p.shared().measure(sub, 12.5, 400, Some(space)).1 + 5. };
            let r = self.a.cut_top(91. + hint).inset(0., 3.);
            self.record(title, sub, r);
            if self.dry {
                None
            } else {
                self.ui.tile(r, ROW_RADIUS, self.ui.c.card);
                let mut a = r.inset(ROW_PAD, 10.);
                self.ui.text(title, a.cut_top(24.), 14., 560, self.ui.c.text);
                if hint > 0. {
                    self.ui.para(sub, a.cut_top(hint), 12.5, self.ui.c.dim);
                }
                Some(a.cut_bottom(34.))
            }
        } else {
            let w = ((longest + 26.) * n).min(limit);
            self.row(title, sub, w).map(|q| rect(q.right() - w, q.cy() - 17., w, 34.))
        };
        let Some(r) = ctl else {
            if let Some((_, _, hint, _)) = self.index.as_mut().and_then(|index| index.last_mut()) {
                for (name, _, _) in items {
                    hint.push(' ');
                    hint.push_str(name);
                }
            }
            return;
        };
        let v: Vec<_> = items.iter().map(|(l, on, f)| (l.to_string(), *on, Act::Set(f.clone()))).collect();
        let from = self.ui.out.spots.len();
        self.ui.segments(r, &v);
        // Whoever cannot see the row hears which one it is.
        self.ui.out.spots[from..].iter_mut().for_each(|s| s.detail = title.into());
    }
    // Measure shortcuts so the next row stays aligned. Only index the actual control.
    fn shortcut(&mut self, title: &str, sub: &str, label: &str, page: Page) {
        let index = self.index.take();
        self.button(title, sub, label, Act::Open(What::Settings(page)));
        self.index = index;
    }
    fn button(&mut self, title: &str, sub: &str, label: &str, act: Act) {
        let w = self.ui.p.measure(label, 13.0, 600) + 32.0;
        if let Some(q) = self.row(title, sub, w) {
            self.ui.button(rect(q.right() - w, q.cy() - 16.0, w, 32.0), None, label, Kind::Normal, act).detail =
                [title, sub].iter().filter(|s| !s.is_empty()).map(|s| s.to_string()).collect::<Vec<_>>().join(", ");
        }
    }
    fn field(&mut self, title: &str, sub: &str, f: Field, hint: &str) {
        let w = (self.a.w - 2.0 * ROW_PAD) * 0.36;
        let submit = matches!(f, Field::Calendar);
        if let Some(mut q) = self.row(title, sub, w + if submit { 42. } else { 0. }) {
            let button = submit.then(|| q.cut_right(42.).center(32., 32.));
            self.ui.field(rect(q.right() - w, q.cy() - 17.0, w, 34.0), f, hint, None, 13.0);
            if let Some(s) = self.ui.out.spots.last_mut() {
                s.detail = title.into();
            }
            if let Some(button) = button {
                self.ui.icon_button(button, g::ADD, title, Act::Submit(f)).tip = Some(title.into());
            }
        }
    }
    fn note(&mut self, s: &str) {
        let w = self.a.w - 8.0;
        let h = self.ui.p.shared().measure(s, 12.5, 400, Some(w)).1;
        let r = self.a.cut_top(h + 12.0);
        if !self.dry {
            self.ui.para(s, rect(r.x + 4.0, r.y + 4.0, w, h), 12.5, self.ui.c.dim);
        }
    }
}

macro_rules! picks {
    ($cur:expr, $a:ident . $b:ident; $($label:expr => $val:expr),+ $(,)?) => {
        &[$(($label, $cur == $val, Rc::new(|c: &mut Config| c.$a.$b = $val) as Change)),+]
    };
}

pub fn island_name(i: Island) -> &'static str {
    match i {
        Island::Status => tr("Clock and status"),
        Island::Tray => tr("Tray icons"),
        Island::Pill => tr("Music and events"),
        Island::Apps => tr("Apps"),
        Island::Memory => tr("Memory"),
        Island::Cpu => tr("Processor"),
        Island::Disk => tr("Disks"),
        Island::Mod(_) => "Mod",
        Island::Network => tr("Network speed"),
        Island::Ai => tr("AI limits"),
        Island::Github => "GitHub",
        Island::ScreenTime => tr("Screen time"),
        Island::Wallpaper => tr("Wallpaper"),
    }
}

fn mod_rows(l: &mut List) {
    use crate::mods::Action as A;
    use smooth_core::mods::Panel;
    let st = l.ui.st;
    let reg = &st.mods;
    l.button(tr("Mods folder"), "", tr("Open folder"), Act::Mod(A::Folder));
    l.button(tr("Installed mods"), tr("Copy a mod folder here, then refresh the list."), tr("Refresh"), Act::Mod(A::Scan));
    for e in &reg.errors {
        l.note(e)
    }
    for m in &reg.items {
        let n = m.slot;
        let spec = &m.package.spec;
        let label = match spec.panel {
            Panel::Web => "WebView2",
            Panel::Html => "HTML",
            _ => smooth_core::APP,
        };
        l.section(&format!("{}   ·   {}   ·   {label}{}", spec.id, spec.version, if spec.helper.is_some() { " + EXE" } else { "" }));
        l.switch(&spec.name, &spec.description, m.active, Act::Mod(A::Toggle(n)));
        let granted = st.cfg.mods.get(m.id()).is_some_and(|p| p.grant == m.package.digest);
        if let Some(err) = &m.error {
            l.note(err)
        }
        if reg.confirm == Some(n) {
            if let Some(exe) = &spec.helper {
                l.note(tr("This EXE runs with your Windows account permissions. Only run software you trust."));
                l.note(&m.package.root.join("bin").join(exe).display().to_string());
            }
            if spec.media {
                l.note(tr("Read the current track and artist"))
            }
            if spec.windows {
                l.note(tr("Move, resize or minimize the active window when you press a Layers button."))
            }
            if spec.panel == Panel::Web {
                l.note(&format!("{} · {}", tr("Websites"), spec.domains.join(", ")));
                if spec.settings.contains_key("preload") {
                    l.note(tr("Loading on hover connects to the website before you click."))
                }
            }
            l.button(&spec.name, &format!("SHA-256 · {}…", &m.package.digest[..16]), tr("Allow and enable"), Act::Mod(A::Grant(n, m.package.digest.clone())));
            l.button(tr("Keep disabled"), "", tr("Cancel"), Act::Mod(A::Cancel));
        } else if m.needs_grant() && granted {
            l.button(tr("Permissions"), "", tr("Revoke"), Act::Mod(A::Revoke(n)));
        }
        if m.active && m.id() != crate::mods::package::MUSIC && matches!(spec.placement, smooth_core::mods::Placement::Pill | smooth_core::mods::Placement::Home | smooth_core::mods::Placement::Both) {
            // A fourth shortcut may not fit in the compact header.
            l.button(&spec.name, "", tr("Open"), Act::Mod(A::Click(n)));
        }
        for (key, s) in &spec.settings {
            let label = if key == "preload" && s.label == "Load on hover" { tr("Load on hover") } else { &s.label };
            let note = match key.as_str() {
                "preload" if !m.active => tr("This preference takes effect when the mod is enabled."),
                "preload" => super::resources::preload_note(st),
                _ => "",
            };
            l.switch(label, note, m.option(key), Act::Mod(A::Option(n, key.clone())));
        }
    }
    if reg.items.is_empty() {
        l.note(tr("No mods installed"))
    }
}

fn display_number(d: &BarDisplay, i: usize) -> usize {
    d.monitor.name.strip_prefix(r"\\.\DISPLAY").and_then(|n| n.parse().ok()).unwrap_or(i + 1)
}

pub(super) fn edit_style(st: &State, change: impl Fn(&mut BarStyle) + 'static) -> Change {
    let key = st.editing_display.clone();
    Rc::new(move |cfg| change(cfg.bar.edit(key.as_deref())))
}

fn display_reset(l: &mut List) {
    let st = l.ui.st;
    let Some(key) = st.editing_display.clone() else {
        if has_displays(st) {
            l.note(tr("Shared settings apply to displays without a custom profile."));
        }
        return;
    };
    let Some((i, d)) = st.displays.iter().enumerate().find(|(_, d)| d.key == key) else { return };
    let number = display_number(d, i);
    // Keep the row height fixed when the first drag creates an override.
    if l.ui.st.cfg.bar.displays.contains_key(&key) {
        let mut label = format!("{} {number}", tr("Display"));
        if l.a.w > 520. {
            label.push_str(&format!(" · {}", tr("Custom bar and quick settings")));
        }
        l.button(&label, "", tr("Use shared settings"), Act::Open(What::Menu(Menu::ResetDisplay(key, number))));
    } else {
        l.row(tr("Changes here apply only to this display."), "", 0.);
    }
}

fn quick_reset(l: &mut List, hint: &str, change: fn(&mut BarStyle)) {
    let r = l.a.cut_top(48.).inset(0., 5.);
    if !l.dry {
        let s = l.ui.button(r, Some(g::RESTART), tr("Restore defaults"), Kind::Normal, Act::Set(edit_style(l.ui.st, change)));
        s.detail = hint.into();
        s.tip = Some(hint.into());
    }
}

fn quick_rows(l: &mut List) {
    let st = l.ui.st;
    let q = &st.edited_bar().quick;
    l.pick(
        tr("Quick settings style"),
        "",
        &[(tr("Classic"), QuickStyle::Classic), (tr("Compact view"), QuickStyle::Compact), (tr("Tiles"), QuickStyle::Glass)]
            .map(|(name, v)| (name, q.layout == v, edit_style(st, move |b| b.quick.layout = v))),
    );
    l.dimension(tr("Panel width"), BarSize::Quick);
    l.section(tr("Visible controls"));
    for item in QuickItem::CONTROLS {
        let (glyph, name) = super::quick::item_info(item);
        let on = q.shows(item);
        let hint = if item == QuickItem::Brightness { tr("Shown when this display supports brightness control") } else { "" };
        let w = l.a.w - 113.;
        let extra = if hint.is_empty() { 0. } else { l.ui.p.shared().measure(hint, 12., 400, Some(w)).1 + 4. };
        let r = l.a.cut_top(52. + extra).inset(0., 3.);
        l.record(name, hint, r);
        if l.dry {
            continue;
        }
        let ui = &mut l.ui;
        ui.tile(r, ROW_RADIUS, ui.c.card);
        let mut a = r.inset(12., 0.);
        let icon = a.cut_left(30.).center(30., 30.);
        ui.p.fill(icon, 10., if on { ui.c.accent.alpha(0.18) } else { ui.c.well });
        ui.p.icon(glyph, icon, 16., if on { ui.c.text } else { ui.c.dim });
        a.cut_left(10.);
        let size = (13.5 * w / ui.p.measure(name, 13.5, 550).max(1.)).clamp(11.5, 13.5);
        ui.text(name, rect(a.x, a.cy() - 11. - extra * 0.5, w, 22.), size, 550, if on { ui.c.text } else { ui.c.dim });
        if extra > 0. {
            ui.para(hint, rect(a.x, a.cy() + 11. - extra * 0.5, w, extra), 12., ui.c.dim);
        }
        ui.toggle(r, 12., ROW_RADIUS, on, name, Act::Set(edit_style(st, move |b| b.quick.set_visible(item, !on))));
        let s = ui.out.spots.last_mut().unwrap();
        s.preview = Some(PreviewTarget::Quick(item));
        s.detail = hint.into();
        s.tip = Some(format!("{} · {name}", if on { tr("Remove from quick settings") } else { tr("Show again") }));
    }
    quick_reset(l, tr("Reset width and controls. Keep the action order and visibility."), |b| {
        b.quick.reset_controls();
    });
}

fn quick_actions(l: &mut List) {
    let st = l.ui.st;
    let q = &st.edited_bar().quick;
    l.switch(tr("Edit tiles"), tr("Drag an action in the preview or use the arrows."), st.edit_tiles, Act::EditTiles);
    let count = q.tiles().count();
    let hidden = q.order.iter().copied().filter(|t| q.hidden.contains(t));
    for (i, tile) in q.tiles().chain(hidden).enumerate() {
        let on = i < count;
        let item = QuickItem::Action(tile);
        if i == count {
            l.section(tr("Hidden actions"));
        } else if i == 0 {
            l.section(tr("Visible immediately"));
        } else if i == q.first_count() {
            l.section(tr("Under More"));
        }
        let (glyph, name) = super::quick::tile_info(tile);
        let r = l.a.cut_top(45.).inset(0., 2.5);
        l.record(name, if on && q.layout == QuickStyle::Glass { tr("Tile size") } else { "" }, r);
        if l.dry {
            continue;
        }
        let ui = &mut l.ui;
        ui.tile(r, ROW_RADIUS, ui.c.card);
        let mut row = r.inset(10., 0.);
        ui.p.icon(glyph, row.cut_left(27.), 16., if on { ui.c.text } else { ui.c.dim });
        row.cut_left(6.);
        let toggle = Act::Set(edit_style(st, move |b| b.quick.set_visible(item, !on)));
        if on {
            ui.toggle(r, 11., ROW_RADIUS, true, name, toggle);
            let spot = ui.out.spots.last_mut().unwrap();
            spot.preview = Some(PreviewTarget::Quick(item));
            spot.tip = Some(format!("{} · {name}", tr("Remove from quick settings")));
            row.cut_right(50.);
            if q.layout == QuickStyle::Glass {
                let wide = q.wide.contains(&tile);
                let r = row.cut_right(46.).center(42., 30.);
                let s = ui.button(
                    r,
                    None,
                    if wide { "2×1" } else { "1×1" },
                    Kind::Normal,
                    Act::Set(edit_style(st, move |b| {
                        b.quick.wide.retain(|t| *t != tile);
                        if !wide {
                            b.quick.wide.push(tile);
                        }
                    })),
                );
                s.tip = Some(format!("{} · {name}", tr("Tile size")));
                s.detail = s.tip.clone().unwrap();
            }
            for (down, icon, label) in [(true, g::DOWN, tr("Move down")), (false, g::UP, tr("Move up"))] {
                let button = row.cut_right(32.).center(30., 30.);
                if (down && i + 1 < count) || (!down && i > 0) {
                    let action = edit_style(st, move |b| b.quick.move_action(tile, down));
                    let spot = ui.icon_button(button, icon, label, Act::Set(action));
                    spot.tip = Some(format!("{label} · {name}"));
                    spot.detail = name.into();
                    spot.preview = Some(PreviewTarget::Quick(item));
                }
            }
        } else {
            let width = (ui.p.measure(tr("Show again"), 12., 600) + 35.).min(row.w * 0.52);
            let mut add = row.cut_right(width).center(width, 28.);
            ui.p.fill(add, 10., ui.c.accent.alpha(0.16));
            ui.p.icon(g::ADD, add.cut_left(26.), 11., ui.c.text);
            ui.text(tr("Show again"), add, 12., 600, ui.c.text);
            let s = ui.spot(r, name, ROW_RADIUS, toggle);
            s.detail = tr("Show again").into();
            s.role = Role::Toggle(false);
        }
        let size = (13.5 * (row.w - 4.) / ui.p.measure(name, 13.5, 550).max(1.)).clamp(11.5, 13.5);
        ui.text(name, row, size, 550, if on { ui.c.text } else { ui.c.dim });
    }
    quick_reset(l, tr("Show all actions in the original order."), |b| {
        b.quick.order = QuickTile::ALL.to_vec();
        b.quick.hidden.clear();
        b.quick.wide.clear();
    });
    l.section(tr("Mod shortcuts"));
    for (i, key) in q.mod_ids.iter().enumerate() {
        let label = st.mods.find(key).filter(|m| m.active).map_or_else(|| format!("{key} · {}", tr("Off")), |m| m.package.spec.name.clone());
        if let Some(mut row) = l.row(&label, "", 114.) {
            for (step, icon, title) in [(0, g::CLOSE, tr("Remove from quick settings")), (1, g::DOWN, tr("Move down")), (-1, g::UP, tr("Move up"))] {
                let r = row.cut_right(38.).center(36., 36.);
                let Some(j) = i.checked_add_signed(step).filter(|j| *j < q.mod_ids.len()) else { continue };
                let id = key.clone();
                let act = edit_style(st, move |b| {
                    let ids = &mut b.quick.mod_ids;
                    if ids.get(i) != Some(&id) || j >= ids.len() {
                        return;
                    }
                    if i == j {
                        ids.remove(i);
                    } else {
                        ids.swap(i, j);
                    }
                });
                let tip = format!("{title} · {label}");
                l.ui.icon_button(r, icon, &tip, Act::Set(act)).tip = Some(tip.clone());
            }
        }
    }
    for m in st.mods.items.iter().filter(|m| m.active && !q.mod_ids.iter().any(|id| id == m.id())) {
        let id = m.id().to_owned();
        l.button(&m.package.spec.name, "", tr("Add shortcut"), Act::Set(edit_style(st, move |b| b.quick.mod_ids.push(id.clone()))));
    }
    l.button(tr("Reset entire menu"), tr("Restore Classic, controls and action order and remove mod shortcuts."), tr("Reset"), Act::Set(edit_style(st, |b| b.quick = QuickLayout::default())));
}

fn island_row(l: &mut List, title: &str, on: bool, bare: bool, set: impl Fn(bool, Option<bool>) -> Change) {
    if l.ui.st.edited_bar().shows(BarPart::Background) {
        l.pick(title, "", &[(tr("Hidden"), !on, set(false, None)), (tr("No background"), on && bare, set(true, Some(true))), (tr("With background"), on && !bare, set(true, Some(false)))]);
    } else {
        l.switch(title, "", on, Act::Set(set(!on, None)));
    }
}

fn island_rows(l: &mut List) {
    use smooth_core::mods::Placement;
    let st = l.ui.st;
    let bar = st.edited_bar();
    let position = l.a;
    l.pick(
        tr("Pill position"),
        "",
        &[(tr("In bar"), PillPlacement::Bar), (tr("Top centre"), PillPlacement::Top), (tr("Floating"), PillPlacement::Floating)]
            .map(|(name, v)| (name, bar.pill.placement == v, edit_style(st, move |b| b.pill.placement = v))),
    );
    if bar.pill.placement != PillPlacement::Bar {
        l.pick(
            tr("Pill visibility"),
            tr("Hold the pointer at the centre of the top edge to reveal the pill."),
            &[(tr("Always"), PillVisibility::Always), (tr("On events"), PillVisibility::Events), (tr("At the edge"), PillVisibility::Edge)]
                .map(|(name, v)| (name, bar.pill.visibility == v, edit_style(st, move |b| b.pill.visibility = v))),
        );
        l.note(tr("Drag the pill with the middle mouse button. Esc cancels the move."));
    } else {
        l.record(tr("Pill visibility"), tr("Top centre"), position);
    }
    l.note(if st.editing_display.is_some() { tr("Widget order and pinned icons are shared across displays.") } else { tr("Drag islands along the bar to arrange them.") });
    let active = |i| bar.visible(i, &st.cfg.bar.order);
    for &i in Island::ALL.iter().filter(|&&i| active(i)) {
        if i == Island::Tray && st.cfg.bar.tray_pins.is_empty() {
            continue;
        }
        let start = l.ui.out.spots.len();
        island_row(l, island_name(i), true, bar.bare_islands.contains(&i), |show, bare| {
            let key = st.editing_display.clone();
            Rc::new(move |c| {
                c.bar.set_island_for(key.as_deref(), i, show);
                let bar = c.bar.edit(key.as_deref());
                if let Some(plain) = bare {
                    bar.bare_islands.retain(|v| *v != i);
                    if plain {
                        bar.bare_islands.push(i);
                    }
                }
            })
        });
        l.link(start, PreviewTarget::Capsule(i));
    }
    let mut hidden = Island::ALL.iter().copied().filter(|&i| !active(i) && (i != Island::Tray || !st.cfg.bar.tray_pins.is_empty())).peekable();
    if hidden.peek().is_some() {
        l.section(tr("Hidden capsules"));
        for i in hidden {
            let key = st.editing_display.clone();
            l.button(island_name(i), "", tr("Show again"), Act::Set(Rc::new(move |cfg| cfg.bar.set_island_for(key.as_deref(), i, true))));
        }
    }
    if st.editing_display.is_none() {
        l.button(tr("Tray icons"), "", tr("Choose"), Act::Open(What::Quick(Quick::Tray)));
    }
    let mods = || st.mods.items.iter().filter(|m| m.active && m.id() != crate::mods::package::MUSIC && m.package.spec.placement != Placement::Home);
    if mods().next().is_some() {
        l.section(tr("Mods"));
        let standalone = |p| matches!(p, Placement::Left | Placement::Right);
        if mods().any(|m| standalone(m.package.spec.placement)) {
            l.parts(&[(BarPart::ModLabels, tr("Mod labels"))]);
        }
        for m in mods() {
            let id = m.id().to_owned();
            let on = !bar.hidden_mods.contains(&id);
            let set = |show: bool, bare: Option<bool>| -> Change {
                let id = id.clone();
                edit_style(st, move |bar| {
                    bar.hidden_mods.retain(|v| *v != id);
                    if !show {
                        bar.hidden_mods.push(id.clone());
                    }
                    if let Some(plain) = bare {
                        bar.bare_mods.retain(|v| *v != id);
                        if plain {
                            bar.bare_mods.push(id.clone());
                        }
                    }
                })
            };
            if standalone(m.package.spec.placement) {
                let start = l.ui.out.spots.len();
                island_row(l, &m.package.spec.name, on, bar.bare_mods.contains(&id), set);
                l.link(start, PreviewTarget::Capsule(Island::Mod(m.slot)));
            } else {
                l.switch(&m.package.spec.name, "", on, Act::Set(set(!on, None)));
            }
        }
    }
}

fn detail_rows(l: &mut List) {
    use BarPart as B;
    let st = l.ui.st;
    let bar = st.edited_bar();
    let visible = |i| bar.visible(i, &st.cfg.bar.order);
    for i in [Island::Status, Island::Pill, Island::Apps].into_iter().filter(|&i| !visible(i)) {
        let key = st.editing_display.clone();
        let top = l.a.y;
        l.button(island_name(i), tr("Hidden from the bar"), tr("Show again"), Act::Set(Rc::new(move |cfg| cfg.bar.set_island_for(key.as_deref(), i, true))));
        if l.index.is_some() {
            let r = rect(0., top, l.a.w, l.a.y - top).inset(0., 3.);
            let controls = match i {
                Island::Status => &["Time", "Date", "Keyboard layout", "Network", "Volume", "Battery", "Weather icon"][..],
                Island::Pill => &["Current track", "Album cover", "Track title and artist", "Equalizer", "Greeting", "Timer", "Next event"],
                _ => &["Start", "Pinned apps", "Running apps", "Window indicators", "Window previews"],
            };
            for title in controls {
                l.record(tr(title), tr("Hidden from the bar"), r);
            }
        }
    }
    if visible(Island::Apps) {
        let start = l.ui.out.spots.len();
        preview::capsule_section(l, Island::Apps);
        l.parts(&[
            (B::Start, tr("Start")),
            (B::Divider, tr("Divider")),
            (B::Pinned, tr("Pinned apps")),
            (B::Running, tr("Running apps")),
            (B::Indicators, tr("Window indicators")),
            (B::Previews, tr("Window previews")),
        ]);
        l.link(start, PreviewTarget::Capsule(Island::Apps));
    }
    if visible(Island::Status) {
        let start = l.ui.out.spots.len();
        preview::capsule_section(l, Island::Status);
        l.note(tr("The clock opens Today. Network, sound and battery open quick settings."));
        l.parts(&[
            (B::Clock, tr("Time")),
            (B::Date, tr("Date")),
            (B::Language, tr("Keyboard layout")),
            (B::Network, tr("Network")),
            (B::Volume, tr("Volume")),
            (B::Battery, tr("Battery")),
            (B::Charge, tr("Battery percentage")),
            (B::Weather, tr("Weather icon")),
            (B::Temperature, tr("Temperature")),
            (B::Microphone, tr("Microphone")),
            (B::Camera, tr("Camera")),
        ]);
        l.link(start, PreviewTarget::Capsule(Island::Status));
    }
    if visible(Island::Pill) {
        let start = l.ui.out.spots.len();
        preview::capsule_section(l, Island::Pill);
        l.parts(&[(B::Greeting, tr("Greeting")), (B::Timer, tr("Timer")), (B::VolumePopup, tr("Volume popup")), (B::Event, tr("Next event")), (B::Agents, "T3 Code")]);
        l.button(tr("Notifications"), "", tr("Open"), Act::Open(What::Settings(Page::Alerts)));
        l.section(tr("Music in the pill"));
        if st.mods.music() {
            l.style_switch(tr("Yandex Music star"), "", bar.music_star, |b| b.music_star ^= true);
        }
        l.style_switch(tr("Current track"), tr("Turn off to hide the cover, title and equalizer together"), bar.show_track, |b| b.show_track ^= true);
        if bar.show_track {
            l.style_switch(tr("Track title and artist"), "", bar.track_title, |b| b.track_title ^= true);
            l.style_switch(tr("Album cover"), "", bar.track_cover, |b| b.track_cover ^= true);
            l.style_switch(tr("Equalizer"), "", bar.track_wave, |b| b.track_wave ^= true);
        } else {
            let top = l.a.y;
            let hint = tr("Enable the current track to show music controls.");
            l.button(tr("Equalizer"), hint, tr("Show track"), Act::Set(edit_style(st, |b| b.show_track = true)));
            let r = rect(0., top, l.a.w, l.a.y - top).inset(0., 3.);
            for title in [tr("Album cover"), tr("Track title and artist")] {
                l.record(title, hint, r);
            }
        }
        l.link(start, PreviewTarget::Capsule(Island::Pill));
    }
    for (i, parts) in [
        (Island::Memory, &[(B::MemoryGauge, tr("Gauge")), (B::MemoryPercent, tr("Percentage")), (B::MemoryAmount, tr("Used memory"))][..]),
        (Island::Cpu, &[(B::CpuIcon, tr("Icon")), (B::CpuValue, tr("Percentage")), (B::CpuChart, tr("Chart"))][..]),
        (Island::Disk, &[(B::DiskGauge, tr("Gauge")), (B::DiskValue, tr("Value"))][..]),
        (Island::Network, &[(B::Download, tr("Download")), (B::Upload, tr("Upload"))][..]),
        (Island::Github, &[(B::GithubIcon, tr("Icon")), (B::GithubCount, tr("Today")), (B::GithubChart, tr("Chart"))][..]),
        (Island::ScreenTime, &[(B::RecentApps, tr("App icons")), (B::ScreenTotal, tr("Total time"))][..]),
    ] {
        if visible(i) {
            let start = l.ui.out.spots.len();
            preview::capsule_section(l, i);
            l.parts(parts);
            l.link(start, PreviewTarget::Capsule(i));
        }
    }
    if visible(Island::Disk) {
        l.pick(
            tr("On the disk island"),
            "",
            &[(tr("Free space"), DiskShows::Free), (tr("Activity"), DiskShows::Activity)].map(|(name, value)| (name, bar.disk == value, edit_style(st, move |b| b.disk = value))),
        );
    }
    if visible(Island::Ai) {
        l.button(tr("AI limits"), "", tr("Open"), Act::Open(What::Settings(Page::Ai)));
    }
    l.note(tr("Enable a widget to edit its details."));
}

fn rows(l: &mut List, p: Page) {
    let st = l.ui.st;
    let cfg = &st.cfg;
    match p {
        Page::Overview => overview::draw(l),
        Page::Resources => {
            use super::resources;
            let area = l.a.cut_top(resources::height(l.a.w));
            for (mode, card) in resources::cards(area) {
                l.record(resources::label(mode), tr("GPU, VRAM, CPU, RAM, FPS and WebView2 preload"), card);
            }
            if !l.dry {
                resources::draw(l.ui, area);
            }
        }
        Page::Mods => mod_rows(l),
        Page::Spaces => space_rows(l),
        Page::Quick => {
            display_reset(l);
            quick_rows(l);
        }
        Page::QuickActions => {
            display_reset(l);
            quick_actions(l);
        }
        Page::General => {
            l.section(tr("Interface"));
            l.pick(tr("Language"), "", picks!(cfg.general.language, general.language; tr("Automatic") => Lang::Auto, "English" => Lang::En, "Polski" => Lang::Pl, "Русский" => Lang::Ru));
            l.field(tr("What to call you"), "", Field::Name, st.user.split(' ').next().unwrap_or(""));
            l.pick(
                tr("Interface size"),
                "",
                picks!(cfg.general.size, general.size; tr("Small") => Size::Small, tr("Normal") => Size::Normal, tr("Large") => Size::Large, tr("Larger") => Size::Larger),
            );
            l.section(tr("Date and time"));
            l.pick(tr("Clock"), "", picks!(cfg.general.clock, general.clock; tr("Automatic") => Clock::Auto, tr("24 h") => Clock::H24, tr("12 h") => Clock::H12));
            l.pick(
                tr("Date format"),
                "",
                picks!(cfg.general.date_style, general.date_style; tr("Weekday") => DateStyle::Weekday, "DD/MM/YY" => DateStyle::DayMonth, "MM/DD/YY" => DateStyle::MonthDay),
            );
            l.toggle(tr("Week starts on Monday"), "", cfg.general.week_starts_monday, |c| c.general.week_starts_monday ^= true);
        }
        Page::Startup => {
            l.section(tr("Startup"));
            l.button(tr("Setup wizard"), tr("Choose a theme, panel size and Windows shortcuts."), tr("Open"), Act::Open(What::Welcome(SetupStep::Intro)));
            l.toggle(tr("Startup sounds"), "", cfg.general.startup_sound, |c| c.general.startup_sound ^= true);
            l.switch(tr("Start with Windows"), "", st.autostart, Act::Autostart(!st.autostart));
            l.section("Windows");
            l.toggle(tr("Replace the taskbar"), tr("The Windows taskbar hides while this runs"), cfg.general.replace_taskbar, |c| c.general.replace_taskbar ^= true);
            l.toggle(tr("Step aside for games"), tr("Hide the bar and release shortcuts in full-screen games. Win can still open Start in CS2"), cfg.games.step_aside, |c| c.games.step_aside ^= true);
        }
        Page::Look => {
            appearance(l);
            l.field(tr("Typeface"), tr("Installed font name or leave blank for the default"), Field::Font, "Onest");
            l.toggle(tr("Colour from the album cover"), "", cfg.look.album_colour, |c| c.look.album_colour ^= true);
        }
        Page::Effects => effects(l),
        Page::Motion => {
            l.toggle(tr("Interface animations"), "", cfg.look.animations, |c| c.look.animations ^= true);
            let rate = if st.animations() { format!("{:.0} {}", st.glass_rate(l.ui.ctx.monitor), tr("Hz")) } else { tr("Off").into() };
            l.pick(
                tr("Glass frame rate"),
                &rate,
                picks!(cfg.look.frame_rate, look.frame_rate; tr("60 Hz") => FrameRate::Fixed60, "1/4" => FrameRate::Quarter, "1/2" => FrameRate::Half, tr("Full") => FrameRate::Full),
            );
            l.pick(tr("Character"), "", picks!(cfg.look.style, look.style; tr("Springy") => MotionStyle::Springy, tr("Calm") => MotionStyle::Calm));
            l.pick(tr("Speed"), "", picks!(cfg.look.speed, look.speed; tr("Relaxed") => MotionSpeed::Relaxed, tr("Normal") => MotionSpeed::Normal, tr("Snappy") => MotionSpeed::Snappy));
            l.toggle(tr("Scroll long titles"), "", cfg.look.marquee, |c| c.look.marquee ^= true);
            if !st.look.animations {
                l.note(tr("Animation effects are switched off in Windows, so everything appears at once here too."));
            }
        }
        Page::Bar | Page::BarIslands | Page::BarDetails => {
            display_reset(l);
            let bar = st.edited_bar();
            if p == Page::Bar {
                l.section(tr("Panel and icons"));
                l.dimension(tr("Bar width"), BarSize::Span);
                l.dimension(tr("App group width"), BarSize::Apps);
                l.dimension(tr("Bar height"), BarSize::Height);
                l.dimension(tr("App icon size"), BarSize::Icon);
                l.shortcut(tr("Start icon"), tr("These options apply to all displays."), tr("Start and search"), Page::Search);
                l.pick(tr("Place on the screen"), "", &[(tr("Bottom"), Edge::Bottom), (tr("Top"), Edge::Top)].map(|(label, edge)| (label, bar.edge == edge, edit_style(st, move |b| b.edge = edge))));
            }
            if p == Page::Bar {
                l.section(tr("Display options"));
            }
            let mode_top = l.a.y;
            if p == Page::Bar || bar.icons_only {
                l.style_switch(tr("Icons only"), tr("Show only app icons. Turn off to restore your layout."), bar.icons_only, |b| b.icons_only ^= true);
            }
            if !bar.icons_only {
                if p == Page::BarIslands {
                    return island_rows(l);
                }
                if p == Page::BarDetails {
                    return detail_rows(l);
                }
                l.parts(&[(BarPart::Background, tr("Bar background")), (BarPart::Shadow, tr("Shadow"))]);
            } else if p != Page::Bar {
                let r = rect(0., mode_top, l.a.w, l.a.y - mode_top).inset(0., 3.);
                if p == Page::BarIslands {
                    l.record(tr("Pill position"), tr("Icons only"), r);
                    l.record(tr("Pill visibility"), tr("Icons only"), r);
                    for &i in Island::ALL {
                        l.record(island_name(i), tr("Icons only"), r);
                    }
                } else {
                    for title in [tr("Equalizer"), tr("Current track"), tr("Date"), tr("Time"), tr("Album cover"), tr("Track title and artist")] {
                        l.record(title, tr("Icons only"), r);
                    }
                }
                return;
            }
            l.style_switch(tr("Magnify icons"), "", bar.magnify, |b| b.magnify ^= true);
            if !bar.icons_only {
                l.style_switch(tr("Show names while pointing"), "", bar.labels, |b| b.labels ^= true);
            }
            l.button(
                tr("Size"),
                tr("Resets bar width, app group width, bar height and icon size."),
                tr("Restore defaults"),
                Act::Set(edit_style(st, |bar| {
                    let default = BarStyle::default();
                    for size in [BarSize::Span, BarSize::Apps, BarSize::Height, BarSize::Icon] {
                        size.set(bar, size.get(&default));
                    }
                })),
            );
            l.note(tr("Open layers.exe again to reach Settings even with an empty bar."));
        }
        Page::Displays => {
            l.note(tr("Choose where Layers is visible. Set the size and widgets for each display on their own tabs."));
            let enabled = st.displays.iter().filter(|d| d.enabled).count();
            if st.displays.len() > 1 {
                l.section(tr("Show the bar on"));
                let keys: Rc<Vec<_>> = Rc::new(st.displays.iter().map(|d| d.key.clone()).collect());
                for (i, display) in st.displays.iter().enumerate() {
                    let m = &display.monitor;
                    let number = display_number(display, i);
                    let mut title = format!("{} {number}   ·   {} × {}", tr("Display"), m.w, m.h);
                    if m.primary {
                        title.push_str(&format!("   ·   {}", tr("Primary display")));
                    }
                    if display.enabled && enabled == 1 {
                        if let Some(q) = l.row(&title, tr("Turn on another display before hiding this bar."), 44.0) {
                            l.ui.p.icon(g::CHECK, rect(q.right() - 42.0, q.y, 42.0, q.h), 15.0, l.ui.c.accent);
                        }
                    } else {
                        let keys = keys.clone();
                        l.switch(&title, "", display.enabled, Act::Set(Rc::new(move |c| c.bar.toggle_screen(&keys, i))));
                    }
                }
            } else {
                l.section(tr("Displays"));
                l.toggle(tr("On every screen"), "", cfg.bar.all_screens && cfg.bar.hidden_monitors.is_empty(), |c| {
                    c.bar.all_screens = !c.bar.all_screens || !c.bar.hidden_monitors.is_empty();
                    c.bar.hidden_monitors.clear();
                });
            }
            if enabled > 1 {
                l.pick(
                    tr("Open apps"),
                    tr("On the bar of each screen"),
                    picks!(cfg.bar.apps_on, bar.apps_on; tr("All") => AppsOn::Everywhere, tr("All on main") => AppsOn::MainAndOwn, tr("Only its own") => AppsOn::Own),
                );
            }
        }
        Page::BarBehavior => {
            l.note(tr("These options apply to all displays."));
            l.note(tr("Drag settings or a widget with the middle mouse button. Release with Shift to keep it behind windows. Right-click to change layers."));
            l.toggle(tr("Floating panels"), tr("Open panels without moving the icons on the bar"), cfg.bar.floating_panels, |c| c.bar.floating_panels ^= true);
            l.pick(
                tr("Hide by itself"),
                tr("Touch the edge of the screen to bring it back"),
                picks!(cfg.bar.hide, bar.hide; tr("Never") => Hide::Never, tr("When in the way") => Hide::Covered, tr("Always") => Hide::Always),
            );
            match cfg.bar.hide {
                Hide::Never => l.toggle(tr("Keep space for the bar"), tr("Maximised windows end above it"), cfg.bar.reserve_space, |c| c.bar.reserve_space ^= true),
                Hide::Covered => l.note(tr("The bar leaves while a window reaches it. The pill still comes out for notifications, codes and the volume.")),
                Hide::Always => l.note(tr("The pill still comes out for notifications, codes and the volume.")),
            }
            l.section(tr("Apps"));
            l.toggle(tr("Middle-click to close an app"), tr("Closes all its windows instead of opening a new one"), cfg.bar.middle_click_closes, |c| c.bar.middle_click_closes ^= true);
            for id in &cfg.bar.hidden_apps {
                let k = id.clone();
                l.button(&st.app_name(id), tr("Hidden from the bar"), tr("Show again"), Act::Set(Rc::new(move |c| c.bar.hidden_apps.retain(|x| *x != k))));
            }
        }
        Page::Home => {
            l.section(tr("What to show in Today"));
            let h = &cfg.home;
            let choices: Vec<Pick> = [(Tab::Stash, tr("Stash"), h.stash), (Tab::Todo, tr("To do"), h.todo), (Tab::Notes, tr("Notifications"), h.notifications)]
                .into_iter()
                .filter(|i| i.2)
                .map(|(tab, name, _)| (name, Some(tab) == h.first_tab(), Rc::new(move |c: &mut Config| c.home.start_tab = tab) as Change))
                .collect();
            if !choices.is_empty() {
                l.pick(tr("Open on tab"), "", &choices);
            }
            let history = if cfg.feeds.clipboard { tr("Clipboard history is on") } else { tr("Clipboard history is off") };
            let mut toggle = |name, hint, on, change: fn(&mut Config)| {
                let start = l.ui.out.spots.len();
                l.toggle(tr(name), hint, on, change);
                l.link(start, PreviewTarget::Today(name));
            };
            toggle("Music", "", h.media, |c| c.home.media ^= true);
            toggle("Timer and focus", "", h.timer, |c| c.home.timer ^= true);
            toggle("Show clipboard tab", history, h.stash, |c| c.home.stash ^= true);
            toggle("To do", "", h.todo, |c| c.home.todo ^= true);
            toggle("Notifications", "", h.notifications, |c| c.home.notifications ^= true);
            toggle("Calendar", "", h.calendar, |c| c.home.calendar ^= true);
            l.shortcut(tr("Clipboard history"), "", tr("Privacy"), Page::Privacy);
            l.shortcut(tr("Greeting"), "", tr("Language and time"), Page::General);
            l.section(tr("Focus"));
            l.pick(tr("Length"), "", picks!(cfg.home.focus_minutes, home.focus_minutes; "15" => 15, "25" => 25, "45" => 45, "60" => 60, "90" => 90));
        }
        Page::Search => {
            let title = tr("Start icon");
            let r = l.a.cut_top(76.).inset(0., 3.);
            l.record(title, tr("Prism"), r);
            l.note(tr("These options apply to all displays."));
            if !l.dry {
                let ui = &mut l.ui;
                for ((icon, label), mut cell) in [(StartIcon::Layers, "Layers"), (StartIcon::Prism, tr("Prism"))].into_iter().zip(r.columns(2, 8.)) {
                    let on = icon == cfg.look.start_icon;
                    ui.tile(cell, ROW_RADIUS, if on { ui.c.accent.alpha(0.18) } else { ui.c.card });
                    if on {
                        ui.p.stroke(cell, ROW_RADIUS, 1.5, ui.c.accent);
                        ui.p.icon(g::CHECK, rect(cell.right() - 34., cell.y, 26., cell.h), 13., ui.c.accent);
                    }
                    let spot = ui.spot(cell, label, ROW_RADIUS, Act::Set(Rc::new(move |cfg| cfg.look.start_icon = icon)));
                    spot.role = Role::Radio(on);
                    spot.detail = title.into();
                    let compact = cell.w < 210.;
                    let size = if compact { 32. } else { 42. };
                    crate::brand::start(ui.p, cell.cut_left(size + 20.).center(size, size), st, icon);
                    cell.cut_right(if on { 32. } else { 6. });
                    if !compact {
                        ui.text(title, cell.offset(0., -11.), 12., 400, ui.c.dim);
                    }
                    ui.text(label, cell.offset(0., if compact { 0. } else { 10. }), 14., 600, ui.c.text);
                }
            }
            l.section(tr("Search"));
            l.pick(
                tr("Search the web with"),
                "",
                picks!(cfg.search.engine, search.engine; "Google" => Engine::Google, "DuckDuckGo" => Engine::DuckDuckGo, "Bing" => Engine::Bing, "Brave" => Engine::Brave),
            );
            l.toggle(tr("Find files"), tr("Uses the index Windows already keeps"), cfg.search.files, |c| c.search.files ^= true);
            l.section(tr("Start"));
            l.toggle(tr("Show recent files"), "", cfg.search.recent, |c| c.search.recent ^= true);
            l.toggle(tr("Show all apps"), tr("Without them only the pinned ones; search still finds everything"), cfg.search.all_apps, |c| c.search.all_apps ^= true);
            l.section(tr("Good to know"));
            l.note(tr("Type a sum to calculate it, “timer 10” to start a timer, “yt”, “gh”, “wiki” or “maps” and a few words to search there."));
        }
        Page::Alerts => {
            l.section(tr("Notifications"));
            l.toggle(tr("Do not disturb"), tr("New ones wait quietly in the home panel"), cfg.alerts.do_not_disturb, |c| c.alerts.do_not_disturb ^= true);
            l.toggle(tr("Show in the pill"), "", cfg.alerts.in_pill, |c| c.alerts.in_pill ^= true);
            l.pick(tr("For how long"), "", picks!(cfg.alerts.seconds, alerts.seconds; tr("4 s") => 4, tr("6 s") => 6, tr("10 s") => 10, tr("20 s") => 20));
            l.toggle(tr("Offer login codes"), tr("A code from a message is one click from the clipboard"), cfg.alerts.codes, |c| c.alerts.codes ^= true);
            l.toggle(tr("Screenshots"), tr("They wait in the pill for a moment, to be dragged where you need them"), cfg.alerts.shots, |c| c.alerts.shots ^= true);
            l.section("T3 Code");
            l.pick(
                tr("Agents"),
                if st.found.t3.is_some() { tr("The pill tells, a click opens the thread") } else { tr("T3 Code is not on this computer") },
                picks!(cfg.alerts.agents, alerts.agents; tr("Off") => Agents::Off, tr("When needed") => Agents::Needed, tr("Also when done") => Agents::All),
            );
            l.section(tr("From other programs"));
            for id in &cfg.alerts.muted {
                let k = id.clone();
                l.button(&st.app_name(id), tr("Muted"), tr("Unmute"), Act::Set(Rc::new(move |c| c.alerts.muted.retain(|x| *x != k))));
            }
            if st.notes_denied {
                l.button(tr("Windows is not sharing notifications"), tr("Allow access in Windows settings"), tr("Open settings"), Act::Url("ms-settings:privacy-notifications".into()));
            }
            l.button(tr("Windows shows its own banners too"), tr("You can switch them off there"), tr("Open settings"), Act::Url("ms-settings:notifications".into()));
        }
        Page::Keys => {
            l.section(tr("Taken over from Windows"));
            l.toggle(tr("Windows key"), tr("Start, Win+1–9, Win+A, Win+B, Win+S"), cfg.general.win_key, |c| c.general.win_key ^= true);
            l.toggle("Alt+Tab", tr("Live window switcher; type to filter, Del closes"), cfg.general.alt_tab, |c| c.general.alt_tab ^= true);
            l.toggle(tr("Volume keys"), tr("The pill shows the volume instead of the Windows bubble"), cfg.general.media_keys, |c| c.general.media_keys ^= true);
            l.toggle(
                "Win+V",
                if cfg.feeds.clipboard { tr("What you copied, with pictures and a search") } else { tr("Needs “Remember what I copy”, under Privacy") },
                cfg.general.clips_key,
                |c| c.general.clips_key ^= true,
            );
            if !cfg.feeds.clipboard {
                l.shortcut(tr("Clipboard history"), "", tr("Privacy"), Page::Privacy);
            }
            if l.index.is_some() {
                return; // The keyboard reference duplicates the settings above.
            }
            l.section(tr("All shortcuts"));
            for (k, t) in [
                ("Win", tr("Start and search")),
                ("Win + 1…9", tr("Open or switch to an app on the bar")),
                ("Win + Shift + 1…9", tr("New window of that app")),
                ("Win + A", tr("Quick settings")),
                ("Win + B", tr("Apps in the background")),
                ("Win + V", tr("What you copied")),
                ("Alt + Tab", tr("Switch windows")),
                ("Ctrl + ↵", tr("Open a result as administrator")),
                ("Esc", tr("Close")),
            ] {
                if let Some(q) = l.row(t, "", 190.0) {
                    let w = l.ui.p.measure(k, 12.5, 600) + 20.0;
                    let r = rect(q.right() - w, q.cy() - 13.0, w, 26.0);
                    l.ui.p.fill(r, 8.0, l.ui.c.track);
                    l.ui.center(k, r, 12.5, 600, l.ui.c.dim);
                }
            }
            l.note(tr("While a window that runs as administrator is in front, Windows keeps these keys to itself."));
        }
        Page::Ai => {
            l.section(tr("Where the numbers come from"));
            match st.found.t3 {
                Some(n) => {
                    let sub = format!(
                        "{} {}",
                        tr("Found:"),
                        plural(
                            n as u64,
                            "account with limits",
                            "accounts with limits",
                            ["konto z limitami", "konta z limitami", "kont z limitami"],
                            ["аккаунт с лимитами", "аккаунта с лимитами", "аккаунтов с лимитами"]
                        )
                    );
                    l.toggle("T3 Code", &sub, cfg.ai.t3, |c| c.ai.t3 ^= true)
                }
                None => {
                    l.row("T3 Code", tr("Not on this PC. It knows the limits of all accounts you use in it"), 0.0);
                }
            }
            if st.claude_ready {
                l.row("Claude Code", tr("Connected: limits update while you use it"), 0.0);
            } else {
                l.button("Claude Code", tr("Reads your limits from its status line, never your account"), tr("Connect"), Act::ClaudeSetup);
            }
            l.toggle("Codex", tr("Reads what it writes down on this PC"), cfg.ai.codex, |c| c.ai.codex ^= true);
            for (i, s) in cfg.ai.sources.iter().enumerate() {
                let name = if s.starts_with("https://") { short_url(s) } else { smooth_platform::util::file_stem(s) };
                let sub = match st.found.own.get(i) {
                    Some(0) => tr("No limits in there").to_string(),
                    Some(n) => plural(
                        *n as u64,
                        "account with limits",
                        "accounts with limits",
                        ["konto z limitami", "konta z limitami", "kont z limitami"],
                        ["аккаунт с лимитами", "аккаунта с лимитами", "аккаунтов с лимитами"],
                    ),
                    None => String::new(),
                };
                let gone = s.clone();
                l.button(&name, &sub, tr("Remove"), Act::Set(Rc::new(move |c| c.ai.sources.retain(|x| *x != gone))));
            }
            l.field(tr("Something else"), tr("A JSON file or an https:// address"), Field::Limits, "C:\\…\\limits.json");
            l.button(tr("Example of such a file"), tr("Any program or script can write one"), tr("Copy"), Act::Copy(EXAMPLE.into()));
            if !st.accounts.is_empty() {
                l.section(tr("Accounts"));
                for (p, seat) in st.accounts.iter().zip(seats(&cfg.ai, &st.accounts)) {
                    let used = p.main(cfg.ai.number, utc(st)).map_or(String::new(), |w| limit(&cfg.ai, w.used));
                    let sub = if p.maker == p.name { used } else { format!("{}, {used}", p.maker) };
                    let to = |s: Seat| -> Change {
                        let id = p.id.clone();
                        Rc::new(move |c: &mut Config| {
                            c.ai.accounts.insert(id.clone(), s);
                        })
                    };
                    l.pick(&p.name, &sub, &[(tr("On the bar"), Seat::Bar), (tr("In the panel"), Seat::Panel), (tr("Hidden"), Seat::Hidden)].map(|(n, s)| (n, seat == s, to(s))));
                }
            }
            l.section(tr("On the bar"));
            l.pick(
                tr("How much to show"),
                tr("A click always shows everything"),
                picks!(cfg.ai.detail, ai.detail; tr("Only rings") => Detail::Rings, tr("Numbers") => Detail::Numbers, tr("Names too") => Detail::Names),
            );
            l.pick(tr("Numbers and rings show"), "", picks!(cfg.ai.count, ai.count; tr("What is left") => Count::Left, tr("What is used") => Count::Used));
            l.pick(tr("Which limit"), "", picks!(cfg.ai.number, ai.number; tr("The most used") => Number::Fullest, tr("Session") => Number::Session, tr("Week") => Number::Week));
            let on = cfg.bar.shows_island(Island::Ai);
            if !cfg.bar.icons_only {
                l.switch(tr("Show this island"), "", on, Act::Set(Rc::new(move |c| c.bar.set_island(Island::Ai, !on))));
            }
            l.section(tr("Notifications"));
            l.toggle(tr("Tell me about my limits"), tr("When one is nearly used up, and when it is back"), cfg.ai.warn, |c| c.ai.warn ^= true);
        }
        Page::Feeds => {
            l.section(tr("Weather"));
            match &cfg.weather.town {
                Some(t) => l.button(&t.name, &t.region, tr("Remove"), Act::Set(Rc::new(|c| c.weather.town = None))),
                None => {
                    l.field(tr("Town"), tr("Weather comes from Open-Meteo once you choose one"), Field::Town, tr("Search for a town"));
                    for t in st.towns.iter().take(6) {
                        l.button(&t.name, &t.region, tr("Choose"), Act::Town(t.clone()));
                    }
                }
            }
            l.pick(tr("Units"), "", picks!(cfg.weather.units, weather.units; "°C" => Units::Celsius, "°F" => Units::Fahrenheit));
            l.section(tr("Calendars"));
            for (i, u) in cfg.feeds.calendars.iter().enumerate() {
                l.button(
                    &short_url(u),
                    tr("Refreshes every half hour"),
                    tr("Remove"),
                    Act::Set(Rc::new(move |c| {
                        if i < c.feeds.calendars.len() {
                            c.feeds.calendars.remove(i);
                        }
                    })),
                );
            }
            l.field(tr("Add a calendar"), tr("Private .ics address from Google, Outlook or Apple"), Field::Calendar, "https://…");
            l.section(tr("Accounts"));
            l.field("GitHub", tr("Shows public contributions of this user"), Field::Github, tr("User name"));
        }
        Page::Privacy => {
            l.section(tr("What stays here"));
            l.note(tr("Layers stores its own settings, notes and clipboard history on this PC."));
            l.toggle(tr("Remember what I copy"), tr("Passwords from password managers are always skipped"), cfg.feeds.clipboard, |c| c.feeds.clipboard ^= true);
            l.note(tr("Login codes from messages are saved only if you pin them."));
            l.section(tr("What goes online"));
            l.note(tr("Yandex Music connects to Yandex. Layers checks GitHub for updates when enabled. Other online features use the services you enable in Settings."));
            l.button(tr("Your data"), "", tr("Open folder"), Act::Url(smooth_platform::util::data_dir().to_string_lossy().into_owned()));
        }
        Page::About => {
            l.section(smooth_core::APP);
            let u = &st.update;
            let title = format!("{} {}", tr("Version"), Version::own());
            let last = || u.looked.map_or(String::new(), |t| format!("{} {}", tr("looked at"), st.clock(minutes(t))));
            match (&u.stage, u.newer()) {
                (Stage::Fetching(_), _) => drop(l.row(&title, tr("Fetching the new version"), 0.0)),
                (Stage::Ready, _) => drop(l.row(&title, tr("Starting it"), 0.0)),
                (Stage::Looking, _) => drop(l.row(&title, tr("Looking for a new version…"), 0.0)),
                (Stage::Downloaded, Some(r)) => l.button(&title, &tr("Layers {} will install on next launch").replace("{}", &r.version.to_string()), tr("See what is new"), Act::Open(What::Update)),
                (Stage::Failed(e), Some(_)) => l.button(&title, e, tr("See what is new"), Act::Open(What::Update)),
                (_, Some(r)) => l.button(&title, &tr("Layers {} is here").replace("{}", &r.version.to_string()), tr("See what is new"), Act::Open(What::Update)),
                (Stage::Failed(e), _) => l.button(&title, e, tr("Look again"), Act::LookForUpdate),
                (_, None) if u.looked.is_some() => l.button(&title, &format!("{} · {}", tr("This is the newest version"), last()), tr("Look again"), Act::LookForUpdate),
                (_, None) => l.button(&title, "", tr("Look for a new one"), Act::LookForUpdate),
            }
            l.toggle(tr("Look for new versions"), tr("Checks GitHub every six hours"), cfg.general.updates, |c| c.general.updates ^= true);
            if cfg.general.updates {
                l.toggle(tr("Install updates automatically"), tr("Downloads in the background and installs on the next launch"), cfg.general.auto_update, |c| c.general.auto_update ^= true);
            }
            l.note(tr("Free software under the GPL 3.0 licence. An independent project, not connected with Microsoft."));
            l.button(tr("Quit"), tr("The Windows taskbar comes back at once"), tr("Quit"), Act::Quit);
        }
    }
}

fn space_rows(l: &mut List) {
    let st = l.ui.st;
    l.toggle(tr("Workspace shortcuts"), tr("Alt+1 to Alt+9 restores a saved workspace"), st.cfg.general.space_keys, |c| c.general.space_keys ^= true);
    l.section(tr("Saved workspaces"));
    if st.cfg.spaces.len() < 9 {
        let width = (l.a.w * 0.6).min(320.);
        let title = tr("Save current layout");
        if let Some(mut r) = l.row(title, tr("Remember visible windows and their positions on each display"), width) {
            let mut r = r.cut_right(width);
            let label = tr("Save");
            let w = l.ui.p.measure(label, 13., 600) + 22.;
            let save = r.cut_right(w);
            r.cut_right(6.);
            l.ui.field(r.center(r.w, 34.), Field::SpaceName, tr("Workspace name"), None, 13.);
            l.ui.button(save.center(w, 34.), None, label, Kind::Primary, Act::Submit(Field::SpaceName));
        }
    }
    for (i, space) in st.cfg.spaces.iter().enumerate() {
        let shortcut = if st.cfg.general.space_keys { format!("Alt+{}", i + 1) } else { String::new() };
        if let Some(mut r) = l.row(&space.name, &shortcut, 118.) {
            let mut buttons = r.cut_right(118.);
            l.ui.icon_button(buttons.cut_right(28.).center(28., 30.), g::DELETE, tr("Delete"), Act::RemoveSpace(i));
            l.ui.button(buttons.center(buttons.w - 6., 32.), None, tr("Open"), Kind::Normal, Act::OpenSpace(i));
        }
    }
}

/// Limits from anywhere, in the format of `usage::own`.
const EXAMPLE: &str = r#"{"name": "Budget", "windows": [{"label": "Tokens", "used": 40, "of": 200, "resets_at": "2027-02-01", "minutes": 43200}]}"#;

/// The first four controls share one surface. Stack the control under its
/// label on narrow displays so the colour targets never sit on top of text.
fn look_row(l: &mut List, title: &str, divider: bool, extra: Option<(&str, &str)>) -> Option<Rect> {
    let narrow = l.a.w < 480.0;
    let mut row = l.a.cut_top(if narrow { 84.0 } else { 54.0 }).inset(5.0, 0.0);
    l.record(title, "", row);
    if let Some((title, hint)) = extra {
        l.record(title, hint, row);
    }
    if l.dry {
        return None;
    }
    let ui = &l.ui;
    if divider {
        ui.p.fill(rect(row.x, row.y, row.w, 1.0), 0.0, ui.c.line);
    }
    let (label, control) = if narrow {
        row.cut_top(4.0);
        (row.cut_top(27.0), row)
    } else {
        let control = row.cut_right((row.w * 0.61).min(348.0));
        (row, control)
    };
    ui.text(title, label, 15.0, 520, ui.c.text);
    Some(control.center(control.w, 40.0))
}

fn glass_adjustments(l: &mut List, tint: f32, refraction: f32) {
    let stacked = l.a.w < 380.;
    let r = l.a.cut_top(if stacked { 146. } else { 78. }).inset(5., 0.);
    let mut row = r.inset(0., 8.);
    let cells = if stacked { vec![row.cut_top(62.), row.cut_bottom(62.)] } else { row.columns(2, 28.) };
    l.record(tr("Glass tint"), "", cells[0]);
    l.record(tr("Refraction"), "", cells[1]);
    if l.dry {
        return;
    }
    let ui = &mut l.ui;
    ui.p.fill(rect(r.x, r.y, r.w, 1.), 0., ui.c.line);
    let controls = [(tr("Glass tint"), tint, Slide::Tint, tr("From clear to tinted glass")), (tr("Refraction"), refraction, Slide::Refraction, tr("How far the image bends at the edge"))];
    for (mut cell, (title, value, slide, tip)) in cells.into_iter().zip(controls) {
        let mut label = cell.cut_top(26.);
        ui.right(&percent(value), label.cut_right(44.), 13., 590, ui.c.dim);
        ui.text(title, label, 14., 540, ui.c.text);
        ui.slider(cell, value, title, slide);
        ui.out.spots.last_mut().unwrap().tip = Some(tip.into());
    }
}

fn gallery(l: &mut List) {
    use super::appearance::{card, preset_name};
    use smooth_core::appearance::AppearancePreset;
    let st = l.ui.st;
    let current = AppearancePreset::active(&st.cfg.look);
    let draft = st.appearance.draft;
    let active = draft.or(current);
    let selected = active.map(preset_name).unwrap_or_else(|| tr("Custom settings"));
    let title = format!("{} · {selected}", tr("All displays"));
    l.section(&title);
    let cols = if l.a.w >= 460. { 4 } else { 2 };
    for group in AppearancePreset::ALL.chunks(cols) {
        for (&preset, r) in group.iter().zip(l.a.cut_top(114.).inset(2., 4.).columns(cols, 9.)) {
            l.record(preset_name(preset), tr("Glass styles"), r);
            if !l.dry {
                card(l.ui, r, preset, Some(preset) == active);
            }
        }
    }
    if draft.is_some() {
        let row = l.a.cut_top(46.).inset(0., 4.).columns(2, 8.);
        if !l.dry {
            l.ui.button(row[0], None, tr("Cancel"), Kind::Normal, Act::PreviewPreset(None));
            l.ui.button(row[1], Some(g::CHECK), tr("Apply"), Kind::Primary, Act::ApplyPreset);
        }
    } else if st.appearance.undo.is_some() {
        l.button(tr("Previous style"), "", tr("Show again"), Act::UndoPreset);
    }
    if !st.look.transparency && !st.cfg.general.resource_mode.opaque() {
        l.note(tr("Windows transparency is off. Your glass settings are saved."));
    }
    if !st.animations() {
        l.note(tr("Motion is off. Your animation settings are saved."));
    }
}

fn appearance(l: &mut List) {
    let st = l.ui.st;
    if st.cfg.general.resource_mode.opaque() {
        l.note(tr("This mode uses an opaque surface. Your glass settings are saved."));
    }
    let look = &st.cfg.look;
    let view_height = H.min(l.ui.ctx.h - 90.0) - 129.0;
    let liquid = l.ui.liquid();
    let inline_gallery = l.a.w >= 480. && view_height >= 470.;
    let rows = if inline_gallery {
        415.
    } else if liquid {
        306.
    } else {
        296.
    };
    let preview = l.a.cut_top((view_height - rows).clamp(if inline_gallery { 104. } else { 148. }, 266.).min(l.a.w * 0.54));
    if !l.dry {
        super::appearance::desktop(l.ui, preview);
    }
    l.a.cut_top(8.0);
    if inline_gallery {
        gallery(l);
    }
    if let Some(q) = look_row(l, tr("Theme"), false, None) {
        let themes = [(tr("Light"), Theme::Light), (tr("Dark"), Theme::Dark), (tr("Automatic"), Theme::Auto)];
        let cells = themes.map(|(name, theme)| (name.to_owned(), look.theme == theme, Act::Set(Rc::new(move |cfg| cfg.look.theme = theme))));
        l.ui.segments(q, &cells);
        if let Some(auto) = l.ui.out.spots.last_mut() {
            auto.tip = Some(tr("Like Windows").into());
        }
    }
    let inline_preset = liquid && l.a.w >= 270.;
    if let Some(mut q) = look_row(l, tr("Material"), true, inline_preset.then_some((tr("Glass preset"), "Layers Smooth"))) {
        let ui = &mut l.ui;
        if inline_preset {
            let preset = q.cut_right(q.w * 0.49);
            q.cut_right(8.);
            let cells = [("Layers", LiquidPreset::Layers), ("Smooth", LiquidPreset::Smooth)]
                .map(|(name, value)| (name.into(), look.liquid_preset == value, Act::Set(Rc::new(move |cfg| cfg.look.liquid_preset = value))));
            let from = ui.out.spots.len();
            ui.segments(preset, &cells);
            for spot in &mut ui.out.spots[from..] {
                spot.detail = tr("Glass preset").into();
            }
        }
        let name = super::appearance::material_name(look.glass);
        ui.tile(q, 16.0, ui.c.well);
        ui.spot(q, tr("Material"), 16.0, Act::Open(What::Menu(Menu::Material))).detail = name.into();
        q.cut_left(16.0);
        ui.p.icon(g::DOWN, q.cut_right(42.0), 13.0, ui.c.text);
        ui.text(name, q, 14.0, 520, ui.c.text);
    }
    let tint = look.tint_fraction();
    if liquid {
        glass_adjustments(l, tint, look.refraction);
    }
    if let Some(q) = look_row(l, tr("Accent"), true, None) {
        accent(l.ui, q);
    }
    if !inline_gallery {
        gallery(l);
    }
    l.a.cut_top(12.0);
}

fn effects(l: &mut List) {
    let st = l.ui.st;
    if st.cfg.general.resource_mode.opaque() {
        l.button(tr("Blur"), tr("This mode uses an opaque surface. Your glass settings are saved."), tr("Graphics and performance"), Act::Open(What::Settings(Page::Resources)));
        return;
    }
    let look = &st.cfg.look;
    let liquid = l.ui.liquid();
    let tint = look.tint_fraction();
    let inline_preset = l.a.w >= 270.;
    if liquid {
        l.note(tr("Blur and colour fringe range from 0 to 200%. The standard value is 100%."));
        if !inline_preset {
            l.pick(tr("Glass preset"), "", picks!(look.liquid_preset, look.liquid_preset; "Layers" => LiquidPreset::Layers, "Smooth" => LiquidPreset::Smooth));
        }
        for (title, value, slide) in [(tr("Blur"), look.blur, Slide::Blur), (tr("Colour fringe"), look.fringe, Slide::Fringe)] {
            optical_slider(l, title, value, slide);
        }
        if look.liquid_preset == LiquidPreset::Smooth {
            optical_slider(l, tr("Stretch"), look.stretch, Slide::Stretch);
        }
        l.toggle(tr("Refract windows"), tr("Liquid Glass uses wallpaper by default. Live mode captures the display on the GPU and hides Layers from screen recordings."), look.refract_windows, |c| {
            c.look.refract_windows ^= true
        });
        if let Some(message) = st.liquid_warning {
            l.note(tr(message));
        }
        return;
    } else if look.glass == Glass::Liquid {
        l.button(tr("Blur"), tr("Turn on transparency effects in Windows to use Liquid Glass."), tr("Windows settings"), Act::Url("ms-settings:easeofaccess-visualeffects".into()));
    } else {
        l.button(tr("Blur"), tr("Choose Liquid Glass to adjust blur and refraction."), tr("Appearance"), Act::Open(What::Settings(Page::Look)));
    }
    let width = (l.a.w * 0.46).min(260.0);
    if let Some(mut q) = l.row(tr("Tint"), tr("How strongly the glass is coloured"), width) {
        let mut r = q.cut_right(width);
        l.ui.right(&percent(tint), r.cut_right(48.0), 13.0, 550, l.ui.c.text);
        l.ui.slider(r.center(r.w, 34.0), tint, tr("Tint"), Slide::Tint);
    }
}

fn optical_slider(l: &mut List, title: &str, value: f32, slide: Slide) {
    let width = (l.a.w * 0.52).min(260.);
    if let Some(mut q) = l.row(title, "", width) {
        let mut r = q.cut_right(width);
        l.ui.right(&format!("{:.0}%", value * 100.), r.cut_right(54.), 13., 550, l.ui.c.text);
        l.ui.slider(r.center(r.w, 34.), value * 0.5, title, slide);
    }
}

fn accent(ui: &mut Ui, q: Rect) {
    let st = ui.st;
    let choices = ["", "windows", "#7aa2f7", "#9592ff", "#a78bfa", "#f472b6", "#fb7185", "#fb923c", "#facc15", "#4ade80", "#2dd4bf"];
    for (hex, cell) in choices.into_iter().zip(q.columns(choices.len(), 0.0)) {
        let on = hex.eq_ignore_ascii_case(&st.cfg.look.accent);
        let own = st.look.accent.filter(|_| hex == "windows").map(|c| smooth_core::color::readable(rgb(c)));
        let col = own.or_else(|| Color::parse(hex)).unwrap_or(st.accent);
        let side = (cell.w - 6.0).clamp(10.0, 26.0);
        let dot = cell.center(side, side);
        ui.p.fill_gradient(dot, side / 2.0, &[(0.0, col.mix(Color::WHITE, 0.14)), (1.0, col)], false);
        ui.p.stroke(dot, side / 2.0, 1.0, Color::WHITE.alpha(0.35));
        let ink = if col.luminance() > 0.32 { rgb(0x101014) } else { Color::WHITE };
        let name = match hex {
            "" => tr("Automatic"),
            "windows" => tr("As in Windows"),
            _ => hex,
        };
        if hex.is_empty() || hex == "windows" {
            ui.center(if hex.is_empty() { "A" } else { "W" }, cell, 11.0, 700, ink);
        } else if on {
            ui.p.icon(g::CHECK, cell, 12.0, ink);
        }
        if on {
            ui.p.ring(cell.cx(), cell.cy(), side * 0.5 + 2.0, 1.6, 1.0, ui.c.text, ui.c.text);
        }
        let s = ui.spot(cell.center(cell.w, 34.0), name, 15.0, Act::Set(Rc::new(move |c| c.look.accent = hex.to_owned())));
        s.tip = Some(if hex.is_empty() { tr("Automatic follows the wallpaper") } else { name }.into());
        s.role = Role::Radio(on);
    }
}

fn short_url(u: &str) -> String {
    let host = u.split("//").nth(1).unwrap_or(u).split('/').next().unwrap_or(u);
    format!("{host}/…")
}
