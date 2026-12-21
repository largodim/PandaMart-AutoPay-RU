//! Private flights. The helicopter and its pilot belong to the maker thread.
//! A scripted flight path moves the aircraft with the passenger in its seat.

use super::{
    CREATE_PED, DOES_ENTITY_EXIST, FREEZE_ENTITY_POSITION, GET_ENTITY_COORDS, GET_ENTITY_MODEL, GET_INTERIOR_FROM_ENTITY, LOS_PROBE,
    REQUEST_COLLISION_AT_COORD, SET_ENTITY_AS_MISSION_ENTITY, SET_ENTITY_COORDS_NO_OFFSET, SET_ENTITY_ROTATION, SHAPE_RESULT, TASK_PIN, TASK_UNPIN,
    call, dims, lottest, mm3, place, read_u64, rides::Command, spawn_allowed, token_of, unplace, with_program,
};
use crate::modaddr::Addr;
use crate::shopprompt::{self, Source};
use larp_hle::settings::shop as menu;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

type Pos = [f32; 3];
type Entity = [u64; 2];
type Task = (usize, [u64; 4]);
const NONE: Entity = [0; 2];
const PED_TASK: u64 = 0x50c4_00f3_3d4a_0d55;

/// The same Task<Ped> as guards::make. The caller finishes it on the
/// maker thread with lottest::poll, even for a cancelled request.
///
/// # Safety
/// Called from the maker's script with its Native module and a loaded
/// ped model. Position is at the feet and heading is in degrees.
pub(super) unsafe fn start_driver(image: usize, native: usize, model: u64, pos: Pos, heading: f32) -> Option<Task> {
    if !spawn_allowed(image) || image + TASK_PIN == 0 || image + TASK_UNPIN == 0 {
        return None;
    }
    let token = token_of(native, PED_TASK)?;
    let q = place(pos);
    let cells = [model, q[0], q[1], u64::from(heading.to_radians().to_bits()), 0, 1, 0, 0, 0, 1, 0, 0, u64::from(token)];
    let mut holder = [0u64; 4];
    // SAFETY: CREATE_PED returns a Task<Ped> in the current program.
    // Pin before removing its Native frame, as in shopguards.
    let task = unsafe {
        with_program(image, native, || {
            let task = call(image + CREATE_PED, &cells)[0] as usize;
            if task != 0 {
                let pin: extern "win64" fn(*mut u64, u64) = std::mem::transmute(image + TASK_PIN);
                pin(holder.as_mut_ptr(), task as u64);
            }
            task
        })
    }?;
    let header = read_u64(task)? as usize;
    (holder[0] as u32 != 0 && (native..native + 0x400_0000).contains(&header)).then_some((task, holder))
}

// These signatures are shared with the lot, guards, and photo shoots.
const REQUEST_MODEL: Addr = Addr(0x446_1060);
const MODEL_LOADED: Addr = Addr(0x446_95e0);
const MODEL_RELEASE: Addr = Addr(0x446_0770);
// While the helicopter is high above a marker, the city can be drawn
// without its ground collision. Stream the target as the photo survey does.
const STREAM_AT: Addr = Addr(0x446_a220);
const CLEAR_STREAM: Addr = Addr(0x445_c750);
const ENGINE_ON: Addr = Addr(0x4a9_3160);
const ON_GROUND: Addr = Addr(0x4a9_4020);
const INTO_VEHICLE: Addr = Addr(0x4bf_8ea0);
const IN_VEHICLE: Addr = Addr(0x4bf_5fa0);
const IN_ANY: Addr = Addr(0x4bf_5e90);
const PED_IN_SEAT: Addr = Addr(0x4a8_5110);
const FREE_SEAT: Addr = Addr(0x4a8_a720);
const LEAVE: Addr = Addr(0x44c_7440);
const BLOCK_EVENTS: Addr = Addr(0x4bd_5cb0);
const PILOT_RELEASE: Addr = Addr(0x3c1_2f70);
const VEHICLE_RELEASE: Addr = Addr(0x3c1_3060);
const DELETE_PED: Addr = Addr(0x4bc_9280);
const DELETE_VEHICLE: Addr = Addr(0x4a8_0530);
const PASSENGERS: Addr = Addr(0x4a8_4370);
const GROUND_Z: Addr = Addr(0x3e8_5910);
const WATER_HEIGHT: Addr = Addr(0x4a8_79a0);
const DEAD: Addr = Addr(0x4bd_0030);
const CUTSCENE: Addr = Addr(0x4bf_56c0);
const SWITCHING: Addr = Addr(0x445_fe00);
const DRIVER_SEAT: u64 = u32::MAX as u64;
const AIRCRAFT: &str = "swift";
// The uniformed model already used by the ship's crew.
const PILOT: &str = "s_m_x_aa_yachtcaptainmid_00";

static FLIGHT: Mutex<Option<Flight>> = Mutex::new(None);
static AIR_PIN: Mutex<Option<super::rides::Pickup>> = Mutex::new(None);

pub(crate) fn pickup_marker() -> Option<(Pos, bool)> {
    super::rides::Pickup::snapshot(&AIR_PIN).map(|p| (p.pos, p.rescue))
}

pub(super) fn landing_marker() -> Option<Pos> {
    super::rides::Pickup::snapshot(&AIR_PIN).and_then(|p| p.landing)
}

pub(super) fn is_mod_actor(ped: Entity) -> bool {
    super::staff::protected_by(&FLIGHT, |flight| flight.as_ref().is_some_and(|f| f.pilot == ped))
}

static ACTIVE: AtomicBool = AtomicBool::new(false);
pub(super) fn active() -> bool {
    ACTIVE.load(Ordering::Acquire)
}

// Missing optional natives resolve to zero. In particular a missing water,
// motion or boarding query must not be mistaken for a clear landing site.
fn available(image: usize) -> bool {
    [
        TASK_PIN,
        TASK_UNPIN,
        super::THREAD_ID,
        super::GET_SAFE_COORD_FOR_PED,
        CREATE_PED,
        DOES_ENTITY_EXIST,
        GET_ENTITY_MODEL,
        GET_ENTITY_COORDS,
        GET_INTERIOR_FROM_ENTITY,
        FREEZE_ENTITY_POSITION,
        SET_ENTITY_AS_MISSION_ENTITY,
        SET_ENTITY_COORDS_NO_OFFSET,
        SET_ENTITY_ROTATION,
        REQUEST_COLLISION_AT_COORD,
        STREAM_AT,
        CLEAR_STREAM,
        LOS_PROBE,
        SHAPE_RESULT,
        GROUND_Z,
        WATER_HEIGHT,
        DEAD,
        IN_VEHICLE,
        IN_ANY,
        PED_IN_SEAT,
        FREE_SEAT,
        PASSENGERS,
        INTO_VEHICLE,
        LEAVE,
        ENGINE_ON,
        ON_GROUND,
        BLOCK_EVENTS,
        REQUEST_MODEL,
        MODEL_LOADED,
        MODEL_RELEASE,
        PILOT_RELEASE,
        VEHICLE_RELEASE,
        DELETE_PED,
        DELETE_VEHICLE,
        CUTSCENE,
        SWITCHING,
    ]
    .into_iter()
    .all(|key| image + key != 0)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    SearchPickup,
    Aircraft,
    Pilot,
    Seat,
    Reposition,
    Approach,
    Waiting,
    Boarding,
    Climb,
    Cruise,
    SearchLanding,
    LineUp,
    Descent,
    Exit,
}

struct Flight {
    rescue: bool,
    rescue_touchdown: Option<u64>,
    generation: u64,
    client: Entity,
    target: Pos,
    // A blocked approach changes the candidate, never the search centre.
    origin: Pos,
    pad_retry: u64,
    pickup_focus: Option<Pos>,
    pickup: Pos,
    phase: Phase,
    since: u64,
    last: u64,
    next: u64,
    trial: usize,
    task: Option<Task>,
    heli: Entity,
    pilot: Entity,
    pos: Pos,
    heading: f32,
    skid: f32,
    rotor: f32,
    speed: f32,
    altitude: f32,
    landing: Pos,
    parachute: Parachute,
    cancelled: bool,
    returning: bool,
    stream_focus: Option<Pos>,
    models: bool,
    owner: u32,
}

impl Flight {
    fn new(me: Entity, from: Pos, to: Pos, now: u64) -> Self {
        Self {
            rescue: false,
            rescue_touchdown: None,
            generation: crate::modsave::generation(),
            client: me,
            // Map pins can include a missing-ground sentinel. Never ask
            // the streamer for collision at the sentinel's altitude.
            target: [to[0], to[1], to[2].clamp(0.0, 400.0)],
            origin: from,
            pad_retry: now,
            pickup_focus: None,
            pickup: from,
            phase: Phase::SearchPickup,
            since: now,
            last: now,
            next: now,
            trial: 0,
            task: None,
            heli: NONE,
            pilot: NONE,
            pos: from,
            heading: heading(from, to),
            skid: 0.0,
            rotor: 0.0,
            speed: 0.0,
            altitude: cruise_z(from, to),
            landing: from,
            parachute: Parachute::Checking,
            cancelled: false,
            returning: false,
            stream_focus: None,
            models: false,
            owner: 0,
        }
    }

    fn marker(&self) -> Option<super::rides::Pickup> {
        if self.cancelled || self.returning || !matches!(self.phase,
            Phase::Aircraft | Phase::Pilot | Phase::Seat | Phase::Reposition | Phase::Approach | Phase::Waiting)
        {
            return None;
        }
        let far = matches!(self.phase, Phase::Reposition | Phase::Approach)
            && self.pickup.iter().all(|n| n.is_finite()) && distance(self.origin, self.pickup) > 25.;
        Some(super::rides::Pickup {
            generation: self.generation, rescue: self.rescue,
            pos: if self.heli == NONE { self.pickup } else { self.pos },
            landing: far.then_some(self.pickup),
        })
    }

    fn change(&mut self, phase: Phase, now: u64) {
        tracing::info!("air: {:?} to {phase:?} after {} ms at {:?}", self.phase, now.saturating_sub(self.since), self.pos);
        self.phase = phase;
        self.since = now;
        self.next = now;
        self.speed = 0.0;
    }

    fn retry_pickup(&mut self, now: u64) {
        // Keep the aircraft, its pilot and the next untried ring. A failed
        // final check is not a new order and must not duplicate a helicopter.
        self.pad_retry = now + 2000;
        self.change(Phase::SearchPickup, now);
        menu::status("Pickup area blocked. Looking for another landing spot.");
    }

    fn course(&self) -> Pos {
        if self.returning { self.pickup } else { self.target }
    }

    fn abort(&mut self, now: u64) {
        if self.cancelled {
            return;
        }
        self.cancelled = true;
        match self.phase {
            Phase::Climb | Phase::Cruise | Phase::SearchLanding | Phase::LineUp | Phase::Descent => {
                self.returning = true;
                self.trial = 0;
                self.change(Phase::Climb, now);
                menu::status("Flight cancelled. Returning to the pickup point.");
            }
            Phase::Exit => {}
            _ => menu::status("Helicopter pickup cancelled."),
        }
    }
}

fn distance(a: Pos, b: Pos) -> f32 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

fn heading(a: Pos, b: Pos) -> f32 {
    (a[0] - b[0]).atan2(b[1] - a[1])
}

fn cruise_z(a: Pos, b: Pos) -> f32 {
    // Map markers often carry no useful ground height. The actual touchdown
    // height comes from streamed collision only, after the aircraft arrives.
    300.0f32.max(a[2] + 120.0).max(b[2].clamp(0.0, 400.0) + 100.0)
}

fn valid_route(a: Pos, b: Pos) -> bool {
    a.into_iter().chain(b).all(|v| v.is_finite() && v.abs() <= 30_000.0)
        && (-10.0..=500.0).contains(&a[2])
        && (100.0..=25_000.0).contains(&distance(a, b))
}

/// Stop within the distance left. Limit each step after a hitch or pause.
fn advance(speed: &mut f32, left: f32, limit: f32, accel: f32, dt: f32) -> f32 {
    *speed = (*speed + accel * dt).min(limit).min((2.0 * accel * left).sqrt());
    (*speed * dt).min(left)
}

fn vertical(f: &mut Flight, z: f32, speed: f32, dt: f32) -> bool {
    let dz = z - f.pos[2];
    let d = advance(&mut f.speed, dz.abs(), speed, 6.0, dt);
    f.pos[2] += d.copysign(dz);
    d >= dz.abs()
}

fn horizontal(f: &mut Flight, to: Pos, limit: f32, dt: f32) -> bool {
    let left = distance(f.pos, to);
    if left <= 0.05 {
        f.pos[0] = to[0];
        f.pos[1] = to[1];
        return true;
    }
    let turn = (heading(f.pos, to) - f.heading + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
    f.heading += turn.clamp(-0.9 * dt, 0.9 * dt);
    if turn.abs() > 0.2 {
        return false;
    }
    let d = advance(&mut f.speed, left, limit, 8.0, dt);
    f.pos[0] += (to[0] - f.pos[0]) * (d / left);
    f.pos[1] += (to[1] - f.pos[1]) * (d / left);
    d >= left
}

// The surveyed pad is an optional first candidate. Keep all ordinary
// site checks (water, skids, rotor sweep, vehicles and approach).
fn island_candidate(origin: Pos, pickup: bool, purchased: bool) -> Option<Pos> {
    let pad = super::islandclear::PAD;
    let d = distance(origin, pad);
    let in_range = if pickup {
        distance(origin, crate::shopisland::SITE) <= crate::shopisland::RADIUS
            || super::islandclear::on_dock(origin)
            || d <= 55.0
    } else {
        d <= 55.0
    };
    (purchased && in_range).then_some(pad)
}

fn owned_pad(origin: Pos, pickup: bool) -> Option<Pos> {
    island_candidate(origin, pickup, crate::shopisland::has(crate::shopisland::HELIPAD))
}

fn candidate(origin: Pos, pickup: bool, i: usize) -> Pos {
    if i == 0 && !pickup {
        return origin;
    }
    let k = if pickup { i } else { i - 1 };
    let angle = k as f32 * 2.399_963_1;
    let radius = if pickup { 13.0 + 6.0 * (k / 8) as f32 } else { 14.0 + 12.0 * (k / 10) as f32 };
    [origin[0] + radius * angle.cos(), origin[1] + radius * angle.sin(), origin[2]]
}

// Preserve the original close search (centre, then ten points per ring).
// Farther out, sample in arcs of four so the game can stream the terrain
// around each arc before testing it. Return (pad to check, streaming focus).
const LOCAL_PROBES: usize = 71;

fn landing_probe(origin: Pos, trial: usize) -> (Pos, Pos) {
    if trial < LOCAL_PROBES {
        return (candidate(origin, false, trial), origin);
    }

    // Ring r has 4*r points, with 2*r*(r-1) points before it. Start at
    // r=4 (98 m), where the local search ended. Adjacent samples remain
    // about 38 m apart even on distant rings. Stagger alternate rings.
    let n = (trial - LOCAL_PROBES) as u128 + 24;
    let ring = (1 + (1 + 2 * n).isqrt()) / 2;
    let index = n - 2 * ring * (ring - 1);
    let radius = 24.0 * ring as f32 + 2.0;
    let step = std::f32::consts::TAU / (4 * ring) as f32;
    let at = |i: f32| {
        let angle = (i + 0.5 * (ring % 2) as f32) * step;
        let (sin, cos) = angle.sin_cos();
        [origin[0] + radius * cos, origin[1] + radius * sin, origin[2]]
    };
    (at(index as f32), at((index / 4 * 4) as f32 + 1.5))
}

// Twelve local rings reach 79 m. Continue with the same 98 m and
// larger arcs as the drop-off search. Never probe underneath the caller.
const PICKUP_LOCAL: usize = 12 * 8;
fn pickup_probe(origin: Pos, trial: usize) -> (Pos, Pos) {
    if trial < PICKUP_LOCAL {
        (candidate(origin, true, trial), origin)
    } else {
        landing_probe(origin, trial - PICKUP_LOCAL + LOCAL_PROBES)
    }
}

fn island_surface(at: Pos) -> bool {
    distance(at, super::islandclear::PAD) < 0.5 && crate::shopisland::has(crate::shopisland::HELIPAD)
}

unsafe fn focus_ground(image: usize, f: &mut Flight, at: Pos) {
    let q = place(at);
    // SAFETY: both calls use the same world position on the maker thread.
    unsafe {
        call(image + REQUEST_COLLISION_AT_COORD, &q);
        call(image + STREAM_AT, &[q[0], q[1], 0, 0]);
    }
    f.stream_focus = Some(at);
}

// As in shopphotos::ground and shopphotos::sight. A missing probe result
// must never be taken as permission to put the skids on the ground.
pub(super) unsafe fn ground(image: usize, p: Pos) -> Option<f32> {
    let (mut z, mut normal) = ([0u64; 4], [0u64; 4]);
    let q = place(p);
    // SAFETY: maker thread, outputs each have room for a whole vector.
    let ok = unsafe { call(image + GROUND_Z, &[q[0], q[1], z.as_mut_ptr() as u64, normal.as_mut_ptr() as u64])[0] & 0xff != 0 };
    let z = f32::from_bits(z[0] as u32);
    (ok && z.is_finite() && z > -10.0 && z < 550.0).then_some(z)
}

fn dry_exit(z: f32, floor: f32, water: Option<f32>) -> bool {
    (-0.12..=1.25).contains(&(z - floor)) && water.is_none_or(|w| w.is_finite() && w <= floor - 0.4)
}

/// Confirm the known home exit is still above dry ground with room for
/// the patient. A passing car, parked prop, failed ray or unloaded doorway
/// leaves the normal vehicle exit intact.
pub(super) unsafe fn handoff_clear(image: usize, [x, y, z]: Pos, patient: Entity) -> bool {
    if [GROUND_Z, WATER_HEIGHT, LOS_PROBE, SHAPE_RESULT].iter().any(|a| image + *a == 0) {
        return false;
    }
    // SAFETY: the ride validates the patient and the local exterior marker.
    unsafe {
        let Some(floor) = ground(image, [x, y, z + 1.5]) else { return false };
        let mut water = [0u64; 4];
        let q = place([x, y, floor + 1.0]);
        let wet = call(image + WATER_HEIGHT, &[q[0], q[1], water.as_mut_ptr() as u64])[0] & 255 != 0;
        if !dry_exit(z, floor, wet.then(|| f32::from_bits(water[0] as u32))) { return false; }
        [(0., 0.), (0.32, 0.), (-0.32, 0.), (0., 0.32), (0., -0.32)].into_iter().all(|(dx, dy)| {
            clear(image, [x + dx, y + dy, floor + 0.16],
                  [x + dx, y + dy, floor.max(z) + 2.0], patient)
        })
    }
}

/// Keep the result code so an unfinished probe can be distinguished from
/// an obstruction. Neither permits landing.
pub(super) unsafe fn probe(image: usize, a: Pos, b: Pos, ignore: Entity) -> Result<(), u32> {
    // SAFETY: same maker thread and coordinates as the caller's LOS test.
    match unsafe { probe_hit(image, a, b, ignore, 0) }? {
        None => Ok(()),
        Some(_) => Err(2),
    }
}

unsafe fn probe_hit(image: usize, a: Pos, b: Pos, ignore: Entity, options: u64) -> Result<Option<Pos>, u32> {
    unsafe { probe_against(image, a, b, ignore, 511, options) }
}

/// The rescue crew and passing traffic are not walls. During an assisted
/// road pickup only, test the map and fixed obstacles. Fail on unknowns.
pub(super) unsafe fn access_clear(image: usize, a: Pos, b: Pos, ignore: Entity) -> bool {
    matches!(unsafe { probe_against(image, a, b, ignore, 1 | 16, 0) }, Ok(None))
}

pub(super) unsafe fn probe_against(image: usize, a: Pos, b: Pos, ignore: Entity, mask: u64, options: u64) -> Result<Option<Pos>, u32> {
    let (a, b) = (place(a), place(b));
    let (mut hit, mut end, mut normal, mut entity) = ([0u64; 4], [0u64; 4], [0u64; 4], [0u64; 4]);
    // SAFETY: synchronous LOS probe, including its ignored two-cell entity.
    unsafe {
        let h = call(image + LOS_PROBE, &[a[0], a[1], b[0], b[1], mask, ignore[0], ignore[1], options])[0];
        let status = call(
            image + SHAPE_RESULT,
            &[h, hit.as_mut_ptr() as u64, end.as_mut_ptr() as u64, normal.as_mut_ptr() as u64, entity.as_mut_ptr() as u64, 0],
        )[0] as u32;
        if status != 2 { return Err(status); }
        Ok((hit[0] as u32 != 0).then(|| unplace(&end)))
    }
}

unsafe fn clear(image: usize, a: Pos, b: Pos, ignore: Entity) -> bool {
    // SAFETY: the caller supplies a live maker thread and probe coordinates.
    unsafe { probe(image, a, b, ignore) }.is_ok()
}

// Open airfields may lack both road and pedestrian nodes. Only accept low,
// flat ground with two complete rings of dry samples well beyond the rotor.
fn open_field(z: f32, mut dry_height: impl FnMut(f32, f32) -> Option<f32>) -> bool {
    (0.5..=5.0).contains(&z) && (0..8).all(|j| {
        let (s, c) = (j as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
        [11.0, 23.0].into_iter().all(|r| {
            dry_height(c * r, s * r).is_some_and(|h| (h - z).abs() <= 0.65)
        })
    })
}

// The ground native can return the soil below a spawned platform. Require
// physical support at the actual slab height, including all eight skid tests.
pub(super) unsafe fn pad_surface(image: usize, x: f32, y: f32) -> Option<f32> {
    // SAFETY: the survey has no aircraft to exclude.
    unsafe { slab_height(image, x, y, NONE) }
}

unsafe fn slab_height(image: usize, x: f32, y: f32, heli: Entity) -> Option<f32> {
    let z = super::islandclear::PAD[2];
    // SAFETY: same maker and ray options as the island survey. The landing
    // gear must not supply its own support during the last metre of flight.
    let p = unsafe { probe_hit(image, [x, y, z + 0.5], [x, y, z - 0.25], heli, 7) }.ok()??;
    ((p[2] - z).abs() <= 0.20).then_some(p[2])
}

fn supported_pad([x, y, z]: Pos, mut floor: impl FnMut(f32, f32) -> Option<f32>) -> bool {
    let mut supported = |u, v| floor(u, v).is_some_and(|h| (h - z).abs() <= 0.20);
    supported(x, y) && (0..8).all(|j| {
        let (s, c) = (j as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
        supported(x + c * 2.6, y + s * 2.6)
    })
}

unsafe fn pad(image: usize, f: &Flight, at: Pos, pickup: bool) -> Option<Pos> {
    let [x, y, base] = at;
    let mut water = [0u64; 4];
    let report = |why: std::fmt::Arguments<'_>| {
        if std::env::var("LARP_SHOP_WHERE").as_deref() == Ok("1") {
            tracing::info!("air: {:?} #{} at {at:.2?} radius {:.2}: {why}", f.phase, f.trial, f.rotor);
        }
    };
    let ray = |status: u32| if status == 2 { "hit" } else { "no result" };
    // SAFETY: the same streamed ground, water and sight queries as the
    // photo shoots. Check the skids, rotor disk and vertical approach.
    unsafe {
        // A distant alternative on a return trip can be on another level.
        // Require walking access there just as at a new destination.
        let local = distance(if pickup { f.origin } else { f.course() }, at) < 87.0;
        let known_floor = (pickup || f.returning) && local;
        let from_z = if local { (base + 45.0).min(f.altitude - 10.0) } else { f.altitude - 10.0 };
        let paid_pad = island_surface(at);
        let surface = |u, v, h| {
            if paid_pad { slab_height(image, u, v, f.heli) } else { ground(image, [u, v, h]) }
        };
        let Some(z) = surface(x, y, from_z) else {
            report(format_args!("no ground at centre"));
            return None;
        };
        if known_floor && (z - base).abs() > 3.0 {
            report(format_args!("wrong level, ground {z:.2}"));
            return None;
        }
        // Do not strand the passenger on a rooftop. At a waypoint there is
        // no known walking height. Prefer a path or road at the landing
        // level. Returns use the proven pickup level.
        if !known_floor && !paid_pad {
            let q = place([x, y, z + 0.5]);
            let mut walk = [0u64; 4];
            let ok = call(image + super::GET_SAFE_COORD_FOR_PED, &[q[0], q[1], 1, walk.as_mut_ptr() as u64, 0])[0] & 0xff != 0;
            let at = [x, y, z];
            // The road can be streamed before the pedestrian mesh.
            if !(ok && walkable(at, unplace(&walk))) && !super::rides::node(image, at).is_some_and(|(p, _)| near_road(at, p)) {
                if !open_field(z, |dx, dy| {
                    let p = [x + dx, y + dy, z + 4.0];
                    let h = ground(image, p)?;
                    let q = place(p);
                    let wet = call(image + WATER_HEIGHT, &[q[0], q[1], water.as_mut_ptr() as u64])[0] & 0xff != 0
                        && f32::from_bits(water[0] as u32) > h - 0.4;
                    (!wet).then_some(h)
                }) {
                    report(format_args!("no accessible path, road or open field at {z:.2}"));
                    return None;
                }
            }
        }
        let q = place([x, y, z + 4.0]);
        if call(image + WATER_HEIGHT, &[q[0], q[1], water.as_mut_ptr() as u64])[0] & 0xff != 0 && f32::from_bits(water[0] as u32) > z - 0.4 {
            report(format_args!("water {:.2}, ground {z:.2}", f32::from_bits(water[0] as u32)));
            return None;
        }
        if let Err(status) = probe(image, [x, y, z + 0.5], [x, y, f.altitude - 9.0], f.heli) {
            report(format_args!("centre approach {} (status {status})", ray(status)));
            return None;
        }
        for j in 0..8 {
            let (s, c) = (j as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
            let Some(floor) = surface(x + c * 2.6, y + s * 2.6, z + 4.0) else {
                report(format_args!("no ground under skid {j}"));
                return None;
            };
            if (floor - z).abs() > 0.4 {
                report(format_args!("uneven skid {j}, delta {:.2}", floor - z));
                return None;
            }
            let (u, v) = (x + c * f.rotor, y + s * f.rotor);
            if let Err(status) = probe(image, [x, y, z + 1.1], [u, v, z + 1.1], f.heli) {
                report(format_args!("radial {j} {} (status {status})", ray(status)));
                return None;
            }
            if let Err(status) = probe(image, [u, v, z + 1.5], [u, v, f.altitude - 9.0], f.heli) {
                report(format_args!("rotor approach {j} {} (status {status})", ray(status)));
                return None;
            }
        }
        let site = [x, y, z];
        match super::vehicle_within(image, site, f.rotor) {
            Some(false) => {
                report(format_args!("clear, ground {z:.2}"));
                Some(site)
            }
            blocked => {
                report(format_args!("{}", if blocked.is_some() { "vehicle nearby" } else { "vehicle check unavailable" }));
                None
            }
        }
    }
}

fn walkable(site: Pos, path: Pos) -> bool {
    distance(site, path) <= 8.0 && (site[2] - path[2]).abs() <= 1.5
}

fn near_road(site: Pos, road: Pos) -> bool {
    distance(site, road) <= 45.0 && (site[2] - road[2]).abs() <= 3.0
}

unsafe fn exists(image: usize, e: Entity) -> bool {
    // SAFETY: opaque handle checked before using the entity.
    e != NONE && unsafe { call(image + DOES_ENTITY_EXIST, &e)[0] & 0xff != 0 }
}

unsafe fn belongs(image: usize, e: Entity, model: &str) -> bool {
    // SAFETY: validate the handle before reading a possibly recycled model.
    unsafe { exists(image, e) && call(image + GET_ENTITY_MODEL, &e)[0] == mm3(model) }
}

unsafe fn aboard(image: usize, ped: Entity, heli: Entity) -> bool {
    // SAFETY: both entities are live on this script thread.
    unsafe { call(image + IN_VEHICLE, &[ped[0], ped[1], heli[0], heli[1], 0, 0, 0])[0] & 0xff != 0 }
}

unsafe fn position(image: usize, f: &Flight) {
    let h = f.heli;
    let q = place(f.pos);
    let pitch = if matches!(f.phase, Phase::Cruise | Phase::LineUp) { -(f.speed * 0.002).min(0.1) } else { 0.0 };
    let r = place([pitch, 0.0, f.heading]);
    // SAFETY: move the aircraft only. The title owns both seat attachments.
    unsafe {
        call(image + SET_ENTITY_COORDS_NO_OFFSET, &[h[0], h[1], q[0], q[1], 0, 0, 0, 0]);
        call(image + SET_ENTITY_ROTATION, &[h[0], h[1], r[0], r[1], 2, 1]);
    }
}

fn prompt(distance: f32, text: impl Into<String>) {
    shopprompt::offer(Source::Ride, Some((distance, text.into())));
}

unsafe fn free_models(image: usize, f: &mut Flight) {
    if f.models {
        // SAFETY: paired with the two requests at dispatch.
        unsafe {
            call(image + MODEL_RELEASE, &[mm3(AIRCRAFT)]);
            call(image + MODEL_RELEASE, &[mm3(PILOT)]);
        }
        f.models = false;
    }
}

unsafe fn release(image: usize, f: &mut Flight) {
    // SAFETY: release only the two entities made for this trip. Never
    // delete a vehicle from under a passenger or move the player manually.
    unsafe {
        free_models(image, f);
        let mut h = f.heli;
        let mut p = f.pilot;
        if belongs(image, h, AIRCRAFT) {
            // A pickup cancelled on approach must not drop a frozen
            // aircraft onto the street. Never remove a passenger's aircraft.
            let airborne_pickup = matches!(f.phase, Phase::SearchPickup | Phase::Aircraft | Phase::Pilot | Phase::Seat | Phase::Reposition | Phase::Approach);
            let seats = call(image + PASSENGERS, &h)[0] as i32;
            let empty = airborne_pickup
                && (1..=15).contains(&seats)
                && (0..seats).all(|seat| call(image + FREE_SEAT, &[h[0], h[1], seat as u64])[0] & 0xff != 0);
            let driver = call(image + PED_IN_SEAT, &[h[0], h[1], DRIVER_SEAT]);
            let driver = [driver[0], driver[1]];
            let our_driver = belongs(image, p, PILOT);
            if empty && (driver == NONE || driver == p && our_driver) && (!exists(image, f.client) || !aboard(image, f.client, h)) {
                if our_driver {
                    call(image + DELETE_PED, &[p.as_mut_ptr() as u64]);
                }
                call(image + DELETE_VEHICLE, &[h.as_mut_ptr() as u64]);
            }
            if belongs(image, f.heli, AIRCRAFT) {
                h = f.heli;
                call(image + FREEZE_ENTITY_POSITION, &[h[0], h[1], 0]);
                call(image + VEHICLE_RELEASE, &[h.as_mut_ptr() as u64]);
            }
        }
        if belongs(image, p, PILOT) {
            call(image + BLOCK_EVENTS, &[p[0], p[1], 0]);
            call(image + PILOT_RELEASE, &[p.as_mut_ptr() as u64]);
        }
    }
}

unsafe fn driver_in_seat(image: usize, f: &Flight) -> bool {
    // SAFETY: the flight's live aircraft, driver's seat as in the parking lot.
    unsafe {
        let v = call(image + PED_IN_SEAT, &[f.heli[0], f.heli[1], DRIVER_SEAT]);
        [v[0], v[1]] == f.pilot && belongs(image, f.pilot, PILOT) && call(image + DEAD, &[f.pilot[0], f.pilot[1], 1])[0] & 0xff == 0
    }
}

/// Show the distance and the map bearing as the aircraft arrives.
fn bearing(a: Pos, b: Pos) -> &'static str {
    let octant = (-heading(a, b) / std::f32::consts::FRAC_PI_4).round() as i32;
    ["N", "NE", "E", "SE", "S", "SW", "W", "NW"][octant.rem_euclid(8) as usize]
}

// Occupancy tests include our own Swift. Clear the old site vertically
// before testing alternatives, even when it was the only usable pad.
fn climbing_from_pickup(f: &mut Flight, dt: f32) -> bool {
    let hover = f.pickup[2] + 35.0;
    if f.pos[2] >= hover {
        return false;
    }
    if vertical(f, hover, 12.0, dt) {
        f.speed = 0.0;
    }
    true
}

// Give the island's individually streamed panels time to arrive. Do not
// reset this grace period on every unsuccessful probe.
fn wait_for_pad(f: &Flight, now: u64) -> bool {
    f.trial == 0 && now.saturating_sub(f.since) < 5500
}

unsafe fn search_pickup(image: usize, native: usize, f: &mut Flight, now: u64, dt: f32) -> Option<&'static str> {
    if now < f.next {
        return None;
    }
    // Platinum only checks the nearest ring. A distant landing area is
    // a poor substitute for an armored vehicle at the casualty's street.
    if f.rescue && (f.trial >= 8 || now.saturating_sub(f.since) >= 2500 || f.heli != NONE) {
        return Some("No clear landing zone. Armored pickup requested.");
    }
    f.next = now + if f.rescue { 12 } else { 60 };
    let key = mm3(AIRCRAFT);
    // SAFETY: the model must be streamed and have valid dimensions before
    // calculating the height of the skids and radius of the clear area.
    unsafe {
        if f.heli != NONE {
            if !belongs(image, f.heli, AIRCRAFT) || !driver_in_seat(image, f) || aboard(image, f.client, f.heli) {
                return Some("Helicopter pickup interrupted.");
            }
            if climbing_from_pickup(f, dt) {
                position(image, f);
                f.next = now;
                return None;
            }
        } else if f.rotor == 0.0 {
            // Only streaming the models has a timeout. A busy landing
            // area should not cancel a valid booking after 20 seconds.
            if call(image + MODEL_LOADED, &[key])[0] & 0xff == 0 || call(image + MODEL_LOADED, &[mm3(PILOT)])[0] & 0xff == 0 {
                return (now.saturating_sub(f.since) > 20_000).then_some("Helicopter models unavailable.");
            }
            let Some((lo, hi)) = dims(image, key) else { return Some("The helicopter is unavailable.") };
            f.skid = (-lo[2]).clamp(0.5, 3.0) + 0.08;
            f.rotor = (-lo[1]).max(hi[1]).max(-lo[0]).max(hi[0]).max(7.0) + 0.75;
        }
        let player = unplace(&call(image + GET_ENTITY_COORDS, &[f.client[0], f.client[1], 1]));
        let clearance = f.rotor.max(11.0);
        let preferred = if f.rescue { None } else { owned_pad(f.origin, true) };
        let use_pad = preferred.is_some() && now >= f.pad_retry;
        let spot = if let Some(p) = preferred.filter(|_| use_pad) {
            // If the owner called from the H, wait for them to step off it.
            if distance(player, p) < clearance {
                prompt(0.0, format!("Step {:.0} m away from the helipad centre", clearance.ceil()));
                f.next = now + 250;
                return None;
            }
            f.pad_retry = now + 2000;
            p
        } else {
            let (spot, focus) = pickup_probe(f.origin, f.trial);
            if f.trial >= PICKUP_LOCAL && f.pickup_focus != Some(focus) {
                // Keep the player's streaming focus. Request collision around
                // each arc instead of moving the world out from under them.
                call(image + REQUEST_COLLISION_AT_COORD, &place(focus));
                f.pickup_focus = Some(focus);
                f.next = now + 600;
                return None;
            }
            if f.trial % 8 == 0 {
                prompt(0.0, format!("Looking for a pickup spot within {:.0} m", distance(f.origin, spot)));
            }
            f.trial += 1;
            if distance(player, spot) < clearance {
                return None;
            }
            spot
        };
        call(image + REQUEST_COLLISION_AT_COORD, &place(spot));
        let Some(site) = pad(image, f, spot, true) else {
            if use_pad {
                if wait_for_pad(f, now) {
                    f.next = now + 350;
                    f.pad_retry = f.next;
                    prompt(0.0, "Waiting for the helipad to clear");
                    return None;
                }
                tracing::info!("air: helipad not clear, continuing pickup search");
            }
            return None;
        };
        f.pickup = site;
        if f.heli != NONE {
            f.change(Phase::Reposition, now);
            return None;
        }
        if !spawn_allowed(image) {
            return Some("The helicopter is unavailable. Try again later.");
        }
        f.pos = [site[0], site[1], site[2] + if f.rescue { 24.0 } else { 35.0 }];
        f.heading = heading(site, f.target);
        f.owner = call(image + super::THREAD_ID, &[])[0] as u32;
        f.task = lottest::start_vehicle(image, native, key, [site[0], site[1], f.pos[2], f.heading.to_degrees()]);
        if f.task.is_none() {
            return Some("The helicopter is unavailable.");
        }
        f.change(Phase::Aircraft, now);
    }
    None
}

unsafe fn finish_task(image: usize, native: usize, f: &mut Flight, now: u64) -> Option<&'static str> {
    let Some((task, holder)) = f.task.as_mut() else { return Some("The pickup is unavailable.") };
    // SAFETY: the pinned creation task belongs to this maker. lottest::poll
    // unpins on completion or timeout, even if the client cancelled.
    unsafe {
        let Some((e, status)) = lottest::poll(image, *task, holder, f.since, now) else {
            return (now.saturating_sub(f.since) > 31_000).then_some("The pickup did not respond.");
        };
        f.task = None;
        tracing::info!("air: {:?} task returned status {status}, handle {e:x?}", f.phase);
        if !belongs(image, e, if f.phase == Phase::Aircraft { AIRCRAFT } else { PILOT }) {
            return Some("The helicopter is unavailable.");
        }
        call(image + SET_ENTITY_AS_MISSION_ENTITY, &[e[0], e[1], 1, 1]);
        if f.phase == Phase::Aircraft {
            f.heli = e;
            if f.cancelled {
                return Some("Helicopter pickup cancelled.");
            }
            call(image + FREEZE_ENTITY_POSITION, &[e[0], e[1], 1]);
            call(image + ENGINE_ON, &[e[0], e[1], 1, 1, 0]);
            position(image, f);
            f.task = start_driver(image, native, mm3(PILOT), f.pickup, f.heading.to_degrees());
            if f.task.is_none() {
                return Some("No pilot is available.");
            }
            f.change(Phase::Pilot, now);
        } else {
            f.pilot = e;
            free_models(image, f);
            if f.cancelled {
                return Some("Helicopter pickup cancelled.");
            }
            if !belongs(image, f.heli, AIRCRAFT) || call(image + FREE_SEAT, &[f.heli[0], f.heli[1], DRIVER_SEAT])[0] & 0xff == 0 {
                return Some("The helicopter is unavailable.");
            }
            call(image + BLOCK_EVENTS, &[e[0], e[1], 1]);
            call(image + INTO_VEHICLE, &[e[0], e[1], f.heli[0], f.heli[1], DRIVER_SEAT]);
            f.change(Phase::Seat, now);
        }
    }
    None
}

/// Recheck the skids' footprint after streaming and again near touchdown.
/// End the rays below the cabin to avoid counting its own occupants.
unsafe fn final_clear(image: usize, f: &Flight, at: Pos) -> bool {
    let [x, y, z] = at;
    let top = (f.pos[2] - f.skid - 0.2).min(z + 15.0);
    // SAFETY: the same static collision and dynamic-occupancy checks as pad.
    unsafe {
        if top > z + 0.7 {
            for [dx, dy] in [[0.0, 0.0], [-2.0, 0.0], [2.0, 0.0], [0.0, -2.0], [0.0, 2.0]] {
                if !clear(image, [x + dx, y + dy, z + 0.5], [x + dx, y + dy, top], f.heli) {
                    return false;
                }
            }
        }
        if island_surface(at) {
            return supported_pad(at, |u, v| slab_height(image, u, v, f.heli));
        }
        top <= z + 0.7 || ground(image, [x, y, top]).is_some_and(|h| (h - z).abs() <= 0.45)
    }
}

fn touchdown_ok(expected: Pos, actual: Pos, raised: bool) -> bool {
    if raised {
        distance(expected, actual) <= 0.5 && (expected[2] - actual[2]).abs() <= 0.20
    } else {
        walkable(expected, actual) && distance(expected, actual) <= 1.5
    }
}

fn go_around(f: &mut Flight, now: u64) {
    if f.phase == Phase::Approach {
        f.retry_pickup(now);
    } else {
        f.change(Phase::Climb, now);
        menu::status("Landing area blocked. Looking for another spot.");
    }
}

unsafe fn descend(image: usize, f: &mut Flight, now: u64, dt: f32) -> Option<&'static str> {
    let pickup = f.phase == Phase::Approach;
    let site = if pickup { f.pickup } else { f.landing };
    let h = f.heli;
    let left = f.pos[2] - site[2] - f.skid;
    // SAFETY: the current flight's validated vehicle. Touchdown is the only
    // place we ask the game to settle the aircraft on its landing gear.
    unsafe {
        if now >= f.next {
            f.next = now + 250;
            call(image + REQUEST_COLLISION_AT_COORD, &place(site));
            if left < 40.0 && !final_clear(image, f, site) {
                go_around(f, now);
                return None;
            }
        }
        let fast = pickup && f.rescue;
        if fast && left <= 8.0 && super::rescue::deploy(f.pos, site, f.heading, now) {
            position(image, f);
            return None;
        }
        let limit = if fast { (left * 1.8).clamp(1.7, 15.0) }
            else { (left * 0.65).clamp(1.1, if pickup { 7.0 } else { 17.0 }) };
        let landed = vertical(f, site[2] + f.skid, limit, dt);
        position(image, f);
        if landed {
            let raised = island_surface(site);
            if raised {
                // The normal ground snap can settle on the soil underneath.
                // Validate the actual footprint even between timed probes.
                if !final_clear(image, f, site) {
                    go_around(f, now);
                    return None;
                }
            } else {
                call(image + ON_GROUND, &[h[0], h[1], 0, 0, 0]);
            }
            // The route is predictive. Confirm the actual aircraft reached
            // the site before cutting power or asking the passenger to exit.
            let actual = unplace(&call(image + GET_ENTITY_COORDS, &[h[0], h[1], 1]));
            if !touchdown_ok(f.pos, actual, raised) {
                if pickup || raised {
                    go_around(f, now);
                    return None;
                }
                prompt(0.0, "Waiting for the helicopter to settle.");
                return None;
            }
            call(image + ENGINE_ON, &[h[0], h[1], 0, 1, 1]);
            if pickup {
                f.trial = 0;
                if f.rescue { f.rescue_touchdown = Some(now); }
                f.change(Phase::Waiting, now);
                menu::status(if f.rescue { "PandaMed   Your flight is ready. Boarding now." } else { "Your helicopter has landed. Hold Y within 15 m to board." });
            } else {
                let [m, n] = f.client;
                f.change(Phase::Exit, now);
                call(image + LEAVE, &[m, n, 0, 0]);
                menu::status(if f.returning { "Back at the pickup point." } else { "The helicopter has landed." });
            }
        }
    }
    None
}

// A grant is asynchronous. Only a positive inventory count confirms it,
// and a slow response must never cause a second request on this flight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Parachute {
    Checking,
    Requested,
    Carried,
    Issued,
    Unconfirmed,
}

impl Parachute {
    fn pending(self) -> bool {
        matches!(self, Self::Checking | Self::Requested)
    }

    fn check(&mut self, count: Option<i64>, expired: bool, give: impl FnOnce() -> bool) {
        if !self.pending() {
            return;
        }
        if count.is_some_and(|n| n > 0) {
            *self = if *self == Self::Requested { Self::Issued } else { Self::Carried };
        } else if expired {
            *self = Self::Unconfirmed;
        } else if *self == Self::Checking && count == Some(0) {
            *self = if give() { Self::Requested } else { Self::Unconfirmed };
        }
    }
}

unsafe fn check_parachute(image: usize, f: &mut Flight, now: u64) {
    if !f.parachute.pending() || now < f.next {
        return;
    }
    f.next = now + 125;
    let before = f.parachute;
    // SAFETY: confirmed passenger, on the script thread. Only the player's
    // loaded inventory is eligible. Use the title's default item placement.
    unsafe {
        let inventory = call(image + crate::shop::INVENTORY_ID_FROM_PED, &f.client)[0] as u32;
        let item = crate::shopmoney::PARACHUTE;
        let count = crate::shopmoney::inventory_ready(image, inventory)
            .then(|| crate::shopbag::carried(image, inventory, item));
        f.parachute.check(count, now.saturating_sub(f.since) >= 5000, || {
            if !crate::shopmoney::parachute_ready(image) {
                return false;
            }
            let add = crate::shop::add_struct_default(item, 1, crate::shopmoney::INCOME_KEY);
            let request = call(image + crate::shop::ADD_REQUEST, &[u64::from(inventory), add as u64])[0] as u32;
            tracing::info!("air: parachute request {request:#x} for {inventory:#x}");
            request != 0
        });
        if before != f.parachute {
            tracing::info!("air: parachute {:?}, carried {count:?}", f.parachute);
        }
    }
}

// Allow walking time for pickups beyond the original 150 m boundary.
fn pickup_expired(initial: f32, remaining: f32, elapsed: u64) -> bool {
    remaining > initial + 150.0 || elapsed > 120_000 + (initial * 1000.0) as u64
}

// Hold from outside the rotor disk. The first open pickup is 13 m away.
fn can_board(from: Pos, site: Pos) -> bool {
    distance(from, site) <= 15.0 && (from[2] - site[2]).abs() < 3.0
}

unsafe fn board(image: usize, f: &mut Flight, now: u64, my_pos: Pos, aboard_now: bool) -> Option<&'static str> {
    let [m, n] = f.client;
    let h = f.heli;
    let d = distance(my_pos, f.pickup);
    let elapsed = now.saturating_sub(f.since);
    // SAFETY: only after touchdown and the player's hold. Recheck the pilot,
    // seat and player before seating them, without pathing under a rotor.
    unsafe {
        if aboard_now {
            if !driver_in_seat(image, f) {
                return Some("The pilot is no longer at the controls.");
            }
            // Manual entry can skip the Hold Y transition.
            if f.rescue { super::rescue::onboard(); }
            if f.phase == Phase::Waiting {
                f.change(Phase::Boarding, now);
            }
            check_parachute(image, f, now);
            if now.saturating_sub(f.since) >= 1200 && !f.parachute.pending() {
                call(image + ENGINE_ON, &[h[0], h[1], 1, 1, 0]);
                f.pos = unplace(&call(image + GET_ENTITY_COORDS, &[h[0], h[1], 1]));
                f.change(Phase::Climb, now);
                menu::status(match f.parachute {
                    Parachute::Issued => "Parachute provided. Cancel the flight to return to the pickup point.",
                    Parachute::Carried => "Taking off. Cancel the flight to return to the pickup point.",
                    _ => "Parachute unconfirmed. Stay aboard until landing.",
                });
            }
        } else if pickup_expired(distance(f.origin, f.pickup), d, elapsed) {
            return Some("The helicopter pickup expired.");
        } else if f.phase == Phase::Waiting {
            if f.rescue && f.rescue_touchdown.is_none_or(|at| now.saturating_sub(at) > 6500) {
                return Some("Unable to board. Armored pickup requested.");
            }
            if can_board(my_pos, f.pickup) {
                prompt(d, if f.rescue { "PandaMed   Evacuating to your main home" } else { "Hold Y   Board the helicopter" });
                if (f.rescue || shopprompt::pressed(Source::Ride))
                    && (!f.rescue || call(image + GET_INTERIOR_FROM_ENTITY, &f.client)[0] as u32 == 0)
                    && driver_in_seat(image, f)
                    && call(image + FREE_SEAT, &[h[0], h[1], 0])[0] & 0xff != 0
                    && call(image + IN_ANY, &[m, n, 0, 0, 0])[0] & 0xff == 0
                {
                    if f.rescue { super::rescue::seating(now); }
                    call(image + INTO_VEHICLE, &[m, n, h[0], h[1], 0]);
                    f.change(Phase::Boarding, now);
                }
            } else {
                prompt(d, format!("Helicopter · {} · {d:.0} m", bearing(my_pos, f.pickup)));
            }
        } else if elapsed > 3000 {
            f.change(Phase::Waiting, now);
            menu::status(if f.rescue { "PandaMed   Retrying your seat." } else { "The seat was not available. Hold Y to try again." });
        }
    }
    None
}

// Extending the landing search also extends the horizontal approach.
// Use the same forward and rotor clearance rays as on the main flight.
unsafe fn path_blocked(image: usize, f: &Flight, course: Pos, left: f32) -> bool {
    let t = (100.0 / left).min(1.0);
    let ahead = [f.pos[0] + (course[0] - f.pos[0]) * t, f.pos[1] + (course[1] - f.pos[1]) * t, f.pos[2]];
    let dx = (course[0] - f.pos[0]) / left;
    let dy = (course[1] - f.pos[1]) / left;
    [0.0, -f.rotor, f.rotor].into_iter().any(|side| {
        let offset = |p: Pos| [p[0] - side * dy, p[1] + side * dx, p[2] - 4.0];
        // SAFETY: called in flight, checking only the next 100 m of the route.
        unsafe { !clear(image, offset(f.pos), offset(ahead), f.heli) }
    })
}

unsafe fn travel(image: usize, f: &mut Flight, now: u64, dt: f32) {
    let course = f.course();
    let left = distance(f.pos, course);
    // SAFETY: currents are finite and the aircraft is still occupied. Probe
    // ahead in cruise. A blocked route climbs before making forward progress.
    unsafe {
        match f.phase {
            Phase::Climb => {
                if vertical(f, f.altitude, 18.0, dt) {
                    // After an obstructed descent, continue the same search.
                    // Takeoff and a cancelled trip both start with zero trials.
                    f.change(if f.trial == 0 { Phase::Cruise } else { Phase::SearchLanding }, now);
                }
            }
            Phase::Cruise => {
                if now >= f.next {
                    f.next = now + 240;
                    if left <= 400.0 {
                        call(image + REQUEST_COLLISION_AT_COORD, &place(course));
                    }
                    if left > 12.0 && path_blocked(image, f, course, left) {
                        if f.altitude < 600.0 {
                            f.altitude += 60.0;
                            f.change(Phase::Climb, now);
                        } else if !f.returning {
                            f.returning = true;
                            f.trial = 0;
                            menu::status("Flight path blocked. Returning to the pickup point.");
                        } else {
                            f.target = [f.pos[0], f.pos[1], f.pickup[2]];
                            f.returning = false;
                            f.trial = 0;
                            f.change(Phase::SearchLanding, now);
                            menu::status("Route blocked. Looking for a place to land.");
                        }
                        return;
                    }
                    let destination = if f.returning { "Pickup point" } else if f.rescue { "PandaMed   Main home" } else { "Waypoint" };
                    prompt(0.0, format!("{destination} · {left:.0} m"));
                }
                if horizontal(f, course, 58.0, dt) {
                    f.change(Phase::SearchLanding, now);
                    menu::status("Looking for a clear landing area.");
                }
            }
            Phase::SearchLanding => {
                if now < f.next {
                    return;
                }
                let (spot, focus) = if !f.returning && f.trial == 0 {
                    owned_pad(course, false).map(|p| (p, p)).unwrap_or_else(|| landing_probe(course, f.trial))
                } else { landing_probe(course, f.trial) };
                let radius = distance(course, spot);
                prompt(0.0, format!("Looking for a landing spot within {radius:.0} m"));
                if f.stream_focus != Some(focus) {
                    let initial = f.stream_focus.is_none();
                    focus_ground(image, f, focus);
                    f.next = now + if initial { 2500 } else { 600 };
                    if f.trial == LOCAL_PROBES {
                        menu::status("No clear spot nearby. Widening the landing search.");
                    }
                    tracing::info!("air: streaming landing search at {focus:.1?}, radius {radius:.0} m, trial {}", f.trial);
                    return;
                }
                // Only advance after probing. A go-around resumes at the
                // next point, while an explicit cancellation starts at pickup.
                f.next = now + 90;
                call(image + REQUEST_COLLISION_AT_COORD, &place(spot));
                let result = pad(image, f, spot, false);
                if result.is_none() && wait_for_pad(f, now) && island_surface(spot) {
                    f.next = now + 350;
                    return;
                }
                f.trial += 1;
                if let Some(site) = result {
                    f.landing = site;
                    focus_ground(image, f, site);
                    f.change(Phase::LineUp, now);
                    menu::status(format!(
                        "Landing {:.0} m from {}.",
                        distance(course, site),
                        if f.returning { "the pickup point" } else if f.rescue { "your main home" } else { "the waypoint" }
                    ));
                }
                return;
            }
            Phase::LineUp => {
                let site = f.landing;
                let remaining = distance(f.pos, site);
                if now >= f.next {
                    f.next = now + 240;
                    if remaining > 12.0 && path_blocked(image, f, site, remaining) {
                        f.change(Phase::SearchLanding, now);
                        menu::status("Approach blocked. Looking for another spot.");
                        return;
                    }
                }
                if horizontal(f, site, 15.0, dt) {
                    f.change(Phase::Descent, now);
                }
            }
            _ => return,
        }
        position(image, f);
    }
}

unsafe fn step(image: usize, native: usize, f: &mut Flight, now: u64) -> Option<&'static str> {
    let dt = (now.saturating_sub(f.last) as f32 * 0.001).min(0.15);
    f.last = now;
    // SAFETY: all work including creation and polling runs only on the
    // rooms' maker thread, with the player's live handle.
    unsafe {
        if f.task.is_some() {
            return finish_task(image, native, f, now);
        }
        if f.rescue && matches!(f.phase, Phase::SearchPickup | Phase::Seat | Phase::Reposition | Phase::Approach | Phase::Waiting)
            && !super::rescue::awaiting_air() {
            return Some("PandaMed pickup ended.");
        }
        if f.cancelled && !f.returning && matches!(f.phase, Phase::SearchPickup | Phase::Seat | Phase::Reposition | Phase::Approach | Phase::Waiting | Phase::Boarding) {
            return Some("Helicopter pickup cancelled.");
        }
        if f.phase == Phase::SearchPickup {
            return search_pickup(image, native, f, now, dt);
        }
        if !belongs(image, f.heli, AIRCRAFT) {
            return Some("Helicopter service ended.");
        }
        let aboard_now = aboard(image, f.client, f.heli);
        if f.rescue && aboard_now && !f.cancelled && !f.returning
            && matches!(f.phase, Phase::Climb | Phase::Cruise | Phase::SearchLanding | Phase::LineUp | Phase::Descent | Phase::Exit)
        {
            super::rescue::transit_aid(image, f.client);
        }
        let my_pos = unplace(&call(image + GET_ENTITY_COORDS, &[f.client[0], f.client[1], 1]));
        let elapsed = now.saturating_sub(f.since);
        match f.phase {
            Phase::Seat => {
                if driver_in_seat(image, f) {
                    if f.rescue {
                        let seats = call(image + PASSENGERS, &f.heli)[0] as i32;
                        tracing::info!("PandaMed: {AIRCRAFT} passenger capacity {seats}, excluding pilot");
                    }
                    f.change(Phase::Approach, now);
                    menu::status(if f.rescue { "PandaMed   Armed medics inbound." } else { "Your helicopter is coming in to land." });
                } else if elapsed > 5000 {
                    return Some("The pilot could not board.");
                }
            }
            Phase::Reposition => {
                if aboard_now || !driver_in_seat(image, f) {
                    return Some("Helicopter pickup interrupted.");
                }
                let site = f.pickup;
                let left = distance(f.pos, site);
                let height = (site[2] + 35.0).max(f.pos[2]);
                if f.pos[2] < height {
                    if vertical(f, height, 12.0, dt) {
                        f.speed = 0.0;
                    }
                } else {
                    if now >= f.next && left > 0.05 {
                        f.next = now + 240;
                        if path_blocked(image, f, site, left) {
                            f.retry_pickup(now);
                            return None;
                        }
                    }
                    if horizontal(f, site, 15.0, dt) {
                        f.change(Phase::Approach, now);
                    }
                }
                position(image, f);
            }
            Phase::Approach => {
                let d = distance(my_pos, f.pickup);
                if f.rescue && (elapsed > 11000 || d > 18.0) { return Some("Landing blocked. Armored pickup requested."); }
                if d < f.rotor.max(11.0) && !aboard_now {
                    prompt(d, "Step away from the landing area");
                    f.speed = 0.0;
                    f.next = now;
                    return None;
                }
                prompt(d, format!("Helicopter landing · {} · {d:.0} m", bearing(my_pos, f.pickup)));
                return descend(image, f, now, dt);
            }
            Phase::Waiting | Phase::Boarding => return board(image, f, now, my_pos, aboard_now),
            Phase::Exit => {
                if !aboard_now || elapsed > 12_000 {
                    if f.rescue && !aboard_now && !f.cancelled && !f.returning {
                        super::rescue::handoff_health(image, f.client);
                    }
                    return Some(if f.returning { "Back at the pickup point." } else { "Flight complete." });
                }
                if elapsed > 3500 {
                    prompt(0.0, "Landed. Press Y to get out.");
                }
            }
            Phase::Climb | Phase::Cruise | Phase::SearchLanding | Phase::LineUp | Phase::Descent => {
                if !aboard_now {
                    return Some("You left the helicopter.");
                }
                if !f.returning && !driver_in_seat(image, f) {
                    f.abort(now);
                }
                if matches!(f.phase, Phase::LineUp | Phase::Descent) && f.stream_focus.is_none() {
                    // A cutscene or pause released the landing focus.
                    let site = f.landing;
                    focus_ground(image, f, site);
                }
                if f.phase == Phase::Descent {
                    return descend(image, f, now, dt);
                }
                travel(image, f, now, dt);
            }
            _ => return Some("Helicopter unavailable."),
        }
    }
    None
}

/// # Safety
/// Only on the current maker thread inside the script hook, with a live
/// player and the Native module from that thread.
pub(super) unsafe fn tick(image: usize, native: usize, me: Entity, now: u64, command: Option<Command>) {
    if !active() && command.is_none() {
        return;
    }
    let mut flight = FLIGHT.lock().unwrap_or_else(|e| e.into_inner());
    if flight.as_ref().is_some_and(|f| f.generation != crate::modsave::generation()) {
        // Never use stale script handles or native task pointers across loads.
        if flight.as_ref().is_some_and(|f| f.stream_focus.is_some()) && image + CLEAR_STREAM != 0 {
            // SAFETY: releases our global stream request, no entity arguments.
            unsafe { call(image + CLEAR_STREAM, &[]) };
        }
        *flight = None;
        *AIR_PIN.lock().unwrap_or_else(|e| e.into_inner()) = None;
        ACTIVE.store(false, Ordering::Release);
        shopprompt::offer(Source::Ride, None);
    }
    // SAFETY: this caller owns the maker's execution and current title handles.
    unsafe {
        match command {
            Some(Command::Start(to) | Command::Rescue(to)) if flight.is_none() => {
                if !crate::modsave::ready() || !available(image) {
                    menu::status("Helicopter service unavailable.");
                    return;
                }
                let from = unplace(&call(image + GET_ENTITY_COORDS, &[me[0], me[1], 1]));
                if !valid_route(from, to) {
                    menu::status("Set a waypoint at least 100 m away.");
                    return;
                }
                if call(image + GET_INTERIOR_FROM_ENTITY, &me)[0] as u32 != 0 || call(image + IN_ANY, &[me[0], me[1], 0, 0, 0])[0] & 0xff != 0 {
                    menu::status("Go outside on foot to call the helicopter.");
                    return;
                }
                let mut f = Flight::new(me, from, to, now);
                f.rescue = matches!(command, Some(Command::Rescue(_)));
                call(image + REQUEST_MODEL, &[mm3(AIRCRAFT)]);
                call(image + REQUEST_MODEL, &[mm3(PILOT)]);
                f.models = true;
                *flight = Some(f);
                ACTIVE.store(true, Ordering::Release);
                menu::status(if matches!(command, Some(Command::Rescue(_))) { "PandaMed Platinum   Emergency team inbound." } else { "Looking for a clear helicopter pickup point." });
            }
            Some(Command::Cancel) => {
                if let Some(f) = flight.as_mut() {
                    if f.rescue { super::rescue::cancel(); }
                    f.abort(now);
                    *AIR_PIN.lock().unwrap_or_else(|e| e.into_inner()) = None;
                }
            }
            _ => {}
        }
        let Some(f) = flight.as_mut() else { return };
        if now.saturating_sub(f.last) < 8 {
            return;
        }
        if crate::shopclock::standing()
            || !crate::modsave::ready()
            || call(image + CUTSCENE, &[])[0] & 255 != 0
            || call(image + SWITCHING, &[])[0] & 255 != 0
        {
            if f.stream_focus.take().is_some() {
                call(image + CLEAR_STREAM, &[]);
            }
            f.since += now.saturating_sub(f.last);
            f.last = now;
            return;
        }
        let thread = call(image + super::THREAD_ID, &[])[0] as u32;
        let ended = if f.task.is_some() && f.owner != thread {
            // As in shopguards::poll, a new thread cannot unpin the previous
            // owner's task. Never dereference it after that owner ends.
            Some("Helicopter pickup interrupted.")
        } else if f.client != me || call(image + DEAD, &[me[0], me[1], 1])[0] & 0xff != 0 {
            if f.task.is_some() {
                f.cancelled = true;
                finish_task(image, native, f, now)
            } else {
                Some("Helicopter service ended.")
            }
        } else {
            step(image, native, f, now)
        };
        if (ended.is_some() || !matches!(f.phase, Phase::SearchLanding | Phase::LineUp | Phase::Descent))
            && f.stream_focus.take().is_some()
        {
            call(image + CLEAR_STREAM, &[]);
        }
        if let Some(reason) = ended {
            tracing::info!("air: {:?}: {reason}", f.phase);
            release(image, f);
            *flight = None;
            ACTIVE.store(false, Ordering::Release);
            shopprompt::offer(Source::Ride, None);
            menu::status(reason);
        }
        *AIR_PIN.lock().unwrap_or_else(|e| e.into_inner()) = flight.as_ref().and_then(Flight::marker);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emergency_exit_rejects_elevated_obstacles_drops_water_and_bad_samples() {
        assert!(dry_exit(2.06, 1.92, None));
        assert!(dry_exit(2.06, 2., Some(0.)));
        assert!(!dry_exit(2.06, 2.65, None));
        assert!(!dry_exit(2.06, 0.3, None));
        assert!(!dry_exit(2.06, 2., Some(1.98)));
        assert!(!dry_exit(2.06, 2., Some(f32::NAN)));
        assert!(!dry_exit(2.06, f32::NAN, None));
    }

    fn flight() -> Flight {
        Flight::new([1, 2], [0.0, 0.0, 2.0], [2500.0, -2200.0, 0.0], 0)
    }

    #[test]
    fn pickup_marker_tracks_verified_aircraft_and_retires_at_boarding() {
        let mut f = flight();
        assert!(f.marker().is_none());
        f.pickup = [27., 0., 2.];
        f.phase = Phase::Aircraft;
        assert_eq!(f.marker().unwrap().pos, f.pickup);
        f.phase = Phase::Approach;
        f.heli = [3, 4];
        f.pos = [27., 0., 15.];
        f.rescue = true;
        let pin = f.marker().unwrap();
        assert!(pin.rescue);
        assert_eq!(pin.pos, f.pos);
        assert_eq!(pin.landing, Some(f.pickup));
        f.pickup[0] = 24.;
        assert_eq!(f.marker().unwrap().landing, None);
        f.phase = Phase::Waiting;
        assert!(f.marker().is_some());
        f.cancelled = true;
        assert!(f.marker().is_none());
        f.cancelled = false;
        for phase in [Phase::Boarding, Phase::Climb, Phase::Cruise, Phase::Descent, Phase::Exit] {
            f.phase = phase;
            assert!(f.marker().is_none());
        }
    }

    #[test]
    fn a_parachute_is_given_only_once_and_confirmed_by_inventory() {
        assert_eq!(crate::shopmoney::PARACHUTE, 0x0287_4ce7);
        assert!(!crate::shopmoney::BAG_ITEMS.contains(&crate::shopmoney::PARACHUTE));
        let mut state = Parachute::Checking;
        for unknown in [None, Some(-1)] {
            state.check(unknown, false, || panic!("inventory is not ready"));
            assert!(state.pending());
        }
        state.check(Some(0), false, || true);
        assert_eq!(state, Parachute::Requested);
        state.check(Some(0), false, || panic!("duplicate request"));
        assert!(state.pending());
        state.check(Some(1), false, || panic!("already issued"));
        assert_eq!(state, Parachute::Issued);
        assert!(!state.pending());
    }

    #[test]
    fn existing_and_unconfirmed_parachutes_are_left_alone() {
        let mut owned = Parachute::Checking;
        owned.check(Some(1), false, || panic!("would replace the player's parachute"));
        assert_eq!(owned, Parachute::Carried);
        for accepted in [false, true] {
            let mut state = Parachute::Checking;
            state.check(Some(0), false, || accepted);
            state.check(Some(0), true, || panic!("no retry on timeout or rejection"));
            assert_eq!(state, Parachute::Unconfirmed);
        }
    }

    #[test]
    fn the_island_pad_requires_its_own_purchase_and_clear_pickup_space() {
        let site = crate::shopisland::SITE;
        let pad = super::super::islandclear::PAD;
        assert_eq!(island_candidate(site, false, false), None);
        assert_eq!(island_candidate(site, true, false), None);
        assert_eq!(island_candidate(site, true, true), Some(pad));
        // The player's current distance is checked on each approach.
        assert_eq!(island_candidate(pad, true, true), Some(pad));
        let pier = [-7665.0, -5699.0, 2.0];
        assert!(distance(pier, pad) > 55.0);
        assert_eq!(island_candidate(pier, true, true), Some(pad));
        assert_eq!(island_candidate(pier, true, false), None);
        assert_eq!(island_candidate([site[0] + 59., site[1], site[2]], true, true), Some(pad));
        assert_eq!(island_candidate(pad, false, true), Some(pad));
        assert_eq!(island_candidate([0.0; 3], false, true), None);
    }

    #[test]
    fn paid_touchdown_requires_centre_and_every_skid_sample() {
        let pad = super::super::islandclear::PAD;
        let mut samples = 0;
        assert!(supported_pad(pad, |_, _| {
            samples += 1;
            Some(pad[2])
        }));
        assert_eq!(samples, 9);
        for missing in 0..9 {
            let mut i = 0;
            assert!(!supported_pad(pad, |_, _| {
                i += 1;
                (i != missing + 1).then_some(pad[2])
            }));
        }
        let expected = [pad[0], pad[1], pad[2] + 1.2];
        let soil = [pad[0], pad[1], 2.3 + 1.2];
        assert!(touchdown_ok(expected, expected, true));
        assert!(!touchdown_ok(expected, soil, true));
        assert!(touchdown_ok(expected, soil, false));
        assert!(!touchdown_ok(expected, [pad[0] + 0.6, pad[1], expected[2]], true));
    }

    #[test]
    fn blocked_pickup_clears_its_own_pad_before_probing_again() {
        let mut f = flight();
        f.phase = Phase::Approach;
        f.heli = [1, 2];
        f.pilot = [3, 4];
        f.pos[2] += 3.0;
        go_around(&mut f, 1000);
        assert_eq!(f.phase, Phase::SearchPickup);
        let hover = f.pickup[2] + 35.0;
        for _ in 0..600 {
            if !climbing_from_pickup(&mut f, 1.0 / 60.0) {
                break;
            }
        }
        assert!((f.pos[2] - hover).abs() < 0.001);
        assert!(!climbing_from_pickup(&mut f, 0.1));
        assert_eq!((f.heli, f.pilot, f.trial), ([1, 2], [3, 4], 0));
        f.abort(8000);
        assert!(f.cancelled && !f.returning);
    }

    #[test]
    fn waiting_for_the_first_pad_has_a_deadline_and_preserves_the_next_trial() {
        let mut f = flight();
        f.change(Phase::SearchLanding, 1000);
        assert!(wait_for_pad(&f, 3500));
        assert!(!wait_for_pad(&f, 6500));
        f.trial = 1;
        assert!(!wait_for_pad(&f, 3500));
        f.phase = Phase::Descent;
        go_around(&mut f, 7000);
        assert_eq!((f.phase, f.trial), (Phase::Climb, 1));
    }

    #[test]
    fn landing_search_keeps_expanding_and_streams_each_arc() {
        let here = [-5552.098, -6568.8457, 0.0];
        for i in 0..71 {
            assert_eq!(landing_probe(here, i), (candidate(here, false, i), here));
        }
        let mut prev = 86.0;
        for i in 71..10_000 {
            let (spot, focus) = landing_probe(here, i);
            let radius = distance(here, spot);
            assert!(radius >= prev - 0.002 && radius <= prev + 24.002);
            assert!(distance(focus, spot) < 60.0);
            assert_eq!(focus, landing_probe(here, i - (i - 71) % 4).1);
            prev = radius;
        }
        assert!((distance(here, landing_probe(here, 71).0) - 98.0).abs() < 0.01);
        assert!(prev > 1500.0);
    }

    #[test]
    fn cancelling_a_distant_search_restarts_at_pickup() {
        let mut f = flight();
        f.phase = Phase::SearchLanding;
        f.trial = 560;
        f.abort(123);
        assert_eq!(f.phase, Phase::Climb);
        assert_eq!(f.course(), f.pickup);
        assert_eq!(landing_probe(f.course(), f.trial).0, f.pickup);
    }

    #[test]
    fn board_from_the_pickup_without_walking_under_the_rotor() {
        let pad = [13.0, 0.0, 3.3];
        assert!(can_board([0.0, 0.0, 4.3], pad));
        assert!(!can_board([-3.0, 0.0, 4.3], pad));
        assert!(!can_board([0.0, 0.0, 8.0], pad));
    }

    #[test]
    fn no_vertical_jump_at_departure_or_arrival() {
        let mut f = flight();
        let altitude = f.altitude;
        for (to, rate) in [(altitude, 18.0), (2.0, 8.0)] {
            f.speed = 0.0;
            for _ in 0..6000 {
                let last = f.pos[2];
                let done = vertical(&mut f, to, rate, 0.016);
                assert!((f.pos[2] - last).abs() <= rate * 0.016 + 0.001);
                if done {
                    break;
                }
            }
            assert!((f.pos[2] - to).abs() < 0.01);
        }
    }

    #[test]
    fn cruise_brakes_at_target_and_can_return_to_pickup() {
        let mut f = flight();
        f.pos[2] = f.altitude;
        for target in [f.target, f.pickup] {
            f.speed = 0.0;
            let mut left = distance(f.pos, target);
            for _ in 0..8000 {
                let done = horizontal(&mut f, target, 58.0, 0.016);
                let new = distance(f.pos, target);
                assert!(new <= left + 0.001);
                assert!(left - new <= 1.0);
                left = new;
                if done {
                    break;
                }
            }
            assert!(left < 0.1);
            assert_eq!(f.pos[2], f.altitude);
        }
    }

    #[test]
    fn landing_requires_access_on_the_same_level() {
        let site = [120.0, -85.0, 8.0];
        assert!(walkable(site, [125.0, -85.0, 8.5]));
        assert!(near_road(site, [150.0, -85.0, 6.5]));
        assert!(!walkable(site, [120.0, -85.0, 0.0]));
        assert!(!near_road(site, [120.0, -85.0, 15.0]));
        assert!(!near_road(site, [175.0, -85.0, 8.0]));
        let f = Flight::new([1, 2], site, [300.0, 100.0, -999.0], 0);
        assert_eq!(f.course()[2], 0.0);
    }

    #[test]
    fn open_fields_require_two_dry_level_rings_near_sea_level() {
        assert!(open_field(3.3, |_, _| Some(3.45)));
        assert!(!open_field(10.0, |_, _| Some(10.0)));
        assert!(!open_field(3.3, |x, _| (x < 22.0).then_some(3.3)));
        assert!(!open_field(3.3, |_, y| Some(if y == 11.0 { 1.0 } else { 3.3 })));
        assert!(!open_field(3.3, |_, _| Some(f32::NAN)));
    }

    #[test]
    fn pickup_expands_past_the_old_limits_and_retries_without_new_entities() {
        let mut f = flight();
        let origin = f.origin;
        let mut last = 0.;
        for trial in 0..800 {
            let (site, _) = pickup_probe(origin, trial);
            let r = distance(origin, site);
            assert!(r >= 12.99 && r >= last - 0.003 && r <= last + 24.003);
            last = r;
        }
        assert!(last > 400.);
        f.trial = 150;
        f.heli = [1, 2];
        f.pilot = [3, 4];
        f.pickup = pickup_probe(origin, 149).0;
        f.phase = Phase::Approach;
        f.retry_pickup(35_000);
        assert_eq!(f.phase, Phase::SearchPickup);
        assert_eq!((f.origin, f.trial, f.heli, f.pilot), (origin, 150, [1, 2], [3, 4]));
        assert!(!pickup_expired(300., 300., 180_000));
        assert!(pickup_expired(300., 500., 180_000));
        assert!(pickup_expired(300., 10., 421_000));
    }

    #[test]
    fn search_keeps_the_pickup_clear_of_the_player() {
        let f = flight();
        for i in 0..48 {
            let d = distance(f.pickup, candidate(f.pickup, true, i));
            assert!((12.99..=43.01).contains(&d));
        }
        assert_eq!(candidate(f.target, false, 0), f.target);
        for i in 1..71 {
            assert!(distance(f.target, candidate(f.target, false, i)) < 87.0);
        }
        assert_eq!(bearing(f.pickup, [50.0, 0.0, 0.0]), "E");
        assert!(valid_route(f.pickup, f.target));
        assert!(!valid_route(f.pickup, f.pickup));
        assert!(!valid_route(f.pickup, [f32::NAN, 0.0, 0.0]));
    }
}
