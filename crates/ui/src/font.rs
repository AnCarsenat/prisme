//! Pr1sme's two text sizes, and every size derived from them. Screens use these instead of
//! numbers, so the whole UI follows one choice.
//!
//! - [`BODY`]: content — entries, answers, lists, text.
//! - [`LABEL`]: chrome — soft keys, top bar, captions, hints.

use embedded_graphics::mono_font::{ascii, MonoFont};

pub const BODY: &MonoFont<'static> = &ascii::FONT_6X9;
pub const LABEL: &MonoFont<'static> = &ascii::FONT_5X7;

/// Width and height of a [`BODY`] character.
pub const CW: i32 = BODY.character_size.width as i32;
pub const CH: i32 = BODY.character_size.height as i32;
/// Width and height of a [`LABEL`] character.
pub const LW: i32 = LABEL.character_size.width as i32;
pub const LH: i32 = LABEL.character_size.height as i32;
/// Line pitch of [`BODY`] text (lists, consoles, history).
pub const ROW: i32 = CH + 2;
/// Line pitch of [`LABEL`] text.
pub const LROW: i32 = LH + 2;
