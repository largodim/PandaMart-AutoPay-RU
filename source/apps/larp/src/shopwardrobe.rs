//! Clothing owned by the active protagonist, through paid home wardrobes.
//! No extra save data. The deed and fixture already belong to the current save,
//! and the game owns both the clothing and its equipped state.

use super::{Addr, INVENTORY_ID_FROM_PED, IS_PED_ON_FOOT, NOTICE, PROMPT_AT, Source, call};
use crate::shop::{Item, children};
use crate::shopentry::BELVILLE;
use crate::shopprompt;
use larp_hle::settings::shop as controls;
use std::sync::{LazyLock, Mutex};

const CHARACTER: Addr = Addr(0x450_0a90);
const GET_ITEM: Addr = Addr(0x3e8_a4b0);
const ITEM_INFO: Addr = Addr(0x3e8_cf10);
const EQUIP: Addr = Addr(0x3e8_9dc0);
const WEARABLE: u32 = 0xc228_6f01; // named clothing in item survey 180
const DEFAULT_SLOT: Addr = Addr(0x3e8_d4c0);
const CLOSET: u32 = 0x350b_cc77;
const JASON_BODY: u32 = 0x28b9_713f;
const LUCIA_BODY: u32 = 0xf318_83a7;

type Guid = [u32; 4];

struct Garment {
    item: Item,
    name: String,
    kind: &'static str,
}

struct Menu {
    home: u32,
    ped: [u64; 2],
    generation: u64,
    inventory: u32,
    body: u32,
    items: Vec<Garment>,
    selected: usize,
    label: String,
    since: u64,
    requested: Option<u64>,
    visual: Option<u64>,
    refreshed: bool,
}

#[path = "shoplook.rs"]
mod visual;

static MENU: Mutex<Option<Menu>> = Mutex::new(None);

pub(super) fn reset() {
    if MENU
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
        .is_some()
    {
        controls::set_chooser(false);
        shopprompt::offer(Source::Home, None);
    }
}

// The model origin is the back edge. Only offer the prompt on the
// clothes side of the wardrobe, within the current home's floor.
fn wardrobe(home: Option<u32>, pos: [f32; 3]) -> Option<(u32, [f32; 3], [f32; 3])> {
    // Both native and PandaMart homes can have this upgrade. The fixture
    // lookup respects storage and relocation. The caller verifies ownership,
    // purchase and the physical model before offering the prompt.
    let home = home?;
    let (back, heading) = crate::shoprooms::wardrobe_at(home)?;
    let (s, c) = heading.to_radians().sin_cos();
    let front = [back[0] + 0.60 * s, back[1] - 0.60 * c, back[2]];
    let along = (pos[0] - back[0]) * s - (pos[1] - back[1]) * c;
    (along > 0.30
        // The original Belville closet backs onto a kitchen partition.
        // Its world-space cutoff only applies while it is still there.
        && (home != BELVILLE || pos[1] > 2988.35
            || (back[0] + 1438.02).hypot(back[1] - 2989.72) > 0.10)
        && (back[2] - 0.24..=back[2] + 2.16).contains(&pos[2])
        && (pos[0] - front[0]).hypot(pos[1] - front[1]) < 1.35)
        .then_some((home, back, front))
}

fn body_for(character: u32) -> Option<u32> {
    // VI_GET_PLAYER_CHARACTER_HASH, as measured in shopfitness.rs.
    match character {
        0x072b_3ff4 => Some(JASON_BODY),
        0xd058_819f => Some(LUCIA_BODY),
        _ => None,
    }
}

fn matches_body(ids: impl Iterator<Item = u32>, body: u32) -> bool {
    let mut matches = ids.filter(|id| matches!(*id, JASON_BODY | LUCIA_BODY));
    matches.next() == Some(body) && matches.next().is_none()
}

fn allowed(item: &Item, wardrobe: Guid, category: u32) -> bool {
    item.parent == wardrobe
        && item.count > 0
        && item.guid[0] == 0x8000_0000
        && !matches!(item.id, 0 | JASON_BODY | LUCIA_BODY)
        && category == WEARABLE
}

#[path = "shopgarments.rs"]
mod catalog;

// The title stores outfit placeholders, story uniforms and even some
// incompatible cuts under the same parent as ordinary owned clothing.
// Match numeric IDs and protagonist independently of the UI language.
fn clothing_kind(body: u32, id: u32) -> Option<&'static str> {
    catalog::GARMENTS
        .iter()
        .find(|(allowed, _, ids)| *allowed == body && ids.binary_search(&id).is_ok())
        .map(|(_, kind, _)| *kind)
}

/// Verify delivery in the buyer's closet, including items stored but not worn.
/// # Safety
/// The inventory and character must come from this script tick.
pub(crate) unsafe fn dealer_owned(image: usize, inv: u32, character: u32, id: u32) -> Option<bool> {
    let body = body_for(character)?;
    clothing_kind(body, id)?;
    let (closet, items) = unsafe { clothes(image, inv, body) }?;
    Some(items.iter().any(|item| item.id == id && item.parent == closet && item.count > 0))
}

// Ask for the item's own slot inside the correct character's closet.
// Different garments in the same menu category can have different slots.
fn usable_slot(slot: u32) -> bool {
    !matches!(slot, 0 | u32::MAX | 0xa121_2100)
}

/// # Safety
/// Same live inventory and maker script requirements as dealer_owned.
pub(crate) unsafe fn dealer_add(image: usize, inv: u32, character: u32, id: u32) -> Option<*const u64> {
    let body = body_for(character)?;
    clothing_kind(body, id)?;
    let (closet, items) = unsafe { clothes(image, inv, body) }?;
    if items.iter().any(|i| i.parent == closet && i.id == id && i.count > 0) {
        return None;
    }
    let income = crate::shopmoney::INCOME_KEY;
    if image + DEFAULT_SLOT != 0 {
        let slot_for = |item: u32| unsafe {
            call(image + DEFAULT_SLOT, &[item.into(), CLOSET.into(), 0])[0] as u32
        };
        let slot = slot_for(id);
        let known = items.iter().find(|i| i.parent == closet && i.count > 0 &&
            usable_slot(i.slot) && clothing_kind(body, i.id).is_some());
        if usable_slot(slot) && known.is_some_and(|i| slot_for(i.id) == i.slot) {
            tracing::info!("dealer: placing {id:08x} in closet slot {slot:08x}");
            return Some(crate::shop::add_struct_paid(id, 1, closet, slot, income, &[]));
        }
    }
    // Only submit once. Use normal game placement when the slot query
    // is unsupported, then verify actual ownership in this closet.
    Some(crate::shop::add_struct_default(id, 1, income))
}

/// # Safety
/// On the shop script tick with the live player inventory. Both characters
/// can be present, so refuse ambiguous or absent body markers.
unsafe fn clothes(image: usize, inv: u32, body: u32) -> Option<(Guid, Vec<Item>)> {
    // SAFETY: the read helpers use inventory GUIDs obtained on this tick.
    unsafe {
        let top = crate::shopmoney::top_item(image, inv)?;
        let mut found = None;
        for actor in children(image, inv, top)
            .into_iter()
            .filter(|i| i.id == 0x4f31_c2d3 && i.parent == top)
        {
            for closet in children(image, inv, actor.guid)
                .into_iter()
                .filter(|i| i.id == CLOSET && i.parent == actor.guid)
            {
                let items = children(image, inv, closet.guid);
                tracing::info!(
                    "home wardrobe: slot {:08x}, {} entries, body markers {:x?}",
                    actor.slot,
                    items.len(),
                    items
                        .iter()
                        .filter_map(|i| matches!(i.id, JASON_BODY | LUCIA_BODY).then_some(i.id))
                        .collect::<Vec<_>>()
                );
                if matches_body(
                    items
                        .iter()
                        .filter(|i| i.parent == closet.guid)
                        .map(|i| i.id),
                    body,
                ) {
                    if found.is_some() {
                        return None;
                    }
                    found = Some((closet.guid, items));
                }
            }
        }
        found
    }
}

/// # Safety
/// As clothes. Item-info cell 1 holds the category, as in shopgoto.
unsafe fn wearable(image: usize, item: &Item, wardrobe: Guid) -> bool {
    let mut words = [0u64; 16];
    // SAFETY: the handler writes 40 bytes, or leaves the zeroed buffer.
    unsafe {
        call(
            image + ITEM_INFO,
            &[u64::from(item.id), words.as_mut_ptr() as u64, 0],
        )
    };
    allowed(item, wardrobe, words[1] as u32)
}

/// # Safety
/// As clothes. Re-read this exact child. Equipped is the byte at +0x28.
unsafe fn equipped(image: usize, inv: u32, item: &Item) -> Option<bool> {
    let mut out = [0u32; 64];
    let mut id = [0u32; 16];
    id[..4].copy_from_slice(&item.guid);
    // SAFETY: both buffers have the same sizes as shop::get_item.
    let ok = unsafe {
        call(
            image + GET_ITEM,
            &[
                u64::from(inv),
                id.as_mut_ptr() as u64,
                out.as_mut_ptr() as u64,
                0,
            ],
        )
    };
    (ok[0] & 255 != 0
        && out[..4] == item.guid
        && out[4] == item.id
        && out[5..9] == item.parent
        && out[9] == item.slot)
        .then_some(out[10] & 255 != 0)
}

/// # Safety
/// As clothes. No item is given, removed or explicitly unequipped.
unsafe fn wear(image: usize, menu: &Menu) -> Result<(), &'static str> {
    let chosen = &menu.items[menu.selected];
    let item = &chosen.item;
    let inv = menu.inventory;
    // SAFETY: recheck ownership, current character and inventory on confirm.
    unsafe {
        let Some((closet, items)) = clothes(image, inv, menu.body) else {
            return Err("Wardrobe unavailable.");
        };
        if !items.iter().any(|i| {
            i.guid == item.guid
                && i.id == item.id
                && i.slot == item.slot
                && i.parent == closet
                && i.count > 0
        }) || !wearable(image, item, closet)
            || clothing_kind(menu.body, item.id) != Some(chosen.kind)
            || !crate::shopentry::owned(menu.home)
            || !crate::shoprooms::has_fixture(menu.home, "wardrobe")
        {
            return Err("Clothing unavailable.");
        }
        if visual::prepare(image, menu.ped, menu.body).is_none() {
            return Err("Wardrobe unavailable.");
        }
        match equipped(image, inv, item) {
            // A previous request may have changed the GUID alone. Allow a
            // visual retry without writing the same inventory item again.
            Some(true) => return Ok(()),
            None => return Err("Clothing unavailable."),
            Some(false) => {}
        }
        // 0x7ad89f2f8cbcee1d takes (inventory, GUID*, on, reason=0).
        // The native returns a signed 32-bit status, not a worn flag.
        // Check +0x28 of the same GUID on subsequent inventory ticks.
        #[repr(align(16))]
        struct Aligned([u32; 8]);
        let mut id = Aligned([0; 8]);
        id.0[..4].copy_from_slice(&item.guid);
        let status = call(
            image + EQUIP,
            &[u64::from(inv), id.0.as_mut_ptr() as u64, 1, 0],
        )[0] as i32;
        tracing::info!(
            "home wardrobe: requested {:08x} {:?} slot {:08x} status {status}",
            item.id,
            chosen.name,
            item.slot
        );
        Ok(())
    }
}

fn confirmed(worn: Option<bool>, elapsed: u64) -> Option<bool> {
    if worn == Some(true) {
        Some(true)
    } else if elapsed >= 2500 {
        Some(false)
    } else {
        None
    }
}

fn notice(text: &str, now: u64) {
    *NOTICE.lock().unwrap_or_else(|e| e.into_inner()) = Some((text.into(), now + 2500));
    shopprompt::offer(Source::Home, Some((0.0, text.into())));
}

// The global action list includes remote callers and standing objectives.
// In Belville 160733 the phone hid the wardrobe for 15 s despite no nearby
// interaction target. Yield to an action on a targeted entity only.
fn targeted(action: bool, target: [u64; 2]) -> bool {
    action && target != [0; 2]
}

/// # Safety
/// On shophome's script tick with the current player and position.
pub(super) unsafe fn step(
    image: usize,
    ped: [u64; 2],
    home: Option<u32>,
    pos: [f32; 3],
    now: u64,
) -> bool {
    static MODEL: LazyLock<std::collections::HashSet<u64>> = LazyLock::new(|| {
        [crate::shoprooms::mm3("prop_am_wardrobe_01a")]
            .into_iter()
            .collect()
    });
    // SAFETY: the live player and image come from the same tick.
    unsafe {
        let Some((home, back, front)) = wardrobe(home, pos) else {
            reset();
            return false;
        };
        if !crate::shopentry::owned(home)
            || !crate::shoprooms::has_fixture(home, "wardrobe")
            || call(image + IS_PED_ON_FOOT, &ped)[0] & 255 == 0
            || crate::shoprooms::objects_near(image, back, 0.35, &MODEL).is_empty()
        {
            reset();
            return false;
        }
        let mut state = MENU.lock().unwrap_or_else(|e| e.into_inner());
        if state.is_none() {
            let mut target = [0u64; 2];
            let action = super::game_prompt(image, now)
                && call(
                    image + super::INTERACTION_TARGET,
                    &[0, target.as_mut_ptr() as u64, 0, 1],
                )[0] & 255
                    != 0;
            if targeted(action, target)
                || NOTICE
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .as_ref()
                    .is_some_and(|n| n.1 > now)
            {
                return false;
            }
            *PROMPT_AT.lock().unwrap_or_else(|e| e.into_inner()) = Some(front);
            let distance = (pos[0] - front[0]).hypot(pos[1] - front[1]);
            shopprompt::offer(
                Source::Home,
                Some((distance, "Hold Y   Use wardrobe".into())),
            );
            if !shopprompt::pressed(Source::Home) {
                return true;
            }
        }
        let inv = call(image + INVENTORY_ID_FROM_PED, &ped)[0] as u32;
        let character = call(image + CHARACTER, &[0])[0] as u32;
        let body = body_for(character);
        let generation = crate::modsave::generation();
        if let Some(menu) = state.as_mut() {
            controls::chooser_keep();
            let key = controls::chooser_take();
            if (menu.requested.is_none()
                && (key & controls::CHOOSE_B != 0 || now > menu.since + 30_000))
                || menu.home != home
                || menu.ped != ped
                || menu.generation != generation
                || menu.inventory != inv
                || Some(menu.body) != body
            {
                if menu.requested.is_none() {
                    tracing::info!("home wardrobe: closed without equipping");
                }
                *state = None;
                controls::set_chooser(false);
                shopprompt::offer(Source::Home, None);
                return true;
            }
            if let Some(started) = menu.requested {
                let item = &menu.items[menu.selected].item;
                let worn = equipped(image, inv, item);
                let elapsed = now.saturating_sub(started);
                if let Some(sent) = menu.visual {
                    let ms = now.saturating_sub(sent);
                    if ms < 850 && worn == Some(true) {
                        shopprompt::offer(Source::Home, Some((0.0, "Changing clothes...".into())));
                        return true;
                    }
                    let mut matched = worn == Some(true) && visual::check(image, ped, item.id, ms);
                    if !matched && worn == Some(true) && ms < 2500 {
                        shopprompt::offer(Source::Home, Some((0.0, "Changing clothes...".into())));
                        return true;
                    }
                    if matched && !menu.refreshed {
                        if menu.items[menu.selected].kind == "top" {
                            matched = visual::prepare(image, ped, menu.body)
                                .is_some_and(|actor| actor.queue(item.id, true));
                            tracing::info!(
                                "home wardrobe: layers {:08x} refreshed {matched}",
                                item.id
                            );
                            if matched {
                                menu.refreshed = true;
                                menu.visual = Some(now);
                                shopprompt::offer(
                                    Source::Home,
                                    Some((0.0, "Changing clothes...".into())),
                                );
                                return true;
                            }
                        }
                    }
                    *state = None;
                    controls::set_chooser(false);
                    notice(
                        if matched {
                            "Clothing equipped."
                        } else {
                            "Could not confirm the change."
                        },
                        now,
                    );
                    return true;
                }
                let Some(ok) = confirmed(worn, elapsed) else {
                    shopprompt::offer(Source::Home, Some((0.0, "Changing clothes...".into())));
                    return true;
                };
                tracing::info!(
                    "home wardrobe: {:08x} equip {ok} worn {worn:?} after {elapsed} ms",
                    item.id
                );
                if ok && let Some(actor) = visual::prepare(image, ped, menu.body) {
                    visual::check(image, ped, item.id, 0);
                    if actor.queue(item.id, false) {
                        menu.visual = Some(now);
                        shopprompt::offer(Source::Home, Some((0.0, "Changing clothes...".into())));
                        return true;
                    }
                }
                tracing::warn!("home wardrobe: no visual request for {:08x}", item.id);
                *state = None;
                controls::set_chooser(false);
                notice("Could not confirm the change.", now);
                return true;
            }
            if key & controls::CHOOSE_A != 0 {
                match wear(image, menu) {
                    Ok(()) => menu.requested = Some(now),
                    Err(message) => {
                        *state = None;
                        controls::set_chooser(false);
                        notice(message, now);
                    }
                }
                return true;
            }
            if key & (controls::CHOOSE_LEFT | controls::CHOOSE_RIGHT) != 0 {
                let len = menu.items.len();
                let change = if key & controls::CHOOSE_LEFT != 0 {
                    len - 1
                } else {
                    1
                };
                menu.selected = (menu.selected + change) % len;
                menu.since = now;
                menu.label.clear();
            }
        } else {
            let Some(body) = body.filter(|_| image + EQUIP != 0) else {
                tracing::warn!(
                    "home wardrobe: unavailable for character {character:08x}, equip resolved {}",
                    image + EQUIP != 0
                );
                notice("Wardrobe unavailable.", now);
                return true;
            };
            let Some((closet, owned)) = clothes(image, inv, body) else {
                tracing::warn!("home wardrobe: no matching inventory wardrobe for {body:08x}");
                notice("Wardrobe unavailable.", now);
                return true;
            };
            let count = owned.len();
            let probe = std::env::var_os("LARP_ROOMS_PROBE").is_some();
            let mut items = Vec::new();
            let mut kinds = std::collections::BTreeMap::new();
            for item in owned {
                if !wearable(image, &item, closet) {
                    continue;
                }
                let name = crate::shopnames::item_name(image, item.id)
                    .0
                    .unwrap_or_default();
                let kind = clothing_kind(body, item.id);
                if probe {
                    let worn = equipped(image, inv, &item);
                    tracing::info!(
                        "home wardrobe: catalog {:08x} slot {:08x} {kind:?} {name:?} worn {worn:?}",
                        item.id,
                        item.slot
                    );
                }
                if let Some(kind) = kind {
                    *kinds.entry(kind).or_insert(0usize) += 1;
                    let name = if name.trim().is_empty() {
                        format!("{} {}", kind, items.len() + 1)
                    } else {
                        name
                    };
                    items.push(Garment { item, name, kind });
                }
            }
            items.sort_by_key(|g| (g.kind != "top", g.kind));
            tracing::info!(
                "home wardrobe: {body:08x} has {} clothing items from {count} entries {kinds:?}",
                items.len()
            );
            if items.is_empty() {
                notice("No clothing available.", now);
                return true;
            }
            let selected = items
                .iter()
                .position(|g| equipped(image, inv, &g.item) == Some(false))
                .unwrap_or(0);
            *state = Some(Menu {
                home,
                ped,
                generation,
                inventory: inv,
                body,
                items,
                selected,
                label: String::new(),
                since: now,
                requested: None,
                visual: None,
                refreshed: false,
            });
            controls::set_chooser(true);
        }
        if let Some(menu) = state.as_mut() {
            if menu.label.is_empty() {
                let choice = &menu.items[menu.selected];
                let item = &choice.item;
                let name = &choice.name;
                let worn = if equipped(image, inv, item) == Some(true) {
                    " (worn)"
                } else {
                    ""
                };
                tracing::info!(
                    "home wardrobe: choice {} of {} item {:08x}{worn} {name:?}",
                    menu.selected + 1,
                    menu.items.len(),
                    item.id
                );
                menu.label = format!(
                    "{}/{}  {:.36}{worn}   Left/Right  Browse   A  Wear   B  Back",
                    menu.selected + 1,
                    menu.items.len(),
                    name
                );
            }
            shopprompt::offer(Source::Home, Some((0.0, menu.label.clone())));
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_slots_and_story_equipment_are_not_individual_garments() {
        for id in [
            0,
            JASON_BODY,
            LUCIA_BODY,
            0x08bd_7232,
            0x1b50_1757,
            0x4a19_048d,
            0xfffe_ffff,
        ] {
            assert_eq!(clothing_kind(JASON_BODY, id), None);
            assert_eq!(clothing_kind(LUCIA_BODY, id), None);
        }
        assert_eq!(clothing_kind(JASON_BODY, 0x6042_df35), Some("top"));
        assert_eq!(clothing_kind(LUCIA_BODY, 0x6042_df35), None);
        assert_eq!(clothing_kind(JASON_BODY, 0x45e3_81a0), None);
        assert_eq!(clothing_kind(LUCIA_BODY, 0x45e3_81a0), Some("top"));
        assert_eq!(clothing_kind(0, 0x6042_df35), None);
    }

    #[test]
    fn garment_sets_are_sorted_and_disjoint() {
        let mut seen = std::collections::HashSet::new();
        for &(body, kind, ids) in catalog::GARMENTS {
            assert!(matches!(body, JASON_BODY | LUCIA_BODY));
            assert!(!ids.is_empty());
            assert!(ids.windows(2).all(|w| w[0] < w[1]));
            for &id in ids {
                assert!(seen.insert(id));
                assert_eq!(clothing_kind(body, id), Some(kind));
            }
        }
    }

    #[test]
    fn verify_equipment_after_the_game_updates_inventory() {
        assert_eq!(confirmed(Some(false), 120), None);
        assert_eq!(confirmed(None, 480), None);
        assert_eq!(confirmed(Some(true), 600), Some(true));
        assert_eq!(confirmed(None, 2500), Some(false));
        assert_eq!(confirmed(Some(false), 2500), Some(false));
    }

    #[test]
    fn remote_phone_action_does_not_block_the_wardrobe() {
        assert!(!targeted(true, [0; 2]));
        assert!(!targeted(false, [0, 1]));
        assert!(targeted(true, [0, 1]));
        assert!(targeted(true, [1, 0]));
    }

    #[test]
    fn native_homes_use_their_installed_wardrobe_pose() {
        for home in [crate::shopentry::VICE_SEVEN_CONDO, 0x2bfc_1c7d] {
            assert!(!crate::shopentry::is_deed(home));
            let (at, heading) = crate::shoprooms::wardrobe_at(home).unwrap();
            let (s, c) = heading.to_radians().sin_cos();
            let front = [at[0] + s, at[1] - c, at[2] + 1.0];
            assert_eq!(wardrobe(Some(home), front).map(|v| v.0), Some(home));
            assert!(wardrobe(None, front).is_none());
            assert!(wardrobe(Some(home), [at[0] - s, at[1] + c, at[2] + 1.0]).is_none());
            assert!(wardrobe(Some(home), [front[0], front[1], front[2] + 3.0]).is_none());
        }
    }

    #[test]
    fn new_wardrobes_only_offer_the_prompt_at_the_front() {
        for home in [crate::shopentry::EAST_GRACE, crate::shopentry::SKY_LOFT,
            crate::shopentry::STAR_POINT, crate::shopentry::CUBA_UPSTAIRS] {
            let (at, heading) = crate::shoprooms::wardrobe_at(home).unwrap();
            let (s, c) = heading.to_radians().sin_cos();
            assert!(wardrobe(Some(home), [at[0] + s, at[1] - c, at[2] + 1.0]).is_some());
            assert!(wardrobe(Some(home), [at[0] - s, at[1] + c, at[2] + 1.0]).is_none());
            assert!(wardrobe(Some(BELVILLE), [at[0] + s, at[1] - c, at[2] + 1.0]).is_none());
        }
    }

    #[test]
    fn wardrobe_faces_the_garage_not_the_kitchen() {
        const FRONT: [f32; 3] = [-1437.42, 2989.72, 14.24];
        let in_reach = |home, pos| wardrobe(home, pos).is_some();
        assert!(in_reach(Some(BELVILLE), [-1436.95, 2989.72, 15.20]));
        for pos in [
            [-1438.67, 2989.72, 15.20],
            [-1436.95, 2988.0, 15.20],
            [-1435.4, 2990.35, 15.20],
            [-1436.95, 2989.72, 17.0],
        ] {
            assert!(!in_reach(Some(BELVILLE), pos));
        }
        assert!(!in_reach(None, FRONT));
        assert!(!in_reach(Some(0x398a_64a7), FRONT));
    }

    #[test]
    fn both_protagonists_have_distinct_closets_and_no_body_can_be_equipped() {
        assert_eq!(body_for(0x072b_3ff4), Some(JASON_BODY));
        assert_eq!(body_for(0xd058_819f), Some(LUCIA_BODY));
        assert_eq!(body_for(0), None);
        assert!(matches_body([1, LUCIA_BODY].into_iter(), LUCIA_BODY));
        assert!(!matches_body([JASON_BODY].into_iter(), LUCIA_BODY));
        assert!(!matches_body(
            [JASON_BODY, LUCIA_BODY].into_iter(),
            LUCIA_BODY
        ));
        let closet = [0x8000_0000, 0, 1, 2];
        let mut item = Item {
            id: 0x00cf_3d69,
            guid: [0x8000_0000, 0, 1, 3],
            parent: closet,
            count: 1,
            slot: 1,
        };
        assert!(allowed(&item, closet, WEARABLE));
        assert!(!allowed(&item, [0; 4], WEARABLE));
        assert!(!allowed(&item, closet, 0xb9b4_0a57));
        for id in [JASON_BODY, LUCIA_BODY, 0] {
            item.id = id;
            assert!(!allowed(&item, closet, WEARABLE));
        }
    }
}
