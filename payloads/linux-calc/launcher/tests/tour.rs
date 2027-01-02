//! A tour of every screen, light and dark, written to target/tour/ for review by eye.
//! Not a check: run it with `cargo test -p prisme-launcher --test tour -- --ignored`.

use std::path::PathBuf;

use prisme_hal::headless::write_png;
use prisme_hal::{Battery, Clock, Event, Framebuffer, Key, TouchPhase};
use prisme_launcher::Host;
use prisme_ui::{System, Theme, DARK, LIGHT};

fn key(k: Key) -> Event {
    Event::Key { key: k, pressed: true }
}
fn tap(x: u16, y: u16) -> Event {
    Event::Touch { x, y, phase: TouchPhase::Up }
}

fn host(theme: Theme) -> Host {
    let clock = Clock { year: 2026, month: 12, day: 17, hour: 14, minute: 32 };
    Host::new(System {
        theme,
        clock: Some(clock),
        battery: Some(Battery { percent: 87, charging: false, plugged: false, full: false }),
        ..System::default()
    })
}

fn keys_for(s: &str) -> Vec<Key> {
    const DIGITS: [Key; 10] =
        [Key::D0, Key::D1, Key::D2, Key::D3, Key::D4, Key::D5, Key::D6, Key::D7, Key::D8, Key::D9];
    let mut out = Vec::new();
    for c in s.chars() {
        let k = match c {
            '0'..='9' => DIGITS[c as usize - '0' as usize],
            '+' => Key::Plus,
            '-' => Key::Minus,
            '*' => Key::Multiply,
            '/' => Key::Divide,
            '^' => Key::Pow,
            '.' => Key::Dot,
            ' ' => Key::Space,
            '(' => Key::Paren,
            ',' => Key::Comma,
            '=' => {
                out.push(Key::Shift);
                Key::Dot
            }
            ')' => Key::Right,
            c if c.is_ascii_lowercase() => {
                out.push(Key::Alpha);
                Key::for_alpha(c).unwrap()
            }
            c if c.is_ascii_uppercase() => {
                out.extend([Key::Shift, Key::Alpha]);
                Key::for_alpha(c.to_ascii_lowercase()).unwrap()
            }
            c => panic!("no key for {c:?}"),
        };
        out.push(k);
    }
    out
}

fn typ(h: &mut Host, s: &str) {
    press(h, &keys_for(s));
}
fn line(h: &mut Host, s: &str) {
    typ(h, s);
    h.handle(key(Key::Enter));
}
/// Press and release each key, as the keyboard does.
fn press(h: &mut Host, ks: &[Key]) {
    for &k in ks {
        h.handle(key(k));
        h.handle(Event::Key { key: k, pressed: false });
    }
}

struct Shots(Vec<String>, &'static str);

impl Shots {
    fn shot(&mut self, h: &Host, name: &str) {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../target/tour");
        std::fs::create_dir_all(&dir).unwrap();
        let mut fb = Framebuffer::new();
        h.draw(&mut fb);
        let file = format!("{:02}-{}-{}.png", self.0.len(), name, self.1);
        write_png(&fb, &dir.join(&file)).unwrap();
        self.0.push(file);
    }
}

fn tour(theme: Theme, tag: &'static str) {
    let mut s = Shots(Vec::new(), tag);
    let mut h = host(theme);
    s.shot(&h, "library");
    // Home view: textbook, long result, error, fractions.
    h.handle(key(Key::Home));
    line(&mut h, "2^64");
    line(&mut h, "1/0");
    line(&mut h, "sqrt(2)*pi");
    typ(&mut h, "3");
    h.handle(key(Key::Divide));
    typ(&mut h, "4");
    s.shot(&h, "home-textbook");
    h.handle(key(Key::Enter));
    line(&mut h, "123456789*987654321");
    line(&mut h, "sin(30)+cos(");
    s.shot(&h, "home-more");
    // Algebraic and RPN.
    h.handle(tap(5 * 53 + 10, 232));
    line(&mut h, "(1+2)*3");
    s.shot(&h, "home-algebraic");
    h.handle(tap(5 * 53 + 10, 232));
    press(&mut h, &[Key::D3, Key::Enter, Key::D4, Key::Plus, Key::D2, Key::Multiply]);
    s.shot(&h, "home-rpn");
    h.handle(tap(5 * 53 + 10, 232));
    h.handle(tap(5 * 53 + 10, 232));
    // CAS: stand-in errors without Giac (CI build): show the "no engine" state.
    h.handle(key(Key::Cas));
    line(&mut h, "factor(x^2-1)");
    typ(&mut h, "int");
    s.shot(&h, "cas");
    h.handle(key(Key::Esc));
    // Graph.
    h.handle(key(Key::Apps));
    h.handle(key(Key::D3));
    s.shot(&h, "graph-plot");
    h.handle(key(Key::Enter));
    press(&mut h, &[Key::Right, Key::Right, Key::Right]);
    s.shot(&h, "graph-trace");
    h.handle(key(Key::Symb));
    s.shot(&h, "graph-symb");
    h.handle(key(Key::Down));
    h.handle(key(Key::Down));
    h.handle(key(Key::Enter));
    typ(&mut h, "y=1/x");
    s.shot(&h, "graph-edit");
    h.handle(key(Key::Enter));
    h.handle(key(Key::Num));
    s.shot(&h, "graph-num");
    h.handle(key(Key::Plot));
    // Python.
    h.handle(key(Key::Apps));
    h.handle(key(Key::D4));
    s.shot(&h, "python");
    // Shell.
    h.handle(key(Key::Apps));
    h.handle(key(Key::D5));
    line(&mut h, "ls -l");
    line(&mut h, "ps");
    line(&mut h, "cat nope");
    s.shot(&h, "shell");
    // Editor, Files.
    h.handle(key(Key::Apps));
    h.handle(key(Key::D6));
    s.shot(&h, "editor-open");
    h.handle(key(Key::Enter));
    s.shot(&h, "editor");
    h.handle(key(Key::Apps));
    h.handle(key(Key::D7));
    s.shot(&h, "files");
    h.handle(key(Key::Enter));
    s.shot(&h, "files-in");
    // Settings, About.
    press(&mut h, &[Key::Shift, Key::Home]);
    s.shot(&h, "settings");
    h.handle(key(Key::Apps));
    h.handle(key(Key::D9));
    s.shot(&h, "about");
    // Panel, exam.
    h.handle(key(Key::Apps));
    h.handle(tap(30, 6));
    s.shot(&h, "panel");
    h.handle(key(Key::Esc));
    h.sys.exam = true;
    h.handle(key(Key::Right));
    s.shot(&h, "library-exam");
    h.handle(key(Key::D5));
    s.shot(&h, "blocked");
}

#[test]
#[ignore]
fn tour_light_and_dark() {
    tour(LIGHT, "light");
    tour(DARK, "dark");
}

/// Every glyph of Prisme Sans and Prisme Sans Small, for work on the font:
/// `cargo test -p prisme-launcher --test tour specimen -- --ignored` writes target/tour/specimen.png.
#[test]
#[ignore]
fn specimen() {
    use embedded_graphics::pixelcolor::Rgb565;
    use embedded_graphics::prelude::*;
    let mut fb = Framebuffer::new();
    let _ = fb.clear(Rgb565::WHITE);
    let ink = Rgb565::BLACK;
    let lines = [
        " !\"#$%&'()*+,-./0123456789:;<=>?@",
        "ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`",
        "abcdefghijklmnopqrstuvwxyz{|}~",
        "πθ√≤≥≠×÷²³°±∞·— →←↑↓…≈∫∂□ éèêëàâçùûôîï ÉÀÇ",
        "αβγδεηκλμνρστφχψω ΓΔΛΠΣΩ  Σk²  Δx  ω=2πf",
        "Il1| O0o 5S 2Z 8B rn m gqpyj ij fl ff",
        "sin(30)+cos(x)^2 = 1.9142  f(x)=3x²-2",
        "Number format: Fixed 2. Angle: Radians",
    ];
    let mut y = 4;
    for l in lines {
        prisme_ui::font::draw(&mut fb, l, 4, y, ink);
        y += 13;
    }
    for l in [
        "0123456789 +-*/=()[] .,^!? xyzn",
        "abcdefghijklmnopqrstuvwxyz",
        "ABCDEFGHIJKLMNOPQRSTUVWXYZ πθ",
        "\"#$%&'`:;<>@\\_{|}~ ·×÷°±∞√≤≥≠≈∂… αβγδεηκλμνρστφχψω ΓΔΛΠΣΩ",
    ] {
        prisme_ui::font::draw_small(&mut fb, l, 4, y, ink);
        y += 9;
    }
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../target/tour");
    std::fs::create_dir_all(&dir).unwrap();
    write_png(&fb, &dir.join("specimen.png")).unwrap();
}
