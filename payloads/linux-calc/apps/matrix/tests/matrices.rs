use prisme_matrix::Matrices;
use prisme_sdk::prelude::*;
use prisme_sdk::testing::Harness;
use prisme_sdk::ui::data::Matrix;

fn type_text(h: &mut Harness<Matrices>, s: &str) {
    for c in s.chars() {
        let k = match c {
            '0' => Key::D0,
            '1' => Key::D1,
            '2' => Key::D2,
            '3' => Key::D3,
            '4' => Key::D4,
            '5' => Key::D5,
            '6' => Key::D6,
            '7' => Key::D7,
            '8' => Key::D8,
            '9' => Key::D9,
            '.' => Key::Dot,
            '+' => Key::Plus,
            '-' => Key::Minus,
            '*' => Key::Multiply,
            '/' => Key::Divide,
            '\n' => Key::Enter,
            _ => panic!("no key for {c:?}"),
        };
        h.press(k);
    }
}

#[test]
fn typing_fills_a_matrix_row_by_row() {
    let mut h = Harness::new(Matrices::new());
    h.press(Key::D1); // edit M1
    assert_eq!(h.app.cursor(), Some((0, 0)));
    // The first row grows as you type along it.
    type_text(&mut h, "1\n2\n3\n");
    assert_eq!(h.sys.matrices[1], Matrix::from_rows(&[&[1.0, 2.0, 3.0]]));
    assert_eq!(h.app.cursor(), Some((0, 3)));
    // On the next row it wraps at the last column, and grows a row past the bottom.
    h.keys(&[Key::Down, Key::Left, Key::Left, Key::Left]);
    type_text(&mut h, "4\n5\n6\n7\n");
    assert_eq!(h.sys.matrices[1], Matrix::from_rows(&[&[1.0, 2.0, 3.0], &[4.0, 5.0, 6.0], &[7.0, 0.0, 0.0]]));
    assert_eq!(h.app.cursor(), Some((2, 1)));
    // An expression with a Home variable (typed through the Toolbox).
    h.sys.vars[0] = Some(10.0);
    h.app.insert("A/4");
    assert!(h.app.editing());
    h.press(Key::Enter);
    assert_eq!(h.sys.matrices[1].get(2, 1), Some(2.5));
    h.press(Key::Right);
    h.golden("tests/golden/matrix-editor.png");
    // Esc goes back to the catalog, which shows the size.
    h.press(Key::Esc);
    assert_eq!(h.app.cursor(), None);
    h.golden("tests/golden/matrix-catalog.png");
    h.press(Key::Esc);
    assert!(h.exited());
}

#[test]
fn going_down_and_editing_rows_and_columns() {
    let mut h = Harness::new(Matrices::new());
    h.press(Key::Enter); // M0
    h.tap_softkey("go →");
    assert_eq!(h.softkeys()[3], "go down");
    type_text(&mut h, "1\n2\n");
    assert_eq!(h.sys.matrices[0], Matrix::from_rows(&[&[1.0], &[2.0]]));
    // Insert a column before the cursor's, then delete the first row.
    h.keys(&[Key::Up, Key::Up]);
    h.tap_softkey("ins");
    h.press(Key::D2); // the menu's second item: Column
    assert_eq!(h.sys.matrices[0], Matrix::from_rows(&[&[0.0, 1.0], &[0.0, 2.0]]));
    h.tap_softkey("del");
    h.press(Key::Enter); // Row
    assert_eq!(h.sys.matrices[0], Matrix::from_rows(&[&[0.0, 2.0]]));
    // Enter on a cell edits it; Del puts it back to 0.
    h.press(Key::Right);
    h.press(Key::Enter);
    assert!(h.app.editing());
    h.press(Key::Esc);
    h.press(Key::Backspace);
    assert_eq!(h.sys.matrices[0].get(0, 1), Some(0.0));
    // Errors keep the entry, and say why.
    h.app.insert("1+");
    h.press(Key::Enter);
    assert!(h.app.editing());
    assert!(h.app.help(&h.sys).unwrap().contains("Syntax"));
    // Shift+Esc clears the matrix.
    h.press(Key::Esc);
    h.app.clear(&mut h.sys);
    assert!(h.sys.matrices[0].is_empty());
}

#[test]
fn lists_are_columns() {
    let mut h = Harness::new(Matrices::new()).dark();
    h.tap_softkey("lists");
    assert!(h.app.showing_lists());
    h.press(Key::D2);
    type_text(&mut h, "3\n1\n2\n");
    assert_eq!(h.sys.lists[2], vec![3.0, 1.0, 2.0]);
    h.tap_softkey("sort");
    h.press(Key::Enter); // ascending
    assert_eq!(h.sys.lists[2], vec![1.0, 2.0, 3.0]);
    h.press(Key::Up);
    h.press(Key::Backspace); // deletes the item
    assert_eq!(h.sys.lists[2], vec![1.0, 2.0]);
    h.press(Key::Up);
    h.tap_softkey("ins");
    assert_eq!(h.sys.lists[2], vec![1.0, 0.0, 2.0]);
    type_text(&mut h, "1.5\n");
    assert_eq!(h.sys.lists[2], vec![1.0, 1.5, 2.0]);
    h.golden("tests/golden/list-editor-dark.png");
    h.tap_softkey("back");
    h.golden("tests/golden/list-catalog-dark.png");
    // Del in the catalog clears it.
    h.press(Key::Backspace);
    assert!(h.sys.lists[2].is_empty());
}

#[test]
fn big_values_and_taps() {
    let mut h = Harness::new(Matrices::new());
    h.sys.matrices[3] = Matrix::from_rows(&[&[123456789.0, -0.000012345], &[1.0 / 3.0, 7.0]]);
    // Tap M3's line twice: choose, then edit.
    let y = (TOP + 2 + 3 * ROW + 4) as u16;
    h.tap(30, y);
    assert_eq!(h.app.cursor(), None);
    h.tap(30, y);
    assert_eq!(h.app.cursor(), Some((0, 0)));
    h.press(Key::Down);
    h.golden("tests/golden/matrix-big-values.png");
}

#[test]
fn a_tap_on_the_line_being_typed_puts_the_cursor_there() {
    let mut h = Harness::new(Matrices::new());
    h.press(Key::D1); // edit M1
    type_text(&mut h, "12");
    // After the "M1(1,1)=" prefix, between the 1 and the 2.
    let x = 6 + font::advance("M1(1,1)=") + 4 + font::advance("1");
    let y = BOTTOM - prisme_sdk::ui::HELP_H - ROW - 1 + 3;
    assert_eq!(h.tap(x as u16, y as u16), AppAction::Redraw);
    type_text(&mut h, "5\n");
    assert_eq!(h.sys.matrices[1].get(0, 0), Some(152.0));
}
