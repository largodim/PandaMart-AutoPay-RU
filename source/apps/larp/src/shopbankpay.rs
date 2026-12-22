//! Pay a business's exact BuckMe balance through native removals. The
//! normal $1 change request cannot empty an account, and a full primary
//! account can be refused as its payer. Never write zero into a cash cell.
use super::{
    AMBIGUOUS, CASH, CHECK_CASH, Item, NO_PAYER, Next, PRIMARY, Purse, UNCERTAIN, WALLET,
    bank_paths, call, exact_cash, same_cash,
};
use crate::shop::{REMOVE_REQUEST, get_item, remove_struct};

const REMOVED: u32 = 0x2580_f5bb;
pub(super) const SECONDARY: u32 = 0x7215_1ac3;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Stage {
    First,
    Second,
    Refund,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Action {
    Wait,
    DebitNext,
    Refund,
    Paid,
    Refused,
    Uncertain,
}

pub(super) struct Bill {
    save: u64,
    inventory: u32,
    balances: [i64; 2],
    before: Vec<Item>,
    first: Item,
    second: Option<Item>,
    first_parent: Item,
    stage: Stage,
}

type Guid = [u32; 4];

// A wallet, the secondary bucket and the other character's cash must
// never be used to fill a gap. Each account must have one live cash item.
fn sources(
    all: &[Item],
    active: &[Guid],
    ids: &[(Guid, u32)],
    balances: [i64; 2],
) -> Option<Vec<Item>> {
    if balances[0] <= 0 || balances[1] < 0 {
        return None;
    }
    let mut payers = Vec::new();
    let mut sums = [0i64; 2];
    for (index, &parent) in active.iter().enumerate() {
        if active[..index].contains(&parent) {
            return None;
        }
        let mut kinds = ids.iter().filter(|pair| pair.0 == parent);
        let kind = kinds.next()?.1;
        if kinds.next().is_some() || matches!(kind, 0 | WALLET | CASH) {
            return None;
        }
        let c = *all.iter().find(|v| v.parent == parent)?;
        if c.count <= 0 || !super::daily::valid_target(c, all) {
            return None;
        }
        let i = usize::from(kind == SECONDARY);
        sums[i] = sums[i].checked_add(c.count)?;
        if i == 0 {
            payers.push(c);
        }
    }
    if sums != balances || !(1..=2).contains(&payers.len()) {
        return None;
    }
    // Check the previously refused primary first. If the game refuses
    // it, the other account has not been touched.
    payers.sort_by_key(|c| {
        (
            !ids.contains(&(c.parent, PRIMARY)),
            std::cmp::Reverse(c.count),
        )
    });
    Some(payers)
}

fn live(save: u64) -> bool {
    crate::modsave::ready() && crate::modsave::generation() == save
}

// Re-read the actual bank paths even if combining amounts gives one
// answer. This also validates slot occupancy and inventory GUIDs.
unsafe fn observed(image: usize, inv: u32, all: &[Item], balances: [i64; 2]) -> Option<Vec<Item>> {
    let mut cache = Vec::new();
    let mut ids = Vec::new();
    for c in all {
        if ids.iter().any(|&(g, _)| g == c.parent) {
            continue;
        }
        let id = unsafe { super::item_id(image, inv, c.parent, &mut cache) };
        ids.push((c.parent, id));
    }
    let (active, _) = unsafe { bank_paths::resolve(image, inv, balances, all, &cache) }?;
    sources(all, &active, &ids, balances)
}

/// # Safety
/// On the current script thread under the money job guard. No request
/// may be in flight when asking for a debit.
unsafe fn debit(image: usize, inv: u32, c: Item) -> Option<u64> {
    let handler = image + REMOVE_REQUEST;
    if handler == 0 || c.id != CASH || c.count <= 0 {
        return None;
    }
    let args = remove_struct(CASH, c.guid, c.count, REMOVED);
    let r = unsafe { call(handler, &[u64::from(inv), args as u64]) }[0] & 0xffff_ffff;
    tracing::info!(
        "money: BuckMe exact debit of {} requested, ticket {r:#x}",
        c.count
    );
    (r != 0).then_some(r)
}

/// # Safety
/// Same as shopmoney::start. Only a full-price business purchase enters
/// this route, before any wallet, change or mixed payment request.
pub(super) unsafe fn begin(
    image: usize,
    inventory: u32,
    all: &[Item],
    p: &Purse,
    balances: [i64; 2],
    price: u32,
) -> Result<(u64, Bill), String> {
    let save = crate::modsave::generation();
    if *UNCERTAIN.lock().unwrap_or_else(|e| e.into_inner()) == Some(save) {
        return Err(CHECK_CASH.into());
    }
    if !p.confirmed || !live(save) || price == 0 || i64::from(price) != balances[0] {
        return Err(AMBIGUOUS.into());
    }
    // SAFETY: the inventory belongs to this script callback throughout.
    unsafe {
        let parts = observed(image, inventory, all, balances).ok_or(AMBIGUOUS)?;
        if parts
            .iter()
            .any(|c| !p.mine.iter().any(|v| same_cash(*c, *v)) || Some(c.guid) == p.wallet)
        {
            return Err(AMBIGUOUS.into());
        }
        let first = parts[0];
        let first_parent = get_item(image, inventory, first.parent).ok_or(AMBIGUOUS)?;
        let bill = Bill {
            save,
            inventory,
            balances,
            before: all.to_vec(),
            first,
            first_parent,
            second: parts.get(1).copied(),
            stage: Stage::First,
        };
        if first_parent.guid != first.parent
            || !p.ids.contains(&(first.parent, first_parent.id))
            || !exact_cash(all.to_vec(), &super::stacks(image, inventory))
            || !live(save)
        {
            return Err(AMBIGUOUS.into());
        }
        let r = debit(image, inventory, first).ok_or(super::UNAVAILABLE)?;
        Ok((r, bill))
    }
}

impl Bill {
    pub(super) fn paid(&self) -> i64 {
        if self.stage == Stage::First {
            0
        } else {
            self.first.count
        }
    }

    fn expected(&self, taken: usize, now: &[Item], shown: Option<[i64; 2]>) -> bool {
        let mut balance = self.balances;
        let mut cash = self.before.clone();
        for part in [Some(self.first), self.second].into_iter().take(taken) {
            let Some(c) = part else { return false };
            balance[0] -= c.count;
            cash.retain(|v| v.guid != c.guid);
        }
        Some(balance) == shown && exact_cash(cash, now)
    }

    fn restored(&self, now: &[Item], shown: Option<[i64; 2]>) -> bool {
        // Refilling an emptied slot can give it a new GUID. No other
        // money item, including cash belonging to someone else, may change.
        let mut restored = now.to_vec();
        let Some(c) = restored.iter_mut().find(|c| c.parent == self.first.parent) else {
            return false;
        };
        if !super::daily::valid_target(*c, now) {
            return false;
        }
        c.guid = self.first.guid;
        self.expected(0, &restored, shown)
    }

    fn action(
        &self,
        current: bool,
        state: Option<i32>,
        expired: bool,
        now: &[Item],
        shown: Option<[i64; 2]>,
    ) -> Action {
        if !current {
            return Action::Uncertain;
        }
        let done = state == Some(5) || state.is_none();
        let first = self.stage == Stage::First;
        if self.stage == Stage::Refund {
            if done && self.restored(now, shown) {
                return Action::Refused;
            }
        } else {
            let n = usize::from(!first);
            if done && self.expected(n + 1, now, shown) {
                return if first && self.second.is_some() {
                    Action::DebitNext
                } else {
                    Action::Paid
                };
            }
            if state == Some(6) && self.expected(n, now, shown) {
                return if first {
                    Action::Refused
                } else {
                    Action::Refund
                };
            }
        }
        if expired {
            Action::Uncertain
        } else {
            Action::Wait
        }
    }

    // Only a confirmed, unchanged first debit can be returned, once,
    // to its own empty account. No automatic refund on an unknown result.
    unsafe fn refund(&mut self, image: usize, now: &[Item]) -> Option<u64> {
        let inv = self.inventory;
        let c = self.first;
        let other = self.second?;
        let remaining = [other.count, self.balances[1]];
        unsafe {
            let active = observed(image, inv, now, remaining)?;
            if active.len() != 1
                || !same_cash(active[0], other)
                || !same_cash(get_item(image, inv, c.parent)?, self.first_parent)
                || super::find(image, inv, c.parent, CASH, c.slot).is_some()
                || !self.expected(1, &super::stacks(image, inv), super::shown_bank(image))
                || !live(self.save)
            {
                return None;
            }
            self.stage = Stage::Refund;
            tracing::warn!(
                "money: returning the first BuckMe debit of {} to its original account",
                c.count
            );
            super::cash_request(
                image,
                inv,
                u32::try_from(c.count).ok()?,
                super::INCOME_KEY,
                Some(c),
                &[],
            )
            .ok()
        }
    }

    /// # Safety
    /// Only the transaction owning JOB may process this request.
    pub(super) unsafe fn advance(
        &mut self,
        image: usize,
        state: Option<i32>,
        code: u32,
        expired: bool,
        now: &[Item],
    ) -> Next {
        let inv = self.inventory;
        let current = live(self.save);
        let shown = if current {
            unsafe { super::shown_bank(image) }
        } else {
            None
        };
        let action = self.action(current, state, expired, now, shown);
        if action == Action::Wait {
            return Next::Wait;
        }
        tracing::info!(
            "money: BuckMe exact {:?}: {action:?}, state {state:?}, code {code:#x}, bank {shown:?}",
            self.stage
        );
        match action {
            Action::Paid => return Next::Over(Some(5), 0),
            Action::Refused => return Next::Over(Some(6), if code == 0 { NO_PAYER } else { code }),
            Action::DebitNext => {
                // SAFETY: no unconfirmed request, same save, same accounts.
                if let Some(c) = self.second
                    && let Some(parts) =
                        unsafe { observed(image, inv, now, [c.count, self.balances[1]]) }
                    && parts.len() == 1
                    && same_cash(parts[0], c)
                    && exact_cash(now.to_vec(), &unsafe { super::stacks(image, inv) })
                    && live(self.save)
                    && let Some(r) = unsafe { debit(image, inv, c) }
                {
                    self.stage = Stage::Second;
                    return Next::Sent(r);
                }
            }
            _ => {}
        }
        if matches!(action, Action::DebitNext | Action::Refund)
            && let Some(r) = unsafe { self.refund(image, now) }
        {
            return Next::Sent(r);
        }
        *UNCERTAIN.lock().unwrap_or_else(|e| e.into_inner()) = Some(self.save);
        tracing::error!(
            "money: unconfirmed BuckMe purchase stopped, no further automatic debit or refund"
        );
        Next::Over(Some(6), NO_PAYER)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shopmoney::{Ask, Outcome};

    fn g(n: u32) -> Guid {
        [0x8000_0000, 0, 10, n]
    }
    fn cash(n: u32, count: i64) -> Item {
        Item {
            id: CASH,
            guid: g(n + 20),
            parent: g(n),
            count,
            slot: 100 + n,
        }
    }
    fn fixture() -> (Bill, Vec<(Guid, u32)>) {
        let first = cash(1, 85_000);
        let second = cash(2, 15_000);
        let extra = cash(3, 2_000);
        let wallet = cash(4, 603);
        let before = vec![
            cash(5, 95_000),
            second,
            extra,
            cash(6, 5_000),
            wallet,
            first,
        ];
        let ids = vec![
            (g(5), 0x3389_4998),
            (g(2), 0x2645_7c8e),
            (g(3), SECONDARY),
            (g(6), 0x2645_7c8e),
            (g(4), WALLET),
            (g(1), PRIMARY),
        ];
        let first_parent = Item {
            id: PRIMARY,
            guid: g(1),
            parent: g(9),
            count: 1,
            slot: 9,
        };
        (
            Bill {
                save: 1,
                inventory: 7,
                before,
                balances: [100_000, 2_000],
                first,
                first_parent,
                second: Some(second),
                stage: Stage::First,
            },
            ids,
        )
    }

    #[test]
    fn observed_card_after_spending_46_does_not_borrow_secondary_cash() {
        let (b, ids) = fixture();
        let mine = vec![b.first, cash(2, 14_954), cash(3, 2_000), cash(4, 15)];
        let wallet = mine[3];
        let into = mine[..3].to_vec();
        let p = Purse {
            confirmed: true,
            mine,
            into,
            wallet: Some(wallet.guid),
            pocket: 15,
            ids,
            crowded: Vec::new(),
        };
        let card = p.display(Some([99_954, 2_000]));
        assert_eq!(card, 99_954);
        assert_eq!(p.display(None), card);
        assert_eq!(
            super::super::shortfall(100_000, card).as_deref(),
            Some("Not enough money. You are $46 short.")
        );
        assert!(super::super::shortfall(100_000, p.display(Some([100_000, 2_000]))).is_none());
    }
    #[test]
    fn liquor_store_only_debits_the_verified_buckme_card() {
        let (mut b, ids) = fixture();
        let mut now = b.before.clone();
        now.reverse();
        let payers = sources(&now, &[g(2), g(3), g(1)], &ids, b.balances).unwrap();
        assert_eq!(
            payers
                .iter()
                .map(|c| (c.parent, c.count))
                .collect::<Vec<_>>(),
            [(g(1), 85_000), (g(2), 15_000)]
        );
        now.retain(|c| c.parent != g(1));
        assert_eq!(
            b.action(true, Some(5), false, &now, Some([15_000, 2_000])),
            Action::DebitNext
        );
        b.stage = Stage::Second;
        assert_eq!(b.paid(), 85_000);
        let last = sources(&now, &[g(3), g(2)], &ids, [15_000, 2_000]).unwrap();
        assert_eq!(last.len(), 1);
        assert!(same_cash(last[0], payers[1]));
        now.retain(|c| c.parent != g(2));
        let shown = Some([0, 2_000]);
        assert_eq!(b.action(true, Some(5), false, &now, shown), Action::Paid);
        let o = Outcome {
            ask: Ask::Charge(100_000),
            state: Some(5),
            code: 0,
            before: super::super::total(&b.before),
            after: super::super::total(&now),
        };
        assert!(o.charged());
        assert_eq!(o.delta(), -100_000);
        assert!(exact_cash(
            vec![
                cash(3, 2_000),
                cash(4, 603),
                cash(5, 95_000),
                cash(6, 5_000)
            ],
            &now
        ));
    }

    #[test]
    fn exactly_one_empty_card_no_secondary_or_cash_is_required() {
        let (mut b, ids) = fixture();
        b.second = None;
        b.before = vec![cash(1, 85_000)];
        b.balances = [85_000, 0];
        assert_eq!(
            sources(&b.before, &[g(1)], &ids, b.balances).unwrap().len(),
            1
        );
        assert_eq!(
            b.action(true, Some(5), false, &[], Some([0, 0])),
            Action::Paid
        );
        assert_eq!(
            b.action(true, Some(5), false, &[], Some([85_000, 0])),
            Action::Wait
        );
        assert_eq!(
            b.action(true, Some(6), false, &b.before, Some(b.balances)),
            Action::Refused
        );
    }

    #[test]
    fn a_missing_or_untrusted_source_cannot_use_cash_or_the_other_bucket() {
        let (b, ids) = fixture();
        let active = [g(1), g(2), g(3)];
        assert!(sources(&b.before, &active, &ids, [102_000, 0]).is_none());
        assert!(sources(&b.before, &active, &ids, [100_001, 2_000]).is_none());
        assert!(sources(&b.before, &[g(1), g(2), g(3), g(4)], &ids, [100_603, 2_000]).is_none());
        assert!(sources(&b.before, &[g(1), g(1), g(3)], &ids, [170_000, 2_000]).is_none());
        let mut bad = b.before.clone();
        bad.push(b.first);
        assert!(sources(&bad, &active, &ids, b.balances).is_none());
        let mut missing = ids;
        missing.retain(|&(id, _)| id != g(1));
        assert!(sources(&b.before, &active, &missing, b.balances).is_none());
    }

    #[test]
    fn refused_second_part_is_returned_to_the_same_slot_once() {
        let (mut b, _) = fixture();
        let mut now = b.before.clone();
        now.retain(|v| v.parent != g(1));
        b.stage = Stage::Second;
        assert_eq!(
            b.action(true, Some(6), false, &now, Some([15_000, 2_000])),
            Action::Refund
        );
        b.stage = Stage::Refund;
        assert_eq!(
            b.action(true, Some(6), true, &now, Some([15_000, 2_000])),
            Action::Uncertain
        );
        now.push(Item {
            guid: g(81),
            ..b.first
        });
        assert_eq!(
            b.action(true, Some(5), false, &now, Some(b.balances)),
            Action::Refused
        );
        now.last_mut().unwrap().slot += 1;
        assert_eq!(
            b.action(true, Some(5), true, &now, Some(b.balances)),
            Action::Uncertain
        );
    }

    #[test]
    fn a_timeout_reload_or_wrong_payer_cannot_authorize_a_retry() {
        let (mut b, _) = fixture();
        let mut now = b.before.clone();
        now.retain(|v| v.parent != g(1));
        let after = Some([15_000, 2_000]);
        assert_eq!(
            b.action(false, Some(5), false, &now, after),
            Action::Uncertain
        );
        b.stage = Stage::Second;
        assert_eq!(b.action(true, None, false, &now, after), Action::Wait);
        assert_eq!(b.action(true, None, true, &now, after), Action::Uncertain);
        assert_eq!(b.action(true, Some(6), true, &now, None), Action::Uncertain);
        now.retain(|v| v.parent != g(2));
        let final_balance = Some([0, 2_000]);
        assert_eq!(
            b.action(true, Some(6), true, &now, final_balance),
            Action::Uncertain
        );
        assert_eq!(
            b.action(true, Some(5), true, &now, Some([2, 1_998])),
            Action::Uncertain
        );
        now[0].count -= 1;
        now[1].count += 1;
        assert_eq!(
            b.action(true, Some(5), true, &now, final_balance),
            Action::Uncertain
        );
    }
}
