//! Every character the UI can show has a glyph in Prisme Sans.
//!
//! Scans the string and character literals of every Rust file in the tree and fails on a
//! non-ASCII character that Prisme Sans does not draw (it would show as a dotted box). Add the
//! glyph in `tools/font/prisme_sans.py` and regenerate, rather than avoiding the character.

use std::path::{Path, PathBuf};

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() && !p.ends_with("target") {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs")
            && !p.ends_with("prisme_sans.rs")
            && !p.ends_with("glyph_coverage.rs")
        {
            out.push(p);
        }
    }
}

/// The non-ASCII characters inside "…" and '…' literals of `line` (comments skipped).
fn literal_chars(line: &str) -> Vec<char> {
    let t = line.trim_start();
    if t.starts_with("//") {
        return Vec::new();
    }
    let mut out = Vec::new();
    let cs: Vec<char> = line.chars().collect();
    let mut in_str = false;
    let mut i = 0;
    while i < cs.len() {
        let c = cs[i];
        if in_str {
            match c {
                '\\' => i += 1,
                '"' => in_str = false,
                c if !c.is_ascii() => out.push(c),
                _ => {}
            }
        } else if c == '"' {
            in_str = true;
        } else if c == '/' && cs.get(i + 1) == Some(&'/') {
            break;
        } else if c == '\'' && cs.get(i + 2) == Some(&'\'') && !cs[i + 1].is_ascii() {
            out.push(cs[i + 1]);
            i += 2;
        }
        i += 1;
    }
    out
}

#[test]
fn every_ui_character_has_a_glyph() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    for d in ["crates", "payloads", "templates"] {
        rust_files(&root.join(d), &mut files);
    }
    assert!(files.len() > 50, "found too few sources: is the scan looking in the right place?");
    let mut seen = std::collections::BTreeSet::new();
    let mut missing = Vec::new();
    for f in &files {
        let src = std::fs::read_to_string(f).unwrap();
        for (n, line) in src.lines().enumerate() {
            for c in literal_chars(line) {
                seen.insert(c);
                if !prisme_ui::font::has_glyph(c) {
                    missing.push(format!("{}:{}: {c} (U+{:04X})", f.display(), n + 1, c as u32));
                }
            }
        }
    }
    assert!(seen.contains(&'π') && seen.contains(&'Σ'), "the scan found the maths symbols: {seen:?}");
    assert!(missing.is_empty(), "characters without a Prisme Sans glyph:\n{}", missing.join("\n"));
}

#[test]
fn the_scan_reads_literals_only() {
    assert_eq!(literal_chars(r#"let s = "é→"; // ü"#), vec!['é', '→']);
    assert_eq!(literal_chars("    // \"ü\""), Vec::<char>::new());
    assert_eq!(literal_chars("let c = 'π';"), vec!['π']);
    assert_eq!(literal_chars(r#"f("a\"ö")"#), vec!['ö']);
}
