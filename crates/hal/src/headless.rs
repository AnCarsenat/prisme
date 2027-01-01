//! Headless backend: no window, scripted input, PNG snapshots. Used by tests and CI (ADR-0010).

use std::collections::VecDeque;
use std::fs::File;
use std::io::BufWriter;
use std::path::Path;
use std::vec::Vec;

use crate::{Battery, BootSource, Clock, Event, Framebuffer, Key, Platform, TouchPhase, HEIGHT, WIDTH};

/// A [`Platform`] with no display: events come from a script, frames are kept in memory.
#[derive(Debug, Default)]
pub struct Headless {
    fb: Framebuffer,
    shown: Option<Framebuffer>,
    script: VecDeque<Event>,
    /// Number of [`Platform::present`] calls.
    pub presents: usize,
    /// Number of [`Platform::suspend`] calls (Off).
    pub suspends: usize,
    /// Number of [`Platform::screen_off`] calls (the On key).
    pub screen_offs: usize,
    /// Number of [`Platform::power_off`] calls (each returns `false`: the machine stays on).
    pub power_offs: usize,
    /// Last backlight level set.
    pub backlight: Option<u8>,
    /// Battery state to report.
    pub battery: Option<Battery>,
    /// Power readout to report ([`Platform::power`]; tests change it between events).
    pub power: Option<crate::PowerReadout>,
    /// The power readout after the next Off ([`Platform::suspend`] moves it to `power`): the
    /// time asleep and the charge it took.
    pub power_after_off: Option<crate::PowerReadout>,
    /// Time to report (fixed, so snapshots are reproducible).
    pub clock: Option<Clock>,
    /// Steady time to report, in milliseconds (fixed unless a test moves it).
    pub millis: Option<u64>,
    /// Boot source to report ([`Platform::boot_source`]; default: not known).
    pub boot: BootSource,
    /// Whether the files survive a power-off ([`Platform::files_kept`]; default: no).
    pub files_kept: bool,
}

impl Headless {
    pub fn new() -> Self {
        Self::default()
    }

    /// Queue events to be returned by `next_event`, in order.
    pub fn script(&mut self, events: impl IntoIterator<Item = Event>) -> &mut Self {
        self.script.extend(events);
        self
    }

    /// Queue a key tap (press then release).
    pub fn tap_key(&mut self, key: Key) -> &mut Self {
        self.script([Event::Key { key, pressed: true }, Event::Key { key, pressed: false }])
    }

    /// Queue a finger tap at (x, y).
    pub fn tap(&mut self, x: u16, y: u16) -> &mut Self {
        self.script([Event::Touch { x, y, phase: TouchPhase::Down }, Event::Touch { x, y, phase: TouchPhase::Up }])
    }

    /// What is on the "panel": the framebuffer as of the last `present`.
    pub fn shown(&self) -> Option<&Framebuffer> {
        self.shown.as_ref()
    }

    /// Write what is on the panel as a PNG.
    pub fn save_png(&self, path: &Path) -> std::io::Result<()> {
        let fb = self.shown.as_ref().unwrap_or(&self.fb);
        write_png(fb, path)
    }
}

/// Encode a framebuffer as an 8-bit RGB PNG.
pub fn write_png(fb: &Framebuffer, path: &Path) -> std::io::Result<()> {
    let file = BufWriter::new(File::create(path)?);
    let mut enc = png::Encoder::new(file, WIDTH, HEIGHT);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc.write_header().map_err(std::io::Error::other)?;
    let data: Vec<u8> = fb.to_rgb888().into_iter().flatten().collect();
    w.write_image_data(&data).map_err(std::io::Error::other)
}

/// Decode an 8-bit RGB PNG of the panel's size into RGB triples.
pub fn read_png_rgb(path: &Path) -> std::io::Result<Vec<[u8; 3]>> {
    let dec = png::Decoder::new(File::open(path)?);
    let mut reader = dec.read_info().map_err(std::io::Error::other)?;
    let mut buf = std::vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).map_err(std::io::Error::other)?;
    if info.width != WIDTH || info.height != HEIGHT || info.color_type != png::ColorType::Rgb {
        return Err(std::io::Error::other("not a 320x240 RGB PNG"));
    }
    Ok(buf[..info.buffer_size()].chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect())
}

impl Platform for Headless {
    fn framebuffer(&mut self) -> &mut Framebuffer {
        &mut self.fb
    }

    fn present(&mut self) {
        self.presents += 1;
        self.shown = Some(self.fb.clone());
    }

    fn next_event(&mut self, _timeout_ms: Option<u32>) -> Option<Event> {
        self.script.pop_front()
    }

    fn set_backlight(&mut self, level: u8) {
        self.backlight = Some(level);
    }

    fn suspend(&mut self) {
        self.suspends += 1;
        if let Some(r) = self.power_after_off.take() {
            self.power = Some(r);
        }
    }

    fn screen_off(&mut self) {
        self.screen_offs += 1;
    }

    fn power_off(&mut self) -> bool {
        self.power_offs += 1;
        false
    }

    fn boot_source(&self) -> BootSource {
        self.boot
    }

    fn files_kept(&self) -> bool {
        self.files_kept
    }

    fn battery(&self) -> Option<Battery> {
        self.battery
    }

    fn power(&self) -> Option<crate::PowerReadout> {
        self.power.clone()
    }

    fn clock(&self) -> Option<Clock> {
        self.clock
    }

    fn millis(&self) -> Option<u64> {
        self.millis
    }

    fn is_open(&self) -> bool {
        !self.script.is_empty()
    }
}
