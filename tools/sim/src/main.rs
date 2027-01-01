//! `prisme-sim`: run Pr1sme payload code on the desktop (ADR-0010, tier 1).
//!
//! The G2 panel (320×240) in a window, scaled. Keys are read as the **characters your keyboard
//! layout types** (AZERTY, QWERTZ… all work) and turned into the G2 keys that type them; held
//! keys repeat. The left mouse button is the finger, the wheel is a pinch. Suspend shows a dark
//! panel until any key.
//!
//! The calculator code runs on its own thread and gets events through a channel, so the window
//! never drops input while a screen is being drawn.
//!
//! `cargo run -p prisme-sim` (options: `-- --dark`, `-- --scale 1|2|3|4`, `-- --mem`,
//! `-- --nand`, `-- --real-shell`). `--nand` acts as after a NAND boot (Pr1sme installed, HP OS
//! erased: Off's question and Settings say so); by default the simulator is a RAM boot.
//!
//! The Shell app is the built-in shell, as in the tests. `--real-shell` (Linux only, off by
//! default) makes it a terminal running your own `$SHELL -l` on a pseudo-terminal, starting in
//! the files' home folder, as the calculator does: a real shell of your computer, as you, with
//! the same exam rule (never during an exam).
//!
//! Files are kept on disk, in `$XDG_DATA_HOME/pr1sme-sim` (default `~/.local/share/pr1sme-sim`),
//! as on the calculator: the apps and Python scripts share them, and they survive a restart.
//! `--mem` keeps them in memory instead (lost at exit; scripts then see no files).

mod keymap;
mod pckeys;

use std::num::NonZeroU32;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use prisme_hal::{Battery, BootSource, Clock, Event, Framebuffer, Platform, TouchPhase, HEIGHT, WIDTH};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
use winit::keyboard::ModifiersState;
use winit::window::{Window, WindowId};

/// Window → calculator.
enum ToCalc {
    Event(Event),
    /// Any key while suspended.
    Wake,
    Closed,
}

/// Calculator → window.
#[derive(Debug)]
enum ToWindow {
    Frame,
    Sleep,
    /// The calculator stopped (Settings > Restart to HP OS or into USB loading mode): close the window.
    Quit,
}

/// What the calculator thread sees: a [`Platform`] fed by the window.
struct Sim {
    fb: Framebuffer,
    shown: Arc<Mutex<Vec<u32>>>,
    rx: Receiver<ToCalc>,
    proxy: EventLoopProxy<ToWindow>,
    open: Arc<AtomicBool>,
    backlight: u8,
    /// When the simulator started: [`Platform::millis`] counts from here.
    start: Instant,
    /// `--real-shell`: where the Shell app's real shell starts.
    shell_home: Option<std::path::PathBuf>,
    /// `--nand`: act as after a NAND boot (no HP OS); otherwise a RAM boot.
    boot: BootSource,
    /// Time spent suspended (Off), for the made-up power readout.
    asleep: Duration,
}

impl Sim {
    fn publish(&mut self) {
        let level = (self.backlight as u32 + 30).min(255);
        let dim = |c: u8| (c as u32 * level / 255) as u8;
        let mut out = self.shown.lock().expect("frame lock");
        for (dst, [r, g, b]) in out.iter_mut().zip(self.fb.to_rgb888()) {
            *dst = (dim(r) as u32) << 16 | (dim(g) as u32) << 8 | dim(b) as u32;
        }
        drop(out);
        let _ = self.proxy.send_event(ToWindow::Frame);
    }
}

impl Platform for Sim {
    fn framebuffer(&mut self) -> &mut Framebuffer {
        &mut self.fb
    }

    fn present(&mut self) {
        self.publish();
    }

    fn next_event(&mut self, timeout_ms: Option<u32>) -> Option<Event> {
        let msg = match timeout_ms {
            Some(ms) => match self.rx.recv_timeout(Duration::from_millis(ms as u64)) {
                Ok(m) => m,
                Err(RecvTimeoutError::Timeout) => return None,
                Err(RecvTimeoutError::Disconnected) => ToCalc::Closed,
            },
            None => self.rx.recv().unwrap_or(ToCalc::Closed),
        };
        match msg {
            ToCalc::Event(e) => Some(e),
            ToCalc::Wake => None,
            ToCalc::Closed => {
                self.open.store(false, Ordering::SeqCst);
                None
            }
        }
    }

    fn set_backlight(&mut self, level: u8) {
        self.backlight = level;
        self.publish();
    }

    fn suspend(&mut self) {
        let _ = self.proxy.send_event(ToWindow::Sleep);
        let t0 = Instant::now();
        // Sleep until a key (the window sends Wake) or the window closes.
        loop {
            match self.rx.recv() {
                Ok(ToCalc::Wake) => break,
                Ok(ToCalc::Closed) | Err(_) => {
                    self.open.store(false, Ordering::SeqCst);
                    break;
                }
                Ok(ToCalc::Event(_)) => {}
            }
        }
        self.asleep += t0.elapsed();
    }

    fn boot_source(&self) -> BootSource {
        self.boot
    }

    fn battery(&self) -> Option<Battery> {
        Some(Battery { percent: 87, charging: false, plugged: false, full: false })
    }

    /// A made-up calculator ([`prisme_hal::power::Fake`]): Settings > Power has something to show.
    fn power(&self) -> Option<prisme_hal::PowerReadout> {
        let asleep = self.asleep.as_millis() as u64;
        let awake = (self.start.elapsed().as_millis() as u64).saturating_sub(asleep);
        Some(prisme_hal::power::Fake::default().read(awake, asleep))
    }

    fn clock(&self) -> Option<Clock> {
        let now = jiff::Zoned::now();
        Some(Clock {
            year: now.year() as u16,
            month: now.month() as u8,
            day: now.day() as u8,
            hour: now.hour() as u8,
            minute: now.minute() as u8,
        })
    }

    fn millis(&self) -> Option<u64> {
        Some(self.start.elapsed().as_millis() as u64)
    }

    fn is_open(&self) -> bool {
        self.open.load(Ordering::SeqCst)
    }

    #[cfg(target_os = "linux")]
    fn terminal(&self) -> Option<prisme_hal::PtySpawn> {
        let home = self.shell_home.as_deref()?;
        Some(prisme_hal_linux::pty::spawner(prisme_hal_linux::pty::ShellConfig::login(home)))
    }
}

/// The window side.
struct Ui {
    scale: u32,
    window: Option<Rc<Window>>,
    surface: Option<softbuffer::Surface<Rc<Window>, Rc<Window>>>,
    shown: Arc<Mutex<Vec<u32>>>,
    tx: Sender<ToCalc>,
    modifiers: ModifiersState,
    cursor: (u16, u16),
    finger: bool,
    sleeping: bool,
}

impl Ui {
    fn send(&self, e: Event) {
        let _ = self.tx.send(ToCalc::Event(e));
    }

    fn panel_pos(&self, x: f64, y: f64) -> (u16, u16) {
        let s = self.scale as f64 * self.window.as_ref().map_or(1.0, |w| w.scale_factor());
        ((x / s).clamp(0.0, (WIDTH - 1) as f64) as u16, (y / s).clamp(0.0, (HEIGHT - 1) as f64) as u16)
    }

    fn redraw(&mut self) {
        let (Some(window), Some(surface)) = (&self.window, &mut self.surface) else { return };
        let size = window.inner_size();
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else { return };
        if surface.resize(w, h).is_err() {
            return;
        }
        let Ok(mut buf) = surface.buffer_mut() else { return };
        let frame = self.shown.lock().expect("frame lock");
        let (bw, bh) = (size.width as usize, size.height as usize);
        for y in 0..bh {
            let sy = (y * HEIGHT as usize / bh).min(HEIGHT as usize - 1);
            for x in 0..bw {
                let sx = (x * WIDTH as usize / bw).min(WIDTH as usize - 1);
                buf[y * bw + x] = if self.sleeping { 0 } else { frame[sy * WIDTH as usize + sx] };
            }
        }
        drop(frame);
        let _ = buf.present();
    }
}

impl ApplicationHandler<ToWindow> for Ui {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("Pr1sme simulator (HP Prime G2) - F1 Help, F2 Apps, F12 On")
            .with_inner_size(LogicalSize::new(WIDTH * self.scale, HEIGHT * self.scale))
            .with_resizable(false);
        let window = match el.create_window(attrs) {
            Ok(w) => Rc::new(w),
            Err(e) => {
                eprintln!("cannot open a window: {e}");
                el.exit();
                return;
            }
        };
        let context = softbuffer::Context::new(window.clone()).expect("display connection");
        self.surface = Some(softbuffer::Surface::new(&context, window.clone()).expect("drawing surface"));
        self.window = Some(window);
    }

    fn user_event(&mut self, el: &ActiveEventLoop, msg: ToWindow) {
        match msg {
            ToWindow::Sleep => self.sleeping = true,
            ToWindow::Quit => {
                el.exit();
                return;
            }
            ToWindow::Frame => {}
        }
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => {
                let _ = self.tx.send(ToCalc::Closed);
                el.exit();
            }
            WindowEvent::RedrawRequested => self.redraw(),
            WindowEvent::ModifiersChanged(m) => self.modifiers = m.state(),
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                if self.sleeping {
                    // Any key wakes the calculator and does nothing else.
                    if !event.repeat {
                        self.sleeping = false;
                        let _ = self.tx.send(ToCalc::Wake);
                    }
                    return;
                }
                // Held keys repeat: every press, first or repeated, types again.
                let (ctrl, shift) = (self.modifiers.control_key(), self.modifiers.shift_key());
                for ev in keymap::translate(&event.logical_key, event.text.as_deref(), ctrl, shift) {
                    self.send(ev);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = self.panel_pos(position.x, position.y);
                if self.finger {
                    self.send(Event::Touch { x: self.cursor.0, y: self.cursor.1, phase: TouchPhase::Move });
                }
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => {
                if self.sleeping {
                    if state == ElementState::Pressed {
                        self.sleeping = false;
                        let _ = self.tx.send(ToCalc::Wake);
                    }
                    return;
                }
                self.finger = state == ElementState::Pressed;
                let phase = if self.finger { TouchPhase::Down } else { TouchPhase::Up };
                self.send(Event::Touch { x: self.cursor.0, y: self.cursor.1, phase });
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let dy = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y as f64,
                    MouseScrollDelta::PixelDelta(p) => p.y,
                };
                if dy != 0.0 {
                    let scale_milli = if dy > 0.0 { 1250 } else { 800 };
                    // No fingers, so no direction: apps zoom both axes (or their chosen one).
                    let (x, y) = self.cursor;
                    self.send(Event::Pinch { x, y, scale_milli, spread: (0, 0), change: (0, 0) });
                }
            }
            _ => {}
        }
    }
}

fn usage() -> ! {
    eprintln!("usage: prisme-sim [--dark] [--scale 1|2|3|4] [--mem] [--nand] [--real-shell (Linux)]");
    std::process::exit(2)
}

/// The folder the simulator keeps its files in.
fn data_dir() -> Option<std::path::PathBuf> {
    let base = match std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        Some(d) => d.into(),
        None => std::path::PathBuf::from(std::env::var_os("HOME")?).join(".local/share"),
    };
    Some(base.join("pr1sme-sim"))
}

/// The apps' files: on disk as on the calculator (scripts share them), or in memory (`--mem`).
fn files(mem: bool) -> prisme_fs::SharedFs {
    if mem {
        return prisme_fs::shared();
    }
    let Some(dir) = data_dir() else {
        eprintln!("no HOME: files in memory");
        return prisme_fs::shared();
    };
    match prisme_fs::DiskFs::open_seeded(&dir) {
        Ok(d) => {
            eprintln!("files in {}", dir.display());
            let files = prisme_python::process::Files::under(d.root(), &prisme_launcher::EXAM_STORES);
            prisme_python::process::set_files(Some(files));
            Rc::new(std::cell::RefCell::new(d))
        }
        Err(e) => {
            eprintln!("cannot use {} ({e}): files in memory", dir.display());
            prisme_fs::shared()
        }
    }
}

fn main() {
    let mut scale = 2;
    let mut theme = prisme_launcher::LIGHT;
    let mut mem = false;
    let mut real_shell = false;
    let mut boot = BootSource::Ram;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--dark" => theme = prisme_launcher::DARK,
            "--mem" => mem = true,
            "--nand" => boot = BootSource::Nand,
            "--real-shell" if cfg!(target_os = "linux") => real_shell = true,
            "--scale" => match args.next().and_then(|s| s.parse().ok()) {
                Some(s @ 1..=4) => scale = s,
                _ => usage(),
            },
            _ => usage(),
        }
    }

    let event_loop = EventLoop::<ToWindow>::with_user_event().build().unwrap_or_else(|e| {
        eprintln!("cannot start the window system: {e}");
        std::process::exit(1)
    });
    let shown = Arc::new(Mutex::new(vec![0u32; (WIDTH * HEIGHT) as usize]));
    let open = Arc::new(AtomicBool::new(true));
    let (tx, rx) = channel();

    // The calculator runs on its own thread.
    let mut sim = Sim {
        fb: Framebuffer::new(),
        shown: shown.clone(),
        rx,
        proxy: event_loop.create_proxy(),
        open: open.clone(),
        backlight: 255,
        start: Instant::now(),
        shell_home: None,
        boot,
        asleep: Duration::ZERO,
    };
    if real_shell {
        let home = data_dir()
            .filter(|_| !mem)
            .map(|d| d.join("home/user"))
            .or_else(|| std::env::var_os("HOME").map(Into::into))
            .unwrap_or_else(|| "/".into());
        eprintln!("--real-shell: the Shell app runs $SHELL -l in {}", home.display());
        sim.shell_home = Some(home);
    }
    let quit = event_loop.create_proxy();
    let calc = std::thread::spawn(move || {
        // One filesystem for every start: Restart Pr1sme keeps the files, as on the device.
        let fs = files(mem);
        let ended = loop {
            match prisme_launcher::run_logged(&mut sim, theme, fs.clone(), &mut |line| eprintln!("{line}")) {
                // The device's session script starts pr1sme again; here the launcher starts
                // again in-process, on the same files (settings and apps start fresh).
                prisme_launcher::Ended::RestartPr1sme => eprintln!("Simulator: restarting Pr1sme (files kept)."),
                ended => break ended,
            }
        };
        // There is no HP OS or boot ROM here: say what the calculator would do, and close like
        // Pr1sme.
        let what = match ended {
            prisme_launcher::Ended::RestartToHpOs => Some("restart the calculator into HP OS"),
            prisme_launcher::Ended::RestartToUsbLoading => Some("restart the calculator into USB loading mode"),
            prisme_launcher::Ended::Closed | prisme_launcher::Ended::RestartPr1sme => None,
        };
        if let Some(what) = what {
            eprintln!("Simulator: this would {what}. Closing the simulator.");
            let _ = quit.send_event(ToWindow::Quit);
        }
    });

    let mut ui = Ui {
        scale,
        window: None,
        surface: None,
        shown,
        tx,
        modifiers: ModifiersState::empty(),
        cursor: (0, 0),
        finger: false,
        sleeping: false,
    };
    if let Err(e) = event_loop.run_app(&mut ui) {
        eprintln!("window system error: {e}");
    }
    let _ = ui.tx.send(ToCalc::Closed);
    let _ = calc.join();
}
