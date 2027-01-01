use super::*;
use crate::{Backdrop, GlassStyle};
use smooth_shapes::color::rgb;

#[test]
fn resource_trim_releases_only_the_setup_preview_pipeline() -> Result<()> {
    let _queue = crate::test_dispatcher()?;
    let gfx = Gfx::new()?;
    let weak = Rc::downgrade(&gfx.preview_gpu()?);
    assert!(weak.upgrade().is_some(), "reuse the preview while settings are open");
    gfx.trim();
    assert!(weak.upgrade().is_none(), "closed settings retained the preview device resources");
    let _again = gfx.preview_gpu()?;
    Ok(())
}

// Keep the samples in logical pixels so the same scene exercises the shader at
// several display densities. The surrounding 32 DIPs are also present in a live crop.
struct Bench(Gpu);

struct Sample<'a> {
    gpu: &'a Gpu,
    wall: Texture,
    scale: f32,
    shape: Shape,
}

impl Sample<'_> {
    fn render(&self, palette: &Palette, strength: f32, pointer: Option<(f32, f32)>) -> Result<Rc<Bitmap>> {
        let scene = Scene { gpu: self.gpu, source: &self.wall, scale: self.scale, palette, revision: 1, pointer, strength, joins: Default::default() };
        self.gpu.preview(&scene, self.shape)
    }
}

impl Bench {
    fn new() -> Result<Self> {
        // Exercise the same HLSL on the software adapter without creating a
        // new WinRT dispatcher/compositor for every optical measurement.
        Ok(Self(Gpu::on_device(Gpu::device(D3D_DRIVER_TYPE_WARP)?, None)?))
    }

    fn pill(&self, scale: f32, surface: impl Fn(f32, f32) -> u32) -> Result<Sample<'_>> {
        self.sample(scale, 48., 24., surface)
    }

    fn sample(&self, scale: f32, height: f32, radius: f32, surface: impl Fn(f32, f32) -> u32) -> Result<Sample<'_>> {
        let (w, h) = ((304. * scale) as u32, ((height + 64.) * scale) as u32);
        let mut pixels = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                let c = surface((x as f32 + 0.5) / scale - 32., (y as f32 + 0.5) / scale - 32.);
                pixels.extend_from_slice(&(0xff000000 | c).to_le_bytes());
            }
        }
        let wall = self.0.upload(&Bitmap::new(w, h, pixels), rect(0., 0., w as f32, h as f32))?;
        let shape = Shape { rect: rect(32., 32., 240., height).scale(scale), radius: radius * scale };
        Ok(Sample { gpu: &self.0, wall, scale, shape })
    }
}

fn pixel(image: &Bitmap, x: u32, y: u32) -> smooth_shapes::color::Color {
    let i = ((y * image.w + x) * 4) as usize;
    rgb(u32::from_le_bytes(image.bgra[i..i + 4].try_into().unwrap()))
}

#[test]
fn smooth_preset_has_its_own_blur_and_fringe() -> Result<()> {
    let bench = Bench::new()?;
    let sample = bench.sample(1., 192., 26., |_, y| if (y / 10.).floor() as i32 & 1 == 0 { 0xeeeeee } else { 0x303030 })?;
    let mut palette = Palette::new(true, rgb(0x4477ff), 0.62);
    let layers = sample.render(&palette, 0.65, None)?;

    palette.optics.smooth = true;
    let smooth = sample.render(&palette, 0.65, None)?;
    assert_ne!(layers.bgra, smooth.bgra);
    assert!(layers.bgra.as_chunks::<4>().0.iter().zip(smooth.bgra.as_chunks::<4>().0).all(|(a, b)| a[3] == b[3]));
    let variation = |image: &Bitmap| (57..135).map(|y| (pixel(image, 120, y).r - pixel(image, 120, y + 1).r).abs()).sum::<f32>();
    palette.optics.blur = 0.;
    let sharp = sample.render(&palette, 0.65, None)?;
    assert!(variation(&smooth) < variation(&sharp) * 0.65);

    let no_bend = sample.render(&palette, 0., None)?;
    palette.optics.fringe = 0.;
    let no_fringe = sample.render(&palette, 0.65, None)?;
    assert_ne!(sharp.bgra, no_fringe.bgra);
    assert_eq!(no_bend.bgra, sample.render(&palette, 0., None)?.bgra);
    Ok(())
}

#[test]
fn liquid_neck_releases_after_the_panel_lands_then_sleeps() -> Result<()> {
    let _queue = crate::test_dispatcher()?;
    let gfx = Gfx::new()?;
    let pal = Palette::new(true, rgb(0x4477ff), 0.62);
    let mut scene = Liquid::new(&gfx, &Bitmap::new(32, 24, [36, 48, 96, 255].repeat(32 * 24)), 640, 480)?;
    let style = GlassStyle::new(&gfx, Backdrop::Live, 1., 1.)?;
    let pane = |r, radius| -> Result<_> {
        let g = Glass::new(&gfx, (640., 480.))?;
        g.style(&style, &pal)?;
        g.move_to(Shape { rect: r, radius }, None)?;
        g.show()?;
        Ok(g)
    };
    let island = pane(rect(80., 430., 110., 40.), 20.)?;
    let popup = pane(rect(20., 60., 340., 360.), 24.)?;
    let tick = |engine: &mut Liquid, at| engine.tick(at, 1., &pal, None, [&popup, &island].into_iter());
    assert_eq!(tick(&mut scene, Instant::now())?, None);
    popup.set_motion(smooth_motion::Motion::default(), 1.);
    popup.set_anchor(0.5, 1.)?;
    popup.unfold(Shape { rect: rect(80., 400., 110., 30.), radius: 15. }, smooth_motion::Motion::default().unfold())?;
    let landed = popup.settles_at();
    assert!(tick(&mut scene, landed - Duration::from_millis(32))?.is_some());
    let next = tick(&mut scene, landed)?;
    let rim = popup.lens_shape(landed).rect;
    assert_eq!(popup.shape(landed), popup.target());
    assert_eq!(rim.bottom(), popup.target().rect.bottom());
    assert!(rim.h > popup.target().rect.h);
    assert!(next.is_some_and(|t| t > landed), "cut off the connecting glass on the frame the panel landed");
    let tail = landed + Duration::from_millis(70);
    assert!(tick(&mut scene, tail)?.is_some());
    assert!(popup.lens_shape(tail).rect.h < popup.target().rect.h);
    assert_eq!(tick(&mut scene, landed + Duration::from_millis(250))?, None);
    assert_eq!(popup.lens_shape(landed + Duration::from_millis(250)), popup.target());
    assert_eq!(island.target().rect, rect(80., 430., 110., 40.));

    // Interrupt a sideways transfer in flight, as in memory -> CPU -> memory.
    let span = Duration::from_millis(480);
    popup.couple(Some((100., 240.)), span);
    let mut previous = popup.pulse.get().unwrap();
    previous.start = Instant::now() - span / 3;
    popup.pulse.set(Some(previous));
    popup.couple(Some((240., 100.)), span);
    let reversed = popup.pulse.get().unwrap();
    let before = previous.sample(reversed.start).unwrap();
    let after = reversed.sample(reversed.start).unwrap();
    assert!(before.0 > 0.9 && (after.0 - before.0).abs() < 0.01, "contact blinked on reversal");
    assert!((before.1.unwrap() - after.1.unwrap()).abs() < 0.1, "contact jumped to the previous destination");
    assert_eq!(reversed.sample(reversed.start + span), None);
    Ok(())
}

#[test]
fn liquid_neck_agrees_on_both_sides_even_with_simultaneous_gestures() {
    let panel = Shape { rect: rect(0., 0., 600., 300.), radius: 24. };
    let row = (0..6).map(|i| (Shape { rect: rect(i as f32 * 100., 310., 72., 40.), radius: 20. }, None));
    let pairs = joins::frame(std::iter::once((panel, Some((1., None)))).chain(row), 1.);
    assert_eq!(pairs[0].count, 4);
    assert_eq!(pairs.iter().skip(1).map(|p| p.count).sum::<usize>(), pairs[0].count, "one-sided contact on a crowded row");

    let bar = Shape { rect: rect(0., 310., 600., 40.), radius: 20. };
    let pair = joins::frame([(panel, Some((1., Some(410.)))), (bar, Some((1., None)))].into_iter(), 1.);
    for lens in &pair {
        assert_eq!(lens.count, 1);
        assert_eq!(lens.data[1][1], 410., "the contact should follow the selected button from both sides");
    }
}

#[test]
fn pressure_follows_the_click_without_displacing_a_join_or_the_far_edge() -> Result<()> {
    let bench = Bench::new()?;
    let pal = Palette::new(true, rgb(0x4477ff), 0.62);
    for scale in [1., 1.5, 2.] {
        let sample = bench.sample(scale, 40., 20., |_, _| 0x383054)?;
        let mut scene = Scene { gpu: sample.gpu, source: &sample.wall, scale, palette: &pal, revision: 1, pointer: None, strength: 0.65, joins: Default::default() };
        let normal = sample.render(&pal, 0.65, None)?;
        scene.joins.pressure = [92. * scale, 46. * scale, 1.];
        let dent = bench.0.preview(&scene, sample.shape)?;
        let x = (60. * scale) as u32;
        let at = |img: &Bitmap, x, y| img.bgra[4 * ((y * img.w + x) as usize) + 3];
        assert!(at(&dent, x, 0) < 32 && at(&dent, x, dent.h - 1) < 32);
        assert_eq!(at(&dent, x, (3. * scale) as u32), 255);
        assert_eq!(at(&dent, x * 3, 0), 255);
        let near = pixel(&dent, x, (4. * scale) as u32).g - pixel(&normal, x, (4. * scale) as u32).g;
        assert!(near > 0.02 && near < 0.35, "unbalanced light {near} at {scale}x");
        assert_eq!(pixel(&dent, x * 3, 6), pixel(&normal, x * 3, 6));
        let other = Shape { rect: rect(280., 32., 120., 40.).scale(scale), radius: 20. * scale };
        scene.joins = joins::frame([(sample.shape, Some((1., None))), (other, None)].into_iter(), scale)[0];
        let joined = bench.0.preview(&scene, sample.shape)?;
        scene.joins.pressure = [265. * scale, 50. * scale, 1.];
        let down = bench.0.preview(&scene, sample.shape)?;
        let x = scene.margin() as u32 + (244. * scale) as u32;
        for y in 0..down.h {
            let i = (4 * (y * down.w + x)) as usize;
            assert_eq!(joined.bgra[i..i + 4], down.bgra[i..i + 4], "pressure split the join");
        }
    }
    Ok(())
}

#[test]
fn liquid_handoff_takes_time_to_form_and_never_freezes_at_full_width() {
    let start = Instant::now();
    let duration = Duration::from_millis(250);
    let p = Pulse { start, duration, initial: 0., track: None, peer: Some(1) };
    let amount = |part| p.sample(start + duration * part / 100).unwrap().0;
    assert!(amount(14) < 0.4, "instant attachment");
    assert!(amount(20) < amount(30) && amount(30) < amount(40));
    assert!(amount(42) > 0.99);
    assert!(amount(50) > amount(65) && amount(65) > amount(80));
    assert!(amount(99) < 0.005);
    assert_eq!(p.sample(start + duration), None);
}

#[test]
fn liquid_switch_reflects_inside_the_panel_without_bending_the_silhouette() -> Result<()> {
    let bench = Bench::new()?;
    let pal = Palette::new(true, rgb(0x4477ff), 0.62);
    let sample = bench.sample(1., 160., 24., |_, _| 0x383054)?;
    let mut scene = Scene { gpu: sample.gpu, source: &sample.wall, scale: 1., palette: &pal, revision: 1, pointer: None, strength: 0.65, joins: Default::default() };
    let plain = sample.render(&pal, 0.65, None)?;
    for (direction, row) in [(1., 158), (-1., 1)] {
        scene.joins.travel = [112., direction];
        let lit = bench.0.preview(&scene, sample.shape)?;
        assert_eq!((lit.w, lit.h), (plain.w, plain.h));
        let delta = |x, y| pixel(&lit, x, y).g - pixel(&plain, x, y).g;
        assert!((0.01..0.15).contains(&delta(80, row)), "glint was {}", delta(80, row));
        assert_eq!(delta(80, 159 - row), 0.);
        assert_eq!(delta(225, row), 0.);
        assert_eq!(delta(80, 80), 0.);
    }
    Ok(())
}

#[test]
fn liquid_side_join_does_not_flash_at_the_saddle() -> Result<()> {
    let bench = Bench::new()?;
    let pal = Palette::new(true, rgb(0x4477ff), 0.62);
    for scale in [1., 1.5, 2.] {
        let sample = bench.sample(scale, 40., 20., |_, _| 0x383054)?;
        let left = sample.shape;
        let right = Shape { rect: rect(280., 32., 120., 40.).scale(scale), radius: 20. * scale };
        let mut scene = Scene { gpu: sample.gpu, source: &sample.wall, scale, palette: &pal, revision: 1, pointer: None, strength: 0.65, joins: Default::default() };
        let mut peak = 0;
        for i in 8..=20 {
            scene.joins = joins::frame([(left, Some((i as f32 / 20., None))), (right, None)].into_iter(), scale)[0];
            let img = bench.0.preview(&scene, left)?;
            let pad = scene.margin() as u32;
            for row in 0..img.h {
                let x = pad + (244. * scale) as u32 - 1;
                let px = &img.bgra[4 * (row * img.w + x) as usize..][..4];
                if row < pad || row >= img.h - pad {
                    assert_eq!(px[3], 0, "glass outside the row");
                }
                if row.abs_diff(pad + (20. * scale) as u32) < (7. * scale) as u32 && px[3] > 200 {
                    peak = peak.max(px[1]);
                }
            }
        }
        assert!(peak < 128, "white flare in the middle: green {peak}/255 at {scale}x");
    }
    Ok(())
}

#[test]
fn liquid_neck_fills_the_gap_and_erases_the_old_lip_only_near_contact() -> Result<()> {
    let bench = Bench::new()?;
    let pal = Palette::new(true, rgb(0x4477ff), 0.62);
    for scale in [1., 1.5, 2.] {
        let sample = bench.pill(scale, |_, _| 0x181818)?;
        let other = Shape { rect: rect(280., 36., 80., 40.).scale(scale), radius: 20. * scale };
        let shape = sample.shape;
        let plain = sample.render(&pal, 0.65, None)?;
        let mut scene = Scene { gpu: sample.gpu, source: &sample.wall, scale, palette: &pal, revision: 1, pointer: None, strength: 0.65, joins: Default::default() };
        scene.joins = joins::frame([(shape, Some((1., None))), (other, None)].into_iter(), scale)[0];
        let joined = scene.gpu.preview(&scene, shape)?;
        let margin = (joined.w - plain.w) / 2;
        let at = |x: f32, y: f32| (margin + (x * scale) as u32, margin + (y * scale) as u32);
        let alpha = |x, y| {
            let (x, y) = at(x, y);
            if x >= joined.w || y >= joined.h {
                0
            } else {
                joined.bgra[((y * joined.w + x) * 4 + 3) as usize]
            }
        };
        assert!(alpha(244., 24.) > 245, "no glass halfway across the 8 DIP gap at {scale}x");
        assert_eq!(alpha(244., 2.), 0, "the neck must curve in");
        let (x, y) = at(239.5, 24.);
        let old_rim = pixel(&plain, x - margin, y - margin).g;
        assert!(old_rim - pixel(&joined, x, y).g > 0.07, "unbroken double rim");
        let (x, y) = at(1., 24.);
        assert!((pixel(&plain, x - margin, y - margin).g - pixel(&joined, x, y).g).abs() < 0.01);
        assert!(joined.bgra.as_chunks::<4>().0.iter().all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]));
    }
    Ok(())
}

#[test]
fn liquid_neck_has_one_colour_across_the_panel_and_capsule() -> Result<()> {
    let bench = Bench::new()?;
    let sample = bench.sample(1., 180., 24., |x, y| if (x + 0.6 * y).rem_euclid(21.) < 8. { 0xab6894 } else { 0x254872 })?;
    let pal = Palette::new(true, rgb(0x4477ff), 0.62);
    let panel = sample.shape;
    let pill = Shape { rect: rect(72., 222., 120., 40.), radius: 20. };
    let half = |a, b| {
        let mut scene = Scene { gpu: sample.gpu, source: &sample.wall, scale: 1., palette: &pal, revision: 1, pointer: None, strength: 0.65, joins: Default::default() };
        scene.joins = joins::frame([(a, Some((1., Some(132.)))), (b, None)].into_iter(), 1.)[0];
        scene.gpu.preview(&scene, a)
    };
    let top = half(panel, pill)?;
    let bottom = half(pill, panel)?;
    // Both lenses draw the same two rows of physical pixels at the join.
    // A hard change in their tint, magnification or highlight makes a seam.
    let pad = (top.w - 240) / 2;
    let mut peak = 0;
    for y in 216..=217 {
        for x in 106..158 {
            let a = 4 * (((y - 32 + pad) * top.w + x - 32 + pad) as usize);
            let b = 4 * (((y + pad - 222) * bottom.w + x - 72 + pad) as usize);
            for c in 0..4 {
                peak = peak.max(top.bgra[a + c].abs_diff(bottom.bgra[b + c]));
            }
        }
    }
    assert!(peak <= 3, "visible seam, colour difference {peak}/255");
    Ok(())
}

#[test]
fn liquid_neck_tracks_the_button_across_a_wide_panel_on_either_edge() -> Result<()> {
    let bench = Bench::new()?;
    let pal = Palette::new(false, rgb(0x4477ff), 0.55);
    let sample = bench.sample(1., 160., 24., |_, _| 0x688bbc)?;
    let panel = sample.shape;
    for (top, y) in [(-24., -8.), (208., 168.)] {
        let mut scene = Scene { gpu: sample.gpu, source: &sample.wall, scale: 1., palette: &pal, revision: 1, pointer: None, strength: 0.65, joins: Default::default() };
        let wide = Shape { rect: rect(32., top, 240., 40.), radius: 20. };
        for (focus, far) in [(84., 188.), (220., 52.)] {
            scene.joins = joins::frame([(panel, Some((1., Some(focus)))), (wide, None)].into_iter(), 1.)[0];
            let joined = scene.gpu.preview(&scene, panel)?;
            let pad = (joined.w - 240) as i32 / 2;
            let alpha = |x: f32| {
                let row = pad + y as i32;
                if row < 0 || row >= joined.h as i32 {
                    0
                } else {
                    joined.bgra[((row * joined.w as i32 + pad + x as i32) * 4 + 3) as usize]
                }
            };
            assert!(alpha(focus - 32.) > 240, "no contact on the selected button at {focus}, {y}");
            assert_eq!(alpha(far), 0);
        }
    }
    Ok(())
}

#[test]
fn panel_blur_spreads_a_window_edge_smoothly_at_each_dpi() -> Result<()> {
    let bench = Bench::new()?;
    let pal = Palette::new(true, rgb(0x4477ff), 0.62);
    for scale in [1., 1.5, 2.] {
        // A window edge behind the pane. Measure the 10–90% transition in
        // logical pixels, independent of tint and the brightness of either end.
        let pane = bench.sample(scale, 240., 28., |x, _| if x < 117. { 0x25457a } else { 0x9a4535 })?;
        let image = pane.render(&pal, 0.65, None)?;
        let colour = |x| {
            let c = pixel(&image, x, image.h / 2);
            (c.r - c.b) * 255.
        };
        let lo = colour(image.w / 8);
        let span = colour(image.w * 7 / 8) - lo;
        assert!(span > 70., "the underlying colours disappeared");
        let values: Vec<_> = (image.w / 8..image.w * 7 / 8).map(|x| (colour(x) - lo) / span).collect();
        let width = values.iter().filter(|&&c| (0.1..0.9).contains(&c)).count() as f32 / scale;
        let jump = values.windows(2).map(|pair| (pair[1] - pair[0]).abs()).fold(0., f32::max);
        eprintln!("scale {scale}: panel edge width {width:.1} DIP, largest pixel step {:.1}%", jump * 100.);
        assert!((54.0..84.0).contains(&width), "background edge too sharp or washed out at {scale}x");
        assert!(jump < 0.05, "abrupt step in the gradient");
    }
    Ok(())
}

#[test]
fn panel_blur_suppresses_repeated_rows_and_diagonals() -> Result<()> {
    let bench = Bench::new()?;
    let pal = Palette::new(true, rgb(0x4477ff), 0.62);
    for (scale, dx, dy) in [(1., 0., 1.), (1.5, 1., 0.), (2., 0.6, 0.8)] {
        // A sparse ring of samples can produce secondary images of window rows.
        let pane = bench.sample(scale, 240., 28., |x, y| if (dx * x + dy * y).rem_euclid(44.) < 22. { 0x25457a } else { 0x9a4535 })?;
        let image = pane.render(&pal, 0.65, None)?;
        let centre = image.w / 2;
        let values = (image.w / 4..image.w * 3 / 4).map(|p| {
            let c = if dx == 0. { pixel(&image, centre, p) } else { pixel(&image, p, centre) };
            (c.r - c.b) * 255.
        });
        let residual = values.clone().fold(f32::NEG_INFINITY, f32::max) - values.fold(f32::INFINITY, f32::min);
        eprintln!("scale {scale}: residual pattern {residual:.1}");
        assert!(residual <= 7., "visible stripes through the panel at {scale}x");
    }
    Ok(())
}

#[test]
fn panel_blur_does_not_flash_when_a_window_scrolls() -> Result<()> {
    let bench = Bench::new()?;
    let palette = Palette::new(false, rgb(0xf76647), 0.30);
    // A light page scrolls over the same crop. Old pixels must not survive
    // the update, nor should a thin rule turn into separate ghost lines.
    let mut crop = None;
    let mut previous: Option<Vec<f32>> = None;
    for offset in (0..=12).chain([80]) {
        let pane = bench.sample(1., 240., 28., |_, y| if (y - 100. - offset as f32).abs() < 7. { 0x090909 } else { 0xffffff })?;
        live::copy_region(&bench.0, &pane.wall.image, pane.wall.rect, &mut crop)?;
        let scene = Scene { gpu: &bench.0, source: crop.as_ref().unwrap(), scale: 1., palette: &palette, revision: 1, pointer: None, strength: 0.65, joins: Default::default() };
        let image = bench.0.preview(&scene, pane.shape)?;
        let row: Vec<_> = (40..200).map(|y| pixel(&image, 120, y).g * 255.).collect();
        if let Some(last) = previous {
            let change = last.iter().zip(&row).map(|(a, b)| (a - b).abs()).fold(0., f32::max);
            if offset == 80 {
                assert!(change > 8., "frozen backdrop after scrolling");
            } else {
                assert!(change <= 3.1, "one pixel scroll changed a channel by {change:.1}");
            }
        }
        previous = Some(row);
    }
    Ok(())
}

#[test]
fn minimum_tint_preserves_the_wallpaper_when_it_already_contrasts() -> Result<()> {
    let bench = Bench::new()?;
    for (dark, bg) in [(true, 0x152e48), (true, 0x050505), (true, 0x424242), (false, 0xbcd8ef), (false, 0xe9e9e9)] {
        let expected = rgb(bg);
        for height in [40., 240.] {
            let pane = bench.sample(1., height, 20., |_, _| bg)?;
            let sample = |tint| {
                let img = pane.render(&Palette::new(dark, rgb(0xd9633f), tint), 0.65, None).unwrap();
                pixel(&img, 120, height as u32 / 2)
            };
            let clear = sample(0.30);
            let standard = sample(0.62);
            eprintln!("{height} DIP, bg #{bg:06x}, minimum {}, standard {}", clear.hex(), standard.hex());
            let distance = |a: smooth_shapes::color::Color| (a.r - expected.r).abs().max((a.g - expected.g).abs()).max((a.b - expected.b).abs()) * 255.;
            assert!(distance(clear) <= 2., "0% still adds a veil: {} on #{bg:06x}", clear.hex());
            assert!(distance(standard) > distance(clear) + 3.);
        }
    }
    Ok(())
}

#[test]
fn panel_tint_smoothly_reduces_the_background_in_both_themes() -> Result<()> {
    let bench = Bench::new()?;
    let pane = bench.sample(1., 240., 28., |x, _| if x < 120. { 0x25457a } else { 0x9a4535 })?;
    for dark in [true, false] {
        let mut start = 0.;
        let mut last = 255.;
        for i in 0..=10 {
            let palette = Palette::new(dark, rgb(0x4477ff), 0.3 + 0.065 * i as f32);
            let img = pane.render(&palette, 0.65, None)?;
            let a = pixel(&img, 36, 120);
            let b = pixel(&img, 204, 120);
            let span = ((b.r - b.b) - (a.r - a.b)) * 255.;
            if i == 0 {
                start = span;
            } else {
                assert!(span <= last + 2. && last - span < 0.22 * start, "tint jump at {i}: {last} → {span}");
            }
            last = span;
        }
        eprintln!("dark {dark}: colour range at tint endpoints {start:.0} → {last:.0}");
        assert!(start > 85. && last < 0.18 * start, "fully tinted glass should mute the background");
    }
    Ok(())
}

#[test]
fn panel_blur_opens_progressively_from_a_capsule() -> Result<()> {
    let bench = Bench::new()?;
    let pal = Palette::new(true, rgb(0x4477ff), 0.62);
    let mut pane = bench.sample(1., 240., 24., |x, _| if x < 110. { 0x25457a } else { 0x9a4535 })?;
    let mut previous = 0.;
    for h in (48..=192).step_by(8) {
        pane.shape.rect.h = h as f32;
        let image = pane.render(&pal, 0.65, None)?;
        let colour = |x| {
            let c = pixel(&image, x, image.h / 2);
            c.r - c.b
        };
        let low = colour(24);
        let span = colour(216) - low;
        let mid = (colour(128) - low) / span;
        if h == 48 {
            assert!(mid > 0.93, "small capsule lost its clarity");
        } else {
            assert!((mid - previous).abs() < 0.055, "visible change during expansion at height {h}");
        }
        previous = mid;
    }
    assert!(previous < 0.82, "expanded window stays too sharp");
    Ok(())
}

#[test]
fn large_panes_keep_the_same_frost_when_the_desktop_is_cropped() -> Result<()> {
    let bench = Bench::new()?;
    let pal = Palette::new(true, rgb(0x4477ff), 0.62);
    // The part outside a 32 DIP margin still contributes to a wide blur.
    // A neighbouring pane closing must not make it suddenly disappear.
    let mut px = vec![];
    for _ in 0..512 {
        for x in 0..512 {
            px.extend_from_slice(if x < 96 { &[220, 100, 8, 255] } else { &[8, 60, 170, 255] });
        }
    }
    let desktop = rect(0., 0., 512., 512.);
    let wall = bench.0.upload(&Bitmap::new(512, 512, px), desktop)?;
    let shape = Shape { rect: rect(128., 128., 256., 256.), radius: 28. };
    let area = live::region(desktop, 1., [shape.rect].into_iter()).unwrap();
    let mut crop = None;
    live::copy_region(&bench.0, &wall.image, area, &mut crop)?;
    let render = |source| bench.0.preview(&Scene { gpu: &bench.0, source, scale: 1., palette: &pal, revision: 1, pointer: None, strength: 0.65, joins: Default::default() }, shape);
    let whole = render(&wall)?;
    let part = render(crop.as_ref().unwrap())?;
    for x in 8..40 {
        let a = pixel(&whole, x, 128);
        let b = pixel(&part, x, 128);
        let delta = ((a.r - a.b) - (b.r - b.b)).abs() * 255.;
        assert!(delta <= 2.1, "cropped backdrop changed colour by {delta:.1} at x={x}");
    }
    Ok(())
}

#[test]
fn panel_labels_remain_legible_over_active_tiles() -> Result<()> {
    let bench = Bench::new()?;
    for dark in [true, false] {
        let mut minimum = f32::INFINITY;
        for wall in [0xfefefe, 0x101010, 0x05fa7d, 0x6124ff] {
            let pane = bench.sample(1., 240., 28., |_, _| wall)?;
            for accent in [0x7aa2f7, 0xfacc15, 0x4ade80, 0xf472b6, 0xffffff, 0x000000] {
                for tint in [0.30, 0.62, 0.95] {
                    let palette = Palette::new(dark, rgb(accent), tint);
                    let image = pane.render(&palette, 0.65, None)?;
                    let background = pixel(&image, 120, 62);
                    let fill = palette.active_tile(true);
                    let tile = background.mix(fill, fill.a);
                    let caption = tile.mix(palette.dim, palette.dim.a);
                    minimum = minimum.min(caption.contrast(tile));
                }
            }
        }
        eprintln!("dark {dark}: secondary text contrast on tile {minimum:.2}:1");
        assert!(minimum >= 4.5, "low contrast on Wi-Fi / Bluetooth tile");
    }
    Ok(())
}

#[test]
fn zero_refraction_does_not_colour_monochrome_edges() -> Result<()> {
    let bench = Bench::new()?;
    let pal = Palette::new(true, rgb(0x4477ff), 0.62);
    let pane = bench.pill(2., |x, _| if x < 120. { 0x101010 } else { 0xeeeeee })?;
    let flat = pane.render(&pal, 0., None)?;
    let split = (0..20)
        .flat_map(|y| (210..270).map(move |x| (x, y)))
        .map(|(x, y)| {
            let c = pixel(&flat, x, y);
            (c.g - (c.r + c.b) * 0.5).abs() * 255.
        })
        .fold(0., f32::max);
    eprintln!("zero refraction: colour split {split:.1}");
    assert!(split <= 4., "spurious colour split {split:.1}");
    Ok(())
}

#[test]
fn inner_tint_feathers_detail_before_the_label_band() -> Result<()> {
    let bench = Bench::new()?;
    for (height, radius) in [(240., 28.), (46., 23.)] {
        let pane = bench.sample(2., height, radius, |x, _| if x.rem_euclid(10.) < 2. { 0xeeeeee } else { 0x202020 })?;
        for dark in [true, false] {
            let image = pane.render(&Palette::new(dark, rgb(0x4477ff), 0.62), 0.65, None)?;
            let contrast = |y| {
                let values = (160..320).map(|x| pixel(&image, x, y).g);
                ((values.clone().fold(0., f32::max) - values.fold(1., f32::min)) * 255.).round() as i32
            };
            let rows = [7, 9, 11, 13, 15, 17, 19].map(contrast);
            eprintln!("{height} DIP, dark {dark}, edge detail {rows:?}");
            assert!(rows[0] >= 48 && rows[2] <= 25 && rows[4] <= 7 && rows[6] <= 5, "distinct stripes within the tint");
        }
    }
    Ok(())
}

#[test]
fn narrow_stripes_survive_the_bend_but_not_the_label_area() -> Result<()> {
    let bench = Bench::new()?;
    let pal = Palette::new(true, rgb(0x4477ff), 0.62);
    for (height, radius) in [(240., 28.), (46., 23.)] {
        let pane = bench.sample(2., height, radius, |x, _| if x.rem_euclid(10.) < 2. { 0xeeeeee } else { 0x202020 })?;
        let image = pane.render(&pal, 0.65, None)?;
        let modulation = |y| {
            let values = (160..320).map(|x| pixel(&image, x, y).g);
            (values.clone().fold(0., f32::max) - values.fold(1., f32::min)) * 255.
        };
        let (edge, label) = (modulation(7), modulation(image.h / 2));
        eprintln!("{height} DIP: stripes at 3.75 DIP {edge:.0}, centre {label:.0}");
        assert!(edge >= 48. && label <= 6.);
    }
    Ok(())
}

#[test]
fn dark_material_stays_distinct_from_black_without_a_white_halo_on_paper() -> Result<()> {
    let bench = Bench::new()?;
    let pal = Palette::new(true, rgb(0x4477ff), 0.62);
    let black = bench.pill(1., |_, _| 0)?.render(&pal, 0.65, None)?;
    let white = bench.pill(1., |_, _| 0xffffff)?.render(&pal, 0.65, None)?;
    let lift = pixel(&black, 120, 24).g * 255.;
    let halo = (pixel(&white, 120, 3).g - pixel(&white, 120, 24).g) * 255.;
    eprintln!("dark glass on black {lift:.0}, shoulder excess on white {halo:.0}");
    assert!((19.0..38.0).contains(&lift));
    assert!(halo < 62.);
    Ok(())
}

#[test]
fn rim_reflects_a_nearby_colour_only_on_the_facing_side() -> Result<()> {
    let bench = Bench::new()?;
    let pal = Palette::new(true, rgb(0x4477ff), 0.62);
    for scale in [1., 1.5, 2.] {
        let plain = bench.pill(scale, |_, _| 0x191919)?;
        let colour = bench.pill(scale, |x, _| if (-26.0..-6.0).contains(&x) { 0xff1919 } else { 0x191919 })?;
        let a = plain.render(&pal, 0.65, None)?;
        let b = colour.render(&pal, 0.65, None)?;
        let change = |x: f32| {
            let at = |image| pixel(image, (x * scale) as u32, a.h / 2);
            let (before, after) = (at(&a), at(&b));
            ((after.r - before.r) - (after.g - before.g)) * 255.
        };
        let reflected = change(1.5);
        eprintln!("scale {scale}: red reflected at shoulder {reflected:.1}");
        assert!(reflected >= 18.);
        assert!(change(120.).abs() <= 1. && change(238.5).abs() <= 1.);
    }
    Ok(())
}

#[test]
fn long_highlights_taper_and_cross_over_on_the_opposite_edge() -> Result<()> {
    let bench = Bench::new()?;
    let engine = bench.pill(1., |_, _| 0x303030)?;
    let image = engine.render(&Palette::new(true, rgb(0x4477ff), 0.62), 0.65, None)?;
    let light = |x, y| pixel(&image, x, y).g * 255.;
    let top = light(36, 0) - light(203, 0);
    let bottom = light(203, 47) - light(36, 47);
    eprintln!("opposed highlights: top {top:.1}, bottom {bottom:.1}");
    assert!(top > 25. && bottom > 25., "flat white outline");
    // The light belongs to the bevel, not the label area.
    assert!((light(36, 24) - light(203, 24)).abs() < 5.);
    Ok(())
}

#[test]
fn cursor_lights_the_nearest_lip_without_bleaching_the_other_one() -> Result<()> {
    let bench = Bench::new()?;
    let engine = bench.pill(1., |_, _| 0x202020)?;
    let palette = Palette::new(true, rgb(0x4477ff), 0.62);
    let still = engine.render(&palette, 0.65, None)?;
    for (near, far) in [(1, 46), (46, 1)] {
        let pointer = Some((152., 32. + near as f32));
        let lit = engine.render(&palette, 0.65, pointer)?;
        let delta = |x, y| (pixel(&lit, x, y).g - pixel(&still, x, y).g) * 255.;
        eprintln!("cursor at y {near}: near {:.1}, far {:.1}", delta(120, near), delta(120, far));
        assert!(delta(120, near) >= 20. && delta(120, far).abs() <= 6.);
        assert!(delta(120, 24).abs() <= 1. && delta(20, near).abs() <= 1.);
    }
    Ok(())
}

#[test]
fn clear_glass_keeps_label_contrast_on_bright_and_saturated_backdrops() -> Result<()> {
    let bench = Bench::new()?;
    let mut minimum = f32::INFINITY;
    for bg in [0xffffff, 0x00ff99, 0xeeee22, 0xff33bb, 0x000000, 0x0088ff, 0x999999] {
        let engine = bench.pill(1., |_, _| bg)?;
        for dark in [true, false] {
            for tint in [0.30, 0.62, 0.95] {
                let pal = Palette::new(dark, rgb(0x4477ff), tint);
                let image = engine.render(&pal, 0.65, None)?;
                let worst = (10..38).map(|y| pixel(&image, 120, y).contrast(pal.text)).fold(f32::INFINITY, f32::min);
                minimum = minimum.min(worst);
                assert!(worst >= 4.5, "wall #{bg:06x}, dark {dark}, tint {tint}: {worst:.2}:1");
            }
        }
    }
    eprintln!("lowest label contrast {minimum:.2}:1");
    Ok(())
}

#[test]
fn neutral_wall_stays_neutral_and_the_tint_slider_still_changes_transmission() -> Result<()> {
    let bench = Bench::new()?;
    let engine = bench.pill(1., |_, _| 0x888888)?;
    for dark in [true, false] {
        let render = |strength| engine.render(&Palette::new(dark, rgb(0x4477ff), strength), 0.65, None).map(|image| pixel(&image, 120, 24));
        let middle = render(0.62)?;
        let cast = (middle.b - middle.r).abs() * 255.;
        assert!(cast < 9., "blue cast {cast:.1} on grey");
        let thin = render(0.3)?;
        let thick = render(0.95)?;
        eprintln!("dark {dark}: blue cast {cast:.1}, tints {}, {}, {}", thin.hex(), middle.hex(), thick.hex());
        assert!((thin.g - thick.g) * if dark { 1. } else { -1. } > 0.1);
    }
    Ok(())
}

#[test]
fn capsule_magnifies_a_detail_gently_on_both_sides_of_the_centre() -> Result<()> {
    let bench = Bench::new()?;
    let pal = Palette::new(true, rgb(0x4477ff), 0.62);
    let engine = bench.pill(1., |x, _| if (65.0..81.0).contains(&(x - 120.).abs()) { 0xcccccc } else { 0x222222 })?;
    let curved = engine.render(&pal, 0.65, None)?;
    let flat = engine.render(&pal, 0., None)?;
    // Locate the two soft bands by their centres of light. Changing only the
    // tint or adding a bright outline won't move the wallpaper detail.
    for start in [20, 166] {
        let centre = |img: &Bitmap| {
            let floor = pixel(img, 120, 24).g;
            let mut weight = 0.;
            let mut moment = 0.;
            for x in start..start + 54 {
                let value = (pixel(img, x, 24).g - floor).max(0.);
                weight += value;
                moment += value * x as f32;
            }
            moment / weight
        };
        let shift = (centre(&curved) - centre(&flat)) * if start < 120 { -1. } else { 1. };
        eprintln!("magnification at x={start}: {shift:.2} px");
        assert!((2.0..6.0).contains(&shift));
    }
    Ok(())
}

#[test]
fn desktop_capture_waits_and_recovers_without_reconfiguring() {
    let start = Instant::now();
    let mut timer = CaptureTiming::new(start);
    for delay in [300, 1_000, 2_500, 5_000, 10_000, 30_000, 30_000] {
        let attempt = timer.next;
        timer.failed(attempt);
        assert_eq!(timer.next - attempt, Duration::from_millis(delay));
    }

    let reconnect = timer.next;
    timer.frame(reconnect, false, false);
    assert_eq!(timer.next - reconnect, Duration::from_millis(110));
    assert!(timer.failures > 0);
    let frame = timer.next;
    timer.frame(frame, true, false);
    assert_eq!(0, timer.failures);
    assert_eq!(timer.next - frame, Duration::from_millis(33));
    timer.failed(timer.next);
    assert_eq!(timer.next - frame, Duration::from_millis(333));
}

// Exercise the real frame scheduler with a visible, stationary composition surface.
fn check_light_motion(scene: &mut Liquid, pane: &Glass, palette: &Palette) -> Result<()> {
    let start = Instant::now().max(pane.settles_at());
    let frame = Duration::from_millis(17);
    let first = Some((110., 51.));
    let last = Some((140., 51.));
    let tick = |engine: &mut Liquid, at, xy| engine.tick(at, 1., palette, xy, [pane].into_iter());
    assert_eq!(tick(scene, start, first)?, None);
    let mut due = tick(scene, start + frame, last)?;
    let mut x = scene.pointer.unwrap().0;
    assert!(x > 110. && x < 140., "the glint jumped directly to {x}");
    assert!(due.is_some());
    while let Some(now) = due {
        assert!(now < start + Duration::from_millis(160), "the light never settled");
        due = tick(scene, now, last)?;
        assert!(due.is_none_or(|next| next > now));
        let next = scene.pointer.unwrap().0;
        assert!(next >= x && next <= 140.);
        x = next;
    }
    assert_eq!(scene.pointer, last);
    let rest = start + Duration::from_millis(200);
    assert_eq!(tick(scene, rest, last)?, None);
    assert!(tick(scene, rest + frame, first)?.is_some());
    let moving_from = scene.pointer.unwrap().0;
    let due = tick(scene, rest + frame * 2, Some((230., 51.)))?;
    assert!(due.is_some());
    let moving_to = scene.pointer.unwrap().0;
    assert!(moving_to > moving_from && moving_to < 230., "the light jumped across a neighbouring capsule");
    // The shell passes None on leave and with reduced motion. Cancel immediately.
    assert_eq!(tick(scene, rest + frame * 3, None)?, None);
    assert_eq!(scene.pointer, None);
    Ok(())
}

#[test]
fn refracts_a_stripe_and_can_restore_the_native_brush() -> Result<()> {
    let _queue = crate::test_dispatcher()?;
    let gfx = Gfx::new()?;
    let pal = Palette::new(true, rgb(0x4477ff), 0.50);
    let shape = Shape { rect: rect(32., 28., 160., 64.), radius: 28. };
    let wall = |stripe: bool| {
        let mut pixels = vec![];
        for _ in 0..120 {
            for x in 0..224 {
                let red = if stripe && (43..=51).contains(&x) { 248 } else { 6 };
                pixels.extend_from_slice(&[6, 6, red, 255]);
            }
        }
        Bitmap::new(224, 120, pixels)
    };
    let mut scene = Liquid::new(&gfx, &wall(true), 224, 120)?;
    let second = Liquid::new(&gfx, &wall(false), 224, 120)?;
    assert!(Rc::ptr_eq(&scene.gpu, &second.gpu));
    let stripe = scene.preview(shape, 1., &pal)?;
    scene.strength(0.);
    let flat = scene.preview(shape, 1., &pal)?;
    scene.strength(0.65);

    // Drive the live path with known GPU pixels, without reading the monitor.
    let mut image = None;
    let crop = rect(16., 16., 192., 96.);
    let preview = |texture: &Texture, engine: &Liquid| {
        let scene = Scene { gpu: &engine.gpu, source: texture, palette: &pal, strength: 0.65, revision: 1, scale: 1., pointer: None, joins: Default::default() };
        engine.gpu.preview(&scene, shape)
    };
    live::copy_region(&scene.gpu, &scene.wall.image, crop, &mut image)?;
    let first = image.as_ref().unwrap().image.clone();
    let cropped = preview(image.as_ref().unwrap(), &scene)?;
    let rim = (32 * 160 + 1) * 4 + 2;
    assert!(stripe.bgra[rim].abs_diff(cropped.bgra[rim]) <= 3);
    assert!(stripe.bgra[rim] as i32 - flat.bgra[rim] as i32 > 85);
    scene.configure(&wall(false), None)?;
    let plain = scene.preview(shape, 1., &pal)?;
    live::copy_region(&scene.gpu, &scene.wall.image, crop, &mut image)?;
    assert!(first == image.as_ref().unwrap().image);
    let next = preview(image.as_ref().unwrap(), &scene)?;
    assert!(plain.bgra[rim].abs_diff(next.bgra[rim]) <= 3);
    let red = |x: usize| {
        let i = (32 * 160 + x) * 4 + 2;
        stripe.bgra[i] as i32 - plain.bgra[i] as i32
    };
    // The test stripe starts 11 pixels from the edge. A reflective outline,
    // a tint or a simple blur cannot move its peak to the outer three pixels.
    assert!(red(1) > 85 && red(1) > red(14), "rim {}, stripe {}", red(1), red(14));
    assert_eq!(red(80), 0);
    assert!(stripe.bgra.as_chunks::<4>().0.iter().all(|p| p[3] == 255));

    let pane = Glass::new(&gfx, (224., 120.))?;
    let style = GlassStyle::new(&gfx, Backdrop::Live, 1., 1.)?;
    pane.style(&style, &pal)?;
    pane.move_to(shape, None)?;
    pane.show()?;
    assert_eq!(scene.tick(Instant::now(), 1., &pal, None, [&pane].into_iter())?, None);
    pane.move_to(Shape { rect: rect(100., 50., 50., 46.), radius: 23. }, smooth_motion::Motion::default().panel())?;
    assert!(scene.tick(Instant::now(), 1., &pal, None, [&pane].into_iter())?.is_some());
    assert_eq!(scene.tick(pane.settles_at(), 1., &pal, None, [&pane].into_iter())?, None);
    check_light_motion(&mut scene, &pane, &pal)?;
    pane.clear_lens()?;
    pane.style(&GlassStyle::new(&gfx, Backdrop::Solid, 1., 1.)?, &pal)?;

    // An unavailable monitor never captures the user's screen. It exercises
    // the same fallback and scheduling path as a lost duplication session.
    scene.configure(&wall(false), Some(Capture::Duplicate { monitor: 0, show: 0 }))?;
    let now = Instant::now().max(pane.settles_at());
    let retry = now + Duration::from_millis(300);
    assert_eq!(scene.tick(now, 1., &pal, None, [&pane].into_iter())?, Some(retry));
    assert!(scene.live_unavailable());
    assert_eq!(scene.tick(now + Duration::from_millis(40), 1., &pal, None, [&pane].into_iter())?, Some(retry));
    assert_eq!(scene.tick(retry, 1., &pal, None, [&pane].into_iter())?, Some(retry + Duration::from_secs(1)));
    scene.configure(&wall(false), None)?;
    assert!(!scene.live_unavailable());
    Ok(())
}

#[test]
fn ultra_reflects_the_facing_colour_and_leaves_the_label_in_focus() -> Result<()> {
    let bench = Bench::new()?;
    for scale in [1., 1.5, 2.] {
        let sample = bench.pill(scale, |x, y| {
            if (-28.0..-5.0).contains(&x) {
                0xff4141
            } else if (x + y).rem_euclid(8.) < 4. {
                0x555555
            } else {
                0x202020
            }
        })?;
        for smooth in [true, false] {
            let mut pal = Palette::new(true, rgb(0x4477ff), 0.62);
            pal.optics.smooth = smooth;
            pal.optics.fringe = 0.;
            pal.optics.blur = 0.;
            let xy = Some((32. * scale, 56. * scale));
            let base = sample.render(&pal, 0.65, xy)?;
            pal.optics.ultra = true;
            let ultra = sample.render(&pal, 0.65, xy)?;
            assert_eq!(ultra.bgra, sample.render(&pal, 0.65, xy)?.bgra, "static glass drifted");
            let index = |x: f32, y: f32| ((y.mul_add(scale, 0.) as u32 * ultra.w + (x * scale) as u32) * 4) as usize;
            let k = index(1.5, 24.);
            let redness = |im: &Bitmap| im.bgra[k + 2] as i32 - im.bgra[k + 1] as i32;
            assert!(redness(&ultra) > redness(&base) + 8, "weak facing reflection smooth={smooth} scale={scale}");
            for x in 72..168 {
                let k = index(x as f32, 24.);
                assert_eq!(&base.bgra[k..k + 4], &ultra.bgra[k..k + 4], "label area changed");
            }
        }
    }
    Ok(())
}
