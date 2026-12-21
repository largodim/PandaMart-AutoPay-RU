//! Each operation sends its own bag. Travel to the island is simulated.
//! The last stretch is a real ped walking from the south landing through the
//! open hall. Pending money remains in the save until the bag is inside.

use super::{
    DOES_ENTITY_EXIST, GET_ENTITY_COORDS, GET_ENTITY_MODEL, Prop, PropState, Rooms, SET_ENTITY_AS_MISSION_ENTITY,
    FREEZE_ENTITY_POSITION, SET_ENTITY_COORDS_NO_OFFSET, SET_ENTITY_ROTATION, TASK_TURN_TO_FACE_COORD, call, dist, guards, islandpiles, islandvault, lottest,
    mm3, place, set_site, set_site_extras, staff, unplace,
};
use crate::{modaddr::Addr, modsave, shop::joaat, shopempire, shopisland};
use std::sync::{
    LazyLock, Mutex,
    atomic::{AtomicU64, Ordering},
};

type Point = [f32; 3];
type Handle = [u64; 2];
const COUNT: usize = shopempire::OPS.len();
pub(super) const SAFE_SITE: u32 = 0x504d_4953;
pub(crate) const SAFE: Point = [-7632.70, -5595.65, 3.45];
const PORTERS: [&str; 3] = [
    "cmp_hotel_m_00",
    "s_m_x_aa_barstaffformal_00",
    "s_f_x_aa_barstaffformal_00",
];
// The gym duffel keeps its straps upright while carried. The two inventory
// bags collapse even with their object origins frozen above the ground.
const BAG: &str = "prop_am_bag_player_duffle_gym_02a";
// Stay just left of centre through both openings. The bag hangs on the right.
const BEACH: Point = [SAFE[0] - 0.10, -5617.1, 2.08];
// Centre of the southernmost raised floor panel. Let the native walker
// start on the actual deck, without locking its gait to the sand beneath it.
const LANDING: Point = [SAFE[0] - 0.28, -5609.602, SAFE[2]];
const STOP: Point = [LANDING[0], SAFE[1] - 0.52, SAFE[2]];
const ROOT: f32 = 1.02;
const STRAP: f32 = 0.585;
const TILT: f32 = -0.20;
const GO_STRAIGHT: Addr = Addr(0x44c_5be0);
const BLOCK_EVENTS: Addr = Addr(0x4bd_5cb0);
const KEEP_TASK: Addr = Addr(0x4bd_95e0);
const INVINCIBLE: Addr = Addr(0x3c1_4370);
const DELETE_PED: Addr = Addr(0x4bc_9280);
const IS_PLAYER: Addr = Addr(0x4bc_fb50);
const DEAD: Addr = Addr(0x4bd_0030);
const SET_COLLISION: Addr = Addr(0x3c1_34d0);
const BONE_INDEX: Addr = Addr(0x3c0_9b00);
const BONE_POSITION: Addr = Addr(0x3c0_ccf0);

static READY: AtomicU64 = AtomicU64::new(u64::MAX);
static NEXT_FRAME: AtomicU64 = AtomicU64::new(u64::MAX);
static SERVICE: LazyLock<Mutex<Service>> = LazyLock::new(Mutex::default);

pub(crate) fn safe_ready() -> bool {
    modsave::ready() && READY.load(Ordering::Acquire) == modsave::generation()
}

pub(super) fn is_courier(ped: Handle) -> bool {
    ped != [0; 2] && staff::protected_by(&SERVICE, |s| s.trip.as_ref().is_some_and(|t| t.ped == ped))
}

// The cash display reserves two entries for us. Do not reserve them a
// second time while the existing porter and bag already occupy the slots.
pub(super) fn occupied_slots() -> usize {
    let Ok(service) = SERVICE.try_lock() else { return 0 };
    service.trip.as_ref().map_or(0, |t| {
        let ped = t.ped != [0; 2] || t.request.is_some();
        let bag = t.bag != [0; 2] && !t.cancelled && !matches!(t.leg, Leg::Leaving(_));
        usize::from(ped) + usize::from(bag)
    })
}

unsafe fn live(image: usize, h: Handle, model: u64) -> bool {
    unsafe {
        h != [0; 2]
            && call(image + DOES_ENTITY_EXIST, &h)[0] & 255 != 0
            && call(image + GET_ENTITY_MODEL, &h)[0] == model
    }
}

unsafe fn porter(image: usize, h: Handle, model: u64) -> bool {
    unsafe { live(image, h, model) && call(image + IS_PLAYER, &h)[0] & 255 == 0 }
}

unsafe fn coords(image: usize, h: Handle) -> Point {
    unsafe { unplace(&call(image + GET_ENTITY_COORDS, &[h[0], h[1], 1])) }
}

// The duffel's origin is 13.9 cm above its base (IslandBuy 104527).
fn drop_point() -> Point {
    let [x, y, z] = islandpiles::drop_point();
    [x, y, z + 0.139]
}

fn progress(elapsed: u64) -> f32 {
    let u = (elapsed.saturating_sub(450) as f32 / 1_400.).min(1.);
    u * u * (3. - 2. * u)
}

// The strap pivots at the palm. Swing the bag body out past the
// knee instead of offsetting the entire handle away from the fingers.
fn carried(hand: Point, pitch: f32) -> Point {
    let [x, y, z] = hand;
    [x - 0.045 - STRAP * pitch.sin(), y, (z + 0.015 - STRAP * pitch.cos()).max(SAFE[2] + 0.14)]
}

fn handoff(grip: Point, end: Point, elapsed: u64) -> Point {
    let t = progress(elapsed);
    let mut p: Point = std::array::from_fn(|i| grip[i] + (end[i] - grip[i]) * t);
    // Clear the near edge of the pile, then lower onto its surface.
    p[2] += (2. * (end[2] - grip[2]).max(0.) + 0.60) * t * (1. - t);
    p
}

#[derive(Default)]
struct Vault {
    expected: usize,
    start_after: u64,
}

impl Vault {
    fn sync(&mut self, wanted: bool, now: u64) -> bool {
        // Give the shared maker a separate batch after the villa floor.
        // Re-entry starts the delay again, never a second copy of the vault.
        if !wanted {
            self.start_after = 0;
        } else if self.expected == 0 {
            if self.start_after == 0 {
                self.start_after = now + 1_500;
            }
            if now < self.start_after {
                return false;
            }
        }
        if wanted != (self.expected != 0) {
            let pieces = if wanted { islandvault::layout() } else { Vec::new() };
            self.expected = pieces.len();
            set_site_extras(SAFE_SITE, pieces);
            set_site(SAFE_SITE, SAFE, if wanted { 175. } else { 0. });
            tracing::info!("island vault: {} pieces requested", self.expected);
        }
        // The site manager re-asks for unloaded pieces and checks live
        // handles. Keep money pending until the vault itself is back.
        self.expected > 0 && super::site_made(SAFE_SITE) == self.expected
    }
}

#[derive(Default)]
struct Schedule {
    generation: u64,
    due: [u64; COUNT],
}

impl Schedule {
    fn next(&mut self, generation: u64, pending: [i64; COUNT], now: u64) -> Option<usize> {
        if self.generation != generation {
            self.generation = generation;
            self.due.fill(0);
        }
        for (i, amount) in pending.into_iter().enumerate() {
            if amount <= 0 {
                self.due[i] = 0;
            } else if self.due[i] == 0
                && let Some((name, [x, y, _, _])) = shopempire::island_origin(i)
            {
                // All operations leave together. Allow two seconds per km
                // while off screen. Reloading restarts only the unpaid trips.
                let metres = (x - BEACH[0]).hypot(y - BEACH[1]);
                self.due[i] = now + (metres * 2.).round() as u64;
                tracing::info!("island courier: {name} sent {amount}, {metres:.0} m to the island");
            }
        }
        (0..COUNT)
            .filter(|&i| self.due[i] > 0 && self.due[i] <= now)
            .min_by_key(|&i| self.due[i])
    }
}

// The straight walking task takes a packed 80-byte parameter block.
fn walk_cells([a, b]: Handle, to: Point) -> [u64; 12] {
    let [xy, z] = place(to);
    let pace = u64::from(1.0f32.to_bits()) | (30_000u64 << 32);
    [a, b, xy, z, pace, 1, u64::from(40_000.0f32.to_bits()), 0, 0, 0, 0, 0]
}

// Only support the narrow route across the raised panels. The native
// direct walk otherwise tracks the sand up to 1.6 m below them.
fn over_floor([x, y, z]: Point) -> bool {
    (x - LANDING[0]).abs() <= 1.45
        && (LANDING[1] - 0.75..=SAFE[1] + 0.35).contains(&y)
        && (1.6..=5.0).contains(&z)
}

// The porter is frozen on the raised floor. A walk task alone can animate
// the legs while the body still faces the cash. Turn in place toward the
// south landing (pi radians), then verify the actual facing on each step.
#[derive(Clone, Copy, PartialEq)]
struct Departure {
    since: u64,
    from: f32,
    walking: bool,
}

impl Departure {
    const TURN_MS: u64 = 550;

    fn heading(self, now: u64) -> f32 {
        let t = (now.saturating_sub(self.since) as f32 / Self::TURN_MS as f32).min(1.);
        let from = self.from.rem_euclid(std::f32::consts::TAU);
        from + (std::f32::consts::PI - from) * t * t * (3. - 2. * t)
    }

    fn aligned(self, now: u64, facing: f32) -> bool {
        now.saturating_sub(self.since) >= Self::TURN_MS && facing.cos() < -0.98
    }
}

// Both ends are on the same level. The collision mesh under this strip
// follows the sand, so let the walking task animate the limbs while the
// raised aisle carries the root. Never catch up a pause in a single frame.
struct Aisle {
    y: f32,
    last_ms: u64,
}

impl Aisle {
    fn advance(&mut self, leg: Leg, now: u64, facing: f32) -> Point {
        let dt = now.saturating_sub(self.last_ms).min(65) as f32 * 0.001;
        self.last_ms = now;
        let step = 1.34 * dt;
        match leg {
            Leg::Walking => self.y = (self.y + step).min(STOP[1] - 0.55),
            Leg::Leaving(exit) if exit.walking && exit.aligned(now, facing) => {
                self.y = (self.y - step).max(LANDING[1]);
            }
            _ => {}
        }
        [LANDING[0], self.y, SAFE[2] + ROOT]
    }
}

// Bone transforms can trail a reposition by a frame. Choose the hand
// relative to the closer of the two hips, never add a second correction.
fn grip(mut hand: Point, before: Point, after: Point) -> Option<Point> {
    let old = (hand[2] - before[2] + 0.1).abs();
    let new = (hand[2] - after[2] + 0.1).abs();
    if old + 0.02 < new {
        hand[2] += after[2] - before[2];
    }
    (dist(hand, after) < 1.1).then_some(hand)
}

pub(super) fn active() -> bool {
    NEXT_FRAME.load(Ordering::Relaxed) != u64::MAX
}

// Measure raw and applied heights independently, including skipped calls.
#[derive(Default)]
struct Travel {
    samples: u32,
    low: f32,
    high: f32,
    last: f32,
    jump: f32,
}

impl Travel {
    fn sample(&mut self, z: f32) {
        if self.samples == 0 {
            self.low = z;
            self.high = z;
        } else {
            self.jump = self.jump.max((self.last - z).abs());
            self.low = self.low.min(z);
            self.high = self.high.max(z);
        }
        self.last = z;
        self.samples += 1;
    }
}

fn near_stop([x, y, z]: Point) -> bool {
    (z - STOP[2] - 1.).abs() < 0.5
        && (x - STOP[0]).hypot(y - STOP[1]) < 0.68
        && (x - SAFE[0]).hypot(y - SAFE[1]) < 1.30
}

fn in_hall([x, y, z]: Point) -> bool {
    (x - SAFE[0]).abs() < 2.4 && (SAFE[1] - 12.0..=SAFE[1] + 0.55).contains(&y) && (z - SAFE[2] - 1.).abs() < 1.25
}

#[derive(Clone, Copy, PartialEq)]
enum Leg {
    Loading,
    Walking,
    Depositing(u64, Point),
    Leaving(Departure),
}

struct Request {
    task: usize,
    holder: [u64; 4],
    since: u64,
}

struct Trip {
    generation: u64,
    op: usize,
    amount: i64,
    model: u64,
    request: Option<Request>,
    ped: Handle,
    hand: u64,
    bag: Handle,
    leg: Leg,
    deadline: u64,
    cancelled: bool,
    aisle: Aisle,
    foot: Option<u64>,
    stride: Travel,
    travel: Travel,
    applied: Travel,
    last_frame: Option<u32>,
    gaps: u32,
}

fn bag_prop(rooms: &mut Rooms) -> Option<&mut Prop> {
    rooms.props.iter_mut().find(|p| {
        p.room.is_none() && p.extra.is_none() && p.until == u64::MAX && p.at == BEACH && p.model == mm3(BAG)
    })
}

fn retire_bag(rooms: &mut Rooms, now: u64) {
    if let Some(p) = bag_prop(rooms) {
        // The room maker also owns late requests and deletes their results.
        p.until = now;
    }
}

impl Trip {
    unsafe fn start(
        image: usize,
        rooms: &mut Rooms,
        view: shopempire::IslandView,
        op: usize,
        variation: usize,
        now: u64,
    ) -> Option<Self> {
        if [DELETE_PED, IS_PLAYER, GO_STRAIGHT, SET_COLLISION, SET_ENTITY_ROTATION, FREEZE_ENTITY_POSITION, BONE_INDEX, BONE_POSITION]
            .iter()
            .any(|&a| image + a == 0)
            || !super::spawn_allowed(image)
            || super::lootable(mm3(BAG))
        {
            return None;
        }
        let model = (0..PORTERS.len())
            .map(|i| mm3(PORTERS[(op + variation + i) % PORTERS.len()]))
            .find(|&m| unsafe { call(image + guards::IS_MODEL_A_PED, &[m])[0] & 255 != 0 })?;
        rooms
            .props
            .push(Prop::new(mm3(BAG), BEACH, 90., true, None, u64::MAX, now));
        Some(Self {
            generation: view.generation,
            op,
            amount: view.pending[op],
            model,
            request: None,
            ped: [0; 2],
            hand: 0,
            bag: [0; 2],
            leg: Leg::Loading,
            deadline: now + 15_000,
            cancelled: false,
            aisle: Aisle { y: LANDING[1], last_ms: now },
            foot: None,
            stride: Travel::default(),
            travel: Travel::default(),
            applied: Travel::default(),
            last_frame: None,
            gaps: 0,
        })
    }

    unsafe fn poll(&mut self, image: usize, now: u64) {
        let Some(r) = &mut self.request else { return };
        if let Some((ped, status)) = unsafe { lottest::poll(image, r.task, &mut r.holder, r.since, now) } {
            self.request = None;
            self.cancelled |= status != 5 || ped == [0; 2];
            if matches!(status, 5..=7) {
                self.ped = ped;
            }
        }
    }

    unsafe fn remove(&mut self, image: usize, rooms: &mut Rooms, now: u64) {
        NEXT_FRAME.store(u64::MAX, Ordering::Release);
        retire_bag(rooms, now);
        let [a, b] = self.ped;
        unsafe {
            if porter(image, self.ped, self.model) {
                call(image + SET_ENTITY_AS_MISSION_ENTITY, &[a, b, 1, 1]);
                if self.leg != Leg::Loading {
                    call(image + FREEZE_ENTITY_POSITION, &[a, b, 0]);
                }
                call(image + DELETE_PED, &[self.ped.as_mut_ptr() as u64]);
            }
        }
    }

    unsafe fn begin_walk(&mut self, image: usize, now: u64) {
        let [a, b] = self.ped;
        unsafe {
            call(image + SET_ENTITY_AS_MISSION_ENTITY, &[a, b, 1, 1]);
            call(image + BLOCK_EVENTS, &[a, b, 1]);
            call(image + KEEP_TASK, &[a, b, 1]);
            call(image + INVINCIBLE, &[a, b, 1]);
            self.hand = [joaat(b"ph_r_hand"), joaat(b"skel_r_hand")]
                .into_iter()
                .map(|key| call(image + BONE_INDEX, &[a, b, u64::from(key)])[0] as i32)
                .find(|&id| id > 0)
                .unwrap_or(0) as u64;
            if self.hand == 0 {
                self.cancelled = true;
                return;
            }
            // Start above the solid panel before the walk task begins.
            let [x, y, z] = LANDING;
            let [xy, height] = place([x, y, z + ROOT]);
            call(image + FREEZE_ENTITY_POSITION, &[a, b, 1]);
            call(image + SET_ENTITY_COORDS_NO_OFFSET, &[a, b, xy, height, 1, 1, 1, 0]);
            self.aisle.last_ms = now;
            let idx = call(image + BONE_INDEX, &[a, b, u64::from(joaat(b"skel_r_foot"))])[0] as i32;
            self.foot = (idx > 0).then_some(idx as u64);
            call(image + GO_STRAIGHT, &walk_cells(self.ped, STOP));
        }
        self.deadline = now + 32_000;
        self.leg = Leg::Walking;
        NEXT_FRAME.store(0, Ordering::Release);
        tracing::info!(
            "island courier: {} walking to safe with {}, hand {}",
            shopempire::OPS[self.op].name,
            self.amount,
            self.hand
        );
    }

    unsafe fn carry(&mut self, image: usize, now: u64) {
        if self.leg == Leg::Loading {
            return;
        }
        let [a, b] = self.ped;
        unsafe {
            let counter = image + super::stretch::GET_FRAME_COUNT;
            if counter != 0 {
                let id = call(counter, &[])[0] as u32;
                if let Some(old) = self.last_frame.replace(id) {
                    if id == old { return; }
                    self.gaps += u32::from(id.wrapping_sub(old) > 1);
                }
            }
            // Duplicate callbacks must not postpone the next frame.
            NEXT_FRAME.store(now + 4, Ordering::Release);
            if !porter(image, self.ped, self.model) {
                return;
            }
            let before = coords(image, self.ped);
            if !over_floor(before) {
                self.cancelled = true;
                return;
            }
            let leaving = matches!(self.leg, Leg::Leaving(_));
            let facing = if leaving { guards::heading_rad(image, self.ped) } else { 0. };
            let [xy, z] = place(self.aisle.advance(self.leg, now, facing));
            call(image + SET_ENTITY_COORDS_NO_OFFSET, &[a, b, xy, z, 1, 1, 1, 0]);
            if let Leg::Leaving(exit) = self.leg {
                let args = [a, b, u64::from(exit.heading(now).to_bits())];
                call(image + super::SET_ENTITY_HEADING, &args);
                call(image + super::SET_PED_DESIRED_HEADING, &args);
            }
            let root = coords(image, self.ped);
            if self.leg == Leg::Walking || leaving {
                self.travel.sample(before[2]);
                self.applied.sample(root[2]);
                if let Some(foot) = self.foot {
                    let p = unplace(&call(image + BONE_POSITION, &[a, b, foot]));
                    if dist(p, root) < 1.5 {
                        self.stride.sample(p[1] - root[1]);
                    }
                }
            }
            if leaving || !(dist(root, SAFE) < 24.) || !live(image, self.bag, mm3(BAG)) {
                return;
            }
            let hand = unplace(&call(image + BONE_POSITION, &[a, b, self.hand]));
            let Some(hand) = grip(hand, before, root) else { return };
            let (pitch, point) = match self.leg {
                Leg::Depositing(start, target) => {
                    let elapsed = now.saturating_sub(start);
                    let pitch = TILT * (1. - progress(elapsed));
                    (pitch, handoff(carried(hand, pitch), target, elapsed))
                }
                _ => (TILT, carried(hand, TILT)),
            };
            let q = place(point);
            let r = place([pitch, 0., std::f32::consts::FRAC_PI_2]);
            call(image + SET_ENTITY_ROTATION, &[self.bag[0], self.bag[1], r[0], r[1], 2, 1]);
            call(
                image + SET_ENTITY_COORDS_NO_OFFSET,
                &[self.bag[0], self.bag[1], q[0], q[1], 0, 0, 0, 0],
            );
        }
    }

    // Returning false ends the visible trip. Only the deposit clears the order.
    unsafe fn advance(&mut self, image: usize, rooms: &mut Rooms, player: Point, now: u64) -> bool {
        if now >= self.deadline && self.leg == Leg::Walking && unsafe { porter(image, self.ped, self.model) } {
            let at = unsafe { coords(image, self.ped) };
            tracing::info!("island courier: walk stopped at {at:.2?}, retrying");
        }
        if now >= self.deadline && matches!(self.leg, Leg::Leaving(_)) {
            tracing::warn!("island courier: return timed out at aisle y {:.2} after deposit", self.aisle.y);
        }
        if self.cancelled || now >= self.deadline {
            return false;
        }
        let [a, b] = self.ped;
        unsafe {
            if self.ped != [0; 2]
                && (!porter(image, self.ped, self.model) || call(image + DEAD, &[a, b, 1])[0] & 255 != 0)
            {
                return false;
            }
            if let Leg::Leaving(exit) = &mut self.leg {
                if !exit.walking {
                    let facing = guards::heading_rad(image, self.ped);
                    if exit.aligned(now, facing) {
                        call(image + GO_STRAIGHT, &walk_cells(self.ped, LANDING));
                        exit.walking = true;
                        tracing::info!("island courier: turned to landing at {:.2} rad in {} ms", facing, now - exit.since);
                    }
                }
                let walking = dist(coords(image, self.ped), LANDING) > 1.4;
                if !walking {
                    let t = &self.travel;
                    let foot = &self.stride;
                    tracing::info!("island courier: {} return samples, root {:.3} to {:.3}, foot {:.3} to {:.3}", t.samples, t.low, t.high, foot.low, foot.high);
                }
                return walking;
            }
            let Some(p) = bag_prop(rooms) else { return false };
            if p.state != PropState::Made {
                return matches!(p.state, PropState::Asked | PropState::Making | PropState::Late);
            }
            if !live(image, p.entity, p.model) {
                // Never hand a recycled handle back to the maker for deletion.
                p.state = PropState::Deleted;
                return false;
            }
            if self.bag == [0; 2] {
                self.bag = p.entity;
                call(image + SET_COLLISION, &[self.bag[0], self.bag[1], 0, 1, 0]);
            }
            if self.bag != p.entity {
                return false;
            }
            if self.ped == [0; 2] {
                if self.request.is_some() || dist(player, LANDING) < 2.5 {
                    return true;
                }
                let Some(maker) = rooms.maker else { return false };
                let [x, y, z] = LANDING;
                let Some((task, holder)) = staff::ask(image, maker, self.model, [x, y, z, 0.]) else {
                    return false;
                };
                self.request = Some(Request {
                    task,
                    holder,
                    since: now,
                });
                return true;
            }
            let at = coords(image, self.ped);
            match self.leg {
                Leg::Loading => self.begin_walk(image, now),
                Leg::Walking if near_stop(at) && in_hall(player) => {
                    let applied = &self.applied;
                    tracing::info!("island courier: applied {:.3} to {:.3}, max vertical step {:.3}, gaps {}", applied.low, applied.high, applied.jump, self.gaps);
                    let foot = &self.stride;
                    tracing::info!("island courier: {} foot samples, fore/aft {:.3} to {:.3}", foot.samples, foot.low, foot.high);
                    let t = &self.travel;
                    tracing::info!("island courier: {} walk samples, root {:.3} to {:.3}, max vertical step {:.3}", t.samples, t.low, t.high, t.jump);
                    let target = drop_point();
                    let q = place(target);
                    call(image + TASK_TURN_TO_FACE_COORD, &[a, b, q[0], q[1], 1_400]);
                    self.leg = Leg::Depositing(now, target);
                    self.deadline = now + 8_000;
                    tracing::info!(
                        "island courier: {} reached safe at {at:.2?}",
                        shopempire::OPS[self.op].name
                    );
                }
                Leg::Depositing(start, _) => {
                    // Collecting the previous delivery can lower the pile
                    // under the bag. Recheck the visible stack on maker ticks.
                    let target = drop_point();
                    self.leg = Leg::Depositing(start, target);
                    if now < start + 3_850 {
                        return true;
                    }
                    let bag = coords(image, self.bag);
                    if !in_hall(player) || !near_stop(at) || !(dist(bag, target) < 0.05) {
                        return true;
                    }
                    if !shopempire::island_deposit(self.op, self.amount, self.generation) {
                        return false;
                    }
                    tracing::info!(
                        "island courier: {} deposited {} at {bag:.2?}",
                        shopempire::OPS[self.op].name,
                        self.amount
                    );
                    self.leg = Leg::Leaving(Departure {
                        since: now, from: guards::heading_rad(image, self.ped), walking: false,
                    });
                    self.travel = Travel::default();
                    self.stride = Travel::default();
                    self.deadline = now + 14_000;
                    retire_bag(rooms, now);
                    let [xy, z] = place(LANDING);
                    call(image + TASK_TURN_TO_FACE_COORD, &[a, b, xy, z, Departure::TURN_MS]);
                }
                _ => {}
            }
        }
        true
    }
}

#[derive(Default)]
struct Service {
    vault: Vault,
    schedule: Schedule,
    trip: Option<Trip>,
    retry: u64,
    check: u64,
    variation: usize,
}

/// # Safety
/// Live room callback. The maker always stops tracking before expiring a bag.
pub(super) unsafe fn frame(image: usize, now: u64) {
    if now < NEXT_FRAME.load(Ordering::Acquire) {
        return;
    }
    let Ok(mut service) = SERVICE.try_lock() else { return };
    if let Some(t) = &mut service.trip
        && safe_ready()
        && t.generation == modsave::generation()
    {
        unsafe { t.carry(image, now) };
    }
}

/// # Safety
/// On the room maker's own script callback. The schedule runs offshore
/// too, but creation, walking and payment require a loaded mansion.
pub(super) unsafe fn tick(image: usize, me: Handle, pos: Point, rooms: &mut Rooms, now: u64) {
    let mut s = SERVICE.lock().unwrap_or_else(|e| e.into_inner());
    if now < s.check {
        return;
    }
    s.check = now + if s.trip.is_some() { 80 } else { 400 };
    let owned = shopisland::complete();
    let generation = modsave::generation();
    let view = if owned { shopempire::island_view() } else { None };
    let next = view.and_then(|v| s.schedule.next(v.generation, v.pending, now));
    // The first 71 pieces include the continuous entrance, aisle and steps.
    let near = owned && dist(pos, SAFE) < 140. && super::site_made(shopisland::MANSION) >= 71;
    let present = s.vault.sync(near, now);
    let ready = present && modsave::generation() == generation;
    let old = READY.swap(if ready { generation } else { u64::MAX }, Ordering::AcqRel);
    if ready && old != generation {
        tracing::info!("island safe: ready at {SAFE:.2?}");
    }

    if let Some(mut trip) = s.trip.take() {
        // A short contention on the empire lock isn't an order cancellation.
        // Poll the request even after leaving to retire any late ped.
        unsafe { trip.poll(image, now) };
        let leaving = matches!(trip.leg, Leg::Leaving(_));
        trip.cancelled |= !ready
            || generation != trip.generation
            || (trip.ped != [0; 2] && trip.ped == me)
            || (!leaving && view.is_some_and(|v| v.pending[trip.op] != trip.amount));
        let keep = unsafe { trip.advance(image, rooms, pos, now) };
        if !leaving && matches!(trip.leg, Leg::Leaving(_)) {
            s.schedule.due[trip.op] = 0;
        }
        if !keep {
            trip.cancelled = true;
            unsafe { trip.remove(image, rooms, now) };
            if trip.request.is_none() {
                if !leaving {
                    tracing::info!(
                        "island courier: {} stopped before deposit, pending amount retained",
                        shopempire::OPS[trip.op].name
                    );
                }
                s.retry = now + if leaving { 500 } else { 3_000 };
                return;
            }
        }
        s.trip = Some(trip);
    } else if ready
        && now >= s.retry
        && in_hall(pos)
        && let (Some(view), Some(op)) = (view, next)
    {
        s.trip = unsafe { Trip::start(image, rooms, view, op, s.variation, now) };
        s.variation = s.variation.wrapping_add(1) % PORTERS.len();
        s.retry = now + 3_000;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn departure_turns_either_way_to_face_the_south_landing() {
        use std::f32::consts::{PI, TAU};
        assert_eq!(LANDING[0], STOP[0]);
        assert!(LANDING[1] < STOP[1]);
        for from in [0., 0.4, -0.4, TAU - 0.4, PI, -PI] {
            let exit = Departure { since: 100, from, walking: false };
            let start = from.rem_euclid(TAU);
            assert_eq!(exit.heading(100), start);
            let halfway = exit.heading(100 + Departure::TURN_MS / 2);
            assert!((halfway - (start + PI) * 0.5).abs() < 0.001);
            let end = 100 + Departure::TURN_MS;
            assert!((exit.heading(end) - PI).abs() < 0.001);
            assert!(!exit.aligned(end - 1, PI));
            assert!(exit.aligned(end, -PI));
        }
    }

    #[test]
    fn no_exit_step_until_the_walk_task_and_facing_agree() {
        use std::f32::consts::{FRAC_PI_2, PI};
        let mut aisle = Aisle { y: STOP[1] - 0.55, last_ms: 999 };
        let exit = Departure { since: 100, from: 0., walking: false };
        let start = aisle.y;
        assert_eq!(aisle.advance(Leg::Leaving(exit), 1_000, PI)[1], start);
        let walking = Leg::Leaving(Departure { walking: true, ..exit });
        assert_eq!(aisle.advance(walking, 1_016, 0.)[1], start);
        assert_eq!(aisle.advance(walking, 1_032, FRAC_PI_2)[1], start);
        let step = aisle.advance(walking, 1_048, PI);
        assert!(step[1] < start && step[2] == SAFE[2] + ROOT);
        assert_eq!(aisle.advance(walking, 1_064, 0.), step);
        assert!(aisle.advance(walking, 1_080, -PI)[1] < step[1]);
    }

    #[test]
    fn raised_aisle_stays_level_both_ways_and_does_not_skip_after_pause() {
        for interval in [8, 16, 33, 50] {
            let mut aisle = Aisle { y: LANDING[1], last_ms: 0 };
            let mut y = LANDING[1];
            let mut t = 0;
            for _ in 0..(11000 / interval) {
                t += interval;
                let p = aisle.advance(Leg::Walking, t, 0.);
                assert!(over_floor(p) && p[1] >= y && p[2] == SAFE[2] + ROOT);
                y = p[1];
            }
            let drop = aisle.advance(Leg::Depositing(t, SAFE), t + 4_000, 0.);
            assert!(near_stop(drop));
            t += 4_000;
            let returning = Leg::Leaving(Departure { since: t, from: 0., walking: true });
            let south = std::f32::consts::PI;
            assert_eq!(aisle.advance(returning, t + 500, south), drop);
            let after_pause = aisle.advance(returning, t + 60_000, south);
            assert!((drop[1] - after_pause[1]).abs() < 0.09);
            t += 60_000;
            for _ in 0..(11000 / interval) {
                t += interval;
                let p = aisle.advance(returning, t, south);
                assert!(over_floor(p) && p[1] <= y && p[2] == drop[2]);
                y = p[1];
            }
            assert_eq!(y, LANDING[1]);
        }
    }

    #[test]
    fn native_walk_starts_on_the_south_landing_and_stays_in_the_aisle() {
        assert!((LANDING[1] - (-5602.2 - 4.0 * 1.850586)).abs() < 0.001);
        assert_eq!(LANDING[2], STOP[2]);
        assert!(!near_stop([STOP[0], STOP[1], BEACH[2] + ROOT]));
        let mut stats = Travel::default();
        for z in [4.48, 4.46, 4.47, 4.45] { stats.sample(z); }
        assert_eq!((stats.samples, stats.low, stats.high), (4, 4.45, 4.48));
        assert!((stats.jump - 0.02).abs() < 0.001);
    }

    #[test]
    fn carry_accepts_either_bone_update_order_only_in_the_walkway() {
        let old = [LANDING[0], LANDING[1], 2.86];
        let pos = [old[0], old[1], 4.47];
        assert!(over_floor(pos) && over_floor(old));
        assert!(!over_floor(BEACH));
        assert!(!over_floor([old[0] + 2., old[1], 3.]));
        let hand = [old[0] + 0.4, old[1], 4.39];
        assert_eq!(grip(hand, old, pos), Some(hand));
        let prior = [hand[0], hand[1], 2.78];
        assert!(dist(grip(prior, old, pos).unwrap(), hand) < 0.001);
        assert!(grip([0.; 3], old, pos).is_none());
    }

    #[test]
    fn strap_stays_in_the_palm_as_the_bag_tilts() {
        let palm = [0.45, 0., 4.34];
        for pitch in [TILT, TILT / 2., 0.] {
            let [x, y, z] = carried(palm, pitch);
            assert!((x + STRAP * pitch.sin() - (palm[0] - 0.045)).abs() < 0.001);
            assert_eq!(y, palm[1]);
            assert!((z + STRAP * pitch.cos() - (palm[2] + 0.015)).abs() < 0.001);
        }
        assert!(carried(palm, TILT)[0] > palm[0]);
        assert!(carried([0., 0., SAFE[2]], TILT)[2] > SAFE[2]);
    }

    #[test]
    fn orders_travel_in_parallel_and_the_nearest_arrives_first() {
        let mut schedule = Schedule::default();
        let mut order = [0; COUNT];
        order[1] = 2_000;
        order[4] = 3_000;
        assert_eq!(schedule.next(8, order, 500), None);
        assert!(schedule.due[4] < schedule.due[1]);
        assert_eq!(schedule.next(8, order, 10_000), Some(4));
        // A failed spawn or unloaded mansion cannot reset elapsed travel.
        assert_eq!(schedule.next(8, order, 35_000), Some(4));
        order[4] = 0;
        assert_eq!(schedule.next(8, order, 35_100), Some(1));
        assert_eq!(schedule.due[4], 0);
        assert_eq!(schedule.next(9, order, 35_200), None);
        assert_eq!(schedule.next(9, [0; COUNT], 80_000), None);
    }

    #[test]
    fn the_bag_clears_the_pile_and_lands_in_the_vault() {
        let hand = [STOP[0] + 0.42, STOP[1], STOP[2] + 0.28];
        for level in 0..=6 {
            let end = [SAFE[0], SAFE[1], SAFE[2] + 0.139 + 0.11815 * level as f32];
            assert_eq!(handoff(hand, end, 400), hand);
            assert!(handoff(hand, end, 1_150)[2] > end[2]);
            assert_eq!(handoff(hand, end, 1_850), end);
            assert_eq!(handoff(hand, end, 3_850), end);
        }
        let [x, y, z] = drop_point();
        assert!((-7635.1..-7630.3).contains(&x));
        assert!((-5600.9..-5595.1).contains(&y));
        assert!(z > SAFE[2]);
    }

    #[test]
    fn route_passes_through_open_centre_and_requires_actual_arrival() {
        assert_eq!(LANDING[0], STOP[0]);
        assert!((BEACH[0] + 7632.8).abs() < 0.001);
        assert!(BEACH[1] < -5615. && STOP[1] > -5600.);
        assert!(!near_stop(BEACH));
        assert!(!in_hall(BEACH));
        assert!(!in_hall(shopisland::LANDING));
        assert!(in_hall([-7632., -5597., 4.45]));
        assert!(!near_stop([STOP[0], STOP[1], STOP[2] - 0.5]));
        assert!(!near_stop([STOP[0], STOP[1] - 1.5, STOP[2] + 1.]));
        assert!(near_stop([STOP[0], STOP[1], STOP[2] + 1.]));
        let cells = walk_cells([12, 34], STOP);
        assert_eq!(&cells[..2], &[12, 34]);
        assert_eq!(unplace(&cells[2..]), STOP);
        assert_eq!(cells[4] >> 32, 30_000);
        assert_eq!(f32::from_bits(cells[4] as u32), 1.);
        assert!(cells[7..].iter().all(|&c| c == 0));
    }
}
