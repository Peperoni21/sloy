//! Fixed previews. Only the list scrolls. Its search pass uses the same width.
use super::*;
use crate::views::{bar, quick};

const GAP: f32 = 16.;

pub(super) fn list_width(page: Page, width: f32) -> f32 {
    if matches!(page, Page::Quick | Page::QuickActions | Page::Home) && width >= 600. {
        (width * 0.50).round()
    } else {
        width
    }
}

pub(super) fn draw(ui: &mut Ui, page: Page, mut a: Rect) -> Rect {
    let list = list_width(page, a.w);
    if list < a.w {
        let side = a.cut_right(a.w - list - GAP);
        a.cut_right(GAP);
        if page == Page::Home {
            today(ui, side);
        } else {
            quick_panel(ui, side);
        }
    } else if a.h > 96. {
        match page {
            Page::Quick | Page::QuickActions => {
                let h = (a.h * 0.30).clamp(44., 116.);
                compact_quick(ui, a.cut_top(h));
                a.cut_top(7.);
            }
            Page::Bar | Page::BarIslands | Page::BarDetails => {
                let h = (a.h * 0.23).clamp(40., 82.);
                taskbar(ui, a.cut_top(h));
                a.cut_top(6.);
            }
            Page::Home => {
                let h = (a.h * 0.27).clamp(42., 100.);
                today(ui, a.cut_top(h));
                a.cut_top(6.);
            }
            _ => {}
        }
    }
    a
}

fn panel(ui: &Ui, r: Rect) {
    let c = ui.c;
    let base = c.solid.mix(c.accent, if c.dark { 0.13 } else { 0.08 });
    ui.p.fill_gradient(r, 18., &[(0., base), (1., c.solid)], false);
    ui.p.stroke(r, 18., 1., c.rim);
}

fn heading(ui: &Ui, a: &mut Rect, title: &str, value: &str) {
    let r = a.cut_top(36.).inset(5., 0.);
    ui.text(title, r, 13., 650, ui.c.text);
    ui.right(value, r, 12., 500, ui.c.dim);
}

fn target(ui: &mut Ui, item: QuickItem, r: Rect) {
    if let (QuickItem::Action(tile), Some((dest, after))) = (item, ui.st.tile_drop) {
        if tile == dest {
            let x = if after { r.right() } else { r.x };
            ui.p.fill(rect(x - 1.5, r.y, 3., r.h), 1.5, ui.c.accent);
        }
    }
    ui.out.previews.push((PreviewTarget::Quick(item), r));
    let label = format!("{} · {}", tr("Remove from quick settings"), quick::item_info(item).1);
    let s = ui.spot(r, &label, 11., Act::HideQuick(item));
    s.tip = Some(label);
}

fn quick_panel(ui: &mut Ui, mut a: Rect) {
    if a.h < 286. {
        compact_quick(ui, a.cut_top(a.h.min(122.)));
        return;
    }
    let q = &ui.st.edited_bar().quick;
    heading(ui, &mut a, tr("Menu preview"), &format!("{:.0} px", q.width));
    let hint = if ui.st.edit_tiles { tr("Drag an action in the preview or use the arrows.") } else { tr("Click an item in the preview to hide it.") };
    let text = a.cut_bottom(ui.p.shared().measure(hint, 12.5, 400, Some(a.w - 8.)).1 + 18.);
    ui.para(hint, text.inset(4., 8.), 12.5, ui.c.dim);
    preview_grid(ui, a, false);
}

fn compact_quick(ui: &mut Ui, r: Rect) {
    preview_grid(ui, r, true);
}

fn preview_grid(ui: &mut Ui, r: Rect, short: bool) {
    use quick::layout::{self, Cell};
    let q = &ui.st.edited_bar().quick;
    let ctx = edited_context(ui);
    let mut content = quick::content(ui.st, ctx);
    content.mixer = None;
    content.tray = usize::from(q.tray && !ui.st.tray.is_empty());
    let mods = q.mod_ids.iter().filter_map(|id| ui.st.mods.find(id).filter(|m| m.active)).collect::<Vec<_>>();
    content.mods = mods.len();
    let w = q.width - 40.;
    let mut plan = layout::plan(rect(0., 0., w, 1000.), q, true, content);
    let c = ui.c;
    let width = if short { r.w } else { r.w - (560. - q.width) * 0.15 };
    let h = if short { r.h } else { r.h.min((plan.total + 64.) * (width / w) + 22.) };
    let frame = rect(r.cx() - width / 2., r.y, width, h);
    panel(ui, frame);
    let mut a = frame.inset(10., 7.);
    if !short {
        let mut foot = a.cut_bottom(32.);
        ui.p.fill(foot.cut_top(1.), 0., c.line);
        ui.p.icon(g::BATTERY[7], foot.cut_left(28.), 16., c.dim);
        for glyph in [g::POWER, g::SETTINGS, g::LOCK, g::EDIT] {
            ui.p.icon(glyph, foot.cut_right(26.), 13., c.dim);
        }
        if plan.more {
            ui.p.icon(g::MORE, foot, 16., c.text);
        }
        a.cut_bottom(5.);
    }
    if plan.cells.is_empty() {
        ui.center(tr("No controls selected"), a, 12., 550, c.dim);
        return;
    }
    // A one-row strip on short screens keeps each editable control reachable.
    // Preserve the order and filtering of the full plan, omit read-only cards.
    if short && a.h < 88. {
        plan.cells.retain(|(cell, _)| matches!(cell, Cell::Item(_)));
        let step = w / plan.cells.len().max(1) as f32;
        plan.total = a.h;
        for (i, (_, b)) in plan.cells.iter_mut().enumerate() {
            *b = rect(i as f32 * step, 0., (step - 3.).max(1.), a.h);
        }
    }
    let sx = a.w / w;
    let sy = (a.h / plan.total.max(1.)).min(1.05);
    for &(cell, b) in &plan.cells {
        let mut r = rect(a.x + b.x * sx, a.y + b.y * sy, b.w * sx, b.h * sy);
        if matches!(cell, Cell::Item(QuickItem::Volume | QuickItem::Brightness | QuickItem::Tray)) {
            r = r.inset(0., (r.h * 0.08).min(3.));
        }
        let (glyph, label) = match cell {
            Cell::Item(item) => quick::item_info(item),
            Cell::Charge => (g::BATTERY[7], tr("Device battery")),
            Cell::Player => (g::PLAY, tr("Mini player")),
            Cell::Mods => (g::APPS, tr("Mods")),
            Cell::Mod(i) => (g::APPS, mods[i].package.spec.name.as_str()),
            Cell::Mixer => continue,
        };
        let radius = (r.h / 2.).min(12.);
        ui.tile(r, radius, c.card);
        let icon = 14f32.min(r.h * 0.82).min(r.w * 0.85);
        if (q.layout == QuickStyle::Glass || r.w > 75.) && matches!(cell, Cell::Item(QuickItem::Brightness | QuickItem::Volume)) {
            let vertical = q.layout == QuickStyle::Glass;
            let mut rail = if vertical { r.inset(r.w * 0.34, r.h * 0.12) } else { r.inset(r.w * 0.16, r.h * 0.35) };
            ui.p.fill(rail, 6., c.track);
            let fill = if vertical { rail.cut_bottom(rail.h * 0.62) } else { rail.cut_left(rail.w * 0.62) };
            ui.p.fill(fill, 5., c.accent);
            ui.p.icon(glyph, if vertical { r } else { rect(r.x, r.y, r.w * 0.15, r.h) }, icon, c.text);
        } else if short || r.h < 24. || (q.layout == QuickStyle::Compact && matches!(cell, Cell::Item(QuickItem::Action(_)))) {
            ui.p.icon(glyph, r, icon, c.text);
        } else if r.w > 90. {
            let mut inner = r.inset(4., 0.);
            ui.p.icon(glyph, inner.cut_left(24.), icon, c.text);
            ui.text(label, inner, 11.5, 550, c.text);
        } else {
            ui.p.icon(glyph, r.center(r.w, 18.).offset(0., -7.), icon, c.text);
            ui.center(label, r.center(r.w - 4., 16.).offset(0., 9.), 10.5, 520, c.text);
        }
        if let Cell::Item(item) = cell {
            target(ui, item, r);
        }
    }
}

fn edited_context(ui: &Ui) -> Ctx {
    let st = ui.st;
    let mut ctx = ui.ctx;
    if let Some(d) = st.displays.iter().find(|d| Some(&d.key) == st.editing_display.as_ref()) {
        let scale = d.monitor.scale * st.cfg.general.size.factor();
        ctx.monitor = d.monitor.id;
        ctx.w = d.monitor.w as f32 / scale;
        ctx.h = d.monitor.h as f32 / scale;
    } else if st.bar_on(ctx.monitor) != st.edited_bar() {
        // The shared profile has no HMONITOR of its own.
        ctx.monitor = 0;
    }
    ctx
}

fn capsule(ui: &mut Ui, ctx: Ctx, island: Island, r: Rect, zoom: f32) {
    let st = ui.st;
    if st.bar_background(ctx.monitor, island) {
        if st.edited_bar().shows(BarPart::Shadow) && !st.flat() {
            ui.p.fill(r.offset(0., 2.), r.h / 2., Color::BLACK.alpha(0.18));
        }
        ui.tile(r, r.h / 2., ui.c.solid);
    }
    // Render the actual controls, including app icons, without forwarding
    // clicks, drags or media commands from the miniature.
    ui.p.scaled_inner(r, zoom, |p| {
        let shared = p.shared();
        let mut child = Ui::new(p, st, ctx);
        if island == Island::Pill {
            bar::preview_pill(st, shared, ctx, Some(&mut child));
        } else {
            bar::draw(&mut child, island);
        }
        for sprite in child.out.sprites {
            draw_sprite(child.p, st, &sprite.draw, sprite.r);
        }
        if let Some((r, text, style)) = child.out.marquee {
            child.p.text(&text, r, style);
        }
        if let Some((r, color)) = child.out.wave {
            for (i, ratio) in [0.45, 0.8, 1., 0.6, 0.3].into_iter().enumerate() {
                let h = ratio * r.h;
                child.p.fill(rect(r.x + 5.6 * i as f32, r.cy() - h / 2., 3.4, h), 1.7, color);
            }
        }
    });
}

fn taskbar(ui: &mut Ui, r: Rect) {
    let st = ui.st;
    let mut ctx = edited_context(ui);
    let style = st.edited_bar();
    let c = ui.c;
    let base = c.solid.mix(c.accent, if c.dark { 0.36 } else { 0.25 });
    ui.p.fill_gradient(r, 16., &[(0., base), (1., base.mix(rgb(0xb079c8), 0.28))], true);
    ui.p.stroke(r, 16., 1., c.line);
    let mut a = r.inset(12., 6.);
    let top = style.edge == Edge::Top;
    let detached = st.detached_pill(ctx.monitor);
    if r.h >= 66. && !detached {
        let label = if top { a.cut_bottom(22.) } else { a.cut_top(22.) };
        let edge = if top { tr("Top") } else { tr("Bottom") };
        ui.text(tr("Preview"), label.inset(4., 0.), 12., 600, c.text);
        ui.right(&format!("{edge}  ·  {:.0}%  ·  {:.0} px", style.span, style.row_height()), label.inset(4., 0.), 12., 520, c.text);
    }
    let sh = ui.p.shared();
    let preview = ctx;
    let row = crate::layout::islands_in_order(st, sh, &mut ctx, None, &st.cfg.bar.order, |i| (i == Island::Pill).then(|| bar::preview_pill(st, sh, preview, None)));
    if row.is_empty() {
        ui.center(tr("Empty bar"), a, 13., 550, c.text);
        return;
    }
    let zoom = (a.w / ctx.w).min(a.h / ((style.row_height() + 6.) * if detached { 2.3 } else { 1. })).min(1.);
    for (i, mut cell) in row {
        if i == Island::Pill {
            cell.h = crate::layout::resting_pill_height(st, ctx.monitor);
        }
        let scaled = cell.scale(zoom);
        let y = if !detached {
            a.cy() - scaled.h / 2.
        } else if i != Island::Pill {
            if top {
                a.y
            } else {
                a.bottom() - scaled.h
            }
        } else {
            let available = a.h - 2. * scaled.h;
            let fraction = if style.pill.placement == PillPlacement::Top { 0. } else { style.pill.y };
            a.y + if top { scaled.h } else { 0. } + available * fraction
        };
        let hit = rect(a.cx() + (cell.x - ctx.w / 2.) * zoom, y, scaled.w, scaled.h);
        capsule(ui, ctx, i, hit, zoom);
        ui.out.previews.push((PreviewTarget::Capsule(i), hit.inset(-2., -3.)));
    }
}

pub(super) fn capsule_section(l: &mut List, island: Island) {
    let title = island_name(island);
    let r = l.a.cut_top(54.).inset(5., 5.);
    if l.index.is_some() {
        l.section = title.to_owned();
    }
    if l.dry || !l.ui.p.sees(r) {
        return;
    }
    let ui = &mut l.ui;
    let mut ctx = edited_context(ui);
    ctx.apps = 6;
    let sh = ui.p.shared();
    let (w, h) = if island == Island::Pill { (bar::preview_pill(ui.st, sh, ctx, None), crate::layout::resting_pill_height(ui.st, ctx.monitor)) } else { bar::size(ui.st, sh, ctx, island) };
    let title_width = ui.p.measure(title, 14., 670) + 22.;
    ui.text(title, r, 14., 670, ui.c.text);
    if w <= 0. || r.w < title_width + 60. {
        return;
    }
    let zoom = ((r.w - title_width) / w).min(36. / h).min(1.);
    let sample = rect(r.right() - w * zoom, r.cy() - h * zoom / 2., w * zoom, h * zoom);
    capsule(ui, ctx, island, sample, zoom);
}

// Illustrate the selected start tab without showing clipboard entries,
// private task titles or notification text in Settings.
fn today(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let h = &st.cfg.home;
    let first = h.first_tab();
    let tabs =
        [(Tab::Stash, "Show clipboard tab", "Stash", g::STASH, h.stash), (Tab::Todo, "To do", "To do", g::TODO, h.todo), (Tab::Notes, "Notifications", "Notifications", g::BELL, h.notifications)];
    if a.h < 372. {
        let a = a.cut_top(a.h.min(100.));
        panel(ui, a);
        let mut row = a.inset(9., 7.);
        let mut items = vec![];
        if h.media {
            items.push(("Music", g::PLAY, false));
        }
        if h.timer {
            items.push(("Timer and focus", g::TIMER, false));
        }
        for &(tab, name, _, icon, enabled) in &tabs {
            if enabled {
                items.push((name, icon, Some(tab) == first));
            }
        }
        if h.calendar {
            items.push(("Calendar", g::CALENDAR, false));
        }
        if items.is_empty() {
            ui.center(tr("No controls selected"), row, 12., 540, c.dim);
            return;
        }
        if row.h > 60. {
            ui.text(tr("Preview"), row.cut_top(26.).inset(4., 0.), 12., 600, c.dim);
        }
        for (&(name, icon, active), cell) in items.iter().zip(row.columns(items.len(), 5.)) {
            ui.tile(cell, 10., if active { c.accent } else { c.card });
            ui.p.icon(icon, cell, 15., if active { c.on_accent } else { c.text });
            ui.out.previews.push((PreviewTarget::Today(name), cell));
        }
        return;
    }
    heading(ui, &mut a, tr("Preview"), tr("Today"));
    let tall = a.h >= 415.;
    let height = 80.
        + if h.media { 68. } else { 0. }
        + if h.timer { 50. } else { 0. }
        + if first.is_some() {
            if tall {
                126.
            } else {
                42.
            }
        } else {
            0.
        }
        + if h.calendar { 91. } else { 0. };
    let r = a.cut_top(height);
    panel(ui, r);
    let mut a = r.inset(13., 12.);
    let mut head = a.cut_top(52.);
    ui.right(&st.clock(minutes(st.now)), head.cut_right(63.), 16., 620, c.text);
    ui.text(&bar::greeting(st), head.cut_top(23.), 15., 650, c.text);
    ui.text(&smooth_core::i18n::long_date(st.today()), head, 11.5, 450, c.dim);
    if h.media {
        let r = a.cut_top(68.).inset(0., 4.);
        ui.tile(r, 13., c.card);
        let mut contents = r.inset(9., 0.);
        let art = contents.cut_left(42.).center(42., 42.);
        if let Some((_, image, _)) = &st.cover {
            ui.p.image(image, art, 10., 1.);
        } else {
            ui.p.fill(art, 10., c.accent.alpha(0.25));
            ui.p.icon(g::PLAY, art, 16., c.text);
        }
        contents.cut_left(9.);
        ui.p.icon(g::NEXT, contents.cut_right(25.), 14., c.text);
        ui.p.icon(g::PLAY, contents.cut_right(28.), 16., c.text);
        ui.text(st.track.as_ref().map_or(tr("Music"), |t| &t.title), contents, 12., 600, c.text);
        ui.out.previews.push((PreviewTarget::Today("Music"), r));
    }
    if h.timer {
        let r = a.cut_top(50.).inset(0., 4.);
        ui.tile(r, 12., c.card);
        let mut row = r.inset(9., 0.);
        ui.p.icon(g::TIMER, row.cut_left(26.), 16., c.text);
        let label = format!("{} {} {}", tr("Focus"), h.focus_minutes, tr("min"));
        let button = row.cut_right(ui.p.measure(&label, 12., 600) + 18.).inset(0., 6.);
        ui.p.fill(button, 10., c.accent);
        ui.center(&label, button, 12., 600, c.on_accent);
        ui.text(tr("Timer"), row, 12., 600, c.text);
        ui.out.previews.push((PreviewTarget::Today("Timer and focus"), r));
    }
    if let Some(active) = first {
        let enabled = tabs.iter().filter(|t| t.4);
        let label = enabled.clone().find(|t| t.0 == active).unwrap();
        let row = a.cut_top(42.).inset(0., 4.);
        for (&(tab, name, _, icon, _), cell) in enabled.clone().zip(row.columns(enabled.count(), 4.)) {
            ui.tile(cell, 11., if tab == active { c.accent } else { c.well });
            ui.p.icon(icon, cell, 15., if tab == active { c.on_accent } else { c.text });
            ui.out.previews.push((PreviewTarget::Today(name), cell));
        }
        if tall {
            let mut list = a.cut_top(84.).inset(5., 1.);
            ui.text(tr(label.2), list.cut_top(26.), 12., 600, c.text);
            for len in [0.82, 0.58] {
                let mut row = list.cut_top(24.);
                ui.p.icon(label.3, row.cut_left(26.), 13., c.dim);
                ui.p.fill(rect(row.x, row.cy() - 3., row.w * len, 6.), 3., c.track);
            }
        }
    }
    if h.calendar {
        let mut r = a.cut_top(91.).inset(3., 4.);
        ui.out.previews.push((PreviewTarget::Today("Calendar"), r));
        ui.text(tr("Calendar"), r.cut_top(27.), 12., 600, c.text);
        let start = st.today().week_start(st.cfg.general.week_starts_monday);
        for (i, mut cell) in r.columns(7, 1.).into_iter().enumerate() {
            let day = start.add(i as i64);
            ui.center(smooth_core::i18n::weekday_short(day.weekday()), cell.cut_top(19.), 10.5, 500, c.dim);
            let active = day == st.today();
            if active {
                ui.p.fill(cell.center(26., 26.), 13., c.accent);
            }
            ui.center(&day.d.to_string(), cell, 12., 600, if active { c.on_accent } else { c.text });
        }
    }
}
