use super::geometry::{FitMode, ViewTransform};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    Tiles,
    Slider,
}

pub const TILE_GAP: f32 = 2.0;
pub const SPLIT_GRAB: f32 = 6.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn local(&self, point: (f32, f32)) -> (f32, f32) {
        (point.0 - self.x, point.1 - self.y)
    }
}

pub fn pane_rects(layout: Layout, vertical: bool, area: (f32, f32)) -> [Rect; 2] {
    let (w, h) = (area.0.max(1.0), area.1.max(1.0));
    match layout {
        Layout::Slider => [Rect { x: 0.0, y: 0.0, w, h }; 2],
        Layout::Tiles if vertical => {
            let first = ((h - TILE_GAP) / 2.0).floor().max(1.0);
            let second_y = first + TILE_GAP;
            [Rect { x: 0.0, y: 0.0, w, h: first }, Rect { x: 0.0, y: second_y, w, h: (h - second_y).max(1.0) }]
        }
        Layout::Tiles => {
            let first = ((w - TILE_GAP) / 2.0).floor().max(1.0);
            let second_x = first + TILE_GAP;
            [Rect { x: 0.0, y: 0.0, w: first, h }, Rect { x: second_x, y: 0.0, w: (w - second_x).max(1.0), h }]
        }
    }
}

pub fn split_px(split: f32, vertical: bool, area: (f32, f32)) -> f32 {
    let len = if vertical { area.1 } else { area.0 };
    (split.clamp(0.0, 1.0) * len).round()
}

pub fn split_at(point: (f32, f32), vertical: bool, area: (f32, f32)) -> f32 {
    let (pos, len) = if vertical { (point.1, area.1) } else { (point.0, area.0) };
    if len <= 0.0 { 0.5 } else { (pos / len).clamp(0.0, 1.0) }
}

pub fn near_split(point: (f32, f32), split: f32, vertical: bool, area: (f32, f32)) -> bool {
    let pos = if vertical { point.1 } else { point.0 };
    (pos - split_px(split, vertical, area)).abs() <= SPLIT_GRAB
}

pub fn pane_at(layout: Layout, vertical: bool, split: f32, area: (f32, f32), point: (f32, f32)) -> usize {
    let pos = if vertical { point.1 } else { point.0 };
    let boundary = match layout {
        Layout::Slider => split_px(split, vertical, area),
        Layout::Tiles => {
            let second = pane_rects(layout, vertical, area)[1];
            if vertical { second.y } else { second.x }
        }
    };
    usize::from(pos >= boundary)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Frame,
    Pixels,
}

#[derive(Debug, Clone, Copy)]
pub struct PaneView {
    pub transform: ViewTransform,
    pub intrinsic: (f32, f32),
    pub source: (u32, u32),
}

pub fn aligned(reference: PaneView, target: PaneView, align: Align) -> Option<ViewTransform> {
    let (ri, ti) = (reference.intrinsic, target.intrinsic);
    if ri.0 <= 0.0 || ri.1 <= 0.0 || ti.0 <= 0.0 || ti.1 <= 0.0 {
        return None;
    }
    let zoom = match align {
        Align::Frame => reference.transform.zoom * ri.0 / ti.0,
        Align::Pixels => {
            if reference.source.0 == 0 || target.source.0 == 0 {
                return None;
            }
            let per_source = reference.transform.zoom * ri.0 / reference.source.0 as f32;
            per_source * target.source.0 as f32 / ti.0
        }
    };
    let zoom = zoom.clamp(0.01, 100.0);
    let scale = ((ti.0 * zoom) / (ri.0 * reference.transform.zoom), (ti.1 * zoom) / (ri.1 * reference.transform.zoom));
    let offset = (reference.transform.offset.0 * scale.0, reference.transform.offset.1 * scale.1);
    Some(ViewTransform { zoom, offset, fit: FitMode::Free })
}
