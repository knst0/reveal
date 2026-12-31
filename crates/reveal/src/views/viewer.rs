use std::sync::Arc;
use std::time::Duration;

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, Context, DispatchPhase, Div, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ParentElement, RenderImage,
    StatefulInteractiveElement, Styled, TouchDragEvent, TouchPhase, Window, canvas, div, px,
};
use reveal_domain::compare::{self, Layout, Rect};
use reveal_domain::geometry::{FitMode, ViewTransform};
use reveal_domain::locale::Localizer;
use reveal_domain::viewer::{RenderFrame, RenderSource, Viewer};
use reveal_theme::{Palette, RADIUS_MEDIUM, RADIUS_SMALL};
use reveal_ui::{self as ui, ImageElement, color, rem};

use crate::assets::{Icon, sized_icon};
use crate::state::{RevealApp, TouchDrag};

fn pane_label(viewer: &Viewer, localizer: &Localizer) -> String {
    if let Some(status) = viewer.status() {
        return localizer.viewer_status(status);
    }
    match viewer.display_name() {
        Some(name) => {
            let (index, len) = viewer.position().unwrap_or((1, 1));
            localizer.pane_title(&name, index, len)
        }
        None => localizer.viewer_drop_hint(),
    }
}

fn placed(rect: Rect) -> Div {
    div().absolute().left(px(rect.x)).top(px(rect.y)).w(px(rect.w)).h(px(rect.h))
}

fn rgba_hex(color: reveal_domain::color::RgbaColor) -> u32 {
    ((color.r as u32) << 16) | ((color.g as u32) << 8) | color.b as u32
}

impl RevealApp {
    fn prewarm_pane_textures(&mut self, pane: usize, current: Option<&Arc<reveal_domain::image_ops::Display>>) {
        let mut displays = self.pane(pane).cached_displays();
        if let Some(current) = current {
            displays.retain(|display| !Arc::ptr_eq(display, current));
        }
        self.textures.prewarm(&displays);
    }

    pub(crate) fn pane_element(&mut self, pane: usize, window: &mut Window, cx: &mut Context<Self>) -> ImageElement {
        let frame: Option<RenderFrame> = self.pane_mut(pane).render_frame();
        let current = frame.as_ref().and_then(|frame| match &frame.source {
            RenderSource::Still(display) => Some(display),
            RenderSource::Animation { .. } => None,
        });
        self.prewarm_pane_textures(pane, current);
        match frame {
            Some(frame) => {
                let texture = match &frame.source {
                    RenderSource::Still(display) => self.textures.paint_display(pane, display, window, cx),
                    RenderSource::Animation { output, .. } => self.textures.paint_animation(pane, output, window, cx),
                };
                ImageElement::new(texture, frame.intrinsic, frame.transform, frame.frame_index, frame.crop)
            }
            None => {
                self.textures.drop_pane(pane, window, cx);
                ImageElement::new(None, (0.0, 0.0), ViewTransform::default(), 0, None)
            }
        }
    }

    pub(crate) fn pane_texture(&mut self, pane: usize, window: &mut Window, cx: &mut Context<Self>) -> Option<(Arc<RenderImage>, usize)> {
        let frame = self.pane_mut(pane).render_frame()?;
        let current = match &frame.source {
            RenderSource::Still(display) => Some(display),
            RenderSource::Animation { .. } => None,
        };
        self.prewarm_pane_textures(pane, current);
        let texture = match &frame.source {
            RenderSource::Still(display) => self.textures.paint_display(pane, display, window, cx),
            RenderSource::Animation { output, .. } => self.textures.paint_animation(pane, output, window, cx),
        }?;
        Some((texture, frame.frame_index))
    }

    fn touch_now(&self) -> Duration {
        self.touch_epoch.elapsed()
    }

    fn handle_touch_drag(&mut self, event: &TouchDragEvent, cx: &mut Context<Self>) -> bool {
        let point = self.to_image_area(event.position);
        match event.phase {
            TouchPhase::Started => {
                if !self.panes.in_image_area(point) || (self.layout() == Some(Layout::Slider) && self.panes.near_split(point)) {
                    self.touch_drag = None;
                    self.tap_detector.cancelled();
                    return false;
                }
                let mut changed = self.context_menu.take().is_some();
                changed |= self.canvas_menu.take().is_some();
                if self.zoom_menu_open {
                    self.zoom_menu_open = false;
                    changed = true;
                }
                changed |= self.hover_pane(point);
                let pane = self.pane_at(point);
                self.tap_detector.begin(self.touch_now(), point);
                self.touch_drag = Some(TouchDrag { pane, last: point });
                if changed {
                    cx.notify();
                }
                true
            }
            TouchPhase::Moved => {
                let Some(session) = self.touch_drag.as_mut() else {
                    return false;
                };
                self.tap_detector.moved(point);
                let delta = (point.0 - session.last.0, point.1 - session.last.1);
                session.last = point;
                if delta == (0.0, 0.0) {
                    return true;
                }
                for pane in self.targets(None) {
                    self.pane_mut(pane).pan(delta);
                }
                cx.notify();
                true
            }
            TouchPhase::Ended => {
                let Some(session) = self.touch_drag.take() else {
                    return false;
                };
                if self.tap_detector.ended(self.touch_now(), point) {
                    let local = self.pane_local(session.pane, point);
                    if self.pane(session.pane).image_contains(local) {
                        for pane in self.targets(None) {
                            self.pane_mut(pane).set_fit(FitMode::Fit);
                        }
                        cx.notify();
                    }
                }
                true
            }
            TouchPhase::Cancelled => {
                let claimed = self.touch_drag.take().is_some();
                self.tap_detector.cancelled();
                claimed
            }
        }
    }

    pub(crate) fn render_image_area(&mut self, p: Palette, window: &mut Window, cx: &mut Context<Self>) -> Div {
        for texture in self.pending_quick_drops.drain(..) {
            cx.drop_image(texture, Some(window));
        }
        if self.quick.open {
            return div().flex_grow(1.).relative().overflow_hidden().child(self.render_bento(p, window, cx));
        }
        let comparing = self.layout().is_some();
        let area = div().flex_grow(1.).relative().overflow_hidden().when(comparing, |s| s.bg(color(p.border)));
        let mut children: Vec<AnyElement> = Vec::new();
        match self.layout() {
            Some(_) => {
                let mut compare = self.render_compare_area(p, window, cx);
                children.append(&mut compare);
            }
            None => {
                self.textures.drop_pane(1, window, cx);
                let element = self.pane_element(0, window, cx);
                children.push(element.into_any_element());
            }
        }
        if let Some(magnifier) = self.render_magnifier_overlay(p) {
            children.push(magnifier);
        }
        if let Some(picker) = self.render_color_picker_overlay(p, cx) {
            children.push(picker);
        }
        let touch_entity = cx.weak_entity();
        let area = area.child(
            canvas(
                |_, _, _| {},
                move |_, _, window, _cx| {
                    let entity = touch_entity.clone();
                    window.on_mouse_event(move |event: &TouchDragEvent, phase, window, cx| {
                        if phase != DispatchPhase::Bubble {
                            return;
                        }
                        let claimed = entity.update(cx, |this, cx| this.handle_touch_drag(event, cx)).unwrap_or(false);
                        if claimed && event.phase == TouchPhase::Started {
                            window.prevent_default();
                        }
                    });
                },
            )
            .absolute()
            .inset_0(),
        );
        area.children(children).on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, event: &MouseDownEvent, window, cx| {
                let point = this.to_image_area(event.position);
                this.set_pointer(point, window, cx);
                let shift = event.modifiers.shift;
                if this.layout() == Some(Layout::Slider) && (shift || this.panes.near_split(point)) {
                    this.drag_from = None;
                    if event.click_count >= 2 && !shift {
                        this.panes.recentre_split();
                    } else {
                        this.panes.move_split(point);
                        this.panes.begin_split_drag();
                    }
                    cx.notify();
                    return;
                }
                let pane = this.pane_at(point);
                let local = this.pane_local(pane, point);
                if event.click_count >= 2 && !this.pane(pane).image_contains(local) {
                    this.drag_from = None;
                    this.context_menu = None;
                    this.zoom_menu_open = false;
                    this.canvas_menu = Some((f32::from(event.position.x), f32::from(event.position.y)));
                    cx.notify();
                    return;
                }
                if this.color_picker.enabled {
                    if let Some(color) = this.color_picker.sample.as_ref().map(|sample| sample.color) {
                        this.copy_color_value(color, cx);
                    }
                    cx.notify();
                    return;
                }
                if event.click_count < 2 {
                    this.drag_from = Some((f32::from(event.position.x), f32::from(event.position.y)));
                    this.drag_pane = pane;
                    return;
                }
                this.drag_from = None;
                for target in this.targets(crate::actions::held_ctrl(&event.modifiers).then_some(pane)) {
                    this.pane_mut(target).set_fit(FitMode::Fit);
                }
                if this.magnifier.enabled || this.color_picker.enabled {
                    this.refresh_sampling(window, cx);
                }
                cx.notify();
            }),
        )
    }

    pub(crate) fn render_compare_area(&mut self, p: Palette, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(compare) = self.panes.compare().copied() else {
            return Vec::new();
        };
        let Some(layout) = compare.layout else {
            return Vec::new();
        };
        let (vertical, split) = (compare.vertical, compare.split);
        let first_element = self.pane_element(0, window, cx);
        let second_element = self.pane_element(1, window, cx);
        let active = self.panes.active_index();
        let area = self.panes.area();
        let rects = self.pane_rects();
        let localizer = self.localizer();
        let labels = [pane_label(self.panes.viewer(0), &localizer), pane_label(self.panes.viewer(1), &localizer)];
        let label = |pane: usize, text: String| {
            let mut backdrop = color(p.background);
            backdrop.a = 0.74;
            div()
                .px(rem(8.))
                .py(rem(3.))
                .rounded(rem(reveal_theme::RADIUS_SMALL))
                .bg(backdrop)
                .text_size(rem(12.))
                .text_color(color(if pane == active { p.text_accent } else { p.text_muted }))
                .child(text)
        };
        match layout {
            Layout::Tiles => {
                let [first_label, second_label] = labels;
                let tile = |pane: usize, rect: Rect, element: ImageElement, text: String| {
                    placed(rect)
                        .overflow_hidden()
                        .bg(color(p.background))
                        .child(element)
                        .child(div().absolute().top_2().left_2().child(label(pane, text)))
                        .when(pane == active, |s| s.child(div().absolute().inset_0().border_1().border_color(color(p.text_accent))))
                        .into_any_element()
                };
                vec![tile(0, rects[0], first_element, first_label), tile(1, rects[1], second_element, second_label)]
            }
            Layout::Slider => {
                let cut = compare::split_px(split, vertical, area);
                let (clip, inner, line, grab) = if vertical {
                    (
                        Rect { x: 0.0, y: cut, w: area.0, h: (area.1 - cut).max(0.0) },
                        Rect { x: 0.0, y: -cut, w: area.0, h: area.1 },
                        Rect { x: 0.0, y: cut - 1.0, w: area.0, h: 2.0 },
                        Rect { x: 0.0, y: cut - compare::SPLIT_GRAB, w: area.0, h: compare::SPLIT_GRAB * 2.0 },
                    )
                } else {
                    (
                        Rect { x: cut, y: 0.0, w: (area.0 - cut).max(0.0), h: area.1 },
                        Rect { x: -cut, y: 0.0, w: area.0, h: area.1 },
                        Rect { x: cut - 1.0, y: 0.0, w: 2.0, h: area.1 },
                        Rect { x: cut - compare::SPLIT_GRAB, y: 0.0, w: compare::SPLIT_GRAB * 2.0, h: area.1 },
                    )
                };
                let [first_label, second_label] = labels;
                let second_corner = if vertical { div().absolute().bottom_2().left_2() } else { div().absolute().top_2().right_2() };
                vec![
                    placed(rects[0]).child(first_element).into_any_element(),
                    placed(clip).overflow_hidden().child(placed(inner).child(second_element)).into_any_element(),
                    placed(line).bg(color(p.text_accent)).into_any_element(),
                    placed(grab).map(|s| if vertical { s.cursor_row_resize() } else { s.cursor_col_resize() }).into_any_element(),
                    div().absolute().top_2().left_2().child(label(0, first_label)).into_any_element(),
                    second_corner.child(label(1, second_label)).into_any_element(),
                ]
            }
        }
    }

    pub(crate) fn render_magnifier_overlay(&self, p: Palette) -> Option<AnyElement> {
        if !self.magnifier.enabled {
            return None;
        }
        let pointer = self.pointer?;
        let texture = self.magnifier.texture.clone()?;
        let logical = self.magnifier.logical.max(24.0);
        let area = self.panes.area();
        let offset = 20.0;
        let scale = self.config.ui_scale.factor();
        let panel_zone_x = area.0 - 244.0 * scale;
        let panel_zone_y = 180.0 * scale;
        let overlaps_picker = self.color_picker.enabled && pointer.1 < panel_zone_y && pointer.0 + offset + logical > panel_zone_x;
        let mut x = if overlaps_picker { pointer.0 - offset - logical } else { pointer.0 + offset };
        x = x.clamp(8.0, (area.0 - logical - 8.0).max(8.0));
        let y = (pointer.1 - logical / 2.0).clamp(8.0, (area.1 - logical - 8.0).max(8.0));
        let intrinsic = (logical, logical);
        let transform = ViewTransform { zoom: 1.0, offset: (0.0, 0.0), fit: FitMode::Free };
        let element = ImageElement::new(Some(texture), intrinsic, transform, 0, None);
        let cross = div().absolute().left(px(logical / 2.0 - 0.5)).top_0().w(px(1.0)).h_full().bg(color(p.text_accent));
        let cross_h = div().absolute().top(px(logical / 2.0 - 0.5)).left_0().h(px(1.0)).w_full().bg(color(p.text_accent));
        Some(
            div()
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(logical))
                .h(px(logical))
                .overflow_hidden()
                .rounded(rem(reveal_theme::RADIUS_SMALL))
                .border_2()
                .border_color(color(p.text_accent))
                .bg(color(p.background))
                .child(element)
                .child(cross)
                .child(cross_h)
                .into_any_element(),
        )
    }

    pub(crate) fn render_color_picker_overlay(&self, p: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.color_picker.enabled {
            return None;
        }
        let localizer = self.localizer();
        let sample = self.color_picker.sample.as_ref();
        let hint = div().text_color(color(p.text_muted)).text_size(rem(11.)).child(localizer.color_hint());
        let body: AnyElement = match sample {
            Some(sample) => {
                let copied = self.color_picker.copied_at.is_some();
                let format = self.color_picker.format;
                let value = format.format(sample.color);
                let swatch = div()
                    .size(rem(40.))
                    .flex_none()
                    .rounded(rem(RADIUS_SMALL))
                    .border_1()
                    .border_color(color(p.border))
                    .bg(color(rgba_hex(sample.color)));
                let header = div()
                    .flex()
                    .items_center()
                    .gap(rem(10.))
                    .child(swatch)
                    .child(
                        div()
                            .flex_grow(1.)
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .gap(rem(3.))
                            .child(div().font_family("monospace").text_size(rem(14.)).text_color(color(p.text)).truncate().child(value))
                            .child(
                                div()
                                    .font_family("monospace")
                                    .text_size(rem(11.))
                                    .text_color(color(p.text_muted))
                                    .child(localizer.color_pixel(sample.pixel.0, sample.pixel.1)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(rem(4.))
                            .items_end()
                            .child(
                                ui::toast_button(
                                    "color-copy",
                                    p,
                                    if copied { localizer.color_copied() } else { localizer.color_copy() },
                                    true,
                                )
                                .h(rem(24.))
                                .px(rem(8.))
                                .text_size(rem(11.))
                                .on_click(cx.listener(|this, _e, _w, cx| {
                                    if let Some(color) = this.color_picker.sample.as_ref().map(|sample| sample.color) {
                                        this.copy_color_value(color, cx);
                                    }
                                })),
                            )
                            .child(
                                ui::toast_button("color-format", p, format.label(), false)
                                    .h(rem(24.))
                                    .px(rem(8.))
                                    .text_size(rem(11.))
                                    .on_click(cx.listener(|this, _e, _w, cx| {
                                        this.color_picker.format = this.color_picker.format.next();
                                        cx.notify();
                                    })),
                            ),
                    );
                let mut recent_children: Vec<AnyElement> = Vec::new();
                for (index, recent) in self.color_picker.recent.iter().take(8).enumerate() {
                    let value = *recent;
                    recent_children.push(
                        div()
                            .id(("recent-color", index))
                            .w(rem(18.))
                            .h(rem(18.))
                            .rounded(rem(RADIUS_SMALL))
                            .border_1()
                            .border_color(color(p.border))
                            .hover(|s| s.border_color(color(p.text_accent)))
                            .bg(color(rgba_hex(value)))
                            .on_click(cx.listener(move |this, _e, _w, cx| {
                                this.copy_color_value(value, cx);
                                cx.notify();
                            }))
                            .into_any_element(),
                    );
                }
                div()
                    .flex()
                    .flex_col()
                    .gap(rem(8.))
                    .child(header)
                    .children(
                        (!recent_children.is_empty())
                            .then(|| div().flex().items_center().gap(rem(6.)).flex_wrap().children(recent_children)),
                    )
                    .child(hint)
                    .into_any_element()
            }
            None => div()
                .flex()
                .flex_col()
                .gap(rem(8.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(rem(8.))
                        .child(sized_icon(Icon::Pipette, color(p.text_muted), 16.))
                        .child(div().min_w(px(0.)).text_color(color(p.text_muted)).text_size(rem(12.)).child(localizer.color_empty())),
                )
                .child(hint)
                .into_any_element(),
        };
        let panel = ui::overlay_panel(p).occlude().w(rem(232.)).overflow_hidden().rounded(rem(RADIUS_MEDIUM)).p(rem(10.)).child(body);
        Some(div().absolute().top(rem(12.)).right(rem(12.)).child(panel).into_any_element())
    }
}
