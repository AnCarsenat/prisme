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
