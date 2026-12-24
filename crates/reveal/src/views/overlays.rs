use gpui::{Context, Div, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled, div};
use reveal_domain::update::UpdateNotice;
use reveal_theme::{Palette, RADIUS_MEDIUM, SPACE_2};
use reveal_ui::{self as ui, color, rem};

use crate::state::{RevealApp, SettingsTab};

impl RevealApp {
    pub(crate) fn render_drop_overlay(&self, p: Palette) -> Div {
        let localizer = self.localizer();
        let mut backdrop = color(p.background);
        backdrop.a = 0.84;
        div().absolute().inset_0().flex().items_center().justify_center().bg(backdrop).child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(rem(SPACE_2))
                .px(rem(48.))
                .py(rem(36.))
                .rounded(rem(RADIUS_MEDIUM))
                .border_1()
                .border_color(color(p.text_accent))
                .child(div().text_size(rem(18.)).text_color(color(p.text)).child(localizer.drop_title()))
                .child(div().text_size(rem(13.)).text_color(color(p.text_muted)).child(localizer.drop_subtitle())),
        )
    }

    pub(crate) fn render_update_toast(&self, notice: UpdateNotice, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let localizer = self.localizer();
        let body = match &notice {
            UpdateNotice::Available { version } => ui::toast(p)
                .child(ui::toast_title(p, localizer.update_available()))
                .child(ui::toast_body(p, localizer.update_ready(version)))
                .child(
                    ui::toast_actions()
                        .child(ui::toast_button("update-never", p, localizer.update_dont_show(), false).on_click(cx.listener(
                            |this, _e, _w, cx| {
                                this.disable_update_checks();
                                cx.notify();
                            },
                        )))
                        .child(ui::toast_button("update-close", p, localizer.common_close(), false).on_click(cx.listener(
                            |this, _e, _w, cx| {
                                this.dismiss_update_notice();
                                cx.notify();
                            },
                        )))
                        .child(
                            ui::toast_button(
                                "update-now",
                                p,
                                if self.update_busy { localizer.update_busy() } else { localizer.update_button() },
                                true,
                            )
                            .on_click(cx.listener(|this, _e, _w, cx| {
                                this.install_update_now(cx);
                            })),
                        ),
                ),
            UpdateNotice::Managed { version, by } => ui::toast(p)
                .child(ui::toast_title(p, localizer.update_available()))
                .child(ui::toast_body(p, localizer.update_managed(version, &localizer.install_hint(*by))))
                .child(
                    ui::toast_actions()
                        .child(ui::toast_button("update-never", p, localizer.update_dont_show(), false).on_click(cx.listener(
                            |this, _e, _w, cx| {
                                this.disable_update_checks();
                                cx.notify();
                            },
                        )))
                        .child(ui::toast_button("update-close", p, localizer.common_close(), false).on_click(cx.listener(
                            |this, _e, _w, cx| {
                                this.dismiss_update_notice();
                                cx.notify();
                            },
                        )))
                        .child(ui::toast_button("update-release", p, localizer.update_release_notes(), true).on_click(cx.listener(
                            move |this, _e, _w, cx| {
                                let _ = version;
                                this.dismiss_update_notice();
                                this.open_settings_tab(SettingsTab::Changelog, cx);
                            },
                        ))),
                ),
            UpdateNotice::Installed { version } => ui::toast(p)
                .child(ui::toast_title(p, localizer.update_installed()))
                .child(ui::toast_body(p, localizer.update_installed_body(version)))
                .child(ui::toast_actions().child(ui::toast_button("update-ok", p, localizer.common_ok(), true).on_click(cx.listener(
                    |this, _e, _w, cx| {
                        this.dismiss_update_notice();
                        cx.notify();
                    },
                )))),
            UpdateNotice::Upgraded { from, to } => {
                let summary = match from {
                    Some(from) => localizer.update_upgraded_from(from, to),
                    None => localizer.update_upgraded_to(to),
                };
                ui::toast(p).child(ui::toast_title(p, localizer.update_welcome(to))).child(ui::toast_body(p, summary)).child(
                    ui::toast_actions()
                        .child(ui::toast_button("changelog-close", p, localizer.common_close(), false).on_click(cx.listener(
                            |this, _e, _w, cx| {
                                this.dismiss_update_notice();
                                cx.notify();
                            },
                        )))
                        .child(ui::toast_button("changelog-open", p, localizer.update_whats_new(), true).on_click(cx.listener(
                            move |this, _e, _w, cx| {
                                this.dismiss_update_notice();
                                this.open_settings_tab(SettingsTab::Changelog, cx);
                            },
                        ))),
                )
            }
        };
        ui::toast_container().child(body.occlude())
    }
}
