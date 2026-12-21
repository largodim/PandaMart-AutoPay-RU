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
            Site::Operation(PALMER) => 140.,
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
        if d <= area.radius && d < best {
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
    // Full handle and model. Never restore a group on a reused handle.
    changed: HashMap<(Ped, u64), Change>,
}

struct Change {
    site: Site,
    group: u32,
    blocked_by_us: bool,
    last_cancel: Option<u64>,
}

impl Change {
    fn cancel_attack(&mut self, fighting: bool, now: u64) -> bool {
        if !fighting {
            self.last_cancel = None;
            return false;
        }
        // A task can survive the group change (Palmer census, 102358).
        // Retry only if the Watson guard still targets this owner. Do
        // not interrupt ordinary tasks on each room tick.
        if let Some(last) = self.last_cancel {
            if self.site != Site::Way(WATSON) || now.saturating_sub(last) < 1_500 {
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
    fn current(&mut self, generation: u64, ready: bool) -> bool {
        // World handles cannot be used after a load, even on a same-save reload.
        if self.generation != generation || !ready {
            self.changed.clear();
            self.next_scan = 0;
            self.next_watson_sample = 0;
            CHECK_COMPOUND_UNTIL.store(0, Ordering::Relaxed);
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
        let owned = unsafe { owner_area(image, me, pos) };
        self.next_scan = now + if owned.is_some() { 95 } else { 200 };
        // A missing classification call must not look like an ambient character.
        if [super::PED_POOL, super::ENTITY_HANDLE, DOES_ENTITY_EXIST, GET_ENTITY_MODEL,
            GET_REL, SET_REL, IS_A_PLAYER, IS_MISSION_ENTITY, ENTITY_SCRIPT, IS_PED_A_COP, DEAD_OR_DYING,
            CUTSCENE, IN_COMBAT, super::CLEAR_PED_TASKS_NOW, EVENTS_BLOCKED, BLOCK_EVENTS]
            .iter().any(|&a| image + a == 0) {
            return;
        }
        // SAFETY: maker thread. Recheck the full handle and model before
        // touching a guard and again before returning it to the title.
        unsafe {
            let free = call(image + CUTSCENE, &[])[0] & 255 == 0
                && !crate::shophud::title_objective_shows(image)
                && call(image + DEAD_OR_DYING, &[me[0], me[1], 1])[0] & 255 == 0;
            let active = owned.filter(|_| free);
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
                for (ped, model, at) in people_within(image, pos, reach) {
                    if ped == me || model == 0 { continue; }
                    let guard = active.filter(|&a| local(a, pos, at));
                    let near_room = inside.is_some_and(|(_, _, center, r)| dist(center, at) <= r);
                    if (near_room || guard.is_some())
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
                    let Some(area) = guard else { continue };
                    let site = area.site;
                    let label = site.label();
                    let candidate = site.candidate(model);
                    if !candidate && !sample { continue; }
                    let eligible = candidate && ambient(image, ped, model);
                    // Sample exclusions on the owned grounds so an actual
                    // story encounter can be distinguished from a missed
                    // ambient role. Never change a scripted character.
                    if !eligible && (!sample || call(image + DOES_ENTITY_EXIST, &ped)[0] & 255 == 0
                        || call(image + GET_ENTITY_MODEL, &ped)[0] != model) {
                        continue;
                    }
                    let key = (ped, model);
                    let fighting = call(image + IN_COMBAT, &[ped[0], ped[1], me[0], me[1]])[0] & 255 != 0;
                    let group = call(image + GET_REL, &ped)[0] as u32;
                    if !eligible || (!previous.contains_key(&key) && !site.accepts(model, group, fighting)) {
                        if sample && fighting {
                            let mission = call(image + IS_MISSION_ENTITY, &ped)[0] & 255;
                            let script = call(image + ENTITY_SCRIPT, &ped)[0] as u32;
                            let cop = call(image + IS_PED_A_COP, &ped)[0] & 255;
                            tracing::info!("watson: excluded attacker {model:#018x} group {group:08x} mission {mission} script {script:08x} cop {cop} owner {pos:.2?} at {at:.2?}");
                        }
                        continue;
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
                        if (old.blocked_by_us || (site == Site::Way(WATSON) && fighting))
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
                            continue;
                        }
                        if !blocked {
                            call(image + BLOCK_EVENTS, &[ped[0], ped[1], 1]);
                        }
                        let after = call(image + EVENTS_BLOCKED, &ped)[0] & 255 != 0;
                        tracing::info!("{label}: local {model:#018x} group {group:08x} now friendly to owner, events blocked {blocked} -> {after}, owner {pos:.2?} guard {at:.2?}");
                        Change { site, group, blocked_by_us: !blocked && after, last_cancel: None }
                    };
                    if change.cancel_attack(fighting, now) {
                        call(image + super::CLEAR_PED_TASKS_NOW, &[ped[0], ped[1], 0, 0]);
                        tracing::info!("{label}: local {model:#018x} stopped fighting owner");
                    }
                    self.changed.insert(key, change);
                }
            }
            // Either party left, ownership changed or a story event started.
            // A script that took over the character owns its new assignments.
            for ((ped, model), change) in previous {
                if !ambient(image, ped, model) {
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
    fn retry_persistent_attacks_only_at_watson_and_forget_old_world_handles() {
        let mut change = Change { site: Site::Operation(PALMER), group: POLILLA, blocked_by_us: true, last_cancel: None };
        assert!(!change.cancel_attack(false, 0));
        assert!(change.cancel_attack(true, 100));
        assert!(!change.cancel_attack(true, 3_000));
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
