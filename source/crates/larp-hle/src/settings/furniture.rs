//! The phone hands off to the layout editor on the script thread. Keep one
//! copy of the held axes and collect button edges between script ticks.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use super::Screen;
use super::super::menu::{self, furniture_overlay::{Band, Panel, Row, Span, Tone}};

// GameInputGamepadButtons. The host has already mapped keys to these buttons.
const A: u32 = 0x4;
const B: u32 = 0x8;
const X: u32 = 0x10;
const Y: u32 = 0x20;
const UP: u32 = 0x40;
const DOWN: u32 = 0x80;
const LEFT: u32 = 0x100;
const RIGHT: u32 = 0x200;
const LB: u32 = 0x400;
const RB: u32 = 0x800;
const LS: u32 = 0x1000;
const RS: u32 = 0x2000;
const DISMISS: Duration = Duration::from_secs(4);
const HEARTBEAT: Duration = Duration::from_secs(2);
const RELEASE: Duration = Duration::from_millis(450);

#[derive(Default, Debug, Clone, Copy, PartialEq)]
pub struct Input {
    /// Right and forward in camera space.
    pub movement: [f32; 2],
    pub turn: f32,
    pub lift: f32,
    pub accept: bool,
    pub back: bool,
    pub store: bool,
    pub catalog: bool,
    pub select: i32,
    /// One step per D-pad edge, independent of continuous lift in a preview.
    pub department: i32,
    pub grid: bool,
    pub reset: bool,
}

/// The phone renders this snapshot without locking the live room or the save.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Product {
    pub kind: u16,
    pub name: &'static str,
    pub department: &'static str,
    pub price: u32,
    pub slots: usize,
    pub bought: usize,
    pub stored: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Store {
    pub home: Option<u32>,
    pub free: usize,
    pub items: Vec<Product>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ProductRequest {
    pub kind: u16,
    pub extra: bool,
    pub generation: u64,
    pub revision: u64,
}

#[derive(Default)]
struct Listing {
    store: Store,
    generation: u64,
    revision: u64,
}

impl Listing {
    fn select(&self, home: u32, kind: u16, extra: bool) -> Option<ProductRequest> {
        if home == 0 || self.store.home != Some(home) || self.store.items.get(kind as usize)?.kind != kind {
            return None;
        }
        Some(ProductRequest { kind, extra, generation: self.generation, revision: self.revision })
    }
}

static LISTING: LazyLock<Mutex<Listing>> = LazyLock::new(Default::default);

fn listing() -> MutexGuard<'static, Listing> {
    LISTING.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn publish_store(store: Store, generation: u64, revision: u64) {
    *listing() = Listing { store, generation, revision };
    // Invalidate only. Redrawing while ticking the room would invert the UI locks.
    super::super::phoneapp::refresh_pandakea();
}

pub fn store() -> Store {
    listing().store.clone()
}

#[derive(PartialEq, Eq)]
struct Catalog {
    items: Vec<(String, String, usize, usize)>,
    selected: usize,
}

#[derive(PartialEq, Eq)]
struct Hint {
    title: String,
    detail: String,
    controls: String,
    prompts: &'static [Prompt],
    valid: bool,
    catalog: Option<Catalog>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Phone(u32, Option<ProductRequest>),
    Editing,
    Closing,
}

struct Session {
    mode: Mode,
    until: Instant,
    stamp: Option<u64>,
    held: u32,
    sample: Option<Instant>,
    input: Input,
    hint: Option<Hint>,
}

impl Session {
    fn new(key: u32, now: Instant) -> Self {
        Self {
            mode: Mode::Phone(key, None),
            until: now + DISMISS,
            stamp: None,
            // Ignore the originating A (or X in the text list) until released.
            held: A | X,
            sample: None,
            input: Input::default(),
            hint: None,
        }
    }

    fn historical(&self, stamp: Option<u64>) -> bool {
        matches!((stamp, self.stamp), (Some(t), Some(last)) if t.wrapping_sub(last) >= 1u64 << 63)
    }

    fn finished(&self, now: Instant, buttons: u32, stamp: Option<u64>) -> bool {
        now >= self.until || (self.mode == Mode::Closing && buttons == 0 && !self.historical(stamp))
    }

    fn poll(&mut self, buttons: u32, stick: [f32; 2], stamp: Option<u64>, now: Instant, screen: Screen) -> u32 {
        // A GetPreviousReading after GetCurrentReading must not re-arm a press.
        if self.historical(stamp) {
            return 0;
        }
        self.stamp = stamp;
        let down = buttons & !self.held;
        self.held = buttons;
        if let Mode::Phone(..) = self.mode {
            // Back leaves My Vehicles for Home and leaves Home for the world.
            // Send separated taps only to those pages. Never generate a
            // gameplay button or dismiss another app that interrupted us.
            let ms = DISMISS.saturating_sub(self.until.saturating_duration_since(now)).as_millis();
            return match screen {
                Screen::Home | Screen::App(0x824b_06cf) if matches!(ms, 150..=270 | 850..=970) => B,
                Screen::Home | Screen::App(0x824b_06cf) => buttons & B,
                _ => 0,
            };
        }
        if self.mode == Mode::Editing {
            self.sample = Some(now);
            let [x, y] = stick;
            let len = x.hypot(y);
            let scale = if len.is_finite() && len > 0.2 { (len.min(1.0) - 0.2) / (0.8 * len) } else { 0.0 };
            let key = |v: u32| i32::from(buttons & v != 0);
            let cmd = &mut self.input;
            cmd.movement = if scale > 0.0 { [x * scale, y * scale] } else { [0.0; 2] };
            cmd.turn = (key(RB) - key(LB)) as f32;
            cmd.lift = (key(UP) - key(DOWN)) as f32;
            cmd.accept |= down & A != 0;
            cmd.back |= down & B != 0;
            cmd.store |= down & X != 0;
            cmd.catalog |= down & Y != 0;
            cmd.select += i32::from(down & RIGHT != 0) - i32::from(down & LEFT != 0);
            cmd.department += i32::from(down & DOWN != 0) - i32::from(down & UP != 0);
            cmd.grid |= down & LS != 0 && buttons & RS == 0;
            cmd.reset |= down & RS != 0 && buttons & LS == 0;
        }
        0
    }

    fn take(&mut self, now: Instant) -> Input {
        let mut value = std::mem::take(&mut self.input);
        if self.mode != Mode::Editing || now >= self.until {
            return Input::default();
        }
        if value.back {
            return Input { back: true, ..Input::default() };
        }
        if self.sample.is_some_and(|at| now.saturating_duration_since(at) < Duration::from_millis(250)) {
            self.input.movement = value.movement;
            self.input.turn = value.turn;
            self.input.lift = value.lift;
        } else {
            value.movement = [0.0; 2];
            value.turn = 0.0;
            value.lift = 0.0;
        }
        value
    }
}

static CAPTURE: AtomicBool = AtomicBool::new(false);
static SESSION: Mutex<Option<Session>> = Mutex::new(None);

fn session() -> MutexGuard<'static, Option<Session>> {
    SESSION.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn request(key: u32) {
    start_request(key, None);
}

/// Transfer one selection to the same editor used by an owned home's listing.
/// The script rechecks the room and save before showing a placement preview.
pub fn request_product(home: u32, kind: u16, extra: bool) {
    let selected = listing().select(home, kind, extra);
    if let Some(item) = selected {
        tracing::info!("Pandakea: preview requested for {home:#x}, kind {kind}, extra {extra}");
        start_request(home, Some(item));
    }
}

fn start_request(key: u32, product: Option<ProductRequest>) {
    let mut s = Session::new(key, Instant::now());
    s.mode = Mode::Phone(key, product);
    *session() = Some(s);
    CAPTURE.store(true, Ordering::Release);
    super::note_y(false);
    super::note_b(false);
    tracing::info!("furniture: edit requested for {key:#x}");
}

/// Only the script thread, after the native phone has gone away.
pub fn take_request() -> Option<(u32, Option<ProductRequest>)> {
    if !CAPTURE.load(Ordering::Acquire) || super::screen() != Screen::Away {
        return None;
    }
    let mut guard = session();
    let s = guard.as_mut()?;
    let Mode::Phone(key, item) = s.mode else { return None };
    let now = Instant::now();
    if now >= s.until {
        return None;
    }
    s.mode = Mode::Editing;
    s.until = now + HEARTBEAT;
    Some((key, item))
}

/// Renew on each editor tick. If the script stops, the next pad poll
/// returns control automatically. Drain the closing Back only briefly.
pub fn set_active(active: bool) {
    if !CAPTURE.load(Ordering::Acquire) && !active {
        return;
    }
    let mut guard = session();
    let now = Instant::now();
    if active {
        let s = guard.get_or_insert_with(|| Session::new(0, now));
        s.mode = Mode::Editing;
        s.until = now + HEARTBEAT;
        CAPTURE.store(true, Ordering::Release);
    } else if let Some(s) = guard.as_mut() && s.mode == Mode::Editing {
        s.mode = Mode::Closing;
        s.until = now + RELEASE;
        s.hint = None;
        drop(guard);
        menu::hint();
    }
}

pub fn take_input() -> Input {
    session().as_mut().map(|s| s.take(Instant::now())).unwrap_or_default()
}

/// Some(buttons) when the editor owns this reading. Keep only the
/// returned buttons and the original right-stick camera axes.
pub(crate) fn poll(buttons: u32, stick: [f32; 2], stamp: Option<u64>) -> Option<u32> {
    if !CAPTURE.load(Ordering::Acquire) {
        return None;
    }
    let screen = super::screen();
    let mut guard = session();
    let s = guard.as_mut()?;
    let now = Instant::now();
    if s.finished(now, buttons, stamp) {
        let expired = s.mode != Mode::Closing;
        *guard = None;
        CAPTURE.store(false, Ordering::Release);
        drop(guard);
        if expired {
            tracing::warn!("furniture: phone or editor timed out, releasing input");
            menu::hint();
        }
        return None;
    }
    Some(s.poll(buttons, stick, stamp, now, screen))
}

pub(crate) fn capturing() -> bool {
    CAPTURE.load(Ordering::Acquire) && session().as_ref().is_some_and(|s| Instant::now() < s.until)
}

/// Controller, mapped keyboard key and verb. The DLL and legacy editor
/// get their help text from the same actions as the current placement mode.
pub type Prompt = (&'static str, &'static str, &'static str);

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct EditorHud {
    pub title: String,
    pub detail: String,
    pub prompts: &'static [Prompt],
    pub valid: bool,
}

pub fn hud() -> Option<EditorHud> {
    if !CAPTURE.load(Ordering::Acquire) {
        return None;
    }
    let guard = session();
    let s = guard.as_ref()?;
    if Instant::now() >= s.until || s.mode != Mode::Editing {
        return None;
    }
    let h = s.hint.as_ref()?;
    h.catalog.is_none().then(|| EditorHud {
        title: h.title.clone(), detail: h.detail.clone(), prompts: h.prompts, valid: h.valid,
    })
}

pub fn hint(title: String, detail: String, prompts: &'static [Prompt], valid: bool) {
    // The older text renderer uses the same bindings and wraps them itself.
    let controls = prompts.iter().map(|(pad, _, verb)| format!("{pad}  {verb}")).collect::<Vec<_>>().join("   ");
    set_hint(Hint { title, detail, controls, prompts, valid, catalog: None });
}

/// One department at a time. Each row has a name, formatted price, total
/// purchased for this home and the number of those pieces in storage.
pub fn catalog(
    title: String,
    items: Vec<(String, String, usize, usize)>,
    selected: usize,
    detail: String,
    controls: String,
) {
    set_hint(Hint {
        title, detail, controls, prompts: &[], valid: true,
        catalog: Some(Catalog { items, selected }),
    });
}

fn set_hint(hint: Hint) {
    let mut guard = session();
    if let Some(s) = guard.as_mut() && s.mode == Mode::Editing && s.hint.as_ref() != Some(&hint) {
        s.hint = Some(hint);
        // The input path acquires the menu before this lock.
        drop(guard);
        menu::hint();
    }
}

fn catalog_panel(h: &Hint, catalog: &Catalog) -> Panel {
    const GREEN: Tone = Tone::Rgb([114, 235, 143]);
    const VISIBLE: usize = 5;
    let count = catalog.items.len();
    let cursor = catalog.selected.min(count.saturating_sub(1));
    // Keep the selected piece in the middle unless a department edge is near.
    let first = cursor.saturating_sub(VISIBLE / 2).min(count.saturating_sub(VISIBLE));
    let heading = if count > VISIBLE {
        format!("Item   {} / {count}", cursor + 1)
    } else {
        "Item".into()
    };
    let mut rows = Vec::with_capacity(VISIBLE + 6);
    let span = |column, text: &str, tone| Span { column, text: text.into(), tone };
    let right = |end: u16, text: &str, tone| {
        span(end.saturating_sub(text.chars().count() as u16), text, tone)
    };
    rows.push(Row { band: Band::Title, spans: vec![span(1, &h.title, GREEN)] });
    rows.push(Row {
        band: Band::Plain,
        spans: vec![
            span(3, &heading, Tone::Dim),
            right(41, "Price", Tone::Dim),
            right(51, "Bought", Tone::Dim),
            right(62, "Stored", Tone::Dim),
        ],
    });
    for (i, (name, price, owned, stored)) in catalog.items.iter().enumerate().skip(first).take(VISIBLE) {
        let selected = i == cursor;
        let tone = if selected { Tone::Heading } else { Tone::Text };
        let mut spans = Vec::with_capacity(5);
        if selected {
            spans.push(span(1, ">", GREEN));
        }
        let price = right(41, price, if selected { GREEN } else { tone });
        // Even the largest custom price needs a blank column before it.
        let width = usize::from(price.column.saturating_sub(4));
        if name.chars().count() > width {
            let short = name.chars().take(width.saturating_sub(3)).collect::<String>() + "...";
            spans.push(span(3, &short, tone));
        } else {
            spans.push(span(3, name, tone));
        }
        spans.push(price);
        spans.push(right(51, &owned.to_string(), tone));
        spans.push(right(62, &stored.to_string(), tone));
        rows.push(Row { band: if selected { Band::Selected } else { Band::Plain }, spans });
    }
    for (text, tone) in [
        (h.detail.as_str(), Tone::Heading),
        ("Left / Right  Items     Up / Down  Departments", Tone::Text),
        (h.controls.as_str(), Tone::Text),
        ("Arrows   Enter (A)   Backspace (B)   X   F (Y)", Tone::Dim),
    ] {
        // Keep the spacing between actions when they fit on one line.
        if text.chars().count() <= 62 {
            rows.push(Row { band: Band::Plain, spans: vec![span(1, text, tone)] });
        } else {
            for line in menu::wrap(text, 62) {
                rows.push(Row { band: Band::Plain, spans: vec![span(1, &line, tone)] });
            }
        }
    }
    Panel { columns: 64, rows }
}

pub(crate) fn panel() -> Option<Panel> {
    if !CAPTURE.load(Ordering::Acquire) {
        return None;
    }
    let guard = session();
    let s = guard.as_ref()?;
    if Instant::now() >= s.until || s.mode == Mode::Closing {
        return None;
    }
    let mut rows = Vec::new();
    let mut line = |text: &str, band: Band, tone: Tone| {
        for part in text.lines() {
            if part.chars().count() <= 62 {
                rows.push(Row { band: band.clone(), spans: vec![Span { column: 1, text: part.into(), tone }] });
            } else {
                for text in menu::wrap(part, 62) {
                    rows.push(Row { band: band.clone(), spans: vec![Span { column: 1, text, tone }] });
                }
            }
        }
    };
    if let Some(h) = &s.hint {
        if let Some(catalog) = &h.catalog {
            return Some(catalog_panel(h, catalog));
        }
        line(&h.title, Band::Title, Tone::Rgb(if h.valid { [114, 235, 143] } else { [255, 116, 113] }));
        line(&h.detail, Band::Plain, Tone::Heading);
        line(&h.controls, Band::Plain, Tone::Text);
        line("WASD move, Tab/Q turn, arrows lift or choose, mouse look", Band::Plain, Tone::Dim);
        line("Enter (A), Backspace (B), X, F (Y), Ctrl (LS), C (RS)", Band::Plain, Tone::Dim);
    } else {
        line("Edit furniture", Band::Title, Tone::Heading);
        line("B / Backspace   Put phone away", Band::Plain, Tone::Text);
    }
    Some(Panel { columns: 64, rows })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pandakea_requests_only_the_active_destination_and_valid_catalog_items() {
        let mut data = Listing {
            store: Store {
                home: Some(42),
                free: 4,
                items: vec![Product {
                    kind: 0, name: "Sofa", department: "Seating", slots: 1,
                    bought: 1, stored: 1, price: 1000,
                }],
            },
            generation: 7,
            revision: 44,
        };
        assert!(data.select(0, 0, false).is_none());
        assert!(data.select(43, 0, false).is_none());
        assert!(data.select(42, 1, false).is_none());
        for extra in [true, false] {
            assert_eq!(data.select(42, 0, extra), Some(ProductRequest {
                kind: 0, extra, generation: 7, revision: 44,
            }));
        }
        let template = data.store.items[0].clone();
        data.store.items.extend((1..=511).map(|kind| Product { kind, ..template.clone() }));
        for kind in [0, 254, 255, 256, 511] {
            assert_eq!(data.select(42, kind, true).unwrap().kind, kind);
        }
        assert!(data.select(42, 512, false).is_none());
        data.store.home = None;
        assert!(data.select(42, 0, true).is_none());
    }

    #[test]
    fn catalog_has_one_selection_and_aligned_prices_and_counts() {
        let h = Hint {
            title: "PandaMart Home  |  Tables".into(),
            detail: "Mansion space   20/21".into(),
            controls: "A  Retrieve    X  Preview new    Y  My furniture    B  Back".into(),
            valid: true,
            prompts: &[],
            catalog: Some(Catalog {
                items: vec![
                    ("Narrow table".into(), "$450".into(), 0, 0),
                    ("Coffee table".into(), "$1,000,000,000".into(), 256, 128),
                    ("Round table".into(), "$780".into(), 3, 1),
                    ("Side table".into(), "$300".into(), 2, 1),
                    ("Bedside lamp".into(), "$475".into(), 1, 0),
                ],
                selected: 1,
            }),
        };
        let panel = catalog_panel(&h, h.catalog.as_ref().unwrap());
        assert_eq!(panel.rows.len(), 11);
        let mut selected = panel.rows.iter().filter(|r| r.band == Band::Selected);
        assert_eq!(selected.next().unwrap().spans[1].text, "Coffee table");
        assert!(selected.next().is_none());
        for row in &panel.rows[1..7] {
            for (s, end) in row.spans.iter().rev().zip([62, 51, 41]) {
                assert_eq!(usize::from(s.column) + s.text.len(), end);
            }
            for pair in row.spans.windows(2) {
                assert!(usize::from(pair[0].column) + pair[0].text.len() < usize::from(pair[1].column));
            }
        }
    }

    #[test]
    fn long_departments_scroll_with_the_active_item_in_five_rows() {
        let hint = Hint {
            title: "Pandakea".into(),
            detail: "Free slots 4".into(),
            controls: "A  Preview".into(),
            valid: true,
            prompts: &[],
            catalog: None,
        };
        let mut department = Catalog {
            items: (0..14).map(|i| (format!("Chair {i}"), "$79".into(), 0, 0)).collect(),
            selected: 0,
        };
        for cursor in 0..14 {
            department.selected = cursor;
            let panel = catalog_panel(&hint, &department);
            assert_eq!(panel.rows.len(), 11);
            assert_eq!(panel.rows[1].spans[0].text, format!("Item   {} / 14", cursor + 1));
            let mut selected = panel.rows.iter().filter(|r| r.band == Band::Selected);
            assert_eq!(selected.next().unwrap().spans[1].text, format!("Chair {cursor}"));
            assert!(selected.next().is_none());
        }
        department.items[13] = ("A very long name for a very wide sofa".into(), "$1,000,000,000".into(), 256, 255);
        let panel = catalog_panel(&hint, &department);
        let last = &panel.rows[6].spans;
        assert_eq!(last[0].text, ">");
        assert!(last[1].text.ends_with("..."));
        assert!(usize::from(last[1].column) + last[1].text.len() < usize::from(last[2].column));
    }

    #[test]
    fn dismissal_is_bounded_and_never_sends_back_to_gameplay_or_other_apps() {
        let now = Instant::now();
        let mut s = Session::new(17, now);
        for (ms, screen, pad) in [
            (0, Screen::Home, 0),
            (160, Screen::App(0x824b_06cf), B),
            (190, Screen::Away, 0),
            (210, Screen::App(77), 0),
            (410, Screen::Home, 0),
            (910, Screen::Home, B),
            (1800, Screen::Home, 0),
        ] {
            assert_eq!(s.poll(A, [1.0, 0.0], None, now + Duration::from_millis(ms), screen), pad);
        }
        assert!(s.finished(now + DISMISS, A, None));
        assert_eq!(s.take(now), Input::default());
        s.mode = Mode::Editing;
        s.poll(A, [0.0; 2], None, now, Screen::Away);
        assert!(!s.take(now).accept);
    }

    #[test]
    fn taps_survive_between_ticks_and_old_releases_cannot_rearm_them() {
        let now = Instant::now();
        let mut s = Session::new(1, now);
        s.mode = Mode::Editing;
        let press = A | X | Y | RIGHT | RB | UP;
        s.poll(0, [0.0; 2], Some(3), now, Screen::Away);
        assert_eq!(s.poll(press, [1.0, 0.0], Some(10), now, Screen::Away), 0);
        let axes = Input { movement: [1.0, 0.0], turn: 1.0, lift: 1.0, ..Input::default() };
        assert_eq!(s.take(now), Input { accept: true, store: true, catalog: true, select: 1, department: -1, ..axes });
        s.poll(0, [0.0; 2], Some(8), now, Screen::Away);
        s.poll(press, [1.0, 0.0], Some(10), now, Screen::Away);
        assert_eq!(s.take(now), axes);
        assert_eq!(s.take(now + Duration::from_millis(300)), Input::default());
        s.poll(LEFT | LB | DOWN, [0.0, -1.0], Some(11), now, Screen::Away);
        assert_eq!(s.take(now), Input { movement: [0.0, -1.0], turn: -1.0, lift: -1.0, select: -1, department: 1, ..Input::default() });
        s.poll(A, [0.0; 2], Some(12), now, Screen::Away);
        s.poll(0, [0.0; 2], Some(13), now, Screen::Away);
        assert!(s.take(now).accept);
        assert_eq!(s.take(now), Input::default());
    }

    #[test]
    fn focus_chord_does_not_toggle_grid_or_reset_and_cancel_wins() {
        let now = Instant::now();
        let mut s = Session::new(1, now);
        s.mode = Mode::Editing;
        for (buttons, grid, reset) in [(LS | RS, false, false), (LS, true, false), (RS, false, true)] {
            s.poll(0, [0.0; 2], None, now, Screen::Away);
            s.poll(buttons, [0.05, -0.07], None, now, Screen::Away);
            assert_eq!(s.take(now), Input { grid, reset, ..Input::default() });
        }
        s.poll(A | B | X, [1.0; 2], Some(3), now, Screen::Away);
        assert_eq!(s.take(now), Input { back: true, ..Input::default() });
        s.until = now + HEARTBEAT;
        assert!(s.finished(now + HEARTBEAT, B, Some(4)));
        s.mode = Mode::Closing;
        s.until = now + RELEASE;
        assert!(!s.finished(now, 0, Some(2)));
        assert!(!s.finished(now, B, Some(4)));
        assert!(s.finished(now, 0, Some(4)));
        assert!(s.finished(now + RELEASE, B, Some(4)));
    }
}
