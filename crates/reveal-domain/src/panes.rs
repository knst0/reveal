use std::sync::Arc;

use super::compare::{self, Align, Layout, PaneView, Rect};
use super::decode::DecoderSet;
use super::playback::PlaybackState;
use super::viewer::Viewer;

#[derive(Debug, Clone, Copy)]
pub struct CompareState {
    pub layout: Option<Layout>,
    pub vertical: bool,
    pub split: f32,
    pub dragging_split: bool,
}

impl CompareState {
    fn new(layout: Layout) -> Self {
        Self { layout: Some(layout), vertical: false, split: 0.5, dragging_split: false }
    }
}

pub const MAX_PANES: usize = 2;

pub struct Panes {
    main: Viewer,
    second: Option<Viewer>,
    compare: Option<CompareState>,
    active: usize,
    area: (f32, f32),
    decoders: Arc<DecoderSet>,
}

fn pane_view(viewer: &Viewer) -> PaneView {
    PaneView { transform: viewer.transform(), intrinsic: viewer.intrinsic(), source: viewer.source_size() }
}

impl Panes {
    pub fn new(main: Viewer, decoders: Arc<DecoderSet>) -> Self {
        Self { main, second: None, compare: None, active: 0, area: (0.0, 0.0), decoders }
    }

    pub fn decoders(&self) -> Arc<DecoderSet> {
        Arc::clone(&self.decoders)
    }

    pub fn main(&self) -> &Viewer {
        &self.main
    }

    pub fn viewer(&self, pane: usize) -> &Viewer {
        match pane {
            0 => &self.main,
            1 => self.second.as_ref().unwrap_or(&self.main),
            _ => &self.main,
        }
    }

    pub fn viewer_mut(&mut self, pane: usize) -> &mut Viewer {
        match pane {
            0 => &mut self.main,
            1 => match self.second.as_mut() {
                Some(viewer) => viewer,
                None => &mut self.main,
            },
            _ => &mut self.main,
        }
    }

    pub fn set_area(&mut self, width: f32, height: f32) {
        self.area = (width, height);
    }

    pub fn area(&self) -> (f32, f32) {
        self.area
    }

    pub fn existing_count(&self) -> usize {
        if self.second.is_some() { 2 } else { 1 }
    }

    pub fn visible_count(&self) -> usize {
        if self.is_comparing() { 2 } else { 1 }
    }

    pub fn is_comparing(&self) -> bool {
        self.layout().is_some()
    }

    pub fn has_second(&self) -> bool {
        self.second.is_some()
    }

    pub fn layout(&self) -> Option<Layout> {
        self.compare.and_then(|c| c.layout)
    }

    pub fn active_index(&self) -> usize {
        if self.visible_count() == MAX_PANES { self.active } else { 0 }
    }

    pub fn set_active(&mut self, pane: usize) -> bool {
        if pane >= self.visible_count() || pane == self.active_index() {
            return false;
        }
        self.active = pane;
        true
    }

    pub fn active(&self) -> &Viewer {
        self.viewer(self.active_index())
    }

    pub fn active_mut(&mut self) -> &mut Viewer {
        let index = self.active_index();
        self.viewer_mut(index)
    }

    pub fn targets(&self, only: Option<usize>) -> Vec<usize> {
        if let Some(pane) = only.filter(|pane| *pane < self.visible_count()) {
            return vec![pane];
        }
        (0..self.visible_count()).collect()
    }

    pub fn install_second(&mut self, viewer: Viewer, layout: Layout) {
        self.second = Some(viewer);
        self.compare = Some(CompareState::new(layout));
        self.active = 0;
    }

    pub fn compare(&self) -> Option<&CompareState> {
        self.compare.as_ref()
    }

    pub fn toggle_compare(&mut self, layout: Layout) {
        match self.compare.as_mut() {
            Some(compare) if compare.layout == Some(layout) => {
                compare.layout = None;
                compare.dragging_split = false;
                self.active = 0;
                if let Some(second) = self.second.as_mut() {
                    second.set_playback(PlaybackState::Paused);
                }
            }
            Some(compare) => {
                compare.layout = Some(layout);
                compare.dragging_split = false;
                self.active = 0;
            }
            None => {
                self.compare = Some(CompareState::new(layout));
                self.active = 0;
            }
        }
    }

    pub fn flip(&mut self) {
        if let Some(compare) = self.compare.as_mut() {
            compare.vertical = !compare.vertical;
        }
    }

    pub fn pane_rects(&self) -> [Rect; 2] {
        match self.compare.and_then(|compare| compare.layout.map(|layout| (layout, compare.vertical))) {
            Some((layout, vertical)) => compare::pane_rects(layout, vertical, self.area),
            None => {
                let rect = Rect { x: 0.0, y: 0.0, w: self.area.0.max(1.0), h: self.area.1.max(1.0) };
                [rect; 2]
            }
        }
    }

    pub fn pane_at(&self, point: (f32, f32)) -> usize {
        match self.compare.and_then(|compare| compare.layout.map(|layout| (layout, compare.vertical, compare.split))) {
            Some((layout, vertical, split)) => compare::pane_at(layout, vertical, split, self.area, point),
            None => 0,
        }
    }

    pub fn pane_local(&self, pane: usize, point: (f32, f32)) -> (f32, f32) {
        if !self.is_comparing() {
            return point;
        }
        self.pane_rects().get(pane).map_or(point, |rect| rect.local(point))
    }

    pub fn in_image_area(&self, point: (f32, f32)) -> bool {
        point.0 >= 0.0 && point.1 >= 0.0 && point.0 < self.area.0 && point.1 < self.area.1
    }

    pub fn hover_pane(&mut self, point: (f32, f32)) -> bool {
        if !self.is_comparing() || !self.in_image_area(point) {
            return false;
        }
        self.set_active(self.pane_at(point))
    }

    pub fn near_split(&self, point: (f32, f32)) -> bool {
        match self.compare.filter(|compare| compare.layout == Some(Layout::Slider)) {
            Some(compare) => compare::near_split(point, compare.split, compare.vertical, self.area),
            None => false,
        }
    }

    pub fn move_split(&mut self, point: (f32, f32)) {
        let vertical = self.compare.is_some_and(|c| c.vertical);
        if let Some(compare) = self.compare.as_mut()
            && compare.layout.is_some()
        {
            compare.split = compare::split_at(point, vertical, self.area);
        }
    }

    pub fn recentre_split(&mut self) {
        if let Some(compare) = self.compare.as_mut() {
            compare.split = 0.5;
        }
    }

    pub fn begin_split_drag(&mut self) {
        if let Some(compare) = self.compare.as_mut() {
            compare.dragging_split = true;
        }
    }

    pub fn end_split_drag(&mut self) -> bool {
        self.compare.as_mut().is_some_and(|compare| std::mem::take(&mut compare.dragging_split))
    }

    pub fn align_active_to_other(&mut self, align: Align) {
        if self.compare.is_none() {
            return;
        }
        let active = self.active_index();
        if active == 0 {
            let reference = pane_view(&self.main);
            if let Some(second) = self.second.as_mut()
                && let Some(transform) = compare::aligned(reference, pane_view(second), align)
            {
                second.set_transform(transform);
            }
        } else if let Some(second) = self.second.as_ref() {
            let reference = pane_view(second);
            if let Some(transform) = compare::aligned(reference, pane_view(&self.main), align) {
                self.main.set_transform(transform);
            }
        }
    }
}
