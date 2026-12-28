//! Saved window layouts, adapted from basarersek/smooth 0.8.1.
//! Persist monitor-relative rectangles and app IDs, never transient HWNDs.
use crate::{rect, Rect};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Space {
    pub name: String,
    pub windows: Vec<Stand>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stand {
    pub app: String,
    pub screen: String,
    pub part: [f32; 4],
    pub maximized: bool,
}

impl Stand {
    pub fn from_window(app: String, screen: String, visible: Rect, work: Rect, maximized: bool) -> Self {
        let part = [(visible.x - work.x) / work.w, (visible.y - work.y) / work.h, visible.w / work.w, visible.h / work.h];
        let mut stand = Self { app, screen, part, maximized };
        stand.repair();
        stand
    }

    pub fn repair(&mut self) {
        if !self.part.iter().all(|v| v.is_finite()) {
            self.part = [0., 0., 1., 1.];
        }
        let [x, y, w, h] = self.part;
        let (w, h) = (w.clamp(0.05, 1.), h.clamp(0.05, 1.));
        self.part = [x.clamp(0., 1. - w), y.clamp(0., 1. - h), w, h];
    }

    pub fn fit(&self, work: Rect) -> Rect {
        let [x, y, w, h] = self.part;
        let left = (work.x + x * work.w).round();
        let top = (work.y + y * work.h).round();
        let right = (work.x + (x + w) * work.w).round();
        let bottom = (work.y + (y + h) * work.h).round();
        rect(left, top, right - left, bottom - top)
    }
}

/// One open window may satisfy only one saved position.
pub fn deal(stands: &[Stand], mut open: Vec<(isize, &str)>) -> Vec<Option<isize>> {
    stands.iter().map(|s| open.iter().position(|(_, app)| *app == s.app).map(|i| open.remove(i).0)).collect()
}

#[test]
fn spaces_fit_a_different_work_area_and_use_each_window_once() {
    let a = rect(-1920., 0., 1920., 1040.);
    let b = rect(0., 40., 1280., 720.);
    let stand = Stand::from_window("editor".into(), "left".into(), rect(-960., 0., 960., 1040.), a, false);
    assert_eq!(stand.fit(b), rect(640., 40., 640., 720.));
    let stands = vec![stand; 3];
    assert_eq!(deal(&stands, vec![(3, "editor"), (4, "browser"), (5, "editor")]), [Some(3), Some(5), None]);
}
