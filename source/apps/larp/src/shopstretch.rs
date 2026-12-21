//! Feasibility tests for the owner's stretch goals (a yacht, the cruise
//! ship, staff, a club; phone-mod\STRETCH.md). A child of shoprooms: it
//! makes vehicles and peds the way the rooms make props (on the maker
//! thread, with one frame of the scripts' Native module pushed so its own
//! task type is used, the task pinned until done) and every request passes
//! the same guard on the title's 400-entry script entity table. Nothing
//! runs unless `LARP_STRETCH` is set; nothing is kept or saved.
//!
//! `LARP_STRETCH=<step>@<world s>|...`, a step being
//! - `obj:<model>:x,y,z,h[:snap]`: an object (a test prop of the rooms;
//!   left where it is put unless `snap`);
//! - `veh:<model>:x,y,z,h` / `ped:<model>:x,y,z,h`: a vehicle or a ped
//!   (heading degrees, 0 north, counter-clockwise);
//! - slide:0xkey:x,y,z:metres[:heading]: make a temporary copy, move it
//!   along world X, return it and release it. Only a staged copy is eligible.
//! - view:x,y,z:x,y,z: fixed camera for comparing a copy to its background.
//! - `attach:<obj model>:<veh n>:ox,oy,oz[:collide]`: the object (made by
//!   an obj step) attached to vehicle n (0 the first made) at that offset;
//! - `drive:<veh n>`: the player put in its driver's seat, engine on;
//! - `put:x,y,z`: the player put there (does he stand on what is there?);
//! - `puton:<obj model>`: the player put on the first surface a ray from
//!   above meets at the made object's middle (its collision, if any);
//! - `dims:<model>,<model>...`: each box by name or raw 0x key (up to 500 m);
//! - `releaseped:<ped n>`: hand a test ped back to the game.
//! - `keep:<ped n>`: the ped blocks events (no fleeing), keeps its task;
//! - `scen:<ped n>:<scenario name>`: TASK_START_SCENARIO_IN_PLACE_HASH;
//! - `stand:<ped n>`: TASK_STAND_STILL (forever);
//! - `cars:<r>`: every vehicle within r m of the player: model key, place,
//!   heading, model box and the floor it covers (min and max x, y), for a
//!   garage's car spots (R19.1);
//! - `garages`: every owned garage's spots and the vehicles parked there
//!   (the phone's figures);
//! - `look`: one line now (it is also logged every second while anything
//!   made here exists): places, speeds, attachment, scenario use, the
//!   script entity table.
//! Cells: ATTACH_ENTITY_TO_ENTITY (entity 2, entity 2, bone, offset 2,
//! rotation 2, four flags, vertex) and the creation blocks: scripthook-vi's
//! NativeDB for build 1794606036 [C]; the ped block as CptnTrainer's
//! scriptspawn [C, AGPL-3.0, "worldsmith by worldsmithh"]; the vehicle block
//! as shopphotos.rs (the title's own call, args-smoke.txt) [M].

use super::{Rooms, call, dims, mm3, place, read, script_pool, token_of, u64_at, unplace, with_program, Prop, RESERVE_FOR_GAME, TASK_PIN, TASK_UNPIN};
use crate::modaddr::Addr;
use std::sync::Mutex;

const CREATE_VEHICLE: Addr = Addr(0x4a8_0260);
const CREATE_PED: Addr = Addr(0x4bc_8dc0);
const ATTACH: Addr = Addr(0x3c0_5b90);
const IS_ATTACHED: Addr = Addr(0x3c0_dc90);
const SPEED: Addr = Addr(0x3c0_a900);
const INTO_VEHICLE: Addr = Addr(0x4bf_8ea0);
const ENGINE_ON: Addr = Addr(0x4a9_3160);
const BLOCK_EVENTS: Addr = Addr(0x4bd_5cb0);
const KEEP_TASK: Addr = Addr(0x4bd_95e0);
const FLEE_ATTRIBUTES: Addr = Addr(0x4bd_8d60);
const SCENARIO_IN_PLACE: Addr = Addr(0x44c_85f0);
const STAND_STILL: Addr = Addr(0x44c_84e0);
const USING_SCENARIO: Addr = Addr(0x445_fc30);
const FREEZE: Addr = Addr(0x3c0_8a00);
const GET_COORDS: Addr = Addr(0x3c0_9d00);
const SET_COORDS: Addr = Addr(0x3c1_3760);
const SET_HEADING: Addr = Addr(0x3c1_3b80);
/// GET_ENTITY_HEADING (entity 2): radians (shoprooms' probes; 0 north,
/// counter-clockwise). SET_ENTITY_COORDS_NO_OFFSET (entity 2, place 2, three
/// flags, a u32).
const GET_HEADING: Addr = Addr(0x3c0_9ed0);
const SET_COORDS_NO_OFFSET: Addr = Addr(0x3c1_36d0);
/// IS_ENTITY_A_MISSION_ENTITY (entity 2) -> bool; GET_ENTITY_SCRIPT (entity
/// 2) -> the owning script's hash (NativeDB for this build).
const IS_MISSION_ENTITY: Addr = Addr(0x3c0_d820);
const ENTITY_SCRIPT: Addr = Addr(0x3c0_a820);
const REQUEST_COLLISION: Addr = Addr(0x446_9e80);
const DOES_EXIST: Addr = Addr(0x3c0_7510);
const RELEASE_PED: Addr = Addr(0x3c1_2f70);
const IN_WATER: Addr = Addr(0x3c0_e0a0);
const COLLIDED: Addr = Addr(0x3c0_d360);
const WATER_HEIGHT: Addr = Addr(0x4a8_79a0);
/// "System.Threading.Tasks.Task`1<RSGS.Core.Vehicle>" / "...<RSGS.Core.Ped>".
const VEHICLE_TASK: u64 = 0xb160_382e_3f59_ff92;
const PED_TASK: u64 = 0x50c4_00f3_3d4a_0d55;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Vehicle,
    Ped,
}

struct Made {
    kind: Kind,
    name: String,
    model: u64,
    task: usize,
    holder: [u64; 4],
    since: u64,
    entity: [u64; 2],
    done: bool,
    last: [f32; 3],
}

struct Stretch {
    steps: Vec<(String, u64, bool)>,
    made: Vec<Made>,
    slide: Option<Slide>,
    next_look: u64,
    runner_hidden: bool,
    /// `follow` steps: (ped n, vehicle n, offset forward/right/up, heading
    /// turn): the ped re-placed on every tick.
    follow: Vec<(usize, usize, [f32; 3], f32)>,
}

static STATE: Mutex<Option<Stretch>> = Mutex::new(None);

#[path = "shopnativedeck.rs"]
mod native_deck;
pub(super) use native_deck::native_helm;
use super::cruise::deck::routes;

// Streaming furniture or staff requires a fresh placement pass, even
// when the hull has not moved. Keep its last visible pose for walking.
#[derive(Default)]
struct MountPose {
    visible: Option<[f32; 3]>,
    dirty: bool,
}

impl MountPose {
    fn mounted(&self) -> Option<[f32; 3]> {
        self.visible.filter(|_| !self.dirty)
    }

    fn placed(&mut self, pose: [f32; 3]) {
        self.visible = Some(pose);
        self.dirty = false;
    }
}

#[test]
fn refreshing_mounts_keeps_stationary_passenger_input_until_a_real_jump() {
    let pose = [1487.95, -2318.20, 6.23956];
    let mut last = MountPose::default();
    assert_eq!(last.visible, None);
    last.placed(pose);
    last.dirty = true;
    assert_eq!(last.visible, Some(pose));
    assert_eq!(last.mounted(), None);
    last.placed(pose);
    assert_eq!(last.mounted(), Some(pose));
    last = MountPose::default();
    assert_eq!(last.visible, None);
    assert_eq!(last.mounted(), None);
}

/// The cruise ship rig (`rig` step): a made object put on every call of the
/// hook (at most every 8 ms) at a made vehicle's x and y, a fixed z, and its
/// heading turned by `turn` degrees; no attachment, so the vehicle's pitch
/// and roll never reach it (run 545: a rigid attach swung the ship -11..+48 m).
struct Rig {
    boat: [u64; 2],
    ship: [u64; 2],
    turn: f32,
    z: f32,
    /// Hull pivot relative to the walking plate, forward and right in metres.
    offset: [f32; 2],
    next: u64,
    next_log: u64,
    moves: u64,
    /// A deck plate put with the ship (`rigplate`), its z, the player; he is
    /// moved by the boat's travel while he stands on it.
    plate: Option<([u64; 2], f32, [u64; 2])>,
    /// Forward/right position on the level plate during a captain's voyage.
    walk: Option<Walk>,
    motion: motion::Motion,
    native: native_deck::Helm,
    surface: routes::Surface,
    // A fixed-camera lighting comparison is scoped to this test rig.
    cabin_light: Option<(&'static str, bool)>,
    helm_clear: bool,
    stair_rim: Option<([u64; 2], bool)>,
    hull_hidden: bool,
    fore_shaft_hidden: bool,
    /// Temporary room shells and extra floors relative to the same boat.
    rooms: Vec<RoomMount>,
    details: Vec<RoomMount>,
    captain: Option<RoomMount>,
    crew: Vec<(RoomMount, PostWatch)>,
    cash: Vec<RoomMount>,
    // Last pose actually written to frozen room pieces. Bobbing of
    // the helm does not affect their absolute deck heights.
    fixed_pose: MountPose,
    fixed_walk: Option<Walk>,
    /// The boat's speed kept up on every put (`push`), m/s; 0 off.
    push: f32,
    last: Option<[f32; 3]>,
    carried: u64,
    /// Milliseconds between its log lines (1 s in tests, 30 s for the sold
    /// cruise ship).
    log_every: u64,
}

/// The sold cruise ship's rig (shopcruise.rs): the ship and its deck plate
/// put on the hidden boat on every hook call; the player standing on the
/// plate moved by the boat's travel.
pub(super) fn rig_set(boat: [u64; 2], ship: [u64; 2], turn: f32, z: f32, offset: [f32; 2], plate: ([u64; 2], f32, [u64; 2])) {
    *RIG.lock().unwrap_or_else(|e| e.into_inner()) = Some(Rig { boat, ship, turn, z, offset, next: 0, next_log: 0, moves: 0, plate: Some(plate), walk: None, captain: None, helm_clear: false, stair_rim: None, hull_hidden: false, fore_shaft_hidden: false, motion: motion::Motion::default(), native: native_deck::Helm::default(), surface: routes::Surface::default(), cabin_light: None, rooms: Vec::new(), details: Vec::new(), crew: Vec::new(), cash: Vec::new(), fixed_pose: MountPose::default(), fixed_walk: None, push: 0.0, last: None, carried: 0, log_every: 30_000 });
}

pub(super) struct RoomMount {
    pub(super) entity: [u64; 2],
    pub(super) model: u64,
    pub(super) loc: [f32; 3],
    pub(super) turn: f32,
}

pub(super) fn rig_details(boat: [u64; 2], parts: Vec<RoomMount>) -> bool {
    let mut guard = RIG.lock().unwrap_or_else(|e| e.into_inner());
    let Some(r) = guard.as_mut().filter(|r| r.boat == boat && !r.rooms.is_empty()) else { return false };
    r.fixed_pose.dirty = true;
    r.details = parts;
    true
}

// The captain stays at the helm even after a page of paid crew unloads.
pub(super) fn rig_captain(boat: [u64; 2], captain: Option<RoomMount>) -> bool {
    let mut guard = RIG.lock().unwrap_or_else(|e| e.into_inner());
    let Some(r) = guard.as_mut().filter(|r| r.boat == boat && r.plate.is_some()) else { return false };
    r.fixed_pose.dirty = true;
    r.captain = captain;
    true
}

pub(super) fn rig_crew(boat: [u64; 2], parts: Vec<RoomMount>) -> bool {
    let mut guard = RIG.lock().unwrap_or_else(|e| e.into_inner());
    let Some(r) = guard.as_mut().filter(|r| r.boat == boat && r.plate.is_some()) else { return false };
    r.fixed_pose.dirty = true;
    r.crew = parts.into_iter().map(|m| (m, PostWatch::default())).collect();
    true
}

pub(super) fn rig_cash(boat: [u64; 2], parts: Vec<RoomMount>) -> bool {
    let mut guard = RIG.lock().unwrap_or_else(|e| e.into_inner());
    let Some(r) = guard.as_mut().filter(|r| r.boat == boat && r.plate.is_some()) else { return false };
    r.fixed_pose.dirty = true;
    r.cash = parts;
    true
}

pub(super) fn rig_rooms(boat: [u64; 2], parts: Vec<RoomMount>) -> bool {
    let mut guard = RIG.lock().unwrap_or_else(|e| e.into_inner());
    let Some(r) = guard.as_mut().filter(|r| r.boat == boat && r.plate.is_some()) else { return false };
    r.fixed_pose.dirty = true;
    r.details.clear();
    r.fore_shaft_hidden = false;
    let plate = mm3(super::cruise::PLATE);
    r.stair_rim = parts.iter()
        .find(|p| p.model == plate && p.loc[..2] == STAIR_LANDING && p.entity != [0; 2])
        .map(|p| (p.entity, r.stair_rim == Some((p.entity, true))));
    r.rooms = parts;
    true
}

/// The active floor can be over a hundred metres from the helm. Store
/// the step relative to its own landing, just like the walking controller.
#[derive(Copy, Clone)]
pub(super) struct Walk {
    pub(super) offset: [f32; 2],
    pub(super) step: [f32; 2],
    pub(super) z: f32,
    pub(super) enclosed: bool,
    pub(super) support: Option<[u64; 2]>,
    pub(super) followers: [[u64; 2]; 4],
    pub(super) rise: f32,
    pub(super) car: Option<([u64;2], f32)>,
    pub(super) riding: bool,
}

#[path = "shopcruisemotion.rs"]
mod motion;

/// Publish first contact, scripted travel, lift motion and release.
pub(super) fn rig_walk(boat: [u64; 2], position: Option<Walk>, now: u64) -> bool {
    let mut guard = RIG.lock().unwrap_or_else(|e| e.into_inner());
    let Some(r) = guard.as_mut().filter(|r| r.boat == boat && r.plate.is_some()) else { return false };
    if r.walk.is_some() != position.is_some() {
        r.last = None;
    }
    if position.is_none() {
        super::SHIP_UNTIL.store(0, std::sync::atomic::Ordering::Relaxed);
        // A lift can publish a new walk in the same tick as release.
        // Remount the fixed floors before acquiring that new contact.
        r.surface.leave();
    }
    r.motion.publish(&mut r.walk, position, now);
    true
}

// Last pose actually applied to the visible ship. The helm boat can be a
// few frames ahead of it, especially at the ends of the ship in a turn.
pub(super) fn displayed(boat: [u64; 2]) -> Option<([f32; 3], f32)> {
    let guard = RIG.lock().unwrap_or_else(|e| e.into_inner());
    let r = guard.as_ref().filter(|r| r.boat == boat && r.plate.is_some())?;
    r.fixed_pose.visible.map(|[x,y,h]| ([x,y,0.], h))
}

pub(super) fn rig_wheel(boat: [u64; 2], speed_limit: f32, now: u64) {
    let mut guard = RIG.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(r) = guard.as_mut().filter(|r| r.boat == boat && r.plate.is_some()) {
        r.motion.at_wheel(speed_limit, now);
    }
}

pub(super) fn rig_steer(boat: [u64; 2], order: Option<super::cruise::HelmOrder>, now: u64) -> bool {
    let mut guard = RIG.lock().unwrap_or_else(|e| e.into_inner());
    let Some(r) = guard.as_mut().filter(|r| r.boat == boat) else { return false };
    r.motion.steer(order, now);
    // Only the captain's live helm order can request extra script
    // updates. Keep boarding, anchored walks and arrival on the normal
    // shop clock. Never continue after the helm order itself expires.
    let until = if r.walk.is_some() || native_helm() { r.motion.steering_until() } else { 0 };
    super::SHIP_UNTIL.store(until, std::sync::atomic::Ordering::Relaxed);
    true
}

// Centre the invisible lobby landing between the lift (R 13) and
// stair run (R 1.125). Its side rails were crossing the hall at R 5.2.
// Interior meshes retain their independent surveyed room coordinates.
pub(super) const STAIR_LANDING: [f32; 2] = [8.6, 12.];
pub(super) const AFT_TERRACE: [f32; 2] = [-113.4, 10.4];
pub(super) const AFT_LOBBY: [f32; 2] = [-119., 7.0625];
pub(super) const AFT_PASSAGE: [f32; 2] = [-100.5, -0.5];
pub(super) const FORE_SHAFT: u64 = 0xa883_f8f9_2cd3_7a11;
pub(super) const STAIR_DOOR: u64 = 0x08e1_f158_169d_c630;
pub(super) const GLASS_LEFT: u64 = 0xb2a9_8860_dfa4_57eb;
pub(super) const GLASS_RIGHT: u64 = 0xf45c_940d_624c_a319;
pub(super) fn door_angle(ship: [u64; 2], model: u64) -> f32 {
    let guard = RIG.lock().unwrap_or_else(|e| e.into_inner());
    motion::door_angle(model, guard.as_ref().filter(|r| r.ship == ship).and_then(|r| r.walk))
}

pub(super) fn rig_floor(boat: [u64; 2]) -> Option<f32> {
    RIG.lock().unwrap_or_else(|e| e.into_inner()).as_ref()
        .filter(|r| r.boat == boat)?.walk.map(|w| w.z)
}

pub(super) fn rig_clear() {
    super::SHIP_UNTIL.store(0, std::sync::atomic::Ordering::Relaxed);
    *RIG.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

// The car must be the top surface on a ride. A 35 cm drop of its backup
// plate pulled the passenger down with it at departure, before the first
// upward step. Keep a small gap so the floor ray still hits the car first.
const LIFT_GAP: f32 = 0.025;
fn contact_point(w: Walk, entity: [u64; 2], [fw, rt, _]: [f32; 3]) -> Option<[f32; 3]> {
    if let Some((_, level)) = w.car.filter(|(e, _)| *e == entity) {
        return Some([fw, rt, level]);
    }
    let z = if w.riding { w.z - LIFT_GAP } else { w.z };
    if w.support == Some(entity) {
        Some([w.offset[0] + w.step[0], w.offset[1] + w.step[1], z])
    } else if w.followers.contains(&entity) {
        let f = super::cruise::deck::landing_origin(w, [fw, rt]);
        // At R 5.5 both landing edges met in the hallway. Keep the
        // inactive passage's flat centre under that crossing. Its
        // surveyed position is restored well before the stairs.
        let y = w.offset[1] + w.step[1];
        let r = if w.enclosed && !w.riding && w.offset == AFT_LOBBY && [fw, rt] == AFT_PASSAGE {
            rt.clamp(y - 4., y + 4.)
        } else if w.enclosed && !w.riding && [fw, rt] == AFT_LOBBY
            && [AFT_LOBBY, AFT_PASSAGE].contains(&w.offset) {
            // The lobby rim at R=1.145 pushes the passenger sideways
            // along the stairs. Slide only this invisible follower, on
            // both sides of the handoff, and restore it before the lift.
            (y + 5.5).clamp(rt - 0.75, rt)
        } else { rt };
        // On the promenade the inactive terrace plate has to clear
        // the overhead space. Its 1.37 m rim also spans R 3.63..4.48
        // across the lift approach. Keep the whole rim under the
        // travelling floor. Restore normal contact for the lift ride
        // and when the passenger uses the terrace or pool stairs.
        let under_terrace = [fw, rt] == AFT_TERRACE && w.offset == [0.; 2]
            && !w.riding && !w.enclosed && w.support.is_some();
        Some([f, r, if under_terrace { z - 1.65 } else { z }])
    } else {
        None
    }
}

#[test]
fn both_lower_landing_ends_stay_out_of_the_staircase() {
    use super::cruise::deck::landing_origin;
    for (active, other) in [(AFT_LOBBY, AFT_PASSAGE), (AFT_PASSAGE, AFT_LOBBY)] {
        for x in [-117.5, -114., -112.76, -112.57, -111., -110.75, -110., -107.125, -100.5] {
            if (active == AFT_LOBBY && x > -110.) || (active == AFT_PASSAGE && x < -110.75) { continue; }
            let w = Walk {
                offset: active, step: [x - active[0], 1.125 - active[1]], z: 6.,
                support: Some([3, 3]), enclosed: true, followers: [[1, 1], [2, 2], [0, 0], [0, 0]],
                rise: 0., car: None, riding: false,
            };
            assert_eq!(landing_origin(w, active), active[0]);
            let f = landing_origin(w, other);
            assert!((x - f).abs() <= 10.801);
            if (-110.75..=-110.).contains(&x) { assert_eq!(f, other[0]); }
            let riding = Walk { riding: true, ..w };
            assert_eq!(landing_origin(riding, other), other[0]);
        }
    }
}

#[test]
fn lower_corridor_keeps_both_rims_clear_and_the_lift_stationary() {
    for y in [13., 9., 7.5, 6., 5.18, 4., 2., 1.125] {
        assert!((y - AFT_LOBBY[1]).abs() < 6.);
        let w = Walk {
            offset: AFT_LOBBY, step: [1.5, y - AFT_LOBBY[1]], z: 7.55,
            support: Some([3, 3]), enclosed: true, followers: [[1, 1], [2, 2], [0, 0], [0, 0]],
            rise: 0., car: None, riding: false,
        };
        let lobby = [AFT_LOBBY[0], AFT_LOBBY[1], w.z];
        let passage = [AFT_PASSAGE[0], AFT_PASSAGE[1], w.z];
        let [x, side, height] = contact_point(w, [1, 1], lobby).unwrap();
        assert_eq!((x, height), (lobby[0], w.z));
        if y >= 2. { assert_eq!(side, lobby[1]); }
        else { assert!(side - y <= 5.501); }
        assert_eq!(contact_point(Walk { riding: true, ..w }, [1, 1], lobby).unwrap()[1], lobby[1]);
        let [f, r, z] = contact_point(w, [2, 2], passage).unwrap();
        assert!((f + 117.5).abs() <= 10.801 && (r - y).abs() <= 4.001);
        assert_eq!(z, w.z);
        if y <= 3.5 { assert_eq!(r, AFT_PASSAGE[1]); }
        let ride = Walk { riding: true, ..w };
        assert_eq!(contact_point(ride, [2, 2], passage).unwrap()[1], AFT_PASSAGE[1]);
    }
}

#[test]
fn terrace_rim_clears_the_promenade_but_supports_the_upper_walk() {
    let loc = [AFT_TERRACE[0], AFT_TERRACE[1], 37.78];
    for y in [3.627, 4.05, 4.477, 13.] {
        let w = Walk {
            offset: [0.; 2], step: [-117.5, y], z: 34.78, enclosed: false,
            support: Some([3, 3]), followers: [[1, 1], [2, 2], [0, 0], [0, 0]],
            rise: 0., car: None, riding: false,
        };
        let z = |walk| contact_point(walk, [1, 1], loc).unwrap()[2];
        assert!(z(w) + 1.37 < w.z);
        assert_eq!(contact_point(w, [3, 3], loc).unwrap()[2], w.z);
        assert_eq!(z(Walk { offset: AFT_TERRACE, z: loc[2], ..w }), loc[2]);
        assert_eq!(z(Walk { riding: true, ..w }), w.z - LIFT_GAP);
    }
}

#[test]
fn lower_stair_rim_follows_continuously_across_both_walking_origins() {
    let lobby = [AFT_LOBBY[0], AFT_LOBBY[1], 7.55];
    for f in [-117.49, -114., -110.75, -110., -107.125] {
        for y in [0.83, 0.949, 1.10, 1.125, 1.24, 1.42] {
            let position = |offset: [f32; 2]| {
                let w = Walk {
                    offset, step: [f - offset[0], y - offset[1]], z: 4.55, enclosed: true,
                    support: Some([3, 3]), followers: [[1, 1], [2, 2], [0, 0], [0, 0]],
                    rise: 0., car: None, riding: false,
                };
                let [_, side, height] = contact_point(w, [1, 1], lobby).unwrap();
                assert!((side - y) <= 5.501 && (AFT_LOBBY[1] - side).abs() <= 0.75);
                assert_eq!(height, w.z);
                assert_eq!(contact_point(w, [3, 3], lobby), Some([f, w.offset[1] + w.step[1], w.z]));
                side
            };
            assert!((position(AFT_LOBBY) - position(AFT_PASSAGE)).abs() < 0.00001);
        }
    }
}

#[test]
fn opposite_landing_clears_the_theatre_steps_in_both_directions() {
    let stairs = [8.6, 12.];
    let theatre = [26.4, 10.4];
    for (i, active) in [stairs, theatre].into_iter().enumerate() {
        for x in [9., 14.23, 14.34, 19.25, 20.55, 20.89, 27.] {
            if (i == 0 && x > 19.25) || (i == 1 && x < 19.25) { continue; }
            let w = Walk {
                offset: active, step: [x - active[0], 10.4 - active[1]], z: 32.,
                support: Some([3, 3]), enclosed: false, followers: [[1, 1], [2, 2], [0, 0], [0, 0]],
                rise: 0., car: None, riding: false,
            };
            for (e, [f, r]) in [([1, 1], stairs), ([2, 2], theatre)] {
                let at = contact_point(w, e, [f, r, 33.]).unwrap();
                assert!((x - at[0]).abs() <= 10.801);
                assert_eq!((at[1], at[2]), (r, w.z));
                if active == [f, r] || x == 19.25 { assert_eq!(at[0], f); }
                let riding = Walk { riding: true, ..w };
                assert_eq!(contact_point(riding, e, [f, r, 33.]).unwrap()[0], f);
            }
        }
    }
}

#[test]
fn lift_support_does_not_pull_the_passenger_down_on_departure() {
    for (offset, step) in [(AFT_LOBBY, [-4.3, 13. - AFT_LOBBY[1]]), ([47., 10.], [-4.35, 3.])] {
        for floor in [9.53, 18., 36.76] {
            let ready = Walk {
                offset, step, z: floor - super::cruise::PLATE_TOP, support: Some([1, 1]), enclosed: true,
                followers: [[2, 2]; 4], rise: 0., car: Some(([3, 3], floor)), riding: false,
            };
            let ride = Walk { riding: true, ..ready };
            let car = contact_point(ride, [3, 3], [0.; 3]).unwrap()[2];
            for plate in [[1, 1], [2, 2]] {
                let top = |walk| contact_point(walk, plate, [0.; 3]).unwrap()[2] + super::cruise::PLATE_TOP;
                assert!((top(ready) - car).abs() < 0.0001);
                assert!((0.01..0.03).contains(&(car - top(ride))));
            }
        }
    }
}

#[test]
fn course_skip_transfers_support_followers_and_car_only() {
    let mut w = Walk {
        offset: [47., 10.], step: [-1., 2.], z: 7.55, support: Some([1, 1]), enclosed: true,
        followers: [[2, 2]; 4], rise: 0., car: Some(([3, 3], 9.53)), riding: false,
    };
    let at = [7., 8., 1.];
    assert_eq!(contact_point(w, [1, 1], at), Some([46., 12., 7.55]));
    assert_eq!(contact_point(w, [2, 2], at), Some([7., 8., 7.55]));
    assert_eq!(contact_point(w, [3, 3], at), Some([7., 8., 9.53]));
    assert_eq!(contact_point(w, [4, 4], at), None);
    w.riding = true;
    assert!((contact_point(w, [1, 1], at).unwrap()[2] - 7.525).abs() < 0.0001);
}

// The original helm plate has a 1.37 m rim on all four sides. Walking
// through the rim made the player crouch even with a separate moving
// floor underfoot. Use the fixed plate at the helm, and clear its rim
// only while the connected passenger support is crossing that area.
fn crossing_rim(walk: Option<Walk>, plate: [u64; 2], origin: [f32; 2], cleared: bool) -> bool {
    let Some(w) = walk else { return false };
    let Some(support) = w.support else { return false };
    if w.enclosed || w.riding || support == plate || support == [0; 2] { return false; }
    let x = w.offset[0] + w.step[0] - origin[0];
    let y = w.offset[1] + w.step[1] - origin[1];
    if origin == STAIR_LANDING {
        // At F 7.09 R 5.52 the side of the theatre landing catches
        // walkers approaching from the helm, just after the handoff.
        // Keep its centre and the two sloping stair supports intact.
        let band = if cleared { 3.0..=10.0 } else { 4.0..=9.0 };
        return x.abs() <= 14. && band.contains(&y.abs());
    }
    let distance = x.hypot(y);
    let band = if cleared { 3.0..=17.0 } else { 4.0..=16.0 };
    band.contains(&distance)
}

// Called only for a mod-created plate on the rig's script frame.
// Keep its physics state intact. Check the result of each change.
unsafe fn rim_contact(
    image: usize, walk: Option<Walk>, rooms: &[RoomMount],
    plate: [u64; 2], origin: [f32; 2], cleared: &mut bool,
) {
    let clear = crossing_rim(walk, plate, origin, *cleared);
    if clear == *cleared { return; }
    let set = image + Addr(0x3c134d0);
    let get = image + Addr(0x3c09ca0);
    if set == 0 || get == 0 { return; }
    unsafe {
        let model = mm3(super::cruise::PLATE);
        let live = |e: [u64; 2]| call(image + DOES_EXIST, &e)[0] & 255 != 0
            && call(image + super::GET_ENTITY_MODEL, &e)[0] == model;
        if !live(plate) { return; }
        if clear {
            let Some(e) = walk.and_then(|w| w.support) else { return };
            if !rooms.iter().any(|part| part.entity == e && part.model == model)
                || !live(e) || call(get, &e)[0] & 255 != 0 { return; }
        }
        call(set, &[plate[0], plate[1], u64::from(!clear), 1, 0]);
        let disabled = call(get, &plate)[0] & 255 != 0;
        if disabled != *cleared {
            let label = if origin == STAIR_LANDING { "stairs" } else { "helm" };
            tracing::info!("cruise deck: {label} rim cleared {disabled}");
            *cleared = disabled;
        }
    }
}

#[test]
fn only_a_separate_moving_floor_can_take_over_at_the_helm_rim() {
    let plate = [2, 2];
    let crossing_helm = |walk, plate, clear| crossing_rim(walk, plate, [0.; 2], clear);
    let mut w = Walk {
        offset: [0., 0.], step: [-12.1, -4.45], z: 34.78,
        support: Some([3, 3]), enclosed: false, followers: [[0, 0]; 4],
        rise: 0., car: None, riding: false,
    };
    assert!(!crossing_helm(None, plate, true));
    for support in [None, Some(plate), Some([0, 0])] {
        assert!(!crossing_helm(Some(Walk { support, ..w }), plate, true));
    }
    assert!(!crossing_helm(Some(Walk { enclosed: true, ..w }), plate, true));
    assert!(!crossing_helm(Some(Walk { riding: true, ..w }), plate, true));
    for step in [[-12.1, -4.45], [-6.49, -1.83], [12.1, -8.], [7.75, 9.77], [9., 10.5]] {
        w.step = step;
        assert!(crossing_helm(Some(w), plate, false));
    }
    w.offset = [8.6, 12.];
    w.step = [0., -1.5];
    assert!(crossing_helm(Some(w), plate, false));
    w.offset = [0., 0.];
    for (f, before, after) in [(2.9, true, false), (3.6, false, false), (3.6, true, true),
        (16.5, true, true), (16.5, false, false), (18., true, false)] {
        w.step = [f, 0.];
        assert_eq!(crossing_helm(Some(w), plate, before), after);
    }
}

#[test]
fn theatre_side_is_clear_across_the_handoff_but_solid_on_the_stairs() {
    let mut w = Walk {
        offset: [0.; 2], step: [7.09, 5.52], z: 34.78,
        support: Some([3, 3]), enclosed: false, followers: [[0, 0]; 4],
        rise: 0., car: None, riding: false,
    };
    let stair = |w, clear| crossing_rim(Some(w), [2, 2], STAIR_LANDING, clear);
    for offset in [[0., 0.], STAIR_LANDING] {
        w.offset = offset;
        for [f, r] in [[7.09, 5.52], [7.31, 5.81], [7.46, 6.18]] {
            w.step = [f - offset[0], r - offset[1]];
            assert!(stair(w, false));
            assert!(stair(w, true));
            assert!(!stair(Walk { support: None, ..w }, true));
            assert!(!stair(Walk { riding: true, ..w }, true));
        }
        for [f, r] in [[0., 0.], [8.6, 9.77], [14.23, 10.4], [20.55, 10.4], [-80., 6.]] {
            w.step = [f - offset[0], r - offset[1]];
            assert!(!stair(w, true));
        }
    }
}

/// A skip moves the boat between two rig frames. Put the floors at the
/// destination before placing the passenger, even if the current frame
/// was already applied. The next regular frame brings the scenery along.
pub(super) unsafe fn rig_jumped(image: usize, boat: [u64; 2], to: [f32; 2], h: f32) {
    let mut guard = RIG.lock().unwrap_or_else(|e| e.into_inner());
    let Some(r) = guard.as_mut().filter(|r| r.boat == boat) else { return };
    r.last = None;
    r.fixed_pose = MountPose::default();
    r.motion = motion::Motion::default();
    super::SHIP_UNTIL.store(0, std::sync::atomic::Ordering::Relaxed);
    let Some((plate, pz, _)) = r.plate else { return };
    let origin = [to[0], to[1], pz];
    let put_floor = |e: [u64; 2], at: [f32; 3], yaw: f32| {
        let q = place(at);
        let rot = place([0., 0., yaw]);
        unsafe {
            call(image + REQUEST_COLLISION, &[q[0], q[1]]);
            call(image + SET_COORDS_NO_OFFSET, &[e[0], e[1], q[0], q[1], 0, 0, 0, 0]);
            call(image + SET_ROTATION, &[e[0], e[1], rot[0], rot[1], 2, 1]);
        }
    };
    put_floor(plate, origin, h);
    let Some(walk) = r.walk else { return };
    for &RoomMount { entity, model, loc, turn } in &r.rooms {
        let point = if r.surface.id != [0; 2] && model == mm3(super::cruise::PLATE) {
            if entity == r.surface.id {
                Some([r.surface.anchor[0], r.surface.anchor[1], r.surface.z])
            } else if entity == r.surface.pad { Some(loc) } else { None }
        } else { contact_point(walk, entity, loc) };
        let Some([f, rt, z]) = point else { continue };
        unsafe {
            if call(image + DOES_EXIST, &entity)[0] & 255 == 0
                || call(image + super::GET_ENTITY_MODEL, &entity)[0] != model { continue; }
        }
        put_floor(entity, super::cruise::deck::world(origin, h, [f, rt], z), h + turn.to_radians());
    }
}

pub(super) fn follow_available(image: usize) -> bool {
    [GET_HEADING, ATTACH_CAM, POINT_CAM_AT_ENTITY].into_iter().all(|key| image + key != 0)
}

/// The script camera `back` m behind vehicle `v` and `up` m above it by its
/// heading, looking at a point `ahead` m in front of it and `lup` m up
/// (the `behind` step's tick; run 664).
///
/// # Safety
/// As `call`; `v` a live vehicle, `cam` the rooms' script camera.
pub(super) unsafe fn behind_frame(image: usize, cam: i32, v: [u64; 2], back: f32, up: f32, ahead: f32, lup: f32) {
    // SAFETY: by contract.
    unsafe {
        let h = f32::from_bits(call(image + GET_HEADING, &[v[0], v[1]])[0] as u32);
        let fw = [-h.sin(), h.cos()];
        let oq = place([-fw[0] * back, -fw[1] * back, up]);
        call(image + ATTACH_CAM, &[cam as u32 as u64, v[0], v[1], oq[0], oq[1], 0]);
        let lq = place([fw[0] * ahead, fw[1] * ahead, lup]);
        call(image + POINT_CAM_AT_ENTITY, &[cam as u32 as u64, v[0], v[1], lq[0], lq[1], 0]);
    }
}

static RIG: Mutex<Option<Rig>> = Mutex::new(None);

// 133530 had a 484 ms hole while the maker inspected script types.
// For the private comparison only, take independent readings on the
// ordinary player callback, at most every 50 ms. The maker refreshes
// the handle, read_gait verifies its existence and stale handles expire.
static SHORE_SAMPLE: Mutex<([u64; 2], u64, u64)> = Mutex::new(([0; 2], 0, 0));

fn shore_reader(now: u64) -> Option<[u64; 2]> {
    let mut state = SHORE_SAMPLE.try_lock().ok()?;
    let (me, until, last) = *state;
    if now >= until || now.saturating_sub(last) < 50 { return None; }
    state.2 = now;
    Some(me)
}

// Only the private controller tests request frame-by-frame readback.
// In particular, compare people against the ship they stood on during
// the last frame, before issuing any of this frame's position writes.
fn trace_motion() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| super::switch("LARP_CRUISE_MOTION").as_deref() == Some("1"))
}
static BUSY_RIG: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

// Private diagnostic only. The game controls the passenger's animation.
fn trace_gait() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| trace_motion() && super::switch("LARP_CRUISE_GAIT").as_deref() == Some("1"))
}

fn test_coast_stop() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| trace_gait() && super::switch("LARP_CRUISE_DECK_L3").as_deref() == Some("1")
        && super::switch("LARP_CRUISE_COAST_STOP").as_deref() == Some("1"))
}

fn test_rail_plant() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| trace_gait() && super::switch("LARP_CRUISE_DECK_L3").as_deref() == Some("1")
        && !test_coast_stop() && super::switch("LARP_CRUISE_RAIL_PLANT").as_deref() == Some("1"))
}

fn coast_idle(([x, y], held, free): ([f32; 2], bool, bool), gait: Option<[bool; 3]>, height: f32) -> bool {
    !held && !free && x.hypot(y) <= 0.18 && gait == Some([false; 3])
        && (height - (super::cruise::PLATE_TOP + 1.)).abs() < 0.045
}

// The rail trial only checks contact. The older velocity comparison
// uses the same guards and can only be selected instead of this trial.
unsafe fn check_footing(image: usize, me: [u64; 2], brake: bool) -> bool {
    const JUMPING: Addr = Addr(0x4bd_0ea0);
    const IN_AIR: Addr = Addr(0x3c0_ded0);
    const VELOCITY: Addr = Addr(0x3c1_4f10);
    if !crate::modaddr::resolving() || me == [0; 2] { return false; }
    let checks = [DOES_EXIST, super::cruise::IS_PED_ON_FOOT, JUMPING, IN_AIR].map(|key| image + key);
    let velocity = if brake { image + VELOCITY } else { 0 };
    if (brake && velocity == 0) || checks.contains(&0) { return false; }
    // SAFETY: current script callback, current two-cell passenger handle,
    // four bool queries and the two-cell zero vector. Never clear tasks.
    unsafe {
        for (addr, required) in checks.into_iter().zip([true, true, false, false]) {
            if (call(addr, &me)[0] & 255 != 0) != required { return false; }
        }
        if brake { call(velocity, &[me[0], me[1], 0, 0]); }
    }
    true
}

// Safety: on the game's script thread with the current player handle.
unsafe fn read_gait(image: usize, me: [u64; 2]) -> Option<[bool; 3]> {
    // NativeDB 1794606036 and the VISE TASK profile agree on all three
    // script IDs. These legacy keys go through the ordinary DLL resolver.
    const WALK: Addr = Addr(0x44c_09c0);
    const RUN: Addr = Addr(0x44c_1430);
    const SPRINT: Addr = Addr(0x44c_14b0);
    if !crate::modaddr::resolving() || me == [0; 2] { return None; }
    let readers = [WALK, RUN, SPRINT].map(|key| image + key);
    if readers.contains(&0) || image + DOES_EXIST == 0 { return None; }
    // SAFETY: the maker or current ship frame supplies the registered
    // player. All reads take one two-cell entity and return a bool.
    unsafe {
        if call(image + DOES_EXIST, &me)[0] & 255 == 0 { return None; }
        Some(readers.map(|addr| call(addr, &me)[0] & 255 != 0))
    }
}

fn log_gait(now: u64, area: &str, controls: ([f32; 2], bool, bool), gait: Option<[bool; 3]>) {
    let Some(state) = gait else { return };
    let [walk, run, sprint] = state.map(u8::from);
    let ([x, y], held, free) = controls;
    tracing::info!("cruise gait: {now} {area} {x:.3} {y:.3} held {held} free {free} walk {walk} run {run} sprint {sprint}");
}

// Read back the plate only in the private DeckControls trace.
fn trace_helm_support() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| trace_motion() && super::switch("LARP_CRUISE_FIXED_HELM").as_deref() == Some("1"))
}

// In this surveyed flat area, moving the floor to the native step
// added that movement to the next step during a reversal. Keep the
// support at the helm and let the passenger move freely over it.
fn helm_blend(w: Walk) -> f32 {
    if w.enclosed || w.riding || w.offset != [0.; 2] || (w.z - 34.78).abs() >= 0.01 || w.rise != 0. {
        return 1.;
    }
    // Crossing F=-6 used to move the entire support six metres in one
    // frame. Fade the offset to zero before the stairs. The same local
    // mount at sea prevents a second discontinuity when the helm moves.
    let [f, r] = w.step;
    ((f.abs() - 6.) / 4.).max((r.abs() - 2.5) / 2.5).clamp(0., 1.)
}

pub(super) fn flat_helm(w: Walk) -> bool {
    helm_blend(w) == 0.
}

fn helm_mount(w: Walk) -> Option<([u64; 2], [f32; 3])> {
    let support = w.support?;
    let blend = helm_blend(w);
    (support != [0; 2] && blend < 1.).then_some((support, [w.step[0] * blend, w.step[1] * blend, w.z]))
}

#[test]
fn parked_support_stays_in_the_flat_helm_area() {
    let w = Walk {
        offset: [0.; 2], step: [-4.74, -0.67], z: 34.78, enclosed: false,
        support: Some([2, 3]), followers: [[0; 2]; 4], rise: 0., car: None, riding: false,
    };
    assert!(flat_helm(w));
    assert!(!flat_helm(Walk { step: [6.1, 0.], ..w }));
    assert!(!flat_helm(Walk { step: [0., -2.6], ..w }));
    assert!(!flat_helm(Walk { offset: AFT_LOBBY, ..w }));
    assert!(!flat_helm(Walk { rise: 0.05, ..w }));
    assert!(!flat_helm(Walk { riding: true, ..w }));
    assert!(!flat_helm(Walk { enclosed: true, ..w }));
    assert!(!flat_helm(Walk { z: 29., ..w }));
}

#[test]
fn helm_plate_moves_continuously_through_both_edges_in_each_direction() {
    let support = [2, 3];
    let mut w = Walk {
        offset: [0.; 2], step: [0.; 2], z: 34.78, enclosed: false,
        support: Some(support), followers: [[0; 2]; 4], rise: 0., car: None, riding: false,
    };
    for at in [[0., 0.], [-4.74, -0.57], [-2.38, -0.92], [-1.74, -1.21]] {
        w.step = at;
        assert_eq!(helm_mount(w), Some((support, [0., 0., w.z])));
        assert_eq!(contact_point(w, support, [0.; 3]), Some([at[0], at[1], w.z]));
    }
    for sign in [-1., 1.] {
        for axis in 0..2 {
            let mut previous = [0_f32; 2];
            for i in (0..=1100).chain((0..1100).rev()) {
                w.step = [-5.95, 2.4];
                w.step[axis] = i as f32 * 0.01 * sign;
                let [f, r, _] = helm_mount(w).map(|(_, p)| p).unwrap_or_else(|| contact_point(w, support, [0.; 3]).unwrap());
                assert!((f - previous[0]).hypot(r - previous[1]) < 0.04);
                assert!((f - w.step[0]).abs() <= 6.001 && (r - w.step[1]).abs() <= 2.501);
                previous = [f, r];
            }
        }
    }
    for at in [[10., 0.], [-10., 0.], [0., -5.], [7.09, 5.52]] {
        w.step = at;
        assert_eq!(helm_mount(w), None);
        assert_eq!(contact_point(w, support, [0.; 3]), Some([at[0], at[1], w.z]));
    }
    w.step = [0.; 2];
    assert_eq!(helm_mount(Walk { support: None, ..w }), None);
    assert_eq!(helm_mount(Walk { support: Some([0; 2]), ..w }), None);
}

#[derive(Default)]
struct Readback {
    people: usize,
    horizontal: f32,
    vertical: f32,
    angle: f32,
    player: f32,
}

impl Rig {
    unsafe fn readback(&self, image: usize) -> Readback {
        let mut result = Readback::default();
        let Some([x,y,h]) = self.fixed_pose.mounted() else { return result };
        let actual = |[a,b]: [u64; 2]| unsafe { unplace(&call(image + GET_COORDS, &[a,b,1])) };
        let goal = |[f,r,z]: [f32; 3]| super::cruise::deck::world([x,y,0.], h, [f,r], z);
        for (slot, mount) in self.captain.iter().chain(self.crew.iter().map(|(m, _)| m)).enumerate() {
            let e = mount.entity;
            if unsafe { call(image + DOES_EXIST, &e)[0] } & 255 == 0
                || unsafe { call(image + super::GET_ENTITY_MODEL, &e)[0] } != mount.model { continue; }
            let [f,r,z] = actual(e);
            let p = goal(mount.loc);
            let heading = f32::from_bits(unsafe { call(image + GET_HEADING, &e)[0] } as u32);
            let (s,c) = (heading - h - mount.turn.to_radians()).sin_cos();
            if (p[2] - z).abs() > POST_HEIGHT_TOLERANCE {
                tracing::info!("cruise height: {} {slot} {} post {:.2?} actual {z:.3} delta {:+.3}",
                    self.moves, e[1], mount.loc, z - p[2]);
            }
            if self.moves % 30 == 0 {
                tracing::info!("cruise post: {} {slot} {} {:.3} {:.3} {:.3} {}", self.moves, e[1],
                    (p[0]-f).hypot(p[1]-r), (p[2]-z).abs(), s.atan2(c).abs().to_degrees(),
                    unsafe { call(image + USING_SCENARIO, &[e[0], e[1], 0])[0] } & 255);
            }
            result.people += 1;
            result.horizontal = result.horizontal.max((p[0]-f).hypot(p[1]-r));
            result.vertical = result.vertical.max((p[2]-z).abs());
            result.angle = result.angle.max(s.atan2(c).abs().to_degrees());
        }
        if let (Some(w), Some((_,_,ped))) = (self.fixed_walk, self.plate) {
            let p = goal([w.offset[0]+w.step[0], w.offset[1]+w.step[1], w.z]);
            let [f,r,z] = actual(ped);
            result.player = (p[0]-f).hypot(p[1]-r);
            if result.player > 0.08 {
                tracing::info!("cruise displacement: {} planted {} dx {:.3} dy {:.3} feet {:.3}",
                    self.moves, self.motion.planted(), f-p[0], r-p[1], z-w.z);
            }
        }
        result
    }
}
/// The follow camera: vehicle, metres behind, up, the point looked at
/// (ahead, up).
static FOLLOW: Mutex<Option<([u64; 2], f32, f32, f32, f32)>> = Mutex::new(None);
const GET_ROTATION: Addr = Addr(0x3c0_a7b0);
const SET_ROTATION: Addr = Addr(0x3c1_4d00);

/// GET_ROTATION and SET_ROTATION use the same radians and order here.
/// Converting a second time snapped a 50.6 degree facing to 0.88 degrees
/// on the first frame of a slow stop, then to north on the next frame.
fn planted_rotation(mut rotation: [f32; 3], yaw: Option<f32>) -> Option<[u64; 2]> {
    // Heading wraps at 2π, while the Euler readback is signed. Combine
    // the idle turn with the contact reset instead of rotating twice.
    if let Some(angle) = yaw {
        let (s, c) = angle.sin_cos();
        rotation[2] = s.atan2(c);
    }
    rotation.iter().all(|a| a.is_finite()).then(|| place(rotation))
}

/// SET_VEHICLE_FORWARD_SPEED (vehicle 2, m/s, bool).
const FORWARD_SPEED: Addr = Addr(0x4a9_33c0);
const SET_VISIBLE: Addr = Addr(0x3c1_4f80);
/// ATTACH_CAM_TO_ENTITY (cam, entity 2, offset 2, relative) and
/// POINT_CAM_AT_ENTITY (cam, entity 2, offset 2, bool) (NativeDB: cells 1 2 2 1).
pub(super) const ATTACH_CAM: Addr = Addr(0x3cc_d8e0);
/// IS_PED_RUNNING_TASK_ITEM_INTERACTION (ped 2, bool), GET_ITEM_INTERACTION_STATE
/// (ped 2), _GET_ITEM_INTERACTION_ENTITY_FROM_PED (ped 2, int), CLEAR_PED_TASKS,
/// CLEAR_PED_TASKS_IMMEDIATELY (NativeDB names, this build's handlers).
const ITEM_RUNNING: Addr = Addr(0x44c_08d0);
const ITEM_STATE: Addr = Addr(0x44b_ef20);
const ITEM_ENTITY: Addr = Addr(0x44b_eeb0);
const CLEAR_TASKS: Addr = Addr(0x44b_d630);
const CLEAR_NOW: Addr = Addr(0x44b_d5c0);
pub(super) const POINT_CAM_AT_ENTITY: Addr = Addr(0x3cd_5560);

// Compare the actor to the last displayed deck, before moving either one
// again. This excludes motion caused by the ship itself, including turns.
const POST_HEIGHT_TOLERANCE: f32 = 0.38;
// Keep this state with its mount. Replacing a page of crew, or losing
// a frame of valid readback, must not count as a second bad sample.
#[derive(Default)]
struct PostWatch {
    last: Option<(u64, f32)>,
}

impl PostWatch {
    fn interrupt(&mut self, tick: u64, [x, y, h]: [f32; 3], [fw, rt, z]: [f32; 3],
                 actual: [f32; 3], next: [f32; 3]) -> bool {
        let previous = self.last.take().filter(|(n, _)| n.wrapping_add(1) == tick);
        // A moving stair support can pull a performer through the deck.
        if (actual[2] - z).abs() > POST_HEIGHT_TOLERANCE { return true; }
        let p = super::cruise::deck::world([x, y, 0.], h, [fw, rt], z);
        // Use this post's actual movement, including the swing of the
        // deck around the helm. A world-fixed approach trails that vector.
        let (dx, dy) = (next[0] - p[0], next[1] - p[1]);
        let travel = dx.hypot(dy);
        if travel < 0.0001 { return false; }
        let (ex, ey) = (p[0] - actual[0], p[1] - actual[1]);
        let error = ex.hypot(ey);
        if error > 0.16 && travel >= 0.015 && ex * dx + ey * dy > 0.96 * error * travel {
            return true;
        }
        // A single animation step can travel 23 cm. Carriage corrects it
        // without restarting the task. A return to a stale world point
        // instead gains about 12 cm each update. Catch that on approach.
        if error >= 0.245 || previous.is_some_and(|(_, last)|
            (last > 0.20 && error > 0.20) || (error > 0.16 && error - last > 0.045)) {
            return true;
        }
        // Do not seed an approach from a crouch or lean.
        if error > 0.20 || (error > 0.07 && (actual[2] - z).abs() < 0.12) {
            self.last = Some((tick, error));
        }
        false
    }
}

pub(super) const GET_FRAME_COUNT: Addr = Addr(0x3e8_5700);
const GET_GAME_TIMER: Addr = Addr(0x3e8_5810);

// Passive clock and movement queries available even when the title
// skips its usual player queries during a stop. No new hooks.
pub(super) fn stop_reads(image: usize) -> [usize; 7] {
    [
        GET_GAME_TIMER,
        Addr(0x3c0_9e60), // GET_ENTITY_FORWARD_VECTOR
        GET_ROTATION,
        Addr(0x4bd_1280), // IS_PED_ON_FOOT
        Addr(0x4bf_5e90), // IS_PED_IN_ANY_VEHICLE
        Addr(0x3cd_1fc0), // GET_GAMEPLAY_CAM_ROT
        super::GET_INTERIOR_FROM_ENTITY,
    ].map(|read| image + read)
}

pub(super) fn movement_reads(image: usize) -> [usize; 8] {
    [image + GET_COORDS, image + DOES_EXIST, image + GET_HEADING, image + super::GET_ENTITY_MODEL,
     image + SPEED, image + GET_FRAME_COUNT, image + IN_WATER, image + super::GET_ENTITY_HEALTH]
}

// A script frame can read controls or camera data without asking for
// any entity positions. Use only completed reads during a live voyage.
pub(super) fn voyage_reads(image: usize) -> [usize; 12] {
    [
        Addr(0x3e8_5740), // GET_FRAME_TIME
        Addr(0x4bc_a980), // GET_CONTROL_NORMAL
        Addr(0x4bc_f600), // IS_CONTROL_PRESSED
        Addr(0x3cd_1e40), // GET_GAMEPLAY_CAM_COORD
        Addr(0x3cd_1f00), // GET_GAMEPLAY_CAM_RELATIVE_HEADING
        Addr(0x3c0_a9e0), // GET_ENTITY_TYPE
        Addr(0x4bc_fb50), // IS_PED_A_PLAYER
        Addr(0x44c_09c0), // IS_PED_WALKING
        Addr(0x44c_1430), // IS_PED_RUNNING
        Addr(0x44c_14b0), // IS_PED_SPRINTING
        Addr(0x4bf_5050), // GET_VEHICLE_PED_IS_USING
        Addr(0x3cd_4910), // IS_SCREEN_FADED_OUT
    ].map(|read| image + read)
}

/// On a script update: the rig's ship put where the boat is.
///
/// # Safety
/// As `call`.
pub(super) unsafe fn rig_frame(image: usize, now: u64, poll: bool) {
    if !poll && native_deck::active() {
        // SAFETY: same script callback as the rig. No player writes.
        unsafe { native_deck::sample(image, now) };
    }
    if !poll && test_rail_plant() && let Some(me) = shore_reader(now) {
        log_gait(now, "shore", larp_hle::settings::shop::walk_controls(), unsafe { read_gait(image, me) });
    }
    let Ok(mut guard) = RIG.try_lock() else {
        if trace_motion() { BUSY_RIG.fetch_add(1, std::sync::atomic::Ordering::Relaxed); }
        return;
    };
    let Some(r) = guard.as_mut() else { return };
    if poll && (r.plate.is_none() || (r.walk.is_none() && !native_helm())) { return; }
    let mut frame = None;
    if r.plate.is_some() {
        let counter = image + GET_FRAME_COUNT;
        let id = (counter != 0).then(|| unsafe { call(counter, &[])[0] as u32 });
        if poll && id.is_none() { return; }
        if poll && !r.motion.poll_live(now) { return; }
        frame = id;
        let missed = r.motion.missed();
        if !r.motion.begin_frame(id, now) {
            if poll { return; }
            // The owning camera thread may have arrived after the first
            // caller placed the ship. It can only read the applied pose.
            if let Some(walk) = r.walk { unsafe { super::cruise::film::frame(image, walk, now) }; }
            return;
        }
        if poll && trace_motion() { tracing::info!("cruise poll: {id:?}"); }
        if let Some(walk) = r.walk && missed != r.motion.missed() && walk.enclosed && walk.support.is_some()
            && (walk.offset[0] + walk.step[0] + 112.).abs() < 7.
            && super::switch("LARP_CRUISE_WALK").as_deref() == Some("1") {
            tracing::info!("cruise stair timing: frame {id:?}, skipped {}, at {:.2}, {:.2}",
                r.motion.missed() - missed, walk.offset[0] + walk.step[0], walk.offset[1] + walk.step[1]);
        }
        if r.moves % 1800 == 0 {
            tracing::info!("cruise cadence: frame {id:?}, applied {}, missed {}", r.moves, r.motion.missed());
        }
    } else {
        if now < r.next { return; }
        r.next = now + 8;
    }
    // SAFETY: by contract; both entities were made by this mod.
    unsafe {
        if call(image + DOES_EXIST, &[r.boat[0], r.boat[1]])[0] & 0xff == 0 || call(image + DOES_EXIST, &[r.ship[0], r.ship[1]])[0] & 0xff == 0 {
            tracing::warn!("stretch rig: the boat or the ship is gone; rig off");
            super::SHIP_UNTIL.store(0, std::sync::atomic::Ordering::Relaxed);
            *guard = None;
            return;
        }
        let mut b = unplace(&call(image + GET_COORDS, &[r.boat[0], r.boat[1], 1]));
        let mut h = f32::from_bits(call(image + GET_HEADING, &[r.boat[0], r.boat[1]])[0] as u32);
        if !h.is_finite() || !b.iter().all(|v| v.is_finite()) {
            return;
        }
        let (raw, held_a, free_aim) = larp_hle::settings::shop::walk_controls();
        let steering = if let Some(wheel) = r.motion.wheel(now) {
            let speed = f32::from_bits(call(image + SPEED, &r.boat)[0] as u32);
            wheel.step(b, h, raw[0], speed, now)
        } else {
            // Only the hidden drive, only on an active captain trip. The
            // passenger stays under regular control. Feed measured motion
            // back into steering and the voyage watchdog, even on failure.
            let timer = image + GET_GAME_TIMER;
            let clock = (timer != 0 && now <= r.motion.steering_until())
                .then(|| call(timer, &[])[0] as u32);
            let wet = clock.is_some() && image + IN_WATER != 0
                && call(image + IN_WATER, &r.boat)[0] & 255 != 0;
            let near_water = r.motion.recent_water(b, now, wet);
            if let Some(dt) = r.motion.game_step(clock)
                && let Some((_, _, me)) = r.plate
                && let Some(target) = r.motion.remote_step(b, h, now, dt)
                && let (Some(w), Some(pose)) = (r.fixed_walk, r.fixed_pose.visible)
                && image + COLLIDED != 0 && call(image + COLLIDED, &r.boat)[0] & 255 == 0
                && image + IN_WATER != 0 && (wet || near_water)
                && me != [0; 2] && call(image + DOES_EXIST, &me)[0] & 255 != 0
                && call(image + IN_WATER, &me)[0] & 255 == 0
            {
                let p = unplace(&call(image + GET_COORDS, &[me[0], me[1], 1]));
                let distance = (p[0] - b[0]).hypot(p[1] - b[1]);
                if (90.0..=180.0).contains(&distance) && motion::aboard_at(w, pose, p)
                    && super::cruise::clear_remote_step(image, b, h, wet) {
                    let q = place(target);
                    call(image + SET_COORDS_NO_OFFSET, &[r.boat[0], r.boat[1], q[0], q[1], 0, 0, 0, 0]);
                    b = unplace(&call(image + GET_COORDS, &[r.boat[0], r.boat[1], 1]));
                    if !b.iter().all(|v| v.is_finite()) { return; }
                    if trace_motion() || (routes::trial() && (!wet || r.moves % 60 == 0)) {
                        tracing::info!("cruise test: remote drive step {now} at {:.3} {:.3} distance {distance:.2} wet {wet}", b[0], b[1]);
                    }
                }
            }
            let turn = r.motion.turn(b, h, now);
            // At the stern the distant drive can sleep through the captain's
            // order. Refresh at unchanged heading on departure or a
            // confirmed standstill. Never steer using commanded headway.
            if turn.is_none() && r.plate.is_some()
                && let Some(speed) = r.motion.departure_speed(now)
            {
                // A dry frame must not consume the next anchor retry.
                if b[2] < 2. && wet && r.motion.wake_due(now) {
                    super::cruise::release_anchor(image, r.boat);
                    tracing::info!("cruise: refreshed stationary drive at {now} ms in water");
                }
                if trace_motion() {
                    tracing::info!("cruise test: stationary drive refresh {now} at {:.5} {:.5} yaw {h:.6} speed {speed:.3}", b[0], b[1]);
                }
                Some((h, speed))
            } else {
                turn
            }
        };
        if let Some((next, speed)) = steering {
            let rotation = place([0., 0., next]);
            call(image + SET_ROTATION, &[r.boat[0], r.boat[1], rotation[0], rotation[1], 2, 1]);
            // SET_ROTATION clears the helm boat's velocity. As in the
            // original maker pass, apply the commanded speed immediately
            // after a turn. Both commands expire together.
            call(image + FORWARD_SPEED, &[r.boat[0], r.boat[1], f(speed), 0]);
            h = next;
        }
        // Convert the forward drive point once, after steering. Camera,
        // deck meshes, collisions and everyone aboard share the same pose.
        let b = if r.plate.is_some() { super::cruise::deck_origin(b, h) } else { b };
        let stick = r.motion.walk_input(raw, now, r.walk.is_some_and(|w| !w.riding));
        // Keep steering and telemetry on the real helm. Apply one shared
        // pose to the visible hull, contact plates, rooms and passenger.
        let trace = trace_motion().then(|| (r.readback(image), b, h));
        let pose = if r.plate.is_none() { (b, h) }
            else { r.motion.display_pose(b, h, now) };
        let origin = super::cruise::deck::world(pose.0, pose.1, r.offset, r.z);
        let logged = now >= r.next_log;
        if logged {
            r.next_log = now + r.log_every;
            let sp = unplace(&call(image + GET_COORDS, &[r.ship[0], r.ship[1], 1]));
            tracing::info!("stretch rig: boat ({:.2} {:.2} {:.2}) heading {:.1}, speed {:.1}; ship read back ({:.2} {:.2} {:.2}), {:.2} m from where it was last put ({} puts)", b[0], b[1], b[2], h.to_degrees(), f32::from_bits(call(image + SPEED, &[r.boat[0], r.boat[1]])[0] as u32), sp[0], sp[1], sp[2], ((sp[0] - origin[0]).powi(2) + (sp[1] - origin[1]).powi(2)).sqrt(), r.moves);
        }
        let (b, h) = pose;
        // When the helm is parked, sample actual movement before moving
        // any support. In transit the passenger advances in the ship frame.
        let parked = now > r.motion.steering_until()
            && r.fixed_pose.visible == Some([b[0], b[1], h]);
        let anchored = r.plate.filter(|_| parked && r.walk.is_some_and(|w| w.support.is_some() && !w.riding))
            .map(|(_, _, me)| (unplace(&call(image + GET_COORDS, &[me[0], me[1], 1])), b));
        // Read before carriage, once for both the stride and its optional
        // diagnostic. Do not poll native tasks on idle or lift frames.
        let moving = !free_aim && stick[0].hypot(stick[1]) > 0.18;
        let gait = if (moving || trace_gait() || (parked && r.motion.coasting(now))) && r.walk.is_some_and(|w| w.support.is_some() && !w.riding) {
            r.plate.and_then(|(_, _, me)| read_gait(image, me))
        } else {
            None
        };
        let sprint = moving && super::cruise::deck::fast_stride(gait, held_a);
        let helm_pivot = anchored.is_some() && moving && !held_a
            && gait == Some([true, false, false]) && r.walk.is_some_and(flat_helm)
            && r.plate.is_some_and(|(_, _, me)| check_footing(image, me, false));
        let mut face = None;
        let mut parked_coast = false;
        let before = r.surface.id;
        // Selection is separate from ownership. A missing prerequisite
        // leaves the normal controller and camera in charge.
        if routes::preferred() && !r.surface.retiring && (before == [0; 2] || r.walk.is_some())
            && let (Some((_, _, me)), Some(previous)) = (r.plate, r.fixed_pose.visible)
            && me != [0; 2] && call(image + DOES_EXIST, &me)[0] & 255 != 0
            && native_deck::can_walk(image)
        {
            let (local, altitude) = r.surface.observe_route(image, now, r.boat, me, previous);
            let on_foot = native_deck::on_foot(image, me);
            if let Some(step) = r.surface.update(image, me, r.boat, local, altitude, on_foot, now) {
                r.motion.direct(&mut r.walk, step, now);
            }
        }
        let routes_on = r.surface.id != [0; 2] && !r.surface.retiring && r.walk.is_some();
        let release_surface = before != [0; 2] && !routes_on;
        if !routes_on && let Some((step, turn)) = r.walk.and_then(|step|
            super::cruise::deck::passenger_frame(image, r.boat, step, h, now, frame,
                (stick, sprint, free_aim), anchored, r.plate.map(|(_, _, passenger)| passenger), helm_pivot,
                r.fixed_pose.mounted().filter(|_| now <= r.motion.steering_until()))) {
            face = turn;
            parked_coast = anchored.is_some() && !free_aim && stick == [0.; 2];
            r.motion.direct(&mut r.walk, step, now);
        } else {
            r.motion.sample(&mut r.walk, now);
        }
        let check_contact = trace.as_ref().is_some_and(|(measured, _, _)| measured.player > 0.08);
        if let Some((measured, real, yaw)) = trace {
            let busy = BUSY_RIG.swap(0, std::sync::atomic::Ordering::Relaxed);
            let id = frame.unwrap_or(0);
            let [f,r,z] = r.walk.map_or([0.; 3], |w| [w.offset[0]+w.step[0], w.offset[1]+w.step[1], w.z]);
            tracing::info!("cruise frame: {id} {now} {:.5} {:.5} {yaw:.7} {:.5} {:.5} {h:.7} {:.4} {:.4} {f:.5} {r:.5} {z:.5} {} {:.5} {:.5} {:.3} {:.5} {busy}",
                real[0], real[1], b[0], b[1], raw[0], raw[1], measured.people, measured.horizontal,
                measured.vertical, measured.angle, measured.player);
        }
        // The distant exterior includes sealed deck surfaces that can
        // obstruct the stairwell and both lower lift halls. Keep all
        // walking plates, room pieces, furnishings and the helm live.
        let hide = r.motion.overlaps_exterior(r.walk, r.hull_hidden) && !r.rooms.is_empty();
        if hide != r.hull_hidden {
            call(image + SET_VISIBLE, &[r.ship[0], r.ship[1], u64::from(!hide)]);
            r.hull_hidden = hide;
            tracing::info!("cruise interiors: exterior hidden {hide}");
        }
        let q = place(origin);
        call(image + SET_COORDS_NO_OFFSET, &[r.ship[0], r.ship[1], q[0], q[1], 0, 0, 0, 0]);
        let rot = place([0.0, 0.0, h + r.turn.to_radians()]);
        call(image + SET_ROTATION, &[r.ship[0], r.ship[1], rot[0], rot[1], 2, 1]);
        r.moves += 1;
        if r.push > 0.0 {
            call(image + FORWARD_SPEED, &[r.boat[0], r.boat[1], f(r.push), 0]);
        }
        if let Some((plate, pz, me)) = r.plate {
            let native = native_helm().then(|| r.native.observe(image, now, r.boat, plate, me, b));
            let prot = place([0.0, 0.0, h]);
            let reserve = r.walk.and_then(|w|w.support).filter(|_| routes_on);
            let pq = place([b[0], b[1], pz]);
            call(image + SET_COORDS_NO_OFFSET, &[plate[0], plate[1], pq[0], pq[1], 0, 0, 0, 0]);
            call(image + SET_ROTATION, &[plate[0], plate[1], prot[0], prot[1], 2, 1]);
            if let Some(spare) = reserve {
                r.surface.place_route(image, plate, spare, before, b, h, me, now);
            } else if release_surface {
                r.surface.release_route(image, plate, r.fixed_walk.and_then(|w|w.support));
                r.helm_clear = false;
            }
            if let Some(speed) = native {
                native_deck::Helm::publish(image, plate, speed);
            }
            // At anchor leave frozen furnishings alone. Continue to write
            // the walking plates, active doors and lift. Include the previous
            // followers so a plate which just left the set is put back.
            let pose_key = [b[0], b[1], h];
            let previous = r.fixed_pose.mounted();
            let update_all = previous != Some(pose_key) || r.moves % 120 == 0 || release_surface || (routes_on && before == [0; 2]);
            let helm_support = r.walk.and_then(helm_mount);
            // Use the same displayed pose as the pile and passenger, even at
            // anchor or before the first cash prop has been made.
            crate::shopstash::project_ship_spot(r.boat, |[fw, rt, z]| {
                super::cruise::deck::world(b, h, [fw, rt], z)
            });
            let dynamic = |entity| [r.walk, r.fixed_walk].into_iter().flatten().any(|w|
                w.support == Some(entity) || w.followers.contains(&entity) || w.car.is_some_and(|(e, _)| e == entity));
            for &RoomMount { entity, model, loc: [fw, rt, z], turn } in r.rooms.iter().chain(&r.details).chain(&r.cash) {
                if !update_all && !matches!(model, FORE_SHAFT | STAIR_DOOR | GLASS_LEFT | GLASS_RIGHT)
                    && !dynamic(entity) { continue; }
                if call(image + DOES_EXIST, &entity)[0] & 255 == 0 || call(image + super::GET_ENTITY_MODEL, &entity)[0] != model { continue; }
                // Keep the open car on the shifted cabin landing. Hide
                // the older casing until the passenger boards again.
                if model == FORE_SHAFT {
                    let hidden = motion::on_cabin_landing(r.walk);
                    if hidden != r.fore_shaft_hidden {
                        call(image + SET_VISIBLE, &[entity[0], entity[1], u64::from(!hidden)]);
                        r.fore_shaft_hidden = hidden;
                        tracing::info!("cruise cabins: shaft hidden {hidden}");
                    }
                }
                let point = if reserve.is_some() && model == mm3(super::cruise::PLATE) {
                    if reserve == Some(entity) || entity == r.surface.mobile { continue; }
                    if entity == r.surface.pad { [fw, rt, z] } else { [fw, rt, -52.] }
                } else if let Some((_, mount)) = helm_support.filter(|(e, _)| *e == entity) {
                    if trace_helm_support() && anchored.is_some() && r.walk.is_some_and(flat_helm) {
                        let prior = unplace(&call(image + GET_COORDS, &[entity[0], entity[1], 1]));
                        let requested = [b[0], b[1], mount[2]];
                        tracing::info!("cruise fixed support: {} previous {prior:.5?} target {requested:.5?}", frame.unwrap_or(0));
                    }
                    mount
                } else {
                    r.walk.and_then(|w| contact_point(w, entity, [fw, rt, z])).unwrap_or([fw, rt, z])
                };
                let q = place(super::cruise::deck::world(b, h, [point[0], point[1]], point[2]));
                call(image + SET_COORDS_NO_OFFSET, &[entity[0], entity[1], q[0], q[1], 0, 0, 0, 0]);
                let turn = turn + motion::door_angle(model, r.walk);
                let rotation = if turn == 0.0 { prot } else {
                    place(super::cruise::lights::rotation(model, point, h + turn.to_radians()))
                };
                call(image + SET_ROTATION, &[entity[0], entity[1], rotation[0], rotation[1], 2, 1]);
            }
            if !routes_on {
                rim_contact(image, r.walk, &r.rooms, plate, [0.; 2], &mut r.helm_clear);
                if let Some((stairs, cleared)) = &mut r.stair_rim {
                    rim_contact(image, r.walk, &r.rooms, *stairs, STAIR_LANDING, cleared);
                }
            }
            if update_all || !r.crew.is_empty() {
                let captain = r.captain.iter().map(|m| (m, None));
                let crew = r.crew.iter_mut().map(|(m, watch)| (&*m, Some(watch)));
                for (&RoomMount { entity, model, loc: [fw, rt, z], turn }, watch) in captain.chain(crew) {
                    if entity == me || call(image + DOES_EXIST, &entity)[0] & 255 == 0
                        || call(image + super::GET_ENTITY_MODEL, &entity)[0] != model { continue; }
                    let next = super::cruise::deck::world(b, h, [fw, rt], z);
                    if let (Some(old), Some(watch)) = (previous, watch) {
                        let actual = unplace(&call(image + GET_COORDS, &[entity[0], entity[1], 1]));
                        if watch.interrupt(r.moves, old, [fw, rt, z], actual, next) {
                            if trace_motion() {
                                tracing::info!("cruise interruption: {} {} post {:.2?} from {actual:.3?}", r.moves, entity[1], [fw, rt, z]);
                            }
                            call(image + CLEAR_NOW, &[entity[0], entity[1], 0, 0]);
                        }
                    }
                    let q = place(next);
                    call(image + SET_COORDS_NO_OFFSET, &[entity[0], entity[1], q[0], q[1], 1, 1, 1, 0]);
                    call(image + super::SET_ENTITY_HEADING, &[entity[0], entity[1], f(h + turn.to_radians())]);
                }
            }
            r.fixed_pose.placed(pose_key);
            r.fixed_walk = r.walk;
            let pz = r.walk.map_or(pz, |walk| walk.z);
            let center = r.walk.map_or(b, |walk| super::cruise::deck::world(b, h, walk.offset, pz));
            let p = unplace(&call(image + GET_COORDS, &[me[0], me[1], 1]));
            // Match the same single projection used for the deck mounts
            // and readback, avoiding a second rounding in map space.
            let contact = r.walk.map_or(center, |w| super::cruise::deck::world(b, h,
                [w.offset[0] + w.step[0], w.offset[1] + w.step[1]], pz));
            let near = if r.walk.is_some_and(|w| w.support.is_some()) { contact } else { center };
            let on = ((p[0] - near[0]).powi(2) + (p[1] - near[1]).powi(2)).sqrt() < 30.0 && (p[2] - pz).abs() < 6.0;
            // (Only while the boat moves: at rest he walks the deck, which a
            // place set on every put would stop: run 669.)
            let moved = r.last.is_some_and(|l| ((b[0] - l[0]).powi(2) + (b[1] - l[1]).powi(2)).sqrt() > 0.03);
            if let Some(walk) = r.walk {
                if on && (walk.enclosed || walk.car.is_some()) && !r.rooms.is_empty() {
                    super::cruise::lights::draw(image, b, h, walk, &mut r.cabin_light);
                }
                if routes_on {
                    r.last = Some(b);
                    return;
                }
                // Keep the plate frozen and level. Never warp the player onto
                // it from elsewhere. Carry only a change in tread height
                // for someone standing on the last tread. Preserve jumping.
                if let Some(step) = &mut r.walk { step.rise = 0.; }
                let grounded = on && super::cruise::deck::grounded(p[2], pz);
                let gap = (contact[0] - p[0]).hypot(contact[1] - p[1]);
                let mut blocked = parked_coast && grounded && r.motion.blocked_coast(walk, now, gap);
                let mut renew = false;
                if parked_coast && r.motion.coasting(now) {
                    let idle = parked_coast && grounded && coast_idle((raw, held_a, free_aim), gait, p[2] - pz);
                    let miss = idle.then_some([p[0] - contact[0], p[1] - contact[1]]);
                    let rebound = r.motion.tangent_rebound(walk, now, miss);
                    if !test_coast_stop() {
                        let valid = idle && check_footing(image, me, false);
                        renew = r.motion.replant(walk, now, valid, blocked || rebound, gap);
                        if renew && trace_motion() {
                            tracing::info!("cruise rail plant: {now} gap {gap:.6} idle {valid}");
                        }
                    } else if blocked || rebound {
                        let applied = idle && check_footing(image, me, true);
                        blocked |= applied;
                        tracing::info!("cruise coast stop: {now} gap {gap:.4} idle {idle} applied {applied} rebound {rebound}");
                    }
                } else {
                    r.motion.clear_contact();
                }
                let turn = r.motion.deck_turn(walk, h, now, grounded && !free_aim, stick);
                if trace_motion() {
                    let heading = f32::from_bits(call(image + GET_HEADING, &me)[0] as u32);
                    if trace_gait() && on && !walk.riding {
                        let area = if anchored.is_some() { "anchor" } else { "sea" };
                        log_gait(now, area, (raw, held_a, free_aim), gait);
                    }
                    // The frame trace records intended travel. Keep the actor's
                    // world position before this tick's carry for comparison.
                    tracing::info!("cruise input: anchored {} sprint {sprint} free {free_aim} heading {heading:.5} actor {:.5} {:.5} {:.5} grounded {grounded}",
                        anchored.is_some(), p[0], p[1], p[2]);
                }
                let striding = grounded && moving && face.is_some() && !walk.riding && walk.support.is_some();
                let until = r.motion.passenger_reads(now, striding, renew);
                super::STOP_READS_UNTIL.store(until, std::sync::atomic::Ordering::Relaxed);
                if on && p[2] > pz + 1.8 && h.is_finite() {
                    let rise = if (p[2] - (pz - walk.rise + 2.98)).abs() < 0.4 { walk.rise } else { 0. };
                    let target = [contact[0], contact[1], p[2] + rise];
                    // Do not fight the game's walk, turn, or weapon wheel
                    // over floating-point noise when tracking a native step.
                    let tolerance = if anchored.is_some() && face.is_none() { 0.015 } else { 0.001 };
                    let mut reset = None;
                    if rise.abs() > 0.0001 || gap > tolerance || renew {
                        // Keep the physics contact at the exact measured
                        // position. A renewal has no displacement.
                        let t = place(if renew { p } else { target });
                        // Match fixed crew carriage only at rest. Keep
                        // native walking, jumping and lift motion intact.
                        let planted = u64::from(renew || blocked || r.motion.planted());
                        call(image + SET_COORDS_NO_OFFSET, &[me[0], me[1], t[0], t[1], 1, 1, planted, 0]);
                        // A missed update can pull a resting passenger back to
                        // the last world-space foot target during a turn.
                        if face.is_none() && (blocked || r.motion.settling(now)) && image + GET_ROTATION != 0 && image + SET_ROTATION != 0 {
                            reset = Some(unplace(&call(image + GET_ROTATION, &[me[0], me[1], 2])));
                        }
                        r.carried += 1;
                    }
                    if let Some((goal, ms)) = face.filter(|_| grounded && !free_aim) {
                        let read = f32::from_bits(call(image + GET_HEADING, &me)[0] as u32);
                        if let Some(angle) = super::cruise::deck::turn_toward(read, goal, ms) {
                            let args = [me[0], me[1], f(angle)];
                            call(image + super::SET_ENTITY_HEADING, &args);
                            call(image + super::SET_PED_DESIRED_HEADING, &args);
                        }
                    } else {
                        // Match the calibrated on-foot doorway probe. Keep the
                        // character's desired direction in sync after repositioning.
                        let turn_request = turn.and_then(|delta| {
                            let facing = f32::from_bits(call(image + GET_HEADING, &me)[0] as u32);
                            r.motion.passenger_heading(facing, delta).map(|angle| (facing, angle))
                        });
                        let yaw = turn_request.map(|(_, angle)| angle);
                        let pose = reset.and_then(|rot| planted_rotation(rot, yaw));
                        if let Some([xy, z]) = pose {
                            call(image + SET_ROTATION, &[me[0], me[1], xy, z, 2, 1]);
                        }
                        if let Some((facing, angle)) = turn_request {
                            if r.moves % 120 == 0 && super::switch("LARP_CRUISE_WALK").as_deref() == Some("1") {
                                tracing::info!("cruise idle: hull {:.2} facing {:.2} request {:.2}", h.to_degrees(), facing.to_degrees(), angle.to_degrees());
                            }
                            let args = [me[0], me[1], f(angle)];
                            if pose.is_none() { call(image + super::SET_ENTITY_HEADING, &args); }
                            call(image + super::SET_PED_DESIRED_HEADING, &args);
                        }
                    }
                    // Opt-in readback distinguishes a rejected placement
                    // from physics between two accepted frame samples.
                    if check_contact && let Some(support) = walk.support
                        && call(image + DOES_EXIST, &support)[0] & 255 != 0 {
                        let xy = |[a,b]: [u64; 2]| unplace(&call(image + GET_COORDS, &[a,b,1]));
                        let actor = xy(me);
                        let plate = xy(support);
                        let err = |a: [f32; 3], b: [f32; 3]| (a[0]-b[0]).hypot(a[1]-b[1]);
                        tracing::info!("cruise placement: {} player {:.5} support {:.5} separation {:.5}",
                            frame.unwrap_or(0), err(actor, contact), err(plate, contact), err(actor, plate));
                    }
                }
            } else if !routes_on && native.is_none() && let (true, true, Some(l)) = (on, moved, r.last) {
                let t = place([p[0] + b[0] - l[0], p[1] + b[1] - l[1], p[2]]);
                call(image + SET_COORDS_NO_OFFSET, &[me[0], me[1], t[0], t[1], 0, 0, 0, 0]);
                r.carried += 1;
            }
            if logged {
                let (dx, dy) = (p[0] - b[0], p[1] - b[1]);
                let (fw, rt) = (-h.sin() * dx + h.cos() * dy, h.cos() * dx + h.sin() * dy);
                tracing::info!("stretch rig: the player at forward {fw:.2} right {rt:.2} z {:.2} of the boat, on the plate {on}, carried {} times", p[2], r.carried);
            }
        }
        if let Some(walk) = r.walk {
            super::cruise::film::frame(image, walk, now);
        }
        r.last = Some(b);
    }
}

/// joaat, the hash of the scenarios' names (as script_hashes.tsv lists them).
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

fn f(v: f32) -> u64 {
    u64::from(v.to_bits())
}

/// The entity of the n-th made vehicle or ped (of that kind) that exists.
fn entity_of_made(list: &[Made], kind: Kind, n: usize) -> Option<[u64; 2]> {
    list.iter().filter(|m| m.kind == kind && m.entity != [0; 2]).nth(n).map(|m| m.entity)
}

fn nums(s: &str) -> Vec<f32> {
    s.split(',').filter_map(|x| x.trim().parse().ok()).collect()
}

/// A bounded movement check for one newly requested prop. Never search
/// the map for a matching model: the original may be a static building.
struct Slide {
    key: u64,
    origin: [f32; 3],
    metres: f32,
    heading: f32,
    start: u64,
    until: u64,
    handle: Option<[u64; 2]>,
    next_sample: u64,
    next_probe: u64,
}

fn slide_position(origin: [f32; 3], metres: f32, elapsed: u64) -> [f32; 3] {
    // Hold at both ends to compare a stable shot and the collision mask.
    let fraction = match elapsed {
        0..=10_000 => 0.0,
        10_001..=20_000 => (elapsed - 10_000) as f32 / 10_000.0,
        20_001..=30_000 => 1.0,
        30_001..=40_000 => (40_000 - elapsed) as f32 / 10_000.0,
        _ => 0.0,
    };
    [origin[0] + metres * fraction, origin[1], origin[2]]
}

// Cast across the object's local width. Count only hits on the copy itself.
// This tests the surface, not whether a player can ride it.
pub(super) unsafe fn cross_section(image: usize, h: [u64; 2], at: [f32; 3], bounds: ([f32; 3], [f32; 3]), heading: f32) -> (u32, u32) {
    let (lo, hi) = bounds;
    let mut mask = 0;
    let mut complete = 0;
    for (i, x) in [0.012, 0.25, 0.5, 0.75, 0.988].iter().enumerate() {
        for (j, z) in [0.1, 0.5, 0.988].iter().enumerate() {
            let bit = 1 << (i * 3 + j);
            let (sin, cos) = heading.to_radians().sin_cos();
            let dx = lo[0] + (hi[0] - lo[0]) * x;
            let point = |y| place([at[0] + dx * cos - y * sin, at[1] + dx * sin + y * cos, at[2] + lo[2] + (hi[2] - lo[2]) * z]);
            let a = point(lo[1] - 0.4);
            let b = point(hi[1] + 0.4);
            let (mut hit, mut end, mut normal, mut entity) = ([0u64; 4], [0u64; 4], [0u64; 4], [0u64; 4]);
            // SAFETY: synchronous probe on the maker thread with full vector output buffers.
            unsafe {
                let ray = call(image + super::LOS_PROBE, &[a[0], a[1], b[0], b[1], 511, 0, 0, 0])[0];
                let result = call(image + super::SHAPE_RESULT, &[
                    ray, hit.as_mut_ptr() as u64, end.as_mut_ptr() as u64, normal.as_mut_ptr() as u64, entity.as_mut_ptr() as u64, 0,
                ])[0] as u32;
                if result == 2 {
                    complete += 1;
                    if hit[0] & 255 != 0 && [entity[0], entity[1]] == h {
                        mask |= bit;
                    }
                }
            }
        }
    }
    (mask, complete)
}

impl Slide {
    /// # Safety
    /// Only on the rooms maker thread while the scene is live.
    unsafe fn advance(&mut self, image: usize, s: &Rooms, now: u64) -> bool {
        if now >= self.until {
            tracing::info!("slide: {:#x} finished, copy {:x?}", self.key, self.handle);
            return false;
        }
        let Some(p) = s.props.iter().find(|p| {
            p.room.is_none() && p.extra.is_none() && p.model == self.key && p.at == self.origin && p.until == self.until
        }) else {
            tracing::warn!("slide: {:#x} no staged prop", self.key);
            return false;
        };
        if p.state != super::PropState::Made {
            return true;
        }
        let h = p.entity;
        // SAFETY: use the creation task's two-cell handle. Stop on a lost,
        // replaced, mismatched or attached object before changing its position.
        unsafe {
            if h == [0; 2] || self.handle.is_some_and(|old| old != h)
                || call(image + DOES_EXIST, &h)[0] & 255 == 0
                || call(image + super::GET_ENTITY_MODEL, &h)[0] != self.key
                || call(image + IS_ATTACHED, &h)[0] & 255 != 0 {
                tracing::warn!("slide: {:#x} lost the copy", self.key);
                return false;
            }
            self.handle = Some(h);
            let elapsed = now.saturating_sub(self.start);
            let to = slide_position(self.origin, self.metres, elapsed);
            if now >= self.next_sample {
                // Read before sending the next command, including while at rest.
                let actual = unplace(&call(image + GET_COORDS, &[h[0], h[1], 1]));
                tracing::info!("slide: {:#x} copy {h:x?} t {elapsed} measured {actual:.3?} target {to:.3?}", self.key);
                self.next_sample = now + 500;
                if elapsed >= self.next_probe && elapsed % 20_000 < 10_000 {
                    if let Some(bounds) = super::measured_box(image, self.key, 500.0) {
                        let here = cross_section(image, h, actual, bounds, self.heading);
                        let origin = cross_section(image, h, self.origin, bounds, self.heading);
                        tracing::info!("slide: {:#x} t {elapsed} collision (mask, completed) here {here:?} origin {origin:?}", self.key);
                    }
                    self.next_probe += 20_000;
                }
            }
            if (10_000..=20_250).contains(&elapsed) || (30_000..=40_250).contains(&elapsed) {
                let q = place(to);
                call(image + SET_COORDS_NO_OFFSET, &[h[0], h[1], q[0], q[1], 0, 0, 0, 0]);
            }
        }
        true
    }
}

/// On the maker thread, with the world begun.
///
/// # Safety
/// As `call`, on the rooms' maker thread.
pub(super) unsafe fn tick(image: usize, me: [u64; 2], s: &mut Rooms, now: u64, world: u64) {
    if (125_000..155_000).contains(&world) && trace_gait() {
        // SAFETY: current maker callback after disembarking. The opening
        // flyover has no controllable actor for a ground comparison.
        if test_rail_plant() {
            if let Ok(mut state) = SHORE_SAMPLE.try_lock() {
                state.0 = me;
                state.1 = now + (155_000 - world).min(500);
            }
        } else {
            log_gait(now, "shore", larp_hle::settings::shop::walk_controls(), unsafe { read_gait(image, me) });
        }
    }
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        let Some(v) = super::switch("LARP_STRETCH") else { return };
        let steps = v
            .split('|')
            .filter_map(|g| {
                let (what, at) = g.trim().rsplit_once('@')?;
                Some((what.trim().to_owned(), (at.trim().trim_start_matches('w').parse::<f64>().ok()? * 1000.0) as u64, false))
            })
            .collect::<Vec<_>>();
        tracing::info!("stretch: on, {} steps", steps.len());
        *guard = Some(Stretch { steps, slide: None, made: Vec::new(), next_look: 0, follow: Vec::new(), runner_hidden: false });
    }
    let Some(st) = guard.as_mut() else { return };
    let Some(maker) = s.maker else { return };
    // SAFETY: by contract, throughout.
    unsafe {
        // Polls: a task ends with status 5 (+0x12) and its entity at +0x28.
        for m in st.made.iter_mut().filter(|m| !m.done && m.task != 0) {
            let Some(b) = read(m.task, 0x40) else { continue };
            let status = b.get(0x12).copied().unwrap_or(0);
            if status == 5 || status == 6 || status == 7 || now > m.since + 30_000 {
                let entity = [u64_at(&b, 0x28), u64_at(&b, 0x30)];
                let unpin: extern "win64" fn(*mut u64) = std::mem::transmute(image + TASK_UNPIN);
                let mut h = m.holder;
                unpin(h.as_mut_ptr());
                m.done = true;
                let exists = entity[0] != 0 && call(image + DOES_EXIST, &[entity[0], entity[1]])[0] & 0xff != 0;
                if exists {
                    m.entity = entity;
                    let at = unplace(&call(image + GET_COORDS, &[entity[0], entity[1], 1]));
                    m.last = at;
                    let d = dims(image, m.model);
                    tracing::info!("stretch: {:?} {} made after {} ms at ({:.2} {:.2} {:.2}); model box {:?}; script entity table {:?}", m.kind, m.name, now - m.since, at[0], at[1], at[2], d, script_pool(image));
                } else {
                    tracing::warn!("stretch: {:?} {} not made: status {status} after {} ms", m.kind, m.name, now - m.since);
                }
            }
        }
        let due: Vec<String> = st
            .steps
            .iter_mut()
            .filter(|x| !x.2 && world >= x.1)
            .map(|x| {
                x.2 = true;
                x.0.clone()
            })
            .collect();
        for step in due {
            let parts: Vec<&str> = step.split(':').collect();
            let entity_of = |list: &[Made], kind: Kind, n: usize| list.iter().filter(|m| m.kind == kind && m.entity != [0; 2]).nth(n).map(|m| m.entity);
            match parts.as_slice() {
                ["nativedeck", mode, n, x] => {
                    if let (Ok(n), Ok(x)) = (n.parse::<usize>(), x.parse::<f32>())
                        && let Some(boat) = entity_of(&st.made, Kind::Vehicle, n)
                    {
                        native_deck::start(image, now, me, boat, s, mode, x);
                    } else {
                        tracing::warn!("native trial: {step} missing test boat");
                    }
                }
                ["nativeboard"] => native_deck::board(image, me, now),
                [k @ ("veh" | "ped"), model, at] => {
                    let p = nums(at);
                    if p.len() < 4 {
                        continue;
                    }
                    if let Some((in_use, cap)) = script_pool(image) {
                        if in_use + 1 > cap as i32 - RESERVE_FOR_GAME {
                            tracing::warn!("stretch: {step} refused by the guard ({in_use} of {cap} in use)");
                            continue;
                        }
                    }
                    let kind = if *k == "veh" { Kind::Vehicle } else { Kind::Ped };
                    let key = mm3(&model.to_ascii_lowercase());
                    let Some(token) = token_of(maker.native, if kind == Kind::Vehicle { VEHICLE_TASK } else { PED_TASK }) else {
                        tracing::warn!("stretch: no {kind:?} task type in the Native module");
                        continue;
                    };
                    let q = place([p[0], p[1], p[2]]);
                    let cells: Vec<u64> = match kind {
                        Kind::Vehicle => vec![key, 0, 0, 0xffff_ffff_0000_0000, q[0], q[1], f(p[3].to_radians()), 0x1_0100, 0, 1, 0xbf80_0000_0000_0000, 0, 0, u64::from(token)],
                        Kind::Ped => vec![key, q[0], q[1], f(p[3]), 0, 1, 0, 0, 0, 1, 0, 0, u64::from(token)],
                    };
                    let mut holder = [0u64; 4];
                    let made = with_program(image, maker.native, || {
                        let r = call(image + if kind == Kind::Vehicle { CREATE_VEHICLE } else { CREATE_PED }, &cells);
                        let task = r[0] as usize;
                        if task != 0 {
                            let pin: extern "win64" fn(*mut u64, u64) = std::mem::transmute(image + TASK_PIN);
                            pin(holder.as_mut_ptr(), task as u64);
                        }
                        task
                    });
                    let task = made.unwrap_or(0);
                    let header = super::read_u64(task).unwrap_or(0) as usize;
                    let typed = (maker.native..maker.native + 0x400_0000).contains(&header);
                    tracing::info!("stretch: {step}: task {task:#x} pin {:#x}, its type in the Native module {typed}", holder[0]);
                    if task == 0 || holder[0] as u32 == 0 || !typed {
                        continue;
                    }
                    st.made.push(Made { kind, name: (*model).to_owned(), model: key, task, holder, since: now, entity: [0; 2], done: false, last: [0.0; 3] });
                }
                ["cabinlight", mode] => {
                    let light = match *mode {
                        "normal" => "normal",
                        "off" => "off",
                        "blue" => "blue",
                        "medium" => "medium",
                        "strong" => "strong",
                        "wash" => "wash",
                        "ceiling" => "ceiling",
                        "carpet" => "carpet",
                        _ => continue,
                    };
                    if let Some(rig) = RIG.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
                        rig.cabin_light = Some((light, true));
                    }
                }
                [view @ ("view" | "deckview"), from, look] => {
                    let (a, b) = (nums(from), nums(look));
                    if a.len() == 3 && b.len() == 3 && a.iter().chain(&b).all(|v| v.is_finite()) {
                        let (mut eye, mut aim) = ([a[0], a[1], a[2]], [b[0], b[1], b[2]]);
                        if *view == "deckview" {
                            // The anchorage can settle at a different yaw on
                            // each load. Resolve both points from one reading.
                            let boat = RIG.lock().unwrap_or_else(|e| e.into_inner()).as_ref()
                                .filter(|r| r.walk.is_some()).map(|r| r.boat);
                            let Some(boat) = boat else { continue };
                            if call(image + DOES_EXIST, &boat)[0] & 255 == 0 { continue; }
                            let home = unplace(&call(image + GET_COORDS, &[boat[0], boat[1], 1]));
                            let h = f32::from_bits(call(image + GET_HEADING, &boat)[0] as u32);
                            if !h.is_finite() || !home.iter().all(|v| v.is_finite()) { continue; }
                            let home = super::cruise::deck_origin(home, h);
                            let project = |[x, y, z]: [f32; 3]| super::cruise::deck::world(home, h, [x, y], z);
                            (eye, aim) = (project(eye), project(aim));
                            tracing::info!("stretch: deck camera at {home:.3?}, heading {:.3}, eye {eye:.3?}, aim {aim:.3?}", h.to_degrees());
                        }
                        let ok = super::cam_point(image, s, eye, aim, 46.0);
                        tracing::info!("stretch: {step}: camera {ok}");
                    }
                }
                ["slide", model, at, offset, rest @ ..] if st.slide.is_none() => {
                    let Ok(heading) = rest.first().copied().unwrap_or("0").parse::<f32>() else { continue };
                    if !heading.is_finite() || rest.len() > 1 { continue; }
                    let (Some(key), Ok(metres)) = (super::hexnum(model), offset.parse::<f32>()) else { continue };
                    let pos = nums(at);
                    if pos.len() != 3 || !pos.iter().all(|v| v.is_finite()) || !(0.1..=50.0).contains(&metres.abs())
                        || key == 0 || call(image + super::IS_MODEL_IN_CDIMAGE, &[key])[0] & 255 == 0 {
                        tracing::warn!("stretch: {step}: unavailable");
                        continue;
                    }
                    let origin = [pos[0], pos[1], pos[2]];
                    let until = now + 48_000;
                    s.props.push(Prop::new(key, origin, heading, true, None, until, now));
                    st.slide = Some(Slide { key, origin, metres, heading, start: now, until, handle: None, next_sample: now, next_probe: 5_000 });
                    tracing::info!("slide: {key:#x} requested at {origin:?}, travel {metres} m");
                }
                // Isolate the game's own model collision on copies made by this
                // test. Never alter a dock entity or a regular cruise passenger.
                ["shipbounds", phase @ ("base" | "request" | "enable" | "move" | "after")] => {
                    if super::switch("LARP_CRUISE_BOUNDS").as_deref() != Some("1") { continue; }
                    let probe = |model: u64, h: [u64; 2], o: [f32; 3]| {
                        let Some((lo, hi)) = super::measured_box(image, model, 500.) else { return (0, 0) };
                        let mut hits = 0;
                        let mut ready = 0;
                        for i in 0..11 {
                            for j in 0..11 {
                                let x = o[0] + lo[0] + (hi[0] - lo[0]) * (i as f32 + 0.5) / 11.;
                                let y = o[1] + lo[1] + (hi[1] - lo[1]) * (j as f32 + 0.5) / 11.;
                                let a = place([x, y, o[2] + hi[2] + 0.3]);
                                let b = place([x, y, o[2] + lo[2] - 0.3]);
                                let ray = call(image + super::LOS_PROBE, &[a[0], a[1], b[0], b[1], 511, 0, 0, 0])[0];
                                let (mut hit, mut end, mut normal, mut ent) = ([0u64; 4], [0u64; 4], [0u64; 4], [0u64; 4]);
                                let status = call(image + super::SHAPE_RESULT, &[
                                    ray, hit.as_mut_ptr() as u64, end.as_mut_ptr() as u64, normal.as_mut_ptr() as u64,
                                    ent.as_mut_ptr() as u64, 0,
                                ])[0] as u32;
                                if status == 2 {
                                    ready += 1;
                                    if hit[0] & 255 != 0 && [ent[0], ent[1]] == h { hits += 1; }
                                }
                            }
                        }
                        (hits, ready)
                    };
                    for p in &s.props {
                        if p.state != super::PropState::Made || p.room.is_some() || p.extra.is_some()
                            || p.at[2] != 120. || p.heading != 0. || p.until != u64::MAX { continue; }
                        let h = p.entity;
                        if h == [0;2] || call(image + DOES_EXIST, &h)[0] & 255 == 0
                            || call(image + super::GET_ENTITY_MODEL, &h)[0] != p.model
                            || call(image + IS_ATTACHED, &h)[0] & 255 != 0 { continue; }
                        let pos = unplace(&call(image + GET_COORDS, &[h[0], h[1], 1]));
                        let model = p.model;
                        let disabled = call(image + Addr(0x3c09ca0), &h)[0] & 255;
                        let loaded = call(image + Addr(0x4469580), &[model, me[0], me[1]])[0] & 255;
                        let here = probe(model, h, pos);
                        let old = if *phase == "after" { probe(model, h, p.at) } else { (0,0) };
                        tracing::info!("ship bounds: {phase} {model:#018x} disabled {disabled} loaded {loaded} at {pos:.2?} here {here:?} old {old:?}");
                        match *phase {
                            "request" => {
                                call(image + FREEZE, &[h[0],h[1],1]);
                                call(image + Addr(0x4469ee0), &[model]);
                            }
                            "enable" => { call(image + Addr(0x3c134d0), &[h[0],h[1],1,1,0]); }
                            "move" => {
                                let q = place([p.at[0], p.at[1], p.at[2]+85.]);
                                call(image + SET_COORDS_NO_OFFSET, &[h[0],h[1],q[0],q[1],0,0,0,0]);
                            }
                            _ => {}
                        }
                    }
                }
                ["shipplace", area] => {
                    if super::switch("LARP_CRUISE_BOUNDS").as_deref() != Some("1") { continue; }
                    let at = unplace(&call(image + GET_COORDS, &[me[0],me[1],1]));
                    let q = place([at[0],at[1],at[2]-0.78]);
                    let inside = call(image + Addr(0x3e93280), &[q[0],q[1]])[0] as u32;
                    let outside = call(image + Addr(0x3e934b0), &[q[0],q[1]])[0] & 255;
                    let proxy = call(image + super::GET_INTERIOR_AT_COORDS, &[q[0],q[1]])[0] as u32;
                    tracing::info!("ship place: {area} at {at:.2?} proxy {proxy:#x} collision {inside:#x} outside {outside}");
                }
                ["obj", model, at, rest @ ..] => {
                    let p = nums(at);
                    if p.len() < 4 {
                        continue;
                    }
                    // The port survey records building keys without model names.
                    let key = if model.starts_with("0x") {
                        let Some(key) = super::hexnum(model) else { continue };
                        if key == 0 || call(image + super::IS_MODEL_IN_CDIMAGE, &[key])[0] & 255 == 0 {
                            tracing::warn!("stretch: {step}: unavailable");
                            continue;
                        }
                        key
                    } else {
                        mm3(&model.to_ascii_lowercase())
                    };
                    s.props.push(Prop::new(key, [p[0], p[1], p[2]], p[3], !rest.contains(&"snap"), None, u64::MAX, now));
                    tracing::info!("stretch: {step}: asked as a test prop (box {:?})", dims(image, key));
                }
                ["attach", model, n, off, rest @ ..] => {
                    let key = mm3(&model.to_ascii_lowercase());
                    let child = s.props.iter().find(|p| p.model == key && p.entity != [0; 2]).map(|p| p.entity);
                    let parent = n.parse().ok().and_then(|n| entity_of(&st.made, Kind::Vehicle, n));
                    let o = nums(off);
                    match (child, parent, o.len() >= 3) {
                        (Some(c), Some(v), true) => {
                            call(image + FREEZE, &[c[0], c[1], 0]);
                            let oq = place([o[0], o[1], o[2]]);
                            let collide = u64::from(rest.contains(&"collide"));
                            call(image + ATTACH, &[c[0], c[1], v[0], v[1], 0, oq[0], oq[1], 0, 0, 0, 0, collide, 0, 2]);
                            let on = call(image + IS_ATTACHED, &[c[0], c[1]])[0] & 0xff;
                            tracing::info!("stretch: {step}: attached {on} (collision {collide})");
                        }
                        _ => tracing::warn!("stretch: {step}: object {child:x?} or vehicle {parent:x?} not there"),
                    }
                }
                ["furiacontrol"] | ["furiauntrack"] => {
                    let untrack = step == "furiauntrack";
                    if st.steps.iter().filter(|(op, _, _)| op == "furiacontrol").count() == 1
                        && (!untrack || (st.steps.iter().filter(|(op, _, _)| op == "furiauntrack").count() == 1
                            && st.steps.iter().any(|(op, at, done)| op == "furiacontrol" && *done && world >= *at + 800)))
                        && let Some(v) = entity_of(&st.made, Kind::Vehicle, 0)
                    {
                        super::lottest::delivery::furia_control(image, v, untrack);
                    }
                }
                ["drive", n] => match n.parse().ok().and_then(|n| entity_of(&st.made, Kind::Vehicle, n)) {
                    Some(v) => {
                        call(image + INTO_VEHICLE, &[me[0], me[1], v[0], v[1], u64::from(u32::MAX)]);
                        call(image + ENGINE_ON, &[v[0], v[1], 1, 1, 0]);
                        tracing::info!("stretch: {step}: the player put in the driver's seat");
                    }
                    None => tracing::warn!("stretch: {step}: no such vehicle"),
                },
                ["put", at] => {
                    let p = nums(at);
                    if p.len() >= 3 {
                        let q = place([p[0], p[1], p[2]]);
                        call(image + REQUEST_COLLISION, &[q[0], q[1]]);
                        call(image + SET_COORDS, &[me[0], me[1], q[0], q[1], 0, 0, 0, 0, 0]);
                        if let Some(h) = p.get(3) {
                            call(image + SET_HEADING, &[me[0], me[1], u64::from(h.to_bits())]);
                        }
                        tracing::info!("stretch: {step}: the player put there");
                    }
                }
                // Every pool entity within r m of the player, as
                // LARP_ROOMS_NEAR logs them (label w<world s>; nearnames.py).
                ["islandpad"] => {
                    let [x, y, _] = super::islandclear::PAD;
                    let hits: Vec<_> = (0..=8).map(|i| {
                        let (s, c) = (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
                        let r = if i == 8 { 0.0 } else { 2.6 };
                        super::air::pad_surface(image, x + c * r, y + s * r)
                    }).collect();
                    tracing::info!("island trial: skids and centre {hits:?}");
                }
                ["grove", op, arg] => grove_trial(image, me, s, op, arg),
                // Private rehearsal only. Both copies use the same model,
                // so target the measured hall pivot instead of the room.
                ["runner", action @ ("hide" | "restore")] => {
                    let hide = *action == "hide";
                    if hide == st.runner_hidden || image + super::CREATE_MODEL_HIDE == 0
                        || image + super::REMOVE_MODEL_HIDE == 0 { continue; }
                    if hide && (s.room.and_then(|i| s.table.get(i)?.home) != Some(0x504d4801)
                        || !st.steps.iter().any(|(op, at, done)| op == "runner:restore" && !*done && *at > world)) {
                        continue;
                    }
                    let p = place([-1436.99, 2998.15, 14.24]);
                    let radius = u64::from(0.50_f32.to_bits());
                    let model = mm3("mint_rug_runner_01a");
                    if hide {
                        call(image + super::CREATE_MODEL_HIDE, &[p[0], p[1], radius, model, 1, 0]);
                    } else {
                        call(image + super::REMOVE_MODEL_HIDE, &[p[0], p[1], radius, model, 0]);
                    }
                    st.runner_hidden = hide;
                    tracing::info!("Belville runner trial: {action} requested");
                }
                ["near", r] => {
                    let r: f32 = r.trim().parse().unwrap_or(12.0);
                    let at = unplace(&call(image + GET_COORDS, &[me[0], me[1], 1]));
                    if super::POOLS.lock().unwrap_or_else(|e| e.into_inner()).is_empty() {
                        super::census(image);
                    }
                    super::near(image, at, r, &format!("w{}", world / 1000));
                }
                // Every person of the ped pool within r m of the player:
                // model key, place, heading-free, scenario use (who is staff?).
                ["census", r] => {
                    let r: f32 = r.trim().parse().unwrap_or(20.0);
                    let at = unplace(&call(image + GET_COORDS, &[me[0], me[1], 1]));
                    let people = super::people_within(image, at, r);
                    let health = call(image + super::GET_ENTITY_HEALTH, &me)[0] as i32;
                    tracing::info!("stretch census: {} people within {r} m of ({:.2} {:.2} {:.2}), the player left out, player health {health}", people.len(), at[0], at[1], at[2]);
                    for (h, model, p) in people {
                        let scen = call(image + USING_SCENARIO, &[h[0], h[1]])[0] & 0xff;
                        let mission = call(image + IS_MISSION_ENTITY, &[h[0], h[1]])[0] & 0xff;
                        let script = call(image + ENTITY_SCRIPT, &[h[0], h[1]])[0] as u32;
                        let group = call(image + super::palmer::GET_REL, &h)[0] as u32;
                        let fighting = call(image + super::palmer::IN_COMBAT, &[h[0], h[1], me[0], me[1]])[0] & 255;
                        tracing::info!("stretch census: model {model:#018x} at ({:.2} {:.2} {:.2}) scenario {scen} mission {mission} script {script:08x} group {group:08x} fighting_owner {fighting}", p[0], p[1], p[2]);
                    }
                }
                ["releaseped", n] => {
                    let Some(m) = n.parse::<usize>().ok().and_then(|n| st.made.iter_mut()
                        .filter(|m| m.kind == Kind::Ped && m.entity != [0; 2]).nth(n)) else { continue };
                    let mut h = m.entity;
                    if h != me && call(image + DOES_EXIST, &h)[0] & 255 != 0
                        && call(image + super::GET_ENTITY_MODEL, &h)[0] == m.model {
                        call(image + RELEASE_PED, &[h.as_mut_ptr() as u64]);
                        m.entity = [0; 2];
                        tracing::info!("stretch: {step}: released test ped {}", m.name);
                    }
                }
                ["keep", n] => match n.parse().ok().and_then(|n| entity_of(&st.made, Kind::Ped, n)) {
                    Some(e) => {
                        call(image + BLOCK_EVENTS, &[e[0], e[1], 1]);
                        call(image + KEEP_TASK, &[e[0], e[1], 1]);
                        call(image + FLEE_ATTRIBUTES, &[e[0], e[1], 0, 0]);
                        tracing::info!("stretch: {step}: events blocked, task kept, flee attributes off");
                    }
                    None => tracing::warn!("stretch: {step}: no such ped"),
                },
                ["scen", n, name] => match n.parse().ok().and_then(|n| entity_of(&st.made, Kind::Ped, n)) {
                    Some(e) => {
                        let h = joaat(name);
                        call(image + SCENARIO_IN_PLACE, &[e[0], e[1], u64::from(h), 0, 1, 0, f(-1.0), 0]);
                        tracing::info!("stretch: {step}: scenario {name} ({h:08x}) asked");
                    }
                    None => tracing::warn!("stretch: {step}: no such ped"),
                },
                ["stand", n] => {
                    if let Some(e) = n.parse().ok().and_then(|n| entity_of(&st.made, Kind::Ped, n)) {
                        call(image + STAND_STILL, &[e[0], e[1], u64::from(u32::MAX)]);
                        tracing::info!("stretch: {step}: stand still asked");
                    }
                }
                ["look"] => {
                    st.next_look = 0;
                    // (Also with nothing made: where he is and which way he faces.)
                    let p = unplace(&call(image + GET_COORDS, &[me[0], me[1], 1]));
                    let h = f32::from_bits(call(image + GET_HEADING, &[me[0], me[1]])[0] as u32).to_degrees();
                    tracing::info!("stretch look: player ({:.2} {:.2} {:.2}) heading {h:.0}; scenario {}", p[0], p[1], p[2], call(image + USING_SCENARIO, &[me[0], me[1], 0])[0] & 0xff);
                }
                ["garages"] => {
                    let inventory = call(image + Addr(0x3e8_a2d0), &[me[0], me[1]])[0] as u32;
                    for w in crate::shopentry::WAYS.iter().filter(|w| !crate::shopentry::is_home(w) && crate::shopentry::owned(w.key)) {
                        tracing::info!("stretch garages: {} ({:08x}): spots and parked {:?}", w.name, w.key, crate::shopphone::garage_info(image, inventory, w.key, false));
                    }
                }
                ["cars", r] => {
                    let r: f32 = r.trim().parse().unwrap_or(15.0);
                    let at = unplace(&call(image + GET_COORDS, &[me[0], me[1], 1]));
                    let cars = super::vehicles_near(image, at, r);
                    tracing::info!("stretch cars: {} vehicles within {r} m of ({:.2} {:.2} {:.2})", cars.len(), at[0], at[1], at[2]);
                    for (model, p, e) in cars {
                        let mut h = [0u64; 2];
                        let handle: extern "win64" fn(usize, *mut u64, i32) = std::mem::transmute(image + super::ENTITY_HANDLE);
                        handle(e, h.as_mut_ptr(), 2);
                        let heading = if h != [0; 2] { f32::from_bits(call(image + GET_HEADING, &[h[0], h[1]])[0] as u32) } else { f32::NAN };
                        let d = dims(image, model);
                        // The box's four floor corners in the world (x right, y forward of the car).
                        let cover = d.map(|(lo, hi)| {
                            let (s, c) = heading.sin_cos();
                            let pts = [(lo[0], lo[1]), (lo[0], hi[1]), (hi[0], lo[1]), (hi[0], hi[1])].map(|(x, y)| (p[0] + x * c - y * s, p[1] + x * s + y * c));
                            let (xs, ys): (Vec<f32>, Vec<f32>) = pts.iter().copied().unzip();
                            (xs.iter().copied().fold(f32::MAX, f32::min), xs.iter().copied().fold(f32::MIN, f32::max), ys.iter().copied().fold(f32::MAX, f32::min), ys.iter().copied().fold(f32::MIN, f32::max))
                        });
                        tracing::info!("stretch cars: model {model:#018x} at ({:.2} {:.2} {:.2}) heading {:.1} deg, box {d:?}, covers x {:?} y {:?}", p[0], p[1], p[2], heading.to_degrees(), cover.map(|c| (c.0, c.1)), cover.map(|c| (c.2, c.3)));
                    }
                }
                ["dims", list] => {
                    for name in list.split(',') {
                        let label = name.trim().to_ascii_lowercase();
                        let key = if label.starts_with("0x") {
                            let Some(key) = super::hexnum(&label) else { continue };
                            key
                        } else {
                            mm3(&label)
                        };
                        let have = call(image + super::IS_MODEL_IN_CDIMAGE, &[key])[0] & 0xff;
                        let object = call(image + super::IS_MODEL_AN_OBJECT, &[key])[0] & 0xff;
                        let d = super::measured_box(image, key, 500.0);
                        let size = d.map(|(lo, hi)| [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]]);
                        tracing::info!("stretch dims: {} in image {have}: box {d:?} size {size:?} object {object}", name.trim());
                    }
                }
                // The player put on top of a made object, on the first surface
                // a ray from above meets at its middle (none: the box's top).
                ["puton", model] => {
                    let key = mm3(&model.to_ascii_lowercase());
                    let Some(p) = s.props.iter().find(|p| p.model == key && p.entity != [0; 2]) else {
                        tracing::warn!("stretch: {step}: no such object made");
                        continue;
                    };
                    let at = unplace(&call(image + GET_COORDS, &[p.entity[0], p.entity[1], 1]));
                    // (No box known: from 200 m up. Run 540: the cruise ship's box read none and a
                    // ray from 35 m started inside its hull.)
                    let (lo, hi) = dims(image, key).unwrap_or(([0.0; 3], [0.0, 0.0, 195.0]));
                    let top = at[2] + hi[2] + 5.0;
                    let hit = super::ray(image, [at[0], at[1], top], [at[0], at[1], at[2] + lo[2] - 5.0], 0xffff_ffff);
                    let z = hit.map_or(at[2] + hi[2] + 1.0, |h| h.1[2] + 1.2);
                    tracing::info!("stretch: {step}: object at ({:.2} {:.2} {:.2}), box z {:.2}..{:.2}; a ray down from {top:.2} met {:?}; the player put at z {z:.2}", at[0], at[1], at[2], lo[2], hi[2], hit.map(|h| h.1));
                    let q = place([at[0], at[1], z]);
                    call(image + REQUEST_COLLISION, &[q[0], q[1]]);
                    call(image + SET_COORDS, &[me[0], me[1], q[0], q[1], 0, 0, 0, 0, 0]);
                }
                // A map of vehicle n's walkable surfaces: rays straight down on
                // a grid in its own frame (forward, right; `step` m apart,
                // over its model box); each the hit's height above its origin.
                ["deck", n, rest @ ..] => {
                    let Some((v, model)) = n.parse().ok().and_then(|n: usize| st.made.iter().filter(|m| m.kind == Kind::Vehicle && m.entity != [0; 2]).nth(n)).map(|m| (m.entity, m.model)) else {
                        tracing::warn!("stretch: {step}: no such vehicle");
                        continue;
                    };
                    let step_m: f32 = rest.first().and_then(|s| s.parse().ok()).unwrap_or(1.0f32).max(0.25);
                    // `deck:n:step:flags`: the shape test's flags (default all;
                    // 2 = vehicles only).
                    let flags: u64 = rest.get(1).and_then(|s| s.parse().ok()).unwrap_or(0xffff_ffff);
                    let o = unplace(&call(image + GET_COORDS, &[v[0], v[1], 1]));
                    let h = f32::from_bits(call(image + GET_HEADING, &[v[0], v[1]])[0] as u32);
                    let (fw, rt) = ([-h.sin(), h.cos()], [h.cos(), h.sin()]);
                    let (lo, hi) = dims(image, model).unwrap_or(([-4.0, -14.0, -2.0], [4.0, 14.0, 10.0]));
                    tracing::info!("stretch deck {n}: origin ({:.2} {:.2} {:.2}) heading {:.1} deg; box {lo:?} {hi:?}; rows forward {:.1}..{:.1}, columns right {:.1}..{:.1}, {step_m} m apart; heights above the origin ('.' nothing met)", o[0], o[1], o[2], h.to_degrees(), lo[1], hi[1], lo[0], hi[0]);
                    let mut f = (hi[1] / step_m).floor() * step_m;
                    while f >= lo[1] {
                        let mut cells = Vec::new();
                        let mut r = (lo[0] / step_m).ceil() * step_m;
                        while r <= hi[0] {
                            let (x, y) = (o[0] + fw[0] * f + rt[0] * r, o[1] + fw[1] * f + rt[1] * r);
                            // The first surface met and the next one under it (the
                            // floor under a roof).
                            let hit = super::ray(image, [x, y, o[2] + hi[2] + 1.0], [x, y, o[2] + lo[2]], flags);
                            let under = hit.and_then(|(_, e)| super::ray(image, [x, y, e[2] - 0.15], [x, y, o[2] + lo[2]], flags));
                            cells.push(match (hit, under) {
                                (None, _) => "        .".to_owned(),
                                (Some((_, e)), None) => format!("{:9.1}", e[2] - o[2]),
                                (Some((_, e)), Some((_, u))) => format!("{:>9}", format!("{:.1}/{:.1}", e[2] - o[2], u[2] - o[2])),
                            });
                            r += step_m;
                        }
                        tracing::info!("stretch deck {n}: forward {f:+5.1}: {}", cells.join(" "));
                        f -= step_m;
                    }
                }
                // A berth for a big boat at x,y: the water's height, the depth
                // under it, how far the first solid thing is in 16 directions
                // (0 north, counter-clockwise, 22.5 degrees apart) at 1 m and
                // 3 m over the water, and the vehicles within 60 m.
                ["berth", at] => {
                    let p = nums(at);
                    if p.len() < 2 {
                        continue;
                    }
                    let mut wh = [0u64; 2];
                    let q = place([p[0], p[1], 10.0]);
                    let water = call(image + WATER_HEIGHT, &[q[0], q[1], wh.as_mut_ptr() as u64])[0] & 0xff != 0;
                    let w = if water { f32::from_bits(wh[0] as u32) } else { 0.0 };
                    let floor = super::ray(image, [p[0], p[1], w - 0.1], [p[0], p[1], w - 80.0], 1).map(|(_, e)| e[2]);
                    let around = |up: f32| -> String {
                        (0..16)
                            .map(|k| {
                                let a = (k as f32 * 22.5).to_radians();
                                let d = [-a.sin(), a.cos()];
                                super::ray(image, [p[0], p[1], w + up], [p[0] + d[0] * 40.0, p[1] + d[1] * 40.0, w + up], 0xffff_ffff).map_or_else(|| "  -".to_owned(), |(l, _)| format!("{l:4.1}"))
                            })
                            .collect::<Vec<_>>()
                            .join(" ")
                    };
                    let boats: Vec<String> = super::vehicles_near(image, [p[0], p[1], w], 60.0).iter().map(|(m, at, _)| format!("{m:#x} ({:.1} {:.1} {:.1})", at[0], at[1], at[2])).collect();
                    tracing::info!("stretch berth ({:.2} {:.2}): water {water} at {w:.2}; the floor under it {floor:?} (depth {:?}); vehicles within 60 m: {}", p[0], p[1], floor.map(|z| w - z), if boats.is_empty() { "none".to_owned() } else { boats.join(", ") });
                    tracing::info!("stretch berth ({:.2} {:.2}): first hit, m, at 1 m over the water: {}", p[0], p[1], around(1.0));
                    tracing::info!("stretch berth ({:.2} {:.2}): first hit, m, at 3 m over the water: {}", p[0], p[1], around(3.0));
                }
                // Ped n attached to vehicle n at forward,right,up (m, its frame),
                // turned by h degrees from its bow (ATTACH_ENTITY_TO_ENTITY as
                // a ped: the fourth flag).
                ["pattach", pn, vn, off] => {
                    let ped = pn.parse().ok().and_then(|n| entity_of(&st.made, Kind::Ped, n));
                    let veh = vn.parse().ok().and_then(|n| entity_of(&st.made, Kind::Vehicle, n));
                    let o = nums(off);
                    match (ped, veh, o.len() >= 3) {
                        (Some(c), Some(v), true) => {
                            let oq = place([o[1], o[0], o[2]]);
                            let rq = place([0.0, 0.0, o.get(3).copied().unwrap_or(0.0)]);
                            call(image + ATTACH, &[c[0], c[1], v[0], v[1], 0, oq[0], oq[1], rq[0], rq[1], 0, 0, 0, 1, 2]);
                            let on = call(image + IS_ATTACHED, &[c[0], c[1]])[0] & 0xff;
                            tracing::info!("stretch: {step}: attached {on}");
                        }
                        _ => tracing::warn!("stretch: {step}: ped {ped:x?} or vehicle {veh:x?} not there"),
                    }
                }
                // Ped n put at forward,right,up of vehicle n on every tick from
                // now (no attachment), facing the bow turned by h degrees.
                ["follow", pn, vn, off] => {
                    let o = nums(off);
                    if let (Ok(p), Ok(v), true) = (pn.parse::<usize>(), vn.parse::<usize>(), o.len() >= 3) {
                        st.follow.push((p, v, [o[0], o[1], o[2]], o.get(3).copied().unwrap_or(0.0)));
                        tracing::info!("stretch: {step}: the ped follows the vehicle");
                    }
                }
                // `rig:<veh n>:<obj model>:<turn deg>:<z>`: the cruise ship rig on.
                ["rig", vn, model, turn, z] => {
                    let key = mm3(&model.to_ascii_lowercase());
                    let ship = s.props.iter().find(|p| p.model == key && p.entity != [0; 2]).map(|p| p.entity);
                    let boat = vn.parse().ok().and_then(|n| entity_of(&st.made, Kind::Vehicle, n));
                    match (boat, ship) {
                        (Some(b), Some(sh)) => {
                            call(image + FREEZE, &[sh[0], sh[1], 1]);
                            *RIG.lock().unwrap_or_else(|e| e.into_inner()) = Some(Rig { boat: b, ship: sh, offset: [0.0; 2], turn: turn.parse().unwrap_or(90.0), z: z.parse().unwrap_or(0.0), next: 0, next_log: 0, moves: 0, plate: None, walk: None, captain: None, helm_clear: false, stair_rim: None, hull_hidden: false, fore_shaft_hidden: false, motion: motion::Motion::default(), native: native_deck::Helm::default(), surface: routes::Surface::default(), cabin_light: None, rooms: Vec::new(), details: Vec::new(), crew: Vec::new(), cash: Vec::new(), fixed_pose: MountPose::default(), fixed_walk: None, push: 0.0, last: None, carried: 0, log_every: 1000 });
                            tracing::info!("stretch: {step}: rig on");
                        }
                        _ => tracing::warn!("stretch: {step}: boat {boat:x?} or ship {ship:x?} not there"),
                    }
                }
                // `rigplate:<obj model>:<z>`: a made object (an invisible deck
                // plate) put with the rig's ship at that z; the player, standing
                // on it, is moved by the boat's travel; he is shown again.
                ["rigplate", model, z] => {
                    let key = mm3(&model.to_ascii_lowercase());
                    let plate = s.props.iter().find(|p| p.model == key && p.entity != [0; 2]).map(|p| p.entity);
                    let mut rig = RIG.lock().unwrap_or_else(|e| e.into_inner());
                    match (rig.as_mut(), plate) {
                        (Some(r), Some(pl)) => {
                            call(image + FREEZE, &[pl[0], pl[1], 1]);
                            r.plate = Some((pl, z.parse().unwrap_or(28.0), me));
                            call(image + SET_VISIBLE, &[me[0], me[1], 1]);
                            tracing::info!("stretch: {step}: the plate goes with the ship");
                        }
                        _ => tracing::warn!("stretch: {step}: no rig or no such object"),
                    }
                }
                // `push:<m/s>`: the rig's boat kept at that speed (nobody drives it).
                ["push", v] => {
                    if let Some(r) = RIG.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
                        r.push = v.parse().unwrap_or(0.0);
                        tracing::info!("stretch: {step}: the boat pushed at {} m/s", r.push);
                    }
                }
                ["rigoff"] => {
                    *RIG.lock().unwrap_or_else(|e| e.into_inner()) = None;
                    tracing::info!("stretch: rig off");
                }
                // `hide:<veh n>`: the vehicle drawn no more (it still drives).
                ["hide", vn] => {
                    if let Some(v) = vn.parse().ok().and_then(|n| entity_of(&st.made, Kind::Vehicle, n)) {
                        call(image + SET_VISIBLE, &[v[0], v[1], 0]);
                        call(image + SET_VISIBLE, &[me[0], me[1], 0]);
                        tracing::info!("stretch: {step}: the vehicle and the player hidden");
                    }
                }
                // `chase:<veh n>:<right>,<fwd>,<up>:<look fwd>,<look up>[:world]`: the
                // script camera attached to the vehicle at that offset (in its frame,
                // or the world's), looking at a point of it.
                ["chase", vn, off, look, rest @ ..] => {
                    let o = nums(off);
                    let l = nums(look);
                    let Some(v) = vn.parse().ok().and_then(|n| entity_of(&st.made, Kind::Vehicle, n)) else { continue };
                    if o.len() < 3 || l.len() < 2 {
                        continue;
                    }
                    let at = unplace(&call(image + GET_COORDS, &[v[0], v[1], 1]));
                    let ok = super::cam_point(image, s, [at[0] + o[0], at[1] + o[1], at[2] + o[2]], at, 55.0);
                    if ok {
                        let rel = u64::from(!rest.contains(&"world"));
                        let oq = place([o[0], o[1], o[2]]);
                        call(image + ATTACH_CAM, &[s.cam as u32 as u64, v[0], v[1], oq[0], oq[1], rel]);
                        let lq = place([0.0, l[0], l[1]]);
                        call(image + POINT_CAM_AT_ENTITY, &[s.cam as u32 as u64, v[0], v[1], lq[0], lq[1], 1]);
                    }
                    tracing::info!("stretch: {step}: camera {ok}, attached (relative {})", !rest.contains(&"world"));
                }
                // The player's item interaction (a gym piece's exercise): is one
                // running, its state, the entity it uses.
                ["itask"] => {
                    let running = call(image + ITEM_RUNNING, &[me[0], me[1], 0])[0] & 0xff;
                    let state = call(image + ITEM_STATE, &[me[0], me[1]])[0] as i32;
                    let e = call(image + ITEM_ENTITY, &[me[0], me[1], 0]);
                    let what = if e[0] != 0 { format!("model {:#x}", call(image + super::GET_ENTITY_MODEL, &[e[0], e[1]])[0]) } else { "none".to_owned() };
                    let p = unplace(&call(image + GET_COORDS, &[me[0], me[1], 1]));
                    tracing::info!("stretch itask: item interaction running {running}, state {state}, entity {what}; player ({:.2} {:.2} {:.2})", p[0], p[1], p[2]);
                }
                // CLEAR_PED_TASKS (ped 2, bool, any) on the player; `cleartask:now`
                // CLEAR_PED_TASKS_IMMEDIATELY (ped 2, bool, bool).
                ["cleartask", rest @ ..] => {
                    if rest.contains(&"now") {
                        call(image + CLEAR_NOW, &[me[0], me[1], 0, 0]);
                    } else {
                        call(image + CLEAR_TASKS, &[me[0], me[1], 0, 0]);
                    }
                    tracing::info!("stretch: {step}: the player's tasks cleared");
                }
                // `invis:<obj model>`: a made object drawn no more (its collision
                // stays: a deck plate nobody sees).
                ["invis", model] => {
                    let key = mm3(&model.to_ascii_lowercase());
                    if let Some(p) = s.props.iter().find(|p| p.model == key && p.entity != [0; 2]) {
                        call(image + SET_VISIBLE, &[p.entity[0], p.entity[1], 0]);
                        tracing::info!("stretch: {step}: hidden");
                    }
                }
                // `behind:<veh n>:<back>,<up>:<look ahead>,<look up>`: the script
                // camera kept behind the vehicle by its heading (attached with a
                // world offset worked out again on every tick, so its pitch never
                // swings the camera: run 659's relative attach dipped under water).
                ["behind", vn, off, look] => {
                    let o = nums(off);
                    let l = nums(look);
                    let Some(v) = vn.parse().ok().and_then(|n| entity_of(&st.made, Kind::Vehicle, n)) else { continue };
                    if o.len() < 2 || l.len() < 2 {
                        continue;
                    }
                    let at = unplace(&call(image + GET_COORDS, &[v[0], v[1], 1]));
                    if super::cam_point(image, s, [at[0], at[1] - o[0], at[2] + o[1]], at, 55.0) {
                        *FOLLOW.lock().unwrap_or_else(|e| e.into_inner()) = Some((v, o[0], o[1], l[0], l[1]));
                    }
                    tracing::info!("stretch: {step}: camera behind the vehicle on");
                }
                ["chaseoff"] => {
                    *FOLLOW.lock().unwrap_or_else(|e| e.into_inner()) = None;
                    super::cam_off(image, s);
                    tracing::info!("stretch: chase camera off");
                }
                _ => tracing::warn!("stretch: step {step:?} not understood"),
            }
        }
        if let Some(slide) = &mut st.slide {
            if !slide.advance(image, s, now) {
                st.slide = None;
            }
        }
        if let Some((v, back, up, ahead, lup)) = *FOLLOW.lock().unwrap_or_else(|e| e.into_inner()) {
            if s.cam != 0 && call(image + DOES_EXIST, &[v[0], v[1]])[0] & 0xff != 0 {
                let h = f32::from_bits(call(image + GET_HEADING, &[v[0], v[1]])[0] as u32);
                let fw = [-h.sin(), h.cos()];
                let oq = place([-fw[0] * back, -fw[1] * back, up]);
                call(image + ATTACH_CAM, &[s.cam as u32 as u64, v[0], v[1], oq[0], oq[1], 0]);
                let lq = place([fw[0] * ahead, fw[1] * ahead, lup]);
                call(image + POINT_CAM_AT_ENTITY, &[s.cam as u32 as u64, v[0], v[1], lq[0], lq[1], 0]);
            }
        }
        for &(pn, vn, off, turn) in &st.follow {
            let (Some(p), Some(v)) = (entity_of_made(&st.made, Kind::Ped, pn), entity_of_made(&st.made, Kind::Vehicle, vn)) else { continue };
            let o = unplace(&call(image + GET_COORDS, &[v[0], v[1], 1]));
            let h = f32::from_bits(call(image + GET_HEADING, &[v[0], v[1]])[0] as u32);
            let (fw, rt) = ([-h.sin(), h.cos()], [h.cos(), h.sin()]);
            let at = [o[0] + fw[0] * off[0] + rt[0] * off[1], o[1] + fw[1] * off[0] + rt[1] * off[1], o[2] + off[2]];
            let q = place(at);
            call(image + SET_COORDS_NO_OFFSET, &[p[0], p[1], q[0], q[1], 0, 0, 0, 0]);
            call(image + SET_HEADING, &[p[0], p[1], u64::from((h.to_degrees() + turn).rem_euclid(360.0).to_bits())]);
        }
        // Once a second while anything made here exists: where everything is.
        if (!st.made.is_empty() || s.props.iter().any(|p| p.room.is_none() && p.extra.is_none())) && now >= st.next_look {
            st.next_look = now + 1000;
            let pos = unplace(&call(image + GET_COORDS, &[me[0], me[1], 1]));
            let mut wh = [0u64; 2];
            let pq = place(pos);
            let water = call(image + WATER_HEIGHT, &[pq[0], pq[1], wh.as_mut_ptr() as u64])[0] & 0xff != 0;
            let mut parts = vec![format!("player ({:.2} {:.2} {:.2}) in water {} (water height {} {:.2})", pos[0], pos[1], pos[2], call(image + IN_WATER, &[me[0], me[1]])[0] & 0xff, water, f32::from_bits(wh[0] as u32))];
            for (i, m) in st.made.iter_mut().enumerate().filter(|(_, m)| m.entity != [0; 2]) {
                let e = m.entity;
                if call(image + DOES_EXIST, &[e[0], e[1]])[0] & 0xff == 0 {
                    parts.push(format!("{i} {} gone", m.name));
                    continue;
                }
                let at = unplace(&call(image + GET_COORDS, &[e[0], e[1], 1]));
                let v = f32::from_bits(call(image + SPEED, &[e[0], e[1]])[0] as u32);
                let moved = super::dist(at, m.last);
                m.last = at;
                let extra = if m.kind == Kind::Ped {
                    format!(" scenario {} attached {}", call(image + USING_SCENARIO, &[e[0], e[1], 0])[0] & 0xff, call(image + IS_ATTACHED, &[e[0], e[1]])[0] & 0xff)
                } else {
                    format!(" heading {:.1}", f32::from_bits(call(image + GET_HEADING, &[e[0], e[1]])[0] as u32).to_degrees())
                };
                parts.push(format!("{i} {} ({:.2} {:.2} {:.2}) speed {v:.2} moved {moved:.2}{extra}", m.name, at[0], at[1], at[2]));
            }
            for p in s.props.iter().filter(|p| p.room.is_none() && p.extra.is_none() && p.entity != [0; 2]) {
                let at = unplace(&call(image + GET_COORDS, &[p.entity[0], p.entity[1], 1]));
                parts.push(format!("obj {:#x} ({:.2} {:.2} {:.2}) attached {}", p.model, at[0], at[1], at[2], call(image + IS_ATTACHED, &[p.entity[0], p.entity[1]])[0] & 0xff));
            }
            parts.push(format!("script entity table {:?}", script_pool(image)));
            tracing::info!("stretch look: {}", parts.join("; "));
        }
    }
}


// The IslandScout fixture only. Compare the same paths through surveyed
// mangroves before hiding, while hidden, and after undoing the hide.
const GROVE: [f32; 3] = [-7634.0, -5625.0, 2.1];
const GROVE_RADIUS: f32 = 12.0;
const GROVE_MODELS: [&str; 4] = [
    "veg_tree_black_mangrove_med_01",
    "veg_tree_black_mangrove_med_02",
    "veg_tree_button_mangrove_med_01",
    "veg_bush_mangrove_sml_01",
];
// Surveyed object origins, not the canopy surface or the player's z.
const TRUNKS: [[f32; 3]; 10] = [
    [-7629.97, -5631.68, 1.77], [-7640.85, -5631.93, 2.22],
    [-7642.50, -5626.81, 2.43], [-7639.29, -5628.93, 2.23],
    [-7625.02, -5619.05, 1.83], [-7643.90, -5622.22, 2.47],
    [-7626.59, -5623.52, 1.88], [-7634.30, -5622.05, 2.15],
    [-7624.06, -5627.66, 1.79], [-7640.06, -5623.77, 2.34],
];

/// # Safety
/// On the same maker thread and with the same image and player as tick.
unsafe fn grove_trial(image: usize, me: [u64; 2], s: &mut Rooms, op: &str, arg: &str) {
    let whole = match super::switch("LARP_ISLAND_TRIAL").as_deref() {
        Some("1") => false,
        Some("2") => true,
        _ => return,
    };
    // SAFETY: only the fixed models within the surveyed plot. Restore
    // regardless of player position. No saved room or deed changes.
    unsafe {
        let at = unplace(&call(image + GET_COORDS, &[me[0], me[1], 1]));
        if op != "restore" && !(super::dist(at, GROVE) < GROVE_RADIUS) { return; }
        if whole && matches!(op, "hide" | "restore") {
            s.island.trial = op == "hide";
            tracing::info!("island trial: {op} requested");
            return;
        }
        if matches!(op, "hide" | "restore") {
            let p = place(GROVE);
            let r = u64::from(GROVE_RADIUS.to_bits());
            for name in GROVE_MODELS {
                let model = mm3(name);
                if op == "hide" {
                    call(image + super::CREATE_MODEL_HIDE, &[p[0], p[1], r, model, 1, 0]);
                } else {
                    call(image + super::REMOVE_MODEL_HIDE, &[p[0], p[1], r, model, 0]);
                }
            }
            tracing::info!("island trial: {op} requested");
            return;
        }
        if !matches!(op, "before" | "during" | "after") { return; }
        let Ok(i) = arg.parse::<usize>() else { return };
        let Some(&[x, y, z]) = TRUNKS.get(i) else { return };
        // Twelve independent paths per trunk. A pending result is neither
        // a confirmed hit nor a pass. Bit positions are stable across runs.
        let (mut blocked, mut unknown, mut bit) = (0u16, 0u16, 1u16);
        for h in [z + 0.55, z + 1.35] {
            for d in [-0.35, 0.0, 0.35] {
                for (a, b) in [
                    ([x - 1.15, y + d, h], [x + 1.15, y + d, h]),
                    ([x + d, y - 1.15, h], [x + d, y + 1.15, h]),
                ] {
                    match super::air::probe(image, a, b, me) {
                        Ok(()) => (),
                        Err(2) => blocked |= bit,
                        Err(_) => unknown |= bit,
                    }
                    bit <<= 1;
                }
            }
        }
        tracing::info!("island trial: {op} trunk={i} blocked={blocked} unknown={unknown}");
    }
}

#[test]
fn grove_trial_covers_only_the_surveyed_mangroves() {
    let keys = GROVE_MODELS.map(mm3);
    assert_eq!(keys, [0x3cb5247ecb0777e8, 0x334fd4253bb7d03a, 0x3c50ffee431d43ce, 0xe6a46e72c5636a3c]);
    assert!(TRUNKS.iter().all(|&p| super::dist(p, GROVE) < GROVE_RADIUS));
    assert!(super::dist(crate::shopisland::LANDING, GROVE) > GROVE_RADIUS);
}
#[cfg(test)]
mod tests {
    #[test]
    fn coast_stop_needs_neutral_input_a_quiet_task_and_level_feet() {
        let neutral = ([-0.005, -0.060], false, false);
        let idle = Some([false; 3]);
        assert!(super::coast_idle(neutral, idle, 3.006));
        for active in [([0.2, 0.], false, false), ([0., 0.], true, false),
            ([0., 0.], false, true), ([f32::NAN, 0.], false, false)] {
            assert!(!super::coast_idle(active, idle, 3.006));
        }
        for gait in [None, Some([true, false, false]), Some([false, true, false]), Some([false, false, true])] {
            assert!(!super::coast_idle(neutral, gait, 3.006));
        }
        for z in [3.03, 2.93, f32::NAN] {
            assert!(!super::coast_idle(neutral, idle, z));
        }
    }

    #[test]
    fn planted_stop_never_turns_the_player_toward_north() {
        for yaw in [0.88296, 1.49259, -0.9593, std::f32::consts::PI] {
            let start = [-0.018, 0.03, yaw];
            let mut rotation = start;
            for _ in 0..150 {
                rotation = super::unplace(&super::planted_rotation(rotation, None).unwrap());
            }
            assert_eq!(rotation, start);
        }
        assert_eq!(super::planted_rotation([0., 0., f32::NAN], None), None);
    }

    #[test]
    fn planted_idle_turn_preserves_tilt_and_crosses_north_once() {
        let start = [0.01, -0.03, 0.0002];
        for yaw in [std::f32::consts::TAU - 0.00055, 0.00055, 1.01277] {
            let pose = super::unplace(&super::planted_rotation(start, Some(yaw)).unwrap());
            assert_eq!(&pose[..2], &start[..2]);
            assert!((pose[2] - yaw).sin().abs() < 1e-6 && (pose[2] - yaw).cos() > 0.);
            if yaw > 6. { assert!((pose[2] + 0.00055).abs() < 1e-6); }
        }
        assert!(super::planted_rotation(start, Some(f32::NAN)).is_none());
    }

    #[test]
    fn crew_correction_ignores_posture_and_checks_the_rotated_post() {
        let old = [100., -50., std::f32::consts::FRAC_PI_2];
        let post = [8., 2., 37.76];
        let mut watch = super::PostWatch::default();
        let next = [92.12, -48., 37.76];
        let side = [92.17, -48.16, 37.76];
        assert!(!watch.interrupt(1, old, post, [92., -48., 37.76], next));
        assert!(!watch.interrupt(2, old, post, side, next));
        assert!(!watch.interrupt(3, old, post, [92.09, -48.1, 37.46], next));
        assert!(!watch.interrupt(4, old, post, side, next));
        assert!(!watch.interrupt(6, old, post, side, next));
        assert!(watch.interrupt(7, old, post, side, next));
        assert!(watch.interrupt(8, old, post, [92., -48., 37.15], next));
        assert!(watch.interrupt(9, old, post, [92.33, -48., 37.76], next));
    }

    #[test]
    fn stale_task_is_caught_before_it_walks_half_a_metre_behind_the_ship() {
        let mut watch = super::PostWatch::default();
        let old = [0.; 3];
        let post = [0., 0., 34.96];
        let next = [0.12, 0., 34.96];
        assert!(!watch.interrupt(1, old, post, [0., 0.117, 34.96], next));
        assert!(watch.interrupt(2, old, post, [0., 0.233, 34.96], next));
        assert!(!watch.interrupt(3, old, post, [0., 0.233, 34.96], next));
        assert!(!watch.interrupt(4, old, post, post, next));
        assert!(watch.interrupt(5, old, post, [0., 0.25, 34.96], next));
    }

    #[test]
    fn stale_world_point_behind_a_turning_bar_is_not_a_side_step() {
        let mut watch = super::PostWatch::default();
        let bar = [-6.5, 6., 37.76];
        let old = [100., 250., 0.];
        let next = [106.02, 243.38, 37.76];
        assert!(watch.interrupt(1, old, bar, [105.97, 243.70, 37.639], next));
        assert!(!watch.interrupt(2, old, bar, [105.80, 243.47, 37.639], next));
        assert!(!watch.interrupt(3, old, bar, [106., 243.50, 37.76], next));
        assert!(!watch.interrupt(4, old, bar, [106.03, 243.30, 37.639], next));
    }

    #[test]
    fn theatre_stairs_do_not_take_a_bar_guest_down_at_anchor() {
        let pose = [100., 250., 0.];
        let bar = [-6.5, 13., 37.76];
        assert!(!super::PostWatch::default().interrupt(1, pose, bar, [113.39, 243.5, 37.7], [113., 243.5, 37.76]));
        for next in [[113., 243.5, 37.76], [113., 243.6, 37.76]] {
            for dz in [-3.38, -2.528, 1.19] {
                assert!(super::PostWatch::default().interrupt(1, pose, bar, [113., 243.5, 37.76 + dz], next));
            }
        }
    }

    #[test]
    fn movement_has_two_holds_and_returns_to_origin() {
        let a = [1.0, 2.0, 3.0];
        for (ms, x) in [(0, 1.0), (10_000, 1.0), (15_000, 4.0), (20_000, 7.0), (29_999, 7.0), (35_000, 4.0), (45_000, 1.0)] {
            assert_eq!(super::slide_position(a, 6.0, ms), [x, 2.0, 3.0]);
        }
    }

    #[test]
    fn scenario_names_hash_as_the_scripts_list_them() {
        // script_hashes.tsv: 6953FE3C ss_21_smoke_shop_clerk_1, 4CD31C35 wander.
        assert_eq!(super::joaat("ss_21_smoke_shop_clerk_1"), 0x6953_fe3c);
        assert_eq!(super::joaat("wander"), 0x4cd3_1c35);
    }
}
