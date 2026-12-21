//! Upgrades bought for the businesses and the empire's operations (the
//! designer's phone-mod\design\BUSINESS-UPGRADES.md, 2026-12-12). Each
//! changes a number the mod already has; this file holds the tables, the
//! flags and the arithmetic, so every effective figure comes from here:
//! - a business: tier 1 (+25 % of its takings a day), tier 2 (another +25 %
//!   of the base, needs tier 1), a night safe (takings wait 4 days, not 2);
//! - an operation: bulk supplier (supplies x 0.8), premium product (the
//!   buyer's unit price x 1.10, before the distance bonus), bigger stockroom
//!   (stock and supply room x 1.25, after staff's x 1.5).
//!
//! A child of business.rs (it reads the businesses' own state). The flags are
//! atomics, read without a lock by business.rs and shopempire.rs on their own
//! threads, so no lock order is added. On an owned business's or operation's
//! page an "Upgrades" button (a catalogue row whose parent is that page)
//! opens the upgrades page: each upgrade a row with its line of text and
//! price, "Installed" once bought; tier 2 shows "Buy <tier 1> first" until
//! tier 1 is owned. Bought through shopmoney (an exact charge); kept per save
//! by modsave under its own tag `u` (`u b <business key> <bits>`, `u o <op>
//! <bits>`), so the `b` and `e` lines keep their old form and older builds
//! read the files as before.
//!
//! Test switch (with LARP_SHOP=1): `LARP_UPGRADES_BUY=<name part>:<1-3>@<t>|...`
//! asks the shop for that upgrade of the business or operation whose name
//! holds the part (1 tier 1 / bulk supplier, 2 tier 2 / premium product, 3
//! night safe / bigger stockroom), as the phone would; `t` as
//! shopgoto::moment (`w<s>` after the world began).

use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, Ordering};

use larp_hle::settings::shop as menu;

use crate::shop::joaat;
use crate::shopempire::{OPS, Op};
use crate::shopconfig::{self as cfg, K};
use crate::shopmoney::{Ask, money};

/// A business's upgrades: its key, the two tiers (name, what it is, price)
/// and the night safe's price. The design's table.
struct BizUps {
    key: u32,
    tiers: [(&'static str, &'static str, K); 2],
    safe: K,
}

const BIZ_UPS: [BizUps; super::N] = [
    BizUps { key: joaat(b"larp_business_bump_and_grind_coffee"), tiers: [("Longer opening hours", "Opens two hours longer.", K::UP_BUMP_1), ("Pastry counter", "Sells pastries with the coffee.", K::UP_BUMP_2)], safe: K::UP_BUMP_SAFE },
    BizUps { key: joaat(b"larp_business_ron_car_wash_salton"), tiers: [("Second wash bay", "Washes two cars at once.", K::UP_WASH_1), ("Detailing service", "Cleans cars inside as well.", K::UP_WASH_2)], safe: K::UP_WASH_SAFE },
    BizUps { key: joaat(b"larp_business_riverbank_waterside_bar"), tiers: [("Terrace seating", "Tables on the waterside terrace.", K::UP_RIVERBANK_1), ("Happy hour", "Cheap drinks at six, more guests all night.", K::UP_RIVERBANK_2)], safe: K::UP_RIVERBANK_SAFE },
    BizUps { key: joaat(b"larp_business_the_rusty_anchor"), tiers: [("Live music nights", "A band on Friday and Saturday.", K::UP_ANCHOR_1), ("Seafood kitchen", "Serves food from the catch.", K::UP_ANCHOR_2)], safe: K::UP_ANCHOR_SAFE },
    BizUps { key: joaat(b"larp_business_vice_auto_customs"), tiers: [("Second lift", "Works on two cars at once.", K::UP_CUSTOMS_1), ("Paint booth", "Paints cars in house.", K::UP_CUSTOMS_2)], safe: K::UP_CUSTOMS_SAFE },
    BizUps { key: joaat(b"larp_business_the_vault"), tiers: [("Guest DJs", "A known DJ every weekend.", K::UP_VAULT_1), ("VIP tables", "Bottle service at reserved tables.", K::UP_VAULT_2)], safe: K::UP_VAULT_SAFE },
    BizUps { key: joaat(b"larp_business_delights_cabaret"), tiers: [("Second stage", "A second stage in the back room.", K::UP_CABARET_1), ("Champagne room", "A private room for big spenders.", K::UP_CABARET_2)], safe: K::UP_CABARET_SAFE },
    BizUps { key: super::DYNAMIX, tiers: [("Group classes", "Sell passes for group classes.", K::UP_DYNAMIX_1), ("Personal training", "Offer one-on-one coaching.", K::UP_DYNAMIX_2)], safe: K::UP_DYNAMIX_SAFE },
    BizUps { key: super::BAYSIDE_247, tiers: [("Coffee refills", "Sell refill passes for morning coffee.", K::UP_BAYSIDE_1), ("Lunch specials", "Pair sandwiches with a cold drink.", K::UP_BAYSIDE_2)], safe: K::UP_BAYSIDE_SAFE },
    BizUps { key: super::ELECTRIC, tiers: [("Accessory bundles", "Sell cases and chargers together.", K::UP_ELECTRIC_1), ("Repair contracts", "Take on repairs for local businesses.", K::UP_ELECTRIC_2)], safe: K::UP_ELECTRIC_SAFE },
    BizUps { key: super::EMPOWERED, tiers: [("Trade-ins", "Resell refurbished electronics.", K::UP_EMPOWERED_1), ("Home installation", "Offer delivery and home setup.", K::UP_EMPOWERED_2)], safe: K::UP_EMPOWERED_SAFE },
    BizUps { key: super::LIQUOR, tiers: [("Cold storage", "Keep more stock chilled.", K::UP_LIQUOR_1), ("Special orders", "Source rare bottles on request.", K::UP_LIQUOR_2)], safe: K::UP_LIQUOR_SAFE },
    BizUps { key: super::PEEWEES, tiers: [("Breakfast specials", "Pair breakfast sandwiches with coffee.", K::UP_PEEWEES_1), ("Catering orders", "Supply lunches for local offices.", K::UP_PEEWEES_2)], safe: K::UP_PEEWEES_SAFE },
    BizUps { key: super::SALON, tiers: [("Hair care products", "Sell shampoo and conditioner to regulars.", K::UP_SALON_1), ("Bridal packages", "Book styling appointments for wedding parties.", K::UP_SALON_2)], safe: K::UP_SALON_SAFE },
];

const SAFE_NAME: &str = "Night safe";
/// "Your takings wait up to four days instead of two." (shopconfig's days).
fn safe_text() -> String {
    let old = if larp_i18n::current() == larp_i18n::Lang::RuRu {
        super::wait_days_text(super::cap_days())
    } else {
        cfg::word(super::cap_days())
    };
    larp_i18n::tr_args("Your takings wait up to {0} instead of {1}.", &[&super::wait_days_text(cap_days_with(B_SAFE)), &old])
}

/// An operation's upgrades' prices (bulk supplier, premium product, bigger
/// stockroom), by its name in shopempire::OPS. The design's table.
const OP_UPS: [(&str, [K; 3]); OPS.len()] = [
    ("Sunrise RV Park Trailer", [K::UP_TRAILER_BULK, K::UP_TRAILER_PREMIUM, K::UP_TRAILER_STOCKROOM]),
    ("Northern Weed Grow", [K::UP_GROW_BULK, K::UP_GROW_PREMIUM, K::UP_GROW_STOCKROOM]),
    ("June Warehouse", [K::UP_WAREHOUSE_BULK, K::UP_WAREHOUSE_PREMIUM, K::UP_WAREHOUSE_STOCKROOM]),
    ("Farm Fix Lab", [K::UP_LAB_BULK, K::UP_LAB_PREMIUM, K::UP_LAB_STOCKROOM]),
    ("Palmer Fishing Dock", [K::UP_DOCK_BULK, K::UP_DOCK_PREMIUM, K::UP_DOCK_STOCKROOM]),
    ("Westline Warehouse", [K::UP_WESTLINE_BULK, K::UP_WESTLINE_PREMIUM, K::UP_WESTLINE_STOCKROOM]),
    ("Northwood Sawmill", [K::UP_NORTHWOOD_BULK, K::UP_NORTHWOOD_PREMIUM, K::UP_NORTHWOOD_STOCKROOM]),
];

const OP_NAMES: [&str; 3] = ["Bulk supplier", "Premium product", "Bigger stockroom"];

/// Flag bits: a business's tier 1, tier 2, night safe; an operation's bulk
/// supplier, premium product, bigger stockroom.
const B_TIER1: u8 = 1;
const B_TIER2: u8 = 2;
const B_SAFE: u8 = 4;
const O_BULK: u8 = 1;
const O_PREMIUM: u8 = 2;
const O_STOCKROOM: u8 = 4;

/// The flags by business index (business::BUSINESSES) and operation index.
static BIZ: [AtomicU8; 16] = [const { AtomicU8::new(0) }; 16];
static OPF: [AtomicU8; OPS.len()] = [const { AtomicU8::new(0) }; OPS.len()];

// ---------------------------------------------------------------------------
// The arithmetic (pure; unit-tested against the design's table).

/// Takings a day with `bits`: +25 % of the base for each tier owned.
pub(crate) fn per_day_with(base: u32, bits: u8) -> u32 {
    let tiers = u32::from(bits & B_TIER1 != 0) + u32::from(bits & B_TIER2 != 0);
    (u64::from(base) * (100 + cfg::int(K::TAKINGS_RISE_PERCENT) as u64 * u64::from(tiers)) / 100).min(u64::from(u32::MAX)) as u32
}

/// Days of takings kept.
pub(crate) fn cap_days_with(bits: u8) -> i64 {
    if bits & B_SAFE != 0 { cfg::int(K::SAFE_WAIT_DAYS).max(super::cap_days()) } else { super::cap_days() }
}

pub(crate) fn supply_cost_with(base: i64, bits: u8) -> i64 {
    if bits & O_BULK != 0 { base * (100 - cfg::int(K::BULK_DISCOUNT_PERCENT)) / 100 } else { base }
}

pub(crate) fn unit_with(base: i64, bits: u8) -> i64 {
    if bits & O_PREMIUM != 0 { base * (100 + cfg::int(K::PREMIUM_PERCENT)) / 100 } else { base }
}

pub(crate) fn stock_scale_with(bits: u8) -> f32 {
    if bits & O_STOCKROOM != 0 { (100.0 + cfg::get(K::STOCKROOM_PERCENT) as f32) / 100.0 } else { 1.0 }
}

// ---------------------------------------------------------------------------
// The effective figures, for business.rs and shopempire.rs.

fn biz_bits(i: usize) -> u8 {
    BIZ.get(i).map_or(0, |a| a.load(Ordering::Relaxed))
}

fn op_index(op: &Op) -> Option<usize> {
    OPS.iter().position(|o| o.name == op.name)
}

fn op_bits(op: &Op) -> u8 {
    op_index(op).and_then(|i| OPF.get(i)).map_or(0, |a| a.load(Ordering::Relaxed))
}

/// Business `i`'s takings a day now.
pub(crate) fn per_day(i: usize) -> u32 {
    super::BUSINESSES.get(i).map_or(0, |b| per_day_with(b.per_day(), biz_bits(i)))
}

/// Business `i`'s days of takings kept now.
pub(crate) fn cap_days(i: usize) -> i64 {
    cap_days_with(biz_bits(i))
}

/// An operation's supply cost now.
pub(crate) fn supply_cost(op: &Op) -> i64 {
    supply_cost_with(op.supply_cost(), op_bits(op))
}

/// An operation's unit price at a buyer now (before the distance bonus).
pub(crate) fn unit(op: &Op) -> i64 {
    unit_with(op.unit(), op_bits(op))
}

/// An operation's stock and supply room factor now.
pub(crate) fn stock_scale(op: &Op) -> f32 {
    stock_scale_with(op_bits(op))
}

// ---------------------------------------------------------------------------
// Catalogue keys: 0x5550_0000 | (0x8000 for an operation) | index << 8 |
// upgrade 0-2, or 0xff for the page's "Upgrades" row (the shop's other
// ranges: 0x4247_0000 bodyguards, 0x5041_0000 packs, 0x5052_5600 privacy,
// 0x5354_4100 stash, 0xe3e0_0000 the empire).

const KEY_BASE: u32 = 0x5550_0000;
const KEY_MASK: u32 = 0xffff_0000;
const OPS_BIT: u32 = 0x8000;
const PAGE: u32 = 0xff;

/// What a key names.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Row {
    /// A business's (index) upgrades page or upgrade.
    Biz(usize, Option<usize>),
    /// An operation's.
    Op(usize, Option<usize>),
}

fn key_of(row: Row) -> u32 {
    let (kind, i, u) = match row {
        Row::Biz(i, u) => (0, i, u),
        Row::Op(i, u) => (OPS_BIT, i, u),
    };
    KEY_BASE | kind | (i as u32) << 8 | u.map_or(PAGE, |u| u as u32)
}

fn row_of(key: u32) -> Option<Row> {
    if key & KEY_MASK != KEY_BASE {
        return None;
    }
    let i = (key >> 8 & 0x7f) as usize;
    let u = match key & 0xff {
        PAGE => None,
        u @ 0..=2 => Some(u as usize),
        _ => return None,
    };
    if key & OPS_BIT != 0 {
        (i < OPS.len()).then_some(Row::Op(i, u))
    } else {
        (i < super::BUSINESSES.len() && biz_ups(i).is_some()).then_some(Row::Biz(i, u))
    }
}

pub(crate) fn is_ours(key: u32) -> bool {
    row_of(key).is_some()
}

/// Business `i`'s table row.
fn biz_ups(i: usize) -> Option<&'static BizUps> {
    let key = super::BUSINESSES.get(i)?.key;
    BIZ_UPS.iter().find(|u| u.key == key)
}

/// Operation `i`'s prices.
fn op_prices(i: usize) -> Option<[u32; 3]> {
    let name = OPS.get(i)?.name;
    OP_UPS.iter().find(|u| u.0 == name).map(|u| u.1.map(cfg::money))
}

/// The empire's key of operation `i`'s row (shopempire.rs: base | op << 4).
fn op_page(i: usize) -> u32 {
    0xe3e0_0000 | (i as u32) << 4
}

/// An upgrade's name, its line of text, its price and its flag bit.
fn upgrade(row: Row) -> Option<(String, String, u32, u8)> {
    match row {
        Row::Biz(i, Some(u)) => {
            let ups = biz_ups(i)?;
            let base = super::BUSINESSES[i].per_day();
            match u {
                0 | 1 => {
                    let (name, what, price) = ups.tiers[u];
                    let bits = if u == 0 { B_TIER1 } else { B_TIER1 | B_TIER2 };
                    Some((larp_i18n::tr(name), larp_i18n::tr_args("{0} Takings rise to {1} a day.", &[&larp_i18n::tr(what), &larp_i18n::money(i64::from(per_day_with(base, bits)))]), cfg::money(price), if u == 0 { B_TIER1 } else { B_TIER2 }))
                }
                _ => Some((larp_i18n::tr(SAFE_NAME), safe_text(), cfg::money(ups.safe), B_SAFE)),
            }
        }
        Row::Op(i, Some(u)) => {
            let op = OPS.get(i)?;
            let price = op_prices(i)?[u];
            let text = match u {
                0 => larp_i18n::tr_args("Supplies cost {0} each, not {1}.", &[&larp_i18n::money(supply_cost_with(op.supply_cost(), O_BULK)), &larp_i18n::money(op.supply_cost())]),
                1 => larp_i18n::tr_args("Buyers pay {0} a {1}, not {2}, before the distance bonus.", &[&larp_i18n::money(unit_with(op.unit(), O_PREMIUM)), &larp_i18n::tr(op.one), &larp_i18n::money(op.unit())]),
                _ => {
                    let room = (op.cap() as f32 * stock_scale_with(O_STOCKROOM)) as u32;
                    let supplies = (op.supply_cap() as f32 * stock_scale_with(O_STOCKROOM)) as u32;
                    larp_i18n::tr_args("Holds {0} {1} and {2} supplies.", &[&room.to_string(), &larp_i18n::tr(op.product), &supplies.to_string()])
                }
            };
            Some((larp_i18n::tr(OP_NAMES[u]), text, price, [O_BULK, O_PREMIUM, O_STOCKROOM][u]))
        }
        _ => None,
    }
}

/// The page an upgrades row belongs to, and the name of the place.
fn place(row: Row) -> (u32, &'static str) {
    match row {
        Row::Biz(i, _) => (super::BUSINESSES[i].key, super::BUSINESSES[i].name),
        Row::Op(i, _) => (op_page(i), OPS[i].name),
    }
}

/// A name inside a sentence: its first letter small unless the first word is
/// all capitals ("VIP tables", "DJs" stay).
fn lower(name: &str) -> String {
    let first = name.split(' ').next().unwrap_or("");
    if first.len() > 1 && first.chars().filter(char::is_ascii_alphabetic).all(|c| c.is_ascii_uppercase()) {
        return name.to_owned();
    }
    let mut c = name.chars();
    c.next().map_or_else(String::new, |f| f.to_lowercase().collect::<String>() + c.as_str())
}

/// The rows for the catalogue: per business, then per operation, its
/// Upgrades row and its three upgrades.
pub(crate) fn rows() -> Vec<menu::Entry> {
    let mut v = Vec::new();
    let mut add = |row: Row| {
        let (_, place) = place(row);
        v.push(menu::Entry { key: key_of(row), name: format!("  {}", larp_i18n::tr_args("{0}: upgrades", &[place])) });
        for u in 0..3 {
            let r = match row {
                Row::Biz(i, _) => Row::Biz(i, Some(u)),
                Row::Op(i, _) => Row::Op(i, Some(u)),
            };
            if let Some((name, _, price, _)) = upgrade(r) {
                v.push(menu::Entry { key: key_of(r), name: format!("  {place}: {} {}", lower(&name), money(i64::from(price))) });
            }
        }
    };
    for i in (0..super::BUSINESSES.len()).filter(|&i| biz_ups(i).is_some()) {
        add(Row::Biz(i, None));
    }
    for i in (0..OPS.len()).filter(|&i| op_prices(i).is_some()) {
        add(Row::Op(i, None));
    }
    v
}

/// The phone's description of row `key`: the page it is a button of, its
/// name, its text, and whether it belongs with the empire (else with the
/// businesses).
pub(crate) fn detail(key: u32) -> Option<(u32, String, String, bool)> {
    let row = row_of(key)?;
    let (page, place) = place(row);
    let empire = matches!(row, Row::Op(..));
    match row {
        Row::Biz(_, None) | Row::Op(_, None) => Some((page, larp_i18n::tr("Upgrades"), larp_i18n::tr_args("Upgrades for {0}. What you buy works at once and stays with it.", &[place]), empire)),
        _ => {
            let (name, text, _, _) = upgrade(row)?;
            Some((key_of(match row {
                Row::Biz(i, _) => Row::Biz(i, None),
                Row::Op(i, _) => Row::Op(i, None),
            }), name, text, empire))
        }
    }
}

/// Whether the place of `row` is owned (None: its state is busy now).
fn owned(row: Row) -> Option<bool> {
    match row {
        Row::Biz(i, _) => {
            if !crate::modsave::ready() {
                return Some(false);
            }
            let g = super::STATE.try_lock().ok()?;
            Some(g.as_ref().is_some_and(|s| s.owned.get(i).copied().unwrap_or(false)))
        }
        Row::Op(i, _) => crate::shopempire::owns_op(i),
    }
}

fn bits(row: Row) -> u8 {
    match row {
        Row::Biz(i, _) => biz_bits(i),
        Row::Op(i, _) => OPF.get(i).map_or(0, |a| a.load(Ordering::Relaxed)),
    }
}

/// What stops buying `row` now, if anything (tier 2 before tier 1).
fn blocked(row: Row) -> Option<String> {
    if let Row::Biz(i, Some(1)) = row {
        if bits(row) & B_TIER1 == 0 {
            return biz_ups(i).map(|u| larp_i18n::tr_args("Buy {0} first", &[&lower(&larp_i18n::tr(u.tiers[0].0))]));
        }
    }
    None
}

/// The last ownership read per page (a busy state keeps the last answer).
static OWNED: Mutex<Vec<(u32, bool)>> = Mutex::new(Vec::new());

fn owned_kept(row: Row) -> bool {
    let page = key_of(match row {
        Row::Biz(i, _) => Row::Biz(i, None),
        Row::Op(i, _) => Row::Op(i, None),
    });
    let mut kept = OWNED.lock().unwrap_or_else(|e| e.into_inner());
    match owned(row) {
        Some(o) => {
            match kept.iter_mut().find(|k| k.0 == page) {
                Some(k) => k.1 = o,
                None => kept.push((page, o)),
            }
            o
        }
        None => kept.iter().find(|k| k.0 == page).is_some_and(|k| k.1),
    }
}

/// The rows' live state (buttons on owned pages) and the keys to hide.
pub(crate) fn live() -> (Vec<(u32, menu::Live)>, Vec<u32>) {
    let mut live = Vec::new();
    let mut hidden = Vec::new();
    for e in rows() {
        let Some(row) = row_of(e.key) else { continue };
        if !owned_kept(row) {
            hidden.push(e.key);
            continue;
        }
        let have = bits(row);
        let l = match row {
            Row::Biz(i, None) => {
                // Why tier 2 cannot be bought yet: a line on the Upgrades page
                // (run 711: in the row's own label it was cut with "...").
                let lines = blocked(Row::Biz(i, Some(1))).and_then(|_| biz_ups(i)).map(|u| vec![larp_i18n::tr_args("The {0} needs the {1} first.", &[&lower(&larp_i18n::tr(u.tiers[1].0)), &lower(&larp_i18n::tr(u.tiers[0].0))])]).unwrap_or_default();
                menu::Live { button: Some(larp_i18n::tr("Upgrades")), price: Some(larp_i18n::tr_args("{0} of 3 installed", &[&have.count_ones().to_string()])), lines, ..Default::default() }
            }
            Row::Op(_, None) => menu::Live { button: Some(larp_i18n::tr("Upgrades")), price: Some(larp_i18n::tr_args("{0} of 3 installed", &[&have.count_ones().to_string()])), ..Default::default() },
            _ => {
                let Some((name, _, price, bit)) = upgrade(row) else { continue };
                if have & bit != 0 {
                    menu::Live { button: Some(name), tag: Some(larp_i18n::tr("Installed")), disabled: true, ..Default::default() }
                } else if blocked(row).is_some() {
                    menu::Live { button: Some(name), tag: Some(money(i64::from(price))), disabled: true, ..Default::default() }
                } else {
                    menu::Live { button: Some(larp_i18n::tr_args("Buy {0}", &[&lower(&name)])), price: Some(money(i64::from(price))), ..Default::default() }
                }
            }
        };
        live.push((e.key, l));
    }
    (live, hidden)
}

/// A line for an owned business's page once an upgrade changed its figures
/// (run 710: with none, the line only said the description's figures again).
pub(crate) fn earns_line(key: u32) -> Option<String> {
    let i = super::BUSINESSES.iter().position(|b| b.key == key)?;
    (biz_bits(i) != 0).then(|| larp_i18n::tr_args("With its upgrades it earns {0} a day. Takings wait up to {1} days.", &[&larp_i18n::money(i64::from(per_day(i))), &cap_days(i).to_string()]))
}

/// For an Upgrades row (a page of its own): the page it hangs on (the
/// business's or operation's row), whose picture the page shows.
pub(crate) fn page_of(key: u32) -> Option<u32> {
    match row_of(key)? {
        r @ (Row::Biz(_, None) | Row::Op(_, None)) => Some(place(r).0),
        _ => None,
    }
}

/// Show the effective prices once, including discounts on existing saves.
pub(crate) fn op_line(i: usize) -> Option<String> {
    let op = OPS.get(i)?;
    Some(larp_i18n::tr_args("Supplies cost {0} each. Buyers pay {1} per {2} before the distance bonus.", &[&larp_i18n::money(supply_cost(op)), &larp_i18n::money(unit(op)), &larp_i18n::tr(op.one)]))
}

// ---------------------------------------------------------------------------
// Buying.

struct State {
    asked: Option<u32>,
    job: Option<(u64, u32, u32)>,
    /// LARP_UPGRADES_BUY: (key, moment, done); read once.
    tests: Option<Vec<(u32, u64, bool)>>,
}

static STATE: Mutex<State> = Mutex::new(State { asked: None, job: None, tests: None });
static STARTED: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

/// LARP_UPGRADES_BUY's list.
fn test_buys() -> Vec<(u32, u64, bool)> {
    let Ok(v) = std::env::var("LARP_UPGRADES_BUY") else { return Vec::new() };
    let norm = |s: &str| s.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_lowercase()).collect::<String>();
    v.split('|')
        .filter_map(|t| {
            let (what, at) = t.trim().rsplit_once('@')?;
            let (name, n) = what.rsplit_once(':')?;
            let n = n.trim().parse::<usize>().ok().filter(|n| (1..=3).contains(n))? - 1;
            let q = norm(name);
            let row = super::BUSINESSES
                .iter()
                .position(|b| norm(b.name).contains(&q))
                .map(|i| Row::Biz(i, Some(n)))
                .or_else(|| OPS.iter().position(|o| norm(o.name).contains(&q)).map(|i| Row::Op(i, Some(n))))?;
            Some((key_of(row), crate::shopgoto::moment(at)?, false))
        })
        .collect()
}

/// The menu asked for row `key`: checked, then charged on the next tick.
pub(crate) fn ask(key: u32) {
    let Some(row) = row_of(key) else { return };
    let (_, place) = place(row);
    let Some((name, _, price, bit)) = upgrade(row) else {
        // The text panel's Upgrades row: what is installed and what it costs.
        let list: Vec<String> = (0..3)
            .filter_map(|u| {
                let r = match row {
                    Row::Biz(i, _) => Row::Biz(i, Some(u)),
                    Row::Op(i, _) => Row::Op(i, Some(u)),
                };
                upgrade(r).map(|(n, _, p, b)| if bits(r) & b != 0 { larp_i18n::tr_args("{0} installed", &[&lower(&n)]) } else { format!("{} {}", lower(&n), money(i64::from(p))) })
            })
            .collect();
        menu::status_args("{0}: {1}.", &[&place, &list.join(", ")]);
        return;
    };
    let text = if !owned_kept(row) {
        Some(larp_i18n::tr_args("Buy {0} first.", &[place]))
    } else if bits(row) & bit != 0 {
        Some(larp_i18n::tr_args("{0} already has the {1}.", &[place, &lower(&name)]))
    } else {
        blocked(row).map(|why| larp_i18n::tr_args("Not bought. {0}.", &[&why]))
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
    s.asked = Some(key);
    menu::status_args("Paying {0} for the {1} at {2}.", &[&money(i64::from(price)), &lower(&name), &place]);
}

const INVENTORY_ID_FROM_PED: crate::modaddr::Addr = crate::modaddr::Addr(0x3e8_a2d0);

/// Starts an asked purchase and settles a finished one (the shop's hook).
///
/// # Safety
/// As `shop::call`: inside a native call on a script thread of `image`.
pub(crate) unsafe fn tick(image: usize, original: usize) {
    let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let tests = s.tests.get_or_insert_with(|| {
        let t = test_buys();
        if !t.is_empty() {
            tracing::info!("upgrades: test buys {:x?}", t);
        }
        t
    });
    let now = STARTED.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64;
    if let Some(n) = tests.iter().position(|t| !t.2 && crate::shopgoto::due(t.1, now)) {
        tests[n].2 = true;
        let key = tests[n].0;
        tracing::info!("upgrades: LARP_UPGRADES_BUY asks for {key:#x}");
        menu::ask(key);
    }
    if s.asked.is_none() && s.job.is_none() {
        return;
    }
    if let (Some(key), None) = (s.asked, s.job) {
        s.asked = None;
        let Some(row) = row_of(key) else { return };
        let Some((name, _, price, _)) = upgrade(row) else { return };
        if menu::free() {
            set(row, true);
            menu::status_args("Added the {0} for free.", &[&lower(&name)]);
            return;
        }
        // SAFETY: by contract; a native with no argument, then one with the ped.
        let inventory = unsafe {
            let me = crate::shop::call(original, &[]);
            crate::shop::call(image + INVENTORY_ID_FROM_PED, &[me[0], me[1]])[0] as u32
        };
        // SAFETY: by contract.
        match unsafe { crate::shopmoney::start(image, inventory, Ask::Charge(price), "an upgrade") } {
            Ok(t) => s.job = Some((t, key, price)),
            Err(e) => menu::status_args("The {0} not bought. {1}", &[&lower(&name), &e]),
        }
        return;
    }
    let Some((ticket, key, price)) = s.job else { return };
    let Some(o) = crate::shopmoney::take(ticket) else { return };
    s.job = None;
    let Some(row) = row_of(key) else { return };
    let Some((name, text, _, _)) = upgrade(row) else { return };
    let (_, place) = place(row);
    if !o.charged() {
        tracing::warn!("upgrades: {name} for {place} not charged: {o:?}");
        menu::status_args("The {0} not bought. {1}.", &[&lower(&name), &o.why()]);
        return;
    }
    set(row, true);
    tracing::info!("upgrades: {name} bought for {place} for {} (cash {} -> {})", money(i64::from(price)), money(o.before), money(o.after));
    menu::status_args("Bought the {0} for {1} for {2}. {3}", &[&lower(&name), &place, &money(i64::from(price)), &text]);
}

fn set(row: Row, on: bool) {
    let Some((_, _, _, bit)) = upgrade(row) else { return };
    let a = match row {
        Row::Biz(i, _) => BIZ.get(i),
        Row::Op(i, _) => OPF.get(i),
    };
    if let Some(a) = a {
        if on {
            a.fetch_or(bit, Ordering::Relaxed);
        } else {
            a.fetch_and(!bit, Ordering::Relaxed);
        }
    }
}

// ---------------------------------------------------------------------------
// The per-save state.

/// `u b <business key> <bits>` and `u o <operation index> <bits>`, for each
/// with an upgrade.
pub(crate) fn save_lines() -> Vec<String> {
    let mut v = Vec::new();
    for (i, b) in super::BUSINESSES.iter().enumerate() {
        let bits = biz_bits(i);
        if bits != 0 {
            v.push(format!("u b {:08x} {bits} # {}", b.key, b.name));
        }
    }
    for (i, op) in OPS.iter().enumerate() {
        let bits = OPF.get(i).map_or(0, |a| a.load(Ordering::Relaxed));
        if bits != 0 {
            v.push(format!("u o {i} {bits} # {}", op.name));
        }
    }
    v
}

/// The state of the save loaded.
pub(crate) fn restore(lines: &[String]) {
    // Purchase tickets and cached ownership belong to the previous save.
    // Keep the one-shot test schedule, which spans the initial load.
    {
        let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
        state.asked = None;
        state.job = None;
    }
    OWNED.lock().unwrap_or_else(|e| e.into_inner()).clear();
    for a in BIZ.iter().chain(OPF.iter()) {
        a.store(0, Ordering::Relaxed);
    }
    for w in crate::modsave::tagged(lines, "u") {
        let bits = w.get(2).and_then(|b| b.parse::<u8>().ok()).unwrap_or(0) & 7;
        match w.first().copied() {
            Some("b") => {
                if let Some(i) = w.get(1).and_then(|k| u32::from_str_radix(k, 16).ok()).and_then(|k| super::BUSINESSES.iter().position(|b| b.key == k)) {
                    BIZ[i].store(bits, Ordering::Relaxed);
                }
            }
            Some("o") => {
                if let Some(i) = w.get(1).and_then(|k| k.parse::<usize>().ok()).filter(|&i| i < OPS.len()) {
                    OPF[i].store(bits, Ordering::Relaxed);
                }
            }
            _ => {}
        }
    }
    let lines = save_lines();
    tracing::info!("upgrades: state restored: {}", if lines.is_empty() { "none".to_owned() } else { lines.join("; ") });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn business_figures_match_the_design() {
        // (name, base a day, tier 1 a day, tier 2 a day) from the design's table.
        let table = [
            ("Bump & Grind Coffee", 900, 1_125, 1_350),
            ("RON Car Wash - Salton", 1_800, 2_250, 2_700),
            ("Riverbank Waterside Bar", 3_600, 4_500, 5_400),
            ("The Rusty Anchor", 6_500, 8_125, 9_750),
            ("Vice Auto Customs", 11_000, 13_750, 16_500),
            ("The Vault", 16_500, 20_625, 24_750),
            ("Delights Cabaret", 19_800, 24_750, 29_700),
            ("Dynamix Fitness", 7_800, 9_750, 11_700),
            ("247 - Bayside", 2_400, 3_000, 3_600),
            ("Electric Boulevard", 5_600, 7_000, 8_400),
            ("Empowered Electronics", 5_200, 6_500, 7_800),
            ("Liquor Store", 2_800, 3_500, 4_200),
            ("Peewees - Belville", 4_200, 5_250, 6_300),
            ("Salon Belle", 1_600, 2_000, 2_400),
        ];
        for (name, base, t1, t2) in table {
            let i = crate::business::BUSINESSES.iter().position(|b| b.name == name).expect(name);
            assert_eq!(crate::business::BUSINESSES[i].per_day(), base, "{name}");
            assert_eq!(per_day_with(base, B_TIER1), t1, "{name}");
            assert_eq!(per_day_with(base, B_TIER1 | B_TIER2), t2, "{name}");
            assert_eq!(per_day_with(base, B_TIER1 | B_TIER2 | B_SAFE), t2, "{name}");
            let ups = biz_ups(i).expect(name);
            // Paybacks: tier 1 about 15 days of its gain, tier 2 about 18, the
            // safe two days of takings (the design rounds the prices).
            let gain = f64::from(base) / 4.0;
            let p1 = f64::from(cfg::money(ups.tiers[0].2)) / gain;
            let p2 = f64::from(cfg::money(ups.tiers[1].2)) / gain;
            assert!((14.8..=15.2).contains(&p1), "{name} tier 1 pays back in {p1:.2} days");
            assert!((17.8..=18.2).contains(&p2), "{name} tier 2 pays back in {p2:.2} days");
            let safe_days = f64::from(cfg::money(ups.safe)) / f64::from(base);
            assert!((1.99..=2.01).contains(&safe_days), "{name} safe {safe_days:.3} days");
            // The texts carry the new figures.
            assert!(upgrade(Row::Biz(i, Some(0))).unwrap().1.contains(&money(i64::from(t1))), "{name}");
            assert!(upgrade(Row::Biz(i, Some(1))).unwrap().1.contains(&money(i64::from(t2))), "{name}");
        }
        assert_eq!(cap_days_with(0), 2);
        assert_eq!(cap_days_with(B_SAFE), 4);
        assert_eq!(cap_days_with(B_TIER1 | B_TIER2), 2);
        // Every business has its row of upgrades.
        for i in 0..crate::business::BUSINESSES.len() {
            assert!(biz_ups(i).is_some(), "{}", crate::business::BUSINESSES[i].name);
        }
    }

    #[test]
    fn operation_figures_match_the_design() {
        // (name, a day for one load, bulk cost, premium unit, stockroom cap) from the design's table.
        let table = [
            ("Sunrise RV Park Trailer", 7_600, 48, 275, 50),
            ("Northern Weed Grow", 18_000, 80, 440, 75),
            ("June Warehouse", 38_400, 168, 935, 75),
            ("Farm Fix Lab", 60_000, 200, 1_100, 100),
            ("Palmer Fishing Dock", 100_000, 264, 1_463, 125),
            ("Westline Warehouse", 120_000, 400, 2_200, 100),
            ("Northwood Sawmill", 150_000, 500, 2_750, 100),
        ];
        assert_eq!(table.len(), OPS.len());
        for (k, (name, day, cost, unit, cap)) in table.into_iter().enumerate() {
            let op = &OPS[k];
            assert_eq!(op.name, name);
            assert_eq!(i64::from(op.cap()) * (op.unit() - op.supply_cost()), day, "{name}");
            assert_eq!(supply_cost_with(op.supply_cost(), O_BULK), cost, "{name}");
            assert_eq!(unit_with(op.unit(), O_PREMIUM), unit, "{name}");
            assert_eq!((op.cap() as f32 * stock_scale_with(O_STOCKROOM)) as u32, cap, "{name}");
            assert_eq!((op.supply_cap() as f32 * stock_scale_with(O_STOCKROOM)) as u32, cap, "{name}");
            // With staff (x 1.5) the stockroom gives x 1.875 (floored).
            assert_eq!((op.cap() as f32 * 1.5 * stock_scale_with(O_STOCKROOM)) as u32, (f64::from(op.cap()) * 1.875) as u32, "{name}");
            // Paybacks at one full load sold a day: about 15 days each.
            let prices = op_prices(k).unwrap();
            let gains = [
                i64::from(op.cap()) * (op.supply_cost() - cost),
                i64::from(op.cap()) * (unit - op.unit()),
                i64::from(cap - op.cap()) * (op.unit() - op.supply_cost()),
            ];
            for (u, gain) in gains.into_iter().enumerate() {
                let days = f64::from(prices[u]) / gain as f64;
                assert!((14.5..=15.5).contains(&days), "{name} {}: {days:.2} days", OP_NAMES[u]);
            }
        }
        // Nothing owned: the operations' own figures.
        assert_eq!(supply_cost_with(60, 0), 60);
        assert_eq!(unit_with(250, O_BULK), 250);
        assert_eq!(stock_scale_with(O_BULK | O_PREMIUM), 1.0);
    }

    #[test]
    fn russian_business_pages() {
        // Run with LARP_PANDAMART_LANG=ru-RU in a separate test process.
        if larp_i18n::current() != larp_i18n::Lang::RuRu { return; }
        for (i, b) in crate::business::BUSINESSES.iter().enumerate() {
            assert_ne!(larp_i18n::tr(b.kind), b.kind);
            for u in 0..3 {
                let (name, text, _, _) = upgrade(Row::Biz(i, Some(u))).unwrap();
                assert!(name.chars().any(|c| ('А'..='я').contains(&c)), "{name}");
                assert!(!text.contains('{') && !text.contains("Takings") && !text.contains("days"), "{text}");
            }
        }
        assert!(upgrade(Row::Biz(0, Some(1))).unwrap().1.contains("1\u{a0}350"));
        assert!(upgrade(Row::Biz(8, Some(1))).unwrap().1.contains("3\u{a0}600"));
        assert!(upgrade(Row::Biz(13, Some(1))).unwrap().1.contains("2\u{a0}400"));
        assert_eq!(crate::business::wait_days_text(2), "2 дня");
        assert_eq!(crate::business::wait_days_text(5), "5 дней");
        assert_eq!(crate::shopconfig::fill("{meal}"), "15 мин");
    }

    #[test]
    fn keys_rows_and_texts() {
        assert_eq!(row_of(key_of(Row::Biz(3, Some(1)))), Some(Row::Biz(3, Some(1))));
        assert_eq!(row_of(key_of(Row::Op(4, None))), Some(Row::Op(4, None)));
        assert_eq!(row_of(KEY_BASE | 3), None);
        assert!(!is_ours(KEY_BASE | 0x7f00 | 1) && !is_ours(0x5041_0001) && !is_ours(0xe3e0_0010));
        // Each business and operation has a page row and three upgrades.
        assert_eq!(rows().len(), (crate::business::BUSINESSES.len() + OPS.len()) * 4);
        // The operation pages are the empire's own rows.
        let empire: Vec<u32> = crate::shopempire::rows().iter().map(|e| e.key).collect();
        for i in 0..OPS.len() {
            assert!(empire.contains(&op_page(i)), "{i}");
        }
        // Tier 2 belongs to the Upgrades page, which belongs to the business.
        let k = key_of(Row::Biz(0, Some(1)));
        let (page, name, text, emp) = detail(k).unwrap();
        assert_eq!((page, name.as_str(), emp), (key_of(Row::Biz(0, None)), "Pastry counter", false));
        assert_eq!(text, "Sells pastries with the coffee. Takings rise to $1,350 a day.");
        assert_eq!(detail(key_of(Row::Biz(0, None))).unwrap().0, crate::business::BUSINESSES[0].key);
        assert_eq!(detail(key_of(Row::Op(0, None))).unwrap().0, op_page(0));
        assert_eq!(upgrade(Row::Op(0, Some(0))).unwrap().1, "Supplies cost $48 each, not $60.");
        assert_eq!(upgrade(Row::Op(0, Some(1))).unwrap().1, "Buyers pay $275 a pill, not $250, before the distance bonus.");
        assert_eq!(upgrade(Row::Op(0, Some(2))).unwrap().1, "Holds 50 pills and 50 supplies.");
        assert_eq!(lower("VIP tables"), "VIP tables");
        assert_eq!(lower("Guest DJs"), "guest DJs");
        for e in rows() {
            let d = detail(e.key).unwrap();
            for t in [&d.1, &d.2] {
                assert!(!t.contains('!') && !t.to_lowercase().contains("please"), "{t}");
            }
        }
        // Keys apart from the vehicles and properties.
        for line in include_str!("vehicles.tsv").lines() {
            if let Some(k) = line.split('\t').next().and_then(|k| u32::from_str_radix(k.trim_start_matches("0x"), 16).ok()) {
                assert!(k & KEY_MASK != KEY_BASE, "{line}");
            }
        }
    }
}
