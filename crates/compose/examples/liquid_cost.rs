//! Run with cargo run --release -p smooth-compose --example liquid_cost.
//! Offscreen only. No desktop duplication. Submission time is not GPU time or display latency.
use smooth_compose::{liquid::Liquid, Backdrop, Bitmap, Gfx, Glass, GlassStyle, Shape};
use smooth_shapes::color::{rgb, Palette};
use smooth_shapes::rect;
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::WindowsAndMessaging::*;

fn report(label: &str, data: &mut [Duration]) {
    data.sort_unstable();
    let ms = |p: usize| data[(data.len() - 1) * p / 100].as_secs_f64() * 1000.0;
    println!("{label}, n={}, p50={:.3} ms, p95={:.3} ms", data.len(), ms(50), ms(95));
}

fn main() -> Result<()> {
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let gfx = Gfx::new()?;
    let pal = Palette::new(true, rgb(0x4477ff), 0.62);
    let mut px = Vec::with_capacity(2048 * 1152 * 4);
    for y in 0..1152 {
        for x in 0..2048 {
            px.extend_from_slice(&[x as u8, y as u8, (x ^ y) as u8, 255]);
        }
    }
    let wall = Bitmap::new(2048, 1152, px);
    for (w, h, scale) in [(1920., 1080., 1.), (3840., 2160., 1.5)] {
        let mut engine = Liquid::new(&gfx, &wall, w as i32, h as i32)?;
        let pane = Glass::new(&gfx, (w, h))?;
        pane.style(&GlassStyle::new(&gfx, Backdrop::Live, scale, 1.)?, &pal)?;
        let shape = Shape { rect: rect(120., 120., 864. * scale, 644. * scale), radius: 26. * scale };
        pane.move_to(shape, None)?;
        pane.show()?;
        println!("{} x {} panel at {}%", shape.rect.w, shape.rect.h, scale * 100.);
        // Move along the top bevel. No content or layout work is timed.
        let mut changes = vec![];
        let mut reuse = vec![];
        let epoch = Instant::now();
        for i in 0..132 {
            let frame = epoch + Duration::from_millis(i * 17);
            std::thread::sleep(frame.saturating_duration_since(Instant::now()));
            unsafe {
                let mut m = MSG::default();
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
            }
            let xy = Some((shape.rect.x + (i % 120) as f32 * shape.rect.w / 120., shape.rect.y));
            let start = Instant::now();
            let next = engine.tick(frame, scale, &pal, xy, [&pane].into_iter())?;
            let changed = start.elapsed();
            // A glint in flight can request a follow-up. Repeating the
            // same instant below must reuse the pane, even while it moves.
            assert!(next.is_none_or(|t| t > frame && t <= frame + Duration::from_secs_f64(1. / 60.)));
            let start = Instant::now();
            engine.tick(frame, scale, &pal, xy, [&pane].into_iter())?;
            let cached = start.elapsed();
            if i >= 12 {
                changes.push(changed);
                reuse.push(cached);
            }
        }
        let rest = epoch + Duration::from_millis(2400);
        assert!(engine.tick(rest, scale, &pal, None, [&pane].into_iter())?.is_none());
        report("Pointer change, CPU submit", &mut changes);
        report("Unchanged pane, CPU", &mut reuse);
        // This extra check forces the shader to complete. It includes allocating
        // textures and mapping all pixels to RAM, which normal frames never do.
        let mut readback = vec![];
        for i in 0..44 {
            let start = Instant::now();
            let image = engine.preview(shape, scale, &pal)?;
            let took = start.elapsed();
            assert_eq!(image.bgra.len(), (shape.rect.w * shape.rect.h * 4.) as usize);
            if i >= 4 {
                readback.push(took);
            }
        }
        report("Render plus readback", &mut readback);
    }
    Ok(())
}
