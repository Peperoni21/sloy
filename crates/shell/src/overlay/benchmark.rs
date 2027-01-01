//! Same visible, non-interactive scene in a fresh process for every material.
use super::*;
use smooth_core::config::{Glass, ResourceMode};
use smooth_platform::stats::Footprint;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::WindowsAndMessaging::*;

mod retention;
mod timing;

#[test]
#[ignore = "Windows GPU measurement, run packaging/Measure-Graphics.ps1"]
fn graphics_workload() -> Result<()> {
    workload(false)
}

#[test]
#[ignore = "50 panel cycles and a six-second quiet interval on a Windows desktop"]
fn liquid_retention_workload() -> Result<()> {
    workload(true)
}

fn workload(retention: bool) -> Result<()> {
    assert!(smooth_platform::util::home_override().is_some() && !smooth_platform::util::data_dir().exists());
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
    let method = std::env::var("LAYERS_METHOD").unwrap();
    st.cfg.look.rtx_glass = std::env::var("LAYERS_RTX").as_deref() == Ok("1");
    st.cfg.look.ultra_glass = std::env::var("LAYERS_ULTRA").as_deref() == Ok("1");
    let hz: f64 = std::env::var("LAYERS_HZ").unwrap().parse().unwrap();
    let seconds: u64 = std::env::var("LAYERS_SECONDS").unwrap().parse().unwrap();
    let dwm: u32 = std::env::var("LAYERS_DWM").unwrap().parse().unwrap();
    let scene = std::env::var("LAYERS_SCENE").unwrap();
    let zones = scene == "zones";
    let active = scene != "idle";
    let id = smooth_platform::util::monitor_at(0, 0);
    let monitor = Monitor { id, name: "bench".into(), x: 0, y: 0, w: 1920, h: 1080, primary: true, scale: 1. };
    st.displays = vec![BarDisplay { monitor, key: "lab".into(), enabled: true, refresh_hz: hz }];
    st.cfg.general.resource_mode = match method.as_str() {
        "balanced" => ResourceMode::Balanced,
        "performance" => ResourceMode::Performance,
        "super-performance" => ResourceMode::SuperPerformance,
        _ => ResourceMode::Quality,
    };
    st.cfg.look.glass = match method.as_str() {
        "liquid" | "smooth" | "filtered" | "capture" | "quality" | "balanced" | "performance" | "super-performance" => Glass::Liquid,
        "live" => Glass::Live,
        "wallpaper" => Glass::Wallpaper,
        "solid" | "flat" => Glass::Solid,
        _ => panic!("unknown material"),
    };
    st.cfg.look.refract_windows = matches!(method.as_str(), "capture" | "filtered");
    st.cfg.look.share_glass = method == "filtered";
    let background = st.cfg.look.refract_windows.then(TestBackdrop::new).transpose()?;
    if zones || retention {
        st.cfg.bar.pill.placement = smooth_core::config::PillPlacement::Top;
        st.cfg.bar.pill.visibility = smooth_core::config::PillVisibility::Always;
    }
    if method == "smooth" {
        st.cfg.look.liquid_preset = smooth_core::config::LiquidPreset::Smooth;
    }
    st.cfg.bar.order = vec![Island::Apps, Island::Memory, Island::Cpu, Island::Pill, Island::Status];
    let motion = st.apply_look();
    let mut s = Overlay::new(&gfx, &st, &st.displays[0].monitor)?;
    win::visible(s.input, false);
    let mut shown = Shown::default();
    let wall = Bitmap::new(1920, 1080, [112, 90, 60, 255].repeat(1920 * 1080));
    let material = st.material();
    s.restyle(&st, motion, material == Glass::Solid, matches!(material, Glass::Liquid | Glass::Wallpaper).then_some(&wall))?;
    if method == "flat" {
        s.style = GlassStyle::new(&gfx, Backdrop::Flat, 1., 0.)?;
    }
    s.refresh(&st, motion, &shown, views::topic::ALL)?;
    assert_eq!(s.liquid.is_some(), material == Glass::Liquid);
    assert_eq!(motion.reduced, method == "super-performance");
    if retention {
        let result = retention::measure(&mut s, &mut st, &mut shown, &clock, &wall, motion);
        drop(clock);
        win::destroy(host);
        return result;
    }
    // Keep input rate constant. The profile controls the actual glass cadence.
    let mut redraws = 0usize;
    let timed = active && std::env::var("LAYERS_TIMESTAMPS").as_deref() == Ok("1");
    let mut timer = s.liquid.as_ref().filter(|_| timed).map(|lens| timing::Timer::new(lens.timing_context())).transpose()?;
    let mut gpu_times = Vec::new();
    let mut costs = Vec::new();
    let mut intervals = Vec::new();
    let mut run = |duration: Duration| {
        redraws = 0;
        if let Some(t) = &mut timer {
            t.start_interval();
        }
        gpu_times.clear();
        costs.clear();
        intervals.clear();
        let start = Instant::now();
        let mut last = None;
        let mut phase = usize::MAX;
        let mut due = start;
        while start.elapsed() < duration {
            let now = Instant::now();
            let before = smooth_compose::submissions();
            let elapsed = now - start;
            let step = (elapsed.as_millis() / 500 % 4) as usize;
            if zones {
                let step = (elapsed.as_millis() / 120) as usize;
                if phase != step {
                    phase = step;
                    if let Some(window) = &background {
                        window.paint(step / 8 % 4, step.is_multiple_of(2));
                    }
                }
            }
            if active {
                if !zones && step != phase {
                    phase = step;
                    shown.panel = match step {
                        0 | 2 => {
                            let i = if step == 0 { Island::Memory } else { Island::Cpu };
                            Some(Panel { what: What::Widget(i), monitor: id, from: s.island(i).unwrap() })
                        }
                        _ => None,
                    };
                    s.refresh(&st, motion, &shown, views::topic::VIEW).unwrap();
                }
                // A moving composition visual is submitted in *all* variants, even flat.
                let angle = elapsed.as_secs_f32() * std::f32::consts::PI;
                if !zones {
                    s.bars.SetOffset(windows_numerics::Vector3 { X: 0., Y: -4. - 4. * angle.sin(), Z: 0. }).unwrap();
                }
                let x = 960. + 330. * angle.sin();
                if !zones {
                    s.magnify(Some(x), motion);
                }
                let lens_start = smooth_compose::submissions();
                if let Some(t) = &mut timer {
                    t.begin(&mut gpu_times).expect("GPU query");
                }
                s.tick(now, &st, true, (!zones).then_some((x, 1042.)));
                if let Some(t) = &mut timer {
                    t.end(lens_start != smooth_compose::submissions());
                }
                costs.push(now.elapsed().as_secs_f64() * 1000.);
                if let Some(t) = last {
                    intervals.push(now.duration_since(t).as_secs_f64() * 1000.);
                }
                last = Some(now);
                let frame = Duration::from_secs_f64(1. / hz);
                due += frame;
                if due < now {
                    due = now + frame;
                }
            } else {
                due = s.tick(now, &st, true, None).unwrap_or(start + duration);
            }
            if before != smooth_compose::submissions() {
                redraws += 1;
            }
            assert!(s.liquid_warning().is_none(), "unexpected fallback {:?}", s.liquid_warning());
            due = due.min(start + duration);
            while Instant::now() < due {
                clock.arm(Some(due));
                unsafe {
                    let mut msg = MSG::default();
                    assert!(GetMessageW(&mut msg, None, 0, 0).as_bool());
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
        start.elapsed().as_secs_f64()
    };
    run(Duration::from_secs(2));
    let a = smooth_platform::stats::GpuSnapshot::capture(&[dwm]);
    let first = Footprint::capture(std::iter::empty())?;
    smooth_compose::liquid::take_work();
    let elapsed = run(Duration::from_secs(seconds));
    let end = Footprint::capture(std::iter::empty())?;
    let b = smooth_platform::stats::GpuSnapshot::capture(&[dwm]);
    let reading = end.since(&first).expect("invalid CPU interval");
    let gpu = reading.gpu.expect("no Windows GPU engine or memory counters for this shell");
    let comp = b.zip(a).and_then(|(b, a)| b.since(&a, &[dwm]));
    let quantile = |v: &mut [f64], q: usize| {
        v.sort_by(f64::total_cmp);
        v.get(v.len() * q / 100).copied()
    };
    let work = smooth_compose::liquid::take_work();
    if st.cfg.look.rtx_glass && material == Glass::Liquid && active {
        assert!(work.rtx_dispatches > 0, "DXR did not run during the measurement");
    }
    if background.is_some() {
        assert!(s.liquid.as_ref().is_some_and(Liquid::capture_ready), "capture did not supply a texture");
    }
    let fps = costs.len() as f64 / elapsed;
    eprintln!(
        "GRAPHICS {}",
        serde_json::json!({"rtx":st.cfg.look.rtx_glass,"rtx_dispatches":work.rtx_dispatches,"ultra":st.cfg.look.ultra_glass,"copied_px":work.copied,"uploaded_px":work.uploaded,"top_updates":work.top,"bottom_updates":work.bottom,"mips":work.mips,"blur_pairs":work.blurs,"lens_px":work.drawn,"resizes":work.resizes,"scene":scene,"method":method,"target":hz,"active":active,"seconds":elapsed,"cpu":reading.cpu_percent,
        "ram":reading.private_bytes as f64/1048576.,"gpu":gpu.percent,"dwm":comp.map(|g|g.percent),"vram":gpu.dedicated as f64/1048576.,
        "shared":gpu.shared as f64/1048576.,"fps":fps,"paint_fps":redraws as f64/elapsed,"cpu_p50":quantile(&mut costs,50),"cpu_p95":quantile(&mut costs,95),
        "gpu_per_frame": if costs.is_empty(){None}else{Some(gpu.busy_ms/costs.len() as f64)},"interval_p95":quantile(&mut intervals,95),
        "gpu_samples":gpu_times.len(), "gpu_render_p50":quantile(&mut gpu_times,50), "gpu_render_p95":quantile(&mut gpu_times,95)})
    );
    drop(clock);
    win::destroy(host);
    Ok(())
}

// Cover the monitor with an app-owned, non-activating backdrop before creating the overlay.
// Only counters leave this test. No frames are saved or read back.
struct TestBackdrop(windows::Win32::Foundation::HWND);

impl TestBackdrop {
    fn new() -> Result<Self> {
        unsafe {
            let hwnd = CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST, w!("Static"), None, WS_POPUP | WS_VISIBLE, 0, 0, 1920, 1080, None, None, None, None)?;
            Ok(Self(hwnd))
        }
    }

    fn paint(&self, phase: usize, bright: bool) {
        use windows::Win32::Foundation::{COLORREF, RECT};
        use windows::Win32::Graphics::Gdi::*;
        unsafe {
            let dc = GetDC(Some(self.0));
            let brush = CreateSolidBrush(COLORREF(if bright { 0x806452 } else { 0x453766 }));
            for y in match phase {
                0 => &[520][..],
                1 => &[16],
                2 => &[1032],
                _ => &[16, 1032],
            } {
                FillRect(dc, &RECT { left: 890, right: 1030, top: *y, bottom: y + 24 }, brush);
            }
            let _ = DeleteObject(brush.into());
            ReleaseDC(Some(self.0), dc);
        }
    }
}

impl Drop for TestBackdrop {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}
