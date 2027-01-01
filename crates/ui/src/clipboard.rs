//! The clipboard: cut, copy and paste between every text entry, in every app.
//!
//! Keys (the G2's own, Shift first as for every second function):
//!
//! | keys        | does  |
//! |-------------|-------|
//! | Shift+Help  | cut   |
//! | Shift+View  | copy  |
//! | Shift+Menu  | paste |
//! | Shift+← →   | select a character at a time; ↑ ↓ (Shift+↑ ↓) select to the start or end of the line, a line at a time in the Editor |
//!
//! A selection, once started by Shift and an arrow, grows with the arrows alone (Shift lasts
//! one key on the Prime) until it is used: typing or pasting replaces it, Backspace deletes it,
//! cut and copy take it, and Esc ends it, the cursor staying where the arrows put it. With
//! nothing selected, cut and copy take the whole line. On a PC keyboard (simulator, USB):
//! Ctrl+X, Ctrl+C, Ctrl+V and Shift+arrows.
//!
//! The host (the launcher) catches the three keys and calls [`crate::App::clip`] on the app on
//! screen, so the clipboard is the same in every app. It is text: what a Textbook entry copies
//! is its one-line form (`(1)/(3)` for a fraction), which a Textbook entry pastes back as the
//! fraction ([`crate::mathinput::MathInput::insert_linear`]) and a one-line entry as typed. It
//! lives in RAM in [`crate::System::clipboard`], and is emptied when exam mode starts and when
//! it ends, so nothing copied before an exam comes into it, and nothing from it goes out.
//!
//! Shift+Menu also presses the soft keys from the keyboard ([`crate::App::softkeys`]): it does
//! so when there is nothing to paste (an empty clipboard) or no text entry to paste into.

use alloc::string::String;

use prisme_hal::Key;

/// A clipboard command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clip {
    /// Shift+Help: copy the selection (or the line) and delete it.
    Cut,
    /// Shift+View: copy the selection (or the line).
    Copy,
    /// Shift+Menu: put the clipboard at the cursor, in place of the selection.
    Paste,
}

impl Clip {
    /// The command `key` gives after Shift: Help cut, View copy, Menu paste.
    pub fn after_shift(key: Key) -> Option<Clip> {
        Some(match key {
            Key::Help => Clip::Cut,
            Key::View => Clip::Copy,
            Key::Menu => Clip::Paste,
            _ => return None,
        })
    }
}

/// `s` for a one-line entry: line breaks and tabs become spaces, other control characters go,
/// and spaces at either end are trimmed when the text had several lines.
pub fn one_line(s: &str) -> String {
    let multi = s.contains('\n');
    let line: String = s
        .chars()
        .filter_map(|c| match c {
            '\n' | '\t' => Some(' '),
            '\r' => None,
            c if c.is_control() => None,
            c => Some(c),
        })
        .collect();
    if multi {
        line.trim().into()
    } else {
        line
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys() {
        assert_eq!(Clip::after_shift(Key::Help), Some(Clip::Cut));
        assert_eq!(Clip::after_shift(Key::View), Some(Clip::Copy));
        assert_eq!(Clip::after_shift(Key::Menu), Some(Clip::Paste));
        assert_eq!(Clip::after_shift(Key::Home), None);
    }

    #[test]
    fn one_line_flattens() {
        assert_eq!(one_line("1+2"), "1+2");
        assert_eq!(one_line(" x "), " x ", "one line: as it is");
        assert_eq!(one_line("a = 1\nb = 2\n"), "a = 1 b = 2");
        assert_eq!(one_line("a\r\n\tb\u{7}"), "a  b");
    }
}
