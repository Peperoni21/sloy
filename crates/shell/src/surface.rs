//! A piece of glass together with what is in it. Painting happens only here; everything that
//! moves is handed to the compositor.
use crate::state::{Field, SetupStep, State, What};
use crate::ui::{draw_sprite, Ctx, Drawn, Out, Spot, Sprite, Ui};
use crate::views;
use smooth_compose::glass::{dissolve, fade, go, scale, zoom};
use smooth_compose::parts::{glide, soft_edges, Caret, Frame, Lens, Marquee, Wave};
use smooth_compose::play;
use smooth_compose::{Gfx, Glass, GlassStyle, Layer, Shape};
use smooth_core::color::Color;
use smooth_core::config::Edge;
use smooth_core::{rect, Rect};
use smooth_motion::{Motion, Spring};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

/// What painting needs to know.
pub struct Cx<'a> {
    pub gfx: &'a Rc<Gfx>,
    pub st: &'a State,
    pub motion: Motion,
    pub ctx: Ctx,
    pub scale: f32,
    pub lens: &'a Lens,
}

const TILE: f32 = 480.0;
/// How much an icon grows right under the pointer.
pub(crate) const GROWTH: f32 = 1.4;
pub(crate) const REACH: f32 = 92.0;

pub fn px(r: Rect, k: f32) -> Rect {
    let (x, y) = ((r.x * k).round(), (r.y * k).round());
    rect(x, y, (r.right() * k).round() - x, (r.bottom() * k).round() - y)
}

/// One of the clickable places of a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Chrome(usize),
    Body(usize),
}

fn adjacent(a: Rect, b: Rect) -> bool {
    let (dx, dy) = ((a.cx() - b.cx()).abs(), (a.cy() - b.cy()).abs());
    let row = dx < 1. && (a.w - b.w).abs() < 1. && dy < (a.h + b.h) * 0.8;
    let column = dy < 1. && (a.h - b.h).abs() < 1. && dx < (a.w + b.w) * 0.8;
    row || column
}

#[test]
fn hover_moves_between_neighbours_but_never_skips_a_row() {
    let r = rect(10., 4., 620., 42.);
    assert!(adjacent(r, r.offset(0., 48.)));
    assert!(!adjacent(r, r.offset(0., 96.)));
    assert!(!adjacent(r, r.offset(640., 48.)));
    assert!(adjacent(r, r.offset(640., 0.)));
}

/// Key by the track, not by the number or text of a setting. A row added
/// above a switch must never send a thumb sliding through the list.
#[derive(Default)]
struct Knobs(HashMap<(u32, u32), (Layer, Color, f32)>);

impl Knobs {
    fn sync(&mut self, cx: &Cx, host: &ContainerVisual, out: &Out, scroll: Option<(f32, f32, f32)>) -> Result<()> {
        if out.switches.is_empty() && self.0.is_empty() {
            return Ok(());
        }
        let k = cx.scale;
        let kids = host.Children()?;
        let mut old = std::mem::take(&mut self.0);
        for &(track, on) in &out.switches {
            if scroll.is_some_and(|(y, view, _)| track.bottom() < y - TILE || track.y > y + view + TILE) {
                continue;
            }
            let key = (track.x.to_bits(), track.y.to_bits());
            let ink = if on { cx.st.pal.on_accent } else { cx.st.pal.dim };
            let x = (crate::ui::switch_center(track, on) - 10.) * k;
            let y = (track.cy() - 10.) * k;
            let paint = |l: &Layer| l.paint(20., 20., k, |p| crate::ui::switch_thumb(p, 10., 10., ink));
            let layer = if let Some((l, color, was)) = old.remove(&key) {
                if color != ink || l.stale() {
                    paint(&l)?;
                }
                if x != was {
                    go(&l.visual, h!("Offset.X"), None, x, cx.motion.follow(), Duration::ZERO)?;
                }
                l
            } else {
                let l = cx.gfx.layer()?;
                paint(&l)?;
                l.visual.SetOffset(Vector3 { X: x, Y: y, Z: 0. })?;
                if let Some((_, view, total)) = scroll.filter(|(_, view, total)| total > view) {
                    soft_edges(cx.gfx, &l, &host.cast()?, y, view * k, total * k, 26. * k)?;
                }
                kids.InsertAtTop(&l.visual)?;
                l
            };
            self.0.insert(key, (layer, ink, x));
        }
        for (l, _, _) in old.into_values() {
            kids.Remove(&l.visual)?;
        }
        Ok(())
    }
}

#[test]
fn switch_thumb_reuses_its_visual_and_releases_offscreen_rows() -> Result<()> {
    use windows::Win32::System::WinRT::*;
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let gfx = Gfx::new()?;
    let mut st =
        State::new(Default::default(), smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: smooth_core::config::Lang::En, accent: None });
    let motion = st.apply_look();
    let ctx = Ctx { apps: 0, monitor: 1, w: 1280., h: 800. };
    let lens = Lens::new(&gfx)?;
    for scale in [1., 1.25, 1.5, 2.] {
        let cx = Cx { gfx: &gfx, st: &st, motion, ctx, scale, lens: &lens };
        let host = gfx.compositor.CreateContainerVisual()?;
        let mut knobs = Knobs::default();
        let mut out = Out { switches: vec![(rect(90., 12., 42., 24.), false), (rect(90., 1520., 42., 24.), true)], ..Default::default() };
        let scroll = |y| Some((y, 360., 2200.));
        knobs.sync(&cx, &host, &out, scroll(0.))?;
        let first = knobs.0.values().next().unwrap().0.visual.clone();
        for on in [true, false, true] {
            out.switches[0].1 = on;
            knobs.sync(&cx, &host, &out, scroll(0.))?;
            let (layer, _, x) = knobs.0.values().next().unwrap();
            assert_eq!(layer.visual, first);
            assert_eq!(*x, if on { 110. * scale } else { 92. * scale });
            assert_eq!(host.Children()?.Count()?, 1);
        }
        knobs.sync(&cx, &host, &out, scroll(1500.))?;
        assert_ne!(knobs.0.values().next().unwrap().0.visual, first);
        knobs.sync(&cx, &host, &Out::default(), scroll(1500.))?;
        assert_eq!(host.Children()?.Count()?, 0);
    }
    Ok(())
}

/// The scrolled part. It is painted in strips, and only the ones near the view exist.
struct Body {
    clip: ContainerVisual,
    scroller: ContainerVisual,
    strips: BTreeMap<i32, Layer>,
    knobs: Knobs,
    hover: Frame,
    ring: Option<Frame>,
    focus: Option<Frame>,
    caret: Option<Caret>,
    thumb: SpriteVisual,
    area: Rect,
    total: f32,
    scroll: f32,
    out: Out,
}

impl Body {
    fn new(cx: &Cx, host: &ContainerVisual, area: Rect, total: f32) -> Result<Body> {
        let c = &cx.gfx.compositor;
        let k = cx.scale;
        let a = px(area, k);
        let clip = c.CreateContainerVisual()?;
        clip.SetOffset(Vector3 { X: a.x, Y: a.y, Z: 0.0 })?;
        clip.SetSize(Vector2 { X: a.w, Y: a.h })?;
        clip.SetClip(&c.CreateInsetClip()?)?;
        let scroller = c.CreateContainerVisual()?;
        clip.Children()?.InsertAtTop(&scroller)?;
        let hover = Frame::new(cx.gfx, (a.w, total * k), 0.0, cx.st.pal.glow)?;
        scroller.Children()?.InsertAtTop(&hover.visual)?;
        let thumb = c.CreateSpriteVisual()?;
        thumb.SetBrush(&c.CreateColorBrushWithColor(smooth_compose::glass::ui_color(cx.st.pal.faint))?)?;
        thumb.SetOpacity(0.0)?;
        clip.Children()?.InsertAtTop(&thumb)?;
        host.Children()?.InsertAtTop(&clip)?;
        Ok(Body { clip, scroller, strips: BTreeMap::new(), knobs: Knobs::default(), hover, ring: None, focus: None, caret: None, thumb, area, total, scroll: 0.0, out: Out::default() })
    }
    fn paint(&mut self, cx: &Cx, w: &What, again: bool) -> Result<()> {
        let k = cx.scale;
        let last = ((self.total / TILE).ceil() as i32 - 1).max(0);
        let from = (((self.scroll - TILE * 0.5) / TILE).floor() as i32).clamp(0, last);
        let to = (((self.scroll + self.area.h + TILE * 0.5) / TILE).floor() as i32).clamp(0, last);
        let kids = self.scroller.Children()?;
        self.strips.retain(|i, l| {
            let keep = (from - !again as i32..=to + !again as i32).contains(i);
            if !keep {
                let _ = kids.Remove(&l.visual);
            }
            keep
        });
        for i in from..=to {
            if self.strips.contains_key(&i) && !again {
                continue;
            }
            let y = i as f32 * TILE;
            let h = TILE.min(self.total - y).max(1.0);
            let fresh = !self.strips.contains_key(&i);
            if fresh {
                self.strips.insert(i, cx.gfx.layer()?);
            }
            let l = &self.strips[&i];
            let out = &mut self.out;
            l.paint(self.area.w, h, k, |p| {
                p.inner(rect(0.0, -y, self.area.w, self.total), |p| {
                    let mut ui = Ui::new(p, cx.st, cx.ctx);
                    ui.compose_switches = !cx.motion.reduced;
                    views::body(&mut ui, w);
                    *out = ui.out;
                })
            })?;
            if fresh {
                let top = (y * k).round();
                l.visual.SetOffset(Vector3 { X: 0.0, Y: top, Z: 0.0 })?;
                if self.limit() > 0.0 {
                    soft_edges(cx.gfx, l, &self.scroller.cast()?, top, self.area.h * k, self.total * k, 26.0 * k)?;
                }
                kids.InsertAtBottom(&l.visual)?;
            }
        }
        self.knobs.sync(cx, &self.scroller, &self.out, Some((self.scroll, self.area.h, self.total)))?;
        match self.out.ring {
            Some((r, q)) => {
                if self.ring.is_none() {
                    let f = Frame::new(cx.gfx, (self.area.w * k, self.total * k), (2.0 * k).round(), cx.st.pal.accent)?;
                    kids.InsertAtTop(&f.visual)?;
                    self.ring = Some(f);
                }
                self.ring.as_ref().unwrap().go(px(r, k), q * k, cx.motion.follow(), Duration::ZERO)?;
            }
            None => {
                if let Some(f) = self.ring.take() {
                    kids.Remove(&f.visual)?;
                }
            }
        }
        match (self.out.caret, &self.caret) {
            (Some(r), Some(c)) => c.place(px(r, k))?,
            (Some(r), None) => {
                let c = Caret::new(cx.gfx, cx.st.pal.accent)?;
                kids.InsertAtTop(&c.visual)?;
                c.place(px(r, k))?;
                self.caret = Some(c);
            }
            (None, _) => {
                if let Some(c) = self.caret.take() {
                    kids.Remove(&c.visual)?;
                }
            }
        }
        Ok(())
    }
    /// Scroll no further than it takes to see all of `r`.
    fn show(&mut self, cx: &Cx, w: &What, r: Rect) -> Result<()> {
        let spring = cx.motion.follow().map(|s| Spring::new(s.omega, 1.0));
        // Clear of the edges, where everything fades. At the top the heading above it comes along.
        const EDGE: f32 = 24.0;
        if r.y < 60.0 {
            self.go(cx, w, 0.0, spring)
        } else if r.y - EDGE < self.scroll {
            self.go(cx, w, r.y - EDGE, spring)
        } else if r.bottom() + EDGE > self.scroll + self.area.h {
            self.go(cx, w, r.bottom() + EDGE - self.area.h, spring)
        } else {
            Ok(())
        }
    }
    fn limit(&self) -> f32 {
        (self.total - self.area.h).max(0.0)
    }
    /// Put the mark on the right edge where the scrolling has got to.
    fn mark(&self, k: f32, spring: Option<Spring>) -> Result<()> {
        let h = (self.area.h * self.area.h / self.total.max(1.0)).max(24.0);
        let y = (self.area.h - h) * self.scroll / self.limit().max(1.0);
        self.thumb.SetSize(Vector2 { X: (3.0 * k).round(), Y: h * k })?;
        glide(&self.thumb, ((self.area.w - 4.0) * k).round(), y * k, spring)
    }
    fn go(&mut self, cx: &Cx, w: &What, to: f32, spring: Option<Spring>) -> Result<()> {
        let to = to.clamp(0.0, self.limit());
        if to == self.scroll {
            return Ok(());
        }
        self.scroll = to;
        self.paint(cx, w, false)?;
        glide(&self.scroller, 0.0, -(to * cx.scale).round(), spring)?;
        // Show for a moment where we are.
        self.mark(cx.scale, spring)?;
        let a = cx.gfx.compositor.CreateScalarKeyFrameAnimation()?;
        for (t, v) in [(0.1, 1.0), (0.6, 1.0), (1.0, 0.0)] {
            a.InsertKeyFrame(t, v)?;
        }
        a.SetDuration(smooth_compose::glass::span(Duration::from_millis(900)))?;
        self.thumb.StartAnimation(h!("Opacity"), &a)
    }
    /// Begin where the page before this one had got to.
    fn resume(&mut self, cx: &Cx, w: &What, at: f32) -> Result<()> {
        self.scroll = at.clamp(0.0, self.limit());
        self.paint(cx, w, false)?;
        glide(&self.scroller, 0.0, -(self.scroll * cx.scale).round(), None)?;
        self.mark(cx.scale, None)
    }
}

/// A sprite on screen. A picture has two parts: the outer one glides to its place and grows under
/// the pointer, the picture inside gives way and hops.
struct Live {
    sprite: Sprite,
    pic: Option<(ContainerVisual, Layer)>,
    mark: Option<Box<StartMark>>,
    dot: Option<Frame>,
}

/// The parent still handles pressing and magnification. Its children move
/// independently, so reversing the menu mid-flight never resets their pose.
struct StartMark {
    panes: [Layer; 3],
    open: bool,
    prism: bool,
    height: f32,
}

impl StartMark {
    fn new(cx: &Cx, parent: &SpriteVisual) -> Result<Self> {
        let panes = [cx.gfx.layer()?, cx.gfx.layer()?, cx.gfx.layer()?];
        let children = parent.Children()?;
        for pane in &panes {
            children.InsertAtTop(&pane.visual)?;
        }
        Ok(Self { panes, open: false, height: 0.0, prism: false })
    }

    fn paint(&mut self, cx: &Cx, icon: Rect, size: Vector2) -> Result<()> {
        let changed = self.prism;
        self.prism = cx.st.cfg.look.start_icon == smooth_core::config::StartIcon::Prism;
        for (index, pane) in self.panes.iter().enumerate() {
            pane.paint(icon.w, icon.h, cx.scale * 2.0, |p| {
                let r = p.area();
                if !self.prism {
                    crate::brand::mark_layer(p, r.center(r.w * 0.9, r.h * 0.9), &cx.st.pal, index);
                } else if index == 0 {
                    crate::brand::start(p, r, cx.st, cx.st.cfg.look.start_icon);
                } else {
                    crate::brand::sparkle(p, r, index);
                }
            })?;
            pane.stretch()?;
            pane.visual.SetSize(size)?;
            pane.visual.SetCenterPoint(Vector3 { X: size.X * 0.5, Y: size.Y * 0.5, Z: 0.0 })?;
        }
        self.height = size.Y;
        if changed && !self.prism {
            for pane in &self.panes {
                for (property, value) in [(h!("Scale.X"), 1.), (h!("RotationAngleInDegrees"), 0.), (h!("Offset.X"), 0.), (h!("Offset.Y"), 0.)] {
                    go(&pane.visual, property, None, value, None, Duration::ZERO)?;
                }
            }
        }
        if self.open || self.prism || changed {
            self.arrange(self.open, None, Duration::ZERO)?;
        }
        Ok(())
    }

    fn arrange(&mut self, open: bool, spring: Option<Spring>, stagger: Duration) -> Result<()> {
        if self.prism {
            // Two facets leave the cut in the top tile. Reversing the motion
            // retargets the same visuals without a UI timer or bitmap redraws.
            for (i, pane) in self.panes.iter().enumerate() {
                let delay = if open { stagger * i as u32 } else { Duration::ZERO };
                let (x, y, angle, zoom) = match (i, open) {
                    (0, true) => (0., -0.045, -9., 1.04),
                    (0, false) => (0., 0., 0., 1.),
                    (1, true) => (0.33, -0.34, 90., 1.),
                    (_, true) => (-0.38, 0.12, -135., 1.),
                    (_, false) => (0., -0.2, 0., 0.),
                };
                scale(&pane.visual, None, zoom, spring, delay)?;
                go(&pane.visual, h!("Offset.X"), None, x * self.height, spring, delay)?;
                go(&pane.visual, h!("Offset.Y"), None, y * self.height, spring, delay)?;
                go(&pane.visual, h!("RotationAngleInDegrees"), None, angle, spring, delay)?;
            }
            self.open = open;
            return Ok(());
        }
        // Flatten each diamond just enough to expose two clear gaps while
        // keeping the outer tips inside the original icon at every DPI.
        for (i, pane) in self.panes.iter().enumerate() {
            let order = if open { 2 - i } else { i };
            let delay = stagger * order as u32;
            let y = if open { (1.0 - i as f32) * self.height * 0.217 } else { 0.0 };
            go(&pane.visual, h!("Scale.Y"), None, if open { 0.62 } else { 1.0 }, spring, delay)?;
            if i != 1 {
                go(&pane.visual, h!("Offset.Y"), None, y, spring, delay)?;
            }
        }
        self.open = open;
        Ok(())
    }
}

/// What can happen to a picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Poke {
    Down,
    Up,
    /// So many units high.
    Hop(f32),
    Dip,
}
/// How far a hop goes when something opens, and when it only comes to the front.
pub const LEAP: f32 = 15.0;
pub const STEP: f32 = 6.0;

/// One content of the glass. Another panel is a new page fading in; another list under the
/// same chrome keeps this page and cross-fades only the list.
pub struct Page {
    root: ContainerVisual,
    reveal: Option<SpriteVisual>,
    pub music_host: Option<ContainerVisual>,
    handoff: Option<Layer>,
    pin: Option<(ShapeVisual, Layer)>,
    pub reflection: Option<Rc<crate::music::reflection::Reflection>>,
    above: ContainerVisual,
    chrome: Layer,
    knobs: Knobs,
    size: Rect,
    body: Option<Body>,
    hover: Option<Frame>,
    preview: Option<Frame>,
    ring: Option<Frame>,
    focus: Option<Frame>,
    caret: Option<Caret>,
    wave: Option<(Rect, Color, Wave)>,
    marquee: Option<(Rect, String, Marquee)>,
    sprites: HashMap<String, Live>,
    /// On their way out: from where to take them, and when.
    gone: Vec<(ContainerVisual, Visual, Instant)>,
    /// Follows the pointer, so it is not told where to be.
    pub held: Option<String>,
    pub out: Out,
}

impl Page {
    fn new(cx: &Cx, glass: &Glass) -> Result<Page> {
        let c = &cx.gfx.compositor;
        let (root, above) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        let chrome = cx.gfx.layer()?;
        root.Children()?.InsertAtTop(&chrome.visual)?;
        glass.content.Children()?.InsertAtTop(&root)?;
        glass.above.Children()?.InsertAtTop(&above)?;
        Ok(Page {
            root,
            reveal: None,
            music_host: None,
            handoff: None,
            pin: None,
            reflection: None,
            above,
            chrome,
            knobs: Knobs::default(),
            size: Rect::default(),
            body: None,
            hover: None,
            preview: None,
            ring: None,
            focus: None,
            caret: None,
            wave: None,
            marquee: None,
            sprites: HashMap::new(),
            gone: vec![],
            held: None,
            out: Out::default(),
        })
    }

    fn drop_part(&self, v: &impl Interface) {
        if let Ok(v) = v.cast::<Visual>() {
            let _ = self.root.Children().and_then(|c| c.Remove(&v));
        }
    }

    fn finish_reveal(&mut self, glass: &Glass) -> Result<()> {
        if let Some(slice) = self.reveal.take() {
            if let Some(host) = &self.music_host {
                slice.Children()?.Remove(host)?;
                self.root.Children()?.InsertAtTop(host)?;
            }
            self.drop_part(&slice);
            self.chrome.visual.SetClip(None::<&CompositionClip>)?;
            self.chrome.visual.StopAnimation(h!("Scale"))?;
            let unit = Vector3 { X: 1., Y: 1., Z: 1. };
            self.chrome.visual.SetScale(unit)?;
            for v in [&self.root, &self.above] {
                v.StopAnimation(h!("Scale"))?;
                v.SetScale(unit)?;
                glass.pin(v, self.size.w, self.size.h)?;
            }
        }
        Ok(())
    }

    /// The list that was there fades out under the new one, then goes.
    fn retire(&mut self, cx: &Cx, old: Body) -> Result<()> {
        let out = cx.motion.content_out();
        fade(&old.clip, None, 0.0, out, Duration::ZERO)?;
        self.gone.push((self.root.clone(), old.clip.cast()?, Instant::now() + out));
        Ok(())
    }

    /// `at`: the glass' target in units of the interface. `swap`: another list under the same
    /// chrome, so the list cross-fades and starts at its top, however alike the two lists are.
    fn paint(&mut self, cx: &Cx, glass: &Glass, w: &What, at: Rect, swap: bool) -> Result<()> {
        let k = cx.scale;
        let p = px(at, k);
        if (matches!(w, What::Widget(smooth_core::config::Island::Mod(_))) || !cx.st.mods.spotify() && (*w == What::Music || views::welcome::is_sign_in(w))) && self.music_host.is_none() {
            let host = cx.gfx.compositor.CreateContainerVisual()?;
            self.root.Children()?.InsertAtTop(&host)?;
            self.music_host = Some(host);
        }
        let resized = (p.w, p.h) != (self.size.w, self.size.h);
        if resized {
            self.finish_reveal(glass)?;
        }
        let light = *w == What::Music && !cx.st.mods.spotify() && !cx.motion.reduced && cx.st.look.transparency && cx.st.material() != smooth_core::config::Glass::Solid;
        if !light {
            self.reflection = None;
        } else if resized || self.reflection.is_none() {
            self.reflection = crate::music::reflection::Reflection::new(cx.gfx, &self.root, &self.above, at, k, cx.st.pal.dark, cx.motion).ok();
            if let (Some(light), Some(frame)) = (&self.reflection, cx.st.music_preview.upgrade()) {
                let _ = light.prime(&frame.palette);
            }
        }
        if let Some(frame) = self.handoff.take() {
            self.drop_part(&frame.visual);
            glass.pin(&self.root, p.w, p.h)?;
            glass.pin(&self.above, p.w, p.h)?;
            fade(&self.above, None, 1.0, cx.motion.content_in(), Duration::ZERO)?;
        }
        if resized {
            self.size = p;
            glass.pin(&self.root, p.w, p.h)?;
            glass.pin(&self.above, p.w, p.h)?;
            // These are as large as the page.
            for f in [self.hover.take(), self.preview.take(), self.ring.take(), self.focus.take()].into_iter().flatten() {
                self.drop_part(&f.visual);
            }
        }
        let mut out = Out::default();
        self.chrome.paint(at.w, at.h, k, |p| {
            let mut ui = Ui::new(p, cx.st, cx.ctx);
            ui.pinned = self.pin.is_some();
            ui.compose_switches = !cx.motion.reduced;
            views::draw(&mut ui, w);
            out = ui.out;
        })?;
        self.out = out;
        self.knobs.sync(cx, &self.root, &self.out, None)?;
        if let Some((_, button)) = &self.pin {
            if let Some(spot) = self.out.spots.iter().find(|s| matches!(s.act, crate::state::Act::Close)) {
                let (x, y) = spot.r.center_point();
                button.visual.SetOffset(Vector3 { X: ((x - 16.) * k).round(), Y: ((y - 16.) * k).round(), Z: 0. })?;
            }
        }
        self.parts(cx)?;
        self.sprites(cx)?;
        match self.out.body {
            Some((area, total)) => {
                if swap || self.body.as_ref().is_none_or(|b| b.area != area || b.total != total) {
                    let was = self.body.take();
                    let mut b = Body::new(cx, &self.root, area, total)?;
                    if swap {
                        b.scroll = 0.0;
                        fade(&b.clip, Some(0.0), 1.0, cx.motion.content_in(), cx.motion.content_out().mul_f32(0.25))?;
                        if !cx.motion.reduced && cx.motion.style == smooth_motion::Style::Springy {
                            go(&b.scroller, h!("Offset.Y"), Some(5. * k), 0., cx.motion.follow(), Duration::ZERO)?;
                        }
                        if let Some(old) = was {
                            self.retire(cx, old)?;
                        }
                    } else if let Some(old) = was {
                        self.drop_part(&old.clip);
                        b.scroll = old.scroll.clamp(0.0, b.limit());
                        glide(&b.scroller, 0.0, -(b.scroll * k).round(), None)?;
                    }
                    // It must be in its place before it is seen for the first time.
                    b.mark(k, None)?;
                    self.body = Some(b);
                }
                self.body.as_mut().unwrap().paint(cx, w, true)?;
                if let (What::Settings(page), Some((target, r))) = (w, cx.st.setting) {
                    if *page == target && swap {
                        self.body.as_mut().unwrap().show(cx, w, r)?;
                    }
                }
            }
            None => {
                if let Some(b) = self.body.take() {
                    if swap {
                        self.retire(cx, b)?;
                    } else {
                        self.drop_part(&b.clip);
                    }
                }
            }
        }
        if swap {
            // Places have new numbers: no frame may stay on the place it had.
            self.hover(cx, None)?;
            self.focus(cx, w, None)?;
        }
        Ok(())
    }

    fn parts(&mut self, cx: &Cx) -> Result<()> {
        let (k, pal, kids) = (cx.scale, &cx.st.pal, self.root.Children()?);
        let area = (self.size.w, self.size.h);
        match self.out.ring {
            Some((r, q)) => {
                if self.ring.is_none() {
                    let f = Frame::new(cx.gfx, area, (2.0 * k).round(), pal.accent)?;
                    kids.InsertAtTop(&f.visual)?;
                    self.ring = Some(f);
                }
                self.ring.as_ref().unwrap().go(px(r, k), q * k, cx.motion.follow(), Duration::ZERO)?;
            }
            None => {
                if let Some(f) = self.ring.take() {
                    self.drop_part(&f.visual);
                }
            }
        }
        match self.out.wave {
            Some((r, c)) => {
                let r = px(r, k);
                match &mut self.wave {
                    Some((at, col, w)) if *at == r => {
                        if *col != c {
                            *col = c;
                            w.color(cx.gfx, c)?;
                        }
                    }
                    _ => {
                        if let Some(w) = self.wave.take() {
                            self.drop_part(&w.2.visual);
                        }
                        let w = Wave::new(cx.gfx, r, c)?;
                        kids.InsertAtTop(&w.visual)?;
                        self.wave = Some((r, c, w));
                    }
                }
            }
            None => {
                if let Some(w) = self.wave.take() {
                    self.drop_part(&w.2.visual);
                }
            }
        }
        match self.out.marquee.clone() {
            Some((r, t, s)) => {
                let r = px(r, k);
                if self.marquee.as_ref().is_none_or(|m| m.0 != r || m.1 != t) {
                    if let Some(m) = self.marquee.take() {
                        self.drop_part(&m.2.visual);
                    }
                    let m = Marquee::new(cx.gfx, r, k, &t, s)?;
                    kids.InsertAtTop(&m.visual)?;
                    self.marquee = Some((r, t, m));
                }
            }
            None => {
                if let Some(m) = self.marquee.take() {
                    self.drop_part(&m.2.visual);
                }
            }
        }
        match self.out.caret {
            Some(r) => {
                if self.caret.is_none() {
                    let c = Caret::new(cx.gfx, pal.accent)?;
                    kids.InsertAtTop(&c.visual)?;
                    self.caret = Some(c);
                }
                self.caret.as_ref().unwrap().place(px(r, k))?;
            }
            None => {
                if let Some(c) = self.caret.take() {
                    self.drop_part(&c.visual);
                }
            }
        }
        Ok(())
    }

    /// Match the sprites on screen with the ones the view declared: move, change, add, remove.
    fn sprites(&mut self, cx: &Cx) -> Result<()> {
        let k = cx.scale;
        let kids = self.above.Children()?;
        let list = std::mem::take(&mut self.out.sprites);
        let first = self.sprites.is_empty();
        let mut old = std::mem::take(&mut self.sprites);
        for s in &list {
            let r = px(s.r, k);
            let was = old.remove(&s.key);
            let fresh = was.is_none();
            let mut live = was.unwrap_or(Live { sprite: s.clone(), pic: None, mark: None, dot: None });
            let q = r.h / 2.0;
            match &s.draw {
                Drawn::Dot(col) => {
                    if live.dot.is_none() {
                        let f = Frame::new(cx.gfx, (self.size.w * 4.0, self.size.h * 2.0), 0.0, *col)?;
                        kids.InsertAtBottom(&f.visual)?;
                        live.dot = Some(f);
                    }
                    let d = live.dot.as_ref().unwrap();
                    if live.sprite.draw != s.draw {
                        d.color(cx.gfx, *col)?;
                    }
                    d.go(r, q, cx.motion.follow(), cx.motion.content_in())?;
                }
                _ => {
                    let changed = live.sprite.draw != s.draw || live.sprite.r.w != s.r.w;
                    if live.pic.is_none() {
                        let (holder, l) = (cx.gfx.compositor.CreateContainerVisual()?, cx.gfx.layer()?);
                        if matches!(s.draw, Drawn::Mark(_)) {
                            live.mark = Some(Box::new(StartMark::new(cx, &l.visual)?));
                        }
                        holder.Children()?.InsertAtTop(&l.visual)?;
                        kids.InsertAtTop(&holder)?;
                        live.pic = Some((holder, l));
                    }
                    let (holder, l) = live.pic.as_ref().unwrap();
                    let stale = live.mark.as_ref().map_or_else(|| l.stale(), |m| m.panes[0].stale());
                    if fresh || changed || stale {
                        let size = Vector2 { X: r.w, Y: r.h };
                        if let Some(mark) = &mut live.mark {
                            mark.paint(cx, s.r, size)?;
                        } else {
                            // Twice the pixels where the picture may grow.
                            let more = if s.magnify { 2.0 } else { 1.0 };
                            l.paint(s.r.w, s.r.h, k * more, |p| {
                                let a = p.area();
                                draw_sprite(p, cx.st, &s.draw, a)
                            })?;
                            l.stretch()?;
                        }
                        l.visual.SetSize(size)?;
                        holder.SetSize(size)?;
                    }
                    if fresh {
                        // The mark presses towards its centre, apps towards the screen edge.
                        let ground = if matches!(s.draw, Drawn::Mark(_)) { r.h / 2.0 } else { self.ground(cx, r.h) };
                        l.visual.SetCenterPoint(Vector3 { X: r.w / 2.0, Y: ground, Z: 0.0 })?;
                    }
                    if fresh && s.magnify {
                        holder.SetCenterPoint(Vector3 { X: r.w / 2.0, Y: self.ground(cx, r.h), Z: 0.0 })?;
                        if cx.st.bar_on(cx.ctx.monitor).magnify && !cx.motion.reduced {
                            cx.lens.attach(&holder.cast()?, REACH * k, GROWTH)?;
                        }
                    }
                    if self.held.as_deref() != Some(&s.key) {
                        glide(holder, r.x, r.y, cx.motion.follow().filter(|_| !fresh))?;
                    }
                    if fresh && !first {
                        fade(holder, Some(0.0), 1.0, cx.motion.content_in(), Duration::ZERO)?;
                        scale(&l.visual, Some(0.68), 1.0, cx.motion.bounce(), Duration::ZERO)?;
                    }
                }
            }
            live.sprite = s.clone();
            self.sprites.insert(s.key.clone(), live);
        }
        let out = cx.motion.popover();
        for (_, l) in old {
            let v: Visual = match (&l.pic, &l.dot) {
                (Some((holder, l)), _) => {
                    zoom(&l.visual, None, 0.72, out)?;
                    holder.cast()?
                }
                (_, Some(d)) => d.visual.cast()?,
                _ => continue,
            };
            fade(&v, None, 0.0, out, Duration::ZERO)?;
            self.gone.push((self.above.clone(), v, Instant::now() + out));
        }
        self.out.sprites = list;
        Ok(())
    }
    /// Put a held sprite under the pointer.
    pub fn carry(&self, key: &str, x: f32, k: f32) -> Result<()> {
        if let Some((l, s)) = self.sprites.get(key).and_then(|l| Some((l.pic.as_ref()?, &l.sprite))) {
            glide(&l.0, ((x - s.r.w / 2.0) * k).round(), (s.r.y * k).round(), None)?;
        }
        Ok(())
    }

    /// The side of a picture that is towards the edge of the screen.
    fn ground(&self, cx: &Cx, h: f32) -> f32 {
        if cx.st.bar_on(cx.ctx.monitor).edge == Edge::Bottom {
            h
        } else {
            0.0
        }
    }
    /// Let a picture feel what happened to it.
    pub fn poke(&self, cx: &Cx, key: &str, p: Poke) -> Result<()> {
        let Some((_, l)) = self.sprites.get(key).and_then(|l| l.pic.as_ref()) else { return Ok(()) };
        let up = if cx.st.bar_on(cx.ctx.monitor).edge == Edge::Bottom { cx.scale } else { -cx.scale };
        let v: Visual = l.visual.cast()?;
        match p {
            _ if cx.motion.reduced => Ok(()),
            Poke::Down => scale(&v, None, 0.90, cx.motion.feedback(), Duration::ZERO),
            Poke::Up => scale(&v, None, 1.0, cx.motion.bounce(), Duration::ZERO),
            Poke::Hop(_) if cx.motion.hop().is_zero() => scale(&v, None, 1.0, cx.motion.bounce(), Duration::ZERO),
            // A smaller hop takes less time.
            Poke::Hop(high) => play::hop(&v, high * up, cx.motion.hop().mul_f32((high / LEAP).sqrt().min(1.0))),
            Poke::Dip => play::dip(&v, 7.0 * up, cx.motion.bounce()),
        }
    }
    /// The pictures come out one after another, starting at the pointer. `x` is where that is on the page.
    pub fn emerge(&self, cx: &Cx, x: f32, after: Duration) -> Result<()> {
        let down = if cx.st.bar_on(cx.ctx.monitor).edge == Edge::Bottom { 30.0 } else { -30.0 } * cx.scale;
        for l in self.sprites.values().filter(|l| l.sprite.magnify) {
            let Some((_, p)) = &l.pic else { continue };
            let far = (l.sprite.r.cx() - x).abs();
            let after = after + cx.motion.wave(far * 2.2);
            let on = cx.motion.emerge((1.0 - far / 400.0).max(0.0));
            go(&p.visual, h!("Offset.Y"), on.map(|_| down), 0.0, on, after)?;
            scale(&p.visual, on.map(|_| 0.66), 1.0, on, after)?;
        }
        Ok(())
    }
    #[cfg(test)]
    pub fn start_spread(&self) -> Option<bool> {
        self.sprites.values().find_map(|s| s.mark.as_ref().map(|m| m.open))
    }

    pub fn spread_start(&mut self, motion: Motion, open: bool) -> Result<()> {
        if let Some(mark) = self.sprites.values_mut().find_map(|s| s.mark.as_mut()) {
            if mark.open != open {
                let spring = if open { motion.panel() } else { motion.retreat() };
                mark.arrange(open, spring, motion.content_in().mul_f32(0.16))?;
            }
        }
        Ok(())
    }

    /// A place gives way under the finger and lights up from there; `None` when it is let go.
    pub fn press(&mut self, cx: &Cx, p: Place, at: Option<(f32, f32)>) -> Result<()> {
        let k = cx.scale;
        let frame = match p {
            Place::Chrome(_) => self.hover.as_ref(),
            Place::Body(_) => self.body.as_ref().map(|b| &b.hover),
        };
        if let Some(f) = frame {
            let (by, on) = if at.is_some() { (1.5 * k, cx.motion.feedback()) } else { (0.0, cx.motion.bounce()) };
            f.squeeze(by, on)?;
        }
        let time = cx.motion.bloom();
        let Some(((x, y), (r, q))) = at.zip(self.spot(p).and_then(|s| Some((s.r, s.glow?)))).filter(|_| !time.is_zero()) else { return Ok(()) };
        let c = cx.st.pal.glow;
        let light = c.mix(cx.st.pal.accent, 0.18).alpha((c.a * 2.7).min(0.36));
        // Above what is painted, below what moves.
        let (host, above, x, y): (_, Visual, _, _) = match (p, &self.body) {
            (Place::Body(_), Some(b)) => (b.scroller.clone(), b.hover.visual.cast()?, x - b.area.x, y - b.area.y + b.scroll),
            _ => (self.root.clone(), self.chrome.visual.cast()?, x, y),
        };
        let v = play::bloom(cx.gfx, px(r, k), q * k, (x * k, y * k), light, time)?;
        host.Children()?.InsertAbove(&v, &above)?;
        self.gone.push((host, v.cast()?, Instant::now() + time));
        Ok(())
    }

    pub fn levels(&self, v: &[f32; 5], time: Duration) {
        if let Some(w) = &self.wave {
            let _ = w.2.set(v, time);
        }
    }
    pub fn has_wave(&self) -> bool {
        self.wave.is_some()
    }

    /// What is at a point of the page. Later spots lie on top of earlier ones.
    pub fn hit(&self, x: f32, y: f32) -> Option<Place> {
        if let Some(b) = self.body.as_ref().filter(|b| b.area.contains(x, y)) {
            let (bx, by) = (x - b.area.x, y - b.area.y + b.scroll);
            return b.out.spots.iter().rposition(|s| s.r.contains(bx, by)).map(Place::Body);
        }
        self.out.spots.iter().rposition(|s| s.r.contains(x, y)).map(Place::Chrome)
    }
    pub fn spot(&self, p: Place) -> Option<&Spot> {
        match p {
            Place::Chrome(i) => self.out.spots.get(i),
            Place::Body(i) => self.body.as_ref()?.out.spots.get(i),
        }
    }
    /// Where a spot is on the page, scrolling included.
    pub fn place(&self, p: Place) -> Option<Rect> {
        let r = self.spot(p)?.r;
        Some(match (p, &self.body) {
            (Place::Body(_), Some(b)) => r.offset(b.area.x, b.area.y - b.scroll),
            _ => r,
        })
    }
    /// Whether something in the scrolled part can be seen.
    pub fn in_view(&self, r: Rect) -> bool {
        self.body.as_ref().is_none_or(|b| r.bottom() > b.area.y + 2.0 && r.y < b.area.bottom() - 2.0)
    }
    /// All places in reading order: what is above the scrolled part, the part itself, the rest.
    pub fn order(&self) -> Vec<Place> {
        let chrome = (0..self.out.spots.len()).map(Place::Chrome);
        let Some(b) = &self.body else { return chrome.collect() };
        let (top, bottom): (Vec<_>, Vec<_>) = chrome.partition(|p| matches!(p, Place::Chrome(i) if self.out.spots[*i].r.y < b.area.y));
        top.into_iter().chain((0..b.out.spots.len()).map(Place::Body)).chain(bottom).collect()
    }
    /// The place of a field's text on the page and the size of its letters.
    pub fn edit(&self, f: Field) -> Option<(Rect, f32)> {
        let find = |o: &Out| o.edits.iter().find(|e| e.0 == f).map(|e| (e.1, e.2));
        find(&self.out).or_else(|| {
            let b = self.body.as_ref()?;
            find(&b.out).map(|(r, s)| (r.offset(b.area.x, b.area.y - b.scroll), s))
        })
    }
    /// The caret on the page, for input methods.
    pub fn caret(&self) -> Option<Rect> {
        self.out.caret.or_else(|| {
            let b = self.body.as_ref()?;
            b.out.caret.map(|r| r.offset(b.area.x, b.area.y - b.scroll))
        })
    }

    // Keep the preview outline in the fixed part of the window. Moving it
    // requires no new bitmap, even during scrolling or key navigation.
    fn preview(&mut self, cx: &Cx, p: Option<Place>) -> Result<()> {
        let k = cx.scale;
        let duration = cx.motion.content_in().mul_f32(0.6);
        if let Some(r) = p.and_then(|p| self.out.preview_rect(self.spot(p)?)) {
            if self.preview.is_none() {
                let f = Frame::new(cx.gfx, (self.size.w, self.size.h), (2. * k).round(), cx.st.pal.accent)?;
                self.root.Children()?.InsertAbove(&f.visual, &self.chrome.visual)?;
                self.preview = Some(f);
            }
            self.preview.as_ref().unwrap().go(px(r, k), 10. * k, cx.motion.follow(), duration)?;
        } else if let Some(f) = &self.preview {
            f.hide(duration)?;
        }
        Ok(())
    }

    pub fn hover(&mut self, cx: &Cx, p: Option<Place>) -> Result<()> {
        self.preview(cx, p)?;
        let k = cx.scale;
        let glow = p.and_then(|p| self.spot(p).and_then(|s| Some((p, s.r, s.glow?))));
        let (time, spring) = (cx.motion.content_in().mul_f32(0.6), cx.motion.feedback());
        // Within a list the highlight slides, across the page it does not.
        let near = |f: &Frame, r: Rect| spring.filter(|_| f.at().is_some_and(|a| adjacent(a, r)));
        if let Some((Place::Chrome(_), r, q)) = glow {
            if self.hover.is_none() {
                let f = Frame::new(cx.gfx, (self.size.w, self.size.h), 0.0, cx.st.pal.glow)?;
                self.root.Children()?.InsertAbove(&f.visual, &self.chrome.visual)?;
                self.hover = Some(f);
            }
            let f = self.hover.as_ref().unwrap();
            let r = px(r, k);
            f.go(r, q * k, near(f, r), time)?;
        } else if let Some(f) = &self.hover {
            f.hide(time)?;
        }
        if let Some(b) = &self.body {
            if let Some((Place::Body(_), r, q)) = glow {
                let r = px(r, k);
                b.hover.go(r, q * k, near(&b.hover, r), time)?;
            } else {
                b.hover.hide(time)?;
            }
        }
        Ok(())
    }

    /// The frame that shows where the keyboard is.
    pub fn focus(&mut self, cx: &Cx, w: &What, p: Option<Place>) -> Result<()> {
        self.preview(cx, p)?;
        if let Some(f) = &self.focus {
            f.hide(Duration::ZERO)?;
        }
        if let Some(f) = self.body.as_ref().and_then(|b| b.focus.as_ref()) {
            f.hide(Duration::ZERO)?;
        }
        let Some((p, r, q)) = p.and_then(|p| self.spot(p).map(|s| (p, s.r, s.glow.unwrap_or(10.0)))) else { return Ok(()) };
        let k = cx.scale;
        // App icons already show state with a dot. Keep keyboard focus soft
        // and place it behind the icon rather than outlining the whole slot.
        let apps = matches!(w, What::Island(smooth_core::config::Island::Apps));
        let make = |w: f32, h: f32| {
            let (line, color) = if apps { (0.0, cx.st.pal.accent.alpha(0.24)) } else { ((2.0 * k).round(), cx.st.pal.text) };
            Frame::new(cx.gfx, (w, h), line, color)
        };
        match p {
            Place::Chrome(_) => {
                if self.focus.is_none() {
                    let f = make(self.size.w, self.size.h)?;
                    if apps {
                        self.root.Children()?.InsertAbove(&f.visual, &self.chrome.visual)?;
                    } else {
                        self.root.Children()?.InsertAtTop(&f.visual)?;
                    }
                    self.focus = Some(f);
                }
                self.focus.as_ref().unwrap().go(px(r, k), q * k, None, Duration::ZERO)
            }
            Place::Body(_) => {
                let Some(b) = &mut self.body else { return Ok(()) };
                if b.focus.is_none() {
                    let f = make(b.area.w * k, b.total * k)?;
                    b.scroller.Children()?.InsertAtTop(&f.visual)?;
                    b.focus = Some(f);
                }
                b.focus.as_ref().unwrap().go(px(r, k), q * k, None, Duration::ZERO)?;
                b.show(cx, w, r)
            }
        }
    }

    /// Bring what is selected in the scrolled part into view.
    pub fn reveal(&mut self, cx: &Cx, w: &What) -> Result<()> {
        match self.body.as_mut().and_then(|b| Some((b.out.ring?.0, b))) {
            Some((r, b)) => b.show(cx, w, r),
            None => Ok(()),
        }
    }
    /// Returns whether there was anything to scroll. The pointer may be anywhere on the page.
    pub fn scroll_position(&self) -> f32 {
        self.body.as_ref().map_or(0., |b| b.scroll)
    }
    pub fn scroll(&mut self, cx: &Cx, w: &What, by: f32) -> Result<bool> {
        let spring = cx.motion.follow().map(|s| Spring::new(s.omega, 1.0));
        match self.body.as_mut().filter(|b| b.limit() > 0.0) {
            Some(b) => b.go(cx, w, b.scroll + by, spring).map(|_| true),
            None => Ok(false),
        }
    }

    fn leave(&self, time: Duration) -> Result<()> {
        fade(&self.root, None, 0.0, time, Duration::ZERO)?;
        fade(&self.above, None, 0.0, time, Duration::ZERO)
    }
    fn remove(&self, glass: &Glass) {
        let _ = glass.content.Children().and_then(|c| c.Remove(&self.root));
        let _ = glass.above.Children().and_then(|c| c.Remove(&self.above));
        if let Some((rim, _)) = &self.pin {
            let _ = glass.above.Children().and_then(|c| c.Remove(rim));
        }
    }
    fn add_pin(&mut self, cx: &Cx, glass: &Glass, time: Duration) -> Result<()> {
        let button = cx.gfx.layer()?;
        let pal = cx.st.pal;
        button.paint(32., 32., cx.scale, |p| {
            let r = p.area().inset(2., 2.);
            p.fill(r, 14., pal.accent.alpha(if pal.dark { 0.21 } else { 0.14 }));
            p.stroke(r, 14., 1., pal.accent.alpha(0.42));
            p.icon(crate::ui::g::CLOSE, r, 13., pal.text);
        })?;
        if !time.is_zero() {
            let center = 16. * cx.scale;
            button.visual.SetCenterPoint(Vector3 { X: center, Y: center, Z: 0. })?;
            fade(&button.visual, Some(0.), 1., time.mul_f32(0.65), time / 8)?;
            zoom(&button.visual, Some(0.78), 1., time.mul_f32(0.85))?;
        }
        self.root.Children()?.InsertAtTop(&button.visual)?;
        let light = if cx.st.flat() {
            let empty = cx.gfx.compositor.CreateShapeVisual()?;
            glass.above.Children()?.InsertAtTop(&empty)?;
            empty
        } else {
            glass.pin_light(pal.accent, cx.scale, time)?
        };
        self.pin = Some((light, button));
        Ok(())
    }
    fn tick(&mut self, now: Instant) -> Option<Instant> {
        // Touching the compositor without need would wake this thread again, forever.
        self.gone.retain(|(host, v, t)| {
            if now >= *t {
                let _ = host.Children().and_then(|c| c.Remove(v));
            }
            now < *t
        });
        self.gone.iter().map(|g| g.2).min()
    }
}

pub struct Surface {
    pub what: What,
    key: views::Key,
    /// The list under the chrome changed since anyone asked: places have new numbers.
    pub swapped: bool,
    pub glass: Glass,
    pub page: Page,
    old: Vec<(Page, Instant)>,
    /// Where it is or is heading, in units of the interface.
    pub rect: Rect,
}

impl Surface {
    fn decorate(glass: &Glass, cx: &Cx, style: &GlassStyle, what: &What) -> Result<()> {
        glass.set_motion(cx.motion, cx.scale);
        if let What::Island(i) = what {
            let bar = cx.st.bar_on(cx.ctx.monitor);
            glass.decorate(style, &cx.st.pal, cx.st.bar_background(cx.ctx.monitor, *i), bar.shows(smooth_core::config::BarPart::Shadow))
        } else {
            glass.style(style, &cx.st.pal)
        }
    }

    /// The compositor and the page get the same frame for one refresh before
    /// WebView2 is parked. The player retains the bitmap for the next reveal.
    pub fn stage_music(&mut self, gfx: &Rc<Gfx>, scale: f32, image: &smooth_compose::Bitmap) -> Result<()> {
        let body = px(views::music::body(self.rect), scale);
        let origin = px(self.rect, scale);
        let layer = gfx.layer()?;
        layer.paint(body.w, body.h, 1.0, |p| p.image(image, p.area(), views::music::RADIUS * scale, 1.0))?;
        layer.visual.SetOffset(Vector3 { X: body.x - origin.x, Y: body.y - origin.y, Z: 0.0 })?;
        self.page.root.Children()?.InsertAtTop(&layer.visual)?;
        self.page.handoff = Some(layer);
        Ok(())
    }

    pub fn slide_music(&mut self, scale: f32, timing: smooth_motion::Tween, height: f32) -> Result<()> {
        let mut r = self.rect;
        if self.glass.anchor().1 > 0.5 {
            r.y = r.bottom() - height;
        }
        r.h = height;
        if self.glass.settled(Instant::now()) {
            self.page.finish_reveal(&self.glass)?;
            self.glass.slide_page(&self.page.root)?;
            self.glass.slide_page(&self.page.above)?;
        }
        dissolve(&self.page.above, false, timing.duration)?;
        self.glass.slide_height(px(r, scale).h, timing)?;
        self.rect = r;
        Ok(())
    }

    /// `anchor`: the point that stays while the glass grows.
    pub fn new(cx: &Cx, style: &GlassStyle, overlay: (f32, f32), what: &What, r: Rect, anchor: (f32, f32)) -> Result<Surface> {
        let glass = Glass::new(cx.gfx, overlay)?;
        if matches!(what, What::Menu(_)) {
            glass.over()?;
        }
        Self::decorate(&glass, cx, style, what)?;
        glass.set_anchor(anchor.0, anchor.1)?;
        let mut s = Surface { what: what.clone(), key: views::key(cx.st, cx.ctx.monitor, what), swapped: false, page: Page::new(cx, &glass)?, glass, old: vec![], rect: r };
        s.glass.move_to(s.shape(cx, r), None)?;
        s.page.paint(cx, &s.glass, what, r, false)?;
        Ok(s)
    }
    pub fn shape(&self, cx: &Cx, r: Rect) -> Shape {
        Shape { rect: px(r, cx.scale), radius: views::radius(&self.what, r.h) * cx.scale }
    }
    pub fn detach(&mut self, cx: &Cx, r: Rect) -> Result<()> {
        self.page.finish_reveal(&self.glass)?;
        self.page.hover(cx, None)?;
        self.page.add_pin(cx, &self.glass, cx.motion.bloom())?;
        self.page.paint(cx, &self.glass, &self.what, r, false)?;
        self.rect = r;
        self.glass.separate();
        self.glass.morph(self.shape(cx, r), cx.motion.unfold())
    }
    /// A fast reopen can reuse a departing widget as an ordinary popover.
    pub fn clear_pin(&mut self, cx: &Cx) -> Result<()> {
        if let Some((light, button)) = self.page.pin.take() {
            self.glass.above.Children()?.Remove(&light)?;
            self.page.root.Children()?.Remove(&button.visual)?;
            self.page.paint(cx, &self.glass, &self.what, self.rect, false)?;
        }
        Ok(())
    }
    /// Show `what` at `r`. Paints only when `dirty` touches what is shown.
    pub fn update(&mut self, cx: &Cx, what: &What, r: Rect, dirty: u32, spring: Option<Spring>, defer_motion: bool) -> Result<()> {
        if matches!(what, What::Island(i) if *i != smooth_core::config::Island::Pill) && self.what == *what && self.rect == r && dirty & views::topics(what) == 0 {
            return if defer_motion { Ok(()) } else { self.glass.move_to(self.shape(cx, r), spring) };
        }
        let key = views::key(cx.st, cx.ctx.monitor, what);
        let mut change = views::change(&self.key, &key);
        let other = self.what != *what;
        let welcome = self.what == What::Welcome(SetupStep::Splash) && *what == What::Welcome(SetupStep::Intro) && !cx.motion.reduced;
        let opening = spring.is_some()
            && (other || self.rect.h < r.h)
            && match what {
                What::Music => true,
                What::Widget(smooth_core::config::Island::Mod(n)) => cx.st.mods.get(*n).is_some_and(|m| m.preload() && m.web_panel()),
                _ => false,
            };
        let narrowing = self.what == What::Music && *what == What::Island(smooth_core::config::Island::Pill) && spring.is_some() && self.rect.h == r.h;
        if change == views::Change::InPlace && other && !views::flows(&self.what, what) {
            change = views::Change::Page;
        }
        self.what = what.clone();
        let sized = (px(r, cx.scale).w, px(r, cx.scale).h) != (self.page.size.w, self.page.size.h);
        if change == views::Change::Content {
            // The chrome is painted again where it stands; only the list cross-fades.
            self.key = key;
            self.swapped = true;
            self.page.paint(cx, &self.glass, what, r, true)?;
        } else if change == views::Change::Page {
            self.key = key;
            let ring = self.page.ring.as_ref().and_then(|f| f.at());
            let mut next = Page::new(cx, &self.glass)?;
            // The selection frame crosses over from the old page.
            if let Some(at) = ring {
                let f = Frame::new(cx.gfx, (px(r, cx.scale).w, px(r, cx.scale).h), (2.0 * cx.scale).round(), cx.st.pal.accent)?;
                f.go(at, 12.0 * cx.scale, None, Duration::ZERO)?;
                next.root.Children()?.InsertAtTop(&f.visual)?;
                next.size = px(r, cx.scale);
                self.glass.pin(&next.root, next.size.w, next.size.h)?;
                self.glass.pin(&next.above, next.size.w, next.size.h)?;
                next.ring = Some(f);
            }
            next.paint(cx, &self.glass, what, r, false)?;
            let into = if welcome { cx.motion.intro().duration.mul_f32(0.74) } else { cx.motion.content_in() };
            let crossfade = welcome || self.page.handoff.is_some() && !into.is_zero();
            let out = if crossfade { into } else { cx.motion.content_out() };
            if crossfade {
                dissolve(&self.page.root, false, into)?;
                dissolve(&next.root, true, into)?;
                dissolve(&next.above, true, into)?;
            } else if opening {
                for v in [&next.root, &next.above] {
                    fade(v, Some(0.0), 1.0, out, Duration::ZERO)?;
                }
            } else if !into.is_zero() {
                let (ax, ay) = self.glass.anchor();
                for v in [&next.root, &next.above] {
                    fade(v, Some(0.0), 1.0, into, out.mul_f32(0.30))?;
                    if !self.glass.refractive() {
                        v.SetCenterPoint(Vector3 { X: next.size.w * ax, Y: next.size.h * ay, Z: 0.0 })?;
                        zoom(v, Some(0.976), 1.0, cx.motion.unfold().duration)?;
                    }
                }
            }
            let was = std::mem::replace(&mut self.page, next);
            if !crossfade {
                was.leave(out)?;
            }
            self.old.push((was, Instant::now() + out));
        } else if sized || other || dirty & views::topics(what) != 0 {
            self.page.paint(cx, &self.glass, what, r, false)?;
        }
        self.rect = r;
        let target = self.shape(cx, r);
        let travel = || self.glass.shape(Instant::now()).travel_to(target, cx.scale);
        if opening {
            self.page.finish_reveal(&self.glass)?;
            self.glass.reveal_page(&self.page.root)?;
            self.glass.reveal_page(&self.page.above)?;
            let (body, radius) = if *what == What::Music { (views::music::body(r), views::music::RADIUS) } else { (views::extensions::body(r), views::extensions::WEB_RADIUS) };
            let body = px(body, cx.scale);
            let origin = px(r, cx.scale);
            let area = body.offset(-origin.x, -origin.y);
            let slice = self.glass.reveal_body(&self.page.root, &self.page.chrome.visual, area, radius * cx.scale)?;
            if let Some(host) = &self.page.music_host {
                self.page.root.Children()?.Remove(host)?;
                slice.Children()?.InsertAtTop(host)?;
            }
            self.page.reveal = Some(slice);
            if !other {
                fade(&self.page.above, None, 1.0, cx.motion.content_in(), Duration::ZERO)?;
            }
        }
        if defer_motion {
            return Ok(());
        }
        if opening {
            let timing = cx.motion.music_open();
            return self.glass.morph(target, if self.glass.refractive() { timing.for_distance(travel(), 584.) } else { timing });
        }
        if narrowing {
            let timing = cx.motion.music_narrow();
            return self.glass.morph(target, if self.glass.refractive() { timing.for_distance(travel(), 600.) } else { timing });
        }
        if spring.is_some() && self.glass.refractive() && (other || sized) {
            let timing = if matches!(what, What::Island(_)) { cx.motion.fold() } else { cx.motion.unfold() };
            return self.glass.morph(target, timing.for_distance(travel(), 400.));
        }
        self.glass.move_to(target, spring)
    }
    /// Colours or sizes changed: start over, without a transition.
    pub fn redo(&mut self, cx: &Cx, style: &GlassStyle) -> Result<()> {
        Self::decorate(&self.glass, cx, style, &self.what)?;
        for (p, _) in self.old.drain(..) {
            p.remove(&self.glass);
        }
        let mut next = Page::new(cx, &self.glass)?;
        if self.page.pin.is_some() {
            next.add_pin(cx, &self.glass, Duration::ZERO)?;
        }
        next.paint(cx, &self.glass, &self.what, self.rect, false)?;
        if let (Some(b), Some(old)) = (&mut next.body, &self.page.body) {
            b.resume(cx, &self.what, old.scroll)?;
        }
        std::mem::replace(&mut self.page, next).remove(&self.glass);
        Ok(())
    }
    /// A point of the overlay as a point of the page, if it is on this glass.
    pub fn local(&self, x: f32, y: f32) -> Option<(f32, f32)> {
        self.rect.contains(x, y).then_some((x - self.rect.x, y - self.rect.y))
    }
    pub fn tick(&mut self, now: Instant) -> Option<Instant> {
        let glass = &self.glass;
        self.old.retain(|(p, t)| {
            if now >= *t {
                p.remove(glass);
            }
            now < *t
        });
        let a = self.glass.tick(now).ok().flatten();
        let b = self.page.tick(now);
        let reveal = if self.page.reveal.is_some() {
            let end = glass.settles_at();
            if now < end {
                Some(end)
            } else {
                // A reversed reveal can settle on the folded pill instead.
                if glass.shape(now).rect.h == self.page.size.h {
                    let _ = self.page.finish_reveal(glass);
                }
                None
            }
        } else {
            None
        };
        self.old.iter().map(|o| o.1).chain(a).chain(b).chain(reveal).min()
    }
}
