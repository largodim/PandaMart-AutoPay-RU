//! The phone queues a request. Only the maker can stream a model and
//! create a vehicle. A pickup never transfers or clears an existing vehicle.

use super::{HEADING, PAD, contains};
use crate::modaddr::Addr;
use crate::shop::registration::Tracker;
use crate::{modsave, shoprooms as rooms, shopvalet};
use larp_hle::settings::shop as menu;
use rooms::{air, call, lottest, place, unplace};
use std::sync::Mutex;

type Entity = [u64; 2];
type Pos = [f32; 3];
const REQUEST_MODEL: Addr = Addr(0x446_1060);
const MODEL_LOADED: Addr = Addr(0x446_95e0);
const MODEL_RELEASE: Addr = Addr(0x446_0770);
const CREATE_VEHICLE: Addr = Addr(0x4a8_0260);
const VEHICLE_RELEASE: Addr = Addr(0x3c1_3060);
const ON_GROUND: Addr = Addr(0x4a9_4020);
const SEAT_FREE: Addr = Addr(0x4a8_a720);
const PASSENGERS: Addr = Addr(0x4a8_4370);
const ON_FOOT: Addr = Addr(0x4bd_1280);
const DEAD: Addr = Addr(0x4bd_0030);
const CUTSCENE: Addr = Addr(0x4bf_56c0);
const SWITCHING: Addr = Addr(0x445_fe00);
const GROUND_Z: Addr = Addr(0x3e8_5910);
const WATER_HEIGHT: Addr = Addr(0x4a8_79a0);

const UNAVAILABLE: &str = "Aircraft pickup is unavailable. Try again later.";
const BLOCKED: &str = "The aircraft pad is blocked. Try again when it is clear.";
const BUSY: &str = "Another aircraft request is in progress.";
const OUT: &str = "That aircraft is already out of the hangar.";
const VISIT: &str = "Stand on foot at the Northern Airfield map icon.";

pub(crate) fn available(image: usize) -> bool {
    image != 0
        && [
            REQUEST_MODEL,
            MODEL_LOADED,
            MODEL_RELEASE,
            CREATE_VEHICLE,
            VEHICLE_RELEASE,
            ON_GROUND,
            SEAT_FREE,
            PASSENGERS,
            ON_FOOT,
            DEAD,
            CUTSCENE,
            SWITCHING,
            GROUND_Z,
            WATER_HEIGHT,
            rooms::LOS_PROBE,
            rooms::SHAPE_RESULT,
            rooms::IS_MODEL_IN_CDIMAGE,
            rooms::MODEL_DIMENSIONS,
            rooms::THREAD_ID,
            rooms::GET_ENTITY_COORDS,
            rooms::GET_ENTITY_MODEL,
            rooms::DOES_ENTITY_EXIST,
            rooms::GET_INTERIOR_FROM_ENTITY,
            rooms::SET_ENTITY_ROTATION,
            rooms::SET_ENTITY_AS_MISSION_ENTITY,
            rooms::TASK_PIN,
            rooms::TASK_UNPIN,
            rooms::VEHICLE_POOL_OWNER,
            rooms::PED_POOL,
        ]
        .into_iter()
        .all(|key| image + key != 0)
}

enum Phase {
    Queued,
    Loading { since: u64, player: Entity },
    Creating { since: u64, owner: u32, task: usize, pin: [u64; 4], ground: f32 },
}

struct Job {
    spec: u32,
    model: u64,
    phase: Phase,
}

struct Delivery {
    spec: u32,
    model: u64,
    entity: Entity,
    release_at: Option<u64>,
    tracker: Option<(u64, Tracker)>,
}

impl Delivery {
    fn tracker_due(&mut self, now: u64) -> Option<&mut Tracker> {
        self.release_at?;
        let (next, tracker) = self.tracker.as_mut()?;
        if now < *next { return None; }
        *next = now + 1500;
        Some(tracker)
    }
}

struct Dispatch {
    generation: u64,
    pending: Option<Job>,
    out: Vec<Delivery>,
}

static DISPATCH: Mutex<Dispatch> = Mutex::new(Dispatch { generation: 0, pending: None, out: Vec::new() });

impl Dispatch {
    fn sync(&mut self, generation: u64) {
        // Old script pointers, pins and handles are invalid after a load.
        if self.generation != generation {
            self.generation = generation;
            self.pending = None;
            self.out.clear();
        }
    }

    fn queue(&mut self, spec: u32, model: u64) -> Result<(), &'static str> {
        if self.pending.is_some() {
            return Err(BUSY);
        }
        self.pending = Some(Job { spec, model, phase: Phase::Queued });
        Ok(())
    }
}

pub(crate) fn request(spec: u32) {
    let generation = modsave::generation();
    let Some(model) = shopvalet::vehicle_model(spec).filter(|_| modsave::ready() && contains(spec)) else {
        menu::status("Choose an aircraft from your hangar.");
        return;
    };
    let mut dispatch = DISPATCH.lock().unwrap_or_else(|e| e.into_inner());
    if !modsave::ready() || generation != modsave::generation() {
        return;
    }
    dispatch.sync(generation);
    match dispatch.queue(spec, model) {
        Ok(()) => {
            tracing::info!("hangar: requested {spec:08x}");
            menu::status("Checking the aircraft pad.");
        }
        Err(why) => menu::status(why),
    }
}

fn nearby([x, y, z]: Pos) -> bool {
    let distance = (x - PAD[0]).hypot(y - PAD[1]);
    (25.0..=80.0).contains(&distance) && (z - PAD[2]).abs() < 5.
}

// Check both pools directly, without requesting script handles for
// bystanders. A missing census is never evidence that the apron is free.
fn occupied(image: usize, site: Pos, radius: f32) -> Option<bool> {
    for owner in [rooms::PED_POOL, rooms::VEHICLE_POOL_OWNER] {
        let pool = rooms::pool_from(owner.0, rooms::read_u64(image + owner)? as usize)?;
        let flags = rooms::read(pool.flags, pool.capacity * 4)?;
        for i in 0..pool.capacity {
            if rooms::u32_at(&flags, i * 4) & pool.mask != pool.mask {
                continue;
            }
            let p = rooms::entity_place(&rooms::read(pool.storage + i * pool.stride, 0x90)?);
            if !p.iter().all(|v| v.is_finite()) {
                return None;
            }
            if (p[0] - site[0]).hypot(p[1] - site[1]) < radius && (p[2] - site[2]).abs() < 10. {
                return Some(true);
            }
        }
    }
    Some(false)
}

fn footprint(lo: Pos, hi: Pos) -> Option<(f32, f32)> {
    let extent = (-lo[0]).max(hi[0]).max(-lo[1]).max(hi[1]);
    if !(0..3).all(|i| lo[i].is_finite() && hi[i].is_finite() && lo[i] < hi[i]) || !(1.0..=20.0).contains(&extent) || !(-6.0..0.).contains(&lo[2]) {
        return None;
    }
    Some((extent.max(7.) + 2., -lo[2] + 0.08))
}

// Reuse the flight's streamed ground and completed obstruction probes.
// Inspect the full radius of the wings or rotors, even for a small wheelbase.
unsafe fn clear_pad(image: usize, model: u64) -> Result<[f32; 4], &'static str> {
    let [x, y, expected] = PAD;
    // SAFETY: the maker owns the streamed model, buffers and probe calls.
    unsafe {
        let (lo, hi) = rooms::measured_box(image, model, 45.).ok_or(UNAVAILABLE)?;
        let (radius, height) = footprint(lo, hi).ok_or(UNAVAILABLE)?;
        let z = air::ground(image, [x, y, expected + 6.]).ok_or(BLOCKED)?;
        let site = [x, y, z];
        tracing::info!("hangar: pad {site:.2?}, radius {radius:.2}, model {lo:.2?} to {hi:.2?}");
        if (z - expected).abs() > 2. || occupied(image, site, radius) != Some(false) {
            return Err(BLOCKED);
        }
        let q = place([x, y, z + 4.]);
        let mut water = [0u64; 4];
        if call(image + WATER_HEIGHT, &[q[0], q[1], water.as_mut_ptr() as u64])[0] & 255 != 0 && f32::from_bits(water[0] as u32) > z - 0.4 {
            return Err(BLOCKED);
        }
        for i in 0..12 {
            let (s, c) = (i as f32 * std::f32::consts::TAU / 12.).sin_cos();
            let (u, v) = (x + c * radius, y + s * radius);
            let floor = air::ground(image, [u, v, z + 5.]).ok_or(BLOCKED)?;
            if (floor - z).abs() > 0.65 {
                return Err(BLOCKED);
            }
            for h in [1.0, height + 1.5] {
                air::probe(image, [x, y, z + h], [u, v, z + h], [0; 2]).map_err(|_| BLOCKED)?;
            }
            air::probe(image, [u, v, z + 1.], [u, v, z + 12.], [0; 2]).map_err(|_| BLOCKED)?;
        }
        air::probe(image, [x, y, z + 0.6], [x, y, z + 12.], [0; 2]).map_err(|_| BLOCKED)?;
        // start_vehicle adds half a metre. Keep the lowest part just above ground.
        Ok([x, y, z + height - 0.5, HEADING])
    }
}

unsafe fn matches_model(image: usize, e: Entity, model: u64) -> bool {
    unsafe { e != [0; 2] && call(image + rooms::DOES_ENTITY_EXIST, &e)[0] & 255 != 0 && call(image + rooms::GET_ENTITY_MODEL, &e)[0] == model }
}

unsafe fn ready_at_field(image: usize, me: Entity) -> bool {
    unsafe {
        !crate::shopclock::standing()
            && call(image + CUTSCENE, &[])[0] & 255 == 0
            && call(image + SWITCHING, &[])[0] & 255 == 0
            && call(image + DEAD, &[me[0], me[1], 1])[0] & 255 == 0
            && call(image + ON_FOOT, &me)[0] & 255 != 0
            && call(image + rooms::GET_INTERIOR_FROM_ENTITY, &me)[0] as u32 == 0
            && nearby(unplace(&call(image + rooms::GET_ENTITY_COORDS, &[me[0], me[1], 1])))
    }
}

unsafe fn empty(image: usize, [a, b]: Entity) -> bool {
    unsafe {
        let seats = call(image + PASSENGERS, &[a, b])[0] as i32;
        (0..=15).contains(&seats) && (-1..seats).all(|seat| call(image + SEAT_FREE, &[a, b, seat as u32 as u64])[0] & 255 != 0)
    }
}

// Aircraft have no garage GUID. Check only a successful pickup from this
// save's own creation task, while we still hold that exact aircraft. After
// release keep its handle solely to prevent duplicate requests.
unsafe fn maintain(image: usize, generation: u64, out: &mut [Delivery], now: u64) {
    for item in out {
        let release = item.release_at.is_some_and(|at| now >= at);
        let (entity, model, spec) = (item.entity, item.model, item.spec);
        let check = item.tracker_due(now);
        if check.is_none() && !release {
            continue;
        }
        unsafe {
            if !matches_model(image, entity, model) {
                item.release_at = None;
                continue;
            }
            if let Some(tracker) = check
                && contains(spec) && modsave::ready() && modsave::generation() == generation
                && let Some((old, new)) = tracker.check_vehicle(image, entity)
            {
                tracing::info!("hangar: tracker {:x}:{:x} spec {spec:08x} {old:08x} -> {new:08x}", entity[0], entity[1]);
            }
            if !release {
                continue;
            }
            if !empty(image, item.entity) {
                item.release_at = Some(now + 5000);
                continue;
            }
            item.release_at = None;
            let mut release = item.entity;
            call(image + VEHICLE_RELEASE, &[release.as_mut_ptr() as u64]);
        }
    }
}

// A request only ever changes the fresh result of its own creation task.
unsafe fn deliver(image: usize, spec: u32, e: Entity, ground: f32) -> Result<(), &'static str> {
    let [a, b] = e;
    unsafe {
        let pos = || unplace(&call(image + rooms::GET_ENTITY_COORDS, &[a, b, 1]));
        let start = pos();
        if (start[0] - PAD[0]).hypot(start[1] - PAD[1]) > 3.
            || (start[2] - ground).abs() > 7.
            || !start.iter().all(|v| v.is_finite())
            || !empty(image, e)
        {
            return Err("Check the aircraft pad. Pickup could not be confirmed.");
        }
        call(image + rooms::SET_ENTITY_AS_MISSION_ENTITY, &[a, b, 1, 1]);
        let rotation = place([0., 0., HEADING.to_radians()]);
        call(image + rooms::SET_ENTITY_ROTATION, &[a, b, rotation[0], rotation[1], 2, 1]);
        let grounded = call(image + ON_GROUND, &[a, b, 0, 0, 0])[0] & 255 != 0;
        let at = pos();
        if !at.iter().all(|v| v.is_finite()) || (at[0]-PAD[0]).hypot(at[1]-PAD[1]) > 4.
            || (at[2]-ground).abs() > 7. {
            return Err("Check the pad. Aircraft position could not be confirmed.");
        }
        tracing::info!("hangar: delivered {spec:08x} at {at:.2?} grounded {grounded}");
        Ok(())
    }
}

/// # Safety
/// Called on the rooms maker's script thread with the current live player.
pub(in crate::shoprooms) unsafe fn tick(image: usize, native: usize, me: Entity, now: u64) {
    let Ok(mut d) = DISPATCH.try_lock() else { return };
    d.sync(modsave::generation());
    if !modsave::ready() {
        return;
    }
    unsafe { maintain(image, d.generation, &mut d.out, now) };
    let Some(mut job) = d.pending.take() else { return };
    let (spec, model) = (job.spec, job.model);
    // SAFETY: the maker polls its own pinned task in the same world only.
    let result = unsafe { advance(image, native, me, now, &mut job, &mut d.out) };
    if result == Ok(false) {
        d.pending = Some(job);
        return;
    }
    if !matches!(job.phase, Phase::Queued) {
        unsafe { call(image + MODEL_RELEASE, &[model]) };
    }
    drop(d);
    match result {
        Ok(_) => menu::status("Your aircraft is on the pad."),
        Err(why) => {
            tracing::info!("hangar: refused {spec:08x} {why}");
            menu::status(why);
        }
    }
}

// Ok(false) keeps the request pending. A completion or a refusal releases
// the streamed model exactly once and consumes the job.
unsafe fn advance(image: usize, native: usize, me: Entity, now: u64, job: &mut Job, out: &mut Vec<Delivery>) -> Result<bool, &'static str> {
    let (spec, model) = (job.spec, job.model);
    unsafe {
        match &mut job.phase {
            Phase::Queued => {
                if !available(image) || !contains(spec) || call(image + rooms::IS_MODEL_IN_CDIMAGE, &[model])[0] & 255 == 0 {
                    return Err(UNAVAILABLE);
                }
                if !ready_at_field(image, me) {
                    return Err(VISIT);
                }
                out.retain(|d| d.spec != spec || matches_model(image, d.entity, model));
                if out.iter().any(|d| d.spec == spec) {
                    return Err(OUT);
                }
                call(image + REQUEST_MODEL, &[model]);
                job.phase = Phase::Loading { since: now, player: me };
            }
            Phase::Loading { since, player } => {
                if *player != me || now.saturating_sub(*since) > 20_000 {
                    return Err(UNAVAILABLE);
                }
                if call(image + MODEL_LOADED, &[model])[0] & 255 == 0 {
                    return Ok(false);
                }
                if !ready_at_field(image, me) {
                    return Err(VISIT);
                }
                if !rooms::spawn_allowed(image) {
                    return Err(UNAVAILABLE);
                }
                let at = clear_pad(image, model)?;
                let owner = call(image + rooms::THREAD_ID, &[])[0] as u32;
                let (task, pin) = lottest::start_vehicle(image, native, model, at).ok_or(UNAVAILABLE)?;
                job.phase = Phase::Creating { since: now, owner, task, pin, ground: at[2] + 0.5 };
            }
            Phase::Creating { since, owner, task, pin, ground } => {
                if *owner != call(image + rooms::THREAD_ID, &[])[0] as u32 {
                    return Err(UNAVAILABLE);
                }
                let Some((e, status)) = lottest::poll(image, *task, pin, *since, now) else {
                    return if now.saturating_sub(*since) > 31_000 { Err(UNAVAILABLE) } else { Ok(false) };
                };
                if status != 5 || !matches_model(image, e, model) {
                    return Err(UNAVAILABLE);
                }
                let delivered = deliver(image, spec, e, *ground);
                out.push(Delivery {
                    spec, model, entity: e, release_at: Some(now + 60_000),
                    tracker: delivered.is_ok().then(|| (now, Tracker::default())),
                });
                delivered?;
                shopvalet::collect(modsave::generation(), crate::shopmap::Collection::Aircraft, e, model);
                return Ok(true);
            }
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_requests_cannot_replace_a_job_or_follow_a_save_change() {
        let mut d = Dispatch { generation: 1, pending: None, out: Vec::new() };
        d.queue(1, 11).unwrap();
        assert_eq!(d.queue(1, 11), Err(BUSY));
        assert_eq!(d.queue(2, 22), Err(BUSY));
        d.out.push(Delivery { spec: 3, model: 33, entity: [1, 2], release_at: Some(60_000), tracker: Some((0, Tracker::default())) });
        d.sync(1);
        assert_eq!(d.pending.as_ref().unwrap().spec, 1);
        d.sync(2);
        assert!(d.pending.is_none() && d.out.is_empty());
    }

    #[test]
    fn only_successful_held_aircraft_have_tracker_checks() {
        let mut aircraft = Delivery { spec: 3, model: 33, entity: [1, 2], release_at: Some(60_000), tracker: None };
        assert!(aircraft.tracker_due(0).is_none());
        aircraft.tracker = Some((0, Tracker::default()));
        assert!(aircraft.tracker_due(0).is_some());
        assert!(aircraft.tracker_due(1499).is_none());
        assert!(aircraft.tracker_due(1500).is_some());
        aircraft.release_at = None;
        assert!(aircraft.tracker_due(60_000).is_none());
    }

    #[test]
    fn player_must_be_on_the_airfield_and_outside_the_largest_footprint() {
        let [x, y, z] = PAD;
        for p in [PAD, [x, y + 24., z], [x + 81., y, z], [x, y + 30., z + 8.], [x, y, f32::NAN]] {
            assert!(!nearby(p));
        }
        assert!(nearby(super::super::PICKUP));
        for d in [25., 30., 80.] {
            assert!(nearby([x, y - d, z + 1.]));
        }
        assert_eq!(footprint([-3., -8., -1.], [4., 4., 1.]), Some((10., 1.08)));
        assert_eq!(footprint([-30., -36., -4.], [30., 36., 8.]), None);
        assert_eq!(footprint([f32::NAN, -3., -1.], [2., 3., 2.]), None);
    }
}
