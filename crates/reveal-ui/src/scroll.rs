use gpui::{Bounds, Corners, IntoElement, Pixels, Point, ScrollHandle, Styled, canvas, fill, point, px, size};
use reveal_theme::{BASE_REM, Palette};

use crate::color;

pub const SCROLLBAR_WIDTH: f32 = 12.0;
pub const SCROLLBAR_TRACK_WIDTH: f32 = 4.0;
pub const SCROLLBAR_MIN_THUMB: f32 = 28.0;
pub const AUTO_SCROLL_DEADZONE: f32 = 10.0;
pub const AUTO_SCROLL_RANGE: f32 = 180.0;
pub const AUTO_SCROLL_MAX_SPEED: f32 = 3600.0;

#[derive(Clone, Copy, Debug)]
pub struct AutoScroll {
    pub origin: Point<Pixels>,
    pub pointer: Point<Pixels>,
}

impl AutoScroll {
    pub fn new(origin: Point<Pixels>) -> Self {
        Self { origin, pointer: origin }
    }

    pub fn update(&mut self, pointer: Point<Pixels>) {
        self.pointer = pointer;
    }

    pub fn velocity(&self) -> (f32, f32) {
        let dx = f32::from(self.pointer.x - self.origin.x);
        let dy = f32::from(self.pointer.y - self.origin.y);
        (axis_speed(dx), axis_speed(dy))
    }
}

fn axis_speed(delta: f32) -> f32 {
    let distance = delta.abs() - AUTO_SCROLL_DEADZONE;
    if distance <= 0.0 {
        return 0.0;
    }
    let normalized = (distance / AUTO_SCROLL_RANGE).min(1.0);
    delta.signum() * AUTO_SCROLL_MAX_SPEED * normalized * normalized
}

#[derive(Clone, Copy, Debug)]
pub struct ScrollDrag {
    start_y: f32,
    start_offset: f32,
    track_height: f32,
    thumb_height: f32,
    max_offset: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct ScrollMetrics {
    pub track_top: f32,
    pub track_height: f32,
    pub thumb_top: f32,
    pub thumb_height: f32,
}

pub fn scrollbar_metrics(handle: &ScrollHandle) -> Option<ScrollMetrics> {
    let bounds = handle.bounds();
    let viewport = f32::from(bounds.size.height);
    let max_offset = f32::from(handle.max_offset().y);
    if viewport <= 0.0 || max_offset <= 0.0 {
        return None;
    }
    let content = viewport + max_offset;
    let thumb_height = (viewport / content * viewport).clamp(SCROLLBAR_MIN_THUMB.min(viewport), viewport);
    let travel = (viewport - thumb_height).max(0.0);
    let ratio = (-f32::from(handle.offset().y) / max_offset).clamp(0.0, 1.0);
    Some(ScrollMetrics { track_top: f32::from(bounds.origin.y), track_height: viewport, thumb_top: ratio * travel, thumb_height })
}

pub fn begin_scroll_drag(handle: &ScrollHandle, pointer_y: f32) -> Option<ScrollDrag> {
    let metrics = scrollbar_metrics(handle)?;
    let travel = metrics.track_height - metrics.thumb_height;
    if travel <= 0.0 {
        return None;
    }
    let local_y = pointer_y - metrics.track_top;
    let max_offset = f32::from(handle.max_offset().y);
    let start_offset = if local_y < metrics.thumb_top || local_y > metrics.thumb_top + metrics.thumb_height {
        let ratio = ((local_y - metrics.thumb_height * 0.5) / travel).clamp(0.0, 1.0);
        let offset = -ratio * max_offset;
        handle.set_offset(point(px(0.0), px(offset)));
        offset
    } else {
        f32::from(handle.offset().y)
    };
    Some(ScrollDrag {
        start_y: pointer_y,
        start_offset,
        track_height: metrics.track_height,
        thumb_height: metrics.thumb_height,
        max_offset,
    })
}

pub fn update_scroll_drag(handle: &ScrollHandle, drag: ScrollDrag, pointer_y: f32) -> Option<f32> {
    let travel = drag.track_height - drag.thumb_height;
    if travel <= 0.0 {
        return None;
    }
    let target = (drag.start_offset - (pointer_y - drag.start_y) * drag.max_offset / travel).clamp(-drag.max_offset, 0.0);
    handle.set_offset(point(px(0.0), px(target)));
    Some(target)
}

pub fn auto_scroll_offset(handle: &ScrollHandle, auto: &AutoScroll, elapsed_seconds: f32) -> Option<f32> {
    let (_, velocity_y) = auto.velocity();
    let max_offset = f32::from(handle.max_offset().y);
    if max_offset <= 0.0 || velocity_y == 0.0 {
        return None;
    }
    let current = f32::from(handle.offset().y);
    let target = (current - velocity_y * elapsed_seconds).clamp(-max_offset, 0.0);
    if (target - current).abs() <= 0.01 {
        return None;
    }
    handle.set_offset(point(px(0.0), px(target)));
    Some(target)
}

fn with_alpha(mut value: gpui::Hsla, alpha: f32) -> gpui::Hsla {
    value.a *= alpha.clamp(0.0, 1.0);
    value
}

pub fn scrollbar_canvas(p: Palette, handle: &ScrollHandle, auto: Option<AutoScroll>) -> impl IntoElement {
    let handle = handle.clone();
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let Some(metrics) = scrollbar_metrics(&handle) else {
                return;
            };
            let unit = f32::from(window.rem_size());
            let width = (unit * SCROLLBAR_TRACK_WIDTH / BASE_REM).max(2.0);
            let strip_x = f32::from(bounds.origin.x);
            let strip_width = f32::from(bounds.size.width);
            let track_x = strip_x + (strip_width - width) * 0.5;
            let top = f32::from(bounds.origin.y);
            let track_height = metrics.track_height.min(f32::from(bounds.size.height));
            let radius = px(width * 0.5);
            let track = Bounds { origin: point(px(track_x), px(top)), size: size(px(width), px(track_height)) };
            window.paint_quad(fill(track, with_alpha(color(p.border_variant), 0.55)).corner_radii(Corners::all(radius)));
            let thumb = Bounds { origin: point(px(track_x), px(top + metrics.thumb_top)), size: size(px(width), px(metrics.thumb_height)) };
            window.paint_quad(fill(thumb, with_alpha(color(p.text_muted), 0.9)).corner_radii(Corners::all(radius)));
            if let Some(auto) = auto {
                let radius = (unit * 8.0 / BASE_REM).max(3.0);
                let center = auto.origin;
                let dot =
                    Bounds { origin: point(center.x - px(radius), center.y - px(radius)), size: size(px(radius * 2.0), px(radius * 2.0)) };
                window.paint_quad(fill(dot, with_alpha(color(p.text_accent), 0.5)).corner_radii(Corners::all(px(radius))));
            }
        },
    )
    .size_full()
}

pub fn scrollbar_strip(
    id: impl Into<gpui::ElementId>,
    p: Palette,
    handle: &ScrollHandle,
    auto: Option<AutoScroll>,
) -> gpui::Stateful<gpui::Div> {
    use gpui::{InteractiveElement, ParentElement};
    gpui::div()
        .id(id)
        .absolute()
        .top_0()
        .bottom_0()
        .right_0()
        .w(crate::rem(SCROLLBAR_WIDTH))
        .block_mouse_except_scroll()
        .child(scrollbar_canvas(p, handle, auto))
}
