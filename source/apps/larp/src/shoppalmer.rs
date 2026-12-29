//! Clear ambient occupants from owned properties and protect arriving owners.
//! All changes belong to one validated character in one save generation.

use super::{DOES_ENTITY_EXIST, GET_ENTITY_MODEL, IS_MISSION_ENTITY, call, dist, people_within};
use crate::{business, modaddr::Addr, shop::{INVENTORY_ID_FROM_PED, joaat}, shopempire, shopentry, shopisland};
use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

const PALMER: usize = 4;
const WATSON: u32 = 0x398a_64a7;
// The front drive faces southeast. GuardGateBare put the player
// beside the pickup at (-4566, -2961, 3.2), 42 m from the back porch.
// Use the same Watson deed at both ends of the property.
const WATSON_DRIVE: [f32; 3] = [-4565., -2956., 3.2];
const ALLY: u32 = joaat(b"rel_player_ally");
const COUNT_WITH_ITEMID: Addr = Addr(0x3e8_a820);
const ENTITY_SCRIPT: Addr = Addr(0x3c0_a820);

// The Watson Bay safehouse and Palmer warehouse belong to the same
// faction (script_hashes.tsv, rel_gang_la_polilla_negra). Only the
// dedicated guard was observed on GuardStay. The other four regular
// models in the ped catalogue need a direct attack at Watson as well.
const POLILLA: u32 = joaat(b"rel_gang_la_polilla_negra");
const POLILLA_MEMBERS: [u64; 4] = [
    0xb71c_a950_f8ea_dfe5, 0x99aa_b817_c549_b47e, 0xa761_2a34_7c55_134d, 0x9739_bbf7_7830_0c33,
];

// Each released ambient guard's model and group in GuardStay, in the
// order of shopempire::OPS. A group by itself also includes civilians.
const GUARDS: [(u64, u32); 5] = [
    (0x9bf5_4474_92ae_efe2, 0x0072_a73d),
    (0x6ee1_5340_10e2_4b98, 0x618c_aa60),
    (0x575a_b5e9_b004_66e4, 0xcc7d_7358),
    (0x760b_4753_9ccb_62ef, 0x8c74_960f),
    (0xe3a7_4c7b_8720_055e, POLILLA),
];
// Local sales use the same territory mapping as the owner's truce.
pub(crate) fn has_local_gang(i: usize) -> bool {
    GUARDS.get(i).is_some()
}

// GuardCheck, The Vault. Its bouncers normally left the owner alone.
const BOUNCER: (u64, u32) = (0xf634_49a8_e51d_b6a3, joaat(b"rel_bouncer"));

// Private security models from shopguards::TIERS. These are also used
// by hired staff. Require the guard group and a released ambient ped.
// Do not extend this to story characters or every member of rel_guard.
const SECURITY: [u64; 5] = [
    0x4c52_6f3b_ba2d_8444, 0x416b_e529_f932_4d33, 0x0f02_0235_cf8c_75c3,
    0x338c_29cb_996d_7d58, 0xb665_2b39_f971_b7f6,
];
const GUARD_GROUP: u32 = joaat(b"rel_guard");
const LOW_BOUNCER: u64 = 0x3b0b_6383_38d4_0714;

fn guard_model(model: u64) -> bool {
    GUARDS.iter().any(|g| g.0 == model) || SECURITY.contains(&model)
        || model == BOUNCER.0 || model == LOW_BOUNCER
}

// The same resolved calls used by shopguards, shopcruise and shopbribes.
pub(super) const GET_REL: Addr = Addr(0x4bc_d6a0);
pub(super) const IN_COMBAT: Addr = Addr(0x3cd_46a0);
const SET_REL: Addr = Addr(0x4bd_a5d0);
const IS_A_PLAYER: Addr = Addr(0x4bc_fb50);
const IS_PED_A_COP: Addr = Addr(0x3e8_c080);
const DEAD_OR_DYING: Addr = Addr(0x4bd_0030);
const EVENTS_BLOCKED: Addr = Addr(0x4bc_a690);
const BLOCK_EVENTS: Addr = Addr(0x4bd_5cb0);
const CUTSCENE: Addr = Addr(0x4bf_56c0);

type Ped = [u64; 2];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Site {
    Way(u32),
    Business(u32),
    Operation(usize),
    UnmappedPair,
    Airfield,
    Island,
    Parking,
}

impl Site {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Way(WATSON) => "watson",
            Self::Operation(PALMER) => "palmer",
            Self::Way(key) => shopentry::WAYS.iter().find(|w| w.key == key).map_or("Persistence Road Garage", |w| w.name),
            Self::Business(key) => business::BUSINESSES.iter().find(|b| b.key == key).map_or("business", |b| b.name),
            Self::Operation(i) => shopempire::OPS[i].name,
            Self::UnmappedPair => "Diablo or Pegassi garage",
            Self::Airfield => "Northern Airfield",
            Self::Island => shopisland::NAME,
            Self::Parking => "Vice Dock parking",
        }
    }

    // The caller supplies the current player on the maker thread.
    pub(super) unsafe fn owns(self, image: usize, me: Ped) -> bool {
        self.owns_with(|key| {
            if image + INVENTORY_ID_FROM_PED == 0 || image + COUNT_WITH_ITEMID == 0 {
                return false;
            }
            unsafe {
                let inv = call(image + INVENTORY_ID_FROM_PED, &me)[0] as u32;
                inv != 0 && call(image + COUNT_WITH_ITEMID, &[u64::from(inv), u64::from(key), 0])[0] as i64 > 0
            }
        })
    }

    fn owns_with(self, count: impl Fn(u32) -> bool) -> bool {
        match self {
            Self::Way(key) if shopentry::is_deed(key) => shopentry::owned(key),
            Self::Way(key) => count(key),
            Self::Business(key) => business::owns(key),
            Self::Operation(i) => shopempire::owns_op(i) == Some(true),
            // See shopphotos::LOOSE_GARAGES. The two unnamed keys have no
            // confirmed order, and the Bayside key may refer to Diablo in
            // game data. Require every candidate deed at these two markers.
            Self::UnmappedPair => count(0x1d28_5cdb) && count(0x3bb3_ec12) && count(0x242f_09fb),
            Self::Airfield => super::hangar::owned(),
            Self::Island => shopisland::listed() && shopentry::owned(shopisland::KEY),
            Self::Parking => larp_hle::settings::shop::lotlist::inventory().bays > 0,
        }
    }

    // The owner can be approaching the gate. The NPC must be on the site.
    fn resident(self, model: u64, group: u32) -> bool {
        let Self::Operation(i) = self else { return false };
        model != 0 && GUARDS.get(i).is_some_and(|&(_, faction)| group == faction)
    }

    // Some actors can be assigned a different relationship on alert.
    // A direct attack is required for this fallback and the guard model
    // must be the one recorded for this site, never just any attacker.
    fn attacking_guard(self, model: u64, group: u32, fighting: bool) -> bool {
        let Self::Operation(i) = self else { return false };
        fighting && group != 0 && group != ALLY && group != joaat(b"rel_player")
            && GUARDS.get(i).is_some_and(|&(expected, _)| model == expected)
    }

    fn candidate(self, model: u64) -> bool {
        guard_model(model) || (self == Self::Way(WATSON) && POLILLA_MEMBERS.contains(&model))
    }

    fn accepts(self, model: u64, group: u32, attacking: bool) -> bool {
        if self == Self::Way(WATSON) && group == POLILLA && POLILLA_MEMBERS.contains(&model) {
            return attacking;
        }
        let pair = (model, group);
        if pair == BOUNCER || pair == (LOW_BOUNCER, BOUNCER.1) {
            return attacking && matches!(self, Self::Business(_));
        }
        if group == GUARD_GROUP {
            return SECURITY.contains(&model) || GUARDS.iter().any(|g| g.0 == model);
        }
        let Some(faction) = GUARDS.iter().position(|&g| g == pair) else { return false };
        // Only preempt a location's own guard. Elsewhere there must be
        // a direct attack against the current owner at this exact site.
        attacking || self == Self::Operation(faction) || (self == Self::Way(WATSON) && faction == PALMER)
    }
}

#[derive(Clone, Copy)]
struct Area {
    site: Site,
    at: [f32; 3],
    radius: f32,
    exterior: bool,
}

impl Area {
    // Exterior guard limits in metres. The second number adds distance
    // only for the arriving player. The guard must still be on the site.
    // These are conservative estimates around existing entrance points,
    // not measured parcel outlines. Never grow a remote interior.
    fn perimeter(self) -> Option<(f32, f32)> {
        if !self.exterior { return None; }
        Some(match self.site {
            // The driveway gets its own short reach. Extending the
            // porch to the road would include part of the river.
            Site::Way(WATSON) if self.at == WATSON_DRIVE => (17., 12.),
            Site::Way(WATSON) if self.at == point(shopentry::WATSON_GATE) => (4., 3.),
            Site::Way(WATSON) => (32., 14.),
            Site::Way(0x16aa_abe0 | 0x85e7_36e9 | shopentry::MOTOR_LODGE) => (6., 3.), // neighbouring motel doors
            Site::Way(shopentry::CUBA_UPSTAIRS) => (5., 1.75), // keep the unit below independent
            Site::Way(_) if self.radius > 9. => (20., 12.),
            Site::Way(_) | Site::UnmappedPair => (14., 10.),
            Site::Business(_) => (24., 12.),
            Site::Operation(PALMER) => (65., 6.), // away check is at 72 m
            Site::Operation(_) => (30., 12.),
            Site::Airfield => (38., 8.),
            Site::Parking | Site::Island => return None, // exact footprints checked in locate
        })
    }

    // Search from the player across the whole site. The nearest interior
    // anchor can be much smaller than its yard. Always check the guard's
    // location separately, including the vertical separation.
    fn search(self) -> f32 {
        match self.site {
            SUNRISE => 144.,
            Site::Operation(PALMER) => 140.,
            // Across the yard: 42 m approach + up to 30 m between
            // anchors + 30 m on the far side, including height tolerance.
            Site::Operation(i) if has_local_gang(i) => 104.,
            Site::Parking => 96.,
            Site::Island => (2. * self.radius).hypot(8.),
            Site::Airfield => 86.,
            Site::Way(WATSON) => 104.,
            _ => 76.,
        }
    }
}

fn point([x, y, z, _]: [f32; 4]) -> [f32; 3] {
    [x, y, z]
}

// Resolve the nearest location before checking its deed. Owning a room
// must not turn the neighbouring motel's doorway into owned ground.
fn areas() -> &'static [Area] {
    static AREAS: OnceLock<Vec<Area>> = OnceLock::new();
    AREAS.get_or_init(|| {
        let mut areas = Vec::new();
        for w in &shopentry::WAYS {
            if business::is_business(w.key) {
                // The Delights collection point is inside, over 18 m
                // from its street entrance. Both use the business deed.
                areas.push(Area { site: Site::Business(w.key), at: point(w.door()), radius: 12., exterior: true });
                continue;
            }
            let site = Site::Way(w.key);
            let at = point(w.door());
            let radius = match w.key {
                WATSON => 18.0,
                0x16aa_abe0 | 0x85e7_36e9 | shopentry::MOTOR_LODGE | shopentry::CUBA_UPSTAIRS => 5.0,
                _ if w.made.is_none() => 9.0,
                _ => 12.0,
            };
            areas.push(Area { site, at, radius, exterior: true });
        }
        // The far edge of the Hold Y gate lies outside the driveway
        // check. Include that entrance without extending across the road.
        areas.push(Area { site: Site::Way(WATSON), at: WATSON_DRIVE, radius: 9., exterior: true });
        areas.push(Area { site: Site::Way(WATSON), at: point(shopentry::WATSON_GATE), radius: 4., exterior: true });
        // Three garage markers without a shopentry::Way. CptnTrainer map
        // data (CC BY 4.0), as in shopphotos::LOOSE_GARAGES.
        areas.push(Area { site: Site::Way(0x846a_e545), at: [-1709.16, 2633.99, 14.01], radius: 9.0, exterior: true });
        for at in [[-1364.96, -378.16, 4.17], [-2.88, -1002.5, 5.33]] {
            areas.push(Area { site: Site::UnmappedPair, at, radius: 9.0, exterior: true });
        }
        for b in &business::BUSINESSES {
            areas.push(Area { site: Site::Business(b.key), at: point(b.spot), radius: 16.0, exterior: true });
        }
        for (i, op) in shopempire::OPS.iter().enumerate() {
            areas.push(Area { site: Site::Operation(i), at: point(op.spot), radius: if i == PALMER { 65.0 } else { 20.0 }, exterior: true });
        }
        // The loading marker can sit at the opposite end of the fence
        // from the building. Reuse the surveyed centre for guards only,
        // never to expand the actual deed or the eviction footprint.
        for building in super::interior_sites() {
            let Site::Operation(i) = building.site else { continue };
            if !has_local_gang(i) || i == PALMER { continue; }
            let gap = dist(point(shopempire::OPS[i].spot), building.at);
            if (10.0..=30.0).contains(&gap) {
                areas.push(Area { site: building.site, at: building.at, radius: 0., exterior: true });
            }
        }
        // Cover the apron, boarding spot and the line of parked planes.
        // No changes to unrelated pilots, police or the surrounding woods.
        for at in super::hangar::ground_sites() {
            areas.push(Area { site: Site::Airfield, at, radius: 18., exterior: true });
        }
        // Some homes have a separate furnished interior, including Vice
        // Seven's remote shell. Do not include transient ship rooms.
        for room in super::table() {
            let site = if let Some(key) = room.home.filter(|&key| shopentry::WAYS.iter().any(|w| w.key == key)) {
                Site::Way(key)
            } else if let Some(key) = room.business.filter(|&key| business::is_business(key)) {
                Site::Business(key)
            } else {
                continue;
            };
            areas.push(Area { site, at: room.at, radius: room.radius.min(28.0), exterior: false });
        }
        areas
    })
}

fn locate(pos: [f32; 3]) -> Option<Area> {
    if !pos.iter().all(|n| n.is_finite()) {
        return None;
    }
    let mut best = f32::INFINITY;
    let mut found = None;
    for &area in areas() {
        let d = dist(pos, area.at);
        if area.radius > 0. && d <= area.radius && d < best {
            best = d;
            found = Some(area);
        }
    }
    // The lot is a rotated rectangle. Its diameter is under 80 metres.
    found.or_else(|| super::lot::on_lot(pos).then_some(lot_area(pos))).or_else(|| island_area(pos))
}

// An owned pier adds only the walkable strip out to the pontoons.
// Keep the normal island perimeter unchanged for every other purchase.
fn island_area(pos: [f32; 3]) -> Option<Area> {
    if !shopisland::listed() { return None; }
    let at = shopisland::SITE;
    let radius = shopisland::RADIUS;
    let land = (pos[2] - at[2]).abs() <= 4. && (pos[0] - at[0]).hypot(pos[1] - at[1]) <= radius;
    (land || (super::islandclear::on_dock(pos) && shopisland::has(shopisland::DOCK)))
        .then_some(Area { site: Site::Island, at, radius, exterior: true })
}

fn lot_area(pos: [f32; 3]) -> Area {
    Area { site: Site::Parking, at: pos, radius: 40., exterior: true }
}

// Resolve entrances before checking a deed. An unowned door, yard or
// lot takes precedence over the approach to an owned neighbour.
fn perimeter(pos: [f32; 3], approach: bool) -> Option<Area> {
    if !pos.iter().all(|c| c.is_finite()) { return None; }
    let mut best = f32::INFINITY;
    let mut result = None;
    for &a in areas() {
        let Some((gate, margin)) = a.perimeter() else { continue };
        if (pos[2] - a.at[2]).abs() > 7. { continue; }
        let limit = if approach { gate + margin } else { gate };
        let d = (pos[0] - a.at[0]).hypot(pos[1] - a.at[1]);
        if d <= limit && d < best {
            result = Some(a);
            best = d;
        }
    }
    result.or_else(|| (approach && super::lot::near_lot(pos, 10.)).then_some(lot_area(pos)))
}

fn guard_area(pos: [f32; 3]) -> Option<Area> {
    locate(pos).or_else(|| perimeter(pos, false))
}

fn approach_area(pos: [f32; 3]) -> Option<Area> {
    guard_area(pos).or_else(|| perimeter(pos, true))
}

fn local(area: Area, player: [f32; 3], guard: [f32; 3]) -> bool {
    (player[2] - guard[2]).abs() <= 12. && dist(player, guard) <= area.search()
        && guard_area(guard).is_some_and(|a| a.site == area.site)
}

// A guard's approach zone extends onto public streets. Despawning is
// restricted to the deed itself. A separate room must match its live
// interior even if it shares the same XY as another shop or apartment.
type Interior = (&'static str, u32, [f32; 3], f32);

fn grounds(area: Area, at: [f32; 3]) -> bool {
    let Some(a) = locate(at).filter(|a| a.site == area.site) else { return false };
    if !a.exterior || (at[2] - a.at[2]).abs() > 4.0 { return false; }
    let radius = match a.site {
        // A curbside lift pickup isn't a yard.
        Site::Way(shopentry::SKY_LOFT | 0x5c9c_70e7 | 0x01c6_75fb) => return false,
        Site::Way(0x16aa_abe0 | 0x85e7_36e9 | shopentry::MOTOR_LODGE) => 2.2,
        Site::Way(shopentry::CUBA_UPSTAIRS) => return (at[2] - a.at[2]).abs() < 1.75 && dist(at, a.at) <= 2.2,
        Site::Way(WATSON) => a.radius,
        Site::Way(shopentry::EAST_GRACE | shopentry::BELVILLE) => 5.0,
        Site::Way(_) | Site::Business(_) | Site::UnmappedPair => 4.0,
        Site::Operation(_) | Site::Airfield => a.radius,
        Site::Parking => return super::lot::on_lot(at),
        Site::Island => return true, // locate already checked the full footprint
    };
    dist(at, a.at) <= radius
}

fn on_property(area: Option<Area>, inside: Option<Interior>, at: [f32; 3], shell: u32) -> Option<&'static str> {
    if !at.iter().all(|c| c.is_finite()) { return None; }
    if shell != 0 {
        let (label, expected, center, radius) = inside?;
        return (shell == expected && dist(at, center) <= radius).then_some(label);
    }
    area.filter(|&a| grounds(a, at)).map(|a| a.site.label())
}

// At Sunrise, guards and reinforcements are mission-flagged by the
// free-roam park controller. A thread number alone is not its identity.
// Match the program observed in the same run as the attackers, and
// learn its current thread afresh in every loaded world.
const SUNRISE: Site = Site::Operation(0);
const PARK_SCRIPT: u32 = 0x96c8_a5c5;
static WATCH_PARK_UNTIL: AtomicU64 = AtomicU64::new(0);
static PARK_OWNER: std::sync::Mutex<Option<(u64, u32)>> = std::sync::Mutex::new(None);

pub(super) fn note_park_script(script: u32, thread: u32) {
    if script != PARK_SCRIPT || thread == 0 || !crate::modsave::ready() { return; }
    let id = (crate::modsave::generation(), thread);
    let mut owner = PARK_OWNER.lock().unwrap_or_else(|e| e.into_inner());
    if *owner != Some(id) {
        *owner = Some(id);
        tracing::info!("truce: Sunrise controller {script:08x} verified on thread {thread:#x}");
    }
}

fn park_thread_for(owner: Option<(u64, u32)>, generation: u64) -> Option<u32> {
    owner.filter(|&(world, thread)| generation == world && thread != 0).map(|(_, thread)| thread)
}

// The park script has posts along the outer fence (up to 96 m from
// the pickup). Observe them as the owner approaches, before the 80 m
// stock streaming threshold. This never changes locate(), unit ownership,
// other gang areas, or the range for ordinary ambient NPCs.
const PARK_APPROACH: f32 = 150.;
const PARK_POSTS: f32 = 110.;

#[derive(Clone, Copy)]
struct Patrol {
    area: Option<Area>,
    park_only: bool,
}

impl Patrol {
    fn at(pos: [f32; 3]) -> Self {
        let centre = point(shopempire::OPS[0].spot);
        if let Some(area) = approach_area(pos) {
            return Self { area: Some(area), park_only: false };
        }
        if (pos[2] - centre[2]).abs() <= 12. && dist(pos, centre) <= PARK_APPROACH {
            let area = Area { site: SUNRISE, at: centre, radius: 0., exterior: false };
            return Self { area: Some(area), park_only: true };
        }
        Self { area: None, park_only: false }
    }

    fn operation(self) -> Option<Area> {
        self.area.filter(|a| matches!(a.site, Site::Operation(i) if has_local_gang(i)))
    }

    fn permitted(self, owned: Option<Area>, free: bool, pos: [f32; 3]) -> Option<Area> {
        owned.filter(|a| free && (self.operation().is_some() || !matches!(a.site, Site::Operation(_))
            || guard_area(pos).is_some_and(|p| p.site == a.site)))
    }

    fn guard(self, active: Option<Area>, pos: [f32; 3], at: [f32; 3], verified: bool) -> Option<Area> {
        active.filter(|&a| verified || (!self.park_only && local(a, pos, at)))
    }
}

fn park_post(site: Site, model: u64, at: [f32; 3]) -> bool {
    let centre = point(shopempire::OPS[0].spot);
    site == SUNRISE && !super::protected_guest_model(model)
        && (at[2] - centre[2]).abs() <= 7. && dist(centre, at) <= PARK_POSTS
        && guard_area(at).is_none_or(|a| a.site == SUNRISE)
}

fn park_role(thread: u32, owner: u32, group: u32, tracked: bool) -> bool {
    thread != 0 && thread == owner && (group == GUARDS[0].1 || (tracked && group == ALLY))
}

// Called on the room maker. Never acquire the actor, delete it or modify
// relationships between factions. Revalidate on exit before restoring.
unsafe fn park_actor(image: usize, ped: Ped, model: u64, thread: u32, tracked: bool) -> bool {
    if thread == 0 || ped == [0; 2] || super::protected_guest_model(model) { return false; }
    unsafe {
        call(image + DOES_ENTITY_EXIST, &ped)[0] & 255 != 0
            && call(image + GET_ENTITY_MODEL, &ped)[0] == model
            && call(image + IS_MISSION_ENTITY, &ped)[0] & 255 != 0
            && park_role(thread, call(image + ENTITY_SCRIPT, &ped)[0] as u32,
                call(image + GET_REL, &ped)[0] as u32, tracked)
            && call(image + IS_A_PLAYER, &ped)[0] & 255 == 0
            && call(image + IS_PED_A_COP, &ped)[0] & 255 == 0
            && call(image + DEAD_OR_DYING, &[ped[0], ped[1], 1])[0] & 255 == 0
    }
}

const DELETE_PED: Addr = Addr(0x4bc_9280);

// The Watson compound can repopulate independently of ordinary ambient
// pedestrians. These guards belong to the free-roam compound script. Never
// claim them from another script or identify the script by a fixed thread ID.
const COMPOUND: u32 = joaat(b"compoundlapolillanegrasafehouse");
const SAFEHOUSE_GUARD: u64 = 0xaf5f_9c9e_b910_f948;
static CHECK_COMPOUND_UNTIL: AtomicU64 = AtomicU64::new(0);
static NEXT_COMPOUND: AtomicU64 = AtomicU64::new(0);

fn compound_guard(script: u32, thread: u32, owner: u32, model: u64, group: u32) -> bool {
    script == COMPOUND && thread != 0 && thread == owner && group == POLILLA
        && (model == GUARDS[PALMER].0 || model == SAFEHOUSE_GUARD || POLILLA_MEMBERS.contains(&model))
}

/// # Safety
/// Called in the current script's player callback. The deadline only limits
/// work. Validate the current player, deed, site and every handle here again.
pub(super) unsafe fn compound_tick(image: usize, handler: usize, now: u64) {
    // Observe the live controller on approach, before the room scan's
    // maker-thread throttle. Only query the script name during discovery.
    if now < WATCH_PARK_UNTIL.load(Ordering::Relaxed)
        && image + super::SCRIPT_HASH != 0 && image + super::THREAD_ID != 0 {
        unsafe {
            let script = call(image + super::SCRIPT_HASH, &[])[0] as u32;
            if script == PARK_SCRIPT {
                note_park_script(script, call(image + super::THREAD_ID, &[])[0] as u32);
                WATCH_PARK_UNTIL.store(0, Ordering::Relaxed);
            }
        }
    }
    if now >= CHECK_COMPOUND_UNTIL.load(Ordering::Relaxed)
        || now < NEXT_COMPOUND.load(Ordering::Relaxed)
        || image + super::SCRIPT_HASH == 0 { return; }
    unsafe {
        let script = call(image + super::SCRIPT_HASH, &[])[0] as u32;
        if script != COMPOUND || !crate::modsave::ready()
            || [super::THREAD_ID, super::GET_ENTITY_COORDS, super::PED_POOL, super::ENTITY_HANDLE,
                DOES_ENTITY_EXIST, GET_ENTITY_MODEL, IS_A_PLAYER, ENTITY_SCRIPT, IS_MISSION_ENTITY,
                IS_PED_A_COP, DEAD_OR_DYING, CUTSCENE, GET_REL, DELETE_PED].iter().any(|&a| image + a == 0) {
            return;
        }
        NEXT_COMPOUND.store(now + 100, Ordering::Relaxed);
        let h = call(handler, &[]);
        let me = [h[0], h[1]];
        if me == [0; 2] || call(image + CUTSCENE, &[])[0] & 255 != 0
            || crate::shophud::title_objective_shows(image)
            || call(image + DEAD_OR_DYING, &[me[0], me[1], 1])[0] & 255 != 0 { return; }
        let pos = super::unplace(&call(image + super::GET_ENTITY_COORDS, &[me[0], me[1], 1]));
        let Some(area) = owner_area(image, me, pos).filter(|a| a.site == Site::Way(WATSON)) else { return };
        let thread = call(image + super::THREAD_ID, &[])[0] as u32;
        for (ped, model, at) in people_within(image, pos, area.search()) {
            if ped == me || !local(area, pos, at) || call(image + DOES_ENTITY_EXIST, &ped)[0] & 255 == 0
                || call(image + GET_ENTITY_MODEL, &ped)[0] != model
                || !compound_guard(script, thread, call(image + ENTITY_SCRIPT, &ped)[0] as u32,
                    model, call(image + GET_REL, &ped)[0] as u32)
                || call(image + IS_MISSION_ENTITY, &ped)[0] & 255 == 0
                || call(image + IS_A_PLAYER, &ped)[0] & 255 != 0
                || call(image + IS_PED_A_COP, &ped)[0] & 255 != 0
                || call(image + DEAD_OR_DYING, &[ped[0], ped[1], 1])[0] & 255 != 0
                || !super::unaccompanied_guest(image, me, ped, model) { continue; }
            let mut h = ped;
            call(image + DELETE_PED, &[h.as_mut_ptr() as u64]);
            if call(image + DOES_ENTITY_EXIST, &ped)[0] & 255 == 0 {
                tracing::info!("property: watson cleared compound guard {model:#018x}");
            }
        }
    }
}

const RELEASE_PED: Addr = Addr(0x3c1_2f70);
// DELETE_PED requires the caller to own the ambient actor. Never take
// a mission actor or steal a handle from another script. Return any
// rejected candidate to the population manager before guard fallback.
unsafe fn vacate(image: usize, me: Ped, ped: Ped, model: u64, label: &str) -> bool {
    unsafe {
        if [DELETE_PED, RELEASE_PED, super::SET_ENTITY_AS_MISSION_ENTITY].iter().any(|&a| image + a == 0)
            || !super::ambient_guest(image, me, ped, model) { return false; }
        call(image + super::SET_ENTITY_AS_MISSION_ENTITY, &[ped[0], ped[1], 1, 0]);
        if call(image + IS_MISSION_ENTITY, &ped)[0] & 255 == 0 { return false; }
        let mut h = ped;
        call(image + DELETE_PED, &[h.as_mut_ptr() as u64]);
        let gone = call(image + DOES_ENTITY_EXIST, &ped)[0] & 255 == 0;
        if gone {
            tracing::info!("property: {label} cleared ambient NPC {model:#018x}");
        } else if call(image + GET_ENTITY_MODEL, &ped)[0] == model {
            let mut left = ped;
            call(image + RELEASE_PED, &[left.as_mut_ptr() as u64]);
        }
        gone
    }
}

// SAFETY: live player on the maker thread, as in shopentry::step. Do not
// reuse the four-second door cache across a save or character switch.
unsafe fn owner_area(image: usize, me: Ped, pos: [f32; 3]) -> Option<Area> {
    let area = approach_area(pos)?;
    unsafe { area.site.owns(image, me) }.then_some(area)
}

#[derive(Default)]
pub(super) struct Dock {
    generation: u64,
    next_scan: u64,
    next_watson_sample: u64,
    provoked: Option<(Site, Ped)>,
    defending: Option<(Ped, u64)>,
    next_truce_log: u64,
    next_exclusion_log: u64,
    truce_status: Option<(Site, bool, bool)>,
    // Full handle and model. Never restore a group on a reused handle.
    changed: HashMap<(Ped, u64), Change>,
}

struct Change {
    site: Site,
    group: u32,
    blocked_by_us: bool,
    last_cancel: Option<u64>,
    health: Option<i32>,
    park_thread: Option<u32>,
}

impl Change {
    // A resident firing first can mark both characters as in combat.
    // Never infer provocation from the player's combat flag alone.
    fn provocation(&self, current: Option<i32>, directed: bool) -> bool {
        directed && matches!((self.health, current), (Some(before), Some(after)) if after > 0 && after < before)
    }

    fn cancel_attack(&mut self, fighting: bool, now: u64) -> bool {
        if !fighting {
            self.last_cancel = None;
            return false;
        }
        // A task can survive the group change (Palmer census, 102358).
        // Retry only at Watson and owned production sites. Do
        // not interrupt ordinary tasks on each room tick.
        if let Some(last) = self.last_cancel {
            let retry = match self.site {
                Site::Operation(_) => 250,
                Site::Way(WATSON) => 1_500,
                _ => return false,
            };
            if now.saturating_sub(last) < retry {
                return false;
            }
        }
        self.last_cancel = Some(now);
        true
    }

    fn applies(&self, site: Site, current: u32) -> bool {
        self.site == site && current == ALLY
    }

    // Ambient AI can return to its original faction while the owner
    // is still on site. Leave a new, unrelated group entirely alone.
    fn reset(&self, site: Site, current: u32) -> bool {
        self.site == site && current == self.group
    }
}

// SAFETY: only on the maker thread, with a handle from the current world.
pub(super) unsafe fn ambient(image: usize, ped: Ped, model: u64) -> bool {
    if model == 0 || ped == [0; 2] || [DOES_ENTITY_EXIST, GET_ENTITY_MODEL, IS_A_PLAYER,
        IS_MISSION_ENTITY, ENTITY_SCRIPT, IS_PED_A_COP, DEAD_OR_DYING].iter().any(|&a| image + a == 0) {
        return false;
    }
    unsafe {
        call(image + DOES_ENTITY_EXIST, &ped)[0] & 255 != 0
            && call(image + GET_ENTITY_MODEL, &ped)[0] == model
            && call(image + IS_A_PLAYER, &ped)[0] & 255 == 0
            && call(image + IS_MISSION_ENTITY, &ped)[0] & 255 == 0
            && call(image + ENTITY_SCRIPT, &ped)[0] as u32 == 0
            && call(image + IS_PED_A_COP, &ped)[0] & 255 == 0
            && call(image + DEAD_OR_DYING, &[ped[0], ped[1], 1])[0] & 255 == 0
    }
}

impl Dock {
    pub(super) fn needs_patrol(&self, pos: [f32; 3]) -> bool {
        self.truce_status.is_some() || Patrol::at(pos).operation().is_some()
    }

    fn current(&mut self, generation: u64, ready: bool) -> bool {
        // World handles cannot be used after a load, even on a same-save reload.
        if self.generation != generation || !ready {
            self.changed.clear();
            self.defending = None;
            self.provoked = None;
            self.next_scan = 0;
            self.next_watson_sample = 0;
            self.truce_status = None;
            self.next_truce_log = 0;
            self.next_exclusion_log = 0;
            CHECK_COMPOUND_UNTIL.store(0, Ordering::Relaxed);
            WATCH_PARK_UNTIL.store(0, Ordering::Relaxed);
            self.generation = generation;
        }
        ready
    }

    /// # Safety
    /// Called on the maker thread with the current player and game image.
    pub(super) unsafe fn tick(&mut self, image: usize, me: Ped, pos: [f32; 3], now: u64) {
        if !self.current(crate::modsave::generation(), crate::modsave::ready()) || now < self.next_scan {
            return;
        }
        // The room maker normally ticks every 100 ms. Rescan on each
        // such tick near an owned site, including while standing still.
        // A guard may stream in or become ambient well after arrival.
        // SAFETY: read the live deed at this player's nearest site.
        let patrol = Patrol::at(pos);
        let owned = patrol.area.filter(|a| unsafe { a.site.owns(image, me) });
        let operation = patrol.operation();
        self.next_scan = now + if owned.is_some() { 95 } else { 200 };
        // A missing classification call must not look like an ambient character.
        if [super::PED_POOL, super::ENTITY_HANDLE, DOES_ENTITY_EXIST, GET_ENTITY_MODEL,
            GET_REL, SET_REL, IS_A_PLAYER, IS_MISSION_ENTITY, ENTITY_SCRIPT, IS_PED_A_COP, DEAD_OR_DYING,
            CUTSCENE, IN_COMBAT, super::CLEAR_PED_TASKS_NOW, EVENTS_BLOCKED, BLOCK_EVENTS]
            .iter().any(|&a| image + a == 0) {
            if operation.is_some() && now >= self.next_truce_log {
                self.next_truce_log = now + 15_000;
                tracing::warn!("truce: missing game function, no changes");
            }
            return;
        }
        // SAFETY: maker thread. Recheck the full handle and model before
        // touching a guard and again before returning it to the title.
        unsafe {
            let near_park = dist(pos, point(shopempire::OPS[0].spot)) <= 180.;
            let mut park_thread = None;
            if (near_park || self.changed.values().any(|c| c.park_thread.is_some()))
                && image + super::IS_THREAD_ACTIVE != 0 {
                let owner = *PARK_OWNER.lock().unwrap_or_else(|e| e.into_inner());
                park_thread = park_thread_for(owner, self.generation).filter(|&id|
                    call(image + super::IS_THREAD_ACTIVE, &[u64::from(id), 0])[0] & 255 != 0);
                if near_park && park_thread.is_none() {
                    WATCH_PARK_UNTIL.store(now + 500, Ordering::Relaxed);
                }
            }
            let cutscene = call(image + CUTSCENE, &[])[0] & 255 != 0;
            let objective = !cutscene && crate::shophud::title_objective_shows(image);
            let free = !cutscene && !objective && call(image + DEAD_OR_DYING, &[me[0], me[1], 1])[0] & 255 == 0;
            // Approach margin applies to the player only. local() still
            // requires the guard to be inside the same site's boundary.
            let active = patrol.permitted(owned, free, pos);
            let status = operation.map(|a| (a.site, owned.is_some(), free));
            let audit = status.is_some() && (status != self.truce_status || now >= self.next_truce_log);
            if status != self.truce_status && status.is_none() && self.truce_status.is_some() {
                tracing::info!("truce: owner left production area");
            }
            if audit && let Some((site, deed, _)) = status {
                let distance = dist(pos, point(shopempire::OPS[0].spot));
                tracing::info!("truce: {} owner {pos:.1?} owned {deed} active {} cutscene {cutscene} objective {objective} park_thread {park_thread:?} park_only {} park_distance {distance:.1}", site.label(), active.is_some(), patrol.park_only);
                self.next_truce_log = now + 4_000;
            }
            self.truce_status = status;
            if !owned.is_some_and(|a| self.provoked == Some((a.site, me))) {
                self.provoked = None;
            }
            self.defending = self.defending.filter(|&(p, until)| p == me && now < until && active.is_some_and(|a| a.site == SUNRISE));
            let watch = active.is_some_and(|a| a.site == Site::Way(WATSON));
            CHECK_COMPOUND_UNTIL.store(if watch { now + 400 } else { 0 }, Ordering::Relaxed);
            let inside = if free { super::owned_interior(image, me, pos, now) } else { None };
            let mut previous = std::mem::take(&mut self.changed);
            if active.is_some() || inside.is_some() {
                let periodic = now >= self.next_watson_sample;
                let sample = periodic && active.is_some_and(|a| a.site == Site::Way(WATSON));
                let census = periodic && super::switch("LARP_STRETCH").is_some();
                if periodic { self.next_watson_sample = now + 3_000; }
                let reach = active.map_or(0., Area::search).max(inside.map_or(0., |(_, _, center, r)| dist(center, pos) + r));
                // Always scan the same park footprint. A moving player-centred
                // circle misses posts opposite the entrance and on the far fence.
                let sunrise = active.is_some_and(|a| a.site == SUNRISE);
                let people = if sunrise {
                    super::people_in_radius(image, point(shopempire::OPS[0].spot), PARK_POSTS, false)
                } else {
                    people_within(image, pos, reach)
                };
                let mut verified = 0usize;
                let mut shooting = 0usize;
                let mut hit_site = None;
                if audit { tracing::info!("truce: {} nearby characters within {:.0} m", people.len(), if sunrise { PARK_POSTS } else { reach }); }
                for (ped, model, at) in people {
                    if ped == me || model == 0 { continue; }
                    let key = (ped, model);
                    let local_thread = park_thread.filter(|&id| {
                        active.is_some_and(|a| park_post(a.site, model, at))
                            && self.provoked.is_none()
                            && park_actor(image, ped, model, id, previous.get(&key).is_some_and(|old|
                                old.site == SUNRISE && old.group == GUARDS[0].1 &&
                                old.park_thread.is_none_or(|was| was == id)))
                    });
                    if local_thread.is_some() { verified += 1; }
                    let guard = patrol.guard(active, pos, at, local_thread.is_some());
                    let near_room = inside.is_some_and(|(_, _, center, r)| dist(center, at) <= r);
                    // Preserve residents on production sites. Never run
                    // the house/garage eviction path on those grounds.
                    if !owned.is_some_and(|a| matches!(a.site, Site::Operation(_)))
                        && !inside.is_some_and(|room| crate::shopempire::OPS.iter().any(|op| op.name == room.0))
                        && (near_room || guard.is_some())
                        && image + super::GET_INTERIOR_FROM_ENTITY != 0
                        && call(image + DOES_ENTITY_EXIST, &ped)[0] & 255 != 0
                    {
                        let shell = call(image + super::GET_INTERIOR_FROM_ENTITY, &ped)[0] as u32;
                        let mut label = on_property(active, inside, at, shell);
                        // Only site guards or an NPC actively attacking the owner
                        // qualify on the outer grounds, never a passing civilian.
                        if label.is_none() && shell == 0 && let Some(a) = guard {
                            let fighting = call(image + IN_COMBAT, &[ped[0], ped[1], me[0], me[1]])[0] & 255 != 0;
                            let group = call(image + GET_REL, &ped)[0] as u32;
                            if (fighting && locate(at).is_some_and(|parcel| parcel.site == a.site))
                                || (a.site.candidate(model) && a.site.accepts(model, group, fighting)) {
                                label = Some(a.site.label());
                            }
                        }
                        if census && near_room {
                            let expected = inside.map_or(0, |r| r.1);
                            let eligible = super::ambient_guest(image, me, ped, model);
                            tracing::info!("property test: {model:#018x} at {at:.2?} shell {shell:#x} expected {expected:#x} eligible {eligible} site {label:?}");
                        }
                        if let Some(name) = label && vacate(image, me, ped, model, name) {
                            previous.remove(&(ped, model));
                            continue;
                        }
                    }
                    // Include outlying shooters and the controller match in the trace.
                    if audit && let Some(a) = active
                        && call(image + DOES_ENTITY_EXIST, &ped)[0] & 255 != 0 {
                        let actual = call(image + GET_ENTITY_MODEL, &ped)[0];
                        let group = call(image + GET_REL, &ped)[0] as u32;
                        let attack = call(image + IN_COMBAT, &[ped[0], ped[1], me[0], me[1]])[0] & 255 != 0;
                        if attack || a.site.candidate(model) || a.site.resident(model, group)
                            || previous.contains_key(&(ped, model)) {
                            let script = call(image + ENTITY_SCRIPT, &ped)[0] as u32;
                            let mission = call(image + IS_MISSION_ENTITY, &ped)[0] & 255;
                            let cop = call(image + IS_PED_A_COP, &ped)[0] & 255;
                            tracing::info!("truce: NPC {model:#018x} live {actual:#018x} at {at:.1?} inside {} group {group:08x} attack {attack} mission {mission} script {script:08x} police {cop} verified_park {}", guard.is_some(), local_thread.is_some());
                        }
                    }
                    let Some(area) = guard else { continue };
                    let site = area.site;
                    let label = site.label();
                    let operation = matches!(site, Site::Operation(_));
                    let candidate = operation || site.candidate(model);
                    if !candidate && !sample { continue; }
                    let eligible = candidate && (local_thread.is_some() || ambient(image, ped, model));
                    // Sample exclusions on the owned grounds so an actual
                    // story encounter can be distinguished from a missed
                    // ambient role. Other scripted characters stay excluded.
                    let check_attack = operation && now >= self.next_exclusion_log;
                    if !eligible && ((!sample && !check_attack) || call(image + DOES_ENTITY_EXIST, &ped)[0] & 255 == 0
                        || call(image + GET_ENTITY_MODEL, &ped)[0] != model) {
                        continue;
                    }
                    let fighting = call(image + IN_COMBAT, &[ped[0], ped[1], me[0], me[1]])[0] & 255 != 0;
                    let group = call(image + GET_REL, &ped)[0] as u32;
                    let mut health = None;
                    if operation {
                        if self.provoked == Some((site, me)) { continue; }
                        let known = previous.contains_key(&key) || site.resident(model, group)
                            || (group == GUARD_GROUP && site.accepts(model, group, fighting))
                            || (eligible && site.attacking_guard(model, group, fighting)
                                && super::unaccompanied_guest(image, me, ped, model));
                        if !eligible || !known {
                            if fighting && check_attack {
                                let script = call(image + ENTITY_SCRIPT, &ped)[0] as u32;
                                let mission = call(image + IS_MISSION_ENTITY, &ped)[0] & 255;
                                let cop = call(image + IS_PED_A_COP, &ped)[0] & 255;
                                tracing::info!("truce: {label} excluded attacker {model:#018x} group {group:08x} at {at:.1?} eligible {eligible} known {known} mission {mission} script {script:08x} police {cop}");
                                self.next_exclusion_log = now + 2_000;
                            }
                            continue;
                        }
                        if image + super::GET_ENTITY_HEALTH != 0 {
                            health = Some(call(image + super::GET_ENTITY_HEALTH, &ped)[0] as i32);
                        }
                        if let Some(old) = previous.get(&key)
                            && old.site == site && (old.applies(site, group) || old.reset(site, group))
                            && old.provocation(health, call(image + IN_COMBAT, &[me[0], me[1], ped[0], ped[1]])[0] & 255 != 0) {
                            hit_site = Some(site);
                        } else if local_thread.is_some() && fighting {
                            self.defending = Some((me, now.saturating_add(15_000)));
                        }
                    } else if !eligible || (!previous.contains_key(&key) && !site.accepts(model, group, fighting)) {
                        if sample && fighting {
                            let mission = call(image + IS_MISSION_ENTITY, &ped)[0] & 255;
                            let script = call(image + ENTITY_SCRIPT, &ped)[0] as u32;
                            let cop = call(image + IS_PED_A_COP, &ped)[0] & 255;
                            tracing::info!("watson: excluded attacker {model:#018x} group {group:08x} mission {mission} script {script:08x} cop {cop} owner {pos:.2?} at {at:.2?}");
                        }
                        continue;
                    }
                    // A scripted guard may keep its assignment even when the
                    // game refuses SET_REL. Interrupt only an active attack
                    // on this owner. No idle tasks or faction-wide changes.
                    if let Some(id) = local_thread && fighting {
                        shooting += 1;
                        call(image + super::CLEAR_PED_TASKS_NOW, &[ped[0], ped[1], 0, 0]);
                        if audit || now >= self.next_exclusion_log {
                            tracing::info!("truce: Sunrise interrupted guard {model:#018x} at {at:.1?}");
                            self.next_exclusion_log = now + 1_000;
                        }
                        // A task change may release the actor to the world.
                        if !park_actor(image, ped, model, id, previous.contains_key(&key)) {
                            continue;
                        }
                    }
                    let mut change = if let Some(mut old) = previous.remove(&key) {
                        if old.reset(site, group) {
                            call(image + SET_REL, &[ped[0], ped[1], u64::from(ALLY)]);
                            if call(image + GET_REL, &ped)[0] as u32 != ALLY {
                                previous.insert(key, old);
                                continue;
                            }
                            if site != Site::Way(WATSON) {
                                old.last_cancel = None;
                            }
                            tracing::info!("{label}: local {model:#018x} restored owner recognition");
                        } else if !old.applies(site, group) {
                            previous.insert(key, old);
                            continue;
                        }
                        if (old.blocked_by_us || operation || (site == Site::Way(WATSON) && fighting))
                            && call(image + EVENTS_BLOCKED, &ped)[0] & 255 == 0 {
                            call(image + BLOCK_EVENTS, &[ped[0], ped[1], 1]);
                            if !old.blocked_by_us {
                                old.blocked_by_us = call(image + EVENTS_BLOCKED, &ped)[0] & 255 != 0;
                            }
                        }
                        old
                    } else {
                        let blocked = call(image + EVENTS_BLOCKED, &ped)[0] & 255 != 0;
                        call(image + SET_REL, &[ped[0], ped[1], u64::from(ALLY)]);
                        if call(image + GET_REL, &ped)[0] as u32 != ALLY {
                            if audit { tracing::warn!("truce: {label} rejected group change {model:#018x}"); }
                            continue;
                        }
                        if !blocked {
                            call(image + BLOCK_EVENTS, &[ped[0], ped[1], 1]);
                        }
                        let after = call(image + EVENTS_BLOCKED, &ped)[0] & 255 != 0;
                        tracing::info!("{label}: local {model:#018x} group {group:08x} now friendly to owner, events blocked {blocked} -> {after}, owner {pos:.2?} guard {at:.2?}");
                        Change { site, group, blocked_by_us: !blocked && after, last_cancel: None, health, park_thread: local_thread }
                    };
                    change.health = health;
                    change.park_thread = local_thread;
                    if local_thread.is_none() && change.cancel_attack(fighting, now) {
                        call(image + super::CLEAR_PED_TASKS_NOW, &[ped[0], ped[1], 0, 0]);
                        tracing::info!("{label}: local {model:#018x} stopped fighting owner");
                    }
                    self.changed.insert(key, change);
                }
                if let Some(site) = hit_site {
                    if site == SUNRISE && self.defending.is_some() {
                        tracing::info!("truce: Sunrise return fire after attack");
                    } else {
                        self.provoked = Some((site, me));
                        tracing::info!("{}: resident hurt in directed combat, local truce suspended", site.label());
                    }
                }
                if sunrise && audit {
                    let protected = self.changed.values().filter(|c| c.park_thread.is_some()).count();
                    tracing::info!("truce: Sunrise patrol verified {verified} protected {protected} attacking {shooting} provoked {}", self.provoked.is_some());
                }
            }
            // Undo protection even for residents visited before the one
            // who was hit in this pass.
            if self.provoked.is_some() {
                previous.extend(self.changed.drain());
            }
            // Either party left, ownership changed or a story event started.
            // A script that took over the character owns its new assignments.
            for ((ped, model), change) in previous {
                let same_controller = change.site == SUNRISE && change.group == GUARDS[0].1
                    && change.park_thread.is_some_and(|id| Some(id) == park_thread
                        && park_actor(image, ped, model, id, true));
                if !same_controller && !ambient(image, ped, model) {
                    continue;
                }
                let label = change.site.label();
                let original = change.group;
                if call(image + GET_REL, &ped)[0] as u32 == ALLY {
                    call(image + SET_REL, &[ped[0], ped[1], u64::from(original)]);
                }
                if change.blocked_by_us {
                    call(image + BLOCK_EVENTS, &[ped[0], ped[1], 0]);
                }
                let group = call(image + GET_REL, &ped)[0] as u32;
                let blocked = call(image + EVENTS_BLOCKED, &ped)[0] & 255 != 0;
                tracing::info!("{label}: local {model:#018x} on departure group {group:08x}, original {original:08x}, events blocked {blocked}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn site(pos: [f32; 3]) -> Option<Site> {
        locate(pos).map(|a| a.site)
    }

    #[test]
    fn island_protection_stops_at_the_deed_boundary() {
        let landing = shopisland::SITE;
        assert_eq!(Site::Island.owns_with(|_| unreachable!()), shopisland::listed() && shopentry::owned(shopisland::KEY));
        if !shopisland::listed() {
            assert_ne!(site(landing), Some(Site::Island));
            return;
        }
        let [x, y, z] = landing;
        let area = locate(landing).unwrap();
        assert_eq!(area.site, Site::Island);
        let inside = [x + shopisland::RADIUS * 0.9, y, z];
        assert_eq!(on_property(Some(area), None, inside, 0), Some(shopisland::NAME));
        assert_eq!(on_property(None, None, inside, 0), None);
        assert_eq!(on_property(Some(area), None, inside, 0x5201), None);
        for outside in [[x + shopisland::RADIUS + 0.5, y, z], [x, y, z + 5.], [x, y, z - 5.]] {
            assert!(!local(area, landing, outside));
            assert_ne!(approach_area(outside).map(|a| a.site), Some(Site::Island));
            assert_eq!(on_property(Some(area), None, outside, 0), None);
        }
    }

    #[test]
    fn little_cuba_leaves_the_downstairs_flat_and_courtyard_alone() {
        let balcony = [-1137.22, 207.24, 6.42];
        let front = locate(balcony);
        let room = Some(("Little Cuba Upstairs", 0x99a01, [-1140.80, 206.68, 6.01], 7.));
        assert_eq!(on_property(front, room, balcony, 0), Some("Little Cuba Upstairs"));
        assert_eq!(on_property(front, room, [-1137.22, 207.24, 3.42], 0), None);
        assert_eq!(on_property(front, room, [-1140.62, 207.50, 3.42], 0x5201), None);
        assert_eq!(on_property(front, room, [-1140.62, 207.50, 6.42], 0x99a01), Some("Little Cuba Upstairs"));
    }

    #[test]
    fn only_the_owned_shell_clears_the_east_grace_resident() {
        // The same model and relationship group also pass on the public road.
        let room = Some(("East Grace House", 0x60901, [-1418.94, 2994.60, 14.75], 12.));
        let front = locate([-1419.24, 2987.90, 14.35]);
        let resident = [-1413.05, 2998.57, 14.81];
        assert_eq!(on_property(front, room, resident, 0x60901), Some("East Grace House"));
        assert_eq!(on_property(None, None, resident, 0x60901), None);
        assert_eq!(on_property(front, room, resident, 0x18101), None);
        assert_eq!(on_property(front, room, [-1413.05, 2961.6, 14.81], 0), None);
        assert_eq!(on_property(front, room, [-1413.05, 2961.6, 14.81], 0x60901), None);
        assert_eq!(on_property(front, room, [f32::NAN, 0., 0.], 0), None);
    }

    #[test]
    fn restrict_exterior_cleanup_to_the_owned_footprint() {
        let lodge = [-5352.94, 3467.22, 66.30];
        let a = locate(lodge);
        assert_eq!(on_property(a, None, lodge, 0), Some("Gellhorn Motor Lodge"));
        assert_eq!(on_property(a, None, [-5360.31, 3480.52, 66.30], 0), None);
        assert_eq!(on_property(a, None, [-5352.94, 3467.22, 71.0], 0), None);
        assert_eq!(on_property(a, None, [-5350.0, 3467.22, 66.30], 0), None);
        let curb = [-1068.10, -1015.84, 2.70];
        assert_eq!(on_property(locate(curb), None, curb, 0), None);
    }

    #[test]
    fn hangar_guards_stay_on_airfield_grounds() {
        let [x,y,z] = super::super::hangar::PICKUP;
        assert_eq!(site([x,y,z]), Some(Site::Airfield));
        assert_eq!(site(super::super::hangar::PAD), Some(Site::Airfield));
        assert_eq!(guard_area([x,y,z+25.]).map(|a| a.site), None);
        assert_eq!(guard_area([x,y-80.,z]).map(|a| a.site), None);
    }

    #[test]
    fn covers_the_sale_catalogue_with_separate_deeds() {
        for w in &shopentry::WAYS {
            let owner = if business::is_business(w.key) { Site::Business(w.key) } else { Site::Way(w.key) };
            assert_eq!(site(point(w.door())), Some(owner), "{}", w.name);
            if shopentry::is_deed(w.key) {
                // A native inventory item alone must not authorize access
                // to a home purchased and persisted by PandaMart.
                assert_eq!(owner.owns_with(|_| true), shopentry::owned(w.key));
                assert_eq!(owner.owns_with(|_| false), shopentry::owned(w.key));
            } else if !matches!(owner, Site::Business(_)) {
                assert!(owner.owns_with(|key| key == w.key));
                assert!(!owner.owns_with(|key| key != w.key));
            }
        }
        for (i, op) in shopempire::OPS.iter().enumerate() {
            assert_eq!(site(point(op.spot)), Some(Site::Operation(i)));
        }
        for b in &business::BUSINESSES {
            assert_eq!(site(point(b.spot)), Some(Site::Business(b.key)));
        }
        assert_eq!(site([-1709.16, 2633.99, 14.01]), Some(Site::Way(0x846a_e545)));
        for pos in [[-1364.96, -378.16, 4.17], [-2.88, -1002.5, 5.33]] {
            assert_eq!(site(pos), Some(Site::UnmappedPair));
        }
        let candidates = [0x1d28_5cdb, 0x3bb3_ec12, 0x242f_09fb];
        for missing in candidates {
            assert!(!Site::UnmappedPair.owns_with(|k| k != missing));
        }
        assert!(Site::UnmappedPair.owns_with(|k| candidates.contains(&k)));
        assert_eq!(site([-42.73, 33.25, 1.95]), Some(Site::Parking));
        assert_eq!(site([-42.73, 33.25, 20.0]), None);
    }

    #[test]
    fn yard_and_vertical_limits() {
        assert_eq!(site([-4592.54, -2924.95, 2.60]), Some(Site::Way(WATSON)));
        assert_eq!(site([-4593.30, -2922.30, 2.15]), Some(Site::Way(WATSON)));
        assert_eq!(site([-4610.25, -2926.61, 5.73]), None);
        assert_eq!(site([-4590.25, -2926.61, 25.0]), None);
        assert_eq!(site([-5388.6, -3117.5, 7.0]), Some(Site::Operation(PALMER)));
        assert_eq!(site([-5428.0, -3132.0, 4.0]), None);
        assert_eq!(site([-5355.67, -3131.72, 100.0]), None);
        assert_eq!(site([f32::NAN; 3]), None);
        assert_ne!(site([-5365.56, 3490.00, 66.30]), site([-5360.31, 3480.52, 66.30]));
    }

    #[test]
    fn arrive_before_the_watson_gate_and_keep_the_same_guard_from_inside() {
        let approach = [-4630.25, -2926.61, 2.6];
        let guard = [-4610.25, -2926.61, 2.5];
        let room = [-4580.72, -2932.11, 5.9];
        assert!(locate(guard).is_none()); // beyond the old 18 m porch check
        assert!(guard_area(approach).is_none());
        let at_gate = approach_area(approach).unwrap();
        assert_eq!(at_gate.site, Site::Way(WATSON));
        assert!(at_gate.site.owns_with(|key| key == WATSON));
        assert!(!at_gate.site.owns_with(|key| key != WATSON));
        assert!(local(at_gate, approach, guard));
        assert!(local(approach_area(room).unwrap(), room, guard));
        assert!(!local(at_gate, approach, [-4624., -2926.61, 2.5]));
        assert!(!local(at_gate, approach, [-4610.25, -2926.61, 22.]));
        assert!(approach_area([-4638., -2926.61, 2.6]).is_none());
        assert!(approach_area([-5428., -3132., 4.53]).is_none());
        assert!(approach_area([f32::NAN; 3]).is_none());
    }

    #[test]
    fn driveway_covers_the_truck_and_the_bend_without_owning_the_road() {
        let truck = [-4566.15, -2961.18, 3.2];
        let gate = [-4557., -2967., 3.];
        let yard = [-4592.70, -2925.13, 2.4];
        let outside = [-4554., -2975., 3.];
        let a = approach_area(outside).unwrap();
        assert_eq!(a.site, Site::Way(WATSON));
        assert!(!a.site.owns_with(|_| false));
        assert!(local(a, outside, gate));
        assert!(local(a, outside, truck));
        assert!(local(approach_area(yard).unwrap(), yard, gate));
        assert!(guard_area(outside).is_none());
        assert!(approach_area([-4550., -2985., 3.]).is_none());
        assert!(guard_area([-4557., -2967., 14.]).is_none());
    }

    #[test]
    fn watson_gate_covers_both_sides_of_the_entry_prompt_only() {
        let [x, y, z] = point(shopentry::WATSON_GATE);
        let yard = [-4591.60, -2925.75, 2.4];
        let outer_edge = [x + 3.5, y - 1.7, z];
        assert!((outer_edge[0] - WATSON_DRIVE[0]).hypot(outer_edge[1] - WATSON_DRIVE[1]) > 17.);
        let gate = approach_area(outer_edge).unwrap();
        assert_eq!(gate.site, Site::Way(WATSON));
        assert!(local(gate, outer_edge, yard));
        assert!(local(approach_area(yard).unwrap(), yard, outer_edge));
        assert!(guard_area([x + 5., y, z]).is_none());
        assert!(guard_area([x, y, z + 8.]).is_none());
        assert!(!gate.site.owns_with(|_| false));
    }

    #[test]
    fn gates_keep_their_deeds_and_interiors_do_not_gain_an_approach() {
        for &a in areas() {
            if let Some((guard, owner)) = a.perimeter() {
                assert!(guard >= a.radius && owner > 0.);
                assert!(a.search() >= 2. * guard + owner);
                assert_eq!(approach_area(a.at).map(|v| v.site), Some(a.site));
            } else {
                assert!(!a.exterior);
            }
        }
        let room = [-5365.56, 3490.00, 66.30];
        let suite = [-5360.31, 3480.52, 66.30];
        assert!(!local(approach_area(room).unwrap(), room, suite));
        assert!(!local(approach_area(suite).unwrap(), suite, room));
        assert!(approach_area([-28.6, -939.3, 65.]).is_none());
        // Walk up to the first parking bay, still outside its rectangle.
        let approach = [-65., 9., 1.95];
        assert!(guard_area(approach).is_none());
        assert_eq!(approach_area(approach).map(|v| v.site), Some(Site::Parking));
        assert!(approach_area([-65., 9., 12.]).is_none());
    }

    #[test]
    fn private_security_needs_both_the_model_and_the_guard_role() {
        assert_eq!(GUARD_GROUP, 0xb85c_6736);
        let roles = ["s_m_x_privatesecuritybodyguard_00", "s_m_x_aa_privatesecurityhigh_00",
            "s_m_x_aa_securityguard_00", "s_m_x_aa_privatesecurityhighend_00", "s_m_x_di_privatesecurity_00"];
        for (model, name) in SECURITY.into_iter().zip(roles) {
            assert_eq!(model, crate::shoprooms::mm3(name));
            assert!(guard_model(model));
            for area in areas() {
                assert!(area.site.accepts(model, GUARD_GROUP, false));
                assert!(!area.site.accepts(model, ALLY, true));
                assert!(!area.site.accepts(model, 0, true));
                assert!(!area.site.accepts(0, GUARD_GROUP, true));
            }
        }
        assert_eq!(LOW_BOUNCER, crate::shoprooms::mm3("s_m_x_aa_bouncerlow_00"));
        assert!(!Site::Way(WATSON).accepts(LOW_BOUNCER, BOUNCER.1, true));
        assert!(Site::Way(WATSON).accepts(GUARDS[PALMER].0, GUARD_GROUP, false));
    }

    #[test]
    fn model_and_group_both_required() {
        assert_eq!(ALLY, 0xa448_ef1c);
        assert_eq!(BOUNCER, (crate::shoprooms::mm3("s_m_m_aa_bouncerhigh_00"), 0x94a3_15b3));
        let names = ["kingfishers", "m7mara", "koltandassoc", "finalchapter", "polillanegra"];
        for (i, (model, group)) in GUARDS.into_iter().enumerate() {
            assert_eq!(model, crate::shoprooms::mm3(&format!("g_m_m_{}_grd_00", names[i])));
            let local = Site::Operation(i);
            assert!(local.accepts(model, group, false));
            assert!(!local.accepts(1, group, true));
            assert!(!local.accepts(model, 1, true));
            assert!(!local.accepts(model, ALLY, true));
            assert!(!Site::Parking.accepts(model, group, false));
            assert!(Site::Parking.accepts(model, group, true));
            assert_eq!(Site::Way(WATSON).accepts(model, group, false), i == PALMER);
        }
        let club = Site::Business(business::BUSINESSES[5].key);
        assert!(!club.accepts(BOUNCER.0, BOUNCER.1, false));
        assert!(club.accepts(BOUNCER.0, BOUNCER.1, true));
        assert!(!Site::Way(WATSON).accepts(BOUNCER.0, BOUNCER.1, true));
    }

    #[test]
    fn watson_compound_must_own_its_own_guards() {
        assert_eq!(COMPOUND, 0x70e9_7b95);
        assert_eq!(SAFEHOUSE_GUARD, crate::shoprooms::mm3("cmp_safeh_m_00"));
        for model in [SAFEHOUSE_GUARD, GUARDS[PALMER].0, POLILLA_MEMBERS[0]] {
            for t in [0x22, 0x23, 0x28] {
                assert!(compound_guard(COMPOUND, t, t, model, POLILLA));
                assert!(!compound_guard(COMPOUND, t, t + 1, model, POLILLA));
                assert!(!compound_guard(COMPOUND, t, t, model, ALLY));
                assert!(!compound_guard(0, t, t, model, POLILLA));
            }
            assert!(!compound_guard(COMPOUND, 0, 0, model, POLILLA));
        }
        assert!(!compound_guard(COMPOUND, 1, 1, SECURITY[0], POLILLA));
    }

    #[test]
    fn only_watson_owner_attacks_qualify_additional_polilla_models() {
        assert_eq!(POLILLA, 0x6548_cab1);
        let watson = Site::Way(WATSON);
        let names = ["g_m_m_polillanegra_00", "g_m_m_polillanegra_01",
            "g_m_m_polillanegra_02", "g_f_m_polillanegra_00"];
        for (model, name) in POLILLA_MEMBERS.into_iter().zip(names) {
            assert_eq!(model, crate::shoprooms::mm3(name));
            for area in areas() {
                let site = area.site;
                assert_eq!(site.candidate(model), site == watson);
                assert_eq!(site.accepts(model, POLILLA, true), site == watson);
                assert!(!site.accepts(model, POLILLA, false));
                for other in [0, GUARD_GROUP, ALLY, GUARDS[0].1] {
                    assert!(!site.accepts(model, other, true));
                }
            }
        }
        for unrelated in [0, crate::shoprooms::mm3("g_m_m_polillanegra_ldr_00")] {
            assert!(!watson.candidate(unrelated));
            assert!(!watson.accepts(unrelated, POLILLA, true));
        }
    }

    #[test]
    fn sunrise_patrol_covers_approach_stock_and_exit() {
        let mut dock = Dock::default();
        let [x,y,z] = point(shopempire::OPS[0].spot);
        let shooter = [-3415.7, -4497.2, 2.6];
        let model = 0xc678_1efa_67d2_dae7;
        let post = [-3561.0, -4456.6, 1.9];
        // Last visit streamed the stock at 80 m, but never activated
        // the former 42 m owner check. Include both directions and the
        // far-side posts outside the original player-centred search.
        for metres in [165., 140., 100., 82., 76., 52., 41., 20., 0., 76., 120., 160.] {
            let player = [x,y+metres,z];
            let patrol = Patrol::at(player);
            let owned = patrol.area.filter(|a| a.site == SUNRISE);
            let active = patrol.permitted(owned, true, player);
            let inside = metres <= PARK_APPROACH;
            if inside {
                assert!(dock.needs_patrol(player));
                assert_eq!(patrol.operation().map(|a| a.site), Some(SUNRISE));
                assert!(patrol.permitted(None, true, player).is_none());
                assert!(patrol.permitted(owned, false, player).is_none());
                dock.truce_status = Some((SUNRISE, true, true));
            }
            for (at, m) in [(shooter, model), (post, GUARDS[0].0)] {
                let verified = active.is_some_and(|a| park_post(a.site, m, at))
                    && park_role(0x22, 0x22, GUARDS[0].1, false);
                let guard = patrol.guard(active, player, at, verified);
                assert_eq!(guard.is_some(), inside, "{metres} metres, {at:?}");
                if metres > 42. && inside {
                    assert!(patrol.park_only);
                    assert!(patrol.guard(active, player, [x,y,z], false).is_none());
                }
            }
        }
        assert!(dock.needs_patrol([x,y+160.,z])); // final pass for restoration
        dock.truce_status = None;
        assert!(!dock.needs_patrol([x,y+160.,z]));
    }

    #[test]
    fn sunrise_truce_before_stock_streams_in_from_any_direction() {
        let [x,y,z] = point(shopempire::OPS[0].spot);
        for degree in 0..360 {
            let (dx,dy) = (degree as f32).to_radians().sin_cos();
            for r in [40., 60., 80., 100., 125.] {
                let pos = [x + dx*r, y + dy*r, z+1.];
                let p = Patrol::at(pos);
                assert_eq!(p.operation().map(|a| a.site), Some(SUNRISE), "at {pos:?}, heading {degree}");
            }
        }
        assert!(Patrol::at([x,y+75.,z+30.]).operation().is_none());
        assert!(Patrol::at([x,y+180.,z]).operation().is_none());
    }

    #[test]
    fn sunrise_logged_shooters_are_in_scope_only_for_the_park_controller() {
        let owner = [-3465.3, -4474.0, 3.3];
        let area = approach_area(owner).unwrap();
        assert_eq!(area.site, SUNRISE);
        for (model, pos) in [
            (0xc678_1efa_67d2_dae7, [-3468.9, -4469.3, 3.2]),
            (0x259b_29e8_7849_afee, [-3465.1, -4473.8, 3.2]),
            (0x9bf5_4474_92ae_efe2, [-3427.6, -4502.6, 2.5]),
            (0xc678_1efa_67d2_dae7, [-3415.7, -4497.2, 2.6]),
        ] {
            assert!(dist(owner, pos) < area.search());
            assert!(park_post(area.site, model, pos));
            assert!(!park_post(Site::Operation(1), model, pos));
        }
        // This post, previously excluded, belongs to the same controller.
        assert!(park_post(SUNRISE, GUARDS[0].0, [-3561.0, -4456.6, 1.9]));
        assert!(!park_post(SUNRISE, GUARDS[0].0, [-3592.0, -4494.4, 3.0]));
        assert!(!park_post(SUNRISE, GUARDS[0].0, [-3478., -4494., 15.]));
        assert!(park_post(SUNRISE, 0x72fa_12a8_666e_fef6, [-3466.2,-4470.2,2.7]));
        assert!(park_role(0x24, 0x24, 0x0072_a73d, false));
        assert!(park_role(0x51, 0x51, 0x0072_a73d, false));
        assert!(!park_role(0x51, 0x24, 0x0072_a73d, false));
        assert!(!park_role(0, 0, GUARDS[0].1, true));
        assert!(!park_role(0x24, 0x24, GUARDS[1].1, false));
        assert!(!park_role(0x24, 0x24, ALLY, false));
        assert!(park_role(0x24, 0x24, ALLY, true));
        assert_eq!(park_thread_for(Some((2, 0x24)), 2), Some(0x24));
        assert_eq!(park_thread_for(Some((2, 0x24)), 3), None);
        assert_eq!(park_thread_for(None, 2), None);
    }

    #[test]
    fn park_guard_ownership_is_limited_to_one_world_and_role() {
        let mut dock = Dock::default();
        let c = Change { site: SUNRISE, group: GUARDS[0].1, blocked_by_us: false,
            last_cancel: None, health: Some(100), park_thread: Some(0x24) };
        assert!(c.reset(SUNRISE, GUARDS[0].1));
        assert!(!c.reset(SUNRISE, GUARDS[1].1));
        assert!(c.applies(SUNRISE, ALLY));
        assert!(!c.applies(Site::Operation(1), ALLY));
        dock.changed.insert(([1, 2], GUARDS[0].0), c);
        assert!(dock.current(1, true));
        assert!(dock.changed.is_empty());
    }

    #[test]
    fn sunrise_fence_is_covered_before_crossing_without_extending_the_deed() {
        let op = Site::Operation(0);
        let pickup = point(shopempire::OPS[0].spot);
        let trailer = [-3494.15, -4516.91, 3.26];
        let approach = [trailer[0], trailer[1] - 36., 5.5];
        let resident = [trailer[0], trailer[1] - 19., 3.];
        assert!(dist(pickup, resident) > 30.);
        assert!(locate(resident).is_none());
        assert!(guard_area(approach).is_none());
        let a = approach_area(approach).unwrap();
        assert_eq!(a.site, op);
        assert!(Dock::default().needs_patrol(approach));
        assert!(local(a, approach, resident));
        assert!(local(a, approach, pickup));
        assert!(local(guard_area(pickup).unwrap(), pickup, resident));
        assert!(!local(a, approach, approach)); // margin is only for the player
        assert!(!local(a, approach, [resident[0], resident[1], resident[2]+10.]));
        assert_ne!(approach_area([trailer[0], trailer[1] - 50., 3.]).map(|a| a.site), Some(op));
    }

    #[test]
    fn alert_override_only_for_this_sites_guard_attacking_owner() {
        let site = Site::Operation(0);
        let model = GUARDS[0].0;
        assert!(site.attacking_guard(model, 1234, true));
        assert!(!site.attacking_guard(model, 1234, false));
        assert!(!site.attacking_guard(GUARDS[1].0, 1234, true));
        assert!(!site.attacking_guard(model, ALLY, true));
        assert!(!Site::Operation(5).attacking_guard(model, 1234, true));
        assert!(!Site::Way(WATSON).attacking_guard(model, 1234, true));
    }

    #[test]
    fn crossing_a_fence_or_receiving_fire_is_not_provocation() {
        let mut c = Change { site: Site::Operation(0), group: GUARDS[0].1, blocked_by_us: true,
            last_cancel: None, health: None, park_thread: None };
        assert!(!c.provocation(Some(90), true)); // no earlier sample
        c.health = Some(90);
        assert!(!c.provocation(Some(90), true)); // mutual combat flag only
        assert!(!c.provocation(Some(80), false));
        assert!(!c.provocation(None, true));
        assert!(c.provocation(Some(80), true));
        assert!(c.cancel_attack(true, 100));
        assert!(!c.cancel_attack(true, 349));
        assert!(c.cancel_attack(true, 350));
    }

    #[test]
    fn owner_truce_is_local_to_the_matching_faction() {
        for (i, &(_, group)) in GUARDS.iter().enumerate() {
            let site = Site::Operation(i);
            let at = point(shopempire::OPS[i].spot);
            let area = guard_area(at).unwrap();
            assert_eq!(area.site, site);
            assert!(site.resident(99, group));
            assert!(!site.resident(0, group));
            assert!(!site.resident(99, ALLY));
            assert!(!Site::Operation((i + 1) % 5).resident(99, group));
            assert!(!Site::Parking.resident(99, group));
            assert!(local(area, at, at));
            assert!(!local(area, at, [at[0]+150., at[1], at[2]]));
        }
    }

    #[test]
    fn retry_persistent_attacks_on_owned_grounds_and_forget_old_world_handles() {
        let mut change = Change { site: Site::Operation(PALMER), group: POLILLA, blocked_by_us: true, last_cancel: None, health: None, park_thread: None };
        assert!(!change.cancel_attack(false, 0));
        assert!(change.cancel_attack(true, 100));
        assert!(!change.cancel_attack(true, 101));
        assert!(change.cancel_attack(true, 3_000));
        assert!(!change.cancel_attack(false, 3_100));
        change.site = Site::Way(WATSON);
        assert!(change.cancel_attack(true, 3_200));
        assert!(!change.cancel_attack(true, 4_699));
        assert!(change.cancel_attack(true, 4_700));
        assert!(!change.cancel_attack(false, 4_800));
        assert!(change.cancel_attack(true, 4_900));
        assert!(change.applies(Site::Way(WATSON), ALLY));
        assert!(!change.applies(Site::Operation(PALMER), ALLY));
        assert!(!change.applies(Site::Way(WATSON), change.group));
        assert!(change.reset(Site::Way(WATSON), change.group));
        assert!(!change.reset(Site::Way(WATSON), ALLY));
        assert!(!change.reset(Site::Way(WATSON), 0));
        assert!(!change.reset(Site::Operation(PALMER), change.group));
        let mut dock = Dock::default();
        dock.next_watson_sample = 5_000;
        dock.changed.insert(([1, 2], GUARDS[PALMER].0), change);
        assert!(dock.current(0, true));
        assert_eq!(dock.changed.len(), 1);
        assert!(dock.current(1, true));
        assert!(dock.changed.is_empty());
        assert_eq!(dock.next_watson_sample, 0);
        assert!(!dock.current(1, false));
    }
}
