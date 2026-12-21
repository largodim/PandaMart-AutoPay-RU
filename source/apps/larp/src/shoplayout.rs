//! Home furniture belongs to the current story save, shared by its protagonists.
//! Moving a fixture changes its placement. Buying a piece also records ownership
//! so resetting a room returns purchases to storage without losing them.

use crate::{modsave, shopmoney};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};

const MAX_HOMES: usize = 32;
const MAX_PLACEMENTS: usize = 512;
const MAX_PURCHASES: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Placement {
    pub at: [f32; 3],
    pub heading: f32,
    pub stored: bool,
}

impl Placement {
    // Absolute metres and degrees. Room walls and furniture clearance are
    // checked by the editor, where the loaded room is available.
    fn valid(self) -> bool {
        let [x, y, z] = self.at;
        x.abs() <= 32_768.0 && y.abs() <= 32_768.0 && z.abs() <= 4096.0
            && self.heading.abs() <= 36_000.0
    }
}

#[derive(Default)]
struct Home {
    placements: BTreeMap<u32, Placement>,
    owned: BTreeSet<u32>,
}

#[derive(Default)]
struct Layout {
    homes: BTreeMap<u32, Home>,
}

impl Layout {
    fn accepts(&self, home: u32) -> bool {
        home != 0 && (self.homes.len() < MAX_HOMES || self.homes.contains_key(&home))
    }

    fn set(&mut self, home: u32, id: u32, value: Option<Placement>) -> bool {
        if !self.accepts(home) || value.is_some_and(|p| !p.valid()) {
            return false;
        }
        if let Some(p) = value {
            let items = &mut self.homes.entry(home).or_default().placements;
            if items.len() >= MAX_PLACEMENTS && !items.contains_key(&id) {
                return false;
            }
            items.insert(id, p);
        } else if let Some(room) = self.homes.get_mut(&home) {
            room.placements.remove(&id);
            if room.placements.is_empty() && room.owned.is_empty() {
                self.homes.remove(&home);
            }
        }
        true
    }

    fn reset(&mut self, home: u32) {
        if let Some(room) = self.homes.get_mut(&home) {
            if room.owned.is_empty() {
                self.homes.remove(&home);
            } else {
                room.placements.clear();
            }
        }
    }

    fn can_grant(&self, home: u32, id: u32) -> bool {
        self.accepts(home) && self.homes.get(&home).is_none_or(|room| {
            room.owned.len() < MAX_PURCHASES && !room.owned.contains(&id)
        })
    }

    fn grant(&mut self, home: u32, id: u32) -> bool {
        self.can_grant(home, id) && self.homes.entry(home).or_default().owned.insert(id)
    }

    fn settle(
        &mut self,
        home: u32,
        id: u32,
        payment: shopmoney::Outcome,
        amount: u32,
        initial: Option<Placement>,
    ) -> bool {
        if amount == 0 || !payment.charged() || payment.delta() != -i64::from(amount)
            || !self.grant(home, id)
        {
            return false;
        }
        if !self.set(home, id, initial) {
            self.set(home, id, None);
        }
        true
    }

    fn lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        for (home, room) in &self.homes {
            for id in &room.owned {
                lines.push(format!("furniture {home:08x} {id:08x}"));
            }
            for (id, p) in &room.placements {
                let [x, y, z] = p.at;
                lines.push(format!("layout {home:08x} {id:08x} {x} {y} {z} {} {}", p.heading, u8::from(p.stored)));
            }
        }
        lines
    }

    fn read(lines: &[String]) -> Self {
        let mut layout = Self::default();
        let key = |s: &str| u32::from_str_radix(s, 16);
        // Restore purchased pieces first so a bad position can never cost
        // the player an item. An absent placement means the piece is stored.
        for fields in modsave::tagged(lines, "furniture") {
            if let [h, i] = fields.as_slice()
                && let (Ok(home), Ok(id)) = (key(h), key(i))
            {
                layout.grant(home, id);
            }
        }
        for fields in modsave::tagged(lines, "layout") {
            let [h, i, x, y, z, angle, stored] = fields.as_slice() else { continue };
            let stored = match *stored {
                "0" => false,
                "1" => true,
                _ => continue,
            };
            if let (Ok(home), Ok(id), Ok(x), Ok(y), Ok(z), Ok(heading)) =
                (key(h), key(i), x.parse(), y.parse(), z.parse(), angle.parse())
            {
                layout.set(home, id, Some(Placement { at: [x, y, z], heading, stored }));
            }
        }
        layout
    }
}

static STATE: Mutex<Layout> = Mutex::new(Layout { homes: BTreeMap::new() });
static REVISION: AtomicU64 = AtomicU64::new(0);

fn state() -> MutexGuard<'static, Layout> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn revision() -> u64 {
    REVISION.load(Ordering::Acquire)
}

pub(crate) fn generation() -> u64 {
    modsave::generation()
}

pub(crate) fn get(home: u32, id: u32) -> Option<Placement> {
    state().homes.get(&home)?.placements.get(&id).copied()
}

pub(crate) fn set(home: u32, id: u32, value: Option<Placement>) -> bool {
    let mut layout = state();
    if !layout.accepts(home) {
        return false;
    }
    if layout.homes.get(&home).and_then(|h| h.placements.get(&id)).copied() == value {
        return true;
    }
    if !layout.set(home, id, value) {
        return false;
    }
    REVISION.fetch_add(1, Ordering::Release);
    true
}

pub(crate) fn reset(home: u32) {
    let mut layout = state();
    layout.reset(home);
    REVISION.fetch_add(1, Ordering::Release);
}

pub(crate) fn entries(home: u32) -> Vec<(u32, Placement)> {
    let layout = state();
    let Some(room) = layout.homes.get(&home) else { return Vec::new() };
    room.placements.iter().map(|(&id, &p)| (id, p)).collect()
}

pub(crate) fn owned(home: u32, id: u32) -> bool {
    state().homes.get(&home).is_some_and(|h| h.owned.contains(&id))
}

pub(crate) fn owned_ids(home: u32) -> Vec<u32> {
    let layout = state();
    let Some(room) = layout.homes.get(&home) else { return Vec::new() };
    room.owned.iter().copied().collect()
}

/// Check before starting a debit. The buy-and-place action promises
/// both ownership and a saved position, including for a free item.
pub(crate) fn has_placement_slot(home: u32, id: u32) -> bool {
    state().homes.get(&home).is_none_or(|room| {
        room.placements.len() < MAX_PLACEMENTS || room.placements.contains_key(&id)
    })
}

pub(crate) fn can_grant(home: u32, id: u32) -> bool {
    state().can_grant(home, id)
}

/// Free purchase. A paid order must use finish_purchase instead.
pub(crate) fn grant(home: u32, id: u32) -> bool {
    let mut layout = state();
    if !layout.grant(home, id) {
        return false;
    }
    REVISION.fetch_add(1, Ordering::Release);
    true
}

/// Poll one outstanding order even if the editor has closed. None means
/// keep the ticket. Consume the outcome and record the purchase together,
/// so a snapshot cannot observe a half-placed piece.
pub(crate) fn finish_purchase(
    home: u32,
    id: u32,
    generation: u64,
    ticket: u64,
    amount: u32,
    initial: Option<Placement>,
) -> Option<bool> {
    let mut layout = state();
    if !modsave::ready() || generation != modsave::generation() {
        return Some(false);
    }
    let payment = shopmoney::take(ticket)?;
    if !layout.settle(home, id, payment, amount, initial) {
        return Some(false);
    }
    REVISION.fetch_add(1, Ordering::Release);
    Some(true)
}

pub(crate) fn save_lines() -> Vec<String> {
    state().lines()
}

pub(crate) fn restore(lines: &[String]) {
    let fresh = Layout::read(lines);
    let mut layout = state();
    *layout = fresh;
    REVISION.fetch_add(1, Ordering::Release);
}

#[cfg(test)]
mod tests {
    use super::*;

    const STAR: u32 = 0x504d_4805;
    const CUBA: u32 = 0x504d_4806;
    const ITEM: u32 = 0xa000_0001;
    const CHAIR: Placement = Placement {
        at: [-7440.125, 669.0625, 2.67],
        heading: -12.5,
        stored: false,
    };

    #[test]
    fn old_and_extended_catalog_copies_keep_separate_storage_on_reload() {
        let mut layout = Layout::default();
        let stored = Placement { stored: true, ..CHAIR };
        // Second sofa and two copies of product 256.
        for (id, pose) in [(0x10100, CHAIR), (0x0201_0000, stored), (0x0201_0001, CHAIR)] {
            assert!(layout.grant(STAR, id));
            assert!(layout.set(STAR, id, Some(pose)));
        }
        let mut loaded = Layout::read(&layout.lines());
        assert_eq!(loaded.lines(), layout.lines());
        assert!(!loaded.grant(STAR, 0x0201_0000));
        assert!(loaded.set(STAR, 0x0201_0000, Some(CHAIR)));
        assert!(loaded.set(STAR, 0x10100, Some(stored)));
        let reloaded = Layout::read(&loaded.lines());
        assert_eq!(reloaded.homes[&STAR].placements[&0x10100], stored);
        assert_eq!(reloaded.homes[&STAR].placements[&0x0201_0000], CHAIR);
        assert_eq!(reloaded.homes[&STAR].placements[&0x0201_0001], CHAIR);
    }

    #[test]
    fn placements_round_trip_and_reset_keeps_only_the_purchase() {
        let mut layout = Layout::default();
        let hidden = Placement { stored: true, ..CHAIR };
        assert!(layout.set(STAR, 0, Some(hidden)));
        assert!(layout.grant(STAR, ITEM));
        assert!(!layout.grant(STAR, ITEM));
        assert!(layout.set(STAR, ITEM, Some(CHAIR)));
        assert!(layout.set(CUBA, 0, Some(CHAIR)));
        let lines = layout.lines();
        let mut loaded = Layout::read(&lines);
        assert_eq!(loaded.lines(), lines);
        assert_eq!(loaded.homes[&STAR].placements[&0], hidden);
        assert_eq!(loaded.homes[&STAR].placements[&ITEM], CHAIR);
        assert!(loaded.can_grant(CUBA, ITEM));
        loaded.reset(STAR);
        assert!(loaded.homes[&STAR].placements.is_empty());
        assert!(loaded.homes[&STAR].owned.contains(&ITEM));
        assert_eq!(loaded.homes[&CUBA].placements[&0], CHAIR);
        assert!(loaded.set(CUBA, 0, None));
        assert_eq!(loaded.lines(), ["furniture 504d4805 a0000001"]);
    }

    #[test]
    fn older_and_malformed_records_leave_defaults_and_preserve_valid_unlocks() {
        assert!(Layout::read(&["h 504d4805".into(), "f 504d4805 ff ff".into()]).homes.is_empty());
        let loaded = Layout::read(&[
            "furniture 504d4805 a0000001".into(),
            "furniture 504d4805 a0000001".into(),
            "furniture 00000000 a0000002".into(),
            "furniture 504d4805 ff extra".into(),
            "layout 504d4805 a0000001 NaN 0 0 0 0".into(),
            "layout 504d4805 1 0 inf 0 0 0".into(),
            "layout 504d4805 2 0 0 1e6 0 1".into(),
            "layout 504d4805 3 0 0 0 -inf 1".into(),
            "layout 504d4805 4 0 0 0 0 2".into(),
            "layout 504d4805 5 0 0 0 0".into(),
        ]);
        assert_eq!(loaded.lines(), ["furniture 504d4805 a0000001"]);
    }

    #[test]
    fn limits_allow_updates_and_an_item_without_a_free_spot_goes_to_storage() {
        let mut layout = Layout::default();
        for id in 0..MAX_PLACEMENTS as u32 {
            assert!(layout.set(STAR, id, Some(CHAIR)));
        }
        assert!(!layout.set(STAR, ITEM, Some(CHAIR)));
        assert!(layout.set(STAR, 0, Some(Placement { heading: 45.0, ..CHAIR })));
        assert!(layout.settle(STAR, ITEM, payment(), 100, Some(CHAIR)));
        assert!(layout.homes[&STAR].owned.contains(&ITEM));
        assert!(!layout.homes[&STAR].placements.contains_key(&ITEM));
        for id in 1..MAX_PURCHASES as u32 {
            assert!(layout.grant(STAR, id));
        }
        assert!(!layout.can_grant(STAR, 0));
        assert!(!layout.grant(STAR, 0));
        for home in 1..MAX_HOMES as u32 {
            assert!(layout.set(home, 0, Some(CHAIR)));
        }
        assert!(!layout.grant(CUBA, ITEM));
        layout.reset(1);
        assert!(layout.grant(CUBA, ITEM));
    }

    #[test]
    fn two_matching_purchases_survive_storage_reload_and_room_reset() {
        let mut layout = Layout::default();
        let first = 0x10002;
        let second = 0x10102;
        let moved = Placement { heading: 15., at: [1., 2., 3.], ..CHAIR };
        assert!(layout.settle(STAR, first, payment(), 100, Some(CHAIR)));
        assert!(layout.settle(STAR, second, payment(), 100, Some(moved)));
        assert!(layout.set(STAR, second, Some(Placement { stored: true, ..moved })));
        let mut fresh = Layout::read(&layout.lines());
        assert_eq!(fresh.homes[&STAR].placements[&first], CHAIR);
        assert!(fresh.homes[&STAR].placements[&second].stored);
        assert!(fresh.set(STAR, second, Some(moved)));
        assert_eq!(fresh.homes[&STAR].placements[&second], moved);
        fresh.reset(STAR);
        let fresh = Layout::read(&fresh.lines());
        assert!(fresh.homes[&STAR].placements.is_empty());
        assert_eq!(fresh.homes[&STAR].owned, BTreeSet::from([first, second]));
    }

    fn payment() -> shopmoney::Outcome {
        shopmoney::Outcome {
            ask: shopmoney::Ask::Charge(100),
            state: Some(5),
            code: 0,
            before: 300,
            after: 200,
        }
    }

    #[test]
    fn only_an_exact_completed_charge_places_the_purchase_once() {
        let mut layout = Layout::default();
        let failed = shopmoney::Outcome { state: Some(6), ..payment() };
        let short = shopmoney::Outcome { after: 225, ..payment() };
        assert!(!layout.settle(STAR, ITEM, failed, 100, Some(CHAIR)));
        assert!(!layout.settle(STAR, ITEM, short, 100, Some(CHAIR)));
        assert!(!layout.settle(STAR, ITEM, payment(), 99, Some(CHAIR)));
        assert!(layout.homes.is_empty());
        assert!(layout.settle(STAR, ITEM, payment(), 100, Some(CHAIR)));
        assert!(!layout.settle(STAR, ITEM, payment(), 100, None));
        assert_eq!(layout.homes[&STAR].placements[&ITEM], CHAIR);
    }
}
