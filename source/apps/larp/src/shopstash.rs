//! The cash stash in the main home (the owner's request of 2026-12-11).
//!
//! The player picks one of his mod-made homes as the main home (a shop row
//! per home, or `set_main_home` from the phone app). There, at a fixed spot,
//! the line offers moving cash into the stash or back; the amount is chosen
//! by the line itself, which steps through the amounts every 2.5 s ("Hold Y
//! Stash $100,000", "Hold Y   Take $1,000,000", ...): a tap of Y belongs to
//! the title (menu.rs), so only a hold can choose. Money moves only through
//! shopmoney.rs (the title's own requests and limits): a stash is a charge,
//! a take is an income; what the accounts cannot take stays in the stash.
//! The stash has no limit of its own. A pile of the game's cash props
//! stands at the spot while the player is in the main home, bigger in clear
//! steps with the amount (shoprooms::set_extras). The cruise ship upgrade
//! offers access to the same cash at a moving spot, even without a main home.
//!
//! State per save (modsave.rs, tag `s`): `s main <key>`, `s amount <n>`. The
//! amount changes in the same tick as the money request's outcome is taken,
//! so the money and the state are sampled together (shopmoney::idle).
//! Money in the stash is not in the accounts: without the mod it cannot be
//! reached, and nothing else depends on it.

use crate::modaddr::Addr;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use larp_hle::settings::shop as menu;

use crate::shop::call;
use crate::shopmoney::{Ask, money};
use crate::shopprompt::Source;
use crate::shoprooms::{Extra, mm3};

/// The rows' keys: this | the way's index in shopentry::WAYS.
const ROW_KEY: u32 = 0x5354_4100;

const GET_ENTITY_COORDS: Addr = Addr(0x3c0_9d00);
const INVENTORY_ID_FROM_PED: Addr = Addr(0x3e8_a2d0);

/// One home's stash: where the pile stands (the floor under its middle),
/// the way its front faces (degrees, counter-clockwise from north) and
/// whether there is room for the trolleys at its sides (4.4 m wide; else
/// 1.9 m). The pile is about 1.5 m deep; the line shows within NEAR of the
/// middle, in front of it.
#[derive(Clone, Copy)]
struct Spot {
    home: u32,
    at: [f32; 3],
    face: f32,
    wide: bool,
    /// Room behind the pile for the trolleys there (1.3 m); else its back
    /// stands against a wall.
    deep: bool,
    /// A corner the pile must stay inside: half its width, and how far it
    /// reaches in front of and behind the spot (metres). The pile is then
    /// the largest tier whose heap fits (`fit_room`).
    room: Option<[f32; 3]>,
}

const SPOTS: &[Spot] = &[
    // Vice Seven Condo: against the bedroom's north wall between its door
    // (x 1359.85-1360.75) and the wardrobe (from x 1363.05), facing the bed.
    Spot { home: 0x5c9c_70e7, at: [1361.90, 1381.20, 11.31], face: 180.0, wide: false, deep: false, room: None },
    // Pegassi Penthouse: the free west part of the gym (run 194's floor map: 7.2 m square free), facing the gym.
    Spot { home: 0x01c6_75fb, at: [-11.00, -965.80, 183.38], face: 270.0, wide: true, deep: true, room: None },
    // From run 194's floor maps (free floor with something behind, facing the arrival point); run 211 showed each
    // with the biggest pile (look211\piles-small.png): the motel rooms, the beach house, Watson Bay and the trailer
    // stand clear on open floor.
    Spot { home: 0x16aa_abe0, at: [-5370.55, 3485.21, 65.80], face: 0.0, wide: false, deep: false, room: None },
    Spot { home: 0x85e7_36e9, at: [-5365.29, 3475.75, 65.80], face: 0.0, wide: false, deep: false, room: None },
    // Key Lento House (designer's revision 6): the east room's south side, back to its south wall (y -5572.78),
    // front to the rug; the pile kept in x -2346.05..-2345.05, y -5572.70..-5571.20 (1.0 m wide, 1.5 m deep).
    // Tried before: the hall spot (-2352.29 -5565.99, run 519: across the path to the bedroom door) and revision
    // 5's bedroom corner (runs 531, 533: the pile stood in the entry beside the bedroom, look533 klh_doorway).
    Spot { home: 0x2bfc_1c7d, at: [-2345.55, -5571.95, 3.44], face: 0.0, wide: false, deep: false, room: Some([0.5, 0.75, 0.75]) },
    Spot { home: 0xcb30_8c9e, at: [-2323.80, -5523.76, 5.64], face: 180.0, wide: false, deep: false, room: None },
    Spot { home: 0x398a_64a7, at: [-4582.07, -2932.11, 5.23], face: 270.0, wide: false, deep: false, room: None },
    Spot { home: 0x3bbf_01dd, at: [-2679.58, -6052.32, 3.06], face: 90.0, wide: false, deep: false, room: None },
    // Bayside: run 211's first try (-471.00 1238.50) stood behind the bedroom door and lamp; now on the rug between
    // the bed and the door, facing the bed. (The lounge's floor at (-470.90 1239.10) was tried in 9261703: run 1041's
    // cameras found the pile hidden there by the open French door leaf and the chaise; reverted.)
    Spot { home: 0x242f_09fb, at: [-471.60, 1237.30, 7.09], face: 215.0, wide: false, deep: false, room: None },
    // Belville, on the open floor along the garage shelves.
    Spot { home: crate::shopentry::BELVILLE, at: [-1435.30, 2994.37, 14.24], face: 180.0, wide: false, deep: false, room: Some([0.8, 0.8, 0.5]) },
    Spot { home: crate::shopentry::EAST_GRACE, at: [-1423.17, 2991.44, 13.84], face: 270.0, wide: false, deep: false, room: Some([0.55, 0.75, 0.50]) },
    Spot { home: crate::shopentry::MOTOR_LODGE, at: [-5357.93, 3462.43, 65.80], face: 0.0, wide: false, deep: false, room: None },
    Spot { home: crate::shopentry::SKY_LOFT, at: [-1023.38, -1002.83, 35.51], face: 160.0, wide: false, deep: false, room: Some([0.80, 0.80, 0.50]) },
    Spot { home: crate::shopentry::STAR_POINT, at: [-7442.29, 669.08, 6.67], face: 342.0, wide: false, deep: false, room: Some([0.72, 0.70, 0.46]) },
    // Under the study window, clear of the desk and bedroom doorway.
    Spot { home: crate::shopentry::CUBA_UPSTAIRS, at: [-1145.14, 208.61, 5.41], face: 280.0, wide: false, deep: false, room: Some([0.55, 0.75, 0.50]) },
];

/// The stash spot of `home`: `LARP_STASH_SPOT=<key hex>:x,y,z,face,wide[,deep[,half width,front,back]]`
/// (a test: any home, also a garage) or the table's.
fn spot_of(home: u32) -> Option<Spot> {
    let test = std::env::var("LARP_STASH_SPOT").ok().and_then(|v| {
        let (k, rest) = v.split_once(':')?;
        let n: Vec<f32> = rest.split(',').filter_map(|x| x.trim().parse().ok()).collect();
        (u32::from_str_radix(k.trim(), 16).ok()? == home && n.len() >= 5).then(|| Spot { home, at: [n[0], n[1], n[2]], face: n[3], wide: n[4] != 0.0, deep: n.get(5).is_none_or(|d| *d != 0.0), room: (n.len() >= 9).then(|| [n[6], n[7], n[8]]) })
    });
    test.or_else(|| SPOTS.iter().find(|x| x.home == home).copied())
}

/// The amounts the line steps through.
const STEPS: [u32; 3] = [10_000, 100_000, 1_000_000];
const STEP_MS: u64 = 2500;
const NEAR: f32 = 2.0;

struct State {
    main: Option<u32>,
    amount: i64,
    /// A request out: (ticket, stash or take, amount asked).
    job: Option<(u64, bool, u32)>,
    /// The line's options and when the line started showing them.
    since: Option<u64>,
    /// The option shown at each moment of the last 1.5 s (a hold is 0.6 s).
    shown: Vec<(u64, Option<(bool, u32)>)>,
    notice: Option<(String, u64)>,
    /// The pile shown last (tier), to change props only when it changes.
    tier: Option<(u32, usize)>,
    /// The props of the pile shown now (the table guard's sum).
    shown_props: usize,
}

/// The stash spot whose line is offered now (for a prompt drawn at the
/// pile, the HUD's short prompts).
static PROMPT_AT: Mutex<Option<[f32; 3]>> = Mutex::new(None);

/// The place of the active pile while its line is offered, if any.
pub(crate) fn prompt_at() -> Option<[f32; 3]> {
    *PROMPT_AT.lock().unwrap_or_else(|e| e.into_inner())
}

// The maker owns eligibility, the frame callback owns the current position.
// Neither takes STATE, which can itself call shoprooms::set_extras.
struct ShipSpot {
    boat: [u64; 2],
    local: [f32; 3],
    selected: Instant,
    projected: Option<([f32; 3], Instant)>,
}

impl ShipSpot {
    fn project(&mut self, boat: [u64; 2], now: Instant, world: impl FnOnce([f32; 3]) -> [f32; 3]) {
        if self.boat != boat {
            self.projected = None;
            return;
        }
        let at = world(self.local);
        self.projected = at.iter().all(|x| x.is_finite()).then_some((at, now));
    }

    fn position(&self, now: Instant) -> Option<[f32; 3]> {
        let (at, frame) = self.projected?;
        // At cruise speed the ship crosses the entire 2 m reach in 167 ms.
        // A fresh projection must not keep a stale deck selection alive.
        (now.duration_since(self.selected) < Duration::from_millis(600)
            && now.duration_since(frame) < Duration::from_millis(150)).then_some(at)
    }
}

static SHIP_SPOT: Mutex<Option<ShipSpot>> = Mutex::new(None);
static SHIP_TIER: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn ship_spot(target: Option<([u64; 2], [f32; 3])>) {
    let mut active = SHIP_SPOT.lock().unwrap_or_else(|e| e.into_inner());
    let Some((boat, local)) = target else { *active = None; return };
    let now = Instant::now();
    if let Some(s) = active.as_mut().filter(|s| s.boat == boat && s.local == local) {
        s.selected = now;
    } else {
        *active = Some(ShipSpot { boat, local, selected: now, projected: None });
    }
}

pub(crate) fn project_ship_spot(boat: [u64; 2], world: impl FnOnce([f32; 3]) -> [f32; 3]) {
    if let Some(s) = SHIP_SPOT.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        s.project(boat, Instant::now(), world);
    }
}

fn current_ship_spot() -> Option<[f32; 3]> {
    SHIP_SPOT.lock().unwrap_or_else(|e| e.into_inner()).as_ref()?.position(Instant::now())
}

// The broad Go below area overlaps the helm stash. Reserve the spot
// until the player steps away, including the release after a transfer.
pub(crate) fn at_ship_stash(pos: [f32; 3]) -> bool {
    let ship = current_ship_spot().filter(|p| same_ship_deck(pos, *p));
    nearby_spot(pos, None, ship).is_some()
}

fn ship_hold_blocked(screen: menu::Screen, vehicle_app: bool, held: bool, previous: Option<u64>) -> bool {
    screen != menu::Screen::Away || vehicle_app || (held && previous.is_none())
}

fn same_ship_deck(pos: [f32; 3], spot: [f32; 3]) -> bool {
    // Match the maker's feet-to-floor check, including when a lift starts.
    (pos[2] - 1.02 - spot[2]).abs() < 0.75
}

fn empty_ship_hint(pos: [f32; 3], spot: [f32; 3]) -> Option<(f32, String)> {
    let d = (pos[0] - spot[0]).hypot(pos[1] - spot[1]);
    // Never take priority over a lift, captain, or other actionable prompt.
    ((NEAR..6.).contains(&d) && same_ship_deck(pos, spot))
        .then(|| (f32::MAX, format!("Cash stash nearby ({:.0} m)", d.ceil())))
}

fn nearby_spot(pos: [f32; 3], home: Option<[f32; 3]>, ship: Option<[f32; 3]>) -> Option<([f32; 3], f32)> {
    [home, ship].into_iter().flatten().filter_map(|at| {
        let d = ((pos[0] - at[0]).powi(2) + (pos[1] - at[1]).powi(2)).sqrt();
        (d < NEAR && (pos[2] - at[2]).abs() < 2.2).then_some((at, d))
    }).min_by(|a, b| a.1.total_cmp(&b.1))
}

impl State {
    fn balance_changed(&mut self) {
        self.tier = None;
        // Only the visual tier crosses to the ship. STATE owns all the money.
        SHIP_TIER.store(tier_of(self.amount), Ordering::Relaxed);
    }
}

static STATE: Mutex<State> = Mutex::new(State { main: None, amount: 0, job: None, since: None, shown: Vec::new(), notice: None, tier: None, shown_props: 0 });
static NEXT_MS: AtomicU64 = AtomicU64::new(0);
static STARTED: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

/// The main home's property key.
pub(crate) fn main_home() -> Option<u32> {
    STATE.lock().unwrap_or_else(|e| e.into_inner()).main
}

/// Makes `key` (a mod-made home) the main home; the stash moves with it.
/// Answers the text for the player.
pub(crate) fn set_main_home(key: u32) -> String {
    let Some(way) = crate::shopentry::WAYS.iter().find(|w| w.key == key && (w.made.is_some() || spot_of(key).is_some())) else {
        return "That is not one of your homes.".to_owned();
    };
    let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if s.main == Some(key) {
        return format!("{} is already your main home.", way.name);
    }
    if let Some(old) = s.main {
        crate::shoprooms::set_extras(old, Vec::new());
    }
    s.main = Some(key);
    s.tier = None;
    tracing::info!("stash: main home {} ({key:08x}); the stash ({}) moves there", way.name, money(s.amount));
    if s.amount > 0 {
        format!("{} is your main home. Your stash of {} is there now.", way.name, money(s.amount))
    } else {
        format!("{} is your main home. Stash cash there.", way.name)
    }
}

/// Money paid into the stash by another part of the mod (income the
/// accounts could not hold). The stash has no limit.
pub(crate) fn stash_add(amount: i64) {
    if amount > 0 {
        let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
        s.amount += amount;
        s.balance_changed();
        tracing::info!("stash: {} paid in from elsewhere; {} now", money(amount), money(s.amount));
    }
}

/// The shop rows: one per mod-made home.
pub(crate) fn rows() -> Vec<menu::Entry> {
    crate::shopentry::WAYS
        .iter()
        .enumerate()
        .filter(|(_, w)| crate::shopentry::is_home(w))
        .map(|(i, w)| menu::Entry { key: ROW_KEY | i as u32, name: format!("Home: make {} your main home", w.name) })
        .collect()
}

pub(crate) fn is_ours(key: u32) -> bool {
    key & !0xff == ROW_KEY
}

/// The phone app's description of row `key`: the home whose page it is a
/// button of, its name and its text.
pub(crate) fn detail(key: u32) -> Option<(u32, String, String)> {
    let w = crate::shopentry::WAYS.get((key & 0xff) as usize).filter(|_| is_ours(key))?;
    Some((w.key, "Main home".to_owned(), format!("Your stash of cash is kept in your main home. Hold Y at its stash spot in {} to put money in or take it out.", w.name)))
}

/// The rows' live state for the phone app (a button on each owned home's
/// page; "Main home" on the one that is) and the rows to hide (homes not
/// owned).
pub(crate) fn live() -> (Vec<(u32, menu::Live)>, Vec<u32>) {
    let main = main_home();
    let mut live = Vec::new();
    let mut hidden = Vec::new();
    for e in rows() {
        let Some(w) = crate::shopentry::WAYS.get((e.key & 0xff) as usize) else { continue };
        if !crate::shopentry::owned(w.key) {
            hidden.push(e.key);
        } else if main == Some(w.key) {
            live.push((e.key, menu::Live { button: Some("Your stash is here".into()), tag: Some("Main home".into()), disabled: true, ..Default::default() }));
        } else {
            live.push((e.key, menu::Live { button: Some("Make it your main home".into()), price: Some("No charge".into()), ..Default::default() }));
        }
    }
    (live, hidden)
}

/// The shop's menu asked for row `key`.
pub(crate) fn ask(key: u32) {
    let i = (key & 0xff) as usize;
    let text = match crate::shopentry::WAYS.get(i) {
        Some(w) if crate::shopentry::owned(w.key) => set_main_home(w.key),
        Some(w) => format!("Buy {} first.", w.name),
        None => "That is not one of your homes.".to_owned(),
    };
    menu::status(text);
}

/// The state lines for the save (modsave.rs).
pub(crate) fn save_lines() -> Vec<String> {
    let s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    // Nothing stashed and no main home: no line (what a save without one
    // restores; modsave's check after a load then matches).
    if s.amount == 0 && s.main.is_none() {
        return Vec::new();
    }
    let mut v = vec![format!("s amount {}", s.amount)];
    if let Some(k) = s.main {
        v.push(format!("s main {k:08x}"));
    }
    v
}

/// The state of the save loaded (modsave.rs).
pub(crate) fn restore(lines: &[String]) {
    let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(old) = s.main {
        crate::shoprooms::set_extras(old, Vec::new());
    }
    s.main = None;
    s.amount = 0;
    s.job = None;
    s.since = None;
    s.shown.clear();
    s.notice = None;
    ship_spot(None);
    *PROMPT_AT.lock().unwrap_or_else(|e| e.into_inner()) = None;
    for w in crate::modsave::tagged(lines, "s") {
        match (w.first().copied(), w.get(1)) {
            (Some("amount"), Some(v)) => s.amount = v.parse().unwrap_or(0),
            (Some("main"), Some(v)) => s.main = u32::from_str_radix(v, 16).ok(),
            _ => {}
        }
    }
    s.balance_changed();
    tracing::info!("stash: state restored: main {:x?}, {}", s.main, money(s.amount));
}

/// A model's box about its origin (GET_MODEL_DIMENSIONS): min corner and size.
#[derive(Clone, Copy, Debug)]
struct Size {
    lo: [f32; 3],
    s: [f32; 3],
}

/// One piece of a pile: footprint centre (metres right and back from the
/// spot, seen from the front), the height of its bottom above the floor,
/// heading (degrees, counter-clockwise).
struct Piece {
    name: &'static str,
    at: [f32; 3],
    heading: f32,
    /// Tipped over about its own x axis (degrees).
    tilt: f32,
    /// Part of the heap (bundles and the stacks on its steps): kept whole
    /// when a pile is fitted into a room.
    core: bool,
}

/// The sizes used when GET_MODEL_DIMENSIONS gives none (box and trolley from
/// run 174; the others guessed).
fn fallback(name: &str) -> Size {
    let s = match name {
        "prop_am_con_cash_box_carry_01a" => [0.36, 0.18, 0.58],
        n if n.contains("air_cash_trolley") => [1.13, 0.90, 1.20],
        "prop_am_com_cash_binbag_01a" => [0.29, 0.42, 0.27],
        "prop_am_com_cash_bundle_01e" => [0.09, 0.19, 0.12],
        "prop_am_cs_cash_scatter_01a" => [0.75, 0.61, 0.02],
        n if n.contains("duffle") => [0.49, 0.38, 0.74],
        "prop_am_cash_counter_01a" => [0.30, 0.30, 0.25],
        _ => [0.07, 0.17, 0.02],
    };
    Size { lo: [-s[0] / 2.0, -s[1] / 2.0, 0.0], s }
}

/// Models the game offers the player as money or loot when he stands at
/// them (run 174: "(Y) CASH" at the loose notes, "(Y) TREASURE" at the gold
/// bar; run 188: "(Y) MARKED BILLS" at the tan strapped brick, which run
/// 174's one frame of it missed: the prompt does not show every time). A
/// pile never uses them.
const LOOT: [&str; 7] = [
    "prop_am_com_cash_pile_used_01a",
    "prop_am_com_cash_pile_used_02a",
    "prop_am_com_cash_pile_used_03a",
    "prop_am_com_cash_pile_used_04a",
    "prop_am_excon_gold_bar_01a",
    "prop_am_com_cash_strap_bagged_04a",
    "prop_am_com_cash_strap_bagged_02a",
];

/// The pile's models: the six the owner chose from run 174's close frames
/// less the strapped brick (a pickup, run 188), and the two containers of
/// cash he chose from run 175's pile (the bin bag and the loaded trolley;
/// not the cassette).
const BUNDLE: &str = "prop_am_com_cash_bundle_01e";
const STACK: &str = "prop_am_cs_cash_stack_01a";
const ROLL: &str = "prop_am_cs_cash_stack_roll_01a";
const SCATTER: &str = "prop_am_cs_cash_scatter_01a";
const HOLDALL: &str = "prop_am_con_bag_player_duffle_01a";
/// The trolley loaded with cash (01a is an empty glass cage, run 175).
const TROLLEY: &str = "prop_am_ld_mission_air_cash_trolley_01b";
const BINBAG: &str = "prop_am_com_cash_binbag_01a";

/// The biggest tier a home's spot holds (a spot with a `room` is also
/// fitted into it by `fit_room`).
fn max_tier(_home: u32) -> usize {
    10
}

/// The amounts at which the pile grows: tier k shows from TIER_FROM[k - 1].
const TIER_FROM: [i64; 10] = [1, 25_000, 100_000, 250_000, 500_000, 1_000_000, 5_000_000, 10_000_000, 50_000_000, 100_000_000];

/// The tier of an amount (0: no pile).
fn tier_of(amount: i64) -> usize {
    TIER_FROM.iter().filter(|&&f| amount >= f).count()
}

/// A compact stack in ship axes [forward, right, height] with yaw in degrees.
/// The bundle height and stack/roll origins are from the run 178 model boxes.
/// Each tier adds one prop without moving the others or adding any pickups.
const SHIP_PILE: [(&str, [f32; 3], f32); TIER_FROM.len()] = [
    (BUNDLE, [ 0.000,  0.000, 0.000],   0.0),
    (STACK,  [-0.175, -0.110, 0.0043], 81.0),
    (BUNDLE, [ 0.000, -0.104, 0.000],  -2.0),
    (BUNDLE, [ 0.000,  0.104, 0.000],   1.5),
    (ROLL,   [-0.167,  0.109, 0.0068], 99.0),
    (BUNDLE, [-0.050,  0.000, 0.118],  90.0),
    (BUNDLE, [ 0.050,  0.000, 0.118],  89.0),
    (BUNDLE, [ 0.197, -0.052, 0.000],   2.0),
    (BUNDLE, [ 0.197,  0.052, 0.000],  -1.0),
    (BUNDLE, [ 0.000,  0.000, 0.236],   3.0),
];

pub(crate) fn ship_piles() -> Vec<(u64, [f32; 3], f32)> {
    ship_pile_for_tier(SHIP_TIER.load(Ordering::Relaxed))
}

fn ship_pile_for_tier(tier: usize) -> Vec<(u64, [f32; 3], f32)> {
    SHIP_PILE.iter().take(tier).map(|&(name, at, yaw)| (mm3(name), at, yaw)).collect()
}

/// Both entrances settle the same outstanding ticket, even after walking away.
/// Leave any amount refused by a full account in the stash.
fn settle(amount: &mut i64, stash: bool, outcome: &crate::shopmoney::Outcome) -> i64 {
    let moved = if stash { (-outcome.delta()).max(0) } else { outcome.paid_in() };
    *amount += if stash { moved } else { -moved };
    moved
}

/// A small fixed jitter per piece (no randomness: the same pile every visit).
fn jitter(k: usize, span: f32) -> f32 {
    let h = (k as u32).wrapping_mul(2_654_435_761) >> 16;
    (h % 1000) as f32 / 1000.0 * 2.0 * span - span
}

/// The heap's layers, bottom up: columns, rows, turned 90 degrees. Each is
/// centred on the spot and no bigger than the one below. 133 bundles, 1.2 x
/// 0.8 m at the base, 0.72 m high.
const LAYERS: [(usize, usize, bool); 6] = [(12, 4, false), (5, 7, true), (8, 3, false), (3, 4, true), (5, 2, false), (2, 2, true)];

/// At most this many props in a pile: the title's table of entities
/// registered with scripts holds 400 and is shared with the game's own
/// scripts; the title stops when it is full (run 179: 250 props made, then
/// its assert; run 186: 151 in use with a 146-prop pile). Tier 10 is 150.
const MAX_PROPS: usize = 150;

/// What each tier shows (index = tier): of each heap layer the columns and
/// rows (0: none), bricks on the steps and top, floor pieces, bin bags,
/// trolleys, holdalls. Props on a deep spot: 0, 2, 5, 10, 18, 30, 49, 77,
/// 103, 130, 150. The top tiers spend the budget on bundles; the floor
/// pieces of the small tiers go into the heap.
const TIERS: [([(usize, usize); 6], usize, usize, usize, usize, usize); 11] = [
    ([(0, 0); 6], 0, 0, 0, 0, 0),
    ([(0, 0); 6], 0, 2, 0, 0, 0),
    ([(0, 0); 6], 0, 5, 0, 0, 0),
    ([(5, 1), (0, 0), (0, 0), (0, 0), (0, 0), (0, 0)], 0, 5, 0, 0, 0),
    ([(6, 2), (0, 0), (0, 0), (0, 0), (0, 0), (0, 0)], 0, 5, 1, 0, 0),
    ([(8, 3), (0, 0), (0, 0), (0, 0), (0, 0), (0, 0)], 0, 5, 1, 0, 0),
    ([(9, 4), (2, 4), (0, 0), (0, 0), (0, 0), (0, 0)], 0, 3, 1, 1, 0),
    ([(12, 4), (4, 6), (0, 0), (0, 0), (0, 0), (0, 0)], 0, 3, 1, 1, 0),
    ([(12, 4), (5, 7), (4, 3), (0, 0), (0, 0), (0, 0)], 0, 3, 2, 2, 1),
    ([(12, 4), (5, 7), (8, 3), (3, 4), (0, 0), (0, 0)], 2, 3, 2, 3, 1),
    ([(12, 4), (5, 7), (8, 3), (3, 4), (5, 2), (2, 2)], 4, 4, 3, 4, 2),
];

/// The pile of tier 1 to 10, front towards -y. Tier 10: a heap of banded
/// bundles laid like masonry (six layers, every other one turned 90
/// degrees), flat stacks and rolls on its top and side steps, loose notes
/// with a bundle standing in them at its foot, three bin bags of cash (one
/// tipped over), four loaded cash trolleys in a row behind it and two black
/// holdalls at its sides. The small tiers are notes and a stack on the
/// floor; the heap starts as a row of bundles and gains rows, a wider base
/// and layers; the first bin bag comes at $250,000, the first trolley at
/// $1M. `deep`: room behind the heap for the trolleys (1.4 m); else, with
/// `wide`, two stand at its sides; else none. Sizes from the models' own
/// boxes.
fn tier_pile(tier: usize, wide: bool, deep: bool, size: &dyn Fn(&'static str) -> Size) -> Vec<Piece> {
    let mut v = Vec::new();
    let mut k = 0usize;
    let mut put = |name: &'static str, x: f32, y: f32, z: f32, heading: f32, tilt: f32, core: bool| {
        k += 1;
        v.push(Piece { name, at: [x, y, z], heading: heading.rem_euclid(360.0), tilt, core });
    };
    let (heap, n_steps, n_floor, n_bags, n_trolleys, n_holdalls) = TIERS[tier.min(10)];
    let b = size(BUNDLE);
    let (bw, bd, bh) = (b.s[0] + 0.01, b.s[1] + 0.01, b.s[2]);
    let mut ext = [(0.0f32, 0.0f32); 6];
    let mut top_layer = None;
    for (l, &(cols, rows, turned)) in LAYERS.iter().enumerate() {
        let (px, py) = if turned { (bd, bw) } else { (bw, bd) };
        ext[l] = (cols as f32 * px / 2.0, rows as f32 * py / 2.0);
        let (n_cols, n_rows) = heap[l];
        if n_rows == 0 {
            continue;
        }
        top_layer = Some((l, n_cols as f32 * px / 2.0));
        for r in 0..n_rows {
            // The bottom layer fills from the front; the others are centred.
            let y = if l == 0 { -(rows as f32) * py / 2.0 + (r as f32 + 0.5) * py } else { (r as f32 - (n_rows as f32 - 1.0) / 2.0) * py };
            // Masonry: rows alternate a quarter bundle left and right.
            let shift = if r % 2 == 1 { px / 4.0 } else { -px / 4.0 };
            for c in 0..n_cols {
                let x = (c as f32 - (n_cols as f32 - 1.0) / 2.0) * px + shift;
                let id = l * 1000 + r * 40 + c;
                put(BUNDLE, x + jitter(id, 0.004), y + jitter(id + 7, 0.004), l as f32 * bh, if turned { 90.0 } else { 0.0 } + jitter(id + 13, 2.5), 0.0, true);
            }
        }
    }
    // Stacks and rolls: two on the top, then one on each side step of the
    // bottom layer.
    let (bx, by) = ext[0];
    if let Some((l, hx)) = top_layer {
        let top = (l as f32 + 1.0) * bh;
        let nx = ext[1].0;
        let steps: [(&'static str, f32, f32, f32, f32); 4] = [
            (STACK, -hx * 0.4, 0.0, top, 80.0),
            (ROLL, hx * 0.4, 0.02, top, 100.0),
            (STACK, -(bx + nx) / 2.0, 0.05, bh, 5.0),
            (ROLL, (bx + nx) / 2.0, -0.05, bh, 175.0),
        ];
        for (i, &(name, x, y, z, h)) in steps.iter().enumerate().take(n_steps) {
            put(name, x, y, z, h + jitter(i + 600, 10.0), 0.0, true);
        }
    }
    // Around the foot: loose notes, a bundle standing in them, a stack and
    // a roll lying on them (2 cm up).
    let f = -by - 0.05;
    let floor: [(&'static str, f32, f32, f32, f32); 5] = [
        (SCATTER, -0.30, f - 0.32, 0.0, 25.0),
        (STACK, 0.15, f - 0.15, 0.0, 70.0),
        (BUNDLE, -0.15, f - 0.30, 0.02, 35.0),
        (ROLL, -0.40, f - 0.50, 0.02, 300.0),
        (SCATTER, 0.50, f - 0.40, 0.0, 200.0),
    ];
    for &(name, x, y, z, h) in floor.iter().take(n_floor) {
        put(name, x, y, z, h, 0.0, false);
    }
    // Bin bags: the front corners, then one tipped over beside the left one.
    let bag = size(BINBAG);
    let fy = f - bag.s[1] / 2.0 - 0.02;
    let bags: [(f32, f32, f32, f32, f32); 3] = [(-(bx + 0.05), fy, 0.0, 15.0, 0.0), (bx + 0.05, fy, 0.0, 340.0, 0.0), (-(bx + 0.45), fy - 0.05, bag.s[1] / 2.0 - 0.06, 80.0, 82.0)];
    for &(x, y, z, h, tilt) in bags.iter().take(n_bags) {
        put(BINBAG, x, y, z, h, tilt, false);
    }
    // Loaded trolleys: a row of four behind the heap (deep spots), the
    // inner two first; else two at the heap's back corners (wide spots).
    let t = size(TROLLEY);
    let (tw, td) = (t.s[0] + 0.04, t.s[1]);
    let back = by + 0.15 + td / 2.0;
    let row: [(f32, f32); 4] = [(-tw / 2.0, back), (tw / 2.0, back), (-1.5 * tw, back), (1.5 * tw, back)];
    let sides: [(f32, f32); 2] = [(-(bx + 0.15 + tw / 2.0), by - td / 2.0), (bx + 0.15 + tw / 2.0, by - td / 2.0)];
    let slots: &[(f32, f32)] = if deep { &row } else if wide { &sides } else { &[] };
    for &(x, y) in slots.iter().take(n_trolleys) {
        put(TROLLEY, x, y, 0.0, 0.0, 0.0, false);
    }
    // Black holdalls at the heap's sides, towards the front.
    let h = size(HOLDALL);
    let hx = if !deep && wide { bx + 0.15 + tw + 0.1 + h.s[0] / 2.0 } else { bx + 0.35 + h.s[0] / 2.0 };
    for &(x, hd) in [(-hx, 20.0f32), (hx, 340.0)].iter().take(n_holdalls) {
        put(HOLDALL, x, -by + 0.1, 0.0, hd, 0.0, false);
    }
    v.truncate(MAX_PROPS);
    v
}

/// Pieces placed at a spot on the floor whose front faces `face` (degrees,
/// counter-clockwise from north): each model's origin put so that its box
/// stands where the piece says.
fn place_pieces(pieces: &[Piece], size: &dyn Fn(&'static str) -> Size, spot: [f32; 3], face: f32) -> Vec<Extra> {
    // The pieces are drawn facing south (front = -y); turned to `face`.
    let turn = (face - 180.0).to_radians();
    let rot = |x: f32, y: f32, a: f32| (x * a.cos() - y * a.sin(), x * a.sin() + y * a.cos());
    pieces
        .iter()
        .map(|p| {
            let z = size(p.name);
            let heading = (p.heading + face - 180.0).rem_euclid(360.0);
            // The box's footprint centre about the origin, turned with the piece.
            let (cx, cy) = rot(z.lo[0] + z.s[0] / 2.0, z.lo[1] + z.s[1] / 2.0, heading.to_radians());
            let (wx, wy) = rot(p.at[0], p.at[1], turn);
            Extra { model: mm3(p.name), at: [spot[0] + wx - cx, spot[1] + wy - cy, spot[2] + p.at[2] - z.lo[2]], heading, nosnap: true, tilt: p.tilt }
        })
        .collect()
}

/// A piece's footprint in the pile's frame (x right, y back): its box turned
/// by its heading (a piece tipped over lies on its side): x min, x max, y
/// min, y max.
fn footprint(p: &Piece, size: &dyn Fn(&'static str) -> Size) -> [f32; 4] {
    let z = size(p.name);
    let (sx, sy) = if p.tilt.abs() > 45.0 { (z.s[0], z.s[2]) } else { (z.s[0], z.s[1]) };
    let h = p.heading.to_radians();
    let hx = (sx / 2.0 * h.cos()).abs() + (sy / 2.0 * h.sin()).abs();
    let hy = (sx / 2.0 * h.sin()).abs() + (sy / 2.0 * h.cos()).abs();
    [p.at[0] - hx, p.at[0] + hx, p.at[1] - hy, p.at[1] + hy]
}

/// The pile kept inside a corner (`Spot::room`: half width, front, back):
/// its heap (or, for a small tier without one, its first floor piece) moved
/// back to 5 cm from the room's back and inside its sides, then every other
/// piece still outside the room left out. None when the heap itself does
/// not fit: the tier is too big for the corner.
fn fit_room(mut pieces: Vec<Piece>, size: &dyn Fn(&'static str) -> Size, room: [f32; 3]) -> Option<Vec<Piece>> {
    const MARGIN: f32 = 0.05;
    let [half, front, back] = room;
    let core: Vec<[f32; 4]> = match pieces.iter().filter(|p| p.core).map(|p| footprint(p, size)).collect::<Vec<_>>() {
        c if !c.is_empty() => c,
        _ => pieces.first().map(|p| vec![footprint(p, size)]).unwrap_or_default(),
    };
    if core.is_empty() {
        return Some(pieces);
    }
    let b = core.iter().fold([f32::MAX, f32::MIN, f32::MAX, f32::MIN], |a, f| [a[0].min(f[0]), a[1].max(f[1]), a[2].min(f[2]), a[3].max(f[3])]);
    if b[1] - b[0] > 2.0 * half || b[3] - b[2] > front + back - MARGIN {
        return None;
    }
    let dx = 0f32.clamp(-half - b[0], half - b[1]);
    let dy = back - MARGIN - b[3];
    for p in &mut pieces {
        p.at[0] += dx;
        p.at[1] += dy;
    }
    pieces.retain(|p| {
        let f = footprint(p, size);
        p.core || (f[0] >= -half && f[1] <= half && f[2] >= -front && f[3] <= back)
    });
    Some(pieces)
}

/// A model's box (GET_MODEL_DIMENSIONS), or the fallback.
///
/// # Safety
/// As `call`.
unsafe fn size_of(image: usize, name: &'static str) -> Size {
    // SAFETY: by contract.
    match unsafe { crate::shoprooms::dims(image, mm3(name)) } {
        Some((lo, hi)) => Size { lo, s: [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]] },
        None => fallback(name),
    }
}

/// On every call of the shop's hook (a script thread, inside a native call).
pub(crate) fn tick(image: usize, handler: usize) {
    if image == 0 || handler == 0 || std::env::var("LARP_STASH").as_deref() == Ok("0") {
        return;
    }
    let now = STARTED.get_or_init(Instant::now).elapsed().as_millis() as u64;
    if now < NEXT_MS.load(Ordering::Relaxed) {
        return;
    }
    NEXT_MS.store(now + 100, Ordering::Relaxed);
    // SAFETY: on the hook's script thread inside a native call.
    unsafe { step(image, handler, now) };
}

/// # Safety
/// As `call`.
unsafe fn step(image: usize, handler: usize, now: u64) {
    // SAFETY: by contract, throughout.
    unsafe {
        let me = call(handler, &[]);
        if me[0] == 0 && me[1] == 0 {
            return;
        }
        // LARP_STASH_SHOW=max@<x>,<y>,<z>[,<face deg>]@<world s>: the biggest
        // pile made once at that floor spot (a test away from any home; kept
        // to the end of the run).
        if let (Some(w), Some(v)) = (larp_hle::settings::shop::world_ms(), std::env::var("LARP_STASH_SHOW").ok()) {
            static SHOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            let mut it = v.split('@');
            let (_what, at, t) = (it.next().unwrap_or(""), it.next().unwrap_or(""), it.next().and_then(|t| t.trim().parse::<f64>().ok()));
            let p: Vec<f32> = at.split(',').filter_map(|x| x.trim().parse().ok()).collect();
            if p.len() >= 3 && t.is_some_and(|t| w >= (t * 1000.0) as u64) && !SHOWN.swap(true, Ordering::Relaxed) {
                let size = |name: &'static str| size_of(image, name);
                let mut pieces = tier_pile(10, true, true, &size);
                pieces.retain(|p| !LOOT.contains(&p.name));
                let list = place_pieces(&pieces, &size, [p[0], p[1], p[2]], p.get(3).copied().unwrap_or(180.0));
                for (piece, x) in pieces.iter().zip(&list) {
                    let z = size(piece.name);
                    tracing::info!("stash show: {} box lo {:?} size {:?} -> at ({:.2} {:.2} {:.2}) heading {:.0}", piece.name, z.lo, z.s, x.at[0], x.at[1], x.at[2], x.heading);
                }
                tracing::info!("stash show: the biggest pile, {} props, at ({:.2} {:.2} {:.2})", list.len(), p[0], p[1], p[2]);
                crate::shoprooms::test_props(list);
            }
        }
        let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
        // LARP_STASH_MAIN=<key hex>@<world s>|...: a test picks the main home
        // at those moments (the stash moves with it).
        if let (Some(w), Some(v)) = (larp_hle::settings::shop::world_ms(), std::env::var("LARP_STASH_MAIN").ok()) {
            static DONE: AtomicU64 = AtomicU64::new(0);
            let steps: Vec<(u32, u64)> = v.split('|').filter_map(|x| x.split_once('@').and_then(|(k, t)| Some((u32::from_str_radix(k.trim(), 16).ok()?, (t.trim().parse::<f64>().ok()? * 1000.0) as u64)))).collect();
            let done = DONE.load(Ordering::Relaxed) as usize;
            if let Some(&(key, _)) = steps.get(done).filter(|x| w >= x.1) {
                DONE.store(done as u64 + 1, Ordering::Relaxed);
                drop(s);
                let text = set_main_home(key);
                tracing::info!("stash test: {text}");
                s = STATE.lock().unwrap_or_else(|e| e.into_inner());
            }
        }
        // LARP_STASH_TEST=<stash|take|add>:<n>@<world s>|...: the actions a
        // hold would ask, at those moments (a test of money, pile and state).
        if let (Some(w), Some(v)) = (larp_hle::settings::shop::world_ms(), std::env::var("LARP_STASH_TEST").ok()) {
            static DONE: AtomicU64 = AtomicU64::new(0);
            let steps: Vec<(&str, u32, u64)> = v
                .split('|')
                .filter_map(|x| {
                    let (a, t) = x.split_once('@')?;
                    let (k, n) = a.split_once(':')?;
                    Some((k, n.parse().ok()?, (t.trim().parse::<f64>().ok()? * 1000.0) as u64))
                })
                .collect();
            let done = DONE.load(Ordering::Relaxed) as usize;
            if let Some(&(kind, n, t)) = steps.get(done).filter(|x| w >= x.2 && s.job.is_none()) {
                let _ = t;
                DONE.store(done as u64 + 1, Ordering::Relaxed);
                tracing::info!("stash test: {kind} {}", money(i64::from(n)));
                if kind == "add" {
                    s.amount += i64::from(n);
                    s.balance_changed();
                } else {
                    let inventory = call(image + INVENTORY_ID_FROM_PED, &[me[0], me[1]])[0] as u32;
                    let stash = kind == "stash";
                    let ask = if stash { Ask::Charge(n) } else { Ask::Income(n) };
                    match crate::shopmoney::start(image, inventory, ask, "the stash (test)") {
                        Ok(t) => s.job = Some((t, stash, n)),
                        Err(e) => tracing::info!("stash test: not started: {e}"),
                    }
                }
            }
        }
        // The pile: the props of the amount's tier in the main home.
        if let Some(main) = s.main {
            let tier = tier_of(s.amount);
            if s.tier != Some((main, tier)) {
                let size = |name: &'static str| size_of(image, name);
                let list = match spot_of(main) {
                    Some(spot) if tier > 0 => {
                        // The largest tier that fits the script entity table:
                        // what is free past the game's reserve, and the props
                        // of the pile there now (they go when it changes).
                        let room_left = crate::shoprooms::script_pool(image).map_or(i32::MAX, |(in_use, cap)| cap as i32 - crate::shoprooms::RESERVE_FOR_GAME - in_use + s.shown_props as i32);
                        let mut t = tier.min(max_tier(main));
                        let mut pieces;
                        let mut too_big = 0;
                        loop {
                            pieces = tier_pile(t, spot.wide, spot.deep, &size);
                            pieces.retain(|p| !LOOT.contains(&p.name));
                            let all = pieces.len();
                            // A corner spot: the largest tier whose heap fits it.
                            if let Some(room) = spot.room {
                                match fit_room(pieces, &size, room) {
                                    Some(fitted) => {
                                        if fitted.len() < all {
                                            tracing::info!("stash: tier {t} fitted into the corner ({:.2} m wide, {:.2} m deep): {} of {all} pieces kept", 2.0 * room[0], room[1] + room[2], fitted.len());
                                        }
                                        pieces = fitted;
                                    }
                                    None if t > 1 => {
                                        too_big = t;
                                        t -= 1;
                                        continue;
                                    }
                                    None => pieces = Vec::new(),
                                }
                            }
                            if pieces.len() as i32 <= room_left || t <= 1 {
                                break;
                            }
                            t -= 1;
                        }
                        if too_big > 0 {
                            tracing::info!("stash: tier {too_big} and up do not fit the corner; the pile stops at tier {t}");
                        }
                        if t < tier.min(max_tier(main)) {
                            tracing::warn!("stash: the pile shown at tier {t}, not {}: the corner or the script entity table (room for {room_left} props)", tier.min(max_tier(main)));
                        }
                        let list = place_pieces(&pieces, &size, spot.at, spot.face);
                        let b = list.iter().fold([f32::MAX, f32::MIN, f32::MAX, f32::MIN, f32::MIN], |a, x| [a[0].min(x.at[0]), a[1].max(x.at[0]), a[2].min(x.at[1]), a[3].max(x.at[1]), a[4].max(x.at[2])]);
                        tracing::info!("stash: pile tier {t}: the props' places span x {:.2}..{:.2}, y {:.2}..{:.2}, highest z {:.2}", b[0], b[1], b[2], b[3], b[4]);
                        list
                    }
                    _ => Vec::new(),
                };
                s.shown_props = list.len();
                tracing::info!("stash: pile tier {tier} ({} props) for {} in {main:08x}", list.len(), money(s.amount));
                crate::shoprooms::set_extras(main, list);
                s.tier = Some((main, tier));
            }
        }
        // A request's outcome: the amount changes in the same tick.
        if let Some((ticket, stash, asked)) = s.job {
            if let Some(o) = crate::shopmoney::take(ticket) {
                let moved = settle(&mut s.amount, stash, &o);
                s.balance_changed();
                let text = match (stash, moved) {
                    (true, 0) => format!("Not stashed: {}.", o.why()),
                    (true, m) => format!("{} stashed. Stash: {}.", money(m), money(s.amount)),
                    (false, 0) => "Nothing taken: your accounts are full.".to_owned(),
                    (false, m) if m < i64::from(asked) => format!("{} taken; your accounts are full. Stash: {}.", money(m), money(s.amount)),
                    (false, m) => format!("{} taken. Stash: {}.", money(m), money(s.amount)),
                };
                tracing::info!("stash: {text} (cash {} -> {})", money(o.before), money(o.after));
                s.notice = Some((text, now + 4000));
                s.job = None;
            }
        }
        // Both entrances offer exactly one line, with the same hold and limits.
        let here = crate::shopentry::inside_home().filter(|k| s.main == Some(*k));
        let home = here.and_then(|k| spot_of(k).map(|x| x.at));
        let r = call(image + GET_ENTITY_COORDS, &[me[0], me[1], 1]);
        let pos = [f32::from_bits(r[0] as u32), f32::from_bits((r[0] >> 32) as u32), f32::from_bits(r[1] as u32)];
        let ship = current_ship_spot().filter(|p| same_ship_deck(pos, *p));
        let nearby = nearby_spot(pos, home, ship);
        let at_ship = ship.is_some() && nearby.is_none_or(|(at, _)| Some(at) == ship);
        // Settlements above still complete while the phone is up. Discard a
        // queued hold, then wait for Y to be released before offering a new one.
        if at_ship && ship_hold_blocked(menu::screen(), menu::phone(), menu::y_down(), s.since) {
            s.since = None;
            s.shown.clear();
            *PROMPT_AT.lock().unwrap_or_else(|e| e.into_inner()) = None;
            crate::shopprompt::offer(Source::Stash, None);
            let _ = crate::shopprompt::pressed(Source::Stash);
            return;
        }
        let d = nearby.map(|(_, distance)| distance);
        *PROMPT_AT.lock().unwrap_or_else(|e| e.into_inner()) = nearby.map(|(at, _)| at);
        if let Some(n) = s.notice.clone().filter(|n| now < n.1) {
            s.since = None;
            s.shown.clear();
            crate::shopprompt::offer(Source::Stash, Some((d.unwrap_or(0.0), n.0)));
            return;
        }
        let Some(d) = d else {
            s.since = None;
            s.shown.clear();
            let hint = ship.filter(|_| s.amount == 0).and_then(|at| empty_ship_hint(pos, at));
            crate::shopprompt::offer(Source::Stash, hint);
            return;
        };
        if s.job.is_some() {
            crate::shopprompt::offer(Source::Stash, Some((d, "Counting the cash.".to_owned())));
            return;
        }
        // The options: stash steps, then take steps while there is a stash.
        let mut options: Vec<(bool, u32)> = STEPS.iter().map(|&a| (true, a)).collect();
        options.extend(STEPS.iter().filter(|&&a| i64::from(a) <= s.amount).map(|&a| (false, a)));
        if s.amount > 0 && s.amount < i64::from(STEPS[0]) {
            options.push((false, s.amount as u32));
        }
        let since = *s.since.get_or_insert(now);
        let option = options[((now - since) / STEP_MS) as usize % options.len()];
        s.shown.push((now, Some(option)));
        s.shown.retain(|x| now < x.0 + 1500);
        let line = if option.0 { format!("Hold Y   Stash {}", money(i64::from(option.1))) } else { format!("Hold Y   Take {}", money(i64::from(option.1))) };
        crate::shopprompt::offer(Source::Stash, Some((d, line)));
        // Consume a queued press on arrival, but never apply a hold from a
        // previous location or the transfer notice to a newly offered option.
        if crate::shopprompt::pressed(Source::Stash) && now > since {
            // The option that showed when the hold began (0.6 s ago).
            let chosen = s.shown.iter().find(|x| now.saturating_sub(x.0) <= 700).and_then(|x| x.1).unwrap_or(option);
            let inventory = call(image + INVENTORY_ID_FROM_PED, &[me[0], me[1]])[0] as u32;
            let ask = if chosen.0 { Ask::Charge(chosen.1) } else { Ask::Income(chosen.1) };
            match crate::shopmoney::start(image, inventory, ask, if chosen.0 { "the stash (in)" } else { "the stash (out)" }) {
                Ok(t) => {
                    tracing::info!("stash: {ask:?} asked at the spot");
                    s.job = Some((t, chosen.0, chosen.1));
                }
                Err(e) => s.notice = Some((larp_i18n::tr_args("Not now: {0}.", &[&e.to_string()]), now + 3000)),
            }
            s.since = Some(now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ship_prompt_tracks_frames_between_maker_ticks_and_expires() {
        let boat = [4, 8];
        let start = Instant::now();
        let mut spot = ShipSpot { boat, local: [1., 0., 9.53], selected: start, projected: None };
        assert_eq!(spot.position(start), None);
        // 12 m/s for a quarter second is already outside the original reach.
        let mut player = [0., 1., 10.55];
        for frame in 0..=15 {
            let now = start + Duration::from_millis(frame * 1000 / 60);
            let east = frame as f32 * 0.2;
            spot.project(boat, now, |[f, r, z]| [east + r, f, z]);
            player[0] = east;
            assert_eq!(nearby_spot(player, None, spot.position(now)).unwrap().1, 0.);
        }
        let turn = start + Duration::from_millis(275);
        spot.project(boat, turn, |[f, r, z]| [3. + f, -r, z]);
        assert_eq!(spot.position(turn), Some([4., 0., 9.53]));
        assert_eq!(spot.position(turn + Duration::from_millis(150)), None);
        let stale = start + Duration::from_millis(600);
        spot.project(boat, stale, |v| v);
        assert_eq!(spot.position(stale), None);
        spot.selected = stale;
        spot.project([4, 9], stale, |v| v);
        assert_eq!(spot.position(stale), None);
    }

    #[test]
    fn ship_hold_waits_for_phone_close_and_a_fresh_press() {
        use menu::Screen::{App, Away, Home};
        assert!(ship_hold_blocked(Home, false, true, Some(1)));
        assert!(ship_hold_blocked(App(1), false, false, Some(1)));
        assert!(ship_hold_blocked(Away, true, false, Some(1)));
        assert!(ship_hold_blocked(Away, false, true, None));
        assert!(!ship_hold_blocked(Away, false, false, None));
        assert!(!ship_hold_blocked(Away, false, true, Some(2)));
    }

    #[test]
    fn empty_ship_hint_is_local_and_yields_to_actions() {
        let spot = [0., 0., 9.53];
        let (priority, text) = empty_ship_hint([3.5, 0., 10.55], spot).unwrap();
        assert_eq!(priority, f32::MAX);
        assert!(text.contains("4 m") && !text.contains("Hold Y"));
        assert!(empty_ship_hint([1., 0., 10.55], spot).is_none());
        assert!(empty_ship_hint([6., 0., 10.55], spot).is_none());
        assert!(empty_ship_hint([3.5, 0., 7.55], spot).is_none());
        assert!(empty_ship_hint([3.5, 0., 13.55], spot).is_none());
    }

    #[test]
    fn stash_prompt_follows_the_ship_and_keeps_the_home_spot() {
        let home = [8., 4., 1.];
        let ship = [72., 4., 1.];
        let moved = [75., 4., 1.];
        assert_eq!(nearby_spot(ship, None, Some(ship)), Some((ship, 0.)));
        assert_eq!(nearby_spot(ship, Some(home), Some(moved)), None);
        assert_eq!(nearby_spot([74., 4., 2.], Some(home), Some(moved)), Some((moved, 1.)));
        assert_eq!(nearby_spot([75., 4., 4.], None, Some(moved)), None);
        assert_eq!(nearby_spot(moved, None, None), None);
        assert_eq!(nearby_spot(home, Some(home), None), Some((home, 0.)));
    }

    #[test]
    fn ship_pile_grows_one_non_pickup_per_balance_tier() {
        let mut previous = ship_pile_for_tier(tier_of(0));
        assert!(previous.is_empty());
        for (i, &amount) in TIER_FROM.iter().enumerate() {
            assert_eq!(ship_pile_for_tier(tier_of(amount - 1)), previous);
            let pile = ship_pile_for_tier(tier_of(amount));
            assert!(pile.starts_with(&previous));
            assert_eq!(pile.len(), i + 1);
            let (model, [f, r, z], yaw) = pile[i];
            assert!(!LOOT.iter().any(|name| mm3(name) == model));
            assert!(f.abs() < 0.21 && r.abs() < 0.15 && (0.0..0.25).contains(&z) && yaw.is_finite());
            previous = pile;
        }
        assert_eq!(ship_pile_for_tier(tier_of(i64::MAX)), previous);
    }

    #[test]
    fn shared_stash_credits_only_actual_transfers() {
        let mut amount = 15_000;
        let charge = crate::shopmoney::Outcome { ask: Ask::Charge(10_000), state: Some(5), code: 0, before: 12_000, after: 2_000 };
        let refused = crate::shopmoney::Outcome { state: Some(6), after: charge.before, ..charge };
        assert_eq!(settle(&mut amount, true, &refused), 0);
        assert_eq!(amount, 15_000);
        assert_eq!(settle(&mut amount, true, &charge), 10_000);
        assert_eq!(tier_of(amount), 2);
        let partial = crate::shopmoney::Outcome { ask: Ask::Income(10_000), before: 999_998_000, after: 1_000_000_000, ..charge };
        assert_eq!(settle(&mut amount, false, &partial), 2_000);
        assert_eq!(amount, 23_000);
        assert_eq!(tier_of(amount), 1);
    }

    /// Key Lento House's box (revision 6, 1.0 x 1.5 m) with the census sizes:
    /// tier 6's heap (nine bundles across, 0.94 m) fits, tier 7's (twelve,
    /// 1.25 m) does not; what is kept stays inside the box.
    #[test]
    fn a_pile_is_fitted_into_its_corner() {
        let room = [0.5, 0.75, 0.75];
        let size = |n: &'static str| fallback(n);
        let six = fit_room(tier_pile(6, false, false, &size), &size, room).expect("tier 6 fits");
        assert!(six.iter().any(|p| p.core));
        for p in &six {
            let f = footprint(p, &size);
            assert!(f[0] >= -0.5 - 0.01 && f[1] <= 0.5 + 0.01 && f[2] >= -0.75 - 0.01 && f[3] <= 0.75, "{} at {:?}", p.name, f);
        }
        assert!(fit_room(tier_pile(7, false, false, &size), &size, room).is_none());
        // A small tier has no heap: its first floor piece leads, and fits.
        assert!(fit_room(tier_pile(1, false, false, &size), &size, room).is_some_and(|v| !v.is_empty()));
    }
}
