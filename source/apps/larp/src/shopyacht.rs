//! Yachts (handoffmod.md 20.2; STRETCH.md section 2): the Calder Yakuruna and
//! the Calder Dibnah sold in PandaMart as vehicle rows (bought into a garage
//! spot as any vehicle, at the prices in [`YACHTS`]), with delivery handled
//! by shopwater.rs after a personal inventory transfer, and a crew
//! (deckhand, bartender, steward) hired from the yacht's page.
//!
//! A child of shoprooms: the crew are people made on the rooms' maker thread
//! through the scripts' Native module's Ped task type, behind the guard on
//! the title's 400-entry script entity table (RESERVE_FOR_GAME), as
//! shopstretch.rs makes them (runs 539-546). They exist only while his yacht
//! is within [`CREW_NEAR`] m, are made again when he comes back, are attached
//! to the yacht at a deck spot (so they stay aboard while it sails) and are
//! never saved. The save keeps which crew he hired (modsave tag `y`).
//!
//! Which yacht is his: the one the mod took to a berth after a delivery, or a
//! yacht of a model he owns whose driver's seat he is in.

use super::{Rooms, call, mm3, place, read, token_of, u64_at, unplace, with_program, TASK_PIN, TASK_UNPIN};
use crate::modaddr::Addr;
use larp_hle::settings::shop as menu;
use std::sync::Mutex;

use crate::shopmoney::{Ask, money};

#[path = "shopwater.rs"]
pub(crate) mod water;

const GET_COORDS: Addr = Addr(0x3c0_9d00);
/// GET_ENTITY_HEADING (entity 2): radians, 0 north, counter-clockwise.
const GET_HEADING: Addr = Addr(0x3c0_9ed0);
const SET_COORDS: Addr = Addr(0x3c1_3760);
const SET_HEADING: Addr = Addr(0x3c1_3b80);
/// SET_ENTITY_ROTATION (entity 2, rotation 2 (x|y, z; radians), order,
/// bool): SET_ENTITY_HEADING does not turn a vehicle (shopphotos.rs, run 251).
const SET_ROTATION: Addr = Addr(0x3c1_4d00);
const DOES_EXIST: Addr = Addr(0x3c0_7510);
const IN_WATER: Addr = Addr(0x3c0_e0a0);
const REQUEST_COLLISION: Addr = Addr(0x446_9e80);
const CREATE_PED: Addr = Addr(0x4bc_8dc0);
const DELETE_PED: Addr = Addr(0x4bc_9280);
/// ATTACH_ENTITY_TO_ENTITY (entity 2, entity 2, bone, offset 2, rotation 2,
/// four flags (unused, soft pinning, collision, is a ped), rotation order).
const ATTACH: Addr = Addr(0x3c0_5b90);
const IS_ATTACHED: Addr = Addr(0x3c0_dc90);
const BLOCK_EVENTS: Addr = Addr(0x4bd_5cb0);
const KEEP_TASK: Addr = Addr(0x4bd_95e0);
const FLEE_ATTRIBUTES: Addr = Addr(0x4bd_8d60);
const SCENARIO_IN_PLACE: Addr = Addr(0x44c_85f0);
const STAND_STILL: Addr = Addr(0x44c_84e0);
const SET_MISSION_ENTITY: Addr = Addr(0x3c1_2f00);
const INVINCIBLE: Addr = Addr(0x3c1_4370);
/// GET_PED_IN_VEHICLE_SEAT (vehicle 2, seat; -1 the driver) -> ped 2.
const PED_IN_SEAT: Addr = Addr(0x4a8_5110);
const SET_BOAT_ANCHOR: Addr = Addr(0x4a8_e620);
const IS_PED_ON_FOOT: Addr = Addr(0x4bd_1280);
/// SET_ENTITY_AS_MISSION_ENTITY (entity 2, bool, bool).
const SET_ENTITY_AS_MISSION_ENTITY: Addr = Addr(0x3c1_2f00);
/// GET_ENTITY_ROTATION (entity 2, order) -> pitch, roll, yaw in degrees;
/// GET_ENTITY_UPRIGHT_VALUE (entity 2) -> 1 level.
const GET_ROTATION: Addr = Addr(0x3c0_a7b0);
/// GET_ENTITY_SPEED (entity 2) -> m/s.
const SPEED: Addr = Addr(0x3c0_a900);
const UPRIGHT: Addr = Addr(0x3c0_aa40);
/// The title's entity -> script handle (entity*, out 16 bytes, 2 = make one).
const ENTITY_HANDLE: Addr = Addr(0x2a_6520);
/// "System.Threading.Tasks.Task`1<RSGS.Core.Ped>".
const PED_TASK: u64 = 0x50c4_00f3_3d4a_0d55;

/// A yacht: its model, its catalogue key (joaat of
/// "vehiclespec_<model>_base_spec_item"), the name the shop shows, its price
/// (the title sells neither: above the Submersible, $5,250,000, the dearest
/// boat it sells; run 655's Boats list), its line, and
/// the crew's deck spots in its frame (forward, right, height of a standing
/// ped's root above the yacht's origin: the deck's height by run 653's map
/// plus 0.92, turn from the bow in degrees), one per role in [`ROLES`] order.
pub(crate) struct Yacht {
    pub(crate) model: &'static str,
    pub(crate) key: u32,
    pub(crate) name: &'static str,
    pub(crate) price: crate::shopconfig::K,
    pub(crate) about: &'static str,
    spots: [[f32; 4]; 3],
    /// Where the player is put aboard: forward, right, a standing ped's root
    /// above the origin (the after deck, R18's map).
    board: [f32; 3],
}

impl Yacht {
    /// Its price (shopconfig's).
    pub(crate) fn price(&self) -> u32 {
        crate::shopconfig::money(self.price)
    }
}

pub(crate) const YACHTS: [Yacht; 2] = [
    Yacht {
        model: "yakuruna",
        key: 0xd7be_a08e,
        name: "Yakuruna yacht",
        price: crate::shopconfig::K::YACHT_YAKURUNA,
        about: "A motor yacht, 28 m long, with decks you can walk on. Open My Vehicles on the phone and choose Request: pick it up at its marker in the water. Once it is yours, a crew and deck furniture can be bought from this page.",
        // The designer's posts (design\yacht-decks.txt, on run 653's deck maps):
        // the foredeck, the cockpit's aft end, the aft deck's port side.
        spots: [[11.6, 0.0, 2.97, 180.0], [-7.5, 0.0, 3.12, 0.0], [-7.8, -1.75, 3.12, 270.0]],
        board: [-6.4, 0.6, 3.2],
    },
    Yacht {
        model: "dibnah",
        key: 0x20be_ddd0,
        name: "Dibnah yacht",
        price: crate::shopconfig::K::YACHT_DIBNAH,
        about: "A motor yacht, 26 m long, with a flybridge and decks you can walk on. Open My Vehicles on the phone and choose Request: pick it up at its marker in the water. Once it is yours, a crew and deck furniture can be bought from this page.",
        // The designer's posts: the foredeck, the after deck, the swim platform.
        spots: [[10.25, 0.0, 2.77, 180.0], [-7.4, 1.25, 2.42, 180.0], [-11.75, 0.0, 1.52, 180.0]],
        board: [-6.4, -0.5, 2.5],
    },
];

/// A crew role: name, ped model, price and line.
struct Role {
    name: &'static str,
    model: &'static str,
    price: crate::shopconfig::K,
    about: &'static str,
}

const ROLES: [Role; 3] = [
    Role { name: "Deckhand", model: "cmp_hotel_m_00", price: crate::shopconfig::K::YACHT_DECKHAND, about: "A deckhand on the after deck, aboard whenever you are near the yacht, at sea too." },
    Role { name: "Bartender", model: "cs_hotel_bartender", price: crate::shopconfig::K::YACHT_BARTENDER, about: "A bartender at the lounge. He pours and does not listen. Hold Y beside him for a drink: {meal} pass and your health fills up." },
    Role { name: "Steward", model: "s_f_x_aa_barstaffformal_00", price: crate::shopconfig::K::YACHT_STEWARD, about: "A steward on the after deck, aboard whenever you are near the yacht, at sea too." },
];
const BARTENDER: usize = 1;

/// A berth: its name and where the yacht lies (x, y, heading in degrees),
/// in open water clear of jetties. The player goes aboard onto its after deck
/// ([`Yacht::board`]) at once and again once it has settled.
struct Berth {
    name: &'static str,
    boat: [f32; 3],
    /// Where he waits while it settles (a jetty near it), if anywhere; else
    /// he is put aboard at once.
    wait: Option<[f32; 4]>,
}

/// Open water (run 651's berth steps: no jetty within 40 m east and north of
/// the Dalton marina's point, none round the Keys point; depth 4.1-4.3 m, the
/// yachts' draft 1.8-2.3 m). Run 663's first Dalton berth lay 1-2 m from a pier
/// and the yacht rested on it bow up (frames 9048, 9434).
const BERTHS: [Berth; 2] = [
    // (Run 663 stood him on this jetty spot; run 666, put on the deck at the
    // moment of the move, lost the yacht a second later.)
    Berth { name: "Dalton Island marina", boat: [-1092.30, -2292.80, 0.0], wait: Some([-1104.19, -2297.34, 2.4, 30.0]) },
    Berth { name: "open water off the Keys", boat: [-2164.20, -5985.00, 90.0], wait: None },
];

/// How long after the move the player is put aboard again (it settles first).
const BOARD_AFTER_MS: u64 = 4000;

/// His yacht's crew are made within this distance and let go beyond FAR.
const CREW_NEAR: f32 = 80.0;
const CREW_FAR: f32 = 160.0;
/// Search radius for the live yacht and fresh personal deliveries.
const DELIVERY_NEAR: f32 = 250.0;
/// A yacht held at a far berth is let go within this of it (m).
const HOLD_NEAR: f32 = 200.0;
/// The bartender's drink line reaches this far (flat).
const DRINK_NEAR: f32 = 2.0;

/// Catalogue keys of the crew rows: 0x5943_0000 | yacht << 8 | role; 0xff a
/// yacht's Crew page.
const KEY_BASE: u32 = 0x5943_0000;
const KEY_MASK: u32 = 0xffff_0000;
const CREW_PAGE: u32 = 0xff;

pub(crate) fn is_ours(key: u32) -> bool {
    key & KEY_MASK == KEY_BASE
}

/// A yacht's Crew page row (not a role on it).
pub(crate) fn is_crew_page(key: u32) -> bool {
    is_ours(key) && key & 0xff == CREW_PAGE
}

/// A yacht's Deck page row (not a pack on it).
pub(crate) fn is_deck_page(key: u32) -> bool {
    is_ours(key) && key & 0xff == DECK_PAGE
}

/// Rows the game's text must not rename (shopnames.rs): the yachts and their
/// crew rows.
pub(crate) fn keep_name(key: u32) -> bool {
    is_ours(key) || YACHTS.iter().any(|y| y.key == key) || super::cruise::is_ours(key)
}

/// The yachts' model keys as the vehicle pool holds them (shoprooms.rs
/// vehicle_within leaves them out).
pub(crate) fn models() -> Vec<u64> {
    YACHTS.iter().map(|y| mm3(y.model)).collect()
}

pub(crate) fn yacht_of(key: u32) -> Option<&'static Yacht> {
    YACHTS.iter().find(|y| y.key == key)
}

fn key(yacht: usize, low: u32) -> u32 {
    KEY_BASE | (yacht as u32) << 8 | low
}

/// What a row of ours is: a yacht's Crew page, its Deck page, a crew role or
/// a deck pack.
#[derive(Clone, Copy, PartialEq)]
enum Item {
    CrewPage,
    DeckPage,
    Role(usize),
    Pack(usize),
}

const DECK_PAGE: u32 = 0xfe;
const PACK_BASE: u32 = 0x10;

fn parts(key: u32) -> Option<(usize, Item)> {
    if !is_ours(key) {
        return None;
    }
    let y = (key >> 8 & 0xff) as usize;
    YACHTS.get(y)?;
    match key & 0xff {
        CREW_PAGE => Some((y, Item::CrewPage)),
        DECK_PAGE => Some((y, Item::DeckPage)),
        r if (r as usize) < ROLES.len() => Some((y, Item::Role(r as usize))),
        p if (PACK_BASE..PACK_BASE + PACKS.len() as u32).contains(&p) && has_pack(y, (p - PACK_BASE) as usize) => Some((y, Item::Pack((p - PACK_BASE) as usize))),
        _ => None,
    }
}

/// Deck packs: a name, its price, its line (design\yacht-decks.txt groups
/// yacht:sun, yacht:dining, yacht:lounge).
struct Pack {
    name: &'static str,
    price: crate::shopconfig::K,
    about: &'static str,
}

const PACKS: [Pack; 3] = [
    Pack { name: "Sun deck", price: crate::shopconfig::K::YACHT_SUN_DECK, about: "Sunbeds for the decks." },
    Pack { name: "Dining table", price: crate::shopconfig::K::YACHT_DINING_TABLE, about: "A dining table on the after deck." },
    Pack { name: "Lounge table", price: crate::shopconfig::K::YACHT_LOUNGE_TABLE, about: "A low table for the lounge seats." },
];

/// The packs' props per yacht: pack, model, place in the yacht's frame (x
/// right, y forward, z the deck's height), heading from the bow (designer's
/// table design\yacht-decks.txt, on run 653's deck maps).
const DECKS: [&[(usize, &str, [f32; 3], f32)]; 2] = [
    &[
        (0, "mint_yacht_sunbed_01a", [-0.15, 8.40, 2.50], 90.0),
        (0, "mint_yacht_sunbed_01a", [-0.75, -5.50, 4.45], 90.0),
        (1, "mint_yacht_dining_table_01a", [0.0, -5.10, 2.20], 90.0),
        (2, "mint_yacht_coffee_table_01d", [0.0, -5.10, 2.20], 90.0),
    ],
    &[
        (0, "mint_yacht_sunbed_01a", [1.05, -6.25, 3.95], 0.0),
        (0, "mint_yacht_sunbed_01a", [1.05, -8.15, 3.95], 0.0),
        (0, "mint_yacht_coffee_table_01b", [-1.10, -8.55, 3.95], 0.0),
        (2, "mint_yacht_coffee_table_01d", [0.0, 7.65, 2.10], 0.0),
    ],
];

/// Packs that share one spot on a yacht: buying one takes the other out
/// (yakuruna's cockpit takes the dining table or the lounge table).
const SHARED: [(usize, usize, usize); 1] = [(0, 1, 2)];

fn has_pack(y: usize, p: usize) -> bool {
    DECKS.get(y).is_some_and(|d| d.iter().any(|x| x.0 == p))
}

fn lower(name: &str) -> String {
    let mut c = name.chars();
    c.next().map_or_else(String::new, |f| f.to_lowercase().collect::<String>() + c.as_str())
}

/// The names the shop shows for the yachts' rows.
pub(crate) fn names() -> Vec<(u32, String)> {
    YACHTS.iter().map(|y| (y.key, y.name.to_owned())).collect()
}

/// The rows for the catalogue: each yacht's Crew page and roles, its Deck
/// page and packs.
pub(crate) fn rows() -> Vec<menu::Entry> {
    let mut v = Vec::new();
    for (i, y) in YACHTS.iter().enumerate() {
        v.push(menu::Entry { key: key(i, CREW_PAGE), name: format!("  {}: crew", y.name) });
        for (r, role) in ROLES.iter().enumerate() {
            v.push(menu::Entry { key: key(i, r as u32), name: format!("  {}: {} {}", y.name, lower(role.name), money(i64::from(crate::shopconfig::money(role.price)))) });
        }
        v.push(menu::Entry { key: key(i, DECK_PAGE), name: format!("  {}: deck", y.name) });
        for (p, pack) in PACKS.iter().enumerate().filter(|(p, _)| has_pack(i, *p)) {
            v.push(menu::Entry { key: key(i, PACK_BASE + p as u32), name: format!("  {}: {} {}", y.name, lower(pack.name), money(i64::from(crate::shopconfig::money(pack.price)))) });
        }
    }
    v
}

/// The phone app's description of a row of ours: the page it is a button
/// of, its name and its text.
pub(crate) fn detail(key: u32) -> Option<(u32, String, String)> {
    let (y, item) = parts(key)?;
    let yacht = &YACHTS[y];
    Some(match item {
        Item::CrewPage => (yacht.key, "Crew".to_owned(), format!("Hire a crew for your {}. They are aboard whenever you are near it and stay hired.", yacht.name)),
        Item::DeckPage => (yacht.key, "Deck".to_owned(), format!("Furniture for the decks of your {}. It is in place whenever you are near the yacht.", yacht.name)),
        Item::Role(r) => (self::key(y, CREW_PAGE), ROLES[r].name.to_owned(), crate::shopconfig::fill(&larp_i18n::tr(ROLES[r].about))),
        Item::Pack(p) => {
            let about = match shared(y, p) {
                Some(o) => format!("{} It takes the {}'s spot: buying it takes the {} out.", PACKS[p].about, lower(PACKS[o].name), lower(PACKS[o].name)),
                None => PACKS[p].about.to_owned(),
            };
            (self::key(y, DECK_PAGE), PACKS[p].name.to_owned(), about)
        }
    })
}

fn shared(y: usize, p: usize) -> Option<usize> {
    SHARED.iter().find(|s| s.0 == y && (s.1 == p || s.2 == p)).map(|s| if s.1 == p { s.2 } else { s.1 })
}

/// Hired crew and bought packs per yacht (a bit each), and the yachts owned
/// (the phone's last count), shared by the menu's thread and the script
/// threads.
struct Hired {
    bits: [u8; 2],
    decks: [u8; 2],
    owned: Vec<u32>,
}

static HIRED: Mutex<Hired> = Mutex::new(Hired { bits: [0; 2], decks: [0; 2], owned: Vec::new() });

fn hired(y: usize, r: usize) -> bool {
    HIRED.lock().unwrap_or_else(|e| e.into_inner()).bits.get(y).is_some_and(|b| b & 1 << r != 0)
}

fn bought(y: usize, p: usize) -> bool {
    HIRED.lock().unwrap_or_else(|e| e.into_inner()).decks.get(y).is_some_and(|b| b & 1 << p != 0)
}

fn owned(y: usize) -> bool {
    HIRED.lock().unwrap_or_else(|e| e.into_inner()).owned.contains(&YACHTS[y].key)
}

/// Lines for the mod's state file: `y <yacht key> <role bits> <pack bits>`.
pub(crate) fn save_lines() -> Vec<String> {
    let h = HIRED.lock().unwrap_or_else(|e| e.into_inner());
    YACHTS.iter().enumerate().filter(|(i, _)| h.bits[*i] != 0 || h.decks[*i] != 0).map(|(i, y)| format!("y {:08x} {:x} {:x}", y.key, h.bits[i], h.decks[i])).collect()
}

/// The crew and packs from a save's state lines (none without a line).
pub(crate) fn restore(lines: &[String]) {
    let mut h = HIRED.lock().unwrap_or_else(|e| e.into_inner());
    h.owned.clear();
    h.bits = [0; 2];
    h.decks = [0; 2];
    for l in lines {
        let mut it = l.split_whitespace();
        if it.next() != Some("y") {
            continue;
        }
        let (Some(k), Some(b)) = (it.next().and_then(|k| u32::from_str_radix(k, 16).ok()), it.next().and_then(|b| u8::from_str_radix(b, 16).ok())) else { continue };
        let d = it.next().and_then(|d| u8::from_str_radix(d, 16).ok()).unwrap_or(0);
        if let Some(i) = YACHTS.iter().position(|y| y.key == k) {
            h.bits[i] = b & 0b111;
            h.decks[i] = d & 0b111;
        }
    }
    tracing::info!("yacht: crew restored: {:?}, deck packs {:?}", h.bits, h.decks);
}

/// The rows' live state and the keys to hide (yachts not owned); `owned`
/// are the catalogue keys the player owns now.
pub(crate) fn live(owned: &[u32]) -> (Vec<(u32, menu::Live)>, Vec<u32>) {
    HIRED.lock().unwrap_or_else(|e| e.into_inner()).owned = owned.to_vec();
    let mut live = Vec::new();
    let mut hidden = Vec::new();
    // A crew or deck row being paid for shows so, and takes no second press
    // (the owner's first play: three presses on one lounge table).
    let paying: Vec<u32> = {
        let b = BUYING.lock().unwrap_or_else(|e| e.into_inner());
        b.asked.into_iter().chain(b.job.map(|j| j.1)).collect()
    };
    let busy = |k: u32| paying.contains(&k).then(|| menu::Live { button: Some("Paying".into()), disabled: true, ..Default::default() });
    for (y, yacht) in YACHTS.iter().enumerate() {
        let packs: Vec<usize> = (0..PACKS.len()).filter(|&p| has_pack(y, p)).collect();
        if !owned.contains(&yacht.key) {
            hidden.extend([key(y, CREW_PAGE), key(y, DECK_PAGE)]);
            hidden.extend((0..ROLES.len()).map(|r| key(y, r as u32)));
            hidden.extend(packs.iter().map(|p| key(y, PACK_BASE + *p as u32)));
            continue;
        }
        let have = (0..ROLES.len()).filter(|&r| hired(y, r)).count();
        live.push((key(y, CREW_PAGE), menu::Live { button: Some("Crew".into()), price: Some(format!("{have} of {} hired", ROLES.len())), ..Default::default() }));
        for (r, role) in ROLES.iter().enumerate() {
            let l = if let Some(l) = busy(key(y, r as u32)) {
                l
            } else if hired(y, r) {
                menu::Live { button: Some(role.name.to_owned()), tag: Some("Hired".into()), disabled: true, ..Default::default() }
            } else {
                menu::Live { button: Some(larp_i18n::tr_args("Hire {0}", &[&lower(role.name)])), price: Some(money(i64::from(crate::shopconfig::money(role.price)))), ..Default::default() }
            };
            live.push((key(y, r as u32), l));
        }
        let got = packs.iter().filter(|&&p| bought(y, p)).count();
        live.push((key(y, DECK_PAGE), menu::Live { button: Some("Deck".into()), price: Some(format!("{got} of {} in place", packs.len())), ..Default::default() }));
        for &p in &packs {
            let l = if let Some(l) = busy(key(y, PACK_BASE + p as u32)) {
                l
            } else if bought(y, p) {
                menu::Live { button: Some(PACKS[p].name.to_owned()), tag: Some("In place".into()), disabled: true, ..Default::default() }
            } else {
                menu::Live { button: Some(larp_i18n::tr_args("Buy {0}", &[&lower(PACKS[p].name)])), price: Some(money(i64::from(crate::shopconfig::money(PACKS[p].price)))), ..Default::default() }
            };
            live.push((key(y, PACK_BASE + p as u32), l));
        }
    }
    (live, hidden)
}

/// A purchase asked for and not yet started, and one being paid (its ticket).
struct Buying {
    asked: Option<u32>,
    job: Option<(u64, u32)>,
}

static BUYING: Mutex<Buying> = Mutex::new(Buying { asked: None, job: None });

fn price_of(item: Item) -> u32 {
    match item {
        Item::Role(r) => crate::shopconfig::money(ROLES[r].price),
        Item::Pack(p) => crate::shopconfig::money(PACKS[p].price),
        _ => 0,
    }
}

fn name_of(item: Item) -> String {
    match item {
        Item::Role(r) => lower(ROLES[r].name),
        Item::Pack(p) => lower(PACKS[p].name),
        _ => String::new(),
    }
}

/// The shop's menu asked for row `key`: checked, then charged on the next
/// tick of the script thread.
pub(crate) fn ask(key: u32) {
    let Some((y, item)) = parts(key) else { return };
    let yacht = &YACHTS[y];
    let text = match item {
        Item::CrewPage => {
            let list: Vec<String> = ROLES.iter().enumerate().map(|(r, x)| if hired(y, r) { format!("{} hired", lower(x.name)) } else { format!("{} {}", lower(x.name), money(i64::from(crate::shopconfig::money(x.price)))) }).collect();
            Some(format!("{} crew: {}.", yacht.name, list.join(", ")))
        }
        Item::DeckPage => {
            let list: Vec<String> = PACKS.iter().enumerate().filter(|(p, _)| has_pack(y, *p)).map(|(p, x)| if bought(y, p) { format!("{} in place", lower(x.name)) } else { format!("{} {}", lower(x.name), money(i64::from(crate::shopconfig::money(x.price)))) }).collect();
            Some(format!("{} deck: {}.", yacht.name, list.join(", ")))
        }
        _ if !owned(y) => Some(format!("Buy the {} first.", yacht.name)),
        Item::Role(r) if hired(y, r) => Some(format!("Your {} already has a {}.", yacht.name, lower(ROLES[r].name))),
        Item::Pack(p) if bought(y, p) => Some(format!("The {} is already on your {}.", lower(PACKS[p].name), yacht.name)),
        _ => None,
    };
    if let Some(t) = text {
        tracing::info!("yacht: {key:#x} asked: {t}");
        menu::status(t);
        return;
    }
    let mut b = BUYING.lock().unwrap_or_else(|e| e.into_inner());
    if b.asked.is_some() || b.job.is_some() {
        tracing::info!("yacht: {key:#x} asked while another purchase is in progress");
        menu::status("Another purchase is in progress. Try again in a moment.");
        return;
    }
    b.asked = Some(key);
    menu::status_args("Paying {0} for the {1} on your {2}.", &[&money(i64::from(price_of(item))), &name_of(item), &yacht.name]);
}

const INVENTORY_ID_FROM_PED: Addr = Addr(0x3e8_a2d0);

/// Starts an asked purchase and settles a paid one (the shop's hook, a
/// script thread; `original` is PLAYER_PED_ID's handler as it was).
///
/// # Safety
/// As `shop::call`: inside a native call on a script thread of `image`.
pub(crate) unsafe fn buy_tick(image: usize, original: usize) {
    let mut b = BUYING.lock().unwrap_or_else(|e| e.into_inner());
    if b.asked.is_none() && b.job.is_none() {
        return;
    }
    // SAFETY: by contract.
    let inventory = unsafe {
        let me = crate::shop::call(original, &[]);
        crate::shop::call(image + INVENTORY_ID_FROM_PED, &[me[0], me[1]])[0] as u32
    };
    if let (Some(key), None) = (b.asked, b.job) {
        b.asked = None;
        let Some((_, item)) = parts(key) else { return };
        // SAFETY: by contract.
        match unsafe { crate::shopmoney::start(image, inventory, Ask::Charge(price_of(item)), "a yacht's crew or deck") } {
            Ok(t) => b.job = Some((t, key)),
            Err(e) => {
                tracing::info!("yacht: the {} not bought: {e}", name_of(item));
                menu::status_args("The {0} not bought. {1}", &[&name_of(item), &e]);
            }
        }
        return;
    }
    let Some((ticket, key)) = b.job else { return };
    let Some(o) = crate::shopmoney::take(ticket) else { return };
    b.job = None;
    let Some((y, item)) = parts(key) else { return };
    if !o.charged() {
        tracing::warn!("yacht: the {} for the {} not charged: {o:?}", name_of(item), YACHTS[y].name);
        menu::status_args("The {0} not bought. {1}.", &[&name_of(item), &o.why()]);
        return;
    }
    let mut gone = String::new();
    {
        let mut h = HIRED.lock().unwrap_or_else(|e| e.into_inner());
        match item {
            Item::Role(r) => h.bits[y] |= 1 << r,
            Item::Pack(p) => {
                if let Some(other) = shared(y, p).filter(|&q| h.decks[y] & 1 << q != 0) {
                    h.decks[y] &= !(1 << other);
                    gone = format!(" The {} is gone.", lower(PACKS[other].name));
                }
                h.decks[y] |= 1 << p;
            }
            _ => {}
        }
    }
    tracing::info!("yacht: {} bought for the {} for {} (cash {} -> {})", name_of(item), YACHTS[y].name, money(i64::from(price_of(item))), money(o.before), money(o.after));
    let what = if matches!(item, Item::Role(_)) { "Hired a" } else { "Bought the" };
    menu::status_args("{0} {1} for your {2} for {3}.{4}", &[&what, &name_of(item), &YACHTS[y].name, &money(i64::from(price_of(item))), &gone]);
}

// ---------------------------------------------------------------------------
// In the world (the rooms' maker thread).

/// A crew member being made or made.
struct Mate {
    role: usize,
    task: usize,
    holder: [u64; 4],
    since: u64,
    entity: [u64; 2],
    thread: u32,
    set_up: bool,
}

/// A deck prop asked of the rooms' maker (a test prop of theirs, kept until
/// let go): its pack, model, the place it was asked at (to find it), its
/// place in the yacht's frame and heading, and whether it is attached.
struct Decor {
    pack: usize,
    model: u64,
    at: [f32; 3],
    off: [f32; 3],
    heading: f32,
    attached: bool,
}

#[derive(Default)]
struct World {
    generation: u64,
    /// His yacht: its handle, its index in YACHTS.
    his: Option<([u64; 2], usize)>,
    /// A yacht just moved to a berth: handle, index, when, the next check,
    /// whether he still goes aboard.
    settle: Option<([u64; 2], usize, u64, u8, bool)>,
    /// His yacht held still at a berth he is far from (its water and the
    /// shore there are not live), and that berth's spot; let go when he comes
    /// within HOLD_NEAR. (README limit: moved while he drove, it came to rest
    /// beside the marina.)
    held: Option<([u64; 2], [f32; 2])>,
    decor: Vec<Decor>,
    /// Pool entries already logged in this scan area.
    seen: Vec<usize>,
    crew: Vec<Mate>,
    next_scan: u64,
    /// A line to show until (ms).
    notice: Option<(String, u64)>,
}

static WORLD: Mutex<World> = Mutex::new(World { generation: 0, his: None, settle: None, held: None, decor: Vec::new(), seen: Vec::new(), crew: Vec::new(), next_scan: 0, notice: None });

pub(super) fn is_mod_actor(ped: [u64; 2]) -> bool {
    super::staff::protected_by(&WORLD, |w| w.crew.iter().any(|m| m.entity == ped))
}

impl World {
    fn for_save(&mut self, generation: u64) {
        if self.generation != generation {
            *self = Self { generation, ..Self::default() };
        }
    }
}

/// His yacht's handle while it is in the world (the bodyguards stay ashore
/// while he is aboard it; guard engineer, 2026-12-12).
pub(crate) fn his_yacht() -> Option<[u64; 2]> {
    WORLD.lock().unwrap_or_else(|e| e.into_inner()).his.map(|h| h.0)
}

/// joaat, the hash of scenario names (as script_hashes.tsv lists them).
fn joaat(text: &str) -> u32 {
    let mut h: u32 = 0;
    for c in text.to_ascii_lowercase().bytes() {
        h = h.wrapping_add(u32::from(c));
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h.wrapping_add(h << 15)
}

fn f(v: f32) -> u64 {
    u64::from(v.to_bits())
}

fn flat(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

/// A point of the yacht's frame (forward, right, up) in the world.
fn on_boat(o: [f32; 3], h: f32, p: [f32; 3]) -> [f32; 3] {
    let (fw, rt) = ([-h.sin(), h.cos()], [h.cos(), h.sin()]);
    [o[0] + fw[0] * p[0] + rt[0] * p[1], o[1] + fw[1] * p[0] + rt[1] * p[1], o[2] + p[2]]
}

/// On the maker thread, with the world begun (shoprooms' step).
///
/// # Safety
/// As `call`, on the rooms' maker thread.
pub(super) unsafe fn tick(image: usize, me: [u64; 2], s: &mut Rooms, now: u64) {
    if !crate::modsave::ready() {
        return;
    }
    let Some(maker) = s.maker else { return };
    let mut w = WORLD.lock().unwrap_or_else(|e| e.into_inner());
    w.for_save(crate::modsave::generation());
    // SAFETY: by contract, throughout.
    unsafe {
        let pos = unplace(&call(image + GET_COORDS, &[me[0], me[1], 1]));
        if now >= w.next_scan {
            w.next_scan = now + 1000;
            scan(image, me, pos, &mut w);
        }
        crew(image, pos, maker, &mut w, now);
        decor(image, pos, s, &mut w, now);
        drink(image, me, pos, &mut w, now);
        if let Some(world) = menu::world_ms() {
            tests(image, me, s, &mut w, world, now);
        }
    }
}

/// TASK_WARP_PED_INTO_VEHICLE (ped 2, vehicle 2, seat), as shopstretch.rs
/// (tests only).
const INTO_VEHICLE: Addr = Addr(0x4bf_8ea0);
/// IS_ENTITY_A_MISSION_ENTITY (entity 2) -> bool.
const IS_MISSION_ENTITY: Addr = Addr(0x3c0_d820);
/// GET_ENTITY_POPULATION_TYPE (entity 2) -> type.
const POPULATION_TYPE: Addr = Addr(0x3c0_a5a0);
/// GET_ENTITY_SCRIPT (entity 2) -> the owning script's hash (0: none).
const ENTITY_SCRIPT: Addr = Addr(0x3c0_a820);
/// CLEAR_PED_TASKS_IMMEDIATELY (ped 2, 0, 0) (as shopcruise.rs): out of a
/// vehicle at once.
const CLEAR_NOW: Addr = Addr(0x44b_d5c0);
/// IS_PED_IN_ANY_VEHICLE (ped 2, at all, 0, 0) -> bool (as shopguards.rs).
const IN_ANY_VEHICLE: Addr = Addr(0x4bf_5e90);
/// SET_VEHICLE_FORWARD_SPEED (vehicle 2, speed, 0) (as shopcruise.rs).
const FORWARD_SPEED: Addr = Addr(0x4a9_33c0);
/// SET_VEHICLE_ENGINE_ON (vehicle 2, on, instantly, disable auto start).
const ENGINE_ON: Addr = Addr(0x4a9_3160);

/// Test switches (all `<step>@<world s>|...`, off unless set):
/// - `LARP_YACHT_CREW=<model>:<role>`: a role (0 deckhand, 1 bartender, 2
///   steward) hired, or `p<n>` a deck pack (0 sun deck, 1 dining table, 2
///   lounge table) bought, as the yacht's page would;
/// - `LARP_YACHT_TEST=board|bar|cam:fwd,right,up[,fov]|shot:<name>|camoff`:
///   the player put in his yacht's driver's seat; put 1 m in front of the
///   bartender facing him; a script camera at that point of the yacht's frame
///   pointed at the yacht; a frame (named, with the crew's places logged);
///   the game's camera back.
///
/// # Safety
/// As `call`, on the maker thread.
unsafe fn tests(image: usize, me: [u64; 2], s: &mut Rooms, w: &mut World, world: u64, now: u64) {
    static DONE: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let steps = |name: &str| -> Vec<(String, u64)> {
        super::switch(name).map_or_else(Vec::new, |v| {
            v.split('|').filter_map(|g| g.rsplit_once('@').and_then(|(a, t)| Some((a.trim().to_owned(), (t.trim().trim_start_matches('w').parse::<f64>().ok()? * 1000.0) as u64)))).collect()
        })
    };
    // `push:<m/s>:<s>` running (CRUISE-SHIP-REAL.md E6: is a standing player
    // carried by a moving boat?): his yacht's forward speed set every call,
    // and once a second his place in the yacht's frame and its speed.
    static PUSH: Mutex<Option<(f32, u64, u64)>> = Mutex::new(None);
    {
        let mut push = PUSH.lock().unwrap_or_else(|e| e.into_inner());
        if let (Some((speed, until, next)), Some((v, y))) = (*push, w.his) {
            // SAFETY: by contract; his live yacht.
            unsafe {
                if world > until {
                    *push = None;
                    tracing::info!("yacht test: push ended");
                } else {
                    call(image + FORWARD_SPEED, &[v[0], v[1], f(speed), 0]);
                    if world >= next {
                        let o = unplace(&call(image + GET_COORDS, &[v[0], v[1], 1]));
                        let hd = f32::from_bits(call(image + GET_HEADING, &[v[0], v[1]])[0] as u32);
                        let p = unplace(&call(image + GET_COORDS, &[me[0], me[1], 1]));
                        let (dx, dy) = (p[0] - o[0], p[1] - o[1]);
                        let fwd = -hd.sin() * dx + hd.cos() * dy;
                        let right = hd.cos() * dx + hd.sin() * dy;
                        let sp = f32::from_bits(call(image + SPEED, &[v[0], v[1]])[0] as u32);
                        tracing::info!("yacht test: push: the {} at ({:.1} {:.1}) speed {sp:.1} m/s; the player at forward {fwd:.2} right {right:.2} up {:.2} of it, in water {}", YACHTS[y].name, o[0], o[1], p[2] - o[2], call(image + IN_WATER, &[me[0], me[1]])[0] & 0xff);
                        *push = Some((speed, until, world + 1000));
                    }
                }
            }
        }
    }
    let mut done = DONE.lock().unwrap_or_else(|e| e.into_inner());
    for (k, (step, at)) in steps("LARP_YACHT_CREW").into_iter().enumerate() {
        let id = format!("crew{k}");
        if world < at || done.contains(&id) {
            continue;
        }
        done.push(id);
        let Some((model, role)) = step.split_once(':') else { continue };
        // `<model>:<role n>` or `<model>:p<pack n>`.
        let low = match role.strip_prefix('p') {
            Some(p) => p.parse::<u32>().ok().map(|p| PACK_BASE + p),
            None => role.parse::<u32>().ok(),
        };
        if let (Some(y), Some(low)) = (YACHTS.iter().position(|y| y.model == model), low) {
            tracing::info!("yacht test: buy {role} for the {}", YACHTS[y].name);
            ask(key(y, low));
        }
    }
    // SAFETY: by contract, throughout.
    unsafe {
        for (k, (step, at)) in steps("LARP_YACHT_TEST").into_iter().enumerate() {
            let id = format!("test{k}");
            if world < at || done.contains(&id) {
                continue;
            }
            done.push(id);
            let Some((v, y)) = w.his else {
                tracing::warn!("yacht test: {step}: no yacht of his known");
                continue;
            };
            let o = unplace(&call(image + GET_COORDS, &[v[0], v[1], 1]));
            let h = f32::from_bits(call(image + GET_HEADING, &[v[0], v[1]])[0] as u32);
            match step.split_once(':').map_or((step.as_str(), ""), |(a, b)| (a, b)) {
                ("deck", _) => {
                    // On the after deck, 1.5 m toward the bow from the
                    // bartender's post, facing the bow.
                    let sp = YACHTS[y].spots[BARTENDER];
                    let p = on_boat(o, h, [sp[0] + 1.5, sp[1], sp[2]]);
                    let q = place(p);
                    call(image + SET_COORDS, &[me[0], me[1], q[0], q[1], 0, 0, 0, 0, 0]);
                    call(image + SET_HEADING, &[me[0], me[1], f(h.to_degrees())]);
                    crate::shophud::note_jump();
                    tracing::info!("yacht test: deck: the player put on the {}'s after deck at ({:.2} {:.2} {:.2})", YACHTS[y].name, p[0], p[1], p[2]);
                }
                ("push", rest) => {
                    let n: Vec<f32> = rest.split(':').filter_map(|x| x.trim().parse().ok()).collect();
                    let (speed, secs) = (n.first().copied().unwrap_or(6.0), n.get(1).copied().unwrap_or(30.0));
                    call(image + SET_BOAT_ANCHOR, &[v[0], v[1], 0]);
                    *PUSH.lock().unwrap_or_else(|e| e.into_inner()) = Some((speed, world + (secs * 1000.0) as u64, world));
                    tracing::info!("yacht test: push: the {} pushed at {speed} m/s for {secs} s, nobody at its wheel", YACHTS[y].name);
                }
                ("board", _) => {
                    call(image + INTO_VEHICLE, &[me[0], me[1], v[0], v[1], u64::from(u32::MAX)]);
                    call(image + SET_BOAT_ANCHOR, &[v[0], v[1], 0]);
                    call(image + ENGINE_ON, &[v[0], v[1], 1, 1, 0]);
                    tracing::info!("yacht test: board: the player put in the {}'s driver's seat", YACHTS[y].name);
                }
                ("bar", _) => match w.crew.iter().find(|m| m.role == BARTENDER && m.entity != [0; 2]) {
                    Some(m) => {
                        let b = unplace(&call(image + GET_COORDS, &[m.entity[0], m.entity[1], 1]));
                        // 1.1 m toward the bow from his post, on the deck (his
                        // post's height: a standing ped's root).
                        let sp = YACHTS[y].spots[BARTENDER];
                        let p = on_boat(o, h, [sp[0] + 1.1, sp[1], sp[2]]);
                        let q = place(p);
                        call(image + SET_COORDS, &[me[0], me[1], q[0], q[1], 0, 0, 0, 0, 0]);
                        let face = (-(b[0] - p[0])).atan2(b[1] - p[1]).to_degrees().rem_euclid(360.0);
                        call(image + SET_HEADING, &[me[0], me[1], f(face)]);
                        crate::shophud::note_jump();
                        tracing::info!("yacht test: bar: the player put at ({:.2} {:.2} {:.2}), the bartender at ({:.2} {:.2} {:.2})", p[0], p[1], p[2], b[0], b[1], b[2]);
                    }
                    None => tracing::warn!("yacht test: bar: no bartender aboard"),
                },
                ("cam", rest) => {
                    let n: Vec<f32> = rest.split(',').filter_map(|x| x.trim().parse().ok()).collect();
                    if n.len() >= 3 {
                        let from = on_boat(o, h, [n[0], n[1], n[2]]);
                        // `cam:fwd,right,up,fov,look fwd,look right,look up`: a point
                        // of the yacht to look at (else its origin 3 m up).
                        let look = if n.len() >= 7 { on_boat(o, h, [n[4], n[5], n[6]]) } else { [o[0], o[1], o[2] + 3.0] };
                        let ok = super::cam_point(image, s, from, look, n.get(3).copied().unwrap_or(55.0));
                        tracing::info!("yacht test: camera {ok} at ({:.1} {:.1} {:.1}) (forward {} right {} up {} of the {}), its origin ({:.1} {:.1} {:.1})", from[0], from[1], from[2], n[0], n[1], n[2], YACHTS[y].name, o[0], o[1], o[2]);
                    }
                }
                ("shot", name) => {
                    let crew: Vec<String> = w.crew.iter().filter(|m| m.entity != [0; 2]).map(|m| {
                        let p = unplace(&call(image + GET_COORDS, &[m.entity[0], m.entity[1], 1]));
                        format!("{} ({:.1} {:.1} {:.1}) attached {}", ROLES[m.role].name, p[0], p[1], p[2], call(image + IS_ATTACHED, &[m.entity[0], m.entity[1]])[0] & 0xff)
                    }).collect();
                    let speed = f32::from_bits(call(image + SPEED, &[v[0], v[1]])[0] as u32);
                    tracing::info!("yacht test: shot {name}: the {} at ({:.1} {:.1} {:.1}) heading {:.0}, speed {speed:.1} m/s; crew: {}", YACHTS[y].name, o[0], o[1], o[2], h.to_degrees(), crew.join(", "));
                    super::shot(&format!("yacht {name}"));
                }
                // His yacht (and him at its wheel) moved to open water there,
                // bow to h degrees.
                ("berth", n) => match n.trim().parse::<usize>().ok().filter(|&n| n < BERTHS.len()) {
                    Some(n) => to_berth(image, me, w, v, y, n),
                    None => tracing::warn!("yacht test: {step}: no such berth"),
                },
                ("sea", rest) => {
                    let n: Vec<f32> = rest.split(',').filter_map(|x| x.trim().parse().ok()).collect();
                    if n.len() >= 3 {
                        let q = place([n[0], n[1], 0.5]);
                        call(image + REQUEST_COLLISION, &[q[0], q[1]]);
                        call(image + SET_COORDS, &[v[0], v[1], q[0], q[1], 0, 0, 0, 0, 0]);
                        let r = place([0.0, 0.0, n[2].to_radians()]);
                        call(image + SET_ROTATION, &[v[0], v[1], r[0], r[1], 2, 1]);
                        call(image + SET_BOAT_ANCHOR, &[v[0], v[1], 0]);
                        tracing::info!("yacht test: sea: the {} moved to ({:.1} {:.1}) heading {:.0}", YACHTS[y].name, n[0], n[1], n[2]);
                    }
                }
                ("save", _) => {
                    crate::shophome::ask_save();
                    tracing::info!("yacht test: a save asked ($1 out)");
                }
                ("camoff", _) => {
                    super::cam_off(image, s);
                    tracing::info!("yacht test: the game's camera back");
                }
                _ => tracing::warn!("yacht test: {step} not understood"),
            }
        }
    }
    let _ = now;
}

/// Recognize the driver and reacquire a settled berth after streaming.
/// A matching model by itself must never move a boat or the player.
///
/// # Safety
/// As `call`.
unsafe fn scan(image: usize, me: [u64; 2], pos: [f32; 3], w: &mut World) {
    // SAFETY: by contract, throughout.
    unsafe {
        if let Some((h, _)) = w.his {
            if call(image + DOES_EXIST, &[h[0], h[1]])[0] & 0xff == 0 {
                tracing::info!("yacht: his yacht is gone (stored or deleted)");
                w.his = None;
            }
        }
        if let Some((h, at)) = w.held {
            if call(image + DOES_EXIST, &[h[0], h[1]])[0] & 0xff == 0 {
                w.held = None;
            } else if flat(pos, [at[0], at[1], 0.0]) < HOLD_NEAR {
                let q = place([at[0], at[1], 0.5]);
                call(image + REQUEST_COLLISION, &[q[0], q[1]]);
                call(image + super::FREEZE_ENTITY_POSITION, &[h[0], h[1], 0]);
                let o = unplace(&call(image + GET_COORDS, &[h[0], h[1], 1]));
                tracing::info!("yacht: held at its berth until he came near: let go at ({:.1} {:.1} {:.2}), he is {:.0} m off", o[0], o[1], o[2], flat(pos, o));
                w.held = None;
            }
        }
        // A moved yacht: its height and tilt 5, 15 and 30 s on; he goes aboard
        // after BOARD_AFTER_MS.
        if let Some((h, y, t0, stage, aboard)) = w.settle {
            let t = crate::shop::now_ms();
            if call(image + DOES_EXIST, &[h[0], h[1]])[0] & 0xff == 0 {
                // (Its handle may be found again at the berth: kept 15 s.)
                if crate::shop::now_ms() > t0 + 15_000 {
                    w.settle = None;
                }
            } else {
                if aboard && stage == 0 && t >= t0 + BOARD_AFTER_MS {
                    let o = unplace(&call(image + GET_COORDS, &[h[0], h[1], 1]));
                    let hd = f32::from_bits(call(image + GET_HEADING, &[h[0], h[1]])[0] as u32);
                    let at = on_boat(o, hd, YACHTS[y].board);
                    let p = place(at);
                    call(image + REQUEST_COLLISION, &[p[0], p[1]]);
                    // (Out of his own boat first: a ped put while seated
                    // takes the vehicle along or stays in it.)
                    if call(image + IN_ANY_VEHICLE, &[me[0], me[1], 0, 0, 0])[0] & 0xff != 0 {
                        call(image + CLEAR_NOW, &[me[0], me[1], 0, 0]);
                    }
                    call(image + SET_COORDS, &[me[0], me[1], p[0], p[1], 0, 0, 0, 0, 0]);
                    call(image + SET_HEADING, &[me[0], me[1], f(hd.to_degrees())]);
                    crate::shophud::note_jump();
                    tracing::info!("yacht: the player put aboard the {} at ({:.2} {:.2} {:.2})", YACHTS[y].name, at[0], at[1], at[2]);
                }
                let due = [5_000u64, 15_000, 30_000];
                if let Some(&d) = due.get(stage as usize).filter(|&&d| t >= t0 + d) {
                    let o = unplace(&call(image + GET_COORDS, &[h[0], h[1], 1]));
                    let r = unplace(&call(image + GET_ROTATION, &[h[0], h[1], 2]));
                    let up = f32::from_bits(call(image + UPRIGHT, &[h[0], h[1]])[0] as u32);
                    tracing::info!("yacht: {} s after the move the {} lies at z {:.2}, pitch {:.1}, roll {:.1}, upright {up:.2}, in water {}", d / 1000, YACHTS[y].name, o[2], r[0], r[1], call(image + IN_WATER, &[h[0], h[1]])[0] & 0xff);
                    super::shot(&format!("yacht settle {}s", d / 1000));
                    w.settle = if stage >= 2 { None } else { Some((h, y, t0, stage + 1, aboard)) };
                } else if stage == 0 && aboard && t >= t0 + BOARD_AFTER_MS {
                    w.settle = Some((h, y, t0, 0, false));
                }
            }
        }
        let owned: Vec<u32> = HIRED.lock().unwrap_or_else(|e| e.into_inner()).owned.clone();
        let models: Vec<(u64, usize)> = YACHTS.iter().enumerate().filter(|(_, y)| owned.contains(&y.key)).map(|(i, y)| (mm3(y.model), i)).collect();
        if models.is_empty() {
            return;
        }
        let near = super::vehicles_near(image, pos, DELIVERY_NEAR);
        // (Once every 10 s while he owns a yacht: what the pool holds near him.)
        static NEXT_LIST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let t = crate::shop::now_ms();
        if t >= NEXT_LIST.load(std::sync::atomic::Ordering::Relaxed) {
            NEXT_LIST.store(t + 10_000, std::sync::atomic::Ordering::Relaxed);
            let mut list: Vec<(f32, u64)> = near.iter().map(|(m, a, _)| (flat(*a, pos), *m)).collect();
            list.sort_by(|a, b| a.0.total_cmp(&b.0));
            tracing::info!("yacht: {} vehicles within {DELIVERY_NEAR} m; nearest: {}", list.len(), list.iter().take(6).map(|(d, m)| format!("{m:#x} at {d:.0} m")).collect::<Vec<_>>().join(", "));
        }
        w.seen.retain(|e| near.iter().any(|n| n.2 == *e));
        for (model, at, entry) in near {
            let Some(&(_, y)) = models.iter().find(|m| m.0 == model) else { continue };
            let mut h = [0u64; 2];
            let handle: extern "win64" fn(usize, *mut u64, i32) = std::mem::transmute(image + ENTITY_HANDLE);
            handle(entry, h.as_mut_ptr(), 2);
            if h == [0; 2] {
                continue;
            }
            // In its driver's seat: his yacht.
            let driver = call(image + PED_IN_SEAT, &[h[0], h[1], u64::from(u32::MAX)]);
            if [driver[0], driver[1]] == me {
                if w.his.map(|x| x.0) != Some(h) {
                    tracing::info!("yacht: he drives a {} (pool entry {entry:#x}): his yacht", YACHTS[y].name);
                    w.his = Some((h, y));
                }
                if !w.seen.contains(&entry) {
                    w.seen.push(entry);
                }
                continue;
            }
            // His yacht's handle lost after the move (runs 666, 674, 677: the
            // game gives the moved yacht a new pool entry; 666 and 677 saw it
            // at the berth a second later): a yacht of his model within 25 m
            // of a berth while none is his is his, but only in the 30 s after
            // our own move of that model (run 731, the other engineer's: after
            // a 5 km jump to the Dalton marina an ambient yacht of his model
            // by the berth was taken for his and the game removed it 2 s on;
            // his own had not been delivered since the load).
            // And at any time, one of his model on a berth's very spot (3 m):
            // the game puts his own back there when he comes back from far
            // off (run 792: gone 1 s after a 2.4 km jump, back on the spot
            // when he returned); the marina's own yachts lie elsewhere (the
            // nearest seen 18 m off, run 679).
            let on_spot = BERTHS.iter().any(|b| flat(at, [b.boat[0], b.boat[1], 0.0]) < 3.0);
            if w.his.is_none() && (on_spot || w.settle.is_some_and(|st| st.1 == y)) {
                if let Some(bi) = BERTHS.iter().position(|b| flat(at, [b.boat[0], b.boat[1], 0.0]) < if on_spot { 3.0 } else { 25.0 }) {
                    tracing::info!("yacht: his {} found again at {} (pool entry {entry:#x}) at ({:.1} {:.1} {:.1})", YACHTS[y].name, BERTHS[bi].name, at[0], at[1], at[2]);
                    w.his = Some((h, y));
                    if !w.seen.contains(&entry) {
                        w.seen.push(entry);
                    }
                    if let Some(st) = w.settle.as_mut().filter(|st| st.1 == y) {
                        st.0 = h;
                    }
                    continue;
                }
            }
            if w.seen.contains(&entry) {
                continue;
            }
            w.seen.push(entry);
            let wet = call(image + IN_WATER, &[h[0], h[1]])[0] & 0xff != 0;
            let at_berth = BERTHS.iter().any(|b| flat(at, [b.boat[0], b.boat[1], 0.0]) < 20.0);
            // (Run 814: asked for at sea while he drove, the game made it 182 m
            // off. Whether the game's delivery differs from an ambient yacht
            // in its mission flag, population type or owning script: logged
            // for every one first seen.)
            let mission = call(image + IS_MISSION_ENTITY, &[h[0], h[1]])[0] & 0xff;
            let population = call(image + POPULATION_TYPE, &[h[0], h[1]])[0] as u32;
            let script = call(image + ENTITY_SCRIPT, &[h[0], h[1]])[0] as u32;
            tracing::info!("yacht: a {} seen at ({:.1} {:.1} {:.1}), {:.0} m away, in water {wet}, at a berth {at_berth}; mission {mission}, population {population:#x}, script {script:#010x}", YACHTS[y].name, at[0], at[1], at[2], flat(at, pos));
            // My Vehicles also spawns ambient and stored models here. Only
            // a new, inventory-matched delivery in shopdelivery may move
            // a boat. A street spawn can project over a player on foot.
        }
    }
}

/// Explicit LARP_YACHT_TEST only. His yacht `h` (YACHTS[y]) moved to BERTHS[bi] and anchored; he waits on its
/// jetty or goes aboard if on foot; settle checks follow (scan).
///
/// # Safety
/// As `call`, on the maker thread; `h` a live vehicle.
unsafe fn to_berth(image: usize, me: [u64; 2], w: &mut World, h: [u64; 2], y: usize, bi: usize) {
    let b = &BERTHS[bi];
    // SAFETY: by contract, throughout.
    unsafe {
        // Kept from the game's clean-up of vehicles far from him (runs 666
        // and 674: moved 1.6-2.4 km, it was gone a second later).
        call(image + SET_ENTITY_AS_MISSION_ENTITY, &[h[0], h[1], 1, 1]);
        let q = place([b.boat[0], b.boat[1], 0.5]);
        call(image + REQUEST_COLLISION, &[q[0], q[1]]);
        call(image + SET_COORDS, &[h[0], h[1], q[0], q[1], 0, 0, 0, 0, 0]);
        let r = place([0.0, 0.0, b.boat[2].to_radians()]);
        call(image + SET_ROTATION, &[h[0], h[1], r[0], r[1], 2, 1]);
        call(image + SET_BOAT_ANCHOR, &[h[0], h[1], 1]);
        w.his = Some((h, y));
        let on_foot = call(image + IS_PED_ON_FOOT, &[me[0], me[1]])[0] & 0xff != 0;
        if !on_foot {
            // He stays where he is: held still there until he comes near.
            call(image + super::FREEZE_ENTITY_POSITION, &[h[0], h[1], 1]);
            w.held = Some((h, [b.boat[0], b.boat[1]]));
        }
        // He goes aboard once it has settled (scan's settle checks).
        let now = crate::shop::now_ms();
        w.settle = Some((h, y, now, 0, on_foot));
        if on_foot {
            // On the jetty while it settles, or aboard at once where there
            // is none (its collision is live only near him); aboard again
            // once it has settled.
            let at = match b.wait {
                Some(j) => super::ray(image, [j[0], j[1], j[2] + 6.0], [j[0], j[1], -2.0], 1).map_or([j[0], j[1], j[2]], |(_, e)| [j[0], j[1], e[2] + 1.0]),
                None => on_boat([b.boat[0], b.boat[1], 0.5], b.boat[2].to_radians(), YACHTS[y].board),
            };
            let p = place(at);
            call(image + REQUEST_COLLISION, &[p[0], p[1]]);
            call(image + SET_COORDS, &[me[0], me[1], p[0], p[1], 0, 0, 0, 0, 0]);
            call(image + SET_HEADING, &[me[0], me[1], f(b.boat[2])]);
            crate::shophud::note_jump();
        }
        tracing::info!("yacht: delivered {} moved to {} ({:.2} {:.2}, heading {:.0}); the player {}", YACHTS[y].name, b.name, b.boat[0], b.boat[1], b.boat[2], if on_foot { "goes aboard once it settles" } else { "left where he is (not on foot)" });
        w.notice = Some((larp_i18n::tr_args("Your {0} is at {1}.", &[YACHTS[y].name, b.name]), 0));
    }
}

/// His yacht's crew: made while it is near, attached at their deck spots,
/// kept; let go when it is far or gone.
///
/// # Safety
/// As `call`, on the maker thread.
unsafe fn crew(image: usize, pos: [f32; 3], maker: super::Maker, w: &mut World, now: u64) {
    // SAFETY: by contract, throughout.
    unsafe {
        let thread = maker.thread;
        // Polls: a task ends with status 5 (+0x12), its entity at +0x28.
        for m in w.crew.iter_mut().filter(|m| m.task != 0) {
            let Some(b) = read(m.task, 0x40) else { continue };
            let status = b.get(0x12).copied().unwrap_or(0);
            if status == 5 || status == 6 || status == 7 || now > m.since + 30_000 {
                let entity = [u64_at(&b, 0x28), u64_at(&b, 0x30)];
                let unpin: extern "win64" fn(*mut u64) = std::mem::transmute(image + TASK_UNPIN);
                let mut h = m.holder;
                unpin(h.as_mut_ptr());
                m.task = 0;
                if entity[0] != 0 && call(image + DOES_EXIST, &[entity[0], entity[1]])[0] & 0xff != 0 {
                    m.entity = entity;
                    tracing::info!("yacht: crew {} made after {} ms", ROLES[m.role].name, now - m.since);
                } else {
                    tracing::warn!("yacht: crew {} not made: status {status}", ROLES[m.role].name);
                }
            }
        }
        // A new maker owns nothing yet: it takes the crew over.
        for m in w.crew.iter_mut().filter(|m| m.entity != [0; 2] && m.thread != thread) {
            call(image + SET_MISSION_ENTITY, &[m.entity[0], m.entity[1], 1, 1]);
            m.thread = thread;
        }
        let yacht = w.his.filter(|(h, _)| call(image + DOES_EXIST, &[h[0], h[1]])[0] & 0xff != 0);
        let at = yacht.map(|(h, _)| unplace(&call(image + GET_COORDS, &[h[0], h[1], 1])));
        let near = at.is_some_and(|a| flat(a, pos) < CREW_NEAR);
        let far = at.is_none_or(|a| flat(a, pos) > CREW_FAR);
        let wanted: Vec<usize> = match yacht {
            Some((_, y)) if near || (!far && !w.crew.is_empty()) => (0..ROLES.len()).filter(|&r| hired(y, r)).collect(),
            _ => Vec::new(),
        };
        // Let go: far, gone, or no longer hired.
        let mut kept = Vec::new();
        for mut m in std::mem::take(&mut w.crew) {
            if wanted.contains(&m.role) || m.task != 0 {
                kept.push(m);
                continue;
            }
            if m.entity != [0; 2] {
                call(image + DELETE_PED, &[m.entity.as_mut_ptr() as u64]);
                tracing::info!("yacht: crew {} let go", ROLES[m.role].name);
            }
        }
        w.crew = kept;
        let Some((v, y)) = yacht else { return };
        // Set up the ones made: attached at the spot, kept, standing.
        let o = at.unwrap_or(pos);
        let hd = f32::from_bits(call(image + GET_HEADING, &[v[0], v[1]])[0] as u32);
        for m in w.crew.iter_mut().filter(|m| m.entity != [0; 2] && !m.set_up) {
            m.set_up = true;
            let sp = YACHTS[y].spots[m.role];
            // (The table's height: a ray from above would meet the roof over
            // a covered deck.)
            let up = sp[2];
            let e = m.entity;
            let off = place([sp[1], sp[0], up]);
            let rot = place([0.0, 0.0, sp[3]]);
            call(image + ATTACH, &[e[0], e[1], v[0], v[1], 0, off[0], off[1], rot[0], rot[1], 0, 0, 0, 1, 2]);
            call(image + BLOCK_EVENTS, &[e[0], e[1], 1]);
            call(image + KEEP_TASK, &[e[0], e[1], 1]);
            call(image + FLEE_ATTRIBUTES, &[e[0], e[1], 0, 0]);
            call(image + INVINCIBLE, &[e[0], e[1], 1]);
            // No scenario: a ped attached while it plays one stays where it
            // stood when the yacht moves off (run 653, frame 8949: "dps_stand").
            // LARP_YACHT_CREW_TASK=stand|scen (tests) gives one anyway.
            match super::switch("LARP_YACHT_CREW_TASK").as_deref() {
                Some("stand") => {
                    call(image + STAND_STILL, &[e[0], e[1], u64::from(u32::MAX)]);
                }
                Some("scen") => {
                    call(image + SCENARIO_IN_PLACE, &[e[0], e[1], u64::from(joaat("dps_stand")), 0, 1, 0, f(-1.0), 0]);
                }
                _ => {}
            }
            let on = call(image + IS_ATTACHED, &[e[0], e[1]])[0] & 0xff;
            tracing::info!("yacht: crew {} aboard the {} at forward {:.1} right {:.1} up {up:.2}, attached {on}", ROLES[m.role].name, YACHTS[y].name, sp[0], sp[1]);
        }
        // Make one missing member per tick, inside the guard.
        let Some(&r) = wanted.iter().find(|r| !w.crew.iter().any(|m| m.role == **r)) else { return };
        if !super::spawn_allowed(image) {
            return;
        }
        let Some(token) = token_of(maker.native, PED_TASK) else { return };
        let spot = on_boat(o, hd, [YACHTS[y].spots[r][0], YACHTS[y].spots[r][1], YACHTS[y].spots[r][2]]);
        let q = place(spot);
        let cells = [mm3(ROLES[r].model), q[0], q[1], f((hd.to_degrees() + YACHTS[y].spots[r][3]).rem_euclid(360.0)), 0, 1, 0, 0, 0, 1, 0, 0, u64::from(token)];
        let mut holder = [0u64; 4];
        let task = with_program(image, maker.native, || {
            let t = call(image + CREATE_PED, &cells)[0] as usize;
            if t != 0 {
                let pin: extern "win64" fn(*mut u64, u64) = std::mem::transmute(image + TASK_PIN);
                pin(holder.as_mut_ptr(), t as u64);
            }
            t
        })
        .unwrap_or(0);
        let header = super::read_u64(task).unwrap_or(0) as usize;
        let typed = (maker.native..maker.native + 0x400_0000).contains(&header);
        if task == 0 || holder[0] as u32 == 0 || !typed {
            tracing::warn!("yacht: crew {} not asked (task {task:#x}, typed {typed})", ROLES[r].name);
            // (A failed ask is tried again a second later.)
            w.next_scan = now + 1000;
            return;
        }
        w.crew.push(Mate { role: r, task, holder, since: now, entity: [0; 2], thread, set_up: false });
        tracing::info!("yacht: crew {} asked ({}) at ({:.1} {:.1} {:.1})", ROLES[r].name, ROLES[r].model, spot[0], spot[1], spot[2]);
    }
}

/// His yacht's deck packs: asked of the rooms' maker while the yacht is near
/// (its guard on the script entity table holds), attached at their places
/// once made (no collision: run 653's attached sunbed kept its place at 14.5
/// m/s), let go when it is far or gone.
///
/// # Safety
/// As `call`, on the maker thread.
unsafe fn decor(image: usize, pos: [f32; 3], s: &mut Rooms, w: &mut World, now: u64) {
    // SAFETY: by contract, throughout.
    unsafe {
        let yacht = w.his.filter(|(h, _)| call(image + DOES_EXIST, &[h[0], h[1]])[0] & 0xff != 0);
        let at = yacht.map(|(h, _)| unplace(&call(image + GET_COORDS, &[h[0], h[1], 1])));
        let near = at.is_some_and(|a| flat(a, pos) < CREW_NEAR);
        let far = at.is_none_or(|a| flat(a, pos) > CREW_FAR);
        let keep = yacht.filter(|_| near || (!far && !w.decor.is_empty()));
        // Let go: packs no longer wanted (far, gone, or taken out).
        let mut kept = Vec::new();
        for d in std::mem::take(&mut w.decor) {
            if keep.is_some_and(|(_, y)| bought(y, d.pack)) {
                kept.push(d);
                continue;
            }
            if let Some(p) = s.props.iter_mut().find(|p| p.model == d.model && p.at == d.at && p.room.is_none()) {
                p.until = now;
            }
        }
        w.decor = kept;
        let Some((v, y)) = keep else { return };
        let o = at.unwrap_or(pos);
        let hd = f32::from_bits(call(image + GET_HEADING, &[v[0], v[1]])[0] as u32);
        // Ask the ones missing.
        for &(pack, model, off, heading) in DECKS[y].iter().filter(|x| bought(y, x.0)) {
            let key = mm3(model);
            if w.decor.iter().any(|d| d.model == key && d.off == off) {
                continue;
            }
            let place_at = on_boat(o, hd, [off[1], off[0], off[2]]);
            s.props.push(super::Prop::new(key, place_at, (hd.to_degrees() + heading).rem_euclid(360.0), true, None, u64::MAX, now));
            w.decor.push(Decor { pack, model: key, at: place_at, off, heading, attached: false });
            tracing::info!("yacht: deck {} asked ({model} at x {:.2} y {:.2} z {:.2})", PACKS[pack].name, off[0], off[1], off[2]);
        }
        // Attach the ones made.
        for d in w.decor.iter_mut().filter(|d| !d.attached) {
            let Some(p) = s.props.iter().find(|p| p.model == d.model && p.at == d.at && p.room.is_none() && p.entity != [0; 2]) else { continue };
            let e = p.entity;
            call(image + super::FREEZE_ENTITY_POSITION, &[e[0], e[1], 0]);
            let oq = place([d.off[0], d.off[1], d.off[2]]);
            let rot = place([0.0, 0.0, d.heading]);
            // With collision (the cell after soft pinning): the README's
            // "you walk through the deck furniture" (run 810 tries it).
            call(image + ATTACH, &[e[0], e[1], v[0], v[1], 0, oq[0], oq[1], rot[0], rot[1], 0, 0, 1, 0, 2]);
            d.attached = true;
            tracing::info!("yacht: deck {} attached to the {} at x {:.2} y {:.2} z {:.2}, attached {}", PACKS[d.pack].name, YACHTS[y].name, d.off[0], d.off[1], d.off[2], call(image + IS_ATTACHED, &[e[0], e[1]])[0] & 0xff);
        }
    }
}

/// The bartender's line: a held Y beside him gives a drink (the fridge's
/// Eat: 15 minutes on, health full).
///
/// # Safety
/// As `call`.
unsafe fn drink(image: usize, me: [u64; 2], pos: [f32; 3], w: &mut World, now: u64) {
    use crate::shopprompt::Source;
    // SAFETY: by contract, throughout.
    unsafe {
        if let Some((line, until)) = w.notice.as_mut() {
            if *until == 0 {
                *until = now + 6000;
            }
            if now < *until {
                crate::shopprompt::offer(Source::Yacht, Some((0.0, line.clone())));
                return;
            }
            w.notice = None;
        }
        let bar = w.crew.iter().find(|m| m.role == BARTENDER && m.entity != [0; 2]).map(|m| unplace(&call(image + GET_COORDS, &[m.entity[0], m.entity[1], 1])));
        // (The deck rocks: 2.5 m up or down still counts as beside him.)
        let d = bar.filter(|b| (b[2] - pos[2]).abs() < 2.5).map(|b| flat(b, pos)).filter(|d| *d < DRINK_NEAR);
        match (d, super::cruise::line(pos)) {
            (Some(d), _) => {
                crate::shopprompt::offer(Source::Yacht, Some((d, "Hold Y   Have a drink".to_owned())));
                if crate::shopprompt::pressed(Source::Yacht) {
                    let text = crate::shophome::drink(image, me);
                    tracing::info!("yacht: a drink from the bartender: {text}");
                    w.notice = Some((text, now + 4000));
                }
            }
            // The cruise ship's lines go through this source too: a notice,
            // or the helm line on its deck (shopcruise.rs).
            (None, Some((d, text, act))) => {
                crate::shopprompt::offer(Source::Yacht, Some((d, text)));
                if act != 0 && crate::shopprompt::pressed(Source::Yacht) {
                    tracing::info!("yacht: the cruise ship's line held (action {act})");
                    super::cruise::pressed(act);
                }
            }
            // A home's housekeeper's line goes through this source too
            // (shopstaff.rs).
            (None, None) => match super::staff::line(pos) {
                Some((d, text, post)) => {
                    crate::shopprompt::offer(Source::Yacht, Some((d, text)));
                    if let Some(post) = post {
                        if crate::shopprompt::pressed(Source::Yacht) {
                            tracing::info!("yacht: a staff line held (post {post})");
                            super::staff::pressed(post);
                        }
                    }
                }
                None => crate::shopprompt::offer(Source::Yacht, None),
            },
        }
    }
}
