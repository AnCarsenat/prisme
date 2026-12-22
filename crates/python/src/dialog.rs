//! What a script asks the user with `prisme.menu`, `prisme.form` and `prisme.message`: the
//! pop-up list, the input form and the message box the built-in apps use, over the script's
//! drawing or the console. The app holds the [`Dialog`] until the user answers, then sends the
//! answer back to the script.
//!
//! The requests (see driver.py) put their parts on one line, split by [`SEP`]:
//! - `menu`: the title, then the items. Answer: the index picked, empty for Esc.
//! - `form`: the title, then a field each: a kind letter, the label, then [`SUB`] and the
//!   default's parts. `i` whole number, `f` number, `b` check box (`1`/`0`), `c` a choice (the
//!   options; the first is chosen), `s` text. Answer: `=` then the values split by [`SEP`] (the
//!   index of a choice), empty for Esc.
//! - `message`: the text, its lines split by [`LINE`]. Answer: empty, once a key closes it.

use alloc::borrow::Cow;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{PrimitiveStyle, Rectangle};
use prisme_hal::{Event, Framebuffer, TouchPhase};
use prisme_ui::font::{BODY, LABEL, LROW, ROW};
use prisme_ui::form::{Field, Form, FormAction, Value};
use prisme_ui::picker::{Picked, Picker};
use prisme_ui::{fill_rect, text, System, BAR_H, CONTENT, WIDTH_I};

/// Between the parts of a request, and the values of a form's answer.
pub const SEP: char = '\x1f';
/// Between a form field's label and its default's parts.
pub const SUB: char = '\x1e';

/// Between the lines of a message.
pub const LINE: char = '\x1d';

/// The verbs a [`Dialog`] answers.
pub const VERBS: [&str; 3] = ["menu", "form", "message"];

#[derive(Clone, Debug, PartialEq)]
enum Kind {
    Menu(Picker),
    Form { title: String, form: Form },
    Message(String),
}

/// A question to the user, open until answered.
#[derive(Clone, Debug, PartialEq)]
pub struct Dialog(Kind);

/// What the dialog did with an event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    None,
    Redraw,
    /// The user answered: the text for the script.
    Done(String),
}

impl Dialog {
    /// The dialog a request asks for, or why it cannot be shown.
    pub fn open(verb: &str, arg: &str) -> Result<Dialog, String> {
        let mut parts = arg.split(SEP);
        let title = parts.next().unwrap_or("").to_string();
        Ok(Dialog(match verb {
            "menu" => {
                let items: Vec<(String, String)> = parts.enumerate().map(|(i, s)| (s.into(), i.to_string())).collect();
                if items.is_empty() {
                    return Err("menu: no items".into());
                }
                Kind::Menu(Picker::new(&title, items, ""))
            }
            "form" => {
                let fields = parts.map(field).collect::<Result<Vec<_>, _>>()?;
                if fields.is_empty() {
                    return Err("form: no fields".into());
                }
                Kind::Form { title, form: Form::new(fields) }
            }
            "message" => Kind::Message(title),
            _ => return Err(format!("{verb}: not a dialog")),
        }))
    }

    pub fn handle(&mut self, ev: &Event, sys: &System) -> Step {
        match &mut self.0 {
            Kind::Menu(p) => match p.handle(*ev) {
                Picked::Insert(i) => Step::Done(i),
                Picked::Close => Step::Done(String::new()),
                Picked::Redraw => Step::Redraw,
                Picked::None => Step::None,
            },
            Kind::Form { form, .. } => match form.handle(*ev, sys) {
                FormAction::Close => Step::Done(String::new()),
                FormAction::None => Step::None,
                _ => Step::Redraw,
            },
            Kind::Message(_) => match ev {
                Event::Key { pressed: true, .. } | Event::Touch { phase: TouchPhase::Up, .. } => {
                    Step::Done(String::new())
                }
                _ => Step::None,
            },
        }
    }

    /// A soft key: a form's own, then cancel and OK.
    pub fn softkey(&mut self, i: usize) -> Step {
        let Kind::Form { form, .. } = &mut self.0 else { return Step::None };
        match (form.editing(), i) {
            (false, 4) => Step::Done(String::new()),
            (false, 5) => Step::Done(answer(form)),
            _ => match form.softkey(i) {
                FormAction::None => Step::None,
                _ => Step::Redraw,
            },
        }
    }

    /// A form's soft keys; the others leave the app's.
    pub fn softkeys(&self) -> Option<[&'static str; 6]> {
        let Kind::Form { form, .. } = &self.0 else { return None };
        let mut k = form.softkeys();
        if !form.editing() {
            k[4] = "cancel";
            k[5] = "OK";
        }
        Some(k)
    }

    /// A form fills the screen, with its title in the top bar and its help line, as on HP OS.
    pub fn is_form(&self) -> bool {
        matches!(self.0, Kind::Form { .. })
    }

    pub fn title(&self) -> Option<&str> {
        match &self.0 {
            Kind::Form { title, .. } if !title.is_empty() => Some(title),
            _ => None,
        }
    }

    pub fn help(&self) -> Option<&str> {
        match &self.0 {
            Kind::Form { form, .. } => Some(form.help()),
            _ => None,
        }
    }

    /// Shift+Esc: every field of a form back to its default.
    pub fn reset(&mut self) -> bool {
        let Kind::Form { form, .. } = &mut self.0 else { return false };
        form.reset();
        true
    }

    /// Over what is on screen.
    pub fn draw(&self, fb: &mut Framebuffer, sys: &System) {
        let t = sys.theme;
        match &self.0 {
            Kind::Menu(p) => p.draw(fb, sys),
            Kind::Form { form, .. } => {
                fill_rect(fb, CONTENT, t.paper);
                form.draw(fb, sys);
            }
            Kind::Message(s) => {
                let w = WIDTH_I - 48;
                let mut lines: Vec<String> = s.split(LINE).flat_map(|l| prisme_ui::font::wrap(l, w - 12)).collect();
                lines.truncate(12);
                let h = lines.len().max(1) as i32 * ROW + LROW + 10;
                let top = BAR_H + (CONTENT.size.height as i32 - h) / 2;
                let r = Rectangle::new(Point::new(24, top), Size::new(w as u32, h as u32));
                fill_rect(fb, r, t.paper);
                let _ = r.into_styled(PrimitiveStyle::with_stroke(t.ink, 1)).draw(fb);
                for (i, l) in lines.iter().enumerate() {
                    text(fb, l, Point::new(30, top + 5 + i as i32 * ROW), MonoTextStyle::new(BODY, t.ink));
                }
                let st = MonoTextStyle::new(LABEL, t.muted);
                let ok = "OK";
                text(fb, ok, Point::new(24 + w - 6 - prisme_ui::text_width(ok, st), top + h - LROW - 2), st);
            }
        }
    }
}

/// A form field from its request part.
fn field(part: &str) -> Result<Field, String> {
    let mut kind = part.chars();
    let k = kind.next().unwrap_or(' ');
    let mut p = kind.as_str().split(SUB);
    let label = p.next().unwrap_or("").to_string();
    let first = p.clone().next().unwrap_or("");
    let bad = || format!("form: {label}: bad default");
    Ok(with_help(match k {
        'i' => Field::number(label.clone(), "", first.parse::<i64>().map_err(|_| bad())? as f64).whole(),
        'f' => Field::number(label.clone(), "", first.parse::<f64>().ok().filter(|v| v.is_finite()).ok_or_else(bad)?),
        'b' => Field::toggle(label, "", first == "1"),
        's' => Field::text(label, "", first),
        'c' => {
            let options: Vec<Cow<'static, str>> = p.map(|o| Cow::Owned(o.into())).collect();
            if options.is_empty() {
                return Err(format!("form: {label}: no choices"));
            }
            Field::choices(label, "", options, 0)
        }
        _ => return Err(format!("form: {label}: unknown field")),
    }))
}

/// What to do on the field, as the help line says on HP OS.
fn with_help(mut f: Field) -> Field {
    f.help = Cow::Borrowed(match (&f.value, f.whole) {
        (Value::Number(_), true) => "Enter a whole number",
        (Value::Number(_), false) => "Enter a number",
        (Value::Toggle(_), _) => "Check or uncheck",
        (Value::Choice(_), _) => "Choose one",
        (Value::Text(_), _) => "Enter text",
    });
    f
}

/// A form's answer: its values in order.
fn answer(form: &Form) -> String {
    let values: Vec<String> = form
        .fields
        .iter()
        .map(|f| match &f.value {
            Value::Number(v) if f.whole => format!("{}", *v as i64),
            Value::Number(v) => format!("{v}"),
            Value::Toggle(on) => (if *on { "1" } else { "0" }).into(),
            Value::Choice(i) => i.to_string(),
            Value::Text(s) => s.clone(),
        })
        .collect();
    format!("={}", values.join("\x1f"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisme_hal::Key;

    fn key(d: &mut Dialog, k: Key) -> Step {
        d.handle(&Event::Key { key: k, pressed: true }, &System::default())
    }

    #[test]
    fn a_menu_answers_the_index_or_nothing() {
        let mut d = Dialog::open("menu", "Pick\x1fred\x1fgreen\x1fblue").unwrap();
        assert_eq!(key(&mut d, Key::Down), Step::Redraw);
        assert_eq!(key(&mut d, Key::Enter), Step::Done("1".into()));
        assert_eq!(key(&mut d, Key::D3), Step::Done("2".into()), "a digit picks its line");
        assert_eq!(key(&mut d, Key::Esc), Step::Done(String::new()));
        assert!(Dialog::open("menu", "Pick").is_err());
    }

    #[test]
    fn a_form_answers_every_value_in_order() {
        let arg = "Setup\x1fiN\x1e3\x1ffStep\x1e0.5\x1fbGrid\x1e1\x1fcColour\x1ered\x1egreen\x1fsName\x1eada";
        let mut d = Dialog::open("form", arg).unwrap();
        assert_eq!(d.title(), Some("Setup"));
        assert_eq!(d.help(), Some("Enter a whole number"));
        assert_eq!(d.softkeys().unwrap()[4..], ["cancel", "OK"]);
        // N: 2.5 is refused, 7 is kept.
        for k in [Key::D2, Key::Dot, Key::D5, Key::Enter] {
            key(&mut d, k);
        }
        assert_eq!(d.help(), Some("Not a whole number: try again or Esc"));
        assert_eq!(d.softkeys().unwrap()[5], "OK", "still typing: the form's own OK");
        key(&mut d, Key::Esc);
        for k in [Key::D7, Key::Enter, Key::Down, Key::Down, Key::Enter, Key::Down, Key::Enter, Key::Down, Key::Enter] {
            key(&mut d, k);
        }
        // Name: typed in letters.
        key(&mut d, Key::Down);
        key(&mut d, Key::Enter);
        for _ in 0..3 {
            key(&mut d, Key::Backspace);
        }
        for k in [Key::Vars, Key::Toolbox, Key::Enter] {
            key(&mut d, k);
        }
        assert_eq!(d.softkey(5), Step::Done("=7\x1f0.5\x1f0\x1f1\x1fab".into()));
        assert_eq!(d.softkey(4), Step::Done(String::new()));
        assert!(d.reset());
        assert_eq!(d.softkey(5), Step::Done("=3\x1f0.5\x1f1\x1f0\x1fada".into()), "Shift+Esc: the defaults");
        assert_eq!(key(&mut d, Key::Esc), Step::Done(String::new()));
    }

    #[test]
    fn bad_forms_are_refused() {
        assert!(Dialog::open("form", "T").is_err());
        assert!(Dialog::open("form", "T\x1fcC").is_err());
        assert!(Dialog::open("form", "T\x1fiN\x1ex").is_err());
        assert!(Dialog::open("form", "T\x1fqN\x1e1").is_err());
    }

    #[test]
    fn a_message_closes_on_any_key() {
        let mut d = Dialog::open("message", "Done!").unwrap();
        assert_eq!(d.handle(&Event::Key { key: Key::Up, pressed: false }, &System::default()), Step::None);
        assert_eq!(key(&mut d, Key::D5), Step::Done(String::new()));
    }
}
