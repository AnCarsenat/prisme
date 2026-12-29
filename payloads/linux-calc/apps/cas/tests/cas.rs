use prisme_cas::{Cas, Settings};
use prisme_cas_app::CasApp;
use prisme_hal::{Event, Key};
use prisme_ui::{Angle, App, AppAction, CasMode, System};

/// Answers a few commands the way Giac prints them, and records the settings it was given.
#[derive(Default)]
struct Fake {
    seen: std::rc::Rc<std::cell::RefCell<Vec<(String, Settings)>>>,
}

impl Cas for Fake {
    fn eval(&mut self, input: &str, s: Settings) -> Result<String, String> {
        self.seen.borrow_mut().push((input.into(), s));
        match input {
            "factor(x^2-1)" => Ok("(x-1)*(x+1)".into()),
            "solve(x^2=2)" => Ok("[-sqrt(2),sqrt(2)]".into()),
            _ => Err("Syntax error".into()),
        }
    }
    fn name(&self) -> String {
        "fake".into()
    }
}

fn press(app: &mut CasApp, s: &mut System, keys: &[Key]) {
    for &k in keys {
        app.handle(Event::Key { key: k, pressed: true }, s);
    }
}

#[test]
fn soft_keys_type_commands_and_settings_reach_the_engine() {
    let fake = Fake::default();
    let seen = fake.seen.clone();
    let mut app = CasApp::new(Box::new(fake));
    let mut s = System { angle: Angle::Deg, cas: CasMode::Approx, ..System::default() };
    app.softkey(1, &mut s); // factor()
    press(&mut app, &mut s, &[Key::Xttn, Key::Square, Key::Minus, Key::D1, Key::Enter]);
    assert_eq!(app.last(), Some(&Ok("(x-1)*(x+1)".into())));
    let (input, settings) = seen.borrow()[0].clone();
    assert_eq!(input, "factor(x^2-1)");
    assert_eq!(settings, Settings { degrees: true, approx: true });
}

#[test]
fn errors_are_kept_and_enter_repeats_esc_leaves() {
    let mut app = CasApp::new(Box::new(Fake::default()));
    let mut s = System::default();
    press(&mut app, &mut s, &[Key::D1, Key::Plus, Key::Enter]);
    assert_eq!(app.last(), Some(&Err("Syntax error".into())));
    press(&mut app, &mut s, &[Key::Enter]);
    assert_eq!(app.last(), Some(&Err("Syntax error".into())), "Enter on an empty line repeats");
    assert_eq!(app.handle(Event::Key { key: Key::Esc, pressed: true }, &mut s), AppAction::Exit);
}

#[test]
fn without_an_engine_the_app_says_so() {
    let mut app = CasApp::new(Box::new(prisme_cas::Unavailable));
    let mut s = System::default();
    press(&mut app, &mut s, &[Key::D1, Key::Enter]);
    assert!(app.last().unwrap().as_ref().unwrap_err().contains("no CAS engine"));
}

/// Warns like Giac on `(x+1)(x-1)`: the warning is a note, never printed.
struct Warns(Option<String>);

impl Cas for Warns {
    fn eval(&mut self, input: &str, _: Settings) -> Result<String, String> {
        self.0 = (input == "(x+1)(x-1)").then(|| "Warning : using implicit multiplication for (x+1)(x-1)\n".into());
        Ok("x^2-1".into())
    }
    fn take_notes(&mut self) -> String {
        self.0.take().unwrap_or_default()
    }
    fn name(&self) -> String {
        "warns".into()
    }
}

/// Pixels of the muted colour once `input` was evaluated.
fn grey_after(input: &str) -> (Option<String>, usize) {
    use embedded_graphics::pixelcolor::raw::{RawData, RawU16};
    let mut app = CasApp::new(Box::new(Warns(None)));
    let mut s = System::default();
    app.insert(input);
    press(&mut app, &mut s, &[Key::Enter]);
    assert_eq!(app.last(), Some(&Ok("x^2-1".into())));
    let mut fb = prisme_hal::Framebuffer::new();
    app.draw(&mut fb, &s);
    let muted = RawU16::from(s.theme.muted).into_inner();
    (app.last_note().map(String::from), fb.pixels().iter().filter(|&&p| p == muted).count())
}

#[test]
fn engine_warnings_are_shown_under_the_answer() {
    let (note, with_note) = grey_after("(x+1)(x-1)");
    assert_eq!(note.as_deref(), Some("using implicit multiplication for (x+1)(x-1)"));
    let (note, quiet) = grey_after("(x+1)*(x-1)");
    assert_eq!(note, None, "a quiet answer has no note");
    assert!(with_note > quiet + 20, "the note is drawn in the muted colour: {with_note} vs {quiet} pixels");
}

#[test]
fn a_tap_on_the_entry_line_puts_the_cursor_there() {
    use prisme_hal::TouchPhase;
    use prisme_ui::Entry;
    // Between the 1 and the + of "1+2", in 2D and on one line; typing then goes there.
    let y = (prisme_ui::CONTENT.top_left.y + prisme_ui::CONTENT.size.height as i32 - prisme_ui::font::ROW + 2) as u16;
    let x = (6 + prisme_ui::font::advance("1")) as u16;
    for entry in [Entry::Textbook, Entry::Algebraic] {
        let fake = Fake::default();
        let seen = fake.seen.clone();
        let mut app = CasApp::new(Box::new(fake));
        let mut s = System { entry, ..System::default() };
        press(&mut app, &mut s, &[Key::D1, Key::Plus, Key::D2]);
        app.handle(Event::Touch { x, y, phase: TouchPhase::Down }, &mut s);
        assert_eq!(app.handle(Event::Touch { x, y, phase: TouchPhase::Up }, &mut s), AppAction::Redraw);
        press(&mut app, &mut s, &[Key::D3, Key::Enter]);
        assert_eq!(seen.borrow()[0].0, "13+2", "{entry:?}");
    }
}
