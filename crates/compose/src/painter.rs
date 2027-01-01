//! A small vocabulary for drawing interface: rounded boxes, text, icons, rings, charts.
//! All coordinates are device-independent pixels.
use crate::gfx::Gfx;
use crate::liquid::Preview;
use smooth_shapes::color::{Color, Palette};
use smooth_shapes::{rect, Rect};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use windows::core::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows_numerics::{Matrix3x2, Vector2};

const ICONS: &str = "Segoe Fluent Icons";
const ICONS_FALLBACK: &str = "Segoe MDL2 Assets";
pub const INTER: &[u8] = include_bytes!("../fonts/InterVariable.ttf");
const ONEST: &[u8] = include_bytes!("../fonts/OnestVariable.ttf");

/// A private DirectWrite collection keeps the bundled face local to Smooth.
struct BundledFonts {
    factory: IDWriteFactory6,
    collection: IDWriteFontCollection2,
    loader: IDWriteInMemoryFontFileLoader,
}

// DirectWrite can open the font lazily when it needs the first glyph.
impl Drop for BundledFonts {
    fn drop(&mut self) {
        let _ = unsafe { self.factory.UnregisterFontFileLoader(&self.loader) };
    }
}

impl BundledFonts {
    fn new(dwrite: &IDWriteFactory) -> Result<Self> {
        unsafe {
            let factory = dwrite.cast::<IDWriteFactory6>()?;
            let loader = factory.CreateInMemoryFontFileLoader()?;
            dwrite.RegisterFontFileLoader(&loader)?;
            // The font bytes live for the lifetime of the executable.
            let result = (|| {
                let set = factory.CreateFontSetBuilder()?;
                for bytes in [ONEST, INTER] {
                    let file = loader.CreateInMemoryFontFileReference(dwrite, bytes.as_ptr().cast(), bytes.len() as u32, None::<&IUnknown>)?;
                    IDWriteFontSetBuilder1::AddFontFile(&set, &file)?;
                }
                let collection = factory.CreateFontCollectionFromFontSet(&set.CreateFontSet()?, DWRITE_FONT_FAMILY_MODEL_TYPOGRAPHIC)?;
                Ok(Self { factory, collection, loader: loader.clone() })
            })();
            if result.is_err() {
                dwrite.UnregisterFontFileLoader(&loader)?;
            }
            result
        }
    }

    fn format(&self, name: &HSTRING, size: f32, weight: u16) -> Result<IDWriteTextFormat> {
        if name == "Onest" {
            // Same weights for measuring and painting, including text on buttons.
            let value = match weight {
                400 => 500.,
                500 => 600.,
                600 if size >= 18. => 780.,
                600 => 700.,
                _ => weight as f32,
            };
            let axes = [DWRITE_FONT_AXIS_VALUE { axisTag: DWRITE_FONT_AXIS_TAG_WEIGHT, value }];
            return unsafe { self.factory.CreateTextFormat(name, &self.collection, &axes, size, w!(""))?.cast() };
        }
        let weight = match weight {
            400 => 445.,
            500 => 540.,
            600 => 635.,
            _ => weight as f32,
        };
        let axes = [DWRITE_FONT_AXIS_VALUE { axisTag: DWRITE_FONT_AXIS_TAG_WEIGHT, value: weight }, DWRITE_FONT_AXIS_VALUE { axisTag: DWRITE_FONT_AXIS_TAG_OPTICAL_SIZE, value: size.clamp(14., 32.) }];
        unsafe { self.factory.CreateTextFormat(w!("Inter"), &self.collection, &axes, size, w!(""))?.cast() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStyle {
    pub size: f32,
    pub weight: u16,
    pub align: Align,
    pub color: Color,
    /// Break into lines instead of ending with an ellipsis.
    pub wrap: bool,
}

type Key = (u32, u16, Align, bool, bool);

/// Fonts; the same for every device.
pub struct Shared {
    dwrite: IDWriteFactory,
    formats: RefCell<HashMap<Key, IDWriteTextFormat>>,
    bundled: Option<BundledFonts>,
    family: RefCell<(HSTRING, HSTRING)>,
    round: ID2D1StrokeStyle,
    /// Figures of equal width, so clocks and percentages do not wobble.
    tabular: IDWriteTypography,
    widths: RefCell<Widths>,
}

/// Group by style so a hit borrows the caller's text, including wrapped hints.
type MeasureStyle = (u32, u16, Option<u32>);
#[derive(Default)]
struct Widths {
    by_style: HashMap<MeasureStyle, HashMap<String, (f32, f32)>>,
    count: usize,
}

impl Widths {
    fn len(&self) -> usize {
        self.count
    }

    fn clear(&mut self) {
        self.by_style.clear();
        self.count = 0;
    }

    fn insert(&mut self, style: MeasureStyle, text: &str, metrics: (f32, f32)) {
        // Do not retain large clipboard entries or unbounded streams of changing labels.
        if text.len() > 512 {
            return;
        }
        if self.len() >= 2000 {
            self.clear();
        }
        self.by_style.entry(style).or_default().insert(text.into(), metrics);
        self.count += 1;
    }
}

#[test]
fn perf_wrapped_metrics_reuse_exact_width_and_respect_font_changes() -> Result<()> {
    let fonts = Gfx::fonts()?;
    let text = "Показать только значки приложений на панели задач";
    let short = fonts.measure(text, 13., 400, Some(110.));
    for _ in 0..10 {
        assert_eq!(fonts.measure(text, 13., 400, Some(110.)), short);
    }
    assert_eq!(fonts.widths.borrow().len(), 1);
    assert!(fonts.measure(text, 13., 400, Some(530.)).1 < short.1);
    assert!(fonts.measure(text, 13., 400, None).0 > short.0);
    assert_eq!(fonts.widths.borrow().len(), 3);
    fonts.set_family("Segoe UI");
    assert_eq!(fonts.widths.borrow().len(), 0);
    Ok(())
}

#[test]
fn default_ui_uses_bold_onest_and_respects_custom_fonts() -> Result<()> {
    let fonts = Gfx::fonts()?;
    assert_eq!(fonts.family.borrow().0, "Onest");
    let title = fonts.format(20.0, 600, Align::Left, false, false)?;
    let variable = title.cast::<IDWriteTextFormat3>()?;
    let mut axes = vec![DWRITE_FONT_AXIS_VALUE::default(); unsafe { variable.GetFontAxisValueCount() } as usize];
    unsafe { variable.GetFontAxisValues(&mut axes)? };
    assert!(axes.iter().any(|a| a.axisTag == DWRITE_FONT_AXIS_TAG_WEIGHT && a.value >= 700.));
    assert!(fonts.measure("Раскладка", 13.0, 600, None).0 > 30.0);
    fonts.set_family("Segoe UI");
    assert_eq!(fonts.family.borrow().0, "Segoe UI");
    Ok(())
}

impl Shared {
    pub(crate) fn new(factory: &ID2D1Factory1) -> Result<Self> {
        unsafe {
            let cap = D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, lineJoin: D2D1_LINE_JOIN_ROUND, miterLimit: 1.0, ..Default::default() };
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let tabular = dwrite.CreateTypography()?;
            tabular.AddFontFeature(DWRITE_FONT_FEATURE { nameTag: DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES, parameter: 1 })?;
            let shared = Self {
                bundled: BundledFonts::new(&dwrite).ok(),
                dwrite,
                tabular,
                widths: Default::default(),
                formats: Default::default(),
                family: RefCell::new(("Segoe UI Variable Text".into(), "Segoe UI Variable Display".into())),
                round: factory.cast::<ID2D1Factory>()?.CreateStrokeStyle(&cap, None)?,
            };
            shared.set_family("");
            Ok(shared)
        }
    }
    /// An explicit preference takes precedence over the bundled default.
    pub fn set_family(&self, name: &str) {
        let name = name.trim();
        let family = if !name.is_empty() && self.has_family(name) {
            (name, name)
        } else if self.bundled.is_some() {
            ("Onest", "Onest")
        } else if self.has_family("SF Pro Text") && self.has_family("SF Pro Display") {
            ("SF Pro Text", "SF Pro Display")
        } else if self.has_family("SF Pro") {
            ("SF Pro", "SF Pro")
        } else {
            ("Segoe UI Variable Text", "Segoe UI Variable Display")
        };
        *self.family.borrow_mut() = (family.0.into(), family.1.into());
        self.formats.borrow_mut().clear();
        self.widths.borrow_mut().clear();
    }
    pub fn has_family(&self, name: &str) -> bool {
        if self.bundled.is_some() && matches!(name, "Onest" | "Inter") {
            return true;
        }
        unsafe {
            let mut c = None;
            let (mut i, mut ok) = (0, BOOL(0));
            self.dwrite.GetSystemFontCollection(&mut c, false).is_ok() && c.is_some_and(|c: IDWriteFontCollection| c.FindFamilyName(&HSTRING::from(name), &mut i, &mut ok).is_ok()) && ok.as_bool()
        }
    }
    fn format(&self, size: f32, weight: u16, align: Align, wrap: bool, icon: bool) -> Result<IDWriteTextFormat> {
        let key = ((size * 100.0) as u32, weight, align, wrap, icon);
        if let Some(f) = self.formats.borrow().get(&key) {
            return Ok(f.clone());
        }
        unsafe {
            let fam = self.family.borrow();
            let name = if icon {
                HSTRING::from(if self.has_family(ICONS) { ICONS } else { ICONS_FALLBACK })
            } else if size >= 18.0 {
                fam.1.clone()
            } else {
                fam.0.clone()
            };
            let f = match &self.bundled {
                Some(fonts) if name == "Onest" || name == "Inter" => fonts.format(&name, size, weight)?,
                _ => self.dwrite.CreateTextFormat(&name, None, DWRITE_FONT_WEIGHT(weight as i32), DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!(""))?,
            };
            f.SetTextAlignment(match align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })?;
            f.SetParagraphAlignment(if wrap { DWRITE_PARAGRAPH_ALIGNMENT_NEAR } else { DWRITE_PARAGRAPH_ALIGNMENT_CENTER })?;
            f.SetWordWrapping(if wrap { DWRITE_WORD_WRAPPING_WRAP } else { DWRITE_WORD_WRAPPING_NO_WRAP })?;
            if !icon {
                let dots = self.dwrite.CreateEllipsisTrimmingSign(&f)?;
                f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() }, &dots)?;
            }
            self.formats.borrow_mut().insert(key, f.clone());
            Ok(f)
        }
    }
    fn layout(&self, text: &str, size: f32, weight: u16, wrap: Option<f32>) -> Result<IDWriteTextLayout> {
        unsafe {
            let f = self.format(size, weight, Align::Left, wrap.is_some(), false)?;
            let l = self.dwrite.CreateTextLayout(&text.encode_utf16().collect::<Vec<_>>(), &f, wrap.unwrap_or(1e5), 1e5)?;
            l.SetTypography(&self.tabular, DWRITE_TEXT_RANGE { startPosition: 0, length: u32::MAX })?;
            Ok(l)
        }
    }
    /// Width and height of one line, or of a wrapped paragraph.
    pub fn measure(&self, text: &str, size: f32, weight: u16, wrap: Option<f32>) -> (f32, f32) {
        let key = (size.to_bits(), weight, wrap.map(f32::to_bits));
        if let Some(m) = self.widths.borrow().by_style.get(&key).and_then(|values| values.get(text)) {
            return *m;
        }
        let mut m = DWRITE_TEXT_METRICS::default();
        let Ok(()) = self.layout(text, size, weight, wrap).and_then(|l| unsafe { l.GetMetrics(&mut m) }) else { return (0.0, 0.0) };
        let out = (m.widthIncludingTrailingWhitespace, m.height);
        self.widths.borrow_mut().insert(key, text, out);
        out
    }
    /// Which character is at `x`.
    pub fn char_at(&self, text: &str, size: f32, weight: u16, x: f32) -> usize {
        unsafe {
            let (mut trail, mut inside, mut m) = (BOOL(0), BOOL(0), DWRITE_HIT_TEST_METRICS::default());
            let Ok(l) = self.layout(text, size, weight, None) else { return 0 };
            if l.HitTestPoint(x, 1.0, &mut trail, &mut inside, &mut m).is_err() {
                return 0;
            }
            let u16s = m.textPosition as usize + if trail.as_bool() { m.length as usize } else { 0 };
            let mut n = 0;
            text.chars()
                .take_while(|c| {
                    n += c.len_utf16();
                    n <= u16s
                })
                .count()
        }
    }
}

/// An image in main memory; uploaded once per device.
pub struct Bitmap {
    pub w: u32,
    pub h: u32,
    /// Premultiplied BGRA.
    pub bgra: Vec<u8>,
    gpu: RefCell<Option<(u64, ID2D1Bitmap1)>>,
}

impl Bitmap {
    pub fn new(w: u32, h: u32, bgra: Vec<u8>) -> Rc<Bitmap> {
        assert_eq!(bgra.len(), (w * h * 4) as usize);
        Rc::new(Bitmap { w, h, bgra, gpu: RefCell::new(None) })
    }
}

pub struct Painter<'a> {
    dc: &'a ID2D1DeviceContext,
    gfx: &'a Gfx,
    base: Matrix3x2,
    pub scale: f32,
    pub size: (f32, f32),
    /// What can be seen of the area; anything outside is not worth drawing.
    seen: Rect,
    clips: Vec<Rect>,
}

fn c(v: Color) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: v.r, g: v.g, b: v.b, a: v.a }
}
fn r(v: Rect) -> D2D_RECT_F {
    D2D_RECT_F { left: v.x, top: v.y, right: v.right(), bottom: v.bottom() }
}
fn v2(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

impl<'a> Painter<'a> {
    pub(crate) fn new(dc: &'a ID2D1DeviceContext, gfx: &'a Gfx, base: Matrix3x2, scale: f32, size: (f32, f32)) -> Self {
        unsafe {
            dc.SetTransform(&base);
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        }
        Self { dc, gfx, base, scale, size, seen: rect(0.0, 0.0, size.0, size.1), clips: vec![] }
    }
    pub fn shared(&self) -> &'a Shared {
        &self.gfx.shared
    }
    pub fn area(&self) -> Rect {
        rect(0.0, 0.0, self.size.0, self.size.1)
    }
    /// Whether any of `a` shows.
    pub fn sees(&self, a: Rect) -> bool {
        a.x < self.seen.right() && a.right() > self.seen.x && a.y < self.seen.bottom() && a.bottom() > self.seen.y
    }
    fn brush(&self, col: Color) -> Option<ID2D1SolidColorBrush> {
        unsafe { self.dc.CreateSolidColorBrush(&c(col), None).ok() }
    }
    fn gradient_stops(&self, stops: &[(f32, Color)]) -> Option<ID2D1GradientStopCollection> {
        let s: Vec<_> = stops.iter().map(|s| D2D1_GRADIENT_STOP { position: s.0, color: c(s.1) }).collect();
        unsafe { self.dc.cast::<ID2D1RenderTarget>().ok()?.CreateGradientStopCollection(&s, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).ok() }
    }
    fn gradient(&self, stops: &[(f32, Color)], a: (f32, f32), b: (f32, f32)) -> Option<ID2D1LinearGradientBrush> {
        unsafe {
            let col = self.gradient_stops(stops)?;
            self.dc.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: v2(a.0, a.1), endPoint: v2(b.0, b.1) }, None, &col).ok()
        }
    }
    pub fn glow(&self, a: Rect, color: Color) {
        if color.a <= 0.0 || a.w <= 0.0 || a.h <= 0.0 || !self.sees(a) {
            return;
        }
        let Some(stops) = self.gradient_stops(&[(0.0, color), (0.46, color.alpha(color.a * 0.42)), (1.0, color.alpha(0.0))]) else { return };
        let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES { center: v2(a.cx(), a.cy()), gradientOriginOffset: v2(0.0, 0.0), radiusX: a.w * 0.5, radiusY: a.h * 0.5 };
        unsafe {
            if let Ok(brush) = self.dc.CreateRadialGradientBrush(&props, None, &stops) {
                self.dc.FillRectangle(&r(a), &brush);
            }
        }
    }
    pub fn fill(&self, a: Rect, radius: f32, col: Color) {
        if col.a <= 0.0 || a.w <= 0.0 || a.h <= 0.0 || !self.sees(a) {
            return;
        }
        let q = radius.min(a.w / 2.0).min(a.h / 2.0);
        if let Some(b) = self.brush(col) {
            unsafe { self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r(a), radiusX: q, radiusY: q }, &b) }
        }
    }
    pub fn fill_gradient(&self, a: Rect, radius: f32, stops: &[(f32, Color)], horizontal: bool) {
        // Scrolling lists still lay out every control. Allocate Direct2D
        // gradient stops and brushes only for the visible strip.
        if a.w <= 0.0 || a.h <= 0.0 || !self.sees(a) {
            return;
        }
        let q = radius.min(a.w / 2.0).min(a.h / 2.0);
        let end = if horizontal { (a.right(), a.y) } else { (a.x, a.bottom()) };
        if let Some(b) = self.gradient(stops, (a.x, a.y), end) {
            unsafe { self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r(a), radiusX: q, radiusY: q }, &b) }
        }
    }
    pub fn stroke(&self, a: Rect, radius: f32, width: f32, col: Color) {
        if col.a <= 0.0 || a.w <= 0.0 || a.h <= 0.0 || !self.sees(a) {
            return;
        }
        let a = a.inset(width / 2.0, width / 2.0);
        let q = (radius - width / 2.0).max(0.0).min(a.w / 2.0).min(a.h / 2.0);
        if let Some(b) = self.brush(col) {
            unsafe { self.dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r(a), radiusX: q, radiusY: q }, &b, width, None) }
        }
    }
    pub fn circle(&self, x: f32, y: f32, radius: f32, col: Color) {
        if col.a <= 0.0 || radius <= 0.0 || !self.sees(rect(x - radius, y - radius, 2.0 * radius, 2.0 * radius)) {
            return;
        }
        if let Some(b) = self.brush(col) {
            unsafe { self.dc.FillEllipse(&D2D1_ELLIPSE { point: v2(x, y), radiusX: radius, radiusY: radius }, &b) }
        }
    }
    fn path(&self, build: impl FnOnce(&ID2D1GeometrySink)) -> Option<ID2D1PathGeometry1> {
        unsafe {
            let g = self.gfx.factory.CreatePathGeometry().ok()?;
            let s = g.Open().ok()?;
            build(&s);
            s.Close().ok()?;
            Some(g)
        }
    }
    fn polygon_path(&self, points: &[(f32, f32)]) -> Option<ID2D1PathGeometry1> {
        let (&(x, y), rest) = points.split_first()?;
        self.path(|s| unsafe {
            s.BeginFigure(v2(x, y), D2D1_FIGURE_BEGIN_FILLED);
            for &(x, y) in rest {
                s.AddLine(v2(x, y));
            }
            s.EndFigure(D2D1_FIGURE_END_CLOSED);
        })
    }
    pub fn polygon(&self, points: &[(f32, f32)], col: Color) {
        if let (Some(g), Some(b)) = (self.polygon_path(points), self.brush(col)) {
            unsafe { self.dc.FillGeometry(&g, &b, None) }
        }
    }
    pub fn glass_polygon(&self, points: &[(f32, f32)], stops: &[(f32, Color)], from: (f32, f32), to: (f32, f32), rim: Color) {
        if let (Some(g), Some(b), Some(edge)) = (self.polygon_path(points), self.gradient(stops, from, to), self.brush(rim)) {
            unsafe {
                self.dc.FillGeometry(&g, &b, None);
                self.dc.DrawGeometry(&g, &edge, 1.0, &self.gfx.shared.round);
            }
        }
    }
    /// An arc from twelve o'clock, clockwise; `from` and `to` in 0..=1.
    #[allow(clippy::too_many_arguments)]
    pub fn arc(&self, x: f32, y: f32, radius: f32, width: f32, from: f32, to: f32, col: Color) {
        let len = (to - from).clamp(0.0, 1.0);
        if len <= 0.002 {
            return;
        }
        if len >= 0.999 {
            if let Some(b) = self.brush(col) {
                unsafe { self.dc.DrawEllipse(&D2D1_ELLIPSE { point: v2(x, y), radiusX: radius, radiusY: radius }, &b, width, None) }
            }
            return;
        }
        let at = |t: f32| {
            let (s, c) = (t * std::f32::consts::TAU).sin_cos();
            v2(x + radius * s, y - radius * c)
        };
        let g = self.path(|s| unsafe {
            s.BeginFigure(at(from), D2D1_FIGURE_BEGIN_HOLLOW);
            s.AddArc(&D2D1_ARC_SEGMENT {
                point: at(from + len),
                size: D2D_SIZE_F { width: radius, height: radius },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: if len > 0.5 { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
            });
            s.EndFigure(D2D1_FIGURE_END_OPEN);
        });
        if let (Some(g), Some(b)) = (g, self.brush(col)) {
            unsafe { self.dc.DrawGeometry(&g, &b, width, &self.gfx.shared.round) }
        }
    }
    #[allow(clippy::too_many_arguments)]
    pub fn ring(&self, x: f32, y: f32, radius: f32, width: f32, value: f32, col: Color, track: Color) {
        self.arc(x, y, radius, width, 0.0, 1.0, track);
        self.arc(x, y, radius, width, 0.0, value.clamp(0.0, 1.0), col);
    }
    /// A smooth line through `values` (0..=1, left to right), optionally with a soft fill below.
    pub fn chart(&self, a: Rect, values: &[f32], width: f32, col: Color, fill: bool) {
        if values.len() < 2 {
            return;
        }
        let step = a.w / (values.len() - 1) as f32;
        let p = |i: usize| (a.x + i as f32 * step, a.bottom() - values[i].clamp(0.0, 1.0) * a.h);
        let curve = |s: &ID2D1GeometrySink| unsafe {
            for i in 1..values.len() {
                let (p0, p1) = (p(i - 1), p(i));
                let mx = (p0.0 + p1.0) / 2.0;
                s.AddBezier(&D2D1_BEZIER_SEGMENT { point1: v2(mx, p0.1), point2: v2(mx, p1.1), point3: v2(p1.0, p1.1) });
            }
        };
        if fill {
            let g = self.path(|s| unsafe {
                s.BeginFigure(v2(a.x, a.bottom()), D2D1_FIGURE_BEGIN_FILLED);
                s.AddLine(v2(p(0).0, p(0).1));
                curve(s);
                s.AddLine(v2(a.right(), a.bottom()));
                s.EndFigure(D2D1_FIGURE_END_CLOSED);
            });
            if let (Some(g), Some(b)) = (g, self.gradient(&[(0.0, col.alpha(col.a * 0.35)), (1.0, col.alpha(0.0))], (a.x, a.y), (a.x, a.bottom()))) {
                unsafe { self.dc.FillGeometry(&g, &b, None) }
            }
        }
        let g = self.path(|s| unsafe {
            s.BeginFigure(v2(p(0).0, p(0).1), D2D1_FIGURE_BEGIN_HOLLOW);
            curve(s);
            s.EndFigure(D2D1_FIGURE_END_OPEN);
        });
        if let (Some(g), Some(b)) = (g, self.brush(col)) {
            unsafe { self.dc.DrawGeometry(&g, &b, width, &self.gfx.shared.round) }
        }
    }
    /// One line, vertically centred in `a`, ending with an ellipsis when it does not fit.
    pub fn text(&self, s: &str, a: Rect, t: TextStyle) {
        if s.is_empty() || a.w <= 0.0 || !self.sees(a) {
            return;
        }
        let Some(b) = self.brush(t.color) else { return };
        unsafe {
            let sh = &self.gfx.shared;
            let Ok(f) = sh.format(t.size, t.weight, t.align, t.wrap, false) else { return };
            let utf: Vec<u16> = s.encode_utf16().collect();
            let Ok(l) = sh.dwrite.CreateTextLayout(&utf, &f, a.w, a.h) else { return };
            let _ = l.SetTypography(&sh.tabular, DWRITE_TEXT_RANGE { startPosition: 0, length: utf.len() as u32 });
            self.dc.DrawTextLayout(v2(a.x, a.y), &l, &b, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT | D2D1_DRAW_TEXT_OPTIONS_CLIP);
        }
    }
    pub fn measure(&self, s: &str, size: f32, weight: u16) -> f32 {
        self.gfx.shared.measure(s, size, weight, None).0
    }
    /// How high the text gets when it is broken into lines of this width.
    pub fn height(&self, s: &str, size: f32, weight: u16, w: f32) -> f32 {
        self.gfx.shared.measure(s, size, weight, Some(w)).1
    }
    /// A glyph from the system icon font, centred in `a`.
    pub fn icon(&self, glyph: char, a: Rect, size: f32, col: Color) {
        if !self.sees(a) {
            return;
        }
        let Some(b) = self.brush(col) else { return };
        unsafe {
            let Ok(f) = self.gfx.shared.format(size, 400, Align::Center, false, true) else { return };
            let mut buf = [0u16; 2];
            let grow = a.inset(-size, -size);
            self.dc.DrawText(glyph.encode_utf16(&mut buf), &f, &r(grow), &b, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
        }
    }
    fn upload(&self, b: &Bitmap) -> Option<ID2D1Bitmap1> {
        let gen = self.gfx.generation();
        if let Some((g, x)) = b.gpu.borrow().as_ref() {
            if *g == gen {
                return Some(x.clone());
            }
        }
        let made = unsafe {
            self.dc.CreateBitmap(
                D2D_SIZE_U { width: b.w, height: b.h },
                Some(b.bgra.as_ptr() as _),
                b.w * 4,
                &D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                    dpiX: 96.0,
                    dpiY: 96.0,
                    ..Default::default()
                },
            )
        }
        .ok()?;
        *b.gpu.borrow_mut() = Some((gen, made.clone()));
        Some(made)
    }
    /// The image covering `a` (cropped, never stretched), with rounded corners.
    pub fn image(&self, b: &Bitmap, a: Rect, radius: f32, opacity: f32) {
        if !self.sees(a) {
            return;
        }
        let Some(img) = self.upload(b) else { return };
        let k = (a.w / b.w as f32).max(a.h / b.h as f32);
        let (w, h) = (b.w as f32 * k, b.h as f32 * k);
        let m = Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: a.cx() - w / 2.0, M32: a.cy() - h / 2.0 };
        let _ = self.bitmap_fill(&img, a, radius, opacity, m);
    }

    fn bitmap_fill(&self, image: &ID2D1Bitmap1, a: Rect, radius: f32, opacity: f32, transform: Matrix3x2) -> Result<()> {
        unsafe {
            let props = D2D1_BITMAP_BRUSH_PROPERTIES1 { extendModeX: D2D1_EXTEND_MODE_CLAMP, extendModeY: D2D1_EXTEND_MODE_CLAMP, interpolationMode: D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC };
            let bp = D2D1_BRUSH_PROPERTIES { opacity, transform };
            let br = self.dc.CreateBitmapBrush(image, Some(&props), Some(&bp))?;
            self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r(a), radiusX: radius, radiusY: radius }, &br);
            Ok(())
        }
    }

    /// Render just the strip behind the example taskbar, in the view's coordinates.
    /// Both Direct2D and the shader use the same texture without a CPU round trip.
    pub fn liquid_preview(&self, area: Rect, draw: impl FnOnce(&Painter)) -> Result<Preview> {
        let scale = self.scale;
        Preview::new(self.gfx.preview_gpu()?, area, scale, |surface| unsafe {
            let dc = self.dc.GetDevice()?.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: 96.,
                dpiY: 96.,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET,
                ..Default::default()
            };
            let target = dc.CreateBitmapFromDxgiSurface(surface, Some(&props))?;
            dc.SetTarget(&target);
            dc.BeginDraw();
            dc.Clear(None);
            let base = Matrix3x2 { M11: scale, M12: 0., M21: 0., M22: scale, M31: -area.x * scale, M32: -area.y * scale };
            let mut view = Painter::new(&dc, self.gfx, base, scale, self.size);
            view.seen = area;
            draw(&view);
            dc.EndDraw(None, None)
        })
    }

    pub fn preview_lens(&self, preview: &Preview, area: Rect, radius: f32, palette: &Palette, strength: f32) -> Result<()> {
        let ray = self.gfx.ray_preview(palette.optics.rtx && strength > 0.).and_then(|gpu| preview.ray_bitmap(&gpu, area, radius, palette, strength).ok()).and_then(|image| self.upload(&image));
        let bitmap = match ray {
            Some(bitmap) => bitmap,
            None => {
                let surface = preview.lens(area, radius, palette, strength)?;
                unsafe { self.dc.CreateBitmapFromDxgiSurface(&surface, None)? }
            }
        };
        let size = unsafe { bitmap.GetPixelSize() };
        let m = Matrix3x2 { M11: area.w / size.width as f32, M12: 0., M21: 0., M22: area.h / size.height as f32, M31: area.x, M32: area.y };
        self.bitmap_fill(&bitmap, area, radius, 1., m)
    }
    /// The whole image inside `a`, keeping its shape.
    pub fn image_fit(&self, b: &Bitmap, a: Rect, opacity: f32) {
        if !self.sees(a) {
            return;
        }
        let Some(img) = self.upload(b) else { return };
        let k = (a.w / b.w as f32).min(a.h / b.h as f32);
        let to = r(a.center(b.w as f32 * k, b.h as f32 * k));
        unsafe { self.dc.DrawBitmap(&img, Some(&to), opacity, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None) }
    }
    /// Draw inside `r` as if it were a painter of its own.
    pub fn inner(&mut self, r: Rect, draw: impl FnOnce(&mut Painter)) {
        self.scaled_inner(r, 1., draw);
    }

    /// Fit a view into a preview, keeping its own logical coordinates.
    pub fn scaled_inner(&mut self, r: Rect, zoom: f32, draw: impl FnOnce(&mut Painter)) {
        let scale = self.scale * zoom;
        let base = Matrix3x2 { M11: scale, M22: scale, M31: self.base.M31 + r.x * self.scale, M32: self.base.M32 + r.y * self.scale, ..self.base };
        let mut p = Painter::new(self.dc, self.gfx, base, scale, (r.w / zoom, r.h / zoom));
        // Things may stick out of `r`, so only the outer limits count.
        p.seen = self.seen.offset(-r.x, -r.y).scale(1. / zoom);
        draw(&mut p);
        drop(p);
        unsafe { self.dc.SetTransform(&self.base) }
    }
    /// Fade a complete view as a unit, including its overlapping elements.
    pub fn opacity(&mut self, opacity: f32, mask: Option<(Rect, f32)>, draw: impl FnOnce(&mut Painter) -> Result<()>) -> Result<()> {
        if opacity >= 1.0 && mask.is_none() {
            return draw(self);
        }
        let mut params = D2D1_LAYER_PARAMETERS1 { contentBounds: r(self.seen), opacity, ..Default::default() };
        if let Some((area, radius)) = mask {
            let shape = D2D1_ROUNDED_RECT { rect: r(area), radiusX: radius, radiusY: radius };
            let geometry = unsafe { self.gfx.factory.CreateRoundedRectangleGeometry(&shape)? };
            params.geometricMask = std::mem::ManuallyDrop::new(Some(geometry.cast()?));
            params.maskTransform = Matrix3x2 { M11: 1., M22: 1., ..Default::default() };
        }
        unsafe { self.dc.PushLayer(&params, None) };
        let result = draw(self);
        unsafe {
            self.dc.PopLayer();
            std::mem::ManuallyDrop::drop(&mut params.geometricMask);
        }
        result
    }
    pub fn clip(&mut self, a: Rect) {
        unsafe { self.dc.PushAxisAlignedClip(&r(a), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) }
        self.clips.push(self.seen);
        let s = self.seen;
        let (x, y) = (s.x.max(a.x), s.y.max(a.y));
        self.seen = rect(x, y, (s.right().min(a.right()) - x).max(0.0), (s.bottom().min(a.bottom()) - y).max(0.0));
    }
    pub fn unclip(&mut self) {
        if let Some(s) = self.clips.pop() {
            self.seen = s;
            unsafe { self.dc.PopAxisAlignedClip() }
        }
    }
    /// Black pixels of a rounded, blurred box: the shadow texture.
    pub(crate) fn raw(&self, w: u32, h: u32, bgra: &[u8]) {
        let b = Bitmap { w, h, bgra: bgra.to_vec(), gpu: RefCell::new(None) };
        if let Some(img) = self.upload(&b) {
            unsafe { self.dc.DrawBitmap(&img, Some(&r(rect(0.0, 0.0, w as f32 / self.scale, h as f32 / self.scale))), 1.0, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None, None) }
        }
    }
}

impl Drop for Painter<'_> {
    fn drop(&mut self) {
        while !self.clips.is_empty() {
            self.unclip();
        }
    }
}
