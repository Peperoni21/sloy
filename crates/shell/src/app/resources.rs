use super::{topic, App, Page, SetupStep, Tick, What};
use smooth_core::config::ResourceMode;
use smooth_platform::stats::{Footprint, Reading};
use std::time::Instant;

#[derive(Default, Clone, Copy)]
pub struct Hardware {
    pub threads: usize,
    pub gib: u64,
    pub battery: bool,
}

impl Hardware {
    pub fn detect(battery: bool) -> Self {
        use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        let mut mem = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        unsafe {
            let _ = GlobalMemoryStatusEx(&mut mem);
        }
        Self { threads: std::thread::available_parallelism().map_or(0, usize::from), gib: (mem.ullTotalPhys + (1 << 29)) >> 30, battery }
    }

    /// The sample measures this Layers configuration, not game FPS.
    /// Use a conservative hardware baseline and only downgrade on pressure.
    pub fn advice(self, measured: Option<&Measurement>, current: ResourceMode, hz: f64) -> (ResourceMode, &'static str) {
        use ResourceMode::*;
        let limited = matches!(self.gib, 1..=4) || matches!(self.threads, 1..=2);
        let budget = 1000. / current.glass_hz(hz).clamp(30., 240.);
        let pressure = measured.is_some_and(|m| m.usage.cpu_percent >= 15. || m.usage.gpu.is_some_and(|g| g.percent >= 35.) || m.fps >= 8. && m.cpu_p95.is_some_and(|ms| ms >= budget * 0.85));
        if limited || pressure && current.opaque() {
            (SuperPerformance, "Flat panels leave more resources for apps.")
        } else if pressure {
            (Performance, "The test showed high load. Try switching off glass.")
        } else if self.battery || matches!(self.gib, 1..=8) || matches!(self.threads, 1..=4) {
            (Performance, "Reduce power use and keep animations.")
        } else if self.threads >= 12
            && self.gib >= 16
            && measured.is_some_and(|m| m.fps >= 8. && m.cpu_p95.is_some_and(|ms| ms < 450. / hz.clamp(60., 240.)) && m.usage.cpu_percent < 6. && m.usage.gpu.is_some_and(|g| g.percent < 15.))
            && !current.opaque()
        {
            (Quality, "The test left room for more effects.")
        } else {
            (Balanced, "Keep glass with less frequent background updates.")
        }
    }
}

pub struct Measurement {
    pub usage: Reading,
    pub fps: f64,
    pub cpu_p95: Option<f64>,
}

#[derive(Default)]
pub struct Comparison {
    pub results: Vec<(ResourceMode, Option<Measurement>)>,
    pub pending: bool,
    pub hardware: Hardware,
    request: Option<Instant>,
    start: Option<(Footprint, Instant)>,
    frames: Vec<f64>,
}

impl Comparison {
    pub fn progress(&self) -> f32 {
        self.start.as_ref().map_or(0., |(_, at)| (at.elapsed().as_secs_f32() / 3.).min(1.))
    }
    pub(super) fn begin_frame(&self) -> Option<(u64, Instant)> {
        self.start.as_ref().filter(|_| self.request.is_none()).map(|_| (smooth_compose::submissions(), Instant::now()))
    }

    pub(super) fn end_frame(&mut self, start: Option<(u64, Instant)>) {
        if let Some((id, at)) = start {
            if id != smooth_compose::submissions() {
                self.frames.push(at.elapsed().as_secs_f64() * 1000.);
            }
        }
    }
}

pub fn is_comparison(panel: Option<&What>) -> bool {
    matches!(panel, Some(What::Settings(Page::Resources) | What::Welcome(SetupStep::Resources)))
}

impl App {
    pub(super) fn comparing_resources(&self) -> bool {
        is_comparison(self.panel()) || self.shown.pin_for(&What::Settings(Page::Resources)).is_some()
    }

    pub fn measure_resources(&mut self) {
        if self.comparing_resources() {
            self.st.resources.start = None;
            self.st.resources.request = None;
            self.st.resources.pending = true;
            self.st.resources.hardware = Hardware::detect(self.st.battery.is_some_and(|b| !b.plugged || b.saver));
            self.dirty |= topic::VIEW;
            // Exclude the opening transition and the settings save from the sample.
            self.later(Tick::Resources, 1000);
        }
    }

    pub(super) fn sample_resources(&mut self) {
        if !self.comparing_resources() || !self.st.resources.pending {
            return;
        }
        let workers: Vec<_> = self.st.mods.worker_pids().chain(self.spotify.pid()).collect();
        let token = Instant::now();
        self.st.resources.request = Some(token);
        let link = self.link.clone();
        // Discovering GPU engines and WebView processes can take several
        // frames. Only take two snapshots and never block the UI thread.
        smooth_platform::util::thread("resource-sample", move || {
            link.send(crate::jobs::Msg::ResourceSample(token, Footprint::capture(workers.into_iter()).ok()));
        });
    }

    pub(super) fn resource_sample(&mut self, until: Instant, sample: Option<Footprint>) {
        if self.st.resources.request != Some(until) || !self.comparing_resources() {
            return;
        }
        let mode = self.st.cfg.general.resource_mode;
        let meter = &mut self.st.resources;
        meter.request = None;
        let reading = match (meter.start.take(), sample) {
            (None, Some(start)) => {
                meter.frames.clear();
                meter.start = Some((start, Instant::now()));
                self.after(Tick::Resources, 3000);
                if self.panel() == Some(&What::Welcome(SetupStep::Resources)) {
                    self.after(Tick::SetupAnimation, 0);
                }
                return;
            }
            (Some((start, at)), Some(end)) => end.since(&start).map(|usage| {
                let frames = &mut meter.frames;
                frames.sort_by(f64::total_cmp);
                Measurement { usage, fps: frames.len() as f64 / (until - at).as_secs_f64().max(0.001), cpu_p95: frames.get(frames.len() * 95 / 100).copied() }
            }),
            _ => None,
        };
        meter.pending = false;
        meter.results.retain(|(m, _)| *m != mode);
        meter.results.push((mode, reading));
        self.dirty |= topic::VIEW;
    }
}

#[test]
fn setup_advice_respects_memory_power_and_measured_pressure() {
    use ResourceMode::*;
    let pc = Hardware { threads: 16, gib: 32, battery: false };
    let mut m = Measurement {
        usage: Reading { cpu_percent: 2., private_bytes: 0, gpu: Some(smooth_platform::stats::GpuUsage { percent: 4., dedicated: 0, shared: 0, busy_ms: 0. }) },
        fps: 55.,
        cpu_p95: Some(2.),
    };
    assert_eq!(Hardware::default().advice(None, Balanced, 60.).0, Balanced);
    assert_eq!(Hardware { gib: 4, ..pc }.advice(None, Balanced, 60.).0, SuperPerformance);
    assert_eq!(Hardware { threads: 4, ..pc }.advice(None, Balanced, 60.).0, Performance);
    assert_eq!(Hardware { battery: true, ..pc }.advice(Some(&m), Balanced, 60.).0, Performance);
    assert_eq!(pc.advice(Some(&m), Balanced, 60.).0, Quality);
    m.usage.gpu = None;
    assert_eq!(pc.advice(Some(&m), Balanced, 60.).0, Balanced);
    m.cpu_p95 = Some(15.);
    assert_eq!(pc.advice(Some(&m), Quality, 60.).0, Performance);
    assert_eq!(pc.advice(Some(&m), Performance, 60.).0, SuperPerformance);
}
