//! An HWND cannot follow a composition clip. Hand its current frame to the
//! outgoing page, slide it behind the bar, then reuse it on a warm reopen.
use super::{reflection, App, Island, Phase, Tick, What};
use crate::{views::topic, win};
use smooth_platform::{
    image::{decode_stream, Pixels},
    util,
};
use std::cell::Cell;
use std::rc::Rc;
use webview2_com::{CapturePreviewCompletedHandler, Microsoft::Web::WebView2::Win32::*};
use windows::core::*;
use windows::Win32::{Foundation::E_FAIL, UI::Shell::SHCreateMemStream};

type Preview = Rc<Cell<Option<Result<Pixels>>>>;

/// One document and its edge colours, owned by the parked player.
pub struct Still {
    pub image: Rc<smooth_compose::Bitmap>,
    pub palette: Vec<smooth_core::color::Color>,
}

pub struct Fold {
    pub input: isize,
    stage: Stage,
}

enum Stage {
    Capturing(Preview),
    Mounted,
    Sliding,
}

// Only a frame of the music site, in memory. Never capture the desktop or
// sign-in pages. Abandon the callback if the user reopens or changes screens.
pub(super) fn preview(web: &ICoreWebView2) -> Result<Preview> {
    let sink: Preview = Rc::default();
    let weak = Rc::downgrade(&sink);
    unsafe {
        let stream = SHCreateMemStream(None).ok_or_else(|| Error::from(E_FAIL))?;
        let source = stream.clone();
        let done = CapturePreviewCompletedHandler::create(Box::new(move |result| {
            if let Some(slot) = weak.upgrade() {
                slot.set(Some(result.and_then(|_| decode_stream(&source))));
                win::push(win::Ev::MusicFrame);
            }
            Ok(())
        }));
        web.CapturePreview(COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_JPEG, &stream, &done)?;
    }
    Ok(sink)
}

pub(super) fn music_source(p: &super::Player) -> Option<ICoreWebView2> {
    let web = unsafe { p.controller()?.CoreWebView2().ok()? };
    let mut uri = PWSTR::null();
    unsafe { web.Source(&mut uri).ok()? };
    reflection::on_music(&util::take(uri)).then_some(web)
}

impl App {
    pub fn start_music_fold(&mut self, monitor: isize) -> bool {
        // A floating player leaves with its popover. Only the expanded pill
        // needs a captured frame while it slides back into the bar.
        if self.motion.reduced || self.st.cfg.bar.floating_panels {
            return false;
        }
        let Some(p) = self.music.0.as_ref().filter(|p| p.phase.get() == Phase::Ready) else { return false };
        let Some((input, _, _)) = p.placed.get() else { return false };
        if !self.screen(monitor).is_some_and(|s| s.input == input) {
            return false;
        }
        if !p.visible.get() {
            // Reversed during reveal: the composited page is already in place.
            self.music_fold = Some(Fold { input, stage: Stage::Mounted });
            self.later(Tick::MusicFold, 0);
            return true;
        }
        let Some(web) = music_source(p) else { return false };
        let Ok(frame) = preview(&web) else { return false };
        self.music_fold = Some(Fold { input, stage: Stage::Capturing(frame) });
        self.later(Tick::MusicFold, 180); // timeout for an unresponsive renderer
        true
    }

    pub fn cancel_music_fold(&mut self) {
        if self.music_fold.take().is_some() {
            self.cancel(Tick::MusicFold);
            self.dirty |= topic::ALL;
        }
    }

    pub fn music_frame_ready(&mut self) {
        let Some(Fold { input, stage: Stage::Capturing(slot) }) = &self.music_fold else { return };
        let Some(result) = slot.take() else { return };
        let input = *input;
        let mounted = self.screens.iter_mut().find(|s| s.input == input).and_then(|s| {
            let p = self.music.0.as_ref()?;
            music_source(p)?;
            let (_, panel) = s.bar.iter_mut().find(|(i, p)| *i == Island::Pill && p.what == What::Music)?;
            let frame = result.ok()?;
            let image = smooth_compose::Bitmap::new(frame.w, frame.h, frame.bgra);
            panel.stage_music(&self.gfx, s.scale, &image).ok()?;
            let palette = panel.page.reflection.as_ref().map(|light| light.palette()).unwrap_or_default();
            p.last_frame.replace(Some(Rc::new(Still { image, palette })));
            Some(())
        });
        if mounted.is_some() {
            self.music_fold = Some(Fold { input, stage: Stage::Mounted });
            self.later(Tick::MusicFold, 22);
        } else {
            self.advance_music_fold();
        }
    }

    pub fn advance_music_fold(&mut self) {
        let Some(Fold { input, stage }) = self.music_fold.take() else { return };
        self.music.hide();
        if matches!(stage, Stage::Mounted) && self.shown.panel.is_none() && !self.motion.reduced {
            if let Some(s) = self.screens.iter_mut().find(|s| s.input == input) {
                let height = crate::views::bar::pill_height(&self.st, s.m.id);
                if let Some((_, panel)) = s.bar.iter_mut().find(|(i, p)| *i == Island::Pill && p.what == What::Music) {
                    let mut timing = self.motion.music_slide();
                    if panel.glass.refractive() {
                        let current = panel.glass.shape(std::time::Instant::now()).rect.h / s.scale;
                        timing = timing.for_distance(current - height, 584.);
                    }
                    if panel.slide_music(s.scale, timing, height).is_ok() {
                        s.mask(&self.st);
                        self.music_fold = Some(Fold { input, stage: Stage::Sliding });
                        self.at(Tick::MusicFold, std::time::Instant::now() + timing.narrow_at());
                        return;
                    }
                }
            }
        }
        // On timeout or a lost device, always return control to the bar.
        self.cancel(Tick::MusicFold);
        self.dirty |= topic::ALL;
    }
}
