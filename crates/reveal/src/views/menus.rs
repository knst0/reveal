use gpui::{Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled, anchored, div, point, px};
use reveal_domain::config::MenuComponent;
use reveal_domain::input::Action;
use reveal_domain::locale::Localizer;
use reveal_theme::Palette;
use reveal_ui::{self as ui, MenuItem, color, rem};

use crate::actions::reveal_in_folder;
use crate::state::RevealApp;

pub(crate) fn menu_component_label(localizer: &Localizer, component: MenuComponent) -> String {
    match component {
        MenuComponent::PlayAnimation => localizer.action_play_pause(),
        MenuComponent::RevealInFolder => localizer.menu_reveal_folder(),
        other => menu_component_action(other).map_or_else(|| localizer.action_cancel(), |action| localizer.action_label(action)),
    }
}

fn menu_component_action(component: MenuComponent) -> Option<Action> {
    Some(match component {
        MenuComponent::OpenImage => Action::FileOpen,
        MenuComponent::OpenFolder => Action::FolderOpen,
        MenuComponent::QuickSelect => Action::QuickSelect,
        MenuComponent::NextImage => Action::ImgNext,
        MenuComponent::PreviousImage => Action::ImgPrev,
        MenuComponent::Fit => Action::ImgFit,
        MenuComponent::FitBest => Action::ImgFitBest,
        MenuComponent::OriginalSize => Action::ImgOrig,
        MenuComponent::ZoomIn => Action::ZoomIn,
        MenuComponent::ZoomOut => Action::ZoomOut,
        MenuComponent::Magnifier => Action::ToggleMagnifier,
        MenuComponent::ColorPicker => Action::ToggleColorPicker,
        MenuComponent::CopyColor => Action::CopyColor,
        MenuComponent::PlayAnimation => Action::PlayAnim,
        MenuComponent::CompareTiles => Action::CompareTiles,
        MenuComponent::CompareSlider => Action::CompareSlider,
        MenuComponent::CompareFlip => Action::CompareFlip,
        MenuComponent::CompareAlign => Action::CompareAlign,
        MenuComponent::CompareAlignPixels => Action::CompareAlignPixels,
        MenuComponent::CopyImage => Action::ImgCopy,
        MenuComponent::PasteImage => Action::ImgPaste,
        MenuComponent::Fullscreen => Action::ToggleFullscreen,
        MenuComponent::Theme => Action::ToggleTheme,
        MenuComponent::Settings => Action::Settings,
        MenuComponent::Delete => Action::ImgDel,
        MenuComponent::RevealInFolder | MenuComponent::Obsolete => return None,
    })
}

fn menu_component_group(component: MenuComponent) -> u8 {
    match component {
        MenuComponent::OpenImage | MenuComponent::OpenFolder => 0,
        MenuComponent::QuickSelect | MenuComponent::NextImage | MenuComponent::PreviousImage => 1,
        MenuComponent::Fit | MenuComponent::FitBest | MenuComponent::OriginalSize | MenuComponent::ZoomIn | MenuComponent::ZoomOut => 2,
        MenuComponent::Magnifier | MenuComponent::ColorPicker | MenuComponent::CopyColor => 3,
        MenuComponent::PlayAnimation => 4,
        MenuComponent::CompareTiles
        | MenuComponent::CompareSlider
        | MenuComponent::CompareFlip
        | MenuComponent::CompareAlign
        | MenuComponent::CompareAlignPixels => 5,
        MenuComponent::CopyImage | MenuComponent::PasteImage | MenuComponent::RevealInFolder => 6,
        MenuComponent::Fullscreen | MenuComponent::Theme | MenuComponent::Settings => 7,
        MenuComponent::Delete => 8,
        MenuComponent::Obsolete => 9,
    }
}

impl RevealApp {
    pub(crate) fn render_context_menu(&self, at: (f32, f32), p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let localizer = self.localizer();
        let viewer = self.active_viewer();
        let has_image = viewer.has_image();
        let has_file = viewer.current_file().is_some();
        let animated = viewer.is_animated();
        let playing = viewer.is_playing();
        let comparing = self.layout().is_some();
        let has_color = self.color_picker.sample.is_some();

        let mut children: Vec<gpui::AnyElement> = Vec::new();
        let mut last_group = None;
        for entry in self.config.menu.iter().filter(|entry| entry.enabled) {
            let component = entry.component;
            if matches!(component, MenuComponent::Obsolete) {
                continue;
            }
            if matches!(component, MenuComponent::PlayAnimation) && !animated {
                continue;
            }
            if matches!(component, MenuComponent::CompareFlip | MenuComponent::CompareAlign | MenuComponent::CompareAlignPixels)
                && !comparing
            {
                continue;
            }
            let group = menu_component_group(component);
            if last_group.is_some_and(|last| last != group) {
                children.push(ui::menu_separator(p).into_any_element());
            }
            last_group = Some(group);
            let id = ("cm", component as usize);
            if component == MenuComponent::RevealInFolder {
                children.push(
                    MenuItem::new(id, menu_component_label(&localizer, component))
                        .disabled(!has_file)
                        .render(p)
                        .on_click(cx.listener(|this, _e, _window, cx| {
                            this.context_menu = None;
                            if let Some(path) = this.active_viewer().current_file().map(std::path::Path::to_path_buf)
                                && let Err(e) = reveal_in_folder(&path)
                            {
                                let notice = this.localizer().notice_reveal_failed(&e);
                                this.notice = Some(notice);
                            }
                            cx.notify();
                        }))
                        .into_any_element(),
                );
                continue;
            }
            let Some(action) = menu_component_action(component) else {
                continue;
            };
            let enabled = match component {
                MenuComponent::QuickSelect
                | MenuComponent::OpenImage
                | MenuComponent::OpenFolder
                | MenuComponent::CompareTiles
                | MenuComponent::CompareSlider
                | MenuComponent::PasteImage
                | MenuComponent::Fullscreen
                | MenuComponent::Theme
                | MenuComponent::Settings => true,
                MenuComponent::CopyColor => has_color,
                MenuComponent::RevealInFolder | MenuComponent::Delete => has_file,
                _ => has_image,
            };
            let label = match component {
                MenuComponent::PlayAnimation if playing => localizer.menu_pause_animation(),
                MenuComponent::PlayAnimation => localizer.menu_play_animation(),
                _ => menu_component_label(&localizer, component),
            };
            children.push(
                MenuItem::new(id, label)
                    .keybinding(self.keys_for(action))
                    .disabled(!enabled)
                    .danger(component == MenuComponent::Delete)
                    .render(p)
                    .on_click(cx.listener(move |this, _e, window, cx| {
                        this.context_menu = None;
                        this.run(action, window, cx);
                    }))
                    .into_any_element(),
            );
        }

        anchored()
            .position(point(px(at.0), px(at.1)))
            .snap_to_window_with_margin(px(6.))
            .child(ui::menu_surface(p).occlude().children(children))
    }
}

impl RevealApp {
    pub(crate) fn render_canvas_menu(&self, at: (f32, f32), p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let localizer = self.localizer();
        let item = |id: &'static str, label: String, action: Action, p: Palette, cx: &mut Context<Self>| {
            MenuItem::new(id, label).render(p).on_click(cx.listener(move |this, _e, window, cx| {
                this.canvas_menu = None;
                this.run(action, window, cx);
            }))
        };
        anchored().position(point(px(at.0), px(at.1))).snap_to_window_with_margin(px(6.)).child(
            ui::menu_surface(p)
                .occlude()
                .child(div().px(rem(10.)).py(rem(4.)).text_color(color(p.text_muted)).text_size(rem(11.)).child(localizer.menu_open_hint()))
                .child(item("canvas-open-image", localizer.action_open_image(), Action::FileOpen, p, cx))
                .child(item("canvas-open-folder", localizer.action_open_folder(), Action::FolderOpen, p, cx)),
        )
    }
}
