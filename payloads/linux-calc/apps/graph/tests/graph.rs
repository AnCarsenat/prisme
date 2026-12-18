use prisme_graph::{Graph, View, Window};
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
