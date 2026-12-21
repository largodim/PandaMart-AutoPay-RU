//! Persistent registration belongs to the inventory item. My Vehicles can
//! instantiate a new physical vehicle on each delivery or garage visit.
use super::{Addr, Item, call, children, get_item, vehicle_data};
use std::sync::atomic::{AtomicU64, Ordering};

// The game's registration and subsequent storage of the same moped
// (15:36:53 and 15:39:15, play-1209-1032). The +0x24 word in the attached
// vehicle data was 0x860 active and 0x60 stored. The equip *request's*
// +0x24 byte is independent and must never change on an existing purchase.
pub(super) const PARKED: u32 = 0x60;
const PERSONAL: u32 = 0x860;
pub(super) const IS_PERSONAL: Addr = Addr(0x3e8_a6a0);
const IS_STOLEN: Addr = Addr(0x4a8_a8a0);
const SET_OWNED: Addr = Addr(0x4a9_35a0);
const SET_STOLEN: Addr = Addr(0x4a9_3af0);
const ITEM_IN_SLOT: Addr = Addr(0x4a8_2780);
const REMOVE_MOD_ITEM: Addr = Addr(0x4a8_cf40);
const TRACKER_SLOT: u32 = super::joaat(b"tracker");
// Five tiers recognized by the game, plus the aircraft item observed in
// this same slot on the Jet, Nimbus and Shamal. Never remove a slot hash,
// an unknown return value or another component from the installed list.
const TRACKER_ITEMS: [u32; 6] = [
    super::joaat(b"basic_tracker"),
    super::joaat(b"integrated_tracker"),
    super::joaat(b"advanced_tracker"),
    0x2147_f71c, // tier four
    super::joaat(b"military_tracker"),
    super::joaat(b"aircraft_tracker"),
];
static PURCHASES: AtomicU64 = AtomicU64::new(0);

type Guid = [u32; 4];
type Data = [u64; 14];

/// This is the existing shop serial scheme, including purchases on old saves.
pub(super) fn serial(low: u32) -> u32 {
    low ^ 0x5bd1_e995
}

/// # Safety
/// As shop::buy_next, after the game has acknowledged the garage move.
pub(super) unsafe fn parked(image: usize, inv: u32, item: Guid, spec: u32) {
    PURCHASES.fetch_add(1, Ordering::Relaxed);
    // SAFETY: the purchase just checked the item and slot in this inventory.
    if let Some(d) = unsafe { vehicle_data(image, inv, item) } {
        tracing::info!("shop registration: parked {:08x}:{:08x} spec {spec:08x} serial {:08x} flags {:08x}", item[2], item[3], d[2] >> 32, d[4] >> 32);
    } else {
        tracing::warn!("shop registration: no data after parking {:08x}:{:08x}", item[2], item[3]);
    }
}

#[derive(Clone, Copy)]
struct Purchase {
    item: Item,
    model: u64,
    property: u32, // zero only for a personal vehicle
    legacy: bool,
}

// The stock Pumper has a different world model from its inventory spec.
pub(super) fn same_model(spec: u32, expected: u64, model: u64) -> bool {
    expected == model || (spec == 0xf6e3_5ff6 && model == 0x9f17_4535_f077_6a5b)
}

impl Purchase {
    /// Verify the exact item and its own serial, not just the spec. A player
    /// can own two of the same model and drive a third off the street.
    fn matches(&self, item: Item, d: &Data) -> bool {
        let id = serial(item.guid[3]);
        item.guid == self.item.guid && item.guid[0] == 0x8000_0000 && item.guid[2..] != [0; 2]
            && item.id == self.item.id && item.count == 1 && item.parent == self.item.parent && item.slot == self.item.slot
            && id != 0 && (d[2] >> 32) as u32 == id && d[5] as u32 == self.property
            && (self.property == 0 || (d[1] >> 32) as u32 == item.slot)
    }

    // The inventory names the fire truck "firetruk". The stock Pumper
    // observed in the world is firetruk2. Still require both GUID words.
    fn has_model(&self, model: u64) -> bool {
        same_model(self.item.id, self.model, model)
    }

    // Some game handles have different leading words than script GUIDs.
    // Use both serial words, within the player's current inventory.
    fn tied(&self, item: Guid, model: u64) -> bool {
        self.has_model(model) && self.item.guid[2..] == item[2..]
    }

    unsafe fn current(&self, image: usize, inv: u32) -> Option<Data> {
        // SAFETY: on the script thread, re-read both records before writing.
        unsafe {
            let item = get_item(image, inv, self.item.guid)?;
            let data = vehicle_data(image, inv, item.guid)?;
            self.matches(item, &data).then_some(data)
        }
    }
}

/// Read-only identity for an explicit island dock recall. A parked item
/// or a similar vehicle without this purchase's serial cannot qualify.
///
/// # Safety
/// On the script thread with the player's current inventory.
pub(crate) unsafe fn active_purchase(image: usize, inv: u32, spec: u32) -> Option<Guid> {
    if image + IS_PERSONAL == 0 || !super::BUY.try_lock().is_ok_and(|b| b.is_none()) {
        return None;
    }
    let storage = super::personal_storage();
    // SAFETY: current inventory only. Recheck the item and its attached
    // data, then ask the title to confirm that it is still active.
    unsafe {
        let mut candidates = children(image, inv, storage).into_iter().filter(|v| v.id == spec && v.parent == storage);
        let item = candidates.next()?;
        if candidates.next().is_some() {
            return None;
        }
        let car = Purchase { item, model: crate::shopvalet::vehicle_model(spec)?, property: 0, legacy: false };
        let data = car.current(image, inv)?;
        if data[4] >> 32 != u64::from(PERSONAL) {
            return None;
        }
        let g = item.guid;
        let key = [g[0], g[1], g[2], g[3], 0, 0, 0, 0];
        let active = call(image + IS_PERSONAL, &[u64::from(inv), key.as_ptr() as u64])[0] & 255 != 0;
        active.then_some(g)
    }
}

/// For irreversible operations accept only a confirmed parked purchase.
/// An old item becomes eligible after the normal registration pass.
pub(super) fn parked_purchase(item: Item, property: u32, data: &Data) -> bool {
    let Some(model) = crate::shopvalet::vehicle_model(item.id) else { return false };
    let car = Purchase { item, model, property, legacy: false };
    property != 0 && data[0] != 0 && data[4] >> 32 == u64::from(PARKED) && car.matches(item, data)
}

// Only the old empty record or its observed active/loaded states qualify.
// Preserve the entire build key, owner, original preset, repair bill and
// every unrelated field. Unknown states (including impound) stay untouched.
fn upgrade(mut data: Data, personal: bool) -> Option<Data> {
    let flags = match (personal, (data[4] >> 32) as u32) {
        (false, 0 | 0x20) => PARKED,
        (true, 0x800 | 0x820) => PERSONAL,
        _ => return None,
    };
    data[4] = (data[4] & 0xffff_ffff) | u64::from(flags) << 32;
    Some(data)
}

// Euroform refused the purchased Itali RSX even with a good serial and
// IS_VEHICLE_STOLEN false. Its stock build still carried ADVANCED_TRACKER.
// Presets can restore a tracker on the same handle. Removal is asynchronous,
// so a same-frame read may still see it. Recheck after streaming and back
// off retries on the same item until the slot actually clears.
#[derive(Default)]
pub(crate) struct Tracker {
    pending: u32,
    retry_at: u64,
    delay: u64,
}

impl Tracker {
    /// Caller holds a verified vehicle on the maker thread.
    pub(crate) unsafe fn check_vehicle(&mut self, image: usize, h: [u64; 2]) -> Option<(u32, u32)> {
        let (get, remove) = (image + ITEM_IN_SLOT, image + REMOVE_MOD_ITEM);
        if get == 0 || remove == 0 { return None; }
        // Getter takes the slot hash. Removal takes the exact item.
        let pending = self.pending;
        let result = unsafe {
            self.check(super::now_ms(),
                || call(get, &[h[0], h[1], u64::from(TRACKER_SLOT)])[0] as u32,
                |id| { call(remove, &[h[0], h[1], u64::from(id)]); },
            )
        };
        if pending != 0 && self.pending == 0 && result.is_none() {
            tracing::info!("shop registration: confirmed empty tracker slot {:x}:{:x} after {pending:08x}", h[0], h[1]);
        }
        result
    }

    fn check(&mut self, now: u64, read: impl Fn() -> u32, remove: impl FnOnce(u32)) -> Option<(u32, u32)> {
        let before = read();
        if before == 0 {
            *self = Self::default();
            return None;
        }
        if !TRACKER_ITEMS.contains(&before) || (self.pending == before && now < self.retry_at) {
            return None;
        }
        remove(before);
        let after = read();
        if after == 0 {
            *self = Self::default();
        } else {
            self.delay = if self.pending == before { (2 * self.delay).min(60_000) } else { 3_000 };
            self.pending = before;
            self.retry_at = now.saturating_add(self.delay);
        }
        Some((before, after))
    }
}

#[derive(Default)]
pub(crate) struct Watch {
    pub(crate) boats: crate::shoprooms::yacht::water::Watch,
    inventory: u32,
    revision: u64,
    next_scan: u64,
    cars: Vec<Purchase>,
    attempted: Vec<Guid>,
    pending: Option<(Purchase, u64, u64)>,
    live: Vec<([u64; 2], Guid, u32, Tracker)>,
    audit: std::collections::HashMap<Guid, (u32, u32, Option<Data>)>,
}

impl Watch {
    pub(crate) fn empty(&self) -> bool {
        self.cars.is_empty()
    }

    pub(crate) fn tracks(&self, model: u64) -> bool {
        self.cars.iter().any(|p| p.has_model(model))
    }

    unsafe fn consider(&mut self, image: usize, inv: u32, item: Item, property: u32) {
        let Some(model) = crate::shopvalet::vehicle_model(item.id) else { return };
        let mut car = Purchase { item, model, property, legacy: false };
        // SAFETY: item retrieved from the player's vehicle containers.
        let data = unsafe { vehicle_data(image, inv, item.guid) };
        // Optional read-only comparison of the game's own vehicles and our
        // purchases before registration and after a My Vehicles request.
        // Use the existing scan, never a second inventory traversal.
        static AUDIT: std::sync::LazyLock<bool> =
            std::sync::LazyLock::new(|| std::env::var("LARP_SHOP_VEHICLE_AUDIT").as_deref() == Ok("1"));
        if *AUDIT {
            let sample = (property, item.slot, data);
            if self.audit.insert(item.guid, sample) != Some(sample) {
                let purchase = data.is_some_and(|d| car.matches(item, &d));
                let build = match data.as_ref().map(|d| d[4] as u32) {
                    None => "no data".to_owned(),
                    Some(0) => "no key".to_owned(),
                    Some(key) => match crate::shoprooms::lot::audit_stored_build(image, key) {
                        Some((n, true)) => format!("{key:08x} present in {n} states"),
                        Some((n, false)) => format!("{key:08x} absent from {n} states"),
                        None => format!("{key:08x} list unavailable"),
                    },
                };
                tracing::info!(
                    "vehicle audit: {:08x}:{:08x} spec {:08x} model {model:016x} parent {:08x}:{:08x} property {property:08x} slot {:08x} count {} purchase {purchase} data[+08..] {:016x?} build {build}",
                    item.guid[2], item.guid[3], item.id, item.parent[2], item.parent[3], item.slot, item.count,
                    data.as_ref().map(|d| &d[1..])
                );
            }
        }
        if let Some(d) = data.filter(|d| car.matches(item, d)) {
            car.legacy = upgrade(d, property == 0).is_some();
            self.cars.push(car);
        }
    }

    /// # Safety
    /// On the delivery script thread, with this player's current inventory.
    pub(crate) unsafe fn refresh(&mut self, image: usize, inv: u32, generation: u64, now: u64, personal: &[Item]) {
        if self.inventory != inv {
            *self = Self { inventory: inv, ..Default::default() };
        }
        let revision = PURCHASES.load(Ordering::Relaxed);
        // SAFETY: by contract, for this save only. Inspect player garages,
        // never the identical ambient garage in the neighbouring container.
        unsafe {
            if now >= self.next_scan || self.revision != revision {
                self.next_scan = now + 30_000;
                self.revision = revision;
                self.cars.clear();
                for collection in [Some(super::properties()), super::second_collection(image, inv)].into_iter().flatten() {
                    for property in children(image, inv, collection) {
                        for holder in children(image, inv, property.guid) {
                            if holder.slot != super::joaat(b"slotid_garage_container") {
                                continue;
                            }
                            for garage in children(image, inv, holder.guid) {
                                let Some(n) = super::player_bays(holder.slot, &garage) else { continue };
                                for item in children(image, inv, garage.guid) {
                                    if property.id != 0 && item.parent == garage.guid && super::VEHICLE_SLOTS[..n].contains(&item.slot) {
                                        self.consider(image, inv, item, property.id);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            // The phone and the valet both use the game's native delivery.
            // Refresh that small list every pass, including after a reload.
            let old = self.cars.len();
            self.cars.retain(|p| p.property != 0 && !personal.iter().any(|i| i.guid == p.item.guid));
            let storage = super::personal_storage();
            for &item in personal {
                if item.parent == storage {
                    self.consider(image, inv, item, 0);
                }
            }
            if self.cars.len() < old {
                self.next_scan = 0;
            }
            // Only purchases whose item, model, garage slot and serial match
            // can arm a newly requested delivery. Never infer one at load.
            self.boats.refresh(now, self.cars.iter().map(|p| (p.item.guid, p.item.id, p.property == 0)));
            self.live.retain(|&(_, guid, property, _)| self.cars.iter().any(|c| c.item.guid == guid && c.property == property));
            if let Some((car, sent, start)) = self.pending {
                if sent != 0 && now < start + 10_000 && crate::shopmoney::request_end(image, inv, sent).is_some_and(|(state, _)| !matches!(state, 5 | 6)) {
                    return;
                }
                self.pending = None;
                let g = car.item.guid;
                let flags = vehicle_data(image, inv, g).map(|d| d[4] >> 32);
                tracing::info!("shop registration: recheck {:08x}:{:08x} request {sent:#x} flags {flags:x?}", g[2], g[3]);
            }
            // No competing purchase or stale save. One legacy data request
            // per pass and at most once per item per load, never an add/move.
            if !super::BUY.try_lock().is_ok_and(|b| b.is_none()) || image + IS_PERSONAL == 0 {
                return;
            }
            for &car in &self.cars {
                let g = car.item.guid;
                if !car.legacy || self.attempted.contains(&g) {
                    continue;
                }
                let Some(data) = car.current(image, inv) else { continue };
                let Some(updated) = upgrade(data, car.property == 0) else { continue };
                let key = [g[0], g[1], g[2], g[3], 0, 0, 0, 0];
                let active = call(image + IS_PERSONAL, &[u64::from(inv), key.as_ptr() as u64])[0] & 0xff != 0;
                if active != (car.property == 0) || !crate::modsave::ready() || crate::modsave::generation() != generation {
                    continue;
                }
                let block = Box::leak(Box::new(updated));
                let req = super::equip_struct(g, active, block.as_ptr() as u64);
                let sent = call(image + super::EQUIP_REQUEST, &[u64::from(inv), req as u64])[0] & 0xffff_ffff;
                self.attempted.push(g);
                self.pending = Some((car, sent, now));
                tracing::info!("shop registration: legacy {:08x}:{:08x} flags {:08x} -> {:08x} request {sent:#x}", g[2], g[3], data[4] >> 32, updated[4] >> 32);
                break;
            }
        }
    }

    /// # Safety
    /// On the maker thread after reading the live handle's inventory tie.
    pub(crate) unsafe fn delivered_boat(&self, image: usize, inv: u32, item: Guid, model: u64) -> Option<(Guid, u32)> {
        if inv != self.inventory || !self.boats.pending() {
            return None;
        }
        let mut matches = self.cars.iter().filter(|p| p.tied(item, model));
        let car = matches.next()?;
        if matches.next().is_some() || car.property != 0 || !self.boats.expects(car.item.guid, car.item.id) {
            return None;
        }
        // SAFETY: as live(), including a fresh read of parent, item and serial.
        let d = unsafe { car.current(image, inv)? };
        matches!((d[4] >> 32) as u32, 0x800 | 0x820 | PERSONAL).then_some((car.item.guid, car.item.id))
    }

    /// # Safety
    /// On the script thread. The caller just verified the live handle's
    /// inventory tie belongs to the player's own inventory.
    pub(crate) unsafe fn live(&mut self, image: usize, generation: u64, inv: u32, h: [u64; 2], item: Guid, model: u64, defer_tracker: bool) {
        let mut matches = self.cars.iter().filter(|p| p.tied(item, model));
        let Some(&car) = matches.next() else { return };
        if matches.next().is_some() || inv != self.inventory {
            return;
        }
        // SAFETY: current matching inventory item, model, serial and handle.
        unsafe {
            let Some(d) = car.current(image, inv) else { return };
            if !crate::modsave::ready() || crate::modsave::generation() != generation {
                return;
            }
            let g = car.item.guid;
            if car.property == 0 {
                crate::shopvalet::observed(generation, inv, car.item.id, h, model);
            }
            let seen = self.live.iter().position(|v| v.0 == h && v.1 == g && v.2 == car.property);
            let i = seen.unwrap_or_else(|| {
                self.live.retain(|v| v.1 != g);
                self.live.push((h, g, car.property, Tracker::default()));
                self.live.len() - 1
            });
            if !defer_tracker && let Some((old, new)) = self.live[i].3.check_vehicle(image, h) {
                tracing::info!("shop registration: tracker {:08x}:{:08x} spec {:08x} {old:08x} -> {new:08x}", g[2], g[3], car.item.id);
            }
            if [IS_STOLEN, SET_OWNED, SET_STOLEN].iter().any(|&a| image + a == 0) {
                return;
            }
            let before = call(image + IS_STOLEN, &h)[0] & 0xff != 0;
            if !before && seen.is_some() {
                return;
            }
            call(image + SET_OWNED, &[h[0], h[1], 1]);
            if before {
                call(image + SET_STOLEN, &[h[0], h[1], 0]);
            }
            let after = call(image + IS_STOLEN, &h)[0] & 0xff != 0;
            let storage = if car.property == 0 { "personal" } else { "garage" };
            tracing::info!("shop registration: live {:08x}:{:08x} spec {:08x} serial {:08x} flags {:08x} stolen {before} -> {after} storage {storage}", g[2], g[3], car.item.id, d[2] >> 32, d[4] >> 32);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(spec: u32, low: u32) -> (Purchase, Data) {
        let item = Item { guid: [0x8000_0000, 0, 0x1234, low], id: spec, parent: [4; 4], slot: super::super::VEHICLE_SLOTS[0], count: 1 };
        let model = crate::shopvalet::vehicle_model(spec).unwrap();
        let car = Purchase { item, model, property: 99, legacy: false };
        (car, super::super::purchase_data(1, item.slot, low, 99))
    }

    #[test]
    fn every_catalogue_vehicle_keeps_its_purchase_identity_on_delivery() {
        let mut tested = 0;
        for row in include_str!("vehicles.tsv").lines().filter(|s| !s.trim().is_empty()) {
            let (key, name) = row.split_once('\t').unwrap();
            let spec = u32::from_str_radix(key.trim_start_matches("0x"), 16).unwrap();
            let (mut car, mut data) = record(spec, 41);
            assert!(car.matches(car.item, &data));
            assert!(car.tied(car.item.guid, crate::shoprooms::mm3(&name.trim().to_ascii_lowercase())));
            assert_eq!(data[4], 0x60u64 << 32);
            assert_eq!(upgrade(data, false), None);
            car.property = 0;
            car.item.parent = [9; 4];
            data[1] = 0;
            data[5] = 0;
            data[4] |= 0x800u64 << 32;
            assert!(car.matches(car.item, &data));
            assert_eq!(upgrade(data, true), None);
            tested += 1;
        }
        assert!(tested > 0);
    }

    #[test]
    fn never_claim_a_street_car_another_item_or_a_reused_slot() {
        let (car, data) = record(0xea61_b00b, 88);
        let (other, _) = record(car.item.id, 89);
        assert!(!car.tied([0; 4], car.model));
        assert!(!car.tied(other.item.guid, car.model));
        assert!(!car.tied(car.item.guid, car.model ^ 1));
        assert!(!car.matches(other.item, &data));
        assert!(!car.matches(Item { parent: [1; 4], ..car.item }, &data));
        assert!(!car.matches(Item { id: 0xe7f2_4dfc, ..car.item }, &data));
        let mut unmarked = data;
        unmarked[2] ^= 1 << 32;
        assert!(!car.matches(car.item, &unmarked));
        let mut wrong_property = data;
        wrong_property[5] = 42;
        assert!(!car.matches(car.item, &wrong_property));
    }

    #[test]
    fn the_pumper_alias_still_requires_the_same_purchase() {
        let (fire, _) = record(0xf6e3_5ff6, 41);
        let (other, _) = record(0xe41b_75b3, 42);
        let pumper = crate::shoprooms::mm3("firetruk2");
        assert!(fire.tied(fire.item.guid, pumper));
        assert!(!fire.tied(other.item.guid, pumper));
        assert!(!other.tied(other.item.guid, pumper));
    }

    #[test]
    fn remove_only_confirmed_tracker_items_even_after_repeated_preset_changes() {
        use std::cell::Cell;
        assert_eq!(TRACKER_SLOT, 0x8c57_0222);
        assert_eq!(TRACKER_ITEMS, [0x8bc8_be8d, 0x3a40_2c7e, 0xbcd8_a25f, 0x2147_f71c, 0x6cfd_dd3e, 0x499d_ebec]);
        let mut check = Tracker::default();
        for id in [0, u32::MAX, TRACKER_SLOT, super::super::joaat(b"nitrous_boost_basic"), 0x1234_5678] {
            assert_eq!(check.check(0, || id, |_| panic!("unrelated item")), None);
        }
        let slot = Cell::new(0);
        for tracker in TRACKER_ITEMS.into_iter().cycle().take(12) {
            slot.set(tracker);
            assert_eq!(check.check(0, || slot.get(), |id| {
                assert_eq!(id, tracker);
                slot.set(0);
            }), Some((tracker, 0)));
            assert_eq!(check.check(0, || slot.get(), |_| panic!("already clear")), None);
        }
    }

    #[test]
    fn delayed_removal_does_not_repeat_writes_or_ignore_a_restored_tracker() {
        let mut check = Tracker::default();
        let id = 0xbcd8_a25f;
        let requested = Some((id, id));
        assert_eq!(check.check(0, || id, |_| {}), requested);
        assert_eq!(check.check(1500, || id, |_| panic!("still settling")), None);
        assert_eq!(check.check(3000, || id, |_| {}), requested);
        assert_eq!(check.check(6000, || id, |_| panic!("retry too soon")), None);
        assert_eq!(check.check(9000, || id, |_| {}), requested);
        assert_eq!(check.check(10500, || 0, |_| panic!("already gone")), None);
        assert_eq!(check.check(12000, || id, |_| {}), requested);
        let aircraft = 0x499d_ebec;
        assert_eq!(check.check(13500, || aircraft, |item| assert_eq!(item, aircraft)), Some((aircraft, aircraft)));
    }

    #[test]
    fn legacy_repair_only_changes_the_observed_status_word() {
        for (personal, before, after) in [(false, 0u64, 0x60u64), (false, 0x20, 0x60), (true, 0x800, 0x860), (true, 0x820, 0x860)] {
            let mut old = [0x1122_3344_aabb_ccddu64; 14];
            old[4] = (before << 32) | 0x4503_7c59;
            let mut expected = old;
            expected[4] = (after << 32) | 0x4503_7c59;
            assert_eq!(upgrade(old, personal), Some(expected));
            assert_eq!(upgrade(expected, personal), None);
            assert_eq!(upgrade(old, !personal), None);
            old[4] |= 0x1000u64 << 32;
            assert_eq!(upgrade(old, personal), None);
        }
    }
}
