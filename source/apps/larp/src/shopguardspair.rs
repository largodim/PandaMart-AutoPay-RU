//! Private PandaMed drill. Never changes the live response or selects its targets.
use super::super::{GET_ENTITY_MODEL, Maker, air, lottest};
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

type Ped = [u64; 2];
type Pending = (usize, [u64; 4]);
const NONE: Ped = [0; 2];
const APRON: [f32; 3] = [-2567.73, -118.84, 4.29];
const MODEL: &str = "g_m_m_guardia_00";
// Same streaming handlers as air::start_driver's caller in shopair.rs.
const REQUEST: Addr = Addr(0x446_1060);
const READY: Addr = Addr(0x446_95e0);
const RELEASE: Addr = Addr(0x446_0770);
static WATCH: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
pub(super) struct Drill {
    owner: Ped,
    generation: u64,
    thread: u32,
    requested: bool,
    began: Option<u64>,
    pending: [Option<Pending>; 2],
    actors: [Ped; 2],
    ordered: bool,
    down: [bool; 2],
    failed: bool,
    done: bool,
}

// Observe the real rescue scan. Do not assign combat, claim the kill or
// take the guards lock here (the rescue already holds its incident lock).
pub(super) unsafe fn observe(image: usize, me: Ped, targets: &[Ped], team: &[Ped]) {
    if !WATCH.load(Ordering::Relaxed) {
        return;
    }
    // SAFETY: called from attackers on the maker thread.
    unsafe {
        tracing::info!("PandaMed pair: scanner {targets:x?}");
        for &p in team {
            if !exists(image, p) || yes(call(image + DEAD_OR_DYING, &[p[0], p[1], 1])) {
                continue;
            }
            let model = call(image + GET_ENTITY_MODEL, &p)[0];
            if model != mm3("s_m_x_aa_emt_00") && model != mm3("s_m_x_aa_privatesecurityhighend_00") {
                continue;
            }
            if yes(call(image + IN_COMBAT, &[p[0], p[1], me[0], me[1]])) {
                tracing::warn!("PandaMed pair: failed medic attacking patient");
            }
            for &h in targets {
                if yes(call(image + IN_COMBAT, &[p[0], p[1], h[0], h[1]])) {
                    tracing::info!("PandaMed pair: medic {p:x?} fighting {h:x?}");
                }
            }
        }
    }
}

impl Drill {
    fn fail(&mut self, reason: &str) {
        if !self.failed {
            tracing::warn!("PandaMed pair: failed {reason}");
        }
        self.failed = true;
        WATCH.store(false, Ordering::Relaxed);
    }

    // SAFETY: called only on the maker thread from guards::maker_tick.
    pub(super) unsafe fn step(
        &mut self,
        image: usize,
        maker: Maker,
        me: Ped,
        pos: [f32; 3],
        now: u64,
        safe: bool,
    ) {
        if self.done {
            return;
        }
        let world = menu::world_ms().unwrap_or_default();
        let key = mm3(MODEL);
        // SAFETY: the parent has a live player and maker. Guard all extra
        // handlers, track the creating thread and never follow stale handles.
        unsafe {
            if !self.requested {
                if world < 24_000 || (!safe && world < 30_000) {
                    return;
                }
                if world >= 30_000
                    || !safe
                    || !(dist(pos, APRON) < 4.0)
                    || switch("LARP_TEST_DND").as_deref() != Some("1")
                    || switch("LARP_MED_TEST_AT").as_deref() != Some("30")
                    || switch("LARP_GUARDS_HOSTILE").as_deref() != Some("g_m_m_guardia_00@w30")
                    || !switch("LARP_INPUT_LIVE").is_some_and(|s| {
                        std::path::Path::new(&s).is_absolute() && s.contains(r"\vodka-test\vk-services-pandamed-")
                            && s.ends_with(r"\live.txt")
                    })
                    || !crate::shop::med::owned()
                    || [
                        REQUEST,
                        READY,
                        RELEASE,
                        GET_ENTITY_MODEL,
                        IS_MODEL_IN_CDIMAGE,
                        IS_MODEL_A_PED,
                        CREATE_PED,
                        TASK_PIN,
                        TASK_UNPIN,
                        DOES_EXIST,
                        GET_COORDS,
                        MISSION_ENTITY,
                        DELETE_PED,
                        SET_REL,
                        COMBAT_ATTR,
                        GIVE_LOADOUT,
                        COMBAT_PED,
                        IN_COMBAT,
                        DEAD_OR_DYING,
                        WANTED,
                    ]
                    .iter()
                    .any(|a| image + *a == 0)
                    || !yes(call(image + IS_MODEL_IN_CDIMAGE, &[key]))
                    || !yes(call(image + IS_MODEL_A_PED, &[key]))
                {
                    self.fail("preflight");
                    self.done = true;
                    return;
                }
                self.owner = me;
                self.thread = maker.thread;
                self.generation = crate::modsave::generation();
                call(image + REQUEST, &[key]);
                self.requested = true;
            }
            if self.generation != crate::modsave::generation() || self.thread != maker.thread {
                // Reject the run. Never unpin an old program's task or delete a
                // possible replacement in a newly loaded world.
                self.fail("world or maker changed, discard disposable session");
                self.done = true;
                return;
            }
            // The helicopter climbs vertically while the team covers
            // the apron. Still require every down to be within 35 m.
            let horizontal = (pos[0] - APRON[0]).hypot(pos[1] - APRON[1]);
            let height = pos[2] - APRON[2];
            let ceiling = if self.ordered && vehicle_of(image, me).is_some() { 95. } else { 30. };
            let wanted = call(image + WANTED, &me)[0] as i32;
            // The stock build reported a ceiling of six but assigned five.
            // Exercise both attackers even on that build. The external drill
            // checks the actual six-star requirement independently.
            let pressure = switch("LARP_BRIBES_WANTED").as_deref() == Some("6@w22");
            let level_ok = if pressure { matches!(wanted, 5 | 6) } else { wanted == 0 };
            if !safe || self.owner != me || !(horizontal < 30.)
                || !(-4.0..ceiling).contains(&height)
                || !crate::shop::med::owned() || !level_ok
            {
                if !self.failed {
                    tracing::warn!("PandaMed pair: scene safe {safe} distance {horizontal:.1} height {height:.1} wanted {wanted} pressure {pressure}");
                }
                self.fail("scene changed");
            }
            if self.began.is_none() && !self.failed {
                if world < 30_000 {
                    return;
                }
                if world >= 31_000
                    || vehicle_of(image, me).is_some()
                    || !(dist(pos, APRON) < 4.0)
                    || !yes(call(image + READY, &[key]))
                    || !script_pool(image).is_some_and(|(used, cap)| {
                        used >= 0 && i64::from(used) + 2 + i64::from(RESERVE_FOR_GAME) <= i64::from(cap)
                    })
                {
                    self.fail("not ready for two creates");
                } else {
                    self.began = Some(now);
                    // North and north-west, well clear of the east pickup pad.
                    for (index, (dx, dy)) in [(0., 12.), (-7., 10.)].into_iter().enumerate() {
                        let at = [pos[0] + dx, pos[1] + dy, pos[2]];
                        let Some(task) = air::start_driver(image, maker.native, key, at, 180.) else {
                            self.fail("create refused");
                            break;
                        };
                        self.pending[index] = Some(task);
                    }
                }
            }
            let began = self.began.unwrap_or(now);
            if now.saturating_sub(began) >= 20_000 {
                self.fail("combat timeout");
            }
            for n in 0..2 {
                if let Some((task, holder)) = &mut self.pending[n] {
                    // Drain even after partial creation or cancellation.
                    if let Some((h, _)) = lottest::poll(image, *task, holder, began, now) {
                        self.pending[n] = None;
                        if h == me
                            || h == self.owner
                            || !exists(image, h)
                            || self.actors.contains(&h)
                            || call(image + GET_ENTITY_MODEL, &h)[0] != key
                        {
                            self.fail("missing, duplicate or invalid actor");
                            continue;
                        }
                        self.actors[n] = h;
                        call(image + MISSION_ENTITY, &[h[0], h[1], 1, 1]);
                    } else if now.saturating_sub(began) > 31_000 {
                        self.pending[n] = None;
                        self.fail("unreadable task, discard disposable session");
                    }
                }
                let h = self.actors[n];
                if h == NONE {
                    continue;
                }
                if h == me || !exists(image, h) || call(image + GET_ENTITY_MODEL, &h)[0] != key {
                    self.actors[n] = NONE;
                    self.fail("lost actor");
                    continue;
                }
                if !self.failed && !self.down[n] && yes(call(image + DEAD_OR_DYING, &[h[0], h[1], 1])) {
                    if !self.ordered || !(dist(coords(image, h), APRON) < 35.) {
                        self.fail("early or distant down");
                    } else {
                        self.down[n] = true;
                        tracing::info!("PandaMed pair: down {h:x?}");
                    }
                }
            }
            if !self.failed && !self.ordered && !self.actors.contains(&NONE) {
                let [a, b] = self.actors;
                let pa = coords(image, a);
                let pb = coords(image, b);
                if !(dist(pa, pb) >= 5. && dist(pa, APRON) < 20. && dist(pb, APRON) < 20.) {
                    self.fail("bad spawn separation");
                } else {
                    tracing::info!("PandaMed pair: made {a:x?} {b:x?} at {pa:?} {pb:?}");
                    for [x, y] in self.actors {
                        call(image + SET_REL, &[x, y, u64::from(REL_PLAYER_ENEMY)]);
                        call(image + COMBAT_ATTR, &[x, y, CA_ALWAYS_FIGHT, 1]);
                        call(
                            image + GIVE_LOADOUT,
                            &[x, y, u64::from(HOSTILE_LOADOUT), u64::from(LOADOUT_STAGE)],
                        );
                        call(
                            image + COMBAT_PED,
                            &[x, y, me[0], me[1], 0, 0, u64::from(u32::MAX), 0],
                        );
                    }
                    self.ordered = true;
                    WATCH.store(true, Ordering::Relaxed);
                }
            }
            if !self.failed && !self.down.iter().all(|d| *d) {
                return;
            }
            WATCH.store(false, Ordering::Relaxed);
            for n in 0..2 {
                let h = self.actors[n];
                if h != NONE {
                    // Revalidated above on this same maker tick. A disappearing
                    // actor was already rejected, never counted as a down.
                    delete(image, h);
                    if exists(image, h) {
                        self.fail("delete did not clear actor");
                    } else {
                        self.actors[n] = NONE;
                        tracing::info!("PandaMed pair: removed {h:x?}");
                    }
                }
            }
            if self.pending.iter().all(Option::is_none) && self.actors == [NONE; 2] {
                call(image + RELEASE, &[key]);
                self.done = true;
                if !self.failed {
                    tracing::info!("PandaMed pair: cleanup complete");
                }
            }
        }
    }
}
