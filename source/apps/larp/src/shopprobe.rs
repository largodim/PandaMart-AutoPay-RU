//! Test probes for the merged shop (merge engineer, 2026-12-11). Each one
//! runs only with its own switch (and LARP_SHOP=1); none changes the build's
//! behaviour otherwise. Times as `shopgoto::moment` (`w<s>`: after the world
//! began).
//! - `LARP_MONEY_PROBE=<t>`: the cash census (every account: its item, where
//!   it hangs, its stacks) and test requests on currency_cash, each with its
//!   end state, refusal code and the stacks it changed: charges paid by an
//!   edited stack, by none (the title's own payer choice), income into the
//!   edited account, a move of part of an edited stack, a mixed payer list.
//! - `LARP_SAVE_WATCH=1`: the title's save-operation queue (FUN_141bfa970's
//!   ring at title+0x78ccca0, its count at +0x78ccd68, the operation slots at
//!   +0x78b26c0 ..) logged whenever it changes.
//! - `LARP_SAVE_QUEUE=<op>@<t>|...`: _QUEUE_SAVEGAME_OPERATION(op) (handler
//!   0x3e8eb30) then; _GET_STATUS_OF_SAVEGAME_OPERATION(op) logged 15 s.
//! - `LARP_TEST_SURRENDER=<t>`: hands up (TASK_HANDS_UP) then, cuffs
//!   (CUFF_PED) 20 s later; the arrest natives logged each second for 40 s.
//! - `LARP_TEST_CAR=<find t>,<move t>`: a vehicle near the player found at
//!   the first time (his last one, else the closest within 40 m), put 3 m
//!   east of him at the second; getting into a vehicle watched for 30 s.
//! - `LARP_TEST_CUFF=<t>`: CUFF_PED on the player (an arrest the empire sees).
//! - `LARP_MONEY_TEST=charge:<n>@<t>|income:<n>@<t>`: the money route itself
//!   (shopmoney::start), its outcome logged.
//! - `LARP_TEST_RACE=<t>,<ms>,<business A>,<business B>`: business A asked for
//!   at t; when the title queues its next save after that, business B is
//!   asked for <ms> later (a purchase made while the save is under way).

use crate::modaddr::Addr;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

use crate::shop::{Item, call};
use crate::shopmoney::money;

const INVENTORY_ID_FROM_PED: Addr = Addr(0x3e8_a2d0);
const GET_ENTITY_COORDS: Addr = Addr(0x3c0_9d00);
const SET_ENTITY_COORDS: Addr = Addr(0x3c1_3760);
const ITEM_INFO: Addr = Addr(0x3e8_cf10);
const COUNT_WITH_ITEMID: Addr = Addr(0x3e8_a820);
const QUEUE_SAVE: Addr = Addr(0x3e8_eb30);
const SAVE_STATUS: Addr = Addr(0x3e8_7d00);
const TASK_HANDS_UP: Addr = Addr(0x44c_6a30);
const CUFF_PED: Addr = Addr(0x44b_d9e0);
const IS_PLAYER_BEING_ARRESTED: Addr = Addr(0x3e8_bb00);
const IS_PED_BEING_ARRESTED: Addr = Addr(0x44c_0500);
const IS_PED_CUFFED: Addr = Addr(0x44c_05e0);
const GET_WANTED: Addr = Addr(0x3e8_85a0);
const LAST_VEHICLE: Addr = Addr(0x450_1530);
const ON_GROUND: Addr = Addr(0x4a9_4020);
const GETTING_IN: Addr = Addr(0x4bf_5b70);
const IN_ANY_VEHICLE: Addr = Addr(0x4bf_5e90);
/// The save-operation queue [D: all04/all05].
const RING: Addr = Addr(0x78c_cca0);
const RING_COUNT: Addr = Addr(0x78c_cd68);
const RING_INDEX: Addr = Addr(0x78c_cd60);
const SLOTS: [Addr; 4] = [Addr(0x78b_26c0), Addr(0x78b_26e0), Addr(0x78b_2730), Addr(0x78b_2748)];
const SLOT_POINTERS: [Addr; 2] = [Addr(0x78b_2680), Addr(0x78b_2688)];

#[cfg(target_os = "linux")]
use larp_loader::win::{GetCurrentProcess, ReadProcessMemory};
#[cfg(windows)]
unsafe extern "system" {
    fn GetCurrentProcess() -> isize;
    fn ReadProcessMemory(process: isize, at: usize, to: *mut u8, len: usize, read: *mut usize) -> i32;
}

fn read_u64(at: usize) -> Option<u64> {
    if at < 0x1_0000 || at >> 47 != 0 {
        return None;
    }
    let mut b = [0u8; 8];
    let mut got = 0usize;
    // SAFETY: writes at most 8 bytes into `b`; fails, not faults.
    let ok = unsafe { ReadProcessMemory(GetCurrentProcess(), at, b.as_mut_ptr(), 8, &mut got) };
    (ok != 0 && got == 8).then(|| u64::from_le_bytes(b))
}

fn read_u32(at: usize) -> Option<u32> {
    read_u64(at).map(|v| v as u32)
}

fn switch(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.trim().is_empty())
}

#[derive(Default)]
struct State {
    started: bool,
    money_at: Option<u64>,
    money_step: usize,
    money_wait: Option<(u64, u64, Vec<(Item, u32)>, String)>,
    save_queue: Vec<(i64, u64, bool)>,
    status_watch: Vec<(i64, u64)>,
    surrender_at: Option<u64>,
    surrender_log: Option<u64>,
    surrender_next: u64,
    cuffed: bool,
    car_at: Option<u64>,
    car_find: Option<u64>,
    car: Option<[u64; 2]>,
    car_watch: Option<u64>,
    cuff_at: Option<u64>,
    race: Option<(u64, u64, String, String)>,
    race_step: u8,
    race_ring: i32,
    race_queued: Option<u64>,
    /// LARP_TEST_RACE_EXIT=1: the process ends 1 s after the first save
    /// committed after B (no later save: the next run loads that one).
    race_exit: bool,
    /// LARP_BAG_PROBE=<t>: the carry limits and slots of the drug items
    /// (read only).
    bag_at: Option<u64>,
    /// LARP_BAG_TEST=<t>: drug items added to and removed from the bag by
    /// the game's own requests: (step, request out, its label, next at).
    bag_test: Option<u64>,
    bag_step: usize,
    bag_req: Option<(u64, String, u64)>,
    /// LARP_BAG_PLACE=<t>: the drugs' fit slots, the containers in the
    /// inventory that have such a slot, then an add into one by name, removes.
    place_at: Option<u64>,
    /// LARP_MONEY_CENSUS=<t>|<t>...: every account's stacks and sum (read only).
    census_at: Vec<u64>,
    /// LARP_BAG_KEEP=1: the placement test adds only (the items stay).
    bag_keep: bool,
    /// LARP_BAG_LOG=<t>|...: where the drug items are, at those moments.
    bag_log: Vec<u64>,
    /// LARP_BAG_GIVE=<t>: a Stash Bag given where the game keeps it, then
    /// drugs added to the game's default place (into the bag).
    give_at: Option<u64>,
    give_step: usize,
    give_req: Option<(u64, String, u64)>,
    character: Option<[u32; 4]>,
    place_step: usize,
    place_to: Option<([u32; 4], u32)>,
    place_req: Option<(u64, String, u64)>,
    race_writes: u64,
    race_exit_at: Option<u64>,
    car_seen: (bool, bool),
    /// LARP_MONEY_TEST: (moment, ask, ticket once asked).
    money_tests: Vec<(u64, crate::shopmoney::Ask, Option<u64>)>,
    watch: bool,
    watch_last: String,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
static OFF: AtomicBool = AtomicBool::new(false);
static NEXT_MS: AtomicU64 = AtomicU64::new(0);
static STARTED: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

/// On every call of the shop's hook (cheap without a switch).
pub(crate) fn tick(image: usize, handler: usize) {
    if OFF.load(Ordering::Relaxed) || image == 0 || handler == 0 {
        return;
    }
    let now = STARTED.get_or_init(Instant::now).elapsed().as_millis() as u64;
    if now < NEXT_MS.load(Ordering::Relaxed) {
        return;
    }
    let Ok(mut guard) = STATE.try_lock() else { return };
    let s = guard.get_or_insert_with(|| {
        let money_at = switch("LARP_MONEY_PROBE").and_then(|v| crate::shopgoto::moment(&v));
        let save_queue = switch("LARP_SAVE_QUEUE").map_or_else(Vec::new, |v| {
            v.split('|').filter_map(|t| {
                let (op, at) = t.split_once('@')?;
                Some((op.trim().parse().ok()?, crate::shopgoto::moment(at)?, false))
            }).collect()
        });
        let surrender_at = switch("LARP_TEST_SURRENDER").and_then(|v| crate::shopgoto::moment(&v));
        let car = switch("LARP_TEST_CAR");
        let car_find = car.as_deref().and_then(|v| crate::shopgoto::moment(v.split(',').next()?));
        let car_at = car.as_deref().and_then(|v| crate::shopgoto::moment(v.split(',').nth(1)?));
        let cuff_at = switch("LARP_TEST_CUFF").and_then(|v| crate::shopgoto::moment(&v));
        let race = switch("LARP_TEST_RACE").and_then(|v| {
            let w: Vec<&str> = v.split(',').map(str::trim).collect();
            Some((crate::shopgoto::moment(w.first()?)?, w.get(1)?.parse().ok()?, (*w.get(2)?).to_owned(), (*w.get(3)?).to_owned()))
        });
        let watch = switch("LARP_SAVE_WATCH").is_some_and(|v| v == "1") || race.is_some();
        // `charge:<n>@<t>|income:<n>@<t>`: the money route itself, as a
        // purchase or a sale would use it.
        let money_tests = switch("LARP_MONEY_TEST").map_or_else(Vec::new, |v| {
            v.split('|')
                .filter_map(|x| {
                    let (what, at) = x.trim().split_once('@')?;
                    let (kind, n) = what.split_once(':')?;
                    let n: u32 = n.trim().parse().ok()?;
                    let ask = match kind.trim() {
                        "charge" => crate::shopmoney::Ask::Charge(n),
                        "income" => crate::shopmoney::Ask::Income(n),
                        _ => return None,
                    };
                    Some((crate::shopgoto::moment(at)?, ask, None))
                })
                .collect()
        });
        let race_exit = switch("LARP_TEST_RACE_EXIT").is_some_and(|v| v == "1");
        let bag_at = switch("LARP_BAG_PROBE").and_then(|v| crate::shopgoto::moment(&v));
        let bag_test = switch("LARP_BAG_TEST").and_then(|v| crate::shopgoto::moment(&v));
        let place_at = switch("LARP_BAG_PLACE").and_then(|v| crate::shopgoto::moment(&v));
        let bag_keep = switch("LARP_BAG_KEEP").is_some_and(|v| v == "1");
        let bag_log: Vec<u64> = switch("LARP_BAG_LOG").map_or_else(Vec::new, |v| v.split('|').filter_map(crate::shopgoto::moment).collect());
        let give_at = switch("LARP_BAG_GIVE").and_then(|v| crate::shopgoto::moment(&v));
        let census_at: Vec<u64> = switch("LARP_MONEY_CENSUS").map_or_else(Vec::new, |v| v.split('|').filter_map(crate::shopgoto::moment).collect());
        State { money_at, save_queue, surrender_at, car_at, car_find, cuff_at, race, watch, money_tests, race_exit, bag_at, bag_test, place_at, census_at, bag_keep, bag_log, give_at, ..State::default() }
    });
    if !s.started {
        s.started = true;
        if s.money_at.is_none() && s.save_queue.is_empty() && s.surrender_at.is_none() && s.car_at.is_none() && s.cuff_at.is_none() && s.money_tests.is_empty() && s.bag_at.is_none() && s.bag_test.is_none() && s.place_at.is_none() && s.census_at.is_empty() && s.bag_log.is_empty() && s.give_at.is_none() && !s.watch {
            OFF.store(true, Ordering::Relaxed);
            return;
        }
        tracing::info!("probe: on (money {:?}, save queue {:?}, surrender {:?}, car {:?}, save watch {})", s.money_at, s.save_queue, s.surrender_at, s.car_at, s.watch);
    }
    // SAFETY: on the hook's script thread inside a native call; each probe
    // is this build's (the shop's modules checked the build).
    let fast = unsafe { step(image, handler, s, now) };
    NEXT_MS.store(now + if fast { 0 } else { 20 }, Ordering::Relaxed);
}

/// # Safety
/// As `call`.
unsafe fn step(image: usize, handler: usize, s: &mut State, now: u64) -> bool {
    if s.watch {
        save_watch(image, s, now);
    }
    // SAFETY: by contract, throughout.
    unsafe {
        let me = call(handler, &[]);
        let me = [me[0], me[1]];
        if me == [0, 0] {
            return false;
        }
        let inventory = call(image + INVENTORY_ID_FROM_PED, &[me[0], me[1]])[0] as u32;
        for q in s.save_queue.iter_mut().filter(|q| !q.2 && crate::shopgoto::due(q.1, now)) {
            q.2 = true;
            let r = call(image + QUEUE_SAVE, &[q.0 as u32 as u64])[0] & 0xff;
            tracing::info!("probe save: _QUEUE_SAVEGAME_OPERATION({}) -> {r}", q.0);
            s.status_watch.push((q.0, now + 15_000));
        }
        s.status_watch.retain(|w| now < w.1);
        if !s.status_watch.is_empty() && now % 500 < 25 {
            let st: Vec<String> = s.status_watch.iter().map(|w| format!("op {} status {}", w.0, call(image + SAVE_STATUS, &[w.0 as u32 as u64])[0] as i32)).collect();
            tracing::info!("probe save: {}", st.join(", "));
        }
        if let Some(at) = s.surrender_at.filter(|t| crate::shopgoto::due(*t, now)) {
            s.surrender_at = None;
            call(image + TASK_HANDS_UP, &[me[0], me[1], 30_000, 0, 0, 0xffff_ffff, 0]);
            tracing::info!("probe arrest: hands up (TASK_HANDS_UP 30 s) at {} s; wanted {}", at / 1000, call(image + GET_WANTED, &[me[0], me[1]])[0] as i32);
            s.surrender_log = Some(now);
        }
        if let Some(t0) = s.surrender_log {
            let dt = now - t0;
            if dt > 40_000 {
                s.surrender_log = None;
            } else if now >= s.surrender_next {
                s.surrender_next = now + 1000;
                if dt >= 20_000 && !s.cuffed {
                    s.cuffed = true;
                    call(image + CUFF_PED, &[me[0], me[1]]);
                    tracing::info!("probe arrest: CUFF_PED on the player");
                }
                tracing::info!(
                    "probe arrest: {} s: being arrested {}, ped being arrested {}, cuffed {}, wanted {}",
                    dt / 1000,
                    call(image + IS_PLAYER_BEING_ARRESTED, &[me[0], me[1], 1])[0] & 0xff,
                    call(image + IS_PED_BEING_ARRESTED, &[me[0], me[1]])[0] & 0xff,
                    call(image + IS_PED_CUFFED, &[me[0], me[1]])[0] & 0xff,
                    call(image + GET_WANTED, &[me[0], me[1]])[0] as i32
                );
            }
        }
        if s.car_find.is_some_and(|t| crate::shopgoto::due(t, now)) {
            s.car_find = None;
            let r = call(image + GET_ENTITY_COORDS, &[me[0], me[1], 1]);
            let last = call(image + LAST_VEHICLE, &[]);
            let mut found = (last[0] != 0 || last[1] != 0).then_some(([last[0], last[1]], "his last vehicle".to_owned()));
            // The nearest one of the vehicle pool, not GET_CLOSEST_VEHICLE
            // (runs 554 and 665: the title crashed inside it, image+0x4aad563).
            if found.is_none() {
                let pos = [f32::from_bits(r[0] as u32), f32::from_bits((r[0] >> 32) as u32), f32::from_bits(r[1] as u32)];
                let mut near = crate::shoprooms::vehicles_near(image, pos, 40.0);
                near.sort_by(|a, b| {
                    let d = |p: [f32; 3]| (p[0] - pos[0]).powi(2) + (p[1] - pos[1]).powi(2);
                    d(a.1).total_cmp(&d(b.1))
                });
                if let Some((model, at, entry)) = near.into_iter().find(|v| ((v.1[0] - pos[0]).powi(2) + (v.1[1] - pos[1]).powi(2)).sqrt() > 1.5) {
                    let h = crate::shoprooms::entity_handle(image, entry);
                    tracing::info!("probe car: the nearest in the vehicle pool: model {model:#x} at ({:.1} {:.1} {:.1})", at[0], at[1], at[2]);
                    if h != [0; 2] {
                        found = Some((h, "the nearest of the vehicle pool".to_owned()));
                    }
                }
            }
            match found {
                Some((v, how)) => {
                    tracing::info!("probe car: {how}: {:#x}:{:#x}", v[0], v[1]);
                    s.car = Some(v);
                }
                None => tracing::warn!("probe car: no vehicle found near the player"),
            }
        }
        if let (true, Some(v)) = (s.car_at.is_some_and(|t| crate::shopgoto::due(t, now)), s.car) {
            s.car_at = None;
            let r = call(image + GET_ENTITY_COORDS, &[me[0], me[1], 1]);
            let (x, y, z) = (f32::from_bits(r[0] as u32), f32::from_bits((r[0] >> 32) as u32), f32::from_bits(r[1] as u32));
            let to = [u64::from((x + 3.0).to_bits()) | u64::from(y.to_bits()) << 32, u64::from((z + 0.3).to_bits())];
            call(image + SET_ENTITY_COORDS, &[v[0], v[1], to[0], to[1], 0, 0, 0, 0, 0]);
            call(image + ON_GROUND, &[v[0], v[1], 0, 0, 0]);
            tracing::info!("probe car: vehicle {:#x}:{:#x} put 3 m east of the player ({x:.2} {y:.2} {z:.2})", v[0], v[1]);
            s.car_watch = Some(now + 30_000);
        }
        if s.cuff_at.is_some_and(|t| crate::shopgoto::due(t, now)) {
            s.cuff_at = None;
            call(image + CUFF_PED, &[me[0], me[1]]);
            tracing::info!("probe arrest: CUFF_PED on the player (LARP_TEST_CUFF); cuffed {}", call(image + IS_PED_CUFFED, &[me[0], me[1]])[0] & 0xff);
        }
        if let Some((at, delay, a, b)) = s.race.clone() {
            let ring = read_u32(image + RING_COUNT).map_or(0, |v| v as i32);
            match s.race_step {
                0 if crate::shopgoto::due(at, now) => {
                    if let Some(x) = crate::business::named(&a) {
                        tracing::info!("probe race: A: {} asked for", x.name);
                        larp_hle::settings::shop::set_free(false);
                        larp_hle::settings::shop::ask(x.key);
                    }
                    s.race_step = 1;
                    s.race_ring = ring;
                }
                1 => {
                    if ring > 0 && s.race_ring == 0 {
                        tracing::info!("probe race: the title queued a save (ring {ring}); B in {delay} ms");
                        s.race_queued = Some(now + delay);
                        s.race_step = 2;
                    }
                    s.race_ring = ring;
                }
                2 if s.race_queued.is_some_and(|t| now >= t) => {
                    if let Some(x) = crate::business::named(&b) {
                        tracing::info!("probe race: B: {} asked for (the save queued {delay} ms ago; ring {ring})", x.name);
                        larp_hle::settings::shop::ask(x.key);
                    }
                    s.race_step = 3;
                    s.race_writes = crate::modsave::writes();
                }
                3 if s.race_exit && s.race_exit_at.is_none() && crate::modsave::writes() > s.race_writes => {
                    tracing::info!("probe race: the save in flight when B was bought is committed; the process ends in 1 s (LARP_TEST_RACE_EXIT)");
                    s.race_exit_at = Some(now + 1000);
                }
                3 if s.race_exit_at.is_some_and(|t| now >= t) => {
                    tracing::info!("probe race: ending the process now (LARP_TEST_RACE_EXIT)");
                    std::process::exit(0);
                }
                _ => {}
            }
        }
        if let Some(until) = s.car_watch {
            if now > until {
                s.car_watch = None;
            } else {
                let seen = (call(image + GETTING_IN, &[me[0], me[1]])[0] & 0xff != 0, call(image + IN_ANY_VEHICLE, &[me[0], me[1], 0, 0, 0])[0] & 0xff != 0);
                if seen != s.car_seen {
                    s.car_seen = seen;
                    tracing::info!("probe car: getting into a vehicle {}, in a vehicle {}", seen.0, seen.1);
                }
            }
        }
        if s.bag_test.is_some_and(|t| crate::shopgoto::due(t, now)) && crate::shopmoney::inventory_ready(image, inventory) {
            bag_test(image, inventory, s, now);
        }
        if s.give_at.is_some_and(|t| crate::shopgoto::due(t, now)) && crate::shopmoney::inventory_ready(image, inventory) {
            bag_give(image, inventory, s, now);
        }
        if s.bag_log.first().is_some_and(|t| crate::shopgoto::due(*t, now)) && crate::shopmoney::inventory_ready(image, inventory) {
            s.bag_log.remove(0);
            let where_: Vec<String> = bag_items(image, inventory).iter().map(|(i, p)| format!("{:08x} x{} in {:08x}:{:08x} (item {p:08x}) slot {:08x}", i.id, i.count, i.parent[2], i.parent[3], i.slot)).collect();
            tracing::info!("probe bag log: drug stacks {where_:?}");
            // Where each Stash Bag sits: its container's kind and name, and
            // that container's own place (what is d9f82267? run 133).
            for (bag, _) in bag_items(image, inventory).iter().filter(|x| x.0.id == crate::shopmoney::STASH_BAG) {
                let mut chain = Vec::new();
                let mut at = bag.parent;
                for _ in 0..4 {
                    let Some(p) = crate::shop::get_item(image, inventory, at) else { break };
                    chain.push(format!("{:08x} {:?} ({:08x}:{:08x}, slot {:08x})", p.id, crate::shopnames::item_name(image, p.id).0, p.guid[2], p.guid[3], p.slot));
                    at = p.parent;
                }
                tracing::info!("probe bag log: the Stash Bag {:08x}:{:08x} (slot {:08x}) is in {chain:?}", bag.guid[2], bag.guid[3], bag.slot);
            }
            // The whole tree, garages included (it logs what it finds).
            let _ = crate::shopbag::stash_bags(image, inventory);
        }
        if s.census_at.first().is_some_and(|t| crate::shopgoto::due(*t, now)) && crate::shopmoney::inventory_ready(image, inventory) {
            s.census_at.remove(0);
            let all = census(image, inventory);
            let mut by: Vec<(u32, usize, i64)> = Vec::new();
            for (c, acc) in &all {
                match by.iter_mut().find(|b| b.0 == *acc) {
                    Some(b) => {
                        b.1 += 1;
                        b.2 += c.count;
                    }
                    None => by.push((*acc, 1, c.count)),
                }
            }
            let pocket = call(image + COUNT_WITH_ITEMID, &[u64::from(inventory), u64::from(crate::shopmoney::CASH), 0])[0] as i64;
            let bank = crate::shopmoney::shown_bank(image);
            let (bank_total, payable) = crate::shopmoney::phone_money(image, inventory);
            tracing::info!("probe PandaMart bank: {bank_total} payable {payable}");
            tracing::info!("probe census: {} stacks, {} in all; COUNT_WITH_ITEMID(cash) {pocket}; the title's bank buckets {bank:?}; by account (item, stacks, sum): {:?}", all.len(), money(all.iter().map(|a| a.0.count).sum()), by.iter().map(|b| (format!("{:08x}", b.0), b.1, b.2)).collect::<Vec<_>>());
        }
        if s.place_at.is_some_and(|t| crate::shopgoto::due(t, now)) && crate::shopmoney::inventory_ready(image, inventory) {
            bag_place(image, inventory, s, now);
        }
        if s.bag_at.is_some_and(|t| crate::shopgoto::due(t, now)) {
            s.bag_at = None;
            bag_probe(image);
        }
        for test in s.money_tests.iter_mut() {
            match test.2 {
                None if crate::shopgoto::due(test.0, now) && crate::shopmoney::inventory_ready(image, inventory) => {
                    match crate::shopmoney::start(image, inventory, test.1, "a test (LARP_MONEY_TEST)") {
                        Ok(ticket) => test.2 = Some(ticket),
                        Err(why) => {
                            tracing::info!("probe money test: {:?} not asked: {why}", test.1);
                            test.2 = Some(0);
                        }
                    }
                    break;
                }
                Some(ticket) if ticket != 0 => {
                    if let Some(o) = crate::shopmoney::take(ticket) {
                        tracing::info!("probe money test: {:?} ended: charged {}, paid in {}, cash {} to {} ({}); for the player: {}", o.ask, o.charged(), crate::shopmoney::money(o.paid_in()), crate::shopmoney::money(o.before), crate::shopmoney::money(o.after), crate::shopmoney::money(o.delta()), o.why());
                        test.2 = Some(0);
                    }
                }
                _ => {}
            }
        }
        if s.money_at.is_some_and(|t| crate::shopgoto::due(t, now)) && crate::shopmoney::inventory_ready(image, inventory) {
            return money_probe(image, inventory, s, now);
        }
    }
    false
}

/// The save-operation queue: logged when its picture changes.
fn save_watch(image: usize, s: &mut State, now: u64) {
    let count = read_u32(image + RING_COUNT).unwrap_or(u32::MAX) as i32;
    let index = read_u32(image + RING_INDEX).unwrap_or(u32::MAX) as i32;
    let op = |at: usize| format!("{}/{}", read_u32(at + 8).map_or(-9, |v| v as i32), read_u32(at + 0x14).map_or(-9, |v| v as i32));
    let slots: Vec<String> = SLOTS.iter().map(|&a| op(image + a)).collect();
    let pointers: Vec<String> = SLOT_POINTERS.iter().map(|&a| read_u64(image + a).filter(|p| *p > 0x10000).map_or_else(|| "-".to_owned(), |p| op(p as usize))).collect();
    let head = if count > 0 {
        read_u64(image + RING + (index.max(0) as usize % 24) * 8).filter(|p| *p > 0x10000).map_or_else(|| "-".to_owned(), |p| format!("{p:#x} {}", op(p as usize)))
    } else {
        "-".to_owned()
    };
    let line = format!("ring {count} (index {index}, head {head}); slots {}; pointed {}", slots.join(" "), pointers.join(" "));
    if line != s.watch_last {
        tracing::info!("probe save watch: {:.2} s: {line}", now as f64 / 1000.0);
        s.watch_last = line;
    }
}

/// The drug items' carry limits, the bag slot the game would put them in and
/// whether they are lootable (the research of 2026-12-11: natives
/// _GET_ITEM_SLOT_MAX_COUNT 0x3e8d940, _GET_DEFAULT_ITEM_SLOT_INFO 0x3e8d4c0,
/// _UNLOCK_IS_LOOTABLE 0x44cb750). Read only.
///
/// # Safety
/// As `call`.
unsafe fn bag_probe(image: usize) {
    const ITEMS: [(&str, u32); 13] = [
        ("Cocaine", 0xe60d_02f5),
        ("Weed", 0xbefb_879f),
        ("Pills", 0x8f9d_8cfa),
        ("Ecstasy", 0xed5f_ee9f),
        ("Half Brick Cocaine", 0xc406_8de5),
        ("Skimmed Brick", 0xd298_fd10),
        ("Vape Oil", 0xb090_43fb),
        ("Bag of Drugs", 0x09b0_ec87),
        ("Bag of Drugs (2)", 0xf772_480a),
        ("Stash Bag of Narcotics", 0x4912_8045),
        ("Tub of Chemicals", 0x9a82_1808),
        ("Coke Baggie", 0x86c4_f67d),
        ("Veterinary Pills", 0xa6d4_37af),
    ];
    const SLOT_ANY: u32 = 0xd7e2_d44a;
    const POCKET: u32 = 0xdfb3_5a06;
    const CHARACTER: u32 = 0x4f31_c2d3;
    for (name, id) in ITEMS {
        // SAFETY: by contract; natives that only read the item database.
        let (any, pocket, slot, loot) = unsafe {
            (
                call(image + Addr(0x3e8_d940), &[u64::from(id), u64::from(SLOT_ANY), 0])[0] as i32,
                call(image + Addr(0x3e8_d940), &[u64::from(id), u64::from(POCKET), 0])[0] as i32,
                call(image + Addr(0x3e8_d4c0), &[u64::from(id), u64::from(CHARACTER), 0])[0] as u32,
                call(image + Addr(0x44c_b750), &[u64::from(id), 0])[0] & 0xff,
            )
        };
        tracing::info!("probe bag: {name} {id:08x}: max in any slot {any}, in the pocket {pocket}; the character item's slot for it {slot:08x}; lootable {loot}");
    }
}

/// The drug items of the bag test where they are: (stack, parent's item id).
///
/// # Safety
/// As `call`.
unsafe fn bag_items(image: usize, inventory: u32) -> Vec<(Item, u32)> {
    let mut out = Vec::new();
    // SAFETY: by contract.
    unsafe {
        let mut key = [0u32; 16];
        let mut res = [0u32; 64];
        let ok = call(image + Addr(0x3e8_a200), &[u64::from(inventory), key.as_mut_ptr() as u64, 0x48c5_8e62, 0xa121_2100, res.as_mut_ptr() as u64]);
        if ok[0] & 0xff == 0 || res[0] != 0x8000_0000 {
            return out;
        }
        let top = [res[0], res[1], res[2], res[3]];
        for id in crate::shopmoney::BAG_ITEMS {
            let mut found = Vec::new();
            crate::shop::items_with(image, inventory, top, 5, id, &mut found);
            for f in found {
                let parent = crate::shop::get_item(image, inventory, f.parent).map_or(0, |p| p.id);
                out.push((f, parent));
            }
        }
    }
    out
}

/// LARP_BAG_TEST: Pills x5 then Cocaine x3 added where the game would put
/// them (no destination, the default path, our free record), then 2 Pills
/// removed (kind "sold"), then the rest; each step's state, code, the
/// carried counts (COUNT_WITH_ITEMID) and where the stacks are.
///
/// # Safety
/// As `call`.
unsafe fn bag_test(image: usize, inventory: u32, s: &mut State, now: u64) {
    // SAFETY: by contract, throughout.
    unsafe {
        let counts = || crate::shopmoney::BAG_ITEMS.map(|id| call(image + COUNT_WITH_ITEMID, &[u64::from(inventory), u64::from(id), 0])[0] as i64);
        if let Some((req, label, since)) = s.bag_req.clone() {
            let end = crate::shopmoney::request_end(image, inventory, req);
            let done = match end {
                Some((st, _)) if st != 5 && st != 6 && now < since + 10_000 => false,
                _ => true,
            };
            if !done {
                return;
            }
            let where_: Vec<String> = bag_items(image, inventory).iter().map(|(i, p)| format!("{:08x} x{} in {:08x}:{:08x} (item {p:08x}) slot {:08x}", i.id, i.count, i.parent[2], i.parent[3], i.slot)).collect();
            tracing::info!("probe bag test: {label}: state {:?} code {:#x}; carried (Pills, Cocaine, Weed) {:?}; stacks {where_:?}", end.map(|e| e.0), end.map_or(0, |e| e.1), counts());
            s.bag_req = None;
            s.bag_step += 1;
            s.bag_test = Some(now + 3000);
            return;
        }
        if !crate::shopmoney::raw_ready(image) {
            return;
        }
        let items = bag_items(image, inventory);
        let first = |id: u32| items.iter().find(|x| x.0.id == id).map(|x| x.0);
        let sent: Option<(u64, String)> = match s.bag_step {
            0 => {
                tracing::info!("probe bag test: before: carried (Pills, Cocaine, Weed) {:?}", counts());
                Some((call(image + crate::shop::ADD_REQUEST, &[u64::from(inventory), crate::shop::add_struct_default(0x8f9d_8cfa, 5, crate::shopmoney::INCOME_KEY) as u64])[0] & 0xffff_ffff, "add Pills x5 (default place, free)".into()))
            }
            1 => Some((call(image + crate::shop::ADD_REQUEST, &[u64::from(inventory), crate::shop::add_struct_default(0xe60d_02f5, 3, crate::shopmoney::INCOME_KEY) as u64])[0] & 0xffff_ffff, "add Cocaine x3 (default place, free)".into())),
            2 => first(0x8f9d_8cfa).map(|p| (call(image + crate::shop::REMOVE_REQUEST, &[u64::from(inventory), crate::shop::remove_struct(p.id, p.guid, 2, 0x644a_fcbe) as u64])[0] & 0xffff_ffff, format!("remove 2 of the Pills stack of {} (sold)", p.count))),
            3 => first(0x8f9d_8cfa).map(|p| (call(image + crate::shop::REMOVE_REQUEST, &[u64::from(inventory), crate::shop::remove_struct(p.id, p.guid, p.count, 0x644a_fcbe) as u64])[0] & 0xffff_ffff, format!("remove all {} Pills (sold)", p.count))),
            4 => first(0xe60d_02f5).map(|p| (call(image + crate::shop::REMOVE_REQUEST, &[u64::from(inventory), crate::shop::remove_struct(p.id, p.guid, p.count, 0x644a_fcbe) as u64])[0] & 0xffff_ffff, format!("remove all {} Cocaine (sold)", p.count))),
            _ => {
                s.bag_test = None;
                return;
            }
        };
        match sent {
            Some((req, label)) => {
                tracing::info!("probe bag test: {label}: request {req:#x}");
                if req == 0 {
                    s.bag_step += 1;
                    s.bag_test = Some(now + 1000);
                } else {
                    s.bag_req = Some((req, label, now));
                }
            }
            None => {
                tracing::info!("probe bag test: step {}: no stack to remove from", s.bag_step);
                s.bag_step += 1;
            }
        }
    }
}

/// An item's definition entry [D: FUN_140b1ed80: the table at
/// *(title+0xabb75a0), entries at +0x58 with a u16 count at +0x60, 0x68 bytes
/// each, sorted by id at +0; X = entry+8, R = *X]. Read only.
fn def_entry(image: usize, id: u32) -> Option<usize> {
    let t = read_u64(image + Addr(0xabb_75a0))? as usize;
    let base = read_u64(t + 0x58)? as usize;
    let n = read_u32(t + 0x60)? as usize & 0xffff;
    let (mut lo, mut hi) = (0usize, n);
    while lo < hi {
        let mid = (lo + hi) / 2;
        let k = read_u32(base + mid * 0x68)?;
        if k == id {
            return Some(base + mid * 0x68);
        }
        if k < id { lo = mid + 1 } else { hi = mid }
    }
    None
}

/// (pointer, count) lists of an entry: R+0x18 (slots it has: 12 bytes
/// each), R+0x28 (slots it fits: u32 each), X+0x40 (carry max: {i64 max,
/// u32 slot}, 16 bytes each).
fn def_lists(e: usize) -> Option<(Vec<(u32, i16, u32)>, Vec<u32>, Vec<(i64, u32)>, u32)> {
    let x = e + 8;
    let r = read_u64(x)? as usize;
    let flags = read_u32(x + 0x18).unwrap_or(0);
    let list = |p: usize, n: usize, stride: usize| -> Vec<usize> { (0..n.min(64)).map(|i| p + i * stride).collect() };
    let has_p = read_u64(r + 0x18).unwrap_or(0) as usize;
    let has_n = read_u32(r + 0x20).unwrap_or(0) as usize & 0xffff;
    let fit_p = read_u64(r + 0x28).unwrap_or(0) as usize;
    let fit_n = read_u32(r + 0x30).unwrap_or(0) as usize & 0xffff;
    let max_p = read_u64(x + 0x40).unwrap_or(0) as usize;
    let max_n = read_u32(x + 0x48).unwrap_or(0) as usize & 0xffff;
    let has = list(has_p, has_n, 12).into_iter().filter_map(|a| Some((read_u32(a)?, read_u32(a + 4)? as i16, read_u32(a + 8)?))).collect();
    let fits = list(fit_p, fit_n, 4).into_iter().filter_map(read_u32).collect();
    let maxes = list(max_p, max_n, 16).into_iter().filter_map(|a| Some((read_u64(a)? as i64, read_u32(a + 8)?))).collect();
    Some((has, fits, maxes, flags))
}

/// A sorted table of 32-byte entries keyed at +0 [D: FUN_143338d40 at
/// *(title+0xabb75a0)+0xb0 (count +0xb8): placement definitions;
/// FUN_143338db0 at +0x98 (count +0xa0): paths]: entry+8.
pub(crate) fn table_find(image: usize, at: usize, count_at: usize, key: u32) -> Option<usize> {
    let t = read_u64(image + Addr(0xabb_75a0))? as usize;
    let base = read_u64(t.checked_add(at)?)? as usize;
    let n = read_u32(t.checked_add(count_at)?)? as usize & 0xffff;
    let (mut lo, mut hi) = (0usize, n);
    while lo < hi {
        let mid = (lo + hi) / 2;
        let entry = base.checked_add(mid * 32)?;
        let k = read_u32(entry)?;
        if k == key {
            return entry.checked_add(8);
        }
        if k < key { lo = mid + 1 } else { hi = mid }
    }
    None
}

/// The placement an item's "default" property (0xe4df46d5) names, as the
/// title walks it [D: FUN_142eb7690]: the placement's path ids, and each
/// path's (item, slot) steps from the current character's root.
fn placement_text(image: usize, key: u32) -> String {
    let Some(d) = table_find(image, 0xb0, 0xb8, key) else { return format!("{key:08x}: no placement") };
    let ids_p = read_u64(d + 8).unwrap_or(0) as usize;
    let ids_n = read_u32(d + 0x10).unwrap_or(0) as usize & 0xffff;
    let mut out = format!("{key:08x}:");
    for i in 0..ids_n.min(16) {
        let id = read_u32(ids_p + i * 4).unwrap_or(0);
        let steps = table_find(image, 0x98, 0xa0, id).map(|p| {
            let sp = read_u64(p + 8).unwrap_or(0) as usize;
            let sn = read_u32(p + 0x10).unwrap_or(0) as usize & 0xffff;
            (0..sn.min(16)).map(|j| format!("({:08x} {:08x})", read_u32(sp + j * 8).unwrap_or(0), read_u32(sp + j * 8 + 4).unwrap_or(0))).collect::<Vec<_>>().join(" ")
        });
        out.push_str(&format!(" path {id:08x} [{}]", steps.unwrap_or_else(|| "?".into())));
    }
    out
}

/// LARP_BAG_PLACE: where a drug can go, found from the definitions, then an
/// add into that place by name and removes (each step logged).
///
/// # Safety
/// As `call`.
unsafe fn bag_place(image: usize, inventory: u32, s: &mut State, now: u64) {
    const DRUGS: [(&str, u32); 4] = [("Pills", 0x8f9d_8cfa), ("Cocaine", 0xe60d_02f5), ("Weed", 0xbefb_879f), ("Veterinary Pills", 0xa6d4_37af)];
    // SAFETY: by contract, throughout.
    unsafe {
        let counts = || DRUGS.map(|d| call(image + COUNT_WITH_ITEMID, &[u64::from(inventory), u64::from(d.1), 0])[0] as i64);
        if let Some((req, label, since)) = s.place_req.clone() {
            let end = crate::shopmoney::request_end(image, inventory, req);
            if matches!(end, Some((st, _)) if st != 5 && st != 6 && now < since + 10_000) {
                return;
            }
            let where_: Vec<String> = bag_items(image, inventory).iter().map(|(i, p)| format!("{:08x} x{} in {:08x}:{:08x} (item {p:08x}) slot {:08x}", i.id, i.count, i.parent[2], i.parent[3], i.slot)).collect();
            tracing::info!("probe bag place: {label}: state {:?} code {:#x}; carried (Pills, Cocaine, Weed, Vet Pills) {:?}; stacks {where_:?}", end.map(|e| e.0), end.map_or(0, |e| e.1), counts());
            s.place_req = None;
            s.place_step += 1;
            s.place_at = Some(now + 3000);
            return;
        }
        if !crate::shopmoney::raw_ready(image) {
            return;
        }
        if s.place_step == 0 {
            // The definitions.
            for (name, id) in DRUGS.iter().copied().chain([("character", 0x4f31_c2d3u32), ("Bag of Drugs", 0x09b0_ec87), ("Stash Bag of Narcotics", 0x4912_8045), ("Bag", 0x6a80_78fe), ("Stash Bag", 0x8c70_3474), ("container 9ce540c9", 0x9ce5_40c9)]) {
                let d = def_entry(image, id).and_then(def_lists);
                tracing::info!("probe bag place: definition of {name} {id:08x}: {:?}", d.map(|(h, f, m, fl)| format!("flags {fl:#x}; has slots {:x?}; fits {:x?}; carry max {:x?}", h, f, m)));
            }
            // Where the game itself puts them: each item's properties and its
            // "default" placement; the bank buckets for comparison.
            for (name, id) in DRUGS.iter().copied().chain([("character", 0x4f31_c2d3u32), ("currency_cash", 0x7c40_7083), ("Bag", 0x6a80_78fe), ("Stash Bag", 0x8c70_3474)]) {
                let props: Vec<(u32, u32)> = def_entry(image, id)
                    .and_then(|e| {
                        let r = read_u64(e + 8)? as usize;
                        let p = read_u64(r + 8)? as usize;
                        let n = read_u32(r + 0x10)? as usize & 0xffff;
                        Some((0..n.min(32)).filter_map(|i| Some((read_u32(p + i * 8)?, read_u32(p + i * 8 + 4)?))).collect())
                    })
                    .unwrap_or_default();
                let default = props.iter().find(|p| p.0 == 0xe4df_46d5).map(|p| placement_text(image, p.1));
                tracing::info!("probe bag place: {name} {id:08x}: properties {props:08x?}; default placement {default:?}");
            }
            for b in [0x545a_a73a, 0x3cc9_bcdc, 0x96f2_de61, 0xa176_8710] {
                tracing::info!("probe bag place: bucket {}", placement_text(image, b));
            }
            // Every item of the inventory that has a slot a drug fits.
            let mut fits: Vec<u32> = Vec::new();
            for (_, id) in DRUGS.iter().take(3) {
                if let Some((_, f, _, _)) = def_entry(image, *id).and_then(def_lists) {
                    fits.extend(f);
                }
            }
            let mut key = [0u32; 16];
            let mut res = [0u32; 64];
            let ok = call(image + Addr(0x3e8_a200), &[u64::from(inventory), key.as_mut_ptr() as u64, 0x48c5_8e62, 0xa121_2100, res.as_mut_ptr() as u64]);
            let mut found: Vec<(Item, u32, i16, u32)> = Vec::new();
            if ok[0] & 0xff != 0 && res[0] == 0x8000_0000 {
                let mut queue = vec![([res[0], res[1], res[2], res[3]], 0usize)];
                let mut seen = 0usize;
                while let Some((g, depth)) = queue.pop() {
                    for c in crate::shop::children(image, inventory, g) {
                        seen += 1;
                        if c.id == 0x7c40_7083 {
                            continue;
                        }
                        if let Some((has, _, _, _)) = def_entry(image, c.id).and_then(def_lists) {
                            for h in has.iter().filter(|h| fits.contains(&h.0)) {
                                found.push((c, h.0, h.1, h.2));
                            }
                        }
                        if depth < 4 {
                            queue.push((c.guid, depth + 1));
                        }
                    }
                }
                tracing::info!("probe bag place: {seen} items walked; drugs fit slots {fits:x?}; containers with such a slot: {:?}", found.iter().map(|f| format!("item {:08x} {:08x}:{:08x} in slot {:08x} of {:08x}:{:08x}: has slot {:08x} (max items {}, max count {})", f.0.id, f.0.guid[2], f.0.guid[3], f.0.slot, f.0.parent[2], f.0.parent[3], f.1, f.2, f.3)).collect::<Vec<_>>());
            }
            // Which item kinds have such a slot at all.
            let t = read_u64(image + Addr(0xabb_75a0)).unwrap_or(0) as usize;
            let base = read_u64(t + 0x58).unwrap_or(0) as usize;
            let n = read_u32(t + 0x60).unwrap_or(0) as usize & 0xffff;
            let mut kinds = Vec::new();
            for i in 0..n {
                let e = base + i * 0x68;
                if let Some((has, _, _, _)) = def_lists(e) {
                    if has.iter().any(|h| fits.contains(&h.0)) {
                        kinds.push(read_u32(e).unwrap_or(0));
                    }
                }
            }
            let named: Vec<String> = kinds.iter().take(40).map(|k| format!("{k:08x} {:?}", crate::shopnames::item_name(image, *k).0)).collect();
            tracing::info!("probe bag place: {n} definitions; {} kinds have a slot a drug fits: {named:?}", kinds.len());
            s.place_to = found.first().map(|f| (f.0.guid, f.1));
            s.place_step = 1;
            return;
        }
        let items = bag_items(image, inventory);
        let first = |id: u32| items.iter().find(|x| x.0.id == id).map(|x| x.0);
        let add = |id: u32, n: u32, label: &str| -> Option<(u64, String)> {
            let (to, slot) = s.place_to?;
            let r = call(image + crate::shop::ADD_REQUEST, &[u64::from(inventory), crate::shop::add_struct_paid(id, n, to, slot, crate::shopmoney::INCOME_KEY, &[]) as u64])[0] & 0xffff_ffff;
            Some((r, format!("{label} into {:08x}:{:08x} slot {slot:08x}", to[2], to[3])))
        };
        let sent: Option<(u64, String)> = match s.place_step {
            1 => {
                tracing::info!("probe bag place: before: carried (Pills, Cocaine, Weed, Vet Pills) {:?}", counts());
                add(0x8f9d_8cfa, 5, "add Pills x5 (named place, free)")
            }
            2 => first(0x8f9d_8cfa).map(|p| (call(image + crate::shop::REMOVE_REQUEST, &[u64::from(inventory), crate::shop::remove_struct(p.id, p.guid, 2, 0x644a_fcbe) as u64])[0] & 0xffff_ffff, format!("remove 2 of the Pills stack of {} (sold)", p.count))).filter(|_| !s.bag_keep),
            3 => add(0xe60d_02f5, 3, "add Cocaine x3 (named place, free)"),
            4 => first(0x8f9d_8cfa).map(|p| (call(image + crate::shop::REMOVE_REQUEST, &[u64::from(inventory), crate::shop::remove_struct(p.id, p.guid, p.count, 0x644a_fcbe) as u64])[0] & 0xffff_ffff, format!("remove all {} Pills (sold)", p.count))).filter(|_| !s.bag_keep),
            _ => {
                s.place_at = None;
                return;
            }
        };
        match sent {
            Some((req, label)) => {
                tracing::info!("probe bag place: {label}: request {req:#x}");
                if req == 0 {
                    s.place_step += 1;
                } else {
                    s.place_req = Some((req, label, now));
                }
            }
            None => {
                tracing::info!("probe bag place: step {}: nothing to do (no place found or no stack)", s.place_step);
                s.place_step += 1;
            }
        }
    }
}

/// The current character's item (4f31c2d3): the wallet's holder's parent
/// [M run 129: the wallet path is character c83ae766 / 7b78a969 58dd14da /
/// ed7f9a66 f8248dc6].
///
/// # Safety
/// As `call`.
unsafe fn current_character(image: usize, inventory: u32) -> Option<[u32; 4]> {
    // SAFETY: by contract.
    unsafe {
        let pocket = call(image + COUNT_WITH_ITEMID, &[u64::from(inventory), u64::from(crate::shopmoney::CASH), 0])[0] as i64;
        let all = crate::shopmoney::stacks(image, inventory);
        let w = all.iter().find(|c| c.count == pocket)?;
        let wallet = crate::shop::get_item(image, inventory, w.parent)?;
        let holder = crate::shop::get_item(image, inventory, wallet.parent)?;
        let ch = crate::shop::get_item(image, inventory, holder.parent)?;
        (ch.id == 0x4f31_c2d3).then_some(ch.guid)
    }
}

/// LARP_BAG_GIVE: a Stash Bag by the game's own add to its default place
/// (with the item it sits in, if the character has none), then Pills and
/// Cocaine to theirs; each step logged with the carried counts and where
/// the items are.
///
/// # Safety
/// As `call`.
unsafe fn bag_give(image: usize, inventory: u32, s: &mut State, now: u64) {
    use crate::shopmoney::{BAG_HOLDER, INCOME_KEY, STASH_BAG};
    // SAFETY: by contract, throughout.
    unsafe {
        let counts = || [0x8f9d_8cfau32, 0xe60d_02f5, STASH_BAG, BAG_HOLDER].map(|id| call(image + COUNT_WITH_ITEMID, &[u64::from(inventory), u64::from(id), 0])[0] as i64);
        let report = |label: &str, end: Option<(i32, u32)>| {
            let where_: Vec<String> = bag_items(image, inventory).iter().map(|(i, p)| format!("{:08x} x{} in {:08x}:{:08x} (item {p:08x}) slot {:08x}", i.id, i.count, i.parent[2], i.parent[3], i.slot)).collect();
            tracing::info!("probe bag give: {label}: state {:?} code {:#x}; carried (Pills, Cocaine, Stash Bag, holder) {:?}; items {where_:?}", end.map(|e| e.0), end.map_or(0, |e| e.1), counts());
        };
        if let Some((req, label, since)) = s.give_req.clone() {
            let end = crate::shopmoney::request_end(image, inventory, req);
            if matches!(end, Some((st, _)) if st != 5 && st != 6 && now < since + 10_000) {
                return;
            }
            report(&label, end);
            s.give_req = None;
            s.give_step += 1;
            s.give_at = Some(now + 2500);
            return;
        }
        if !crate::shopmoney::raw_ready(image) {
            return;
        }
        let have = |id: u32| bag_items(image, inventory).iter().any(|x| x.0.id == id);
        let default_add = |id: u32, n: u32| call(image + crate::shop::ADD_REQUEST, &[u64::from(inventory), crate::shop::add_struct_default(id, n, INCOME_KEY) as u64])[0] & 0xffff_ffff;
        let sent: Option<(u64, String)> = match s.give_step {
            0 => {
                s.character = current_character(image, inventory);
                let kids: Vec<String> = s.character.map(|c| crate::shop::children(image, inventory, c).iter().filter(|k| k.slot == 0x5e21_b84f || k.id == BAG_HOLDER).map(|k| format!("{:08x} {:08x}:{:08x} slot {:08x}", k.id, k.guid[2], k.guid[3], k.slot)).collect()).unwrap_or_default();
                tracing::info!("probe bag give: the current character's item {:?}; its items in slot 5e21b84f: {kids:?}", s.character.map(|c| format!("{:08x}:{:08x}", c[2], c[3])));
                report("before", None);
                s.give_step = 1;
                return;
            }
            1 => Some((default_add(STASH_BAG, 1), "add a Stash Bag (default place, free)".into())),
            2 if have(STASH_BAG) => {
                s.give_step = 4;
                return;
            }
            2 => s.character.map(|c| (call(image + crate::shop::ADD_REQUEST, &[u64::from(inventory), crate::shop::add_struct_paid(BAG_HOLDER, 1, c, 0x5e21_b84f, INCOME_KEY, &[]) as u64])[0] & 0xffff_ffff, "add the bag holder add53a2d into the character's slot 5e21b84f (free)".into())),
            3 => Some((default_add(STASH_BAG, 1), "add a Stash Bag again (default place, free)".into())),
            4 => Some((default_add(0x8f9d_8cfa, 5), "add Pills x5 (default place, free)".into())),
            5 => Some((default_add(0xe60d_02f5, 3), "add Cocaine x3 (default place, free)".into())),
            _ => {
                s.give_at = None;
                return;
            }
        };
        match sent {
            Some((req, label)) => {
                tracing::info!("probe bag give: {label}: request {req:#x}");
                if req == 0 {
                    s.give_step += 1;
                } else {
                    s.give_req = Some((req, label, now));
                }
            }
            None => s.give_step += 1,
        }
    }
}

/// Every cash stack: (stack, its account's item id).
///
/// # Safety
/// As `call`.
unsafe fn census(image: usize, inventory: u32) -> Vec<(Item, u32)> {
    // SAFETY: by contract.
    unsafe {
        let all = crate::shopmoney::stacks(image, inventory);
        let mut ids: Vec<([u32; 4], u32)> = Vec::new();
        all.into_iter()
            .map(|c| {
                let id = match ids.iter().find(|a| a.0 == c.parent) {
                    Some(a) => a.1,
                    None => {
                        let id = crate::shop::get_item(image, inventory, c.parent).map_or(0, |i| i.id);
                        ids.push((c.parent, id));
                        id
                    }
                };
                (c, id)
            })
            .collect()
    }
}

/// The money probe's steps, one request at a time; true while one is out
/// (looked at on every call).
///
/// # Safety
/// As `call`.
unsafe fn money_probe(image: usize, inventory: u32, s: &mut State, now: u64) -> bool {
    // SAFETY: by contract, throughout.
    unsafe {
        if let Some((request, since, before, what)) = s.money_wait.take() {
            let end = crate::shopmoney::request_end(image, inventory, request);
            match end {
                Some((st, _)) if st != 5 && st != 6 && now < since + 10_000 => {
                    s.money_wait = Some((request, since, before, what));
                    return true;
                }
                _ => {}
            }
            let after = census(image, inventory);
            let changed: Vec<String> = after
                .iter()
                .filter_map(|(c, id)| {
                    let was = before.iter().find(|(b, _)| b.guid == c.guid).map_or(0, |(b, _)| b.count);
                    (was != c.count).then(|| format!("{:08x}:{:08x} (account {id:08x}) {was} -> {}", c.guid[2], c.guid[3], c.count))
                })
                .chain(before.iter().filter(|(b, _)| !after.iter().any(|(a, _)| a.guid == b.guid)).map(|(b, id)| format!("{:08x}:{:08x} (account {id:08x}) {} -> gone", b.guid[2], b.guid[3], b.count)))
                .collect();
            let (tb, ta): (i64, i64) = (before.iter().map(|b| b.0.count).sum(), after.iter().map(|a| a.0.count).sum());
            tracing::info!("probe money: {what}: end {end:?} after {} ms; all cash {} -> {} ({}); changed: {}", now - since, money(tb), money(ta), money(ta - tb), if changed.is_empty() { "none".to_owned() } else { changed.join("; ") });
            s.money_step += 1;
            NEXT_MS.store(now + 2000, Ordering::Relaxed);
            return false;
        }
        let all = census(image, inventory);
        let hi = crate::shop::personal_storage()[2];
        let mut edited: Vec<&(Item, u32)> = all.iter().filter(|(c, _)| c.guid[2] != hi).collect();
        edited.sort_by_key(|(c, _)| std::cmp::Reverse(c.count));
        let buckme = all.iter().filter(|(_, id)| *id == 0x00fc_0216).max_by_key(|(c, _)| c.count).map(|x| x.0);
        let shown3 = all.iter().filter(|(_, id)| *id == 0x3389_4998).max_by_key(|(c, _)| c.count).map(|x| x.0);
        let (Some(big), Some(small), Some(buck)) = (edited.first().map(|x| x.0), edited.last().map(|x| x.0), buckme) else {
            tracing::warn!("probe money: no edited stack or no BuckMe stack; the probe stops");
            s.money_at = None;
            return false;
        };
        if s.money_step == 0 {
            // The census: each account (parent) with where it hangs.
            let mut parents: Vec<([u32; 4], u32, u32, usize, i64)> = Vec::new();
            for (c, id) in &all {
                match parents.iter_mut().find(|p| p.0 == c.parent && p.2 == c.slot) {
                    Some(p) => {
                        p.3 += 1;
                        p.4 += c.count;
                    }
                    None => parents.push((c.parent, *id, c.slot, 1, c.count)),
                }
            }
            let pocket = call(image + COUNT_WITH_ITEMID, &[u64::from(inventory), u64::from(crate::shopmoney::CASH), 0])[0] as i64;
            tracing::info!("probe money: census of inventory {inventory:#x}: {} stacks, {} in all; COUNT_WITH_ITEMID(cash) {pocket}", all.len(), money(all.iter().map(|a| a.0.count).sum()));
            for (parent, id, slot, n, sum) in &parents {
                let up = crate::shop::get_item(image, inventory, *parent);
                let mut info = [0u64; 96];
                call(image + ITEM_INFO, &[u64::from(*id), info.as_mut_ptr() as u64, 0]);
                let label = crate::shopnames::text_of(image, info[4] as u32).map(|t| crate::shopnames::plain(&t));
                tracing::info!(
                    "probe money: account {:08x}:{:08x} item {id:08x} (info {:x?}, label {label:?}) in {:08x}:{:08x} slot {:08x}; stacks in slot {slot:08x}: {n}, {}",
                    parent[2],
                    parent[3],
                    &info[..6],
                    up.map_or(0, |u| u.parent[2]),
                    up.map_or(0, |u| u.parent[3]),
                    up.map_or(0, |u| u.slot),
                    money(*sum)
                );
            }
            tracing::info!("probe money: edited stacks {} (largest {:08x}:{:08x} {}, smallest {:08x}:{:08x} {}); BuckMe stack {:08x}:{:08x} {}", edited.len(), big.guid[2], big.guid[3], big.count, small.guid[2], small.guid[3], small.count, buck.guid[2], buck.guid[3], buck.count);
        }
        let step: Option<(String, Result<u64, String>)> = match s.money_step {
            0 => Some(("charge $100 paid by the largest edited stack".into(), crate::shopmoney::raw_request(image, inventory, 1, Some(100), buck, &[big.guid]))),
            1 => Some(("charge $100 paid by the smallest edited stack".into(), crate::shopmoney::raw_request(image, inventory, 1, Some(100), buck, &[small.guid]))),
            2 => Some(("charge $100 with no payer (the title chooses)".into(), crate::shopmoney::raw_request(image, inventory, 1, Some(100), buck, &[]))),
            3 => Some(("charge $10,000 with no payer (the title chooses)".into(), crate::shopmoney::raw_request(image, inventory, 1, Some(10_000), buck, &[]))),
            4 => Some(("income $100 into the edited account".into(), crate::shopmoney::raw_request(image, inventory, 100, None, big, &[]))),
            5 => {
                let st = crate::shop::move_struct_count(big.guid, buck.parent, buck.slot, 100);
                let r = call(image + crate::shop::MOVE_REQUEST_AT, &[u64::from(inventory), st as u64])[0] & 0xffff_ffff;
                Some(("move 100 of the largest edited stack into BuckMe".into(), if r == 0 { Err("no request".into()) } else { Ok(r) }))
            }
            6 => Some(("charge $100 paid by the largest edited stack, then BuckMe".into(), crate::shopmoney::raw_request(image, inventory, 1, Some(100), buck, &[big.guid, buck.guid]))),
            7 => shown3.map(|c| ("charge $100 paid by the 33894998 account's stack".to_owned(), crate::shopmoney::raw_request(image, inventory, 1, Some(100), buck, &[c.guid]))),
            8 => Some(("income $100 with the edited stack itself as the place".into(), crate::shopmoney::raw_request(image, inventory, 100, None, small, &[]))),
            _ => None,
        };
        match step {
            Some((what, Ok(request))) => {
                tracing::info!("probe money: {what}: request {request:#x}");
                s.money_wait = Some((request, now, all, what));
                true
            }
            Some((what, Err(e))) => {
                tracing::warn!("probe money: {what}: not sent: {e}");
                s.money_step += 1;
                false
            }
            None if s.money_step < 9 => {
                s.money_step += 1;
                false
            }
            None => {
                tracing::info!("probe money: done");
                s.money_at = None;
                false
            }
        }
    }
}
