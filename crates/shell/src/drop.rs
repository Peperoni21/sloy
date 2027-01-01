//! Files and text dragged onto the bar from other programs.
use crate::win::{push, Ev};
use smooth_core::Rect;
use smooth_platform::clipboard;
use smooth_platform::util::hwnd;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Files,
    Text,
}

#[derive(Default)]
struct Zones {
    revision: u64,
    enabled: bool,
    stash: bool,
    protected: Vec<Rect>,
    stale: bool,
    disabled_at: u64,
}
thread_local! {
    static ZONES:RefCell<HashMap<isize,Zones>>=RefCell::new(HashMap::new());
    static REBUILDING: Cell<bool> = const { Cell::new(false) };
    static FILE_OVER: Cell<bool> = const { Cell::new(false) };
    static CANCELLED: Cell<bool> = const { Cell::new(false) };
    static SERIAL:Cell<u64>=const{Cell::new(0)};
}
pub fn rebuilding() -> bool {
    REBUILDING.get()
}
pub fn geometry_ready() {
    REBUILDING.set(false);
}
fn held() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_LBUTTON, VK_RBUTTON};
    crate::win::held(VK_LBUTTON) || crate::win::held(VK_RBUTTON)
}
/// Only armed if file hover was switched off during a gesture. A leave across
/// surfaces isn't an end-of-drag notification, but releasing the button is.
pub fn wait_for_release() -> bool {
    if CANCELLED.get() && !held() {
        CANCELLED.set(false);
    }
    CANCELLED.get()
}
pub fn publish(win: isize, enabled: bool, stash: bool, protected: Vec<Rect>) {
    ZONES.with_borrow_mut(|map| {
        let z = map.entry(win).or_default();
        if z.protected != protected || z.enabled != enabled || z.stash != stash || z.stale != rebuilding() {
            let revision = z.revision.wrapping_add(1);
            let disabled_at = if z.enabled && !enabled {
                if FILE_OVER.get() || held() {
                    CANCELLED.set(true);
                }
                revision
            } else {
                z.disabled_at
            };
            *z = Zones { revision, enabled, stash, protected, stale: rebuilding(), disabled_at };
        }
    });
}
pub fn stale() {
    REBUILDING.set(true);
    ZONES.with_borrow_mut(|m| {
        for z in m.values_mut() {
            z.stale = true;
        }
    });
}

fn route(files: bool, enabled: bool, blocked: bool, stash: bool, allowed: DROPEFFECT) -> DROPEFFECT {
    if allowed.0 & DROPEFFECT_COPY.0 != 0 && (!enabled || stash) && !(files && enabled && blocked) {
        DROPEFFECT_COPY
    } else {
        DROPEFFECT_NONE
    }
}
impl Zones {
    fn effect(&self, kind: Kind, at: (i32, i32), allowed: DROPEFFECT, started: u64) -> DROPEFFECT {
        if self.stale || kind == Kind::Files && self.disabled_at > started {
            return DROPEFFECT_NONE;
        }
        let blocked = self.protected.iter().any(|r| r.contains(at.0 as f32, at.1 as f32));
        route(kind == Kind::Files, self.enabled, blocked, self.stash, allowed)
    }
}
use std::sync::atomic::Ordering::Relaxed;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::*;

#[implement(IDropTarget)]
struct Target {
    win: isize,
    /// Whether there is anything we can keep in what is being dragged.
    kind: Cell<Option<Kind>>,
    gesture: Cell<u64>,
    revision: Cell<u64>,
    /// Draws the dragged picture under the pointer, as Explorer does.
    helper: Option<IDropTargetHelper>,
}

fn format(cf: CLIPBOARD_FORMAT) -> FORMATETC {
    FORMATETC { cfFormat: cf.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 }
}
fn files(d: &IDataObject) -> Vec<String> {
    unsafe {
        let Ok(mut m) = d.GetData(&format(CF_HDROP)) else { return vec![] };
        let v = if m.tymed == TYMED_HGLOBAL.0 as u32 { clipboard::dropped(HDROP(m.u.hGlobal.0)) } else { vec![] };
        ReleaseStgMedium(&mut m);
        v
    }
}
fn text(d: &IDataObject) -> Option<String> {
    unsafe {
        let mut m = d.GetData(&format(CF_UNICODETEXT)).ok()?;
        let s = if m.tymed == TYMED_HGLOBAL.0 as u32 { clipboard::text_in(m.u.hGlobal) } else { None };
        ReleaseStgMedium(&mut m);
        s
    }
}

impl Target {
    fn over(&self, pt: &POINTL) -> (i32, i32) {
        let mut p = POINT { x: pt.x, y: pt.y };
        unsafe {
            let _ = ScreenToClient(hwnd(self.win), &mut p);
        }
        (p.x, p.y)
    }
    fn effect(&self, at: (i32, i32), allowed: DROPEFFECT) -> DROPEFFECT {
        let Some(kind) = self.kind.get() else { return DROPEFFECT_NONE };
        if crate::take::OURS.load(Relaxed) || kind == Kind::Files && (CANCELLED.get() || self.revision.get() == 0) {
            return DROPEFFECT_NONE;
        }
        ZONES.with_borrow(|m| m.get(&self.win).map_or(DROPEFFECT_NONE, |z| z.effect(kind, at, allowed, self.revision.get())))
    }
    fn notify(&self, at: Option<(i32, i32)>) {
        if let Some(kind) = self.kind.get() {
            push(Ev::Drag(self.win, self.gesture.get(), kind, at));
        }
        if at.is_none() {
            self.kind.set(None);
            FILE_OVER.set(false);
        }
    }
}
impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, d: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, pt: &POINTL, out: *mut DROPEFFECT) -> Result<()> {
        let at = self.over(pt);
        let kind = d
            .as_ref()
            .filter(|_| !crate::take::OURS.load(Relaxed))
            .and_then(|d| unsafe { [(CF_HDROP, Kind::Files), (CF_UNICODETEXT, Kind::Text)].into_iter().find(|(cf, _)| d.QueryGetData(&format(*cf)) == S_OK).map(|(_, k)| k) });
        self.kind.set(kind);
        FILE_OVER.set(kind == Some(Kind::Files));
        self.gesture.set(SERIAL.with(|v| {
            let next = v.get().wrapping_add(1);
            v.set(next);
            next
        }));
        self.revision.set(if CANCELLED.get() { 0 } else { ZONES.with_borrow(|m| m.get(&self.win).map_or(0, |z| z.revision)) });
        unsafe {
            *out = self.effect(at, *out);
            if let (Some(h), Some(d)) = (&self.helper, d.as_ref()) {
                let _ = h.DragEnter(hwnd(self.win), d, &POINT { x: pt.x, y: pt.y }, *out);
            }
        }
        self.notify(Some(at));
        Ok(())
    }
    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, pt: &POINTL, out: *mut DROPEFFECT) -> Result<()> {
        let at = self.over(pt);
        unsafe {
            *out = self.effect(at, *out);
            if let Some(h) = &self.helper {
                let _ = h.DragOver(&POINT { x: pt.x, y: pt.y }, *out);
            }
        }
        self.notify(Some(at));
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> {
        self.notify(None);
        if let Some(h) = &self.helper {
            unsafe {
                let _ = h.DragLeave();
            }
        }
        Ok(())
    }
    fn Drop(&self, d: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, pt: &POINTL, out: *mut DROPEFFECT) -> Result<()> {
        let at = self.over(pt);
        let allowed = unsafe { *out };
        let mut effect = DROPEFFECT_NONE;
        if let Some(d) = d.as_ref() {
            if self.effect(at, allowed) == DROPEFFECT_COPY {
                let (paths, value) = match self.kind.get() {
                    Some(Kind::Files) => (files(d), None),
                    Some(Kind::Text) => (vec![], text(d).filter(|s| !s.trim().is_empty())),
                    None => (vec![], None),
                };
                // GetData can pump messages. Recheck the latest geometry before acknowledging a copy.
                if (!paths.is_empty() || value.is_some()) && self.effect(at, allowed) == DROPEFFECT_COPY {
                    effect = DROPEFFECT_COPY;
                    push(Ev::StashDrop(self.win, at, paths, value));
                }
            }
            if let Some(h) = &self.helper {
                unsafe {
                    let _ = h.Drop(d, &POINT { x: pt.x, y: pt.y }, effect);
                }
            }
        }
        unsafe {
            *out = effect;
        }
        CANCELLED.set(false);
        self.notify(None);
        Ok(())
    }
}

/// Let things be dropped on a window.
pub fn accept(win: isize) {
    unsafe {
        let helper = CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER).ok();
        let t: IDropTarget = Target { win, kind: Cell::new(None), gesture: Cell::new(0), revision: Cell::new(0), helper }.into();
        let _ = RegisterDragDrop(hwnd(win), &t);
    }
}
pub fn refuse(win: isize) {
    ZONES.with_borrow_mut(|m| m.remove(&win));
    unsafe {
        let _ = RevokeDragDrop(hwnd(win));
    }
}

#[test]
fn drag_hover_source_mask_and_actual_drop() {
    assert_eq!(route(true, true, true, true, DROPEFFECT_COPY), DROPEFFECT_NONE);
    assert_eq!(route(true, true, false, true, DROPEFFECT_COPY), DROPEFFECT_COPY);
    assert_eq!(route(true, false, false, true, DROPEFFECT_MOVE), DROPEFFECT_NONE);
    assert_eq!(route(false, true, true, true, DROPEFFECT_COPY), DROPEFFECT_COPY);
    assert_eq!(route(true, true, false, false, DROPEFFECT_COPY), DROPEFFECT_NONE);
}

#[test]
fn drag_hover_final_coordinates_and_revision() {
    let mut z = Zones { revision: 2, enabled: true, stash: true, protected: vec![smooth_core::rect(10., 10., 40., 40.)], ..Default::default() };
    assert_eq!(z.effect(Kind::Files, (20, 90), DROPEFFECT_COPY, 1), DROPEFFECT_COPY);
    assert_eq!(z.effect(Kind::Files, (20, 20), DROPEFFECT_COPY, 1), DROPEFFECT_NONE);
    assert_eq!(z.effect(Kind::Text, (20, 20), DROPEFFECT_COPY, 1), DROPEFFECT_COPY);
    z.stale = true;
    assert_eq!(z.effect(Kind::Files, (20, 90), DROPEFFECT_COPY, 1), DROPEFFECT_NONE);
    z.stale = false;
    z.disabled_at = 3;
    z.enabled = false;
    assert_eq!(z.effect(Kind::Files, (20, 20), DROPEFFECT_COPY, 1), DROPEFFECT_NONE);
    assert_eq!(z.effect(Kind::Files, (20, 20), DROPEFFECT_COPY, 3), DROPEFFECT_COPY);
}

#[test]
#[ignore = "Disposable Windows OLE host with a shell data object"]
fn drag_hover_native_ole() -> Result<()> {
    use crate::win;
    assert!(smooth_platform::util::home_override().is_some());
    let root = smooth_platform::util::data_dir();
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join("sample.txt");
    std::fs::write(&path, "demo").unwrap();
    unsafe {
        OleInitialize(None)?;
        win::register()?;
        let win = win::host()?;
        let target: IDropTarget = Target { win, kind: Cell::new(None), gesture: Cell::new(0), revision: Cell::new(0), helper: None }.into();
        let data = crate::take::files(&[path.to_string_lossy().into_owned()])?;
        let text = crate::take::text("hello")?;
        let keys = MODIFIERKEYS_FLAGS(0);
        let point = |x| POINTL { x, y: 15 };
        let drag = |obj: &IDataObject, allowed: DROPEFFECT, x: i32, expected: DROPEFFECT| -> Result<()> {
            let mut effect = allowed;
            target.DragEnter(obj, keys, point(100), &mut effect)?;
            effect = allowed;
            target.DragOver(keys, point(100), &mut effect)?;
            effect = allowed;
            target.Drop(obj, keys, point(x), &mut effect)?;
            assert_eq!(effect, expected);
            Ok(())
        };
        let seq = windows::Win32::System::DataExchange::GetClipboardSequenceNumber();
        publish(win, true, true, vec![smooth_core::rect(0., 0., 40., 40.)]);
        drag(&data, DROPEFFECT_COPY, 10, DROPEFFECT_NONE)?;
        drag(&data, DROPEFFECT_MOVE, 100, DROPEFFECT_NONE)?;
        drag(&data, DROPEFFECT_COPY, 100, DROPEFFECT_COPY)?;
        drag(&text, DROPEFFECT_COPY, 100, DROPEFFECT_COPY)?;
        let mut allowed = DROPEFFECT_COPY;
        target.DragEnter(&data, keys, point(100), &mut allowed)?;
        target.DragLeave()?;
        crate::take::OURS.store(true, Relaxed);
        drag(&data, DROPEFFECT_COPY, 100, DROPEFFECT_NONE)?;
        crate::take::OURS.store(false, Relaxed);
        let mut effect = DROPEFFECT_COPY;
        target.DragEnter(&data, keys, point(10), &mut effect)?;
        publish(win, false, true, vec![]);
        target.DragLeave()?;
        drag(&data, DROPEFFECT_COPY, 10, DROPEFFECT_NONE)?;
        let mut received = vec![];
        while let Some(e) = win::next() {
            if let Ev::StashDrop(_, at, f, t) = e {
                received.push((at, f, t));
            }
        }
        assert_eq!(received.len(), 2);
        assert_eq!(received[0].0, (100, 15));
        assert_eq!(received[0].1.len(), 1);
        assert_eq!(received[1].2.as_deref(), Some("hello"));
        assert_eq!(seq, windows::Win32::System::DataExchange::GetClipboardSequenceNumber());
        assert_eq!(std::fs::read_to_string(path).unwrap(), "demo");
        win::destroy(win);
    }
    Ok(())
}

#[test]
fn drag_hover_hold_stale_through_unrelated_repaint() {
    publish(43, true, true, vec![]);
    stale();
    publish(43, true, true, vec![]);
    ZONES.with_borrow(|m| assert_eq!(m[&43].effect(Kind::Files, (100, 100), DROPEFFECT_COPY, 1), DROPEFFECT_NONE));
    geometry_ready();
    publish(43, true, true, vec![]);
    ZONES.with_borrow(|m| assert_eq!(m[&43].effect(Kind::Files, (100, 100), DROPEFFECT_COPY, 1), DROPEFFECT_COPY));
}
