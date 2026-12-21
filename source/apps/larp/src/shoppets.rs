//! Pets are bought per property. Only the active animal at each physical spot
//! is spawned. Switching between animals already owned is free.
use crate::{
    shopentry::{VICE_SEVEN_CONDO, WAYS, Way, is_home, owned},
    shopmoney::{Ask, money},
};
use larp_hle::settings::shop::{self as menu, Detail};
use std::{collections::BTreeMap, sync::Mutex};

#[path = "shoppetlist.rs"]
mod list;
use list::SPECIES;

const BASE: u32 = 0x5054_0000;
const PAGE: u32 = BASE | 0xff00;
const LEGACY: [&str; 4] = ["pet:macaw", "pet:cat", "pet:dog", "pet:iguana"];
pub(crate) const COUNT: usize = SPECIES.len();

pub(crate) fn model(id: usize) -> &'static str {
    SPECIES[id].model
}
pub(crate) fn name(id: usize) -> &'static str {
    ["macaw", "cat", "Labrador", "iguana"]
        .get(id)
        .copied()
        .unwrap_or(SPECIES[id].name)
}
pub(crate) fn slot(id: usize) -> usize {
    SPECIES[id].slot
}

pub(crate) fn is_ours(key: u32) -> bool {
    key & 0xffff_0000 == BASE
}

fn eligible(w: &Way, id: usize) -> bool {
    if !is_home(w) {
        return false;
    }
    if matches!(SPECIES[id].group, "Cats" | "Dogs") {
        return true;
    }
    crate::shoppacks::upper_home(w.key)
}

// The condo used to be upper tier. Keep its old save bits, physical spots
// and free switches. A new exotic purchase still requires an upper home.
fn supports(w: &Way, id: usize) -> bool {
    w.key == VICE_SEVEN_CONDO || eligible(w, id)
}

fn selectable(w: &Way, id: usize, pets: Pets) -> bool {
    eligible(w, id) || (w.key == VICE_SEVEN_CONDO && pets.has(id))
}

fn available(id: usize) -> bool {
    // Only enable species that passed a live room test with the safety checks.
    matches!(id, 0..=10 | 12..=19 | 21..=28 | 30..=52)
}

fn action(h: usize, id: usize) -> u32 {
    BASE | (h as u32) << 8 | id as u32
}
fn order(key: u32, homes: &BTreeMap<u32, Pets>) -> Option<(&'static Way, usize)> {
    let id = (key & 255) as usize;
    if !is_ours(key) || id >= COUNT || !available(id) {
        return None;
    }
    let w = WAYS.get((key >> 8 & 255) as usize)?;
    selectable(w, id, homes.get(&w.key).copied().unwrap_or_default()).then_some((w, id))
}

fn cost(id: usize) -> u32 {
    if menu::free() {
        0
    } else {
        crate::shopconfig::money(SPECIES[id].price)
    }
}

pub(crate) fn rows() -> impl Iterator<Item = menu::Entry> {
    SPECIES.iter().enumerate().map(|(id, p)| menu::Entry {
        key: PAGE | id as u32,
        name: p.name.into(),
    })
}

pub(crate) fn price(key: u32) -> Option<u32> {
    (key & !255 == PAGE)
        .then(|| SPECIES.get((key & 255) as usize))
        .flatten()
        .map(|p| crate::shopconfig::money(p.price))
}

pub(crate) fn details(key: u32, picture: Option<std::path::PathBuf>, out: &mut Vec<(usize, Detail)>) {
    let id = (key & 255) as usize;
    let p = &SPECIES[id];
    let detail = |key, parent, name: &str, about| Detail {
        key,
        parent,
        group: p.group.to_owned(),
        name: Some(name.into()),
        about,
        icon: ' ',
        picture: None,
        picture2: None,
    };
    let tier = if matches!(p.group, "Dogs" | "Cats") {
        "Any home."
    } else {
        "Upper and luxury homes only."
    };
    let spot = [
        "the perch",
        "the small pet spot",
        "the dog spot",
        "the reptile spot",
        "the large pet spot",
    ][p.slot];
    let about = if available(id) {
        let care = if p.predator {
            " This pet stays in place and is kept passive."
        } else {
            ""
        };
        format!(
            "{} {tier}{care} Shares {spot}. Switch pets you own for free.",
            p.about
        )
    } else {
        format!("{} {tier} Currently unavailable. No orders taken.", p.about)
    };
    let priority = if p.group == "Predators" { 15 } else { 16 };
    // All eligible homes are buttons on the same species page. A home
    // selection must not replace the animal's portrait with a property.
    let mut species = detail(key, None, p.name, about);
    species.picture = picture;
    out.push((priority, species));
    if available(id) {
        for (h, w) in WAYS.iter().enumerate().filter(|(_, w)| supports(w, id)) {
            out.push((
                priority,
                detail(action(h, id), Some(key), w.name, String::new()),
            ));
        }
    }
}

#[derive(Default, Clone, Copy)]
struct Pets {
    owned: u64,
    active: u64,
}
impl Pets {
    fn has(self, id: usize) -> bool {
        self.owned & (1 << id) != 0
    }
    fn selected(self, id: usize) -> bool {
        self.active & (1 << id) != 0
    }
    fn select(&mut self, id: usize) {
        self.owned |= 1 << id;
        self.active &= !slot_mask(slot(id));
        self.active |= 1 << id;
    }
}
fn slot_mask(spot: usize) -> u64 {
    static MASKS: std::sync::LazyLock<[u64; 5]> = std::sync::LazyLock::new(|| {
        let mut masks = [0; 5];
        for (id, p) in SPECIES.iter().enumerate() {
            masks[p.slot] |= 1 << id;
        }
        masks
    });
    MASKS[spot]
}
struct Pending {
    key: u32,
    generation: u64,
    ticket: Option<(u64, u32)>,
}
struct State {
    homes: BTreeMap<u32, Pets>,
    pending: Option<Pending>,
}
static STATE: Mutex<State> = Mutex::new(State {
    homes: BTreeMap::new(),
    pending: None,
});

pub(crate) fn current(home: u32) -> [Option<usize>; 5] {
    let s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let flags = s.homes.get(&home).map_or(0, |p| p.active);
    std::array::from_fn(|spot| {
        let id = (flags & slot_mask(spot)).trailing_zeros() as usize;
        (id < COUNT && available(id)).then_some(id)
    })
}

pub(crate) fn save_lines() -> Vec<String> {
    STATE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .homes
        .iter()
        .filter(|(_, p)| p.owned != 0)
        .map(|(h, p)| format!("pets {h:08x} {:x} {:x}", p.owned, p.active))
        .collect()
}

fn decode(w: &Way, owned: u64, active: u64) -> Pets {
    let mut pets = Pets::default();
    for id in 0..COUNT {
        let bit = 1u64 << id;
        if owned & bit == 0 || !supports(w, id) {
            continue;
        }
        pets.owned |= bit;
        if active & bit != 0 && pets.active & slot_mask(slot(id)) == 0 {
            pets.select(id);
        }
    }
    pets
}

pub(crate) fn restore(lines: &[String]) {
    let mut homes = BTreeMap::new();
    for fields in crate::modsave::tagged(lines, "pets") {
        let [h, mask, on] = fields.as_slice() else {
            continue;
        };
        let (Ok(h), Ok(mask), Ok(on)) = (
            u32::from_str_radix(h, 16),
            u64::from_str_radix(mask, 16),
            u64::from_str_radix(on, 16),
        ) else {
            continue;
        };
        if let Some(w) = WAYS.iter().find(|w| w.key == h && is_home(w)) {
            homes.insert(h, decode(w, mask, on));
        }
    }
    // The four original fixtures were already normalized by fixture_restore.
    for w in WAYS.iter().filter(|w| is_home(w)) {
        if homes.contains_key(&w.key) {
            continue;
        }
        let mut pets = Pets::default();
        for (id, group) in LEGACY.iter().enumerate() {
            if supports(w, id) && crate::shoprooms::has_fixture(w.key, group) {
                pets.select(id);
            }
        }
        if pets.owned != 0 {
            homes.insert(w.key, pets);
        }
    }
    *STATE.lock().unwrap_or_else(|e| e.into_inner()) = State {
        homes,
        pending: None,
    };
}

pub(crate) fn live() -> (Vec<(u32, menu::Live)>, Vec<u32>) {
    let ready = crate::modsave::ready();
    let homes: Vec<_> = WAYS
        .iter()
        .enumerate()
        .filter(|(_, w)| is_home(w))
        .map(|(h, w)| (h, w, ready && owned(w.key)))
        .collect();
    let s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let mut out = Vec::new();
    let mut hidden = Vec::new();
    for id in 0..COUNT {
        let mut page = menu::Live {
            disabled: true,
            ..Default::default()
        };
        if !available(id) {
            page.price = Some("Unavailable".into());
        } else {
            let mut count = 0;
            for &(h, w, ours) in &homes {
                if !supports(w, id) {
                    continue;
                }
                let key = action(h, id);
                let pets = s.homes.get(&w.key).copied().unwrap_or_default();
                if !ours || !selectable(w, id, pets) {
                    hidden.push(key);
                    continue;
                }
                count += 1;
                let mut l = menu::Live {
                    button: Some(w.name.into()),
                    ..Default::default()
                };
                if pets.selected(id) {
                    l.disabled = true;
                    l.tag = Some("At home".into());
                } else if s.pending.as_ref().is_some_and(|p| p.key == key) {
                    l.disabled = true;
                    l.tag = Some("Pending".into());
                } else {
                    l.price = Some(if pets.has(id) {
                        "Switch".into()
                    } else if cost(id) == 0 {
                        "Free".into()
                    } else {
                        money(i64::from(cost(id)))
                    });
                }
                out.push((key, l));
            }
            if count == 0 {
                page.lines
                    .push("Buy an eligible home to place this pet.".into());
            }
        }
        out.push((PAGE | id as u32, page));
    }
    (out, hidden)
}

pub(crate) fn ask(key: u32) {
    let Some((w, _)) = order(key, &STATE.lock().unwrap_or_else(|e| e.into_inner()).homes)
    else {
        return;
    };
    if !crate::modsave::ready() || !owned(w.key) {
        menu::status(format!("Buy {} first.", w.name));
        return;
    }
    let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if s.pending.is_some() {
        menu::status("Another pet order is pending.");
        return;
    }
    s.pending = Some(Pending {
        key,
        generation: crate::modsave::generation(),
        ticket: None,
    });
}

/// # Safety
/// On the shop script thread, with a valid player handler.
pub(crate) unsafe fn tick(image: usize, original: usize) {
    let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(mut pending) = s.pending.take() else {
        return;
    };
    if !crate::modsave::ready() || pending.generation != crate::modsave::generation() {
        return;
    }
    let Some((w, id)) = order(pending.key, &s.homes) else {
        return;
    };
    let name = SPECIES[id].name;
    let pets = s.homes.get(&w.key).copied().unwrap_or_default();
    if let Some((ticket, amount)) = pending.ticket {
        let Some(o) = crate::shopmoney::take(ticket) else {
            s.pending = Some(pending);
            return;
        };
        if !o.charged() || o.delta() != -i64::from(amount) {
            menu::status(format!("{name} not bought. {}.", o.why()));
            return;
        }
        tracing::info!(
            "pets: {name} bought for {} for {}",
            w.name,
            money(i64::from(amount))
        );
    } else {
        if !owned(w.key) || pets.selected(id) {
            return;
        }
        if !crate::shoprooms::staff::pets_ready(image) {
            menu::status("Pet care is unavailable. No payment taken.");
            return;
        }
        let amount = cost(id);
        if !pets.has(id) && amount != 0 {
            // SAFETY: same player and inventory native used by the home upgrades.
            unsafe {
                let me = crate::shop::call(original, &[]);
                let inventory =
                    crate::shop::call(image + crate::modaddr::Addr(0x3e8_a2d0), &[me[0], me[1]])[0]
                        as u32;
                match crate::shopmoney::start(image, inventory, Ask::Charge(amount), "a home pet") {
                    Ok(ticket) => {
                        pending.ticket = Some((ticket, amount));
                        s.pending = Some(pending);
                    }
                    Err(e) => menu::status(format!("{name} not bought. {e}")),
                }
            }
            return;
        }
    }
    s.homes.entry(w.key).or_default().select(id);
    drop(s);
    // Preserve old fixtures, including the table used for perched birds.
    if id < LEGACY.len() || slot(id) == 0 {
        crate::shoprooms::set_fixture(w.key, LEGACY[slot(id)], true);
    }
    menu::status(format!("{name} is now at {}.", w.name));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalogue_and_orders_use_the_same_homes() {
        assert!(COUNT <= 64);
        assert_eq!(rows().count(), 53);
        for id in 0..COUNT {
            assert_eq!(
                WAYS.iter().filter(|w| eligible(w, id)).count(),
                if matches!(SPECIES[id].group, "Cats" | "Dogs") {
                    15
                } else {
                    4
                }
            );
            for (h, w) in WAYS.iter().enumerate() {
                assert_eq!(
                    order(action(h, id), &BTreeMap::new()).is_some(),
                    eligible(w, id) && available(id)
                );
            }
            assert!(order(PAGE | id as u32, &BTreeMap::new()).is_none());
        }
    }
    #[test]
    fn tiger_orders_require_a_top_home_and_a_real_button() {
        let page = PAGE | 4;
        let mut d = Vec::new();
        let portrait = std::path::PathBuf::from("pets/5054ff04.png");
        details(page, Some(portrait.clone()), &mut d);
        assert_eq!(d.len(), 6);
        assert_eq!(d[0].1.group, "Predators");
        assert_eq!(d[0].1.picture.as_ref(), Some(&portrait));
        let empty = BTreeMap::new();
        assert!(order(page, &empty).is_none());
        for (_, button) in &d[1..] {
            assert!(button.picture.is_none());
            // The old condo row is hidden unless this animal was bought.
            if button.name.as_deref() == Some("Vice Seven Condo") {
                assert!(order(button.key, &empty).is_none());
                continue;
            }
            let (w, id) = order(button.key, &empty).unwrap();
            assert_eq!(button.parent, Some(page));
            assert_eq!(id, 4);
            assert!(crate::shoppacks::upper_home(w.key));
            assert_eq!(button.name.as_deref(), Some(w.name));
        }
        for id in 0..COUNT {
            if available(id) {
                continue;
            }
            d.clear();
            details(PAGE | id as u32, None, &mut d);
            assert_eq!(d.len(), 1);
            assert!(d[0].1.picture.is_none());
            assert!(d[0].1.about.contains("unavailable"));
        }
    }

    #[test]
    fn condo_keeps_paid_pets_without_accepting_new_exotic_orders() {
        let (h, w) = WAYS.iter().enumerate().find(|(_, w)| w.key == VICE_SEVEN_CONDO).unwrap();
        let paid = decode(w, 1 << 4 | 1 << 5, 1 << 5);
        let homes = BTreeMap::from([(w.key, paid)]);
        assert!(paid.has(4) && !paid.selected(4) && paid.selected(5));
        assert!(order(action(h, 4), &homes).is_some());
        assert!(order(action(h, 4), &BTreeMap::new()).is_none());
        assert!(order(action(h, 0), &homes).is_none());
        for id in [1, 2] {
            assert!(order(action(h, id), &BTreeMap::new()).is_some());
        }
    }

    #[test]
    fn ownership_is_per_home_and_one_animal_per_spot() {
        let top = WAYS
            .iter()
            .find(|w| w.key == crate::shopentry::STAR_POINT)
            .unwrap();
        let low = WAYS
            .iter()
            .find(|w| w.key == crate::shopentry::CUBA_UPSTAIRS)
            .unwrap();
        let mut pets = decode(top, 15, 15);
        assert_eq!(pets.active, 15);
        pets.select(4);
        pets.select(5);
        assert!(pets.has(4) && !pets.selected(4) && pets.selected(5));
        assert_eq!(pets.active.count_ones(), 5);
        assert_eq!(decode(top, pets.owned, pets.active).active, pets.active);
        assert_eq!(decode(low, 15, u64::MAX).owned, 6);
        assert_eq!(decode(top, 0, u64::MAX).active, 0);
        assert_eq!(decode(top, u64::MAX, u64::MAX).active.count_ones(), 5);
    }
}
