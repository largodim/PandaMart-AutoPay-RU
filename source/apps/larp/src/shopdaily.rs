//! Automatic takings pin one verified bank stack per request. If the normal
//! BuckMe stack is absent, select a bank from the ordinary income path
//! before sending anything. Never replay a credit on ambiguous evidence.
use super::{CASH, ENDED, INCOME_KEY, Item, JOB, UNCERTAIN, buckme};
use std::sync::atomic::{AtomicBool, Ordering};

static BUSY: AtomicBool = AtomicBool::new(false);
pub(crate) fn busy() -> bool { BUSY.load(Ordering::Acquire) }
pub(crate) fn reset() { BUSY.store(false, Ordering::Release); }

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
                .find(|&(_, amount)| amount > 0) else {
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
    if amount == 0 || !valid_target(c, all) {
        tracing::info!("business: auto collect: no room or invalid bank stack; keeping {due}");
        return None;
    }
    if alternate && !native_room(c.count, amount) { return None; }
    if !native_room(c.count, amount) {
        // Keep the full readback, generation and save/clamp checks together.
        // Never split a deposit at the native limit or retry it as cash.
        drop(job);
        let (paid, after) = unsafe { super::deposit_business(image, inventory, all, due) }?;
        return Some(Start::Extended(paid, after));
    }
    // SAFETY: the verified bank parent and slot are the sole destination.
    if !unsafe { super::lent(image) } { return None; }
    let request = unsafe { super::cash_request(image, inventory, amount, INCOME_KEY, Some(c), &[]) }
        .map_err(|why| tracing::warn!("business: bank request refused: {why}")).ok()?;
    BUSY.store(true, Ordering::Release);
    let live = Live { save, inventory, request, sent: now };
    Some(Start::Sent(Receipt { target: c, alternate, amount, live: Some(live), held: false }))
}

impl Receipt {
    pub(crate) fn alternate(self) -> bool { self.alternate }

    pub(crate) fn record(self) -> String {
        let c = self.target;
        let alternate = if self.alternate { " alternate" } else { "" };
        let suffix = if self.held { " held" } else { "" };
        format!("{} {} {} {} {}{alternate}{suffix}", buckme::key(c.parent), buckme::key(c.guid), c.slot, c.count, self.amount)
    }

    pub(crate) fn parse(words: &[&str]) -> Option<Self> {
        let held = words.last() == Some(&"held");
        let words = if held { &words[..words.len() - 1] } else { words };
        let alternate = words.last() == Some(&"alternate");
        let words = if alternate { &words[..words.len() - 1] } else { words };
        let [parent, guid, slot, before, amount] = words else { return None };
        let target = Item { parent: buckme::parse_key(parent)?, guid: buckme::parse_key(guid)?,
            slot: slot.parse().ok()?, count: before.parse().ok()?, id: CASH };
        let amount = amount.parse().ok()?;
        native_room(target.count, amount).then_some(Self { target, alternate, amount, live: None, held })
    }

    fn observed(self, current: Option<Item>, state: Option<i32>, expired: bool) -> Result {
        let c = self.target;
        let Some(after) = current.filter(|item| super::same_cash(Item { count: item.count, ..c }, *item)) else {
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
                super::same_cash(Item { count: c.count, ..self.target }, c)
                    && alternate_bank(&purse, c, &all)
            })
        } else {
            buckme::account(&purse).filter(|&c| valid_target(c, &all))
        };
        let result = self.observed(account, state, expired);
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
