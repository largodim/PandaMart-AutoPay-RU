//! Vault-only income. An empty account can lose its cash item altogether.
//! Ask the game to refill that slot, never edit a guessed balance or send
//! the same transfer to a second destination on a delayed response.
use super::{CASH, Item, Purse, buckme, daily};
use std::sync::atomic::{AtomicBool, Ordering};

static BUSY: AtomicBool = AtomicBool::new(false);
pub(crate) fn busy() -> bool { BUSY.load(Ordering::Acquire) }
pub(crate) fn set_busy(on: bool) { BUSY.store(on, Ordering::Release); }

const BUCKME_SLOT: u32 = 0x9e5f_7b71;
const BUSY_TEXT: &str = "Payment busy. Try again in a moment.";
const UNVERIFIED: &str = "No verified bank account. Cash stays in the vault.";
pub(crate) const HELD: &str = "Deposit unconfirmed. Further pickups are on hold.";

#[derive(Clone)]
struct Live {
    save: u64,
    inventory: u32,
    request: u64,
    sent: u64,
    before: Vec<Item>,
}

#[derive(Clone)]
pub(crate) struct Receipt {
    target: Item,
    bank: u32,
    pub(crate) amount: u32,
    live: Option<Live>,
    pub(crate) held: bool,
}

pub(crate) enum Payment {
    Paid(u32, Vec<Item>),
    Sent(Receipt),
}

// Only the active character's verified bank can identify an empty sibling.
// A missing bank, a missing cash item and a duplicated item are different.
fn empty_buckme(holder: [u32; 4], children: &[Item], all: &[Item]) -> Result<Option<Item>, &'static str> {
    let mut banks = children.iter().filter(|v| v.id == buckme::ID);
    let Some(bank) = banks.next() else { return Ok(None) };
    if banks.next().is_some() || bank.parent != holder || bank.slot != 0x58dd_14da
        || bank.guid[0] != 0x8000_0000 || all.iter().any(|c| c.parent == bank.guid) {
        return Err(UNVERIFIED);
    }
    Ok(Some(Item { id: CASH, guid: [0; 4], parent: bank.guid, slot: BUCKME_SLOT, count: 0 }))
}

// Use the phone's verified bank destinations if this character has no
// BuckMe account. A shared slot can receive only at its current occupant.
fn alternate(p: &Purse, all: &[Item], mut occupant: impl FnMut(super::Place) -> Option<[u32; 4]>) -> Option<(Item, u32)> {
    if !p.confirmed { return None; }
    p.into.iter().find_map(|c| {
        let &(_, bank) = p.ids.iter().find(|x| x.0 == c.parent)?;
        if matches!(bank, 0 | super::WALLET | buckme::ID | super::bank_pay::SECONDARY) { return None; }
        let guid = occupant((c.parent, c.slot))?;
        let mut hits = all.iter().filter(|s| s.guid == guid);
        let item = *hits.next()?;
        if hits.next().is_some() || item.id != CASH || item.parent != c.parent || item.slot != c.slot
            || item.count <= 0 || Some(guid) == p.wallet || !p.mine.iter().any(|s| super::same_cash(*s, item))
            || room(bank, item.count) == 0 { return None; }
        Some((item, bank))
    })
}

fn room(bank: u32, before: i64) -> u32 {
    let cap = super::cap_of(bank).unwrap_or(super::STACK_MOST);
    if !(0..cap).contains(&before) { return 0; }
    (cap - before) as u32
}

/// # Safety
/// Called once per authorized hold under the save and empire guards on
/// the script thread. The inventory and sample are from this callback.
pub(crate) unsafe fn begin(image: usize, inventory: u32, all: &[Item], due: u64, now: u64) -> Result<Payment, &'static str> {
    let job = super::JOB.try_lock().map_err(|_| BUSY_TEXT)?;
    let save = crate::modsave::generation();
    if job.is_some() || busy() || daily::busy() || due == 0 { return Err(BUSY_TEXT); }
    if *super::UNCERTAIN.lock().unwrap_or_else(|e| e.into_inner()) == Some(save) { return Err(super::CHECK_CASH); }
    // SAFETY: all lookups use this idle player inventory.
    unsafe {
        let p = super::purse(image, inventory, all);
        match buckme::checked_account(&p) {
            Ok(c) => {
                if buckme::daily_amount(c.count, due) == 0 {
                    return Err("BuckMe is full. Cash stays in the vault.");
                }
                // The same native route as ordinary phone income, but pinned
                // to one account. Never spill across banks on a refusal.
                if due <= u64::from(room(buckme::ID, c.count)) {
                    if !daily::valid_target(c, all) { return Err(UNVERIFIED); }
                    return send(image, inventory, all, due, now, c, buckme::ID);
                }
                drop(job);
                return super::deposit_business(image, inventory, all, due)
                    .map(|(paid, after)| Payment::Paid(paid, after))
                    .ok_or_else(|| if *super::UNCERTAIN.lock().unwrap_or_else(|e| e.into_inner()) == Some(save) {
                        HELD
                    } else { "BuckMe could not accept the deposit. Cash stays in the vault." });
            }
            Err(buckme::NO_STACK) => {}
            Err(reason) => {
                tracing::warn!("island safe: BuckMe {reason}");
                return Err(UNVERIFIED);
            }
        }

        let mut holder = None;
        for &(parent, id) in &p.ids {
            if id == super::WALLET || id == super::bank_pay::SECONDARY || !p.mine.iter().any(|c| c.parent == parent) { continue; }
            let account = crate::shop::get_item(image, inventory, parent).ok_or(UNVERIFIED)?;
            if account.guid != parent || account.id != id || id == 0 || account.slot != 0x58dd_14da
                || *holder.get_or_insert(account.parent) != account.parent { return Err(UNVERIFIED); }
        }
        let empty = if let Some(h) = holder {
            let root = crate::shop::get_item(image, inventory, h).ok_or(UNVERIFIED)?;
            if root.id != 0x33d9_3b8c || root.guid != h || root.slot != 0xc83a_e766
                || Some(root.parent) != super::top_item(image, inventory) { return Err(UNVERIFIED); }
            empty_buckme(h, &crate::shop::children(image, inventory, h), all)?
        } else { None };
        let (target, bank) = if let Some(empty) = empty {
            if super::find(image, inventory, empty.parent, CASH, empty.slot).is_some()
                || crate::shop::children(image, inventory, empty.parent).iter().any(|v| v.id == CASH) {
                return Err(UNVERIFIED);
            }
            (empty, buckme::ID)
        } else {
            alternate(&p, all, |(parent, slot)| super::find(image, inventory, parent, CASH, slot))
                .ok_or(UNVERIFIED)?
        };
        send(image, inventory, all, due, now, target, bank)
    }
}

/// # Safety
/// As begin. Caller holds JOB and has pinned the active account.
unsafe fn send(image: usize, inventory: u32, all: &[Item], due: u64, now: u64, target: Item, bank: u32) -> Result<Payment, &'static str> {
    let save = crate::modsave::generation();
    // SAFETY: one native income request on the same game thread.
    unsafe {
        let amount = due.min(u64::from(room(bank, target.count))) as u32;
        if amount == 0 || !super::lent(image) || !super::exact_cash(all.to_vec(), &super::stacks(image, inventory))
            || !crate::modsave::ready() || crate::modsave::generation() != save { return Err(BUSY_TEXT); }
        let request = super::cash_request(image, inventory, amount, super::INCOME_KEY, Some(target), &[])
            .map_err(|_| "Bank refused the deposit. Cash stays in the vault.")?;
        set_busy(true);
        tracing::info!("island safe: requested {amount} via native bank {bank:08x}, before {}", target.count);
        let live = Live { save, inventory, request, sent: now, before: all.to_vec() };
        Ok(Payment::Sent(Receipt { target, bank, amount, live: Some(live), held: false }))
    }
}

impl Receipt {
    pub(crate) fn destination(&self) -> &'static str {
        if self.bank == buckme::ID { "BuckMe" } else { "your bank" }
    }

    // Never persist a request handle. An empty BuckMe slot has no cash GUID.
    pub(crate) fn record(&self) -> String {
        let c = self.target;
        let key = if c.count == 0 { "-".to_owned() } else { buckme::key(c.guid) };
        let suffix = if self.held { " held" } else { "" };
        format!("{} {} {key} {} {} {}{suffix}", self.bank, buckme::key(c.parent), c.slot, c.count, self.amount)
    }

    pub(crate) fn parse(words: &[&str]) -> Option<Self> {
        let held = words.last() == Some(&"held");
        let words = if held { &words[..words.len() - 1] } else { words };
        let [id, parent, key, slot, before, amount] = words else { return None };
        let bank = id.parse().ok()?;
        let amount = amount.parse().ok()?;
        let count = before.parse().ok()?;
        let slot = slot.parse().ok()?;
        if matches!(bank, 0 | super::WALLET) || amount == 0 || amount > room(bank, count) { return None; }
        let guid = if count == 0 {
            if bank != buckme::ID || *key != "-" || slot != BUCKME_SLOT { return None; }
            [0; 4]
        } else {
            if count <= 0 { return None; }
            buckme::parse_key(key)?
        };
        let target = Item { id: CASH, guid, parent: buckme::parse_key(parent)?, slot, count };
        Some(Self { target, bank, amount, live: None, held })
    }

    fn observed(&self, current: Option<Item>, state: Option<i32>, expired: bool) -> daily::Result {
        use daily::Result::*;
        let c = self.target;
        let unresolved = if expired { Uncertain } else { Waiting };
        let got = match current {
            Some(s) if s.parent == c.parent && s.slot == c.slot && s.id == CASH
                && s.guid[0] == 0x8000_0000 && (c.count == 0 || s.guid == c.guid) => s.count.saturating_sub(c.count),
            None if c.count == 0 => 0,
            _ => return unresolved,
        };
        if self.held && got != i64::from(self.amount) { return Uncertain; }
        if (self.live.is_none() || state == Some(5)) && (1..=i64::from(self.amount)).contains(&got) {
            return Credited(got as u32);
        }
        if got == 0 && (self.live.is_none() || state == Some(6)) { return Refused; }
        unresolved
    }

    // A newly created stack may be visible to the cash census before
    // the slot lookup resolves it. Existing stacks keep their identity
    // even when another occupant becomes first after loading a save.
    fn reconcile(&self, all: &[Item], state: Option<i32>, expired: bool) -> daily::Result {
        use daily::Result::*;
        let c = self.target;
        let unresolved = if expired { Uncertain } else { Waiting };
        if all.is_empty() { return unresolved; }
        let mut matches = all.iter().copied().filter(|v|
            if c.count == 0 { v.parent == c.parent } else { v.guid == c.guid });
        let current = matches.next();
        if matches.next().is_some() { return unresolved; }
        // The request record can already be gone when the sampler runs.
        // Accept a missing record only on exact before/after proof for
        // every stack. No partial credit, refusal or second destination.
        if let (Some(live), None, Some(item)) = (&self.live, state, current) {
            if item.id != CASH || item.guid[0] != 0x8000_0000 || item.parent != c.parent || item.slot != c.slot
                || item.count != c.count + i64::from(self.amount) { return unresolved; }
            let mut expected = live.before.clone();
            if c.count == 0 {
                if expected.iter().any(|v| v.guid == item.guid || v.parent == c.parent) { return unresolved; }
                expected.push(item);
            } else {
                let Some(previous) = expected.iter_mut().find(|v| super::same_cash(**v, c)) else { return unresolved };
                previous.count += i64::from(self.amount);
            }
            if super::exact_cash(expected, all) { return Credited(self.amount); }
            return unresolved;
        }
        self.observed(current, state, expired)
    }

    /// # Safety
    /// On the save sampler thread. Never settle from the total phone balance.
    pub(crate) unsafe fn poll(&self, image: usize, inventory: u32, now: u64) -> daily::Result {
        use daily::Result::*;
        let expired = self.live.as_ref().is_none_or(|r| now.saturating_sub(r.sent) >= super::TIMEOUT_S * 1000);
        let unresolved = if expired { Uncertain } else { Waiting };
        // SAFETY: no handle from a different inventory or generation is used.
        unsafe {
            let state = if let Some(r) = &self.live {
                if r.inventory != inventory || r.save != crate::modsave::generation() { return unresolved; }
                let state = super::request_end(image, inventory, r.request).map(|v| v.0);
                if matches!(state, Some(n) if n != 5 && n != 6) {
                    if expired && !self.held { tracing::warn!("island safe: request still pending at timeout ({state:?})"); }
                    return unresolved;
                }
                state
            } else { None };
            let c = self.target;
            if !crate::shop::get_item(image, inventory, c.parent).is_some_and(|v| v.guid == c.parent && v.id == self.bank) {
                return unresolved;
            }
            let all = super::stacks(image, inventory);
            let result = self.reconcile(&all, state, expired);
            if !self.held && result != Waiting {
                let stack = all.iter().find(|v| v.parent == c.parent && (c.count == 0 || v.guid == c.guid));
                tracing::info!("island safe: native bank {:08x}, state {state:?}, balance {:?}, readback {result:?}", self.bank, stack.map(|s| s.count));
            }
            result
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use daily::Result::*;

    const HOLDER: [u32; 4] = [0x8000_0000, 0, 2, 3];
    const BANK: Item = Item { id: buckme::ID, guid: [0x8000_0000, 0, 4, 5], parent: HOLDER, slot: 0x58dd_14da, count: 1 };
    const CASH_ITEM: Item = Item { id: CASH, guid: [0x8000_0000, 0, 6, 7], parent: BANK.guid, slot: BUCKME_SLOT, count: 500 };

    fn receipt(target: Item) -> Receipt {
        Receipt { target, bank: buckme::ID, amount: 500, held: false,
            live: Some(Live { save: 3, inventory: 2, request: 1, sent: 100, before: vec![target] }) }
    }

    #[test]
    fn refill_only_a_single_empty_buckme_under_the_active_holder() {
        assert!(empty_buckme(HOLDER, &[], &[]).unwrap().is_none());
        assert!(empty_buckme([1; 4], &[BANK], &[]).is_err());
        assert!(empty_buckme(HOLDER, &[BANK, BANK], &[]).is_err());
        assert!(empty_buckme(HOLDER, &[BANK], &[CASH_ITEM]).is_err());
        let empty = empty_buckme(HOLDER, &[BANK], &[]).unwrap().unwrap();
        let r = receipt(empty);
        assert_eq!(r.observed(None, None, false), Waiting);
        assert_eq!(r.observed(None, Some(6), false), Refused);
        assert_eq!(r.observed(None, None, true), Uncertain);
        assert_eq!(r.observed(Some(CASH_ITEM), Some(5), false), Credited(500));
        for bad in [Item { parent: HOLDER, ..CASH_ITEM }, Item { slot: 17, ..CASH_ITEM }, Item { count: 501, ..CASH_ITEM }] {
            assert_eq!(r.observed(Some(bad), Some(5), true), Uncertain);
        }
        let loaded = Receipt::parse(&r.record().split_whitespace().collect::<Vec<_>>()).unwrap();
        assert!(loaded.live.is_none());
        assert_eq!(loaded.observed(Some(CASH_ITEM), None, true), Credited(500));
        assert_eq!(loaded.observed(None, None, true), Refused);
    }

    #[test]
    fn lost_request_requires_exact_new_cash_and_unchanged_other_stacks() {
        let mut r = receipt(empty_buckme(HOLDER, &[BANK], &[]).unwrap().unwrap());
        let other = Item { parent: HOLDER, guid: [0x8000_0000, 1, 1, 2], ..CASH_ITEM };
        r.live.as_mut().unwrap().before = vec![other];
        assert_eq!(r.reconcile(&[other, CASH_ITEM], None, false), Credited(500));
        assert_eq!(r.reconcile(&[other, CASH_ITEM], Some(6), true), Uncertain);
        assert_eq!(r.reconcile(&[other, Item { count: 499, ..CASH_ITEM }], None, true), Uncertain);
        assert_eq!(r.reconcile(&[Item { count: 499, ..other }, CASH_ITEM], None, true), Uncertain);
        assert_eq!(r.reconcile(&[other, CASH_ITEM, CASH_ITEM], None, true), Uncertain);
        assert_eq!(r.reconcile(&[other], None, true), Uncertain);
        r.held = true;
        let held = Receipt::parse(&r.record().split_whitespace().collect::<Vec<_>>()).unwrap();
        assert!(held.held);
        assert_eq!(held.reconcile(&[other], None, true), Uncertain);
        assert_eq!(held.reconcile(&[other, CASH_ITEM], None, true), Credited(500));
    }

    #[test]
    fn resuming_a_native_credit_requires_the_same_account_and_item() {
        let r = receipt(CASH_ITEM);
        let after = Item { count: 800, ..CASH_ITEM };
        assert_eq!(r.observed(Some(after), None, true), Uncertain);
        assert_eq!(r.observed(Some(after), Some(6), true), Uncertain);
        assert_eq!(r.observed(Some(after), Some(5), false), Credited(300));
        let loaded = Receipt::parse(&r.record().split_whitespace().collect::<Vec<_>>()).unwrap();
        assert_eq!(loaded.observed(Some(after), None, true), Credited(300));
        assert_eq!(loaded.observed(Some(Item { guid: HOLDER, ..after }), None, true), Uncertain);
        assert_eq!(loaded.observed(Some(CASH_ITEM), None, true), Refused);
        for amount in [0, 399_501, u32::MAX] {
            let bad = Receipt { amount, ..r.clone() }.record();
            assert!(Receipt::parse(&bad.split_whitespace().collect::<Vec<_>>()).is_none());
        }
    }

    #[test]
    fn absent_buckme_uses_only_the_active_banks_resolved_occupant() {
        let first = CASH_ITEM;
        let second = Item { guid: [0x8000_0000, 1, 6, 7], count: 1_499_995, ..first };
        let all = [first, second];
        let mut p = Purse { confirmed: true, into: vec![first], mine: all.to_vec(), wallet: None,
            pocket: 0, ids: vec![(first.parent, 0xdb44_180c)], crowded: vec![(first.parent, first.slot)] };
        let (item, bank) = alternate(&p, &all, |_| Some(second.guid)).unwrap();
        assert_eq!(item.guid, second.guid);
        assert_eq!(room(bank, item.count), 5);
        assert!(alternate(&p, &all, |_| None).is_none());
        p.mine.pop();
        assert!(alternate(&p, &all, |_| Some(second.guid)).is_none());
        for id in [0, super::super::WALLET, buckme::ID] {
            p.ids[0].1 = id;
            assert!(alternate(&p, &all, |_| Some(first.guid)).is_none());
        }
        p.ids[0].1 = super::super::PRIMARY;
        p.confirmed = false;
        assert!(alternate(&p, &all, |_| Some(first.guid)).is_none());
    }
}
