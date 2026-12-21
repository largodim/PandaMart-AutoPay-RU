//! The two transport services share a booking. It belongs to the player
//! and save who requested it. The maker thread owns all spawned entities.
use super::{
    DOES_ENTITY_EXIST, GET_ENTITY_COORDS, GET_ENTITY_MODEL, GET_INTERIOR_FROM_ENTITY, SET_ENTITY_AS_MISSION_ENTITY, THREAD_ID, air, call, lottest, mm3, place, unplace,
};
use crate::modaddr::Addr;
use crate::shopprompt::{self, Source};
use larp_hle::settings::shop as menu;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

type Pos = [f32; 3];
type Entity = [u64; 2];
const CAR: u32 = 0x5254_0001;
const AIR: u32 = 0x5254_0002;
const MODEL: &str = "schafter3";
const DRIVER: &str = "s_m_x_aa_barstaffformal_00";
const ARMORED: &str = "stockade";
const SECURITY: &str = "s_m_x_aa_privatesecurityhigh_00";
const MARKED: Addr = Addr(0x44c_0de0);
const MARKER: Addr = Addr(0x44b_e440);
const ROAD: Addr = Addr(0x445_dbe0);
const DRIVE: Addr = Addr(0x44c_9120);
const REQUEST: Addr = Addr(0x446_1060);
const READY: Addr = Addr(0x446_95e0);
const RELEASE: Addr = Addr(0x446_0770);
const ENGINE: Addr = Addr(0x4a9_3160);
const GROUND: Addr = Addr(0x4a9_4020);
const SEAT: Addr = Addr(0x4bf_8ea0);
const IN_CAR: Addr = Addr(0x4bf_5fa0);
const IN_ANY: Addr = Addr(0x4bf_5e90);
const OCCUPANT: Addr = Addr(0x4a8_5110);
const FREE: Addr = Addr(0x4a8_a720);
const LEAVE: Addr = Addr(0x44c_7440);
const BLOCK: Addr = Addr(0x4bd_5cb0);
const RELEASE_PED: Addr = Addr(0x3c1_2f70);
const RELEASE_CAR: Addr = Addr(0x3c1_3060);
const DEAD: Addr = Addr(0x4bd_0030);
const SPEED: Addr = Addr(0x3c0_a900);
const CLEAR: Addr = Addr(0x44b_d630);
const RESUME: Addr = Addr(0x4a9_58c0);
const AT_LIGHTS: Addr = Addr(0x4a8_a900);
const HANDBRAKE: Addr = Addr(0x4a9_3540);
const HALT: Addr = Addr(0x4a7_f340);
const FRONT: u64 = u32::MAX as u64;
const NONE: Entity = [0; 2];

#[derive(Clone, Copy, Debug)]
pub(super) enum Command {
    Start(Pos),
    Rescue(Pos),
    Cancel,
}
static CAR_ACTIVE: AtomicBool = AtomicBool::new(false);
static REQUESTED: Mutex<Option<(u32, u64, bool)>> = Mutex::new(None);
static TRIP: Mutex<Option<Trip>> = Mutex::new(None);

// The map thread reads a copy. It never needs a vehicle lock or a game call.
#[derive(Clone, Copy)]
pub(super) struct Pickup {
    pub(super) generation: u64,
    pub(super) pos: Pos,
    pub(super) rescue: bool,
    pub(super) landing: Option<Pos>,
}
impl Pickup {
    fn current(self, generation: u64) -> bool {
        self.generation == generation && valid(self.pos)
    }
    pub(super) fn snapshot(source: &Mutex<Option<Self>>) -> Option<Self> {
        if !crate::modsave::ready() { return None; }
        let pin = *source.lock().unwrap_or_else(|e| e.into_inner());
        pin.filter(|p| p.current(crate::modsave::generation()))
    }
}
static ROAD_PIN: Mutex<Option<Pickup>> = Mutex::new(None);

pub(crate) fn pickup_marker() -> Option<(Pos, bool)> {
    Pickup::snapshot(&ROAD_PIN).map(|p| (p.pos, p.rescue))
}
pub(crate) fn air_pickup_marker() -> Option<(Pos, bool)> {
    air::pickup_marker()
}
pub(crate) fn landing_marker() -> Option<Pos> {
    air::landing_marker()
}

pub(super) fn is_mod_actor(ped: Entity) -> bool {
    super::staff::protected_by(&TRIP, |trip| trip.as_ref().is_some_and(|t| t.driver == ped))
}

pub(crate) fn is_ours(key: u32) -> bool {
    matches!(key, CAR | AIR)
}
pub(crate) fn rows() -> Vec<menu::Entry> {
    vec![
        menu::Entry {
            key: CAR,
            name: "Chauffeur".into(),
        },
        menu::Entry {
            key: AIR,
            name: "Helicopter pickup".into(),
        },
    ]
}

pub(crate) fn detail(key: u32) -> Option<(&'static str, &'static str)> {
    match key {
        CAR => Some((
            "The driver leaves the conversation to you. Set a waypoint, then call from the roadside. Hold Y by the car to get in.",
            MODEL,
        )),
        AIR => Some((
            "A shorter trip, weather permitting. Set a waypoint at least 100 m away. Call from open ground. Hold Y within 15 m after landing.",
            "swift",
        )),
        _ => None,
    }
}

fn current() -> Option<u32> {
    if air::active() {
        Some(AIR)
    } else if CAR_ACTIVE.load(Ordering::Acquire) {
        Some(CAR)
    } else {
        None
    }
}

pub(super) fn busy() -> bool {
    current().is_some()
}

pub(crate) fn live() -> Vec<(u32, menu::Live)> {
    let busy = current();
    [CAR, AIR]
        .map(|key| {
            let cancel = busy == Some(key);
            let button = if cancel {
                "Cancel ride"
            } else if busy.is_some() {
                "Ride in progress"
            } else if key == AIR {
                "Call helicopter"
            } else {
                "Call chauffeur"
            };
            (
                key,
                menu::Live {
                    button: Some(button.into()),
                    price: Some("No charge".into()),
                    disabled: !crate::modsave::ready() || (busy.is_some() && !cancel),
                    ..Default::default()
                },
            )
        })
        .into()
}

pub(crate) fn ask(key: u32) {
    if !is_ours(key) || !crate::modsave::ready() {
        menu::status("Wait until your game has loaded.");
        return;
    }
    let busy = current();
    if busy.is_some_and(|k| k != key) {
        menu::status("Finish your current ride first.");
        return;
    }
    let mut request = REQUESTED.lock().unwrap_or_else(|e| e.into_inner());
    if request.is_none() {
        *request = Some((key, crate::modsave::generation(), busy.is_some()));
    }
}

fn dist(a: Pos, b: Pos) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
fn valid(p: Pos) -> bool {
    p.iter().all(|v| v.is_finite() && v.abs() < 100_000.0)
}
fn f(x: f32) -> u64 {
    u64::from(x.to_bits())
}

/// Called only on the room maker's script thread, with the current native module.
pub(super) unsafe fn tick(image: usize, native: usize, me: Entity, now: u64) {
    let rescue = if busy() { None } else { super::rescue::order() };
    let request = REQUESTED.try_lock().ok().and_then(|mut q| q.take());
    if rescue.is_none() && request.is_none() && !busy() {
        return;
    }
    // SAFETY: the caller supplies the live game and script for this tick.
    unsafe {
        let mut car = None;
        let mut flight = None;
        if let Some((fly, to)) = rescue {
            tracing::info!("PandaMed: dispatch air {fly} home {to:.2?}");
            if fly {
                flight = Some(Command::Rescue(to));
            } else {
                car = Some(Command::Rescue(to));
            }
        } else if let Some((key, generation, cancel)) = request.filter(|r| r.1 == crate::modsave::generation()) {
            let command = if cancel && current() == Some(key) {
                Some(Command::Cancel)
            } else if cancel || current().is_some() || generation != crate::modsave::generation() {
                None
            } else if call(image + MARKED, &[])[0] & 255 == 0 {
                menu::status("Set a waypoint on the map first.");
                None
            } else {
                let to = unplace(&call(image + MARKER, &[]));
                if valid(to) {
                    Some(Command::Start(to))
                } else {
                    menu::status("Set a new waypoint on the map.");
                    None
                }
            };
            tracing::info!("transport: {key:08x} {command:?}");
            if key == AIR {
                flight = command;
            } else {
                car = command;
            }
        }
        air::tick(image, native, me, now, flight);
        if CAR_ACTIVE.load(Ordering::Acquire) || car.is_some() {
            road_tick(image, native, me, now, car);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Loading,
    Vehicle,
    Driver,
    Seating,
    Approach,
    Waiting,
    Boarding,
    Driving,
    Stopping,
    Exit,
}
struct Trip {
    client: Entity,
    car: Entity,
    driver: Entity,
    owner: u32,
    generation: u64,
    phase: Phase,
    since: u64,
    last: u64,
    pickup: Pos,
    location: Option<Pos>,
    goal: Pos,
    home_door: Option<Pos>,
    road_goal: bool,
    rescue: bool,
    spawn_curb: Option<Pos>,
    missed_lane: Option<Pos>,
    offset_pickup: Option<Pos>,
    site_since: Option<u64>,
    check_access_at: u64,
    models: bool,
    task: Option<(usize, [u64; 4])>,
    cancelled: bool,
    last_move: u64,
    progress: Pos,
    retries: u8,
    approach: ApproachWatch,
    recovery: Recovery,
}

#[path = "shopconvoy.rs"]
mod convoy;

// A blocked medical ride stays in Driving. Never replace the booked
// curb with a temporary route, or let a diversion trigger passenger exit.
#[derive(Default)]
struct Recovery {
    momentum: convoy::Momentum,
    road: convoy::RoadWatch,
    via: Option<(Pos, u64)>,
    attempt: usize,
    failed: Option<Pos>,
    // Local origin, best distance to the active leg, last real progress.
    progress: Option<(Pos, f32, u64)>,
    missing_seat: Option<u64>,
}

impl Recovery {
    fn target(&self, home: Pos) -> Pos {
        self.via.map_or(home, |(via, _)| via)
    }

    // A shove and reverse can cross the ordinary 3 m movement threshold
    // repeatedly without escaping a box. Track best progress inside it.
    // A truck that leaves the box can legitimately be driving away from
    // home to reach the next street, especially on a divided highway.
    fn stalled(&mut self, pos: Pos, home: Pos, now: u64, still: u64) -> u64 {
        let left = dist(pos, self.target(home));
        let (origin, best, since) = self.progress.get_or_insert((pos, left, now));
        // Backing up to 11 m to escape a wall must not wipe out the
        // detour history or restart the timer every time we rock back.
        if self.momentum.pin.is_some_and(|p| dist(p, pos) > 17.) {
            self.momentum.pin = None;
        }
        if self.momentum.pin.is_none() && dist(*origin, pos) >= 8. {
            *origin = pos;
            *best = left;
            *since = now;
            self.failed = None;
            if self.via.is_none() { self.attempt = 0; }
        } else if left <= *best - 3. {
            *best = left;
            *since = now;
        }
        still.max(now.saturating_sub(*since))
    }

    // Only for a previously confirmed medical ride. While the seat reads
    // empty, suspend assistance and recheck. Never put a player back in.
    fn wait_for_seat(&mut self, now: u64, missing: bool) -> bool {
        if !missing {
            self.missing_seat = None;
            return false;
        }
        now.saturating_sub(*self.missing_seat.get_or_insert(now)) < 400
    }

    fn pause(&mut self, delta: u64) {
        if let Some((_, at)) = &mut self.via { *at += delta; }
        if let Some((_, _, at)) = &mut self.progress { *at += delta; }
        if let Some(at) = &mut self.missing_seat { *at += delta; }
        self.road.pause(delta);
    }

    fn redirect(&mut self, pos: Pos, goal: Pos, now: u64, still: u64,
        heading: impl FnOnce() -> f32, mut road: impl FnMut(Pos) -> Option<Pos>) -> Option<Pos>
    {
        if let Some((via, start)) = self.via {
            let reached = dist(pos, via) <= 8.;
            if reached || now.saturating_sub(start) >= 9_000 {
                self.failed = (!reached).then_some(via);
                self.via = None;
                self.progress = None;
                return Some(goal);
            }
        }
        // After a physical reverse the driver already tried the direct
        // line. Give it a different street before it repeats that turn.
        let backed = self.momentum.pin.is_some();
        if still < (if backed { 2_400 } else { 4_000 }) { return None; }
        let attempt = if backed { self.attempt.max(1) } else { self.attempt };
        self.attempt = (attempt + 1) % 4;
        self.progress = None;
        if let Some((via, _)) = self.via.take() { self.failed = Some(via); }
        if attempt == 0 { return Some(goal); }
        let (sin, cos) = heading().sin_cos();
        if !sin.is_finite() || !cos.is_finite() { return Some(goal); }
        let offsets = [(22., -8.), (-22., -8.), (0., -27.)];
        // All three directions can snap to the same failed curb.
        // Try the other side of the junction only after a failed diversion.
        let extra: &[(f32, f32)] = if self.failed.is_some() {
            &[(26., 16.), (-26., 16.), (0., 34.)]
        } else { &[] };
        let normal = (0..offsets.len()).map(|i| offsets[(attempt - 1 + i) % offsets.len()]);
        for (side, ahead) in normal.chain(extra.iter().copied()) {
            let q = [pos[0] + side * cos - ahead * sin, pos[1] + side * sin + ahead * cos, pos[2]];
            let Some(p) = road(q) else { continue };
            if valid(p) && (p[2] - pos[2]).abs() < 3.0
                && (14.0..=42.0).contains(&dist(pos, p)) && dist(q, p) < 14.
                && self.failed.is_none_or(|last| dist(last, p) > 8.)
            {
                self.via = Some((p, now));
                return Some(p);
            }
        }
        Some(goal)
    }
}

fn at_recovery_address(pos: Pos, door: Option<Pos>) -> bool {
    door.is_some_and(|p| valid(p) && valid(pos) && dist(pos, p) <= 62. && (pos[2] - p[2]).abs() < 4.)
}

impl Trip {
    fn models(&self) -> [&'static str; 2] {
        if self.rescue { [ARMORED, SECURITY] } else { [MODEL, DRIVER] }
    }

    fn change(&mut self, phase: Phase, now: u64) {
        self.phase = phase;
        if phase == Phase::Approach {
            self.approach = ApproachWatch::default();
            self.recovery = Recovery::default();
        } else if phase == Phase::Boarding {
            if self.rescue { super::rescue::seating(now); }
            self.recovery = Recovery::default();
        }
        self.since = now;
        self.last_move = now;
        self.retries = 0;
        tracing::info!("chauffeur: {phase:?}");
    }

    fn marker(&self) -> Option<Pickup> {
        (!self.cancelled && matches!(self.phase, Phase::Loading | Phase::Vehicle | Phase::Driver
            | Phase::Seating | Phase::Approach | Phase::Waiting)).then_some(Pickup {
                generation: self.generation, pos: self.location.unwrap_or(self.pickup),
                rescue: self.rescue, landing: None,
            })
    }
}

pub(super) unsafe fn node(image: usize, p: Pos) -> Option<(Pos, f32)> {
    let q = place(p);
    let mut out = [0u64; 4];
    let mut heading = [0.0f32; 4];
    // SAFETY: output buffers and vector packing match the road query in shopbribes.
    let ok = unsafe { call(image + ROAD, &[q[0], q[1], out.as_mut_ptr() as u64, heading.as_mut_ptr() as u64, 1])[0] & 255 != 0 };
    let v = unplace(&out);
    (ok && valid(v) && heading[0].is_finite()).then_some((v, heading[0].to_degrees()))
}

unsafe fn belongs(image: usize, h: Entity, model: &str) -> bool {
    // SAFETY: re-check each handle after asynchronous work and before cleanup.
    unsafe { h != NONE && call(image + DOES_ENTITY_EXIST, &h)[0] & 255 != 0 && call(image + GET_ENTITY_MODEL, &h)[0] == mm3(model) }
}

unsafe fn release_models(image: usize, t: &mut Trip) {
    if std::mem::take(&mut t.models) {
        for model in t.models() {
            unsafe {
                call(image + RELEASE, &[mm3(model)]);
            }
        }
    }
}

unsafe fn finish(image: usize, t: &mut Trip) {
    // Vehicles with passengers are always handed back to traffic intact.
    unsafe {
        release_models(image, t);
        let [model, driver] = t.models();
        if belongs(image, t.driver, driver) {
            if t.rescue { convoy::protect_driver(image, t.driver, false); }
            call(image + BLOCK, &[t.driver[0], t.driver[1], 0]);
            call(image + RELEASE_PED, &[t.driver.as_mut_ptr() as u64]);
        }
        if belongs(image, t.car, model) {
            if t.rescue { convoy::reinforce(image, t.car, false); }
            call(image + RELEASE_CAR, &[t.car.as_mut_ptr() as u64]);
        }
    }
}

fn driving_style(rescue: bool, retry: bool) -> u64 {
    let style = if retry { 0x0010_4083 } else { 786603 };
    // The ambulance can cross a red and push through a vehicle blockade.
    // Keep pedestrian stops and navigation, including on a lane-change retry.
    if rescue { style & !(0x80 | 0x01 | 0x04 | 0x08) } else { style }
}

unsafe fn drive(image: usize, t: &Trip, target: Pos, speed: f32) {
    let [d, e] = t.driver;
    let [v, w] = t.car;
    let q = place(target);
    // TASK_VEHICLE_DRIVE_TO_COORD uses two cells each for ped, car and target.
    // Cell 8 is retained for the legacy model parameter.
    unsafe {
        // HALT can outlive the pickup. Release the car before assigning the next leg.
        call(image + RESUME, &[v, w]);
        call(image + HANDBRAKE, &[v, w, 0]);
        call(image + ENGINE, &[v, w, 1, 1, 0]);
        // When the current lane stays blocked, retry with the game's
        // lane-changing style. Only the rescue has emergency priority.
        let style = driving_style(t.rescue, t.phase == Phase::Driving
            || (t.rescue && t.phase == Phase::Approach && t.approach.retried));
        call(image + DRIVE, &[d, e, v, w, q[0], q[1], f(speed), 0, mm3(t.models()[0]), style, f(4.0), f(3.0)]);
    }
}

unsafe fn stop(image: usize, t: &Trip) {
    unsafe {
        call(image + CLEAR, &[t.driver[0], t.driver[1], 1, 0]);
        call(image + HALT, &[t.car[0], t.car[1], f(5.0), 2500, 0, 0]);
    }
}

fn pickup_ok(person: Pos, road: Pos) -> bool {
    valid(person) && valid(road) && dist(person, road) < 25.0 && (person[2] - road[2]).abs() < 5.0
}

// A courtyard or rear car park can be beyond the regular chauffeur's
// range. Probe nearby roads too, keeping both the patient and unit at
// street level. Always prefer a local curb to a more distant arrival.
fn rescue_curb(from: Pos, nearest: Option<Pos>, mut find: impl FnMut(Pos) -> Option<Pos>) -> Option<Pos> {
    let suitable = |p: &Pos| valid(*p) && (from[2] - p[2]).abs() < 4.0 && dist(from, *p) <= 48.;
    if !valid(from) { return None; }
    let mut best = nearest.filter(suitable);
    if best.is_some_and(|p| dist(p, from) <= 10.) { return best; }
    for radius in [12., 28., 44.] {
        for n in 0..8 {
            let (sin, cos) = (n as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
            let query = [from[0] + cos * radius, from[1] + sin * radius, from[2]];
            if let Some(candidate) = find(query).filter(suitable)
                && best.is_none_or(|old| dist(from, candidate) < dist(from, old)) {
                best = Some(candidate);
            }
        }
        if best.is_some_and(|p| dist(p, from) <= radius) { break; }
    }
    best
}

// The closest road can be behind the apartments. Prefer an actual opening
// to the courtyard. If none can be verified, keep the ordinary meeting point
// so the player can still walk out. Boarding always checks the stopped truck.
fn patient_curb(from: Pos, nearest: Option<Pos>, avoid: Option<Pos>,
                mut find: impl FnMut(Pos) -> Option<Pos>, mut clear: impl FnMut(Pos, Pos) -> bool) -> Option<Pos> {
    let mut checked = Vec::new();
    let mut reachable = |p: Pos| {
        if !valid(p) || dist(p, from) > 48. || (p[2] - from[2]).abs() >= 3.
            || avoid.is_some_and(|last| dist(last, p) < 12.) {
            return false;
        }
        if dist(p, from) <= 12. { return true; }
        if let Some((_, ok)) = checked.iter().find(|(q, _)| dist(*q, p) < 0.5) {
            return *ok;
        }
        let ok = open_access(from, p, &mut clear);
        checked.push((p, ok));
        ok
    };
    let fallback = if avoid.is_none() { rescue_curb(from, nearest, &mut find) } else { None };
    if let Some(point) = fallback && reachable(point) { return fallback; }
    let direct = nearest.filter(|p| reachable(*p));
    rescue_curb(from, direct, |q| find(q).filter(|p| reachable(*p))).or(fallback)
}

/// A stretcher may need to go around a post, dumpster or the end of a
/// fence. Check both legs of each detour, never cross a closed wall.
fn open_access(player: Pos, van: Pos, mut clear: impl FnMut(Pos, Pos) -> bool) -> bool {
    let d = dist(player, van);
    if !valid(player) || !valid(van) || d <= 12. || d > 50. || (player[2] - van[2]).abs() >= 3. {
        return false;
    }
    let dx = (van[0] - player[0]) / d;
    let dy = (van[1] - player[1]) / d;
    let a = [player[0], player[1], player[2] + 0.4];
    let b = [van[0] - dx * 4., van[1] - dy * 4., van[2] + 0.4];
    clear(a, b) || around_obstacle(a, b, clear)
}

// Use the caller's actual endpoint on both sides of the obstruction.
// At an offset stop this is the truck itself, not the near edge of the lane.
fn around_obstacle(a: Pos, b: Pos, mut clear: impl FnMut(Pos, Pos) -> bool) -> bool {
    let d = dist(a, b);
    if d < 0.01 { return false; }
    let dx = (b[0] - a[0]) / d;
    let dy = (b[1] - a[1]) / d;
    for (along, side) in [(0.75, 4.), (0.75, -4.), (0.35, 5.), (0.35, -5.)] {
        let bend = [a[0] + (b[0] - a[0]) * along - dy * side,
                    a[1] + (b[1] - a[1]) * along + dx * side,
                    a[2] + (b[2] - a[2]) * along];
        if clear(a, bend) && clear(bend, b) { return true; }
    }
    false
}

// The closest road node can be on the far side of a wide avenue. Only
// complete the short handoff at the same owned front door after a normal
// exit. A passenger leaving early or cancelling keeps full control.
fn home_handoff(player: Pos, car: Pos, speed: f32, door: Pos, booked: Pos) -> bool {
    valid(player) && valid(car) && valid(door) && door == booked
        && (0.0..1.0).contains(&speed)
        && dist(player, car) <= 8.0 && (player[2] - car[2]).abs() < 3.0
        && (4.0..=62.0).contains(&dist(player, door)) && (player[2] - door[2]).abs() < 4.0
}

unsafe fn finish_rescue(image: usize, t: &Trip, player: Pos, car: Pos, speed: f32) {
    let Some(booked) = t.home_door else { return };
    if t.cancelled || !t.rescue { return; }
    let Some((key, _, door @ [x, y, z, heading])) = crate::shop::med::destination() else { return };
    if !heading.is_finite() || !home_handoff(player, car, speed, [x, y, z], booked) {
        return;
    }
    // Only the existing exterior exit point is eligible. Never substitute
    // an unverified road node, an interior coordinate or a different floor.
    unsafe {
        if !air::handoff_clear(image, [x, y, z], t.client)
            || !crate::shopentry::return_patient(image, t.client, key, door) {
            tracing::info!("PandaMed: keeping curb exit, door not clear");
            return;
        }
        tracing::info!("PandaMed: requested home entrance handoff {booked:.2?} from {player:.2?}");
    }
}

fn to_site(car: Pos, pickup: Pos) -> bool {
    valid(car) && dist(car, pickup) <= 15.0 && (car[2] - pickup[2]).abs() < 5.0
}

// A wide street can keep the Stockade outside the 7 m circle for its
// entire pass. Brake just before drawing level, leaving room for HALT's
// 5 m roll without overshooting the team's deployment radius.
fn offset_brake(car: Pos, pickup: Pos, heading: f32) -> bool {
    let (sin, cos) = heading.sin_cos();
    let ahead = (pickup[1] - car[1]) * cos - (pickup[0] - car[0]) * sin;
    (-1.0..=6.0).contains(&ahead) && to_site(car, pickup)
        && to_site([car[0] - 5. * sin, car[1] + 5. * cos, car[2]], pickup)
}

// The truck can arc onto the far lane before its heading settles. Take
// an earlier clear opening only if the measured path misses the normal
// 7 m stop and the full braking roll stays within the deployment radius.
fn inbound_offset(previous: Pos, car: Pos, pickup: Pos) -> bool {
    let moved = dist(previous, car);
    if !valid(previous) || !valid(pickup) || !to_site(car, pickup)
        || !(0.5..=5.).contains(&moved) || dist(previous, pickup) <= dist(car, pickup) {
        return false;
    }
    let dx = (car[0] - previous[0]) / moved;
    let dy = (car[1] - previous[1]) / moved;
    let miss = ((pickup[1] - car[1]) * dx - (pickup[0] - car[0]) * dy).abs();
    miss >= 7. && to_site([car[0] + 5. * dx, car[1] + 5. * dy, car[2]], pickup)
}

fn offset_range(player: Pos, car: Pos, pickup: Pos) -> bool {
    valid(player) && valid(pickup) && to_site(car, pickup)
        && (car[2] - pickup[2]).abs() < 3. && (player[2] - car[2]).abs() < 3.
        && dist(player, car) <= 50.
}

// An alternate lane must be reachable on foot. Trace all the way to the
// unit with the static map/object mask, including the last few metres.
fn offset_access(player: Pos, car: Pos, pickup: Pos, clear: impl FnOnce(Pos, Pos) -> bool) -> bool {
    offset_range(player, car, pickup)
        && clear([player[0], player[1], player[2] + 0.4], [car[0], car[1], car[2] + 0.4])
}

// A divided street can send the unit away from the patient immediately.
// Only consider the already clear road node used to spawn this truck. Use
// measured motion, not the road's often-zero heading. Leave at least the
// full 5 m HALT roll inside the 15 m deployment circle in any direction.
fn leaving_curb(previous: Pos, car: Pos, pickup: Pos, spawn: Pos, elapsed: u64, speed: f32) -> bool {
    (600..=5000).contains(&elapsed) && (0.5..=6.).contains(&speed)
        && valid(previous) && valid(car) && valid(pickup) && valid(spawn)
        && dist(car, spawn) <= 5. && dist(car, pickup) > 15.
        && dist(car, pickup) >= dist(previous, pickup).max(dist(spawn, pickup)) + 1.
}

// Requery the actual road at braking, after the roll, and before carrying
// the patient. Neither a remote courtyard nor another level may use this
// shortcut. Keep the original curb booked if any of these checks fail.
fn stop_access(player: Pos, car: Pos, pickup: Pos, curb: Pos,
               find: impl FnOnce(Pos) -> Option<Pos>, mut clear: impl FnMut(Pos, Pos) -> bool) -> bool {
    if curb != pickup {
        if !valid(pickup) || !valid(curb) || !valid(player) || !valid(car)
            || dist(player, pickup) > 15. || dist(pickup, curb) > 20.
            || dist(player, curb) > 22. || dist(player, car) > 25.
            || (curb[2] - pickup[2]).abs() >= 3. || (player[2] - curb[2]).abs() >= 3.
            || (player[2] - pickup[2]).abs() >= 3. {
            return false;
        }
        let Some(road) = find(curb) else { return false };
        if !valid(road) || dist(road, curb) > 2. || (road[2] - curb[2]).abs() > 1.
            || !to_site(car, road) || (car[2] - road[2]).abs() >= 3. || (player[2] - road[2]).abs() >= 3.
            || !clear([player[0], player[1], player[2] + 0.4], [road[0], road[1], road[2] + 1.]) {
            return false;
        }
    }
    // A bollard or a planter can hide a passing lane for the entire
    // braking window. A longer carry already permits one verified bend.
    // Keep the short pickup and alternative spawn curb strictly direct.
    offset_access(player, car, curb, |a, b| clear(a, b)
        || (curb == pickup && dist(player, car) > 12. && around_obstacle(a, b, &mut clear)))
}

fn can_evac(site_since: Option<u64>, now: u64, player: Pos, car: Pos, speed: f32) -> bool {
    site_since.is_some_and(|at| now.saturating_sub(at) >= 1500)
        && valid(player) && valid(car) && dist(player, car) <= 12.0
        && (player[2] - car[2]).abs() < 3.0 && (0.0..1.0).contains(&speed)
}

// Count real progress toward the curb, not distance travelled back and
// forth in traffic. Keep the chauffeur's normal movement timeout separate.
#[derive(Default)]
struct ApproachWatch {
    closest: Option<(f32, u64)>,
    retry_at: u64,
    retried: bool,
    redirected: bool,
    seat: usize,
}
impl ApproachWatch {
    fn stalled(&mut self, now: u64, left: f32) -> u64 {
        let (best, at) = self.closest.get_or_insert((left, now));
        if left + 1.0 <= *best {
            *best = left;
            *at = now;
        }
        now.saturating_sub(*at)
    }

    fn retry(&mut self, now: u64, stalled: u64) -> bool {
        if stalled < 4000 || now < self.retry_at { return false; }
        self.retry_at = now + 4000;
        self.retried = true;
        true
    }

    fn pause(&mut self, delta: u64) {
        if let Some((_, at)) = &mut self.closest { *at += delta; }
        if self.retry_at != 0 { self.retry_at += delta; }
    }

    fn passenger_seat(&mut self, mut free: impl FnMut(u64) -> bool) -> Option<u64> {
        // A nominally free rear seat can still refuse a particular passenger.
        // Try the other seats on the next confirmed failed boarding attempt.
        let seats = [1, 2, 0];
        for _ in seats {
            let seat = seats[self.seat];
            self.seat = (self.seat + 1) % seats.len();
            if free(seat) { return Some(seat); }
        }
        None
    }
}

// A truck can stop behind traffic short of the original 15 m arrival
// circle. Find an actual nearby lane between it and the booked curb.
// The existing stop_access checks apply now, after braking and at pickup.
fn stalled_curb(patient: Pos, truck: Pos, booked: Pos, speed: f32,
                mut road: impl FnMut(Pos) -> Option<Pos>, mut accessible: impl FnMut(Pos) -> bool) -> Option<Pos> {
    let left = dist(truck, booked);
    if !valid(patient) || !valid(truck) || !valid(booked) || !(0.0..=3.0).contains(&speed)
        || !(7.0..=30.0).contains(&left) || dist(patient, truck) > 50.
        || (patient[2] - truck[2]).abs() >= 3. || (booked[2] - truck[2]).abs() >= 3. {
        return None;
    }
    // A clear courtyard carry to the booked lane has the same 50 m
    // limit as offset braking. A different lane still needs a short walk.
    if left <= 15. && accessible(booked) { return Some(booked); }
    if dist(patient, truck) > 25. || dist(patient, booked) > 15. { return None; }
    for step in [4., 8., 0.] {
        let q = [truck[0] + (booked[0] - truck[0]) * step / left,
                 truck[1] + (booked[1] - truck[1]) * step / left, truck[2]];
        if let Some(p) = road(q)
            && valid(p) && dist(p, truck) <= 10. && accessible(p)
        {
            return Some(p);
        }
    }
    None
}

// A medical handoff can occur seconds after the initial injury. The
// patient may have climbed into a vehicle while the aircraft was overhead.
// Keep the rescue unit en route. Only board after they are on foot.
fn dispatch_here(rescue: bool, inside: bool, in_vehicle: bool) -> bool {
    rescue || !(inside || in_vehicle)
}

unsafe fn begin(image: usize, me: Entity, now: u64, to: Pos, rescue: bool) -> Result<Trip, &'static str> {
    unsafe {
        if !crate::modsave::ready() || !super::spawn_allowed(image) || image + DRIVE == 0 || image + super::TASK_PIN == 0 || image + super::TASK_UNPIN == 0 {
            return Err("No driver is available.");
        }
        if !dispatch_here(rescue, call(image + GET_INTERIOR_FROM_ENTITY, &me)[0] as u32 != 0,
            call(image + IN_ANY, &[me[0], me[1], 0, 0, 0])[0] & 255 != 0) {
            return Err("Go outside on foot to call a driver.");
        }
        let from = unplace(&call(image + GET_ENTITY_COORDS, &[me[0], me[1], 1]));
        let nearest = node(image, from).map(|(p, _)| p);
        let pickup = if rescue {
            let curb = patient_curb(from, nearest, None, |q| node(image, q).map(|(p, _)| p),
                |a, b| air::access_clear(image, a, b, me));
            tracing::info!("PandaMed: patient {from:.2?}, nearest {nearest:.2?}, curb {curb:.2?}");
            curb
        } else {
            nearest.filter(|p| pickup_ok(from, *p))
        };
        let Some(pickup) = pickup else {
            return Err("Move closer to a road.");
        };
        if !valid(to) || dist(pickup, to) > 25_000.0 {
            return Err("No safe road to the destination.");
        }
        if !rescue && dist(pickup, to) < 50.0 {
            return Err("Set a waypoint at least 50 m away.");
        }
        let t = Trip {
            client: me,
            car: NONE,
            driver: NONE,
            owner: call(image + THREAD_ID, &[])[0] as u32,
            generation: crate::modsave::generation(),
            phase: Phase::Loading,
            since: now,
            last: now,
            pickup,
            location: None,
            goal: to,
            home_door: rescue.then_some(to),
            road_goal: false,
            rescue,
            spawn_curb: None,
            missed_lane: None,
            offset_pickup: None,
            site_since: None,
            check_access_at: 0,
            models: true,
            task: None,
            cancelled: false,
            last_move: now,
            progress: pickup,
            retries: 0,
            approach: ApproachWatch::default(),
            recovery: Recovery::default(),
        };
        for m in t.models() {
            call(image + REQUEST, &[mm3(m)]);
        }
        Ok(t)
    }
}

// Prefer a clear road node on the patient's side of a divided street.
// A short approach is still outside the normal seven metre arrival circle.
fn lane_cost(patient: Pos, pickup: Pos, lane: Pos, missed: Option<Pos>) -> Option<f32> {
    let walk = dist(patient, lane);
    let drive = dist(lane, pickup);
    if !valid(patient) || !valid(lane) || !valid(pickup)
        || walk < 10. || !(8.0..55.0).contains(&drive)
        || missed.is_some_and(|old| dist(old, lane) < 8.) {
        return None;
    }
    // Keep an approach for outlying courtyards where no spawn is
    // close enough for an immediate carry. Boarding rechecks actual access.
    let penalty = if (patient[2] - lane[2]).abs() >= 3. { 50. } else { 0. };
    Some(walk + drive * 0.4 + penalty)
}

fn missed_pickup(watch: &ApproachWatch, left: f32, stalled: u64, elapsed: u64) -> bool {
    // A truck well past the scene on a one-way street may take minutes
    // to come back. Send one replacement within the original deadline.
    stalled >= 4000 && elapsed < 28_000 && left > 55.
        && (leaving_scene(watch, left) || (watch.redirected && left > 80.))
}

// A driver leaving a one-way street can cross the retry threshold
// before crossing the replacement threshold. Do not reset the measured
// closest approach just because this street no longer has a sightline.
fn leaving_scene(watch: &ApproachWatch, left: f32) -> bool {
    watch.closest.is_some_and(|(d, _)| d < 30. && left > d + 20.)
}

fn relief_site(patient: Pos, pickup: Pos, missed: Pos, node: (Pos, f32)) -> Option<[f32; 4]> {
    let (p, heading) = node;
    (valid(p) && valid(patient) && heading.is_finite()
        && dist(p, pickup) <= 3. && (p[2] - pickup[2]).abs() < 2.
        && (12.0..=48.0).contains(&dist(p, patient)) && (p[2] - patient[2]).abs() < 3.
        && dist(p, missed) >= 8.).then_some([p[0], p[1], p[2], heading])
}

/// A clear lane on the same street. A missing vehicle census rejects a spawn.
unsafe fn approach(image: usize, pickup: Pos, patient: Option<Pos>, missed: Option<Pos>) -> Option<[f32; 4]> {
    // A relief unit can already be at the curb. Only use a verified road
    // node with space for the truck, never the patient or the failed lane.
    if let (Some(person), Some(old)) = (patient, missed)
        && let Some(road) = (unsafe { node(image, pickup) })
        && let Some(at) = relief_site(person, pickup, old, road)
        && super::vehicle_within(image, road.0, 6.0) == Some(false) {
        return Some(at);
    }
    let mut best = None;
    let mut cost = f32::INFINITY;
    // Some streets return a zero heading. Use the road positions themselves.
    for radius in [16.0, 28.0, 42.0] {
        for i in 0..8 {
            let a = i as f32 * std::f32::consts::FRAC_PI_4;
            let q = [pickup[0] + radius * a.cos(), pickup[1] + radius * a.sin(), pickup[2]];
            let Some((p, _)) = (unsafe { node(image, q) }) else { continue };
            if (p[2] - pickup[2]).abs() > 5.0 { continue; }
            let h = (p[0] - pickup[0]).atan2(pickup[1] - p[1]).to_degrees();
            let at = [p[0], p[1], p[2], h];
            if let Some(person) = patient {
                let Some(score) = lane_cost(person, pickup, p, missed) else { continue };
                if score < cost && super::vehicle_within(image, p, 5.0) == Some(false) {
                    cost = score;
                    best = Some(at);
                }
            } else if (12.0..55.0).contains(&dist(p, pickup))
                && super::vehicle_within(image, p, 5.0) == Some(false) {
                return Some(at);
            }
        }
        if best.is_some() { break; }
    }
    best
}

unsafe fn step(image: usize, native: usize, t: &mut Trip, now: u64) -> Option<&'static str> {
    let [m, n] = t.client;
    let [model, driver_model] = t.models();
    let elapsed = now.saturating_sub(t.since);
    // SAFETY: only the maker polls and releases its pinned creation tasks.
    unsafe {
        if let Some((task, holder)) = t.task.as_mut() {
            let Some((e, _)) = lottest::poll(image, *task, holder, t.since, now) else {
                return (elapsed > 31_000).then_some("Pickup timed out.");
            };
            t.task = None;
            if e == NONE {
                return Some("The driver is unavailable.");
            }
            if t.phase == Phase::Vehicle {
                t.car = e;
            } else {
                t.driver = e;
            }
            if t.cancelled {
                return Some("Pickup cancelled.");
            }
            if t.phase == Phase::Vehicle {
                if !belongs(image, e, model) {
                    return Some("The requested car is unavailable.");
                }
                call(image + SET_ENTITY_AS_MISSION_ENTITY, &[e[0], e[1], 1, 1]);
                if t.rescue { convoy::reinforce(image, e, true); }
                call(image + GROUND, &[e[0], e[1], 0, 0, 0]);
                let pos = unplace(&call(image + GET_ENTITY_COORDS, &[e[0], e[1], 1]));
                t.location = valid(pos).then_some(pos);
                t.task = air::start_driver(image, native, mm3(driver_model), pos, 0.0);
                if t.task.is_none() {
                    return Some("No driver is available.");
                }
                t.change(Phase::Driver, now);
            } else {
                release_models(image, t);
                let [v, w] = t.car;
                if !belongs(image, e, driver_model) || !belongs(image, t.car, model) || call(image + FREE, &[v, w, FRONT])[0] & 255 == 0 {
                    return Some("The car is unavailable.");
                }
                if t.rescue {
                    super::guards::make_ally(image, e);
                    convoy::protect_driver(image, e, true);
                }
                call(image + BLOCK, &[e[0], e[1], 1]);
                call(image + SEAT, &[e[0], e[1], v, w, FRONT]);
                call(image + ENGINE, &[v, w, 1, 1, 0]);
                t.change(Phase::Seating, now);
            }
            return None;
        }
        if t.phase == Phase::Loading {
            if t.cancelled {
                return Some("Pickup cancelled.");
            }
            if elapsed > 15000 {
                return Some("No car is available.");
            }
            if [model, driver_model].iter().any(|m| call(image + READY, &[mm3(m)])[0] & 255 == 0) {
                return None;
            }
            let patient = t.rescue.then(|| unplace(&call(image + GET_ENTITY_COORDS, &[m, n, 1])));
            let Some(at) = approach(image, t.pickup, patient, t.missed_lane) else {
                return Some("No clear lane. Try another street.");
            };
            if t.rescue {
                let spawn = [at[0], at[1], at[2]];
                t.spawn_curb = Some(spawn);
                tracing::info!("PandaMed: armored approach from {at:.2?}, curb {:.1} m away", dist(spawn, t.pickup));
            }
            t.task = lottest::start_vehicle(image, native, mm3(model), at);
            if t.task.is_none() {
                return Some("No car is available.");
            }
            t.change(Phase::Vehicle, now);
            return None;
        }
        if !belongs(image, t.car, model) || !belongs(image, t.driver, driver_model) || call(image + DEAD, &[t.driver[0], t.driver[1], 1])[0] & 255 != 0 {
            return Some("The driver is unavailable.");
        }
        let [v, w] = t.car;
        let driver = call(image + OCCUPANT, &[v, w, FRONT]);
        let at_wheel = [driver[0], driver[1]];
        let seated = call(image + IN_CAR, &[m, n, v, w, 0, 0, 0])[0] & 255 != 0;
        let transporting = t.rescue && !t.cancelled && matches!(t.phase, Phase::Driving | Phase::Stopping);
        if transporting && (at_wheel == t.driver || at_wheel == NONE)
            && t.recovery.wait_for_seat(now, !seated || at_wheel == NONE) {
            return None;
        }
        if at_wheel != t.driver {
            return if t.phase == Phase::Seating && elapsed < 3000 {
                None
            } else {
                Some("The driver left the car.")
            };
        }
        if transporting && seated {
            super::rescue::transit_aid(image, t.client);
        }
        if t.cancelled && !matches!(t.phase, Phase::Stopping | Phase::Exit) {
            stop(image, t);
            if !seated {
                return Some("Pickup cancelled.");
            }
            t.change(Phase::Stopping, now);
            return None;
        }
        let pos = unplace(&call(image + GET_ENTITY_COORDS, &[v, w, 1]));
        t.location = valid(pos).then_some(pos);
        let player = unplace(&call(image + GET_ENTITY_COORDS, &[m, n, 1]));
        let speed = f32::from_bits(call(image + SPEED, &[v, w])[0] as u32);
        let line = |s: String| shopprompt::offer(Source::Chauffeur, Some((0.0, s)));
        let (booked, client) = (t.pickup, t.client);
        let accessible = |curb| stop_access(player, pos, booked, curb,
            |q| node(image, q).map(|(p, _)| p), |a, b| air::access_clear(image, a, b, client));
        if t.rescue && seated && matches!(t.phase, Phase::Approach | Phase::Waiting) {
            t.change(Phase::Boarding, now);
        }
        // Stage the team off the two flanks of the stopped truck. A
        // world-axis offset puts them in the cab on east-west streets.
        if t.rescue && t.site_since.is_none() && t.phase == Phase::Waiting && (0.0..1.0).contains(&speed) {
            if t.offset_pickup.is_some_and(|curb| !accessible(curb)) {
                // Braking can roll the truck beyond the opening. Resume the
                // original route instead of stranding the patient in Waiting.
                tracing::info!("PandaMed: stop at {pos:.2?} no longer accessible, resuming booked approach");
                t.offset_pickup = None;
                t.check_access_at = now + 1000;
                drive(image, t, t.pickup, 7.0);
                t.change(Phase::Approach, now);
                return None;
            }
            if to_site(pos, t.offset_pickup.unwrap_or(t.pickup)) {
                super::rescue::road_site(pos, super::guards::heading_rad(image, t.car));
                t.site_since = Some(now);
                tracing::info!("PandaMed: armored team on scene at {pos:.2?}");
            }
        }
        if elapsed / 2000 != elapsed.saturating_sub(50) / 2000 && std::env::var_os("LARP_SHOP_WHERE").is_some() {
            tracing::info!("chauffeur: {:?} at {pos:.2?}, speed {speed:.1}, passenger {:.1} m away", t.phase, dist(player, pos));
        }
        match t.phase {
            Phase::Seating => {
                if t.rescue && t.missed_lane.is_some() && dist(pos, t.pickup) <= 4.
                    && to_site(pos, t.pickup) && speed < 1. {
                    tracing::info!("PandaMed: relief unit at pickup curb {pos:.2?}");
                    stop(image, t);
                    t.change(Phase::Waiting, now);
                    return None;
                }
                drive(image, t, t.pickup, if t.rescue { 11.0 } else { 8.0 });
                t.progress = pos;
                t.change(Phase::Approach, now);
            }
            Phase::Approach | Phase::Driving => {
                let driving = t.phase == Phase::Driving;
                if driving && !seated {
                    if t.rescue {
                        tracing::warn!("PandaMed: lost passenger after {elapsed} ms, patient {player:.2?}, {model} {pos:.2?}, speed {speed:.1}, driver still seated");
                    }
                    stop(image, t);
                    return Some("You left the car.");
                }
                if driving && t.rescue && !t.cancelled
                    && !at_recovery_address(pos, t.home_door)
                    && t.recovery.road.recover(image, t.car, pos, speed, now) {
                    t.recovery = Recovery::default();
                    t.progress = unplace(&call(image + GET_ENTITY_COORDS, &[v, w, 1]));
                    t.last_move = now;
                    drive(image, t, t.goal, 12.0);
                    return None;
                }
                if driving && !t.road_goal && dist(pos, t.goal) < 180.0 && (!t.rescue || now >= t.check_access_at) {
                    let direct = node(image, t.goal).map(|(p, _)| p);
                    let road = if t.rescue {
                        // The front door itself often has no road node. Reuse
                        // the pickup search after this district has streamed.
                        t.check_access_at = now + 750;
                        let curb = rescue_curb(t.goal, direct, |q| node(image, q).map(|(p, _)| p));
                        if let Some(p) = curb {
                            tracing::info!("PandaMed: home curb {p:.2?}, {:.1} m from main home", dist(p, t.goal));
                        }
                        curb
                    } else {
                        direct.filter(|p| dist(*p, t.goal) < 70.0)
                    };
                    if let Some(end) = road {
                        let reroute = dist(end, t.goal) > 3.0 || (end[2] - t.goal[2]).abs() > 3.0;
                        t.goal = end;
                        t.road_goal = true;
                        if reroute {
                            if t.rescue {
                                t.recovery = Recovery::default();
                                t.progress = pos;
                                t.last_move = now;
                            }
                            drive(image, t, end, 12.0);
                        }
                    } else if t.rescue && dist(pos, t.goal) < 20.0 && at_recovery_address(pos, t.home_door) {
                        // Stay on the street if the last leg to the door has no road.
                        stop(image, t);
                        t.change(Phase::Stopping, now);
                        return None;
                    }
                }
                let goal = if driving { t.goal } else { t.pickup };
                let left = dist(pos, goal);
                let reached = left < (if driving { 12.0 } else { 7.0 }) && (pos[2] - goal[2]).abs() < 5.0
                    && (!driving || !t.rescue || at_recovery_address(pos, t.home_door));
                if t.rescue && !driving && !reached && left <= 15. && now >= t.check_access_at {
                    let yaw = super::guards::heading_rad(image, t.car);
                    let aligned = offset_brake(pos, goal, yaw);
                    let inbound = inbound_offset(t.progress, pos, goal);
                    let brake = aligned || inbound;
                    if brake { t.check_access_at = now + 120; }
                    if brake && accessible(goal) {
                        t.offset_pickup = Some(goal);
                        tracing::info!("PandaMed: braking in offset lane at {pos:.2?}, curb {left:.1} m away");
                    } else if std::env::var_os("LARP_SHOP_WHERE").is_some() {
                        let why = if !brake { "trajectory" }
                            else if !offset_range(player, pos, goal) { "range or level" }
                            else { "no clear path" };
                        tracing::info!("PandaMed: rejected offset stop ({why}) at {pos:.2?}, previous {:.2?}, yaw {yaw:.2}, speed {speed:.1}, curb {left:.1} m, patient {player:.2?}", t.progress);
                    }
                } else if t.rescue && !driving && now >= t.check_access_at
                    && !t.approach.redirected
                    && let Some(curb) = t.spawn_curb
                    && leaving_curb(t.progress, pos, goal, curb, elapsed, speed) {
                    t.check_access_at = now + 120;
                    if accessible(curb) {
                        t.offset_pickup = Some(curb);
                        tracing::info!("PandaMed: braking at approach curb {curb:.2?} from {pos:.2?}, booked curb {left:.1} m away");
                    } else if std::env::var_os("LARP_SHOP_WHERE").is_some() {
                        tracing::info!("PandaMed: rejected retreat stop at {curb:.2?} from {pos:.2?}, patient {player:.2?}");
                    }
                }
                if t.rescue && !driving && !reached && t.offset_pickup.is_none() {
                    let stalled = t.approach.stalled(now, left);
                    if stalled >= 2000 && now >= t.check_access_at && left <= 30. && speed <= 3.0 {
                        t.check_access_at = now + 350;
                        t.offset_pickup = stalled_curb(player, pos, goal, speed,
                            |q| node(image, q).map(|(p, _)| p), accessible);
                        if let Some(curb) = t.offset_pickup {
                            tracing::info!("PandaMed: verified relief curb {curb:.2?} near {pos:.2?}, booked curb {left:.1} m away, stalled {stalled} ms");
                        }
                    }
                    if t.offset_pickup.is_none() && t.missed_lane.is_none() && t.site_since.is_none()
                        && missed_pickup(&t.approach, left, stalled, elapsed)
                        && let Some(old) = t.spawn_curb
                        && dist(pos, player) > 50.
                        && approach(image, goal, Some(player), Some(old)).is_some()
                        && let Ok(mut replacement) = begin(image, t.client, now, t.goal, true)
                    {
                        // No passenger or outstanding task in Approach. Release
                        // the old unit intact, leaving the same rescue active.
                        tracing::info!("PandaMed: missed pickup by {left:.1} m, sending alternate unit");
                        replacement.missed_lane = Some(old);
                        finish(image, t);
                        *t = replacement;
                        return None;
                    }
                    if t.offset_pickup.is_none() && t.approach.retry(now, stalled) {
                        // If the patient was pushed into a courtyard, drive the
                        // same truck around to a verified opening. Do this once.
                        if !t.approach.redirected && !leaving_scene(&t.approach, left)
                            && dist(player, pos) > 12.
                            && !open_access(player, pos, |a, b| air::access_clear(image, a, b, client))
                        {
                            t.approach.redirected = true;
                            if let Some(better) = patient_curb(player, None, Some(goal),
                                |q| node(image, q).map(|(p, _)| p),
                                |a, b| air::access_clear(image, a, b, client)) {
                                tracing::info!("PandaMed: blocked pickup at {goal:.2?}, driving around to {better:.2?}");
                                t.pickup = better;
                                // Keep the failed lane for an alternate dispatch.
                                // The original approach curb is no longer a stop.
                                t.approach.closest = None;
                                t.last_move = now;
                                t.progress = pos;
                                drive(image, t, better, 10.);
                                return None;
                            }
                        }
                        tracing::info!("PandaMed: retrying blocked approach at {pos:.2?}, curb {left:.1} m away, stalled {stalled} ms");
                        drive(image, t, goal, 7.0);
                        t.last_move = now;
                    }
                }
                if reached || (!driving && t.offset_pickup.is_some()) {
                    t.spawn_curb = None;
                    stop(image, t);
                    t.change(if driving { Phase::Stopping } else { Phase::Waiting }, now);
                } else {
                    let label = match (t.rescue, driving) {
                        (true, false) => "PandaMed   Armored pickup",
                        (true, true) => "PandaMed   Main home",
                        (false, false) => "Chauffeur",
                        (false, true) => "Destination",
                    };
                    line(format!("{label}   {left:.0} m"));
                    if dist(pos, t.progress) > 3.0 {
                        t.last_move = now;
                        t.progress = pos;
                        t.retries = 0;
                    }
                    let still = now.saturating_sub(t.last_move);
                    if driving && t.rescue {
                        // The ordinary chauffeur cancels after two retries.
                        // A seated patient must never be put out in traffic.
                        let still = t.recovery.stalled(pos, goal, now, still);
                        let car = t.car;
                        if let Some(target) = t.recovery.redirect(pos, goal, now, still,
                            || super::guards::heading_rad(image, car),
                            |q| node(image, q).map(|(p, _)| p))
                        {
                            let diverting = t.recovery.via.is_some();
                            tracing::info!("PandaMed: armored reroute from {pos:.2?} to {target:.2?}, detour {diverting}, home {left:.0} m away");
                            drive(image, t, target, if diverting { 8.0 } else { 18.0 });
                            t.progress = pos;
                            t.last_move = now;
                        }
                        // Steer toward the active street, brake for the actual home.
                        let target = t.recovery.target(goal);
                        t.recovery.momentum.step(image, car, pos, speed, left, true, target, now, still);
                        return None;
                    }
                    if t.rescue && !t.cancelled && dist(player, pos) > 12. {
                        let clearance = left.min(dist(player, pos));
                        let stalled = t.approach.stalled(now, left);
                        t.recovery.momentum.step(image, t.car, pos, speed, clearance, false, goal, now, stalled);
                    }
                    if still > 12_000 && (still > 40_000 || call(image + AT_LIGHTS, &[v, w])[0] & 255 == 0) {
                        if t.retries >= 2 {
                            stop(image, t);
                            if !driving {
                                return Some("The driver cannot reach you. Try another street.");
                            }
                            t.cancelled = true;
                            t.change(Phase::Stopping, now);
                            menu::status("The driver cannot reach your waypoint.");
                        } else {
                            drive(image, t, goal, if driving { 16.0 } else { 7.0 });
                            t.last_move = now;
                            t.retries += 1;
                        }
                    }
                    if !driving && (elapsed > 90_000 || dist(player, t.pickup) > 100.0) {
                        return Some("Pickup expired.");
                    }
                }
            }
            Phase::Waiting => {
                let d = dist(player, pos);
                if seated {
                    t.change(Phase::Boarding, now);
                } else if elapsed > 100_000 || d > 100.0 {
                    return Some("Pickup expired.");
                } else {
                    let board = if t.rescue && call(image + IN_ANY, &[m, n, 0, 0, 0])[0] & 255 != 0 {
                        line(format!("PandaMed   Exit your vehicle to board.   {d:.0} m"));
                        false
                    } else if t.rescue {
                        let outside = call(image + GET_INTERIOR_FROM_ENTITY, &t.client)[0] as u32 == 0;
                        let mut near = outside && can_evac(t.site_since, now, player, pos, speed);
                        if near && let Some(curb) = t.offset_pickup {
                            near = now >= t.check_access_at && accessible(curb);
                            if now >= t.check_access_at { t.check_access_at = now + 300; }
                        }
                        // Carry across an open courtyard only when a stopped
                        // unit has a clear route. Stop the probe just before
                        // the truck so the bodywork cannot occlude the curb.
                        if outside && !near && now >= t.check_access_at
                            && t.site_since.is_some_and(|at| now.saturating_sub(at) >= 2300)
                            && d > 12. && d <= 50. && (0.0..1.0).contains(&speed)
                            && (player[2] - pos[2]).abs() < 3. {
                            t.check_access_at = now + 300;
                            // An offset truck also needs the final metres clear.
                            near = t.offset_pickup.is_none_or(|curb| accessible(curb))
                                && open_access(player, pos, |a, b| air::access_clear(image, a, b, t.client));
                            if near { tracing::info!("PandaMed: open courtyard pickup at {d:.1} m"); }
                        }
                        if near {
                            line("PandaMed   Evacuating to your main home".into());
                        } else {
                            line(format!("PandaMed   Meet the armored truck outside.   {d:.0} m"));
                        }
                        near && !t.site_since.is_some_and(|at| super::rescue::staging_road_team(at, now))
                    } else if d <= 10.0 && (player[2] - pos[2]).abs() < 3.0 && speed < 1.0 {
                        line("Hold Y   Ride to your waypoint".into());
                        shopprompt::pressed(Source::Chauffeur)
                    } else {
                        line(format!("Your chauffeur is waiting.   {d:.0} m"));
                        false
                    };
                    if board && call(image + IN_ANY, &[m, n, 0, 0, 0])[0] & 255 == 0 {
                        // Use the protected rear compartment when available.
                        // The front passenger seat is a last resort, as for a chauffeur.
                        let free = |s| call(image + FREE, &[v, w, s])[0] & 255 != 0;
                        let seat = if t.rescue { t.approach.passenger_seat(free) }
                            else { [1, 2, 0].into_iter().find(|&s| free(s)) };
                        let Some(seat) = seat else {
                            return Some("No passenger seat is free.");
                        };
                        if t.rescue { tracing::info!("PandaMed: boarding {model} seat {seat} at {pos:.2?}"); }
                        call(image + SEAT, &[m, n, v, w, seat]);
                        t.change(Phase::Boarding, now);
                    }
                }
            }
            Phase::Boarding => {
                if seated {
                    if t.rescue {
                        super::rescue::onboard();
                        tracing::info!("PandaMed: armored passenger confirmed at {pos:.2?}");
                    }
                    // Road nodes can already be available at boarding, even
                    // when the map marker is below the street. For distant
                    // destinations we check again once the district loads.
                    if let Some((end, _)) = node(image, t.goal).filter(|(p, _)| {
                        if t.rescue { dist(*p, t.goal) < 12.0 && (p[2] - t.goal[2]).abs() < 4.0 } else { dist(*p, t.goal) < 70.0 && dist(*p, pos) >= 12.0 }
                    }) {
                        t.goal = end;
                        t.road_goal = true;
                    }
                    if t.rescue && dist(pos, t.goal) < 12.0 && at_recovery_address(pos, t.home_door) {
                        stop(image, t);
                        t.change(Phase::Stopping, now);
                        return None;
                    }
                    drive(image, t, t.goal, 18.0);
                    t.progress = pos;
                    t.change(Phase::Driving, now);
                } else if elapsed > 3000 {
                    t.change(Phase::Waiting, now);
                }
            }
            Phase::Stopping => {
                if !seated {
                    return Some("Ride ended.");
                }
                // A collision can push a braking truck off the curb.
                // Only an explicit cancellation may end far from home.
                if t.rescue && !t.cancelled && (!at_recovery_address(pos, t.home_door)
                    || dist(pos, t.goal) > 24. || (elapsed > 10_000 && speed >= 0.8))
                {
                    t.recovery = Recovery::default();
                    t.progress = pos;
                    t.change(Phase::Driving, now);
                    drive(image, t, t.goal, 12.);
                    return None;
                }
                if speed < 0.8 {
                    call(image + LEAVE, &[m, n, 0, 0]);
                    t.check_access_at = now + 150;
                    t.change(Phase::Exit, now);
                } else if elapsed > 10000 {
                    return Some("Ride ended. Get out when the car stops.");
                }
            }
            Phase::Exit => {
                if t.rescue && !t.cancelled {
                    // The vehicle-specific seat can clear a few frames before
                    // the title finishes the exit. Never move a seated player.
                    if seated || image + IN_ANY == 0 || call(image + IN_ANY, &[m, n, 0, 0, 0])[0] & 255 != 0 {
                        t.check_access_at = now + 150;
                        return (elapsed > 6000).then_some("PandaMed   Exit the truck when safe.");
                    }
                    if now < t.check_access_at { return None; }
                    finish_rescue(image, t, player, pos, speed);
                    super::rescue::handoff_health(image, t.client);
                }
                if !seated || elapsed > 6000 {
                    return Some(if t.cancelled { "Ride ended." } else { "You have arrived." });
                }
            }
            _ => {}
        }
        None
    }
}

unsafe fn road_tick(image: usize, native: usize, me: Entity, now: u64, command: Option<Command>) {
    let mut trip = TRIP.lock().unwrap_or_else(|e| e.into_inner());
    if trip.as_ref().is_some_and(|t| t.generation != crate::modsave::generation()) {
        *trip = None;
        *ROAD_PIN.lock().unwrap_or_else(|e| e.into_inner()) = None;
        CAR_ACTIVE.store(false, Ordering::Release);
        shopprompt::offer(Source::Chauffeur, None);
    }
    // SAFETY: this is the maker thread. Discard old handles on a world change.
    unsafe {
        if let Some(Command::Start(to) | Command::Rescue(to)) = command {
            let rescue = matches!(command, Some(Command::Rescue(_)));
            match begin(image, me, now, to, rescue) {
                Ok(t) => {
                    *trip = Some(t);
                    CAR_ACTIVE.store(true, Ordering::Release);
                    menu::status(if rescue { "PandaMed Platinum   Armored unit en route." } else { "Your driver is on the way." });
                }
                Err(reason) => {
                    if rescue { tracing::warn!("PandaMed: armored dispatch failed: {reason}"); }
                    menu::status(reason);
                    return;
                }
            }
        }
        let Some(t) = trip.as_mut() else { return };
        let delta = now.saturating_sub(t.last);
        t.last = now;
        if matches!(command, Some(Command::Cancel)) {
            if t.rescue {
                tracing::info!("PandaMed: player cancelled armored ride");
                super::rescue::cancel();
            }
            *ROAD_PIN.lock().unwrap_or_else(|e| e.into_inner()) = None;
            t.cancelled = true;
        }
        if !crate::modsave::ready() || crate::shopclock::standing() || (t.rescue && super::rescue::interrupts(image)) {
            t.since += delta;
            t.last_move += delta;
            if t.rescue {
                t.approach.pause(delta);
                t.recovery.pause(delta);
                if let Some(at) = &mut t.site_since { *at += delta; }
            }
            return;
        }
        let left = t.client != me || call(image + DEAD, &[me[0], me[1], 1])[0] & 255 != 0;
        if t.rescue && !matches!(t.phase, Phase::Driving | Phase::Stopping | Phase::Exit) && !super::rescue::awaiting_road() {
            t.cancelled = true;
        }
        t.cancelled |= left;
        let result = if left && t.task.is_none() {
            Some("Ride ended.")
        } else if t.task.is_some() && t.owner != call(image + THREAD_ID, &[])[0] as u32 {
            Some("Pickup interrupted.")
        } else {
            step(image, native, t, now)
        };
        if let Some(reason) = result {
            tracing::info!("chauffeur: {:?}: {reason}", t.phase);
            finish(image, t);
            *trip = None;
            CAR_ACTIVE.store(false, Ordering::Release);
            shopprompt::offer(Source::Chauffeur, None);
            menu::status(reason);
        }
        *ROAD_PIN.lock().unwrap_or_else(|e| e.into_inner()) = trip.as_ref().and_then(Trip::marker);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn little_cuba_runaway_keeps_the_alternate_unit_available() {
        let mut watch = ApproachWatch::default();
        watch.stalled(0, 13.7);
        assert!(leaving_scene(&watch, 40.));
        assert!(!missed_pickup(&watch, 40., 4000, 4000));
        assert!(missed_pickup(&watch, 71., 8100, 8100));
        watch.redirected = true;
        watch.closest = Some((70., 4000));
        assert!(missed_pickup(&watch, 106.7, 4067, 8067));
        assert!(!missed_pickup(&watch, 106.7, 100, 4100));
        assert!(!missed_pickup(&watch, 106.7, 29000, 33000));
    }

    #[test]
    fn relief_requires_a_local_road_clear_of_patient_and_failed_lane() {
        let patient = [-1132., 209.40, 3.01];
        let curb = [-1104.97, 217.56, 2.01];
        let failed = [-1109.58, 230.47, 1.98];
        assert!(relief_site(patient, curb, failed, (curb, 0.)).is_some());
        assert!(relief_site(patient, curb, failed, (curb, f32::NAN)).is_none());
        for p in [patient, failed, [curb[0], curb[1], 10.], [0., 5., 2.]] {
            assert!(relief_site(patient, curb, failed, (p, 90.)).is_none());
        }
        assert!(relief_site(patient, patient, failed, (patient, 90.)).is_none());
        assert!(relief_site(patient, failed, failed, (failed, 90.)).is_none());
    }

    #[test]
    fn divided_road_prefers_the_patient_side_and_retries_only_a_real_miss() {
        // Observed in the Vice Seven drill, 195551-828.
        let patient = [-1068.10, -1015.60, 2.89];
        let curb = [-1080.03, -1015.24, 1.72];
        let far = [-1084., -996.25, 1.82];
        let near = [-1074.65, -1029., 1.85];
        let cost = |p| lane_cost(patient, curb, p, None).unwrap();
        assert!(cost(near) < cost(far));
        assert_eq!(lane_cost(patient, curb, far, Some(far)), None);
        assert!(cost([-1074., -1029., 7.]) > cost(far));
        assert_eq!(lane_cost(patient, curb, patient, None), None);
        let mut watch = ApproachWatch::default();
        watch.stalled(0, 19.4);
        watch.stalled(5000, 9.6);
        assert!(!missed_pickup(&watch, 44.4, 4677, 9677));
        assert!(missed_pickup(&watch, 57.9, 9062, 14062));
        assert!(!missed_pickup(&watch, 57.9, 900, 5900));
        assert!(!missed_pickup(&watch, 57.9, 30_000, 35_000));
    }

    #[test]
    fn rocking_in_traffic_cannot_keep_resetting_the_armored_stall_timer() {
        let home = [100., 0., 2.];
        let mut route = Recovery::default();
        // Every sample moves far enough to reset the chauffeur's timer.
        for (i, x) in [0., 4., 0., 4., 0., 4.].into_iter().enumerate() {
            let now = i as u64 * 1000;
            let stalled = route.stalled([x, 0., 2.], home, now, 0);
            assert_eq!(stalled, now.saturating_sub(1000));
        }
        // Driving away to reach another street must still count as progress.
        assert_eq!(route.stalled([-9., 0., 2.], home, 6000, 0), 0);
        assert_eq!(route.stalled([-18., 0., 2.], home, 7000, 0), 0);
        let mut turn = Recovery { via: Some(([-24., 0., 2.], 0)), ..Recovery::default() };
        assert_eq!(turn.stalled([0., 0., 2.], home, 0, 0), 0);
        assert_eq!(turn.stalled([-4., 0., 2.], home, 3500, 0), 0);
    }

    #[test]
    fn first_physical_reverse_calls_for_a_side_street_before_the_next_impact() {
        let pin = [-1155.22, -255.68, 12.82];
        let home = [-1050.49, -1049.05, 2.06];
        let mut route = Recovery::default();
        route.momentum.pin = Some(pin);
        assert_eq!(route.redirect(pin, home, 2399, 2399, || panic!(), |_| panic!()), None);
        let side = route.redirect(pin, home, 2400, 2400, || 0., Some).unwrap();
        assert_ne!(side, home);
        assert_eq!(route.target(home), side);
        assert_eq!(route.redirect(side, home, 4300, 0, || panic!(), |_| panic!()), Some(home));
    }

    #[test]
    fn full_reverse_cycles_keep_the_failed_lane_until_clear() {
        let home = [0., 100., 2.];
        let pin = [0., 0., 2.];
        let mut route = Recovery { attempt: 1, ..Recovery::default() };
        route.momentum.pin = Some(pin);
        for (i, y) in [0., -11., 0., -11., 0.].into_iter().enumerate() {
            let now = i as u64 * 1000;
            assert_eq!(route.stalled([0., y, 2.], home, now, 0), now);
        }
        assert_eq!(route.redirect(pin, home, 4000, 4000, || 0., Some), Some([22., -8., 2.]));
        assert_eq!(route.stalled([20., -8., 2.], home, 6800, 0), 0);
        assert_eq!(route.momentum.pin, None);
    }

    #[test]
    fn armored_diversion_skips_the_same_failed_road_and_resumes_after_a_pause() {
        let van = [0., 0., 2.];
        let home = [0., 100., 2.];
        let mut route = Recovery { attempt: 1, ..Recovery::default() };
        let failed = route.redirect(van, home, 4000, 4000, || 0., Some).unwrap();
        assert_eq!(route.target(home), failed);
        let next = route.redirect(van, home, 8000, 4000, || 0., |q| {
            if q[1] < 0. { Some([failed[0] + 0.2, failed[1], failed[2]]) } else { Some(q) }
        });
        assert_eq!(next, Some([26., 16., 2.]));
        assert_eq!(Some(route.target(home)), next);
        route.stalled(van, home, 8100, 0);
        route.pause(10_000);
        assert_eq!(route.stalled(van, home, 18_200, 0), 100);
        assert_eq!(route.redirect(van, home, 26_999, 0, || panic!(), |_| panic!()), None);
        assert_eq!(route.redirect(van, home, 27_000, 0, || panic!(), |_| panic!()), Some(home));
        assert_eq!(route.target(home), home);
    }

    #[test]
    fn brief_seat_reading_gaps_are_tolerated_but_a_real_exit_ends_the_wait() {
        let mut route = Recovery::default();
        assert!(route.wait_for_seat(100, true));
        assert!(route.wait_for_seat(499, true));
        assert!(!route.wait_for_seat(500, false));
        assert!(route.wait_for_seat(900, true));
        route.pause(1000);
        assert!(route.wait_for_seat(2299, true));
        assert!(!route.wait_for_seat(2300, true));
    }

    #[test]
    fn pinned_armored_trip_alternates_routes_and_keeps_the_home_destination() {
        let van = [10., 12., 3.];
        let home = [-466.60, 1231.90, 4.30];
        let mut route = Recovery::default();
        assert_eq!(route.redirect(van, home, 3999, 3999, || panic!(), |_| panic!()), None);
        for i in 1..=16 {
            let target = route.redirect(van, home, i * 4000, 4000, || 0., Some).unwrap();
            assert_eq!(target, match i % 4 {
                1 => home,
                2 => [32., 4., 3.],
                3 => [-12., 4., 3.],
                _ => [10., -15., 3.],
            });
            assert!(!at_recovery_address(van, Some(home)));
        }
        // Reaching the diversion resumes the ride, never a home exit.
        assert_eq!(route.redirect([10., -13., 3.], home, 66_000, 0, || panic!(), |_| panic!()), Some(home));
        assert!(route.via.is_none());
    }

    #[test]
    fn rescue_rejects_wrong_levels_and_expires_detours_even_when_moving() {
        let van = [10., 12., 3.];
        let home = [500., 800., 4.];
        let mut route = Recovery { attempt: 1, ..Recovery::default() };
        let mut probes = 0;
        let target = route.redirect(van, home, 4000, 4000, || 0., |q| {
            probes += 1;
            Some([q[0], q[1], q[2] + 7.])
        });
        assert_eq!((probes, target), (3, Some(home)));
        assert!(route.via.is_none());
        assert_ne!(route.redirect(van, home, 8000, 4000, || 0., Some), Some(home));
        assert_eq!(route.redirect(van, home, 17_000, 0, || panic!(), |_| panic!()), Some(home));
        assert!(at_recovery_address([548., 800., 3.], Some(home)));
        assert!(!at_recovery_address([500., 800., 12.], Some(home)));
        assert!(!at_recovery_address([500., 800., 3.], None));
    }

    #[test]
    fn medical_handoff_requires_an_actual_stop_beside_the_booked_home() {
        let player = [-1074.98, -1074.47, 2.89];
        let truck = [-1072., -1075., 1.9];
        let door = [-1050.49, -1049.05, 2.06];
        assert!(home_handoff(player, truck, 0., door, door));
        assert!(!home_handoff(player, truck, 2., door, door));
        assert!(!home_handoff(player, truck, 0., door, player));
        assert!(!home_handoff(player, door, 0., door, door));
        for bad in [[-1050., -1049., 12.], [0.; 3], [f32::NAN; 3], player] {
            assert!(!home_handoff(player, truck, 0., bad, bad));
        }
    }
    #[test]
    fn fallback_survives_patient_taking_cover_in_a_vehicle() {
        assert!(dispatch_here(true, false, true));
        assert!(dispatch_here(true, true, false));
        assert!(!dispatch_here(false, false, true));
        assert!(!dispatch_here(false, true, false));
        assert!(dispatch_here(false, false, false));
    }
    #[test]
    fn pickup_excludes_overpasses_and_bad_positions() {
        assert!(pickup_ok([0., 0., 0.], [10., 2., 2.]));
        assert!(!pickup_ok([0., 0., 0.], [0., 0., 20.]));
        assert!(!pickup_ok([0., 0., 0.], [f32::NAN, 0., 0.]));
        assert!(!pickup_ok([0., 0., 0.], [50., 0., 0.]));
    }
    #[test]
    fn medical_priority_pushes_traffic_only_and_preserves_ordinary_ride_style() {
        assert_eq!(driving_style(false, false), 786603);
        assert_eq!(driving_style(false, true), 0x0010_4083);
        for retry in [true, false] {
            assert_eq!(driving_style(true, retry) & 0x8f, 2);
            assert_eq!(driving_style(true, retry), driving_style(false, retry) & !0x8d);
        }
    }
    #[test]
    fn emergency_curb_search_skips_overpasses_and_looks_past_the_car_park() {
        let from = [0., 0., 3.];
        let overpass = [1., 1., 13.];
        let road = [33., 0., 2.];
        assert_eq!(rescue_curb(from, Some(overpass), |q| (q[0] > 24.).then_some(road)), Some(road));
        assert_eq!(rescue_curb(from, Some(road), |_| Some([7., 0., 2.])), Some([7., 0., 2.]));
        assert_eq!(rescue_curb(from, Some(overpass), |_| Some([55., 0., 2.])), None);
        assert!(!pickup_ok(from, road));
    }

    #[test]
    fn courtyard_pickup_prefers_an_open_road_to_a_nearer_wall() {
        let player = [-1132.64, 209.08, 2.91];
        let wall = [-1133.72, 180.53, 1.82];
        let road = [-1109.58, 230.47, 1.98];
        let query = |q: Pos| Some(if q[1] > 220. { road } else { wall });
        let clear = |_: Pos, b: Pos| b[1] > 200.;
        assert_eq!(patient_curb(player, None, None, query, clear), Some(road));
        assert_eq!(patient_curb(player, Some(wall), None, query, |_, _| false), Some(wall));
        assert_eq!(patient_curb(player, None, Some(wall), query, clear), Some(road));
        assert_eq!(patient_curb(player, None, Some(wall), query, |_, _| false), None);
        let truck = [-1105.78, 236.74, 2.62];
        assert_eq!(stalled_curb(player, truck, road, 0., |_| None, |p| p == road), Some(road));
        assert_eq!(stalled_curb(player, truck, road, 0., |_| None, |_| false), None);
    }

    #[test]
    fn assisted_carry_rejects_closed_walls_and_requires_both_legs() {
        let from = [0., 0., 2.];
        let to = [28., 0., 2.];
        assert!(open_access(from, to, |a, b| a[1] > 0. || b[1] > 0.));
        assert!(!open_access(from, to, |_, b| b[1] != 0.));
        assert!(!open_access(from, to, |a, _| a[1] != 0.));
        assert!(!open_access(from, [28., 0., 7.], |_, _| true));
        assert!(!open_access(from, [65., 0., 2.], |_, _| true));
    }

    #[test]
    fn armored_offset_lane_brakes_before_passing_the_curb() {
        // 093852-779, interpolating between the two logged approach samples.
        let player = [-1068.10, -1015.60, 2.89];
        let curb = [-1080.03, -1015.24, 1.72];
        let lane = [-1086.98, -1008.24, 2.40];
        let stopped = [-1088.25, -1013.08, 2.40];
        assert!(dist(stopped, curb) > 7.);
        assert!(!offset_brake([-1084.82, -1000.01, 2.40], curb, 2.885));
        assert!(offset_brake(lane, curb, 2.885));
        assert!(!offset_brake(lane, curb, 2.885 - std::f32::consts::PI));
        assert!(offset_access(player, stopped, curb, |_, _| true));
        assert!(open_access(player, stopped, |_, _| true));
        assert!(!offset_access(player, stopped, curb, |_, _| false));
        assert!(!offset_access(player, [-1088., -1013., 6.], curb, |_, _| true));
        assert!(!offset_access(player, [-1096., -1013., 2.], curb, |_, _| true));
    }

    #[test]
    fn inbound_truck_can_brake_at_a_clear_gap_before_turning_level() {
        // 124831-703. The curb is measured. Approximate the inbound lane
        // from the spawn and the w36 driver census (-1088.10, -1010.01).
        let curb = [-1080.03, -1015.24, 1.72];
        let previous = [-1085., -1003., 2.4];
        let car = [-1086., -1005., 2.4];
        assert!(!offset_brake(car, curb, 0.));
        assert!(inbound_offset(previous, car, curb));
        assert!(!inbound_offset(car, previous, curb));
        assert!(!inbound_offset(car, car, curb));
        assert!(!inbound_offset(previous, car, [-1091., -1015., 2.]));
        assert!(!inbound_offset(previous, car, [-1080., -1021., 2.]));
        // Even an inbound truck must have room for the whole 5 m roll.
        assert!(!inbound_offset([14.8, -1., 2.], [14.8, 0., 2.], [0., 0., 2.]));
    }

    #[test]
    fn offset_stretcher_checks_both_legs_all_the_way_to_the_unit() {
        let patient = [0., 0., 2.];
        let curb = [12., 0., 2.];
        let car = [22., 0., 2.4];
        let route = |car, clear: fn(Pos, Pos) -> bool| {
            stop_access(patient, car, curb, curb, |_| unreachable!(), clear)
        };
        assert!(route(car, |a, b| a[1] > 0. || b[1] > 0.));
        assert!(!route(car, |a, _| a[1] > 0.));
        assert!(!route(car, |_, b| b[1] > 0.));
        // A wall in the last two metres blocks every approach.
        assert!(!route(car, |_, b| b[0] < 20.));
        assert!(!route([12., 0., 2.], |a, b| a[1] > 0. || b[1] > 0.));
        assert!(!route([22., 0., 5.], |_, _| true));
        assert!(!route([27.1, 0., 2.], |_, _| true));
    }

    #[test]
    fn armored_receding_lane_uses_measured_motion_only_near_dispatch() {
        // 121817-872: the first HUD reading was 16 m. The initial node
        // here is an estimate; the 2.98 s and 4.98 s samples are measured.
        let booked = [-1080.03, -1015.24, 1.72];
        let start = [-1074.65, -1000.22, 1.72];
        let first = [-1074.20, -998.75, 2.43];
        let later = [-1072.14, -994.91, 2.44];
        let player = [-1068.10, -1015.61, 2.89];
        assert!(!to_site(first, booked));
        assert!(leaving_curb(start, first, booked, start, 2028, 2.2));
        assert!(stop_access(player, first, booked, start, Some, |_, _| true));
        assert!(stop_access(player, later, booked, start, Some, |_, _| true));
        assert!(!leaving_curb(first, first, booked, start, 2028, 2.2));
        assert!(!leaving_curb(later, first, booked, start, 2028, 2.2));
        assert!(!leaving_curb(start, first, booked, start, 5100, 2.2));
        assert!(!leaving_curb(start, first, booked, start, 2028, 10.));
        assert!(!leaving_curb(start, later, booked, start, 4023, 2.2));
        // 093852-779 was inbound and must continue to its normal offset stop.
        let inbound = [-1084.82, -1000.01, 2.40];
        let north = [-1084., -996.5, 1.72];
        assert!(!leaving_curb(north, inbound, booked, north, 2034, 4.8));
    }

    #[test]
    fn approach_curb_requires_the_same_road_and_two_open_sightlines() {
        let player = [0., 0., 3.];
        let booked = [12., 0., 2.];
        let curb = [12., 16., 2.];
        let car = [12., 17., 2.6];
        assert!(!stop_access(player, car, booked, curb, |_| None, |_, _| true));
        for wrong in [[12., 16., 9.], [8., 16., 2.], [f32::NAN, 16., 2.]] {
            assert!(!stop_access(player, car, booked, curb, |_| Some(wrong), |_, _| true));
        }
        for blocked in [16., 17.] {
            assert!(!stop_access(player, car, booked, curb, Some, |_, b| b[1] != blocked));
        }
        assert!(!stop_access(player, [12., 17., 7.], booked, curb, Some, |_, _| true));
        assert!(!stop_access(player, [12., 0.9, 2.6], booked, curb, Some, |_, _| true));
        assert!(!stop_access(player, car, [28., 0., 2.], curb, Some, |_, _| true));
        assert!(stop_access(player, car, curb, curb, |_| unreachable!(), |_, _| true));
    }

    #[test]
    fn armored_pickup_is_local_and_waits_for_the_crew() {
        let site = [1., 5., 2.];
        let player = [12., 5., 2.];
        assert!(to_site(site, [16., 5., 2.]));
        assert!(!to_site(site, [16.1, 5., 2.]));
        assert!(!to_site(site, [1., 5., 8.]));
        assert!(!to_site([f32::NAN, 0., 0.], site));
        assert!(!can_evac(None, 5000, player, site, 0.0));
        assert!(!can_evac(Some(2000), 3499, player, site, 0.0));
        assert!(can_evac(Some(2000), 3500, player, site, 0.3));
        assert!(!can_evac(Some(2000), 3500, player, site, 1.0));
        assert!(!can_evac(Some(2000), 3500, [1., 5., 8.], site, 0.0));
        assert!(!can_evac(Some(2000), 3500, [14., 5., 2.], site, 0.0));
    }
    #[test]
    fn a_stalled_approach_is_measured_against_the_best_curb_distance() {
        // ShipFree 183606-153, 23:46:28–52 UTC. The approach oscillated
        // outside the 15 m stop until the old response timer expired.
        let mut watch = ApproachWatch::default();
        for (ms, left) in [(0, 28.), (3200, 22.), (5566, 20.), (7318, 19.)] {
            assert_eq!(watch.stalled(ms, left), 0);
        }
        assert_eq!(watch.stalled(11_028, 20.), 3710);
        assert!(!watch.retry(11_028, 3710));
        assert_eq!(watch.stalled(11_710, 21.), 4392);
        assert!(watch.retry(11_710, 4392));
        assert!(!watch.retry(12_000, 4682));
        watch.pause(10_000);
        assert_eq!(watch.stalled(22_000, 19.5), 4682);
        assert!(!watch.retry(22_000, 4682));
        assert_eq!(watch.stalled(23_000, 17.8), 0);
        assert!(!watch.retry(23_000, 0));
    }

    #[test]
    fn a_blocked_unit_can_stop_at_a_rechecked_local_road_only() {
        // Use the actual patient and curb. The lane is a reconstruction
        // at the measured 19 m, not a captured vehicle position.
        let patient = [-194.42, 1859.04, 2.78];
        let booked = [-191.16, 1856.62, 1.80];
        let truck = [-172.16, 1856.62, 2.43];
        let lane = [-176.16, 1856.62, 1.80];
        let can = |p| stop_access(patient, truck, booked, p, Some, |_, _| true);
        assert!(!to_site(truck, booked));
        assert_eq!(stalled_curb(patient, truck, booked, 0.7, |_| Some(lane), can), Some(lane));
        assert_eq!(stalled_curb(patient, truck, booked, 6., |_| panic!(), can), None);
        assert_eq!(stalled_curb(patient, truck, booked, 0., |_| None, can), None);
        assert_eq!(stalled_curb(patient, truck, booked, 0., |_| Some(lane), |_| false), None);
        let bridge = [lane[0], lane[1], 9.];
        assert_eq!(stalled_curb(patient, truck, booked, 0., |_| Some(bridge), can), None);
        assert_eq!(stalled_curb(patient, bridge, booked, 0., |_| panic!(), can), None);
        assert!(!stop_access(patient, truck, booked, lane, |_| Some(bridge), |_, _| true));
        assert!(!stop_access(patient, truck, booked, lane, Some, |_, b| b[0] < truck[0]));
        assert!(!stop_access(patient, [-166., 1856., 2.], booked, lane, Some, |_, _| true));
    }

    #[test]
    fn a_refused_medical_seat_retries_other_passenger_seats_only() {
        let mut watch = ApproachWatch::default();
        for expected in [1, 2, 0, 1] {
            assert_eq!(watch.passenger_seat(|_| true), Some(expected));
        }
        assert_eq!(watch.passenger_seat(|s| s == 1), Some(1));
        assert_eq!(watch.passenger_seat(|s| s == FRONT), None);
    }

    #[test]
    fn a_pickup_pin_is_specific_to_the_current_save_and_position() {
        let mut pin = Pickup { generation: 10, pos: [1., 5., 2.], rescue: true, landing: None };
        assert!(pin.current(10));
        assert!(!pin.current(11));
        pin.pos[1] = f32::NAN;
        assert!(!pin.current(10));
    }

    #[test]
    fn transport_rows_match_services() {
        for entry in rows() {
            assert!(is_ours(entry.key));
            assert!(detail(entry.key).is_some());
        }
        assert!(!is_ours(0x5254_0003));
    }
}
