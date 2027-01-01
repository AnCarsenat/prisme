//! Pr1sme's text: **Prisme Sans**, a proportional bitmap font drawn for this project
//! (`tools/font/prisme_sans.py`), where every confusable pair is told apart (0/O, 1/l/I/|, 5/S,
//! 2/Z, 8/B, rn/m, x/×). Caps 7 px, x-height 5, descenders 2: a 10 px line.
//!
//! [`BODY`] and [`LABEL`] say what a text is (content, or chrome: soft keys, captions); both draw
//! in Prisme Sans, told apart by colour. [`SMALL`] is the one smaller face, for exponents in
//! textbook maths. Screens use these and the sizes below, never numbers.

use embedded_graphics::mono_font::{ascii, MonoFont};
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use prisme_hal::Framebuffer;

/// Content text (marker: drawn in Prisme Sans).
pub const BODY: &MonoFont<'static> = &ascii::FONT_6X9;
/// Chrome text (marker: drawn in Prisme Sans).
pub const LABEL: &MonoFont<'static> = &ascii::FONT_6X10;
/// Code and terminal text (marker: Prisme Sans in fixed 6 px cells, so columns line up).
pub const CODE: &MonoFont<'static> = &ascii::FONT_6X12;
/// The cell of [`CODE`] text.
pub const MONO_W: i32 = 6;
/// Exponents and other raised text in textbook maths.
pub const SMALL: &MonoFont<'static> = &ascii::FONT_5X7;

/// Whether `f` is the face `which` stands for. By size, not by address: a `const` reference
/// may be copied, so two uses of [`CODE`] need not point to the same place (they did not on
/// one ARM build).
pub fn is(f: &MonoFont<'_>, which: &MonoFont<'_>) -> bool {
    f.character_size == which.character_size
}

/// Height of a line of text (ascent 8, descent 2), and where the baseline sits from its top.
pub const CH: i32 = 10;
pub const BASELINE: i32 = 8;
/// Average advance of a character, for budgets ("about how many fit"); measure with [`width`].
pub const CW: i32 = 5;
/// Same, for labels (same font).
pub const LW: i32 = CW;
pub const LH: i32 = CH;
/// Line pitch of text (lists, consoles, history).
pub const ROW: i32 = CH + 2;
/// Line pitch of labels.
pub const LROW: i32 = CH + 1;

type Table = &'static [(char, u8, u8, &'static [u8])];

/// Drawn for a character without a glyph: a dotted box, which no text is mistaken for (a `?`
/// would read as part of the text).
const MISSING: char = '\u{fffd}';

fn glyph_in(g: Table, c: char) -> (u8, u8, &'static [u8]) {
    let i = g.binary_search_by_key(&c, |e| e.0).or_else(|_| g.binary_search_by_key(&MISSING, |e| e.0));
    let (_, top, w, rows) = g[i.unwrap_or(0)];
    (top, w, rows)
}

fn glyph(c: char) -> (u8, u8, &'static [u8]) {
    glyph_in(crate::prisme_sans::GLYPHS, c)
}

/// Prisme Sans Small, for exponents: a 7 px line, caps 5 px, baseline 5 px from the top.
pub const SMALL_CH: i32 = 7;
pub const SMALL_BASELINE: i32 = 5;

fn small_glyph(c: char) -> (u8, u8, &'static [u8]) {
    glyph_in(crate::prisme_sans::SMALL_GLYPHS, c)
}

/// Whether Prisme Sans draws `c` (otherwise it shows a dotted box).
pub fn has_glyph(c: char) -> bool {
    c != MISSING && crate::prisme_sans::GLYPHS.binary_search_by_key(&c, |e| e.0).is_ok()
}

/// Whether Prisme Sans Small draws `c`.
pub fn has_small_glyph(c: char) -> bool {
    c != MISSING && crate::prisme_sans::SMALL_GLYPHS.binary_search_by_key(&c, |e| e.0).is_ok()
}

/// Where the next character after `s` starts, in the small face.
pub fn small_advance(s: &str) -> i32 {
    s.chars().map(|c| small_glyph(c).1 as i32 + 1).sum()
}

/// Draw `s` in the small face with its top-left at (x, y); returns the x after it.
pub fn draw_small(fb: &mut Framebuffer, s: &str, x: i32, y: i32, color: Rgb565) -> i32 {
    draw_with(fb, s, x, y, color, small_glyph)
}

/// Width of `s` in pixels (each character's width plus a one-pixel gap; none after the last).
pub fn width(s: &str) -> i32 {
    let w: i32 = s.chars().map(|c| glyph(c).1 as i32 + 1).sum();
    (w - 1).max(0)
}

/// Draw `s` with its top-left at (x, y). Returns the x after the text (with the gap), so
/// texts can follow one another.
pub fn draw(fb: &mut Framebuffer, s: &str, x: i32, y: i32, color: Rgb565) -> i32 {
    draw_with(fb, s, x, y, color, glyph)
}

fn draw_with(
    fb: &mut Framebuffer,
    s: &str,
    x: i32,
    y: i32,
    color: Rgb565,
    glyph: fn(char) -> (u8, u8, &'static [u8]),
) -> i32 {
    use embedded_graphics::pixelcolor::raw::RawU16;
    let raw = RawU16::from(color).into_inner();
    let (fw, fh) = (prisme_hal::WIDTH as i32, prisme_hal::HEIGHT as i32);
    let pixels = fb.pixels_mut();
    let mut cx = x;
    for c in s.chars() {
        let (top, w, rows) = glyph(c);
        // Straight into the pixels, clipped to the panel: text is most of what is drawn, and a
        // clipped rectangle per run of pixels cost several times more.
        if cx < fw && cx + w as i32 > 0 {
            for (r, &bits) in rows.iter().enumerate() {
                let py = y + top as i32 + r as i32;
                if bits == 0 || !(0..fh).contains(&py) {
                    continue;
                }
                let row = &mut pixels[(py * fw) as usize..][..fw as usize];
                for k in 0..w {
                    let px = cx + k as i32;
                    if bits & (1 << (w - 1 - k)) != 0 && (0..fw).contains(&px) {
                        row[px as usize] = raw;
                    }
                }
            }
        }
        cx += w as i32 + 1;
    }
    cx
}

/// Where the next character after `s` starts, from the start of `s` (width plus the gap).
pub fn advance(s: &str) -> i32 {
    s.chars().map(|c| glyph(c).1 as i32 + 1).sum()
}

/// Width of one character (without the gap).
pub fn char_width(c: char) -> i32 {
    glyph(c).1 as i32
}

/// Split `s` into lines no wider than `px`, at spaces where possible.
pub fn wrap(s: &str, px: i32) -> alloc::vec::Vec<alloc::string::String> {
    let mut lines = alloc::vec::Vec::new();
    let mut cur = alloc::string::String::new();
    for word in s.split(' ') {
        let candidate = if cur.is_empty() { word.into() } else { alloc::format!("{cur} {word}") };
        if width(&candidate) <= px {
            cur = candidate;
            continue;
        }
        if !cur.is_empty() {
            lines.push(core::mem::take(&mut cur));
        }
        // A word longer than the line is cut where it must be.
        let mut w = word;
        while width(w) > px {
            let n = fit(w, px).max(1);
            let cut = w.char_indices().nth(n).map_or(w.len(), |(i, _)| i);
            lines.push(w[..cut].into());
            w = &w[cut..];
        }
        cur = w.into();
    }
    lines.push(cur);
    lines
}

/// Draw `s` as code: each character centred in a [`MONO_W`] cell. Returns the x after it.
pub fn draw_mono(fb: &mut Framebuffer, s: &str, x: i32, y: i32, color: Rgb565) -> i32 {
    let mut cx = x;
    let mut b = [0u8; 4];
    for c in s.chars() {
        let w = glyph(c).1 as i32;
        // Centred in the cell (which keeps one pixel of gap on the right).
        draw(fb, c.encode_utf8(&mut b), cx + (MONO_W - 1 - w).max(0) / 2, y, color);
        cx += MONO_W;
    }
    cx
}

/// How many leading characters of `s` fit in `px` pixels.
pub fn fit(s: &str, px: i32) -> usize {
    let mut w = 0;
    for (n, c) in s.chars().enumerate() {
        w += glyph(c).1 as i32 + 1;
        if w - 1 > px {
            return n;
        }
    }
    s.chars().count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_glyph_is_sorted_and_sane() {
        let g = crate::prisme_sans::GLYPHS;
        assert!(g.windows(2).all(|w| w[0].0 < w[1].0), "sorted for binary search");
        for (c, top, w, rows) in g {
            assert!(*w >= 1 && *w <= 8, "{c}");
            assert!(*top as usize + rows.len() <= CH as usize, "{c} fits the line");
        }
        for c in "0123456789".chars() {
            assert_eq!(glyph(c).1, 5, "digits share one width: {c}");
        }
        for c in (' '..='~').chain("πθ√≤≥≠×÷²³°±∞→←↑↓…≈∫∂·— éèêëàâçùûôîïÉÀÇ αβγδεηκλμνρστφχψωΓΔΛΠΣΩ".chars())
        {
            assert!(has_glyph(c), "{c} has its own glyph");
        }
        assert!(!has_glyph('\u{2603}') && glyph('\u{2603}') == glyph(MISSING), "a missing glyph shows the box");
    }

    #[test]
    fn small_face_covers_exponents() {
        let g = crate::prisme_sans::SMALL_GLYPHS;
        assert!(g.windows(2).all(|w| w[0].0 < w[1].0), "sorted");
        for (c, top, _, rows) in g {
            assert!(*top as usize + rows.len() <= SMALL_CH as usize, "{c} fits");
        }
        // An exponent may hold anything typed: every glyph of the normal face has a small form,
        // except letters with accents, ² ³ (already raised), arrows, ∫ and the placeholder box.
        for (c, ..) in crate::prisme_sans::GLYPHS {
            if *c != MISSING && !"éèêëàâçùûôîïÉÀÇ²³→←↑↓∫□—".contains(*c) {
                assert!(has_small_glyph(*c), "{c} has a small form");
            }
        }
        for pair in ["0O", "xχ", "x×", "wω", "aα", "uμ", "vν", "pρ", "oσ", "8B", "5S", "2Z", "1l", "*x"] {
            let mut cs = pair.chars();
            let (a, b) = (cs.next().unwrap(), cs.next().unwrap());
            assert_ne!(small_glyph(a), small_glyph(b), "small {pair}");
        }
    }

    #[test]
    fn confusables_differ() {
        for pair in [
            "0O", "1l", "lI", "I|", "1I", "5S", "2Z", "8B", "x×", "wω", "uμ", "vγ", "Bβ", "aα", "îï", "éè", "êë", "pρ",
            "vν", "kκ", "xχ", "tτ", "nη", "πΠ", "AΛ", "ΓF", "□0", "…:",
        ] {
            let mut cs = pair.chars();
            let (a, b) = (cs.next().unwrap(), cs.next().unwrap());
            assert_ne!(glyph(a), glyph(b), "{pair}");
        }
        assert!(width("ill") < width("mmm"), "proportional");
        assert_eq!(fit("hello", width("hel")), 3);
    }
}
