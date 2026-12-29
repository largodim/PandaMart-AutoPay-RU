//! The phone app's view of the shop (phone-mod\PHONEAPP.md): every row of
//! the catalogue gets a group (vehicles by class, garages, homes,
//! businesses), a line about it and its catalogue photo; the prices are
//! read from the title's cost table. The app itself is
//! `larp_hle::settings::phoneapp`, drawn onto the phone's screen by
//! `larp_gpu::phonescreen`.
//!
//! To add rows (businesses, an empire): offer them in the catalogue as now
//! (`shop::install`) and give them a group here ([`group_of`]); a row whose
//! group is unknown is listed under "Other". Pictures are looked for as
//! `<LARP_SHOP_PICTURES>\vehicles\<key>.png` or `buildings\<key>.png`
//! (default: the folder `catalog` beside larp.exe). Pets use `pets\<species-key>.png`.
//! Optional guard, ride and bribe photos use the same key convention
//! in `guards`, `rides` and `bribes`.

use crate::modaddr::Addr;
use crate::shop::med;
use crate::shoprooms::hangar;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use larp_hle::settings::shop::{self as menu, Detail};

/// joaat("currency_cash").
const CASH: u32 = 0x7c40_7083;

fn uppercase_initial(text: String) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => text,
    }
}

fn business_card_facts(index: usize, takings: Option<u32>) -> Vec<(String, String)> {
    let b = &crate::business::BUSINESSES[index];
    let daily = b.per_day();
    let payback = if daily == 0 {
        larp_i18n::tr("No payback")
    } else {
        crate::business::wait_days_text(u64::from(b.price()).div_ceil(u64::from(daily)) as i64)
    };
    let mut facts = vec![
        ("Base daily income".into(), larp_i18n::money(i64::from(daily))),
        ("Payback period".into(), payback),
        ("Standard safe capacity".into(), crate::business::wait_days_text(crate::shopconfig::int(crate::shopconfig::K::TAKINGS_WAIT_DAYS))),
    ];
    let upgraded = crate::business::upgrades::per_day(index);
    let capacity = crate::business::upgrades::cap_days(index);
    if upgraded != daily {
        facts.push(("Upgraded daily income".into(), larp_i18n::money(i64::from(upgraded))));
    }
    if capacity != crate::shopconfig::int(crate::shopconfig::K::TAKINGS_WAIT_DAYS) {
        facts.push(("Upgraded safe capacity".into(), crate::business::wait_days_text(capacity)));
    }
    if let Some(amount) = takings {
        facts.push(("Current safe balance".into(), larp_i18n::money(i64::from(amount))));
    }
    facts
}

#[cfg(test)]
mod business_card_tests {
    use super::*;

    #[test]
    fn initial_letter_handles_cyrillic() {
        assert_eq!(uppercase_initial("доля в магазине".into()), "Доля в магазине");
    }

    #[test]
    fn russian_card_labels_and_values() {
        if larp_i18n::current() != larp_i18n::Lang::RuRu { return; }
        assert_eq!(larp_i18n::tr("Services"), "Услуги");
        let intro = larp_i18n::tr("Own a business to open the Drugs tab. BuckMe pays daily. Hold Y at a storefront to collect early, or buy PandaMart itself.");
        assert!(intro.contains("Купите предприятие") && !intro.contains("Own a business"));
        for (label, value) in business_card_facts(8, Some(30)) {
            assert_ne!(larp_i18n::tr(&label), label);
            assert!(!value.is_empty());
        }
    }
}

/// The groups in the order the app lists them, with their symbols
/// (Segoe UI Symbol).
const GROUPS: [(&str, char); 15] = [
    ("Cars", '\u{1F697}'),
    ("Motorcycles & bicycles", '\u{1F3CD}'),
    ("Trucks, vans & service", '\u{1F69A}'),
    ("Boats", '\u{1F6A4}'),
    ("Helicopters", '\u{1F681}'),
    ("Planes", '\u{2708}'),
    ("Garages", '\u{1F17F}'),
    ("Homes", '\u{1F3E0}'),
    ("Businesses", '\u{1F3EA}'),
    ("Empire", '\u{1F4BC}'),
    ("Bodyguards", '\u{1F6E1}'),
    ("Other", '\u{1F6CD}'),
    // (After "Other": the groups' numbers above stay as they were.)
    ("Bribes", '\u{1F46E}'),
    ("Private transport", ' '),
    ("My Vehicles", ' '),
];

// The phone's three model queries can be masked while My Vehicles is
// open. Use the same catalogue for display, checkout and physical parking.
const HELIS: &[&str] = &["buzzard", "cargobob", "maverick", "polmav", "seasparrow", "supervolito", "swift", "valkyrie", "volatus"];
const PLANES: &[&str] = &["dodo", "duster", "jet", "lazer", "mammatus", "nimbus", "shamal"];
pub(crate) const AIRCRAFT_UNAVAILABLE: &str = "Aircraft cannot use a road garage or valet. Use the hangar at Northern Airfield.";

/// Full entity model hash. The native phone list uses only its low 32 bits.
pub(crate) fn aircraft_model(model: u64) -> bool {
    static MODELS: LazyLock<Vec<u64>> = LazyLock::new(|| {
        HELIS.iter().chain(PLANES).map(|name| crate::shoprooms::mm3(name)).collect()
    });
    MODELS.contains(&model)
}

/// Inventory and purchase keys are vehicle specs, not model hashes.
pub(crate) fn aircraft_spec(key: u32) -> bool {
    crate::shopvalet::vehicle_model(key).is_some_and(aircraft_model)
}

fn aircraft_live(spec: u32, airfield: bool, stored: bool) -> (menu::Live, Option<menu::Live>) {
    let locked = |price: &str| menu::Live {
        disabled: true, price: Some(price.into()), ..Default::default()
    };
    if !hangar::supported(spec) {
        return (locked("Unavailable"), None);
    }
    if !airfield {
        let listing = menu::Live {
            disabled: true, tag: Some("Hangar required".into()), button: Some("Hangar required".into()),
            links: vec![(hangar::AIRFIELD, "View hangar".into())], ..Default::default()
        };
        return (listing, None);
    }
    if !stored {
        return (menu::Live::default(), None);
    }
    let mut listing = locked("Owned");
    listing.lines.push("Stand on foot at the Northern Airfield map icon to request this aircraft.".into());
    let request = menu::Live {
        button: Some("Request aircraft".into()), price: Some("No charge".into()), ..Default::default()
    };
    (listing, Some(request))
}

fn airfield_live(owned: bool, fleet: &[u32], catalog: &[menu::Entry]) -> menu::Live {
    if !owned { return menu::Live::default(); }
    let mut links: Vec<_> = catalog.iter()
        .filter(|e| fleet.contains(&e.key) && hangar::supported(e.key))
        .map(|e| (e.key, menu::shown(e))).collect();
    links.sort_by_key(|(_, name)| name.to_lowercase());
    let line = if links.is_empty() {
        "Your hangar is empty. Buy a plane or helicopter under Vehicles.".into()
    } else {
        format!("Aircraft in hangar: {}.", links.len())
    };
    menu::Live {
        disabled: true, price: Some("Owned".into()), lines: vec![line], links, ..Default::default()
    }
}

#[test]
fn aircraft_storage_matches_all_catalogue_rows() {
    // Spec IDs from the stock vehicle audit, independent of the UI labels.
    let aircraft = [
        0x10b2_0896, 0xf3f5_2084, 0x21a2_e919, 0x344e_3dbf,
        0x69e4_eb10, 0x97f0_1789, 0xcb7d_618d, 0x2a9f_101a,
        0x9403_e517, 0xd3e3_d569, 0x4201_5956, 0x99b9_b00b,
        0xbf2e_27ca, 0x1573_4375, 0xc413_2b34, 0xfcdd_5efb,
    ];
    let mut count = 0;
    for row in include_str!("vehicles.tsv").lines() {
        let (key, name) = row.split_once('\t').unwrap();
        let spec = u32::from_str_radix(key.trim_start_matches("0x"), 16).unwrap();
        let blocked = aircraft.contains(&spec);
        assert_eq!(matches!(class_of(name), 4 | 5), blocked, "{name}");
        assert_eq!(aircraft_spec(spec), blocked, "{name}");
        assert_eq!(aircraft_model(crate::shoprooms::mm3(name)), blocked, "{name}");
        count += usize::from(blocked);
    }
    assert_eq!(count, aircraft.len());
    assert!(aircraft_model(0x6c00_88be_0b14_40a1));
    assert!(!aircraft_model(0x97f0_1789));
    assert!(!aircraft_spec(0x0b14_40a1));
    assert!(!aircraft_spec(crate::shopvalet::action_key(0x97f0_1789).unwrap()));
}

#[test]
fn aircraft_go_from_hangar_link_to_buy_then_request_only() {
    let plane = 0xcb7d_618d;
    let (locked, request) = aircraft_live(plane, false, false);
    assert!(locked.disabled && request.is_none());
    assert_eq!(locked.links, [(hangar::AIRFIELD, "View hangar".to_owned())]);
    let (sale, request) = aircraft_live(plane, true, false);
    assert!(!sale.disabled && sale.price.is_none() && request.is_none());
    let (owned, request) = aircraft_live(plane, true, true);
    assert!(owned.disabled && owned.links.is_empty());
    assert_eq!(owned.price.as_deref(), Some("Owned"));
    let request = request.unwrap();
    assert!(!request.disabled);
    assert_eq!(request.button.as_deref(), Some("Request aircraft"));
    assert_eq!(request.price.as_deref(), Some("No charge"));
}

#[test]
fn hangar_links_only_to_owned_aircraft_that_fit() {
    let plane = 0xcb7d_618d;
    let jet = 0x69e4_eb10;
    let fleet = [plane, jet];
    let catalog = [plane, jet, 0x1573_4375].map(|key| menu::Entry { key, name: "Aircraft".into() });
    assert!(!airfield_live(false, &fleet, &catalog).disabled);
    let empty = airfield_live(true, &[], &catalog);
    assert!(empty.disabled && empty.links.is_empty() && empty.lines[0].contains("empty"));
    let owned = airfield_live(true, &fleet, &catalog);
    assert!(owned.disabled);
    assert_eq!(owned.links.len(), 1);
    assert_eq!(owned.links[0].0, plane);
    let (oversized, request) = aircraft_live(jet, true, true);
    assert!(oversized.disabled && request.is_none() && oversized.links.is_empty());
}

/// The class of a vehicle model (the catalogue's model names, vehicles.tsv).
fn class_of(model: &str) -> usize {
    const BIKES: &[&str] = &[
        "akane", "avarus", "blazer4", "bmx", "carbonrs", "cliffhanger", "cruiser", "double", "esskey", "fcr", "manchez", "sanchez",
        "scorcher", "tribike", "verus", "zombieb",
    ];
    const SERVICE: &[&str] = &[
        "airbus", "airtug", "ambulance", "benson", "biff", "boxville", "bulldozer", "burrito", "caddy", "coach", "dump", "firetruk",
        "forklift", "hauler", "journey", "mule", "packer", "rhino", "riot", "ripley", "rubble", "rumpo", "speedo", "stockade", "tiptruck",
        "towtruck", "youga2",
    ];
    if BIKES.contains(&model) {
        1
    } else if SERVICE.contains(&model) {
        2
    } else if crate::shoprooms::yacht::water::catalogue_boat(model) {
        3
    } else if HELIS.contains(&model) {
        4
    } else if PLANES.contains(&model) {
        5
    } else {
        0
    }
}

/// The folder of the catalogue's pictures.
fn pictures() -> PathBuf {
    if let Some(dir) = larp_core::given::var_os("LARP_SHOP_PICTURES") {
        return PathBuf::from(dir);
    }
    std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.join("catalog"))).unwrap_or_default()
}

/// Only use the listing's own key. In particular the two unassigned
/// pt-*.png garage photos have no proven address-to-key pairing.
fn photo(dir: &Path, folder: &str, key: u32, strict: bool) -> Option<PathBuf> {
    let path = dir.join(folder).join(format!("{key:08x}.png"));
    (strict || path.is_file()).then_some(path)
}

fn inside_photo(dir: &Path, key: u32) -> Option<PathBuf> {
    let path = dir.join("buildings").join(format!("{key:08x}-inside.png"));
    path.is_file().then_some(path)
}

fn empire_summary(key: u32) -> bool {
    crate::shopempire::is_ours(key) && key & 0xfff0 == 0xfff0
}

/// A page may carry a photo. Buttons on it (e.g. extra parking spaces,
/// destination choices and individual packs) don't need separate photos.
fn listing_photo(dir: &Path, folder: &str, key: u32, parent: Option<u32>, strict: bool) -> Option<PathBuf> {
    if crate::shopempire::is_ours(key) {
        if empire_summary(key) {
            return None; // Empire summary
        }
        // The operation's supply and stock rows share its front.
        return photo(dir, "buildings", key & !0xf, strict);
    }
    if let Some(place) = parent {
        if crate::shoppacks::is_customize(key) || crate::business::upgrades::page_of(key).is_some() {
            // A dedicated upgrade shot is optional. The v6 catalogue uses
            // the property's interior, then its front if no interior exists.
            return photo(dir, "buildings", key, false)
                .or_else(|| inside_photo(dir, place))
                .or_else(|| photo(dir, "buildings", place, strict));
        }
        if crate::shoprooms::yacht::is_crew_page(key) || crate::shoprooms::yacht::is_deck_page(key) {
            return photo(dir, "vehicles", key, false);
        }
        return None;
    }
    let optional = key == menu::PANDAMART || key == crate::shoprooms::guards::SUMMARY || crate::shoprooms::bribes::is_ours(key);
    photo(dir, folder, key, strict && !optional)
}

#[test]
fn exact_photo_keys_and_subpage_fallbacks() {
    let dir = Path::new("absent-test-catalog");
    let expected = |key, parent| listing_photo(dir, "buildings", key, parent, true);
    for key in [0x1d28_5cdb, 0x3bb3_ec12, crate::shoprooms::lot::LOT] {
        assert_eq!(expected(key, None), Some(dir.join("buildings").join(format!("{key:08x}.png"))));
        assert_eq!(listing_photo(dir, "buildings", key, None, false), None);
    }
    assert_eq!(expected(crate::shoprooms::lot::MORE, Some(crate::shoprooms::lot::LOT)), None);
    assert_eq!(expected(0xe3e0_fff0, None), None);
    let front = expected(0xe3e0_0000, None);
    assert_eq!(expected(0xe3e0_0001, Some(0xe3e0_0000)), front);
    assert_eq!(expected(0x5550_80ff, Some(0xe3e0_0000)), front);
    assert_eq!(photo(dir, "pets", 0x5054_ff0c, true), Some(dir.join("pets/5054ff0c.png")));
}

/// Gives every catalogue row its group, line and picture (once, after the
/// catalogue is offered).
pub(crate) fn install() {
    let dir = pictures();
    let strict = std::env::var_os("LARP_SHOP_PICTURES_STRICT").is_some();
    let homes: Vec<(u32, &str)> = crate::shopentry::WAYS.iter().filter(|w| crate::shopentry::is_home(w)).map(|w| (w.key, w.name)).collect();
    let mut details = Vec::new();
    // Before the first inventory refresh the phone otherwise supplies a
    // default Buy button, including on actions with no vehicle selected.
    let mut initial = Vec::new();
    for e in menu::catalog() {
        if e.key == med::KEY {
            initial.push((e.key, med::live()));
            details.push((15, Detail {
                key: e.key, group: "Medical cover".into(), icon: ' ', about: med::ABOUT.into(),
                picture: photo(&dir, "insurance", e.key, false), picture2: None,
                parent: None, name: Some(med::NAME.into()),
            }));
            continue;
        }
        if e.key == crate::shopisland::KEY {
            crate::shopisland::details(&dir, &mut details);
            crate::shopisland::live(&mut initial);
            continue;
        }
        if crate::shopisland::upgrade(e.key).is_some() {
            continue;
        }
        if crate::shoppets::is_ours(e.key) {
            crate::shoppets::details(e.key, photo(&dir, "pets", e.key, strict), &mut details);
            continue;
        }
        if let Some(d) = crate::shop::garage_ui::detail(e.key) {
            initial.push((e.key, menu::Live { disabled: true, price: Some("Loading".into()), ..Default::default() }));
            details.push((14, d));
            continue;
        }
        if let Some(car) = crate::shopvalet::vehicle_key(e.key) {
            let (group, action) = if aircraft_spec(car) {
                let group = menu::catalog().iter().find(|entry| entry.key == car).map_or(5, |entry| class_of(&entry.name));
                (group, "Request aircraft")
            } else {
                (0, "Call valet")
            };
            details.push((group, Detail { key: e.key, group: GROUPS[group].0.into(), icon: ' ', about: String::new(), picture: None, parent: Some(car), name: Some(action.into()), picture2: None }));
            continue;
        }
        if e.key == crate::shoprooms::dealer::KEY {
            initial.push((e.key, crate::shoprooms::dealer_truck::live()));
            details.push((16, Detail {
                key: e.key, group: "Arms dealer".into(), icon: ' ',
                about: "The private collection comes to you. Firearms, ammunition, tailored separates and luxury watches. Meet the armored truck on foot. Hold Y by the cab to browse. Pay only for what you buy.".into(),
                picture: photo(&dir, "vehicles", 0x3c1d_32da, strict), picture2: None,
                parent: None, name: Some(e.name.clone()),
            }));
            continue;
        }
        if let Some((about, model)) = crate::shoprooms::rides::detail(e.key) {
            let picture = photo(&dir, "rides", e.key, false).or_else(|| {
                include_str!("vehicles.tsv").lines().filter_map(|line| line.split_once('\t')).find(|(_, name)| name.trim().eq_ignore_ascii_case(model))
                    .and_then(|(key, _)| u32::from_str_radix(key.trim_start_matches("0x"), 16).ok())
                    .and_then(|key| photo(&dir, "vehicles", key, strict))
            });
            details.push((13, Detail { key: e.key, group: GROUPS[13].0.into(), icon: ' ', about: about.into(), picture, parent: None, name: Some(e.name.clone()), picture2: None }));
            continue;
        }
        let mut parent = None;
        let (group, about, folder) = if crate::shopempire::is_ours(e.key) {
            // List the summary and operations, with supplies and upgrades on each page.
            let (summary, op) = (e.key & 0xfff0 == 0xfff0, (e.key >> 4 & 0xfff) as usize);
            if !summary && e.key & 0xf != 0 {
                parent = Some(e.key & !0xf);
            }
            let about = match crate::shopempire::OPS.get(op) {
                Some(o) if !summary => format!(
                    "Load {} here. Buyers pay more for longer deliveries.",
                    o.product
                ),
                _ => "Your operations, their stock, your load and the money owed to you.".to_owned(),
            };
            (9, about, "buildings")
        } else if let Some((home, _, about)) = crate::shopstash::detail(e.key) {
            // A home's "Make it your main home" button (the stash's place).
            parent = Some(home);
            (7, about, "buildings")
        } else if let Some((page, _, about)) = crate::shoppacks::detail(e.key) {
            // A home's Customize button (on the home's page) or one of its
            // packs (on the Customize page). A garage's under Garages.
            parent = Some(page);
            (if crate::shoppacks::of_garage(e.key) { 6 } else { 7 }, about, "buildings")
        } else if crate::shoprooms::cruise::is_ship(e.key) {
            (3, crate::shoprooms::cruise::ABOUT.to_owned(), "vehicles")
        } else if let Some((ship, _, about)) = crate::shoprooms::cruise::pack_detail(e.key).or_else(|| crate::shoprooms::cruise::dest_detail(e.key)) {
            // A cruise ship's pack (a button on its page).
            parent = Some(ship);
            (3, about, "vehicles")
        } else if let Some((yacht, _, about)) = crate::shoprooms::yacht::detail(e.key) {
            // A yacht's Crew button (on the yacht's page) or one of its crew.
            parent = Some(yacht);
            (3, about, "vehicles")
        } else if let Some((business, _, about)) = crate::business::privacy_detail(e.key) {
            // A business's privacy switch (a button on its page).
            parent = Some(business);
            (8, about, "buildings")
        } else if let Some((page, _, about, empire)) = crate::business::upgrades::detail(e.key) {
            // A business's or an operation's Upgrades button (on its page)
            // or one of its upgrades (on the Upgrades page).
            parent = Some(page);
            (if empire { 9 } else { 8 }, about, "buildings")
        } else if let Some((_, about)) = crate::shoprooms::bribes::detail(e.key) {
            // Bribes: clear the wanted level, the police look away (shopbribes.rs).
            (12, about, "bribes")
        } else if e.key == hangar::AIRFIELD {
            initial.push((e.key, menu::Live { disabled: true, price: Some("Loading".into()), ..Default::default() }));
            (6, "Store one of each eligible plane or helicopter. Request free pickup on foot at the Northern Airfield marker. Includes runway access at Vice City Airport.".into(), "buildings")
        } else if let Some((page, _, about)) = crate::shoprooms::lot::detail(e.key) {
            // The parking lot, with the garages (shoplot.rs).
            parent = page;
            (6, about, "buildings")
        } else if let Some((page, _, about)) = crate::shoprooms::guards::detail(e.key) {
            // Bodyguards: the summary and the tiers listed, the dismiss rows
            // as buttons on the summary's page (shopguards.rs).
            parent = page;
            (10, about, "guards")
        } else if e.key == menu::PANDAMART {
            initial.push((e.key, crate::business::company_live(None)));
            (8, crate::business::company_terms(), "buildings")
        } else if let Some(b) = crate::business::BUSINESSES.iter().find(|b| b.key == e.key) {
            let index = crate::business::BUSINESSES.iter().position(|x| x.key == b.key).unwrap();
            initial.push((e.key, menu::Live { facts: business_card_facts(index, None), ..Default::default() }));
            (
                8,
                uppercase_initial(larp_i18n::tr_args(
                    "A {0}. Each full game day pays into BuckMe. Hold Y {1} to collect early.{2}",
                    &[
                        &larp_i18n::tr(b.kind),
                        &crate::business::collect_where_word(b),
                        &if b.partnership() { format!(" {}", larp_i18n::tr("The venue stays open to the public.")) }
                            else if b.privacy { format!(" {}", larp_i18n::tr("You can make it private from this page once you own it.")) }
                            else { String::new() },
                    ],
                )),
                "buildings",
            )
        } else if e.key == crate::shopentry::BELVILLE {
            (7, "A furnished home with a pool and a fenced yard. Hold Y at the front door to enter. Customize it or make it your main home. No garage spaces included.".to_owned(), "buildings")
        } else if e.key == crate::shopentry::EAST_GRACE {
            (7, "A house on Grace Ave in Belville. Hold Y at the front door to enter. No garage spaces included.".to_owned(), "buildings")
        } else if e.key == crate::shopentry::MOTOR_LODGE {
            (7, "A motel room in Port Gellhorn. Hold Y at the door to enter. Room service is available under Customize.".to_owned(), "buildings")
        } else if e.key == crate::shopentry::STAR_POINT {
            (7, "A waterfront home on the west coast. Hold Y at the front doors to go inside.".to_owned(), "buildings")
        } else if e.key == crate::shopentry::CUBA_UPSTAIRS {
            (7, "Take the courtyard stairs to the south apartment. Hold Y at the upstairs door to enter.".to_owned(), "buildings")
        } else if e.key == crate::shopentry::SKY_LOFT {
            (7, "An upper-floor lounge converted into a home. Hold Y at the street pickup west of the tower to go up.".to_owned(), "buildings")
        } else if homes.iter().any(|h| h.0 == e.key) {
            (7, "A home with its own map blip. Hold Y at its door to go in.".to_owned(), "buildings")
        } else if crate::shop::HOUSES.contains(&e.key) {
            (6, "A garage with its own map blip and roller door. Vehicles you buy park in your garages.".to_owned(), "buildings")
        } else if let Some(y) = crate::shoprooms::yacht::yacht_of(e.key) {
            (3, y.about.to_owned(), "vehicles")
        } else {
            let class = class_of(&e.name);
            let about = if matches!(class, 4 | 5) {
                initial.push((e.key, menu::Live { disabled: true, price: Some("Loading".into()), ..Default::default() }));
                if hangar::supported(e.key) {
                    "Northern Airfield & Hangar holds one of each model.".to_owned()
                } else {
                    "This aircraft is too large for the hangar.".to_owned()
                }
            } else {
                format!(
                    "{}. It parks in a free spot in one of your garages and shows in My Vehicles at once.",
                    ["A car", "A motorcycle or bicycle", "A truck, van or service vehicle", "A boat"][class]
                )
            };
            (class, about, "vehicles")
        };
        let picture = listing_photo(&dir, folder, e.key, parent, strict);
        // The names without the panel's prefixes and prices.
        let name = if e.key == hangar::AIRFIELD || e.key == menu::PANDAMART {
            Some(e.name.clone())
        } else if crate::shopempire::is_ours(e.key) {
            let op = (e.key >> 4 & 0xfff) as usize;
            Some(if e.key & 0xfff0 == 0xfff0 { "Summary".to_owned() } else { crate::shopempire::OPS.get(op).map_or_else(String::new, |o| o.name.to_owned()) })
        } else if let Some((_, name, _)) = crate::shoppacks::detail(e.key).or_else(|| crate::shopstash::detail(e.key)).or_else(|| crate::business::privacy_detail(e.key)).or_else(|| crate::shoprooms::yacht::detail(e.key)).or_else(|| crate::shoprooms::cruise::pack_detail(e.key)).or_else(|| crate::shoprooms::cruise::dest_detail(e.key)) {
            Some(name)
        } else {
            crate::business::BUSINESSES.iter().find(|b| b.key == e.key).map(|b| b.name.to_owned()).or_else(|| crate::shoprooms::guards::detail(e.key).map(|d| d.1)).or_else(|| crate::shoprooms::lot::detail(e.key).map(|d| d.1)).or_else(|| crate::business::upgrades::detail(e.key).map(|d| d.1)).or_else(|| crate::shoprooms::bribes::detail(e.key).map(|d| d.0))
        };
        // The broker's line first (shopvoice.rs), the item's own text after it.
        let about = match crate::shopvoice::pitch(e.key, group, name.as_deref().unwrap_or(&e.name)) {
            Some(line) if !matches!(group, 4 | 5) && e.key != hangar::AIRFIELD => format!("{line} {about}"),
            _ => about,
        };
        let picture2 = if folder == "buildings" && parent.is_none() && !empire_summary(e.key) {
            inside_photo(&dir, e.key)
        } else {
            None
        };
        details.push((group, Detail { key: e.key, group: GROUPS[group].0.to_owned(), icon: GROUPS[group].1, about, picture, parent, name, picture2 }));
    }
    // Append navigation after existing actions so purchase and management
    // buttons keep their order, including the lot's parked vehicle browser.
    crate::shop::waypoint::install(&mut details);
    crate::shop::waypoint::live(&mut initial);
    // In the groups' order (the app lists groups in the order of their
    // first detail).
    details.sort_by_key(|(g, _)| *g);
    let found = details.iter().filter(|(_, d)| d.picture.as_ref().is_some_and(|p| p.exists())).count();
    // (The pages that would show "No photo yet": a picture asked, none there.)
    let missing: Vec<String> = details.iter().filter(|(_, d)| d.picture.as_ref().is_some_and(|p| !p.exists())).map(|(_, d)| format!("{:08x} {}", d.key, d.picture.as_ref().and_then(|p| p.file_name()).map_or(String::new(), |f| f.to_string_lossy().into_owned()))).collect();
    tracing::info!("shop phone: {} pages without their photo: {}", missing.len(), missing.join(", "));
    tracing::info!("shop phone: {} rows described, {found} with a picture in {}", details.len(), dir.display());
    let (manager, hidden) = crate::shop::garage_ui::live();
    initial.extend(manager);
    let (pets, pet_hidden) = crate::shoppets::live();
    initial.extend(pets);
    menu::set_hidden_part("pets", pet_hidden);
    menu::set_hidden_part("vehicle_manager", hidden);
    menu::set_live(initial, menu::money_now());
    menu::describe(details.into_iter().map(|(_, d)| d).collect());
    drive();
}

static PRICED: AtomicBool = AtomicBool::new(false);
static NEXT_MS: AtomicU64 = AtomicU64::new(0);

#[cfg(target_os = "linux")]
use larp_loader::win::{GetCurrentProcess, ReadProcessMemory};
#[cfg(windows)]
unsafe extern "system" {
    fn GetCurrentProcess() -> isize;
    fn ReadProcessMemory(process: isize, at: usize, to: *mut u8, len: usize, read: *mut usize) -> i32;
}

fn read(at: usize, len: usize) -> Option<Vec<u8>> {
    if at < 0x1_0000 || at >> 47 != 0 || len == 0 || len > 0x40_0000 {
        return None;
    }
    let mut to = vec![0u8; len];
    let mut got = 0usize;
    // SAFETY: writes at most `len` bytes into `to`; fails, not faults.
    let ok = unsafe { ReadProcessMemory(GetCurrentProcess(), at, to.as_mut_ptr(), len, &mut got) };
    (ok != 0 && got == len).then_some(to)
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    b.get(at..at + 4).map_or(0, |c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
}

fn u64_at(b: &[u8], at: usize) -> u64 {
    b.get(at..at + 8).map_or(0, |c| u64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]]))
}

/// The cash price of item `key` in the cost table at `rows` (0x28-byte
/// rows sorted by key: +0x18 the records, +0x20 their count; a record is
/// 0x30 bytes: +0 cost key, +0x10 currency entries {currency, amount},
/// +0x18 their count; phone-mod\FINDINGS.md 2026-12-11 07:10): the cash
/// record the shop pays with (vehicles' COST_KEY) if there is one, else the
/// largest cash amount of any record.
fn price_in(rows: &[u8], key: u32) -> Option<u64> {
    let n = rows.len() / 0x28;
    let (mut lo, mut hi) = (0usize, n);
    while lo < hi {
        let mid = (lo + hi) / 2;
        let k = u32_at(rows, mid * 0x28);
        if k < key {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    if lo >= n || u32_at(rows, lo * 0x28) != key {
        return None;
    }
    let row = &rows[lo * 0x28..(lo + 1) * 0x28];
    let count = (u32_at(row, 0x20) & 0xffff) as usize;
    let records = read(u64_at(row, 0x18) as usize, count.min(16) * 0x30)?;
    let mut best: Option<u64> = None;
    for r in records.chunks_exact(0x30) {
        let entries = (u32_at(r, 0x18) & 0xffff) as usize;
        let Some(list) = read(u64_at(r, 0x10) as usize, entries.min(8) * 8) else { continue };
        let cash: u64 = list.chunks_exact(8).filter(|e| u32_at(e, 0) == CASH).map(|e| u64::from(u32_at(e, 4))).sum();
        if cash == 0 {
            continue;
        }
        if u32_at(r, 0) == crate::shop::COST_KEY {
            return Some(cash);
        }
        best = Some(best.map_or(cash, |b| b.max(cash)));
    }
    best
}

/// On the script thread (the shop's hook), every few seconds until done:
/// the catalogue's prices from the cost table (the title's, or the shop's
/// longer copy once it lent rows to items the title does not sell).
pub(crate) fn tick(image: usize, handler: usize) {
    if image == 0 {
        return;
    }
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let now = START.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64;
    crate::shopphonepage::tick(image);
    live_tick(image, handler, now);
    if PRICED.load(Ordering::Relaxed) {
        return;
    }
    if now < NEXT_MS.load(Ordering::Relaxed) {
        return;
    }
    NEXT_MS.store(now + 3000, Ordering::Relaxed);
    let Some(base) = read(image + Addr(0xabb_9aa8), 8).map(|b| u64_at(&b, 0) as usize).filter(|&b| b != 0) else { return };
    let Some(head) = read(base + 0x30, 0x10) else { return };
    let (table, count) = (u64_at(&head, 0) as usize, (u32_at(&head, 8) & 0xffff) as usize);
    let Some(rows) = read(table, count * 0x28) else { return };
    // A row the title does not sell is lent the Sultan's or the donor
    // house's cost when it is bought (shop.rs `lend_costs`): that price.
    let car = price_in(&rows, crate::shop::VEHICLE_DONOR);
    let house = price_in(&rows, crate::shop::HOUSE_DONOR);
    let mut prices = Vec::new();
    let (mut lent, mut none) = (0, 0);
    for e in menu::catalog() {
        if crate::shop::garage_ui::is_ours(e.key)
            || crate::shopvalet::vehicle_key(e.key).is_some() || crate::shoprooms::rides::is_ours(e.key)
            || e.key == crate::shoprooms::dealer::KEY {
            continue;
        }
        if e.key == med::KEY {
            prices.push((e.key, u64::from(med::price())));
            continue;
        }
        if let Some(price) = crate::shoppets::price(e.key) {
            prices.push((e.key,u64::from(price)));
            continue;
        }
        if e.key == menu::PANDAMART {
            prices.push((e.key, u64::from(crate::business::company_price())));
            continue;
        }
        if let Some(b) = crate::business::BUSINESSES.iter().find(|b| b.key == e.key) {
            prices.push((e.key, u64::from(b.price())));
            continue;
        }
        // The empire's operations cost their own price; their actions' prices
        // come with their live state.
        if crate::shopempire::is_ours(e.key) {
            if e.key & 0xf == 0 && e.key & 0xfff0 != 0xfff0 {
                if let Some(op) = crate::shopempire::OPS.get((e.key >> 4 & 0xfff) as usize) {
                    prices.push((e.key, op.price().max(0) as u64));
                }
            }
            continue;
        }
        // A home's "Make it your main home" row costs nothing and has no price
        // (run 824: it showed the Sultan's lent $5,400).
        if crate::shopstash::is_ours(e.key) {
            continue;
        }
        // The homes: their own price (shop.rs HOME_PRICES).
        if let Some(p) = crate::shop::home_price(e.key) {
            prices.push((e.key, u64::from(p)));
            continue;
        }
        if let Some(price) = crate::shopconfig::vehicle_price(e.key) {
            prices.push((e.key, u64::from(price)));
            continue;
        }
        // The yachts: the title sells neither; their own price (shopyacht.rs).
        if let Some(y) = crate::shoprooms::yacht::yacht_of(e.key) {
            prices.push((e.key, u64::from(y.price())));
            continue;
        }
        // The cruise ship likewise (shopcruise.rs).
        if crate::shoprooms::cruise::is_ship(e.key) {
            prices.push((e.key, u64::from(crate::shoprooms::cruise::price())));
            continue;
        }
        // The bodyguards: a tier's own fee, never the Sultan's lent price
        // (run 730: a full Doorman page read $5,400).
        if crate::shoprooms::guards::is_ours(e.key) {
            if let Some(fee) = crate::shoprooms::guards::fee_of(e.key) {
                prices.push((e.key, u64::from(fee)));
            }
            continue;
        }
        // The parking lot and its 50 more bays: their own prices.
        if let Some(p) = crate::shoprooms::lot::price_of(e.key) {
            prices.push((e.key, u64::from(p)));
            continue;
        }
        if crate::shoprooms::cruise::is_pack(e.key) || crate::shoprooms::cruise::is_dest(e.key) {
            continue;
        }
        // (A vehicle the title never sells: shopconfig's price, as charged.)
        let own = crate::shop::unsold_price(e.key).map(u64::from).or_else(|| price_in(&rows, e.key));
        // A house with no cash cost (its own takes none, or it is lent the
        // donor house's, which costs nothing: handoffmod.md section 5).
        let donor = if crate::shop::HOUSES.contains(&e.key) { Some(house.unwrap_or(0)) } else { car.map(|_| u64::from(crate::shopconfig::money(crate::shopconfig::K::UNSOLD_VEHICLE))) };
        match own.or(donor) {
            Some(p) => {
                lent += usize::from(own.is_none());
                prices.push((e.key, p));
            }
            None => none += 1,
        }
    }
    tracing::info!("shop phone: prices for {} rows ({lent} at the donor's price, {none} without one; cost table of {count})", prices.len());
    // The boats' own prices (the yachts are priced above the dearest).
    let boats: Vec<String> = menu::catalog().iter().filter(|e| class_of(&e.name) == 3).map(|e| format!("{}={}", e.name, price_in(&rows, e.key).map_or("none".to_owned(), |p| p.to_string()))).collect();
    tracing::info!("shop phone: boat prices (own cash cost): {}", boats.join(" "));
    // Each house's own cash price, or none (then the donor's: free).
    let houses: Vec<String> = crate::shop::HOUSES.iter().map(|k| format!("{k:08x}={}", price_in(&rows, *k).map_or("none".to_owned(), |p| p.to_string()))).collect();
    tracing::info!("shop phone: house prices (own cash cost): {}; donor house {:?}", houses.join(" "), house);
    if !prices.is_empty() {
        PRICED.store(true, Ordering::Relaxed);
    }
    menu::set_prices(prices);
}

// Test plan tokens only. No custom duration or repeat suffix for holds.
fn held_direction(step: &str) -> Option<&'static str> {
    match step {
        "holdright" => Some("RIGHT"),
        "holdleft" => Some("LEFT"),
        "holdup" => Some("UP"),
        "holddown" => Some("DOWN"),
        _ => None,
    }
}

#[test]
fn phone_drive_holds_only_explicit_directions() {
    assert_eq!(held_direction("holdright"), Some("RIGHT"));
    assert_eq!(held_direction("holddown"), Some("DOWN"));
    assert_eq!(held_direction("holdleft"), Some("LEFT"));
    assert_eq!(held_direction("holdup"), Some("UP"));
    for step in ["holdA", "holdy", "holdright*9", "holddown:2000", "RIGHT", "hold"] {
        assert_eq!(held_direction(step), None);
    }
}

/// `LARP_SHOP_PHONE_DRIVE=<steps>` (a test, with `LARP_INPUT_LIVE` and
/// `LARP_CAPTURE`): drives the phone with pad presses written to the live
/// input file, from a thread of its own, and asks for named frames.
/// holdright, holdleft, holdup and holddown hold one direction for 900 ms. Steps,
/// comma separated: `w<s>` wait until that long after the world began;
/// `open` the phone opened into My Vehicles (tried again until the
/// vehicle app's rows are built, at most six times); `Y`, `A`, `B`, `UP`,
/// `DOWN`, `LEFT`, `RIGHT` a press (`DOWN*9` nine); `find:<text>` DOWN
/// until the phone app's row holds the text; `shot:<name>` a frame saved
/// as `ph-<name>.png`; `wait:<s>`.
pub(crate) fn drive() {
    let Ok(plan) = std::env::var("LARP_SHOP_PHONE_DRIVE") else { return };
    let Some(live) = std::env::var_os("LARP_INPUT_LIVE").map(PathBuf::from) else {
        tracing::warn!("phone drive: LARP_INPUT_LIVE is not set; nothing driven");
        return;
    };
    let spawned = std::thread::Builder::new().name("phone drive".into()).spawn(move || {
        let sleep = |s: f32| std::thread::sleep(std::time::Duration::from_secs_f32(s));
        let press_for = |button: &str, ms: u16| {
            let tmp = live.with_extension("tmp");
            if std::fs::write(&tmp, format!("0s press {button} {ms}\n")).is_ok() {
                let _ = std::fs::rename(&tmp, &live);
            }
            // The script reads the file ten times a second. Allow two
            // polls beyond the hold before the next command.
            std::thread::sleep(std::time::Duration::from_millis(u64::from(ms) + 200));
        };
        let press = |button: &str| press_for(button, 150);
        let shot = |name: &str| {
            if let Some(dir) = std::env::var_os("LARP_CAPTURE") {
                let dir = PathBuf::from(dir);
                let tmp = dir.join("now.tmp");
                if std::fs::write(&tmp, format!("ph-{name}")).is_ok() {
                    let _ = std::fs::rename(&tmp, dir.join("now"));
                }
            }
            let (open, level, at) = menu::phone_app();
            tracing::info!("phone drive: shot ph-{name} (phone {:?}, vehicle app {}, phone app open {open} {level} at {at}) {}", menu::screen(), menu::phone(), crate::memscan::values());
            sleep(0.6);
        };
        for step in plan.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            if let Some(s) = step.strip_prefix('w').and_then(|s| s.trim_end_matches('s').parse::<f32>().ok()) {
                loop {
                    match menu::world_ms() {
                        Some(ms) if ms as f32 >= s * 1000.0 => break,
                        _ => sleep(0.25),
                    }
                }
                continue;
            }
            if let Some(s) = step.strip_prefix("wait:").and_then(|s| s.parse::<f32>().ok()) {
                sleep(s);
                continue;
            }
            if let Some(name) = step.strip_prefix("shot:") {
                shot(name);
                continue;
            }
            if let Some(name) = step.strip_prefix("screen:") {
                // The phone's screen flat, as the title drew it (and the
                // shop's page as drawn, if one shows).
                menu::request_screen_dump(&format!("phs-{name}"));
                tracing::info!("phone drive: flat screen phs-{name} asked for ({:?})", menu::screen());
                sleep(1.5);
                continue;
            }
            // The home screen's selection, by difference scan
            // (memscan.rs): the cursor is on <slot> now.
            if let Some(slot) = step.strip_prefix("scan:").and_then(|s| s.parse::<usize>().ok()) {
                sleep(0.5);
                crate::memscan::step(slot);
                continue;
            }
            if let Some(slot) = step.strip_prefix("exact:").and_then(|s| s.parse::<usize>().ok()) {
                sleep(0.5);
                crate::memscan::exact(slot);
                continue;
            }
            if step == "scanend" {
                crate::memscan::end();
                continue;
            }
            if let Some(slot) = step.strip_prefix("scanpoke:").and_then(|s| s.parse::<usize>().ok()) {
                crate::memscan::poke(slot);
                sleep(0.5);
                continue;
            }
            // The native-argument recorder's gate (LARP_NATIVE_ARGS_GATE):
            // open and shut around the moves.
            if step == "gate+" || step == "gate-" {
                if let Some(gate) = std::env::var_os("LARP_NATIVE_ARGS_GATE") {
                    if step == "gate+" {
                        let _ = std::fs::write(&gate, b"open");
                    } else {
                        let _ = std::fs::remove_file(&gate);
                    }
                    tracing::info!("phone drive: native-argument gate {}", if step == "gate+" { "open" } else { "shut" });
                }
                continue;
            }
            if let Some(text) = step.strip_prefix("find:") {
                let text = text.to_lowercase();
                let mut found = false;
                for _ in 0..200 {
                    if menu::phone_app().2.to_lowercase().contains(&text) {
                        found = true;
                        break;
                    }
                    press("DOWN");
                    sleep(0.25);
                }
                tracing::info!("phone drive: find {text}: {}", if found { "there" } else { "NOT found" });
                if !found {
                    // Never run the rest of a test purchase or edit against
                    // whichever unrelated row the search happened to land on.
                    tracing::warn!("phone drive: stopping before input on the wrong listing");
                    return;
                }
                continue;
            }
            // `vrow:<model>`: DOWN as many times as the model's row is from
            // the top of My Vehicles' last list (shop.rs logs the rows).
            if let Some(model) = step.strip_prefix("vrow:") {
                // (The rows carry the low half of the model's 64-bit key, run 655.)
                let at = crate::shop::phone_row_of(crate::shoprooms::mm3(&model.to_ascii_lowercase()) as u32);
                tracing::info!("phone drive: {model}'s row in My Vehicles: {at:?}");
                for _ in 0..at.unwrap_or(0) {
                    press("DOWN");
                    sleep(0.3);
                }
                continue;
            }
            if step == "home" {
                // The phone opened on its home screen (shopphonepage.rs).
                let mut home = false;
                for attempt in 1..=6 {
                    press("UP");
                    sleep(4.0);
                    if menu::screen() == menu::Screen::Home {
                        tracing::info!("phone drive: home screen (attempt {attempt})");
                        home = true;
                        break;
                    }
                    tracing::info!("phone drive: no home screen after attempt {attempt} ({:?}); backing out", menu::screen());
                    for _ in 0..3 {
                        press("B");
                        sleep(0.8);
                    }
                    sleep(2.0);
                }
                if !home {
                    tracing::warn!("phone drive: the phone's home screen did not come; the rest is driven blind");
                }
                continue;
            }
            if step == "reopen" {
                // Back to the home screen and into the vehicle app again,
                // until its list is built anew.
                let mut again = false;
                for attempt in 1..=4 {
                    let before = crate::shop::PHONE_ROWS.load(Ordering::Relaxed);
                    press("B");
                    sleep(2.0);
                    press("A");
                    sleep(3.5);
                    if crate::shop::PHONE_ROWS.load(Ordering::Relaxed) > before {
                        tracing::info!("phone drive: My Vehicles built again (attempt {attempt}, {} rows so far)", crate::shop::PHONE_ROWS.load(Ordering::Relaxed));
                        again = true;
                        break;
                    }
                }
                if !again {
                    tracing::warn!("phone drive: My Vehicles was not built again");
                }
                continue;
            }
            if step == "open" {
                let mut opened = false;
                for attempt in 1..=6 {
                    press("UP");
                    sleep(4.5);
                    press("RIGHT");
                    sleep(1.0);
                    press("A");
                    sleep(4.0);
                    if menu::phone() {
                        tracing::info!("phone drive: My Vehicles open (attempt {attempt})");
                        opened = true;
                        break;
                    }
                    tracing::info!("phone drive: My Vehicles not open after attempt {attempt}; backing out");
                    for _ in 0..3 {
                        press("B");
                        sleep(0.8);
                    }
                    sleep(2.0);
                }
                if !opened {
                    tracing::warn!("phone drive: the phone's vehicle app did not open; the rest is driven blind");
                }
                continue;
            }
            if let Some(button) = held_direction(step) {
                tracing::info!("phone drive: holding {button} for 900 ms");
                press_for(button, 900);
                sleep(0.6);
                continue;
            }
            let (button, times) = step.split_once('*').map_or((step, 1), |(b, n)| (b, n.parse().unwrap_or(1)));
            if !matches!(button, "Y" | "A" | "B" | "X" | "UP" | "DOWN" | "LEFT" | "RIGHT") {
                tracing::warn!("phone drive: step {step} not known; left out");
                continue;
            }
            for _ in 0..times {
                press(button);
                sleep(0.45);
            }
            sleep(0.6);
        }
        tracing::info!("phone drive: all steps done");
    });
    if let Err(e) = spawned {
        tracing::warn!("phone drive: no thread ({e})");
    }
}

const INVENTORY_ID_FROM_PED: Addr = Addr(0x3e8_a2d0);
const COUNT_WITH_ITEMID: Addr = Addr(0x3e8_a820);
static LIVE_NEXT_MS: AtomicU64 = AtomicU64::new(0);

/// The rows' live state for the phone app (owned, takings, the empire's
/// stock), on the script thread: twice a second while the phone's vehicle
/// app or the shop app shows, else every five seconds.
fn live_tick(image: usize, handler: usize, now: u64) {
    if now < LIVE_NEXT_MS.load(Ordering::Relaxed) || menu::catalog().is_empty() {
        return;
    }
    let busy = menu::phone() || menu::phone_app().0;
    LIVE_NEXT_MS.store(now + if busy { 500 } else { 5000 }, Ordering::Relaxed);
    if !crate::modsave::ready() {
        return;
    }
    let money = crate::shopmoney::money;
    // SAFETY: on the hook's script thread, inside a native call; the
    // natives are this image's and only read.
    let (inventory, view, businesses) = unsafe {
        let me = crate::shop::call(handler, &[]);
        if me[0] == 0 && me[1] == 0 {
            return;
        }
        let inventory = crate::shop::call(image + INVENTORY_ID_FROM_PED, &[me[0], me[1]])[0] as u32;
        if inventory & 0xffff_fff0 != 0xc000_0000 {
            return;
        }
        (inventory, crate::shopempire::phone_view(), crate::business::phone_accounts(image))
    };
    let mut live: Vec<(u32, menu::Live)> = Vec::new();
    let homes: Vec<u32> = crate::shopentry::WAYS.iter().filter(|w| crate::shopentry::is_home(w)).map(|w| w.key).collect();
    let mut owned = Vec::new();
    let mut valet_hidden = Vec::new();
    let airfield = hangar::owned();
    let fleet = hangar::aircraft();
    for e in menu::catalog() {
        if e.key == med::KEY {
            live.push((e.key, med::live()));
            continue;
        }
        if crate::shop::garage_ui::is_ours(e.key) || crate::shopvalet::vehicle_key(e.key).is_some()
            || crate::shoprooms::rides::is_ours(e.key) || e.key == crate::shoprooms::dealer::KEY { continue; }
        if crate::shoppets::is_ours(e.key) || crate::shopempire::is_ours(e.key) || crate::business::is_business(e.key) || crate::shoppacks::is_ours(e.key) || crate::shoprooms::yacht::is_ours(e.key) {
            continue;
        }
        if e.key == crate::shopisland::KEY {
            crate::shopisland::live(&mut live);
            continue;
        }
        if crate::shopisland::upgrade(e.key).is_some() {
            continue;
        }
        // The deed and aircraft belong to the save, outside the game's road garages.
        if e.key == hangar::AIRFIELD {
            live.push((e.key, airfield_live(airfield, &fleet, menu::catalog())));
            continue;
        }
        if aircraft_spec(e.key) {
            let (listing, request) = aircraft_live(e.key, airfield, fleet.contains(&e.key));
            if let Some(k) = crate::shopvalet::action_key(e.key) {
                if let Some(button) = request { live.push((k, button)); }
                else { valet_hidden.push(k); }
            }
            live.push((e.key, listing));
            continue;
        }
        // SAFETY: as above.
        let n = if crate::shopentry::is_deed(e.key) {
            i64::from(crate::shopentry::owned(e.key))
        } else {
            unsafe { crate::shop::call(image + COUNT_WITH_ITEMID, &[u64::from(inventory), u64::from(e.key), 0])[0] as i64 }
        };
        if n <= 0 {
            if let Some(k) = crate::shopvalet::action_key(e.key) { valet_hidden.push(k); }
            continue;
        }
        owned.push(e.key);
        let l = if crate::shop::HOUSES.contains(&e.key) || crate::shopentry::is_deed(e.key) {
            let what = if homes.contains(&e.key) { "home" } else { "garage" };
            let mut lines = vec![format!("This {what} is yours.")];
            // SAFETY: as above.
            if let Some((spots, parked)) = garage_cached(now, e.key, || {
                if crate::shopentry::is_deed(e.key) { None }
                else { unsafe { garage_info(image, inventory, e.key, homes.contains(&e.key)) } }
            }) {
                // (Two facts, two rows: run 1092 read "Garage spots  1, vehicles parked: 0".)
                lines.push(format!("Garage spots: {spots}."));
                lines.push(format!("Vehicles parked: {parked}."));
            }
            menu::Live { edit_furniture: homes.contains(&e.key), tag: Some("Owned".into()), lines, button: Some("Owned".into()), disabled: true, price: Some("Owned".into()), ..Default::default() }
        } else {
            // (A yacht's text says how to have it brought: not twice, run 1091.)
            let mut lines = vec![if n > 1 { format!("You own {n} of these.") } else { "You own one of these.".to_owned() }];
            if let Some(k) = crate::shopvalet::action_key(e.key) {
                let mut action = crate::shopvalet::live(e.key);
                lines.append(&mut action.lines);
                live.push((k, action));
            }
            menu::Live {
                tag: Some(if n > 1 { format!("Owned x{n}") } else { "Owned".into() }),
                lines,
                button: Some("Buy another".into()),
                ..Default::default()
            }
        };
        live.push((e.key, l));
    }
    menu::set_hidden_part("valet", valet_hidden);
    live.extend(crate::shoprooms::rides::live());
    live.push((crate::shoprooms::dealer::KEY, crate::shoprooms::dealer_truck::live()));
    let (stores, company) = businesses.map_or_else(
        || (Vec::new(), crate::business::company_live(None)),
        |accounts| (accounts.stores, accounts.company),
    );
    live.push((menu::PANDAMART, company));
    for (index, b) in crate::business::BUSINESSES.iter().enumerate() {
        let status = stores.iter().find(|(key, _, _)| *key == b.key);
        let owned = status.is_some_and(|(_, owned, _)| *owned);
        let takings = status.and_then(|(_, owned, amount)| owned.then_some(*amount));
        live.push((b.key, menu::Live {
            tag: owned.then(|| "Owned".into()),
            facts: business_card_facts(index, takings),
            button: owned.then(|| "Owned".into()),
            disabled: owned,
            price: owned.then(|| "Owned".into()),
            ..Default::default()
        }));
    }
    if let Some(v) = view {
        let mut lines = vec![
            format!("Operations owned: {} of {}.", v.owned, v.ops.len()),
            format!("Stock value: {}.", money(v.value)),
            match &v.load {
                Some(what) => format!("Your load: {what}."),
                None => "Your load: nothing.".to_owned(),
            },
            format!("Owed to you: {}.", money(v.owed)),
            format!("Earned so far: {}.", money(v.earned)),
        ];
        if !v.gate_open {
            lines.push("Opens when you own a business.".to_owned());
        }
        live.push((
            v.summary,
            menu::Live {
                lines,
                // Only a live action is a button (no dead "Nothing owed": the
                // line above says it).
                button: (v.owed > 0).then(|| format!("Collect {}", money(v.owed))),
                disabled: v.owed <= 0,
                price: Some(format!("{} of {}", v.owned, v.ops.len())),
                ..Default::default()
            },
        ));
        let mut local_hidden = Vec::new();
        for op in &v.ops {
            for n in [5, 6] {
                let id = op.key | n;
                if !op.owned || !op.actions.iter().any(|a| a.0 == id) { local_hidden.push(id); }
            }
            let mut l = menu::Live::default();
            let index = (op.key >> 4 & 0xfff) as usize;
            if op.owned {
                l.tag = Some("Owned".into());
                l.button = Some("Owned".into());
                l.disabled = true;
                l.price = Some("Owned".into());
                l.bars = vec![
                    ("Supplies".into(), op.supplies, op.supply_cap, format!("{}/{}", op.supplies, op.supply_cap)),
                    ("Stock".into(), op.stock, op.cap, format!("{}/{}  {}", op.stock, op.cap, money(op.value))),
                ];
                let product = crate::shopempire::OPS.get(index).map_or("units", |o| o.product);
                l.lines = vec![format!("Makes {} {product} per in-game hour while supplies last.", (op.rate * 10.0).round() / 10.0)];
            } else if !v.gate_open {
                l.button = Some("For sale to business owners".into());
                l.tag = Some("Locked".into());
                l.disabled = true;
            }
            l.lines.extend(crate::business::upgrades::op_line(index));
            live.push((op.key, l));
            for (key, what, price, done) in &op.actions {
                // A live action is a button with its price; anything else a
                // line of state (label, value).
                let state = |v: &str| menu::Live { button: Some((*what).to_owned()), tag: Some(v.to_owned()), disabled: true, ..Default::default() };
                let a = match (op.owned, price, done) {
                    (false, _, _) => state("After buying"),
                    (true, _, true) => state(if *what == "Fill supplies" { "Full" } else { "Bought" }),
                    (true, Some(p), false) => menu::Live { button: Some((*what).to_owned()), price: Some(money(*p)), ..Default::default() },
                    (true, None, false) => state("-"),
                };
                live.push((*key, a));
            }
        }
        menu::set_hidden_part("local_sale", local_hidden);
    }
    // The cash (a walk of every stack: every 3 s at most, and at once after
    // the shop's status line changed: a purchase ended).
    static MONEY_AT: AtomicU64 = AtomicU64::new(0);
    static MONEY: AtomicU64 = AtomicU64::new(u64::MAX);
    static STATUS_SEEN: AtomicU64 = AtomicU64::new(0);
    let status = menu::status_number();
    if now >= MONEY_AT.load(Ordering::Relaxed) || STATUS_SEEN.swap(status, Ordering::Relaxed) != status {
        MONEY_AT.store(now + 3000, Ordering::Relaxed);
        // SAFETY: as above.
        let (mine, payable) = unsafe { crate::shopmoney::phone_money(image, inventory) };
        if MONEY.swap(mine as u64, Ordering::Relaxed) != mine as u64 {
            tracing::info!("shop phone: money: the player's {} (the save's own stacks {})", money(mine), money(payable));
        }
    }
    // The homes' packs: buttons on owned homes' pages, hidden for the rest.
    let (packs, hidden) = crate::shoppacks::live();
    live.extend(packs);
    menu::set_hidden_part("packs", hidden);
    let (pets, hidden) = crate::shoppets::live();
    live.extend(pets);
    menu::set_hidden_part("pets", hidden);
    // The businesses' privacy switches, likewise.
    let (privacy, hidden) = crate::business::privacy_live();
    live.extend(privacy);
    menu::set_hidden_part("privacy", hidden);
    // The yachts' crew rows, likewise.
    let (crew, hidden) = crate::shoprooms::yacht::live(&owned);
    live.extend(crew);
    menu::set_hidden_part("crew", hidden);
    // The cruise ship's row once owned (its button to go aboard or ashore)
    // and its packs' buttons, hidden while it is not owned.
    let (cruise, hidden) = crate::shoprooms::cruise::live();
    live.extend(cruise);
    menu::set_hidden_part("cruise", hidden);
    let (manager, hidden) = crate::shop::garage_ui::live();
    live.extend(manager);
    menu::set_hidden_part("vehicle_manager", hidden);
    // The stash's main-home buttons, likewise.
    let (mains, hidden) = crate::shopstash::live();
    live.extend(mains);
    menu::set_hidden_part("stash", hidden);
    // The upgrades: buttons on owned businesses' and operations' pages.
    let (ups, hidden) = crate::business::upgrades::live();
    live.extend(ups);
    menu::set_hidden_part("upgrades", hidden);
    // The bodyguards' rows; dismiss rows of empty slots hidden.
    let (guards, hidden) = crate::shoprooms::guards::live();
    live.extend(guards);
    menu::set_hidden_part("guards", hidden);
    // The parking lot's rows; 50 more bays hidden until it is owned.
    let (lot, hidden) = crate::shoprooms::lot::live();
    live.extend(lot);
    menu::set_hidden_part("lot", hidden);
    // The bribes' price for the stars now and the look-away's time left.
    live.extend(crate::shoprooms::bribes::live());
    crate::shop::waypoint::live(&mut live);
    let payable = MONEY.load(Ordering::Relaxed);
    menu::set_live(live, (payable != u64::MAX).then_some(payable as i64));
}

const GUID_FROM_ITEMID: Addr = Addr(0x3e8_a200);

/// An owned property's garage spots and the vehicles parked in them: its
/// item under the property collection (a mod home: the second one), its
/// holders, their garage items (garage_01/02/03: 1/2/3 spots), their
/// children. None if it is not found.
///
/// # Safety
/// On the hook's script thread, inside a native call.
pub(crate) unsafe fn garage_info(image: usize, inventory: u32, key: u32, home: bool) -> Option<(usize, usize)> {
    // SAFETY: by contract, throughout; the natives only read.
    unsafe {
        let parent = if home { crate::shop::second_collection(image, inventory)? } else { crate::shop::properties() };
        let mut p = [0u32; 16];
        p[..4].copy_from_slice(&parent);
        let mut out = [0u32; 64];
        let ok = crate::shop::call(image + GUID_FROM_ITEMID, &[u64::from(inventory), p.as_mut_ptr() as u64, u64::from(key), u64::from(crate::shop::SLOT_PROPERTY), out.as_mut_ptr() as u64]);
        if ok[0] & 0xff == 0 || out[0] != 0x8000_0000 {
            return None;
        }
        let property = [out[0], out[1], out[2], out[3]];
        let (mut spots, mut parked) = (0, 0);
        for holder in crate::shop::children(image, inventory, property) {
            for g in crate::shop::children(image, inventory, holder.guid) {
                if let Some(n) = crate::shop::player_bays(holder.slot, &g) {
                    spots += n;
                    parked += crate::shop::children(image, inventory, g.guid).len();
                }
            }
        }
        Some((spots, parked))
    }
}

/// `garage_info` read again at most every 5 s per property.
fn garage_cached(now: u64, key: u32, read: impl FnOnce() -> Option<(usize, usize)>) -> Option<(usize, usize)> {
    static CACHE: std::sync::Mutex<Vec<(u32, u64, Option<(usize, usize)>)>> = std::sync::Mutex::new(Vec::new());
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(c) = cache.iter().find(|c| c.0 == key && now < c.1 + 5000) {
        return c.2;
    }
    let v = read();
    cache.retain(|c| c.0 != key);
    cache.push((key, now, v));
    v
}
