//! Businesses that earn money (phone-mod stage B, 2026-12-11). The title has
//! no buyable businesses, so these are the mod's own, like its homes: real
//! places of the world (the title's own map blips there give each its place
//! and its name text), bought on the phone shop's page after the homes, with
//! takings that build up with the title's clock (`shopclock`, in-game
//! seconds since 1970). Full days go to the player's BuckMe. The owner
//! can still collect waiting takings in person with Y at a storefront.
//! PandaMart itself pays a dividend to BuckMe and has no collection spot.
//!
//! Shared with the drug empire (merge of 2026-12-11): money moves only
//! through `shopmoney`, the state
//! is kept per story save by `modsave` (lines `b <key> <owned> <last>`), the
//! line at a spot goes through `shopprompt` (the nearest spot's line shows)
//! and the map blips through `shopmap`. Owning a business opens the empire
//! (`owns_any`).
//!
//! Everything here runs only with `LARP_SHOP=1` and on build 1794606036
//! (`shopnames::build_check`). Test switches (all optional; times as
//! `shopgoto::moment`, `w<s>` after the world began):
//! - `LARP_BUSINESS_BUY=<name part>@<t>[@free]|...`: asks the shop for that
//!   business then (as the menu would; `@free` with the free price).
//! - `LARP_BUSINESS_LOG=<every s>`: each business's state, the clock and the
//!   cash total that often.
//! - `LARP_BUSINESS_PROBE=<s>`: once, the cash item's costs, the cash stacks
//!   and the label texts, logged (read only).
//! - `LARP_BUSINESS_PRIVACY=<name part>@<t>|...`: its privacy row pressed
//!   then (open to private, or back).
//! - `LARP_BUSINESS_GIVE=<amount>@<t>`: that much income added (a test of
//!   the add; no business needed).
//! - `LARP_BUSINESS_SPOTPROBE=1|<name parts>`: collection spots measured.
//! - The clock: `shopclock` (`LARP_CLOCK_ADVANCE`, `LARP_BUSINESS_CLOCK`).

use crate::modaddr::Addr;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use larp_hle::settings::shop as menu;

use crate::shop::{call, children, joaat};
use crate::shopmoney::{Ask, daily, money};
use crate::shopprompt::Source;

/// The businesses' and operations' upgrades (the effective figures).
#[path = "shopupgrades.rs"]
pub(crate) mod upgrades;

/// The kind of trade. The drug empire (shopempire.rs) is its own module;
/// this table holds the legal ones.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Tier {
    /// A legal business bought on the phone.
    Legal,
}

/// One business: its key (ours, not an item of the title: the shop row's
/// key), its name, the place where the takings are collected (x, y, z of the
/// title's own blip there, heading to face when put there), the title's
/// text label of the place (for our blip's name), price and takings per
/// in-game day.
pub(crate) struct Business {
    pub(crate) key: u32,
    pub(crate) name: &'static str,
    pub(crate) kind: &'static str,
    pub(crate) spot: [f32; 4],
    pub(crate) label: u32,
    /// The price and takings a day (before upgrades): shopconfig's.
    pub(crate) price: crate::shopconfig::K,
    pub(crate) per_day: crate::shopconfig::K,
    pub(crate) tier: Tier,
    /// The map blip's place when it is not the collection spot (the club,
    /// whose takings wait at its bar inside: the blip at its entrance).
    pub(crate) blip: Option<[f32; 3]>,
    /// Whether its owner can make it private (a row on its page).
    pub(crate) privacy: bool,
}

impl Business {
    pub(crate) fn partnership(&self) -> bool {
        matches!(self.key, DYNAMIX | BAYSIDE_247 | ELECTRIC | EMPOWERED | LIQUOR | PEEWEES | SALON)
    }

    fn listing(&self) -> String {
        if self.partnership() { larp_i18n::tr_args("The {0} partnership", &[self.name]) } else { self.name.to_owned() }
    }

    pub(crate) fn price(&self) -> u32 {
        crate::shopconfig::money(self.price)
    }

    pub(crate) fn gross_per_day(&self) -> u32 {
        crate::shopconfig::money(self.per_day)
    }

    /// Net daily income after operating costs. The holding-company dividend
    /// is handled separately and is not subject to these costs.
    pub(crate) fn per_day(&self) -> u32 {
        let gross = u64::from(self.gross_per_day());
        let costs = crate::shopconfig::int(crate::shopconfig::K::BIZ_EXPENSE_PERCENT) as u64;
        (gross * (100 - costs) / 100) as u32
    }
}

/// Localized wait time for the home and business pages.
pub(crate) fn wait_days_text(days: i64) -> String {
    larp_i18n::tr_n("1 day", "{0} days", days.max(0) as u64, &[])
}

const N: usize = 14;
// Only the N storefronts have coordinates, upgrades, privacy and door prompts.
// Give the company the final financial account so it shares the save and
// daily BuckMe batch without ever appearing in the world location table.
const COMPANY: usize = N;
const ACCOUNTS: usize = N + 1;
const DYNAMIX: u32 = joaat(b"larp_business_dynamix_fitness");
const BAYSIDE_247: u32 = joaat(b"larp_business_247_bayside");
const ELECTRIC: u32 = joaat(b"larp_business_electric_boulevard");
const EMPOWERED: u32 = joaat(b"larp_business_empowered_electronics");
const LIQUOR: u32 = joaat(b"larp_business_liquor_store_nw_1st");
const PEEWEES: u32 = joaat(b"larp_business_peewees_belville");
const SALON: u32 = joaat(b"larp_business_salon_belle");

/// The places are the title's own map blips (run 91's blip pool: place and
/// label of each); the spot is that blip point (The Vault: its door) or,
/// where that point is inside the building, the street-level point next to
/// it that `LARP_BUSINESS_SPOTPROBE` measured (run 105: the car wash 1 m,
/// Riverbank 5 m, Rusty Anchor 3 m, Vice Auto Customs 14.5 m from the blip
/// point; run 108, outside any interior: Bump & Grind 13.5 m, on the street
/// in front of it - its run 105 spot was in the shop's interior and the
/// player fell through, run 106), with the heading that faces it. Income
/// is 2.2 to 3.6 % of the price per in-game day.
pub(crate) static BUSINESSES: [Business; N] = [
    Business { key: joaat(b"larp_business_bump_and_grind_coffee"), name: "Bump & Grind Coffee", kind: "coffee shop", spot: [-1371.89, 786.62, 4.55, 30.0], label: 0x4bf3_07af, price: crate::shopconfig::K::BIZ_BUMP_PRICE, per_day: crate::shopconfig::K::BIZ_BUMP_DAY, tier: Tier::Legal, blip: None, privacy: false },
    Business { key: joaat(b"larp_business_ron_car_wash_salton"), name: "RON Car Wash - Salton", kind: "car wash", spot: [-1986.52, 197.81, 3.35, 165.0], label: 0x290b_13ef, price: crate::shopconfig::K::BIZ_WASH_PRICE, per_day: crate::shopconfig::K::BIZ_WASH_DAY, tier: Tier::Legal, blip: None, privacy: false },
    Business { key: joaat(b"larp_business_riverbank_waterside_bar"), name: "Riverbank Waterside Bar", kind: "bar", spot: [-1220.63, -125.60, 2.20, 285.0], label: 0xa2d0_9ceb, price: crate::shopconfig::K::BIZ_RIVERBANK_PRICE, per_day: crate::shopconfig::K::BIZ_RIVERBANK_DAY, tier: Tier::Legal, blip: None, privacy: false },
    Business { key: joaat(b"larp_business_the_rusty_anchor"), name: "The Rusty Anchor", kind: "Keys bar", spot: [-2245.72, -5276.69, 3.64, 15.0], label: 0x4d22_8969, price: crate::shopconfig::K::BIZ_ANCHOR_PRICE, per_day: crate::shopconfig::K::BIZ_ANCHOR_DAY, tier: Tier::Legal, blip: None, privacy: false },
    Business { key: joaat(b"larp_business_vice_auto_customs"), name: "Vice Auto Customs", kind: "car tuning shop", spot: [-1618.10, 397.96, 3.35, 210.0], label: 0x4af2_946e, price: crate::shopconfig::K::BIZ_CUSTOMS_PRICE, per_day: crate::shopconfig::K::BIZ_CUSTOMS_DAY, tier: Tier::Legal, blip: None, privacy: false },
    Business { key: joaat(b"larp_business_the_vault"), name: "The Vault", kind: "nightclub", spot: [-785.22, 487.56, 3.43, 0.0], label: 0x142b_7313, price: crate::shopconfig::K::BIZ_VAULT_PRICE, per_day: crate::shopconfig::K::BIZ_VAULT_DAY, tier: Tier::Legal, blip: None, privacy: false },
    // The strip club in Port Gellhorn (interior tw10_04_stp_1, STRETCH.md):
    // the takings wait at its bar inside (run 545/551: the floor at z 6.7,
    // a standing ped's place 1 m up); the blip at the game's own one at its
    // entrance (run 91: "Delights Cabaret", label 0x263e0d6a).
    Business { key: joaat(b"larp_business_delights_cabaret"), name: "Delights Cabaret", kind: "strip club", spot: [-6373.50, 3575.50, 7.72, 90.0], label: 0x263e_0d6a, price: crate::shopconfig::K::BIZ_CABARET_PRICE, per_day: crate::shopconfig::K::BIZ_CABARET_DAY, tier: Tier::Legal, blip: Some([-6361.54, 3588.88, 8.0]), privacy: false },
    // Public partnerships. Place our markers and collection prompts on
    // the measured return sidewalks, clear of the native entrance pins,
    // checkout queues and exercise controls. No private interior or door.
    Business { key: DYNAMIX, name: "Dynamix Fitness", kind: "gym partnership", spot: [-372.50, 1510.60, 2.95, 260.0], label: 0xa5d2_a9d0, price: crate::shopconfig::K::BIZ_DYNAMIX_PRICE, per_day: crate::shopconfig::K::BIZ_DYNAMIX_DAY, tier: Tier::Legal, blip: None, privacy: false },
    Business { key: BAYSIDE_247, name: "247 - Bayside", kind: "convenience store partnership", spot: [-436.56, 1631.85, 4.03, 240.0], label: 0x5912_4834, price: crate::shopconfig::K::BIZ_BAYSIDE_PRICE, per_day: crate::shopconfig::K::BIZ_BAYSIDE_DAY, tier: Tier::Legal, blip: None, privacy: false },
    Business { key: ELECTRIC, name: "Electric Boulevard", kind: "retail partnership", spot: [-372.30, 1557.43, 3.00, 59.0], label: 0x6d81_d31d, price: crate::shopconfig::K::BIZ_ELECTRIC_PRICE, per_day: crate::shopconfig::K::BIZ_ELECTRIC_DAY, tier: Tier::Legal, blip: None, privacy: false },
    Business { key: EMPOWERED, name: "Empowered Electronics", kind: "retail partnership", spot: [-1311.53, 2890.51, 11.45, 359.0], label: 0x2ac2_8a8b, price: crate::shopconfig::K::BIZ_EMPOWERED_PRICE, per_day: crate::shopconfig::K::BIZ_EMPOWERED_DAY, tier: Tier::Legal, blip: None, privacy: false },
    Business { key: LIQUOR, name: "Liquor Store", kind: "liquor store partnership", spot: [-1293.06, -395.30, 3.29, 136.5], label: 0x6676_6cdb, price: crate::shopconfig::K::BIZ_LIQUOR_PRICE, per_day: crate::shopconfig::K::BIZ_LIQUOR_DAY, tier: Tier::Legal, blip: None, privacy: false },
    Business { key: PEEWEES, name: "Peewees - Belville", kind: "diner partnership", spot: [-1390.30, 2868.32, 11.16, 335.0], label: 0x9147_5d35, price: crate::shopconfig::K::BIZ_PEEWEES_PRICE, per_day: crate::shopconfig::K::BIZ_PEEWEES_DAY, tier: Tier::Legal, blip: None, privacy: false },
    Business { key: SALON, name: "Salon Belle", kind: "salon partnership", spot: [-1303.60, 819.02, 6.60, 157.6], label: 0xa7ec_d6d7, price: crate::shopconfig::K::BIZ_SALON_PRICE, per_day: crate::shopconfig::K::BIZ_SALON_DAY, tier: Tier::Legal, blip: None, privacy: false },
];

/// Where a business's takings are collected, for its texts.
pub(crate) fn collect_where(b: &Business) -> &'static str {
    if b.partnership() { "at the sidewalk marker" } else if b.blip.is_some() { "at the bar inside" } else { "at its door" }
}

pub(crate) fn collect_where_word(b: &Business) -> String {
    larp_i18n::tr(collect_where(b))
}

/// Takings wait at most this many in-game days (shopconfig's).
fn cap_days() -> i64 {
    crate::shopconfig::int(crate::shopconfig::K::TAKINGS_WAIT_DAYS)
}
const DAY: i64 = 86_400;

/// The map blip of an owned business (sprite of the title's "Bank" blips,
/// run 91: distinct from every place's own).
pub(crate) const SPRITE: u32 = 0x8a71_66bc;

/// The business whose name holds `query` (letters and digits only, any
/// case: "vault" finds "The Vault"), for the test switches.
pub(crate) fn named(query: &str) -> Option<&'static Business> {
    let norm = |s: &str| s.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_lowercase()).collect::<String>();
    let q = norm(query);
    (!q.is_empty()).then(|| BUSINESSES.iter().find(|b| norm(b.name).contains(&q))).flatten()
}

fn account_index(key: u32) -> Option<usize> {
    if key == menu::PANDAMART { Some(COMPANY) } else { BUSINESSES.iter().position(|b| b.key == key) }
}

fn account(i: usize) -> (u32, &'static str) {
    if i == COMPANY { (menu::PANDAMART, "PandaMart") } else { (BUSINESSES[i].key, BUSINESSES[i].name) }
}

pub(crate) fn company_price() -> u32 {
    crate::shopconfig::money(crate::shopconfig::K::BIZ_PANDAMART_PRICE)
}

fn dividend() -> u32 {
    crate::shopconfig::money(crate::shopconfig::K::BIZ_PANDAMART_DAY)
}

pub(crate) fn company_terms() -> String {
    let rate = dividend();
    let terms = if rate == 0 {
        larp_i18n::tr("Dividends are disabled.")
    } else {
        larp_i18n::tr_args("Earn {0} per full game day, paid into BuckMe. We hold up to {1} of dividends.", &[&larp_i18n::money(i64::from(rate)), &wait_days_text(cap_days())])
    };
    larp_i18n::tr_args("The whole company, including the department that handles complaints. {0}", &[&terms])
}

/// Whether `key` is one of the businesses.
pub(crate) fn is_business(key: u32) -> bool {
    account_index(key).is_some()
}

/// The privacy rows' keys: PRIVACY | the business's index (no item of the
/// title's database has these; the shop's other ranges: 0xe3e0_0000 the
/// empire, 0x5354_4100 the stash, 0x5041_0000 the packs).
const PRIVACY: u32 = 0x5052_5600;

/// Whether `key` is a business's privacy row.
pub(crate) fn is_privacy(key: u32) -> bool {
    key & !0xff == PRIVACY && BUSINESSES.get((key & 0xff) as usize).is_some_and(|b| b.privacy)
}

/// The privacy rows (one per business that has one), for the catalogue.
pub(crate) fn privacy_rows() -> Vec<menu::Entry> {
    (0..N).filter(|&i| BUSINESSES[i].privacy).map(|i| menu::Entry { key: PRIVACY | i as u32, name: format!("  {}: privacy", BUSINESSES[i].name) }).collect()
}

/// The phone app's description of a privacy row: its business's page, its
/// name, its text.
pub(crate) fn privacy_detail(key: u32) -> Option<(u32, String, String)> {
    is_privacy(key).then(|| {
        let b = &BUSINESSES[(key & 0xff) as usize];
        (b.key, "Privacy".to_owned(), format!("Open: {} runs as usual. Private: other customers are kept out while you are inside. The dancers and bar staff stay.", b.name))
    })
}

/// Whether the player owns the business with this key (as last read).
pub(crate) fn owns(key: u32) -> bool {
    let Some(i) = account_index(key) else { return false };
    crate::modsave::ready() && STATE.try_lock().ok().and_then(|g| g.as_ref().map(|s| s.owned[i])).unwrap_or(false)
}

/// The privacy rows' live state (a button on owned businesses' pages) and
/// the keys to hide (businesses not owned).
pub(crate) fn privacy_live() -> (Vec<(u32, menu::Live)>, Vec<u32>) {
    let mut live = Vec::new();
    let mut hidden = Vec::new();
    let Ok(guard) = STATE.try_lock() else { return (live, hidden) };
    for i in (0..N).filter(|&i| BUSINESSES[i].privacy) {
        let key = PRIVACY | i as u32;
        match guard.as_ref() {
            Some(s) if s.owned[i] && crate::modsave::ready() => {
                let (tag, button) = if s.private[i] { ("Private", "Open it to everyone") } else { ("Open", "Make it private") };
                live.push((key, menu::Live { tag: Some(tag.into()), button: Some(button.into()), price: Some("No charge".into()), ..Default::default() }));
            }
            _ => hidden.push(key),
        }
    }
    (live, hidden)
}

/// The menu asked for a privacy row: switched at once.
pub(crate) fn privacy_ask(key: u32) {
    if !is_privacy(key) {
        return;
    }
    let i = (key & 0xff) as usize;
    let b = &BUSINESSES[i];
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(s) = guard.as_mut() else { return };
    if !s.owned[i] {
        menu::status_args("Buy {0} first.", &[&b.name]);
        return;
    }
    s.private[i] = !s.private[i];
    tracing::info!("business: {} made {}", b.name, if s.private[i] { "private" } else { "open" });
    menu::status(if s.private[i] { format!("{} is private. Other customers stay out while you are inside.", b.name) } else { format!("{} is open to everyone again.", b.name) });
}

/// The shop row's text: the name and the price (the menu shows 31 characters).
pub(crate) fn row_name(b: &Business) -> String {
    format!("{} {}", b.name, crate::shopconfig::short_money(b.price()))
}

const INVENTORY_ID_FROM_PED: Addr = Addr(0x3e8_a2d0);
const GET_ENTITY_COORDS: Addr = Addr(0x3c0_9d00);
const SET_ENTITY_COORDS: Addr = Addr(0x3c1_3760);
const SET_ENTITY_HEADING: Addr = Addr(0x3c1_3b80);
const REQUEST_COLLISION: Addr = Addr(0x446_9e80);
const GET_INTERIOR_AT_COORDS: Addr = Addr(0x3e8_5d40);
/// IS_PED_IN_ANY_VEHICLE (ped 2 cells, three flags).
const IN_ANY_VEHICLE: Addr = Addr(0x4bf_5e90);
/// GET_GROUND_Z_AND_NORMAL_FOR_3D_COORD (place, ground out*, normal out*).
const GROUND_Z: Addr = Addr(0x3e8_5910);
const GET_ITEM: Addr = Addr(0x3e8_a4b0);
const COUNT_WITH_ITEMID: Addr = Addr(0x3e8_a820);
const COSTS_COUNT: Addr = Addr(0x3e8_d040);
const COST: Addr = Addr(0x3e8_cfd0);
const ITEM_INFO: Addr = Addr(0x3e8_cf10);

/// What the state holds.
#[derive(Default)]
struct State {
    owned: [bool; ACCOUNTS],
    /// Made private by its owner (a business with a privacy row).
    private: [bool; N],
    /// In-game seconds when each one's takings were last collected (or it
    /// was bought).
    last: [i64; ACCOUNTS],
    /// Whole dollars left over from a partial payment. Do not estimate
    /// these by winding the clock back at the current upgrade rate.
    unpaid: [u32; ACCOUNTS],
    retry_at: u64,
    hold_until: u64,
    daily: Option<Payday>,
    // Inert receipts. These never become payment requests again.
    reserved: Vec<String>,
    job: Option<Job>,
    /// Which business, the displayed dollars and when they were counted.
    shown: Option<(usize, u32, i64)>,
    /// Test switches' times done.
    buys: Vec<(String, u64, bool, bool)>,
    /// `LARP_BUSINESS_PRIVACY`: name part, time, done.
    privacy_at: Vec<(String, u64, bool)>,
    give: Option<(u32, u64)>,
    log_every: u64,
    log_next: u64,
    probe_at: Option<u64>,
    /// After a collection: its line, until this time.
    said: Option<(String, Instant)>,
    /// `LARP_BUSINESS_SPOTPROBE`: collection spots measured this run (they
    /// stand in for the table's), the one being measured and since when,
    /// and frames to ask for (ms).
    spots: [Option<[f32; 4]>; N],
    probing: Option<(usize, u64)>,
    shots: Vec<u64>,
}

/// A purchase or a collection under way: its money ticket.
struct Job {
    what: What,
    ticket: u64,
}

enum What {
    Buy { i: usize, price: u32 },
    Collect { i: usize, amount: u32, at: i64 },
    Give { amount: u32 },
}

const CUTSCENE: Addr = Addr(0x4bf_56c0);

// The gameplay clock jumps during sleep. A mission cooldown is elapsed
// time in this loaded world only. A cutscene alone can be ordinary sleep.
fn hold_until(previous: u64, mission: bool, cutscene: bool, now: u64) -> u64 {
    let delay = if mission { 300_000 } else if cutscene { 3_000 } else { return previous };
    previous.max(now.saturating_add(delay))
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
static OFF: AtomicBool = AtomicBool::new(false);
static NEXT_MS: AtomicU64 = AtomicU64::new(0);
static STARTED: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

fn ms() -> u64 {
    STARTED.get_or_init(Instant::now).elapsed().as_millis() as u64
}

fn switch(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.trim().is_empty())
}

/// Turns the businesses on (with the shop). Call once, at the shop's start.
pub(crate) fn install() {
    let buys = switch("LARP_BUSINESS_BUY").map_or_else(Vec::new, |v| {
        v.split('|')
            .filter_map(|t| {
                let mut it = t.trim().split('@');
                let name = it.next()?.trim().to_owned();
                let at = crate::shopgoto::moment(it.next()?)?;
                let free = it.next().is_some_and(|f| f.trim() == "free");
                Some((name, at, free, false))
            })
            .collect()
    });
    let give = switch("LARP_BUSINESS_GIVE").and_then(|v| {
        let (a, s) = v.split_once('@')?;
        Some((a.trim().parse().ok()?, crate::shopgoto::moment(s)?))
    });
    let log_every = switch("LARP_BUSINESS_LOG").and_then(|v| v.parse::<u64>().ok()).unwrap_or(0) * 1000;
    let probe_at = switch("LARP_BUSINESS_PROBE").and_then(|v| v.parse::<f64>().ok()).map(|s| (s * 1000.0) as u64);
    tracing::info!("business: on, {N} businesses; test buys {}, give {give:?}, log every {} s, probe {probe_at:?}", buys.len(), log_every / 1000);
    for b in &BUSINESSES {
        tracing::info!("business: {:08x} {} ({}, {:?}): {} at ({:.2} {:.2} {:.2}), {} a day", b.key, b.name, b.kind, b.tier, money(i64::from(b.price())), b.spot[0], b.spot[1], b.spot[2], money(i64::from(b.per_day())));
    }
    *STATE.lock().unwrap_or_else(|e| e.into_inner()) = Some(State {
        privacy_at: switch("LARP_BUSINESS_PRIVACY").map_or_else(Vec::new, |v| {
            v.split('|')
                .filter_map(|t| {
                    let (name, at) = t.trim().split_once('@')?;
                    Some((name.trim().to_owned(), crate::shopgoto::moment(at)?, false))
                })
                .collect()
        }),
        buys,
        give,
        log_every,
        log_next: 30_000,
        probe_at,
        ..State::default()
    });
}

/// Whether the player owns at least one business (the drug empire's gate).
pub(crate) fn owns_any() -> bool {
    crate::modsave::ready() && STATE.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|s| s.owned.iter().any(|o| *o))
}

/// The state's lines for the save being written (modsave): one per owned
/// business, `b <key> 1 <paid through> <private 0/1> [unpaid dollars]`.
pub(crate) fn save_lines() -> Vec<String> {
    let guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(s) = guard.as_ref() else { return Vec::new() };
    account_lines(s)
}

fn account_lines(s: &State) -> Vec<String> {
    let mut lines: Vec<_> = (0..ACCOUNTS).filter(|&i| s.owned[i]).map(|i| {
        let (key, name) = account(i);
        let private = u8::from(i < N && s.private[i]);
        let rest = if s.unpaid[i] > 0 { format!(" {}", s.unpaid[i]) } else { String::new() };
        format!("b {key:08x} 1 {} {private}{rest} # {name}", s.last[i])
    }).collect();
    lines.extend(s.reserved.iter().cloned());
    if let Some(p) = &s.daily {
        lines.push(p.record());
    } else if s.retry_at == u64::MAX {
        // Keep the quarantine through a second save instead of silently replaying.
        lines.push("b pending invalid".into());
    }
    lines
}

/// The state of the save loaded (modsave): what it owns, nothing else.
pub(crate) fn restore(lines: &[String]) {
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(s) = guard.as_mut() else { return };
    daily::reset();
    restore_accounts(s, lines);
    let owned: Vec<&str> = (0..ACCOUNTS).filter(|&i| s.owned[i]).map(|i| account(i).1).collect();
    tracing::info!("business: state restored: owned {owned:?}");
}

fn restore_accounts(s: &mut State, lines: &[String]) {
    s.owned = [false; ACCOUNTS];
    s.private = [false; N];
    s.last = [0; ACCOUNTS];
    s.unpaid = [0; ACCOUNTS];
    s.retry_at = 0;
    s.hold_until = 0;
    s.daily = None;
    s.reserved = lines.iter().filter(|line| line.starts_with("b reserved ")).cloned().collect();
    s.job = None;
    s.shown = None;
    s.said = None;
    for w in crate::modsave::tagged(lines, "b") {
        let (Some(key), Some(owned), Some(last)) = (w.first().and_then(|k| u32::from_str_radix(k, 16).ok()), w.get(1), w.get(2).and_then(|l| l.parse::<i64>().ok())) else { continue };
        if let Some(i) = account_index(key) {
            s.owned[i] = *owned == "1";
            s.last[i] = last;
            // (A fourth field since the club: older saves have none.)
            if i < N {
                s.private[i] = BUSINESSES[i].privacy && w.get(3).is_some_and(|p| *p == "1");
            }
            s.unpaid[i] = w.get(4).and_then(|v| v.parse().ok()).unwrap_or(0);
        }
    }
    let mut pending = crate::modsave::tagged(lines, "b").filter(|w| w.first() == Some(&"pending"));
    if let Some(w) = pending.next() {
        if pending.next().is_none() { s.daily = Payday::parse(s, &w); }
        if s.daily.is_none() {
            tracing::error!("business: invalid pending BuckMe receipt, automatic payouts paused");
            s.retry_at = u64::MAX;
        }
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
struct Takings {
    waiting: u32, // includes today's partial day, collectable at the door
    due: u32,
    through: i64,
}

fn accrued(last: i64, unpaid: u32, now: i64, rate: u32, days: i64) -> Takings {
    if last <= 0 || now < last {
        return Takings::default();
    }
    let rate = i64::from(rate);
    let cap = (rate * days).clamp(i64::from(unpaid), i64::from(u32::MAX));
    let elapsed = (now - last).min(days * DAY);
    let waiting = (i64::from(unpaid) + rate * elapsed / DAY).min(cap) as u32;
    // A full safe stopped earning. Don't count the overflow a second
    // time on the next tick. Otherwise keep the part-day progress.
    if i64::from(waiting) == cap {
        // A partial payment can leave a safe that fills before the day
        // ends. Keep the full amount available at the door until the
        // next daily payment instead of reopening space for old earnings.
        if elapsed < DAY && waiting > unpaid {
            return Takings { waiting, due: 0, through: last };
        }
        return Takings { waiting, due: waiting, through: now };
    }
    let due = (i64::from(unpaid) + rate * (elapsed / DAY)).min(cap) as u32;
    Takings { waiting, due, through: now - elapsed % DAY }
}

fn balance(s: &State, i: usize, now: i64) -> Takings {
    if !s.owned[i] {
        return Takings::default();
    }
    if i == COMPANY {
        return accrued(s.last[i], s.unpaid[i], now, dividend(), cap_days());
    }
    if BUSINESSES[i].tier != Tier::Legal {
        return Takings::default();
    }
    accrued(s.last[i], s.unpaid[i], now, upgrades::per_day(i), upgrades::cap_days(i))
}

fn takings(s: &State, i: usize, now: i64) -> u32 {
    balance(s, i, now).waiting
}

/// Keep the action prefix in the form consumed by the input handler.
/// The HUD translates the complete line when it is displayed.
fn collection_prompt(amount: u32, name: &str) -> String {
    format!("Hold Y   Collect {} from {name}", larp_i18n::money(i64::from(amount)))
}

/// Allocate only the amount the bank confirmed, in catalogue order.
fn settle(batch: &[Takings], mut credit: u32, last: &mut [i64], unpaid: &mut [u32]) {
    for (i, t) in batch.iter().enumerate() {
        let paid = t.due.min(credit);
        if paid != 0 {
            last[i] = t.through;
            unpaid[i] = t.due - paid;
            credit -= paid;
        }
    }
    debug_assert_eq!(credit, 0);
}

/// Keep the original rates and paid-through dates with the request. A save
/// can commit between the native credit and the next script tick. The
/// account row then still describes the unpaid day, with this receipt
/// allowing either inventory snapshot to be recovered without a replay.
struct Payday {
    receipt: daily::Receipt,
    at: i64,
    batch: [Takings; ACCOUNTS],
}

impl Payday {
    fn record(&self) -> String {
        let mut line = format!("b pending {} {}", self.at, self.receipt.record());
        for (i, t) in self.batch.iter().enumerate().filter(|(_, t)| t.due != 0) {
            line.push_str(&format!(" {:08x}:{}:{}", account(i).0, t.due, t.through));
        }
        line
    }

    fn parse(s: &State, words: &[&str]) -> Option<Self> {
        let at = words.get(1)?.parse::<i64>().ok()?;
        let mut end = 7;
        if words.get(end) == Some(&"alternate") { end += 1; }
        if words.get(end) == Some(&"held") { end += 1; }
        let receipt = daily::Receipt::parse(words.get(2..end)?)?;
        let mut batch = [Takings::default(); ACCOUNTS];
        let mut total = 0u64;
        for part in words.get(end..)? {
            let mut fields = part.split(':');
            let i = account_index(u32::from_str_radix(fields.next()?, 16).ok()?)?;
            let due = fields.next()?.parse::<u32>().ok()?;
            let through = fields.next()?.parse::<i64>().ok()?;
            if fields.next().is_some() || !s.owned[i] || s.last[i] <= 0 || batch[i].due != 0
                || due == 0 || through < s.last[i] || through > at { return None; }
            batch[i] = Takings { waiting: due, due, through };
            total += u64::from(due);
        }
        (u64::from(receipt.amount) <= total).then_some(Self { receipt, at, batch })
    }
}

fn booked(s: &mut State, batch: &[Takings], paid: u32, due: u64, clock: i64, alternate: bool) {
    if crate::shopphonepage::banktrace::ENABLED {
        let mut left = paid;
        for (i, t) in batch.iter().enumerate() {
            let share = left.min(t.due);
            if share != 0 {
                let (key, name) = account(i);
                tracing::info!("bank trace: confirmed clock={clock} total={paid} business={key:08x} {name} share={share} through={}", t.through);
                left -= share;
            }
        }
    }
    settle(batch, paid, &mut s.last, &mut s.unpaid);
    s.shown = None;
    let (bank, message) = if alternate {
        ("alternate bank", "Your businesses paid {0} into your bank account.")
    } else {
        ("BuckMe", "Your businesses paid {0} into BuckMe.")
    };
    tracing::info!("business: daily deposit {paid} of {due} to {bank} at {clock}");
    menu::status_args(message, &[&larp_i18n::money(i64::from(paid))]);
}

// Reconcile only after loading a save, when no old request can still
// complete. Keep the original receipt for audit. Reserve the maximum
// possible credit, never calculate a shortfall from today's balance.
fn isolate_restored(s: &mut State, capped: Option<u32>, now: u64) -> bool {
    let Some(p) = &s.daily else { return false };
    if !p.receipt.held || !p.receipt.restored() || s.retry_at == u64::MAX { return false; }
    let requested = p.receipt.amount;
    let reserve = capped.filter(|&n| n > 0 && n < requested && p.receipt.alternate())
        .unwrap_or(requested);
    let original = p.record();
    let archived = format!("b reserved {reserve} {original}");
    if s.reserved.iter().any(|line| line.ends_with(&original)) { return false; }
    // Same catalogue order as a real deposit. Unrequested proceeds and
    // subsequent game days stay available to BOTH automatic and door collection.
    settle(&p.batch, reserve, &mut s.last, &mut s.unpaid);
    s.reserved.push(archived);
    s.daily = None;
    s.shown = None;
    s.retry_at = now.saturating_add(1000);
    tracing::warn!("business: old deposit isolated without replay, reserved {reserve} of {requested}, eligible remainder {}", requested - reserve);
    true
}

fn finish_daily(s: &mut State, result: daily::Result, now: u64) {
    let Some(p) = s.daily.as_mut() else { return };
    match result {
        daily::Result::Waiting => return,
        daily::Result::Uncertain => {
            p.receipt.held = true;
            if s.retry_at == 0 {
                tracing::warn!("business: bank confirmation outstanding, automatic replay blocked");
            }
            s.retry_at = now.saturating_add(5000);
            return;
        }
        daily::Result::Refused => {
            tracing::info!("business: bank credit not received, keeping the day's takings");
            s.retry_at = now.saturating_add(60_000);
        }
        daily::Result::Credited(paid) => {
            if paid == 0 || paid > p.receipt.amount { return; }
            let (batch, at) = (p.batch, p.at);
            let due = batch.iter().map(|t| u64::from(t.due)).sum::<u64>();
            let alternate = p.receipt.alternate();
            booked(s, &batch, paid, due, at, alternate);
            s.retry_at = if u64::from(paid) < due { now.saturating_add(60_000) } else { 0 };
        }
    }
    s.daily = None;
}

/// An unresolved daily payment may have released the live payment slot.
/// Do not let a vault deposit be mistaken for the missing daily credit.
pub(crate) fn daily_outstanding() -> bool {
    STATE.try_lock().map_or(true, |guard| guard.as_ref().is_some_and(|s| s.daily.is_some()))
}

/// # Safety
/// Called on the script thread by modsave with its save guard held and
/// the active inventory sampled between money requests.
pub(crate) unsafe fn deposit_due(image: usize, inventory: u32, all: &[crate::shop::Item], now: u64) -> Option<Vec<crate::shop::Item>> {
    if OFF.load(Ordering::Relaxed) || !CHECKED.load(Ordering::Relaxed)
        || !crate::modsave::ready() || menu::world_ms().is_none() {
        return None;
    }
    let mut guard = STATE.try_lock().ok()?;
    let s = guard.as_mut()?;
    if !s.owned.contains(&true) || crate::shopconfig::int(crate::shopconfig::K::AUTO_COLLECT) == 0 { return None; }
    // Only the title's own objective extends the long hold. Observe it even
    // before a day comes due, and clear it on every change of save.
    if image + CUTSCENE == 0 { return None; }
    let cutscene = unsafe { call(image + CUTSCENE, &[]) }[0] & 0xff != 0;
    s.hold_until = hold_until(s.hold_until, crate::shophud::title_objective_shows(image), cutscene, now);
    if s.job.is_some() || s.daily.is_some() || now < s.retry_at { return None; }
    // SAFETY: the caller is on the script thread.
    let clock = unsafe { crate::shopclock::epoch(image) };
    // Refresh the clock before testing for a pause. The first sample
    // after waking can be the one immediately before an autosave.
    if crate::shopclock::standing() { return None; }
    let batch: [Takings; ACCOUNTS] = std::array::from_fn(|i| balance(s, i, clock));
    let due = batch.iter().map(|t| u64::from(t.due)).sum::<u64>();
    if due == 0 { return None; }
    if now < s.hold_until {
        s.retry_at = s.hold_until.min(now.saturating_add(30_000));
        tracing::info!("business: holding {due} for BuckMe until {} ms", s.hold_until);
        return None;
    }
    // SAFETY: same idle inventory, still in the save guard. An alternate
    // bank is chosen only before a request, if the normal stack is absent.
    match unsafe { daily::begin(image, inventory, all, due, now) } {
        Some(daily::Start::Extended(paid, after)) => {
            booked(s, &batch, paid, due, clock, false);
            s.retry_at = now.saturating_add(5000);
            Some(after)
        }
        Some(daily::Start::Sent(receipt)) => {
            tracing::info!("business: bank credit {} requested at {clock}", receipt.amount);
            s.daily = Some(Payday { receipt, batch, at: clock });
            s.shown = None;
            s.retry_at = 0;
            NEXT_MS.store(0, Ordering::Relaxed);
            None
        }
        None => {
            s.retry_at = now.saturating_add(60_000);
            None
        }
    }
}

fn transfer(s: &mut State, i: usize, clock: i64, paid: Option<i64>) -> String {
    s.owned[i] = true;
    s.last[i] = clock;
    let cost = paid.map_or_else(|| larp_i18n::tr("at no charge"),
        |v| larp_i18n::tr_args("for {0}", &[&larp_i18n::money(v)]));
    if i == COMPANY {
        return larp_i18n::tr_args("Welcome back, Chairman. PandaMart is yours {0}.", &[&cost]);
    }
    crate::shopmap::refresh();
    let b = &BUSINESSES[i];
    let message = larp_i18n::tr_args("{0} is now yours, {1}. It pays {2} a day into BuckMe. Hold Y {3} to collect early.",
        &[&b.listing(), &cost, &larp_i18n::money(i64::from(b.per_day())), &collect_where_word(b)]);
    let breakdown = larp_i18n::tr_args("Base daily revenue {0}, expenses {1}, net {2}.", &[
        &larp_i18n::money(i64::from(b.gross_per_day())),
        &larp_i18n::money(i64::from(b.gross_per_day() - b.per_day())),
        &larp_i18n::money(i64::from(b.per_day())),
    ]);
    format!("{message} {breakdown}")
}

pub(crate) const STARTUP_FAILURE: &str =
    "Startup check failed. Close the game and restart with only PandaMart enabled. Check phonemod.log.";

fn purchase_unavailable(name: &str, startup_failed: bool) -> String {
    let why = if startup_failed { STARTUP_FAILURE } else { "Businesses are not ready yet. Try again in a moment." };
    larp_i18n::tr_args("{0} not bought. {1}", &[name, &larp_i18n::tr(&why)])
}

/// The menu asked for business `key`: bought at once with the free price,
/// else its price is charged (the purchase ends in a later tick). The
/// status line's text.
///
/// # Safety
/// On the hook's script thread, inside a native call.
pub(crate) unsafe fn buy(image: usize, handler: usize, key: u32) -> String {
    let Some(i) = account_index(key) else { return "Not a business.".into() };
    let (_, name) = account(i);
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let off = OFF.load(Ordering::Relaxed);
    let Some(s) = guard.as_mut().filter(|_| !off) else {
        return purchase_unavailable(name, off);
    };
    if !crate::modsave::ready() {
        return larp_i18n::tr_args("{0} not bought. Wait until the game has loaded.", &[name]);
    }
    if s.owned[i] {
        if i == COMPANY {
            return larp_i18n::tr("Welcome back, Chairman. You already own PandaMart.");
        }
        return larp_i18n::tr_args("You already own {0}. Hold Y {1} to collect its takings.", &[name, &collect_where_word(&BUSINESSES[i])]);
    }
    if i == COMPANY && matches!(&s.job, Some(Job { what: What::Buy { i: COMPANY, .. }, .. })) {
        return larp_i18n::tr("PandaMart payment is already processing. Please wait.");
    }
    if s.job.is_some() {
        return larp_i18n::tr_args("{0} not bought. Another payment is in progress. Try again in a moment.", &[name]);
    }
    // SAFETY: by contract, throughout.
    unsafe {
        let me = call(handler, &[]);
        if me[0] == 0 && me[1] == 0 {
            return larp_i18n::tr_args("{0} not bought. Wait until you are in the game world.", &[name]);
        }
        if menu::free() {
            let now = crate::shopclock::epoch(image);
            tracing::info!("business: bought {name} free at clock {now}");
            return transfer(s, i, now, None);
        }
        let price = if i == COMPANY { company_price() } else { BUSINESSES[i].price() };
        let inventory = call(image + INVENTORY_ID_FROM_PED, &[me[0], me[1]])[0] as u32;
        match crate::shopmoney::start(image, inventory, Ask::Charge(price), "a business") {
            Ok(ticket) => {
                tracing::info!("business: buying {name} for {}", money(i64::from(price)));
                s.job = Some(Job { what: What::Buy { i, price }, ticket });
                larp_i18n::tr_args("Buying {0} for {1}.", &[name, &larp_i18n::money(i64::from(price))])
            }
            Err(why) => {
                tracing::warn!("business: {name} not bought: {why}");
                larp_i18n::tr_args("{0} not bought. {1}", &[name, &larp_i18n::tr(&why)])
            }
        }
    }
}

/// The line at a business for the player at `pos` (on foot), with how far
/// its spot is, and a held Y there. None when he is at none.
///
/// # Safety
/// On the hook's script thread, inside a native call.
unsafe fn spot_line(image: usize, s: &mut State, me: [u64; 2], pos: [f32; 3], pressed: bool) -> Option<(f32, String)> {
    let Some(i) = (0..N).find(|&i| s.owned[i] && near(pos, spot_of(s, i))) else {
        // At one not owned: where to buy it.
        let i = (0..N).find(|&i| !s.owned[i] && near(pos, spot_of(s, i)))?;
        let b = &BUSINESSES[i];
        return Some((flat(pos, spot_of(s, i)), larp_i18n::tr_args("{0} is for sale for {1}. Buy it in PandaMart on your phone.", &[&b.listing(), &larp_i18n::money(i64::from(b.price()))])));
    };
    let d = flat(pos, spot_of(s, i));
    let b = &BUSINESSES[i];
    if let Some((line, until)) = &s.said {
        if Instant::now() < *until {
            return Some((d, line.clone()));
        }
    }
    if s.daily.as_ref().is_some_and(|p| p.receipt.held) || s.retry_at == u64::MAX {
        return Some((d, larp_i18n::tr("Collection paused until BuckMe confirms the last deposit.")));
    }
    if s.job.is_some() || s.daily.is_some() {
        return Some((d, larp_i18n::tr_args("Collecting from {0}.", &[b.name])));
    }
    // SAFETY: by contract.
    let now = unsafe { crate::shopclock::epoch(image) };
    if pressed {
        if let Some((j, amount, at)) = s.shown.filter(|&(j, a, t)| j == i && a > 0 && t <= now && a == takings(s, i, t)) {
            // SAFETY: by contract.
            let inventory = unsafe { call(image + INVENTORY_ID_FROM_PED, &[me[0], me[1]]) }[0] as u32;
            // SAFETY: by contract.
            match unsafe { crate::shopmoney::start(image, inventory, Ask::Income(amount), "a business's takings") } {
                Ok(ticket) => {
                    tracing::info!("business: Y held at {}: collecting {} (clock {now}, last {})", b.name, money(i64::from(amount)), s.last[j]);
                    s.job = Some(Job { what: What::Collect { i: j, amount, at }, ticket });
                    return Some((d, larp_i18n::tr_args("Collecting {0} from {1}.", &[&larp_i18n::money(i64::from(amount)), b.name])));
                }
                Err(why) => {
                    tracing::warn!("business: collection at {} failed: {why}", b.name);
                    s.said = Some((larp_i18n::tr_args("Not collected from {0}. {1}", &[b.name, &larp_i18n::tr(&why)]), Instant::now() + Duration::from_secs(4)));
                }
            }
        }
    }
    let amount = takings(s, i, now);
    s.shown = Some((i, amount, now));
    Some((
        d,
        if amount > 0 { collection_prompt(amount, b.name) } else { larp_i18n::tr_args("{0} has no takings yet. It earns {1} a day.", &[b.name, &larp_i18n::money(i64::from(upgrades::per_day(i)))]) },
    ))
}

/// Where business `i`'s takings are collected: a spot measured this run
/// (`LARP_BUSINESS_SPOTPROBE`), else the table's.
fn spot_of(s: &State, i: usize) -> [f32; 4] {
    s.spots[i].unwrap_or(BUSINESSES[i].spot)
}

fn flat(pos: [f32; 3], spot: [f32; 4]) -> f32 {
    ((pos[0] - spot[0]).powi(2) + (pos[1] - spot[1]).powi(2)).sqrt()
}

const COLLECTION_RADIUS: f32 = 2.5;

fn near(pos: [f32; 3], spot: [f32; 4]) -> bool {
    flat(pos, spot) < COLLECTION_RADIUS && (pos[2] - spot[2]).abs() < 3.0
}

/// Keep the club's map marker outside even though collection happens inside.
pub(crate) fn wanted_blips() -> Vec<crate::shopmap::Marker> {
    if !crate::modsave::ready() {
        return Vec::new();
    }
    let guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(s) = guard.as_ref() else { return Vec::new() };
    business_markers(&s.owned)
}

pub(crate) fn business_markers(owned: &[bool]) -> Vec<crate::shopmap::Marker> {
    use crate::shopmap::{Marker, Status, Want};
    BUSINESSES.iter().zip(owned).map(|(b, &held)| {
        let at = b.blip.unwrap_or([b.spot[0], b.spot[1], b.spot[2]]);
        let pin = Want { key: b.key, at, sprite: SPRITE, label: b.label };
        Marker::new(pin, b.name, if held { Status::Owned } else { Status::ForSale })
    }).collect()
}

/// On every call of the shop's hook: jobs, the line at a spot, test switches.
pub(crate) fn tick(image: usize, handler: usize) {
    if OFF.load(Ordering::Relaxed) || image == 0 || handler == 0 {
        return;
    }
    let now = ms();
    if now < NEXT_MS.load(Ordering::Relaxed) {
        return;
    }
    NEXT_MS.store(now + 100, Ordering::Relaxed);
    let Ok(mut guard) = STATE.try_lock() else { return };
    let Some(s) = guard.as_mut() else { return };
    // SAFETY: on the hook's script thread inside a native call; the build
    // is checked before anything else is done.
    unsafe { step(image, handler, s, now) };
    // While a request is out, its end is looked for often.
    if s.job.is_some() || daily::busy() {
        NEXT_MS.store(now + 5, Ordering::Relaxed);
    }
}

static CHECKED: AtomicBool = AtomicBool::new(false);

/// # Safety
/// As `call`.
unsafe fn step(image: usize, handler: usize, s: &mut State, now: u64) {
    if !CHECKED.swap(true, Ordering::Relaxed) {
        if let Err(e) = crate::shopnames::build_check(image) {
            tracing::warn!("business: off: {e}");
            OFF.store(true, Ordering::Relaxed);
            crate::shopprompt::offer(Source::Business, None);
            return;
        }
    }
    // SAFETY: by contract, throughout.
    unsafe {
        let me = call(handler, &[]);
        let me = [me[0], me[1]];
        if me == [0, 0] || !crate::modsave::ready() {
            crate::shopprompt::offer(Source::Business, None);
            return;
        }
        let inventory = call(image + INVENTORY_ID_FROM_PED, &[me[0], me[1]])[0] as u32;
        let clock = crate::shopclock::epoch(image);
        let sample_ms = crate::shop::now_ms();
        if let Some(p) = &s.daily && sample_ms >= s.retry_at {
            let observed = p.receipt.poll(image, inventory, sample_ms);
            let restored = observed == daily::Result::Uncertain && p.receipt.restored() && p.receipt.held;
            let cap = if restored { p.receipt.held_limit(image, inventory) } else { None };
            if !restored || !isolate_restored(s, cap, sample_ms) {
                finish_daily(s, observed, sample_ms);
            }
        }
        // Initialise missing dates only. Turning back the game clock
        // must not make an already paid day eligible again.
        for i in 0..ACCOUNTS {
            if s.owned[i] && clock > 0 && s.last[i] <= 0 {
                s.last[i] = clock;
            }
        }
        if let Some(job) = s.job.take() {
            match crate::shopmoney::take(job.ticket) {
                Some(o) => finish(s, job.what, &o, clock),
                None => s.job = Some(job),
            }
        }
        if s.probe_at.is_some_and(|t| now >= t) {
            s.probe_at = None;
            probe(image, inventory);
        }
        if let Some((amount, _)) = s.give.filter(|g| crate::shopgoto::due(g.1, now)) {
            s.give = None;
            match crate::shopmoney::start(image, inventory, Ask::Income(amount), "a test income") {
                Ok(ticket) => s.job = Some(Job { what: What::Give { amount }, ticket }),
                Err(e) => tracing::warn!("business: test income of {amount} not sent: {e}"),
            }
        }
        if let Some(n) = s.privacy_at.iter().position(|p| !p.2 && crate::shopgoto::due(p.1, now)) {
            s.privacy_at[n].2 = true;
            match named(&s.privacy_at[n].0).filter(|b| b.privacy) {
                Some(b) => {
                    let i = BUSINESSES.iter().position(|x| x.key == b.key).unwrap_or(0);
                    if s.owned[i] {
                        s.private[i] = !s.private[i];
                        tracing::info!("business: LARP_BUSINESS_PRIVACY: {} made {}", b.name, if s.private[i] { "private" } else { "open" });
                    } else {
                        tracing::warn!("business: LARP_BUSINESS_PRIVACY: {} is not owned", b.name);
                    }
                }
                None => tracing::warn!("business: LARP_BUSINESS_PRIVACY: no business with a privacy row named {}", s.privacy_at[n].0),
            }
        }
        if s.job.is_none() {
            if let Some(n) = s.buys.iter().position(|b| !b.3 && crate::shopgoto::due(b.1, now)) {
                s.buys[n].3 = true;
                let (name, free) = (s.buys[n].0.clone(), s.buys[n].2);
                let key = if name.eq_ignore_ascii_case("PandaMart") { Some(menu::PANDAMART) } else { named(&name).map(|b| b.key) };
                if let Some(key) = key {
                    tracing::info!("business: LARP_BUSINESS_BUY asks for {name} (free {free})");
                    menu::set_free(free);
                    menu::ask(key);
                } else {
                    tracing::warn!("business: LARP_BUSINESS_BUY: no business named {name}");
                }
            }
        }
        let r = call(image + GET_ENTITY_COORDS, &[me[0], me[1], 1]);
        let pos = [f32::from_bits(r[0] as u32), f32::from_bits((r[0] >> 32) as u32), f32::from_bits(r[1] as u32)];
        // The line where he stands: on foot, in the world (not over the
        // loading screen, run 105). The press is taken before the line is
        // offered again.
        let pressed = crate::shopprompt::pressed(Source::Business);
        let in_vehicle = call(image + IN_ANY_VEHICLE, &[me[0], me[1], 0, 0, 0])[0] & 0xff != 0;
        let line = if in_vehicle || menu::world_ms().is_none() { None } else { spot_line(image, s, me, pos, pressed) };
        crate::shopprompt::offer(Source::Business, line);
        // LARP_BUSINESS_SPOTPROBE=1: 3 s after the player comes within 30 m
        // of a business, the nearest open-sky point at street height around
        // its blip point is measured and he is put there (a frame 4 s on).
        // (=1: every business; else a comma list of name parts.)
        if let Some(which) = switch("LARP_BUSINESS_SPOTPROBE").filter(|_| menu::world_ms().is_some_and(|w| w > 5000)) {
            let listed = |i: usize| which == "1" || which.split(',').any(|w| named(w).is_some_and(|b| b.key == BUSINESSES[i].key));
            let flat2 = |b: [f32; 4]| ((pos[0] - b[0]).powi(2) + (pos[1] - b[1]).powi(2)).sqrt();
            match s.probing {
                None => {
                    if let Some(i) = (0..N).find(|&i| listed(i) && s.spots[i].is_none() && flat2(BUSINESSES[i].spot) < 30.0) {
                        s.probing = Some((i, now));
                    }
                }
                Some((i, since)) if now >= since + 3000 => {
                    s.probing = None;
                    match spot_probe(image, i) {
                        Some(spot) => {
                            s.spots[i] = Some(spot);
                            let p = place3([spot[0], spot[1], spot[2]]);
                            call(image + REQUEST_COLLISION, &[p[0], p[1]]);
                            call(image + SET_ENTITY_COORDS, &[me[0], me[1], p[0], p[1], 0, 0, 0, 0, 0]);
                            call(image + SET_ENTITY_HEADING, &[me[0], me[1], u64::from(spot[3].to_bits())]);
                            s.shots.push(now + 4000);
                        }
                        None => s.spots[i] = Some(BUSINESSES[i].spot),
                    }
                }
                _ => {}
            }
        }
        if let Some(p) = s.shots.iter().position(|&t| now >= t) {
            s.shots.remove(p);
            if let Some(dir) = switch("LARP_CAPTURE") {
                let _ = std::fs::write(std::path::Path::new(&dir).join("now"), b"");
                tracing::info!("business: frame asked for");
            }
        }
        if s.log_every != 0 && now >= s.log_next {
            s.log_next = now + s.log_every;
            let all = crate::shopmoney::stacks(image, inventory);
            let c = crate::shopclock::now(image);
            let line: Vec<String> = (0..ACCOUNTS).filter(|&i| s.owned[i]).map(|i| format!("{} owned, takings {} (last {}, {:.2} days ago)", account(i).1, money(i64::from(takings(s, i, clock))), s.last[i], (clock - s.last[i]) as f64 / DAY as f64)).collect();
            tracing::info!(
                "business state: clock {clock} ({:02}:{:02}, {} ms a game minute); cash {} in {} stacks; {}",
                c.hours,
                c.minutes,
                crate::shopclock::ms_per_minute(image),
                money(crate::shopmoney::total(&all)),
                all.len(),
                if line.is_empty() { "none owned".to_owned() } else { line.join("; ") }
            );
        }
    }
}

fn place3(v: [f32; 3]) -> [u64; 2] {
    [u64::from(v[0].to_bits()) | u64::from(v[1].to_bits()) << 32, u64::from(v[2].to_bits())]
}

/// Business `i`'s collection spot measured around its blip point: the
/// nearest point (1 to 20 m, 24 directions) where the first surface below
/// a point 40 m up is at street height (no roof: between 3 m below the
/// blip point and 0.3 m above it), 1 m above that ground (as
/// GET_ENTITY_COORDS gives a standing ped), facing the blip point.
///
/// # Safety
/// As `call`.
unsafe fn spot_probe(image: usize, i: usize) -> Option<[f32; 4]> {
    let b = &BUSINESSES[i];
    let [bx, by, bz, _] = b.spot;
    for step in 0..39 {
        let r = 1.0 + step as f32 * 0.5;
        for d in 0..24 {
            let a = d as f32 * std::f32::consts::TAU / 24.0;
            let (dx, dy) = (a.sin(), a.cos());
            let (x, y) = (bx + dx * r, by + dy * r);
            let p = place3([x, y, bz + 40.0]);
            let mut ground = [0u64; 4];
            let mut normal = [0u64; 4];
            // SAFETY: by contract; the native writes one float at the first
            // pointer (run 98) and a place at the second.
            let ok = unsafe { call(image + GROUND_Z, &[p[0], p[1], ground.as_mut_ptr() as u64, normal.as_mut_ptr() as u64]) }[0] & 0xff != 0;
            let gz = f32::from_bits(ground[0] as u32);
            // Not inside an interior either (run 106: a point in the coffee
            // shop's interior had no floor until it streamed; the player fell).
            let stand = place3([x, y, gz + 1.0]);
            // SAFETY: by contract.
            let inside = unsafe { call(image + GET_INTERIOR_AT_COORDS, &[stand[0], stand[1]]) }[0] as i32 != 0;
            if ok && gz.is_finite() && gz > bz - 3.0 && gz < bz + 0.3 && !inside {
                let heading = (dx).atan2(-dy).to_degrees().rem_euclid(360.0);
                let spot = [x, y, gz + 1.0, heading];
                tracing::info!("business: spot probe {}: ({:.2}, {:.2}, {:.2}, {:.0}), {r:.1} m from the blip point, ground {gz:.2} (blip z {bz:.2})", b.name, spot[0], spot[1], spot[2], spot[3]);
                return Some(spot);
            }
        }
    }
    tracing::info!("business: spot probe {}: no open sky at street height within 20 m", b.name);
    None
}

fn finish_purchase(s: &mut State, i: usize, price: u32, o: &crate::shopmoney::Outcome, clock: i64) -> String {
    let (_, name) = account(i);
    let (before, after) = (money(o.before), money(o.after));
    if o.charged() && o.delta() == -i64::from(price) {
        tracing::info!("business: bought {name} for {}: cash {before} -> {after} (request state {:?})", money(i64::from(price)), o.state);
        return transfer(s, i, clock, Some(i64::from(price)));
    }
    if o.charged_some() {
        tracing::warn!("business: {name} payment mismatch: cash {before} -> {after}, expected {}", money(i64::from(price)));
        // A refunded or incomplete charge cannot transfer the company.
        if i == COMPANY {
            return larp_i18n::tr_args("PandaMart not bought. Check your balance before retrying. Net charge {0}.", &[&larp_i18n::money(-o.delta())]);
        }
        // Preserve the storefront policy when a native refund falls short.
        return transfer(s, i, clock, Some(-o.delta()));
    }
    tracing::warn!("business: {name} not bought: request state {:?} code {:#x}, cash {before} -> {after}", o.state, o.code);
    larp_i18n::tr_args("{0} not bought: {1}. Nothing was taken.", &[name, &o.why()])
}

/// A job's money request has ended: its outcome applied.
fn finish(s: &mut State, what: What, o: &crate::shopmoney::Outcome, clock: i64) {
    let (before, after, code) = (money(o.before), money(o.after), o.code);
    match what {
        What::Buy { i, price } => {
            menu::status(finish_purchase(s, i, price, o, clock));
        }
        What::Collect { i, amount, at } => {
            let b = &BUSINESSES[i];
            let got = o.paid_in();
            s.shown = None;
            if got == i64::from(amount) {
                s.last[i] = at;
                s.unpaid[i] = 0;
                tracing::info!("business: collected {} from {}: cash {before} -> {after} (request state {:?})", money(got), b.name, o.state);
                let line = larp_i18n::tr_args("Collected {0} from {1}", &[&larp_i18n::money(got), b.name]);
                menu::status(line.clone());
                s.said = Some((line, Instant::now() + Duration::from_secs(5)));
            } else if got > 0 {
                // Less came in than asked (a full wallet or account): what
                // did not stays to be collected.
                let short = (i64::from(amount) - got).max(0);
                s.last[i] = at;
                s.unpaid[i] = short as u32;
                tracing::warn!("business: collected at {}: cash went {before} -> {after} ({}), not by {}; {} stays to collect", b.name, money(got), money(i64::from(amount)), money(short));
                s.said = Some((larp_i18n::tr_args("Collected {0} from {1}. Your bank is full: collect the other {2} later.", &[&larp_i18n::money(got), b.name, &larp_i18n::money(short)]), Instant::now() + Duration::from_secs(5)));
            } else {
                tracing::warn!("business: collection at {} failed: request state {:?} code {code:#x}, cash {before} -> {after}", b.name, o.state);
                s.said = Some((larp_i18n::tr_args("Not collected from {0}: the game refused the payment. If your bank is full, spend some first.", &[b.name]), Instant::now() + Duration::from_secs(5)));
            }
        }
        What::Give { amount } => {
            tracing::info!("business: test income {}: request state {:?} code {code:#x}, cash {before} -> {after} ({})", money(i64::from(amount)), o.state, money(o.delta()));
        }
    }
}

/// `LARP_BUSINESS_PROBE`: the cash item's own costs, the cash stacks by
/// where they hang, the clock and the label texts (read only).
///
/// # Safety
/// As `call`.
unsafe fn probe(image: usize, inventory: u32) {
    // SAFETY: by contract, throughout.
    unsafe {
        let cash = crate::shopmoney::CASH;
        let n = call(image + COSTS_COUNT, &[u64::from(cash), 0])[0] as u32;
        let mut keys = Vec::new();
        for i in 0..n.min(8) {
            let mut out = [0u64; 64];
            if call(image + COST, &[u64::from(cash), u64::from(i), out.as_mut_ptr() as u64, 0, 0])[0] & 0xff != 0 {
                keys.push(out[0] as u32);
            }
        }
        let mut info = [0u64; 96];
        call(image + ITEM_INFO, &[u64::from(cash), info.as_mut_ptr() as u64, 0]);
        tracing::info!("business probe: currency_cash: {n} costs {keys:x?}; info {:x?}; owned count {}", &info[..6], call(image + COUNT_WITH_ITEMID, &[u64::from(inventory), u64::from(cash), 0])[0] as i64);
        let all = crate::shopmoney::stacks(image, inventory);
        let good = crate::shopmoney::good(&all);
        let mut places: Vec<(([u32; 4], u32), usize, i64)> = Vec::new();
        for c in &all {
            match places.iter_mut().find(|p| p.0 == (c.parent, c.slot)) {
                Some(p) => {
                    p.1 += 1;
                    p.2 += c.count;
                }
                None => places.push(((c.parent, c.slot), 1, c.count)),
            }
        }
        tracing::info!("business probe: {} cash stacks, {} in all, {} that can pay", all.len(), money(crate::shopmoney::total(&all)), good.len());
        for ((parent, slot), k, sum) in places.iter().take(12) {
            let p = {
                let mut key = [0u32; 16];
                key[..4].copy_from_slice(parent);
                let mut out = [0u32; 64];
                let ok = call(image + GET_ITEM, &[u64::from(inventory), key.as_mut_ptr() as u64, out.as_mut_ptr() as u64, 0])[0] & 0xff != 0;
                if ok { out[4] } else { 0 }
            };
            let name = crate::shopnames::item_name(image, p).0;
            tracing::info!("business probe: cash under {:08x}:{:08x}:{:08x}:{:08x} (item {p:08x} {name:?}) slot {slot:08x}: {k} stacks, {}", parent[0], parent[1], parent[2], parent[3], money(*sum));
        }
        for c in good.iter().take(3) {
            let below = children(image, inventory, c.guid);
            tracing::info!("business probe: a good stack {:08x}:{:08x} count {} parent {:08x}:{:08x} slot {:08x}, {} below", c.guid[2], c.guid[3], c.count, c.parent[2], c.parent[3], c.slot, below.len());
        }
        let c = crate::shopclock::now(image);
        tracing::info!("business probe: clock {} ({:02}:{:02}), {} ms a game minute", c.epoch, c.hours, c.minutes, crate::shopclock::ms_per_minute(image));
        let labels = BUSINESSES.iter().map(|b| (b.name, b.label)).chain([("home Pegassi", 0xe8e1_9f36), ("home Bayside", 0x33d5_374f), ("home motel", 0x25da_b739)]);
        let texts: Vec<String> = labels.map(|(n, l)| format!("{n} {l:08x} = {:?}", crate::shopnames::text_of(image, l).map(|t| crate::shopnames::plain(&t)))).collect();
        tracing::info!("business probe: label texts: {}", texts.join("; "));
    }
}

/// Only cash available at an actual collection spot belongs in the butler's report.
///
/// # Safety
/// On the hook's script thread, inside a native call (the clock is read).
pub(crate) unsafe fn phone_view(image: usize) -> Option<Vec<(u32, bool, u32)>> {
    // SAFETY: by contract.
    Some(unsafe { phone_accounts(image) }?.stores)
}

pub(crate) struct PhoneAccounts {
    pub stores: Vec<(u32, bool, u32)>,
    pub company: menu::Live,
}

/// The phone also shows corporate dividends. Read everything at the same clock.
///
/// # Safety
/// On the hook's script thread, inside a native call (the clock is read).
pub(crate) unsafe fn phone_accounts(image: usize) -> Option<PhoneAccounts> {
    let guard = STATE.try_lock().ok()?;
    let s = guard.as_ref()?;
    // SAFETY: by contract.
    let now = unsafe { crate::shopclock::epoch(image) };
    let company = if let Some(Job { what: What::Buy { i: COMPANY, price }, ticket }) = &s.job {
        company_pending(*price, crate::shopmoney::paid_so_far(*ticket))
    } else {
        company_live(Some((s.owned[COMPANY], takings(s, COMPANY, now))))
    };
    let stores = (0..N).map(|i| (account(i).0, s.owned[i], takings(s, i, now))).collect();
    Some(PhoneAccounts { stores, company })
}

fn company_pending(price: u32, paid: Option<i64>) -> menu::Live {
    let progress = match paid {
        Some(n) if price > 0 => larp_i18n::tr_args("Processing: {0}%", &[&(100 * n / i64::from(price)).clamp(0, 99).to_string()]),
        _ => larp_i18n::tr("Verifying payment."),
    };
    menu::Live {
        disabled: true,
        price: Some(larp_i18n::tr("Pending")),
        lines: vec![progress, larp_i18n::tr("Wait for payment to finish before saving or quitting.")],
        ..Default::default()
    }
}

pub(crate) fn company_live(status: Option<(bool, u32)>) -> menu::Live {
    match status {
        None => menu::Live { price: Some("Loading".into()), disabled: true, ..Default::default() },
        Some((false, _)) => menu::Live { button: Some(larp_i18n::tr("Acquire")), ..Default::default() },
        Some((true, waiting)) => menu::Live {
            tag: Some(menu::CHAIRMAN.into()),
            button: Some(menu::CHAIRMAN.into()),
            lines: vec![larp_i18n::tr("Welcome back, Chairman."), larp_i18n::tr_args("Accrued dividends: {0}.", &[&larp_i18n::money(i64::from(waiting))])],
            disabled: true,
            price: Some("Owned".into()),
            ..Default::default()
        },
    }
}

#[cfg(test)]
mod daily_tests {
    use super::*;

    #[test]
    fn manual_collection_prompt_keeps_the_input_marker() {
        let line = collection_prompt(671, "247 - Bayside");
        assert!(line.starts_with("Hold Y   Collect "));
        assert!(line.ends_with(" from 247 - Bayside"));
    }

    #[test]
    fn only_title_objectives_extend_the_long_hold_and_a_load_resets_it() {
        assert_eq!(hold_until(0, false, true, 100), 3100);
        let mission = hold_until(0, true, false, 100);
        assert_eq!(mission, 300_100);
        assert_eq!(hold_until(mission, false, true, 500), mission);
        assert_eq!(hold_until(mission, false, false, 400_000), mission);
        let mut s = State { hold_until: mission, ..State::default() };
        restore_accounts(&mut s, &[]);
        assert_eq!(s.hold_until, 0);
    }

    #[test]
    fn held_overflow_releases_only_the_unpaid_part_once() {
        let mut s = State::default();
        let receipt = daily::Receipt::parse(&["80000000000000000000000000000001",
            "80000000000000000000000000000002", "6837455", "13750", "1890", "alternate", "held"]).unwrap();
        let mut batch = [Takings::default(); ACCOUNTS];
        for (i, due) in [350, 840, 700].into_iter().enumerate() {
            s.owned[i] = true;
            s.last[i] = DAY;
            batch[i] = Takings { waiting: due, due, through: DAY * 2 };
        }
        s.daily = Some(Payday { receipt, batch, at: DAY * 2 + 7200 });
        let lines = account_lines(&s);
        restore_accounts(&mut s, &lines);
        assert!(isolate_restored(&mut s, Some(1250), 2));
        assert_eq!(s.last[..3], [DAY * 2; 3]);
        assert_eq!(s.unpaid[..3], [0, 0, 640]);
        assert_eq!(s.retry_at, 1002);
        let saved = account_lines(&s);
        restore_accounts(&mut s, &saved);
        assert!(!isolate_restored(&mut s, Some(1250), 3));
        assert_eq!(s.reserved.len(), 1);
        assert!(s.daily.is_none());
        assert_eq!(s.unpaid[..3], [0, 0, 640]);
        let next = |s: &State, at| [350, 840, 700].into_iter().enumerate()
            .map(|(i, rate)| accrued(s.last[i], s.unpaid[i], at, rate, 4).due).sum::<u32>();
        assert_eq!(next(&s, DAY * 2 + 7200), 640);
        assert_eq!(next(&s, DAY * 3), 2530);
        let mut rest = [Takings::default(); ACCOUNTS];
        rest[2] = accrued(s.last[2], s.unpaid[2], DAY * 2 + 7200, 700, 4);
        settle(&rest, 640, &mut s.last, &mut s.unpaid);
        let saved = account_lines(&s);
        restore_accounts(&mut s, &saved);
        assert_eq!(next(&s, DAY * 2 + 7200), 0);
        assert_eq!(next(&s, DAY * 3), 1890);
    }

    #[test]
    fn masked_credit_never_replays_and_future_days_resume() {
        for alternate in [false, true] {
            for amount in [1, 350, 499, 500] {
                let mut s = State::default();
                s.owned[0] = true;
                s.last[0] = DAY;
                let mut batch = [Takings::default(); ACCOUNTS];
                batch[0] = Takings { waiting: 500, due: 500, through: DAY * 2 };
                let text = format!("80000000000000000000000000000001 80000000000000000000000000000002 7 1000 {amount}{}",
                    if alternate { " alternate" } else { "" });
                let receipt = daily::Receipt::parse(&text.split_whitespace().collect::<Vec<_>>()).unwrap();
                s.daily = Some(Payday { receipt, batch, at: DAY * 2 });
                assert!(!isolate_restored(&mut s, None, 1));
                finish_daily(&mut s, daily::Result::Uncertain, 2);
                assert!(isolate_restored(&mut s, None, 5003));
                for _ in 0..3 {
                    let rows = account_lines(&s);
                    restore_accounts(&mut s, &rows);
                    assert!(s.daily.is_none() && s.reserved.len() == 1);
                    assert_eq!(account_lines(&s), rows);
                    let same = accrued(s.last[0], s.unpaid[0], 2 * DAY, 500, 4);
                    assert_eq!(same.waiting, 500 - amount);
                    assert_eq!(same.due, 500 - amount);
                    assert_eq!(accrued(s.last[0], s.unpaid[0], 3 * DAY, 500, 4).due, 1000 - amount);
                }
                restore_accounts(&mut s, &[]);
                assert!(s.reserved.is_empty());
            }
        }
    }

    #[test]
    fn capped_alternate_receipt_preserves_all_unpaid_businesses_after_reload() {
        let mut s = State::default();
        let receipt = daily::Receipt::parse(&["80000000000000000000000000000001",
            "80000000000000000000000000000002", "1", "1000", "250", "alternate"]).unwrap();
        let mut batch = [Takings::default(); ACCOUNTS];
        for (i, due) in [200, 300].into_iter().enumerate() {
            s.owned[i] = true;
            s.last[i] = DAY;
            batch[i] = Takings { waiting: due, due, through: DAY * 2 };
        }
        s.daily = Some(Payday { receipt, batch, at: DAY * 2 });
        let lines = account_lines(&s);
        restore_accounts(&mut s, &lines);
        assert!(s.daily.is_some());
        finish_daily(&mut s, daily::Result::Credited(250), 100);
        assert_eq!(s.unpaid[..2], [0, 250]);
        assert_eq!(s.last[..2], [DAY * 2; 2]);
        assert_eq!(s.retry_at, 60_100);
        let settled = account_lines(&s);
        finish_daily(&mut s, daily::Result::Credited(250), 200);
        assert_eq!(account_lines(&s), settled);
    }

    #[test]
    fn fresh_partial_credit_settles_only_once_and_held_receipts_survive_reload() {
        let mut s = State::default();
        let receipt = daily::Receipt::parse(&["80000000000000000000000000000001",
            "80000000000000000000000000000002", "1", "1000", "500"]).unwrap();
        let mut batch = [Takings::default(); ACCOUNTS];
        for (i, due) in [200, 300].into_iter().enumerate() {
            s.owned[i] = true;
            s.last[i] = DAY;
            batch[i] = Takings { waiting: due, due, through: DAY * 2 };
        }
        s.daily = Some(Payday { receipt, batch, at: DAY * 2 + 3600 });
        let lines = account_lines(&s);
        restore_accounts(&mut s, &lines);
        assert!(s.daily.is_some());
        finish_daily(&mut s, daily::Result::Uncertain, 100);
        let outstanding = account_lines(&s);
        restore_accounts(&mut s, &outstanding);
        assert!(s.daily.as_ref().unwrap().receipt.held);
        assert_eq!(account_lines(&s), outstanding);
        restore_accounts(&mut s, &lines);
        assert!(!s.daily.as_ref().unwrap().receipt.held);
        finish_daily(&mut s, daily::Result::Credited(350), 5200);
        assert!(s.daily.is_none());
        assert_eq!(s.last[..2], [DAY * 2; 2]);
        assert_eq!(s.unpaid[..2], [0, 150]);
        let settled = account_lines(&s);
        finish_daily(&mut s, daily::Result::Credited(500), 5300);
        assert_eq!(account_lines(&s), settled);
        restore_accounts(&mut s, &lines);
        finish_daily(&mut s, daily::Result::Refused, 100);
        assert_eq!(s.last[..2], [DAY; 2]);
        assert!(s.daily.is_none() && s.retry_at == 60_100);
        let mut duplicate = lines.clone();
        duplicate.push(lines.last().unwrap().clone());
        restore_accounts(&mut s, &duplicate);
        let held = account_lines(&s);
        restore_accounts(&mut s, &held);
        assert!(s.daily.is_none() && s.retry_at == u64::MAX);
    }

    #[test]
    fn purchase_message_distinguishes_startup_failure_from_loading() {
        assert_eq!(purchase_unavailable("PandaMart", false), "PandaMart not bought. Businesses are not ready yet. Try again in a moment.");
        let message = purchase_unavailable("PandaMart", true);
        assert!(message.contains("Close the game") && message.contains("only PandaMart enabled"));
        assert!(message.contains("phonemod.log") && !message.contains("Try again"));
    }

    #[test]
    fn company_orders_stay_disabled_until_settlement() {
        let pending = company_pending(500_000_000, Some(250_000_000));
        assert!(pending.disabled && pending.button.is_none() && pending.tag.is_none());
        assert_eq!(pending.lines[0], "Processing: 50%");
        assert_eq!(company_pending(500, Some(500)).lines[0], "Processing: 99%");
        assert!(company_pending(0, None).disabled);
    }

    #[test]
    fn pandamart_requires_the_verified_price_and_no_world_marker() {
        use crate::shopmoney::Outcome;
        let mut s = State::default();
        let price = company_price();
        assert_eq!(price, 500_000_000);
        assert_eq!(account_index(menu::PANDAMART), Some(COMPANY));
        assert!(!BUSINESSES.iter().any(|b| b.key == menu::PANDAMART));
        assert!(!is_privacy(menu::PANDAMART));
        assert!(company_live(None).disabled);
        assert!(!company_live(Some((false, 0))).disabled);
        let paid = Outcome { ask: Ask::Charge(price), state: Some(5), code: 0, before: 800_000_000, after: 300_000_000 };
        let refused = Outcome { state: Some(6), after: paid.before, ..paid };
        for failed in [refused, Outcome { after: paid.before - 1, ..paid }] {
            assert!(finish_purchase(&mut s, COMPANY, price, &failed, DAY).contains("not bought"));
            assert!(!s.owned[COMPANY]);
            assert!(account_lines(&s).is_empty());
            assert_eq!(balance(&s, COMPANY, DAY * 2), Takings::default());
        }
        let message = finish_purchase(&mut s, COMPANY, price, &paid, DAY);
        assert!(message.contains("Welcome back, Chairman."));
        assert!(s.owned[COMPANY]);
        assert_eq!(business_markers(&s.owned).len(), N);
        let live = company_live(Some((s.owned[COMPANY], 0)));
        assert!(live.disabled);
        assert_eq!(live.tag.as_deref(), Some(menu::CHAIRMAN));
        assert_eq!(account_lines(&s), ["b 504d434f 1 86400 0 # PandaMart"]);
    }

    #[test]
    fn pandamart_dividends_follow_sleep_bank_room_and_save_slot() {
        let mut s = State::default();
        let start = DAY * 10;
        transfer(&mut s, COMPANY, start, None);
        assert_eq!(dividend(), 2_500_000);
        assert_eq!(balance(&s, COMPANY, start + DAY - 1).due, 0);
        let wake = start + DAY + 3600;
        let batch: [Takings; ACCOUNTS] = std::array::from_fn(|i| balance(&s, i, wake));
        assert_eq!(batch[COMPANY].due, dividend());
        settle(&batch, 1_000_000, &mut s.last, &mut s.unpaid);
        let original = account_lines(&s);
        restore_accounts(&mut s, &["b 4d4a6161 1 25".into()]);
        assert_eq!(s.owned.iter().filter(|&&v| v).count(), 1);
        assert!(!s.owned[COMPANY]);
        assert_eq!(balance(&s, COMPANY, wake), Takings::default());
        restore_accounts(&mut s, &original);
        let rest: [Takings; ACCOUNTS] = std::array::from_fn(|i| balance(&s, i, wake));
        assert_eq!(rest[COMPANY].due, 1_500_000);
        settle(&rest, rest[COMPANY].due, &mut s.last, &mut s.unpaid);
        let settled = account_lines(&s);
        restore_accounts(&mut s, &settled);
        assert_eq!(balance(&s, COMPANY, wake).due, 0);
        assert_eq!(balance(&s, COMPANY, start + 2 * DAY).due, dividend());
        assert_eq!(balance(&s, COMPANY, start + 20 * DAY).due, 2 * dividend());
    }

    #[test]
    fn partnerships_keep_collection_outside_the_public_entrances() {
        let public = [
            (7, 0x9bfebfda, [-366.53, 1509.74, 3.44], 300_000, 3_000),
            (8, 0xd48c5976, [-431.42, 1628.94, 3.93], 80_000, 800),
            (9, 0xda7a582f, [-377.42, 1560.55, 3.28], 200_000, 2_000),
            (10, 0xed77b2ec, [-1311.45, 2896.51, 11.52], 180_000, 1_800),
            (11, 0x637cec4f, [-1298.05, -400.55, 3.61], 100_000, 1_000),
            (12, 0xd72e7e9f, [-1388.30, 2872.56, 11.40], 150_000, 1_500),
            (13, 0x63873468, [-1305.61, 814.14, 6.62], 50_000, 500),
        ];
        for (i, key, door, price, rate) in public {
            let b = &BUSINESSES[i];
            assert_eq!(b.key, key);
            assert_eq!(b.tier, Tier::Legal);
            assert!(b.partnership() && !b.privacy && b.blip.is_none());
            assert_eq!((b.price(), b.per_day()), (price, rate));
            // Leave at least two metres between the collection prompt's
            // edge and the public doorway, including the diner sidewalk.
            assert!(flat(door, b.spot) > COLLECTION_RADIUS + 2.0);
            assert!(!BUSINESSES.iter().any(|other| near(door, other.spot)));
            assert_eq!(accrued(DAY, 0, DAY * 2, b.per_day(), 2).due, rate);
        }
    }

    #[test]
    fn only_whole_days_go_to_the_bank_and_early_collection_resets_the_clock() {
        let start = 1_500_000_000;
        let half = start + DAY / 2;
        assert_eq!(accrued(start, 0, half, 1_350, 4), Takings { waiting: 675, due: 0, through: start });
        assert_eq!(accrued(half, 0, start + DAY, 1_350, 4).due, 0);
        let t = accrued(start, 0, half + DAY, 1_350, 4);
        assert_eq!(t, Takings { waiting: 2_025, due: 1_350, through: start + DAY });
        assert_eq!(accrued(t.through, 0, half + DAY, 1_350, 4).waiting, 675);
        assert_eq!(accrued(t.through, 0, start + 2 * DAY, 1_350, 4).due, 1_350);
    }

    #[test]
    fn sleeping_across_midnight_keeps_partial_days_and_pays_each_day_once() {
        let start = 18 * DAY + 4 * 3600;
        let mut last = [start];
        let mut unpaid = [0];
        // A short sleep crosses midnight but doesn't complete a day.
        let midnight = start + 20 * 3600;
        let before = accrued(start, 0, midnight, 2_400, 2);
        assert_eq!((before.waiting, before.due), (2_000, 0));
        // Four more hours to finish the day, three hours into tomorrow.
        let wake = midnight + 7 * 3600;
        let t = accrued(start, 0, wake, 2_400, 2);
        assert_eq!((t.waiting, t.due), (2_700, 2_400));
        settle(&[t], t.due, &mut last, &mut unpaid);
        let on_reload = accrued(last[0], unpaid[0], wake, 2_400, 2);
        assert_eq!((on_reload.waiting, on_reload.due), (300, 0));
        let next = accrued(last[0], unpaid[0], wake + 21 * 3600, 2_400, 2);
        assert_eq!(next.due, 2_400);
    }

    #[test]
    fn a_full_safe_stops_and_a_reload_or_clock_rewind_cannot_pay_again() {
        let now = 1_567_506_960;
        let coffee = accrued(1_567_120_369, 0, now, 1_350, 4);
        let wash = accrued(1_567_497_808, 0, now, 2_700, 2);
        assert_eq!(coffee.due, 5_400);
        assert_eq!(wash.due, 0);
        assert_eq!(accrued(0, 0, now, 1_350, 4).due, 0);
        let mut dates = [1_567_120_369, 1_567_497_808];
        let mut rest = [0; 2];
        settle(&[coffee, wash], 5_400, &mut dates, &mut rest);
        assert_eq!(dates, [now, 1_567_497_808]);
        for clock in [now, now - DAY, now, now + DAY - 1] {
            assert_eq!(accrued(dates[0], rest[0], clock, 1_350, 4).due, 0);
        }
        let tomorrow = accrued(dates[0], rest[0], now + DAY, 1_350, 4).due
            + accrued(dates[1], rest[1], now + DAY, 2_700, 2).due;
        assert_eq!(tomorrow, 4_050);
    }

    #[test]
    fn a_partial_payment_cannot_reopen_earning_time_after_the_safe_filled() {
        let last = 4 * DAY;
        let half = accrued(last, 90, last + DAY / 2, 100, 1);
        assert_eq!((half.waiting, half.due), (100, 0));
        let full = accrued(last, 90, last + DAY, 100, 1);
        assert_eq!(full.due, 100);
        let mut dates = [last];
        let mut rest = [90];
        settle(&[full], 90, &mut dates, &mut rest);
        let retry = accrued(dates[0], rest[0], last + DAY, 100, 1);
        assert_eq!((retry.waiting, retry.due), (10, 10));
    }

    #[test]
    fn bank_room_is_shared_once_and_leftovers_stay_in_whole_dollars() {
        let now = 5 * DAY;
        let batch = [accrued(DAY, 0, now, 1_350, 4), accrued(4 * DAY, 0, now, 2_700, 2)];
        let mut dates = [DAY, 4 * DAY];
        let mut rest = [0; 2];
        settle(&batch, 0, &mut dates, &mut rest);
        assert_eq!(dates, [DAY, 4 * DAY]);
        settle(&batch, 5_403, &mut dates, &mut rest);
        assert_eq!(rest, [0, 2_697]);
        assert_eq!(dates, [now, now]);
        let retry = accrued(dates[1], rest[1], now, 3_001, 2);
        assert_eq!(retry.due, 2_697);
        settle(&[retry], 2_697, &mut dates[1..], &mut rest[1..]);
        assert_eq!(accrued(dates[1], rest[1], now, 3_001, 2).waiting, 0);
    }
}
