//! The maker checks collision and sends commands roughly every 100 ms.
//! Apply only already checked motion between those commands. All pieces
//! of a moving floor, the passenger and the car share one frame sample.
use super::Walk;
use super::super::cruise::HelmOrder;

const STOP_READ_MS: u64 = 2600;
const PARKED_COAST_MS: u64 = 1200;

const OPEN_RADIUS: f32 = 200.;
const TURN_DPS: f32 = 2.15;
const RUDDER_DPS2: f32 = 0.65;

// At the wheel the native boat still supplies propulsion, brake and
// reverse. Constrain its fast powerboat yaw before placing the ship.
#[derive(Default)]
pub(super) struct Wheel {
    until: u64,
    cap: f32,
    last: Option<([f32; 3], f32, u64)>,
    rate: f32,
}

impl Wheel {
    pub(super) fn step(&mut self, p: [f32; 3], h: f32, right: f32, speed: f32, now: u64) -> Option<(f32, f32)> {
        let (prev, old, at) = self.last.replace((p, h, now))?;
        let elapsed = now.saturating_sub(at);
        if !speed.is_finite() || elapsed == 0 || elapsed > 250 {
            self.rate = 0.;
            return None;
        }
        let dt = elapsed.min(80) as f32 * 0.001;
        let (s, c) = old.sin_cos();
        let advance = (p[1] - prev[1]) * c - (p[0] - prev[0]) * s;
        let (s, c) = (h - old).sin_cos();
        let native = s.atan2(c);
        let signed = if advance.abs() > 0.0001 {
            speed.clamp(0., self.cap).copysign(advance)
        } else { 0. };
        let lock = if right.is_finite() && right.abs() > 0.18 {
            -((right.abs() - 0.18) / 0.82).min(1.) * right.signum() * signed.signum()
        } else {
            // Keyboard or remapped controls can turn the boat without
            // a stick sample. Discard small wave-induced course changes.
            let native_rate = (native / dt).to_degrees();
            ((native_rate.abs() - 4.) / 28.).clamp(0., 1.) * native_rate.signum()
        };
        let limit = (signed.abs() / OPEN_RADIUS).min(TURN_DPS.to_radians());
        let change = RUDDER_DPS2.to_radians() * dt;
        self.rate += (lock * limit - self.rate).clamp(-change, change);
        let arc = (advance.abs() / OPEN_RADIUS).min(limit * dt);
        let delta = (self.rate * dt).clamp(-arc, arc);
        let next = (old + delta).rem_euclid(std::f32::consts::TAU);
        self.last = Some((p, next, now));
        ((native - delta).abs() > 1e-6 || speed > self.cap).then_some((next, signed))
    }
}

struct CoastHit {
    time: u64,
    normal: [f32; 2],
    recovered: bool,
}

// Time-weighted average of the last 100 ms of hull travel. An interval
// spanning two rendered frames contributes twice the distance and takes
// twice as long. Averaging a fixed number of callbacks makes the hull
// brake during a missed callback and then surge as updates resume.
#[derive(Default)]
struct TimedHull {
    last: Option<(u64, [f32; 3], f32)>,
    history: [([f32; 3], u64); 32],
    shown: ([f32; 2], f32),
    frame_span: u32,
    frame_ms: f32,
    extension: u64,
}

impl TimedHull {
    fn sample(&mut self, b: [f32; 3], yaw: f32, now: u64) -> ([f32; 3], f32) {
        const WINDOW: u64 = 100;
        let (then, a, prior) = self.last.unwrap_or((now, b, yaw));
        let dt = now.saturating_sub(then);
        let (s, c) = (yaw - prior).sin_cos();
        let delta = [b[0] - a[0], b[1] - a[1], s.atan2(c)];
        let jump = delta[0].hypot(delta[1]) > 2.0 || delta[2].abs() > 2_f32.to_radians();
        // Two frame IDs can arrive in one clock tick. Carry the displacement
        // into the next interval instead of dumping the entire lag at once.
        if self.last.is_some() && now == then && !jump {
            let ([x, y], angle) = self.shown;
            return ([x, y, b[2]], angle);
        }
        self.last = Some((now, b, yaw));
        let frames = std::mem::take(&mut self.frame_span);
        if dt == 0 || dt > 160 || jump {
            self.frame_ms = 0.;
            self.extension = 0;
            self.history.fill(([0.; 3], 0));
            self.shown = ([b[0], b[1]], yaw);
            return (b, yaw);
        }
        self.history.rotate_right(1);
        self.history[0] = (delta, dt);
        let mut lag = [0.; 3];
        // A missed placement and a slow render can occur together. Estimate
        // frame duration from the actual counter, independent of refresh
        // rate. Give a captain's voyage 10% headroom for normal variation.
        // A uniform window delays movement by half its width, so add twice
        // the excess time and pay it back over subsequent short intervals.
        let recovery = now / 5 - then / 5;
        if frames > 0 {
            let sample = dt as f32 / frames as f32;
            if self.frame_ms == 0. { self.frame_ms = sample; }
            self.frame_ms += (sample - self.frame_ms) * 0.06;
            let extra = dt as f32 - 1.10 * self.frame_ms;
            if extra > 0. {
                self.extension = (self.extension + 2 * extra.round() as u64).min(160);
            } else {
                let repay = recovery.min((-2. * extra).round() as u64);
                self.extension = self.extension.saturating_sub(repay);
            }
        } else {
            self.frame_ms = 0.;
            self.extension = self.extension.saturating_sub(recovery);
        }
        let window = WINDOW + self.extension;
        let mut remaining = window;
        for &(step, span) in &self.history {
            if span == 0 || remaining == 0 { break; }
            // Integrate linear motion over just the part inside the window.
            let used = remaining.min(span);
            let weight = (used * (2 * remaining - used)) as f32 / (2 * span * window) as f32;
            for (v, d) in lag.iter_mut().zip(step) { *v += d * weight; }
            remaining -= used;
        }
        let [x, y, angle] = lag;
        let scale = (x.hypot(y) / 1.35).max(angle.abs() / 3.0_f32.to_radians()).max(1.);
        let shown = [b[0] - x / scale, b[1] - y / scale, b[2]];
        let angle = yaw - angle / scale;
        self.shown = ([shown[0], shown[1]], angle);
        (shown, angle)
    }
}

#[cfg(test)]
#[test]
fn native_hull_keeps_speed_through_uneven_callbacks_and_wrap() {
    let mut hull = TimedHull::default();
    let mut time = 0u64;
    for dt in [0, 19, 15, 16, 16, 18, 15, 35, 17, 15, 18, 17, 35, 16, 16, 32, 33, 17] {
        time += dt;
        let x = time as f32 * 0.0075;
        let yaw = (359.6 + time as f32 * 0.0021).rem_euclid(360.).to_radians();
        let (b, h) = hull.sample([x, 1., 5.], yaw, time);
        if time >= 100 {
            assert!((b[0] - (x - 0.375)).abs() < 0.0001);
            assert!(((yaw - h).to_degrees() - 0.105).abs() < 0.0001);
            assert_eq!(b[2], 5.);
        }
    }
    let target = ([400., 200., 5.], 2.);
    assert_eq!(hull.sample(target.0, target.1, time + 16), target);
    assert_eq!(hull.sample(target.0, target.1, time + 32), target);
}

#[derive(Default)]
pub(super) struct Motion {
    wheel: Option<Wheel>,
    stride: Option<(Walk, Option<Walk>, Walk)>,
    sent: u64,
    span: u64,
    rudder: Option<(HelmOrder, u64)>,
    fix: Option<([f32; 3], u64)>,
    left_anchor: bool,
    last_game_ms: Option<u32>,
    stopped_since: Option<u64>,
    next_wake: u64,
    last_wet: Option<([f32; 2], u64)>,
    yaw_rate: f32,
    sample_frame: Option<u32>,
    fallback_at: u64,
    missed_frames: u64,
    timed: TimedHull,
    input: Option<([f32; 2], u64)>,
    settle_until: u64,
    stop_reads: u64,
    rail_hit: Option<CoastHit>,
    rail_foot: Option<(Walk, u64)>,
    rail_until: u64,
    idle: Option<(Walk, f32, u64)>,
    planted: bool,
    facing: Option<(f32, f32)>,
}

// Only the connected forward cabin uses an enclosed, positive
// deck offset. A moving car is also enclosed, but still needs the shaft.
pub(super) fn on_cabin_landing(walk: Option<Walk>) -> bool {
    walk.is_some_and(|w| w.enclosed && !w.riding && w.car.is_some()
        && w.support.is_some() && w.offset[0] > 0.)
}

fn position(w: Walk) -> [f32; 2] {
    [w.offset[0] + w.step[0], w.offset[1] + w.step[1]]
}

// Compare against the last contact, before the new hull pose is applied.
// A wide radius around the drive alone also includes swimmers and shore.
pub(super) fn aboard_at(w: Walk, [x, y, h]: [f32; 3], p: [f32; 3]) -> bool {
    let [f, r, z] = super::super::cruise::deck::local(p, [x, y, w.z], h);
    let at = position(w);
    w.support.is_some() && (f - at[0]).hypot(r - at[1]) <= 1.5 && (z - 1.).abs() <= 1.
}

// Rotate around the actual hinge, toward the lobby. Keep the door open
// until both the passenger and trailing camera have cleared the jamb.
pub(super) fn door_angle(model: u64, passenger: Option<Walk>) -> f32 {
    let (x, y, turn, lower) = match model {
        super::STAIR_DOOR => (-116.274, 1.129, -90., true),
        super::GLASS_LEFT => (-117.40, -4.956, 90., false),
        super::GLASS_RIGHT => (-117.40, -4.956, -90., false),
        _ => return 0.,
    };
    let Some(w) = passenger.filter(|w| w.enclosed == lower && !w.riding && w.support.is_some()) else {
        return 0.;
    };
    let [f, r] = position(w);
    let distance = (f - x).hypot(r - y);
    let t = ((4.2 - distance) / 1.65).clamp(0., 1.);
    turn * t * t * (3. - 2. * t)
}

fn distance(a: Walk, b: Walk) -> f32 {
    let [u, v] = position(a);
    let [x, y] = position(b);
    (x - u).hypot(y - v).hypot(b.z - a.z)
}

fn blend(a: Walk, mut b: Walk, t: f32) -> Walk {
    let lerp = |x: f32, y: f32| x + (y - x) * t;
    // The deck origin can change at an on-foot handoff.
    for (i, start) in position(a).into_iter().enumerate() {
        b.step[i] = lerp(start - b.offset[i], b.step[i]);
    }
    b.z = lerp(a.z, b.z);
    if let (Some((_, x)), Some((_, y))) = (a.car, &mut b.car) {
        *y = lerp(x, *y);
    }
    b
}

impl Motion {
    // Multiple scripts can call the rig in one render frame. A wall-clock
    // throttle can emit two sets of lights on one pass and none on the
    // next. Shared frame numbers keep light and transform updates in step.
    pub(super) fn begin_frame(&mut self, id: Option<u32>, now: u64) -> bool {
        if let Some(id) = id {
            if let Some(previous) = self.sample_frame {
                let gap = id.wrapping_sub(previous);
                if gap == 0 { return false; }
                if gap > 1 && gap < 1000 { self.missed_frames += u64::from(gap - 1); }
                if gap <= 5 && self.rudder.is_some() && now <= self.steering_until() {
                    self.timed.frame_span = gap;
                }
            }
        } else if now < self.fallback_at {
            return false;
        }
        self.sample_frame = id;
        self.fallback_at = now + 3;
        true
    }

    pub(super) fn missed(&self) -> u64 { self.missed_frames }

    // Use a wider boundary on the way out to avoid toggling a model as
    // a player takes short steps at the room transition. World coordinates
    // shift during a turn, so measure this in hull axes on both landings.
    pub(super) fn overlaps_exterior(&self, walk: Option<Walk>, hidden: bool) -> bool {
        let Some(w) = walk else { return false };
        if !w.enclosed || w.riding || w.support.is_none() { return false; }
        // The sealed exterior intersects the carpet in the forward
        // hall and covers the recessed ceiling in the aft lift lobby.
        // Keep the actual car, both room shells and their fittings.
        if on_cabin_landing(Some(w)) || (w.car.is_some() && w.offset == super::AFT_LOBBY) {
            return true;
        }
        let [f, r] = position(w);
        let pad = if hidden { 0.75 } else { 0. };
        (-120. - pad..=-103. + pad).contains(&f) && (-3. - pad..=5. + pad).contains(&r)
    }

    // The same clock and pose carry the entire rig, including during a
    // floor handoff. Never filter the player's local movement or height.
    pub(super) fn display_pose(&mut self, b: [f32; 3], h: f32, now: u64) -> ([f32; 3], f32) {
        self.timed.sample(b, h, now)
    }

    // Hysteresis at the edge of the walk dead zone, then a short low pass
    // for small thumb tremors. Never delay a new intent, stop or reversal.
    pub(super) fn walk_input(&mut self, raw: [f32; 2], now: u64, active: bool) -> [f32; 2] {
        if now > self.stop_reads { self.stop_reads = 0; }
        let prev = self.input.take().filter(|(_, t)| now.saturating_sub(*t) <= 75);
        let radius = raw[0].hypot(raw[1]);
        if !active || !radius.is_finite() || radius <= 0.18 || (prev.is_none() && radius < 0.205) {
            // Stop local travel immediately. Let the slow-walk stop
            // finish turning the player before adding idle deck yaw.
            if !active {
                self.settle_until = 0;
                self.stop_reads = 0;
            } else if let Some((v, _)) = prev {
                // Follow both running and slow stops. Extra read callbacks
                // do not change the heading or the duration of the stop.
                self.stop_reads = now + STOP_READ_MS;
                if v[0].hypot(v[1]) < 0.96 {
                    self.settle_until = now + 1350;
                }
            }
            return [0.; 2];
        }
        self.settle_until = 0;
        self.stop_reads = 0;
        let mut out = raw;
        if let Some((v, t)) = prev {
            let change = (raw[0] - v[0]).hypot(raw[1] - v[1]);
            if change < 0.12 && radius < 0.96 {
                let gain = 1. - (-(now.saturating_sub(t) as f32) / 26.).exp();
                for i in 0..2 { out[i] = v[i] + gain * (raw[i] - v[i]); }
            }
        }
        self.input = Some((out, now));
        out
    }

    // Tiny incremental turns can be lost if the game's animation still
    // reports the previous facing. Carry those fractions forward only
    // while the reading is unchanged. Honour an independent turn at once.
    pub(super) fn passenger_heading(&mut self, read: f32, delta: f32) -> Option<f32> {
        if !read.is_finite() { self.facing = None; return None; }
        let base = self.facing.filter(|&(last, _)| (last - read).abs() < 0.0001)
            .map_or(read, |(_, pending)| pending);
        let requested = base + delta;
        self.facing = Some((read, requested));
        Some(requested.rem_euclid(std::f32::consts::TAU))
    }

    // The moving floor supplies translation. Add just its change in yaw
    // to a stationary passenger. Release on movement or loss of contact.
    pub(super) fn deck_turn(&mut self, walk: Walk, h: f32, now: u64, grounded: bool, stick: [f32; 2]) -> Option<f32> {
        self.planted = false;
        let previous = self.idle.take();
        let pending = self.facing.take();
        if !grounded || !h.is_finite() || !walk.rise.is_finite() || walk.rise.abs() > 0.001
            || stick[0].hypot(stick[1]) > 0.18 || !stick.iter().all(|v| v.is_finite()) {
            return None;
        }
        self.idle = Some((walk, h, now));
        let (last, old, time) = previous?;
        if now.saturating_sub(time) > 100 || last.support != walk.support || last.riding != walk.riding
            || distance(last, walk) > 0.001 { return None; }
        let (sin, cos) = (h - old).sin_cos();
        let delta = sin.atan2(cos);
        if delta.abs() > 1_f32.to_radians() { return None; }
        // Two grounded samples on the same support with no input.
        // Apply only during a live voyage, never on a lift or a step.
        self.planted = !walk.riding && walk.support.is_some()
            && self.rudder.is_some_and(|(_, until)| now <= until);
        // Do not submit a competing desired heading while a decelerating
        // player is still turning into their idle stance. Keep horizontal
        // carriage live and resume from the new facing without a catch-up.
        if now < self.settle_until { return None; }
        self.facing = pending;
        (delta.abs() > 1e-6).then_some(delta)
    }

    pub(super) fn planted(&self) -> bool { self.planted }

    // At the parked helm the engine owns the stop animation. Only use
    // fixed contact when its coast actually pushes through a surveyed
    // edge. Compare with the previous grounded sample before deck_turn
    // replaces it. New input clears stop_reads on that very frame.
    pub(super) fn blocked_coast(&self, walk: Walk, now: u64, gap: f32) -> bool {
        self.stop_reads.saturating_sub(now) > STOP_READ_MS - PARKED_COAST_MS
            && gap > 0.015 && gap <= 1.25 && super::flat_helm(walk)
            && walk.support.is_some() && self.idle.is_some_and(|(last, _, t)| {
                now.saturating_sub(t) <= 100 && last.support == walk.support
                    && super::flat_helm(last) && distance(last, walk) < 0.001
            })
    }

    // In 130650 the rail rejected 5-18 cm
    // but accepted 3-4 mm sideways. The next frame landed on target and
    // the same overshoot repeated. A continuous slide must remain free.
    pub(super) fn tangent_rebound(&mut self, walk: Walk, now: u64, miss: Option<[f32; 2]>) -> bool {
        let prior = self.rail_hit.take().filter(|hit| now.saturating_sub(hit.time) <= 100);
        let (Some([x, y]), Some((last, h, time))) = (miss, self.idle) else { return false; };
        let dt = now.saturating_sub(time);
        if self.stop_reads.saturating_sub(now) <= STOP_READ_MS - PARKED_COAST_MS
            || !(1..=100).contains(&dt) || walk.support.is_none() || walk.support != last.support
            || !super::flat_helm(walk) || !super::flat_helm(last) || walk.z != last.z {
            return false;
        }
        let gap = x.hypot(y);
        let travel = distance(last, walk);
        if gap <= 0.001 && travel <= 0.001 {
            self.rail_hit = prior.map(|hit| CoastHit { recovered: true, ..hit });
            return false;
        }
        if !(0.03..=0.25).contains(&gap) { return false; }
        let [nx, ny] = [x / gap, y / gap];
        let step = [walk.step[0] - last.step[0], walk.step[1] - last.step[1]];
        let [dx, dy, _] = super::super::cruise::deck::world([0.; 3], h, step, 0.);
        let through = (nx * dx + ny * dy).abs();
        let along = (nx * dy - ny * dx).abs();
        // Exclude forward progress, a glancing touch and an actual skid
        // along the edge, including at high rates of presentation.
        if !(through < 0.001 && along <= 0.005_f32.min(0.10 * gap).min(0.0003 * dt as f32)) {
            return false;
        }
        self.rail_hit = Some(CoastHit { time: now, normal: [nx, ny], recovered: false });
        travel >= 0.001 && prior.is_some_and(|hit| hit.recovered
            && hit.normal[0] * nx + hit.normal[1] * ny > 0.995)
    }

    // In 133530 the actor was precisely back at contact for one frame
    // between impacts. Keep that foot planted only while it is already
    // there. Never chase a changing target or slide along a handrail.
    pub(super) fn replant(&mut self, walk: Walk, now: u64, idle: bool, denied: bool, gap: f32) -> bool {
        let prior = self.rail_foot.take();
        let left = self.stop_reads.saturating_sub(now);
        if !idle || left <= STOP_READ_MS - PARKED_COAST_MS || !super::flat_helm(walk)
            || walk.support.is_none() || walk.support == Some([0; 2]) {
            return false;
        }
        if denied && (0.03..=0.25).contains(&gap) {
            self.rail_foot = Some((walk, now));
            return false;
        }
        let Some((edge, t)) = prior else { return false; };
        if !(1..=75).contains(&now.saturating_sub(t)) || !(0.0..=0.001).contains(&gap)
            || edge.z != walk.z || edge.support != walk.support || distance(edge, walk) > 0.001 {
            return false;
        }
        self.rail_foot = Some((edge, now));
        true
    }

    // Physics may run between two normal player callbacks. While actually
    // striding, accept the same passive reads already used at a stop. They
    // still share begin_frame and never keep a helm order alive.
    pub(super) fn passenger_reads(&mut self, now: u64, walking: bool, renewed: bool) -> u64 {
        let until = self.steering_until();
        let fresh = now.saturating_add(75);
        self.rail_until = if renewed && !walking && self.rudder.is_none() && self.wheel.is_none() {
            fresh.min(self.stop_reads.saturating_sub(STOP_READ_MS - PARKED_COAST_MS))
        } else { 0 };
        let stride = if walking && now < until { fresh.min(until) } else { 0 };
        self.stop_reads_until().max(stride).max(self.rail_until)
    }

    pub(super) fn poll_live(&self, now: u64) -> bool {
        now <= self.steering_until() || now < self.rail_until
    }

    pub(super) fn clear_contact(&mut self) {
        self.rail_foot = None;
        self.rail_hit = None;
        self.rail_until = 0;
    }

    pub(super) fn coasting(&self, now: u64) -> bool {
        self.stop_reads.saturating_sub(now) > STOP_READ_MS - PARKED_COAST_MS
    }

    pub(super) fn stop_reads_until(&self) -> u64 {
        if self.planted { self.stop_reads } else { 0 }
    }

    pub(super) fn settling(&self, now: u64) -> bool {
        // After either a walk or a sprint, a skipped physics update can
        // still return the feet to a stale world-space position for 2.45 s.
        // The idle turn delay in deck_turn is independent and slow-only.
        self.planted && now < self.stop_reads
    }

    pub(super) fn publish(&mut self, applied: &mut Option<Walk>, goal: Option<Walk>, now: u64) {
        if goal.is_none() { self.clear_contact(); }
        if applied.is_some() && goal.is_none() { self.timed = TimedHull::default(); }
        if applied.is_none() || goal.is_none() { self.input = None; self.idle = None; self.facing = None; }
        let Some((a, b)) = applied.zip(goal).filter(|(a, b)| {
            a.support == b.support
                && (a.support.is_some() || (a.offset == b.offset && a.z == b.z))
                && a.car.map(|c| c.0) == b.car.map(|c| c.0)
                && (a.z - b.z).abs() < 0.5
                && (0..2).all(|i| (a.offset[i] + a.step[i] - b.offset[i] - b.step[i]).abs() < 0.5)
        }) else {
            // First contact, a lift transfer, a replaced plate or a release.
            self.stride = None;
            self.sent = now;
            *applied = goal;
            return;
        };
        self.span = now.saturating_sub(self.sent).clamp(12, 120);
        self.sent = now;
        // If a command interrupts the preceding step at a corner, finish
        // that approved segment first. A chord can clip a blocked cell.
        let via = self.stride.map(|(_, _, previous)| previous);
        self.stride = Some((a, via, b));
    }

    // Manual steps have already been checked at the current frame time.
    // Never replay a previous trial or elevator command on top of them.
    pub(super) fn direct(&mut self, applied: &mut Option<Walk>, step: Walk, now: u64) {
        self.sent = now;
        self.stride = None;
        *applied = Some(step);
    }

    pub(super) fn sample(&mut self, applied: &mut Option<Walk>, now: u64) {
        let Some((from, via, mut to)) = self.stride else { return };
        let elapsed = now.saturating_sub(self.sent);
        if elapsed < self.span {
            let t = elapsed as f32 / self.span as f32;
            to = if let Some(bend) = via {
                let first = distance(from, bend);
                let second = distance(bend, to);
                let travel = t * (first + second);
                if travel < first {
                    blend(from, bend, travel / first)
                } else if second > 0. {
                    blend(bend, to, (travel - first) / second)
                } else {
                    to
                }
            } else {
                blend(from, to, t)
            };
        } else {
            self.stride = None;
        }
        to.rise = applied.map_or(0., |p| (to.z - p.z).clamp(-0.35, 0.35));
        *applied = Some(to);
    }

    pub(super) fn at_wheel(&mut self, cap: f32, now: u64) {
        if self.wheel.as_ref().is_none_or(|wheel| now > wheel.until) {
            self.steer(None, now);
            self.wheel = Some(Wheel::default());
        }
        if let Some(wheel) = self.wheel.as_mut() {
            wheel.cap = cap;
            wheel.until = now + 250;
        }
    }

    pub(super) fn wheel(&mut self, now: u64) -> Option<&mut Wheel> {
        self.wheel.as_mut().filter(|wheel| now <= wheel.until)
    }

    pub(super) fn steer(&mut self, order: Option<HelmOrder>, now: u64) {
        self.wheel = None;
        let next = order.filter(|o| o.aim.is_finite() && o.speed.is_finite() && o.speed > 0.
            && o.radius.is_finite() && o.radius > 0.);
        if next.is_none() || self.rudder.is_none_or(|(_, until)| now > until) {
            self.fix = None;
            self.last_game_ms = None;
            self.left_anchor = false;
            self.stopped_since = None;
            self.next_wake = 0;
            self.last_wet = None;
            self.yaw_rate = 0.;
        }
        if next.is_some() { self.rail_until = 0; }
        self.rudder = next.map(|o| (o, now + 250));
    }

    pub(super) fn steering_until(&self) -> u64 {
        self.rudder.map_or(0, |(_, until)| until)
    }

    // Simulation time governs travel even when the game is slowed down.
    // Wall time still expires the captain's orders and rejects long gaps.
    pub(super) fn game_step(&mut self, game_ms: Option<u32>) -> Option<u32> {
        let last = std::mem::replace(&mut self.last_game_ms, game_ms)?;
        game_ms?.checked_sub(last).filter(|ms| (1..=50).contains(ms))
    }

    // Native water contact can briefly disappear between waves. Only an
    // already moving ship within one second and ten metres of actual hull
    // contact can coast. A simulated step never renews the contact window.
    // Clearance and a fresh local depth reading are still required.
    pub(super) fn recent_water(&mut self, b: [f32; 3], now: u64, wet: bool) -> bool {
        if !self.left_anchor || self.rudder.is_none_or(|(_, end)| now > end)
            || !b.into_iter().all(f32::is_finite) || b[2].abs() >= 2.
        {
            self.last_wet = None;
            return false;
        }
        if wet {
            self.last_wet = Some(([b[0], b[1]], now));
        }
        self.last_wet.is_some_and(|([x, y], t)| {
            now.checked_sub(t).is_some_and(|age| age <= 1000)
                && (x - b[0]).hypot(y - b[1]) <= 10.
        })
    }

    // A distant, off-camera boat can stop integrating XY entirely while
    // still bobbing. Never accumulate travel debt or advance on a frame
    // where physics has already moved it, even sideways.
    pub(super) fn remote_step(&self, b: [f32; 3], yaw: f32, now: u64, game_ms: u32) -> Option<[f32; 3]> {
        let (order, until) = self.rudder?;
        let (p, at) = self.fix?;
        let ms = now.saturating_sub(at);
        if !self.left_anchor || now > until || order.speed < 2. || !(1..=50).contains(&ms)
            || b[..2] != p[..2] || b[2] >= 2. {
            return None;
        }
        let step = (order.speed * game_ms as f32 * 0.001).min(0.25);
        let (s, c) = yaw.sin_cos();
        Some([b[0] - s * step, b[1] + c * step, b[2]])
    }

    // Sample turn first so even a sideways drift ends the stationary phase.
    // Use the captain's current throttle, never a synthetic yaw or position.
    pub(super) fn departure_speed(&self, now: u64) -> Option<f32> {
        let (order, until) = self.rudder?;
        // A distant drive may sleep again when the passenger moves aft.
        // As on departure, refresh only after confirmed zero XY travel. Keep
        // the captain's original speed, timeout and water checks in force.
        ((!self.left_anchor || self.retrying(now)) && now <= until && self.fix.is_some()).then_some(order.speed)
    }

    fn retrying(&self, now: u64) -> bool {
        self.stopped_since.is_some_and(|at| (60..2_000).contains(&now.saturating_sub(at)))
    }

    // The game can re-anchor an unattended boat while it is off camera.
    // A fresh launch request does not count as progress. Only actual XY
    // movement can keep the captain's voyage alive.
    pub(super) fn wake_due(&mut self, now: u64) -> bool {
        if now < self.next_wake || self.rudder.is_none_or(|(_, until)| now > until) || !self.retrying(now) {
            return false;
        }
        self.next_wake = now + 750;
        true
    }

    pub(super) fn turn(&mut self, point: [f32; 3], heading: f32, now: u64) -> Option<(f32, f32)> {
        let (order, until) = self.rudder?;
        if now > until {
            self.steer(None, now);
            return None;
        }
        let (last, at) = self.fix.replace((point, now))?;
        if point[0] != last[0] || point[1] != last[1] {
            self.left_anchor = true;
            self.stopped_since = None;
        } else if self.left_anchor && order.speed >= 1. && now.saturating_sub(at) <= 100 {
            self.stopped_since.get_or_insert(at);
        } else {
            self.stopped_since = None;
        }
        let dt = now.saturating_sub(at).min(80) as f32 * 0.001;
        let (s, c) = heading.sin_cos();
        let advance = (point[1] - last[1]) * c - (point[0] - last[0]) * s;
        // Measure headway at the physical drive point, never from the
        // commanded speed. No steering from bobbing, sliding or a relocation.
        let change = RUDDER_DPS2.to_radians() * dt;
        if dt <= 0. || advance <= 0. || advance > order.speed * dt + 1. {
            self.yaw_rate -= self.yaw_rate.clamp(-change, change);
            return None;
        }
        let (sin, cos) = (order.aim - heading).sin_cos();
        let mut error = sin.atan2(cos);
        // When the mark is dead astern a tiny position correction must
        // not change the side on which we have started rounding.
        if error.abs() > 165_f32.to_radians() && self.yaw_rate != 0. {
            error = error.abs().copysign(self.yaw_rate);
        }
        let max_rate = (0.86 / order.radius).clamp(TURN_DPS.to_radians(), 4.8_f32.to_radians());
        let limit = (order.speed / order.radius).min(max_rate);
        let desired = (error * 0.45).clamp(-limit, limit);
        // Build rudder pressure over several seconds and unwind through
        // zero on a reversal, even if a new sounding changes the order.
        self.yaw_rate += (desired - self.yaw_rate).clamp(-change, change);
        let arc = (advance / order.radius).min(limit * dt);
        let mut delta = (self.yaw_rate * dt).clamp(-arc, arc);
        if delta.signum() == error.signum() && delta.abs() >= error.abs() {
            delta = error;
            self.yaw_rate = 0.;
        }
        (delta.abs() > 1e-7).then_some((heading + delta, order.speed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_clock_emits_once_even_across_script_delays_and_wrap() {
        let mut m = Motion::default();
        assert!(m.begin_frame(Some(u32::MAX), 10));
        assert!(!m.begin_frame(Some(u32::MAX), 17));
        assert!(m.begin_frame(Some(0), 17));
        assert!(m.begin_frame(Some(1), 18));
        assert!(!m.begin_frame(Some(1), 26));
        assert_eq!(m.missed(), 0);
        assert!(m.begin_frame(Some(4), 50));
        assert_eq!(m.missed(), 2);
        assert!(!m.begin_frame(None, 51));
        assert!(m.begin_frame(None, 53));
        assert!(m.begin_frame(Some(5), 53));
    }

    fn show(m: &mut Motion, id: u32, xy: [f32; 2], h: f32) -> ([f32; 3], f32) {
        let now = u64::from(id) * 17;
        assert!(m.begin_frame(Some(id), now));
        let b = [xy[0], xy[1], (id % 7) as f32];
        let pose = m.display_pose(b, h, now);
        assert_eq!(pose.0[2], b[2]);
        pose
    }

    #[test]
    fn same_millisecond_and_a_slow_frame_do_not_release_the_hull_lag() {
        let mut m = Motion::default();
        for ms in [0, 20, 40, 60, 80, 100, 120] {
            m.display_pose([ms as f32 * 0.012, 0., 1.], 0., ms);
        }
        let p = m.display_pose([1.46, 0., 2.], 0., 120);
        assert!((p.0[0] - 0.84).abs() < 0.0001);
        assert_eq!(p.0[2], 2.);
        let p = m.display_pose([2.88, 0., 2.], 0., 240);
        assert!((p.0[0] - 2.28).abs() < 0.0001);
    }

    #[test]
    fn captain_softens_a_missed_placement_without_a_rebound_or_changing_the_route() {
        let mut m = Motion::default();
        let mut prev = 0.;
        for id in (0..=50).filter(|&n| n != 12) {
            let now = u64::from(id) * 17;
            if id % 6 == 0 {
                m.steer(Some(HelmOrder { aim: 0., speed: 7.5, radius: 200. }), now);
            }
            let x = id.min(38) as f32 * 0.1275;
            let (p, h) = show(&mut m, id, [x, 0.], x * 0.002);
            let step = p[0] - prev;
            assert!((0.0..=0.144).contains(&step));
            if (7..38).contains(&id) { assert!(step > 0.1274); }
            assert!((h - p[0] * 0.002).abs() < 1e-6);
            prev = p[0];
        }
        assert_eq!(m.missed(), 1);
        assert_eq!(prev, 38. * 0.1275);
    }

    #[test]
    fn captain_absorbs_a_late_double_frame_at_different_refresh_rates() {
        for ms in [9u64, 17, 33] {
            let mut m = Motion::default();
            let mut now = 0;
            let mut before = 0.;
            for id in (0..80).filter(|&id| id != 30) {
                now += if id == 31 { ms * 2 + 12 } else { ms };
                m.steer(Some(HelmOrder { aim: 0., speed: 7.5, radius: 200. }), now);
                assert!(m.begin_frame(Some(id), now));
                let x = now as f32 * 0.0075;
                let (p, _) = m.display_pose([x, 0., 0.], 0., now);
                assert!(p[0] >= before && p[0] <= x);
                assert!(p[0] - before < (ms as f32 * 1.1 + 1.) * 0.0075);
                if id == 79 { assert!((x - p[0] - 0.375).abs() < 0.0001); }
                before = p[0];
            }
        }
    }

    #[test]
    fn skipped_callbacks_keep_speed_then_settle_exactly() {
        let mut m = Motion::default();
        let mut prev = 0.;
        let mut previous = 0;
        for id in 0..=111 {
            if id <= 105 && id % 10 == 9 { continue; }
            let x = id.min(105) as f32 * 0.2;
            let at = show(&mut m, id, [x, 0.], 0.).0[0];
            let step = (at - prev) / (id - previous).max(1) as f32;
            assert!((-0.00001..=0.20001).contains(&step));
            if (7..=105).contains(&id) { assert!((step - 0.2).abs() < 0.00001); }
            assert!((0.0..=0.67).contains(&(x - at)));
            previous = id;
            prev = at;
        }
        assert_eq!(m.missed(), 10);
        assert_eq!(prev, 21.);
    }

    #[test]
    fn clustered_gaps_at_cruise_speed_pay_back_without_a_surge() {
        let mut m = Motion::default();
        let mut prev = 0.;
        let mut id = 0;
        for n in 0..40 {
            let frames = match n { 12 | 14 => 2, 13 => 3, _ => 1 };
            id += frames;
            let x = if n <= 14 { (id - 1) as f32 * 0.125 } else { 2.25 };
            let at = show(&mut m, id, [x, 0.], 0.).0[0];
            let step = (at - prev) / frames as f32;
            assert!((0.0..=0.12501).contains(&step));
            if (7..=14).contains(&n) { assert!((step - 0.125).abs() < 0.00001); }
            assert!(at <= x);
            if n >= 24 { assert_eq!(at, x); }
            prev = at;
        }
        assert_eq!(m.missed(), 4);
    }

    #[test]
    fn aft_turn_matches_elapsed_time_across_recorded_burst_and_north() {
        let mut m = Motion::default();
        let mut last: Option<(u32, [f32; 2])> = None;
        for id in (21600..21619).chain([21619,21621,21623,21625,21627,21630,21632]).chain(21633..21649) {
            let t = (id-21600) as f32 / 60.;
            let yaw = (358. + 5. * t).rem_euclid(360.).to_radians();
            let (b,h) = show(&mut m, id, [0.,3.*t], yaw);
            let aft = [b[0]+117.5*h.sin(), b[1]-117.5*h.cos()];
            if let Some((prior, [x,y])) = last {
                let step = (aft[0]-x).hypot(aft[1]-y) / (id-prior) as f32;
                assert!(step < 0.19);
                if id > 21608 { assert!(step > 0.16); }
            }
            last = Some((id, aft));
            assert!((h-yaw).abs().to_degrees() < 0.497);
        }
    }

    #[test]
    fn stopping_after_a_gap_pays_the_exact_distance_without_overshoot() {
        let mut m = Motion::default();
        assert!(m.begin_frame(Some(u32::MAX), 0));
        m.display_pose([0.; 3], -0.001, 0);
        for id in 1..=9u32 {
            let now = u64::from(id + 1) * 20;
            assert!(m.begin_frame(Some(id), now));
            let (b, h) = m.display_pose([0.4, 0., 1.], 0.001, now);
            // Linear 40 ms burst then a standstill, integrated over 100 ms.
            let fraction = [0.2, 0.4, 0.6, 0.8, 0.95, 1., 1., 1., 1.][id as usize - 1];
            assert!((b[0] - 0.4 * fraction).abs() < 0.00001);
            assert!((h - (0.002 * fraction - 0.001)).abs() < 0.000001);
        }
    }

    #[test]
    fn analog_noise_is_rejected_but_starts_reversals_and_stops_are_immediate() {
        for dt in [8, 17, 33] {
            let mut m = Motion::default();
            for n in 0..40 {
                let v = if n % 2 == 0 { 0.17 } else { 0.19 };
                assert_eq!(m.walk_input([0.,v], n*dt, true), [0.,0.]);
            }
            assert_eq!(m.walk_input([0.45,0.],40*dt,true), [0.45,0.]);
            for n in 41..80 {
                let v = if n%2 == 0 { 0.42 } else { 0.48 };
                let x = m.walk_input([v,0.],n*dt,true)[0];
                assert!((x-0.45).abs() < 0.023);
            }
            assert_eq!(m.walk_input([-0.45,0.],80*dt,true), [-0.45,0.]);
            assert_eq!(m.walk_input([0.,0.],81*dt,true), [0.;2]);
            assert_eq!(m.walk_input([0.,1.],82*dt,true), [0.,1.]);
            assert_eq!(m.walk_input([0.,0.19],82*dt+90,true), [0.;2]);
            assert_eq!(m.walk_input([0.,1.],83*dt,false), [0.;2]);
            assert_eq!(m.walk_input([0.,f32::NAN],84*dt,true), [0.;2]);
        }
    }

    #[test]
    fn teleports_long_stalls_and_releases_drop_all_deferred_travel() {
        for (id, x, h, release) in [(3, 20., 0., false), (3, 0.6, 1., false),
                                    (12, 0.6, 0., false), (3, 0.6, 0., true)] {
            let mut m = Motion::default();
            show(&mut m, 0, [0., 0.], 0.);
            show(&mut m, 2, [0.4, 0.], 0.);
            if release { m.publish(&mut Some(target(0., 0.)), None, 30); }
            for n in id..id + 5 {
                let (b, angle) = show(&mut m, n, [x, 0.], h);
                assert_eq!((b[0], angle), (x, h));
            }
        }
    }

    fn target(x: f32, z: f32) -> Walk {
        Walk {
            offset: [0.; 2], step: [x, 0.], z, enclosed: true, support: Some([1, 2]),
            followers: [[0; 2]; 4], rise: 0., car: Some(([3, 4], z + 2.)), riding: true,
        }
    }

    #[test]
    fn idle_turn_preserves_facing_relative_to_rail_in_both_directions() {
        let mut m = Motion::default();
        let w = target(-51., 34.78);
        let mut facing = 1.3;
        for id in 0..=240 {
            let degrees = 355. + (120. - (id as f32 - 120.).abs()) * 0.075;
            let h = degrees.to_radians().rem_euclid(std::f32::consts::TAU);
            if id == 50 { facing += 0.4; } // player turns independently
            facing += m.deck_turn(w, h, id * 16, true, [0., 0.]).unwrap_or(0.);
            let wanted = 1.3 + (degrees - 355.).to_radians() + if id >= 50 { 0.4 } else { 0. };
            assert!((facing - wanted).abs() < 0.00002);
        }
    }

    #[test]
    fn facing_survives_delayed_readback_but_respects_an_independent_turn() {
        let mut m = Motion::default();
        for i in 1..=10 {
            let requested = m.passenger_heading(0., -0.05_f32.to_radians()).unwrap();
            assert!((requested.to_degrees() - (360. - i as f32 * 0.05)).abs() < 0.001);
        }
        let face = m.passenger_heading(0.4, 0.001).unwrap();
        assert!((face - 0.401).abs() < 0.00001);
        assert_eq!(m.passenger_heading(f32::NAN, 0.), None);
    }

    #[test]
    fn idle_turn_releases_on_input_airborne_steps_or_discontinuities() {
        let mut m = Motion::default();
        let w = target(-51., 34.78);
        let zero = [0.; 2];
        assert_eq!(m.deck_turn(w, 0., 0, true, zero), None);
        assert_eq!(m.deck_turn(w, 0.001, 17, true, [0.3, 0.]), None);
        assert_eq!(m.deck_turn(w, 0.002, 34, true, zero), None);
        assert_eq!(m.deck_turn(w, 0.003, 51, false, zero), None);
        assert_eq!(m.deck_turn(w, 0.004, 68, true, zero), None);
        assert_eq!(m.deck_turn(w, 0.005, 200, true, zero), None);
        assert_eq!(m.deck_turn(w, 1., 220, true, zero), None);
        assert_eq!(m.deck_turn(target(-50.95,34.78), 1.001, 237, true, zero), None);
        m.publish(&mut Some(w), None, 239);
        assert_eq!(m.deck_turn(w, 1.002, 254, true, zero), None);
    }

    #[test]
    fn fixed_post_carriage_only_for_a_resting_passenger_underway() {
        let mut m = Motion::default();
        let mut w = target(22.98, 31.78);
        w.riding = false;
        let neutral = [0.; 2];
        m.steer(Some(HelmOrder { aim: 1., speed: 7.5, radius: 200. }), 1);
        m.deck_turn(w, 0., 10, true, neutral);
        assert!(!m.planted());
        m.deck_turn(w, 0.001, 27, true, neutral);
        assert!(m.planted());
        m.deck_turn(w, 0.002, 44, true, [0.45, 0.]);
        assert!(!m.planted());
        for t in [61, 78] { m.deck_turn(w, 0.003, t, true, neutral); }
        assert!(m.planted());
        m.deck_turn(w, 0.004, 95, false, neutral);
        assert!(!m.planted());
        w.riding = true;
        for t in [112, 129] { m.deck_turn(w, 0.005, t, true, neutral); }
        assert!(!m.planted());
        w.riding = false;
        for t in [146, 163] { m.deck_turn(w, 0.006, t, true, neutral); }
        assert!(m.planted());
        m.deck_turn(w, 0.007, 255, true, neutral);
        assert!(!m.planted());
    }

    #[test]
    fn blocked_parked_coast_only_plants_at_the_edge_until_new_input() {
        let mut m = Motion::default();
        let mut w = Walk { riding: false, enclosed: false, ..target(-4.65, 34.78) };
        m.walk_input([-1., 0.], 1, true);
        let neutral = m.walk_input([0.; 2], 20, true);
        assert!(!m.blocked_coast(w, 20, 0.10));
        m.deck_turn(w, 0., 20, true, neutral);
        w.step = [-4.724, -0.434];
        assert!(!m.blocked_coast(w, 37, 0.10)); // still coasting
        m.deck_turn(w, 0., 37, true, neutral);
        assert!(!m.blocked_coast(w, 54, 0.001));
        assert!(!m.blocked_coast(w, 54, 1.26));
        assert!(!m.blocked_coast(Walk { support: Some([8, 9]), ..w }, 54, 0.10));
        assert!(!m.blocked_coast(Walk { riding: true, ..w }, 54, 0.10));
        assert!(!m.blocked_coast(Walk { enclosed: true, ..w }, 54, 0.10));
        assert!(m.blocked_coast(w, 54, 0.169));
        assert!(!m.blocked_coast(w, 151, 0.169));
        m.deck_turn(w, 0., 54, false, neutral);
        assert!(!m.blocked_coast(w, 71, 0.169));
        m.deck_turn(w, 0., 71, true, neutral);
        assert!(m.blocked_coast(w, 88, 0.169));
        m.walk_input([1., 0.], 88, true);
        assert!(!m.blocked_coast(w, 88, 0.169));
        m.walk_input([0.; 2], 105, true);
        m.deck_turn(w, 0., 1299, true, neutral);
        assert!(!m.blocked_coast(w, 1306, 0.169));
    }

    #[test]
    fn rail_plant_requires_a_returned_foot_and_stops_on_first_input() {
        let w = Walk { riding: false, enclosed: false, ..target(-4.738, 34.78) };
        let start = || {
            let mut m = Motion::default();
            m.walk_input([-1., 0.], 1, true);
            m.walk_input([0.; 2], 20, true);
            assert!(!m.replant(w, 24, true, false, 0.));
            assert!(!m.replant(w, 40, true, true, 0.054));
            assert!(m.replant(w, 56, true, false, 0.0002));
            m
        };
        let mut m = start();
        assert!(m.replant(w, 73, true, false, 0.));
        m.walk_input([0., 0.9], 89, true);
        assert!(!m.replant(w, 89, true, false, 0.));
        assert!(!start().replant(w, 73, false, false, 0.));
        assert!(!start().replant(w, 73, true, false, 0.004));
        assert!(!start().replant(w, 132, true, false, 0.));
        assert!(!start().replant(Walk { step: [-4.738, 0.002], ..w }, 73, true, false, 0.));
        assert!(!start().replant(Walk { rise: 0.01, ..w }, 73, true, false, 0.));
        assert!(!start().replant(Walk { support: None, ..w }, 73, true, false, 0.));
        assert!(!start().replant(w, 1221, true, false, 0.));
    }

    #[test]
    fn parked_tangent_needs_a_repeat_after_an_actual_correction() {
        let edge = Walk { riding: false, enclosed: false, ..target(-4.739, 34.78) };
        let trial = |recovered: bool, tangent: f32, forward: f32, miss, next: Walk, now| {
            let mut m = Motion::default();
            m.walk_input([-1., 0.], 1, true);
            let rest = m.walk_input([0.; 2], 20, true);
            m.deck_turn(edge, 0., 20, true, rest);
            let first = Walk { step: [-4.739, 0.00429], ..edge };
            assert!(!m.tangent_rebound(first, 37, Some([0., -0.05761])));
            m.deck_turn(first, 0., 37, true, rest);
            if recovered {
                assert!(!m.tangent_rebound(first, 54, Some([0.; 2])));
                m.deck_turn(first, 0., 54, true, rest);
            }
            let w = Walk { step: [first.step[0] + forward, first.step[1] + tangent], ..next };
            m.tangent_rebound(w, now, miss)
        };
        let hit = Some([0., -0.054]);
        assert!(trial(true, 0.0037, 0., hit, edge, 71));
        assert!(!trial(false, 0.0037, 0., hit, edge, 54)); // no return to contact
        assert!(!trial(true, 0.0037, 0., None, edge, 71)); // input, aim or gait
        assert!(!trial(true, 0.0037, 0., hit, edge, 141)); // stale hit
        assert!(!trial(true, 0.0037, 0., Some([0., 0.054]), edge, 71));
        assert!(!trial(true, 0.0037, 0., hit, Walk { rise: 0.01, ..edge }, 71));
        assert!(!trial(true, 0.0037, 0., hit, Walk { support: Some([3, 4]), ..edge }, 71));
        assert!(!trial(true, 0.0037, 0.002, hit, edge, 71));
        assert!(!trial(true, 0.0037, 0., hit, edge, 62)); // 0.46 m/s slide
        assert!(!trial(true, 0.012, 0., hit, edge, 71)); // along the rail
        assert!(!trial(true, 0.004, 0., Some([0., -0.032]), edge, 71));
    }

    #[test]
    fn passenger_reads_fill_only_live_frames_and_never_extend_steering() {
        let mut m = Motion::default();
        assert_eq!(m.passenger_reads(1, true, false), 0);
        m.steer(Some(HelmOrder { aim: 1., speed: 7.5, radius: 200. }), 10);
        assert_eq!(m.passenger_reads(50, true, false), 125);
        assert!(m.begin_frame(Some(91), 51));
        assert!(!m.begin_frame(Some(91), 52));
        assert_eq!(m.passenger_reads(60, false, false), 0);
        assert_eq!(m.passenger_reads(251, true, false), 260);
        assert_eq!(m.passenger_reads(261, true, false), 0);
        assert!(!m.poll_live(261));
        assert_eq!(m.steering_until(), 260);
    }

    #[test]
    fn renewed_contact_polls_only_until_input_timeout_or_departure() {
        let mut m = Motion::default();
        m.walk_input([1., 0.], 1, true);
        m.walk_input([0.; 2], 20, true);
        assert_eq!(m.passenger_reads(21, false, false), 0);
        assert_eq!(m.passenger_reads(100, false, true), 175);
        assert!(m.poll_live(174));
        assert!(!m.poll_live(175));
        assert_eq!(m.passenger_reads(1200, false, true), 1220);
        assert!(!m.poll_live(1220));
        assert_eq!(m.passenger_reads(1201, true, false), 0);
        assert!(!m.poll_live(1202));
        assert_eq!(m.passenger_reads(1203, false, true), 1220);
        m.steer(Some(HelmOrder { aim: 1., speed: 7.5, radius: 200. }), 1204);
        m.steer(None, 1206);
        assert!(!m.poll_live(1207));
    }

    #[test]
    fn extra_stop_reads_are_bounded_and_require_a_grounded_passenger() {
        for speed in [0.45, 0.9668, 1.0] {
            let mut m = Motion::default();
            let mut w = target(0., 0.);
            w.riding = false;
            m.walk_input([speed, 0.], 1, true);
            for t in [21, 41, 60, 81] {
                m.steer(Some(HelmOrder { aim: 1., speed: 7.5, radius: 200. }), t);
                let stick = m.walk_input([0., 0.], t, true);
                m.deck_turn(w, 0., t, t != 81, stick);
                assert_eq!(m.stop_reads_until(), if t == 41 || t == 60 { 2621 } else { 0 });
                assert_eq!(m.settling(t), t == 41 || t == 60);
            }
            m.walk_input([0.55, 0.], 90, true);
            assert_eq!(m.stop_reads_until(), 0);
        }
    }

    #[test]
    fn sprint_release_keeps_contact_correction_but_never_suppresses_idle_turns() {
        let mut m = Motion::default();
        let mut w = target(8., 34.78);
        w.riding = false;
        m.walk_input([0.9668, 0.], 0, true);
        for t in (20..=2660).step_by(20) {
            m.steer(Some(HelmOrder { aim: 1., speed: 7.5, radius: 200. }), t);
            let stick = m.walk_input([0., 0.], t, true);
            let turn = m.deck_turn(w, t as f32 * 0.00004, t, true, stick);
            assert_eq!(turn.is_some(), t > 20);
            assert_eq!(m.settling(t), t > 20 && t < 2620);
        }
    }

    #[test]
    fn partial_release_keeps_carriage_without_fighting_the_stop_animation() {
        let mut m = Motion::default();
        let mut w = target(8., 34.78);
        w.riding = false;
        let order = HelmOrder { aim: 1., speed: 7.5, radius: 200. };
        m.walk_input([0.45, 0.], 0, true);
        for now in (20..=2660).step_by(20) {
            m.steer(Some(order), now);
            let stick = m.walk_input([0.17, 0.], now, true);
            assert_eq!(stick, [0.; 2]);
            let turn = m.deck_turn(w, now as f32 * 0.00004, now, true, stick);
            assert_eq!(m.planted(), now > 20);
            assert_eq!(turn.is_some(), now >= 1370);
            assert_eq!(m.settling(now), now > 20 && now < 2620);
            if let Some(delta) = turn { assert!((delta - 0.0008).abs() < 1e-6); }
        }
        let stick = m.walk_input([-0.55, 0.], 2680, true);
        m.deck_turn(w, 0., 2680, true, stick);
        assert_eq!(stick, [-0.55, 0.]);
        assert!(!m.planted());
    }

    #[test]
    fn glass_doors_only_open_on_the_upper_floor() {
        let mut w = target(-117.5, 34.78);
        w.riding = false;
        w.step[1] = -4.955;
        assert_eq!(door_angle(super::super::GLASS_LEFT, Some(w)), 0.);
        w.enclosed = false;
        assert_eq!(door_angle(super::super::GLASS_LEFT, Some(w)), 90.);
        assert_eq!(door_angle(super::super::GLASS_RIGHT, Some(w)), -90.);
        assert_eq!(door_angle(super::super::STAIR_DOOR, Some(w)), 0.);
    }

    #[test]
    fn door_is_clear_before_crossing_from_either_side() {
        let mut w = target(-116.274, 7.55);
        w.step[1] = 1.129;
        assert_eq!(door_angle(super::super::STAIR_DOOR, Some(w)), 0.);
        w.riding = false;
        for sign in [-1., 1.] {
            let mut previous = -90.;
            for i in 0..=45 {
                w.step[0] = -116.274 + sign * i as f32 * 0.1;
                let angle = door_angle(super::super::STAIR_DOOR, Some(w));
                if i <= 25 { assert_eq!(angle, -90.); }
                assert!(angle >= previous && angle - previous < 9.);
                previous = angle;
            }
            assert_eq!(previous, 0.);
        }
    }

    #[test]
    fn cabin_casing_is_restored_during_rides_and_on_other_floors() {
        let mut w = target(0., 7.55);
        w.offset = [47.304, 10.496];
        let m = Motion::default();
        assert!(!on_cabin_landing(Some(w)));
        assert!(!m.overlaps_exterior(Some(w), true));
        w.riding = false;
        assert!(on_cabin_landing(Some(w)));
        assert!(m.overlaps_exterior(Some(w), false));
        w.enclosed = false;
        assert!(!m.overlaps_exterior(Some(w), true));
        assert!(!on_cabin_landing(Some(w)));
        w.enclosed = true;
        w.offset = super::super::AFT_LOBBY;
        assert!(!on_cabin_landing(Some(w)));
        assert!(!on_cabin_landing(None));
    }

    #[test]
    fn both_lower_lift_halls_clear_the_exterior_until_departure() {
        let m = Motion::default();
        for offset in [super::super::AFT_LOBBY, [47.304, 10.496]] {
            let mut w = target(0., 7.55);
            w.riding = false;
            w.offset = offset;
            assert!(m.overlaps_exterior(Some(w), false));
            w.riding = true;
            assert!(!m.overlaps_exterior(Some(w), true));
            w.riding = false;
            w.support = None;
            assert!(!m.overlaps_exterior(Some(w), true));
        }
    }

    #[test]
    fn hull_returns_before_lift_and_when_leaving_the_lower_deck() {
        let m = Motion::default();
        let mut w = target(-112., 7.);
        w.riding = false;
        w.step[1] = 1.125;
        assert!(m.overlaps_exterior(Some(w), false));
        // The same stair point in the passage coordinate frame.
        w.offset = [-100.5, -0.5];
        w.step = [-17., 5.8];
        assert!(m.overlaps_exterior(Some(w), true));
        assert!(!m.overlaps_exterior(Some(w), false));
        w.step[1] = 8.;
        assert!(!m.overlaps_exterior(Some(w), true));
        w.step[1] = 2.;
        assert!(m.overlaps_exterior(Some(w), false));
        w.riding = true;
        assert!(!m.overlaps_exterior(Some(w), true));
        w.riding = false;
        w.enclosed = false;
        assert!(!m.overlaps_exterior(Some(w), true));
        assert!(!m.overlaps_exterior(None, true));
    }

    #[test]
    fn each_frame_shares_the_same_step_and_vertical_delta() {
        let mut motion = Motion::default();
        let mut p = None;
        motion.publish(&mut p, Some(target(0., 7.)), 100);
        let mut end = target(0.16, 7.29);
        end.offset[0] = -100.;
        end.step[0] += 100.;
        motion.publish(&mut p, Some(end), 200);
        for n in 1..=5 {
            motion.sample(&mut p, 200 + 20 * n);
            let at = p.unwrap();
            assert!((at.step[0] + at.offset[0] - 0.032 * n as f32).abs() < 0.00002);
            assert!((at.rise - 0.058).abs() < 0.00001);
            assert!((at.car.unwrap().1 - at.z - 2.).abs() < 0.00001);
        }
        motion.publish(&mut p, Some(target(0.32, 7.5)), 300);
        motion.publish(&mut p, None, 310);
        motion.sample(&mut p, 380);
        assert!(p.is_none());
    }

    #[test]
    fn a_corner_keeps_the_last_approved_cell_even_on_an_early_command() {
        for support in [None, Some([1, 2])] {
            let mut motion = Motion::default();
            let mut p = None;
            let point = |x, y| Some(Walk { support, step: [x, y], ..target(0., 7.) });
            motion.publish(&mut p, point(-116.610, 1.24), 100);
            motion.publish(&mut p, point(-116.751, 1.24), 210);
            motion.sample(&mut p, 310);
            motion.publish(&mut p, point(-116.751, 1.40), 310);
            motion.sample(&mut p, 330);
            let [x, y] = p.unwrap().step;
            assert!(x < -116.75 && y > 1.25 && y < 1.30);
        }
    }

    #[test]
    fn departure_does_not_restart_from_a_sideways_drift_or_anchor() {
        let order = HelmOrder { aim: 1., speed: 0.4, radius: 200. };
        let mut m = Motion::default();
        m.steer(Some(order), 0);
        assert_eq!(m.departure_speed(0), None);
        for (ms, x, speed) in [(0, 5., Some(0.4)), (16, 5.01, None), (32, 5.01, None)] {
            assert_eq!(m.turn([x, 2., 0.], 0., ms), None);
            assert_eq!(m.departure_speed(ms), speed);
        }
        m.steer(Some(HelmOrder { speed: 0., ..order }), 48);
        assert_eq!(m.turn([5.01, 2., 0.], 0., 48), None);
        assert_eq!(m.departure_speed(48), None);
    }

    #[test]
    fn remote_drive_requires_a_live_game_clock_and_a_deck_contact() {
        let mut m = Motion::default();
        assert_eq!(m.game_step(Some(200)), None);
        assert_eq!(m.game_step(Some(200)), None);
        assert_eq!(m.game_step(Some(203)), Some(3));
        assert_eq!(m.game_step(Some(600)), None);
        assert_eq!(m.game_step(Some(5)), None);
        assert_eq!(m.game_step(None), None);
        assert_eq!(m.game_step(Some(21)), None);
        m.steer(None, 42);
        assert_eq!(m.game_step(Some(40)), None);
        let mut w = target(-144., 33.);
        w.step[1] = 8.5;
        let hull = [100., 200., 90_f32.to_radians()];
        assert!(aboard_at(w, hull, [244., 208.6, 36.007]));
        assert!(!aboard_at(w, hull, [244., 208.6, 0.]));
        assert!(!aboard_at(w, hull, [244., 214., 36.007]));
        w.support = None;
        assert!(!aboard_at(w, hull, [244., 208.6, 36.007]));
    }

    #[test]
    fn remote_step_requires_a_live_voyage_and_a_single_missing_physics_update() {
        let mut m = Motion::default();
        let order = HelmOrder { aim: 0., speed: 7.5, radius: 200. };
        m.steer(Some(order), 0);
        m.turn([0.; 3], 0., 0);
        assert_eq!(m.remote_step([0.; 3], 0., 16, 16), None);
        let b = [0., 1., 0.1];
        m.turn(b, 0., 16);
        assert_eq!(m.remote_step([0.001, 1., 0.], 0., 32, 16), None);
        assert_eq!(m.remote_step([0., 1.1, 0.], 0., 32, 16), None);
        assert_eq!(m.remote_step([0., 1., 2.], 0., 32, 16), None);
        assert_eq!(m.remote_step(b, 0., 16, 16), None);
        assert_eq!(m.remote_step(b, 0., 90, 16), None);
        let p = m.remote_step([0., 1., 0.2], 0., 32, 16).unwrap();
        assert!((p[1] - 1.12).abs() < 1e-6 && p[2] == 0.2);
        assert!((m.remote_step(b, 0., 32, 2).unwrap()[1] - 1.015).abs() < 1e-6);
        assert_eq!(m.remote_step(b, 90_f32.to_radians(), 65, 49).unwrap()[0], -0.25);
        m.turn(p, 0., 240);
        assert_eq!(m.remote_step(p, 0., 251, 11), None);
        m.steer(None, 252);
        assert_eq!(m.remote_step(p, 0., 255, 15), None);
    }

    #[test]
    fn water_contact_expires_by_time_distance_and_voyage() {
        let order = HelmOrder { aim: 0., speed: 7.5, radius: 200. };
        let mut m = Motion::default();
        m.steer(Some(order), 0);
        assert!(!m.recent_water([0.; 3], 0, true));
        m.turn([0.; 3], 0., 0);
        m.turn([0., 0.15, 0.], 0., 20);
        assert!(!m.recent_water([0.; 3], 20, false));
        assert!(m.recent_water([0.; 3], 40, true));
        assert!(!m.recent_water([0., 10.1, 0.], 80, false));
        for t in (200..=1000).step_by(200) {
            m.steer(Some(order), t);
            assert!(m.recent_water([0., 6., 0.], t, false));
        }
        assert!(!m.recent_water([0., 6., 0.], 1041, false));
        assert!(!m.recent_water([0., 6., f32::NAN], 1050, true));
        assert!(m.recent_water([0., 6., 0.], 1060, true));
        m.steer(None, 1070);
        assert!(!m.recent_water([0., 6., 0.], 1080, false));
        assert!(m.last_wet.is_none());
    }

    #[test]
    fn a_sleeping_drive_gets_bounded_retries_only_while_ordered_ahead() {
        let order = HelmOrder { aim: 0., speed: 7.5, radius: 200. };
        let mut m = Motion::default();
        m.steer(Some(order), 0);
        m.turn([0.; 3], 0., 0);
        for ms in (20..=2020).step_by(20) {
            if ms % 100 == 0 { m.steer(Some(order), ms); }
            assert_eq!(m.turn([0., 0.15, (ms % 300) as f32 * 0.001], 0., ms), None);
            let retry = (80..2020).contains(&ms);
            assert_eq!(m.departure_speed(ms), retry.then_some(7.5));
            assert_eq!(m.wake_due(ms), matches!(ms, 80 | 840 | 1600));
        }
        m.turn([0., 0.16, 0.], 0., 2040);
        for ms in [2100, 2160, 2220] {
            m.steer(Some(order), ms);
            m.turn([0., 0.16, 0.], 0., ms);
        }
        assert_eq!(m.departure_speed(2220), Some(7.5));
        m.turn([0., 0.17, 0.], 0., 2240);
        assert_eq!(m.departure_speed(2240), None);
        m.steer(None, 2241);
        assert_eq!(m.departure_speed(2241), None);
        assert!(!m.wake_due(2400));
    }

    #[test]
    fn departure_refresh_stops_on_motion_and_expires_with_the_order() {
        let order = HelmOrder { aim: 3., speed: 0.4, radius: 169. };
        let mut m = Motion::default();
        assert_eq!(m.departure_speed(0), None);
        m.steer(Some(order), 0);
        for ms in [0, 17, 33, 50] {
            assert_eq!(m.turn([2., 8., ms as f32 * 0.005], 0., ms), None);
            assert_eq!(m.departure_speed(ms), Some(0.4));
        }
        m.steer(Some(HelmOrder { speed: 0.56, ..order }), 55);
        assert_eq!(m.departure_speed(55), Some(0.56));
        let _ = m.turn([2., 8.01, 0.], 0., 67);
        assert_eq!(m.departure_speed(67), None);
        m.steer(Some(order), 80);
        assert_eq!(m.turn([2., 8.01, 0.], 0., 84), None);
        assert_eq!(m.departure_speed(84), None);
        m.steer(None, 85);
        assert_eq!(m.departure_speed(85), None);
        m.steer(Some(order), 100);
        let _ = m.turn([2., 8.01, 0.], 0., 100);
        assert_eq!(m.departure_speed(100), Some(0.4));
        assert_eq!(m.departure_speed(351), None);
        m.at_wheel(5., 352);
        assert_eq!(m.departure_speed(352), None);
    }

    #[test]
    fn turn_is_time_based_across_north_and_expires() {
        let order = HelmOrder { aim: 1_f32.to_radians(), speed: 7.5, radius: 200. };
        for period in [10, 20, 40] {
            let mut m = Motion::default();
            let mut h = 359_f32.to_radians();
            m.steer(Some(order), 0);
            assert_eq!(m.steering_until(), 250);
            assert!(m.turn([0.; 3], h, 0).is_none());
            for ms in (period..=200).step_by(period as usize) {
                let (next, speed) = m.turn([0., ms as f32 * 0.0075, 0.], h, ms).unwrap();
                assert_eq!(speed, 7.5);
                h = next;
            }
            assert!((h.to_degrees() - 359.014).abs() < 0.003);
            assert!(m.turn([0.; 3], h, 251).is_none());
            assert_eq!(m.steering_until(), 0);
            m.steer(Some(order), 300);
            m.steer(None, 320);
            assert!(m.turn([0.; 3], h, 330).is_none());
        }
    }

    #[test]
    fn captain_rounds_a_mark_without_orbiting_or_pivoting_in_place() {
        use super::super::super::cruise::{PIVOT, deck, throttle, turn_radius, turn_speed};
        for (d, angle, custom) in [(19., 180_f32, true), (41., -90., false), (282., -175., false), (750., 65., true)] {
            let mut b = [1500., -3200., 0.];
            let goal = deck::world(b, angle.to_radians(), [d, 0.], 0.);
            let mut p = deck::world(b, 0., [PIVOT, 0.], 0.);
            let mut m = Motion::default();
            let mut h = 0_f32;
            let mut engine = None;
            let mut arrived = false;
            let mut progress = (b, 0);
            for i in 0..4200 {
                let now = i * 50;
                let distance = (goal[0] - b[0]).hypot(goal[1] - b[1]);
                if distance < if custom { 18. } else { 40. } {
                    arrived = true;
                    break;
                }
                if (b[0] - progress.0[0]).hypot(b[1] - progress.0[1]) > 10. {
                    progress = (b, now);
                }
                assert!(now - progress.1 <= 15_000);
                let aim = (b[0] - goal[0]).atan2(goal[1] - b[1]);
                let (s, c) = (aim - h).sin_cos();
                let error = s.atan2(c);
                let radius = turn_radius(p, h, error, distance);
                let speed = throttle(engine, turn_speed(7.5, distance, error, radius, custom), now);
                engine = Some((speed, now));
                m.steer(Some(HelmOrder { aim, speed, radius }), now);
                if let Some((next, _)) = m.turn(p, h, now) {
                    assert!((next - h).abs() <= 4.8_f32.to_radians() * 0.05 + 1e-6);
                    h = next;
                }
                p = deck::world(p, h, [speed * 0.05, 0.], 0.);
                b = deck::world(p, h, [-PIVOT, 0.], 0.);
            }
            assert!(arrived, "failed to round {angle} degrees at {d} m");
        }
    }

    #[test]
    fn manual_helm_tracks_headway_in_both_directions_and_expires() {
        for sign in [1_f32, -1.] {
            let mut m = Motion::default();
            m.at_wheel(7.5, 0);
            let w = m.wheel(0).unwrap();
            assert!(w.step([0.; 3], 0., 1., 0., 0).is_none());
            assert_eq!(w.step([0.; 3], -0.02, 1., 0., 20), Some((0., 0.)));
            let mut h = 0.;
            for i in 1..=200 {
                let now = 20 + i * 20;
                m.at_wheel(7.5, now);
                let w = m.wheel(now).unwrap();
                let (next, speed) = w.step([0., sign * i as f32 * 0.15, 0.], h - sign * 0.014, 1., 12., now).unwrap();
                let (s, c) = (next - h).sin_cos();
                assert!(s.atan2(c) * sign < 0. && s.abs() < 0.00076);
                assert_eq!(speed, 7.5 * sign);
                h = next;
            }
            assert!(m.wheel(4271).is_none());
            m.at_wheel(12., 4280);
            assert_eq!(m.wheel(4280).unwrap().rate, 0.);
            m.steer(None, 4290);
            assert!(m.wheel(4290).is_none());
        }
    }

    #[test]
    fn a_held_ship_cannot_spin_and_a_rudder_reversal_takes_time() {
        let mut m = Motion::default();
        let mut order = HelmOrder { aim: 3.13, speed: 7.5, radius: 200. };
        m.steer(Some(order), 0);
        for (i, p) in [[0.; 3], [0., 0., 1.], [0.1, 0., 1.], [0., -0.1, 0.], [0., 100., 0.]].into_iter().enumerate() {
            assert!(m.turn(p, 0., i as u64 * 40).is_none());
        }
        let mut h = 0.;
        for i in 1..=100 {
            let now = 160 + i * 50;
            if i == 2 { order.aim = -3.13; }
            if i == 81 { order.aim = -1.; }
            m.steer(Some(order), now);
            let (next, _) = m.turn([0., 100. + i as f32 * 0.375, 0.], h, now).unwrap();
            assert!(next > h && next - h <= 0.375 / 200. + 1e-6);
            h = next;
        }
        assert!(m.yaw_rate > 0. && m.yaw_rate < 1.6_f32.to_radians());
        m.steer(Some(order), 6000);
        assert_eq!(m.yaw_rate, 0.);
        assert!(m.turn([0.; 3], h, 6000).is_none());
    }
}
