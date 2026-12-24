use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Theme {
    Light,
    Dark,
}

impl Theme {
    pub fn from_dark(dark: bool) -> Self {
        if dark { Self::Dark } else { Self::Light }
    }

    pub fn is_dark(self) -> bool {
        self == Self::Dark
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    pub background: u32,
    pub bar: u32,
    pub surface: u32,
    pub elevated: u32,
    pub border: u32,
    pub border_variant: u32,
    pub text: u32,
    pub text_muted: u32,
    pub text_accent: u32,
    pub element_hover: u32,
    pub element_active: u32,
    pub danger: u32,
    pub close_hover: u32,
}

pub const DARK: Palette = Palette {
    background: 0x1a1a1a,
    bar: 0x222222,
    surface: 0x222222,
    elevated: 0x2a2a2a,
    border: 0x3a3a3a,
    border_variant: 0x303030,
    text: 0xcccccc,
    text_muted: 0x888888,
    text_accent: 0xe6e6e6,
    element_hover: 0x323232,
    element_active: 0x3c3c3c,
    danger: 0xcc7a72,
    close_hover: 0xc42b1c,
};

pub const LIGHT: Palette = Palette {
    background: 0xfafafa,
    bar: 0xf0f0ee,
    surface: 0xf0f0ee,
    elevated: 0xffffff,
    border: 0xd8d8d5,
    border_variant: 0xe4e4e1,
    text: 0x383a41,
    text_muted: 0x7f8188,
    text_accent: 0x5c79e2,
    element_hover: 0xe8e8e6,
    element_active: 0xdfdfdc,
    danger: 0xd36151,
    close_hover: 0xc42b1c,
};

pub const BASE_REM: f32 = 16.0;
pub const TOOLBAR_HEIGHT: f32 = 48.0;
pub const STATUS_BAR_HEIGHT: f32 = 40.0;
pub const BUTTON_SIZE: f32 = 28.0;
pub const CAPTION_BUTTON_WIDTH: f32 = 48.0;
pub const CHIP_HEIGHT: f32 = 28.0;
pub const MENU_ITEM_HEIGHT: f32 = 32.0;
pub const MENU_MIN_WIDTH: f32 = 248.0;
pub const TOAST_WIDTH: f32 = 360.0;
pub const RADIUS_SMALL: f32 = 4.0;
pub const RADIUS_MEDIUM: f32 = 6.0;
pub const RADIUS_LARGE: f32 = 8.0;
pub const SPACE_1: f32 = 6.0;
pub const SPACE_2: f32 = 10.0;
pub const SPACE_3: f32 = 14.0;
pub const SPACE_4: f32 = 18.0;
pub const TOOLBAR_PADDING: f32 = 12.0;
pub const STATUS_PADDING: f32 = 14.0;
pub const PANEL_PADDING: f32 = 14.0;

fn hex(value: &Value) -> Option<u32> {
    let digits = value.as_str()?.trim().trim_start_matches('#');
    if digits.len() != 6 {
        return None;
    }
    u32::from_str_radix(digits, 16).ok()
}

macro_rules! overlay {
    ($base:expr, $table:expr, $($field:ident),* $(,)?) => {
        Palette { $($field: $table.get(stringify!($field)).and_then(hex).unwrap_or($base.$field)),* }
    };
}

pub fn parse_palettes(text: &str) -> Option<(Palette, Palette)> {
    let value: Value = serde_json::from_str(text).ok()?;
    let side = |name: &str, base: Palette| {
        let table = value.get(name)?;
        Some(overlay!(
            base,
            table,
            background,
            bar,
            surface,
            elevated,
            border,
            border_variant,
            text,
            text_muted,
            text_accent,
            element_hover,
            element_active,
            danger,
            close_hover,
        ))
    };
    Some((side("dark", DARK)?, side("light", LIGHT)?))
}

pub fn resolve(theme: Theme, external: Option<&(Palette, Palette)>) -> Palette {
    match (external, theme) {
        (Some((dark, _)), Theme::Dark) => *dark,
        (Some((_, light)), Theme::Light) => *light,
        (None, Theme::Dark) => DARK,
        (None, Theme::Light) => LIGHT,
    }
}
