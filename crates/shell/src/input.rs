//! The mouse and the keyboard.
pub mod drag_hover;
use crate::acts::At;
use crate::app::{App, Tick};
use crate::overlay::{Cargo, IslandDrag, Panel, Slot};
use crate::state::*;
use crate::surface::{Place, Poke};
use crate::ui::Role;
use crate::uia::Ask;
use crate::views::topic;
use crate::win::{self, Button, Ev};
use smooth_core::config::{BarPart, Island};
use smooth_core::edit::{Move, TextBox};
use smooth_core::i18n::tr;
use smooth_core::layout::{drop_index, move_item};
use smooth_core::start::{Edit, StartTile};
use smooth_core::{rect, Rect};
use smooth_platform::{audio, clipboard, keys, util, wins};
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// The label alone cannot distinguish sessions, inputs or matching device names.
#[derive(PartialEq)]
pub enum PressTarget {
    Media(smooth_platform::media::Cmd),
    Bluetooth(smooth_platform::net::BluetoothAction),
    Mic(smooth_core::microphone::Request),
    Charge(Option<DeviceRow>),
}
fn press_target(act: &Act) -> Option<PressTarget> {
    match act {
        Act::Media(c) => Some(PressTarget::Media(c.clone())),
        Act::BluetoothDevice(a) => Some(PressTarget::Bluetooth(*a)),
        Act::Mic(r) => Some(PressTarget::Mic(r.clone())),
        Act::Charge(id) => Some(PressTarget::Charge(id.clone())),
        _ => None,
    }
}

/// What the held mouse button is doing. Screens are given by their input window.
pub enum Grab {
    Start(isize, StartTile),
    None,
    /// Pressed on a place; it counts when released on the same one.
    Press {
        win: isize,
        slot: Slot,
        place: Place,
        label: String,
        shortcut: Option<String>,
        target: Option<Box<PressTarget>>,
        result_revision: Option<u64>,
        button: Button,
        x: f32,
        y: f32,
        drag: Option<String>,
        take: Option<u64>,
    },
    /// The slider and its rail at the start of the drag.
    Slide(Slide, Rect, Axis),
    Practice {
        win: isize,
        start: (f32, f32),
        original: (f32, f32),
        limits: (f32, f32),
    },
    Text(Field, Slot),
    /// An app being moved along the bar.
    App(String, isize),
    Island,
    Tile {
        win: isize,
        slot: Slot,
        source: smooth_core::config::QuickTile,
        key: Option<String>,
    },
    Pill {
        win: isize,
        offset: (f32, f32),
    },
    /// A window hanging on the pointer by its picture.
    Window,
    /// A detached panel being moved by its middle button.
    Pinned {
        win: isize,
        slot: Slot,
        offset: (f32, f32),
    },
}

/// Pointer travel that turns a click into a drag.
const APP_DRAG: f32 = 5.0;
const ISLAND_DRAG: f32 = 9.0;
const TAKE_DRAG: f32 = 6.0;
/// A click on a preview may be a hurried one.
const WINDOW_DRAG: f32 = 14.0;
/// How far one notch of the wheel scrolls.
const NOTCH: f32 = 92.0;

impl App {
    fn index(&self, win: isize) -> Option<usize> {
        self.screens.iter().position(|s| s.owns_input(win))
    }

    pub fn input(&mut self, e: Ev) {
        match e {
            Ev::Move(h, x, y) => self.moved(h, x, y),
            Ev::Leave(h) => {
                // Automatic checks only pretend to have a pointer, so Windows says it is not here.
                if matches!(self.grab, Grab::None) && !self.run.hands_off {
                    if let Some(n) = self.index(h) {
                        if self.screens[n].input == h {
                            self.screens[n].left_input();
                        }
                        self.point(n, None);
                        if self.screens[n].manual_pill(&self.st) {
                            self.aside();
                        }
                    }
                }
            }
            Ev::Press(h, b, x, y) => self.press(h, b, x, y),
            Ev::Release(h, b, x, y) => self.release(h, b, x, y),
            // Letting go ourselves also reports this, perhaps after the next press.
            Ev::Lost if !win::captured() => self.let_go(),
            Ev::Wheel(h, d, x, y) => self.wheel(h, d, x, y),
            Ev::Key(k) => self.key_down(k),
            Ev::Char(c) => self.typed(c),
            _ => {}
        }
    }

    // The mouse.

    /// The pointer moved on screen `n`; if the bar is away, see whether it is being called.
    fn at_the_edge(&mut self, n: usize) {
        // What is full screen has the edge to itself: a video has buttons there, and in a game the
        // pointer goes anywhere without being seen.
        let screen = &self.screens[n];
        if screen.manual_pill(&self.st) {
            let (x, y) = screen.point(self.last.0 - screen.m.x, self.last.1 - screen.m.y);
            let zone = screen.pill_zone(&self.st, x, y);
            self.aside();
            if zone {
                return;
            }
        }
        if self.screens[n].side.row() || !self.at_edge(&self.screens[n]) || self.waiting(Tick::Reveal) || self.covered.contains(&self.screens[n].m.id) {
            return;
        }
        let x = self.screens[n].point(self.last.0 - self.screens[n].m.x, 0).0;
        self.screens[n].touched(&self.st, self.motion, x);
        self.after(Tick::Reveal, 30);
    }
    fn moved(&mut self, h: isize, x: i32, y: i32) {
        let Some(n) = self.index(h) else { return };
        let pos = (self.screens[n].m.x + x, self.screens[n].m.y + y);
        self.last = pos;
        if self.switch_cursor.is_some() && pointer_moved(&mut self.switch_cursor, pos) && matches!(self.hover, Some((_, Slot::Sheet, _))) {
            // Re-evaluate hover if a synthetic move already cached the spot under the still cursor.
            self.hover = None;
        }
        if matches!(self.grab, Grab::Window) {
            return self.haul();
        }
        let pinned = match &self.grab {
            Grab::Pinned { win, slot, offset } if *win == h => Some((*slot, *offset)),
            _ => None,
        };
        if let Some((slot, offset)) = pinned {
            let (x, y) = self.screens[n].point(x, y);
            self.drag_pinned(n, slot, x, y, offset);
            return;
        }
        if let Grab::Pill { win, offset } = self.grab {
            if h != win || util::pressed(VK_ESCAPE) {
                win::capture(None);
                return self.let_go();
            }
            let (x, y) = self.screens[n].point(x, y);
            self.move_pill(n, x, y, offset);
            return;
        }
        if let Grab::Practice { win, start, original, limits } = self.grab {
            if h == win && self.panel() == Some(&What::Welcome(SetupStep::Guide)) {
                let (x, y) = self.screens[n].point(x, y);
                self.st.practice.offset = ((original.0 + x - start.0).clamp(-limits.0, limits.0), (original.1 + y - start.1).clamp(-limits.1, limits.1));
                self.dirty |= topic::VIEW;
            }
            return;
        }
        self.at_the_edge(n);
        let (x, y) = self.screens[n].point(x, y);
        match &self.grab {
            Grab::None => {
                self.point(n, Some((x, y)));
                self.point_clip();
            }
            Grab::Press { slot, place, x: px, y: py, take: Some(id), button: Button::Left, .. } => {
                if (x - px).hypot(y - py) > TAKE_DRAG {
                    let (id, slot, place, scale) = (*id, *slot, *place, self.screens[n].scale);
                    self.grab = Grab::None;
                    self.squeeze(n, slot, None);
                    self.feel(n, slot, place, None);
                    self.point(n, None);
                    self.take_out(id, scale);
                }
            }
            Grab::Press { slot, place, x: px, y: py, drag, button, .. } => {
                let far = (x - px).hypot(y - py);
                if *button != Button::Left {
                    return;
                }
                if *slot == Slot::Pop && self.panel() == Some(&What::Start) && self.st.start.naming.is_none() {
                    use windows::Win32::UI::HiDpi::GetSystemMetricsForDpi;
                    use windows::Win32::UI::WindowsAndMessaging::{SM_CXDRAG, SM_CYDRAG};
                    let scale = self.screens[n].scale;
                    let threshold = |metric| unsafe { GetSystemMetricsForDpi(metric, (scale * 96.) as u32) } as f32 / scale;
                    if (x - px).abs() >= threshold(SM_CXDRAG) || (y - py).abs() >= threshold(SM_CYDRAG) {
                        if let Some((Act::StartTile(src), _)) = self.screens[n].spot(*slot, *place).map(|(s, r)| (s.act.clone(), r)) {
                            self.feel(n, Slot::Pop, *place, None);
                            self.grab = Grab::Start(h, src.clone());
                            self.start_target(n, &src, x, y);
                            return;
                        }
                    }
                }
                if far > APP_DRAG && self.st.edit_tiles {
                    if let Some((Act::HideQuick(smooth_core::config::QuickItem::Action(source)), _)) = self.screens[n].spot(*slot, *place).map(|(s, r)| (s.act.clone(), r)) {
                        let slot = *slot;
                        self.feel(n, slot, *place, None);
                        self.grab = Grab::Tile { win: h, slot, source, key: self.st.editing_display.clone() };
                        self.tile_target(n, slot, source, x, y);
                        return;
                    }
                }
                match (slot, drag.clone()) {
                    (Slot::Bar(Island::Apps), Some(key)) if far > APP_DRAG => {
                        let place = *place;
                        self.hide_tip();
                        self.feel(n, Slot::Bar(Island::Apps), place, None);
                        self.grab = Grab::App(key, h);
                        self.drag_app(n, x);
                    }
                    (Slot::Bar(i), None) if !(*i == Island::Pill && self.st.detached_pill(self.screens[n].m.id)) && far > ISLAND_DRAG && self.shown.panel.is_none() && self.is_island(n, *slot) => {
                        let i = *i;
                        let place = *place;
                        let Some(r) = self.screens[n].island(i) else { return };
                        let grip = ((*px - r.x) / r.w.max(1.0)).clamp(0.0, 1.0);
                        self.point(n, None);
                        self.squeeze(n, Slot::Bar(i), None);
                        self.feel(n, Slot::Bar(i), place, None);
                        self.grab = Grab::Island;
                        self.shown.held = Some(IslandDrag { input: h, kind: i, x, grip, order: self.st.cfg.bar.order.clone() });
                        self.drag_island(n, x);
                    }
                    (Slot::Pop, None) if far > WINDOW_DRAG && matches!(self.panel(), Some(What::Windows(_))) => {
                        let (place, px, py) = (*place, *px, *py);
                        let Some((Act::Window(win), r)) = self.screens[n].spot(Slot::Pop, place).map(|(s, r)| (s.act.clone(), r)) else { return };
                        let home = self.screens[n].nest(&self.st).unwrap_or_default();
                        self.feel(n, Slot::Pop, place, None);
                        self.close(false);
                        self.point(n, None);
                        // An earlier press does not count.
                        util::pressed(VK_ESCAPE);
                        self.grab = Grab::Window;
                        self.shown.cargo = Some(Cargo { win, at: self.last, grip: (px - r.x, py - r.y), home, to: None });
                        self.haul();
                    }
                    _ => {}
                }
            }
            Grab::Slide(s, r, axis) => {
                let v = axis.value(*r, x, y);
                self.slide_to(&s.clone(), v);
            }
            Grab::Text(f, slot) => {
                let (f, slot) = (*f, *slot);
                self.place_caret(n, slot, f, x, true);
            }
            Grab::Start(_, src) => self.start_target(n, &src.clone(), x, y),
            Grab::App(..) => self.drag_app(n, x),
            Grab::Tile { slot, source, .. } => self.tile_target(n, *slot, *source, x, y),
            Grab::Island => self.drag_island(n, x),
            Grab::Window => {}
            Grab::Pill { .. } | Grab::Pinned { .. } | Grab::Practice { .. } => {}
        }
    }

    /// The window on the pointer follows it, and where it would go is marked.
    pub fn haul(&mut self) {
        let Some(mut c) = self.shown.cargo else { return };
        // The keyboard belongs to another program, so nobody tells us about its keys.
        self.later(Tick::Haul, 60);
        if util::pressed(VK_ESCAPE) || !wins::exists(c.win) {
            win::capture(None);
            return self.let_go();
        }
        c.at = self.last;
        let (x, y) = c.at;
        let glass = |s: &crate::overlay::Overlay| {
            let (x, y) = s.point(x - s.m.x, y - s.m.y);
            s.hit(&self.st, x, y).is_some()
        };
        let back = c.home.contains(x as f32, y as f32) || self.screens.iter().any(glass);
        c.to = if back { None } else { wins::landing(c.win, x, y) };
        self.shown.cargo = Some(c);
        if self.dirty == 0 {
            // Nothing else has changed, so there is no need to look at everything.
            self.aside();
            for s in &mut self.screens {
                if s.haul(&self.st, self.motion, Some(&c), 0).is_err() {
                    self.dirty |= topic::VIEW;
                }
            }
        }
    }
    fn drop_window(&mut self) {
        self.dirty |= topic::VIEW;
        let Some((win, to)) = self.shown.cargo.take().and_then(|c| Some((c.win, c.to?))) else { return };
        if wins::move_to(win, &to) {
            if !self.run.hands_off {
                wins::front(win);
            }
            self.after(Tick::Windows, 200);
        } else {
            self.say(tr("This window stays where it is"), tr("It runs as administrator, so Windows does not let others move it."));
        }
    }

    /// The pointer is at a point of screen `n`, or has left it.
    pub fn point(&mut self, n: usize, at: Option<(f32, f32)>) {
        let win = self.screens[n].input;
        let hit = at.and_then(|(x, y)| self.screens[n].hit(&self.st, x, y)).map(|(s, p)| (win, s, p));
        self.pointer = at.map(|(x, y)| (win, x, y));
        let over_apps = matches!(hit, Some((_, Slot::Bar(Island::Apps), _)));
        if hit == self.hover {
            if let (true, Some((x, _))) = (over_apps, at) {
                self.screens[n].lens_to(x);
            }
            return;
        }
        let was = std::mem::replace(&mut self.hover, hit);
        // A mod shortcut in the pill should not launch a second WebView for music.
        let music = |hit: Option<(isize, Slot, Option<Place>)>| {
            let Some((w, Slot::Bar(Island::Pill), place)) = hit else { return false };
            let Some(i) = self.index(w) else { return false };
            if !self.st.bar_on(self.screens[i].m.id).music_star {
                return false;
            }
            let spot = place.and_then(|p| self.screens[i].spot(Slot::Bar(Island::Pill), p));
            !matches!(spot, Some((s, _)) if matches!(s.act, Act::Mod(_)))
        };
        let over_music = music(hit);
        if over_music != music(was) {
            self.hover_music(over_music);
        }
        self.hover_mod();
        // Another surface than before: that one loses its highlight.
        if let Some((w, slot, _)) = was.filter(|w| hit.is_none_or(|h| (h.0, h.1) != (w.0, w.1))) {
            if let Some(k) = self.index(w) {
                let _ = self.screens[k].with(&self.st, self.motion, slot, |cx, s| s.page.hover(cx, None));
                if let Slot::Bar(i) = slot {
                    self.screens[k].lift(&self.st, i, false, self.motion);
                }
                if slot == Slot::Bar(Island::Apps) {
                    self.screens[k].magnify(None, self.motion);
                }
            }
        }
        if let Some((_, slot, place)) = hit {
            let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.hover(cx, place));
            if let (Slot::Bar(i), true) = (slot, was.is_none_or(|w| (w.0, w.1) != (win, slot))) {
                self.screens[n].lift(&self.st, i, true, self.motion);
            }
            if over_apps && !matches!(was, Some((w, Slot::Bar(Island::Apps), _)) if w == win) {
                self.screens[n].magnify(at.map(|a| a.0), self.motion);
            }
        }
        let spot = hit.and_then(|(_, s, p)| self.screens[n].spot(s, p?)).map(|(s, _)| s.clone());
        win::text_cursor(spot.as_ref().is_some_and(|s| s.role == Role::Field));
        // Pointing chooses in the switcher only after the cursor has moved.
        if let (Some(What::Switcher), Some(Act::Window(w))) = (self.panel(), spot.as_ref().map(|s| &s.act)) {
            if self.switch_cursor.is_none() {
                if let Some(i) = self.st.switch.iter().position(|x| x == w).filter(|i| *i != self.st.selected) {
                    self.st.selected = i;
                    self.dirty |= topic::VIEW;
                }
            }
        }
        self.previews(self.screens[n].m.id, hit, spot.map(|s| (s.act, s.tip)));
    }

    /// Tooltips, and pictures of an app's windows when pointing at it.
    fn previews(&mut self, monitor: isize, hit: Option<(isize, Slot, Option<Place>)>, spot: Option<(Act, Option<String>)>) {
        self.hide_tip();
        // Whoever has just called the bar is still looking for something, not pointing at it.
        let calling = self.revealed.is_some() && self.screens.iter().any(|s| self.at_edge(s));
        let rest = if calling { 1000 } else { 450 };
        let windows = match &spot {
            Some((Act::App(id), _)) if matches!(hit, Some((_, Slot::Bar(_), _))) && self.st.bar_on(monitor).shows(BarPart::Previews) => {
                self.st.tasks.iter().find(|t| t.id == *id).filter(|t| !t.windows.is_empty()).map(|t| t.id.clone())
            }
            _ => None,
        };
        if self.soft {
            let over_it = matches!(hit, Some((_, s, _)) if s == Slot::Pop || matches!(s, Slot::Bar(i) if self.panel().and_then(crate::overlay::panel_owner) == Some(i)));
            match (&windows, self.panel()) {
                (Some(a), Some(What::Windows(b))) if a == b => self.cancel(Tick::Unhover),
                // From one app to the next without waiting.
                (Some(_), Some(What::Windows(_))) => {
                    self.cancel(Tick::Unhover);
                    self.after(Tick::Tip, 60);
                }
                _ if over_it => self.cancel(Tick::Unhover),
                _ => self.after(Tick::Unhover, 260),
            }
            if windows.is_none() && spot.as_ref().is_some_and(|s| s.1.is_some()) {
                self.after(Tick::Tip, rest);
            }
        } else if self.shown.panel.is_none() && matches!(spot, Some((Act::Open(What::Shot), _))) {
            // Long enough for a pointer that only passes by.
            self.after(Tick::Tip, 140);
        } else if windows.is_some() && self.shown.panel.is_none() || windows.is_none() && spot.is_some_and(|s| s.1.is_some()) {
            self.after(Tick::Tip, rest);
        }
    }
    fn hide_tip(&mut self) {
        self.cancel(Tick::Tip);
        if self.shown.tip.take().is_some() {
            self.dirty |= topic::VIEW;
        }
    }
    /// The pointer has rested on something long enough.
    pub fn show_tip(&mut self) {
        let Some((win, slot, Some(place))) = self.hover else { return };
        let Some(n) = self.index(win) else { return };
        if !matches!(self.grab, Grab::None) || self.shown.menu.is_some() {
            return;
        }
        let Some((s, r)) = self.screens[n].spot(slot, place).map(|(s, r)| (s.clone(), r)) else { return };
        let mon = self.screens[n].m.id;
        if let (Act::App(id), Slot::Bar(_)) = (&s.act, slot) {
            if self.st.bar_on(mon).shows(BarPart::Previews) && self.st.tasks.iter().any(|t| t.id == *id && !t.windows.is_empty()) {
                if self.soft || self.shown.panel.is_none() {
                    self.open_soft(What::Windows(id.clone()), mon, r);
                }
                return;
            }
        }
        if matches!(s.act, Act::Open(What::Shot)) && self.shown.panel.is_none() {
            return self.open_soft(What::Shot, mon, r);
        }
        if let Some(t) = s.tip.filter(|t| !t.is_empty()) {
            if self.soft {
                self.close(false);
            }
            self.shown.tip = Some(Panel { what: What::Tip(t), monitor: mon, from: r });
            self.dirty |= topic::VIEW;
        }
    }

    fn press(&mut self, h: isize, button: Button, x: i32, y: i32) {
        let Some(n) = self.index(h) else { return };
        if matches!(self.grab, Grab::Window | Grab::Island | Grab::Pill { .. } | Grab::Tile { .. } | Grab::Practice { .. }) {
            // Any other button means "never mind".
            win::capture(None);
            return self.let_go();
        }
        let (x, y) = self.screens[n].point(x, y);
        self.point(n, Some((x, y)));
        self.hide_tip();
        self.show_focus(None);
        let hit = self.screens[n].hit(&self.st, x, y);
        if self.shown.menu.is_some() && !matches!(hit, Some((Slot::Menu, _))) {
            self.close_menu();
            // The menu was in the way of whatever is under it: this click only closed it.
            return;
        }
        let Some((slot, place)) = hit else { return };
        if button == Button::Left && self.shown.settings_pin().is_some_and(|p| p.slot == slot) {
            if self.panel().is_some() {
                self.close(false);
            }
            self.st.monitor = self.screens[n].m.id;
            if !self.run.hands_off && wins::foreground() != h {
                win::focus(h);
            }
        }
        if let (Slot::Pinned(id), Button::Right) = (slot, button) {
            if let Some(pin) = self.shown.pinned.iter().find(|p| p.slot == slot) {
                self.open_menu(What::Menu(Menu::Dock(id, pin.desktop)), self.screens[n].m.id, x, y);
            }
            return;
        }
        // The entire pane is a middle-click target, including blank glass.
        if button == Button::Middle && matches!(self.grab, Grab::None) {
            if slot == Slot::Bar(Island::Pill) && self.is_island(n, slot) && self.st.detached_pill(self.screens[n].m.id) {
                if let Some(r) = self.screens[n].island(Island::Pill) {
                    util::pressed(VK_ESCAPE);
                    self.grab = Grab::Pill { win: h, offset: (x - r.x, y - r.y) };
                    self.shown.moving_pill = Some((h, r));
                    win::capture(Some(h));
                }
                return;
            }
            if let Slot::Pinned(_) = slot {
                let Some(surface) = self.screens[n].surface(slot) else { return };
                self.grab = Grab::Pinned { win: h, slot, offset: (x - surface.rect.x, y - surface.rect.y) };
                win::capture(Some(h));
                self.point(n, None);
                self.hover = None;
                self.dirty |= topic::VIEW;
                return;
            }
            let screen = &self.screens[n];
            if let Some(s) = screen.surface(slot).filter(|s| self.panel() == Some(&s.what)) {
                if let Some(slot) = self.shown.detach(&self.st, screen.ctx, s.rect) {
                    self.grab = Grab::Pinned { win: h, slot, offset: (x - s.rect.x, y - s.rect.y) };
                    win::capture(Some(h));
                    if let What::Widget(Island::Mod(n)) = s.what {
                        if let Some(target) = self.st.mods.target.take() {
                            self.st.mods.pinned_targets.insert(n, (self.before(), target));
                        }
                    }
                    self.hide_side_panels();
                    self.soft = false;
                    self.hover = None;
                    self.cancel(Tick::Unhover);
                    self.dirty |= topic::VIEW;
                    return;
                }
            }
        }
        let Some((spot, r)) = place.and_then(|p| self.screens[n].spot(slot, p)).map(|(s, r)| (s.clone(), r)) else {
            // On an empty part of the bar the right button still means the bar's menu.
            if self.is_island(n, slot) && button == Button::Right {
                if let Slot::Bar(i) = slot {
                    self.open_menu(What::Menu(Menu::Island(i, Box::new(Menu::Bar))), self.screens[n].m.id, x, y);
                }
            } else {
                self.set_field(self.home_field());
            }
            return;
        };
        let place = place.unwrap();
        // A tray right-click hands focus over on release, after the click is confirmed.
        if button != Button::Right || !matches!(spot.alt, Act::TrayMenu(_)) {
            self.resume_tray_input(h);
        }
        // Using a panel that opened by itself makes it stay, and gives it the keyboard.
        if self.soft && button == Button::Left && matches!(spot.act, Act::Field(_)) {
            self.keep_open(h);
        }
        // The widget itself is a drag target. Keyboard activation and the hint
        // demonstrate the gesture for people without a middle mouse button.
        if matches!(spot.act, Act::DragPracticeWidget { .. }) && button != Button::Middle {
            return;
        }
        win::capture(Some(h));
        self.grab = match (&spot.act, button) {
            (Act::DragPracticeWidget { max_x, max_y }, Button::Middle) => {
                let (ox, oy) = self.st.practice.offset;
                Grab::Practice { win: h, start: (x, y), original: (ox.clamp(-max_x, *max_x), oy.clamp(-max_y, *max_y)), limits: (*max_x, *max_y) }
            }
            (Act::Slide(s), Button::Left) => {
                let rail = if spot.axis == Axis::Vertical { r } else { s.rail(r) };
                self.slide_to(s, spot.axis.value(rail, x, y));
                Grab::Slide(s.clone(), rail, spot.axis)
            }
            (Act::Field(f), Button::Left) => {
                self.set_field(Some(*f));
                self.place_caret(n, slot, *f, x, win::held(VK_SHIFT));
                Grab::Text(*f, slot)
            }
            _ => {
                if button == Button::Left && matches!(slot, Slot::Bar(_)) {
                    self.squeeze(n, slot, Some((x, y)));
                }
                self.feel(n, slot, place, Some((x, y)));
                Grab::Press {
                    win: h,
                    slot,
                    place,
                    result_revision: matches!(spot.act, Act::Result(..)).then_some(self.st.result_revision),
                    target: press_target(&spot.act).map(Box::new),

                    shortcut: if let Act::QuickMod(id) = &spot.act { Some(id.clone()) } else { None },
                    label: spot.label.clone(),
                    button,
                    x,
                    y,
                    drag: spot.drag.clone(),
                    take: spot.take,
                }
            }
        };
    }
    /// What was pressed gives way and lights up at that point; `None` when it is let go.
    fn feel(&mut self, n: usize, slot: Slot, place: Place, at: Option<(f32, f32)>) {
        let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| {
            // The liquid lens already bends and lights up here. A second
            // full-width bloom would wash out the label for another 420 ms.
            if !s.glass.refractive() || !matches!(s.what, What::Island(i) if i != Island::Apps) {
                s.page.press(cx, place, at.map(|(x, y)| (x - s.rect.x, y - s.rect.y)))?;
            }
            match s.page.spot(place).and_then(|p| p.pic.as_ref()) {
                Some(key) => s.page.poke(cx, key, if at.is_some() { Poke::Down } else { Poke::Up }),
                None => Ok(()),
            }
        });
    }
    /// A panel that has grown out of an island takes its place, but is not the bar.
    fn is_island(&self, n: usize, slot: Slot) -> bool {
        matches!(slot, Slot::Bar(_)) && matches!(self.screens[n].surface(slot).map(|s| &s.what), Some(What::Island(_)))
    }
    /// The glass gives way a little under the finger.
    fn squeeze(&mut self, n: usize, slot: Slot, point: Option<(f32, f32)>) {
        let island = matches!(self.screens[n].surface(slot).map(|s| &s.what), Some(What::Island(i)) if *i != Island::Apps);
        // Letting go always counts, whatever the island has become since.
        if point.is_none() || island && !self.motion.reduced {
            let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.glass.press_at(point.map(|(x, y)| (x * cx.scale, y * cx.scale)), cx.motion));
        }
    }

    fn release(&mut self, h: isize, button: Button, x: i32, y: i32) {
        let Some(n) = self.index(h) else { return };
        if matches!(self.grab, Grab::Window | Grab::Practice { .. }) {
            self.moved(h, x, y);
        }
        let (x, y) = self.screens[n].point(x, y);
        let monitor = self.screens[n].m.id;
        let grab = std::mem::replace(&mut self.grab, Grab::None);
        win::capture(None);
        match grab {
            Grab::Start(win, src) => {
                self.start_target(n, &src, x, y);
                self.cancel(Tick::FolderPreview);
                if let Some(edit) = self.st.start.target.take() {
                    if win == h && button == Button::Left && (!matches!(edit, Edit::Create(..)) || self.st.start.ready) {
                        self.organize(edit);
                    }
                }
                self.st.start.ready = false;
                self.dirty |= topic::VIEW;
            }
            Grab::Press { win, slot, place, label, shortcut, target, result_revision, button: b, .. } if win == h && b == button => {
                self.squeeze(n, slot, None);
                self.feel(n, slot, place, None);
                let hit = self.screens[n].hit(&self.st, x, y);
                let Some((spot, from)) = self.screens[n].spot(slot, place).map(|(s, r)| (s.clone(), r)) else { return };
                // The page may have changed in the meantime; then this is a different button.
                if hit != Some((slot, Some(place)))
                    || spot.label != label
                    || target.as_deref() != press_target(&spot.act).as_ref()
                    || result_revision != matches!(spot.act, Act::Result(..)).then_some(self.st.result_revision)
                    || shortcut.as_ref()
                        != match &spot.act {
                            Act::QuickMod(id) => Some(id),
                            _ => None,
                        }
                {
                    return;
                }
                let at = At { monitor, slot, from, x, y };
                match button {
                    Button::Left => self.act(spot.act, at),
                    Button::Right => {
                        // The menu is about this one, so the card next to the results should be too.
                        if let Act::Result(i, rev) = spot.act {
                            if rev != self.st.result_revision {
                                return;
                            }
                            self.st.selected = i;
                            self.dirty |= topic::SEARCH;
                        }
                        let act = match (&spot.alt, slot) {
                            (Act::None, _) if self.is_island(n, slot) => Act::Open(What::Menu(Menu::Bar)),
                            (Act::TrayMenu(i), _) if win::held(VK_SHIFT) => {
                                let Some(icon) = self.st.tray.get(*i) else { return };
                                let pid = smooth_platform::tray::owner_pid(icon);
                                let end = (pid != 0 && !wins::is_shell(pid)).then_some(pid);
                                Act::Open(What::Menu(Menu::Tray(end, icon.pin_key.clone())))
                            }
                            _ => spot.alt,
                        };
                        let act = match (slot, act) {
                            (Slot::Bar(i), Act::Open(What::Menu(base))) if self.is_island(n, slot) => Act::Open(What::Menu(Menu::Island(i, Box::new(base)))),
                            (_, act) => act,
                        };
                        self.act(act, at);
                    }
                    Button::Middle => match spot.act {
                        Act::App(id) if slot == Slot::Bar(Island::Apps) && self.st.cfg.bar.middle_click_closes => self.act(Act::CloseApp(id), at),
                        Act::App(id) => self.act(Act::NewWindow(id), at),
                        Act::Window(w) => self.act(Act::CloseWindow(w), at),
                        _ => {}
                    },
                }
            }
            Grab::Press { slot, place, .. } => {
                self.squeeze(n, slot, None);
                self.feel(n, slot, place, None);
            }
            Grab::Slide(s, r, axis) => {
                if axis == Axis::Vertical {
                    self.slide_to(&s, axis.value(r, x, y));
                }
                self.slide_end(&s);
            }
            Grab::App(id, _) => self.drop_app(n, &id),
            Grab::Island => {
                if button == Button::Left && self.shown.held.as_ref().is_some_and(|d| d.x != x) {
                    self.drag_island(n, x);
                }
                if let Some(d) = self.shown.held.take().filter(|d| d.input == h && button == Button::Left && d.order != self.st.cfg.bar.order) {
                    self.set(|c| c.bar.order = d.order);
                }
                self.dirty |= topic::VIEW;
            }
            Grab::Tile { win, slot, source, key } => {
                self.tile_target(n, slot, source, x, y);
                if let Some((target, _)) = self.st.tile_drop.take().filter(|_| win == h && button == Button::Left && self.st.editing_display == key) {
                    self.set(|c| c.bar.edit(key.as_deref()).quick.insert_action(source, target));
                }
                self.dirty |= topic::VIEW;
            }
            Grab::Pill { win, offset } => {
                if win == h && button == Button::Middle && !util::pressed(VK_ESCAPE) {
                    self.move_pill(n, x, y, offset);
                    if let Some((_, r)) = self.shown.moving_pill {
                        let b = crate::layout::pill_bounds(&self.st, self.screens[n].ctx);
                        let key = self.st.edit_key(monitor);
                        self.set(|c| {
                            let cfg = &mut c.bar.edit(key.as_deref()).pill;
                            cfg.placement = smooth_core::config::PillPlacement::Floating;
                            cfg.x = (r.x - b.x) / (b.w - r.w).max(1.);
                            cfg.y = (r.y - b.y) / (b.h - r.h).max(1.);
                        });
                    }
                }
                self.shown.moving_pill = None;
                self.dirty |= topic::VIEW;
            }
            Grab::Practice { win, original, .. } => {
                let offset = self.st.practice.offset;
                if win == h && button == Button::Middle && (offset.0 - original.0).hypot(offset.1 - original.1) > 5. && self.panel() == Some(&What::Welcome(SetupStep::Guide)) {
                    self.complete_gesture(Gesture::Move);
                } else {
                    self.st.practice.offset = original;
                    self.dirty |= topic::VIEW;
                }
            }
            Grab::Window => self.drop_window(),
            Grab::Pinned { win, slot, .. } if win == h => {
                if win::held(VK_SHIFT) {
                    self.desktop_pin(slot, true);
                }
                self.dirty |= topic::VIEW;
            }
            _ => {}
        }
        // What was pressed may have taken the bar off this screen.
        if let Some(n) = self.screens.iter().position(|s| s.m.id == monitor) {
            self.point(n, Some((x, y)));
        }
    }
    /// The button was released where we could not see it.
    pub fn let_go(&mut self) {
        match std::mem::replace(&mut self.grab, Grab::None) {
            Grab::None => {}
            Grab::Press { win, slot, place, .. } => {
                if let Some(n) = self.index(win) {
                    self.squeeze(n, slot, None);
                    self.feel(n, slot, place, None);
                }
            }
            Grab::Slide(s, ..) => self.slide_end(&s),
            Grab::App(id, win) => {
                if let Some(n) = self.index(win) {
                    self.drop_app(n, &id);
                }
            }
            Grab::Start(..) => {
                self.cancel(Tick::FolderPreview);
                self.st.start.target = None;
                self.st.start.ready = false;
                self.dirty |= topic::VIEW;
            }
            Grab::Tile { .. } => {
                self.st.tile_drop = None;
                self.dirty |= topic::VIEW;
            }
            Grab::Pill { .. } => {
                self.shown.moving_pill = None;
                self.dirty |= topic::VIEW;
            }
            Grab::Island => {
                self.shown.held = None;
                self.dirty |= topic::VIEW;
            }
            Grab::Window => {
                self.shown.cargo = None;
                self.dirty |= topic::VIEW;
            }
            Grab::Pinned { .. } => {
                self.dirty |= topic::VIEW;
            }
            Grab::Practice { original, .. } => {
                self.st.practice.offset = original;
                self.dirty |= topic::VIEW;
            }
            Grab::Text(..) => {}
        }
    }

    pub fn slide_to(&mut self, s: &Slide, v: f32) {
        match s {
            Slide::Volume | Slide::PlayerVolume => {
                if self.st.sound.muted && v > 0.0 {
                    let _ = self.to.audio.send(audio::Cmd::ToggleMute);
                }
                (self.st.sound.volume, self.st.sound.muted) = (v, false);
                let _ = self.to.audio.send(audio::Cmd::Volume(v));
                self.dirty |= topic::SOUND;
            }
            Slide::App(exe) => {
                for x in self.st.sound.sessions.iter_mut().filter(|x| x.exe == *exe) {
                    x.volume = v;
                    x.muted = false;
                }
                let _ = self.to.audio.send(audio::Cmd::Session(exe.clone(), v));
                self.dirty |= topic::SOUND;
            }
            Slide::Brightness(m) => {
                let Some(screen) = self.st.screens.iter_mut().find(|x| x.monitor == *m) else { return };
                screen.level = v;
                let _ = self.to.light.send(smooth_platform::power::Cmd::Set(*m, v));
                self.dirty |= topic::SOUND;
            }
            Slide::Seek(target) => {
                if *target != self.st.media_target {
                    return;
                }
                if let Some(t) = &mut self.st.track {
                    (t.position, t.at) = (t.duration * v as f64, Instant::now());
                    self.dirty |= topic::MEDIA;
                }
            }
            Slide::Tint => self.set(|c| c.look.tint = 0.3 + 0.65 * v),
            Slide::Refraction => self.set(|c| c.look.refraction = v),
            Slide::Blur => self.set(|c| c.look.blur = v * 2.),
            Slide::Fringe => self.set(|c| c.look.fringe = v * 2.),
            Slide::Stretch => self.set(|c| c.look.stretch = v * 2.),
            Slide::Bar(size, key) => self.set(|c| {
                let style = c.bar.edit(key.as_deref());
                let (min, max) = size.slider_range(style);
                size.set(style, min + (max - min) * v);
            }),
        }
    }
    fn slide_end(&mut self, s: &Slide) {
        // A song is moved once, when the finger lifts.
        if let (Slide::Seek(target), Some(t)) = (s, &self.st.track) {
            if *target != self.st.media_target {
                return;
            }
            let _ = self.to.media.send(smooth_platform::media::Cmd::Seek(*target, t.position));
        }
    }

    fn drag_app(&mut self, n: usize, x: f32) {
        let Grab::App(id, _) = &self.grab else { return };
        let id = id.clone();
        let scale = self.screens[n].scale;
        let _ = self.screens[n].with(&self.st, self.motion, Slot::Bar(Island::Apps), |_, s| {
            s.page.held = Some(id.clone());
            s.page.carry(&id, x - s.rect.x, scale)
        });
        // The others make room.
        let Some(s) = self.screens[n].surface(Slot::Bar(Island::Apps)) else { return };
        let centres: Vec<(String, f32)> = s.page.out.spots.iter().filter_map(|p| Some((p.drag.clone()?, p.r.cx() + s.rect.x))).collect();
        let Some(from) = centres.iter().position(|c| c.0 == id) else { return };
        let to = drop_index(&centres.iter().map(|c| c.1).collect::<Vec<_>>(), from, x);
        if to != from {
            let place = |st: &State, k: &str| st.order.iter().position(|o| o == k);
            if let (Some(a), Some(b)) = (place(&self.st, &id), place(&self.st, &centres[to].0)) {
                move_item(&mut self.st.order, a, b);
                self.windows();
            }
        }
    }
    fn drop_app(&mut self, n: usize, _id: &str) {
        let _ = self.screens[n].with(&self.st, self.motion, Slot::Bar(Island::Apps), |_, s| s.page.held = None);
        self.dirty |= topic::APPS;
        let pins: Vec<String> = self.st.order.iter().filter(|o| self.st.pins().contains(o)).cloned().collect();
        if pins != self.st.pins() {
            self.set(|c| c.bar.pins = Some(pins));
        }
    }
    fn tile_target(&mut self, n: usize, slot: Slot, source: smooth_core::config::QuickTile, x: f32, y: f32) {
        let next = self.screens[n].surface(slot).and_then(|s| {
            let q = &self.st.edited_bar().quick;
            let pos = |tile| q.tiles().position(|t| t == tile);
            s.page.out.previews.iter().find_map(|(target, r)| {
                let crate::ui::PreviewTarget::Quick(smooth_core::config::QuickItem::Action(tile)) = target else { return None };
                if *tile == source || !r.contains(x - s.rect.x, y - s.rect.y) {
                    return None;
                }
                Some((*tile, pos(source)? < pos(*tile)?))
            })
        });
        if self.st.tile_drop != next {
            self.st.tile_drop = next;
            self.dirty |= topic::VIEW;
        }
    }

    fn move_pill(&mut self, n: usize, x: f32, y: f32, offset: (f32, f32)) {
        let b = crate::layout::pill_bounds(&self.st, self.screens[n].ctx);
        if let Some((_, r)) = &mut self.shown.moving_pill {
            r.x = (x - offset.0).clamp(b.x, (b.right() - r.w).max(b.x));
            r.y = (y - offset.1).clamp(b.y, (b.bottom() - r.h).max(b.y));
            self.dirty |= topic::VIEW;
        }
    }

    fn drag_island(&mut self, n: usize, x: f32) {
        let screen = &self.screens[n];
        let Some(d) = self.shown.held.as_mut().filter(|d| d.input == screen.input) else { return };
        d.x = x;
        self.dirty |= topic::VIEW;
        // Skip hidden widgets when choosing a neighbour, but keep them in the saved order.
        let (indices, centres): (Vec<_>, Vec<_>) =
            d.order.iter().enumerate().filter(|(_, i)| **i != Island::Pill || !self.st.detached_pill(screen.m.id)).filter_map(|(k, &i)| Some((k, screen.island(i)?.cx()))).unzip();
        let Some(from) = indices.iter().position(|&k| d.order[k] == d.kind) else { return };
        let to = drop_index(&centres, from, x);
        move_item(&mut d.order, indices[from], indices[to]);
    }

    pub fn desktop_pin(&mut self, slot: Slot, desktop: bool) {
        if let Some(pin) = self.shown.pinned.iter_mut().find(|p| p.slot == slot) {
            pin.desktop = desktop;
            self.hover = None;
            self.dirty |= topic::VIEW;
        }
    }

    fn drag_pinned(&mut self, n: usize, slot: Slot, x: f32, y: f32, offset: (f32, f32)) {
        let screen = &self.screens[n];
        let margin = crate::layout::MARGIN;
        let changed = self.shown.pinned.iter_mut().find(|p| p.slot == slot).is_some_and(|pin| {
            let x = (x - offset.0).clamp(margin, (screen.ctx.w - pin.rect.w - margin).max(margin));
            let y = (y - offset.1).clamp(margin, (screen.ctx.h - pin.rect.h - margin).max(margin));
            let next = rect(x, y, pin.rect.w, pin.rect.h);
            if pin.rect == next {
                false
            } else {
                pin.rect = next;
                true
            }
        });
        if changed {
            self.dirty |= topic::VIEW;
        }
    }

    fn wheel(&mut self, h: isize, delta: i32, x: i32, y: i32) {
        let Some(n) = self.index(h) else { return };
        let (x, y) = self.screens[n].point(x, y);
        let Some((slot, place)) = self.screens[n].hit(&self.st, x, y) else { return };
        let surface = self.screens[n].surface(slot);
        let action = surface.zip(place).and_then(|(s, p)| s.page.spot(p)).map(|s| &s.act);
        if surface.is_some_and(|s| s.what == What::Palette) && delta != 0 {
            let len = self.st.results.len();
            if len > 0 {
                self.st.selected = self.st.selected.min(len - 1).saturating_add_signed(-delta.signum() as isize).min(len - 1);
                self.st.reveal_result();
                self.dirty |= topic::SEARCH;
            }
            return;
        }
        let wheel = match (surface.map(|s| &s.what), action) {
            (Some(What::Island(Island::Apps)), Some(Act::App(id))) => Some(Some(id.clone())),
            (Some(What::Island(Island::Pill | Island::Status)), _) => Some(None),
            (_, Some(Act::Slide(Slide::Volume | Slide::PlayerVolume) | Act::Mute)) => Some(None),
            (_, Some(Act::Slide(Slide::App(exe)) | Act::MuteApp(exe, _))) => Some(Some(exe.clone())),
            _ => None,
        };
        if let Some(app) = wheel {
            // Fine wheels send many small steps.
            if self.wheel_app != app {
                self.turned = 0;
                self.wheel_app = app.clone();
            }
            self.turned += delta;
            let steps = self.turned / 60;
            if steps != 0 {
                self.turned -= steps * 60;
                if let Some(app) = app {
                    let programs = self.st.programs(&app);
                    let _ = self.to.audio.send(audio::Cmd::StepApp { app, programs, steps });
                } else {
                    self.volume(steps);
                }
            }
            return;
        }
        let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| {
            let what = s.what.clone();
            s.page.scroll(cx, &what, -delta as f32 / 120.0 * NOTCH)
        });
        self.hover = None;
        self.point(n, Some((x, y)));
        self.point_clip();
    }
    /// Louder or quieter, and show how much.
    pub fn volume(&mut self, steps: i32) {
        self.st.volume_of = None;
        let _ = self.to.audio.send(audio::Cmd::Step(steps));
        self.st.sound.volume = (self.st.sound.volume + steps as f32 / 100.0).clamp(0.0, 1.0);
        if steps > 0 {
            self.st.sound.muted = false;
        }
        self.volume_shown();
    }
    fn volume_shown(&mut self) {
        self.st.volume_until = Some(Instant::now() + Duration::from_millis(1500));
        self.dirty |= topic::SOUND | topic::PILL;
    }

    // Text.

    /// The field that has the caret when nothing else does.
    fn home_field(&self) -> Option<Field> {
        match self.panel().or_else(|| self.shown.settings_pin().map(|p| &p.panel.what))? {
            What::Start if self.st.start.naming.is_some() => Some(Field::FolderName),
            What::Start if self.st.folder().is_some() => None,
            What::Start | What::Palette => Some(Field::Search),
            What::Clips => Some(Field::Clips),
            What::Settings(_) => Some(Field::Settings),
            _ => None,
        }
    }
    pub fn set_field(&mut self, f: Option<Field>) {
        if self.st.field == f {
            return;
        }
        self.commit_field();
        self.st.field = f;
        if let Some(f) = f {
            self.st.drafts.entry(f).or_default();
        }
        self.dirty |= topic::EDIT;
    }
    fn place_caret(&mut self, n: usize, slot: Slot, f: Field, x: f32, select: bool) {
        let Some((left, size)) = self.screens[n].surface(slot).and_then(|s| s.page.edit(f).map(|(r, q)| (r.x + s.rect.x, q))) else { return };
        let sh = self.gfx.shared.clone();
        let Some(t) = self.st.drafts.get_mut(&f) else { return };
        let shown = if f == Field::WifiPassword { "•".repeat(t.len()) } else { t.text.clone() };
        t.place(sh.char_at(&shown, size, 400, x - left), select);
        self.dirty |= topic::EDIT;
    }
    /// Typing into a field; `true` when it changed the text.
    fn edit_key(&mut self, f: Field, k: VIRTUAL_KEY, ctrl: bool, shift: bool) -> bool {
        let host = self.link_host();
        let t = self.st.drafts.entry(f).or_default();
        let before = t.text.clone();
        match k {
            VK_LEFT => t.go(if ctrl { Move::WordLeft } else { Move::Left }, shift),
            VK_RIGHT => t.go(if ctrl { Move::WordRight } else { Move::Right }, shift),
            VK_HOME => t.go(Move::Start, shift),
            VK_END => t.go(Move::End, shift),
            VK_BACK => t.delete(if ctrl { Move::WordLeft } else { Move::Left }),
            VK_DELETE => t.delete(if ctrl { Move::WordRight } else { Move::Right }),
            VK_A if ctrl => t.select_all(),
            VK_C | VK_X | VK_INSERT if ctrl => {
                let s = t.selected();
                // A password is never copied out.
                if !s.is_empty() && f != Field::WifiPassword {
                    clipboard::write(host, &clipboard::Clip::Text(s));
                    if k == VK_X {
                        t.insert("");
                    }
                }
            }
            VK_V if ctrl => {
                if let Some(clipboard::Clip::Text(s)) = clipboard::read(host) {
                    t.insert(&s);
                }
            }
            _ => return false,
        }
        self.dirty |= topic::EDIT;
        self.st.drafts[&f].text != before
    }
    pub fn typed(&mut self, c: char) {
        if c.is_control() || win::held(VK_CONTROL) && !win::held(VK_MENU) {
            return;
        }
        if self.shown.menu.is_some() {
            return;
        }
        if self.st.field.is_none() {
            self.set_field(self.home_field());
        }
        let Some(f) = self.st.field else { return };
        self.show_focus(None);
        self.st.drafts.entry(f).or_default().insert(c.encode_utf8(&mut [0; 4]));
        self.dirty |= topic::EDIT;
        self.edited(f);
    }
    /// The text of a field is different now.
    pub fn edited(&mut self, f: Field) {
        match f {
            Field::Search => {
                crate::search::edited(&mut self.st);
                self.cancel(Tick::Files);
                if crate::search::wants_files(&self.st) {
                    self.later(Tick::Files, 120);
                }
                self.dirty |= topic::SEARCH;
            }
            Field::FolderName => {
                let t = self.st.drafts.entry(f).or_default();
                if t.len() > 40 {
                    t.set(&t.text.trim().chars().take(40).collect::<String>());
                }
            }
            Field::Town => self.later(Tick::Towns, 350),
            Field::Filter => self.filter_switcher(),
            Field::Clips => self.first_clip(),
            Field::Settings => {
                self.st.setting = None;
                self.st.search_return = None;
                self.hide_side_panels();
                self.dirty |= topic::VIEW;
            }
            _ => {}
        }
    }

    // The keyboard.

    fn key_down(&mut self, k: u16) {
        let k = VIRTUAL_KEY(k);
        if k == VK_ESCAPE && matches!(self.grab, Grab::Start(..) | Grab::Pill { .. } | Grab::Tile { .. } | Grab::Practice { .. }) {
            win::capture(None);
            return self.let_go();
        }
        let (ctrl, shift) = (win::held(VK_CONTROL), win::held(VK_SHIFT));
        if self.shown.panel.is_none() && self.shown.menu.is_none() && self.shown.pinned.is_empty() {
            return;
        }
        let menu = self.shown.menu.is_some();
        let searching = self.st.start.naming.is_none() && matches!(self.panel(), Some(What::Start | What::Palette)) && !self.st.draft(Field::Search).trim().is_empty();
        match k {
            VK_F if ctrl && !menu && self.home_field() == Some(Field::Settings) => {
                self.show_focus(None);
                self.set_field(Some(Field::Settings));
                return;
            }

            VK_ESCAPE if menu => return self.close_menu(),
            VK_ESCAPE
                if matches!(self.panel(), Some(What::Settings(Page::Mods | Page::ModGallery)))
                    && (self.st.mods.detail.is_some()
                        || self.st.mods.confirm.is_some()
                        || self.st.mods.checking.is_some()
                        || self.st.mods.candidate.is_some()
                        || self.st.mods.notice.is_some()
                        || self.st.mods.pending.is_some()) =>
            {
                return self.mods_action(crate::mods::Action::Back, self.keyboard())
            }
            VK_ESCAPE if self.panel() == Some(&What::MediaSources) => return self.back_from_sources(),
            VK_ESCAPE if self.st.start.naming.is_some() || self.st.folder().is_some() => return self.act(Act::FolderBack, self.keyboard()),
            VK_ESCAPE if self.st.palette && searching => {
                self.show_focus(None);
                self.set_field(Some(Field::Search));
                self.st.drafts.insert(Field::Search, TextBox::default());
                self.edited(Field::Search);
                return;
            }
            VK_ESCAPE if self.st.appearance.draft.is_some() && self.shown.showing(&What::Settings(Page::Look)) => {
                self.st.appearance.cancel();
                self.dirty |= topic::VIEW;
                return;
            }
            VK_ESCAPE if self.st.from_connections && self.st.wifi_ask.is_none() && matches!(self.panel(), Some(What::Quick(Quick::Wifi | Quick::Bluetooth))) => {
                return self.open(What::Quick(Quick::Connections), None, None);
            }
            VK_ESCAPE if self.home_field() == Some(Field::Settings) && self.st.search_return.is_some() => return self.act(Act::BackToSearch, self.keyboard()),
            VK_ESCAPE if matches!(self.panel(), Some(What::Home(_))) && self.st.calendar_page.is_some() => return self.act(Act::PickDate(None, 0), self.keyboard()),
            VK_ESCAPE if matches!(self.panel(), Some(What::Home(_))) && self.st.agenda_open => return self.act(Act::Agenda(false), self.keyboard()),
            VK_ESCAPE if self.panel() == Some(&What::Welcome(SetupStep::SignIn)) => {
                return self.open(What::Welcome(SetupStep::Music), None, None);
            }
            VK_ESCAPE => {
                match self.st.field {
                    Some(f) if !self.st.draft(f).is_empty() && matches!(f, Field::Search | Field::Filter | Field::Clips | Field::Settings) => {
                        self.st.drafts.insert(f, TextBox::default());
                        self.dirty |= topic::EDIT;
                        self.edited(f);
                    }
                    Some(Field::WifiPassword) => {
                        self.set_field(None);
                        self.forget_password();
                        self.dirty |= topic::VIEW;
                    }
                    _ => self.close(true),
                }
                return;
            }
            _ if self.clips_key(k, ctrl) => return,
            VK_TAB if !self.st.palette || menu || !searching => return self.step(if shift { -1 } else { 1 }),
            VK_UP | VK_DOWN if menu || self.panel() == Some(&What::MediaSources) => return self.step(if k == VK_UP { -1 } else { 1 }),
            VK_RETURN | VK_SPACE if menu && self.focus.is_none() => return self.step(1),
            VK_RETURN | VK_SPACE if menu => return self.press_focus(false),
            _ if menu => return,
            VK_UP | VK_DOWN | VK_TAB if searching && self.focus.is_none() => {
                let n = self.st.results.len();
                if n > 0 {
                    self.st.selected = if self.st.selected >= n { 0 } else { (self.st.selected + if k == VK_UP || k == VK_TAB && shift { n - 1 } else { 1 }) % n };
                    self.st.reveal_result();
                    self.dirty |= topic::SEARCH;
                }
                return;
            }
            VK_RETURN if self.focus.is_none() => {
                if self.st.field == Some(Field::Settings) && !self.st.draft(Field::Settings).trim().is_empty() {
                    let (id, slot) = self.shown.settings_pin().map_or((self.st.monitor, Slot::Sheet), |p| (p.panel.monitor, p.slot));
                    let hit = self.screen(id).and_then(|s| s.surface(slot)).and_then(|s| {
                        s.page.order().into_iter().find_map(|p| {
                            let act = &s.page.spot(p)?.act;
                            matches!(act, Act::Setting(_, _)).then(|| act.clone())
                        })
                    });
                    if let Some(act) = hit {
                        self.act(act, self.keyboard());
                    }
                } else if searching {
                    let hit = self.st.results.get(self.st.selected).cloned();
                    if let Some(h) = hit {
                        let admin = h.more.iter().find(|m| ctrl && matches!(m.2, Act::Admin(_))).map(|m| m.2.clone());
                        self.act(admin.unwrap_or(h.act), self.keyboard());
                    }
                } else if let Some(f) = self.st.field {
                    self.submit(f);
                } else if let Some(What::Welcome(n)) = self.panel() {
                    self.act(n.next(), self.keyboard());
                }
                return;
            }
            VK_RETURN | VK_SPACE if self.focus.is_some() => return self.press_focus(false),
            VK_APPS | VK_F10 if (k == VK_APPS || shift) && !menu => return self.press_focus(true),
            _ => {}
        }
        if let (Some(f), None) = (self.st.field, self.focus) {
            if self.edit_key(f, k, ctrl, shift) {
                self.edited(f);
            }
            if !matches!(k, VK_UP | VK_DOWN) {
                return;
            }
        }
        match k {
            VK_UP | VK_DOWN if self.nudge(if k == VK_UP { 0.05 } else { -0.05 }, true) => {}
            VK_LEFT | VK_RIGHT if self.nudge(if k == VK_LEFT { -0.05 } else { 0.05 }, false) => {}
            VK_LEFT => self.go(-1.0, 0.0),
            VK_RIGHT => self.go(1.0, 0.0),
            VK_UP => self.go(0.0, -1.0),
            VK_DOWN => self.go(0.0, 1.0),
            _ => {}
        }
    }
    /// An action started from the keyboard happens on the open panel.
    pub fn keyboard(&self) -> At {
        let monitor = self.shown.panel.as_ref().map_or(self.st.monitor, |p| p.monitor);
        let r = self.screens.iter().find(|s| s.m.id == monitor).and_then(|s| s.island(Island::Pill)).unwrap_or_default();
        At { monitor, slot: Slot::Pop, from: r, x: r.cx(), y: r.y }
    }
    /// The surface that has the keyboard.
    pub fn front(&self) -> Option<(usize, Slot)> {
        let Some(p) = self.shown.menu.as_ref().or(self.shown.panel.as_ref()) else {
            let selected = self.focus.map(|f| f.1).or_else(|| self.hover.map(|h| h.1));
            let pin = self.shown.pinned.iter().find(|p| Some(p.slot) == selected).or_else(|| self.shown.settings_pin()).or_else(|| self.shown.pinned.last())?;
            return Some((self.screens.iter().position(|s| s.m.id == pin.panel.monitor)?, pin.slot));
        };
        let n = self.screens.iter().position(|s| s.m.id == p.monitor)?;
        if self.st.side_by_side && self.shown.menu.is_none() {
            if let Some((_, slot @ (Slot::Player | Slot::Pop), _)) = self.focus {
                if self.screens[n].surface(slot).is_some() {
                    return Some((n, slot));
                }
            }
        }
        let slot = [Slot::Menu, Slot::Sheet, Slot::Pop].into_iter().find(|s| self.screens[n].surface(*s).is_some());
        Some((n, slot.or_else(|| crate::overlay::grows_from(&self.st, p.monitor, &p.what).map(Slot::Bar))?))
    }
    /// Move the focus along the reading order.
    pub fn focus_matching(&mut self, matches: impl Fn(&Act) -> bool) {
        let Some((n, slot)) = self.front() else { return };
        let place = self.screens[n].surface(slot).and_then(|surface| surface.page.order().into_iter().find(|p| surface.page.spot(*p).is_some_and(|s| matches(&s.act))));
        if let Some(p) = place {
            if self.focus != Some((self.screens[n].input, slot, p)) {
                self.focus_on(n, slot, p);
            }
        } else {
            self.show_focus(None);
        }
    }
    pub fn back_from_sources(&mut self) {
        if let Some(w) = self.st.source_back.take() {
            let monitor = self.shown.panel.as_ref().map(|p| p.monitor);
            self.open(w, monitor, None);
        } else {
            self.close(true);
        }
    }

    fn step(&mut self, by: isize) {
        let Some((n, slot)) = self.front() else { return };
        let screen = &self.screens[n];
        let slots: &[Slot] = if self.st.side_by_side && slot != Slot::Menu { &[Slot::Sheet, Slot::Player, Slot::Pop] } else { std::slice::from_ref(&slot) };
        let mut all = Vec::new();
        for &s in slots {
            if let Some(surface) = screen.surface(s) {
                all.extend(surface.page.order().into_iter().map(|p| (s, p)));
            }
        }
        if all.is_empty() {
            return;
        }
        let now = self
            .focus
            .and_then(|(_, s, p)| all.iter().position(|place| *place == (s, p)))
            .or_else(|| self.st.field.and_then(|f| all.iter().position(|&(s, p)| matches!(screen.spot(s, p).map(|(s, _)| &s.act), Some(Act::Field(g)) if *g == f))));
        let next = match now {
            Some(i) => (i as isize + by).rem_euclid(all.len() as isize) as usize,
            None if by < 0 => all.len() - 1,
            None => 0,
        };
        self.focus_on(n, all[next].0, all[next].1);
    }
    /// Move the focus to the nearest place in a direction.
    fn go(&mut self, dx: f32, dy: f32) {
        let Some((n, slot)) = self.front() else { return };
        let Some(s) = self.screens[n].surface(slot) else { return };
        let all: Vec<(Place, Rect)> = s.page.order().into_iter().filter_map(|p| Some((p, s.page.place(p)?))).collect();
        let here = match self.focus.filter(|f| f.1 == slot).and_then(|f| s.page.place(f.2)) {
            Some(r) => r,
            None => match self.st.field.and_then(|f| s.page.edit(f)) {
                Some((r, _)) => r,
                None => return self.step(1),
            },
        };
        let best = all
            .into_iter()
            .filter_map(|(p, r)| {
                let (ox, oy) = (r.cx() - here.cx(), r.cy() - here.cy());
                let (along, across) = if dx != 0.0 { (ox * dx, (oy.abs() - (r.h + here.h) / 2.0).max(0.0)) } else { (oy * dy, (ox.abs() - (r.w + here.w) / 2.0).max(0.0)) };
                let edge = if dx != 0.0 { along - (r.w + here.w) / 2.0 } else { along - (r.h + here.h) / 2.0 };
                (edge > -4.0 && along > 1.0).then(|| (p, edge.max(0.0) + across * 3.0 + if dx != 0.0 { oy.abs() } else { ox.abs() } * 0.2))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((p, _)) = best {
            self.focus_on(n, slot, p);
        }
    }
    fn focus_on(&mut self, n: usize, slot: Slot, p: Place) {
        let act = self.screens[n].spot(slot, p).map(|s| s.0.act.clone());
        if let Some(Act::Result(i, rev)) = act {
            if rev != self.st.result_revision {
                return;
            }
            self.st.selected = i;
            self.st.reveal_result();
            self.dirty |= topic::SEARCH;
            if self.st.palette {
                self.show_focus(None);
                self.set_field(Some(Field::Search));
                return;
            }
        }
        if let Some(Act::Field(f)) = act {
            // A field shows its own caret.
            self.show_focus(None);
            self.set_field(Some(f));
            return;
        }
        if self.st.field.is_some() && self.st.field != self.home_field() {
            self.set_field(None);
        }
        self.show_focus(Some((self.screens[n].input, slot, p)));
    }
    pub fn show_focus(&mut self, f: Option<(isize, Slot, Place)>) {
        if f.is_none() && self.focus.is_none() {
            return;
        }
        if let Some((w, slot, _)) = self.focus.filter(|o| f.is_none_or(|n| (n.0, n.1) != (o.0, o.1))) {
            if let Some(n) = self.index(w) {
                let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.focus(cx, &s.what.clone(), None));
            }
        }
        self.focus = f;
        if let Some((w, slot, p)) = f {
            if let Some(n) = self.index(w) {
                let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.focus(cx, &s.what.clone(), Some(p)));
                self.focus_name = self.screens[n].spot(slot, p).map(|s| s.0.label.clone()).unwrap_or_default();
            }
        }
        crate::uia::focused(self);
    }
    fn press_focus(&mut self, menu: bool) {
        let Some((w, slot, p)) = self.focus else { return };
        let Some(n) = self.index(w) else { return };
        let Some((s, r)) = self.screens[n].spot(slot, p).map(|(s, r)| (s.clone(), r)) else { return };
        if let Act::Result(i, rev) = s.act {
            if self.st.selected != i || rev != self.st.result_revision {
                return;
            }
        }
        // Shift+F10 opens the normal menu, never the Shift+right click action (End task).
        let act = if menu { s.alt } else { s.act };
        let (x, y) = if matches!(act, Act::Tray(_) | Act::TrayMenu(_)) { r.center_point() } else { (r.x, r.bottom()) };
        self.act(act, At { monitor: self.screens[n].m.id, slot, from: r, x, y });
    }
    /// Arrow keys on a slider change it.
    fn nudge(&mut self, by: f32, vertical: bool) -> bool {
        let Some((w, slot, p)) = self.focus else { return false };
        let Some(n) = self.index(w) else { return false };
        let Some((Act::Slide(s), v)) = self.screens[n].spot(slot, p).filter(|(s, _)| !vertical || s.axis == Axis::Vertical).map(|(s, _)| (s.act.clone(), s.value)) else { return false };
        self.slide_to(&s, (v + by).clamp(0.0, 1.0));
        self.slide_end(&s);
        true
    }
    /// After repainting: places have new numbers or are gone, and pages may be new.
    pub fn check_focus(&mut self) {
        // A list changed under its chrome: a place kept by number would be another control.
        let swapped: Vec<(isize, Slot)> = self.screens.iter_mut().flat_map(|s| s.swapped().into_iter().map(move |slot| (s.input, slot))).collect();
        if let Some((w, slot, p)) = self.focus.filter(|f| swapped.contains(&(f.0, f.1))) {
            // The tab that was pressed is still there, and the keyboard goes on from it.
            let name = self.index(w).and_then(|n| self.screens[n].spot(slot, p)).map(|s| s.0.label.as_str());
            if name != Some(self.focus_name.as_str()) {
                self.show_focus(None);
            }
        }
        if self.hover.is_some_and(|h| swapped.contains(&(h.0, h.1))) {
            self.hover = None;
        }
        if std::mem::take(&mut self.focus_tray) && self.panel() == Some(&What::Quick(Quick::Main)) && self.shown.menu.is_none() {
            if let Some((n, slot)) = self.front() {
                let p = self.screens[n].surface(slot).and_then(|s| first_tray(s.page.order().into_iter().filter_map(|p| Some((p, &s.page.spot(p)?.act)))));
                if let Some(p) = p {
                    self.focus_on(n, slot, p);
                }
            }
        } else if let Some((w, slot, p)) = self.focus {
            let there = self.index(w).is_some_and(|n| self.screens[n].spot(slot, p).is_some());
            self.show_focus(there.then_some((w, slot, p)));
        }
        if let (Some((w, x, y)), Grab::None) = (self.pointer, &self.grab) {
            if let Some(n) = self.index(w) {
                let over = self.hover;
                let hit = self.screens[n].hit(&self.st, x, y).map(|(s, p)| (w, s, p));
                if hit == over {
                    if let Some((_, slot, place)) = over {
                        let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.hover(cx, place));
                    }
                } else {
                    self.point(n, Some((x, y)));
                }
            }
        }
        if self.st.field.is_some() {
            if let Some((n, slot)) = self.front() {
                let s = &self.screens[n];
                if let Some(r) = s.surface(slot).and_then(|f| Some(f.page.caret()?.offset(f.rect.x, f.rect.y))) {
                    let r = crate::surface::px(r, s.scale);
                    win::caret(s.input, r.x as i32, r.y as i32, r.h as i32);
                }
            }
        }
    }

    // Keys pressed anywhere, from the hook.

    pub fn key(&mut self, k: keys::Key) {
        use keys::Key;
        let toggle = |a: &mut App, w: What| {
            if a.panel() == Some(&w) && !a.soft {
                a.close(true)
            } else {
                a.open(w, Some(a.here()), None)
            }
        };
        match k {
            Key::Win => {
                if self.start_from_game() {
                    return;
                }
                if self.shown.panel.is_some() && !self.soft && self.panel() != Some(&What::Start) {
                    self.close(true)
                } else {
                    toggle(self, What::Start)
                }
            }
            Key::Search => toggle(self, What::Start),
            Key::Clips => toggle(self, What::Clips),
            Key::Quick => toggle(self, What::Quick(Quick::Main)),
            Key::Tray => {
                self.open(What::Quick(Quick::Main), Some(self.here()), None);
                if self.st.bar_on(self.st.monitor).quick.layout == smooth_core::config::QuickStyle::Compact {
                    self.st.more_quick = true;
                }
                // The icons only have places once Quick settings has been painted.
                self.focus_tray = true;
            }
            Key::App(n, new) => {
                // Counted along the bar of the main screen, whatever the others show.
                let at = At { monitor: self.st.main, ..self.keyboard() };
                if let Some(id) = self.st.tasks_on(at.monitor).get(n).map(|t| t.id.clone()) {
                    self.act(if new { Act::NewWindow(id) } else { Act::App(id) }, at);
                }
            }
            Key::VolumeUp => self.volume(2),
            Key::Space(i) => self.open_space(i),
            Key::VolumeDown => self.volume(-2),
            Key::Mute => {
                self.st.volume_of = None;
                let _ = self.to.audio.send(audio::Cmd::ToggleMute);
                self.st.sound.muted ^= true;
                self.volume_shown();
            }
            Key::Switch(back) => {
                if self.st.switch.is_empty() {
                    self.windows();
                    self.switch_all = self.st.wins.iter().map(|w| w.hwnd).collect();
                    self.st.switch = self.switch_all.clone();
                    self.st.selected = 0;
                    self.st.drafts.remove(&Field::Filter);
                    // A quick press switches at once, without showing anything.
                    self.after(Tick::Switcher, 90);
                }
                self.choose(if back { -1 } else { 1 });
            }
            Key::SwitchKey(k) => self.switch_key(VIRTUAL_KEY(k)),
            Key::SwitchDone => {
                let to = self.st.switch.get(self.st.selected).copied();
                self.end_switch();
                if let Some(h) = to {
                    wins::activate(h);
                }
            }
        }
    }
    fn choose(&mut self, by: isize) {
        let n = self.st.switch.len();
        if n > 0 {
            self.st.selected = (self.st.selected as isize + by).rem_euclid(n as isize) as usize;
            self.dirty |= topic::VIEW;
        }
    }
    pub fn open_switcher(&mut self) {
        if keys::SWITCHING.load(Relaxed) && !self.switch_all.is_empty() {
            self.open(What::Switcher, Some(self.here()), None);
        }
    }
    pub fn end_switch(&mut self) {
        self.cancel(Tick::Switcher);
        keys::SWITCHING.store(false, Relaxed);
        self.st.switch.clear();
        self.switch_all.clear();
        if self.panel() == Some(&What::Switcher) {
            self.close(false);
        }
    }
    fn switch_key(&mut self, k: VIRTUAL_KEY) {
        let filter = !self.st.draft(Field::Filter).is_empty();
        match k {
            VK_ESCAPE => return self.end_switch(),
            VK_LEFT => return self.choose(-1),
            VK_RIGHT => return self.choose(1),
            VK_UP | VK_DOWN => return self.go_switcher(if k == VK_UP { -1.0 } else { 1.0 }),
            VK_DELETE => {
                if let Some(h) = self.st.switch.get(self.st.selected).copied() {
                    wins::close(h);
                    self.st.switch.retain(|x| *x != h);
                    self.switch_all.retain(|x| *x != h);
                    self.st.selected = self.st.selected.min(self.st.switch.len().saturating_sub(1));
                    self.dirty |= topic::VIEW;
                }
                return;
            }
            VK_RETURN => return self.key(keys::Key::SwitchDone),
            VIRTUAL_KEY(0x31..=0x39) if !filter => {
                let i = (k.0 - VK_1.0) as usize;
                if i < self.st.switch.len() {
                    self.st.selected = i;
                    self.key(keys::Key::SwitchDone);
                }
                return;
            }
            VK_BACK => self.st.drafts.entry(Field::Filter).or_default().delete(Move::Left),
            _ => {
                let c = unsafe { char::from_u32(MapVirtualKeyW(k.0 as u32, MAPVK_VK_TO_CHAR) & 0xffff) };
                let Some(c) = c.filter(|c| c.is_alphanumeric() || *c == ' ') else { return };
                self.st.drafts.entry(Field::Filter).or_default().insert(&c.to_lowercase().to_string());
            }
        }
        self.filter_switcher();
    }
    /// One row up or down.
    fn go_switcher(&mut self, dy: f32) {
        let Some((n, slot)) = self.front() else { return };
        let Some(s) = self.screens[n].surface(slot) else { return };
        let Some(here) = s.page.out.spots.get(self.st.selected).map(|s| s.r) else { return };
        let best = s.page.out.spots.iter().enumerate().filter(|(_, s)| (s.r.y - here.y) * dy > 1.0).min_by(|a, b| {
            let d = |r: &Rect| (r.y - here.y).abs() * 10.0 + (r.cx() - here.cx()).abs();
            d(&a.1.r).total_cmp(&d(&b.1.r))
        });
        if let Some((i, _)) = best {
            self.st.selected = i;
            self.dirty |= topic::VIEW;
        }
    }
    fn filter_switcher(&mut self) {
        let q = self.st.draft(Field::Filter).trim().to_string();
        let st = &self.st;
        let fits = |h: &isize| {
            let Some(w) = st.wins.iter().find(|w| w.hwnd == *h) else { return false };
            let app = st.owner.get(h).map(|o| st.app_name(o)).unwrap_or_default();
            q.is_empty() || smooth_core::search::score(&q, &app).max(smooth_core::search::score(&q, &w.title)).is_some()
        };
        let v: Vec<isize> = self.switch_all.iter().filter(|h| fits(h)).copied().collect();
        self.st.switch = v;
        self.st.selected = 0;
        self.dirty |= topic::VIEW | topic::EDIT;
        if self.waiting(Tick::Switcher) {
            self.later(Tick::Switcher, 0);
        }
    }

    /// Put a panel that opened by itself under the user's control.
    fn keep_open(&mut self, h: isize) {
        self.soft = false;
        self.cancel(Tick::Unhover);
        if !self.run.hands_off {
            win::focus(h);
        }
    }

    // Dragging from other programs.

    pub fn dragged(&mut self, h: isize, at: Option<(i32, i32)>) {
        let Some(n) = self.index(h) else { return };
        match at {
            Some((x, y)) => {
                self.at_the_edge(n);
                let (x, y) = self.screens[n].point(x, y);
                let on_pill = matches!(self.screens[n].hit(&self.st, x, y), Some((Slot::Bar(Island::Pill), _)));
                if on_pill && self.shown.panel.is_none() && self.st.cfg.home.stash {
                    self.st.agenda_open = false;
                    self.st.calendar_page = None;
                    (self.st.tab, self.st.day) = (Tab::Stash, self.st.today());
                    if let (m, Some(r)) = (self.screens[n].m.id, self.screens[n].island(Island::Pill)) {
                        self.open_soft(What::Home(Island::Pill), m, r);
                    }
                }
                self.cancel(Tick::Unhover);
            }
            None => self.after(Tick::Unhover, 350),
        }
    }
    pub fn dropped(&mut self, _h: isize, _at: (i32, i32), files: Vec<String>, text: Option<String>) {
        use smooth_core::stash::StashKind;
        if !files.is_empty() {
            self.keep(StashKind::Files(files));
        } else if let Some(t) = text.filter(|t| !t.trim().is_empty()) {
            self.keep(StashKind::Text(t));
        }
        self.after(Tick::Unhover, 1200);
    }
    /// Asked for by a screen reader.
    pub fn asked(&mut self, h: isize, id: usize, what: Ask) {
        let Some((slot, place)) = crate::uia::decode(id) else { return };
        let Some(n) = self.index(h) else { return };
        let Some((s, r)) = self.screens[n].spot(slot, place).map(|(s, r)| (s.clone(), r)) else { return };
        if crate::uia::control(slot, place, &s.act, self.st.mods.epoch) != id {
            return;
        }
        match (what, &s.act) {
            (Ask::Focus, _) => self.focus_on(n, slot, place),
            (Ask::Value(v), Act::Slide(x)) => {
                self.slide_to(x, v);
                self.slide_end(x);
            }
            (Ask::Text(t), Act::Field(f)) => {
                self.set_field(Some(*f));
                self.st.drafts.insert(*f, TextBox::new(&t));
                self.dirty |= topic::EDIT;
                self.edited(*f);
            }
            _ => self.act(s.act, At { monitor: self.screens[n].m.id, slot, from: r, x: r.x, y: r.bottom() }),
        }
    }

    /// Beside the pointer, far enough for its shadow not to change the colour being picked.
    pub fn cursor_tip(&mut self, text: String, x: i32, y: i32) {
        let id = util::monitor_at(x, y);
        let Some(s) = self.screens.iter().find(|s| s.m.id == id) else { return };
        let (ux, uy) = s.point(x - s.m.x, y - s.m.y);
        let side = if ux + 180.0 > s.ctx.w { -90.0 } else { 90.0 };
        self.shown.picker = Some(Panel { what: What::Tip(text), monitor: id, from: rect(ux + side - 20.0, uy + 10.0, 40.0, 20.0) });
        self.dirty |= topic::VIEW;
    }
}

fn first_tray<'a>(mut spots: impl Iterator<Item = (Place, &'a Act)>) -> Option<Place> {
    spots.find_map(|(p, a)| matches!(a, Act::Tray(_)).then_some(p))
}

fn pointer_moved(origin: &mut Option<(i32, i32)>, at: (i32, i32)) -> bool {
    match *origin {
        Some(start) if (at.0 - start.0).abs().max((at.1 - start.1).abs()) <= 4 => false,
        Some(_) => {
            *origin = None;
            true
        }
        None => true,
    }
}

impl App {
    fn start_target(&mut self, n: usize, src: &StartTile, x: f32, y: f32) {
        let target = (|| {
            let screen = &self.screens[n];
            let (Slot::Pop, Some(p)) = screen.hit(&self.st, x, y)? else { return None };
            let (spot, r) = screen.spot(Slot::Pop, p)?;
            if matches!(spot.act, Act::FolderBack) {
                if let StartTile::App(id) = src {
                    return Some(Edit::Out(id.clone()));
                }
            }
            let Act::StartTile(dest) = &spot.act else { return None };
            if src == dest {
                return None;
            }
            let edge = (x - r.cx()).abs() > r.w * 0.29;
            match (src, dest) {
                (StartTile::App(a), StartTile::App(b)) if !edge && self.st.folder().is_none() => Some(Edit::Create(a.clone(), b.clone(), String::new())),
                (StartTile::App(a), StartTile::Folder(b)) if !edge => Some(Edit::Add(a.clone(), b.clone())),
                _ => Some(Edit::Place(src.clone(), dest.clone(), x > r.cx())),
            }
        })();
        if self.st.start.target != target {
            self.cancel(Tick::FolderPreview);
            if matches!(target, Some(Edit::Create(..))) {
                self.later(Tick::FolderPreview, 350);
            }
            self.st.start.target = target;
            self.st.start.ready = false;
            self.dirty |= topic::VIEW;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn win_b_skips_controls_and_hidden_icons() {
        let controls = [(Place::Chrome(0), &Act::Wifi(true))];
        assert_eq!(first_tray(controls.into_iter()), None);
        let icons = [(Place::Chrome(1), &Act::Tray(3)), (Place::Chrome(2), &Act::Tray(6))];
        assert_eq!(first_tray(controls.into_iter().chain(icons)), Some(Place::Chrome(1)));
    }

    #[test]
    fn switcher_ignores_still_cursor_until_it_moves() {
        let mut origin = Some((500, 300));
        assert!(!pointer_moved(&mut origin, (500, 300)));
        assert!(!pointer_moved(&mut origin, (504, 297)));
        assert_eq!(origin, Some((500, 300)));
        assert!(pointer_moved(&mut origin, (505, 300)));
        assert_eq!(origin, None);
        assert!(pointer_moved(&mut origin, (500, 300)));
    }
}
