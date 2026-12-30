//! Quick settings in DIP. Cells are relative to the scrollable content.
use super::{tray_height, CONNECTIONS, FOOT, LEVEL, SESSION, TILES};
use smooth_core::config::{QuickItem, QuickLayout, QuickStyle};
use smooth_core::{rect, Rect};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cell {
    Item(QuickItem),
    Player,
    Charge,
    Mixer,
    Mods,
    Mod(usize),
}

#[derive(Default, Clone, Copy)]
pub struct Content {
    pub brightness: bool,
    pub media: bool,
    pub charge: bool,
    pub tray: usize,
    pub mods: usize,
    pub mixer: Option<f32>,
}

pub struct Plan {
    pub cells: Vec<(Cell, Rect)>,
    pub total: f32,
    pub preferred: f32,
    pub viewport: Rect,
    pub footer: Rect,
    pub header: f32,
    pub more: bool,
}

pub fn plan(mut area: Rect, q: &QuickLayout, more: bool, c: Content) -> Plan {
    let footer = area.cut_bottom(FOOT);
    area.cut_bottom(16.);
    let w = area.w;
    let compact = q.layout == QuickStyle::Compact;
    let glass = q.layout == QuickStyle::Glass;
    let mut cells = Vec::new();
    let mut y = 0.;
    let links = [QuickItem::Network, QuickItem::Bluetooth].into_iter().filter(|i| q.shows(*i)).collect::<Vec<_>>();
    if !links.is_empty() {
        let h = if compact { 50. } else { CONNECTIONS };
        let row = rect(0., 0., w, h).columns(links.len(), if glass { 10. } else { 12. });
        cells.extend(links.into_iter().map(Cell::Item).zip(row));
        y = h + if compact {
            6.
        } else if glass {
            10.
        } else {
            12.
        };
    }
    let levels = [QuickItem::Brightness, QuickItem::Volume].into_iter().filter(|i| q.shows(*i) && (*i != QuickItem::Brightness || c.brightness)).collect::<Vec<_>>();
    if glass && (c.media || !levels.is_empty()) {
        let h = if c.media { 148. } else { 124. };
        let col = (w - 30.) / 4.;
        let mut row = rect(0., y, w, h);
        if c.media {
            let width = w - levels.len() as f32 * (col + 10.);
            cells.push((Cell::Player, row.cut_left(width)));
            row.cut_left(10.);
        }
        if !levels.is_empty() {
            let rails = row.columns(levels.len(), 10.);
            cells.extend(levels.into_iter().map(Cell::Item).zip(rails));
        }
        y += h + 10.;
    } else if !levels.is_empty() {
        let h = if compact { 40. } else { LEVEL };
        for level in levels {
            cells.push((Cell::Item(level), rect(0., y, w, h)));
            y += h;
        }
        y += if compact { 6. } else { 10. };
    }
    let header = y;
    let tiles = q.tiles().collect::<Vec<_>>();
    let has_more = tiles.len() > q.first_count() || c.mods > 0;
    let tiles = &tiles[..if more { tiles.len() } else { q.first_count() }];
    let multiple = tiles.len() > QuickLayout::COLUMNS;
    let h = if compact {
        42.
    } else if glass {
        76.
    } else if multiple {
        TILES
    } else {
        92.
    };
    let classic_pad = if !compact && !glass && !multiple { 10. } else { 0. };
    if !tiles.is_empty() {
        y += classic_pad;
    }
    if glass {
        let pitch = (w + 10.) / 4.;
        let mut used = 0;
        for &tile in tiles {
            let span = q.span(tile);
            if used + span > 4 {
                y += h + 10.;
                used = 0;
            }
            cells.push((Cell::Item(QuickItem::Action(tile)), rect(used as f32 * pitch, y, span as f32 * pitch - 10., h)));
            used += span;
        }
        if used > 0 {
            y += h + 10.;
        }
    } else {
        for row in tiles.chunks(QuickLayout::COLUMNS) {
            let cols = rect(0., y, w, h).columns(row.len(), 10.);
            cells.extend(row.iter().map(|t| Cell::Item(QuickItem::Action(*t))).zip(cols));
            y += h + 10.;
        }
    }
    if !tiles.is_empty() {
        y += classic_pad - 10.;
    }
    let mut extra = 0.;
    if let Some(total) = c.mixer {
        cells.retain(|(cell, _)| !matches!(cell, Cell::Item(QuickItem::Action(_))));
        let slot = (y - header).max(if tiles.is_empty() { SESSION * 2. } else { 0. });
        cells.push((Cell::Mixer, rect(0., header, w, total.max(slot))));
        extra = (total - slot).max(0.);
        y = header + slot + extra;
    }
    if glass && c.charge && q.bluetooth {
        cells.push((Cell::Charge, rect(0., y + 10., w, 44.)));
        y += 54.;
    }
    if more && c.mods > 0 && c.mixer.is_none() {
        cells.push((Cell::Mods, rect(0., y, w, 36.)));
        y += 36.;
        for i in 0..c.mods {
            let cols = rect(0., y, w, 46.).columns(2, 10.);
            cells.push((Cell::Mod(i), cols[i % 2]));
            if i % 2 == 1 || i + 1 == c.mods {
                y += 54.;
            }
        }
    }
    if q.tray && c.tray > 0 && (!compact || more) {
        let height = tray_height(c.tray);
        cells.push((Cell::Item(QuickItem::Tray), rect(0., y, w, height)));
        y += height;
    }
    Plan { cells, total: y, preferred: y - extra, viewport: area, footer, header, more: has_more || compact && q.tray && c.tray > 0 }
}
