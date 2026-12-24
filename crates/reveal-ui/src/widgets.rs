use gpui::prelude::FluentBuilder;
use gpui::{Div, Hsla, InteractiveElement, ParentElement, Rems, StatefulInteractiveElement, Styled, div, rems, rgb};

use reveal_theme::{
    BASE_REM, BUTTON_SIZE, CHIP_HEIGHT, MENU_ITEM_HEIGHT, MENU_MIN_WIDTH, PANEL_PADDING, Palette, RADIUS_MEDIUM, RADIUS_SMALL, SPACE_1,
    SPACE_2, SPACE_4, STATUS_BAR_HEIGHT, STATUS_PADDING, TOAST_WIDTH, TOOLBAR_HEIGHT, TOOLBAR_PADDING,
};

pub fn color(value: u32) -> Hsla {
    rgb(value).into()
}

pub fn rem(design_px: f32) -> Rems {
    rems(design_px / BASE_REM)
}

pub fn bar(p: Palette) -> Div {
    div()
        .h(rem(TOOLBAR_HEIGHT))
        .flex_shrink_0()
        .flex()
        .items_center()
        .bg(color(p.bar))
        .border_b_1()
        .border_color(color(p.border))
        .text_color(color(p.text))
        .text_size(rem(13.))
}

pub fn bar_content() -> Div {
    div().h_full().flex_grow(1.).flex().items_center().gap_1().px(rem(TOOLBAR_PADDING))
}

pub fn status_bar(p: Palette) -> Div {
    div()
        .h(rem(STATUS_BAR_HEIGHT))
        .flex_shrink_0()
        .px(rem(STATUS_PADDING))
        .flex()
        .items_center()
        .gap_3()
        .bg(color(p.bar))
        .border_t_1()
        .border_color(color(p.border))
        .text_color(color(p.text_muted))
        .text_size(rem(13.))
}

pub fn tool_button(id: impl Into<gpui::ElementId>, p: Palette, active: bool) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .size(rem(BUTTON_SIZE))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .gap_0()
        .rounded(rem(RADIUS_SMALL))
        .text_color(if active { color(p.text_accent) } else { color(p.text) })
        .when(active, |s| s.bg(color(p.element_active)))
        .hover(|s| s.bg(color(p.element_hover)))
        .active(|s| s.bg(color(p.element_active)))
}

pub fn menu_surface(p: Palette) -> Div {
    div()
        .py(rem(SPACE_1))
        .min_w(rem(MENU_MIN_WIDTH))
        .flex()
        .flex_col()
        .bg(color(p.elevated))
        .border_1()
        .border_color(color(p.border))
        .rounded(rem(RADIUS_MEDIUM))
        .shadow_lg()
        .text_size(rem(13.))
        .text_color(color(p.text))
        .on_mouse_down(gpui::MouseButton::Left, |_event, _window, cx| cx.stop_propagation())
}

pub fn menu_separator(p: Palette) -> Div {
    div().my(rem(SPACE_1)).h(rem(1.)).bg(color(p.border_variant))
}

pub struct MenuItem {
    id: gpui::ElementId,
    label: gpui::SharedString,
    keybinding: Option<gpui::SharedString>,
    disabled: bool,
    danger: bool,
}

impl MenuItem {
    pub fn new(id: impl Into<gpui::ElementId>, label: impl Into<gpui::SharedString>) -> Self {
        Self { id: id.into(), label: label.into(), keybinding: None, disabled: false, danger: false }
    }

    pub fn keybinding(mut self, keys: Option<String>) -> Self {
        self.keybinding = keys.map(Into::into);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn danger(mut self, danger: bool) -> Self {
        self.danger = danger;
        self
    }

    pub fn render(self, p: Palette) -> gpui::Stateful<Div> {
        let text = if self.disabled {
            color(p.text_muted)
        } else if self.danger {
            color(p.danger)
        } else {
            color(p.text)
        };
        div()
            .id(self.id)
            .mx(rem(SPACE_1))
            .px(rem(SPACE_2))
            .h(rem(MENU_ITEM_HEIGHT))
            .flex()
            .items_center()
            .gap_4()
            .rounded(rem(RADIUS_SMALL))
            .text_color(text)
            .when(!self.disabled, |s| s.hover(|s| s.bg(color(p.element_hover))))
            .child(div().flex_grow(1.).child(self.label))
            .children(self.keybinding.map(|keys| div().text_color(color(p.text_muted)).text_size(rem(12.)).child(keys)))
    }
}

pub fn overlay_panel(p: Palette) -> Div {
    div().bg(color(p.elevated)).border_1().border_color(color(p.border)).rounded(rem(RADIUS_MEDIUM)).shadow_lg().text_color(color(p.text))
}

pub fn toast_container() -> Div {
    div().absolute().bottom(rem(STATUS_BAR_HEIGHT + SPACE_2)).right(rem(SPACE_4)).flex().flex_col().items_end().gap(rem(SPACE_2))
}

pub fn toast(p: Palette) -> Div {
    overlay_panel(p).w(rem(TOAST_WIDTH)).flex().flex_col().gap(rem(SPACE_2)).p(rem(PANEL_PADDING)).text_size(rem(13.))
}

pub fn toast_actions() -> Div {
    div().mt(rem(SPACE_1)).flex().items_center().justify_end().gap(rem(SPACE_2))
}

pub fn toast_title(p: Palette, text: impl Into<gpui::SharedString>) -> Div {
    div().text_size(rem(14.)).text_color(color(p.text_accent)).child(text.into())
}

pub fn toast_body(p: Palette, text: impl Into<gpui::SharedString>) -> Div {
    div().text_color(color(p.text_muted)).child(text.into())
}

pub fn toast_button(
    id: impl Into<gpui::ElementId>,
    p: Palette,
    label: impl Into<gpui::SharedString>,
    primary: bool,
) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .px(rem(SPACE_2))
        .h(rem(CHIP_HEIGHT))
        .flex()
        .items_center()
        .justify_center()
        .rounded(rem(RADIUS_SMALL))
        .text_size(rem(12.))
        .bg(color(if primary { p.element_active } else { p.surface }))
        .text_color(color(if primary { p.text_accent } else { p.text }))
        .hover(|s| s.bg(color(p.element_hover)))
        .active(|s| s.bg(color(p.element_active)))
        .child(label.into())
}

pub fn chip(id: impl Into<gpui::ElementId>, p: Palette, active: bool) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .px(rem(SPACE_2))
        .h(rem(CHIP_HEIGHT))
        .flex()
        .items_center()
        .justify_center()
        .rounded(rem(RADIUS_SMALL))
        .text_size(rem(12.))
        .bg(color(if active { p.element_active } else { p.surface }))
        .text_color(color(if active { p.text_accent } else { p.text }))
        .hover(|s| s.bg(color(p.element_hover)))
        .active(|s| s.bg(color(p.element_active)))
}

/// Square toggle control showing whether `checked` is set.
pub fn checkbox(id: impl Into<gpui::ElementId>, p: Palette, checked: bool) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .size(rem(15.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(rem(3.))
        .border_1()
        .border_color(color(p.text_muted))
        .when(checked, |s| s.bg(color(p.text_muted)).text_color(color(p.background)))
        .text_size(rem(9.))
        .font_weight(gpui::FontWeight::BOLD)
        .hover(|s| s.border_color(color(p.text)))
        .when(checked, |s| s.child("\u{2713}"))
}

pub fn static_chip(p: Palette, active: bool) -> Div {
    div()
        .px(rem(SPACE_2))
        .h(rem(CHIP_HEIGHT))
        .flex()
        .items_center()
        .justify_center()
        .rounded(rem(RADIUS_SMALL))
        .text_size(rem(12.))
        .bg(color(if active { p.element_active } else { p.surface }))
        .text_color(color(if active { p.text_accent } else { p.text }))
}

pub fn section_label(p: Palette, text: String) -> Div {
    div().text_color(color(p.text_muted)).text_size(rem(12.)).child(text)
}
