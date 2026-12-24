use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, Context, Hsla, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, RenderImage, StatefulInteractiveElement,
    Styled, Window, div, point, px,
};
use reveal_domain::geometry::{FitMode, ViewTransform};
use reveal_domain::image_ops::downscaled_size;
use reveal_domain::locale::Localizer;
use reveal_theme::{BASE_REM, Palette, RADIUS_SMALL};
use reveal_ui::{ImageElement, color, rem};

use crate::actions::modifiers_of;
use crate::state::{QuickPhase, RevealApp, ThumbState};

const TILE_TARGET_WIDTH: f32 = 190.0;
const TILE_GAP: f32 = 8.0;
const AREA_PADDING: f32 = 16.0;
const QUICK_OPEN_DURATION: Duration = Duration::from_millis(360);
const QUICK_CLOSE_DURATION: Duration = Duration::from_millis(280);
const QUICK_ANIM_TICK: Duration = Duration::from_millis(16);
const QUICK_CLOSE_HOLD: Duration = Duration::from_secs(30);
const SKELETON_ASPECT: f32 = 0.68;

struct QuickMetrics {
    viewport_height: f32,
    columns: usize,
    tile_width: f32,
    padding: f32,
    gap: f32,
}

struct QuickTileBox {
    content_x: f32,
    content_y: f32,
    image_height: f32,
    column: usize,
}

struct QuickLayout {
    metrics: QuickMetrics,
    scale: f32,
    area_height: f32,
    content_height: f32,
    tiles: Vec<QuickTileBox>,
}

struct QuickTileArgs<'a> {
    index: usize,
    path: &'a Path,
    tile_width: f32,
    image_height: f32,
    radius: f32,
    p: Palette,
    dpr: f32,
    interactive: bool,
    localizer: &'a Localizer,
}

#[derive(Clone, Copy)]
struct AnimRect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl AnimRect {
    fn lerp(self, other: Self, t: f32) -> Self {
        Self {
            x: self.x + (other.x - self.x) * t,
            y: self.y + (other.y - self.y) * t,
            w: self.w + (other.w - self.w) * t,
            h: self.h + (other.h - self.h) * t,
        }
    }
}

fn ease_out_cubic(t: f32) -> f32 {
    let inv = 1.0 - t.clamp(0.0, 1.0);
    1.0 - inv * inv * inv
}

fn ease_in_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 }
}

fn round_to_device_pixel(logical: f32, dpr: f32) -> f32 {
    let scaled = logical * dpr;
    (scaled.abs() - 0.5).ceil().copysign(scaled) / dpr
}

fn floor_to_device_pixel(logical: f32, dpr: f32) -> f32 {
    (logical * dpr).floor() / dpr
}

fn with_alpha(mut value: Hsla, alpha: f32) -> Hsla {
    value.a *= alpha.clamp(0.0, 1.0);
    value
}

fn quick_image_height(path: &Path, tile_width: f32, probes: &HashMap<PathBuf, (u32, u32)>, thumbs: &HashMap<PathBuf, ThumbState>) -> f32 {
    let aspect = if let Some((width, height)) = probes.get(path).copied() {
        height as f32 / width.max(1) as f32
    } else if let Some(ThumbState::Ready(width, height)) = thumbs.get(path).copied() {
        height as f32 / width.max(1) as f32
    } else {
        SKELETON_ASPECT
    };
    tile_width * aspect.clamp(0.2, 2.4)
}

fn quick_skeleton(p: Palette) -> AnyElement {
    div().size_full().bg(color(p.element_hover)).into_any_element()
}

impl RevealApp {
    pub(crate) fn drop_quick_textures(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for (_, texture) in self.quick.textures.drain() {
            cx.drop_image(texture, Some(window));
        }
    }

    fn quick_metrics(&self, window: &Window) -> QuickMetrics {
        let scale = (f32::from(window.rem_size()) / BASE_REM).max(0.1);
        let dpr = window.scale_factor().max(1.0);
        let snap = |value: f32| round_to_device_pixel(value * scale, dpr) / scale;
        let area = self.panes.area();
        let padding = snap(AREA_PADDING);
        let gap = snap(TILE_GAP);
        let viewport_width = (area.0 / scale).max(160.0);
        let viewport_height = (area.1 / scale).max(120.0);
        let inner_width = (viewport_width - padding * 2.0).max(120.0);
        let columns = (((inner_width + gap) / (TILE_TARGET_WIDTH + gap)).floor() as usize).clamp(2, 10);
        let raw_tile_width = ((inner_width - gap * (columns - 1) as f32) / columns as f32).max(72.0);
        let tile_width = floor_to_device_pixel(raw_tile_width * scale, dpr) / scale;
        QuickMetrics { viewport_height, columns, tile_width, padding, gap }
    }

    fn quick_layout(&self, window: &Window) -> QuickLayout {
        let metrics = self.quick_metrics(window);
        let scale = (f32::from(window.rem_size()) / BASE_REM).max(0.1);
        let dpr = window.scale_factor().max(1.0);
        let snap = |value: f32| round_to_device_pixel(value * scale, dpr) / scale;
        let mut column_heights = vec![0.0f32; metrics.columns];
        let mut tiles = Vec::with_capacity(self.quick.all.len());
        for (index, path) in self.quick.all.iter().enumerate() {
            let column = index % metrics.columns;
            let image_height = snap(quick_image_height(path, metrics.tile_width, &self.directory_probes, &self.quick.thumbs));
            let content_x = metrics.padding + column as f32 * (metrics.tile_width + metrics.gap);
            let content_y = metrics.padding + column_heights[column];
            tiles.push(QuickTileBox { content_x, content_y, image_height, column });
            column_heights[column] += image_height + metrics.gap;
        }
        let max_height = column_heights.into_iter().fold(0.0f32, f32::max);
        let content_height = (max_height - metrics.gap).max(0.0) + metrics.padding * 2.0;
        let area_height = metrics.viewport_height * scale;
        QuickLayout { metrics, scale, area_height, content_height, tiles }
    }

    fn quick_tile_rect(layout: &QuickLayout, tile: &QuickTileBox, scroll_y: f32) -> AnimRect {
        AnimRect {
            x: tile.content_x * layout.scale,
            y: tile.content_y * layout.scale + scroll_y,
            w: layout.metrics.tile_width * layout.scale,
            h: tile.image_height * layout.scale,
        }
    }

    fn current_image_rect_at(&self, pane: usize) -> Option<AnimRect> {
        let viewer = self.pane(pane.min(1));
        let intrinsic = viewer.intrinsic();
        if intrinsic.0 <= 0.0 || intrinsic.1 <= 0.0 {
            return None;
        }
        let (x, y, w, h) = viewer.view.transform.image_bounds(intrinsic, viewer.view.viewport);
        if w <= 0.0 || h <= 0.0 {
            return None;
        }
        let pane_rect = self.pane_rects()[pane.min(1)];
        Some(AnimRect { x: pane_rect.x + x, y: pane_rect.y + y, w, h })
    }

    fn current_image_rect(&self) -> Option<AnimRect> {
        self.current_image_rect_at(self.active_pane())
    }

    fn fitted_image_rect(&self, pane: usize, path: &Path) -> AnimRect {
        let dimensions = self
            .directory_probes
            .get(path)
            .copied()
            .or_else(|| match self.quick.thumbs.get(path) {
                Some(ThumbState::Ready(width, height)) => Some((*width, *height)),
                _ => None,
            })
            .unwrap_or((4, 3));
        let pane_rect = self.pane_rects()[pane.min(1)];
        let available_width = pane_rect.w.max(1.0);
        let available_height = pane_rect.h.max(1.0);
        let scale = (available_width / dimensions.0.max(1) as f32).min(available_height / dimensions.1.max(1) as f32);
        let w = dimensions.0 as f32 * scale;
        let h = dimensions.1 as f32 * scale;
        AnimRect { x: pane_rect.x + (available_width - w) / 2.0, y: pane_rect.y + (available_height - h) / 2.0, w, h }
    }

    fn predicted_image_rect(&self, pane: usize, path: &Path) -> AnimRect {
        let Some((width, height)) = self.directory_probes.get(path).copied().or_else(|| match self.quick.thumbs.get(path) {
            Some(ThumbState::Ready(width, height)) => Some((*width, *height)),
            _ => None,
        }) else {
            return self.fitted_image_rect(pane, path);
        };
        let viewer = self.pane(pane.min(1));
        let view = &viewer.view;
        let physical = view.render_config().physical;
        let display = downscaled_size((width, height), (physical.0 as f32, physical.1 as f32));
        let dpr = view.dpr();
        let intrinsic = (display.0 as f32 / dpr, display.1 as f32 / dpr);
        let original_zoom = if intrinsic.0 > 0.0 { width as f32 / (intrinsic.0 * dpr) } else { 1.0 };
        let transform = if view.transform.fit == FitMode::Free {
            ViewTransform { zoom: view.transform.zoom, offset: view.transform.offset, fit: FitMode::Free }
        } else {
            let zoom = ViewTransform::fit_zoom_with(intrinsic, view.viewport, view.transform.fit, original_zoom);
            ViewTransform { zoom, offset: (0.0, 0.0), fit: view.transform.fit }
        };
        let (x, y, w, h) = transform.image_bounds(intrinsic, view.viewport);
        let pane_rect = self.pane_rects()[pane.min(1)];
        AnimRect { x: pane_rect.x + x, y: pane_rect.y + y, w: w.max(1.0), h: h.max(1.0) }
    }

    pub(crate) fn open_quick_select(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_directory_probes();
        let pane = self.active_pane();
        let viewer = self.pane(pane);
        let directory = viewer.directory_path().to_path_buf();
        let all = viewer.directory_entries().to_vec();
        if all.is_empty() {
            let notice = self.localizer().notice_quick_empty();
            self.notice = Some(notice);
            cx.notify();
            return;
        }
        let selected = viewer.directory_index().min(all.len().saturating_sub(1));
        let reuse = self.quick.directory.as_deref() == Some(directory.as_path()) && self.quick.all == all;
        if !reuse {
            self.drop_quick_textures(window, cx);
            self.quick_generation = self.quick_generation.wrapping_add(1);
            self.quick_inflight = 0;
            self.quick.directory = Some(directory);
            self.quick.all = all;
            self.quick.thumbs.clear();
            self.quick.textures.clear();
            self.quick.thumb_displays.clear();
            self.quick.thumb_order.clear();
            self.quick.thumb_priority.clear();
            self.quick.thumb_cursor = 0;
            self.quick.scroll = gpui::ScrollHandle::new();
            self.quick.columns = 0;
            self.quick.tile_width = 0.0;
            self.quick.viewport_height = 0.0;
        } else {
            self.quick.thumb_priority.clear();
            self.quick.thumb_cursor = 0;
        }
        self.thumb_pause.store(false, std::sync::atomic::Ordering::Relaxed);
        self.quick.open = true;
        self.quick.pane = pane;
        self.quick.phase = QuickPhase::Opening;
        self.quick.selected = selected;
        self.quick.close_target = None;
        let mut order: Vec<usize> = (0..self.quick.all.len()).collect();
        order.sort_by_key(|index| index.abs_diff(selected));
        self.quick.thumb_order = order.into_iter().map(|index| self.quick.all[index].clone()).collect();
        let layout = self.quick_layout(window);
        self.quick.columns = layout.metrics.columns;
        self.quick.tile_width = layout.metrics.tile_width;
        self.quick.viewport_height = layout.metrics.viewport_height;
        self.scroll_quick_to_selected(window);
        let visible = self.visible_quick_paths(&layout);
        self.request_quick_thumbs_for(&visible);
        self.context_menu = None;
        self.canvas_menu = None;
        self.zoom_menu_open = false;
        self.start_quick_animation(QUICK_OPEN_DURATION, cx);
    }

    fn visible_quick_paths(&self, layout: &QuickLayout) -> Vec<PathBuf> {
        let scroll_y = f32::from(self.quick.scroll.offset().y);
        let center = layout.area_height / 2.0;
        let mut visible: Vec<(f32, PathBuf)> = layout
            .tiles
            .iter()
            .enumerate()
            .filter_map(|(index, tile)| {
                let top = tile.content_y * layout.scale + scroll_y;
                let bottom = top + tile.image_height * layout.scale;
                if bottom >= -layout.area_height * 0.25 && top <= layout.area_height * 1.25 {
                    Some((((top + bottom) / 2.0 - center).abs(), self.quick.all[index].clone()))
                } else {
                    None
                }
            })
            .collect();
        visible.sort_by(|a, b| a.0.total_cmp(&b.0));
        visible.into_iter().map(|(_, path)| path).collect()
    }

    fn start_quick_animation(&mut self, duration: Duration, cx: &mut Context<Self>) {
        self.quick.anim_token = self.quick.anim_token.wrapping_add(1);
        let token = self.quick.anim_token;
        self.quick.anim_started = Some(Instant::now());
        self.quick.anim_duration = duration;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(QUICK_ANIM_TICK).await;
                let keep = this.update(cx, |this, cx| this.advance_quick_animation(token, cx)).unwrap_or(false);
                if !keep {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    fn advance_quick_animation(&mut self, token: u64, cx: &mut Context<Self>) -> bool {
        if self.quick.anim_token != token || !matches!(self.quick.phase, QuickPhase::Opening | QuickPhase::Closing) {
            return false;
        }
        let elapsed = self.quick.anim_started.map_or(self.quick.anim_duration, |started| started.elapsed());
        if elapsed < self.quick.anim_duration {
            cx.notify();
            return true;
        }
        match self.quick.phase {
            QuickPhase::Opening => {
                self.quick.phase = QuickPhase::Open;
                self.quick.anim_started = None;
                self.quick.close_target = None;
                cx.notify();
                false
            }
            QuickPhase::Closing => {
                let pane = self.quick.pane.min(1);
                let viewer = self.pane(pane);
                let ready = match self.quick.close_target.as_deref() {
                    Some(target) => viewer.current_file() == Some(target) && viewer.is_renderable(),
                    None => true,
                };
                let failed = viewer.status().is_some() && !viewer.has_image();
                if ready || failed || elapsed >= self.quick.anim_duration + QUICK_CLOSE_HOLD {
                    self.close_quick_detached(cx);
                    cx.notify();
                    false
                } else {
                    cx.notify();
                    true
                }
            }
            QuickPhase::Closed | QuickPhase::Open => false,
        }
    }

    pub(crate) fn close_quick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let _ = window;
        self.thumb_pause.store(true, std::sync::atomic::Ordering::Relaxed);
        if !self.quick.open {
            return;
        }
        self.reset_quick_state();
        cx.notify();
    }

    pub(crate) fn close_quick_detached(&mut self, _cx: &mut Context<Self>) {
        self.thumb_pause.store(true, std::sync::atomic::Ordering::Relaxed);
        if !self.quick.open {
            return;
        }
        self.reset_quick_state();
    }

    fn reset_quick_state(&mut self) {
        self.quick.open = false;
        self.quick.phase = QuickPhase::Closed;
        self.quick.pane = 0;
        self.quick.selected = 0;
        self.quick.thumb_priority.clear();
        self.quick.anim_started = None;
        self.quick.close_target = None;
        self.quick.keyboard_nav = false;
    }

    fn scroll_quick_to_selected(&mut self, window: &Window) {
        if self.quick.all.is_empty() {
            return;
        }
        let layout = self.quick_layout(window);
        let selected = self.quick.selected.min(layout.tiles.len() - 1);
        let tile = &layout.tiles[selected];
        let scale = layout.scale;
        let content_top = tile.content_y * scale;
        let content_bottom = content_top + tile.image_height * scale;
        let current = f32::from(self.quick.scroll.offset().y);
        let visible_height = layout.area_height;
        let margin = 16.0;
        let max_scroll = (layout.content_height * scale - visible_height).max(0.0);
        let mut target = current;
        if content_top + current < margin {
            target = margin - content_top;
        } else if content_bottom + current > visible_height - margin {
            target = visible_height - margin - content_bottom;
        }
        target = target.clamp(-max_scroll, 0.0);
        if (target - current).abs() > 0.5 {
            self.quick.scroll.set_offset(point(px(0.0), px(target)));
        }
    }

    pub(crate) fn toggle_quick_select(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.quick.phase {
            QuickPhase::Closed => self.open_quick_select(window, cx),
            QuickPhase::Opening => {
                self.quick.phase = QuickPhase::Open;
                self.quick.anim_started = None;
                self.quick.close_target = None;
                cx.notify();
            }
            QuickPhase::Open => {
                let target = self.active_viewer().current_file().map(Path::to_path_buf);
                if let Some(target) = target {
                    self.begin_quick_close(target, false, cx);
                } else if let Some(target) = self.selected_quick_path() {
                    self.begin_quick_close(target, false, cx);
                } else {
                    self.close_quick_detached(cx);
                    cx.notify();
                }
            }
            QuickPhase::Closing => {}
        }
    }

    pub(crate) fn begin_quick_close(&mut self, target: PathBuf, change_image: bool, cx: &mut Context<Self>) {
        if self.quick.phase != QuickPhase::Open {
            return;
        }
        if let Some(index) = self.quick.all.iter().position(|path| path == &target) {
            self.quick.selected = index;
        }
        self.notice = None;
        self.quick.pane = self.active_pane();
        self.thumb_pause.store(true, std::sync::atomic::Ordering::Relaxed);
        if change_image {
            self.quick.close_target = Some(target.clone());
            if !self.active_viewer_mut().select_path(&target) {
                self.active_viewer_mut().open(&target);
            }
            self.sync_scan_forwarder();
        } else {
            self.quick.close_target = None;
        }
        self.quick.phase = QuickPhase::Closing;
        self.start_quick_animation(QUICK_CLOSE_DURATION, cx);
    }

    pub(crate) fn handle_quick_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.quick.phase != QuickPhase::Open {
            if self.quick.phase == QuickPhase::Opening {
                if matches!(event.keystroke.key.as_str(), "escape" | "tab") {
                    self.close_quick(window, cx);
                } else if event.keystroke.key.as_str() == "enter" {
                    self.quick.phase = QuickPhase::Open;
                    self.quick.anim_started = None;
                    self.quick.close_target = None;
                    cx.notify();
                }
            }
            return true;
        }
        let modifiers = modifiers_of(&event.keystroke.modifiers);
        let key = event.keystroke.key.as_str();
        let total = self.quick.all.len();
        let columns = self.quick.columns.max(1);
        let page_rows = ((self.quick.viewport_height / 140.0).floor() as usize).max(1);
        let page = page_rows.saturating_mul(columns);
        let plain = !modifiers.cmd_ctrl && !modifiers.alt;
        let current = self.quick.selected;
        let next = match key {
            "escape" | "tab" => {
                let target = self.active_viewer().current_file().map(Path::to_path_buf);
                if let Some(target) = target {
                    self.begin_quick_close(target, false, cx);
                } else if let Some(target) = self.selected_quick_path() {
                    self.begin_quick_close(target, false, cx);
                } else {
                    self.close_quick(window, cx);
                }
                return true;
            }
            "enter" => {
                if let Some(path) = self.selected_quick_path() {
                    self.begin_quick_close(path, true, cx);
                }
                return true;
            }
            "left" | "h" if plain => current.saturating_sub(1),
            "right" | "l" if plain => (current + 1).min(total.saturating_sub(1)),
            "up" | "k" if plain => current.saturating_sub(columns),
            "down" | "j" if plain => (current + columns).min(total.saturating_sub(1)),
            "pageup" | "b" | "u" if plain => current.saturating_sub(page),
            "pagedown" | "space" | "d" if plain => (current + page).min(total.saturating_sub(1)),
            "u" if modifiers.cmd_ctrl => current.saturating_sub(page),
            "d" if modifiers.cmd_ctrl => (current + page).min(total.saturating_sub(1)),
            "home" => 0,
            "end" => total.saturating_sub(1),
            _ if key.eq_ignore_ascii_case("g") && plain => {
                if modifiers.shift || key.eq("G") {
                    total.saturating_sub(1)
                } else {
                    0
                }
            }
            _ => return true,
        };
        let next = if total == 0 { 0 } else { next.min(total - 1) };
        if next != current {
            self.quick.selected = next;
            self.quick.keyboard_nav = true;
            self.scroll_quick_to_selected(window);
            cx.notify();
        }
        true
    }

    fn quick_tile(&self, args: QuickTileArgs<'_>, cx: &mut Context<Self>) -> AnyElement {
        let QuickTileArgs { index, path, tile_width, image_height, radius, p, dpr, interactive, localizer } = args;
        let ready = match self.quick.thumbs.get(path) {
            Some(ThumbState::Ready(width, height)) => Some((*width, *height)),
            _ => None,
        };
        let failed = matches!(self.quick.thumbs.get(path), Some(ThumbState::Failed));
        let thumb = match (self.quick.textures.get(path).cloned(), ready) {
            (Some(texture), Some((width, height))) => {
                let intrinsic = (width as f32 / dpr, height as f32 / dpr);
                let viewport = (tile_width, image_height);
                let zoom = ViewTransform::fit_zoom_with(intrinsic, viewport, FitMode::Fit, 1.0);
                let transform = ViewTransform { zoom, offset: (0.0, 0.0), fit: FitMode::Fit };
                ImageElement::new(Some(texture), intrinsic, transform, 0, None).rounded(px(radius)).into_any_element()
            }
            _ if failed => div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(color(p.surface))
                .text_size(rem(11.))
                .text_color(color(p.text_muted))
                .child(localizer.quick_unreadable())
                .into_any_element(),
            _ => quick_skeleton(p),
        };
        let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let selected = index == self.quick.selected;
        let click_path = path.to_path_buf();
        let group: gpui::SharedString = format!("quick-tile-{index}").into();
        let plate = div()
            .absolute()
            .left(rem(6.))
            .bottom(rem(6.))
            .max_w(rem(tile_width - 12.))
            .px(rem(6.))
            .py(rem(2.))
            .rounded(rem(RADIUS_SMALL))
            .bg(with_alpha(color(p.background), 0.86))
            .truncate()
            .text_size(rem(11.))
            .text_color(color(p.text));
        let plate = if interactive && selected && self.quick.keyboard_nav {
            plate.opacity(1.)
        } else {
            plate.opacity(0.).group_hover(group.clone(), |style| style.opacity(1.))
        };
        div()
            .id(("quick-tile", index))
            .group(group)
            .relative()
            .w(rem(tile_width))
            .h(rem(image_height))
            .overflow_hidden()
            .rounded(rem(RADIUS_SMALL))
            .bg(color(if selected { p.element_active } else { p.surface }))
            .hover(|s| s.bg(color(p.element_hover)))
            .child(div().size_full().overflow_hidden().bg(color(p.background)).child(thumb))
            .child(plate.child(name))
            .when(interactive, |tile| {
                tile.on_mouse_move(cx.listener(move |this, _e, _window, cx| {
                    if this.quick.selected != index {
                        this.quick.selected = index;
                        this.quick.keyboard_nav = false;
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(move |this, _e, _window, cx| {
                    this.begin_quick_close(click_path.clone(), true, cx);
                }))
            })
            .into_any_element()
    }

    fn quick_flying_card(rect: AnimRect, texture: Option<(Arc<RenderImage>, usize)>, radius: f32, opacity: f32, p: Palette) -> AnyElement {
        let width = rect.w.max(1.0);
        let height = rect.h.max(1.0);
        let content = match texture {
            Some((texture, frame_index)) => {
                let transform = ViewTransform { zoom: 1.0, offset: (0.0, 0.0), fit: FitMode::Free };
                ImageElement::new(Some(texture), (width, height), transform, frame_index, None).rounded(px(radius)).into_any_element()
            }
            None => quick_skeleton(p),
        };
        div()
            .absolute()
            .left(px(rect.x))
            .top(px(rect.y))
            .w(px(width))
            .h(px(height))
            .overflow_hidden()
            .opacity(opacity)
            .rounded(px(radius))
            .bg(color(p.background))
            .child(content)
            .into_any_element()
    }

    fn render_quick_flow_grid(&self, layout: &QuickLayout, p: Palette, dpr: f32, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let localizer = self.localizer();
        let mut columns: Vec<Vec<AnyElement>> =
            (0..layout.metrics.columns).map(|_| Vec::with_capacity(self.quick.all.len() / layout.metrics.columns + 1)).collect();
        for (index, path) in self.quick.all.iter().enumerate() {
            let Some(tile) = layout.tiles.get(index) else {
                continue;
            };
            let element = self.quick_tile(
                QuickTileArgs {
                    index,
                    path,
                    tile_width: layout.metrics.tile_width,
                    image_height: tile.image_height,
                    radius: RADIUS_SMALL * layout.scale,
                    p,
                    dpr,
                    interactive: true,
                    localizer: &localizer,
                },
                cx,
            );
            columns[index % layout.metrics.columns].push(element);
        }
        div()
            .id("quick-grid")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.quick.scroll)
            .on_scroll(cx.listener(|_this, _event, _window, cx| {
                cx.notify();
            }))
            .child(div().flex().items_start().gap(rem(layout.metrics.gap)).p(rem(layout.metrics.padding)).children(
                columns.into_iter().map(|column| {
                    div().w(rem(layout.metrics.tile_width)).flex_shrink_0().flex().flex_col().gap(rem(layout.metrics.gap)).children(column)
                }),
            ))
    }

    pub(crate) fn render_bento(&mut self, p: Palette, window: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        if !self.quick.open || self.quick.phase == QuickPhase::Closed {
            return div().size_full();
        }
        let localizer = self.localizer();
        let layout = self.quick_layout(window);
        self.quick.columns = layout.metrics.columns;
        self.quick.tile_width = layout.metrics.tile_width;
        self.quick.viewport_height = layout.metrics.viewport_height;
        if self.quick.phase != QuickPhase::Closing {
            let visible = self.visible_quick_paths(&layout);
            self.request_quick_thumbs_for(&visible);
        }
        let scale = layout.scale;
        let elapsed = self.quick.anim_started.map_or(self.quick.anim_duration, |started| started.elapsed());
        let raw = if self.quick.phase == QuickPhase::Open {
            1.0
        } else {
            (elapsed.as_secs_f32() / self.quick.anim_duration.as_secs_f32().max(0.001)).clamp(0.0, 1.0)
        };
        let scroll_y = f32::from(self.quick.scroll.offset().y);
        let dpr = window.scale_factor().max(1.0);
        match self.quick.phase {
            QuickPhase::Open => {
                let grid = self.render_quick_flow_grid(&layout, p, dpr, cx);
                div().size_full().relative().overflow_hidden().bg(color(p.background)).occlude().child(grid)
            }
            QuickPhase::Opening => {
                let progress = ease_out_cubic(raw);
                let zoom = ease_in_out_cubic(raw);
                let texture = self.pane_texture(self.quick.pane.min(1), window, cx);
                let source = self.current_image_rect();
                let target = layout.tiles.get(self.quick.selected).map(|tile| Self::quick_tile_rect(&layout, tile, scroll_y));
                let selected_column = layout.tiles.get(self.quick.selected).map_or(0, |tile| tile.column);
                let selected_row = self.quick.selected / layout.metrics.columns.max(1);
                let mut children: Vec<AnyElement> = Vec::with_capacity(self.quick.all.len() + 1);
                for (index, path) in self.quick.all.iter().enumerate() {
                    let Some(tile) = layout.tiles.get(index) else {
                        continue;
                    };
                    if index == self.quick.selected {
                        continue;
                    }
                    let side = tile.column as isize - selected_column as isize;
                    let row_distance = (index / layout.metrics.columns.max(1)).abs_diff(selected_row);
                    let delay = (side.unsigned_abs() as f32 * 0.07 + row_distance as f32 * 0.018).min(0.32);
                    let local = ((progress - delay) / (1.0 - delay).max(0.01)).clamp(0.0, 1.0);
                    if local <= 0.001 {
                        continue;
                    }
                    let eased = ease_out_cubic(local);
                    let offset = side.signum() as f32 * (1.0 - eased) * 170.0 * scale;
                    let element = self.quick_tile(
                        QuickTileArgs {
                            index,
                            path,
                            tile_width: layout.metrics.tile_width,
                            image_height: tile.image_height,
                            radius: RADIUS_SMALL * scale,
                            p,
                            dpr,
                            interactive: false,
                            localizer: &localizer,
                        },
                        cx,
                    );
                    children.push(
                        div()
                            .absolute()
                            .left(px(tile.content_x * scale + offset))
                            .top(px(tile.content_y * scale + scroll_y))
                            .opacity(eased)
                            .child(element)
                            .into_any_element(),
                    );
                }
                if let (Some(source), Some(target)) = (source, target) {
                    children.push(Self::quick_flying_card(source.lerp(target, zoom), texture, RADIUS_SMALL * scale * zoom, 1.0, p));
                }
                div().size_full().relative().overflow_hidden().bg(color(p.background)).occlude().children(children)
            }
            QuickPhase::Closing => {
                let progress = ease_in_out_cubic(raw);
                let fade = 1.0 - progress;
                let pane = self.quick.pane.min(1);
                let selected_path = self.quick.all.get(self.quick.selected).cloned().or_else(|| self.quick.close_target.clone());
                let viewer_ready = selected_path.as_deref().is_some_and(|path| {
                    let viewer = self.pane(pane);
                    viewer.current_file() == Some(path) && viewer.is_renderable()
                });
                let texture = if viewer_ready {
                    self.pane_texture(pane, window, cx)
                } else {
                    selected_path.as_ref().and_then(|path| self.quick.textures.get(path).cloned()).map(|texture| (texture, 0))
                };
                let source = layout.tiles.get(self.quick.selected).map(|tile| Self::quick_tile_rect(&layout, tile, scroll_y));
                let target = if viewer_ready {
                    self.current_image_rect_at(pane)
                } else {
                    selected_path.as_deref().map(|path| self.predicted_image_rect(pane, path))
                };
                let selected_column = layout.tiles.get(self.quick.selected).map_or(0, |tile| tile.column);
                let mut children: Vec<AnyElement> = Vec::with_capacity(self.quick.all.len() + 1);
                for (index, path) in self.quick.all.iter().enumerate() {
                    let Some(tile) = layout.tiles.get(index) else {
                        continue;
                    };
                    if index == self.quick.selected {
                        continue;
                    }
                    let side = tile.column as isize - selected_column as isize;
                    let offset = side.signum() as f32 * progress * 170.0 * scale;
                    let element = self.quick_tile(
                        QuickTileArgs {
                            index,
                            path,
                            tile_width: layout.metrics.tile_width,
                            image_height: tile.image_height,
                            radius: RADIUS_SMALL * scale,
                            p,
                            dpr,
                            interactive: false,
                            localizer: &localizer,
                        },
                        cx,
                    );
                    children.push(
                        div()
                            .absolute()
                            .left(px(tile.content_x * scale + offset))
                            .top(px(tile.content_y * scale + scroll_y))
                            .opacity(fade)
                            .child(element)
                            .into_any_element(),
                    );
                }
                if let (Some(source), Some(target)) = (source, target) {
                    children.push(Self::quick_flying_card(source.lerp(target, progress), texture, RADIUS_SMALL * scale * fade, 1.0, p));
                }
                div().size_full().relative().overflow_hidden().bg(color(p.background)).occlude().children(children)
            }
            QuickPhase::Closed => div().size_full(),
        }
    }
}
