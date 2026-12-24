//! The host's wait between ticks follows the app: a second when idle, what `next_tick` asks.

use prisme_hal::{Event, Framebuffer};
use prisme_launcher::Host;
use prisme_ui::{App, AppAction, System, IDLE_TICK_MS, MIN_TICK_MS};

/// Wants a tick at the next multiple of 250 ms on the steady clock.
struct Quarter;

impl App for Quarter {
    fn name(&self) -> &str {
        "Quarter"
    }
    fn softkeys(&self, _: &System) -> [&str; 6] {
        ["", "", "", "", "", "back"]
    }
    fn handle(&mut self, _: Event, _: &mut System) -> AppAction {
        AppAction::None
    }
    fn softkey(&mut self, _: usize, _: &mut System) -> AppAction {
        AppAction::None
    }
    fn draw(&self, _: &mut Framebuffer, _: &System) {}
    fn next_tick(&self, sys: &System) -> Option<u32> {
        sys.millis.map(|ms| (250 - ms % 250) as u32)
    }
}

#[test]
fn idle_host_waits_a_second() {
    let h = Host::new(System::default());
    assert_eq!(h.tick_wait(), IDLE_TICK_MS);
}

#[test]
fn the_app_on_screen_sets_the_wait() {
    let mut h = Host::new(System::default());
    h.open_app(Box::new(Quarter));
    assert_eq!(h.tick_wait(), IDLE_TICK_MS, "no steady clock: no hurry");
    h.sys.millis = Some(1100);
    assert_eq!(h.tick_wait(), 150);
    h.sys.millis = Some(1248);
    assert_eq!(h.tick_wait(), MIN_TICK_MS, "never under the floor");
}
