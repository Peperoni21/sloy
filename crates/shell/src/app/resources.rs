use super::{topic, App, Page, SetupStep, Tick, What};
use smooth_core::config::ResourceMode;
use smooth_platform::stats::{Footprint, Reading};
use std::time::Instant;

pub struct Measurement {
    pub usage: Reading,
    pub fps: f64,
    pub cpu_p95: Option<f64>,
}

#[derive(Default)]
pub struct Comparison {
    pub results: Vec<(ResourceMode, Option<Measurement>)>,
    pub pending: bool,
    request: Option<Instant>,
    start: Option<(Footprint, Instant)>,
    frames: Vec<f64>,
}

impl Comparison {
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
            self.dirty |= topic::VIEW;
            // Exclude the opening transition and the settings save from the sample.
            self.later(Tick::Resources, 1000);
        }
    }

    pub(super) fn sample_resources(&mut self) {
        if !self.comparing_resources() || !self.st.resources.pending {
            return;
        }
        let workers: Vec<_> = self.st.mods.worker_pids().collect();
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
