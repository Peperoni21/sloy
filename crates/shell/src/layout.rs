//! Where the islands of one screen go.
use crate::state::State;
use crate::ui::Ctx;
use crate::views::{bar, home, quick, settings};
use smooth_compose::painter::Shared;
use smooth_core::config::{Edge, Hide, Island};
use smooth_core::layout::{fit_apps, Item, Placed};
use smooth_core::{rect, Rect};

pub const GAP: f32 = 8.0;
pub const MARGIN: f32 = 8.0;
/// The strip kept free for the bar, in Windows DIPs. SLOY's own size
/// setting does not change Explorer's work area or desktop icon grid.
pub const STRIP: f32 = bar::PILL_H + MARGIN * 2.0 - 4.0;

fn row_metrics(st: &State) -> (f32, f32) {
    let b = &st.cfg.bar;
    if b.reserve_space && b.hide == Hide::Never && st.cfg.general.replace_taskbar {
        let room = STRIP / st.cfg.general.size.factor();
        let height = bar::PILL_H.min(room - 2.0);
        (MARGIN.min(room - height), height)
    } else {
        (MARGIN, bar::PILL_H)
    }
}

pub fn resting_pill_height(st: &State) -> f32 {
    row_metrics(st).1
}

pub fn row_depth(st: &State) -> f32 {
    let (gap, height) = row_metrics(st);
    gap + height
}

/// Places in units of the interface, on a screen of `w`×`h` such units. Fills in `ctx.apps`.
/// `grown`: an island that has turned into a panel of that size; the others make room for it.
pub fn islands(st: &State, sh: &Shared, ctx: &mut Ctx, grown: Option<(Island, (f32, f32))>) -> Vec<(Island, Rect)> {
    islands_in_order(st, sh, ctx, grown, &st.cfg.bar.order)
}

pub fn islands_in_order(st: &State, sh: &Shared, ctx: &mut Ctx, grown: Option<(Island, (f32, f32))>, order: &[Island]) -> Vec<(Island, Rect)> {
    // A full-width panel temporarily takes the row on narrow portrait screens.
    // The usual islands return with the same order when it folds away.
    if let Some((owner @ (Island::Pill | Island::Mod(_)), (w, h))) = grown {
        if w >= ctx.w - 2.0 * MARGIN {
            let y = if st.cfg.bar.edge == Edge::Top { MARGIN } else { ctx.h - MARGIN - h };
            return vec![(owner, rect(MARGIN, y, ctx.w - 2.0 * MARGIN, h))];
        }
    }
    // Apps is the divider between the two edge groups. Balance the free space,
    // not the total width of the row: changing a clock or a meter must not move Start.
    let mut items: Vec<_> = order
        .iter()
        .map(|&kind| {
            let w = match grown {
                Some((i, size)) if kind == i => size.0,
                _ if kind == Island::Apps => 0.0,
                _ => bar::size(st, sh, *ctx, kind).0,
            };
            Item { kind, w }
        })
        .collect();
    items.retain(|i| st.mods.island_enabled(i.kind) && (i.kind != Island::Tray || i.w > 0.0));
    let n = st.tasks_on(ctx.monitor).len();
    let pad = 10.0 + bar::SLOT; // Start and the two insets
    let min_width = pad + if n > 0 { bar::SLOT } else { 0.0 };
    let span = |side: &[Item<Island>]| side.iter().map(|item| item.w + GAP).sum::<f32>();
    let (at, left, right) = loop {
        let Some(at) = items.iter().position(|i| i.kind == Island::Apps) else { return Vec::new() };
        let left = MARGIN + span(&items[..at]);
        let right = MARGIN + span(&items[at + 1..]);
        let room = ctx.w - 2.0 * left.max(right);
        ctx.apps = fit_apps(n, bar::SLOT, pad, room);
        if room >= min_width && ctx.apps >= n.min(6) {
            break (at, left, right);
        }
        // Only shrink the side that limits the centred group. On a tiny
        // display or with an open panel we may also need the opposite side.
        let crowded = |idx: usize| (idx < at) == (left >= right);
        let drop = items
            .iter()
            .enumerate()
            .filter(|(k, i)| !i.kind.fixed() && !grown.is_some_and(|(owner, _)| owner == i.kind) && (crowded(*k) || ctx.w - left - right < min_width))
            .max_by_key(|(k, _)| (crowded(*k), std::cmp::Reverse(k.abs_diff(at))))
            .map(|(k, _)| k);
        if let Some(idx) = drop {
            items.remove(idx);
        } else {
            // Fixed controls may leave only off-centre space for Start and More.
            if room < min_width {
                ctx.apps = fit_apps(n, bar::SLOT, pad, ctx.w - left - right);
            }
            break (at, left, right);
        }
    };
    items[at].w = bar::size(st, sh, *ctx, Island::Apps).0;
    let mut x = MARGIN;
    let placed = items.into_iter().enumerate().map(|(k, i)| {
        if k == at {
            x = ((ctx.w - i.w) / 2.0).clamp(left, (ctx.w - right - i.w).max(left));
        } else if k == at + 1 {
            x = ctx.w - right + GAP;
        }
        let p = Placed { kind: i.kind, x, w: i.w };
        x += i.w + GAP;
        p
    });
    let bottom = st.cfg.bar.edge == Edge::Bottom;
    let (edge_gap, pill) = row_metrics(st);
    let line = if bottom { ctx.h - edge_gap - pill / 2.0 } else { edge_gap + pill / 2.0 };
    let place = |p: Placed<Island>| {
        let rest = if p.kind == Island::Pill { pill } else { bar::H };
        let h = match grown {
            Some((i, s)) if i == p.kind => s.1,
            _ if p.kind == Island::Pill => bar::pill_height(st),
            _ => bar::H,
        };
        // Panels grow away from the edge.
        (p.kind, rect(p.x, if bottom { line + rest / 2.0 - h } else { line - rest / 2.0 }, p.w, h))
    };
    placed.map(place).collect()
}

/// Start and its wider search view share the same centre, even when the bar is crowded.
pub fn start(edge: Edge, ctx: Ctx, size: (f32, f32)) -> Rect {
    let inset = MARGIN + bar::PILL_H + GAP;
    let w = size.0.min(ctx.w - 2.0 * MARGIN).max(1.0);
    let h = size.1.min(ctx.h - inset - MARGIN).max(1.0);
    let y = if edge == Edge::Bottom { ctx.h - inset - h } else { inset };
    rect(((ctx.w - w) / 2.0).round(), y, w, h)
}

/// Keep the whole row clear, even when a notification makes the pill taller.
pub fn popover(st: &State, ctx: Ctx, from: Rect, size: (f32, f32)) -> Rect {
    let gap = if st.cfg.bar.magnify { 16.0 } else { 10.0 };
    let inset = row_metrics(st).0 + bar::pill_height(st) + gap;
    let w = size.0.min((ctx.w - 2.0 * MARGIN).max(1.0));
    let h = size.1.min((ctx.h - inset - MARGIN).max(1.0));
    let x = (from.cx() - w / 2.0).clamp(MARGIN, (ctx.w - w - MARGIN).max(MARGIN));
    let y = if st.cfg.bar.edge == Edge::Bottom { ctx.h - inset - h } else { inset };
    rect(x, y, w, h)
}

/// A panel of size `s` that floats next to `from`, away from the edge.
pub fn above(st: &State, ctx: Ctx, from: Rect, s: (f32, f32), gap: f32) -> Rect {
    let x = (from.cx() - s.0 / 2.0).clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN));
    let depth = row_depth(st);
    let y = if st.cfg.bar.edge == Edge::Bottom { from.y.min(ctx.h - depth + 3.0) - gap - s.1 } else { from.bottom().max(depth - 3.0) + gap };
    rect(x, y.clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN)), s.0, s.1)
}
/// A menu at a point: beside the pointer, or next to the bar, never off the screen.
pub fn at(st: &State, ctx: Ctx, x: f32, y: f32, s: (f32, f32)) -> Rect {
    let bottom = st.cfg.bar.edge == Edge::Bottom;
    if if bottom { y > ctx.h - STRIP } else { y < STRIP } {
        return above(st, ctx, rect(x, if bottom { ctx.h - STRIP } else { STRIP }, 0.0, 0.0), s, 4.0);
    }
    let top = if y + s.1 > ctx.h - MARGIN { y - s.1 } else { y };
    rect(x.clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN)), top.clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN)), s.0, s.1)
}
pub fn middle(ctx: Ctx, s: (f32, f32)) -> Rect {
    rect(((ctx.w - s.0) / 2.0).round(), ((ctx.h - s.1) / 2.0 - 12.0).max(MARGIN).round(), s.0, s.1)
}

/// Keep the same screen margins as the standard settings sheet. On small
/// displays leave the controls at their native scale and open one at a time.
pub fn appearance_windows(ctx: Ctx, edge: Edge) -> Option<[Rect; 3]> {
    let gap = 16.0;
    let width = settings::W.min(ctx.w - quick::W - gap - 32.0);
    let height = settings::H.min(ctx.h - 90.0);
    if width < 760.0 || height < 600.0 {
        return None;
    }
    let mut group = middle(ctx, (width + gap + quick::W, height));
    if edge == Edge::Top {
        group.y = ctx.h - group.bottom();
    }
    let left = group.cut_left(width);
    group.cut_left(gap);
    let player = group.cut_top(home::PLAYER_HEIGHT);
    group.cut_top(gap);
    Some([left, player, group])
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_compose::Gfx;
    #[test]
    fn appearance_group_fits_without_crossing_the_bar_or_shrinking_the_controls() {
        for edge in [Edge::Top, Edge::Bottom] {
            for (w, h) in [(1280., 720.), (1366., 768.), (1920., 1080.), (2560., 1440.)] {
                let (ctx, st) = screen(w, h);
                let [sheet, player, quick] = appearance_windows(ctx, edge).unwrap();
                assert!(sheet.x >= MARGIN && sheet.right() < player.x && player.right() <= w - MARGIN);
                assert!(player.bottom() < quick.y && quick.h >= 378.0);
                assert_eq!((player.x, player.w), (quick.x, quick.w));
                assert_eq!((player.y, quick.bottom()), (sheet.y, sheet.bottom()));
                assert!(if edge == Edge::Top { sheet.y >= row_depth(&st) } else { sheet.bottom() <= h - row_depth(&st) });
            }
            for (w, h) in [(1024., 768.), (1920., 600.)] {
                assert!(appearance_windows(screen(w, h).0, edge).is_none());
            }
        }
    }

    fn screen(w: f32, h: f32) -> (Ctx, State) {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: smooth_core::config::Lang::En, accent: None };
        (Ctx { apps: 0, monitor: 0, w, h }, State::new(Default::default(), look))
    }
    fn shared() -> Shared {
        Gfx::fonts().unwrap()
    }

    #[test]
    fn resting_bar_fits_the_same_work_area_at_each_interface_scale() {
        use smooth_core::config::Size;
        let sh = shared();
        for (physical_w, physical_h, dpi) in [(1920.0, 1080.0, 1.0), (2560.0, 1440.0, 1.5)] {
            for &size in Size::ALL {
                let scale = dpi * size.factor();
                let (mut ctx, mut st) = screen(physical_w / scale, physical_h / scale);
                st.cfg.general.size = size;
                let strip = (STRIP * dpi).round();
                for &edge in Edge::ALL {
                    st.cfg.bar.edge = edge;
                    let row = islands(&st, &sh, &mut ctx, None);
                    assert!(!row.is_empty());
                    for (island, r) in row {
                        let r = crate::surface::px(r, scale);
                        let limit = if edge == Edge::Top { r.bottom() } else { physical_h - r.y };
                        assert!(limit <= strip + 1.0, "{island:?} {r:?} on {edge:?} at {size:?}: {limit} > {strip}");
                    }
                }
            }
        }
    }
    #[test]
    fn apps_stay_centred_between_asymmetric_edges() {
        let sh = shared();
        for width in [1280.0, 1365.0, 1920.0, 2560.0] {
            let (mut ctx, mut st) = screen(width, 1080.0);
            for n in [0, 1, 6, 12, 75] {
                st.tasks.resize_with(n, Default::default);
                let row = islands(&st, &sh, &mut ctx, None);
                let get = |i| row.iter().find(|p| p.0 == i).unwrap().1;
                assert_eq!(row[0].1.x, MARGIN);
                assert_eq!(get(Island::Status).right(), width - MARGIN);
                assert_eq!(get(Island::Apps).cx(), width / 2.0);
                assert!(row.windows(2).all(|p| p[0].1.right() + GAP <= p[1].1.x));
                assert!(ctx.apps <= n && (n != 75 || ctx.apps < n));
            }
        }
    }
    fn tray_icon() -> smooth_platform::tray::Icon {
        let mut icon = smooth_platform::tray::Icon::default();
        icon.pin_key = "app:chat:1".into();
        icon.image = Some(smooth_platform::image::Pixels { w: 1, h: 1, bgra: vec![255; 4] }.into());
        icon
    }

    #[test]
    fn tray_shares_the_bar_with_monitor_specific_apps() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920., 1080.);
        st.cfg.bar.apps_on = smooth_core::config::AppsOn::Own;
        st.cfg.bar.icon_size = 32.;
        st.main = 1;
        st.tasks.resize_with(8, || smooth_core::tasks::Task { pinned: true, ..Default::default() });
        st.cfg.bar.toggle_tray_pin("app:chat:1");
        st.tray.push(tray_icon());
        for (monitor, count) in [(1, 8), (2, 0)] {
            ctx.monitor = monitor;
            let row = islands(&st, &sh, &mut ctx, None);
            assert_eq!(ctx.apps, count);
            assert!(row.iter().any(|(i, _)| *i == Island::Tray));
            assert_eq!(row.iter().find(|(i, _)| *i == Island::Apps).unwrap().1.cx(), ctx.w / 2.);
            assert!(row.windows(2).all(|p| p[0].1.right() + GAP <= p[1].1.x));
        }
    }

    #[test]
    fn tray_only_takes_space_for_visible_pins() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        let original = islands(&st, &sh, &mut ctx, None);
        st.cfg.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(islands(&st, &sh, &mut ctx, None), original);
        st.tray.push(tray_icon());
        let shown = islands(&st, &sh, &mut ctx, None);
        assert!(shown.iter().any(|(i, r)| *i == Island::Tray && r.w > 0.0));
        st.tray[0].hidden = true;
        assert_eq!(islands(&st, &sh, &mut ctx, None), original);
        st.tray[0].hidden = false;
        assert_eq!(islands(&st, &sh, &mut ctx, None), shown);
        for i in 2..=30 {
            let mut other = st.tray[0].clone();
            other.pin_key = format!("app:chat:{i}");
            st.cfg.bar.toggle_tray_pin(&other.pin_key);
            st.tray.push(other);
        }
        let width = bar::size(&st, &sh, ctx, Island::Tray).0;
        assert!(width > 42.0 && width <= ctx.w * 0.2);
    }

    #[test]
    fn neighbours_make_room_for_an_open_panel() {
        let sh = shared();
        for (w, h) in [(1920.0, 1080.0), (2560.0, 1440.0), (1366.0, 768.0), (1080.0, 1920.0)] {
            for grown in [None, Some((Island::Pill, (456.0, 700.0))), Some((Island::Status, (384.0, 500.0)))] {
                let (mut ctx, st) = screen(w, h);
                let v = islands(&st, &sh, &mut ctx, grown);
                assert!(v.iter().any(|i| i.0 == Island::Pill));
                if let Some((i, s)) = grown {
                    let r = v.iter().find(|x| x.0 == i).unwrap().1;
                    assert_eq!((r.w, r.h), s);
                }
                for (i, r) in &v {
                    assert!(r.x >= 0.0 && r.right() <= w && r.y >= 0.0 && r.bottom() <= h, "{i:?} {r:?} on {w}x{h}");
                }
            }
        }
    }
    #[test]
    fn popovers_clear_the_bar_on_both_edges() {
        let sh = shared();
        for (w, h) in [(1920.0, 1080.0), (1366.0, 768.0), (800.0, 600.0), (540.0, 960.0)] {
            let (mut ctx, mut st) = screen(w, h);
            for edge in [Edge::Bottom, Edge::Top] {
                st.cfg.bar.edge = edge;
                let row = islands(&st, &sh, &mut ctx, None);
                for (_, from) in &row {
                    for size in [(640.0, 740.0), (800.0, 478.0), (384.0, 500.0)] {
                        let r = popover(&st, ctx, *from, size);
                        assert!(r.x >= MARGIN && r.right() <= w - MARGIN && r.y >= MARGIN && r.bottom() <= h - MARGIN, "{r:?} on {w}x{h}");
                        for (_, island) in &row {
                            match edge {
                                Edge::Bottom => assert!(r.bottom() + 10.0 <= island.y),
                                Edge::Top => assert!(r.y >= island.bottom() + 10.0),
                            }
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn start_and_search_share_an_anchor() {
        let (ctx, mut st) = screen(1920.0, 1080.0);
        st.cfg.bar.magnify = false;
        let button = rect(902.0, 1033.0, 36.0, 32.0);
        for size in [(640.0, 615.0), (800.0, 478.0)] {
            let r = popover(&st, ctx, button, size);
            assert_eq!((r.w, r.h), size);
            assert_eq!(r.cx(), button.cx());
            assert_eq!(r.bottom(), ctx.h - MARGIN - bar::PILL_H - 10.0);
        }
    }
    #[test]
    fn a_full_bar_gives_up_widgets_before_apps() {
        let sh = shared();
        let mut st = screen(0.0, 0.0).1;
        st.cfg.bar.order = Island::ALL.to_vec();
        for w in [1920.0, 1366.0, 1080.0, 800.0] {
            let mut ctx = screen(w, 900.0).0;
            let v = islands(&st, &sh, &mut ctx, None);
            for must in [Island::Pill, Island::Status, Island::Apps] {
                assert!(v.iter().any(|i| i.0 == must), "{must:?} on {w}");
            }
            let (first, last) = (v[0].1, v[v.len() - 1].1);
            assert!(first.x >= MARGIN && (first.x - (w - last.right())).abs() <= 1.0, "{first:?} {last:?} on {w}");
        }
    }
    #[test]
    fn start_and_search_stay_centred_and_clear_of_the_bar() {
        use crate::state::Field;
        use smooth_core::edit::TextBox;
        for (w, h) in [(1920.0, 1080.0), (2560.0, 1440.0), (601.0, 540.0)] {
            let (ctx, mut st) = screen(w, h);
            st.cfg.bar.start_pins = Some(vec!["pin".into(); 18]);
            for edge in [Edge::Top, Edge::Bottom] {
                st.cfg.bar.edge = edge;
                for query in ["", "file"] {
                    st.drafts.insert(Field::Search, TextBox::new(query));
                    let size = crate::views::start::size(&st, ctx);
                    let r = start(edge, ctx, size);
                    assert!((r.cx() - w / 2.0).abs() <= 0.5);
                    assert!(r.x >= MARGIN && r.right() <= w - MARGIN);
                    assert!(r.y >= MARGIN && r.bottom() <= h - MARGIN);
                    let inset = if edge == Edge::Top { r.y } else { h - r.bottom() };
                    assert!((inset - MARGIN - bar::PILL_H - GAP).abs() < 0.1);
                }
            }
        }
    }

    #[test]
    fn panels_and_menus_stay_on_the_screen() {
        let (ctx, st) = screen(1366.0, 768.0);
        for x in [0.0, 700.0, 1366.0] {
            let r = above(&st, ctx, rect(x, 720.0, 40.0, 40.0), (400.0, 600.0), 10.0);
            assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.y >= MARGIN && r.bottom() < 720.0);
            let r = at(&st, ctx, x, 767.0, (200.0, 300.0));
            assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.bottom() <= ctx.h);
        }
    }
}
