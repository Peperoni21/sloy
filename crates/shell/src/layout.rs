//! Where the islands of one screen go.
use crate::state::State;
use crate::ui::Ctx;
use crate::views::{bar, home, settings};
use smooth_compose::painter::Shared;
use smooth_core::config::{BarPart, BarSize, Edge, Hide, Island, PillLayout, PillPlacement};
use smooth_core::layout::{fit_apps, Item, Placed};
use smooth_core::{rect, Rect};

pub const GAP: f32 = 8.0;
pub const MARGIN: f32 = 8.0;
/// At the default bar height, changing UI scale keeps the original work area.
pub const STRIP: f32 = bar::PILL_H + MARGIN * 2.0 - 4.0;

pub fn strip(st: &State, monitor: isize) -> f32 {
    STRIP + (st.bar_on(monitor).row_height() - bar::H) * st.cfg.general.size.factor()
}

fn row_metrics(st: &State, monitor: isize) -> (f32, f32) {
    let pill = st.bar_on(monitor).row_height() + (bar::PILL_H - bar::H);
    let b = &st.cfg.bar;
    if b.reserve_space && b.hide == Hide::Never && st.cfg.general.replace_taskbar {
        let room = strip(st, monitor) / st.cfg.general.size.factor();
        let height = pill.min(room - 2.0);
        (MARGIN.min(room - height), height)
    } else {
        (MARGIN, pill)
    }
}

pub fn resting_pill_height(st: &State, monitor: isize) -> f32 {
    row_metrics(st, monitor).1
}

pub fn row_depth(st: &State, monitor: isize) -> f32 {
    let (gap, height) = row_metrics(st, monitor);
    gap + height
}

/// Places in units of the interface, on a screen of `w`×`h` such units. Fills in `ctx.apps`.
/// `grown`: an island that has turned into a panel of that size; the others make room for it.
pub fn islands(st: &State, sh: &Shared, ctx: &mut Ctx, grown: Option<(Island, (f32, f32))>) -> Vec<(Island, Rect)> {
    islands_in_order(st, sh, ctx, grown, &st.cfg.bar.order, |_| None)
}

pub fn islands_in_order(st: &State, sh: &Shared, ctx: &mut Ctx, grown: Option<(Island, (f32, f32))>, order: &[Island], unchanged: impl Fn(Island) -> Option<f32>) -> Vec<(Island, Rect)> {
    let cfg = &st.bar_on(ctx.monitor).pill;
    if cfg.placement == PillPlacement::Bar {
        return row(st, sh, ctx, grown, order, unchanged);
    }
    let mut places = row(st, sh, ctx, grown.filter(|(i, _)| *i != Island::Pill), order, &unchanged);
    if st.bar_island(ctx.monitor, Island::Pill) {
        let bounds = pill_bounds(st, *ctx);
        let size = unchanged(Island::Pill).map(|w| (w, resting_pill_height(st, ctx.monitor))).unwrap_or_else(|| bar::size(st, sh, *ctx, Island::Pill));
        let rest = detached_pill_rect(bounds, size, cfg);
        let target = match grown {
            Some((Island::Pill, size)) => pill_panel(bounds, rest, size, false),
            _ => rest,
        };
        // An expanded island on a narrow top row can cover the separate pill.
        // Leave the entire area to the panel, including hit testing, until it folds.
        let covered = grown.is_some_and(|(owner, _)| {
            owner != Island::Pill && places.iter().any(|&(i, r)| i == owner && r.x < target.right() && target.x < r.right() && r.y < target.bottom() && target.y < r.bottom())
        });
        if target.w > 0. && !covered {
            places.push((Island::Pill, target));
        }
    }
    places
}

pub fn quick_height(st: &State, ctx: Ctx, width: f32) -> f32 {
    let available = if st.cfg.bar.floating_panels { popover(st, ctx, Rect::default(), (width, ctx.h)).h } else { ctx.h - 24. };
    let bar = st.bar_on(ctx.monitor);
    if bar.edge == Edge::Bottom && bar.pill.placement == PillPlacement::Top && st.detached_pill(ctx.monitor) {
        let space = resting_pill_height(st, ctx.monitor) + GAP;
        (available - space).max(180.).min(available)
    } else {
        available
    }
}

pub fn pill_bounds(st: &State, ctx: Ctx) -> Rect {
    let inset = row_depth(st, ctx.monitor) + GAP;
    let top = if st.bar_on(ctx.monitor).edge == Edge::Top { inset } else { MARGIN };
    rect(MARGIN, top, (ctx.w - 2. * MARGIN).max(1.), (ctx.h - MARGIN - inset).max(1.))
}

pub fn detached_pill_rect(bounds: Rect, size: (f32, f32), cfg: &PillLayout) -> Rect {
    let (w, h) = (size.0.min(bounds.w), size.1.min(bounds.h));
    let (x, y) = if cfg.placement == PillPlacement::Top { (0.5, 0.) } else { (cfg.x, cfg.y) };
    rect(bounds.x + (bounds.w - w) * x, bounds.y + (bounds.h - h) * y, w, h)
}

/// The position is stored relative to the available travel. Within a session,
/// keep the centre stable while a short event replaces a wider track or vice versa.
#[derive(Default)]
pub struct PillAnchor(Option<(PillLayout, Rect, Rect)>);

impl PillAnchor {
    pub fn place(&mut self, cfg: PillLayout, bounds: Rect, rest: Rect) -> Rect {
        if cfg.placement != PillPlacement::Floating {
            self.0 = None;
            return rest;
        }
        let anchor = self.0.get_or_insert((cfg, bounds, rest));
        if (anchor.0, anchor.1) != (cfg, bounds) {
            *anchor = (cfg, bounds, rest);
        }
        let x = (anchor.2.cx() - rest.w / 2.).clamp(bounds.x, (bounds.right() - rest.w).max(bounds.x));
        let y = (anchor.2.cy() - rest.h / 2.).clamp(bounds.y, (bounds.bottom() - rest.h).max(bounds.y));
        rect(x, y, rest.w, rest.h)
    }
}

pub fn pill_panel(b: Rect, from: Rect, size: (f32, f32), float: bool) -> Rect {
    let down = from.cy() <= b.cy();
    let w = size.0.min(b.w);
    let offset = if float { from.h + GAP } else { 0. };
    let anchor = if down { from.y + offset } else { from.bottom() - offset };
    let room = if down { b.bottom() - anchor } else { anchor - b.y };
    let h = size.1.min(room.max(180.).min(b.h));
    let y = if down { anchor } else { anchor - h };
    rect((from.cx() - w / 2.).clamp(b.x, (b.right() - w).max(b.x)), y.clamp(b.y, (b.bottom() - h).max(b.y)), w, h)
}

fn row(st: &State, sh: &Shared, ctx: &mut Ctx, grown: Option<(Island, (f32, f32))>, order: &[Island], unchanged: impl Fn(Island) -> Option<f32>) -> Vec<(Island, Rect)> {
    let monitor = ctx.monitor;
    let style = st.bar_on(monitor);
    let slot = bar::slot(style);
    // A full-width panel temporarily takes the row on narrow portrait screens.
    // The usual islands return with the same order when it folds away.
    if let Some((owner @ (Island::Pill | Island::Mod(_)), (w, h))) = grown {
        if w >= ctx.w - 2.0 * MARGIN {
            let y = if style.edge == Edge::Top { MARGIN } else { ctx.h - MARGIN - h };
            return vec![(owner, rect(MARGIN, y, ctx.w - 2.0 * MARGIN, h))];
        }
    }
    // Apps is the divider between the two edge groups. Balance the free space,
    // not the total width of the row: changing a clock or a meter must not move Start.
    let mut items: Vec<_> = order
        .iter()
        .filter(|&&kind| kind != Island::Pill || style.pill.placement == PillPlacement::Bar)
        .filter(|&&kind| kind == Island::Apps || st.bar_island(monitor, kind))
        .map(|&kind| {
            let w = match grown {
                Some((i, size)) if kind == i => size.0,
                _ if kind == Island::Apps => 0.0,
                _ => unchanged(kind).unwrap_or_else(|| bar::size(st, sh, *ctx, kind).0),
            };
            Item { kind, w }
        })
        .collect();
    // Keep an invisible divider in the saved position even when no app button is shown.
    items.retain(|i| i.kind == Island::Apps || i.w > 0.0);
    if !items.iter().any(|i| i.kind == Island::Apps) {
        items.push(Item { kind: Island::Apps, w: 0. });
    }
    let apps = st.bar_island(monitor, Island::Apps);
    let n = if apps { st.tasks_on(ctx.monitor).len() } else { 0 };
    let start = apps && style.shows(BarPart::Start);
    let pad = if start {
        10. + slot
    } else if n > 0 {
        10.
    } else {
        0.
    };
    let min_width = pad + if n > 0 { slot } else { 0.0 };
    let span = |side: &[Item<Island>]| side.iter().map(|item| item.w + GAP).sum::<f32>();
    // The span is a preference. Always make room for the panel being opened
    // and at least one app slot before sacrificing any fixed controls.
    let mut margin = MARGIN + ((ctx.w - 2. * MARGIN) * (100. - style.span) / 200.).round();
    let (at, left, right) = loop {
        let at = items.iter().position(|i| i.kind == Island::Apps).unwrap();
        let left = margin + span(&items[..at]);
        let right = margin + span(&items[at + 1..]);
        let room = ctx.w - 2.0 * left.max(right);
        ctx.apps = fit_apps(n, slot, pad, room);
        if (min_width == 0. && ctx.w + GAP >= left + right) || (room >= min_width && ctx.apps >= n.min(6)) {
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
            let shortage = left + right + min_width - ctx.w;
            if shortage > 0.01 && margin > MARGIN {
                margin = (margin - (shortage / 2.).ceil()).max(MARGIN);
                continue;
            }
            if shortage > 0.01 {
                // Very narrow displays cannot always hold both fixed anchors.
                if let Some(idx) = items.iter().position(|i| i.kind != Island::Apps && !grown.is_some_and(|(owner, _)| owner == i.kind)) {
                    items.remove(idx);
                    continue;
                }
                if let Some((owner, (w, h))) = grown {
                    let y = if style.edge == Edge::Top { MARGIN } else { ctx.h - MARGIN - h };
                    return vec![(owner, rect((ctx.w - w) * 0.5, y, w, h))];
                }
            }
            // Fixed controls may leave only off-centre space for Start and More.
            if room < min_width {
                ctx.apps = fit_apps(n, slot, pad, ctx.w - left - right);
            }
            break (at, left, right);
        }
    };
    items[at].w = pad + slot * (ctx.apps + usize::from(ctx.apps < n)) as f32;
    let mut x = margin;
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
    let height = style.row_height();
    let bottom = style.edge == Edge::Bottom;
    let (edge_gap, pill) = row_metrics(st, monitor);
    let line = if bottom { ctx.h - edge_gap - pill / 2.0 } else { edge_gap + pill / 2.0 };
    let place = |p: Placed<Island>| {
        let rest = if p.kind == Island::Pill { pill } else { height };
        let h = match grown {
            Some((i, s)) if i == p.kind => s.1,
            _ if p.kind == Island::Pill => bar::pill_height(st, monitor),
            _ => height,
        };
        // Panels grow away from the edge.
        (p.kind, rect(p.x, if bottom { line + rest / 2.0 - h } else { line - rest / 2.0 }, p.w, h))
    };
    placed.filter(|p| p.w > 0.).map(place).collect()
}

/// Reserve the full list height even when the current query has just one row.
pub fn palette(st: &State, ctx: Ctx, size: (f32, f32)) -> Rect {
    let b = st.bar_on(ctx.monitor);
    let width = size.0.min(ctx.w - 24.);
    let mut top = 12.;
    let mut bottom = ctx.h - 12.;
    let depth = row_depth(st, ctx.monitor) + 12.;
    if b.edge == Edge::Top {
        top = depth;
    } else {
        bottom = ctx.h - depth;
    }
    if st.detached_pill(ctx.monitor) && b.pill.placement == PillPlacement::Top {
        top += bar::pill_height(st, ctx.monitor) + GAP;
    }
    let room = (bottom - top).max(1.);
    let y = (ctx.h * 0.24).clamp(top, (bottom - 484.).max(top));
    rect((ctx.w - width) * 0.5, y, width, size.1.min(room))
}

/// Start and its wider search view share the same centre, even when the bar is crowded.
pub fn start(st: &State, ctx: Ctx, size: (f32, f32)) -> Rect {
    let edge = st.bar_on(ctx.monitor).edge;
    let inset = row_depth(st, ctx.monitor) + GAP;
    let w = size.0.min(ctx.w - 2.0 * MARGIN).max(1.0);
    let h = size.1.min(ctx.h - inset - MARGIN).max(1.0);
    let y = if edge == Edge::Bottom { ctx.h - inset - h } else { inset };
    rect(((ctx.w - w) / 2.0).round(), y, w, h)
}

/// Keep the whole row clear, even when a notification makes the pill taller.
pub fn popover(st: &State, ctx: Ctx, from: Rect, size: (f32, f32)) -> Rect {
    let gap = if st.bar_on(ctx.monitor).magnify { 16.0 } else { 10.0 };
    let inset = row_metrics(st, ctx.monitor).0 + bar::pill_height(st, ctx.monitor) + gap;
    let w = size.0.min((ctx.w - 2.0 * MARGIN).max(1.0));
    let h = size.1.min((ctx.h - inset - MARGIN).max(1.0));
    let x = (from.cx() - w / 2.0).clamp(MARGIN, (ctx.w - w - MARGIN).max(MARGIN));
    let y = if st.bar_on(ctx.monitor).edge == Edge::Bottom { ctx.h - inset - h } else { inset };
    rect(x, y, w, h)
}

/// Lift a widget clear of the row. When its preferred place is occupied,
/// try the nearest free corner beside an existing window before stacking.
pub fn detached(st: &State, ctx: Ctx, current: Rect, others: impl Iterator<Item = Rect> + Clone) -> Option<Rect> {
    let mut r = popover(st, ctx, current, (current.w, current.h));
    let bottom = st.bar_on(ctx.monitor).edge == Edge::Bottom;
    let lift = if bottom { (r.y - MARGIN).min(12.) } else { (ctx.h - MARGIN - r.bottom()).min(12.) };
    r.y += if bottom { -lift } else { lift };
    let fits = |p: &Rect| {
        p.x >= MARGIN
            && p.right() <= ctx.w - MARGIN
            && p.y >= MARGIN
            && p.bottom() <= ctx.h - MARGIN
            && others.clone().all(|o| p.right() + GAP <= o.x || p.x >= o.right() + GAP || p.bottom() + GAP <= o.y || p.y >= o.bottom() + GAP)
    };
    if fits(&r) {
        return Some(r);
    }
    let xs = std::iter::once(r.x).chain(others.clone().flat_map(|o| [o.x - GAP - r.w, o.right() + GAP]));
    let ys = std::iter::once(r.y).chain(others.clone().map(|o| if bottom { o.y - GAP - r.h } else { o.bottom() + GAP }));
    xs.flat_map(|x| ys.clone().map(move |y| Rect { x, y, ..r })).filter(fits).min_by(|a, b| (a.x - r.x).hypot(a.y - r.y).total_cmp(&(b.x - r.x).hypot(b.y - r.y)))
}

/// A panel of size `s` that floats next to `from`, away from the edge.
pub fn above(st: &State, ctx: Ctx, from: Rect, s: (f32, f32), gap: f32) -> Rect {
    let x = (from.cx() - s.0 / 2.0).clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN));
    let depth = row_depth(st, ctx.monitor);
    let y = if st.bar_on(ctx.monitor).edge == Edge::Bottom { from.y.min(ctx.h - depth + 3.0) - gap - s.1 } else { from.bottom().max(depth - 3.0) + gap };
    rect(x, y.clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN)), s.0, s.1)
}
/// A menu at a point: beside the pointer, or next to the bar, never off the screen.
pub fn at(st: &State, ctx: Ctx, x: f32, y: f32, s: (f32, f32)) -> Rect {
    let bottom = st.bar_on(ctx.monitor).edge == Edge::Bottom;
    let depth = row_depth(st, ctx.monitor) + 4.;
    if if bottom { y > ctx.h - depth } else { y < depth } {
        return above(st, ctx, rect(x, if bottom { ctx.h - depth } else { depth }, 0.0, 0.0), s, 4.0);
    }
    let top = if y + s.1 > ctx.h - MARGIN { y - s.1 } else { y };
    rect(x.clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN)), top.clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN)), s.0, s.1)
}
pub fn middle(ctx: Ctx, s: (f32, f32)) -> Rect {
    rect(((ctx.w - s.0) / 2.0).round(), ((ctx.h - s.1) / 2.0 - 12.0).max(MARGIN).round(), s.0, s.1)
}

/// Leave room for the tallest bar so the controls stay still while its height changes.
pub fn settings_rect(st: &State, ctx: Ctx, size: (f32, f32)) -> Rect {
    let mut sheet = middle(ctx, size);
    let inset = MARGIN + BarSize::Height.range().1 + (bar::PILL_H - bar::H) + GAP;
    if st.bar_on(ctx.monitor).edge == Edge::Top {
        sheet.y = sheet.y.max(inset);
    } else {
        sheet.y = sheet.y.min(ctx.h - sheet.h - inset);
    }
    sheet
}

/// Keep the same screen margins as the standard settings sheet. On small
/// displays leave the controls at their native scale and open one at a time.
pub fn appearance_windows(st: &State, ctx: Ctx) -> Option<[Rect; 3]> {
    let gap = 16.0;
    let style = st.bar_on(ctx.monitor);
    let controls = style.quick.width;
    let width = settings::W.min(ctx.w - controls - gap - 32.0);
    let height = settings::H.min(ctx.h - 90.0);
    if width < 760.0 || height < 600.0 {
        return None;
    }
    let mut group = settings_rect(st, ctx, (width + gap + controls, height));
    let left = group.cut_left(width);
    group.cut_left(gap);
    let player = group.cut_top(home::PLAYER_HEIGHT);
    group.cut_top(gap);
    Some([left, player, group])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::quick;
    use smooth_compose::Gfx;
    #[test]
    fn v13_anchor_row() {
        let sh = shared();
        for scale in [1., 1.5, 2.] {
            for &edge in Edge::ALL {
                let (mut ctx, mut st) = screen(1080. / scale, 1920. / scale);
                st.cfg.bar.order = vec![Island::Apps, Island::Pill, Island::Status];
                st.cfg.bar.edge = edge;
                let original = islands(&st, &sh, &mut ctx, None);
                let order = st.cfg.bar.order.clone();
                st.cfg.bar.pill.placement = PillPlacement::Top;
                let list = islands(&st, &sh, &mut ctx, None);
                assert_eq!(list.iter().filter(|p| p.0 == Island::Pill).count(), 1);
                let r = list.iter().find(|p| p.0 == Island::Pill).unwrap().1;
                assert_eq!(r.cx(), ctx.w / 2.);
                assert_eq!(r.y, if edge == Edge::Top { row_depth(&st, 0) + GAP } else { MARGIN });
                let expanded = islands(&st, &sh, &mut ctx, Some((Island::Pill, (600., 800.))));
                let row = |v: Vec<(Island, Rect)>| v.into_iter().filter(|p| p.0 != Island::Pill).collect::<Vec<_>>();
                assert_eq!(row(expanded), row(list));
                st.cfg.bar.pill.placement = PillPlacement::Bar;
                assert_eq!(islands(&st, &sh, &mut ctx, None), original);
                assert_eq!(st.cfg.bar.order, order);
            }
        }
    }

    #[test]
    fn v13_quick_short_screen() {
        let sh = shared();
        let (mut ctx, mut st) = screen(640., 360.);
        st.cfg.bar.order = vec![Island::Apps, Island::Pill, Island::Status];
        st.cfg.bar.pill.placement = PillPlacement::Top;
        st.cfg.bar.quick.layout = smooth_core::config::QuickStyle::Glass;
        st.more_quick = true;
        for floating in [false, true] {
            st.cfg.bar.floating_panels = floating;
            let size = crate::views::quick::size(&st, ctx, crate::state::Quick::Main);
            let places = islands(&st, &sh, &mut ctx, (!floating).then_some((Island::Status, size)));
            let at = |i| places.iter().find(|p| p.0 == i).unwrap().1;
            let status = at(Island::Status);
            let menu = if floating { popover(&st, ctx, status, size) } else { status };
            assert!(menu.y >= at(Island::Pill).bottom() + GAP - 0.01, "{menu:?} {:?}", at(Island::Pill));
            assert!(menu.h >= 200.);
        }
    }

    #[test]
    fn v13_anchor_bounds() {
        let cfg = PillLayout { placement: PillPlacement::Floating, x: 1., y: 1., ..Default::default() };
        for k in [1., 1.5, 2.] {
            let b = rect(-1920. / k, -1080. / k, 900. / k, 1400. / k);
            let r = detached_pill_rect(b, (193., 44.), &cfg);
            assert!((r.right() - b.right()).abs() < 0.001 && (r.bottom() - b.bottom()).abs() < 0.001);
            assert_eq!(detached_pill_rect(b, (3000., 3000.), &cfg), b);
        }
    }

    #[test]
    fn appearance_group_fits_without_crossing_the_bar_or_shrinking_the_controls() {
        for edge in [Edge::Top, Edge::Bottom] {
            for (w, h) in [(1280., 720.), (1366., 768.), (1920., 1080.), (2560., 1440.)] {
                let (ctx, mut st) = screen(w, h);
                st.cfg.bar.edge = edge;
                st.cfg.bar.height = 60.;
                st.cfg.bar.quick.width = if w > 1366. { 560. } else { 368. };
                let [sheet, player, quick] = appearance_windows(&st, ctx).unwrap();
                assert_eq!(quick.w, st.cfg.bar.quick.width);
                assert!(sheet.x >= MARGIN && sheet.right() < player.x && player.right() <= w - MARGIN);
                assert!(player.bottom() < quick.y && quick.h >= 378.0);
                assert_eq!((player.x, player.w), (quick.x, quick.w));
                assert_eq!((player.y, quick.bottom()), (sheet.y, sheet.bottom()));
                assert!(if edge == Edge::Top { sheet.y >= row_depth(&st, ctx.monitor) } else { sheet.bottom() <= h - row_depth(&st, ctx.monitor) });
            }
            for (w, h) in [(1024., 768.), (1920., 600.)] {
                let (ctx, st) = screen(w, h);
                assert!(appearance_windows(&st, ctx).is_none());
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
    fn custom_bar_keeps_the_edges_without_apps_and_allows_an_empty_row() {
        use smooth_core::config::{Config, Island::*};
        let sh = shared();
        let (mut ctx, mut st) = screen(1280., 800.);
        st.cfg = Config::parse("[bar]\norder=['cpu','apps','status','pill']\nhidden_islands=['apps','pill']");
        for &edge in Edge::ALL {
            st.cfg.bar.edge = edge;
            let row = islands(&st, &sh, &mut ctx, None);
            assert_eq!(row.iter().map(|p| p.0).collect::<Vec<_>>(), [Cpu, Status]);
            assert_eq!(row[0].1.x, MARGIN);
            assert_eq!(row[1].1.right(), ctx.w - MARGIN);
            assert_eq!(crate::overlay::grows_from(&st, ctx.monitor, &crate::state::What::Home(Pill)), None);
            assert_eq!(crate::overlay::grows_from(&st, ctx.monitor, &crate::state::What::Home(Status)), Some(Status));
        }
        st.cfg = Config::parse("[bar]\norder=['apps','status','pill']\nhidden_islands=['status','apps','pill']");
        assert!(islands(&st, &sh, &mut ctx, None).is_empty());
    }

    #[test]
    fn custom_bar_icons_only_centres_tasks_without_a_start_slot() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1280., 800.);
        st.cfg = smooth_core::config::Config::parse("[bar]\nicons_only=true");
        assert!(islands(&st, &sh, &mut ctx, None).is_empty());
        st.tasks.push(smooth_core::tasks::Task { id: "app".into(), windows: vec![1], ..Default::default() });
        let row = islands(&st, &sh, &mut ctx, None);
        assert_eq!(row.len(), 1);
        assert_eq!(row[0].0, Island::Apps);
        assert_eq!((row[0].1.cx(), row[0].1.w), (ctx.w / 2., bar::SLOT + 10.));
    }

    #[test]
    fn width_changes_the_row_and_app_spacing_independently_of_icon_size() {
        let sh = shared();
        let (mut ctx, mut st) = screen(2560., 1440.);
        st.tasks.resize_with(7, Default::default);
        st.cfg.bar.order = vec![Island::Cpu, Island::Apps, Island::Status];
        let mut widths = Vec::new();
        for width in [80., 100., 160.] {
            st.cfg.bar.span = 75.;
            st.cfg.bar.app_width = width;
            let row = islands(&st, &sh, &mut ctx, None);
            let (_, apps) = row[1];
            assert_eq!(apps.cx(), ctx.w / 2.);
            assert_eq!(apps.w, bar::size(&st, &sh, ctx, Island::Apps).0);
            assert_eq!(row[2].1.right() - row[0].1.x, (ctx.w - 2. * MARGIN) * 0.75);
            assert_eq!(st.cfg.bar.icon_size, 26.);
            widths.push(apps.w);
        }
        assert!(widths.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn settings_do_not_cover_the_bar_or_move_during_height_adjustments() {
        for &edge in Edge::ALL {
            let (ctx, mut st) = screen(800., 540.);
            st.cfg.bar.edge = edge;
            let size = (ctx.w - 24., ctx.h - 90.);
            let sheet = settings_rect(&st, ctx, size);
            st.cfg.bar.height = BarSize::Height.range().1;
            assert_eq!(settings_rect(&st, ctx, size), sheet);
            assert!(sheet.y >= MARGIN && sheet.bottom() <= ctx.h - MARGIN);
            let room = if edge == Edge::Top { sheet.y } else { ctx.h - sheet.bottom() };
            assert!(room >= row_depth(&st, ctx.monitor) + GAP);
        }
    }

    #[test]
    fn custom_dimensions_keep_the_row_and_quick_settings_on_screen() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920., 1080.);
        st.tasks.resize_with(18, Default::default);
        for &edge in Edge::ALL {
            st.cfg.bar.edge = edge;
            for &(width, scale) in &[(640., 1.), (1366., 1.), (1920., 1.5), (3840., 2.)] {
                for &size in smooth_core::config::Size::ALL {
                    st.cfg.general.size = size;
                    ctx.w = width / scale / size.factor();
                    ctx.h = 900. / size.factor();
                    for &(span, app_width, height, icon, quick_width) in &[(50., 160., 60., 32., 560.), (90., 80., 34., 16., 368.)] {
                        st.cfg.bar.span = span;
                        st.cfg.bar.app_width = app_width;
                        st.cfg.bar.height = height;
                        st.cfg.bar.icon_size = icon;
                        st.cfg.bar.quick.width = quick_width;
                        let size = quick::size(&st, ctx, crate::state::Quick::Main);
                        for grown in [None, Some((Island::Status, size))] {
                            let row = islands(&st, &sh, &mut ctx, grown);
                            assert!(!row.is_empty());
                            assert!(row.windows(2).all(|p| p[0].1.right() + GAP <= p[1].1.x + 0.01), "{row:?}");
                            for &(i, r) in &row {
                                assert!(r.x >= 0. && r.right() <= ctx.w + 0.01 && r.y >= 0. && r.bottom() <= ctx.h + 0.01, "{row:?}");
                                if grown.is_none() {
                                    let depth = if edge == Edge::Top { r.bottom() } else { ctx.h - r.y };
                                    assert!(depth * st.cfg.general.size.factor() <= strip(&st, ctx.monitor) + 0.01, "{r:?}");
                                    assert_eq!(r.h, bar::size(&st, &sh, ctx, i).1);
                                    let floating = popover(&st, ctx, r, size);
                                    assert!(if edge == Edge::Top { floating.y > r.bottom() } else { floating.bottom() < r.y });
                                }
                            }
                            if grown.is_some() {
                                assert!(row.iter().any(|(i, r)| *i == Island::Status && r.w == size.0 && r.h == size.1));
                            }
                        }
                    }
                }
            }
        }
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
                    let r = start(&st, ctx, size);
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
