//! Colour themes. Paper-like light theme by default, dark theme as the alternative.

use embedded_graphics::pixelcolor::Rgb565;

const fn rgb(hex: u32) -> Rgb565 {
    Rgb565::new(((hex >> 16) & 0xff) as u8 >> 3, ((hex >> 8) & 0xff) as u8 >> 2, (hex & 0xff) as u8 >> 3)
}

/// Every colour a screen may use. Screens never hard-code colours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theme {
    /// Background.
    pub paper: Rgb565,
    /// Main text and icons.
    pub ink: Rgb565,
    /// Secondary text (dates, descriptions, digits).
    pub muted: Rgb565,
    /// Hairlines: grid and separators.
    pub hair: Rgb565,
    /// Selected cell background.
    pub sel: Rgb565,
    /// Text and icons on the selected cell.
    pub sel_ink: Rgb565,
    /// The one accent colour (logo ray, warnings).
    pub accent: Rgb565,
    /// Code: strings and numbers (keywords use `accent`, comments `muted`).
    pub code_str: Rgb565,
    /// Code: built-in functions and the names `def` and `class` define.
    pub code_name: Rgb565,
}

pub const LIGHT: Theme = Theme {
    paper: rgb(0xF4F2EC),
    ink: rgb(0x141414),
    muted: rgb(0x8A867E),
    hair: rgb(0xD2CEC4),
    sel: rgb(0x141414),
    sel_ink: rgb(0xF4F2EC),
    accent: rgb(0xE8483C),
    code_str: rgb(0x3E7A4E),
    code_name: rgb(0x2F5A8C),
};

pub const DARK: Theme = Theme {
    paper: rgb(0x111111),
    ink: rgb(0xECEAE4),
    muted: rgb(0x7A7670),
    hair: rgb(0x2E2D2A),
    sel: rgb(0xECEAE4),
    sel_ink: rgb(0x111111),
    accent: rgb(0xFF5A4E),
    code_str: rgb(0x8DBE96),
    code_name: rgb(0x8EB2DC),
};

impl Default for Theme {
    fn default() -> Self {
        LIGHT
    }
}
