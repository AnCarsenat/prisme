use prisme_graph::{Axes, Graph, View, Window};
use prisme_hal::{Event, Key};
use prisme_ui::{Angle, App, AppAction, System};

fn press(g: &mut Graph, s: &mut System, keys: &[Key]) {
    for &k in keys {
        g.handle(Event::Key { key: k, pressed: true }, s);
    }
}

#[test]
fn opens_on_the_plot_with_two_example_functions() {
    let g = Graph::new();
    assert_eq!(g.view(), View::Plot);
    assert_eq!(g.function(0), "sin(x)");
    assert_eq!(g.function(1), "x^2/5-1");
}

#[test]
fn view_keys_like_the_prime() {
    let (mut g, mut s) = (Graph::new(), System::default());
    press(&mut g, &mut s, &[Key::Symb]);
    assert_eq!(g.view(), View::Symb);
    press(&mut g, &mut s, &[Key::Num]);
    assert_eq!(g.view(), View::Num);
    press(&mut g, &mut s, &[Key::Plot]);
    assert_eq!(g.view(), View::Plot);
}

#[test]
fn editing_a_function_in_symb() {
    let (mut g, mut s) = (Graph::new(), System::default());
    press(&mut g, &mut s, &[Key::Symb, Key::Down, Key::Down, Key::Enter]);
    // While editing, Plot/Num type nothing and do not switch views.
    press(&mut g, &mut s, &[Key::D2, Key::Xttn, Key::Plus, Key::D1, Key::Enter]);
    assert_eq!(g.function(2), "2x+1");
    assert_eq!(g.value(2, 3.0, &s), Some(7.0));
}

#[test]
fn trace_follows_the_curve_and_esc_leaves_it_first() {
    let (mut g, mut s) = (Graph::new(), System::default());
    press(&mut g, &mut s, &[Key::Enter]);
    let (f, x) = g.traced().unwrap();
    assert_eq!((f, x), (0, 0.0), "starts on F1 at x = 0");
    press(&mut g, &mut s, &[Key::Right, Key::Right]);
    let (_, x2) = g.traced().unwrap();
    let dx = (Window::default().xmax - Window::default().xmin) / 320.0;
    assert!((x2 - 2.0 * dx).abs() < 1e-12, "one pixel per key");
    press(&mut g, &mut s, &[Key::Down]);
    assert_eq!(g.traced().unwrap().0, 1, "down switches to the next curve");
    assert_eq!(g.handle(Event::Key { key: Key::Esc, pressed: true }, &mut s), AppAction::Redraw);
    assert!(g.traced().is_none());
    assert_eq!(g.handle(Event::Key { key: Key::Esc, pressed: true }, &mut s), AppAction::Exit);
}

#[test]
fn the_angle_mode_applies() {
    let g = Graph::new();
    let deg = System { angle: Angle::Deg, ..System::default() };
    assert!((g.value(0, 90.0, &deg).unwrap() - 1.0).abs() < 1e-12);
    assert!((g.value(0, core::f64::consts::FRAC_PI_2, &System::default()).unwrap() - 1.0).abs() < 1e-12);
}

#[test]
fn table_steps_and_values() {
    let (mut g, mut s) = (Graph::new(), System::default());
    press(&mut g, &mut s, &[Key::Num, Key::Plus]);
    let rows = g.table(3, &s);
    assert_eq!(rows[2].0, 4.0, "step doubled to 2");
    assert_eq!(rows[2].1[1], Some(16.0 / 5.0 - 1.0));
}

#[test]
fn zoom_keys() {
    let (mut g, mut s) = (Graph::new(), System::default());
    press(&mut g, &mut s, &[Key::Plus]);
    assert_eq!((g.win.xmin, g.win.xmax), (-5.0, 5.0));
    press(&mut g, &mut s, &[Key::Minus, Key::Minus]);
    assert_eq!((g.win.xmin, g.win.xmax), (-20.0, 20.0));
}

/// A pinch step: fingers `spread` apart (horizontally, vertically), distance × `milli`/1000.
fn pinch(x: u16, y: u16, milli: u16, spread: (u16, u16)) -> Event {
    Event::Pinch { x, y, scale_milli: milli, spread, change: (0, 0) }
}

fn x_span(w: &Window) -> f64 {
    w.xmax - w.xmin
}

fn y_span(w: &Window) -> f64 {
    w.ymax - w.ymin
}

fn mid(w: &Window) -> (f64, f64) {
    ((w.xmin + w.xmax) / 2.0, (w.ymin + w.ymax) / 2.0)
}

/// The zoom-axes soft key cycles auto → x&y → x → y; + and − follow it, around the middle.
#[test]
fn plus_and_minus_zoom_the_chosen_axes() {
    let (mut g, mut s) = (Graph::new(), System::default());
    let w0 = Window::default();
    assert_eq!(g.zoom_axes(), Axes::Auto);
    assert_eq!(g.softkeys(&s)[1], "zoom auto");
    for (axes, label, kx, ky) in [
        (Axes::Auto, "zoom auto", 0.5, 0.5),
        (Axes::Both, "zoom x&y", 0.5, 0.5),
        (Axes::X, "zoom x", 0.5, 1.0),
        (Axes::Y, "zoom y", 1.0, 0.5),
    ] {
        g.win = w0;
        assert_eq!((g.zoom_axes(), g.softkeys(&s)[1]), (axes, label));
        press(&mut g, &mut s, &[Key::Plus]);
        assert!((x_span(&g.win) - x_span(&w0) * kx).abs() < 1e-12, "{label}: x in");
        assert!((y_span(&g.win) - y_span(&w0) * ky).abs() < 1e-12, "{label}: y in");
        assert_eq!(mid(&g.win), mid(&w0), "{label}: the middle stays");
        press(&mut g, &mut s, &[Key::Minus, Key::Minus]);
        assert!((x_span(&g.win) - x_span(&w0) / kx).abs() < 1e-12, "{label}: x out");
        assert!((y_span(&g.win) - y_span(&w0) / ky).abs() < 1e-12, "{label}: y out");
        g.softkey(1, &mut s);
    }
    assert_eq!(g.zoom_axes(), Axes::Auto, "and round again");
}

/// The Zoom soft key opens the HP-like Zoom menu: in, out, x in/out, y in/out, square, axes.
#[test]
fn the_zoom_menu() {
    let (mut g, mut s) = (Graph::new(), System::default());
    let w0 = Window::default();
    let zoom = |g: &mut Graph, s: &mut System, digit: Key| {
        g.softkey(0, s);
        press(g, s, &[digit]);
    };
    for (digit, kx, ky) in [
        (Key::D1, 0.5, 0.5),
        (Key::D2, 2.0, 2.0),
        (Key::D3, 0.5, 1.0),
        (Key::D4, 2.0, 1.0),
        (Key::D5, 1.0, 0.5),
        (Key::D6, 1.0, 2.0),
    ] {
        g.win = w0;
        zoom(&mut g, &mut s, digit);
        assert!((x_span(&g.win) - x_span(&w0) * kx).abs() < 1e-12, "{digit:?}: x");
        assert!((y_span(&g.win) - y_span(&w0) * ky).abs() < 1e-12, "{digit:?}: y");
        assert_eq!(mid(&g.win), mid(&w0), "{digit:?}: the middle stays");
        assert_eq!(g.softkey(0, &mut s), AppAction::Redraw, "the menu was closed: this opens it");
        press(&mut g, &mut s, &[Key::Esc]);
    }
    // Square: after an x-only zoom, a unit is as tall as it is wide again, y around its middle.
    g.win = w0;
    zoom(&mut g, &mut s, Key::D3);
    zoom(&mut g, &mut s, Key::D7);
    assert!((x_span(&g.win) - 10.0).abs() < 1e-12, "x kept");
    assert!((y_span(&g.win) - y_span(&w0) / 2.0).abs() < 1e-12, "y follows x");
    assert_eq!(mid(&g.win), mid(&w0));
    // The axes line cycles the mode and leaves the menu open, so 8 again goes on.
    zoom(&mut g, &mut s, Key::D8);
    assert_eq!(g.zoom_axes(), Axes::Both);
    press(&mut g, &mut s, &[Key::D8]);
    assert_eq!(g.zoom_axes(), Axes::X);
    press(&mut g, &mut s, &[Key::Enter]);
    assert_eq!(g.zoom_axes(), Axes::Y, "Enter on the selected (axes) line");
    press(&mut g, &mut s, &[Key::Esc]);
    assert_eq!(g.handle(Event::Key { key: Key::Esc, pressed: true }, &mut s), AppAction::Exit, "menu closed");
}

/// In auto, the pinch zooms the axis the fingers spread along; an explicit mode wins.
#[test]
fn pinch_zooms_the_axes_of_its_direction() {
    let (mut g, mut s) = (Graph::new(), System::default());
    let w0 = Window::default();
    let (px, py) = (100u16, 60u16);
    // The plane point under the fingers, which must stay there.
    let under = |w: &Window| {
        let (dx, dy) = (x_span(w) / 320.0, y_span(w) / (240.0 - 14.0));
        (w.xmin + px as f64 * dx, w.ymax - (py as f64 - 14.0) * dy)
    };
    let p0 = under(&w0);
    for (axes, spread, kx, ky) in [
        (Axes::Auto, (80, 10), 0.5, 1.0), // side by side: x
        (Axes::Auto, (10, 80), 1.0, 0.5), // one above the other: y
        (Axes::Auto, (60, 60), 0.5, 0.5), // diagonal: both
        (Axes::Auto, (0, 0), 0.5, 0.5),   // the wheel: both
        (Axes::Both, (80, 0), 0.5, 0.5),
        (Axes::X, (0, 80), 0.5, 1.0),
        (Axes::Y, (80, 0), 1.0, 0.5),
    ] {
        while g.zoom_axes() != axes {
            g.softkey(1, &mut s);
        }
        g.win = w0;
        g.handle(pinch(px, py, 2000, spread), &mut s);
        assert!((x_span(&g.win) - x_span(&w0) * kx).abs() < 1e-12, "{axes:?} {spread:?}: x");
        assert!((y_span(&g.win) - y_span(&w0) * ky).abs() < 1e-12, "{axes:?} {spread:?}: y");
        let p = under(&g.win);
        assert!((p.0 - p0.0).abs() < 1e-9 && (p.1 - p0.1).abs() < 1e-9, "{axes:?}: the fingers' point stays");
    }
}

/// However far an axis zooms, it never flips nor collapses to nothing.
#[test]
fn zoom_never_flips_or_collapses_an_axis() {
    let (mut g, mut s) = (Graph::new(), System::default());
    g.softkey(1, &mut s); // x&y
    g.softkey(1, &mut s); // x
    for _ in 0..200 {
        press(&mut g, &mut s, &[Key::Plus]);
        g.handle(pinch(10, 200, 65535, (90, 0)), &mut s);
    }
    assert!(g.win.xmax > g.win.xmin, "x not flipped: {:?}", g.win);
    assert_eq!(y_span(&g.win), y_span(&Window::default()), "y untouched");
    for _ in 0..200 {
        g.handle(pinch(10, 200, 1, (90, 0)), &mut s);
    }
    assert!(g.win.xmax > g.win.xmin && x_span(&g.win).is_finite(), "{:?}", g.win);
}

// ---- v2: equation kinds, analysis, touch ----

use prisme_hal::TouchPhase;

fn tap(g: &mut Graph, s: &mut System, x: u16, y: u16) {
    for phase in [TouchPhase::Down, TouchPhase::Up] {
        g.handle(Event::Touch { x, y, phase }, s);
    }
}

#[test]
fn every_kind_of_equation_is_recognised() {
    let mut g = Graph::new();
    let cases = [
        ("y=x^3", "function"),
        ("r=2cos(3t)", "polar"),
        ("(cos(t),sin(2t))", "parametric"),
        ("x^2+y^2=16", "implicit"),
        ("y<sin(x)", "inequality"),
    ];
    for (src, kind) in cases {
        g.set_function(2, src);
        assert_eq!(g.kind(2), Some(kind), "{src}");
    }
}

#[test]
fn xttn_types_t_in_polar_lines() {
    let (mut g, mut s) = (Graph::new(), System::default());
    press(&mut g, &mut s, &[Key::Symb, Key::Down, Key::Down, Key::Enter]);
    // r = 2 t: Alpha, R (small), the = key (Shift .), 2, x t θ n
    press(&mut g, &mut s, &[Key::Alpha, Key::D8, Key::Shift, Key::Dot, Key::D2, Key::Xttn, Key::Enter]);
    assert_eq!(g.function(2), "r=2t");
    assert_eq!(g.kind(2), Some("polar"));
}

/// The Fcn soft key (shown with Menu), then an item by its digit.
fn fcn(g: &mut Graph, s: &mut System, digit: Key) {
    g.softkey(3, s);
    press(g, s, &[digit]);
}

#[test]
fn fcn_root_intersection_extremum_slope_intercept() {
    let (mut g, mut s) = (Graph::new(), System::default());
    // Root of sin(x) nearest to x = 3: pi.
    press(&mut g, &mut s, &[Key::Enter]);
    for _ in 0..48 {
        press(&mut g, &mut s, &[Key::Right]);
    }
    fcn(&mut g, &mut s, Key::D1);
    let (_, x) = g.traced().unwrap();
    assert!((x - std::f64::consts::PI).abs() < 1e-7, "root at pi, got {x}");
    assert!(g.info().unwrap().starts_with("Root"));
    // Intersection of sin(x) and x^2/5-1 near there.
    fcn(&mut g, &mut s, Key::D2);
    let (_, xi) = g.traced().unwrap();
    assert!((libm_sin(xi) - (xi * xi / 5.0 - 1.0)).abs() < 1e-7, "on both curves");
    // Extremum: sin has a maximum at pi/2 near x = 1.5.
    g.set_function(1, "");
    press(&mut g, &mut s, &[Key::Esc, Key::Enter]);
    for _ in 0..24 {
        press(&mut g, &mut s, &[Key::Right]);
    }
    fcn(&mut g, &mut s, Key::D3);
    let (_, xm) = g.traced().unwrap();
    assert!((xm - std::f64::consts::FRAC_PI_2).abs() < 1e-4, "maximum at pi/2, got {xm}");
    assert!(g.info().unwrap().starts_with("Maximum"));
    // Slope of sin at 0 is 1; y-intercept is 0.
    fcn(&mut g, &mut s, Key::D5);
    assert_eq!(g.info(), Some("y-intercept  y=0"));
    fcn(&mut g, &mut s, Key::D4);
    assert_eq!(g.info(), Some("Slope at x=0: 1"));
}

fn libm_sin(x: f64) -> f64 {
    x.sin()
}

#[test]
fn signed_area_takes_two_steps() {
    let (mut g, mut s) = (Graph::new(), System::default());
    g.set_function(0, "x");
    g.set_function(1, "");
    press(&mut g, &mut s, &[Key::Enter]); // trace at 0
    fcn(&mut g, &mut s, Key::D6); // mark the start
    for _ in 0..32 {
        press(&mut g, &mut s, &[Key::Right]); // to x = 2
    }
    fcn(&mut g, &mut s, Key::D6);
    assert_eq!(g.info(), Some("Area 0..2 = 2"), "integral of x from 0 to 2");
}

#[test]
fn no_wrong_answers() {
    let (mut g, mut s) = (Graph::new(), System::default());
    g.set_function(0, "x^2+1");
    g.set_function(1, "");
    fcn(&mut g, &mut s, Key::D1);
    assert_eq!(g.info(), Some("F1: no root in view"));
    g.set_function(0, "1/x");
    fcn(&mut g, &mut s, Key::D1);
    assert_eq!(g.info(), Some("F1: no root in view"), "a pole is not a root");
}

#[test]
fn touch_tap_traces_the_curve_drag_pans_pinch_zooms() {
    let (mut g, mut s) = (Graph::new(), System::default());
    // sin(x) at screen x = 160 + 16 (x = 1) is at y = TOP + 103 - 16*sin(1).
    let py = (14.0 + 103.0 - 16.0 * 1f64.sin()) as u16;
    tap(&mut g, &mut s, 176, py);
    let (f, x) = g.traced().expect("tap on the curve traces it");
    assert_eq!(f, 0);
    assert!((x - 1.0).abs() < 0.1);
    tap(&mut g, &mut s, 20, 30);
    assert!(g.traced().is_none(), "tap on empty space leaves trace");
    // Drag right by 32 px: the plane moves right, so xmin goes down by 2 units.
    let before = g.win;
    for (x, phase) in [(100, TouchPhase::Down), (116, TouchPhase::Move), (132, TouchPhase::Move), (132, TouchPhase::Up)]
    {
        g.handle(Event::Touch { x, y: 100, phase }, &mut s);
    }
    assert!((before.xmin - g.win.xmin - 2.0).abs() < 1e-9);
    assert!(g.traced().is_none(), "a drag is not a tap");
    // Pinch out (fingers apart) zooms in around the fingers.
    let span = g.win.xmax - g.win.xmin;
    g.handle(pinch(160, 117, 2000, (0, 0)), &mut s);
    assert!((g.win.xmax - g.win.xmin - span / 2.0).abs() < 1e-9);
}

#[test]
fn symb_touch_selects_then_edits_and_toggles() {
    let (mut g, mut s) = (Graph::new(), System::default());
    press(&mut g, &mut s, &[Key::Symb]);
    let f2 = (14 + prisme_graph::SYMB_ROW + prisme_graph::SYMB_ROW / 2) as u16; // the box of F2
    tap(&mut g, &mut s, 15, f2);
    assert_eq!(g.table(1, &s)[0].1.len(), 1, "F2 hidden: one column left");
    tap(&mut g, &mut s, 15, f2);
    assert_eq!(g.table(1, &s)[0].1.len(), 2, "shown again");
}

// ---- any number of equations ----

#[test]
fn any_number_of_lines_with_one_empty_at_the_end() {
    let mut g = Graph::new();
    assert_eq!(g.lines(), 3, "two examples and an empty line");
    for i in 0..12 {
        g.set_function(i, &format!("x+{i}"));
    }
    assert_eq!(g.lines(), 13);
    assert_eq!(g.function(12), "", "always an empty line for the next one");
    let s = System::default();
    assert_eq!(g.table(1, &s)[0].1.len(), 12, "every y = f(x) line is in the table");
}

#[test]
fn typing_on_the_empty_line_adds_a_new_one() {
    let (mut g, mut s) = (Graph::new(), System::default());
    press(&mut g, &mut s, &[Key::Symb, Key::Down, Key::Down, Key::Enter, Key::Xttn, Key::Enter]);
    assert_eq!(g.function(2), "x");
    assert_eq!(g.lines(), 4);
    // ... and Down reaches it, scrolling as needed.
    for _ in 0..8 {
        g.set_function(g.lines() - 1, "1");
    }
    // From line 3, walk down to the last (empty) line; the list scrolls past what fits.
    for _ in 0..g.lines() - 3 {
        press(&mut g, &mut s, &[Key::Down]);
    }
    press(&mut g, &mut s, &[Key::Enter, Key::D7, Key::Enter]);
    assert_eq!(g.function(g.lines() - 2), "7", "the last (empty) line was edited");
}

#[test]
fn delete_removes_the_selected_line() {
    let (mut g, mut s) = (Graph::new(), System::default());
    press(&mut g, &mut s, &[Key::Symb]);
    g.softkey(2, &mut s); // delete F1
    assert_eq!(g.function(0), "x^2/5-1");
    assert_eq!(g.lines(), 2);
    g.softkey(2, &mut s);
    g.softkey(2, &mut s); // the empty line is never deleted
    assert_eq!(g.lines(), 1);
    assert_eq!(g.function(0), "");
}

#[test]
fn num_scrolls_its_columns() {
    let (mut g, mut s) = (Graph::new(), System::default());
    for i in 0..6 {
        g.set_function(i, &format!("{i}x"));
    }
    press(&mut g, &mut s, &[Key::Num]);
    let draw = |g: &Graph| {
        let mut fb = prisme_hal::Framebuffer::new();
        g.draw(&mut fb, &System::default());
        fb
    };
    let before = draw(&g);
    press(&mut g, &mut s, &[Key::Right]);
    assert_ne!(draw(&g), before, "right shows the next column");
    press(&mut g, &mut s, &[Key::Left]);
    assert_eq!(draw(&g), before);
}

#[test]
fn a_tap_in_an_equation_puts_the_cursor_there() {
    use prisme_hal::TouchPhase;
    let (mut g, mut s) = (Graph::new(), System::default());
    press(&mut g, &mut s, &[Key::Symb]);
    let tap = |g: &mut Graph, s: &mut System, x: i32| {
        let y = (prisme_ui::CONTENT.top_left.y + prisme_graph::SYMB_ROW / 2) as u16;
        g.handle(Event::Touch { x: x as u16, y, phase: TouchPhase::Down }, s);
        g.handle(Event::Touch { x: x as u16, y, phase: TouchPhase::Up }, s)
    };
    // F1 is "sin(x)" and selected: a tap after "sin(" edits it with the cursor there.
    let lx = 26 + prisme_ui::font::width("F1:") + 4;
    tap(&mut g, &mut s, lx + prisme_ui::font::advance("sin("));
    press(&mut g, &mut s, &[Key::D2]);
    // While typing, a tap at the start of the line moves the cursor there.
    assert_eq!(tap(&mut g, &mut s, lx), AppAction::Redraw);
    press(&mut g, &mut s, &[Key::Minus, Key::Enter]);
    assert_eq!(g.function(0), "-sin(2x)");
}

/// The clipboard in Symb (prisme_ui::clipboard): a chosen line copies, a paste edits it.
#[test]
fn copy_a_function_and_paste_it_into_another() {
    use prisme_ui::clipboard::Clip;
    let (mut g, mut s) = (Graph::new(), System::default());
    press(&mut g, &mut s, &[Key::Symb]);
    assert!(g.clip(Clip::Copy, &mut s), "the line chosen");
    assert_eq!(s.clipboard, "sin(x)");
    // The third line is empty: paste edits it with the clipboard, Enter keeps it.
    press(&mut g, &mut s, &[Key::Down, Key::Down]);
    assert!(!g.clip(Clip::Copy, &mut s), "an empty line: nothing to copy");
    assert!(g.clip(Clip::Paste, &mut s));
    press(&mut g, &mut s, &[Key::Plus, Key::D1, Key::Enter]);
    assert_eq!(g.function(2), "sin(x)+1");
    // Editing: select the "+1", cut it.
    press(&mut g, &mut s, &[Key::Enter, Key::Shift, Key::Left, Key::Left]);
    assert!(g.clip(Clip::Cut, &mut s));
    press(&mut g, &mut s, &[Key::Esc]); // the edit, cancelled: the line is as it was
    assert_eq!((g.function(2), s.clipboard.as_str()), ("sin(x)+1", "+1"));
    // Esc while selecting only ends the selection, the cursor where the arrow put it.
    press(&mut g, &mut s, &[Key::Enter, Key::Shift, Key::Left, Key::Esc, Key::Backspace, Key::Enter]);
    assert_eq!(g.function(2), "sin(x)1");
    // No clipboard in Plot.
    press(&mut g, &mut s, &[Key::Plot]);
    assert!(!g.clip(Clip::Copy, &mut s));
}
