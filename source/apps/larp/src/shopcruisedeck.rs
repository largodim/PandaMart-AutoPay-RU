//! On the captain's voyages the same frozen, level barge as at anchor
//! moves with the ship. A rigid attachment to the boat lost collision in
//! the first second. Keep the player's walking position on the barge,
//! advancing it with the left stick while the rig supplies the boat motion.

use super::super::{stretch, switch};
use super::{car, walkway};
use super::{Addr, GET_COORDS, IS_PED_ON_FOOT, PLATE_TOP, World, call, flat, hold, put, remember, unplace};

#[path = "shopcruisenative.rs"]
pub(in crate::shoprooms) mod routes;

const CAMERA_ROTATION: Addr = Addr(0x3cd_1fc0);
pub(in crate::shoprooms) const DEAD_OR_DYING: Addr = Addr(0x4bd_0030);

/// A point in the level deck's local axes. A turn with the ship is not a step.
pub(in crate::shoprooms) fn local(p: [f32; 3], floor: [f32; 3], heading: f32) -> [f32; 3] {
    let (s, c) = heading.sin_cos();
    let (x, y) = (p[0] - floor[0], p[1] - floor[1]);
    [-s * x + c * y, c * x + s * y, p[2] - floor[2] - PLATE_TOP]
}

/// The inverse of local, with the height left to on-foot physics.
pub(in crate::shoprooms) fn world(boat: [f32; 3], h: f32, [forward, right]: [f32; 2], z: f32) -> [f32; 3] {
    let (s, c) = h.sin_cos();
    [boat[0] - s * forward + c * right, boat[1] + c * forward + s * right, z]
}

/// Keep the same floor and local position across an instantaneous course change.
pub(super) fn relocate(p: [f32; 3], b: [f32; 3], h: f32, to: [f32; 2], heading: f32) -> [f32; 3] {
    let [ahead, right, _] = local(p, b, h);
    world([to[0], to[1], 0.], heading, [ahead, right], p[2])
}

/// Directions in the title use radians, positive anticlockwise from north.
/// Resolve the stick in camera space, then rotate it into the deck's axes.
pub(super) fn step(at: [f32; 2], [x, y]: [f32; 2], camera: f32, h: f32, dt_ms: u64) -> [f32; 2] {
    let reach = x.hypot(y);
    if !reach.is_finite() || reach <= 0.18 || !camera.is_finite() || !h.is_finite() {
        return at;
    }
    let (s, c) = (camera - h).sin_cos();
    let strength = (reach.min(1.0) - 0.18) / 0.82;
    let scale = 1.6 * strength * (dt_ms.min(120) as f32 * 0.001) / reach;
    let delta = [(c * y + s * x) * scale, (c * x - s * y) * scale];
    // Stay near the centre of the collision plate. A player already
    // outside these bounds may walk back in without a snap to the edge.
    let mut next = at;
    for (i, limit) in [8.0f32, 4.5].into_iter().enumerate() {
        next[i] = (at[i] + delta[i]).clamp(at[i].min(-limit), at[i].max(limit));
    }
    next
}

// The helm can turn between the rig pass and the maker pass. During a
// turn, a 6.5 degree change moves a point 28 m from the pivot by 3.2 m.
// Judge the passenger and every mount against the same observed hull pose.
// Check the boat independently so a detached hull cannot pass this test.
fn anchor(ship: [f32; 3], yaw: f32) -> ([f32; 3], f32) {
    let h = yaw - super::PORT_TURN.to_radians();
    (world(ship, h, super::PORT_OFFSET.map(|v| -v), ship[2] + super::PROMENADE_Z - super::PORT_ORIGIN_Z), h)
}

pub(in crate::shoprooms) unsafe fn hull_pose(image: usize, hull: [u64; 2]) -> ([f32; 3], f32, [f32; 3], f32) {
    let ship = unsafe { unplace(&call(image + GET_COORDS, &[hull[0], hull[1], 1])) };
    let yaw = unsafe { f32::from_bits(call(image + super::GET_HEADING, &hull)[0] as u32) };
    let (origin, h) = anchor(ship, yaw);
    (origin, h, ship, yaw)
}

// Steering runs on a script callback. On some frames there is no callback,
// even at a stable presentation rate. Spread a short gap across later
// frames only while the player continues to walk in the same direction.
#[derive(Default)]
struct Pace {
    frame: Option<u32>,
    rail: RailTurn,
    helm_pivot: Option<(u64, f32)>,
    period: f32,
    last: [f32; 2],
    carry: u64,
    previous_ms: u64,
    sea_sprint: Option<bool>,
    moving: u32,
    trimmed: u32,
    peak_ms: u64,
    applied_ms: u64,
    peak_rise: f32,
    travel: f32,
}

// Retain the tangent's turn limit just long enough to regain the held
// direction after rounding a rail. The gap between the last clipped step
// and facing the open passage was 150 ms in 123803. A fresh stick
// direction, release, aim or loss of ground has no inherited delay.
#[derive(Default)]
struct RailTurn(Option<(u64, f32)>);

impl RailTurn {
    fn limit(&mut self, now: u64, yaw: Option<f32>, clipped: bool) -> f32 {
        let Some(yaw) = yaw.filter(|v| v.is_finite()) else {
            self.0 = None;
            return 40.;
        };
        if clipped {
            self.0 = Some((now, yaw));
        } else {
            self.0 = self.0.filter(|&(then, old)|
                now.saturating_sub(then) <= 160 && (old - yaw).cos() > 12_f32.to_radians().cos());
        }
        if self.0.is_some() { 20. } else { 40. }
    }
}

static BUSY_FRAMES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

impl Pace {
    // During the first hard turn in 133530
    // each native correction was followed by a zero step, then a lateral
    // one. Use the same bounded stride as a moving deck just for this
    // held leg. Handing it back mid-stride reintroduced lateral motion.
    // Every update needs fresh contact and the same stick direction.
    fn pivot_stride(&mut self, now: u64, walking: bool, goal: Option<(f32, u64)>, heading: Option<f32>) -> bool {
        let prior = self.helm_pivot.take();
        let (true, Some((yaw, ms)), Some(read)) = (walking, goal, heading) else { return false; };
        if ms == 0 || !yaw.is_finite() || !read.is_finite() { return false; }
        if let Some((then, original)) = prior
            && now.saturating_sub(then) <= 75 && (yaw - original).cos() > 25_f32.to_radians().cos() {
            self.helm_pivot = Some((now, original));
        } else if (yaw - read).cos() < -0.5 {
            self.helm_pivot = Some((now, yaw));
        }
        self.helm_pivot.is_some()
    }

    fn stop(&mut self) {
        self.last = [0.; 2];
        self.carry = 0;
        self.previous_ms = 0;
        self.sea_sprint = None;
    }

    // Keep timing when a rail clips only the small cross-axis component.
    // A blocked stride, forced slide or collision with a seat must not
    // bank time for a jump as soon as the player clears the obstacle.
    fn contact(&mut self, requested: [f32; 2], actual: [f32; 2]) {
        let axis = usize::from(requested[1].abs() > requested[0].abs());
        if (actual[axis] - requested[axis]).abs() > 0.0001
            || (actual[1 - axis] - requested[1 - axis]).abs() > 0.35 * requested[axis].abs() + 0.0001 {
            self.stop();
        }
    }

    // The game can take a real step while we miss one frame. Spreading
    // the whole gap over later frames would first pull the actor back.
    // Spend only time already withheld from this step, along the stick,
    // and leave the heading clock and the next frame's ramp alone.
    fn reconcile(&mut self, delta: [f32; 2], ms: u64, dt: u64, observed: [f32; 2]) -> [f32; 2] {
        let len = delta[0].hypot(delta[1]);
        if ms == 0 || ms >= dt || dt > 50 || self.carry == 0 || !len.is_finite() || len <= 0.001 { return delta; }
        let [f, r] = delta.map(|x| x / len);
        let [x, y] = observed;
        let ahead = x * f + y * r;
        let side = x * r - y * f;
        if !(ahead > len && ahead <= 0.25 && side.abs() <= 0.003) { return delta; }
        // Aim for half a normal stride past the observed position, up
        // to the elapsed time. The regular sweep still resolves contact.
        let needed = ((ahead / len - 0.5) * ms as f32).ceil() as u64;
        let extra = needed.min(dt - ms).min(self.carry);
        self.carry -= extra;
        delta.map(|x| x * ((ms + extra) as f32 / ms as f32))
    }

    // 'wish' is the full camera-relative displacement in 100 ms. Its
    // length accounts for the dead zone and partial stick pressure.
    fn elapsed(&mut self, frame: Option<u32>, dt: u64, wish: [f32; 2]) -> u64 {
        let gap = frame.zip(self.frame).map_or(1, |(n, p)| n.wrapping_sub(p));
        self.frame = frame;
        if self.period == 0. { self.period = 1000. / 60.; }
        if (1..=3).contains(&gap) && (1..=70).contains(&dt) {
            let observed = dt as f32 / gap as f32;
            self.period += (observed.clamp(6., 50.) - self.period) * 0.125;
        }
        let [x, y] = wish;
        if (x == 0. && y == 0.) || !x.is_finite() || !y.is_finite() {
            self.stop();
            return 0;
        }
        if dt == 0 { return 0; }
        let [a, b] = self.last;
        let change = (x - a).hypot(y - b);
        let continuing = change < 0.25 * x.hypot(y);
        let limit = (self.period * 1.25).ceil().clamp(12., 50.) as u64;
        let ms = if gap > 3 || dt > 75 {
            // Resume from a pause without replaying the missed walk.
            self.carry = 0;
            dt.min(self.period.round() as u64)
        } else {
            let owing = dt + if continuing { self.carry } else { 0 };
            // A missed sample used to jump straight to the maximum
            // stride, then drop back just as abruptly. Ease the surplus
            // out over about 100 ms, scaling with the frame rate. Only
            // time is smoothed. The current stick picks the direction.
            let ms = if continuing && owing as f32 > self.period {
                let extra = (owing as f32 - self.period) * self.period / 100.;
                let ramp = (self.period / 17.).round().max(1.) as u64;
                owing.min(limit).min((self.period + extra).ceil() as u64)
                    .min(self.previous_ms.max(self.period.floor() as u64) + ramp)
            } else {
                owing.min(limit)
            };
            // A new direction begins now. No credit for the time before
            // the first sample of that direction, or for blocked travel.
            self.carry = if continuing { (owing - ms).min(35) } else { 0 };
            ms
        };
        self.last = wish;
        self.previous_ms = ms;
        self.moving += 1;
        self.trimmed += u32::from(ms < dt);
        self.peak_ms = self.peak_ms.max(dt);
        self.applied_ms = self.applied_ms.max(ms);
        ms
    }

    fn report(&mut self) {
        let busy = BUSY_FRAMES.swap(0, std::sync::atomic::Ordering::Relaxed);
        if self.moving > 0 || busy > 0 {
            tracing::info!("cruise steering: {} moving, {} smoothed, peak {} ms, applied {} ms, rise {:.4} m, world busy {busy}",
                self.moving, self.trimmed, self.peak_ms, self.applied_ms, self.peak_rise);
        }
        self.moving = 0;
        self.trimmed = 0;
        self.peak_ms = 0;
        self.applied_ms = 0;
        self.peak_rise = 0.;
    }
}

pub(super) struct Watch {
    control: routes::Control,
    pace: Pace,
    trace_back: bool,
    trial: Option<usize>,
    survey_start: u64,
    path: u8,
    pub(super) ride: car::Ride,
    lag: Option<u64>,
    at: [f32; 2],
    last: u64,
    input_frame: u64,
    input_samples: u32,
    sample: ([f32; 3], u64),
    next_log: u64,
    trace: bool,
    plate_z: f32,
}

pub(super) fn helm_error(b: [f32; 3], h: f32, contact: [f32; 3], heading: f32) -> f32 {
    if !contact.iter().chain(&b).all(|v| v.is_finite()) || !h.is_finite() || !heading.is_finite()
        || flat(b, contact) > 3.0 || (contact[2] - super::PROMENADE_Z).abs() > 1.0 {
        return f32::INFINITY;
    }
    let (s, c) = (h - heading).sin_cos();
    s.atan2(c).abs().to_degrees()
}

impl Watch {
    pub(super) fn passenger_at(&self) -> Option<[f32; 2]> {
        self.manual().then_some(self.at)
    }

    fn manual(&self) -> bool {
        self.path == 0 && self.trial.is_none() && !self.ride.moving()
    }

    pub(super) fn film_step(&self) -> Option<(usize, [f32; 2])> {
        let n = self.trial?;
        (self.path == 6 && (30..=55).contains(&n)).then_some((n, self.at))
    }

    fn following(&mut self, b: [f32; 3], h: f32, contact: [f32; 3], heading: f32, now: u64) -> bool {
        let delta = helm_error(b, h, contact, heading);
        if delta < 5.0 {
            self.lag = None;
            return true;
        }
        // The first page of props can briefly stall a rudder update.
        // The 3 m origin guard above still rejects separation immediately.
        let limit = if walkway::enabled() { 22.5 } else { 15. };
        delta < limit && now.saturating_sub(*self.lag.get_or_insert(now)) < 350
    }

    /// Use the actual player and floor read back from the game. Targets
    /// supplied to the rig alone cannot verify movement or footing.
    fn check(&mut self, b: [f32; 3], floor: [f32; 3], p: [f32; 3], now: u64) -> Option<&'static str> {
        if !floor.iter().chain(p.iter()).all(|v| v.is_finite()) {
            return Some("invalid place");
        }
        if flat(b, floor) > 3.0 || (floor[2] - self.plate_z).abs() > 1.8 {
            return Some("deck out of line");
        }
        if p[2] < -0.15 || p[2] > 4.5 {
            return Some("lost footing");
        }
        let elapsed = now.saturating_sub(self.sample.1);
        let distance = flat(p, self.sample.0);
        if elapsed >= 500 {
            self.sample = (p, now);
            // Running can exceed the old 4 m/s guard. Credit only travel
            // accepted by the deck with an active control this interval.
            let travel = std::mem::take(&mut self.pace.travel);
            if distance > 0.45 + (0.004 * elapsed as f32).max(travel) {
                return Some("sliding on deck");
            }
        }
        None
    }
}

// A long walk can put the passenger outside the circle around the
// original lift. Keep the departure and skip checks near the walker.
pub(super) fn passenger(w: &World, b: [f32; 3], h: f32) -> [f32; 3] {
    let center = super::levels::center(w, b, h);
    match (&w.levels, &w.walk) {
        (Some(l), Some(watch)) if l.support().is_some() && (walkway::joined(l.at) || routes::active(w)) =>
            world(center, h, watch.at, center[2]),
        _ => center,
    }
}

pub(super) fn release(w: &mut World) {
    if w.walk.take().is_some() {
        stretch::rig_walk(w.boat, None, 0);
        tracing::info!("cruise deck: back on the level plate");
    }
}

// Read the same underlying look axes as the left-stick solver even
// while a script camera is rendering. This keeps the two bearings aligned.
pub(in crate::shoprooms) unsafe fn look(image: usize) -> Option<(f32, f32)> {
    let addr = image + CAMERA_ROTATION;
    if addr == 0 { return None; }
    let [pitch, _, yaw] = unsafe { unplace(&call(addr, &[2])) };
    (pitch.is_finite() && yaw.is_finite()).then(|| (pitch, yaw_radians(yaw)))
}

fn yaw_radians(yaw: f32) -> f32 {
    if yaw.abs() > std::f32::consts::TAU + 0.01 { yaw.to_radians() } else { yaw }
}

// The maker starts and ends each ride, but its callback can be hundreds
// of milliseconds apart while sailing. Integrate the car floor and the
// passenger together on the same accepted frames as manual walking.
fn lift_frame(
    watch: &mut Watch, stop: super::levels::Stop, mut step: stretch::Walk, now: u64,
) -> Option<stretch::Walk> {
    let (entity, _) = step.car?;
    if !step.riding || !watch.ride.moving() { return None; }
    // A 40 ms cap keeps the largest change below 12 cm, even on a stall.
    let dt = now.saturating_sub(watch.input_frame).min(40);
    watch.input_frame = watch.input_frame.max(now);
    watch.ride.advance(stop, walkway::add(step.offset, step.step), dt);
    let level = watch.ride.floor(stop);
    let z = level - PLATE_TOP;
    step.rise = z - step.z;
    step.z = z;
    step.car = Some((entity, level));
    Some(step)
}

// Follow actual engine locomotion when the ship is stopped. Reject large
// discontinuities (teleports, respawns) instead of dragging the floor away.
fn native_delta(player: [f32; 3], boat: [f32; 3], h: f32, from: [f32; 2]) -> [f32; 2] {
    let [fw, rt, _] = local(player, boat, h);
    let d = [fw - from[0], rt - from[1]];
    if d[0].hypot(d[1]) <= 1.25 { d } else { [0.; 2] }
}

// At sea, the game sometimes keeps facing the last world target after
// carriage. Turn through the short arc, respecting aim and weapon selection.
pub(in crate::shoprooms) fn turn_toward(read: f32, goal: f32, dt: u64) -> Option<f32> {
    if !read.is_finite() || !goal.is_finite() || dt == 0 { return None; }
    let (s, c) = (goal - read).sin_cos();
    let error = s.atan2(c);
    let limit = dt.min(50) as f32 * 0.001 * 540_f32.to_radians();
    (error.abs() > 0.015).then(|| read + error.clamp(-limit, limit))
}

pub(in crate::shoprooms) fn grounded(player_z: f32, plate_z: f32) -> bool {
    (player_z - (plate_z + PLATE_TOP + 1.)).abs() < 0.15
}

// A can mean jump and L3 can mean crouch or focus. Follow the actor's
// current task, never a guessed stick binding. Only an unavailable TASK
// reader warrants the legacy A fallback. An idle sample is valid.
pub(in crate::shoprooms) fn fast_stride(gait: Option<[bool; 3]>, held_a: bool) -> bool {
    match gait {
        Some([walk, run, sprint]) => !walk && (run || sprint),
        None => held_a,
    }
}

// At the parked helm keep native walking, coasting and jumping intact.
// Pace returns zero for a released stick, dead zone or paused clock.
fn anchored_sprint(sprint: bool, free: bool, ms: u64, player_z: f32, plate_z: f32) -> bool {
    sprint && !free && ms > 0 && grounded(player_z, plate_z)
}

fn controlled_stride(wish: [f32; 2], h: f32, ms: u64, sprint: bool, free: bool) -> ([f32; 2], Option<(f32, u64)>) {
    let scale = if sprint && !free { 4.4 / 1.6 } else { 1. };
    let facing = (!free && ms > 0 && wish != [0.; 2]).then(|| (h - wish[1].atan2(wish[0]), ms));
    (wish.map(|v| v * (ms as f32 / 100.) * scale), facing)
}

fn stride(at: [f32; 2], delta: [f32; 2], mut advance: impl FnMut([f32; 2], [f32; 2]) -> [f32; 2]) -> [f32; 2] {
    // Narrow portals and rail corners need the same swept clearance when
    // running or skipping a frame as when walking at 60 Hz.
    let n = (delta[0].hypot(delta[1]) / 0.06).ceil().clamp(1., 24.) as usize;
    let piece = delta.map(|v| v / n as f32);
    (0..n).fold(at, |p, _| advance(p, piece))
}

// A sprint can advance almost 1.5 m during a half turn. Start with the
// pivot, then ease into the stride as the actor actually faces the stick.
// Only reduce this frame's translation. Keep the heading request alive
// even with the feet planted. Aim and airborne motion have no heading here.
fn align_stride(delta: [f32; 2], goal: Option<(f32, u64)>, heading: Option<f32>, native: bool, limit: f32)
    -> ([f32; 2], Option<(f32, u64)>)
{
    let normal = if native { None } else { goal };
    let (Some((yaw, _)), Some(read)) = (goal, heading) else { return (delta, normal); };
    let (sin, cos) = (yaw - read).sin_cos();
    let error = sin.atan2(cos).abs().to_degrees();
    if !error.is_finite() || error <= 10. { return (delta, normal); }
    let t = ((limit - error) / (limit - 10.)).clamp(0., 1.);
    let weight = t * t * (3. - 2. * t);
    (delta.map(|x| x * weight), goal)
}

// Resolve contact before asking the actor to turn. At a rail the floor
// mask can remove an entire component of a diagonal stride. Facing the
// original stick while taking the surviving step made the ped sidestep.
fn guided_stride(
    at: [f32; 2], delta: [f32; 2], h: f32, goal: Option<(f32, u64)>,
    heading: Option<f32>, native: bool, sea: Option<(&mut RailTurn, u64)>,
    mut advance: impl FnMut([f32; 2], [f32; 2], bool) -> [f32; 2],
) -> ([f32; 2], Option<(f32, u64)>) {
    if delta == [0.; 2] {
        if let Some((rail, _)) = sea { rail.0 = None; }
        return (at, align_stride(delta, goal, heading, native, 40.).1);
    }
    let mut travel = delta;
    let mut correct = false;
    if native && let (Some((yaw, ms)), Some(read)) = (goal, heading) && read.is_finite() {
        // Native footsteps can still follow the old animation through a
        // reversal. Keep their measured pace, but discard lateral momentum
        // while steering. A released stick, jump or aim keeps native motion.
        let speed = delta[0].hypot(delta[1]);
        let (s, c) = (h - yaw).sin_cos();
        if speed > 0.001 && c * delta[0] + s * delta[1] < 20_f32.to_radians().cos() * speed {
            let length = speed.min(0.0016 * ms as f32);
            travel = [c * length, s * length];
            correct = true;
        }
    }
    let end = stride(at, travel, |p, d| advance(p, d, !native));
    let accepted = walkway::sub(end, at);
    let mut face = goal;
    if let (Some((_, ms)), Some(read)) = (goal, heading)
        && read.is_finite() && (accepted[0] - travel[0]).hypot(accepted[1] - travel[1]) > 0.0001
        && accepted[0].hypot(accepted[1]) > 0.15 * travel[0].hypot(travel[1])
    {
        // A complete block or tiny tangent keeps the original turn request.
        face = Some((h - accepted[1].atan2(accepted[0]), ms));
        correct = true;
    }
    // When the moving floor clips a diagonal, turn immediately but ease
    // into and out of the surviving step within 20 degrees of its yaw.
    let limit = sea.map_or(40., |(rail, now)| {
        let yaw = goal.filter(|_| heading.is_some_and(f32::is_finite)).map(|(yaw, _)| yaw);
        rail.limit(now, yaw, correct)
    });
    let (aligned, command) = align_stride(accepted, face, heading, native && !correct, limit);
    let next = if aligned == accepted {
        end
    } else if aligned == [0.; 2] {
        at
    } else {
        // The shorter path may cut a different corner. Sweep it too, without
        // asking the automatic doorway guide for another change of course.
        stride(at, aligned, |p, d| advance(p, d, false))
    };
    (next, command)
}

// For a human walker, integrate the stick once per accepted frame.
// RIG is already held here. Never wait for WORLD or call back into the rig.
pub(in crate::shoprooms) unsafe fn passenger_frame(
    image: usize, boat: [u64; 2], mut step: stretch::Walk, h: f32, now: u64, frame: Option<u32>,
    (stick, sprint, free_aim): ([f32; 2], bool, bool), anchored: Option<([f32; 3], [f32; 3])>,
    actor: Option<[u64; 2]>, helm_pivot: bool, sailing_from: Option<[f32; 3]>,
) -> Option<(stretch::Walk, Option<(f32, u64)>)> {
    if step.support.is_none() { return None; }
    let Ok(mut lock) = super::WORLD.try_lock() else {
        BUSY_FRAMES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        return None;
    };
    let w = &mut *lock;
    if w.boat != boat || w.mode != super::Mode::Deck || w.walk_failed || w.ashore
        || w.travel.is_some() || w.pilot.is_some() || w.put_at.is_some() || w.act.is_some()
        || w.sail.is_some_and(|(_, skip)| skip) { return None; }
    let l = w.levels.as_ref()?;
    let stop = l.at;
    let watch = w.walk.as_mut()?;
    if !walkway::joined(stop) || l.support() != step.support { return None; }
    if step.riding {
        if step.car.map(|c| c.0) != l.car_handle() { return None; }
        return lift_frame(watch, stop, step, now).map(|pose| (pose, None));
    }
    if !watch.manual() { return None; }
    let dt = now.saturating_sub(watch.input_frame);
    watch.input_frame = watch.input_frame.max(now);
    watch.input_samples = watch.input_samples.saturating_add(1);
    if watch.trace {
        let back = larp_hle::settings::shop::b_down();
        if back != watch.trace_back {
            watch.trace_back = back;
            let here = walkway::add(stop.offset(), watch.at);
            tracing::info!("walk trial: B held {back} at {here:.2?}");
        }
    }
    let wish = if stick[0].hypot(stick[1]) > 0.18 && !crate::shopclock::standing() {
        let camera = yaw_radians(unsafe { unplace(&call(image + CAMERA_ROTATION, &[2])) }[2]);
        self::step([0.; 2], stick, camera, h, 100)
    } else { [0.; 2] };
    let missed_one = frame.zip(watch.pace.frame).is_some_and(|(f, prev)| f.wrapping_sub(prev) == 2);
    let previous_gait = watch.pace.sea_sprint;
    let ms = watch.pace.elapsed(frame, dt, wish);
    let at = walkway::add(stop.offset(), watch.at);
    // An anchored hull still has a moving support outside the fixed
    // helm. Reading its displacement as a stride feeds it back next frame.
    let native = anchored.filter(|(player, _)| stretch::flat_helm(step)
        && !anchored_sprint(sprint, free_aim, ms, player[2], step.z));
    let (requested, goal) = controlled_stride(wish, h, ms, sprint, free_aim);
    let sample = actor.filter(|_| goal.is_some()).and_then(|me| {
        // SAFETY: the rig's current passenger, before any carry or rotation.
        let p = anchored.map(|(p, _)| p).unwrap_or_else(|| unsafe {
            unplace(&call(image + GET_COORDS, &[me[0], me[1], 1]))
        });
        grounded(p[2], step.z).then(|| (p, unsafe {
            f32::from_bits(call(image + super::GET_HEADING, &me)[0] as u32)
        }))
    });
    let heading = sample.map(|(_, yaw)| yaw);
    let pivot = watch.pace.pivot_stride(now, helm_pivot && native.is_some() && !sprint && !free_aim, goal, heading);
    if pivot && watch.trace {
        tracing::info!("cruise rail pivot: {now} walk true");
    }
    let native = native.filter(|_| !pivot);
    let aligned = heading.zip(goal).is_some_and(|(read, (yaw, _))|
        (read - yaw).cos() >= 10_f32.to_radians().cos());
    watch.pace.sea_sprint = (aligned && sailing_from.is_some() && anchored.is_none()).then_some(sprint);
    let delta = if let Some((player, boat)) = native {
        // Preserve the native stride and coasting at the stationary helm.
        watch.pace.stop();
        native_delta(player, boat, h, at)
    } else if missed_one && watch.pace.carry > 0 && previous_gait == Some(sprint)
        && watch.pace.sea_sprint == previous_gait
        && let (Some([x, y, yaw]), Some((player, _))) = (sailing_from, sample)
        && (walkway::height(stop, walkway::add(at, controlled_stride(wish, h, dt, sprint, false).0))
            - PLATE_TOP - step.z).abs() < 0.001
    {
        // The current hull already includes this frame's sailing and
        // turn. Measure the feet against the last *displayed* hull.
        let observed = native_delta(player, [x, y, 0.], yaw, at);
        watch.pace.reconcile(requested, ms, dt, observed)
    } else {
        requested
    };
    let door = l.car_handle().is_some();
    let sea = if anchored.is_none() {
        Some((&mut watch.pace.rail, now))
    } else {
        watch.pace.rail.0 = None;
        None
    };
    let (actual, facing) = guided_stride(watch.at, delta, h, goal, heading, native.is_some(), sea, |from, d, guide| {
        let to = if guide && !pivot {
            walkway::manual_advance(stop, from, d, door)
        } else {
            walkway::advance(stop, from, d, door)
        };
        unsafe { l.around_seats(image, from, to) }
    });
    if delta != [0.; 2] {
        let accepted = walkway::sub(actual, watch.at);
        watch.pace.contact(delta, accepted);
        if ms > 0 {
            watch.pace.travel += accepted[0].hypot(accepted[1]);
        }
        watch.at = actual;
    }
    let at = walkway::add(stop.offset(), watch.at);
    step.offset = stop.offset();
    step.step = watch.at;
    step.enclosed = stop.enclosed();
    step.car = l.car_handle().map(|e| (e, watch.ride.floor(stop)));
    step.followers = l.followers(at, false);
    let z = walkway::height(stop, at) - PLATE_TOP;
    step.rise = (z - step.z).clamp(-0.35, 0.35);
    if ms > 0 { watch.pace.peak_rise = watch.pace.peak_rise.max(step.rise.abs()); }
    step.z = z;
    Some((step, facing))
}

// The ends of a landing barge stand 1.37 m above its walking
// surface. At f=14.23 and 20.55 the opposite landing put that
// lip across the theatre steps and forced a persistent crouch.
// Slide just the neighbouring plate along the stair axis. Keep
// its flat centre under the route and its origin unchanged at
// the handoff, where both landings are within 10.65 metres.
pub(in crate::shoprooms) fn landing_origin(w: stretch::Walk, [f, r]: [f32; 2]) -> f32 {
    use super::levels::Stop;
    if w.riding || w.offset == [f, r] { return f; }
    if w.enclosed {
        // The passage plate also has a raised end. At F -112.76 its
        // lip crossed the stairs 1.37 m above the passenger's feet.
        // Move only the other landing. Both origins match their fixed
        // positions throughout the handoff at the foot of the stairs.
        let pair = [stretch::AFT_LOBBY, stretch::AFT_PASSAGE];
        if pair.contains(&w.offset) && pair.contains(&[f, r]) {
            let x = w.offset[0] + w.step[0];
            return f.clamp(x - 10.8, x + 10.8);
        }
        return f;
    }
    let stairs = Stop::Outside(0).offset();
    let theatre = Stop::Outside(1).offset();
    if (w.offset == stairs && [f, r] == theatre) || (w.offset == theatre && [f, r] == stairs) {
        let [x, y] = walkway::add(w.offset, w.step);
        if (9.0..=28.0).contains(&x) && (9.5..=11.5).contains(&y) {
            return f.clamp(x - 10.8, x + 10.8);
        }
    }
    f
}

// Trace mode only. Use the same player exclusion, hit mask and result
// buffers for the floor check and for testing clearance above the stairs.
pub(in crate::shoprooms) unsafe fn vertical_probe(
    image: usize, me: [u64; 2], [x, y, _]: [f32; 3], from: f32, to: f32,
) -> (u32, bool, f32, [u64; 2]) {
    let a = super::place([x, y, from]);
    let b = super::place([x, y, to]);
    let (mut hit, mut end, mut normal, mut ent) = ([0u64; 4], [0u64; 4], [0u64; 4], [0u64; 4]);
    // SAFETY: on the script thread with a live player and four output buffers.
    let status = unsafe {
        let ray = call(image + super::super::LOS_PROBE, &[a[0], a[1], b[0], b[1], 511, me[0], me[1], 0])[0];
        call(image + super::super::SHAPE_RESULT, &[ray, hit.as_mut_ptr() as u64,
            end.as_mut_ptr() as u64, normal.as_mut_ptr() as u64, ent.as_mut_ptr() as u64, 0])[0] as u32
    };
    (status, hit[0] & 255 != 0, unplace(&end)[2], [ent[0], ent[1]])
}

/// Called only on deck during the captain's open-water legs. Caller
/// supplies the live player, boat and plate on the maker thread.
pub(super) unsafe fn walk(image: usize, w: &mut World, me: [u64; 2], b: [f32; 3], h: f32, p: [f32; 3], now: u64) {
    // A private helm run has just one real support underfoot. Never
    // create a virtual stride target or use the mapped route recovery.
    if w.walk_failed || stretch::native_helm() || routes::trial() || routes::active(w) {
        return;
    }
    // arrive() changes Riding into Leaving before the floor check. Publish
    // that final pose even though the next step is under manual control.
    let was_riding = w.walk.as_ref().is_some_and(|watch| watch.ride.moving());
    // Keep both the target and the last measured foot position in
    // the new local frame. No player movement occurs at a handoff.
    if let (Some(l), Some(watch)) = (&mut w.levels, &mut w.walk) {
        if l.support().is_some() && walkway::joined(l.at) {
            let next = watch.ride.arrive(l.at)
                .unwrap_or_else(|| walkway::nearest(walkway::add(l.at.offset(), watch.at), l.at));
            if next != l.at {
                let shift = walkway::sub(l.at.offset(), next.offset());
                watch.at = walkway::add(watch.at, shift);
                watch.sample.0[0] += shift[0];
                watch.sample.0[1] += shift[1];
                l.handoff(next);
            }
        }
    }
    let (stop, e, plate_z) = super::levels::walking(w);
    let support = w.levels.as_ref().filter(|_| walkway::joined(stop)).and_then(|l| l.support());
    let hull = super::port_copy().then(|| unsafe { hull_pose(image, w.ship) });
    let (contact, heading) = hull.map_or((b, h), |(origin, yaw, _, _)| (origin, yaw));
    let center = stop.center(contact, heading);
    let active = w.levels.as_ref().filter(|_| support.is_some());
    let car = active.and_then(|l|l.car_handle());
    let level = |step, ride:car::Ride| if ride.moving() {
        ride.floor(stop)-PLATE_TOP
    } else if support.is_some() {
        walkway::height(stop, walkway::add(stop.offset(), step)) - PLATE_TOP
    } else { plate_z };
    let position = |step, ride:car::Ride| Some(stretch::Walk {
        offset: stop.offset(), step, z: level(step,ride), enclosed: stop.enclosed() || ride.moving(), support, rise: 0.,
        car: car.map(|e|(e,ride.floor(stop))), riding:ride.moving(),
        followers: active.map_or([[0; 2]; 4], |l| l.followers(walkway::add(stop.offset(), step), ride.moving())),
    });
    let v = w.boat;
    // SAFETY: live handles on the script thread, as in the ship's tick.
    unsafe {
        let mut floor = unplace(&call(image + GET_COORDS, &[e[0], e[1], 1]));
        // Keep the horizontal frame of the departure landing until the
        // ride completes. Measure height at the moving elevator itself.
        let in_transit = w.walk.as_ref().is_some_and(|watch|watch.ride.moving());
        if let Some([a,b]) = car.filter(|_|in_transit) {
            floor[2] = unplace(&call(image + GET_COORDS, &[a,b,1]))[2]-PLATE_TOP;
        }
        // Near the aft stairs the hidden lobby rim slides sideways.
        // Keep the same ship axes for player measurements as the room
        // and doorway, while still checking the real plate and height.
        let reference = if support.is_some() && stop.offset() == stretch::AFT_LOBBY && !in_transit {
            [center[0], center[1], floor[2]]
        } else { floor };
        let point = local(p, reference, heading);
        if w.walk.is_none() {
            let setting = switch("LARP_CRUISE_WALK");
            if setting.as_deref() == Some("0") || image + CAMERA_ROTATION == 0 {
                w.walk_failed = true;
                tracing::info!("cruise deck: original rig selected");
                return;
            }
            // A lift can still report the old position on its first tick.
            if flat(p, center) > 16.0 || (point[2] - 1.0).abs() > 2.0 || b[2].abs() > 2.0 || !point.iter().all(|v| v.is_finite()) {
                return;
            }
            let at = [point[0], point[1]];
            if !stretch::rig_walk(v, position(at,car::Ride::Ready), now) {
                return;
            }
            let path = if setting.as_deref()==Some("1") && switch("LARP_CRUISE_TEST").is_some() {
                switch("LARP_CRUISE_PATH").and_then(|v|v.parse().ok()).unwrap_or(0)
            } else {0};
            w.walk = Some(Watch { control: routes::Control::Waiting, pace: Pace::default(), trace_back: false, trial: None, survey_start: now, path, ride: car::Ride::Ready, lag: None, at, plate_z, last: now, input_frame: now, input_samples: 0, sample: (point, now), next_log: now, trace: setting.as_deref() == Some("1") });
            tracing::info!("cruise deck: walking on the level floor");
        }
        let Some(watch) = &mut w.walk else { return };
        if watch.trace && support.is_some() && watch.trial.is_none()
            && (w.voyage.is_some() || watch.path == walkway::INTERIOR_SURVEY)
            && match watch.path {
                1 | 3 => !walkway::lower(stop),
                2 => walkway::lower(stop),
                4 | 6 => car.is_some(),
                5 | walkway::INTERIOR_SURVEY => car::forward_enabled() && car.is_some(),
                _ => false,
            } {
            watch.trial = Some(0);
            tracing::info!("walk trial: starting from {}", stop.title());
        }
        // Compare probes with the plate just applied by the frame pass.
        // The next command may still be a full step ahead on stairs.
        let plate_z = stretch::rig_floor(v).unwrap_or_else(|| level(watch.at, watch.ride));
        watch.plate_z = plate_z;
        let mut failure = watch.check(center, floor, point, now);
        if hull.is_some() && !watch.following(b, h, contact, heading, now) {
            failure = Some("hull detached from helm");
        }
        let dt = now.saturating_sub(watch.last);
        watch.last = now;
        let stick = if crate::shopclock::standing() { [0.0; 2] } else { larp_hle::settings::shop::walk_stick() };
        // As for a placed entity, a vector is two cells (x|y, z).
        let [pitch, _, yaw] = unplace(&call(image + CAMERA_ROTATION, &[2]));
        if watch.trace && watch.path == walkway::INTERIOR_SURVEY && watch.trial.is_some_and(|i| i <= 16) {
            tracing::info!("cruise look: yaw {yaw:.4} pitch {pitch:.4} lift {}", watch.ride.moving());
        }
        let camera = yaw_radians(yaw);
        if failure.is_none() {
            let previous = watch.at;
            // The frame pass owns elapsed time for the connected lifts.
            // A second tick here would double-count each maker interval.
            let aboard = support.is_some() && watch.ride.moving();
            watch.at = if aboard || (car.is_some() && watch.ride.advance(stop,walkway::add(stop.offset(),watch.at),dt)) {
                watch.at
            } else if support.is_some() && watch.manual() {
                watch.at
            } else if watch.path == walkway::INTERIOR_SURVEY
                && walkway::survey_hold(watch.trial, now.saturating_sub(watch.survey_start)) {
                watch.at
            } else if support.is_some() {
                let to = walkway::steer(stop, watch.at, stick, camera, heading, dt, &mut watch.trial, watch.path, car.is_some());
                active.map_or(to, |l| l.around_seats(image, watch.at, to))
            } else {
                stop.confine(watch.at, step(watch.at, stick, camera, heading, dt))
            };
            // The test driver animates the walk via ordinary pad input.
            // Turn the test actor to the doors while the lift controls
            // are locked. Normal play and every walking step are untouched.
            if watch.path == 6 && let Some(mark @ 30..=55) = watch.trial {
                let [df, dr] = walkway::sub(watch.at, previous);
                let ped = f32::from_bits(call(image + super::GET_HEADING, &me)[0] as u32);
                let riding = watch.ride.moving();
                if mark == 45 && stop == super::levels::Stop::Lobby
                    && let Some((aim, apply)) = super::film::face_exit(watch.ride, heading, ped, dt)
                {
                    let args = [me[0], me[1], super::f(aim)];
                    if apply { call(image + super::super::SET_ENTITY_HEADING, &args); }
                    call(image + super::super::SET_PED_DESIRED_HEADING, &args);
                }
                tracing::info!("ship film: mark {mark} df {df:.4} dr {dr:.4} yaw {camera:.5} hull {heading:.5} ped {ped:.5} riding {riding}");
            }
            // Publish only the boarding and arrival poses. Never overwrite
            // the frame clock with a second, slower stream of car commands.
            let riding = watch.ride.moving();
            if riding != was_riding {
                watch.input_frame = now;
                watch.pace.stop();
                watch.pace.frame = None;
            }
            if (support.is_none() || riding != was_riding || (!riding && !watch.manual()))
                && !stretch::rig_walk(v, position(watch.at,watch.ride), now) {
                failure = Some("deck unavailable");
            }
        }
        if watch.trace && support.is_some() {
            let here = walkway::add(stop.offset(), [point[0], point[1]]);
            let theatre = watch.manual() && (9.0..=23.0).contains(&here[0])
                && (8.0..=13.0).contains(&here[1])
                && (now >= watch.next_log || stick[0].hypot(stick[1]) > 0.18);
            // A floor hit alone missed a change in posture on the return
            // trip. Check both lift thresholds and the moving car.
            let lift = watch.path == walkway::INTERIOR_SURVEY && car.is_some()
                && (11.8..=14.2).contains(&here[1])
                && ((-125.0..=-120.5).contains(&here[0]) || (41.0..=45.5).contains(&here[0]));
            let lower_stair = walkway::lower(stop) && (-114.5..=-109.5).contains(&here[0])
                && (here[1] - 1.125).abs() < 0.5;
            // Some runs briefly lose standing height at the side of
            // the lobby plate or at the end of the helm plate. Sample
            // the approaches too, before the player reaches the lip.
            let lower_hall = walkway::lower(stop) && (-118.5..=-116.5).contains(&here[0])
                && (3.5..=8.).contains(&here[1]);
            let helm_lane = !stop.enclosed() && here[0].abs() <= 16. && here[1].abs() <= 14.
                && (here[0].abs() >= 4. || here[1].abs() >= 8.)
                && (now >= watch.next_log || stick[0].hypot(stick[1]) > 0.18);
            if theatre || lift || lower_stair || lower_hall || helm_lane {
                let z = plate_z + PLATE_TOP;
                let (state, hit, at, entity) = vertical_probe(image, me, p, z + 0.6, z + 2.2);
                let clear = state == 2 && !hit;
                let top = hit && entity == w.plate;
                let dz = if hit { at - z } else { 0. };
                tracing::info!("walk trial: headroom {clear} at {here:.2?} status {state} height {dz:.2} helm {top} handle {entity:x?} floor {z:.2} passenger {:.3}", p[2] - z);
            }
        }
        if failure.is_some() || now >= watch.next_log {
            if watch.manual() && support.is_some() {
                tracing::info!("cruise controls: {} manual frames, last {} ms ago", watch.input_samples, now.saturating_sub(watch.input_frame));
                if watch.trace { watch.pace.report(); }
                watch.input_samples = 0;
            }
            watch.next_log = now + if watch.trace { 1000 } else { 15_000 };
            if let Some((_, _, ship, yaw)) = hull {
                let gap = flat(center, floor);
                let feet = p[2] - (plate_z + PLATE_TOP);
                if let Some(l) = &w.levels {
                    if !l.measure(image, contact, heading, p, plate_z) { failure.get_or_insert("room out of line"); }
                }
                if let Some(l) = w.levels.as_ref().filter(|_| support.is_some() && watch.trace) {
                    let z = plate_z + PLATE_TOP;
                    let (status, hit, at, ent) = vertical_probe(image, me, p, z + 0.55, z - 0.55);
                    let here = walkway::add(stop.offset(), [point[0], point[1]]);
                    let floor_hit = status == 2 && hit && (at - z).abs() < 0.20 && l.contact(w.plate, ent);
                    if in_transit {
                        let on_car = floor_hit && car == Some(ent);
                        tracing::info!("walk trial: car floor {on_car} hit {at:.3} in {}",stop.title());
                    }
                    tracing::info!("walk trial: floor {floor_hit} at {here:.2?} height {feet:.3} hit {at:.2} handle {ent:x?}");
                }
                let model = call(image + super::super::GET_ENTITY_MODEL, &w.ship)[0];
                let foot = call(image + IS_PED_ON_FOOT, &me)[0] & 255 != 0;
                tracing::info!("port voyage: hull {model:#x} {:?} at {ship:.2?} yaw {:.1} gap {gap:.3} player height {feet:.3} on foot {foot}", w.ship, yaw.to_degrees());
            }
            tracing::info!("cruise deck: boat ({:.1} {:.1}) heading {:.1}, plate ({:.2} {:.2} {:.2}), player forward {:.2} right {:.2} above {:.2}, stick {:.2} {:.2}, camera raw {yaw:.3}, target {:.2} {:.2}", b[0], b[1], h.to_degrees(), floor[0], floor[1], floor[2], point[0], point[1], point[2], stick[0], stick[1], watch.at[0], watch.at[1]);
        }
        if let Some(why) = failure {
            hold(image, v);
            release(w);
            w.walk_failed = true;
            w.voyage = None;
            w.progress = None;
            remember(b, h);
            // Only catch a nearby walker. Never pull a departed player,
            // a vehicle, or a character in a death transition onto the ship.
            if flat(p, center) < 24.0 && p[2] > plate_z - 5.0
                && call(image + IS_PED_ON_FOOT, &me)[0] & 0xff != 0
                && call(image + DEAD_OR_DYING, &[me[0], me[1], 1])[0] & 0xff == 0
            {
                if let Some(l) = w.levels.as_mut().filter(|l| l.at.on_lift_deck()) {
                    if l.recover(image, me, b, h, w.plate) {
                        l.at = super::levels::Stop::Top;
                    } else {
                        w.ashore = true;
                    }
                } else {
                    put(image, me, [b[0], b[1], super::plate_z() + PLATE_TOP], h.to_degrees());
                }
            }
            w.notice = Some(("The captain stopped the ship. Choose a destination again to sail without walking.".to_owned(), now + 7000));
            tracing::warn!("cruise deck: stopped and restored the original rig ({why})");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use super::super::{PLATE_Z, PORT_OFFSET, PORT_TURN, PORT_ORIGIN_Z};

    #[test]
    fn port_promenade_stays_over_the_plate_while_turning() {
        let center = [424.0, -254.0, 0.0];
        for angle in [270_f32, 0., 60., 180., 359.5] {
            let h = angle.to_radians();
            let pivot = world(center, h, PORT_OFFSET, PORT_ORIGIN_Z);
            if angle == 270.0 {
                assert!(flat(pivot, [390.0, -262.0, 0.0]) < 0.001);
                assert_eq!(angle + PORT_TURN, 114.0);
            }
            assert!(flat(world(pivot, h, [34., -8.], 0.), center) < 0.001);
        }
    }

    const PLATE: [f32; 3] = [0.0, 0.0, PLATE_Z];

    #[test]
    fn theatre_turn_keeps_matched_hull_and_plate_but_rejects_detachment() {
        let b = [2645.4, -3289.3, 0.04];
        let h = 333.5_f32.to_radians();
        let previous = h - 6.5_f32.to_radians();
        let pivot = world(b, previous, PORT_OFFSET, PORT_ORIGIN_Z);
        let (contact, heading) = anchor(pivot, previous + PORT_TURN.to_radians());
        let stop = super::super::levels::Stop::Outside(1);
        let plate = stop.center(b, previous);
        assert!(flat(plate, stop.center(b, h)) > 3.);
        assert!(flat(plate, stop.center(contact, heading)) < 0.001);
        let mut w = watch();
        assert!(w.following(b, h, contact, heading, 100));
        assert!(w.following(b, h, contact, h, 200));
        assert!(w.following(b, h, contact, heading, 700));
        assert!(!w.following(b, h, contact, heading, 1050));
        assert!(!w.following(b, h, [b[0]+4., b[1], contact[2]], h, 1100));
        assert!(!w.following(b, h, contact, f32::NAN, 1200));
    }

    #[test]
    fn manual_input_uses_frame_time_and_stops_for_trials_and_rides() {
        let mut w = watch();
        assert!(w.manual());
        let mut at = [0.; 2];
        let wish = [0.16, 0.];
        for (i, now) in [17, 33, 50, 67, 83, 100].into_iter().enumerate() {
            let ms = w.pace.elapsed(Some(i as u32), now - w.input_frame, wish);
            w.input_frame = now;
            at = step(at, [0., 1.], 0., 0., ms);
            assert!((at[0] - 0.0016 * now as f32).abs() < 1e-5);
        }
        assert_eq!(w.pace.elapsed(Some(6), 0, wish), 0);
        assert!(w.pace.elapsed(Some(7), 4900, wish) <= 17);
        assert_eq!(w.pace.elapsed(Some(8), 16, wish), 16);
        w.trial = Some(0);
        assert!(!w.manual());
        w.trial = None;
        w.path = 6;
        assert!(!w.manual());
        w.path = 0;
        w.ride = car::Ride::Riding(1);
        assert!(!w.manual());
    }

    #[test]
    fn missed_promenade_step_uses_only_withheld_time_on_the_displayed_hull() {
        let from = [-31.327, -4.486];
        let b = [2945., -1554., 0.];
        for (wish, sprint, advanced) in [([-0.16, 0.], true, 0.130), ([-0.113, 0.], false, 0.029)] {
            let mut pace = Pace::default();
            pace.elapsed(Some(5217), 16, wish);
            let ms = pace.elapsed(Some(5219), 36, wish);
            assert_eq!(ms + pace.carry, 36);
            let (delta, goal) = controlled_stride(wish, -3.13, ms, sprint, false);
            let player = world(b, 3.139, [from[0] - advanced, from[1] + 0.001], 37.);
            let observed = native_delta(player, b, 3.139, from);
            let corrected = pace.reconcile(delta, ms, 36, observed);
            assert!(-delta[0] < advanced && -corrected[0] > advanced);
            assert_eq!(corrected[1], 0.);
            let applied = 36 - pace.carry;
            assert!((controlled_stride(wish, -3.13, applied, sprint, false).0[0] - corrected[0]).abs() < 1e-6);
            assert_eq!(goal.unwrap().1, ms);
            assert_eq!(pace.previous_ms, ms);
            let next = pace.elapsed(Some(5220), 15, wish);
            assert_eq!(applied + next + pace.carry, 51);
        }
    }

    #[test]
    fn sideways_motion_teleports_pauses_and_contact_do_not_buy_extra_distance() {
        let mut pace = Pace { carry: 12, ..Pace::default() };
        let delta = [0., 0.067];
        for observed in [[0.004, 0.13], [0., -0.13], [0., 0.02], [0., 0.26], [0., f32::NAN]] {
            assert_eq!(pace.reconcile(delta, 17, 33, observed), delta);
        }
        assert_eq!(pace.reconcile(delta, 17, 51, [0., 0.13]), delta);
        assert_eq!(pace.carry, 12);
        let allowed = pace.reconcile(delta, 17, 33, [0., 0.13]);
        assert!((allowed[1] - 0.067 * 29. / 17.).abs() < 1e-6);
        assert_eq!(pace.carry, 0);
        pace.contact(allowed, [0., 0.01]);
        assert_eq!(pace.reconcile(delta, 17, 33, [0., 0.13]), delta);
    }

    #[test]
    fn skipped_frames_on_lower_stairs_keep_full_travel_without_a_double_step() {
        use super::super::levels::Stop;
        for dir in [1., -1.] {
            let stop = Stop::Lobby;
            let mut pace = Pace::default();
            let start = if dir > 0. { -113.9 } else { -110.55 };
            let mut p = [start, 1.125];
            let mut frame = u32::MAX - 4;
            let mut time = 0;
            let mut peak = 0.0f32;
            for i in 0..96 {
                let (gap, dt) = match i {
                    22 | 61 => (2, 33),
                    34 | 75 => (3, 50),
                    _ => (1, if i % 3 == 0 { 16 } else { 17 }),
                };
                time += dt;
                frame = frame.wrapping_add(gap);
                let ms = pace.elapsed(Some(frame), dt, [dir * 0.16, 0.]);
                let before = walkway::height(stop, p);
                let delta = [dir * ms as f32 * 0.0016, 0.];
                let to = walkway::advance(stop, walkway::sub(p, stop.offset()), delta, true);
                p = walkway::add(to, stop.offset());
                peak = peak.max((walkway::height(stop, p) - before).abs());
            }
            assert!(peak > 0.02 && peak < 0.03, "peak {peak}");
            assert!((p[0] - start - dir * time as f32 * 0.0016).abs() < 0.001, "{p:?}");
            assert_eq!(pace.carry, 0);
        }
    }

    #[test]
    fn missed_frames_never_push_after_stopping_turning_or_hitting_a_wall() {
        let forward = [0.16, 0.];
        for next in [[0., 0.], [-0.16, 0.], [0., 0.16], [0.04, 0.], forward] {
            let mut pace = Pace::default();
            assert_eq!(pace.elapsed(Some(1), 17, forward), 17);
            assert!(pace.elapsed(Some(4), 50, forward) < 23);
            assert!(pace.carry > 0);
            if next == forward { pace.stop(); }
            assert_eq!(pace.elapsed(Some(5), 16, next), if next == [0.; 2] { 0 } else { 16 });
            assert_eq!(pace.carry, 0);
        }
    }

    #[test]
    fn rail_grazes_keep_stride_but_a_blocked_step_drops_the_remainder() {
        for dir in [1., -1.] {
            let mut pace = Pace::default();
            let wish = [dir * 0.15, 0.03];
            assert_eq!(pace.elapsed(Some(1), 17, wish), 17);
            pace.contact([dir * 0.0255, 0.0051], [dir * 0.0255, 0.]);
            assert_eq!(pace.elapsed(Some(3), 33, wish), 18);
            assert!(pace.carry > 0);
            pace.contact([dir * 0.027, 0.0054], [0., 0.0054]);
            assert_eq!(pace.carry, 0);
            assert_eq!(pace.elapsed(Some(4), 16, wish), 16);
        }
    }

    #[test]
    fn clustered_gaps_ramp_up_and_pay_back_without_a_speed_burst() {
        let mut pace = Pace::default();
        let mut frame = 0u32;
        let mut total = 0;
        let mut moved = 0;
        let mut previous = 17;
        for i in 0..64 {
            let gap = if matches!(i, 10 | 12 | 27) { 2 } else { 1 };
            frame += gap;
            let dt = if gap == 2 { 33 } else { 17 };
            let ms = pace.elapsed(Some(frame), dt, [0.08, 0.]);
            assert!(ms.abs_diff(previous) <= 1, "sample {i}: {previous} to {ms}");
            total += dt;
            moved += ms;
            previous = ms;
        }
        assert_eq!(total, moved);
        assert_eq!(pace.carry, 0);
    }

    #[test]
    fn a_short_frame_does_not_make_the_next_stride_start_from_zero() {
        let mut pace = Pace::default();
        let mut total = 0;
        let mut moved = 0;
        for frame in 0..48 {
            let dt = match frame { 8 => 1, 9 => 33, _ => 17 };
            let ms = pace.elapsed(Some(frame), dt, [0.16, 0.]);
            if frame > 8 { assert!((16..=22).contains(&ms), "{frame}: {ms}"); }
            total += dt;
            moved += ms;
        }
        assert_eq!(total, moved);
    }

    #[test]
    fn slower_continuous_presentation_keeps_walking_speed() {
        for dt in [8, 16, 22, 33, 41, 50] {
            let mut pace = Pace::default();
            for i in 0..100 {
                let ms = pace.elapsed(Some(i), dt, [0.16, 0.]);
                if i >= 30 { assert_eq!(ms, dt); }
            }
        }
    }

    #[test]
    fn lift_clock_uses_frames_even_when_maker_calls_are_far_apart() {
        use super::super::levels::Stop;
        for (from, to) in [
            (Stop::Outside(2), Stop::Cabins), (Stop::Cabins, Stop::Outside(2)),
            (Stop::Top, Stop::Lobby), (Stop::Lobby, Stop::Top),
        ] {
            let mut w = watch();
            w.ride = car::Ride::Riding(0);
            let car = [1, 2];
            let mut step = stretch::Walk {
                offset: from.offset(), step: [0.; 2], enclosed: true, riding: true,
                z: w.ride.floor(from) - PLATE_TOP, car: Some((car, w.ride.floor(from))),
                followers: [[0; 2]; 4], support: Some([5, 6]), rise: 0.,
            };
            for frame in 1..=700 {
                step = lift_frame(&mut w, from, step, frame * 20).unwrap();
                assert!(step.rise.abs() < 0.059);
                assert!((step.z + PLATE_TOP - step.car.unwrap().1).abs() < 0.0001);
                if frame < 700 && frame % 15 == 0 {
                    assert!(w.ride.arrive(from).is_none());
                }
            }
            assert_eq!(w.ride.arrive(from), Some(to));
            assert!((step.z + PLATE_TOP - w.ride.floor(to)).abs() < 0.0001);
            assert!(lift_frame(&mut w, from, step, 14_020).is_none());
        }
    }

    #[test]
    fn stalled_or_repeated_callbacks_do_not_drop_or_repeat_a_lift_step() {
        use super::super::levels::Stop;
        let mut w = watch();
        w.ride = car::Ride::Riding(7_000);
        w.input_frame = 10;
        let level = w.ride.floor(Stop::Top);
        let step = stretch::Walk {
            offset: [0.; 2], step: [-123.25, 13.], enclosed: true, riding: true,
            z: level - PLATE_TOP, car: Some(([1, 2], level)), followers: [[0; 2]; 4],
            support: Some([5, 6]), rise: 0.,
        };
        let after = lift_frame(&mut w, Stop::Top, step, 500).unwrap();
        assert!(after.rise < -0.11 && after.rise > -0.12);
        assert_eq!(after.step, step.step);
        for now in [400, 500] {
            let repeated = lift_frame(&mut w, Stop::Top, after, now).unwrap();
            assert_eq!(repeated.rise, 0.);
            assert_eq!(repeated.car, after.car);
        }
    }

    fn watch() -> Watch {
        Watch { control: routes::Control::Waiting, pace: Pace::default(), trace_back: false, trial: None, survey_start: 0, path:0, ride:car::Ride::Ready, lag: None, at: [0.0; 2], last: 0, input_frame: 0, input_samples: 0, sample: ([0.0, 0.0, 0.9], 0), next_log: 0, trace: false, plate_z: PLATE_Z }
    }

    #[test]
    fn passenger_can_walk_three_metres_during_a_thirty_second_crossing() {
        let mut watch = watch();
        for step in 1..=60 {
            let x = step as f32 * 3.0;
            let floor = [x, 0.0, PLATE_Z];
            let walked = ((step as f32 - 24.0) * 0.75).clamp(0.0, 3.0);
            let p = local([x + walked, 0.0, PLATE_Z + PLATE_TOP + 0.9], floor, -std::f32::consts::FRAC_PI_2);
            assert_eq!(watch.check([x, 0.0, 0.0], floor, p, step * 500), None);
        }
        assert!((watch.sample.0[0] - 3.0).abs() < 0.001);
    }

    #[test]
    fn harbour_turn_keeps_an_off_centre_passenger_in_the_corridor() {
        let b = [2100., -2030., 0.3];
        let to = [150., -100.];
        for h in [0., 1.5, 3.14, 6.15] {
            let p = world(b, h, [5.2, -0.54], 19.58);
            for hd in [0., h, -2.8] {
                let target = relocate(p, b, h, to, hd);
                let [f, r, _] = local(target, [to[0], to[1], 0.], hd);
                assert!((f - 5.2).abs() < 0.001 && (r + 0.54).abs() < 0.001);
                assert_eq!(target[2], p[2]);
            }
        }
    }

    #[test]
    fn turning_does_not_count_as_sliding() {
        let mut watch = watch();
        watch.sample.0 = [5.0, 2.0, 0.9];
        let point = local([-5.0, 2.0, PLATE_Z + 2.9], PLATE, std::f32::consts::FRAC_PI_2);
        assert_eq!(watch.check([0.0; 3], PLATE, point, 500), None);
    }

    #[test]
    fn slipping_or_falling_stops_the_ship() {
        assert_eq!(watch().check([0.0; 3], PLATE, [-3.0, 0.0, 0.9], 500), Some("sliding on deck"));
        assert_eq!(watch().check([0.0; 3], PLATE, [0.0, 0.0, -0.3], 50), Some("lost footing"));
        assert_eq!(watch().check([5.0, 0.0, 0.0], PLATE, [0.0, 0.0, 0.9], 50), Some("deck out of line"));
        assert_eq!(watch().check([0.0; 3], PLATE, [f32::NAN; 3], 50), Some("invalid place"));
    }

    #[test]
    fn camera_relative_steps_survive_turns_and_idle_input() {
        let mut at = [0.0; 2];
        let boat = [1487.9, -2318.2, 0.4];
        for frame in 0..80 {
            let h = frame as f32 * 0.01;
            at = step(at, [0.0, 1.0], h, h, 50);
            let p = world(boat, h, at, 31.0);
            let on_floor = local(p, [boat[0], boat[1], PLATE_Z], h);
            assert!((on_floor[0] - at[0]).abs() < 0.001 && on_floor[1].abs() < 0.001);
        }
        assert!((at[0] - 6.4).abs() < 0.001);
        assert_eq!(step(at, [0.12, 0.0], 2.0, 0.0, 50), at);
        let left = step(at, [0.0, 1.0], std::f32::consts::FRAC_PI_2, 0.0, 50);
        assert!(left[1] < 0.0);
    }

    #[test]
    fn parked_deck_accepts_the_native_stride_and_ignores_teleports() {
        let boat = [1452.1, -2607.5, 34.78];
        let h = 91.7_f32.to_radians();
        let from = [-95.47, -7.83];
        let player = world(boat, h, [-95.35, -7.87], 37.76);
        let [u, v] = native_delta(player, boat, h, from);
        assert!((u - 0.12).abs() < 0.001 && (v + 0.04).abs() < 0.001);
        assert_eq!(native_delta([0.; 3], boat, h, from), [0.; 2]);
    }

    #[test]
    fn deck_speed_follows_native_gait_even_when_a_is_jump() {
        for held in [false, true] {
            assert!(!fast_stride(Some([true, false, false]), held));
            assert!(!fast_stride(Some([false; 3]), held));
            assert!(!fast_stride(Some([true, true, false]), held));
            assert!(fast_stride(Some([false, true, false]), held));
            assert!(fast_stride(Some([false, false, true]), held));
            assert_eq!(fast_stride(None, held), held);
        }
    }

    #[test]
    fn deck_gait_never_accelerates_aim_or_a_released_stick() {
        let run = fast_stride(Some([false, true, false]), false);
        let walk = fast_stride(Some([true, false, false]), true);
        let stride = |active, free, ms| controlled_stride([0.16, 0.], 0., ms, active, free);
        assert!((stride(run, false, 20).0[0] - 0.088).abs() < 1e-6);
        assert!((stride(walk, false, 20).0[0] - 0.032).abs() < 1e-6);
        assert_eq!(stride(run, true, 20), stride(walk, true, 20));
        assert_eq!(stride(run, false, 0), ([0.; 2], None));
    }

    #[test]
    fn helm_pivot_assists_only_the_same_continuous_grounded_leg() {
        let mut pace = Pace::default();
        let goal = Some((std::f32::consts::PI, 17));
        assert!(!pace.pivot_stride(0, false, goal, Some(0.)));
        assert!(!pace.pivot_stride(0, true, goal, None));
        assert!(!pace.pivot_stride(0, true, goal, Some(2.7)));
        assert!(pace.pivot_stride(1, true, goal, Some(0.)));
        for t in (17..=1025).step_by(16) {
            assert!(pace.pivot_stride(t, true, goal, Some(3.1)));
        }
        assert!(!pace.pivot_stride(1101, true, goal, Some(3.1)));
        assert!(pace.pivot_stride(701, true, goal, Some(0.)));
        assert!(!pace.pivot_stride(717, true, Some((1.5, 16)), Some(1.5)));
        assert!(pace.pivot_stride(800, true, goal, Some(0.)));
        assert!(!pace.pivot_stride(810, true, None, Some(0.)));
        assert!(!pace.pivot_stride(827, true, goal, Some(3.1)));
        let edge = [-4.738, -0.53];
        let step = |delta| stride(edge, delta, |p, d| walkway::advance(super::super::levels::Stop::Top, p, d, false));
        assert_eq!(step([-0.027, 0.]), edge);
        assert!(step([0.027, 0.])[0] > edge[0]);
        assert!(step([-0.027, -0.025])[1] < edge[1]);
    }

    #[test]
    fn parked_sprint_preserves_free_aim_idle_airborne_and_native_walk() {
        let plate = 34.78;
        let player = plate + PLATE_TOP + 1.02;
        assert!(anchored_sprint(true, false, 16, player, plate));
        assert!(!anchored_sprint(false, false, 16, player, plate));
        assert!(!anchored_sprint(true, true, 16, player, plate));
        assert!(!anchored_sprint(true, false, 0, player, plate));
        assert!(!anchored_sprint(true, false, 16, player + 0.4, plate));
        assert!(!anchored_sprint(true, false, 16, player - 0.4, plate));
        assert!(!anchored_sprint(true, false, 16, f32::NAN, plate));
    }

    #[test]
    fn walking_and_running_rotate_before_moving_across_the_deck() {
        for sprint in [false, true] {
            for native in [false, true] {
                for turn in [-179_f32, -90., 90., 179.] {
                    let yaw = 6.25;
                    let (stride, goal) = controlled_stride([0.16, 0.], yaw, 16, sprint, false);
                    let mut facing = yaw + turn.to_radians();
                    let mut previous = 0.;
                    for _ in 0..32 {
                        let error = (yaw - facing).sin().atan2((yaw - facing).cos()).abs().to_degrees();
                        let (travel, command) = align_stride(stride, goal, Some(facing), native, 40.);
                        if error >= 40. { assert_eq!(travel, [0.; 2]); }
                        if error > 10. { assert_eq!(command, goal); }
                        assert!(travel[0] >= previous && travel[0] <= stride[0]);
                        previous = travel[0];
                        if let Some((goal, dt)) = command {
                            facing = turn_toward(facing, goal, dt).unwrap_or(facing);
                        }
                    }
                    assert_eq!(previous, stride[0]);
                    assert!((yaw - facing).cos() > 15_f32.to_radians().cos());
                }
            }
        }
    }

    #[test]
    fn turn_along_both_surveyed_helm_edges_then_resume_the_stick_direction() {
        use super::super::levels::Stop;
        let h = 6.0256;
        let angle = 72_f32.to_radians();
        let (s, c) = angle.sin_cos();
        for sprint in [false, true] {
            let (delta, goal) = controlled_stride([0.16 * c, -0.16 * s], h, 16, sprint, false);
            for (start, corner, rail) in [([-4.7987, 2.2559], -4.75, 2.25), ([-4.59, 1.756], -4.25, 1.75)] {
                let mut at = start;
                let mut facing = h + angle;
                let mut resumed = false;
                let mut turn = RailTurn::default();
                for i in 0..120 {
                    let (next, command) = guided_stride(at, delta, h, goal, Some(facing), false, Some((&mut turn, i * 16)),
                        |from, d, guide| if guide {
                            walkway::manual_advance(Stop::Top, from, d, true)
                        } else {
                            walkway::advance(Stop::Top, from, d, true)
                        });
                    let (yaw, ms) = command.unwrap();
                    if i == 0 {
                        assert_eq!(next, at);
                        assert!((h - yaw).abs() < 0.001);
                    }
                    if at[0] < corner && next[0] < corner {
                        assert!(next[1] >= rail);
                    }
                    let [df, dr] = walkway::sub(next, at);
                    assert!(df.hypot(dr) <= delta[0].hypot(delta[1]) + 0.0001);
                    facing = turn_toward(facing, yaw, ms).unwrap_or(facing);
                    at = next;
                    if at[1] < start[1] - 0.08 && (facing - h - angle).abs() < 0.02 {
                        resumed = true;
                        break;
                    }
                }
                assert!(resumed, "stuck at {at:?} from {start:?}");
            }
        }
    }

    #[test]
    fn underway_helm_corner_turns_before_resuming_clipped_stride() {
        // F -4.228 at w100.587 in 120956-173. The floor edge drops
        // the forward component while the rightward path stays open.
        let at = [-4.228, 0.771];
        let delta = [-0.052, 0.042];
        let goal = Some((-141_f32.to_radians(), 17));
        let run = |degrees: f32, underway: bool, clipped| {
            let mut turn = RailTurn::default();
            guided_stride(at, delta, 0., goal, Some(degrees.to_radians()), false, underway.then_some((&mut turn, 17)),
                |p, d, _| walkway::add(p, [if clipped { 0. } else { d[0] }, d[1]]))
        };
        for degrees in [-141., -117.5, -113.] {
            let (next, command) = run(degrees, true, true);
            assert_eq!(next, at);
            let (yaw, ms) = command.unwrap();
            assert!((yaw.to_degrees() + 90.).abs() < 0.01);
            assert!(turn_toward(degrees.to_radians(), yaw, ms).is_some());
        }
        let partial = run(-105., true, true).0;
        assert_eq!(partial[0], at[0]);
        assert!(partial[1] > at[1] && partial[1] < at[1] + delta[1]);
        assert!((run(-90., true, true).0[1] - at[1] - delta[1]).abs() < 0.0001);
        // Neither the stationary helm nor a freely moving stride is delayed.
        assert!(run(-113., false, true).0[1] > at[1]);
        assert!(run(-113., true, false).0[0] < at[0]);
    }

    #[test]
    fn clearing_a_rail_keeps_the_tighter_turn_only_for_the_same_held_direction() {
        let mut turn = RailTurn::default();
        let at = [-4.243, 1.752];
        let delta = [0.010, -0.024];
        let yaw = 67.4_f32.to_radians();
        let mut run = |now, heading: f32, clipped| {
            guided_stride(at, delta, 0., Some((yaw, 17)), Some(heading.to_radians()),
                false, Some((&mut turn, now)), |p, d, _| walkway::add(p, [d[0], if clipped { 0. } else { d[1] }]))
        };
        assert!(run(0, 0., true).0[0] > at[0]);
        for (ms, heading) in [(80, 36.), (97, 45.2)] {
            assert_eq!(run(ms, heading, false), (at, Some((yaw, 17))));
        }
        assert!(run(114, 53.9, false).0[1] < at[1]);
        assert_eq!(run(147, 67.4, false).0, walkway::add(at, delta));
        assert_eq!(turn.limit(161, Some(yaw), false), 40.);
        assert_eq!(turn.limit(170, Some(yaw), true), 20.);
        assert_eq!(turn.limit(180, Some(yaw + std::f32::consts::PI), false), 40.);
        assert_eq!(turn.limit(190, Some(yaw), true), 20.);
        assert_eq!(turn.limit(200, None, false), 40.);
        assert_eq!(turn.limit(211, Some(yaw), false), 40.);
    }

    #[test]
    fn parked_side_step_preserves_native_pace_and_coasting() {
        let goal = Some((std::f32::consts::PI, 16));
        let drift = [0., 0.015];
        let run = |d, target, heading| guided_stride([0.; 2], d, 0., target, heading, true, None,
            |p, step, _| walkway::add(p, step));
        let (next, face) = run(drift, goal, Some(std::f32::consts::PI));
        assert!((next[0] + 0.015).abs() < 0.0001 && next[1].abs() < 0.0001);
        assert_eq!(face, goal);
        assert_eq!(run(drift, goal, Some(0.)), ([0.; 2], goal));
        assert_eq!(run(drift, None, Some(0.)), (drift, None));
        assert_eq!(run(drift, goal, None), (drift, None));
        assert_eq!(run([-0.015, 0.], goal, Some(std::f32::consts::PI)), ([-0.015, 0.], None));
    }

    #[test]
    fn blocked_input_keeps_its_turn_and_free_aim_never_requests_one() {
        let goal = Some((0., 16));
        let run = |d, target| guided_stride([0.; 2], d, 0., target, Some(0.), false, Some((&mut RailTurn::default(), 0)),
            |_, step, _| [0., step[1]]);
        assert_eq!(run([0.025, 0.], goal), ([0.; 2], goal));
        assert_eq!(run([0.025, 0.0001], goal).1, goal);
        assert_eq!(run([0.025, 0.02], None), ([0., 0.02], None));
    }

    #[test]
    fn pivot_preserves_aim_airborne_motion_and_native_coasting() {
        let delta = [0.03, -0.02];
        let goal = Some((0., 17));
        assert_eq!(align_stride(delta, None, Some(3.), false, 40.), (delta, None));
        assert_eq!(align_stride(delta, goal, None, false, 40.), (delta, goal));
        assert_eq!(align_stride(delta, goal, Some(f32::NAN), true, 40.), (delta, None));
        assert_eq!(align_stride(delta, goal, Some(std::f32::consts::TAU - 0.003), true, 40.), (delta, None));
        assert_eq!(align_stride(delta, None, Some(2.), true, 40.), (delta, None));
    }

    #[test]
    fn running_changes_speed_and_turns_toward_camera_relative_travel_unless_aiming() {
        let h = 2.2;
        let wish = step([0.; 2], [1., 0.], 0., h, 100);
        let (walk, _) = controlled_stride(wish, h, 50, false, false);
        let (run, turn) = controlled_stride(wish, h, 50, true, false);
        assert!((walk[0].hypot(walk[1]) - 0.08).abs() < 0.001);
        assert!((run[0].hypot(run[1]) - 0.22).abs() < 0.001);
        assert!((turn.unwrap().0.sin() + 1.).abs() < 0.001);
        assert_eq!(controlled_stride(wish, h, 50, true, true), (walk, None));
        assert_eq!(controlled_stride(wish, h, 0, true, false), ([0.; 2], None));
        let aim = turn_toward(3.1, -3.1, 16).unwrap();
        assert!(aim > 3.1 && aim < 3.2);
        assert!(turn_toward(0., 3., 1000).unwrap() < 0.5);
        assert!(turn_toward(0., f32::NAN, 16).is_none());
        let mut w = watch();
        w.pace.travel = 3.;
        assert_eq!(w.check([0.; 3], PLATE, [3., 0., 0.9], 500), None);
        assert_eq!(w.check([0.; 3], PLATE, [6., 0., 0.9], 1000), Some("sliding on deck"));
    }

    #[test]
    fn long_strides_cannot_skip_a_thin_partition() {
        let end = stride([0.; 2], [0.3, 0.], |at, step| {
            let next = walkway::add(at, step);
            if (0.10..0.17).contains(&next[0]) { at } else { next }
        });
        assert!(end[0] < 0.1);
    }

    #[test]
    fn a_hitch_or_full_stick_never_crosses_the_edge() {
        let edge = [8.0, 4.5];
        assert_eq!(step(edge, [1.0, 1.0], 0.0, 0.0, 5000), edge);
        let inside = step(edge, [-1.0, -1.0], 0.0, 0.0, 5000);
        assert!((edge[0] - inside[0]).hypot(edge[1] - inside[1]) < 0.2);
        assert_eq!(step([10.0, 0.0], [0.0, 1.0], 0.0, 0.0, 50), [10.0, 0.0]);
    }
}
