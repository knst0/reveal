use gpui::{Hsla, Styled, Svg, svg};

use reveal_ui::rem;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    ArrowLeft,
    ArrowRight,
    Settings,
    Minus,
    Plus,
    CaptionMinimize,
    CaptionMaximize,
    CaptionRestore,
    CaptionClose,
    Bento,
    Magnifier,
    Pipette,
}

impl Icon {
    fn data(self) -> &'static [u8] {
        match self {
            Icon::ArrowLeft => include_bytes!("../../../assets/icons/arrow-left.svg"),
            Icon::ArrowRight => include_bytes!("../../../assets/icons/arrow-right.svg"),
            Icon::Settings => include_bytes!("../../../assets/icons/settings.svg"),
            Icon::Minus => include_bytes!("../../../assets/icons/minus.svg"),
            Icon::Plus => include_bytes!("../../../assets/icons/plus.svg"),
            Icon::CaptionMinimize => include_bytes!("../../../assets/icons/caption-minimize.svg"),
            Icon::CaptionMaximize => include_bytes!("../../../assets/icons/caption-maximize.svg"),
            Icon::CaptionRestore => include_bytes!("../../../assets/icons/caption-restore.svg"),
            Icon::CaptionClose => include_bytes!("../../../assets/icons/caption-close.svg"),
            Icon::Bento => include_bytes!("../../../assets/icons/bento.svg"),
            Icon::Magnifier => include_bytes!("../../../assets/icons/magnifier.svg"),
            Icon::Pipette => include_bytes!("../../../assets/icons/pipette.svg"),
        }
    }
}

pub const ICON_SIZE: f32 = 18.0;
pub const CAPTION_ICON_SIZE: f32 = 10.0;

pub fn icon(kind: Icon, tint: Hsla) -> Svg {
    sized_icon(kind, tint, ICON_SIZE)
}

pub fn sized_icon(kind: Icon, tint: Hsla, size: f32) -> Svg {
    svg().size(rem(size)).flex_none().text_color(tint).data(kind.data())
}

#[cfg(target_os = "macos")]
pub fn install_app_icon() {
    use objc2::{AnyThread, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::NSData;

    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let data = NSData::with_bytes(include_bytes!("../../../assets/icons/app/reveal.png"));
    let Some(image) = NSImage::initWithData(NSImage::alloc(), &data) else {
        return;
    };
    let app = NSApplication::sharedApplication(mtm);
    #[expect(unsafe_code, reason = "AppKit requires the Dock icon to be set on the main thread")]
    // SAFETY: MainThreadMarker proves this runs on the main thread.
    unsafe {
        app.setApplicationIconImage(Some(&image));
    }
}
