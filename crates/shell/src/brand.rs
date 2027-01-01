//! The Layers mark and short, original Sound cues used by the shell.
use smooth_compose::Painter;
use smooth_core::color::{rgb, Color, Palette};
use smooth_core::{rect, Rect};
use windows::core::PCSTR;
use windows::Win32::Media::Audio::{PlaySoundA, SND_ASYNC, SND_MEMORY, SND_NODEFAULT, SND_SYSTEM};

fn layer(square: Rect, offset: f32) -> [(f32, f32); 8] {
    [(0.08, 0.44), (0.49, 0.25), (0.55, 0.25), (0.92, 0.41), (0.92, 0.46), (0.51, 0.65), (0.45, 0.65), (0.08, 0.49)].map(|(x, y)| (square.x + x * square.w, square.y + (y + offset + 0.05) * square.h))
}

pub fn start(p: &Painter, r: Rect, st: &crate::state::State, kind: smooth_core::config::StartIcon) {
    if kind == smooth_core::config::StartIcon::Prism {
        // The uploaded bitmap must leave with the UI, before thread-local teardown on Windows.
        let art = st.prism_art.get_or_init(|| {
            let px = smooth_platform::image::decode(include_bytes!("../res/start-prism.png"), 128).ok()?;
            Some(smooth_compose::Bitmap::new(px.w, px.h, px.bgra))
        });
        if let Some(b) = art {
            p.image_fit(b, r, 1.);
            return;
        }
    }
    mark(p, r.center(r.w * 0.9, r.h * 0.9), &st.pal);
}

pub fn sparkle(p: &Painter, r: Rect, index: usize) {
    let radius = r.w * if index == 1 { 0.17 } else { 0.115 };
    let star: [_; 8] = std::array::from_fn(|i| {
        let angle = i as f32 * std::f32::consts::FRAC_PI_4;
        let size = if i % 2 == 0 { radius } else { radius * 0.32 };
        (r.cx() + size * angle.cos(), r.cy() + size * angle.sin())
    });
    p.polygon(&star, if index == 1 { Color::WHITE } else { rgb(0x71edff) });
}

pub fn mark(p: &Painter, r: Rect, palette: &Palette) {
    for index in 0..3 {
        mark_layer(p, r, palette, index);
    }
}

/// The Start button paints the same mark into three independent visuals.
pub fn mark_layer(p: &Painter, r: Rect, palette: &Palette, index: usize) {
    if r.w < 21.0 {
        let color = [rgb(0x5863e9), palette.accent, rgb(0xc1dbff)][index];
        p.polygon(&layer(r, (1.0 - index as f32) * 0.23), color);
    } else {
        pane(p, r, palette, 0.65, 0.62, index);
    }
}

/// Rounded diamonds. The preview is drawn at the actual display scale, so its
/// edge highlights can react to material, tint and refraction without bitmaps.
pub fn panes(p: &Painter, r: Rect, pal: &Palette, depth: f32, tint: f32) {
    for index in 0..3 {
        pane(p, r, pal, depth, tint, index);
    }
}

fn pane(p: &Painter, r: Rect, pal: &Palette, depth: f32, tint: f32, index: usize) {
    let size = r.w.min(r.h);
    let origin = r.center(size, size);
    let large = size > 60.0;
    let tone = if pal.dark { Color::BLACK } else { Color::WHITE };
    let hue = [0x3455ff, 0xb575ff, 0x85bcff][index];
    let mid = origin.cy() + (1.0 - index as f32) * size * 0.245;
    let center = origin.cx();
    let vertices = [(0.0, -0.226), (0.54, 0.0), (0.0, 0.226), (-0.54, 0.0)];
    // A short quadratic arc at each corner, joined by long straight edges.
    let face: [_; 24] = std::array::from_fn(|i| {
        let k = i / 6;
        let t = (i % 6) as f32 * 0.2;
        let a = 0.12 * (1.0 - t).powi(2);
        let b = 0.12 * t * t;
        let coord = |v: fn((f32, f32)) -> f32| size * (a * v(vertices[(k + 3) % 4]) + (1.0 - a - b) * v(vertices[k]) + b * v(vertices[(k + 1) % 4]));
        (center + coord(|v| v.0), mid + coord(|v| v.1))
    });
    let color = rgb(hue).mix(pal.accent, 0.18).mix(tone, tint * 0.17);
    let edge = color.mix(Color::WHITE, 0.46 + depth * 0.32);
    let left = (origin.x, mid);
    let right = (origin.right(), mid);
    if large {
        let bottom = face.map(|(x, y)| (x, y + size * (0.012 + depth * 0.035)));
        let stops = [(0.0, edge), (0.12, color), (0.36, color.mix(Color::BLACK, 0.21)), (0.49, Color::WHITE), (0.57, color), (0.85, edge), (1.0, color)];
        p.glass_polygon(&bottom, &stops, left, right, edge);
    }
    let sheen = color.mix(Color::WHITE, 0.27 + depth * 0.39);
    let stops = [(0.0, edge), (0.14, sheen), (0.36, color.mix(pal.accent, 0.24)), (0.67, color), (0.94, sheen), (1.0, edge)];
    p.glass_polygon(&face, &stops, (origin.x, mid - size * 0.11), (origin.right(), mid + size * 0.11), edge.alpha(if large { 0.88 } else { 0.42 }));
    if large {
        let clear = Color::WHITE.alpha(0.0);
        let shine = [(0.0, clear), (0.28, clear), (0.46, Color::WHITE.alpha(depth * 0.29)), (0.68, clear), (1.0, clear)];
        p.glass_polygon(&face, &shine, (origin.x, mid + size * 0.23), (origin.right(), mid - size * 0.23), clear);
        let light = [(0.0, edge.alpha(0.54 * depth)), (0.26, clear), (0.56, clear), (0.94, edge.alpha(0.78 * depth)), (1.0, Color::WHITE)];
        p.glass_polygon(&face, &light, (center, mid - size * 0.20), (center, mid + size * 0.22), Color::WHITE.alpha(depth * 0.9));
        p.glow(rect(center - size * 0.34, mid + size * 0.15, size * 0.68, size * 0.14), edge.alpha(depth * 0.67));
        p.glow(rect(center - size * 0.20, mid + size * 0.188, size * 0.40, size * 0.09), Color::WHITE.alpha(depth * 0.60));
    }
}

/// Three panes settle in sequence. The highlight peaks with the chime at 1.1 s.
pub fn opening_mark(p: &Painter, area: Rect, seconds: f32) -> (Rect, f32) {
    let smooth = |start: f32, end: f32| {
        let t = ((seconds - start) / (end - start)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let pulse = smooth(0.25, 1.1) * (1.0 - smooth(1.1, 1.6));
    let size = (area.h * 0.30).min(area.w * 0.38).min(160.0);
    let logo = area.center(size, size).offset(0.0, -size * 0.22);
    p.fill_gradient(area, 28.0, &[(0.0, rgb(0x070b1a)), (0.54, rgb(0x141634)), (1.0, rgb(0x090b1c))], false);
    p.glow(logo.center(area.w * 0.94, area.h * 0.76), rgb(0x4936b6).alpha(0.23 + 0.30 * pulse));
    p.glow(logo.center(size * 2.05, size * 1.8), rgb(0x398dff).alpha(0.10 + 0.34 * pulse));
    let panes = [(0x41d6ff, 0x214dc8), (0xe595ff, 0x7044dd), (0xc1ebff, 0x758aff)];
    for (i, (left, right)) in panes.into_iter().enumerate() {
        let delay = i as f32 * 0.115;
        // Lead with vertical travel, then complete the expansion as the
        // panes lock together. Keep the specular peak on the startup cue.
        let t = ((seconds - delay) / 0.81).clamp(0., 1.);
        let arrive = 1. - (1. - t).powi(4) * (1. + 4. * t);
        let alpha = smooth(delay, 0.37 + delay);
        let side = size * (0.82 + smooth(delay + 0.04, delay + 0.71) * 0.18 + 0.016 * pulse);
        let origin = logo.center(side, side).offset(0.0, size * (1.0 - arrive) * (0.33 - i as f32 * 0.40));
        let offset = (1.0 - i as f32) * 0.23;
        let mid = origin.cy() + offset * side;
        let light = smooth(0.60 + delay, 1.30 + delay);
        let x = origin.x + side * (light * 1.6 - 0.3);
        let points = layer(origin, offset);
        let bottom = layer(origin.offset(0.0, side * 0.035), offset);
        let sides = [points[7], points[6], points[5], points[4], bottom[4], bottom[5], bottom[6], bottom[7]];
        let edge = [
            (0.0, rgb(right).alpha(0.84 * alpha)),
            (0.16, rgb(left).alpha(alpha)),
            (0.44, rgb(right).alpha(0.74 * alpha)),
            (0.48, Color::WHITE.alpha(alpha)),
            (0.62, rgb(left).alpha(alpha)),
            (1.0, rgb(right).alpha(alpha)),
        ];
        p.glass_polygon(&sides, &edge, (origin.x, mid), (origin.right(), mid), rgb(left).alpha(alpha));
        let face = [(0.0, rgb(left).alpha(alpha)), (0.34, rgb(right).mix(Color::BLACK, 0.16).alpha(0.90 * alpha)), (0.73, rgb(right).alpha(0.77 * alpha)), (1.0, rgb(left).alpha(alpha))];
        p.glass_polygon(&points, &face, (origin.x, mid), (origin.right(), mid), Color::WHITE.alpha(alpha * 0.6));
        let clear = Color::WHITE.alpha(0.0);
        let shine = [(0.0, clear), (0.41, clear), (0.50, Color::WHITE.alpha(0.58 * pulse * alpha)), (0.74, clear), (1.0, clear)];
        p.glass_polygon(&points, &shine, (x - side * 0.5, mid - side * 0.2), (x + side * 0.5, mid + side * 0.2), Color::WHITE.alpha(alpha * pulse * 0.45));
        let (x, y) = points[6];
        p.glow(rect(x - side * 0.36, y - 4.0, side * 0.72, 8.0), rgb(0xd0eeff).alpha(pulse * 0.49));
    }
    let name = smooth(0.46, 1.0);
    let wordmark = rect(area.x, logo.bottom() + size * 0.10 + 9.0 * (1.0 - name).powi(2), area.w, size * 0.36);
    (wordmark, name)
}

pub enum Cue {
    Start,
    Welcome,
    Snap,
    Tap,
    Ready,
}

pub fn play(cue: Cue) {
    let audio: &'static [u8] = match cue {
        Cue::Start => include_bytes!("../res/startup.wav"),
        Cue::Welcome => include_bytes!("../res/welcome.wav"),
        Cue::Snap => include_bytes!("../res/snap.wav"),
        Cue::Tap => include_bytes!("../res/tap.wav"),
        Cue::Ready => include_bytes!("../res/ready.wav"),
    };
    // Playback is asynchronous. SND_MEMORY keeps reading these static bytes.
    unsafe {
        let _ = PlaySoundA(PCSTR(audio.as_ptr()), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT | SND_SYSTEM);
    }
}

pub fn stop() {
    unsafe {
        let _ = PlaySoundA(PCSTR::null(), None, Default::default());
    }
}

pub const HERO: Color = rgb(0x101226);
