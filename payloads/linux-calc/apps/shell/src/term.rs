//! A small terminal emulator: the VT100/ANSI subset a BusyBox system uses (ash's line editing,
//! `ls`, `top`, `vi`, `less`, `dmesg`), on a grid of character cells with a scrollback.
//!
//! Bytes from the shell go in ([`Terminal::feed`]), UTF-8 decoded; the grid, the cursor and the
//! colours come out. Answers the terminal owes the program (cursor position, device
//! attributes) are queued for the caller to send back ([`Terminal::take_replies`]).
//!
//! Understood: CR LF BS HT BEL; `ESC 7 8 D E M c ( ) =` `>`; CSI `A B C D E F G H f d J K L M P @
//! X S T r s u m n c h l` with the modes `?1` (cursor keys), `?7` (wrap), `?25` (cursor),
//! `?47`/`?1047`/`?1049` (alternate screen), `4` (insert); SGR bold, underline, reverse and the
//! 16 colours (256-colour indices below 16; others fall back to the default). OSC (window
//! titles) and anything else is read and ignored, never printed. Wide and combining characters
//! take one cell.

use alloc::vec;
use alloc::vec::Vec;

use crate::scroll::Scrollback;

/// A colour as the program asked for it; the app maps it onto the theme.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Color {
    #[default]
    Default,
    /// ANSI colour 0..=7 (black, red, green, yellow, blue, magenta, cyan, white); the bright
    /// ones (8..=15) are folded onto these.
    Ansi(u8),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Attr {
    pub fg: Color,
    pub bg: Color,
    pub bold: bool,
    pub underline: bool,
    pub reverse: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub c: char,
    pub attr: Attr,
}

impl Default for Cell {
    fn default() -> Self {
        Cell { c: ' ', attr: Attr::default() }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum State {
    Ground,
    Escape,
    /// `ESC (` and the like: the next byte names a character set, ignored.
    Charset,
    /// `ESC #`: one more byte, ignored.
    Hash,
    Csi,
    /// Operating-system command (a title): up to BEL or `ESC \`.
    Osc {
        esc: bool,
    },
}

/// Most parameters kept for one control sequence.
const MAX_PARAMS: usize = 16;

pub struct Terminal {
    cols: usize,
    rows: usize,
    grid: Vec<Vec<Cell>>,
    /// Lines scrolled off the top, oldest first, without their trailing blanks.
    scrollback: Scrollback<Vec<Cell>>,
    x: usize,
    y: usize,
    /// The cursor is past the last column: the next character wraps first.
    wrap_pending: bool,
    attr: Attr,
    saved: (usize, usize, Attr),
    /// Scrolling region, inclusive rows.
    top: usize,
    bottom: usize,
    state: State,
    params: Vec<u16>,
    param: Option<u16>,
    private: bool,
    utf8: [u8; 4],
    utf8_len: usize,
    utf8_need: usize,
    app_cursor: bool,
    autowrap: bool,
    insert: bool,
    cursor_visible: bool,
    /// The main screen while the alternate one is shown (`vi`, `less`).
    alt: Option<(Vec<Vec<Cell>>, usize, usize)>,
    replies: Vec<u8>,
}

impl Terminal {
    /// A blank `cols` × `rows` terminal keeping `scrollback` lines.
    pub fn new(cols: usize, rows: usize, scrollback: usize) -> Self {
        let (cols, rows) = (cols.max(1), rows.max(1));
        Terminal {
            cols,
            rows,
            grid: vec![vec![Cell::default(); cols]; rows],
            scrollback: Scrollback::new(scrollback),
            x: 0,
            y: 0,
            wrap_pending: false,
            attr: Attr::default(),
            saved: (0, 0, Attr::default()),
            top: 0,
            bottom: rows - 1,
            state: State::Ground,
            params: Vec::new(),
            param: None,
            private: false,
            utf8: [0; 4],
            utf8_len: 0,
            utf8_need: 0,
            app_cursor: false,
            autowrap: true,
            insert: false,
            cursor_visible: true,
            alt: None,
            replies: Vec::new(),
        }
    }

    pub fn cols(&self) -> usize {
        self.cols
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    /// Cursor (column, row), 0-based.
    pub fn cursor(&self) -> (usize, usize) {
        (self.x.min(self.cols - 1), self.y)
    }

    pub fn cursor_visible(&self) -> bool {
        self.cursor_visible
    }

    /// The program asked for application cursor keys (`ESC O A` instead of `ESC [ A`).
    pub fn app_cursor(&self) -> bool {
        self.app_cursor
    }

    /// The alternate screen is shown (a full-screen program): no scrollback then.
    pub fn alt_screen(&self) -> bool {
        self.alt.is_some()
    }

    pub fn scrollback_len(&self) -> usize {
        self.scrollback.len()
    }

    /// Row `row` of the screen as seen `back` lines up in the scrollback (0: the live screen;
    /// always the live screen while the alternate one is shown). A line from the scrollback
    /// may be shorter than the screen is wide: its trailing blanks are not kept.
    pub fn row(&self, row: usize, back: usize) -> &[Cell] {
        let back = if self.alt.is_some() { 0 } else { back.min(self.scrollback.len()) };
        let i = self.scrollback.len() - back + row;
        if i < self.scrollback.len() {
            let line = &self.scrollback[i];
            &line[..line.len().min(self.cols)]
        } else {
            &self.grid[i - self.scrollback.len()]
        }
    }

    /// Row `row` of the live screen as text, trailing blanks removed (tests, logs).
    pub fn line(&self, row: usize) -> alloc::string::String {
        let s: alloc::string::String = self.grid[row].iter().map(|c| c.c).collect();
        s.trim_end().into()
    }

    /// The whole live screen as text, one line per row, trailing blank lines removed.
    pub fn text(&self) -> alloc::string::String {
        let mut lines: Vec<_> = (0..self.rows).map(|r| self.line(r)).collect();
        while lines.last().is_some_and(|l| l.is_empty()) {
            lines.pop();
        }
        lines.join("\n")
    }

    /// Bytes to send back to the program (answers to its queries).
    pub fn take_replies(&mut self) -> Vec<u8> {
        core::mem::take(&mut self.replies)
    }

    /// Blank the screen and forget the scrollback; the cursor goes home.
    pub fn clear_all(&mut self) {
        self.scrollback.clear();
        for r in 0..self.rows {
            self.blank_row(r);
        }
        (self.x, self.y, self.wrap_pending) = (0, 0, false);
    }

    /// A new size. Rows that no longer fit leave from the top (to the scrollback, on the main
    /// screen), as in other terminals; the scrollback is kept as it is (its lines are cut to the
    /// new width when shown). The scrolling region becomes the whole screen.
    pub fn resize(&mut self, cols: usize, rows: usize) {
        let (cols, rows) = (cols.max(1), rows.max(1));
        let fit = |grid: &mut Vec<Vec<Cell>>| {
            for row in grid.iter_mut() {
                row.resize(cols, Cell::default());
            }
        };
        // Rows below the cursor go first, then the top ones.
        while self.grid.len() > rows && self.y + 1 < self.grid.len() {
            self.grid.pop();
        }
        while self.grid.len() > rows {
            let line = self.grid.remove(0);
            if self.alt.is_none() {
                self.keep(line);
            }
            self.y = self.y.saturating_sub(1);
        }
        self.grid.resize(rows, vec![Cell::default(); cols]);
        fit(&mut self.grid);
        if let Some((main, x, y)) = &mut self.alt {
            main.truncate(rows);
            main.resize(rows, vec![Cell::default(); cols]);
            fit(main);
            (*x, *y) = ((*x).min(cols - 1), (*y).min(rows - 1));
        }
        (self.cols, self.rows) = (cols, rows);
        (self.top, self.bottom) = (0, rows - 1);
        self.x = self.x.min(cols - 1);
        self.y = self.y.min(rows - 1);
        self.saved.0 = self.saved.0.min(cols - 1);
        self.saved.1 = self.saved.1.min(rows - 1);
        self.wrap_pending = false;
    }

    /// Bytes the program printed.
    pub fn feed(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.byte(b);
        }
    }

    fn byte(&mut self, b: u8) {
        // A multi-byte UTF-8 character in progress (only in plain text).
        if self.utf8_need > 0 {
            if b & 0xC0 == 0x80 {
                self.utf8[self.utf8_len] = b;
                self.utf8_len += 1;
                if self.utf8_len == self.utf8_need {
                    let c = core::str::from_utf8(&self.utf8[..self.utf8_len])
                        .ok()
                        .and_then(|s| s.chars().next())
                        .unwrap_or('\u{fffd}');
                    self.utf8_need = 0;
                    self.print(c);
                }
                return;
            }
            // Broken sequence: show it as one replacement character, then go on with `b`.
            self.utf8_need = 0;
            self.print('\u{fffd}');
        }
        // C0 controls act in every state but OSC (and abort a sequence in progress, as on a VT100).
        if !matches!(self.state, State::Osc { .. }) && b < 0x20 {
            match b {
                0x1B => {
                    self.state = State::Escape;
                }
                0x18 | 0x1A => self.state = State::Ground,
                _ => self.control(b),
            }
            return;
        }
        match self.state {
            State::Ground => self.ground(b),
            State::Escape => self.escape(b),
            State::Charset | State::Hash => self.state = State::Ground,
            State::Csi => self.csi(b),
            State::Osc { esc } => match b {
                0x07 => self.state = State::Ground,
                b'\\' if esc => self.state = State::Ground,
                0x1B => self.state = State::Osc { esc: true },
                _ => self.state = State::Osc { esc: false },
            },
        }
    }

    fn ground(&mut self, b: u8) {
        match b {
            0x7F => {}
            0x20..=0x7E => self.print(b as char),
            0xC2..=0xDF => self.start_utf8(b, 2),
            0xE0..=0xEF => self.start_utf8(b, 3),
            0xF0..=0xF4 => self.start_utf8(b, 4),
            _ => self.print('\u{fffd}'),
        }
    }

    fn start_utf8(&mut self, b: u8, need: usize) {
        self.utf8[0] = b;
        self.utf8_len = 1;
        self.utf8_need = need;
    }

    fn control(&mut self, b: u8) {
        match b {
            b'\r' => {
                self.x = 0;
                self.wrap_pending = false;
            }
            b'\n' | 0x0B | 0x0C => self.linefeed(),
            0x08 => {
                if self.wrap_pending {
                    self.wrap_pending = false;
                } else {
                    self.x = self.x.saturating_sub(1);
                }
            }
            b'\t' => {
                self.wrap_pending = false;
                self.x = ((self.x / 8 + 1) * 8).min(self.cols - 1);
            }
            _ => {} // BEL, SO, SI, NUL...: nothing to show
        }
    }

    fn escape(&mut self, b: u8) {
        self.state = State::Ground;
        match b {
            b'[' => {
                self.state = State::Csi;
                self.params.clear();
                self.param = None;
                self.private = false;
            }
            b']' => self.state = State::Osc { esc: false },
            b'(' | b')' | b'*' | b'+' => self.state = State::Charset,
            b'#' => self.state = State::Hash,
            b'7' => self.saved = (self.x, self.y, self.attr),
            b'8' => {
                (self.x, self.y, self.attr) = self.saved;
                self.wrap_pending = false;
            }
            b'D' => self.linefeed(),
            b'E' => {
                self.x = 0;
                self.linefeed();
            }
            b'M' => self.reverse_index(),
            b'c' => {
                let scrollback = core::mem::replace(&mut self.scrollback, Scrollback::new(0));
                *self = Terminal::new(self.cols, self.rows, 0);
                self.scrollback = scrollback;
            }
            _ => {} // ESC = ESC > (keypad modes) and others
        }
    }

    fn csi(&mut self, b: u8) {
        match b {
            b'0'..=b'9' => {
                let d = (b - b'0') as u16;
                self.param = Some(self.param.unwrap_or(0).saturating_mul(10).saturating_add(d));
            }
            b';' | b':' => {
                if self.params.len() < MAX_PARAMS {
                    self.params.push(self.param.unwrap_or(0));
                }
                self.param = None;
            }
            b'?' | b'>' | b'<' | b'=' => self.private = true,
            0x20..=0x2F => {} // intermediates: none of the sequences we act on has one
            0x40..=0x7E => {
                if let Some(p) = self.param.take() {
                    if self.params.len() < MAX_PARAMS {
                        self.params.push(p);
                    }
                }
                self.state = State::Ground;
                self.dispatch(b);
            }
            _ => self.state = State::Ground,
        }
    }

    /// Parameter `i`, or `default` when missing or 0 (as most sequences count).
    fn p(&self, i: usize, default: usize) -> usize {
        match self.params.get(i) {
            Some(&v) if v > 0 => v as usize,
            _ => default,
        }
    }

    fn dispatch(&mut self, f: u8) {
        if self.private {
            match f {
                b'h' | b'l' => {
                    let on = f == b'h';
                    for i in 0..self.params.len() {
                        self.private_mode(self.params[i], on);
                    }
                }
                b'c' => {} // secondary device attributes: no answer
                _ => {}
            }
            return;
        }
        let (cols, rows) = (self.cols, self.rows);
        match f {
            b'A' => {
                let top = if self.y >= self.top { self.top } else { 0 };
                self.y = self.y.saturating_sub(self.p(0, 1)).max(top);
            }
            b'B' => {
                let bottom = if self.y <= self.bottom { self.bottom } else { rows - 1 };
                self.y = (self.y + self.p(0, 1)).min(bottom);
            }
            b'C' => self.x = (self.x + self.p(0, 1)).min(cols - 1),
            b'D' => self.x = self.x.min(cols - 1).saturating_sub(self.p(0, 1)),
            b'E' => {
                self.y = (self.y + self.p(0, 1)).min(rows - 1);
                self.x = 0;
            }
            b'F' => {
                self.y = self.y.saturating_sub(self.p(0, 1));
                self.x = 0;
            }
            b'G' | b'`' => self.x = (self.p(0, 1) - 1).min(cols - 1),
            b'H' | b'f' => {
                self.y = (self.p(0, 1) - 1).min(rows - 1);
                self.x = (self.p(1, 1) - 1).min(cols - 1);
            }
            b'd' => self.y = (self.p(0, 1) - 1).min(rows - 1),
            b'J' => self.erase_display(self.params.first().copied().unwrap_or(0)),
            b'K' => self.erase_line(self.params.first().copied().unwrap_or(0)),
            b'L' => self.insert_lines(self.p(0, 1)),
            b'M' => self.delete_lines(self.p(0, 1)),
            b'P' => self.delete_chars(self.p(0, 1)),
            b'@' => self.insert_chars(self.p(0, 1)),
            b'X' => {
                let x = self.x.min(cols - 1);
                let n = self.p(0, 1).min(cols - x);
                let blank = self.blank();
                self.grid[self.y][x..x + n].fill(blank);
            }
            b'S' => {
                for _ in 0..self.p(0, 1).min(rows) {
                    self.scroll_up();
                }
            }
            b'T' => {
                for _ in 0..self.p(0, 1).min(rows) {
                    self.scroll_down();
                }
            }
            b'r' => {
                let top = self.p(0, 1) - 1;
                let bottom = self.p(1, rows) - 1;
                if top < bottom && bottom < rows {
                    (self.top, self.bottom) = (top, bottom);
                    (self.x, self.y) = (0, 0);
                }
            }
            b's' => self.saved = (self.x, self.y, self.attr),
            b'u' => (self.x, self.y, self.attr) = self.saved,
            b'm' => self.sgr(),
            b'h' | b'l' => {
                if self.params.contains(&4) {
                    self.insert = f == b'h';
                }
            }
            b'n' => match self.params.first() {
                Some(5) => self.replies.extend_from_slice(b"\x1b[0n"),
                Some(6) => {
                    let r = alloc::format!("\x1b[{};{}R", self.y + 1, self.x.min(cols - 1) + 1);
                    self.replies.extend_from_slice(r.as_bytes());
                }
                _ => {}
            },
            // "VT102".
            b'c' if self.params.first().copied().unwrap_or(0) == 0 => self.replies.extend_from_slice(b"\x1b[?6c"),
            _ => {} // tab stops, window operations...: ignored
        }
        self.wrap_pending = false;
    }

    fn private_mode(&mut self, mode: u16, on: bool) {
        match mode {
            1 => self.app_cursor = on,
            7 => self.autowrap = on,
            25 => self.cursor_visible = on,
            47 | 1047 | 1049 => {
                if on && self.alt.is_none() {
                    let blank = vec![vec![Cell::default(); self.cols]; self.rows];
                    let main = core::mem::replace(&mut self.grid, blank);
                    self.alt = Some((main, self.x, self.y));
                } else if !on {
                    if let Some((main, x, y)) = self.alt.take() {
                        self.grid = main;
                        if mode == 1049 {
                            (self.x, self.y) = (x, y);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn sgr(&mut self) {
        if self.params.is_empty() {
            self.attr = Attr::default();
            return;
        }
        let mut i = 0;
        while i < self.params.len() {
            let p = self.params[i];
            match p {
                0 => self.attr = Attr::default(),
                1 => self.attr.bold = true,
                4 => self.attr.underline = true,
                7 => self.attr.reverse = true,
                22 => self.attr.bold = false,
                24 => self.attr.underline = false,
                27 => self.attr.reverse = false,
                30..=37 => self.attr.fg = Color::Ansi((p - 30) as u8),
                39 => self.attr.fg = Color::Default,
                40..=47 => self.attr.bg = Color::Ansi((p - 40) as u8),
                49 => self.attr.bg = Color::Default,
                90..=97 => self.attr.fg = Color::Ansi((p - 90) as u8),
                100..=107 => self.attr.bg = Color::Ansi((p - 100) as u8),
                38 | 48 => {
                    // 38;5;N (256 colours) or 38;2;R;G;B: only the first 16 indices map.
                    let c = match self.params.get(i + 1) {
                        Some(5) => {
                            let n = self.params.get(i + 2).copied().unwrap_or(0);
                            i += 2;
                            if n < 16 {
                                Color::Ansi((n % 8) as u8)
                            } else {
                                Color::Default
                            }
                        }
                        Some(2) => {
                            i += 4;
                            Color::Default
                        }
                        _ => Color::Default,
                    };
                    if p == 38 {
                        self.attr.fg = c;
                    } else {
                        self.attr.bg = c;
                    }
                }
                _ => {}
            }
            i += 1;
        }
    }

    /// An empty cell in the current background (as a VT220 erases).
    fn blank(&self) -> Cell {
        Cell { c: ' ', attr: Attr { bg: self.attr.bg, ..Attr::default() } }
    }

    fn blank_row(&mut self, r: usize) {
        let blank = self.blank();
        self.grid[r].fill(blank);
    }

    fn print(&mut self, c: char) {
        if self.wrap_pending && self.autowrap {
            self.x = 0;
            self.linefeed();
        }
        self.wrap_pending = false;
        let x = self.x.min(self.cols - 1);
        let row = &mut self.grid[self.y];
        if self.insert {
            row.pop();
            row.insert(x, Cell::default());
        }
        row[x] = Cell { c, attr: self.attr };
        if x + 1 >= self.cols {
            self.wrap_pending = true;
            self.x = self.cols - 1;
        } else {
            self.x = x + 1;
        }
    }

    fn linefeed(&mut self) {
        self.wrap_pending = false;
        if self.y == self.bottom {
            self.scroll_up();
        } else if self.y + 1 < self.rows {
            self.y += 1;
        }
    }

    fn reverse_index(&mut self) {
        if self.y == self.top {
            self.scroll_down();
        } else {
            self.y = self.y.saturating_sub(1);
        }
    }

    /// The scrolling region moves up a line; what leaves the top of the full main screen goes
    /// to the scrollback.
    fn scroll_up(&mut self) {
        let line = self.grid.remove(self.top);
        if self.top == 0 && self.alt.is_none() {
            self.keep(line);
        }
        self.grid.insert(self.bottom, vec![self.blank(); self.cols]);
    }

    /// A line that left the top of the main screen goes to the scrollback, trailing blanks off.
    fn keep(&mut self, mut line: Vec<Cell>) {
        if self.scrollback.capacity() == 0 {
            return;
        }
        while line.last() == Some(&Cell::default()) {
            line.pop();
        }
        line.shrink_to_fit();
        self.scrollback.push(line);
    }

    fn scroll_down(&mut self) {
        self.grid.remove(self.bottom);
        self.grid.insert(self.top, vec![self.blank(); self.cols]);
    }

    fn erase_display(&mut self, how: u16) {
        match how {
            0 => {
                self.erase_line(0);
                for r in self.y + 1..self.rows {
                    self.blank_row(r);
                }
            }
            1 => {
                self.erase_line(1);
                for r in 0..self.y {
                    self.blank_row(r);
                }
            }
            2 => {
                for r in 0..self.rows {
                    self.blank_row(r);
                }
            }
            3 => self.scrollback.clear(),
            _ => {}
        }
    }

    fn erase_line(&mut self, how: u16) {
        let x = self.x.min(self.cols - 1);
        let blank = self.blank();
        let row = &mut self.grid[self.y];
        match how {
            0 => row[x..].fill(blank),
            1 => row[..=x].fill(blank),
            2 => row.fill(blank),
            _ => {}
        }
    }

    fn insert_lines(&mut self, n: usize) {
        if !(self.top..=self.bottom).contains(&self.y) {
            return;
        }
        for _ in 0..n.min(self.bottom - self.y + 1) {
            self.grid.remove(self.bottom);
            self.grid.insert(self.y, vec![self.blank(); self.cols]);
        }
        self.x = 0;
    }

    fn delete_lines(&mut self, n: usize) {
        if !(self.top..=self.bottom).contains(&self.y) {
            return;
        }
        for _ in 0..n.min(self.bottom - self.y + 1) {
            self.grid.remove(self.y);
            self.grid.insert(self.bottom, vec![self.blank(); self.cols]);
        }
        self.x = 0;
    }

    fn delete_chars(&mut self, n: usize) {
        let x = self.x.min(self.cols - 1);
        let blank = self.blank();
        let row = &mut self.grid[self.y];
        for _ in 0..n.min(self.cols - x) {
            row.remove(x);
            row.push(blank);
        }
    }

    fn insert_chars(&mut self, n: usize) {
        let x = self.x.min(self.cols - 1);
        let blank = self.blank();
        let row = &mut self.grid[self.y];
        for _ in 0..n.min(self.cols - x) {
            row.pop();
            row.insert(x, blank);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn term(s: &str) -> Terminal {
        let mut t = Terminal::new(10, 4, 100);
        t.feed(s.as_bytes());
        t
    }

    #[test]
    fn text_cr_lf_and_backspace() {
        let t = term("ab\r\ncd\x08X\rZ");
        assert_eq!(t.text(), "ab\nZX");
        assert_eq!(t.cursor(), (1, 1));
    }

    #[test]
    fn wraps_at_the_last_column_only_when_more_comes() {
        let mut t = term("0123456789");
        assert_eq!(t.cursor(), (9, 0), "deferred wrap: the cursor stays on the last column");
        t.feed(b"\r\n");
        assert_eq!(t.text(), "0123456789", "CR LF right after a full line adds no empty line");
        t.feed(b"0123456789ab");
        assert_eq!(t.text(), "0123456789\n0123456789\nab");
    }

    #[test]
    fn scrolls_into_the_scrollback() {
        let t = term("1\r\n2\r\n3\r\n4\r\n5\r\n6");
        assert_eq!(t.text(), "3\n4\n5\n6");
        assert_eq!(t.scrollback_len(), 2);
        assert_eq!(t.row(0, 2)[0].c, '1');
        assert_eq!(t.row(1, 2)[0].c, '2');
        assert_eq!(t.row(2, 2)[0].c, '3');
        assert_eq!(t.row(0, 99)[0].c, '1', "clamped to the oldest line");
        let mut small = Terminal::new(4, 2, 1);
        small.feed(b"a\nb\nc\nd");
        assert_eq!(small.scrollback_len(), 1, "the scrollback has a limit");
        assert_eq!(small.row(0, 1)[1].c, 'b');
    }

    #[test]
    fn the_scrollback_is_bounded_and_keeps_no_trailing_blanks() {
        let mut t = Terminal::new(10, 4, 50);
        for i in 0..200 {
            t.feed(alloc::format!("{i}\r\n").as_bytes());
        }
        assert_eq!(t.scrollback_len(), 50, "no more than the limit");
        assert_eq!(t.row(0, 50)[..3].iter().map(|c| c.c).collect::<alloc::string::String>(), "147");
        assert_eq!(t.row(0, 50).len(), 3, "the blanks after the text are not kept");
        // Blanks in a colour are kept: they show.
        let mut t = Terminal::new(10, 2, 5);
        t.feed(b"\x1b[41m  \x1b[0m\r\n\r\n\r\n");
        assert_eq!(t.row(0, 2).len(), 2);
    }

    #[test]
    fn a_wrapped_line_goes_to_the_scrollback_as_its_screen_rows() {
        let t = term("0123456789abcdefghijKLM\r\n1\r\n2\r\n");
        assert_eq!(t.scrollback_len(), 2);
        let back: alloc::string::String = (0..2).flat_map(|r| t.row(r, 2).iter().map(|c| c.c)).collect();
        assert_eq!(back, "0123456789abcdefghij");
        assert_eq!(t.line(0), "KLM");
    }

    #[test]
    fn the_alternate_screen_has_no_scrollback() {
        let mut t = term("1\r\n2\r\n3\r\n4\r\n5\r\n6");
        assert_eq!(t.scrollback_len(), 2);
        t.feed(b"\x1b[?1049h\x1b[Hless\x1b[4;1H\n\n\n\n\n");
        assert_eq!(t.scrollback_len(), 2, "what scrolls in less does not join it");
        assert_eq!(t.row(0, 2)[0].c, ' ', "and the view cannot go back: less scrolled away its own line");
        t.feed(b"\x1b[?1049l");
        assert_eq!(t.row(0, 2)[0].c, '1', "back on the main screen, the scrollback is there");
    }

    #[test]
    fn resize() {
        // Smaller: the top rows go to the scrollback, the cursor stays on its line.
        let mut t = term("1\r\n2\r\n3\r\n4");
        t.resize(5, 2);
        assert_eq!((t.cols(), t.rows()), (5, 2));
        assert_eq!(t.text(), "3\n4");
        assert_eq!(t.cursor(), (1, 1));
        assert_eq!(t.scrollback_len(), 2);
        assert_eq!(t.row(0, 2)[0].c, '1');
        // Rows under the cursor go first.
        let mut t = term("top\x1b[4;1Hlow\x1b[1;1H");
        t.resize(10, 2);
        assert_eq!((t.text().as_str(), t.scrollback_len()), ("top", 0));
        // Narrower: lines are cut, the scrollback too when shown; wider: blanks.
        let mut t = term("abcdefghij\r\n\r\n\r\n\r\nxyz");
        t.resize(4, 4);
        assert_eq!(t.row(0, 1).len(), 4);
        assert_eq!(t.line(3), "xyz");
        t.resize(8, 6);
        assert_eq!((t.text().as_str(), t.cursor()), ("\n\n\nxyz", (3, 3)));
        t.feed(b"12345");
        assert_eq!(t.line(3), "xyz12345", "the new width is used");
        // In the alternate screen both screens are resized.
        let mut t = term("main\x1b[?1049hfull");
        t.resize(3, 2);
        t.feed(b"\x1b[?1049l");
        assert_eq!(t.text(), "mai");
    }

    #[test]
    fn tabs() {
        let t = term("a\tb\t\tc");
        assert_eq!(t.line(0), "a       bc", "a tab stops at the last column");
    }

    #[test]
    fn cursor_moves_and_positions() {
        let t = term("\x1b[3;5HX\x1b[AY\x1b[2DZ\x1b[10BW\x1b[GV");
        // X at row 3 col 5; Y one row up after it; Z two columns left of the cursor.
        assert_eq!(t.line(1), "    ZY");
        assert_eq!(t.line(2), "    X");
        assert_eq!(t.row(3, 0)[5].c, 'W', "down is clamped to the last row");
        assert_eq!(t.row(3, 0)[0].c, 'V', "CSI G: column 1");
    }

    #[test]
    fn erase_line_and_screen() {
        let mut t = term("abcdefgh\r\nijkl\x1b[1;4H");
        t.feed(b"\x1b[K");
        assert_eq!(t.text(), "abc\nijkl");
        t.feed(b"\x1b[1K");
        assert_eq!(t.text(), "\nijkl");
        t.feed(b"\x1b[2;3H\x1b[2K");
        assert_eq!(t.text(), "");
        let mut t = term("aaaa\r\nbbbb\r\ncccc\x1b[2;2H\x1b[J");
        assert_eq!(t.text(), "aaaa\nb");
        t.feed(b"\x1b[1J");
        assert_eq!(t.text(), "");
        let mut t = term("1\r\n2\r\n3\r\n4\r\n5\x1b[H\x1b[2J");
        assert_eq!((t.text().as_str(), t.cursor()), ("", (0, 0)));
        assert_eq!(t.scrollback_len(), 1, "2J keeps the scrollback");
        t.feed(b"\x1b[3J");
        assert_eq!(t.scrollback_len(), 0, "3J clears it");
    }

    #[test]
    fn insert_and_delete_characters_and_lines() {
        let t = term("abcdef\x1b[1;2H\x1b[2P");
        assert_eq!(t.line(0), "adef");
        let t = term("abcdef\x1b[1;2H\x1b[2@");
        assert_eq!(t.line(0), "a  bcdef");
        let t = term("abcdef\x1b[1;2H\x1b[3X");
        assert_eq!(t.line(0), "a   ef");
        let t = term("1\r\n2\r\n3\r\n4\x1b[2;1H\x1b[L");
        assert_eq!(t.text(), "1\n\n2\n3");
        let t = term("1\r\n2\r\n3\r\n4\x1b[2;1H\x1b[2M");
        assert_eq!(t.text(), "1\n4");
        let t = term("abc\x1b[4h\x1b[1;1HX\x1b[4lY");
        assert_eq!(t.line(0), "XYbc", "insert mode, then replace mode");
    }

    #[test]
    fn scrolling_region_and_reverse_index() {
        let mut t = term("1\r\n2\r\n3\r\n4\x1b[2;3r\x1b[3;1H\n");
        assert_eq!(t.text(), "1\n3\n\n4", "only rows 2-3 scroll");
        assert_eq!(t.scrollback_len(), 0, "a region does not feed the scrollback");
        t.feed(b"\x1b[2;1H\x1bM");
        assert_eq!(t.text(), "1\n\n3\n4");
        t.feed(b"\x1b[r\x1b[4;1H\n");
        assert_eq!(t.text(), "\n3\n4", "the full screen scrolls again");
    }

    #[test]
    fn colours_and_attributes() {
        let t = term("\x1b[1;31mR\x1b[0m\x1b[44;97mB\x1b[7mV\x1b[39;49;27mN\x1b[38;5;2mG\x1b[38;5;200mD\x1b[38;2;1;2;3mE\x1b[4mU");
        let r = t.row(0, 0);
        assert_eq!(r[0].attr, Attr { fg: Color::Ansi(1), bold: true, ..Attr::default() });
        assert_eq!(r[1].attr, Attr { fg: Color::Ansi(7), bg: Color::Ansi(4), ..Attr::default() });
        assert!(r[2].attr.reverse);
        assert_eq!(r[3].attr, Attr::default());
        assert_eq!(r[4].attr.fg, Color::Ansi(2));
        assert_eq!(r[5].attr.fg, Color::Default, "256 colours above 15 fall back");
        assert_eq!(r[6].attr.fg, Color::Default, "true colour falls back, and its numbers are skipped");
        assert_eq!(r[6].c, 'E');
        assert!(r[7].attr.underline);
    }

    #[test]
    fn utf8() {
        // é, the euro sign (3 bytes), an emoji (4 bytes).
        let mut t = term("é\u{20ac}\u{1f600}");
        assert_eq!(t.line(0), "é\u{20ac}\u{1f600}");
        // Split across reads.
        let mut t2 = Terminal::new(10, 2, 0);
        let bytes = "aé".as_bytes();
        t2.feed(&bytes[..2]);
        t2.feed(&bytes[2..]);
        assert_eq!(t2.line(0), "aé");
        // A broken sequence shows one replacement character and keeps the next byte.
        t.feed(b"\r\n\xC3x\xFF");
        assert_eq!(t.line(1), "\u{fffd}x\u{fffd}");
    }

    #[test]
    fn unknown_and_title_sequences_print_nothing() {
        let t = term("\x1b]0;user@pr1sme: ~\x07a\x1b]2;t\x1b\\b\x1b[?2004hc\x1b(Bd\x1b=e\x1b[5tf\x1b#8g");
        assert_eq!(t.line(0), "abcdefg");
    }

    #[test]
    fn replies_to_queries() {
        let mut t = term("ab\x1b[6n\x1b[5n\x1b[c");
        assert_eq!(t.take_replies(), b"\x1b[1;3R\x1b[0n\x1b[?6c");
        assert!(t.take_replies().is_empty());
    }

    #[test]
    fn modes() {
        let mut t = term("\x1b[?1h\x1b[?25l");
        assert!(t.app_cursor() && !t.cursor_visible());
        t.feed(b"\x1b[?1l\x1b[?25h");
        assert!(!t.app_cursor() && t.cursor_visible());
        let mut t = term("main\x1b[?1049h\x1b[H\x1b[2Jfull");
        assert!(t.alt_screen());
        assert_eq!(t.line(0), "full");
        t.feed(b"\x1b[?1049l");
        assert_eq!(t.text(), "main");
        assert_eq!(t.cursor(), (4, 0), "1049 restores the cursor");
        let mut t = term("\x1b[?7l0123456789ab");
        assert_eq!(t.text(), "012345678b", "no autowrap: the last column is overwritten");
        t.feed(b"\x1b7\x1b[3;3H\x1b8X");
        assert_eq!(t.line(0), "012345678X", "ESC 7 / ESC 8 save and restore the cursor");
    }

    #[test]
    fn reset_and_clear() {
        let mut t = term("1\r\n2\r\n3\r\n4\r\n5\x1b[31m\x1bc");
        assert_eq!(t.text(), "");
        assert_eq!(t.scrollback_len(), 1, "RIS keeps what scrolled away");
        t.feed(b"x");
        assert_eq!(t.row(0, 0)[0].attr, Attr::default());
        t.clear_all();
        assert_eq!((t.text().as_str(), t.scrollback_len(), t.cursor()), ("", 0, (0, 0)));
    }

    #[test]
    fn ash_line_editing() {
        // What BusyBox ash sends when you type "ls" then backspace and "s -l" at its prompt.
        let t = term("~ # l\x08\x1b[Kls -l");
        assert_eq!(t.line(0), "~ # ls -l");
    }
}
