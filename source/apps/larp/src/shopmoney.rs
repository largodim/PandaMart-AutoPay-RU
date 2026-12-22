//! BuckMe extension: PandaMart can now book up to $1 billion into the
//! player's existing BuckMe account. See shopbuckme.rs. An above-limit
//! change uses the checked cash item under the inventory lock. An
//! unconfirmed bank can never pay. A unique above-limit wallet can
//! cover a complete order even when other accounts exist. The same is
//! true for one independently verified over-limit 33894998 account. The
//! exact-balance business route uses native cash removals (shopbankpay.rs).
//! The notes below describe the normal add-request route.
//!
//! The mod's ONE money route (merge of 2026-12-11; first written for the
//! businesses, business engineer, runs 104-109): every payment and every
//! income of the businesses and the drug empire is the title's own add
//! request on `currency_cash` 0x7c407083, processed by the title like any
//! purchase of its own.
//!
//! `currency_cash` has no row in the title's cost table [M, run 104]; the
//! shop's lent cost table (`shop::lend_costs`) gets one for it with two cost
//! records of ours (`lend_cash`): INCOME (a copy of the Sultan's free record,
//! no currency entry: the add gives the count asked for) and CHARGE (a copy
//! of the Sultan's cash record with one currency entry {cash, price + 1},
//! count 1: the title takes price + 1 from the payer stacks and gives $1
//! back). They are made only if the Sultan's cash record reads
//! {currency_cash, 5400}, the price the title charged for a Sultan (run 50),
//! which proves the layout [D: price = entry+4 x count, FUN_141907150; the
//! add gives record+4 x count, FUN_142ed2440]. Otherwise nothing is lent
//! and every payment says so.
//!
//! WHY THIS ROUTE and not the empire's stand-in (in-memory writes of the
//! stacks' counts, runs 180-185): every change of money goes through the
//! title's own request processor, which checks it, applies its own limits
//! (the wallet's $20,000, run 106; the BuckMe account's balance limit, run
//! 109), raises its own notices (the HUD's "+ $1,806", run 109) and keeps its
//! inventory and save bookkeeping as for its own purchases; a refused request
//! changes nothing and says why (a code). The count writes changed the
//! title's objects behind its back (under its command lock, through two
//! title functions called directly), ignored every limit, and only the
//! decrease was proven to reach a save (run 182). Its one advantage, paying
//! from the edited 1,500,000 stacks too, is lost: only the save's own stacks
//! pay (run 30: the edited ones are refused as payers).
//!
//! The carried wallet is verified independently. When different groups of
//! bank accounts reproduce the same balance, use the HUD's resolved bank
//! slots. Never authorize a payment by a list of default character IDs.
//!
//! CHARGES are taken in parts, each part by ONE stack in its own request (a
//! request with two payers was refused in run 114), each stack keeping 1:
//! the save's own stacks and the edited stack the title takes (run 114: one
//! did, d4b2cba1, the one income merges into), fullest first. The title
//! refuses to touch the other edited stacks (code 0xd99ba4c6: another item
//! holds their place, FUN_1408f8460); a stack refused so is marked and its
//! money is then moved, in memory and only for such stacks (the old rule),
//! into the edited stack the title takes, which the next part is charged
//! from by request. Ordinary native charges reserve $2 per stack. The
//! existing wallet fallback may cover the remainder. A part that fails
//! otherwise ends the charge: what was taken is given back by income, the
//! caller gets the code (`Outcome::why`).
//!
//! INCOME goes into his accounts in turn (BuckMe first): what one does not
//! take (its limit) goes on into the next; what none takes is reported, and
//! each caller keeps it (a business's takings stay to collect; the empire
//! keeps it owed). One job is out at a time.

#[path = "shopbankpaths.rs"]
mod bank_paths;
#[path = "shopbankpay.rs"]
mod bank_pay;
#[path = "shopbuckme.rs"]
pub(crate) mod buckme;
#[path = "shopdaily.rs"]
pub(crate) mod daily;
#[path = "shopvaultpay.rs"]
pub(crate) mod vault;
use crate::modaddr::Addr;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::Instant;

use crate::shop::{Item, call, joaat};

const COUNT_WITH_ITEMID: Addr = Addr(0x3e8_a820);
const GUID_FROM_ITEMID: Addr = Addr(0x3e8_a200);
/// The inventory's top item, where its collections and cash hang.
const TOP_ITEM: u32 = 0x48c5_8e62;
const TOP_SLOT: u32 = 0xa121_2100;
/// joaat("currency_cash").
pub(crate) const CASH: u32 = 0x7c40_7083;
/// The bag test reads the original seven counts in this order.
pub(crate) const BAG_ITEMS: [u32; 9] = [
    0x8f9d_8cfa, 0xe60d_02f5, 0xbefb_879f, 0xc406_8de5, 0xed5f_ee9f, STASH_BAG, BAG_HOLDER,
    0xb090_43fb, 0xd298_fd10,
];
/// The "Stash Bag" a character carries drugs in, and the item it sits in
/// [M run 129: the drugs' default placement is the character item's slot
/// 5e21b84f, an item add53a2d there, its slot 2a0de6f6 any item with slot
/// e2f17c38 (the Stash Bag fits 2a0de6f6 and has e2f17c38)].
pub(crate) const STASH_BAG: u32 = 0x8c70_3474;
pub(crate) const BAG_HOLDER: u32 = 0xadd5_3a2d;
/// The inventory item labelled "Parachute" by the title, separate from the wardrobe bag.
pub(crate) const PARACHUTE: u32 = joaat(b"tool_parachute_backpack");
/// Our two cost keys for currency_cash (not the title's).
pub(crate) const INCOME_KEY: u32 = joaat(b"larp_business_income");
pub(crate) const CHARGE_KEY: u32 = joaat(b"larp_business_charge");
/// The Sultan's price in cash (run 50).
const SULTAN_PRICE: u32 = 5_400;
/// A request not ended in this time is given up (its outcome read from the
/// cash then).
const TIMEOUT_S: u64 = 30;

/// Set when our cash costs are in the lent table; the address of the
/// CHARGE record's amount (written before each charge).
static CASH_READY: AtomicBool = AtomicBool::new(false);
static PARACHUTE_READY: AtomicBool = AtomicBool::new(false);
static GARMENT_COSTS: Mutex<Vec<u32>> = Mutex::new(Vec::new());

pub(crate) unsafe fn garment_ready(image: usize, item: u32) -> bool {
    (unsafe { lent(image) }) && GARMENT_COSTS.lock().unwrap_or_else(|e| e.into_inner()).contains(&item)
}
static CHARGE_AMOUNT_AT: AtomicUsize = AtomicUsize::new(0);

#[cfg(target_os = "linux")]
use larp_loader::win::{GetCurrentProcess, ReadProcessMemory};
#[cfg(windows)]
unsafe extern "system" {
    fn GetCurrentProcess() -> isize;
    fn ReadProcessMemory(process: isize, at: usize, to: *mut u8, len: usize, read: *mut usize) -> i32;
}

/// `len` bytes at `at`, or none if any cannot be read.
fn read(at: usize, len: usize) -> Option<Vec<u8>> {
    if at < 0x1_0000 || at >> 47 != 0 || len == 0 || len > 0x10_0000 {
        return None;
    }
    let mut to = vec![0u8; len];
    let mut got = 0usize;
    // SAFETY: writes at most `len` bytes into `to`; fails, not faults.
    let ok = unsafe { ReadProcessMemory(GetCurrentProcess(), at, to.as_mut_ptr(), len, &mut got) };
    (ok != 0 && got == len).then_some(to)
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    b.get(at..at + 2).map_or(0, |c| u16::from_le_bytes([c[0], c[1]]))
}
fn u32_at(b: &[u8], at: usize) -> u32 {
    b.get(at..at + 4).map_or(0, |c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
}
fn u64_at(b: &[u8], at: usize) -> u64 {
    b.get(at..at + 8).map_or(0, |c| u64::from_le_bytes(c.try_into().unwrap_or_default()))
}

/// Cash as the mod shows it: $1,234,567.
pub(crate) fn money(v: i64) -> String {
    let s = v.unsigned_abs().to_string();
    let mut out = String::new();
    for (n, c) in s.chars().enumerate() {
        if n > 0 && (s.len() - n) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    format!("{}${out}", if v < 0 { "-" } else { "" })
}

/// Called by `shop::lend_costs` while it builds the longer cost table
/// (before sorting it): the row of `currency_cash` gets our two costs, made
/// from the records of `car`'s row (the Sultan's). Nothing is changed if
/// those records are not as expected.
///
/// # Safety
/// `car` is a row of the title's cost table (its pointer is read).
pub(crate) unsafe fn lend_cash(all: &mut Vec<[u8; 0x28]>, car: [u8; 0x28]) {
    let garments = crate::shoprooms::dealer::garment_ids();
    // Reserve enough room even when every optional row is new.
    if all.len() + BAG_ITEMS.len() + 2 + garments.len() > usize::from(u16::MAX) {
        tracing::warn!("money: insufficient space in the cost table");
        return;
    }
    let key_of = |e: &[u8; 0x28]| u32::from_le_bytes([e[0], e[1], e[2], e[3]]);
    let records_at = u64_at(&car, 0x18) as usize;
    let count = usize::from(u16_at(&car, 0x20));
    let Some(records) = read(records_at, count.min(16) * 0x30) else {
        tracing::warn!("money: the Sultan's cost records at {records_at:#x} cannot be read; no cash costs");
        return;
    };
    let record = |key: u32| (0..count.min(16)).map(|i| &records[i * 0x30..(i + 1) * 0x30]).find(|r| u32_at(r, 0) == key);
    let (Some(free), Some(cash)) = (record(crate::shop::FREE_KEY), record(crate::shop::COST_KEY)) else {
        tracing::warn!("money: the Sultan has no free or no cash cost; no cash costs");
        return;
    };
    let entries = read(u64_at(cash, 0x10) as usize, 8).unwrap_or_default();
    let valid = u32_at(free, 4) == 1 && u32_at(cash, 4) == 1 && u16_at(cash, 0x18) >= 1 && u32_at(&entries, 0) == CASH && u32_at(&entries, 4) == SULTAN_PRICE;
    tracing::info!(
        "money: Sultan's free record {:02x?}, cash record {:02x?}, its first entry {:x?}: layout {}",
        free,
        cash,
        &entries,
        if valid { "as expected" } else { "NOT as expected" }
    );
    if !valid {
        return;
    }
    // Our CHARGE record's one currency entry: {currency_cash, amount}.
    let entry: &'static mut [u32; 2] = Box::leak(Box::new([CASH, 0]));
    let mut income = [0u8; 0x30];
    income.copy_from_slice(free);
    income[0..4].copy_from_slice(&INCOME_KEY.to_le_bytes());
    income[0x18..0x1a].copy_from_slice(&0u16.to_le_bytes());
    income[0x28..0x2a].copy_from_slice(&0u16.to_le_bytes());
    let mut charge = [0u8; 0x30];
    charge.copy_from_slice(cash);
    charge[0..4].copy_from_slice(&CHARGE_KEY.to_le_bytes());
    charge[0x10..0x18].copy_from_slice(&(entry.as_ptr() as u64).to_le_bytes());
    charge[0x18..0x1a].copy_from_slice(&1u16.to_le_bytes());
    charge[0x28..0x2a].copy_from_slice(&0u16.to_le_bytes());
    // The title's own records for currency_cash, if it has a row, stay.
    let mut list: Vec<u8> = Vec::new();
    let existing = all.iter().position(|e| key_of(e) == CASH);
    if let Some(i) = existing {
        let at = u64_at(&all[i], 0x18) as usize;
        let n = usize::from(u16_at(&all[i], 0x20));
        if let Some(own) = read(at, n * 0x30) {
            list.extend_from_slice(&own);
        }
    }
    let n = list.len() / 0x30 + 2;
    list.extend_from_slice(&income);
    list.extend_from_slice(&charge);
    let list: &'static mut [u8] = Box::leak(list.into_boxed_slice());
    let mut row = existing.map_or(car, |i| all[i]);
    row[0..4].copy_from_slice(&CASH.to_le_bytes());
    row[0x18..0x20].copy_from_slice(&(list.as_ptr() as u64).to_le_bytes());
    row[0x20..0x22].copy_from_slice(&(n as u16).to_le_bytes());
    match existing {
        Some(i) => all[i] = row,
        None => all.push(row),
    }
    // Private flights include one parachute even with the empire bag disabled.
    // Preserve the regular shop price and keep the flight item out of BAG_ITEMS.
    let bags = std::env::var("LARP_EMPIRE_BAG").as_deref() != Ok("0");
    // Clothing is paid for separately. Add a private delivery cost without
    // replacing normal store prices or charging the buyer a second time.
    let mut registered = Vec::with_capacity(garments.len());
    for item in BAG_ITEMS.into_iter().filter(|_| bags).chain([PARACHUTE]).chain(garments) {
        let existing = all.iter().position(|e| key_of(e) == item);
        if item == PARACHUTE && existing.is_none() {
            tracing::warn!("air: parachute missing from the cost table");
            continue;
        }
        let mut list = Vec::new();
        if let Some(i) = existing {
            let at = u64_at(&all[i], 0x18) as usize;
            let n = usize::from(u16_at(&all[i], 0x20));
            if n == usize::from(u16::MAX) {
                continue;
            }
            if n != 0 {
                let Some(own) = read(at, n * 0x30) else {
                    tracing::warn!("money: keeping unreadable cost list for {item:08x} unchanged");
                    continue;
                };
                list = own;
            }
        }
        list.extend_from_slice(&income);
        let n = list.len() / 0x30;
        let list: &'static mut [u8] = Box::leak(list.into_boxed_slice());
        let mut row = existing.map_or(car, |i| all[i]);
        row[0..4].copy_from_slice(&item.to_le_bytes());
        row[0x18..0x20].copy_from_slice(&(list.as_ptr() as u64).to_le_bytes());
        row[0x20..0x22].copy_from_slice(&(n as u16).to_le_bytes());
        match existing {
            Some(i) => all[i] = row,
            None => all.push(row),
        }
        if item == PARACHUTE {
            PARACHUTE_READY.store(true, Ordering::Release);
        } else if !BAG_ITEMS.contains(&item) {
            registered.push(item);
            continue;
        }
        tracing::info!("money: {item:08x} has {n} costs now (our free record {INCOME_KEY:#x} added; it had a row: {})", existing.is_some());
    }
    tracing::info!("money: {} dealer garment costs ready", registered.len());
    *GARMENT_COSTS.lock().unwrap_or_else(|e| e.into_inner()) = registered;
    CHARGE_AMOUNT_AT.store(entry.as_ptr() as usize + 4, Ordering::Relaxed);
    CASH_READY.store(true, Ordering::Release);
    tracing::info!("money: currency_cash has {n} costs now ({} of the title's): income {INCOME_KEY:#x}, charge {CHARGE_KEY:#x}", n - 2);
}

/// # Safety
/// As `call`.
unsafe fn find(image: usize, inventory: u32, parent: [u32; 4], id: u32, slot: u32) -> Option<[u32; 4]> {
    let mut key = [0u32; 16];
    key[..4].copy_from_slice(&parent);
    let mut out = [0u32; 64];
    // SAFETY: by contract; both buffers are larger than what the native uses.
    let ok = unsafe { call(image + GUID_FROM_ITEMID, &[u64::from(inventory), key.as_mut_ptr() as u64, u64::from(id), u64::from(slot), out.as_mut_ptr() as u64]) };
    (ok[0] & 0xff != 0 && out[0] == 0x8000_0000).then(|| [out[0], out[1], out[2], out[3]])
}

/// Whether `inventory` is the player's and its top item is there (the
/// inventory is loaded).
///
/// # Safety
/// As `call`.
pub(crate) unsafe fn inventory_ready(image: usize, inventory: u32) -> bool {
    // SAFETY: by contract.
    inventory & 0xffff_fff0 == 0xc000_0000 && inventory >= 0xc000_0002 && unsafe { find(image, inventory, [0; 4], TOP_ITEM, TOP_SLOT) }.is_some()
}

/// The inventory's top item, if it is loaded.
///
/// # Safety
/// As `call`.
pub(crate) unsafe fn top_item(image: usize, inventory: u32) -> Option<[u32; 4]> {
    // SAFETY: by contract.
    unsafe { find(image, inventory, [0; 4], TOP_ITEM, TOP_SLOT) }
}

/// Every cash stack of the inventory.
///
/// # Safety
/// As `call`.
pub(crate) unsafe fn stacks(image: usize, inventory: u32) -> Vec<Item> {
    let mut found = Vec::new();
    // SAFETY: by contract.
    unsafe {
        if let Some(top) = find(image, inventory, [0; 4], TOP_ITEM, TOP_SLOT) {
            crate::shop::cash_items(image, inventory, top, 3, &mut found);
        }
    }
    found
}

/// The stacks that pay (the save's own GUIDs: run 30), fullest first.
pub(crate) fn good(all: &[Item]) -> Vec<Item> {
    let hi = crate::shop::personal_storage()[2];
    let mut g: Vec<Item> = all.iter().copied().filter(|c| c.guid[0] == 0x8000_0000 && c.guid[2] == hi && c.count > 0).collect();
    g.sort_by_key(|c| std::cmp::Reverse(c.count));
    g
}

pub(crate) fn total(all: &[Item]) -> i64 {
    all.iter().map(|c| c.count).sum()
}


/// A stack holds at most this much (run 114: an add into a full 1,500,000
/// stack brought $1, into one at 1,499,899 the whole $100).
const STACK_MOST: i64 = 1_500_000;
/// The refusal of a request that touches an item whose place another item
/// holds [D: FUN_1408f8460 writes it when the item found at the operation's
/// place is not the operation's]: run 114, an edited stack other than the one
/// income merges into.
const PLACE_TAKEN: u32 = 0xd99b_a4c6;
/// The title's refusal "paid is not the price" (FUN_142ed29c0).
const PAID_SHORT: u32 = 0xab06_03bc;
/// Our own refusal: not enough money the game can take.
const NOT_ENOUGH: u32 = 0x0e0e_0001;
/// A native payment could not proceed despite enough nominal cash.
const NO_PAYER: u32 = 0x0e0e_0002;
const UNAVAILABLE: &str = "The game cannot charge this balance.";
const AMBIGUOUS: &str = "Could not verify your bank account.";
// Inventory refused the destination of the $1 change (shop.rs ROOM_CHECK).
const SLOT_FULL: u32 = 0x18f2_26cb;
const WALLET_CAP: i64 = 20_000;
const WALLET: u32 = 0xed7f_9a66;
const CASH_SLOT: u32 = 0xf824_8dc6;
const PRIMARY: u32 = 0x3389_4998;
const PRIMARY_CAP: i64 = 85_000;
const PRIMARY_CASH_SLOT: u32 = 0x81cc_2559;
type Place = ([u32; 4], u32);

fn shortfall(remaining: i64, available: i64) -> Option<String> {
    (remaining > available).then(|| {
        format!("Not enough money. You are {} short.", money(remaining - available))
    })
}

/// Where the player's money is.
struct Purse {
    /// Exclude guessed account ownership from direct BuckMe changes.
    confirmed: bool,
    /// Where income is added, in turn (one stack per account: an add goes
    /// to its parent and slot): his accounts that hold the save's own
    /// stacks, fullest first, then the others.
    into: Vec<Item>,
    /// Confirmed, settled bank money and the verified wallet only.
    mine: Vec<Item>,
    /// His wallet stack.
    wallet: Option<[u32; 4]>,
    /// His wallet stack's count (0: none).
    pocket: i64,
    /// The item id of each account (by parent).
    ids: Vec<([u32; 4], u32)>,
    /// Places (parent, slot) holding 10 stacks or more: the owner's edited
    /// money (667 stacks of one account in one slot, run 114). Stacks the
    /// game makes in a session have a new GUID prefix (run 116: a31965c4),
    /// so a stack is not told by its GUID.
    crowded: Vec<([u32; 4], u32)>,
}

impl Purse {
    // This is an upper bound. Native requests must leave two dollars per
    // stack. A confirmed, deferred BuckMe debit reserves its own dollar.
    fn available(&self, deferred: Option<(Item, i64)>) -> i64 {
        self.mine.iter().map(|c| {
            match deferred {
                Some((reserved, delta)) if reserved.guid == c.guid => -delta,
                _ => (c.count - 2).max(0),
            }
        }).sum()
    }

    fn crowded(&self, c: &Item) -> bool {
        self.crowded.contains(&(c.parent, c.slot))
    }

    fn regular_payer(&self, frozen: &[[u32; 4]], skip: &[[u32; 4]], takes: &[[u32; 4]]) -> Option<Item> {
        if !self.confirmed { return None; }
        self.mine.iter().copied().filter(|c| c.count >= 3 && Some(c.guid) != self.wallet
            && !frozen.contains(&c.guid) && !skip.contains(&c.guid)
            && (!self.crowded(c) || takes.contains(&c.guid))).min_by_key(|c| std::cmp::Reverse(c.count))
    }

    // Multiple cash GUIDs can occupy one bank slot. Only the one the
    // game resolves at this place can pay a native request. Its position
    // in the inventory may change after a load or respawn.
    fn slot_payer(&self, frozen: &[[u32; 4]], skip: &[[u32; 4]],
        mut occupant: impl FnMut(Place) -> Option<[u32; 4]>) -> Option<Item> {
        if !self.confirmed { return None; }
        self.crowded.iter().filter_map(|&place| {
            if !self.ids.iter().any(|&(parent, id)| parent == place.0 && id != 0 && id != WALLET) {
                return None;
            }
            let guid = occupant(place)?;
            if Some(guid) == self.wallet || frozen.contains(&guid) || skip.contains(&guid) {
                return None;
            }
            let mut matching = self.mine.iter().filter(|c| c.guid == guid);
            let c = *matching.next()?;
            (matching.next().is_none() && c.id == CASH && (c.parent, c.slot) == place && c.count >= 3)
                .then_some(c)
        }).max_by_key(|c| c.count)
    }

    // Fallback totals can contain both characters. The only safe source
    // here is one unambiguous wallet matching the game's carried count.
    fn restrict_fallback(&mut self, all: &[Item]) {
        if self.confirmed { return; }
        let cash = unique_wallet(all, self.pocket).filter(|w| {
            Some(w.guid) == self.wallet && self.ids.contains(&(w.parent, WALLET))
        });
        self.wallet = cash.map(|w| w.guid);
        self.pocket = cash.map_or(0, |w| w.count);
        self.mine = cash.into_iter().collect();
        self.into = self.mine.clone();
    }

    fn display(&self, shown: Option<[i64; 2]>) -> i64 {
        // The BuckMe card shows the first bucket only, including when it is zero.
        if let Some([bank, _]) = shown { return bank.max(0); }
        if !self.confirmed { return 0; }
        self.mine.iter().filter(|c| Some(c.guid) != self.wallet && self.ids.iter().any(|&(parent, id)|
            parent == c.parent && !matches!(id, 0 | WALLET | bank_pay::SECONDARY)))
            .fold(0i64, |balance, c| balance.saturating_add(c.count.max(0)))
    }

    fn wallet_cash(&self) -> Option<Item> {
        let guid = self.wallet?;
        let w = self.mine.iter().find(|c| c.guid == guid)?;
        (w.id == CASH && w.slot == CASH_SLOT && self.pocket == w.count
            && self.ids.contains(&(w.parent, WALLET))).then_some(*w)
    }

    fn wallet_only(&self) -> Option<Item> {
        if self.mine.len() != 1 { return None; }
        self.wallet_cash()
    }

    fn over_limit_wallet(&self) -> Option<Item> {
        if self.pocket <= WALLET_CAP { return None; }
        self.wallet_cash()
    }

    fn can_receive(&self, c: &Item) -> bool {
        let id = self.ids.iter().find(|x| x.0 == c.parent).map_or(0, |x| x.1);
        if id == bank_pay::SECONDARY { return false; }
        // A known limit applies to ordinary accounts. Crowded accounts
        // retain the legacy native path with its own per-stack limits.
        if self.crowded(c) { return true; }
        let cap = if Some(c.guid) == self.wallet { WALLET_CAP } else { cap_of(id).unwrap_or(STACK_MOST) };
        self.account_total(c) < cap
    }

    // A full change destination says nothing about the payer. Retire
    // that parent and slot for this payment only, then try the same payer.
    fn give_into(&self, full: &[Place]) -> Option<Item> {
        let ok = |c: &Item| !full.contains(&(c.parent, c.slot)) && self.can_receive(c);
        self.into.iter().copied().find(|c| !self.crowded(c) && ok(c))
            .or_else(|| self.into.iter().copied().find(ok))
            .or_else(|| self.mine.iter().copied().find(|c| Some(c.guid) == self.wallet && ok(c)))
            // A full wallet can pay itself through the unnamed native payer.
            // The debit makes room for its own change. Never use for income.
            .or_else(|| self.wallet_only().filter(|w| w.count == WALLET_CAP && !full.contains(&(w.parent, w.slot))))
    }

    /// What account `c`'s place holds in all.
    fn account_total(&self, c: &Item) -> i64 {
        self.mine.iter().filter(|m| m.parent == c.parent && m.slot == c.slot).map(|m| m.count).sum()
    }
}

/// The most an account's stack holds, where measured: BuckMe 400,000 (run
/// 110), 33894998 85,000 (run 114), an edited stack 1,500,000 (run 114).
fn cap_of(id: u32) -> Option<i64> {
    match id {
        bank_pay::SECONDARY => Some(0),
        buckme::ID => Some(buckme::NATIVE),
        PRIMARY => Some(PRIMARY_CAP),
        0xdb44_180c => Some(STACK_MOST),
        _ => None,
    }
}

/// The chain of `guid` and its ancestors, the top first (10 levels at most).
///
/// # Safety
/// As `call`.
unsafe fn ancestors(image: usize, inventory: u32, guid: [u32; 4], cache: &mut Vec<([u32; 4], Option<Item>)>) -> Vec<[u32; 4]> {
    let mut chain = vec![guid];
    let mut at = guid;
    for _ in 0..10 {
        let item = match cache.iter().find(|c| c.0 == at) {
            Some(c) => c.1,
            None => {
                // SAFETY: by contract; the read native.
                let i = unsafe { crate::shop::get_item(image, inventory, at) };
                cache.push((at, i));
                i
            }
        };
        let Some(i) = item else { break };
        if i.parent == [0; 4] {
            break;
        }
        chain.push(i.parent);
        at = i.parent;
    }
    chain.reverse();
    chain
}


/// The item id of `g`, through `cache`.
///
/// # Safety
/// As `call`.
unsafe fn item_id(image: usize, inventory: u32, g: [u32; 4], cache: &mut Vec<([u32; 4], Option<Item>)>) -> u32 {
    match cache.iter().find(|c| c.0 == g) {
        Some(c) => c.1.map_or(0, |i| i.id),
        None => {
            // SAFETY: by contract.
            let i = unsafe { crate::shop::get_item(image, inventory, g) };
            cache.push((g, i));
            i.map_or(0, |i| i.id)
        }
    }
}

/// The title's own bank figure for the player, the one its money display
/// shows [D: FUN_140b7c910 -> FUN_140b7c940: the counts of currency_cash in
/// the currency buckets 0x545aa73a and 0x3cc9bcdc of the local player's
/// entity, FUN_140b1ef00; each bucket's walk starts at the current
/// character's root, FUN_142eb7690]. The addresses were first seen in a
/// read-only reference's comment and checked in our own decompile (all11-13).
const PLAYER_INFO: Addr = Addr(0xab5_6e38);
const ENTITY_OF: Addr = Addr(0x50a_b0d0);
const BUCKET_COUNT: Addr = Addr(0xb1_ef00);
const BANK_FIGURE: Addr = Addr(0xb7_c910);
const BUCKETS: [u32; 2] = [0x545a_a73a, 0x3cc9_bcdc];
/// Their first bytes in this build (our Ghidra listing).
const PROLOGUES: [(Addr, &[u8]); 3] = [
    (BANK_FIGURE, &[0x48, 0x83, 0xec, 0x28, 0x48, 0x8b, 0x05, 0x1d, 0xa5, 0xfd, 0x09, 0x48]),
    (BUCKET_COUNT, &[0x56, 0x57, 0x53, 0x48, 0x81, 0xec, 0xa0, 0x00, 0x00, 0x00]),
    (ENTITY_OF, &[0x48, 0x83, 0xec, 0x28, 0xe8, 0x17, 0x00, 0x00, 0x00]),
];

/// The player's two bank buckets as the title counts them, or None.
///
/// # Safety
/// As `call`.
pub(crate) unsafe fn shown_bank(image: usize) -> Option<[i64; 2]> {
    // SAFETY: by contract. The observation never outlives the lock.
    unsafe { with_bank(image, |_, amounts| amounts) }
}

// Share one lock and entity lookup between the HUD total and account
// enumeration. Callers may not invoke inventory natives while locked.
unsafe fn with_bank<T>(image: usize, inspect: impl FnOnce(usize, [i64; 2]) -> T) -> Option<T> {
    type EntityOf = unsafe extern "win64" fn(u32) -> usize;
    type BucketCount = unsafe extern "win64" fn(usize, u32, u32) -> i64;
    type Lock = unsafe extern "win64" fn(usize);
    static OK: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let ok = *OK.get_or_init(|| {
        let bad: Vec<String> = PROLOGUES.iter().filter(|(at, b)| read(image + *at, b.len()).as_deref() != Some(*b)).map(|(at, _)| format!("{at:#x}")).collect();
        if !bad.is_empty() {
            tracing::warn!("money: the bank figure is not read: this build differs at {bad:?}");
        }
        bad.is_empty()
    });
    if !ok {
        return None;
    }
    let info = read_u64(image + PLAYER_INFO)? as usize;
    if info == 0 || image + LOCK == 0 || image + UNLOCK == 0 || image + COMMAND_LOCK == 0 {
        return None;
    }
    let handle = read(info.checked_add(0x9c)?, 4).map(|b| u32_at(&b, 0))?;
    // SAFETY: functions of this build with these shapes (checked above);
    // the counts under the command lock, as COUNT_WITH_ITEMID takes them.
    unsafe {
        let entity_of: EntityOf = std::mem::transmute(image + ENTITY_OF);
        let count: BucketCount = std::mem::transmute(image + BUCKET_COUNT);
        let lock: Lock = std::mem::transmute(image + LOCK);
        let unlock: Lock = std::mem::transmute(image + UNLOCK);
        lock(image + COMMAND_LOCK);
        let entity = entity_of(handle);
        let r = (entity != 0).then(|| inspect(entity, [count(entity, CASH, BUCKETS[0]), count(entity, CASH, BUCKETS[1])]));
        unlock(image + COMMAND_LOCK);
        r
    }
}

/// Runs 117/129: the primary bucket is under one character's bank holder,
/// the secondary is item 72151ac3. Never drop an alternative on a failed read.
fn bank_pair_matches(primary: u32, secondary: u32, items: &[Option<Item>]) -> Option<bool> {
    let mut holder = None;
    for (i, item) in items.iter().enumerate() {
        if (primary | secondary) >> i & 1 == 0 {
            continue;
        }
        let account = (*item)?;
        if account.id == 0 || account.parent == [0; 4] {
            return None;
        }
        let second = secondary >> i & 1 != 0;
        if second != (account.id == bank_pay::SECONDARY) {
            return Some(false);
        }
        if !second && *holder.get_or_insert(account.parent) != account.parent {
            return Some(false);
        }
    }
    Some(true)
}

#[test]
fn bank_character_chain_rejects_missing_and_cycles() {
    let a = [1; 4];
    let b = [2; 4];
    let item = |guid, parent, id| Item { guid, parent, id, count: 1, slot: 0 };
    let mut cache = vec![(a, Some(item(a, b, 10))), (b, Some(item(b, [0; 4], 0x4f31_c2d3)))];
    assert_eq!(character_of(a, &cache), Some(b));
    cache[1].1.as_mut().unwrap().id = 10;
    cache[1].1.as_mut().unwrap().parent = a;
    assert_eq!(character_of(a, &cache), None);
    cache.pop();
    assert_eq!(character_of(a, &cache), None);
}

#[test]
fn bank_ambiguity_requires_resolved_character_chains() {
    let g = |n: u32| [0x8000_0000, 0, 0, n];
    let item = |guid, parent, id, count| Item { guid, parent, id, count, slot: 1 };
    let mut all = Vec::new();
    let mut ids = Vec::new();
    let mut cache = Vec::new();
    for (n, amount, holder) in [(1, 85_000, 11), (2, 15_000, 11), (3, 95_000, 12), (4, 5_000, 12)] {
        let account = item(g(n), g(holder), 100 + n, 1);
        all.push(item(g(100 + n), g(n), CASH, amount));
        ids.push((g(n), 100 + n));
        cache.push((g(n), Some(account)));
    }
    for (holder, character) in [(11, 21), (12, 22)] {
        cache.push((g(holder), Some(item(g(holder), g(character), 77, 1))));
        cache.push((g(character), Some(item(g(character), [0; 4], 0x4f31_c2d3, 1))));
    }
    assert!(bank_accounts([100_000, 0], &all, &ids, &cache, true, None).is_none());
    let (chosen, _) = bank_accounts([100_000, 0], &all, &ids, &cache, true, Some(g(21))).unwrap();
    assert_eq!(chosen, vec![g(1), g(2)]);
    cache.retain(|(key, _)| *key != g(12));
    assert!(bank_accounts([100_000, 0], &all, &ids, &cache, true, Some(g(21))).is_none());
}

#[test]
fn bank_reload_equal_balances() {
    let account = |id, holder| Some(Item { id, parent: [holder; 4], guid: [0; 4], count: 1, slot: 0 });
    // $1,500,006 + $2: both characters have a $400,000 account, and two accounts hold $2.
    let mut items = [
        account(0x3389_4998, 1), account(buckme::ID, 1), account(0xdb44_180c, 1),
        account(0xa61b_8949, 2), account(0x7215_1ac3, 3),
    ];
    assert_eq!(bank_pair_matches(0b00111, 0b10000, &items), Some(true));
    assert_eq!(bank_pair_matches(0b01101, 0b10000, &items), Some(false));
    assert_eq!(bank_pair_matches(0b10110, 0b00001, &items), Some(false));
    items[3] = None;
    assert_eq!(bank_pair_matches(0b01101, 0b10000, &items), None);
}

// Follow only resolved inventory items. A missing link cannot establish ownership.
fn character_of(mut guid: [u32; 4], cache: &[([u32; 4], Option<Item>)]) -> Option<[u32; 4]> {
    let mut seen = Vec::new();
    for _ in 0..16 {
        if guid == [0; 4] || seen.contains(&guid) { return None; }
        seen.push(guid);
        let item = cache.iter().find(|(key, _)| *key == guid)?.1?;
        if item.guid != guid { return None; }
        if item.id == 0x4f31_c2d3 { return Some(guid); }
        guid = item.parent;
    }
    None
}

fn bank_accounts([a, b]: [i64; 2], all: &[Item], parents: &[([u32; 4], u32)], cache: &[([u32; 4], Option<Item>)], require_holder: bool, active: Option<[u32; 4]>) -> Option<(Vec<[u32; 4]>, String)> {
    // Each account: what it may count for (all its stacks, or one of them).
    let accounts: Vec<([u32; 4], Vec<i64>)> = parents
        .iter()
        .filter(|p| p.1 != WALLET)
        .map(|p| {
            let counts: Vec<i64> = all.iter().filter(|c| c.parent == p.0).map(|c| c.count).collect();
            let mut ways = vec![counts.iter().sum::<i64>()];
            if counts.len() > 1 {
                ways.extend(counts.iter().copied());
            }
            ways.sort_unstable();
            ways.dedup();
            (p.0, ways)
        })
        .collect();
    if accounts.len() > 24 {
        return None;
    }
    // Every set of accounts (a bit mask) whose counts can add up to `want`,
    // none of them in `avoid`. Collect one extra result to detect truncation.
    const LIMIT: usize = 16;
    fn find(accounts: &[([u32; 4], Vec<i64>)], at: usize, want: i64, mask: u32, avoid: u32, out: &mut Vec<u32>) {
        if out.len() > LIMIT || want < 0 {
            return;
        }
        if want == 0 {
            out.push(mask);
            return;
        }
        if at == accounts.len() {
            return;
        }
        find(accounts, at + 1, want, mask, avoid, out);
        if avoid >> at & 1 == 0 {
            for w in &accounts[at].1 {
                find(accounts, at + 1, want - w, mask | 1 << at, avoid, out);
            }
        }
    }
    let mut pairs = Vec::new();
    let mut first = Vec::new();
    find(&accounts, 0, a, 0, 0, &mut first);
    if first.len() > LIMIT {
        return None;
    }
    for ma in first {
        let mut second = Vec::new();
        find(&accounts, 0, b, 0, ma, &mut second);
        if second.len() > LIMIT {
            return None;
        }
        pairs.extend(second.into_iter().map(|mb| (ma, mb)));
    }
    let mut picks: Vec<u32> = pairs.iter().map(|&(ma, mb)| ma | mb).collect();
    picks.sort_unstable();
    picks.dedup();
    // A direct account write needs the holder and primary/secondary split
    // even if there is only one possible union of both buckets.
    // A unique sum can still put pending money on the wrong side.
    if require_holder || picks.len() > 1 || active.is_some() || b != 0
        || parents.iter().any(|&(_, id)| id == bank_pay::SECONDARY) {
        let items: Vec<_> = accounts.iter().map(|(g, _)| cache.iter().find(|c| c.0 == *g).and_then(|c| c.1)).collect();
        picks.clear();
        for (ma, mb) in pairs {
            // A resolved character chain may eliminate another character's
            // primary bucket. Unresolved chains remain possible alternatives.
            if let Some(active) = active {
                let foreign = accounts.iter().enumerate().any(|(i, (guid, _))| {
                    ma >> i & 1 != 0 && character_of(*guid, cache).is_some_and(|owner| owner != active)
                });
                if foreign { continue; }
            }
            if bank_pair_matches(ma, mb, &items)? && !picks.contains(&(ma | mb)) {
                picks.push(ma | mb);
            }
        }
    }
    let figure = format!("the title's bank figure {} (buckets {} + {})", money(a + b), money(a), money(b));
    static SAID: Mutex<Option<(i64, i64)>> = Mutex::new(None);
    if picks.len() != 1 {
        let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
        if *said != Some((a, b)) {
            tracing::warn!("money: {figure}: {} ways to choose the accounts that make it up among {:?}", picks.len(), accounts.iter().map(|x| (format!("{:08x}:{:08x}", x.0[2], x.0[3]), x.1.iter().take(3).collect::<Vec<_>>())).collect::<Vec<_>>());
            *said = Some((a, b));
        }
        return None;
    }
    let m = picks[0];
    if let Some(owner) = active {
        // Eliminating one known foreign group does not prove an unknown one.
        for (i, (guid, _)) in accounts.iter().enumerate() {
            if m >> i & 1 != 0 && character_of(*guid, cache) != Some(owner) { return None; }
        }
    }
    let chosen: Vec<[u32; 4]> = accounts.iter().enumerate().filter(|(i, _)| m >> i & 1 == 1).map(|x| x.1 .0).collect();
    let ids: Vec<String> = parents.iter().filter(|p| chosen.contains(&p.0)).map(|p| format!("{:08x}", p.1)).collect();
    Some((chosen, format!("by the bank figure: the title's two bank buckets are the accounts {ids:?}")))
}

/// Use a unique bank match or independent evidence from the game's own
/// bank paths. Unresolved accounts must stay out of both payer and income lists.
///
/// # Safety
/// As `call`.
unsafe fn purse(image: usize, inventory: u32, all: &[Item]) -> Purse {
    // SAFETY: by contract, throughout.
    unsafe {
        let pocket = call(image + COUNT_WITH_ITEMID, &[u64::from(inventory), u64::from(CASH), 0])[0] as i64;
        let mut cache = Vec::new();
        let mut parents: Vec<([u32; 4], u32)> = Vec::new();
        for c in all {
            if !parents.iter().any(|p| p.0 == c.parent) {
                let id = item_id(image, inventory, c.parent, &mut cache);
                parents.push((c.parent, id));
            }
        }
        // Resolve the wallet independently of the bank display. Choosing
        // the first stack with the same count can select a bank or the
        // other protagonist's wallet immediately after a trainer edit.
        let wallet = unique_wallet(all, pocket).filter(|w| parents.contains(&(w.parent, WALLET)));
        let mut mine_parents: Vec<[u32; 4]> = Vec::new();
        let mut how = "no wallet found".to_owned();
        // 1. The accounts whose sum is the title's own bank figure.
        let shown = shown_bank(image);
        let mut bank = shown.and_then(|b| bank_accounts(b, all, &parents, &cache, false, None));
        if bank.is_none() && let Some(buckets) = shown {
            bank = bank_paths::resolve(image, inventory, buckets, all, &cache);
            if bank.is_none() && let Some(w) = wallet {
                let _ = ancestors(image, inventory, w.parent, &mut cache);
                if let Some(active) = character_of(w.parent, &cache) {
                    for (parent, _) in &parents {
                        let _ = ancestors(image, inventory, *parent, &mut cache);
                    }
                    bank = bank_accounts(buckets, all, &parents, &cache, true, Some(active));
                }
            }
        }
        let verified = bank.is_some();
        if let Some(found) = bank {
            how = found.1;
            mine_parents = found.0;
            if let Some(w) = wallet {
                mine_parents.push(w.parent);
            }
        } else if let Some(w) = wallet {
            mine_parents.push(w.parent);
            how = "by the verified wallet only; bank owner unconfirmed".to_owned();
        }
        payment_purse(all, parents, &mine_parents, wallet, verified, how)
    }
}

// The second bank bucket holds pending transfers. Retain the full snapshot
// and account IDs for ownership, save matching and debit readback. Exclude
// pending funds before deriving any payer, change, income or refund list.
// A posted transfer becomes available naturally on the next bank sample.
fn payment_purse(
    all: &[Item],
    parents: Vec<([u32; 4], u32)>,
    mine_parents: &[[u32; 4]],
    wallet: Option<Item>,
    verified: bool,
    how: String,
) -> Purse {
    let mine: Vec<Item> = all.iter().copied().filter(|c| {
        c.count > 0 && mine_parents.contains(&c.parent)
            && parents.iter().any(|&(g, id)| g == c.parent && !matches!(id, 0 | bank_pay::SECONDARY))
    }).collect();
    let mut places: Vec<(([u32; 4], u32), usize)> = Vec::new();
    for c in &mine {
        match places.iter_mut().find(|x| x.0 == (c.parent, c.slot)) {
            Some(x) => x.1 += 1,
            None => places.push(((c.parent, c.slot), 1)),
        }
    }
    let crowded: Vec<([u32; 4], u32)> = places.iter().filter(|x| x.1 >= 10).map(|x| x.0).collect();
    // Income: one stack per account (not the wallet: it holds $20,000 at
    // most, run 106), the accounts of the save's own stacks first,
    // fullest first.
    let mut accounts: Vec<(Item, i64, bool)> = Vec::new();
    for c in &mine {
        if wallet.is_some_and(|w| w.parent == c.parent) {
            continue;
        }
        let own = !crowded.contains(&(c.parent, c.slot));
        match accounts.iter_mut().find(|a| a.0.parent == c.parent && a.0.slot == c.slot) {
            Some(a) => {
                a.1 += c.count;
                a.2 &= own;
            }
            None => accounts.push((*c, c.count, own)),
        }
    }
    accounts.sort_by_key(|a| (std::cmp::Reverse(a.2), std::cmp::Reverse(a.1)));
    static LOGGED: Mutex<String> = Mutex::new(String::new());
    let mut logged = LOGGED.lock().unwrap_or_else(|e| e.into_inner());
    if *logged != how {
        tracing::info!(
            "money: the player's money found {how}: {} settled stacks, {} including wallet; accounts for income in turn {:?}",
            mine.len(),
            money(total(&mine)),
            accounts.iter().map(|a| (format!("{:08x}:{:08x}", a.0.parent[2], a.0.parent[3]), a.1)).collect::<Vec<_>>()
        );
        *logged = how;
    }
    // With no account (the earliest save, run 118: $427 in the wallet and
    // no bank), income goes into the wallet's place.
    let mut into: Vec<Item> = accounts.into_iter().map(|a| a.0).collect();
    if into.is_empty() {
        into.extend(wallet);
    }
    let mut result = Purse { confirmed: verified, into, mine, wallet: wallet.map(|w| w.guid), pocket: wallet.map_or(0, |w| w.count), ids: parents, crowded };
    result.restrict_fallback(all);
    result
}
// The wallet parent and slot were measured independently of stack GUIDs
// (runs 114 and 129). A balance match alone cannot authorise a debit.
fn unique_wallet(all: &[Item], pocket: i64) -> Option<Item> {
    // An unrelated account may have the exact same number of dollars.
    // Two carried stacks with the same count remain ambiguous.
    let mut matches = all.iter().filter(|c| c.count == pocket && c.slot == CASH_SLOT);
    let c = *matches.next()?;
    (pocket > 0 && matches.next().is_none() && c.id == CASH
        && c.guid[0] == 0x8000_0000 && c.parent[0] == 0x8000_0000
        && all.iter().filter(|other| other.parent == c.parent).count() == 1).then_some(c)
}

fn same_cash(a: Item, b: Item) -> bool {
    a.guid == b.guid && a.parent == b.parent && a.id == b.id && a.slot == b.slot && a.count == b.count
}

// Verify every cash stack, including both characters' bank accounts.
fn exact_cash(mut expected: Vec<Item>, after: &[Item]) -> bool {
    if expected.len() != after.len() { return false; }
    let mut got = after.to_vec();
    expected.sort_unstable_by_key(|c| c.guid);
    got.sort_unstable_by_key(|c| c.guid);
    expected.into_iter().zip(got).all(|(a, b)| same_cash(a, b))
}

// A receipt may only reverse this exact purchase, on this save and inventory.
#[derive(Clone, Copy)]
struct WalletChange {
    cash: Item,
    after: i64,
    save: u64,
    inventory: u32,
}

impl WalletChange {
    fn debit(p: &Purse, price: u32, save: u64, inventory: u32) -> Option<Self> {
        let cash = p.over_limit_wallet()?;
        if price == 0 || i64::from(price) >= cash.count { return None; }
        // Preserve extended BuckMe as the first single-source payment.
        // Otherwise use one complete checked wallet debit before asking
        // the game for any native part or a $1 change destination.
        if buckme::account(p).and_then(|c| buckme::change(c.count, Ask::Charge(price))) == Some(-i64::from(price)) {
            return None;
        }
        Some(Self { cash, after: cash.count - i64::from(price), save, inventory })
    }

    fn reverse(self, ask: Ask, save: u64, inventory: u32) -> Option<Self> {
        (self.save == save && self.inventory == inventory &&
            matches!(ask, Ask::Income(n) if i64::from(n) == self.cash.count - self.after))
            .then_some(Self { cash: Item { count: self.after, ..self.cash }, after: self.cash.count, ..self })
    }

    fn matches_source(self, all: &[Item]) -> bool {
        if self.after < self.cash.count {
            return unique_wallet(all, self.cash.count).is_some_and(|w| same_cash(w, self.cash));
        }
        // A debit may bring the wallet down to the exact amount held in
        // another stack. Only a receipt can reverse a debit, and it names
        // the original wallet. Never select a refund target by amount.
        let mut source = all.iter().filter(|w| w.guid == self.cash.guid || w.parent == self.cash.parent);
        self.after > self.cash.count && source.next().is_some_and(|w| same_cash(*w, self.cash))
            && source.next().is_none()
    }

    fn exact(self, before: &[Item], after: &[Item]) -> bool {
        let mut expected = before.to_vec();
        let Some(w) = expected.iter_mut().find(|c| same_cash(**c, self.cash)) else { return false };
        w.count = self.after;
        exact_cash(expected, after)
    }

    /// # Safety
    /// As start, on the active inventory's script thread with JOB held.
    unsafe fn verified(self, image: usize, count: i64) -> bool {
        let inventory = self.inventory;
        // SAFETY: only IDs from the current inventory. COUNT_WITH_ITEMID
        // reads the active player's wallet, never the bank.
        unsafe {
            let current = crate::shop::get_item(image, inventory, self.cash.guid);
            let parent = crate::shop::get_item(image, inventory, self.cash.parent);
            let pocket = call(image + COUNT_WITH_ITEMID, &[u64::from(inventory), u64::from(CASH), 0])[0] as i64;
            self.save == crate::modsave::generation() && pocket == count &&
            current.is_some_and(|c| same_cash(c, Item { count, ..self.cash })) &&
            parent.is_some_and(|w| w.id == WALLET && w.guid == self.cash.parent && w.parent != [0; 4])
        }
    }
}

static REFUND: Mutex<Option<WalletChange>> = Mutex::new(None);
static UNCERTAIN: Mutex<Option<u64>> = Mutex::new(None);
const CHECK_CASH: &str = "Check your cash before continuing. Reload your save.";

// The title refused an oversized 33894998 payer (0x59cd03f1, run
// 110519) and the normal split then spent the owner's other accounts.
// Admit one complete debit before starting any native request.
fn primary_candidate(p: &Purse, ask: Ask, who: &str) -> Option<(Item, u32)> {
    let Ask::Charge(price) = ask else { return None };
    if price == 0 || who == "a save after sleeping" || !p.confirmed
        || buckme::account(p).and_then(|c| buckme::change(c.count, ask)) == Some(-i64::from(price)) {
        return None;
    }
    let c = p.mine.iter().copied().find(|c| c.count > PRIMARY_CAP && c.count > i64::from(price)
        && p.ids.contains(&(c.parent, PRIMARY)))?;
    Some((c, price))
}

#[derive(Clone, Copy)]
struct PrimaryChange {
    cash: Item,
    after: i64,
    buckets: [i64; 2],
    holder: [u32; 4],
    inventory: u32,
    save: u64,
}

impl PrimaryChange {
    fn delta(self) -> i64 {
        self.after - self.cash.count
    }

    fn final_buckets(self) -> Option<[i64; 2]> {
        Some([self.buckets[0].checked_add(self.delta())?, self.buckets[1]])
    }

    // Only the original debit can be reversed. Keep the credit as a spent
    // receipt until the next shop purchase, so a replay cannot become income.
    fn refund(self, ask: Ask, inventory: u32, save: u64) -> Option<Self> {
        if self.save != save || self.inventory != inventory || self.delta() >= 0
            || !matches!(ask, Ask::Income(n) if i64::from(n) == -self.delta()) { return None; }
        Some(Self {
            cash: Item { count: self.after, ..self.cash }, after: self.cash.count,
            buckets: self.final_buckets()?, ..self
        })
    }

    // No inventory-tree fallback. Require a unique cash item, account and
    // matching active primary bucket with the actual parent items resolved.
    fn proven(self, all: &[Item], ids: &[([u32; 4], u32)], cache: &[([u32; 4], Option<Item>)]) -> bool {
        let c = self.cash;
        if c.id != CASH || c.slot != PRIMARY_CASH_SLOT || c.count < 1 || self.after < 1
            || c.guid[0] != 0x8000_0000 || c.parent[0] != 0x8000_0000
            || self.buckets[0] < c.count || self.buckets[1] < 0 || self.holder == [0; 4]
            || !ids.contains(&(c.parent, PRIMARY)) || ids.iter().filter(|p| p.1 == PRIMARY).count() != 1
            || all.iter().filter(|s| s.guid == c.guid || s.parent == c.parent).count() != 1
            || !all.iter().any(|s| same_cash(*s, c))
            || ids.len() != cache.len() || ids.iter().zip(cache).any(|(&(guid, id), &(key, item))| {
                guid != key || id == 0 || !item.is_some_and(|v| v.guid == guid && v.id == id
                    && (id != PRIMARY || (v.parent == self.holder && v.slot == 0x58dd_14da)))
            }) { return false; }
        bank_accounts(self.buckets, all, ids, cache, true, None)
            .is_some_and(|(active, _)| active.contains(&c.parent))
    }

    /// # Safety
    /// As start, under JOB on the script thread.
    unsafe fn verified(self, image: usize, count: i64, buckets: [i64; 2]) -> bool {
        let c = self.cash;
        let inv = self.inventory;
        // SAFETY: only the current inventory's observed GUIDs are queried.
        unsafe {
            let Some(top) = top_item(image, inv) else { return false };
            let Some(holder) = crate::shop::get_item(image, inv, self.holder) else { return false };
            let Some(bank) = crate::shop::get_item(image, inv, c.parent) else { return false };
            holder.guid == self.holder && holder.id == 0x33d9_3b8c && holder.parent == top && holder.slot == 0xc83a_e766
                && bank.guid == c.parent && bank.id == PRIMARY && bank.parent == self.holder && bank.slot == 0x58dd_14da
                && find(image, inv, c.parent, CASH, c.slot) == Some(c.guid)
                && crate::shop::get_item(image, inv, c.guid).is_some_and(|s| same_cash(s, Item { count, ..c }))
                && shown_bank(image) == Some(buckets) && crate::modsave::ready() && crate::modsave::generation() == self.save
        }
    }
}

static PRIMARY_RECEIPT: Mutex<Option<PrimaryChange>> = Mutex::new(None);

// The parked dealer has one outstanding order. Keep its edited-account
// receipts separate while the player can leave and use the regular shop.
pub(crate) const DEALER_PURCHASE: &str = "a dealer purchase";
pub(crate) const DEALER_REFUND: &str = "a dealer refund";
static DEALER_PRIMARY: Mutex<Option<PrimaryChange>> = Mutex::new(None);
static DEALER_WALLET: Mutex<Option<WalletChange>> = Mutex::new(None);
fn receipts(who: &str) -> (&str, &'static Mutex<Option<PrimaryChange>>, &'static Mutex<Option<WalletChange>>) {
    match who {
        DEALER_PURCHASE => ("a shop purchase", &DEALER_PRIMARY, &DEALER_WALLET),
        DEALER_REFUND => ("a refund", &DEALER_PRIMARY, &DEALER_WALLET),
        _ => (who, &PRIMARY_RECEIPT, &REFUND),
    }
}

#[test]
fn counter_return_does_not_consume_a_phone_receipt() {
    let (charge, primary, wallet) = receipts(DEALER_PURCHASE);
    let (refund, undo, reverse) = receipts(DEALER_REFUND);
    assert_eq!((charge, refund), ("a shop purchase", "a refund"));
    assert!(std::ptr::eq(primary, undo) && std::ptr::eq(wallet, reverse));
    assert!(!std::ptr::eq(primary, receipts(charge).1));
    assert!(!std::ptr::eq(wallet, receipts(refund).2));
}

/// # Safety
/// As start. JOB is held and the wallet route has already declined.
unsafe fn primary_payment(image: usize, inventory: u32, p: &Purse, all: &[Item], ask: Ask, who: &str) -> Result<Option<i64>, String> {
    let (who, primary, _) = receipts(who);
    let mut receipt = primary.lock().unwrap_or_else(|e| e.into_inner());
    let save = crate::modsave::generation();
    // SAFETY: start supplied the current inventory and its full cash snapshot.
    unsafe {
        let change = if who == "a refund" {
            let Some(original) = *receipt else { return Ok(None) };
            original.refund(ask, inventory, save).ok_or(AMBIGUOUS)?
        } else {
            let Some((cash, price)) = primary_candidate(p, ask, who) else { return Ok(None) };
            let holder = crate::shop::get_item(image, inventory, cash.parent).ok_or(AMBIGUOUS)?.parent;
            PrimaryChange { cash, after: cash.count - i64::from(price), buckets: shown_bank(image).ok_or(AMBIGUOUS)?, holder, inventory, save }
        };
        let cache = p.ids.iter().map(|&(g, _)| (g, crate::shop::get_item(image, inventory, g))).collect::<Vec<_>>();
        let c = change.cash;
        let after = change.final_buckets().ok_or(AMBIGUOUS)?;
        if !p.confirmed || !p.mine.iter().any(|s| same_cash(*s, c)) || !change.proven(all, &p.ids, &cache) {
            return Err(AMBIGUOUS.into());
        }
        let mut expected = all.to_vec();
        expected.iter_mut().find(|s| same_cash(**s, c)).ok_or(AMBIGUOUS)?.count = change.after;
        // A shop that cannot deliver must be able to prove the same owner
        // after the debit. Reject a projected tie before moving any cash.
        if who == "a shop purchase" && let Ask::Charge(price) = ask
            && !change.refund(Ask::Income(price), inventory, save).is_some_and(|undo| undo.proven(&expected, &p.ids, &cache)) {
            return Err(AMBIGUOUS.into());
        }
        if !exact_cash(all.to_vec(), &stacks(image, inventory)) || !change.verified(image, c.count, change.buckets)
            || cell_for_cash(image, inventory, &c, Some(change.after)).is_none() {
            return Err(AMBIGUOUS.into());
        }
        if !change.verified(image, change.after, after) || !exact_cash(expected, &stacks(image, inventory)) {
            *UNCERTAIN.lock().unwrap_or_else(|e| e.into_inner()) = Some(save);
            tracing::error!("money: primary account readback failed for {who}, payment stopped");
            return Err(CHECK_CASH.into());
        }
        if matches!(who, "a shop purchase" | "a refund") { *receipt = Some(change); }
        Ok(Some(change.delta()))
    }
}

/// The ordinary income request can spill into other accounts and the
/// wallet. Daily legal takings have exactly one permitted destination.
///
/// # Safety
/// As start. Called between requests in modsave's idle sample with its
/// write guard held, on the script thread with the current inventory.
pub(crate) unsafe fn deposit_business(image: usize, inventory: u32, all: &[Item], due: u64) -> Option<(u32, Vec<Item>)> {
    let job = JOB.try_lock().ok()?;
    let save = crate::modsave::generation();
    if daily::busy() || vault::busy() || job.is_some() || *UNCERTAIN.lock().unwrap_or_else(|e| e.into_inner()) == Some(save) { return None; }
    // SAFETY: the idle script thread owns this inventory and money guard.
    let p = unsafe { purse(image, inventory, all) };
    let c = buckme::account(&p)?;
    let paid = buckme::daily_amount(c.count, due);
    if paid == 0 || c.guid[0] != 0x8000_0000 || c.parent[0] != 0x8000_0000
        || all.iter().filter(|a| a.guid == c.guid || a.parent == c.parent).count() != 1 {
        return None;
    }
    let mut expected = all.to_vec();
    let updated = c.count + i64::from(paid);
    expected.iter_mut().find(|a| same_cash(**a, c))?.count = updated;
    // SAFETY: apply rechecks the account, stack and count at the write.
    // A balance above the native limit needs a unique save record too.
    unsafe {
        if !buckme::can_save(image, inventory, &expected, Item { count: updated, ..c })
            || !buckme::apply(image, inventory, c, i64::from(paid)) { return None; }
        let after = stacks(image, inventory);
        if !exact_cash(expected, &after) || crate::modsave::generation() != save {
            *UNCERTAIN.lock().unwrap_or_else(|e| e.into_inner()) = Some(save);
            tracing::error!("money: BuckMe daily deposit readback failed, payments stopped");
            larp_hle::settings::shop::status(CHECK_CASH);
            return None;
        }
        Some((paid, after))
    }
}

/// # Safety
/// As start. The caller holds JOB. A failed readback after a write must
/// never fall through to another charge or a second payment route.
unsafe fn wallet_payment(image: usize, inventory: u32, p: &Purse, all: &[Item], ask: Ask, who: &str) -> Result<Option<i64>, String> {
    let save = crate::modsave::generation();
    if *UNCERTAIN.lock().unwrap_or_else(|e| e.into_inner()) == Some(save) {
        return Err(CHECK_CASH.into());
    }
    let (who, _, wallet) = receipts(who);
    let mut receipt = wallet.lock().unwrap_or_else(|e| e.into_inner());
    let change = if who == "a refund" {
        let Some(previous) = receipt.take() else { return Ok(None) };
        previous.reverse(ask, save, inventory).ok_or(AMBIGUOUS)?
    } else {
        if who == "a shop purchase" { *receipt = None; }
        if p.over_limit_wallet().is_none() || ask == Ask::Charge(0) { return Ok(None); }
        let debit = match ask {
            Ask::Charge(price) if who != "a save after sleeping" => WalletChange::debit(p, price, save, inventory),
            _ => None,
        };
        let Some(debit) = debit else {
            // Income, the native save request and bank-backed purchases
            // retain their existing route. No funds have moved yet.
            return if p.wallet_only().is_some() { Err(AMBIGUOUS.into()) } else { Ok(None) };
        };
        debit
    };
    let c = change.cash;
    // SAFETY: check the entire census, fresh parent, cash item and
    // carried amount. The lock rechecks the expected count at the write.
    unsafe {
        if !change.matches_source(all)
            || !change.verified(image, c.count)
            || cell_for_cash(image, inventory, &c, Some(change.after)).is_none() {
            return Err(AMBIGUOUS.into());
        }
        let after = stacks(image, inventory);
        if !change.verified(image, change.after) || !change.exact(all, &after) {
            *UNCERTAIN.lock().unwrap_or_else(|e| e.into_inner()) = Some(save);
            tracing::error!("money: wallet readback failed for {who}, payment stopped");
            return Err(CHECK_CASH.into());
        }
    }
    if who == "a shop purchase" { *receipt = Some(change); }
    Ok(Some(change.after - c.count))
}

/// The add request for `count` of currency_cash with our cost `cost`, put
/// beside `best` (a stack: its parent and slot), paid by `payers` (none:
/// nothing paid).
///
/// # Safety
/// As `call`.
unsafe fn cash_request(image: usize, inventory: u32, count: u32, cost: u32, best: Option<Item>, payers: &[[u32; 4]]) -> Result<u64, String> {
    let Some(best) = best else {
        return Err("No bank account found. Nothing was taken.".into());
    };
    let request_struct = crate::shop::add_struct_paid(CASH, count, best.parent, best.slot, cost, payers);
    // SAFETY: by contract; the struct is ours and lives on.
    let request = unsafe { call(image + crate::shop::ADD_REQUEST, &[u64::from(inventory), request_struct as u64]) }[0] & 0xffff_ffff;
    tracing::info!(
        "money: add request {request:#x}: {count} of currency_cash, cost {}, into {:08x}:{:08x} slot {:08x} (beside stack {:08x}:{:08x} of {}), paid by {}",
        if cost == CHARGE_KEY { "CHARGE" } else { "INCOME" },
        best.parent[2],
        best.parent[3],
        best.slot,
        best.guid[2],
        best.guid[3],
        best.count,
        if payers.is_empty() { "none".to_owned() } else { payers.iter().map(|g| format!("{:08x}:{:08x}", g[2], g[3])).collect::<Vec<_>>().join(", ") }
    );
    if request == 0 { Err("The game refused the payment. Nothing was taken.".into()) } else { Ok(request) }
}

/// A charge of `price` paid by `payer` (one stack), $1 of it given back
/// beside `into`.
///
/// # Safety
/// As `call`; the cash costs are lent.
unsafe fn charge_request(image: usize, inventory: u32, price: u32, into: Option<Item>, payer: [u32; 4]) -> Result<u64, String> {
    let at = CHARGE_AMOUNT_AT.load(Ordering::Relaxed);
    if at == 0 {
        return Err("Payments are not ready yet. Try again in a moment.".into());
    }
    // SAFETY: our leaked entry; the title reads it while processing this request.
    unsafe {
        *(at as *mut u32) = price + 1;
        cash_request(image, inventory, 1, CHARGE_KEY, into, &[payer])
    }
}

/// A test's own add request on currency_cash (shopprobe.rs): `count` with
/// our cost `charge` (Some(price): CHARGE taking price + 1) or INCOME
/// (None), beside stack `into`, paid by `payers`. The request id.
///
/// # Safety
/// As `start`.
pub(crate) unsafe fn raw_request(image: usize, inventory: u32, count: u32, charge: Option<u32>, into: Item, payers: &[[u32; 4]]) -> Result<u64, String> {
    // SAFETY: by contract, throughout.
    unsafe {
        if !lent(image) {
            return Err("no cash costs".into());
        }
        let cost = match charge {
            Some(price) => {
                let at = CHARGE_AMOUNT_AT.load(Ordering::Relaxed);
                if at == 0 {
                    return Err("no charge record".into());
                }
                *(at as *mut u32) = price + 1;
                CHARGE_KEY
            }
            None => INCOME_KEY,
        };
        cash_request(image, inventory, if charge.is_some() { 1 } else { count }, cost, Some(into), payers)
    }
}

/// The state and refusal code of request `id`, or None when its record is
/// gone (the title's two lookups, as `shop::request_state`).
///
/// # Safety
/// As `call`.
pub(crate) unsafe fn request_end(image: usize, inventory: u32, id: u64) -> Option<(i32, u32)> {
    // SAFETY: the title's two lookups, which only read; on a script thread.
    unsafe {
        let inventories = *((image + Addr(0xa92_2bd8)) as *const usize);
        let find_inventory: extern "win64" fn(usize, u32) -> usize = std::mem::transmute(image + Addr(0xb4_4d50));
        let find_request: extern "win64" fn(usize, u32) -> usize = std::mem::transmute(image + Addr(0xc3_8260));
        let inv = find_inventory(inventories, inventory);
        if inv == 0 {
            return None;
        }
        let record = find_request(*((inv + 0x10) as *const usize), id as u32);
        (record != 0).then(|| (*((record + 0xec) as *const i32), *((record + 0xc) as *const u32)))
    }
}

// The old rule, for the stacks the title refuses to touch (PLACE_TAKEN)
// only: their money is moved in memory, under the title's command lock, into
// a stack of the same money the title does take (the empire's stand-in wallet
// of runs 180-185). The total does not change; the price is then taken from
// that stack by request.

/// The inventories (`*(image+0xa922bd8)`), FUN_140b44d50(that, id) -> the
/// inventory object, its item map at +0x10, and FUN_145416470(map, key*)
/// -> the item object [D: FUN_143ea7e90]: +0x18 count (i64), +0x38 the
/// definition (+8 its item id).
const INVENTORIES: Addr = Addr(0xa92_2bd8);
const FIND_INVENTORY: Addr = Addr(0xb4_4d50);
const FIND_ITEM: Addr = Addr(0x541_6470);
const FIND_ITEM_PROLOGUE: [u8; 14] = [0x48, 0x83, 0x3a, 0x00, 0x74, 0x18, 0x48, 0x83, 0x7a, 0x08, 0x00, 0x49, 0x89, 0xd0];
const COMMAND_LOCK: Addr = Addr(0xaad_44e0);
const LOCK: Addr = Addr(0x4b40);
const UNLOCK: Addr = Addr(0x4d9_dab0);

fn read_u64(at: usize) -> Option<u64> {
    read(at, 8).map(|b| u64_at(&b, 0))
}

/// This build, and the title function called directly, are what the
/// offsets are for.
fn checked(image: usize) -> bool {
    static OK: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OK.get_or_init(|| {
        let names = crate::shopnames::build_check(image);
        let find = read(image + FIND_ITEM, FIND_ITEM_PROLOGUE.len()).as_deref() == Some(&FIND_ITEM_PROLOGUE[..]);
        if names.is_err() || !find {
            tracing::warn!("money: the count writes are off: build {names:?}, item lookup as expected {find}");
        }
        names.is_ok() && find
    })
}

/// The title's object of cash stack `s`, if it is what it should be: its id
/// is currency_cash and its count the one the inventory native read.
///
/// # Safety
/// As `call`.
unsafe fn cash_object(image: usize, inventory: u32, s: &Item) -> Option<usize> {
    unsafe { cell_for_cash(image, inventory, s, None) }
}

/// Verify the currency, identity and starting balance under one command
/// lock. Only verified account and over-limit wallet changes replace a count.
unsafe fn cell_for_cash(image: usize, inventory: u32, s: &Item, replacement: Option<i64>) -> Option<usize> {
    type FindInventory = unsafe extern "win64" fn(usize, u32) -> usize;
    type FindItem = unsafe extern "win64" fn(usize, *const u64) -> usize;
    type Lock = unsafe extern "win64" fn(usize);
    if !checked(image) {
        return None;
    }
    // The lookup's key [D: FUN_1410ff7b0]: the GUID's words as two u64s.
    let key = [u64::from(s.guid[0]) << 32 | u64::from(s.guid[1]), u64::from(s.guid[2]) << 32 | u64::from(s.guid[3])];
    // SAFETY: functions of this build with these shapes (`checked`); the lock
    // as the natives take it.
    unsafe {
        let inventories = read_u64(image + INVENTORIES)? as usize;
        if inventories == 0 {
            return None;
        }
        let lock: Lock = std::mem::transmute(image + LOCK);
        let unlock: Lock = std::mem::transmute(image + UNLOCK);
        let find_inventory: FindInventory = std::mem::transmute(image + FIND_INVENTORY);
        let find_item: FindItem = std::mem::transmute(image + FIND_ITEM);
        lock(image + COMMAND_LOCK);
        let inv = find_inventory(inventories, inventory);
        let map = if inv == 0 { 0 } else { read_u64(inv + 0x10).unwrap_or(0) as usize };
        let obj = if map == 0 { 0 } else { find_item(map, key.as_ptr()) };
        let ok = obj != 0 && obj.is_multiple_of(8)
            && read_u64(obj + 0x38).and_then(|p| read((p as usize).checked_add(8)?, 4))
                .is_some_and(|b| u32_at(&b, 0) == CASH)
            && read_u64(obj + 0x18) == Some(s.count as u64);
        if ok && let Some(value) = replacement {
            ((obj + 0x18) as *mut i64).write_volatile(value);
        }
        unlock(image + COMMAND_LOCK);
        ok.then_some(obj)
    }
}

/// Moves `amount` from the refused stacks `from` (each kept at 1 at least)
/// into stack `to` (kept under `cap`), in memory, under the command lock.
/// With no `from`, the amount is added (a refund that no account took).
/// What was moved.
///
/// # Safety
/// As `call`.
unsafe fn move_value(image: usize, inventory: u32, to: &Item, cap: i64, from: &[Item], amount: i64) -> i64 {
    type Lock = unsafe extern "win64" fn(usize);
    let amount = amount.min(cap - 1 - to.count).max(0);
    // SAFETY: by contract.
    let Some(target) = (unsafe { cash_object(image, inventory, to) }) else {
        tracing::warn!("money: the stack {:08x}:{:08x} to move value into is not as expected; nothing moved", to.guid[2], to.guid[3]);
        return 0;
    };
    let mut plan = Vec::new();
    let mut left = amount;
    if from.is_empty() {
        left = 0;
    }
    for s in from {
        if left == 0 {
            break;
        }
        let take = (s.count - 1).max(0).min(left);
        if take == 0 {
            continue;
        }
        // SAFETY: by contract.
        let Some(obj) = (unsafe { cash_object(image, inventory, s) }) else { continue };
        plan.push((obj, s.count, s.count - take, *s));
        left -= take;
    }
    let moved = amount - left;
    if moved == 0 {
        return 0;
    }
    let mut done = false;
    // SAFETY: each object was found and checked just now on this thread;
    // the count cell is the i64 at +0x18 the read native returns.
    unsafe {
        let lock: Lock = std::mem::transmute(image + LOCK);
        let unlock: Lock = std::mem::transmute(image + UNLOCK);
        lock(image + COMMAND_LOCK);
        let cell = (target + 0x18) as *mut i64;
        if cell.read_volatile() == to.count && plan.iter().all(|p| ((p.0 + 0x18) as *const i64).read_volatile() == p.1) {
            for &(obj, _, becomes, _) in &plan {
                ((obj + 0x18) as *mut i64).write_volatile(becomes);
            }
            cell.write_volatile(to.count + moved);
            done = true;
        }
        unlock(image + COMMAND_LOCK);
    }
    if !done {
        tracing::warn!("money: the counts changed under the move; nothing moved");
        return 0;
    }
    tracing::info!(
        "money: {} moved in memory into {:08x}:{:08x} ({} -> {}) from stacks the title refuses to touch: {}",
        money(moved),
        to.guid[2],
        to.guid[3],
        to.count,
        to.count + moved,
        plan.iter().map(|p| format!("{:08x}:{:08x} {} -> {}", p.3.guid[2], p.3.guid[3], p.1, p.2)).collect::<Vec<_>>().join(", ")
    );
    moved
}

/// A refund that no account took in full: the rest written into the
/// player's edited stacks that have room (the old rule; they are where a
/// charge of that size took it from).
///
/// # Safety
/// As `call`.
unsafe fn put_back(image: usize, inventory: u32, rest: i64, id: u64) -> i64 {
    // SAFETY: by contract, throughout.
    unsafe {
        let all = stacks(image, inventory);
        let p = purse(image, inventory, &all);
        let mut targets: Vec<Item> = p.mine.iter().copied().filter(|c| p.crowded(c) && c.count < STACK_MOST).collect();
        targets.sort_by_key(|c| c.count);
        let mut left = rest;
        for c in targets {
            if left == 0 {
                break;
            }
            left -= move_value(image, inventory, &c, STACK_MOST + 1, &[], left.min(STACK_MOST - c.count));
        }
        if left > 0 {
            tracing::warn!("money: #{id}: {} of a refund found no room in the edited stacks", money(left));
        } else {
            tracing::info!("money: #{id}: {} of a refund put back into the edited stacks", money(rest));
        }
        rest - left
    }
}

/// What is asked of the title.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ask {
    /// Take this much.
    Charge(u32),
    /// Give this much.
    Income(u32),
}

/// How a request ended.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Outcome {
    pub(crate) ask: Ask,
    /// The record's last state (5 done, 6 refused), none if it was gone.
    pub(crate) state: Option<i32>,
    pub(crate) code: u32,
    /// All cash before and after.
    pub(crate) before: i64,
    pub(crate) after: i64,
}

impl Outcome {
    pub(crate) fn delta(&self) -> i64 {
        self.after - self.before
    }

    /// The title took the price exactly.
    pub(crate) fn charged(&self) -> bool {
        matches!(self.ask, Ask::Charge(p) if self.delta() == -i64::from(p)) && self.state != Some(6)
    }

    /// The title took something (not exactly the price: a fault to report).
    pub(crate) fn charged_some(&self) -> bool {
        matches!(self.ask, Ask::Charge(_)) && self.delta() < 0
    }

    /// What came in of an income, 0 up to the amount asked.
    pub(crate) fn paid_in(&self) -> i64 {
        match self.ask {
            Ask::Income(a) => self.delta().clamp(0, i64::from(a)),
            Ask::Charge(_) => 0,
        }
    }

    /// Wage handling must not depend on the language of the failure text.
    pub(crate) fn insufficient_funds(&self) -> bool {
        self.code == NOT_ENOUGH
    }

    /// Why a charge failed, for the player.
    pub(crate) fn why(&self) -> String {
        match self.code {
            NOT_ENOUGH => larp_i18n::tr("not enough money"),
            NO_PAYER => larp_i18n::tr("the game cannot charge this balance"),
            0 => larp_i18n::tr("the game did not answer"),
            // The code is in the log.
            _ => larp_i18n::tr("the game refused the payment"),
        }
    }
}

/// A charge under way: taken in parts, each part by one stack.
struct Plan {
    /// For a mixed purchase, settle this only after the native part succeeds.
    deferred: Option<(Item, i64)>,
    price: i64,
    paid: i64,
    /// The part out: its stack and amount.
    part: Option<(Item, i64, Place)>,
    /// Change destinations that refused the incoming $1 in this payment.
    full: Vec<Place>,
    /// Edited stacks this charge may still try (each try that is refused
    /// costs a request).
    tries: u32,
    /// Native refusals are final for this charge only. A new request may
    /// have a different balance, recipient for change, or active save.
    skipped: Vec<[u32; 4]>,
    /// The parts taken: (stack, amount), for a refund in place.
    taken: Vec<(Item, i64)>,
}

enum Work {
    /// `fail`: a refund of a charge that failed so (its ask, state, code):
    /// the job ends with that.
    Income { next: Vec<Item>, fail: Option<(Ask, Option<i32>, u32)> },
    Charge(Plan),
    Bank(Box<bank_pay::Bill>),
    /// A charge that failed is given back: the failure's state and code.
    Refund { state: Option<i32>, code: u32 },
}

struct Job {
    id: u64,
    who: &'static str,
    ask: Ask,
    inventory: u32,
    request: u64,
    /// All cash before the first request, and before this one.
    before: i64,
    before_this: i64,
    since: Instant,
    work: Work,
}

impl Job {
    // The inventory sample precedes any in-memory returns on this tick.
    // Report only the net debit so a buyer cannot refund it a second time.
    fn outcome(&self, state: Option<i32>, code: u32, sampled: i64, returned: i64) -> Outcome {
        let (ask, state, code) = match &self.work {
            Work::Income { fail: Some(failure), .. } => *failure,
            _ => (self.ask, state, code),
        };
        Outcome { ask, state, code, before: self.before, after: sampled + returned }
    }
}

static JOB: Mutex<Option<Job>> = Mutex::new(None);
static DONE: Mutex<Vec<(u64, Outcome, Instant)>> = Mutex::new(Vec::new());
static NEXT_ID: AtomicU64 = AtomicU64::new(1);
/// How many requests have ended (modsave samples the state after each).
static ENDED: AtomicU64 = AtomicU64::new(0);
/// This session: the stacks the title refused to touch (PLACE_TAKEN), and the
/// edited stacks it did take a part from.
static FROZEN: Mutex<Vec<[u32; 4]>> = Mutex::new(Vec::new());
static TAKES: Mutex<Vec<[u32; 4]>> = Mutex::new(Vec::new());

/// No request out and no outcome waiting for its owner: money and the
/// owners' state agree now.
pub(crate) fn idle() -> bool {
    // An outcome nobody took within 2 s (its owner let it go: a load) does
    // not count.
    !daily::busy() && !vault::busy() && JOB.try_lock().is_ok_and(|j| j.is_none()) && DONE.try_lock().is_ok_and(|d| d.iter().all(|x| x.2.elapsed().as_secs() >= 2))
}

/// How many requests have ended so far.
pub(crate) fn ended() -> u64 {
    ENDED.load(Ordering::Acquire)
}

/// Our two costs are in the table (lent now if not yet).
///
/// # Safety
/// As `call`.
unsafe fn lent(image: usize) -> bool {
    if !CASH_READY.load(Ordering::Acquire) {
        // SAFETY: by contract (the database is loaded: the player has an inventory).
        unsafe { crate::shop::lend_costs(image) };
    }
    CASH_READY.load(Ordering::Acquire)
}

/// Our cost records are lent (lent now if not yet), for a test's own requests.
///
/// # Safety
/// As `call`.
pub(crate) unsafe fn raw_ready(image: usize) -> bool {
    // SAFETY: by contract.
    unsafe { lent(image) }
}

/// On the script thread after confirming a loaded player inventory.
pub(crate) unsafe fn parachute_ready(image: usize) -> bool {
    // SAFETY: same preconditions as raw_ready.
    unsafe { lent(image) && PARACHUTE_READY.load(Ordering::Acquire) }
}

/// The next part of a charge: its request, stack and amount, or why none
/// can be made. `tries` counts the edited stacks this charge may still try.
///
/// # Safety
/// As `call`.
unsafe fn next_part(image: usize, inventory: u32, remaining: i64, tries: &mut u32, deferred: Option<(Item, i64)>, skip: &[[u32; 4]], full: &[Place]) -> Result<(u64, Item, i64, Place), String> {
    // SAFETY: by contract, throughout.
    unsafe {
        let all = stacks(image, inventory);
        let mut p = purse(image, inventory, &all);
        if let Some((reserved, _)) = deferred {
            p.mine.retain(|c| c.guid != reserved.guid);
            p.into.retain(|c| c.guid != reserved.guid);
        }
        let into = p.give_into(full).ok_or(UNAVAILABLE)?;
        let place = (into.parent, into.slot);
        let frozen = FROZEN.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let takes = TAKES.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let edited = |c: &Item| p.crowded(c);
        let id_of = |c: &Item| p.ids.iter().find(|x| x.0 == c.parent).map_or(0, |x| x.1);
        // How much more a stack may hold: an edited stack the title takes up
        // to 1,500,000; another account up to its measured most, less 1 for
        // the charge's $1 (an account over its most refuses every request:
        // run 117, BuckMe at $1,499,999, code 0x59cd03f1).
        let room = |c: &Item| {
            if edited(c) {
                if takes.contains(&c.guid) { STACK_MOST - 1 - c.count } else { 0 }
            } else {
                cap_of(id_of(c)).map_or(0, |m| m - 2 - p.account_total(c))
            }
        };
        // An edited stack not tried yet: the last in the inventory's order
        // first (run 114's payable one was).
        let untried = p.mine.iter().rev().copied().find(|c| edited(c) && c.count >= 3 && !frozen.contains(&c.guid) && !takes.contains(&c.guid));
        let send = |c: Item, tries: &mut u32| -> Result<(u64, Item, i64, Place), String> {
            if edited(&c) && !takes.contains(&c.guid) {
                *tries = tries.saturating_sub(1);
            }
            // A charge takes amount + 1 and gives $1 back as a stack of its
            // own: the paying stack keeps 1 (an emptied stack is deleted by
            // the title, run 116).
            let amount = remaining.min(c.count - 2);
            let r = charge_request(image, inventory, amount as u32, Some(into), c.guid)?;
            Ok((r, c, amount, place))
        };
        // 1. Ask the inventory which stack owns a shared slot before
        // guessing from enumeration order. A remembered payer may since
        // have been spent down to its reserve. No extra retries or writes.
        if *tries > 0 && !p.mine.iter().any(|c| c.count >= 3 && takes.contains(&c.guid)
            && !frozen.contains(&c.guid) && !skip.contains(&c.guid))
            && let Some(c) = p.slot_payer(&frozen, skip, |(parent, slot)| find(image, inventory, parent, CASH, slot)) {
            tracing::info!("money: resolved shared cash slot to {:08x}:{:08x}", c.guid[2], c.guid[3]);
            return send(c, tries);
        }
        // Retain the bounded native probes for older inventories that
        // cannot resolve a slot, never a guessed direct balance change.
        if !p.mine.iter().any(|c| takes.contains(&c.guid)) && *tries > 0 {
            if let Some(c) = untried {
                return send(c, tries);
            }
        }
        // 2. The stacks the title takes, fullest first. Not the wallet: the
        //    title refuses it as a named payer (run 116, code 0xc9ba8f18).
        if let Some(c) = p.regular_payer(&frozen, skip, &takes) {
            return send(c, tries);
        }
        // 3. Those are spent: money of the edited stacks the title does not
        //    take is moved in memory into a stack it takes, within that
        //    stack's limit (the old rule, for those stacks only), and the
        //    part is taken from there by request.
        let mut sources: Vec<Item> = p.mine.iter().copied().filter(|c| edited(c) && !takes.contains(&c.guid) && c.count >= 3).collect();
        sources.sort_by_key(|c| std::cmp::Reverse(c.count));
        let target = p.mine.iter().copied().filter(|c| Some(c.guid) != p.wallet && !skip.contains(&c.guid) && room(c) > 0).max_by_key(|c| room(c));
        let (Some(to), false) = (target, sources.is_empty()) else {
            // 4. The wallet, by the title's own choice of payer (a request
            //    naming no payer takes the wallet, run 114; naming it is
            //    refused, run 116).
            if p.pocket - 2 >= remaining && !skip.contains(&p.wallet.unwrap_or_default()) {
                let w = p.mine.iter().copied().find(|c| Some(c.guid) == p.wallet).expect("the wallet is among his stacks");
                let at = CHARGE_AMOUNT_AT.load(Ordering::Relaxed);
                *(at as *mut u32) = remaining as u32 + 1;
                let r = cash_request(image, inventory, 1, CHARGE_KEY, Some(into), &[])?;
                return Ok((r, w, remaining, place));
            }
            // A title refusal is not proof the player is short. The phone
            // displays the bank total, including stacks the game can refuse.
            let have = p.available(None);
            tracing::warn!(
                "money: no payer for {remaining}, capacity {have}, confirmed {}, wallet {}, skipped {}, frozen {}, deferred {}, accounts {:?}",
                p.confirmed, p.pocket, skip.len(), frozen.len(), deferred.is_some(),
                p.ids.iter().filter_map(|(parent, id)| {
                    let stacks = p.mine.iter().filter(|c| c.parent == *parent && Some(c.guid) != p.wallet);
                    let count = stacks.clone().count();
                    (count > 0).then(|| (format!("{id:08x}"), count, stacks.map(|c| c.count).sum::<i64>()))
                }).collect::<Vec<_>>()
            );
            return Err(shortfall(remaining, have).unwrap_or_else(|| UNAVAILABLE.into()));
        };
        let want = room(&to).min((remaining + 2 - to.count).max(1));
        let moved = move_value(image, inventory, &to, to.count + room(&to) + 1, &sources, want.max(1));
        if moved == 0 {
            return Err("The game refused the payment.".into());
        }
        let to = Item { count: to.count + moved, ..to };
        send(to, tries)
    }
}

/// Asks the title for `ask` on behalf of `who` (for the log); the ticket to
/// collect the outcome with ([`take`]), or why not (nothing asked then).
///
/// # Safety
/// On the hook's script thread, inside a native call; `inventory` is the
/// player's.
pub(crate) unsafe fn start(image: usize, inventory: u32, ask: Ask, who: &'static str) -> Result<u64, String> {
    let mut job = JOB.lock().unwrap_or_else(|e| e.into_inner());
    if daily::busy() || vault::busy() || job.is_some() {
        return Err("Another payment is in progress. Try again in a moment.".into());
    }
    let (purpose, primary, _) = receipts(who);
    if purpose == "a shop purchase" {
        *primary.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
    // SAFETY: by contract, throughout.
    unsafe {
        if !lent(image) {
            return Err("Payments are not ready yet. Try again in a moment.".into());
        }
        let all = stacks(image, inventory);
        let before = total(&all);
        let mut p = purse(image, inventory, &all);
        // Full-balance business orders must not use change, a second bucket
        // or pocket cash. Keep the regular route for other purchases.
        if who == "a business" && let Ask::Charge(price) = ask && price > 0 {
            let balances = shown_bank(image).ok_or(AMBIGUOUS)?;
            if let Some(why) = shortfall(i64::from(price), balances[0].max(0)) {
                return Err(why);
            }
            if i64::from(price) == balances[0] {
                let (request, bill) = bank_pay::begin(image, inventory, &all, &p, balances, price)?;
                let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
                tracing::info!("money: #{id} for {who}: exact BuckMe balance {price}, secondary {} excluded", balances[1]);
                *job = Some(Job { id, who, ask, inventory, request, before, before_this: before,
                    since: Instant::now(), work: Work::Bank(Box::new(bill)) });
                return Ok(id);
            }
        }
        // Check an over-limit wallet before any partial native payment.
        // This and the BuckMe path are mutually exclusive.
        if let Some(delta) = wallet_payment(image, inventory, &p, &all, ask, who)? {
            let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
            let after = before + delta;
            tracing::info!("money: #{id} for {who} ended: {ask:?} via verified wallet, cash {} -> {} ({})",
                money(before), money(after), money(delta));
            remember_outcome(id, Outcome { ask, state: Some(5), code: 0, before, after });
            return Ok(id);
        }
        if let Some(delta) = primary_payment(image, inventory, &p, &all, ask, who)? {
            let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
            let after = before + delta;
            tracing::info!("money: #{id} for {who} ended: {ask:?} via verified 33894998, cash {} -> {} ({})",
                money(before), money(after), money(delta));
            remember_outcome(id, Outcome { ask, state: Some(5), code: 0, before, after });
            return Ok(id);
        }
        let mut deferred = None;
        // The sleep nudge has to use a native request to trigger its save.
        if who != "a save after sleeping" && let Some(c) = buckme::account(&p) {
            if let Some(delta) = buckme::change(c.count, ask) {
                match ask {
                    Ask::Income(0) | Ask::Charge(0) => {}
                    Ask::Income(_) if delta == 0 => return Err("Your BuckMe account is full.".into()),
                    Ask::Charge(price) if -delta < i64::from(price) => deferred = Some((c, delta)),
                    _ => {
                        if !buckme::apply(image, inventory, c, delta) {
                            return Err("Could not verify your BuckMe balance. Try again.".into());
                        }
                        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
                        let after = before + delta;
                        let outcome = Outcome { ask, state: Some(5), code: 0, before, after };
                        tracing::info!("money: #{id} for {who} ended: {ask:?} via BuckMe, cash {} -> {} ({})",
                            money(before), money(after), money(delta));
                        remember_outcome(id, outcome);
                        return Ok(id);
                    }
                }
            }
            p.into.sort_by_key(|item| item.guid != c.guid);
        }
        let (request, work) = match ask {
            Ask::Income(0) => return Err("Nothing to pay.".into()),
            // A price of $0 (pandamart.ini can set one): done at once, as a
            // charge taken exactly; nothing is asked of the title.
            Ask::Charge(0) => {
                let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
                tracing::info!("money: #{id} for {who}: a price of $0; nothing taken");
                remember_outcome(id, Outcome { ask, state: Some(5), code: 0, before, after: before });
                return Ok(id);
            }
            Ask::Income(amount) => {
                let destinations: Vec<_> = p.into.iter().copied().filter(|c| p.can_receive(c)).collect();
                if destinations.is_empty() {
                    return Err(if p.confirmed { "Your accounts are full." } else { AMBIGUOUS }.into());
                }
                p.into = destinations;
                let r = cash_request(image, inventory, amount, INCOME_KEY, p.into.first().copied(), &[])?;
                (r, Work::Income { next: p.into.iter().skip(1).copied().collect(), fail: None })
            }
            Ask::Charge(price) => {
                if let Some(why) = shortfall(i64::from(price), p.available(deferred)) {
                    return Err(if p.confirmed { why } else { AMBIGUOUS.into() });
                }
                // Tries for the one edited stack the title takes (a refusal
                // costs one request, 30 ms); without it the money goes through
                // BuckMe within its limit.
                let mut tries = 2;
                let price = i64::from(price) + deferred.map_or(0, |(_, delta)| delta);
                let (r, payer, amount, place) = next_part(image, inventory, price, &mut tries, deferred, &[], &[])?;
                (r, Work::Charge(Plan { deferred, price, paid: 0, part: Some((payer, amount, place)),
                    tries, full: Vec::new(), skipped: Vec::new(), taken: Vec::new() }))
            }
        };
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        tracing::info!("money: #{id} for {who}: {ask:?} asked (request {request:#x}); cash before {}", money(before));
        *job = Some(Job { id, who, ask, inventory, request, before, before_this: before, since: Instant::now(), work });
        Ok(id)
    }
}

/// Read only confirmed parts of this ticket for long purchases. A finished
/// charge, a different ticket or a refund must never look like a pending debit.
pub(crate) fn paid_so_far(ticket: u64) -> Option<i64> {
    let guard = JOB.try_lock().ok()?;
    let job = guard.as_ref().filter(|job| job.id == ticket)?;
    match &job.work {
        Work::Charge(plan) => Some(plan.paid),
        Work::Bank(bill) => Some(bill.paid()),
        _ => None,
    }
}

/// The outcome of ticket `id` once the request has ended.
pub(crate) fn take(id: u64) -> Option<Outcome> {
    let mut done = DONE.lock().unwrap_or_else(|e| e.into_inner());
    let i = done.iter().position(|d| d.0 == id)?;
    Some(done.remove(i).1)
}

/// What a job does after one of its requests ended.
enum Next {
    Wait,
    Settled(i64),
    /// Another request is out.
    Sent(u64),
    /// The job is over: its final state and code.
    Over(Option<i32>, u32),
}

/// After a charge's part ended: the next part, or the end, or the refund
/// of what was taken when it cannot be finished.
///
/// # Safety
/// As `call`.
unsafe fn charge_next(image: usize, job: &mut Job, this: i64, state: Option<i32>, code: u32, returned: &mut i64) -> Next {
    let (id, inventory) = (job.id, job.inventory);
    let Work::Charge(plan) = &mut job.work else { return Next::Over(state, code) };
    let (payer, amount, place) = plan.part.take().expect("a part is out");
    let failed: Option<u32> = if this == -amount {
        plan.paid += amount;
        plan.taken.push((payer, amount));
        // Remembered: a stack the title takes (what matters for the owner's
        // crowded stacks; harmless for the others).
        let mut t = TAKES.lock().unwrap_or_else(|e| e.into_inner());
        if !t.contains(&payer.guid) {
            t.push(payer.guid);
        }
        None
    } else if this == 0 && state == Some(6) && code == SLOT_FULL && !plan.full.contains(&place) {
        tracing::info!("money: #{id}: change slot full, retrying with another destination");
        plan.full.push(place);
        None
    } else if this == 0 && state == Some(6) {
        // Refused, nothing moved: not asked again this charge. An edited
        // stack's money is then moved by the old rule (`next_part`).
        // SAFETY: by contract.
        let crowded = unsafe { purse(image, inventory, &stacks(image, inventory)) }.crowded(&payer);
        tracing::info!("money: #{id}: the title will not touch stack {:08x}:{:08x} (code {code:#x}{}){}", payer.guid[2], payer.guid[3], if code == PLACE_TAKEN { ": another item holds its place" } else { "" }, if crowded { "; its money is left to the old rule" } else { "; skipped for this charge" });
        if crowded {
            FROZEN.lock().unwrap_or_else(|e| e.into_inner()).push(payer.guid);
        } else {
            plan.skipped.push(payer.guid);
        }
        None
    } else {
        tracing::warn!("money: #{id}: the part of {} from {:08x}:{:08x} failed: state {state:?} code {code:#x}, cash moved {}", money(amount), payer.guid[2], payer.guid[3], money(this));
        plan.paid += (-this).max(0);
        Some(if code == 0 { PAID_SHORT } else { code })
    };
    let remaining = plan.price - plan.paid;
    let failed = match failed {
        Some(c) => Some(c),
        None if remaining == 0 => {
            if let Some((c, delta)) = plan.deferred {
                // SAFETY: the original inventory and exact count must still match.
                if unsafe { buckme::apply(image, inventory, c, delta) } {
                    return Next::Settled(delta);
                }
                // Credit the entire native part back if BuckMe changed.
                Some(PAID_SHORT)
            } else {
                return Next::Over(Some(5), 0);
            }
        }
        // SAFETY: by contract.
        None => match unsafe { next_part(image, inventory, remaining, &mut plan.tries, plan.deferred, &plan.skipped, &plan.full) } {
            Ok((r, c, a, place)) => {
                plan.part = Some((c, a, place));
                tracing::info!("money: #{id}: {} of {} taken; the next part, {}, from {:08x}:{:08x}", money(plan.paid), money(plan.price), money(a), c.guid[2], c.guid[3]);
                return Next::Sent(r);
            }
            Err(why) => {
                tracing::warn!("money: #{id}: {why}");
                Some(if why.starts_with("Not enough money") { NOT_ENOUGH } else { NO_PAYER })
            }
        },
    };
    let code = failed.unwrap_or(PAID_SHORT);
    let paid = plan.paid;
    let taken = std::mem::take(&mut plan.taken);
    job.work = Work::Refund { state: Some(6), code };
    if paid <= 0 {
        return Next::Over(Some(6), code);
    }
    // Given back in memory where it was taken, each stack within its limit
    // (run 117: a part put back into BuckMe after money had been moved into
    // it took BuckMe over its $400,000); the rest into the edited stacks it
    // came from (the old rule); only what has no room by an income request.
    let mut rest = paid;
    // SAFETY: by contract.
    let now = unsafe { stacks(image, inventory) };
    // SAFETY: by contract.
    let p = unsafe { purse(image, inventory, &now) };
    for (s, a) in taken {
        if let Some(c) = now.iter().find(|c| c.guid == s.guid) {
            let id_of = p.ids.iter().find(|x| x.0 == c.parent).map_or(0, |x| x.1);
            let room = if p.crowded(c) { STACK_MOST - c.count } else { cap_of(id_of).map_or(a, |m| m - 1 - p.account_total(c)) };
            let put = a.min(room).max(0);
            if put > 0 {
                // SAFETY: by contract.
                rest -= unsafe { move_value(image, inventory, c, c.count + put + 1, &[], put) };
            }
        }
    }
    if rest > 0 {
        // SAFETY: by contract.
        rest -= unsafe { put_back(image, inventory, rest, id) };
    }
    *returned = paid - rest;
    tracing::info!("money: #{id}: {} of the {} taken put back in memory", money(*returned), money(paid));
    if rest <= 0 {
        return Next::Over(Some(6), code);
    }
    job.work = Work::Income { next: p.into.iter().skip(1).copied().collect(), fail: Some((job.ask, Some(6), code)) };
    job.ask = Ask::Income(rest as u32);
    // SAFETY: by contract.
    match unsafe { cash_request(image, inventory, rest as u32, INCOME_KEY, p.into.first().copied(), &[]) } {
        Ok(r) => {
            tracing::info!("money: #{id}: the other {} is given back by income", money(rest));
            Next::Sent(r)
        }
        Err(e) => {
            tracing::warn!("money: #{id}: {} taken could not be given back: {e}", money(rest));
            Next::Over(Some(6), code)
        }
    }
}

/// On every call of the shop's hook while a request is out: its end (its
/// record is gone a moment after it ends, so it is looked at on every call),
/// and the job's next request if it has one.
///
/// # Safety
/// As [`start`].
pub(crate) unsafe fn tick(image: usize) {
    let Ok(mut guard) = JOB.try_lock() else { return };
    let Some(job) = guard.as_mut() else { return };
    // SAFETY: by contract.
    let end = unsafe { request_end(image, job.inventory, job.request) };
    let timed_out = job.since.elapsed().as_secs() >= TIMEOUT_S;
    let (state, code) = match end {
        Some((st, _)) if st != 5 && st != 6 && !timed_out => return,
        Some((st, code)) => (Some(st), code),
        None => (None, 0),
    };
    // SAFETY: by contract.
    let sample = unsafe { stacks(image, job.inventory) };
    let after = total(&sample);
    let this = after - job.before_this;
    let mut returned = 0;
    let charging = matches!(job.work, Work::Charge(_));
    let next = match &mut job.work {
        // SAFETY: by contract.
        _ if charging => unsafe { charge_next(image, job, this, state, code, &mut returned) },
        Work::Income { next, fail } => {
            let fail = *fail;
            let Ask::Income(amount) = job.ask else { return };
            // An automatic reversal starts below the original balance.
            // Keep that original balance on the ticket for the buyer.
            let before = if fail.is_some() { job.before - i64::from(amount) } else { job.before };
            let rest = i64::from(amount) - (after - before).clamp(0, i64::from(amount));
            if rest > 0 && !next.is_empty() {
                tracing::info!(
                    "money: #{} came in short (state {state:?} code {code:#x}: this account took {}, {} of {} so far); the rest {} goes on into the next account",
                    job.id,
                    money(this),
                    money(after - before),
                    money(i64::from(amount)),
                    money(rest)
                );
                let into = next.remove(0);
                // SAFETY: by contract.
                match unsafe { cash_request(image, job.inventory, rest as u32, INCOME_KEY, Some(into), &[]) } {
                    Ok(r) => Next::Sent(r),
                    Err(e) => {
                        tracing::warn!("money: #{}: the rest not sent on: {e}", job.id);
                        Next::Over(state, code)
                    }
                }
            } else {
                if rest > 0 && (job.who.contains("refund") || fail.is_some()) {
                    // SAFETY: by contract.
                    returned = unsafe { put_back(image, job.inventory, rest, job.id) };
                }
                Next::Over(state, code)
            }
        }
        Work::Refund { state, code } => {
            // What no account took back is put back into the edited stacks
            // (where it can only have come from), in memory.
            let rest = job.before - after;
            if rest > 0 {
                // SAFETY: by contract.
                returned = unsafe { put_back(image, job.inventory, rest, job.id) };
            }
            Next::Over(*state, *code)
        }
        Work::Charge(_) => Next::Over(state, code),
        // SAFETY: this job owns the one outstanding request.
        Work::Bank(bill) => unsafe { bill.advance(image, state, code, timed_out, &sample) },
    };
    let (state, code, after) = match next {
        Next::Wait => return,
        Next::Sent(r) => {
            job.request = r;
            job.before_this = after + returned;
            job.since = Instant::now();
            return;
        }
        Next::Settled(delta) => (Some(5), 0, after + delta),
        Next::Over(state, code) => (state, code, after),
    };
    let job = guard.take().expect("a job is out");
    drop(guard);
    let o = job.outcome(state, code, after, returned);
    tracing::info!(
        "money: #{} for {} ended: {:?}, state {:?} code {:#x}{}, cash {} -> {} ({})",
        job.id,
        job.who,
        o.ask,
        o.state,
        o.code,
        if timed_out { " (timed out)" } else { "" },
        money(o.before),
        money(o.after),
        money(o.delta())
    );
    remember_outcome(job.id, o);
}

fn remember_outcome(id: u64, outcome: Outcome) {
    let mut done = DONE.lock().unwrap_or_else(|e| e.into_inner());
    if done.len() >= 16 {
        done.remove(0);
    }
    done.push((id, outcome, Instant::now()));
    ENDED.fetch_add(1, Ordering::AcqRel);
}

/// The phone app shows the BuckMe card. The second result is diagnostic only.
///
/// # Safety
/// As `call`.
pub(crate) unsafe fn phone_money(image: usize, inventory: u32) -> (i64, i64) {
    // SAFETY: by contract.
    let all = unsafe { stacks(image, inventory) };
    // SAFETY: by contract.
    let purse = unsafe { purse(image, inventory, &all) };
    // SAFETY: on the same inventory thread. Read the card even when the
    // player's combined total was confirmed by the inventory.
    let shown = unsafe { shown_bank(image) };
    let display = purse.display(shown);
    buckme::log_balances(&purse, display);
    (display, total(&good(&purse.mine)))
}

#[cfg(test)]
mod payment_tests {
    use super::*;

    fn cash(n: u32, count: i64) -> Item {
        Item { id: CASH, guid: [0x8000_0000, 0, 1, n], parent: [n; 4], count, slot: 1 }
    }

    fn purse_for(mine: Vec<Item>) -> Purse {
        Purse {
            confirmed: true, mine, wallet: None, pocket: 0, ids: vec![],
            crowded: vec![], into: vec![],
        }
    }

    #[test]
    fn failed_dealer_charge_reports_only_the_unreturned_debit() {
        let mut job = Job {
            id: 1, who: DEALER_PURCHASE, ask: Ask::Charge(1_850), inventory: 1,
            request: 1, before: 10_000, before_this: 9_000, since: Instant::now(),
            work: Work::Refund { state: Some(6), code: NO_PAYER },
        };
        // The first part succeeded and the second was refused. The same
        // tick returned the whole first part to its original stack.
        let paid_back = job.outcome(Some(6), NO_PAYER, 9_000, 1_000);
        assert_eq!(paid_back.delta(), 0);
        assert!(!paid_back.charged() && !paid_back.charged_some());

        // $400 went back directly. The remaining $600 goes through an
        // income request. Only its current tick's returns are added.
        job.work = Work::Income { next: vec![], fail: Some((job.ask, Some(6), NO_PAYER)) };
        job.ask = Ask::Income(600);
        let partial = job.outcome(Some(5), 0, 9_700, 100);
        assert_eq!((partial.ask, partial.state, partial.code), (Ask::Charge(1_850), Some(6), NO_PAYER));
        assert!(partial.charged_some());
        assert_eq!(partial.delta(), -200);
        let complete = job.outcome(Some(5), 0, 10_000, 0);
        assert_eq!(complete.delta(), 0);
        assert!(!complete.charged_some());
    }

    #[test]
    fn dealer_refund_counts_both_native_and_in_memory_credits_once() {
        let job = Job {
            id: 2, who: DEALER_REFUND, ask: Ask::Income(1_850), inventory: 1,
            request: 2, before: 8_150, before_this: 8_150, since: Instant::now(),
            work: Work::Income { next: vec![], fail: None },
        };
        assert_eq!(job.outcome(Some(5), 0, 8_500, 0).paid_in(), 350);
        assert_eq!(job.outcome(Some(6), SLOT_FULL, 8_500, 1_500).paid_in(), 1_850);
    }

    // 110519: one oversized primary, a normal BuckMe account, another
    // account whose 667 stacks count as one in the title, and both wallets.
    // Only the aggregate and the counted stack matter for the crowded slot.
    fn primary_fixture() -> (Purse, Vec<Item>, Vec<([u32; 4], Option<Item>)>, PrimaryChange) {
        let mut all = Vec::new();
        let mut cache = Vec::new();
        let mut p = purse_for(Vec::new());
        for (n, (id, count, holder)) in [
            (PRIMARY, 7_920_000, 1), (buckme::ID, 5401, 1), (0xdb44_180c, 1_100_004, 1),
            (0x7215_1ac3, 2, 3), (WALLET, 7666, 4), (WALLET, 19_667, 5),
            (0xcfef_dcf1, 5000, 2), (0xb84a_2da6, 95_000, 2), (0xa61b_8949, 400_000, 2), (0x6ab8_1283, 500_000, 2),
        ].into_iter().enumerate() {
            let parent = [0x8000_0000, 0, 2, n as u32];
            let slot = match id { PRIMARY => PRIMARY_CASH_SLOT, WALLET => CASH_SLOT, _ => 1 };
            let c = Item { parent, slot, ..cash(n as u32, count) };
            let account = Item { guid: parent, id, parent: [holder; 4], slot: 0x58dd_14da, count: 1 };
            all.push(c);
            p.ids.push((parent, id));
            cache.push((parent, Some(account)));
            if n < 5 { p.mine.push(c); }
        }
        p.wallet = Some(all[4].guid);
        p.pocket = all[4].count;
        for n in 10..676 {
            let c = Item { parent: all[2].parent, ..cash(n, if n == 675 { 1_148_349 } else { 1_462_000 }) };
            all.push(c);
            p.mine.push(c);
        }
        let change = PrimaryChange { cash: all[0], after: 6_270_000, buckets: [9_025_405, 2], holder: [1; 4], save: 1, inventory: 3 };
        (p, all, cache, change)
    }

    #[test]
    fn oversized_primary_first_order_and_one_exact_refund() {
        let (p, all, cache, change) = primary_fixture();
        let (selected, price) = primary_candidate(&p, Ask::Charge(1_650_000), "a shop purchase").unwrap();
        assert!(same_cash(change.cash, selected));
        assert!(change.proven(&all, &p.ids, &cache));
        assert_eq!(total(&all), 983_431_089);
        assert_eq!(change.final_buckets(), Some([7_375_405, 2]));
        let mut paid = all.clone();
        paid[0].count = change.after;
        assert_eq!(total(&paid), 981_781_089);
        let mut wrong = paid.clone();
        // Taking even a dollar from BuckMe or the other wallet cannot pass.
        for index in [1, 5, 10] {
            wrong[index].count -= 1;
            wrong[0].count += 1;
            assert!(!exact_cash(paid.clone(), &wrong));
            wrong.clone_from(&paid);
        }
        let undo = change.refund(Ask::Income(price), 3, 1).unwrap();
        assert!(undo.proven(&paid, &p.ids, &cache));
        assert_eq!(undo.final_buckets(), Some(change.buckets));
        assert_eq!(undo.after, selected.count);
        assert!(undo.refund(Ask::Income(price), 3, 1).is_none());
        assert!(change.refund(Ask::Income(price - 1), 3, 1).is_none());
        assert!(change.refund(Ask::Income(price), 4, 1).is_none());
        assert!(change.refund(Ask::Income(price), 3, 2).is_none());
        paid[0].count -= 1;
        assert!(!undo.proven(&paid, &p.ids, &cache));
    }

    #[test]
    fn primary_cannot_use_missing_guessed_or_ambiguous_ownership() {
        let (mut p, mut all, mut cache, change) = primary_fixture();
        let order = Ask::Charge(1_650_000);
        p.confirmed = false;
        assert!(primary_candidate(&p, order, "a shop purchase").is_none());
        assert!(!change.proven(&all, &p.ids, &[]));
        assert!(!(PrimaryChange { holder: [2; 4], ..change }).proven(&all, &p.ids, &cache));
        // The union matches, but the game cannot use BuckMe as its secondary account.
        assert!(!(PrimaryChange { buckets: [7_920_000, 5401], ..change }).proven(&all, &p.ids, &cache));
        let alt = PrimaryChange { buckets: [7_920_000, 2], ..change };
        all[8].count = 7_920_000;
        assert!(!alt.proven(&all, &p.ids, &cache));
        all[8].count = 400_000;
        all.push(Item { guid: [7; 4], ..all[0] });
        assert!(!change.proven(&all, &p.ids, &cache));
        let _ = all.pop();
        cache[1].1.as_mut().unwrap().parent = [2; 4];
        assert!(!change.proven(&all, &p.ids, &cache));
    }

    #[test]
    fn primary_does_not_replace_ordinary_payments_or_extended_buckme() {
        let (mut p, _, _, _) = primary_fixture();
        let shop = "a shop purchase";
        assert!(primary_candidate(&p, Ask::Income(5), shop).is_none());
        assert!(primary_candidate(&p, Ask::Charge(0), shop).is_none());
        assert!(primary_candidate(&p, Ask::Charge(1), "a save after sleeping").is_none());
        assert!(primary_candidate(&p, Ask::Charge(7_920_000), shop).is_none());
        p.mine[1].count = 2_000_000;
        assert!(primary_candidate(&p, Ask::Charge(1_650_000), shop).is_none());
        p.mine[1].count = 5401;
        p.mine[0].count = PRIMARY_CAP;
        assert!(primary_candidate(&p, Ask::Charge(1), shop).is_none());
    }

    #[test]
    fn unavailable_bank_funds_do_not_invent_a_dollar_shortage() {
        let mut p = purse_for(vec![cash(1, 11_000_000)]);
        assert!(shortfall(650_000, p.available(None)).is_none());
        assert!(shortfall(650_000, 650_000).is_none());
        assert_eq!(shortfall(650_000, 649_999).unwrap(), "Not enough money. You are $1 short.");
        // A large display alone is never authority to change an account.
        assert!(buckme::account(&p).is_none());
        p.ids.push(([1; 4], buckme::ID));
        let current = buckme::account(&p).unwrap();
        assert_eq!(buckme::change(current.count, Ask::Charge(650_000)), Some(-650_000));
        let outcome = Outcome {
            ask: Ask::Charge(650_000), before: current.count, after: current.count,
            state: Some(6), code: NO_PAYER,
        };
        assert_eq!(outcome.why(), "the game cannot charge this balance");
        assert!(!outcome.charged());
    }

    #[test]
    fn shared_bank_uses_resolved_occupant_after_the_other_accounts_disappear() {
        // 181720: pending $2 cannot take change. Use the shared bank slot.
        let place = ([42; 4], 9);
        let mut mine: Vec<_> = (0..667).map(|i| {
            let count = match i { 0..=16 => 2, 17 => 288_723, _ => 1_500_000 };
            Item { parent: place.0, slot: place.1, ..cash(i, count) }
        }).collect();
        let payer = mine[17];
        let change = cash(800, 2);
        mine.push(change);
        let mut p = purse_for(mine);
        p.ids = vec![(place.0, 0xdb44_180c), (change.parent, bank_pay::SECONDARY)];
        p.crowded.push(place);
        p.into = vec![change, payer];
        assert_eq!(p.available(None), 973_787_423);
        for _ in 0..2 {
            let mut calls = 0;
            let found = p.slot_payer(&[], &[], |q| {
                assert_eq!(q, place);
                calls += 1;
                Some(payer.guid)
            }).unwrap();
            assert_eq!(calls, 1);
            assert_eq!(found.guid, payer.guid);
            assert!(found.count - 2 >= 45_500);
            assert_eq!(p.give_into(&[]).unwrap().guid, payer.guid);
            p.mine.reverse();
        }
    }

    #[test]
    fn shared_bank_rejects_foreign_stale_and_failed_payers() {
        let c = cash(10, 55_000);
        let mut p = purse_for(vec![c, cash(11, 55_000)]);
        p.ids.push((c.parent, 0xdb44_180c));
        p.crowded.push((c.parent, c.slot));
        assert!(p.slot_payer(&[], &[], |_| None).is_none());
        assert!(p.slot_payer(&[], &[], |_| Some(cash(99, 55_000).guid)).is_none());
        assert!(p.slot_payer(&[], &[], |_| Some(p.mine[1].guid)).is_none());
        assert!(p.slot_payer(&[c.guid], &[], |_| Some(c.guid)).is_none());
        assert!(p.slot_payer(&[], &[c.guid], |_| Some(c.guid)).is_none());
        p.mine[0].count = 2;
        assert!(p.slot_payer(&[], &[], |_| Some(c.guid)).is_none());
        p.confirmed = false;
        assert!(p.slot_payer(&[], &[], |_| panic!("unconfirmed bank")).is_none());
    }

    #[test]
    fn full_change_slot_does_not_reject_the_payer_or_next_purchase() {
        let a = cash(1, 60_000);
        let b = cash(2, 50_000);
        let duplicate = Item { guid: [3; 4], ..a };
        let over = cash(4, 7_000_000);
        let mut p = purse_for(vec![a, duplicate, b, over]);
        p.into = vec![over, a, b];
        p.ids = vec![(a.parent, 0x6ab8_1283), (b.parent, 0x3389_4998)];
        let full = [(duplicate.parent, duplicate.slot), (b.parent, b.slot)];
        assert_eq!(p.give_into(&[]).unwrap().guid, a.guid);
        assert_eq!(p.give_into(&full[..1]).unwrap().guid, b.guid);
        assert!(p.give_into(&full).is_none());
        assert_eq!(p.give_into(&[]).unwrap().guid, a.guid);
    }

    fn logged_save() -> (Vec<Item>, Purse) {
        let mut all = vec![cash(1, 7_000_000), cash(2, 7_000_000), cash(3, 5_000_000),
            cash(4, 50_000), cash(5, 30_000), cash(6, 120), cash(7, 20)];
        let w = Item { slot: CASH_SLOT, parent: [0x8000_0000, 0, 9, 10], ..cash(8, 7_920_000) };
        let mut p = purse_for(vec![]);
        p.confirmed = false;
        p.wallet = Some(w.guid);
        p.pocket = w.count;
        p.ids = vec![(w.parent, WALLET)];
        p.into = all.clone();
        all.push(w);
        p.mine = all.clone();
        (all, p)
    }

    #[test]
    fn equal_banks_use_verified_cash_and_refund_only_the_exact_purchase() {
        let (all, mut p) = logged_save();
        assert_eq!(total(&all), 27_000_140);
        p.restrict_fallback(&all);
        assert_eq!(p.display(Some([7_000_000, 0])), 7_000_000);
        assert_eq!(p.display(None), 0);
        assert_eq!(p.mine.len(), 1);
        assert!(p.give_into(&[]).is_none());
        assert!(buckme::account(&p).is_none());
        let move_cash = WalletChange::debit(&p, 8_150, 4, 3).unwrap();
        assert_eq!(move_cash.after, 7_911_850);
        let mut after = all.clone();
        after[7].count = move_cash.after;
        assert!(move_cash.exact(&all, &after));
        assert_eq!(total(&after), 26_991_990);
        assert!(move_cash.reverse(Ask::Income(8_150), 4, 3).unwrap().exact(&after, &all));
        assert!(move_cash.reverse(Ask::Income(8_151), 4, 3).is_none());
        assert!(move_cash.reverse(Ask::Income(8_150), 5, 3).is_none());
        assert!(move_cash.reverse(Ask::Income(8_150), 4, 2).is_none());
        assert_eq!(WalletChange::debit(&p, 650_000, 4, 3).unwrap().after, 7_270_000);
        assert!(WalletChange::debit(&p, 7_920_000, 4, 3).is_none());
        assert!(WalletChange::debit(&p, 0, 4, 3).is_none());
        after[0].count -= 1;
        after[1].count += 1;
        assert!(!move_cash.exact(&all, &after));
    }

    #[test]
    fn full_wallet_can_make_its_own_change_but_cannot_take_income() {
        let (_, mut p) = logged_save();
        p.confirmed = true;
        let wallet = Item { count: WALLET_CAP, ..p.mine[7] };
        p.mine = vec![wallet];
        p.into = p.mine.clone();
        p.pocket = wallet.count;
        assert!(!p.can_receive(&wallet));
        assert!(WalletChange::debit(&p, 5_000, 4, 3).is_none());
        assert_eq!(p.give_into(&[]).unwrap().guid, wallet.guid);
        assert!(p.give_into(&[(wallet.parent, wallet.slot)]).is_none());
        // A full wallet cannot receive change from a bank payer.
        p.mine.push(cash(1, 7_000_000));
        assert!(p.give_into(&[]).is_none());
    }

    #[test]
    fn no_bank_can_use_edited_cash_and_reverse_a_coincidental_balance() {
        let (all, mut p) = logged_save();
        p.confirmed = true;
        p.mine = vec![all[7]];
        p.into = p.mine.clone();
        let debit = WalletChange::debit(&p, 920_000, 4, 3).unwrap();
        assert!(debit.matches_source(&all));
        let mut paid = all.clone();
        paid[7].count = debit.after;
        assert_eq!(paid[7].count, paid[0].count);
        assert_eq!(unique_wallet(&paid, debit.after).unwrap().guid, all[7].guid);
        p.mine[0] = paid[7];
        p.pocket = debit.after;
        let next = WalletChange::debit(&p, 650_000, 4, 3).unwrap();
        assert!(next.matches_source(&paid));
        assert_eq!(next.after, 6_350_000);
        let refund = debit.reverse(Ask::Income(920_000), 4, 3).unwrap();
        assert!(refund.matches_source(&paid));
        assert!(refund.exact(&paid, &all));
        paid[7].guid[3] += 1;
        assert!(!refund.matches_source(&paid));
    }

    #[test]
    fn wallet_identity_and_limit_are_required() {
        for n in 0..7 {
            let (mut all, mut p) = logged_save();
            match n {
                0 => { all[0].count = p.pocket; all[0].slot = CASH_SLOT; }
                1 => p.ids[0].1 = 0,
                2 => all[7].slot = 0,
                3 => all[7].id = 0,
                4 => { all[7].count = WALLET_CAP; p.pocket = WALLET_CAP; }
                5 => p.wallet = Some(all[0].guid),
                _ => all[0].parent = all[7].parent,
            }
            p.restrict_fallback(&all);
            assert!(WalletChange::debit(&p, 1, 4, 3).is_none());
        }
    }

    #[test]
    fn first_order_with_verified_banks_can_charge_one_over_limit_wallet() {
        // Both characters have wallets. Neither a bank transaction nor
        // spending at a native store should be required before checkout.
        let (mut all, mut p) = logged_save();
        let other = Item { parent: [0x8000_0000, 0, 9, 11], slot: CASH_SLOT, ..cash(9, 19_667) };
        all.push(other);
        let bank = Item { count: 5_401, ..all[1] };
        all[1] = bank;
        p.confirmed = true;
        p.mine = vec![bank, all[7]];
        p.into = vec![bank];
        p.ids.extend([(other.parent, WALLET), (bank.parent, buckme::ID)]);
        assert_eq!(p.display(None), 5_401);
        let debit = WalletChange::debit(&p, 1_650_000, 4, 3).unwrap();
        assert!(debit.matches_source(&all));
        assert_eq!(debit.after, 6_270_000);
        let mut paid = all.clone();
        paid[7].count = debit.after;
        assert!(debit.exact(&all, &paid));
        assert!(!debit.matches_source(&paid));
        p.pocket = debit.after;
        p.mine[1] = paid[7];
        assert_eq!(p.display(None), 5_401);
        let refund = debit.reverse(Ask::Income(1_650_000), 4, 3).unwrap();
        assert!(refund.matches_source(&paid) && refund.exact(&paid, &all));
        paid[8].count -= 1;
        assert!(!debit.exact(&all, &paid));
        assert!(WalletChange::debit(&p, 7_000_000, 4, 3).is_none());
    }

    #[test]
    fn extended_buckme_has_priority_when_it_covers_the_entire_order() {
        let (all, mut p) = logged_save();
        let bank = cash(1, 650_001);
        p.confirmed = true;
        p.ids.push((bank.parent, buckme::ID));
        p.mine = vec![all[7], bank];
        assert!(WalletChange::debit(&p, 650_000, 4, 3).is_none());
        // A split would require a $1 change destination. Pay the full
        // price from the wallet before asking for any bank payment.
        p.mine[1].count -= 1;
        let debit = WalletChange::debit(&p, 650_000, 4, 3).unwrap();
        assert_eq!(debit.after, 7_270_000);
    }

    #[test]
    fn matching_carried_counts_do_not_choose_a_character_by_order() {
        let (mut all, mut p) = logged_save();
        let other = Item { parent: [0x8000_0000, 0, 9, 11], slot: CASH_SLOT, ..cash(9, p.pocket) };
        all.push(other);
        p.ids.push((other.parent, WALLET));
        assert!(unique_wallet(&all, p.pocket).is_none());
        all.reverse();
        assert!(unique_wallet(&all, p.pocket).is_none());
        p.restrict_fallback(&all);
        assert!(p.mine.is_empty());
        assert!(WalletChange::debit(&p, 8_150, 4, 3).is_none());
        assert_eq!(p.display(Some([7_000_000, 0])), 7_000_000);
        assert_eq!(p.display(None), 0);
    }

    #[test]
    fn mixed_charge_reserves_one_dollar_in_buckme_and_two_in_native_cash() {
        let bank = cash(1, 400_000);
        let p = purse_for(vec![bank, cash(2, 250_003)]);
        let delta = buckme::change(bank.count, Ask::Charge(650_000)).unwrap();
        assert_eq!(p.available(Some((bank, delta))), 650_000);
        assert_eq!(p.available(None), 649_999);
    }
}
