use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UiScale {
    Compact,
    #[default]
    Normal,
    Large,
    Larger,
}

pub const UI_SCALES: &[UiScale] = &[UiScale::Compact, UiScale::Normal, UiScale::Large, UiScale::Larger];

impl UiScale {
    pub fn factor(self) -> f32 {
        match self {
            Self::Compact => 0.875,
            Self::Normal => 1.0,
            Self::Large => 1.25,
            Self::Larger => 1.5,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Compact => "88%",
            Self::Normal => "100%",
            Self::Large => "125%",
            Self::Larger => "150%",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Toolbar {
    #[default]
    Auto,
    Show,
    Hide,
}

pub const TOOLBARS: &[Toolbar] = &[Toolbar::Auto, Toolbar::Show, Toolbar::Hide];

impl Toolbar {
    pub fn visible(self, tiling_session: bool) -> bool {
        match self {
            Self::Auto => !tiling_session,
            Self::Show => true,
            Self::Hide => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemePreference {
    System,
    Light,
    Dark,
}

pub const THEMES: &[ThemePreference] = &[ThemePreference::System, ThemePreference::Light, ThemePreference::Dark];

impl ThemePreference {
    pub fn is_dark(self, system_dark: bool) -> bool {
        match self {
            Self::System => system_dark,
            Self::Light => false,
            Self::Dark => true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FitMode {
    Fit,
    FitBest,
    Original,
    Free,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewTransform {
    pub zoom: f32,
    pub offset: (f32, f32),
    pub fit: FitMode,
}

impl Default for ViewTransform {
    fn default() -> Self {
        Self { zoom: 1.0, offset: (0.0, 0.0), fit: FitMode::Fit }
    }
}

impl ViewTransform {
    pub fn fit_zoom(image: (f32, f32), viewport: (f32, f32), mode: FitMode) -> f32 {
        Self::fit_zoom_with(image, viewport, mode, 1.0)
    }

    pub fn fit_zoom_with(image: (f32, f32), viewport: (f32, f32), mode: FitMode, original_zoom: f32) -> f32 {
        if image.0 <= 0.0 || image.1 <= 0.0 {
            return 1.0;
        }
        let scale = (viewport.0 / image.0).min(viewport.1 / image.1);
        match mode {
            FitMode::Original => original_zoom,
            FitMode::Fit => scale,
            FitMode::FitBest => scale.min(1.0),
            FitMode::Free => scale,
        }
    }

    pub fn apply_fit_with(&mut self, image: (f32, f32), viewport: (f32, f32), original_zoom: f32) {
        if self.fit == FitMode::Free {
            return;
        }
        self.zoom = Self::fit_zoom_with(image, viewport, self.fit, original_zoom);
        self.offset = (0.0, 0.0);
    }

    pub fn set_fit_with(&mut self, fit: FitMode, image: (f32, f32), viewport: (f32, f32), original_zoom: f32) {
        self.fit = fit;
        self.apply_fit_with(image, viewport, original_zoom);
    }

    pub fn displayed_size(&self, image: (f32, f32)) -> (f32, f32) {
        (image.0 * self.zoom, image.1 * self.zoom)
    }

    pub fn image_bounds(&self, image: (f32, f32), viewport: (f32, f32)) -> (f32, f32, f32, f32) {
        let (w, h) = self.displayed_size(image);
        let x = (viewport.0 - w) / 2.0 + self.offset.0;
        let y = (viewport.1 - h) / 2.0 + self.offset.1;
        (x, y, w, h)
    }

    pub fn image_contains(&self, image: (f32, f32), viewport: (f32, f32), point: (f32, f32)) -> bool {
        if image.0 <= 0.0 || image.1 <= 0.0 {
            return false;
        }
        let (x, y, w, h) = self.image_bounds(image, viewport);
        point.0 >= x && point.0 <= x + w && point.1 >= y && point.1 <= y + h
    }

    pub fn normalized_point(&self, image: (f32, f32), viewport: (f32, f32), point: (f32, f32)) -> Option<(f32, f32)> {
        if image.0 <= 0.0 || image.1 <= 0.0 {
            return None;
        }
        let (x, y, w, h) = self.image_bounds(image, viewport);
        if w <= 0.0 || h <= 0.0 {
            return None;
        }
        let nx = (point.0 - x) / w;
        let ny = (point.1 - y) / h;
        ((0.0..=1.0).contains(&nx) && (0.0..=1.0).contains(&ny)).then_some((nx, ny))
    }

    pub fn visible_source_rect(&self, image: (f32, f32), viewport: (f32, f32)) -> Option<(u32, u32, u32, u32)> {
        if image.0 <= 0.0 || image.1 <= 0.0 || self.zoom <= 0.0 {
            return None;
        }
        let (x, y, w, h) = self.image_bounds(image, viewport);
        let left = ((-x).max(0.0) / self.zoom).floor().min(image.0);
        let top = ((-y).max(0.0) / self.zoom).floor().min(image.1);
        let right = (((viewport.0 - x).min(w)) / self.zoom).ceil().clamp(0.0, image.0);
        let bottom = (((viewport.1 - y).min(h)) / self.zoom).ceil().clamp(0.0, image.1);
        if right <= left || bottom <= top {
            return None;
        }
        Some((left as u32, top as u32, (right - left) as u32, (bottom - top) as u32))
    }

    pub fn clamp_offset(&mut self, image: (f32, f32), viewport: (f32, f32)) {
        let (w, h) = self.displayed_size(image);
        self.offset.0 = if w <= viewport.0 { 0.0 } else { self.offset.0.clamp((viewport.0 - w) / 2.0, (w - viewport.0) / 2.0) };
        self.offset.1 = if h <= viewport.1 { 0.0 } else { self.offset.1.clamp((viewport.1 - h) / 2.0, (h - viewport.1) / 2.0) };
    }

    pub fn pan(&mut self, delta: (f32, f32)) {
        self.fit = FitMode::Free;
        self.offset.0 += delta.0;
        self.offset.1 += delta.1;
    }

    pub fn zoom_at(&mut self, factor: f32, cursor: (f32, f32), viewport: (f32, f32)) {
        let new_zoom = (self.zoom * factor).clamp(0.01, 100.0);
        let actual = new_zoom / self.zoom;
        let center = (viewport.0 / 2.0, viewport.1 / 2.0);
        let from_center = (cursor.0 - center.0 - self.offset.0, cursor.1 - center.1 - self.offset.1);
        self.offset.0 -= from_center.0 * (actual - 1.0);
        self.offset.1 -= from_center.1 * (actual - 1.0);
        self.zoom = new_zoom;
        self.fit = FitMode::Free;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resample {
    Filtered,
    Nearest,
}

impl Resample {
    pub fn from_antialias(antialias: bool) -> Self {
        if antialias { Self::Filtered } else { Self::Nearest }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RenderConfig {
    pub physical: (u32, u32),
    pub dpr: f32,
    pub resample: Resample,
}

impl Default for RenderConfig {
    fn default() -> Self {
        Self { physical: (0, 0), dpr: 1.0, resample: Resample::Nearest }
    }
}

impl RenderConfig {
    pub fn fits(&self) -> bool {
        self.physical.0 > 0 && self.physical.1 > 0
    }
}

pub struct ViewState {
    pub transform: ViewTransform,
    pub viewport: (f32, f32),
    pub scale_factor: f32,
    pub resample: Resample,
}

impl Default for ViewState {
    fn default() -> Self {
        Self { transform: ViewTransform::default(), viewport: (0.0, 0.0), scale_factor: 1.0, resample: Resample::Nearest }
    }
}

impl ViewState {
    pub fn dpr(&self) -> f32 {
        self.scale_factor.max(1.0)
    }

    pub fn physical_viewport(&self) -> (f32, f32) {
        let dpr = self.dpr();
        (self.viewport.0 * dpr, self.viewport.1 * dpr)
    }

    pub fn render_config(&self) -> RenderConfig {
        let physical = self.physical_viewport();
        RenderConfig {
            physical: (physical.0.max(1.0).round() as u32, physical.1.max(1.0).round() as u32),
            dpr: self.dpr(),
            resample: self.resample,
        }
    }

    pub fn antialias(&self) -> bool {
        self.resample == Resample::Filtered
    }

    pub fn apply_fit(&mut self, intrinsic: (f32, f32), original_zoom: f32) {
        self.transform.apply_fit_with(intrinsic, self.viewport, original_zoom);
    }

    pub fn set_fit(&mut self, fit: FitMode, intrinsic: (f32, f32), original_zoom: f32) {
        self.transform.set_fit_with(fit, intrinsic, self.viewport, original_zoom);
    }

    pub fn pan(&mut self, delta: (f32, f32)) {
        self.transform.pan(delta);
    }

    pub fn zoom_at(&mut self, factor: f32, cursor: (f32, f32)) {
        self.transform.zoom_at(factor, cursor, self.viewport);
    }

    pub fn clamp_view(&mut self, image: (f32, f32)) {
        self.transform.clamp_offset(image, self.viewport);
    }
}
