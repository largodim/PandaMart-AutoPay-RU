//! Cash reaches BuckMe only on a hold inside the vault. The save sampler owns
//! both snapshots, so a save sees the same transfer on both sides.
use super::{GET_ENTITY_COORDS, call, islandcouriers, unplace};
use crate::modaddr::Addr;
use crate::shop::Item;
use crate::shopempire::{self, IslandView};
use crate::shopmoney::{money, vault};
use crate::shopprompt::{self, Source::IslandSafe};
use larp_hle::settings::shop as menu;
use std::sync::Mutex;

const IN_ANY_VEHICLE: Addr = Addr(0x4bf_5e90);

fn distance([x, y, z]: [f32; 3]) -> Option<f32> {
    let [sx, sy, floor] = islandcouriers::SAFE;
    let d = (x - sx).hypot(y - sy);
    // The rear wall is north of this point. The south approach leaves
    // room for the player to stand east of the porter.
    (y < sy - 0.10 && d < 1.85 && (z - floor - 1.0).abs() < 0.65).then_some(d)
}

fn available() -> bool {
    islandcouriers::safe_ready()
        && crate::shopisland::complete()
        && !crate::shopclock::standing()
        && !menu::phone()
        && menu::screen() == menu::Screen::Away
}

#[derive(Default)]
enum Phase {
    #[default]
    Idle,
    Offered(i64),
    Counting {
        amount: i64,
        until: u64,
    },
    Notice(String, u64),
}

#[derive(Default)]
struct Visit {
    generation: u64,
    last: u64,
    phase: Phase,
}

static VISIT: Mutex<Option<Visit>> = Mutex::new(None);

impl Visit {
    fn line(&mut self, view: &IslandView, now: u64, down: bool, pressed: bool) -> String {
        // A stale HUD line, a load and arrival with Y down all require a
        // release before a fresh hold can start.
        if self.generation != view.generation || now.saturating_sub(self.last) >= 600 {
            self.phase = Phase::Idle;
        }
        self.generation = view.generation;
        self.last = now;
        match &self.phase {
            Phase::Notice(text, until) if now < *until => return text.clone(),
            Phase::Counting { until, .. } if now < *until => return "Counting the cash.".into(),
            Phase::Counting { .. } => {
                let text = "Payment busy. Try again in a moment.".to_owned();
                self.phase = Phase::Notice(text.clone(), now + 3000);
                return text;
            }
            // A second courier can arrive mid-hold. Keep the amount that
            // was shown when Y went down and leave the difference here.
            Phase::Offered(amount) if *amount <= view.safe && (pressed || down) => {
                if pressed {
                    self.phase = Phase::Counting {
                        amount: *amount,
                        until: now + 1500,
                    };
                    return "Counting the cash.".into();
                }
                return offer(*amount);
            }
            _ => self.phase = Phase::Idle,
        }
        if view.safe <= 0 {
            if view.pending.iter().any(|&n| n > 0) {
                "The vault is empty. Cash is on the way.".into()
            } else {
                "The vault is empty.".into()
            }
        } else if down {
            "Release Y to collect from the vault.".into()
        } else {
            self.phase = Phase::Offered(view.safe);
            offer(view.safe)
        }
    }

    fn take(&mut self, generation: u64, now: u64) -> Option<i64> {
        let Phase::Counting { amount, until } = self.phase else {
            return None;
        };
        self.phase = Phase::Idle;
        (generation == self.generation && now == self.last && now < until).then_some(amount)
    }
}

fn offer(amount: i64) -> String {
    format!("Hold Y   Collect {} from the vault", money(amount))
}

/// # Safety
/// On the save sampler's script thread with its current player.
pub(crate) unsafe fn prompt(image: usize, me: [u64; 2], stable: bool, now: u64) -> bool {
    let nearby = (|| {
        if !stable || !available() || image + GET_ENTITY_COORDS == 0 || image + IN_ANY_VEHICLE == 0
        {
            return None;
        }
        // SAFETY: both queries use the same live player on this callback.
        let pos = unplace(&unsafe { call(image + GET_ENTITY_COORDS, &[me[0], me[1], 1]) });
        let d = distance(pos)?;
        if unsafe { call(image + IN_ANY_VEHICLE, &[me[0], me[1], 0, 0, 0]) }[0] & 0xff != 0 {
            return None;
        }
        Some((d, shopempire::island_view()?))
    })();
    let Ok(mut session) = VISIT.try_lock() else {
        return false;
    };
    let Some((d, view)) = nearby else {
        if session.take().is_some() {
            shopprompt::offer(IslandSafe, None);
        }
        return false;
    };
    let visit = session.get_or_insert_with(Visit::default);
    let line = visit.line(&view, now, menu::y_down(), shopprompt::pressed(IslandSafe));
    shopprompt::offer(IslandSafe, Some((d, line)));
    matches!(visit.phase, Phase::Counting { .. })
}

pub(crate) fn notice(text: String, now: u64) {
    if let Ok(mut session) = VISIT.try_lock() && let Some(v) = session.as_mut()
        && v.generation == crate::modsave::generation() {
        v.last = now;
        v.phase = Phase::Notice(text, now + 4000);
    }
}

/// # Safety
/// Under modsave's write guard after sampling this idle player inventory.
pub(crate) unsafe fn deposit(
    image: usize,
    inventory: u32,
    all: &[Item],
    now: u64,
) -> Option<Vec<Item>> {
    let mut session = VISIT.try_lock().ok()?;
    let visit = session.as_mut()?;
    let amount = visit.take(crate::modsave::generation(), now)?;
    if !available() {
        return None;
    }
    if crate::business::daily_outstanding() {
        visit.phase = Phase::Notice("Waiting for your business deposit.".into(), now + 4000);
        return None;
    }
    let paid = shopempire::island_withdraw(amount, visit.generation, || {
        // SAFETY: same idle sample and guard. No second destination after a write.
        unsafe { vault::begin(image, inventory, all, amount as u64, now) }
    });
    let (paid, after) = match paid {
        Ok(vault::Payment::Paid(paid, after)) => (paid, after),
        Ok(vault::Payment::Sent(_)) => {
            visit.phase = Phase::Notice("Waiting for the bank.".into(), now + 32_000);
            return None;
        }
        Err(why) => {
            tracing::warn!("island safe: collection of {amount} stopped. {why}");
            visit.phase = Phase::Notice(why.into(), now + 4000);
            return None;
        }
    };
    tracing::info!("island safe: collected {paid} of {amount} into BuckMe");
    let paid = i64::from(paid);
    let mut line = format!("{} paid into BuckMe.", money(paid));
    if paid < amount {
        line.push_str(" Collect the rest later.");
    }
    visit.phase = Phase::Notice(line, now + 4000);
    Some(after)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn balance(safe: i64) -> IslandView {
        IslandView {
            safe,
            pending: [0; shopempire::OPS.len()],
            generation: 1,
            quote: 0,
        }
    }

    #[test]
    fn collection_requires_standing_inside_the_vault_near_the_back() {
        let [x, y, z] = islandcouriers::SAFE;
        assert!(distance([x + 0.7, y - 1.05, z + 1.0]).is_some());
        for pos in [
            [x, y + 1.0, z + 1.0],
            [x, y - 1.0, z],
            [x, y - 2.0, z + 1.0],
        ] {
            assert!(distance(pos).is_none());
        }
    }

    #[test]
    fn a_held_button_collects_only_the_displayed_amount_once() {
        let mut v = Visit::default();
        let first = balance(1200);
        assert!(!v.line(&first, 100, true, true).starts_with("Hold Y"));
        assert_eq!(v.line(&first, 200, false, false), offer(1200));
        let more = balance(1700);
        assert_eq!(v.line(&more, 300, true, false), offer(1200));
        v.line(&more, 400, true, true);
        assert_eq!(v.take(1, 400), Some(1200));
        assert_eq!(v.take(1, 400), None);
        v.line(&balance(500), 500, true, true);
        assert_eq!(v.take(1, 500), None);
    }

    #[test]
    fn cash_in_transit_and_holds_from_another_save_cannot_pay() {
        let mut v = Visit::default();
        let mut view = balance(0);
        view.pending[0] = 1000;
        assert!(!v.line(&view, 100, false, false).starts_with("Hold Y"));
        v.line(&balance(1000), 200, true, true);
        assert_eq!(v.take(1, 200), None);
        v.line(&balance(1000), 300, false, false);
        v.line(&balance(1000), 400, true, true);
        assert_eq!(v.take(2, 400), None);
        assert_eq!(v.take(1, 400), None);
    }

    #[test]
    fn a_busy_account_cannot_carry_a_request_past_its_deadline() {
        let mut v = Visit::default();
        let view = balance(2000);
        v.line(&view, 100, false, false);
        v.line(&view, 200, true, true);
        for now in (300..1700).step_by(100) {
            assert_eq!(v.line(&view, now, false, false), "Counting the cash.");
        }
        v.line(&view, 1700, false, false);
        assert_eq!(v.take(1, 1700), None);

        // A stale offer cannot authorize a new hold after a pause.
        v.line(&view, 5000, false, false);
        v.line(&view, 6000, true, true);
        assert_eq!(v.take(1, 6000), None);
    }
}
