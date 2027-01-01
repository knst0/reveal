use gpui::prelude::FluentBuilder;
use gpui::{
    AppContext, Context, Decorations, Div, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ParentElement, Render, ResizeEdge,
    StatefulInteractiveElement, Styled, Window, WindowControlArea, div, px,
};
use reveal_domain::input::Action;
use reveal_theme::{BUTTON_SIZE, CAPTION_BUTTON_WIDTH, Palette, RADIUS_SMALL, SPACE_1, SPACE_2, TOOLBAR_HEIGHT};
use reveal_ui::{self as ui, MenuItem, color, rem};

use crate::assets::{CAPTION_ICON_SIZE, Icon, icon, sized_icon};
use crate::state::RevealApp;

struct ButtonTooltip {
    label: String,
    shortcut: Option<String>,
    p: Palette,
}

impl Render for ButtonTooltip {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap(rem(SPACE_2))
            .px(rem(SPACE_2))
            .py(rem(4.))
            .rounded(rem(RADIUS_SMALL))
            .border_1()
            .border_color(color(self.p.border))
            .bg(color(self.p.elevated))
            .text_size(rem(12.))
            .text_color(color(self.p.text))
            .child(self.label.clone())
            .children(self.shortcut.clone().map(|keys| div().text_color(color(self.p.text_muted)).child(keys)))
    }
}

pub const TRAFFIC_LIGHT_INSET: f32 = 20.0;
const TRAFFIC_LIGHT_RESERVE: f32 = 78.0;
const RESIZE_EDGE: f32 = 6.0;

pub fn traffic_light_reserve(window: &Window) -> Option<Div> {
    (cfg!(target_os = "macos") && !window.is_fullscreen() && !window.is_simple_fullscreen())
        .then(|| div().flex_shrink_0().w(rem(TRAFFIC_LIGHT_RESERVE)))
}

pub fn header(p: Palette, title: String, window: &Window) -> Div {
    ui::bar(p)
        .child(ui::bar_content().children(traffic_light_reserve(window)).child(drag_region().flex().items_center().child(title)))
        .children(window_controls(p, window))
}

pub fn titlebar_options(title: &str) -> gpui::TitlebarOptions {
    gpui::TitlebarOptions {
        title: Some(title.to_owned().into()),
        appears_transparent: true,
        traffic_light_position: Some(gpui::point(px(TRAFFIC_LIGHT_INSET), px((TOOLBAR_HEIGHT - 16.0) / 2.0))),
    }
}

pub fn drag_region() -> Div {
    div()
        .flex_grow(1.)
        .h_full()
        .window_control_area(WindowControlArea::Drag)
        .on_mouse_down(MouseButton::Left, |event: &MouseDownEvent, window, _cx| {
            if event.click_count == 2 {
                window.zoom_window();
            } else if !cfg!(target_os = "windows") {
                window.start_window_move();
            }
        })
        .on_mouse_down(MouseButton::Right, |event: &MouseDownEvent, window, _cx| {
            window.show_window_menu(event.position);
        })
}

pub fn window_controls(p: Palette, window: &Window) -> Option<Div> {
    if cfg!(target_os = "macos") {
        return None;
    }
    let controls = window.window_controls();
    let maximized = window.is_maximized();
    Some(
        div()
            .ml_2()
            .h_full()
            .flex()
            .flex_shrink_0()
            .children(controls.minimize.then(|| {
                control_button("wc-minimize", Icon::CaptionMinimize, p, false).window_control_area(WindowControlArea::Min).on_click(
                    |_e, window, _cx| {
                        window.minimize_window();
                    },
                )
            }))
            .children(controls.maximize.then(|| {
                control_button("wc-maximize", if maximized { Icon::CaptionRestore } else { Icon::CaptionMaximize }, p, false)
                    .window_control_area(WindowControlArea::Max)
                    .on_click(|_e, window, _cx| {
                        window.zoom_window();
                    })
            }))
            .child(control_button("wc-close", Icon::CaptionClose, p, true).window_control_area(WindowControlArea::Close).on_click(
                |_e, window, _cx| {
                    window.remove_window();
                },
            )),
    )
}

fn control_button(id: &'static str, kind: Icon, p: Palette, danger: bool) -> gpui::Stateful<Div> {
    let hover_bg = if danger { p.close_hover } else { p.element_hover };
    div()
        .id(id)
        .w(rem(CAPTION_BUTTON_WIDTH))
        .h_full()
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .hover(|s| s.bg(color(hover_bg)))
        .child(sized_icon(kind, color(p.text), CAPTION_ICON_SIZE))
}

pub fn resize_handles(window: &Window) -> Option<Div> {
    let Decorations::Client { .. } = window.window_decorations() else {
        return None;
    };
    Some(div().absolute().inset_0().children(RESIZE_EDGES.iter().map(|(edge, place)| {
        let edge = *edge;
        place(div()).absolute().on_mouse_down(MouseButton::Left, move |_e, window, _cx| {
            window.start_window_resize(edge);
        })
    })))
}

type Placement = fn(Div) -> Div;

const RESIZE_EDGES: [(ResizeEdge, Placement); 8] = [
    (ResizeEdge::Top, |d| d.top_0().left_0().right_0().h(px(RESIZE_EDGE))),
    (ResizeEdge::Bottom, |d| d.bottom_0().left_0().right_0().h(px(RESIZE_EDGE))),
    (ResizeEdge::Left, |d| d.top_0().bottom_0().left_0().w(px(RESIZE_EDGE))),
    (ResizeEdge::Right, |d| d.top_0().bottom_0().right_0().w(px(RESIZE_EDGE))),
    (ResizeEdge::TopLeft, |d| d.top_0().left_0().size(px(RESIZE_EDGE * 2.0))),
    (ResizeEdge::TopRight, |d| d.top_0().right_0().size(px(RESIZE_EDGE * 2.0))),
    (ResizeEdge::BottomLeft, |d| d.bottom_0().left_0().size(px(RESIZE_EDGE * 2.0))),
    (ResizeEdge::BottomRight, |d| d.bottom_0().right_0().size(px(RESIZE_EDGE * 2.0))),
];

impl RevealApp {
    pub(crate) fn render_toolbar(&self, p: Palette, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        ui::bar(p)
            .child(
                ui::bar_content()
                    .children(traffic_light_reserve(window))
                    .child(self.toolbar_button("tb-prev", Icon::ArrowLeft, Action::ImgPrev, false, p, cx))
                    .child(self.toolbar_button("tb-next", Icon::ArrowRight, Action::ImgNext, false, p, cx))
                    .child(drag_region())
                    .child(self.toolbar_button("tb-bento", Icon::Bento, Action::QuickSelect, self.quick.open, p, cx))
                    .child(self.toolbar_button("tb-magnifier", Icon::Magnifier, Action::ToggleMagnifier, self.magnifier.enabled, p, cx))
                    .child(self.toolbar_button("tb-color", Icon::Pipette, Action::ToggleColorPicker, self.color_picker.enabled, p, cx))
                    .child(self.toolbar_button("tb-settings", Icon::Settings, Action::Settings, self.settings_window.is_some(), p, cx)),
            )
            .children(window_controls(p, window))
    }

    pub(crate) fn toolbar_button(
        &self,
        id: &'static str,
        kind: Icon,
        action: Action,
        active: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let tint = color(if active { p.text_accent } else { p.text });
        let label = self.localizer().action_label(action);
        let shortcut = self.keys_for(action);
        ui::tool_button(id, p, active)
            .child(icon(kind, tint))
            .tooltip(move |_window, cx| {
                let shortcut = shortcut.clone();
                let label = label.clone();
                cx.new(|_cx| ButtonTooltip { label, shortcut, p }).into()
            })
            .on_click(cx.listener(move |this, _e, window, cx| {
                this.run(action, window, cx);
            }))
    }

    pub(crate) fn render_status_bar(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let zoom_pct = format!("{:.0}%", self.active_viewer().source_zoom() * 100.0);
        let danger = self.delete_confirmed();
        let left = self.left_status();
        let position = self.position_label();
        let dimensions = self.dimensions_label();
        ui::status_bar(p)
            .child(div().when(danger, |s| s.text_color(color(p.danger))).child(left))
            .children(position.map(|label| div().text_color(color(p.text_muted)).child(label)))
            .child(div().flex_grow(1.))
            .children(dimensions.map(|label| div().text_color(color(p.text_muted)).child(label)))
            .child(
                div()
                    .flex()
                    .gap(rem(SPACE_1))
                    .items_center()
                    .child(self.toolbar_button("sb-zoom-out", Icon::Minus, Action::ZoomOut, false, p, cx))
                    .child(
                        div()
                            .id("zoom")
                            .relative()
                            .child(
                                ui::tool_button("zoom-btn", p, self.zoom_menu_open)
                                    .w_auto()
                                    .min_w(rem(BUTTON_SIZE))
                                    .px(rem(SPACE_1))
                                    .text_size(rem(11.))
                                    .child(zoom_pct)
                                    .on_click(cx.listener(|this, _e, _w, cx| {
                                        this.zoom_menu_open = !this.zoom_menu_open;
                                        cx.notify();
                                    })),
                            )
                            .children(self.zoom_menu_open.then(|| self.render_zoom_menu(p, cx))),
                    )
                    .child(self.toolbar_button("sb-zoom-in", Icon::Plus, Action::ZoomIn, false, p, cx)),
            )
    }

    pub(crate) fn left_status(&self) -> String {
        if self.delete_confirmed() {
            return self.localizer().status_delete_confirm();
        }
        if let Some(notice) = self.notice.as_ref() {
            return notice.clone();
        }
        if self.quick.open {
            return String::new();
        }
        let viewer = self.active_viewer();
        if let Some(status) = viewer.status() {
            return self.localizer().viewer_status(status);
        }
        viewer.display_name().unwrap_or_default()
    }

    pub(crate) fn position_label(&self) -> Option<String> {
        self.active_viewer().position().map(|(index, len)| self.localizer().status_position(index, len))
    }

    pub(crate) fn dimensions_label(&self) -> Option<String> {
        let (w, h) = self.active_viewer().source_size();
        (w > 0 && h > 0).then(|| format!("{w} \u{00d7} {h}"))
    }

    pub(crate) fn delete_confirmed(&self) -> bool {
        match (self.confirm_delete.as_deref(), self.active_viewer().current_file()) {
            (Some(pending), Some(current)) => pending == current,
            _ => false,
        }
    }

    pub(crate) fn render_zoom_menu(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let item = |action: Action, p: Palette, cx: &mut Context<Self>| {
            let label = self.localizer().action_label(action);
            MenuItem::new(action.name(), label).render(p).on_click(cx.listener(move |this, _e, window, cx| {
                this.run(action, window, cx);
                this.zoom_menu_open = false;
            }))
        };
        div().absolute().bottom(rem(36.)).right_0().child(
            ui::menu_surface(p)
                .occlude()
                .min_w(rem(190.))
                .child(item(Action::ImgFit, p, cx))
                .child(item(Action::ImgFitBest, p, cx))
                .child(item(Action::ImgOrig, p, cx)),
        )
    }
}
