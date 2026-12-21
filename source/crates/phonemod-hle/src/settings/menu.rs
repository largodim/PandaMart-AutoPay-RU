//! The shop page of the mods-folder DLL: the Vehicles page of larp's menu
//! (crates\larp-hle\src\settings\menu.rs), with the same keys, rules and
//! text, without larp's settings pages. Drawn by `crate::overlay`; driven
//! by `crate::input` from the title's own pad reads.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use larp_i18n::{columns, fit, tr, tr_args, wrap_columns};

use super::{phoneapp, shop};

// Moving off the extra grid slot can require a short path of d-pad
// presses. Keep release gaps so the title sees separate moves.
static MOVES: Mutex<(Vec<u32>, Option<Instant>)> = Mutex::new((Vec::new(), None));
pub(super) fn give_presses(moves: &[u32]) {
    *MOVES.lock().unwrap_or_else(|e| e.into_inner()) = (moves.to_vec(), Some(Instant::now()));
}

pub(crate) fn navigation() -> Option<u32> {
    let mut state = MOVES.lock().unwrap_or_else(|e| e.into_inner());
    if !phoneapp::on_home() || shop::vise_managed() { state.1 = None; }
    let ms = state.1?.elapsed().as_millis();
    if let Some(&dir) = state.0.get((ms / 160) as usize) {
        Some(if ms % 160 < 80 { dir } else { 0 })
    } else { state.1 = None; None }
}
use crate::overlay::{self, Band, Panel, Row, Span, Tone};
pub(super) use crate::overlay as furniture_overlay;

pub const UP: u32 = 1;
pub const DOWN: u32 = 2;
pub const LEFT: u32 = 4;
pub const RIGHT: u32 = 8;
pub const CONFIRM: u32 = 0x10;
pub const BACK: u32 = 0x20;
pub const PREV_PAGE: u32 = 0x40;
pub const NEXT_PAGE: u32 = 0x80;
/// Opens the shop page while the phone shows its vehicle app.
pub const SHOP_KEY: u32 = 0x200;
pub const EDIT_FURNITURE: u32 = 0x400;
/// How long Y is held at a "Hold Y" line to act there (larp's DOOR_HOLD).
const DOOR_HOLD: Duration = Duration::from_millis(600);
/// A shorter press at such a line is given to the title on release, this long.
const TAP_GIVEN: Duration = Duration::from_millis(150);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Share {
    All,
    Nothing,
    NoY,
    WithY,
    Pad(u32),
}

const DIRECTIONS: u32 = UP | DOWN | LEFT | RIGHT;
const REPEAT_AFTER: Duration = Duration::from_millis(350);
const REPEAT_EVERY: Duration = Duration::from_millis(90);
const COLUMNS: u16 = 64;
const VISIBLE: usize = 14;
const LABEL_AT: u16 = 2;
const VALUE_AT: u16 = 34;
const STATUS_ROWS: usize = 4;

// The title may read its current pad followed by the previous sample.
// A replayed release must not re-arm a held press or move the native
// phone grid. The same current sample still drives normal held repeats.
#[derive(Default)]
struct PhoneReads {
    latest: u64,
    captured: bool,
    consumed_through: Option<u64>,
}

impl PhoneReads {
    fn history(&mut self, home: bool, stamp: u64) -> Option<Share> {
        if !home {
            *self = Self::default();
            return None;
        }
        if stamp < self.latest {
            return Some(if self.captured || self.consumed_through.is_some_and(|end| stamp <= end) {
                Share::Nothing
            } else {
                Share::All
            });
        }
        self.latest = stamp;
        None
    }

    fn finish(&mut self, open: bool, anything: bool) {
        // Consume the closing Back until release, then hand the grid
        // back immediately. The original pad binding remains authoritative.
        self.captured = open || (self.captured && anything);
        if self.captured {
            self.consumed_through = Some(self.latest);
        }
    }
}

static PHONE_KEYS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn phone_owns_keys() -> bool {
    // A hosted launch can precede the next pad read. Isolate the raw
    // keyboard copy as soon as the script opens the claimed phone page.
    let captured = PHONE_KEYS.load(std::sync::atomic::Ordering::Acquire)
        || (shop::vise_managed() && shop::phone_page_open());
    captured && !shop::vise_blocked() && matches!(shop::screen(), shop::Screen::Home | MY_VEHICLES)
}

// The vehicle list can also be built in the background. Only its actual
// screen may offer the legacy shortcut when the phone renderer is unavailable.
const MY_VEHICLES: shop::Screen = shop::Screen::App(0x824b_06cf);
const CLOSE: usize = 0;
const PRICE: usize = 1;
const FIRST_ITEM: usize = 2;

#[derive(Default)]
struct Menu {
    phone_reads: PhoneReads,
    panel: Option<shop::Screen>,
    dismissed: bool,
    closing: u32,
    held: u32,
    repeat: Option<(u32, Instant)>,
    swallow: bool,
    note: Option<String>,
    at: usize,
    top: usize,
    sure: bool,
    door_since: Option<Instant>,
    door_fired: bool,
    tap_until: Option<Instant>,
}

static MENU: Mutex<Menu> = Mutex::new(Menu {
    phone_reads: PhoneReads { latest: 0, captured: false, consumed_through: None },
    panel: None,
    dismissed: false,
    closing: 0,
    held: 0,
    repeat: None,
    swallow: false,
    note: None,
    at: 0,
    top: 0,
    sure: false,
    door_since: None,
    door_fired: false,
    tap_until: None,
});

fn menu() -> std::sync::MutexGuard<'static, Menu> {
    MENU.lock().unwrap_or_else(|e| e.into_inner())
}

/// Drawn again if the page shows (the purchase's line changed).
pub fn refresh() {
    let m = menu();
    if m.panel.is_some() {
        show_shop(&m);
    }
}

impl Menu {
    fn begin(&mut self, screen: shop::Screen) {
        self.panel = Some(screen);
        self.swallow = false;
        self.at = CLOSE;
        self.top = 0;
        self.sure = false;
        self.repeat = None;
        self.note = None;
    }

    fn dismiss(&mut self) {
        if self.panel == Some(shop::Screen::Home) {
            shop::set_phone_page(false);
        }
        self.dismissed |= self.panel.take() == Some(MY_VEHICLES);
        self.repeat = None;
        self.sure = false;
        self.note = None;
        self.closing = self.held & (BACK | CONFIRM);
    }

    fn sync(&mut self, screen: shop::Screen, vehicle: bool) {
        if self.panel.is_some_and(|origin| origin != screen || (origin == MY_VEHICLES && !vehicle)) {
            // A call, native Back or phone put-away must release gameplay
            // immediately, including an armed second press on a purchase.
            self.dismiss();
            self.closing = 0;
            self.phone_reads = PhoneReads::default();
        }
        if screen != MY_VEHICLES || !vehicle {
            self.dismissed = false;
        }
    }

    fn yield_phone(&mut self) {
        if self.panel.is_some() {
            self.dismiss();
        }
        self.swallow = false;
        self.closing = 0;
        self.phone_reads = PhoneReads::default();
    }

    fn closing_held(&mut self, held: u32) -> bool {
        self.closing &= held;
        self.closing != 0
    }

    fn fallback(&self, screen: shop::Screen, vehicle: bool, app_ready: bool) -> bool {
        screen == MY_VEHICLES && vehicle && !app_ready && !self.dismissed
    }
}

/// Refresh on actual page changes too, even with no new controller reads.
pub fn hint() {
    let mut m = menu();
    m.sync(shop::screen(), shop::phone());
    if shop::vise_blocked() {
        m.yield_phone();
    }
    if m.panel.is_none() {
        if shop::furniture::capturing() {
            m.swallow = false;
            m.closing = 0;
            m.phone_reads = PhoneReads::default();
        }
        PHONE_KEYS.store(m.phone_reads.captured, std::sync::atomic::Ordering::Release);
        show_hint(&m);
    }
}

// A VISE registration owns the entire home grid, even while our tile is
// off-page or its ID is suspended during a reload. The legacy observer
// without a registration still uses the standalone Y shortcut.
fn vise_grid(home: bool, registration: Option<u32>) -> bool {
    home && registration.is_some()
}

fn show_hint(m: &Menu) {
    if let Some(hud) = shop::furniture::hud() {
        overlay::show_editor(hud);
        return;
    }
    if let Some(panel) = shop::furniture::panel() {
        overlay::show(panel);
        return;
    }
    let screen = shop::screen();
    let home = screen == shop::Screen::Home;
    let line = if (shop::vise_blocked() && screen != shop::Screen::Away)
        || (home && shop::vise_managed()) || vise_grid(home, shop::vise_app()) {
        None
    } else if home && !phoneapp::is_open() {
        Some("Y   PandaMart".to_owned())
    } else if m.fallback(screen, shop::phone(), phoneapp::usable()) {
        Some(format!("Y   {}     B / Backspace   {}", tr("The full list"), tr("Close")))
    } else if screen == shop::Screen::Away {
        shop::door().filter(|_| !shop::door_native())
    } else { None };
    match line {
        Some(line) => {
            // (Cells, not characters: a Chinese character takes two.)
            let width = (columns(&line) as u16 + 3).max(30);
            overlay::show(Panel { columns: width, rows: vec![Row { band: Band::Title, spans: vec![span(1, line, Tone::Heading)] }] });
        }
        None => overlay::hide(),
    }
}

// Keep the active phone on a single axis until the thumb returns
// towards centre. A noisy sample near the threshold is not a new tap.
fn phone_stick([x, y]: [f32; 2], previous: u32) -> u32 {
    for (strength, dir) in [(x, RIGHT), (-x, LEFT), (y, UP), (-y, DOWN)] {
        if previous & dir != 0 && strength > 0.35 {
            return dir;
        }
    }
    if x.abs().max(y.abs()) < 0.62 {
        0
    } else if x.abs() > y.abs() {
        if x > 0.0 { RIGHT } else { LEFT }
    } else if y > 0.0 { UP } else { DOWN }
}

/// Translate a current pad reading and consume only the controls used by the mod.
pub fn input(buttons: u32, anything: bool, stamp: u64, [x, y]: [f32; 2]) -> Share {
    let mut m = menu();
    let screen = shop::screen();
    let home = screen == shop::Screen::Home;
    let phone = home || screen == MY_VEHICLES;
    // Give the peer even historical reads and the first Back/Y press.
    // No app, fallback panel, valet or chooser may consume that sample.
    if screen != shop::Screen::Away && shop::vise_blocked() {
        m.held = buttons;
        return Share::All;
    }
    if let Some(share) = m.phone_reads.history(phone, stamp) {
        return share;
    }
    let mut held = buttons;
    if home && phoneapp::is_open() {
        if buttons & DIRECTIONS == 0 {
            held |= phone_stick([x, y], m.held);
        }
    } else {
        for (on, action) in [(y > 0.5, UP), (y < -0.5, DOWN), (x < -0.5, LEFT), (x > 0.5, RIGHT)] {
            if on { held |= action; }
        }
    }
    let share = dispatch(&mut m, held, anything);
    if phone {
        let captured = m.panel.is_some() || phoneapp::is_open();
        m.phone_reads.finish(captured, anything && share == Share::Nothing);
    }
    PHONE_KEYS.store(m.phone_reads.captured, std::sync::atomic::Ordering::Release);
    share
}

fn dispatch(m: &mut Menu, held: u32, anything: bool) -> Share {
    let pressed = held & !m.held;
    m.held = held;
    // Swallow only the close button until it is released. A held stick
    // or trigger must not trap the player in a blank overlay.
    if m.closing_held(held) {
        return Share::Nothing;
    }
    if let Some(action) = shop::valet::input(held, anything, m.panel.is_some()) {
        m.swallow = true;
        return Share::Pad(action);
    }
    shop::note_y(held & SHOP_KEY != 0);
    shop::note_b(held & BACK != 0);
    if m.panel.is_none() && shop::chooser_on() {
        shop::note_chooser(pressed & (LEFT | RIGHT | CONFIRM | BACK));
        m.swallow = true;
        return Share::Nothing;
    }
    if phoneapp::poll(shop::phone()).is_some() && m.panel.is_none() {
        show_hint(m);
    }
    let home = phoneapp::on_home();
    let hosted = (home && shop::vise_managed()) || vise_grid(home, shop::vise_app());
    if m.panel.is_none() && phoneapp::is_open() {
        // The script tick can open a hosted app outside dispatch.
        if hosted && !m.phone_reads.captured {
            overlay::hide();
        }
        if phoneapp::input(held) {
            m.begin(shop::Screen::Home);
            show_shop(m);
        } else if !phoneapp::is_open() {
            if shop::vise_managed() {
                // A stick still off centre must not keep the grid captured.
                m.swallow = false;
                m.closing = if shop::furniture::capturing() { 0 } else { held & (BACK | CONFIRM) };
            } else {
                m.swallow = !shop::furniture::capturing();
            }
            show_hint(m);
        }
        return Share::Nothing;
    }
    if m.panel.is_none() && hosted {
        // Finish consuming the Back that closed our app, then leave
        // every button (including Y) to VISE and the other phone apps.
        m.swallow &= anything;
        return if m.swallow { Share::Nothing } else { Share::All };
    }
    if m.panel.is_none() && !m.swallow && pressed != 0 && home && phoneapp::usable() && !shop::catalog().is_empty() {
        if pressed & SHOP_KEY != 0 || phoneapp::home_press(pressed) {
            if !phoneapp::is_open() && pressed & SHOP_KEY != 0 { phoneapp::open(); }
            overlay::start();
            overlay::hide();
            return Share::Nothing;
        }
    }
    if m.panel.is_none() && m.fallback(shop::screen(), shop::phone(), phoneapp::usable()) {
        if pressed & BACK != 0 {
            m.dismissed = true;
            overlay::hide();
            // The hint is passive. Let native Back leave My Vehicles.
        } else if !m.swallow && pressed & SHOP_KEY != 0 && !shop::catalog().is_empty() {
            m.begin(MY_VEHICLES);
            show_shop(m);
            return Share::Nothing;
        }
    }
    let now = Instant::now();
    let y = held & SHOP_KEY != 0;
    let mut share = Share::All;
    if m.panel.is_none() && !shop::phone() && pressed & SHOP_KEY != 0 && shop::door_takes_y() {
        m.door_since = Some(now);
        m.door_fired = false;
    }
    if let (Some(since), true) = (m.door_since, y) {
        if !m.door_fired && shop::door_is_hold() && now.duration_since(since) >= DOOR_HOLD {
            m.door_fired = true;
            shop::press_door();
        }
        share = Share::NoY;
    } else if !y {
        if let Some(since) = m.door_since.take()
            && !m.door_fired
            && now.duration_since(since) < DOOR_HOLD
        {
            m.tap_until = Some(now + TAP_GIVEN);
            tracing::info!("menu: a tap of Y at a Hold Y line ({} ms) is given to the title", now.duration_since(since).as_millis());
        }
        m.door_fired = false;
    }
    if m.panel.is_none() {
        if m.swallow && anything {
            return Share::Nothing;
        }
        m.swallow = false;
        if share == Share::All && m.tap_until.is_some_and(|t| now < t) {
            return Share::WithY;
        }
        return share;
    }
    let mut act = pressed;
    match m.repeat {
        _ if pressed & DIRECTIONS != 0 => {
            let d = pressed & DIRECTIONS;
            m.repeat = Some((d & d.wrapping_neg(), now + REPEAT_AFTER));
        }
        Some((d, _)) if held & d == 0 => m.repeat = None,
        Some((d, at)) if now >= at => {
            act |= d;
            m.repeat = Some((d, now + REPEAT_EVERY));
        }
        _ => {}
    }
    if act != 0 {
        act_on(m, act);
        if m.panel.is_some() {
            show_shop(m);
        }
    }
    Share::Nothing
}

// Back wins over a simultaneous confirmation, even on a pending purchase.
fn wants_close(at: usize, act: u32) -> bool {
    act & BACK != 0 || (at == CLOSE && act & CONFIRM != 0)
}

fn act_on(m: &mut Menu, act: u32) {
    if wants_close(m.at, act) {
        m.dismiss();
        show_hint(m);
        return;
    }
    let list = shop::listed();
    let n = list.len() + FIRST_ITEM;
    m.at = m.at.min(n - 1);
    if act & EDIT_FURNITURE != 0
        && let Some(&e) = m.at.checked_sub(FIRST_ITEM).and_then(|i| list.get(i))
        && shop::live(e.key).edit_furniture
    {
        shop::furniture::request(e.key);
        m.dismiss();
        show_hint(m);
        return;
    }
    if m.sure {
        m.sure = false;
        if act & CONFIRM != 0
            && let Some(&e) = m.at.checked_sub(FIRST_ITEM).and_then(|i| list.get(i))
        {
            shop::want(e.key);
            let name = tr(&shop::shown(e));
            m.note = Some(tr_args("{0}: asked for.", &[name.as_str()]));
        }
        return;
    }
    m.note = None;
    if act & UP != 0 {
        m.at = (m.at + n - 1) % n;
    } else if act & DOWN != 0 {
        m.at = (m.at + 1) % n;
    } else if act & CONFIRM != 0 && m.at == PRICE {
        shop::set_free(!shop::free());
    } else if act & CONFIRM != 0 {
        m.sure = true;
    }
    let row = if m.at == CLOSE { "close" } else { "price" };
    tracing::info!("menu shop: at {}", m.at.checked_sub(FIRST_ITEM).and_then(|i| list.get(i)).map_or(row, |e| e.name.as_str()));
    if m.at < m.top {
        m.top = m.at;
    } else if m.at >= m.top + VISIBLE {
        m.top = m.at + 1 - VISIBLE;
    }
}

fn span(column: u16, text: impl Into<String>, tone: Tone) -> Span {
    Span { column, text: text.into(), tone }
}

fn row(band: Band, spans: Vec<Span>) -> Row {
    Row { band, spans }
}

pub(super) fn wrap(text: &str, width: usize) -> Vec<String> {
    wrap_columns(text, width)
}

fn show_shop(m: &Menu) {
    let list = shop::listed();
    let at = m.at.min(list.len() + FIRST_ITEM - 1);
    let mut rows = vec![row(Band::Title, vec![span(1, tr("Vehicle and house shop"), Tone::Heading), span(COLUMNS - 10, format!("{}/{}", at.saturating_sub(PRICE), list.len()), Tone::Dim)])];
    rows.push(row(Band::Rule, Vec::new()));
    for slot in 0..VISIBLE {
        let selected = m.top + slot == at;
        let band = if selected { Band::Selected } else { Band::Plain };
        if m.top + slot == CLOSE {
            rows.push(row(band, vec![span(LABEL_AT, tr("Close"), Tone::Heading), span(VALUE_AT, "A / Enter", Tone::Value)]));
            continue;
        }
        if m.top + slot == PRICE {
            let value = if shop::free() { tr("free (where the game allows it)") } else { tr("the game's price") };
            rows.push(row(band, vec![span(LABEL_AT, tr("Price"), if selected { Tone::Heading } else { Tone::Text }), span(VALUE_AT, value, Tone::Value)]));
            continue;
        }
        let Some(&e) = list.get(m.top + slot - FIRST_ITEM) else {
            rows.push(row(Band::Plain, Vec::new()));
            continue;
        };
        // (The label's own cells, so a long name stops before the value.)
        let label = fit(&tr(&shop::shown(e)), usize::from(VALUE_AT - LABEL_AT - 1));
        let mut spans = vec![span(LABEL_AT, label, if selected { Tone::Heading } else { Tone::Text })];
        if selected && m.sure {
            spans.push(span(VALUE_AT, tr("A again buys it"), Tone::Value));
        } else if selected && shop::live(e.key).edit_furniture {
            spans.push(span(VALUE_AT, format!("X   {}", tr("Edit furniture")), Tone::Value));
        }
        rows.push(row(band, spans));
    }
    rows.push(row(Band::Rule, Vec::new()));
    let mut lines = wrap_columns(&shop::status_text(), (COLUMNS - 2) as usize);
    lines.resize(STATUS_ROWS, String::new());
    for line in lines.into_iter().take(STATUS_ROWS) {
        rows.push(row(Band::Plain, vec![span(1, line, Tone::Now)]));
    }
    rows.push(row(Band::Plain, vec![span(1, m.note.clone().unwrap_or_default(), Tone::Later)]));
    rows.push(row(Band::Rule, Vec::new()));
    rows.push(row(Band::Plain, vec![span(1, tr("Up/Down move   A / Enter select   B / R / Backspace close"), Tone::Dim)]));
    overlay::show(Panel { columns: COLUMNS, rows });
}

#[cfg(test)]
mod phone_tests {
    use super::*;

    #[test]
    fn a_background_vehicle_list_never_offers_the_floating_shortcut() {
        use shop::Screen::{Away, App, Home};
        let mut m = Menu::default();
        for screen in [Away, Home, App(0xface_6fbe)] {
            assert!(!m.fallback(screen, true, false));
        }
        assert!(!m.fallback(MY_VEHICLES, true, true));
        assert!(!m.fallback(MY_VEHICLES, false, false));
        assert!(m.fallback(MY_VEHICLES, true, false));
        m.begin(MY_VEHICLES);
        m.dismiss();
        assert!(!m.fallback(MY_VEHICLES, true, false));
        m.sync(Away, true);
        assert!(m.fallback(MY_VEHICLES, true, false));
    }

    #[test]
    fn losing_the_origin_closes_the_panel_and_cancels_the_purchase() {
        use shop::Screen::{Away, Home};
        for (from, to, vehicle) in [(Home, Away, true), (MY_VEHICLES, Home, true), (MY_VEHICLES, MY_VEHICLES, false)] {
            let mut m = Menu::default();
            m.begin(from);
            m.phone_reads.finish(true, true);
            m.sure = true;
            m.held = CONFIRM;
            m.sync(to, vehicle);
            assert!(m.panel.is_none());
            assert!(!m.sure && !m.phone_reads.captured && m.closing == 0);
        }
    }

    #[test]
    fn closing_does_not_wait_for_the_stick_to_return_to_centre() {
        for key in [BACK, CONFIRM] {
            let mut m = Menu::default();
            m.begin(shop::Screen::Home);
            m.held = key | DOWN;
            m.dismiss();
            assert!(m.closing_held(key | DOWN));
            assert!(!m.closing_held(DOWN));
            assert!(!m.closing_held(key));
        }
    }

    #[test]
    fn close_is_the_first_selectable_row_and_back_beats_buy() {
        let mut m = Menu { at: 18, top: 14, ..Menu::default() };
        m.begin(shop::Screen::Home);
        assert_eq!((m.at, m.top), (0, 0));
        assert!(wants_close(m.at, CONFIRM));
        assert!(wants_close(FIRST_ITEM, BACK | CONFIRM | DOWN));
        assert!(!wants_close(PRICE, CONFIRM));
        assert!(!wants_close(FIRST_ITEM, CONFIRM));
    }

    #[test]
    fn overlay_handoff_yields_a_held_back_and_cancels_a_pending_buy() {
        let mut m = Menu::default();
        m.begin(shop::Screen::Home);
        m.held = BACK;
        m.swallow = true;
        m.sure = true;
        assert_eq!(m.phone_reads.history(true, 100), None);
        m.phone_reads.finish(true, true);
        m.yield_phone();
        assert!(!m.swallow && !m.sure && !m.closing_held(BACK));
        assert!(m.panel.is_none() && !m.phone_reads.captured);
        assert_eq!(m.phone_reads.history(true, 90), None);
    }

    #[test]
    fn only_a_hosted_grid_suppresses_the_home_shortcut_and_hint() {
        assert!(!vise_grid(true, None)); // standalone or legacy observer
        for id in [0x4c41_5001, u32::MAX] {
            assert!(vise_grid(true, Some(id)));
            assert!(!vise_grid(false, Some(id))); // vehicle panel and world holds
        }
    }

    #[test]
    fn phone_stick_filters_drift_and_diagonal_chatter() {
        assert_eq!(phone_stick([0.51, -0.32], 0), 0);
        assert_eq!(phone_stick([0.75, -0.69], 0), RIGHT);
        assert_eq!(phone_stick([0.42, -0.68], RIGHT), RIGHT);
        assert_eq!(phone_stick([0.33, -0.21], RIGHT), 0);
        assert_eq!(phone_stick([0.1, -0.92], 0), DOWN);
    }

    #[test]
    fn previous_pad_release_cannot_rearm_held_confirm_or_directions() {
        let mut r = PhoneReads::default();
        assert_eq!(r.history(true, 100), None);
        r.finish(true, true);
        assert_eq!(r.history(true, 90), Some(Share::Nothing));
        assert_eq!(r.latest, 100);
        assert_eq!(r.history(true, 100), None); // keep ordinary timed repeats
        assert_eq!(r.history(true, 110), None);
        r.finish(true, false);
        assert!(r.captured);
        assert_eq!(r.history(true, 100), Some(Share::Nothing));
    }

    #[test]
    fn raw_keyboard_copy_stays_hidden_through_back_not_next_grid_press() {
        let mut r = PhoneReads::default();
        assert_eq!(r.history(true, 10), None);
        r.finish(false, true);
        assert!(!r.captured);
        assert_eq!(r.history(true, 20), None);
        r.finish(true, true);
        assert!(r.captured);
        assert_eq!(r.history(true, 30), None);
        r.finish(false, true);
        assert!(r.captured);
        assert_eq!(r.history(true, 40), None);
        r.finish(false, false);
        assert!(!r.captured);
        assert_eq!(r.history(true, 30), Some(Share::Nothing));
        assert_eq!(r.history(true, 50), None);
        r.finish(false, true);
        assert!(!r.captured);
        assert_eq!(r.history(true, 40), Some(Share::All));
    }

    #[test]
    fn another_screen_immediately_releases_phone_input() {
        let mut r = PhoneReads::default();
        assert_eq!(r.history(true, 100), None);
        r.finish(true, true);
        assert_eq!(r.history(false, 90), None);
        assert!(!r.captured);
        assert_eq!(r.history(true, 80), None);
    }
}
