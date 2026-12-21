//! Isolated, copied-save comparison. Only the explicitly staged test boat
//! and deck are driven. Boarding is the sole player write in this trial.
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

type Entity = [u64; 2];
const ANCHOR: Addr = Addr(0x4a8_e620);
const COLLISION: Addr = Addr(0x3c1_34d0);
const DISABLED: Addr = Addr(0x3c0_9ca0);
const VELOCITY: Addr = Addr(0x3c1_4f10);
const SPEED_VECTOR: Addr = Addr(0x3c0_a880);
const STANDING_Z: f32 = 3.007;
static ACTIVE: AtomicBool = AtomicBool::new(false);
static TEST: Mutex<Option<Trial>> = Mutex::new(None);

pub(super) fn active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Mode {
    Low,
    High,
    Yacht,
    Level,
    Static,
}
struct Trial {
    boat: Entity,
    deck: Entity,
    me: Entity,
    mode: Mode,
    since: u64,
    boarded: Option<u64>,
    last: Option<u32>,
    next_ray: u64,
    running: bool,
}

fn mount(mode: Mode) -> [f32; 3] {
    match mode {
        Mode::High => [0., -super::super::cruise::PIVOT, 34.78],
        Mode::Yacht => [0.; 3],
        _ => [0., 0., 4.5],
    }
}
fn speed(ms: u64) -> f32 {
    ((ms.saturating_sub(5000) as f32) / 3000.).min(1.) * 5.
}
fn located(image: usize, e: Entity) -> bool {
    e != [0; 2] && unsafe { call(image + DOES_EXIST, &e)[0] & 255 != 0 }
}
fn pose(image: usize, e: Entity) -> ([f32; 3], f32) {
    // SAFETY: private to the script callback with live handles.
    unsafe {
        (
            unplace(&call(image + GET_COORDS, &[e[0], e[1], 1])),
            f32::from_bits(call(image + GET_HEADING, &e)[0] as u32),
        )
    }
}

// SAFETY: maker thread. A staged boat and its own staged object only.
pub(super) unsafe fn start(
    image: usize,
    now: u64,
    me: Entity,
    boat: Entity,
    rooms: &Rooms,
    kind: &str,
    x: f32,
) {
    if super::super::switch("LARP_TEST_DND").as_deref() != Some("1")
        || super::super::switch("LARP_CRUISE_TEST").is_some()
        || !crate::modaddr::resolving()
        || !located(image, boat)
        || !located(image, me)
        || [
            ATTACH,
            IS_ATTACHED,
            FREEZE,
            ANCHOR,
            COLLISION,
            DISABLED,
            GET_FRAME_COUNT,
            VELOCITY,
            FORWARD_SPEED,
            GET_COORDS,
            GET_HEADING,
            SET_COORDS_NO_OFFSET,
            SET_ROTATION,
            super::super::LOS_PROBE,
            super::super::SHAPE_RESULT,
        ]
        .into_iter()
        .any(|a| image + a == 0)
    {
        tracing::warn!("native trial: missing prerequisites");
        return;
    }
    let mode = match kind {
        "low" => Mode::Low,
        "high" => Mode::High,
        "yacht" => Mode::Yacht,
        "level" => Mode::Level,
        "static" => Mode::Static,
        _ => return,
    };
    let deck = if mode == Mode::Yacht {
        boat
    } else {
        let Some(prop) = rooms.props.iter().find(|p| {
            p.model == mm3("prop_am_barge_01a")
                && p.at[0] == x
                && p.at[1] == -2950.
                && p.at[2] == 10.
                && p.entity != [0; 2]
        }) else {
            tracing::warn!("native trial: missing floor at {x}");
            return;
        };
        prop.entity
    };
    if !located(image, deck) || (pose(image, boat).0[0] - x).abs() > 12. {
        return;
    }
    let mut guard = TEST.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_some() {
        tracing::warn!("native trial: previous trial still active");
        return;
    }
    unsafe {
        let [v, w] = boat;
        call(image + ANCHOR, &[v, w, 1]);
        call(image + FREEZE, &[v, w, 1]);
        let (origin, h) = pose(image, boat);
        let [a, b] = deck;
        let offset = mount(mode);
        if mode != Mode::Yacht {
            let point = place(super::super::cruise::deck::world(
                origin,
                h,
                [offset[1], offset[0]],
                origin[2] + offset[2],
            ));
            call(
                image + SET_COORDS_NO_OFFSET,
                &[a, b, point[0], point[1], 0, 0, 0, 0],
            );
            let rot = place([0., 0., h]);
            call(image + SET_ROTATION, &[a, b, rot[0], rot[1], 2, 1]);
            if matches!(mode, Mode::Low | Mode::High) {
                call(image + FREEZE, &[a, b, 0]);
                let o = place(offset);
                call(
                    image + ATTACH,
                    &[a, b, v, w, 0, o[0], o[1], 0, 0, 0, 0, 1, 0, 2],
                );
            } else {
                call(image + FREEZE, &[a, b, 1]);
            }
            call(image + COLLISION, &[a, b, 1, 1, 0]);
        }
        let disabled = call(image + DISABLED, &deck)[0] & 255;
        tracing::info!("native trial: start {mode:?} t {now} disabled {disabled} at {origin:.2?}");
        *guard = Some(Trial {
            boat,
            deck,
            me,
            mode,
            since: now,
            boarded: None,
            last: None,
            next_ray: now,
            running: false,
        });
        ACTIVE.store(true, Ordering::Relaxed);
    }
}

// SAFETY: maker thread. Only once and before propulsion.
pub(super) unsafe fn board(image: usize, me: Entity, now: u64) {
    let mut guard = TEST.lock().unwrap_or_else(|e| e.into_inner());
    let Some(t) = guard.as_mut() else { return };
    if t.me != me || t.boarded.is_some() || !located(image, t.deck) || !located(image, me) {
        return;
    }
    let (d, h) = pose(image, t.deck);
    let offset = if t.mode == Mode::Yacht {
        [-6.4, 0.6]
    } else {
        [0.; 2]
    };
    let mut pos = super::super::cruise::deck::world(d, h, offset, d[2] + 3.2);
    unsafe {
        let (status, hit, z, id) =
            super::super::cruise::deck::vertical_probe(image, me, pos, d[2] + 5., d[2] - 1.);
        if status == 2 && hit && id == t.deck && z.is_finite() {
            pos[2] = z + 1.1;
        }
        let dest = place(pos);
        call(image + REQUEST_COLLISION, &[dest[0], dest[1]]);
        call(
            image + SET_COORDS_NO_OFFSET,
            &[me[0], me[1], dest[0], dest[1], 0, 0, 0, 0],
        );
        call(image + SET_HEADING, &[me[0], me[1], f(h)]);
        crate::shophud::note_jump();
        t.boarded = Some(now);
        tracing::info!(
            "native trial: board {:?} t {now} at {pos:.3?} floor {status} {hit} {z:.3} matched {}",
            t.mode,
            id == t.deck
        );
    }
}

type Pose = ([f32; 3], f32);
// SAFETY: script thread with live handles. The ray ignores the player.
unsafe fn measure(
    image: usize,
    now: u64,
    me: Entity,
    deck: Entity,
    ([bx, by, bz], yaw): Pose,
    ([px, py, pz], dh): Pose,
    (actor, ah): Pose,
    next_ray: &mut u64,
    lift: Option<Entity>,
) {
    let [x, y, z] = actor;
    unsafe {
        let [sx, sy] = larp_hle::settings::shop::walk_stick();
        let [walk, run, sprint] = read_gait(image, me)
            .map(|v| v.map(i32::from))
            .unwrap_or([-1; 3]);
        let on = if image + IS_ATTACHED == 0 {
            -1
        } else {
            (call(image + IS_ATTACHED, &deck)[0] & 255) as i32
        };
        tracing::info!(
            "native deck: t {now} boat {bx:.5} {by:.5} {bz:.5} {yaw:.7} plate {px:.5} {py:.5} {pz:.5} {dh:.7} actor {x:.5} {y:.5} {z:.5} {ah:.7} stick {sx:.4} {sy:.4} gait {walk} {run} {sprint} attached {on}"
        );
        if now >= *next_ray
            && [
                DISABLED,
                super::super::LOS_PROBE,
                super::super::SHAPE_RESULT,
            ]
            .into_iter()
            .all(|a| image + a != 0)
        {
            let (status, hit, floor, ent) =
                super::super::cruise::deck::vertical_probe(image, me, actor, z + 0.25, z - 2.);
            // A working elevator carries the passenger on its actual car.
            // Count only the live car at the current threshold, never a
            // random nearby piece or the inactive floor underneath it.
            let on_car = hit && Some(ent) == lift && located(image, ent);
            let disabled = call(image + DISABLED, if on_car { &ent } else { &deck })[0] & 255;
            if on_car {
                tracing::info!("native elevator: t {now} confirmed car {ent:?}");
            }
            tracing::info!(
                "native support: t {now} status {status} hit {hit} drop {:.3} matched {} disabled {disabled}",
                z - floor,
                ent == deck || on_car
            );
            *next_ray = now + 200;
        }
    }
}

pub(super) unsafe fn sample(image: usize, now: u64) {
    let Ok(mut guard) = TEST.try_lock() else {
        return;
    };
    let Some(t) = guard.as_mut() else { return };
    // SAFETY: game callback. Read the actor only. Each physical update
    // drives the test boat, never the actor's pose, velocity or input.
    unsafe {
        let id = call(image + GET_FRAME_COUNT, &[])[0] as u32;
        if t.last == Some(id) {
            return;
        }
        t.last = Some(id);
        let elapsed = now.saturating_sub(t.boarded.unwrap_or(t.since));
        if !located(image, t.me)
            || !located(image, t.boat)
            || !located(image, t.deck)
            || elapsed >= 23_000
            || (t.boarded.is_none() && elapsed > 8_000)
        {
            tracing::info!("native trial: end {:?} t {now} elapsed {elapsed}", t.mode);
            if located(image, t.boat) {
                call(image + FORWARD_SPEED, &[t.boat[0], t.boat[1], f(0.), 0]);
                call(image + ANCHOR, &[t.boat[0], t.boat[1], 1]);
            }
            *guard = None;
            ACTIVE.store(false, Ordering::Relaxed);
            return;
        }
        let (boat, yaw) = pose(image, t.boat);
        let (deck, dh) = pose(image, t.deck);
        let (actor, ah) = pose(image, t.me);
        let [bx, by, _] = boat;
        let pz = deck[2];
        if let Some(first) = t.boarded {
            measure(
                image,
                now,
                t.me,
                t.deck,
                (boat, yaw),
                (deck, dh),
                (actor, ah),
                &mut t.next_ray,
                None,
            );
            if now >= first + 5000 {
                let [v, w] = t.boat;
                if !t.running {
                    call(image + FREEZE, &[v, w, 0]);
                    call(image + ANCHOR, &[v, w, 0]);
                    t.running = true;
                    tracing::info!("native trial: sail {:?} t {now}", t.mode);
                }
                let pace = speed(elapsed);
                call(image + FORWARD_SPEED, &[v, w, f(pace), 0]);
                if matches!(t.mode, Mode::Level | Mode::Static) {
                    let [a, b] = t.deck;
                    let point = place([bx, by, pz]);
                    call(
                        image + SET_COORDS_NO_OFFSET,
                        &[a, b, point[0], point[1], 0, 0, 0, 0],
                    );
                    if t.mode == Mode::Level {
                        let velocity = place([-yaw.sin() * pace, yaw.cos() * pace, 0.]);
                        call(image + VELOCITY, &[a, b, velocity[0], velocity[1]]);
                    }
                }
            }
        }
    }
}

#[test]
fn first_deck_trial_has_idle_departure_and_a_bounded_speed() {
    assert_eq!(speed(4999), 0.);
    assert_eq!(speed(6500), 2.5);
    assert_eq!(speed(23000), 5.);
    assert_eq!(mount(Mode::High), [0., -12., 34.78]);
}

// The real, furnished ship. Test only the main plate at the helm.
// Leave all spare landing plates stowed, no lift, jump or route skip.
pub(in crate::shoprooms) fn native_helm() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let switch = super::super::switch;
        switch("LARP_CRUISE_NATIVE_HELM").is_some_and(|v| matches!(v.as_str(), "level" | "passive"))
            && switch("LARP_TEST_DND").as_deref() == Some("1")
            && switch("LARP_CRUISE_TEST").as_deref() == Some("aboard@w34|sail1@w93")
            && switch("LARP_CRUISE_WALK").as_deref() == Some("1")
            && switch("LARP_STRETCH").is_none()
    })
}

#[derive(Default)]
pub(super) struct Helm {
    next_ray: u64,
    last: Option<u64>,
    began: bool,
    moving: bool,
}

fn surface_velocity(d: [f32; 3], target: [f32; 3], dt: u64) -> [f32; 3] {
    if !(1..=150).contains(&dt) {
        return [0.; 3];
    }
    let k = 1000. / dt as f32;
    let [x, y] = [(target[0] - d[0]) * k, (target[1] - d[1]) * k];
    if x.hypot(y) > 20. {
        return [0.; 3];
    }
    [x, y, 0.]
}

impl Helm {
    // Read the plate and player together, before updating the plate.
    // No player writes even on interrupted contact.
    pub(super) unsafe fn observe(
        &mut self,
        image: usize,
        now: u64,
        boat: Entity,
        deck: Entity,
        me: Entity,
        target: [f32; 3],
    ) -> [f32; 3] {
        if !located(image, me) || !located(image, deck) {
            return [0.; 3];
        }
        let d = pose(image, deck);
        let actor = pose(image, me);
        let dt = self
            .last
            .replace(now)
            .map_or(0, |last| now.saturating_sub(last));
        let velocity = surface_velocity(d.0, target, dt);
        if !self.began {
            if (actor.0[2] - d.0[2] - 3.).abs() > 1.
                || (actor.0[0] - d.0[0]).hypot(actor.0[1] - d.0[1]) > 12.
            {
                return velocity;
            }
            self.began = true;
            tracing::info!(
                "native trial: board Helm t {now} at {:.3?} plate {:.3?}",
                actor.0,
                d.0
            );
        }
        if !self.moving && velocity[0].hypot(velocity[1]) > 1. {
            self.moving = true;
            tracing::info!("native trial: sail Helm t {now}");
        }
        unsafe {
            measure(
                image,
                now,
                me,
                deck,
                pose(image, boat),
                d,
                actor,
                &mut self.next_ray,
                None,
            );
        }
        velocity
    }
    pub(super) unsafe fn publish(image: usize, deck: Entity, v: [f32; 3]) {
        static FEED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if *FEED.get_or_init(|| {
            super::super::switch("LARP_CRUISE_NATIVE_HELM").as_deref() == Some("level")
        }) && image + VELOCITY != 0
        {
            let q = place(v);
            unsafe {
                call(image + VELOCITY, &[deck[0], deck[1], q[0], q[1]]);
            }
        }
    }
}

#[test]
fn helm_surface_velocity_uses_actual_travel_and_discards_skips() {
    assert_eq!(
        surface_velocity([0.; 3], [0.12, -0.16, 9.], 20),
        [6., -8., 0.]
    );
    for dt in [0, 151] {
        assert_eq!(surface_velocity([0.; 3], [1.; 3], dt), [0.; 3]);
    }
    assert_eq!(surface_velocity([0.; 3], [50., 60., 3.], 15), [0.; 3]);
}

// Helm and reserve barge are the only two walking supports in a native
// route. Other barge models stay clear below the hull during this test.
use super::super::cruise::deck::routes;
pub(super) fn can_walk(image: usize) -> bool {
    crate::modaddr::resolving() && [COLLISION, SET_COORDS_NO_OFFSET, SET_ROTATION,
        super::super::cruise::IS_PED_ON_FOOT, super::super::cruise::deck::DEAD_OR_DYING]
        .iter().all(|&address| image + address != 0)
}

pub(super) unsafe fn on_foot(image: usize, me: Entity) -> bool {
    unsafe {
        call(image + super::super::cruise::IS_PED_ON_FOOT, &me)[0] & 255 != 0
            && call(image + super::super::cruise::deck::DEAD_OR_DYING, &[me[0],me[1],1])[0] & 255 == 0
    }
}

// A skipped physics step can leave a small vertical velocity on a flat
// moving barge. Preserve the exact horizontal velocity, gait and heading.
// Only damp a slow drift away from the settled standing height.
fn settle_velocity(height: f32, velocity: [f32; 3]) -> Option<[f32; 3]> {
    let error = height - STANDING_Z;
    let [x, y, vz] = velocity;
    if !(0.012..=0.165).contains(&error.abs()) || !vz.is_finite() || vz.abs() > 0.38
        || !x.is_finite() || !y.is_finite() || x.hypot(y) > 26.
        || error * vz < 0. && vz.abs() > 0.004 {
        return None;
    }
    // Inside three centimetres, brake without reversing direction.
    // A proportional push here created a small repeating bob at idle.
    if error.abs() < 0.03 {
        return (vz.abs() > 0.0005).then_some([x, y, 0.]);
    }
    Some([x, y, (-1.5 * error).clamp(-0.10, 0.10)])
}

#[test]
fn settling_preserves_world_motion_and_excludes_falls_jumps_and_recovery() {
    let before = [-1.4, 12., -0.17];
    let after = settle_velocity(2.98, before).unwrap();
    assert_eq!(&after[..2], &before[..2]);
    assert_eq!(after[2], 0.);
    assert!(settle_velocity(2.98, after).is_none());
    assert_eq!(settle_velocity(3.021, [0., 0., 0.012]), Some([0.; 3]));
    assert!(settle_velocity(2.94, before).unwrap()[2] > 0.);
    assert!(settle_velocity(3.05, [0., 0., 0.01]).unwrap()[2] < 0.);
    for (z, v) in [(3.007, 0.), (2.98, 0.05), (3.1, -0.05), (2.99, -2.),
        (3.10, 1.), (4., 0.), (3.05, f32::NAN), (f32::NAN, 0.)] {
        assert!(settle_velocity(z, [0., 0., v]).is_none());
    }
}

impl routes::Surface {
    // SAFETY: live local actor and selected moving plate on the script thread.
    unsafe fn settle(&mut self, image: usize, me: Entity, p: [f32; 3], now: u64) {
        let height = p[2] - self.z;
        if self.id == [0; 2] || self.lift_moving || now < self.settle_after
            || !(0.012..=0.165).contains(&(height - STANDING_Z).abs())
            || [SPEED_VECTOR, SPEED, VELOCITY, DISABLED, super::super::LOS_PROBE,
                super::super::SHAPE_RESULT].iter().any(|&key| image + key == 0) {
            return;
        }
        self.settle_after = now + 110;
        unsafe {
            if !check_footing(image, me, false) || !on_foot(image, me) { return; }
            // World axes. Refuse a stale or implausible vector before
            // echoing its horizontal components back to the game.
            let v = unplace(&call(image + SPEED_VECTOR, &[me[0], me[1], 0]));
            let speed = f32::from_bits(call(image + SPEED, &me)[0] as u32);
            if !speed.is_finite() || (v[0].hypot(v[1]).hypot(v[2]) - speed).abs() > 0.04 {
                return;
            }
            let Some(next) = settle_velocity(height, v) else { return };
            let (status, hit, z, ent) = super::super::cruise::deck::vertical_probe(
                image, me, p, p[2] + 0.25, p[2] - 2.);
            // At a stopped landing the cabin overlaps the mobile plate.
            // Accept only the verified floor of the current cabin or plate.
            let cabin = self.lift == Some(ent) && located(image, ent);
            if status != 2 || !hit || (ent != self.id && !cabin) || !(0.82..=1.20).contains(&(p[2] - z))
                || (z - self.z - super::super::cruise::PLATE_TOP).abs() > 0.03 || call(image + DISABLED, &ent)[0] & 255 != 0 {
                return;
            }
            let q = place(next);
            call(image + VELOCITY, &[me[0], me[1], q[0], q[1]]);
            if routes::trial() || routes::player_test() {
                tracing::info!("native settle: t {now} height {height:.5} velocity {v:.5?} to {:.4}", next[2]);
            }
        }
    }

    pub(super) unsafe fn observe_route(
        &mut self,
        image: usize,
        now: u64,
        boat: Entity,
        me: Entity,
        previous: [f32; 3],
    ) -> ([f32; 2], f32) {
        let actor = pose(image, me);
        let [x, y, h] = previous;
        let [f, r, _] = super::super::cruise::deck::local(actor.0, [x, y, 0.], h);
        if (self.name.is_some() || routes::player_test()) && located(image, self.id) {
            let (d, yaw) = pose(image, self.id);
            let [a, b] = self.anchor;
            // Express the actual plate in the same hull frame even when
            // handing over between two physical collision handles.
            let origin = super::super::cruise::deck::world(d, yaw, [-a, -b], d[2]);
            unsafe {
                measure(
                    image,
                    now,
                    me,
                    self.id,
                    pose(image, boat),
                    (origin, yaw),
                    actor,
                    &mut self.next_ray,
                    self.lift,
                );
            }
            if now >= self.next_pos {
                let camera =
                    unsafe { super::super::cruise::deck::look(image) }.map_or(f32::NAN, |v| v.1);
                tracing::info!(
                    "native position: t {now} at {f:.5} {r:.5} hull {h:.7} camera {camera:.7}"
                );
                self.next_pos = now + 50;
            }
        }
        if self.id != [0; 2] && !self.retiring {
            unsafe { self.settle(image, me, actor.0, now) };
        }
        ([f, r], actor.0[2])
    }
    pub(super) unsafe fn release_route(
        &mut self,
        image: usize,
        helm: Entity,
        spare: Option<Entity>,
    ) {
        if self.id == [0; 2] || image + COLLISION == 0 {
            return;
        }
        for handle in [helm, self.mobile, spare.unwrap_or_default()] {
            if located(image, handle) {
                unsafe {
                    call(image + COLLISION, &[handle[0], handle[1], 1, 1, 0]);
                }
            }
        }
        *self = Self::default();
    }

    pub(super) unsafe fn place_route(
        &mut self,
        image: usize,
        main: Entity,
        spare: Entity,
        before: Entity,
        origin: [f32; 3],
        h: f32,
        me: Entity,
        now: u64,
    ) {
        let id = self.id;
        if ![self.mobile, spare, self.pad].contains(&id)
            || !located(image, id)
            || image + COLLISION == 0
        {
            return;
        }
        let [a, b] = id;
        let pt = super::super::cruise::deck::world(origin, h, self.anchor, self.z);
        let q = place(pt);
        let rot = place([0., 0., h]);
        unsafe {
            call(
                image + SET_COORDS_NO_OFFSET,
                &[a, b, q[0], q[1], 0, 0, 0, 0],
            );
            call(image + SET_ROTATION, &[a, b, rot[0], rot[1], 2, 1]);
            if let Some(at) = self.reserve_at {
                let other = if id == self.mobile {
                    spare
                } else {
                    self.mobile
                };
                if located(image, other) {
                    let p = place(super::super::cruise::deck::world(origin, h, at, self.z));
                    call(
                        image + SET_COORDS_NO_OFFSET,
                        &[other[0], other[1], p[0], p[1], 0, 0, 0, 0],
                    );
                    call(
                        image + SET_ROTATION,
                        &[other[0], other[1], rot[0], rot[1], 2, 1],
                    );
                }
            }
            if id != before || self.board.is_some() {
                call(image + COLLISION, &[a, b, 1, 1, 0]);
                // The pad is isolated. Keep the fixed helm at the correct
                // pose for the crew throughout, solid for the return trip.
                for other in [self.mobile, spare, main] {
                    if id != other && located(image, other) {
                        let enabled = id == self.pad && other == main;
                        call(
                            image + COLLISION,
                            &[other[0], other[1], u64::from(enabled), 1, 0],
                        );
                    }
                }
            }
            if let Some(at) = self.board.take() {
                // Match the settled standing height measured on this barge
                // in both stationary helm trials. Even 3 cm of initial air
                // can leave a vertical velocity after a missed floor update.
                // This placement happens once, only at a QA station transfer.
                let p = super::super::cruise::deck::world(origin, h, at, self.z + STANDING_Z);
                let q = place(p);
                call(image + REQUEST_COLLISION, &[q[0], q[1]]);
                call(
                    image + SET_COORDS_NO_OFFSET,
                    &[me[0], me[1], q[0], q[1], 0, 0, 0, 0],
                );
                crate::shophud::note_jump();
                let name = self.name.as_deref().unwrap_or("unknown");
                tracing::info!(
                    "native route: begin {name} t {now} at {at:.3?} support {id:?} z {:.3}",
                    self.z
                );
            }
        }
    }
}
