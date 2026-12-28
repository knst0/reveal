use std::collections::HashSet;
use std::sync::{Arc, Mutex, mpsc};

use gpui::{RenderImage, Window};
use image::{Delay, Frame, RgbaImage};

use reveal_domain::decode::DecodeOutput;
use reveal_domain::image_ops::{Display, oriented_bgra_frames};

const TEXTURE_CACHE_BYTES: usize = 128 * 1024 * 1024;
const TEXTURE_WORKERS: usize = 2;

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

struct PreparedTexture {
    display: Arc<Display>,
    texture: Option<Arc<RenderImage>>,
}

struct ReadyTexture {
    display: Arc<Display>,
    texture: Arc<RenderImage>,
    bytes: usize,
}

pub struct PaintedTextures {
    slots: [Option<PaintedSlot>; 2],
    ready: Vec<ReadyTexture>,
    pending: HashSet<usize>,
    jobs: Option<mpsc::Sender<Arc<Display>>>,
    results: Option<mpsc::Receiver<PreparedTexture>>,
}

impl PaintedTextures {
    pub fn new() -> Self {
        let (jobs_tx, jobs_rx) = mpsc::channel::<Arc<Display>>();
        let (results_tx, results_rx) = mpsc::channel::<PreparedTexture>();
        let jobs_rx = Arc::new(Mutex::new(jobs_rx));
        let mut spawned = false;
        for index in 0..TEXTURE_WORKERS {
            let rx = Arc::clone(&jobs_rx);
            let tx = results_tx.clone();
            if std::thread::Builder::new()
                .name(format!("reveal-texture-{index}"))
                .spawn(move || {
                    loop {
                        let Ok(display) = rx.lock().unwrap_or_else(|e| e.into_inner()).recv() else {
                            break;
                        };
                        let texture = texture_for_display(&display);
                        if tx.send(PreparedTexture { display, texture }).is_err() {
                            break;
                        }
                    }
                })
                .is_ok()
            {
                spawned = true;
            }
        }
        Self {
            slots: [None, None],
            ready: Vec::new(),
            pending: HashSet::new(),
            jobs: spawned.then_some(jobs_tx),
            results: spawned.then_some(results_rx),
        }
    }

    pub fn prewarm(&mut self, displays: &[Arc<Display>]) {
        self.drain();
        let Some(jobs) = self.jobs.as_ref() else {
            return;
        };
        for display in displays {
            if display.width == 0 || display.height == 0 {
                continue;
            }
            let key = Arc::as_ptr(display) as usize;
            if self.pending.contains(&key) || self.ready.iter().any(|entry| Arc::ptr_eq(&entry.display, display)) {
                continue;
            }
            if jobs.send(display.clone()).is_ok() {
                self.pending.insert(key);
            }
        }
    }

    fn drain(&mut self) {
        let Some(results) = self.results.as_ref() else {
            return;
        };
        while let Ok(prepared) = results.try_recv() {
            let key = Arc::as_ptr(&prepared.display) as usize;
            self.pending.remove(&key);
            let Some(texture) = prepared.texture else {
                continue;
            };
            if self.ready.iter().any(|entry| Arc::ptr_eq(&entry.display, &prepared.display)) {
                continue;
            }
            let bytes = (prepared.display.width as usize)
                .saturating_mul(prepared.display.height as usize)
                .saturating_mul(4);
            self.ready.push(ReadyTexture { display: prepared.display, texture, bytes });
        }
    }

    pub fn paint_display(
        &mut self,
        pane: usize,
        display: &Arc<Display>,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> Option<Arc<RenderImage>> {
        self.drain();
        let slot = self.slots.get(pane)?.as_ref();
        if let Some(existing) = slot
            && matches!(&existing.tag, PaintedTag::Display(tag) if Arc::ptr_eq(tag, display))
        {
            return Some(existing.texture.clone());
        }
        let texture = if let Some(index) = self.ready.iter().position(|entry| Arc::ptr_eq(&entry.display, display)) {
            let entry = self.ready.remove(index);
            let texture = entry.texture.clone();
            self.ready.push(ReadyTexture { display: entry.display, texture: texture.clone(), bytes: entry.bytes });
            texture
        } else {
            let texture = texture_for_display(display)?;
            let bytes = (display.width as usize).saturating_mul(display.height as usize).saturating_mul(4);
            self.ready.push(ReadyTexture { display: display.clone(), texture: texture.clone(), bytes });
            texture
        };
        self.evict_ready(window, cx);
        self.replace_slot(pane, PaintedTag::Display(display.clone()), texture.clone(), window, cx);
        Some(texture)
    }

    pub fn paint_animation(
        &mut self,
        pane: usize,
        output: &Arc<DecodeOutput>,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> Option<Arc<RenderImage>> {
        self.drain();
        let slot = self.slots.get(pane)?.as_ref();
        if let Some(existing) = slot
            && matches!(&existing.tag, PaintedTag::Animation(tag) if Arc::ptr_eq(tag, output))
        {
            return Some(existing.texture.clone());
        }
        let texture = texture_for_animation(output)?;
        self.replace_slot(pane, PaintedTag::Animation(output.clone()), texture.clone(), window, cx);
        Some(texture)
    }

    pub fn drop_pane(&mut self, pane: usize, window: &mut Window, cx: &mut gpui::App) {
        if let Some(old) = self.slots.get_mut(pane).and_then(Option::take)
            && !self.ready.iter().any(|entry| Arc::ptr_eq(&entry.texture, &old.texture))
        {
            cx.drop_image(old.texture, Some(window));
        }
    }

    pub fn drop_all(&mut self, window: &mut Window, cx: &mut gpui::App) {
        for pane in 0..self.slots.len() {
            self.drop_pane(pane, window, cx);
        }
    }

    fn replace_slot(
        &mut self,
        pane: usize,
        tag: PaintedTag,
        texture: Arc<RenderImage>,
        window: &mut Window,
        cx: &mut gpui::App,
    ) {
        if let Some(old) = self.slots.get_mut(pane).and_then(Option::take)
            && !self.ready.iter().any(|entry| Arc::ptr_eq(&entry.texture, &old.texture))
        {
            cx.drop_image(old.texture, Some(window));
        }
        if let Some(slot) = self.slots.get_mut(pane) {
            *slot = Some(PaintedSlot { tag, texture });
        }
    }

    fn evict_ready(&mut self, window: &mut Window, cx: &mut gpui::App) {
        loop {
            let total: usize = self.ready.iter().map(|entry| entry.bytes).sum();
            if total <= TEXTURE_CACHE_BYTES {
                break;
            }
            let Some(index) = self.ready.iter().position(|entry| {
                !self.slots.iter().flatten().any(|slot| Arc::ptr_eq(&slot.texture, &entry.texture))
            }) else {
                break;
            };
            let evicted = self.ready.remove(index);
            cx.drop_image(evicted.texture, Some(window));
        }
    }
}

impl Default for PaintedTextures {
    fn default() -> Self {
        Self::new()
    }
}
