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
    ui.out.previews.push((PreviewTarget::Quick(item), r));
    let label = format!("{} · {}", tr("Remove from quick settings"), quick::item_info(item).1);
    let s = ui.spot(r, &label, 11., Act::HideQuick(item));
    s.tip = Some(label);
}

fn quick_panel(ui: &mut Ui, mut a: Rect) {
    let (q, c) = (&ui.st.edited_bar().quick, ui.c);
    if a.h < 286. {
        compact_quick(ui, a.cut_top(a.h.min(122.)));
        return;
    }
    heading(ui, &mut a, tr("Menu preview"), &format!("{:.0} px", q.width));
    let hint = tr("Click an item in the preview to hide it.");
    let hint_height = ui.p.shared().measure(hint, 12.5, 400, Some(a.w - 8.)).1 + 18.;
    let roomy = a.h - hint_height >= 360.;
    let connections = [QuickItem::Network, QuickItem::Bluetooth].into_iter().filter(|&i| q.shows(i)).collect::<Vec<_>>();
    let sliders = [QuickItem::Brightness, QuickItem::Volume].into_iter().filter(|&i| q.shows(i)).collect::<Vec<_>>();
    let tiles: Vec<_> = q.tiles().collect();
    let rows = tiles.len().div_ceil(QuickLayout::COLUMNS);
    let empty = connections.is_empty() && sliders.is_empty() && tiles.is_empty() && !q.tray;
    // Keep the mock-up legible even at the smallest configured menu width.
    let width = a.w - (BarSize::Quick.range().1 - q.width) * 0.16;
    let height = 62.
        + if connections.is_empty() { 0. } else { 58. }
        + 36. * sliders.len() as f32
        + 87. * rows as f32
        + if q.tray {
            44.
        } else if empty {
            65.
        } else {
            0.
        };
    let k = ((a.h - hint_height) / height).min(1.);
    let r = a.cut_top(height * k).center(width, height * k);
    panel(ui, r);
    let mut area = r.inset(12., 12. * k);
    if !connections.is_empty() {
        let row = area.cut_top(52. * k);
        for (&item, tile) in connections.iter().zip(row.columns(connections.len(), 7.)) {
            let (glyph, name) = quick::item_info(item);
            let label = if item == QuickItem::Network && ui.st.net.wireless { "Wi-Fi" } else { name };
            ui.tile(tile, 13., c.accent.alpha(if c.dark { 0.15 } else { 0.12 }));
            let mut inside = tile.inset(8., 0.);
            let size = (tile.h - 6.).min(28.);
            let icon = inside.cut_left(size).center(size, size);
            ui.p.fill(icon, size / 2., c.accent);
            ui.p.icon(glyph, icon, 14., c.on_accent);
            inside.cut_left(6.);
            if inside.w > 77. {
                ui.p.icon(g::RIGHT, inside.cut_right(13.), 9., c.dim);
            }
            ui.text(label, inside, 11.5, 600, c.text);
            target(ui, item, tile);
        }
        area.cut_top(6. * k);
    }
    for &item in &sliders {
        let row = area.cut_top(36. * k);
        let mut a = row.inset(4., 0.);
        let (glyph, _) = quick::item_info(item);
        let level = if item == QuickItem::Brightness {
            let monitor = edited_context(ui).monitor;
            ui.st.screens.iter().find(|s| s.monitor == monitor).map_or(0.65, |s| s.level)
        } else if ui.st.sound.muted {
            0.
        } else {
            ui.st.sound.volume
        };
        ui.p.icon(glyph, a.cut_left(21.), 15., c.text);
        ui.right(&percent(level), a.cut_right(42.), 11.5, 540, c.text);
        let line = a.inset(8., 0.).center(a.w - 16., 5.);
        ui.p.fill(line, 3., c.track);
        let fill = rect(line.x, line.y, line.w * level, line.h);
        ui.p.fill(fill, 3., c.accent);
        ui.p.circle(fill.right(), line.cy(), 6., c.accent);
        ui.p.circle(fill.right(), line.cy(), 3., c.on_accent);
        target(ui, item, row);
    }
    for (i, row) in tiles.chunks(QuickLayout::COLUMNS).enumerate() {
        let mut group = area.cut_top(87. * k);
        let title = if i == 0 { tr("Visible immediately") } else { tr("Under More") };
        ui.text(title, group.cut_top(25. * k).inset(2., 0.), 11.5, 600, c.dim);
        for (&tile, cell) in row.iter().zip(group.inset(0., 2. * k).columns(row.len(), 5.)) {
            let (glyph, name) = quick::tile_info(tile);
            ui.tile(cell, 12., if i == 0 { c.accent.alpha(0.16) } else { c.card });
            if roomy && cell.h >= 45. {
                let longest = name.split_whitespace().map(|word| ui.p.measure(word, 11., 520)).fold(1., f32::max);
                let font = (11. * (cell.w - 6.) / longest).clamp(8., 11.);
                let mut inside = cell.inset(2., 2.);
                let text = inside.cut_bottom(if ui.p.measure(name, font, 520) > inside.w { 29. } else { 20. });
                ui.p.icon(glyph, inside, 16., c.text);
                ui.p.text(name, text, smooth_compose::TextStyle { size: font, weight: 520, align: smooth_compose::Align::Center, color: c.text, wrap: true });
            } else {
                ui.p.icon(glyph, cell, 16., c.text);
            }
            target(ui, QuickItem::Action(tile), cell);
        }
    }
    if q.tray {
        let row = area.cut_top(44. * k);
        let mut a = row.inset(6., 0.);
        for g in [g::SHIELD, g::GLOBE, g::APPS] {
            ui.p.icon(g, a.cut_right(26.), 14., c.dim);
        }
        ui.text(tr("In the background"), a, 12., 580, c.text);
        target(ui, QuickItem::Tray, row);
    } else if empty {
        ui.center(tr("No controls selected"), area.cut_top(65. * k), 13., 540, c.dim);
    }
    ui.p.fill(area.cut_top(1.), 0., c.line);
    let mut foot = area.inset(4., 0.);
    ui.p.icon(g::BATTERY[7], foot.cut_left(25.), 17., c.dim);
    for glyph in [g::POWER, g::SETTINGS, g::LOCK, g::EDIT] {
        ui.p.icon(glyph, foot.cut_right(27.), 13., c.dim);
    }
    if rows > 1 {
        ui.p.icon(g::MORE, foot, 17., c.text);
    }
    if !empty {
        ui.para(hint, a.cut_top(hint_height).inset(4., 8.), 12.5, c.dim);
    }
    if a.h >= 46. {
        ui.para(tr("Right-click an item in the panel to hide it."), a.inset(4., 2.), 12.5, c.dim);
    }
}

// A fixed strip keeps the editor useful on a narrow or short screen.
fn compact_quick(ui: &mut Ui, r: Rect) {
    let q = &ui.st.edited_bar().quick;
    panel(ui, r);
    let controls = QuickItem::CONTROLS.into_iter().filter(|i| q.shows(*i)).collect::<Vec<_>>();
    let actions = q.tiles().map(QuickItem::Action).collect::<Vec<_>>();
    let (first, more) = actions.split_at(actions.len().min(QuickLayout::COLUMNS));
    let groups = [(tr("Visible controls"), controls.as_slice()), (tr("Visible immediately"), first), (tr("Under More"), more)];
    let count = groups.iter().filter(|(_, row)| !row.is_empty()).count();
    if count == 0 {
        ui.center(tr("No controls selected"), r, 12., 500, ui.c.dim);
        return;
    }
    let stacked = r.w < 400. && r.h >= 102.;
    let mut a = r.inset(9., 7.);
    let pitch = if stacked { a.h / count as f32 } else { a.w / count as f32 };
    for (title, items) in groups.into_iter().filter(|(_, row)| !row.is_empty()) {
        let mut row = if stacked { a.cut_top(pitch) } else { a.cut_left(pitch).inset(3., 0.) };
        if stacked {
            ui.text(title, row.cut_left(106.), 11., 550, ui.c.dim);
        } else if row.h > 48. && row.w > 92. {
            ui.center(title, row.cut_top(24.), 11., 550, ui.c.dim);
        }
        for (&item, cell) in items.iter().zip(row.columns(items.len(), 3.)) {
            let cell = cell.center(cell.w, cell.h.min(44.) - 2.);
            ui.tile(cell, 9., ui.c.card);
            ui.p.icon(quick::item_info(item).0, cell, 14., ui.c.text);
            target(ui, item, cell);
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
    if r.h >= 66. {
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
    let zoom = (a.w / ctx.w).min(a.h / (style.row_height() + 6.)).min(1.);
    for (i, mut cell) in row {
        if i == Island::Pill {
            cell.h = crate::layout::resting_pill_height(st, ctx.monitor);
        }
        let scaled = cell.scale(zoom);
        let hit = rect(a.cx() + (cell.x - ctx.w / 2.) * zoom, a.cy() - scaled.h / 2., scaled.w, scaled.h);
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
