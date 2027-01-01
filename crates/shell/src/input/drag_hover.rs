#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Goal {
    App(String, Vec<(isize, u32)>),
    Window(isize, u32),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Aim {
    pub gesture: u64,
    pub monitor: isize,
    pub goal: Goal,
}
use super::*;
#[derive(Default)]
pub struct Hover {
    pub aim: Option<Aim>,
    due: Option<Instant>,
    input: isize,
}
impl Hover {
    pub fn point(&mut self, aim: Option<Aim>, now: Instant) -> Option<u64> {
        if self.aim == aim {
            return None;
        }
        self.aim = aim;
        let delay = self.aim.as_ref().map(|a| match a.goal {
            Goal::App(..) => 450,
            Goal::Window(..) => 300,
        });
        self.due = delay.map(|n| now + Duration::from_millis(n));
        delay
    }
    pub fn fire(&mut self, now: Instant, current: &Aim) -> Option<Goal> {
        if self.aim.as_ref() != Some(current) || now < self.due? {
            return None;
        }
        self.due = None;
        Some(current.goal.clone())
    }
    pub fn highlights(&self, monitor: isize, app: &str) -> bool {
        self.due.is_some() && self.aim.as_ref().is_some_and(|a| a.monitor == monitor && matches!(&a.goal,Goal::App(id,_) if id==app))
    }
    pub fn preview(&self, monitor: isize, hwnd: isize) -> bool {
        self.due.is_some() && self.aim.as_ref().is_some_and(|a| a.monitor == monitor && matches!(a.goal,Goal::Window(h,_) if h==hwnd))
    }
}
impl App {
    fn locate_drop(&self, n: usize, gesture: u64, x: f32, y: f32) -> Option<(Aim, Rect)> {
        if crate::drop::rebuilding() || !self.st.cfg.general.drag_hover_windows || !matches!(self.grab, Grab::None) || self.shown.menu.is_some() {
            return None;
        }
        let s = &self.screens[n];
        let monitor = s.m.id;
        let (slot, Some(place)) = s.hit(&self.st, x, y)? else { return None };
        let (spot, r) = s.spot(slot, place)?;
        let goal = match (&spot.act, slot) {
            (Act::App(id), Slot::Bar(Island::Apps)) if spot.drag.as_ref() == Some(id) => {
                let windows = self.st.windows_on(id, monitor).iter().map(|w| (w.hwnd, w.pid)).collect();
                Goal::App(id.clone(), windows)
            }
            (Act::Window(h), Slot::Pop) if self.soft && matches!(self.panel(), Some(What::Windows(_))) => {
                let w = self.st.wins.iter().find(|w| w.hwnd == *h)?;
                Goal::Window(*h, w.pid)
            }
            _ => return None,
        };
        Some((Aim { monitor, gesture, goal }, r))
    }
    pub fn cancel_drag_hover(&mut self) {
        self.cancel(Tick::DragHover);
        if self.st.drag.aim.take().is_some() {
            self.st.drag = Default::default();
            self.hide_tip();
            self.dirty |= topic::APPS | topic::VIEW;
        }
    }
    pub fn file_hover(&mut self, h: isize, gesture: u64, at: Option<(i32, i32)>) -> bool {
        let Some(n) = self.index(h) else { return false };
        let found = at.and_then(|(x, y)| {
            let (x, y) = self.screens[n].point(x, y);
            self.locate_drop(n, gesture, x, y)
        });
        let Some((aim, r)) = found else {
            if at.is_none() && self.st.drag.aim.as_ref().is_some_and(|a| a.gesture != gesture) {
                return true;
            }
            self.cancel_drag_hover();
            if self.soft && matches!(self.panel(), Some(What::Windows(_))) {
                self.after(Tick::Unhover, 200);
                if at.is_some_and(|(x, y)| {
                    let (x, y) = self.screens[n].point(x, y);
                    matches!(self.screens[n].hit(&self.st, x, y), Some((Slot::Bar(Island::Pill), _)))
                }) {
                    self.close(false);
                    return false;
                }
                return true;
            }
            return false;
        };
        self.cancel(Tick::Unhover);
        if self.st.drag.aim.as_ref() == Some(&aim) {
            return true;
        }
        if self.soft && matches!(&aim.goal,Goal::App(id,_) if self.panel()!=Some(&What::Windows(id.clone()))) {
            self.close(false);
        }
        self.cancel_drag_hover();
        if let Goal::App(_, windows) = &aim.goal {
            let msg = if windows.is_empty() { tr("No open windows") } else { tr("Hold to show the window") };
            self.shown.tip = Some(Panel { what: What::Tip(msg.into()), monitor: aim.monitor, from: r });
        }
        self.st.drag.input = h;
        if let Some(ms) = self.st.drag.point(Some(aim), Instant::now()) {
            self.later(Tick::DragHover, ms);
        }
        self.dirty |= topic::VIEW | topic::APPS;
        true
    }
    pub fn drag_due(&mut self) {
        let Some(n) = self.index(self.st.drag.input) else { return self.cancel_drag_hover() };
        let Some(old) = self.st.drag.aim.as_ref() else { return };
        let s = &self.screens[n];
        let (x, y) = util::cursor();
        let (x, y) = s.point(x - s.m.x, y - s.m.y);
        let Some((current, r)) = self.locate_drop(n, old.gesture, x, y) else { return self.cancel_drag_hover() };
        let Some(goal) = self.st.drag.fire(Instant::now(), &current) else { return self.cancel_drag_hover() };
        self.dirty |= topic::VIEW | topic::APPS;
        if matches!(&goal,Goal::App(_,v) if v.is_empty()) {
            return;
        }
        self.hide_tip();
        let target = match goal {
            Goal::App(id, v) if v.len() > 1 => {
                if self.soft || self.panel().is_none() {
                    self.open_soft(What::Windows(id), current.monitor, r);
                }
                return;
            }
            Goal::App(_, v) => v[0],
            Goal::Window(h, pid) => (h, pid),
        };
        if self.soft {
            self.close(false);
        }
        // The OLE source owns the input stream. Unlike a deliberate click,
        // a hover must never synthesize input to win foreground permission.
        use windows::Win32::UI::WindowsAndMessaging::{IsIconic, SetForegroundWindow, ShowWindowAsync, SW_RESTORE};
        let w = util::hwnd(target.0);
        crate::search::activate_checked(
            target.1,
            || wins::pid(w),
            || unsafe {
                if SetForegroundWindow(w).as_bool() && IsIconic(w).as_bool() && wins::pid(w) == target.1 {
                    let _ = ShowWindowAsync(w, SW_RESTORE);
                }
            },
        );
    }
}
#[test]
fn drag_hover_deadlines_once_and_retarget() {
    use std::time::{Duration, Instant};
    let now = Instant::now();
    let at = |n| now + Duration::from_millis(n);
    let mut h = Hover::default();
    let a = Aim { gesture: 1, monitor: 1, goal: Goal::App("A".into(), vec![(11, 3)]) };
    let b = Aim { goal: Goal::App("B".into(), vec![(21, 4)]), ..a.clone() };
    assert_eq!(h.point(Some(a.clone()), now), Some(450));
    assert_eq!(h.point(Some(b.clone()), at(449)), Some(450));
    assert!(h.fire(at(450), &b).is_none());
    assert_eq!(h.fire(at(899), &b), Some(b.goal.clone()));
    for i in 0..5 {
        assert!(h.point(Some(b.clone()), at(900 + i)).is_none());
        assert!(h.fire(at(1500 + i), &b).is_none());
    }
    h.point(Some(a.clone()), at(1600));
    h.point(None, at(2049));
    assert!(h.fire(at(2050), &a).is_none());
}
#[test]
fn drag_hover_two_windows_and_stale_identity() {
    use std::time::{Duration, Instant};
    let mut h = Hover::default();
    let now = Instant::now();
    let at = |n| now + Duration::from_millis(n);
    let app = Aim { gesture: 2, monitor: 10, goal: Goal::App("editor".into(), vec![(5, 1), (6, 2)]) };
    let w = Aim { goal: Goal::Window(6, 2), ..app.clone() };
    h.point(Some(app.clone()), now);
    assert_eq!(h.fire(at(450), &app), Some(app.goal.clone()));
    assert_eq!(h.point(Some(w.clone()), at(450)), Some(300));
    assert!(h.fire(at(749), &w).is_none());
    assert_eq!(h.fire(at(750), &w), Some(Goal::Window(6, 2)));
    for changed in [Aim { monitor: 20, ..w.clone() }, Aim { gesture: 3, ..w.clone() }, Aim { goal: Goal::Window(6, 44), ..w.clone() }] {
        let mut h = Hover::default();
        h.point(Some(w.clone()), now);
        assert!(h.fire(at(300), &changed).is_none());
    }
}
