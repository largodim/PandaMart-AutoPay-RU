//! PandaMed Platinum. One live injury per dispatch. Only the maker thread
//! samples health, creates personnel or touches entities. Rides own the
//! actual vehicles, seats, boarding and verified arrival at the home.
use super::{
    CREATE_PED, DOES_ENTITY_EXIST, ENTITY_HANDLE, FREEZE_ENTITY_POSITION, GET_ENTITY_COORDS,
    GET_ENTITY_HEALTH, GET_ENTITY_MODEL, GET_INTERIOR_FROM_ENTITY, PED_POOL,
    SET_ENTITY_AS_MISSION_ENTITY, SET_ENTITY_COORDS_NO_OFFSET, TASK_PIN, TASK_UNPIN, THREAD_ID,
    air, call, dist, guards, lottest, mm3, place, rides, staff, unplace,
};
use crate::modaddr::Addr;
use larp_hle::settings::shop as menu;
use std::sync::Mutex;

type Pos = [f32; 3];
type Ped = [u64; 2];
const NONE: Ped = [0; 2];
const MAX_HEALTH: Addr = Addr(0x3c0_a3e0);
const HEAL: Addr = Addr(0x3c1_3be0);
// LAW::_SET_CAN_LAW_ARREST_PED(ped, enabled). Copied long-drill setup only.
const CAN_ARREST: Addr = Addr(0x3e9_01c0);
const DEAD: Addr = Addr(0x4bd_0030);
const IN_ANY: Addr = Addr(0x4bf_5e90);
const CUTSCENE: Addr = Addr(0x4bf_56c0);
const SWITCHING: Addr = Addr(0x445_fe00);
const REQUEST: Addr = Addr(0x446_1060);
const READY: Addr = Addr(0x446_95e0);
const RELEASE: Addr = Addr(0x446_0770);
const MEDIC: &str = "s_m_x_aa_emt_00";
const BACKUP: &str = "s_m_x_aa_privatesecurityhighend_00";
const AIR_RESPONSE_MS: u64 = 30_000;
const ROAD_RESPONSE_MS: u64 = 45_000;
const REARM_MS: u64 = 90_000;
const ROWS: [f32; 3] = [2.1, -2.1, 0.];
const MEDICS: usize = ROWS.len() * 2;
// Leave a full descent for the last pair even on a slower script tick.
const DEPLOY_MS: u64 = 2_000;
const READY_BY_MS: u64 = DEPLOY_MS + 400;
const DESCENT_MS: u64 = 880;
const TEAM_WINDOW_MS: u64 = READY_BY_MS + DESCENT_MS;
// During a five-star replacement pickup, the fifth serial create finished
// 5.17 s after stopping. Release immediately once the last one settles.
// Bound only the roadside wait, leaving 3.5 s for passenger boarding.
const ROAD_TEAM_MS: u64 = 8_000;

#[derive(Clone, Copy)]
struct Site {
    roof: Pos,
    ground: Pos,
    heading: f32,
    start: u64,
    airborne: bool,
}
impl Site {
    // Three pairs, one on either side of the forward, aft and central
    // sections. Leave the centre free for the aircraft or armored pickup.
    fn position(self, index: usize, progress: f32) -> Pos {
        let t = progress.clamp(0., 1.);
        let (sin, cos) = self.heading.sin_cos();
        let side = if index % 2 == 0 { -1. } else { 1. };
        let r = side * if self.airborne { 2.1 + 2.4 * t } else { 3.8 };
        let f = ROWS[index / 2];
        [
            self.ground[0] + r * cos - f * sin,
            self.ground[1] + r * sin + f * cos,
            self.roof[2] + (self.ground[2] + 1. - self.roof[2]) * t,
        ]
    }
}

struct Task {
    ptr: usize,
    holder: [u64; 4],
    owner: u32,
    began: u64,
    index: usize,
    site: Site,
}
#[derive(Default, Clone, Copy)]
struct Medic {
    ped: Ped,
    descent: Option<(Site, u64)>,
    check_weapon: u64,
}
#[derive(Default)]
struct State {
    generation: u64,
    player: Ped,
    previous: Option<i32>,
    cooldown: u64,
    pursuit_since: Option<u64>,
    staging: Option<Ped>,
    active: Option<Incident>,
}
struct Incident {
    since: u64,
    deadline: u64,
    paused_at: Option<u64>,
    seat_grace: bool,
    to: Pos,
    order: Option<bool>,
    air: bool,
    boarded: bool,
    boarded_at: Option<u64>,
    finishing: bool,
    site: Option<Site>,
    next: usize,
    retries: u8,
    task: Option<Task>,
    team: [Medic; MEDICS],
    requested: [u64; 2],
    model: u64,
    scan_at: u64,
    threats: Vec<Ped>,
}
impl Incident {
    fn new(now: u64, to: Pos, air: bool) -> Self {
        Self {
            since: now,
            deadline: now + if air { AIR_RESPONSE_MS } else { ROAD_RESPONSE_MS },
            paused_at: None,
            seat_grace: false,
            to,
            order: Some(air),
            air,
            boarded: false,
            boarded_at: None,
            finishing: false,
            site: None,
            next: 0,
            retries: 0,
            task: None,
            team: [Medic::default(); MEDICS],
            requested: [0; 2],
            model: 0,
            scan_at: 0,
            threats: Vec::new(),
        }
    }
    fn staging_road_team(&self, stopped: u64, now: u64) -> bool {
        !self.air && !self.boarded && !self.finishing
            && now.saturating_sub(stopped) < ROAD_TEAM_MS
            && self.deadline.saturating_sub(now) > 3500
            && (self.next < self.team.len() || self.task.is_some())
    }
    fn settle_spawn(&mut self, index: usize, missing: bool) {
        // Only one task can be outstanding. Retry an empty result once
        // in the same slot, never spawn a second copy of a live medic.
        if missing && self.retries == 0 {
            self.next = index;
            self.retries = 1;
        } else {
            self.retries = 0;
        }
    }
    fn resume(&mut self, now: u64) {
        if let Some(at) = self.paused_at.take() {
            let delta = now.saturating_sub(at);
            self.deadline += delta;
            if let Some(at) = &mut self.boarded_at {
                *at += delta;
            }
        }
    }
    fn seat_requested(&mut self, now: u64) {
        // Allow one pending 3 s seat request to resolve across the cutoff.
        // Retrying a bad seat must not keep the patient protected forever.
        if !self.seat_grace && !self.boarded && !self.finishing && now + 3500 > self.deadline {
            self.deadline = now + 3500;
            self.seat_grace = true;
        }
    }
    fn vehicle_ended(&mut self, now: u64) {
        // Never dispatch another vehicle if a passenger gets out or the
        // trip completes. Only an unsuccessful pickup gets a fallback.
        if self.air && !self.boarded && !self.finishing {
            self.air = false;
            self.deadline = now + ROAD_RESPONSE_MS;
            self.seat_grace = false;
            self.order = Some(false);
            self.site = None;
            menu::status("PandaMed   Landing unavailable. Armored unit en route.");
        } else {
            self.finishing = true;
        }
    }
    fn check_response(&mut self, now: u64, busy: bool) {
        self.resume(now);
        if self.finishing { return; }
        if self.order.is_none() && !busy {
            self.vehicle_ended(now);
        } else if self.boarded {
            // Cover the departure for a few seconds after confirmed boarding.
            self.finishing = now.saturating_sub(*self.boarded_at.get_or_insert(now)) >= 8000;
        } else if now >= self.deadline {
            tracing::warn!("PandaMed: pickup timed out, air {}", self.air);
            self.vehicle_ended(now);
        }
    }
}
static STATE: Mutex<State> = Mutex::new(State {
    generation: 0,
    player: NONE,
    previous: None,
    cooldown: 0,
    pursuit_since: None,
    staging: None,
    active: None,
});

pub(super) fn is_medic(ped: Ped) -> bool {
    staff::protected_by(&STATE, |s| {
        s.active
            .as_ref()
            .is_some_and(|i| i.team.iter().any(|p| p.ped == ped))
    })
}

fn incident<T>(update: impl FnOnce(&mut Incident) -> T) -> Option<T> {
    let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if s.generation != crate::modsave::generation() {
        return None;
    }
    s.active.as_mut().filter(|r| !r.finishing).map(update)
}

pub(super) fn order() -> Option<(bool, Pos)> {
    incident(|i| i.order.take().map(|air| (air, i.to))).flatten()
}
pub(super) fn cancel() {
    incident(|i| i.finishing = true);
}

pub(super) unsafe fn interrupts(image: usize) -> bool {
    unsafe {
        image + CUTSCENE == 0
            || image + SWITCHING == 0
            || call(image + CUTSCENE, &[])[0] & 255 != 0
            || call(image + SWITCHING, &[])[0] & 255 != 0
    }
}

pub(super) fn awaiting_road() -> bool {
    incident(|i| !i.air && !i.boarded).unwrap_or(false)
}
pub(super) fn awaiting_air() -> bool {
    incident(|i| i.air && !i.boarded).unwrap_or(false)
}
pub(super) fn staging_road_team(stopped: u64, now: u64) -> bool {
    incident(|i| i.staging_road_team(stopped, now)).unwrap_or(false)
}
pub(super) fn seating(now: u64) {
    incident(|i| i.seat_requested(now));
}
pub(super) fn onboard() {
    incident(|i| {
        if !i.boarded {
            tracing::info!("PandaMed: passenger confirmed, air {}", i.air);
        }
        i.boarded = true;
    });
}

pub(super) fn road_site(pos: Pos, heading: f32) {
    incident(|i| {
        if !i.air && i.site.is_none() {
            i.site = Some(Site {
                roof: pos,
                ground: [pos[0], pos[1], pos[2] - 0.6],
                heading,
                start: i.since,
                airborne: false,
            });
        }
    });
}

/// Hold the aircraft briefly above the verified landing area while the
/// detail descends. Never keep the player waiting on a failed spawn.
pub(super) fn deploy(pos: Pos, ground: Pos, heading: f32, now: u64) -> bool {
    incident(|i| {
        if !i.air || i.boarded {
            return false;
        }
        let site = i.site.get_or_insert(Site {
            roof: pos,
            ground,
            heading,
            start: now,
            airborne: true,
        });
        now.saturating_sub(site.start) < TEAM_WINDOW_MS
            && (i.next < i.team.len()
                || i.task.is_some()
                || i.team.iter().any(|p| p.descent.is_some()))
    })
    .unwrap_or(false)
}

fn critical(then: Option<i32>, health: i32, max: i32) -> bool {
    (1..=10000).contains(&max)
        && (1..=max).contains(&health)
        && health * 100 <= max * 35
        && then.is_some_and(|v| v > health)
}

fn team_member(ped: Ped, me: Ped, model: u64) -> bool {
    ped != NONE && ped != me && (model == mm3(MEDIC) || model == mm3(BACKUP))
}

unsafe fn ours(image: usize, ped: Ped, me: Ped, model: u64) -> bool {
    unsafe {
        team_member(ped, me, model)
            && call(image + DOES_ENTITY_EXIST, &ped)[0] & 255 != 0
            && call(image + GET_ENTITY_MODEL, &ped)[0] == model
            && call(image + guards::IS_PLAYER, &ped)[0] & 255 == 0
    }
}

/// A pending create must always be polled on its owner, including during
/// teardown. A new script thread cannot safely touch an old task pointer.
unsafe fn units(image: usize, native: usize, me: Ped, pos: Pos, now: u64, i: &mut Incident) {
    unsafe {
        let thread = call(image + THREAD_ID, &[])[0] as u32;
        if let Some(t) = &mut i.task {
            if t.owner != thread {
                i.task = None;
                i.finishing = true;
            } else if let Some((ped, _)) = lottest::poll(image, t.ptr, &mut t.holder, t.began, now)
            {
                let idx = t.index;
                let site = t.site;
                i.task = None;
                i.settle_spawn(idx, ped == NONE);
                if ours(image, ped, me, i.model) {
                    call(
                        image + SET_ENTITY_AS_MISSION_ENTITY,
                        &[ped[0], ped[1], 1, 1],
                    );
                    guards::equip_medic(image, ped);
                    // A delayed task still belongs to its original aircraft,
                    // even if the rescue has switched to a road pickup.
                    let descent = site.airborne.then(|| {
                        let began = if now.saturating_sub(site.start) < READY_BY_MS {
                            now
                        } else {
                            now.saturating_sub(DESCENT_MS)
                        };
                        (site, began)
                    });
                    if descent.is_some() {
                        call(image + FREEZE_ENTITY_POSITION, &[ped[0], ped[1], 1]);
                    }
                    i.team[idx] = Medic { ped, descent, check_weapon: now + 2500 };
                    tracing::info!(
                        "PandaMed: medic {} deployed, air {}",
                        idx + 1,
                        descent.is_some()
                    );
                }
            } else if now.saturating_sub(t.began) > 31_000 {
                // poll handles ordinary timeouts at 30s. An unreadable
                // task must not retain the incident and model forever.
                tracing::warn!("PandaMed: medic task unavailable");
                i.task = None;
                i.finishing = true;
            }
        }
        // Prefer the title's EMT uniform. Stream the proven fallback in
        // parallel so a slow costume cannot stall a short hover. Once the
        // first unit is dispatched, keep its exact model for handle checks.
        if i.site.is_some() && !i.finishing && !i.boarded && i.model == 0 {
            for model in i.requested {
                if model != 0 && call(image + READY, &[model])[0] & 255 != 0 {
                    i.model = model;
                    tracing::info!("PandaMed: response team model {model:016x}");
                    break;
                }
            }
        }
        if let Some(site) = i.site
            && !i.finishing
            && !i.boarded
            && image + guards::IS_PLAYER != 0
            && i.next < i.team.len()
            && i.task.is_none()
            && (!site.airborne || now.saturating_sub(site.start) < DEPLOY_MS)
            && super::spawn_allowed(image)
            && i.model != 0
        {
            let index = i.next;
            let at = site.position(index, if site.airborne { 0. } else { 1. });
            if let Some((ptr, holder)) =
                air::start_driver(image, native, i.model, at, site.heading.to_degrees())
            {
                i.next += 1;
                i.task = Some(Task {
                    ptr,
                    holder,
                    began: now,
                    index,
                    site,
                    owner: thread,
                });
            }
        }
        // The detail stays behind for eight seconds. Cover the original
        // scene only, never pick up new fights under a departing aircraft.
        let scan = now >= i.scan_at && !i.finishing
            && (!i.boarded || !i.threats.is_empty())
            && i.team.iter().any(|p| p.ped != NONE);
        if scan {
            i.scan_at = now + 300;
            let origin = if i.boarded { i.site.map_or(pos, |s| s.ground) } else { pos };
            let team = i.team.map(|p| p.ped);
            let prior = i.boarded.then_some(i.threats.as_slice());
            i.threats = guards::attackers(image, me, origin, &team, prior);
        }
        for (idx, m) in i.team.iter_mut().enumerate() {
            let [a, b] = m.ped;
            if !ours(image, m.ped, me, i.model) {
                *m = Medic::default();
                continue;
            }
            if let Some((site, start)) = m.descent {
                let t = now.saturating_sub(start) as f32 / DESCENT_MS as f32;
                let end = t >= 1. || i.finishing || !i.air;
                let q = place(site.position(idx, if end { 1. } else { t }));
                call(
                    image + SET_ENTITY_COORDS_NO_OFFSET,
                    &[a, b, q[0], q[1], 0, 0, 0, 0],
                );
                if !end {
                    continue;
                }
                call(image + FREEZE_ENTITY_POSITION, &[a, b, 0]);
                m.descent = None;
            }
            if i.finishing {
                guards::remove_medic(image, m.ped);
                *m = Medic::default();
            } else {
                if m.check_weapon != 0 && now >= m.check_weapon {
                    guards::check_medic_weapon(image, m.ped);
                    m.check_weapon = 0;
                }
                if scan && !i.threats.is_empty() {
                    guards::cover(image, m.ped, &i.threats, idx);
                }
            }
        }
    }
}

#[derive(PartialEq, Debug)]
enum Drill {
    Idle,
    Wait,
    Injure,
}

fn drill_phase(t: u64, start: u64, required: Option<i32>, stars: i32) -> Drill {
    let Some(minimum) = required else {
        return if (start..start + 5000).contains(&t) { Drill::Injure } else { Drill::Idle };
    };
    // Wait for the observed threshold, independent of the requested ceiling.
    if !(20_000..360_000).contains(&t) {
        Drill::Idle
    } else if t >= start && (minimum..=6).contains(&stars) {
        Drill::Injure
    } else {
        Drill::Wait
    }
}

// Require repeated readings so a single transition cannot launch an injury
// before the independent wanted-level observer samples the new pursuit.
fn sustained_pursuit(since: &mut Option<u64>, t: u64, stars: i32, minimum: i32) -> bool {
    if !(minimum..=6).contains(&stars) {
        *since = None;
        return false;
    }
    t.saturating_sub(*since.get_or_insert(t)) >= 500
}

/// Offline regression only. Fire once on the disposable test profile.
fn drill_phase_now(since: &mut Option<u64>, stars: impl FnOnce() -> i32) -> Drill {
    use std::sync::{
        LazyLock,
        atomic::{AtomicBool, Ordering},
    };
    static AT: LazyLock<Option<u64>> = LazyLock::new(|| {
        if std::env::var("LARP_TEST_DND").as_deref() != Ok("1") {
            return None;
        }
        let start = std::env::var("LARP_MED_TEST_AT")
            .ok()?
            .parse::<u64>()
            .ok()?;
        (15..=240).contains(&start).then_some(start * 1000)
    });
    static PURSUIT: LazyLock<Option<i32>> = LazyLock::new(|| {
        use super::switch;
        if switch("LARP_BRIBES_WANTED").as_deref() != Some("6@w22")
            || !switch("LARP_INPUT_LIVE").is_some_and(|s| {
                std::path::Path::new(&s).is_absolute()
                    && s.contains(r"\vodka-test\vk-services-pandamed-")
                    && s.ends_with(r"\live.txt")
            })
        {
            return None;
        }
        if switch("LARP_MED_WAIT_SIX").as_deref() == Some("1") {
            Some(6)
        } else if long_road_drill() && switch("LARP_MED_WAIT_FIVE").as_deref() == Some("1") {
            Some(5)
        } else {
            None
        }
    });
    static DONE: AtomicBool = AtomicBool::new(false);
    let Some(start) = *AT else { return Drill::Idle };
    if DONE.load(Ordering::Acquire) { return Drill::Idle; }
    let Some(t) = menu::world_ms() else { return Drill::Idle };
    let required = match (start, *PURSUIT) {
        (30_000, Some(6)) => Some(6),
        (55_000, Some(5)) => Some(5),
        _ => None,
    };
    let level = if required.is_some() { stars() } else { 0 };
    let phase = drill_phase(t, start, required, level);
    if let Some(minimum) = required {
        if !sustained_pursuit(since, t, level, minimum) && phase == Drill::Injure {
            return Drill::Wait;
        }
    }
    if phase == Drill::Injure && DONE.swap(true, Ordering::AcqRel) {
        return Drill::Idle;
    }
    phase
}

fn long_road_drill() -> bool {
    use std::sync::LazyLock;
    static LONG: LazyLock<bool> = LazyLock::new(|| {
        super::switch("LARP_MED_LONG_ROAD").as_deref() == Some("1")
            && super::switch("LARP_SHOP_GOTO").as_deref() == Some("-1131.74,209.45,3.01,1.76@w12")
    });
    *LONG
}

// Called only after drill_phase_now verified the private path, DND, and
// exact pursuit schedule. Don't suppress police, change the wanted score,
// or keep setup protection once dispatch begins.
unsafe fn stage_arrest(image: usize, state: &mut State, patient: Option<Ped>) {
    if state.staging == patient { return; }
    let setter = image + CAN_ARREST;
    if setter == 0 { return; }
    unsafe {
        if let Some(old) = state.staging.take()
            && image + DOES_ENTITY_EXIST != 0
            && call(image + DOES_ENTITY_EXIST, &old)[0] & 255 != 0
        {
            call(setter, &[old[0], old[1], 1]);
            tracing::info!("PandaMed drill: arrest restored");
        }
        if let Some(ped) = patient {
            call(setter, &[ped[0], ped[1], 0]);
            state.staging = Some(ped);
            tracing::info!("PandaMed drill: holding arrest during setup");
        }
    }
}

/// Once per maker tick, before rides consume this frame's order.
pub(super) unsafe fn tick(image: usize, native: usize, me: Ped, now: u64) {
    let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let generation = crate::modsave::generation();
    if s.staging.is_some() && (s.generation != generation || s.player != me
        || !crate::shop::med::owned() || !crate::modsave::ready()
        || menu::world_ms().is_none_or(|t| t >= 360_000))
    {
        unsafe { stage_arrest(image, &mut s, None) };
    }
    if s.generation != generation {
        *s = State {
            generation,
            ..State::default()
        };
    }
    if s.active.is_none() && !crate::shop::med::owned() {
        return;
    }
    if !crate::modsave::ready() || crate::shopclock::standing() || me == NONE {
        if let Some(i) = &mut s.active { i.paused_at.get_or_insert(now); }
        return;
    }
    unsafe {
        if [
            GET_ENTITY_HEALTH,
            MAX_HEALTH,
            HEAL,
            DEAD,
            IN_ANY,
            CUTSCENE,
            SWITCHING,
            REQUEST,
            READY,
            RELEASE,
            THREAD_ID,
            CREATE_PED,
            SET_ENTITY_AS_MISSION_ENTITY,
            SET_ENTITY_COORDS_NO_OFFSET,
            FREEZE_ENTITY_POSITION,
            TASK_PIN,
            TASK_UNPIN,
            GET_ENTITY_COORDS,
            DOES_ENTITY_EXIST,
            GET_ENTITY_MODEL,
            super::IS_MODEL_IN_CDIMAGE,
            guards::IS_MODEL_A_PED,
            GET_INTERIOR_FROM_ENTITY,
            PED_POOL,
            ENTITY_HANDLE,
        ]
        .iter()
        .any(|a| image + *a == 0)
        {
            return;
        }
        if interrupts(image) {
            s.previous = None;
            if let Some(i) = &mut s.active { i.paused_at.get_or_insert(now); }
            return;
        }
        let mut health = call(image + GET_ENTITY_HEALTH, &me)[0] as i32;
        let drill = if s.active.is_none() && s.previous.is_some() && s.player == me && health > 0 {
            drill_phase_now(&mut s.pursuit_since, || {
                let query = image + super::bribes::GET_WANTED;
                if query == 0 { 0 } else { call(query, &me)[0] as i32 }
            })
        } else {
            Drill::Idle
        };
        if drill == Drill::Wait && long_road_drill() {
            stage_arrest(image, &mut s, Some(me));
        } else if s.staging.is_some() {
            stage_arrest(image, &mut s, None);
        }
        if drill == Drill::Wait {
            // Protect only the copied patient during setup. At dispatch,
            // normal damage and medical coverage take over.
            let max = call(image + MAX_HEALTH, &[me[0], me[1], 0])[0] as i32;
            if (10..=10000).contains(&max) && health < max {
                call(image + HEAL, &[me[0], me[1], max as u64, 0, 0, 0, 0]);
                health = call(image + GET_ENTITY_HEALTH, &me)[0] as i32;
            }
            s.previous = Some(health);
            return;
        }
        let mut ground_drill = false;
        if drill == Drill::Injure {
            let max = call(image + MAX_HEALTH, &[me[0], me[1], 0])[0] as i32;
            if (10..=10000).contains(&max)
                && health > max / 3
                && !rides::busy()
                && crate::shop::med::destination().is_some()
            {
                call(image + HEAL, &[me[0], me[1], (max / 3) as u64, 0, 0, 0, 0]);
                health = call(image + GET_ENTITY_HEALTH, &me)[0] as i32;
                // Isolate the loaded truck from air dispatch on the long test.
                // The actual road search, driving and exit remain untouched.
                ground_drill = s.pursuit_since.is_some() && long_road_drill();
                if ground_drill {
                    tracing::info!("PandaMed drill: long road dispatch, pursuit confirmed for 500 ms");
                }
                tracing::info!("PandaMed drill: patient now {health}/{max}");
            }
        }
        let dead = health <= 0 || call(image + DEAD, &[me[0], me[1], 1])[0] & 255 != 0;
        let changed = s.player != me;
        s.player = me;
        let before = if changed || dead {
            s.previous = None;
            None
        } else {
            s.previous.replace(health)
        };
        if s.active.is_none() && (dead || now < s.cooldown || !before.is_some_and(|v| v > health)) {
            return;
        }
        let max = call(image + MAX_HEALTH, &[me[0], me[1], 0])[0] as i32;
        let pos = unplace(&call(image + GET_ENTITY_COORDS, &[me[0], me[1], 1]));
        if s.active.is_none() {
            if !critical(before, health, max)
                || rides::busy()
                || !super::spawn_allowed(image)
                || call(image + IN_ANY, &[me[0], me[1], 0, 0, 0])[0] & 255 != 0
            {
                return;
            }
            let Some((_, name, [x, y, z, _])) = crate::shop::med::destination() else {
                return;
            };
            let to = [x, y, z];
            let air = !ground_drill
                && call(image + GET_INTERIOR_FROM_ENTITY, &me)[0] as u32 == 0
                && dist(pos, to) >= 100.;
            let mut response = Incident::new(now, to, air);
            for (slot, name) in response.requested.iter_mut().zip([MEDIC, BACKUP]) {
                let model = mm3(name);
                if call(image + super::IS_MODEL_IN_CDIMAGE, &[model])[0] & 255 != 0
                    && call(image + guards::IS_MODEL_A_PED, &[model])[0] & 255 != 0
                {
                    call(image + REQUEST, &[model]);
                    *slot = model;
                }
            }
            s.active = Some(response);
            s.cooldown = now + REARM_MS;
            tracing::info!("PandaMed: critical {health}/{max}, extracting to {name}, air {air}");
        }
        let i = s.active.as_mut().unwrap();
        let elapsed = now.saturating_sub(i.since);
        i.finishing |= changed || dead || !crate::shop::med::owned();
        i.check_response(now, rides::busy());
        // Stabilize only a living patient while extraction is underway,
        // never revive the dead or change the player's invulnerability.
        if !i.finishing && (1..=10000).contains(&max) {
            let floor = if i.boarded || i.team.iter().any(|m| m.ped != NONE && m.descent.is_none())
            {
                max
            } else {
                max * 2 / 3
            };
            if health < floor {
                call(image + HEAL, &[me[0], me[1], floor as u64, 0, 0, 0, 0]);
            }
        }
        units(image, native, me, pos, now, i);
        if i.finishing && i.task.is_none() {
            for model in i.requested {
                if model != 0 {
                    call(image + RELEASE, &[model]);
                }
            }
            tracing::info!(
                "PandaMed: response ended after {elapsed} ms, boarded {}",
                i.boarded
            );
            s.active = None;
        }
    }
}

/// Finish treatment once at discharge, including damage taken while getting
/// out of the vehicle. Read back actual health. No continuing protection.
pub(super) unsafe fn handoff_health(image: usize, me: Ped) {
    if image + GET_ENTITY_HEALTH != 0 && image + MAX_HEALTH != 0 {
        unsafe {
            transit_aid(image, me);
            let hp = call(image + GET_ENTITY_HEALTH, &me)[0] as i32;
            let max = call(image + MAX_HEALTH, &[me[0], me[1], 0])[0] as i32;
            tracing::info!("PandaMed: discharged at {hp}/{max} health");
        }
    }
}

/// Only for the living patient in transit or on verified discharge.
/// The field team can stand down independently.
pub(super) unsafe fn transit_aid(image: usize, me: Ped) {
    if image + GET_ENTITY_HEALTH == 0 || image + MAX_HEALTH == 0 || image + HEAL == 0 { return; }
    unsafe {
        let hp = call(image + GET_ENTITY_HEALTH, &me)[0] as i32;
        let max = call(image + MAX_HEALTH, &[me[0], me[1], 0])[0] as i32;
        if (1..=10000).contains(&max) && (1..max).contains(&hp) {
            call(image + HEAL, &[me[0], me[1], max as u64, 0, 0, 0, 0]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_single_six_star_sample_does_not_arm_the_long_ride() {
        let mut since = None;
        assert!(!sustained_pursuit(&mut since, 80_000, 6, 6));
        assert!(!sustained_pursuit(&mut since, 80_499, 6, 6));
        assert!(!sustained_pursuit(&mut since, 80_500, 5, 6));
        assert!(!sustained_pursuit(&mut since, 80_520, 6, 6));
        assert!(sustained_pursuit(&mut since, 81_020, 6, 6));
    }
    #[test]
    fn long_road_five_star_setup_requires_a_sustained_pursuit_and_time_to_populate() {
        let mut since = None;
        assert!(!sustained_pursuit(&mut since, 53_000, 5, 5));
        assert!(!sustained_pursuit(&mut since, 53_400, 4, 5));
        assert!(!sustained_pursuit(&mut since, 54_500, 6, 5));
        assert!(sustained_pursuit(&mut since, 55_000, 5, 5));
        assert_eq!(drill_phase(54_999, 55_000, Some(5), 6), Drill::Wait);
        assert_eq!(drill_phase(55_000, 55_000, Some(5), 4), Drill::Wait);
        assert_eq!(drill_phase(55_000, 55_000, Some(5), 5), Drill::Injure);
        assert_eq!(drill_phase(55_000, 55_000, Some(5), 6), Drill::Injure);
    }
    #[test]
    fn pursuit_setup_requires_observed_six_and_expires_without_a_forced_injury() {
        for t in [20_000, 29_999, 30_000, 240_000, 359_999] {
            for stars in [0, 4, 5, 7] {
                assert_eq!(drill_phase(t, 30_000, Some(6), stars), Drill::Wait);
            }
        }
        assert_eq!(drill_phase(29_999, 30_000, Some(6), 6), Drill::Wait);
        assert_eq!(drill_phase(300_000, 30_000, Some(6), 6), Drill::Injure);
        assert_eq!(drill_phase(360_000, 30_000, Some(6), 6), Drill::Idle);
        assert_eq!(drill_phase(15_000, 30_000, Some(6), 5), Drill::Idle);
        assert_eq!(drill_phase(30_000, 30_000, None, 0), Drill::Injure);
        assert_eq!(drill_phase(35_000, 30_000, None, 6), Drill::Idle);
    }
    #[test]
    fn team_uses_indexed_emt_and_a_distinct_backup() {
        assert_eq!(mm3(MEDIC), 0x9039_78ed_51a7_b94a);
        assert_eq!(mm3(BACKUP), 0x338c_29cb_996d_7d58);
    }
    #[test]
    fn response_protection_is_only_for_our_non_player_crew() {
        let me = [7, 19];
        let medic = [8, 19];
        for model in [mm3(MEDIC), mm3(BACKUP)] {
            assert!(team_member(medic, me, model));
            assert!(!team_member(me, me, model));
            assert!(!team_member(NONE, me, model));
        }
        assert!(!team_member(medic, me, 0));
        assert!(!team_member(medic, me, 0x6b13_b6b4_3f95_9856));
    }
    #[test]
    fn critical_requires_fresh_damage_to_a_living_patient() {
        assert!(critical(Some(92), 62, 178));
        for (a, b, m) in [
            (92, 63, 178),
            (62, 62, 178),
            (50, 60, 178),
            (67, 0, 178),
            (60, 30, 0),
        ] {
            assert!(!critical(Some(a), b, m));
        }
        assert!(!critical(None, 60, 178));
    }
    #[test]
    fn blocked_air_tries_road_once_and_never_after_boarding() {
        let mut i = Incident::new(0, [22., 33., 4.], true);
        i.order.take();
        i.vehicle_ended(500);
        assert_eq!(i.order.take(), Some(false));
        i.vehicle_ended(1300);
        assert!(i.finishing && i.order.is_none());
        let mut i = Incident::new(0, [22., 33., 4.], true);
        i.boarded = true;
        i.order.take();
        i.vehicle_ended(2000);
        assert!(i.finishing && i.order.is_none());
    }
    #[test]
    fn failed_landing_leaves_time_for_a_full_armored_response() {
        let mut i = Incident::new(0, [22., 33., 4.], true);
        assert_eq!(i.order.take(), Some(true));
        i.check_response(4950, false);
        assert_eq!(i.order.take(), Some(false));
        i.check_response(30_107, true);
        assert!(!i.finishing && !i.air && !i.boarded);
        i.check_response(4950 + ROAD_RESPONSE_MS, true);
        assert!(i.finishing && i.order.is_none());
    }
    #[test]
    fn late_seat_attempt_has_one_bounded_grace_period_and_departure_cover() {
        let mut i = Incident::new(0, [22., 33., 4.], false);
        i.order.take();
        i.seat_requested(12_000);
        assert!(!i.seat_grace);
        i.paused_at = Some(30_000);
        i.check_response(50_000, true);
        assert_eq!(i.deadline, ROAD_RESPONSE_MS + 20_000);
        i.seat_requested(i.deadline - 100);
        let limit = i.deadline;
        assert_eq!(limit, ROAD_RESPONSE_MS + 23_400);
        i.seat_requested(limit - 100);
        assert_eq!(i.deadline, limit);
        i.check_response(limit - 1, true);
        assert!(!i.finishing);
        i.boarded = true;
        i.check_response(limit, true);
        i.check_response(limit + 7999, true);
        assert!(!i.finishing);
        i.check_response(limit + 8000, true);
        assert!(i.finishing && i.order.is_none());
    }
    #[test]
    fn a_timed_out_air_response_falls_back_but_cancellation_never_does() {
        let mut i = Incident::new(0, [22., 33., 4.], true);
        i.order.take();
        i.check_response(AIR_RESPONSE_MS, true);
        assert_eq!(i.order.take(), Some(false));
        i.check_response(AIR_RESPONSE_MS + ROAD_RESPONSE_MS, true);
        assert!(i.finishing && i.order.is_none());
        let mut i = Incident::new(0, [22., 33., 4.], true);
        i.order.take();
        i.finishing = true;
        i.check_response(AIR_RESPONSE_MS, false);
        assert!(i.finishing && i.order.is_none());
    }
    #[test]
    fn late_ground_team_can_finish_on_a_replacement_truck() {
        let mut i = Incident::new(0, [0.; 3], false);
        // Little Cuba 071943-115. The old window ended at 27.31 s,
        // before the fifth completion and the sixth dispatch.
        i.next = 4;
        assert!(i.staging_road_team(23_030, 27_607));
        i.next = 5;
        assert!(i.staging_road_team(23_030, 28_202));
        i.next = MEDICS;
        assert!(!i.staging_road_team(23_030, 29_300));
        i.next = 5;
        assert!(!i.staging_road_team(23_030, 31_031));
        assert!(!i.staging_road_team(38_000, 41_500));
    }

    #[test]
    fn road_team_wait_is_bounded_and_an_empty_result_retries_only_once() {
        let mut i = Incident::new(0, [0.; 3], false);
        i.next = MEDICS;
        i.settle_spawn(MEDICS - 1, true);
        assert!(i.staging_road_team(1000, 2500));
        assert!(i.staging_road_team(1000, 1000 + TEAM_WINDOW_MS + 370));
        assert!(!i.staging_road_team(1000, 1000 + ROAD_TEAM_MS));
        assert!(!i.staging_road_team(ROAD_RESPONSE_MS - 3000, ROAD_RESPONSE_MS - 1500));
        i.next += 1;
        i.settle_spawn(MEDICS - 1, true);
        assert_eq!(i.next, MEDICS);
        assert!(!i.staging_road_team(1000, 2500));
    }
    #[test]
    fn armored_team_stays_on_flanks_in_every_direction() {
        for octant in 0..8 {
            let heading = octant as f32 * std::f32::consts::FRAC_PI_4;
            let (sin, cos) = heading.sin_cos();
            let site = Site {
                roof: [7., 12., 2.6],
                ground: [7., 12., 2.],
                heading,
                start: 0,
                airborne: false,
            };
            for n in 0..MEDICS {
                let [x, y, z] = site.position(n, 1.);
                for other in 0..n {
                    assert!(dist([x, y, z], site.position(other, 1.)) > 1.9);
                }
                let lateral = (x - 7.) * cos + (y - 12.) * sin;
                assert!((lateral.abs() - 3.8).abs() < 0.001);
                assert_eq!(lateral.is_sign_positive(), n % 2 == 1);
                assert_eq!(z, 3.);
            }
        }
    }
    #[test]
    fn medics_descend_from_rotated_aircraft_and_leave_the_pad_open() {
        let s = Site {
            roof: [0., 0., 9.],
            ground: [0.; 3],
            heading: 1.0,
            start: 0,
            airborne: true,
        };
        let i = Incident::new(0, [0.; 3], true);
        assert_eq!(i.team.len(), 6);
        for n in 0..MEDICS {
            let end = s.position(n, 1.);
            assert_eq!(end[2], 1.);
            assert!(dist(end, [0., 0., 1.]) > 4.);
            assert!(s.position(n, 0.)[2] > s.position(n, 0.5)[2]);
            for other in 0..n {
                for t in [0., 0.5, 1.] {
                    assert!(dist(s.position(n, t), s.position(other, t)) > 1.9);
                }
            }
        }
    }
}
