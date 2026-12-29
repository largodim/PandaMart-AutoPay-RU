//! The vehicle shop's ground work (`LARP_SHOP_PROBE=1`): calls of the
//! title's script natives from our code, made on a script thread.
//!
//! The handler of PLAYER_PED_ID, which the title's scripts call many times
//! a frame, is detoured: inside a call of it we are on a script thread with
//! the script's context, so natives may be called there
//! (phone-mod\FINDINGS.md). This probe only READS: every five seconds it
//! logs the player's handle, position, money and inventory id.

use crate::modaddr::Addr;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::time::Instant;

/// Handlers by their offsets in the image (build 1794606036).
const PLAYER_PED_ID: Addr = Addr(0x450_4480);
const GET_ENTITY_COORDS: Addr = Addr(0x3c0_9d00);
const GET_PED_MONEY: Addr = Addr(0x4bc_d440);
pub(crate) const INVENTORY_ID_FROM_PED: Addr = Addr(0x3e8_a2d0);
/// Count of an item id in an inventory: (inventory, item id, bool).
const COUNT_WITH_ITEMID: Addr = Addr(0x3e8_a820);
/// The add request: (inventory, struct*) -> request id.
pub(crate) const ADD_REQUEST: Addr = Addr(0x3e8_9820);

/// The add request's struct type and its item entry's, the kind the game's
/// registration uses, its cost key, and where a registered vehicle goes
/// (phone-mod\FINDINGS.md: the moped registration).
const ADD_TYPE: u64 = 0xf6d4_fcb9_b1a6_f05f;
const ADD_KIND: u32 = 0x05a6_c39d;
pub(crate) const COST_KEY: u32 = 0xf845_93a4;
const PERSONAL_STORAGE_CITY: [u32; 4] = [0x8000_0000, 0, 0x40d8_afd4, 0xcf45_7ea7];
const SLOT_VEHICLE_0: u32 = 0x2255_fa35;

/// Ticks (five seconds each) with the player's own inventory, and the
/// test's state: 0 not sent, 1 sent.
static STEADY: AtomicU64 = AtomicU64::new(0);
static SENT: AtomicBool = AtomicBool::new(false);
/// The id the add request returned, to ask for its outcome.
static REQUEST: AtomicU64 = AtomicU64::new(0);
/// A request's outcome once it has ended: (inventory, request id, out[4]).
const REQUEST_OUTCOME: Addr = Addr(0x3e8_9f60);
/// An item the city save owns once (the Sultan), to check the count read.
const CONTROL_ITEM: u32 = 0x2077_09b7;

/// Zeroed memory that lives as long as the process, as 8-byte cells.
pub(crate) fn cells(n: usize) -> &'static mut [u64] {
    Box::leak(vec![0u64; n].into_boxed_slice())
}

/// A script array as the natives read it: count at +8, stride at +0x10,
/// elements from +0x28.
fn array(count: u32, stride: u32, data: &[u8]) -> *const u64 {
    let a = cells(5 + data.len().div_ceil(8) + 1);
    a[1] = u64::from(count) | u64::from(count) << 32;
    a[2] = u64::from(stride);
    // SAFETY: `a` has room for the header's 0x28 bytes and `data` after it.
    unsafe { std::ptr::copy_nonoverlapping(data.as_ptr(), a.as_mut_ptr().cast::<u8>().add(0x28), data.len()) };
    a.as_ptr()
}

/// The add request's struct for the item `key`, into personal storage's
/// first vehicle slot, with no payment and no extra entries.
fn add_struct(key: u32, payer: Option<[u32; 4]>) -> *const u64 {
    add_struct_to(key, 1, personal_storage(), storage_slot(key), payer)
}

/// The add request's struct for `count` of the item `key` under `parent`
/// in `slot`, paid from the cash item `payer` if one is named.
/// A cost key to ask with in place of the vehicles' (0 none).
pub(crate) static COST_OVERRIDE: AtomicU64 = AtomicU64::new(0);

/// The cost key that takes nothing (a Manchez had with it unpaid, run 51).
pub(crate) const FREE_KEY: u32 = 0x82f1_e033;
/// Stands for no cost key in a variant (written as 0 in the request).
const NO_KEY: u32 = 0xffff_ffff;
/// A request kind to ask with in place of the purchase's (0 none).
static KIND_OVERRIDE: AtomicU64 = AtomicU64::new(0);
static VARIANTS: std::sync::Mutex<Vec<(u32, u32, bool)>> = std::sync::Mutex::new(Vec::new());
pub(crate) static MORE_PAYERS: std::sync::Mutex<Vec<[u32; 4]>> = std::sync::Mutex::new(Vec::new());

pub(crate) fn add_struct_to(key: u32, count: u32, parent: [u32; 4], slot: u32, payer: Option<[u32; 4]>) -> *const u64 {
    // A test's own way of paying for this item: (cost key, unpaid).
    let variant = VARIANTS.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|v| v.0 == key).map(|v| (v.1, v.2));
    let payer = if variant.is_some_and(|v| v.1) { None } else { payer };
    let cost_key = match (COST_OVERRIDE.load(Ordering::Relaxed) as u32, variant) {
        (0, Some((NO_KEY, _))) => 0,
        (0, Some((k, _))) => k,
        (0, None) => COST_KEY,
        (k, _) => k,
    };
    // More stacks that may pay after the first (a house costs more than
    // one stack holds).
    let payers: Vec<[u32; 4]> = match payer {
        Some(p) => std::iter::once(p).chain(std::mem::take(&mut *MORE_PAYERS.lock().unwrap_or_else(|e| e.into_inner()))).collect(),
        None => Vec::new(),
    };
    let s = add_struct_paid(key, count, parent, slot, cost_key, &payers);
    // SAFETY: our own leaked cells, 16 of them.
    unsafe {
        if let k @ 1.. = KIND_OVERRIDE.load(Ordering::Relaxed) {
            *(s as *mut u64).add(1) = k;
        }
    }
    s
}

/// The add request's struct for `count` of item `key` under `parent` in
/// `slot`, asked with `cost_key`, paid from the cash items `payers` in turn
/// (none: unpaid). Uses no shared setting (shopmoney.rs builds with it).
pub(crate) fn add_struct_paid(key: u32, count: u32, parent: [u32; 4], slot: u32, cost_key: u32, payers: &[[u32; 4]]) -> *const u64 {
    ADD_SENT.store(STARTED.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1, Ordering::Relaxed);
    let kind = cells(4);
    kind[2] = ADD_TYPE;
    let mut place = Vec::new();
    for w in parent {
        place.extend_from_slice(&w.to_le_bytes());
    }
    place.extend_from_slice(&slot.to_le_bytes());
    let places = array(1, 0x14, &place);
    let mut to = [0u8; 16];
    to[8..].copy_from_slice(&(places as u64).to_le_bytes());
    let destinations = array(1, 0x10, &to);
    let s = cells(16);
    s[0] = kind.as_ptr() as u64;
    s[1] = u64::from(ADD_KIND);
    s[2] = u64::from(key) << 32;
    s[3] = u64::from(count) | u64::from(cost_key) << 32;
    s[5] = destinations as u64;
    // The cash items that pay, as the game's registration names them
    // (currency_cash, then the items' GUIDs).
    if !payers.is_empty() {
        let mut guid = Vec::new();
        for p in payers {
            for w in p {
                guid.extend_from_slice(&w.to_le_bytes());
            }
        }
        let list = array(payers.len() as u32, 0x10, &guid);
        let mut cost = [0u8; 16];
        cost[..4].copy_from_slice(&0x7c40_7083u32.to_le_bytes());
        cost[8..].copy_from_slice(&(list as u64).to_le_bytes());
        s[7] = array(1, 0x10, &cost) as u64;
    }
    s.as_ptr()
}

/// An add request placed where the game itself would put the item: no
/// destination, the placement key 0xe4df46d5 (the item's "default" path) at
/// +0x20 (research 2026-12-11, FUN_142eb92f0). Nothing paid: `cost_key`
/// must be a free record of the item.
pub(crate) fn add_struct_default(key: u32, count: u32, cost_key: u32) -> *const u64 {
    ADD_SENT.store(STARTED.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1, Ordering::Relaxed);
    let kind = cells(4);
    kind[2] = ADD_TYPE;
    let s = cells(16);
    s[0] = kind.as_ptr() as u64;
    s[1] = u64::from(ADD_KIND);
    s[2] = u64::from(key) << 32;
    s[3] = u64::from(count) | u64::from(cost_key) << 32;
    s[4] = 0xe4df_46d5;
    s.as_ptr()
}

/// A remove request (native 0x57630A15EAAA0AC4, handler 0x3e8b8b0; research
/// 2026-12-11: processor FUN_1413b6f50 takes `count` from the stack and
/// deletes it at 0). `kind`: "sold" 0x644afcbe, "removed" 0x2580f5bb.
pub(crate) fn remove_struct(id: u32, guid: [u32; 4], count: i64, kind: u32) -> *const u64 {
    let block = cells(4);
    block[2] = 0x5c1d_1191_fbc3_6cf7;
    let s = cells(8);
    s[0] = block.as_ptr() as u64;
    s[1] = u64::from(kind);
    s[2] = u64::from(id) << 32;
    s[3] = u64::from(guid[0]) | u64::from(guid[1]) << 32;
    s[4] = u64::from(guid[2]) | u64::from(guid[3]) << 32;
    s[5] = count as u64;
    s.as_ptr()
}

pub(crate) const REMOVE_REQUEST: Addr = Addr(0x3e8_b8b0);

/// Every item of `id` under `guid`, `depth` levels down.
///
/// # Safety
/// As `call`.
pub(crate) unsafe fn items_with(image: usize, inventory: u32, guid: [u32; 4], depth: usize, id: u32, found: &mut Vec<Item>) {
    // SAFETY: by contract.
    for c in unsafe { children(image, inventory, guid) } {
        if c.id == id {
            found.push(c);
        } else if depth > 0 && !GARAGES.iter().any(|g| g.0 == c.id) {
            // SAFETY: by contract.
            unsafe { items_with(image, inventory, c.guid, depth - 1, id, found) };
        }
    }
}

/// Reads of the inventory: one item by its GUID (inventory, GUID*, out*, 0),
/// a parent's child by index (inventory, GUID*, index, out*), and the GUID
/// of an item id under a parent in a slot (inventory, GUID*, id, slot, out*).
const GET_ITEM: Addr = Addr(0x3e8_a4b0);
const ITEM_CHILD: Addr = Addr(0x3e8_a3f0);
const GUID_FROM_ITEMID: Addr = Addr(0x3e8_a200);
/// A vehicle the city save owns in personal storage (baller8), to compare
/// its rows with the bought one's.
const OWNED_VEHICLE: [u32; 4] = [0x8000_0000, 0, 0x40d8_afd4, 0x3f1b_abaf];
/// The other cash item seen in the city save.
const OTHER_CASH: [u32; 4] = [0x8000_0000, 0, 0x40d8_afd4, 0xe87b_5a3b];

/// An item as the read natives return it.
#[derive(Clone, Copy)]
pub(crate) struct Item {
    pub(crate) guid: [u32; 4],
    pub(crate) id: u32,
    pub(crate) parent: [u32; 4],
    pub(crate) slot: u32,
    pub(crate) count: i64,
}

fn item_of(out: &[u32; 64]) -> Item {
    Item { guid: [out[0], out[1], out[2], out[3]], id: out[4], parent: [out[5], out[6], out[7], out[8]], slot: out[9], count: i64::from(out[12]) | i64::from(out[13]) << 32 }
}

/// The item with `guid`, if the inventory has it.
///
/// # Safety
/// As `call`.
pub(crate) unsafe fn get_item(image: usize, inventory: u32, guid: [u32; 4]) -> Option<Item> {
    let mut key = [0u32; 16];
    key[..4].copy_from_slice(&guid);
    let mut out = [0u32; 64];
    // SAFETY: by contract; both buffers are larger than what the native uses.
    let ok = unsafe { call(image + GET_ITEM, &[u64::from(inventory), key.as_mut_ptr() as u64, out.as_mut_ptr() as u64, 0]) };
    (ok[0] & 0xff != 0 && out[0] == 0x8000_0000).then(|| item_of(&out))
}

/// The children of `guid`, at most 1024.
///
/// # Safety
/// As `call`.
pub(crate) unsafe fn children(image: usize, inventory: u32, guid: [u32; 4]) -> Vec<Item> {
    let mut all = Vec::new();
    for index in 0..1024u64 {
        let mut key = [0u32; 16];
        key[..4].copy_from_slice(&guid);
        let mut out = [0u32; 64];
        // SAFETY: by contract; both buffers are larger than what the native uses.
        let ok = unsafe { call(image + ITEM_CHILD, &[u64::from(inventory), key.as_mut_ptr() as u64, index, out.as_mut_ptr() as u64]) };
        if ok[0] & 0xff == 0 || out[0] != 0x8000_0000 {
            break;
        }
        all.push(item_of(&out));
    }
    all
}

/// Logs `guid`'s item and its rows below, `depth` levels down.
///
/// # Safety
/// As `call`.
unsafe fn log_tree(image: usize, inventory: u32, what: &str, guid: [u32; 4], depth: usize, level: usize) {
    // SAFETY: by contract.
    let (me, below) = unsafe { (get_item(image, inventory, guid), children(image, inventory, guid)) };
    let pad = "  ".repeat(level);
    match me {
        Some(i) => tracing::info!("shop tree {what}: {pad}{:08x}:{:08x} item {:#010x} parent {:08x}:{:08x} slot {:#010x} count {} children {}", i.guid[2], i.guid[3], i.id, i.parent[2], i.parent[3], i.slot, i.count, below.len()),
        None => tracing::info!("shop tree {what}: {pad}{:08x}:{:08x} not found, children {}", guid[2], guid[3], below.len()),
    }
    if depth > 0 {
        for c in below {
            // SAFETY: by contract.
            unsafe { log_tree(image, inventory, what, c.guid, depth - 1, level + 1) };
        }
    }
}

/// The cash item named by LARP_SHOP_PAY.
fn payer() -> Option<[u32; 4]> {
    let v = std::env::var("LARP_SHOP_PAY").ok()?;
    let (h, l) = v.split_once(':')?;
    Some([0x8000_0000, 0, u32::from_str_radix(h, 16).ok()?, u32::from_str_radix(l, 16).ok()?])
}

/// Logs the counts of the paying cash item and the other one seen, and
/// the rows of personal storage one level down.
///
/// # Safety
/// As `call`.
unsafe fn log_state(image: usize, inventory: u32, when: &str) {
    for cash in payer().into_iter().chain([OTHER_CASH]) {
        // SAFETY: by contract.
        match unsafe { get_item(image, inventory, cash) } {
            Some(i) => tracing::info!("shop cash {when}: {:08x}:{:08x} item {:#010x} count {}", cash[2], cash[3], i.id, i.count),
            None => tracing::info!("shop cash {when}: {:08x}:{:08x} not found", cash[2], cash[3]),
        }
    }
    // SAFETY: by contract.
    unsafe { log_tree(image, inventory, when, personal_storage(), 1, 0) };
}

/// Whether the state before and the state after the request were logged.
static BEFORE: AtomicBool = AtomicBool::new(false);
static AFTER: AtomicBool = AtomicBool::new(false);

/// The move request: (inventory, struct*) -> request id; its struct type,
/// kind and second word as the game's parking sent them.
const MOVE_REQUEST: Addr = Addr(0x3e8_afa0);
const MOVE_TYPE: u64 = 0x9d55_8bed_baf4_7087;
const MOVE_KIND: u32 = 0xdfad_cfb3;
const MOVE_WORD: u32 = 0x74b3_1be3;
/// garage_01, garage_02, garage_03 with the vehicle spots each is said to
/// have, and slotid_vehicle_0..2.
pub(crate) const GARAGES: [(u32, usize); 3] = [(0xb614_395b, 1), (0x87d5_5cde, 2), (0xfb90_4456, 3)];
const VEHICLE_SLOTS: [u32; 3] = [0x2255_fa35, 0x1142_580e, joaat(b"slotid_vehicle_2")];

/// The title's name hash (Jenkins one-at-a-time, lower case).
pub(crate) const fn joaat(name: &[u8]) -> u32 {
    let mut h = 0u32;
    let mut i = 0;
    while i < name.len() {
        h = h.wrapping_add(name[i].to_ascii_lowercase() as u32);
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
        i += 1;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h.wrapping_add(h << 15)
}

/// The move request's struct: `item` under `parent` in `slot`.
fn move_struct(item: [u32; 4], parent: [u32; 4], slot: u32) -> *const u64 {
    move_struct_count(item, parent, slot, 1)
}

/// The move request's struct, `count` of the item (shopprobe.rs: part of a
/// cash stack into another account), and the native.
pub(crate) const MOVE_REQUEST_AT: Addr = MOVE_REQUEST;
pub(crate) fn move_struct_count(item: [u32; 4], parent: [u32; 4], slot: u32, count: u32) -> *const u64 {
    let kind = cells(4);
    kind[2] = MOVE_TYPE;
    let s = cells(16);
    s[0] = kind.as_ptr() as u64;
    let mut words = [0u32; 32];
    words[2] = MOVE_KIND;
    words[4] = MOVE_WORD;
    words[5..9].copy_from_slice(&item);
    words[9..13].copy_from_slice(&parent);
    words[13] = slot;
    words[14] = count;
    for (i, pair) in words.chunks(2).enumerate().skip(1) {
        s[i] = u64::from(pair[0]) | u64::from(pair[1]) << 32;
    }
    s.as_ptr()
}

/// The request the title sends on a vehicle item when it is registered
/// (flag 1) or stored (flag 0): native 0x14CF9C31606769B5, struct type
/// 0x79458ebd7706446f, kind 0x5fc0cebb, the item's GUID, the flag. The
/// phone's personal list reads the bit it sets (0x0AAC99DD4E228B5E).
pub(crate) const EQUIP_REQUEST: Addr = Addr(0x3e8_b790);
pub(crate) fn equip_struct(item: [u32; 4], on: bool, data: u64) -> *const u64 {
    let kind = cells(4);
    kind[2] = 0x7945_8ebd_7706_446f_u64.wrapping_neg();
    let s = cells(16);
    s[0] = kind.as_ptr() as u64;
    let mut words = [0u32; 32];
    words[2] = 0x5fc0_cebb;
    words[4] = MOVE_WORD;
    words[5..9].copy_from_slice(&item);
    words[9] = u32::from(on);
    for (i, pair) in words.chunks(2).enumerate().skip(1) {
        s[i] = u64::from(pair[0]) | u64::from(pair[1]) << 32;
    }
    // +0x28: the item's attached data (a script struct), or none.
    s[5] = data;
    s.as_ptr()
}

/// _INVENTORY_GET_FULL_INVENTORY_ITEM_DATA (inventory, GUID*): the address
/// of the item's attached data as a script struct, or 0.
const FULL_DATA: Addr = Addr(0x3e8_a5d0);

/// A property can have two identical containers. Only the regular
/// container supplies player spaces. The ambient container supplies scenery.
pub(crate) fn player_bays(holder_slot: u32, garage: &Item) -> Option<usize> {
    if holder_slot != joaat(b"slotid_garage_container") || garage.slot != joaat(b"slotid_garage") {
        return None;
    }
    GARAGES.iter().find(|g| g.0 == garage.id).map(|g| g.1)
}

/// Some saves park several vehicles in the same numbered slot. Check
/// occupancy as well as the slot hashes before claiming a free bay.
fn available_slot(id: u32, used: &[u32]) -> Option<u32> {
    let cap = GARAGES.iter().find(|g| g.0 == id)?.1;
    if used.len() >= cap {
        return None;
    }
    VEHICLE_SLOTS[..cap].iter().copied().find(|s| !used.contains(s))
}

fn no_parking() -> String {
    "No free garage spot. Buy a garage or free a space first.".into()
}

struct GarageOccupancy {
    garage: Item,
    property: u32,
    taken: Vec<u32>,
}

impl GarageOccupancy {
    fn available(&self) -> Option<([u32; 4], u32, u32)> {
        available_slot(self.garage.id, &self.taken).map(|s| (self.garage.guid, s, self.property))
    }
}

// A vehicle can sit under one garage while its parked data still names
// another property's bay. Keep its physical slot occupied as well. Only
// count a known parked state with an intact serial and matching slot.
fn remote_bay(property: u32, car: Item, data: &[u64; 14]) -> Option<(u32, u32)> {
    let destination = data[5] as u32;
    (property != 0 && destination != 0 && destination != property
        && car.count == 1 && car.guid[2..] != [0; 2]
        && data[0] != 0 && (data[1] >> 32) as u32 == car.slot && data[2] >> 32 != 0
        && matches!(data[4] >> 32, 0x20 | 0x30 | 0x60 | 0x70))
        .then_some((destination, car.slot))
}

fn reserve_bays(garages: &mut [GarageOccupancy], claims: &[(u32, u32)]) {
    for &(property, slot) in claims {
        // One logical bay only, even when a home has multiple garage
        // containers or this reservation has already been counted.
        if garages.iter().any(|g| g.property == property && g.taken.contains(&slot)) {
            continue;
        }
        if let Some(g) = garages.iter_mut().find(|g| {
            g.property == property && GARAGES.iter().any(|&(kind, n)| kind == g.garage.id && g.taken.len() < n && VEHICLE_SLOTS[..n].contains(&slot))
        }) {
            g.taken.push(slot);
        }
    }
}

/// Resolve reservations after the whole walk so a car stored later in
/// the inventory can protect a bay in its first garage. Read only.
///
/// # Safety
/// As `call`.
unsafe fn garages(image: usize, inventory: u32, top: [u32; 4]) -> Vec<GarageOccupancy> {
    let mut found = Vec::new();
    let mut claims = Vec::new();
    // SAFETY: by contract.
    unsafe { scan_garages(image, inventory, top, 4, &mut found, &mut claims) };
    reserve_bays(&mut found, &claims);
    found
}

/// # Safety
/// As `call`.
unsafe fn scan_garages(image: usize, inventory: u32, guid: [u32; 4], depth: usize, found: &mut Vec<GarageOccupancy>, claims: &mut Vec<(u32, u32)>) {
    // SAFETY: by contract.
    let below = unsafe { children(image, inventory, guid) };
    for c in below {
        if c.id == 0x7c40_7083 {
            continue;
        }
        if GARAGES.iter().any(|g| g.0 == c.id) {
            // SAFETY: read the garage's immediate holder, whose slot
            // distinguishes the player's garage from the ambient one.
            let Some(holder) = (unsafe { get_item(image, inventory, c.parent) }) else { continue };
            let Some(n) = player_bays(holder.slot, &c) else { continue };
            // SAFETY: only read vehicles in the player's current garage.
            unsafe {
                let Some(property) = get_item(image, inventory, holder.parent).filter(|p| p.slot == SLOT_PROPERTY && p.id != 0) else { continue };
                let cars = children(image, inventory, c.guid);
                for &car in &cars {
                    if car.parent == c.guid && VEHICLE_SLOTS[..n].contains(&car.slot)
                        && crate::shopvalet::vehicle_model(car.id).is_some()
                        && let Some(data) = vehicle_data(image, inventory, car.guid)
                        && let Some(bay) = remote_bay(property.id, car, &data)
                    {
                        claims.push(bay);
                    }
                }
                found.push(GarageOccupancy { garage: c, property: property.id, taken: cars.iter().map(|v| v.slot).collect() });
            }
        } else if depth > 0 {
            // SAFETY: by contract.
            unsafe { scan_garages(image, inventory, c.guid, depth - 1, found, claims) };
        }
    }
}

/// 0 no move sent, 1 sent, 2 its end logged; and the item moved.
static MOVED: AtomicU64 = AtomicU64::new(0);
static TARGET: std::sync::Mutex<([u32; 4], u32)> = std::sync::Mutex::new(([0; 4], 0));
static BOUGHT: std::sync::Mutex<[u32; 4]> = std::sync::Mutex::new([0; 4]);

/// VI_CREATE_VEHICLE_ASYNC: 14 cells as the title's scripts pass them
/// (phone-mod\args-smoke.txt): model hash, position, heading, flags, a
/// pointer and a word of the calling script.
const CREATE_VEHICLE: Addr = Addr(0x4a8_0260);
/// The spawn test's result cell and our stand-in for the script's pointer.
static SPAWN_TICKS: AtomicU64 = AtomicU64::new(0);
static SPAWN_LOGS: AtomicU64 = AtomicU64::new(0);
static SPAWNED: AtomicU64 = AtomicU64::new(0);
static SPAWN_BUFFER: AtomicUsize = AtomicUsize::new(0);

#[cfg(target_os = "linux")]
use larp_loader::win::{GetCurrentProcess, ReadProcessMemory};
#[cfg(windows)]
unsafe extern "system" {
    fn GetCurrentProcess() -> isize;
    fn ReadProcessMemory(process: isize, at: usize, to: *mut u8, len: usize, read: *mut usize) -> i32;
}

/// `len` bytes at `at`, or none if they cannot be read.
#[allow(dead_code)]
fn raw(at: usize, len: usize) -> Vec<u8> {
    if at < 0x1_0000 || at >> 47 != 0 || len == 0 {
        return Vec::new();
    }
    let mut to = vec![0u8; len];
    let mut got = 0usize;
    // SAFETY: writes at most `len` bytes into `to`; fails, not faults, on
    // memory that cannot be read.
    let ok = unsafe { ReadProcessMemory(GetCurrentProcess(), at, to.as_mut_ptr(), len, &mut got) };
    to.truncate(if ok == 0 { 0 } else { got });
    to
}

/// `len` bytes at `at` as hex, or why not.
fn peek(at: usize, len: usize) -> String {
    if at < 0x1_0000 || at >> 47 != 0 {
        return "not a pointer".into();
    }
    let mut to = vec![0u8; len];
    let mut got = 0usize;
    // SAFETY: writes at most `len` bytes into `to`; fails, not faults, on
    // memory that cannot be read.
    let ok = unsafe { ReadProcessMemory(GetCurrentProcess(), at, to.as_mut_ptr(), len, &mut got) };
    if ok == 0 || got != len {
        return "unreadable".into();
    }
    to.chunks(8).map(|c| c.iter().map(|b| format!("{b:02x}")).collect::<String>() + " ").collect()
}

/// The title's own calls of VI_CREATE_VEHICLE_ASYNC are watched: cell 12
/// is an object of the engine's and cell 13 a word that goes with it, which
/// our call reuses (a zeroed buffer of ours made no vehicle).
static CREATE_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static GAME_CELL_12: AtomicU64 = AtomicU64::new(0);
static GAME_CELL_13: AtomicU64 = AtomicU64::new(0);
static GAME_SPAWNS: AtomicU64 = AtomicU64::new(0);
static OURS: AtomicBool = AtomicBool::new(false);

extern "win64" fn create_vehicle(context: *mut Context) {
    // SAFETY: the context a native handler is given: 14 argument cells.
    unsafe {
        if !OURS.load(Ordering::Relaxed) && (*context).argc >= 14 {
            let cells = std::slice::from_raw_parts((*context).args, 14);
            GAME_CELL_12.store(cells[12], Ordering::Relaxed);
            GAME_CELL_13.store(cells[13], Ordering::Relaxed);
            if GAME_SPAWNS.fetch_add(1, Ordering::Relaxed) < 12 {
                tracing::info!("shop spawn: the title's own call: cells {:x?}", cells);
            }
        }
        let handler: extern "win64" fn(*mut Context) = std::mem::transmute(CREATE_ORIGINAL.load(Ordering::Acquire));
        handler(context);
        if !OURS.load(Ordering::Relaxed) && GAME_SPAWNS.load(Ordering::Relaxed) <= 12 {
            let result = *(*context).results;
            tracing::info!("shop spawn: the title's own call returned {result:#x} -> {}", peek(result as usize, 0x60));
        }
    }
}

static ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static IMAGE: AtomicUsize = AtomicUsize::new(0);
static BUSY: AtomicBool = AtomicBool::new(false);
static NEXT_MS: AtomicU64 = AtomicU64::new(0);
static STARTED: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

/// What a native handler is given: the argument cells, the result cells,
/// the number of argument cells.
#[repr(C)]
struct Context {
    args: *mut u64,
    results: *mut u64,
    argc: i32,
    reserved: u32,
}

/// Calls the native handler at `at` with `args`; its four result cells.
///
/// # Safety
/// On a script thread of the title, inside a native call; `at` is a native
/// handler and `args` are what it takes.
pub(crate) unsafe fn call(at: usize, args: &[u64]) -> [u64; 4] {
    if at < 0x1_0000 {
        return [0; 4];
    }
    let mut cells = [0u64; 32];
    cells[..args.len()].copy_from_slice(args);
    let mut results = [0u64; 4];
    let mut context = Context { args: cells.as_mut_ptr(), results: results.as_mut_ptr(), argc: args.len() as i32, reserved: 0 };
    // SAFETY: by contract.
    let handler: extern "win64" fn(*mut Context) = unsafe { std::mem::transmute(at) };
    handler(&mut context);
    results
}

// Standalone ViceHook owns this callback on Windows. Keeping its API in
// the DLL front end leaves the built-in loader and PengVIn independent.
static HOST_PLAYER: std::sync::OnceLock<fn() -> [u64; 2]> = std::sync::OnceLock::new();

extern "win64" fn host_player_adapter(context: *mut Context) {
    let Some(player) = HOST_PLAYER.get() else { return };
    // SAFETY: only call() invokes this adapter, with a live Context and
    // four output cells. The player handle occupies its first two.
    unsafe {
        if let Some(ctx) = context.as_mut() && !ctx.results.is_null() {
            std::ptr::copy_nonoverlapping(player().as_ptr(), ctx.results, 2);
        }
    }
}

#[cfg(windows)]
#[allow(dead_code)] // The built-in loader never registers an external script.
pub(crate) fn host_tick() {
    if HOST_PLAYER.get().is_some() {
        work(host_player_adapter as *const () as usize);
    }
}

/// In place of PLAYER_PED_ID's handler: the handler, then the shop's work.
#[cfg(not(target_os = "linux"))]
extern "win64" fn player_ped_id(context: *mut Context) {
    let original = ORIGINAL.load(Ordering::Acquire);
    // SAFETY: the handler as it was (the detour's trampoline).
    let handler: extern "win64" fn(*mut Context) = unsafe { std::mem::transmute(original) };
    handler(context);
    work(original);
}

// The same on Linux, with the address the call returns to: the shop works
// only when the title's own scripts call (larp_loader::pengvin::Gate).
#[cfg(target_os = "linux")]
larp_loader::native_hook!(fn player_ped_id => player_ped_id_from);

#[cfg(target_os = "linux")]
static GATE: larp_loader::pengvin::Gate = larp_loader::pengvin::Gate::new();

#[cfg(target_os = "linux")]
extern "win64" fn player_ped_id_from(context: *mut Context, caller: usize) {
    let from_script = crate::shoprooms::take_script_dispatch();
    let original = ORIGINAL.load(Ordering::Acquire);
    // SAFETY: the handler as it was (the detour's trampoline).
    let handler: extern "win64" fn(*mut Context) = unsafe { std::mem::transmute(original) };
    handler(context);
    let effective_caller = if from_script {
        IMAGE.load(Ordering::Relaxed)
    } else {
        caller
    };
    if let larp_loader::pengvin::Pass::Stuck(step) = GATE.run(effective_caller, || work(original)) {
        tracing::error!("shop: no answer from its work in {step} for seconds: off until that is done");
    }
}

/// Names the part at work, for the log if it does not finish (Linux).
fn step(_name: &'static &'static str) {
    #[cfg(target_os = "linux")]
    GATE.step(_name);
}

/// The shop's work on a script's call, at most as often as each part asks.
fn work(original: usize) {
    step(&"requests");
    crate::modaddr::tick(IMAGE.load(Ordering::Relaxed), original);
    buy_from_environment();
    ask_from_environment();
    buy_tick();
    watch_request();
    // The rows' names from the title's own text (shopnames.rs).
    step(&"shopnames");
    crate::shopnames::tick(IMAGE.load(Ordering::Relaxed));
    // The phone app's prices (shopphone.rs).
    step(&"shopphone");
    crate::shopphone::tick(IMAGE.load(Ordering::Relaxed), original);
    // Houses and garages in the world: test switches (shopgoto.rs).
    step(&"shopgoto");
    crate::shopgoto::tick(IMAGE.load(Ordering::Relaxed), original);
    // With the shop on: a way into the properties the player owns
    // (shopentry.rs), the state kept per save (modsave.rs), the one money
    // route (shopmoney.rs), the businesses (business.rs), the drug empire
    // (shopempire.rs), the mod's map blips (shopmap.rs) and the clock's test
    // advances (shopclock.rs).
    static SHOP_ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *SHOP_ON.get_or_init(|| larp_core::given::var("LARP_SHOP").as_deref() == Some("1")) {
        let image = IMAGE.load(Ordering::Relaxed);
        let now = STARTED.get_or_init(Instant::now).elapsed().as_millis() as u64;
        step(&"shopentry");
        crate::shopentry::tick(image, original);
        // SAFETY: inside a script's call of a native, on its thread; the
        // natives these call are this image's (each module checks the build
        // before it acts; modsave's natives only read).
        unsafe {
            step(&"modsave");
            crate::modsave::tick(image, original, now);
            step(&"shopmoney");
            crate::shopmoney::tick(image);
            step(&"shopbag");
            crate::shopbag::tick(image);
        }
        step(&"business");
        crate::business::tick(image, original);
        step(&"shopempire");
        crate::shopempire::tick(image, original);
        step(&"shopmap");
        crate::shopmap::tick(image);
        // SAFETY: as above.
        step(&"shopclock");
        unsafe { crate::shopclock::tick(image, now) };
        // Photos for the sales pages (shopphotos.rs): LARP_SHOP_PHOTOS only.
        step(&"shopphotos");
        crate::shopphotos::tick(image, original);
        // The mod's lines in the title's own prompts and notices (shophud.rs).
        step(&"shophud");
        crate::shophud::tick(image, original);
        // Test probes, each behind its own switch (shopprobe.rs).
        step(&"shopprobe");
        crate::shopprobe::tick(image, original);
        // New rooms from the title's props (shoprooms.rs).
        step(&"shoprooms");
        crate::shoprooms::tick(image, original);
        // Things to do at home: sleep, eat, shower, work out (shophome.rs).
        step(&"shophome");
        crate::shophome::tick(image, original);
        // The cash stash in the main home (shopstash.rs).
        step(&"shopstash");
        crate::shopstash::tick(image, original);
        // The homes' packs being bought (shoppacks.rs).
        // SAFETY: as above.
        step(&"shoppacks");
        unsafe { crate::shoppacks::tick(image, original) };
        // Pets being bought (shoppets.rs).
        // SAFETY: as above.
        step(&"shoppets");
        unsafe { crate::shoppets::tick(image, original) };
        // A yacht's crew being hired (shopyacht.rs).
        // SAFETY: as above.
        step(&"shoprooms::yacht");
        unsafe { crate::shoprooms::yacht::buy_tick(image, original) };
        // The cruise ship being bought (shopcruise.rs).
        // SAFETY: as above.
        step(&"shoprooms::cruise");
        unsafe { crate::shoprooms::cruise::buy_tick(image, original) };
        // Bodyguards: hire fees, wages, their lines (shopguards.rs).
        if crate::shoprooms::guards::enabled() {
            step(&"shoprooms::guards");
            crate::shoprooms::guards::tick(image, original);
        }
        // Bribes: their charges, the look-away kept (shopbribes.rs).
        step(&"shoprooms::bribes");
        crate::shoprooms::bribes::tick(image, original);
        // The parking lot: its purchase, its lines and Hold Y (shoplot.rs).
        step(&"shoprooms::lot");
        crate::shoprooms::lot::tick(image, original);
        step(&"shopvalet");
        unsafe { crate::shopvalet::tick(image, original) };
        // Business and operation upgrades being bought (shopupgrades.rs).
        // SAFETY: as above.
        step(&"business::upgrades");
        unsafe { crate::business::upgrades::tick(image, original) };
    }
    step(&"probe");
    if !PROBE.load(Ordering::Relaxed) {
        return;
    }
    let now = STARTED.get_or_init(Instant::now).elapsed().as_millis() as u64;
    if now < NEXT_MS.load(Ordering::Relaxed) || BUSY.swap(true, Ordering::Acquire) {
        return;
    }
    NEXT_MS.store(now + 5000, Ordering::Relaxed);
    let image = IMAGE.load(Ordering::Relaxed);
    // SAFETY: we are inside a script's call of a native, on its thread;
    // the handlers are this image's and take these arguments; all four only
    // read.
    unsafe {
        let me = call(original, &[]);
        if me[0] != 0 || me[1] != 0 {
            let at = call(image + GET_ENTITY_COORDS, &[me[0], me[1], 1]);
            let money = call(image + GET_PED_MONEY, &[me[0], me[1]]);
            let inventory = call(image + INVENTORY_ID_FROM_PED, &[me[0], me[1]]);
            // LARP_SHOP_SPAWN=<model hash>: the vehicle made 3 m from the
            // player 25 s in, then what the call returned, watched.
            if let Some(model) = std::env::var("LARP_SHOP_SPAWN").ok().and_then(|v| u32::from_str_radix(v.trim_start_matches("0x"), 16).ok()) {
                let ticks = SPAWN_TICKS.fetch_add(1, Ordering::Relaxed);
                if ticks >= 5 && SPAWNED.load(Ordering::Relaxed) == 0 && GAME_CELL_12.load(Ordering::Relaxed) != 0 && crate::shoprooms::spawn_allowed(image) {
                    let x = f32::from_bits(at[0] as u32) + 3.0;
                    let y = f32::from_bits((at[0] >> 32) as u32) + 3.0;
                    let z = f32::from_bits(at[1] as u32) + 0.5;
                    let buffer = GAME_CELL_12.load(Ordering::Relaxed) as usize;
                    SPAWN_BUFFER.store(buffer, Ordering::Relaxed);
                    let word = GAME_CELL_13.load(Ordering::Relaxed);
                    OURS.store(true, Ordering::Relaxed);
                    let args = [
                        u64::from(model),
                        0,
                        0,
                        0xffff_ffff_0000_0000,
                        u64::from(x.to_bits()) | u64::from(y.to_bits()) << 32,
                        u64::from(z.to_bits()) | u64::from(x.to_bits()) << 32,
                        u64::from((-1.57f32).to_bits()),
                        0xffff_ffff_0001_0000,
                        0x0001_0100_0000_0000,
                        1,
                        0xbf80_0000_0000_0000,
                        0,
                        buffer as u64,
                        word,
                    ];
                    let result = call(image + CREATE_VEHICLE, &args);
                    OURS.store(false, Ordering::Relaxed);
                    SPAWNED.store(result[0].max(1), Ordering::Relaxed);
                    tracing::info!("shop spawn: model {model:#x} at ({x:.1} {y:.1} {z:.1}): returned {:x?}", result);
                } else if SPAWNED.load(Ordering::Relaxed) != 0 && SPAWN_LOGS.fetch_add(1, Ordering::Relaxed) < 5 {
                    let task = SPAWNED.load(Ordering::Relaxed) as usize;
                    tracing::info!("shop spawn: result {task:#x} -> {}; our buffer -> {}", peek(task, 0x80), peek(SPAWN_BUFFER.load(Ordering::Relaxed), 0x80));
                }
            }
            let test = std::env::var("LARP_SHOP_ADD").ok().and_then(|v| u32::from_str_radix(v.trim_start_matches("0x"), 16).ok());
            if let Some(key) = test {
                let id = inventory[0] as u32;
                let steady = if id == 0xc000_0003 || id == 0xc000_0002 { STEADY.fetch_add(1, Ordering::Relaxed) + 1 } else { STEADY.swap(0, Ordering::Relaxed) * 0 };
                let count = call(image + COUNT_WITH_ITEMID, &[u64::from(id), u64::from(key), 0]);
                let control = call(image + COUNT_WITH_ITEMID, &[u64::from(id), u64::from(CONTROL_ITEM), 0]);
                tracing::info!("shop test: inventory {id:#x}, item {key:#x} count {}, control item count {}", count[0] as i64, control[0] as i64);
                let sent = REQUEST.load(Ordering::Relaxed);
                if sent != 0 {
                    let mut out = [0u32; 8];
                    let ended = call(image + REQUEST_OUTCOME, &[u64::from(id), sent, out.as_mut_ptr() as u64]);
                    if ended[0] & 0xff != 0 {
                        tracing::info!("shop test: request {sent:#x} ended {} outcome {:x?}", ended[0] & 0xff, out);
                    }
                    // The request's own record, through the title's two
                    // lookups (inventory by id, request by id): its state
                    // at +0xec and the bytes around it.
                    let inventories = *((image + Addr(0xa92_2bd8)) as *const usize);
                    let find_inventory: extern "win64" fn(usize, u32) -> usize = std::mem::transmute(image + Addr(0xb4_4d50));
                    let find_request: extern "win64" fn(usize, u32) -> usize = std::mem::transmute(image + Addr(0xc3_8260));
                    let inv = find_inventory(inventories, id);
                    if inv != 0 {
                        let record = find_request(*((inv + 0x10) as *const usize), sent as u32);
                        if record != 0 {
                            let bytes = std::slice::from_raw_parts(record as *const u8, 0x140);
                            let hex: String = bytes.chunks(8).map(|c| c.iter().map(|b| format!("{b:02x}")).collect::<String>() + " ").collect();
                            tracing::info!("shop test: request {sent:#x} record state {} bytes {hex}", *((record + 0xec) as *const i32));
                        }
                    }
                }
                if steady == 6 && !BEFORE.swap(true, Ordering::Relaxed) {
                    log_state(image, id, "before");
                    log_tree(image, id, "owned", OWNED_VEHICLE, 3, 0);
                }
                if STATE.load(Ordering::Relaxed) == -2 && !AFTER.swap(true, Ordering::Relaxed) {
                    log_state(image, id, "after");
                    let mut parent = [0u32; 16];
                    parent[..4].copy_from_slice(&personal_storage());
                    let mut out = [0u32; 64];
                    let found = call(image + GUID_FROM_ITEMID, &[u64::from(id), parent.as_mut_ptr() as u64, u64::from(key), u64::from(SLOT_VEHICLE_0), out.as_mut_ptr() as u64]);
                    tracing::info!("shop test: GUID of item {key:#x} in personal storage: found {} out {:x?}", found[0] & 0xff, &out[..8]);
                    if found[0] & 0xff != 0 && out[0] == 0x8000_0000 {
                        let bought = [out[0], out[1], out[2], out[3]];
                        log_tree(image, id, "bought", bought, 3, 0);
                        // The garages, from the top of the tree down, and
                        // the move into the first one with a free spot.
                        let mut top = personal_storage();
                        while let Some(i) = get_item(image, id, top) {
                            if i.parent[2] == 0 && i.parent[3] == 0 || get_item(image, id, i.parent).is_none() {
                                break;
                            }
                            top = i.parent;
                        }
                        let all = garages(image, id, top);
                        tracing::info!("shop garages: top {:08x}:{:08x}, {} garage items", top[2], top[3], all.len());
                        let mut target = None;
                        for GarageOccupancy { garage: g, taken, .. } in &all {
                            let free = available_slot(g.id, taken);
                            tracing::info!("shop garages: {:08x}:{:08x} item {:#010x} parent {:08x}:{:08x} slot {:#010x} children in slots {:x?} free {:x?}", g.guid[2], g.guid[3], g.id, g.parent[2], g.parent[3], g.slot, taken, free);
                            if target.is_none() {
                                target = free.map(|s| (g.guid, s));
                            }
                        }
                        let donor = std::env::var("LARP_SHOP_DATA").ok().as_deref().and_then(|v| v.split_once(':')).and_then(|(h, l)| Some((u32::from_str_radix(h, 16).ok()?, u32::from_str_radix(l, 16).ok()?)));
                        if let (Some((garage, slot)), Some((hi, lo)), true) = (target, donor, std::env::var("LARP_SHOP_GARAGE").as_deref() == Ok("1")) {
                            // Into a garage as the title keeps a parked car: the
                            // attached data of an owned parked car, with the slot
                            // and the garage's property put in, then the move.
                            *BOUGHT.lock().unwrap() = bought;
                            *TARGET.lock().unwrap() = (garage, slot);
                            let mut property = 0u32;
                            if let Some(g) = get_item(image, id, garage) {
                                if let Some(holder) = get_item(image, id, g.parent) {
                                    if let Some(p) = get_item(image, id, holder.parent) {
                                        property = p.id;
                                    }
                                }
                            }
                            let guid = cells(8);
                            guid[0] = 0x8000_0000;
                            guid[1] = u64::from(hi) | u64::from(lo) << 32;
                            let from = call(image + FULL_DATA, &[u64::from(id), guid.as_ptr() as u64])[0];
                            tracing::info!("shop test: data of {hi:08x}:{lo:08x} at {from:#x} -> {}", peek(from as usize, 0x70));
                            if from > 0x1_0000 && property != 0 {
                                let data = cells(14);
                                data.copy_from_slice(std::slice::from_raw_parts(from as *const u64, 14));
                                data[1] = data[1] & 0xffff_ffff | u64::from(slot) << 32;
                                data[5] = data[5] & !0xffff_ffff | u64::from(property);
                                // LARP_SHOP_UID=<cells>: those 32-bit fields of the data
                                // (byte offsets, hex, comma separated) get values of the
                                // bought item's own, so it is not taken for the donor.
                                if let Ok(list) = std::env::var("LARP_SHOP_UID") {
                                    let bytes = std::slice::from_raw_parts_mut(data.as_mut_ptr().cast::<u8>(), 0x70);
                                    for (n, at) in list.split(',').filter_map(|t| usize::from_str_radix(t.trim().trim_start_matches("0x"), 16).ok()).enumerate() {
                                        if at + 4 <= 0x70 {
                                            let v = bought[3].rotate_left(n as u32 * 7) ^ 0x5bd1_e995u32.wrapping_mul(n as u32 + 1);
                                            bytes[at..at + 4].copy_from_slice(&v.to_le_bytes());
                                        }
                                    }
                                }
                                let request = equip_struct(bought, false, data.as_ptr() as u64);
                                let result = call(image + EQUIP_REQUEST, &[u64::from(id), request as u64]);
                                tracing::info!("shop test: data request sent for item {:08x}:{:08x}, slot {slot:#x}, property {property:#x}: returned {:x?}", bought[2], bought[3], result);
                                if result[0] & 0xffff_ffff != 0 {
                                    REQUEST.store(result[0] & 0xffff_ffff, Ordering::Relaxed);
                                    STATE.store(-1, Ordering::Relaxed);
                                    MOVED.store(10, Ordering::Relaxed);
                                }
                            }
                        } else if std::env::var("LARP_SHOP_EQUIP").as_deref() == Ok("1") {
                            *BOUGHT.lock().unwrap() = bought;
                            // LARP_SHOP_DATA=<hi>:<lo>: the attached data of that owned
                            // item is sent as the bought item's.
                            let mut data = 0u64;
                            if let Some((hi, lo)) = std::env::var("LARP_SHOP_DATA").ok().as_deref().and_then(|v| v.split_once(':')).and_then(|(h, l)| Some((u32::from_str_radix(h, 16).ok()?, u32::from_str_radix(l, 16).ok()?))) {
                                let guid = cells(8);
                                guid[0] = 0x8000_0000;
                                guid[1] = u64::from(hi) | u64::from(lo) << 32;
                                data = call(image + FULL_DATA, &[u64::from(id), guid.as_ptr() as u64])[0];
                                tracing::info!("shop test: data of {hi:08x}:{lo:08x} at {data:#x} -> {}", peek(data as usize, 0x70));
                                let own = cells(8);
                                own[0] = u64::from(bought[0]) | u64::from(bought[1]) << 32;
                                own[1] = u64::from(bought[2]) | u64::from(bought[3]) << 32;
                                let before = call(image + FULL_DATA, &[u64::from(id), own.as_ptr() as u64])[0];
                                tracing::info!("shop test: data of the bought item before at {before:#x} -> {}", peek(before as usize, 0x70));
                            }
                            let request = equip_struct(bought, true, data);
                            let result = call(image + EQUIP_REQUEST, &[u64::from(id), request as u64]);
                            tracing::info!("shop test: equip request sent for item {:08x}:{:08x}: returned {:x?}", bought[2], bought[3], result);
                            if result[0] & 0xffff_ffff != 0 {
                                REQUEST.store(result[0] & 0xffff_ffff, Ordering::Relaxed);
                                STATE.store(-1, Ordering::Relaxed);
                                MOVED.store(1, Ordering::Relaxed);
                            }
                        } else if let (Some((garage, slot)), true) = (target, std::env::var("LARP_SHOP_MOVE").as_deref() == Ok("1")) {
                            *BOUGHT.lock().unwrap() = bought;
                            let request = move_struct(bought, garage, slot);
                            let result = call(image + MOVE_REQUEST, &[u64::from(id), request as u64]);
                            tracing::info!("shop test: move request sent, item {:08x}:{:08x} into garage {:08x}:{:08x} slot {slot:#x}: returned {:x?}", bought[2], bought[3], garage[2], garage[3], result);
                            if result[0] & 0xffff_ffff != 0 {
                                REQUEST.store(result[0] & 0xffff_ffff, Ordering::Relaxed);
                                STATE.store(-1, Ordering::Relaxed);
                                MOVED.store(1, Ordering::Relaxed);
                            }
                        }
                    }
                } else if MOVED.load(Ordering::Relaxed) == 10 && STATE.load(Ordering::Relaxed) == -2 {
                    let bought = *BOUGHT.lock().unwrap();
                    let (garage, slot) = *TARGET.lock().unwrap();
                    let request = move_struct(bought, garage, slot);
                    let result = call(image + MOVE_REQUEST, &[u64::from(id), request as u64]);
                    tracing::info!("shop test: move request sent, item {:08x}:{:08x} into garage {:08x}:{:08x} slot {slot:#x}: returned {:x?}", bought[2], bought[3], garage[2], garage[3], result);
                    MOVED.store(11, Ordering::Relaxed);
                    if result[0] & 0xffff_ffff != 0 {
                        REQUEST.store(result[0] & 0xffff_ffff, Ordering::Relaxed);
                        STATE.store(-1, Ordering::Relaxed);
                        MOVED.store(1, Ordering::Relaxed);
                    }
                } else if MOVED.load(Ordering::Relaxed) == 1 && STATE.load(Ordering::Relaxed) == -2 {
                    MOVED.store(2, Ordering::Relaxed);
                    let bought = *BOUGHT.lock().unwrap();
                    log_tree(image, id, "moved", bought, 1, 0);
                    let own = cells(8);
                    own[0] = u64::from(bought[0]) | u64::from(bought[1]) << 32;
                    own[1] = u64::from(bought[2]) | u64::from(bought[3]) << 32;
                    let after = call(image + FULL_DATA, &[u64::from(id), own.as_ptr() as u64])[0];
                    tracing::info!("shop test: data of the bought item after at {after:#x} -> {}", peek(after as usize, 0x70));
                    log_state(image, id, "after move");
                }
                if steady == 8 && !SENT.swap(true, Ordering::Relaxed) {
                    let request = add_struct(key, payer());
                    let result = call(image + ADD_REQUEST, &[u64::from(id), request as u64]);
                    REQUEST_INVENTORY.store(u64::from(id), Ordering::Relaxed);
                    REQUEST.store(result[0] & 0xffff_ffff, Ordering::Relaxed);
                    tracing::info!("shop test: add request sent for item {key:#x} into personal storage: returned {:x?}", result);
                }
            }
            tracing::info!(
                "shop probe: player {:#x}:{:#x} at ({:.1} {:.1} {:.1}) raw {:x?}, money {}, inventory {:#x}",
                me[0],
                me[1],
                f32::from_bits(at[0] as u32),
                f32::from_bits(at[1] as u32),
                f32::from_bits(at[2] as u32),
                at,
                money[0] as i64,
                inventory[0]
            );
        }
    }
    BUSY.store(false, Ordering::Release);
}

/// The state last seen of the request sent (-1 none yet, -2 gone), and the
/// inventory it went to.
static STATE: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(-1);
static REQUEST_INVENTORY: AtomicU64 = AtomicU64::new(0);

/// On every call of the hook once a request is out: logs its record each
/// time its state changes, and when it is gone.
fn watch_request() {
    let sent = REQUEST.load(Ordering::Relaxed);
    if sent == 0 || STATE.load(Ordering::Relaxed) == -2 || BUSY.load(Ordering::Relaxed) {
        return;
    }
    let image = IMAGE.load(Ordering::Relaxed);
    let id = REQUEST_INVENTORY.load(Ordering::Relaxed) as u32;
    // SAFETY: the title's two lookups (inventory by id, request by id), on
    // a script thread; both only read; the record is read while it is there.
    unsafe {
        let inventories = *((image + Addr(0xa92_2bd8)) as *const usize);
        let find_inventory: extern "win64" fn(usize, u32) -> usize = std::mem::transmute(image + Addr(0xb4_4d50));
        let find_request: extern "win64" fn(usize, u32) -> usize = std::mem::transmute(image + Addr(0xc3_8260));
        let inv = find_inventory(inventories, id);
        if inv == 0 {
            return;
        }
        let record = find_request(*((inv + 0x10) as *const usize), sent as u32);
        if record == 0 {
            STATE.store(-2, Ordering::Relaxed);
            tracing::info!("shop test: request {sent:#x} record gone");
            return;
        }
        let state = i64::from(*((record + 0xec) as *const i32));
        if STATE.swap(state, Ordering::Relaxed) != state {
            let bytes = std::slice::from_raw_parts(record as *const u8, 0x180);
            let hex: String = bytes.chunks(8).map(|c| c.iter().map(|b| format!("{b:02x}")).collect::<String>() + " ").collect();
            let mut out = [0u32; 8];
            let ended = call(image + REQUEST_OUTCOME, &[u64::from(id), sent, out.as_mut_ptr() as u64]);
            tracing::info!("shop test: request {sent:#x} state {state} ended {} outcome {:x?} record {hex}", ended[0] & 0xff, out);
        }
    }
}

/// Places the probe when `LARP_SHOP_PROBE=1`. Call before the title runs,
/// with the image at `image`. Returns whether the script tick was installed.
pub(crate) fn install(image: usize, host_player: Option<fn() -> [u64; 2]>) -> bool {
    let probe = std::env::var("LARP_SHOP_PROBE").as_deref() == Ok("1");
    let shop = larp_core::given::var("LARP_SHOP").as_deref() == Some("1");
    if !probe && !shop {
        return false;
    }
    if !crate::modaddr::in_dll() && std::env::var("LARP_SHOP_BUILTIN").as_deref() == Ok("0") {
        tracing::info!("shop: the built-in mod is off (LARP_SHOP_BUILTIN=0)");
        return false;
    }
    // Every address from the resolver (modaddr.rs) before anything uses one.
    let resolve = std::env::var("LARP_SHOP_RESOLVE").as_deref() == Ok("1");
    if let Err(e) = crate::modaddr::init(image, larp_hle::runtime::image_path(image).as_deref(), resolve) {
        tracing::warn!("shop: off: {e}");
        return false;
    }
    PROBE.store(probe, Ordering::Relaxed);
    if shop {
        // The game's exercise prompts are live as soon as their props appear.
        crate::shoprooms::install_gym(image);
        // PandaMart's numbers (pandamart.ini) before any row names a price.
        crate::shopconfig::init();
        let mut list: Vec<Entry> = include_str!("vehicles.tsv")
            .lines()
            .filter_map(|l| {
                let (key, model) = l.split_once('\t')?;
                Some(Entry { key: u32::from_str_radix(key.trim_start_matches("0x"), 16).ok()?, name: model.trim().to_owned() })
            })
            .collect();
        list.sort_by(|a, b| a.name.cmp(&b.name));
        // The cruise ship first, so first among the boats (shopcruise.rs).
        list.insert(0, crate::shoprooms::cruise::row());
        // The 30 property items: the garages first, then the ones the mod
        // makes into homes (shopentry.rs WAYS with a made room).
        let home = |key: u32| crate::shopentry::WAYS.iter().any(|w| w.key == key && crate::shopentry::is_home(w));
        let houses = HOUSES.iter().enumerate().map(|(n, key)| Entry { key: *key, name: format!("house_{:02}_{key:08x}", n + 1) });
        let (homes, garages): (Vec<Entry>, Vec<Entry>) = houses.partition(|e| home(e.key));
        list.extend(garages);
        list.push(Entry { key: hangar::AIRFIELD, name: "Northern Airfield & Hangar".into() });
        list.extend(homes);
        list.extend(crate::shopentry::WAYS.iter().filter(|w| crate::shopentry::is_deed(w.key))
            .map(|w| Entry { key: w.key, name: w.name.into() }));
        if crate::shopisland::listed() {
            list.push(Entry { key: crate::shopisland::KEY, name: crate::shopisland::NAME.into() });
            list.extend(crate::shopisland::UPGRADES.iter().map(|&(key, name, _)| Entry { key, name: name.into() }));
        }
        // The mod's businesses after the homes (business.rs), then the drug
        // empire's rows (shopempire.rs; listed once a business is owned).
        list.extend(crate::business::BUSINESSES.iter().map(|b| Entry { key: b.key, name: crate::business::row_name(b) }));
        list.push(Entry { key: menu::PANDAMART, name: "PandaMart".into() });
        list.extend(crate::shopempire::rows());
        // The main home's rows (shopstash.rs).
        list.extend(crate::shopstash::rows());
        // The homes' packs: fixtures bought for an owned home (shoppacks.rs).
        list.extend(crate::shoppacks::rows());
        list.extend(crate::shoppets::rows());
        // The businesses' privacy switches (business.rs).
        list.extend(crate::business::privacy_rows());
        // The yachts' crew rows (shopyacht.rs).
        list.extend(crate::shoprooms::yacht::rows());
        // The cruise ship's packs (shopcruise.rs).
        list.extend(crate::shoprooms::cruise::rows());
        list.extend(crate::shoprooms::cruise::dest_rows());
        // Bodyguards (shopguards.rs).
        if crate::shoprooms::guards::enabled() {
            list.extend(crate::shoprooms::guards::rows());
        }
        list.push(Entry { key: med::KEY, name: med::NAME.into() });
        list.extend(crate::shoprooms::bribes::rows());
        // The parking lot (shoplot.rs).
        list.extend(crate::shoprooms::lot::rows());
        list.extend(crate::shoprooms::rides::rows());
        list.push(Entry { key: crate::shoprooms::dealer::KEY, name: crate::shoprooms::dealer::NAME.into() });
        let valet: Vec<_> = list.iter().filter_map(|e| crate::shopvalet::action_key(e.key)
            .map(|key| Entry { key, name: format!("Call valet: {}", e.name) })).collect();
        list.extend(valet);
        list.extend(garage_ui::rows());
        // Business and operation upgrades (shopupgrades.rs).
        list.extend(crate::business::upgrades::rows());
        tracing::info!("shop: on (LARP_SHOP), {} rows on the menu's Vehicles page: vehicles, garages, homes, businesses, the empire", list.len());
        larp_hle::settings::shop::offer(list);
        crate::modsave::install();
        crate::business::install();
        crate::shopempire::install();
        // The properties the mod makes into homes (shopentry.rs WAYS) show
        // the home's name; the game gives them none (run 89).
        let homes: Vec<(u32, String)> = crate::shopentry::WAYS.iter().filter(|w| crate::shopentry::is_home(w)).map(|w| (w.key, w.name.to_owned())).collect();
        tracing::info!("shop: {} rows named as the mod's homes", homes.len());
        larp_hle::settings::shop::rename(homes);
        // The yachts' rows say what they are (the game names them by model).
        larp_hle::settings::shop::rename(crate::shoprooms::yacht::names());
        larp_hle::settings::shop::status("Nothing bought yet.");
        // Groups, lines and pictures for the phone app (shopphone.rs).
        crate::shopphone::install();
    }
    IMAGE.store(image, Ordering::Relaxed);
    if let Some(player) = host_player {
        // The standalone host supplies the update and the current player.
        // Never install a second update source on the same native.
        if HOST_PLAYER.set(player).is_err() {
            tracing::warn!("shop: duplicate script host");
            return false;
        }
        ORIGINAL.store(host_player_adapter as *const () as usize, Ordering::Release);
    } else {
        let at = image + PLAYER_PED_ID;
        // SAFETY: a native handler of this exact image; the displaced bytes are
        // found by decoding and refused if they hold or are the target of a
        // branch; the hook has the handler's signature; no title code runs yet.
        match unsafe { larp_loader::detour_found(at, at + 0x30, player_ped_id as *const () as usize, &ORIGINAL) } {
            Ok(()) => tracing::info!("shop probe: on (LARP_SHOP_PROBE), natives are called inside PLAYER_PED_ID, read only"),
            Err(e) => {
                tracing::warn!("shop probe: PLAYER_PED_ID at title+{PLAYER_PED_ID:#x} not detoured: {e}");
                return false;
            }
        }
    }
    if shop {
        let at = image + PHONE_LIST;
        // SAFETY: as above, for the native the phone's vehicle app calls
        // once for each row it builds. On Linux prefer PengVIn's chainable
        // stage_entry so other mods (e.g. Garage Lens) can also observe it.
        #[cfg(target_os = "linux")]
        let phone_list_res = {
            const PHONE_LIST_PROLOGUE: [u8; 6] = [0x56, 0x57, 0x48, 0x83, 0xEC, 0x28];
            unsafe {
                larp_loader::stage_entry(
                    at,
                    &PHONE_LIST_PROLOGUE,
                    Some(phone_list_stage_before),
                    Some(phone_list_stage_after),
                )
            }
            .or_else(|_| unsafe {
                larp_loader::detour_found(at, at + 0x30, phone_list as *const () as usize, &PHONE_LIST_ORIGINAL)
            })
        };
        #[cfg(not(target_os = "linux"))]
        let phone_list_res = unsafe {
            larp_loader::detour_found(at, at + 0x30, phone_list as *const () as usize, &PHONE_LIST_ORIGINAL)
        };
        match phone_list_res {
            Ok(()) => tracing::info!("shop: the phone's vehicle app is watched (Y opens the shop while it shows)"),
            Err(e) => tracing::warn!("shop: the phone's list native at title+{PHONE_LIST:#x} not detoured: {e}"),
        }
        // The vehicle app leaves boats, helicopters and planes out of its
        // list (run 65): while the phone is out they are none of those.
        for (n, rva) in KIND_QUESTIONS.into_iter().enumerate() {
            let at = image + rva;
            // SAFETY: as above; three natives of one shape.
            if let Err(e) = unsafe { larp_loader::detour_found(at, at + 0x30, KIND_HOOKS[n] as usize, &KIND_ORIGINALS[n]) } {
                tracing::warn!("shop: the model question at title+{rva:#x} not detoured: {e}");
            }
        }
        // The title's "is this item unlocked for this" question, asked
        // when it processes an add (FUN_142ec3ca0).
        let gate = image + UNLOCK_GATE;
        // SAFETY: a whole function of the loaded title; the hook has its shape.
        if let Err(e) = unsafe { larp_loader::detour_found(gate, gate + 0x60, unlock_gate as *const () as usize, &UNLOCK_GATE_ORIGINAL) } {
            tracing::warn!("shop: the unlock question at title+{UNLOCK_GATE:#x} not detoured: {e}");
        }
        let room = image + ROOM_CHECK;
        // SAFETY: a whole function of the loaded title; the hook has its shape.
        if let Err(e) = unsafe { larp_loader::detour_found(room, room + 0x60, room_check as *const () as usize, &ROOM_CHECK_ORIGINAL) } {
            tracing::warn!("shop: the room check at title+{ROOM_CHECK:#x} not detoured: {e}");
        }
        // Which phone page shows (shopphonepage.rs).
        if crate::shopphonepage::share_with_vise() {
            crate::shopphonepage::install_shared(image);
        } else {
            crate::shopphonepage::install(image);
            crate::shoprooms::observe_voyages(image);
            let at = image + PHONE_PEEK_AT;
            // SAFETY: as above, for the UI event read.
            if let Err(e) = unsafe { larp_loader::detour_found(at, at + 0x30, phone_peek as *const () as usize, &PHONE_PEEK_ORIGINAL) } {
                tracing::warn!("shop: the UI event read at title+{PHONE_PEEK_AT:#x} not detoured: {e}");
            }
        }
    }
    if std::env::var_os("LARP_SHOP_SPAWN").is_none() {
        return true;
    }
    let at = image + CREATE_VEHICLE;
    // SAFETY: as above, for the spawn native's handler.
    match unsafe { larp_loader::detour_found(at, at + 0x30, create_vehicle as *const () as usize, &CREATE_ORIGINAL) } {
        Ok(()) => tracing::info!("shop spawn: the title's spawn calls are watched"),
        Err(e) => tracing::warn!("shop spawn: the spawn native at title+{CREATE_VEHICLE:#x} not detoured: {e}"),
    }
    true
}

use larp_hle::settings::shop::{self as menu, Entry};

/// Whether the five-second probe's reads and logs are on.
static PROBE: AtomicBool = AtomicBool::new(false);

/// A purchase under way: what is waited for.
enum Step {
    /// The add request; the vehicle items personal storage had before it.
    Add { had: Vec<[u32; 4]> },
    /// The request that gives the bought item its parked-vehicle data.
    Data,
    /// The move into the garage.
    Move,
    /// With the free price: the cash paid, added back.
    Refund { paid: i64 },
}

struct Buy {
    step: Step,
    inventory: u32,
    key: u32,
    request: u64,
    since: Instant,
    bought: [u32; 4],
    garage: [u32; 4],
    slot: u32,
    property: u32,
    /// Only the type descriptor is shared between garage records.
    vehicle_type: u64,
    paid_from: [u32; 4],
    cash_before: i64,
    /// Where the paying cash sits, and whether the price is given back.
    cash_at: ([u32; 4], u32),
    free: bool,
    /// Cash stacks not tried yet, best last.
    payers: Vec<Item>,
}

static BUY: std::sync::Mutex<Option<Buy>> = std::sync::Mutex::new(None);
static BUY_NEXT_MS: AtomicU64 = AtomicU64::new(0);

/// The state of request `sent` of `inventory`: None when its record is gone.
///
/// # Safety
/// As `call`.
unsafe fn request_state(image: usize, inventory: u32, sent: u64) -> Option<i32> {
    // SAFETY: the title's two lookups, which only read; on a script thread.
    unsafe {
        let inventories = *((image + Addr(0xa92_2bd8)) as *const usize);
        let find_inventory: extern "win64" fn(usize, u32) -> usize = std::mem::transmute(image + Addr(0xb4_4d50));
        let find_request: extern "win64" fn(usize, u32) -> usize = std::mem::transmute(image + Addr(0xc3_8260));
        let inv = find_inventory(inventories, inventory);
        if inv == 0 {
            return None;
        }
        let record = find_request(*((inv + 0x10) as *const usize), sent as u32);
        if record != 0 && matches!(*((record + 0xec) as *const i32), 5 | 6) {
            let key = (record, *((record + 0xec) as *const i32));
            let mut seen = RECORDS_SEEN.lock().unwrap();
            if !seen.contains(&key) {
                seen.push(key);
                tracing::info!("shop record: request {sent:#x} state {}: {}", key.1, peek(record, 0x180));
            }
        }
        (record != 0).then(|| *((record + 0xec) as *const i32))
    }
}

static RECORDS_SEEN: std::sync::Mutex<Vec<(usize, i32)>> = std::sync::Mutex::new(Vec::new());

/// Every cash item at or below `guid`, `depth` levels down.
///
/// # Safety
/// As `call`.
/// Whether `id` is one of the garage items (their contents are not walked).
pub(crate) fn is_garage_item(id: u32) -> bool {
    GARAGES.iter().any(|g| g.0 == id)
}

pub(crate) unsafe fn cash_items(image: usize, inventory: u32, guid: [u32; 4], depth: usize, found: &mut Vec<Item>) {
    // SAFETY: by contract.
    for c in unsafe { children(image, inventory, guid) } {
        if c.id == 0x7c40_7083 {
            found.push(c);
        } else if depth > 0 && !GARAGES.iter().any(|g| g.0 == c.id) {
            // SAFETY: by contract.
            unsafe { cash_items(image, inventory, c.guid, depth - 1, found) };
        }
    }
}

/// Vehicle inventory data, including personal cars whose property is zero.
///
/// # Safety
/// As `call`.
unsafe fn vehicle_data(image: usize, inventory: u32, guid: [u32; 4]) -> Option<[u64; 14]> {
    let mut key = [0u64; 8];
    key[0] = u64::from(guid[0]) | u64::from(guid[1]) << 32;
    key[1] = u64::from(guid[2]) | u64::from(guid[3]) << 32;
    // SAFETY: by contract; the result is the title's block of 0x70 bytes.
    unsafe {
        let at = call(image + FULL_DATA, &[u64::from(inventory), key.as_ptr() as u64])[0] as usize;
        if at < 0x1_0000 || at >> 47 != 0 {
            return None;
        }
        let mut data = [0u64; 14];
        data.copy_from_slice(std::slice::from_raw_parts(at as *const u64, 14));
        (data[0] != 0).then_some(data)
    }
}

/// Only parked records can be donors for garage operations.
///
/// # Safety
/// As `call`.
pub(crate) unsafe fn data_of(image: usize, inventory: u32, guid: [u32; 4]) -> Option<[u64; 14]> {
    // SAFETY: by contract.
    unsafe { vehicle_data(image, inventory, guid) }.filter(|d| d[5] as u32 != 0)
}

#[path = "shopregistration.rs"]
pub(crate) mod registration;
#[path = "shopremoval.rs"]
mod removal;
#[path = "shopgarageui.rs"]
pub(crate) mod garage_ui;
#[path = "shopwaypoint.rs"]
pub(crate) mod waypoint;
#[path = "shopmed.rs"]
pub(crate) mod med;

use crate::shoprooms::hangar;

fn uses_hangar(key: u32) -> bool {
    key == hangar::AIRFIELD || crate::shopphone::aircraft_spec(key)
}

fn garage_eligible(key: u32) -> Result<(), String> {
    if uses_hangar(key) {
        tracing::info!("shop buy: aircraft {key:#010x} refused before payment");
        return Err(crate::shopphone::AIRCRAFT_UNAVAILABLE.into());
    }
    Ok(())
}

/// The start of a purchase of item `key`: where it will go, what pays, and
/// the add request sent. The reason when it cannot start.
///
/// # Safety
/// As `call`.
unsafe fn buy_start(image: usize, key: u32) -> Result<Buy, String> {
    garage_eligible(key)?;
    // SAFETY: by contract; all reads but the add request at the end.
    unsafe {
        let me = call(ORIGINAL.load(Ordering::Acquire), &[]);
        if me[0] == 0 && me[1] == 0 {
            return Err("Wait until you are in the game world.".into());
        }
        let inventory = call(image + INVENTORY_ID_FROM_PED, &[me[0], me[1]])[0] as u32;
        if get_item(image, inventory, personal_storage()).is_none() {
            return Err("This save has no garage the shop can use. Nothing was taken.".into());
        }
        let mut top = personal_storage();
        while let Some(i) = get_item(image, inventory, top) {
            if i.parent[2] == 0 && i.parent[3] == 0 || get_item(image, inventory, i.parent).is_none() {
                break;
            }
            top = i.parent;
        }
        let all = garages(image, inventory, top);
        let target = all.iter().find_map(GarageOccupancy::available);
        let donor = all.iter().find_map(|g| children(image, inventory, g.garage.guid).into_iter().find_map(|v| data_of(image, inventory, v.guid)));
        let Some((garage, slot, property)) = target else {
            return Err(no_parking());
        };
        if let Some(d) = donor {
            static SAID: AtomicBool = AtomicBool::new(false);
            if !SAID.swap(true, Ordering::Relaxed) {
                tracing::info!("shop buy: a parked vehicle's data type is at {:#x} (title at {image:#x}): {}", d[0], peek(d[0] as usize, 0x20));
            }
        }
        // With no parked vehicle to take the data type from, our own copy
        // of the descriptor a parked one's block pointed at in run 75
        // (the native checks the hash at +0x10). The rest of the block is
        // written by the data step.
        let vehicle_type = donor.map(|d| d[0]).unwrap_or_else(|| {
            static OURS: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
            let at = *OURS.get_or_init(|| Box::leak(Box::new([0u64, 0x1a1, 0x97d4_e296_cbed_e33a, 0x0972_8d11_0abc, 0, 0, 0, 0])).as_ptr() as usize);
            tracing::info!("shop buy: no parked vehicle here: the data type is our own copy");
            at as u64
        });
        let mut cash = Vec::new();
        cash_items(image, inventory, top, 3, &mut cash);
        // The save's own stacks before any other (a stack with another
        // kind of GUID did not pay in run 30), the fullest first.
        cash.sort_by_key(|c| (c.guid[0] == 0x8000_0000 && c.guid[2] == personal_storage()[2], c.count));
        tracing::info!("shop buy: {} cash stacks; the best: {:x?}", cash.len(), cash.iter().rev().take(4).map(|c| (c.guid, c.count)).collect::<Vec<_>>());
        let Some(payer) = cash.pop() else {
            return Err("No bank account found. Nothing was taken.".into());
        };
        cash.drain(..cash.len().saturating_sub(3));
        let had = children(image, inventory, personal_storage()).into_iter().map(|c| c.guid).collect();
        // The ways the database lets this item be had: the cash one the
        // shop uses, and one that takes nothing (run 51).
        let n = (call(image + COSTS_COUNT, &[u64::from(key), 0])[0] as u32).min(8);
        let mut keys = Vec::new();
        for i in 0..n {
            let mut out = [0u64; 64];
            if call(image + COST, &[u64::from(key), u64::from(i), out.as_mut_ptr() as u64, 0, 0])[0] & 0xff != 0 {
                keys.push(out[0] as u32);
            }
        }
        if keys.is_empty() && lend_costs(image) {
            let n = (call(image + COSTS_COUNT, &[u64::from(key), 0])[0] as u32).min(8);
            for i in 0..n {
                let mut out = [0u64; 64];
                if call(image + COST, &[u64::from(key), u64::from(i), out.as_mut_ptr() as u64, 0, 0])[0] & 0xff != 0 {
                    keys.push(out[0] as u32);
                }
            }
        }
        tracing::info!("shop buy: item {key:#x}: cost keys {keys:x?}");
        if keys.is_empty() {
            // Runs 52 and 53: asked for with any cost or none, it is refused.
            return Err("This vehicle is not for sale. Nothing was taken.".into());
        }
        let paid = PAID.lock().unwrap_or_else(|e| e.into_inner()).is_some_and(|p| p.0 == key);
        if paid && !keys.contains(&FREE_KEY) {
            return Err("This vehicle cannot be delivered. Nothing was taken.".into());
        }
        let free_key = (menu::free() || paid) && keys.contains(&FREE_KEY);
        {
            let mut v = VARIANTS.lock().unwrap_or_else(|e| e.into_inner());
            // Not a test's own choices: this purchase decides anew.
            if !std::env::var("LARP_SHOP_BUY").is_ok_and(|b| b.contains('@')) {
                v.retain(|x| x.0 != key);
            }
            if !v.iter().any(|x| x.0 == key) {
                if free_key {
                    v.push((key, FREE_KEY, true));
                } else if keys.is_empty() {
                    // The game never sells it: asked for with no cost at all.
                    v.push((key, NO_KEY, true));
                } else if !keys.contains(&COST_KEY) {
                    v.push((key, keys[0], false));
                }
            }
        }
        let request = call(image + ADD_REQUEST, &[u64::from(inventory), add_struct(key, Some(payer.guid)) as u64])[0] & 0xffff_ffff;
        tracing::info!("shop buy: item {key:#x}: add request {request:#x}, paying from {:08x}:{:08x} ({}), garage {:08x}:{:08x} slot {slot:#x} property {property:#x}", payer.guid[2], payer.guid[3], payer.count, garage[2], garage[3]);
        if request == 0 {
            return Err("The game refused the purchase.".into());
        }
        Ok(Buy { step: Step::Add { had }, inventory, key, request, since: Instant::now(), bought: [0; 4], garage, slot, property, vehicle_type, paid_from: payer.guid, cash_before: payer.count, cash_at: (payer.parent, payer.slot), free: menu::free() && !free_key, payers: cash })
    }
}

/// A parked vehicle's block for the parking lot's registration test.
///
/// # Safety
/// As `call`.
pub(crate) unsafe fn garage_data_donor(image: usize, inventory: u32) -> Option<[u64; 14]> {
    // SAFETY: by contract; reads only.
    unsafe {
        let mut top = personal_storage();
        while let Some(i) = get_item(image, inventory, top) {
            if i.parent[2] == 0 && i.parent[3] == 0 || get_item(image, inventory, i.parent).is_none() {
                break;
            }
            top = i.parent;
        }
        garages(image, inventory, top).iter().find_map(|g| children(image, inventory, g.garage.guid).into_iter().find_map(|v| data_of(image, inventory, v.guid)))
    }
}

/// The spec item of a catalogue model name (vehicles.tsv), if listed.
pub(crate) fn spec_item_of(model: &str) -> Option<u32> {
    include_str!("vehicles.tsv").lines().filter_map(|l| l.split_once('\t')).find(|(_, m)| m.trim().eq_ignore_ascii_case(model)).and_then(|(k, _)| u32::from_str_radix(k.trim_start_matches("0x"), 16).ok())
}

/// The first free vehicle spot in the player's garages, as a purchase picks
/// it: (garage item, slot, the property item's id). For the parking lot.
///
/// # Safety
/// As `call`.
pub(crate) unsafe fn free_garage_spot(image: usize, inventory: u32) -> Option<([u32; 4], u32, u32)> {
    // SAFETY: by contract; reads only.
    unsafe {
        let mut top = personal_storage();
        while let Some(i) = get_item(image, inventory, top) {
            if i.parent[2] == 0 && i.parent[3] == 0 || get_item(image, inventory, i.parent).is_none() {
                break;
            }
            top = i.parent;
        }
        garages(image, inventory, top).iter().find_map(GarageOccupancy::available)
    }
}

/// The add request again, paid from the next cash stack.
///
/// # Safety
/// As `call`.
unsafe fn buy_again(image: usize, b: &mut Buy) -> Result<bool, String> {
    let Some(payer) = b.payers.pop() else {
        return Err("The game refused the purchase. Nothing was taken.".into());
    };
    // SAFETY: by contract.
    b.request = unsafe { call(image + ADD_REQUEST, &[u64::from(b.inventory), add_struct(b.key, Some(payer.guid)) as u64])[0] } & 0xffff_ffff;
    tracing::info!("shop buy: item {:#x}: add request {:#x} again, paying from {:x?} ({})", b.key, b.request, payer.guid, payer.count);
    b.paid_from = payer.guid;
    b.cash_before = payer.count;
    b.cash_at = (payer.parent, payer.slot);
    b.since = Instant::now();
    if b.request == 0 { Err("The game refused the purchase.".into()) } else { Ok(false) }
}

/// Fresh garage data for a purchase. A parked car may have an owner,
/// repair bill, saved parts key and preset of its own. Only its type
/// descriptor belongs in a different car's record (runs 34 and 35).
fn purchase_data(vehicle_type: u64, slot: u32, serial: u32, property: u32) -> [u64; 14] {
    let mut data = [0; 14];
    data[0] = vehicle_type;
    data[1] = u64::from(slot) << 32;
    data[2] = u64::from(registration::serial(serial)) << 32;
    data[4] = u64::from(registration::PARKED) << 32;
    data[5] = u64::from(property);
    data[6] = 1 << 32;
    data
}

/// The purchase's next step once its request has ended well; Ok(true) when
/// the purchase is complete.
///
/// # Safety
/// As `call`.
unsafe fn buy_next(image: usize, b: &mut Buy) -> Result<bool, String> {
    // SAFETY: by contract.
    unsafe {
        let sent = match &b.step {
            Step::Add { had } => {
                let new = children(image, b.inventory, personal_storage()).into_iter().find(|c| c.id == b.key && !had.contains(&c.guid));
                let Some(new) = new else {
                    return buy_again(image, b);
                };
                // The temporary personal slot may be full. Never extend
                // its exception into the garage move or a later delivery.
                OVERFILL.store(0, Ordering::Relaxed);
                b.bought = new.guid;
                let data = Box::leak(Box::new(purchase_data(b.vehicle_type, b.slot, new.guid[3], b.property)));
                b.step = Step::Data;
                call(image + EQUIP_REQUEST, &[u64::from(b.inventory), equip_struct(new.guid, false, data.as_ptr() as u64) as u64])
            }
            Step::Data => {
                b.step = Step::Move;
                call(image + MOVE_REQUEST, &[u64::from(b.inventory), move_struct(b.bought, b.garage, b.slot) as u64])
            }
            Step::Move => {
                // A vanished request is not proof of parking. Allow the
                // replicated inventory to catch up before reporting failure.
                let parked = get_item(image, b.inventory, b.bought)
                    .is_some_and(|v| v.id == b.key && v.parent == b.garage && v.slot == b.slot);
                if !parked {
                    if b.since.elapsed().as_secs() < 3 {
                        return Ok(false);
                    }
                    return Err("The game did not confirm the garage spot. Check My Vehicles before trying again.".into());
                }
                tracing::info!("shop buy: garage confirmed for {:08x}:{:08x} slot {:08x}", b.bought[2], b.bought[3], b.slot);
                registration::parked(image, b.inventory, b.bought, b.key);
                garage_ui::test_purchase(b.key, b.bought);
                let paid = get_item(image, b.inventory, b.paid_from).map_or(b.cash_before, |c| b.cash_before - c.count);
                if !b.free || paid <= 0 || paid > i64::from(u32::MAX) {
                    return Ok(true);
                }
                b.step = Step::Refund { paid };
                call(image + ADD_REQUEST, &[u64::from(b.inventory), add_struct_to(0x7c40_7083, paid as u32, b.cash_at.0, b.cash_at.1, None) as u64])
            }
            Step::Refund { .. } => return Ok(true),
        };
        b.request = sent[0] & 0xffff_ffff;
        b.since = Instant::now();
        tracing::info!("shop buy: item {:08x}:{:08x}: next request {:#x}", b.bought[2], b.bought[3], b.request);
        if b.request == 0 { Err("The game refused the purchase. Look for the vehicle in My Vehicles.".into()) } else { Ok(false) }
    }
}

/// On the script thread, ten times a second: starts the purchase the menu
/// asked for and takes the one under way a step on.
fn buy_tick() {
    let now = STARTED.get_or_init(Instant::now).elapsed().as_millis() as u64;
    if now < BUY_NEXT_MS.load(Ordering::Relaxed) {
        return;
    }
    phone_watch(now);
    property_probe(now);
    house_tick();
    kinds_probe(now);
    cats_probe(now);
    root_probe(now);
    unlock_probe(now);
    let image = IMAGE.load(Ordering::Relaxed);
    // A price being taken first (shopmoney): its end. Before BUY is locked
    // here: it may start the vehicle's purchase, which stores into BUY
    // (run 115: called with BUY held, the hook's thread locked BUY twice and
    // the title's watchdog ended the game 20 s later).
    // SAFETY: inside a script's call of a native, on its thread.
    if unsafe { prepay_tick(image) } {
        BUY_NEXT_MS.store(now + 5, Ordering::Relaxed);
        return;
    }
    // A pending removal exclusively owns this dispatch slot. Poll without
    // holding BUY, HOUSE or PREPAY, as for the payment request above.
    if unsafe { garage_ui::tick(image, ORIGINAL.load(Ordering::Acquire), now) } {
        BUY_NEXT_MS.store(now + 50, Ordering::Relaxed);
        return;
    }
    let Ok(mut guard) = BUY.try_lock() else { return };
    BUY_NEXT_MS.store(now + if guard.is_some() { 5 } else { 100 }, Ordering::Relaxed);
    let name = |key: u32| menu::catalog().iter().find(|e| e.key == key).map_or_else(|| format!("{key:#x}"), menu::shown);
    // SAFETY: inside a script's call of a native, on its thread; the
    // handlers are this image's and take these arguments.
    unsafe {
        let Some(b) = guard.as_mut() else {
            let wanted = menu::wanted().or_else(|| {
                // Nothing asked and nothing under way: the next of a test's list.
                let idle = HOUSE.try_lock().is_ok_and(|h| h.is_none());
                if idle { HOUSE_QUEUE.lock().unwrap_or_else(|e| e.into_inner()).pop() } else { None }
            });
            if let Some(key) = wanted {
                // Navigation never reaches the purchase or vehicle request paths.
                if waypoint::is_ours(key) {
                    drop(guard);
                    waypoint::mark(image, key);
                    return;
                }
                if garage_ui::is_ours(key) {
                    drop(guard);
                    garage_ui::act(image, ORIGINAL.load(Ordering::Acquire), key, now);
                    return;
                }
                // A policy uses the same serialized checkout as a deed.
                // Stale selections must never fall through to a vehicle add.
                if key == med::KEY {
                    if let Err(reason) = med::check() {
                        menu::status(reason);
                    } else if menu::free() || med::price() == 0 {
                        menu::status(med::grant(crate::modsave::generation(), 0));
                    } else if !prepay_start(image, key) {
                        menu::status("PandaMed payment unavailable. Nothing was charged.");
                    }
                    return;
                }
                // Never ask the native road inventory to store a plane or
                // its deed. A stale menu selection must recheck ownership
                // before a charge and cannot fall through to a free add.
                if uses_hangar(key) {
                    drop(guard);
                    if let Err(why) = hangar::check(key) {
                        tracing::info!("hangar: refused {key:08x} {why}");
                        menu::status(why);
                    } else if !hangar::available(image) {
                        menu::status("Aircraft delivery is unavailable. Nothing was charged.");
                    } else if menu::free() || price_of(image, key) == Some(0) {
                        finish_hangar(image, key, 0, crate::modsave::generation());
                    } else if !prepay_start(image, key) {
                        menu::status("The price is unavailable. Nothing was charged.");
                    }
                    return;
                }
                if crate::business::is_business(key) {
                    let text = crate::business::buy(image, ORIGINAL.load(Ordering::Acquire), key);
                    tracing::info!("shop business: {text}");
                    menu::status(text);
                    return;
                }
                if crate::shopempire::is_ours(key) {
                    crate::shopempire::ask(key);
                    return;
                }
                if crate::shopstash::is_ours(key) {
                    crate::shopstash::ask(key);
                    return;
                }
                if key == crate::shopisland::SELL {
                    crate::shopisland::sell();
                    return;
                }
                if key == crate::shopisland::MARK {
                    crate::shopisland::mark(image);
                    return;
                }
                if let Some(reason) = crate::shopisland::refusal(key) {
                    menu::status(reason);
                    return;
                }
                if crate::shoppets::is_ours(key) {
                    crate::shoppets::ask(key);
                    return;
                }
                if crate::shoppacks::is_ours(key) {
                    crate::shoppacks::ask(key);
                    return;
                }
                if crate::business::is_privacy(key) {
                    crate::business::privacy_ask(key);
                    return;
                }
                if crate::shoprooms::yacht::is_ours(key) {
                    crate::shoprooms::yacht::ask(key);
                    return;
                }
                if crate::shoprooms::cruise::is_ours(key) {
                    crate::shoprooms::cruise::ask(key);
                    return;
                }
                if crate::shoprooms::guards::is_ours(key) {
                    crate::shoprooms::guards::ask(key);
                    return;
                }
                if let Some(car) = crate::shopvalet::vehicle_key(key) {
                    crate::shopvalet::ask(car);
                    return;
                }
                if key == crate::shoprooms::dealer::KEY {
                    crate::shoprooms::dealer_truck::ask();
                    return;
                }
                if crate::shoprooms::rides::is_ours(key) {
                    crate::shoprooms::rides::ask(key);
                    return;
                }
                if crate::shoprooms::lot::is_ours(key) {
                    crate::shoprooms::lot::ask(key);
                    return;
                }
                if crate::shoprooms::bribes::is_ours(key) {
                    crate::shoprooms::bribes::ask(key);
                    return;
                }
                if crate::business::upgrades::is_ours(key) {
                    crate::business::upgrades::ask(key);
                    return;
                }
                // ONE payment rule: the game's price is taken first through
                // shopmoney (the player's money, any amount up to what his
                // money display shows), then the item is had by the game's
                // own free way; refused after the payment, the price is given
                // back. With the shop's price row on "free", no payment.
                if crate::shopentry::is_deed(key) {
                    // This home belongs to the save and has no native inventory
                    // token. Never pass the deed's key to the vehicle buyer.
                    if !crate::modsave::ready() {
                        menu::status("Wait for your save to load.");
                    } else if crate::shopentry::owned(key) {
                        menu::status_args("You already own {0}.", &[&name(key)]);
                    } else if menu::free() || home_price(key) == Some(0) {
                        crate::shopentry::buy_deed(key, 0);
                    } else if !prepay_start(image, key) {
                        menu::status("The house is unavailable. Try again in a moment.");
                    }
                    return;
                }
                if !menu::free() && prepay_start(image, key) {
                    return;
                }
                if HOUSES.contains(&key) || HOMES.contains(&key) {
                    match house_start(image, key) {
                        Ok(h) => {
                            *HOUSE.lock().unwrap_or_else(|e| e.into_inner()) = Some(h);
                            menu::status_args("Buying {0}.", &[&name(key)]);
                        }
                        Err(why) => {
                            tracing::warn!("shop house: {key:#x} not started: {why}");
                            menu::status_args("{0} not bought. {1}", &[&name(key), &why]);
                            if let Some(next) = HOUSE_QUEUE.lock().unwrap_or_else(|e| e.into_inner()).pop() {
                                menu::ask(next);
                            }
                        }
                    }
                    return;
                }
                match buy_start(image, key) {
                    Ok(b) => {
                        *guard = Some(b);
                        menu::status_args("Buying {0}.", &[&name(key)]);
                    }
                    Err(why) => {
                        tracing::warn!("shop buy: item {key:#x} not started: {why}");
                        menu::status_args("{0} not bought. {1}", &[&name(key), &why]);
                    }
                }
            }
            return;
        };
        let state = request_state(image, b.inventory, b.request);
        let refund = match b.step {
            Step::Refund { paid } => Some(paid),
            _ => None,
        };
        let result = match state {
            Some(6) if refund.is_some() => Ok(true),
            Some(6) if matches!(b.step, Step::Add { .. }) => {
                tracing::info!("shop buy: item {:#x}: the add request failed (state 6)", b.key);
                buy_again(image, b)
            }
            Some(6) => Err("The game refused the purchase.".to_owned()),
            Some(5) | None => buy_next(image, b),
            Some(_) if b.since.elapsed().as_secs() >= 30 => Err("The game did not answer. Try again.".to_owned()),
            Some(_) => return,
        };
        match result {
            Ok(false) => {}
            Ok(true) => {
                let paid = get_item(image, b.inventory, b.paid_from).map_or(b.cash_before, |c| b.cash_before - c.count);
                let parked = get_item(image, b.inventory, b.bought).is_some_and(|i| i.parent == b.garage);
                let prepaid = PAID.lock().unwrap_or_else(|e| e.into_inner()).take().filter(|x| x.0 == b.key);
                let price = match refund {
                    None if prepaid.is_some() => format!("for {}", crate::shopmoney::money(prepaid.map_or(0, |x| i64::from(x.1)))),
                    None => format!("for {}", crate::shopmoney::money(paid)),
                    Some(was) if state == Some(6) => format!("for {} (the game did not return the price)", crate::shopmoney::money(was)),
                    Some(_) => "for free".to_owned(),
                };
                // (A yacht is not parked in a garage: it comes when he asks for
                // it. The owner bought one in his first play, 2026-12-12, and
                // never had it delivered: the line sent him to the garages.)
                let text = if crate::shoprooms::yacht::yacht_of(b.key).is_some() {
                    format!("{} is now yours, {price}. To have it brought to you, open My Vehicles on the phone and choose Request.", name(b.key))
                } else if parked {
                    format!("{} is now yours, {price}. Find it in My Vehicles, under Garage.", name(b.key))
                } else {
                    format!("{} is now yours, {price}. It is not in your garage: look in My Vehicles.", name(b.key))
                };
                tracing::info!("shop buy: done: {text}");
                *guard = None;
                menu::status(text);
            }
            Err(why) => {
                tracing::warn!("shop buy: item {:#x} failed: {why}", b.key);
                let back = give_back(image, b.inventory, b.key);
                let text = format!("{} not bought. {why}{back}", name(b.key));
                *guard = None;
                menu::status(text);
            }
        }
    }
}

/// The homes PandaMart sells and their prices. The game has no price for
/// eight of them (they were had through the donor house's free cost, so they
/// read "No charge") and $1,000 for Watson Bay House; the lead's list
/// (2026-12-13: "homes that cost nothing are wrong for this mod"), by size
/// and place. Taken through shopmoney first, then the game's free way, as
/// the yachts. A normal save's bank holds at most about $505,000 (BuckMe
/// $400,000, the other account $85,000, the wallet $20,000): the beach house,
/// the condo and the penthouse are beyond it there.
/// The prices are shopconfig's (pandamart.ini).
pub(crate) const HOME_PRICES: [(u32, crate::shopconfig::K); 16] = [
    (0x3bbf_01dd, crate::shopconfig::K::HOME_LEONIDA_KEYS_TRAILER),
    (0x16aa_abe0, crate::shopconfig::K::HOME_PORT_GELLHORN_MOTEL_ROOM),
    (0x85e7_36e9, crate::shopconfig::K::HOME_PORT_GELLHORN_MOTEL_SUITE),
    (0x242f_09fb, crate::shopconfig::K::HOME_BAYSIDE_APARTMENT),
    (0x2bfc_1c7d, crate::shopconfig::K::HOME_KEY_LENTO_HOUSE),
    (0x398a_64a7, crate::shopconfig::K::HOME_WATSON_BAY_HOUSE), // (the game's own: $1,000)
    (crate::shopentry::BELVILLE, crate::shopconfig::K::HOME_BELVILLE_POOL_HOUSE),
    (crate::shopentry::EAST_GRACE, crate::shopconfig::K::HOME_EAST_GRACE),
    (crate::shopentry::MOTOR_LODGE, crate::shopconfig::K::HOME_MOTOR_LODGE),
    (crate::shopentry::SKY_LOFT, crate::shopconfig::K::HOME_SKY_LOFT),
    (crate::shopentry::STAR_POINT, crate::shopconfig::K::HOME_STAR_POINT),
    (crate::shopentry::CUBA_UPSTAIRS, crate::shopconfig::K::HOME_CUBA_UPSTAIRS),
    (crate::shopisland::KEY, crate::shopconfig::K::PRIVATE_ISLAND),
    (0xcb30_8c9e, crate::shopconfig::K::HOME_KEY_LENTO_BEACH_HOUSE),
    (0x5c9c_70e7, crate::shopconfig::K::HOME_VICE_SEVEN_CONDO),
    (0x01c6_75fb, crate::shopconfig::K::HOME_PEGASSI_PENTHOUSE),
];

/// All 21 garages and the airfield. Defaults preserve the native cash
/// cost when present and PandaMart's existing price otherwise.
pub(crate) const GARAGE_PRICES: [(u32, crate::shopconfig::K); 22] = [
    (hangar::AIRFIELD, crate::shopconfig::K::GARAGE_AIRFIELD),
    (0x03a8_c82a, crate::shopconfig::K::GARAGE_DEL_RIO_BOULEVARD),
    (0x3bb3_ec12, crate::shopconfig::K::GARAGE_11),
    (0x5f52_94a6, crate::shopconfig::K::GARAGE_SCUTTLEBUTT_DRIVE),
    (0x6a1e_2fa5, crate::shopconfig::K::GARAGE_SOUTHSIDE_STORAGE),
    (0x7225_4fb4, crate::shopconfig::K::GARAGE_THOMPSON_COURT),
    (0x8239_8b06, crate::shopconfig::K::GARAGE_SHORE_COURT),
    (0xa5e2_22d4, crate::shopconfig::K::GARAGE_CALEDONIA_BOULEVARD),
    (0xbb1c_2bf6, crate::shopconfig::K::GARAGE_NE_15TH_STREET),
    (0x1d28_5cdb, crate::shopconfig::K::GARAGE_04),
    (0x1d29_20c4, crate::shopconfig::K::GARAGE_BONITA_COURT),
    (0x2579_7657, crate::shopconfig::K::GARAGE_ATLANTIC_COURT),
    (0x3a65_e599, crate::shopconfig::K::GARAGE_PARADISE),
    (0x3ce7_6600, crate::shopconfig::K::GARAGE_MITCHEL_AUTO_CENTER),
    (0x4035_403b, crate::shopconfig::K::GARAGE_VELA_ROTA_DRIVE),
    (0x4b6d_c92f, crate::shopconfig::K::GARAGE_STORE_N_BOLT),
    (0x54b8_0379, crate::shopconfig::K::GARAGE_MCCLANE),
    (0x6b73_f22b, crate::shopconfig::K::GARAGE_PORT_GELLHORN_STATION),
    (0x7223_969a, crate::shopconfig::K::GARAGE_WYATT_MOTORS),
    (0x846a_e545, crate::shopconfig::K::GARAGE_24),
    (0xba1c_a319, crate::shopconfig::K::GARAGE_DOMESTIC_TIMBERS),
    (0xd113_02f8, crate::shopconfig::K::GARAGE_7TH_AVENUE),
];

/// A home's or garage's price of the mod's own (HOME_PRICES, GARAGE_PRICES),
/// if it has one.
pub(crate) fn home_price(key: u32) -> Option<u32> {
    HOME_PRICES.iter().chain(GARAGE_PRICES.iter()).find(|h| h.0 == key).map(|h| crate::shopconfig::money(h.1))
        .or_else(|| crate::shopisland::upgrade(key).map(|(_, price)| crate::shopconfig::money(price)))
}

/// Vehicles the title never sells, lent the Sultan's cost (`lend_costs`):
/// their price is shopconfig's `unsold_vehicle`, not the lent record's.
static UNSOLD: std::sync::Mutex<Vec<u32>> = std::sync::Mutex::new(Vec::new());

/// The price of a vehicle the title never sells (once the costs are lent).
pub(crate) fn unsold_price(key: u32) -> Option<u32> {
    UNSOLD.lock().unwrap_or_else(|e| e.into_inner()).contains(&key).then(|| crate::shopconfig::money(crate::shopconfig::K::UNSOLD_VEHICLE))
}

/// A vehicle or property whose price is being taken (shopmoney) before it
/// is had: its key, the price, money ticket and save generation.
static PREPAY: std::sync::Mutex<Option<(u32, u32, u64, u64)>> = std::sync::Mutex::new(None);
/// The purchase under way whose price was taken: (key, price). It is had by
/// the game's free way; refused, the price is given back (`give_back`).
static PAID: std::sync::Mutex<Option<(u32, u32)>> = std::sync::Mutex::new(None);

/// The game's own cash price of item `key`: the currency_cash amount of its
/// cash cost record (a vehicle's 0xf84593a4; a property's cash record) in the
/// cost table (our lent copy; a property's own row even when it is switched
/// to free). None: no price (the game gives it for nothing, or never sells it).
///
/// # Safety
/// As `call`; the database is loaded.
pub(crate) unsafe fn price_of(image: usize, key: u32) -> Option<u32> {
    if key == med::KEY {
        return Some(med::price());
    }
    // The mod's homes: their own price (HOME_PRICES), charged before the
    // game's free way.
    if let Some(p) = home_price(key) {
        return Some(p);
    }
    if let Some(price) = crate::shopconfig::vehicle_price(key) {
        return Some(price);
    }
    // The yachts: the title sells neither; their own price (shopyacht.rs).
    if let Some(y) = crate::shoprooms::yacht::yacht_of(key) {
        return Some(y.price());
    }
    if crate::shoprooms::cruise::is_ship(key) {
        return Some(crate::shoprooms::cruise::price());
    }
    // SAFETY: by contract.
    unsafe { lend_costs(image) };
    // A vehicle the title never sells: shopconfig's price (pandamart.ini).
    if let Some(p) = unsold_price(key) {
        return Some(p);
    }
    let (at, len) = (COSTS_AT.load(Ordering::Relaxed), COSTS_LEN.load(Ordering::Relaxed));
    let own = HOUSE_OWN.lock().unwrap_or_else(|e| e.into_inner()).0.iter().find(|o| o[..4] == key.to_le_bytes()).copied();
    let row = own.or_else(|| {
        (at != 0).then(|| {
            // SAFETY: our own leaked table.
            let ours = unsafe { std::slice::from_raw_parts(at as *const [u8; 0x28], len) };
            ours.iter().find(|e| e[..4] == key.to_le_bytes()).copied()
        })?
    })?;
    let u64_at = |b: &[u8], o: usize| u64::from_le_bytes(b[o..o + 8].try_into().unwrap_or_default());
    let records = u64_at(&row, 0x18) as usize;
    let n = usize::from(u16::from_le_bytes([row[0x20], row[0x21]])).min(16);
    let recs = raw(records, n * 0x30);
    if recs.len() < n * 0x30 {
        return None;
    }
    let cash_of = |r: &[u8]| -> Option<u32> {
        let entries = u64_at(r, 0x10) as usize;
        let m = usize::from(u16::from_le_bytes([r[0x18], r[0x19]])).min(8);
        let e = raw(entries, m * 8);
        (0..m).filter(|i| e.len() >= (i + 1) * 8).map(|i| (u32::from_le_bytes(e[i * 8..i * 8 + 4].try_into().unwrap_or_default()), u32::from_le_bytes(e[i * 8 + 4..i * 8 + 8].try_into().unwrap_or_default()))).find(|x| x.0 == 0x7c40_7083).map(|x| x.1)
    };
    let all: Vec<&[u8]> = (0..n).map(|i| &recs[i * 0x30..(i + 1) * 0x30]).collect();
    let pick = all.iter().find(|r| u32::from_le_bytes(r[..4].try_into().unwrap_or_default()) == COST_KEY).and_then(|r| cash_of(r)).or_else(|| all.iter().find_map(|r| cash_of(r)));
    pick.filter(|p| *p > 0)
}

/// The menu asked for vehicle or property `key` at the game's price: the
/// price is taken first (shopmoney). True when that is under way (or it
/// was refused and said so); false when there is nothing to take (no price:
/// it goes on as before).
///
/// # Safety
/// As `call`.
unsafe fn prepay_start(image: usize, key: u32) -> bool {
    let name = menu::catalog().iter().find(|e| e.key == key).map_or_else(|| format!("{key:#x}"), menu::shown);
    // SAFETY: by contract, throughout.
    unsafe {
        let me = call(ORIGINAL.load(Ordering::Acquire), &[]);
        if me[0] == 0 && me[1] == 0 {
            return false;
        }
        let inventory = call(image + INVENTORY_ID_FROM_PED, &[me[0], me[1]])[0] as u32;
        let deed = crate::shopentry::is_deed(key) || uses_hangar(key) || key == med::KEY;
        if !deed && (HOUSES.contains(&key) || HOMES.contains(&key))
            && call(image + COUNT_WITH_ITEMID, &[u64::from(inventory), u64::from(key), 0])[0] as i64 > 0
        {
            menu::status_args("You already own {0}.", &[&name]);
            return true;
        }
        let Some(price) = price_of(image, key) else {
            tracing::info!("shop pay: {name} ({key:#x}): no price in the cost table; as before");
            return false;
        };
        // What would refuse the item after the payment is looked at first
        // (a large price may not fit back into accounts with limits).
        if !deed && !(HOUSES.contains(&key) || HOMES.contains(&key)) {
            if let Err(why) = vehicle_check(image, inventory, key) {
                tracing::warn!("shop pay: {name}: not bought: {why}");
                menu::status_args("{0} not bought. {1}", &[&name, &why]);
                return true;
            }
        }
        let save = crate::modsave::generation();
        match crate::shopmoney::start(image, inventory, crate::shopmoney::Ask::Charge(price), "a shop purchase") {
            Ok(ticket) => {
                tracing::info!("shop pay: {name} ({key:#x}): taking the game's price {} first", crate::shopmoney::money(i64::from(price)));
                *PREPAY.lock().unwrap_or_else(|e| e.into_inner()) = Some((key, price, ticket, save));
                menu::status_args("Paying {0} for {1}.", &[&larp_i18n::money(i64::from(price)), &name]);
            }
            Err(why) => {
                tracing::warn!("shop pay: {name}: not bought: {why}");
                menu::status_args("{0} not bought. {1}", &[&name, &why]);
            }
        }
        true
    }
}

/// # Safety
/// On the shop thread, as for give_back. Never credit an old ticket
/// against another save or mark an aircraft as a road purchase.
unsafe fn finish_hangar(image: usize, key: u32, price: u32, save: u64) {
    let name = menu::catalog().iter().find(|e| e.key == key).map_or_else(|| format!("{key:#x}"), menu::shown);
    match hangar::grant(key, save) {
        Ok(()) => {
            tracing::info!("hangar: paid {key:08x} price {price}");
            if key == hangar::AIRFIELD {
                menu::status("Northern Airfield is yours. You can now buy aircraft.");
            } else {
                menu::status(format!("{name} is yours. Request it at Northern Airfield."));
            }
        }
        Err(why) => {
            tracing::warn!("hangar: grant failed {key:08x} price {price} {why}");
            if price > 0 && crate::modsave::ready() && save == crate::modsave::generation() {
                *PAID.lock().unwrap_or_else(|e| e.into_inner()) = Some((key, price));
                let back = unsafe { give_back(image, 0, key) };
                menu::status(format!("{why}{back}"));
            } else {
                menu::status(why);
            }
        }
    }
}

/// The price being taken: when it is, the purchase goes on (the item had the
/// free way); refused, nothing was taken. True while it is under way.
///
/// # Safety
/// As `call`.
unsafe fn prepay_tick(image: usize) -> bool {
    let mut pre = PREPAY.lock().unwrap_or_else(|e| e.into_inner());
    let Some((key, price, ticket, save)) = *pre else { return false };
    let Some(o) = crate::shopmoney::take(ticket) else { return true };
    // Make ownership visible before releasing the payment slot. A second
    // press cannot start another charge between receipt and activation.
    if key == med::KEY && o.charged() {
        let status = med::grant(save, price);
        *pre = None;
        drop(pre);
        menu::status(status);
        return false;
    }
    *pre = None;
    drop(pre);
    let name = menu::catalog().iter().find(|e| e.key == key).map_or_else(|| format!("{key:#x}"), menu::shown);
    if !o.charged() {
        tracing::warn!("shop pay: {name}: the price was not taken: {} (cash moved {})", o.why(), o.delta());
        let why = o.why();
        menu::status_args("{0} not bought: {1}. Nothing was taken.", &[&name, &why]);
        return false;
    }
    if uses_hangar(key) {
        unsafe { finish_hangar(image, key, price, save) };
        return false;
    }
    if crate::shopentry::is_deed(key) {
        if save == crate::modsave::generation() && crate::modsave::ready() {
            crate::shopentry::buy_deed(key, price);
        } else {
            tracing::warn!("shop house: save changed during payment for {name}, discarding the old ticket");
        }
        return false;
    }
    tracing::info!("shop pay: {name}: {} taken; now the item, the game's free way", crate::shopmoney::money(i64::from(price)));
    *PAID.lock().unwrap_or_else(|e| e.into_inner()) = Some((key, price));
    // SAFETY: by contract.
    unsafe {
        if HOUSES.contains(&key) || HOMES.contains(&key) {
            match house_start(image, key) {
                Ok(h) => {
                    *HOUSE.lock().unwrap_or_else(|e| e.into_inner()) = Some(h);
                    menu::status_args("Paid. Buying {0}.", &[&name]);
                }
                Err(why) => {
                    let back = give_back(image, 0, key);
                    menu::status_args("{0} not bought. {1}{2}", &[&name, &why, &back]);
                }
            }
        } else {
            match buy_start(image, key) {
                Ok(b) => {
                    *BUY.lock().unwrap_or_else(|e| e.into_inner()) = Some(b);
                    menu::status_args("Paid. Buying {0}.", &[&name]);
                }
                Err(why) => {
                    let back = give_back(image, 0, key);
                    menu::status_args("{0} not bought. {1}{2}", &[&name, &why, &back]);
                }
            }
        }
    }
    false
}

/// Whether vehicle `key` can be had once paid: vehicle storage, a free
/// garage spot and the game's free way (cost key 0x82f1e033) for it.
///
/// # Safety
/// As `call`.
unsafe fn vehicle_check(image: usize, inventory: u32, key: u32) -> Result<(), String> {
    garage_eligible(key)?;
    // SAFETY: by contract; reads.
    unsafe {
        if get_item(image, inventory, personal_storage()).is_none() {
            return Err("This save has no garage the shop can use. Nothing was taken.".into());
        }
        let mut top = personal_storage();
        while let Some(i) = get_item(image, inventory, top) {
            if i.parent[2] == 0 && i.parent[3] == 0 || get_item(image, inventory, i.parent).is_none() {
                break;
            }
            top = i.parent;
        }
        let free_spot = garages(image, inventory, top).iter().any(|g| g.available().is_some());
        if !free_spot {
            return Err(no_parking());
        }
        let n = (call(image + COSTS_COUNT, &[u64::from(key), 0])[0] as u32).min(8);
        let has_free = (0..n).any(|i| {
            let mut out = [0u64; 64];
            call(image + COST, &[u64::from(key), u64::from(i), out.as_mut_ptr() as u64, 0, 0])[0] & 0xff != 0 && out[0] as u32 == FREE_KEY
        });
        if !has_free {
            return Err("This vehicle cannot be delivered. Nothing was taken.".into());
        }
        Ok(())
    }
}

/// A paid purchase of `key` failed: its price is given back (shopmoney
/// income). The words for the status line.
///
/// # Safety
/// As `call`.
unsafe fn give_back(image: usize, inventory: u32, key: u32) -> String {
    let Some((_, price)) = PAID.lock().unwrap_or_else(|e| e.into_inner()).take().filter(|p| p.0 == key) else { return String::new() };
    if price == 0 { return String::new(); }
    // SAFETY: by contract.
    unsafe {
        let inventory = if inventory != 0 {
            inventory
        } else {
            let me = call(ORIGINAL.load(Ordering::Acquire), &[]);
            call(image + INVENTORY_ID_FROM_PED, &[me[0], me[1]])[0] as u32
        };
        // The money job may still be finishing; a moment later is fine.
        match crate::shopmoney::start(image, inventory, crate::shopmoney::Ask::Income(price), "a refund") {
            Ok(_) => {
                tracing::info!("shop pay: {key:#x}: the {} taken is given back", crate::shopmoney::money(i64::from(price)));
                format!(" Your {} was returned.", crate::shopmoney::money(i64::from(price)))
            }
            Err(e) => {
                tracing::warn!("shop pay: {key:#x}: the {} taken could not be given back now: {e}", crate::shopmoney::money(i64::from(price)));
                format!(" Your {} was not returned yet. {e}", crate::shopmoney::money(i64::from(price)))
            }
        }
    }
}

/// The dearest vehicle of the shop's list at the game's price (a test's
/// `LARP_SHOP_BUY=top`); the five dearest logged.
fn dearest_vehicle() -> u32 {
    let image = IMAGE.load(Ordering::Relaxed);
    let mut priced: Vec<(u32, u32, String)> = menu::catalog()
        .iter()
        .filter(|e| e.key != med::KEY && e.key != crate::shoprooms::dealer::KEY && !crate::shoprooms::rides::is_ours(e.key) && !crate::shopentry::is_deed(e.key) && !uses_hangar(e.key) && !HOUSES.contains(&e.key) && !HOMES.contains(&e.key) && !crate::business::is_business(e.key) && !crate::shopempire::is_ours(e.key))
        // SAFETY: on the hook's script thread; the database is loaded (the
        // player is in the world when a test buys).
        .filter_map(|e| unsafe { price_of(image, e.key) }.map(|p| (e.key, p, menu::shown(e))))
        .collect();
    priced.sort_by_key(|x| std::cmp::Reverse(x.1));
    tracing::info!("shop buy: the dearest vehicles: {:?}", priced.iter().take(5).map(|x| (&x.2, x.1)).collect::<Vec<_>>());
    priced.first().map_or(0, |x| x.0)
}

/// `LARP_SHOP_ASK=<hex key>@w<s>|...`: each catalogue key asked for as the
/// menu's button would (a pack, an upgrade, a mod row), at that time after
/// the world began (a test without hands).
fn ask_from_environment() {
    static DONE: std::sync::Mutex<Vec<usize>> = std::sync::Mutex::new(Vec::new());
    static FIRST: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    let Ok(v) = std::env::var("LARP_SHOP_ASK") else { return };
    let now = FIRST.get_or_init(Instant::now).elapsed().as_millis() as u64;
    let mut done = DONE.lock().unwrap_or_else(|e| e.into_inner());
    for (i, part) in v.split('|').enumerate() {
        let Some((k, at)) = part.split_once('@') else { continue };
        let (Ok(key), Some(at)) = (u32::from_str_radix(k.trim().trim_start_matches("0x"), 16), crate::shopgoto::moment(at.trim())) else { continue };
        if done.contains(&i) || !crate::shopgoto::due(at, now) {
            continue;
        }
        done.push(i);
        tracing::info!("shop ask: {key:#x} asked as the menu would (LARP_SHOP_ASK)");
        HOUSE_QUEUE.lock().unwrap_or_else(|e| e.into_inner()).push(key);
    }
}

/// `LARP_SHOP_BUY=<model>,<seconds>`: that model is asked for as the menu
/// would, that long after the world began to be polled (a test without
/// hands).
fn buy_from_environment() {
    static DONE: AtomicBool = AtomicBool::new(false);
    static FIRST: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    if DONE.load(Ordering::Relaxed) {
        return;
    }
    let Ok(v) = std::env::var("LARP_SHOP_BUY") else {
        DONE.store(true, Ordering::Relaxed);
        return;
    };
    // `<s>`: seconds after the first poll; `w<s>`: after the world began.
    let (model, after) = v.split_once(',').map_or((v.as_str(), 60_000), |(m, s)| (m, crate::shopgoto::moment(s).unwrap_or(60_000)));
    let now = FIRST.get_or_init(Instant::now).elapsed().as_millis() as u64;
    if !crate::shopgoto::due(after, now) || DONE.swap(true, Ordering::Relaxed) {
        return;
    }
    if std::env::var("LARP_SHOP_FREE").as_deref() == Ok("1") {
        menu::set_free(true);
    }
    if model == "houses" || model.contains('+') {
        // Several in turn: every house, or models joined by '+'.
        let mut q = HOUSE_QUEUE.lock().unwrap_or_else(|e| e.into_inner());
        *q = if model == "houses" { HOUSES.to_vec() } else { model
                .split('+')
                .rev()
                .map(|m| {
                    // model, model@<cost key> or model@<cost key>! (unpaid);
                    // `top`: the dearest vehicle of the list.
                    if m == "top" {
                        return dearest_vehicle();
                    }
                    let (m, how) = m.split_once('@').map_or((m, None), |(m, h)| (m, Some(h)));
                    let key = joaat(format!("vehiclespec_{m}_base_spec_item").as_bytes());
                    if let Some(h) = how {
                        let cost = u32::from_str_radix(h.trim_end_matches('!'), 16).unwrap_or(0);
                        VARIANTS.lock().unwrap_or_else(|e| e.into_inner()).push((key, cost, h.ends_with('!')));
                    }
                    key
                })
                .collect()
        };
        if let Some(first) = q.pop() {
            menu::ask(first);
        }
        return;
    }
    let key = match model.strip_prefix("house:").or_else(|| model.strip_prefix("home:")) {
        Some(hex) => u32::from_str_radix(hex, 16).unwrap_or(0),
        None if model == "top" => dearest_vehicle(),
        None => joaat(format!("vehiclespec_{model}_base_spec_item").as_bytes()),
    };
    if std::env::var("LARP_SHOP_FREE").as_deref() == Ok("1") {
        menu::set_free(true);
    }
    tracing::info!("shop buy: LARP_SHOP_BUY asks for {model} ({key:#x})");
    menu::ask(key);
}

/// The native the phone's vehicle app calls with each row's model key
/// (phone-mod\FINDINGS.md), and the phone task's question.
const PHONE_LIST: Addr = Addr(0x4a8_6960);
pub(crate) const PHONE_PEEK_AT: Addr = Addr(0x44c_cba0);
const PHONE_CHANNEL: u32 = 0xc44a_10d7;
/// The phone UI's message to its script that the home screen's cursor moved
/// (run 237: then the slot and the app's id).
const PHONE_FOCUS: u32 = 0x9847_50e7;
const PHONE_PRESSED: u32 = 0xb841_988c;
static GRID_ISOLATION: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn enable_grid_isolation() {
    GRID_ISOLATION.store(true, Ordering::Release);
}

fn owns_grid(fallback: bool, open: bool, screen: impl FnOnce() -> menu::Screen) -> bool {
    fallback && open && screen() == menu::Screen::Home
}

pub(crate) fn isolating_grid() -> bool {
    owns_grid(GRID_ISOLATION.load(Ordering::Acquire), menu::phone_page_open(), menu::screen)
}

#[test]
fn native_grid_only_while_mod_owns_home() {
    use menu::Screen::*;
    assert!(owns_grid(true, true, || Home));
    assert!(!owns_grid(false, true, || unreachable!()));
    assert!(!owns_grid(true, false, || unreachable!()));
    assert!(!owns_grid(true, true, || App(123)));
    assert!(!owns_grid(true, true, || Away));
}
static PHONE_PEEK_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
pub(crate) static PHONE_PEEK: AtomicU64 = AtomicU64::new(0);

/// Milliseconds on the clock PHONE_PEEK is kept in.
pub(crate) fn now_ms() -> u64 {
    STARTED.get_or_init(Instant::now).elapsed().as_millis() as u64
}

extern "win64" fn phone_peek(context: *mut Context) {
    // SAFETY: the context a native handler is given, with its first cell.
    unsafe {
        let phone = peek_channel(*(*context).args as u32);
        let handler: extern "win64" fn(*mut Context) = std::mem::transmute(PHONE_PEEK_ORIGINAL.load(Ordering::Acquire));
        handler(context);
        if phone {
            on_phone_event((*context).argc, (*context).args, (*context).results);
        }
    }
}

pub(crate) fn peek_channel(channel: u32) -> bool {
    if channel != PHONE_CHANNEL {
        return false;
    }
    PHONE_PEEK.store(now_ms(), Ordering::Relaxed);
    true
}

/// # Safety
/// The live argument and result cells of a completed phone event read.
pub(crate) unsafe fn on_phone_event(argc: i32, args: *mut u64, results: *mut u64) {
    unsafe {
        // A message the phone's UI sent its script. On the home screen one
        // comes at every cursor move [M, run 237]: type 0x984750e7, then
        // the slot the cursor is on (0..14, row by row), then that app's
        // id: the title's own cursor, told to the shop's app.
        if argc >= 2 && !args.is_null() && !results.is_null() && *results & 0xff != 0 {
            let msg = *args.add(1) as usize;
            if let Some(m) = Some(raw(msg, 16)).filter(|m| m.len() == 16) {
                let [kind, slot, id, list] = std::array::from_fn(|i| u32::from_le_bytes([m[i * 4], m[i * 4 + 1], m[i * 4 + 2], m[i * 4 + 3]]));
                // A UI press can already be queued when the script disables
                // controls. Report no press to the underlying phone app.
                if kind == PHONE_PRESSED && isolating_grid() {
                    *results = 0;
                    tracing::debug!("phone grid: ignored underlying press on slot {slot}");
                    return;
                }
                crate::shopphonepage::banktrace::event(kind, slot);
                if let Some(open) = reminders(kind, id, list) {
                    menu::set_reminders(open);
                }
                let focus = if menu::reminders() && kind == PHONE_FOCUS { GridFocus::Release } else { grid_focus(kind, slot, id, menu::grid_slot()) };
                match focus {
                    GridFocus::Move(slot) => menu::home_focus(slot),
                    GridFocus::Release => menu::release_grid_focus(),
                    GridFocus::Ignore => {}
                }
            }
            // (`LARP_SHOP_PHONE_EVENTS=1`, a test: what they hold; at most 200.)
            if phone_events() {
                static SEEN: AtomicU64 = AtomicU64::new(0);
                if SEEN.fetch_add(1, Ordering::Relaxed) < 200 {
                    tracing::info!("phone event: {:?}: message @{msg:#x}: {}", menu::screen(), peek(msg, 0x80));
                }
            }
        }
    }
}

/// Whether a message of the phone's UI says the reminders are open on its
/// home screen: the button that opens them or Back was pressed, or the
/// cursor moved, in their list or in another.
fn reminders(kind: u32, id: u32, list: u32) -> Option<bool> {
    const REMINDERS: u32 = 0x42ab_4b87;
    const BACK: u32 = 0x728e_4b44;
    const REMINDER_LIST: u32 = 0x2f36_5538;
    match (kind, id) {
        (PHONE_PRESSED, REMINDERS) => Some(true),
        (PHONE_PRESSED, BACK) => Some(false),
        (PHONE_FOCUS, _) => Some(list == REMINDER_LIST),
        _ => None,
    }
}

#[test]
fn the_reminders_open_and_close_on_the_home_screen() {
    // The messages of a phone, in order: the first app, the reminders
    // opened, a message's app opened from them and left, then back.
    let messages = [
        (PHONE_FOCUS, 0xde4c_1007, 0, Some(false)),
        (0xb841_988c, 0x42ab_4b87, 0, Some(true)),
        (PHONE_FOCUS, 0x8e36_148c, 0x2f36_5538, Some(true)),
        (0xb841_988c, 0x5daf_dc72, 0, None),
        (PHONE_FOCUS, 0x5861_611e, 0x2eda_f662, Some(false)),
        (0xb841_988c, 0x728e_4b44, 0, Some(false)),
        (0xda4d_50f6, 0x5861_611e, 0x2eda_f662, None),
        (PHONE_FOCUS, 0x8e36_148c, 0x2f36_5538, Some(true)),
        (0xb841_988c, 0x728e_4b44, 0, Some(false)),
    ];
    for (kind, id, list, open) in messages {
        assert_eq!(reminders(kind, id, list), open, "{kind:08x} {id:08x}");
    }
}

#[derive(Debug, PartialEq, Eq)]
enum GridFocus {
    Move(u8),
    Release,
    Ignore,
}

fn grid_focus(kind: u32, slot: u32, id: u32, ours: Option<u8>) -> GridFocus {
    const LOST: u32 = 0xda4d_50f6;
    let panda = id == crate::phonegrid::APP_ID;
    match kind {
        // VISE consumes a focus event for its own app by zeroing the type.
        // Its new tile must receive A even if there was no focus-lost event.
        0 if slot < 16 && !panda => GridFocus::Release,
        LOST if panda => GridFocus::Release,
        PHONE_FOCUS if slot < 16 => {
            if (ours == Some(slot as u8)) == panda {
                GridFocus::Move(slot as u8)
            } else {
                GridFocus::Release
            }
        }
        _ => GridFocus::Ignore,
    }
}

#[test]
fn another_phone_app_never_inherits_panda_focus() {
    use GridFocus::*;
    let panda = crate::phonegrid::APP_ID;
    let vise = 0x4c41_5001;
    assert_eq!(grid_focus(PHONE_FOCUS, 14, panda, Some(14)), Move(14));
    assert_eq!(grid_focus(0xda4d_50f6, 14, panda, Some(14)), Release);
    assert_eq!(grid_focus(0, 15, vise, Some(14)), Release);
    assert_eq!(grid_focus(PHONE_FOCUS, 14, vise, Some(14)), Release);
    assert_eq!(grid_focus(PHONE_FOCUS, 15, panda, Some(15)), Move(15));
    assert_eq!(grid_focus(PHONE_FOCUS, 13, 1, Some(14)), Move(13));
    assert_eq!(grid_focus(PHONE_FOCUS, 16, 1, None), Ignore);
}

fn phone_events() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_SHOP_PHONE_EVENTS").as_deref() == Ok("1"))
}
static PHONE_LIST_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
/// The vehicle app's last list: when its last row was built, the rows'
/// model keys in order.
static PHONE_LIST_ROWS: std::sync::Mutex<(u64, Vec<u32>)> = std::sync::Mutex::new((0, Vec::new()));

/// The place of the row of model `model` (the low half of its 64-bit key,
/// run 655) in the vehicle app's last list.
pub(crate) fn phone_row_of(model: u32) -> Option<usize> {
    PHONE_LIST_ROWS.lock().unwrap_or_else(|e| e.into_inner()).1.iter().position(|m| *m == model)
}
/// When the app last built a row (ms since the start, 0 never), whether
/// the phone task was seen running since, and when it was last asked.
static PHONE_AT: AtomicU64 = AtomicU64::new(0);
/// Rows the vehicle app built (the phone app's tests: did the list build again).
pub(crate) static PHONE_ROWS: AtomicU64 = AtomicU64::new(0);
static PHONE_ASKED: AtomicU64 = AtomicU64::new(0);

fn record_phone_list_row(model: u32) {
    let now = STARTED.get_or_init(Instant::now).elapsed().as_millis() as u64;
    PHONE_ROWS.fetch_add(1, Ordering::Relaxed);
    larp_hle::settings::shop::valet::row(model);
    {
        let mut rows = PHONE_LIST_ROWS.lock().unwrap_or_else(|e| e.into_inner());
        if now > rows.0 + 1500 {
            rows.1.clear();
        }
        rows.0 = now;
        rows.1.push(model);
        if std::env::var_os("LARP_SHOP_PHONE_DRIVE").is_some() && rows.1.len() <= 64 {
            tracing::info!("shop: My Vehicles row {} model {model:#010x}", rows.1.len() - 1);
        }
    }
    if PHONE_AT.swap(now.max(1), Ordering::Relaxed) == 0 {
        tracing::info!("shop: the phone's vehicle app opened");
        menu::set_phone(true);
    }
}

#[cfg(target_os = "linux")]
thread_local! {
    static PHONE_LIST_MODEL: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
}

#[cfg(target_os = "linux")]
unsafe extern "C" fn phone_list_stage_before(_user: usize, regs: *mut larp_loader::pengvin::Regs) {
    if regs.is_null() {
        return;
    }
    // SAFETY: rcx holds the Win64 `Context*` argument to the native handler.
    let ctx = unsafe { (*regs).rcx as *mut Context };
    let model = unsafe {
        if !ctx.is_null() && (*ctx).argc >= 1 && !(*ctx).args.is_null() {
            *(*ctx).args as u32
        } else {
            0
        }
    };
    PHONE_LIST_MODEL.with(|c| c.set(Some(model)));
}

#[cfg(target_os = "linux")]
unsafe extern "C" fn phone_list_stage_after(_user: usize, _regs: *mut larp_loader::pengvin::Regs) {
    if let Some(model) = PHONE_LIST_MODEL.with(|c| c.take()) {
        record_phone_list_row(model);
    }
}

extern "win64" fn phone_list(context: *mut Context) {
    // SAFETY: the handler as it was (the detour's trampoline).
    let handler: extern "win64" fn(*mut Context) = unsafe { std::mem::transmute(PHONE_LIST_ORIGINAL.load(Ordering::Acquire)) };
    handler(context);
    // The rows' models in the order the app builds them (a gap of 1.5 s
    // starts a new list): the phone tests find a vehicle's row by it.
    // SAFETY: the context a native handler is given, with its first cell.
    let model = unsafe { if (*context).argc >= 1 && !(*context).args.is_null() { *(*context).args as u32 } else { 0 } };
    record_phone_list_row(model);
}

/// While the app is taken to be open, four times a second: it is closed
/// when the phone task that was running has stopped, or, if the task was
/// never seen, 45 seconds after the list was built.
fn phone_watch(now: u64) {
    let at = PHONE_AT.load(Ordering::Relaxed);
    if at == 0 || now < PHONE_ASKED.load(Ordering::Relaxed) + 250 {
        return;
    }
    PHONE_ASKED.store(now, Ordering::Relaxed);
    // The phone's scripts read their UI events every frame while the
    // phone is out (run 37; none in run 36, where it stayed away).
    let peeked = PHONE_PEEK.load(Ordering::Relaxed);
    let seen = peeked >= at;
    let closed = if seen { now > peeked + 800 } else { now > at + 5000 };
    if closed {
        PHONE_AT.store(0, Ordering::Relaxed);
        tracing::info!("shop: the phone's vehicle app is taken as closed (phone task seen {seen})");
        menu::set_phone(false);
    }
}

/// The property collection of the city save and the slot its properties
/// sit in (phone-mod\FINDINGS.md: the property tree).
const PROPERTIES_CITY: [u32; 4] = [0x8000_0000, 0, 0x40d8_afd4, 0xcf45_7eaa];
pub(crate) const SLOT_PROPERTY: u32 = 0xe99f_1e83;
const ITEM_INFO: Addr = Addr(0x3e8_cf10);
/// 0 not begun, 1 listed, 2 add sent, 3 its end logged.
static PROPS: AtomicU64 = AtomicU64::new(0);
static PROPS_FIRST: AtomicU64 = AtomicU64::new(0);
static PROP_REQUEST: AtomicU64 = AtomicU64::new(0);
static PROP_KEY: AtomicU64 = AtomicU64::new(0);
static PROP_COST: AtomicU64 = AtomicU64::new(0);
static PROP_PAYER: AtomicU64 = AtomicU64::new(0);
static PROP_TRY: AtomicU64 = AtomicU64::new(0);
const COSTS_COUNT: Addr = Addr(0x3e8_d040);
const COST: Addr = Addr(0x3e8_cfd0);

/// `LARP_SHOP_PROPS=1`: 90 s after the player has an inventory, every item
/// of the database that fits the property slot is logged, owned or not.
/// `LARP_SHOP_ADDPROP=<key>|auto`: then that property (auto: the first
/// one not owned) is asked for with the add request, paid from the best
/// cash stack, and what the game did is logged with the tree under it.
fn property_probe(now: u64) {
    if std::env::var("LARP_SHOP_PROPS").as_deref() != Ok("1") || PROPS.load(Ordering::Relaxed) >= 3 {
        return;
    }
    let image = IMAGE.load(Ordering::Relaxed);
    // SAFETY: on a script thread inside a native call; the natives are
    // this image's; the database tables are read with ReadProcessMemory.
    unsafe {
        let me = call(ORIGINAL.load(Ordering::Acquire), &[]);
        if me[0] == 0 && me[1] == 0 {
            return;
        }
        let inventory = call(image + INVENTORY_ID_FROM_PED, &[me[0], me[1]])[0] as u32;
        if get_item(image, inventory, properties()).is_none() {
            return;
        }
        let first = match PROPS_FIRST.load(Ordering::Relaxed) {
            0 => {
                PROPS_FIRST.store(now.max(1), Ordering::Relaxed);
                return;
            }
            f => f,
        };
        match PROPS.load(Ordering::Relaxed) {
            0 if now > first + 90_000 => {
                PROPS.store(1, Ordering::Relaxed);
                let base = *((image + Addr(0xabb_9aa8)) as *const usize);
                if base == 0 {
                    tracing::warn!("shop props: no item database");
                    return;
                }
                let table = *((base + 0x18) as *const usize);
                let count = usize::from(*((base + 0x20) as *const u16));
                let mut found = Vec::new();
                // The item info of two owned properties, a garage and a
                // bike: the cells the properties share and the others do
                // not have mark a property.
                let info = |key: u32, third: u64| -> Option<[u64; 24]> {
                    // Room to spare: the structure's size is not known.
                    let mut out = [0u64; 96];
                    let ok = call(image + ITEM_INFO, &[u64::from(key), out.as_mut_ptr() as u64, third])[0] & 0xff != 0;
                    ok.then(|| std::array::from_fn(|i| out[i]))
                };
                let Some(third) = (0..=24u64).find(|t| info(0x6b73_f22b, *t).is_some()) else {
                    tracing::warn!("shop props: the item info native gave nothing for a known property");
                    PROPS.store(3, Ordering::Relaxed);
                    return;
                };
                let known = [0x6b73_f22bu32, 0x2579_7657, 0xb614_395b, 0x4aa2_5307].map(|k| info(k, third).unwrap_or([0; 24]));
                for (k, i) in known.iter().enumerate() {
                    tracing::info!("shop props: info {k} (third {third}): {:x?}", i);
                }
                let marks: Vec<usize> = (0..24).filter(|&c| known[0][c] != 0 && known[0][c] == known[1][c] && known[0][c] != known[2][c] && known[0][c] != known[3][c]).collect();
                tracing::info!("shop props: marking cells {marks:?}");
                if !marks.is_empty() {
                    for i in 0..count {
                        let key = *((table + i * 0x40) as *const u32);
                        let Some(o) = info(key, third) else { continue };
                        if marks.iter().all(|&c| o[c] == known[0][c]) {
                            let owned = call(image + COUNT_WITH_ITEMID, &[u64::from(inventory), u64::from(key), 0])[0] as i64;
                            found.push((key, owned));
                        }
                    }
                }
                tracing::info!("shop props: {} items of {count} fit the property slot; owned {}", found.len(), found.iter().filter(|f| f.1 > 0).count());
                for chunk in found.chunks(12) {
                    tracing::info!("shop props: {}", chunk.iter().map(|(k, o)| format!("{k:08x}{}", if *o > 0 { "*" } else { "" })).collect::<Vec<_>>().join(" "));
                }
                let want = std::env::var("LARP_SHOP_ADDPROP").ok();
                let key = match want.as_deref() {
                    Some("auto") => found.iter().find(|f| f.1 == 0).map(|f| f.0),
                    Some(v) => u32::from_str_radix(v.trim_start_matches("0x"), 16).ok(),
                    None => None,
                };
                let Some(key) = key else {
                    PROPS.store(3, Ordering::Relaxed);
                    return;
                };
                let mut top = properties();
                while let Some(i) = get_item(image, inventory, top) {
                    if i.parent[2] == 0 && i.parent[3] == 0 || get_item(image, inventory, i.parent).is_none() {
                        break;
                    }
                    top = i.parent;
                }
                let mut cash = Vec::new();
                cash_items(image, inventory, top, 3, &mut cash);
                cash.sort_by_key(|c| (c.guid[0] == 0x8000_0000 && c.guid[2] == personal_storage()[2], c.count));
                let payer = cash.pop();
                // What the database says the property and a bike cost.
                let mut own_key = 0u32;
                let mut where_key = None;
                for item in [0x4aa2_5307u32, key] {
                    let n = call(image + COSTS_COUNT, &[u64::from(item), 0])[0] as u32;
                    let n2 = call(image + COSTS_COUNT, &[0, u64::from(item)])[0] as u32;
                    for i in 0..n.max(n2).min(4) {
                        let mut out = [0u64; 64];
                        let ok = call(image + COST, &[u64::from(item), u64::from(i), out.as_mut_ptr() as u64, 0, 0])[0] & 0xff;
                        tracing::info!("shop props: cost {i} of {item:#010x} (counts {n} {n2}, ok {ok}): {:x?}", &out[..10]);
                        let halves: Vec<u32> = out[..10].iter().flat_map(|c| [*c as u32, (*c >> 32) as u32]).collect();
                        if item != key {
                            where_key = where_key.or(halves.iter().position(|h| *h == COST_KEY));
                        } else if let (Some(w), 0) = (where_key, own_key) {
                            own_key = halves[w];
                        }
                    }
                }
                tracing::info!("shop props: the property's own cost key {own_key:#x} (place {where_key:?})");
                PROP_COST.store(u64::from(own_key), Ordering::Relaxed);
                PROP_PAYER.store(payer.map_or(0, |p| u64::from(p.guid[2]) << 32 | u64::from(p.guid[3])), Ordering::Relaxed);
                PROP_KEY.store(u64::from(key), Ordering::Relaxed);
                PROP_TRY.store(0, Ordering::Relaxed);
                PROP_REQUEST.store(0, Ordering::Relaxed);
                PROPS.store(2, Ordering::Relaxed);
            }
            2 => {
                let key = PROP_KEY.load(Ordering::Relaxed) as u32;
                let sent = PROP_REQUEST.load(Ordering::Relaxed);
                if sent != 0 {
                    let state = request_state(image, inventory, sent);
                    if !matches!(state, Some(5) | Some(6) | None) {
                        return;
                    }
                    let all = children(image, inventory, properties());
                    let got: Vec<_> = all.iter().filter(|c| c.id == key).collect();
                    tracing::info!("shop props: attempt {} request {sent:#x} state {state:?}; the collection has {} children; the property is {}", PROP_TRY.load(Ordering::Relaxed), all.len(), if got.is_empty() { "NOT there" } else { "THERE" });
                    if let Some(c) = got.first() {
                        log_tree(image, inventory, "new property", c.guid, 3, 0);
                        PROPS.store(3, Ordering::Relaxed);
                        return;
                    }
                }
                // The attempts in turn: (cost key or 0 for the vehicles', paid).
                let own = PROP_COST.load(Ordering::Relaxed);
                let attempts = [(0u64, false), (own, true), (own, false), (1, false)];
                let n = PROP_TRY.fetch_add(1, Ordering::Relaxed) as usize + usize::from(sent != 0) - usize::from(sent != 0);
                let Some(&(cost, paid)) = attempts.get(n) else {
                    PROPS.store(3, Ordering::Relaxed);
                    COST_OVERRIDE.store(0, Ordering::Relaxed);
                    return;
                };
                if n == 1 && own == 0 {
                    return;
                }
                COST_OVERRIDE.store(cost, Ordering::Relaxed);
                let p = PROP_PAYER.load(Ordering::Relaxed);
                let payer = (paid && p != 0).then_some([0x8000_0000, 0, (p >> 32) as u32, p as u32]);
                let request = call(image + ADD_REQUEST, &[u64::from(inventory), add_struct_to(key, 1, properties(), SLOT_PROPERTY, payer) as u64])[0] & 0xffff_ffff;
                COST_OVERRIDE.store(0, Ordering::Relaxed);
                tracing::info!("shop props: attempt {}: add request {request:#x} for {key:#010x}, cost key {cost:#x}, paid {paid}", n + 1);
                PROP_REQUEST.store(request.max(1), Ordering::Relaxed);
            }
            _ => {}
        }
    }
}

/// The 30 properties of the title's item database (category 0xa7bce98f;
/// phone-mod\FINDINGS.md, run 45).
pub(crate) const HOUSES: [u32; 30] = [
    0x01c6_75fb, 0x03a8_c82a, 0x16aa_abe0, 0x1d28_5cdb, 0x1d29_20c4, 0x242f_09fb, 0x2579_7657, 0x2bfc_1c7d, 0x398a_64a7, 0x3a65_e599,
    0x3bb3_ec12, 0x3bbf_01dd, 0x3ce7_6600, 0x4035_403b, 0x4b6d_c92f, 0x54b8_0379, 0x5c9c_70e7, 0x5f52_94a6, 0x6a1e_2fa5, 0x6b73_f22b,
    0x7223_969a, 0x7225_4fb4, 0x8239_8b06, 0x846a_e545, 0x85e7_36e9, 0xa5e2_22d4, 0xba1c_a319, 0xbb1c_2bf6, 0xcb30_8c9e, 0xd113_02f8,
];

/// The 11 items of the second property collection (item 0xf773fc77 under
/// the top item, slot 0x7802a00f; run 90): the same category as the 30, no
/// cost entry, owned by the city save. Probably the story's homes [G].
/// `LARP_SHOP_BUY=home:<hex>,<s>` adds one into that collection (a test).
pub(crate) const HOMES: [u32; 11] = [
    0xd6b5_e984, 0xa59c_c17f, 0xe1c8_3441, 0x5cb1_c6eb, 0x5c49_5342, 0xbaaa_e931, 0x0190_d798, 0xeb56_e815, 0x93e5_91d7, 0x0078_45b8, 0xdf58_5731,
];
const SECOND_COLLECTION: u32 = 0xf773_fc77;

/// The second property collection of this save, if it has one.
///
/// # Safety
/// As `call`.
pub(crate) unsafe fn second_collection(image: usize, inventory: u32) -> Option<[u32; 4]> {
    let find = |parent: [u32; 4], id: u32, slot: u32| -> Option<[u32; 4]> {
        let mut key = [0u32; 16];
        key[..4].copy_from_slice(&parent);
        let mut out = [0u32; 64];
        // SAFETY: by contract; both buffers are larger than what the native uses.
        let ok = unsafe { call(image + GUID_FROM_ITEMID, &[u64::from(inventory), key.as_mut_ptr() as u64, u64::from(id), u64::from(slot), out.as_mut_ptr() as u64]) };
        (ok[0] & 0xff != 0 && out[0] == 0x8000_0000).then(|| [out[0], out[1], out[2], out[3]])
    };
    find([0; 4], 0x48c5_8e62, 0xa121_2100).and_then(|top| find(top, SECOND_COLLECTION, 0x7802_a00f))
}

/// A house being bought: one add request, paid from one cash stack.
struct House {
    inventory: u32,
    key: u32,
    /// The collection it goes into.
    parent: [u32; 4],
    request: u64,
    payers: Vec<[u32; 4]>,
    cash_before: i64,
    since: Instant,
}

/// `LARP_SHOP_BUY=houses`: the houses still to ask for, one after another.
static HOUSE_QUEUE: std::sync::Mutex<Vec<u32>> = std::sync::Mutex::new(Vec::new());

static HOUSE: std::sync::Mutex<Option<House>> = std::sync::Mutex::new(None);

/// Sends the add request for the property `key`: into the property
/// collection, with the cost key the database gives for it, paid from the
/// fullest good cash stack.
///
/// # Safety
/// As `call`.
unsafe fn house_start(image: usize, key: u32) -> Result<House, String> {
    // SAFETY: by contract; reads, then the add request.
    unsafe {
        let me = call(ORIGINAL.load(Ordering::Acquire), &[]);
        if me[0] == 0 && me[1] == 0 {
            return Err("Wait until you are in the game world.".into());
        }
        let inventory = call(image + INVENTORY_ID_FROM_PED, &[me[0], me[1]])[0] as u32;
        let parent = if HOMES.contains(&key) {
            second_collection(image, inventory).ok_or("This save has no second property collection.")?
        } else {
            properties()
        };
        if get_item(image, inventory, parent).is_none() {
            return Err("This save has no home list the shop can use. Nothing was taken.".into());
        }
        if call(image + COUNT_WITH_ITEMID, &[u64::from(inventory), u64::from(key), 0])[0] as i64 > 0 || children(image, inventory, parent).iter().any(|c| c.id == key) {
            return Err("You already own it.".into());
        }
        let mut out = [0u64; 64];
        #[allow(unused_assignments)]
        let mut priced = call(image + COST, &[u64::from(key), 0, out.as_mut_ptr() as u64, 0, 0])[0] & 0xff != 0 && out[0] as u32 != 0;
        lend_costs(image);
        let paid = PAID.lock().unwrap_or_else(|e| e.into_inner()).is_some_and(|p| p.0 == key);
        house_price(key, menu::free() || paid);
        {
            priced = call(image + COST, &[u64::from(key), 0, out.as_mut_ptr() as u64, 0, 0])[0] & 0xff != 0 && out[0] as u32 != 0;
        }
        if !priced {
            return Err("This home is not for sale. Nothing was taken.".into());
        }
        // Every way the database lets it be had; the one that takes nothing
        // when the price is switched to free and the house has it.
        let n = (call(image + COSTS_COUNT, &[u64::from(key), 0])[0] as u32).min(8);
        let mut keys = Vec::new();
        for i in 0..n {
            let mut o = [0u64; 64];
            if call(image + COST, &[u64::from(key), u64::from(i), o.as_mut_ptr() as u64, 0, 0])[0] & 0xff != 0 {
                let list = raw(o[2] as usize + 0x20, 8);
                let first = list.get(..8).map_or(0, |b| u64::from_le_bytes(b.try_into().unwrap_or_default())) as usize;
                tracing::info!("shop house: {key:#010x}: cost {i} key {:#x}: list {}", o[0] as u32, peek(first, 0x30));
                keys.push(o[0] as u32);
            }
        }
        let free = (menu::free() || paid) && keys.contains(&FREE_KEY);
        let cost = if free { FREE_KEY } else { keys.iter().copied().find(|k| *k != FREE_KEY).unwrap_or(out[0] as u32) };
        let mut top = properties();
        while let Some(i) = get_item(image, inventory, top) {
            if i.parent[2] == 0 && i.parent[3] == 0 || get_item(image, inventory, i.parent).is_none() {
                break;
            }
            top = i.parent;
        }
        let mut cash = Vec::new();
        cash_items(image, inventory, top, 3, &mut cash);
        cash.sort_by_key(|c| (c.guid[0] == 0x8000_0000 && c.guid[2] == personal_storage()[2], c.count));
        let Some(payer) = cash.pop() else { return Err("No bank account found. Nothing was taken.".into()) };
        let more: Vec<[u32; 4]> = cash.iter().rev().filter(|c| c.guid[0] == 0x8000_0000 && c.guid[2] == personal_storage()[2] && c.count > 0).take(40).map(|c| c.guid).collect();
        let total: i64 = payer.count + cash.iter().rev().filter(|c| more.contains(&c.guid)).map(|c| c.count).sum::<i64>();
        tracing::info!("shop house: {key:#010x}: cost cells {:x?}; at [2] {}; at [3] {}; {} stacks may pay, ${total} in all", &out[..6], peek(out[2] as usize, 0x28), peek(out[3] as usize, 0x28), more.len() + 1);
        let mut payers = vec![payer.guid];
        payers.extend(more.iter().copied());
        *MORE_PAYERS.lock().unwrap_or_else(|e| e.into_inner()) = more;
        COST_OVERRIDE.store(u64::from(cost), Ordering::Relaxed);
        let request = call(image + ADD_REQUEST, &[u64::from(inventory), add_struct_to(key, 1, parent, SLOT_PROPERTY, (!free).then_some(payer.guid)) as u64])[0] & 0xffff_ffff;
        COST_OVERRIDE.store(0, Ordering::Relaxed);
        MORE_PAYERS.lock().unwrap_or_else(|e| e.into_inner()).clear();
        tracing::info!("shop house: {key:#010x}: free {free}, keys {keys:x?}: add request {request:#x}, cost key {cost:#x}, paying from {:x?} ({})", payer.guid, payer.count);
        if request == 0 {
            return Err("The game refused the purchase.".into());
        }
        Ok(House { inventory, key, parent, request, payers, cash_before: total, since: Instant::now() })
    }
}

/// Watches the house request to its end and says how it went.
fn house_tick() {
    let Ok(mut guard) = HOUSE.try_lock() else { return };
    let Some(h) = guard.as_ref() else { return };
    let image = IMAGE.load(Ordering::Relaxed);
    let name = menu::catalog().iter().find(|e| e.key == h.key).map_or_else(|| format!("{:#x}", h.key), menu::shown);
    // SAFETY: inside a script's call of a native, on its thread; reads.
    unsafe {
        let state = request_state(image, h.inventory, h.request);
        if !matches!(state, Some(5) | Some(6) | None) && h.since.elapsed().as_secs() < 30 {
            return;
        }
        let new = children(image, h.inventory, h.parent).into_iter().find(|c| c.id == h.key);
        let left: i64 = h.payers.iter().filter_map(|g| get_item(image, h.inventory, *g)).map(|c| c.count).sum();
        let paid = h.cash_before - left;
        match new {
            Some(p) => {
                let mut garages = 0;
                let mut bays = 0;
                for holder in children(image, h.inventory, p.guid) {
                    for g in children(image, h.inventory, holder.guid) {
                        if let Some(n) = player_bays(holder.slot, &g) {
                            garages += 1;
                            bays += n;
                        }
                    }
                }
                let paid = PAID.lock().unwrap_or_else(|e| e.into_inner()).take().filter(|x| x.0 == h.key).map_or(paid, |x| i64::from(x.1));
                tracing::info!("shop house: done: {name}: bought for {}, {garages} garages (item {:08x}:{:08x})", crate::shopmoney::money(paid), p.guid[2], p.guid[3]);
                // A home of the mod's: its bed only until its packs are bought.
                crate::shoprooms::home_bought(h.key);
                // "Garage spots", as the app's page names them.
                let spots = match bays {
                    0 => String::new(),
                    1 => " It has 1 garage spot.".to_owned(),
                    n => format!(" It has {n} garage spots."),
                };
                menu::status_args("{0} is now yours, for {1}.{2}", &[&name, &larp_i18n::money(paid), &spots]);
            }
            None => {
                tracing::warn!("shop house: failed: {name}: state {state:?}, the property is not there");
                let back = give_back(image, h.inventory, h.key);
                menu::status_args("{0} not bought. The game refused the home.{1}", &[&name, &back]);
            }
        }
    }
    *guard = None;
    if let Some(next) = HOUSE_QUEUE.lock().unwrap_or_else(|e| e.into_inner()).pop() {
        menu::ask(next);
    }
}

/// The kinds the title refuses in a script's add request (FUN_142eb5f20, bit 1).
const BLOCKED_KINDS: [u32; 25] = [
    0x02f3_db06, 0x134d_9d3b, 0x15ab_adb5, 0x175d_347a, 0x26f7_1a1a, 0x4585_f6a9, 0x5959_a381, 0x611b_9654, 0x6159_aad9, 0x66eb_825a,
    0x7665_a942, 0x781e_7a31, 0x84b9_b36f, 0x8c8a_8d6e, 0x93c6_ce7b, 0x9d91_124d, 0x9f2d_30ed, 0xa525_793f, 0xc22d_0e67, 0xc36c_b4b7,
    0xd5bc_cff6, 0xd6be_54a6, 0xd89e_f472, 0xdc6c_13b5, 0xe896_bb24,
];
/// The title's check of an add request's kind (returns whether allowed).
const KIND_CHECK: Addr = Addr(0x3ea_4b70);

/// `LARP_SHOP_KINDS=<model>`: a test. 100 s after the player has an
/// inventory the kind check is made to allow every kind (in memory), and
/// the model is asked for with each blocked kind in turn, with no cost and
/// no payer, into personal storage; what came of each is logged.
fn kinds_probe(now: u64) {
    static AT: AtomicU64 = AtomicU64::new(0);
    static FIRST: AtomicU64 = AtomicU64::new(0);
    static SENT: AtomicU64 = AtomicU64::new(0);
    let Ok(model) = std::env::var("LARP_SHOP_KINDS") else { return };
    let n = AT.load(Ordering::Relaxed) as usize;
    if n > BLOCKED_KINDS.len() {
        return;
    }
    let image = IMAGE.load(Ordering::Relaxed);
    let key = joaat(format!("vehiclespec_{model}_base_spec_item").as_bytes());
    // SAFETY: on a script thread inside a native call; the patch replaces
    // the first bytes of a 20-byte function no thread is likely inside.
    unsafe {
        let me = call(ORIGINAL.load(Ordering::Acquire), &[]);
        if me[0] == 0 && me[1] == 0 {
            return;
        }
        let inventory = call(image + INVENTORY_ID_FROM_PED, &[me[0], me[1]])[0] as u32;
        if get_item(image, inventory, personal_storage()).is_none() {
            return;
        }
        if FIRST.load(Ordering::Relaxed) == 0 {
            FIRST.store(now.max(1), Ordering::Relaxed);
        }
        if now < FIRST.load(Ordering::Relaxed) + 100_000 {
            return;
        }
        let sent = SENT.load(Ordering::Relaxed);
        if sent != 0 {
            let state = request_state(image, inventory, sent & 0xffff_ffff);
            if !matches!(state, Some(5) | Some(6) | None) {
                return;
            }
            let there = children(image, inventory, personal_storage()).iter().any(|c| c.id == key);
            tracing::info!("shop kinds: kind {:#010x}: state {state:?}, the {model} is {}", BLOCKED_KINDS[n - 1], if there { "THERE" } else { "not there" });
            if there {
                AT.store(99, Ordering::Relaxed);
                return;
            }
        } else {
            let at = image + KIND_CHECK;
            let old: [u8; 3] = *(at as *const [u8; 3]);
            match larp_loader::patch(at, &old, &[0xb0, 0x01, 0xc3]) {
                Ok(()) => tracing::info!("shop kinds: the kind check at title+{KIND_CHECK:#x} allows every kind now (was {old:x?})"),
                Err(e) => {
                    tracing::warn!("shop kinds: the kind check not patched: {e}");
                    AT.store(99, Ordering::Relaxed);
                    return;
                }
            }
        }
        let Some(&kind) = BLOCKED_KINDS.get(n) else {
            AT.store(99, Ordering::Relaxed);
            return;
        };
        AT.store(n as u64 + 1, Ordering::Relaxed);
        VARIANTS.lock().unwrap_or_else(|e| e.into_inner()).retain(|v| v.0 != key);
        VARIANTS.lock().unwrap_or_else(|e| e.into_inner()).push((key, NO_KEY, true));
        KIND_OVERRIDE.store(u64::from(kind), Ordering::Relaxed);
        let request = call(image + ADD_REQUEST, &[u64::from(inventory), add_struct(key, None) as u64])[0] & 0xffff_ffff;
        KIND_OVERRIDE.store(0, Ordering::Relaxed);
        tracing::info!("shop kinds: kind {kind:#010x}: add request {request:#x}");
        SENT.store(request | 1 << 40, Ordering::Relaxed);
    }
}

const FITS_SLOT_COUNT: Addr = Addr(0x3e8_d520);
const FITS_SLOT_INFO: Addr = Addr(0x3e8_d580);
const HAS_SLOT_COUNT: Addr = Addr(0x3e8_d5e0);
const HAS_SLOT_INFO: Addr = Addr(0x3e8_d640);

/// `LARP_SHOP_CATS=1`: once, 100 s in: the category of some vehicle items
/// and of the places vehicles are kept, with the slots each category fits
/// in and has.
fn cats_probe(now: u64) {
    static DONE: AtomicBool = AtomicBool::new(false);
    if now < 100_000 || std::env::var("LARP_SHOP_CATS").as_deref() != Ok("1") || DONE.swap(true, Ordering::Relaxed) {
        return;
    }
    let image = IMAGE.load(Ordering::Relaxed);
    let mut items: Vec<(String, u32)> = ["zombieb", "sultan", "seashark", "buzzard", "shamal", "rhino"]
        .iter()
        .map(|m| ((*m).to_owned(), joaat(format!("vehiclespec_{m}_base_spec_item").as_bytes())))
        .collect();
    items.extend([("garage_01".to_owned(), 0xb614_395b), ("garage_03".to_owned(), 0xfb90_4456), ("holder_a".to_owned(), 0x29a5_f3a0), ("holder_b".to_owned(), 0x39a4_ca32), ("property".to_owned(), 0x6b73_f22b), ("house_sold".to_owned(), 0xba1c_a319), ("house_unsold".to_owned(), 0xcb30_8c9e)]);
    // Every house: its record, its two lists and its item info.
    for key in HOUSES {
        // SAFETY: the database is loaded 100 s in; reads.
        unsafe {
            let Some(r) = record(image, key) else { continue };
            let l1 = *((r + 0x18) as *const usize);
            let n1 = *((r + 0x10) as *const u32) as usize;
            let l2 = *((r + 0x28) as *const usize);
            let n2 = *((r + 0x20) as *const u32) as usize;
            let mut out = [0u64; 96];
            call(image + ITEM_INFO, &[u64::from(key), out.as_mut_ptr() as u64, 0]);
            tracing::info!("shop cats: house {key:08x} info {:x?} lists {n1} {n2}: A {} | B {}", &out[..8], peek(l1, (n1 * 0x20).min(0x80)), peek(l2, (n2 * 0x20).min(0x60)));
        }
    }
    // SAFETY: on a script thread inside a native call; database reads.
    unsafe {
        let me = call(ORIGINAL.load(Ordering::Acquire), &[]);
        let inventory = call(image + INVENTORY_ID_FROM_PED, &[me[0], me[1]])[0] as u32;
        if let Some(ps) = get_item(image, inventory, personal_storage()) {
            items.push(("personal_storage".to_owned(), ps.id));
        }
        for (name, key) in items {
            let mut out = [0u64; 96];
            let ok = call(image + ITEM_INFO, &[u64::from(key), out.as_mut_ptr() as u64, 0])[0] & 0xff;
            let cat = out[1] as u32;
            let list = |count_at: Addr, info_at: Addr| -> Vec<String> {
                let n = (call(image + count_at, &[u64::from(cat), 0])[0] as u32).min(24);
                (0..n)
                    .map(|i| {
                        let mut o = [0u32; 16];
                        call(image + info_at, &[u64::from(cat), u64::from(i), o.as_mut_ptr() as u64, 0]);
                        format!("{:08x}", o[0])
                    })
                    .collect()
            };
            let base = *((image + Addr(0xabb_9aa8)) as *const usize);
            let table = *((base + 0x18) as *const usize);
            let count = usize::from(*((base + 0x20) as *const u16));
            if let Some(entry) = (0..count).map(|i| table + i * 0x40).find(|e| *(*e as *const u32) == key) {
                let a = *((entry + 0x20) as *const usize);
                tracing::info!("shop cats: {name} entry {entry:#x}: at +0x20 {a:#x}: {}", peek(a, 0xa0));
                let list = *((a + 0x18) as *const usize);
                tracing::info!("shop cats: {name} list at +0x18 {list:#x}: {}", peek(list, 0x1c0));
            }
            tracing::info!("shop cats: {name} {key:#010x} ok {ok} category {cat:#010x} cells {:x?}; fits {:?}; has {:?}", &out[..5], list(FITS_SLOT_COUNT, FITS_SLOT_INFO), list(HAS_SLOT_COUNT, HAS_SLOT_INFO));
        }
    }
}

/// A house whose one way of being had takes no cash (run 55).
pub(crate) const HOUSE_DONOR: u32 = 0x01c6_75fb;

/// The item database's record of `key` (the entry's +0x20 pointer).
///
/// # Safety
/// The database is loaded (the player has an inventory).
unsafe fn record(image: usize, key: u32) -> Option<usize> {
    // SAFETY: by contract; the table's layout is phone-mod\FINDINGS.md's.
    unsafe {
        let base = *((image + Addr(0xabb_9aa8)) as *const usize);
        if base == 0 {
            return None;
        }
        let table = *((base + 0x18) as *const usize);
        let count = usize::from(*((base + 0x20) as *const u16));
        (0..count).map(|i| table + i * 0x40).find(|e| *(*e as *const u32) == key).map(|e| *((e + 0x20) as *const usize)).filter(|r| *r != 0)
    }
}

/// Our longer copy of the cost table, and the houses' own entries with the
/// donor house's.
static COSTS_AT: AtomicUsize = AtomicUsize::new(0);
static COSTS_LEN: AtomicUsize = AtomicUsize::new(0);
#[allow(clippy::type_complexity)]
static HOUSE_OWN: std::sync::Mutex<(Vec<[u8; 0x28]>, [u8; 0x28])> = std::sync::Mutex::new((Vec::new(), [0; 0x28]));

/// The price switch for a house, in our copy of the cost table: free gives
/// `key` the donor house's cost (which takes no cash, run 62); otherwise
/// its own entry is put back, where the title has one.
///
/// # Safety
/// On a script thread, after `lend_costs`.
unsafe fn house_price(key: u32, free: bool) {
    let (at, len) = (COSTS_AT.load(Ordering::Relaxed), COSTS_LEN.load(Ordering::Relaxed));
    if at == 0 || key == HOUSE_DONOR {
        return;
    }
    // SAFETY: our own leaked table, read by the title on this thread.
    let ours = unsafe { std::slice::from_raw_parts_mut(at as *mut [u8; 0x28], len) };
    let own = HOUSE_OWN.lock().unwrap_or_else(|e| e.into_inner());
    let Some(e) = ours.iter_mut().find(|e| e[..4] == key.to_le_bytes()) else { return };
    match (free, own.0.iter().find(|o| o[..4] == key.to_le_bytes())) {
        (false, Some(o)) => e[8..].copy_from_slice(&o[8..]),
        _ => e[8..].copy_from_slice(&own.1[8..]),
    }
}

/// A vehicle the title sells, whose costs the unsold ones borrow.
pub(crate) const VEHICLE_DONOR: u32 = 0x2077_09b7;

/// In memory only, once: every vehicle and house of the shop's list that
/// the title's cost table (the database's second table: 0x28-byte entries
/// sorted by item key, FUN_1420a0680) does not hold gets an entry there, a
/// copy of a sold vehicle's (the Sultan's) or a sold house's with its own
/// key. The table is replaced by a longer copy of ours; the title's own is
/// left as it was. True when entries were added.
///
/// # Safety
/// The database is loaded (the player has an inventory); on a script
/// thread, where the table is read.
pub(crate) unsafe fn lend_costs(image: usize) -> bool {
    static DONE: AtomicBool = AtomicBool::new(false);
    if DONE.swap(true, Ordering::Relaxed) {
        return false;
    }
    // SAFETY: by contract.
    unsafe {
        let base = *((image + Addr(0xabb_9aa8)) as *const usize);
        if base == 0 {
            return false;
        }
        let table = *((base + 0x30) as *const usize);
        let count = usize::from(*((base + 0x38) as *const u16));
        let old = std::slice::from_raw_parts(table as *const [u8; 0x28], count);
        let key_of = |e: &[u8; 0x28]| u32::from_le_bytes([e[0], e[1], e[2], e[3]]);
        let find = |k: u32| old.binary_search_by_key(&k, key_of).ok().map(|i| old[i]);
        let (Some(car), Some(house)) = (find(VEHICLE_DONOR), find(HOUSE_DONOR)) else {
            tracing::warn!("shop lend: the donors are not in the cost table");
            return false;
        };
        let mut all = old.to_vec();
        let mut added = 0;
        for e in menu::catalog() {
            // The mod's businesses and empire rows are no items of the title.
            if e.key != med::KEY && e.key != crate::shoprooms::dealer::KEY && !crate::shoprooms::rides::is_ours(e.key) && !crate::shoppets::is_ours(e.key) && !crate::shopentry::is_deed(e.key) && e.key != hangar::AIRFIELD && find(e.key).is_none() && !crate::business::is_business(e.key) && !crate::shopempire::is_ours(e.key) {
                let mut new = if HOUSES.contains(&e.key) { house } else { car };
                new[..4].copy_from_slice(&e.key.to_le_bytes());
                all.push(new);
                added += 1;
                if include_str!("vehicles.tsv").lines().any(|l| l.split_once('\t').and_then(|(k, _)| u32::from_str_radix(k.trim_start_matches("0x"), 16).ok()) == Some(e.key)) {
                    UNSOLD.lock().unwrap_or_else(|e| e.into_inner()).push(e.key);
                }
            }
        }
        // The second collection's homes (a test: LARP_SHOP_BUY=home:<hex>).
        for key in HOMES {
            if find(key).is_none() && !all.iter().any(|e| key_of(e) == key) {
                let mut new = house;
                new[..4].copy_from_slice(&key.to_le_bytes());
                all.push(new);
                added += 1;
            }
        }
        // Every other house costs what the donor house does (the three the
        // title refuses at their own price, runs 49 to 61).
        if all.len() > 0xffff {
            return false;
        }
        // The houses' own entries, for the price switch (`house_price`).
        *HOUSE_OWN.lock().unwrap_or_else(|e| e.into_inner()) = (old.iter().filter(|e| HOUSES.contains(&key_of(e))).copied().collect(), house);
        // currency_cash gets the mod's two costs (shopmoney.rs).
        crate::shopmoney::lend_cash(&mut all, car);
        all.sort_by_key(key_of);
        let n = all.len() as u16;
        let ours = Box::leak(all.into_boxed_slice());
        tracing::info!("shop lend: donor entries car {:x?} house {:x?}", car, house);
        // The longer table first (the old count still finds what it found),
        // then its length.
        *((base + 0x30) as *mut usize) = ours.as_ptr() as usize;
        *((base + 0x38) as *mut [u16; 2]) = [n, n];
        COSTS_AT.store(ours.as_ptr() as usize, Ordering::Relaxed);
        COSTS_LEN.store(ours.len(), Ordering::Relaxed);
        tracing::info!("shop lend: {added} items the title does not sell have a cost entry now (table of {count} -> {n}, in memory only)");
        true
    }
}

/// IS_THIS_MODEL_A_BOAT and the two beside it that say yes for a
/// helicopter and (taken to be) a plane.
const KIND_QUESTIONS: [Addr; 3] = [Addr(0x4a8_97e0), Addr(0x4a8_98a0), Addr(0x4a8_9900)];
static KIND_ORIGINALS: [AtomicUsize; 3] = [AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0)];
const KIND_HOOKS: [extern "win64" fn(*mut Context); 3] = [kind_0, kind_1, kind_2];

extern "win64" fn kind_0(c: *mut Context) {
    kind(0, c);
}
extern "win64" fn kind_1(c: *mut Context) {
    kind(1, c);
}
extern "win64" fn kind_2(c: *mut Context) {
    kind(2, c);
}

/// The question as the title answers it, but "no" while the phone is out
/// (its scripts read their UI events within the last 0.8 s).
fn kind(n: usize, context: *mut Context) {
    // SAFETY: the handler as it was, with the context it was given; the
    // result cell is the handler's to write.
    unsafe {
        let handler: extern "win64" fn(*mut Context) = std::mem::transmute(KIND_ORIGINALS[n].load(Ordering::Acquire));
        handler(context);
        let now = STARTED.get_or_init(Instant::now).elapsed().as_millis() as u64;
        let peeked = PHONE_PEEK.load(Ordering::Relaxed);
        if peeked != 0 && now < peeked + 800 {
            *(*context).results = 0;
        }
    }
}

/// `LARP_SHOP_ROOT=1`: once, 100 s in: where this save keeps the two
/// collections the shop adds to, and what a search from nothing finds.
fn root_probe(now: u64) {
    static DONE: AtomicBool = AtomicBool::new(false);
    if now < 100_000 || std::env::var("LARP_SHOP_ROOT").as_deref() != Ok("1") || DONE.swap(true, Ordering::Relaxed) {
        return;
    }
    let image = IMAGE.load(Ordering::Relaxed);
    // SAFETY: on a script thread inside a native call; reads.
    unsafe {
        let me = call(ORIGINAL.load(Ordering::Acquire), &[]);
        let inventory = call(image + INVENTORY_ID_FROM_PED, &[me[0], me[1]])[0] as u32;
        tracing::info!("shop root: inventory {inventory:#x}");
        for (name, guid) in [("personal_storage", personal_storage()), ("properties", properties())] {
            let mut at = guid;
            for level in 0..6 {
                let Some(i) = get_item(image, inventory, at) else {
                    tracing::info!("shop root: {name} up {level}: {at:x?} is not an item");
                    break;
                };
                tracing::info!("shop root: {name} up {level}: {:x?} id {:08x} slot {:08x} parent {:x?}", i.guid, i.id, i.slot, i.parent);
                at = i.parent;
            }
        }
        for start in [[0u32; 4], [0x8000_0000, 0, 0, 0]] {
            let top = children(image, inventory, start);
            tracing::info!("shop root: below {start:x?}: {} items", top.len());
            for i in top.iter().take(12) {
                let below = children(image, inventory, i.guid);
                tracing::info!("shop root:   {:x?} id {:08x} slot {:08x}, {} below", i.guid, i.id, i.slot, below.len());
                for j in below.iter().take(40) {
                    let n = children(image, inventory, j.guid).len();
                    tracing::info!("shop root:     {:x?} id {:08x} slot {:08x}, {n} below", j.guid, j.id, j.slot);
                }
            }
        }
    }
}

static PLACES: std::sync::Mutex<Option<([u32; 4], [u32; 4])>> = std::sync::Mutex::new(None);

/// This save's personal storage (vehicles) item.
pub(crate) fn personal_storage() -> [u32; 4] {
    places().0
}

/// This save's property collection item.
pub(crate) fn properties() -> [u32; 4] {
    places().1
}

/// Both collections: the city save's addresses when they are items, else
/// found by item id and slot from the top of the inventory (runs 70-71:
/// top 48c58e62 in slot a1212100; below it bad2e902 in 7802a00f, and
/// 87c367a9 in 54952067 with 9d966c16 in 55a21112 below that).
/// Looked for again on every call until found; on a script thread only.
fn places() -> ([u32; 4], [u32; 4]) {
    let mut guard = PLACES.lock().unwrap();
    if let Some(p) = *guard {
        return p;
    }
    let fallback = (PERSONAL_STORAGE_CITY, PROPERTIES_CITY);
    let image = IMAGE.load(Ordering::Relaxed);
    let handler = ORIGINAL.load(Ordering::Acquire);
    if image == 0 || handler == 0 {
        return fallback;
    }
    // SAFETY: called from the shop's ticks, inside a script's native call.
    unsafe {
        let me = call(handler, &[]);
        let inventory = call(image + INVENTORY_ID_FROM_PED, &[me[0], me[1]])[0] as u32;
        if get_item(image, inventory, PERSONAL_STORAGE_CITY).is_some() && get_item(image, inventory, PROPERTIES_CITY).is_some() {
            *guard = Some(fallback);
            return fallback;
        }
        let find = |parent: [u32; 4], id: u32, slot: u32| -> Option<[u32; 4]> {
            let mut key = [0u32; 16];
            key[..4].copy_from_slice(&parent);
            let mut out = [0u32; 64];
            let ok = call(image + GUID_FROM_ITEMID, &[u64::from(inventory), key.as_mut_ptr() as u64, u64::from(id), u64::from(slot), out.as_mut_ptr() as u64]);
            (ok[0] & 0xff != 0 && out[0] == 0x8000_0000).then(|| [out[0], out[1], out[2], out[3]])
        };
        let top = find([0; 4], 0x48c5_8e62, 0xa121_2100);
        let ps = top.and_then(|t| find(t, 0x87c3_67a9, 0x5495_2067)).and_then(|m| find(m, 0x9d96_6c16, 0x55a2_1112));
        let pr = top.and_then(|t| find(t, 0xbad2_e902, 0x7802_a00f));
        static SAID: AtomicBool = AtomicBool::new(false);
        match (ps, pr) {
            (Some(a), Some(b)) => {
                tracing::info!("shop places: found by item id: personal storage {a:x?}, properties {b:x?}");
                *guard = Some((a, b));
                (a, b)
            }
            _ => {
                if !SAID.swap(true, Ordering::Relaxed) {
                    tracing::warn!("shop places: not found yet: top {top:x?}, personal storage {ps:x?}, properties {pr:x?}");
                }
                fallback
            }
        }
    }
}

/// FUN_142ec3ca0(key, mask*, result): whether item `key` has the unlock
/// bits in `mask`; the add processor asks it with mask 8 and drops the
/// request on "no" (which houses and vehicles pass depends on the save).
const UNLOCK_GATE: Addr = Addr(0x2ec_3ca0);
static UNLOCK_GATE_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
/// When the shop last built an add request (ms since start, +1), 0 never.
static ADD_SENT: AtomicU64 = AtomicU64::new(0);

/// The title's answer, but "yes" for 3 s after the shop sent an add.
extern "win64" fn unlock_gate(key: u32, mask: *const u8, result: usize) -> u8 {
    // SAFETY: the function as it was, with its own arguments.
    let answer = unsafe {
        let original: extern "win64" fn(u32, *const u8, usize) -> u8 = std::mem::transmute(UNLOCK_GATE_ORIGINAL.load(Ordering::Acquire));
        original(key, mask, result)
    };
    let sent = ADD_SENT.load(Ordering::Relaxed);
    let now = STARTED.get_or_init(Instant::now).elapsed().as_millis() as u64;
    if sent != 0 && now < sent + 3000 {
        static SAID: AtomicU64 = AtomicU64::new(0);
        if answer == 0 && SAID.fetch_add(1, Ordering::Relaxed) < 40 {
            // SAFETY: the caller's mask byte.
            tracing::info!("shop gate: item {key:08x} mask {:#x}: the title says no; passed for the shop's add", unsafe { *mask });
        }
        return 1;
    }
    answer
}

/// FUN_140b9bb40(op, result, allow_full): whether the destination slot of
/// one inventory operation has room; refusal code 0x18f226cb.
const ROOM_CHECK: Addr = Addr(0xb9_bb40);
static ROOM_CHECK_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
/// The item whose add may over-fill its slot (no slot had room), 0 none.
static OVERFILL: AtomicU32 = AtomicU32::new(0);

/// The slot of personal storage the bought vehicle `key` is added to: the
/// first of its slots with room (run 79: on a save whose first vehicle
/// slot is taken the title refuses the add with 0x18f226cb). With none,
/// the first vehicle slot, and the room check lets this one item in.
pub(crate) fn storage_slot(key: u32) -> u32 {
    let image = IMAGE.load(Ordering::Relaxed);
    let parent = personal_storage();
    OVERFILL.store(0, Ordering::Relaxed);
    // SAFETY: called while a purchase starts, inside a script's native call; reads.
    unsafe {
        let me = call(ORIGINAL.load(Ordering::Acquire), &[]);
        let inventory = call(image + INVENTORY_ID_FROM_PED, &[me[0], me[1]])[0] as u32;
        let Some(storage) = get_item(image, inventory, parent) else { return SLOT_VEHICLE_0 };
        let below = children(image, inventory, parent);
        // The slot list natives answer nothing for this item (run 80), so
        // room is judged by what is there: one vehicle per slot.
        let _ = storage;
        let pick = VEHICLE_SLOTS[..2].iter().copied().find(|s| !below.iter().any(|c| c.slot == *s));
        if pick != Some(SLOT_VEHICLE_0) {
            tracing::info!("shop slot: personal storage's first vehicle slot is taken; picked {pick:x?}");
        }
        pick.unwrap_or_else(|| {
            OVERFILL.store(key, Ordering::Relaxed);
            SLOT_VEHICLE_0
        })
    }
}

/// The title's room check, but "room" for the one item the shop is adding
/// when no slot had room (within 3 s of the add being built).
extern "win64" fn room_check(op: usize, result: usize, allow_full: u8) -> u8 {
    let key = OVERFILL.load(Ordering::Relaxed);
    let sent = ADD_SENT.load(Ordering::Relaxed);
    let now = STARTED.get_or_init(Instant::now).elapsed().as_millis() as u64;
    // SAFETY: the operation the title passed: +0x20 count change, +0x38 item id.
    if key != 0 && sent != 0 && now < sent + 3000 && unsafe { *((op + 0x38) as *const u32) == key && *((op + 0x20) as *const i64) > 0 } {
        tracing::info!("shop slot: no slot had room; item {key:08x} is let in");
        return 1;
    }
    // SAFETY: the function as it was, with its own arguments.
    unsafe {
        let original: extern "win64" fn(usize, usize, u8) -> u8 = std::mem::transmute(ROOM_CHECK_ORIGINAL.load(Ordering::Acquire));
        original(op, result, allow_full)
    }
}

/// `LARP_SHOP_UNLOCK=1`: 100 s and 170 s in: each house's unlock answers
/// (in the table, bit 8, unlocked, visible, new, lootable) and whether it
/// is owned.
fn unlock_probe(now: u64) {
    static DONE: AtomicU32 = AtomicU32::new(0);
    let due = match DONE.load(Ordering::Relaxed) {
        0 => 100_000,
        1 => 170_000,
        _ => return,
    };
    if now < due || std::env::var("LARP_SHOP_UNLOCK").as_deref() != Ok("1") {
        return;
    }
    let pass = DONE.fetch_add(1, Ordering::Relaxed);
    let image = IMAGE.load(Ordering::Relaxed);
    // SAFETY: on a script thread inside a native call; reads.
    unsafe {
        let me = call(ORIGINAL.load(Ordering::Acquire), &[]);
        let inventory = call(image + INVENTORY_ID_FROM_PED, &[me[0], me[1]])[0] as u32;
        let owned: Vec<u32> = children(image, inventory, properties()).iter().map(|c| c.id).collect();
        for key in HOUSES {
            let ask = |rva: Addr| call(image + rva, &[u64::from(key), 0])[0] & 0xff;
            tracing::info!(
                "shop unlock {pass}: house {key:08x} owned {} table {} bit8 {} unlocked {} visible {} new {} lootable {}",
                u8::from(owned.contains(&key)), ask(Addr(0x44c_b8d0)), ask(Addr(0x44c_b810)), ask(Addr(0x44c_b870)), ask(Addr(0x44c_b930)), ask(Addr(0x44c_b7b0)), ask(Addr(0x44c_b750))
            );
        }
    }
}

#[cfg(test)]
mod purchase_tests {
    use super::*;

    #[test]
    fn each_garage_has_its_own_price_and_preserves_its_default() {
        use crate::shopconfig::{TABLE, parse};
        // Every one of the original 30 properties belongs to one price list.
        for key in HOUSES {
            let entries = HOME_PRICES.iter().chain(GARAGE_PRICES.iter()).filter(|p| p.0 == key);
            assert_eq!(entries.count(), 1, "property {key:08x}");
        }
        for (key, setting) in GARAGE_PRICES {
            assert!(key == hangar::AIRFIELD || HOUSES.contains(&key));
            assert_eq!(GARAGE_PRICES.iter().filter(|p| p.1 == setting).count(), 1);
            assert_eq!(TABLE[setting as usize].section, "garages");
        }
        // These 13 used the game's own cash prices before INI support.
        let native = [
            (0x1d28_5cdb, "garage_04", 30_000),
            (0x1d29_20c4, "bonita_court_garage", 42_500),
            (0x2579_7657, "atlantic_court_garage", 50_000),
            (0x3a65_e599, "paradise_garage", 5_300),
            (0x3ce7_6600, "mitchel_auto_center", 5_000),
            (0x4035_403b, "vela_rota_drive_garage", 30_000),
            (0x4b6d_c92f, "store_n_bolt", 21_000),
            (0x54b8_0379, "mcclane_garage", 4_400),
            (0x6b73_f22b, "port_gellhorn_station_garage", 5_000),
            (0x7223_969a, "wyatt_motors", 27_000),
            (0x846a_e545, "garage_24", 9_500),
            (0xba1c_a319, "domestic_timbers_garage", 5_700),
            (0xd113_02f8, "7th_avenue_garage", 15_000),
        ];
        for (key, name, price) in native {
            assert_eq!(home_price(key), Some(price), "{name}");
            let setting = GARAGE_PRICES.iter().find(|p| p.0 == key).unwrap().1;
            let r = parse(&format!("[garages]\n{name} = 0\n"));
            assert!(r.faults.is_empty(), "{:?}", r.faults);
            assert_eq!(r.values[setting as usize], 0.0, "{name}");
            let r = parse(&format!("{name} = 23456\n"));
            assert!(r.faults.is_empty(), "{:?}", r.faults);
            assert_eq!(r.values[setting as usize], 23_456.0, "{name}");
        }
    }

    #[test]
    fn garage_capacity_ignores_ambient_spaces_and_duplicate_slot_ids() {
        let g = Item { guid: [0; 4], id: GARAGES[1].0, parent: [0; 4], slot: 0x48c2_6615, count: 1 };
        assert_eq!(player_bays(0xbbaa_729f, &g), None);
        assert_eq!(player_bays(0x8d67_a626, &g), Some(2));
        assert_eq!(available_slot(g.id, &[]), Some(VEHICLE_SLOTS[0]));
        assert_eq!(available_slot(g.id, &[VEHICLE_SLOTS[0]]), Some(VEHICLE_SLOTS[1]));
        assert_eq!(available_slot(g.id, &[VEHICLE_SLOTS[0]; 2]), None);
        assert_eq!(available_slot(GARAGES[0].0, &[VEHICLE_SLOTS[0]; 4]), None);
    }

    fn parking_test_garage(property: u32, bays: usize, taken: Vec<u32>) -> GarageOccupancy {
        let garage = Item { guid: [property; 4], id: GARAGES[bays - 1].0, parent: [0; 4], slot: joaat(b"slotid_garage"), count: 1 };
        GarageOccupancy { garage, property, taken }
    }

    #[test]
    fn stock_vehicle_stored_elsewhere_keeps_its_reserved_bay() {
        // An Atlantic Court child has a Port Gellhorn parking record.
        // Port Gellhorn is visited first and looks empty until the full scan.
        let slot = VEHICLE_SLOTS[0];
        let mut garages = [
            parking_test_garage(1, 1, vec![]),
            parking_test_garage(2, 1, vec![slot; 4]),
            parking_test_garage(3, 2, vec![]),
        ];
        let car = Item { guid: [1; 4], id: 0x31cd_4faf, parent: garages[1].garage.guid, slot, count: 1 };
        let mut data = purchase_data(1, slot, 123, 1);
        data[2] = 0x414b_d282_0000_0000;
        data[4] = 0x20_68a6_655d;
        data[5] |= 4685 << 32;
        let claim = remote_bay(2, car, &data).unwrap();
        assert_eq!(claim, (1, slot));
        reserve_bays(&mut garages, &[claim]);
        assert_eq!(garages[0].available(), None);
        assert_eq!(garages[1].taken, vec![slot; 4]);
        assert_eq!(garages.iter().find_map(GarageOccupancy::available), Some(([3; 4], slot, 3)));
    }

    #[test]
    fn local_active_or_invalid_records_do_not_reserve_another_bay() {
        let slot = VEHICLE_SLOTS[0];
        let car = Item { guid: [1; 4], id: 1, parent: [2; 4], slot, count: 1 };
        let data = purchase_data(1, slot, 123, 1);
        assert_eq!(remote_bay(1, car, &data), None);
        assert_eq!(remote_bay(2, car, &data), Some((1, slot)));
        assert_eq!(remote_bay(2, Item { count: 2, ..car }, &data), None);
        for (field, value) in [(0, 0), (1, 0), (2, 0), (4, 0x860 << 32), (4, 0), (5, 0)] {
            let mut invalid = data;
            invalid[field] = value;
            assert_eq!(remote_bay(2, car, &invalid), None);
        }
    }

    #[test]
    fn reservations_do_not_multiply_or_reduce_unrelated_capacity() {
        let [a, b, c] = VEHICLE_SLOTS;
        let mut garages = [parking_test_garage(1, 2, vec![a]), parking_test_garage(1, 2, vec![])];
        reserve_bays(&mut garages, &[(1, a), (1, a), (1, c), (2, b)]);
        assert_eq!(garages[0].available(), Some(([1; 4], b, 1)));
        reserve_bays(&mut garages, &[(1, b), (1, b)]);
        assert_eq!(garages[0].available(), None);
        assert!(garages[1].taken.is_empty());
    }

    #[test]
    fn new_car_has_only_its_own_parking_data() {
        let data = purchase_data(0x1234_5678_9abc_def0, 0x2255_fa35, 0xbeef_0011, 0x8239_8b06);
        assert_eq!(data, [
            0x1234_5678_9abc_def0, 0x2255_fa35_0000_0000, 0xe53e_e984_0000_0000,
            0, 0x60_0000_0000, 0x8239_8b06, 0x1_0000_0000, 0, 0, 0, 0, 0, 0, 0,
        ]);
    }
}
