//! My Vehicles (including the valet shortcut) owns the purchase, fee,
//! driver and spawn. Only a newly deployed, serial-verified personal
//! watercraft is eligible for one automatic correction. An owner can
//! explicitly recall an existing boat to their dock. Never move the player.
use super::{Addr, BERTHS, YACHTS, call, flat, on_boat, place, unplace};
use crate::shopphotos::water;
use crate::shoprooms::ray;

type Point = [f32; 3];
type Handle = [u64; 2];
type Order = ([u32; 4], u32);
const PASSENGERS: Addr = Addr(0x4a8_4370);
const DROP_WINDOW: u64 = 30_000;

const BOATS: [(u32, &str); 7] = [
    (0x4100_255f, "dinghy"),
    (0x3699_e536, "marquis"),
    (0x1499_747f, "seashark"),
    (0x090e_2137, "squalo"),
    (0xaa1f_d368, "submersible"),
    (YACHTS[0].key, YACHTS[0].model),
    (YACHTS[1].key, YACHTS[1].model),
];

pub(crate) fn catalogue_boat(model: &str) -> bool {
    BOATS.iter().any(|(_, name)| model.eq_ignore_ascii_case(name))
}

pub(crate) fn boat_spec(key: u32) -> bool {
    BOATS.iter().any(|b| b.0 == key)
}

#[derive(Default)]
pub(crate) struct Watch {
    personal: Vec<Order>,
    visit: Option<Visit>,
    parked: Vec<Order>,
    waiting: Vec<Drop>,
}

struct Visit {
    at: Point,
    last: u64,
    samples: u8,
    absent: Vec<Order>,
    dispatch: Option<u64>,
}

struct Drop {
    born: Option<Handle>,
    order: Order,
    until: u64,
    dry: Option<(Handle, Point, u64)>,
}

#[derive(Debug, PartialEq)]
enum Decision {
    Wait,
    Leave,
    Correct,
}

impl Drop {
    fn sample(&mut self, now: u64, h: Handle, pos: Point, eligible: bool) -> Decision {
        if now >= self.until || !eligible || !pos.iter().all(|x| x.is_finite()) {
            return Decision::Leave;
        }
        // Two independent checks. Never re-arm on a different handle,
        // an occupied/moving craft, a wet sample or a later beaching.
        match self.dry {
            None => {
                self.dry = Some((h, pos, now));
                Decision::Wait
            }
            Some((first, at, t))
                if first != h || super::super::dist(pos, at) > 0.6 || now.saturating_sub(t) > 4_000 =>
            {
                Decision::Leave
            }
            Some((_, _, t)) if now < t + 1_000 => Decision::Wait,
            Some(_) => Decision::Correct,
        }
    }
}

impl Watch {
    pub(crate) fn refresh(&mut self, now: u64, cars: impl Iterator<Item = ([u32; 4], u32, bool)>) {
        // Supplied after registration has validated the inventory, parent,
        // item, property, slot, vehicle serial and purchase count. Reset with
        // registration on every save generation or player inventory change.
        let mut parked = Vec::new();
        let mut active = Vec::new();
        for (guid, key, personal) in cars {
            if boat_spec(key) {
                if personal {
                    active.push((guid, key));
                } else {
                    parked.push((guid, key));
                }
            }
        }
        self.waiting.retain(|d| now < d.until && active.contains(&d.order));
        self.personal.clone_from(&active);
        for order in active {
            if self.parked.contains(&order) && !parked.contains(&order) && !self.expects(order.0, order.1) {
                self.waiting.push(Drop {
                    order,
                    until: now + DROP_WINDOW,
                    dry: None,
                    born: None,
                });
                tracing::info!(
                    "boat delivery: new personal item {:08x}:{:08x} spec {:08x}",
                    order.0[2],
                    order.0[3],
                    order.1
                );
            }
        }
        self.parked = parked;
    }

    // Personal storage can already hold the requested craft. An ordinary
    // close or a reload must never arm a boat already parked by the player.
    pub(crate) fn phone(&mut self, now: u64, player: Point) {
        use larp_hle::settings::shop::{screen, Screen};
        use crate::shopphonepage::{vehicle_request_ms, MY_VEHICLES};
        if self.personal.is_empty() {
            self.visit = None;
            return;
        }
        let page = screen();
        let mut listed = Vec::new();
        if page == Screen::App(MY_VEHICLES) {
            for &order in &self.personal {
                if crate::shopvalet::vehicle_model(order.1)
                    .is_some_and(|model| crate::shop::phone_row_of(model as u32).is_some()) {
                    listed.push(order);
                }
            }
        }
        self.update_visit(now, player, listed, page == Screen::Away, vehicle_request_ms());
    }

    fn update_visit(&mut self, now: u64, player: Point, listed: Vec<Order>, away: bool, closed: u64) {
        if !listed.is_empty() {
            let v = self.visit.get_or_insert_with(|| Visit {
                at: player, last: now, absent: listed.clone(), samples: 0, dispatch: None,
            });
            if v.dispatch.is_some() || now.saturating_sub(v.last) > 3000 || super::super::dist(v.at, player) > 5. {
                self.visit = None;
                return;
            }
            v.last = now;
            v.samples = v.samples.saturating_add(1);
            v.absent.retain(|o| listed.contains(o));
        } else if let Some(v) = &mut self.visit {
            if !away || closed == 0 || closed < v.last || now.saturating_sub(closed) > 4500
                || closed.saturating_sub(v.last) > 3000 || v.samples < 2
                || super::super::dist(v.at, player) > 5. {
                self.visit = None;
            } else {
                v.dispatch = Some(closed);
                v.absent.retain(|o| self.personal.contains(o));
            }
        }
    }

    fn first_appearance(&mut self, order: Order) -> bool {
        let Some(v) = &mut self.visit else { return false };
        if !v.absent.contains(&order) { return false; }
        // Seeing a boat while browsing excludes it from this entire request.
        v.absent.retain(|o| *o != order);
        if v.dispatch.is_none() { return false; }
        self.visit = None;
        true
    }

    pub(crate) fn pending(&self) -> bool {
        !self.waiting.is_empty() || self.visit.as_ref().is_some_and(|v| !v.absent.is_empty())
    }

    pub(crate) fn expects(&self, guid: [u32; 4], key: u32) -> bool {
        self.waiting.iter().any(|d| d.order == (guid, key))
            || self.visit.as_ref().is_some_and(|v| v.absent.contains(&(guid, key)))
    }

    /// # Safety
    /// Called by the delivery watcher on the maker thread with a current,
    /// uniquely tied live handle in this save's active personal inventory.
    pub(crate) unsafe fn poll(
        &mut self,
        image: usize,
        generation: u64,
        now: u64,
        order: Order,
        h: Handle,
        player: Point,
        pos: Point,
        near: &[(u64, Point, usize)],
    ) {
        if !self.waiting.iter().any(|d| d.order == order) {
            if !self.first_appearance(order) { return; }
            // These checks are extra to the existing live handle, personal
            // inventory, serial, model and item checks in delivered_boat.
            if image + super::IS_MISSION_ENTITY == 0 || image + super::POPULATION_TYPE == 0
                || unsafe { call(image + super::IS_MISSION_ENTITY, &h)[0] & 255 == 0
                    || call(image + super::POPULATION_TYPE, &h)[0] as u32 != 8 }
            {
                return;
            }
            tracing::info!("boat delivery: requested personal item {:08x}:{:08x} spec {:08x}", order.0[2], order.0[3], order.1);
            self.waiting.push(Drop { order, until: now + 9000, dry: None, born: None });
        }
        let Some(i) = self.waiting.iter().position(|d| d.order == order) else {
            return;
        };
        let key = order.1;
        let yacht = YACHTS.iter().position(|y| y.key == key);
        // SAFETY: the caller checked this handle and item on the same thread.
        unsafe {
            if image + super::IN_WATER == 0 {
                self.waiting.swap_remove(i);
                return;
            }
            let wet = call(image + super::IN_WATER, &h)[0] & 255 != 0;
            // The first pose can be a placeholder at the player's feet with
            // IN_WATER true, even for the road drop. Verify occupants now,
            // then sample terrain once the game has placed the same hull.
            let first = self.waiting[i].born;
            if first.is_none() {
                self.waiting[i].born = Some(h);
                if unoccupied(image, h) { return; }
            }
            let empty = first.is_none_or(|seen| seen == h) && unattended(image, h);
            let eligible = empty && solid_ground(image, pos, wet);
            let decision = self.waiting[i].sample(now, h, pos, eligible);
            tracing::info!("boat delivery: sample {key:08x} at {pos:.1?}, wet {wet} empty {empty} dry {eligible} {decision:?}");
            if decision == Decision::Wait {
                return;
            }
            self.waiting.swap_remove(i);
            if !crate::modsave::ready() || crate::modsave::generation() != generation {
                return;
            }
            let mut world = super::WORLD.lock().unwrap_or_else(|e| e.into_inner());
            world.for_save(generation);
            if decision == Decision::Leave {
                // The title already delivered it in water. Associate the
                // verified yacht for crew/decor without changing its physics.
                if wet && empty && !eligible && let Some(model) = crate::shopvalet::vehicle_model(key) {
                    crate::shopvalet::collect(generation, crate::shopmap::Collection::Boat, h, model);
                }
                if let Some(y) = yacht.filter(|_| wet && !eligible) {
                    world.his = Some((h, y));
                }
                tracing::info!("boat delivery: spec {key:08x} left in place, wet {wet} unattended {empty}");
                return;
            }
            let size = hull(key);
            let target = landing(player, size, |point, yaw| {
                if near.iter().any(|&(model, at, _)| {
                    if at == pos || flat(at, point) >= size.length + 16. {
                        return false;
                    }
                    flat(at, point) < size.length + 5. || YACHTS.iter().any(|y| super::mm3(y.model) == model)
                }) {
                    return None;
                }
                let top = depth(image, point, size)?;
                footprint([point[0], point[1], top], yaw, size, |p| depth(image, p, size)).then_some(top)
            });
            let Some((at, yaw, location)) = target else {
                world.notice = Some(("No clear water nearby. Request your boat near a marina.".into(), 0));
                tracing::info!("boat delivery: spec {key:08x} no clear water near {player:.1?}");
                return;
            };
            if !unattended(image, h)
                || !solid_ground(image, pos, call(image + super::IN_WATER, &h)[0] & 255 != 0)
                || crate::modsave::generation() != generation
                || !crate::modsave::ready()
            {
                return;
            }
            let actual = move_hull(image, h, at, yaw);
            tracing::info!("boat delivery: spec {key:08x} from {pos:.1?} to {at:.1?}, read back {actual:.1?}");
            if !actual.iter().all(|n| n.is_finite()) || super::super::dist(actual, at) > 2. {
                return;
            }
            if let Some(model) = crate::shopvalet::vehicle_model(key) {
                crate::shopvalet::collect(generation, crate::shopmap::Collection::Boat, h, model);
            }
            if let Some(y) = yacht {
                world.his = Some((h, y));
                world.settle = Some((h, y, crate::shop::now_ms(), 0, false));
            }
            world.notice = Some((format!("Boat pickup at {location}, {:.0} m away.", flat(at, player)), 0));
        }
    }
}

/// # Safety
/// Caller verified the live, empty hull, the destination and all handlers.
unsafe fn move_hull(image: usize, h: Handle, at: Point, yaw: f32) -> Point {
    let q = place(at);
    let r = place([0., 0., yaw]);
    // SAFETY: as above. Move only the existing handle, never a new craft.
    unsafe {
        call(image + super::REQUEST_COLLISION, &[q[0], q[1]]);
        call(image + super::SET_COORDS, &[h[0], h[1], q[0], q[1], 0, 0, 0, 0, 0]);
        call(image + super::SET_ROTATION, &[h[0], h[1], r[0], r[1], 2, 1]);
        unplace(&call(image + super::GET_COORDS, &[h[0], h[1], 1]))
    }
}

fn at_island(player: Point) -> bool {
    use crate::shopisland::{RADIUS, SITE};
    use crate::shoprooms::islandclear::on_dock;
    player.iter().all(|v| v.is_finite()) && (0.0..=15.).contains(&player[2])
        && (flat(player, SITE) <= RADIUS || on_dock(player))
}

// Broadside to the tip of the pier. Keep even the widest hull outside
// the pontoon. A busy or shallow berth is never a reason to force a move.
fn dock_berth(size: Hull, mut clear: impl FnMut(Point, f32) -> Option<f32>) -> Option<(Point, f32)> {
    let [x, y, _] = crate::shoprooms::islandclear::PIER_END;
    let yaw = std::f32::consts::FRAC_PI_2;
    for margin in [1.0, 4.0, 9.0] {
        let p = [x, y - size.width - margin, 0.];
        if let Some(z) = clear(p, yaw).filter(|z| z.is_finite()) {
            return Some(([p[0], p[1], z + 0.5], yaw));
        }
    }
    None
}

fn same_boat(inv: u32, id: [u32; 4], tie: (u32, [u32; 4])) -> bool {
    inv == tie.0 && id[2..] != [0; 2] && id[2..] == tie.1[2..]
}

/// Only called by the owner's explicit Call valet action, never by a
/// world tick or the stock phone. False leaves the normal Request intact.
///
/// # Safety
/// On the shop script thread with its current player and inventory.
pub(crate) unsafe fn recall(image: usize, generation: u64, me: Handle, inv: u32, key: u32) -> bool {
    use crate::{modsave, shopisland, shoprooms};
    use crate::shop::registration::active_purchase;
    if !boat_spec(key) || !shopisland::has(shopisland::DOCK)
        || [super::GET_COORDS, super::IN_ANY_VEHICLE, shoprooms::ENTITY_HANDLE, shoprooms::LOS_PROBE, shoprooms::SHAPE_RESULT]
            .iter().any(|&a| image + a == 0)
    {
        return false;
    }
    let Some(model) = crate::shopvalet::vehicle_model(key) else { return false };
    let last = crate::shopphonepage::vehicle_request_ms();
    if last != 0 && crate::shop::now_ms().saturating_sub(last) < DROP_WINDOW {
        return false;
    }
    // SAFETY: one on-demand scan of live entities. Match both inventory
    // identity words as well as the exact model. A garage entry alone,
    // an ambiguous tie or an unstreamed boat cannot authorize a recall.
    unsafe {
        let player = unplace(&call(image + super::GET_COORDS, &[me[0], me[1], 1]));
        if !at_island(player) || call(image + super::IN_ANY_VEHICLE, &[me[0], me[1], 0, 0, 0])[0] & 255 != 0 {
            return false;
        }
        let Some(id) = active_purchase(image, inv, key) else { return false };
        let pool = shoprooms::vehicles_near(image, player, 25_000.);
        let mut matches = pool.iter().filter_map(|&(m, pos, entry)| {
            if m != model { return None; }
            let h = shoprooms::entity_handle(image, entry);
            (h != [0; 2] && same_boat(inv, id, shoprooms::lot::tie(image, h))).then_some((h, pos, entry))
        });
        let Some((h, pos, entry)) = matches.next() else {
            tracing::info!("boat recall: no live personal hull for {key:08x}, leaving Request to My Vehicles");
            return false;
        };
        if matches.next().is_some() || !unattended(image, h) {
            return false;
        }
        let size = hull(key);
        let Some((at, yaw)) = dock_berth(size, |p, heading| {
            if pool.iter().any(|&(_, q, e)| e != entry && flat(p, q) < size.length + 16.) {
                return None;
            }
            let water = depth(image, p, size)?;
            footprint([p[0], p[1], water], heading, size, |q| depth(image, q, size)).then_some(water)
        }) else { return false };
        let Ok(mut world) = super::WORLD.try_lock() else { return false };
        if !modsave::ready() || modsave::generation() != generation || !shopisland::has(shopisland::DOCK)
            || active_purchase(image, inv, key) != Some(id) || !unattended(image, h)
            || !same_boat(inv, id, shoprooms::lot::tie(image, h))
        {
            return false;
        }
        world.for_save(generation);
        let yacht = YACHTS.iter().position(|y| y.key == key);
        if yacht.is_some() && (!world.crew.is_empty() || !world.decor.is_empty() || world.held.is_some() || world.settle.is_some()) {
            return false;
        }
        let actual = move_hull(image, h, at, yaw);
        tracing::info!("boat recall: spec {key:08x} at {pos:.1?} to Panda Key {at:.1?}, read back {actual:.1?}");
        let message = if actual.iter().all(|v| v.is_finite()) && shoprooms::dist(actual, at) <= 2. {
            crate::shopvalet::collect(generation, crate::shopmap::Collection::Boat, h, model);
            if let Some(y) = yacht {
                world.his = Some((h, y));
                world.settle = Some((h, y, crate::shop::now_ms(), 0, false));
            }
            "Your boat is at the south end of the Panda Key dock."
        } else {
            "Could not confirm the boat's position. Check its marker."
        };
        drop(world);
        larp_hle::settings::shop::status(message);
        // After a move attempt never also dispatch a second, paid delivery.
        true
    }
}

/// An attached, occupied or moving boat cannot be a stranded drop.
unsafe fn unattended(image: usize, h: Handle) -> bool {
    // SAFETY: same checked handle. A new spawn can settle before the
    // first dry sample, but both samples and the move require a full stop.
    unsafe { unoccupied(image, h) && f32::from_bits(call(image + super::SPEED, &h)[0] as u32).abs() <= 0.4 }
}

unsafe fn unoccupied(image: usize, h: Handle) -> bool {
    // SAFETY: called inside poll with its current entity.
    unsafe {
        if [
            super::DOES_EXIST,
            super::IS_ATTACHED,
            super::SPEED,
            super::PED_IN_SEAT,
            super::IN_WATER,
            PASSENGERS,
            super::SET_COORDS,
            super::SET_ROTATION,
            super::REQUEST_COLLISION,
            super::GET_COORDS,
        ]
        .iter()
        .any(|&a| image + a == 0)
        {
            return false;
        }
        if call(image + super::DOES_EXIST, &h)[0] & 255 == 0 {
            return false;
        }
        let seats = call(image + PASSENGERS, &h)[0] as i32;
        (0..=16).contains(&seats)
            && call(image + super::IS_ATTACHED, &h)[0] & 255 == 0
            && (-1..seats).all(|seat| {
                let ped = call(image + super::PED_IN_SEAT, &[h[0], h[1], u64::from(seat as u32)]);
                ped[0] == 0 && ped[1] == 0
            })
    }
}

// A title delivery on a beach can be flagged wet at z=2.2. Require a
// solid street or bank above the local surface before overriding that flag.
fn on_land(z: f32, wet: bool, floor: f32, surface: Option<f32>) -> bool {
    if !floor.is_finite() || !(z - 4.0..=z + 0.5).contains(&floor) {
        return false;
    }
    match surface {
        Some(top) => floor >= top && (!wet || (floor > top + 0.3 && z > top + 1.)),
        None => !wet,
    }
}

unsafe fn solid_ground(image: usize, [x, y, z]: Point, wet: bool) -> bool {
    // SAFETY: map rays only. A brief dry frame over open water is not land.
    let Some((_, ground)) = (unsafe { ray(image, [x, y, z + 2.], [x, y, z - 4.], 1) }) else {
        return false;
    };
    // SAFETY: the title's existing water query above the source point.
    on_land(z, wet, ground[2], unsafe { water(image, x, y, z + 10.) })
}

#[derive(Clone, Copy)]
struct Hull {
    length: f32,
    width: f32,
    depth: f32,
    height: f32,
}

fn hull(key: u32) -> Hull {
    // Half extents with clearance, including the Marquis mast.
    match key {
        0x1499_747f => Hull {
            length: 3.,
            width: 1.5,
            depth: 1.,
            height: 3.,
        },
        0x4100_255f | 0x090e_2137 => Hull {
            length: 7.,
            width: 3.,
            depth: 1.8,
            height: 5.,
        },
        0x3699_e536 => Hull {
            length: 12.,
            width: 4.,
            depth: 3.,
            height: 28.,
        },
        0xaa1f_d368 => Hull {
            length: 6.,
            width: 3.,
            depth: 4.,
            height: 6.,
        },
        _ => Hull {
            length: 16.,
            width: 5.,
            depth: 3.,
            height: 12.,
        },
    }
}

unsafe fn depth(image: usize, [x, y, _]: Point, size: Hull) -> Option<f32> {
    // SAFETY: existing water/terrain queries near the player. Require a
    // positive depth reading. Unstreamed or shallow sites are not candidates.
    unsafe {
        let top = water(image, x, y, 20.)?;
        let (_, hit) = ray(image, [x, y, top + size.height], [x, y, top - 50.], 1)?;
        (hit[2] <= top - size.depth).then_some(top)
    }
}

fn footprint(center: Point, yaw: f32, size: Hull, mut sound: impl FnMut(Point) -> Option<f32>) -> bool {
    let [_, _, surface] = center;
    let (l, w) = (size.length, size.width);
    [(l, 0.), (-l, 0.), (l, w), (l, -w), (-l, w), (-l, -w), (0., w), (0., -w)]
        .into_iter()
        .all(|(f, r)| sound(on_boat(center, yaw, [f, r, 0.])).is_some_and(|top| (top - surface).abs() <= 0.8))
}

fn landing(
    player: Point,
    size: Hull,
    mut clear: impl FnMut(Point, f32) -> Option<f32>,
) -> Option<(Point, f32, &'static str)> {
    // The surveyed berths take precedence only if nearby and currently
    // usable. Otherwise look outwards from shore, never at a street node.
    let mut try_point = |mut p: Point, yaw: f32, name: &'static str| {
        p[2] = clear(p, yaw)? + 0.5;
        Some((p, yaw, name))
    };
    for b in &BERTHS {
        let p = [b.boat[0], b.boat[1], 0.];
        if flat(player, p) <= 100. {
            if let Some(found) = try_point(p, b.boat[2].to_radians(), b.name) {
                return Some(found);
            }
        }
    }
    for d in [
        size.length + 7.,
        size.length + 20.,
        size.length + 38.,
        size.length + 60.,
    ] {
        for i in 0..12 {
            let yaw = (i as f32 * 30.).to_radians();
            let p = [player[0] - yaw.sin() * d, player[1] + yaw.cos() * d, 0.];
            if let Some(found) = try_point(p, yaw, "the waterfront") {
                return Some(found);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    const ID: [u32; 4] = [0x8000_0000, 0, 11, 17];

    #[test]
    fn recall_requires_the_island_or_its_pier_and_an_exact_inventory_tie() {
        let [x, y, _] = crate::shoprooms::islandclear::PIER_END;
        assert!(at_island(crate::shopisland::LANDING));
        assert!(at_island(crate::shopisland::SITE));
        assert!(at_island([x, y + 1., 2.]));
        assert!(!at_island([x + 20., y, 2.]));
        assert!(!at_island([x, y + 1., 40.]));
        assert!(!at_island([x, f32::NAN, 2.]));
        assert!(same_boat(7, ID, (7, [0, 1, 11, 17])));
        assert!(!same_boat(7, ID, (8, ID)));
        assert!(!same_boat(7, ID, (7, [0, 1, 10, 17])));
        assert!(!same_boat(7, ID, (7, [0, 1, 11, 18])));
        assert!(!same_boat(7, [0; 4], (7, [0; 4])));
    }

    #[test]
    fn every_recalled_hull_clears_the_pontoon_and_requires_open_water() {
        let [x, edge, _] = crate::shoprooms::islandclear::PIER_END;
        for (key, _) in BOATS {
            assert!(boat_spec(key));
            let size = hull(key);
            let (at, yaw) = dock_berth(size, |_, _| Some(0.25)).unwrap();
            assert_eq!(at[0], x);
            assert_eq!(at[2], 0.75);
            for f in [-size.length, size.length] {
                assert!(on_boat(at, yaw, [f, size.width, 0.])[1] <= edge - 0.99);
            }
            let (farther, _) = dock_berth(size, |p, _| (p[1] < at[1]).then_some(0.)).unwrap();
            assert!(farther[1] < at[1]);
            assert!(dock_berth(size, |_, _| None).is_none());
            assert!(dock_berth(size, |_, _| Some(f32::NAN)).is_none());
        }
        assert!(!boat_spec(0x31cd_4faf));
    }

    #[test]
    fn catalogue_models_include_both_yachts_and_the_jet_ski() {
        for (spec, name) in BOATS {
            assert_eq!(crate::shop::spec_item_of(name), Some(spec));
            assert_eq!(crate::shopvalet::vehicle_model(spec), Some(crate::shoprooms::mm3(name)));
            assert!(catalogue_boat(&name.to_uppercase()));
            let mut watch = Watch::default();
            watch.refresh(0, [(ID, spec, false)].into_iter());
            watch.refresh(1500, [(ID, spec, true)].into_iter());
            assert!(watch.expects(ID, spec), "{name}");
        }
        for name in ["cruiser", "seasparrow", "dodo", "sultan", "buzzard"] {
            assert!(!catalogue_boat(name));
        }
    }

    #[test]
    fn only_the_exact_new_personal_order_arms_once() {
        let mut watch = Watch::default();
        let key = YACHTS[0].key;
        let parked = (ID, key, false);
        let active = (ID, key, true);
        let another = ([0x8000_0000, 0, 11, 18], key, true);
        watch.refresh(0, [active].into_iter()); // load with boat already deployed
        watch.refresh(1500, [active].into_iter());
        assert!(!watch.pending());
        watch.refresh(3000, [parked].into_iter());
        watch.refresh(4500, [parked, another].into_iter());
        assert!(!watch.pending());
        watch.refresh(6000, [active, another].into_iter());
        assert!(watch.expects(ID, key));
        assert!(!watch.expects(ID, YACHTS[1].key));
        assert!(!watch.expects(another.0, key));
        watch.refresh(6000 + DROP_WINDOW, [active].into_iter());
        assert!(!watch.pending()); // cannot move it later when the player beaches it
        watch.refresh(40_000, [parked].into_iter());
        watch.refresh(41_500, [active].into_iter());
        assert!(watch.pending());
        watch.refresh(43_000, [parked].into_iter());
        assert!(!watch.pending());
        watch.refresh(44_500, [(ID, 0x2077_09b7, true)].into_iter());
        assert!(!watch.pending());
    }

    #[test]
    fn a_personal_resend_needs_a_real_dispatch_and_a_new_arrival() {
        let boat = (ID, YACHTS[0].key);
        let p = [10., 10., 1.];
        let start = || {
            let mut w = Watch::default();
            w.personal.push(boat);
            for t in [1200, 2700] { w.update_visit(t, p, vec![boat], false, 0); }
            w
        };
        for (away, stamp, at, t) in [
            (false, 3000, p, 4100), (true, 0, p, 4100), (true, 600, p, 4100),
            (true, 3000, [10., 25., 1.], 4100), (true, 3000, p, 9500),
        ] {
            let mut w = start();
            w.update_visit(t, at, vec![], away, stamp);
            assert!(!w.first_appearance(boat));
        }
        let mut w = start();
        assert!(!w.first_appearance(boat));
        w.update_visit(4100, p, vec![], true, 3000);
        assert!(!w.first_appearance(boat));
        let mut w = start();
        w.update_visit(4100, p, vec![], true, 3000);
        assert!(w.first_appearance(boat));
        assert!(!w.first_appearance(boat));
    }

    #[test]
    fn same_dry_empty_yacht_twice_before_correcting() {
        let p = [0., 0., 2.2];
        for y in &YACHTS {
            let new = || Drop {
                born: None,
                order: (ID, y.key),
                until: 30_000,
                dry: None,
            };
            let mut pending = new();
            assert_eq!(pending.sample(1_500, [1, 2], p, true), Decision::Wait);
            assert_eq!(pending.sample(1_500, [1, 2], p, true), Decision::Wait);
            assert_eq!(pending.sample(3_000, [1, 2], p, true), Decision::Correct);
            assert_eq!(new().sample(1_500, [1, 2], p, false), Decision::Leave);
            assert_eq!(pending.sample(3_000, [1, 2], p, false), Decision::Leave);
            assert_eq!(pending.sample(3_000, [1, 3], p, true), Decision::Leave);
            assert_eq!(pending.sample(3_000, [1, 2], [3., 0., 2.2], true), Decision::Leave);
            assert_eq!(pending.sample(7_000, [1, 2], p, true), Decision::Leave);
        }
    }

    #[test]
    fn pavement_is_not_an_open_water_arrival_even_in_the_hull_projection() {
        assert!(on_land(2.2, false, 1.1, None));
        assert!(on_land(2.2, true, 1.1, Some(0.)));
        assert!(!on_land(-0.1, true, -4., Some(0.)));
        assert!(!on_land(1.3, true, 0., Some(0.)));
        assert!(!on_land(0., true, -2., None));
        assert!(!on_land(1., false, -2., Some(0.)));
        assert!(!on_land(1., false, f32::NAN, None));
    }

    #[test]
    fn use_clear_water_and_its_actual_height_or_decline() {
        let marina = BERTHS[0].boat;
        let player = [marina[0] + 14., marina[1], 2.];
        for (key, _) in BOATS {
            let size = hull(key);
            let at = landing(player, size, |_, _| Some(1.2)).unwrap();
            assert_eq!(at.2, BERTHS[0].name);
            assert_eq!(at.0, [marina[0], marina[1], 1.7]);
            let alternative = landing(player, size, |p, _| (p[1] > player[1]).then_some(0.2)).unwrap();
            assert!(alternative.0[1] > player[1]);
            assert_eq!(alternative.0[2], 0.7);
            assert!(landing(player, size, |_, _| None).is_none());
            assert!(footprint([0.; 3], 0., size, |_| Some(0.)));
            assert!(!footprint([0.; 3], 0., size, |p| (p[1] < size.length).then_some(0.)));
            assert!(!footprint([0.; 3], 0., size, |p| (p[0] < size.width).then_some(0.)));
        }
    }
}
