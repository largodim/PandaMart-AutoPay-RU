//! Automatic takings pin one verified bank stack per request. If the normal
//! BuckMe stack is absent, select a bank from the ordinary income path
//! before sending anything. Never replay a credit on ambiguous evidence.
use super::{CASH, ENDED, INCOME_KEY, Item, JOB, UNCERTAIN, buckme};
use std::sync::atomic::{AtomicBool, Ordering};

static BUSY: AtomicBool = AtomicBool::new(false);
pub(crate) fn busy() -> bool { BUSY.load(Ordering::Acquire) }
pub(crate) fn reset() { BUSY.store(false, Ordering::Release); }

// Native money is split between a main account and a smaller account.
// Conservatively bound both slots on the 85k + 15k starter card.
// A missing cash item after a purchase does not delete the bank account.
const SMALL: u32 = 0x2645_7c8e;
const SMALL_SLOT: u32 = 0x0068_54cf;
const SMALL_CAP: i64 = 15_000;
const CARD_CAP: i64 = super::PRIMARY_CAP + SMALL_CAP;

fn card_slot(kind: u32) -> Option<(u32, i64)> {
    match kind {
        SMALL => Some((SMALL_SLOT, SMALL_CAP)),
        super::PRIMARY => Some((super::PRIMARY_CASH_SLOT, super::PRIMARY_CAP)),
        _ => None,
    }
}

fn card_room(kind: u32, before: i64, bank: i64, due: u64) -> u32 {
    let Some((_, cap)) = card_slot(kind) else { return 0 };
    if before < 0 || bank < before || bank >= CARD_CAP || before >= cap { return 0; }
    due.min((cap - before).min(CARD_CAP - bank) as u64) as u32
}

// A destination may be empty only when both inventory readers and the
// active character's own bank path agree. Do not fall back to a wallet,
// a pending transfer, a different character or a remembered cash GUID.
unsafe fn empty_destination(image: usize, inventory: u32, all: &[Item], due: u64) -> Option<(Item, u32)> {
    let save = crate::modsave::generation();
    let balances = unsafe { super::shown_bank(image) }?;
    if !(0..CARD_CAP).contains(&balances[0]) { return None; }
    let paths = unsafe { super::bank_paths::card_paths(image, balances) }?;
    if paths.iter().any(|(p, _)| paths.iter().filter(|(g, _)| p == g).count() != 1) { return None; }
    let mut eligible = Vec::new();
    for (parent, visited_slot) in paths {
        if all.iter().any(|v| v.parent == parent) { continue; }
        let Some(account) = (unsafe { crate::shop::get_item(image, inventory, parent) }) else { continue };
        let Some((slot, _)) = card_slot(account.id) else { continue };
        if account.guid != parent || parent[0] != 0x8000_0000
            || (visited_slot != slot && visited_slot != super::TOP_SLOT)
            || unsafe { super::find(image, inventory, parent, CASH, slot) }.is_some()
            || unsafe { crate::shop::children(image, inventory, parent) }.iter().any(|v| v.id == CASH) {
            continue;
        }
        let amount = card_room(account.id, 0, balances[0], due);
        if amount > 0 {
            let target = Item { id: CASH, guid: [0; 4], parent, count: 0, slot };
            eligible.push((target, amount));
        }
    }
    if !crate::modsave::ready() || crate::modsave::generation() != save
        || unsafe { super::shown_bank(image) } != Some(balances) { return None; }
    // Prefer the same account the title fills first on this card.
    eligible.sort_by_key(|(v, _)| v.slot != SMALL_SLOT);
    let &(target, amount) = eligible.first()?;
    (eligible.iter().filter(|(v, _)| v.slot == target.slot).count() == 1).then_some((target, amount))
}


fn empty_request(c: Item, alternate: bool, amount: u32) -> bool {
    let cap = match c.slot {
        SMALL_SLOT => SMALL_CAP,
        super::PRIMARY_CASH_SLOT => super::PRIMARY_CAP,
        _ => return false,
    };
    alternate && c.id == CASH && c.guid == [0; 4] && c.count == 0
        && c.parent[0] == 0x8000_0000 && amount > 0 && i64::from(amount) <= cap
}

#[derive(Clone, Copy)]
struct Live {
    save: u64,
    inventory: u32,
    request: u64,
    sent: u64,
}

/// Only the identity and amount survive a save. A request handle is never
/// meaningful in a different world.
#[derive(Clone, Copy)]
pub(crate) struct Receipt {
    target: Item,
    alternate: bool,
    pub(crate) amount: u32,
    live: Option<Live>,
    // Once the request no longer blocks other purchases, a partial or zero
    // delta could just be an intervening expense. Preserve this across saves.
    pub(crate) held: bool,
}

pub(crate) enum Start {
    Extended(u32, Vec<Item>),
    Sent(Receipt),
}

#[derive(Debug, PartialEq)]
pub(crate) enum Result {
    Waiting,
    Credited(u32),
    Refused,
    Uncertain,
}

pub(super) fn valid_target(c: Item, all: &[Item]) -> bool {
    c.id == CASH && c.guid[0] == 0x8000_0000 && c.parent[0] == 0x8000_0000
        && all.iter().filter(|v| v.guid == c.guid || v.parent == c.parent).count() == 1
        && all.iter().any(|v| super::same_cash(*v, c))
}

fn native_room(count: i64, amount: u32) -> bool {
    amount > 0 && count > 0 && count <= buckme::NATIVE - i64::from(amount)
}

// Only a verified bank, never carried cash or an ambiguous/crowded stack.
fn alternate_bank(p: &super::Purse, c: Item, all: &[Item]) -> bool {
    p.confirmed && p.into.iter().any(|v| super::same_cash(*v, c))
        && p.ids.iter().any(|&(parent, id)| parent == c.parent && !matches!(id, 0 | super::WALLET | buckme::ID | super::bank_pay::SECONDARY))
        && Some(c.guid) != p.wallet && valid_target(c, all)
}

fn alternate_amount(p: &super::Purse, c: Item, due: u64) -> u32 {
    let id = p.ids.iter().find(|v| v.0 == c.parent).map_or(0, |v| v.1);
    let cap = super::cap_of(id).unwrap_or(buckme::NATIVE).min(buckme::NATIVE);
    if c.count <= 0 || !p.can_receive(&c) { return 0; }
    if card_slot(id).is_some() { return card_room(id, c.count, p.display(None), due); }
    due.min((cap - c.count).max(0) as u64) as u32
}

/// # Safety
/// Same idle, save-guarded inventory sample as deposit_business.
pub(crate) unsafe fn begin(image: usize, inventory: u32, all: &[Item], due: u64, now: u64) -> Option<Start> {
    let job = JOB.try_lock().ok()?;
    let save = crate::modsave::generation();
    if job.is_some() || busy() || super::vault::busy() || *UNCERTAIN.lock().unwrap_or_else(|e| e.into_inner()) == Some(save) {
        return None;
    }
    // SAFETY: the caller has just read all cash on the inventory thread.
    let purse = unsafe { super::purse(image, inventory, all) };
    let (c, amount, alternate) = match buckme::checked_account(&purse) {
        Ok(c) => (c, buckme::daily_amount(c.count, due), false),
        Err(why) if why == buckme::NO_STACK => {
            // Same bank ordering as manual collection, without splitting a
            // single request or bypassing the native account limits.
            let Some((c, amount)) = purse.into.iter().copied()
                .filter(|&c| alternate_bank(&purse, c, all))
                .map(|c| (c, alternate_amount(&purse, c, due)))
                .find(|&(_, amount)| amount > 0)
                .or_else(|| unsafe { empty_destination(image, inventory, all, due) }) else {
                    tracing::info!("business: auto collect: no eligible alternate bank; keeping {due}");
                    return None;
                };
            tracing::info!("business: auto collect: BuckMe stack absent, alternate bank request {amount} of {due}");
            (c, amount, true)
        }
        Err(why) => {
            tracing::info!("business: auto collect: {why}; keeping {due}");
            return None;
        }
    };
    let empty = empty_request(c, alternate, amount);
    if amount == 0 || (!empty && !valid_target(c, all)) {
        tracing::info!("business: auto collect: no room or invalid bank stack; keeping {due}");
        return None;
    }
    if !empty && !native_room(c.count, amount) {
        if alternate { return None; }
        // Keep the full readback, generation and save/clamp checks together.
        // Never split a deposit at the native limit or retry it as cash.
        drop(job);
        let (paid, after) = unsafe { super::deposit_business(image, inventory, all, due) }?;
        return Some(Start::Extended(paid, after));
    }
    // SAFETY: the verified bank parent and slot are the sole destination.
    if !unsafe { super::lent(image) }
        || !super::exact_cash(all.to_vec(), &unsafe { super::stacks(image, inventory) })
        || !crate::modsave::ready() || save != crate::modsave::generation() { return None; }
    let request = unsafe { super::cash_request(image, inventory, amount, INCOME_KEY, Some(c), &[]) }
        .map_err(|why| tracing::warn!("business: bank request refused: {why}")).ok()?;
    BUSY.store(true, Ordering::Release);
    let live = Live { save, inventory, request, sent: now };
    Some(Start::Sent(Receipt { target: c, alternate, amount, live: Some(live), held: false }))
}

impl Receipt {
    pub(crate) fn restored(self) -> bool { self.live.is_none() }

    // Use the fixed starter slot only when its original stack is still
    // present at the ceiling and the active card is also full.
    pub(crate) fn legacy_limit(self, kind: u32) -> Option<u32> {
        let c = self.target;
        if !self.alternate || !self.held || self.live.is_some() || kind != SMALL
            || c.slot != SMALL_SLOT || !(1..SMALL_CAP).contains(&c.count) { return None; }
        let room = (SMALL_CAP - c.count) as u32;
        (room < self.amount).then_some(room)
    }

    /// # Safety
    /// As poll, after an inconclusive restored receipt on the script thread.
    pub(crate) unsafe fn held_limit(self, image: usize, inventory: u32) -> Option<u32> {
        let limit = self.legacy_limit(SMALL)?;
        let save = crate::modsave::generation();
        let target = self.target;
        let account = unsafe { crate::shop::get_item(image, inventory, target.parent) }?;
        if account.guid != target.parent || account.id != SMALL { return None; }
        let balances = unsafe { super::shown_bank(image) }?;
        let all = unsafe { super::stacks(image, inventory) };
        let after = all.iter().copied().find(|&c| self.matches_target(c))?;
        if !self.full_original(after, balances[0]) || !valid_target(after, &all)
            || unsafe { super::find(image, inventory, target.parent, CASH, target.slot) } != Some(target.guid) {
            return None;
        }
        let paths = unsafe { super::bank_paths::card_paths(image, balances) }?;
        if paths.iter().filter(|&&(parent, slot)| parent == target.parent
            && (slot == target.slot || slot == super::TOP_SLOT)).count() != 1
            || !crate::modsave::ready() || save != crate::modsave::generation() { return None; }
        if unsafe { super::shown_bank(image) } != Some(balances) { return None; }
        Some(limit)
    }

    fn full_original(self, item: Item, total: i64) -> bool {
        self.matches_target(item) && total == CARD_CAP && item.count == SMALL_CAP
    }

    fn matches_target(self, item: Item) -> bool {
        let c = self.target;
        if c.count == 0 {
            self.alternate && c.guid == [0; 4] && item.guid[0] == 0x8000_0000
                && item.id == CASH && item.count > 0 && item.parent == c.parent && item.slot == c.slot
        } else {
            super::same_cash(Item { count: item.count, ..c }, item)
        }
    }


    pub(crate) fn alternate(self) -> bool { self.alternate }

    pub(crate) fn record(self) -> String {
        let c = self.target;
        let alternate = if self.alternate { " alternate" } else { "" };
        let suffix = if self.held { " held" } else { "" };
        let guid = if c.guid == [0; 4] { "empty".to_owned() } else { buckme::key(c.guid) };
        format!("{} {guid} {} {} {}{alternate}{suffix}", buckme::key(c.parent), c.slot, c.count, self.amount)
    }

    pub(crate) fn parse(words: &[&str]) -> Option<Self> {
        let held = words.last() == Some(&"held");
        let words = if held { &words[..words.len() - 1] } else { words };
        let alternate = words.last() == Some(&"alternate");
        let words = if alternate { &words[..words.len() - 1] } else { words };
        let [parent, guid, slot, before, amount] = words else { return None };
        let guid = if *guid == "empty" && alternate && *before == "0" { [0; 4] } else { buckme::parse_key(guid)? };
        let target = Item { parent: buckme::parse_key(parent)?, guid,
            slot: slot.parse().ok()?, count: before.parse().ok()?, id: CASH };
        let amount = amount.parse().ok()?;
        (native_room(target.count, amount) || empty_request(target, alternate, amount))
            .then_some(Self { target, alternate, amount, live: None, held })
    }

    fn observed(self, current: Option<Item>, state: Option<i32>, expired: bool) -> Result {
        let c = self.target;
        let Some(after) = current.filter(|item| self.matches_target(*item)) else {
            return if expired { Result::Uncertain } else { Result::Waiting };
        };
        let got = after.count.saturating_sub(c.count);
        // Without a live result, spending can mask a full deposit as a
        // partial payment or a refusal. Never reissue the apparent shortfall.
        if (self.held || self.live.is_none()) && got != i64::from(self.amount) {
            return Result::Uncertain;
        }
        // An old native request cannot complete after a fresh load. Only the
        // pinned stack from the same snapshot can settle a restored receipt.
        if self.live.is_none() || state == Some(5) {
            if (1..=i64::from(self.amount)).contains(&got) {
                return Result::Credited(got as u32);
            }
        }
        if got == 0 && state == Some(6) { return Result::Refused; }
        // A vanished record or a timeout is not a refusal. No second income
        // request, door collection or automatic retry on ambiguous evidence.
        if expired { Result::Uncertain } else { Result::Waiting }
    }

    /// # Safety
    /// Current script thread and player. Re-check the account and generation
    /// before reading any live request. Neither ID is reused after a load.
    pub(crate) unsafe fn poll(self, image: usize, inventory: u32, now: u64) -> Result {
        // A restored or overdue receipt can coexist with a later store job.
        // Never settle from its intermediate inventory.
        if !busy() && !super::idle() { return Result::Waiting; }
        let expired = self.live.is_none_or(|r| now.saturating_sub(r.sent) >= super::TIMEOUT_S * 1000);
        let state = if let Some(r) = self.live {
            if r.save != crate::modsave::generation() || r.inventory != inventory {
                if expired { reset(); return Result::Uncertain; }
                return Result::Waiting;
            }
            // SAFETY: request and inventory both belong to this save.
            let state = unsafe { super::request_end(image, inventory, r.request) }.map(|v| v.0);
            if !expired && !matches!(state, Some(5 | 6)) { return Result::Waiting; }
            state
        } else { None };
        // SAFETY: one observed inventory; never infer a credit from the
        // aggregate (a simultaneous store purchase can alter that total).
        let all = unsafe { super::stacks(image, inventory) };
        let purse = unsafe { super::purse(image, inventory, &all) };
        let account = if self.alternate {
            purse.into.iter().copied().find(|&c| {
                self.matches_target(c) && alternate_bank(&purse, c, &all)
                    && (self.target.count != 0 || (unsafe { super::find(image, inventory, c.parent, CASH, c.slot) } == Some(c.guid)
                        && purse.ids.iter().any(|&(g, id)| g == c.parent && card_slot(id).is_some_and(|(s, _)| s == c.slot))))
            })
        } else {
            buckme::account(&purse).filter(|&c| valid_target(c, &all))
        };
        // A definitive native refusal can leave the slot empty. A missing
        // result alone, or a different bank, never permits another attempt.
        let empty_refused = state == Some(6) && !self.held && account.is_none() && purse.confirmed
            && empty_request(self.target, self.alternate, self.amount)
            && unsafe { empty_destination(image, inventory, &all, u64::from(self.amount)) }
                .is_some_and(|(c, amount)| amount == self.amount && super::same_cash(c, self.target));
        let result = if empty_refused { Result::Refused } else { self.observed(account, state, expired) };
        if result != Result::Waiting && (busy() || result != Result::Uncertain) {
            ENDED.fetch_add(1, Ordering::AcqRel);
            reset();
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn receipt() -> Receipt {
        let target = Item { id: CASH, guid: [0x8000_0000, 1, 2, 3], parent: [0x8000_0000, 5, 6, 7], slot: 8, count: 1000 };
        Receipt { target, alternate: false, amount: 500, held: false, live: Some(Live { inventory: 1, request: 2, sent: 0, save: 1 }) }
    }

    #[test]
    fn starter_card_caps_new_requests_before_issuing_them() {
        let c = Item { count: 13_750, slot: SMALL_SLOT, ..receipt().target };
        let main = Item { count: 85_000, slot: super::super::PRIMARY_CASH_SLOT,
            parent: [0x8000_0000, 0, 7, 8], guid: [0x8000_0000, 0, 8, 9], ..c };
        let p = super::super::Purse { confirmed: true, into: vec![main, c], mine: vec![main, c],
            wallet: None, pocket: 0, ids: vec![(c.parent, SMALL), (main.parent, super::super::PRIMARY)], crowded: vec![] };
        assert_eq!(alternate_amount(&p, main, 1890), 0);
        assert_eq!(alternate_amount(&p, c, 1890), 1250);
        assert_eq!(card_room(SMALL, 15_000, 100_000, 640), 0);
        assert_eq!(card_room(SMALL, 2_000, 2_000, 640), 640);
        assert_eq!(card_room(SMALL, 0, 0, 1400), 1400);
        assert_eq!(card_room(SMALL, 1, 99_980, 700), 20);
        assert_eq!(card_room(super::super::bank_pay::SECONDARY, 0, 0, 1000), 0);
        assert_eq!(card_room(super::super::PRIMARY, 0, 15_000, 100_000), 85_000);
    }

    #[test]
    fn restored_overflow_requires_the_right_bank_slot_and_no_live_request() {
        let c = Item { count: 13_750, slot: SMALL_SLOT, ..receipt().target };
        let r = Receipt { alternate: true, target: c, held: true, amount: 1890, ..receipt() };
        assert_eq!(r.legacy_limit(SMALL), None);
        let r = Receipt { live: None, ..r };
        assert_eq!(r.legacy_limit(SMALL), Some(1250));
        let full = Item { count: SMALL_CAP, ..c };
        assert!(r.full_original(full, CARD_CAP));
        assert!(!r.full_original(full, CARD_CAP - 1));
        assert!(!r.full_original(Item { count: 2000, ..full }, CARD_CAP));
        assert!(!r.full_original(Item { guid: c.parent, ..full }, CARD_CAP));
        assert_eq!(r.legacy_limit(super::super::PRIMARY), None);
        assert_eq!(Receipt { held: false, ..r }.legacy_limit(SMALL), None);
        assert_eq!(Receipt { amount: 1250, ..r }.legacy_limit(SMALL), None);
        assert_eq!(Receipt { alternate: false, ..r }.legacy_limit(SMALL), None);
        assert_eq!(Receipt { target: Item { slot: 7, ..c }, ..r }.legacy_limit(SMALL), None);
        assert_eq!(r.observed(Some(Item { count: 15_000, ..c }), None, true), Result::Uncertain);
    }

    #[test]
    fn empty_slot_survives_reload_and_only_accepts_cash_in_that_slot() {
        let c = Item { count: 0, slot: SMALL_SLOT, guid: [0; 4], ..receipt().target };
        let r = Receipt { target: c, alternate: true, ..receipt() };
        let restored = Receipt::parse(&r.record().split_whitespace().collect::<Vec<_>>()).unwrap();
        assert_eq!(restored.record(), r.record());
        let cash = Item { count: 500, guid: [0x8000_0000, 0, 3, 4], ..c };
        assert_eq!(r.observed(Some(cash), Some(5), false), Result::Credited(500));
        assert_eq!(restored.observed(Some(cash), None, true), Result::Credited(500));
        for wrong in [Item { slot: 9, ..cash }, Item { parent: cash.guid, ..cash },
            Item { guid: [0; 4], ..cash }, Item { count: 400, ..cash }] {
            assert_eq!(restored.observed(Some(wrong), None, true), Result::Uncertain);
        }
        assert_eq!(restored.observed(None, None, true), Result::Uncertain);
        for bad in [Receipt { alternate: false, ..r }, Receipt { amount: 15_001, ..r },
            Receipt { target: Item { slot: 9, ..c }, ..r }, Receipt { target: Item { count: 1, ..c }, ..r }] {
            assert!(Receipt::parse(&bad.record().split_whitespace().collect::<Vec<_>>()).is_none());
        }
    }

    #[test]
    fn alternate_bank_is_pinned_and_caps_payment() {
        let c = receipt().target;
        let mut p = super::super::Purse { confirmed: true, into: vec![c], mine: vec![c],
            wallet: None, pocket: 0, ids: vec![(c.parent, super::super::PRIMARY)], crowded: vec![] };
        assert!(alternate_bank(&p, c, &[c]));
        assert_eq!(alternate_amount(&p, c, 100_000), 84_000);
        p.ids[0].1 = super::super::bank_pay::SECONDARY;
        assert!(!alternate_bank(&p, c, &[c]));
        assert_eq!(alternate_amount(&p, c, 100_000), 0);
        p.ids[0].1 = super::super::PRIMARY;
        assert!(!alternate_bank(&p, c, &[c, c]));
        p.confirmed = false;
        assert!(!alternate_bank(&p, c, &[c]));
        p.confirmed = true;
        p.wallet = Some(c.guid);
        assert!(!alternate_bank(&p, c, &[c]));
    }

    #[test]
    fn alternate_receipt_survives_reload_and_cannot_switch_accounts() {
        let r = Receipt { alternate: true, held: true, ..receipt() };
        let restored = Receipt::parse(&r.record().split_whitespace().collect::<Vec<_>>()).unwrap();
        assert!(restored.alternate && restored.held && restored.live.is_none());
        let other = Item { count: 1500, slot: 9, ..r.target };
        assert_eq!(restored.observed(Some(other), None, true), Result::Uncertain);
        let after = Item { count: 1500, ..r.target };
        assert_eq!(restored.observed(Some(after), None, true), Result::Credited(500));
    }

    #[test]
    fn native_only_below_the_limit_and_only_one_stack() {
        assert!(native_room(399_999, 1));
        assert!(!native_room(399_999, 2));
        assert!(!native_room(400_000, 1));
        let c = receipt().target;
        assert!(valid_target(c, &[c]));
        assert!(!valid_target(c, &[c, c]));
    }

    #[test]
    fn daily_income_requires_this_account_and_a_real_result() {
        let r = receipt();
        let after = Item { count: 1500, ..r.target };
        let other = Item { parent: [0x8000_0000, 5, 6, 9], ..after };
        assert_eq!(r.observed(Some(other), Some(5), true), Result::Uncertain);
        assert_eq!(r.observed(Some(r.target), Some(6), false), Result::Refused);
        assert_eq!(r.observed(Some(after), Some(6), true), Result::Uncertain);
        assert_eq!(r.observed(Some(r.target), None, true), Result::Uncertain);
        assert_eq!(r.observed(Some(r.target), Some(5), false), Result::Waiting);
        assert_eq!(r.observed(Some(after), Some(5), true), Result::Credited(500));
        assert_eq!(r.observed(Some(Item { count: 1200, ..after }), Some(5), false), Result::Credited(200));
        assert_eq!(r.observed(Some(Item { count: 1501, ..after }), Some(5), true), Result::Uncertain);
    }

    #[test]
    fn spending_after_timeout_cannot_trigger_a_second_credit_even_after_reload() {
        let r = Receipt { held: true, ..receipt() };
        let restored = Receipt::parse(&r.record().split_whitespace().collect::<Vec<_>>()).unwrap();
        assert!(restored.held);
        for (receipt, state) in [(r, Some(5)), (restored, None)] {
            let after = |count| Some(Item { count, ..receipt.target });
            assert_eq!(receipt.observed(after(1450), state, true), Result::Uncertain);
            assert_eq!(receipt.observed(after(1000), state, true), Result::Uncertain);
            assert_eq!(receipt.observed(after(1000), Some(6), true), Result::Uncertain);
            assert_eq!(receipt.observed(after(1500), state, true), Result::Credited(500));
        }
    }

    #[test]
    fn restored_receipt_checks_the_saved_stack_without_a_live_handle() {
        let r = receipt();
        let restored = Receipt::parse(&r.record().split_whitespace().collect::<Vec<_>>()).unwrap();
        assert!(restored.live.is_none());
        assert_eq!(restored.observed(Some(r.target), None, true), Result::Uncertain);
        assert_eq!(restored.observed(Some(Item { count: 1500, ..r.target }), None, true), Result::Credited(500));
        assert_eq!(restored.observed(None, None, true), Result::Uncertain);
    }

    #[test]
    fn reload_before_timeout_cannot_replay_a_masked_credit() {
        for alternate in [false, true] {
            let r = Receipt { alternate, ..receipt() };
            let restored = Receipt::parse(&r.record().split_whitespace().collect::<Vec<_>>()).unwrap();
            for count in [900, 1000, 1250, 1499, 1501] {
                let after = Item { count, ..r.target };
                assert_eq!(restored.observed(Some(after), None, true), Result::Uncertain);
            }
        }
    }
}
