//! Momentum assist for the single armored medical ride. Keep the truck's
//! normal collision response and steering. Never mutate shared handling data.
use super::{Addr, ENGINE, Entity, HANDBRAKE, Pos, RESUME, air, call, dist, f, valid};
use crate::shoprooms::{LOS_PROBE, SHAPE_RESULT, guards};

const FORWARD_VECTOR: Addr = Addr(0x3c0_9e60);
const FORWARD_SPEED: Addr = Addr(0x4a9_33c0);
const STRONG: Addr = Addr(0x4a9_49c0);
const BURST: Addr = Addr(0x4a9_4d40);
const INVINCIBLE: Addr = Addr(0x3c1_4370);
const IN_AIR: Addr = Addr(0x3c0_ded0);
const IN_WATER: Addr = Addr(0x3c0_e0a0);

// The truck and its driver are new entities owned by this dispatch. Restore
// defaults independently on release, even if one was lost en route.
pub(super) unsafe fn reinforce(image: usize, car: Entity, enable: bool) {
    for (key, value) in [(STRONG, enable), (BURST, !enable), (INVINCIBLE, enable)] {
        if image + key != 0 {
            unsafe {
                call(image + key, &[car[0], car[1], u64::from(value)]);
            }
        }
    }
}

pub(super) unsafe fn protect_driver(image: usize, driver: Entity, enable: bool) {
    if image + INVINCIBLE != 0 {
        unsafe {
            call(
                image + INVINCIBLE,
                &[driver[0], driver[1], u64::from(enable)],
            );
        }
    }
}

// Restore speed after each impact instead of accumulating impulses. Once
// the patient is aboard, keep pulling even if traffic brakes the AI before
// the next car touches the bumper. Leave ordinary chauffeurs untouched.
const EFFECTIVE_MASS_RATIO: f32 = 16.;
const ARRIVAL: f32 = 12.;
fn through_speed(incoming: f32, speed: f32, still: u64, loaded: bool, left: f32) -> Option<f32> {
    if !left.is_finite()
        || !speed.is_finite()
        || !incoming.is_finite()
        || if loaded { left < ARRIVAL } else { left < 7. }
        || !(0.0..17.).contains(&speed)
    {
        return None;
    }
    // Leave no dead zone between losing assistance and reaching the curb.
    let ceiling = if loaded {
        ((left - ARRIVAL) * 0.55 + 3.).min(17.)
    } else {
        // Approach at walking speed when inches from the 7 m stop circle.
        (2. + (left - 7.) * 0.4).min(8.)
    };
    let push = if loaded {
        if still >= 650 { 16. } else { 12. }
    } else if still >= 1600 {
        12.
    } else if still >= 650 {
        8.
    } else {
        4.5
    };
    let restored = speed + (incoming - speed).max(0.) * (1. - 1. / EFFECTIVE_MASS_RATIO);
    let target = restored.max(push).min(ceiling);
    (target > speed + 0.6).then_some(target)
}

#[derive(Default)]
pub(super) struct Momentum {
    sampled: u64,
    speed: f32,
    next: u64,
    last_log: Option<u64>,
    recover_at: u64,
    reversing: Option<(Pos, u64)>,
    pub(super) pin: Option<Pos>,
}

// A horizontal ray can run into the pavement on a steep ramp. Align
// the probe with the truck, falling back to level for an invalid vector.
fn slope([x, y, z]: Pos, yaw: f32) -> f32 {
    let along = y * yaw.cos() - x * yaw.sin();
    let grade = z / along;
    if (0.82..=1.1).contains(&along) && grade.abs() <= 0.55 { grade } else { 0. }
}

fn backing(from: Pos, pos: Pos, elapsed: u64, rear: Path) -> bool {
    elapsed < 1400 && dist(from, pos) < 11.
        && matches!(rear, Path::Open | Path::Traffic)
}

// A pin can be bumper-to-bumper or sideways against a wall. Probe the
// full width at both ends before asking the title to change speed.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Path { Open, Traffic, Blocked, Unknown }

unsafe fn lane(image: usize, car: Entity, pos: Pos, heading: f32, grade: f32, direction: f32) -> Path {
    if !valid(pos) || !heading.is_finite() {
        return Path::Unknown;
    }
    let (s, c) = heading.sin_cos();
    let mut hit = false;
    for side in [0., -0.95, 0.95] {
        let at = |d: f32| {
            [
                pos[0] - d * s + side * c,
                pos[1] + d * c + side * s,
                pos[2] + 0.25 + d * grade,
            ]
        };
        let (a, b) = (at(1.45 * direction), at(6.25 * direction));
        unsafe {
            match air::probe_against(image, a, b, car, 1 | 16, 0) {
                Ok(Some(_)) => return Path::Blocked,
                Err(_) => return Path::Unknown,
                Ok(None) => {}
            }
            if !hit {
                match air::probe_against(image, a, b, car, 2, 0) {
                    Ok(Some(p)) if valid(p) && dist(pos, p) < 6.6 => hit = true,
                    Ok(None) => {}
                    _ => return Path::Unknown,
                }
            }
        }
    }
    if hit { Path::Traffic } else { Path::Open }
}

fn traversable(path: Path, floor: bool) -> Path {
    if !floor && path != Path::Unknown { Path::Blocked } else { path }
}

fn escape(front: Path, back: Path, ahead: f32) -> Option<f32> {
    // A short reverse lets the driver turn off a fixed obstruction. Don't
    // override a clear forward route when the destination is already ahead.
    if front == Path::Unknown || !ahead.is_finite() { return None; }
    if (front == Path::Blocked || (front == Path::Open && ahead < -3.))
        && matches!(back, Path::Open | Path::Traffic) {
        return Some(-5.);
    }
    // A forward nudge comes from pull(), including when a probe misses traffic.
    None
}

// Don't rely on the traffic ray alone. A car alongside the truck or a
// police roadblock ahead of the ray can hold the driver at zero throttle.
// Apply an absolute forward speed, not an additive force or a position warp.
fn pull(front: Path, loaded: bool, speed: f32, target: f32, still: u64) -> Option<f32> {
    let desired = match front {
        Path::Traffic => target,
        Path::Open if loaded && still >= 950 => target.min(11.),
        Path::Open if loaded && still >= 350 => target.min(8.),
        Path::Open if loaded && speed < 3.0 => target.min(5.),
        Path::Open if !loaded && still >= 650 && speed < 2. => target.min(4.),
        _ => return None,
    };
    (desired > speed + 0.6).then_some(desired)
}

// Near pickup, don't accelerate across the booked lane or push toward a
// nearby patient. For a stalled inbound truck, allow the last few metres.
fn inbound(pos: Pos, yaw: f32, goal: Pos) -> bool {
    let (s, c) = yaw.sin_cos();
    let ahead = (goal[1] - pos[1]) * c - (goal[0] - pos[0]) * s;
    ahead > dist(pos, goal) * 0.6
}

// Sense the real deck, not just the navigation mesh. On a raised bridge
// the mapped road may be several metres below the end of the ramp.
fn supported(floor: Option<Pos>, expected_z: f32) -> bool {
    floor.is_some_and(|p| valid(p) && (p[2] - expected_z).abs() <= 1.35)
}

unsafe fn road_below(image: usize, car: Entity, p: Pos) -> bool {
    let [x, y, z] = p;
    let hit = unsafe {
        air::probe_against(image, [x,y,z+1.6], [x,y,z-1.6], car, 1 | 16, 0)
    };
    supported(hit.ok().flatten(), z)
}

fn road_candidate(pos: Pos, level: f32, point: Pos) -> bool {
    valid(point) && (8.0..=46.).contains(&dist(pos, point))
        && (level - point[2]).abs() <= 6.
}

#[derive(Default)]
pub(super) struct RoadWatch {
    next: u64,
    dry: Option<(Pos, f32)>,
    wet_since: Option<u64>,
    stopped: Option<(Pos, u64)>,
    boxed: Option<(Pos, u64)>,
}

fn confined(anchor: &mut Option<(Pos, u64)>, pos: Pos, now: u64, radius: f32, limit: u64) -> bool {
    let (origin, since) = anchor.get_or_insert((pos, now));
    if dist(*origin, pos) > radius {
        *origin = pos;
        *since = now;
    }
    now.saturating_sub(*since) >= limit
}

impl RoadWatch {
    pub(super) fn pause(&mut self, delta: u64) {
        for (_, since) in self.stopped.iter_mut().chain(self.boxed.iter_mut()) {
            *since += delta;
        }
        if let Some(since) = &mut self.wet_since { *since += delta; }
    }

    // Last resort only. Keep both seats attached to the same unit. The
    // nearest node may itself be on an open bridge, so require actual dry
    // ground, clearance and support for the whole truck before moving it.
    pub(super) unsafe fn recover(
        &mut self, image: usize, car: Entity, pos: Pos, speed: f32, now: u64,
    ) -> bool {
        use crate::shoprooms::{SET_ENTITY_COORDS_NO_OFFSET, SET_ENTITY_ROTATION, vehicle_within};
        if now < self.next || !valid(pos) || !speed.is_finite() { return false; }
        self.next = now + 250;
        if [IN_WATER, IN_AIR, FORWARD_SPEED, super::ROAD, super::GROUND,
            SET_ENTITY_COORDS_NO_OFFSET, SET_ENTITY_ROTATION, LOS_PROBE, SHAPE_RESULT]
            .iter().any(|&key| image + key == 0) {
            return false;
        }
        unsafe {
            let wet = call(image + IN_WATER, &car)[0] & 255 != 0;
            if !wet {
                self.wet_since = None;
                if call(image + IN_AIR, &car)[0] & 255 != 0 { return false; }
                if let Some((road, _)) = super::node(image, pos)
                    && (road[2] - pos[2]).abs() < 2. && dist(road, pos) < 14.
                {
                    self.dry = Some((road, guards::heading_rad(image, car)));
                }
                // A concrete barrier can defeat repeated pulls, reverse and
                // navigation retries. Only reset an immobilized rescue, and
                // only into another locally verified road position.
                let stopped = confined(&mut self.stopped, pos, now, 4., 7_000);
                let boxed = confined(&mut self.boxed, pos, now, 17., 15_000);
                // A momentary dip in speed after breaking out of the box
                // should not reset a truck that is already making progress.
                let stuck = self.stopped.is_some_and(|(_, at)| now.saturating_sub(at) >= 1_500);
                if speed > 1.5 || !(stopped || (boxed && stuck)) { return false; }
            } else if now.saturating_sub(*self.wet_since.get_or_insert(now)) < 650 || speed > 4. {
                return false;
            }
            self.next = now + 900;
            let Some((last, yaw)) = self.dry else { return false; };
            if !yaw.is_finite() || dist(last, pos) > 85. { return false; }
            let (s, c) = yaw.sin_cos();
            let offsets: &[(f32, f32)] = if wet {
                &[(12.,0.), (20.,0.), (30.,0.), (40.,0.), (-12.,0.), (-22.,0.), (-34.,0.), (-44.,0.)]
            } else {
                &[(0.,10.), (0.,-10.), (-12.,0.), (-16.,12.), (-16.,-12.), (-24.,0.)]
            };
            for &(d, side) in offsets {
                let q = [pos[0] - d * s + side * c, pos[1] + d * c + side * s, last[2]];
                let Some((p, _)) = super::node(image, q) else { continue };
                if !road_candidate(pos, last[2], p)
                    || dist(p, q) > 12. || !wet && (dist(pos, p) > 28. || (pos[2] - p[2]).abs() > 3.)
                    || vehicle_within(image, p, 6.) != Some(false)
                    || !air::handoff_clear(image, p, car) {
                    continue;
                }
                let heading = if dist(last, p) > 6. && d > 0. {
                    (last[0] - p[0]).atan2(p[1] - last[1])
                } else { yaw };
                let (sin, cos) = heading.sin_cos();
                let room = [-2.8, 0., 2.8].into_iter().all(|along| {
                    [-1.05, 1.05].into_iter().all(|side| {
                        let x = p[0] - along * sin + side * cos;
                        let y = p[1] + along * cos + side * sin;
                        road_below(image, car, [x,y,p[2]])
                            && air::probe(image, [x,y,p[2]+0.65], [x,y,p[2]+3.6], car).is_ok()
                    })
                });
                if !room { continue; }
                let [v,w] = car;
                let at = super::place([p[0], p[1], p[2] + 1.2]);
                let rot = super::place([0., 0., heading]);
                call(image + FORWARD_SPEED, &[v,w,0,0]);
                call(image + SET_ENTITY_COORDS_NO_OFFSET, &[v,w,at[0],at[1],0,0,0,0]);
                call(image + SET_ENTITY_ROTATION, &[v,w,rot[0],rot[1],2,1]);
                call(image + super::GROUND, &[v,w,0,0,0]);
                let reason = if wet { "water" } else { "blocked lane" };
                tracing::warn!("PandaMed: {reason} recovery from {pos:.2?} to dry lane {p:.2?}");
                return true;
            }
        }
        false
    }
}

impl Momentum {
    /// Called only for a validated active rescue on its maker thread, while
    /// moving to the curb or transporting a confirmed, seated patient.
    pub(super) unsafe fn step(
        &mut self,
        image: usize,
        car: Entity,
        pos: Pos,
        speed: f32,
        left: f32,
        loaded: bool,
        goal: Pos,
        now: u64,
        still: u64,
    ) {
        if !(0.0..=75.).contains(&speed) {
            return;
        }
        let elapsed = now.saturating_sub(self.sampled);
        self.sampled = now;
        if elapsed > 600 || !loaded {
            self.reversing = None;
        }
        if elapsed > 600 {
            self.speed = 0.;
        }
        self.speed = (self.speed - elapsed as f32 * 0.005).max(speed).min(18.);
        if now < self.next {
            return;
        }
        let target = through_speed(self.speed, speed, still, loaded, left);
        if target.is_none() && self.reversing.is_none() {
            return;
        }
        self.next = now + if loaded { 95 } else { 140 };
        if [FORWARD_SPEED, IN_AIR, IN_WATER, LOS_PROBE, SHAPE_RESULT]
            .iter()
            .any(|&key| image + key == 0)
        {
            return;
        }
        let applied;
        let front;
        unsafe {
            if call(image + IN_AIR, &car)[0] & 255 != 0
                || call(image + IN_WATER, &car)[0] & 255 != 0
            {
                return;
            }
            let yaw = guards::heading_rad(image, car);
            if !loaded && !inbound(pos, yaw, goal) { return; }
            let grade = if image + FORWARD_VECTOR != 0 {
                slope(super::unplace(&call(image + FORWARD_VECTOR, &car)), yaw)
            } else { 0. };
            // A gap below the bumper is as impassable as a wall. The old
            // final speed veto left us permanently requesting the same move.
            let (s, c) = yaw.sin_cos();
            let floor_at = |d: f32| [pos[0] - s * d, pos[1] + c * d, pos[2] - 0.6 + grade * d];
            let direction = |sign: f32| {
                let path = lane(image, car, pos, yaw, grade, sign);
                if matches!(path, Path::Blocked | Path::Unknown) { return path; }
                traversable(path, road_below(image, car, floor_at(5. * sign))
                    && road_below(image, car, floor_at(10. * sign))
                    && (grade.abs() <= 0.25 || road_below(image, car, floor_at(15. * sign))))
            };
            front = direction(1.);
            // Give steering a moment to turn after backing away from a
            // barrier. Immediate acceleration on an empty lane tends to
            // drive the nose right back into the same wall.
            let turning = self.pin.is_some() && front == Path::Open
                && now < self.recover_at + 500 && !inbound(pos, yaw, goal);
            let mut requested = target.filter(|_| !turning)
                .and_then(|v| pull(front, loaded, speed, v, still));
            if let Some((origin, started)) = self.reversing {
                // On the Little Cuba ramp a single -5 impulse only gained
                // 3-4 metres before the AI drove into the same obstruction.
                let rear = direction(-1.);
                if left < ARRIVAL || !backing(origin, pos, now.saturating_sub(started), rear) {
                    self.reversing = None;
                    self.speed = 0.;
                    self.next = now + 350;
                    return;
                }
                if speed >= 10. { return; }
                requested = Some(-9.);
            } else if loaded && speed < 1. && still >= 1100 && now >= self.recover_at {
                let back = direction(-1.);
                let ahead = (goal[1] - pos[1]) * c - (goal[0] - pos[0]) * s;
                // An open-looking lane can still hide a low curb or a car
                // beneath the chassis. Back out after sustained failed pushes.
                let nudge = escape(traversable(front, still < 1850), back, ahead);
                self.recover_at = now + 2000;
                tracing::info!("PandaMed: pinned at {pos:.2?}, front {front:?}, rear {back:?}, ahead {ahead:.1}, grade {grade:.2}, reverse {}", nudge.is_some());
                if let Some(reverse) = nudge {
                    if left >= 20. {
                        self.pin.get_or_insert(pos);
                        self.reversing = Some((pos, now));
                        requested = Some(-9.);
                    } else {
                        requested = Some(reverse);
                        self.next = now + 850;
                    }
                }
            }
            let Some(target) = requested else { return };
            applied = target;
            let [v, w] = car;
            if speed < 3.0 {
                call(image + RESUME, &car);
                call(image + HANDBRAKE, &[v, w, 0]);
                call(image + ENGINE, &[v, w, 1, 1, 0]);
            }
            call(image + FORWARD_SPEED, &[v, w, f(target), 0]);
        }
        if self
            .last_log
            .is_none_or(|last| now.saturating_sub(last) >= 1200)
        {
            tracing::info!(
                "PandaMed: pushing through traffic at {pos:.2?}, speed {speed:.1} to {applied:.1}, remaining {left:.0} m, aboard {loaded}, front {front:?}"
            );
            self.last_log = Some(now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ramp_follows_truck_pitch_and_reverse_clears_the_measured_rocking_range() {
        let from = [-1215.12, -267.27, 15.15];
        let pos = [-1211.67, -266.29, 14.41];
        assert!((slope([0., 0.98, 0.196], 0.) - 0.2).abs() < 0.001);
        assert_eq!(slope([0., 0., 0.], 0.), 0.);
        assert_eq!(slope([0., -1., 0.1], 0.), 0.);
        assert!(backing(from, pos, 850, Path::Traffic));
        assert!(!backing(from, pos, 850, Path::Blocked));
        assert!(!backing(from, pos, 900, Path::Unknown));
        assert!(!backing(from, pos, 1400, Path::Open));
        assert!(!backing(from, [-1203., -267., 14.], 1150, Path::Open));
    }
    #[test]
    fn boxed_truck_never_pushes_into_a_fixed_barrier_or_unverified_lane() {
        use Path::*;
        assert_eq!(escape(Blocked, Open, 70.), Some(-5.));
        assert_eq!(escape(traversable(Open, false), Traffic, 1028.), Some(-5.));
        assert_eq!(escape(traversable(Traffic, false), traversable(Open, false), 10.), None);
        assert_eq!(traversable(Unknown, false), Unknown);
        assert_eq!(traversable(Traffic, true), Traffic);
        assert_eq!(escape(Open, Traffic, -70.), Some(-5.));
        assert_eq!(escape(Blocked, Blocked, 70.), None);
        assert_eq!(escape(Blocked, Unknown, -70.), None);
        assert_eq!(escape(Unknown, Open, 70.), None);
        assert_eq!(escape(Traffic, Blocked, 70.), None);
        assert_eq!(escape(Open, Blocked, 70.), None);
        assert_eq!(pull(Open, true, 0., 12., 1800), Some(11.));
    }
    #[test]
    fn loss_at_contact_is_mostly_recovered_but_never_stacks() {
        assert_eq!(through_speed(16., 0., 10, true, 393.), Some(15.));
        assert_eq!(through_speed(16., 16., 20, true, 393.), None);
        assert_eq!(through_speed(60., 1., 100, true, 393.), Some(17.));
    }
    #[test]
    fn a_loaded_truck_keeps_pulling_with_or_without_a_traffic_hit() {
        use Path::*;
        for (t, floor) in [(0, 5.), (350, 8.), (950, 11.), (2500, 11.)] {
            let requested = through_speed(0., 0., t, true, 1200.).unwrap();
            assert_eq!(pull(Open, true, 0., requested, t), Some(floor));
            assert_eq!(pull(Traffic, true, 0., requested, t), Some(requested));
            for front in [Blocked, Unknown] {
                assert_eq!(pull(front, true, 0., requested, t), None);
            }
            // An approaching truck can creep after a stall but must never
            // receive the loaded truck's full open-lane acceleration.
            let creep = (t >= 650).then_some(4.);
            assert_eq!(pull(Open, false, 0., requested, t), creep);
            assert_eq!(pull(Open, false, 2., requested, t), None);
        }
        assert_eq!(escape(Traffic, Open, -50.), None);
        assert_eq!(pull(Open, true, 11., 16., 2000), None);
        assert_eq!(pull(Open, true, 0., 3., 2400), Some(3.));
    }
    #[test]
    fn jam_watch_ignores_pauses_and_real_travel_but_catches_reversals() {
        let mut watch = RoadWatch::default();
        let a = [-1047.56, -20.96, 2.77];
        let b = [-1047.56, -9.96, 2.77];
        assert!(!confined(&mut watch.boxed, a, 0, 17., 15000));
        watch.pause(9000);
        assert!(!confined(&mut watch.boxed, b, 15000, 17., 15000));
        assert!(confined(&mut watch.boxed, a, 24000, 17., 15000));
        assert!(!confined(&mut watch.boxed, [-1070., -9., 2.], 25000, 17., 15000));
    }
    #[test]
    fn open_bridge_and_wrong_level_recovery_points_are_rejected() {
        assert!(supported(Some([-1215., -268., 15.2]), 15.0));
        assert!(!supported(None, 25.));
        assert!(!supported(Some([-1238., -282., 14.]), 25.));
        let water = [-1242., -279., -8.58];
        assert!(!road_candidate(water, 14., [-1238., -282., 14.]));
        assert!(!road_candidate(water, 14., [-1260., -288., -7.]));
        assert!(!road_candidate(water, 14., [-1300., -290., 12.]));
        assert!(road_candidate(water, 14., [-1270., -294., 14.]));
    }
    #[test]
    fn short_approach_pushes_toward_the_curb_until_the_stop_circle() {
        let curb = [-1133.72, 180.53, 1.82];
        let stopped = [-1145.73, 177.74, 2.05];
        let left = dist(stopped, curb);
        assert!(!inbound(stopped, 6.14, curb)); // facing across the street
        assert!(inbound(stopped, -1.5, curb));
        let target = through_speed(0., 0., 1200, false, left).unwrap();
        assert!((4.0..4.2).contains(&target));
        assert_eq!(pull(Path::Traffic, false, 0., target, 1200), Some(target));
        assert_eq!(pull(Path::Open, false, 0., target, 1200), Some(4.));
        assert_eq!(pull(Path::Blocked, false, 0., target, 1200), None);
        assert_eq!(through_speed(0., 0., 1200, false, 6.9), None);
    }
    #[test]
    fn pinned_bayside_trip_builds_traction_and_eases_at_the_destination() {
        assert_eq!(through_speed(0., 0., 4000, true, 393.), Some(16.));
        assert_eq!(through_speed(0., 0., 4000, false, 90.), Some(8.));
        assert_eq!(through_speed(0., 0., 4000, false, 23.), Some(8.));
        assert_eq!(through_speed(12., 0., 4000, true, 18.), Some(6.3));
        assert_eq!(through_speed(12., 0., 4000, true, 12.), Some(3.));
        assert_eq!(through_speed(12., 0., 4000, true, 11.9), None);
        assert_eq!(through_speed(10., f32::NAN, 0, true, 99.), None);
    }
}
