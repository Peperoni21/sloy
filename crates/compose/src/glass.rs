//! A piece of glass: backdrop, tint, rim, shadow and content that all follow one shape.
//!
//! The clip and its contents share five properties. The compositor drives ordinary glass.
//! For a refractive lens, the shader and the property set use the same timed sample.
use crate::effect::Effect;
use crate::gfx::Gfx;
use crate::liquid::{Pane, Pulse, Scene};
use smooth_motion::{Animated, GlassInertia, Motion, Pressure, Spring, Tween};
use smooth_shapes::color::{Color, Palette};
use smooth_shapes::{rect, Rect};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Foundation::{IReference, PropertyValue, TimeSpan};
use windows::Graphics::Effects::IGraphicsEffectSource;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

pub fn ui_color(c: Color) -> windows::UI::Color {
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    windows::UI::Color { A: q(c.a), R: q(c.r), G: q(c.g), B: q(c.b) }
}
pub fn single(v: f32) -> Result<IReference<f32>> {
    PropertyValue::CreateSingle(v)?.cast()
}
pub fn span(d: Duration) -> TimeSpan {
    TimeSpan { Duration: (d.as_nanos() / 100) as i64 }
}

/// How the glass is made; shared by all pieces on one screen.
#[derive(Clone)]
pub enum Backdrop {
    /// What is behind the window, blurred live by the compositor.
    Live,
    /// The wallpaper, blurred once. Placed at the origin of the overlay.
    Wallpaper(CompositionBrush),
    Solid,
    /// Opaque fill only. Avoid even allocating the shadow texture.
    Flat,
}

pub struct GlassStyle {
    pub backdrop: Backdrop,
    pub shadow: Option<CompositionNineGridBrush>,
    pub shadow_reach: f32,
}

impl GlassStyle {
    pub fn new(gfx: &Rc<Gfx>, backdrop: Backdrop, scale: f32, strength: f32) -> Result<GlassStyle> {
        if matches!(backdrop, Backdrop::Flat) {
            return Ok(Self { backdrop, shadow: None, shadow_reach: 0. });
        }
        let (reach, corner) = ((38.0 * scale).round(), (24.0 * scale).round());
        let inset = reach + corner;
        let n = (inset * 2.0) as u32 + 2;
        let px = shadow_pixels(n, reach, corner, strength);
        let layer = gfx.layer()?;
        layer.paint(n as f32, n as f32, 1.0, |p| p.raw(n, n, &px))?;
        layer.stretch()?;
        let nine = gfx.compositor.CreateNineGridBrush()?;
        nine.SetInsets(inset)?;
        nine.SetSource(layer.brush())?;
        Ok(GlassStyle { backdrop, shadow: Some(nine), shadow_reach: reach })
    }
}

fn shadow_pixels(n: u32, reach: f32, corner: f32, strength: f32) -> Vec<u8> {
    let half = n as f32 / 2.0;
    let edge = half - reach;
    let mut out = Vec::with_capacity((n * n * 4) as usize);
    for y in 0..n {
        for x in 0..n {
            let (px, py) = ((x as f32 + 0.5 - half).abs(), (y as f32 + 0.5 - half).abs());
            let (qx, qy) = (px - edge + corner, py - edge + corner);
            let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - corner;
            // A wide soft fall-off plus a tight contact shadow.
            let soft = (1.0 - (d / reach).clamp(0.0, 1.0)).powi(3) * 0.20;
            let tight = (1.0 - (d / (reach * 0.22)).clamp(0.0, 1.0)).powi(2) * 0.05;
            let a = ((soft + tight) * strength).clamp(0.0, 1.0);
            out.extend_from_slice(&[0, 0, 0, (a * 255.0).round() as u8]);
        }
    }
    out
}

/// Where a piece of glass is, in physical pixels of its overlay. `ax`/`ay` say which point of it
/// stays put while it grows: `(0.5, 1.0)` is the middle of the bottom edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub rect: Rect,
    pub radius: f32,
}

impl Shape {
    /// The edge at the capsule remains attached. The opposite edge travels
    /// furthest, while the sides move slightly in the opposite direction.
    pub fn deformed(self, amount: f32, anchor_y: f32) -> Self {
        if amount == 0. {
            return self;
        }
        let r = self.rect;
        let along = amount.clamp(-r.h * 0.035, r.h * 0.035);
        let across = (along * 0.46).clamp(-r.w * 0.025, r.w * 0.025);
        let rect = rect(r.x + across / 2., r.y - anchor_y * along, r.w - across, r.h + along);
        Self { rect, radius: (self.radius + along * 0.58).clamp(0., rect.w.min(rect.h) * 0.5) }
    }

    pub fn travel_to(self, other: Self, scale: f32) -> f32 {
        let (a, b) = (self.rect, other.rect);
        [a.x - b.x, a.y - b.y, a.right() - b.right(), a.bottom() - b.bottom()].into_iter().map(f32::abs).fold(0., f32::max) / scale
    }

    pub fn pull_to(self, other: Self, motion: Motion, scale: f32, optics: smooth_shapes::color::Optics) -> f32 {
        let growth = (other.rect.h - self.rect.h) / scale;
        let lift = if growth.abs() < 1. { (other.rect.y - self.rect.y).abs() / scale } else { 0. };
        // Smooth already overshoots on the way in. Give the rim a smaller tail there.
        let gain = if optics.smooth { 0.55 * optics.stretch.min(1.) } else { 1. };
        scale * gain * motion.glass_pull(growth, lift)
    }
}

pub struct Glass {
    gfx: Rc<Gfx>,
    pub root: ContainerVisual,
    props: CompositionPropertySet,
    backdrop: SpriteVisual,
    bare: Cell<bool>,
    lens: RefCell<Option<Pane>>,
    displayed: Cell<Option<[f32; 5]>>,
    optics: Cell<smooth_shapes::color::Optics>,
    inertia: Cell<Option<GlassInertia>>,
    motion: Cell<(Motion, f32)>,
    id: usize,
    pub(crate) separate: Cell<bool>,
    extension: RefCell<Option<SpriteVisual>>,
    pub(crate) pulse: Cell<Option<Pulse>>,
    tint: SpriteVisual,
    shadow: SpriteVisual,
    rim: ShapeVisual,
    /// Clipped to the shape; its origin is the overlay's origin.
    pub content: ContainerVisual,
    /// Not clipped; its origin is the overlay's origin too.
    pub above: ContainerVisual,
    anchor: Cell<(f32, f32)>,
    values: RefCell<[Animated; 5]>,
    visible: Cell<bool>,
    pressed: Cell<bool>,
    pub(crate) pressure: Cell<Pressure>,
    compression: Cell<[f32; 3]>,
    lifted: Cell<f32>,
    fade_until: Cell<Option<Instant>>,
    /// Blurs what other glass of the same window shows underneath.
    frost: RefCell<Option<SpriteVisual>>,
}

const NAMES: [&HSTRING; 5] = [h!("px"), h!("py"), h!("w"), h!("h"), h!("r")];

impl Glass {
    pub fn new(gfx: &Rc<Gfx>, overlay: (f32, f32)) -> Result<Glass> {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(1);
        let c = &gfx.compositor;
        let props = c.CreatePropertySet()?;
        for n in NAMES.iter().chain(&[h!("ax"), h!("ay")]) {
            props.InsertScalar(n, 0.0)?;
        }
        let expr = |e: &HSTRING| -> Result<ExpressionAnimation> {
            let x = c.CreateExpressionAnimationWithExpression(e)?;
            x.SetReferenceParameter(h!("g"), &props)?;
            Ok(x)
        };
        const POS: &str = "Vector2(g.px - g.w * g.ax, g.py - g.h * g.ay)";
        let pos2 = expr(&HSTRING::from(POS))?;
        let pos3 = expr(&HSTRING::from("Vector3(g.px - g.w * g.ax, g.py - g.h * g.ay, 0)"))?;
        let size = expr(h!("Vector2(g.w, g.h)"))?;
        let radius = expr(h!("Vector2(Min(g.r, g.h / 2), Min(g.r, g.h / 2))"))?;

        let geo = c.CreateRoundedRectangleGeometry()?;
        geo.StartAnimation(h!("Offset"), &pos2)?;
        geo.StartAnimation(h!("Size"), &size)?;
        geo.StartAnimation(h!("CornerRadius"), &radius)?;

        let root = c.CreateContainerVisual()?;
        let shadow = c.CreateSpriteVisual()?;
        let body = c.CreateContainerVisual()?;
        body.SetSize(Vector2 { X: overlay.0, Y: overlay.1 })?;
        body.SetClip(&c.CreateGeometricClipWithGeometry(&geo)?)?;
        let (backdrop, tint) = (c.CreateSpriteVisual()?, c.CreateSpriteVisual()?);
        for v in [&backdrop, &tint] {
            v.StartAnimation(h!("Offset"), &pos3)?;
            v.StartAnimation(h!("Size"), &size)?;
            body.Children()?.InsertAtTop(v)?;
        }
        let content = c.CreateContainerVisual()?;
        body.Children()?.InsertAtTop(&content)?;
        let above = c.CreateContainerVisual()?;

        let rim = c.CreateShapeVisual()?;
        rim.SetSize(Vector2 { X: overlay.0, Y: overlay.1 })?;
        let line = c.CreateRoundedRectangleGeometry()?;
        line.StartAnimation(h!("Offset"), &expr(h!("Vector2(g.px - g.w * g.ax + 0.5, g.py - g.h * g.ay + 0.5)"))?)?;
        line.StartAnimation(h!("Size"), &expr(h!("Vector2(Max(g.w - 1, 0), Max(g.h - 1, 0))"))?)?;
        line.StartAnimation(h!("CornerRadius"), &expr(h!("Vector2(Min(g.r, g.h / 2) - 0.5, Min(g.r, g.h / 2) - 0.5)"))?)?;
        let shape = c.CreateSpriteShapeWithGeometry(&line)?;
        shape.SetStrokeThickness(1.0)?;
        rim.Shapes()?.Append(&shape)?;

        let kids = root.Children()?;
        kids.InsertAtTop(&shadow)?;
        kids.InsertAtTop(&body)?;
        kids.InsertAtTop(&rim)?;
        kids.InsertAtTop(&above)?;
        root.SetIsVisible(false)?;
        Ok(Glass {
            gfx: gfx.clone(),
            root,
            props,
            backdrop,
            bare: Cell::new(false),
            tint,
            lens: RefCell::new(None),
            displayed: Cell::new(None),
            optics: Cell::default(),
            inertia: Cell::new(None),
            motion: Cell::new((Motion::default(), 0.)),
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            separate: Cell::new(false),
            extension: RefCell::new(None),
            pulse: Cell::new(None),
            shadow,
            rim,
            content,
            above,
            anchor: Cell::new((0.0, 0.0)),
            values: RefCell::new([Animated::new(0.0); 5]),
            visible: Cell::new(false),
            pressed: Cell::new(false),
            pressure: Cell::new(Pressure::default()),
            compression: Cell::new([0.; 3]),
            lifted: Cell::new(0.0),
            fade_until: Cell::new(None),
            frost: RefCell::new(None),
        })
    }

    /// For glass that lies on other glass. The live backdrop only knows what is behind the window, so
    /// without this the text underneath would shine through. Call it before `style`.
    pub fn over(&self) -> Result<()> {
        let v = self.gfx.compositor.CreateSpriteVisual()?;
        v.StartAnimation(h!("Offset"), &self.expr(h!("Vector3(g.px - g.w * g.ax, g.py - g.h * g.ay, 0)"))?)?;
        v.StartAnimation(h!("Size"), &self.expr(h!("Vector2(g.w, g.h)"))?)?;
        self.backdrop.Parent()?.Children()?.InsertAbove(&v, &self.backdrop)?;
        self.frost.replace(Some(v));
        Ok(())
    }
    /// A formula in which `g` is the shape.
    fn expr(&self, e: &HSTRING) -> Result<ExpressionAnimation> {
        let x = self.gfx.compositor.CreateExpressionAnimationWithExpression(e)?;
        x.SetReferenceParameter(h!("g"), &self.props)?;
        Ok(x)
    }

    pub fn style(&self, s: &GlassStyle, p: &Palette) -> Result<()> {
        self.decorate(s, p, true, true)
    }

    pub fn bare(&self) -> bool {
        self.bare.get()
    }

    /// Two arcs travel around the live outline and settle into a fine accent rim.
    /// The halo shares the clip's geometry, including interrupted moves.
    pub fn pin_light(&self, accent: Color, scale: f32, time: Duration) -> Result<ShapeVisual> {
        let c = &self.gfx.compositor;
        let light = c.CreateShapeVisual()?;
        light.SetSize(self.rim.Size()?)?;
        let rim = c.CreateRoundedRectangleGeometry()?;
        rim.StartAnimation(h!("Offset"), &self.expr(h!("Vector2(g.px - g.w * g.ax, g.py - g.h * g.ay)"))?)?;
        rim.StartAnimation(h!("Size"), &self.expr(h!("Vector2(g.w, g.h)"))?)?;
        rim.StartAnimation(h!("CornerRadius"), &self.expr(h!("Vector2(Min(g.r, g.h / 2), Min(g.r, g.h / 2))"))?)?;
        for (width, alpha) in [(16., 0.035), (11., 0.055), (7., 0.10), (4., 0.18), (1.6, 0.95)] {
            let arc = c.CreateSpriteShapeWithGeometry(&rim)?;
            arc.SetStrokeBrush(&c.CreateColorBrushWithColor(ui_color(accent.alpha(alpha)))?)?;
            arc.SetStrokeThickness(width * scale)?;
            arc.SetStrokeStartCap(CompositionStrokeCap::Round)?;
            arc.SetStrokeEndCap(CompositionStrokeCap::Round)?;
            light.Shapes()?.Append(&arc)?;
        }
        let resting = 0.52;
        if time.is_zero() {
            light.SetOpacity(resting)?;
        } else {
            let sweep = c.CreateCubicBezierEasingFunction(Vector2 { X: 0.24, Y: 0. }, Vector2 { X: 0.35, Y: 1. })?;
            for (name, end) in [(h!("TrimStart"), 0.), (h!("TrimEnd"), 1.)] {
                let trace = c.CreateScalarKeyFrameAnimation()?;
                trace.InsertKeyFrame(0., 0.5)?;
                trace.InsertKeyFrameWithEasingFunction(1., end, &sweep)?;
                trace.SetDuration(span(time))?;
                rim.StartAnimation(name, &trace)?;
            }
            let glow = c.CreateScalarKeyFrameAnimation()?;
            glow.InsertKeyFrame(0., 0.)?;
            glow.InsertKeyFrame(0.16, 1.)?;
            glow.InsertKeyFrame(0.60, 1.)?;
            glow.InsertKeyFrameWithEasingFunction(1., resting, &ease(c)?)?;
            glow.SetDuration(span(time.mul_f32(1.55)))?;
            light.StartAnimation(h!("Opacity"), &glow)?;
        }
        self.above.Children()?.InsertAtTop(&light)?;
        Ok(light)
    }

    /// Keep the content, magnified sprites and hit geometry independent of the material.
    pub fn decorate(&self, s: &GlassStyle, p: &Palette, background: bool, shadow: bool) -> Result<()> {
        self.clear_lens()?;
        self.optics.set(if background { p.optics } else { Default::default() });
        self.bare.set(!background);
        let flat = matches!(s.backdrop, Backdrop::Flat);
        self.shadow.SetIsVisible(background && shadow && !flat)?;
        self.backdrop.SetIsVisible(background)?;
        self.tint.SetIsVisible(background && !flat)?;
        self.rim.SetIsVisible(background && !flat)?;
        if flat {
            self.shadow.SetBrush(None::<&CompositionBrush>)?;
            self.tint.SetBrush(None::<&CompositionBrush>)?;
        }
        if !background {
            self.backdrop.SetBrush(None::<&CompositionBrush>)?;
            return Ok(());
        }
        let c = &self.gfx.compositor;
        match &s.backdrop {
            Backdrop::Live => {
                if let Ok(behind) = c.CreateHostBackdropBrush() {
                    // Raw blur washes colours out; put some life back.
                    let src = CompositionEffectSourceParameter::Create(h!("behind"))?;
                    let fx = Effect::saturation(src.cast::<IGraphicsEffectSource>()?, if p.dark { 1.55 } else { 1.35 });
                    let brush = c.CreateEffectFactory(&fx)?.CreateBrush()?;
                    brush.SetSourceParameter(h!("behind"), &behind)?;
                    self.backdrop.SetBrush(&brush)?;
                } else {
                    self.backdrop.SetBrush(&c.CreateColorBrushWithColor(ui_color(p.solid))?)?;
                }
            }
            Backdrop::Wallpaper(b) => self.backdrop.SetBrush(b)?,
            Backdrop::Solid | Backdrop::Flat => self.backdrop.SetBrush(&c.CreateColorBrushWithColor(ui_color(p.solid))?)?,
        }
        if let Some(f) = &*self.frost.borrow() {
            let live = matches!(s.backdrop, Backdrop::Live);
            if live {
                let src = CompositionEffectSourceParameter::Create(h!("below"))?;
                let brush = c.CreateEffectFactory(&Effect::blur(src.cast::<IGraphicsEffectSource>()?, s.shadow_reach * 0.6))?.CreateBrush()?;
                brush.SetSourceParameter(h!("below"), &c.CreateBackdropBrush()?)?;
                f.SetBrush(&brush)?;
            } else {
                f.SetBrush(None::<&CompositionBrush>)?;
            }
            f.SetIsVisible(live)?;
        }
        // The wallpaper is drawn as if the sprite were the whole screen.
        let expr = |e: &HSTRING| self.expr(e);
        if let Backdrop::Wallpaper(_) = s.backdrop {
            self.backdrop.StopAnimation(h!("Offset"))?;
            self.backdrop.StopAnimation(h!("Size"))?;
            self.backdrop.SetOffset(Vector3::default())?;
            self.backdrop.SetSize(self.rim.Size()?)?;
        } else {
            self.backdrop.StartAnimation(h!("Offset"), &expr(h!("Vector3(g.px - g.w * g.ax, g.py - g.h * g.ay, 0)"))?)?;
            self.backdrop.StartAnimation(h!("Size"), &expr(h!("Vector2(g.w, g.h)"))?)?;
        }
        let Some(shadow) = &s.shadow else { return Ok(()) };
        let tint = c.CreateLinearGradientBrush()?;
        tint.SetStartPoint(Vector2 { X: 0.0, Y: 0.0 })?;
        tint.SetEndPoint(Vector2 { X: 0.0, Y: 1.0 })?;
        tint.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(0.0, ui_color(p.tint.0))?)?;
        tint.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(1.0, ui_color(p.tint.1))?)?;
        self.tint.SetBrush(&tint)?;

        let rim = c.CreateLinearGradientBrush()?;
        rim.SetStartPoint(Vector2 { X: 0.0, Y: 0.0 })?;
        rim.SetEndPoint(Vector2 { X: 0.0, Y: 1.0 })?;
        rim.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(0.0, ui_color(p.rim))?)?;
        rim.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(1.0, ui_color(p.rim.alpha(p.rim.a * 0.3)))?)?;
        self.rim.Shapes()?.GetAt(0)?.cast::<CompositionSpriteShape>()?.SetStrokeBrush(&rim)?;

        self.shadow.SetBrush(shadow)?;
        let r = s.shadow_reach;
        self.shadow.StartAnimation(h!("Offset"), &expr(&HSTRING::from(format!("Vector3(g.px - g.w * g.ax - {r}, g.py - g.h * g.ay - {r} + {}, 0)", (r * 0.08).round())))?)?;
        self.shadow.StartAnimation(h!("Size"), &expr(&HSTRING::from(format!("Vector2(g.w + {}, g.h + {})", r * 2.0, r * 2.0)))?)
    }

    /// Keep the native brush ready until a complete first frame is available.
    /// Text, artwork, hit testing and the clip retain the original compositor tree.
    pub(crate) fn refract(&self, scene: &Scene, now: Instant, settled: bool) -> Result<()> {
        self.optics.set(scene.optics());
        let target = self.target();
        let shape = if settled { target } else { self.lens_shape(now) };
        if shape.rect.w < 1.0 || shape.rect.h < 1.0 || self.frost.borrow().is_some() {
            return Ok(());
        }
        let mut lens = self.lens.borrow_mut();
        if let Some(pane) = lens.as_mut() {
            pane.paint(scene, shape, target, settled)?;
        } else {
            let mut pane = Pane::new(&self.gfx.compositor, scene, self.backdrop.Brush()?, shape)?;
            pane.paint(scene, shape, target, settled)?;
            // A wallpaper can arrive under a pointer that is already down.
            // The liquid shader and its neighbours share screen coordinates.
            self.lift(0., None)?;
            self.press(false, None)?;
            for name in NAMES {
                self.props.StopAnimation(name)?;
            }
            self.backdrop.SetBrush(&pane.brush)?;
            *lens = Some(pane);
            self.tint.SetIsVisible(false)?;
            self.rim.SetIsVisible(false)?;
        }
        self.display(self.numbers(shape))?;
        let (touch, scale) = scene.pressure();
        self.compress(touch, shape.rect, scale)?;
        // Only the lens escapes the clip. A sibling behind the clipped body
        // reuses the same brush, so neither text nor WebView2 can leak out.
        let pad = scene.margin();
        if pad == 0. {
            self.detach_extension()?;
        } else if self.extension.borrow().is_none() {
            let extended = self.gfx.compositor.CreateSpriteVisual()?;
            extended.SetBrush(&self.backdrop.Brush()?)?;
            extended.StartAnimation(h!("Offset"), &self.expr(&HSTRING::from(format!("Vector3(g.px - g.w * g.ax - {pad}, g.py - g.h * g.ay - {pad}, 0)")))?)?;
            extended.StartAnimation(h!("Size"), &self.expr(&HSTRING::from(format!("Vector2(g.w + {0}, g.h + {0})", pad * 2.)))?)?;
            self.root.Children()?.InsertAbove(&extended, &self.shadow)?;
            self.extension.replace(Some(extended));
            self.backdrop.SetIsVisible(false)?;
        }
        Ok(())
    }

    fn display(&self, numbers: [f32; 5]) -> Result<()> {
        let previous = self.displayed.get();
        for (i, value) in numbers.into_iter().enumerate() {
            if previous.is_none_or(|v| v[i] != value) {
                self.props.InsertScalar(NAMES[i], value)?;
            }
        }
        self.displayed.set(Some(numbers));
        Ok(())
    }

    pub fn refractive(&self) -> bool {
        self.displayed.get().is_some()
    }

    /// Popovers and tips keep their own silhouette, even above a moving row.
    pub fn separate(&self) {
        self.separate.set(true);
        self.pulse.set(None);
    }

    pub(crate) fn accepts(&self, other: &Self, now: Instant) -> bool {
        !self.separate.get() && self.pulse.get().filter(|p| now < p.start + p.duration).and_then(|p| p.peer).is_none_or(|id| id == other.id)
    }

    fn detach_extension(&self) -> Result<()> {
        if let Some(v) = self.extension.take() {
            self.root.Children()?.Remove(&v)?;
            self.backdrop.SetIsVisible(true)?;
        }
        Ok(())
    }

    pub fn clear_lens(&self) -> Result<()> {
        self.inertia.set(None);
        self.detach_extension()?;
        self.pressure.set(Pressure::default());
        self.compress([0.; 3], self.target().rect, 1.)?;
        self.pulse.set(None);
        if let Some(pane) = self.lens.take() {
            let target = self.numbers(self.target());
            self.display(target)?;
            self.displayed.set(None);
            for (a, value) in self.values.borrow_mut().iter_mut().zip(target) {
                a.set(value);
            }
            self.backdrop.SetBrush(&pane.fallback)?;
            self.tint.SetIsVisible(true)?;
            self.rim.SetIsVisible(true)?;
        }
        Ok(())
    }

    pub fn resize_overlay(&self, w: f32, h: f32) -> Result<()> {
        let s = Vector2 { X: w, Y: h };
        self.rim.SetSize(s)?;
        self.content.Parent()?.cast::<Visual>()?.SetSize(s)
    }

    /// Tie content of size `w`×`h` to the resting point: while the glass grows from its bottom
    /// edge the content stays on that edge and is only uncovered.
    pub fn pin(&self, v: &ContainerVisual, w: f32, h: f32) -> Result<()> {
        v.SetSize(Vector2 { X: w, Y: h })?;
        let x = self.gfx.compositor.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("Vector3(g.px - {w} * g.ax, g.py - {h} * g.ay, 0)")))?;
        x.SetReferenceParameter(h!("g"), &self.props)?;
        v.StartAnimation(h!("Offset"), &x)
    }

    /// Keep the glass lighting (including the halo outside the clip) on all
    /// four edges of the panel, even while the aspect ratio changes.
    pub fn reveal_page(&self, page: &ContainerVisual) -> Result<()> {
        let size = page.Size()?;
        let offset = self.expr(h!("Vector3(g.px - g.w * g.ax, g.py - g.h * g.ay, 0)"))?;
        let scale = self.expr(&HSTRING::from(format!("Vector3(g.w / {}, g.h / {}, 1)", size.X.max(1.0), size.Y.max(1.0))))?;
        page.SetCenterPoint(Vector3::default())?;
        page.StartAnimation(h!("Offset"), &offset)?;
        page.StartAnimation(h!("Scale"), &scale)
    }

    /// Show two slices of the same painted surface. Keep the header at the
    /// top and uncover the preview from the bottom. Neither text nor artwork
    /// is stretched, and no new bitmap or per-frame paint is needed.
    pub fn reveal_body(&self, page: &ContainerVisual, chrome: &SpriteVisual, area: Rect, radius: f32) -> Result<SpriteVisual> {
        let c = &self.gfx.compositor;
        let size = page.Size()?;
        let (w, h) = (size.X.max(1.0), size.Y.max(1.0));
        let pad = (h - area.bottom()).max(0.0);
        let expr = |s: String| self.expr(&HSTRING::from(s));
        // Undo the parent's vertical stretch for the two pieces of UI.
        let k = format!("(Max(1, g.w) / {w})");
        let fit = expr(format!("Vector3(1, {k} * {h} / Max(1, g.h), 1)"))?;
        let visible = format!("Max(0, Min({}, g.h / {k} - {}))", area.h, area.y + pad);
        let top = format!("({} - {visible})", area.bottom());
        let r = format!("Min({visible} / 2, Max({radius}, g.r / {k} - {pad}))");
        let mask = c.CreateRoundedRectangleGeometry()?;
        mask.StartAnimation(h!("Offset"), &expr(format!("Vector2({}, {top})", area.x))?)?;
        mask.StartAnimation(h!("Size"), &expr(format!("Vector2({}, {visible})", area.w))?)?;
        mask.StartAnimation(h!("CornerRadius"), &expr(format!("Vector2({r}, {r})"))?)?;
        let body = c.CreateSpriteVisual()?;
        body.SetSize(chrome.Size()?)?;
        body.SetBrush(&chrome.Brush()?)?;
        body.SetClip(&c.CreateGeometricClipWithGeometry(&mask)?)?;
        body.StartAnimation(h!("Scale"), &fit)?;
        body.StartAnimation(h!("Offset"), &expr(format!("Vector3(0, {h} * (1 - {h} * {k} / Max(1, g.h)), 0)"))?)?;
        let header = c.CreateInsetClip()?;
        header.SetBottomInset((chrome.Size()?.Y - area.y).max(0.0))?;
        chrome.SetClip(&header)?;
        chrome.StartAnimation(h!("Scale"), &fit)?;
        page.Children()?.InsertAbove(&body, chrome)?;
        Ok(body)
    }

    /// During the downward slide the content keeps its original size.
    pub fn slide_page(&self, page: &ContainerVisual) -> Result<()> {
        page.StopAnimation(h!("Scale"))?;
        page.SetScale(Vector3 { X: 1.0, Y: 1.0, Z: 1.0 })?;
        let size = page.Size()?;
        let y = if self.anchor.get().1 > 0.5 { "g.py - g.h".into() } else { format!("g.py + g.h - {}", size.Y) };
        let offset = self.expr(&HSTRING::from(format!("Vector3(g.px - {} * g.ax, {y}, 0)", size.X)))?;
        page.StartAnimation(h!("Offset"), &offset)
    }

    /// Stop any unfinished horizontal reveal at the current width, then slide.
    pub fn slide_height(&self, to: f32, timing: Tween) -> Result<()> {
        let now = Instant::now();
        self.inertia.set(GlassInertia::begin(self.inertia.get(), now, timing.duration, 0.));
        if !self.settled(now) {
            // Keep the vertical tangent for the slide, even before a lens
            // has attached. Freeze only the four remaining coordinates.
            let lens = self.refractive();
            for (i, v) in self.values.borrow_mut().iter_mut().enumerate() {
                if i == 3 || v.settled(now) {
                    continue;
                }
                let at = v.value(now);
                if lens {
                    v.set(at);
                } else {
                    drive(&self.gfx.compositor, &self.props, NAMES[i], v, at, None, now)?;
                }
            }
        }
        self.tween(3, to, timing, now)
    }

    /// One clock for the diagonal. When the width starts closing, let the
    /// ongoing height animation finish if it already has the right target.
    pub fn morph(&self, shape: Shape, timing: Tween) -> Result<()> {
        self.morph_at(shape, timing, Instant::now())
    }

    pub fn morph_at(&self, shape: Shape, timing: Tween, now: Instant) -> Result<()> {
        let (motion, scale) = self.motion.get();
        if scale > 0. && shape != self.target() {
            let pull = self.shape(now).pull_to(shape, motion, scale, self.optics.get());
            self.inertia.set(GlassInertia::begin(self.inertia.get(), now, timing.duration, pull));
        }
        for (i, to) in self.numbers(shape).into_iter().enumerate() {
            if self.values.borrow()[i].target() != to {
                self.tween(i, to, timing, now)?;
            }
        }
        Ok(())
    }

    fn tween(&self, i: usize, to: f32, timing: Tween, now: Instant) -> Result<()> {
        let c = &self.gfx.compositor;
        let mut values = self.values.borrow_mut();
        if values[i].target() == to && values[i].settled(now) {
            return Ok(());
        }
        let lens = self.refractive();
        if timing.duration.is_zero() {
            if lens {
                values[i].set(to);
                return self.display(std::array::from_fn(|i| values[i].value(now)));
            }
            return drive(c, &self.props, NAMES[i], &mut values[i], to, None, now);
        }
        let stretch = self.optics.get().stretch;
        // Every axis inherits its outgoing velocity at this instant. Thus
        // earlier axes in this loop still contribute to the same peak.
        let peak = values.iter().map(|v| v.at(now).1.abs()).fold(0., f32::max);
        let (from, speed) = values[i].at(now);
        if stretch > 0. {
            let limit = if i < 2 { 10. } else { (to * 0.08).clamp(0., 12.) };
            values[i].liquid_to(now, to, timing, peak, stretch, limit);
        } else {
            values[i].flow_to(now, to, timing, peak);
        }
        if lens {
            return Ok(());
        }
        let a = c.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrame(0., from)?;
        if stretch > 0. || speed != 0. {
            // The fallback clip must match the optical path before the first
            // lens frame. Sample more densely during the short braking phase.
            // Linear interpolation avoids easing to a stop at each sample.
            let linear = c.CreateLinearEasingFunction()?;
            for j in 1..=40 {
                let u = j as f32 / 40.;
                let t = u * (0.28 + 0.72 * u);
                let x = values[i].value(now + timing.duration.mul_f32(t));
                a.InsertKeyFrameWithEasingFunction(t, x, &linear)?;
            }
        } else {
            let curve = c.CreateCubicBezierEasingFunction(Vector2 { X: timing.x1, Y: 0. }, Vector2 { X: timing.x2, Y: 1. })?;
            a.InsertKeyFrameWithEasingFunction(1., to, &curve)?;
        }
        a.SetDuration(span(timing.duration))?;
        self.props.StartAnimation(NAMES[i], &a)
    }

    fn numbers(&self, s: Shape) -> [f32; 5] {
        let (ax, ay) = self.anchor.get();
        [s.rect.x + s.rect.w * ax, s.rect.y + s.rect.h * ay, s.rect.w, s.rect.h, s.radius]
    }

    /// Change the resting point without moving anything.
    pub fn set_anchor(&self, ax: f32, ay: f32) -> Result<()> {
        if self.anchor.get() == (ax, ay) {
            return Ok(());
        }
        let now = Instant::now();
        let shape = self.shape(now);
        self.anchor.set((ax, ay));
        self.props.InsertScalar(h!("ax"), ax)?;
        self.props.InsertScalar(h!("ay"), ay)?;
        self.move_to(shape, None)
    }

    /// Head for a shape. `None` jumps there.
    pub fn move_to(&self, s: Shape, spring: Option<Spring>) -> Result<()> {
        if spring.is_none() {
            self.inertia.set(None);
        }
        let now = Instant::now();
        let target = self.numbers(s);
        let mut vals = self.values.borrow_mut();
        for (i, a) in vals.iter_mut().enumerate() {
            if a.target() == target[i] && (spring.is_some() || a.settled(now)) {
                continue;
            }
            if self.refractive() {
                a.go(now, target[i], spring);
            } else {
                drive(&self.gfx.compositor, &self.props, NAMES[i], a, target[i], spring, now)?;
            }
        }
        if self.refractive() && spring.is_none() {
            self.display(target)?;
        }
        Ok(())
    }
    pub fn set_motion(&self, motion: Motion, scale: f32) {
        self.motion.set((motion, scale));
        if motion.reduced || scale == 0. {
            self.inertia.set(None);
        }
    }

    pub(crate) fn lens_settled(&self, now: Instant) -> bool {
        self.settled(now) && !self.inertia.get().is_some_and(|p| p.moving(now))
    }

    /// A little residual motion of the glass does not delay input or the page reveal.
    pub(crate) fn lens_shape(&self, now: Instant) -> Shape {
        let amount = self.inertia.get().map_or(0., |p| p.sample(now));
        self.shape(now).deformed(amount, self.anchor.get().1)
    }

    /// The page's undeformed bounds.
    pub fn shape(&self, now: Instant) -> Shape {
        let v = self.values.borrow();
        let [px, py, w, h, r] = [0, 1, 2, 3, 4].map(|i| v[i].value(now));
        let (ax, ay) = self.anchor.get();
        Shape { rect: rect(px - w * ax, py - h * ay, w, h), radius: r }
    }
    pub fn target(&self) -> Shape {
        let v = self.values.borrow();
        let [px, py, w, h, r] = [0, 1, 2, 3, 4].map(|i| v[i].target());
        let (ax, ay) = self.anchor.get();
        Shape { rect: rect(px - w * ax, py - h * ay, w, h), radius: r }
    }
    pub fn settled(&self, now: Instant) -> bool {
        self.values.borrow().iter().all(|v| v.settled(now))
    }
    pub fn settles_at(&self) -> Instant {
        self.values.borrow().iter().map(Animated::end).max().unwrap()
    }
    pub fn visible(&self) -> bool {
        self.visible.get()
    }
    pub fn show(&self) -> Result<()> {
        self.visible.set(true);
        self.fade_until.set(None);
        self.root.SetIsVisible(true)?;
        fade(&self.root, None, 1.0, Duration::ZERO, Duration::ZERO)?;
        scale(&self.root, None, 1.0, None, Duration::ZERO)
    }
    pub fn hide(&self) -> Result<()> {
        self.visible.set(false);
        self.fade_until.set(None);
        self.root.SetIsVisible(false)
    }
    /// Record the contact in capsule coordinates. A moving or expanding
    /// capsule carries it along, while the contour and hit area stay pinned.
    pub fn press_at(&self, at: Option<(f32, f32)>, motion: Motion) -> Result<()> {
        if !self.refractive() {
            return self.press(at.is_some() && !motion.reduced, if at.is_some() { motion.feedback() } else { motion.bounce() });
        }
        let now = Instant::now();
        let point = at.map(|(x, y)| {
            let r = self.shape(now).rect;
            (((x - r.x) / r.w.max(1.)).clamp(0., 1.), ((y - r.y) / r.h.max(1.)).clamp(0., 1.))
        });
        let mut pressure = self.pressure.get();
        pressure.update(now, point, motion);
        self.pressure.set(pressure);
        Ok(())
    }

    fn compress(&self, touch: [f32; 3], r: Rect, scale: f32) -> Result<()> {
        if self.compression.get() == touch {
            return Ok(());
        }
        let [x, _, amount] = touch;
        // Keep text movement below two DIPs even on a wide music capsule.
        let center = Vector3 { X: r.cx() + 0.42 * (x - r.cx()), Y: r.cy(), Z: 0. };
        let width = (2.5 * scale / r.w.max(1.)).min(0.026);
        let factor = Vector3 { X: 1. - width * amount, Y: 1. - 0.038 * amount, Z: 1. };
        for layer in [&self.content, &self.above] {
            layer.SetCenterPoint(center)?;
            layer.SetScale(factor)?;
        }
        self.compression.set(touch);
        Ok(())
    }

    /// Fallback for non-refractive materials.
    pub fn press(&self, down: bool, on: Option<Spring>) -> Result<()> {
        if down && self.lens.borrow().is_some() {
            return Ok(());
        }
        if self.pressed.replace(down) == down {
            return Ok(());
        }
        let r = self.target().rect;
        self.root.SetCenterPoint(Vector3 { X: r.cx(), Y: r.cy(), Z: 0.0 })?;
        let compression = (3.5 * self.motion.get().1.max(1.) / r.w.max(1.)).min(0.048);
        scale(&self.root, None, if down { 1. - compression } else { 1.0 }, on, Duration::ZERO)
    }
    /// Rise towards the pointer by `dy` pixels; 0 to lie down again.
    pub fn lift(&self, dy: f32, on: Option<Spring>) -> Result<()> {
        if dy != 0. && self.lens.borrow().is_some() {
            return Ok(());
        }
        if self.lifted.replace(dy) == dy {
            return Ok(());
        }
        go(&self.root, h!("Offset.Y"), None, dy, on, Duration::ZERO)
    }
    /// The point that stays while the glass grows, for expressions about it.
    pub(crate) fn rest(&self, v: &Visual) -> Result<()> {
        let x = self.gfx.compositor.CreateExpressionAnimationWithExpression(h!("Vector3(g.px, g.py, 0)"))?;
        x.SetReferenceParameter(h!("g"), &self.props)?;
        v.StartAnimation(h!("CenterPoint"), &x)
    }
    pub fn anchor(&self) -> (f32, f32) {
        self.anchor.get()
    }

    /// Let a neighbouring visual travel just outside this pane's moving edge.
    /// Use the remaining distance for opacity so a slow frame can't expose it
    /// under the pane or leave a pause after it lands.
    pub fn bring_along(&self, neighbour: &Glass, left: bool, room: f32) -> Result<()> {
        let target = self.target().rect;
        let (distance, direction) = if left { (format!("Max(0, {} - (g.px - g.w * g.ax))", target.x), -1) } else { (format!("Max(0, g.px + g.w * (1 - g.ax) - {})", target.right()), 1) };
        let progress = format!("Clamp(1 - {distance} / {}, 0, 1)", room.max(1.0));
        let offset = self.expr(&HSTRING::from(format!("Vector3({direction} * {distance}, 0, 0)")))?;
        let opacity = self.expr(&HSTRING::from(format!("({progress}) * ({progress})")))?;
        neighbour.show()?;
        neighbour.root.StartAnimation(h!("Offset"), &offset)?;
        neighbour.root.StartAnimation(h!("Opacity"), &opacity)
    }

    /// An optional horizontal path directs the contact along the lip of a popover.
    pub fn couple(&self, track: Option<(f32, f32)>, duration: Duration) {
        let start = Instant::now();
        let (initial, x) = self.pulse.get().and_then(|p| p.sample(start)).unwrap_or_default();
        let track = track.map(|(from, to)| (x.unwrap_or(from), to));
        self.pulse.set(Some(Pulse { start, duration, track, initial, peer: None }));
    }

    /// A handoff is one sideways contact. The panel above the gap never
    /// contributes a third normal at the junction between the two corners.
    pub fn handoff(&self, left: &Glass, right: &Glass, path: (f32, f32), duration: Duration) {
        self.separate.set(true);
        self.couple(Some(path), duration);
        let start = self.pulse.get().unwrap().start;
        let initial = left.pulse.get().filter(|p| p.peer == Some(right.id)).and_then(|p| p.sample(start)).map_or(0., |p| p.0);
        let joint = Pulse { start, duration, initial, track: None, peer: Some(right.id) };
        left.pulse.set(Some(joint));
        right.pulse.set(Some(Pulse { peer: Some(left.id), ..joint }));
    }

    /// Grow the clip, keeping type and icons at their natural scale.
    pub fn unfold(&self, from: Shape, timing: Tween) -> Result<()> {
        let target = self.target();
        self.move_to(from, None)?;
        self.show()?;
        self.morph(target, timing)?;
        self.couple(Some((from.rect.cx(), from.rect.cx())), timing.duration.mul_f32(1.2));
        fade(&self.root, Some(0.), 1., timing.duration / 5, Duration::ZERO)?;
        let delay = timing.content_delay();
        for layer in [&self.content, &self.above] {
            fade(layer, Some(0.), 1., timing.duration - delay, delay)?;
        }
        Ok(())
    }

    /// Remove input immediately. Leave the lens visible until the last part
    /// of the contraction, after its content has already dissolved.
    pub fn fold(&self, to: Shape, timing: Tween) -> Result<()> {
        self.morph(to, timing)?;
        self.couple(Some((to.rect.cx(), to.rect.cx())), timing.duration);
        self.visible.set(false);
        self.fade_until.set(Some(Instant::now() + timing.duration));
        for layer in [&self.content, &self.above] {
            fade(layer, None, 0., timing.duration / 3, Duration::ZERO)?;
        }
        fade(&self.root, None, 0., timing.duration / 3, timing.duration * 2 / 3)
    }

    /// Cancel a pending removal without jumping to either endpoint.
    pub fn reverse_fold(&self, target: Shape, timing: Tween) -> Result<()> {
        self.visible.set(true);
        self.fade_until.set(None);
        self.morph(target, timing)?;
        for layer in [&self.root, &self.content, &self.above] {
            fade(layer, None, 1., timing.duration / 3, Duration::ZERO)?;
        }
        Ok(())
    }

    /// Fade and scale in from the point nearest its owner.
    pub fn pop_in(&self, from: (f32, f32), time: Duration) -> Result<()> {
        self.show()?;
        if time.is_zero() {
            return Ok(());
        }
        self.root.SetCenterPoint(Vector3 { X: from.0, Y: from.1, Z: 0.0 })?;
        fade(&self.root, Some(0.0), 1.0, time.mul_f32(0.75), Duration::ZERO)?;
        zoom(&self.root, Some(0.955), 1.0, time)
    }
    pub fn fade_in(&self, time: Duration) -> Result<()> {
        self.show()?;
        fade(&self.root, Some(0.), 1., time, Duration::ZERO)
    }
    pub fn pop_out(&self, time: Duration) -> Result<()> {
        if time.is_zero() || !self.visible() {
            return self.hide();
        }
        self.visible.set(false);
        self.fade_until.set(Some(Instant::now() + time));
        fade(&self.root, None, 0.0, time, Duration::ZERO)?;
        if self.refractive() {
            Ok(())
        } else {
            zoom(&self.root, None, 0.975, time)
        }
    }
    /// On its way out, but still to be seen.
    pub fn leaving(&self) -> bool {
        self.fade_until.get().is_some()
    }
    /// Finish a `pop_out`. Returns when to call again.
    pub fn tick(&self, now: Instant) -> Result<Option<Instant>> {
        match self.fade_until.get() {
            Some(t) if now >= t => self.hide().map(|_| None),
            other => Ok(other),
        }
    }
}

/// Run one number on a spring in the compositor, starting from where it is and how fast it moves.
pub fn drive(c: &Compositor, props: &CompositionPropertySet, name: &HSTRING, a: &mut Animated, target: f32, spring: Option<Spring>, now: Instant) -> Result<()> {
    let from = a.value(now);
    let v = a.go(now, target, spring);
    match spring {
        Some(s) if !a.settled(now) => {
            let x = c.CreateSpringScalarAnimation()?;
            x.SetDampingRatio(s.zeta)?;
            x.SetPeriod(span(s.period()))?;
            x.SetInitialValue(&single(from)?)?;
            x.SetInitialVelocity(v)?;
            x.SetFinalValue(&single(target)?)?;
            props.StartAnimation(name, &x)
        }
        _ => {
            props.InsertScalar(name, target)?;
            put(props, name, target)
        }
    }
}

/// Even cross-fade for the exchange of two aligned surfaces.
pub fn dissolve(v: &impl Interface, into: bool, time: Duration) -> Result<()> {
    if time.is_zero() {
        return fade(v, None, if into { 1. } else { 0. }, time, Duration::ZERO);
    }
    let v: Visual = v.cast()?;
    let c = v.Compositor()?;
    let a = c.CreateScalarKeyFrameAnimation()?;
    let curve = c.CreateCubicBezierEasingFunction(Vector2 { X: 1.0 / 3.0, Y: 0.0 }, Vector2 { X: 2.0 / 3.0, Y: 1.0 })?;
    a.InsertKeyFrame(0.0, if into { 0.0 } else { 1.0 })?;
    a.InsertKeyFrameWithEasingFunction(1.0, if into { 1.0 } else { 0.0 }, &curve)?;
    a.SetDuration(span(time))?;
    v.StartAnimation(h!("Opacity"), &a)
}

pub fn fade(v: &impl Interface, from: Option<f32>, to: f32, time: Duration, delay: Duration) -> Result<()> {
    let v: Visual = v.cast()?;
    if time.is_zero() {
        v.SetOpacity(to)?;
        return put(&v, h!("Opacity"), to);
    }
    let c = v.Compositor()?;
    let a = c.CreateScalarKeyFrameAnimation()?;
    if let Some(f) = from {
        a.InsertKeyFrame(0.0, f)?;
    }
    let curve = if to == 0. {
        c.CreateCubicBezierEasingFunction(Vector2 { X: 0.27, Y: 0.12 }, Vector2 { X: 0.52, Y: 1. })?
    } else {
        c.CreateCubicBezierEasingFunction(Vector2 { X: 0.18, Y: 0.52 }, Vector2 { X: 0.28, Y: 1. })?
    };
    a.InsertKeyFrameWithEasingFunction(1.0, to, &curve)?;
    a.SetDuration(span(time))?;
    if !delay.is_zero() {
        a.SetDelayTime(span(delay))?;
        a.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
    }
    v.StartAnimation(h!("Opacity"), &a)
}

/// Both sides of a visual's size, each animated on its own: other movements touch only one of them.
const SIDES: [&HSTRING; 2] = [h!("Scale.X"), h!("Scale.Y")];

pub fn zoom(v: &impl Interface, from: Option<f32>, to: f32, time: Duration) -> Result<()> {
    if time.is_zero() {
        return scale(v, None, to, None, Duration::ZERO);
    }
    let v: Visual = v.cast()?;
    let c = v.Compositor()?;
    let a = c.CreateScalarKeyFrameAnimation()?;
    if let Some(f) = from {
        a.InsertKeyFrame(0.0, f)?;
    }
    let curve = if to < 1. { c.CreateCubicBezierEasingFunction(Vector2 { X: 0.28, Y: 0. }, Vector2 { X: 0.55, Y: 1. })? } else { ease(&c)? };
    a.InsertKeyFrameWithEasingFunction(1.0, to, &curve)?;
    a.SetDuration(span(time))?;
    SIDES.iter().try_for_each(|n| v.StartAnimation(n, &a))
}

/// Set one number of something that may be moving, at once. An animation surely takes the place of
/// the one before. A value set after stopping that one can get lost, because the compositor skips
/// what it believes to be there already and does not know where the animation has got to.
pub fn put(o: &impl Interface, name: &HSTRING, v: f32) -> Result<()> {
    let o: CompositionObject = o.cast()?;
    let a = o.Compositor()?.CreateScalarKeyFrameAnimation()?;
    a.InsertKeyFrame(0.0, v)?;
    a.InsertKeyFrame(1.0, v)?;
    a.SetDuration(span(Duration::from_millis(1)))?;
    o.StartAnimation(name, &a)
}

/// Send one number of something to a value: on a spring that starts from where it is, as fast as it
/// moves, or from `from`; without a spring at once. It sets out `after` a while.
pub fn go(o: &impl Interface, name: &HSTRING, from: Option<f32>, to: f32, on: Option<Spring>, after: Duration) -> Result<()> {
    let o: CompositionObject = o.cast()?;
    let c = o.Compositor()?;
    // A spring without a way to go would not even start, and leave everything as it is.
    let Some(s) = on.filter(|_| from != Some(to)) else {
        return put(&o, name, to);
    };
    let a = c.CreateSpringScalarAnimation()?;
    a.SetDampingRatio(s.zeta)?;
    a.SetPeriod(span(s.period()))?;
    a.SetFinalValue(&single(to)?)?;
    if let Some(f) = from {
        a.SetInitialValue(&single(f)?)?;
    }
    if !after.is_zero() {
        a.SetDelayTime(span(after))?;
        a.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
    }
    o.StartAnimation(name, &a)
}
pub fn scale(v: &impl Interface, from: Option<f32>, to: f32, on: Option<Spring>, after: Duration) -> Result<()> {
    SIDES.iter().try_for_each(|n| go(v, n, from, to, on, after))
}

/// Quick start, long soft landing.
pub fn ease(c: &Compositor) -> Result<CubicBezierEasingFunction> {
    c.CreateCubicBezierEasingFunction(Vector2 { X: 0.2, Y: 0.78 }, Vector2 { X: 0.28, Y: 1.0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn liquid_click_keeps_the_glass_on_the_contact_line() -> Result<()> {
        use crate::liquid::Liquid;
        use crate::Bitmap;
        use smooth_shapes::color::rgb;
        let _queue = crate::test_dispatcher()?;
        let gfx = Gfx::new()?;
        let mut scene = Liquid::new(&gfx, &Bitmap::new(32, 24, [16, 32, 60, 255].repeat(32 * 24)), 640, 480)?;
        let pal = Palette::new(true, rgb(0x4477ff), 0.62);
        let pane = Glass::new(&gfx, (640., 480.))?;
        pane.style(&GlassStyle::new(&gfx, Backdrop::Live, 1., 1.)?, &pal)?;
        pane.move_to(Shape { rect: rect(80., 430., 110., 40.), radius: 20. }, None)?;
        pane.show()?;
        let motion = smooth_motion::Motion::default();
        pane.lift(-3., motion.follow())?;
        pane.press(true, motion.feedback())?;
        scene.tick(Instant::now(), 1., &pal, None, [&pane].into_iter())?;
        for dy in [-3., 3., -6.] {
            pane.lift(dy, motion.follow())?;
            pane.press(true, motion.feedback())?;
            assert_eq!(pane.lifted.get(), 0., "the root moved away from its optical contour");
            assert!(!pane.pressed.get(), "pressed scale displaces the shared rim");
            pane.press(false, motion.bounce())?;
        }
        scene.frame_rate(400.);
        let line = pane.target();
        pane.press_at(Some((118., 449.)), motion)?;
        let touch = Instant::now() + Duration::from_millis(48);
        assert!(scene.tick(touch, 1., &pal, None, [&pane].into_iter())?.is_some(), "liquid press was swallowed");
        assert!((0.95..0.99).contains(&pane.content.Scale()?.Y), "no compression under the finger");
        assert_eq!(pane.content.Scale()?, pane.above.Scale()?);
        assert_eq!(pane.root.Scale()?.Y, 1.);
        assert_eq!(pane.shape(touch), line);
        assert_eq!(&pane.compression.get()[..2], &[118., 449.]);
        assert_eq!(scene.tick(touch + Duration::from_secs(1), 1., &pal, None, [&pane].into_iter())?, None);
        pane.press_at(None, motion)?;
        assert_eq!(scene.tick(touch + Duration::from_secs(2), 1., &pal, None, [&pane].into_iter())?, None);
        assert_eq!(pane.content.Scale()?.Y, 1.);
        pane.press_at(Some((100., 449.)), Motion { reduced: true, ..motion })?;
        assert_eq!(scene.tick(Instant::now(), 1., &pal, None, [&pane].into_iter())?, None);
        assert_eq!(pane.compression.get(), [0.; 3]);
        let target = Shape { rect: rect(80., 180., 410., 290.), radius: 24. };
        pane.morph(target, motion.unfold())?;
        let displayed = || -> Result<f32> {
            let mut w = 0.;
            pane.props.TryGetScalar(h!("w"), &mut w)?;
            Ok(w)
        };
        let at = Instant::now() + Duration::from_millis(60);
        for (us, expected) in [(0, 0), (1000, 0), (2500, 2500), (5000, 5000), (400000, 400000)] {
            scene.tick(at + Duration::from_micros(us), 1., &pal, None, [&pane].into_iter())?;
            let width = pane.shape(at + Duration::from_micros(expected)).rect.w;
            assert!((displayed()? - width).abs() < 0.01, "clip {} out of sync with lens {width} at {us} us", displayed()?);
        }
        pane.clear_lens()?;
        pane.lift(3., motion.follow())?;
        assert_eq!(pane.lifted.get(), 3.);
        Ok(())
    }

    #[test]
    fn glass_shadow_is_light_and_fades_without_a_dark_band() {
        for scale in [1, 2] {
            let reach = 38 * scale;
            let corner = 24 * scale;
            let n = 2 * (reach + corner) + 2;
            let px = shadow_pixels(n, reach as f32, corner as f32, 1.0);
            let alpha = |y: u32| px[((y * n + n / 2) * 4 + 3) as usize];
            assert_eq!(alpha(0), 0);
            assert!((35..=70).contains(&alpha(reach)));
            assert!(alpha(reach / 2) < 10);
            assert!((1..n / 2).all(|y| alpha(y - 1) <= alpha(y)));
            assert!(px.as_chunks::<4>().0.iter().all(|p| p[3] <= 70));
        }
    }
}
