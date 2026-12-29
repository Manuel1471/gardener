use gpui::{Hsla, rgb};

pub const BG_BASE: u32 = 0x0e1116;
pub const BG_SIDEBAR: u32 = 0x131720;
pub const BG_CARD: u32 = 0x171c26;
pub const BG_ELEVATED: u32 = 0x1e2432;
pub const BG_HOVER: u32 = 0x242c3c;
pub const BG_INPUT: u32 = 0x11151d;

pub const BORDER_SUBTLE: u32 = 0x232a38;
pub const BORDER_STRONG: u32 = 0x343e52;

pub const TEXT_PRIMARY: u32 = 0xe8edf5;
pub const TEXT_SECONDARY: u32 = 0x9aa5b8;
pub const TEXT_MUTED: u32 = 0x677287;

pub const ACCENT_EMERALD: u32 = 0x10b981;
pub const ACCENT_EMERALD_DARK: u32 = 0x0b3a2c;
pub const ACCENT_BLUE: u32 = 0x3b82f6;
pub const ACCENT_BLUE_DARK: u32 = 0x132644;
pub const ACCENT_RED: u32 = 0xef4444;
pub const ACCENT_RED_DARK: u32 = 0x3b181d;
pub const ACCENT_AMBER: u32 = 0xf59e0b;
pub const ACCENT_AMBER_DARK: u32 = 0x3a2b10;

pub fn color(hex: u32) -> Hsla {
    rgb(hex).into()
}

pub fn color_alpha(hex: u32, alpha: f32) -> Hsla {
    let mut c: Hsla = rgb(hex).into();
    c.a = alpha;
    c
}
