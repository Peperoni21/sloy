//! One screen: its two windows, the islands and whatever is open above them.
use crate::clips::Flight;
use crate::layout;
use crate::state::*;
use crate::surface::{px, Cx, Place, Surface};
use crate::ui::{Ctx, Spot};
use crate::views;
use crate::win;
use smooth_compose::liquid::{Capture, Liquid};
use smooth_compose::parts::{Frame, Lens};
use smooth_compose::play::{Away, Carrier, Held, Touch};
use smooth_compose::{Backdrop, Bitmap, Gfx, GlassStyle, Layer, Shape, Thumbs};
use smooth_core::config::{Edge, Island};
use smooth_core::{rect, Rect};
use smooth_motion::Motion;
use smooth_platform::taskbar::Strip;
use smooth_platform::util::Monitor;
use smooth_platform::wins::Landing;
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;

#[cfg(test)]
mod benchmark;

fn between_capsules(row: impl Iterator<Item = Rect>, x: f32, y: f32) -> Option<(f32, f32)> {
    let (mut left, mut right) = (f32::NEG_INFINITY, f32::INFINITY);
    for r in row.filter(|r| y >= r.y - 2. && y <= r.bottom() + 2.) {
        if r.right() <= x {
            left = left.max(r.right());
        } else if r.x >= x {
            right = right.min(r.x);
        } else {
            return None;
        }
    }
    (left.is_finite() && right.is_finite() && right > left).then_some((left, right))
}

#[test]
fn gap_light_never_extends_beyond_the_row() {
    let row = [rect(0., 8., 42., 40.), rect(50., 12., 84., 32.)];
    assert_eq!(between_capsules(row.into_iter(), 46., 24.), Some((42., 50.)));
    assert_eq!(between_capsules(row.into_iter(), 46., 62.), None);
    assert_eq!(between_capsules(row.into_iter(), 136., 24.), None);
    assert_eq!(between_capsules(row.into_iter(), -1., 24.), None);
}

/// Something open on a screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Panel {
    pub what: What,
    pub monitor: isize,
    /// What it belongs to: an island, a button, the point of a click.
    pub from: Rect,
}

/// A window taken from the bar by its picture, on its way to another place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cargo {
    pub win: isize,
    /// The pointer, on the desktop, and where on the picture it holds it, in units of the interface.
    pub at: (i32, i32),
    pub grip: (f32, f32),
    /// The part of the desktop where letting go puts it back.
    pub home: Rect,
    /// Where it goes when it is let go now, if anywhere.
    pub to: Option<Landing>,
}

/// Which island a panel grows out of, if it does.
pub fn grows_from(st: &State, monitor: isize, w: &What) -> Option<Island> {
    let owner = if st.cfg.bar.floating_panels {
        return None;
    } else if let What::Widget(i @ Island::Mod(_)) = w {
        Some(if st.cfg.bar.order.contains(i) { *i } else { Island::Pill })
    } else {
        panel_owner(w)
    }?;
    (st.bar_island(monitor, owner) && st.bar_background(monitor, owner)).then_some(owner)
}

/// The island that normally expands, even when the panel is set to float.
pub fn panel_owner(w: &What) -> Option<Island> {
    match w {
        What::Home(i) => Some(*i),
        What::MediaSources | What::Player | What::Music | What::Code | What::Clips | What::Shot | What::Update => Some(Island::Pill),
        What::Quick(_) => Some(Island::Status),
        What::Widget(i @ Island::Mod(_)) => Some(*i),
        _ => None,
    }
}
pub fn in_the_middle(w: &What) -> bool {
    matches!(w, What::Settings(_) | What::Welcome(_) | What::Switcher)
}

pub fn pill_panel(st: &State, monitor: isize, what: &What) -> bool {
    st.detached_pill(monitor) && (panel_owner(what) == Some(Island::Pill) || matches!(what,What::Widget(i @ Island::Mod(_)) if !st.cfg.bar.order.contains(i)))
}

pub fn floating_rect(st: &State, ctx: Ctx, what: &What, from: Rect, size: (f32, f32), over_apps: bool) -> Rect {
    match what {
        What::Settings(_) => layout::settings_rect(st, ctx, size),
        w if in_the_middle(w) => layout::middle(ctx, size),
        What::Palette => layout::palette(st, ctx, size),
        What::Start => layout::start(st, ctx, size),
        What::Menu(_) => layout::at(st, ctx, from.x, from.y, size),
        What::Tip(_) => layout::above(st, ctx, from, size, if over_apps { 19.0 } else { 9.0 }),
        w if pill_panel(st, ctx.monitor, w) => layout::pill_panel(layout::pill_bounds(st, ctx), from, size, true),
        w if panel_owner(w).is_some() => layout::popover(st, ctx, from, size),
        _ => layout::above(st, ctx, from, size, 10.0),
    }
}

fn pill_zone(width: f32) -> Rect {
    let w = width.min(240.);
    rect((width - w) * 0.5, 0., w, 3.)
}
fn edge_enabled(manual: bool, full: bool) -> bool {
    manual && !full
}

/// The only wakeups are the two deadlines. Mouse leave cancels a pending reveal.
#[derive(Default)]
pub struct PillEdge {
    pub shown: bool,
    deadline: Option<Instant>,
}
impl PillEdge {
    pub fn update(&mut self, now: Instant, zone: bool, hold: bool) -> Option<Instant> {
        if hold {
            self.shown = true;
        }
        if self.shown == (zone || hold) {
            self.deadline = None;
        } else {
            let at = self.deadline.get_or_insert(now + Duration::from_millis(if self.shown { 400 } else { 250 }));
            if now >= *at {
                self.shown = !self.shown;
                self.deadline = None;
            }
        }
        self.deadline
    }
}

/// How much of the bar a screen shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Here,
    Row,
    /// Only the pill, because it has something to say.
    Pill,
    /// Nothing of it, but there is a panel in the middle of the screen.
    Panel,
    /// Nothing at all, and the window is gone too.
    Gone,
}

/// What decides about that.
#[derive(Clone, Copy, Debug, Default)]
pub struct Scene {
    /// The bar is not wanted right now.
    pub away: bool,
    /// The pointer called it back.
    pub revealed: bool,
    /// Something belonging to the bar is open.
    pub used: bool,
    pub middle: bool,
    pub news: bool,
}
impl Side {
    pub fn row(self) -> bool {
        matches!(self, Side::Here | Side::Row)
    }
    pub fn with_pill(mut scene: Scene, visible: bool) -> Side {
        scene.news = visible;
        match Self::of(scene) {
            Self::Here if !visible => Self::Row,
            side => side,
        }
    }
    pub fn of(s: Scene) -> Side {
        match s {
            _ if !s.away || s.revealed || s.used => Side::Here,
            _ if s.news => Side::Pill,
            _ if s.middle => Side::Panel,
            _ => Side::Gone,
        }
    }
    pub fn shows(self, i: Island) -> bool {
        match self {
            Side::Here => true,
            Side::Row => i != Island::Pill,
            Side::Pill => i == Island::Pill,
            Side::Panel | Side::Gone => false,
        }
    }
}

#[derive(Clone)]
pub struct IslandDrag {
    pub input: isize,
    pub kind: Island,
    pub x: f32,
    /// Keep the point originally pressed under the pointer even if a track changes width.
    pub grip: f32,
    pub order: Vec<Island>,
}

#[derive(Default, Clone)]
pub struct Shown {
    pub panel: Option<Panel>,
    pub pinned: Vec<Pinned>,
    pub menu: Option<Panel>,
    pub tip: Option<Panel>,
    /// The colour preview outlives hover and the bar itself.
    pub picker: Option<Panel>,
    pub held: Option<IslandDrag>,
    pub moving_pill: Option<(isize, Rect)>,
    pub cargo: Option<Cargo>,
}

#[derive(Clone)]
pub struct Pinned {
    pub desktop: bool,
    pub slot: Slot,
    pub panel: Panel,
    pub rect: Rect,
}

impl Shown {
    pub fn settings_pin(&self) -> Option<&Pinned> {
        self.pinned.iter().find(|p| matches!(p.panel.what, What::Settings(_)))
    }

    pub fn pin_for(&self, what: &What) -> Option<&Pinned> {
        self.pinned.iter().find(|p| p.panel.what == *what)
    }

    pub fn showing(&self, what: &What) -> bool {
        self.panel.as_ref().is_some_and(|p| p.what == *what) || self.pin_for(what).is_some()
    }

    /// Keep a separate destination, so a change in the row cannot drag the widget along.
    pub fn detach(&mut self, st: &State, ctx: Ctx, current: Rect) -> Option<Slot> {
        let panel = self.panel.as_ref()?;
        if panel.monitor != ctx.monitor || self.pin_for(&panel.what).is_some() {
            return None;
        }
        let rect = match panel.what {
            // A sheet already clears the bar. Keep the point under the pointer,
            // even if a small screen leaves no empty space beside other pins.
            What::Settings(_) if self.settings_pin().is_none() => current,
            What::Widget(Island::Apps) => return None,
            What::Widget(_) | What::Music | What::Player | What::Weather => {
                let others = self.pinned.iter().filter(|p| p.panel.monitor == ctx.monitor).map(|p| p.rect);
                layout::detached(st, ctx, current, others)?
            }
            _ => return None,
        };
        let id = (0..).find(|&id| self.pinned.iter().all(|p| p.slot != Slot::Pinned(id)))?;
        let slot = Slot::Pinned(id);
        self.pinned.push(Pinned { slot, panel: self.panel.take()?, rect, desktop: false });
        Some(slot)
    }
}

/// The layers of a screen, from the top.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Menu,
    Sheet,
    Pop,
    Player,
    Pinned(usize),
    Bar(Island),
}

impl Slot {
    pub fn music(st: &State) -> Self {
        grows_from(st, st.monitor, &What::Music).map_or(Self::Pop, Self::Bar)
    }
}

/// An island may be visible through the closing animation before it is safe to click.
fn defer_covered(row: &mut Vec<(Island, Rect)>, owner: Island, glass: Rect, scale: f32, present: impl Fn(Island) -> bool) -> Vec<(Island, Rect)> {
    let mut covered = Vec::new();
    row.retain(|&(i, r)| {
        let p = px(r, scale);
        let keep = i == owner || present(i) || p.right() <= glass.x || p.x >= glass.right() || p.bottom() <= glass.y || p.y >= glass.bottom();
        if !keep {
            covered.push((i, r));
        }
        keep
    });
    covered
}

/// Adjacent controls share one point on the edge. Their gaps shrink with
/// their widths, so the outermost widget cannot detach before its neighbour.
fn drop_at(r: Rect, owner: Rect, scale: f32) -> Shape {
    let d = 18.0_f32.min(r.w * 0.6).min(r.h * 0.6);
    let x = if r.cx() < owner.cx() { owner.x } else { owner.right() };
    Shape { rect: px(rect(x - d * 0.5, r.cy() - d * 0.5, d, d), scale), radius: d * scale * 0.5 }
}

fn panel_drop(target: Shape, scale: f32) -> Shape {
    let side = |length: f32| (length * 0.3).clamp(26. * scale, 110. * scale).min(length);
    let (w, h) = (side(target.rect.w), side(target.rect.h));
    Shape { rect: target.rect.center(w, h), radius: w.min(h) / 2. }
}

struct DesktopLayer {
    show: isize,
    input: isize,
    _target: DesktopWindowTarget,
    root: ContainerVisual,
    slots: Vec<Slot>,
    mask: Vec<win::RoundBox>,
}

impl DesktopLayer {
    fn new(gfx: &Gfx, m: &Monitor) -> Result<Self> {
        let (show, input) = win::pair(m.x, m.y, m.w, m.h)?;
        let create = || -> Result<Self> {
            let c = &gfx.compositor;
            let target = unsafe { c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(smooth_platform::util::hwnd(show), false)? };
            let root = c.CreateContainerVisual()?;
            target.SetRoot(&root)?;
            win::lower_pair(show, input);
            win::visible(show, true);
            win::visible(input, true);
            win::lower_pair(show, input);
            Ok(Self { show, input, _target: target, root, slots: vec![], mask: vec![] })
        };
        create().inspect_err(|_| {
            win::destroy(input);
            win::destroy(show);
        })
    }
}

impl Drop for DesktopLayer {
    fn drop(&mut self) {
        win::destroy(self.input);
        win::destroy(self.show);
    }
}

pub struct Overlay {
    pub m: Monitor,
    pub pill_edge: PillEdge,
    pub scale: f32,
    pub ctx: Ctx,
    pub show: isize,
    pub input: isize,
    gfx: Rc<Gfx>,
    _target: DesktopWindowTarget,
    /// The islands, and what opens above them.
    bars: ContainerVisual,
    pins: ContainerVisual,
    desktop: Option<DesktopLayer>,
    panels: ContainerVisual,
    touch: Touch,
    style: GlassStyle,
    wall: Option<Layer>,
    liquid: Option<Liquid>,
    liquid_wall: Option<Rc<Bitmap>>,
    liquid_retry: Option<Instant>,
    release_liquid: Option<Instant>,
    gap_cursor: Option<((i32, i32), Instant)>,
    lens: Lens,
    thumbs: Thumbs,
    thumbs_at: Option<Instant>,
    strip: Option<Strip>,
    pub bar: Vec<(Island, Surface)>,
    pub pinned: Vec<(Slot, Surface)>,
    restoring: Option<Island>,
    /// Visuals below the closing pane, absent from the hit map and accessibility tree.
    rejoining: Vec<(Island, Surface)>,
    /// What takes each of them over the edge and back.
    carriers: Vec<(Island, Carrier)>,
    pop: Option<Surface>,
    /// The last button pressed, even when two popovers share a clamped position.
    pop_origin: Option<Shape>,
    sheet: Option<Surface>,
    player: Option<Surface>,
    menu: Option<Surface>,
    tip: Option<Surface>,
    /// The picture under the pointer, and the outline and the shade of the place the window goes to.
    cargo: Option<Surface>,
    target: Option<[Frame; 2]>,
    leaving: Vec<(Surface, Option<Carrier>)>,
    /// Drag previews fading out after a drop, and when to remove them.
    fading_drags: Vec<(ContainerVisual, Instant)>,
    /// Only one screenshot can own the pill. Fading clipboard drags are independent.
    shot_flight: Option<ContainerVisual>,
    /// What is being dragged out of the stash.
    held: Option<Held>,
    region: Vec<win::RoundBox>,
    pub side: Side,
    /// The pill is out without the others, so it takes the middle of the screen.
    pill_anchor: layout::PillAnchor,
    alone: bool,
    /// What was out of sight goes to its new place unseen.
    unseen: bool,
    /// Something is full screen here, and the edge belongs to it.
    kept_off: bool,
    hide_at: Option<Instant>,
}

impl Overlay {
    pub fn new(gfx: &Rc<Gfx>, st: &State, m: &Monitor) -> Result<Overlay> {
        let (show, input) = win::pair(m.x, m.y, m.w, m.h)?;
        Self::inside(gfx, st, m, show, input).inspect_err(|_| {
            win::destroy(input);
            win::destroy(show);
        })
    }
    fn inside(gfx: &Rc<Gfx>, st: &State, m: &Monitor, show: isize, input: isize) -> Result<Overlay> {
        let scale = m.scale * st.cfg.general.size.factor();
        let c = &gfx.compositor;
        // Not the topmost layer: live pictures of windows go above it.
        let target = unsafe { c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(smooth_platform::util::hwnd(show), false)? };
        let root = c.CreateContainerVisual()?;
        target.SetRoot(&root)?;
        let (pins, bars, panels) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        let glow = st.pal.accent;
        let touch = Touch::new(gfx, (620.0 * scale, 150.0 * scale), glow.alpha(0.55))?;
        root.Children()?.InsertAtTop(&touch.visual)?;
        root.Children()?.InsertAtTop(&pins)?;
        root.Children()?.InsertAtTop(&bars)?;
        root.Children()?.InsertAtTop(&panels)?;
        let o = Overlay {
            ctx: Ctx { apps: 0, monitor: m.id, w: m.w as f32 / scale, h: m.h as f32 / scale },
            m: m.clone(),
            scale,
            show,
            input,
            gfx: gfx.clone(),
            _target: target,
            bars,
            pins,
            desktop: None,
            panels,
            touch,
            style: GlassStyle::new(gfx, Backdrop::Solid, scale, Self::shadow(st))?,
            wall: None,
            liquid: None,
            liquid_wall: None,
            liquid_retry: None,
            release_liquid: None,
            gap_cursor: None,
            lens: Lens::new(gfx)?,
            thumbs: Thumbs::new(show),
            thumbs_at: None,
            strip: None,
            bar: vec![],
            pinned: vec![],
            carriers: vec![],
            pop: None,
            pop_origin: None,
            sheet: None,
            player: None,
            menu: None,
            tip: None,
            cargo: None,
            target: None,
            leaving: vec![],
            restoring: None,
            rejoining: Vec::new(),
            fading_drags: vec![],
            shot_flight: None,
            held: None,
            region: vec![],
            side: Side::Here,
            pill_anchor: Default::default(),
            pill_edge: Default::default(),
            alone: false,
            unseen: false,
            kept_off: false,
            hide_at: None,
        };
        win::visible(show, true);
        win::visible(input, true);
        Ok(o)
    }
    fn shadow(st: &State) -> f32 {
        if st.pal.dark {
            1.0
        } else {
            0.55
        }
    }
    /// Pixels of the window as units of the interface.
    pub fn point(&self, x: i32, y: i32) -> (f32, f32) {
        (x as f32 / self.scale, y as f32 / self.scale)
    }

    /// Scale our visuals in the existing windows and keep the AppBar reservation.
    pub fn rescale(&mut self, st: &State) -> Result<()> {
        let scale = self.m.scale * st.cfg.general.size.factor();
        if self.scale != scale {
            let touch = Touch::new(&self.gfx, (620.0 * scale, 150.0 * scale), st.pal.accent.alpha(0.55))?;
            let children = self.touch.visual.Parent()?.Children()?;
            children.InsertBelow(&touch.visual, &self.bars)?;
            children.Remove(&self.touch.visual)?;
            self.touch = touch;
            self.scale = scale;
            self.ctx.w = self.m.w as f32 / scale;
            self.ctx.h = self.m.h as f32 / scale;
        }
        Ok(())
    }

    /// Liquid keeps the native live brush underneath as a fallback. Only a
    /// completed shader frame replaces it. Menus retain their extra frost.
    pub fn restyle(&mut self, st: &State, motion: Motion, solid: bool, wall: Option<&Rc<Bitmap>>) -> Result<()> {
        let liquid = !solid && st.material() == smooth_core::config::Glass::Liquid;
        self.wall = None;
        self.liquid_wall = wall.filter(|_| liquid).cloned();
        if self.liquid.is_some() || st.cfg.bar.order.iter().any(|i| st.bar_island(self.m.id, *i) && st.bar_background(self.m.id, *i)) {
            self.configure_liquid(st, Instant::now());
        } else {
            self.liquid_retry = None;
        }
        let backdrop = match wall {
            _ if st.flat() => Backdrop::Flat,
            _ if solid => Backdrop::Solid,
            _ if liquid => Backdrop::Live,
            Some(b) => {
                let l = self.gfx.layer()?;
                l.paint(b.w as f32, b.h as f32, 1.0, |p| p.image(b, p.area(), 0.0, 1.0))?;
                l.stretch()?;
                let brush = l.brush().cast()?;
                self.wall = Some(l);
                Backdrop::Wallpaper(brush)
            }
            None => Backdrop::Live,
        };
        self.style = GlassStyle::new(&self.gfx, backdrop, self.scale, Self::shadow(st))?;
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        for s in self
            .bar
            .iter_mut()
            .map(|b| &mut b.1)
            .chain(self.pinned.iter_mut().map(|b| &mut b.1))
            .chain(self.rejoining.iter_mut().map(|b| &mut b.1))
            .chain([&mut self.pop, &mut self.sheet, &mut self.player, &mut self.menu, &mut self.tip, &mut self.cargo].into_iter().flatten())
        {
            s.redo(&cx, &self.style)?;
        }
        self.target = None;
        Ok(())
    }

    fn configure_liquid(&mut self, st: &State, now: Instant) {
        self.liquid_retry = None;
        self.release_liquid = None;
        let current = self.liquid.take();
        let Some(bitmap) = self.liquid_wall.as_ref() else { return };
        let desktop = st.cfg.look.refract_windows.then_some(if st.cfg.look.share_glass { Capture::Filtered { show: self.show } } else { Capture::Duplicate { monitor: self.m.id, show: self.show } });
        self.liquid = current
            .filter(Liquid::healthy)
            .map(Ok)
            .unwrap_or_else(|| Liquid::new(&self.gfx, bitmap, self.m.w, self.m.h))
            .and_then(|mut engine| {
                engine.configure(bitmap, desktop)?;
                Ok(engine)
            })
            .ok();
        if self.liquid.is_none() {
            self.liquid_retry = Some(now + Duration::from_secs(5));
        }
    }

    /// Keep maximised windows off the bar.
    pub fn reserve(&mut self, st: &State, on: bool) {
        if !on {
            self.strip = None;
            return;
        }
        let height = (layout::strip(st, self.m.id) * self.m.scale).round() as i32;
        self.strip.get_or_insert_with(|| Strip::new(self.show, win::STRIP)).set(&self.m, st.bar_on(self.m.id).edge == Edge::Top, height);
    }
    /// The part of the monitor the bar needs, down to the edge: `left, top, right, bottom`.
    pub fn area(&self, st: &State) -> (i32, i32, i32, i32) {
        let (m, h) = (&self.m, (layout::row_depth(st, self.m.id) * self.scale).round() as i32);
        match st.bar_on(self.m.id).edge {
            Edge::Bottom => (m.x, m.y + m.h - h, m.x + m.w, m.y + m.h),
            Edge::Top => (m.x, m.y, m.x + m.w, m.y + h),
        }
    }
    pub fn forget_strip(&mut self) {
        self.strip = None;
    }

    #[cfg(test)]
    pub fn limits_rejoining(&self) -> bool {
        self.rejoining.iter().any(|(i, _)| *i == Island::Ai)
    }

    pub fn restore_at(&self) -> Option<Instant> {
        Some(self.surface(Slot::Bar(self.restoring?))?.glass.settles_at())
    }

    /// Move the existing composition tree, including scroll position and any
    /// running WebView, out of the bar or popover before laying the row out.
    fn take_widget(&mut self, what: &What) -> Result<Option<Surface>> {
        if self.sheet.as_ref().is_some_and(|s| s.what == *what) {
            let s = self.sheet.take().unwrap();
            self.panels.Children()?.Remove(&s.glass.root)?;
            return Ok(Some(s));
        }
        if self.pop.as_ref().is_some_and(|s| s.what == *what) {
            let s = self.pop.take().unwrap();
            self.pop_origin = None;
            self.panels.Children()?.Remove(&s.glass.root)?;
            return Ok(Some(s));
        }
        let Some(index) = self.bar.iter().position(|(_, s)| s.what == *what) else { return Ok(None) };
        let (owner, s) = self.bar.remove(index);
        if let Some(index) = self.carriers.iter().position(|c| c.0 == owner) {
            let (_, carrier) = self.carriers.remove(index);
            self.bars.Children()?.Remove(&carrier.visual)?;
            carrier.visual.Children()?.Remove(&s.glass.root)?;
        }
        Ok(Some(s))
    }

    pub fn owns_input(&self, h: isize) -> bool {
        h == self.input || self.desktop.as_ref().is_some_and(|d| d.input == h)
    }
    pub fn input_for(&self, slot: Slot) -> isize {
        self.desktop.as_ref().filter(|d| d.slots.contains(&slot)).map_or(self.input, |d| d.input)
    }

    fn sync_pinned(&mut self, st: &State, motion: Motion, shown: &Shown, dirty: u32) -> Result<()> {
        let monitor = self.m.id;
        let local = shown.pinned.iter().filter(|p| p.panel.monitor == monitor);
        for index in (0..self.pinned.len()).rev() {
            let (slot, s) = &self.pinned[index];
            if local.clone().any(|p| p.slot == *slot && (p.panel.what == s.what || matches!((&p.panel.what, &s.what), (What::Settings(_), What::Settings(_))))) {
                continue;
            }
            let (slot, s) = self.pinned.remove(index);
            if let Some(d) = self.desktop.as_mut().filter(|d| d.slots.contains(&slot)) {
                d.root.Children()?.Remove(&s.glass.root)?;
                d.slots.retain(|v| *v != slot);
                continue;
            }
            self.pins.Children()?.Remove(&s.glass.root)?;
            if motion.reduced || matches!(s.what, What::Settings(_)) {
                continue;
            }
            let owner = match s.what {
                What::Widget(i) => i,
                What::Weather => Island::Status,
                _ => Island::Pill,
            };
            let source = self.resting_island(st, owner).or_else(|| self.resting_island(st, Island::Pill));
            self.panels.Children()?.InsertAtBottom(&s.glass.root)?;
            if let Some(r) = source {
                let to = Shape { rect: px(r, self.scale), radius: views::radius(&What::Island(owner), r.h) * self.scale };
                let travel = s.glass.shape(Instant::now()).travel_to(to, self.scale);
                s.glass.fold(to, motion.fold().for_distance(travel, 400.))?;
            } else {
                s.glass.pop_out(motion.popover())?;
            }
            self.leaving.push((s, None));
        }
        for pin in local {
            let what = &pin.panel.what;
            if let Some((_, s)) = self.pinned.iter_mut().find(|p| p.0 == pin.slot) {
                let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
                s.update(&cx, what, pin.rect, dirty, motion.follow(), false)?;
                continue;
            }
            let previous = self.take_widget(what)?;
            let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
            let mut s = match previous {
                Some(s) => s,
                None => {
                    let size = (self.m.w as f32, self.m.h as f32);
                    let edge = if st.bar_on(self.m.id).edge == Edge::Bottom { 1. } else { 0. };
                    let s = Surface::new(&cx, &self.style, size, what, pin.rect, (0.5, edge))?;
                    s.glass.show()?;
                    s
                }
            };
            s.detach(&cx, pin.rect)?;
            self.pins.Children()?.InsertAtTop(&s.glass.root)?;
            self.pinned.push((pin.slot, s));
        }
        for (slot, s) in &self.pinned {
            let low = shown.pinned.iter().any(|p| p.slot == *slot && p.desktop);
            let was = self.desktop.as_ref().is_some_and(|d| d.slots.contains(slot));
            if was == low {
                continue;
            }
            if self.desktop.is_none() {
                self.desktop = Some(DesktopLayer::new(&self.gfx, &self.m)?);
            }
            let d = self.desktop.as_mut().unwrap();
            let (from, to) = if low { (&self.pins, &d.root) } else { (&d.root, &self.pins) };
            from.Children()?.Remove(&s.glass.root)?;
            to.Children()?.InsertAtTop(&s.glass.root)?;
            if low {
                d.slots.push(*slot);
            } else {
                d.slots.retain(|v| v != slot);
            }
        }
        // Keep the old HWND until hosted WebViews have been reparented by sync_web_at.
        if let Some(d) = self.desktop.as_ref().filter(|d| d.slots.is_empty()) {
            win::visible(d.show, false);
            win::visible(d.input, false);
        }
        Ok(())
    }
    pub fn release_empty_desktop(&mut self) {
        if self.desktop.as_ref().is_some_and(|d| d.slots.is_empty()) {
            self.desktop = None;
        }
    }

    /// Bring everything on this screen in line with the state.
    pub fn refresh(&mut self, st: &State, motion: Motion, shown: &Shown, dirty: u32) -> Result<()> {
        self.sync_pinned(st, motion, shown, dirty)?;
        let sh = self.gfx.shared.clone();
        let mine = |p: &Option<Panel>| p.clone().filter(|p| p.monitor == self.m.id);
        let (panel, menu, tip) = (mine(&shown.panel), mine(&shown.menu), mine(&shown.picker).or_else(|| mine(&shown.tip)));
        let grown = panel.as_ref().and_then(|p| Some((grows_from(st, self.m.id, &p.what)?, views::size(st, &sh, self.ctx, &p.what))));
        let drag = shown.held.as_ref();
        let order = drag.map_or(&st.cfg.bar.order, |d| &d.order);
        let mut places = layout::islands_in_order(st, &sh, &mut self.ctx, grown, order, |i| {
            // Reuse only a resting island's width. The pill can expire between events.
            if i == Island::Pill || views::topics(&What::Island(i)) & dirty != 0 {
                return None;
            }
            self.bar.iter().find(|(kind, s)| *kind == i && s.what == What::Island(i)).map(|(_, s)| s.rect.w)
        });
        let detached = st.detached_pill(self.m.id);
        let moving = shown.moving_pill.filter(|(input, _)| *input == self.input);
        if detached {
            if let Some((_, r)) = places.iter_mut().find(|p| p.0 == Island::Pill) {
                if let Some((_, pos)) = moving {
                    r.x = pos.x;
                    r.y = pos.y;
                } else {
                    let bounds = layout::pill_bounds(st, self.ctx);
                    let cfg = st.bar_on(self.m.id).pill;
                    *r = if let Some((Island::Pill, size)) = grown {
                        let rest = layout::detached_pill_rect(bounds, views::bar::size(st, &sh, self.ctx, Island::Pill), &cfg);
                        layout::pill_panel(bounds, self.pill_anchor.place(cfg, bounds, rest), size, false)
                    } else {
                        self.pill_anchor.place(cfg, bounds, *r)
                    };
                }
            }
        } else {
            self.pill_anchor = Default::default();
        }
        // Adding a pin changes the width of the whole bar. Keep the switches under the pointer.
        if matches!(panel.as_ref().map(|p| &p.what), Some(What::Quick(Quick::Tray))) {
            let old = self.surface(Slot::Bar(Island::Status)).filter(|s| s.what == What::Quick(Quick::Tray));
            if let (Some(old), Some((_, new))) = (old, places.iter().find(|p| p.0 == Island::Status)) {
                let dx = old.rect.x - new.x;
                places.retain_mut(|(i, r)| {
                    if detached && *i == Island::Pill {
                        return true;
                    }
                    r.x += dx;
                    *i == Island::Status || (r.x >= layout::MARGIN && r.right() <= self.ctx.w - layout::MARGIN)
                });
            }
        }
        if self.alone && !detached {
            if let Some(p) = places.iter_mut().find(|p| p.0 == Island::Pill) {
                p.1.x = ((self.ctx.w - p.1.w) / 2.0).round();
            }
        }
        // All monitors preview the new order. Only the source follows the mouse.
        let local_drag = drag.filter(|d| d.input == self.input);
        if let Some(d) = local_drag {
            if let Some((_, r)) = places.iter_mut().find(|p| p.0 == d.kind) {
                r.x = (d.x - r.w * d.grip).clamp(layout::MARGIN, (self.ctx.w - r.w - layout::MARGIN).max(layout::MARGIN));
            }
        }
        let bottom = st.bar_on(self.m.id).edge == Edge::Bottom;
        let edge = if bottom { (0.5, 1.0) } else { (0.5, 0.0) };
        let size = (self.m.w as f32, self.m.h as f32);
        let first = self.bar.is_empty();
        let unseen = std::mem::take(&mut self.unseen);

        // A bare row needs no D3D lens device. Prepare one before determining
        // the first floating panel's transition so its opening frame is unchanged.
        if self.liquid_wall.is_some()
            && self.liquid.is_none()
            && self.liquid_retry.is_none()
            && (panel.is_some() || tip.is_some() || !self.pinned.is_empty() || places.iter().any(|(i, _)| st.bar_background(self.m.id, *i)))
        {
            self.configure_liquid(st, Instant::now());
        }
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let flow = self.liquid.is_some() && !motion.reduced && !unseen && (self.side.row() || detached && self.side == Side::Pill);
        let expanding = grown.and_then(|(i, _)| Some((self.island(i)?, places.iter().find(|p| p.0 == i)?.1)));
        let closing = self.bar.iter().find(|(_, s)| s.what == What::Music || (flow && !matches!(s.what, What::Island(_)))).map(|b| b.0);
        let returning = closing.or(self.restoring).filter(|i| !motion.reduced && !unseen && grown.is_none() && places.iter().any(|p| p.0 == *i));
        let mut covered = Vec::new();
        if let Some((i, pane)) = returning.and_then(|i| self.surface(Slot::Bar(i)).map(|s| (i, s))) {
            let now = Instant::now();
            covered = defer_covered(&mut places, i, pane.glass.shape(now).rect, self.scale, |kind| self.island(kind).is_some());
            if !pane.glass.settled(now) {
                places.retain(|p| {
                    if self.rejoining.iter().any(|b| b.0 == p.0) {
                        covered.push(*p);
                        return false;
                    }
                    true
                });
            }
        }
        self.restoring = returning.filter(|_| !covered.is_empty());
        // A quick close can catch a widget on its way into the player.
        // Turn the same glass around, including its partially faded content.
        if flow && returning.is_some() && !self.leaving.is_empty() {
            for &(i, r) in places.iter().chain(&covered) {
                let Some(k) = self.leaving.iter().position(|(s, c)| c.is_some() && s.what == What::Island(i) && s.rect == r) else { continue };
                let (s, carrier) = self.leaving.remove(k);
                let c = carrier.unwrap();
                self.bars.Children()?.Remove(&c.visual)?;
                c.visual.Children()?.Remove(&s.glass.root)?;
                self.bars.Children()?.InsertAtBottom(&s.glass.root)?;
                let target = Shape { rect: px(r, self.scale), radius: views::radius(&s.what, r.h) * self.scale };
                let timing = motion.rejoin().for_distance(s.glass.shape(Instant::now()).travel_to(target, self.scale), 180.);
                s.glass.reverse_fold(target, timing)?;
                s.glass.couple(None, timing.duration);
                self.rejoining.push((i, s));
            }
        }
        // A wide screen can keep the neighbouring capsules in the row.
        // Paint every page first, then move the entire row on one curve.
        let coordinated = grown.map(|g| g.0).or(closing).filter(|_| flow && drag.is_none()).and_then(|owner| {
            let current = self.surface(Slot::Bar(owner))?;
            let destination = places.iter().find(|p| p.0 == owner)?.1;
            if current.rect == destination {
                return None;
            }
            let (timing, distance) = if grown.is_some() {
                if panel.as_ref()?.what == What::Music {
                    (motion.music_open(), 584.)
                } else {
                    (motion.unfold(), 400.)
                }
            } else if current.what == What::Music && current.rect.h == destination.h {
                (motion.music_narrow(), 600.)
            } else {
                (motion.fold(), 400.)
            };
            Some((owner, timing, distance))
        });
        let mut old = std::mem::take(&mut self.bar);
        // Promote the exact same moving visual when the pane clears it. A
        // reversal, a profile change or a display resize can cancel the return.
        let mut landed_limits = false;
        for (i, s) in std::mem::take(&mut self.rejoining) {
            if covered.contains(&(i, s.rect)) {
                self.rejoining.push((i, s));
                continue;
            }
            self.bars.Children()?.Remove(&s.glass.root)?;
            if flow && returning.is_some() && places.contains(&(i, s.rect)) {
                let c = Carrier::new(&self.gfx, &s.glass)?;
                self.bars.Children()?.InsertAtBottom(&c.visual)?;
                self.carriers.push((i, c));
                old.push((i, s));
            } else {
                landed_limits |= i == Island::Ai;
            }
        }
        for (i, r) in &places {
            let what = panel.as_ref().map(|p| &p.what).filter(|_| grown.is_some_and(|(owner, _)| owner == *i)).cloned().unwrap_or(What::Island(*i));
            let mut s = match old.iter().position(|b| b.0 == *i) {
                Some(k) => {
                    let (_, mut s) = old.remove(k);
                    let held = local_drag.is_some_and(|d| d.kind == *i) || *i == Island::Pill && moving.is_some();
                    let opens = matches!(s.what, What::Island(_)) && !matches!(what, What::Island(_));
                    let reshapes = s.what != what || s.rect != *r && drag.is_some();
                    // Growing swings a little, going back does not.
                    let spring = match panel {
                        _ if held || unseen => None,
                        None if drag.is_some() => motion.follow(),
                        None if returning.is_some() || (r.w <= s.rect.w && r.h <= s.rect.h) => motion.retreat(),
                        _ => motion.panel(),
                    };
                    s.update(&cx, &what, *r, dirty, spring, coordinated.is_some())?;
                    if flow && reshapes && coordinated.is_none() {
                        s.glass.couple(None, motion.unfold().duration);
                    }
                    if opens || held {
                        s.glass.lift(0.0, motion.feedback())?;
                        // Panels lie above the other islands.
                        if let Some((_, c)) = self.carriers.iter().find(|c| c.0 == *i) {
                            self.bars.Children()?.Remove(&c.visual)?;
                            self.bars.Children()?.InsertAtTop(&c.visual)?;
                        }
                    }
                    s
                }
                None => {
                    let s = Surface::new(&cx, &self.style, size, &what, *r, edge)?;
                    let c = Carrier::new(&self.gfx, &s.glass)?;
                    self.bars.Children()?.InsertAtTop(&c.visual)?;
                    if first || !self.side.shows(*i) {
                        c.stow()?;
                        s.glass.show()?;
                    } else if landed_limits && *i == Island::Ai {
                        s.glass.show()?;
                    } else if flow {
                        s.glass.fade_in(motion.popover())?;
                    } else {
                        s.glass.pop_in(px(*r, self.scale).center_point(), motion.popover())?;
                    }
                    self.carriers.push((*i, c));
                    s
                }
            };
            if *i == Island::Apps {
                s.page.spread_start(motion, panel.as_ref().is_some_and(|p| p.what == What::Start))?;
            }
            self.bar.push((*i, s));
        }
        if let Some((id, base, distance)) = coordinated {
            let start = Instant::now();
            let owner = self.bar.iter().find(|b| b.0 == id).unwrap();
            let travel = owner.1.glass.shape(start).travel_to(owner.1.shape(&cx, owner.1.rect), self.scale);
            let timing = base.for_distance(travel, distance);
            for (_, s) in &self.bar {
                s.glass.morph_at(s.shape(&cx, s.rect), timing, start)?;
            }
            owner.1.glass.couple(None, timing.duration);
        }
        if let Some((_, pill)) = self.bar.iter().find(|(i, _)| Some(*i) == self.restoring) {
            for (i, r) in covered {
                if self.rejoining.iter().any(|b| b.0 == i) || !self.side.shows(i) {
                    continue;
                }
                if flow {
                    let s = Surface::new(&cx, &self.style, size, &What::Island(i), r, edge)?;
                    s.glass.unfold(drop_at(r, pill.rect, self.scale), motion.rejoin())?;
                    self.bars.Children()?.InsertAtBottom(&s.glass.root)?;
                    self.rejoining.push((i, s));
                    continue;
                }
                if i != Island::Ai {
                    continue;
                }
                let left = r.cx() < pill.rect.cx();
                let room = places
                    .iter()
                    .filter_map(|(_, other)| {
                        if left && other.right() <= r.x {
                            Some(r.x - other.right() - layout::GAP)
                        } else if !left && other.x >= r.right() {
                            Some(other.x - r.right() - layout::GAP)
                        } else {
                            None
                        }
                    })
                    .fold(128.0, f32::min);
                if room >= 16.0 {
                    let s = Surface::new(&cx, &self.style, size, &What::Island(Island::Ai), r, edge)?;
                    pill.glass.bring_along(&s.glass, left, room * self.scale)?;
                    self.bars.Children()?.InsertAtBottom(&s.glass.root)?;
                    self.rejoining.push((i, s));
                }
            }
        }
        for (i, s) in old {
            if let Some((from, _)) = expanding.filter(|(_, to)| flow && to.contains(s.rect.cx(), s.rect.cy())) {
                let to = drop_at(s.rect, from, self.scale);
                let timing = motion.fold().for_distance(s.glass.shape(Instant::now()).travel_to(to, self.scale), 180.);
                s.glass.fold(to, timing)?;
            } else {
                s.glass.pop_out(motion.popover())?;
            }
            let c = self.carriers.iter().position(|c| c.0 == i).map(|k| self.carriers.remove(k).1);
            self.leaving.push((s, c));
        }

        if first {
            self.carry(st, motion, None, |i| self.side.shows(i).then_some(true));
        }
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };

        // In the optional wide layout the two extra panels are real surfaces.
        // Keep them on the sheet's monitor and leave menus above all three.
        let group = panel.as_ref().filter(|p| st.side_by_side && p.what == What::Settings(Page::Look)).and_then(|_| layout::appearance_windows(st, cx.ctx));
        let companion = |what, index: usize| group.map(|areas| Panel { what, monitor: cx.ctx.monitor, from: areas[index] });
        let floating = |p: &Option<Panel>, sheet: bool| p.clone().filter(|p| grown.is_none() && in_the_middle(&p.what) == sheet);
        let apps = places.iter().find(|i| i.0 == Island::Apps && st.bar_on(self.m.id).magnify).map(|i| i.1);
        let rect_of = |p: &Panel| {
            if let Some([sheet, player, quick]) = group {
                match p.what {
                    What::Settings(Page::Look) => return sheet,
                    What::Player => return player,
                    What::Quick(Quick::Main) => return quick,
                    _ => {}
                }
            }
            let s = views::size(st, &sh, cx.ctx, &p.what);
            let over_apps = apps.is_some_and(|a| a.contains(p.from.cx(), p.from.cy()));
            let from = if pill_panel(st, self.m.id, &p.what) { places.iter().find(|p| p.0 == Island::Pill).map_or(p.from, |p| p.1) } else { p.from };
            floating_rect(st, cx.ctx, &p.what, from, s, over_apps)
        };
        let pop = companion(What::Quick(Quick::Main), 2).or_else(|| floating(&panel, false));
        let origin = pop.as_ref().filter(|p| flow && group.is_none() && p.from.w > 0. && p.from.h > 0.).map(|p| {
            let w = p.from.w.clamp(32., 132.);
            let h = p.from.h.min(30.);
            // Keep the final clearance throughout the gesture. Hovering over a
            // smaller button inside a capsule must never draw glass across it.
            let panel = rect_of(p);
            let above = if pill_panel(st, self.m.id, &p.what) { panel.cy() < p.from.cy() } else { bottom };
            let y = if above { panel.bottom() - h } else { panel.y };
            let r = rect((p.from.cx() - w / 2.).clamp(0., (cx.ctx.w - w).max(0.)), y, w, h);
            Shape { rect: px(r, self.scale), radius: h * self.scale / 2. }
        });
        let previous = std::mem::replace(&mut self.pop_origin, origin);
        let seed = if pop.is_some() { origin } else { previous.filter(|_| flow) };
        let springy = self.liquid.is_some() && !motion.reduced && !unseen && st.pal.optics.stretch > 0.;
        let fluid = |what: &What| springy && !matches!(what, What::Menu(_) | What::Tip(_));
        let slots = [
            (&mut self.pop, pop, edge, seed),
            (&mut self.sheet, floating(&panel, true), (0.5, 0.5), None),
            (&mut self.player, companion(What::Player, 1), (0.5, 0.5), None),
            (&mut self.menu, menu, (0.0, 0.0), None),
            (&mut self.tip, tip, edge, None),
        ];
        for (slot, want, anchor, seed) in slots {
            match (slot.as_mut(), want) {
                (Some(s), Some(p)) => {
                    let r = rect_of(&p);
                    let jump = matches!(p.what, What::Menu(_)) && s.what != p.what;
                    if let (Some(a), Some(b), What::Widget(i), What::Widget(j)) = (previous, seed, &s.what, &p.what) {
                        if i != j {
                            let path = (a.rect.cx(), b.rect.cx());
                            let widget = |id| self.bar.iter().find(|b| b.0 == id).map(|b| &b.1.glass);
                            if let (Some(left), Some(right)) = (widget(*i), widget(*j)) {
                                let timing = motion.unfold().for_distance((path.1 - path.0) / self.scale, 240.);
                                s.glass.handoff(left, right, path, timing.duration.mul_f32(1.25));
                            }
                        }
                    } else if flow && group.is_some() && !matches!(p.what, What::Menu(_) | What::Tip(_)) && r != s.rect {
                        s.glass.couple(None, motion.unfold().duration);
                    }
                    s.update(&cx, &p.what, r, dirty, if jump { None } else { motion.follow().filter(|_| s.what == p.what).or(motion.panel()) }, false)?;
                }
                (None, Some(p)) => {
                    let r = rect_of(&p);
                    let target = Shape { rect: px(r, self.scale), radius: views::radius(&p.what, r.h) * self.scale };
                    let from = seed.or_else(|| fluid(&p.what).then(|| panel_drop(target, self.scale)));
                    if from.is_some() {
                        if let Some(k) = self.leaving.iter().position(|(s, carrier)| carrier.is_none() && s.what == p.what && s.glass.leaving()) {
                            let (mut s, _) = self.leaving.remove(k);
                            s.clear_pin(&cx)?;
                            s.update(&cx, &p.what, r, dirty, None, true)?;
                            let timing = motion.unfold().for_distance(s.glass.shape(Instant::now()).travel_to(target, self.scale), 400.);
                            s.glass.reverse_fold(target, timing)?;
                            if seed.is_some() {
                                s.glass.separate();
                            }
                            *slot = Some(s);
                            continue;
                        }
                    }
                    let s = Surface::new(&cx, &self.style, size, &p.what, r, anchor)?;
                    if matches!(p.what, What::Tip(_)) {
                        s.glass.separate();
                    }
                    self.panels.Children()?.InsertAtTop(&s.glass.root)?;
                    let at = match &p.what {
                        What::Menu(_) => (p.from.x, p.from.y),
                        What::Start => (r.cx(), if bottom { r.bottom() } else { r.y }),
                        _ if anchor == (0.5, 0.5) => (r.cx(), r.cy()),
                        _ => (p.from.cx(), if bottom { r.bottom() } else { r.y }),
                    };
                    let time = if p.what == What::Switcher { motion.popover().mul_f32(0.6) } else { motion.popover() };
                    if let Some(from) = from {
                        let timing = motion.unfold().for_distance(from.travel_to(target, self.scale), 400.);
                        s.glass.unfold(from, timing)?;
                        if seed.is_some() {
                            s.glass.separate();
                        }
                    } else if flow && !matches!(p.what, What::Menu(_)) {
                        if matches!(p.what, What::Tip(_)) {
                            s.glass.fade_in(time / 2)?;
                        } else {
                            s.glass.fade_in(time)?;
                            if group.is_some() {
                                s.glass.couple(None, motion.unfold().duration);
                            }
                        }
                    } else {
                        s.glass.pop_in((at.0 * self.scale, at.1 * self.scale), time)?;
                    }
                    *slot = Some(s);
                }
                (Some(_), None) => {
                    let s = slot.take().unwrap();
                    if let Some(to) = seed.or_else(|| fluid(&s.what).then(|| panel_drop(s.glass.target(), self.scale))) {
                        let timing = motion.fold().for_distance(s.glass.shape(Instant::now()).travel_to(to, self.scale), 400.);
                        s.glass.fold(to, timing)?;
                        if seed.is_some() {
                            s.glass.separate();
                        }
                    } else {
                        s.glass.pop_out(motion.popover().mul_f32(0.8))?;
                    }
                    self.leaving.push((s, None));
                }
                (None, None) => {}
            }
        }
        self.haul(st, motion, shown.cargo.as_ref(), dirty)?;
        if self.cargo.is_none() {
            self.pictures(motion);
        }
        self.mask(st);
        Ok(())
    }

    /// The picture of a carried window, if any of it is on this screen.
    fn card(&self, c: &Cargo) -> Option<Rect> {
        let (x, y) = self.point(c.at.0 - self.m.x, c.at.1 - self.m.y);
        let (w, h) = views::widgets::PREVIEW;
        let r = rect(x - c.grip.0, y - c.grip.1, w, h);
        (r.right() > 0.0 && r.x < self.ctx.w && r.bottom() > 0.0 && r.y < self.ctx.h).then_some(r)
    }
    pub fn concerns(&self, c: &Cargo) -> bool {
        c.to.is_some_and(|l| l.monitor == self.m.id) || self.card(c).is_some()
    }
    /// The pointer moves with a window, or without one again. Screens next to each other each show
    /// their part of the picture.
    pub fn haul(&mut self, st: &State, motion: Motion, cargo: Option<&Cargo>, dirty: u32) -> Result<()> {
        if cargo.is_none() && self.cargo.is_none() && self.target.is_none() {
            return Ok(());
        }
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let size = (self.m.w as f32, self.m.h as f32);
        let card = cargo.and_then(|c| Some((What::Carried(c.win), self.card(c)?)));
        match (self.cargo.as_mut(), &card) {
            (Some(s), Some((what, r))) => s.update(&cx, what, *r, dirty, None, false)?,
            (None, Some((what, r))) => {
                // At once: it takes the place of what the pointer was on.
                let s = Surface::new(&cx, &self.style, size, what, *r, (0.0, 0.0))?;
                self.panels.Children()?.InsertAtTop(&s.glass.root)?;
                s.glass.show()?;
                self.cargo = Some(s);
            }
            (Some(_), None) => {
                let s = self.cargo.take().unwrap();
                s.glass.pop_out(motion.popover())?;
                self.leaving.push((s, None));
                self.thumbs.clear();
            }
            (None, None) => {}
        }
        if self.cargo.is_some() {
            self.thumbs_at = None;
            let list = self.wanted_pictures();
            self.thumbs.show(&list, 9.0 * self.scale);
        }

        let k = self.scale;
        let to = cargo.and_then(|c| c.to).filter(|l| l.monitor == self.m.id).map(|l| l.seen.offset(-self.m.x as f32, -self.m.y as f32).inset(3.0 * k, 3.0 * k));
        match (to, &self.target) {
            (Some(to), t) => {
                if t.is_none() {
                    let accent = st.pal.accent;
                    let f = [Frame::new(&self.gfx, size, (2.0 * k).round(), accent)?, Frame::new(&self.gfx, size, 0.0, accent.alpha(0.12))?];
                    for f in &f {
                        self.panels.Children()?.InsertAtBottom(&f.visual)?;
                    }
                    self.target = Some(f);
                }
                for f in self.target.iter().flatten() {
                    // It opens out of the picture.
                    if let (None, Some((_, r))) = (f.at(), &card) {
                        f.go(px(*r, k), 15.0 * k, None, motion.popover())?;
                    }
                    f.go(to, 11.0 * k, motion.follow(), motion.popover())?;
                }
            }
            (None, Some(t)) => {
                for f in t {
                    f.hide(motion.popover())?;
                }
            }
            (None, None) => {}
        }
        Ok(())
    }
    /// The open popover and what is between it and the edge, on the desktop.
    pub fn nest(&self, st: &State) -> Option<Rect> {
        let r = self.pop.as_ref()?.rect;
        let r = if st.bar_on(self.m.id).edge == Edge::Bottom { rect(r.x, r.y, r.w, self.ctx.h - r.y) } else { rect(r.x, 0.0, r.w, r.bottom()) };
        Some(px(r, self.scale).offset(self.m.x as f32, self.m.y as f32))
    }
    /// Live pictures of windows belong to the compositor, not to our glass, so they are placed by hand.
    fn pictures(&mut self, motion: Motion) {
        let list = self.wanted_pictures();
        if list.is_empty() {
            self.thumbs.clear();
            self.thumbs_at = None;
        } else {
            self.thumbs_at = Some(Instant::now() + if self.sheet.is_some() { motion.content_out() / 2 } else { motion.popover() });
        }
    }
    fn wanted_pictures(&self) -> Vec<(isize, Rect)> {
        let k = self.scale;
        [&self.sheet, &self.pop, &self.cargo].into_iter().flatten().flat_map(|s| s.page.out.thumbs.iter().map(move |(h, r)| (*h, px(r.offset(s.rect.x, s.rect.y), k)))).collect()
    }

    pub fn manual_pill(&self, st: &State) -> bool {
        edge_enabled(st.detached_pill(self.m.id) && st.bar_on(self.m.id).pill.visibility != smooth_core::config::PillVisibility::Always, self.kept_off)
    }
    pub fn pill_zone(&self, st: &State, x: f32, y: f32) -> bool {
        self.manual_pill(st) && pill_zone(self.ctx.w).contains(x, y)
    }

    /// Take clicks exactly where there is glass.
    pub(crate) fn mask(&mut self, st: &State) {
        let k = self.scale;
        let mut v: Vec<_> = vec![];
        if self.manual_pill(st) {
            let r = px(pill_zone(self.ctx.w), k);
            v.push((r.x.ceil() as i32, 0, r.right().floor() as i32, r.bottom().ceil() as i32, 0));
        }
        if !self.side.row() && !self.kept_off && !self.bar.is_empty() {
            // A thread at the edge brings the bar back.
            let strip = (2.0 * k).round().max(2.0) as i32;
            let y = if st.bar_on(self.m.id).edge == Edge::Bottom { self.m.h - strip } else { 0 };
            v.push((0, y, self.m.w, y + strip, 0));
        }
        let resting = self.bar.iter().filter(|b| self.side.shows(b.0) && !(b.0 == Island::Pill && st.detached_pill(self.m.id)) && matches!(b.1.what, What::Island(_))).map(|b| b.1.rect);
        for r in resting {
            let r = px(self.to_the_edge(st, r), k);
            v.push((r.x as i32, r.y as i32, r.right() as i32, r.bottom() as i32, 0));
        }
        let mut low = Vec::new();
        for (slot, s) in &self.pinned {
            let r = px(s.rect, k);
            let boxes = if self.input_for(*slot) == self.input { &mut v } else { &mut low };
            boxes.push((r.x as i32, r.y as i32, r.right() as i32, r.bottom() as i32, (views::radius(&s.what, s.rect.h) * k) as i32));
        }
        if let Some(d) = &mut self.desktop {
            if low != d.mask {
                win::region(d.input, &low);
                d.mask = low;
            }
        }
        for s in self.bar.iter().filter(|b| self.side.shows(b.0)).map(|b| &b.1).chain([&self.pop, &self.sheet, &self.player, &self.menu].into_iter().flatten()) {
            let r = px(s.rect, k);
            v.push((r.x as i32, r.y as i32, r.right() as i32, r.bottom() as i32, (views::radius(&s.what, s.rect.h) * k) as i32));
        }
        // OLE needs a synchronous answer, including between the last DragOver and Drop.
        let mut protected = Vec::new();
        for (slot, s) in self.layers() {
            if matches!(s.what, What::Windows(_)) {
                protected.push(px(s.rect, k));
            }
            if slot != Slot::Bar(Island::Apps) || s.what != What::Island(Island::Apps) {
                continue;
            }
            let edge = self.to_the_edge(st, s.rect);
            for spot in &s.page.out.spots {
                if matches!(&spot.act,Act::App(id) if spot.drag.as_ref()==Some(id)) {
                    let top = edge.y.min(s.rect.y);
                    let bottom = edge.bottom().max(s.rect.bottom());
                    protected.push(px(rect(s.rect.x + spot.r.x - 2., top, spot.r.w + 4., bottom - top), k));
                }
            }
        }
        crate::drop::publish(self.input, st.cfg.general.drag_hover_windows, st.cfg.home.stash, protected);
        if v != self.region {
            win::region(self.input, &v);
            self.region = v;
        }
    }

    /// The part between the middle of an island and the edge of the screen. It belongs to the island
    /// too: the edge is easy to hit, and the pointer is there when it has called the bar.
    fn to_the_edge(&self, st: &State, r: Rect) -> Rect {
        match st.bar_on(self.m.id).edge {
            Edge::Bottom => rect(r.x, r.cy(), r.w, self.ctx.h - r.cy()),
            Edge::Top => rect(r.x, 0.0, r.w, r.cy()),
        }
    }

    /// The places whose list changed under its chrome since anyone asked.
    pub fn swapped(&mut self) -> Vec<Slot> {
        let mut out = vec![];
        for (i, s) in &mut self.bar {
            if std::mem::take(&mut s.swapped) {
                out.push(Slot::Bar(*i));
            }
        }
        for (slot, s) in [(Slot::Pop, &mut self.pop), (Slot::Sheet, &mut self.sheet), (Slot::Player, &mut self.player), (Slot::Menu, &mut self.menu)] {
            if let Some(s) = s {
                if std::mem::take(&mut s.swapped) {
                    out.push(slot);
                }
            }
        }
        for (slot, s) in &mut self.pinned {
            if std::mem::take(&mut s.swapped) {
                out.push(*slot);
            }
        }
        for s in [&mut self.tip, &mut self.cargo].into_iter().flatten() {
            s.swapped = false;
        }
        out
    }
    pub fn surface(&self, s: Slot) -> Option<&Surface> {
        match s {
            Slot::Menu => self.menu.as_ref(),
            Slot::Sheet => self.sheet.as_ref(),
            Slot::Player => self.player.as_ref(),
            Slot::Pop => self.pop.as_ref(),
            Slot::Pinned(_) => self.pinned.iter().find(|p| p.0 == s).map(|p| &p.1),
            Slot::Bar(i) => self.bar.iter().find(|b| b.0 == i).map(|b| &b.1),
        }
    }
    /// Do something to a surface that may paint.
    pub fn with<R>(&mut self, st: &State, motion: Motion, s: Slot, f: impl FnOnce(&Cx, &mut Surface) -> R) -> Option<R> {
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let surface = match s {
            Slot::Menu => self.menu.as_mut(),
            Slot::Sheet => self.sheet.as_mut(),
            Slot::Player => self.player.as_mut(),
            Slot::Pop => self.pop.as_mut(),
            Slot::Pinned(_) => self.pinned.iter_mut().find(|p| p.0 == s).map(|p| &mut p.1),
            Slot::Bar(i) => self.bar.iter_mut().find(|b| b.0 == i).map(|b| &mut b.1),
        }?;
        Some(f(&cx, surface))
    }
    fn layers(&self) -> impl Iterator<Item = (Slot, &Surface)> {
        // Preserve z-order without building three lists on each mouse move.
        let panels = [(Slot::Menu, &self.menu), (Slot::Sheet, &self.sheet), (Slot::Player, &self.player), (Slot::Pop, &self.pop)];
        let bars = |resting| self.bar.iter().filter(move |(i, f)| self.side.shows(*i) && matches!(f.what, What::Island(_)) == resting).map(|(i, f)| (Slot::Bar(*i), f));
        let pins = self.pinned.iter().rev().map(|(slot, s)| (*slot, s));
        let pins = pins.clone().filter(|(slot, _)| self.input_for(*slot) == self.input).chain(pins.filter(|(slot, _)| self.input_for(*slot) != self.input));
        panels.into_iter().filter_map(|(slot, f)| Some((slot, f.as_ref()?))).chain(bars(false)).chain(bars(true)).chain(pins)
    }

    /// Child HWNDs receive input before their parent. Cut out the parts
    /// covered by a higher layer using the same ordering as native buttons.
    pub fn web_occlusion(&self, slot: Slot, area: Rect) -> Vec<win::RoundBox> {
        let k = self.scale;
        self.layers()
            .take_while(|(s, _)| *s != slot)
            .filter_map(|(_, f)| {
                let r = px(f.rect, k).offset(-area.x, -area.y);
                (r.x < area.w && r.y < area.h && r.right() > 0. && r.bottom() > 0.)
                    .then(|| (r.x as i32, r.y as i32, r.right() as i32, r.bottom() as i32, (views::radius(&f.what, f.rect.h) * k) as i32))
            })
            .collect()
    }

    /// What is at a point, from the top layer down.
    pub fn hit(&self, st: &State, x: f32, y: f32) -> Option<(Slot, Option<Place>)> {
        self.layers().find_map(|(s, f)| {
            let below = || {
                (matches!(f.what, What::Island(_)) && !(s == Slot::Bar(Island::Pill) && st.detached_pill(self.m.id)))
                    .then(|| self.to_the_edge(st, f.rect))
                    .filter(|e| e.contains(x, y))
                    .map(|_| (x - f.rect.x, f.rect.h / 2.0))
            };
            let (lx, ly) = f.local(x, y).or_else(below)?;
            Some((s, f.page.hit(lx, ly)))
        })
    }
    pub fn spot(&self, s: Slot, p: Place) -> Option<(&Spot, Rect)> {
        let f = self.surface(s)?;
        Some((f.page.spot(p)?, f.page.place(p)?.offset(f.rect.x, f.rect.y)))
    }
    pub fn island(&self, i: Island) -> Option<Rect> {
        self.bar.iter().find(|b| b.0 == i).map(|b| b.1.rect)
    }
    /// The capsule's resting position, independent of a panel that is currently open.
    pub fn resting_island(&self, st: &State, i: Island) -> Option<Rect> {
        let mut ctx = self.ctx;
        layout::islands(st, &self.gfx.shared, &mut ctx, None).into_iter().find(|(kind, _)| *kind == i).map(|(_, r)| r)
    }

    /// The pointer is over the apps, at `x` in units of the interface, or no longer there.
    pub fn magnify(&self, x: Option<f32>, motion: Motion) {
        let _ = match x {
            Some(x) => {
                let left = self.island(Island::Apps).map_or(0.0, |r| r.x);
                self.lens.follow((x - left) * self.scale)
            }
            None => Ok(()),
        }
        .and_then(|_| self.lens.strength(x.is_some() as u8 as f32, motion.popover()));
    }
    pub fn lens_to(&self, x: f32) {
        let left = self.island(Island::Apps).map_or(0.0, |r| r.x);
        let _ = self.lens.follow((x - left) * self.scale);
    }

    pub fn levels(&self, v: &[f32; 5], time: Duration) {
        for (_, s) in &self.bar {
            s.page.levels(v, time);
        }
    }
    pub fn has_wave(&self) -> bool {
        self.bar.iter().any(|b| self.side.shows(b.0) && b.1.page.has_wave())
    }

    /// Send islands over the edge (`false`) or bring them back (`true`), in a wave that starts at
    /// `from`, a place along the bar, or ends there. Returns how long the last one is on its way.
    fn carry(&self, st: &State, motion: Motion, from: Option<f32>, which: impl Fn(Island) -> Option<bool>) -> Duration {
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let x = from.unwrap_or(self.ctx.w / 2.0);
        let depth = (layout::row_depth(st, self.m.id) + 22.) * self.scale;
        let dy = if st.bar_on(self.m.id).edge == Edge::Bottom { depth } else { -depth };
        // The pill alone comes out from below itself.
        let far = |r: Rect| if self.alone { 0.0 } else { (r.x - x).max(x - r.right()).max(0.0) };
        let list: Vec<_> = self.bar.iter().filter_map(|(i, s)| Some((*i, s, &self.carriers.iter().find(|c| c.0 == *i)?.1, which(*i)?))).collect();
        let (first, last) = list.iter().map(|l| far(l.1.rect)).fold((f32::MAX, 0.0f32), |a, f| (a.0.min(f), a.1.max(f)));
        let mut longest = Duration::ZERO;
        for (i, s, c, on) in list {
            let dy = if i == Island::Pill && st.detached_pill(self.m.id) { -((s.rect.bottom() + 22.) * self.scale) } else { dy };
            let f = far(s.rect);
            // Gathered under the pointer, from where they spread out.
            let pull = if self.alone { 0.0 } else { ((x - s.rect.cx()) * 0.24).clamp(-150.0, 150.0) * self.scale };
            let _ = if on {
                let after = motion.wave(f - first);
                if i == Island::Apps {
                    let _ = s.page.emerge(&cx, x - s.rect.x, after);
                }
                // What grows from less swings further, so the place of the pointer stands out.
                let near = (1.0 - f / 600.0).max(0.0);
                c.enter(Away { x: pull, y: dy, scale: 0.66 - 0.36 * near }, motion.emerge(near), after, motion.content_out())
            } else {
                // The furthest go first, the last one is where the pointer was.
                let after = motion.wave((last - f) * 0.4);
                longest = longest.max(after);
                c.leave(Away { x: pull * 0.6, y: dy, scale: 0.72 }, motion.sink(), after, motion.popover())
            };
        }
        longest + motion.popover()
    }

    /// Step aside, or come back. `from`: where along the bar the pointer is, if it is on this screen.
    pub fn step_aside(&mut self, st: &State, motion: Motion, side: Side, from: Option<f32>) {
        let was = std::mem::replace(&mut self.side, side);
        if was == side {
            return;
        }
        if side.shows(Island::Pill) {
            let alone = side == Side::Pill;
            self.unseen |= !was.shows(Island::Pill) && self.alone != alone;
            self.alone = alone;
        }
        let time = self.carry(st, motion, from, |i| Some(side.shows(i)).filter(|on| *on != was.shows(i)));
        if side == Side::Gone {
            // Gone from the screen altogether, so the system can hand it to the video or the game.
            self.hide_at = Some(Instant::now() + time + Duration::from_millis(60));
            if !self.kept_off {
                win::raise(self.input);
            }
        } else if was == Side::Gone {
            self.wake();
        }
        self.mask(st);
    }
    fn wake(&mut self) {
        self.hide_at = None;
        win::visible(self.show, true);
        win::raise(self.show);
        win::raise(self.input);
    }
    /// Leave the edge to what is full screen: neither the pointer nor clicks end up with us there.
    pub fn keep_off(&mut self, st: &State, on: bool) {
        if std::mem::replace(&mut self.kept_off, on) != on {
            self.mask(st);
        }
    }
    /// The pointer touches the edge where the bar is hidden: answer at once.
    pub fn touched(&mut self, st: &State, motion: Motion, x: f32) {
        let time = motion.bloom();
        if time.is_zero() || self.side.row() {
            return;
        }
        if self.side == Side::Gone {
            self.wake();
            self.hide_at = Some(Instant::now() + time);
        }
        let _ = self.touch.at(x * self.scale, if st.bar_on(self.m.id).edge == Edge::Bottom { self.m.h as f32 } else { 0.0 }, time);
    }
    /// An island rises to meet the pointer.
    pub fn lift(&self, st: &State, i: Island, up: bool, motion: Motion) {
        let Some(s) = self.surface(Slot::Bar(i)).filter(|s| i != Island::Apps && (!up || matches!(s.what, What::Island(_)))) else { return };
        let dy = if st.bar_on(self.m.id).edge == Edge::Bottom { -3.0 } else { 3.0 } * self.scale;
        let _ = s.glass.lift(if up && !motion.reduced { dy.round() } else { 0.0 }, motion.follow());
    }
    /// Would something of this size show here, with the pointer there on the desktop?
    pub fn touches(&self, (w, h): (f32, f32), at: (i32, i32)) -> bool {
        // As it leans, it takes a little more.
        let (x, y, r) = (at.0 - self.m.x, at.1 - self.m.y, (w.max(h) * self.scale) as i32 + 40);
        x > -r && x < self.m.w + r && y > -r && y < self.m.h + r
    }
    /// Something of the stash hangs on the pointer. Screens next to each other show their part of it.
    pub fn hold(&mut self, motion: Motion, b: &Bitmap, size: (f32, f32), at: (i32, i32), lean: f32) -> Result<()> {
        let k = self.scale;
        if self.held.is_none() {
            if !self.touches(size, at) {
                return Ok(());
            }
            let (w, h) = ((size.0 * k).round(), (size.1 * k).round());
            // By its lower part, so that the place it goes to can be seen.
            let v = Held::new(&self.gfx, b, (w, h), (w / 2.0, h * 0.86), k, motion.follow())?;
            self.panels.Children()?.InsertAtTop(&v.root)?;
            self.held = Some(v);
            // Over windows that stay on top as well.
            self.raise();
        }
        let v = self.held.as_ref().unwrap();
        v.at((at.0 - self.m.x) as f32, (at.1 - self.m.y) as f32)?;
        v.lean(lean, motion.swing())
    }
    /// The button is up. What was held goes into the program below, or is gone at once.
    pub fn let_go(&mut self, motion: Motion, gently: bool) {
        let Some(v) = self.held.take() else { return };
        let time = if gently { motion.popover() } else { Duration::ZERO };
        if !time.is_zero() {
            let _ = v.leave(motion.retreat(), time);
        }
        self.fading_drags.push((v.root, Instant::now() + time));
    }
    pub fn end_flight(&mut self) -> bool {
        let Some(v) = self.shot_flight.take() else { return false };
        let _ = self.panels.Children().and_then(|c| c.Remove(&v));
        true
    }
    /// The picture of a screenshot flies from the pointer into the pill. Says when it is there; `None`
    /// if it cannot go.
    pub fn fly(&mut self, st: &State, motion: Motion, f: &Flight) -> Option<Duration> {
        if st.pill(self.m.id) != Pill::Shot {
            return None;
        }
        let (b, at) = (&f.picture, f.at);
        let time = motion.flight();
        let k = self.scale;
        let pill = self.surface(Slot::Bar(Island::Pill)).filter(|s| !time.is_zero() && self.side.shows(Island::Pill) && matches!(s.what, What::Island(_)))?.rect;
        let to = px(views::bar::shot_place(st, self.m.id)?.offset(pill.x, pill.y), k);
        // As large as the pointer can hold, and all of it on the screen.
        let w = (f.width * k).min(self.m.w as f32 / 3.0);
        let h = w * to.h / to.w;
        let on = |at: i32, size: f32, all: i32| (at as f32 - size / 2.0).clamp(12.0 * k, (all as f32 - size - 12.0 * k).max(12.0 * k));
        let from = rect(on(at.0 - self.m.x, w, self.m.w), on(at.1 - self.m.y, h, self.m.h), w, h);
        let v = smooth_compose::play::fly(&self.gfx, b, k, from, to, views::bar::SHOT_ROUND * k, f.fresh, time).ok()?;
        self.panels.Children().and_then(|c| c.InsertAtTop(&v)).ok()?;
        self.shot_flight = Some(v);
        Some(time)
    }
    /// Something has landed in an island: it gives way for a moment.
    pub fn land(&self, i: Island, motion: Motion) {
        if let Some(s) = self.surface(Slot::Bar(i)).filter(|_| !motion.reduced && self.side.shows(i)) {
            if s.glass.refractive() {
                let center = s.glass.target().rect.center_point();
                let _ = s.glass.press_at(Some(center), motion).and_then(|_| s.glass.press_at(None, motion));
            } else {
                let _ = s.glass.press(true, None).and_then(|_| s.glass.press(false, motion.bounce()));
            }
        }
    }
    /// For games: not even the thread at the edge stays.
    pub fn vanish(&self, gone: bool) {
        win::visible(self.input, !gone);
        if let Some(d) = &self.desktop {
            win::visible(d.show, !gone);
            win::visible(d.input, !gone);
            if !gone {
                win::lower_pair(d.show, d.input);
            }
        }
    }

    pub fn liquid_warning(&self) -> Option<&'static str> {
        if self.liquid_retry.is_some() {
            Some("Liquid Glass unavailable. Using blur while reconnecting.")
        } else if self.liquid.as_ref().is_some_and(Liquid::live_unavailable) {
            Some("Live capture unavailable. Using wallpaper while reconnecting.")
        } else if self.liquid.as_ref().is_some_and(Liquid::rtx_unavailable) {
            Some("DXR unavailable on this adapter. Using the selected glass preset.")
        } else {
            None
        }
    }

    fn refract(&mut self, now: Instant, st: &State, awake: bool, pointer: Option<(f32, f32)>) -> Option<Instant> {
        let visible = awake && self.side != Side::Gone && !self.kept_off;
        if visible && self.liquid_wall.is_some() && self.liquid.is_none() {
            if let Some(retry) = self.liquid_retry {
                if now < retry {
                    return Some(retry);
                }
            } else if self.cargo.is_none() && self.pop.is_none() && self.sheet.is_none() && self.tip.is_none() && self.pinned.is_empty() && !self.bar.iter().any(|(_, s)| !s.glass.bare()) {
                return None;
            }
            self.configure_liquid(st, now);
            if self.liquid.is_none() {
                return self.liquid_retry;
            }
        }
        let engine = self.liquid.as_mut()?;
        let floating = [&self.pop, &self.sheet, &self.player, &self.tip, &self.cargo]
            .into_iter()
            .flatten()
            .chain(self.pinned.iter().map(|b| &b.1))
            .chain(self.rejoining.iter().map(|b| &b.1))
            .chain(self.leaving.iter().filter(|(s, _)| !s.glass.settled(now)).map(|b| &b.0));
        if !visible {
            if engine.suspend() {
                for s in self.bar.iter().map(|(_, s)| s).chain(floating) {
                    let _ = s.glass.clear_lens();
                }
            }
            return None;
        }
        let panes = self.bar.iter().filter(|(i, _)| self.side.shows(*i)).map(|(_, s)| s).chain(floating.clone()).map(|s| &s.glass).filter(|g| !g.bare());
        if panes.clone().next().is_none() {
            engine.suspend();
            // Keep the pipeline warm across rapid popover switches, then free
            // the wallpaper texture and, for the last monitor, the lens device.
            if self.bar.iter().all(|(_, s)| s.glass.bare()) {
                let until = *self.release_liquid.get_or_insert(now + Duration::from_secs(5));
                if now < until {
                    return Some(until);
                }
                self.liquid = None;
                self.release_liquid = None;
            }
            return None;
        }
        self.release_liquid = None;
        engine.strength(st.cfg.look.refraction);
        engine.frame_rate(st.glass_rate(self.m.id));
        match engine.tick(now, self.scale, &st.pal, pointer, panes) {
            Ok(next) => next,
            Err(_) => {
                self.liquid = None;
                self.liquid_retry = Some(now + Duration::from_secs(5));
                for s in self.bar.iter().map(|(_, s)| s).chain(floating) {
                    let _ = s.glass.clear_lens();
                }
                self.liquid_retry
            }
        }
    }

    /// Finish what was scheduled. Returns when to look again.
    /// The gaps are click-through. Windows sends WM_MOUSELEAVE as soon as the
    /// pointer enters one. Continue tracking the light only, never hit-testing.
    pub fn left_input(&mut self) {
        if self.liquid.is_some() {
            self.gap_cursor = Some((smooth_platform::util::cursor(), Instant::now()));
        }
    }

    fn gap_light(&mut self, now: Instant) -> Option<((f32, f32), Instant)> {
        let (old, changed) = self.gap_cursor.take()?;
        let engine = self.liquid.as_mut()?;
        let at = smooth_platform::util::cursor();
        let (x, y) = ((at.0 - self.m.x) as f32, (at.1 - self.m.y) as f32);
        let row = self.bar.iter().filter(|(i, s)| self.side.shows(*i) && !s.glass.bare() && matches!(s.what, What::Island(_))).map(|(_, s)| s.rect);
        let (left, right) = between_capsules(row, x / self.scale, y / self.scale)?;
        engine.bridge_gap(left * self.scale, right * self.scale);
        let changed = if at == old { changed } else { now };
        self.gap_cursor = Some((at, changed));
        let ms = if now.duration_since(changed) < Duration::from_millis(160) { 16 } else { 150 };
        Some(((x, y), now + Duration::from_millis(ms)))
    }

    pub fn tick(&mut self, now: Instant, st: &State, awake: bool, mut pointer: Option<(f32, f32)>) -> Option<Instant> {
        let mut next: Option<Instant> = None;
        if pointer.is_some() || !awake || !st.animations() {
            self.gap_cursor = None;
        } else if let Some((pos, check)) = self.gap_light(now) {
            pointer = Some(pos);
            next = Some(check);
        }
        let mut soon = |t: Option<Instant>| {
            if let Some(t) = t {
                next = Some(next.map_or(t, |n| n.min(t)));
            }
        };
        soon(self.refract(now, st, awake, pointer));
        for s in self
            .bar
            .iter_mut()
            .map(|b| &mut b.1)
            .chain(self.pinned.iter_mut().map(|b| &mut b.1))
            .chain([&mut self.pop, &mut self.sheet, &mut self.player, &mut self.menu, &mut self.tip, &mut self.cargo].into_iter().flatten())
        {
            soon(s.tick(now));
        }
        self.leaving.retain_mut(|(s, c)| {
            let t = s.tick(now);
            soon(t);
            // A surface on its way out lives until its glass is hidden.
            let keep = s.glass.leaving();
            if !keep {
                let _ = match c {
                    Some(c) => self.bars.Children().and_then(|k| k.Remove(&c.visual)),
                    None => self.panels.Children().and_then(|k| k.Remove(&s.glass.root)),
                };
            }
            keep
        });
        if self.thumbs_at.is_some_and(|t| now >= t) {
            self.thumbs_at = None;
            let list = self.wanted_pictures();
            self.thumbs.show(&list, 9.0 * self.scale);
        }
        soon(self.thumbs_at);
        let panels = &self.panels;
        self.fading_drags.retain(|(v, t)| {
            if now >= *t {
                let _ = panels.Children().and_then(|c| c.Remove(v));
            }
            now < *t
        });
        soon(self.fading_drags.iter().map(|f| f.1).min());
        if self.hide_at.is_some_and(|t| now >= t) {
            self.hide_at = None;
            win::visible(self.show, false);
        }
        soon(self.hide_at);
        next
    }
    pub fn raise(&self) {
        if let Some(d) = &self.desktop {
            win::lower_pair(d.show, d.input);
        }
        if self.side != Side::Gone {
            win::raise(self.show);
            win::raise(self.input);
        } else if !self.kept_off {
            win::raise(self.input);
        }
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        self.liquid = None;
        self.thumbs.clear();
        self.strip = None;
        crate::uia::forget(self.input);
        crate::drop::refuse(self.input);
        win::destroy(self.input);
        win::destroy(self.show);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "off-screen composition on the Windows desktop"]
    fn custom_bar_keeps_icons_interactive_and_floats_panels_without_an_anchor() -> Result<()> {
        use windows::Win32::System::WinRT::*;
        let _queue = unsafe {
            RoInitialize(RO_INIT_SINGLETHREADED)?;
            CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
        };
        win::register()?;
        let gfx = Gfx::new()?;
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: smooth_core::config::Lang::En, accent: None };
        let wall = Bitmap::new(64, 36, [112, 90, 60, 255].repeat(64 * 36));
        let motion = Motion { reduced: true, ..Default::default() };
        for (edge, scale) in [(Edge::Bottom, 1.5), (Edge::Top, 1.)] {
            let mut st = State::new(Default::default(), look);
            st.cfg.bar.edge = edge;
            st.cfg.bar.icons_only = true;
            st.tasks.push(smooth_core::tasks::Task { id: "app".into(), windows: vec![1], ..Default::default() });
            let m = Monitor { id: 1, name: "test".into(), x: -22000, y: -22000, w: 1920, h: 1080, primary: false, scale };
            let mut s = Overlay::new(&gfx, &st, &m)?;
            let mut shown = Shown::default();
            s.restyle(&st, motion, false, Some(&wall))?;
            s.refresh(&st, motion, &shown, views::topic::ALL)?;
            s.tick(Instant::now(), &st, true, None);
            assert_eq!(s.bar.len(), 1);
            assert!(s.liquid.is_none(), "bare icons created a GPU pipeline");
            let apps = Slot::Bar(Island::Apps);
            let icons = s.surface(apps).unwrap();
            assert!(icons.glass.bare() && !icons.glass.refractive());
            let r = icons.rect;
            let (slot, place) = s.hit(&st, r.cx(), r.cy()).unwrap();
            assert_eq!(slot, apps);
            assert!(matches!(s.spot(slot, place.unwrap()).unwrap().0.act, Act::App(_)));
            for what in [What::Home(Island::Status), What::Home(Island::Pill), What::Quick(Quick::Main), What::Music] {
                shown.panel = Some(Panel { what: what.clone(), monitor: 1, from: r });
                s.refresh(&st, motion, &shown, views::topic::VIEW)?;
                s.tick(Instant::now(), &st, true, None);
                let pop = s.surface(Slot::Pop).unwrap();
                assert_eq!(pop.what, what);
                assert!(!pop.glass.bare() && pop.glass.refractive());
                assert_eq!(s.island(Island::Apps), Some(r));
            }
            shown.panel = None;
            s.refresh(&st, motion, &shown, views::topic::VIEW)?;
            let now = Instant::now();
            s.tick(now, &st, true, None);
            s.tick(now + Duration::from_secs(10), &st, true, None);
            assert!(s.liquid.is_none(), "the last panel kept its backdrop texture");
            st.cfg.bar.icons_only = false;
            s.restyle(&st, motion, false, Some(&wall))?;
            s.refresh(&st, motion, &shown, views::topic::ALL)?;
            s.tick(Instant::now(), &st, true, None);
            assert!(s.surface(apps).unwrap().glass.refractive());
        }
        Ok(())
    }

    /// Exercise the UI message pump and real off-screen D3D surfaces. A tick
    /// measures submission, not the physical scan-out or a signed-in WebView.
    #[test]
    #[ignore = "timing probe, run on the Windows desktop with --release"]
    fn high_refresh_glass_render() -> Result<()> {
        use windows::Win32::System::WinRT::*;
        use windows::Win32::UI::WindowsAndMessaging::*;
        let _queue = unsafe {
            RoInitialize(RO_INIT_SINGLETHREADED)?;
            CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
        };
        win::register()?;
        let host = win::host()?;
        let clock = crate::frame_clock::FrameClock::new(host);
        let gfx = Gfx::new()?;
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: smooth_core::config::Lang::En, accent: None };
        let mut st = State::new(Default::default(), look);
        let wall = Bitmap::new(1920, 1080, [112, 90, 60, 255].repeat(1920 * 1080));
        let motion = Motion::default();
        st.cfg.bar.order = vec![Island::Apps, Island::Memory, Island::Cpu, Island::Pill, Island::Status];
        for (w, h, scale, hz) in [(1920, 1080, 1., 400.), (3840, 2160, 1.5, 239.99)] {
            let monitor = Monitor { id: 1, name: "test".into(), x: -22000, y: -22000, w, h, primary: false, scale };
            st.displays = vec![BarDisplay { monitor, key: "test".into(), enabled: true, refresh_hz: hz }];
            let mut s = Overlay::new(&gfx, &st, &st.displays[0].monitor)?;
            let mut shown = Shown::default();
            s.restyle(&st, motion, false, Some(&wall))?;
            s.refresh(&st, motion, &shown, views::topic::ALL)?;
            s.tick(Instant::now(), &st, true, None);
            let period = Duration::from_secs_f64(1. / hz);
            let mut cost = Vec::new();
            let mut intervals = Vec::new();
            for step in 0..6 {
                if step == 4 {
                    let panel = &mut s.bar.iter_mut().find(|(i, _)| *i == Island::Pill).unwrap().1;
                    panel.slide_music(scale, motion.music_slide(), views::bar::pill_height(&st, 0))?;
                } else {
                    shown.panel = match step {
                        0 | 1 => {
                            let i = if step == 0 { Island::Memory } else { Island::Cpu };
                            Some(Panel { what: What::Widget(i), monitor: 1, from: s.island(i).unwrap() })
                        }
                        3 => Some(Panel { what: What::Music, monitor: 1, from: s.island(Island::Pill).unwrap() }),
                        _ => None,
                    };
                    s.refresh(&st, motion, &shown, views::topic::VIEW)?;
                }
                let start = Instant::now();
                let mut last = start;
                loop {
                    let now = Instant::now();
                    let next = s.tick(now, &st, true, None);
                    if now - last >= period / 2 {
                        intervals.push(now - last);
                        cost.push(now.elapsed());
                    }
                    last = now;
                    assert!(s.liquid_warning().is_none());
                    if step == 4 && now - start >= motion.music_narrow_at() {
                        break;
                    }
                    let Some(due) = next else { break };
                    assert!(now - start < Duration::from_secs(2), "animation never slept after step {step}");
                    while Instant::now() < due {
                        clock.arm(Some(due));
                        unsafe {
                            let mut msg = MSG::default();
                            assert!(GetMessageW(&mut msg, None, 0, 0).as_bool());
                            DispatchMessageW(&msg);
                        }
                    }
                }
            }
            cost.sort_unstable();
            intervals.sort_unstable();
            let n = cost.len();
            assert!(n > 60);
            let slow = intervals.iter().filter(|&&d| d > period + period / 2).count();
            eprintln!(
                "{w}x{h} {hz}Hz, {n} intervals, p50 {:?}, p95 {:?}, >1.5 frames {slow}, CPU submit p50 {:?}, p95 {:?}",
                intervals[n / 2],
                intervals[n * 95 / 100],
                cost[n / 2],
                cost[n * 95 / 100]
            );
            assert!(cost[n * 95 / 100] < period);
            assert_eq!(s.tick(Instant::now() + Duration::from_secs(1), &st, true, None), None);
        }
        drop(clock);
        win::destroy(host);
        Ok(())
    }

    #[test]
    #[ignore = "requires an interactive desktop for off-screen composition"]
    fn liquid_panel_transitions() -> Result<()> {
        use windows::Win32::System::WinRT::*;
        let _queue = unsafe {
            RoInitialize(RO_INIT_SINGLETHREADED)?;
            CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
        };
        win::register()?;
        let gfx = Gfx::new()?;
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: smooth_core::config::Lang::En, accent: None };
        let mut st = State::new(Default::default(), look);
        let wall = Bitmap::new(64, 36, [112, 90, 60, 255].repeat(64 * 36));
        monitor_frame_rates(&gfx, &mut st, &wall)?;
        limits_and_star_tooltip_keep_the_music_pill_separate(&gfx, &mut st, &wall)?;
        exposed_capsules_move_with_the_player(&gfx, &mut st, &wall)?;
        widget_transfer_preserves_the_air_gap(&gfx, &mut st, &wall)?;
        music_absorbs_and_releases_multiple_neighbours(&gfx, &mut st, &wall)?;
        nearby_settings_panes_share_glass(&gfx, &mut st, &wall)?;
        widget_returns_to_the_last_capsule(&gfx, &mut st, &wall)?;
        detached_widgets_follow_their_own_capsule(&gfx, &mut st, &wall)?;
        smooth_settings_open_fold_and_reverse(&gfx, &wall, look)
    }

    fn detached_widgets_follow_their_own_capsule(gfx: &Rc<Gfx>, st: &mut State, wall: &Rc<Bitmap>) -> Result<()> {
        st.cfg.bar.order = vec![Island::Cpu, Island::Apps, Island::Pill, Island::Status];
        for (edge, scale, floating, reduced) in [(Edge::Bottom, 1., false, false), (Edge::Top, 1.5, true, false), (Edge::Top, 1., false, true)] {
            st.cfg.bar.edge = edge;
            st.cfg.bar.floating_panels = floating;
            let m = Monitor { id: 1, name: "test".into(), x: -22000, y: -22000, w: 1920, h: 1080, primary: false, scale };
            let motion = Motion { reduced, ..Motion::default() };
            let mut screen = Overlay::new(gfx, st, &m)?;
            screen.restyle(st, motion, false, Some(wall))?;
            let mut shown = Shown::default();
            screen.refresh(st, motion, &shown, views::topic::ALL)?;
            let pill = screen.island(Island::Pill).unwrap();
            shown.panel = Some(Panel { what: What::Music, monitor: 1, from: pill });
            screen.refresh(st, motion, &shown, views::topic::VIEW)?;
            let original = screen.surface(Slot::music(st)).unwrap();
            let root = original.glass.root.clone();
            let pin = shown.detach(st, screen.ctx, original.rect).unwrap();
            screen.refresh(st, motion, &shown, views::topic::VIEW)?;
            let pinned = screen.surface(pin).unwrap();
            assert_eq!(pinned.glass.root, root, "keep the running player and glass together");
            let r = pinned.rect;
            assert!(if edge == Edge::Top { r.y > pill.bottom() } else { r.bottom() < pill.y });
            assert_eq!(screen.island(Island::Pill), Some(pill));
            assert_eq!(screen.hit(st, r.cx(), r.cy()).unwrap().0, pin);
            assert_eq!(pinned.page.out.spots.iter().filter(|s| matches!(s.act, Act::Close)).count(), 1);
            if reduced {
                assert!(pinned.glass.settled(Instant::now()));
            }
            shown.pinned.clear();
            screen.refresh(st, motion, &shown, views::topic::VIEW)?;
            assert!(screen.surface(pin).is_none());
            if !reduced {
                let returning = screen.leaving.iter().find(|(s, _)| s.glass.root == root).unwrap();
                assert_eq!(returning.0.glass.target().rect, px(pill, scale));
            }
            screen.tick(Instant::now() + Duration::from_secs(2), st, true, None);
            assert!(screen.leaving.is_empty());
        }
        Ok(())
    }

    fn smooth_settings_open_fold_and_reverse(gfx: &Rc<Gfx>, wall: &Rc<Bitmap>, look: smooth_platform::util::SystemLook) -> Result<()> {
        use smooth_core::{config::LiquidPreset, edit::TextBox, i18n::tr};

        for (edge, scale, side) in [(Edge::Bottom, 1., Side::Here), (Edge::Top, 1.5, Side::Panel)] {
            let mut st = State::new(Default::default(), look);
            st.cfg.look.liquid_preset = LiquidPreset::Smooth;
            st.cfg.bar.edge = edge;
            let motion = st.apply_look();
            let m = Monitor { id: 1, name: "test".into(), x: -22000, y: -22000, w: 1680, h: 960, primary: false, scale };
            let mut screen = Overlay::new(gfx, &st, &m)?;
            let panel = Panel { what: What::Settings(Page::Look), monitor: 1, from: Rect::default() };
            let mut shown = Shown::default();
            screen.restyle(&st, motion, false, Some(wall))?;
            screen.step_aside(&st, motion, side, None);
            screen.refresh(&st, motion, &shown, views::topic::ALL)?;
            shown.panel = Some(panel.clone());
            screen.refresh(&st, motion, &shown, views::topic::VIEW)?;
            let glass = &screen.sheet.as_ref().unwrap().glass;
            let root = glass.root.clone();
            let target = glass.target();
            let drop = panel_drop(target, scale);
            let opening = motion.unfold().for_distance(drop.travel_to(target, scale), 400.);
            let landed = glass.settles_at();
            assert!(glass.shape(landed - opening.duration / 2).rect.w > target.rect.w);
            assert_eq!(glass.shape(landed), target);
            glass.move_to(target, None)?;

            shown.panel = None;
            screen.refresh(&st, motion, &shown, views::topic::VIEW)?;
            let leaving = &screen.leaving.iter().find(|(s, _)| s.what == panel.what).unwrap().0.glass;
            assert_eq!(leaving.target(), drop);
            shown.panel = Some(panel.clone());
            screen.refresh(&st, motion, &shown, views::topic::VIEW)?;
            let reopened = &screen.sheet.as_ref().unwrap().glass;
            assert!(reopened.root == root && reopened.visible() && !reopened.leaving());
            assert_eq!(reopened.target(), target);

            st.drafts.insert(Field::Settings, TextBox::new("Smooth"));
            screen.refresh(&st, motion, &shown, views::topic::VIEW)?;
            let page = &screen.sheet.as_ref().unwrap().page;
            let hit = page.order().into_iter().filter_map(|p| page.spot(p)).find_map(|s| match s.act {
                Act::Setting(Page::Look, r) if s.label == tr("Glass preset") => Some(r),
                _ => None,
            });
            st.setting = Some((Page::Look, hit.expect("Smooth should find the preset switch")));
            st.drafts.remove(&Field::Settings);
            screen.refresh(&st, motion, &shown, views::topic::VIEW)?;
            let page = &screen.sheet.as_ref().unwrap().page;
            assert!(page.order().into_iter().any(|p| page.spot(p).unwrap().label == "Smooth" && page.in_view(page.place(p).unwrap())));
        }
        Ok(())
    }

    fn widget_transfer_preserves_the_air_gap(gfx: &Rc<Gfx>, st: &mut State, wall: &Rc<Bitmap>) -> Result<()> {
        let motion = Motion::default();
        st.cfg.bar.order = vec![Island::Memory, Island::Cpu, Island::Ai, Island::Apps, Island::Pill, Island::Status];
        for (edge, scale) in [(Edge::Bottom, 1.5), (Edge::Top, 1.)] {
            st.cfg.bar.edge = edge;
            let m = Monitor { id: 1, name: "test".into(), x: -22000, y: -22000, w: 1920, h: 1080, primary: false, scale };
            let mut s = Overlay::new(gfx, st, &m)?;
            let mut shown = Shown::default();
            s.restyle(st, motion, false, Some(wall))?;
            s.refresh(st, motion, &shown, views::topic::ALL)?;
            let count = |s: &Overlay, slot| s.surface(slot).unwrap().glass.root.Children().unwrap().Count().unwrap();
            shown.panel = Some(Panel { what: What::Widget(Island::Memory), monitor: 1, from: s.island(Island::Memory).unwrap() });
            s.refresh(st, motion, &shown, views::topic::VIEW)?;
            let popup = &s.pop.as_ref().unwrap().glass;
            popup.move_to(popup.target(), None)?;
            s.tick(Instant::now(), st, true, None);
            let slots = [Slot::Pop, Slot::Bar(Island::Memory), Slot::Bar(Island::Cpu), Slot::Bar(Island::Ai)];
            let baseline = slots.map(|slot| count(&s, slot));
            shown.panel = Some(Panel { what: What::Widget(Island::Cpu), monitor: 1, from: s.island(Island::Cpu).unwrap() });
            s.refresh(st, motion, &shown, views::topic::VIEW)?;
            let start = Instant::now();
            let mut paired = false;
            for ms in (0..=360).step_by(8) {
                s.tick(start + Duration::from_millis(ms), st, true, None);
                let [panel, ram, cpu, limits] = slots.map(|slot| count(&s, slot));
                assert_eq!(panel, baseline[0], "the panel extruded into both rounded corners at {ms}ms");
                assert_eq!(limits, baseline[3], "transfer spread to an unrelated capsule");
                assert_eq!(ram > baseline[1], cpu > baseline[2]);
                paired |= ram > baseline[1];
            }
            assert!(paired, "the two selected capsules should still interact");
            assert_eq!(slots.map(|slot| count(&s, slot)), baseline);
        }
        Ok(())
    }

    fn exposed_capsules_move_with_the_player(gfx: &Rc<Gfx>, st: &mut State, wall: &Rc<Bitmap>) -> Result<()> {
        let motion = Motion::default();
        st.cfg.bar.order = vec![Island::Apps, Island::Ai, Island::Pill, Island::Status];
        let m = Monitor { id: 1, name: "test".into(), x: -22000, y: -22000, w: 3840, h: 2160, primary: false, scale: 1.5 };
        let mut screen = Overlay::new(gfx, st, &m)?;
        let mut shown = Shown::default();
        screen.restyle(st, motion, false, Some(wall))?;
        screen.refresh(st, motion, &shown, views::topic::ALL)?;
        screen.tick(Instant::now(), st, true, None);
        let pill = screen.island(Island::Pill).unwrap();
        let gap = (pill.x - screen.island(Island::Ai).unwrap().right()) * m.scale;
        for opening in [true, false] {
            shown.panel = opening.then_some(Panel { what: What::Music, from: pill, monitor: 1 });
            screen.refresh(st, motion, &shown, views::topic::VIEW)?;
            let ai = &screen.surface(Slot::Bar(Island::Ai)).unwrap().glass;
            let player = &screen.surface(Slot::Bar(Island::Pill)).unwrap().glass;
            let start = Instant::now();
            for frame in 0..=160 {
                let at = start + Duration::from_micros(2500 * frame);
                let actual = player.shape(at).rect.x - ai.shape(at).rect.right();
                assert!((actual - gap).abs() <= 2., "opening={opening}, gap {actual} instead of {gap} at frame {frame}");
            }
            assert!(ai.settles_at() <= player.settles_at() + Duration::from_millis(2));
            player.move_to(player.target(), None)?;
            ai.move_to(ai.target(), None)?;
        }
        Ok(())
    }

    fn limits_and_star_tooltip_keep_the_music_pill_separate(gfx: &Rc<Gfx>, st: &mut State, wall: &Rc<Bitmap>) -> Result<()> {
        use smooth_core::config::FrameRate::*;
        let motion = Motion::default();
        st.cfg.bar.order = vec![Island::Apps, Island::Ai, Island::Pill];
        st.cfg.ai.detail = smooth_core::config::Detail::Rings;
        st.accounts = vec![smooth_core::usage::Plan {
            id: "codex".into(),
            name: "Codex".into(),
            windows: vec![smooth_core::usage::Window { used: 40., length: 18000, label: String::new(), resets_at: 0 }],
            ..Default::default()
        }];
        for (edge, scale, rate) in [(Edge::Bottom, 1., Full), (Edge::Top, 1.5, Half), (Edge::Top, 1., Quarter), (Edge::Bottom, 1.5, Fixed60)] {
            st.cfg.look.frame_rate = rate;
            st.cfg.bar.edge = edge;
            let m = Monitor { id: 1, name: "test".into(), x: -22000, y: -22000, w: 1920, h: 1080, primary: false, scale };
            let mut screen = Overlay::new(gfx, st, &m)?;
            let mut shown = Shown::default();
            screen.restyle(st, motion, false, Some(wall))?;
            screen.refresh(st, motion, &shown, views::topic::ALL)?;
            screen.tick(Instant::now(), st, true, None);
            let ai = screen.island(Island::Ai).unwrap();
            let pill = screen.island(Island::Pill).unwrap();
            let star = rect(pill.x + 4., pill.cy() - 14., 28., 28.);
            let layers = |s: &Overlay, i| s.surface(Slot::Bar(i)).unwrap().glass.root.Children().unwrap().Count().unwrap();
            let baseline = [Island::Ai, Island::Pill].map(|i| layers(&screen, i));
            shown.tip = Some(Panel { what: What::Tip("Яндекс Музыка".into()), monitor: 1, from: star });
            screen.refresh(st, motion, &shown, views::topic::VIEW)?;
            let now = Instant::now() + Duration::from_millis(70);
            screen.tick(now, st, true, None);
            assert_eq!(layers(&screen, Island::Pill), baseline[1], "the star tooltip grew a bridge to the player");
            shown.tip = None;
            shown.panel = Some(Panel { what: What::Widget(Island::Ai), monitor: 1, from: ai });
            for opening in [true, false] {
                if !opening {
                    shown.panel = None;
                }
                screen.refresh(st, motion, &shown, views::topic::VIEW)?;
                let popup = if opening { screen.pop.as_ref().unwrap() } else { &screen.leaving.last().unwrap().0 };
                let now = Instant::now();
                for ms in [0, 8, 24, 50, 90, 130] {
                    let r = popup.glass.shape(now + Duration::from_millis(ms)).rect;
                    let gap = if edge == Edge::Bottom { ai.y * scale - r.bottom() } else { r.y - ai.bottom() * scale };
                    assert!(gap >= 5. * scale, "limits touched the bar with {gap}px clearance on {edge:?}");
                }
                screen.tick(now + Duration::from_millis(95), st, true, None);
                assert_eq!([Island::Ai, Island::Pill].map(|i| layers(&screen, i)), baseline, "a single click connected unrelated lenses");
                assert_eq!(screen.surface(Slot::Bar(Island::Pill)).unwrap().glass.shape(now).rect, px(pill, scale));
            }
            assert_eq!(screen.tick(Instant::now() + Duration::from_secs(2), st, true, None), None);
            st.cfg.bar.floating_panels = true;
            shown.panel = Some(Panel { what: What::Music, monitor: 1, from: star });
            screen.refresh(st, motion, &shown, views::topic::VIEW)?;
            screen.tick(Instant::now(), st, true, None);
            shown.panel = Some(Panel { what: What::Widget(Island::Ai), monitor: 1, from: ai });
            screen.refresh(st, motion, &shown, views::topic::VIEW)?;
            screen.tick(Instant::now() + Duration::from_millis(85), st, true, None);
            assert_eq!([Island::Ai, Island::Pill].map(|i| layers(&screen, i)), baseline, "limits attached to the floating player");
            st.cfg.bar.floating_panels = false;
        }
        st.cfg.look.frame_rate = Full;
        Ok(())
    }

    fn monitor_frame_rates(gfx: &Rc<Gfx>, st: &mut State, wall: &Rc<Bitmap>) -> Result<()> {
        use smooth_core::config::FrameRate::*;
        let motion = Motion::default();
        for (id, hz) in [(1, 240.), (2, 400.)] {
            let monitor = Monitor { id, name: "test".into(), x: -22000, y: -22000, w: 1680, h: 1080, primary: false, scale: 1. };
            st.displays.push(BarDisplay { monitor, key: id.to_string(), enabled: true, refresh_hz: hz });
        }
        for index in 0..2 {
            let display = &st.displays[index];
            let hz = display.refresh_hz;
            let mut screen = Overlay::new(gfx, st, &display.monitor)?;
            let mut now = Instant::now();
            for (rate, expected) in [(Full, hz), (Half, hz / 2.), (Quarter, hz / 4.), (Fixed60, 60.)] {
                st.cfg.look.frame_rate = rate;
                screen.restyle(st, motion, false, Some(wall))?;
                screen.refresh(st, motion, &Shown::default(), views::topic::ALL)?;
                let pill = screen.surface(Slot::Bar(Island::Pill)).unwrap();
                pill.glass.couple(None, Duration::from_secs(3));
                now = now.max(Instant::now()) + Duration::from_millis(40);
                let period = Duration::from_secs_f64(1. / expected);
                let mut due = screen.tick(now, st, true, None).expect("no glass frame");
                assert_eq!(due - now, period, "monitor {hz}, {rate:?}");
                for i in 1..=12 {
                    // Inject a late dispatch and an extra mid-frame event.
                    assert_eq!(screen.tick(due - period / 3, st, true, None), Some(due));
                    due = screen.tick(due + Duration::from_micros(260), st, true, None).unwrap();
                    assert_eq!(due, now + period * (i + 1), "timer drift on monitor {hz}, {rate:?}");
                }
                now = due;
            }
            assert_eq!(screen.tick(now + Duration::from_secs(4), st, true, None), None);
        }
        st.displays.clear();
        st.cfg.look.frame_rate = Full;
        Ok(())
    }

    fn nearby_settings_panes_share_glass(gfx: &Rc<Gfx>, st: &mut State, wall: &Rc<Bitmap>) -> Result<()> {
        let m = Monitor { id: 1, name: "test".into(), x: -22000, y: -22000, w: 1920, h: 1080, primary: false, scale: 1. };
        let motion = Motion::default();
        let mut screen = Overlay::new(gfx, st, &m)?;
        screen.restyle(st, motion, false, Some(wall))?;
        let mut shown = Shown::default();
        screen.refresh(st, motion, &shown, views::topic::ALL)?;
        shown.panel = Some(Panel { what: What::Settings(Page::Look), monitor: 1, from: screen.island(Island::Pill).unwrap() });
        st.side_by_side = true;
        screen.refresh(st, motion, &shown, views::topic::VIEW)?;
        st.side_by_side = false;
        assert!(screen.player.is_some());
        let now = Instant::now() + Duration::from_millis(190);
        assert!(screen.tick(now, st, true, None).is_some_and(|t| t > now && t <= now + Duration::from_millis(20)), "no contact frame between the three windows");
        assert_eq!(screen.tick(now + Duration::from_secs(2), st, true, None), None);
        Ok(())
    }

    fn music_absorbs_and_releases_multiple_neighbours(gfx: &Rc<Gfx>, st: &mut State, wall: &Rc<Bitmap>) -> Result<()> {
        let motion = Motion::default();
        for (edge, scale, left) in [(Edge::Bottom, 1., true), (Edge::Top, 1.5, false)] {
            st.cfg.bar.edge = edge;
            st.cfg.bar.order =
                if left { vec![Island::Apps, Island::Memory, Island::Cpu, Island::Pill, Island::Status] } else { vec![Island::Pill, Island::Cpu, Island::Memory, Island::Apps, Island::Status] };
            let m = Monitor { id: 1, name: "test".into(), x: -22000, y: -22000, w: 1680, h: 1080, primary: false, scale };
            let mut screen = Overlay::new(gfx, st, &m)?;
            screen.restyle(st, motion, false, Some(wall))?;
            let mut shown = Shown::default();
            screen.refresh(st, motion, &shown, views::topic::ALL)?;
            let from = screen.island(Island::Pill).unwrap();
            let neighbours = [Island::Cpu, Island::Memory].map(|i| (i, screen.island(i).unwrap()));
            shown.panel = Some(Panel { what: What::Music, monitor: 1, from });
            screen.refresh(st, motion, &shown, views::topic::VIEW)?;
            let owner = &screen.surface(Slot::Bar(Island::Pill)).unwrap().glass;
            for (i, r) in neighbours {
                let departing = screen.leaving.iter().find(|(s, _)| s.what == What::Island(i)).expect("fixture must displace both widgets");
                let drop = departing.0.glass.target().rect;
                assert!(drop.w < r.w * scale && drop.h < r.h * scale, "{i:?} disappeared in place at {drop:?}");
                assert_eq!(drop.cx() > r.cx() * scale, left);
                assert!(owner.target().rect.contains(drop.cx(), drop.cy()));
            }
            owner.move_to(owner.target(), None)?;
            screen.tick(Instant::now() + Duration::from_secs(1), st, true, None);
            shown.panel = None;
            screen.refresh(st, motion, &shown, views::topic::VIEW)?;
            for (i, r) in neighbours {
                assert!(screen.island(i).is_none());
                assert_ne!(screen.hit(st, r.cx(), r.cy()).map(|hit| hit.0), Some(Slot::Bar(i)));
            }
            let owner = &screen.surface(Slot::Bar(Island::Pill)).unwrap().glass;
            let at = Instant::now() + Duration::from_millis(210);
            let returning = |i| screen.rejoining.iter().find(|p| p.0 == i).unwrap().1.glass.shape(at).rect;
            let cpu = returning(Island::Cpu);
            let memory = returning(Island::Memory);
            let gap = if left { cpu.x - memory.right() } else { memory.x - cpu.right() };
            assert!(gap <= 12. * scale, "returning widgets lost contact: {gap}px");
            owner.move_to(owner.target(), None)?;
            screen.refresh(st, motion, &shown, views::topic::VIEW)?;
            for (i, r) in neighbours {
                let glass = &screen.surface(Slot::Bar(i)).unwrap().glass;
                assert!(glass.shape(Instant::now()).rect.w < r.w * scale, "{i:?} reappeared at full width");
                assert_eq!(glass.shape(glass.settles_at()).rect, px(r, scale));
                assert_eq!(screen.hit(st, r.cx(), r.cy()).unwrap().0, Slot::Bar(i));
            }
            // Reverse before the departing glasses have faded. Exercise both
            // cases, while the neighbours are still exposed and once covered.
            let original = screen.surface(Slot::Bar(Island::Cpu)).unwrap().glass.root.clone();
            shown.panel = Some(Panel { what: What::Music, monitor: 1, from });
            screen.refresh(st, motion, &shown, views::topic::VIEW)?;
            if left {
                let owner = &screen.surface(Slot::Bar(Island::Pill)).unwrap().glass;
                owner.move_to(owner.target(), None)?;
            }
            shown.panel = None;
            screen.refresh(st, motion, &shown, views::topic::VIEW)?;
            let widget = screen.bar.iter().chain(&screen.rejoining).find(|b| b.0 == Island::Cpu).unwrap();
            assert_eq!(widget.1.glass.root, original, "a second glass appeared on reversal");
            assert_eq!(widget.1.glass.target().rect, px(neighbours[0].1, scale));
            assert!(!screen.leaving.iter().any(|(s, _)| matches!(s.what, What::Island(Island::Cpu | Island::Memory))));
            assert!(screen.liquid_warning().is_none());
        }
        Ok(())
    }

    fn widget_returns_to_the_last_capsule(gfx: &Rc<Gfx>, st: &mut State, wall: &Rc<Bitmap>) -> Result<()> {
        st.cfg.bar.order = vec![Island::Memory, Island::Cpu, Island::Apps, Island::Pill, Island::Status];
        for (edge, scale, reduced) in [(Edge::Bottom, 1., false), (Edge::Top, 1.5, false), (Edge::Top, 1., true)] {
            st.cfg.bar.edge = edge;
            let m = Monitor { id: 1, name: "test".into(), x: -22000, y: -22000, w: 1920, h: 1080, primary: false, scale };
            let motion = Motion { reduced, ..Motion::default() };
            let mut screen = Overlay::new(gfx, st, &m)?;
            screen.restyle(st, motion, false, Some(wall))?;
            let mut shown = Shown::default();
            screen.refresh(st, motion, &shown, views::topic::ALL)?;
            let memory = screen.island(Island::Memory).unwrap();
            let cpu = screen.island(Island::Cpu).unwrap();
            shown.panel = Some(Panel { what: What::Widget(Island::Memory), monitor: 1, from: memory });
            screen.refresh(st, motion, &shown, views::topic::VIEW)?;
            assert_eq!(screen.resting_island(st, Island::Cpu), Some(cpu), "the CPU anchor must ignore the expanded neighbour");
            let panel = screen.pop.as_ref().unwrap();
            let initial = panel.glass.shape(Instant::now()).rect;
            let target = panel.glass.target().rect;
            if reduced {
                assert_eq!(initial, target);
                continue;
            }
            assert!(initial.h < memory.h * 2. * scale && (initial.cx() - memory.cx() * scale).abs() < 5. * scale, "opened at {initial:?} instead of {memory:?}");
            let middle = panel.glass.shape(Instant::now() + Duration::from_millis(90)).rect;
            assert!(initial.h < middle.h && middle.h < target.h);
            assert_eq!(panel.glass.shape(panel.glass.settles_at()).rect, target);
            assert_eq!(screen.hit(st, cpu.cx(), cpu.cy()).unwrap().0, Slot::Bar(Island::Cpu));
            if edge == Edge::Bottom {
                // A button near the left end of the next capsule leaves both
                // 340-DIP panels clamped to the same margin. Only the neck moves.
                std::thread::sleep(Duration::from_millis(550));
                let button = rect(cpu.x, cpu.y, 36., cpu.h);
                shown.panel = Some(Panel { what: What::Widget(Island::Cpu), monitor: 1, from: button });
                screen.refresh(st, motion, &shown, views::topic::VIEW)?;
                assert_eq!(screen.pop.as_ref().unwrap().glass.target().rect, target);
                let now = Instant::now();
                let next = screen.tick(now, st, true, None);
                assert!(next.is_some_and(|t| t <= now + Duration::from_millis(20)), "no glass transfer between stationary panels: {next:?}");
            }
            shown.panel = Some(Panel { what: What::Widget(Island::Cpu), monitor: 1, from: cpu });
            screen.refresh(st, motion, &shown, views::topic::VIEW)?;
            assert_eq!(screen.island(Island::Memory), Some(memory));
            shown.panel = None;
            screen.refresh(st, motion, &shown, views::topic::VIEW)?;
            let departing = &screen.leaving.last().unwrap().0.glass;
            let end = departing.target().rect;
            assert!(end.h <= cpu.h * scale && (end.cx() - cpu.cx() * scale).abs() <= scale, "closed at {end:?}");
            assert!(!end.contains(memory.cx() * scale, memory.cy() * scale));
            assert!(if edge == Edge::Top { end.y >= cpu.bottom() * scale - 1. } else { end.bottom() <= cpu.y * scale + 1. });
            assert!(screen.pop.is_none());
            if edge == Edge::Bottom {
                // Reverse while the old panel is still large. There must not
                // be a second copy of the closing CPU panel under the new one.
                shown.panel = Some(Panel { what: What::Widget(Island::Cpu), monitor: 1, from: cpu });
                screen.refresh(st, motion, &shown, views::topic::VIEW)?;
                assert!(screen.leaving.is_empty(), "old CPU panel still fading under the new one");
                assert!(screen.pop.as_ref().unwrap().glass.visible());
            }
            screen.tick(Instant::now() + Duration::from_secs(2), st, true, None);
            assert!(screen.leaving.is_empty());
        }
        Ok(())
    }

    #[test]
    fn widgets_and_a_single_settings_sheet_can_detach() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: smooth_core::config::Lang::En, accent: None };
        let st = State::new(Default::default(), look);
        let ctx = Ctx { apps: 0, monitor: 2, w: 1440., h: 900. };
        let mut shown = Shown::default();
        let from = rect(40., 850., 100., 40.);
        let r = rect(8., 428., 340., 420.);
        for what in [What::Island(Island::Cpu), What::Widget(Island::Apps), What::Windows("test".into()), What::Switcher] {
            shown.panel = Some(Panel { what: what.clone(), monitor: 2, from });
            assert!(shown.detach(&st, ctx, r).is_none());
            assert_eq!(shown.panel.as_ref().unwrap().what, what);
        }
        let mut slots = vec![];
        for kind in [Island::Cpu, Island::Memory, Island::Mod(5)] {
            shown.panel = Some(Panel { what: What::Widget(kind), monitor: 2, from });
            let slot = shown.detach(&st, ctx, r).unwrap();
            assert!(!slots.contains(&slot));
            slots.push(slot);
            assert!(shown.panel.is_none());
        }
        let first = &shown.pinned[0];
        assert_eq!(first.rect.x, r.x);
        for pin in &shown.pinned[1..] {
            assert!(pin.rect.x >= first.rect.right() || pin.rect.bottom() <= first.rect.y);
            assert!(pin.rect.right() <= ctx.w && pin.rect.y >= 0.);
        }
        let sheet = layout::settings_rect(&st, ctx, (948., 696.));
        shown.panel = Some(Panel { what: What::Settings(Page::Bar), monitor: 2, from });
        assert!(shown.detach(&st, ctx, sheet).is_some());
        assert_eq!(shown.settings_pin().unwrap().rect, sheet);
        shown.panel = Some(Panel { what: What::Settings(Page::General), monitor: 2, from });
        assert!(shown.detach(&st, ctx, sheet).is_none());
    }

    #[test]
    fn music_holds_back_only_widgets_that_would_overlap_on_the_small_monitor() {
        let limits = rect(1344.0, 1029.0, 40.0, 40.0);
        let tray = rect(1744.0, 1029.0, 168.0, 40.0);
        let mut row = vec![(Island::Ai, limits), (Island::Status, tray)];
        let wide = rect(872.0, 1012.0, 864.0, 60.0);
        assert_eq!(defer_covered(&mut row, Island::Pill, wide, 1.0, |i| i == Island::Status), vec![(Island::Ai, limits)]);
        assert_eq!(row, vec![(Island::Status, tray)]);
        row.push((Island::Ai, limits));
        assert!(defer_covered(&mut row, Island::Pill, rect(1392., 1026., 344., 46.), 1.0, |_| false).is_empty());
        assert_eq!(row.len(), 2);
        assert!(defer_covered(&mut row, Island::Pill, px(wide, 1.5), 1.5, |_| true).is_empty());
    }

    #[test]
    fn floating_panels_leave_their_islands_in_place() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: smooth_core::config::Lang::En, accent: None };
        let mut st = State::new(Default::default(), look);
        for floating in [false, true, false] {
            st.cfg.bar.floating_panels = floating;
            assert_eq!(grows_from(&st, 0, &What::Start), None);
            assert!(!in_the_middle(&What::Start));
            for what in [What::Music, What::Home(Island::Pill), What::Player, What::Clips, What::Code, What::Shot, What::Update] {
                assert_eq!(grows_from(&st, 0, &what), (!floating).then_some(Island::Pill));
            }
            assert_eq!(grows_from(&st, 0, &What::Quick(Quick::Main)), (!floating).then_some(Island::Status));
            assert_eq!(grows_from(&st, 0, &What::Home(Island::Status)), (!floating).then_some(Island::Status));
            assert_eq!(grows_from(&st, 0, &What::Widget(Island::Github)), None);
        }
    }
    #[test]
    fn v13_visibility_sequence() {
        let scene = Scene { away: true, ..Default::default() };
        assert_eq!(Side::with_pill(scene, true), Side::Pill);
        assert_eq!(Side::with_pill(scene, false), Side::Gone);
        assert_eq!(Side::with_pill(Scene::default(), false), Side::Row);
        assert!(!Side::Row.shows(Island::Pill));
        assert!(Side::Row.shows(Island::Apps));
    }

    #[test]
    fn v13_visibility_edge() {
        let now = Instant::now();
        let mut edge = PillEdge::default();
        for (ms, inside, hold, expected) in [
            (0, true, false, false),
            (249, true, false, false),
            (250, true, false, true),
            (300, false, false, true),
            (699, false, false, true),
            (700, false, false, false),
            (800, true, false, false),
            (999, false, false, false),
            (1100, true, false, false),
            (1349, true, false, false),
            (1350, true, false, true),
            (1400, false, true, true),
            (2000, false, true, true),
        ] {
            edge.update(now + Duration::from_millis(ms), inside, hold);
            assert_eq!(edge.shown, expected, "at {ms}");
        }
        let zone = pill_zone(1000.);
        assert!(zone.contains(500., 2.));
        assert!(!zone.contains(500., -1.) && !zone.contains(621., 1.));
        assert!(!edge_enabled(true, true));
        assert!(!edge_enabled(false, false));
    }

    #[test]
    fn the_bar_leaves_only_when_nobody_needs_it() {
        let away = Scene { away: true, ..Default::default() };
        assert_eq!(Side::of(Scene { news: true, middle: true, ..Default::default() }), Side::Here);
        assert_eq!(Side::of(away), Side::Gone);
        assert_eq!(Side::of(Scene { revealed: true, ..away }), Side::Here);
        assert_eq!(Side::of(Scene { used: true, news: true, ..away }), Side::Here);
        assert_eq!(Side::of(Scene { news: true, middle: true, ..away }), Side::Pill);
        assert_eq!(Side::of(Scene { middle: true, ..away }), Side::Panel);
        assert!(Side::Pill.shows(Island::Pill) && !Side::Pill.shows(Island::Apps));
    }
}
