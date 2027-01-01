//! Cut, copy and paste in the CAS (prisme_ui::clipboard): the entry line, 2D or not, and the
//! history entry chosen. The host calls `clip` for Shift+Help, Shift+View, Shift+Menu.

use prisme_cas::{Cas, Settings};
use prisme_cas_app::CasApp;
use prisme_hal::{Event, Key};
use prisme_ui::clipboard::Clip;
use prisme_ui::{App, Entry, System};

/// Answers every entry with `x+1`.
struct Fake;

impl Cas for Fake {
    fn eval(&mut self, _: &str, _: Settings) -> Result<String, String> {
        Ok("x+1".into())
    }
    fn name(&self) -> String {
        "fake".into()
    }
}

fn press(c: &mut CasApp, sys: &mut System, keys: &[Key]) {
    for &k in keys {
        c.handle(Event::Key { key: k, pressed: true }, sys);
    }
}

fn cas(entry: Entry) -> (CasApp, System) {
    (CasApp::new(Box::new(Fake)), System { entry, textbook: false, ..System::default() })
}

#[test]
fn the_line_and_the_history() {
    for entry in [Entry::Algebraic, Entry::Textbook] {
        let (mut c, mut s) = cas(entry);
        press(&mut c, &mut s, &[Key::D1, Key::Enter]);
        press(&mut c, &mut s, &[Key::D2, Key::D3, Key::Shift, Key::Up]);
        assert_eq!(c.selected(), None, "{entry:?}: Shift+↑ selects, it does not browse");
        press(&mut c, &mut s, &[Key::Esc]);
        assert_eq!(c.line(), "23", "{entry:?}: Esc ended the selection only");
        press(&mut c, &mut s, &[Key::Shift, Key::Right]); // the cursor was left at the start
        assert!(c.clip(Clip::Copy, &mut s));
        assert_eq!(s.clipboard, "2", "{entry:?}");
        press(&mut c, &mut s, &[Key::Right]);
        // The answer chosen in the history, copied, then pasted on the line.
        press(&mut c, &mut s, &[Key::Up]);
        assert_eq!(c.selected(), Some((0, true)));
        assert!(c.clip(Clip::Copy, &mut s));
        assert_eq!(s.clipboard, "x+1");
        assert!(c.clip(Clip::Paste, &mut s));
        assert_eq!((c.selected(), c.line().as_str()), (None, "23x+1"), "{entry:?}");
        // Cut empties a line with nothing selected.
        assert!(c.clip(Clip::Cut, &mut s));
        assert_eq!((c.line().as_str(), s.clipboard.as_str()), ("", "23x+1"), "{entry:?}");
    }
}
