//! Input forms, as on HP OS: a page of labelled fields. A **number** field is typed (Enter edits,
//! Enter again stores; `pi`, `-2*pi` and the like are worked out); a **choice** field opens a
//! list with ✓ on the current value; a **toggle** flips; a **text** field is typed with
//! letters on. ↑↓ choose a field, Esc closes a list or
//! the form, Shift+Esc (the app's Clear) puts every field back to its default. Touch: tap a field
//! to select it, tap it again to change it. Each field has a help line, shown by the host above
//! the soft keys. The clipboard ([`Form::clip`]): in a field being typed, as in every text
//! entry; on a number or text field chosen, copy takes its value and paste starts typing it
//! with what is pasted.

use alloc::borrow::Cow;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{PrimitiveStyle, Rectangle};
use prisme_hal::{Event, Framebuffer, Key, TouchPhase};

use crate::font::{BODY, CH, LABEL, ROW};
use crate::input::{draw_line_in, Alpha, Input, TextInput};
use crate::{fill, text, text_width, System, CONTENT, HELP_H, WIDTH_I};

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Number(f64),
    /// Index into the field's options.
    Choice(usize),
    Toggle(bool),
    Text(String),
}

/// A label, a help line or an option: fixed in an app, made at run time by a script.
pub type Label = Cow<'static, str>;

#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub label: Label,
    pub help: Label,
    pub value: Value,
    pub default: Value,
    /// For choices.
    pub options: Vec<Label>,
    /// A number field that takes whole numbers only.
    pub whole: bool,
}

impl Field {
    fn new(label: impl Into<Label>, help: impl Into<Label>, v: Value) -> Self {
        Field {
            label: label.into(),
            help: help.into(),
            default: v.clone(),
            value: v,
            options: Vec::new(),
            whole: false,
        }
    }

    pub fn number(label: impl Into<Label>, help: impl Into<Label>, v: f64) -> Self {
        Self::new(label, help, Value::Number(v))
    }

    pub fn choice(label: impl Into<Label>, help: impl Into<Label>, options: &'static [&'static str], i: usize) -> Self {
        Self::choices(label, help, options.iter().map(|o| Label::Borrowed(o)).collect(), i)
    }

    /// A choice among options made at run time.
    pub fn choices(label: impl Into<Label>, help: impl Into<Label>, options: Vec<Label>, i: usize) -> Self {
        Field { options, ..Self::new(label, help, Value::Choice(i)) }
    }

    pub fn toggle(label: impl Into<Label>, help: impl Into<Label>, on: bool) -> Self {
        Self::new(label, help, Value::Toggle(on))
    }

    pub fn text(label: impl Into<Label>, help: impl Into<Label>, s: &str) -> Self {
        Self::new(label, help, Value::Text(s.into()))
    }

    /// Whole numbers only (a number field).
    pub fn whole(mut self) -> Self {
        self.whole = true;
        self
    }

    /// The default differs from the starting value (when a form opens on current settings).
    pub fn with_default(mut self, d: Value) -> Self {
        self.default = d;
        self
    }

    fn shown(&self) -> String {
        match &self.value {
            Value::Number(v) => number(*v),
            Value::Choice(i) => self.options.get(*i).map_or("", |o| o).into(),
            Value::Toggle(on) => (if *on { "[x]" } else { "[ ]" }).into(),
            Value::Text(s) => s.clone(),
        }
    }
}

/// Up to 10 significant digits, no trailing zeros.
fn number(v: f64) -> String {
    if v == libm::trunc(v) && v.abs() < 1e12 {
        return alloc::format!("{}", v as i64);
    }
    let s = alloc::format!("{v:.10}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// What a form did with an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormAction {
    None,
    Redraw,
    /// A field's value changed (the app may apply it at once).
    Changed,
    Close,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Form {
    pub fields: Vec<Field>,
    sel: usize,
    edit: Option<TextInput>,
    /// Choice list open, with its highlighted option.
    list: Option<usize>,
    error: Option<&'static str>,
}

const TOP: i32 = CONTENT.top_left.y + 4;
const FIELD_H: i32 = ROW + 4;
const LABEL_RIGHT: i32 = 118;
/// The bottom of the form: the help line goes below.
const BOTTOM: i32 = CONTENT.top_left.y + CONTENT.size.height as i32 - HELP_H;
/// Fields on screen at once; more scroll.
const SHOWN: usize = ((BOTTOM - TOP) / FIELD_H) as usize;

impl Form {
    pub fn new(fields: Vec<Field>) -> Self {
        Form { fields, sel: 0, edit: None, list: None, error: None }
    }

    /// The Alpha state of the text field being edited, if any ([`crate::App::alpha`]).
    pub fn alpha(&self) -> crate::input::Alpha {
        self.edit.as_ref().map(|e| e.alpha).unwrap_or_default()
    }

    /// The Shift state of the text field being edited; `None` when none is ([`crate::App::shift`]).
    pub fn shift(&self) -> Option<bool> {
        self.edit.as_ref().map(|e| e.shift)
    }

    pub fn value(&self, label: &str) -> Option<&Value> {
        self.fields.iter().find(|f| f.label == label).map(|f| &f.value)
    }

    pub fn number(&self, label: &str) -> f64 {
        match self.value(label) {
            Some(Value::Number(v)) => *v,
            _ => f64::NAN,
        }
    }

    pub fn choice(&self, label: &str) -> usize {
        match self.value(label) {
            Some(Value::Choice(i)) => *i,
            _ => 0,
        }
    }

    pub fn toggle(&self, label: &str) -> bool {
        matches!(self.value(label), Some(Value::Toggle(true)))
    }

    /// A field is being typed in or its list is open.
    pub fn editing(&self) -> bool {
        self.edit.is_some() || self.list.is_some()
    }

    /// A clipboard command ([`crate::App::clip`]): in the field being typed, as any text entry;
    /// on a number or text field chosen, cut and copy take its value (it stays), and paste
    /// starts typing in it with what is pasted (Enter stores it). False: nothing to do.
    pub fn clip(&mut self, op: crate::clipboard::Clip, sys: &mut System) -> bool {
        use crate::clipboard::Clip;
        if let Some(inp) = &mut self.edit {
            return inp.clip(op, sys);
        }
        if self.list.is_some() {
            return false;
        }
        let Some(f) = self.fields.get(self.sel) else { return false };
        let value = match &f.value {
            Value::Number(v) => number(*v),
            Value::Text(s) => s.clone(),
            Value::Choice(_) | Value::Toggle(_) => return false,
        };
        match op {
            Clip::Cut | Clip::Copy if value.is_empty() => false,
            Clip::Cut | Clip::Copy => {
                sys.clipboard = value;
                true
            }
            Clip::Paste if sys.clipboard.is_empty() => false,
            Clip::Paste => {
                let mut inp = TextInput::new();
                inp.paste(&sys.clipboard);
                if matches!(f.value, Value::Text(_)) {
                    inp.alpha = Alpha::LowerLock;
                }
                self.edit = Some(inp);
                self.error = None;
                true
            }
        }
    }

    /// The selected field's help, or what is wrong with what was typed.
    pub fn help(&self) -> &str {
        self.error.unwrap_or_else(|| self.fields.get(self.sel).map_or("", |f| &*f.help))
    }

    /// The first field on screen.
    fn first(&self) -> usize {
        self.sel.saturating_sub(SHOWN - 1)
    }

    pub fn softkeys(&self) -> [&'static str; 6] {
        match (&self.edit, self.list, self.fields.get(self.sel).map(|f| &f.value)) {
            (Some(_), _, _) => ["", "", "", "", "cancel", "OK"],
            (_, Some(_), _) => ["", "", "", "", "cancel", "OK"],
            (_, _, Some(Value::Toggle(_))) => ["toggle", "", "", "", "", ""],
            (_, _, Some(Value::Choice(_))) => ["Choose", "", "", "", "", ""],
            _ => ["Edit", "", "", "", "", ""],
        }
    }

    /// Every field back to its default (Clear).
    pub fn reset(&mut self) {
        for f in &mut self.fields {
            f.value = f.default.clone();
        }
        self.edit = None;
        self.list = None;
        self.error = None;
    }

    pub fn softkey(&mut self, i: usize) -> FormAction {
        match (self.edit.is_some() || self.list.is_some(), i) {
            (true, 4) => self.cancel(),
            (true, 5) => self.key(Key::Enter),
            (false, 0) => self.activate(),
            _ => FormAction::None,
        }
    }

    fn cancel(&mut self) -> FormAction {
        self.edit = None;
        self.list = None;
        FormAction::Redraw
    }

    /// Enter on the selected field.
    fn activate(&mut self) -> FormAction {
        self.error = None;
        let Some(f) = self.fields.get_mut(self.sel) else { return FormAction::None };
        match &mut f.value {
            Value::Number(v) => {
                let mut inp = TextInput::new();
                inp.set(&number(*v));
                self.edit = Some(inp);
                FormAction::Redraw
            }
            Value::Text(s) => {
                let mut inp = TextInput::new();
                inp.set(s);
                // Letters on, as HP OS does for names.
                inp.alpha = Alpha::LowerLock;
                self.edit = Some(inp);
                FormAction::Redraw
            }
            Value::Choice(i) => {
                self.list = Some(*i);
                FormAction::Redraw
            }
            Value::Toggle(on) => {
                *on = !*on;
                FormAction::Changed
            }
        }
    }

    pub fn handle(&mut self, ev: Event, sys: &System) -> FormAction {
        match ev {
            Event::Key { key, pressed: true } => self.key_with(key, sys),
            Event::Touch { x: _, y, phase: TouchPhase::Up } => {
                let y = y as i32;
                if y < TOP || self.edit.is_some() {
                    return FormAction::None;
                }
                if let Some(cur) = self.list {
                    // A tap in the open list picks that option.
                    let rows = self.list_rows();
                    let top = self.list_top();
                    let i = (y - top) / ROW;
                    if (0..rows as i32).contains(&i) && y >= top {
                        self.list = Some(self.list_first(cur) + i as usize);
                        return self.key(Key::Enter);
                    }
                    return self.cancel();
                }
                let i = self.first() + ((y - TOP) / FIELD_H) as usize;
                if i >= self.fields.len() || y >= BOTTOM {
                    return FormAction::None;
                }
                if i == self.sel {
                    self.activate()
                } else {
                    self.sel = i;
                    self.error = None;
                    FormAction::Redraw
                }
            }
            _ => FormAction::None,
        }
    }

    fn key(&mut self, key: Key) -> FormAction {
        self.key_with(key, &System::default())
    }

    fn key_with(&mut self, key: Key, sys: &System) -> FormAction {
        if let Some(inp) = &mut self.edit {
            return match key {
                Key::Esc if !inp.selecting() => self.cancel(),
                _ => match inp.key(key) {
                    Input::Submit(s) if matches!(self.fields[self.sel].value, Value::Text(_)) => {
                        self.fields[self.sel].value = Value::Text(s);
                        self.edit = None;
                        FormAction::Changed
                    }
                    Input::Submit(s) => {
                        let ctx = prisme_math::Ctx { degrees: sys.angle == crate::Angle::Deg, ..Default::default() };
                        let whole = self.fields[self.sel].whole;
                        match prisme_math::eval(&s, &ctx).ok() {
                            Some(v) if v.is_finite() && (!whole || v == libm::trunc(v) && v.abs() < 9e15) => {
                                self.fields[self.sel].value = Value::Number(v);
                                self.edit = None;
                                self.error = None;
                                FormAction::Changed
                            }
                            r => {
                                self.error = Some(if r.is_some_and(f64::is_finite) {
                                    "Not a whole number: try again or Esc"
                                } else {
                                    "Not a number: try again or Esc"
                                });
                                self.edit = Some({
                                    let mut i = TextInput::new();
                                    i.set(&s);
                                    i
                                });
                                FormAction::Redraw
                            }
                        }
                    }
                    Input::Changed => FormAction::Redraw,
                    Input::Unhandled(_) => FormAction::None,
                },
            };
        }
        if let Some(i) = self.list {
            let n = self.fields[self.sel].options.len();
            return match key {
                Key::Up => {
                    self.list = Some((i + n - 1) % n);
                    FormAction::Redraw
                }
                Key::Down => {
                    self.list = Some((i + 1) % n);
                    FormAction::Redraw
                }
                Key::Enter => {
                    self.fields[self.sel].value = Value::Choice(i);
                    self.list = None;
                    FormAction::Changed
                }
                Key::Esc => self.cancel(),
                k => match crate::menu::pick(k) {
                    Some(i) if i < n => {
                        self.list = Some(i);
                        self.key(Key::Enter)
                    }
                    _ => FormAction::None,
                },
            };
        }
        let n = self.fields.len();
        match key {
            Key::Up => self.sel = (self.sel + n - 1) % n,
            Key::Down => self.sel = (self.sel + 1) % n,
            Key::Enter => return self.activate(),
            Key::Esc => return FormAction::Close,
            // Typing a digit or a sign on a number field starts editing it, as on HP OS.
            k if matches!(self.fields[self.sel].value, Value::Number(_))
                && (k.digit().is_some() || matches!(k, Key::Neg | Key::Minus | Key::Dot)) =>
            {
                let mut inp = TextInput::new();
                let _ = inp.key(k);
                self.edit = Some(inp);
            }
            _ => return FormAction::None,
        }
        self.error = None;
        FormAction::Redraw
    }

    /// Choice rows on screen at once; longer lists scroll.
    fn list_rows(&self) -> usize {
        self.fields[self.sel].options.len().min(((BOTTOM - TOP) / ROW) as usize)
    }

    /// The open list goes under its field, or higher when it would not fit.
    fn list_top(&self) -> i32 {
        let under = TOP + (self.sel - self.first()) as i32 * FIELD_H + FIELD_H;
        under.min(BOTTOM - self.list_rows() as i32 * ROW - 2).max(TOP)
    }

    /// The first option on screen in the open list.
    fn list_first(&self, cur: usize) -> usize {
        cur.saturating_sub(self.list_rows().saturating_sub(1))
    }

    pub fn draw(&self, fb: &mut Framebuffer, sys: &System) {
        let t = sys.theme;
        let label = MonoTextStyle::new(LABEL, t.muted);
        let field_x = LABEL_RIGHT + 6;
        let first = self.first();
        for (i, f) in self.fields.iter().enumerate().skip(first).take(SHOWN) {
            let y = TOP + (i - first) as i32 * FIELD_H;
            let on = i == self.sel;
            let l = alloc::format!("{}:", f.label);
            // A long label keeps its end, the colon by the field.
            let skip = l.chars().count() - crate::font::fit(&l, LABEL_RIGHT - 4).min(l.chars().count());
            let l: String = l.chars().skip(skip).collect();
            text(fb, &l, Point::new(LABEL_RIGHT - text_width(&l, label), y + 3), label);
            let w = WIDTH_I - 6 - field_x;
            let r = Rectangle::new(Point::new(field_x, y), Size::new(w as u32, (FIELD_H - 2) as u32));
            let _ = r.into_styled(PrimitiveStyle::with_stroke(if on { t.ink } else { t.hair }, 1)).draw(fb);
            match (&self.edit, on) {
                (Some(inp), true) => {
                    fill(fb, r, t.paper);
                    let _ = r.into_styled(PrimitiveStyle::with_stroke(t.accent, 1)).draw(fb);
                    draw_line_in(fb, inp, "", field_x + 4, field_x + w - 4, y + (FIELD_H - 2 - CH) / 2, sys);
                }
                _ => {
                    let st = MonoTextStyle::new(BODY, t.ink);
                    let s = f.shown();
                    let s: String = s.chars().take(crate::font::fit(&s, w - 8)).collect();
                    text(fb, &s, Point::new(field_x + 4, y + (FIELD_H - 2 - CH) / 2), st);
                }
            }
        }
        // The open choice list, under its field.
        if let Some(cur) = self.list {
            let f = &self.fields[self.sel];
            let top = self.list_top();
            let w =
                (f.options.iter().map(|o| crate::font::width(o)).max().unwrap_or(20) + 30).min(WIDTH_I - 6 - field_x);
            let rows = self.list_rows();
            let r = Rectangle::new(Point::new(field_x, top), Size::new(w as u32, (rows as i32 * ROW + 2) as u32));
            fill(fb, r, t.paper);
            let _ = r.into_styled(PrimitiveStyle::with_stroke(t.ink, 1)).draw(fb);
            let first = self.list_first(cur);
            for (k, o) in f.options.iter().enumerate().skip(first).take(rows) {
                let y = top + 1 + (k - first) as i32 * ROW;
                let hl = k == cur;
                if hl {
                    fill(fb, Rectangle::new(Point::new(field_x + 1, y), Size::new(w as u32 - 2, ROW as u32)), t.sel);
                }
                let ink = if hl { t.sel_ink } else { t.ink };
                if f.value == Value::Choice(k) {
                    text(fb, "*", Point::new(field_x + 4, y + 1), MonoTextStyle::new(BODY, ink));
                }
                text(fb, o, Point::new(field_x + 16, y + 1), MonoTextStyle::new(BODY, ink));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clipboard::Clip;

    fn form() -> Form {
        Form::new(alloc::vec![
            Field::number("X", "a number", 2.5),
            Field::text("Name", "a name", "abc"),
            Field::toggle("On", "", true)
        ])
    }

    #[test]
    fn copy_and_paste_on_fields() {
        let mut sys = System::default();
        let mut f = form();
        assert!(f.clip(Clip::Copy, &mut sys), "the number chosen");
        assert_eq!(sys.clipboard, "2.5");
        f.handle(Event::Key { key: Key::Down, pressed: true }, &sys);
        assert!(f.clip(Clip::Paste, &mut sys), "paste starts typing the text field");
        assert!(f.editing());
        assert_eq!(f.handle(Event::Key { key: Key::Enter, pressed: true }, &sys), FormAction::Changed);
        assert_eq!(f.value("Name"), Some(&Value::Text("2.5".into())));
        f.handle(Event::Key { key: Key::Down, pressed: true }, &sys);
        assert!(!f.clip(Clip::Copy, &mut sys) && !f.clip(Clip::Paste, &mut sys), "nothing on a toggle");
    }

    #[test]
    fn selecting_in_a_field_being_typed() {
        let mut sys = System::default();
        let mut f = form();
        let key = |f: &mut Form, k| f.handle(Event::Key { key: k, pressed: true }, &System::default());
        key(&mut f, Key::Enter); // edit 2.5
        for k in [Key::Shift, Key::Left, Key::Left] {
            key(&mut f, k);
        }
        assert_eq!(key(&mut f, Key::Esc), FormAction::Redraw, "Esc ends the selection");
        assert!(f.editing(), "still typing");
        for k in [Key::Shift, Key::Up] {
            key(&mut f, k);
        }
        assert!(f.clip(Clip::Cut, &mut sys));
        assert_eq!(sys.clipboard, "2");
        assert!(f.clip(Clip::Paste, &mut sys));
        key(&mut f, Key::D0);
        assert_eq!(key(&mut f, Key::Enter), FormAction::Changed);
        assert_eq!(f.number("X"), 20.5);
    }
}
