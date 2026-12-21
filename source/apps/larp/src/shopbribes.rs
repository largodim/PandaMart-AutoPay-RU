//! Bribes (owner, 2026-12-12: "Bribes you can pay to remove your wanted
//! level and also pay to have the cops ignore you for 5 minutes so you don't
//! get wanted"). Two rows on PandaMart's Bribes tab:
//! - Clear wanted level: the wanted level gone at once, $5,000 for one star,
//!   doubling a star. CLEAR_PLAYER_WANTED_LEVEL resets the ped's wanted
//!   state, the search included (CptnTrainer's clear: the native after the
//!   level set; shopphotos.rs uses it).
//! - Police look away: for 5 real minutes the wanted ceiling is 0, the police
//!   ignore the player and any level is cleared each tick; the old ceiling is
//!   put back exactly at the end. $25,000. Not while wanted. Not saved: a
//!   load ends it (the game starts its own wanted state afresh then).
//!
//! Neither is offered while the title shows its own mission objective (the
//! bodyguards' check, shophud.rs), so a mission's police are left alone.
//! Charges through shopmoney, exact.
//!
//! Test switches: `LARP_BRIBES_ASK=clear@w<s>|look@w<s>|...` asks as the
//! phone would; `LARP_BRIBES_WANTED=<stars>@w<s>` raises the wanted level (a
//! test of the clear); `LARP_BRIBES_MINUTES=<m>` shortens the look-away.

use crate::modaddr::Addr;
use crate::shopconfig::{self as cfg, K};
use crate::shopmoney::{Ask, money};
use crate::shopprompt::Source;
use larp_hle::settings::shop as menu;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::{call, place, read, token_of, u64_at, unplace, vehicles_near, with_program, Rooms, ENTITY_HANDLE, TASK_PIN, TASK_UNPIN};

/// GET_PLAYER_WANTED_LEVEL (ped 2) -> i32.
pub(super) const GET_WANTED: Addr = Addr(0x3e8_85a0);
/// CLEAR_PLAYER_WANTED_LEVEL (ped 2).
const CLEAR_WANTED: Addr = Addr(0x3e8_3400);
/// SET_PLAYER_WANTED_LEVEL (ped 2, level): the test switch's raise.
const SET_WANTED: Addr = Addr(0x3e9_1db0);
/// SET_MAX_WANTED_LEVEL (int) and GET_MAX_WANTED_LEVEL ().
const SET_MAX_WANTED: Addr = Addr(0x3e9_0b70);
const GET_MAX_WANTED: Addr = Addr(0x3e8_6760);
/// SET_POLICE_IGNORE_PLAYER (ped 2, bool) (vise: toggles CWanted+0x10 bit 11).
const POLICE_IGNORE: Addr = Addr(0x3e9_0ff0);
/// GET_INVENTORY_ID_FROM_PED (ped 2): the money's inventory.
const INVENTORY_ID_FROM_PED: Addr = Addr(0x3e8_a2d0);

/// The rows' keys ("BR").
pub(crate) const CLEAR: u32 = 0x4252_0001;
pub(crate) const LOOK: u32 = 0x4252_0002;
pub(crate) const ROAD: u32 = 0x4252_0003;
/// The time to get away after a paid clear (the lead, 2026-12-12 19:40).
/// (shopconfig's `clear_wanted_grace_seconds`.)
fn grace_secs() -> u64 {
    cfg::int(K::CLEAR_GRACE_SECONDS) as u64
}

/// MAP::IS_WAYPOINT_ACTIVE () and _GET_WAYPOINT_COORDS () -> a vector (two
/// cells), as CptnTrainer's "teleport to waypoint" reads them (vise's table).
const IS_WAYPOINT: Addr = Addr(0x44c_0de0);
const WAYPOINT_COORDS: Addr = Addr(0x44b_e440);
/// HUD::_SET_NEW_WAYPOINT_AT_COORD (x, y, z, i32): the test switch's marker.
const SET_WAYPOINT: Addr = Addr(0x44c_3730);
/// The vehicle density multipliers for this frame (f32).
const VEHICLE_DENSITY: Addr = Addr(0x4a9_2990);
const RANDOM_VEHICLE_DENSITY: Addr = Addr(0x4a9_0fd0);
/// Entities: coordinates, the driver's seat, mission entity, deletes.
const GET_COORDS: Addr = Addr(0x3c0_9d00);
const PED_IN_SEAT: Addr = Addr(0x4a8_5110);
const IS_MISSION_ENTITY: Addr = Addr(0x3c0_d820);
const SET_MISSION_ENTITY: Addr = Addr(0x3c1_2f00);
const DELETE_VEHICLE: Addr = Addr(0x4a8_0530);
const DELETE_PED: Addr = Addr(0x4bc_9280);
/// Closest road node with heading, and properties of that node.
const CLOSEST_NODE_HEADING: Addr = Addr(0x445_dbe0);
const NODE_PROPERTIES: Addr = Addr(0x445_f610);

/// Part b: police cars across the side roads: "lowline" (0xe72c86983fef4c16),
/// the model of the patrol cars _IS_LAW_ENFORCEMENT_VEHICLE names (run 782),
/// made plain (run 783): its police look is a vehicle preset. Each made car's
/// possible presets are read (_GET_POSSIBLE_PRESETS_FOR_VEHICLE, 0x4a85620:
/// the vehicle and a slot the title fills with a managed array, its count at
/// +0x8, its element size at +0x10, its u32 hashes from +0x28) and applied in
/// turn (_APPLY_VEHICLE_PRESET_BY_HASH, 0x4a7e950) until the game calls the
/// car law enforcement; that preset is kept for the session. (Run 777:
/// "stanierg2" is a civilian sedan.)
const LOWLINE: u64 = 0xe72c_8698_3fef_4c16;
/// What is placed now: "riot" (Brute Police Riot, 0x0BB9FDEFC4BDE3DB), a police
/// model with its own police look (run 787: none of the lowline's four presets
/// sets the law flag, and the made lowlines look plain).
const RIOT: u64 = 0x0bb9_fdef_c4bd_e3db;
const GET_PRESETS: Addr = Addr(0x4a8_5620);
const APPLY_PRESET: Addr = Addr(0x4a7_e950);
/// The police preset: 0 not looked for yet, u32::MAX none found.
static POLICE_PRESET: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// The lowline's possible presets and the next to give (run 787: four,
/// none sets the law flag; the cars get them in turn, to see the look).
static PRESETS: Mutex<(Vec<u32>, usize)> = Mutex::new((Vec::new(), 0));
/// _IS_LAW_ENFORCEMENT_VEHICLE (vehicle 2) [0x1A222320871FDED3, CptnTrainer's].
const IS_LAW_VEHICLE: Addr = Addr(0x4a8_9010);
/// The officers by the vehicles (vise 64e08a1 leads): s_m_x_pg_policeambient_00,
/// armed with lo_police_officer, standing with "stand_police_guard"; made as the
/// house staff are (VI_CREATE_PED_FROM_MODEL_ASYNC, shopstaff.rs cells).
const OFFICER: u64 = 0x9a48_388b_0ad1_e29f;
/// The patrol car's look as mod items (vise 64e08a1, tested in game there):
/// GET_MOD_ITEMS_ON_VEHICLE (vehicle, out slot: a managed array, count +0x8,
/// size +0x10, the item hashes' low 4 bytes from +0x28), ADD_MOD_ITEM_TO_VEHICLE
/// (vehicle, item, false), REMOVE_MOD_ITEM_FROM_VEHICLE (vehicle, item). An
/// ambient police lowline's items are read once a session and given to ours.
const GET_MOD_ITEMS: Addr = Addr(0x4a8_44f0);
const ADD_MOD_ITEM: Addr = Addr(0x4a7_e390);
const REMOVE_MOD_ITEM: Addr = Addr(0x4a8_cf40);
static POLICE_ITEMS: Mutex<Vec<u32>> = Mutex::new(Vec::new());
/// _GET_PREDEFINED_VEHICLE_HASH (vehicle, bool) -> i32 and _GET_ALL_VEHICLE_TAGS
/// (vehicle, out u64) [vise leads]; the variations our lowlines are made with
/// in turn (create cell 3's low half; run 855: the police lowline's mod items
/// read as none).
const PREDEFINED_HASH: Addr = Addr(0x4a8_5680);
const ALL_TAGS: Addr = Addr(0x4a8_1be0);
static VARIATIONS: Mutex<(Vec<u32>, usize)> = Mutex::new((Vec::new(), 0));
/// The law vehicle models seen this session (road cars only), for
/// LARP_BRIBES_ROAD_MODEL=law: the spots get them in turn (the lead: a
/// dedicated police model may spawn with its paint and bar).
static LAW_MODELS: Mutex<Vec<u64>> = Mutex::new(Vec::new());
static LAW_TURN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// _SET_VEHICLE_SPECIAL_LIGHTS (vehicle, on) and _SET_EMERGENCY_VEHICLE_SIREN_STATE
/// (vehicle, state 0-5, sub mode 0-2, i32) [vise leads]: the light bar on.
const SPECIAL_LIGHTS: Addr = Addr(0x4a9_4780);
const EMERGENCY_SIREN_STATE: Addr = Addr(0x4a8_f360);
/// AUDIO::SET_SIREN_WITH_NO_DRIVER (vehicle, on) [vise]: run 861's vans showed
/// no light at dusk; an empty vehicle may need it for its lights.
const SIREN_NO_DRIVER: Addr = Addr(0x4bf_9430);
const OFFICER_LOADOUT: u32 = 0xadbc_0c67;
const OFFICER_STANCE: u32 = 0x7973_21eb;
const PED_TASK: u64 = 0x50c4_00f3_3d4a_0d55;
const CREATE_PED: Addr = Addr(0x4bc_8dc0);
const BLOCK_EVENTS: Addr = Addr(0x4bd_5cb0);
const KEEP_TASK: Addr = Addr(0x4bd_95e0);
const SCENARIO_IN_PLACE: Addr = Addr(0x44c_85f0);
const SET_REL: Addr = Addr(0x4bd_a5d0);
const REL_PLAYER_ALLY: u32 = 0xa448_ef1c;
/// _0xCC532654BF7AE433 (CptnTrainer's IS_PED_A_COP; ped 2) -> bool.
const IS_PED_A_COP: Addr = Addr(0x3e8_c080);
const IS_A_PLAYER: Addr = Addr(0x4bc_fb50);
const DEAD_OR_DYING: Addr = Addr(0x4bd_0030);
const CLEAR_NOW: Addr = Addr(0x44b_d5c0);
const SET_ROTATION: Addr = Addr(0x3c1_4d00);
const MAX_BLOCKS: usize = 20;
/// VI_CREATE_VEHICLE_ASYNC as the cruise ship's boat is made (shopcruise.rs).
const CREATE_VEHICLE: Addr = Addr(0x4a8_0260);
const VEHICLE_TASK: u64 = 0xb160_382e_3f59_ff92;
const DOES_EXIST: Addr = Addr(0x3c0_7510);
const FREEZE: Addr = Addr(0x3c0_8a00);
const ON_GROUND: Addr = Addr(0x4a9_4020);
/// SET_VEHICLE_SIREN (vehicle, on), SET_VEHICLE_HAS_MUTED_SIRENS (vehicle,
/// on): the lights without the sound; SET_VEHICLE_ENGINE_ON, _DOORS_LOCKED.
const SIREN: Addr = Addr(0x4a9_4660);
const MUTED_SIRENS: Addr = Addr(0x4a9_3600);
const ENGINE_ON: Addr = Addr(0x4a9_3160);
const DOORS_LOCKED: Addr = Addr(0x4a9_2fe0);
/// GET_VEHICLE_CLASS_FROM_NAME (model): logged once (18: emergency).
const CLASS_FROM_NAME: Addr = Addr(0x4a8_6280);

type Point = [f32; 3];
type Spot = (Point, f32, [f32; 4]);
type Handle = [u64; 2];
// Tasks identify their actual placement. A turn can retire it before the
// async creation finishes, or a failed spawn can leave a gap in the row.
type Pending = (usize, [u64; 4], u64, Spot);

#[derive(Clone, Copy)]
struct Post {
    spot: Spot,
    secondary: bool,
    car: Handle,
    officer: Handle,
    retry: u64,
    grounded: bool,
    missed: u8,
    // Sampled before the planner can release or redirect either member.
    // The assigned post is still the identity for pending spawn requests.
    live: Option<(Point, Point)>,
}

impl Post {
    fn complete(&self) -> bool { self.car != [0; 2] && self.officer != [0; 2] }

    fn observed(&self) -> Spot {
        let Some((car, [x, y, z])) = self.live else { return self.spot };
        (car, self.spot.1, [x, y, z, self.spot.2[3]])
    }

    fn displaced(&self, car: Point, officer: Point) -> bool {
        let (at, _, [x, y, z, _]) = self.spot;
        flat(car, at) > 3. || (car[2] - at[2]).abs() > 3.
            || flat(officer, [x, y, z]) > 4. || (officer[2] - z).abs() > 3.
    }
}

struct Blocks {
    model: u64,
    posts: Vec<Post>,
    plan: Option<Plan>,
    view: Option<View>,
    report: Option<(usize, usize, usize)>,
    task: Option<Pending>,
    otask: Option<Pending>,
    /// The game's own patrol cars near him when the road was bought, moved
    /// onto the nearest spots (their police look is real); riot vans for the
    /// rest.
    borrowed: Vec<[u64; 2]>,
    active: bool,
}

static BLOCKS: Mutex<Blocks> = Mutex::new(Blocks { model: 0, posts: Vec::new(), plan: None, view: None, report: None, task: None, otask: None, borrowed: Vec::new(), active: false });

pub(super) fn patrols_drained() -> bool {
    BLOCKS.try_lock().is_ok_and(|b| !b.active && b.posts.is_empty() && b.plan.is_none()
        && b.borrowed.is_empty() && b.task.is_none() && b.otask.is_none())
}

impl Blocks {
    fn counts(&self) -> (usize, usize) {
        (self.posts.iter().filter(|p| p.car != [0; 2]).count(),
         self.posts.iter().filter(|p| p.officer != [0; 2]).count())
    }
}

pub(super) fn is_mod_actor(ped: [u64; 2]) -> bool {
    ped != [0; 2] && super::staff::protected_by(&BLOCKS, |b| b.posts.iter().any(|p| p.officer == ped))
}

fn f(v: f32) -> u64 {
    u64::from(v.to_bits())
}
/// The test switch's weapon for a real offence: _GIVE_WEAPON_COLLECTION_TO_PED
/// (ped 2, loadout, stage), GET_BEST_PED_WEAPON, SET_CURRENT_PED_WEAPON (as the
/// bodyguards are armed, shopguards.rs).
const GIVE_LOADOUT: Addr = Addr(0x4a8_7ea0);
const BEST_WEAPON: Addr = Addr(0x4a8_21a0);
const SET_WEAPON: Addr = Addr(0x4a8_eca0);
const LOADOUT_STAGE: u32 = 0x0665_32dd;
/// LAW::GET_WANTED_SCORE (ped 2) -> i32: the wanted state's score (+0x5f28,
/// beside the level at +0x5f2c; the title's own read). Logged with the level:
/// runs 767 and 776 showed a red star and a red map after a clear while the
/// level read 0.
const GET_WANTED_SCORE: Addr = Addr(0x3e8_8620);
/// LAW::_GET_WANTED_INCIDENT_FOR_PED (ped 2, i32, bool) -> incident id, and
/// LAW::_DISCARD_CRIMES_OF_PED (ped 2) [vise: estimate low]: the red star and
/// red map that stay after a clear (runs 767, 776) may be an open incident;
/// LARP_BRIBES_DISCARD=1 discards his crimes after a paid clear (a test).
const INCIDENT_FOR_PED: Addr = Addr(0x3e8_8160);
/// The test switch's patrol car theft (LARP_BRIBES_STEAL): the entity's
/// heading, speed and place.
const GET_HEADING: Addr = Addr(0x3c0_9ed0);
const SET_HEADING: Addr = Addr(0x3c1_3b80);
const SPEED: Addr = Addr(0x3c0_a900);
const SET_COORDS: Addr = Addr(0x3c1_3760);
const DISCARD_CRIMES: Addr = Addr(0x3e8_3c20);
/// vise's "wipe all heat and ID" order (design\VISE-UPDATE-2026-12-12.md 2, lead
/// 5), done at every paid clear: LAW::_CLEAR_CRIME_RECORD_FOR_PED (ped, true),
/// _ABSOLVE_PED_CRIMES (ped, 0, handle 0), _ABSOLVE_PED_FROM_WITNESSES (ped,
/// 0, true), _ABSOLVE_PED_RECOGNITION (ped, 0, handle 0), then
/// _END_LAW_RESPONSE_FOR_PED (ped): the owner's play, a level back 1.5 s after
/// a paid clear during a guard fight.
const CLEAR_RECORD: Addr = Addr(0x3e8_2fa0);
const ABSOLVE_CRIMES: Addr = Addr(0x3c0_40e0);
const ABSOLVE_WITNESSES: Addr = Addr(0x3c0_4150);
const ABSOLVE_RECOGNITION: Addr = Addr(0x3c0_41b0);
const END_LAW_RESPONSE: Addr = Addr(0x3e8_24f0);
/// LAW::_SET_WANTED_ACTION_IGNORED_FOR_PED (ped, b): his actions bring no
/// stars; on while a clear's time to get away, the look-away or the road
/// holds (vise sets it each tick on the player).
const ACTION_IGNORED: Addr = Addr(0x3e9_1860);
/// Whether ACTION_IGNORED is on now (set off once when nothing holds).
static IGNORED_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The cruise ship's owner is on the moored ship's decks (shopcruise.rs sets
/// it each tick). The game gives one star for standing on parts of that ship
/// (the pool deck, run 1032; the stairs deck's end, 840); he owns her, so a
/// star that began aboard while he was not wanted is cleared. A level he
/// brought aboard is left alone. (Run 1034 held the game's ignored-action
/// native there: a level of 2 brought aboard was gone 2 s later; taken out.)
static SHIP_HOLD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// His wanted level when the hold began (-1 while it is off).
static SHIP_START: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);

/// shopcruise.rs: he owns the cruise ship and is below decks (true), or not.
pub(crate) fn ship_hold(on: bool) {
    SHIP_HOLD.store(on, std::sync::atomic::Ordering::Relaxed);
}
/// LO_MISSION_DEFAULT_PISTOL.
const PISTOL_LOADOUT: u32 = 0x8db3_5c42;
pub(super) const IN_ANY_VEHICLE: Addr = Addr(0x4bf_5e90);
const VEHICLE_USING: Addr = Addr(0x4bf_5050);

/// Clearing the road to a marker `metres` away: $5,000 and $10 a metre,
/// to the nearest $500, at most $60,000 (the lead's figures; shopconfig's).
pub(crate) fn road_price(metres: f32) -> u32 {
    let raw = cfg::get(K::ROAD_BASE) as f32 + cfg::get(K::ROAD_PER_METRE) as f32 * metres.max(0.0);
    let step = cfg::get(K::ROAD_ROUND) as f32;
    (((raw / step).round() * step) as u32).min(cfg::money(K::ROAD_MOST))
}

/// The marker must be at least this far (shopconfig's), and the line saying so.
fn road_min() -> f32 {
    cfg::get(K::ROAD_MIN_METRES) as f32
}
fn too_close() -> String {
    format!("Your marker is too close. Set it at least {} m away.", cfg::int(K::ROAD_MIN_METRES))
}

/// "1.2 km" or "640 m".
fn distance_text(metres: f32) -> String {
    if metres >= 1000.0 { format!("{:.1} km", metres / 1000.0) } else { format!("{:.0} m", metres) }
}
/// The look-away's price and length (shopconfig's).
pub(crate) fn look_price() -> u32 {
    cfg::money(K::LOOK_PRICE)
}
fn look_minutes_set() -> u64 {
    cfg::int(K::LOOK_MINUTES) as u64
}

/// Clearing `stars`: $5,000 for one, doubling a star (shopconfig's first
/// star and step).
pub(crate) fn clear_price(stars: i32) -> u32 {
    let step = cfg::get(K::CLEAR_STEP_PERCENT) / 100.0;
    if stars <= 0 { 0 } else { (cfg::get(K::CLEAR_FIRST_STAR) * step.powi(stars.min(6) - 1)).round().min(1e9) as u32 }
}

/// "double", "the same", "three times as much", "50 % more": each star
/// more against the one before.
fn step_text() -> String {
    match cfg::int(K::CLEAR_STEP_PERCENT) {
        100 => "the same".into(),
        200 => "double".into(),
        s if s % 100 == 0 => format!("{} times as much", cfg::word(s / 100)),
        s => format!("{} % more", s - 100),
    }
}

pub(crate) fn is_ours(key: u32) -> bool {
    key == CLEAR || key == LOOK || key == ROAD
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Job {
    Clear { stars: i32, price: u32 },
    Look,
    Road { price: u32 },
}

#[path = "shopairport.rs"]
mod airport;

struct State {
    airport: airport::Pass,
    started: Instant,
    /// The wanted level and the title's objective, as last read.
    stars: i32,
    objective: bool,
    asked: Option<u32>,
    job: Option<(u64, Job)>,
    /// The look-away: when it ends, and the ceiling to put back.
    look: Option<(Instant, i32)>,
    lines: Vec<String>,
    line: Option<(String, Instant)>,
    asks: Vec<(String, u64, bool)>,
    raises: Vec<(i32, u64, bool)>,
    hook_at: u64,
    /// After a paid clear, GRACE_SECS to get away: until then the ceiling is
    /// 0, the police ignore him and a level coming back is cleared (run 767:
    /// a forced level came back 10 s on; the owner's play 19:23: during his
    /// guards' fight 2 stars came back 1.5 s after a paid clear, then 3).
    /// The ceiling to put back (-1: the look-away's or the road's to keep).
    grace: Option<(Instant, i32)>,
    /// The map marker and its flat distance, as last read.
    waypoint: Option<[f32; 3]>,
    distance: f32,
    /// The road kept clear: until, to where, the ceiling to put back, the
    /// vehicles taken away, the next sweep.
    road: Option<(Instant, [f32; 3], i32)>,
    removed: u32,
    sweep_at: Instant,
    last_sweep: Option<Point>,
    recent_road: Vec<Point>,
    reserve_phase: u8,
    marks: Vec<(String, u64, bool)>,
    probes: Vec<(String, u64, bool)>,
    arms: Vec<(String, u64, bool)>,
    score: i32,
    incident: i32,
    steals: Vec<(String, u64, bool)>,
    steal_next: u64,
}

impl State {
    fn new() -> Self {
        let parse = |name: &str| -> Vec<(String, u64)> {
            super::switch(name).map_or_else(Vec::new, |v| {
                v.split('|').filter_map(|p| p.split_once('@').and_then(|(a, t)| Some((a.trim().to_owned(), (t.trim().trim_start_matches('w').parse::<f64>().ok()? * 1000.0) as u64)))).collect()
            })
        };
        State {
            airport: airport::Pass::default(),
            started: Instant::now(),
            stars: 0,
            objective: false,
            asked: None,
            job: None,
            look: None,
            lines: Vec::new(),
            line: None,
            asks: parse("LARP_BRIBES_ASK").into_iter().map(|(a, t)| (a, t, false)).collect(),
            raises: parse("LARP_BRIBES_WANTED").into_iter().filter_map(|(a, t)| Some((a.parse().ok()?, t, false))).collect(),
            hook_at: 0,
            grace: None,
            waypoint: None,
            distance: 0.0,
            road: None,
            removed: 0,
            sweep_at: Instant::now(),
            last_sweep: None,
            recent_road: Vec::new(),
            reserve_phase: 0,
            marks: parse("LARP_BRIBES_WAYPOINT").into_iter().map(|(a, t)| (a, t, false)).collect(),
            probes: parse("LARP_BRIBES_PROBE").into_iter().map(|(a, t)| (a, t, false)).collect(),
            arms: parse("LARP_BRIBES_ARM").into_iter().map(|(a, t)| (a, t, false)).collect(),
            score: 0,
            incident: 0,
            steals: parse("LARP_BRIBES_STEAL").into_iter().map(|(a, t)| (a, t, false)).collect(),
            steal_next: 0,
        }
    }
    fn ms(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }
    fn say(&mut self, line: String) {
        tracing::info!("bribes: line: {line}");
        menu::status(line.clone());
        self.lines.push(line);
    }
    fn look_minutes() -> u64 {
        super::switch("LARP_BRIBES_MINUTES").and_then(|v| v.trim().parse().ok()).unwrap_or_else(look_minutes_set)
    }
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

/// The rows for the catalogue.
pub(crate) fn rows() -> Vec<menu::Entry> {
    vec![
        menu::Entry { key: CLEAR, name: "  Clear wanted level".to_owned() },
        menu::Entry { key: LOOK, name: "  Police look away".to_owned() },
        menu::Entry { key: ROAD, name: "  Clear the road".to_owned() },
    ]
}

/// The phone's name and text for row `key`.
pub(crate) fn detail(key: u32) -> Option<(String, String)> {
    match key {
        CLEAR => Some(("Clear wanted level".to_owned(), format!("Your wanted level is withdrawn, and the police leave you alone for {}. The fee is {} for one star, {} for each star more.", cfg::count(grace_secs() as i64, "second", "seconds"), money(i64::from(clear_price(1))), step_text()))),
        LOOK => Some(("Police look away".to_owned(), format!("For {} the police are otherwise engaged: they ignore you and you cannot become wanted. Not available while you are wanted.", cfg::count(look_minutes_set() as i64, "minute", "minutes")))),
        ROAD => Some(("Clear the road".to_owned(), format!("Traffic is kept off the road to your map marker, and the police ignore you until you arrive. The fee is {} plus {} a metre, at most {}.", money(cfg::int(K::ROAD_BASE)), money(cfg::int(K::ROAD_PER_METRE)), money(cfg::int(K::ROAD_MOST))))),
        _ => None,
    }
}

/// The rows' live state: the price for the stars now, the time left.
pub(crate) fn live() -> Vec<(u32, menu::Live)> {
    let Ok(g) = STATE.try_lock() else { return Vec::new() };
    let Some(s) = g.as_ref() else {
        return vec![(CLEAR, menu::Live { button: Some("Clear wanted level".into()), disabled: true, tag: Some("Loading".into()), ..Default::default() })];
    };
    // A row that cannot be bought now: its button disabled with a short tag
    // and the reason as a line (the phone shows a disabled button only with
    // a tag: run 767's "You are not wanted." did not show).
    let off = |button: &str, tag: &str, why: &str, price: Option<u32>| menu::Live {
        button: Some(button.into()),
        tag: Some(tag.into()),
        disabled: true,
        lines: vec![why.to_owned()],
        price: price.map(|p| money(i64::from(p))),
        ..Default::default()
    };
    let stars_line = |n: i32| {
        if n <= 0 {
            larp_i18n::tr("Wanted level: none.")
        } else {
            larp_i18n::tr_n("Wanted level: 1 star.", "Wanted level: {0} stars.", n as u64, &[])
        }
    };
    let clear = if s.stars <= 0 {
        off("Clear wanted level", "Not wanted", "You are not wanted.", Some(clear_price(1)))
    } else if s.objective {
        off("Clear wanted level", "Not now", "Not during a mission.", Some(clear_price(s.stars)))
    } else {
        let p = clear_price(s.stars);
        menu::Live { button: Some(larp_i18n::tr_args("Pay {0}", &[&money(i64::from(p))])), price: Some(money(i64::from(p))), lines: vec![stars_line(s.stars)], ..Default::default() }
    };
    let look = match s.look {
        Some((end, _)) => {
            let left = end.saturating_duration_since(Instant::now()).as_secs();
            menu::Live { button: Some("Police look away".into()), price: Some(money(i64::from(look_price()))), disabled: true, tag: Some("Active".into()), lines: vec![larp_i18n::tr_args("Time left: {0}:{1}.", &[&(left / 60).to_string(), &format!("{:02}", left % 60)])], ..Default::default() }
        }
        None if s.stars > 0 => off("Police look away", "Wanted", "Clear your wanted level first.", Some(look_price())),
        None if s.road.is_some() => off("Police look away", "Not now", "The road is already clear: the police ignore you.", Some(look_price())),
        None if s.objective => off("Police look away", "Not now", "Not during a mission.", Some(look_price())),
        None => menu::Live { button: Some(larp_i18n::tr_args("Pay {0}", &[&money(i64::from(look_price()))])), price: Some(money(i64::from(look_price()))), ..Default::default() },
    };
    let price = road_price(s.distance);
    let to_marker = larp_i18n::tr_args("To your marker: {0}.", &[&distance_text(s.distance)]);
    let road = match (s.road, s.waypoint) {
        (Some((end, _, _)), _) => {
            let left = end.saturating_duration_since(Instant::now()).as_secs();
            menu::Live { button: Some("Clear the road".into()), disabled: true, tag: Some("Active".into()), lines: vec![larp_i18n::tr_args("Time left: {0}:{1}.", &[&(left / 60).to_string(), &format!("{:02}", left % 60)]), to_marker], ..Default::default() }
        }
        (None, None) => off("Clear the road", "No marker", "Set a waypoint on the map first.", None),
        (None, Some(_)) if s.distance < road_min() => off("Clear the road", "Too close", &too_close(), None),
        (None, Some(_)) if s.stars > 0 => off("Clear the road", "Wanted", "Clear your wanted level first.", Some(price)),
        (None, Some(_)) if s.look.is_some() => off("Clear the road", "Not now", "The police are already looking away.", Some(price)),
        (None, Some(_)) if s.objective => off("Clear the road", "Not now", "Not during a mission.", Some(price)),
        (None, Some(_)) => menu::Live { button: Some(larp_i18n::tr_args("Pay {0}", &[&money(i64::from(price))])), price: Some(money(i64::from(price))), lines: vec![to_marker], ..Default::default() },
    };
    vec![(CLEAR, clear), (LOOK, look), (ROAD, road)]
}

/// A row's button pressed (the phone): handled on the next tick.
pub(crate) fn ask(key: u32) {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let s = g.get_or_insert_with(State::new);
    if !crate::modsave::ready() {
        menu::status("Nothing done. Wait until the game has loaded.");
        return;
    }
    s.asked = Some(key);
}

/// On the shop's hook (the title's script thread, inside a native call):
/// the wanted level read, asks and charges settled, the look-away kept and
/// ended, its lines shown.
pub(crate) fn tick(image: usize, original: usize) {
    if image == 0 || original == 0 {
        return;
    }
    let Ok(mut g) = STATE.try_lock() else { return };
    let s = g.get_or_insert_with(State::new);
    let now = s.ms();
    if now < s.hook_at {
        return;
    }
    // (While the road is kept, every call: the density multipliers hold for a frame.)
    s.hook_at = now + if s.job.is_some() || s.road.is_some() { 1 } else { 100 };
    if s.line.as_ref().is_some_and(|l| l.1.elapsed() >= Duration::from_secs(6)) {
        s.line = None;
    }
    if s.line.is_none() && !s.lines.is_empty() {
        s.line = Some((s.lines.remove(0), Instant::now()));
    }
    crate::shopprompt::offer(Source::Bribes, s.line.as_ref().map(|l| (0.0, l.0.clone())));
    if !crate::modsave::ready() || menu::world_ms().is_none() {
        return;
    }
    // SAFETY: on the hook's script thread inside a native call, throughout.
    unsafe {
        let me = call(original, &[]);
        if me[0] == 0 && me[1] == 0 {
            return;
        }
        let stars = call(image + GET_WANTED, &[me[0], me[1]])[0] as u32 as i32;
        let score = call(image + GET_WANTED_SCORE, &[me[0], me[1]])[0] as u32 as i32;
        let incident = call(image + INCIDENT_FOR_PED, &[me[0], me[1], 0, 0])[0] as u32 as i32;
        if stars != s.stars || score != s.score || incident != s.incident {
            tracing::info!("bribes: wanted level {} -> {stars}, score {} -> {score}, incident {} -> {incident}{}", s.stars, s.score, s.incident, if s.look.is_some() { " (the police look away)" } else if s.road.is_some() { " (the road is clear)" } else { "" });
        }
        s.score = score;
        s.incident = incident;
        s.stars = stars;
        s.objective = crate::shophud::title_objective_shows(image);
        // The map marker and its distance.
        let pos = unplace(&call(image + GET_COORDS, &[me[0], me[1], 1]));
        s.airport.update(image, [me[0], me[1]], pos, stars, score, incident, s.objective);
        s.waypoint = if call(image + IS_WAYPOINT, &[])[0] & 0xff != 0 {
            let w = call(image + WAYPOINT_COORDS, &[]);
            let to = [w[0] as u32, (w[0] >> 32) as u32, w[1] as u32].map(f32::from_bits);
            to.iter().all(|c| c.is_finite() && c.abs() < 1.0e6).then_some(to)
        } else {
            None
        };
        s.distance = s.waypoint.map_or(0.0, |w| ((w[0] - pos[0]).powi(2) + (w[1] - pos[1]).powi(2)).sqrt());
        if let Some(n) = s.marks.iter().position(|m| !m.2 && crate::shopgoto::due(m.1, now)) {
            s.marks[n].2 = true;
            let v: Vec<f32> = s.marks[n].0.split(',').filter_map(|t| t.trim().parse().ok()).collect();
            if v.len() >= 2 {
                let f = |x: f32| u64::from(x.to_bits());
                call(image + SET_WAYPOINT, &[f(v[0]), f(v[1]), f(v.get(2).copied().unwrap_or(0.0)), 0]);
                tracing::info!("bribes test: a waypoint asked at ({:.1} {:.1}); active {}", v[0], v[1], call(image + IS_WAYPOINT, &[])[0] & 0xff != 0);
            }
        }
        // LARP_BRIBES_ARM=pistol@w<s>: the player given a pistol, drawn (a
        // test's real offence: shots near the police).
        if let Some(n) = s.arms.iter().position(|m| !m.2 && crate::shopgoto::due(m.1, now)) {
            s.arms[n].2 = true;
            call(image + GIVE_LOADOUT, &[me[0], me[1], u64::from(PISTOL_LOADOUT), u64::from(LOADOUT_STAGE)]);
            let best = call(image + BEST_WEAPON, &[me[0], me[1], 0, 1])[0] as u32;
            call(image + SET_WEAPON, &[me[0], me[1], u64::from(best), 1, 0, 0, 0, 4]);
            tracing::info!("bribes test: the player given a pistol (best weapon {best:08x}) and it drawn");
        }
        // LARP_BRIBES_STEAL=car@w<s>: he is put at the driver's door of the
        // nearest law vehicle standing still, facing it; the run's input
        // presses Y (a patrol car taken: a crime the police cannot miss).
        // (Run 785: the one law vehicle near was driving: looked for every 2 s
        // for a minute; then Y pressed through the live input file.)
        if now >= s.steal_next {
            if let Some(n) = s.steals.iter().position(|m| !m.2 && crate::shopgoto::due(m.1, now)) {
                let done = to_patrol_car(image, [me[0], me[1]], pos);
                if done || now > s.steals[n].1.saturating_add(60_000) {
                    s.steals[n].2 = true;
                } else {
                    s.steal_next = now + 2000;
                }
            }
        }
        // LARP_BRIBES_PROBE=route@w<s>: the marker, its side roads, the
        // vehicles near (part b's reading).
        if let Some(n) = s.probes.iter().position(|m| !m.2 && crate::shopgoto::due(m.1, now)) {
            s.probes[n].2 = true;
            probe(image, pos, s.waypoint);
        }
        // The road: kept, or ended.
        if let Some((end, to, ceiling)) = s.road {
            let arrived = ((to[0] - pos[0]).powi(2) + (to[1] - pos[1]).powi(2)).sqrt() < 40.0;
            let gone = s.waypoint.is_none();
            if arrived || gone || Instant::now() >= end {
                call(image + POLICE_IGNORE, &[me[0], me[1], 0]);
                call(image + SET_MAX_WANTED, &[ceiling as u32 as u64]);
                s.road = None;
                BLOCKS.lock().unwrap_or_else(|e| e.into_inner()).active = false;
                tracing::info!("bribes: the road open again ({}); {} vehicles taken away; the wanted ceiling back to {ceiling}", if arrived { "arrived" } else if gone { "the marker removed" } else { "time" }, s.removed);
                s.say("The road is open again.".to_owned());
            } else {
                let zero = u64::from(0f32.to_bits());
                call(image + VEHICLE_DENSITY, &[zero]);
                call(image + RANDOM_VEHICLE_DENSITY, &[zero]);
                call(image + SET_MAX_WANTED, &[0]);
                call(image + POLICE_IGNORE, &[me[0], me[1], 1]);
                if s.stars > 0 {
                    clear(image, [me[0], me[1]]);
                    s.stars = 0;
                }
                if Instant::now() >= s.sweep_at {
                    s.sweep_at = Instant::now() + Duration::from_millis(500);
                    let previous = s.last_sweep.replace(pos);
                    s.reserve_phase = if previous.is_some_and(|last| flat(last, pos) < 2.) {
                        (s.reserve_phase + 1) % 16
                    } else { 0 };
                    record_road(&mut s.recent_road, pos);
                    s.removed += sweep(image, [me[0], me[1]], pos, to, previous, s.reserve_phase, &s.recent_road);
                }
            }
        }
        // Test switches.
        if let Some(n) = s.raises.iter().position(|r| !r.2 && crate::shopgoto::due(r.1, now)) {
            s.raises[n].2 = true;
            let stars = s.raises[n].0;
            // The stock story ceiling can clamp a request for six to five.
            // Only the disposable PandaMed drill may lift it for this process.
            if stars == 6
                && super::switch("LARP_TEST_DND").as_deref() == Some("1")
                && super::switch("LARP_MED_TEST_AT").as_deref() == Some("30")
                && super::switch("LARP_BRIBES_WANTED").as_deref() == Some("6@w22")
                && super::switch("LARP_INPUT_LIVE").is_some_and(|s|
                    std::path::Path::new(&s).is_absolute()
                    && s.contains(r"\vodka-test\vk-services-pandamed-") && s.ends_with(r"\live.txt"))
                && image + GET_MAX_WANTED != 0 && image + SET_MAX_WANTED != 0
            {
                let old = call(image + GET_MAX_WANTED, &[])[0] as i32;
                call(image + SET_MAX_WANTED, &[6]);
                let observed = call(image + GET_MAX_WANTED, &[])[0] as i32;
                tracing::info!("PandaMed drill: wanted ceiling {old} -> {observed} (asked 6)");
            }
            call(image + SET_WANTED, &[me[0], me[1], stars as u32 as u64]);
            tracing::info!("bribes test: wanted level {} -> {} (asked {stars})", s.stars, call(image + GET_WANTED, &[me[0], me[1]])[0] as u32 as i32);
        }
        // ("clear+": asked once he is wanted, up to 90 s on; run 774: the
        // police's own star came 24 s after the shots, when they arrived.)
        let stars_now = s.stars;
        if let Some(n) = s.asks.iter().position(|a| !a.2 && crate::shopgoto::due(a.1, now) && !(a.0.ends_with('+') && stars_now <= 0 && now < a.1.saturating_add(90_000))) {
            s.asks[n].2 = true;
            // (Run 771: "road" was taken for the look-away.)
            let key = match s.asks[n].0.trim_end_matches('+') {
                "clear" => CLEAR,
                "road" => ROAD,
                _ => LOOK,
            };
            tracing::info!("bribes test: {} asked as the phone would", s.asks[n].0);
            menu::ask(key);
        }
        // The clear's time to get away: kept every tick, ended on time.
        if let Some((end, ceiling)) = s.grace {
            let other = s.look.is_some() || s.road.is_some();
            if Instant::now() >= end {
                s.grace = None;
                if ceiling >= 0 && !other {
                    call(image + SET_MAX_WANTED, &[ceiling as u32 as u64]);
                    call(image + POLICE_IGNORE, &[me[0], me[1], 0]);
                    tracing::info!("bribes: the clear's {} s to get away over; the wanted ceiling back to {ceiling} (reads {})", grace_secs(), call(image + GET_MAX_WANTED, &[])[0] as u32 as i32);
                }
            } else {
                if !other {
                    call(image + SET_MAX_WANTED, &[0]);
                    call(image + POLICE_IGNORE, &[me[0], me[1], 1]);
                }
                if s.stars > 0 {
                    clear(image, [me[0], me[1]]);
                    tracing::info!("bribes: a wanted level of {} back after the clear: cleared again", s.stars);
                    s.stars = 0;
                }
            }
        }
        // On his own cruise ship's decks: a star that began aboard while he
        // was not wanted is cleared (the game's off-limits parts); a level he
        // brought stays.
        let ship = SHIP_HOLD.load(std::sync::atomic::Ordering::Relaxed);
        let start = SHIP_START.load(std::sync::atomic::Ordering::Relaxed);
        if ship && start < 0 {
            SHIP_START.store(s.stars, std::sync::atomic::Ordering::Relaxed);
            tracing::info!("bribes: on his cruise ship's decks (wanted level {})", s.stars);
        } else if ship && start == 0 && s.stars > 0 {
            clear(image, [me[0], me[1]]);
            tracing::info!("bribes: a wanted level of {} that began on his cruise ship's decks cleared (score {})", s.stars, s.score);
            s.stars = 0;
        } else if !ship && start >= 0 {
            SHIP_START.store(-1, std::sync::atomic::Ordering::Relaxed);
            tracing::info!("bribes: off his cruise ship's decks (wanted level {})", s.stars);
        }
        // His actions bring no stars while the clear's time, the look-away or
        // the road holds.
        let hold = s.grace.is_some() || s.look.is_some() || s.road.is_some();
        if hold {
            call(image + ACTION_IGNORED, &[me[0], me[1], 1]);
            IGNORED_ON.store(true, std::sync::atomic::Ordering::Relaxed);
        } else if IGNORED_ON.swap(false, std::sync::atomic::Ordering::Relaxed) {
            call(image + ACTION_IGNORED, &[me[0], me[1], 0]);
            tracing::info!("bribes: his actions count again");
        }
        // The look-away: kept every tick, ended on time.
        if let Some((end, ceiling)) = s.look {
            if Instant::now() >= end {
                call(image + POLICE_IGNORE, &[me[0], me[1], 0]);
                call(image + SET_MAX_WANTED, &[ceiling as u32 as u64]);
                s.look = None;
                tracing::info!("bribes: the look-away ended; the wanted ceiling back to {ceiling} (reads {})", call(image + GET_MAX_WANTED, &[])[0] as u32 as i32);
                s.say("The police are watching again.".to_owned());
            } else {
                call(image + SET_MAX_WANTED, &[0]);
                call(image + POLICE_IGNORE, &[me[0], me[1], 1]);
                if s.stars > 0 {
                    clear(image, [me[0], me[1]]);
                    tracing::info!("bribes: a wanted level of {} cleared during the look-away", s.stars);
                    s.stars = 0;
                }
            }
        }
        // A charge settled.
        if let Some((ticket, job)) = s.job {
            let Some(o) = crate::shopmoney::take(ticket) else { return };
            s.job = None;
            if !o.charged() {
                tracing::warn!("bribes: {job:?} not paid: {o:?}");
                menu::status_args("Not paid: {0}. Nothing was taken.", &[&o.why()]);
                return;
            }
            match job {
                Job::Clear { stars, price } => {
                    clear(image, [me[0], me[1]]);
                    start_grace(image, [me[0], me[1]], s);
                    let after = call(image + GET_WANTED, &[me[0], me[1]])[0] as u32 as i32;
                    tracing::info!("bribes: paid {} to clear {stars} stars: cash {} -> {}; wanted level now {after}", money(i64::from(price)), money(o.before), money(o.after));
                    s.say(format!("Paid {}. Your wanted level is cleared.", money(i64::from(price))));
                }
                Job::Look => {
                    start_look(image, [me[0], me[1]], s);
                    tracing::info!("bribes: paid {} for the look-away: cash {} -> {}", money(i64::from(look_price())), money(o.before), money(o.after));
                }
                Job::Road { price } => {
                    tracing::info!("bribes: paid {} to clear the road ({:.0} m to the marker): cash {} -> {}", money(i64::from(price)), s.distance, money(o.before), money(o.after));
                    start_road(image, [me[0], me[1]], s);
                }
            }
            return;
        }
        // An ask.
        let Some(key) = s.asked.take() else { return };
        let refuse = |why: &str| {
            tracing::info!("bribes: {key:#x} refused: {why}");
            menu::status(why.to_owned());
        };
        if s.objective {
            refuse("Not during a mission.");
            return;
        }
        let job = match key {
            CLEAR if s.stars <= 0 => {
                refuse("You are not wanted.");
                return;
            }
            CLEAR => Job::Clear { stars: s.stars, price: clear_price(s.stars) },
            ROAD if s.road.is_some() => {
                refuse("The road is already clear.");
                return;
            }
            ROAD if s.waypoint.is_none() => {
                refuse("Set a waypoint on the map first.");
                return;
            }
            ROAD if s.distance < road_min() => {
                refuse(&too_close());
                return;
            }
            ROAD if s.stars > 0 => {
                refuse("Clear your wanted level first.");
                return;
            }
            ROAD if s.look.is_some() => {
                refuse("The police are already looking away.");
                return;
            }
            ROAD => Job::Road { price: road_price(s.distance) },
            LOOK if s.road.is_some() => {
                refuse("The road is already clear.");
                return;
            }
            LOOK if s.look.is_some() => {
                refuse("The police are already looking away.");
                return;
            }
            LOOK if s.stars > 0 => {
                refuse("Clear your wanted level first.");
                return;
            }
            _ => Job::Look,
        };
        let price = match job {
            Job::Clear { price, .. } | Job::Road { price } => price,
            Job::Look => look_price(),
        };
        if menu::free() {
            match job {
                Job::Clear { .. } => {
                    clear(image, [me[0], me[1]]);
                    start_grace(image, [me[0], me[1]], s);
                    s.say("Your wanted level is cleared.".to_owned());
                }
                Job::Look => start_look(image, [me[0], me[1]], s),
                Job::Road { .. } => start_road(image, [me[0], me[1]], s),
            }
            return;
        }
        let inventory = call(image + INVENTORY_ID_FROM_PED, &[me[0], me[1]])[0] as u32;
        match crate::shopmoney::start(image, inventory, Ask::Charge(price), "a bribe") {
            Ok(ticket) => s.job = Some((ticket, job)),
            Err(why) => menu::status_args("Not paid. {0}", &[&why]),
        }
    }
}

/// The wanted level gone: set to 0 (the pending level too; CptnTrainer's clear
/// sets the level before the clear), then CLEAR_PLAYER_WANTED_LEVEL.
///
/// # Safety
/// As `call`, on the hook's script thread.
unsafe fn clear(image: usize, me: [u64; 2]) {
    // SAFETY: by contract.
    unsafe {
        call(image + SET_WANTED, &[me[0], me[1], 0]);
        call(image + CLEAR_WANTED, &[me[0], me[1]]);
        let before = (call(image + GET_WANTED_SCORE, &[me[0], me[1]])[0] as u32 as i32, call(image + INCIDENT_FOR_PED, &[me[0], me[1], 0, 0])[0] as u32 as i32);
        call(image + CLEAR_RECORD, &[me[0], me[1], 1]);
        call(image + ABSOLVE_CRIMES, &[me[0], me[1], 0, 0, 0]);
        call(image + ABSOLVE_WITNESSES, &[me[0], me[1], 0, 1]);
        call(image + ABSOLVE_RECOGNITION, &[me[0], me[1], 0, 0, 0]);
        call(image + END_LAW_RESPONSE, &[me[0], me[1]]);
        tracing::info!(
            "bribes: his record wiped (crimes, witnesses, recognition, the law's response): score {} -> {}, incident {} -> {}",
            before.0,
            call(image + GET_WANTED_SCORE, &[me[0], me[1]])[0] as u32 as i32,
            before.1,
            call(image + INCIDENT_FOR_PED, &[me[0], me[1], 0, 0])[0] as u32 as i32
        );
        if super::switch("LARP_BRIBES_DISCARD").as_deref() == Some("1") {
            call(image + DISCARD_CRIMES, &[me[0], me[1]]);
            tracing::info!("bribes test: his crimes discarded; incident now {}", call(image + INCIDENT_FOR_PED, &[me[0], me[1], 0, 0])[0] as u32 as i32);
        }
    }
}

/// The road kept clear begins: the ceiling kept, then 0; the time allowed:
/// the distance at 10 m/s and a minute, 10 minutes at most.
///
/// # Safety
/// As `call`, on the hook's script thread.
unsafe fn start_road(image: usize, me: [u64; 2], s: &mut State) {
    let Some(to) = s.waypoint else { return };
    // SAFETY: by contract.
    unsafe {
        let ceiling = take_grace_ceiling(s).unwrap_or_else(|| call(image + GET_MAX_WANTED, &[])[0] as u32 as i32);
        call(image + SET_MAX_WANTED, &[0]);
        call(image + POLICE_IGNORE, &[me[0], me[1], 1]);
        let secs = ((s.distance / cfg::get(K::ROAD_TIME_SPEED) as f32) as u64 + cfg::int(K::ROAD_TIME_SECONDS) as u64).min(cfg::int(K::ROAD_TIME_MOST) as u64 * 60);
        s.road = Some((Instant::now() + Duration::from_secs(secs), to, ceiling));
        s.removed = 0;
        s.sweep_at = Instant::now();
        s.last_sweep = None;
        s.recent_road.clear();
        let pos = unplace(&call(image + GET_COORDS, &[me[0], me[1], 1]));
        // (LARP_BRIBES_ROAD_MODEL=lowline: a test of the lowline's presets.)
        let model = match super::switch("LARP_BRIBES_ROAD_MODEL").as_deref() {
            Some("lowline") => LOWLINE,
            // (The law models seen, in turn per car: decided at each make.)
            Some("law") => 1,
            _ => RIOT,
        };
        if model == LOWLINE {
            learn_police_items(image, pos);
        }
        let borrowed = if model == RIOT || model == 1 { patrol_cars_near(image, pos) } else { Vec::new() };
        let mut b = BLOCKS.lock().unwrap_or_else(|e| e.into_inner());
        // Only publish a plan after the first real survey.
        b.plan = None;
        b.view = None;
        b.report = None;
        b.borrowed = borrowed;
        b.model = model;
        b.active = true;
        tracing::info!("bribes: the road to ({:.0} {:.0}) kept clear for up to {secs} s ({:.0} m); the wanted ceiling was {ceiling}", to[0], to[1], s.distance);
        s.say("The road to your marker is clear.".to_owned());
    }
}

// Refresh the next few junctions on the existing 500 ms traffic sweep.
// Keep the budget local even if the marker is on the other side of the map.
const AHEAD: f32 = 760.;
const LANE: f32 = 14.;
const VAN_CLEARANCE: f32 = LANE + 2.;
const VIEW_DISTANCE: f32 = 375.;
const JUNCTION_SIDE: f32 = 52.;
const HAZARD_DISTANCE: f32 = 90.;

fn flat(a: Point, b: Point) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn between(a: Point, b: Point, t: f32) -> Point {
    std::array::from_fn(|i| a[i] + t * (b[i] - a[i]))
}

// Reserve probes reach 288 m behind the car. Keep the last 320 m of bends
// at the existing sweep cadence, without aging the path while stopped.
fn record_road(road: &mut Vec<Point>, pos: Point) {
    if !pos.into_iter().all(f32::is_finite) {
        road.clear();
        return;
    }
    if let Some(&last) = road.last() {
        let step = flat(last, pos);
        if step > 80. || (step < 2. && (last[2] - pos[2]).abs() > 5.) {
            road.clear(); // No imaginary road across a teleport or floor change.
        } else if step < 2. {
            return;
        }
    }
    road.push(pos);
    let mut length = 0.;
    for i in (1..road.len()).rev() {
        length += flat(road[i - 1], road[i]);
        if length >= 320. {
            road.drain(..i - 1);
            break;
        }
    }
}

// The slot-point reader crashed on an active player waypoint in 221856.
// Survey the driver's actual direction, even when a bend takes us away
// from the marker. Use the marker only when stationary without a vehicle.
fn drive_path(pos: Point, to: Point, previous: Option<Point>, heading: Option<f32>) -> Vec<Point> {
    let distance = flat(pos, to);
    let direction = if let Some(p) = previous.filter(|&p| (2.0..=80.).contains(&flat(p, pos))) {
        (p[0] - pos[0]).atan2(pos[1] - p[1])
    } else {
        heading.filter(|h| h.is_finite()).unwrap_or_else(|| (pos[0] - to[0]).atan2(to[1] - pos[1]))
    };
    let (s, c) = direction.sin_cos();
    let length = distance.min(AHEAD);
    vec![pos, [pos[0] - s * length, pos[1] + c * length, pos[2]]]
}

// Gameplay camera yaw is independent of the car, especially when looking
// sideways or back. Protect a wider arc than the camera plus a near zone
// all around the player. Keep a margin for the half-second survey period.
#[derive(Clone, Copy)]
struct View {
    eye: Point,
    camera: Option<f32>,
    vehicle: Option<f32>,
    moving: bool,
}

impl View {
    fn protected(self, at: Point) -> bool {
        if !at.into_iter().all(f32::is_finite) || !self.eye.into_iter().all(f32::is_finite) { return true; }
        let d = flat(self.eye, at);
        if d < 100. { return true; }
        if d > VIEW_DISTANCE { return false; }
        let Some(yaw) = self.camera else { return true };
        let (s, c) = yaw.sin_cos();
        (at[1] - self.eye[1]) * c - (at[0] - self.eye[0]) * s >= 0.12 * d
    }

    fn in_lane(self, at: Point, margin: f32) -> bool {
        let Some(yaw) = self.vehicle else { return false };
        let (s, c) = yaw.sin_cos();
        let (dx, dy) = (at[0] - self.eye[0], at[1] - self.eye[1]);
        dy * c - dx * s > 0. && (dx * c + dy * s).abs() < margin
    }

    fn facing_away(self, marker: Point) -> bool {
        self.vehicle.is_some_and(|yaw| {
            let (s, c) = yaw.sin_cos();
            (marker[1] - self.eye[1]) * c - (marker[0] - self.eye[0]) * s < 0.
        })
    }

    // Mid-turn the nose can face the marker before the driver has even
    // crossed the return lane. Keep the departure buffer until we make
    // progress past the closest point on the recent road.
    fn returning(self, marker: Point, recent: &[Point]) -> bool {
        self.facing_away(marker) || (self.vehicle.is_some() && {
            let left = flat(self.eye, marker);
            recent.iter().any(|&at| flat(at, marker) + VAN_CLEARANCE < left)
        })
    }

    // A freeway can curve by several lanes before a patrol even streams
    // into view. Allow room for merges and turns along *both* the driven
    // path and the nose of the vehicle (which can differ during a turn).
    fn approach(self, at: Point, yaw: f32) -> bool {
        let (s, c) = yaw.sin_cos();
        let (dx, dy) = (at[0] - self.eye[0], at[1] - self.eye[1]);
        let forward = dy * c - dx * s;
        forward > 0. && (dx * c + dy * s).abs() < 45f32.max(forward * 0.36)
    }

    fn audit(self, event: &str, spot: Spot, n: u8) {
        static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if !*ENABLED.get_or_init(|| super::switch("LARP_BRIBES_ASK").is_some()) {
            return;
        }
        let ([x, y, z], _, [u, v, w, _]) = spot;
        let [a, b, c] = self.eye;
        let yaw = self.camera.map_or_else(|| "none".to_string(), |h| format!("{h:.5}"));
        tracing::info!("bribes: view {event} car ({x:.2} {y:.2} {z:.2}) officer ({u:.2} {v:.2} {w:.2}) eye ({a:.2} {b:.2} {c:.2}) yaw {yaw} unseen {n}");
    }

    fn guarding(self, spot: Spot) {
        self.audit("place", spot, 0);
        let [x, y, z] = spot.0;
        let [a, b, c] = self.eye;
        tracing::info!("bribes: guarding ({x:.2} {y:.2} {z:.2}) from ({a:.2} {b:.2} {c:.2})");
    }

    // Also used for late async results and an officer who lost his car.
    // For an orphan, repeat the one live location in both audit fields.
    // Substituting the original post can mask a visible, displaced officer.
    fn keep_in_sight(self, car: Option<Point>, officer: Option<Point>) -> bool {
        let Some(at) = car.or(officer) else { return false };
        let foot = officer.unwrap_or(at);
        let keep = self.protected(at) || self.protected(foot);
        let [x, y, z] = foot;
        self.audit(if keep { "handoff" } else { "drop" }, (at, 0., [x, y, z, 0.]), 0);
        keep
    }

    fn can_borrow(self, survey: Self, source: Point) -> bool {
        !self.protected(source) && !survey.protected(source)
    }

    fn can_place(self, spot: Spot) -> bool {
        let (at, _, [x, y, z, _]) = spot;
        !self.protected(at) && !self.protected([x,y,z])
            && self.vehicle.is_none_or(|h| !self.approach(at, h) && !self.approach([x,y,z], h))
    }

    // The merge cone is already 135 m wide at the visibility boundary.
    // A surveyed junction is at most 52 m off the road. Stage its pair
    // beyond that boundary only on a perpendicular, outward-facing arm.
    fn far_arm(self, (at, _, [x, y, _, _]): Spot, yaw: f32, staffed: bool) -> bool {
        let (s, c) = yaw.sin_cos();
        let (dx, dy) = (at[0] - self.eye[0], at[1] - self.eye[1]);
        let side = dx * c + dy * s;
        let outward = ((at[0] - x) * c + (at[1] - y) * s) * side.signum();
        let forward = dy * c - dx * s;
        // A verified cross street can cross the forward cutoff one sweep
        // before reaching the radial camera hold. Allow small steering
        // changes here only for an intact pair already on that street.
        let clear = if staffed {
            forward > 0. && flat(self.eye, at) > VIEW_DISTANCE
                && (32.0..=JUNCTION_SIDE + 20.).contains(&side.abs())
        } else {
            forward > VIEW_DISTANCE && (32.0..=JUNCTION_SIDE).contains(&side.abs())
        };
        clear && (2.6..=3.01).contains(&outward)
    }

    fn can_staff(self, spot: Spot, secondary: bool) -> bool {
        let (at, _, [x, y, z, _]) = spot;
        self.can_place(spot) || (!secondary && !self.protected(at) && !self.protected([x, y, z])
            && self.vehicle.is_some_and(|h| self.far_arm(spot, h, false)))
    }

    // Finish a car already waiting on its officer. Then serve surveyed
    // junctions before unstarted reserves, even when added later.
    fn next_post(self, posts: &[Post], now: u64) -> Option<usize> {
        posts.iter().enumerate()
            .filter(|(_, p)| p.officer == [0; 2] && now >= p.retry && p.missed == 0
                && self.can_staff(p.spot, p.secondary))
            .min_by_key(|(_, p)| (p.car == [0; 2], p.secondary))
            .map(|(index, _)| index)
    }
}

#[derive(Default)]
struct Plan {
    view: Option<View>,
    pending_car: Option<Spot>,
    pending_officer: Option<Spot>,
    reserve_phase: u8,
    path: Vec<Point>,
    recent_road: Vec<Point>,
    facing_away: bool,
    spots: Vec<Spot>,
    primary: usize,
}

impl Plan {
    // Distance from the entire polyline matters. A valid cross street on
    // the first segment can be precisely where the driver turns next.
    fn clearance(&self, at: Point) -> (f32, f32, f32) {
        let mut along = 0.;
        let mut nearest = (f32::INFINITY, 0., 0.);
        for pair in self.path.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let length = flat(a, b);
            if length < 0.01 { continue; }
            let dot = (at[0] - a[0]) * (b[0] - a[0]) + (at[1] - a[1]) * (b[1] - a[1]);
            let t = (dot / (length * length)).clamp(0., 1.);
            let on_road = between(a, b, t);
            let d = flat(at, on_road);
            if d < nearest.0 { nearest = (d, along + length * t, (at[2] - on_road[2]).abs()); }
            along += length;
        }
        nearest
    }

    fn safe(&self, (car, _, officer): Spot, secondary: bool) -> bool {
        let max = if secondary { 440. } else { JUNCTION_SIDE };
        let (offset, ahead, height) = self.clearance(car);
        // Wide reserves should not linger behind the driver or on an overpass.
        (VAN_CLEARANCE..=max).contains(&offset) && height <= 8.
            && (!secondary || ahead > 0. || flat(car, self.path[0]) <= 60. || self.view.is_some_and(|v| {
                let [a,b,..] = self.path[..] else { return false; };
                let d = flat(a,b);
                d > 0. && (car[0]-a[0])*(b[0]-a[0]) + (car[1]-a[1])*(b[1]-a[1]) > -295.*d
                    && flat(v.eye,car) <= max
            }))
            && self.clearance([officer[0], officer[1], officer[2]]).0 >= LANE
    }

    fn approaching(&self, (at, _, [x,y,z,_]): Spot) -> bool {
        let (Some(view), [a,b,..]) = (self.view, self.path.as_slice()) else { return false; };
        let yaw = (a[0]-b[0]).atan2(b[1]-a[1]);
        [at, [x,y,z]].into_iter().any(|p| view.approach(p, yaw)
            || view.vehicle.is_some_and(|h| view.approach(p, h)))
    }

    fn far_junction(&self, spot: Spot, staffed: bool) -> bool {
        let (Some(view), [a,b,..]) = (self.view, self.path.as_slice()) else { return false };
        view.far_arm(spot, (a[0]-b[0]).atan2(b[1]-a[1]), staffed)
            && view.vehicle.is_none_or(|h| view.far_arm(spot, h, staffed))
    }

    fn approach_clear(&self, spot: Spot, secondary: bool) -> bool {
        !self.approaching(spot) || (!secondary && self.far_junction(spot, false))
    }

    // Check new reserves only. Staffed posts still use the visibility hold.
    fn on_return_lane(&self, (car, _, [x, y, z, _]): Spot, secondary: bool) -> bool {
        let [a, b, ..] = self.path[..] else { return false };
        if !secondary { return false; }
        let forward = (car[0]-a[0])*(b[0]-a[0]) + (car[1]-a[1])*(b[1]-a[1]) >= 0.;
        // A short exclusion just shifts new reserves down the same street.
        // Stage them outside the camera range until the U-turn is complete.
        let turn = VIEW_DISTANCE;
        let foot = [x, y, z];
        if self.facing_away && [car, foot].into_iter().any(|p| (p[2]-a[2]).abs() <= 5. && flat(p,a) < turn) {
            return true;
        }
        self.recent_road.windows(2).any(|pair| {
            let (from, to) = (pair[0], pair[1]);
            let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
            // Halfway through a hairpin the old lane can already be ahead
            // of us. Keep checking segments travelled the opposite way.
            if forward && !self.facing_away && dx*(b[0]-a[0]) + dy*(b[1]-a[1]) > 0. {
                return false;
            }
            let near = |at: Point, width: f32| {
                let dot = (at[0]-from[0])*dx + (at[1]-from[1])*dy;
                let road = between(from, to, (dot / (dx*dx + dy*dy)).clamp(0., 1.));
                (at[2] - road[2]).abs() <= 5. && flat(at, road) < width
            };
            near(car, if self.facing_away { turn } else { VAN_CLEARANCE })
                || near(foot, if self.facing_away { turn } else { LANE })
        })
    }

    fn candidate(&self, spot: Spot, secondary: bool) -> bool {
        self.safe(spot, secondary) && self.approach_clear(spot, secondary) && !self.on_return_lane(spot, secondary) && self.view.is_none_or(|v| {
            v.can_staff(spot, secondary) && self.clearance(spot.0).0 >= 26.
        })
    }

    // A side road can become the through lane while a parked unit is
    // displaced. Use the same clearance checks as a new assignment.
    fn return_view(&self, post: &Post) -> Option<View> {
        let view = self.view?;
        let (car, _, [x, y, z, _]) = post.observed();
        (post.missed >= 3 && !view.protected(car) && !view.protected([x,y,z])
            && self.candidate(post.spot, post.secondary)).then_some(view)
    }

    fn hazard(&self, view: View, at: Point) -> bool {
        view.moving && view.in_lane(at, 6.) && flat(view.eye, at) < HAZARD_DISTANCE
            && (view.eye[2] - at[2]).abs() < 5. && self.clearance(at).0 < 9.
    }

    fn leaving(&self, reason: &str, post: &Post) {
        if let Some(v) = self.view {
            let actors = post.observed();
            v.audit(if self.hazard(v, actors.0) { "hazard" } else { reason }, actors, post.missed);
        }
    }

    // Keep a staffed side road as it passes the player. Once behind,
    // off-route, or directly in a new turn, return the slot to the front.
    fn refresh(&self, posts: &mut Vec<Post>, mut release: impl FnMut(&Post), mut move_pair: impl FnMut(&mut Post)) -> (usize, usize, usize) {
        let old = posts.len();
        let mut spare = Vec::new();
        posts.retain_mut(|p| {
            // A car can be delivered several sweeps before its officer. Don't
            // staff a newly crossed return lane. Wait for a request already
            // in flight and give an unseen car the same retirement delay.
            let waiting = p.car == [0; 2]
                || (p.officer == [0; 2] && self.pending_officer != Some(p.spot));
            let safe = self.safe(p.spot, p.secondary) && self.approach_clear(p.spot, p.secondary)
                && !(waiting && self.on_return_lane(p.spot, p.secondary));
            if let Some(view) = self.view {
                let (car, _, [ox, oy, oz, _]) = p.observed();
                let officer = [ox, oy, oz];
                let hazard = self.hazard(view, car);
                // A car may already be visible before the maker receives its
                // handle. Keep the exact slot until that request is polled.
                if !hazard && p.car == [0; 2] && self.pending_car == Some(p.spot) {
                    p.missed = 0;
                    return true;
                }
                // Protect a staffed corner during a camera pan, a sharp turn
                // or a temporary loss of road data. Only a genuine obstruction
                // in the immediate driving lane can override this hold.
                if !hazard && p.car != [0; 2] {
                    let [x,y,z,_] = p.spot.2;
                    // A full fleet can also move a safe reserve for a new
                    // junction. Give that path the same three unseen samples
                    // for both actors. A pending officer still needs its slot.
                    // An officer can wander into view while his original
                    // corner is already behind the player. Protect both.
                    if view.protected(p.spot.0) || view.protected([x,y,z])
                        || view.protected(car) || view.protected(officer)
                        || (safe && !p.complete()) {
                        p.missed = 0;
                        return true;
                    }
                    p.missed = p.missed.saturating_add(1);
                    if safe || p.missed < 3 { return true; }
                    // Keep the unseen count so a turn into this lane can
                    // still release the post immediately, before it appears.
                    if !p.secondary && p.complete() && !p.displaced(car, officer)
                        && self.far_junction(p.spot, true)
                        && self.safe(p.spot, true) && self.safe(p.observed(), true) {
                        return true;
                    }
                } else if !hazard && safe && view.can_staff(p.spot, p.secondary) {
                    p.missed = 0;
                    return true;
                }
            } else if safe { return true; }
            if p.complete() { spare.push(*p); } else { release(p); }
            false
        });
        let (mut added, mut moved) = (0, 0);
        for (i, &spot) in self.spots.iter().enumerate() {
            let secondary = i >= self.primary;
            if let Some(post) = posts.iter_mut().find(|p| flat(p.spot.0, spot.0) < 20.) {
                // A nearby reserve did not necessarily pass the junction survey.
                if !secondary && post.spot == spot { post.secondary = false; }
                continue;
            }
            // Avoid popping a pair onto the corner just as the driver arrives.
            if flat(spot.0, self.path[0]) < 40. || !self.candidate(spot, secondary) { continue; }
            if posts.len() >= MAX_BLOCKS {
                if secondary { break; }
                // A new junction takes priority over a distant second row.
                // Leave nearby pairs and outstanding async requests alone.
                if let Some(j) = posts.iter().rposition(|p| p.secondary && p.complete()
                    && flat(p.spot.0, self.path[0]) >= 60.
                    && self.view.is_none_or(|_| p.missed >= 3)) {
                    spare.push(posts.remove(j));
                } else if let Some(j) = posts.iter().rposition(|p| p.secondary
                    && p.car == [0; 2] && p.officer == [0; 2]
                    && self.pending_car != Some(p.spot) && self.pending_officer != Some(p.spot)) {
                    // The initial plan can fill all twenty slots before any
                    // actor exists. Cancel only an untouched reservation.
                    posts.remove(j);
                } else { continue; }
            }
            added += 1;
            if let Some(mut pair) = spare.pop() {
                self.leaving("reuse", &pair);
                let [x,y,_] = pair.spot.0;
                tracing::info!("bribes: leaving post ({x:.2} {y:.2}) reuse");
                pair.spot = spot;
                pair.secondary = secondary;
                pair.missed = 0;
                pair.live = None;
                move_pair(&mut pair);
                posts.push(pair);
                moved += 1;
            } else {
                posts.push(Post { spot, secondary, car: [0; 2], officer: [0; 2], retry: 0, grounded: false, missed: 0, live: None });
            }
        }
        // Sparse roads need not tear down the whole fleet. Keep offscreen
        // units available until a verified opening replaces them.
        for mut post in spare {
            if self.view.is_some_and(|v| !v.protected(post.spot.0) && !self.hazard(v, post.observed().0))
                && !self.approaching(post.spot) && posts.len() < MAX_BLOCKS {
                post.secondary = true;
                posts.push(post);
            } else { release(&post); }
        }
        (added, old + added - posts.len(), moved)
    }

    fn in_traffic(&self, p: Point) -> bool {
        let (side, ahead, vertical) = self.clearance(p);
        if side > LANE || ahead > 70. || vertical > 5. { return false; }
        if ahead > 0. { return true; }
        let (a, b) = (self.path[0], self.path[1]);
        (p[0] - a[0]) * (b[0] - a[0]) + (p[1] - a[1]) * (b[1] - a[1]) >= -5. * flat(a, b)
    }

    // Interchanges and bends can leave few crossings on the projected
    // centreline. Stage reserve pairs on actual feeder streets nearby.
    // Two distinct nodes must continue across the direction of travel.
    // These posts always yield to primary intersections on the next sweep.
    fn reserves(&mut self, closest: impl Fn(Point) -> Option<Point>) {
        let [a, b] = self.path[..] else { return };
        let length = flat(a, b);
        if length < 40. { return; }
        let (ux, uy) = ((b[0] - a[0]) / length, (b[1] - a[1]) / length);
        // Fill forward openings first. If the driver can see the entire
        // approach, stage spares on out-of-view side streets beside it.
        // Sparse approaches can run alongside water. Exhaust off-axis
        // feeder streets first rather than narrowing the merge buffer.
        // The first four sweeps found 16 of 20 posts on the stopped
        // Furia drive. Fill the 8 m gaps on subsequent stationary sweeps.
        // Sample the same number of rows without extending the outer edge
        // or changing the safety checks. Moving resets to the original grid.
        let phase = self.reserve_phase;
        let along = 16 * i32::from(phase & 1) + 8 * i32::from((phase >> 2) & 1);
        let across = match (phase & 2 != 0, phase & 8 != 0) {
            (false, false) => 0.,
            (true, false) => 16.,
            (false, true) => 8.,
            (true, true) => -8.,
        };
        for distance in [36., 68., 100., 132., 164., 196., 228., 260., 292., 324., 356., 388., 420.] {
            let distance = distance + across;
            let forward = (45 + along..length as i32).step_by(32);
            let beside = (along..if self.view.is_some() { 288 } else { 0 }).step_by(32).map(|n| -n);
            for ahead in forward.chain(beside) {
                let center = between(a, b, ahead as f32 / length);
                for side in [-1., 1.] {
                    if self.spots.len() >= MAX_BLOCKS { return; }
                    let (sx, sy) = (uy * side, -ux * side);
                    let probe = [center[0] + sx * distance, center[1] + sy * distance, center[2]];
                    // A road snap can move a point at most 21 m. Skip probes
                    // which could never leave the protected turn area.
                    if self.facing_away && flat(a, probe) < VIEW_DISTANCE - 21. { continue; }
                    if self.view.is_some_and(|v| v.protected(probe)
                        || v.approach(probe, (-ux).atan2(uy))) { continue; }
                    let Some(at) = closest(probe) else { continue };
                    if flat(at, probe) > 21. || flat(a, at) < 40. || self.clearance(at).0 < 23.
                        || (at[2] - probe[2]).abs() > 5.
                        || self.spots.iter().any(|s| flat(s.0, at) < 22.) { continue; }
                    for stride in [16., -16.] {
                        let q = [at[0] + sx * stride, at[1] + sy * stride, at[2]];
                        let Some(next) = closest(q) else { continue };
                        let d = flat(at, next);
                        if !(7.0..=26.).contains(&d) || (at[2] - next[2]).abs() > 2.5 || flat(next, q) > 13. { continue; }
                        let scale = stride.signum() / d;
                        let (dx, dy) = ((next[0] - at[0]) * scale, (next[1] - at[1]) * scale);
                        if dx * sx + dy * sy < 0.85 { continue; }
                        let h = (-dx).atan2(dy).to_degrees().rem_euclid(360.);
                        let spot = (at, (h + 90.).rem_euclid(360.), [at[0]-dx*3., at[1]-dy*3., at[2], h]);
                        if self.candidate(spot, true) { self.spots.push(spot); }
                        break;
                    }
                }
            }
        }
    }

    fn survey(&mut self, closest: impl Fn(Point) -> Option<Point>) {
        let mut passed = 0.;
        let mut sample = 25.;
        // At most three extra native lookups per fleet slot per sweep,
        // even if an entire interchange fails the continuity checks.
        let mut checks = MAX_BLOCKS * 3;
        let mut connected = |q: Point| {
            if checks == 0 { return false; }
            checks -= 1;
            closest(q).is_some_and(|r| flat(q, r) <= 7. && (r[2] - q[2]).abs() <= 2.5)
        };
        for pair in self.path.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let length = flat(a, b);
            if length < 0.01 { continue; }
            let (ux, uy) = ((b[0] - a[0]) / length, (b[1] - a[1]) / length);
            while sample <= passed + length {
                let point = between(a, b, (sample - passed) / length);
                sample += 10.;
                let Some(node) = closest(point) else { continue };
                if flat(point, node) > 10. || (point[2] - node[2]).abs() > 8. { continue; }
                for side in [-1., 1.] {
                    // Run 853 showed near-zero node headings even for
                    // crossing roads. Verify an outward continuation.
                    let probe = |d: f32| [node[0] + uy * d * side, node[1] - ux * d * side, node[2]];
                    let out = |p: Point| (p[0] - node[0]) * uy * side - (p[1] - node[1]) * ux * side;
                    let level = |p: Point| ((p[0] - node[0]) * ux + (p[1] - node[1]) * uy).abs() <= 10.
                        && (p[2] - node[2]).abs() <= 3.;
                    for d in [18., 26., 34., 42.] {
                        let Some(p) = closest(probe(d)) else { continue };
                        if flat(p, probe(d)) > 8. || out(p) < LANE || !level(p) { continue; }
                        let Some(next) = closest(probe(d + 8.)) else { continue };
                        if out(next) < out(p) + 5. || !level(next) { continue; }
                        let length = flat(next, p);
                        let (x, y) = ((next[0] - p[0]) / length, (next[1] - p[1]) / length);
                        if (x * ux + y * uy).abs() > 0.5 { continue; }
                        let h = (-x).atan2(y).to_degrees().rem_euclid(360.);
                        let spot = (p, (h + 90.).rem_euclid(360.), [p[0] - x * 3., p[1] - y * 3., p[2], h]);
                        if !self.candidate(spot, false) { continue; }
                        if flat(p, self.path[0]) < 40. { break; }
                        if !self.spots.iter().any(|s| flat(s.0, p) < 20.) {
                            // A road curving away from the projected line can
                            // resemble an intersection. Require road nodes on
                            // both sides of the through lane and on the link
                            // from that lane to the post before using the cone.
                            if self.approaching(spot) {
                                let along = |d: f32| [node[0] + ux*d, node[1] + uy*d, node[2]];
                                if ![along(-24.), along(24.), between(node, p, 0.5)].into_iter().all(&mut connected) {
                                    continue;
                                }
                            }
                            self.spots.push(spot);
                            self.primary = self.spots.len();
                            if self.spots.len() == MAX_BLOCKS { return; }
                        }
                        break;
                    }
                }
            }
            passed += length;
        }
        // First cover every approach. Only then move further out on the
        // same arm, verifying a continuous road and a distinct new node.
        for distance in [24., 48.] {
            for i in 0..self.primary {
                let (base, facing, [ox, oy, _, h]) = self.spots[i];
                let (dx, dy) = ((base[0] - ox) / 3., (base[1] - oy) / 3.);
                let node = |d: f32| {
                    let q = [base[0] + dx * d, base[1] + dy * d, base[2]];
                    closest(q).filter(|&n| flat(n, q) <= 6. && (n[2] - q[2]).abs() <= 3.
                        && self.clearance(n).0 >= VAN_CLEARANCE)
                };
                let Some(at) = node(distance) else { continue };
                if !(1..(distance as i32 / 12)).all(|j| node((j * 12) as f32).is_some()) { continue; }
                let Some(out) = node(distance + 8.) else { continue };
                if (out[0] - at[0]) * dx + (out[1] - at[1]) * dy < 5. { continue; }
                let post = (at, facing, [at[0] - dx * 3., at[1] - dy * 3., at[2], h]);
                if self.candidate(post, true) && self.spots.iter().all(|s| flat(s.0, at) >= 20.) {
                    self.spots.push(post);
                    if self.spots.len() == MAX_BLOCKS { return; }
                }
            }
        }
        self.reserves(closest);
    }
}

// The camera can turn between road surveys and while a car is being
// made. Read its actual yaw at the instant a placement is requested.
unsafe fn camera_yaw(image: usize) -> Option<f32> {
    let camera = image + Addr(0x3cd_1fc0); // GET_GAMEPLAY_CAM_ROT, same as deck::look
    (camera != 0).then(|| unsafe { unplace(&call(camera, &[2]))[2] })
        .filter(|v| v.is_finite()).map(|v| if v.abs() > std::f32::consts::TAU + 0.01 { v.to_radians() } else { v })
}

/// # Safety
/// As `call`, on the hook's script thread.
unsafe fn side_roads(image: usize, pos: Point, to: Point, previous: Option<Point>, mine: Handle, reserve_phase: u8, recent_road: &[Point]) -> Plan {
    // SAFETY: the current vehicle and the existing road-node output buffers.
    unsafe {
        let heading = (mine != [0; 2]).then(|| f32::from_bits(call(image + GET_HEADING, &mine)[0] as u32));
        let view = View { eye: pos, camera: camera_yaw(image), vehicle: heading.filter(|v| v.is_finite()),
            moving: previous.is_some_and(|last| (2.0..=80.).contains(&flat(last, pos))) };
        let mut plan = Plan { view: Some(view), path: drive_path(pos, to, previous, heading),
            reserve_phase, recent_road: recent_road.to_vec(), facing_away: view.returning(to, recent_road), ..Plan::default() };
        plan.survey(|at| {
            let q = place(at);
            let mut node = [0u64; 4];
            let mut heading = [0f32; 4];
            let found = call(image + CLOSEST_NODE_HEADING, &[q[0], q[1], node.as_mut_ptr() as u64, heading.as_mut_ptr() as u64, 1])[0] & 255 != 0;
            let p = unplace(&node);
            (found && p.iter().all(|v| v.is_finite())).then_some(p)
        });
        plan
    }
}

/// Read before touching a potential traffic or patrol car. A player or
/// mission occupant protects the whole vehicle, even as a passenger.
///
/// # Safety
/// On the game's script thread, with a live vehicle.
unsafe fn seats(image: usize, car: Handle) -> [Handle; 4] {
    [u32::MAX, 0, 1, 2].map(|seat| {
        let o = unsafe { call(image + PED_IN_SEAT, &[car[0], car[1], u64::from(seat)]) };
        [o[0], o[1]]
    })
}

/// # Safety
/// As `seats`, with the current occupants.
unsafe fn protected(image: usize, occupants: &[Handle; 4]) -> bool {
    image + IS_A_PLAYER == 0 || image + IS_MISSION_ENTITY == 0 || occupants.iter().any(|p| {
        *p != [0; 2] && unsafe {
            call(image + IS_A_PLAYER, p)[0] & 255 != 0 || call(image + IS_MISSION_ENTITY, p)[0] & 255 != 0
        }
    })
}

/// The maker maintains an officer and car across each side road
/// while the road is kept (lights on, no siren, frozen, locked), within the
/// script entity guard. Visible pairs go back to traffic when it ends.
///
/// # Safety
/// As `call`, on the maker's script thread.
pub(super) unsafe fn makers(image: usize, s: &mut Rooms, now: u64, pos: Point) {
    let Some(maker) = s.maker else { return };
    let mut b = BLOCKS.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: by contract, throughout.
    unsafe {
        let exists = |entity: Handle| entity != [0; 2] && call(image + DOES_EXIST, &entity)[0] & 255 != 0;
        let occupied = |car| seats(image, car).iter().any(|o| *o != [0; 2]);
        let let_go = |car: Handle| {
            call(image + FREEZE, &[car[0], car[1], 0]);
            call(image + DOORS_LOCKED, &[car[0], car[1], 1]);
        };
        let delete = |car: Handle| {
            if exists(car) {
                if occupied(car) { let_go(car); return; }
                call(image + SET_MISSION_ENTITY, &[car[0], car[1], 1, 1]);
                let mut v = car;
                call(image + DELETE_VEHICLE, &[v.as_mut_ptr() as u64]);
            }
        };
        let dismiss = |officer: Handle| {
            if exists(officer) {
                call(image + SET_MISSION_ENTITY, &[officer[0], officer[1], 1, 1]);
                let mut v = officer;
                call(image + DELETE_PED, &[v.as_mut_ptr() as u64]);
            }
        };
        let ground = |[a, b]: Handle| {
            call(image + FREEZE, &[a, b, 0]);
            let ok = call(image + ON_GROUND, &[a, b, 0, 0, 0])[0] & 255 != 0;
            call(image + FREEZE, &[a, b, 1]);
            ok
        };
        // VISE 1.0.2.1: both headings use radians. Rotation also works
        // for vehicles that ignore SET_ENTITY_HEADING (run 251).
        let move_car = |[a, b]: Handle, (at, h, _): Spot| {
            let q = place([at[0], at[1], at[2] + 0.6]);
            let r = place([0., 0., h.to_radians()]);
            call(image + SET_COORDS, &[a, b, q[0], q[1], 0, 0, 0, 0, 0]);
            call(image + SET_ROTATION, &[a, b, r[0], r[1], 2, 1]);
            ground([a, b])
        };
        let stand = |[a, b]: Handle, h: f32| {
            call(image + SET_HEADING, &[a, b, f(h.to_radians())]);
            call(image + SCENARIO_IN_PLACE, &[a, b, u64::from(OFFICER_STANCE), 0, 1, 0, f(-1.0), 0]);
        };
        let deploy = |post: &mut Post| {
            post.grounded = move_car(post.car, post.spot);
            let [a, b] = post.officer;
            let [x, y, z, h] = post.spot.2;
            let q = place([x, y, z + 0.3]);
            call(image + CLEAR_NOW, &[a, b, 0, 0]);
            call(image + SET_COORDS, &[a, b, q[0], q[1], 0, 0, 0, 0, 0]);
            stand(post.officer, h);
            post.retry = now + 2_000;
        };
        let cleanup_view = || View { eye: pos, camera: camera_yaw(image), vehicle: None, moving: false };
        let retire = |view: View, mut car: Handle, officer: Handle| {
            let location = |h: Handle| exists(h).then(|| unplace(&call(image + GET_COORDS, &[h[0], h[1], 1])));
            let at = location(car);
            let foot = location(officer);
            if !view.keep_in_sight(at, foot) {
                delete(car);
                dismiss(officer);
                return;
            }
            // Clear the road immediately, but let the game stream a visible
            // pair out naturally when the marker is removed or the fare ends.
            if at.is_some() {
                let_go(car);
                if !occupied(car) {
                    call(image + SIREN, &[car[0], car[1], 0]);
                    call(image + SPECIAL_LIGHTS, &[car[0], car[1], 0]);
                    call(image + super::lot::VEHICLE_RELEASE, &[car.as_mut_ptr() as u64]);
                }
            }
            if foot.is_some() {
                call(image + KEEP_TASK, &[officer[0], officer[1], 0]);
                call(image + BLOCK_EVENTS, &[officer[0], officer[1], 0]);
                super::guards::let_go(image, officer);
            }
            tracing::info!("bribes: visible patrol handed back to traffic at {at:?} and {foot:?}");
        };
        // Only the maker retires entities. In-flight results are matched by
        // placement below, so they cannot end up with a different partner.
        if !b.active {
            let (n, m) = b.counts();
            if !b.posts.is_empty() {
                let view = cleanup_view();
                for post in b.posts.drain(..) {
                    retire(view, post.car, post.officer);
                }
            }
            if n + m > 0 {
                if let Some(check) = &mut s.handoff {
                    check.mark(super::studio::AfterRun::Road);
                }
                tracing::info!("bribes: the {n} police cars and {m} officers across the side roads taken away");
            }
            b.plan = None;
            b.view = None;
            b.report = None;
            b.borrowed.clear();
        } else if let Some(mut plan) = b.plan.take() {
            plan.pending_car = b.task.as_ref().map(|t| t.3);
            plan.pending_officer = b.otask.as_ref().map(|t| t.3);
            if let Some(view) = plan.view.as_mut() {
                view.eye = pos;
                view.camera = camera_yaw(image);
            }
            b.view = plan.view;
            let where_is = |[a, b]: Handle| unplace(&call(image + GET_COORDS, &[a, b, 1]));
            // Only intact, empty vehicles and living officers can rotate.
            for post in &mut b.posts {
                if !exists(post.car) {
                    post.car = [0; 2];
                } else if occupied(post.car) {
                    let_go(post.car);
                    post.car = [0; 2];
                }
                if !exists(post.officer) {
                    post.officer = [0; 2];
                } else if post.car == [0; 2] || call(image + DEAD_OR_DYING, &[post.officer[0], post.officer[1], 1])[0] & 255 != 0 {
                    // An occupied or streamed-out car no longer anchors the
                    // post. Its officer may still be standing in plain view.
                    retire(plan.view.unwrap_or_else(cleanup_view), [0; 2], post.officer);
                    post.officer = [0; 2];
                }
                post.live = (post.car != [0; 2]).then(|| {
                    let [x, y, z, _] = post.spot.2;
                    let officer = if post.complete() { where_is(post.officer) } else { [x, y, z] };
                    (where_is(post.car), officer)
                });
            }
            let (added, retired, moved) = plan.refresh(&mut b.posts, |post| {
                if post.car != [0;2] {
                    plan.leaving("release", post);
                    let [x,y,_] = post.spot.0;
                    tracing::info!("bribes: leaving post ({x:.2} {y:.2}) release");
                }
                delete(post.car);
                dismiss(post.officer);
            }, |post| {
                let ([x, y, _], h, _) = post.spot;
                if super::vehicle_within(image, post.spot.0, 5.) != Some(false) {
                    delete(post.car);
                    dismiss(post.officer);
                    post.car = [0; 2];
                    post.officer = [0; 2];
                    post.retry = now + 2_000;
                    return;
                }
                deploy(post);
                if let Some(v) = plan.view { v.guarding(post.spot); }
                tracing::info!("bribes: moved police car and officer to ({x:.0} {y:.0}) facing {h:.0}");
            });
            for post in &mut b.posts {
                if !post.complete() || now < post.retry { continue; }
                let Some((car, officer)) = post.live else { continue };
                if post.displaced(car, officer) {
                    if let Some(view) = plan.return_view(post) {
                        // If the car moved clear of its spot, check for
                        // traffic that has since filled the opening.
                        if flat(car, post.spot.0) > 5. && super::vehicle_within(image, post.spot.0, 5.) != Some(false) {
                            post.retry = now + 2_000;
                            continue;
                        }
                        view.audit("return", post.observed(), post.missed);
                        deploy(post);
                        post.missed = 0;
                        post.live = None;
                        view.guarding(post.spot);
                        let [x, y, _] = post.spot.0;
                        tracing::info!("bribes: displaced police car returned to ({x:.0} {y:.0})");
                    }
                } else if !post.grounded && flat(post.spot.0, plan.path[0]) < 120. {
                    // Collision may only stream in as the driver approaches.
                    post.grounded = ground(post.car);
                    post.retry = now + 2_000;
                }
            }
            let (cars, officers) = b.counts();
            let posts = b.posts.len();
            if b.report.replace((posts, cars, officers)) != Some((posts, cars, officers)) || added + retired > 0 {
                tracing::info!("bribes: roadblocks posts {posts} cars {cars} officers {officers} added {added} retired {retired} moved {moved}");
            }
        }
        // A car being made is waited for even when the road has ended, and
        // then deleted (one dropped half-made would be left in the street).
        if let Some((task, holder, since, spot)) = b.task {
            let Some(r) = read(task, 0x40) else { return };
            let status = r.get(0x12).copied().unwrap_or(0);
            if !(status == 5 || status == 6 || status == 7 || now > since + 20_000) {
                return;
            }
            let e = [u64_at(&r, 0x28), u64_at(&r, 0x30)];
            let unpin: extern "win64" fn(*mut u64) = std::mem::transmute(image + TASK_UNPIN);
            let mut h = holder;
            unpin(h.as_mut_ptr());
            b.task = None;
            let post = b.posts.iter().position(|p| p.spot == spot && p.car == [0; 2]);
            let made = e[0] != 0 && call(image + DOES_EXIST, &[e[0], e[1]])[0] & 0xff != 0;
            if !made {
                tracing::warn!("bribes: a police car not made (status {status})");
            } else if let Some(index) = post {
                let items = if b.model == LOWLINE { police_items(image, e) } else { 0 };
                let law = call(image + IS_LAW_VEHICLE, &[e[0], e[1]])[0] & 0xff != 0;
                if b.model == LOWLINE {
                    let own = mod_items(image, e).len();
                    let pre = call(image + PREDEFINED_HASH, &[e[0], e[1], 0])[0] as u32;
                    tracing::info!("bribes: the lowline given {items} of the police lowline's {} mod items (it has {own}); predefined {pre:08x}; law flag {law}", POLICE_ITEMS.lock().unwrap_or_else(|e| e.into_inner()).len());
                }
                b.posts[index].grounded = ground(e);
                call(image + ENGINE_ON, &[e[0], e[1], 1, 1, 0]);
                call(image + SIREN_NO_DRIVER, &[e[0], e[1], 1]);
                call(image + MUTED_SIRENS, &[e[0], e[1], 1]);
                call(image + SIREN, &[e[0], e[1], 1]);
                call(image + SPECIAL_LIGHTS, &[e[0], e[1], 1]);
                // (Each car a state 1-5 in turn: which lights the bar.)
                let state = (index % 5 + 1) as u64;
                call(image + EMERGENCY_SIREN_STATE, &[e[0], e[1], state, 1, 0]);
                tracing::info!("bribes: car {} siren state {state}; siren on {}", index + 1, call(image + Addr(0x4a8_a7e0), &[e[0], e[1]])[0] & 0xff);
                call(image + DOORS_LOCKED, &[e[0], e[1], 2]);
                b.posts[index].car = e;
                b.posts[index].retry = 0;
                let (at, h, _) = spot;
                tracing::info!("bribes: police car {} across the side road at ({:.0} {:.0}) facing {h:.0}, made in {} ms, police look {law}; script entity table {:?}", index + 1, at[0], at[1], now - since, super::script_pool(image));
            } else {
                retire(cleanup_view(), e, [0; 2]);
            }
            return;
        }
        if let Some((task, holder, since, spot)) = b.otask {
            let Some(r) = read(task, 0x40) else { return };
            let status = r.get(0x12).copied().unwrap_or(0);
            if !(status == 5 || status == 6 || status == 7 || now > since + 20_000) {
                return;
            }
            let e = [u64_at(&r, 0x28), u64_at(&r, 0x30)];
            let unpin: extern "win64" fn(*mut u64) = std::mem::transmute(image + TASK_UNPIN);
            let mut h = holder;
            unpin(h.as_mut_ptr());
            b.otask = None;
            let post = b.posts.iter().position(|p| p.spot == spot && exists(p.car) && p.officer == [0; 2]);
            let made = e[0] != 0 && call(image + DOES_EXIST, &[e[0], e[1]])[0] & 0xff != 0;
            if !made {
                tracing::warn!("bribes: an officer not made (status {status})");
            } else if let Some(index) = post {
                call(image + BLOCK_EVENTS, &[e[0], e[1], 1]);
                call(image + KEEP_TASK, &[e[0], e[1], 1]);
                call(image + SET_REL, &[e[0], e[1], u64::from(REL_PLAYER_ALLY)]);
                call(image + GIVE_LOADOUT, &[e[0], e[1], u64::from(OFFICER_LOADOUT), u64::from(LOADOUT_STAGE)]);
                stand(e, spot.2[3]);
                b.posts[index].officer = e;
                b.posts[index].retry = 0;
                tracing::info!("bribes: officer {} by his car, made in {} ms; script entity table {:?}", index + 1, now - since, super::script_pool(image));
            } else {
                retire(cleanup_view(), [0; 2], e);
            }
            return;
        }
        // Complete the nearest pair before starting another. Back off a
        // failed slot without starving any of the others.
        if !b.active || !super::spawn_allowed(image) { return; }
        let Some(survey) = b.view else { return };
        let Some(index) = survey.next_post(&b.posts, now) else { return };
        let spot = b.posts[index].spot;
        // Check both actor positions again before starting either request.
        // Only sample for a pending assignment, never for an idle fleet.
        let view = View { eye: pos, camera: camera_yaw(image), ..survey };
        if !view.can_staff(spot, b.posts[index].secondary) { return; }
        if b.posts[index].car != [0; 2] {
            let Some(token) = token_of(maker.native, PED_TASK) else { return };
            let o = spot.2;
            let q = place([o[0], o[1], o[2] + 0.3]);
            let cells = [OFFICER, q[0], q[1], f(o[3].to_radians()), 0, 1, 0, 0, 0, 1, 0, 0, u64::from(token)];
            let mut holder = [0u64; 4];
            let task = with_program(image, maker.native, || {
                let t = call(image + CREATE_PED, &cells)[0] as usize;
                if t != 0 {
                    let pin: extern "win64" fn(*mut u64, u64) = std::mem::transmute(image + TASK_PIN);
                    pin(holder.as_mut_ptr(), t as u64);
                }
                t
            })
            .unwrap_or(0);
            if task != 0 && holder[0] as u32 != 0 {
                b.otask = Some((task, holder, now, spot));
            }
            b.posts[index].retry = now + 5_000;
            return;
        }
        if super::vehicle_within(image, spot.0, 5.) != Some(false) {
            b.posts[index].retry = now + 2_000;
            return;
        }
        // Leave room for this vehicle *and* its officer.
        if super::script_pool(image).is_some_and(|(used, cap)| cap > 0 && used + 2 > cap as i32 - super::RESERVE_FOR_GAME) {
            return;
        }
        // A borrowed patrol car first: its crew taken out, moved onto the spot.
        if !b.borrowed.is_empty() {
            let v = b.borrowed.remove(0);
            let (at, h, _) = spot;
            if !exists(v) || call(image + IS_MISSION_ENTITY, &[v[0], v[1]])[0] & 255 != 0 {
                tracing::warn!("bribes: a borrowed patrol car is gone");
                return;
            }
            // The assignment is out of view, but the original patrol
            // might have driven into the picture since the first survey.
            let source = unplace(&call(image + GET_COORDS, &[v[0], v[1], 1]));
            if !view.can_borrow(survey, source) { return; }
            let seats = seats(image, v);
            if protected(image, &seats) { return; }
            call(image + SET_MISSION_ENTITY, &[v[0], v[1], 1, 1]);
            for mut p in seats {
                if p != [0; 2] {
                    call(image + SET_MISSION_ENTITY, &[p[0], p[1], 1, 1]);
                    call(image + DELETE_PED, &[p.as_mut_ptr() as u64]);
                }
            }
            view.guarding(spot);
            b.posts[index].grounded = move_car(v, spot);
            call(image + ENGINE_ON, &[v[0], v[1], 1, 1, 0]);
            call(image + SIREN_NO_DRIVER, &[v[0], v[1], 1]);
            call(image + MUTED_SIRENS, &[v[0], v[1], 1]);
            call(image + SIREN, &[v[0], v[1], 1]);
            call(image + SPECIAL_LIGHTS, &[v[0], v[1], 1]);
            call(image + DOORS_LOCKED, &[v[0], v[1], 2]);
            b.posts[index].car = v;
            tracing::info!("bribes: the game's patrol car {} moved across the side road at ({:.0} {:.0}) facing {h:.0}", index + 1, at[0], at[1]);
            return;
        }
        let Some(token) = token_of(maker.native, VEHICLE_TASK) else { return };
        let (at, h, _) = spot;
        let q = place([at[0], at[1], at[2] + 1.0]);
        // (The lowline: a variation hash in cell 3's low half, in turn.)
        let variation = if b.model == LOWLINE {
            let mut g = VARIATIONS.lock().unwrap_or_else(|e| e.into_inner());
            // (Run 857: none near to read: the four presets.)
            if g.0.is_empty() {
                g.0 = vec![0x0654_0d01, 0x1a46_5a63, 0x6616_79d0, 0xfc1e_fac3];
            }
            let v = g.0[g.1 % g.0.len()];
            g.1 += 1;
            v
        } else {
            0
        };
        if variation != 0 {
            tracing::info!("bribes: car {} made with variation {variation:08x}", index + 1);
        }
        let model = if b.model == 1 {
            let g = LAW_MODELS.lock().unwrap_or_else(|e| e.into_inner());
            if g.is_empty() {
                RIOT
            } else {
                let m = g[LAW_TURN.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % g.len()];
                tracing::info!("bribes: car {} made as the law model {m:#018x}", index + 1);
                m
            }
        } else {
            b.model
        };
        let cells = [model, 0, 0, 0xffff_ffff_0000_0000 | u64::from(variation), q[0], q[1], f(h.to_radians()), 0x1_0100, 0, 1, 0xbf80_0000_0000_0000, 0, 0, u64::from(token)];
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
            view.guarding(spot);
            b.task = Some((task, holder, now, spot));
        }
        b.posts[index].retry = now + 5_000;
    }
}

/// A law road car's model remembered for the session.
fn note_law_model(model: u64) {
    // (The lowline is known plain when made: runs 783-858.)
    if model == LOWLINE {
        return;
    }
    let mut g = LAW_MODELS.lock().unwrap_or_else(|e| e.into_inner());
    if !g.contains(&model) {
        g.push(model);
        tracing::info!("bribes: law model {model:#018x} noted ({} so far)", g.len());
    }
}

/// The game's patrol cars within 800 m (run 857: none within 500 m): law enforcement, no helicopter, boat,
/// plane or bike by class, nearest first, at most MAX_BLOCKS.
///
/// # Safety
/// As `call`, on the hook's script thread.
unsafe fn patrol_cars_near(image: usize, pos: [f32; 3]) -> Vec<[u64; 2]> {
    let mut found: Vec<([u64; 2], f32)> = Vec::new();
    // SAFETY: by contract, throughout.
    unsafe {
        let handle: extern "win64" fn(usize, *mut u64, i32) = std::mem::transmute(image + ENTITY_HANDLE);
        for (model, at, entry) in vehicles_near(image, pos, 800.0) {
            let mut v = [0u64; 2];
            handle(entry, v.as_mut_ptr(), 2);
            if v == [0; 2] || call(image + IS_LAW_VEHICLE, &[v[0], v[1]])[0] & 0xff == 0 || call(image + IS_MISSION_ENTITY, &[v[0], v[1]])[0] & 0xff != 0 {
                continue;
            }
            let class = call(image + CLASS_FROM_NAME, &[model])[0] as u32;
            if [8, 13, 14, 15, 16].contains(&class) || model == RIOT {
                continue;
            }
            note_law_model(model);
            let d = ((at[0] - pos[0]).powi(2) + (at[1] - pos[1]).powi(2)).sqrt();
            tracing::info!("bribes: the game's patrol car {model:#018x} at ({:.0} {:.0}), {d:.0} m off, class {class}: borrowed", at[0], at[1]);
            found.push((v, d));
        }
    }
    found.sort_by(|a, b| a.1.total_cmp(&b.1));
    found.into_iter().take(MAX_BLOCKS).map(|(v, _)| v).collect()
}

/// A vehicle's mod items (the managed array GET_MOD_ITEMS_ON_VEHICLE fills).
///
/// # Safety
/// As `call`, on a script thread.
unsafe fn mod_items(image: usize, v: [u64; 2]) -> Vec<u32> {
    let mut slot = 0u64;
    // SAFETY: by contract; the title writes the array's address to the slot.
    unsafe { call(image + GET_MOD_ITEMS, &[v[0], v[1], &mut slot as *mut u64 as u64]) };
    let Some(h) = read(slot as usize, 0x28) else { return Vec::new() };
    let n = u32::from_le_bytes([h[8], h[9], h[10], h[11]]) as usize;
    let size = u32::from_le_bytes([h[16], h[17], h[18], h[19]]) as usize;
    if !(1..=128).contains(&n) || !(4..=16).contains(&size) {
        return Vec::new();
    }
    read(slot as usize + 0x28, n * size).map(|d| (0..n).map(|i| u32::from_le_bytes([d[i * size], d[i * size + 1], d[i * size + 2], d[i * size + 3]])).collect()).unwrap_or_default()
}

/// The police lowline's items, read off the first ambient police lowline
/// within 400 m (kept for the session); the law vehicles near logged.
///
/// # Safety
/// As `call`, on the hook's script thread.
unsafe fn learn_police_items(image: usize, pos: [f32; 3]) {
    if !POLICE_ITEMS.lock().unwrap_or_else(|e| e.into_inner()).is_empty() {
        return;
    }
    // SAFETY: by contract, throughout.
    unsafe {
        let handle: extern "win64" fn(usize, *mut u64, i32) = std::mem::transmute(image + ENTITY_HANDLE);
        for (model, at, entry) in vehicles_near(image, pos, 400.0) {
            let mut v = [0u64; 2];
            handle(entry, v.as_mut_ptr(), 2);
            if v == [0; 2] || call(image + IS_LAW_VEHICLE, &[v[0], v[1]])[0] & 0xff == 0 {
                continue;
            }
            let items = mod_items(image, v);
            let mut slot = 0u64;
            call(image + GET_MOD_ITEMS, &[v[0], v[1], &mut slot as *mut u64 as u64]);
            let raw = read(slot as usize, 0x30).map(|b| b.iter().map(|x| format!("{x:02x}")).collect::<String>()).unwrap_or_default();
            let pre = [0u64, 1].map(|k| call(image + PREDEFINED_HASH, &[v[0], v[1], k])[0] as u32);
            let mut tags = 0u64;
            call(image + ALL_TAGS, &[v[0], v[1], &mut tags as *mut u64 as u64]);
            tracing::info!("bribes: a law vehicle {model:#018x} at ({:.0} {:.0}): {} mod items: {}; items slot {slot:#x} reads {raw}; predefined {:08x} / {:08x}; tags {tags:#018x}", at[0], at[1], items.len(), items.iter().take(40).map(|h| format!("{h:08x}")).collect::<Vec<_>>().join(" "), pre[0], pre[1]);
            if model == LOWLINE {
                let mut vs: Vec<u32> = pre.iter().copied().filter(|&h| h != 0 && h != u32::MAX).collect();
                vs.extend([0x0654_0d01u32, 0x1a46_5a63, 0x6616_79d0, 0xfc1e_fac3]);
                vs.dedup();
                *VARIATIONS.lock().unwrap_or_else(|e| e.into_inner()) = (vs, 0);
                if !items.is_empty() {
                    *POLICE_ITEMS.lock().unwrap_or_else(|e| e.into_inner()) = items;
                }
                return;
            }
        }
    }
}

/// A made lowline given the police lowline's items (its own others taken
/// off). How many it then has of them.
///
/// # Safety
/// As `call`, on a script thread.
unsafe fn police_items(image: usize, e: [u64; 2]) -> usize {
    let want = POLICE_ITEMS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if want.is_empty() {
        return 0;
    }
    // SAFETY: by contract, throughout.
    unsafe {
        for _ in 0..3 {
            let have = mod_items(image, e);
            for h in have.iter().filter(|h| !want.contains(h)) {
                call(image + REMOVE_MOD_ITEM, &[e[0], e[1], u64::from(*h)]);
            }
            for h in want.iter().filter(|h| !have.contains(h)) {
                call(image + ADD_MOD_ITEM, &[e[0], e[1], u64::from(*h), 0]);
            }
        }
        let after = mod_items(image, e);
        want.iter().filter(|h| after.contains(h)).count()
    }
}

/// A made car given the patrol car's look: the preset found before, else
/// each of its possible presets in turn until the game calls it law
/// enforcement. Whether it is.
///
/// # Safety
/// As `call`, on a script thread.
unsafe fn police_look(image: usize, e: [u64; 2]) -> bool {
    use std::sync::atomic::Ordering::Relaxed;
    // SAFETY: by contract, throughout.
    unsafe {
        let law = |v: [u64; 2]| call(image + IS_LAW_VEHICLE, &[v[0], v[1]])[0] & 0xff != 0;
        if law(e) {
            return true;
        }
        let known = POLICE_PRESET.load(Relaxed);
        if known == u32::MAX {
            let mut g = PRESETS.lock().unwrap_or_else(|e| e.into_inner());
            if !g.0.is_empty() {
                let h = g.0[g.1 % g.0.len()];
                g.1 += 1;
                call(image + APPLY_PRESET, &[e[0], e[1], u64::from(h)]);
                tracing::info!("bribes: preset {h:08x} given (none sets the law flag; in turn)");
            }
            return false;
        }
        if known != 0 {
            call(image + APPLY_PRESET, &[e[0], e[1], u64::from(known)]);
            return law(e);
        }
        let mut slot = 0u64;
        call(image + GET_PRESETS, &[e[0], e[1], &mut slot as *mut u64 as u64]);
        let list: Vec<u32> = read(slot as usize, 0x28)
            .map(|h| (u32::from_le_bytes([h[8], h[9], h[10], h[11]]), u32::from_le_bytes([h[16], h[17], h[18], h[19]])))
            .filter(|&(n, size)| (1..=256).contains(&n) && (4..=16).contains(&size))
            .and_then(|(n, size)| read(slot as usize + 0x28, (n * size) as usize).map(|d| (0..n as usize).map(|i| u32::from_le_bytes([d[i * size as usize], d[i * size as usize + 1], d[i * size as usize + 2], d[i * size as usize + 3]])).collect()))
            .unwrap_or_default();
        tracing::info!("bribes: the car's possible presets ({} at {slot:#x}): {}", list.len(), list.iter().map(|h| format!("{h:08x}")).collect::<Vec<_>>().join(" "));
        *PRESETS.lock().unwrap_or_else(|e| e.into_inner()) = (list.clone(), 1);
        for h in list.iter().copied() {
            call(image + APPLY_PRESET, &[e[0], e[1], u64::from(h)]);
            if law(e) {
                POLICE_PRESET.store(h, Relaxed);
                tracing::info!("bribes: preset {h:08x} makes it a police car");
                return true;
            }
        }
        POLICE_PRESET.store(u32::MAX, Relaxed);
        if let Some(&h) = list.first() {
            call(image + APPLY_PRESET, &[e[0], e[1], u64::from(h)]);
        }
        tracing::info!("bribes: no preset makes it a police car; the cars get them in turn (this one {:08x})", list.first().copied().unwrap_or(0));
        false
    }
}

/// Moving traffic ahead taken away: each vehicle with a driver who is not the
/// player, not a mission entity, within 70 m along the route and 14 m
/// of it; its driver and it deleted. Parked and empty cars
/// stay. The number taken.
///
/// # Safety
/// As `call`, on the hook's script thread.
unsafe fn sweep(image: usize, me: [u64; 2], pos: Point, to: Point, previous: Option<Point>, reserve_phase: u8, recent_road: &[Point]) -> u32 {
    let mut n = 0;
    // SAFETY: by contract, throughout.
    unsafe {
        let mine = if call(image + IN_ANY_VEHICLE, &[me[0], me[1], 0, 0, 0])[0] & 0xff != 0 {
            let v = call(image + VEHICLE_USING, &[me[0], me[1], 0]);
            [v[0], v[1]]
        } else {
            [0; 2]
        };
        let plan = side_roads(image, pos, to, previous, mine, reserve_phase, recent_road);
        let handle: extern "win64" fn(usize, *mut u64, i32) = std::mem::transmute(image + ENTITY_HANDLE);
        for (_, at, entry) in vehicles_near(image, pos, 90.0) {
            if !plan.in_traffic(at) {
                continue;
            }
            let mut v = [0u64; 2];
            handle(entry, v.as_mut_ptr(), 2);
            if v == [0; 2] || v == mine || call(image + IS_MISSION_ENTITY, &[v[0], v[1]])[0] & 0xff != 0 {
                continue;
            }
            let crew = seats(image, v);
            let mut driver = crew[0];
            if driver == [0; 2] || crew.contains(&me) || protected(image, &crew) {
                continue;
            }
            call(image + SET_MISSION_ENTITY, &[driver[0], driver[1], 1, 1]);
            call(image + DELETE_PED, &[driver.as_mut_ptr() as u64]);
            call(image + SET_MISSION_ENTITY, &[v[0], v[1], 1, 1]);
            call(image + DELETE_VEHICLE, &[v.as_mut_ptr() as u64]);
            n += 1;
        }
        BLOCKS.lock().unwrap_or_else(|e| e.into_inner()).plan = Some(plan);
    }
    n
}

/// Log the road nodes between the driver and their marker, and
/// at each, the node properties, and 20 m to each side the closest road node
/// with its heading (a side road: one crossing the route's line); the
/// vehicles within 60 m with their models.
///
/// # Safety
/// As `call`, on the hook's script thread.
unsafe fn probe(image: usize, pos: [f32; 3], marker: Option<[f32; 3]>) {
    // SAFETY: by contract, throughout; out buffers of 32 bytes.
    unsafe {
        let mut points = Vec::new();
        if let Some(m) = marker {
            let (dx, dy) = (m[0] - pos[0], m[1] - pos[1]);
            let len = (dx * dx + dy * dy).sqrt();
            let steps = ((len / 40.0) as usize).clamp(1, 40);
            for k in 0..=steps {
                let t = k as f32 / steps as f32;
                let at = [pos[0] + dx * t, pos[1] + dy * t, pos[2] + (m[2] - pos[2]) * t];
                let qa = place(at);
                let mut node = [0u64; 4];
                let mut heading = [0f32; 4];
                if call(image + CLOSEST_NODE_HEADING, &[qa[0], qa[1], node.as_mut_ptr() as u64, heading.as_mut_ptr() as u64, 1])[0] & 0xff != 0 {
                    let np = unplace(&node);
                    if points.last().is_none_or(|l: &[f32; 3]| (l[0] - np[0]).powi(2) + (l[1] - np[1]).powi(2) > 25.0) {
                        points.push(np);
                    }
                }
            }
            tracing::info!("bribes probe: the line's road nodes {}: {}", points.len(), points.iter().map(|p| format!("({:.0} {:.0} {:.0})", p[0], p[1], p[2])).collect::<Vec<_>>().join(" "));
        }
        for (i, p) in points.iter().enumerate().take(40) {
            let next = points.get(i + 1).or_else(|| points.get(i.wrapping_sub(1))).copied().unwrap_or(*p);
            let (dx, dy) = (next[0] - p[0], next[1] - p[1]);
            let len = (dx * dx + dy * dy).sqrt().max(0.1);
            let (ux, uy) = (dx / len, dy / len);
            let route_h = (-ux).atan2(uy).to_degrees().rem_euclid(360.0);
            let q = place(*p);
            let (mut density, mut flags) = ([0i32; 4], [0i32; 4]);
            let props = call(image + NODE_PROPERTIES, &[q[0], q[1], density.as_mut_ptr() as u64, flags.as_mut_ptr() as u64])[0] & 0xff != 0;
            let mut sides = Vec::new();
            for side in [-1.0f32, 1.0] {
                let at = [p[0] + uy * 20.0 * side, p[1] - ux * 20.0 * side, p[2]];
                let qa = place(at);
                let mut node = [0u64; 4];
                let mut heading = [0f32; 4];
                let found = call(image + CLOSEST_NODE_HEADING, &[qa[0], qa[1], node.as_mut_ptr() as u64, heading.as_mut_ptr() as u64, 1])[0] & 0xff != 0;
                let np = unplace(&node);
                let off = ((np[0] - at[0]).powi(2) + (np[1] - at[1]).powi(2)).sqrt();
                let cross = ((heading[0] - route_h).rem_euclid(180.0) - 90.0).abs();
                sides.push(format!("{}: found {found} node ({:.0} {:.0}) {off:.0} m off, heading {:.0} (route {route_h:.0}, {:.0} from square)", if side < 0.0 { "right" } else { "left" }, np[0], np[1], heading[0], cross));
            }
            tracing::info!("bribes probe: point {i} ({:.0} {:.0}): properties {props} density {} flags {:#x}; {}", p[0], p[1], density[0], flags[0], sides.join("; "));
        }
        let handle: extern "win64" fn(usize, *mut u64, i32) = std::mem::transmute(image + ENTITY_HANDLE);
        let near: Vec<String> = vehicles_near(image, pos, 60.0)
            .iter()
            .map(|(m, at, entry)| {
                let mut v = [0u64; 2];
                handle(*entry, v.as_mut_ptr(), 2);
                let law = v != [0; 2] && call(image + IS_LAW_VEHICLE, &[v[0], v[1]])[0] & 0xff != 0;
                format!("{m:#018x} at ({:.0} {:.0}) class {}{}", at[0], at[1], call(image + CLASS_FROM_NAME, &[*m])[0] as u32, if law { " law" } else { "" })
            })
            .collect();
        tracing::info!("bribes probe: {} vehicles within 60 m: {}", near.len(), near.join(", "));
        // Every law vehicle within 800 m, by model and class (road cars noted).
        let law: Vec<String> = vehicles_near(image, pos, 800.0)
            .iter()
            .filter_map(|(m, at, entry)| {
                let mut v = [0u64; 2];
                handle(*entry, v.as_mut_ptr(), 2);
                (v != [0; 2] && call(image + IS_LAW_VEHICLE, &[v[0], v[1]])[0] & 0xff != 0).then(|| {
                    let class = call(image + CLASS_FROM_NAME, &[*m])[0] as u32;
                    if ![8, 13, 14, 15, 16].contains(&class) && *m != RIOT {
                        note_law_model(*m);
                    }
                    format!("{m:#018x} at ({:.0} {:.0}) class {class}", at[0], at[1])
                })
            })
            .collect();
        tracing::info!("bribes probe: {} law vehicles within 800 m: {}", law.len(), law.join(", "));
        // The officers' model: the people within 300 m the game calls police.
        let cops: Vec<String> = super::people_within(image, pos, 300.0)
            .into_iter()
            .filter(|(h, _, _)| call(image + IS_PED_A_COP, &[h[0], h[1]])[0] & 0xff != 0)
            .map(|(_, m, at)| format!("{m:#018x} at ({:.0} {:.0})", at[0], at[1]))
            .collect();
        tracing::info!("bribes probe: {} police officers within 300 m: {}", cops.len(), cops.join(", "));
    }
}

/// The clear's time to get away begins: the ceiling kept (unless the
/// look-away or the road keeps it), then 0, the police ignoring him.
///
/// # Safety
/// As `call`, on the hook's script thread.
unsafe fn start_grace(image: usize, me: [u64; 2], s: &mut State) {
    // SAFETY: by contract.
    unsafe {
        let other = s.look.is_some() || s.road.is_some();
        let ceiling = match s.grace {
            Some((_, c)) => c,
            None if other => -1,
            None => call(image + GET_MAX_WANTED, &[])[0] as u32 as i32,
        };
        if !other {
            call(image + SET_MAX_WANTED, &[0]);
            call(image + POLICE_IGNORE, &[me[0], me[1], 1]);
        }
        s.grace = Some((Instant::now() + Duration::from_secs(grace_secs()), ceiling));
        tracing::info!("bribes: {} s to get away; the wanted ceiling was {ceiling}", grace_secs());
    }
}

/// The ceiling the clear's time to get away kept, handed to a look-away or
/// a road bought in it (which put it back at their end).
fn take_grace_ceiling(s: &mut State) -> Option<i32> {
    let (end, c) = s.grace?;
    s.grace = Some((end, -1));
    (c >= 0).then_some(c)
}

/// Test: he is put 2.2 m from the driver's side of the nearest law vehicle
/// within 300 m that stands still, facing it.
///
/// # Safety
/// As `call`, on the hook's script thread.
unsafe fn to_patrol_car(image: usize, me: [u64; 2], pos: [f32; 3]) -> bool {
    // SAFETY: by contract, throughout.
    unsafe {
        let handle: extern "win64" fn(usize, *mut u64, i32) = std::mem::transmute(image + ENTITY_HANDLE);
        let mut best: Option<([u64; 2], [f32; 3], f32)> = None;
        for (_, at, entry) in vehicles_near(image, pos, 300.0) {
            let mut v = [0u64; 2];
            handle(entry, v.as_mut_ptr(), 2);
            if v == [0; 2] || call(image + IS_LAW_VEHICLE, &[v[0], v[1]])[0] & 0xff == 0 {
                continue;
            }
            let speed = f32::from_bits(call(image + SPEED, &[v[0], v[1]])[0] as u32);
            let d = ((at[0] - pos[0]).powi(2) + (at[1] - pos[1]).powi(2)).sqrt();
            tracing::info!("bribes test: a law vehicle at ({:.0} {:.0}), {d:.0} m off, speed {speed:.1}", at[0], at[1]);
            if speed <= 1.0 && best.is_none_or(|b| d < b.2) {
                best = Some((v, at, d));
            }
        }
        let Some((v, at, d)) = best else {
            tracing::info!("bribes test: no law vehicle standing still within 300 m");
            return false;
        };
        let h = f32::from_bits(call(image + GET_HEADING, &[v[0], v[1]])[0] as u32);
        let r = h.to_radians();
        let spot = [at[0] - r.cos() * 2.2, at[1] - r.sin() * 2.2, at[2]];
        let q = place(spot);
        call(image + SET_COORDS, &[me[0], me[1], q[0], q[1], 0, 0, 0, 0, 0]);
        let face = (-(at[0] - spot[0])).atan2(at[1] - spot[1]).to_degrees();
        call(image + SET_HEADING, &[me[0], me[1], f(face)]);
        let driver = call(image + PED_IN_SEAT, &[v[0], v[1], u64::from(u32::MAX)]);
        tracing::info!("bribes test: put by the patrol car at ({:.1} {:.1}), {d:.0} m from where he was, facing {face:.0}; its heading {h:.0}; an officer in the driver's seat: {}", at[0], at[1], driver[0] != 0);
        // Y pressed 1.5 s and 3.5 s on through the run's live input file.
        if let Some(live) = std::env::var_os("LARP_INPUT_LIVE").map(std::path::PathBuf::from) {
            let _ = std::thread::Builder::new().name("bribes steal".into()).spawn(move || {
                for wait in [1.5f32, 2.0] {
                    std::thread::sleep(Duration::from_secs_f32(wait));
                    let tmp = live.with_extension("tmp");
                    if std::fs::write(&tmp, "0s press Y 400\n").is_ok() {
                        let _ = std::fs::rename(&tmp, &live);
                    }
                }
            });
        }
        true
    }
}

/// The look-away begins: the ceiling kept to put back, then 0.
///
/// # Safety
/// As `call`, on the hook's script thread.
unsafe fn start_look(image: usize, me: [u64; 2], s: &mut State) {
    // SAFETY: by contract.
    unsafe {
        // (A look-away already on keeps the first ceiling; one bought in the
        // clear's time to get away takes the ceiling the clear kept.)
        let ceiling = s.look.map_or_else(|| take_grace_ceiling(s).unwrap_or_else(|| call(image + GET_MAX_WANTED, &[])[0] as u32 as i32), |l| l.1);
        call(image + SET_MAX_WANTED, &[0]);
        call(image + POLICE_IGNORE, &[me[0], me[1], 1]);
        let minutes = State::look_minutes();
        s.look = Some((Instant::now() + Duration::from_secs(minutes * 60), ceiling));
        tracing::info!("bribes: the police look away for {minutes} min; the wanted ceiling was {ceiling}");
        s.say(format!("The police will look away for {minutes} {}.", if minutes == 1 { "minute" } else { "minutes" }));
    }
}

/// A load or a new session: the look-away ends without a trace (not saved).
pub(crate) fn reset() {
    if let Ok(mut g) = STATE.lock() {
        if let Some(s) = g.as_mut() {
            if s.look.is_some() {
                tracing::info!("bribes: a load ends the look-away");
            }
            // (Ended on the next tick: the ceiling put back, the line shown.)
            if let Some((_, ceiling)) = s.look {
                s.look = Some((Instant::now(), ceiling));
            }
            if let Some((_, to, ceiling)) = s.road {
                s.road = Some((Instant::now(), to, ceiling));
            }
            if let Some((_, ceiling)) = s.grace {
                s.grace = Some((Instant::now(), ceiling));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boulevard(y: f32) -> Plan {
        surveyed(y, AHEAD, 100.)
    }

    fn surveyed(y: f32, length: f32, width: f32) -> Plan {
        let mut p = Plan { path: vec![[0., y, 0.], [0., y + length, 0.]], ..Plan::default() };
        // Northbound road, through junctions every 50 m on both sides.
        p.survey(|[x, y, z]| {
            if x.abs() > width { return None; }
            let cross = (y / 50.).round() * 50.;
            Some(if x.abs() < (cross - y).abs() { [0., y, z] } else { [x, cross, z] })
        });
        p
    }

    #[test]
    fn second_rows_require_continuous_arms_and_yield_to_new_junctions() {
        let short = surveyed(0., 310., 100.);
        assert_eq!((short.primary, short.spots.len()), (12, 20));
        let blocked = surveyed(0., 310., 27.);
        assert_eq!((blocked.primary, blocked.spots.len()), (12, 12));
        let mut posts = Vec::new();
        short.refresh(&mut posts, |_| unreachable!(), |_| unreachable!());
        for (i, p) in posts.iter_mut().enumerate() {
            p.car = [1, i as u64];
            p.officer = [2, i as u64];
            assert!(!short.in_traffic(p.spot.0));
        }
        assert_eq!(short.refresh(&mut posts, |_| unreachable!(), |_| unreachable!()), (0, 0, 0));
        let more = boulevard(0.);
        let mut reused = Vec::new();
        let changes = more.refresh(&mut posts, |_| unreachable!(), |post| reused.push(post.car));
        assert_eq!(changes, (8, 8, 8));
        assert_eq!(reused.len(), 8);
        assert_eq!(posts.len(), MAX_BLOCKS);
        assert!(posts.iter().all(|p| p.complete() && !p.secondary && p.spot.0[0].abs() < 20.));
        assert_eq!(more.refresh(&mut posts, |_| unreachable!(), |_| unreachable!()), (0, 0, 0));
    }

    #[test]
    fn twenty_staffed_posts_roll_forward_without_replacing_the_visible_pairs() {
        let first = boulevard(0.);
        assert!(first.spots.len() >= 20);
        let mut posts = Vec::new();
        assert_eq!(first.refresh(&mut posts, |_| unreachable!(), |_| unreachable!()), (MAX_BLOCKS, 0, 0));
        for (i, post) in posts.iter_mut().enumerate() {
            post.car = [1, i as u64];
            post.officer = [2, i as u64];
            assert!(first.safe(post.spot, post.secondary));
        }
        assert_eq!(first.refresh(&mut posts, |_| unreachable!(), |_| unreachable!()), (0, 0, 0));
        let mut moved = Vec::new();
        let (new, old, recycled) = boulevard(180.).refresh(&mut posts, |_| unreachable!(), |post| {
            assert!(post.spot.0[1] > 500.);
            moved.push(post.car);
        });
        assert_eq!(new, old);
        assert!(old > 0 && old < MAX_BLOCKS);
        assert_eq!(posts.len(), MAX_BLOCKS);
        assert_eq!(recycled, old);
        assert_eq!(moved.len(), recycled);
        assert!(posts.iter().all(|p| p.car[1] == p.officer[1] && p.complete()));
        for i in 0..MAX_BLOCKS {
            assert_eq!(posts.iter().filter(|p| p.car == [1, i as u64]).count(), 1);
        }
        assert_eq!(Plan::default().refresh(&mut posts, |_| {}, |_| unreachable!()), (0, MAX_BLOCKS, 0));
    }

    #[test]
    fn turn_retires_side_road_that_becomes_the_players_lane() {
        let pos = [0., 0., 0.];
        let to = [100., 50., 0.];
        let path = vec![pos, [0., 50., 0.], to];
        let next = Plan { path, ..Plan::default() };
        let mut posts = Vec::new();
        boulevard(0.).refresh(&mut posts, |_| unreachable!(), |_| unreachable!());
        assert!(posts.iter().any(|p| next.in_traffic(p.spot.0)));
        let (_, retired, _) = next.refresh(&mut posts, |_| {}, |_| unreachable!());
        assert!(retired > 0);
        assert!(posts.iter().all(|p| next.safe(p.spot, p.secondary) && !next.in_traffic(p.spot.0)));
        assert!(posts.iter().any(|p| p.spot.0[0] < 0. && p.spot.0[1] == 50.));
    }

    #[test]
    fn displaced_officers_and_cars_are_distinct_from_normal_grounding() {
        let post = Post { spot: ([30., 90., 2.], 180., [27., 90., 2., 270.]), car: [1; 2],
            officer: [2; 2], retry: 0, grounded: true, secondary: false, missed: 0, live: None };
        assert!(!post.displaced([30., 90., 3.], [27., 90., 3.]));
        assert!(post.displaced([37., 90., 3.], [27., 90., 3.]));
        assert!(post.displaced([30., 90., 3.], [27., 82., 3.]));
        assert!(post.displaced([30., 90., -5.], [27., 90., 3.]));
    }

    #[test]
    fn incomplete_pairs_cannot_be_recycled_or_respawn_in_front_of_driver() {
        let mut posts = Vec::new();
        boulevard(0.).refresh(&mut posts, |_| unreachable!(), |_| unreachable!());
        posts[0].car = [4, 5];
        let mut retired = Vec::new();
        let (_, old, moved) = boulevard(180.).refresh(&mut posts, |post| retired.push(post.car), |_| unreachable!());
        assert_eq!(moved, 0);
        assert_eq!(retired.len(), old);
        assert!(retired.contains(&[4, 5]));
        let mut plan = boulevard(0.);
        plan.spots = vec![([18., 15., 0.], 180., [15., 15., 0., 90.])];
        posts.clear();
        assert_eq!(plan.refresh(&mut posts, |_| unreachable!(), |_| unreachable!()), (0, 0, 0));
        assert!(!plan.in_traffic([0., 38., 12.]));
    }

    #[test]
    fn visible_side_street_survives_turns_and_needs_three_unseen_samples() {
        let mut p = boulevard(0.);
        let mut posts = Vec::new();
        p.refresh(&mut posts, |_| unreachable!(), |_| unreachable!());
        posts.truncate(1);
        posts[0].car = [1;2];
        posts[0].officer = [2;2];
        let old = posts[0].spot;
        let v = View { eye: [0.,-120.,0.], vehicle: Some(0.), camera: Some(0.), moving: true };
        p.path = vec![v.eye, [600.,-120.,0.]];
        p.view = Some(v);
        p.spots = vec![([105.,-69.,0.], 0., [105.,-72.,0.,0.])];
        p.primary = 1;
        for _ in 0..4 {
            p.refresh(&mut posts, |_| unreachable!(), |_| unreachable!());
            assert_eq!(posts[0].spot, old);
        }
        posts.truncate(1);
        p.spots.clear();
        p.view = Some(View { camera: Some(std::f32::consts::PI), ..v });
        for _ in 0..2 {
            p.refresh(&mut posts, |_| unreachable!(), |_| unreachable!());
            assert_eq!(posts[0].spot, old);
        }
        p.spots = vec![([105.,-69.,0.], 0., [105.,-72.,0.,0.])];
        let changes = p.refresh(&mut posts, |_| unreachable!(), |_| {});
        assert_eq!(changes, (1,1,1));
        assert_eq!(posts[0].spot, p.spots[0]);
    }

    #[test]
    fn borrowing_a_patrol_checks_its_source_before_and_after_a_pan() {
        let survey = View { eye: [0.;3], vehicle: Some(0.), camera: Some(0.), moving: true };
        let pan = View { eye: [0., 6., 0.], camera: Some(std::f32::consts::FRAC_PI_2), ..survey };
        let destination = ([140., -140., 0.], 0., [140., -137., 0., 0.]);
        assert!(survey.can_place(destination) && pan.can_place(destination));
        assert!(!pan.can_borrow(survey, [0., 154., 0.]));
        assert!(!pan.can_borrow(survey, [-150., 0., 0.]));
        assert!(!pan.can_borrow(survey, [32., -11., 0.]));
        assert!(pan.can_borrow(survey, [200., -140., 0.]));
        assert!(!pan.can_borrow(survey, [f32::NAN; 3]));
        assert!(!View { eye: [f32::NAN; 3], ..pan }.can_borrow(survey, destination.0));
    }

    #[test]
    fn ending_a_fare_keeps_visible_pairs_and_late_solo_results() {
        let view = View { eye: [0.;3], camera: Some(0.), vehicle: None, moving: false };
        let facing = Some([0., 185., 0.]);
        let behind = Some([0., -190., 0.]);
        assert!(view.keep_in_sight(behind, facing));
        assert!(view.keep_in_sight(facing, behind));
        assert!(view.keep_in_sight(None, facing));
        assert!(view.keep_in_sight(Some([0., -40., 0.]), None));
        assert!(!view.keep_in_sight(behind, behind));
        assert!(!view.keep_in_sight(None, None));
    }

    #[test]
    fn orphan_cleanup_follows_the_live_camera_and_the_officers_position() {
        let forward = View { eye: [0.; 3], vehicle: None, camera: Some(0.), moving: false };
        let reversed = View { camera: Some(std::f32::consts::PI), ..forward };
        let at = Some([2., -135., 0.]);
        assert!(!forward.keep_in_sight(None, at));
        assert!(reversed.keep_in_sight(None, at));
        assert!(View { camera: None, ..forward }.keep_in_sight(None, at));
        assert!(forward.keep_in_sight(None, Some([2., -95., 0.])));
    }

    #[test]
    fn camera_pan_during_creation_preserves_only_the_requested_car() {
        let view = View { eye: [0.;3], vehicle: Some(0.), camera: Some(0.), moving: true };
        let spot = ([-150.,0.,0.], 0., [-147.,0.,0.,0.]);
        assert!(view.can_place(spot));
        let pan = View { camera: Some(std::f32::consts::FRAC_PI_2), ..view };
        assert!(!pan.can_place(spot));
        let mut plan = Plan { view: Some(pan), path: vec![view.eye, [0.,500.,0.]],
            pending_car: Some(spot), ..Plan::default() };
        let pending = Post { spot, secondary: false, car: [0;2], officer: [0;2],
            retry: 5000, grounded: false, missed: 0, live: None };
        let other = ([-195.,0.,0.], 0., [-192.,0.,0.,0.]);
        let mut posts = vec![pending, Post { spot: other, ..pending }];
        let mut released = Vec::new();
        plan.refresh(&mut posts, |p| released.push(p.spot), |_| unreachable!());
        assert_eq!(released, [other]);
        assert_eq!(posts.len(), 1);
        assert_eq!(posts[0].spot, spot);
        plan.pending_car = None;
        posts[0].car = [1;2];
        plan.refresh(&mut posts, |_| unreachable!(), |_| unreachable!());
        assert_eq!(posts[0].missed, 0);
        plan.view = Some(view);
        for i in 1..=2 {
            plan.refresh(&mut posts, |_| unreachable!(), |_| unreachable!());
            assert_eq!(posts[0].missed, i);
        }
        plan.refresh(&mut posts, |p| released.push(p.spot), |_| unreachable!());
        assert_eq!(released, [other, spot]);
        assert!(posts.is_empty());
        // A turn onto the actual side road must still clear the lane.
        let lane = ([0.,45.,0.], 0., [3.,45.,0.,0.]);
        plan.pending_car = Some(lane);
        posts.push(Post { spot: lane, ..pending });
        plan.refresh(&mut posts, |p| released.push(p.spot), |_| unreachable!());
        assert_eq!(released.last(), Some(&lane));
        assert!(posts.is_empty());
    }

    #[test]
    fn a_displaced_pair_cannot_disappear_while_either_actor_is_still_in_view() {
        let view = View { eye: [0.;3], vehicle: Some(0.), camera: Some(0.), moving: true };
        let plan = Plan { view: Some(view), path: vec![view.eye, [0.,500.,0.]], ..Plan::default() };
        let spot = ([-150.,0.,0.], 0., [-147.,0.,0.,0.]);
        assert!(view.can_place(spot));
        let mut posts = vec![Post { spot, secondary: true, car: [1;2], officer: [2;2],
            retry: 0, grounded: true, missed: 2, live: None }];
        for live in [(spot.0, [-147.,25.,0.]), ([-90.,0.,0.], [-147.,0.,0.]), (spot.0, [f32::NAN;3])] {
            posts[0].live = Some(live);
            plan.refresh(&mut posts, |_| unreachable!(), |_| unreachable!());
            assert_eq!(posts[0].missed, 0);
            posts[0].live = None;
            for i in 1..=2 {
                plan.refresh(&mut posts, |_| unreachable!(), |_| unreachable!());
                assert_eq!(posts[0].missed, i);
            }
        }
        // A patrol knocked directly into the travel lane is the exception.
        posts[0].live = Some(([0.,50.,0.], [-147.,0.,0.]));
        let mut released = false;
        plan.refresh(&mut posts, |_| released = true, |_| unreachable!());
        assert!(released && posts.is_empty());
    }

    #[test]
    fn displaced_post_return_requires_a_clear_approach_and_two_unseen_actors() {
        let v = View { eye: [0.;3], vehicle: Some(0.), camera: Some(0.), moving: true };
        let mut p = Plan { path: vec![v.eye, [0.,500.,0.]], view: Some(v), ..Plan::default() };
        let mut post = Post { spot: ([-150.,0.,0.], 0., [-147.,0.,0.,0.]), secondary: true,
            car: [1;2], officer: [2;2], retry: 0, grounded: true, missed: 3,
            live: Some(([-158.,0.,0.], [-151.,0.,0.])) };
        assert!(p.return_view(&post).is_some());
        post.missed = 2;
        assert!(p.return_view(&post).is_none());
        post.missed = 3;
        post.live = Some(([-158.,0.,0.], [-147.,30.,0.]));
        assert!(p.return_view(&post).is_none());
        post.live = Some(([-158.,0.,0.], [-151.,0.,0.]));
        // The nose and camera still point north as the route turns west.
        p.path = vec![v.eye, [-500.,0.,0.]];
        assert!(v.can_place(post.spot));
        assert!(p.return_view(&post).is_none());
    }

    #[test]
    fn primary_junction_waits_for_both_members_of_a_safe_reserve_to_leave_view() {
        let v = View { eye: [150.,120.,0.], vehicle: None, camera: Some(0.), moving: false };
        let junction = ([35.,50.,0.], 0., [32.,50.,0.,0.]);
        let mut plan = Plan { path: vec![[0.;3], [0.,500.,0.]], view: Some(v),
            spots: vec![junction], primary: 1, ..Plan::default() };
        let mut posts = vec![Post { spot: ([30.,250.,0.], 0., [27.,250.,0.,0.]),
            car: [1;2], officer: [2;2], retry: 0, grounded: true, secondary: false, missed: 0, live: None }; MAX_BLOCKS];
        let reserve = ([-60.,144.,0.], 0., [-60.,147.,0.,0.]);
        posts[0].spot = reserve;
        posts[0].secondary = true;
        assert!(plan.safe(reserve, true) && plan.candidate(junction, false));
        assert!(!v.protected(reserve.0) && v.protected([-60.,147.,0.]));
        let away = View { camera: Some(-std::f32::consts::FRAC_PI_2), ..v };
        // A quick look back at the officer must restart the count.
        for view in [v, away, away, v, away, away] {
            plan.view = Some(view);
            assert_eq!(plan.refresh(&mut posts, |_| unreachable!(), |_| unreachable!()), (0,0,0));
            assert_eq!(posts[0].spot, reserve);
        }
        assert_eq!(plan.refresh(&mut posts, |_| unreachable!(), |_| {}), (1,1,1));
        assert_eq!(posts.last().unwrap().spot, junction);
    }

    #[test]
    fn reserve_waiting_for_an_officer_rechecks_the_return_lane() {
        let eye = [0., 0., 0.];
        let spot = ([4., -180., 0.], 0., [7., -180., 0., 0.]);
        let view = View { eye, camera: Some(0.), vehicle: Some(0.), moving: true };
        let mut plan = Plan { view: Some(view), path: vec![eye, [0., 500., 0.]],
            recent_road: vec![[0., -209., 0.], [0., -163., 0.]], ..Plan::default() };
        assert!(view.can_place(spot) && plan.safe(spot, true) && plan.on_return_lane(spot, true));
        let mut posts = vec![Post { spot, secondary: true, car: [1;2], officer: [0;2],
            retry: 0, grounded: true, missed: 0, live: None }];
        plan.pending_officer = Some(spot);
        plan.refresh(&mut posts, |_| unreachable!(), |_| unreachable!());
        assert_eq!(posts[0].missed, 0);
        plan.pending_officer = None;
        plan.view = Some(View { camera: Some(std::f32::consts::PI), ..view });
        plan.refresh(&mut posts, |_| unreachable!(), |_| unreachable!());
        assert_eq!(posts[0].missed, 0);
        plan.view = Some(view);
        for count in 1..=2 {
            plan.refresh(&mut posts, |_| unreachable!(), |_| unreachable!());
            assert_eq!(posts[0].missed, count); // no new officer request
        }
        let mut retired = Vec::new();
        plan.refresh(&mut posts, |p| retired.push(p.spot), |_| unreachable!());
        assert_eq!(retired, [spot]);
        assert!(posts.is_empty());
    }

    #[test]
    fn chauffeur_departure_keeps_the_nearby_return_street_open() {
        // 205227-463. The chauffeur faced southwest at the curb, then
        // doubled back north through all five of these reserve positions.
        let eye = [-1062.23, -2028.09, 2.28];
        let marker = [-345., 2228., 0.];
        let view = View { eye, camera: Some(-2.01079), vehicle: Some(2.64), moving: false };
        let mut plan = Plan { view: Some(view), path: drive_path(eye, marker, None, view.vehicle),
            recent_road: vec![eye], ..Plan::default() };
        let lane = [
            ([-1183.33,-1917.76,2.85], 202., [-1180.54,-1916.65,2.85,0.]),
            ([-1194.01,-1980.93,2.31], 175., [-1191.02,-1981.19,2.31,0.]),
            ([-1190.72,-1958.38,2.72], 198., [-1187.87,-1957.43,2.72,0.]),
            ([-1205.89,-2059.21,2.27], 131., [-1203.93,-2061.47,2.27,0.]),
            ([-1200.87,-2025.52,2.21], 126., [-1199.09,-2027.94,2.21,0.]),
        ];
        // 061919. The next sweep placed officers just beyond 180 m
        // on the very same road, then had to remove them in view.
        let farther = [
            ([-1185.22,-1881.87,2.91], 0., [-1182.60,-1880.41,2.91,0.]),
            ([-1137.18,-1847.81,2.55], 0., [-1134.26,-1848.48,2.55,0.]),
            ([-1126.95,-1815.30,2.64], 0., [-1124.34,-1816.78,2.64,0.]),
        ];
        assert!(lane.iter().all(|&p| plan.candidate(p, true)));
        plan.facing_away = view.facing_away(marker);
        assert!(plan.facing_away && !View { vehicle: None, ..view }.facing_away(marker));
        assert!(lane.iter().all(|&p| !plan.candidate(p, true)));
        plan.spots.extend(lane);
        plan.spots.extend(farther);
        let distant = ([-1442.,-2028.,2.], 0., [-1445.,-2028.,2.,0.]);
        plan.spots.push(distant);
        let mut posts = Vec::new();
        plan.refresh(&mut posts, |_| unreachable!(), |_| unreachable!());
        assert_eq!(posts.iter().map(|p| p.spot).collect::<Vec<_>>(), [distant]);
        // Pulling farther away cannot immediately reopen the original curb.
        plan.path = drive_path([-1122.39,-2093.36,3.03], marker, None, view.vehicle);
        plan.recent_road.push(plan.path[0]);
        assert!(flat(plan.path[0], lane[0].0) > 2. * HAZARD_DISTANCE);
        assert!(plan.on_return_lane(lane[0], true));
        assert!(!plan.on_return_lane(lane[0], false));
    }

    #[test]
    fn turning_north_does_not_reopen_the_street_mid_corner() {
        let marker = [-345., 2228., 0.];
        let eye = [-1204.14, -2147.46, 3.74];
        let road = [[-1062.18,-2027.96,2.28], [-1192.9,-2148.69,3.69], eye];
        let view = View { eye, vehicle: Some(1.1), camera: Some(1.64457), moving: true };
        assert!(!view.facing_away(marker));
        let plan = Plan { path: drive_path(eye, marker, Some(road[1]), view.vehicle),
            view: Some(view), facing_away: view.returning(marker, &road), ..Plan::default() };
        let spot = ([-1205.5,-2012.9,2.23],0.,[-1206.37,-2015.77,2.23,0.]);
        assert!(plan.on_return_lane(spot, true));
        assert!(!plan.on_return_lane(spot, false));
        let back = View { eye: [-1192.84,-1971.12,3.13], vehicle: Some(0.), ..view };
        assert!(!back.returning(marker, &road));
    }

    #[test]
    fn a_hairpin_can_put_the_recent_lane_ahead_of_the_vehicle() {
        let eye = [-1210.62,-2139.81,3.75];
        let marker = [-345.,2228.,0.];
        let view = View { eye, vehicle: Some(0.46), camera: Some(0.94379), moving: true };
        let spot = ([-1100.80,-2073.33,1.85], 48., [-1102.81,-2075.55,1.85,0.]);
        let mut plan = Plan { path: drive_path(eye, marker, None, view.vehicle),
            view: Some(view), facing_away: view.facing_away(marker), ..Plan::default() };
        assert!(!plan.facing_away && plan.clearance(spot.0).1 > 0.);
        assert!(plan.candidate(spot, true));
        plan.recent_road = vec![[-1093.11,-2062.71,2.16], [-1101.74,-2073.14,2.50]];
        assert!(!plan.candidate(spot, true));
        for point in &mut plan.recent_road { point[2] += 7.; }
        assert!(plan.candidate(spot, true), "a different level is still clear");
    }

    #[test]
    fn reroute_keeps_the_recent_furia_lane_open_for_a_u_turn() {
        // Run 114612-029: the player had passed this reserve only 14 s
        // earlier. Its car was 7.2 m from the driven lane, 242 m behind.
        let eye = [891.64, -1202.04, 7.72];
        let view = View { eye, camera: Some(0.27856), vehicle: Some(0.27856), moving: true };
        let spot = ([950.91, -1436.25, 3.83], 17., [948.04, -1437.12, 3.83, 0.]);
        let mut plan = Plan { path: drive_path(eye, [653.5,-640.5,14.3], None, view.vehicle),
            view: Some(view), spots: vec![spot], ..Plan::default() };
        assert!(plan.candidate(spot, true));
        for pos in [[947.01,-1449.57,4.02], [941.26,-1428.03,4.11], [926.91,-1374.21,4.40],
                    [921.78,-1350.99,4.08], [910.63,-1304.02,3.92], [901.63,-1251.02,5.05], eye] {
            record_road(&mut plan.recent_road, pos);
        }
        assert!(!plan.candidate(spot, true));
        let empty = Post { spot, secondary: true, car: [0;2], officer: [0;2],
            retry: 0, grounded: false, missed: 0, live: None };
        let mut posts = vec![empty];
        plan.refresh(&mut posts, |p| assert!(!p.complete()), |_| unreachable!());
        assert!(posts.is_empty(), "an unstaffed slot must not be filled on the return lane");
        plan.pending_car = Some(spot);
        posts.push(empty);
        plan.refresh(&mut posts, |_| unreachable!(), |_| unreachable!());
        assert_eq!(posts.len(), 1);
        plan.pending_car = None;
        plan.view = Some(View { camera: Some(std::f32::consts::PI), ..view });
        posts[0] = Post { car: [1;2], officer: [2;2], missed: 2, ..empty };
        plan.refresh(&mut posts, |_| unreachable!(), |_| unreachable!());
        assert_eq!((posts[0].spot, posts[0].missed), (spot, 0));
    }

    #[test]
    fn rear_reserves_check_both_actors_and_interpolated_road_height() {
        let view = View { eye: [0.;3], camera: Some(0.), vehicle: Some(0.), moving: true };
        let mut plan = Plan { path: vec![view.eye, [0.,500.,0.]], view: Some(view),
            recent_road: vec![[0.,-190.,2.], [0.,-130.,10.]], ..Plan::default() };
        let spot = |x: f32, z: f32| ([x,-160.,z], 0., [x-3.,-160.,z,0.]);
        assert!(!plan.candidate(spot(8., 6.), true)); // on the ramp
        assert!(!plan.candidate(spot(16.5, 6.), true)); // only the officer intrudes
        assert!(plan.candidate(spot(18., 6.), true)); // clear beside it
        assert!(plan.candidate(spot(8., 0.), true)); // under the ramp
        plan.recent_road = vec![[0.,-190.,0.], [0.,-130.,0.]];
        assert!(plan.candidate(spot(8., 6.), true)); // above the road
        let ahead = ([160.,20.,0.], 0., [157.,20.,0.,0.]);
        plan.recent_road = vec![[160.,0.,0.], [160.,40.,0.]];
        plan.view = Some(View { camera: Some(std::f32::consts::PI), ..view });
        assert!(plan.candidate(ahead, true), "forward deployment must not change");
    }

    #[test]
    fn recent_road_is_bounded_and_never_bridges_a_teleport() {
        let mut road = Vec::new();
        for i in 0..=200 {
            record_road(&mut road, [0., i as f32 * 2., 3.]);
        }
        assert_eq!(road[0], [0.,80.,3.]);
        for _ in 0..200 { record_road(&mut road, [0.,400.5,3.]); }
        assert_eq!(road.len(), 161);
        record_road(&mut road, [0.,600.,3.]);
        assert_eq!(road, [[0.,600.,3.]]);
        record_road(&mut road, [0.,600.,13.]);
        assert_eq!(road, [[0.,600.,13.]]);
    }

    #[test]
    fn merge_recorded_in_225640_stays_open_even_with_camera_turned_away() {
        for (eye, angle, at) in [
            ([965.,-1520.,6.], 25.8_f32, [944.,-1411.,5.]),
            ([965.,-1520.,6.], 25.8, [929.,-1375.,5.]),
            ([864.,-1090.,18.], 15., [684.,-662.,14.]),
            ([878.,-1142.,13.], 14., [661.,-657.,14.]),
            ([954.,-1466.,4.], 17., [731.,-758.,10.]),
        ] {
            let view = View { eye, vehicle: Some(angle.to_radians()), camera: Some(std::f32::consts::PI), moving: true };
            let spot = (at, 0., [at[0]+3., at[1], at[2], 0.]);
            assert!(!view.can_place(spot));
            let plan = Plan { view: Some(view), path: drive_path(eye, [-183.,2346.,0.], None, view.vehicle), ..Plan::default() };
            let mut posts = vec![Post { spot, secondary: true, car: [1;2], officer: [2;2], retry: 0, grounded: true, missed: 2, live: None }];
            plan.refresh(&mut posts, |_| {}, |_| unreachable!());
            assert!(posts.is_empty(), "an offscreen ramp obstruction was recycled in place");
        }
    }

    #[test]
    fn survey_excludes_camera_and_car_lane_before_filling_twenty() {
        let v = View { eye: [0.;3], vehicle: Some(0.), camera: Some(0.), moving: true };
        let mut p = Plan { path: drive_path(v.eye, [0.,1000.,0.], None, v.vehicle), view: Some(v), ..Plan::default() };
        p.survey(|[x,y,z]| {
            let cross = (y/50.).round()*50.;
            Some(if x.abs() < (cross-y).abs() { [0.,y,z] } else { [x,cross,z] })
        });
        assert_eq!(p.spots.len(), MAX_BLOCKS);
        // A full fleet of rear reserves alone left the driver with no
        // officers to pass in 183606. Cover both sides of the road ahead.
        for side in [-1., 1.] {
            assert!(p.spots[..p.primary].iter().any(|s| s.0[0] * side >= 32. && s.0[1] > VIEW_DISTANCE));
        }
        for (i, &spot) in p.spots.iter().enumerate() {
            let [x,y,z,_] = spot.2;
            assert!(v.can_staff(spot, i >= p.primary) && !p.in_traffic(spot.0));
            assert!(!v.protected(spot.0) && !v.protected([x,y,z]));
            if i >= p.primary { assert!(v.can_place(spot)); }
        }
        assert!(v.protected([50.,200.,0.]));
        assert!(v.protected([0.,-80.,0.]));
        assert!(!v.can_place(([12.,500.,0.],0.,[9.,500.,0.,0.])));
        let side = View { camera: Some(std::f32::consts::FRAC_PI_2), ..v };
        assert!(side.protected([-245.,0.,0.]));
        assert!(!side.protected([245.,0.,0.]));
        assert!(View { camera: None, ..v }.protected([0.,-300.,0.]));
    }

    #[test]
    fn distant_posts_require_a_through_road_and_a_connected_level_side_street() {
        let v = View { eye: [0.;3], vehicle: Some(0.), camera: Some(0.), moving: true };
        let survey = |ends: bool, gap: bool, raised: bool| {
            let mut p = Plan { path: vec![v.eye, [0.,600.,0.]], view: Some(v), ..Plan::default() };
            p.survey(|[x,y,z]| {
                if x.abs() < 5. { return (!ends || y <= 450.).then_some([0.,y,z]); }
                if gap && x.abs() < 25. { return None; }
                Some([x,450.,if raised && x.abs() < 25. { z + 6. } else { z }])
            });
            p
        };
        assert_eq!(survey(true, false, false).primary, 0);
        assert_eq!(survey(false, true, false).primary, 0);
        assert_eq!(survey(false, false, true).primary, 0);
        let mut plan = survey(false, false, false);
        assert_eq!(plan.primary, 2);
        let spot = plan.spots[0];
        assert!(!plan.candidate(spot, true), "reserve cannot bypass the merge cone");
        let mut posts = Vec::new();
        plan.refresh(&mut posts, |_| unreachable!(), |_| unreachable!());
        assert!(posts.iter().any(|p| p.spot == spot && !p.secondary));
        // Turning the nose onto the placement disqualifies it even if
        // the last recorded movement was straight through the junction.
        let nose = (-spot.0[0]).atan2(spot.0[1]);
        plan.view = Some(View { vehicle: Some(nose), ..v });
        assert!(!plan.candidate(spot, false));
        assert!(!plan.view.unwrap().can_staff(spot, false));
        let near = View { eye: [0.,150.,0.], ..v };
        assert!(!near.can_staff(spot, false));
        plan.view = Some(near);
        plan.spots.clear();
        posts.retain(|p| p.spot == spot);
        posts[0].car = [1; 2];
        posts[0].officer = [2; 2];
        for _ in 0..4 {
            plan.refresh(&mut posts, |_| unreachable!(), |_| unreachable!());
            assert_eq!(posts[0].missed, 0);
        }
    }

    #[test]
    fn staffed_junction_survives_the_radial_boundary_but_not_a_turn_into_its_lane() {
        let spot = ([39.,500.,0.], 0., [36.,500.,0.,0.]);
        let mut posts = vec![Post { spot, secondary: false, car: [1;2], officer: [2;2],
            retry: 0, grounded: true, missed: 22, live: None }];
        let survey = |x,y| {
            let v = View { eye: [x,y,0.], camera: Some(0.), vehicle: Some(0.), moving: true };
            Plan { path: vec![v.eye, [x,y+760.,0.]], view: Some(v), ..Plan::default() }
        };
        assert!(survey(0.,0.).candidate(spot, false));
        for (x,y) in [(-21.,50.), (-21.,60.), (-21.,70.), (0.,126.)] {
            let plan = survey(x,y);
            assert!(!plan.candidate(spot, false));
            plan.refresh(&mut posts, |_| unreachable!(), |_| unreachable!());
            assert_eq!(posts[0].spot, spot);
            assert!(posts[0].missed >= 3);
        }
        let mut turning = posts.clone();
        survey(36.,80.).refresh(&mut turning, |_| {}, |_| unreachable!());
        assert!(turning.is_empty());
        survey(0.,130.).refresh(&mut posts, |_| unreachable!(), |_| unreachable!());
        assert_eq!(posts[0].missed, 0);
    }

    #[test]
    fn full_queue_yields_only_unstarted_reserves_and_staffs_the_new_junction_first() {
        let v = View { eye: [0.;3], vehicle: Some(0.), camera: Some(0.), moving: true };
        let corner = ([34.,450.,0.], 0., [31.,450.,0.,270.]);
        let mut plan = Plan { view: Some(v), path: vec![v.eye, [0.,600.,0.]],
            spots: vec![corner], primary: 1, ..Plan::default() };
        let mut posts: Vec<_> = (0..MAX_BLOCKS).map(|i| {
            let x = 120. + 24. * (i % 10) as f32;
            let y = -120. - 24. * (i / 10) as f32;
            Post { spot: ([x,y,0.], 0., [x-3.,y,0.,270.]), secondary: true, car: [0;2],
                officer: [0;2], retry: 0, grounded: false, missed: 0, live: None }
        }).collect();
        let pending = posts.last().unwrap().spot;
        plan.pending_car = Some(pending);
        assert_eq!(plan.refresh(&mut posts, |_| unreachable!(), |_| unreachable!()), (1,1,0));
        assert_eq!(posts.len(), MAX_BLOCKS);
        assert!(posts.iter().any(|p| p.spot == pending));
        let next = v.next_post(&posts, 10).unwrap();
        assert_eq!(posts[next].spot, corner);
        posts[0].car = [1;2];
        assert_eq!(v.next_post(&posts, 10), Some(0));
        posts[0].retry = 20;
        assert_eq!(v.next_post(&posts, 10), Some(next));
    }

    #[test]
    fn a_broken_interchange_cannot_consume_unbounded_junction_probes() {
        let v = View { eye: [0.;3], vehicle: Some(0.), camera: Some(0.), moving: true };
        let mut plan = Plan { view: Some(v), path: vec![v.eye, [0.,AHEAD,0.]], ..Plan::default() };
        let checks = std::cell::Cell::new(0);
        plan.survey(|[x,y,z]| {
            // The road has nodes at every survey point but none before or
            // after those points. Every apparent crossing fails validation.
            if x == 0. && (y.rem_euclid(10.) - 5.).abs() > 1. {
                checks.set(checks.get() + 1);
                return None;
            }
            Some([x,y,z])
        });
        assert_eq!(plan.primary, 0);
        assert_eq!(checks.get(), MAX_BLOCKS * 3);
    }

    #[test]
    fn staffed_corner_tolerates_outward_drift_but_never_moves_into_the_lane() {
        let v = View { eye: [-26.,0.,0.], vehicle: Some(0.), camera: Some(0.), moving: true };
        let mut plan = Plan { view: Some(v), path: vec![v.eye, [-26.,600.,0.]], ..Plan::default() };
        let spot = ([34.,450.,0.], 0., [31.,450.,0.,270.]);
        let mut posts = vec![Post { spot, car: [1;2], officer: [2;2], grounded: true,
            retry: 0, secondary: false, missed: 3, live: Some((spot.0, [31.,450.,0.])) }];
        assert!(!plan.candidate(spot, false), "new placements still require the narrow strip");
        assert_eq!(plan.refresh(&mut posts, |_| unreachable!(), |_| unreachable!()), (0,0,0));
        let nose = (v.eye[0] - spot.0[0]).atan2(spot.0[1] - v.eye[1]);
        plan.view = Some(View { vehicle: Some(nose), ..v });
        assert_eq!(plan.refresh(&mut posts, |_| {}, |_| unreachable!()), (0,1,0));
        assert!(posts.is_empty());
    }

    #[test]
    fn sparse_waterfront_prefers_verified_distant_crossings_to_the_merge() {
        let v = View { eye: [0.;3], vehicle: Some(0.), camera: Some(0.), moving: false };
        let mut plan = Plan { view: Some(v), path: vec![[0.;3], [0.,AHEAD,0.]], ..Plan::default() };
        plan.survey(|[x,y,z]| (x < -295.).then_some([x,(y/64.).round()*64.,z]));
        assert_eq!(plan.spots.len(), MAX_BLOCKS);
        assert!(plan.spots.iter().all(|&s| !plan.approaching(s) && v.can_place(s)));
    }

    #[test]
    fn a_stationary_survey_finds_feeders_between_the_original_rows() {
        let v = View { eye: [0.; 3], camera: Some(0.), vehicle: Some(0.), moving: false };
        let mut plan = Plan { path: vec![v.eye, [0., AHEAD, 0.]], view: Some(v), ..Plan::default() };
        // Behind the stopped car, midway between the 128 and 160 m rows.
        let road = |[x,y,z]: Point| ((y + 144.).abs() < 3.).then_some([x, -144., z]);
        plan.reserves(road);
        assert!(plan.spots.is_empty());
        plan.reserve_phase = 1;
        plan.reserves(road);
        assert!(!plan.spots.is_empty());
        assert!(plan.spots.iter().all(|&p| plan.candidate(p, true) && !plan.in_traffic(p.0)));
        plan.view = Some(View { camera: Some(std::f32::consts::PI), ..v });
        assert!(!plan.candidate(plan.spots[0], true));
    }

    #[test]
    fn quarter_step_feeders_need_no_extra_probes_or_change_to_visibility() {
        let v = View { eye: [0.; 3], camera: Some(0.), vehicle: Some(0.), moving: false };
        let mut plan = Plan { path: vec![v.eye, [0., AHEAD, 0.]], view: Some(v), ..Plan::default() };
        // A narrow road between the original and half-step rows. The second
        // node on the same cross street must still be available.
        let feeder = |[x,y,z]: Point| ((y + 136.).abs() < 3.).then_some([x, -136., z]);
        for phase in 0..4 {
            plan.reserve_phase = phase;
            plan.reserves(feeder);
            assert!(plan.spots.is_empty());
        }
        plan.reserve_phase = 4;
        plan.reserves(feeder);
        assert!(!plan.spots.is_empty());
        assert!(plan.spots.iter().all(|&spot| plan.candidate(spot, true) && !v.protected(spot.0)));
        plan.spots.clear();
        plan.view = Some(View { camera: Some(std::f32::consts::PI), ..v });
        plan.reserves(feeder);
        assert!(plan.spots.iter().all(|s| flat(s.0, v.eye) > 375.));
    }

    #[test]
    fn feeder_streets_supply_reserves_without_blocking_the_drivers_road() {
        let mut plan = Plan { path: vec![[0.; 3], [0., AHEAD, 0.]], ..Plan::default() };
        // A gap around the main avenue means no crossing can be assumed.
        plan.survey(|[x,y,z]| (x.abs() >= 48.).then_some([x, (y / 64.).round() * 64., z]));
        assert_eq!(plan.primary, 0);
        assert_eq!(plan.spots.len(), MAX_BLOCKS);
        assert!(plan.spots.iter().all(|&p| plan.safe(p, true) && !plan.in_traffic(p.0)));
        plan.spots.clear();
        plan.reserves(|[_,y,z]| Some([68.,y,z]));
        assert!(plan.spots.is_empty(), "a parallel road alone cannot serve as a crossing");
        plan.reserves(|[x,y,z]| Some([x,y,z+18.]));
        assert!(plan.spots.is_empty());
    }

    #[test]
    fn active_marker_uses_vehicle_heading_at_rest_then_tracks_the_driver() {
        // Reproduce the player's 4 km marker without accessing route slots.
        let p = [966., -1519., 6.];
        let end = [-183., 2346., 0.];
        let stopped = drive_path(p, end, None, Some(0.));
        assert_eq!(stopped[1], [966., -759., 6.]);
        let foot = drive_path(p, end, None, None);
        assert!(foot[1][0] < p[0] && foot[1][1] > p[1]);
        assert!((flat(foot[1], p) - AHEAD).abs() < 0.01);
        assert_eq!(drive_path(p, end, None, Some(f32::NAN)), foot);
        let turned = drive_path(p, end, Some([956., -1519., 6.]), Some(0.));
        assert!((turned[1][0] - p[0] - AHEAD).abs() < 0.01);
    }

    #[test]
    fn survey_uses_actual_travel_and_skips_overpasses() {
        let pos = [0.; 3];
        let to = [0., 400., 0.];
        let path = drive_path(pos, to, Some([-10., 0., 0.]), Some(0.));
        let mut plan = Plan { path, ..Plan::default() };
        assert!(plan.in_traffic([55., 0., 0.]));
        assert!(!plan.in_traffic([0., 55., 0.]));
        plan.survey(|[x,y,_]| Some([x, y, if y.abs() > 10. { 8. } else { 0. }]));
        assert!(plan.spots.is_empty());
    }

    #[test]
    fn prices() {
        assert_eq!([0, 1, 2, 3, 4, 5].map(clear_price), [0, 5_000, 10_000, 20_000, 40_000, 80_000]);
        assert!(is_ours(CLEAR) && is_ours(LOOK) && is_ours(ROAD) && !is_ours(0x4247_0001));
        // $5,000 and $10 a metre, to the nearest $500, at most $60,000.
        assert_eq!([0.0, 100.0, 640.0, 1234.0, 6000.0].map(road_price), [5_000, 6_000, 11_500, 17_500, 60_000]);
        assert_eq!(distance_text(640.0), "640 m");
        assert_eq!(distance_text(1234.0), "1.2 km");
        assert!(detail(CLEAR).is_some_and(|d| !d.1.contains('!')) && detail(LOOK).is_some());
    }
}
