use std::sync::Arc;

use gpui::{RenderImage, Window};
use image::{Delay, Frame, RgbaImage};

use reveal_domain::decode::DecodeOutput;
use reveal_domain::image_ops::{Display, oriented_bgra_frames};

pub fn texture_for_display(display: &Arc<Display>) -> Option<Arc<RenderImage>> {
    texture_from_display(Display {
        bgra: display.bgra.clone(),
        width: display.width,
        height: display.height,
        source: display.source,
        resample: display.resample,
    })
}

pub fn texture_from_display(display: Display) -> Option<Arc<RenderImage>> {
    if display.width == 0 || display.height == 0 {
        return None;
    }
    let image = RgbaImage::from_raw(display.width, display.height, display.bgra)?;
    Some(Arc::new(RenderImage::new(vec![Frame::new(image)])))
}

pub fn texture_for_animation(output: &Arc<DecodeOutput>) -> Option<Arc<RenderImage>> {
    let frames = oriented_bgra_frames(&output.decoded, output.orientation);
    let mut render_frames = Vec::with_capacity(frames.len());
    for (bgra, width, height, delay) in frames {
        if width == 0 || height == 0 {
            continue;
        }
        let image = RgbaImage::from_raw(width, height, bgra)?;
        render_frames.push(Frame::from_parts(image, 0, 0, Delay::from_saturating_duration(delay)));
    }
    if render_frames.is_empty() {
        return None;
    }
    Some(Arc::new(RenderImage::new(render_frames)))
}

pub struct PaintedSlot {
    pub tag: PaintedTag,
    pub texture: Arc<RenderImage>,
}

pub enum PaintedTag {
    Display(Arc<Display>),
    Animation(Arc<DecodeOutput>),
}

#[derive(Default)]
pub struct PaintedTextures {
    slots: [Option<PaintedSlot>; 2],
}

impl PaintedTextures {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn paint_display(
        &mut self,
        pane: usize,
        display: &Arc<Display>,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> Option<Arc<RenderImage>> {
        let slot = self.slots.get_mut(pane)?;
        if let Some(existing) = slot
            && matches!(&existing.tag, PaintedTag::Display(tag) if Arc::ptr_eq(tag, display))
        {
            return Some(existing.texture.clone());
        }
        let texture = texture_for_display(display)?;
        replace_slot(slot, PaintedTag::Display(display.clone()), texture.clone(), window, cx);
        Some(texture)
    }

    pub fn paint_animation(
        &mut self,
        pane: usize,
        output: &Arc<DecodeOutput>,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> Option<Arc<RenderImage>> {
        let slot = self.slots.get_mut(pane)?;
        if let Some(existing) = slot
            && matches!(&existing.tag, PaintedTag::Animation(tag) if Arc::ptr_eq(tag, output))
        {
            return Some(existing.texture.clone());
        }
        let texture = texture_for_animation(output)?;
        replace_slot(slot, PaintedTag::Animation(output.clone()), texture.clone(), window, cx);
        Some(texture)
    }

    pub fn drop_pane(&mut self, pane: usize, window: &mut Window, cx: &mut gpui::App) {
        if let Some(slot) = self.slots.get_mut(pane)
            && let Some(old) = slot.take()
        {
            cx.drop_image(old.texture, Some(window));
        }
    }

    pub fn drop_all(&mut self, window: &mut Window, cx: &mut gpui::App) {
        for pane in 0..self.slots.len() {
            self.drop_pane(pane, window, cx);
        }
    }
}

fn replace_slot(slot: &mut Option<PaintedSlot>, tag: PaintedTag, texture: Arc<RenderImage>, window: &mut Window, cx: &mut gpui::App) {
    if let Some(old) = slot.take() {
        cx.drop_image(old.texture, Some(window));
    }
    *slot = Some(PaintedSlot { tag, texture });
}
