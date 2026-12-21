//! The vehicle shop's side of the menu: the list the layer's application
//! offers, the purchase the menu asks for and the line that says how it
//! went. The purchase itself is made by the application on one of the
//! title's script threads (`apps/larp/src/shop.rs`); this is only the
//! meeting place.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

/// A vehicle that can be bought: its item's key in the title's item
/// database and the name shown.
pub struct Entry {
    pub key: u32,
    pub name: String,
}

static CATALOG: OnceLock<Vec<Entry>> = OnceLock::new();
/// The key asked for, with bit 32 set; 0 when nothing is asked.
static WANT: AtomicU64 = AtomicU64::new(0);
// Store both strings together so a new notice cannot inherit a previous
// purchase refusal's colouring during concurrent refreshes.
static STATUS: Mutex<(String, String)> = Mutex::new((String::new(), String::new()));

/// The company listing and its owner badge, shared with the phone home page.
pub const PANDAMART: u32 = 0x504d_434f; // PMCO
pub const CHAIRMAN: &str = "Chairman";

// One poll, including its time, in one atomic load. The ship only reads it
// during a crossing, so a lost controller must not leave a direction held.
static WALK: AtomicU64 = AtomicU64::new(0);
// Two signed 16-bit axes, 30 bits of milliseconds and two action bits.
// The age calculation wraps at the same boundary as the packed clock.
const WALK_TIME_MASK: u32 = (1 << 30) - 1;
const WALK_SPRINT: u64 = 1 << 62;
const WALK_FREE_AIM: u64 = 1 << 63;
pub(crate) type WalkControls = ([f32; 2], bool, bool);

/// Both input paths report GameInput buttons after the menu's share.
/// Leave the stick clicks alone for crouch and the game's focus chord.
pub(crate) fn pad_walk(stick: [f32; 2], buttons: u32, triggers: [f32; 2]) -> WalkControls {
    const A: u32 = 0x4;
    const LB: u32 = 0x400;
    let free = buttons & LB != 0 || triggers.into_iter().any(|v| v > 0.1);
    (stick, buttons & A != 0, free)
}

fn walk_ms() -> u32 {
    static START: OnceLock<std::time::Instant> = OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_millis() as u32
}

fn pack_walk(([x, y], sprint, free): WalkControls, now: u32) -> u64 {
    let axis = |v: f32| u64::from((v.clamp(-1.0, 1.0) * 32767.0).round() as i16 as u16);
    let actions = (if sprint { WALK_SPRINT } else { 0 }) | (if free { WALK_FREE_AIM } else { 0 });
    actions | (u64::from(now & WALK_TIME_MASK) << 32) | (axis(y) << 16) | axis(x)
}

fn unpack_walk(value: u64, now: u32) -> WalkControls {
    let age = now.wrapping_sub((value >> 32) as u32) & WALK_TIME_MASK;
    if age > 250 {
        return WalkControls::default();
    }
    let stick = [value, value >> 16].map(|axis| f32::from(axis as u16 as i16) / 32767.0);
    (stick, value & WALK_SPRINT != 0, value & WALK_FREE_AIM != 0)
}

pub(crate) fn note_walk(sample: WalkControls) {
    WALK.store(pack_walk(sample, walk_ms()), Ordering::Relaxed);
}

/// Left stick, sprint, and whether aiming, firing or using the weapon wheel
/// should leave the player's facing under the game's control.
pub fn walk_controls() -> ([f32; 2], bool, bool) {
    if screen() != Screen::Away || phone_page_open() || furniture::capturing() {
        return WalkControls::default();
    }
    unpack_walk(WALK.load(Ordering::Relaxed), walk_ms())
}

/// Left stick delivered to the player, right and forward positive.
pub fn walk_stick() -> [f32; 2] {
    walk_controls().0
}

#[test]
fn walking_input_expires_and_keeps_both_axis_signs() {
    let t = u32::MAX - 20;
    let sample = pack_walk(([-0.5, 1.0], true, false), t);
    let ([x, y], sprint, free) = unpack_walk(sample, 4);
    assert!((x + 0.5).abs() < 0.001 && y == 1.0);
    assert!(sprint && !free);
    assert_eq!(unpack_walk(sample, 250), WalkControls::default());
    assert_eq!(unpack_walk(pack_walk(WalkControls::default(), t), t), WalkControls::default());
}

#[test]
fn walking_actions_share_the_stick_timestamp_and_expire_together() {
    let t = WALK_TIME_MASK - 5;
    for (buttons, triggers, sprint, free) in [
        (0x4, [0.0, 0.0], true, false),
        (0x400, [0.0, 0.0], false, true),
        (0x4, [0.3, 0.0], true, true),
        (0, [0.0, 1.0], false, true),
        (0x3000, [0.1, 0.05], false, false),
    ] {
        let sample = pack_walk(pad_walk([1., -1.], buttons, triggers), t);
        assert_eq!(unpack_walk(sample, t + 250), ([1., -1.], sprint, free));
        assert_eq!(unpack_walk(sample, t + 251), WalkControls::default());
    }
}

/// Offers `list` on the menu's Vehicles page. Once.
pub fn offer(list: Vec<Entry>) {
    let _ = CATALOG.set(list);
}

/// What is offered; empty when the shop is off.
pub fn catalog() -> &'static [Entry] {
    CATALOG.get().map_or(&[], Vec::as_slice)
}

/// Names the game's own text gives some entries (key, name), found after
/// the list is offered (`apps/larp/src/shopnames.rs`). An entry without
/// one shows its own `name`.
static SHOWN: Mutex<Vec<(u32, String)>> = Mutex::new(Vec::new());

/// The entries with these keys show these names from now on; the menu is
/// drawn again if it shows the page. Not to be called from inside the
/// menu's own code.
pub fn rename(names: Vec<(u32, String)>) {
    if names.is_empty() {
        return;
    }
    {
        let mut shown = SHOWN.lock().unwrap_or_else(|e| e.into_inner());
        for (key, name) in names {
            match shown.iter_mut().find(|(k, _)| *k == key) {
                Some(slot) => slot.1 = name,
                None => shown.push((key, name)),
            }
        }
    }
    super::menu::refresh();
}

/// The name the menu shows for `e`.
pub fn shown(e: &Entry) -> String {
    let shown = SHOWN.lock().unwrap_or_else(|e| e.into_inner());
    shown.iter().find(|(k, _)| *k == e.key).map_or_else(|| e.name.clone(), |(_, n)| n.clone())
}

/// The menu asks for the vehicle with `key`.
pub(super) fn want(key: u32) {
    WANT.store(u64::from(key) | 1 << 32, Ordering::Release);
}

/// Asks for the vehicle with `key` as the menu would.
pub fn ask(key: u32) {
    want(key);
}

/// The key the menu asked for since the last call, if any.
pub fn wanted() -> Option<u32> {
    match WANT.swap(0, Ordering::AcqRel) {
        0 => None,
        v => Some(v as u32),
    }
}

/// The line under the list becomes `text`, and the menu is drawn again if
/// it shows the page. Not to be called from inside the menu's own code.
pub fn status(text: impl Into<String>) {
    let text = text.into();
    set_status(larp_i18n::tr(&text), text);
}

/// A translated message with reorderable, literal substitutions.
pub fn status_args(template: &str, args: &[&dyn std::fmt::Display]) {
    let english = larp_i18n::fill_args(template, args);
    let shown = larp_i18n::fill_args(&larp_i18n::tr(template), args);
    set_status(shown, english);
}

fn set_status(shown: String, english: String) {
    {
        let mut status = STATUS.lock().unwrap_or_else(|e| e.into_inner());
        *status = (shown, english);
        STATUS_NUMBER.fetch_add(1, Ordering::AcqRel);
    }
    super::menu::refresh();
    super::phoneapp::refresh();
}

/// Counts the status lines given (the phone app shows each new one).
static STATUS_NUMBER: AtomicU64 = AtomicU64::new(0);

/// The status line and its number.
pub(super) fn status_numbered() -> (u64, String, String) {
    let status = STATUS.lock().unwrap_or_else(|e| e.into_inner());
    (STATUS_NUMBER.load(Ordering::Acquire), status.0.clone(), status.1.clone())
}

/// What the phone app shows of an entry beyond its name: the group it is
/// listed under (groups in the order their first entry is given), the
/// group's symbol, a line about it and its picture.
#[derive(Clone)]
pub struct Detail {
    pub key: u32,
    pub group: String,
    pub icon: char,
    pub about: String,
    pub picture: Option<std::path::PathBuf>,
    /// An action of another row (the empire's supplies and upgrades): not
    /// listed, shown as a button on that row's page.
    pub parent: Option<u32>,
    /// The name the app shows in place of the catalogue's (no prefix, no
    /// price in it).
    pub name: Option<String>,
    /// A second picture under the first (a home's inside).
    pub picture2: Option<std::path::PathBuf>,
}

/// What the phone app shows of a row as the game stands (owned, takings,
/// stock), given by the application every half second or so.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Live {
    /// A chip beside the name ("Owned", "Owned x2").
    pub tag: Option<String>,
    /// Lines on the row's page.
    pub lines: Vec<String>,
    /// Label and formatted value shown in aligned rows on the page.
    pub facts: Vec<(String, String)>,
    /// Bars on the row's page: label, value, most, the text on the right.
    pub bars: Vec<(String, u32, u32, String)>,
    /// The page's button in place of "Buy for <price>".
    pub button: Option<String>,
    /// The button does nothing (owned, bought, not yet possible).
    pub disabled: bool,
    /// The price shown in place of the cost table's.
    pub price: Option<String>,
    /// Other listings to open from this page, without submitting a purchase.
    pub links: Vec<(u32, String)>,
    /// Offer the layout editor on this owned home's page.
    pub edit_furniture: bool,
}

static LIVE: Mutex<Vec<(u32, Live)>> = Mutex::new(Vec::new());
/// The player's money (all cash the shop can pay from), if read.
static MONEY: Mutex<Option<i64>> = Mutex::new(None);

/// The rows' live state, all of them (rows not given have none).
pub fn set_live(mut list: Vec<(u32, Live)>, money: Option<i64>) {
    list.sort_by_key(|l| l.0);
    let changed = {
        let mut live = LIVE.lock().unwrap_or_else(|e| e.into_inner());
        let mut m = MONEY.lock().unwrap_or_else(|e| e.into_inner());
        let changed = *live != list || *m != money;
        *live = list;
        *m = money;
        changed
    };
    if changed {
        super::phoneapp::refresh();
    }
}

pub fn live(key: u32) -> Live {
    let live = LIVE.lock().unwrap_or_else(|e| e.into_inner());
    live.binary_search_by_key(&key, |l| l.0).map(|i| live[i].1.clone()).unwrap_or_default()
}

pub fn money_now() -> Option<i64> {
    *MONEY.lock().unwrap_or_else(|e| e.into_inner())
}

static DETAILS: Mutex<Vec<Detail>> = Mutex::new(Vec::new());
/// Prices in dollars by key, as the title's cost table has them.
static PRICES: Mutex<Vec<(u32, u64)>> = Mutex::new(Vec::new());

/// The phone app's groups and lines for the entries (once, at the start;
/// an entry with none is listed under "Other").
pub fn describe(list: Vec<Detail>) {
    *DETAILS.lock().unwrap_or_else(|e| e.into_inner()) = list;
}

pub(super) fn details() -> Vec<Detail> {
    DETAILS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Entries' prices (dollars), read from the title by the application.
pub fn set_prices(list: Vec<(u32, u64)>) {
    {
        let mut prices = PRICES.lock().unwrap_or_else(|e| e.into_inner());
        for (key, price) in list {
            match prices.iter_mut().find(|(k, _)| *k == key) {
                Some(slot) => slot.1 = price,
                None => prices.push((key, price)),
            }
        }
    }
    super::phoneapp::refresh();
}

pub fn price(key: u32) -> Option<u64> {
    PRICES.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|(k, _)| *k == key).map(|p| p.1)
}

pub(super) fn status_text() -> String {
    STATUS.lock().unwrap_or_else(|e| e.into_inner()).0.clone()
}

/// The price: the game's (false) or given back after the purchase (true).
static FREE: AtomicBool = AtomicBool::new(false);

pub fn free() -> bool {
    FREE.load(Ordering::Relaxed)
}

pub fn set_free(on: bool) {
    FREE.store(on, Ordering::Relaxed);
}

/// The title's phone shows its vehicle app (the application says so).
static PHONE: AtomicBool = AtomicBool::new(false);

pub fn phone() -> bool {
    PHONE.load(Ordering::Relaxed)
}

/// The phone's vehicle app opened or closed: the hint comes or goes. Not
/// to be called from inside the menu's own code.
pub fn set_phone(on: bool) {
    if PHONE.swap(on, Ordering::Relaxed) != on {
        super::menu::hint();
    }
}

/// The one line the application shows where the player stands
/// (`apps/larp/src/shopprompt.rs` picks it: a door of a bought property, a
/// business's takings, an empire spot; the nearest wins), and whether Y was
/// held at it since the application last asked. A line that starts with
/// "Hold Y" takes Y from the title while it shows; any other line is only
/// shown (Y stays the title's).
static DOOR: Mutex<Option<String>> = Mutex::new(None);
static DOOR_PRESSED: AtomicBool = AtomicBool::new(false);

pub fn door() -> Option<String> {
    DOOR.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Change only the displayed hint. Input handling still uses the mapped Y action.
pub fn pc_hint(text: &str) -> String {
    text.replace("Удерживайте Y", "Удерживайте F")
        .replace("удерживайте Y", "удерживайте F")
        .replace("Hold Y", "Hold F")
        .replace("hold Y", "hold F")
}

#[test]
fn classic_hint_changes_only_the_displayed_key() {
    assert_eq!(pc_hint("Удерживайте Y   Забрать $671 из 247 - Bayside"),
        "Удерживайте F   Забрать $671 из 247 - Bayside");
    assert_eq!(pc_hint("Hold Y   Collect $671 from 247 - Bayside"),
        "Hold F   Collect $671 from 247 - Bayside");
}

/// Whether the line showing asks for a held Y: then the title gets no Y at
/// all while it shows (run 183: the first 0.6 s of a hold at the pawn
/// shop's buyer started the title's own lockpicking of a door there).
pub fn door_takes_y() -> bool {
    !DOOR_TITLE_Y.load(Ordering::Relaxed) && door_is_hold()
}

/// Whether the line showing asks for a held Y (whoever takes the hold).
pub fn door_is_hold() -> bool {
    DOOR.lock().unwrap_or_else(|e| e.into_inner()).as_deref().is_some_and(|l| l.starts_with("Hold Y"))
}

/// The line is shown by the title's own prompt or notice
/// (`apps/larp/src/shophud.rs`): the menu draws no panel for it.
static DOOR_NATIVE: AtomicBool = AtomicBool::new(false);
/// The title's prompt for the line takes the hold of Y itself (the title
/// has taken it up): a "Hold Y" line then leaves Y to the title. Otherwise
/// the menu's own hold counts, as with its panel.
static DOOR_TITLE_Y: AtomicBool = AtomicBool::new(false);

/// Whether the title's prompt takes the hold (see [`DOOR_TITLE_Y`]). Not
/// to be called from inside the menu's own code.
pub fn set_door_title_y(on: bool) {
    DOOR_TITLE_Y.store(on, Ordering::Relaxed);
}

pub fn door_native() -> bool {
    DOOR_NATIVE.load(Ordering::Relaxed)
}

/// The title shows the line from now on (true), or the menu's panel does
/// (false). Not to be called from inside the menu's own code.
pub fn set_door_native(on: bool) {
    if DOOR_NATIVE.swap(on, Ordering::Relaxed) != on {
        super::menu::hint();
    }
}

/// The title's prompt saw its hold through at the line: as a held Y.
pub fn press_door_native() {
    press_door();
}

/// Whether Y is down at the last poll of the input (the menu notes it).
static Y_DOWN: AtomicBool = AtomicBool::new(false);

pub fn y_down() -> bool {
    Y_DOWN.load(Ordering::Relaxed)
}

pub(super) fn note_y(down: bool) {
    Y_DOWN.store(down, Ordering::Relaxed);
}

/// Whether B is down at the last poll of the input (the bed's lie-down gets
/// up on it: a scenario of the player's holds through his own buttons).
static B_DOWN: AtomicBool = AtomicBool::new(false);

pub fn b_down() -> bool {
    B_DOWN.load(Ordering::Relaxed)
}

pub(super) fn note_b(down: bool) {
    B_DOWN.store(down, Ordering::Relaxed);
}

/// A choice the application holds (the bed's wake time): while on, the
/// menu takes Left, Right, A and B (menu::LEFT, RIGHT, CONFIRM, BACK) and the
/// title gets no input.
static CHOOSER: AtomicBool = AtomicBool::new(false);
static CHOOSER_PRESSED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// When the choice was last kept (ms from CHOOSER_T0): it lapses 2 s after,
/// so the title never stays without input if its owner stops.
static CHOOSER_ALIVE: AtomicU64 = AtomicU64::new(0);
static CHOOSER_T0: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

fn chooser_ms() -> u64 {
    CHOOSER_T0.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64
}

/// The choice is still wanted (call at least every 2 s while it is open).
pub fn chooser_keep() {
    CHOOSER_ALIVE.store(chooser_ms(), Ordering::Relaxed);
}

/// The bits `chooser_take` gives.
pub const CHOOSE_LEFT: u32 = super::menu::LEFT;
pub const CHOOSE_RIGHT: u32 = super::menu::RIGHT;
pub const CHOOSE_A: u32 = super::menu::CONFIRM;
pub const CHOOSE_B: u32 = super::menu::BACK;

/// The choice opens (true) or closes.
pub fn set_chooser(on: bool) {
    chooser_keep();
    CHOOSER.store(on, Ordering::Relaxed);
    CHOOSER_PRESSED.store(0, Ordering::Relaxed);
}

/// The presses since the last call (menu::LEFT, RIGHT, CONFIRM, BACK bits).
pub fn chooser_take() -> u32 {
    CHOOSER_PRESSED.swap(0, Ordering::AcqRel)
}

pub fn chooser_on() -> bool {
    if !CHOOSER.load(Ordering::Relaxed) {
        return false;
    }
    if chooser_ms() > CHOOSER_ALIVE.load(Ordering::Relaxed) + 2000 {
        CHOOSER.store(false, Ordering::Relaxed);
        return false;
    }
    true
}

pub(super) fn note_chooser(pressed: u32) {
    if pressed != 0 {
        CHOOSER_PRESSED.fetch_or(pressed, Ordering::AcqRel);
    }
}

/// The line comes, changes or goes (`None`). Not to be called from inside
/// the menu's own code.
pub fn set_door(line: Option<String>) {
    let changed = {
        let mut door = DOOR.lock().unwrap_or_else(|e| e.into_inner());
        let changed = *door != line;
        *door = line;
        changed
    };
    if changed {
        DOOR_PRESSED.store(false, Ordering::Relaxed);
        super::menu::hint();
    }
}

/// The menu saw Y held at a "Hold Y" line.
pub(super) fn press_door() {
    DOOR_PRESSED.store(true, Ordering::Release);
}

/// Whether Y was held at the line since the last call.
pub fn door_pressed() -> bool {
    DOOR_PRESSED.swap(false, Ordering::AcqRel)
}

/// Rows of the catalogue not listed for now, by the part that hides them
/// (the drug empire's until the player owns a business; a home's packs
/// until he owns the home): `apps/larp/src/shopempire.rs`, `shoppacks.rs`.
static HIDDEN_PARTS: Mutex<Vec<(&'static str, Vec<u32>)>> = Mutex::new(Vec::new());
/// All of them, sorted.
static HIDDEN: Mutex<Vec<u32>> = Mutex::new(Vec::new());

/// The empire's hidden rows (see [`set_hidden_part`]).
pub fn set_hidden(keys: Vec<u32>) {
    set_hidden_part("empire", keys);
}

/// The rows with these keys are not listed from now on, as far as `part`
/// is concerned (an empty list: none of its rows is hidden). The menu is
/// drawn again if it changed. Not to be called from inside the menu's own
/// code.
pub fn set_hidden_part(part: &'static str, mut keys: Vec<u32>) {
    keys.sort_unstable();
    let all = {
        let mut parts = HIDDEN_PARTS.lock().unwrap_or_else(|e| e.into_inner());
        parts.retain(|p| p.0 != part);
        if !keys.is_empty() {
            parts.push((part, keys));
        }
        let mut all: Vec<u32> = parts.iter().flat_map(|p| p.1.iter().copied()).collect();
        all.sort_unstable();
        all.dedup();
        all
    };
    let changed = {
        let mut hidden = HIDDEN.lock().unwrap_or_else(|e| e.into_inner());
        let changed = *hidden != all;
        *hidden = all;
        changed
    };
    if changed {
        super::menu::refresh();
        super::phoneapp::refresh();
    }
}

/// Whether row `key` is hidden now.
pub fn is_hidden(key: u32) -> bool {
    // Until ownership is checked, this action has no label. The default
    // label would offer to sell a second vehicle instead of a valet.
    if valet::is_action(key) && live(key).button.is_none() {
        return true;
    }
    HIDDEN.lock().unwrap_or_else(|e| e.into_inner()).binary_search(&key).is_ok()
}

/// The text list cannot call the valet. Its button belongs on an owned
/// vehicle's phone page, where the game's Request screen is reachable.
pub fn listed() -> Vec<&'static Entry> {
    let hidden = HIDDEN.lock().unwrap_or_else(|e| e.into_inner());
    catalog().iter().filter(|e| !valet::is_action(e.key) && hidden.binary_search(&e.key).is_err()).collect()
}

/// Milliseconds since the world began (`larp_gpu::frametimes`: the first
/// presented frame of 1000 draws or more), or none before: the shop's
/// prompts wait for it, and its tests can be timed from it as the input
/// script's `w<s>s` steps are.
pub fn world_ms() -> Option<u64> {
    larp_gpu::frametimes::world_began_at().map(|t| t.elapsed().as_millis() as u64)
}

pub fn showing_item(key: u32) -> bool {
    super::phoneapp::showing_item(key)
}

pub fn focus_first_action(key: u32) {
    super::phoneapp::focus_first_action(key);
}

/// The phone app: open, its level (Home, List, Item) and the row the
/// cursor is on (for the application's tests).
pub fn phone_app() -> (bool, String, String) {
    super::phoneapp::state()
}

/// The number of the status line (changes with every new line).
pub fn status_number() -> u64 {
    STATUS_NUMBER.load(Ordering::Acquire)
}

/// The page the title's phone shows (the application tells:
/// `apps/larp/src/shopphonepage.rs`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Screen {
    /// The phone is put away.
    #[default]
    Away,
    /// Its home screen (no app open).
    Home,
    /// An app's screen, by the hash the phone's scripts open it with.
    App(u32),
}

static SCREEN: Mutex<Screen> = Mutex::new(Screen::Away);

/// The phone is Lucia's: its home screen has taller icons, lower down.
static LUCIA: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn lucia() -> bool {
    LUCIA.load(std::sync::atomic::Ordering::Acquire)
}

/// Whose phone it is, told before its home screen shows.
pub fn set_lucia(on: bool) {
    LUCIA.store(on, std::sync::atomic::Ordering::Release);
}

/// The reminders are open on the home screen: they take the place of the
/// grid, and the title opens no screen of their own for them.
static REMINDERS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn reminders() -> bool {
    REMINDERS.load(std::sync::atomic::Ordering::Acquire)
}

/// The reminders opened or closed (the application's PEEK detour).
pub fn set_reminders(open: bool) {
    if REMINDERS.swap(open, std::sync::atomic::Ordering::AcqRel) != open {
        super::phoneapp::reminders_changed(open);
    }
}

/// The phone UI told its script the home screen's cursor is on `slot`
/// (the application's PEEK detour; any thread).
pub fn home_focus(slot: u8) {
    super::phoneapp::focused(slot);
    valet::focused(slot);
}

// Track the actual native tile, including a fill after another mod's tile.
static GRID_SLOT: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(u8::MAX);
// VISE assigns an app id, not a fixed grid position. Its tile may be
// off-page while another mod's tile is at our previous position.
// Publish ownership of the artwork with the app id. A hosted tile only
// needs our overlay on runtimes where custom pictures are unavailable.
const VISE_PICTURE: u64 = 1 << 32;
static VISE_APP: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub fn vise_app() -> Option<u32> {
    let id = VISE_APP.load(std::sync::atomic::Ordering::Acquire) as u32;
    (id != 0).then_some(id)
}

pub(super) fn vise_picture() -> bool {
    VISE_APP.load(std::sync::atomic::Ordering::Acquire) & VISE_PICTURE != 0
}

pub fn set_vise_app(id: Option<u32>, native_picture: bool) {
    let state = id.map_or(0, |id| u64::from(id) | if native_picture { VISE_PICTURE } else { 0 });
    if VISE_APP.swap(state, std::sync::atomic::Ordering::AcqRel) != state {
        set_grid_slot(None);
        super::phoneapp::grid_changed();
    }
}

// The script tick checks this without taking the input or app lock. The
// text list takes over the same Home lease until the DLL menu dismisses it.
static PHONE_PAGE: AtomicBool = AtomicBool::new(false);

pub fn phone_page_open() -> bool {
    PHONE_PAGE.load(Ordering::Acquire)
}

pub(super) fn set_phone_page(open: bool) {
    PHONE_PAGE.store(open, Ordering::Release);
}

const LEGACY: u8 = 0;
const HOSTED: u8 = 1;
const BLOCKED: u8 = 2;
static VISE_MODE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(LEGACY);

pub(super) fn vise_blocked() -> bool {
    VISE_MODE.load(Ordering::Acquire) == BLOCKED
}

pub(super) fn vise_managed() -> bool {
    VISE_MODE.load(Ordering::Acquire) != LEGACY
}

/// A foreign overlay or a grid rebuild can interrupt either page without
/// changing Screen::Home. Yield input and both display paths immediately.
pub fn vise_lifecycle(enabled: bool, blocked: bool) {
    let mode = if blocked { BLOCKED } else if enabled { HOSTED } else { LEGACY };
    if VISE_MODE.load(Ordering::Acquire) == mode {
        return;
    }
    VISE_MODE.store(mode, Ordering::Release);
    if blocked {
        super::phoneapp::interrupt();
    }
    super::phoneapp::grid_changed();
    super::menu::hint();
}

// Pandakea only exists on a hosted grid. Do not claim another legacy slot.
static PANDAKEA: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
pub fn set_pandakea_app(id: Option<u32>) {
    PANDAKEA.store(id.unwrap_or(0), Ordering::Release);
}

fn hosted_target(id: u32, mart: Option<u32>, kea: u32) -> Option<bool> {
    if id == 0 || id == u32::MAX || (mart == Some(id) && kea == id) {
        None
    } else if kea == id {
        Some(true)
    } else {
        (mart == Some(id)).then_some(false)
    }
}

#[test]
fn hosted_apps_ignore_foreign_suspended_and_ambiguous_launches() {
    assert_eq!(hosted_target(21, Some(21), 22), Some(false));
    assert_eq!(hosted_target(22, Some(21), 22), Some(true));
    assert_eq!(hosted_target(22, None, 22), Some(true));
    for id in [0, 20, u32::MAX] {
        assert_eq!(hosted_target(id, Some(u32::MAX), 0), None);
    }
    assert_eq!(hosted_target(21, Some(21), 21), None);
}

/// Only a launch reported by VISE for this registration opens the shop.
/// A delayed notification after a call or a close must not open it again.
pub fn launch_vise_app(id: u32) {
    use super::phoneapp;
    if vise_blocked() || screen() != Screen::Home || !phoneapp::usable() || phone_page_open() {
        return;
    }
    match hosted_target(id, vise_app(), PANDAKEA.load(Ordering::Acquire)) {
        Some(true) => phoneapp::open_pandakea(),
        Some(false) if !catalog().is_empty() => phoneapp::open(),
        _ => {}
    }
}

pub fn set_grid_slot(slot: Option<u8>) {
    let slot = slot.filter(|s| *s < 16).unwrap_or(u8::MAX);
    let old = GRID_SLOT.swap(slot, std::sync::atomic::Ordering::AcqRel);
    if old != slot {
        super::phoneapp::release_tile(old);
    }
}

pub fn grid_slot() -> Option<u8> {
    let slot = GRID_SLOT.load(std::sync::atomic::Ordering::Acquire);
    (slot < 16).then_some(slot)
}

pub fn grid_app() -> bool {
    grid_slot().is_some()
}

pub fn release_grid_focus() {
    if let Some(slot) = grid_slot() {
        super::phoneapp::release_tile(slot);
    }
}

pub fn screen() -> Screen {
    *SCREEN.lock().unwrap_or_else(|e| e.into_inner())
}

/// The phone's page changed. Not to be called from inside the menu's code.
pub fn set_screen(s: Screen) {
    *SCREEN.lock().unwrap_or_else(|e| e.into_inner()) = s;
    if s == Screen::Away {
        set_reminders(false);
    }
    super::phoneapp::screen_changed();
    super::menu::hint();
}

/// A test's flat picture of the phone's screen (`larp_gpu::phonescreen`).
pub fn request_screen_dump(name: &str) {
    larp_gpu::phonescreen::request_dump(name);
}

/// When the title last showed a blank half second (its fade and load after
/// a teleport: `larp_gpu::frametimes::last_blank`).
pub fn last_blank() -> Option<std::time::Instant> {
    larp_gpu::frametimes::last_blank()
}

#[path = "lotlist.rs"]
pub mod lotlist;

#[path = "valet.rs"]
pub mod valet;

#[path = "furniture.rs"]
pub mod furniture;
