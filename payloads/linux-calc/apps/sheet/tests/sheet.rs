use prisme_sdk::prelude::*;
use prisme_sdk::testing::Harness;
use prisme_sdk::ui::data::Matrix;
use prisme_sheet::cell::{Pos, Range};
use prisme_sheet::chart::Kind;
use prisme_sheet::formula::{CellErr, Value};
use prisme_sheet::{SheetApp, FILE};

fn app() -> Harness<SheetApp> {
    Harness::new(SheetApp::new(prisme_sdk::fs::shared()))
}

/// Type `s` with the G2 keys, each character from nothing pending; `\n` is Enter, `)` the
/// arrow that steps over the bracket typed with `(`.
fn type_in(h: &mut Harness<SheetApp>, s: &str) {
    for c in s.chars() {
        let keys = if c == '\n' { vec![Key::Enter] } else { Key::for_char(c) };
        assert!(!keys.is_empty(), "no keys for {c:?}");
        h.keys(&keys);
    }
}

fn p(s: &str) -> Pos {
    Pos::parse(s).unwrap()
}

fn value(h: &Harness<SheetApp>, at: &str) -> Value {
    h.app.sheet().value(p(at))
}

/// x, y and two formulas, as typed into a fresh sheet.
fn sample(h: &mut Harness<SheetApp>) {
    let text = "x\ty\tTotal\n1\t=A2^2\t=SUM(B2:B6)\n2\t\t=1/0\n3\n4\n5\n";
    h.app.paste_text(text, &h.sys);
    // Fill B2 down to B6.
    h.keys(&[Key::Esc, Key::Down, Key::Right]);
    for _ in 0..4 {
        h.keys(&[Key::Shift, Key::Down]);
    }
    h.tap_softkey("cells");
    h.press(Key::D1); // Fill down
}

#[test]
fn typing_values_and_formulas() {
    let mut h = app();
    // Enter stores and goes down.
    type_in(&mut h, "1\n2\n3\n");
    assert_eq!(h.app.selection().cursor, p("A4"));
    h.keys(&[Key::Up, Key::Up, Key::Up, Key::Right]);
    // =SUM( then the arrows point: ← A1, Shift+↓↓ A1:A3; the bracket key steps over ")".
    type_in(&mut h, "=SUM(");
    h.press(Key::Left);
    assert_eq!(h.app.entry(), "=SUM(A1)");
    h.keys(&[Key::Shift, Key::Down, Key::Shift, Key::Down]);
    assert_eq!(h.app.entry(), "=SUM(A1:A3)");
    h.press(Key::Paren);
    type_in(&mut h, "*2\n");
    assert_eq!(h.app.sheet().src(p("B1")), "=SUM(A1:A3)*2");
    assert_eq!(value(&h, "B1"), Value::Num(12.0));
    // A change flows on.
    h.keys(&[Key::Up, Key::Left, Key::Up]);
    assert_eq!(h.app.selection().cursor, p("A1"));
    type_in(&mut h, "10\n");
    assert_eq!(value(&h, "B1"), Value::Num(30.0));
    // A calculation without "=" is a formula; a word is a text.
    type_in(&mut h, "2pi\n");
    assert_eq!(h.app.sheet().src(p("A2")), "=2pi");
    h.app.insert("Mass");
    h.press(Key::Enter);
    assert_eq!(value(&h, "A3"), Value::Text("Mass".into()));
    let b1 = value(&h, "B1").number().unwrap();
    assert!((b1 - (10.0 + 2.0 * core::f64::consts::PI) * 2.0).abs() < 1e-12, "a text in a range is left out");
}

#[test]
fn the_bracket_key_closes_an_open_bracket() {
    let mut h = app();
    // =(1), the bracket key steps over the ) (→ would point at a cell), Backspace deletes it,
    // then the key again: the open ( is closed, not a new pair.
    type_in(&mut h, "=(1");
    h.press(Key::Paren);
    assert_eq!(h.app.entry(), "=(1)");
    h.keys(&[Key::Backspace, Key::Paren]);
    assert_eq!(h.app.entry(), "=(1)", "closed, not =(1()");
    h.keys(&[Key::Backspace, Key::Backspace, Key::Backspace]);
    type_in(&mut h, "(1+2");
    h.press(Key::Paren);
    type_in(&mut h, "*3\n");
    assert_eq!(h.app.sheet().src(p("A1")), "=(1+2)*3");
    assert_eq!(value(&h, "A1"), Value::Num(9.0));
}

#[test]
fn errors_cycles_and_a_bad_formula() {
    let mut h = app();
    type_in(&mut h, "=A1+1\n");
    assert_eq!(value(&h, "A1"), Value::Err(CellErr::Cycle));
    h.press(Key::Up);
    assert!(h.app.help(&h.sys).unwrap().contains("depends on itself"));
    // A formula that cannot be read stays open, saying where.
    h.press(Key::Down);
    type_in(&mut h, "=2+\n");
    assert!(h.app.editing());
    assert!(h.app.note().unwrap().contains("Syntax"));
    h.press(Key::Esc);
    assert!(!h.app.editing());
    assert_eq!(value(&h, "A2"), Value::Err(CellErr::Syntax), "kept, as typed");
    // Backspace empties; Esc leaves.
    h.press(Key::Backspace);
    assert_eq!(value(&h, "A2"), Value::Empty);
    h.press(Key::Esc);
    assert!(h.exited());
}

#[test]
fn the_grid_and_a_selection() {
    let mut h = app();
    sample(&mut h);
    assert_eq!(h.app.sheet().src(p("B6")), "=A6^2");
    assert_eq!(value(&h, "C2"), Value::Num(55.0));
    assert_eq!(h.app.help(&h.sys).unwrap(), "n 5   sum 55   mean 11");
    h.golden("tests/golden/sheet-grid.png");
    // Formats and widths.
    h.tap_softkey("format");
    h.press(Key::D4); // Fixed 2
    assert_eq!(h.app.sheet().shown(p("B3"), &h.sys), "4.00");
    h.press(Key::Esc);
    h.keys(&[Key::Right]);
    h.tap_softkey("format");
    h.press(Key::D0); // Wider column (the 10th line)
    assert!(h.app.sheet().width(2) > 46);
}

#[test]
fn rows_and_columns() {
    let mut h = app();
    sample(&mut h);
    h.press(Key::Esc); // one cell again: B6
    h.keys(&[Key::Up, Key::Up]); // B4
    h.tap_softkey("cells");
    h.press(Key::D7); // Insert row above
    assert_eq!(h.app.sheet().src(p("C2")), "=SUM(B2:B7)");
    assert_eq!(value(&h, "C2"), Value::Num(55.0));
    h.tap_softkey("cells");
    h.press(Key::D9); // Delete row
    h.tap_softkey("cells");
    h.press(Key::D9); // and row 4 (3, 9)
    assert_eq!(value(&h, "C2"), Value::Num(55.0 - 9.0));
    h.tap_softkey("cells");
    h.press(Key::D0); // Delete column B
    assert_eq!(h.app.sheet().src(p("B2")), "=SUM(#REF!)");
    // Copy and paste move references; cut keeps them.
    h.keys(&[Key::Up, Key::Up, Key::Left]); // A2
    h.keys(&[Key::Shift, Key::View]);
    h.press(Key::Right);
    h.press(Key::Right);
    h.tap_softkey("cells");
    h.press(Key::D5); // Paste
    assert_eq!(h.app.sheet().src(p("C2")), "1");
}

#[test]
fn lists_and_matrices_go_both_ways() {
    let mut h = app();
    sample(&mut h); // B2:B6 selected
    h.tap_softkey("data");
    h.press(Key::D1); // to a list...
    h.press(Key::D2); // L1
    assert_eq!(h.sys.lists[1], vec![1.0, 4.0, 9.0, 16.0, 25.0]);
    assert!(h.app.note().unwrap().contains("L1"));
    // One cell: the filled part of its column (the heading left out).
    h.press(Key::Esc);
    h.keys(&[Key::Left]);
    h.tap_softkey("data");
    h.keys(&[Key::D1, Key::D3]);
    assert_eq!(h.sys.lists[2], vec![1.0, 2.0, 3.0, 4.0, 5.0]);
    // A2:B3 to M1.
    h.keys(&[Key::Up, Key::Up, Key::Up, Key::Up, Key::Shift, Key::Down, Key::Shift, Key::Right]);
    h.tap_softkey("data");
    h.keys(&[Key::D2, Key::D2]);
    assert_eq!(h.sys.matrices[1], Matrix::from_rows(&[&[1.0, 1.0], &[2.0, 4.0]]));
    // And back: L3 and M2 into the cells.
    h.sys.lists[3] = vec![7.0, 8.0];
    h.sys.matrices[2] = Matrix::from_rows(&[&[1.0, 2.0, 3.0]]);
    h.press(Key::Esc);
    h.keys(&[Key::Right, Key::Right, Key::Right]); // E3
    h.tap_softkey("data");
    h.keys(&[Key::D3, Key::D4]);
    assert_eq!(value(&h, "E4"), Value::Num(8.0));
    h.keys(&[Key::Esc, Key::Down, Key::Down]); // E5
    h.tap_softkey("data");
    h.keys(&[Key::D4, Key::D3]);
    assert_eq!(value(&h, "G5"), Value::Num(3.0));
    // Formulas read the lists, and follow them when another app changes one.
    h.keys(&[Key::Esc, Key::Down]); // E6
    h.app.insert("=L3(1)*A");
    h.press(Key::Enter);
    assert_eq!(value(&h, "E6"), Value::Err(CellErr::Name), "A is not set");
    h.sys.vars[0] = Some(2.0);
    h.sys.lists[3][0] = 10.0;
    h.tick();
    assert_eq!(value(&h, "E6"), Value::Num(20.0));
}

#[test]
fn the_sheet_is_kept_in_its_file() {
    let fs = prisme_sdk::fs::shared();
    let mut h = Harness::new(SheetApp::new(fs.clone()));
    h.sys.angle = Angle::Deg;
    type_in(&mut h, "=asin(1)\n");
    type_in(&mut h, "=A1*2\n");
    let text = fs.borrow().read(FILE).unwrap();
    assert!(text.contains("c A1 =asin(1)"), "{text}");
    // A new app reads it, and works it out in the angle mode at the first event.
    let mut h2 = Harness::new(SheetApp::new(fs.clone()));
    h2.sys.angle = Angle::Deg;
    h2.tick();
    assert_eq!(value(&h2, "A2"), Value::Num(180.0));
    // CSV for other programs.
    h2.tap_softkey("data");
    h2.press(Key::D5);
    assert_eq!(fs.borrow().read("/home/user/sheet.csv").unwrap(), "90\n180\n");
    // Shift+Esc empties it, file included.
    h2.app.clear(&mut h2.sys);
    assert!(h2.app.sheet().is_empty());
    assert_eq!(fs.borrow().read(FILE).unwrap(), "pr1sme-sheet 1\n");
}

#[test]
fn charts_of_a_selection() {
    let mut h = app();
    sample(&mut h);
    // A1:B6, with the headings: the Plot key.
    h.keys(&[Key::Esc, Key::Up, Key::Up, Key::Up, Key::Up, Key::Up]);
    h.keys(&[Key::Left]);
    for k in [Key::Down, Key::Down, Key::Down, Key::Down, Key::Down, Key::Right] {
        h.keys(&[Key::Shift, k]);
    }
    assert_eq!(h.app.selection().range(), Range::parse("A1:B6").unwrap());
    h.press(Key::Plot);
    let c = h.app.chart().expect("a chart");
    assert_eq!(c.series[0].name, "y");
    assert_eq!(c.series[0].pts.len(), 5);
    assert!(!h.app.softkeys_shown(), "full screen, Menu shows the soft keys");
    h.press(Key::Menu);
    h.tap_softkey("points"); // → lines
    h.tap_softkey("hide");
    h.keys(&[Key::Enter, Key::Right, Key::Right]);
    assert_eq!(h.app.chart().unwrap().traced(), Some((0, 3.0, 9.0)));
    h.golden("tests/golden/sheet-chart-lines.png");
    h.keys(&[Key::Esc, Key::Esc]);
    assert!(h.app.chart().is_none());
    // Bars, in the dark theme, from the soft key.
    h.sys.theme = DARK;
    h.tap_softkey("chart");
    h.press(Key::Menu);
    h.tap_softkey("lines");
    assert_eq!(h.app.chart().unwrap().kind, Kind::Bar);
    h.golden("tests/golden/sheet-chart-bars-dark.png");
    h.tap_softkey("cells");
    assert!(h.app.chart().is_none());
    // Nothing to plot: said, no chart.
    h.keys(&[Key::Esc, Key::Right, Key::Right, Key::Right, Key::Plot]);
    assert!(h.app.chart().is_none());
    assert!(h.app.note().unwrap().contains("No numbers"));
}

#[test]
fn pointing_and_the_function_menu_in_the_dark() {
    let mut h = app().dark();
    sample(&mut h);
    h.keys(&[Key::Esc, Key::Right]); // C6
    type_in(&mut h, "=");
    h.tap_softkey("fn");
    h.press(Key::D2); // AVERAGE(
    h.keys(&[Key::Left, Key::Up, Key::Up, Key::Up]); // B3
    h.keys(&[Key::Shift, Key::Down, Key::Shift, Key::Down]);
    assert_eq!(h.app.entry(), "=AVERAGE(B3:B5)");
    h.golden("tests/golden/sheet-pointing-dark.png");
    h.tap_softkey("ok");
    assert_eq!(value(&h, "C6"), Value::Num((4.0 + 9.0 + 16.0) / 3.0));
    // Tap a cell to choose it, again to edit it.
    let (x, y) = (18 + 46 + 10, 14 + 9 + 11 * 2 + 4);
    h.tap(x, y);
    assert_eq!(h.app.selection().cursor, p("B3"));
    h.tap(x, y);
    assert!(h.app.editing());
    assert_eq!(h.app.entry(), "=A3^2");
}

/// The shared clipboard (prisme_sdk::ui::clipboard), as the launcher drives it: Shift+View
/// copies the values as text, Shift+Menu pastes the cells themselves back, or another app's
/// text typed in from the cursor; while a cell is typed, its line.
#[test]
fn the_shared_clipboard() {
    let mut h = app();
    // Nothing anywhere: Shift+Menu does nothing.
    h.keys(&[Key::Shift, Key::Menu]);
    assert_eq!(h.app.sheet().src(p("A1")), "");
    // Text from Calc: a calculation becomes a formula; a tab and a line break spread it.
    h.sys.clipboard = "1+2".into();
    h.keys(&[Key::Shift, Key::Menu]);
    assert_eq!(value(&h, "A1"), Value::Num(3.0));
    h.press(Key::Down);
    h.sys.clipboard = "4\t5\n6\t7\n".into();
    h.keys(&[Key::Shift, Key::Menu]);
    assert_eq!((value(&h, "B2"), value(&h, "B3")), (Value::Num(5.0), Value::Num(7.0)));
    // The pasted cells are selected: Shift+View gives their values to the other apps.
    h.keys(&[Key::Shift, Key::View]);
    assert_eq!(h.sys.clipboard, "4\t5\n6\t7\n");
    // A formula copied and pasted here moves its references.
    h.keys(&[Key::Esc, Key::Up, Key::Right]); // B1
    h.app.paste_text("=A1*2", &h.sys);
    h.keys(&[Key::Shift, Key::View, Key::Right, Key::Shift, Key::Menu]);
    assert_eq!(h.app.sheet().src(p("C1")), "=B1*2");
    // Cut: the clipboard has the values, the cells are empty.
    h.keys(&[Key::Left, Key::Shift, Key::Help]);
    assert_eq!((h.sys.clipboard.as_str(), h.app.sheet().src(p("B1"))), ("6\n", ""));
    // Typing a cell: the clipboard works on its line.
    h.sys.clipboard = "40".into();
    type_in(&mut h, "=2+");
    h.keys(&[Key::Shift, Key::Menu]);
    assert_eq!(h.app.entry(), "=2+40");
    h.keys(&[Key::Shift, Key::Left, Key::Left, Key::Shift, Key::Help]);
    assert_eq!((h.app.entry(), h.sys.clipboard.as_str()), ("=2+", "40"));
}

/// Exam mode drops the cells copied before it, as the launcher empties the shared clipboard.
#[test]
fn exam_mode_drops_the_cells_copied() {
    let mut h = app();
    h.app.paste_text("8", &h.sys);
    h.keys(&[Key::Shift, Key::View]);
    h.sys.clipboard.clear(); // the launcher, as the exam starts
    h.sys.exam = true;
    h.keys(&[Key::Right, Key::Shift, Key::Menu]);
    assert_eq!(h.app.sheet().src(p("B1")), "", "nothing from before the exam");
}

/// Shift lasts one key: Shift+arrow starts a range and plain arrows go on growing it, as in
/// every text entry, until Esc (back to one cell), Enter (the range stays) or a command on it.
#[test]
fn shift_arrow_then_arrows_grow_the_range() {
    let mut h = app();
    h.keys(&[Key::Shift, Key::Right, Key::Right, Key::Right]);
    assert!(h.app.selecting());
    assert_eq!(h.app.selection().range(), Range::parse("A1:D1").unwrap());
    h.keys(&[Key::Down, Key::Left]);
    assert_eq!(h.app.selection().range(), Range::parse("A1:C2").unwrap());
    // Esc ends it: one cell, where the arrows went; the arrows move again.
    h.press(Key::Esc);
    assert!(!h.app.selecting());
    assert_eq!(h.app.selection().range(), Range::parse("C2").unwrap());
    h.press(Key::Right);
    assert_eq!(h.app.selection().range(), Range::parse("D2").unwrap());
    // Enter ends it and keeps the range; the next arrow moves.
    h.keys(&[Key::Shift, Key::Down, Key::Down, Key::Enter]);
    assert!(!h.app.selecting() && !h.app.editing());
    assert_eq!(h.app.selection().range(), Range::parse("D2:D4").unwrap());
    h.press(Key::Up);
    assert_eq!(h.app.selection().range(), Range::parse("D3").unwrap());
    // A command on it (Backspace, the menus, the clipboard) ends it too.
    h.app.paste_text("1\n2\n3\n", &h.sys);
    h.keys(&[Key::Esc, Key::Shift, Key::Down, Key::Down, Key::Shift, Key::View]);
    assert_eq!(h.sys.clipboard, "1\n2\n3\n");
    assert!(!h.app.selecting());
    // Typing in a range being grown types in the cursor cell, one cell again.
    h.keys(&[Key::Shift, Key::Right]);
    type_in(&mut h, "9");
    assert!(h.app.editing() && !h.app.selecting());
    assert_eq!(h.app.selection().range(), Range::parse("E5").unwrap());
}

/// While typing a formula, Shift+arrow makes the pointed cell a range and plain arrows grow it;
/// Esc stops growing it (a second Esc cancels).
#[test]
fn pointing_a_range_with_the_arrows_alone() {
    let mut h = app();
    h.press(Key::Right); // B1
    type_in(&mut h, "=SUM(");
    h.keys(&[Key::Shift, Key::Left, Key::Down, Key::Down]);
    assert_eq!(h.app.entry(), "=SUM(A1:A3)");
    assert!(h.app.help(&h.sys).unwrap().starts_with("Arrows grow the range"));
    h.press(Key::Esc);
    assert!(h.app.editing());
    h.press(Key::Down);
    assert_eq!(h.app.entry(), "=SUM(A4)", "one cell pointed again");
    h.press(Key::Esc);
    assert!(!h.app.editing());
}

/// Shift+Menu over a range: one cell copied fills every cell (relative references move for
/// each, `$` parts stay); one value from another app goes in every cell as it is; a block
/// tiles a range that is a multiple of it, else goes once at the top-left.
#[test]
fn pasting_over_a_range_fills_it() {
    let mut h = app();
    h.app.paste_text("1\n2\n3\n4\n5\n", &h.sys);
    h.press(Key::Esc);
    // A value, copied, into B1:B3.
    h.keys(&[Key::Right]);
    type_in(&mut h, "7\n");
    h.keys(&[Key::Up, Key::Shift, Key::View]);
    h.keys(&[Key::Shift, Key::Down, Key::Down, Key::Shift, Key::Menu]);
    for c in ["B1", "B2", "B3"] {
        assert_eq!(value(&h, c), Value::Num(7.0), "{c}");
    }
    assert_eq!(h.app.selection().range(), Range::parse("B1:B3").unwrap(), "still selected");
    // A relative formula: its references move for each cell.
    h.keys(&[Key::Esc, Key::Right, Key::Up, Key::Up]); // C1
    type_in(&mut h, "=A1*10\n");
    h.keys(&[Key::Up, Key::Shift, Key::View, Key::Down]);
    h.keys(&[Key::Shift, Key::Down, Key::Down, Key::Down, Key::Shift, Key::Menu]);
    assert_eq!(h.app.sheet().src(p("C5")), "=A5*10");
    assert_eq!(value(&h, "C4"), Value::Num(40.0));
    // An absolute reference stays.
    h.keys(&[Key::Esc, Key::Right, Key::Up, Key::Up, Key::Up, Key::Up]); // D1
    h.app.paste_text("=$A$2+A1", &h.sys);
    h.keys(&[Key::Shift, Key::View, Key::Down]);
    h.keys(&[Key::Shift, Key::Down, Key::Shift, Key::Menu]);
    assert_eq!(h.app.sheet().src(p("D3")), "=$A$2+A3");
    assert_eq!(value(&h, "D3"), Value::Num(5.0));
    // Text from another app: the same in every cell.
    h.sys.clipboard = "6*7".into();
    h.keys(&[Key::Esc, Key::Right, Key::Shift, Key::Down, Key::Shift, Key::Menu]); // E3:E4
    assert_eq!(h.app.sheet().src(p("E4")), h.app.sheet().src(p("E3")));
    assert_eq!(value(&h, "E4"), Value::Num(42.0));
    // A block tiles F1:I1 (a multiple of it), and goes once into G2:I2 (not one).
    h.sys.clipboard = "1\t2\n".into();
    h.keys(&[Key::Esc, Key::Up, Key::Up, Key::Up, Key::Right]); // F1
    h.keys(&[Key::Shift, Key::Right, Key::Right, Key::Right, Key::Shift, Key::Menu]);
    let row: Vec<Value> = ["F1", "G1", "H1", "I1"].iter().map(|c| value(&h, c)).collect();
    assert_eq!(row, [1.0, 2.0, 1.0, 2.0].map(Value::Num));
    h.sys.clipboard = "5\t6\n".into();
    h.keys(&[Key::Esc, Key::Down, Key::Shift, Key::Left, Key::Left, Key::Shift, Key::Menu]); // G2:I2
    assert_eq!((value(&h, "G2"), value(&h, "H2"), value(&h, "I2")), (Value::Num(5.0), Value::Num(6.0), Value::Empty));
    assert_eq!(h.app.selection().range(), Range::parse("G2:H2").unwrap(), "the cells pasted");
}
