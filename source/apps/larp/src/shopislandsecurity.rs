//! One local employee per outdoor circuit. They stay on the island and
//! never occupy a slot in the player's travelling security detail.
use super::{
    DOES_ENTITY_EXIST, GET_ENTITY_COORDS, GET_ENTITY_MODEL, IS_MODEL_IN_CDIMAGE, PropState, RESERVE_FOR_GAME,
    Rooms, SET_ENTITY_AS_MISSION_ENTITY, air, call, dist, guards, lottest, mm3, place, script_pool, staff,
    unplace,
};
use crate::{modaddr::Addr, modsave, shopisland};
use std::sync::{LazyLock, Mutex};

type Point = [f32; 3];
type Handle = [u64; 2];
type Circuit = [Point; 4];
pub(super) const COUNT: usize = PATHS.len();
const CONTRACTOR: usize = 2;
// West of the gym, east of the villa, then across the open sand south of
// the stairs. All the legs are over natural ground, including on a bare deed.
const PATHS: [[[f32; 2]; 4]; 3] = [
    [[-7660., -5621.], [-7661., -5598.], [-7672., -5601.], [-7670., -5625.]],
    [[-7612., -5616.], [-7595., -5621.], [-7593., -5600.], [-7610., -5595.]],
    // The taller canopy south of the stairs can still return collision
    // after the trees disappear. All four corners hit bare sand in the survey.
    [[-7644., -5625.], [-7638., -5631.], [-7624., -5633.], [-7630., -5621.]],
];
const GO_STRAIGHT: Addr = Addr(0x44c_5be0);
const BLOCK_EVENTS: Addr = Addr(0x4bd_5cb0);
const KEEP_TASK: Addr = Addr(0x4bd_95e0);
const DELETE_PED: Addr = Addr(0x4bc_9280);
const IS_PLAYER: Addr = Addr(0x4bc_fb50);
const DEAD: Addr = Addr(0x4bd_0030);

static TEAM: LazyLock<Mutex<Team>> = LazyLock::new(Mutex::default);

pub(super) fn is_guard(ped: Handle) -> bool {
    ped != [0; 2] && staff::protected_by(&TEAM, |team| team.members.iter().flatten().any(|m| m.ped == ped))
}

// Creation tasks that already started count in the script table. Leave
// room for queued props and a porter with his bag, even on a bare island.
fn room_for_guard((used, capacity): (i32, u32), waiting: usize) -> bool {
    used >= 0 && (capacity as usize).saturating_sub(used as usize + RESERVE_FOR_GAME as usize + 2) > waiting
}

unsafe fn circuit(image: usize, slot: usize) -> Option<Circuit> {
    let mut route = [[0.; 3]; 4];
    for (point, [x, y]) in route.iter_mut().zip(PATHS[slot]) {
        // Wait for streaming instead of guessing the height at either end.
        // Start below the tree crowns on this low-lying strip of beach.
        let ceiling = if slot == 2 { 3.6 } else { 8. };
        let z = unsafe { air::ground(image, [x, y, ceiling]) }?;
        if !(0.55..=3.75).contains(&z) {
            return None;
        }
        *point = [x, y, z];
    }
    Some(route)
}

struct Guard {
    ped: Handle,
    model: u64,
    route: Circuit,
    target: usize,
    reverse: bool,
    best: f32,
    retry: u64,
    thread: u32,
    start: Option<Point>,
}

impl Guard {
    unsafe fn valid(&self, image: usize, me: Handle) -> bool {
        let h = self.ped;
        unsafe {
            h != [0; 2]
                && h != me
                && call(image + DOES_ENTITY_EXIST, &h)[0] & 255 != 0
                && call(image + GET_ENTITY_MODEL, &h)[0] == self.model
                && call(image + IS_PLAYER, &h)[0] & 255 == 0
        }
    }

    // Turn back along the same clear leg if blocked. A shortcut between
    // nonadjacent corners would take the guard off the surveyed route.
    fn destination(&mut self, [x, y, _]: Point, now: u64) -> Option<Point> {
        let [tx, ty, _] = self.route[self.target];
        let d = (tx - x).hypot(ty - y);
        if d < 1.2 || now >= self.retry {
            if self.retry != 0 && d >= 1.2 {
                self.reverse = !self.reverse;
            }
            self.target = (self.target + if self.reverse { 3 } else { 1 }) % 4;
            self.best = f32::INFINITY;
            self.retry = now + 5_000;
            return Some(self.route[self.target]);
        }
        if d + 0.5 < self.best {
            self.best = d;
            self.retry = now + 5_000;
        }
        None
    }

    unsafe fn patrol(&mut self, image: usize, thread: u32, slot: usize, now: u64) {
        let [a, b] = self.ped;
        unsafe {
            if self.thread != thread || self.retry == 0 {
                call(image + SET_ENTITY_AS_MISSION_ENTITY, &[a, b, 1, 1]);
                call(image + BLOCK_EVENTS, &[a, b, 1]);
                call(image + KEEP_TASK, &[a, b, 1]);
                guards::post_tier(image, self.ped, CONTRACTOR);
                self.thread = thread;
            }
            let at = unplace(&call(image + GET_ENTITY_COORDS, &[a, b, 1]));
            if let Some([x, y, _]) = self.start
                && (x - at[0]).hypot(y - at[1]) >= 5.
            {
                tracing::info!("island security: patrol {} walked to {at:.2?}", slot + 1);
                self.start = None;
            }
            if let Some(to) = self.destination(at, now) {
                let [xy, z] = place(to);
                let pace = u64::from(1.0f32.to_bits()) | (30_000u64 << 32);
                call(
                    image + GO_STRAIGHT,
                    &[a, b, xy, z, pace, 1, u64::from(40_000.0f32.to_bits()), 0, 0, 0, 0, 0],
                );
            }
        }
    }
}

struct Request {
    task: usize,
    holder: [u64; 4],
    since: u64,
    slot: usize,
    guard: Guard,
    cancelled: bool,
}

#[derive(Default)]
struct Team {
    members: [Option<Guard>; COUNT],
    pending: Option<Request>,
    generation: u64,
    next: u64,
    cursor: usize,
}

impl Team {
    unsafe fn ask(&mut self, image: usize, rooms: &Rooms, pos: Point, now: u64) -> Option<Request> {
        let maker = rooms.maker?;
        let pool = script_pool(image)?;
        let waiting = rooms
            .props
            .iter()
            .filter(|p| p.state == PropState::Asked && p.until > now)
            .count();
        if !room_for_guard(pool, waiting) || [DELETE_PED, IS_PLAYER, GO_STRAIGHT].iter().any(|&a| image + a == 0) {
            return None;
        }
        // Rotate the first choice so a missing patch of terrain doesn't
        // hold up the other two posts.
        let slot = (0..PATHS.len())
            .map(|i| (self.cursor + i) % PATHS.len())
            .find(|&i| self.members[i].is_none())?;
        self.cursor = (slot + 1) % PATHS.len();
        let route = unsafe { circuit(image, slot) }?;
        let target = route.iter().position(|&p| dist(pos, p) > 6.)?;
        let [x, y, z] = route[target];
        let [tx, ty, _] = route[(target + 1) % 4];
        let heading = (x - tx).atan2(ty - y).to_degrees().rem_euclid(360.);
        let model = guards::TIERS[CONTRACTOR].models.iter().map(|name| mm3(name)).find(|&m| unsafe {
            call(image + IS_MODEL_IN_CDIMAGE, &[m])[0] & 255 != 0
                && call(image + guards::IS_MODEL_A_PED, &[m])[0] & 255 != 0
        })?;
        let (task, holder) = unsafe { staff::ask(image, maker, model, [x, y, z, heading]) }?;
        let guard = Guard {
            ped: [0; 2],
            model,
            route,
            target,
            reverse: false,
            best: f32::INFINITY,
            retry: 0,
            thread: maker.thread,
            start: Some(route[target]),
        };
        Some(Request {
            task,
            holder,
            since: now,
            slot,
            guard,
            cancelled: false,
        })
    }
}

/// Run on the room maker thread. A cancelled request still owns its pin
/// until the task completes, even if the player leaves or changes saves.
pub(super) unsafe fn tick(image: usize, me: Handle, pos: Point, rooms: &Rooms, now: u64) {
    let Some(maker) = rooms.maker else { return };
    let mut team = TEAM.lock().unwrap_or_else(|e| e.into_inner());
    if now < team.next {
        return;
    }
    let generation = modsave::generation();
    let active = team.members.iter().any(Option::is_some) || team.pending.is_some();
    let wanted = dist(pos, shopisland::SITE) < if active { 155. } else { 120. }
        && modsave::ready()
        && shopisland::has(shopisland::SECURITY);
    let reset = !wanted || team.generation != generation;
    team.generation = generation;
    team.next = now + if active || wanted { 350 } else { 1000 };
    if let Some(mut r) = team.pending.take() {
        r.cancelled |= reset;
        if let Some((ped, status)) = unsafe { lottest::poll(image, r.task, &mut r.holder, r.since, now) } {
            r.guard.ped = ped;
            if matches!(status, 5..=7) && unsafe { r.guard.valid(image, me) } {
                if r.cancelled || status != 5 {
                    unsafe { remove(image, &mut r.guard.ped) };
                } else {
                    tracing::info!(
                        "island security: patrol {} on duty at {:.2?}",
                        r.slot + 1,
                        r.guard.route[r.guard.target]
                    );
                    team.members[r.slot] = Some(r.guard);
                }
            }
        } else {
            team.pending = Some(r);
        }
    }
    for (slot, member) in team.members.iter_mut().enumerate() {
        let Some(g) = member else { continue };
        let [a, b] = g.ped;
        if !unsafe { g.valid(image, me) } {
            *member = None;
        } else if reset || unsafe { call(image + DEAD, &[a, b, 1])[0] & 255 != 0 } {
            unsafe { remove(image, &mut g.ped) };
            *member = None;
        } else {
            unsafe { g.patrol(image, maker.thread, slot, now) };
        }
    }
    if wanted && team.pending.is_none() && team.members.iter().any(Option::is_none) {
        team.pending = unsafe { team.ask(image, rooms, pos, now) };
    }
}

unsafe fn remove(image: usize, ped: &mut Handle) {
    unsafe {
        call(image + SET_ENTITY_AS_MISSION_ENTITY, &[ped[0], ped[1], 1, 1]);
        call(image + DELETE_PED, &[ped.as_mut_ptr() as u64]);
    }
}

#[cfg(test)]
mod tests {
    use super::super::islandclear::{DOCK, PAD};
    use super::*;

    #[test]
    fn all_three_posts_fit_with_a_courier_and_duffel() {
        assert_eq!(PATHS.len(), 3);
        assert!(room_for_guard((274, 400), 0));
        assert!(room_for_guard((276, 400), 1));
        assert!(!room_for_guard((276, 400), 2));
        assert!(!room_for_guard((278, 400), 0));
        assert!(!room_for_guard((-1, 400), 0));
        assert!(!room_for_guard((0, 0), 0));
    }

    #[test]
    fn circuits_leave_the_buildings_and_access_paths_clear() {
        for route in PATHS {
            for (i, [x, y]) in route.into_iter().enumerate() {
                let [tx, ty] = route[(i + 1) % 4];
                assert!((8.0..26.).contains(&(tx - x).hypot(ty - y)));
                for step in 0..=100 {
                    let t = step as f32 / 100.;
                    let x = x + t * (tx - x);
                    let y = y + t * (ty - y);
                    assert!((x + 7632.7).abs() > 18. || (y + 5602.2).abs() > 11.); // villa
                    assert!((x + 7632.8).abs() > 3. || y < -5620.); // porter
                    assert!((x + 7652.).abs() > 7. || (y + 5608.5).abs() > 5.5); // gym
                    for [px, py, _] in [PAD, DOCK, shopisland::LANDING] {
                        assert!((x - px).hypot(y - py) > 15.);
                    }
                }
            }
        }
    }

    #[test]
    fn blocked_guard_retraces_the_same_leg_then_continues() {
        let route = PATHS[0].map(|[x, y]| [x, y, 2.]);
        let mut guard = Guard {
            ped: [0; 2],
            model: 0,
            route,
            target: 0,
            reverse: false,
            best: f32::INFINITY,
            retry: 0,
            thread: 0,
            start: None,
        };
        assert_eq!(guard.destination(route[0], 100), Some(route[1]));
        let blocked = [route[0][0], route[0][1] + 6., 3.];
        assert_eq!(guard.destination(blocked, 3000), None);
        assert_eq!(guard.destination(blocked, 7999), None);
        assert_eq!(guard.destination(blocked, 8000), Some(route[0]));
        assert_eq!(guard.destination(route[0], 14000), Some(route[3]));
    }
}
