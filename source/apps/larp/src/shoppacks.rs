//! Fixtures a home's owner buys in PandaMart (the owner, 2026-12-11: "make
//! them buy a fridge and workout stuff"; phone-mod\design\UPGRADES.md).
//!
//! A pack is one of the home's switchable fixture groups (shoprooms.rs
//! FIXTURE_GROUPS: a prop line of the home's table with `group <name>`), so
//! a pack is a named group with a price and a line of text: the designer's
//! later packs need only their `group` lines and a row in [`PACKS`]. An
//! owned home's page has a "Customize" button (a catalogue row whose parent
//! is the home) that opens the home's packs: each pack a row whose parent is
//! that Customize row, with its line of text, price and state. The rows are
//! listed only while the home is owned. Buying charges through shopmoney,
//! then `shoprooms::set_fixture` turns the group on: the props appear at
//! once if he is inside, the per-save state keeps them.
//!
//! A garage whose table has groups (Domestic Timbers Garage, design\
//! ba1ca319-domestic-timbers-garage.txt) gets the same Customize page: its
//! packs are the garage:* groups, and its free decor is a poster.

use std::sync::Mutex;

use larp_hle::settings::shop as menu;

use crate::shopconfig::K;
use crate::shopmoney::{Ask, money};

/// The packs' catalogue keys: 0x5041_0000 | home's way index << 8 | the
/// group's bit (no item of the title's database has these: the shop's own
/// ranges are 0xe3e0_0000 for the empire and 0x5354_4100 for the stash).
const KEY_BASE: u32 = 0x5041_0000;
const KEY_MASK: u32 = 0xffff_0000;

/// Home classes for the prices (UPGRADES.md "Prices"): the title charges
/// nothing for eight of the nine homes, so a share of the home's price would
/// be $0.
#[derive(Clone, Copy, PartialEq)]
enum Class {
    Budget,
    Mid,
    Upper,
    Luxury,
}

fn class_of(home: u32) -> Class {
    match home {
        0x3bbf_01dd | 0x16aa_abe0 | 0x85e7_36e9 | crate::shopentry::MOTOR_LODGE | crate::shopentry::CUBA_UPSTAIRS => Class::Budget,
        0x2bfc_1c7d | 0x242f_09fb | 0x398a_64a7 | crate::shopentry::VICE_SEVEN_CONDO
        | crate::shopentry::BELVILLE | crate::shopentry::EAST_GRACE => Class::Mid,
        0xcb30_8c9e | crate::shopentry::STAR_POINT => Class::Upper,
        _ => Class::Luxury,
    }
}

/// A pack: its group, its name in the app, one line of fact, the price by
/// class (budget, mid, upper, luxury), and the group it needs first.
struct Pack {
    group: &'static str,
    name: &'static str,
    about: &'static str,
    /// shopconfig's keys by class; none: no charge (the decor).
    prices: Option<[K; 4]>,
    needs: Option<&'static str>,
}

/// UPGRADES.md's table; the 53 lb kettlebell is a second purchase (lead,
/// 2026-12-12) at two thirds of the pair's price; the shower at the fridge's.
/// The garage packs: UPGRADES.md's garage table (one price in every class;
/// texts of revision 2.1, 2026-12-12).
const PACKS: [Pack; 16] = [
    Pack { group: "fridge", name: "Fridge", about: "A fridge with food in it. Hold Y at it to eat: {meal} pass and your health fills up.", prices: Some([K::FRIDGE_BUDGET, K::FRIDGE_MID, K::FRIDGE_UPPER, K::FRIDGE_LUXURY]), needs: None },
    Pack { group: "shower", name: "Shower", about: "A shower. Hold Y in it to get clean: {shower} pass.", prices: Some([K::SHOWER_BUDGET, K::SHOWER_MID, K::SHOWER_UPPER, K::SHOWER_LUXURY]), needs: None },
    Pack { group: "workout:kettlebell", name: "Kettlebell", about: "A 35 lb kettlebell. Press Y at it for the game's kettlebell swings.", prices: Some([K::KETTLEBELL_BUDGET, K::KETTLEBELL_MID, K::KETTLEBELL_UPPER, K::KETTLEBELL_LUXURY]), needs: None },
    Pack { group: "workout:kettlebell2", name: "53 lb kettlebell", about: "A 53 lb kettlebell beside the first. Press Y at it for heavier swings.", prices: Some([K::KETTLEBELL2_BUDGET, K::KETTLEBELL2_MID, K::KETTLEBELL2_UPPER, K::KETTLEBELL2_LUXURY]), needs: Some("workout:kettlebell") },
    Pack { group: "workout:treadmill", name: "Treadmill", about: "A treadmill. Press Y at it to run.", prices: Some([K::TREADMILL_BUDGET, K::TREADMILL_MID, K::TREADMILL_UPPER, K::TREADMILL_LUXURY]), needs: None },
    Pack { group: "workout:bench", name: "Bench press", about: "A weight bench with a barbell. Press Y at it to bench press.", prices: Some([K::BENCH_BUDGET, K::BENCH_MID, K::BENCH_UPPER, K::BENCH_LUXURY]), needs: None },
    Pack { group: "snacks", name: "Snack machine", about: "The gym's WORK BAR machine, with the game's own menu.", prices: Some([K::SNACKS_BUDGET, K::SNACKS_MID, K::SNACKS_UPPER, K::SNACKS_LUXURY]), needs: None },
    Pack { group: "tv", name: "TV", about: "A TV on a stand.", prices: Some([K::TV_BUDGET, K::TV_MID, K::TV_UPPER, K::TV_LUXURY]), needs: None },
    Pack { group: "wardrobe", name: "Wardrobe", about: "A wardrobe for the bedroom.", prices: Some([K::WARDROBE_BUDGET, K::WARDROBE_MID, K::WARDROBE_UPPER, K::WARDROBE_LUXURY]), needs: None },
    Pack { group: "decor", name: "Rugs and plants", about: "Rugs and plants for the rooms. No charge.", prices: None, needs: None },
    Pack { group: "garage:storage", name: "Steel shelf", about: "A five-level steel shelf in the corner. Clears the boxes and loose toolboxes.", prices: Some([K::GARAGE_SHELF; 4]), needs: None },
    Pack { group: "garage:tools", name: "Tool cabinet", about: "A red tool cabinet with a socket set, a tool board with hand tools, and a trolley jack.", prices: Some([K::GARAGE_TOOLS; 4]), needs: None },
    Pack { group: "garage:bench", name: "Bench vice and grinder", about: "A vice and a bench grinder on the workbench.", prices: Some([K::GARAGE_BENCH; 4]), needs: None },
    Pack { group: "staff", name: "Housekeeper", about: "A housekeeper, on hand whenever you are home. Hold Y beside her for a meal: {meal} pass and your health fills up.", prices: Some([K::HOUSEKEEPER_MID, K::HOUSEKEEPER_MID, K::HOUSEKEEPER_UPPER, K::HOUSEKEEPER_LUXURY]), needs: None },
    Pack { group: "staff:cook", name: "Cook", about: "A cook, in the kitchen whenever you are home. Hold Y beside him for a meal: {meal} pass and your health fills up.", prices: Some([K::COOK; 4]), needs: None },
    Pack { group: "staff:butler", name: "Butler", about: "Hold Y beside him in the gym for a meal and a clean-up. In {meal}, your health and stamina fill up and he reports takings awaiting collection.", prices: Some([K::BUTLER; 4]), needs: None },
];

/// A garage's free decor (UPGRADES.md: the garage poster).
const GARAGE_DECOR: Pack = Pack { group: "decor", name: "Garage poster", about: "A poster above the shelf corner. No charge.", prices: None, needs: None };

/// The motels' staff: room service (design\STAFF.md), at a budget price.
const ROOM_SERVICE: Pack = Pack { group: "staff", name: "Room service", about: "Room service, brought by a housekeeper while you are in. Hold Y beside her for a meal: {meal} pass and your health fills up.", prices: Some([K::ROOM_SERVICE; 4]), needs: None };

/// The housekeeper's text while the home's cook is hired (STAFF.md: the meal
/// is his, she keeps the rooms tidy).
const TIDY_ABOUT: &str = "A housekeeper who keeps the rooms tidy whenever you are home.";

/// The motel rooms: room service instead of a housekeeper.
fn motel(home: u32) -> bool {
    matches!(home, 0x16aa_abe0 | 0x85e7_36e9 | crate::shopentry::MOTOR_LODGE)
}

// Keep legacy paid fixtures in saves. The current offers determine which
// new purchases are available and are also checked for direct requests.
fn gym_offer(home: u32, group: &str) -> bool {
    match group {
        "workout:kettlebell" => true,
        "workout:treadmill" => class_of(home) != Class::Budget,
        "workout:bench" | "workout:kettlebell2" => matches!(class_of(home), Class::Upper | Class::Luxury),
        _ => false,
    }
}

pub(crate) fn upper_home(home: u32) -> bool {
    matches!(class_of(home), Class::Upper | Class::Luxury)
}

/// A pack's name inside a sentence: its first letter small, unless its first
/// word is all capitals ("TV").
fn fixture(name: &str) -> String {
    if larp_i18n::current() == larp_i18n::Lang::RuRu {
        larp_i18n::tr(if name == "Shower" { "Shower fixture" } else { name })
    } else {
        name.to_owned()
    }
}

fn lower(name: &str) -> String {
    let first = name.split(' ').next().unwrap_or("");
    if first.len() > 1 && first.chars().all(|c| c.is_ascii_uppercase()) {
        return name.to_owned();
    }
    let mut c = name.chars();
    c.next().map_or_else(String::new, |f| f.to_lowercase().collect::<String>() + c.as_str())
}

fn pack(group: &str) -> Option<&'static Pack> {
    PACKS.iter().find(|p| p.group == group)
}

/// The pack of `group` as `home` sells it (a garage's decor is its poster).
fn pack_in(home: u32, group: &str) -> Option<&'static Pack> {
    if group.starts_with("workout:") && !gym_offer(home, group) { return None; }
    if group == "staff:butler" && !crate::shoprooms::staff::has_place(home, group) {
        return None;
    }
    if group == "decor" && is_garage(home) {
        return Some(&GARAGE_DECOR);
    }
    if group == "staff" && motel(home) {
        return Some(&ROOM_SERVICE);
    }
    pack(group)
}

/// A garage (no mod-made home) whose room table has groups.
fn is_garage(key: u32) -> bool {
    crate::shopentry::WAYS.iter().any(|w| w.key == key && !crate::shopentry::is_home(w))
}

/// A way whose packs are sold: a mod-made home, or a garage with groups.
fn sells(w: &crate::shopentry::Way) -> bool {
    crate::shopentry::is_home(w) || (!crate::business::is_business(w.key) && !crate::shoprooms::fixture_groups_of(w.key).is_empty())
}

fn way(i: usize) -> Option<&'static crate::shopentry::Way> {
    crate::shopentry::WAYS.get(i).filter(|w| sells(w))
}

fn key(way: usize, bit: u8) -> u32 {
    KEY_BASE | (way as u32) << 8 | u32::from(bit)
}

/// The low byte of a home's Customize row.
const CUSTOMIZE: u8 = 0xff;

/// Whether `key` is a home's Customize row (a page of its own).
pub(crate) fn is_customize(key: u32) -> bool {
    customize_home(key).is_some()
}

/// The home of a Customize row's key.
fn customize_home(key: u32) -> Option<&'static crate::shopentry::Way> {
    (is_ours(key) && key & 0xff == u32::from(CUSTOMIZE)).then(|| way((key >> 8 & 0xff) as usize)).flatten()
}

/// Whether row `key` (a Customize row or a pack) belongs to a garage: the
/// phone then shows it under Garages, not Homes (run 716: a garage's
/// Customize page was headed "Homes").
pub(crate) fn of_garage(key: u32) -> bool {
    customize_home(key).or_else(|| parts(key).map(|p| p.1)).is_some_and(|w| is_garage(w.key))
}

/// The home and group of a pack's key (none for another module's key: run
/// 707, the bodyguards' tier rows 0x4247_0001..3 were read as packs of the
/// first home and vanished from the phone's Bodyguards list).
fn parts(key: u32) -> Option<(usize, &'static crate::shopentry::Way, &'static str)> {
    if !is_ours(key) {
        return None;
    }
    let i = (key >> 8 & 0xff) as usize;
    let w = way(i)?;
    let group = crate::shoprooms::FIXTURE_GROUPS.get((key & 0xff) as usize)?;
    if group.starts_with("pet:") { return None; } // legacy fixture IDs can no longer submit orders
    // Old phone requests can refer to equipment a home no longer sells.
    if group.starts_with("workout:") && (!gym_offer(w.key, group)
        || !crate::shoprooms::fixture_groups_of(w.key).contains(group)) {
        return None;
    }
    Some((i, w, group))
}

pub(crate) fn is_ours(key: u32) -> bool {
    key & KEY_MASK == KEY_BASE
}

/// The packs of every mod-made home whose table has them (a group with
/// nothing to offer in a home is left out), for the catalogue.
pub(crate) fn rows() -> Vec<menu::Entry> {
    let mut v = Vec::new();
    for (i, w) in crate::shopentry::WAYS.iter().enumerate().filter(|(_, w)| sells(w)) {
        let groups: Vec<&str> = crate::shoprooms::fixture_groups_of(w.key).into_iter().filter(|g| pack_in(w.key, g).is_some()).collect();
        if groups.is_empty() {
            continue;
        }
        v.push(menu::Entry { key: key(i, CUSTOMIZE), name: format!("  {}: customize", w.name) });
        for group in groups {
            if let (Some(p), Some(bit)) = (pack_in(w.key, group), crate::shoprooms::FIXTURE_GROUPS.iter().position(|g| *g == group)) {
                v.push(menu::Entry { key: key(i, bit as u8), name: format!("  {}: {} {}", w.name, lower(p.name), money(i64::from(price(w.key, p)))) });
            }
        }
    }
    v
}

fn price(home: u32, p: &Pack) -> u32 {
    p.prices.map_or(0, |k| crate::shopconfig::money(k[class_of(home) as usize]))
}

/// The phone app's description of row `key`: the page it is a button of
/// (a Customize row: its home's; a pack: its home's Customize row), its
/// name and its text.
pub(crate) fn detail(key: u32) -> Option<(u32, String, String)> {
    if let Some(w) = customize_home(key) {
        let what = if is_garage(w.key) { "garage" } else { "home" };
        return Some((w.key, larp_i18n::tr("Customize"), larp_i18n::tr_args("Add to {0}. What you buy is in place at once if you are inside, and stays with the {1}.", &[w.name, &larp_i18n::tr(what)])));
    }
    let (i, w, group) = parts(key)?;
    let p = pack_in(w.key, group)?;
    let about = if group == "staff" && crate::shoprooms::staff::cook_hired(w.key) {
        larp_i18n::tr(TIDY_ABOUT)
    } else {
        crate::shopconfig::fill(&larp_i18n::tr(p.about))
    };
    Some((self::key(i, CUSTOMIZE), fixture(p.name), about))
}

/// What blocks buying `group` in `home` now, for the row: none, or the
/// reason.
fn blocked(home: u32, p: &Pack) -> Option<String> {
    if crate::shoprooms::gym_unavailable(p.group) {
        return Some(larp_i18n::tr("Gym equipment unavailable this session"));
    }
    if let Some(n) = p.needs
        && !crate::shoprooms::has_fixture(home, n)
    {
        return Some(larp_i18n::tr_args("Buy the {0} first", &[&lower(&fixture(pack(n).map_or(n, |x| x.name)))]));
    }
    None
}

/// The rows' live state (buttons on the home's pages) and the keys to hide
/// (packs of homes not owned).
pub(crate) fn live() -> (Vec<(u32, menu::Live)>, Vec<u32>) {
    let mut live = Vec::new();
    let mut hidden = Vec::new();
    for e in rows() {
        if let Some(w) = customize_home(e.key) {
            if !crate::shopentry::owned(w.key) {
                hidden.push(e.key);
                continue;
            }
            let groups = crate::shoprooms::fixture_groups_of(w.key);
            let all = groups.iter().filter(|g| pack_in(w.key, g).is_some()).count();
            let have = groups.iter().filter(|g| pack_in(w.key, g).is_some() && crate::shoprooms::has_fixture(w.key, g)).count();
            live.push((e.key, menu::Live { button: Some(larp_i18n::tr("Customize")), price: Some(larp_i18n::tr_args("{0} of {1} installed", &[&have.to_string(), &all.to_string()])), ..Default::default() }));
            continue;
        }
        let Some((_, w, group)) = parts(e.key) else { continue };
        let Some(p) = pack_in(w.key, group) else { continue };
        if !crate::shopentry::owned(w.key) {
            hidden.push(e.key);
            continue;
        }
        let l = if crate::shoprooms::gym_unavailable(group) {
            menu::Live { button: Some(fixture(p.name)), tag: Some(larp_i18n::tr("Unavailable")), disabled: true, ..Default::default() }
        } else if crate::shoprooms::has_fixture(w.key, group) {
            let tag = match group { "staff:butler" => "Hired", _ => "Installed" };
            menu::Live { button: Some(fixture(p.name)), tag: Some(larp_i18n::tr(tag)), disabled: true, ..Default::default() }
        } else if let Some(why) = blocked(w.key, p) {
            menu::Live { button: Some(format!("{}: {why}", fixture(p.name))), tag: Some(money(i64::from(price(w.key, p)))), disabled: true, ..Default::default() }
        } else {
            let cost = price(w.key, p);
            let verb = if cost == 0 { "Add" } else { "Buy" };
            let button = match group {
                "staff:butler" => larp_i18n::tr("Hire butler"),
                _ if larp_i18n::current() == larp_i18n::Lang::RuRu => {
                    let action = if matches!(group, "staff" | "staff:cook") && p.name != "Room service" { "Hire" } else { verb };
                    format!("{} · {}", larp_i18n::tr(action), fixture(p.name))
                }
                _ => format!("{verb} {}", lower(p.name)),
            };
            let amount = if cost == 0 { larp_i18n::tr("No charge") } else { money(i64::from(cost)) };
            menu::Live { button: Some(button), price: Some(amount), ..Default::default() }
        };
        live.push((e.key, l));
    }
    (live, hidden)
}

/// A purchase asked for (by the app or the panel) and not yet started, and
/// one in progress (its money ticket).
struct State {
    generation: u64,
    asked: Option<u32>,
    job: Option<(u64, u32, u32)>,
}

static STATE: Mutex<State> = Mutex::new(State { generation: 0, asked: None, job: None });

/// The shop's menu asked for pack `key`: checked, then charged on the next
/// tick of the script thread.
pub(crate) fn ask(key: u32) {
    // The text panel's Customize row: what the home has and what it costs.
    if let Some(w) = customize_home(key) {
        let list: Vec<String> = crate::shoprooms::fixture_groups_of(w.key)
            .into_iter()
            .filter_map(|g| pack_in(w.key, g).map(|p| (g, p)))
            .map(|(g, p)| if !crate::shoprooms::has_fixture(w.key, g) {
                format!("{} {}", lower(p.name), money(i64::from(price(w.key, p))))
            } else {
                larp_i18n::tr_args("{0} installed", &[&fixture(p.name)])
            })
            .collect();
        menu::status_args("{0}: {1}.", &[&w.name, &list.join(", ")]);
        return;
    }
    let Some((_, w, group)) = parts(key) else { return };
    let Some(p) = pack_in(w.key, group) else { return };
    let text = if !crate::shopentry::owned(w.key) {
        Some(larp_i18n::tr_args("Buy {0} first.", &[w.name]))
    } else if crate::shoprooms::has_fixture(w.key, group) {
        Some(larp_i18n::tr_args("The {0} is already in {1}.", &[&lower(&fixture(p.name)), w.name]))
    } else if let Some(why) = blocked(w.key, p) {
        Some(larp_i18n::tr_args("Not bought. {0}.", &[&why]))
    } else {
        None
    };
    if let Some(t) = text {
        menu::status(t);
        return;
    }
    let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if s.asked.is_some() || s.job.is_some() {
        menu::status("Another purchase is in progress. Try again in a moment.");
        return;
    }
    s.generation = crate::modsave::generation();
    s.asked = Some(key);
    if price(w.key, p) > 0 {
        menu::status_args("Paying {0} for the {1} in {2}.", &[&money(i64::from(price(w.key, p))), &lower(&fixture(p.name)), &w.name]);
    }
}

/// INVENTORY_ID_FROM_PED (ped 2 cells) -> the player's inventory.
const INVENTORY_ID_FROM_PED: crate::modaddr::Addr = crate::modaddr::Addr(0x3e8_a2d0);

/// Starts an asked purchase and settles a finished one (the shop's hook, on
/// a script thread; `original` is PLAYER_PED_ID's handler as it was).
///
/// # Safety
/// As `shop::call`: inside a native call on a script thread of `image`.
pub(crate) unsafe fn tick(image: usize, original: usize) {
    let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if s.asked.is_none() && s.job.is_none() {
        return;
    }
    // A delayed ticket belongs to the save that ordered the upgrade.
    if !crate::modsave::ready() || s.generation != crate::modsave::generation() {
        s.asked = None;
        s.job = None;
        return;
    }
    // SAFETY: by contract; a native with no argument, then one with the ped.
    let inventory = unsafe {
        let me = crate::shop::call(original, &[]);
        crate::shop::call(image + INVENTORY_ID_FROM_PED, &[me[0], me[1]])[0] as u32
    };
    if let (Some(key), None) = (s.asked, s.job) {
        s.asked = None;
        let Some((_, w, group)) = parts(key) else { return };
        let Some(p) = pack_in(w.key, group) else { return };
        let cost = price(w.key, p);
        // A free pack (rugs and plants): no money moves.
        if cost == 0 {
            crate::shoprooms::set_fixture(w.key, group, true);
            menu::status(if group == "staff:butler" { "Butler hired. He waits in the gym.".to_owned() } else { larp_i18n::tr_args("Added the {0} to {1}.", &[&lower(&fixture(p.name)), w.name]) });
            return;
        }
        // SAFETY: by contract.
        match unsafe { crate::shopmoney::start(image, inventory, Ask::Charge(cost), "a home's fixture") } {
            Ok(t) => s.job = Some((t, key, cost)),
            Err(e) => menu::status_args("The {0} not bought. {1}", &[&lower(&fixture(p.name)), &e]),
        }
        return;
    }
    let Some((ticket, key, cost)) = s.job else { return };
    let Some(o) = crate::shopmoney::take(ticket) else { return };
    s.job = None;
    let Some((_, w, group)) = parts(key) else { return };
    let Some(p) = pack_in(w.key, group) else { return };
    if !o.charged() {
        tracing::warn!("packs: {} for {} not charged: {o:?}", p.name, w.name);
        menu::status_args("The {0} not bought. {1}.", &[&lower(&fixture(p.name)), &o.why()]);
        return;
    }
    crate::shoprooms::set_fixture(w.key, group, true);
    tracing::info!("packs: {} bought for {} for {} (cash {} -> {})", p.name, w.name, money(i64::from(cost)), money(o.before), money(o.after));
    menu::status(if group == "staff:butler" {
        larp_i18n::tr_args("Butler hired for {0}. He waits in the gym.", &[&larp_i18n::money(i64::from(cost))])
    } else {
        larp_i18n::tr_args("Bought the {0} for {1} for {2}.", &[&lower(&fixture(p.name)), w.name, &larp_i18n::money(i64::from(cost))])
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workout_catalog_tracks_the_home_class_and_rejects_old_requests() {
        let equipment = ["workout:kettlebell", "workout:treadmill", "workout:bench", "workout:kettlebell2"];
        let menu = rows();
        for (i, w) in crate::shopentry::WAYS.iter().enumerate().filter(|(_, w)| crate::shopentry::is_home(w)) {
            let count = match class_of(w.key) { Class::Budget => 1, Class::Mid => 2, _ => 4 };
            for (n, group) in equipment.iter().enumerate() {
                let bit = crate::shoprooms::FIXTURE_GROUPS.iter().position(|g| g == group).unwrap();
                let id = key(i, bit as u8);
                // Pegassi supplies treadmills and weights with its shell.
                let offered = if w.key == 0x01c6_75fb { *group == "workout:bench" } else { n < count };
                assert_eq!(menu.iter().filter(|row| row.key == id).count(), usize::from(offered), "{} {group}", w.name);
                assert_eq!(parts(id).is_some(), offered, "{} {group}", w.name);
            }
        }
        assert_eq!(pack("workout:kettlebell2").unwrap().needs, Some("workout:kettlebell"));
    }

    #[test]
    fn pet_orders_have_moved_out_of_customize() {
        let catalog = rows();
        for (i, _) in crate::shopentry::WAYS.iter().enumerate() {
            for bit in 23..=26 {
                let old = key(i,bit);
                assert!(!catalog.iter().any(|row| row.key==old));
                assert!(parts(old).is_none());
            }
        }
    }

    #[test]
    fn the_butler_has_one_penthouse_customize_row() {
        let all = rows();
        let hires: Vec<_> = all.iter().filter(|row| row.name.contains(": butler ")).collect();
        assert_eq!(hires.len(), 1);
        let row = hires[0];
        assert_eq!(row.name, "  Pegassi Penthouse: butler $50,000");
        let (parent, name, about) = detail(row.key).unwrap();
        assert_eq!(customize_home(parent).unwrap().key, 0x01c6_75fb);
        assert_eq!(name, "Butler");
        assert!(about.contains("15 minutes"));
        assert!(pack_in(0x5c9c_70e7, "staff:butler").is_none());
    }

    #[test]
    fn keys_and_prices() {
        assert!(is_ours(key(3, 1)) && !is_ours(0xe3e0_0010) && !is_ours(0x5354_4103));
        let condo = crate::shopentry::VICE_SEVEN_CONDO;
        assert!(class_of(condo) == Class::Mid && !upper_home(condo));
        assert_eq!(price(condo, pack("fridge").unwrap()), 1_800);
        assert_eq!(price(condo, pack_in(condo, "workout:kettlebell").unwrap()), 1_200);
        assert_eq!(price(condo, pack_in(condo, "workout:treadmill").unwrap()), 4_500);
        assert!(pack_in(condo, "workout:bench").is_none());
        assert!(pack_in(condo, "workout:kettlebell2").is_none());
        assert_eq!(price(0x3bbf_01dd, pack("workout:kettlebell").unwrap()), 900);
        assert_eq!(price(0x2bfc_1c7d, pack("decor").unwrap()), 0);
        assert_eq!(lower("TV"), "TV");
        assert_eq!(lower("53 lb kettlebell"), "53 lb kettlebell");
        assert_eq!(lower("Snack machine"), "snack machine");
        // Every pack's group is one the rooms know.
        for p in &PACKS {
            assert!(crate::shoprooms::FIXTURE_GROUPS.contains(&p.group), "{}", p.group);
        }
        // Domestic Timbers Garage sells its three packs and its poster, at
        // UPGRADES.md's prices; a garage with no groups sells nothing.
        let g = 0xba1c_a319;
        assert!(is_garage(g) && !is_garage(0x5c9c_70e7));
        assert_eq!(pack_in(g, "decor").unwrap().name, "Garage poster");
        assert_eq!(pack_in(0x5c9c_70e7, "decor").unwrap().name, "Rugs and plants");
        assert_eq!([("garage:storage", 800), ("garage:tools", 1_200), ("garage:bench", 900)].map(|(gr, _)| price(g, pack_in(g, gr).unwrap())), [800, 1_200, 900]);
        let names: Vec<String> = rows().into_iter().map(|e| e.name).collect();
        assert!(names.iter().any(|n| n == "  Domestic Timbers Garage: customize"), "{names:?}");
        // 7th Avenue Garage (the same shell, revision 2) sells the same four; a
        // garage with no groups (Shore Court) sells nothing.
        assert!(names.iter().any(|n| n == "  7th Avenue Garage: customize"), "{names:?}");
        assert_eq!(price(0xd113_02f8, pack_in(0xd113_02f8, "garage:storage").unwrap()), 800);
        assert!(!names.iter().any(|n| n.starts_with("  Shore Court Garage")));
        // Its Customize row and packs show under Garages; a home's under Homes.
        let is_garage_row = |n: &str| n.starts_with("  Domestic Timbers Garage") || n.starts_with("  7th Avenue Garage");
        let garage_rows: Vec<u32> = rows().into_iter().filter(|e| is_garage_row(&e.name)).map(|e| e.key).collect();
        assert_eq!(garage_rows.len(), 10);
        assert!(garage_rows.iter().all(|&k| of_garage(k)));
        assert!(rows().into_iter().filter(|e| !is_garage_row(&e.name)).all(|e| !of_garage(e.key)));
        // House staff by class (STAFF.md): room service in the motels, the
        // housekeeper by the home's class, cooks where the designer placed them.
        assert_eq!(pack_in(0x16aa_abe0, "staff").unwrap().name, "Room service");
        assert_eq!(price(0x16aa_abe0, pack_in(0x16aa_abe0, "staff").unwrap()), 5_000);
        for (home, fee) in [(crate::shopentry::MOTOR_LODGE, 5_000), (crate::shopentry::EAST_GRACE, 20_000), (crate::shopentry::SKY_LOFT, 40_000),
            (crate::shopentry::STAR_POINT, 30_000), (crate::shopentry::CUBA_UPSTAIRS, 20_000)] {
            assert_eq!(price(home, pack_in(home, "staff").unwrap()), fee);
        }
        assert_eq!(price(0x2bfc_1c7d, pack_in(0x2bfc_1c7d, "staff").unwrap()), 20_000);
        assert_eq!(price(0x5c9c_70e7, pack_in(0x5c9c_70e7, "staff").unwrap()), 20_000);
        assert_eq!(price(0x01c6_75fb, pack_in(0x01c6_75fb, "staff").unwrap()), 40_000);
        // (Revision 3, R31: no cook in the beach house either.)
        assert!(!rows().iter().any(|e| e.name.starts_with("  Key Lento Beach House: cook")));
        // (Revision 2, R30: no cook in the penthouse: no row for him there.)
        assert!(!rows().iter().any(|e| e.name.starts_with("  Pegassi Penthouse: cook")));
        let all = rows();
        assert!(all.iter().any(|e| e.name == "  Vice Seven Condo: cook $30,000"), "{:?}", all.iter().filter(|e| e.name.contains("cook")).map(|e| &e.name).collect::<Vec<_>>());
        assert!(!all.iter().any(|e| e.name.starts_with("  Leonida Keys Trailer: housekeeper") || e.name.starts_with("  Watson Bay House: cook")));
        // Another module's rows are not packs (run 707: the bodyguards' tiers).
        for k in [0x4247_0001, 0x4247_0002, 0x4247_0003, 0x4247_00ff, 0x5550_0001, 0xe3e0_0010] {
            assert!(detail(k).is_none() && parts(k).is_none(), "{k:#x}");
        }
    }
}
