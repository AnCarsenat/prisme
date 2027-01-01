//! The on-screen keypad: every G2 key, placed as on the calculator (the G2's rows, HP's key
//! order), with its label, its Shift legend where Pr1sme gives the key one, and its Alpha
//! letter. An original, plain drawing: the page lays the keys on a grid from this table.

use prisme_hal::Key;

/// Grid columns: 30 holds both the 6-key rows (5 columns a key) and the 5-key rows (6).
pub const COLUMNS: u8 = 30;

/// One key on the keypad.
#[derive(Clone, Copy, Debug)]
pub struct Cap {
    pub key: Key,
    pub label: &'static str,
    /// What Shift, this key does, when Pr1sme gives it a meaning ("" otherwise).
    pub shift: &'static str,
    /// Grid row (1-based), first column (1-based) and width in columns.
    pub row: u8,
    pub col: u8,
    pub span: u8,
    /// How it is drawn: `nav` (the top block), `fn`, `num` (digits and operators), `mod`
    /// (Shift, Alpha, On), `enter`.
    pub kind: &'static str,
}

const fn cap(
    key: Key,
    label: &'static str,
    shift: &'static str,
    row: u8,
    col: u8,
    span: u8,
    kind: &'static str,
) -> Cap {
    Cap { key, label, shift, row, col, span, kind }
}

/// The keypad, top to bottom.
pub const KEYPAD: [Cap; 51] = [
    // The top block: app keys either side of the arrows.
    cap(Key::Apps, "Apps", "", 1, 1, 6, "nav"),
    cap(Key::Symb, "Symb", "", 1, 7, 6, "nav"),
    cap(Key::Up, "▲", "", 1, 13, 6, "nav"),
    cap(Key::Help, "Help", "cut", 1, 19, 6, "nav"),
    cap(Key::Esc, "Esc", "clear", 1, 25, 6, "nav"),
    cap(Key::Home, "Home", "settings", 2, 1, 6, "nav"),
    cap(Key::Plot, "Plot", "", 2, 7, 6, "nav"),
    cap(Key::Left, "◀", "", 2, 13, 3, "nav"),
    cap(Key::Right, "▶", "", 2, 16, 3, "nav"),
    cap(Key::View, "View", "copy", 2, 19, 6, "nav"),
    cap(Key::Cas, "CAS", "", 2, 25, 6, "nav"),
    cap(Key::Num, "Num", "", 3, 1, 6, "nav"),
    cap(Key::Down, "▼", "", 3, 13, 6, "nav"),
    cap(Key::Menu, "Menu", "paste", 3, 25, 6, "nav"),
    // Six keys a row.
    cap(Key::Vars, "Vars", "", 4, 1, 5, "fn"),
    cap(Key::Toolbox, "Toolbox", "", 4, 6, 5, "fn"),
    cap(Key::Template, "Templ", "", 4, 11, 5, "fn"),
    cap(Key::Xttn, "x t θ n", "", 4, 16, 5, "fn"),
    cap(Key::AbC, "a b/c", "", 4, 21, 5, "fn"),
    cap(Key::Backspace, "⌫", "clear", 4, 26, 5, "fn"),
    cap(Key::Pow, "xʸ", "", 5, 1, 5, "fn"),
    cap(Key::Sin, "SIN", "asin", 5, 6, 5, "fn"),
    cap(Key::Cos, "COS", "acos", 5, 11, 5, "fn"),
    cap(Key::Tan, "TAN", "atan", 5, 16, 5, "fn"),
    cap(Key::Ln, "LN", "eˣ", 5, 21, 5, "fn"),
    cap(Key::Log, "LOG", "10ˣ", 5, 26, 5, "fn"),
    cap(Key::Square, "x²", "√", 6, 1, 5, "fn"),
    cap(Key::Neg, "+/−", "|x|", 6, 6, 5, "fn"),
    cap(Key::Paren, "( )", "[ ]", 6, 11, 5, "fn"),
    cap(Key::Comma, ",", "", 6, 16, 5, "fn"),
    cap(Key::Enter, "Enter", "", 6, 21, 10, "enter"),
    // Five keys a row.
    cap(Key::Eex, "EEX", "", 7, 1, 6, "fn"),
    cap(Key::D7, "7", "", 7, 7, 6, "num"),
    cap(Key::D8, "8", "", 7, 13, 6, "num"),
    cap(Key::D9, "9", "", 7, 19, 6, "num"),
    cap(Key::Divide, "÷", "", 7, 25, 6, "num"),
    cap(Key::Alpha, "Alpha", "", 8, 1, 6, "mod"),
    cap(Key::D4, "4", "<", 8, 7, 6, "num"),
    cap(Key::D5, "5", ">", 8, 13, 6, "num"),
    cap(Key::D6, "6", "", 8, 19, 6, "num"),
    cap(Key::Multiply, "×", "e", 8, 25, 6, "num"),
    cap(Key::Shift, "Shift", "", 9, 1, 6, "mod"),
    cap(Key::D1, "1", "", 9, 7, 6, "num"),
    cap(Key::D2, "2", "", 9, 13, 6, "num"),
    cap(Key::D3, "3", "π", 9, 19, 6, "num"),
    cap(Key::Minus, "−", "", 9, 25, 6, "num"),
    cap(Key::On, "On", "off", 10, 1, 6, "mod"),
    cap(Key::D0, "0", "", 10, 7, 6, "num"),
    cap(Key::Dot, ".", "=", 10, 13, 6, "num"),
    cap(Key::Space, "␣", "", 10, 19, 6, "num"),
    cap(Key::Plus, "+", "", 10, 25, 6, "num"),
];

/// The keypad for the page, one key a line, tab-separated: code, label, Shift legend, Alpha
/// letter, row, column, span, kind.
pub fn layout() -> String {
    let mut out = String::new();
    for c in KEYPAD {
        let alpha = match c.key.alpha() {
            Some(' ') | None => String::new(),
            Some(a) => a.to_string(),
        };
        out.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            c.key.code(),
            c.label,
            c.shift,
            alpha,
            c.row,
            c.col,
            c.span,
            c.kind
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_once_in_hp_order() {
        let codes: Vec<u8> = KEYPAD.iter().map(|c| c.key.code()).collect();
        assert_eq!(codes, (0..51).collect::<Vec<u8>>(), "HP's numbering is row by row from the top left");
    }

    #[test]
    fn keys_do_not_overlap_and_fit() {
        let mut cells = std::collections::HashSet::new();
        for c in KEYPAD {
            assert!(c.span > 0 && c.col >= 1 && c.col + c.span - 1 <= COLUMNS, "{:?}", c.key);
            for x in c.col..c.col + c.span {
                assert!(cells.insert((c.row, x)), "{:?} overlaps", c.key);
            }
        }
        // Rows 4 to 10 are full.
        for row in 4..=10 {
            assert_eq!(cells.iter().filter(|(r, _)| *r == row).count(), COLUMNS as usize, "row {row}");
        }
    }

    #[test]
    fn layout_lines() {
        let text = layout();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 51);
        assert_eq!(lines[21], "21\tSIN\tasin\tG\t5\t6\t5\tfn");
        assert!(lines.iter().all(|l| l.split('\t').count() == 8));
        assert!(lines[49].starts_with("49\t␣\t\t\t"), "no Alpha letter shown for a space");
    }
}
