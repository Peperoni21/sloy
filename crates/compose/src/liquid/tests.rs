use super::*;
use crate::{Backdrop, GlassStyle};
use smooth_shapes::color::rgb;
use windows::Win32::System::WinRT::*;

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

#[test]
fn refracts_a_stripe_and_can_restore_the_native_brush() -> Result<()> {
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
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
        let scene = Scene { gpu: &engine.gpu, source: texture, palette: &pal, strength: 0.65, revision: 1, scale: 1., pointer: None };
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
    pane.clear_lens()?;
    pane.style(&GlassStyle::new(&gfx, Backdrop::Solid, 1., 1.)?, &pal)?;

    // An unavailable monitor never captures the user's screen. It exercises
    // the same fallback and scheduling path as a lost duplication session.
    scene.configure(&wall(false), Some((0, 0)))?;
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
