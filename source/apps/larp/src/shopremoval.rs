//! Explicit removal of one parked PandaMart purchase. A catalogue key,
//! a garage bay and the phone's model hash can each describe several cars.
//! The UI retains a complete Candidate through confirmation. Only submit
//! writes to the inventory. Polling never retries or pays out.

use super::{Item, VEHICLE_SLOTS, call, children, get_item, joaat, player_bays, registration};
use crate::{modsave, shopmoney};
use larp_hle::modules::xgamesave;
use std::time::{Duration, Instant};

type Guid = [u32; 4];
const REMOVED: u32 = 0x2580_f5bb;
const CHANGED: &str = "The vehicle or save changed. Check My Vehicles and select it again.";
const UNCONFIRMED: &str = "Removal unconfirmed. Check My Vehicles before making another request.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Session {
    generation: u64,
    loads: u64,
    player: [u64; 2],
    inventory: u32,
    root: Guid,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Candidate {
    pub(crate) spec: u32,
    pub(crate) property: u32,
    pub(crate) bay: usize,
    pub(crate) guid: Guid,
    pub(crate) serial: u32,
    session: Session,
    garage: Guid,
    holder: Guid,
    trunk: Option<Guid>,
}

#[derive(Debug)]
pub(crate) struct Pending {
    selected: Candidate,
    siblings: Vec<Guid>,
    request: u64,
    started: Instant,
    next: Duration,
    verified: bool,
}

// A save load may be noticed before modsave applies the next generation.
// Retain the load counter and the ped as well as the inventory identity.
unsafe fn session(image: usize, original: usize) -> Option<Session> {
    if image == 0 || original == 0 || !modsave::ready() { return None; }
    let generation = modsave::generation();
    let loads = xgamesave::last_load().0;
    // SAFETY: on the same script thread as shop::buy_tick.
    unsafe {
        let me = call(original, &[]);
        let player = [me[0], me[1]];
        if player == [0; 2] { return None; }
        let inventory = call(image + super::INVENTORY_ID_FROM_PED, &player)[0] as u32;
        if !shopmoney::inventory_ready(image, inventory) { return None; }
        let root = shopmoney::top_item(image, inventory)?;
        Some(Session { generation, loads, player, inventory, root })
    }
}

fn same_item(a: Item, b: Item) -> bool {
    a.guid == b.guid && a.id == b.id && a.parent == b.parent && a.slot == b.slot && a.count == b.count
}

// Run 13: a stock purchase may own one empty trunk. Refuse unknown child
// items, stacked records, additional containers and any trunk contents.
fn safe_contents(vehicle: Guid, kids: &[Item], is_empty: impl FnOnce(Item) -> bool) -> bool {
    match kids {
        [] => true,
        [trunk] => trunk.parent == vehicle && trunk.guid != vehicle && trunk.guid[0] == 0x8000_0000
            && trunk.guid[2..] != [0; 2] && trunk.count == 1 && trunk.slot == joaat(b"slotid_trunk") && is_empty(*trunk),
        _ => false,
    }
}

unsafe fn eligible(image: usize, inv: u32, item: Item, property: u32) -> Option<Option<Guid>> {
    // SAFETY: read the exact GUID in the current player's loaded inventory.
    unsafe {
        crate::shopvalet::vehicle_model(item.id)?;
        if !same_item(item, get_item(image, inv, item.guid)?) { return None; }
        let data = super::data_of(image, inv, item.guid)?;
        if !registration::parked_purchase(item, property, &data) { return None; }
        let mut key = [0u32; 8];
        key[..4].copy_from_slice(&item.guid);
        if call(image + registration::IS_PERSONAL, &[u64::from(inv), key.as_ptr() as u64])[0] & 255 != 0 {
            return None;
        }
        let kids = children(image, inv, item.guid);
        safe_contents(item.guid, &kids, |child| {
            get_item(image, inv, child.guid).is_some_and(|v| same_item(v, child)) && children(image, inv, child.guid).is_empty()
        }).then(|| kids.first().map(|k| k.guid))
    }
}

fn sorted(mut rows: Vec<Candidate>) -> Result<Vec<Candidate>, String> {
    rows.sort_by_key(|c| (c.property, c.bay, c.guid));
    for (i, car) in rows.iter().enumerate() {
        if rows[..i].iter().any(|other| other.guid == car.guid
            || (other.spec, other.property, other.bay, other.serial) == (car.spec, car.property, car.bay, car.serial)) {
            return Err("Two vehicle records could not be distinguished. Nothing was removed.".into());
        }
    }
    Ok(rows)
}

/// Read on demand. A zero spec selects every catalogue vehicle.
///
/// # Safety
/// Call on the shop's script thread with its image and original PLAYER_PED_ID.
pub(crate) unsafe fn scan(image: usize, original: usize, spec: u32) -> Result<Vec<Candidate>, String> {
    let Some(s) = (unsafe { session(image, original) }) else { return Err("Wait for your save to load.".into()) };
    if [super::GET_ITEM, super::ITEM_CHILD, super::FULL_DATA, registration::IS_PERSONAL, super::REMOVE_REQUEST]
        .iter().any(|&address| image + address == 0) {
        return Err("Vehicle removal is unavailable on this build.".into());
    }
    let inv = s.inventory;
    let mut rows = Vec::new();
    // SAFETY: same two collections as registration::Watch. Walk them from
    // this player's current root, without trusting a remembered garage.
    unsafe {
        for collection in children(image, inv, s.root) {
            if collection.parent != s.root || collection.slot != 0x7802_a00f
                || !matches!(collection.id, 0xbad2_e902 | super::SECOND_COLLECTION) { continue; }
            for property in children(image, inv, collection.guid) {
                if property.parent != collection.guid || property.id == 0 { continue; }
                for holder in children(image, inv, property.guid) {
                    if holder.parent != property.guid || holder.slot != joaat(b"slotid_garage_container") { continue; }
                    for garage in children(image, inv, holder.guid) {
                        if garage.parent != holder.guid { continue; }
                        let Some(n) = player_bays(holder.slot, &garage) else { continue };
                        for item in children(image, inv, garage.guid) {
                            if item.parent != garage.guid || (spec != 0 && item.id != spec) { continue; }
                            let Some(slot) = VEHICLE_SLOTS[..n].iter().position(|&v| v == item.slot) else { continue };
                            let Some(trunk) = eligible(image, inv, item, property.id) else { continue };
                            rows.push(Candidate {
                                session: s, spec: item.id, property: property.id, bay: slot + 1,
                                guid: item.guid, serial: registration::serial(item.guid[3]),
                                garage: garage.guid, holder: holder.guid, trunk,
                            });
                        }
                    }
                }
            }
        }
        if session(image, original) != Some(s) { return Err(CHANGED.into()); }
    }
    sorted(rows)
}

fn siblings(selected: Candidate, items: &[Item]) -> Option<Vec<Guid>> {
    let mut others = Vec::new();
    let mut found = false;
    let slot = *VEHICLE_SLOTS.get(selected.bay.checked_sub(1)?)?;
    for v in items {
        if v.parent != selected.garage { return None; }
        if v.guid == selected.guid {
            if found || v.id != selected.spec || v.slot != slot || v.count != 1 { return None; }
            found = true;
        } else {
            others.push(v.guid);
        }
    }
    others.sort_unstable();
    found.then_some(others)
}

// Physical vehicle handles can differ in their first two GUID words.
// Refuse an unreadable tie as well as the selected live instance.
fn conflict(selected: Candidate, (owner, guid): (u32, Guid)) -> bool {
    owner & 0xf000_0000 != 0xc000_0000 || guid[2..] == [0; 2]
        || (owner == selected.session.inventory && guid[2..] == selected.guid[2..])
}

unsafe fn nearby(image: usize, selected: Candidate) -> bool {
    let Some(model) = crate::shopvalet::vehicle_model(selected.spec) else { return true };
    if image + super::GET_ENTITY_COORDS == 0 { return true; }
    let [a, b] = selected.session.player;
    // SAFETY: the caller has checked the current player on this script tick.
    let p = unsafe { call(image + super::GET_ENTITY_COORDS, &[a, b, 1]) };
    let at = [f32::from_bits(p[0] as u32), f32::from_bits((p[0] >> 32) as u32), f32::from_bits(p[1] as u32)];
    if !at.iter().all(|v| v.is_finite()) || crate::shoprooms::vehicle_within(image, at, 100.).is_none() {
        return true;
    }
    for (world_model, _, entry) in crate::shoprooms::vehicles_near(image, at, 100.) {
        if !registration::same_model(selected.spec, model, world_model) { continue; }
        // SAFETY: a live vehicle pool entry on this script tick, as in delivery.
        let handle = unsafe { crate::shoprooms::entity_handle(image, entry) };
        if handle == [0; 2] || conflict(selected, unsafe { crate::shoprooms::lot::tie(image, handle) }) { return true; }
    }
    false
}

/// Only after a separate confirmation for the exact selected row. The
/// caller owns one Pending and suspends new requests until poll completes.
///
/// # Safety
/// Same as scan. Call outside the shop's purchase locks.
pub(crate) unsafe fn submit(image: usize, original: usize, selected: Candidate) -> Result<Pending, String> {
    if !super::BUY.try_lock().is_ok_and(|b| b.is_none()) || !super::HOUSE.try_lock().is_ok_and(|h| h.is_none())
        || !super::PREPAY.try_lock().is_ok_and(|p| p.is_none()) || !shopmoney::idle() {
        return Err("Finish the current purchase first.".into());
    }
    // SAFETY: fresh read on the script thread, followed by one request
    // for one unit of the selected item. No world entity is deleted here.
    unsafe {
        let s = selected.session;
        if session(image, original) != Some(s) { return Err(CHANGED.into()); }
        if nearby(image, selected) {
            return Err("Park the vehicle and move away from other vehicles of this model first.".into());
        }
        if !scan(image, original, selected.spec)?.contains(&selected) { return Err(CHANGED.into()); }
        let items = children(image, s.inventory, selected.garage);
        let Some(siblings) = siblings(selected, &items) else { return Err(CHANGED.into()) };
        if session(image, original) != Some(s) { return Err(CHANGED.into()); }
        let args = super::remove_struct(selected.spec, selected.guid, 1, REMOVED);
        let request = call(image + super::REMOVE_REQUEST, &[u64::from(s.inventory), args as u64])[0] & 0xffff_ffff;
        if request == 0 { return Err("The game refused the removal request.".into()); }
        tracing::info!("shop removal: confirmed spec {:08x} GUID {:08x?} request {request:#x}", selected.spec, selected.guid);
        Ok(Pending { selected, siblings, request, started: Instant::now(), next: Duration::ZERO, verified: false })
    }
}

fn remaining_match(selected: Candidate, siblings: &[Guid], items: &[Item]) -> bool {
    if items.len() != siblings.len() || items.iter().any(|v| v.parent != selected.garage || v.guid == selected.guid) {
        return false;
    }
    let mut remaining: Vec<_> = items.iter().map(|v| v.guid).collect();
    remaining.sort_unstable();
    remaining == siblings
}

/// Read-only completion check. Requests often disappear before polling
/// (lot runs 918, 919, 923–925). Require two consistent inventory reads.
///
/// # Safety
/// Same as scan. Discard the pending value once a result is returned.
pub(crate) unsafe fn poll(image: usize, original: usize, pending: &mut Pending) -> Option<Result<(), String>> {
    let elapsed = pending.started.elapsed();
    if elapsed < pending.next { return None; }
    pending.next = elapsed + Duration::from_millis(150);
    let car = pending.selected;
    let s = car.session;
    // SAFETY: never use a request handle in another inventory or save.
    unsafe {
        if session(image, original) != Some(s) { return Some(Err(UNCONFIRMED.into())); }
        let inv = s.inventory;
        let state = shopmoney::request_end(image, inv, pending.request).map(|v| v.0);
        let ended = state == Some(5) || (state.is_none() && elapsed >= Duration::from_millis(1500));
        if state == Some(6) { return Some(Err("The game refused the removal request.".into())); }
        let gone = ended && get_item(image, inv, car.garage).is_some_and(|g| g.guid == car.garage && g.parent == car.holder)
            && get_item(image, inv, car.guid).is_none()
            && car.trunk.is_none_or(|g| get_item(image, inv, g).is_none())
            && remaining_match(car, &pending.siblings, &children(image, inv, car.garage))
            && session(image, original) == Some(s);
        if gone && pending.verified {
            tracing::info!("shop removal: verified spec {:08x} GUID {:08x?}", car.spec, car.guid);
            return Some(Ok(()));
        }
        pending.verified = gone;
    }
    (elapsed >= Duration::from_secs(10)).then(|| Err(UNCONFIRMED.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAZER: u32 = 0x97f0_1789;
    const BMX: u32 = 0x45b7_21d7;

    fn row(spec: u32, low: u32) -> Candidate {
        Candidate {
            spec, property: 99, bay: 1, guid: [0x8000_0000, 0, 5, low],
            serial: registration::serial(low), garage: [2; 4], holder: [3; 4], trunk: None,
            session: Session { generation: 1, loads: 7, player: [4; 2], inventory: 0xc000_0003, root: [1; 4] },
        }
    }

    fn item(c: Candidate) -> Item {
        Item { guid: c.guid, id: c.spec, parent: c.garage, slot: VEHICLE_SLOTS[c.bay - 1], count: 1 }
    }

    #[test]
    fn old_aircraft_and_bicycles_need_their_own_parked_registration() {
        for spec in [LAZER, BMX] {
            let car = row(spec, 53);
            let vehicle = item(car);
            let data = super::super::purchase_data(1, vehicle.slot, 53, car.property);
            assert!(registration::parked_purchase(vehicle, car.property, &data));
            assert!(!registration::parked_purchase(item(row(spec, 54)), car.property, &data));
            assert!(!registration::parked_purchase(vehicle, car.property + 1, &data));
            assert!(!registration::parked_purchase(Item { count: 2, ..vehicle }, car.property, &data));
            assert!(!registration::parked_purchase(Item { slot: VEHICLE_SLOTS[1], ..vehicle }, car.property, &data));
            for flags in [0u64, 0x20, 0x860, 0xffff] {
                let mut changed = data;
                changed[4] = flags << 32;
                assert!(!registration::parked_purchase(vehicle, car.property, &changed));
            }
        }
    }

    #[test]
    fn confirmation_is_bound_to_one_copy_and_one_save() {
        fn send<T: Send>() {}
        send::<Candidate>();
        send::<Pending>();
        let a = row(BMX, 12);
        let b = row(BMX, 13);
        assert!(conflict(a, (a.session.inventory, [0, 0, 5, 12])));
        assert!(conflict(a, (0, [0; 4])));
        assert!(!conflict(a, (a.session.inventory, b.guid)));
        assert!(!conflict(a, (0xc000_0002, b.guid)));
        let c = Candidate { property: 98, ..row(LAZER, 15) };
        let d = Candidate { bay: 2, ..row(BMX, 11) };
        let rows = sorted(vec![d, b, c, a]).unwrap();
        assert_eq!(rows, [c, a, b, d]);
        assert!(sorted(vec![a, a]).is_err());
        assert!(sorted(vec![a, Candidate { guid: [0x8000_0000, 0, 6, 12], ..a }]).is_err());
        for session in [
            Session { generation: 2, ..a.session },
            Session { loads: 8, ..a.session },
            Session { inventory: 0xc000_0002, ..a.session },
            Session { player: [5; 2], ..a.session },
        ] {
            assert!(!rows.contains(&Candidate { session, ..a }));
        }
        let keep = siblings(a, &[item(b), item(a), item(d)]).unwrap();
        assert!(remaining_match(a, &keep, &[item(d), item(b)]));
        assert!(!remaining_match(a, &keep, &[item(a), item(d)]));
        assert!(!remaining_match(a, &keep, &[item(b)]));
        assert!(siblings(a, &[item(b), item(a), item(a)]).is_none());
        assert!(siblings(a, &[item(b), item(d)]).is_none());
    }

    #[test]
    fn an_empty_trunk_is_allowed_but_cargo_or_unknown_items_block_removal() {
        let car = row(LAZER, 1);
        let trunk = Item {
            guid: [0x8000_0000, 0, 5, 2], parent: car.guid, id: 0x3705_5c7c,
            slot: 0x23c5_38be, count: 1,
        };
        assert!(safe_contents(car.guid, &[], |_| false));
        assert!(safe_contents(car.guid, &[trunk], |_| true));
        assert!(!safe_contents(car.guid, &[trunk], |_| false));
        assert!(!safe_contents(car.guid, &[trunk, trunk], |_| true));
        assert!(!safe_contents(car.guid, &[Item { slot: 0, ..trunk }], |_| true));
    }
}
