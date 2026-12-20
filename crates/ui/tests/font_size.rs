//! No text larger than the HP Prime's.
//!
//! Measured on a real G2 screenshot (PrimeLink capture, Spreadsheet app): menu labels and the
//! title bar have 10 px capitals, table digits 9 px. This test finds every `FONT_…` used in the
//! source tree, renders a capital E in it, and fails if any is taller than 10 px — or if a font
//! appears that this table does not know, so a new font can't slip in unmeasured.
//!
//! Text is drawn in Prisme Sans (one size, caps 7 px; see `prisme_ui::font`); the embedded-graphics
//! fonts named in `crates/ui/src/font.rs` are only markers, plus one small face for exponents.
//! A font named anywhere else, or one more, fails here; so does Prisme Sans growing past the Prime.

use std::path::{Path, PathBuf};

use embedded_graphics::mono_font::ascii::{FONT_5X7, FONT_6X10, FONT_6X12, FONT_6X9};
use embedded_graphics::mono_font::{MonoFont, MonoTextStyle};
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::text::{Baseline, Text};
use prisme_hal::Framebuffer;

/// Capital height of the HP Prime's largest UI text (menu labels, title), in pixels.
const PRIME_CAP_PX: u32 = 10;

fn known(name: &str) -> Option<&'static MonoFont<'static>> {
    Some(match name {
        // Markers for Prisme Sans (never drawn) and the small face for exponents.
        "FONT_6X9" => &FONT_6X9,
        "FONT_6X10" => &FONT_6X10,
        "FONT_6X12" => &FONT_6X12,
        "FONT_5X7" => &FONT_5X7,
        _ => return None,
    })
}

/// Rows of ink in a rendered capital E.
fn cap_height(font: &'static MonoFont<'static>) -> u32 {
    let mut fb = Framebuffer::new();
    Text::with_baseline("E", Point::new(10, 10), MonoTextStyle::new(font, Rgb565::WHITE), Baseline::Top)
        .draw(&mut fb)
        .unwrap();
    (0..40).filter(|&y| (0..40).any(|x| fb.pixel(x, y) == Some(Rgb565::WHITE))).count() as u32
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() && !p.ends_with("target") {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") && !p.ends_with("font_size.rs") {
            out.push(p);
        }
    }
}

#[test]
fn no_font_is_larger_than_the_prime() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    for d in ["crates", "payloads", "tools"] {
        rust_files(&root.join(d), &mut files);
    }
    let mut used = std::collections::BTreeSet::new();
    for f in &files {
        let src = std::fs::read_to_string(f).unwrap();
        for (i, _) in src.match_indices("FONT_") {
            let name: String = src[i..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
            if name.len() > 5 && name[5..].starts_with(|c: char| c.is_ascii_digit()) {
                assert!(
                    f.ends_with("crates/ui/src/font.rs"),
                    "{}: names {name}; use prisme_ui::font::BODY or LABEL instead",
                    f.display()
                );
                used.insert(name);
            }
        }
    }
    assert_eq!(used.len(), 4, "BODY, LABEL, CODE markers and the SMALL face, no more: {used:?}");
    assert!(!used.is_empty(), "found no fonts: is the scan looking in the right place?");
    for name in &used {
        let font = known(name).unwrap_or_else(|| panic!("{name}: unknown font, measure it and add it to this test"));
        let cap = cap_height(font);
        assert!(cap <= PRIME_CAP_PX, "{name}: capitals are {cap} px, taller than the Prime's {PRIME_CAP_PX} px");
    }
}

#[test]
fn the_measurement_works() {
    // Sanity check on the method itself: the 6×10 font's capitals are 7 px.
    assert_eq!(cap_height(&FONT_6X10), 7);
    assert!(cap_height(&embedded_graphics::mono_font::ascii::FONT_10X20) > PRIME_CAP_PX, "a big font must fail");
}

#[test]
fn prisme_sans_is_no_larger_than_the_prime() {
    let mut fb = Framebuffer::new();
    prisme_ui::font::draw(&mut fb, "E", 10, 10, Rgb565::WHITE);
    let cap = (0..40).filter(|&y| (0..40).any(|x| fb.pixel(x, y) == Some(Rgb565::WHITE))).count() as u32;
    assert_eq!(cap, 7);
    assert!(cap <= PRIME_CAP_PX);
}
