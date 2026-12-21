//! Navigate from PandaMart to the game's My Vehicles page. Only the
//! player can press Request and accept the delivery fee. This code never
//! creates a vehicle, changes a garage slot or buys anything.

use super::super::{menu::{CONFIRM, DOWN, LEFT, RIGHT, UP}, phoneapp};
use super::Screen;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const MY_VEHICLES: Screen = Screen::App(0x824b_06cf);
pub const FIRST: u32 = 0x5641_0000;

pub(super) fn is_action(key: u32) -> bool {
    key & 0xffff_0000 == FIRST
}

const HOLD: Duration = Duration::from_millis(120);
const RELEASE: Duration = Duration::from_millis(220);
static ROUTE: Mutex<Option<Route>> = Mutex::new(None);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Step {
    Release,
    Home,
    Opening,
    Rows,
    Scroll(usize),
    Handoff,
}

struct Route {
    model: u32,
    step: Step,
    started: Instant,
    changed: Instant,
    // A real focus event is required before opening slot 1. The initial
    // estimate only chooses which direction to try first.
    initial: Option<u8>,
    focused: Option<u8>,
    rows: Vec<u32>,
    multiple: bool,
    pulse: Option<(u32, Screen, Instant)>,
    next: Instant,
}

impl Route {
    fn new(model: u32, now: Instant, initial: Option<u8>) -> Self {
        Self { model, step: Step::Release, started: now, changed: now, initial, focused: None, rows: Vec::new(), multiple: false, pulse: None, next: now }
    }

    fn press(&mut self, action: u32, screen: Screen, now: Instant) -> Option<u32> {
        self.pulse = Some((action, screen, now + HOLD));
        self.changed = now;
        Some(action)
    }

    fn add_row(&mut self, model: u32, now: Instant) {
        // Never scroll a list that the game has started rebuilding.
        if matches!(self.step, Step::Scroll(_)) {
            self.step = Step::Handoff;
        } else if matches!(self.step, Step::Opening | Step::Rows) {
            if self.rows.len() >= 256 {
                self.step = Step::Handoff;
                return;
            }
            self.rows.push(model);
            self.changed = now;
        }
    }

    /// None ends navigation. A zero is a neutral pad, including at least
    /// one release poll between actions even when the title hitches.
    fn advance(&mut self, now: Instant, screen: Screen) -> Option<u32> {
        if now.duration_since(self.started) > Duration::from_secs(90) {
            return None;
        }
        let expected = match self.step {
            Step::Release | Step::Home => screen == Screen::Home,
            Step::Opening => screen == Screen::Home || screen == MY_VEHICLES,
            Step::Rows | Step::Scroll(_) | Step::Handoff => screen == MY_VEHICLES,
        };
        if !expected {
            return None;
        }
        if let Some((action, on, until)) = self.pulse {
            if now < until && on == screen {
                return Some(action);
            }
            self.pulse = None;
            self.next = now + RELEASE;
            return Some(0);
        }
        if now < self.next {
            return Some(0);
        }
        let elapsed = now.duration_since(self.changed);
        match self.step {
            Step::Release => {
                self.step = Step::Home;
                self.next = now + RELEASE;
                self.changed = now;
                Some(0)
            }
            Step::Home => {
                let observed = self.focused.take();
                let Some(slot) = observed.or(self.initial.take()) else {
                    return (elapsed < Duration::from_secs(2)).then_some(0);
                };
                // My Vehicles is slot 1 in the four-column home grid.
                // If already there, step off and back for a fresh event.
                match slot {
                    1 if observed.is_some() => {
                        self.step = Step::Opening;
                        self.press(CONFIRM, screen, now)
                    }
                    0 => self.press(RIGHT, screen, now),
                    1..=3 => self.press(LEFT, screen, now),
                    4..=14 => self.press(UP, screen, now),
                    _ => None,
                }
            }
            Step::Opening => {
                if screen == MY_VEHICLES {
                    self.step = Step::Rows;
                    self.changed = now;
                }
                (elapsed < Duration::from_secs(8)).then_some(0)
            }
            Step::Rows => {
                if self.rows.is_empty() {
                    return (elapsed < Duration::from_secs(8)).then_some(0);
                }
                if elapsed < Duration::from_millis(1800) {
                    return Some(0);
                }
                let mut matches = self.rows.iter().enumerate().filter(|(_, model)| **model == self.model);
                let (at, _) = matches.next()?;
                let multiple = matches.next().is_some();
                tracing::info!("valet: model {:#x} in My Vehicles at row {at}, multiple {multiple}", self.model);
                // A model alone cannot identify which of two owned cars
                // the player wants. Leave the cursor on the first match.
                self.step = Step::Scroll(at);
                self.multiple = multiple;
                Some(0)
            }
            Step::Scroll(0) => {
                if self.multiple {
                    return None;
                }
                self.step = Step::Handoff;
                tracing::info!("valet: opening the vehicle page. Request and any fee are left to the player.");
                self.press(CONFIRM, screen, now)
            }
            Step::Scroll(n) => {
                self.step = Step::Scroll(n - 1);
                self.press(DOWN, screen, now)
            }
            Step::Handoff => None,
        }
    }
}

pub fn begin(model: u32) -> bool {
    if model == 0 || !phoneapp::is_open() || super::screen() != Screen::Home {
        return false;
    }
    let mut route = ROUTE.lock().unwrap_or_else(|e| e.into_inner());
    if route.is_some() {
        return false;
    }
    *route = Some(Route::new(model, Instant::now(), phoneapp::cursor()));
    true
}

pub(super) fn focused(slot: u8) {
    if let Some(route) = ROUTE.lock().unwrap_or_else(|e| e.into_inner()).as_mut()
        && route.step == Step::Home
    {
        route.focused = Some(slot);
    }
}

/// One model spoken by My Vehicles as it builds its list (shop::phone_list).
pub fn row(model: u32) {
    if let Some(route) = ROUTE.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        route.add_row(model, Instant::now());
    }
}

pub(in crate::settings) fn input(held: u32, anything: bool, menu_open: bool) -> Option<u32> {
    let mut session = ROUTE.lock().unwrap_or_else(|e| e.into_inner());
    let route = session.as_mut()?;
    let now = Instant::now();
    let screen = super::screen();
    let release = route.step == Step::Release;
    if release && held == CONFIRM && now.duration_since(route.started) < Duration::from_secs(3) && screen == Screen::Home {
        return Some(0);
    }
    if menu_open || anything || super::chooser_on() || release != phoneapp::is_open() {
        tracing::info!("valet: stopped after a player input or menu change");
        *session = None;
        return Some(0);
    }
    if release {
        phoneapp::close();
    } else {
        // Normal input polling is bypassed here, but the home icon still
        // needs to come off the texture when My Vehicles opens.
        let _ = phoneapp::poll(super::phone());
    }
    let result = route.advance(now, screen);
    if result.is_none() {
        tracing::info!("valet: navigation ended at {:?}, screen {screen:?}", route.step);
        *session = None;
    }
    Some(result.unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fresh_focus_and_rows_open_the_chosen_vehicle_but_never_request_it() {
        let start = Instant::now();
        let t = |ms| start + Duration::from_millis(ms);
        let mut r = Route::new(23, start, Some(0));
        r.add_row(23, start); // A previous visit to My Vehicles.
        assert_eq!(r.advance(t(0), Screen::Home), Some(0));
        assert_eq!(r.advance(t(230), Screen::Home), Some(RIGHT));
        r.focused = Some(1);
        assert_eq!(r.advance(t(380), Screen::Home), Some(0));
        assert_eq!(r.advance(t(610), Screen::Home), Some(CONFIRM));
        r.add_row(17, t(640));
        r.add_row(23, t(670));
        assert_eq!(r.advance(t(680), MY_VEHICLES), Some(0));
        assert_eq!(r.advance(t(950), MY_VEHICLES), Some(0));
        assert_eq!(r.advance(t(2800), MY_VEHICLES), Some(0));
        assert_eq!(r.advance(t(2810), MY_VEHICLES), Some(DOWN));
        assert_eq!(r.advance(t(3000), MY_VEHICLES), Some(0));
        assert_eq!(r.advance(t(3300), MY_VEHICLES), Some(CONFIRM));
        assert_eq!(r.advance(t(3600), MY_VEHICLES), Some(0));
        assert_eq!(r.advance(t(3900), MY_VEHICLES), None);
    }

    #[test]
    fn no_confirm_on_uncertain_home_focus_or_another_app() {
        let now = Instant::now();
        let mut r = Route::new(23, now, Some(1));
        assert_eq!(r.advance(now, Screen::Home), Some(0));
        assert_eq!(r.advance(now + RELEASE, Screen::Home), Some(LEFT));
        assert_eq!(r.advance(now + RELEASE + HOLD, Screen::Home), Some(0));
        assert_eq!(r.advance(now + Duration::from_secs(3), Screen::Home), None);
        r.focused = Some(1);
        assert_eq!(r.advance(now + Duration::from_secs(4), Screen::App(123)), None);
    }

    #[test]
    fn missing_duplicate_or_rebuilt_rows_leave_the_choice_to_the_player() {
        let now = Instant::now();
        let later = now + Duration::from_secs(2);
        let mut r = Route::new(23, now, None);
        r.step = Step::Rows;
        r.add_row(42, now);
        assert_eq!(r.advance(later, MY_VEHICLES), None);
        r.rows.clear();
        r.add_row(23, now);
        r.add_row(23, now);
        assert_eq!(r.advance(later, MY_VEHICLES), Some(0));
        assert_eq!(r.advance(later, MY_VEHICLES), None);
        r.multiple = false;
        r.add_row(30, later);
        assert_eq!(r.advance(later, MY_VEHICLES), None);
    }
}
