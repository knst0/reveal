use gpui::AppContext;
use gpui::prelude::FluentBuilder;
use gpui::{
    Context, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, ParentElement, Pixels, Point, Render, StatefulInteractiveElement,
    Styled, WeakEntity, Window, div, px,
};
use reveal_domain::config::Paths;
use reveal_domain::geometry::{THEMES, TOOLBARS, UI_SCALES};
use reveal_domain::input::{ALL_ACTIONS, Action, Binding};
use reveal_domain::locale::{Catalog, LANGUAGES, Localizer};
use reveal_theme::{BASE_REM, Palette, Theme};
use reveal_ui::{self as ui, color, rem};

use crate::actions::format_binding;
use crate::state::{APPEARANCE_TOGGLES, RevealApp, SETTINGS_TABS, SettingsState, SettingsTab, ToggleField, UPDATE_TOGGLES};
use crate::views::chrome::{header, resize_handles};

pub const WINDOW_WIDTH: f32 = 620.0;
pub const WINDOW_HEIGHT: f32 = 520.0;

pub struct SettingsWindow {
    pub focus: gpui::FocusHandle,
    state: SettingsState,
    owner: WeakEntity<RevealApp>,
    paths: Paths,
    external: Option<(Palette, Palette)>,
    catalog: Catalog,
    window_title: String,
    changelog: Vec<reveal_domain::releases::Release>,
    menu_drag: Option<MenuDrag>,
    body_scroll: gpui::ScrollHandle,
    scroll_drag: Option<reveal_ui::ScrollDrag>,
    auto_scroll: Option<reveal_ui::AutoScroll>,
    auto_scroll_token: u64,
}

#[derive(Clone, Copy)]
struct MenuDrag {
    from: usize,
    to: usize,
}

impl SettingsWindow {
    pub fn new(
        state: SettingsState,
        owner: WeakEntity<RevealApp>,
        paths: Paths,
        external: Option<(Palette, Palette)>,
        catalog: Catalog,
        cx: &mut Context<Self>,
    ) -> Self {
        let window_title = catalog.localizer(state.config.language).settings_title();
        Self {
            focus: cx.focus_handle(),
            state,
            owner,
            paths,
            external,
            catalog,
            window_title,
            changelog: reveal_domain::releases::releases(),
            menu_drag: None,
            body_scroll: gpui::ScrollHandle::new(),
            scroll_drag: None,
            auto_scroll: None,
            auto_scroll_token: 0,
        }
    }

    fn localizer(&self) -> Localizer {
        self.catalog.localizer(self.state.config.language)
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let modifiers = crate::actions::modifiers_of(&event.keystroke.modifiers);
        if self.state.capturing.is_some() {
            if self.state.capture_key(&event.keystroke.key, modifiers) {
                self.preview(cx);
            }
            return;
        }
        if event.keystroke.key == "escape" {
            window.remove_window();
        }
    }

    fn preview(&mut self, cx: &mut Context<Self>) {
        let config = self.state.config.clone();
        let bindings = self.state.bindings.clone();
        self.owner
            .update(cx, |app, cx| {
                app.apply_config(config, bindings);
                cx.notify();
            })
            .ok();
        cx.notify();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if let Err(e) = self.state.persist(&self.paths) {
            log::warn!("failed to save settings: {e}");
            let notice = self.localizer().settings_save_failed(&e.to_string());
            self.state.notice = Some(notice);
            return;
        }
        let notice = self.localizer().settings_saved();
        self.state.notice = Some(notice);
        let config = self.state.config.clone();
        let bindings = self.state.bindings.clone();
        self.owner
            .update(cx, |app, cx| {
                app.apply_config(config.clone(), bindings.clone());
                app.settings_baseline = Some((config, bindings));
                cx.notify();
            })
            .ok();
    }

    fn palette(&self, system_dark: bool) -> Palette {
        reveal_theme::resolve(Theme::from_dark(self.state.config.theme.is_dark(system_dark)), self.external.as_ref())
    }

    fn finish_menu_drag(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.menu_drag.take() else {
            return;
        };
        if drag.from != drag.to {
            self.state.move_menu_component(drag.from, drag.to);
            self.preview(cx);
        }
        cx.notify();
    }

    fn toggle_menu_component(&mut self, component: reveal_domain::config::MenuComponent, cx: &mut Context<Self>) {
        self.state.toggle_menu_component(component);
        self.preview(cx);
    }

    fn settings_body(&self) -> gpui::Stateful<gpui::Div> {
        div()
            .id("settings-body")
            .flex_grow(1.)
            .min_h(px(0.))
            .flex()
            .flex_col()
            .p(rem(reveal_theme::PANEL_PADDING))
            .gap(rem(reveal_theme::SPACE_3))
            .overflow_y_scroll()
            .track_scroll(&self.body_scroll)
    }

    fn begin_scroll_drag(&mut self, pointer_y: f32) {
        self.scroll_drag = reveal_ui::begin_scroll_drag(&self.body_scroll, pointer_y);
        if self.scroll_drag.is_some() {
            self.stop_auto_scroll();
        }
    }

    fn update_scroll_drag(&mut self, pointer_y: f32) -> bool {
        let Some(drag) = self.scroll_drag else {
            return false;
        };
        reveal_ui::update_scroll_drag(&self.body_scroll, drag, pointer_y).is_some()
    }

    fn handle_middle_down(&mut self, event: &gpui::MouseDownEvent, cx: &mut Context<Self>) {
        if self.stop_auto_scroll() {
            cx.notify();
        } else if self.body_scroll.bounds().contains(&event.position) {
            self.start_auto_scroll(event.position, cx);
        }
    }

    fn handle_pointer_move(&mut self, event: &gpui::MouseMoveEvent, cx: &mut Context<Self>) {
        let mut changed = false;
        if self.scroll_drag.is_some() && event.pressed_button == Some(MouseButton::Left) {
            changed |= self.update_scroll_drag(f32::from(event.position.y));
        }
        if let Some(auto) = self.auto_scroll.as_mut() {
            auto.update(event.position);
        }
        if changed {
            cx.notify();
        }
    }

    fn stop_auto_scroll(&mut self) -> bool {
        if self.auto_scroll.take().is_some() {
            self.auto_scroll_token = self.auto_scroll_token.wrapping_add(1);
            true
        } else {
            false
        }
    }

    fn start_auto_scroll(&mut self, origin: Point<Pixels>, cx: &mut Context<Self>) {
        self.auto_scroll_token = self.auto_scroll_token.wrapping_add(1);
        let token = self.auto_scroll_token;
        self.auto_scroll = Some(reveal_ui::AutoScroll::new(origin));
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(16)).await;
                let keep = this.update(cx, |this, cx| this.advance_auto_scroll(token, cx)).unwrap_or(false);
                if !keep {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    fn advance_auto_scroll(&mut self, token: u64, cx: &mut Context<Self>) -> bool {
        if self.auto_scroll_token != token {
            return false;
        }
        let Some(auto) = self.auto_scroll else {
            return false;
        };
        if reveal_ui::auto_scroll_offset(&self.body_scroll, &auto, 0.016).is_some() {
            cx.notify();
        }
        true
    }

    fn render_scrollbar(&self, p: Palette, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        reveal_ui::scrollbar_strip("settings-scrollbar", p, &self.body_scroll, self.auto_scroll)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &gpui::MouseDownEvent, _window, cx| {
                    this.begin_scroll_drag(f32::from(event.position.y));
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(|this, event: &gpui::MouseDownEvent, _window, cx| {
                    this.handle_middle_down(event, cx);
                    cx.stop_propagation();
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &gpui::MouseMoveEvent, _window, cx| {
                this.handle_pointer_move(event, cx);
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _event: &gpui::MouseUpEvent, _window, _cx| {
                    this.scroll_drag = None;
                }),
            )
    }

    pub(crate) fn show_tab(&mut self, tab: SettingsTab, cx: &mut Context<Self>) {
        self.menu_drag = None;
        self.state.select_tab(tab);
        cx.notify();
    }

    fn render_tabs(&self, active: SettingsTab, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let localizer = self.localizer();
        div()
            .flex()
            .flex_shrink_0()
            .flex_wrap()
            .items_center()
            .gap(rem(reveal_theme::SPACE_1))
            .px(rem(reveal_theme::TOOLBAR_PADDING))
            .py(rem(reveal_theme::SPACE_2))
            .border_b_1()
            .border_color(color(p.border_variant))
            .children(SETTINGS_TABS.iter().map(|tab| {
                let tab = *tab;
                let id = match tab {
                    SettingsTab::General => "settings-tab-general",
                    SettingsTab::Menu => "settings-tab-menu",
                    SettingsTab::Keys => "settings-tab-keys",
                    SettingsTab::Changelog => "settings-tab-changelog",
                    SettingsTab::About => "settings-tab-about",
                };
                let label = tab_label(&localizer, tab);
                ui::chip(id, p, tab == active).child(label).on_click(cx.listener(move |this, _e, _w, cx| {
                    this.menu_drag = None;
                    this.state.select_tab(tab);
                    cx.notify();
                }))
            }))
    }

    fn render_footer(&self, tab: SettingsTab, dirty: bool, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let localizer = self.localizer();
        let reset = match tab {
            SettingsTab::General => Some(("settings-reset-general", localizer.reset_general())),
            SettingsTab::Menu => Some(("menu-reset", localizer.reset_menu())),
            SettingsTab::Keys => Some(("settings-reset", localizer.reset_keys())),
            SettingsTab::Changelog | SettingsTab::About => None,
        };
        let mut footer = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(rem(reveal_theme::SPACE_2))
            .px(rem(reveal_theme::PANEL_PADDING))
            .py(rem(reveal_theme::SPACE_2))
            .border_t_1()
            .border_color(color(p.border_variant));
        if let Some((id, label)) = reset {
            footer = footer.child(ui::toast_button(id, p, label, false).on_click(cx.listener(move |this, _e, _w, cx| {
                match tab {
                    SettingsTab::General => {
                        let notice = this.localizer().settings_general_reset();
                        this.state.reset_general(notice);
                    }
                    SettingsTab::Menu => {
                        this.menu_drag = None;
                        this.state.reset_menu();
                    }
                    SettingsTab::Keys => {
                        let notice = this.localizer().settings_shortcuts_reset();
                        this.state.reset_bindings(notice);
                    }
                    SettingsTab::Changelog | SettingsTab::About => {}
                }
                this.preview(cx);
            })));
        }
        let cancel = localizer.settings_cancel();
        let save = localizer.settings_save();
        footer
            .child(div().flex_grow(1.))
            .child(ui::toast_button("settings-cancel", p, cancel, false).on_click(cx.listener(|_this, _e, window, _cx| {
                window.remove_window();
            })))
            .child(ui::toast_button("settings-save", p, save, true).when(!dirty, |s| s.opacity(0.5)).on_click(cx.listener(
                |this, _e, _w, cx| {
                    this.save(cx);
                    cx.notify();
                },
            )))
    }

    fn render_general_tab(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let localizer = self.localizer();
        let config = self.state.config.clone();
        let notice = self.state.notice.clone();
        self.settings_body()
            .children(notice.map(|text| div().text_color(color(p.text_accent)).child(text)))
            .child(ui::section_label(p, localizer.section_appearance()))
            .child(div().flex().items_center().gap_2().child(div().flex_grow(1.).child(localizer.setting_language())).children(
                LANGUAGES.iter().map(|language| {
                    let language = *language;
                    let label = localizer.language_label(language);
                    ui::chip(("language", language as usize), p, language == config.language).child(label).on_click(cx.listener(
                        move |this, _e, _w, cx| {
                            this.state.set_language(language);
                            this.preview(cx);
                        },
                    ))
                }),
            ))
            .child(div().flex().items_center().gap_2().child(div().flex_grow(1.).child(localizer.setting_theme())).children(
                THEMES.iter().map(|theme| {
                    let theme = *theme;
                    let label = localizer.theme_label(theme);
                    ui::chip(("theme", theme as usize), p, self.state.config.theme == theme).child(label).on_click(cx.listener(
                        move |this, _e, _w, cx| {
                            this.state.set_theme(theme);
                            this.preview(cx);
                        },
                    ))
                }),
            ))
            .children(APPEARANCE_TOGGLES.iter().map(|field| toggle_row(*field, &config, p, cx, &localizer)))
            .child(div().flex().items_center().gap_2().child(div().flex_grow(1.).child(localizer.setting_scale())).children(
                UI_SCALES.iter().map(|scale| {
                    let scale = *scale;
                    ui::chip(("ui-scale", scale as usize), p, scale == config.ui_scale).child(scale.label()).on_click(cx.listener(
                        move |this, _e, _w, cx| {
                            this.state.set_ui_scale(scale);
                            this.preview(cx);
                        },
                    ))
                }),
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div().flex_grow(1.).min_w(px(0.)).flex().flex_col().child(div().child(localizer.setting_top_bar())).child(
                            div()
                                .whitespace_normal()
                                .text_color(color(p.text_muted))
                                .text_size(rem(12.))
                                .child(localizer.setting_top_bar_hint()),
                        ),
                    )
                    .children(TOOLBARS.iter().map(|toolbar| {
                        let toolbar = *toolbar;
                        let label = localizer.toolbar_label(toolbar);
                        ui::chip(("toolbar", toolbar as usize), p, toolbar == config.toolbar).child(label).on_click(cx.listener(
                            move |this, _e, _w, cx| {
                                this.state.set_toolbar(toolbar);
                                this.preview(cx);
                            },
                        ))
                    })),
            )
            .child(ui::section_label(p, localizer.section_updates()))
            .children(UPDATE_TOGGLES.iter().map(|field| toggle_row(*field, &config, p, cx, &localizer)))
            .child(ui::section_label(p, localizer.section_associations()))
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap_3()
                    .child(
                        div().flex_grow(1.).min_w(px(0.)).flex().flex_col().child(div().child(localizer.setting_default_viewer())).child(
                            div()
                                .text_color(color(p.text_muted))
                                .text_size(rem(12.))
                                .whitespace_normal()
                                .child(associations_hint(&localizer)),
                        ),
                    )
                    .child(ui::toast_button("set-defaults", p, localizer.assoc_set_defaults(), false).flex_shrink_0().on_click(
                        cx.listener(|this, _e, _w, cx| {
                            let setting = this.localizer().assoc_setting();
                            this.state.notice = Some(setting);
                            cx.spawn(async move |this, cx| {
                                let result = cx.background_spawn(async { reveal_domain::associations::register() }).await;
                                let _ = this.update(cx, |this, cx| {
                                    let notice = this.localizer().associations_notice(&result);
                                    this.state.notice = Some(notice);
                                    cx.notify();
                                });
                            })
                            .detach();
                            cx.notify();
                        }),
                    )),
            )
    }

    fn render_menu_tab(&mut self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let localizer = self.localizer();
        let entries = self.state.config.menu.clone();
        let drag = self.menu_drag;
        let mut preview = entries.clone();
        if let Some(drag) = drag
            && drag.from != drag.to
        {
            let entry = preview.remove(drag.from);
            preview.insert(drag.to, entry);
        }
        self.settings_body().child(div().flex().flex_col().flex_none().children(preview.into_iter().enumerate().map(|(index, entry)| {
            let component = entry.component;
            let enabled = entry.enabled;
            let label = crate::views::menus::menu_component_label(&localizer, component);
            let ghost = drag.is_some_and(|drag| drag.to == index);
            if ghost {
                return div()
                    .id(("menu-ghost", index))
                    .h(rem(42.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap_2()
                    .pl(rem(8.))
                    .pr(rem(6.))
                    .rounded(rem(reveal_theme::RADIUS_SMALL))
                    .border_1()
                    .border_dashed()
                    .border_color(color(p.text_muted))
                    .bg(color(p.element_active))
                    .opacity(0.55)
                    .child(ui::checkbox(("menu-ghost-enabled", index), p, enabled))
                    .child(div().flex_grow(1.).min_w(px(0.)).whitespace_normal().text_color(color(p.text_muted)).child(label))
                    .child(
                        div()
                            .w(rem(22.))
                            .h_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(rem(15.))
                            .text_color(color(p.text_muted))
                            .child("\u{2261}"),
                    )
                    .into_any_element();
            }
            div()
                .id(("menu-row", index))
                .h(rem(42.))
                .flex_none()
                .flex()
                .items_center()
                .gap_2()
                .pl(rem(8.))
                .pr(rem(6.))
                .rounded(rem(reveal_theme::RADIUS_SMALL))
                .hover(|s| s.bg(color(p.element_hover)))
                .child(ui::checkbox(("menu-enabled", component as usize), p, enabled).on_click(cx.listener(move |this, _e, _w, cx| {
                    this.toggle_menu_component(component, cx);
                })))
                .child(
                    div()
                        .id(("menu-label", index))
                        .flex_grow(1.)
                        .min_w(px(0.))
                        .whitespace_normal()
                        .text_color(color(if enabled { p.text } else { p.text_muted }))
                        .child(label)
                        .on_click(cx.listener(move |this, _e, _w, cx| {
                            this.toggle_menu_component(component, cx);
                        })),
                )
                .child(
                    div()
                        .id(("menu-handle", index))
                        .w(rem(22.))
                        .h_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(rem(15.))
                        .text_color(color(p.text_muted))
                        .child("\u{2261}")
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _e, _w, cx| {
                                this.menu_drag = Some(MenuDrag { from: index, to: index });
                                cx.notify();
                            }),
                        ),
                )
                .on_mouse_move(cx.listener(move |this, _e, _w, cx| {
                    if let Some(drag) = this.menu_drag.as_mut()
                        && drag.to != index
                    {
                        drag.to = index;
                        cx.notify();
                    }
                }))
                .on_mouse_up(MouseButton::Left, cx.listener(|this, _e, _w, cx| this.finish_menu_drag(cx)))
                .into_any_element()
        })))
    }

    fn render_keys_tab(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let localizer = self.localizer();
        let capturing = self.state.capturing.clone();
        let rows: Vec<(Action, Vec<Binding>, String)> = ALL_ACTIONS
            .iter()
            .map(|action| {
                let keys: Vec<Binding> = self.state.bindings.keys_for(*action).into_iter().cloned().collect();
                (*action, keys, localizer.action_label(*action))
            })
            .collect();
        let hint = match capturing.as_ref() {
            Some(target) => localizer.keys_hint_capture(&localizer.action_label(target.action)),
            None => match self.state.displaced {
                Some(other) => localizer.keys_hint_rebound(&localizer.action_label(other)),
                None => self.state.notice.clone().unwrap_or_else(|| localizer.keys_hint_click()),
            },
        };
        let press_key = localizer.keys_press();
        let unassigned = localizer.keys_unassigned();
        self.settings_body().gap_0().child(
            div()
                .flex()
                .flex_col()
                .child(div().pb_2().text_color(color(if capturing.is_some() { p.text_accent } else { p.text_muted })).child(hint))
                .children(rows.into_iter().map(|(action, keys, label)| {
                    let adding = capturing.as_ref().is_some_and(|t| t.action == action && t.replacing.is_none());
                    let mut chips: Vec<gpui::AnyElement> = Vec::new();
                    for (index, binding) in keys.iter().enumerate() {
                        let recapturing = capturing.as_ref().is_some_and(|t| t.replacing.as_ref() == Some(binding));
                        let for_click = binding.clone();
                        let for_remove = binding.clone();
                        let chip_label = if recapturing { press_key.clone() } else { format_binding(binding) };
                        chips.push(
                            ui::chip(("bind", action as usize * 16 + index), p, recapturing)
                                .gap_1()
                                .child(chip_label)
                                .child(
                                    div()
                                        .id(("unbind", action as usize * 16 + index))
                                        .text_color(color(p.text_muted))
                                        .hover(|s| s.text_color(color(p.danger)))
                                        .child("\u{00d7}")
                                        .occlude()
                                        .on_click(cx.listener(move |this, _e, _w, cx| {
                                            this.state.remove_binding(&for_remove);
                                            this.preview(cx);
                                        })),
                                )
                                .on_click(cx.listener(move |this, _e, _w, cx| {
                                    this.state.begin_recapture(action, for_click.clone());
                                    cx.notify();
                                }))
                                .into_any_element(),
                        );
                    }
                    if keys.is_empty() && !adding {
                        chips.push(
                            div()
                                .h(rem(reveal_theme::CHIP_HEIGHT))
                                .flex()
                                .items_center()
                                .text_color(color(p.text_muted))
                                .child(unassigned.clone())
                                .into_any_element(),
                        );
                    }
                    chips.push(
                        ui::chip(("add-bind", action as usize), p, adding)
                            .child(if adding { press_key.clone() } else { "+".to_owned() })
                            .on_click(cx.listener(move |this, _e, _w, cx| {
                                this.state.begin_capture(action);
                                cx.notify();
                            }))
                            .into_any_element(),
                    );
                    div()
                        .py_1()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().flex_grow(1.).min_w(px(0.)).child(label))
                        .child(div().flex().flex_none().items_center().gap_1().flex_wrap().children(chips))
                })),
        )
    }

    fn render_changelog_tab(&self, p: Palette) -> impl IntoElement {
        let localizer = self.localizer();
        let mut body = self.settings_body().gap(rem(32.));
        for release in &self.changelog {
            let mut heading = div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().text_size(rem(17.)).text_color(color(p.text_accent)).child(localizer.changelog_version(&release.version)));
            if !release.date.is_empty() {
                heading = heading.child(div().text_size(rem(12.)).text_color(color(p.text_muted)).child(release.date.clone()));
            }
            let mut block = div().flex().flex_col().gap(rem(8.)).child(heading);
            for section in &release.sections {
                let title = match section.title.as_str() {
                    "Added" => localizer.changelog_added(),
                    "Changed" => localizer.changelog_changed(),
                    "Fixed" => localizer.changelog_fixed(),
                    other => other.to_owned(),
                };
                block = block.child(div().text_color(color(p.text)).child(title));
                for item in &section.items {
                    block = block.child(
                        div().flex().items_start().gap_2().child(div().text_color(color(p.text_muted)).child("\u{2022}")).child(
                            div()
                                .flex_grow(1.)
                                .min_w(px(0.))
                                .whitespace_normal()
                                .text_size(rem(12.))
                                .text_color(color(p.text_muted))
                                .child(item.clone()),
                        ),
                    );
                }
            }
            body = body.child(block);
        }
        body
    }

    fn render_about_tab(&mut self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let localizer = self.localizer();
        let repository = reveal_domain::formats::REPO_URL;
        let url = repository.to_owned();
        self.settings_body()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().text_size(rem(20.)).text_color(color(p.text_accent)).child("Reveal"))
                    .child(div().text_color(color(p.text_muted)).child(localizer.about_tagline()))
                    .child(div().child(version_line(&localizer))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(ui::chip("about-repo", p, false).child(localizer.about_repository()).on_click(cx.listener(
                        move |_this, _e, _w, _cx| {
                            if let Err(e) = open::that_detached(&url) {
                                log::warn!("failed to open repository: {e}");
                            }
                        },
                    )))
                    .child(ui::chip("about-issues", p, false).child(localizer.about_report()).on_click(cx.listener(
                        |_this, _e, _w, _cx| {
                            if let Err(e) = open::that_detached(format!("{}/issues", reveal_domain::formats::REPO_URL)) {
                                log::warn!("failed to open issues: {e}");
                            }
                        },
                    ))),
            )
            .child(ui::section_label(p, localizer.section_locations()))
            .child(info_row(p, localizer.about_configuration(), self.paths.config_file().display().to_string()))
            .child(info_row(p, localizer.about_cache(), self.paths.cache_file().display().to_string()))
            .child(ui::section_label(p, localizer.section_credits()))
            .child(credit_row(p, "Ukiyo", "https://github.com/knst0/ukiyo", "MIT"))
            .child(credit_row(p, "GPUI", "https://github.com/zed-industries/zed", "Apache-2.0"))
            .child(credit_row(p, "Lucide", "https://github.com/lucide-icons/lucide", "ISC"))
    }
}

fn tab_label(localizer: &Localizer, tab: SettingsTab) -> String {
    match tab {
        SettingsTab::General => localizer.tab_general(),
        SettingsTab::Menu => localizer.tab_menu(),
        SettingsTab::Keys => localizer.tab_keys(),
        SettingsTab::Changelog => localizer.tab_changelog(),
        SettingsTab::About => localizer.tab_about(),
    }
}

fn toggle_label(localizer: &Localizer, field: ToggleField) -> String {
    match field {
        ToggleField::SmoothScaling => localizer.toggle_smooth_scaling(),
        ToggleField::StartFullscreen => localizer.toggle_start_fullscreen(),
        ToggleField::UpdateCheck => localizer.toggle_update_check(),
        ToggleField::UpdateAutoInstall => localizer.toggle_update_auto(),
    }
}

fn toggle_description(localizer: &Localizer, field: ToggleField) -> String {
    match field {
        ToggleField::SmoothScaling => localizer.toggle_smooth_scaling_desc(),
        ToggleField::StartFullscreen => localizer.toggle_start_fullscreen_desc(),
        ToggleField::UpdateCheck => localizer.toggle_update_check_desc(),
        ToggleField::UpdateAutoInstall => localizer.toggle_update_auto_desc(),
    }
}

fn version_line(localizer: &Localizer) -> String {
    let version = env!("CARGO_PKG_VERSION");
    let commit = env!("REVEAL_COMMIT");
    if commit.is_empty() { localizer.about_version(version) } else { localizer.about_version_commit(version, commit) }
}

fn toggle_row(
    field: ToggleField,
    config: &reveal_domain::config::Configuration,
    p: Palette,
    cx: &mut Context<SettingsWindow>,
    localizer: &Localizer,
) -> gpui::AnyElement {
    let value = field.get(config);
    let enabled = field.enabled(config);
    let label = toggle_label(localizer, field);
    let description = toggle_description(localizer, field);
    let state_label = if value { localizer.common_on() } else { localizer.common_off() };
    div()
        .flex()
        .items_center()
        .gap_3()
        .when(!enabled, |s| s.opacity(0.5))
        .child(
            div()
                .flex_grow(1.)
                .min_w(px(0.))
                .flex()
                .flex_col()
                .child(div().child(label))
                .child(div().text_color(color(p.text_muted)).text_size(rem(12.)).whitespace_normal().child(description)),
        )
        .child(if enabled {
            ui::chip(("toggle", field as usize), p, value)
                .min_w(rem(52.))
                .flex_shrink_0()
                .child(state_label)
                .on_click(cx.listener(move |this, _e, _w, cx| {
                    this.state.toggle(field);
                    this.preview(cx);
                }))
                .into_any_element()
        } else {
            ui::static_chip(p, value).min_w(rem(52.)).flex_shrink_0().child(state_label).into_any_element()
        })
        .into_any_element()
}

fn associations_hint(localizer: &Localizer) -> String {
    if cfg!(target_os = "windows") {
        localizer.assoc_hint_windows()
    } else if cfg!(target_os = "macos") {
        localizer.assoc_hint_macos()
    } else {
        localizer.assoc_hint_linux()
    }
}

fn info_row(p: Palette, label: String, value: String) -> impl IntoElement {
    div()
        .flex()
        .items_start()
        .gap_3()
        .child(div().w(rem(124.)).flex_shrink_0().text_color(color(p.text_muted)).child(label))
        .child(div().flex_grow(1.).child(value))
}

fn credit_row(p: Palette, name: &'static str, repository: &'static str, license: &'static str) -> impl IntoElement {
    let url = repository.to_owned();
    div()
        .id(name)
        .flex()
        .items_center()
        .gap_3()
        .py_1()
        .px_1()
        .rounded(rem(reveal_theme::RADIUS_SMALL))
        .hover(|s| s.bg(color(p.element_hover)))
        .child(
            div()
                .flex_grow(1.)
                .flex()
                .flex_col()
                .child(div().child(name))
                .child(div().text_color(color(p.text_muted)).text_size(rem(11.)).child(repository)),
        )
        .child(ui::static_chip(p, false).child(license))
        .on_click(move |_e: &gpui::ClickEvent, _w: &mut Window, _cx: &mut gpui::App| {
            if let Err(e) = open::that_detached(&url) {
                log::warn!("failed to open {url}: {e}");
            }
        })
}

impl Render for SettingsWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette(crate::state::appearance_is_dark(window.appearance()));
        let tab = self.state.tab;
        let dirty = self.state.is_dirty();
        let title = self.localizer().settings_title();
        if title != self.window_title {
            window.set_window_title(&title);
            self.window_title = title.clone();
        }
        window.set_rem_size(px(BASE_REM * self.state.config.ui_scale.factor()));
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(color(p.background))
            .text_color(color(p.text))
            .text_size(rem(13.))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event, window, cx| this.on_key(event, window, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _event: &gpui::MouseDownEvent, _window, cx| {
                    if this.stop_auto_scroll() {
                        cx.notify();
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(|this, event: &gpui::MouseDownEvent, _window, cx| {
                    this.handle_middle_down(event, cx);
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _e, _w, cx| {
                    this.scroll_drag = None;
                    this.finish_menu_drag(cx);
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &gpui::MouseMoveEvent, _window, cx| {
                this.handle_pointer_move(event, cx);
            }))
            .on_scroll(cx.listener(|this, _event: &gpui::ScrollEvent, _window, cx| {
                if this.stop_auto_scroll() {
                    cx.notify();
                }
            }))
            .child(header(p, title, window))
            .child(self.render_tabs(tab, p, cx))
            .child(
                div()
                    .relative()
                    .flex_grow(1.)
                    .min_h(px(0.))
                    .flex()
                    .flex_col()
                    .child(match tab {
                        SettingsTab::General => self.render_general_tab(p, cx).into_any_element(),
                        SettingsTab::Menu => self.render_menu_tab(p, cx).into_any_element(),
                        SettingsTab::Keys => self.render_keys_tab(p, cx).into_any_element(),
                        SettingsTab::Changelog => self.render_changelog_tab(p).into_any_element(),
                        SettingsTab::About => self.render_about_tab(p, cx).into_any_element(),
                    })
                    .child(self.render_scrollbar(p, cx)),
            )
            .child(self.render_footer(tab, dirty, p, cx))
            .children(resize_handles(window))
    }
}

impl gpui::Focusable for SettingsWindow {
    fn focus_handle(&self, _cx: &gpui::App) -> gpui::FocusHandle {
        self.focus.clone()
    }
}
