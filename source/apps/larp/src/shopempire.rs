//! The drug empire (drug-empire engineer, 2026-12-11; notes in
//! `phone-mod\EMPIRE.md`): production sites bought from the phone shop,
//! supplies turned into product over in-game time, the product loaded at
//! the site and sold at a buyer elsewhere (more the farther it is carried)
//! or, for less, back at the site; upgrades per site. Fictional in-game
//! gameplay for the single-player story mode.
//!
//! Merged onto the businesses' framework (2026-12-11; the stand-ins of
//! branch phone-mod-empire, d7b491d, are gone):
//! - the state is kept PER STORY SAVE by `modsave` (lines `e ...`), written
//!   when the title commits a save and read when it loads one, so loading an
//!   older save brings back that save's empire;
//! - money moves only through `shopmoney`, the title's own add request
//!   (purchases are charged, sales paid in); what does not come in of a sale
//!   (a full account) is kept OWED and paid with A, A on "Empire: summary";
//! - the gate: the empire's rows are listed, and operations sold, only to a
//!   player who owns at least one of the mod's businesses (business.rs; a
//!   home does not count);
//! - lines at the spots go through `shopprompt`, blips through `shopmap`,
//!   the clock through `shopclock`.
//!
//! Everything here runs on the shop's PLAYER_PED_ID hook (a script thread,
//! inside a native call; `shop.rs`), only with `LARP_SHOP=1`, and only on
//! build 1794606036 (`shopnames::build_check`). `LARP_EMPIRE=0` turns it off.
//!
//! Places are map points of CptnTrainer's map data (CC BY 4.0; upstream
//! GTAVIMap by Jean Ropke), group `illegal_operations`, and the game's own
//! "Criminal Front" blips (run 91's blip dump); no code of CptnTrainer's is
//! used here.
//!
//! Test switches (environment; times as `shopgoto::moment`: seconds after
//! the hook's first call, or `w<s>` after the world began):
//! - `LARP_EMPIRE_ASK=<what>@<t>|...`: as A, A on that empire row. `<what>`:
//!   `buy:<n>`, `supplies:<n>`, `equipment:<n>`, `staff:<n>`, `security:<n>`,
//!   `summary` (`<n>` = operation 1..7).
//! - `LARP_EMPIRE_GOTO=<where>@<t>|...`: the player is put at `op:<n>` (its
//!   spot) or `sell:<n>` (buyer 1..6) or `x,y,z[,h]`.
//! - `LARP_EMPIRE_SHOTS=<t>|...`: frames asked for then (with `LARP_CAPTURE`).
//! - `LARP_EMPIRE_KILL=<t>`: the player's health set to 0 then (a death test:
//!   a carried load is lost).
//! - `LARP_EMPIRE_TIME_SCALE=<f>`: in-game minutes count `<f>` times.
//! - `LARP_EMPIRE_GATE=0`: no business needed.
//! - `LARP_EMPIRE_HEAT=0|1|force`: a wanted level at a sale (default 1:
//!   [`heat_percent`] of sales at a buyer; `force`: every one).
//! - `LARP_EMPIRE_FREE=1`: the empire's prices are free (as the shop's price
//!   row "free").
//! - The clock: `shopclock` (`LARP_CLOCK_ADVANCE`, `LARP_EMPIRE_ADVANCE`).

use crate::modaddr::Addr;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use larp_hle::settings::shop as menu;

use crate::shop::call;
use crate::shopconfig::{self as cfg, K};
use crate::shopmoney::{Ask, daily, money, vault};
use crate::shopprompt::Source;

// ---------------------------------------------------------------------------
// Natives (offsets from the image start, build 1794606036).
// ---------------------------------------------------------------------------

const GET_ENTITY_COORDS: Addr = Addr(0x3c0_9d00);
const SET_ENTITY_COORDS: Addr = Addr(0x3c1_3760);
const SET_ENTITY_HEADING: Addr = Addr(0x3c1_3b80);
/// SET_ENTITY_HEALTH (entity 2 cells, health, source entity 2 cells, two
/// flags) [D: all01, the handler passes cells 0-1, 2, 3-4, 5, 6].
const SET_ENTITY_HEALTH: Addr = Addr(0x3c1_3be0);
const REQUEST_COLLISION_AT_COORD: Addr = Addr(0x446_9e80);
const INVENTORY_ID_FROM_PED: Addr = Addr(0x3e8_a2d0);
const IN_ANY_VEHICLE: Addr = Addr(0x4bf_5e90);
/// IS_PED_DEAD_OR_DYING (ped 2 cells, a flag) [D: emp02, the handler copies
/// the two cells only]; IS_PLAYER_BEING_ARRESTED (ped 2 cells, int) [D].
const DEAD_OR_DYING: Addr = Addr(0x4bd_0030);
const BEING_ARRESTED: Addr = Addr(0x3e8_bb00);
/// IS_PED_BEING_ARRESTED, IS_PED_CUFFED (entity 2 cells) [names list]: an
/// arrest seen from the ped's side too.
const PED_BEING_ARRESTED: Addr = Addr(0x44c_0500);
const PED_CUFFED: Addr = Addr(0x44c_05e0);
/// LAW: VI_RAISE_PLAYER_WANTED_LEVEL(ped 2 cells, level), GET_PLAYER_WANTED_LEVEL(ped 2 cells).
const RAISE_WANTED: Addr = Addr(0x3e9_1db0);
const GET_WANTED: Addr = Addr(0x3e8_85a0);

/// The sprites and label of the game's "Criminal Front" blips (run 91's
/// pool dump): operations and buyers look like the game's own (run 184).
const OP_SPRITE: u32 = 0x944e_8c34;
const SELL_SPRITE: u32 = 0x2e52_cd0f;
const FRONT_LABEL: u32 = 0x42cc_fd62;

// ---------------------------------------------------------------------------
// THE NUMBERS. One table; EMPIRE.md carries the same with the reasoning.
// ---------------------------------------------------------------------------

/// One operation (a production site).
pub(crate) struct Op {
    /// The shop row's name and the prompts'.
    pub(crate) name: &'static str,
    /// Plural and singular forms of the corresponding game item.
    pub(crate) product: &'static str,
    pub(crate) one: &'static str,
    /// Where the player stands to load / sell (x, y, z, heading in radians).
    pub(crate) spot: [f32; 4],
    /// Price of the operation, cash. (Each number is shopconfig's; read
    /// with the methods of the same name.)
    pub(crate) price: K,
    /// Product units made per in-game hour while supplies last.
    pub(crate) rate: K,
    /// Most product units held.
    pub(crate) cap: K,
    /// Most supply units held; one supply unit makes one product unit.
    pub(crate) supply_cap: K,
    /// Cash per supply unit (bought from the phone).
    pub(crate) supply_cost: K,
    /// Cash per product unit at a buyer, before the distance bonus.
    pub(crate) unit: K,
}

impl Op {
    pub(crate) fn price(&self) -> i64 {
        cfg::int(self.price)
    }
    pub(crate) fn rate(&self) -> f32 {
        cfg::get(self.rate) as f32
    }
    pub(crate) fn cap(&self) -> u32 {
        cfg::int(self.cap) as u32
    }
    pub(crate) fn supply_cap(&self) -> u32 {
        cfg::int(self.supply_cap) as u32
    }
    pub(crate) fn supply_cost(&self) -> i64 {
        cfg::int(self.supply_cost)
    }
    pub(crate) fn unit(&self) -> i64 {
        cfg::int(self.unit)
    }
}

/// Append only. Saves, inventory, map pins and upgrades use these indices.
/// The original five sites use CptnTrainer's illegal_operations map points
/// (CC BY 4.0). The warehouse yards come from a local game survey. The
/// title runs 5,000 ms per game minute (run 180), so a game hour is 5 real
/// minutes and a full stock takes 5 to 8 game hours (25 to 40 minutes).
pub(crate) const OPS: [Op; 7] = [
    // A trailer: Kingfishers' Sunrise RV Park, the far south-west.
    Op { name: "Sunrise RV Park Trailer", product: "pills", one: "pill", spot: [-3478.90, -4494.40, 3.0, 0.0], price: K::OP_TRAILER_PRICE, rate: K::OP_TRAILER_RATE, cap: K::OP_TRAILER_CAP, supply_cap: K::OP_TRAILER_SUPPLY_CAP, supply_cost: K::OP_TRAILER_SUPPLY_COST, unit: K::OP_TRAILER_UNIT },
    // A grow house: M7's weed grow, the far north. The map point (-1383.70, 7131.30) is on a greenhouse roof (run
    // 527's frames: the pile lay on its tarp); the spot is the open yard south of the greenhouses (run 531: ground
    // z 31.17 at -1383.70 7122.95, free floor round it).
    Op { name: "Northern Weed Grow", product: "bags of weed", one: "bag of weed", spot: [-1384.50, 7121.50, 32.2, 0.0], price: K::OP_GROW_PRICE, rate: K::OP_GROW_RATE, cap: K::OP_GROW_CAP, supply_cap: K::OP_GROW_SUPPLY_CAP, supply_cost: K::OP_GROW_SUPPLY_COST, unit: K::OP_GROW_UNIT },
    // A warehouse: Kolt & Associates' June Warehouse, Port Gellhorn.
    Op { name: "June Warehouse", product: "half bricks of cocaine", one: "half brick of cocaine", spot: [-6500.52, 3558.10, 6.0, 0.0], price: K::OP_WAREHOUSE_PRICE, rate: K::OP_WAREHOUSE_RATE, cap: K::OP_WAREHOUSE_CAP, supply_cap: K::OP_WAREHOUSE_SUPPLY_CAP, supply_cost: K::OP_WAREHOUSE_SUPPLY_COST, unit: K::OP_WAREHOUSE_UNIT },
    // A lab: The Final Chapter's Farm Fix Meth Lab, Ambrosia's farmland. It makes the game's Ecstasy item (the
    // game has no crystal item an operation could make).
    Op { name: "Farm Fix Lab", product: "bags of ecstasy", one: "bag of ecstasy", spot: [-1200.57, 3728.34, 35.43, 0.0], price: K::OP_LAB_PRICE, rate: K::OP_LAB_RATE, cap: K::OP_LAB_CAP, supply_cap: K::OP_LAB_SUPPLY_CAP, supply_cost: K::OP_LAB_SUPPLY_COST, unit: K::OP_LAB_UNIT },
    // A boat dock: La Polilla Negra's Palmer Fishing Warehouse, the Grassrivers coast.
    Op { name: "Palmer Fishing Dock", product: "kilos of cocaine", one: "kilo of cocaine", spot: [-5355.67, -3131.72, 4.0, 0.0], price: K::OP_DOCK_PRICE, rate: K::OP_DOCK_RATE, cap: K::OP_DOCK_CAP, supply_cap: K::OP_DOCK_SUPPLY_CAP, supply_cost: K::OP_DOCK_SUPPLY_COST, unit: K::OP_DOCK_UNIT },
    // Open ground by the loading bays, clear of the parked forklifts and heavy machinery.
    Op { name: "Westline Warehouse", product: "bottles of cannabis vape oil", one: "bottle of cannabis vape oil", spot: [-4381.25, -250.50, 13.12, 0.90], price: K::OP_WESTLINE_PRICE, rate: K::OP_WESTLINE_RATE, cap: K::OP_WESTLINE_CAP, supply_cap: K::OP_WESTLINE_SUPPLY_CAP, supply_cost: K::OP_WESTLINE_SUPPLY_COST, unit: K::OP_WESTLINE_UNIT },
    Op { name: "Northwood Sawmill", product: "skimmed bricks of cocaine", one: "skimmed brick of cocaine", spot: [-4019.90, 6880.00, 100.40, std::f32::consts::PI], price: K::OP_NORTHWOOD_PRICE, rate: K::OP_NORTHWOOD_RATE, cap: K::OP_NORTHWOOD_CAP, supply_cap: K::OP_NORTHWOOD_SUPPLY_CAP, supply_cost: K::OP_NORTHWOOD_SUPPLY_COST, unit: K::OP_NORTHWOOD_UNIT },
];

/// A buyer: where the player sells what he carries.
pub(crate) struct SellPoint {
    pub(crate) name: &'static str,
    pub(crate) spot: [f32; 3],
}

/// The buyers. The game's "Criminal Front" blips (run 91) and two
/// illegal_operations map points (CC BY 4.0).
pub(crate) const SELL_POINTS: [SellPoint; 6] = [
    SellPoint { name: "Southside buyer (Illegal Goods Store)", spot: [-1711.68, -1814.10, 5.83] },
    SellPoint { name: "Little Haiti buyer (Criminal Front)", spot: [-1001.40, 1488.90, 5.50] },
    SellPoint { name: "Port Gellhorn buyer (Criminal Front)", spot: [-6336.38, 3281.04, 5.75] },
    SellPoint { name: "Ambrosia buyer (Criminal Front)", spot: [-3382.00, 2816.40, 13.50] },
    SellPoint { name: "Leonida Keys buyer (Criminal Front)", spot: [-2460.37, -5981.39, 4.40] },
    SellPoint { name: "Pawn Stash buyer", spot: [-622.54, 1661.35, 4.01] },
];

// The shares, effects, raids and heat below are shopconfig's (section
// "empire"); each reads its key.
/// Share of the buyer's price paid when the load is sold back at an
/// operation (the fallback).
fn at_site_share() -> f64 { cfg::share(K::AT_SITE_PERCENT) }
/// Bonus per km carried (straight line, operation -> buyer), and its most.
fn bonus_per_km() -> f64 { cfg::share(K::BONUS_PER_KM_PERCENT) }
fn bonus_most() -> f64 { cfg::share(K::BONUS_MOST_PERCENT) }
/// Upgrades: price as a share of the operation's, and their effect.
fn equipment_share() -> f64 { cfg::share(K::EQUIPMENT_PRICE_PERCENT) }
fn equipment_rate() -> f32 { cfg::share(K::EQUIPMENT_RATE_PERCENT) as f32 }
fn staff_share() -> f64 { cfg::share(K::STAFF_PRICE_PERCENT) }
fn staff_cap() -> f32 { cfg::share(K::STAFF_ROOM_PERCENT) as f32 }
fn security_share() -> f64 { cfg::share(K::SECURITY_PRICE_PERCENT) }
/// Time between inspections in in-game hours. Security halves the risk.
fn raid_after_hours() -> i64 { cfg::int(K::RAID_AFTER_HOURS) }
fn raid_share() -> f64 { cfg::share(K::RAID_PERCENT) }
fn raid_chance() -> u64 { cfg::int(K::RAID_CHANCE_PERCENT) as u64 }
/// Chance (percent) of a wanted level at a sale at a buyer; security halves
/// it for loads from that operation. Its level.
pub(crate) fn heat_percent() -> u32 { cfg::int(K::HEAT_PERCENT) as u32 }
fn heat_level() -> u64 { cfg::int(K::HEAT_STARS) as u64 }
/// How near (flat metres) a spot must be, and the most height between.
const NEAR: f32 = 3.0;
const NEAR_Z: f32 = 4.0;

/// The empire's catalogue keys: 0xe3e0_0000 | operation << 4 | action
/// (no item of the title's database has one of these: checked in run 180).
const KEY_BASE: u32 = 0xe3e0_0000;
const KEY_MASK: u32 = 0xffff_0000;
const SUMMARY: u32 = KEY_BASE | 0xfff0;
/// The buyers' blips' keys (not rows).
const SELL_KEY: u32 = KEY_BASE | 0xf000;
const ACTIONS: [&str; 5] = ["buy", "supplies", "equipment", "staff", "security"];

/// Operation `op`'s product for `n` units: "1 kilo of cocaine", "16 pills".
fn units(op: usize, n: u32) -> String {
    if n == 1 { format!("1 {}", OPS[op].one) } else { format!("{n} {}", OPS[op].product) }
}

/// Units carried of each operation's product (in the order of OPS), as the
/// game counts its items.
type Goods = [u32; OPS.len()];

/// The products in `g` that are carried.
fn kinds(g: &Goods) -> usize {
    g.iter().filter(|&&n| n > 0).count()
}

/// "3 pills", "3 pills and 1 kilo of cocaine", "a, b and c".
fn goods_text(g: &Goods) -> String {
    let parts: Vec<String> = (0..OPS.len()).filter(|&k| g[k] > 0).map(|k| units(k, g[k])).collect();
    match parts.len() {
        0 => "nothing".to_owned(),
        1 => parts[0].clone(),
        n => format!("{} and {}", parts[..n - 1].join(", "), parts[n - 1]),
    }
}

/// What all of `g` fetches at buyer `sell` (each product with the bonus of
/// its own operation's distance), or back at an operation (`None`).
fn goods_value(g: &Goods, sell: Option<usize>) -> i64 {
    (0..OPS.len())
        .filter(|&k| g[k] > 0)
        .map(|k| {
            let l = Load { op: k, units: g[k] };
            sell.map_or_else(|| site_value(l), |j| sale_value(l, j).0)
        })
        .sum()
}

/// The best all of `g` fetches at any buyer.
fn goods_best(g: &Goods) -> i64 {
    (0..SELL_POINTS.len()).map(|j| goods_value(g, Some(j))).max().unwrap_or(0)
}

/// What a purchase is, for the player: the operation, its supplies, or an
/// upgrade of it.
fn thing(op: usize, action: usize) -> String {
    match action {
        0 => OPS[op].name.to_owned(),
        _ => format!("{} for {}", ACTIONS[action], OPS[op].name),
    }
}

/// `s` with its first letter in capitals (a sentence's start).
fn first_up(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
}

fn key(op: usize, action: usize) -> u32 {
    KEY_BASE | (op as u32) << 4 | action as u32
}

/// Whether `key` is one of the empire's rows.
pub(crate) fn is_ours(key: u32) -> bool {
    key & KEY_MASK == KEY_BASE
}

fn off_by_switch() -> bool {
    std::env::var("LARP_EMPIRE").as_deref() == Ok("0")
}

/// The empire's rows for the shop's list: a summary, then per operation
/// its row, supplies and the three upgrades. Named again at run time.
pub(crate) fn rows() -> Vec<menu::Entry> {
    if off_by_switch() {
        return Vec::new();
    }
    let mut v = vec![menu::Entry { key: SUMMARY, name: "Empire: summary".to_owned() }];
    for (i, op) in OPS.iter().enumerate() {
        v.push(menu::Entry { key: key(i, 0), name: format!("Empire: {} ({}) {}", op.name, op.product, money(op.price())) });
        for (a, what) in ACTIONS.iter().enumerate().skip(1) {
            v.push(menu::Entry { key: key(i, a), name: format!("  {} {what}", op.name) });
        }
        if !crate::shoprooms::has_local_gang(i) { continue; }
        for a in [5, 6] {
            v.push(menu::Entry { key: key(i, a), name: format!("  {} {}", op.name, if a == 5 { "Sell locally" } else { "Confirm sale" }) });
        }
    }
    v
}

fn all_keys() -> Vec<u32> {
    rows().iter().map(|e| e.key).collect()
}

// ---------------------------------------------------------------------------
// The empire's state.
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Default, PartialEq, Debug)]
struct OpState {
    owned: bool,
    supplies: u32,
    stock: u32,
    /// Production progress toward the next unit, thousandths.
    progress: u32,
    equipment: bool,
    staff: bool,
    security: bool,
    /// In-game minute since which stock has been full (0 not full).
    full_since: i64,
    /// In-game minute of the last inspection, or purchase for a new site.
    raid_checked_at: i64,
}

impl OpState {
    // (Rooms with the bigger stockroom upgrade: business::upgrades.)
    fn cap(&self, op: &Op) -> u32 {
        let base = if self.staff { op.cap() as f32 * staff_cap() } else { op.cap() as f32 };
        (base * crate::business::upgrades::stock_scale(op)) as u32
    }

    fn supply_cap(&self, op: &Op) -> u32 {
        let base = if self.staff { op.supply_cap() as f32 * staff_cap() } else { op.supply_cap() as f32 };
        (base * crate::business::upgrades::stock_scale(op)) as u32
    }

    fn rate(&self, op: &Op) -> f32 {
        if self.equipment { op.rate() * equipment_rate() } else { op.rate() }
    }
}

/// What the player carries: from operation `op`, `units` of its product.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Load {
    op: usize,
    units: u32,
}

/// A money request of the empire's under way.
enum Pending {
    /// Operation `i`'s row `action` paid; `units` of supplies for action 1.
    Buy { i: usize, action: usize, price: i64, units: u32 },
    /// Products sold (`sold` units, `paid` cash each), `value` in all: at
    /// buyer `buyer`, or back at operation `site`; `km` carried each.
    Sell { sold: Goods, paid: [i64; OPS.len()], value: i64, buyer: Option<usize>, site: usize, km: [f64; OPS.len()] },
    /// What was owed, paid in.
    Owed { amount: i64 },
}

struct Job {
    ticket: u64,
    what: Pending,
}

enum Transfer {
    Idle,
    Pending(vault::Receipt),
    Held,
}

/// The empire's numbers (kept per save) and its run-time state.
struct Empire {
    ops: [OpState; OPS.len()],
    load: Option<Load>,
    /// The in-game minute production was last counted to (-1 never).
    last_minute: i64,
    earned: i64,
    spent: i64,
    sales: i64,
    /// Sale money that did not come in (a full account): paid in later.
    local_quote: Option<(usize, u32, i64, std::time::Instant)>,
    owed: i64,
    /// Cash already earned on the island order. Each operation's share
    /// stays here until its courier reaches the safe, even across loads.
    island_pending: [i64; OPS.len()],
    island_safe: i64,
    transfer: Transfer,
    // Not kept:
    /// Scaled minutes not yet given to production (a test's fast clock).
    scaled_carry: f64,
    job: Option<Job>,
    /// Every product carried, from the game's items (`load` is the first).
    goods: Goods,
    /// The rows' names last given to the menu, and whether they are hidden.
    shown: Vec<(u32, String)>,
    hidden: Option<bool>,
    /// The spot the line is for: (kind, index); kind 0 op, 1 buyer.
    at: Option<(u8, usize)>,
    /// After an action at a spot: its line, until then.
    said: Option<(String, Instant)>,
    asks: Vec<(String, u64, bool)>,
    gotos: Vec<(String, u64, bool)>,
    shot_times: Vec<(u64, bool)>,
    kill: Option<(u64, bool)>,
    scale: f64,
    gate: bool,
    heat: u8,
    next_count_ms: u64,
    next_rows_ms: u64,
    shots: Vec<u64>,
    sales_seed: u32,
    /// A load into or a sale out of the player's bag under way (shopbag.rs).
    bag: Option<(u64, BagJob)>,
    /// The player died or was arrested carrying stock: (the load, when).
    lost: Option<(Load, u64, bool)>,
    /// The load the state file had, watched against the items for 20 s
    /// after the load (the game moves the bag off the player a few seconds
    /// into the world, run 135): (the load, until when; 0 not started).
    restored: Option<(Load, u64)>,
    /// The product items the player held when last near each operation's
    /// pile (none while away): a rise there is a pickup from the pile.
    pile_seen: [Option<i64>; OPS.len()],
    /// Whether he had a Stash Bag at the last look (the piles' pickups need
    /// it).
    pile_bag: bool,
}

/// What a bag job is for.
#[derive(Clone, Copy)]
enum BagJob {
    Load { op: usize, asked: u32 },
    /// Every carried product sold, one remove request after another (the
    /// bag takes one item kind per job): `asked` units each, `sold` so far,
    /// `values` for all of `asked`, the product now out (`now`).
    Sell { asked: Goods, sold: Goods, values: [i64; OPS.len()], km: [f64; OPS.len()], buyer: Option<usize>, site: usize, now: usize },
    /// Carried stock taken away after a death or an arrest, the same way.
    Lose { asked: Goods, lost: Goods, dead: bool, now: usize },
    /// A load from a state file of a build before the bag, put in the bag.
    Restore { load: Load },
    /// The bag the game moved off the player at a load, moved back.
    Fetch { load: Load },
}

/// `<what>@<moment>|...`.
fn timed(var: &str) -> Vec<(String, u64, bool)> {
    std::env::var(var)
        .ok()
        .map(|v| {
            v.split('|')
                .filter_map(|g| {
                    let (what, at) = g.trim().rsplit_once('@')?;
                    Some((what.trim().to_owned(), crate::shopgoto::moment(at)?, false))
                })
                .collect()
        })
        .unwrap_or_default()
}

impl Empire {
    fn new() -> Self {
        Self {
            ops: [OpState::default(); OPS.len()],
            load: None,
            last_minute: -1,
            earned: 0,
            spent: 0,
            sales: 0,
            local_quote: None,
            owed: 0,
            island_pending: [0; OPS.len()],
            island_safe: 0,
            transfer: Transfer::Idle,
            scaled_carry: 0.0,
            job: None,
            goods: [0; OPS.len()],
            shown: Vec::new(),
            hidden: None,
            at: None,
            said: None,
            asks: timed("LARP_EMPIRE_ASK"),
            gotos: timed("LARP_EMPIRE_GOTO"),
            shot_times: std::env::var("LARP_EMPIRE_SHOTS").map(|v| v.split('|').filter_map(crate::shopgoto::moment).map(|t| (t, false)).collect()).unwrap_or_default(),
            kill: std::env::var("LARP_EMPIRE_KILL").ok().and_then(|v| crate::shopgoto::moment(&v)).map(|t| (t, false)),
            scale: std::env::var("LARP_EMPIRE_TIME_SCALE").ok().and_then(|v| v.parse().ok()).filter(|v: &f64| *v > 0.0 && *v <= 10_000.0).unwrap_or(1.0),
            gate: std::env::var("LARP_EMPIRE_GATE").as_deref() != Ok("0"),
            heat: match std::env::var("LARP_EMPIRE_HEAT").as_deref() {
                Ok("0") => 0,
                Ok("force") => 2,
                _ => 1,
            },
            next_count_ms: 0,
            next_rows_ms: 0,
            shots: Vec::new(),
            sales_seed: 0x9e37_79b9,
            bag: None,
            lost: None,
            restored: None,
            pile_seen: [None; OPS.len()],
            pile_bag: false,
        }
    }

    /// The numbers kept per save back to a new game's.
    fn clear(&mut self) {
        self.ops = [OpState::default(); OPS.len()];
        self.load = None;
        self.restored = None;
        self.lost = None;
        self.goods = [0; OPS.len()];
        self.last_minute = -1;
        self.earned = 0;
        self.spent = 0;
        self.sales = 0;
        self.local_quote = None;
        self.owed = 0;
        self.island_pending = [0; OPS.len()];
        self.island_safe = 0;
        self.transfer = Transfer::Idle;
        self.scaled_carry = 0.0;
        self.job = None;
        self.bag = None;
        self.pile_seen = [None; OPS.len()];
        self.at = None;
        self.said = None;
        self.next_rows_ms = 0;
    }

    /// Watch for the game stowing a bag just after a save loads. Expiry
    /// and loss must be checked even when the bag is already empty.
    fn restore_candidate(&mut self, now: u64, lost: bool) -> Option<Load> {
        let (load, until) = self.restored?;
        if lost || (until != 0 && now >= until) {
            self.restored = None;
            return None;
        }
        if until == 0 {
            self.restored = Some((load, now + 20_000));
        }
        self.bag.is_none().then_some(load)
    }

    /// Once the bag has released a product for sale, its old saved count
    /// is invalid even if payment is still pending.
    fn sold_from_bag(&mut self, op: usize, moved: u32) {
        if moved > 0 && self.restored.is_some_and(|(load, _)| load.op == op) {
            self.restored = None;
        }
    }

    /// What the operation's stock would fetch at a buyer (no bonus).
    fn stock_value(&self, i: usize) -> i64 {
        i64::from(self.ops[i].stock) * crate::business::upgrades::unit(&OPS[i])
    }

    fn local_price(&self, i: usize) -> i64 {
        if !crate::shoprooms::has_local_gang(i) || !self.ops[i].owned { return 0; }
        (self.stock_value(i).saturating_mul(7).saturating_add(5) / 10).max(0)
    }

    fn quoted(&self, i: usize) -> bool {
        self.local_quote.is_some_and(|(site, qty, price, at)| site == i && qty == self.ops[i].stock &&
            price == self.local_price(i) && at.elapsed().as_secs() < 15)
    }

    fn local_sale(&mut self, i: usize, confirm: bool) -> Result<i64, &'static str> {
        let valid = self.quoted(i);
        self.local_quote = None;
        let amount = self.local_price(i);
        if amount <= 0 || self.job.is_some() || self.bag.is_some() || self.pile_seen[i].is_some()
            || self.island_pending[i] != 0 {
            return Err("Local sale unavailable. Check stock and step away from the pickup.");
        }
        if !confirm {
            self.local_quote = Some((i, self.ops[i].stock, amount, std::time::Instant::now()));
            return Ok(0);
        }
        if !valid { return Err("Offer expired. Check the new price."); }
        self.owed = self.owed.checked_add(amount).ok_or("Collect outstanding funds first.")?;
        self.ops[i].stock = 0;
        self.ops[i].full_since = 0;
        self.earned = self.earned.saturating_add(amount);
        self.sales = self.sales.saturating_add(1);
        self.next_rows_ms = 0;
        Ok(amount)
    }

    /// The phone's buyer price includes Premium product. Take 20% off
    /// each site's subtotal, rounded to the nearest dollar. A site with
    /// a zero price in pandamart.ini keeps its stock.
    fn island_prices(&self) -> [i64; OPS.len()] {
        std::array::from_fn(|i| {
            if self.ops[i].owned && self.ops[i].stock > 0 { (self.stock_value(i) * 4 + 2) / 5 } else { 0 }
        })
    }

    /// The order, its stock and the stats change under the same empire
    /// lock. Like a mixed bag sale this counts once, even with many sites.
    fn sell_for_island(&mut self) -> Result<i64, &'static str> {
        if self.island_pending.iter().any(|&n| n > 0) {
            return Err("Wait for the last delivery to reach the island.");
        }
        if self.bag.is_some() || self.job.is_some() {
            return Err("An operation is busy. Try again in a moment.");
        }
        let amounts = self.island_prices();
        let total = amounts.iter().sum::<i64>();
        if total == 0 {
            return Err("No stock to sell at your operations.");
        }
        // The game can still complete a pickup between two pile checks.
        if amounts.iter().enumerate().any(|(i, &n)| n > 0 && self.pile_seen[i].is_some()) {
            return Err("Step away from the stock pile before selling.");
        }
        if self.island_safe.checked_add(total).is_none() {
            return Err("Collect the cash in your island safe first.");
        }
        for (site, amount) in self.ops.iter_mut().zip(amounts) {
            if amount > 0 {
                site.stock = 0;
                site.full_since = 0;
            }
        }
        self.island_pending = amounts;
        self.earned = self.earned.saturating_add(total);
        self.sales = self.sales.saturating_add(1);
        self.next_rows_ms = 0;
        tracing::info!("empire: island sale {total}, awaiting couriers {amounts:?}");
        Ok(total)
    }

    fn deliver_to_island(&mut self, op: usize, expected: i64) -> bool {
        if expected <= 0 || self.island_pending.get(op) != Some(&expected) {
            return false;
        }
        let Some(balance) = self.island_safe.checked_add(expected) else { return false };
        self.island_pending[op] = 0;
        self.island_safe = balance;
        tracing::info!("empire: island delivery from {} for {expected}, safe {balance}", OPS[op].name);
        true
    }

    fn withdraw_from_island<T>(&mut self, due: i64, credit: impl FnOnce() -> Option<(u32, T)>) -> Option<(u32, T)> {
        if due <= 0 || due > self.island_safe {
            return None;
        }
        let (paid, after) = credit()?;
        if paid == 0 || i64::from(paid) > due { return None; }
        self.island_safe -= i64::from(paid);
        Some((paid, after))
    }

    fn settle(&mut self, result: daily::Result) -> Option<String> {
        let Transfer::Pending(r) = &self.transfer else { return None };
        let (amount, destination) = (r.amount, r.destination());
        let text = match result {
            daily::Result::Waiting => return None,
            daily::Result::Credited(paid) if self.withdraw_from_island(i64::from(amount), || Some((paid, ()))).is_some() => {
                self.transfer = Transfer::Idle;
                tracing::info!("island safe: collected {paid} of {amount} into {destination}");
                let mut line = format!("{} paid into {destination}.", money(i64::from(paid)));
                if self.island_safe > 0 { line.push_str(" Collect the rest later."); }
                line
            }
            daily::Result::Refused => {
                self.transfer = Transfer::Idle;
                tracing::warn!("island safe: native deposit refused, cash retained");
                "Deposit refused. Cash stays in the vault.".into()
            }
            _ => {
                if let Transfer::Pending(r) = &mut self.transfer {
                    if r.held { return None; }
                    r.held = true;
                }
                tracing::warn!("island safe: deposit unconfirmed, repeat collection blocked");
                vault::HELD.into()
            }
        };
        Some(text)
    }

    fn anything(&self) -> bool {
        self.ops.iter().any(|o| o.owned) || self.load.is_some() || self.owed != 0 || self.earned != 0 || self.spent != 0
            || self.island_safe > 0 || self.island_pending.iter().any(|&n| n > 0)
    }

    /// The gate: a business of the mod's (or the switch).
    fn gate_open(&self) -> bool {
        !self.gate || crate::business::owns_any()
    }
}

/// Distance in km (flat) between two places.
fn km(a: [f32; 3], b: [f32; 3]) -> f64 {
    (f64::from(a[0] - b[0]).powi(2) + f64::from(a[1] - b[1]).powi(2)).sqrt() / 1000.0
}

/// What `load` fetches at buyer `sell`: units x unit price x (1 + bonus).
fn sale_value(load: Load, sell: usize) -> (i64, f64) {
    let op = &OPS[load.op];
    let d = km([op.spot[0], op.spot[1], op.spot[2]], SELL_POINTS[sell].spot);
    let bonus = (d * bonus_per_km()).min(bonus_most());
    ((f64::from(load.units) * crate::business::upgrades::unit(op) as f64 * (1.0 + bonus)).round() as i64, d)
}

/// What `load` fetches sold back at an operation.
fn site_value(load: Load) -> i64 {
    (f64::from(load.units) * crate::business::upgrades::unit(&OPS[load.op]) as f64 * at_site_share()).round() as i64
}

fn upgrade_price(i: usize, action: usize) -> i64 {
    let share = match action {
        2 => equipment_share(),
        3 => staff_share(),
        _ => security_share(),
    };
    (OPS[i].price() as f64 * share).round() as i64
}

// ---------------------------------------------------------------------------
// Kept per save (modsave.rs): lines tagged `e`.
// ---------------------------------------------------------------------------

static STATE: Mutex<Option<Empire>> = Mutex::new(None);
static OFF: AtomicBool = AtomicBool::new(false);
// Only the build check warrants startup guidance. OFF also covers the
// explicit switch and a panic later in the session.
static STARTUP_FAILED: AtomicBool = AtomicBool::new(false);
static BUSY: AtomicBool = AtomicBool::new(false);
static NEXT_MS: AtomicU64 = AtomicU64::new(0);
static STARTED: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
/// Rows asked for from the menu (keys), taken on the next tick.
static ASKED: Mutex<Vec<u32>> = Mutex::new(Vec::new());

/// Turns the empire on (with the shop), its rows hidden until the gate
/// opens. Call once, at the shop's start.
pub(crate) fn install() {
    if off_by_switch() {
        OFF.store(true, Ordering::Relaxed);
        return;
    }
    let e = Empire::new();
    tracing::info!(
        "empire: on: {} operations, {} buyers; state per save (modsave); money through the title's add request (shopmoney); time scale {}; gate {}; heat {}; {} asks, {} moves",
        OPS.len(),
        SELL_POINTS.len(),
        e.scale,
        if e.gate { "a business of the mod's" } else { "off" },
        ["off", "on", "every sale"][usize::from(e.heat)],
        e.asks.len(),
        e.gotos.len()
    );
    if e.gate {
        menu::set_hidden(all_keys());
    }
    *STATE.lock().unwrap_or_else(|x| x.into_inner()) = Some(e);
}

/// The state's lines for the save being written (modsave).
pub(crate) fn save_lines() -> Vec<String> {
    let guard = STATE.lock().unwrap_or_else(|x| x.into_inner());
    let Some(e) = guard.as_ref().filter(|e| e.anything()) else { return Vec::new() };
    let mut v = Vec::new();
    for (i, s) in e.ops.iter().enumerate().filter(|(_, s)| **s != OpState::default()) {
        v.push(format!(
            "e op {} owned {} supplies {} stock {} progress {} equipment {} staff {} security {} full_since {} raid_checked_at {} # {}",
            i + 1,
            u8::from(s.owned),
            s.supplies,
            s.stock,
            s.progress,
            u8::from(s.equipment),
            u8::from(s.staff),
            u8::from(s.security),
            s.full_since,
            s.raid_checked_at,
            OPS[i].name
        ));
    }
    if let Some(l) = e.load {
        v.push(format!("e load op {} units {} # {}", l.op + 1, l.units, OPS[l.op].product));
    }
    v.push(format!("e clock last_minute {}", e.last_minute));
    v.push(format!("e stats earned {} spent {} sales {} owed {}", e.earned, e.spent, e.sales, e.owed));
    if e.island_safe > 0 {
        v.push(format!("e island safe {}", e.island_safe));
    }
    match &e.transfer {
        Transfer::Pending(r) => v.push(format!("e transfer {}", r.record())),
        Transfer::Held => v.push("e transfer held".into()),
        Transfer::Idle => {}
    }
    for (i, amount) in e.island_pending.iter().enumerate() {
        if *amount > 0 {
            v.push(format!("e courier op {} amount {amount} # {}", i + 1, OPS[i].name));
        }
    }
    v
}

/// The state of the save loaded (modsave): only what its lines say.
pub(crate) fn restore(lines: &[String]) {
    let mut guard = STATE.lock().unwrap_or_else(|x| x.into_inner());
    vault::set_busy(false);
    let Some(e) = guard.as_mut() else { return };
    e.clear();
    use crate::modsave::field;
    for w in crate::modsave::tagged(lines, "e") {
        match w.first().copied() {
            Some("op") => {
                let Some(i) = field::<usize>(&w, "op").and_then(|n| n.checked_sub(1)).filter(|i| *i < OPS.len()) else { continue };
                let n = |name: &str| field::<i64>(&w, name).unwrap_or(0);
                e.ops[i] = OpState {
                    owned: n("owned") != 0,
                    supplies: n("supplies").clamp(0, 100_000) as u32,
                    stock: n("stock").clamp(0, 100_000) as u32,
                    progress: n("progress").clamp(0, 999) as u32,
                    equipment: n("equipment") != 0,
                    staff: n("staff") != 0,
                    security: n("security") != 0,
                    full_since: n("full_since"),
                    raid_checked_at: n("raid_checked_at"),
                };
            }
            Some("load") => {
                let op = field::<usize>(&w, "op").and_then(|n| n.checked_sub(1)).filter(|i| *i < OPS.len());
                let units = field::<u32>(&w, "units").unwrap_or(0).min(100_000);
                e.load = op.filter(|_| units > 0).map(|op| Load { op, units });
                // Checked against the game's items once in the world: a load
                // saved before the bag (a number only) is put in the bag then.
                e.restored = e.load.map(|l| (l, 0));
            }
            Some("clock") => e.last_minute = field(&w, "last_minute").unwrap_or(-1),
            Some("stats") => {
                e.earned = field(&w, "earned").unwrap_or(0);
                e.spent = field(&w, "spent").unwrap_or(0);
                e.sales = field(&w, "sales").unwrap_or(0);
                e.owed = field::<i64>(&w, "owed").unwrap_or(0).max(0);
            }
            Some("island") => {
                if let Some(safe) = field::<i64>(&w, "safe").filter(|&v| v > 0) {
                    e.island_safe = safe;
                }
            }
            Some("transfer") => {
                e.transfer = match (&e.transfer, vault::Receipt::parse(&w[1..])) {
                    (Transfer::Idle, Some(r)) => Transfer::Pending(r),
                    _ => Transfer::Held,
                };
            }
            Some("courier") => {
                let Some(i) = field::<usize>(&w, "op").and_then(|n| n.checked_sub(1)).filter(|&i| i < OPS.len()) else { continue };
                // Even a damaged file must leave a summable batch.
                if let Some(amount) = field::<i64>(&w, "amount").filter(|&v| v > 0 && v <= i64::MAX / OPS.len() as i64) {
                    e.island_pending[i] = amount;
                }
            }
            _ => {}
        }
    }
    if let Transfer::Pending(r) = &e.transfer {
        if i64::from(r.amount) > e.island_safe { e.transfer = Transfer::Held; }
        else { vault::set_busy(!r.held); }
    }
    tracing::info!("empire: state restored: {}", summary(e));
    drop(guard);
    crate::shopmap::refresh();
}

/// The island checks its own deeds. A courier only needs a copy of the
/// order and its save generation, never access to the empire's lock.
#[derive(Clone, Copy, Debug)]
pub(crate) struct IslandView {
    pub(crate) quote: i64,
    pub(crate) pending: [i64; OPS.len()],
    pub(crate) safe: i64,
    pub(crate) generation: u64,
}

pub(crate) fn island_view() -> Option<IslandView> {
    let guard = STATE.try_lock().ok()?;
    if OFF.load(Ordering::Relaxed) || !crate::modsave::ready() {
        return None;
    }
    let e = guard.as_ref()?;
    Some(IslandView {
        quote: e.island_prices().iter().sum(),
        pending: e.island_pending,
        safe: e.island_safe,
        generation: crate::modsave::generation(),
    })
}

pub(crate) fn island_origin(op: usize) -> Option<(&'static str, [f32; 4])> {
    OPS.get(op).map(|site| (site.name, site.spot))
}

fn operations_unavailable(startup_failed: bool) -> &'static str {
    if startup_failed { crate::business::STARTUP_FAILURE } else { "Your operations are not ready. Try again in a moment." }
}

pub(crate) fn island_sell() -> Result<i64, &'static str> {
    let unavailable = operations_unavailable(STARTUP_FAILED.load(Ordering::Relaxed));
    let mut guard = STATE.try_lock().map_err(|_| unavailable)?;
    if OFF.load(Ordering::Relaxed) || !crate::modsave::ready() {
        return Err(unavailable);
    }
    guard.as_mut().ok_or(unavailable)?.sell_for_island()
}

pub(crate) fn island_deposit(op: usize, expected: i64, generation: u64) -> bool {
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    crate::modsave::ready() && generation == crate::modsave::generation()
        && guard.as_mut().is_some_and(|e| e.deliver_to_island(op, expected))
}

/// Keep the balance and any outstanding request together under the save guard.
pub(crate) fn island_withdraw(due: i64, generation: u64,
    credit: impl FnOnce() -> Result<vault::Payment, &'static str>) -> Result<vault::Payment, &'static str> {
    const BUSY: &str = "Vault busy. Try again in a moment.";
    let mut guard = STATE.try_lock().map_err(|_| BUSY)?;
    let e = guard.as_mut().ok_or(BUSY)?;
    if !crate::modsave::ready() || generation != crate::modsave::generation() || due <= 0 || due > e.island_safe {
        return Err(BUSY);
    }
    match &e.transfer {
        Transfer::Pending(r) if r.held => return Err(vault::HELD),
        Transfer::Pending(_) => return Err(BUSY),
        Transfer::Held => return Err(vault::HELD),
        Transfer::Idle => {}
    }
    let payment = credit();
    match &payment {
        Ok(vault::Payment::Paid(paid, _)) => {
            e.withdraw_from_island(due, || Some((*paid, ()))).ok_or(vault::HELD)?;
        }
        Ok(vault::Payment::Sent(r)) => e.transfer = Transfer::Pending(r.clone()),
        Err(why) if *why == vault::HELD => e.transfer = Transfer::Held,
        Err(_) => {}
    }
    payment
}

/// A timed out payment keeps its receipt. Recheck it at idle samples,
/// without dispatching another bank credit or blocking phone purchases.
pub(crate) fn island_credit_outstanding() -> bool {
    STATE.try_lock().map_or(true, |guard| guard.as_ref().is_some_and(|e| matches!(e.transfer, Transfer::Pending(_))))
}

/// # Safety
/// Called before the idle check, under the save sampler write guard, even
/// when the player has left the vault or has put away the phone.
pub(crate) unsafe fn island_settle(image: usize, inventory: u32, now: u64) -> Option<String> {
    let mut guard = STATE.try_lock().ok()?;
    let e = guard.as_mut()?;
    let Transfer::Pending(r) = &e.transfer else { return None };
    // SAFETY: the caller has checked the active world and player inventory.
    let observed = unsafe { r.poll(image, inventory, now) };
    let text = e.settle(observed)?;
    vault::set_busy(false);
    Some(text)
}

/// The operation markers follow the same gate as the phone. Only show
/// buyer destinations while the player has a load to deliver.
pub(crate) fn wanted_blips() -> Vec<crate::shopmap::Marker> {
    if !crate::modsave::ready() {
        return Vec::new();
    }
    let guard = STATE.lock().unwrap_or_else(|x| x.into_inner());
    let Some(e) = guard.as_ref() else { return Vec::new() };
    empire_markers(e.gate_open(), e.load.is_some(), |i| e.ops[i].owned)
}

pub(crate) fn empire_markers(open: bool, carrying: bool, owned: impl Fn(usize) -> bool) -> Vec<crate::shopmap::Marker> {
    use crate::shopmap::{Marker, Status, Want};
    let mut v: Vec<_> = OPS.iter().enumerate().map(|(i, op)| {
        let [x, y, z, _] = op.spot;
        let pin = Want { key: key(i, 0), at: [x, y, z], sprite: OP_SPRITE, label: FRONT_LABEL };
        let status = if owned(i) { Status::Owned } else if open { Status::ForSale } else { Status::Locked };
        Marker::new(pin, op.name, status)
    }).collect();
    if carrying {
        v.extend(SELL_POINTS.iter().enumerate().map(|(j, p)| {
            let pin = Want { key: SELL_KEY | j as u32, at: p.spot, sprite: SELL_SPRITE, label: FRONT_LABEL };
            Marker::new(pin, p.name, Status::Destination)
        }));
    }
    v
}

// ---------------------------------------------------------------------------
// The hook's share.
// ---------------------------------------------------------------------------

/// The shop's menu asked for empire row `key` (A, A).
pub(crate) fn ask(key: u32) {
    if STARTUP_FAILED.load(Ordering::Relaxed) {
        menu::status(crate::business::STARTUP_FAILURE);
        return;
    }
    ASKED.lock().unwrap_or_else(|e| e.into_inner()).push(key);
}

/// On every call of the shop's hook (a script thread, inside a native call),
/// with the shop on. Panics are caught: the empire turns itself off.
pub(crate) fn tick(image: usize, handler: usize) {
    if OFF.load(Ordering::Relaxed) || image == 0 || handler == 0 {
        return;
    }
    let now = STARTED.get_or_init(Instant::now).elapsed().as_millis() as u64;
    if now < NEXT_MS.load(Ordering::Relaxed) || BUSY.swap(true, Ordering::Acquire) {
        return;
    }
    let result = std::panic::catch_unwind(|| {
        static CHECKED: AtomicBool = AtomicBool::new(false);
        if !CHECKED.swap(true, Ordering::Relaxed) {
            if let Err(e) = crate::shopnames::build_check(image) {
                tracing::warn!("empire: off: this title build is not the one the empire is made for ({e})");
                STARTUP_FAILED.store(true, Ordering::Relaxed);
                OFF.store(true, Ordering::Relaxed);
                return false;
            }
        }
        let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
        let Some(e) = guard.as_mut() else { return false };
        // SAFETY: on the hook's script thread inside a native call; the
        // natives are this build's (checked) and take these cells.
        unsafe { step(image, handler, e, now) };
        e.job.is_some()
    });
    match result {
        Ok(fast) => NEXT_MS.store(now + if fast { 5 } else { 150 }, Ordering::Relaxed),
        Err(_) => {
            OFF.store(true, Ordering::Relaxed);
            crate::shopprompt::offer(Source::Empire, None);
            tracing::error!("empire: a panic in the empire's tick; the empire is off for this session");
        }
    }
    BUSY.store(false, Ordering::Release);
}

fn place(v: [f32; 3]) -> [u64; 2] {
    [u64::from(v[0].to_bits()) | u64::from(v[1].to_bits()) << 32, u64::from(v[2].to_bits())]
}

/// Puts the ped at `to` facing `to[3]` (as shopentry.rs).
///
/// # Safety
/// As `call`.
unsafe fn put(image: usize, me: [u64; 2], to: [f32; 4]) {
    let p = place([to[0], to[1], to[2]]);
    // SAFETY: by contract; SET_ENTITY_COORDS with its nine cells.
    unsafe {
        call(image + REQUEST_COLLISION_AT_COORD, &[p[0], p[1]]);
        call(image + SET_ENTITY_COORDS, &[me[0], me[1], p[0], p[1], 0, 0, 0, 0, 0]);
        call(image + SET_ENTITY_HEADING, &[me[0], me[1], u64::from(to[3].to_bits())]);
    }
}

fn frame(e: &mut Empire, now: u64) {
    e.shots.push(now);
}

/// # Safety
/// As `call`.
// ---------------------------------------------------------------------------
// Drug piles (the owner, 2026-12-12: "At the drug spots ... spawn actual piles
// of drugs the players can pick up like in the normal game"). An operation's
// ready stock shows at its load spot as the game's own pickup objects: the
// game shows its "(Y) <product>" on each and gives one of the product's item
// (runs 520, 522: prop_am_com_drugs_coke_bagged_01a "(Y) COCAINE" +1 Cocaine).
// The mod only watches the product's count while he is at the pile: each unit
// he picks up leaves the stock. The pile is rebuilt from the stock every tick
// (never saved): at most min(stock, PILE_MOST) objects, one unit each, so the
// pile never holds more than the stock. It shows only once he has a Stash Bag
// (the operation's Load line gives him one first); an operation whose product
// has no pickup of the game's gets a pile for show and keeps its Load line.

/// One operation's pile: the game's pickup model that gives the product's
/// item (none: no such pickup is known), the model shown otherwise, and the
/// pile's middle from the load spot (metres east, north).
struct Pile {
    pickup: Option<&'static str>,
    show: &'static str,
    offset: [f32; 2],
}

/// In the order of OPS. The pile's middle stands 3.5 m from the load spot: the
/// operation's line (3 m) does not reach the pile, where its Hold Y would take
/// the presses meant for the game's pickups (run 520).
/// The pickups (census runs 520, 522, 526; one unit each, the object gone
/// after): prop_am_com_drugs_pharma_bagged_01a "(Y) PILLS" gives Pills
/// 8f9d8cfa; _weed_bagged_01a "(Y) WEED" Weed befb879f; _coke_bagged_01b
/// "(Y) HALF BRICK COCAINE" Half Brick Cocaine c4068de5 and _ecstacy_bagged_01a
/// "(Y) ECSTASY" Ecstasy ed5fee9f (both with a held Y, run 526; a 0.6 s tap
/// took nothing in run 522); _coke_bagged_07a and _01a "(Y) COCAINE" Cocaine
/// e60d02f5. Not used: _meth_bagged_01a "(Y) CRYSTAL" gives 446b2ffd, an item
/// no operation makes.
/// Places from the floor maps of runs 524, 526 and 531: the trailer, the
/// warehouse and the lab have free ground 3.5 m east; the dock has bins there
/// (free floor 3 m north); the weed grow's yard is free 3.5 m west (IBC tanks
/// stand north-east of its spot).
const PILES: [Pile; OPS.len()] = [
    Pile { pickup: Some("prop_am_com_drugs_pharma_bagged_01a"), show: "prop_am_pill_bag_01a", offset: [3.5, 0.0] },
    Pile { pickup: Some("prop_am_com_drugs_weed_bagged_01a"), show: "prop_am_weed_bag_01a", offset: [-3.5, 0.0] },
    Pile { pickup: Some("prop_am_com_drugs_coke_bagged_01b"), show: "prop_am_brick_01a", offset: [3.5, 0.0] },
    Pile { pickup: Some("prop_am_com_drugs_ecstacy_bagged_01a"), show: "prop_am_drugs_bag_crystals_01a", offset: [3.5, 0.0] },
    Pile { pickup: Some("prop_am_com_drugs_coke_bagged_07a"), show: "prop_am_coke_bag_01a", offset: [0.0, 3.0] },
    // The verified pickups give other items. Keep these as display props
    // and let the operation's Hold Y prompt load its own item into the bag.
    Pile { pickup: None, show: "prop_am_weed_bag_01a", offset: [-3.5, 0.0] },
    Pile { pickup: None, show: "prop_am_brick_01a", offset: [3.5, 0.0] },
];
/// The most objects one pile shows (the script entity table: 400 entries, 120
/// kept for the game; one pile at a time is near).
const PILE_MOST: u32 = 50;
/// The piles' site keys (shoprooms::set_site): "PIL" and the operation.
const PILE_KEY: u32 = 0x5049_4c00;
/// How near the player must be for a pile to be made, and for a rise in the
/// product's count to count as a pickup from it.
const PILE_SHOWN_M: f32 = 80.0;
const PILE_PICK_M: f32 = 6.0;

/// The middle of operation `i`'s pile.
fn pile_at(i: usize) -> [f32; 3] {
    let o = &OPS[i];
    [o.spot[0] + PILES[i].offset[0], o.spot[1] + PILES[i].offset[1], o.spot[2]]
}

/// The objects of a pile of `n` units: rows of six across, 0.24 m apart, each
/// dropped to the ground, turned a little each (the first units nearest the
/// load spot, so the pile grows away from it).
fn pile_layout(i: usize, n: u32, model: u64) -> Vec<crate::shoprooms::Extra> {
    let c = pile_at(i);
    (0..n)
        .map(|k| {
            let (row, col) = ((k / 6) as f32, (k % 6) as f32);
            let at = [c[0] - 0.6 + row * 0.24, c[1] - 0.6 + col * 0.24, c[2]];
            crate::shoprooms::Extra { model, at, heading: [0.0, 85.0, 12.0, 95.0, 170.0, 80.0, 5.0][(k % 7) as usize], nosnap: false, tilt: 0.0 }
        })
        .collect()
}

/// The piles kept to the stock, and the pickups from them counted.
///
/// # Safety
/// As `step`.
unsafe fn piles(image: usize, inventory: u32, pos: [f32; 3], e: &mut Empire) {
    if std::env::var("LARP_EMPIRE_PILES").as_deref() == Ok("0") {
        return;
    }
    // SAFETY: by contract.
    let bag = unsafe { crate::shopbag::carried(image, inventory, crate::shopmoney::STASH_BAG) } > 0;
    e.pile_bag = bag;
    for i in 0..OPS.len() {
        let key = PILE_KEY | i as u32;
        let s = e.ops[i];
        let c = pile_at(i);
        let d = ((pos[0] - c[0]).powi(2) + (pos[1] - c[1]).powi(2)).sqrt();
        // A pickup pile only for a player with a Stash Bag; one for show else.
        let pickup = PILES[i].pickup.filter(|_| bag);
        let model = crate::shoprooms::mm3(pickup.unwrap_or(PILES[i].show));
        let n = if s.owned { s.stock.min(PILE_MOST) } else { 0 };
        crate::shoprooms::set_site(key, c, if n > 0 { PILE_SHOWN_M } else { 0.0 });
        crate::shoprooms::set_site_extras(key, pile_layout(i, n, model));
        // The pickups: the product's count while he is at a pickup pile and no
        // load or sale of the mod's is out.
        let item = crate::shopbag::PRODUCT_ITEMS[i];
        if pickup.is_none() || d > PILE_PICK_M || e.bag.is_some() || e.job.is_some() {
            e.pile_seen[i] = None;
            continue;
        }
        // SAFETY: by contract.
        let have = unsafe { crate::shopbag::carried(image, inventory, item) };
        if let Some(was) = e.pile_seen[i] {
            if have > was {
                let picked = (have - was).min(i64::from(u32::MAX)) as u32;
                let from_stock = picked.min(e.ops[i].stock);
                e.ops[i].stock -= from_stock;
                tracing::info!(
                    "empire: picked up {} from the pile at {}: stock {} -> {}; carried {was} -> {have}{}",
                    units(i, picked),
                    OPS[i].name,
                    s.stock,
                    e.ops[i].stock,
                    if from_stock < picked { format!(" ({} not from the stock)", picked - from_stock) } else { String::new() }
                );
                e.next_rows_ms = 0;
            }
        }
        e.pile_seen[i] = Some(have);
    }
}

unsafe fn step(image: usize, handler: usize, e: &mut Empire, now: u64) {
    // SAFETY: by contract, throughout.
    unsafe {
        let me = call(handler, &[]);
        let me = [me[0], me[1]];
        if me == [0, 0] || !crate::modsave::ready() {
            crate::shopprompt::offer(Source::Empire, None);
            return;
        }
        let inventory = call(image + INVENTORY_ID_FROM_PED, &[me[0], me[1]])[0] as u32;
        if inventory != 0xc000_0003 && inventory != 0xc000_0002 {
            // Not the player's own inventory yet (0xc0000001 at the start).
            crate::shopprompt::offer(Source::Empire, None);
            return;
        }
        let r = call(image + GET_ENTITY_COORDS, &[me[0], me[1], 1]);
        let pos = [f32::from_bits(r[0] as u32), f32::from_bits((r[0] >> 32) as u32), f32::from_bits(r[1] as u32)];

        // A money request that ended.
        if let Some(job) = e.job.take() {
            match crate::shopmoney::take(job.ticket) {
                Some(o) => finish(image, me, e, job.what, &o, now),
                None => e.job = Some(job),
            }
        }
        // A bag job that ended.
        if let Some((ticket, what)) = e.bag {
            if let Some(d) = crate::shopbag::take(ticket) {
                e.bag = None;
                bag_done(image, inventory, e, what, d, now);
            }
        }

        // Test drivers: moves, rows asked for, frames, the death test.
        for g in e.gotos.iter_mut().filter(|g| !g.2 && crate::shopgoto::due(g.1, now)) {
            g.2 = true;
            match goto_place(&g.0) {
                Some(to) => {
                    put(image, me, to);
                    tracing::info!("empire test: moved to {} ({:.2}, {:.2}, {:.2})", g.0, to[0], to[1], to[2]);
                }
                None => tracing::warn!("empire test: no place {:?}", g.0),
            }
        }
        let asked_now: Vec<String> = e
            .asks
            .iter_mut()
            .filter(|a| !a.2 && crate::shopgoto::due(a.1, now))
            .map(|a| {
                a.2 = true;
                a.0.clone()
            })
            .collect();
        for what in asked_now {
            match ask_key(&what) {
                Some(k) => {
                    tracing::info!("empire test: asks for {what} ({k:#x}) as the menu would");
                    ask(k);
                }
                None => tracing::warn!("empire test: no row {what:?}"),
            }
        }
        let shots_due = e.shot_times.iter_mut().filter(|t| !t.1 && crate::shopgoto::due(t.0, now)).map(|t| t.1 = true).count();
        for _ in 0..shots_due {
            frame(e, now);
        }
        if let Some(k) = e.kill.as_mut().filter(|k| !k.1 && crate::shopgoto::due(k.0, now)) {
            k.1 = true;
            call(image + SET_ENTITY_HEALTH, &[me[0], me[1], 0, 0, 0, 0, 0]);
            tracing::info!("empire test: the player's health set to 0 (LARP_EMPIRE_KILL); carrying {:?}", e.load);
            e.shots.extend([now + 1500, now + 4000]);
        }
        if let Some(p) = e.shots.iter().position(|&t| now >= t) {
            e.shots.remove(p);
            if let Ok(dir) = std::env::var("LARP_CAPTURE") {
                let _ = std::fs::write(std::path::Path::new(&dir).join("now"), b"");
                tracing::info!("empire: frame asked for");
            }
        }

        // The drug piles at the operations (job 5).
        piles(image, inventory, pos, e);

        // Production, once a second; a carried load is lost when the player
        // dies or is arrested.
        if now >= e.next_count_ms {
            e.next_count_ms = now + 1000;
            produce(image, e);
            let dead = call(image + DEAD_OR_DYING, &[me[0], me[1], 1])[0] & 0xff != 0;
            let arrested = call(image + BEING_ARRESTED, &[me[0], me[1], 1])[0] & 0xff != 0
                || call(image + PED_BEING_ARRESTED, &[me[0], me[1]])[0] & 0xff != 0
                || call(image + PED_CUFFED, &[me[0], me[1]])[0] & 0xff != 0;
            // The carried stock is the game's own items: read it from them.
            if let Some(l) = e.restore_candidate(now, dead || arrested) {
                let item = crate::shopbag::PRODUCT_ITEMS[l.op];
                let have = crate::shopbag::carried(image, inventory, item);
                if have <= 0 {
                    e.restored = None;
                    // LARP_BAG_NOFETCH=1 (a probe): leave the bag where the game put it.
                    let fetch_on = std::env::var("LARP_BAG_NOFETCH").as_deref() != Ok("1");
                    if let Some((bag, to)) = crate::shopbag::bag_away(image, inventory, item).filter(|_| fetch_on) {
                        tracing::info!("empire: the state file has {} {} carried; the game moved the bag holding them off the player at the load: it is moved back", l.units, OPS[l.op].product);
                        if let Ok(t) = crate::shopbag::fetch(image, inventory, bag, to, item) {
                            e.bag = Some((t, BagJob::Fetch { load: l }));
                        }
                    } else if fetch_on {
                        tracing::info!("empire: the state file has {} {} carried and the bag has none (a state from before the bag): they are put in the bag", l.units, OPS[l.op].product);
                        if let Ok(t) = crate::shopbag::load(image, inventory, item, l.units) {
                            e.bag = Some((t, BagJob::Restore { load: l }));
                        }
                    }
                }
            }
            if e.bag.is_none() && e.lost.is_none() && !dead {
                carried_check(image, inventory, e);
            }
            if let Some(l) = e.load {
                let selling = matches!(e.job, Some(Job { what: Pending::Sell { .. }, .. })) || matches!(e.bag, Some((_, BagJob::Sell { .. })));
                if (dead || arrested) && !selling && e.lost.is_none() {
                    tracing::info!("empire: {} carrying {}: what the game does with them is checked when that is over", if dead { "died" } else { "arrested" }, goods_text(&e.goods));
                    e.lost = Some((l, now, dead));
                }
            }
            // Over (respawned, or 15 s after an arrest): the items the game
            // kept are taken away (the empire's rule: stock carried is lost),
            // every product.
            if let Some((_, at, was_dead)) = e.lost {
                let over = if was_dead { !dead && now > at + 3000 } else { now > at + 15_000 };
                if over && e.bag.is_none() {
                    e.lost = None;
                    let had = e.goods;
                    let mut left: Goods = [0; OPS.len()];
                    for (k, n) in left.iter_mut().enumerate() {
                        *n = crate::shopbag::carried(image, inventory, crate::shopbag::PRODUCT_ITEMS[k]).clamp(0, i64::from(u32::MAX)) as u32;
                    }
                    tracing::info!("empire: after the {}, the game had left {} of the {} carried", if was_dead { "death" } else { "arrest" }, goods_text(&left), goods_text(&had));
                    if let Some(first) = (0..OPS.len()).find(|&k| left[k] > 0) {
                        match crate::shopbag::sell(image, inventory, crate::shopbag::PRODUCT_ITEMS[first], left[first]) {
                            Ok(t) => e.bag = Some((t, BagJob::Lose { asked: left, lost: [0; OPS.len()], dead: was_dead, now: first })),
                            Err(why) => tracing::warn!("empire: the carried stock could not be taken away: {why}"),
                        }
                    } else {
                        e.load = None;
                        e.goods = [0; OPS.len()];
                        crate::shopmap::refresh();
                        let text = format!("{}. You lost the {} you carried.", if was_dead { "Wasted" } else { "Busted" }, goods_text(&had));
                        tracing::info!("empire: {text} (the game took them)");
                        menu::status(text);
                    }
                }
            }
        }

        // Rows the menu asked for.
        let asked = std::mem::take(&mut *ASKED.lock().unwrap_or_else(|x| x.into_inner()));
        for k in asked {
            act(image, inventory, e, k);
        }

        // The line at a spot.
        prompt(image, me, inventory, pos, e, now);

        // The rows' names, and whether they are listed.
        if now >= e.next_rows_ms {
            e.next_rows_ms = now + 2000;
            rename_rows(e);
        }
    }
}

/// `op:<n>`, `sell:<n>` or `x,y,z[,h]`.
fn goto_place(what: &str) -> Option<[f32; 4]> {
    if let Some(n) = what.strip_prefix("op:") {
        let op = OPS.get(n.parse::<usize>().ok()?.checked_sub(1)?)?;
        return Some(op.spot);
    }
    if let Some(n) = what.strip_prefix("sell:") {
        let s = SELL_POINTS.get(n.parse::<usize>().ok()?.checked_sub(1)?)?;
        return Some([s.spot[0], s.spot[1], s.spot[2], 0.0]);
    }
    let v: Vec<f32> = what.split(',').filter_map(|t| t.trim().parse().ok()).collect();
    (v.len() >= 3).then(|| [v[0], v[1], v[2], v.get(3).copied().unwrap_or(0.0)])
}

/// `buy:<n>`, `supplies:<n>`, ..., `summary`.
fn ask_key(what: &str) -> Option<u32> {
    if what == "summary" {
        return Some(SUMMARY);
    }
    let (action, n) = what.split_once(':')?;
    let a = ACTIONS.iter().position(|x| *x == action)?;
    let i = n.parse::<usize>().ok()?.checked_sub(1)?;
    (i < OPS.len()).then(|| key(i, a))
}

/// Stable across reloads of the same save and inspection period.
fn inspection_roll(site: usize, period: i64) -> u64 {
    let mut x = (period as u64).wrapping_add((site as u64 + 1).wrapping_mul(0x9e3779b97f4a7c15));
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    (x ^ (x >> 31)) % 100
}

fn inspect_stock(s: &mut OpState, site: usize, previous_minute: i64, minute: i64) -> u32 {
    let interval = raid_after_hours() * 60;
    // Old saves have no inspection period. Start at the previous clock
    // rather than applying inspections from before the save was loaded.
    if s.raid_checked_at == 0 {
        s.raid_checked_at = previous_minute;
    }
    let count = minute.saturating_sub(s.raid_checked_at).max(0) / interval;
    if count == 0 {
        return 0;
    }
    let chance = if s.security { raid_chance() / 2 } else { raid_chance() };
    let mut lost = 0;
    // Bound catch-up after an exceptionally large clock jump.
    for n in (count - 10_000).max(0)..count {
        if s.stock == 0 { break; }
        let p = s.raid_checked_at.saturating_add((n + 1).saturating_mul(interval)).div_euclid(interval);
        if inspection_roll(site, p) < chance {
            let taken = ((f64::from(s.stock) * raid_share()).round() as u32).min(s.stock);
            s.stock -= taken;
            lost += taken;
        }
    }
    s.raid_checked_at = s.raid_checked_at.saturating_add(count.saturating_mul(interval));
    lost
}

/// Production since the last count, in in-game minutes (times the test's
/// scale), followed by periodic inspections of stored product.
///
/// # Safety
/// As `call`.
unsafe fn produce(image: usize, e: &mut Empire) {
    // SAFETY: by contract.
    let c = unsafe { crate::shopclock::now(image) };
    let minute = c.epoch.div_euclid(60);
    if e.last_minute < 0 || minute < e.last_minute {
        if e.last_minute >= 0 {
            tracing::info!("empire clock: went back ({} -> {minute}); production counts from now", e.last_minute);
        }
        e.last_minute = minute;
        return;
    }
    let previous_minute = e.last_minute;
    let real = minute - previous_minute;
    if real == 0 {
        return;
    }
    e.last_minute = minute;
    let scaled = real as f64 * e.scale + e.scaled_carry;
    let minutes = scaled.floor();
    e.scaled_carry = scaled - minutes;
    let mut changed = Vec::new();
    for (i, s) in e.ops.iter_mut().enumerate() {
        if !s.owned {
            continue;
        }
        let op = &OPS[i];
        let cap = s.cap(op);
        let before = (s.supplies, s.stock);
        if s.supplies > 0 && s.stock < cap {
            let made = f64::from(s.progress) + f64::from(s.rate(op)) * minutes / 60.0 * 1000.0;
            let units = (made / 1000.0).floor().min(f64::from(u32::MAX)) as u32;
            let units_can = units.min(s.supplies).min(cap - s.stock);
            s.supplies -= units_can;
            s.stock += units_can;
            s.progress = if units_can == units { (made - f64::from(units) * 1000.0) as u32 } else { 0 };
        } else {
            s.progress = 0;
        }
        let lost = inspect_stock(s, i, previous_minute, minute);
        if lost > 0 {
            tracing::info!("empire: inspection at {} seized {lost} units", op.name);
            menu::status(larp_i18n::tr_args("Inspection at {0}: {1} units of stock seized.", &[op.name, &lost.to_string()]));
        }
        if before != (s.supplies, s.stock) {
            changed.push(format!("{}: supplies {} -> {}, stock {} -> {}/{}", op.name, before.0, s.supplies, before.1, s.stock, cap));
        }
    }
    if !changed.is_empty() {
        tracing::info!("empire production: {real} in-game min ({minutes} counted, scale {}) at {:02}:{:02} day {} (epoch {}): {}", e.scale, c.hours, c.minutes, c.day, c.epoch, changed.join("; "));
    }
}

/// What buying row `action` of operation `i` does (paid or free); its text.
fn apply(e: &mut Empire, i: usize, action: usize, units: u32, paid: &str) -> String {
    let op = &OPS[i];
    match action {
        0 => {
            e.ops[i] = OpState { owned: true, raid_checked_at: e.last_minute.max(0), ..OpState::default() };
            crate::shopmap::refresh();
            format!("{} is now yours, for {paid}. Buy supplies next: it makes {} while supplies last.", op.name, op.product)
        }
        1 => {
            e.ops[i].supplies = (e.ops[i].supplies + units).min(e.ops[i].supply_cap(op));
            format!("Bought {units} supplies for {} for {paid}. Supplies {}/{}.", op.name, e.ops[i].supplies, e.ops[i].supply_cap(op))
        }
        _ => {
            let what = ACTIONS[action];
            match action {
                2 => e.ops[i].equipment = true,
                3 => e.ops[i].staff = true,
                _ => e.ops[i].security = true,
            }
            let effect = match action {
                2 => format!("production {:.1} an in-game hour", e.ops[i].rate(op)),
                3 => format!("room for {} {} and {} supplies", e.ops[i].cap(op), op.product, e.ops[i].supply_cap(op)),
                _ => "half the inspection risk and half the heat at a sale".to_owned(),
            };
            format!("Bought {what} for {} for {paid}: {effect}.", op.name)
        }
    }
}

/// A row asked for (A, A on it, or a test).
///
/// # Safety
/// As `call`.
unsafe fn act(image: usize, inventory: u32, e: &mut Empire, k: u32) {
    if matches!(k & 15, 5 | 6) {
        let i = ((k >> 4) & 0xfff) as usize;
        if i >= OPS.len() || !crate::modsave::ready() { return; }
        match e.local_sale(i, k & 15 == 6) {
            Err(msg) => menu::status(larp_i18n::tr(msg)),
            Ok(0) => menu::status(larp_i18n::tr_args("Sell all stock at {0} for {1}? Confirm within 15 seconds.", &[OPS[i].name, &money(e.local_price(i))])),
            Ok(amount) => {
                tracing::info!("empire: local sale {} for {amount}", OPS[i].name);
                // SAFETY: same script tick and inventory as the summary button.
                unsafe { act(image, inventory, e, SUMMARY) };
            }
        }
        return;
    }
    e.local_quote = None;
    let text = if k == SUMMARY {
        if e.owed > 0 && e.job.is_none() {
            // SAFETY: by contract.
            match unsafe { crate::shopmoney::start(image, inventory, Ask::Income(e.owed.min(i64::from(u32::MAX)) as u32), "the empire's owed money") } {
                Ok(ticket) => {
                    e.job = Some(Job { ticket, what: Pending::Owed { amount: e.owed } });
                    format!("Paying in the {} you are owed.", money(e.owed))
                }
                Err(why) => format!("The {} you are owed was not paid in. {why}", money(e.owed)),
            }
        } else {
            summary(e)
        }
    } else {
        let i = ((k >> 4) & 0xfff) as usize;
        let a = (k & 0xf) as usize;
        let Some(op) = OPS.get(i) else { return };
        // The shop's price row ("free"), or a test's LARP_EMPIRE_FREE=1.
        let free = menu::free() || std::env::var("LARP_EMPIRE_FREE").as_deref() == Ok("1");
        // (price, supply units) of what is asked, or why not.
        let wanted: Result<(i64, u32), String> = match a {
            0 if e.ops[i].owned => {
                let s = e.ops[i];
                Err(format!(
                    "{}: owned. Supplies {}/{}, stock {}/{} ({} at a buyer), {:.1} {} an in-game hour. Upgrades: equipment {}, staff {}, security {}.",
                    op.name,
                    s.supplies,
                    s.supply_cap(op),
                    s.stock,
                    s.cap(op),
                    money(e.stock_value(i)),
                    s.rate(op),
                    op.product,
                    yes(s.equipment),
                    yes(s.staff),
                    yes(s.security)
                ))
            }
            0 if !e.gate_open() => Err(format!("{} is not for sale yet. Buy a business first.", op.name)),
            0 => Ok((op.price(), 0)),
            _ if !e.ops[i].owned => Err(format!("Buy {} first.", op.name)),
            1 => {
                let s = e.ops[i];
                let need = s.supply_cap(op).saturating_sub(s.supplies);
                if need == 0 { Err(format!("Supplies for {} are full ({}).", op.name, s.supplies)) } else { Ok((i64::from(need) * crate::business::upgrades::supply_cost(op), need)) }
            }
            2..=4 => {
                let have = match a {
                    2 => e.ops[i].equipment,
                    3 => e.ops[i].staff,
                    _ => e.ops[i].security,
                };
                if have { Err(format!("You already own {} for {}.", ACTIONS[a], op.name)) } else { Ok((upgrade_price(i, a), 0)) }
            }
            _ => return,
        };
        match wanted {
            Err(text) => text,
            Ok((price, units)) if free => {
                tracing::info!("empire: {} {}: free (the shop's price row says free), {} not taken", op.name, ACTIONS[a], money(price));
                apply(e, i, a, units, "free")
            }
            Ok(_) if e.job.is_some() => format!("{} not bought. Another payment is in progress. Try again in a moment.", first_up(&thing(i, a))),
            Ok((price, units)) => {
                // SAFETY: by contract.
                match unsafe { crate::shopmoney::start(image, inventory, Ask::Charge(price.min(i64::from(u32::MAX - 1)) as u32), "the empire") } {
                    Ok(ticket) => {
                        e.job = Some(Job { ticket, what: Pending::Buy { i, action: a, price, units } });
                        format!("Paying {} for {}.", money(price), thing(i, a))
                    }
                    Err(why) => format!("{} not bought. {why}", first_up(&thing(i, a))),
                }
            }
        }
    };
    tracing::info!("empire: {text}");
    menu::status(text);
    e.next_rows_ms = 0;
}

/// A money request of the empire's ended: its outcome applied.
///
/// # Safety
/// As `call`.
unsafe fn finish(image: usize, me: [u64; 2], e: &mut Empire, what: Pending, o: &crate::shopmoney::Outcome, now: u64) {
    let text = match what {
        Pending::Buy { i, action, price, units } => {
            if o.charged() || o.charged_some() {
                let paid = -o.delta();
                e.spent += paid;
                if paid != price {
                    tracing::warn!("empire: {} {}: {} taken, not the price {}", OPS[i].name, ACTIONS[action], money(paid), money(price));
                }
                apply(e, i, action, units, &money(paid))
            } else {
                format!("{} not bought: {}. Nothing was taken.", first_up(&thing(i, action)), o.why())
            }
        }
        Pending::Sell { sold, paid, value, buyer, site, km } => {
            let got = o.paid_in();
            let place = buyer.map_or_else(|| format!("at {}", OPS[site].name), |j| format!("to the {}", SELL_POINTS[j].name));
            // The items left the bag before the payment (shopbag); what is
            // still carried is read from the game's items each second.
            e.earned += value;
            e.sales += 1;
            crate::shopmap::refresh();
            let rest = value - got;
            e.owed += rest;
            let first = (0..OPS.len()).find(|&k| sold[k] > 0).unwrap_or(0);
            // SAFETY: by contract.
            let heat = if buyer.is_some() { unsafe { heat(image, me, e, Load { op: first, units: sold[first] }) } } else { String::new() };
            let carried = |k: usize| if buyer.is_some() { format!(" ({:.1} km carried)", km[k]) } else { String::new() };
            for k in (0..OPS.len()).filter(|&k| sold[k] > 0) {
                tracing::info!("empire: sale {place}: {} for {}{}", units(k, sold[k]), money(paid[k]), carried(k));
            }
            // One product: one sentence; several: the total, then one
            // sentence per product.
            let what = if kinds(&sold) == 1 {
                format!("Sold {} {place} for {}{}.", units(first, sold[first]), money(value), carried(first))
            } else {
                let each: Vec<String> = (0..OPS.len()).filter(|&k| sold[k] > 0).map(|k| format!(" {}: {}{}.", first_up(&units(k, sold[k])), money(paid[k]), carried(k))).collect();
                format!("Sold your load {place} for {}.{}", money(value), each.concat())
            };
            if rest > 0 {
                format!("{what} Your bank is full: {} paid in, {} owed. Select the Empire summary on your phone to pay it in later.{heat}", money(got), money(rest))
            } else {
                format!("{what}{heat}")
            }
        }
        Pending::Owed { amount } => {
            let got = o.paid_in().min(e.owed);
            e.owed -= got;
            if got == amount { format!("Paid in the {} you were owed.", money(got)) } else { format!("Paid in {} of the {} you were owed. {} is still owed: your bank is full.", money(got), money(amount), money(e.owed)) }
        }
    };
    tracing::info!("empire: {text}");
    menu::status(text.clone());
    e.said = Some((text, Instant::now() + Duration::from_secs(6)));
    e.next_rows_ms = 0;
    e.shots.push(now + 2000);
}

/// The end of a bag job: what the game took into or out of the bag.
///
/// # Safety
/// As `step`.
unsafe fn bag_done(image: usize, inventory: u32, e: &mut Empire, what: BagJob, d: crate::shopbag::Done, now: u64) {
    let text = match what {
        BagJob::Load { op, asked } => {
            let got = d.moved.min(e.ops[op].stock);
            e.ops[op].stock -= got;
            if got > 0 {
                e.ops[op].full_since = 0;
            }
            // SAFETY: by contract.
            unsafe { carried_check(image, inventory, e) };
            crate::shopmap::refresh();
            let bag = if d.new_bag { " You got a Stash Bag to carry them." } else { "" };
            // SAFETY: by contract.
            let has_bag = unsafe { crate::shopbag::carried(image, inventory, crate::shopmoney::STASH_BAG) } > 0;
            match got {
                0 if d.fetched && !has_bag => "Not done: your Stash Bag is in a vehicle and could not be moved back to you.".to_owned(),
                0 if asked == 0 && d.fetched => format!("Your Stash Bag is back with you. Pick up the {} from the pile.", OPS[op].product),
                0 if asked == 0 && d.new_bag => format!("You got a Stash Bag. Pick up the {} from the pile.", OPS[op].product),
                0 if asked == 0 => format!("You have a Stash Bag. Pick up the {} from the pile.", OPS[op].product),
                0 => format!("Your bag is full. Nothing was loaded. Sell what you carry first.{bag}"),
                n if n < asked => format!("Your bag is full. Loaded {n} of {}.{bag}", units(op, asked)),
                n if e.ops[op].stock > 0 => format!("Loaded {} at {}. {} stay: you carry {} at most.{bag}", units(op, n), OPS[op].name, e.ops[op].stock, crate::shopbag::CARRY_MOST),
                n => format!("Loaded {} at {}. Take them to a buyer on the map, or sell them here for less.{bag}", units(op, n), OPS[op].name),
            }
        }
        BagJob::Sell { asked, mut sold, values, km, buyer, site, now: k } => {
            sold[k] = d.moved.min(asked[k]);
            e.sold_from_bag(k, sold[k]);
            tracing::info!("empire: sale: {} of {} out of the bag", sold[k], units(k, asked[k]));
            // The next product carried, then the money for all of them.
            if let Some(next) = (k + 1..OPS.len()).find(|&j| asked[j] > 0) {
                // SAFETY: by contract.
                match unsafe { crate::shopbag::sell(image, inventory, crate::shopbag::PRODUCT_ITEMS[next], asked[next]) } {
                    Ok(t) => {
                        e.bag = Some((t, BagJob::Sell { asked, sold, values, km, buyer, site, now: next }));
                        return;
                    }
                    Err(why) => tracing::warn!("empire: sale: the {} were not taken out: {why}", OPS[next].product),
                }
            }
            // SAFETY: by contract.
            unsafe { carried_check(image, inventory, e) };
            let mut paid = [0i64; OPS.len()];
            for j in 0..OPS.len() {
                paid[j] = values[j] * i64::from(sold[j]) / i64::from(asked[j].max(1));
            }
            let value: i64 = paid.iter().sum();
            if kinds(&sold) == 0 {
                format!("Not sold: the game would not take the {} out of your bag. You still carry them.", goods_text(&asked))
            } else {
                // SAFETY: by contract.
                match unsafe { crate::shopmoney::start(image, inventory, Ask::Income(value.min(i64::from(u32::MAX)) as u32), "an empire sale") } {
                    Ok(ticket) => {
                        e.job = Some(Job { ticket, what: Pending::Sell { sold, paid, value, buyer, site, km } });
                        return;
                    }
                    Err(why) => {
                        // The items are gone: the whole value is owed.
                        e.owed += value;
                        e.earned += value;
                        e.sales += 1;
                        format!("Sold {} for {}. It could not be paid in now ({why}); it is owed. Select the Empire summary on your phone to pay it in.", goods_text(&sold), money(value))
                    }
                }
            }
        }
        BagJob::Fetch { load } => {
            // SAFETY: by contract.
            unsafe { carried_check(image, inventory, e) };
            tracing::info!("empire: after the move the player carries {} of the {} {} saved as carried", e.load.map_or(0, |l| l.units), load.units, OPS[load.op].product);
            return;
        }
        BagJob::Restore { load } => {
            // SAFETY: by contract.
            unsafe { carried_check(image, inventory, e) };
            tracing::info!("empire: {} of the {} {} saved as carried are in the bag now", d.moved, load.units, OPS[load.op].product);
            return;
        }
        BagJob::Lose { asked, mut lost, dead, now: k } => {
            lost[k] = d.moved.min(asked[k]);
            if let Some(next) = (k + 1..OPS.len()).find(|&j| asked[j] > 0) {
                // SAFETY: by contract.
                match unsafe { crate::shopbag::sell(image, inventory, crate::shopbag::PRODUCT_ITEMS[next], asked[next]) } {
                    Ok(t) => {
                        e.bag = Some((t, BagJob::Lose { asked, lost, dead, now: next }));
                        return;
                    }
                    Err(why) => tracing::warn!("empire: the carried {} could not be taken away: {why}", OPS[next].product),
                }
            }
            // SAFETY: by contract.
            unsafe { carried_check(image, inventory, e) };
            format!("{}. You lost the {} you carried.", if dead { "Wasted" } else { "Busted" }, goods_text(&lost))
        }
    };
    tracing::info!("empire: {text} (bag job: {d:?})");
    menu::status(text.clone());
    e.said = Some((text, Instant::now() + Duration::from_secs(6)));
    e.next_rows_ms = 0;
    e.shots.push(now + 2000);
}

/// The carried load from the game's own items: the first product the
/// player carries (our saved "load" line is only a cross-check).
///
/// # Safety
/// As `step`.
unsafe fn carried_check(image: usize, inventory: u32, e: &mut Empire) {
    let counts: Vec<i64> = crate::shopbag::PRODUCT_ITEMS.iter().map(|&id| {
        // SAFETY: by contract.
        unsafe { crate::shopbag::carried(image, inventory, id) }
    }).collect();
    let now = e.load.map(|l| (l.op, counts[l.op])).filter(|x| x.1 > 0).or_else(|| counts.iter().position(|&c| c > 0).map(|i| (i, counts[i])));
    let new = now.map(|(op, c)| Load { op, units: c.min(i64::from(u32::MAX)) as u32 });
    let mut goods: Goods = [0; OPS.len()];
    for (g, c) in goods.iter_mut().zip(&counts) {
        *g = (*c).clamp(0, i64::from(u32::MAX)) as u32;
    }
    if goods != e.goods || new.is_some() != e.load.is_some() {
        tracing::info!("empire: the carried stock from the game's items: {} (was {})", goods_text(&goods), goods_text(&e.goods));
        crate::shopmap::refresh();
    }
    e.load = new;
    e.goods = goods;
}

fn yes(b: bool) -> &'static str {
    if b { "yes" } else { "no" }
}

fn summary(e: &Empire) -> String {
    let owned: Vec<usize> = (0..OPS.len()).filter(|i| e.ops[*i].owned).collect();
    let value: i64 = owned.iter().map(|i| e.stock_value(*i)).sum();
    let load = match (e.load, kinds(&e.goods)) {
        (None, _) => "nothing carried".to_owned(),
        (Some(l), 0 | 1) => format!("carrying {} from {} ({} at the farthest buyer)", units(l.op, l.units), OPS[l.op].name, money(best_sale(l))),
        (Some(_), _) => format!("carrying {} (up to {} at a buyer)", goods_text(&e.goods), money(goods_best(&e.goods))),
    };
    let owed = if e.owed > 0 { format!(" {} owed: select this again to pay it in.", money(e.owed)) } else { String::new() };
    format!("Empire: {} of {} operations. Stock worth {} at a buyer. {}. Earned {}, spent {}, {} sales.{owed}", owned.len(), OPS.len(), money(value), first_up(&load), money(e.earned), money(e.spent), e.sales)
}

/// The best a load fetches at any buyer.
fn best_sale(l: Load) -> i64 {
    (0..SELL_POINTS.len()).map(|s| sale_value(l, s).0).max().unwrap_or(0)
}

fn pickup_hint(i: usize, pos: [f32; 3], bag: bool) -> Option<(f32, String)> {
    let p = OPS[i].spot;
    let t = if bag { pile_at(i) } else { [p[0], p[1], p[2]] };
    let (x,y) = (t[0]-pos[0], t[1]-pos[1]);
    let d = x.hypot(y);
    if d > 65. || (t[2]-pos[2]).abs() >= NEAR_Z || (bag && d < 2.2) { return None; }
    let k = ((x.atan2(y) / std::f32::consts::FRAC_PI_4).round() as i32).rem_euclid(8) as usize;
    let dir = larp_i18n::tr(["north","north-east","east","south-east","south","south-west","west","north-west"][k]);
    let key = if bag { "Goods · {0} m · {1}" } else { "Stash bag · {0} m · {1}" };
    Some((d, larp_i18n::tr_args(key, &[&format!("{d:.0}"), &dir])))
}

/// The line where the player stands, and what a held Y does there.
///
/// # Safety
/// As `call`.
unsafe fn prompt(image: usize, me: [u64; 2], inventory: u32, pos: [f32; 3], e: &mut Empire, now: u64) {
    // SAFETY: by contract, throughout.
    unsafe {
        // The press first: it belongs to the line that showed.
        let mut pressed = crate::shopprompt::pressed(Source::Empire);
        let flat = |p: [f32; 3]| ((pos[0] - p[0]).powi(2) + (pos[1] - p[1]).powi(2)).sqrt();
        let near = |p: [f32; 3]| flat(p) < NEAR && (pos[2] - p[2]).abs() < NEAR_Z;
        let in_vehicle = call(image + IN_ANY_VEHICLE, &[me[0], me[1], 0, 0, 0])[0] & 0xff != 0;
        let spot = if in_vehicle || larp_hle::settings::shop::world_ms().is_none() {
            None
        } else {
            (0..OPS.len()).find(|&i| near([OPS[i].spot[0], OPS[i].spot[1], OPS[i].spot[2]])).map(|i| (0u8, i)).or_else(|| (0..SELL_POINTS.len()).find(|&j| near(SELL_POINTS[j].spot)).map(|j| (1u8, j)))
        };
        if spot != e.at {
            if let Some((kind, i)) = spot {
                tracing::info!("empire: at {} {}", if kind == 0 { "operation" } else { "buyer" }, if kind == 0 { OPS[i].name } else { SELL_POINTS[i].name });
            }
            e.at = spot;
            // A held Y from before this spot does not count here.
            pressed = false;
        }
        let Some((kind, i)) = spot else {
            let guide = if !in_vehicle && larp_hle::settings::shop::world_ms().is_some()
                && e.load.is_none() && e.job.is_none() && e.bag.is_none() {
                (0..OPS.len()).filter(|&i| e.ops[i].owned && e.ops[i].stock > 0 && PILES[i].pickup.is_some())
                    .find_map(|i| pickup_hint(i, pos, e.pile_bag))
            } else { None };
            crate::shopprompt::offer(Source::Empire, guide);
            return;
        };
        let dist = if kind == 0 { flat([OPS[i].spot[0], OPS[i].spot[1], OPS[i].spot[2]]) } else { flat(SELL_POINTS[i].spot) };
        if let Some((line, until)) = &e.said {
            if Instant::now() < *until {
                crate::shopprompt::offer(Source::Empire, Some((dist, line.clone())));
                return;
            }
        }
        let selling = |g: &Goods, value: i64| {
            if kinds(g) > 1 { format!("Selling your load for {}.", money(value)) } else { format!("Selling {} for {}.", goods_text(g), money(value)) }
        };
        let line = if let Some((_, BagJob::Load { asked: 0, .. })) = &e.bag {
            Some("Getting a Stash Bag.".to_owned())
        } else if let Some((_, BagJob::Load { op, asked })) = &e.bag {
            Some(format!("Loading {} at {}.", units(*op, *asked), OPS[*op].name))
        } else if let Some((_, BagJob::Sell { asked, values, .. })) = &e.bag {
            Some(selling(asked, values.iter().sum()))
        } else if let Some(Job { what: Pending::Sell { sold, value, .. }, .. }) = &e.job {
            Some(selling(sold, *value))
        } else if kind == 0 {
            let s = e.ops[i];
            let op = &OPS[i];
            let g = e.goods;
            Some(match (s.owned, e.load) {
                (false, _) if e.gate_open() => format!("{} is for sale for {}. Buy it in PandaMart on your phone.", op.name, money(op.price())),
                (false, _) => format!("{} is for sale once you own a business.", op.name),
                (true, Some(_)) if kinds(&g) > 1 => format!("Hold Y   Sell your load here for {} ({}; a buyer pays up to {})", money(goods_value(&g, None)), goods_text(&g), money(goods_best(&g))),
                (true, Some(l)) => format!("Hold Y   Sell the {} here for {} (a buyer pays up to {})", units(l.op, l.units), money(site_value(l)), money(best_sale(l))),
                (true, None) if s.stock > 0 => format!("Hold Y   Load {} {} (up to {} at a buyer)", s.stock, op.product, money(best_sale(Load { op: i, units: s.stock }))),
                (true, None) if s.supplies == 0 => format!("{} has no supplies. Buy supplies on your phone.", op.name),
                (true, None) => format!("{} is making {}. Supplies {}/{}, stock 0/{}.", op.name, op.product, s.supplies, s.supply_cap(op), s.cap(op)),
            })
        } else {
            let g = e.goods;
            e.load.map(|l| {
                if kinds(&g) > 1 {
                    format!("Hold Y   Sell your load for {} ({})", money(goods_value(&g, Some(i))), goods_text(&g))
                } else {
                    let (v, d) = sale_value(l, i);
                    format!("Hold Y   Sell {} for {} ({:.1} km from {})", units(l.op, l.units), money(v), d, OPS[l.op].name)
                }
            })
        };
        // At an operation with a pickup pile its stock is loaded by picking the
        // objects up: no Load line (a Sell line stays); and none at all near
        // the pile, where the game's pickups take the presses.
        // Without a Stash Bag the line gives the bag alone first (the pile is
        // one for show until he has it).
        let pickup_op = kind == 0 && PILES[i].pickup.is_some() && e.ops[i].owned && e.ops[i].stock > 0;
        let near_pile = pickup_op && e.pile_bag && crate::shoprooms::site_made(PILE_KEY | i as u32) > 0 && {
            let c = pile_at(i);
            ((pos[0] - c[0]).powi(2) + (pos[1] - c[1]).powi(2)).sqrt() < 2.2
        };
        let line = match line {
            _ if near_pile => None,
            Some(l) if pickup_op && l.starts_with("Hold Y   Load") => Some(if e.pile_bag {
                pickup_hint(i, pos, true).map(|p| p.1).unwrap_or_else(|| format!("Pick up the {} from the pile.", OPS[i].product))
            } else {
                format!("Hold Y   Take a Stash Bag for the {}", OPS[i].product)
            }),
            l => l,
        };
        let actionable = line.as_deref().is_some_and(|l| l.starts_with("Hold Y"));
        crate::shopprompt::offer(Source::Empire, line.map(|l| (dist, l)));
        if !pressed || !actionable || e.job.is_some() || e.bag.is_some() {
            return;
        }
        let text = match (kind, e.load) {
            (0, Some(_)) if e.ops[i].owned => start_sale(image, inventory, e, None, i),
            (0, None) if e.ops[i].owned && e.ops[i].stock > 0 => {
                // (At a pickup pile: the Stash Bag alone, 0 units.)
                let asked = if PILES[i].pickup.is_some() { 0 } else { e.ops[i].stock.min(crate::shopbag::CARRY_MOST) };
                match crate::shopbag::load(image, inventory, crate::shopbag::PRODUCT_ITEMS[i], asked) {
                    Ok(ticket) => {
                        e.bag = Some((ticket, BagJob::Load { op: i, asked }));
                        if asked == 0 { "Getting a Stash Bag.".to_owned() } else { format!("Loading {} at {}.", units(i, asked), OPS[i].name) }
                    }
                    Err(why) => format!("Not loaded: {why}"),
                }
            }
            (1, Some(l)) => start_sale(image, inventory, e, Some(i), l.op),
            _ => return,
        };
        tracing::info!("empire: {text}");
        menu::status(text);
        e.next_rows_ms = 0;
        frame(e, now + 500);
    }
}

/// A sale of everything carried: at buyer `buyer`, or back at operation
/// `site` (`buyer` None). The first product's remove request goes out; the
/// rest follow in `bag_done`. The text for the player.
///
/// # Safety
/// As `call`.
unsafe fn start_sale(image: usize, inventory: u32, e: &mut Empire, buyer: Option<usize>, site: usize) -> String {
    // The goods as last read; the first load alone if they were not read yet.
    let mut g = e.goods;
    if kinds(&g) == 0 {
        if let Some(l) = e.load {
            g[l.op] = l.units;
        }
    }
    let Some(first) = (0..OPS.len()).find(|&k| g[k] > 0) else { return "Not sold: you carry nothing.".to_owned() };
    let mut values = [0i64; OPS.len()];
    let mut km = [0f64; OPS.len()];
    for k in (0..OPS.len()).filter(|&k| g[k] > 0) {
        let l = Load { op: k, units: g[k] };
        (values[k], km[k]) = buyer.map_or_else(|| (site_value(l), 0.0), |j| sale_value(l, j));
    }
    let value: i64 = values.iter().sum();
    // SAFETY: by contract.
    match unsafe { crate::shopbag::sell(image, inventory, crate::shopbag::PRODUCT_ITEMS[first], g[first]) } {
        Ok(ticket) => {
            e.bag = Some((ticket, BagJob::Sell { asked: g, sold: [0; OPS.len()], values, km, buyer, site, now: first }));
            let place = buyer.map_or_else(|| format!("at {}", OPS[site].name), |j| format!("to the {}", SELL_POINTS[j].name));
            format!("Selling {} {place} for {}.", goods_text(&g), money(value))
        }
        Err(why) => format!("Not sold: {why}"),
    }
}

/// A wanted level after a sale at a buyer, now and then.
///
/// # Safety
/// As `call`.
unsafe fn heat(image: usize, me: [u64; 2], e: &mut Empire, l: Load) -> String {
    if e.heat == 0 {
        return String::new();
    }
    // A small generator of our own (no randomness needed beyond "now and then").
    e.sales_seed ^= e.sales_seed << 13;
    e.sales_seed ^= e.sales_seed >> 17;
    e.sales_seed ^= e.sales_seed << 5;
    let chance = if e.ops[l.op].security { heat_percent() / 2 } else { heat_percent() };
    if e.heat != 2 && e.sales_seed % 100 >= chance {
        return String::new();
    }
    // SAFETY: by contract; the ped's two cells and the level.
    unsafe {
        let before = call(image + GET_WANTED, &[me[0], me[1]])[0] as i32;
        call(image + RAISE_WANTED, &[me[0], me[1], heat_level()]);
        let after = call(image + GET_WANTED, &[me[0], me[1]])[0] as i32;
        tracing::info!("empire heat: wanted level {before} -> {after}");
    }
    " Someone talked: the police are looking.".to_owned()
}

/// The empire's rows named as they stand, and listed only while the gate
/// is open (or an operation is owned).
fn rename_rows(e: &mut Empire) {
    let open = e.gate_open();
    let hide = !open && !e.ops.iter().any(|o| o.owned);
    if e.hidden != Some(hide) {
        e.hidden = Some(hide);
        tracing::info!("empire: rows {} (owns a business of the mod's: {})", if hide { "hidden" } else { "listed" }, crate::business::owns_any());
        menu::set_hidden(if hide { all_keys() } else { Vec::new() });
    }
    let mut names = vec![(SUMMARY, format!("Empire: {}", summary_short(e)))];
    for (i, op) in OPS.iter().enumerate() {
        let s = e.ops[i];
        let row = if s.owned {
            format!("Empire: {}  supplies {}/{}  stock {}/{} ({})", op.name, s.supplies, s.supply_cap(op), s.stock, s.cap(op), money(e.stock_value(i)))
        } else {
            format!("Empire: {} ({}) {}", op.name, op.product, money(op.price()))
        };
        names.push((key(i, 0), row));
        let need = s.supply_cap(op).saturating_sub(s.supplies);
        names.push((
            key(i, 1),
            if !s.owned {
                format!("  {} supplies: buy {} first", op.name, op.name)
            } else if need == 0 {
                format!("  {} supplies: full", op.name)
            } else {
                format!("  {} supplies: fill {need} for {}", op.name, money(i64::from(need) * crate::business::upgrades::supply_cost(op)))
            },
        ));
        for (a, (have, effect)) in [(s.equipment, "faster"), (s.staff, "holds more"), (s.security, "half the inspection risk")].into_iter().enumerate() {
            let a = a + 2;
            names.push((key(i, a), if have { format!("  {} {}: owned", op.name, ACTIONS[a]) } else { format!("  {} {} ({effect}): {}", op.name, ACTIONS[a], money(upgrade_price(i, a))) }));
        }
    }
    if names != e.shown {
        e.shown = names.clone();
        menu::rename(names);
    }
}

fn summary_short(e: &Empire) -> String {
    let owned = e.ops.iter().filter(|s| s.owned).count();
    let value: i64 = (0..OPS.len()).filter(|i| e.ops[*i].owned).map(|i| e.stock_value(i)).sum();
    let owed = if e.owed > 0 { format!(", {} owed", money(e.owed)) } else { String::new() };
    match e.load {
        Some(_) if kinds(&e.goods) > 1 => format!("{owned} operations, stock {}, carrying {}{owed}", money(value), goods_text(&e.goods)),
        Some(l) => format!("{owned} operations, stock {}, carrying {}{owed}", money(value), units(l.op, l.units)),
        None => format!("{owned} operations, stock {}, earned {}{owed}", money(value), money(e.earned)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inspections_are_periodic_and_cannot_repeat_on_reload() {
        let interval = raid_after_hours() * 60;
        let site = 0;
        let start = (1..1000).map(|n| n * interval)
            .find(|&t| inspection_roll(site, (t + interval).div_euclid(interval)) < 15).unwrap();
        let mut state = OpState { owned: true, stock: 100, raid_checked_at: start, ..OpState::default() };
        assert_eq!(inspect_stock(&mut state, site, start, start + interval - 1), 0);
        assert_eq!(inspect_stock(&mut state, site, start, start + interval), 25);
        let mut restored = state;
        assert_eq!(inspect_stock(&mut restored, site, start, start + interval), 0);
        assert_eq!(restored.stock, 75);

        let start = (1..1000).map(|n| n * interval)
            .find(|&t| (15..30).contains(&inspection_roll(site, (t + interval).div_euclid(interval)))).unwrap();
        let mut protected = OpState { owned: true, stock: 100, security: true, raid_checked_at: start, ..OpState::default() };
        let mut unprotected = OpState { security: false, ..protected };
        assert_eq!(inspect_stock(&mut protected, site, start, start + interval), 0);
        assert_eq!(inspect_stock(&mut unprotected, site, start, start + interval), 25);
    }

    #[test]
    fn only_failed_startup_replaces_the_operations_retry_message() {
        assert_eq!(operations_unavailable(false), "Your operations are not ready. Try again in a moment.");
        assert_eq!(operations_unavailable(true), crate::business::STARTUP_FAILURE);
    }

    #[test]
    fn state_lines_round_trip() {
        let mut e = Empire::new();
        e.ops[0] = OpState { owned: true, supplies: 12, stock: 28, progress: 345, equipment: true, staff: false, security: true, full_since: 26_118_000, raid_checked_at: 123 };
        e.ops[3] = OpState { owned: true, ..OpState::default() };
        e.ops[5] = OpState { owned: true, stock: 27, progress: 425, equipment: true, ..OpState::default() };
        e.ops[6] = OpState { owned: true, supplies: 41, staff: true, security: true, ..OpState::default() };
        e.load = Some(Load { op: 6, units: 18 });
        e.last_minute = 26_118_123;
        e.earned = 13_393;
        e.spent = 152_400;
        e.sales = 1;
        e.owed = 777;
        e.island_safe = 960;
        e.island_pending[5] = 1_600;
        e.island_pending[6] = 2_000;
        let before = (e.ops, e.load);
        *STATE.lock().unwrap() = Some(e);
        let lines = save_lines();
        assert!(lines.iter().any(|s| s.starts_with("e op 6 owned 1 supplies 0 stock 27 ")));
        assert!(lines.iter().any(|s| s.starts_with("e op 7 owned 1 supplies 41 stock 0 ")));
        assert!(lines.iter().any(|s| s.starts_with("e load op 7 units 18 ")));
        assert!(lines.iter().any(|s| s == "e island safe 960"));
        assert!(lines.iter().any(|s| s.starts_with("e courier op 7 amount 2000 ")));
        // Unknown lines and names are ignored.
        let mut more = lines.clone();
        more.push("e future thing 1".to_owned());
        more.push("b 4d4a6161 1 15".to_owned());
        more.push("e courier op 0 amount 900".into());
        more.push("e courier op 8 amount 900".into());
        more.push("e courier op 2 amount -50".into());
        more.push("e courier op 7 amount 2000".into());
        more.push("e island safe -1".into());
        restore(&more);
        assert_eq!(save_lines(), lines);
        let mut g = STATE.lock().unwrap();
        let r = g.as_mut().unwrap();
        assert_eq!((r.ops, r.load), before);
        assert_eq!((r.last_minute, r.earned, r.spent, r.sales, r.owed), (26_118_123, 13_393, 152_400, 1, 777));
        assert_eq!(r.island_pending, [0, 0, 0, 0, 0, 1_600, 2_000]);
        assert!(r.deliver_to_island(5, 1_600));
        drop(g);
        let after = save_lines();
        restore(&after);
        let mut g = STATE.lock().unwrap();
        let r = g.as_mut().unwrap();
        assert!(!r.deliver_to_island(5, 1_600));
        assert_eq!(r.island_safe, 2_560);
        assert_eq!(r.island_pending, [0, 0, 0, 0, 0, 0, 2_000]);
        drop(g);

        // A save from the original five operations still addresses the dock
        // as op 5. Neither new property nor the previous load carries over.
        restore(&["e op 5 owned 1 stock 17 # Palmer Fishing Dock".into()]);
        let g = STATE.lock().unwrap();
        let r = g.as_ref().unwrap();
        assert_eq!(r.ops[4].stock, 17);
        assert!(r.ops[4].owned);
        assert!(r.ops[5..].iter().all(|s| *s == OpState::default()));
        assert!(r.load.is_none());
        assert!(r.restored.is_none());
        assert_eq!(r.island_safe, 0);
        assert_eq!(r.island_pending, [0; OPS.len()]);
    }

    #[test]
    fn island_sale_prices_all_seven_sites_once_and_leaves_the_bag_alone() {
        let mut e = Empire::new();
        let site = OpState { owned: true, supplies: 7, progress: 350, equipment: true, staff: true, security: true, ..OpState::default() };
        for (i, s) in e.ops.iter_mut().enumerate() {
            *s = OpState { stock: i as u32 + 2, full_since: 100, ..site };
        }
        e.owed = 75;
        e.island_safe = 200;
        e.load = Some(Load { op: 0, units: 17 });
        e.goods = [17, 0, 0, 0, 0, 6, 0];
        let held = (e.load, e.goods);
        let prices = [43, 122, 349, 584, 1_118, 1_960, 2_240];
        assert_eq!(e.island_prices(), prices);
        assert_eq!(e.sell_for_island(), Ok(6_416));
        assert_eq!(e.ops, [site; OPS.len()]);
        assert_eq!((e.load, e.goods), held);
        assert_eq!((e.earned, e.sales, e.owed, e.island_safe), (6_416, 1, 75, 200));
        assert_eq!(e.island_pending, prices);

        // New production cannot replace or enlarge an order in flight.
        e.ops[0].stock = 1;
        assert!(!e.deliver_to_island(0, 0));
        assert!(!e.deliver_to_island(0, 42));
        assert!(!e.deliver_to_island(OPS.len(), 43));
        assert!(e.deliver_to_island(0, 43));
        assert!(!e.deliver_to_island(0, 43));
        assert!(e.sell_for_island().is_err());
        assert_eq!(e.ops[0].stock, 1);
        for (i, amount) in prices.into_iter().enumerate().skip(1) {
            assert!(e.deliver_to_island(i, amount));
        }
        assert_eq!((e.island_safe, e.earned, e.sales), (6_616, 6_416, 1));
        assert_eq!(e.sell_for_island(), Ok(22));
        assert_eq!(e.island_safe, 6_616);
    }

    #[test]
    fn island_order_never_consumes_unowned_stock_or_a_load_in_progress() {
        let mut e = Empire::new();
        e.ops[1].stock = 2;
        assert!(e.sell_for_island().is_err());
        e.ops[0] = OpState { owned: true, stock: 3, ..OpState::default() };
        e.bag = Some((7, BagJob::Load { op: 0, asked: 3 }));
        assert!(e.sell_for_island().is_err());
        e.bag = None;
        e.job = Some(Job { ticket: 8, what: Pending::Owed { amount: 10 } });
        assert!(e.sell_for_island().is_err());
        e.job = None;
        e.pile_seen[0] = Some(0);
        assert!(e.sell_for_island().is_err());
        e.pile_seen[0] = None;
        assert_eq!(e.sell_for_island(), Ok(65));
        assert_eq!(e.ops[1].stock, 2);
        assert_eq!(e.island_pending, [65, 0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn vault_receipt_deducts_only_once_even_if_another_courier_arrives() {
        let mut e = Empire::new();
        let receipt = vault::Receipt::parse(&["864635288", "80000000000000000000000000000001",
            "80000000000000000000000000000002", "9", "100", "500"]).unwrap();
        e.island_safe = 500;
        e.transfer = Transfer::Pending(receipt.clone());
        e.island_pending[0] = 900;
        assert!(e.settle(daily::Result::Waiting).is_none());
        assert!(e.deliver_to_island(0, 900));
        assert!(e.settle(daily::Result::Credited(300)).is_some());
        assert!(e.settle(daily::Result::Credited(300)).is_none());
        assert_eq!(e.island_safe, 1100);
        e.transfer = Transfer::Pending(receipt.clone());
        assert!(e.settle(daily::Result::Refused).is_some());
        assert!(matches!(e.transfer, Transfer::Idle));
        assert_eq!(e.island_safe, 1100);
        for result in [daily::Result::Uncertain, daily::Result::Credited(501), daily::Result::Credited(0)] {
            e.transfer = Transfer::Pending(receipt.clone());
            assert!(e.settle(result).is_some());
            assert!(matches!(&e.transfer, Transfer::Pending(r) if r.held));
            assert_eq!(e.island_safe, 1100);
        }
        assert!(e.settle(daily::Result::Credited(500)).is_some());
        assert!(e.settle(daily::Result::Credited(500)).is_none());
        assert_eq!(e.island_safe, 600);
    }

    #[test]
    fn island_safe_only_releases_confirmed_credit() {
        let mut e = Empire::new();
        e.island_safe = 800;
        e.island_pending[2] = 680;
        for due in [-1, 0, 801] {
            assert!(e.withdraw_from_island::<()>(due, || panic!("invalid amount reached the bank")).is_none());
        }
        assert_eq!(e.withdraw_from_island::<()>(800, || None), None);
        assert_eq!(e.island_safe, 800);
        assert_eq!(e.withdraw_from_island(800, || Some((300, 900))), Some((300, 900)));
        assert_eq!(e.island_safe, 500);
        assert_eq!(e.island_pending[2], 680);
        assert_eq!(e.withdraw_from_island(500, || Some((500, ()))), Some((500, ())));
        assert_eq!(e.island_safe, 0);
        assert!(e.withdraw_from_island::<()>(500, || panic!("duplicate payment")).is_none());
    }

    #[test]
    fn bag_recovery_stops_after_a_sale_loss_or_timeout() {
        let mut e = Empire::new();
        let load = Load { op: 6, units: 18 };
        e.restored = Some((load, 0));
        assert_eq!(e.restore_candidate(50_000, false), Some(load));
        e.sold_from_bag(5, 9);
        e.sold_from_bag(6, 0);
        assert_eq!(e.restore_candidate(51_000, false), Some(load));
        e.sold_from_bag(6, 18);
        assert_eq!(e.restore_candidate(52_000, false), None);

        e.restored = Some((load, 0));
        assert_eq!(e.restore_candidate(53_000, true), None);
        assert_eq!(e.restore_candidate(54_000, false), None);

        e.restored = Some((load, 0));
        e.bag = Some((1, BagJob::Fetch { load }));
        assert_eq!(e.restore_candidate(60_000, false), None);
        e.bag = None;
        assert_eq!(e.restore_candidate(79_999, false), Some(load));
        assert_eq!(e.restore_candidate(80_000, false), None);
        assert!(e.restored.is_none());
    }

    #[test]
    fn new_operations_keep_distinct_goods_and_catalogue_keys() {
        let items = crate::shopbag::PRODUCT_ITEMS;
        for (i, item) in items.iter().enumerate() {
            assert!(!items[..i].contains(item));
            assert!(crate::shopmoney::BAG_ITEMS.contains(item));
        }
        let mut e = Empire::new();
        for (i, base, item, fill) in [(5, 0xe3e0_0050, 0xb090_43fb, 7_040), (6, 0xe3e0_0060, 0xd298_fd10, 7_040)] {
            let op = &OPS[i];
            assert_eq!(items[i], item);
            assert_eq!(goto_place(&format!("op:{}", i + 1)), Some(op.spot));
            for (a, name) in ACTIONS.iter().enumerate() {
                assert_eq!(ask_key(&format!("{name}:{}", i + 1)), Some(base | a as u32));
                apply(&mut e, i, a, op.supply_cap(), "paid");
            }
            let state = &e.ops[i];
            assert!(state.owned && state.equipment && state.staff && state.security);
            assert_eq!(state.rate(op), op.rate() * 1.5);
            assert_eq!(state.cap(op), 120);
            assert_eq!(i64::from(state.supplies) * op.supply_cost(), fill);
            assert!((op.rate() as f64 * 24.0 * op.unit() as f64 / op.price() as f64 - 0.035).abs() < 0.001);
        }
        assert!(e.ops[..5].iter().all(|s| *s == OpState::default()));
        let mixed: Goods = [0, 0, 0, 0, 0, 2, 1];
        assert_eq!(goods_value(&mixed, None), 630);
        for buyer in 0..SELL_POINTS.len() {
            let west = sale_value(Load { op: 5, units: 2 }, buyer).0;
            let east = sale_value(Load { op: 6, units: 1 }, buyer).0;
            assert_eq!(goods_value(&mixed, Some(buyer)), west + east);
        }
    }

    #[test]
    fn local_sale_only_on_mapped_territories() {
        let mut e = Empire::new();
        for (i, op) in OPS.iter().enumerate() {
            e.ops[i].owned = true;
            e.ops[i].stock = 3;
            let mapped = matches!(op.name, "Sunrise RV Park Trailer" | "Northern Weed Grow" |
                "June Warehouse" | "Farm Fix Lab" | "Palmer Fishing Dock");
            assert_eq!(e.local_sale(i, false).is_ok(), mapped, "{}", op.name);
            if !mapped {
                assert!(e.local_sale(i, true).is_err());
                assert!(e.island_prices()[i] > 0);
            }
            assert_eq!(e.ops[i].stock, 3);
        }
        assert_eq!((e.owed, e.sales, e.earned), (0,0,0));
    }

    #[test]
    fn sunrise_guides_to_bag_then_goods() {
        let p = OPS[0].spot;
        assert!((pickup_hint(0, [-3467.9,-4472.9,3.3], false).unwrap().0 - 24.15).abs() < 0.1);
        assert_eq!(pickup_hint(0, [p[0],p[1],p[2]], true).unwrap().0, 3.5);
        assert!(pickup_hint(0, pile_at(0), true).is_none());
    }

    #[test]
    fn local_stock_requires_current_confirmation() {
        let mut e = Empire::new();
        e.ops[0].stock = 75;
        assert!(e.local_sale(0, false).is_err());
        e.ops[0].owned = true;
        e.ops[1].owned = true;
        e.ops[1].stock = 2;
        assert_eq!(e.local_sale(0,false), Ok(0));
        assert!(e.local_sale(1,true).is_err());
        e.local_sale(0,false).unwrap();
        e.ops[0].stock -= 1;
        assert!(e.local_sale(0,true).is_err());
        e.ops[0].stock += 1;
        let value = (e.stock_value(0)*7+5)/10;
        e.local_sale(0,false).unwrap();
        assert_eq!(e.local_sale(0,true),Ok(value));
        assert!(e.local_sale(0,true).is_err());
        assert_eq!((e.owed,e.earned,e.sales,e.ops[0].stock,e.ops[1].stock),(value,value,1,0,2));
    }

    #[test]
    fn a_short_sale_keeps_the_rest_owed_and_nothing_is_lost() {
        let mut e = Empire::new();
        let load = Load { op: 0, units: 24 };
        e.load = Some(load);
        let value = site_value(load);
        // Half came in (an account at its limit): sold, the rest owed.
        let half = crate::shopmoney::Outcome { ask: Ask::Income(value as u32), state: Some(5), code: 0, before: 1_000, after: 1_000 + value / 2 };
        // SAFETY: a sale back at an operation calls no native (no heat).
        unsafe { finish(0, [0, 0], &mut e, Pending::Sell { sold: [24, 0, 0, 0, 0, 0, 0], paid: [value, 0, 0, 0, 0, 0, 0], value, buyer: None, site: 0, km: [0.0; OPS.len()] }, &half, 0) };
        assert_eq!((e.owed, e.earned, e.sales), (value - value / 2, value, 1));
        // Nothing came in: the items already left the bag (shopbag), so the
        // sale stands and the whole value is owed; nothing is lost.
        let none = crate::shopmoney::Outcome { ask: Ask::Income(value as u32), state: Some(5), code: 0, before: 1_000, after: 1_000 };
        let before = e.owed;
        // SAFETY: as above.
        unsafe { finish(0, [0, 0], &mut e, Pending::Sell { sold: [24, 0, 0, 0, 0, 0, 0], paid: [value, 0, 0, 0, 0, 0, 0], value, buyer: None, site: 0, km: [0.0; OPS.len()] }, &none, 0) };
        assert_eq!((e.owed - before, e.sales), (value, 2));
        // The owed money paid in later, in part.
        let owed = e.owed;
        let part = crate::shopmoney::Outcome { ask: Ask::Income(owed as u32), state: Some(5), code: 0, before: 0, after: owed - 100 };
        // SAFETY: as above.
        unsafe { finish(0, [0, 0], &mut e, Pending::Owed { amount: owed }, &part, 0) };
        assert_eq!(e.owed, 100);
    }

    #[test]
    fn two_products_are_named_and_valued_together() {
        let g: Goods = [3, 0, 0, 0, 1, 0, 0];
        assert_eq!(kinds(&g), 2);
        assert_eq!(goods_text(&g), "3 pills and 1 kilo of cocaine");
        assert_eq!(goods_text(&[1, 2, 0, 3, 0, 0, 0]), "1 pill, 2 bags of weed and 3 bags of ecstasy");
        // Each product keeps its own operation's distance bonus: 3 pills at
        // the Pawn Stash fetched $1,004 alone (run 524).
        assert_eq!(goods_value(&g, Some(5)), 108 + sale_value(Load { op: 4, units: 1 }, 5).0);
        // Back at an operation: 60 % each (1 kilo alone was $798, run 526).
        assert_eq!(goods_value(&g, None), 49 + 140);
    }

    #[test]
    fn sale_values_follow_configured_prices() {
        assert_eq!(sale_value(Load { op: 4, units: 100 }, 5).0, 31_148);
        assert_eq!(site_value(Load { op: 0, units: 24 }), 389);
    }
}

/// One operation as the phone app shows it (shopphone.rs).
pub(crate) struct OpView {
    pub(crate) key: u32,
    pub(crate) owned: bool,
    pub(crate) supplies: u32,
    pub(crate) supply_cap: u32,
    pub(crate) stock: u32,
    pub(crate) cap: u32,
    pub(crate) value: i64,
    pub(crate) rate: f32,
    /// Per action 1..4 (supplies, equipment, staff, security): its key, its
    /// price now (None: nothing to buy), whether it is done (bought, full).
    pub(crate) actions: Vec<(u32, &'static str, Option<i64>, bool)>,
}

/// The empire as the phone app shows it.
pub(crate) struct View {
    pub(crate) summary: u32,
    pub(crate) gate_open: bool,
    pub(crate) owned: usize,
    pub(crate) value: i64,
    /// What is carried: "16 pills from Sunrise RV Park Trailer", or every
    /// product ("3 pills and 1 kilo of cocaine").
    pub(crate) load: Option<String>,
    pub(crate) owed: i64,
    pub(crate) earned: i64,
    pub(crate) ops: Vec<OpView>,
}

/// Whether operation `i` is owned (None while the state is busy), for the
/// upgrades' rows (business::upgrades).
pub(crate) fn owns_op(i: usize) -> Option<bool> {
    let guard = STATE.try_lock().ok()?;
    Some(crate::modsave::ready() && guard.as_ref().is_some_and(|e| e.ops.get(i).is_some_and(|s| s.owned)))
}

/// The empire's numbers for the phone app; None while the state is busy.
pub(crate) fn phone_view() -> Option<View> {
    if OFF.load(Ordering::Relaxed) {
        return None;
    }
    let guard = STATE.try_lock().ok()?;
    let e = guard.as_ref()?;
    let ops = OPS
        .iter()
        .enumerate()
        .map(|(i, op)| {
            let s = e.ops[i];
            let need = s.supply_cap(op).saturating_sub(s.supplies);
            let mut actions = vec![(key(i, 1), "Fill supplies", (s.owned && need > 0).then(|| i64::from(need) * crate::business::upgrades::supply_cost(op)), s.owned && need == 0)];
            for (a, (have, what)) in [(s.equipment, "Equipment"), (s.staff, "Staff"), (s.security, "Security")].into_iter().enumerate() {
                let a = a + 2;
                actions.push((key(i, a), what, (s.owned && !have).then(|| upgrade_price(i, a)), have));
            }
            if crate::shoprooms::has_local_gang(i) {
                let confirm = e.quoted(i);
                let payout = e.local_price(i);
                actions.push((key(i, if confirm { 6 } else { 5 }), if confirm { "Confirm sale" } else { "Sell locally (-30%)" }, (payout > 0).then_some(payout), false));
            }
            OpView {
                key: key(i, 0),
                owned: s.owned,
                supplies: s.supplies,
                supply_cap: s.supply_cap(op),
                stock: s.stock,
                cap: s.cap(op),
                value: e.stock_value(i),
                rate: s.rate(op),
                actions,
            }
        })
        .collect();
    Some(View {
        summary: SUMMARY,
        gate_open: e.gate_open(),
        owned: e.ops.iter().filter(|s| s.owned).count(),
        value: (0..OPS.len()).filter(|i| e.ops[*i].owned).map(|i| e.stock_value(i)).sum(),
        load: e.load.map(|l| if kinds(&e.goods) > 1 { goods_text(&e.goods) } else { format!("{} from {}", units(l.op, l.units), OPS[l.op].name) }),
        owed: e.owed,
        earned: e.earned,
        ops,
    })
}
