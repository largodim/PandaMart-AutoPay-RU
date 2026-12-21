//! The valet opens the chosen vehicle's Request page in My Vehicles.
//! The player confirms the game's delivery fee there. The game handles
//! the driver, the personal vehicle and its garage slot (run 781).
//! At their own Panda Key dock an owner can recall an active, empty
//! watercraft without starting a new delivery.

use crate::modaddr::Addr;
use crate::shopmap::Collection;
use crate::shoprooms::yacht::water;
use larp_hle::settings::shop as menu;
use std::sync::{LazyLock, Mutex};

const INVENTORY_ID_FROM_PED: Addr = Addr(0x3e8_a2d0);
const COUNT_WITH_ITEMID: Addr = Addr(0x3e8_a820);
const FIRST: u32 = menu::valet::FIRST;

// The catalogue uses a spec item id. My Vehicles builds one row per
// vehicle and passes the low half of the model hash (run 655).
static VEHICLES: LazyLock<Vec<(u32, u64)>> = LazyLock::new(|| {
    include_str!("vehicles.tsv")
        .lines()
        .filter_map(|line| {
            let (key, name) = line.split_once('\t')?;
            let item = u32::from_str_radix(key.trim_start_matches("0x"), 16).ok()?;
            Some((item, crate::shoprooms::mm3(&name.trim().to_ascii_lowercase())))
        })
        .collect()
});

/// The full model key for matching a physical vehicle with its spec item.
pub(crate) fn vehicle_model(key: u32) -> Option<u64> {
    VEHICLES.iter().find(|v| v.0 == key).map(|v| v.1)
}

pub(crate) fn action_key(key: u32) -> Option<u32> {
    VEHICLES.iter().position(|v| v.0 == key).map(|i| FIRST + i as u32)
}

pub(crate) fn vehicle_key(action: u32) -> Option<u32> {
    VEHICLES.get(action.checked_sub(FIRST)? as usize).map(|v| v.0)
}

pub(crate) fn live(key: u32) -> menu::Live {
    let hint = if water::boat_spec(key) && crate::shopisland::has(crate::shopisland::DOCK) {
        "On Panda Key, Call valet recalls your empty active boat to the dock for free if available. Otherwise choose Request in My Vehicles."
    } else {
        "Check the vehicle and your delivery credits in My Vehicles. Choose Request to confirm."
    };
    menu::Live {
        button: Some("Call valet".into()),
        lines: vec![hint.into()],
        disabled: action_key(key).is_none() || !crate::modsave::ready(),
        ..Default::default()
    }
}

static REQUEST: Mutex<Option<(u32, u64)>> = Mutex::new(None);

type Entity = [u64; 2];
type Pos = [f32; 3];

// Merely opening My Vehicles must not put a marker on a nearby car.
// The observed serial must belong to the requester's active inventory
// and the game's Request confirmation must follow our valet action.
struct Page {
    generation: u64,
    inventory: u32,
    spec: u32,
    opened: u64,
    already_here: Option<Entity>,
}

impl Page {
    fn confirmed(&self, h: Entity, closed: u64, now: u64) -> bool {
        self.already_here != Some(h) && closed > self.opened && closed <= now && now - closed <= 30_000
    }
}

static PAGE: Mutex<Option<Page>> = Mutex::new(None);

#[derive(Clone, Copy)]
struct Pickup {
    generation: u64,
    kind: Collection,
    vehicle: Entity,
    model: u64,
    client: Option<Entity>,
    at: Option<Pos>,
    next: u64,
    expires: u64,
}

impl Pickup {
    fn active(self, generation: u64, me: Entity, now: u64) -> bool {
        self.generation == generation && self.client.is_none_or(|prev| prev == me) && now < self.expires
    }
}

pub(crate) enum Observation {
    Finished,
    StockMarker,
    Track(Pos),
}

static PICKUP: Mutex<Option<Pickup>> = Mutex::new(None);

pub(crate) fn collect(generation: u64, kind: Collection, vehicle: Entity, model: u64) {
    if generation != crate::modsave::generation() || !crate::modsave::ready() { return; }
    *PICKUP.lock().unwrap_or_else(|e| e.into_inner()) = Some(Pickup {
        generation, kind, vehicle, model, client: None, at: None, next: 0,
        expires: crate::shop::now_ms() + 150_000,
    });
}

pub(crate) fn pickup_marker() -> Option<(Pos, Collection)> {
    let p = PICKUP.lock().unwrap_or_else(|e| e.into_inner());
    let p = p.as_ref()?;
    let now = crate::shop::now_ms();
    (p.generation == crate::modsave::generation() && now < p.expires && now < p.next + 3000).then_some((p.at?, p.kind))
}

/// Called after both halves of the personal vehicle serial and its owner
/// have been matched by the normal delivery watcher.
pub(crate) fn observed(generation: u64, inv: u32, spec: u32, vehicle: Entity, model: u64) {
    let Ok(mut page) = PAGE.try_lock() else { return };
    let Some(request) = page.as_mut() else { return };
    let now = crate::shop::now_ms();
    if request.generation != generation || request.inventory != inv || now.saturating_sub(request.opened) > 120_000 {
        *page = None;
        return;
    }
    if spec != request.spec { return; }
    let closed = crate::shopphonepage::vehicle_request_ms();
    if closed <= request.opened { request.already_here = Some(vehicle); }
    if !request.confirmed(vehicle, closed, now) { return; }
    *page = None;
    drop(page);
    collect(generation, if water::boat_spec(spec) { Collection::Boat } else { Collection::Car }, vehicle, model);
}

/// Keep script handles off the map thread and release the registry while
/// checking the entity. A newer pickup always wins over a late observation.
pub(crate) fn follow(me: Entity, generation: u64, observe: impl FnOnce(Entity, u64) -> Observation) {
    let Ok(mut guard) = PICKUP.try_lock() else { return };
    let Some(mut p) = *guard else { return };
    let now = crate::shop::now_ms();
    if !p.active(generation, me, now) {
        *guard = None;
        return;
    }
    if now < p.next || !crate::modsave::ready() { return; }
    drop(guard);
    p.next = now + 350;
    p.client = Some(me);
    let result = observe(p.vehicle, p.model);
    let mut guard = PICKUP.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_some_and(|old| old.generation == p.generation && old.expires == p.expires && old.vehicle == p.vehicle) {
        *guard = match result {
            Observation::Finished => None,
            Observation::StockMarker => Some(Pickup { at: None, ..p }),
            Observation::Track(at) => Some(Pickup { at: Some(at), ..p }),
        };
    }
}

pub(crate) fn ask(key: u32) {
    if crate::shopphone::aircraft_spec(key) {
        menu::status(crate::shopphone::AIRCRAFT_UNAVAILABLE);
        return;
    }
    if !crate::modsave::ready() || !menu::phone_app().0 || menu::screen() != menu::Screen::Home {
        menu::status("Open PandaMart on your phone to call the valet.");
        return;
    }
    *REQUEST.lock().unwrap_or_else(|e| e.into_inner()) = Some((key, crate::modsave::generation()));
}

/// # Safety
/// Called on the shop's script hook, as for shop::call.
pub(crate) unsafe fn tick(image: usize, original: usize) {
    let Ok(mut request) = REQUEST.try_lock() else { return };
    let Some((key, generation)) = request.take() else { return };
    drop(request);
    let Some(model) = vehicle_model(key).map(|m| m as u32) else { return };
    if !crate::modsave::ready() || generation != crate::modsave::generation() || image == 0 || original == 0 {
        return;
    }
    // SAFETY: the hook supplies both handlers. As in shopphone::live_tick,
    // read the player's current inventory rather than trust an old row.
    let (count, inventory) = unsafe {
        let me = crate::shop::call(original, &[]);
        if me[0] == 0 && me[1] == 0 {
            return;
        }
        let inventory = crate::shop::call(image + INVENTORY_ID_FROM_PED, &[me[0], me[1]])[0] as u32;
        if !crate::shopmoney::inventory_ready(image, inventory) {
            return;
        }
        let count = crate::shop::call(image + COUNT_WITH_ITEMID, &[u64::from(inventory), u64::from(key), 0])[0] as i64;
        if count == 1 && menu::phone_app().0 && menu::screen() == menu::Screen::Home
            && water::recall(image, generation, [me[0], me[1]], inventory, key)
        {
            return;
        }
        (count, inventory)
    };
    if count <= 0 {
        menu::status("This vehicle is no longer in My Vehicles.");
    } else if menu::valet::begin(model) {
        *PAGE.lock().unwrap_or_else(|e| e.into_inner()) = Some(Page {
            generation, inventory, spec: key, opened: crate::shop::now_ms(), already_here: None,
        });
        tracing::info!("valet: spec {key:#x}, model {model:#x}, owned {count}. Opening My Vehicles for the player to confirm.");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_new_delivery_after_confirming_the_request_can_be_marked() {
        let p = Page { generation: 1, inventory: 2, spec: 3, opened: 5000, already_here: Some([1, 8]) };
        assert!(!p.confirmed([2, 9], 0, 5100));
        assert!(!p.confirmed([2, 9], 4500, 5100));
        assert!(!p.confirmed([1, 8], 5100, 5200));
        assert!(!p.confirmed([2, 9], 5100, 40_000));
        assert!(p.confirmed([2, 9], 5100, 5200));
    }

    #[test]
    fn valet_actions_are_distinct_from_vehicle_and_property_items() {
        assert!(!VEHICLES.is_empty());
        for &(key, _) in VEHICLES.iter() {
            let action = action_key(key).unwrap();
            assert_eq!(vehicle_key(action), Some(key));
            assert_eq!(vehicle_key(key), None);
            assert!(!crate::shop::HOUSES.contains(&action));
        }
        assert_eq!(vehicle_key(FIRST + VEHICLES.len() as u32), None);
    }

    #[test]
    fn a_collection_is_limited_to_its_customer_save_and_window() {
        let p = Pickup {
            generation: 7, kind: Collection::Boat, vehicle: [3, 4], model: 91, client: Some([8, 9]),
            at: Some([10., 20., 2.]), next: 250, expires: 1000,
        };
        assert!(p.active(7, [8, 9], 999));
        assert!(!p.active(7, [8, 9], 1000));
        assert!(!p.active(8, [8, 9], 800));
        assert!(!p.active(7, [8, 10], 800));
    }
}
