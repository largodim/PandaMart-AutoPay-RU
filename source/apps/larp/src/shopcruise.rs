//! The cruise ship, sold in PandaMart's Boats (STRETCH.md 1.1, runs 659, 661,
//! 664, 669): the cutscene model am_cutscene_cruiseship_01 put on a hidden
//! speeder700gt on every call of the shop's hook (shopstretch.rs's rig, so
//! the boat's pitch never reaches it), an invisible barge 28 m up as its top
//! deck, and the player at the hidden boat's wheel with the camera kept far
//! behind. On a captain's voyage, the moving deck carries the player through
//! contact with the floor. Manual driving keeps the original camera and rig.
//!
//! Flow: bought on its row (exact charge through shopmoney); its row's button
//! then takes him aboard (the parts are made where it was left, inside the
//! script entity table's guard) or ashore. On deck by the helm, "Hold Y   Take
//! the helm" puts him at the wheel; leaving the wheel (the game's Y) stops it
//! and puts him back on deck. Saved per save: `c <x> <y> <heading>`.

use std::sync::Mutex;

use larp_hle::settings::shop as menu;

use super::{Rooms, call, mm3, place, read, token_of, u64_at, unplace, with_program, TASK_PIN, TASK_UNPIN};
use crate::modaddr::Addr;
use crate::shopmoney::{Ask, money};

#[path = "shopcruisedeck.rs"]
pub(super) mod deck;
#[path = "shopcruisesecurity.rs"]
mod security;
#[path = "shopcruiseparty.rs"]
mod party;
#[path = "shopcruisecrew.rs"]
mod crew;
#[path = "shopcruisecash.rs"]
mod cash;
#[path = "shopcruiselevels.rs"]
mod levels;
#[path = "shopcruiselights.rs"]
pub(super) mod lights;
#[path = "shopcruisecar.rs"]
mod car;
#[path = "shopcruisefilm.rs"]
pub(super) mod film;
#[path = "shopcruisefloor.rs"]
mod walkway;
#[path = "shopsearoute.rs"]
mod searoute;

/// Its catalogue key (no game item has it).
pub(crate) const KEY: u32 = 0x4352_5553;
/// Twice the dearest yacht. (Run 672: $40,000,000 could not be paid from that
/// save's stacks the title takes; $7,500,000 was paid in parts in 667.)
/// (shopconfig's `cruise_ship`.)
pub(crate) fn price() -> u32 {
    crate::shopconfig::money(crate::shopconfig::K::CRUISE_SHIP)
}
pub(crate) const NAME: &str = "Cruise ship";
pub(crate) const ABOUT: &str = "A 300 m cruise ship with a captain. Choose a place on this page and he sails her there, or drive her yourself from the helm. A few steps from the helm, hold Y to go below: the cabins, deck 4, the sun deck, the pool deck and the helipad. She waits in open water south of Fisher Island.";

/// Where a new one waits: open sea south of Fisher Island (x, y, heading),
/// the place of runs 659-669.
const HOME: [f32; 3] = [1500.0, -2600.0, 0.0];
/// Where "Go ashore" puts him: the Dalton Island jetty (yacht berth's spot).
const ASHORE: [f32; 4] = [-1104.19, -2297.34, 2.4, 30.0];
/// The parts are made within this distance of its place, or when he goes
/// aboard, and let go beyond it when he is not aboard.
const NEAR: f32 = 500.0;
/// The deck plate's height (prop_am_barge_01a's origin; its top is 29.98).
const PLATE_Z: f32 = 28.0;
/// The deck plate's top above its origin (a standing root is about 0.8 m higher).
pub(super) const PLATE_TOP: f32 = 1.98;
/// The helm line reaches this far from the deck's middle (flat).
const HELM_NEAR: f32 = 1.5;

const SHIP: &str = "am_cutscene_cruiseship_01";
pub(super) const PLATE: &str = "prop_am_barge_01a";

// The moving deck uses the exterior found in the port survey.
// Its pivot is not at the walking surface. At boat heading 270 degrees,
// the copy faces east at 114 degrees and the landing is (+34,+8) from it.
const PORT_HULL: u64 = 0x95a4_dafe_b3ff_1380;
const PORT_OFFSET: [f32; 2] = [-34.0, 8.0];
const PORT_TURN: f32 = -156.0;
const PORT_ORIGIN_Z: f32 = 25.75;
const PROMENADE_Z: f32 = 36.76;

// Enabled in the v5 DLL. Explicit zero selects the old ship for troubleshooting.
fn deck_preview() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| super::switch("PHONEMOD_CRUISE_DECKS").as_deref() == Some("1"))
}

fn port_copy() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| {
        deck_preview() || (super::switch("LARP_CRUISE_TEST").is_some()
            && super::switch("LARP_CRUISE_PORT_COPY").as_deref() == Some("1"))
    })
}

pub(crate) fn moving_lift(text: &str) -> bool {
    text.starts_with("Lift to the ") && levels::enabled()
}

fn plate_z() -> f32 {
    if port_copy() { PROMENADE_Z - PLATE_TOP } else { PLATE_Z }
}

fn ship_key() -> u64 {
    if port_copy() { PORT_HULL } else { mm3(SHIP) }
}

const BOAT: &str = "speeder700gt";
/// mm3("System.Threading.Tasks.Task`1<RSGS.Core.Vehicle>") (shopstretch.rs).
const VEHICLE_TASK: u64 = 0xb160_382e_3f59_ff92;

const CREATE_VEHICLE: Addr = Addr(0x4a8_0260);
const DOES_EXIST: Addr = Addr(0x3c0_7510);
const GET_COORDS: Addr = Addr(0x3c0_9d00);
const GET_HEADING: Addr = Addr(0x3c0_9ed0);
const SET_COORDS: Addr = Addr(0x3c1_3760);
const SET_HEADING: Addr = Addr(0x3c1_3b80);
const SET_VISIBLE: Addr = Addr(0x3c1_4f80);
const FREEZE: Addr = Addr(0x3c0_8a00);
const REQUEST_COLLISION: Addr = Addr(0x446_9e80);
const INTO_VEHICLE: Addr = Addr(0x4bf_8ea0);
const ENGINE_ON: Addr = Addr(0x4a9_3160);
const SET_BOAT_ANCHOR: Addr = Addr(0x4a8_e620);
const SET_BOAT_LOW_LOD_ANCHOR_DISTANCE: Addr = Addr(0x4a8_e740);
const SET_VEHICLE_LOD_MULTIPLIER: Addr = Addr(0x4a9_3cd0);
const ACTIVATE_PHYSICS: Addr = Addr(0x44f_bb70);
const FORWARD_SPEED: Addr = Addr(0x4a9_33c0);
pub(super) const IS_PED_ON_FOOT: Addr = Addr(0x4bd_1280);
const CLEAR_NOW: Addr = Addr(0x44b_d5c0);
const SET_ENTITY_AS_MISSION_ENTITY: Addr = Addr(0x3c1_2f00);
const DELETE_VEHICLE: Addr = Addr(0x4a8_0530);
/// GET_ENTITY_SPEED (entity 2) -> m/s.
const SPEED: Addr = Addr(0x3c0_a900);
const CREATE_PED: Addr = Addr(0x4bc_8dc0);
const DELETE_PED: Addr = Addr(0x4bc_9280);
const BLOCK_EVENTS: Addr = Addr(0x4bd_5cb0);
const KEEP_TASK: Addr = Addr(0x4bd_95e0);
const INVINCIBLE: Addr = Addr(0x3c1_4370);
const SET_ROTATION: Addr = Addr(0x3c1_4d00);
const SET_COORDS_NO_OFFSET: Addr = Addr(0x3c1_36d0);
/// IS_ENTITY_IN_WATER (entity 2).
const IN_WATER: Addr = Addr(0x3c0_e0a0);
/// CAMERA::_INITIATE_SCREEN_FADE_OUT (request name hash, ms, six more cells
/// 0) and _REVOKE_SCREEN_FADE_OUT (request name hash, fade-in ms, 0), the
/// game's fades (the vise docs, cam-hud-streaming: DO_SCREEN_FADE_* are gone),
/// IS_SCREEN_FADED_OUT.
const FADE_OUT: Addr = Addr(0x3cd_38f0);
const FADE_REVOKE: Addr = Addr(0x3cd_6350);
const FADED_OUT: Addr = Addr(0x3cd_4910);
const PILOT_FADE: &str = "pandamart_harbour_pilot";
/// The short fade on every jump of his (aboard, ashore, below, the lines
/// below decks): out before the move, back once he stands where he went.
const JUMP_FADE: &str = "pandamart_ship_jump";
const JUMP_FADE_MS: u64 = 500;
/// The moored ship's people (calm_people): how near, and the natives:
/// GET_PED_RELATIONSHIP_GROUP_HASH, SET_RELATIONSHIP_BETWEEN_GROUPS (kind,
/// hash, hash), SET_BLOCKING_OF_NON_TEMPORARY_EVENTS, IS_PED_IN_COMBAT (ped,
/// target), IS_PED_A_PLAYER, IS_ENTITY_A_MISSION_ENTITY, CLEAR_PED_TASKS
/// (as shopguards.rs).
const CALM_NEAR: f32 = 40.0;
const GET_REL_GROUP: Addr = Addr(0x4bc_d6a0);
const REL_BETWEEN: Addr = Addr(0x4bd_b410);
const IN_COMBAT: Addr = Addr(0x3cd_46a0);
const IS_A_PLAYER: Addr = Addr(0x4bc_fb50);
const IS_MISSION: Addr = Addr(0x3c0_d820);
const CLEAR_TASKS: Addr = Addr(0x44b_d630);

fn joaat(text: &str) -> u32 {
    let mut h: u32 = 0;
    for c in text.to_ascii_lowercase().bytes() {
        h = h.wrapping_add(u32::from(c));
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h.wrapping_add(h << 15)
}
/// GET_WATER_HEIGHT (place 2, out pointer): whether there is water under.
const WATER_HEIGHT: Addr = Addr(0x4a8_79a0);
/// GET_INTERIOR_AT_COORDS (place 2), PIN_INTERIOR_IN_MEMORY (id),
/// IS_INTERIOR_READY (id).
const GET_INTERIOR_AT_COORDS: Addr = Addr(0x3e8_5d40);
const PIN_INTERIOR: Addr = Addr(0x3e8_e980);
const IS_INTERIOR_READY: Addr = Addr(0x3e8_bdf0);
/// SET_ENTITY_MAX_SPEED (entity 2, m/s; run 678: alone it did not hold the
/// boat, 27.2 m/s) and SET_VEHICLE_MAX_SPEED (vehicle 2, m/s).
const MAX_SPEED: Addr = Addr(0x3c1_47f0);
const VEHICLE_MAX_SPEED: Addr = Addr(0x4a9_3d30);
/// Its top speed at the helm, m/s (about 23 knots).
const MAX_SPEED_MS: f32 = 12.0;

// At 12 m/s the deck moves over 20 cm per frame below 60 fps. A
// performer can miss the start of a new routine even with the point
// correctly attached. Give Party Boat a steady pace through restarts.
fn sailing_speed(party: bool) -> f32 {
    if party { 7.5 } else { MAX_SPEED_MS }
}

fn f(v: f32) -> u64 {
    u64::from(v.to_bits())
}

fn flat(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

// ---------------------------------------------------------------------------
// Ownership, the row, the purchase (the shop's thread).

struct Own {
    owned: bool,
    /// Where it waits: x, y, heading in degrees.
    at: [f32; 3],
}

static OWN: Mutex<Own> = Mutex::new(Own { owned: false, at: HOME });

/// The ship's row or one of its packs (the shop's routing).
pub(crate) fn is_ours(key: u32) -> bool {
    key == KEY || pack_of(key).is_some() || is_dest(key)
}

/// The ship's own row.
pub(crate) fn is_ship(key: u32) -> bool {
    key == KEY
}

/// The ship's packs (design\CRUISE.md): a button each on its page.
struct Pack {
    key: u32,
    group: &'static str,
    name: &'static str,
    price: crate::shopconfig::K,
    about: &'static str,
}

const PACKS: [Pack; 6] = [
    Pack { key: 0x4352_5401, group: "ship:suite", name: "Owner's terrace", price: crate::shopconfig::K::CRUISE_TERRACE, about: "A private terrace on the sun deck: a king-size bed and a sofa under parasols, two sunbeds, a minibar and a hot tub." },
    // (The game's own exercises run on its pieces since the gym pin answer,
    // shoprooms.rs, runs 834-835; before, they stopped after the walk.)
    Pack { key: 0x4352_5402, group: "ship:gym", name: "Sun deck gym", price: crate::shopconfig::K::CRUISE_GYM, about: "A treadmill, a bench press and kettlebells on the sun deck. Press Y at a piece for the game's own exercise." },
    Pack { key: 0x4352_5403, group: "ship:crew", name: "Crew", price: crate::shopconfig::K::CRUISE_CREW, about: "A bartender on the sun deck, a steward in the cabin corridor, a receptionist on deck 4 and a housekeeper on your terrace." },
    Pack { key: 0x4352_5404, group: "ship:security", name: "Private Security", price: crate::shopconfig::K::CRUISE_SECURITY, about: "Hire a private security detail for the railings, sun deck and lift halls. They sail with you." },
    Pack { key: 0x4352_5405, group: "ship:party", name: "Party Boat", price: crate::shopconfig::K::CRUISE_PARTY, about: "Book a troupe of club dancers to perform around the stage, promenade and sun deck." },
    Pack { key: 0x4352_5406, group: "ship:stash", name: "Cash Stashes", price: crate::shopconfig::K::CRUISE_STASH, about: "Stash or collect cash at several spots aboard. They share your home stash. The piles grow with the balance." },
];

fn pack_of(key: u32) -> Option<usize> {
    PACKS.iter().position(|p| p.key == key)
}

pub(crate) fn is_pack(key: u32) -> bool {
    pack_of(key).is_some()
}

/// Whether pack `group` is on the ship.
pub(crate) fn has(group: &str) -> bool {
    owned() && super::has_fixture(KEY, group)
}

// The older ship configuration has no moving deck mounts for these
// purchases. Do not offer or charge for them on that configuration.
fn available(pack: &Pack) -> bool {
    !matches!(pack.group, "ship:security" | "ship:party" | "ship:stash")
        || (walkway::enabled() && levels::enabled())
}

/// The packs' catalogue rows (buttons on the ship's page).
pub(crate) fn rows() -> Vec<menu::Entry> {
    PACKS.iter().filter(|p| available(p)).map(|p| menu::Entry { key: p.key, name: format!("  Cruise ship: {} {}", lower(p.name), money(i64::from(crate::shopconfig::money(p.price)))) }).collect()
}

/// A pack's page for the phone: the ship's page it is a button of, its name,
/// its text.
pub(crate) fn pack_detail(key: u32) -> Option<(u32, String, String)> {
    let p = &PACKS[pack_of(key)?];
    Some((KEY, p.name.to_owned(), p.about.to_owned()))
}

fn lower(name: &str) -> String {
    let mut c = name.chars();
    c.next().map_or_else(String::new, |f| f.to_lowercase().collect::<String>() + c.as_str())
}

/// The ship's key while he is in one of its table rooms (the sun deck, the
/// suite): its grouped props (the packs) are made then (shoprooms.rs).
pub(crate) fn extras_home() -> Option<u32> {
    let w = WORLD.lock().unwrap_or_else(|e| e.into_inner());
    matches!(w.mode, Mode::Below(r) if ROOM_TABLE.get(r).is_some_and(Option::is_some)).then_some(KEY)
}

/// The cruise ship's suite is his home while he is in it (shophome.rs: its
/// bed sleeps and saves, its minibar and bath).
pub(crate) fn suite_home() -> Option<u32> {
    let w = WORLD.lock().unwrap_or_else(|e| e.into_inner());
    // (Whichever packs he has: the spots are each kept to their own pack's
    // group; run 756 bought the gym alone and its Work out never showed.)
    (w.mode == Mode::Below(SUITE) && (super::has_fixture(KEY, "ship:suite") || super::has_fixture(KEY, "ship:gym"))).then_some(KEY)
}

/// Whether he is on the docked ship's decks now (below decks).
pub(crate) fn below() -> bool {
    matches!(WORLD.try_lock().map(|w| w.mode), Ok(Mode::Below(_)))
}

pub(crate) fn owned() -> bool {
    OWN.lock().unwrap_or_else(|e| e.into_inner()).owned
}

/// Its catalogue row (first in the list, so first among the boats).
pub(crate) fn row() -> menu::Entry {
    menu::Entry { key: KEY, name: NAME.to_owned() }
}

/// Whether he is aboard the cruise ship now (on deck, at the helm or below
/// decks): the bodyguards stay ashore meanwhile (guard engineer, 2026-12-12).
pub(crate) fn aboard() -> bool {
    WORLD.lock().unwrap_or_else(|e| e.into_inner()).mode != Mode::Away
}

/// Its rows' live state (owned: the button to go aboard or ashore, the
/// packs' buttons) and the keys to hide (the packs while it is not owned).
pub(crate) fn live() -> (Vec<(u32, menu::Live)>, Vec<u32>) {
    if !owned() {
        return (Vec::new(), PACKS.iter().map(|p| p.key).chain(DESTS.iter().map(|d| d.key)).collect());
    }
    let aboard = WORLD.lock().unwrap_or_else(|e| e.into_inner()).mode != Mode::Away;
    let (button, line) = if aboard { ("Go ashore", "You are aboard. Going ashore takes you to the Dalton Island jetties.") } else { ("Go aboard", "She waits where you left her. The captain is at the helm; lifts take you below.") };
    // (The price beside Go aboard read $15,000,000 as if going aboard cost
    // it: run 803.)
    let mut lines = vec![line.to_owned()];
    if walkway::enabled() && levels::enabled() && super::has_fixture(KEY, "ship:stash") {
        lines.push("Hold Y near the helm, deck 4 lifts or deck 3 stores to use your shared home stash.".into());
    }
    let mut live = vec![(KEY, menu::Live { tag: Some("Owned".into()), button: Some(button.into()), lines, price: Some("Owned".into()), ..Default::default() })];
    for p in PACKS.iter().filter(|p| available(p)) {
        let l = if super::gym_unavailable(p.group) {
            menu::Live { button: Some(p.name.to_owned()), tag: Some("Unavailable".into()), disabled: true, ..Default::default() }
        } else if super::has_fixture(KEY, p.group) {
            menu::Live { button: Some(p.name.to_owned()), tag: Some("In place".into()), disabled: true, ..Default::default() }
        } else {
            menu::Live { button: Some(larp_i18n::tr_args("Buy {0}", &[&lower(p.name)])), price: Some(money(i64::from(crate::shopconfig::money(p.price)))), ..Default::default() }
        };
        live.push((p.key, l));
    }
    let voyage = WORLD.lock().unwrap_or_else(|e| e.into_inner()).voyage;
    for (i, d) in DESTS.iter().enumerate() {
        let l = match voyage {
            _ if d.key == WAYPOINT_KEY => menu::Live {
                button: Some(if voyage.is_some() { "Set a new course" } else { "Sail to waypoint" }.into()),
                tag: voyage.filter(|v| v.0 == i).map(|_| "Under way".into()),
                ..Default::default()
            },
            Some(v) if v.0 == i => menu::Live { button: Some("Skip to arrival".into()), tag: Some("Under way".into()), ..Default::default() },
            // (The place on the button: run 1091 showed four "Sail here".)
            _ => menu::Live { button: Some(sail_to(d.name)), ..Default::default() },
        };
        live.push((d.key, l));
    }
    (live, Vec::new())
}

/// Lines for the mod's state file.
pub(crate) fn save_lines() -> Vec<String> {
    let o = OWN.lock().unwrap_or_else(|e| e.into_inner());
    if o.owned { vec![format!("c {:.2} {:.2} {:.1}", o.at[0], o.at[1], o.at[2])] } else { Vec::new() }
}

/// Ownership from a save's state lines (not owned without a line).
pub(crate) fn restore(lines: &[String]) {
    let mut o = OWN.lock().unwrap_or_else(|e| e.into_inner());
    o.owned = false;
    o.at = HOME;
    for l in lines {
        let n: Vec<f32> = l.strip_prefix("c ").map(|r| r.split_whitespace().filter_map(|x| x.parse().ok()).collect()).unwrap_or_default();
        if n.len() >= 3 && n.iter().all(|v| v.is_finite()) {
            o.owned = true;
            o.at = [n[0], n[1], n[2]];
        }
    }
    tracing::info!("cruise: restored: owned {}, waits at ({:.1} {:.1}) heading {:.0}", o.owned, o.at[0], o.at[1], o.at[2]);
}

/// A purchase asked and one being paid: the ship (None) or a pack.
struct Buying {
    generation: u64,
    asked: Option<Option<usize>>,
    job: Option<(u64, Option<usize>)>,
}

static BUYING: Mutex<Buying> = Mutex::new(Buying { generation: 0, asked: None, job: None });

/// Its row's button: buy it, or go aboard or ashore; a pack's button.
pub(crate) fn ask(key: u32) {
    if let Some(i) = DESTS.iter().position(|d| d.key == key) {
        let mut w = WORLD.lock().unwrap_or_else(|e| e.into_inner());
        let text = match w.mode {
            _ if !owned() => "Buy the cruise ship first.".to_owned(),
            Mode::Away => "Go aboard first. The captain is on the top deck.".to_owned(),
            Mode::Helm => "Leave the helm first: press Y at the wheel.".to_owned(),
            _ if w.pilot.is_some() => "Wait for the harbour pilot to finish.".to_owned(),
            _ if key == WAYPOINT_KEY => {
                w.sail = Some((i, false));
                "The captain is checking your waypoint.".to_owned()
            }
            _ if w.voyage.is_some_and(|v| v.0 == i) => {
                w.sail = Some((i, true));
                format!("Skipping to the arrival: {}.", DESTS[i].name)
            }
            _ => {
                w.sail = Some((i, false));
                larp_i18n::tr_args("The captain sets course: {0}.", &[DESTS[i].name])
            }
        };
        tracing::info!("cruise: {key:#x} asked: {text}");
        menu::status(text);
        return;
    }
    if let Some(i) = pack_of(key) {
        let p = &PACKS[i];
        let text = if !owned() {
            Some("Buy the cruise ship first.".to_owned())
        } else if super::gym_unavailable(p.group) {
            Some("Gym equipment unavailable this session.".to_owned())
        } else if !available(p) {
            Some("This upgrade requires the walkable cruise ship.".to_owned())
        } else if super::has_fixture(KEY, p.group) {
            Some(format!("The {} is already on your cruise ship.", lower(p.name)))
        } else {
            None
        };
        if let Some(t) = text {
            tracing::info!("cruise: {key:#x} asked: {t}");
            menu::status(t);
            return;
        }
        let mut b = BUYING.lock().unwrap_or_else(|e| e.into_inner());
        if b.asked.is_some() || b.job.is_some() {
            menu::status("Another purchase is in progress. Try again in a moment.");
            return;
        }
        b.generation = crate::modsave::generation();
        b.asked = Some(Some(i));
        menu::status_args("Paying {0} for the {1}.", &[&money(i64::from(crate::shopconfig::money(p.price))), &lower(p.name)]);
        return;
    }
    if key != KEY {
        return;
    }
    if owned() {
        // (Not in the middle of a set at one of the mod's gym pieces.)
        if let Some(why) = super::gym_set_live() {
            menu::status(why.to_owned());
            return;
        }
        let mut w = WORLD.lock().unwrap_or_else(|e| e.into_inner());
        if w.mode == Mode::Away {
            w.go_aboard = true;
            menu::status("Taking you aboard your cruise ship.");
        } else {
            w.ashore = true;
            menu::status("Taking you ashore.");
        }
        tracing::info!("cruise: asked to go {}", if w.go_aboard { "aboard" } else { "ashore" });
        return;
    }
    let mut b = BUYING.lock().unwrap_or_else(|e| e.into_inner());
    if b.asked.is_some() || b.job.is_some() {
        menu::status("Another purchase is in progress. Try again in a moment.");
        return;
    }
    b.generation = crate::modsave::generation();
    b.asked = Some(None);
    menu::status_args("Paying {0} for the cruise ship.", &[&money(i64::from(price()))]);
}

const INVENTORY_ID_FROM_PED: Addr = Addr(0x3e8_a2d0);

/// The purchase's steps, on the hook's script thread.
///
/// # Safety
/// On the hook's script thread, inside a native call.
pub(crate) unsafe fn buy_tick(image: usize, original: usize) {
    let mut b = BUYING.lock().unwrap_or_else(|e| e.into_inner());
    if b.asked.is_none() && b.job.is_none() {
        return;
    }
    // A delayed ticket belongs to the save that ordered the upgrade.
    if !crate::modsave::ready() || b.generation != crate::modsave::generation() {
        b.asked = None;
        b.job = None;
        return;
    }
    // SAFETY: by contract.
    let inventory = unsafe {
        let me = call(original, &[]);
        call(image + INVENTORY_ID_FROM_PED, &[me[0], me[1]])[0] as u32
    };
    if let (Some(what), None) = (b.asked, b.job) {
        b.asked = None;
        let (price, name) = match what {
            Some(i) => (crate::shopconfig::money(PACKS[i].price), lower(PACKS[i].name)),
            None => (price(), "cruise ship".to_owned()),
        };
        // SAFETY: by contract.
        match unsafe { crate::shopmoney::start(image, inventory, Ask::Charge(price), "the cruise ship") } {
            Ok(t) => b.job = Some((t, what)),
            Err(e) => {
                tracing::info!("cruise: the {name} not bought: {e}");
                menu::status_args("The {0} not bought. {1}", &[&name, &e]);
            }
        }
        return;
    }
    let Some((ticket, what)) = b.job else { return };
    let Some(o) = crate::shopmoney::take(ticket) else { return };
    b.job = None;
    let name = what.map_or_else(|| "cruise ship".to_owned(), |i| lower(PACKS[i].name));
    if !o.charged() {
        tracing::warn!("cruise: the {name} not charged: {o:?}");
        menu::status_args("The {0} not bought. {1}.", &[&name, &o.why()]);
        return;
    }
    if let Some(i) = what {
        let p = &PACKS[i];
        super::set_fixture(KEY, p.group, true);
        crate::shophome::ask_save();
        tracing::info!("cruise: {} bought for {} (cash {} -> {})", p.name, money(i64::from(crate::shopconfig::money(p.price))), money(o.before), money(o.after));
        menu::status_args("Bought the {0} for {1}.", &[&lower(p.name), &money(i64::from(crate::shopconfig::money(p.price)))]);
        return;
    }
    {
        let mut own = OWN.lock().unwrap_or_else(|e| e.into_inner());
        own.owned = true;
        own.at = HOME;
    }
    crate::shophome::ask_save();
    tracing::info!("cruise: bought for {} (cash {} -> {})", money(i64::from(price())), money(o.before), money(o.after));
    menu::status_args("The cruise ship is now yours, for {0}. She waits south of Fisher Island. Press Go aboard on this page to go to her.", &[&money(i64::from(price()))]);
}

// ---------------------------------------------------------------------------
// In the world (the rooms' maker thread).

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    Away,
    Deck,
    Helm,
    /// In a room of the docked ship (ROOMS index).
    Below(usize),
}

/// The stops below decks: the game's own cruise ship moored at Port Vice
/// City's north quay (runs 687-689): its name, the words for being there,
/// where its line is (x, y, floor), where he arrives (x, y, floor, heading:
/// 2.5 m before a lift door facing out of it, clear of the game's "Call" a
/// metre before the door, runs 840-849), and what a
/// held Y does at its line. "Go below" on our deck takes him to the first.
/// Between them he uses the game's own lifts (runs 842-849: call, a car,
/// its floor list, the ride) and walks where the game's path-finder walked
/// (840: the sun deck to the pool deck; 848: the forward lift's top to the
/// stairs deck).
struct Room {
    name: &'static str,
    here: &'static str,
    at: [f32; 3],
    arrive: [f32; 4],
    go: Go,
}

/// What a stop's line does: up to our deck, or to another stop.
#[derive(Clone, Copy, PartialEq)]
enum Go {
    Up,
    To(usize),
}

/// Run 689 (design\results\R25): the cabin corridor (0x84b01), the deck 4
/// lift lobby (0x32201), the open sun deck with its bar (0x96b01).
/// The two outer decks after them (run 790's ray map, 791's scout): the pool
/// deck aft of the bar (floor 37.86) and the helipad on the bow's foredeck
/// (15-18 m; its helicopter is the game's).
const ROOMS: [Room; 7] = [
    // The cabin corridor: its line by the forward lifts (the game's lift to
    // the 14th floor, run 847), over 2.5 m from where the game shows its
    // lift call (840: "Y Call" 1 m before each door); arrival before lift
    // door 1 (253.99 -263.59).
    Room { name: "the cabins", here: "in the cabin corridor", at: [250.90, -265.40, 9.53], arrive: [251.71, -264.64, 9.53, 115.0], go: Go::Up },
    // Deck 4's lift lobby (the after lifts): the cabins are not joined to it
    // on this deck, so its line goes there; the sun deck's north side has
    // the line to it.
    Room { name: "deck 4", here: "on deck 4", at: [414.10, -307.95, 9.53], arrive: [415.00, -307.32, 9.53, 90.0], go: Go::To(0) },
    Room { name: "the sun deck", here: "on the sun deck", at: [413.73, -309.10, 39.76], arrive: [413.73, -309.10, 39.76, 0.0], go: Go::Up },
    // The sun deck's after end, on the way to the pool deck (a point of
    // 840's walk): the helipad's line. The pool deck itself is off limits in
    // the game: its guards arrest a trespasser (run 1034).
    Room { name: "the sun deck's after end", here: "on the sun deck", at: [428.60, -305.40, 39.76], arrive: [428.60, -305.40, 39.76, 0.0], go: Go::To(4) },
    // (At the pad's aft edge: at 190 -252 he stood against the helicopter's
    // tail and the camera came to rest on it, launch 13. Its floor 15.76,
    // run 1032.)
    Room { name: "the helipad", here: "on the helipad", at: [199.00, -250.00, 15.76], arrive: [199.00, -250.00, 15.76, 0.0], go: Go::Up },
    // The stairs deck forward on the top deck (walked to from the forward
    // lift's top, run 848): the after decks are not proven joined to it on
    // foot (840, 848 stopped between x 282 and 369), so its line goes to the
    // sun deck.
    Room { name: "the stairs deck", here: "on the stairs deck", at: [291.00, -275.00, 36.76], arrive: [291.00, -275.00, 36.76, 0.0], go: Go::To(2) },
    // On the sun deck by the bar's north end (a point of 840's walk): deck 4's
    // line. Deck 4's own lifts came and opened but offered no floors (1031,
    // 1033), and no lift door opens on the sun deck (849).
    Room { name: "the sun deck's north side", here: "on the sun deck", at: [421.00, -299.60, 39.76], arrive: [421.00, -299.60, 39.76, 0.0], go: Go::To(1) },
];
/// The sun deck's stop stands for the after top deck while he is within
/// this of its line and above AFT_TOP_Z (its table's props stay made while
/// he walks to the pool deck).
const AFT_TOP_NEAR: f32 = 45.0;
const AFT_TOP_Z: f32 = 30.0;
/// The owner's terrace is on the sun deck (design\cruise-ship.txt second
/// pass; room 0x37201 was a bare shaft, run 691): the steward's line takes
/// him there. (An index past the rooms: no room of its own.)
const SUITE: usize = 2;
/// Where the corridor's "Go to your terrace" line is (the steward's post).
const SUITE_DOOR: [f32; 3] = [248.51, -264.53, 9.53];
/// The rooms' table names (shoprooms.txt) made when he goes to that room.
/// (The table's parser turns a name's underscores into spaces.)
const ROOM_TABLE: [Option<&str>; 7] = [None, None, Some("Ship Sun Deck"), None, None, None, None];

/// Where the captain sails her (his page's buttons): a name and waypoints
/// through open water, the last where she stops. Fixed routes are listed
/// below. The waypoint row plans from the ship's live position instead.
struct Dest {
    key: u32,
    name: &'static str,
    route: &'static [[f32; 2]],
}

/// The last three planned on run 752's water map (design\results\R30): the
/// shortest way keeping 100-250 m from any land (A* on the game's water
/// sampled every 50 m, 20 m in the harbour), then straightened.
/// The harbour pilot's leg: from the deep water off the bank east of the
/// city (sailed in 697, 750, 754) to the basin north of the docked cruise
/// ship (planned on run 752's map, 180 m from land), and her heading there.
const PILOT_BANK: [f32; 2] = [2390.0, -1650.0];
const PILOT_BASIN: [f32; 2] = [150.0, -100.0];
const PILOT_BASIN_HEADING: f32 = 90.0;

fn pilot_leg(a: [f32; 2], b: [f32; 2]) -> bool {
    (a == PILOT_BANK && b == PILOT_BASIN) || (a == PILOT_BASIN && b == PILOT_BANK)
}

const WAYPOINT_KEY: u32 = 0x4352_5507;
const MARKED: Addr = Addr(0x44c_0de0);
const MARKER: Addr = Addr(0x44b_e440);
const DESTS: [Dest; 7] = [
    Dest { key: 0x4352_5501, name: "South of Fisher Island", route: &[[1500.0, -2600.0]] },
    Dest { key: 0x4352_5502, name: "The open sea", route: &[[2100.0, -2950.0], [2600.0, -3300.0]] },
    Dest { key: 0x4352_5503, name: "East of Fisher Island", route: &[[2200.0, -2300.0], [2400.0, -1800.0]] },
    // (East of the island's causeway: past it the bay is shallow, runs 753
    // and 754 stopped at -577 -3050 and -716 -2933; 753 sailed this line to
    // -475 -3048 at 12 m/s.)
    Dest { key: 0x4352_5504, name: "Off Dalton Island", route: &[[1500.0, -2600.0], [-250.0, -3050.0], [-400.0, -3050.0]] },
    Dest { key: 0x4352_5505, name: "Off the Keys", route: &[[1500.0, -2600.0], [900.0, -3600.0], [-200.0, -4600.0], [-1400.0, -5500.0], [-2050.0, -5900.0]] },
    // Port Vice City harbour: no deep way in is known (a shallow cove by the
    // south channel, 753; a bank by the east at 2340-2356 -1300..-1530, 750
    // and 754), so she sails to the deep water off the bank and a harbour
    // pilot takes her in: a short fade, and she is put in the basin north of
    // the docked cruise ship (lead, 2026-12-12). Out again the same way.
    Dest { key: 0x4352_5506, name: "Port Vice City harbour", route: &[[1500.0, -2600.0], [2200.0, -2300.0], [2400.0, -1800.0], PILOT_BANK, PILOT_BASIN] },
    // The live marker belongs to a single command, never to the save.
    Dest { key: WAYPOINT_KEY, name: "your waypoint", route: &[] },
];
const WAYPOINT_NEAR: f32 = 40.0;

// Drive the point forward of the promenade datum, 46 m forward of the
// surveyed hull origin. The stern sweeps out as the bow follows the arc.
// Keep the saved berth, charts and every deck-local point in their original
// frame. The 18 m stop circle must still contain the pivot in a tight turn.
pub(super) const PIVOT: f32 = 12.;

// Compare the original drive position without changing live steering.
fn drive_offset() -> f32 {
    static OFFSET: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    *OFFSET.get_or_init(|| {
        if super::switch("LARP_CRUISE_MOTION").as_deref() == Some("1")
            && super::switch("LARP_CRUISE_TEST").is_some_and(|s| s.split('|').any(|v| v == "sail1@w306"))
        {
            match super::switch("LARP_CRUISE_CENTER_TEST").as_deref() {
                Some("1") => {
                    tracing::info!("cruise test: centered drive for aft departure");
                    return 0.;
                }
                // At the aft stairs the player stands 117 m behind center.
                // Probe inside 85 m without changing the normal steering.
                Some("aft36") => {
                    tracing::info!("cruise test: drive 36 m aft for departure");
                    return -36.;
                }
                _ => {}
            }
        }
        PIVOT
    })
}

fn drive_point(b: [f32; 3], h: f32) -> [f32; 3] {
    if port_copy() { deck::world(b, h, [drive_offset(), 0.], b[2]) } else { b }
}

pub(super) fn deck_origin(p: [f32; 3], h: f32) -> [f32; 3] {
    if port_copy() { deck::world(p, h, [-drive_offset(), 0.], p[2]) } else { p }
}

#[derive(Clone, Copy)]
pub(super) struct HelmOrder {
    pub aim: f32,
    pub speed: f32,
    pub radius: f32,
}

/// The captain: his model (the vise ped catalogue's yacht captain), his place
/// on our deck from the plate's middle (right, forward; his height is the
/// deck's, as the player's) and his heading from the bow (forward, at the
/// helm). (Run 692: 3.5 m to starboard he stood on the ship's rail.)
const CAPTAIN_MODEL: &str = "s_m_x_aa_yachtcaptainmid_00";
// Right, forward. The captain stood at 37.68 on the 36.76 m deck.
const CAPTAIN_AT: [f32; 2] = [1.20, 1.00];
const CAPTAIN_ROOT: f32 = 0.92;
fn captain_mount(entity: [u64; 2], deck: f32) -> super::stretch::RoomMount {
    super::stretch::RoomMount {
        entity, model: mm3(CAPTAIN_MODEL),
        loc: [CAPTAIN_AT[1], CAPTAIN_AT[0], deck + CAPTAIN_ROOT], turn: CAPTAIN_TURN,
    }
}
const CAPTAIN_TURN: f32 = 0.0;
const CAPTAIN_NEAR: f32 = 1.8;
/// mm3("System.Threading.Tasks.Task`1<RSGS.Core.Ped>").
const PED_TASK: u64 = 0x50c4_00f3_3d4a_0d55;

pub(crate) fn is_dest(key: u32) -> bool {
    DESTS.iter().any(|d| d.key == key)
}

/// A destination's page for the phone: the ship's page it is a button of, its
/// name, its text.
/// A destination's button: "Sail to the open sea", "Sail south of Fisher
/// Island", "Sail to the Keys".
fn sail_to(name: &str) -> String {
    if let Some(rest) = name.strip_prefix("Off ") {
        return format!("Sail to {rest}");
    }
    if let Some(rest) = name.strip_prefix("The ") {
        return format!("Sail to the {rest}");
    }
    if name.starts_with("South of") || name.starts_with("East of") || name.starts_with("North of") || name.starts_with("West of") {
        let mut c = name.chars();
        return format!("Sail {}{}", c.next().map(|f| f.to_ascii_lowercase()).unwrap_or_default(), c.as_str());
    }
    format!("Sail to {name}")
}

pub(crate) fn dest_detail(key: u32) -> Option<(u32, String, String)> {
    let d = DESTS.iter().find(|d| d.key == key)?;
    if key == WAYPOINT_KEY {
        return Some((KEY, "Sail to waypoint".to_owned(), "Mark a spot on the map. The captain will sail there while you walk around the ship. Near shore he can stop up to 300 m from your mark. To change course, move the waypoint and select this again.".to_owned()));
    }
    let mut about = "The captain sails the ship there at 12 m/s, keeping to open water. Stay on deck or go below. Select it again under way to skip to the arrival.".to_owned();
    if d.key == 0x4352_5504 {
        about.push_str(" She stops east of the island's causeway, about 1 km from the marina.");
    }
    if d.key == 0x4352_5506 {
        about.push_str(" He sails to the deep water off the city's east shore; from there a harbour pilot takes her in, with a short fade, to the basin beside the docked cruise ship. Leaving, the pilot takes her out the same way.");
    }
    Some((KEY, format!("Sail to: {}", d.name), about))
}

/// The destinations' catalogue rows (buttons on the ship's page).
pub(crate) fn dest_rows() -> Vec<menu::Entry> {
    DESTS.iter().map(|d| menu::Entry { key: d.key, name: format!("  Cruise ship: sail to {}", lower(d.name)) }).collect()
}
/// Below, he has left the docked ship beyond this from every lift stop (m).
const LEFT_BELOW: f32 = 150.0;
/// On deck, he has left her beyond this from her middle (m).
const LEFT_DECK: f32 = 120.0;
/// How long he is off her before she is left (ms).
const LEFT_AFTER_MS: u64 = 5000;
/// The lift line reaches this far from a room's spot (flat).
const LIFT_NEAR: f32 = 2.0;
/// Where "Go below" is on our deck: this far ahead of the deck's middle (the
/// line itself reaches from the helm's reach out to BELOW_RING).
const BELOW_AHEAD: f32 = 6.0;
const BELOW_RING: f32 = 8.0;
/// The longest wait for a room to stream in (pinned, the player held near).
const TRAVEL_WAIT: u64 = 25_000;

struct World {
    /// The ship and the plate, asked of the rooms' maker at these places.
    asked: Option<([f32; 3], [f32; 3])>,
    ship: [u64; 2],
    plate: [u64; 2],
    /// The hidden boat: its task (address, holder, since) and entity.
    task: Option<(usize, [u64; 4], u64)>,
    boat: [u64; 2],
    rigged: bool,
    walk: Option<deck::Watch>,
    levels: Option<levels::Levels>,
    crew: crew::Crew,
    cash: cash::Cash,
    /// After a failed crossing the next attempt uses the original rig.
    walk_failed: bool,
    mode: Mode,
    /// When he took the helm (the game's Y leaving it counts after 2 s).
    helm_since: u64,
    /// The next speed line while he is at the helm.
    helm_log: u64,
    go_aboard: bool,
    ashore: bool,
    /// The deck's helm line was held.
    take_helm: bool,
    notice: Option<(String, u64)>,
    /// A line's action held (2 go below, 10 + k a lift to room k, 10 +
    /// ROOMS.len() up to the deck).
    act: Option<u8>,
    /// The captain sails her: the destination, the next waypoint, since when,
    /// when she last moved well (for a ship that will not go on).
    voyage: Option<(usize, usize, u64, u64)>,
    /// The voyage's waypoints (plan()).
    plan: Vec<[f32; 2]>,
    /// Where she last made 10 m good, and when.
    progress: Option<([f32; 2], u64)>,
    /// The harbour pilot under way: stage (0 fading out, 1 put, fading in),
    /// since when, where to, in (true) or out.
    pilot: Option<(u8, u64, [f32; 2], bool)>,
    /// The captain's look ahead: when next, and a turn off the course held
    /// until then (degrees, until).
    look_next: u64,
    detour: Option<(f32, u64)>,
    // Last engine order and time, independent of the navigation fix.
    throttle: Option<(f32, u64)>,
    /// Test step at:x:y: the ship put there (he is carried with her).
    put_at: Option<[f32; 2]>,
    /// Test step water: every route's legs checked for water.
    water_check: bool,
    /// Test step watermap:x0:y0:x1:y1:step: a map of the game's water.
    water_map: Option<[f32; 5]>,
    /// Test step deckmap:x0:y0:x1:y1:step: the tops met by rays from above.
    deck_map: Option<[f32; 5]>,
    /// A voyage asked (a destination's button), or a skip to its end.
    sail: Option<(usize, bool)>,
    /// The captain: his task (address, holder, since), entity, attached.
    captain: (Option<(usize, [u64; 4], u64)>, [u64; 2], bool),
    /// When the captain's attachment is checked next.
    captain_check: u64,
    /// The boat's place and heading when the captain was last carried.
    captain_last: Option<[f32; 3]>,
    /// When the captain's place is logged next.
    captain_log: u64,
    /// A move below decks under way: the room, since when, the mode to go
    /// back to if it fails, the interior pinned.
    travel: Option<(usize, u64, Mode, u32)>,
    /// Since when he has been off the ship while the mode says he is on it
    /// (on deck or below), if he is.
    off_since: Option<u64>,
    /// The jump's fade: 0 going out (since), 1 out and the jump made (since).
    fade: Option<(u8, u64)>,
    /// When the moored ship's people are looked at next, and those calmed.
    calm_next: u64,
    calmed: Vec<[u64; 2]>,
}

static WORLD: Mutex<World> = Mutex::new(World {
    asked: None,
    ship: [0; 2],
    plate: [0; 2],
    task: None,
    boat: [0; 2],
    rigged: false,
    walk: None,
    levels: None,
    crew: crew::Crew::new(),
    cash: cash::Cash::new(),
    walk_failed: false,
    mode: Mode::Away,
    helm_since: 0,
    helm_log: 0,
    go_aboard: false,
    ashore: false,
    take_helm: false,
    notice: None,
    act: None,
    voyage: None,
    plan: Vec::new(),
    progress: None,
    pilot: None,
    look_next: 0,
    detour: None,
    throttle: None,
    put_at: None,
    water_check: false,
    water_map: None,
    deck_map: None,
    sail: None,
    captain: (None, [0; 2], false),
    captain_check: 0,
    captain_log: 0,
    captain_last: None,
    travel: None,
    off_since: None,
    fade: None,
    calm_next: 0,
    calmed: Vec::new(),
});

pub(super) fn is_mod_actor(ped: [u64; 2]) -> bool {
    super::staff::protected_by(&WORLD, |w| w.captain.1 == ped || w.crew.contains(ped))
}

/// The line to show (the yacht code's prompt source shows it): a notice, the
/// helm and below lines on deck, a room's lift line. The last field is the
/// action a held Y does (0 none). Read on the maker thread by shopyacht.rs.
pub(super) fn line(pos: [f32; 3]) -> Option<(f32, String, u8)> {
    let w = WORLD.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((t, until)) = w.notice.as_ref() {
        if crate::shop::now_ms() < *until {
            return Some((0.0, t.clone(), 0));
        }
    }
    // The phone uses Y to launch PandaMart. Hiding a stash prompt must
    // not reveal the old Go below action underneath the open phone.
    if w.travel.is_some() || menu::screen() != menu::Screen::Away || menu::phone() {
        return None;
    }
    match w.mode {
        Mode::Deck if w.rigged => {
            let mid = (*HELM.lock().unwrap_or_else(|e| e.into_inner()))?;
            if let Some(l) = w.levels.as_ref().filter(|l| l.at.on_lift_deck()) {
                return l.prompt(pos, mid);
            }
            if (mid[2] - pos[2]).abs() > 4.0 {
                return None;
            }
            // The helm at the deck's middle; the captain beside it; "Go below"
            // anywhere a few steps from the middle (run 691: he walks the
            // stopped deck, but which way the stick takes him follows the
            // camera, so a spot ahead was missed).
            let dh = flat(mid, pos);
            if dh < HELM_NEAR && w.voyage.is_none() {
                return Some((dh, "Hold Y   Take the helm".to_owned(), 1));
            }
            if let Some(c) = *CAPTAIN.lock().unwrap_or_else(|e| e.into_inner()) {
                let dc = flat(c, pos);
                // The captain stands near the lift. Keep his prompt right beside him.
                if dc < if w.levels.is_some() { 1.0 } else { CAPTAIN_NEAR } {
                    return Some((dc, "Hold Y   Go ashore".to_owned(), 3));
                }
            }
            if let Some(prompt) = w.levels.as_ref().and_then(|l| l.prompt(pos, mid)) {
                return Some(prompt);
            }
            if dh < BELOW_RING && !crate::shopstash::at_ship_stash(pos) {
                return Some((dh, "Hold Y   Go below".to_owned(), 2));
            }
            None
        }
        Mode::Below(_) => {
            if super::has_fixture(KEY, "ship:suite") {
                let d = flat(SUITE_DOOR, pos);
                if d < LIFT_NEAR && (SUITE_DOOR[2] + 1.0 - pos[2]).abs() < 3.0 {
                    return Some((d, "Hold Y   Go to your terrace".to_owned(), 10 + SUITE as u8));
                }
            }
            let (k, room, d) = ROOMS
                .iter()
                .enumerate()
                .filter(|(_, r)| (r.at[2] + 1.0 - pos[2]).abs() <= 3.0)
                .map(|(k, r)| (k, r, flat(r.at, pos)))
                .filter(|x| x.2 < LIFT_NEAR)
                .min_by(|a, b| a.2.total_cmp(&b.2))?;
            let _ = k;
            Some(match room.go {
                Go::Up => (d, "Hold Y   Up to your ship's deck".to_owned(), 10 + ROOMS.len() as u8),
                Go::To(to) => (d, format!("Hold Y   {}", go_words(to)), 10 + to as u8),
            })
        }
        _ => None,
    }
}

/// A stop's line, by where it goes.
fn go_words(to: usize) -> String {
    match to {
        0 => "Lift to the cabins".to_owned(),
        k => format!("Go to {}", ROOMS.get(k).map_or("the deck", |r| r.name)),
    }
}

/// The stop he is at by place: the after top deck counts as the sun deck,
/// else the nearest stop (by distance in all three axes).
fn stop_at(pos: [f32; 3]) -> usize {
    let sun = ROOMS[SUITE].at;
    if flat(sun, pos) < AFT_TOP_NEAR && pos[2] > AFT_TOP_Z {
        return SUITE;
    }
    ROOMS
        .iter()
        .enumerate()
        .map(|(k, r)| (k, dist3(r.at, pos)))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map_or(0, |x| x.0)
}

fn dist3(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// A line's action was held (shopyacht.rs's prompt).
pub(super) fn pressed(act: u8) {
    if act != 0 && super::gym_set_live().is_some() {
        return;
    }
    let mut w = WORLD.lock().unwrap_or_else(|e| e.into_inner());
    if act == 1 {
        w.take_helm = true;
    } else if act != 0 {
        w.act = Some(act);
    }
}

/// The helm line was held (tests).
pub(super) fn helm_pressed() {
    pressed(1);
}

/// Where "Go below" is on our deck, kept by the tick.
static BELOW: Mutex<Option<[f32; 3]>> = Mutex::new(None);
/// Where the captain stands now, kept by the tick.
static CAPTAIN: Mutex<Option<[f32; 3]>> = Mutex::new(None);

/// The deck's middle (where he stands to take the helm), kept by the tick.
static HELM: Mutex<Option<[f32; 3]>> = Mutex::new(None);

/// On the rooms' maker thread, every tick.
///
/// # Safety
/// As `call`, on the maker thread.
pub(super) unsafe fn tick(image: usize, me: [u64; 2], s: &mut Rooms, now: u64) {
    // Run the view cleanup even on an interrupted voyage or an early return.
    unsafe {
        crew::retire_finished(image, now);
        ship_tick(image, me, s, now);
    }
    if car::enabled() || s.lift_cam.is_some() {
        let (lift, take) = {
            let w = WORLD.lock().unwrap_or_else(|e| e.into_inner());
            if crate::modsave::ready() && s.maker.is_some() && w.mode == Mode::Deck
                && !w.walk_failed && w.travel.is_none() && w.pilot.is_none() {
                if w.walk.as_ref().is_some_and(|p| p.ride.moving()) {
                    (w.levels.as_ref().and_then(|l| l.car_handle()), None)
                } else {
                    (None, film::request(&w))
                }
            } else { (None, None) }
        };
        unsafe {
            let take = take.filter(|(_, lens, _)| !matches!(lens, film::Lens::Passenger(_))
                || (image + IS_PED_ON_FOOT != 0 && image + deck::DEAD_OR_DYING != 0
                    && call(image + IS_PED_ON_FOOT, &me)[0] & 255 != 0
                    && call(image + deck::DEAD_OR_DYING, &[me[0], me[1], 1])[0] & 255 == 0));
            film::update(image, s, take, now);
            car::ride_view(image, s, lift);
        }
    }
}

unsafe fn ship_tick(image: usize, me: [u64; 2], s: &mut Rooms, now: u64) {
    if !crate::modsave::ready() {
        return;
    }
    let Some(maker) = s.maker else { return };
    let (owned, at) = {
        let o = OWN.lock().unwrap_or_else(|e| e.into_inner());
        (o.owned, o.at)
    };
    let mut w = WORLD.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: by contract, throughout.
    unsafe {
        let pos = unplace(&call(image + GET_COORDS, &[me[0], me[1], 1]));
        // A jump asked waits for the screen to go out; once it is out the
        // jump is made, and the fade comes back when he stands there.
        let gate = jump_fade(image, &mut w, now);
        let want = owned && (w.go_aboard || w.mode != Mode::Away || flat(pos, [at[0], at[1], 0.0]) < NEAR);
        if !want {
            if w.asked.is_some() || w.task.is_some() || w.boat != [0; 2] {
                let_go(image, s, &mut w, now);
            }
            w.go_aboard = false;
            w.ashore = false;
            w.act = None;
            crate::shoprooms::bribes::ship_hold(false);
            if w.fade.take().is_some() {
                call(image + FADE_REVOKE, &[u64::from(joaat(JUMP_FADE)), JUMP_FADE_MS, 0]);
            }
            return;
        }
        // The parts: the ship and the plate as the rooms' props (their
        // guard), then the boat (this guard), one at a time.
        if w.asked.is_none() {
            // Load a new object while the dock is streamed, before boarding.
            // Never take a handle from the static harbour or a nearby ship.
            let (ship_at, heading) = if port_copy() {
                if call(image + super::IS_MODEL_IN_CDIMAGE, &[PORT_HULL])[0] & 255 == 0 {
                    if w.go_aboard {
                        tracing::warn!("port voyage: exterior unavailable at {pos:.2?}");
                        menu::status("The ship is unavailable. Try boarding from the cruise terminal.".to_owned());
                    }
                    w.go_aboard = false;
                    return;
                }
                tracing::info!("port voyage: staging exterior {PORT_HULL:#x} with player at {pos:.2?}");
                ([390.0, -262.0, 95.0], 114.0)
            } else {
                ([at[0], at[1], 0.0], (at[2] + 90.0).rem_euclid(360.0))
            };
            let plate_at = [at[0], at[1], plate_z()];
            s.props.push(super::Prop::new(ship_key(), ship_at, heading, true, None, u64::MAX, now));
            s.props.push(super::Prop::new(mm3(PLATE), plate_at, at[2], true, None, u64::MAX, now));
            if levels::enabled() {
                w.levels = levels::Levels::ask(image, s, now);
            }
            w.asked = Some((ship_at, plate_at));
            tracing::info!("cruise: the ship and its deck asked at ({:.1} {:.1})", at[0], at[1]);
        }
        if let Some((ship_at, plate_at)) = w.asked {
            if w.ship == [0; 2] {
                if let Some(p) = s.props.iter().find(|p| p.model == ship_key() && p.at == ship_at && p.until == u64::MAX && p.room.is_none() && p.extra.is_none() && p.entity != [0; 2]) {
                    w.ship = p.entity;
                }
            }
            if w.plate == [0; 2] {
                if let Some(p) = s.props.iter().find(|p| p.model == mm3(PLATE) && p.at == plate_at && p.room.is_none() && p.entity != [0; 2]) {
                    w.plate = p.entity;
                }
            }
        }
        if w.boat == [0; 2] {
            match w.task {
                None => {
                    if !super::spawn_allowed(image) {
                        return;
                    }
                    let Some(token) = token_of(maker.native, VEHICLE_TASK) else { return };
                    let q = place(drive_point([at[0], at[1], 0.5], at[2].to_radians()));
                    let cells = [mm3(BOAT), 0, 0, 0xffff_ffff_0000_0000, q[0], q[1], f(at[2].to_radians()), 0x1_0100, 0, 1, 0xbf80_0000_0000_0000, 0, 0, u64::from(token)];
                    let mut holder = [0u64; 4];
                    let task = with_program(image, maker.native, || {
                        let t = call(image + CREATE_VEHICLE, &cells)[0] as usize;
                        if t != 0 {
                            let pin: extern "win64" fn(*mut u64, u64) = std::mem::transmute(image + TASK_PIN);
                            pin(holder.as_mut_ptr(), t as u64);
                        }
                        t
                    })
                    .unwrap_or(0);
                    if task != 0 && holder[0] as u32 != 0 {
                        w.task = Some((task, holder, now));
                        tracing::info!("cruise: the helm's boat asked");
                    }
                }
                Some((task, holder, since)) => {
                    let Some(b) = read(task, 0x40) else { return };
                    let status = b.get(0x12).copied().unwrap_or(0);
                    if status == 5 || status == 6 || status == 7 || now > since + 30_000 {
                        let e = [u64_at(&b, 0x28), u64_at(&b, 0x30)];
                        let unpin: extern "win64" fn(*mut u64) = std::mem::transmute(image + TASK_UNPIN);
                        let mut h = holder;
                        unpin(h.as_mut_ptr());
                        w.task = None;
                        if e[0] != 0 && call(image + DOES_EXIST, &[e[0], e[1]])[0] & 0xff != 0 {
                            w.boat = e;
                            tracing::info!("cruise: the helm's boat made after {} ms; script entity table {:?}", now - since, super::script_pool(image));
                        } else {
                            tracing::warn!("cruise: the helm's boat not made (status {status}); asked again");
                        }
                    }
                }
            }
        }
        if w.ship == [0; 2] || w.plate == [0; 2] || w.boat == [0; 2] {
            return;
        }
        let (boat, ship, plate) = (w.boat, w.ship, w.plate);
        if [boat, ship, plate].iter().any(|e| call(image + DOES_EXIST, &[e[0], e[1]])[0] & 0xff == 0) {
            tracing::warn!("cruise: a part is gone; made again");
            let_go(image, s, &mut w, now);
            return;
        }
        if !w.rigged {
            if port_copy() {
                let model = call(image + super::GET_ENTITY_MODEL, &ship)[0];
                let floor = call(image + super::GET_ENTITY_MODEL, &plate)[0];
                if model != PORT_HULL || floor != mm3(PLATE) {
                    tracing::warn!("port voyage: wrong models {model:#x} and {floor:#x}");
                    let_go(image, s, &mut w, now);
                    w.go_aboard = false;
                    return;
                }
                tracing::info!("port voyage: verified hull {model:#x} {ship:x?} floor {floor:#x} {plate:x?}");
            }
            call(image + FREEZE, &[ship[0], ship[1], 1]);
            call(image + FREEZE, &[plate[0], plate[1], 1]);
            call(image + SET_VISIBLE, &[plate[0], plate[1], 0]);
            call(image + SET_VISIBLE, &[boat[0], boat[1], 0]);
            call(image + SET_BOAT_ANCHOR, &[boat[0], boat[1], 1]);
            // Held still while stopped: at anchor the boat still bobs and
            // swings, and the deck under him with it (play launch 9: he did not
            // walk the stopped deck).
            call(image + FREEZE, &[boat[0], boat[1], 1]);
            let (turn, z, offset) = if port_copy() {
                (PORT_TURN, PORT_ORIGIN_Z, PORT_OFFSET)
            } else {
                (90.0, 0.0, [0.0; 2])
            };
            super::stretch::rig_set(boat, ship, turn, z, offset, (plate, plate_z(), me));
            w.rigged = true;
            tracing::info!("cruise: ready at ({:.1} {:.1})", at[0], at[1]);
        }
        let b = unplace(&call(image + GET_COORDS, &[boat[0], boat[1], 1]));
        let h = f32::from_bits(call(image + GET_HEADING, &[boat[0], boat[1]])[0] as u32);
        let b = deck_origin(b, h);
        let aboard = matches!(w.mode, Mode::Deck | Mode::Helm);
        if let Some(l) = w.levels.as_mut() {
            l.heading = h;
            match l.mount(image, s, boat, ship, aboard.then(|| deck::local(pos, b, h)[0]), now) {
                Ok(false) => return,
                Ok(true) => {}
                Err(()) => {
                    deck::release(&mut w);
                    w.crew.clear(image);
                    w.cash.clear(s, now);
                    if let Some(old) = w.levels.take() {
                        if old.at.on_lift_deck() {
                            hold(image, boat);
                            w.voyage = None;
                            w.progress = None;
                            w.sail = None;
                            w.act = None;
                            if w.pilot.take().is_some() {
                                call(image + FADE_REVOKE, &[u64::from(joaat(PILOT_FADE)), 0, 0]);
                            }
                            remember(b, h);
                            // Hold the surviving floor through the fade. If the
                            // promenade is unsafe, use the regular jetty exit.
                            if !w.ashore && !old.recover(image, me, b, h, plate) {
                                w.ashore = true;
                                tracing::warn!("ship levels: unsafe promenade, returning to shore");
                            }
                            if w.ashore && !gate {
                                w.levels = Some(old);
                                return;
                            }
                        }
                        tracing::warn!("ship levels: could not keep all decks, promenade only");
                        super::stretch::rig_rooms(boat, Vec::new());
                        old.expire(s, now);
                    }
                }
            }
        }
        // SET_COORDS adds the standing root offset. A survey clearance
        // added here as well leaves the rider floating when carry starts.
        let deck = if w.levels.as_ref().is_some_and(|l| l.support().is_some()) {
            PROMENADE_Z
        } else {
            deck_z(image, b)
        };
        let (visible, yaw) = super::stretch::displayed(boat).unwrap_or((b, h));
        *HELM.lock().unwrap_or_else(|e| e.into_inner()) = Some([visible[0], visible[1], deck]);
        *BELOW.lock().unwrap_or_else(|e| e.into_inner()) = Some([visible[0] - yaw.sin() * BELOW_AHEAD, visible[1] + yaw.cos() * BELOW_AHEAD, deck]);
        captain(image, maker, &mut w, plate, visible, yaw, deck, now);
        // Keep carrying on the current floor until the lift checks pass.
        // Releasing on button press can strand a passenger far from the helm.
        let jump = w.put_at.is_some() || w.sail.is_some_and(|(_, skip)| skip);
        let leaving = w.mode != Mode::Deck || w.travel.is_some() || (gate && (w.ashore || w.act.is_some()));
        let lifting = w.mode == Mode::Deck && w.act == Some(levels::LIFT) && !w.ashore;
        // A mapped walk uses a fixed local target across a course skip.
        // Preserve it until the jump has carried the passenger and support.
        let keep_walk = jump && w.walk.is_some() && w.levels.as_ref()
            .is_some_and(|l| l.support().is_some() && (walkway::joined(l.at) || deck::routes::active(&w)));
        if (jump && !keep_walk) || (leaving && !lifting && !keep_walk) {
            deck::release(&mut w);
        }
        let party_installed = super::has_fixture(KEY, "ship:party");
        let cruise_speed = sailing_speed(party_installed);
        voyage(image, me, &mut w, boat, b, h, now, cruise_speed);
        let on_lift_deck = w.levels.as_ref().is_some_and(|l| l.at.on_lift_deck());
        let walking_route = walkway::enabled() && w.mode == Mode::Deck
            && w.levels.as_ref().is_some_and(|l| l.support().is_some());
        if (w.pilot.is_some() && !deck::routes::active(&w)) || (w.voyage.is_none() && !on_lift_deck && !walking_route) {
            deck::release(&mut w);
        } else if !jump && !leaving {
            deck::walk(image, &mut w, me, b, h, pos, now);
        }
        // A crew post and a stash display use the same deck coordinates
        // as the fixtures. Never register a stash on the other side of
        // an elevator, or leave an active prompt back on the pier.
        let ready = aboard && !jump && !w.ashore && w.travel.is_none() && w.pilot.is_none()
            && !w.walk_failed && w.levels.as_ref().is_some_and(|l| l.support().is_some())
            && !w.walk.as_ref().is_some_and(|walk| walk.ride.moving());
        let security = ready && super::has_fixture(KEY, "ship:security");
        let party = ready && party_installed;
        let stash = ready && w.mode == Mode::Deck && super::has_fixture(KEY, "ship:stash");
        let [fwd, right, _] = deck::local(pos, visible, yaw);
        // At the wheel the player's physical seat is down at the water.
        // Keep the deck roster around the visible helm for the whole ride.
        let feet = if w.mode == Mode::Helm { [0., 0., deck] } else { [fwd, right, pos[2] - 1.02] };
        if security || party {
            let sailing = w.voyage.is_some() || w.mode == Mode::Helm || w.take_helm;
            w.crew.tick(image, maker, boat, plate, visible, yaw, feet, security, party, sailing, now);
        } else {
            w.crew.clear(image);
        }
        if stash {
            w.cash.tick(image, s, boat, visible, yaw, feet, now);
        } else {
            w.cash.clear(s, now);
        }
        // He left her some other way than Go ashore: below, he is more than
        // LEFT_BELOW from every lift stop of the docked ship (the helipad's
        // helicopter flown off, a walk into the port); on deck, he is in the
        // water or more than LEFT_DECK from her. After 5 s she is left as
        // after Go ashore, so the page offers Go aboard again and her parts
        // are let go once he is far. (The lead's question, 2026-12-12: does
        // Go below end cleanly when he flies off in the helicopter.)
        if w.travel.is_none() && !w.go_aboard {
            let off = match w.mode {
                Mode::Below(_) => ROOMS.iter().all(|r| flat(r.at, pos) > LEFT_BELOW),
                Mode::Deck => flat(deck::passenger(&w, b, h), pos) > LEFT_DECK || call(image + IN_WATER, &[me[0], me[1]])[0] & 0xff != 0,
                _ => false,
            };
            if !off {
                w.off_since = None;
            } else if now >= *w.off_since.get_or_insert(now) + LEFT_AFTER_MS {
                tracing::info!("cruise: the player left the ship ({:?}) at ({:.1} {:.1} {:.1}); the ship waits at ({:.1} {:.1})", w.mode, pos[0], pos[1], pos[2], b[0], b[1]);
                if w.mode == Mode::Deck {
                    remember(b, h);
                }
                if let Some(l) = &mut w.levels { l.at = levels::Stop::Top; }
                w.mode = Mode::Away;
                w.off_since = None;
                w.notice = Some(("You left your cruise ship. She waits where you left her.".to_owned(), now + 7000));
                return;
            }
        }
        // He owns her: a star that began on the moored ship's decks is
        // cleared (shopbribes.rs), and its people leave him alone.
        crate::shoprooms::bribes::ship_hold(matches!(w.mode, Mode::Below(_)));
        if matches!(w.mode, Mode::Below(_)) && now >= w.calm_next {
            w.calm_next = now + 1000;
            calm_people(image, me, pos, &mut w);
        }
        // Below decks the game's lifts and his walks take him between the
        // stops: the stop he is at follows his place (the sun deck's props
        // and the suite's bed go with it).
        if w.travel.is_none() {
            if let Mode::Below(r) = w.mode {
                let now_at = stop_at(pos);
                if now_at != r {
                    tracing::info!("cruise: below decks: now at {} (was {}) at ({:.1} {:.1} {:.1})", ROOMS[now_at].name, ROOMS[r].name, pos[0], pos[1], pos[2]);
                    w.mode = Mode::Below(now_at);
                }
            }
        }
        if w.go_aboard && gate {
            w.go_aboard = false;
            if w.mode == Mode::Away {
                // (Out of any vehicle first: a ped put while seated takes
                // the vehicle along or stays in it.)
                if call(image + IS_PED_ON_FOOT, &[me[0], me[1]])[0] & 0xff == 0 {
                    call(image + CLEAR_NOW, &[me[0], me[1], 0, 0]);
                }
                put(image, me, [b[0], b[1], deck], h.to_degrees());
                w.mode = Mode::Deck;
                w.notice = Some(("You are on the top deck of your cruise ship. Hold Y here to take the helm.".to_owned(), now + 7000));
                tracing::info!("cruise: the player put on the top deck at ({:.1} {:.1} {deck:.2})", b[0], b[1]);
            }
        }
        if w.ashore && gate {
            w.ashore = false;
            if w.mode == Mode::Helm {
                leave_helm(image, me, s, &mut w);
            }
            if w.voyage.take().is_some() {
                hold(image, boat);
            }
            if w.pilot.take().is_some() {
                call(image + FADE_REVOKE, &[u64::from(joaat(PILOT_FADE)), 0, 0]);
            }
            remember(b, h);
            call(image + CLEAR_NOW, &[me[0], me[1], 0, 0]);
            let z = super::ray(image, [ASHORE[0], ASHORE[1], ASHORE[2] + 6.0], [ASHORE[0], ASHORE[1], -2.0], 1).map_or(ASHORE[2], |(_, e)| e[2] + 1.0);
            put(image, me, [ASHORE[0], ASHORE[1], z], ASHORE[3]);
            if let Some(l) = &mut w.levels { l.at = levels::Stop::Top; }
            w.mode = Mode::Away;
            w.notice = Some(("You are on the Dalton Island jetties. Your cruise ship waits where you left her.".to_owned(), now + 7000));
            if let Some(check) = &mut s.handoff {
                check.mark(super::studio::AfterRun::Ship);
            }
            tracing::info!("cruise: the player put ashore; the ship waits at ({:.1} {:.1})", b[0], b[1]);
            return;
        }
        // A held line's action: below decks, a lift, up to the deck.
        if let Some(act) = w.act.take_if(|_| gate) {
            match act {
                levels::LIFT if w.mode == Mode::Deck => {
                    if let Some(l) = &mut w.levels {
                        let (origin, heading, _, _) = deck::hull_pose(image, ship);
                        if deck::helm_error(b, h, origin, heading) < 15. && l.ride(image, me, origin, heading, plate) {
                            let at = l.at;
                            w.notice = Some((format!("You are on the {}.", at.title()), now + 2400));
                            w.walk_failed = false;
                            deck::release(&mut w);
                            if at.on_lift_deck() || w.voyage.is_some() {
                                let arrived = unplace(&call(image + GET_COORDS, &[me[0], me[1], 1]));
                                deck::walk(image, &mut w, me, b, h, arrived, now);
                            }
                        } else {
                            w.notice = Some(("Landing unavailable. You are still on this deck.".to_owned(), now + 3000));
                        }
                    }
                }
                3 if w.mode == Mode::Deck => w.ashore = true,
                2 if w.mode == Mode::Deck => {
                    if let Some(l) = &mut w.levels { l.at = levels::Stop::Top; }
                    remember(b, h);
                    w.travel = Some((0, now, Mode::Deck, 0));
                }
                k if k >= 10 && matches!(w.mode, Mode::Below(_)) => {
                    let to = usize::from(k - 10);
                    if to < ROOMS.len() {
                        w.travel = Some((to, now, w.mode, 0));
                    } else {
                        // Up to our deck: where the ship is now.
                        if let Some((_, _, _, pin)) = w.travel.take() {
                            let _ = pin;
                        }
                        put(image, me, [b[0], b[1], deck], h.to_degrees());
                        w.mode = Mode::Deck;
                        w.notice = Some(("You are on the top deck of your cruise ship.".to_owned(), now + 5000));
                        tracing::info!("cruise: the lift up: the player put on the top deck at ({:.1} {:.1} {deck:.2})", b[0], b[1]);
                    }
                }
                _ => {}
            }
        }
        if let Some((to, since, back, pinned)) = w.travel {
            let room = &ROOMS[to];
            if now < since + 300 {
                if let Some(name) = ROOM_TABLE[to] {
                    if pinned == 0 {
                        super::prepare_room(name);
                    }
                }
            }
            let q = place(room.at);
            let id = call(image + GET_INTERIOR_AT_COORDS, &[q[0], q[1]])[0] as u32;
            if id != 0 && id != pinned {
                if crate::shopentry::native_streaming() {
                    call(image + REQUEST_COLLISION, &[q[0], q[1]]);
                } else {
                    call(image + PIN_INTERIOR, &[u64::from(id)]);
                }
                w.travel = Some((to, since, back, id));
            }
            let a = room.arrive;
            if now < since + 300 {
                // There at once, held still, so the room streams in.
                put(image, me, [a[0], a[1], a[2] + 1.5], a[3]);
                call(image + FREEZE, &[me[0], me[1], 1]);
            }
            // (An outer deck has no interior: ready once he has been held
            // there 1.5 s and a floor is under the spot.)
            let ready = if id != 0 { call(image + IS_INTERIOR_READY, &[u64::from(id)])[0] & 0xff != 0 } else { now >= since + 1500 };
            // (Only the stop's own floor: run 1032's terrace line found the
            // after lifts' 14th floor 3 m below the sun deck before the sun
            // deck's floor had come in, and put him there.)
            let floor = super::ray(image, [a[0], a[1], a[2] + 1.5], [a[0], a[1], a[2] - 3.0], 0xffff_ffff).map(|(_, e)| e[2]).filter(|z| (z - a[2]).abs() < 0.8);
            if ready && floor.is_some() {
                let z = floor.unwrap_or(a[2]) + 1.0;
                put(image, me, [a[0], a[1], z], a[3]);
                call(image + FREEZE, &[me[0], me[1], 0]);
                w.travel = None;
                // (The stop for his place: the sun deck's north side is the
                // sun deck, so its props are not let go for a moment.)
                w.mode = Mode::Below(stop_at([a[0], a[1], z]));
                let here = larp_i18n::tr_args("You are {0}.", &[&larp_i18n::tr(room.here)]);
                let more = if to == 0 { larp_i18n::tr("Its lifts go up to the top deck.") } else { String::new() };
                w.notice = Some((if more.is_empty() { here } else { format!("{here} {more}") }, now + 6000));
                tracing::info!("cruise: below decks: the player in {} (interior {id:#x}) after {} ms, floor {z:.2}", room.name, now - since);
            } else if now >= since + TRAVEL_WAIT {
                call(image + FREEZE, &[me[0], me[1], 0]);
                w.travel = None;
                match back {
                    Mode::Below(r) => {
                        let at = ROOMS[r].at;
                        put(image, me, [at[0], at[1], at[2] + 1.0], 0.0);
                        w.mode = back;
                    }
                    _ => {
                        put(image, me, [b[0], b[1], deck], h.to_degrees());
                        w.mode = Mode::Deck;
                    }
                }
                w.notice = Some(("The lift did not come. Try again.".to_owned(), now + 5000));
                tracing::warn!("cruise: {} not ready in {} s (interior {id:#x}, ready {ready}, floor {floor:?})", room.name, TRAVEL_WAIT / 1000);
            }
            return;
        }
        match w.mode {
            Mode::Deck => {
                if std::mem::take(&mut w.take_helm) && w.voyage.is_none() {
                    deck::release(&mut w);
                    call(image + INTO_VEHICLE, &[me[0], me[1], boat[0], boat[1], u64::from(u32::MAX)]);
                    call(image + FREEZE, &[boat[0], boat[1], 0]);
                    call(image + SET_BOAT_ANCHOR, &[boat[0], boat[1], 0]);
                    call(image + ENGINE_ON, &[boat[0], boat[1], 1, 1, 0]);
                    // A ship's pace, and a smaller wake (run 673: 35.8 m/s
                    // made a foam field several ship-widths wide).
                    call(image + MAX_SPEED, &[boat[0], boat[1], f(cruise_speed)]);
                    call(image + VEHICLE_MAX_SPEED, &[boat[0], boat[1], f(cruise_speed)]);
                    call(image + SET_VISIBLE, &[me[0], me[1], 0]);
                    let ok = super::cam_point(image, s, [b[0], b[1] - 260.0, b[2] + 70.0], b, 55.0);
                    if ok && s.cam != 0 {
                        // The level plate already follows the rendered hull on
                        // each frame. Relative offsets follow its exact turn
                        // between maker calls without inheriting wave pitch.
                        let camera = s.cam as u32 as u64;
                        let eye = place([0., -260., 70. - plate_z()]);
                        let aim = place([0., 80., 20. - plate_z()]);
                        call(image + super::stretch::ATTACH_CAM, &[camera, plate[0], plate[1], eye[0], eye[1], 1]);
                        call(image + super::stretch::POINT_CAM_AT_ENTITY, &[camera, plate[0], plate[1], aim[0], aim[1], 1]);
                    }
                    super::stretch::rig_wheel(boat, cruise_speed, now);
                    w.mode = Mode::Helm;
                    w.helm_since = now;
                    w.notice = Some(("Press Y to stop and go back on deck.".to_owned(), now + 7000));
                    tracing::info!("cruise: the player at the helm; camera {ok}");
                }
            }
            Mode::Helm => {
                // The frame controller preserves the sign of travel when
                // limiting speed, including when backing away from a berth.
                super::stretch::rig_wheel(boat, cruise_speed, now);
                if now >= w.helm_log {
                    let speed = f32::from_bits(call(image + SPEED, &[boat[0], boat[1]])[0] as u32);
                    w.helm_log = now + 5000;
                    tracing::info!("cruise: at the helm, speed {speed:.1} m/s");
                }
                let on_foot = call(image + IS_PED_ON_FOOT, &[me[0], me[1]])[0] & 0xff != 0;
                if on_foot && now > w.helm_since + 2000 {
                    leave_helm(image, me, s, &mut w);
                    remember(b, h);
                    put(image, me, [b[0], b[1], deck], h.to_degrees());
                    w.mode = Mode::Deck;
                    tracing::info!("cruise: the player left the helm at ({:.1} {:.1}) heading {:.0}: stopped, on deck", b[0], b[1], h.to_degrees());
                }
            }
            Mode::Away | Mode::Below(_) => {}
        }
    }
}

/// Test step `water`: each route's legs (from the docked start, and the
/// routes in LARP_CRUISE_WATER_ROUTES=name:x,y/x,y/...|...: the run
/// script's extra line takes ';' between switches) sampled every
/// 25 m for the game's water (GET_WATER_HEIGHT from 10 m up); the samples
/// with none logged.
///
/// # Safety
/// As `call`.
unsafe fn water_check(image: usize) {
    let mut routes: Vec<(String, Vec<[f32; 2]>)> = DESTS.iter().filter(|d| !d.route.is_empty()).map(|d| (d.name.to_owned(), std::iter::once([1487.9, -2318.2]).chain(d.route.iter().copied()).collect())).collect();
    for r in super::switch("LARP_CRUISE_WATER_ROUTES").iter().flat_map(|v| v.split('|').map(str::to_owned).collect::<Vec<_>>()) {
        if let Some((name, pts)) = r.split_once(':') {
            let p: Vec<[f32; 2]> = pts.split('/').filter_map(|xy| xy.split_once(',')).filter_map(|(x, y)| Some([x.trim().parse().ok()?, y.trim().parse().ok()?])).collect();
            if p.len() >= 2 {
                routes.push((name.to_owned(), p));
            }
        }
    }
    for (name, pts) in routes {
        let (mut n, mut dry) = (0, Vec::new());
        for leg in pts.windows(2) {
            let len = ((leg[1][0] - leg[0][0]).powi(2) + (leg[1][1] - leg[0][1]).powi(2)).sqrt();
            let steps = (len / 25.0).ceil().max(1.0) as usize;
            for k in 0..=steps {
                let t = k as f32 / steps as f32;
                let x = leg[0][0] + (leg[1][0] - leg[0][0]) * t;
                let y = leg[0][1] + (leg[1][1] - leg[0][1]) * t;
                let mut wh = [0u64; 2];
                let q = place([x, y, 10.0]);
                // SAFETY: by contract.
                let water = unsafe { call(image + WATER_HEIGHT, &[q[0], q[1], wh.as_mut_ptr() as u64]) }[0] & 0xff != 0;
                n += 1;
                if !water {
                    dry.push(format!("({x:.0} {y:.0})"));
                }
            }
        }
        tracing::info!("cruise water: {name}: {n} samples, {} without water{}{}", dry.len(), if dry.is_empty() { "" } else { ": " }, dry.iter().take(24).cloned().collect::<Vec<_>>().join(" "));
    }
}

/// Whether the water is deep enough 30 and 60 m ahead along heading `a`
/// (rays straight down to 30 m below the sea: a bottom shallower than 3 m, a
/// causeway or a low bridge, or no water there, is not clear). Needs the
/// ground streamed in, as it is around him while he is aboard.
///
/// # Safety
/// As `call`.
unsafe fn clear_ahead(image: usize, b: [f32; 3], a: f32) -> bool {
    // SAFETY: by contract.
    unsafe { clear_water(image, b, a, [30., 60.], false) }
}

/// Extra checks for a stalled drive. Require the whole stretch to be
/// charted open sea as well as a fresh sounding close to the bow.
/// # Safety
/// As `call`.
pub(super) unsafe fn clear_remote_step(image: usize, b: [f32; 3], a: f32, wet: bool) -> bool {
    let end = [b[0] - a.sin() * 60., b[1] + a.cos() * 60.];
    searoute::straight([b[0], b[1]], end)
        // SAFETY: by contract.
        && unsafe {
            (wet || clear_water(image, b, a, [0.], true))
                && clear_water(image, b, a, [2., 30., 60.], true)
        }
}

unsafe fn clear_water(image: usize, b: [f32; 3], a: f32, distances: impl IntoIterator<Item = f32>, remote: bool) -> bool {
    for dist in distances {
        let p = [b[0] - a.sin() * dist, b[1] + a.cos() * dist];
        let mut wh = [0u64; 2];
        let q = place([p[0], p[1], 10.0]);
        // SAFETY: by contract.
        let water = unsafe { call(image + WATER_HEIGHT, &[q[0], q[1], wh.as_mut_ptr() as u64]) }[0] & 0xff != 0;
        if !water {
            return false;
        }
        let top = f32::from_bits(wh[0] as u32);
        if !top.is_finite() { return false; }
        if remote {
            // Without native contact the hull must still be at the
            // measured water surface, with clear depth directly below.
            if dist == 0. && (b[2] - top).abs() > 1.5 {
                return false;
            }
            // Require a completed miss through the whole clearance band.
            // A pending or invalid probe cannot authorize a drive step.
            let from = [p[0], p[1], top + 6.];
            let to = [p[0], p[1], top - 3.];
            // SAFETY: same live world and map mask as a normal sounding.
            if !matches!(unsafe { super::air::probe_against(image, from, to, [0; 2], 1, 7) }, Ok(None)) {
                return false;
            }
            continue;
        }
        // From 12 m up: a causeway or a low bridge is met above the water
        // (run 753 stopped against one off Dalton Island); under a high
        // bridge's deck the depth is sounded again from below it.
        // SAFETY: by contract.
        let Some((_, hit)) = (unsafe { super::ray(image, [p[0], p[1], top + 12.0], [p[0], p[1], top - 30.0], 1) }) else { continue };
        let bottom = if hit[2] > top + 6.0 {
            // SAFETY: by contract.
            unsafe { super::ray(image, [p[0], p[1], top + 5.0], [p[0], p[1], top - 30.0], 1) }.map(|(_, h)| h[2])
        } else {
            Some(hit[2])
        };
        if bottom.is_some_and(|z| z > top - 3.0) {
            return false;
        }
    }
    true
}

/// Test step `deckmap:x0:y0:x1:y1:step`: a ray from 80 m down to the sea at
/// every cell (the map's collision, streamed in near him): one log line a
/// row, north to south, a letter a 3 m band of the top met ('a' 0-3 m ...,
/// '.' none); then each 0.5 m level met in 40 cells or more with its box.
///
/// # Safety
/// As `call`.
unsafe fn deck_map(image: usize, m: [f32; 5]) {
    let [x0, y0, x1, y1, st] = m;
    if st <= 0.0 {
        return;
    }
    tracing::info!("cruise deckmap: x {x0:.0}..{x1:.0} west to east, y {y1:.0}..{y0:.0} north to south, every {st:.0} m; 'a' 0-3 m, 'b' 3-6 m ...");
    let mut levels: std::collections::BTreeMap<i32, (u32, f32, f32, f32, f32, f32, f32)> = std::collections::BTreeMap::new();
    let mut y = y1;
    while y >= y0 {
        let mut row = String::new();
        let mut x = x0;
        while x <= x1 {
            // SAFETY: by contract.
            match unsafe { super::ray(image, [x, y, 80.0], [x, y, 0.5], 1) } {
                Some((_, h)) => {
                    let band = (h[2] / 3.0).floor().clamp(0.0, 25.0) as u8;
                    row.push((b'a' + band) as char);
                    let e = levels.entry((h[2] * 2.0).round() as i32).or_insert((0, 0.0, 0.0, f32::MAX, f32::MAX, f32::MIN, f32::MIN));
                    e.0 += 1;
                    e.1 += x;
                    e.2 += y;
                    e.3 = e.3.min(x);
                    e.4 = e.4.min(y);
                    e.5 = e.5.max(x);
                    e.6 = e.6.max(y);
                }
                None => row.push('.'),
            }
            x += st;
        }
        tracing::info!("cruise deckmap {y:>6.0} {row}");
        y -= st;
    }
    for (z2, (n, sx, sy, ax, ay, bx, by)) in levels.iter().filter(|l| l.1 .0 >= 40) {
        tracing::info!("cruise deckmap level {:.1}: {n} cells, middle ({:.0} {:.0}), x {ax:.0}..{bx:.0}, y {ay:.0}..{by:.0}", *z2 as f32 / 2.0, sx / *n as f32, sy / *n as f32);
    }
}

/// Test step `watermap:x0:y0:x1:y1:step`: the game's water over that box,
/// one log line a row from north to south, '~' water, '#' none.
///
/// # Safety
/// As `call`.
unsafe fn water_map(image: usize, m: [f32; 5]) {
    let [x0, y0, x1, y1, st] = m;
    if st <= 0.0 {
        return;
    }
    tracing::info!("cruise watermap: x {x0:.0}..{x1:.0} west to east, y {y1:.0}..{y0:.0} north to south, every {st:.0} m");
    let mut y = y1;
    while y >= y0 {
        let mut row = String::new();
        let mut x = x0;
        while x <= x1 {
            let mut wh = [0u64; 2];
            let q = place([x, y, 10.0]);
            // SAFETY: by contract.
            let water = unsafe { call(image + WATER_HEIGHT, &[q[0], q[1], wh.as_mut_ptr() as u64]) }[0] & 0xff != 0;
            row.push(if water { '~' } else { '#' });
            x += st;
        }
        tracing::info!("cruise watermap {y:>6.0} {row}");
        y -= st;
    }
}

/// The waypoints to destination `i` from `at`: the routes all leave from the
/// water south and east of Fisher Island, so a ship at or along another
/// route (its nearest waypoint within 500 m) first sails that route back to
/// its start, then the new route out; elsewhere, the new route from its start.
/// (Never a straight line between two routes' ends: it could cross land.)
fn plan(i: usize, at: [f32; 3]) -> Vec<[f32; 2]> {
    let all = || DESTS.iter().enumerate().flat_map(|(j, d)| d.route.iter().enumerate().map(move |(k, p)| (j, k, flat(at, [p[0], p[1], 0.0])))).filter(|x| x.2 < 500.0);
    // (A waypoint of the new route itself first: the routes share their
    // first legs, so the ship at east of Fisher Island's end goes on to the
    // harbour from there, not back.)
    let near = all().filter(|x| x.0 == i).min_by(|a, b| a.2.total_cmp(&b.2)).or_else(|| all().min_by(|a, b| a.2.total_cmp(&b.2)));
    let mut path: Vec<[f32; 2]> = match near {
        // Along this route already: on from there.
        Some((j, k, _)) if j == i => DESTS[i].route[k..].to_vec(),
        Some((j, k, _)) => DESTS[j].route[..=k].iter().rev().chain(DESTS[i].route.iter()).copied().collect(),
        None => DESTS[i].route.to_vec(),
    };
    path.dedup_by(|b, a| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt() < WAYPOINT_NEAR);
    // (A first waypoint he is already at is passed at once by the tick.)
    path
}

/// The captain: made on our deck inside the guard, attached to the deck plate
/// (no pitch: the plate is put with the ship), his line's place kept.
///
/// # Safety
/// As `call`, on the maker thread.
unsafe fn captain(image: usize, maker: super::Maker, w: &mut World, plate: [u64; 2], b: [f32; 3], h: f32, deck: f32, now: u64) {
    // SAFETY: by contract, throughout.
    unsafe {
        let (task, entity, attached) = w.captain;
        if entity == [0; 2] {
            match task {
                None => {
                    if !super::spawn_allowed(image) {
                        return;
                    }
                    let Some(token) = token_of(maker.native, PED_TASK) else { return };
                    let (sn, cs) = h.sin_cos();
                    // (CREATE_PED's height is the feet's: on the plate's top.)
                    let at = [b[0] + cs * CAPTAIN_AT[0] - sn * CAPTAIN_AT[1], b[1] + sn * CAPTAIN_AT[0] + cs * CAPTAIN_AT[1], plate_z() + PLATE_TOP];
                    let q = place(at);
                    let cells = [mm3(CAPTAIN_MODEL), q[0], q[1], f(h.to_degrees() + CAPTAIN_TURN), 0, 1, 0, 0, 0, 1, 0, 0, u64::from(token)];
                    let mut holder = [0u64; 4];
                    let t = with_program(image, maker.native, || {
                        let t = call(image + CREATE_PED, &cells)[0] as usize;
                        if t != 0 {
                            let pin: extern "win64" fn(*mut u64, u64) = std::mem::transmute(image + TASK_PIN);
                            pin(holder.as_mut_ptr(), t as u64);
                        }
                        t
                    })
                    .unwrap_or(0);
                    if t != 0 && holder[0] as u32 != 0 {
                        w.captain.0 = Some((t, holder, now));
                        tracing::info!("cruise: the captain asked ({CAPTAIN_MODEL})");
                    }
                }
                Some((t, holder, since)) => {
                    let Some(bytes) = read(t, 0x40) else { return };
                    let status = bytes.get(0x12).copied().unwrap_or(0);
                    if status == 5 || status == 6 || status == 7 || now > since + 30_000 {
                        let e = [u64_at(&bytes, 0x28), u64_at(&bytes, 0x30)];
                        let unpin: extern "win64" fn(*mut u64) = std::mem::transmute(image + TASK_UNPIN);
                        let mut hh = holder;
                        unpin(hh.as_mut_ptr());
                        w.captain.0 = None;
                        if e[0] != 0 && call(image + DOES_EXIST, &[e[0], e[1]])[0] & 0xff != 0 {
                            w.captain.1 = e;
                            tracing::info!("cruise: the captain made after {} ms", now - since);
                        }
                    }
                }
            }
            return;
        }
        let (sn, cs) = h.sin_cos();
        let at = [b[0] + cs * CAPTAIN_AT[0] - sn * CAPTAIN_AT[1], b[1] + sn * CAPTAIN_AT[0] + cs * CAPTAIN_AT[1], deck];
        // The passenger's plate can descend or move away. A captain left
        // on it followed the passenger to the theatre, then fell through
        // the hull. Keep his own standing height on the connected ship.
        let fixed = walkway::enabled();
        if fixed && !crew::live(image, entity, mm3(CAPTAIN_MODEL)) {
            super::stretch::rig_captain(w.boat, None);
            w.captain = (None, [0; 2], false);
            w.captain_last = None;
            *CAPTAIN.lock().unwrap_or_else(|e| e.into_inner()) = None;
            return;
        }
        // On the original single deck keep the old ground contact and
        // only move him with the ship (more than 3 cm since the last
        // tick), his height left to the game. (Run 750: attached to the plate
        // he never moved from where he was made, 1.4 m above the deck; run
        // 696: put on every tick, at rest too, he hung in a falling pose.)
        let e = entity;
        if !attached {
            call(image + BLOCK_EVENTS, &[e[0], e[1], 1]);
            call(image + KEEP_TASK, &[e[0], e[1], 1]);
            call(image + INVINCIBLE, &[e[0], e[1], 1]);
            if fixed {
                if !super::stretch::rig_captain(w.boat, Some(captain_mount(e, deck))) { return; }
                call(image + SET_ENTITY_AS_MISSION_ENTITY, &[e[0], e[1], 1, 1]);
                call(image + FREEZE, &[e[0], e[1], 1]);
                let q = place([at[0], at[1], deck + CAPTAIN_ROOT]);
                call(image + SET_COORDS_NO_OFFSET, &[e[0], e[1], q[0], q[1], 1, 1, 0, 0]);
                call(image + SET_HEADING, &[e[0], e[1], f(h + CAPTAIN_TURN.to_radians())]);
            } else {
                call(image + SET_HEADING, &[e[0], e[1], f((h.to_degrees() + CAPTAIN_TURN).rem_euclid(360.0))]);
            }
            w.captain.2 = true;
            tracing::info!("cruise: the captain at the helm, fixed {fixed}");
        }
        let moved = w.captain_last.is_some_and(|l: [f32; 3]| flat(l, b) > 0.03 || (l[2] - h).abs() > 0.001);
        if moved && !fixed {
            let c = unplace(&call(image + GET_COORDS, &[e[0], e[1], 1]));
            let q = place([at[0], at[1], c[2]]);
            call(image + SET_COORDS_NO_OFFSET, &[e[0], e[1], q[0], q[1], 0, 0, 0, 0]);
            call(image + SET_HEADING, &[e[0], e[1], f((h.to_degrees() + CAPTAIN_TURN).rem_euclid(360.0))]);
        }
        // (The boat's place, its heading in the third cell.)
        w.captain_last = Some([b[0], b[1], h]);
        let _ = plate;
        // (Every 15 s: where he and the plate are, against the deck's height.)
        if now >= w.captain_log {
            w.captain_log = now + 15_000;
            let c = unplace(&call(image + GET_COORDS, &[e[0], e[1], 1]));
            let pl = unplace(&call(image + GET_COORDS, &[plate[0], plate[1], 1]));
            tracing::info!("cruise: the captain at ({:.2} {:.2} {:.2}), the plate at ({:.2} {:.2} {:.2}), the deck's standing height {deck:.2}, wanted ({:.2} {:.2})", c[0], c[1], c[2], pl[0], pl[1], pl[2], at[0], at[1]);
        }
        *CAPTAIN.lock().unwrap_or_else(|e| e.into_inner()) = Some([at[0], at[1], at[2]]);
    }
}

// A wide turn is only appropriate where the surveyed chart allows it.
// Trace the arc in short chords. Live soundings still take precedence.
pub(super) fn turn_radius(pivot: [f32; 3], h: f32, error: f32, distance: f32) -> f32 {
    // Inside the final approach, keep the swept radius (including the
    // offset from the pivot) inside the distance to the mark.
    let mut radius = (0.60 * distance).min(200.);
    let sweep = error.clamp(-std::f32::consts::PI, std::f32::consts::PI);
    while radius > 36. {
        let mut last = [pivot[0], pivot[1]];
        let r = radius.copysign(sweep);
        let clear = (1..=18).all(|i| {
            let a = h + sweep * (i as f32 / 18.);
            let next = [pivot[0] + r * (a.cos() - h.cos()), pivot[1] + r * (a.sin() - h.sin())];
            let ok = searoute::straight(last, next);
            last = next;
            ok
        });
        if clear { break; }
        radius *= 0.7;
    }
    radius
}

pub(super) fn turn_speed(cruise: f32, distance: f32, error: f32, radius: f32, custom: bool) -> f32 {
    // Make headway in a bend. Only use the old close-quarters speed
    // limit for short or constrained marker approaches.
    let pace = if custom && radius <= 36. {
        waypoint_speed(cruise, distance, error)
    } else if custom {
        cruise.min((distance * 0.06).max(1.))
    } else { cruise };
    let bend = (radius * 0.0375).max(0.86).min(pace);
    let t = ((0.52 - error.abs()) / 0.40).clamp(0., 1.);
    bend + (pace - bend) * t * t * (3. - 2. * t)
}

pub(super) fn throttle(previous: Option<(f32, u64)>, target: f32, now: u64) -> f32 {
    let (old, at) = previous.unwrap_or((0., now.saturating_sub(50)));
    let dt = now.saturating_sub(at).min(250) as f32 * 0.001;
    old + (target - old).clamp(-1.5 * dt, 0.8 * dt)
}

fn waypoint_speed(cruise: f32, distance: f32, turn: f32) -> f32 {
    let limit = if turn.abs() > 0.35 { 1.4 } else { cruise };
    cruise.min(limit).min((distance * 0.06).max(1.))
}

fn waypoint_course(from: [f32; 2], mark: Option<[f32; 2]>) -> Result<(Vec<[f32; 2]>, String), &'static str> {
    let mark = mark.ok_or("Set a waypoint on the map first.")?;
    let course = searoute::plan(from, mark)?;
    let stop = course.last().ok_or("Choose a waypoint in open water.")?;
    let offset = (stop[0] - mark[0]).hypot(stop[1] - mark[1]);
    let message = if offset > 0.5 {
        format!("The captain will stop offshore, {offset:.0} m from your waypoint.")
    } else {
        "The captain is sailing to your waypoint.".to_owned()
    };
    Ok((course, message))
}

/// The captain's voyage: the helm's boat turned towards the next waypoint at
/// a ship's rate and kept at its top speed; stopped and held at the end. A
/// skip puts her at the end at once.
///
/// # Safety
/// As `call`, on the maker thread.
unsafe fn voyage(image: usize, me: [u64; 2], w: &mut World, boat: [u64; 2], b: [f32; 3], h: f32, now: u64, cruise_speed: f32) {
    // SAFETY: by contract, throughout.
    unsafe {
        // The ship put elsewhere at once (a skip, a test): he goes with her if
        // he is on her deck (run 697: a 1.2 km put left him in the sea, the
        // deck's carry did not follow a jump that long).
        let jump = |to: [f32; 2], heading: f32, w: &World| {
            let p = unplace(&call(image + GET_COORDS, &[me[0], me[1], 1]));
            let on = w.mode == Mode::Deck && flat(p, deck::passenger(w, b, h)) < 40.0;
            let q = place(drive_point([to[0], to[1], 0.5], heading));
            call(image + REQUEST_COLLISION, &[q[0], q[1]]);
            call(image + SET_COORDS, &[boat[0], boat[1], q[0], q[1], 0, 0, 0, 0, 0]);
            super::stretch::rig_jumped(image, boat, to, heading);
            if on {
                // A harbour pilot may also turn the ship. Translate a room
                // passenger in deck axes, or a side wall can land on them.
                let target = if let Some(l) = w.levels.as_ref().filter(|l| l.at.on_lift_deck() || deck::routes::active(&w)) {
                    let (origin, yaw, _, _) = deck::hull_pose(image, w.ship);
                    let at = deck::relocate(p, origin, yaw, to, heading);
                    tracing::info!("ship levels: carried through jump in {} to {at:.2?}", l.at.title());
                    at
                } else {
                    [to[0] + p[0] - b[0], to[1] + p[1] - b[1], p[2]]
                };
                let t = place(target);
                call(image + SET_COORDS_NO_OFFSET, &[me[0], me[1], t[0], t[1], 0, 0, 0, 0]);
            }
            on
        };
        if let Some(p) = w.put_at.take() {
            hold(image, boat);
            let on = jump(p, h, w);
            w.voyage = None;
            tracing::info!("cruise test: the ship put at ({:.0} {:.0}), he with her {on}", p[0], p[1]);
        }
        if w.water_check {
            w.water_check = false;
            water_check(image);
        }
        if let Some(m) = w.water_map.take() {
            water_map(image, m);
        }
        if let Some(m) = w.deck_map.take() {
            deck_map(image, m);
        }
        if let Some((i, skip)) = w.sail.take() {
            if skip && DESTS[i].key != WAYPOINT_KEY {
                let end = *DESTS[i].route.last().unwrap_or(&[b[0], b[1]]);
                hold(image, boat);
                if w.pilot.take().is_some() {
                    call(image + FADE_REVOKE, &[u64::from(joaat(PILOT_FADE)), 600, 0]);
                }
                let on = jump(end, h, w);
                tracing::info!("cruise: skipped to the arrival at {}, he with her {on}", DESTS[i].name);
                w.plan = vec![end];
                w.voyage = Some((i, 0, now, now));
                // The position above still belongs to the previous leg.
                return;
            } else if w.mode == Mode::Deck || matches!(w.mode, Mode::Below(_)) {
                // Resolve first. A missing or unreachable marker must leave
                // an existing voyage and its steering state untouched.
                let (course, message) = if DESTS[i].key == WAYPOINT_KEY {
                    let active = call(image + MARKED, &[])[0] & 255 != 0;
                    let mark = active.then(|| {
                        let p = unplace(&call(image + MARKER, &[]));
                        [p[0], p[1]]
                    });
                    match waypoint_course([b[0], b[1]], mark) {
                        Ok(command) => command,
                        Err(reason) => {
                            tracing::info!("cruise: waypoint refused: {reason}");
                            menu::status(reason.to_owned());
                            w.notice = Some((reason.to_owned(), now + 6000));
                            return;
                        }
                    }
                } else {
                    (plan(i, b), format!("The captain sets course for {}.", DESTS[i].name))
                };
                release_anchor(image, boat);
                if w.voyage.is_none() { w.throttle = None; }
                w.plan = course;
                w.look_next = now;
                w.progress = Some(([b[0], b[1]], now));
                w.detour = None;
                w.voyage = Some((i, 0, now, now));
                if DESTS[i].key == WAYPOINT_KEY {
                    menu::status(message.clone());
                }
                w.notice = Some((message, now + 5000));
                tracing::info!("cruise: the captain sails to {} by {:?}", DESTS[i].name, w.plan.iter().map(|p| (p[0] as i32, p[1] as i32)).collect::<Vec<_>>());
            }
        }
        let Some((i, k, since, moved)) = w.voyage else { return };
        let Some(&target) = w.plan.get(k).or(w.plan.last()) else {
            w.voyage = None;
            return;
        };
        // The harbour pilot's leg: a fade out, the ship put at the other end,
        // a fade in (CAMERA::_INITIATE_SCREEN_FADE_OUT / _REVOKE_SCREEN_FADE_OUT,
        // keyed by this script thread and our request name).
        if DESTS[i].key != WAYPOINT_KEY && k > 0 && pilot_leg(w.plan[k - 1], target) && w.pilot.is_none() && flat(b, [target[0], target[1], 0.0]) > WAYPOINT_NEAR {
            super::stretch::rig_steer(boat, None, now);
            let inward = target == PILOT_BASIN;
            call(image + FORWARD_SPEED, &[boat[0], boat[1], f(0.0), 0]);
            call(image + FADE_OUT, &[u64::from(joaat(PILOT_FADE)), 600, 0, 0, 0, 0, 0, 0]);
            w.throttle = None;
            w.pilot = Some((0, now, target, inward));
            w.notice = Some((if inward { "A harbour pilot takes her in." } else { "A harbour pilot takes her out." }.to_owned(), now + 4000));
            tracing::info!("cruise: the harbour pilot takes her {} (fade out asked)", if inward { "in" } else { "out" });
            w.voyage = Some((i, k, since, now));
            w.progress = Some(([b[0], b[1]], now));
            return;
        }
        if let Some((stage, t0, to, inward)) = w.pilot {
            w.voyage = Some((i, k, since, now));
            w.progress = Some(([b[0], b[1]], now));
            match stage {
                0 if now >= t0 + 900 => {
                    let hd = if inward { PILOT_BASIN_HEADING.to_radians() } else { (-(w.plan.get(k + 1).map_or(to[0], |p| p[0]) - to[0])).atan2(w.plan.get(k + 1).map_or(to[1] + 1.0, |p| p[1]) - to[1]) };
                    let on = jump(to, hd, w);
                    let rot = place([0.0, 0.0, hd]);
                    call(image + SET_ROTATION, &[boat[0], boat[1], rot[0], rot[1], 2, 1]);
                    w.pilot = Some((1, now, to, inward));
                    tracing::info!("cruise: the harbour pilot put her at ({:.0} {:.0}), he with her {on}, faded out {}", to[0], to[1], call(image + FADED_OUT, &[])[0] & 0xff);
                }
                1 if now >= t0 + 700 => {
                    call(image + FADE_REVOKE, &[u64::from(joaat(PILOT_FADE)), 600, 0]);
                    let wet = call(image + IN_WATER, &[boat[0], boat[1]])[0] & 0xff;
                    let mut wh = [0u64; 2];
                    let q = place([b[0], b[1], 10.0]);
                    let top = if call(image + WATER_HEIGHT, &[q[0], q[1], wh.as_mut_ptr() as u64])[0] & 0xff != 0 { f32::from_bits(wh[0] as u32) } else { 0.0 };
                    let bottom = super::ray(image, [b[0], b[1], top - 1.0], [b[0], b[1], top - 40.0], 1).map(|(_, h)| h[2]);
                    tracing::info!("cruise: the harbour pilot is done (fade in asked): at ({:.0} {:.0} {:.2}), in water {wet}, the bottom at {bottom:?} (water at {top:.2})", b[0], b[1], b[2]);
                    w.pilot = Some((2, now, to, inward));
                }
                2 if now >= t0 + 2500 => {
                    tracing::info!("cruise: 2.5 s after the pilot's fade in: faded out {}", call(image + FADED_OUT, &[])[0] & 0xff);
                    w.pilot = None;
                }
                _ => {}
            }
            return;
        }
        let d = flat(b, [target[0], target[1], 0.0]);
        let custom = DESTS[i].key == WAYPOINT_KEY;
        let near = if custom { 18.0 } else { WAYPOINT_NEAR };
        if d < near {
            if k + 1 < w.plan.len() {
                w.look_next = now;
                w.detour = None;
                w.voyage = Some((i, k + 1, since, now));
                return;
            }
            hold(image, boat);
            remember(b, h);
            w.voyage = None;
            let arrival = if custom {
                tracing::info!("cruise: waypoint stop at ({:.1} {:.1}), {d:.1} m from planned stop", b[0], b[1]);
                "The captain has anchored at the end of your route.".to_owned()
            } else {
                larp_i18n::tr_args("We have arrived: {0}.", &[DESTS[i].name])
            };
            w.notice = Some((arrival, now + 6000));
            crate::shophome::ask_save();
            tracing::info!("cruise: arrived at {} after {} s", DESTS[i].name, (now - since) / 1000);
            return;
        }
        // Heading wanted (GTA: 0 north, 90 west): towards the target, or a
        // heading off it while the water ahead is shallow (the captain looks
        // ahead: runs 753 held her fast in a cove and on a bank that the
        // water map counts as sea).
        let to_target = (-(target[0] - b[0])).atan2(target[1] - b[1]);
        let pivot = drive_point(b, h);
        if now >= w.look_next {
            w.look_next = now + 500;
            // Hold the chosen side only while it is clear. Require a
            // continuous clear interval before returning to the direct
            // track. A flickering depth sample must not alternate locks.
            let side = w.detour.map_or(1., |(off, _)| off.signum());
            let direct = clear_ahead(image, pivot, to_target);
            let held = w.detour.filter(|&(_, until)| !direct || now < until);
            let pick = if let Some((off, _)) = held.filter(|&(off, _)|
                clear_ahead(image, pivot, to_target + off.to_radians())) {
                Some(off)
            } else if direct {
                Some(0.)
            } else {
                [20.0f32, -20., 40., -40., 60., -60., 90., -90.].into_iter()
                    .map(|off| off * side)
                    .find(|off| clear_ahead(image, pivot, to_target + off.to_radians()))
            };
            match pick {
                Some(off) if off != 0.0 => {
                    if w.detour.is_none_or(|d| d.0 != off) {
                        tracing::info!("cruise: shallow water ahead at ({:.0} {:.0}): the captain steers {off:.0} degrees off the course", b[0], b[1]);
                    }
                    if !direct { w.detour = Some((off, now + 5000)); }
                }
                Some(_) => w.detour = None,
                None if custom => {
                    hold(image, boat);
                    remember(b, h);
                    w.voyage = None;
                    w.progress = None;
                    w.detour = None;
                    w.notice = Some(("Shallow water ahead. The captain has stopped. Choose another waypoint.".into(), now + 6000));
                    crate::shophome::ask_save();
                    tracing::info!("cruise: waypoint course stopped in shallow water at {b:.1?}");
                    return;
                }
                None => {
                    // Nothing clear: held on course; the stall rule stops her.
                    w.detour = None;
                }
            }
        }
        let want = to_target + w.detour.map_or(0.0, |d| d.0.to_radians());
        let mut diff = want - h;
        while diff > std::f32::consts::PI {
            diff -= 2.0 * std::f32::consts::PI;
        }
        while diff < -std::f32::consts::PI {
            diff += 2.0 * std::f32::consts::PI;
        }
        // (LARP_CRUISE_SURVEY_SPEED=<m/s>: a faster run along new routes, tests.)
        let pace = super::switch("LARP_CRUISE_SURVEY_SPEED").and_then(|v| v.parse::<f32>().ok()).unwrap_or(cruise_speed);
        let radius = turn_radius(pivot, h, diff, d);
        let target_speed = turn_speed(pace, d, diff, radius, custom);
        let pace = throttle(w.throttle, target_speed, now).min(pace);
        w.throttle = Some((pace, now));
        // One steering controller for all decks, including when the
        // player is below. Never fall back to a rotation per maker tick.
        if !super::stretch::rig_steer(boat, Some(HelmOrder { aim: want, speed: pace, radius }), now) {
            hold(image, boat);
            w.voyage = None;
            w.notice = Some(("The captain has stopped. The helm is unavailable.".into(), now + 6000));
            return;
        }
        call(image + FORWARD_SPEED, &[boat[0], boat[1], f(pace), 0]);
        let speed = f32::from_bits(call(image + SPEED, &[boat[0], boat[1]])[0] as u32);
        // Out of the water (the forward speed set on every tick could push
        // her over a sandbar or a quay and still read as headway): not moving.
        let water_contact = call(image + IN_WATER, &[boat[0], boat[1]])[0] & 0xff != 0;
        let wet = water_contact && b[2] < 2.0;
        if !wet && (now >= w.helm_log || now > moved + 4_000)
            && std::env::var_os("LARP_TEST_DND").is_some()
        {
            // On the private drive, compare native hull contact with measured
            // water under the real drive point. Never waive the stop on a miss.
            let pivot = drive_point(b, h);
            let probes = [0., 6., 12.].map(|offset| {
                let x = pivot[0] - h.sin() * offset;
                let y = pivot[1] + h.cos() * offset;
                let q = place([x, y, 10.]);
                let mut wh = [0u64; 2];
                if call(image + WATER_HEIGHT, &[q[0], q[1], wh.as_mut_ptr() as u64])[0] & 255 == 0 { return None; }
                let top = f32::from_bits(wh[0] as u32);
                if !top.is_finite() { return None; }
                let floor = super::ray(image, [x, y, top - 0.1], [x, y, top - 60.], 1);
                Some((top, floor.map(|(_, hit)| top - hit[2])))
            });
            tracing::info!("cruise: water check contact {water_contact} pivot {pivot:.2?} surface and depth {probes:.2?} dry {} ms", now.saturating_sub(moved));
        }
        // (While he is below decks, in the docked ship kilometres off, the
        // game may not move her at all: no stop then; she goes on when he is
        // back on deck.)
        // Headway by place: 10 m made good within 15 s (run 753: held by a
        // cove's bottom she read 12 m/s, the speed set on every tick, for
        // minutes without moving).
        let mark = *w.progress.get_or_insert(([b[0], b[1]], now));
        if flat(b, [mark.0[0], mark.0[1], 0.0]) > 10.0 || matches!(w.mode, Mode::Below(_)) {
            w.progress = Some(([b[0], b[1]], now));
        }
        let stalled = w.progress.is_some_and(|p| now > p.1 + 15_000);
        if (wet && !stalled) || matches!(w.mode, Mode::Below(_)) {
            w.voyage = Some((i, k, since, now));
        } else if stalled || now > moved + 4_000 {
            hold(image, boat);
            remember(b, h);
            w.voyage = None;
            w.notice = Some(("The captain cannot go on this way. The ship has stopped.".to_owned(), now + 6000));
            w.progress = None;
            tracing::warn!("cruise: the voyage to {} stopped: no headway at ({:.1} {:.1}) (held in place {stalled}, in water {wet}, speed read {speed:.1})", DESTS[i].name, b[0], b[1]);
        }
        if now >= w.helm_log {
            w.helm_log = now + 5000;
            tracing::info!("cruise: under way to {} (waypoint {k}), {d:.0} m to go, at ({:.0} {:.0} {:.1}), in water {wet}, speed {speed:.1} m/s, heading {:.0}, turning radius {radius:.0} m", DESTS[i].name, b[0], b[1], b[2], h.to_degrees());
        }
    }
}

/// The deck's top under the boat's place (a ray onto the plate), else its
/// table height; the height a standing player's root is put at.
///
/// # Safety
/// As `call`.
unsafe fn deck_z(image: usize, b: [f32; 3]) -> f32 {
    // SAFETY: by contract.
    let z = plate_z();
    unsafe { super::ray(image, [b[0], b[1], z + 20.0], [b[0], b[1], z - 5.0], 0xffff_ffff).map_or(z + 3.2, |(_, e)| e[2] + 1.2) }
}

/// The player put at `at` facing `heading` degrees.
///
/// # Safety
/// As `call`.
/// The moored ship's own people within CALM_NEAR of the owner (not players,
/// not the mod's own: those are mission entities): each once told to ignore
/// what goes on round them (SET_BLOCKING_OF_NON_TEMPORARY_EVENTS) and to like
/// his group both ways (SET_RELATIONSHIP_BETWEEN_GROUPS 2); one already in
/// combat with him, or within 2.5 m of him, has its task cleared. The pool
/// deck's guard grabbed him and the game said "busted" (run 1034). Each new
/// one's model is logged (the guard's model was not known).
///
/// # Safety
/// As `call`, on the maker thread.
unsafe fn calm_people(image: usize, me: [u64; 2], pos: [f32; 3], w: &mut World) {
    // SAFETY: by contract.
    unsafe {
        let mine = call(image + GET_REL_GROUP, &[me[0], me[1]])[0] as u32;
        for (p, model, at) in super::people_within(image, pos, CALM_NEAR) {
            if call(image + IS_A_PLAYER, &[p[0], p[1]])[0] & 0xff != 0 || call(image + IS_MISSION, &[p[0], p[1]])[0] & 0xff != 0 {
                continue;
            }
            let d = flat(at, pos);
            if !w.calmed.contains(&p) {
                let theirs = call(image + GET_REL_GROUP, &[p[0], p[1]])[0] as u32;
                call(image + BLOCK_EVENTS, &[p[0], p[1], 1]);
                if theirs != 0 && mine != 0 && theirs != mine {
                    call(image + REL_BETWEEN, &[2, u64::from(theirs), u64::from(mine)]);
                    call(image + REL_BETWEEN, &[2, u64::from(mine), u64::from(theirs)]);
                }
                w.calmed.push(p);
                if w.calmed.len() > 200 {
                    w.calmed.remove(0);
                }
                tracing::info!("cruise: the moored ship's people: model {model:#018x} at ({:.1} {:.1} {:.1}), {d:.1} m, group {theirs:#x} (his {mine:#x}): told to leave him alone", at[0], at[1], at[2]);
            }
            let fighting = call(image + IN_COMBAT, &[p[0], p[1], me[0], me[1]])[0] & 0xff != 0;
            if fighting || d < 2.5 {
                call(image + CLEAR_TASKS, &[p[0], p[1], 1, 0]);
                tracing::info!("cruise: the moored ship's people: model {model:#018x} {d:.1} m from him{}: its task cleared", if fighting { ", in combat with him" } else { "" });
            }
        }
    }
}

/// The jump's fade (the harbour pilot's pair of natives, proven in run 761).
/// Returns whether an asked jump may be made now: only while the screen is
/// out (it is counted out 400 ms past the fade's length at the latest).
/// Going aboard fades only once the ship is made (it can take seconds far
/// away: not under a black screen). Brings the fade back once nothing is
/// asked, no room is being waited for and 700 ms have passed since the jump;
/// at the latest after the longest room wait.
///
/// # Safety
/// As `call`, on the maker thread.
unsafe fn jump_fade(image: usize, w: &mut World, now: u64) -> bool {
    let asked = (w.go_aboard && w.rigged) || w.ashore || w.act.is_some();
    // SAFETY: by contract.
    unsafe {
        match w.fade {
            None if asked => {
                call(image + FADE_OUT, &[u64::from(joaat(JUMP_FADE)), JUMP_FADE_MS, 0, 0, 0, 0, 0, 0]);
                w.fade = Some((0, now));
                tracing::info!("cruise: jump: fade out asked");
            }
            Some((0, since)) => {
                let out = call(image + FADED_OUT, &[])[0] & 0xff != 0;
                if out || now > since + JUMP_FADE_MS + 400 {
                    w.fade = Some((1, now));
                    tracing::info!("cruise: jump: out after {} ms (faded out {out}); the jump is made", now - since);
                }
            }
            Some((_, since)) => {
                let done = !asked && w.travel.is_none() && now > since + 700;
                if done || now > since + TRAVEL_WAIT + 3000 {
                    call(image + FADE_REVOKE, &[u64::from(joaat(JUMP_FADE)), JUMP_FADE_MS, 0]);
                    w.fade = None;
                    tracing::info!("cruise: jump: fade in asked {} ms after the jump{}", now - since, if done { "" } else { " (the longest wait)" });
                }
            }
            None => {}
        }
    }
    matches!(w.fade, Some((1, _)))
}

unsafe fn put(image: usize, me: [u64; 2], at: [f32; 3], heading: f32) {
    // SAFETY: by contract.
    unsafe {
        let q = place(at);
        call(image + REQUEST_COLLISION, &[q[0], q[1]]);
        call(image + SET_COORDS, &[me[0], me[1], q[0], q[1], 0, 0, 0, 0, 0]);
        call(image + SET_HEADING, &[me[0], me[1], f(heading.rem_euclid(360.0))]);
        crate::shophud::note_jump();
    }
}

/// Only the hidden drive needs the extended anchor distance. The pool is
/// 157 m from the helm and its camera can be farther still. Leave the
/// game's settings on other boats alone. Explicit stops still anchor it.
pub(super) unsafe fn release_anchor(image: usize, boat: [u64; 2]) {
    // SAFETY: the caller just verified the live cruise drive.
    unsafe {
        call(image + FREEZE, &[boat[0], boat[1], 0]);
        // Keep the hull's physical drive simulated when it is behind the
        // passenger's camera. An anchor release alone can leave it asleep.
        let lod = image + SET_VEHICLE_LOD_MULTIPLIER;
        if lod != 0 { call(lod, &[boat[0], boat[1], f(4.)]); }
        let activate = image + ACTIVATE_PHYSICS;
        if activate != 0 { call(activate, &boat); }
        let distance = image + SET_BOAT_LOW_LOD_ANCHOR_DISTANCE;
        if distance != 0 {
            call(distance, &[boat[0], boat[1], f(250.)]);
        }
        call(image + SET_BOAT_ANCHOR, &[boat[0], boat[1], 0]);
        call(image + ENGINE_ON, &[boat[0], boat[1], 1, 1, 0]);
    }
}

/// Stop the live helm boat and hold it still enough to walk at rest.
unsafe fn hold(image: usize, boat: [u64; 2]) {
    super::stretch::rig_steer(boat, None, 0);
    // SAFETY: the maker checked the boat is live this tick.
    unsafe {
        call(image + FORWARD_SPEED, &[boat[0], boat[1], f(0.0), 0]);
        call(image + SET_BOAT_ANCHOR, &[boat[0], boat[1], 1]);
        call(image + FREEZE, &[boat[0], boat[1], 1]);
    }
}

/// Off the wheel: the boat stopped and anchored, the game's camera back,
/// the player shown.
///
/// # Safety
/// As `call`, on the maker thread.
unsafe fn leave_helm(image: usize, me: [u64; 2], s: &mut Rooms, w: &mut World) {
    // SAFETY: by contract.
    unsafe {
        hold(image, w.boat);
        super::cam_off(image, s);
        call(image + SET_VISIBLE, &[me[0], me[1], 1]);
    }
}

/// Where it waits from now on (saved with the next save).
fn remember(b: [f32; 3], h: f32) {
    let mut o = OWN.lock().unwrap_or_else(|e| e.into_inner());
    o.at = [b[0], b[1], h.to_degrees().rem_euclid(360.0)];
}

/// All parts let go: the props deleted by the rooms' maker, the boat deleted.
///
/// # Safety
/// As `call`, on the maker thread.
unsafe fn let_go(image: usize, s: &mut Rooms, w: &mut World, now: u64) {
    unsafe {
        w.crew.clear(image);
        w.cash.clear(s, now);
    }
    super::stretch::rig_clear();
    if let Some(l) = w.levels.take() { l.expire(s, now); }
    w.walk = None;
    w.walk_failed = false;
    super::bribes::ship_hold(false);
    *HELM.lock().unwrap_or_else(|e| e.into_inner()) = None;
    if let Some((ship_at, plate_at)) = w.asked.take() {
        for p in s.props.iter_mut().filter(|p| p.room.is_none() && ((p.model == ship_key() && p.at == ship_at) || (p.model == mm3(PLATE) && p.at == plate_at))) {
            p.until = now;
        }
    }
    if let Some((_, holder, _)) = w.task.take() {
        // SAFETY: our own pinned task.
        unsafe {
            let unpin: extern "win64" fn(*mut u64) = std::mem::transmute(image + TASK_UNPIN);
            let mut h = holder;
            unpin(h.as_mut_ptr());
        }
    }
    if w.boat != [0; 2] {
        // SAFETY: by contract; our own vehicle.
        unsafe {
            let e = w.boat;
            if call(image + DOES_EXIST, &[e[0], e[1]])[0] & 0xff != 0 {
                call(image + SET_ENTITY_AS_MISSION_ENTITY, &[e[0], e[1], 1, 1]);
                let mut handle = e;
                call(image + DELETE_VEHICLE, &[handle.as_mut_ptr() as u64]);
            }
        }
    }
    if let Some((_, holder, _)) = w.captain.0.take() {
        // SAFETY: our own pinned task.
        unsafe {
            let unpin: extern "win64" fn(*mut u64) = std::mem::transmute(image + TASK_UNPIN);
            let mut h = holder;
            unpin(h.as_mut_ptr());
        }
    }
    if w.captain.1 != [0; 2] {
        // SAFETY: by contract; our own ped.
        unsafe {
            let e = w.captain.1;
            if crew::live(image, e, mm3(CAPTAIN_MODEL)) {
                call(image + SET_ENTITY_AS_MISSION_ENTITY, &[e[0], e[1], 1, 1]);
                if walkway::enabled() { call(image + FREEZE, &[e[0], e[1], 0]); }
                let mut handle = e;
                call(image + DELETE_PED, &[handle.as_mut_ptr() as u64]);
            }
        }
    }
    w.captain = (None, [0; 2], false);
    w.captain_check = 0;
    w.captain_last = None;
    *CAPTAIN.lock().unwrap_or_else(|e| e.into_inner()) = None;
    if w.pilot.take().is_some() {
        // SAFETY: by contract; our own fade request.
        unsafe { call(image + FADE_REVOKE, &[u64::from(joaat(PILOT_FADE)), 0, 0]) };
    }
    if w.fade.take().is_some() {
        // SAFETY: by contract; our own fade request (back in, as after a
        // jump: Go ashore lets her go once he is on the jetty).
        unsafe { call(image + FADE_REVOKE, &[u64::from(joaat(JUMP_FADE)), JUMP_FADE_MS, 0]) };
    }
    w.voyage = None;
    w.plan.clear();
    w.ship = [0; 2];
    w.plate = [0; 2];
    w.boat = [0; 2];
    w.rigged = false;
    w.mode = Mode::Away;
    tracing::info!("cruise: let go (he is far from it and not aboard)");
}

pub(super) fn ashore_and_drained(pos: [f32; 3]) -> bool {
    super::dist(pos, [ASHORE[0], ASHORE[1], ASHORE[2]]) < 12.
        && WORLD.try_lock().is_ok_and(|w| w.mode == Mode::Away && !w.rigged
            && w.ship == [0; 2] && w.plate == [0; 2] && w.boat == [0; 2]
            && w.captain.1 == [0; 2] && w.captain.0.is_none() && w.crew.drained())
}

/// Test switch `LARP_CRUISE_TEST=buy|aboard|ashore|helm|below|lift|save@w<s>|...`:
/// its row's button as the phone would (buy, then aboard or ashore), the
/// helm, "Go below" or the room's lift line as if held, a save asked.
///
/// # Safety
/// As `call`, on the maker thread.
pub(super) unsafe fn tests(world: u64) {
    static DONE: Mutex<Vec<usize>> = Mutex::new(Vec::new());
    let Some(v) = super::switch("LARP_CRUISE_TEST") else { return };
    let mut done = DONE.lock().unwrap_or_else(|e| e.into_inner());
    for (k, part) in v.split('|').enumerate() {
        let Some((what, at)) = part.split_once('@') else { continue };
        let Some(t) = at.trim().trim_start_matches('w').parse::<f64>().ok().map(|s| (s * 1000.0) as u64) else { continue };
        if world < t || done.contains(&k) {
            continue;
        }
        done.push(k);
        tracing::info!("cruise test: {what}");
        match what.trim() {
            "buy" | "aboard" | "ashore" => ask(KEY),
            w if w.starts_with("ship:") => {
                if let Some(pack) = PACKS.iter().find(|p| p.group == w) {
                    ask(pack.key);
                }
            }
            "helm" => helm_pressed(),
            "below" => pressed(2),
            "suite" => pressed(10 + SUITE as u8),
            test if test.starts_with("native:") => deck::routes::request(&test[7..]),
            "water" => WORLD.lock().unwrap_or_else(|e| e.into_inner()).water_check = true,
            w if w.starts_with("deckmap:") => {
                let v: Vec<f32> = w[8..].split(':').filter_map(|x| x.parse().ok()).collect();
                if let [x0, y0, x1, y1, st] = v[..] {
                    WORLD.lock().unwrap_or_else(|e| e.into_inner()).deck_map = Some([x0, y0, x1, y1, st]);
                }
            }
            w if w.starts_with("watermap:") => {
                let v: Vec<f32> = w[9..].split(':').filter_map(|x| x.parse().ok()).collect();
                if let [x0, y0, x1, y1, st] = v[..] {
                    WORLD.lock().unwrap_or_else(|e| e.into_inner()).water_map = Some([x0, y0, x1, y1, st]);
                }
            }
            w if w.starts_with("at:") => {
                let v: Vec<f32> = w[3..].split(':').filter_map(|x| x.parse().ok()).collect();
                if let [x, y] = v[..] {
                    WORLD.lock().unwrap_or_else(|e| e.into_inner()).put_at = Some([x, y]);
                }
            }
            w if w.starts_with("sail") => {
                if let Some(d) = w.strip_prefix("sail").and_then(|n| n.parse::<usize>().ok()).and_then(|n| DESTS.get(n)) {
                    ask(d.key);
                }
            }
            "lift" => {
                // As the stop's line where he is.
                let mode = WORLD.lock().unwrap_or_else(|e| e.into_inner()).mode;
                if mode == Mode::Deck {
                    pressed(levels::LIFT);
                } else if let Mode::Below(r) = mode {
                    pressed(match ROOMS[r].go {
                        Go::Up => 10 + ROOMS.len() as u8,
                        Go::To(to) => 10 + to as u8,
                    });
                }
            }
            // go:<stop> (a jump to that stop, as its line would) and up.
            w if w.starts_with("go:") => {
                if let Some(k) = w[3..].trim().parse::<usize>().ok().filter(|&k| k < ROOMS.len()) {
                    pressed(10 + k as u8);
                }
            }
            "up" => pressed(10 + ROOMS.len() as u8),
            "save" => crate::shophome::ask_save(),
            other => tracing::warn!("cruise test: {other} not understood"),
        }
    }
}

#[cfg(test)]
mod voyage_tests {
    use super::{plan, waypoint_course, waypoint_speed, WAYPOINT_KEY, DESTS};

    #[test]
    fn a_forward_pivot_keeps_berths_fixed_and_swings_the_stern_outward() {
        use super::{deck, PIVOT};
        let center = [1487.9, -2318.2, 0.5];
        for a in [0_f32, 1.25, 3.75, 6.27] {
            let p = deck::world(center, a, [PIVOT, 0.], center[2]);
            let b = deck::world(p, a, [-PIVOT, 0.], p[2]);
            assert!(super::flat(center, b) < 0.001);
            let turned = deck::world(p, a + 0.05, [-PIVOT, 0.], p[2]);
            let lateral = |f| deck::local(deck::world(turned, a + 0.05, [f, 0.], 0.), b, a)[1];
            assert!(lateral(0.) > 0.5 && lateral(-145.) > 7. && lateral(113.) < -5.);
            assert!(lateral(PIVOT).abs() < 0.001);
        }
        assert_eq!(super::turn_radius([1500., -3200., 0.], 0., 1., 600.), 200.);
        assert!(super::turn_radius([0., 0., 0.], 0., 1., 600.) <= 36.);
    }

    #[test]
    fn only_party_boats_use_a_lower_speed_for_moving_routines() {
        assert_eq!(super::sailing_speed(false), 12.);
        let speed = super::sailing_speed(true);
        assert!(speed / 40. < 0.2);
        assert_eq!(waypoint_speed(speed, 360., 0.), speed);
    }

    #[test]
    fn captain_stays_at_the_helm_independently_of_passenger_support() {
        let mount = super::captain_mount([1, 2], super::PROMENADE_Z);
        let [f, r, z] = mount.loc;
        for heading in [0_f32, 90., 187., 359.] {
            let boat = [31., -52., 0.];
            let h = heading.to_radians();
            let p = super::deck::world(boat, h, [f, r], z);
            let [forward, right, _] = super::deck::local(p, boat, h);
            assert!((right - 1.20).abs() < 0.001 && (forward - 1.).abs() < 0.001);
            assert!((p[2] - 37.68).abs() < 0.001);
        }
    }

    #[test]
    fn ship_pack_keys_and_old_save_flags_are_independent() {
        use super::super::{group_bit, fixture_default, fixture_merge, legacy_known};
        use super::{KEY, PACKS, pack_of};
        let old = 0xffff_84ff;
        for (n, p) in PACKS.iter().enumerate() {
            assert_eq!(p.key, 0x4352_5401 + n as u32);
            assert_eq!(pack_of(p.key), Some(n));
            let bit = group_bit(p.group).unwrap();
            assert_eq!(bit, [15,16,17,20,21,22][n]);
            let mask = 1u32 << bit;
            assert_eq!(fixture_default(KEY) & mask, 0);
            for known in [legacy_known(KEY, old), (1 << 20) - 1] {
                assert_eq!(fixture_merge(KEY, old, known) & mask != 0, n < 3);
            }
            assert_eq!(fixture_merge(KEY, mask, mask) & mask, mask);
        }
    }

    #[test]
    fn captain_preserves_existing_rows_and_validates_new_orders() {
        let home = [1487.9, -2318.2];
        let keys: Vec<_> = DESTS.iter().map(|d| d.key).collect();
        assert_eq!(keys, (0x4352_5501..=WAYPOINT_KEY).collect::<Vec<_>>());
        assert!(waypoint_course(home, None).is_err());
        assert!(waypoint_course(home, Some([0., 0.])).is_err());
        let (route, notice) = waypoint_course(home, Some([2100., -750.])).unwrap();
        assert_eq!(route.last(), Some(&[2350., -750.]));
        assert!(notice.contains("250 m"));
        assert_eq!(waypoint_speed(12., 360., 0.), 12.);
        assert!(waypoint_speed(12., 360., 2.) <= 1.5);
        assert!(waypoint_speed(12., 19., 0.) < 1.5);
    }

    #[test]
    fn a_voyage_goes_back_along_the_route_it_is_on() {
        // From the docked start (no route near): the route as written.
        assert_eq!(plan(0, [1487.9, -2318.2, 0.0]), DESTS[0].route.to_vec());
        // The harbour: by the bank, the pilot's leg last; out of the basin,
        // the pilot's leg first.
        let p = plan(5, [1487.9, -2318.2, 0.0]);
        assert_eq!(&p[p.len() - 2..], &[super::PILOT_BANK, super::PILOT_BASIN]);
        let p = plan(1, [150.0, -100.0, 0.0]);
        assert_eq!(&p[..2], &[super::PILOT_BASIN, super::PILOT_BANK]);
        assert!(super::pilot_leg(p[0], p[1]));
        // From off Dalton Island to off the Keys: back to Fisher Island's
        // south first, then out south-west.
        let p = plan(4, [-410.0, -3050.0, 0.0]);
        assert_eq!(p.first(), Some(&[-400.0, -3050.0]));
        assert!(p.contains(&[1500.0, -2600.0]));
        assert_eq!(p.last(), DESTS[4].route.last());
        // At east of Fisher Island's end, to the open sea: back along the east
        // route only as far as it goes, then out.
        let p = plan(1, [2400.0, -1800.0, 0.0]);
        assert_eq!(p.first(), Some(&[2400.0, -1800.0]));
        assert!(p.contains(&[2200.0, -2300.0]));
        assert_eq!(p.last(), DESTS[1].route.last());
        // Half way along a route to its own end: on from the nearest waypoint.
        assert_eq!(plan(3, [-240.0, -3040.0, 0.0]), DESTS[3].route[1..].to_vec());
    }
}
