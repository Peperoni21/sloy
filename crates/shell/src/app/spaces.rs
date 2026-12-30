use super::*;
use smooth_core::spaces::{self, Space, Stand};
use std::collections::HashSet;

pub(super) struct Restore {
    name: String,
    known: HashSet<isize>,
    remaining: Vec<Stand>,
    until: Instant,
}

fn displays() -> Vec<(isize, String, Rect)> {
    util::monitors().into_iter().filter_map(|m| Some((m.id, util::display_key(&m.name), wins::work_area(m.id)?))).collect()
}

fn place(window: isize, stand: &Stand, displays: &[(isize, String, Rect)]) -> bool {
    let Some((id, _, work)) = displays.iter().find(|(_, key, _)| *key == stand.screen).or_else(|| displays.first()) else { return false };
    let seen = stand.fit(*work);
    if let Some((now, maximized)) = wins::position(window) {
        let there = if maximized { work.contains(now.cx(), now.cy()) } else { now == seen };
        if maximized == stand.maximized && there {
            return true;
        }
    }
    wins::restore_position(window, *id, seen, stand.maximized)
}

impl App {
    pub(crate) fn save_space(&mut self, name: String) {
        let name: String = name.trim().chars().take(64).collect();
        if name.is_empty() || self.st.cfg.spaces.len() >= 9 || self.st.cfg.spaces.iter().any(|s| s.name.eq_ignore_ascii_case(&name)) {
            self.say(tr("Choose a different name"), tr("Each workspace needs a unique name."));
            return;
        }
        self.windows();
        let displays = displays();
        let windows = self
            .st
            .wins
            .iter()
            .filter_map(|w| {
                let app = self.st.owner.get(&w.hwnd)?.clone();
                if self.st.app(&app).is_none() && !app.contains(":\\") {
                    return None;
                }
                let (_, key, work) = displays.iter().find(|(id, _, _)| *id == w.monitor)?;
                let (seen, maximized) = wins::position(w.hwnd)?;
                Some(Stand::from_window(app, key.clone(), seen, *work, maximized))
            })
            .take(64)
            .collect::<Vec<_>>();
        if windows.is_empty() {
            self.say(tr("No windows to save"), "");
            return;
        }
        self.set(|c| c.spaces.push(Space { name, windows }));
        self.st.drafts.remove(&Field::SpaceName);
        self.dirty |= topic::EDIT;
    }

    pub(crate) fn open_space(&mut self, index: usize) {
        let Some(space) = self.st.cfg.spaces.get(index).cloned() else { return };
        if self.game.is_some() || self.space_restore.as_ref().is_some_and(|r| r.name == space.name) {
            return;
        }
        self.windows();
        let displays = displays();
        if displays.is_empty() {
            return;
        }
        let open: Vec<_> = self.st.wins.iter().filter_map(|w| Some((w.hwnd, self.st.owner.get(&w.hwnd)?.as_str()))).collect();
        let known = open.iter().map(|(h, _)| *h).collect();
        let matched = spaces::deal(&space.windows, open);
        let mut remaining = Vec::new();
        let mut refused = false;
        for (stand, window) in space.windows.into_iter().zip(&matched) {
            if let Some(window) = window {
                refused |= !place(*window, &stand, &displays);
            } else {
                remaining.push(stand);
            }
        }
        if !remaining.is_empty() {
            self.expect();
        }
        self.close(false);
        if let Some(h) = matched.into_iter().flatten().next().filter(|_| !self.run.hands_off) {
            wins::activate(h);
        }
        if refused {
            self.say(tr("Some windows could not be moved"), "");
        }
        if remaining.is_empty() {
            self.space_restore = None;
            self.cancel(Tick::Space);
            return;
        }
        // A second workspace may want an app already being started by the first.
        let previous = self.space_restore.take();
        let launch: Vec<_> = remaining.iter().filter(|stand| !previous.as_ref().is_some_and(|r| r.remaining.iter().any(|s| s.app == stand.app))).map(|stand| stand.app.clone()).collect();
        self.space_restore = Some(Restore { name: space.name, known, remaining, until: Instant::now() + Duration::from_secs(20) });
        self.later(Tick::Space, 300);
        if !launch.is_empty() {
            for id in &launch {
                self.starts(id);
            }
            util::thread("workspace", move || {
                for app in launch {
                    os::apps::launch(&app, false);
                }
            });
        }
    }

    pub(super) fn restore_space(&mut self) {
        let Some(mut pending) = self.space_restore.take() else { return };
        if self.game.is_some() {
            return;
        }
        self.windows();
        let displays = displays();
        let open = self.st.wins.iter().filter(|w| !pending.known.contains(&w.hwnd)).filter_map(|w| Some((w.hwnd, self.st.owner.get(&w.hwnd)?.as_str()))).collect();
        let mut matched = spaces::deal(&pending.remaining, open).into_iter();
        let mut refused = false;
        pending.remaining.retain(|stand| {
            let Some(h) = matched.next().flatten() else { return true };
            pending.known.insert(h);
            refused |= !place(h, stand, &displays);
            false
        });
        if refused {
            self.say(tr("Some windows could not be moved"), "");
        }
        if pending.remaining.is_empty() {
            return;
        }
        if Instant::now() >= pending.until {
            self.say(tr("Some windows did not open"), &pending.name);
            return;
        }
        self.space_restore = Some(pending);
        self.later(Tick::Space, 450);
    }
}
