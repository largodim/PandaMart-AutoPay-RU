//! People on the moving ship. The maker owns creation and deletion. The
//! rig only carries the current roster, in the same local frame as the deck.

use super::super::{GET_ENTITY_MODEL, IS_MODEL_IN_CDIMAGE, Maker, guards, staff, stretch};
use super::{
    BLOCK_EVENTS, DELETE_PED, DOES_EXIST, FREEZE, INVINCIBLE, IS_A_PLAYER, KEEP_TASK,
    SET_COORDS_NO_OFFSET, SET_ENTITY_AS_MISSION_ENTITY, SET_HEADING, TASK_UNPIN,
    call, deck, f, joaat, mm3, party, place, read, security, u64_at,
};
use std::sync::Mutex;
use crate::modaddr::Addr;

const CREATE_ATTACHED: Addr = Addr(0x445_d0d0);
const DELETE_POINT: Addr = Addr(0x445_d230);
const USE_POINT: Addr = Addr(0x44c_8b70);
const POINT_COORDS: Addr = Addr(0x446_1e80);
const POINT_ENTITY: Addr = Addr(0x445_f020);
const POINT_EXISTS: Addr = Addr(0x446_1ef0);
const SET_COLLISION: Addr = Addr(0x3c1_34d0);
const COLLISION_DISABLED: Addr = Addr(0x3c0_9ca0);

unsafe fn exists(image: usize, point: Handle) -> bool {
    point != [0; 2] && unsafe { call(image + POINT_EXISTS, &point)[0] } & 255 != 0
}

unsafe fn forget(image: usize, mut point: Handle) {
    if unsafe { exists(image, point) } {
        unsafe { call(image + DELETE_POINT, &[point.as_mut_ptr() as u64]) };
    }
}

type Handle = [u64; 2];

// A fully furnished promenade leaves 13 slots above the game reserve on
// the test ship. Always ask through staff::ask's live capacity check too.
pub(super) const LIMIT: usize = 10;
const ROOT: f32 = 1.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Role {
    Security,
    Party,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Post {
    role: Role,
    index: usize,
}

impl Post {
    fn at(self) -> [f32; 4] {
        match self.role {
            Role::Security => security::POSTS[self.index],
            Role::Party => party::POSTS[self.index],
        }
    }

    fn stern_lift_guard(self) -> bool {
        let [f, r, z, _] = self.at();
        self.role == Role::Security && [f, r, z] == [-132., -7., super::PROMENADE_Z]
    }

    // The moving landing plates and the promenade edge beside the aft lift
    // can pull stationary actors down. The roster changes order as the player
    // walks, so match the surveyed post rather than its current slot.
    fn isolate_contact(self) -> bool {
        let [forward, _, floor, _] = self.at();
        self.role == Role::Party
            || (forward < -90. && (floor <= super::car::HEIGHT || floor == 39.76))
            || self.stern_lift_guard()
    }

    // The game's scenario task samples a floor even with contact disabled.
    // Hold only routines over a displaced landing. Keep the actor, attached
    // point and rig carriage live. Allow for one 200 ms crew check on entry.
    fn crossing_stairs(self, [f, r, z]: [f32; 3]) -> bool {
        let [forward, side, floor, _] = self.at();
        if self.stern_lift_guard() {
            // The stern guard can sink when WAIT_POSE starts on this
            // crossing, even with collision disabled. Leave the rig active
            // and resume the routine after the player clears the rim.
            return (z - floor).abs() <= 0.25
                && (-120.0..=-115.0).contains(&f)
                && (-2.0..=6.0).contains(&r);
        }
        if forward < -90. && floor <= super::car::HEIGHT && (5.5..=10.5).contains(&z) {
            // The lift-side post is just inside the opposite rim. The
            // lobby plate slides at R 1.5625. Stop its floor-seeking
            // routine one crew check early and keep the post in place.
            if floor == super::car::HEIGHT && side > 12.5 && r < 2.25 { return true; }
            // The stores guard stands on the high side of the passage.
            // Across the aisle, the same plate lifts the dancer 28 cm
            // above the apron until the player clears the turn at F -102.
            // Allow one crew update for the return trip as well.
            let clear = if self.role == Role::Party && [forward, side] == [-100.15, -4.25] {
                -101.25
            } else {
                -109.25
            };
            return f > -114.75 && (floor == super::car::HEIGHT || f < clear);
        }
        if floor == 39.76 && f < -91. && z > 33. {
            // Aft followers include the sun terrace even when walking
            // the promenade underneath. Resume on the terrace itself.
            return z < floor - 0.18;
        }
        if self.role != Role::Party || !(9.4..=11.6).contains(&r)
            || !(33.0..=37.5).contains(&z) { return false; }
        if forward == -6.5 && floor == super::PROMENADE_Z {
            // The upper bar loses its floor as soon as the descent starts.
            (9.6..=28.5).contains(&f)
        } else if forward == 26. && floor == 33.96 {
            // The near edge reaches the wings mid-flight. At the bottom
            // it is already below the stage, so the show can run there.
            (12.8..=18.7).contains(&f)
        } else {
            false
        }
    }

    fn scenario(self, variation: usize) -> u32 {
        match self.role {
            Role::Security => guards::WAIT_POSE,
            Role::Party => joaat(party::SCENARIOS[(self.index + variation) % party::SCENARIOS.len()]),
        }
    }

    fn models(self) -> &'static [&'static str] {
        match self.role {
            Role::Security => security::MODELS,
            Role::Party => party::MODELS,
        }
    }

    unsafe fn model(self, image: usize, variation: usize) -> Option<u64> {
        let models = self.models();
        (0..models.len()).map(|n| mm3(models[(self.index + variation + n) % models.len()]))
            .find(|&m| unsafe {
                call(image + IS_MODEL_IN_CDIMAGE, &[m])[0] & 255 != 0
                    && call(image + guards::IS_MODEL_A_PED, &[m])[0] & 255 != 0
            })
    }
}

// Favour incumbents at the streaming boundary. Give both packs a fair
// share, even if one has many more posts near the passenger than the other.
fn nearby(local: [f32; 3], enabled: [bool; 2], present: impl Fn(Post) -> bool) -> Vec<Post> {
    let mut wanted = Vec::with_capacity(LIMIT);
    for (role, posts) in [(Role::Security, security::POSTS), (Role::Party, party::POSTS)] {
        if !enabled[role as usize] { continue; }
        let mut ranked = Vec::new();
        for (index, &[x, y, z, _]) in posts.iter().enumerate() {
            let post = Post { role, index };
            let live = present(post);
            let dz = (local[2] - z).abs();
            let distance = (local[0] - x).hypot(local[1] - y);
            if dz > 7. || (!live && distance.hypot(dz) < 2.) { continue; }
            let score = distance.hypot(3. * dz) - if live { 8. } else { 0. };
            if score < 85. { ranked.push((post, score)); }
        }
        ranked.sort_by(|a, b| a.1.total_cmp(&b.1));
        let slots = if enabled == [true, true] { LIMIT / 2 } else { LIMIT };
        wanted.extend(ranked.into_iter().take(slots).map(|(post, _)| post));
    }
    wanted
}

struct Request {
    post: Post,
    model: u64,
    task: usize,
    holder: [u64; 4],
    since: u64,
}

// Leaving the ship does not cancel the game's asynchronous request. Poll
// this last one on the maker even when the ship itself no longer exists.
static RETIRED: Mutex<Option<Request>> = Mutex::new(None);

impl Request {
    // Take the complete request out of its slot before unpinning. An
    // unreadable task also times out, so it cannot hold the queue open.
    unsafe fn poll(slot: &mut Option<Self>, image: usize, now: u64) -> Option<(Post, u64, Handle)> {
        let pending = slot.as_ref()?;
        let bytes = read(pending.task, 0x40);
        let status = bytes.as_ref().map_or(0, |b| b[0x12]);
        if !matches!(status, 5..=7) && now.saturating_sub(pending.since) < 30_000 {
            return None;
        }
        let mut done = slot.take()?;
        // Never treat the result field of a timed-out, unfinished task as
        // an entity handle.
        let entity = bytes.filter(|_| matches!(status, 5..=7))
            .map_or([0; 2], |b| [u64_at(&b, 0x28), u64_at(&b, 0x30)]);
        // SAFETY: staff::ask checked both entry points and pinned this task.
        unsafe {
            let unpin: extern "win64" fn(*mut u64) = std::mem::transmute(image + TASK_UNPIN);
            unpin(done.holder.as_mut_ptr());
        }
        Some((done.post, done.model, entity))
    }
}

pub(super) unsafe fn live(image: usize, entity: Handle, model: u64) -> bool {
    unsafe {
        entity != [0; 2] && call(image + DOES_EXIST, &entity)[0] & 255 != 0
            && call(image + GET_ENTITY_MODEL, &entity)[0] == model
            && call(image + IS_A_PLAYER, &entity)[0] & 255 == 0
    }
}

unsafe fn remove(image: usize, mut entity: Handle, model: u64) {
    unsafe {
        if !live(image, entity, model) { return; }
        call(image + SET_ENTITY_AS_MISSION_ENTITY, &[entity[0], entity[1], 1, 1]);
        call(image + FREEZE, &[entity[0], entity[1], 0]);
        call(image + DELETE_PED, &[entity.as_mut_ptr() as u64]);
    }
}

/// # Safety
/// On the maker thread, including when the player has already gone ashore.
pub(super) unsafe fn retire_finished(image: usize, now: u64) {
    let mut retired = RETIRED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, model, entity)) = unsafe { Request::poll(&mut retired, image, now) } {
        drop(retired);
        unsafe { remove(image, entity, model) };
    }
}

struct Member {
    post: Post,
    entity: Handle,
    model: u64,
    thread: u32,
    check_at: u64,
    variation: usize,
    point: Handle,
    paused: bool,
    routine: Routine,
}

impl Member {
    fn mount(&self) -> stretch::RoomMount {
        let [x, y, z, turn] = self.post.at();
        stretch::RoomMount { entity: self.entity, model: self.model, loc: [x, y, z + ROOT], turn }
    }

    // In-place scenarios pull the actor back to a fixed world position.
    // Attach the activity to the level plate, not to the walking surface
    // which can move independently of the ship during a lift ride.
    unsafe fn moving_point(&self, image: usize, plate: Handle, origin: [f32; 3], h: f32) -> Handle {
        if [CREATE_ATTACHED, DELETE_POINT, USE_POINT, POINT_COORDS, POINT_ENTITY, POINT_EXISTS]
            .iter().any(|&key| image + key == 0) { return [0; 2]; }
        let [fw, rt, z, yaw] = self.post.at();
        let q = place([rt, fw, z - super::plate_z()]);
        let kind = u64::from(self.post.scenario(self.variation));
        let expected = deck::world(origin, h, [fw, rt], z);
        unsafe {
            let ret = call(image + CREATE_ATTACHED,
                &[plate[0], plate[1], 0, 0, kind, q[0], q[1], f(yaw.to_radians()), 0, 0, 0]);
            let point = [ret[0], ret[1]];
            if !exists(image, point) {
                tracing::info!("cruise post point: unavailable {:?}", self.post);
                return [0; 2];
            }
            let at = super::super::unplace(&call(image + POINT_COORDS, &[point[0], point[1], 0]));
            let alt = super::super::unplace(&call(image + POINT_COORDS, &[point[0], point[1], 1]));
            let owner = call(image + POINT_ENTITY, &point);
            let linked = owner[..2] == plate;
            let close = [at,alt].iter().any(|p| (p[0]-expected[0]).hypot(p[1]-expected[1]).hypot(p[2]-z) < 0.75);
            tracing::info!("cruise post point: {:?} linked {linked} near {close} at {at:.2?} alt {alt:.2?} expected {expected:.2?}", self.post);
            if close && linked { return point; }
            forget(image, point);
        }
        [0; 2]
    }

    unsafe fn start_idle(&self, image: usize) {
        if self.paused { return; }
        let [a, b] = self.entity;
        if self.point != [0; 2] {
            if unsafe { exists(image, self.point) } {
                let [p,q] = self.point;
                // Seamless entry at the existing deck post. No walk-up task.
                let dance = self.post.role == Role::Party;
                unsafe { call(image + USE_POINT, &[a,b,p,q,0,u64::from(u32::MAX),
                    u64::from(!dance),u64::from(dance),0,0,f(-1.),0,0]) };
            }
            return;
        }
        let scenario = self.post.scenario(self.variation);
        unsafe { call(image + staff::SCENARIO_IN_PLACE, &[a, b, u64::from(scenario), 0, 1, 0, f(-1.), 0]) };
    }

    // The rig carries these roots directly even while a routine is paused.
    unsafe fn isolate_post(&self, image: usize) {
        if !self.post.isolate_contact() { return; }
        let set = image + SET_COLLISION;
        let get = image + COLLISION_DISABLED;
        if set == 0 || get == 0 { return; }
        let [a, b] = self.entity;
        unsafe {
            if call(get, &self.entity)[0] & 255 == 0 {
                call(set, &[a, b, 0, 1, 0]);
                if call(get, &self.entity)[0] & 255 == 0 {
                    tracing::warn!("cruise crew: contact still active at {:?}", self.post);
                }
            }
        }
    }

    unsafe fn dance(&mut self, image: usize, plate: Handle, origin: [f32; 3], h: f32, sailing: bool, now: u64) {
        let [a, b] = self.entity;
        let linked = self.point != [0; 2];
        let active = unsafe { call(image + staff::USING_SCENARIO, &[a, b, 0])[0] } & 255 != 0;
        let action = self.routine.observe(sailing, linked, active, self.paused);
        if action == Dance::Continue {
            self.check_at = now + 200;
            return;
        }
        // The scenario type belongs to the point. Changing variation
        // without creating a fresh point would retry the same failed task.
        unsafe {
            if action == Dance::ReplacePoint {
                if !self.paused { call(image + super::CLEAR_NOW, &[a, b, 0, 0]); }
                forget(image, self.point);
                self.variation = (self.variation + 1) % party::SCENARIOS.len();
                self.point = self.moving_point(image, plate, origin, h);
            }
            self.paused = pause_post(sailing, self.post.role, self.point != [0; 2]);
            if !self.paused {
                self.isolate_post(image);
                self.start_idle(image);
            }
        }
        // Allow the new task to enter before checking again. Back off
        // when the game can't supply an attached point on this build.
        self.check_at = now + if self.point == [0; 2] { 2000 } else { 600 };
    }

    unsafe fn arrive(&self, image: usize, origin: [f32; 3], h: f32) {
        let [a, b] = self.entity;
        let [x, y, z, turn] = self.post.at();
        // The ship can have moved substantially while the model streamed.
        // Place the root once, then leave animation and carriage to the rig.
        let q = place(deck::world(origin, h, [x, y], z + ROOT));
        unsafe {
            call(image + SET_ENTITY_AS_MISSION_ENTITY, &[a, b, 1, 1]);
            call(image + BLOCK_EVENTS, &[a, b, 1]);
            call(image + KEEP_TASK, &[a, b, 1]);
            call(image + INVINCIBLE, &[a, b, 1]);
            call(image + FREEZE, &[a, b, 1]);
            call(image + SET_COORDS_NO_OFFSET, &[a, b, q[0], q[1], 1, 1, 0, 0]);
            call(image + SET_HEADING, &[a, b, f(h + turn.to_radians())]);
            if self.post.role == Role::Security {
                guards::posted_security(image, self.entity);
            }
            self.isolate_post(image);
            self.start_idle(image);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Dance {
    Continue,
    Restart,
    ReplacePoint,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Routine {
    Starting,
    Playing,
    BetweenClips,
    Retrying,
}

impl Routine {
    fn observe(&mut self, sailing: bool, linked: bool, active: bool, paused: bool) -> Dance {
        // At sea a world-space fallback would pull the actor off the deck.
        if !linked && (sailing || paused || !active) {
            *self = Self::Starting;
            return Dance::ReplacePoint;
        }
        // A stair hold explicitly cleared the task. Start once, even if
        // the previous task's active flag is still set. This isn't a retry.
        if paused {
            *self = Self::Starting;
            return Dance::Restart;
        }
        if active {
            *self = Self::Playing;
            return Dance::Continue;
        }
        // A running scenario can briefly go inactive between clips.
        // Give it one 200 ms poll before reissuing the task under sail.
        if sailing && *self == Self::Playing {
            *self = Self::BetweenClips;
            return Dance::Continue;
        }
        if *self == Self::Retrying {
            *self = Self::Starting;
            return Dance::ReplacePoint;
        }
        *self = Self::Retrying;
        Dance::Restart
    }
}

// Only the performers have a continuous activity on the moving ship.
// If their local point went away, let the deck carry them until we stop.
// Never start a world-space approach while the deck is in motion.
fn pause_post(sailing: bool, role: Role, has_point: bool) -> bool {
    sailing && (role != Role::Party || !has_point)
}

pub(super) struct Crew {
    boat: Handle,
    sailing: bool,
    members: Vec<Member>,
    pending: Option<Request>,
    next: u64,
    report: u64,
    retry: [u64; 2],
    variation: [usize; 2],
}

impl Crew {
    pub(super) fn drained(&self) -> bool {
        self.members.is_empty() && self.pending.is_none()
            && RETIRED.try_lock().is_ok_and(|r| r.is_none())
    }

    pub(super) fn contains(&self, ped: Handle) -> bool {
        self.members.iter().any(|m| m.entity == ped)
    }

    pub(super) const fn new() -> Self {
        Self { boat: [0; 2], sailing: false, members: Vec::new(), pending: None, next: 0, report: 0, retry: [0; 2], variation: [0; 2] }
    }

    /// # Safety
    /// On the maker thread, before releasing this ship.
    pub(super) unsafe fn clear(&mut self, image: usize) {
        if self.boat == [0; 2] { return; }
        stretch::rig_crew(self.boat, Vec::new());
        if let Some(pending) = self.pending.take() {
            // Only one request may be outstanding, even across ship changes.
            *RETIRED.lock().unwrap_or_else(|e| e.into_inner()) = Some(pending);
        }
        for m in self.members.drain(..) {
            unsafe {
                remove(image, m.entity, m.model);
                forget(image, m.point);
            }
        }
        *self = Self::new();
    }

    /// # Safety
    /// On the maker thread. The boat is ours, h is radians and local is
    /// the passenger's forward, right and absolute floor height.
    pub(super) unsafe fn tick(&mut self, image: usize, maker: Maker, boat: Handle, plate: Handle, b: [f32; 3],
        h: f32, local: [f32; 3], security: bool, party: bool, sailing: bool, now: u64) {
        let enabled = [security, party];
        if boat != self.boat || !security && !party {
            unsafe { self.clear(image) };
        }
        if boat == [0; 2] || !security && !party || (self.sailing == sailing && now < self.next)
            || !h.is_finite() || !b.iter().chain(&local).all(|x| x.is_finite()) { return; }
        let sailing_changed = self.sailing != sailing;
        self.sailing = sailing;
        self.next = now + 200;
        if self.boat != boat {
            if !stretch::rig_crew(boat, Vec::new()) { return; }
            self.boat = boat;
        }

        let wanted = nearby(local, enabled, |post| self.members.iter().any(|m| m.post == post));
        // Unpublish departed posts before deleting their entities. A stale
        // or recycled handle must never be carried to the next destination.
        let mut gone = Vec::new();
        self.members.retain(|m| {
            let keep = wanted.contains(&m.post) && unsafe { live(image, m.entity, m.model) };
            if !keep { gone.push((m.entity, m.model, m.point)); }
            keep
        });
        // SAFETY: only handles validated above or from our own task below.
        unsafe {
            for m in &mut self.members {
                let [a, c] = m.entity;
                if m.thread != maker.thread {
                    call(image + SET_ENTITY_AS_MISSION_ENTITY, &[a, c, 1, 1]);
                    m.thread = maker.thread;
                }
                if m.point != [0; 2] && !exists(image, m.point) {
                    m.point = [0; 2];
                    m.check_at = now;
                }
                if m.post.crossing_stairs(local) {
                    if !m.paused {
                        call(image + super::CLEAR_NOW, &[a, c, 0, 0]);
                        m.isolate_post(image);
                        m.paused = true;
                    }
                    m.check_at = now;
                    continue;
                }
                if m.post.role == Role::Party {
                    // An attached point stays valid through departure and
                    // arrival. Honour its startup window across both.
                    if now >= m.check_at || (sailing_changed && m.point == [0; 2]) {
                        m.dance(image, plate, b, h, sailing, now);
                    }
                    continue;
                }
                let pause = pause_post(sailing, m.post.role, m.point != [0; 2]);
                if m.paused != pause {
                    m.paused = pause;
                    call(image + super::CLEAR_NOW, &[a, c, 0, 0]);
                    if !pause { m.start_idle(image); }
                    m.check_at = now + 2000;
                }
                if !pause && now >= m.check_at {
                    m.check_at = now + 8000;
                    if call(image + staff::USING_SCENARIO, &[a, c, 0])[0] & 255 == 0 {
                        m.variation = m.variation.wrapping_add(1);
                        m.start_idle(image);
                    }
                }
            }
            let mut changed = !gone.is_empty();
            if let Some((post, model, entity)) = Request::poll(&mut self.pending, image, now) {
                if !live(image, entity, model) {
                    let i = post.role as usize;
                    self.retry[i] = now + 3000;
                    self.variation[i] = (self.variation[i] + 1) % post.models().len();
                    tracing::warn!("ship crew: {post:?} unavailable, trying another model");
                } else if !wanted.contains(&post) {
                    remove(image, entity, model);
                } else {
                    let mut m = Member { post, model, entity, thread: maker.thread, check_at: now + 8000,
                        variation: 0, point: [0; 2], paused: false, routine: Routine::Starting };
                    m.point = m.moving_point(image, plate, b, h);
                    m.paused = pause_post(sailing, post.role, m.point != [0; 2]) || post.crossing_stairs(local);
                    if post.role == Role::Party { m.check_at = now + if m.paused { 0 } else { 600 }; }
                    m.arrive(image, b, h);
                    self.members.push(m);
                    changed = true;
                }
            }
            if changed {
                let mounted = stretch::rig_crew(boat, self.members.iter().map(Member::mount).collect());
                for (entity, model, point) in gone {
                    remove(image, entity, model);
                    forget(image, point);
                }
                if !mounted {
                    self.clear(image);
                    return;
                }
                tracing::info!("ship crew: {} nearby posts occupied", self.members.len());
            }
            if now >= self.report {
                self.report = now + 5000;
                if super::super::switch("LARP_CRUISE_WALK").as_deref() == Some("1") {
                    let party = self.members.iter().filter(|m| m.post.role == Role::Party).count();
                    let security = self.members.len() - party;
                    let dancing = self.members.iter().filter(|m| m.post.role == Role::Party
                        && call(image + staff::USING_SCENARIO, &[m.entity[0], m.entity[1], 0])[0] & 255 != 0).count();
                    tracing::info!("ship crew: security {security} party {party} dancing {dancing}");
                }
            }
            if self.pending.is_some() || self.members.len() >= wanted.len()
                || RETIRED.lock().unwrap_or_else(|e| e.into_inner()).is_some() { return; }
            let post = wanted.into_iter()
                .filter(|p| self.retry[p.role as usize] <= now && !self.members.iter().any(|m| m.post == *p))
                .min_by_key(|p| self.members.iter().filter(|m| m.post.role == p.role).count());
            let Some(post) = post else { return };
            let i = post.role as usize;
            let Some(model) = post.model(image, self.variation[i]) else {
                self.retry[i] = now + 30_000;
                return;
            };
            let [x, y, z, turn] = post.at();
            let [u, v, _] = deck::world(b, h, [x, y], z);
            let at = [u, v, z, h.to_degrees() + turn];
            if let Some((task, holder)) = staff::ask(image, maker, model, at) {
                self.pending = Some(Request { post, model, task, holder, since: now });
            } else {
                self.retry[i] = now + 2000;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{car, cash, levels::Stop, walkway};

    #[test]
    fn purchases_are_independent_and_share_a_bounded_roster() {
        let at = [-30., 10., super::super::PROMENADE_Z];
        for enabled in [[false, false], [true, false], [false, true], [true, true]] {
            let wanted = nearby(at, enabled, |_| false);
            assert!(wanted.len() <= LIMIT);
            for (i, post) in wanted.iter().enumerate() {
                assert!(enabled[post.role as usize]);
                assert!(!wanted[..i].contains(post));
            }
            for role in [Role::Security, Role::Party] {
                let count = wanted.iter().filter(|p| p.role == role).count();
                assert_eq!(count > 0, enabled[role as usize]);
                if enabled == [true, true] { assert_eq!(count, LIMIT / 2); }
            }
        }
    }

    #[test]
    fn only_the_affected_promenade_guard_skips_contact() {
        let mut affected = Vec::new();
        for index in 0..security::POSTS.len() {
            let post = Post { role: Role::Security, index };
            let [f, r, z, _] = post.at();
            if z == super::super::PROMENADE_Z && post.isolate_contact() {
                affected.push((f, r));
                assert!(post.crossing_stairs([-117.49, 1., z]));
            }
        }
        assert_eq!(affected, [(-132., -7.)]);
    }

    #[test]
    fn only_the_stern_guard_pauses_on_the_promenade_lift_approach() {
        let deck = super::super::PROMENADE_Z;
        for index in 0..security::POSTS.len() {
            let post = Post { role: Role::Security, index };
            let [f, r, z, _] = post.at();
            if z != deck { continue; }
            for side in [-2., 0., 1.69, 5.13, 6., 1., -1.] {
                assert_eq!(post.crossing_stairs([-117.5, side, deck]), [f, r] == [-132., -7.]);
            }
            for here in [[-117.5, -3., deck], [-117.5, 7., deck], [-121., 1., deck],
                         [-114., 1., deck], [-117.5, 1., car::HEIGHT], [-117.5, 1., 39.76]] {
                assert!(!post.crossing_stairs(here));
            }
        }
    }

    #[test]
    fn moving_landings_only_interrupt_the_routines_above_them() {
        let party = |index| Post { role: Role::Party, index };
        for f in [10., 11., 14., 16., 17.5, 19., 25., 17., 12.] {
            let here = [f, 10.5, walkway::height(Stop::Outside(0), [f, 10.5])];
            for i in [0, 8] { assert!(party(i).crossing_stairs(here)); }
            for i in [1, 9] { assert_eq!(party(i).crossing_stairs(here), (14.0..=17.5).contains(&f)); }
            assert!(!party(6).crossing_stairs(here));
            assert!(!party(0).crossing_stairs([f, 10.5, car::HEIGHT]));
            assert!(!party(0).crossing_stairs([f, 25., super::super::PROMENADE_Z]));
        }
        for i in [0, 1, 8, 9] {
            assert!(!party(i).crossing_stairs([8., 10.5, super::super::PROMENADE_Z]));
        }
    }

    #[test]
    fn aft_landing_routines_resume_on_their_own_floor() {
        let lobby = [-117., 1.1, car::HEIGHT];
        let stairs = [-112., 1.1, 7.93];
        let stores = [-106., 3.5, 6.53];
        let posts = nearby(lobby, [true; 2], |_| true);
        assert_eq!(posts.len(), 5);
        for post in posts {
            assert!(!post.crossing_stairs([-119., 8., car::HEIGHT]));
            assert_eq!(post.crossing_stairs(lobby), post.at()[1] > 12.5);
            assert!(post.crossing_stairs(stairs));
            let lobby_post = post.at()[2] == car::HEIGHT;
            let apron = post.role == Role::Party && post.at()[2] < car::HEIGHT;
            assert_eq!(post.crossing_stairs(stores), lobby_post || apron);
        }
        for post in nearby([48., 6., car::HEIGHT], [true; 2], |_| true) {
            assert!(!post.crossing_stairs(stairs));
        }
        let terrace = [-114., 10., 39.76];
        for post in nearby(terrace, [true; 2], |_| true) {
            assert!(!post.crossing_stairs(terrace));
            assert_eq!(post.crossing_stairs([-114., 10., super::super::PROMENADE_Z]),
                       post.at()[2] == 39.76);
        }
    }

    #[test]
    fn stores_apron_stays_level_past_the_last_step_in_both_directions() {
        let posts = nearby([-106., 3.5, 6.53], [true; 2], |_| true);
        let actor = |role| posts.iter().find(|p| p.role == role && p.at()[2] < car::HEIGHT).unwrap();
        for f in [-109.21, -106., -101.99, -101.5] {
            let crossing = [f, 1.1, 6.52];
            assert!(actor(Role::Party).crossing_stairs(crossing));
            assert!(!actor(Role::Security).crossing_stairs(crossing));
        }
        let dancer = actor(Role::Party);
        assert!(!dancer.crossing_stairs([-100.5, -0.5, 6.52]));
        assert!(!dancer.crossing_stairs([-106., 1.1, super::super::PROMENADE_Z]));
    }

    #[test]
    fn lift_guard_keeps_clear_of_the_near_rim_without_stopping_the_lobby_dance() {
        let by_lift = [-117.5, 13., car::HEIGHT];
        let posts = nearby(by_lift, [true; 2], |_| true);
        for y in [2.15, 1.56, 1.1, 0.85] {
            let held: Vec<_> = posts.iter().filter(|p| p.crossing_stairs([-117.5, y, car::HEIGHT])).collect();
            assert_eq!(held.len(), 1);
            assert_eq!(held[0].role, Role::Security);
            assert!(!held[0].crossing_stairs(by_lift));
        }
    }

    #[test]
    fn underway_clip_transitions_keep_the_routine_and_its_point() {
        let mut routine = Routine::Starting;
        for active in [true, false, true, true, false, true, false] {
            assert_eq!(routine.observe(true, true, active, false), Dance::Continue);
        }
        // A second consecutive miss is a real interruption. Give the same
        // point one retry, and accept recovery without restarting it again.
        assert_eq!(routine.observe(true, true, false, false), Dance::Restart);
        assert_eq!(routine.observe(true, true, true, false), Dance::Continue);
        assert_eq!(routine, Routine::Playing);
    }

    #[test]
    fn leaving_a_stair_hold_starts_once_and_preserves_a_full_retry() {
        for sailing in [false, true] {
            for active in [false, true] {
                let mut routine = Routine::Retrying;
                assert_eq!(routine.observe(sailing, true, active, true), Dance::Restart);
                assert_eq!(routine.observe(sailing, true, false, false), Dance::Restart);
                assert_eq!(routine.observe(sailing, true, false, false), Dance::ReplacePoint);
            }
        }
    }

    #[test]
    fn losing_a_point_at_sea_never_gets_clip_grace() {
        for mut routine in [Routine::Starting, Routine::Playing, Routine::BetweenClips, Routine::Retrying] {
            assert_eq!(routine.observe(true, false, false, false), Dance::ReplacePoint);
        }
        let mut routine = Routine::Starting;
        assert_eq!(routine.observe(false, false, true, false), Dance::Continue);
        assert_eq!(routine.observe(true, false, true, false), Dance::ReplacePoint);
        assert_eq!(routine.observe(false, false, false, false), Dance::ReplacePoint);
    }

    #[test]
    fn underway_performers_can_start_and_resume_only_at_a_deck_point() {
        assert!(!pause_post(true, Role::Party, true));
        assert!(pause_post(true, Role::Party, false));
        assert!(pause_post(true, Role::Security, true));
        assert!(pause_post(true, Role::Security, false));
        for role in [Role::Party, Role::Security] {
            for linked in [false, true] { assert!(!pause_post(false, role, linked)); }
        }
    }

    #[test]
    fn underway_posts_keep_their_offsets_through_a_turn() {
        let boat = [123., -45., super::super::plate_z()];
        for &[fw, rt, z, _] in party::POSTS.iter().chain(security::POSTS) {
            for angle in [0., 1.44, -1.8, std::f32::consts::PI] {
                let at = deck::world(boat, angle, [fw, rt], z + ROOT);
                let [x, y, _] = deck::local(at, boat, angle);
                assert!((x - fw).hypot(y - rt) < 0.001);
                assert_eq!(at[2], z + ROOT);
            }
        }
    }

    #[test]
    fn changing_deck_retires_the_upper_roster_and_never_spawns_on_the_player() {
        let [x, y, z, _] = party::POSTS[0];
        let first = Post { role: Role::Party, index: 0 };
        assert!(!nearby([x, y, z], [true; 2], |_| false).contains(&first));
        assert!(nearby([x, y, z], [true; 2], |p| p == first).contains(&first));
        let lower = nearby([48., 6., super::super::car::HEIGHT], [true; 2], |_| true);
        assert!(!lower.is_empty());
        assert!(lower.iter().all(|p| p.at()[2] == super::super::car::HEIGHT));
        assert!(nearby([500., 0., z], [true; 2], |_| true).is_empty());
    }

    #[test]
    fn lower_crews_keep_the_stashes_free_and_share_the_roster() {
        for [f, r, z] in cash::SPOTS {
            if z > car::HEIGHT { continue; }
            let wanted = nearby([f, r, z], [true; 2], |_| false);
            for role in [Role::Security, Role::Party] {
                let mut same_deck = false;
                let mut count = 0;
                for p in wanted.iter().filter(|p| p.role == role) {
                    count += 1;
                    same_deck |= (p.at()[2] - z).abs() < 0.75;
                }
                assert!(same_deck && count <= LIMIT / 2, "{role:?} near {f}, {r}");
            }
            // Check the full plan, even posts suppressed by the 2 m spawn rule.
            for &[x, y, h, _] in security::POSTS.iter().chain(party::POSTS) {
                if (z - h).abs() < 0.75 {
                    assert!((x - f).hypot(y - r) >= 2., "post at {x}, {y} crowds stash {f}, {r}");
                }
            }
        }
    }

    #[test]
    fn lower_crews_leave_the_passenger_route_open_through_both_lifts() {
        // Follow the actual ShipBelow route, including both stair directions.
        let mut ride = car::Ride::Ready;
        let mut mark = Some(0);
        let mut stop = Stop::Top;
        let mut pos = [0.; 2];
        let mut rides = 0;
        for _ in 0..6000 {
            if let Some(next) = ride.arrive(stop) {
                stop = next;
                rides += 1;
                if rides == 4 { break; }
            }
            stop = walkway::nearest(pos, stop);
            if ride.advance(stop, pos, 100) { continue; }
            if stop == Stop::Cabins || walkway::lower(stop) {
                let height = walkway::height(stop, pos);
                for &[x, y, z, _] in security::POSTS.iter().chain(party::POSTS) {
                    if (height - z).abs() < 1. {
                        assert!((x - pos[0]).hypot(y - pos[1]) >= 1., "post at {x}, {y} crowds {pos:?}");
                    }
                }
            }
            let offset = stop.offset();
            let local = walkway::steer(stop, walkway::sub(pos, offset), [0.; 2], 0., 0.,
                100, &mut mark, walkway::INTERIOR_SURVEY, true);
            pos = walkway::add(offset, local);
        }
        assert_eq!(rides, 4, "stalled on {stop:?} at {pos:?}, mark {mark:?}");
    }
}
