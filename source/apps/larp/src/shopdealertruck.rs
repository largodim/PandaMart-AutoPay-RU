//! One roadside visit per save. Only the room maker touches game entities.
//! The shop opens at the parked driver's window. The phone cannot buy remotely.
use super::{
    DOES_ENTITY_EXIST, GET_ENTITY_COORDS, GET_ENTITY_MODEL, GET_INTERIOR_FROM_ENTITY,
    SET_ENTITY_AS_MISSION_ENTITY, THREAD_ID, air, call, lottest, mm3, place, rides, unplace,
};
use crate::modaddr::Addr;
use crate::shopprompt::{self, Source};
use larp_hle::settings::shop as menu;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

type Pos = [f32; 3];
type Entity = [u64; 2];
type Task = (usize, [u64; 4]);
const NONE: Entity = [0; 2];
const TRUCK: &str = "stockade";
const CLERKS: [&str; 2] = ["s_m_x_aa_ammunationcity_00", "s_m_x_aa_barstaffformal_00"];
const FRONT: u64 = u32::MAX as u64;

// Same model, seat and driving calls as shoprides. No waypoint or passenger tasks.
const REQUEST: Addr = Addr(0x446_1060);
const READY: Addr = Addr(0x446_95e0);
const RELEASE: Addr = Addr(0x446_0770);
const GROUND: Addr = Addr(0x4a9_4020);
const BLOCK: Addr = Addr(0x4bd_5cb0);
const SEAT: Addr = Addr(0x4bf_8ea0);
const IN_ANY: Addr = Addr(0x4bf_5e90);
const IN_CAR: Addr = Addr(0x4bf_5fa0);
const FREE: Addr = Addr(0x4a8_a720);
const OCCUPANT: Addr = Addr(0x4a8_5110);
const DEAD: Addr = Addr(0x4bd_0030);
const DRIVE: Addr = Addr(0x44c_9120);
const CLEAR: Addr = Addr(0x44b_d630);
const RESUME: Addr = Addr(0x4a9_58c0);
const ENGINE: Addr = Addr(0x4a9_3160);
const HALT: Addr = Addr(0x4a7_f340);
const HANDBRAKE: Addr = Addr(0x4a9_3540);
const SPEED: Addr = Addr(0x3c0_a900);
const RELEASE_PED: Addr = Addr(0x3c1_2f70);
const RELEASE_CAR: Addr = Addr(0x3c1_3060);

static REQUESTED: Mutex<Option<(u64, bool)>> = Mutex::new(None);
static ACTIVE: AtomicBool = AtomicBool::new(false);
static VISIT: Mutex<Option<Visit>> = Mutex::new(None);
// The map host only reads a position. It never takes the maker lock or
// touches a script handle while the driver is being seated or released.
static SPOT: Mutex<Option<(u64, Pos)>> = Mutex::new(None);

pub(crate) fn pickup_marker() -> Option<Pos> {
    if !ACTIVE.load(Ordering::Acquire) {
        return None;
    }
    SPOT.lock()
        .unwrap_or_else(|e| e.into_inner())
        .filter(|s| s.0 == crate::modsave::generation())
        .map(|s| s.1)
}
// The purchase path never takes the maker's lock. Renew only after checking
// the same customer, driver, stopped truck and clear approach in this save.
static COUNTER: Mutex<Option<(u64, Instant)>> = Mutex::new(None);
// A momentary obstruction can preserve a browsing session. A charge or
// delivery still needs a fresh window check on this exact maker tick.
static WINDOW_CLEAR: AtomicBool = AtomicBool::new(false);

pub(super) fn can_checkout() -> bool {
    WINDOW_CLEAR.load(Ordering::Acquire) && shopping()
}

pub(super) fn is_mod_actor(ped: Entity) -> bool {
    super::staff::protected_by(&VISIT, |v| {
        ped != NONE && v.as_ref().is_some_and(|t| t.driver == ped)
    })
}

pub(crate) fn live() -> menu::Live {
    let active = ACTIVE.load(Ordering::Acquire);
    let busy = !active && rides::busy();
    menu::Live {
        button: Some(
            if active {
                "Dismiss dealer"
            } else if busy {
                "Ride in progress"
            } else {
                "Call dealer"
            }
            .into(),
        ),
        price: Some("No charge".into()),
        disabled: busy || !crate::modsave::ready(),
        ..Default::default()
    }
}

pub(crate) fn ask() {
    if !crate::modsave::ready() {
        menu::status("Wait until your game has loaded.");
        return;
    }
    let cancel = ACTIVE.load(Ordering::Acquire);
    if !cancel && rides::busy() {
        menu::status("Finish your current ride first.");
        return;
    }
    if cancel {
        close_shop();
    }
    REQUESTED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert((crate::modsave::generation(), cancel));
}

pub(crate) fn shopping() -> bool {
    ACTIVE.load(Ordering::Acquire)
        && crate::modsave::ready()
        && !rides::busy()
        && current(
            *COUNTER.lock().unwrap_or_else(|e| e.into_inner()),
            crate::modsave::generation(),
        )
}

fn current(counter: Option<(u64, Instant)>, save: u64) -> bool {
    counter.is_some_and(|(owner, at)| owner == save && at.elapsed() < Duration::from_millis(1500))
}

pub(crate) fn close_shop() {
    *COUNTER.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

fn withdraw() {
    shopprompt::offer(Source::ArmsDealer, None);
    shopprompt::pressed(Source::ArmsDealer);
    close_shop();
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Loading,
    Truck,
    Driver,
    Seating,
    Driving,
    Stopping,
    Trading,
}

struct Visit {
    save: u64,
    client: Entity,
    owner: u32,
    curb: Pos,
    origin: Pos,
    truck: Entity,
    driver: Entity,
    clerk: &'static str,
    models: bool,
    task: Option<Task>,
    cancelled: bool,
    phase: Phase,
    since: u64,
    last: u64,
    attempts: u32,
    drill_log_at: Option<u64>,
}

impl Visit {
    fn change(&mut self, phase: Phase, now: u64) {
        self.phase = phase;
        self.since = now;
        self.attempts = 0;
        tracing::info!("dealer: {phase:?}");
    }
}

fn valid(p: Pos) -> bool {
    p.iter().all(|v| v.is_finite() && v.abs() < 100_000.)
}

fn distance(a: Pos, b: Pos) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn nearby(a: Pos, b: Pos, radius: f32) -> bool {
    valid(a) && valid(b) && (a[2] - b[2]).abs() < 3. && distance(a, b) <= radius
}

fn f(x: f32) -> u64 {
    u64::from(x.to_bits())
}

unsafe fn coords(image: usize, [a, b]: Entity) -> Pos {
    unsafe { unplace(&call(image + GET_ENTITY_COORDS, &[a, b, 1])) }
}

unsafe fn belongs(image: usize, h: Entity, model: &str) -> bool {
    unsafe {
        h != NONE
            && call(image + DOES_ENTITY_EXIST, &h)[0] & 255 != 0
            && call(image + GET_ENTITY_MODEL, &h)[0] == mm3(model)
    }
}

unsafe fn on_foot(image: usize, me: Entity) -> bool {
    unsafe {
        !super::IN_ROOM.load(Ordering::Relaxed)
            && !super::cruise::aboard()
            && call(image + GET_INTERIOR_FROM_ENTITY, &me)[0] as u32 == 0
            && call(image + IN_ANY, &[me[0], me[1], 0, 0, 0])[0] & 255 == 0
    }
}

unsafe fn begin(image: usize, me: Entity, now: u64, save: u64) -> Result<Visit, &'static str> {
    if !crate::modsave::ready()
        || rides::busy()
        || !super::spawn_allowed(image)
        || [
            super::TASK_PIN,
            super::TASK_UNPIN,
            DRIVE,
            HALT,
            SPEED,
            HANDBRAKE,
            IN_ANY,
            IN_CAR,
            OCCUPANT,
            GET_INTERIOR_FROM_ENTITY,
            GET_ENTITY_COORDS,
            GET_ENTITY_MODEL,
            DOES_ENTITY_EXIST,
            SET_ENTITY_AS_MISSION_ENTITY,
            THREAD_ID,
            REQUEST,
            READY,
            RELEASE,
            SEAT,
            GROUND,
            BLOCK,
            DEAD,
            FREE,
            CLEAR,
            RESUME,
            ENGINE,
            super::LOS_PROBE,
            super::SHAPE_RESULT,
            RELEASE_PED,
            RELEASE_CAR,
        ]
        .iter()
        .any(|&a| image + a == 0)
        || unsafe { super::rescue::interrupts(image) }
    {
        return Err("The dealer is unavailable right now.");
    }
    unsafe {
        if !on_foot(image, me) {
            return Err("Call the dealer from the roadside on foot.");
        }
        let player = coords(image, me);
        if !valid(player) {
            return Err("Move closer to a road and call again.");
        }
        let Some((curb, _)) = rides::node(image, player).filter(|(p, _)| nearby(*p, player, 30.))
        else {
            return Err("Move closer to a road and call again.");
        };
        let clerk = CLERKS
            .into_iter()
            .find(|name| {
                let model = mm3(name);
                call(image + super::IS_MODEL_IN_CDIMAGE, &[model])[0] & 255 != 0
                    && call(image + super::guards::IS_MODEL_A_PED, &[model])[0] & 255 != 0
            })
            .ok_or("No dealer available.")?;
        let owner = call(image + THREAD_ID, &[])[0] as u32;
        for model in [TRUCK, clerk] {
            call(image + REQUEST, &[mm3(model)]);
        }
        tracing::info!("dealer: {clerk} called to {curb:.2?}");
        *SPOT.lock().unwrap_or_else(|e| e.into_inner()) = Some((save, curb));
        Ok(Visit {
            save,
            client: me,
            owner,
            curb,
            origin: curb,
            truck: NONE,
            driver: NONE,
            clerk,
            models: true,
            task: None,
            cancelled: false,
            phase: Phase::Loading,
            since: now,
            last: now,
            attempts: 0,
            drill_log_at: checkout_drill().then_some(now),
        })
    }
}

// A distant radial query can land on a parallel road across a divider.
// Estimate the curb's direction from a second, nearby node. Road headings
// can be zero even on angled streets. Prefer a short continuation of that
// line, then fall back to the wider search for bends and busy roads.
fn continuation(curb: Pos, guide: Pos, road: impl FnOnce(Pos) -> Option<Pos>) -> Option<Pos> {
    let d = distance(guide, curb);
    if !valid(guide) || !(8.0..=21.0).contains(&d) || (guide[2] - curb[2]).abs() > 2.5 {
        return None;
    }
    let ux = (guide[0] - curb[0]) / d;
    let uy = (guide[1] - curb[1]) / d;
    let aim = [curb[0] + ux * 36., curb[1] + uy * 36., guide[2]];
    let lane = road(aim)?;
    let across = (lane[0] - aim[0]) * uy - (lane[1] - aim[1]) * ux;
    (nearby(lane, aim, 7.) && across.abs() <= 3.5).then_some(lane)
}

// Try one clear spawn per maker tick, behind the camera first. Avoid
// spawning around the player, on another level, or without a vehicle census.
unsafe fn approach(image: usize, t: &Visit, player: Pos) -> Option<[f32; 4]> {
    let camera = image + Addr(0x3cd_1fc0); // GET_GAMEPLAY_CAM_ROT as in shopbribes
    let yaw = if camera == 0 {
        0.
    } else {
        unsafe { unplace(&call(camera, &[2]))[2] }
    };
    if !yaw.is_finite() {
        return None;
    }
    let yaw = if yaw.abs() > std::f32::consts::TAU + 0.01 {
        yaw.to_radians()
    } else {
        yaw
    };
    let sweep = [4., 3., 5., 2., 6., 1., 7., 0.][t.attempts as usize % 8];
    let pass = t.attempts / 8;
    let radius = match pass {
        0 => 15.,
        1 => 45.,
        _ => 68.,
    };
    let (sin, cos) = (yaw + sweep * std::f32::consts::FRAC_PI_4).sin_cos();
    let [x, y, z] = t.curb;
    let road = |q| unsafe { rides::node(image, q) }.map(|n| n.0);
    let node = road([x - sin * radius, y + cos * radius, z])?;
    let p = if pass == 0 { continuation(t.curb, node, road)? } else { node };
    if !spawn_lane(p, t.curb, player, yaw) || super::vehicle_within(image, p, 6.) != Some(false) {
        return None;
    }
    // The vehicle census misses people and barriers. Check the proposed
    // truck centreline and both sides at torso height before spawning.
    let h = (p[0] - x).atan2(y - p[1]);
    let (sin, cos) = h.sin_cos();
    for side in [0., 1., -1.] {
        let point = |d: f32| {
            [
                p[0] + side * cos - d * sin,
                p[1] + side * sin + d * cos,
                p[2] + 1.,
            ]
        };
        unsafe { air::probe(image, point(-3.8), point(3.8), t.client) }.ok()?;
    }
    Some([p[0], p[1], p[2], h.to_degrees()])
}

fn spawn_lane(p: Pos, curb: Pos, player: Pos, yaw: f32) -> bool {
    let d = distance(p, player);
    let ahead = (p[1] - player[1]) * yaw.cos() - (p[0] - player[0]) * yaw.sin();
    valid(p)
        && (30.0..85.0).contains(&distance(p, curb))
        && (p[2] - curb[2]).abs() <= 5.
        && d >= 25.
        && (d >= 60. || ahead <= 0.35 * d)
}

unsafe fn drive(image: usize, t: &Visit, target: Pos, retry: bool) {
    let [d, e] = t.driver;
    let [v, w] = t.truck;
    let q = place(target);
    let style = if retry { 0x0010_4083 } else { 786603 };
    unsafe {
        call(image + RESUME, &[v, w]);
        call(image + HANDBRAKE, &[v, w, 0]);
        call(image + ENGINE, &[v, w, 1, 1, 0]);
        call(
            image + DRIVE,
            &[
                d,
                e,
                v,
                w,
                q[0],
                q[1],
                f(9.),
                0,
                mm3(TRUCK),
                style,
                f(4.),
                f(3.),
            ],
        );
    }
}

unsafe fn seated(image: usize, t: &Visit) -> bool {
    let driver = unsafe { call(image + OCCUPANT, &[t.truck[0], t.truck[1], FRONT]) };
    [driver[0], driver[1]] == t.driver
}

unsafe fn release_models(image: usize, t: &mut Visit) {
    if std::mem::take(&mut t.models) {
        for model in [TRUCK, t.clerk] {
            unsafe {
                call(image + RELEASE, &[mm3(model)]);
            }
        }
    }
}

unsafe fn finish(image: usize, t: &mut Visit, me: Entity) {
    // Hand the pair back to traffic intact. Never push the player out,
    // send them away in the truck, or delete a vehicle they can still see.
    unsafe {
        release_models(image, t);
        let [v, w] = t.truck;
        let driver = belongs(image, t.driver, t.clerk);
        if belongs(image, t.truck, TRUCK) {
            if matches!(t.phase, Phase::Stopping | Phase::Trading) {
                call(image + RESUME, &[v, w]);
                call(image + HANDBRAKE, &[v, w, 0]);
            }
            if driver
                && me == t.client
                && seated(image, t)
                && call(image + DEAD, &[t.driver[0], t.driver[1], 1])[0] & 255 == 0
                && call(image + IN_CAR, &[me[0], me[1], v, w, 0, 0, 0])[0] & 255 == 0
            {
                drive(image, t, t.origin, false);
            }
            call(image + RELEASE_CAR, &[t.truck.as_mut_ptr() as u64]);
        }
        if driver {
            call(image + BLOCK, &[t.driver[0], t.driver[1], 0]);
            call(image + RELEASE_PED, &[t.driver.as_mut_ptr() as u64]);
        }
    }
}

fn at_window(
    player: Pos,
    cab: Pos,
    speed: f32,
    on_foot: bool,
    clear: impl FnOnce() -> bool,
) -> bool {
    on_foot && nearby(player, cab, 4.5) && (0.0..0.7).contains(&speed) && clear()
}

fn checkout_drill() -> bool {
    use super::switch;
    switch("LARP_DEALER_CHECKOUT").as_deref() == Some("1")
        && switch("LARP_TEST_DND").as_deref() == Some("1")
        && switch("LARP_SHOP_GOTO").as_deref() == Some("-1068.10,-1015.84,3.20,0@w9")
        && switch("LARP_INPUT_LIVE").is_some_and(|s| {
            std::path::Path::new(&s).is_absolute()
                && s.contains(r"\vodka-test\vk-services-v6travel-")
                && s.ends_with(r"\live.txt")
        })
}

// The private V6Travel checkout uses the actual parked cab. Stage the
// copied player once. The normal distance, LOS, hold and purchase checks
// all run on subsequent ticks with the loader's controller input.
unsafe fn stage_checkout(image: usize, t: &Visit, player: Pos) {
    if t.drill_log_at.is_none()
        || !nearby(player, [-1068.10, -1015.84, 2.90], 5.)
        || [super::GET_ENTITY_HEADING, super::SET_ENTITY_HEADING, super::SET_ENTITY_COORDS,
            super::REQUEST_COLLISION_AT_COORD, Addr(0x3e8_5910)]
            .iter().any(|&a| image + a == 0)
    {
        return;
    }
    // SAFETY: the maker has just verified the stopped truck and its driver.
    unsafe {
        let cab = coords(image, t.driver);
        let h = f32::from_bits(call(image + super::GET_ENTITY_HEADING, &t.truck)[0] as u32);
        if !valid(cab) || !h.is_finite() || !on_foot(image, t.client) {
            return;
        }
        let (sin, cos) = h.sin_cos();
        for side in [-1.9, -2.6, -3.3, 3.1, 3.8] {
            let (x, y) = (cab[0] + side * cos, cab[1] + side * sin);
            let Some(z) = air::ground(image, [x, y, cab[2] + 2.]) else { continue };
            if (z + 1. - cab[2]).abs() > 2.
                || air::probe(image, [x, y, z + 0.2], [x, y, z + 2.], t.client).is_err()
                || !air::access_clear(image, [x, y, z + 1.4], [cab[0], cab[1], cab[2] + 0.3], t.client)
            {
                continue;
            }
            super::put(image, t.client, [x, y, z, (x - cab[0]).atan2(cab[1] - y)]);
            tracing::info!("dealer drill: staged at ({x:.2} {y:.2} {z:.2}) by cab {cab:.2?}");
            return;
        }
        tracing::warn!("dealer drill: no clear spot beside the cab");
    }
}

fn trade(save: u64, distance: f32, eligible: bool) -> bool {
    WINDOW_CLEAR.store(eligible, Ordering::Release);
    {
        let mut shop = COUNTER.lock().unwrap_or_else(|e| e.into_inner());
        if keep_browsing(*shop, save, distance, eligible) {
            if eligible {
                *shop = Some((save, Instant::now()));
            }
            return false;
        }
        *shop = None;
    }
    if menu::phone() || menu::screen() != menu::Screen::Away {
        withdraw();
        return false;
    }
    let line = if eligible {
        "Hold Y   Shop with dealer".into()
    } else {
        format!("Meet the dealer at the cab.   {distance:.0} m")
    };
    shopprompt::offer(Source::ArmsDealer, Some((distance, line)));
    if shopprompt::pressed(Source::ArmsDealer) && eligible {
        shopprompt::offer(Source::ArmsDealer, None);
        *COUNTER.lock().unwrap_or_else(|e| e.into_inner()) = Some((save, Instant::now()));
        return true;
    }
    false
}

fn keep_browsing(visit: Option<(u64, Instant)>, save: u64, distance: f32, eligible: bool) -> bool {
    current(visit, save) && (eligible || distance <= 4.5)
}

// A cancellation still drains the current pinned task. Never start the
// second task or seat a driver after dismissal.
unsafe fn step(image: usize, native: usize, t: &mut Visit, now: u64) -> Result<bool, &'static str> {
    let elapsed = now.saturating_sub(t.since);
    let [v, w] = t.truck;
    unsafe {
        if let Some((task, holder)) = t.task.as_mut() {
            let Some((entity, _)) = lottest::poll(image, *task, holder, t.since, now) else {
                if elapsed > 31_000 {
                    return Err("Dealer dispatch timed out.");
                }
                return Ok(false);
            };
            t.task = None;
            if t.phase == Phase::Truck {
                t.truck = entity;
            } else {
                t.driver = entity;
            }
            if t.cancelled {
                return Err("Dealer dismissed.");
            }
            if t.phase == Phase::Truck {
                if !belongs(image, entity, TRUCK) {
                    return Err("No truck available.");
                }
                call(
                    image + SET_ENTITY_AS_MISSION_ENTITY,
                    &[entity[0], entity[1], 1, 1],
                );
                call(image + GROUND, &[entity[0], entity[1], 0, 0, 0]);
                let pos = coords(image, entity);
                if !valid(pos) {
                    return Err("No truck available.");
                }
                t.task = Some(
                    air::start_driver(image, native, mm3(t.clerk), pos, 0.)
                        .ok_or("No dealer available.")?,
                );
                t.change(Phase::Driver, now);
            } else {
                release_models(image, t);
                if !belongs(image, entity, t.clerk)
                    || !belongs(image, t.truck, TRUCK)
                    || call(image + FREE, &[v, w, FRONT])[0] & 255 == 0
                {
                    return Err("No dealer available.");
                }
                call(image + BLOCK, &[entity[0], entity[1], 1]);
                call(image + SEAT, &[entity[0], entity[1], v, w, FRONT]);
                call(image + ENGINE, &[v, w, 1, 1, 0]);
                t.change(Phase::Seating, now);
            }
            return Ok(false);
        }
        if t.cancelled {
            return Err("Dealer dismissed.");
        }
        let player = coords(image, t.client);
        if !valid(player) || distance(player, t.curb) > 80. {
            return Err("The dealer has left.");
        }
        if t.phase == Phase::Loading {
            if elapsed > 15_000 {
                return Err("No truck available.");
            }
            if [TRUCK, t.clerk]
                .iter()
                .any(|m| call(image + READY, &[mm3(m)])[0] & 255 == 0)
            {
                return Ok(false);
            }
            if !on_foot(image, t.client) || !super::spawn_allowed(image) {
                return Err("Call again from the roadside.");
            }
            let Some(at) = approach(image, t, player) else {
                t.attempts += 1;
                if t.attempts >= 24 {
                    return Err("No clear lane. Try another street.");
                }
                return Ok(false);
            };
            tracing::info!("dealer: approaching from {at:.2?}, pass {}", t.attempts / 8 + 1);
            t.origin = [at[0], at[1], at[2]];
            t.task = Some(
                lottest::start_vehicle(image, native, mm3(TRUCK), at)
                    .ok_or("No truck available.")?,
            );
            t.change(Phase::Truck, now);
            return Ok(false);
        }
        let [d, e] = t.driver;
        if !belongs(image, t.truck, TRUCK)
            || !belongs(image, t.driver, t.clerk)
            || call(image + DEAD, &[d, e, 1])[0] & 255 != 0
        {
            return Err("The dealer is unavailable.");
        }
        if !seated(image, t) {
            return if t.phase == Phase::Seating && elapsed < 3_000 {
                Ok(false)
            } else {
                Err("The dealer left the truck.")
            };
        }
        let truck = coords(image, t.truck);
        let speed = f32::from_bits(call(image + SPEED, &[v, w])[0] as u32);
        if !valid(truck) || !speed.is_finite() {
            return Err("The dealer is unavailable.");
        }
        *SPOT.lock().unwrap_or_else(|e| e.into_inner()) = Some((t.save, truck));
        match t.phase {
            Phase::Seating => {
                drive(image, t, t.curb, false);
                t.change(Phase::Driving, now);
            }
            Phase::Driving => {
                if t.drill_log_at.is_some_and(|at| now >= at) {
                    tracing::info!(
                        "dealer drill: at {truck:.2?}, {:.1} m to curb, speed {speed:.1}, retries {}",
                        distance(truck, t.curb), t.attempts
                    );
                    t.drill_log_at = Some(now + 3000);
                }
                if nearby(truck, t.curb, 9.)
                    || (elapsed > 12_000 && speed < 1. && nearby(truck, t.curb, 16.))
                {
                    call(image + CLEAR, &[d, e, 1, 0]);
                    call(image + HALT, &[v, w, f(5.), 2500, 0, 0]);
                    t.change(Phase::Stopping, now);
                } else if elapsed > 85_000 {
                    return Err("The dealer cannot reach you. Try another street.");
                } else if speed < 0.8 && elapsed > 20_000 * (u64::from(t.attempts) + 1) {
                    drive(image, t, t.curb, true);
                    t.attempts += 1;
                }
            }
            Phase::Stopping => {
                if speed < 0.6 && nearby(truck, t.curb, 19.) {
                    call(image + HANDBRAKE, &[v, w, 1]);
                    t.change(Phase::Trading, now);
                    tracing::info!(
                        "dealer: parked at {truck:.2?}, {:.1} m from customer",
                        distance(truck, player)
                    );
                    menu::status("The dealer is here. Walk up to the cab.");
                    stage_checkout(image, t, player);
                } else if elapsed > 8_000 {
                    return Err("The dealer could not stop here.");
                }
            }
            Phase::Trading => {
                let cab = coords(image, t.driver);
                if !valid(cab) || !nearby(truck, t.curb, 22.) || distance(player, cab) > 55. {
                    return Err("The dealer has left.");
                }
                let eligible = at_window(player, cab, speed, on_foot(image, t.client), || {
                    air::access_clear(
                        image,
                        [player[0], player[1], player[2] + 0.4],
                        [cab[0], cab[1], cab[2] + 0.3],
                        t.client,
                    )
                });
                if shopping() {
                    t.since = now;
                }
                if now.saturating_sub(t.since) >= 150_000 {
                    return Err("The dealer has left.");
                }
                return Ok(trade(t.save, distance(player, cab), eligible));
            }
            _ => {}
        }
        Ok(false)
    }
}

/// Called after rides on the maker script. Returns true once per new shop.
/// # Safety
/// The caller supplies the current game, native module and local player.
pub(super) unsafe fn tick(image: usize, native: usize, me: Entity, now: u64) -> bool {
    WINDOW_CLEAR.store(false, Ordering::Release);
    let request = REQUESTED.try_lock().ok().and_then(|mut r| r.take());
    if request.is_none() && !ACTIVE.load(Ordering::Acquire) {
        return false;
    }

    let save = crate::modsave::generation();
    let mut visit = VISIT.lock().unwrap_or_else(|e| e.into_inner());
    if visit.as_ref().is_some_and(|t| t.save != save) {
        // Old-world tasks and handles must never be touched in a new save.
        *visit = None;
        ACTIVE.store(false, Ordering::Release);
        withdraw();
    }
    unsafe {
        match request.filter(|r| r.0 == save) {
            Some((_, false)) if visit.is_none() => match begin(image, me, now, save) {
                Ok(t) => {
                    *visit = Some(t);
                    ACTIVE.store(true, Ordering::Release);
                    menu::status("Your dealer is on the way.");
                }
                Err(reason) => {
                    menu::status(reason);
                    return false;
                }
            },
            Some((_, true)) => {
                if let Some(t) = visit.as_mut() {
                    t.cancelled = true;
                }
            }
            _ => {}
        }
        let Some(t) = visit.as_mut() else {
            return false;
        };
        let delta = now.saturating_sub(t.last);
        t.last = now;
        if !crate::modsave::ready()
            || crate::shopclock::standing()
            || super::rescue::interrupts(image)
        {
            t.since += delta;
            withdraw();
            return false;
        }
        t.cancelled |=
            rides::busy() || t.client != me || call(image + DEAD, &[me[0], me[1], 1])[0] & 255 != 0;
        if t.cancelled {
            *SPOT.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
        let result = if t.owner != call(image + THREAD_ID, &[])[0] as u32 {
            Err("Dealer dispatch interrupted.")
        } else {
            step(image, native, t, now)
        };
        match result {
            Ok(open) => open,
            Err(reason) => {
                tracing::info!("dealer: {reason} at {:?}", t.phase);
                withdraw();
                finish(image, t, me);
                *visit = None;
                ACTIVE.store(false, Ordering::Release);
                if !rides::busy() {
                    menu::status(reason);
                }
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_approach_follows_the_street_and_rejects_a_parallel_lane() {
        let curb = [-1080.03, -1015.24, 1.72];
        let guide = [-1074.40, -1000.00, 1.75];
        let lane = continuation(curb, guide, Some).unwrap();
        assert!((distance(lane, curb) - 36.).abs() < 0.01);
        assert!(continuation(curb, guide, |[x, y, z]| Some([x + 6., y, z])).is_none());
        assert!(continuation(curb, guide, |[x, y, z]| Some([x, y, z + 4.])).is_none());
        assert!(continuation(curb, curb, |_| panic!("no direction")).is_none());
        assert!(continuation(curb, guide, |_| None).is_none());
    }

    #[test]
    fn dispatch_avoids_the_foreground_and_other_road_levels() {
        let curb = [0.; 3];
        assert!(spawn_lane([0., -45., 0.], curb, curb, 0.));
        assert!(!spawn_lane([0., 45., 0.], curb, curb, 0.));
        assert!(!spawn_lane([0., -45., 0.], curb, [0., -24., 0.], 0.));
        assert!(!spawn_lane([0., -45., 7.], curb, curb, 0.));
    }

    #[test]
    fn only_a_fresh_window_visit_in_this_save_can_buy() {
        let at = Instant::now();
        assert!(current(Some((4, at)), 4));
        assert!(!current(Some((4, at)), 5));
        assert!(!current(Some((4, at - Duration::from_secs(2))), 4));
        assert!(!current(None, 4));
    }

    #[test]
    fn a_missed_window_probe_does_not_renew_or_discard_a_nearby_menu() {
        let at = Instant::now();
        let last = Some((4, at));
        assert!(keep_browsing(last, 4, 2.2, false));
        assert!(!keep_browsing(last, 4, 5.0, false));
        assert!(!keep_browsing(last, 5, 2.2, false));
        assert!(!keep_browsing(Some((4, at - Duration::from_secs(2))), 4, 2.2, false));
        assert!(!keep_browsing(None, 4, 2.2, false));
    }

    #[test]
    fn shop_requires_stopped_truck_on_foot_and_a_clear_window() {
        let pedestrian = [0., 0., 1.];
        let cab = [2., 0., 1.6];
        assert!(at_window(pedestrian, cab, 0., true, || true));
        assert!(!at_window(pedestrian, cab, 0., true, || false));
        assert!(!at_window(pedestrian, cab, 0.7, true, || true));
        assert!(!at_window(pedestrian, cab, 0., false, || true));
        assert!(!at_window(pedestrian, cab, f32::NAN, true, || true));
    }

    #[test]
    fn no_shopping_from_a_different_level_or_across_the_street() {
        let client = [0., 0., 0.];
        for point in [
            [1., 0., 3.],
            [0., 0., -3.],
            [4.6, 0., 0.],
            [1., f32::NAN, 0.],
        ] {
            assert!(!at_window(client, point, 0., true, || panic!(
                "no need to raycast"
            )));
        }
    }
}
