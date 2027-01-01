use super::*;
use crate::frame_clock::FrameClock;
use smooth_core::config::BarPart;

fn pump(overlay: &mut Overlay, st: &State, clock: &FrameClock, duration: Duration) {
    let end = Instant::now() + duration;
    while Instant::now() < end {
        let next = overlay.tick(Instant::now(), st, true, None).unwrap_or(end).min(end);
        while Instant::now() < next {
            clock.arm(Some(next));
            unsafe {
                let mut msg = MSG::default();
                assert!(GetMessageW(&mut msg, None, 0, 0).as_bool());
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}

// These are process counters at explicit checkpoints, not timing samples.
// Count our active lens surfaces and capture images independently of the
// memory that DWM and the driver can retain after releasing an interface.
pub(super) fn measure(overlay: &mut Overlay, st: &mut State, shown: &mut Shown, clock: &FrameClock, wall: &Rc<Bitmap>, motion: Motion) -> Result<()> {
    let initial = Footprint::capture(std::iter::empty())?;
    let monitor = overlay.m.id;
    let sample = |s: &Overlay, stage: &str, cycle: usize| -> Result<()> {
        let reading = Footprint::capture(std::iter::empty())?.since(&initial).expect("missing memory interval");
        let gpu = reading.gpu.expect("missing GPU counters");
        let lenses = s
            .bar
            .iter()
            .map(|(_, v)| v)
            .chain(s.pinned.iter().map(|(_, v)| v))
            .chain(s.leaving.iter().map(|(v, _)| v))
            .chain(s.rejoining.iter().map(|(_, v)| v))
            .chain([&s.pop, &s.sheet, &s.player, &s.menu, &s.tip, &s.cargo].into_iter().flatten())
            .filter(|v| v.glass.refractive())
            .count();
        eprintln!(
            "RETENTION {}",
            serde_json::json!({"stage":stage,"cycle":cycle,"ram_bytes":reading.private_bytes,"vram_bytes":gpu.dedicated,
            "shared_bytes":gpu.shared,"engines":s.liquid.is_some() as usize,"capture_textures":s.liquid.as_ref().map_or(0,Liquid::capture_textures),"lens_surfaces":lenses})
        );
        Ok(())
    };
    pump(overlay, st, clock, Duration::from_secs(2));
    if st.cfg.look.refract_windows {
        assert!(overlay.liquid.as_ref().is_some_and(Liquid::capture_ready));
    }
    sample(overlay, "warm", 0)?;
    for cycle in 1..=50 {
        shown.panel = Some(Panel { what: What::Player, monitor, from: overlay.island(Island::Pill).expect("detached pill") });
        overlay.refresh(st, motion, shown, views::topic::VIEW)?;
        pump(overlay, st, clock, Duration::from_millis(if cycle % 10 == 0 { 100 } else { 550 }));
        sample(overlay, "open", cycle)?;
        shown.panel = None;
        if cycle % 10 == 0 {
            let origin = overlay.island(Island::Pill).unwrap();
            shown.moving_pill = Some((overlay.input, rect(940., 1008., origin.w, origin.h)));
        }
        overlay.refresh(st, motion, shown, views::topic::ALL)?;
        pump(overlay, st, clock, Duration::from_millis(550));
        sample(overlay, "closed", cycle)?;
        shown.moving_pill = None;
    }
    overlay.refresh(st, motion, shown, views::topic::ALL)?;
    pump(overlay, st, clock, Duration::from_secs(6));
    sample(overlay, "quiet", 50)?;
    st.cfg.bar.hidden_parts.push(BarPart::Background);
    overlay.restyle(st, motion, false, Some(wall))?;
    overlay.refresh(st, motion, shown, views::topic::ALL)?;
    pump(overlay, st, clock, Duration::from_secs(6));
    sample(overlay, "released", 50)?;
    assert!(overlay.liquid.is_none(), "empty bar retained the lens engine");
    Ok(())
}
