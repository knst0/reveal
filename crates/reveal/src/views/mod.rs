pub(crate) mod chrome;
mod menus;
mod overlays;
mod quick_select;
pub(crate) mod settings;
mod viewer;

use gpui::{
    Context, ExternalPaths, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, MouseUpEvent, ParentElement, Render, Styled,
    Window, div, px,
};

use reveal_domain::decode::DecoderSet;
use reveal_theme::{BASE_REM, STATUS_BAR_HEIGHT};
use reveal_ui::color;

use crate::state::RevealApp;
use chrome::resize_handles;

pub(crate) fn attach_external_drop(element: gpui::Div, cx: &mut Context<RevealApp>) -> gpui::Div {
    element
        .can_drop(|dragged, _window, _cx| {
            dragged
                .downcast_ref::<ExternalPaths>()
                .is_some_and(|paths| paths.paths().iter().any(|path| path.is_dir() || DecoderSet::is_supported(path)))
        })
        .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
            this.open_dropped_paths(paths.paths(), window, cx);
        }))
        .on_drag_move(cx.listener(|this, event: &gpui::DragMoveEvent<ExternalPaths>, _window, cx| {
            let hovering = event.bounds.contains(&event.event.position)
                && event.drag(cx).paths().iter().any(|path| path.is_dir() || DecoderSet::is_supported(path));
            let point = this.to_image_area(event.event.position);
            let retargeted = hovering && this.hover_pane(point);
            if this.drop_hover != hovering || retargeted {
                this.drop_hover = hovering;
                cx.notify();
            }
        }))
}

pub(crate) fn attach_quick_pointer(element: gpui::Div, cx: &mut Context<RevealApp>) -> gpui::Div {
    element
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _event: &MouseDownEvent, _window, cx| {
                if this.stop_quick_auto_scroll() {
                    cx.notify();
                }
            }),
        )
        .on_mouse_down(
            MouseButton::Middle,
            cx.listener(|this, event: &MouseDownEvent, _window, cx| {
                this.handle_quick_middle_down(event, cx);
            }),
        )
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|this, _event: &MouseUpEvent, _window, _cx| {
                this.quick.scroll_drag = None;
            }),
        )
        .on_mouse_move(cx.listener(|this, event: &gpui::MouseMoveEvent, _window, cx| {
            if this.handle_quick_pointer_move(event) {
                cx.notify();
            }
        }))
}

impl RevealApp {
    pub(crate) fn open_external_paths(&mut self, paths: &[std::path::PathBuf], cx: &mut Context<Self>) {
        if self.quick.open {
            self.close_quick_detached(cx);
        }
        self.open_dropped(paths);
        self.notice = None;
        cx.notify();
    }

    fn open_dropped_paths(&mut self, paths: &[std::path::PathBuf], window: &mut Window, cx: &mut Context<Self>) {
        if self.quick.open {
            self.close_quick(window, cx);
        }
        self.clear_sampling(window, cx);
        self.open_dropped(paths);
        self.notice = None;
        cx.notify();
    }
}

impl Render for RevealApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let size = window.viewport_size();
        if self.drop_hover && !cx.has_active_drag() {
            self.drop_hover = false;
        }
        self.record_window_geometry(window);
        self.system_dark = crate::state::appearance_is_dark(window.appearance());
        self.sync_scan_forwarder();
        let timer_active = self.next_time_based_delay().is_some();
        if timer_active != self.timer_active {
            self.timer_active = timer_active;
            self.wake();
        }
        let scale = self.config.ui_scale.factor();
        window.set_rem_size(px(BASE_REM * scale));
        self.scale_factor = window.scale_factor();
        let chrome = (self.toolbar_height() + STATUS_BAR_HEIGHT) * scale;
        self.panes.set_area(f32::from(size.width), (f32::from(size.height) - chrome).max(1.0));
        let rects = self.pane_rects();
        let mut resized = false;
        for (pane, rect) in rects.iter().enumerate().take(self.visible_panes()) {
            let viewer = self.pane_mut(pane);
            resized |= viewer.set_viewport(rect.w, rect.h);
            resized |= viewer.set_scale_factor(window.scale_factor());
        }
        if resized {
            self.schedule_reprepare(cx);
        }
        if self.pending_open.is_some()
            && size.width > px(0.)
            && size.height > px(0.)
            && let Some(path) = self.pending_open.take()
        {
            self.active_viewer_mut().open(&path);
            self.sync_scan_forwarder();
        }
        self.apply_pending_previews();
        let title = self.compute_title();
        if title != self.window_title {
            window.set_window_title(&title);
            self.window_title = title;
        }
        let p = self.palette();
        let context_menu = self.context_menu;
        let root = div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(color(p.background))
            .text_color(color(p.text))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event, window, cx| this.on_key(event, window, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _event: &MouseDownEvent, _window, cx| {
                    if this.stop_quick_auto_scroll() {
                        cx.notify();
                    }
                    if this.context_menu.take().is_some() || this.canvas_menu.take().is_some() || this.zoom_menu_open {
                        this.zoom_menu_open = false;
                        cx.notify();
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(|this, event: &MouseDownEvent, _window, cx| {
                    if this.quick.open {
                        this.handle_quick_middle_down(event, cx);
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, _window, cx| {
                    if this.quick.open {
                        return;
                    }
                    this.zoom_menu_open = false;
                    this.canvas_menu = None;
                    this.context_menu = Some((f32::from(event.position.x), f32::from(event.position.y)));
                    cx.notify();
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _event: &MouseUpEvent, _window, _cx| {
                    this.quick.scroll_drag = None;
                    this.drag_from = None;
                    this.panes.end_split_drag();
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &gpui::MouseMoveEvent, window, cx| {
                if this.quick.open {
                    if this.handle_quick_pointer_move(event) {
                        cx.notify();
                    }
                    return;
                }
                let point = this.to_image_area(event.position);
                if event.pressed_button != Some(MouseButton::Left) {
                    let mut changed = this.drag_from.take().is_some();
                    changed |= this.panes.end_split_drag();
                    changed |= this.set_pointer(point, window, cx);
                    if changed {
                        cx.notify();
                    }
                    return;
                }
                if this.panes.compare().is_some_and(|compare| compare.dragging_split) {
                    this.panes.move_split(point);
                    cx.notify();
                    return;
                }
                let Some((previous_x, previous_y)) = this.drag_from else {
                    return;
                };
                let now = (f32::from(event.position.x), f32::from(event.position.y));
                let only = crate::actions::held_ctrl(&event.modifiers).then_some(this.drag_pane);
                for pane in this.targets(only) {
                    this.pane_mut(pane).pan((now.0 - previous_x, now.1 - previous_y));
                }
                this.drag_from = Some(now);
                this.pointer = Some(point);
                this.refresh_sampling(window, cx);
                cx.notify();
            }))
            .on_scroll(cx.listener(|this, event: &gpui::ScrollEvent, window, cx| {
                if this.quick.open {
                    return;
                }
                let point = this.to_image_area(event.position);
                if event.source == gpui::ScrollSource::Touch {
                    let delta = match event.delta {
                        gpui::ScrollDelta::Pixels(p) => (f32::from(p.x), f32::from(p.y)),
                        gpui::ScrollDelta::Lines(l) => (l.x * 16.0, l.y * 16.0),
                    };
                    if delta == (0.0, 0.0) || !this.panes.in_image_area(point) {
                        return;
                    }
                    for pane in this.targets(None) {
                        this.pane_mut(pane).pan(delta);
                    }
                    this.set_pointer(point, window, cx);
                    cx.notify();
                    return;
                }
                let delta = match event.delta {
                    gpui::ScrollDelta::Pixels(p) => f32::from(p.y) / 50.0,
                    gpui::ScrollDelta::Lines(l) => l.y,
                };
                if delta == 0.0 {
                    return;
                }
                let pane = this.pane_at(point);
                let cursor = this.pane_local(pane, point);
                let factor = 1.1f32.powf(delta.clamp(-5.0, 5.0));
                for target in this.targets(crate::actions::held_ctrl(&event.modifiers).then_some(pane)) {
                    this.pane_mut(target).zoom_at(factor, cursor);
                }
                this.set_pointer(point, window, cx);
                cx.notify();
            }))
            .capture_pinch(cx.listener(|this, event: &gpui::PinchEvent, window, cx| {
                let position = (f32::from(event.position.x), f32::from(event.position.y));
                match event.phase {
                    gpui::TouchPhase::Started => {
                        this.pinch_tracker.begin();
                        this.pinch_last_position = Some(position);
                    }
                    gpui::TouchPhase::Ended | gpui::TouchPhase::Cancelled => {
                        this.pinch_tracker.end();
                        this.pinch_last_position = None;
                        return;
                    }
                    gpui::TouchPhase::Moved => {}
                }
                let factor = {
                    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
                    {
                        this.pinch_tracker.absolute_difference(event.delta).unwrap_or(1.0)
                    }
                    #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
                    {
                        this.pinch_tracker.relative(event.delta).unwrap_or(1.0)
                    }
                };
                let pan_delta = this.pinch_last_position.map_or((0.0, 0.0), |last| (position.0 - last.0, position.1 - last.1));
                this.pinch_last_position = Some(position);
                if this.quick.open {
                    return;
                }
                let point = this.to_image_area(event.position);
                let mut changed = this.hover_pane(point);
                let pane = this.pane_at(point);
                let cursor = this.pane_local(pane, point);
                for target in this.targets(crate::actions::held_ctrl(&event.modifiers).then_some(pane)) {
                    if pan_delta != (0.0, 0.0) {
                        this.pane_mut(target).pan(pan_delta);
                        changed = true;
                    }
                    if factor != 1.0 {
                        this.pane_mut(target).zoom_at(factor, cursor);
                        changed = true;
                    }
                }
                if changed {
                    this.set_pointer(point, window, cx);
                    cx.notify();
                }
            }))
            .children(self.toolbar_visible.then(|| self.render_toolbar(p, window, cx)))
            .child(self.render_image_area(p, window, cx))
            .child(self.render_status_bar(p, cx))
            .children(self.update_notice.clone().map(|notice| self.render_update_toast(notice, p, cx)))
            .children(context_menu.map(|at| self.render_context_menu(at, p, cx)))
            .children(self.canvas_menu.map(|at| self.render_canvas_menu(at, p, cx)))
            .children(self.drop_hover.then(|| self.render_drop_overlay(p)))
            .children(resize_handles(window));
        attach_external_drop(root, cx)
    }
}

impl gpui::Focusable for RevealApp {
    fn focus_handle(&self, _cx: &gpui::App) -> gpui::FocusHandle {
        self.focus.clone()
    }
}
