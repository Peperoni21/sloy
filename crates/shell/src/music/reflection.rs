//! Light reflected by the expanded music panel. The page supplies a 16×10
//! palette, Windows Composition interpolates the light between samples.
use crate::views;
use smooth_compose::glass::{span, ui_color};
use smooth_compose::{Bitmap, Gfx};
use smooth_core::color::Color;
use smooth_core::{rect, Rect};
use smooth_platform::util;
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};
use webview2_com::{ExecuteScriptCompletedHandler, Microsoft::Web::WebView2::Win32::ICoreWebView2};
use windows::core::*;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

const W: usize = 16;
const H: usize = 10;
pub(super) const WAVE: &str = include_str!("../../../../mods/yandex-music/wave.js");

fn pixels(json: &str) -> Option<Vec<u8>> {
    if json.len() > 4 * W * H * 4 + 2 {
        return None;
    }
    serde_json::from_str::<Vec<u8>>(json).ok().filter(|v| v.is_empty() || v.len() == W * H * 4)
}

fn point(vertical: bool, far: bool, t: f32) -> (f32, f32) {
    let edge = if far { 1. } else { 0. };
    if vertical {
        (edge, t)
    } else {
        (t, edge)
    }
}

const SIDES: [(bool, bool); 4] = [(false, false), (false, true), (true, false), (true, true)];

pub(super) fn hover_palette(json: &str, dark: bool) -> Option<Vec<Color>> {
    let frame = pixels(json).filter(|v| !v.is_empty())?;
    let mut palette = Vec::with_capacity(28);
    for (vertical, far) in SIDES {
        for i in 0..=6 {
            let (x, y) = point(vertical, far, i as f32 / 6.);
            palette.push(tint(&frame, x, y, dark));
        }
    }
    Some(palette)
}

pub(super) use super::policy::on_music;

// Project nearby parts of the wave onto a point on the frame. Transparent and
// neutral areas should leave the existing glass alone. Preserve hue in shadow.
fn tint(pixels: &[u8], x: f32, y: f32, dark: bool) -> Color {
    let (mut r, mut g, mut b, mut weight) = (0., 0., 0., 0.);
    for (i, p) in pixels.as_chunks::<4>().0.iter().enumerate() {
        let dx = ((i % W) as f32 + 0.5) / W as f32 - x;
        let dy = ((i / W) as f32 + 0.5) / H as f32 - y;
        let falloff = 1.0 / (1.0 + 19.0 * dx * dx + 10.0 * dy * dy);
        let k = falloff * falloff;
        let a = k * (p[3] as f32 / 255.);
        r += p[0] as f32 * a;
        g += p[1] as f32 * a;
        b += p[2] as f32 * a;
        weight += k;
    }
    let peak = r.max(g).max(b);
    let chroma = peak - r.min(g).min(b);
    if chroma <= 0.0 {
        return Color::BLACK.alpha(0.0);
    }
    let amount = (chroma / (weight * 106.)).sqrt().min(1.0);
    Color { r: r / peak, g: g / peak, b: b / peak, a: amount * if dark { 0.86 } else { 0.48 } }
}

const REACH: f32 = 96.;
const SAMPLE_MS: u64 = 150;
const QUIET_MS: u64 = 780;

struct Point {
    stop: CompositionColorGradientStop,
    x: f32,
    y: f32,
    previous: Cell<Color>,
}

pub struct Reflection {
    inside: ContainerVisual,
    outside: ContainerVisual,
    points: Vec<Point>,
    dark: bool,
    pending: Cell<bool>,
    active: Cell<bool>,
    first_sample: Cell<Option<Instant>>,
    motion: smooth_motion::Motion,
}

impl Reflection {
    pub fn new(gfx: &Rc<Gfx>, root: &ContainerVisual, above: &ContainerVisual, area: Rect, scale: f32, dark: bool, motion: smooth_motion::Motion) -> Result<Rc<Self>> {
        let c = &gfx.compositor;
        // Request the second sample promptly. The first call schedules the
        // canvas read, so its result is initially empty.
        let mut light = Self {
            inside: c.CreateContainerVisual()?,
            outside: c.CreateContainerVisual()?,
            points: vec![],
            dark,
            pending: Cell::new(false),
            active: Cell::new(true),
            first_sample: Cell::new(None),
            motion,
        };
        let (w, h) = (area.w, area.h);
        let web = views::music::body(rect(0., 0., w, h));
        // Reuse each animated brush twice. The tint sits under the native
        // controls. Only the feathered spill and the fine highlight lie above.
        for (vertical, far) in SIDES {
            let length = if vertical { h } else { w };
            let brush = c.CreateLinearGradientBrush()?;
            brush.SetStartPoint(Vector2::default())?;
            brush.SetEndPoint(if vertical { Vector2 { X: 0., Y: 1. } } else { Vector2 { X: 1., Y: 0. } })?;
            for i in 0..=6 {
                let t = i as f32 / 6.;
                let (x, y) = point(vertical, far, t);
                let blank = Color::BLACK.alpha(0.);
                let stop = c.CreateColorGradientStopWithOffsetAndColor((REACH + t * length) / (length + 2. * REACH), ui_color(blank))?;
                brush.ColorStops()?.Append(&stop)?;
                light.points.push(Point { stop, x, y, previous: Cell::new(blank) });
            }
            let depth = if !vertical && !far { web.y + 60. } else { 72. };
            let band = if vertical { rect(if far { w - depth } else { 0. }, -REACH, depth, h + 2. * REACH) } else { rect(-REACH, if far { h - depth } else { 0. }, w + 2. * REACH, depth) };
            let sprite = |r: Rect| -> Result<SpriteVisual> {
                let v = c.CreateSpriteVisual()?;
                v.SetSize(Vector2 { X: r.w * scale, Y: r.h * scale })?;
                v.SetOffset(Vector3 { X: r.x * scale, Y: r.y * scale, Z: 0. })?;
                Ok(v)
            };
            let reflection = sprite(band)?;
            let fade = c.CreateLinearGradientBrush()?;
            let axis = if vertical { Vector2 { X: 1., Y: 0. } } else { Vector2 { X: 0., Y: 1. } };
            fade.SetStartPoint(if far { axis } else { Vector2::default() })?;
            fade.SetEndPoint(if far { Vector2::default() } else { axis })?;
            let header = !vertical && !far;
            for (at, alpha) in if header { [(0., 0.78), (0.27, 0.68), (0.50, 1.), (1., 0.)] } else { [(0., 0.82), (0.15, 0.94), (0.48, 0.34), (1., 0.)] } {
                fade.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(at, ui_color(Color::WHITE.alpha(alpha)))?)?;
            }
            let shine = c.CreateMaskBrush()?;
            shine.SetSource(&brush)?;
            shine.SetMask(&fade)?;
            reflection.SetBrush(&shine)?;
            light.inside.Children()?.InsertAtTop(&reflection)?;

            let extent = if vertical { w } else { h };
            let from = if far { extent - 28. } else { -REACH };
            let r = if vertical { rect(from, -REACH, REACH + 28., length + 2. * REACH) } else { rect(-REACH, from, length + 2. * REACH, REACH + 28.) };
            let mask = gfx.layer()?;
            let (mw, mh) = (r.w.ceil() as u32, r.h.ceil() as u32);
            let mut px = Vec::with_capacity((mw * mh * 4) as usize);
            for j in 0..mh {
                for i in 0..mw {
                    let (u, v) = if vertical { (j, i) } else { (i, j) };
                    let d = if far { v as f32 + 0.5 - 28. } else { REACH - v as f32 - 0.5 };
                    let a = spill(u as f32 + 0.5 - REACH, d, length);
                    px.extend_from_slice(&[0, 0, 0, (a * 255.) as u8]);
                }
            }
            let bitmap = Bitmap::new(mw, mh, px);
            mask.paint(mw as f32, mh as f32, 1., |p| p.image(&bitmap, p.area(), 0., 1.))?;
            mask.stretch()?;
            let cast = c.CreateMaskBrush()?;
            cast.SetMask(mask.brush())?;
            cast.SetSource(&brush)?;
            let halo = sprite(r)?;
            halo.SetBrush(&cast)?;
            light.outside.Children()?.InsertAtTop(&halo)?;
        }
        root.Children()?.InsertAtBottom(&light.inside)?;
        above.Children()?.InsertAtBottom(&light.outside)?;
        Ok(Rc::new(light))
    }

    pub fn palette(&self) -> Vec<Color> {
        self.points.iter().map(|p| p.previous.get()).collect()
    }

    /// Both the rim and the outside glow share these stops. Their parent
    /// visuals already fade in with the page, so start at the stored colours.
    pub fn prime(&self, palette: &[Color]) -> Result<()> {
        for (p, &color) in self.points.iter().zip(palette) {
            p.stop.SetColor(ui_color(color))?;
            p.previous.set(color);
        }
        Ok(())
    }

    fn starting(&self) -> bool {
        self.first_sample.get().is_some_and(|t| t.elapsed() < Duration::from_millis(360))
    }

    fn set(&self, rgba: &[u8]) -> Result<()> {
        let c = self.inside.Compositor()?;
        let time = self.motion.reflection(self.starting());
        let curve = smooth_compose::glass::ease(&c)?;
        for p in &self.points {
            let color = tint(rgba, p.x, p.y, self.dark);
            let last = p.previous.get();
            let delta = (last.r - color.r).abs().max((last.g - color.g).abs()).max((last.b - color.b).abs());
            if (last.a - color.a).abs() < 0.008 && delta * color.a < 0.008 {
                continue;
            }
            let a = c.CreateColorKeyFrameAnimation()?;
            a.InsertKeyFrameWithEasingFunction(1., ui_color(color), &curve)?;
            a.SetDuration(span(time))?;
            p.stop.StartAnimation(h!("Color"), &a)?;
            p.previous.set(color);
        }
        Ok(())
    }

    fn clear(&self) {
        if self.active.replace(false) {
            let _ = self.set(&[]);
        }
    }

    pub(super) fn sample(self: &Rc<Self>, web: &ICoreWebView2) -> Result<u64> {
        if self.pending.get() {
            return Ok(SAMPLE_MS);
        }
        let mut uri = PWSTR::null();
        unsafe {
            web.Source(&mut uri)?;
        }
        if !on_music(&util::take(uri)) {
            self.clear();
            return Ok(QUIET_MS);
        }
        if self.first_sample.get().is_none() {
            self.first_sample.set(Some(Instant::now()));
        }
        let weak = Rc::downgrade(self);
        let done = ExecuteScriptCompletedHandler::create(Box::new(move |result, s| {
            let Some(light) = weak.upgrade() else { return Ok(()) };
            light.pending.set(false);
            if let Some(frame) = result.ok().and_then(|_| pixels(&s)) {
                light.active.set(true);
                if !frame.is_empty() {
                    let _ = light.set(&frame);
                }
                return Ok(());
            }
            // While the controller wakes the canvas can be unavailable for
            // a few frames. Keep the saved colours through that brief gap.
            if !light.starting() {
                light.clear();
            }
            Ok(())
        }));
        self.pending.set(true);
        let call = unsafe { web.ExecuteScript(&HSTRING::from(WAVE), &done) };
        if call.is_err() {
            self.pending.set(false);
            self.clear();
        }
        Ok(if self.starting() {
            40
        } else if self.active.get() {
            SAMPLE_MS
        } else {
            QUIET_MS
        })
    }
}

impl Drop for Reflection {
    fn drop(&mut self) {
        for v in [&self.inside, &self.outside] {
            let _ = v.Parent().and_then(|p| p.Children()).and_then(|c| c.Remove(v));
        }
    }
}

// Signed distance to a rounded edge. Blend the two neighboring lights at
// corners, with a bright bevel, a tight bloom and a longer translucent tail.
fn spill(u: f32, d: f32, length: f32) -> f32 {
    let end = 28. - u.min(length - u);
    let across = d + 28.;
    let outside = across.max(0.).hypot(end.max(0.)) - 28.;
    let corner = (across / (across + end.max(0.)).max(0.01)).clamp(0., 1.);
    let light = if outside < -2. {
        0.
    } else if outside < 0. {
        0.96
    } else {
        0.61 * (1. - outside / REACH).clamp(0., 1.).powi(2) + 0.36 * (1. - outside / 20.).clamp(0., 1.).powi(3)
    };
    light * corner
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn music_glass_spill_fades_outside_and_leaves_controls_clear() {
        let edge = |d| spill(400., d, 800.);
        assert_eq!(edge(-12.), 0.);
        assert!(edge(-1.) > edge(5.) && edge(5.) > edge(35.) && edge(35.) > edge(80.));
        assert_eq!(edge(REACH), 0.);
        assert!(spill(-20., 12., 800.) < edge(12.));
    }

    #[test]
    fn music_glass_tracks_both_color_and_position() {
        let mut pixels = vec![0; W * H * 4];
        let mut at = |x: usize, y: usize, color: [u8; 4]| pixels[(y * W + x) * 4..][..4].copy_from_slice(&color);
        for y in 1..5 {
            for x in 12..16 {
                at(x, y, [204, 20, 240, 255]);
            }
        }
        let right = tint(&pixels, 0.9, 0.0, true);
        let left = tint(&pixels, 0.05, 0.0, true);
        assert!(right.r > right.g && right.b > right.g && right.a > 0.3, "{right:?}");
        assert!(left.a < right.a * 0.25, "{left:?}");
        let mut next = pixels.clone();
        for p in next.as_chunks_mut::<4>().0 {
            p.swap(1, 2);
        }
        let changed = tint(&next, 0.9, 0.0, true);
        assert!(changed.g > changed.b);
        assert!(tint(&pixels, 0.9, 0.0, false).a < right.a);
    }

    #[test]
    fn music_glass_ignores_neutral_and_transparent_pixels() {
        for p in [[0, 0, 0, 255], [240, 240, 240, 255], [255, 0, 140, 0]] {
            let frame = p.repeat(W * H);
            assert_eq!(tint(&frame, 0.5, 0.0, true).a, 0.0);
        }
    }

    #[test]
    fn music_hover_needs_a_full_sample_and_keeps_the_same_edge_order() {
        for stale in ["null", "[]", "[1,2,3]", "bad"] {
            assert!(hover_palette(stale, true).is_none());
        }
        let mut frame = vec![0u8; 4 * W * H];
        frame[4 * (W - 1)..4 * W].copy_from_slice(&[232, 15, 127, 255]);
        let palette = hover_palette(&serde_json::to_string(&frame).unwrap(), true).unwrap();
        assert_eq!(palette.len(), 28);
        assert_eq!(palette[6], palette[21]);
        assert!(palette[6].a > palette[13].a && palette[21].a > palette[14].a);
    }

    #[test]
    fn music_glass_never_reads_the_sign_in_page() {
        assert!(on_music("https://music.yandex.ru/"));
        assert!(on_music("https://music.yandex.com/home"));
        assert!(!on_music("https://passport.yandex.ru/"));
        assert!(!on_music("https://music.yandex.ru.evil/"));
        assert!(!on_music("about:blank"));
    }
}
