//! The boot menu (phase 4b): its entries, its keys and its picture, without hardware.
//!
//! Opened by **3 held at RESET** (always), or by a plain RESET when the installer's
//! `--menu-on-reset` rule says the reset came from the RESET button
//! ([`crate::config::ResetRule`], off by default). Entries, in order (the digit chooses at once):
//!
//! | Digit | Entry | What the loader does |
//! |---|---|---|
//! | 1 | HP OS | the "HP once" marker, then a cold reset: the loader starts HP on a clean chip (HP's DCD on a DRAM controller in its reset state, never after Pr1sme's) |
//! | 2 | Pr1sme | Pr1sme from the NAND region (install-design §10: [`crate::osimage`], loaded, checked, then U-Boot started as after a RAM boot); no Pr1sme installed there, or any check failing: the ROM's USB loading mode, as key 2 at RESET (the computer then sends Pr1sme as before) |
//! | 3 | USB loading mode | the same, for the computer's tools (backup, install, uninstall) |
//! | 4 | Power off | the SNVS's own power-off (`SNVS_LPCR` DP_EN \| TOP), as Pr1sme's Linux `syscon-poweroff` |
//!
//! Keys: Up/Down move, Enter chooses, 1..4 choose directly. The menu ignores every key until the
//! keypad has been seen all up once (the 3 held at RESET must not choose anything), acts on a
//! key's press, and the firmware waits until the keys are up again before it acts (HP's
//! bootloader never sees a key held). No timeout: the owner pressed RESET to choose. The first
//! entry, HP OS, is highlighted (the last choice is not remembered: see install-design §8.2).

use crate::display::{HEIGHT, WIDTH};
use crate::font::{self, LH};
use crate::keys::{self, Matrix, KEY_1, KEY_2, KEY_3, KEY_4, KEY_DOWN, KEY_ENTER, KEY_UP};

/// A menu entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    Hp,
    Pr1sme,
    Usb,
    PowerOff,
}

/// The entries, in order (digit = index + 1).
pub const ENTRIES: [Entry; 4] = [Entry::Hp, Entry::Pr1sme, Entry::Usb, Entry::PowerOff];

impl Entry {
    pub fn label(self) -> &'static str {
        match self {
            Entry::Hp => "HP OS",
            Entry::Pr1sme => "Pr1sme",
            Entry::Usb => "USB loading mode",
            Entry::PowerOff => "Power off",
        }
    }
    pub fn detail(self) -> &'static str {
        match self {
            Entry::Hp => "the calculator's own system",
            Entry::Pr1sme => "from the NAND, else USB",
            Entry::Usb => "for the computer's tools",
            Entry::PowerOff => "On starts HP OS",
        }
    }
}

/// A key the menu understands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuKey {
    Up,
    Down,
    Enter,
    /// 1..=4.
    Digit(u8),
}

/// The menu key in a scan: exactly one key down, and one of the menu's; else `None`.
pub fn menu_key(m: &Matrix) -> Option<MenuKey> {
    if keys::count(m) != 1 {
        return None;
    }
    [
        (KEY_UP, MenuKey::Up),
        (KEY_DOWN, MenuKey::Down),
        (KEY_ENTER, MenuKey::Enter),
        (KEY_1, MenuKey::Digit(1)),
        (KEY_2, MenuKey::Digit(2)),
        (KEY_3, MenuKey::Digit(3)),
        (KEY_4, MenuKey::Digit(4)),
    ]
    .iter()
    .find(|(k, _)| keys::down(m, *k))
    .map(|(_, mk)| *mk)
}

/// What a scan did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    None,
    /// The highlight moved: draw again.
    Moved,
    Chosen(Entry),
}

/// The menu's state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Menu {
    /// The highlighted entry.
    pub sel: usize,
    /// The keypad was seen all up since the menu opened.
    armed: bool,
    /// Some key was down at the last scan (a press is a change from none to one).
    down: bool,
    /// A line under the entries (after a power-off that did not happen).
    pub note: Option<&'static str>,
}

impl Default for Menu {
    fn default() -> Self {
        Menu::new()
    }
}

impl Menu {
    pub const fn new() -> Menu {
        Menu { sel: 0, armed: false, down: true, note: None }
    }

    /// Feeds one debounced scan.
    pub fn scan(&mut self, m: &Matrix) -> Event {
        let any = keys::count(m) != 0;
        let pressed = any && !self.down;
        self.down = any;
        if !any {
            self.armed = true;
            return Event::None;
        }
        if !self.armed || !pressed {
            return Event::None;
        }
        match menu_key(m) {
            Some(MenuKey::Up) => {
                self.sel = (self.sel + ENTRIES.len() - 1) % ENTRIES.len();
                Event::Moved
            }
            Some(MenuKey::Down) => {
                self.sel = (self.sel + 1) % ENTRIES.len();
                Event::Moved
            }
            Some(MenuKey::Enter) => Event::Chosen(ENTRIES[self.sel]),
            Some(MenuKey::Digit(d)) => {
                self.sel = usize::from(d - 1);
                Event::Chosen(ENTRIES[self.sel])
            }
            None => Event::None,
        }
    }
}

// --- The picture: 320×240 XRGB8888, Pr1sme's light theme (crates/ui/src/theme.rs) ---------------

pub const PAPER: u32 = 0xF4F2EC;
pub const INK: u32 = 0x141414;
pub const MUTED: u32 = 0x8A867E;
pub const HAIR: u32 = 0xD2CEC4;
pub const ACCENT: u32 = 0xE8483C;

/// The top bar's height (as the UI's `BAR_H`) and the entries' row pitch.
const BAR_H: i32 = 14;
const ROW_H: i32 = 15;
const LIST_Y: i32 = 30;

/// A framebuffer to draw in (`WIDTH × HEIGHT` words, row after row).
pub struct Canvas<'a> {
    pub px: &'a mut [u32],
}

impl Canvas<'_> {
    pub fn fill(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        let (x0, y0) = (x.max(0), y.max(0));
        let (x1, y1) = ((x + w).min(WIDTH as i32), (y + h).min(HEIGHT as i32));
        for yy in y0..y1 {
            let row = yy as usize * WIDTH;
            for xx in x0..x1 {
                self.px[row + xx as usize] = c;
            }
        }
    }

    /// Draws `s` with its top-left at (x, y); returns the x after it.
    pub fn text(&mut self, s: &str, x: i32, y: i32, c: u32) -> i32 {
        let mut cx = x;
        for ch in s.bytes() {
            let (top, w, rows) = font::glyph(ch);
            for (r, bits) in rows.iter().enumerate() {
                for k in 0..w {
                    if bits & (1 << (w - 1 - k)) != 0 {
                        self.fill(cx + i32::from(k), y + i32::from(top) + r as i32, 1, 1, c);
                    }
                }
            }
            cx += i32::from(w) + 1;
        }
        cx
    }

    /// The Pr1sme mark: a small prism (outlined triangle) with the red ray through it.
    fn mark(&mut self, x: i32, y: i32) {
        for r in 0..9 {
            // The two sides of a triangle 9 px high, 11 px wide at its base.
            let half = r * 5 / 8;
            self.fill(x + 5 - half, y + r, 1, 1, INK);
            self.fill(x + 5 + half, y + r, 1, 1, INK);
        }
        self.fill(x, y + 8, 11, 1, INK);
        self.fill(x - 2, y + 5, 6, 1, ACCENT);
        self.fill(x + 7, y + 4, 6, 1, ACCENT);
    }
}

/// Draws the whole menu.
pub fn render(px: &mut [u32], menu: &Menu) {
    let mut c = Canvas { px };
    c.fill(0, 0, WIDTH as i32, HEIGHT as i32, PAPER);
    // Top bar: the mark and the name, the title in the middle, the hairline.
    c.mark(6, 2);
    c.text("Pr1sme", 22, 2, INK);
    let title = "Boot menu";
    c.text(title, (WIDTH as i32 - font::width(title)) / 2, 2, INK);
    let right = "RESET";
    c.text(right, WIDTH as i32 - 5 - font::width(right), 2, MUTED);
    c.fill(0, BAR_H, WIDTH as i32, 1, HAIR);
    c.text("Choose the system to start", 6, BAR_H + 3, MUTED);
    // The entries.
    for (i, e) in ENTRIES.iter().enumerate() {
        let y = LIST_Y + i as i32 * ROW_H;
        let sel = i == menu.sel;
        let (ink, muted) = if sel {
            c.fill(0, y, WIDTH as i32, ROW_H, INK);
            (PAPER, PAPER)
        } else {
            (INK, MUTED)
        };
        let ty = y + (ROW_H - LH) / 2 + 1;
        let digit = [b'1' + i as u8];
        c.text(core::str::from_utf8(&digit).unwrap_or("?"), 6, ty, if sel { PAPER } else { ACCENT });
        c.text(e.label(), 18, ty, ink);
        let d = e.detail();
        c.text(d, WIDTH as i32 - 6 - font::width(d), ty, muted);
        if !sel && i + 1 < ENTRIES.len() {
            c.fill(18, y + ROW_H - 1, WIDTH as i32 - 24, 1, HAIR);
        }
    }
    let mut y = LIST_Y + ENTRIES.len() as i32 * ROW_H + 6;
    if let Some(n) = menu.note {
        c.text(n, 6, y, ACCENT);
        y += LH + 3;
    }
    let _ = y;
    // The help, at the bottom.
    let help = [
        "Up and Down, then Enter; or the digit.",
        "Held while pressing RESET: 1 HP OS, 2 USB mode, 3 this menu.",
        "On alone starts HP OS.",
    ];
    let hy = HEIGHT as i32 - 16 - help.len() as i32 * (LH + 1);
    c.fill(0, hy - 5, WIDTH as i32, 1, HAIR);
    for (i, l) in help.iter().enumerate() {
        c.text(l, 6, hy + i as i32 * (LH + 1), MUTED);
    }
    // The bottom line.
    c.fill(0, HEIGHT as i32 - 15, WIDTH as i32, 1, HAIR);
    c.text("Pr1sme loader", 6, HEIGHT as i32 - 12, MUTED);
    let v = "4c";
    c.text(v, WIDTH as i32 - 6 - font::width(v), HEIGHT as i32 - 12, MUTED);
}

/// The loading screen's bar: where it is, and its size.
pub const BAR_X: i32 = 20;
pub const BAR_Y: i32 = 120;
pub const BAR_W: i32 = WIDTH as i32 - 40;
pub const BAR_HEIGHT: i32 = 8;

/// The loading screen (the menu's "Pr1sme": the region being read, install-design §10): the top
/// bar, the title, the bar empty. [`render_progress`] then fills the bar.
pub fn render_loading(px: &mut [u32]) {
    let mut c = Canvas { px };
    c.fill(0, 0, WIDTH as i32, HEIGHT as i32, PAPER);
    c.mark(6, 2);
    c.text("Pr1sme", 22, 2, INK);
    let right = "NAND";
    c.text(right, WIDTH as i32 - 5 - font::width(right), 2, MUTED);
    c.fill(0, BAR_H, WIDTH as i32, 1, HAIR);
    let t = "Starting Pr1sme from the NAND";
    c.text(t, (WIDTH as i32 - font::width(t)) / 2, BAR_Y - 2 * LH - 6, INK);
    let d = "every part checked (SHA-256) before it starts";
    c.text(d, (WIDTH as i32 - font::width(d)) / 2, BAR_Y - LH - 4, MUTED);
    c.fill(BAR_X - 1, BAR_Y - 1, BAR_W + 2, BAR_HEIGHT + 2, HAIR);
    c.fill(BAR_X, BAR_Y, BAR_W, BAR_HEIGHT, PAPER);
    let h = "RESET: back to the menu with 3 held";
    c.text(h, (WIDTH as i32 - font::width(h)) / 2, HEIGHT as i32 - 12, MUTED);
}

/// The bar filled to `done` of `total` (only the bar's pixels are drawn).
pub fn render_progress(px: &mut [u32], done: u32, total: u32) {
    let w = if total == 0 { 0 } else { (u64::from(done.min(total)) * BAR_W as u64 / u64::from(total)) as i32 };
    Canvas { px }.fill(BAR_X, BAR_Y, w, BAR_HEIGHT, ACCENT);
}

/// A failure on the loading screen: the line under the bar (then the USB loading mode).
pub fn render_failed(px: &mut [u32], why: &str) {
    let mut c = Canvas { px };
    c.fill(0, BAR_Y + BAR_HEIGHT + 4, WIDTH as i32, 2 * LH + 6, PAPER);
    c.text(why, (WIDTH as i32 - font::width(why)) / 2, BAR_Y + BAR_HEIGHT + 6, ACCENT);
    let u = "USB loading mode: the computer can send Pr1sme";
    c.text(u, (WIDTH as i32 - font::width(u)) / 2, BAR_Y + BAR_HEIGHT + 8 + LH, MUTED);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(k: &[keys::Key]) -> Matrix {
        let mut m = [0u8; 8];
        for k in k {
            m[k.col as usize] |= 1 << k.row;
        }
        m
    }

    #[test]
    fn the_held_3_chooses_nothing_then_keys_act_on_press() {
        let mut m = Menu::new();
        // 3 still held from RESET: ignored however long.
        for _ in 0..5 {
            assert_eq!(m.scan(&with(&[KEY_3])), Event::None);
        }
        assert_eq!(m.scan(&[0; 8]), Event::None);
        assert_eq!(m.scan(&with(&[KEY_DOWN])), Event::Moved);
        assert_eq!(m.sel, 1);
        // Held: no repeat.
        assert_eq!(m.scan(&with(&[KEY_DOWN])), Event::None);
        assert_eq!(m.scan(&[0; 8]), Event::None);
        assert_eq!(m.scan(&with(&[KEY_UP])), Event::Moved);
        assert_eq!(m.scan(&[0; 8]), Event::None);
        assert_eq!(m.scan(&with(&[KEY_UP])), Event::Moved);
        assert_eq!(m.sel, 3, "wraps");
        assert_eq!(m.scan(&[0; 8]), Event::None);
        assert_eq!(m.scan(&with(&[KEY_ENTER])), Event::Chosen(Entry::PowerOff));
    }

    #[test]
    fn digits_choose_at_once_and_other_keys_do_nothing() {
        for (k, e) in [(KEY_1, Entry::Hp), (KEY_2, Entry::Pr1sme), (KEY_3, Entry::Usb), (KEY_4, Entry::PowerOff)] {
            let mut m = Menu::new();
            m.scan(&[0; 8]);
            assert_eq!(m.scan(&with(&[k])), Event::Chosen(e));
        }
        let mut m = Menu::new();
        m.scan(&[0; 8]);
        // Symb, two keys at once, a whole column: nothing.
        assert_eq!(m.scan(&with(&[keys::Key { row: 4, col: 2 }])), Event::None);
        m.scan(&[0; 8]);
        assert_eq!(m.scan(&with(&[KEY_1, KEY_2])), Event::None);
        m.scan(&[0; 8]);
        assert_eq!(m.scan(&[0xff; 8]), Event::None);
        assert_eq!(m.sel, 0);
        // A second key added to a held one is no press.
        let mut m = Menu::new();
        m.scan(&[0; 8]);
        assert_eq!(m.scan(&with(&[KEY_DOWN])), Event::Moved);
        assert_eq!(m.scan(&with(&[KEY_DOWN, KEY_ENTER])), Event::None);
    }

    fn png_of(px: &[u32]) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut e = png::Encoder::new(&mut out, WIDTH as u32, HEIGHT as u32);
            e.set_color(png::ColorType::Rgb);
            e.set_depth(png::BitDepth::Eight);
            let mut w = e.write_header().unwrap();
            let data: Vec<u8> = px.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]).collect();
            w.write_image_data(&data).unwrap();
        }
        out
    }

    fn pixels_of_png(bytes: &[u8]) -> Vec<u32> {
        let dec = png::Decoder::new(bytes);
        let mut r = dec.read_info().unwrap();
        let mut buf = vec![0; r.output_buffer_size()];
        let info = r.next_frame(&mut buf).unwrap();
        assert_eq!((info.width, info.height), (WIDTH as u32, HEIGHT as u32));
        buf[..info.buffer_size()]
            .chunks(3)
            .map(|c| (u32::from(c[0]) << 16) | (u32::from(c[1]) << 8) | u32::from(c[2]))
            .collect()
    }

    fn golden(name: &str, menu: &Menu) {
        let mut px = vec![0u32; WIDTH * HEIGHT];
        render(&mut px, menu);
        let path = format!("{}/tests/golden/{name}", env!("CARGO_MANIFEST_DIR"));
        if std::env::var_os("UPDATE_GOLDEN").is_some() {
            std::fs::create_dir_all(format!("{}/tests/golden", env!("CARGO_MANIFEST_DIR"))).unwrap();
            std::fs::write(&path, png_of(&px)).unwrap();
        }
        let want = pixels_of_png(&std::fs::read(&path).unwrap_or_else(|_| panic!("{path}: UPDATE_GOLDEN=1")));
        assert!(want == px, "{name} differs from the golden image (UPDATE_GOLDEN=1 cargo test, then look at it)");
        // Only the theme's colours.
        assert!(px.iter().all(|p| [PAPER, INK, MUTED, HAIR, ACCENT].contains(p)));
    }

    #[test]
    fn golden_menu() {
        golden("menu.png", &Menu::new());
        let mut m = Menu::new();
        m.sel = 2;
        m.note = Some("Power off did not happen (on USB power?): choose again.");
        golden("menu-usb-note.png", &m);
    }

    #[test]
    fn golden_loading_screen() {
        let mut px = vec![0u32; WIDTH * HEIGHT];
        render_loading(&mut px);
        render_progress(&mut px, 0, 100);
        let empty = px.clone();
        render_progress(&mut px, 40, 100);
        // Only the bar changed, from its left end.
        let changed: Vec<usize> = (0..px.len()).filter(|i| px[*i] != empty[*i]).collect();
        assert!(changed.iter().all(|i| {
            let (x, y) = ((i % WIDTH) as i32, (i / WIDTH) as i32);
            (BAR_X..BAR_X + BAR_W * 40 / 100 + 1).contains(&x) && (BAR_Y..BAR_Y + BAR_HEIGHT).contains(&y)
        }));
        render_progress(&mut px, 200, 100);
        render_failed(&mut px, "Pr1sme not loaded: error 0x80");
        let path = format!("{}/tests/golden/loading.png", env!("CARGO_MANIFEST_DIR"));
        if std::env::var_os("UPDATE_GOLDEN").is_some() {
            std::fs::write(&path, png_of(&px)).unwrap();
        }
        let want = pixels_of_png(&std::fs::read(&path).unwrap_or_else(|_| panic!("{path}: UPDATE_GOLDEN=1")));
        assert!(want == px, "loading.png differs from the golden image");
        assert!(px.iter().all(|p| [PAPER, INK, MUTED, HAIR, ACCENT].contains(p)));
    }
}
