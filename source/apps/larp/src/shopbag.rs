//! The empire's carried stock as the game's own drug items in the
//! character's Stash Bag (the owner's request of 2026-12-11: "When you pick
//! up drugs it should go into bags you carry like the real game does").
//!
//! Where the game keeps them [M runs 129-130]: a drug item's default
//! placement (property 0xe4df46d5) is the current character's item, slot
//! 5e21b84f (a holder item add53a2d every character has), slot 2a0de6f6 (a
//! bag: the "Stash Bag" 8c703474 fits there) and the bag's slot e2f17c38.
//! An add naming no destination with that placement key puts the items there
//! as the game itself would, up to the game's carry maximum of 99 per kind
//! (definition +0x40), and the game counts them as carried
//! (COUNT_WITH_ITEMID): its map screen shows their value as a third money
//! line with a bag icon (run 130, $7,550 for 5 Pills and 3 Cocaine).
//!
//! A load: a Stash Bag first if the character has none, then the product's
//! items; what the game accepted is what the count rose by. A sale: the
//! remove request (handler 0x3e8b8b0, kind "sold") on the product's stacks;
//! what was removed is what the count fell by. The items are free to add:
//! shopmoney lends them our free cost record (their own only cost is cash).

use crate::modaddr::Addr;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use crate::shop::{Item, call};

const COUNT_WITH_ITEMID: Addr = Addr(0x3e8_a820);
/// "sold" [hash; research 2026-12-11]: a kind the remove request takes.
const SOLD: u32 = 0x644a_fcbe;

/// The game's item for each operation's product, in the order of
/// shopempire's OPS (whose product names follow these items). Each carries
/// 99 at most (run 122).
pub(crate) const PRODUCT_ITEMS: [u32; crate::shopempire::OPS.len()] = [
    0x8f9d_8cfa, // Pills
    0xbefb_879f, // Weed
    0xc406_8de5, // Half Brick Cocaine
    0xed5f_ee9f, // Ecstasy
    0xe60d_02f5, // Cocaine
    0xb090_43fb, // Cannabis Vape Oil
    0xd298_fd10, // Skimmed Brick of Cocaine
];
/// The most of one kind a character carries [M run 122: definition +0x40].
pub(crate) const CARRY_MOST: u32 = 99;

/// How many of `item` the player carries, as the game counts it.
///
/// # Safety
/// On the hook's script thread.
pub(crate) unsafe fn carried(image: usize, inventory: u32, item: u32) -> i64 {
    // SAFETY: by contract; the native reads.
    unsafe { call(image + COUNT_WITH_ITEMID, &[u64::from(inventory), u64::from(item), 0])[0] as i64 }
}

/// How a bag job ended.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Done {
    /// Units the game took into the bag (a load) or out of it (a sale).
    pub(crate) moved: u32,
    /// The bag was given in this job.
    pub(crate) new_bag: bool,
    /// His own Stash Bag was found away from him (a vehicle's trunk) and
    /// moved back in this job, in place of a new one.
    pub(crate) fetched: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Start,
    BagAsked,
    /// His Stash Bag found in a vehicle, moved back to him.
    BagFetched,
    ItemsAsked,
}

enum Kind {
    Load { item: u32, units: u32, phase: Phase },
    Sell { item: u32, units: u32 },
    /// The player's Stash Bag found away from him after a load (run 133: the
    /// game moved it into item d9f82267, slot 334bdc73), moved back to his
    /// bag holder by the game's own move request.
    Fetch { bag: [u32; 4], to: [u32; 4], item: u32, sent: bool },
}

struct Job {
    id: u64,
    inventory: u32,
    kind: Kind,
    before: i64,
    request: Option<u64>,
    since: Instant,
    new_bag: bool,
    fetched: bool,
}

static JOB: Mutex<Option<Job>> = Mutex::new(None);
static DONE: Mutex<Vec<(u64, Done)>> = Mutex::new(Vec::new());
static NEXT: AtomicU64 = AtomicU64::new(1);

/// Asks the game to put `units` of `item` in the player's bag. The ticket.
///
/// # Safety
/// As `carried`.
/// (`units` 0: only the Stash Bag, if he has none.)
pub(crate) unsafe fn load(image: usize, inventory: u32, item: u32, units: u32) -> Result<u64, String> {
    // SAFETY: by contract.
    unsafe { begin(image, inventory, Kind::Load { item, units: units.min(CARRY_MOST), phase: Phase::Start }) }
}

/// Asks the game to take `units` of `item` out of the player's bag. The
/// ticket.
///
/// # Safety
/// As `carried`.
pub(crate) unsafe fn sell(image: usize, inventory: u32, item: u32, units: u32) -> Result<u64, String> {
    // SAFETY: by contract.
    unsafe { begin(image, inventory, Kind::Sell { item, units }) }
}

unsafe fn begin(image: usize, inventory: u32, kind: Kind) -> Result<u64, String> {
    let mut job = JOB.lock().unwrap_or_else(|e| e.into_inner());
    if job.is_some() {
        return Err("Another load or sale is in progress. Try again in a moment.".into());
    }
    // SAFETY: by contract.
    unsafe {
        if !crate::shopmoney::raw_ready(image) {
            return Err("The game is not ready yet. Try again in a moment.".into());
        }
        let item = match kind {
            Kind::Load { item, .. } | Kind::Sell { item, .. } | Kind::Fetch { item, .. } => item,
        };
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        *job = Some(Job { id, inventory, kind, before: carried(image, inventory, item), request: None, since: Instant::now(), new_bag: false, fetched: false });
        Ok(id)
    }
}

/// The current character's item (4f31c2d3): the wallet's holder's parent
/// [M run 129: the wallet path is character c83ae766 / 7b78a969 58dd14da /
/// ed7f9a66 f8248dc6].
///
/// # Safety
/// As `carried`.
pub(crate) unsafe fn current_character(image: usize, inventory: u32) -> Option<[u32; 4]> {
    // SAFETY: by contract.
    unsafe {
        let pocket = carried(image, inventory, crate::shopmoney::CASH);
        let all = crate::shopmoney::stacks(image, inventory);
        let w = all.iter().find(|c| c.count == pocket)?;
        let wallet = crate::shop::get_item(image, inventory, w.parent)?;
        let holder = crate::shop::get_item(image, inventory, wallet.parent)?;
        let ch = crate::shop::get_item(image, inventory, holder.parent)?;
        (ch.id == 0x4f31_c2d3).then_some(ch.guid)
    }
}

/// A Stash Bag holding `item` that is not on the player (the game moves it
/// off him at a load, run 133), and his bag holder to put it back in.
///
/// # Safety
/// As `carried`.
pub(crate) unsafe fn bag_away(image: usize, inventory: u32, item: u32) -> Option<([u32; 4], [u32; 4])> {
    // SAFETY: by contract.
    unsafe {
        if carried(image, inventory, crate::shopmoney::STASH_BAG) > 0 {
            return None;
        }
        let ch = current_character(image, inventory)?;
        let holder = crate::shop::children(image, inventory, ch).into_iter().find(|c| c.id == crate::shopmoney::BAG_HOLDER)?;
        let bags = stacks_of(image, inventory, crate::shopmoney::STASH_BAG);
        let bag = bags.into_iter().find(|b| crate::shop::children(image, inventory, b.guid).iter().any(|c| c.id == item && c.count > 0))?;
        Some((bag.guid, holder.guid))
    }
}

/// Every Stash Bag in the inventory, garages and the vehicles in them
/// included (`stacks_of` leaves garages out; run 530 found no bag there while
/// the game still said "Your stash was lost" at a new one), each with the
/// chain of items it sits in (id, name, slot), innermost first. Slow (a
/// walk of the whole tree): for a hold, not for every tick.
///
/// # Safety
/// As `carried`.
pub(crate) unsafe fn stash_bags(image: usize, inventory: u32) -> Vec<(Item, Vec<String>)> {
    unsafe fn walk(image: usize, inventory: u32, guid: [u32; 4], depth: usize, seen: &mut usize, out: &mut Vec<Item>) {
        // SAFETY: by contract.
        for c in unsafe { crate::shop::children(image, inventory, guid) } {
            *seen += 1;
            if c.id == crate::shopmoney::STASH_BAG {
                out.push(c);
            } else if depth > 0 && *seen < 20_000 {
                // SAFETY: by contract.
                unsafe { walk(image, inventory, c.guid, depth - 1, seen, out) };
            }
        }
    }
    let mut bags = Vec::new();
    let mut seen = 0usize;
    // SAFETY: by contract.
    unsafe {
        let mut key = [0u32; 16];
        let mut res = [0u32; 64];
        let ok = call(image + Addr(0x3e8_a200), &[u64::from(inventory), key.as_mut_ptr() as u64, 0x48c5_8e62, 0xa121_2100, res.as_mut_ptr() as u64]);
        if ok[0] & 0xff == 0 || res[0] != 0x8000_0000 {
            return Vec::new();
        }
        walk(image, inventory, [res[0], res[1], res[2], res[3]], 8, &mut seen, &mut bags);
        let out = bags
            .into_iter()
            .map(|b| {
                let mut chain = Vec::new();
                let mut at = b.parent;
                for _ in 0..6 {
                    let Some(p) = crate::shop::get_item(image, inventory, at) else { break };
                    chain.push(format!("{:08x} {:?} slot {:08x}", p.id, crate::shopnames::item_name(image, p.id).0, p.slot));
                    at = p.parent;
                }
                (b, chain)
            })
            .collect::<Vec<_>>();
        tracing::info!("bag: {} items walked, {} Stash Bags: {:?}", seen, out.len(), out.iter().map(|(b, c)| format!("{:08x}:{:08x} slot {:08x} in {c:?}", b.guid[2], b.guid[3], b.slot)).collect::<Vec<_>>());
        out
    }
}

/// A Stash Bag of his that is not on him, empty or not (run 527: one left in
/// a car's trunk at a load; giving him a second one made the game say "Your
/// stash was lost and can't be recovered"), and his bag holder to put it
/// back in. A bag in a character's holder is not his (he carries none): it
/// is left alone.
///
/// # Safety
/// As `carried`.
unsafe fn bag_anywhere(image: usize, inventory: u32) -> Option<(Item, [u32; 4])> {
    // SAFETY: by contract.
    unsafe {
        if carried(image, inventory, crate::shopmoney::STASH_BAG) > 0 {
            return None;
        }
        let ch = current_character(image, inventory)?;
        let holder = crate::shop::children(image, inventory, ch).into_iter().find(|c| c.id == crate::shopmoney::BAG_HOLDER)?;
        let bag = stash_bags(image, inventory)
            .into_iter()
            .map(|b| b.0)
            .find(|b| crate::shop::get_item(image, inventory, b.parent).is_none_or(|p| p.id != crate::shopmoney::BAG_HOLDER))?;
        Some((bag, holder.guid))
    }
}

/// Moves the player's Stash Bag `bag` back into his bag holder `to`. The
/// ticket; its outcome's `moved` is the carried count of `item` after.
///
/// # Safety
/// As `carried`.
pub(crate) unsafe fn fetch(image: usize, inventory: u32, bag: [u32; 4], to: [u32; 4], item: u32) -> Result<u64, String> {
    // SAFETY: by contract.
    unsafe { begin(image, inventory, Kind::Fetch { bag, to, item, sent: false }) }
}

/// The outcome of ticket `id` once the job has ended.
pub(crate) fn take(id: u64) -> Option<Done> {
    let mut d = DONE.lock().unwrap_or_else(|e| e.into_inner());
    let i = d.iter().position(|x| x.0 == id)?;
    Some(d.remove(i).1)
}

/// The stacks of `item` under the current character (in its bag).
///
/// # Safety
/// As `carried`.
unsafe fn stacks_of(image: usize, inventory: u32, item: u32) -> Vec<Item> {
    let mut found = Vec::new();
    // SAFETY: by contract.
    unsafe {
        let mut key = [0u32; 16];
        let mut res = [0u32; 64];
        let ok = call(image + Addr(0x3e8_a200), &[u64::from(inventory), key.as_mut_ptr() as u64, 0x48c5_8e62, 0xa121_2100, res.as_mut_ptr() as u64]);
        if ok[0] & 0xff != 0 && res[0] == 0x8000_0000 {
            crate::shop::items_with(image, inventory, [res[0], res[1], res[2], res[3]], 5, item, &mut found);
        }
    }
    found
}

/// On every call of the shop's hook: the job's next request, or its end.
///
/// # Safety
/// As `carried`.
pub(crate) unsafe fn tick(image: usize) {
    let Ok(mut guard) = JOB.try_lock() else { return };
    let Some(job) = guard.as_mut() else { return };
    // SAFETY: by contract, throughout.
    unsafe {
        let mut last = (None, 0u32);
        if let Some(r) = job.request {
            let end = crate::shopmoney::request_end(image, job.inventory, r);
            if matches!(end, Some((st, _)) if st != 5 && st != 6 && job.since.elapsed().as_secs() < 10) {
                return;
            }
            last = (end.map(|e| e.0), end.map_or(0, |e| e.1));
            job.request = None;
            tracing::info!("bag: #{} request {r:#x} ended: state {:?} code {:#x}", job.id, last.0, last.1);
        }
        let inv = job.inventory;
        let next: Option<u64> = match &mut job.kind {
            Kind::Load { item, units, phase } => {
                let add = |id: u32, n: u32| call(image + crate::shop::ADD_REQUEST, &[u64::from(inv), crate::shop::add_struct_default(id, n, crate::shopmoney::INCOME_KEY) as u64])[0] & 0xffff_ffff;
                let has_bag = carried(image, inv, crate::shopmoney::STASH_BAG) > 0;
                match *phase {
                    // His own bag away from him: moved back, never a second one.
                    Phase::Start if !has_bag => match bag_anywhere(image, inv) {
                        Some((bag, to)) => {
                            *phase = Phase::BagFetched;
                            job.fetched = true;
                            let at = crate::shop::get_item(image, inv, bag.parent).map_or(0, |p| p.id);
                            tracing::info!(
                                "bag: #{}: the player carries no Stash Bag; his bag {:08x}:{:08x} ({} items in it) is in item {at:08x}, slot {:08x}: moved back to his bag holder, no new one",
                                job.id,
                                bag.guid[2],
                                bag.guid[3],
                                crate::shop::children(image, inv, bag.guid).len(),
                                bag.slot
                            );
                            Some(call(image + crate::shop::MOVE_REQUEST_AT, &[u64::from(inv), crate::shop::move_struct_count(bag.guid, to, 0x2a0d_e6f6, 1) as u64])[0] & 0xffff_ffff)
                        }
                        None => {
                            *phase = Phase::BagAsked;
                            job.new_bag = true;
                            tracing::info!("bag: #{}: the player has no Stash Bag anywhere; one is given where the game keeps it", job.id);
                            Some(add(crate::shopmoney::STASH_BAG, 1))
                        }
                    },
                    Phase::BagFetched if !has_bag => {
                        tracing::warn!("bag: #{}: the move did not bring his Stash Bag back; no second bag is given", job.id);
                        None
                    }
                    // What the fetched bag already held is his, not a load
                    // from the operation (run 532: 8 pills in it were taken off
                    // the trailer's stock): the count starts again here.
                    Phase::BagFetched if job.before != carried(image, inv, *item) => {
                        let now = carried(image, inv, *item);
                        tracing::info!("bag: #{}: his fetched bag holds {now} of {:08x} already; counted from there", job.id, *item);
                        job.before = now;
                        if *units == 0 {
                            None
                        } else {
                            *phase = Phase::ItemsAsked;
                            Some(add(*item, *units))
                        }
                    }
                    // (A load of 0 units is the Stash Bag alone: done once he
                    // has it; the empire's piles need it first.)
                    Phase::Start | Phase::BagAsked | Phase::BagFetched if has_bag && *units == 0 => None,
                    Phase::Start | Phase::BagAsked | Phase::BagFetched if has_bag => {
                        *phase = Phase::ItemsAsked;
                        Some(add(*item, *units))
                    }
                    _ => None,
                }
            }
            Kind::Fetch { bag, to, sent, .. } => {
                if *sent {
                    None
                } else {
                    *sent = true;
                    tracing::info!("bag: #{}: the Stash Bag {:08x}:{:08x} is away from the player; moved back to his bag holder", job.id, bag[2], bag[3]);
                    Some(call(image + crate::shop::MOVE_REQUEST_AT, &[u64::from(inv), crate::shop::move_struct_count(*bag, *to, 0x2a0d_e6f6, 1) as u64])[0] & 0xffff_ffff)
                }
            }
            Kind::Sell { item, units } => {
                let gone = job.before - carried(image, inv, *item);
                let left = i64::from(*units) - gone;
                let stack = (left > 0 && last.0 != Some(6)).then(|| stacks_of(image, inv, *item).into_iter().max_by_key(|s| s.count)).flatten();
                stack.map(|s| {
                    let n = left.min(s.count);
                    call(image + crate::shop::REMOVE_REQUEST, &[u64::from(inv), crate::shop::remove_struct(s.id, s.guid, n, SOLD) as u64])[0] & 0xffff_ffff
                })
            }
        };
        match next.filter(|r| *r != 0) {
            Some(r) => {
                job.request = Some(r);
                job.since = Instant::now();
            }
            None => {
                let item = match job.kind {
                    Kind::Load { item, .. } | Kind::Sell { item, .. } | Kind::Fetch { item, .. } => item,
                };
                let now = carried(image, inv, item);
                let moved = (now - job.before).unsigned_abs().min(u64::from(u32::MAX)) as u32;
                let done = Done { moved, new_bag: job.new_bag, fetched: job.fetched };
                tracing::info!("bag: #{} ended: {:08x} carried {} -> {now}; last request state {:?} code {:#x}", job.id, item, job.before, last.0, last.1);
                let id = job.id;
                *guard = None;
                drop(guard);
                DONE.lock().unwrap_or_else(|e| e.into_inner()).push((id, done));
            }
        }
    }
}
