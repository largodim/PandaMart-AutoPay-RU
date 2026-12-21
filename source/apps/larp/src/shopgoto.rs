//! Houses and garages in the world (house-entry work, 2026-12-10): test
//! switches only, nothing runs without one. Called on every call of the
//! shop's PLAYER_PED_ID hook (a script thread, inside a native call).
//!
//! - `LARP_SHOP_WHERE=1`: once a second, the player's place, heading and
//!   interior (GET_ENTITY_COORDS 0x3c09d00, GET_ENTITY_HEADING 0x3c09ed0,
//!   GET_INTERIOR_FROM_ENTITY 0x3e85e00).
//! - `LARP_SHOP_GOTO=<to>@<s>|...`: the player is put at `<to>` that many
//!   seconds after the hook's first call. `<to>` is `x,y,z[,heading]`,
//!   `at:<name>` (a garage's map point, the table below) or `in:<name>`
//!   (inside the interior the survey found nearest that point). Through
//!   SET_ENTITY_COORDS 0x3c13760 (cells: entity 2, place 2, three axis
//!   flags, clear-area flag, a float [D: handler 0x143c13760]; the same
//!   layout as CptnTrainer's teleport, AGPL-3.0, whose sequence of asking
//!   for the spot's collision first is followed here). With `LARP_CAPTURE`
//!   a frame is asked for 4 s and 10 s after each move.
//! - `LARP_SHOP_SHOTS=<s>,...`: frames asked for at those seconds.
//! - `LARP_SHOP_SURVEY=<s>`: GET_INTERIOR_AT_COORDS 0x3e85d40 on a grid
//!   around each garage's map point; each interior found is logged with its
//!   place and name hash (GET_INTERIOR_LOCATION_AND_NAMEHASH 0x3e85eb0).
//! - `LARP_SHOP_HOMES=<s>`: the second property collection (item 0xf773fc77
//!   under the inventory's top item), the categories of every item of the
//!   item database, and the names of every item in the property category
//!   and in the categories of that collection's items.
//! - `LARP_SHOP_BLIPS=<s>,...`: every blip of the title's blip pool: id,
//!   sprite, label (and its text), its place source.
//! - `LARP_SHOP_DOORS=<s>,...`: the title's table of doors by hash
//!   (FUN_140686700's map), each door's first 0x100 bytes to a file in
//!   `LARP_SHOP_DUMP` (else the log folder's TMP).
//!
//! The garages' map points are CptnTrainer's map data (CC BY 4.0, upstream
//! GTAVIMap); the item keys beside them are ours, matched by name (run 89).

use crate::modaddr::Addr;
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

use crate::shop::{Item, call, children, get_item};

const GET_ENTITY_COORDS: Addr = Addr(0x3c0_9d00);
const GET_ENTITY_HEADING: Addr = Addr(0x3c0_9ed0);
const SET_ENTITY_COORDS: Addr = Addr(0x3c1_3760);
const SET_ENTITY_HEADING: Addr = Addr(0x3c1_3b80);
const GET_INTERIOR_FROM_ENTITY: Addr = Addr(0x3e8_5e00);
const GET_INTERIOR_AT_COORDS: Addr = Addr(0x3e8_5d40);
const INTERIOR_LOCATION: Addr = Addr(0x3e8_5eb0);
const IS_VALID_INTERIOR: Addr = Addr(0x3e8_c660);
const IS_INTERIOR_READY: Addr = Addr(0x3e8_bdf0);
const REQUEST_COLLISION_AT_COORD: Addr = Addr(0x446_9e80);
const INVENTORY_ID_FROM_PED: Addr = Addr(0x3e8_a2d0);
const GUID_FROM_ITEMID: Addr = Addr(0x3e8_a200);
const ITEM_INFO: Addr = Addr(0x3e8_cf10);
const COUNT_WITH_ITEMID: Addr = Addr(0x3e8_a820);
const COSTS_COUNT: Addr = Addr(0x3e8_d040);
/// UNLOCK natives (item key, 0): bit 8, unlocked, visible.
const UNLOCK_BIT8: Addr = Addr(0x44c_b810);
const UNLOCKED: Addr = Addr(0x44c_b870);
const VISIBLE: Addr = Addr(0x44c_b930);
/// The blip pool's pointer [D: FUN_140c1c150]: +0 base, +8 stride u32,
/// +0xc capacity, +0x10 count, +0x28 flags (u32 per slot), +0x30 mask.
const BLIP_POOL: Addr = Addr(0x7bc_6828);
/// The door table [D: FUN_140686700]: u32 group count, then at +8 the
/// groups (0x110 bytes: 16 control bytes, 16 slots of key u64 + value u64).
const DOOR_TABLE: Addr = Addr(0x7c2_2880);
/// The item database's pointer: +0x18 items (0x40 bytes, key at +0),
/// +0x20 count u16.
const ITEM_DB: Addr = Addr(0xabb_9aa8);
/// The inventory's top item and the property collections under it.
const TOP_ITEM: u32 = 0x48c5_8e62;
const TOP_SLOT: u32 = 0xa121_2100;
const COLLECTION_SLOT: u32 = 0x7802_a00f;
const PROPERTIES: u32 = 0xbad2_e902;
const SECOND: u32 = 0xf773_fc77;
const PROPERTY_CATEGORY: u32 = 0xa7bc_e98f;

/// A garage's map point (CptnTrainer's map data, CC BY 4.0) and our key
/// for it (0 when its name matched none of the 30).
struct Point {
    name: &'static str,
    key: u32,
    at: [f32; 3],
}

static POINTS: [Point; 41] = [
    Point { name: "Persistence Road Garage", key: 0, at: [-1709.16, 2633.99, 14.01] },
    Point { name: "7th Avenue Garage", key: 0xd113_02f8, at: [-1406.87, -698.48, 3.71] },
    Point { name: "Atlantic Court Garage", key: 0x2579_7657, at: [1825.42, 1020.52, 4.0] },
    Point { name: "Mitchel Auto Center", key: 0x3ce7_6600, at: [-5449.5, 3593.83, 68.48] },
    Point { name: "McClane Garage", key: 0x54b8_0379, at: [-2349.46, -3426.35, 9.65] },
    Point { name: "Store n' Bolt", key: 0x4b6d_c92f, at: [-2919.57, 4216.14, 24.3] },
    Point { name: "Wyatt Motors", key: 0x7223_969a, at: [-2681.13, 4032.7, 25.13] },
    Point { name: "Vela Rota Drive Garage", key: 0x4035_403b, at: [-6836.04, 16.82, 9.45] },
    Point { name: "Bonita Court Garage", key: 0x1d29_20c4, at: [1510.8, 2053.22, 5.94] },
    Point { name: "Domestic Timbers", key: 0xba1c_a319, at: [-1820.44, 442.46, 3.66] },
    Point { name: "Scuttlebutt Drive Garage", key: 0x5f52_94a6, at: [-2326.72, -5702.18, 4.37] },
    Point { name: "Paradise Garage", key: 0x3a65_e599, at: [-3988.59, -3005.88, 5.15] },
    Point { name: "Caledonia Boulevard Garage", key: 0xa5e2_22d4, at: [-670.73, 1385.55, 3.73] },
    Point { name: "Thompson Court Garage", key: 0x7225_4fb4, at: [1655.13, 443.26, 3.57] },
    Point { name: "Shore Court Garage", key: 0x8239_8b06, at: [1951.15, 862.26, 4.71] },
    Point { name: "Del Rio Boulevard Garage", key: 0x03a8_c82a, at: [-978.27, 1382.35, 5.05] },
    Point { name: "Diablo Roofing", key: 0, at: [-1364.96, -378.16, 4.17] },
    Point { name: "Southside Storage", key: 0x6a1e_2fa5, at: [-1410.8, -1281.43, 3.39] },
    Point { name: "NE 15th Street Garage", key: 0xbb1c_2bf6, at: [-343.35, 1709.15, 3.92] },
    Point { name: "Port Gellhorn Station Garage", key: 0x6b73_f22b, at: [-6626.43, 3654.51, 5.42] },
    Point { name: "Pegassi Residences Garage", key: 0, at: [-2.88, -1002.5, 5.33] },
    // The game's own blips with sprite 0x9386a142 (run 91: their labels'
    // texts), the homes, and the real-estate office (sprite 0xa611938c).
    Point { name: "Y Hotel", key: 0, at: [1960.50, 1571.36, 5.48] },
    Point { name: "Jason's Keys House", key: 0, at: [-2350.01, -5536.57, 7.11] },
    Point { name: "Port Gellhorn Motel", key: 0, at: [-5362.77, 3483.06, 67.30] },
    Point { name: "Bayside Apartment", key: 0, at: [-466.60, 1231.90, 3.80] },
    Point { name: "Pegassi Residences", key: 0, at: [-28.60, -939.30, 9.70] },
    Point { name: "South Leonida Real Estate", key: 0, at: [-2592.13, -3177.12, 9.65] },
    // The top of Pegassi Residences (CptnTrainer's map data: "Penthouse
    // Gym", "Pool - Pegassi Residences").
    Point { name: "Pegassi Penthouse Gym", key: 0, at: [-4.3, -964.21, 185.04] },
    Point { name: "Pegassi Residences Pool", key: 0, at: [2.57, -937.51, 189.5] },
    // Places people live, from CptnTrainer's marker data [C] (CC BY 4.0):
    // candidates for the mod-made homes (house-entry work, 2026-12-11).
    Point { name: "Manatee Motel", key: 0, at: [-3016.67, -4114.43, 3.0] },
    Point { name: "La Cascara Motel", key: 0, at: [-6864.4, 3957.67, 7.1] },
    Point { name: "Watson Bay Safehouse", key: 0, at: [-4576.41, -2931.78, 8.0] },
    Point { name: "Parlor Apartments", key: 0, at: [-1339.7, 702.4, 4.0] },
    Point { name: "Dunk's Trailer", key: 0, at: [-6432.27, 3698.99, 9.0] },
    Point { name: "Donnie's Trailer", key: 0, at: [-2675.45, -6052.9, 3.24] },
    Point { name: "Haunted Marbelle Hotel", key: 0, at: [-652.35, 662.79, 11.04] },
    Point { name: "Beach Rose Apartments", key: 0, at: [1327.4, 742.15, 10.12] },
    Point { name: "Vice Seven Condominiums", key: 0, at: [-1018.18, -996.15, 36.83] },
    Point { name: "Aichi Condominiums", key: 0, at: [1456.6, 2651.8, 23.94] },
    Point { name: "La Perle Trap House", key: 0, at: [-789.09, 1708.66, 5.5] },
    Point { name: "Southside Trap House", key: 0, at: [-1719.91, -2156.68, 7.54] },
];

#[cfg(target_os = "linux")]
use larp_loader::win::{GetCurrentProcess, ReadProcessMemory};
#[cfg(windows)]
unsafe extern "system" {
    fn GetCurrentProcess() -> isize;
    fn ReadProcessMemory(process: isize, at: usize, to: *mut u8, len: usize, read: *mut usize) -> i32;
}

/// `len` bytes at `at`, or none if any cannot be read.
fn read(at: usize, len: usize) -> Option<Vec<u8>> {
    if at < 0x1_0000 || at >> 47 != 0 || len == 0 || len > 0x10_0000 {
        return None;
    }
    let mut to = vec![0u8; len];
    let mut got = 0usize;
    // SAFETY: writes at most `len` bytes into `to`; fails, not faults, on
    // memory that cannot be read.
    let ok = unsafe { ReadProcessMemory(GetCurrentProcess(), at, to.as_mut_ptr(), len, &mut got) };
    (ok != 0 && got == len).then_some(to)
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    b.get(at..at + 4).map_or(0, |c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
}

fn u64_at(b: &[u8], at: usize) -> u64 {
    b.get(at..at + 8).map_or(0, |c| u64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]]))
}

fn f32_at(b: &[u8], at: usize) -> f32 {
    f32::from_bits(u32_at(b, at))
}

fn hex(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len() * 2 + b.len() / 8);
    for (i, x) in b.iter().enumerate() {
        if i != 0 && i % 8 == 0 {
            s.push(' ');
        }
        s.push_str(&format!("{x:02x}"));
    }
    s
}

/// A place as natives take it: x and y in the first cell, z in the second.
fn place(v: [f32; 3]) -> [u64; 2] {
    [u64::from(v[0].to_bits()) | u64::from(v[1].to_bits()) << 32, u64::from(v[2].to_bits())]
}

/// A place as natives give it (GET_ENTITY_COORDS, run 4).
fn unplace(r: &[u64]) -> [f32; 3] {
    [f32::from_bits(r[0] as u32), f32::from_bits((r[0] >> 32) as u32), f32::from_bits(r[1] as u32)]
}

fn switch(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.trim().is_empty())
}

/// A moment: seconds after the hook's first call, or with a `w` first
/// (`w45`) after the world began (as the input script's `w<s>s` steps), as
/// ms with bit 63 set.
pub(crate) fn moment(t: &str) -> Option<u64> {
    let t = t.trim();
    match t.strip_prefix('w') {
        Some(w) => Some((w.parse::<f64>().ok()? * 1000.0) as u64 | 1 << 63),
        None => Some((t.parse::<f64>().ok()? * 1000.0) as u64),
    }
}

/// Whether moment `at` ([`moment`]) has come, `now` ms after the hook's first call.
pub(crate) fn due(at: u64, now: u64) -> bool {
    if at >> 63 == 1 {
        larp_hle::settings::shop::world_ms().is_some_and(|w| w >= at & !(1 << 63))
    } else {
        now >= at
    }
}

/// Moments in a comma list.
fn times(name: &str) -> Vec<u64> {
    switch(name).map_or_else(Vec::new, |v| v.split(',').filter_map(moment).collect())
}

static STARTED: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
static BUSY: AtomicBool = AtomicBool::new(false);
static OFF: AtomicBool = AtomicBool::new(false);
static NEXT_MS: AtomicU64 = AtomicU64::new(0);

/// One move asked for: where (as written) and when.
struct Goto {
    to: String,
    at_ms: u64,
    done: bool,
}

#[derive(Default)]
struct State {
    image: usize,
    handler: usize,
    where_on: bool,
    where_next: u64,
    gotos: Vec<Goto>,
    /// Frames to ask for (ms), each once.
    shots: Vec<u64>,
    survey_at: Option<u64>,
    survey_next: usize,
    /// `LARP_SHOP_SCOUT=1`: after the survey, the player is put at each
    /// interior it found (its own place, 1 m up), one every
    /// `LARP_SHOP_SCOUT_EVERY` s (9), `LARP_SHOP_SCOUT_PER` per point (2),
    /// with a frame 7 s after each.
    scout: Option<Vec<(usize, i32, [f32; 3])>>,
    scout_next: usize,
    scout_due: u64,
    /// Per point: the interior found and the grid points that hit it.
    found: Vec<Vec<(i32, Vec<[f32; 3]>)>>,
    homes_at: Option<u64>,
    /// `LARP_SHOP_HOMEBUY=<s>`: then, the first home of the 11 this save's
    /// second collection lacks is asked of the shop (a test).
    homebuy_at: Option<u64>,
    homes: Homes,
    blips_at: Vec<u64>,
    doors_at: Vec<u64>,
    names_ok: Option<bool>,
}

#[derive(Default)]
struct Homes {
    step: u32,
    inventory: u32,
    /// Item table scan: next index, categories seen (count, first keys).
    cursor: usize,
    categories: HashMap<u32, (u32, Vec<u32>)>,
    /// Categories whose items are named.
    wanted: Vec<u32>,
    /// Items to name, and the next one.
    names: Vec<(u32, u32)>,
    named: usize,
    owned_second: Vec<u32>,
    owned_props: Vec<u32>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

/// On every call of the shop's hook: the switches' work when due.
pub(crate) fn tick(image: usize, handler: usize) {
    if OFF.load(Ordering::Relaxed) || image == 0 || handler == 0 {
        return;
    }
    let now = STARTED.get_or_init(Instant::now).elapsed().as_millis() as u64;
    if now < NEXT_MS.load(Ordering::Relaxed) || BUSY.swap(true, Ordering::Acquire) {
        return;
    }
    NEXT_MS.store(now + 100, Ordering::Relaxed);
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        let s = State {
            image,
            handler,
            where_on: switch("LARP_SHOP_WHERE").as_deref() == Some("1"),
            gotos: switch("LARP_SHOP_GOTO")
                .map(|v| {
                    v.split('|')
                        .filter_map(|g| {
                            let (to, at) = g.trim().rsplit_once('@')?;
                            Some(Goto { to: to.trim().to_owned(), at_ms: moment(at)?, done: false })
                        })
                        .collect()
                })
                .unwrap_or_default(),
            shots: times("LARP_SHOP_SHOTS"),
            survey_at: times("LARP_SHOP_SURVEY").first().copied(),
            homes_at: times("LARP_SHOP_HOMES").first().copied(),
            homebuy_at: times("LARP_SHOP_HOMEBUY").first().copied(),
            blips_at: times("LARP_SHOP_BLIPS"),
            doors_at: times("LARP_SHOP_DOORS"),
            ..State::default()
        };
        let any = s.where_on || !s.gotos.is_empty() || !s.shots.is_empty() || s.survey_at.is_some() || s.homes_at.is_some() || !s.blips_at.is_empty() || !s.doors_at.is_empty();
        if !any {
            OFF.store(true, Ordering::Relaxed);
            drop(guard);
            BUSY.store(false, Ordering::Release);
            return;
        }
        tracing::info!(
            "shop goto: on: where {}, {} moves, {} shots, survey {:?}, homes {:?}, blips {:?}, doors {:?} (ms after the hook's first call)",
            s.where_on,
            s.gotos.len(),
            s.shots.len(),
            s.survey_at,
            s.homes_at,
            s.blips_at,
            s.doors_at
        );
        *guard = Some(s);
    }
    if let Some(s) = guard.as_mut() {
        // SAFETY: on the hook's script thread inside a native call; the
        // natives are this build's (shop.rs checks nothing more; shopnames
        // checks the build before any of its direct calls).
        unsafe { step(s, now) };
    }
    drop(guard);
    BUSY.store(false, Ordering::Release);
}

/// The player's two cells, or none before the world.
///
/// # Safety
/// As `call`.
unsafe fn player(s: &State) -> Option<[u64; 2]> {
    // SAFETY: by contract; PLAYER_PED_ID's own handler.
    let me = unsafe { call(s.handler, &[]) };
    (me[0] != 0 || me[1] != 0).then_some([me[0], me[1]])
}

/// Asks the capture for a frame (a file `now` in `LARP_CAPTURE`).
fn shot(why: &str) {
    if let Some(dir) = switch("LARP_CAPTURE") {
        let _ = std::fs::write(std::path::Path::new(&dir).join("now"), b"");
        tracing::info!("shop goto: frame asked for ({why})");
    }
}

/// # Safety
/// As `call`.
unsafe fn step(s: &mut State, now: u64) {
    // SAFETY: by contract, throughout.
    unsafe {
        let Some(me) = player(s) else { return };
        if s.where_on && now >= s.where_next {
            s.where_next = now + 1000;
            let at = unplace(&call(s.image + GET_ENTITY_COORDS, &[me[0], me[1], 1]));
            let heading = f32::from_bits(call(s.image + GET_ENTITY_HEADING, &[me[0], me[1]])[0] as u32);
            let interior = call(s.image + GET_INTERIOR_FROM_ENTITY, &[me[0], me[1]])[0] as i32;
            let ready = if interior != 0 { call(s.image + IS_INTERIOR_READY, &[interior as u32 as u64])[0] & 0xff } else { 0 };
            tracing::info!("shop where: {:.0} s ({:.2} {:.2} {:.2}) heading {heading:.0} interior {interior:#x} ready {ready}", now as f64 / 1000.0, at[0], at[1], at[2]);
        }
        let mut shots = Vec::new();
        s.shots.retain(|&t| {
            if due(t, now) {
                shots.push(t);
                false
            } else {
                true
            }
        });
        for t in shots {
            shot(&format!("LARP_SHOP_SHOTS {}{} s", if t >> 63 == 1 { "w" } else { "" }, (t & !(1 << 63)) / 1000));
        }
        let ready: Vec<usize> = (0..s.gotos.len()).filter(|&i| !s.gotos[i].done && due(s.gotos[i].at_ms, now)).collect();
        for i in ready {
            s.gotos[i].done = true;
            let to = s.gotos[i].to.clone();
            goto(s, me, &to, now);
        }
        if s.survey_at.is_some_and(|t| now >= t) && s.survey_next >= POINTS.len() && s.scout.is_none() && switch("LARP_SHOP_SCOUT").as_deref() == Some("1") {
            let per = switch("LARP_SHOP_SCOUT_PER").and_then(|v| v.parse().ok()).unwrap_or(2usize);
            let mut list = Vec::new();
            let skip: Vec<usize> = switch("LARP_SHOP_SCOUT_SKIP").map_or_else(Vec::new, |v| v.split(',').filter_map(|t| t.trim().parse().ok()).collect());
            for (i, hits) in s.found.iter().enumerate().filter(|(i, _)| !skip.contains(i)) {
                let mut by: Vec<&(i32, Vec<[f32; 3]>)> = hits.iter().filter(|h| h.1.len() >= 15).collect();
                by.sort_by_key(|h| std::cmp::Reverse(h.1.len()));
                for (id, _) in by.into_iter().take(per) {
                    let mut pos = [0u64; 8];
                    let mut hash = [0u64; 4];
                    call(s.image + INTERIOR_LOCATION, &[*id as u32 as u64, pos.as_mut_ptr() as u64, hash.as_mut_ptr() as u64]);
                    let l = unplace(&pos);
                    list.push((i, *id, [l[0], l[1], l[2] + 1.0]));
                }
            }
            tracing::info!("shop scout: {} interiors to visit", list.len());
            s.scout = Some(list);
            s.scout_due = now;
        }
        if let Some(list) = s.scout.as_ref() {
            if s.scout_next < list.len() && now >= s.scout_due {
                let (i, id, at) = list[s.scout_next];
                let every = switch("LARP_SHOP_SCOUT_EVERY").and_then(|v| v.parse::<u64>().ok()).unwrap_or(9);
                s.scout_next += 1;
                s.scout_due = now + every * 1000;
                let to = format!("{},{},{}", at[0], at[1], at[2]);
                tracing::info!("shop scout: #{} {} interior {id:#x} at ({:.2} {:.2} {:.2})", s.scout_next, POINTS[i].name, at[0], at[1], at[2]);
                goto(s, me, &to, now);
                // One frame 7 s after (goto asked for 4 s and 10 s).
                s.shots.retain(|&t| t != now + 4000 && t != now + 10_000);
                if switch("LARP_CAPTURE").is_some() {
                    s.shots.push(now + 7000);
                }
            }
        }
        if s.survey_at.is_some_and(|t| now >= t) && s.survey_next < POINTS.len() {
            // LARP_SHOP_SURVEY_FROM=<n>: the points from that index on only.
            let from = switch("LARP_SHOP_SURVEY_FROM").and_then(|v| v.parse().ok()).unwrap_or(0usize);
            if s.survey_next >= from {
                survey(s, s.survey_next);
            }
            s.survey_next += 1;
        }
        if s.homebuy_at.is_some_and(|t| now >= t) && s.homes.step >= 1 {
            s.homebuy_at = None;
            let missing: Vec<u32> = crate::shop::HOMES.iter().copied().filter(|k| !s.homes.owned_second.contains(k)).collect();
            tracing::info!("shop homes: the second collection lacks {} of the 11 homes: {missing:08x?}", missing.len());
            if let Some(&key) = missing.first() {
                if std::env::var("LARP_SHOP_FREE").as_deref() == Ok("1") {
                    larp_hle::settings::shop::set_free(true);
                }
                tracing::info!("shop homes: asking the shop for home {key:08x}");
                larp_hle::settings::shop::ask(key);
            }
        }
        if s.homes_at.is_some_and(|t| now >= t) {
            homes(s, me);
        }
        if let Some(p) = s.blips_at.iter().position(|&t| due(t, now)) {
            s.blips_at.remove(p);
            blips(s, now);
        }
        if let Some(p) = s.doors_at.iter().position(|&t| now >= t) {
            s.doors_at.remove(p);
            doors(s, now);
        }
    }
}

/// Where `to` names: a place, a garage's map point, or inside the interior
/// the survey found nearest it.
fn target(s: &State, to: &str) -> Result<([f32; 3], Option<f32>), String> {
    // A whole name first, else the first that starts with it.
    let find = |name: &str| {
        let name = name.to_ascii_lowercase();
        POINTS
            .iter()
            .position(|p| p.name.to_ascii_lowercase() == name)
            .or_else(|| POINTS.iter().position(|p| p.name.to_ascii_lowercase().starts_with(&name)))
            .ok_or_else(|| format!("no point named {name}"))
    };
    // inside:<name>: a way of shopentry.rs WAYS, at its place inside.
    if let Some(name) = to.strip_prefix("inside:") {
        let name = name.to_ascii_lowercase();
        let w = crate::shopentry::WAYS.iter().find(|w| w.name.to_ascii_lowercase().starts_with(&name)).ok_or_else(|| format!("no way named {name}"))?;
        let d = w.inside();
        return Ok(([d[0], d[1], d[2]], Some(d[3])));
    }
    // door:<name>: a way of shopentry.rs WAYS, at its door.
    if let Some(name) = to.strip_prefix("door:") {
        let name = name.to_ascii_lowercase();
        let w = crate::shopentry::WAYS.iter().find(|w| w.name.to_ascii_lowercase().starts_with(&name)).ok_or_else(|| format!("no way named {name}"))?;
        let d = w.door();
        return Ok(([d[0], d[1], d[2]], Some(d[3])));
    }
    // biz:<name>: a business of business.rs, at its collection spot.
    if let Some(name) = to.strip_prefix("biz:") {
        let b = crate::business::named(name).ok_or_else(|| format!("no business named {name}"))?;
        return Ok(([b.spot[0], b.spot[1], b.spot[2] + 0.5], (b.spot[3] != 0.0).then_some(b.spot[3])));
    }
    if let Some(name) = to.strip_prefix("at:") {
        let p = &POINTS[find(name)?];
        return Ok(([p.at[0], p.at[1], p.at[2] + 0.5], None));
    }
    if let Some(name) = to.strip_prefix("in:") {
        let i = find(name)?;
        let hits = s.found.get(i).ok_or("the survey has not reached that point")?;
        // The interior with the most grid hits; the hits on its lowest
        // level, their middle.
        let (_, points) = hits.iter().max_by_key(|h| h.1.len()).ok_or("the survey found no interior there")?;
        let low = points.iter().map(|p| p[2]).fold(f32::INFINITY, f32::min);
        let level: Vec<&[f32; 3]> = points.iter().filter(|p| p[2] <= low + 0.01).collect();
        let n = level.len() as f32;
        let x = level.iter().map(|p| p[0]).sum::<f32>() / n;
        let y = level.iter().map(|p| p[1]).sum::<f32>() / n;
        return Ok(([x, y, low + 0.3], None));
    }
    let v: Vec<f32> = to.split(',').filter_map(|t| t.trim().parse().ok()).collect();
    match v.len() {
        3 => Ok(([v[0], v[1], v[2]], None)),
        4 => Ok(([v[0], v[1], v[2]], Some(v[3]))),
        _ => Err(format!("`{to}` is no place (x,y,z[,heading], at:<garage>, in:<garage>)")),
    }
}

/// Puts the player at `to`.
///
/// # Safety
/// As `call`.
unsafe fn goto(s: &mut State, me: [u64; 2], to: &str, now: u64) {
    let (at, heading) = match target(s, to) {
        Ok(t) => t,
        Err(e) => {
            tracing::warn!("shop goto: {to}: {e}");
            return;
        }
    };
    // SAFETY: by contract, throughout.
    unsafe {
        let from = unplace(&call(s.image + GET_ENTITY_COORDS, &[me[0], me[1], 1]));
        let p = place(at);
        let here = call(s.image + GET_INTERIOR_AT_COORDS, &[p[0], p[1]])[0] as i32;
        call(s.image + REQUEST_COLLISION_AT_COORD, &[p[0], p[1]]);
        // The three axis flags off, the area not cleared (a garage's
        // parked cars stay), the last float 0.
        call(s.image + SET_ENTITY_COORDS, &[me[0], me[1], p[0], p[1], 0, 0, 0, 0, 0]);
        if let Some(h) = heading {
            call(s.image + SET_ENTITY_HEADING, &[me[0], me[1], u64::from(h.to_bits())]);
        }
        let after = unplace(&call(s.image + GET_ENTITY_COORDS, &[me[0], me[1], 1]));
        tracing::info!(
            "shop goto: {:.0} s: {to}: ({:.2} {:.2} {:.2}) -> ({:.2} {:.2} {:.2}); now at ({:.2} {:.2} {:.2}); interior at the place {here:#x}",
            now as f64 / 1000.0,
            from[0],
            from[1],
            from[2],
            at[0],
            at[1],
            at[2],
            after[0],
            after[1],
            after[2]
        );
    }
    if switch("LARP_CAPTURE").is_some() {
        s.shots.push(now + 4000);
        s.shots.push(now + 10_000);
    }
}

/// The interiors on a grid around garage point `i`.
///
/// # Safety
/// As `call`.
unsafe fn survey(s: &mut State, i: usize) {
    let p = &POINTS[i];
    let mut hits: Vec<(i32, Vec<[f32; 3]>)> = Vec::new();
    // SAFETY: by contract, throughout.
    unsafe {
        let dzs: Vec<f32> = switch("LARP_SHOP_SURVEY_DZ").map_or_else(|| vec![0.5, 2.0, 4.0], |v| v.split(',').filter_map(|t| t.trim().parse().ok()).collect());
        for dz in dzs {
            for gx in -8..=8 {
                for gy in -8..=8 {
                    let at = [p.at[0] + gx as f32 * 2.0, p.at[1] + gy as f32 * 2.0, p.at[2] + dz];
                    let c = place(at);
                    let id = call(s.image + GET_INTERIOR_AT_COORDS, &[c[0], c[1]])[0] as i32;
                    if id != 0 {
                        match hits.iter_mut().find(|h| h.0 == id) {
                            Some(h) => h.1.push(at),
                            None => hits.push((id, vec![at])),
                        }
                    }
                }
            }
        }
        if hits.is_empty() {
            tracing::info!("shop survey: {} ({:08x}): no interior within 16 m", p.name, p.key);
        }
        for (id, points) in &hits {
            let mut pos = [0u64; 8];
            let mut hash = [0u64; 4];
            call(s.image + INTERIOR_LOCATION, &[*id as u32 as u64, pos.as_mut_ptr() as u64, hash.as_mut_ptr() as u64]);
            let valid = call(s.image + IS_VALID_INTERIOR, &[*id as u32 as u64])[0] & 0xff;
            let ready = call(s.image + IS_INTERIOR_READY, &[*id as u32 as u64])[0] & 0xff;
            let lo = points.iter().fold([f32::INFINITY; 3], |m, q| [m[0].min(q[0] - p.at[0]), m[1].min(q[1] - p.at[1]), m[2].min(q[2] - p.at[2])]);
            let hi = points.iter().fold([f32::NEG_INFINITY; 3], |m, q| [m[0].max(q[0] - p.at[0]), m[1].max(q[1] - p.at[1]), m[2].max(q[2] - p.at[2])]);
            let l = unplace(&pos);
            tracing::info!(
                "shop survey: {} ({:08x}): interior {id:#x} valid {valid} ready {ready}: {} hits, from the point x {:.0}..{:.0} y {:.0}..{:.0} z {:.1}..{:.1}; location ({:.2} {:.2} {:.2}) raw {:x?} hash {:#x}",
                p.name,
                p.key,
                points.len(),
                lo[0],
                hi[0],
                lo[1],
                hi[1],
                lo[2],
                hi[2],
                l[0],
                l[1],
                l[2],
                &pos[..2],
                hash[0]
            );
        }
    }
    if s.found.len() <= i {
        s.found.resize_with(i + 1, Vec::new);
    }
    s.found[i] = hits;
}

/// The GUID of item `id` in `slot` under `parent` (zeros: a top item).
///
/// # Safety
/// As `call`.
unsafe fn find(s: &State, inventory: u32, parent: [u32; 4], id: u32, slot: u32) -> Option<[u32; 4]> {
    let mut key = [0u32; 16];
    key[..4].copy_from_slice(&parent);
    let mut out = [0u32; 64];
    // SAFETY: by contract; both buffers are larger than what the native uses.
    let ok = unsafe { call(s.image + GUID_FROM_ITEMID, &[u64::from(inventory), key.as_mut_ptr() as u64, u64::from(id), u64::from(slot), out.as_mut_ptr() as u64]) };
    (ok[0] & 0xff != 0 && out[0] == 0x8000_0000).then(|| [out[0], out[1], out[2], out[3]])
}

/// Category (item info cell 1) and the first cells of item `key`.
///
/// # Safety
/// As `call`.
unsafe fn info(s: &State, key: u32) -> (u32, [u64; 6]) {
    let mut out = [0u64; 96];
    // SAFETY: by contract; the native writes 0x28 bytes.
    unsafe { call(s.image + ITEM_INFO, &[u64::from(key), out.as_mut_ptr() as u64, 0]) };
    (out[1] as u32, [out[0], out[1], out[2], out[3], out[4], out[5]])
}

/// Logs `item` and what is below it, `depth` levels.
///
/// # Safety
/// As `call`.
unsafe fn tree(s: &State, inventory: u32, item: &Item, depth: usize, level: usize, lines: &mut usize) {
    if *lines > 400 {
        return;
    }
    *lines += 1;
    // SAFETY: by contract.
    let below = unsafe { children(s.image, inventory, item.guid) };
    tracing::info!(
        "shop homes tree: {}{:08x}:{:08x} item {:08x} slot {:08x} count {} children {}",
        "  ".repeat(level),
        item.guid[2],
        item.guid[3],
        item.id,
        item.slot,
        item.count,
        below.len()
    );
    if depth > 0 {
        for c in &below {
            // SAFETY: by contract.
            unsafe { tree(s, inventory, c, depth - 1, level + 1, lines) };
        }
    }
}

/// The house items: what the second collection holds, the categories of
/// every item, and the names of the property-like ones; a few steps per
/// call.
///
/// # Safety
/// As `call`.
unsafe fn homes(s: &mut State, me: [u64; 2]) {
    // SAFETY: by contract, throughout.
    unsafe {
        match s.homes.step {
            0 => {
                let inventory = call(s.image + INVENTORY_ID_FROM_PED, &[me[0], me[1]])[0] as u32;
                s.homes.inventory = inventory;
                let top = find(s, inventory, [0; 4], TOP_ITEM, TOP_SLOT);
                tracing::info!("shop homes: inventory {inventory:#x}, top {top:x?}");
                let Some(top) = top else {
                    s.homes.step = 9;
                    return;
                };
                let below = children(s.image, inventory, top);
                tracing::info!("shop homes: {} items below the top", below.len());
                let mut kinds: HashMap<(u32, u32), u32> = HashMap::new();
                for c in &below {
                    *kinds.entry((c.id, c.slot)).or_default() += 1;
                }
                let mut kinds: Vec<_> = kinds.into_iter().collect();
                kinds.sort();
                for ((id, slot), n) in kinds {
                    let (cat, _) = info(s, id);
                    tracing::info!("shop homes: below the top: item {id:08x} slot {slot:08x} x{n}, category {cat:08x}");
                }
                for (name, id) in [("second", SECOND), ("properties", PROPERTIES)] {
                    let Some(g) = find(s, inventory, top, id, COLLECTION_SLOT) else {
                        tracing::info!("shop homes: no {name} collection ({id:08x}) under the top");
                        continue;
                    };
                    let Some(item) = get_item(s.image, inventory, g) else { continue };
                    let kids = children(s.image, inventory, g);
                    let ids: Vec<u32> = kids.iter().map(|c| c.id).collect();
                    tracing::info!("shop homes: {name} collection {:08x}:{:08x}: {} items: {ids:08x?}", g[2], g[3], kids.len());
                    if id == SECOND {
                        s.homes.owned_second = ids;
                        let mut lines = 0;
                        tree(s, inventory, &item, 3, 0, &mut lines);
                    } else {
                        s.homes.owned_props = ids;
                    }
                }
                let mut wanted = vec![PROPERTY_CATEGORY];
                for key in s.homes.owned_second.clone().into_iter().chain([SECOND, PROPERTIES]) {
                    let (cat, cells) = info(s, key);
                    tracing::info!("shop homes: item {key:08x} category {cat:08x} info {cells:x?}, {} ways to have it", call(s.image + COSTS_COUNT, &[u64::from(key), 0])[0] as u32);
                    if cat != 0 && !wanted.contains(&cat) {
                        wanted.push(cat);
                    }
                }
                tracing::info!("shop homes: categories whose items are named: {wanted:08x?}");
                s.homes.wanted = wanted;
                s.homes.step = 1;
            }
            1 => {
                let base = *((s.image + ITEM_DB) as *const usize);
                let Some(head) = read(base, 0x28) else {
                    s.homes.step = 9;
                    return;
                };
                let table = u64_at(&head, 0x18) as usize;
                let count = usize::from(u32_at(&head, 0x20) as u16);
                let end = (s.homes.cursor + 3000).min(count);
                for i in s.homes.cursor..end {
                    let key = *((table + i * 0x40) as *const u32);
                    let (cat, _) = info(s, key);
                    let e = s.homes.categories.entry(cat).or_default();
                    e.0 += 1;
                    if e.1.len() < 4 {
                        e.1.push(key);
                    }
                    if s.homes.wanted.contains(&cat) {
                        s.homes.names.push((key, cat));
                    }
                }
                s.homes.cursor = end;
                if end >= count {
                    let mut cats: Vec<_> = s.homes.categories.iter().map(|(c, (n, k))| (*n, *c, k.clone())).collect();
                    cats.sort_by(|a, b| b.0.cmp(&a.0));
                    tracing::info!("shop homes: {count} items in {} categories; {} to name", cats.len(), s.homes.names.len());
                    for chunk in cats.chunks(8) {
                        let line: Vec<String> = chunk.iter().map(|(n, c, k)| format!("{c:08x} x{n} e.g. {k:08x?}")).collect();
                        tracing::info!("shop homes cats: {}", line.join("; "));
                    }
                    s.homes.step = 2;
                }
            }
            2 => {
                if s.names_ok.is_none() {
                    let check = crate::shopnames::build_check(s.image);
                    if let Err(e) = &check {
                        tracing::warn!("shop homes: no names: {e}");
                    }
                    s.names_ok = Some(check.is_ok());
                }
                let inventory = s.homes.inventory;
                let end = (s.homes.named + 4).min(s.homes.names.len());
                for i in s.homes.named..end {
                    let (key, cat) = s.homes.names[i];
                    let (name, types, found) = if s.names_ok == Some(true) { crate::shopnames::item_name(s.image, key) } else { (None, 0, Vec::new()) };
                    let texts: Vec<String> = found
                        .iter()
                        .map(|c| format!("t{} {:08x}#{} {:08x} {}", c.type_index, c.kind, c.value_index, c.label, c.text.as_deref().map_or_else(|| "-".to_owned(), |t| format!("\"{}\"", t.chars().take(60).collect::<String>()))))
                        .collect();
                    let owned = call(s.image + COUNT_WITH_ITEMID, &[u64::from(inventory), u64::from(key), 0])[0] as i64;
                    let ways = call(s.image + COSTS_COUNT, &[u64::from(key), 0])[0] as u32;
                    let ask = |rva: Addr| call(s.image + rva, &[u64::from(key), 0])[0] & 0xff;
                    let (_, cells) = info(s, key);
                    // Info cells 2 and 3 (a u64 and a u32 for the second
                    // collection's items) tried as labels.
                    let mut extra = String::new();
                    if s.names_ok == Some(true) {
                        for label in [cells[2] as u32, (cells[2] >> 32) as u32, cells[3] as u32, cells[4] as u32] {
                            if label != 0 && label != key {
                                if let Some(t) = crate::shopnames::text_of(s.image, label) {
                                    extra.push_str(&format!(" [{label:08x} \"{}\"]", crate::shopnames::plain(&t)));
                                }
                            }
                        }
                    }
                    tracing::info!(
                        "shop homes item: {key:08x} cat {cat:08x} name {:?}{extra} owned {owned} second {} props {} ways {ways} bit8 {} unlocked {} visible {} info {:x?} types {types}: {}",
                        name.unwrap_or_default(),
                        u8::from(s.homes.owned_second.contains(&key)),
                        u8::from(s.homes.owned_props.contains(&key)),
                        ask(UNLOCK_BIT8),
                        ask(UNLOCKED),
                        ask(VISIBLE),
                        &cells[..5],
                        texts.join(", ")
                    );
                }
                s.homes.named = end;
                if end >= s.homes.names.len() {
                    tracing::info!("shop homes: done, {} items named", s.homes.names.len());
                    s.homes.step = 9;
                }
            }
            _ => {}
        }
    }
}

/// Every live blip of the pool.
///
/// # Safety
/// As `call` (the label texts are looked up on the script thread).
unsafe fn blips(s: &mut State, now: u64) {
    // SAFETY: a pointer of this build's image, read through a checked read.
    let Some(pool) = read(s.image + BLIP_POOL, 8).map(|b| u64_at(&b, 0) as usize) else { return };
    let Some(head) = read(pool, 0x38) else {
        tracing::warn!("shop blips: no pool at {pool:#x}");
        return;
    };
    let base = u64_at(&head, 0) as usize;
    let stride = u32_at(&head, 8) as usize;
    let capacity = u32_at(&head, 0xc) as usize;
    let count = u32_at(&head, 0x10);
    let flags = u64_at(&head, 0x28) as usize;
    let mask = u32_at(&head, 0x30);
    tracing::info!("shop blips: {:.0} s: pool {pool:#x}: base {base:#x} stride {stride:#x} capacity {capacity} count {count} flags {flags:#x} mask {mask:#x}", now as f64 / 1000.0);
    if stride < 0x150 || stride > 0x1000 || capacity == 0 || capacity > 20_000 || mask == 0 {
        tracing::warn!("shop blips: the pool does not look like the one read from the code; nothing read");
        return;
    }
    let Some(f) = read(flags, capacity * 4) else { return };
    if s.names_ok.is_none() {
        s.names_ok = Some(crate::shopnames::build_check(s.image).is_ok());
    }
    let mut texts: HashMap<u32, String> = HashMap::new();
    let mut live = 0;
    for i in 0..capacity {
        let flag = u32_at(&f, i * 4);
        if !flag & mask != 0 {
            continue;
        }
        live += 1;
        let at = base + i * stride;
        let Some(b) = read(at, 0x150) else { continue };
        let id = u32_at(&b, 0x140);
        let sprite = read(u64_at(&b, 0x128) as usize, 0x10).map_or(0, |c| u32_at(&c, 8));
        let label = read(u64_at(&b, 0x130) as usize, 0x18).map_or(0, |c| u32_at(&c, 0x10));
        let text = if label != 0 && s.names_ok == Some(true) {
            texts
                .entry(label)
                // SAFETY: by contract; the build was checked.
                .or_insert_with(|| unsafe { crate::shopnames::text_of(s.image, label) }.map(|t| crate::shopnames::plain(&t)).unwrap_or_default())
                .clone()
        } else {
            String::new()
        };
        let source = u64_at(&b, 0xb0) as usize;
        let (vt, src) = read(source, 0x30).map_or((0, Vec::new()), |c| (u64_at(&c, 0).wrapping_sub(s.image as u64), c));
        let pos = if src.len() >= 0x1c { [f32_at(&src, 0x10), f32_at(&src, 0x14), f32_at(&src, 0x18)] } else { [0.0; 3] };
        tracing::info!(
            "shop blips: #{i} id {id:#x} sprite {sprite:#x} label {label:#010x} \"{text}\" source vt title+{vt:#x} pos? ({:.2} {:.2} {:.2}) src {} | blip {}",
            pos[0],
            pos[1],
            pos[2],
            hex(src.get(8..0x30).unwrap_or_default()),
            hex(b.get(0x100..0x150).unwrap_or_default())
        );
    }
    tracing::info!("shop blips: {live} live of {capacity}");
}

/// The door table, each door's first 0x100 bytes to a file.
fn doors(s: &State, now: u64) {
    let Some(head) = read(s.image + DOOR_TABLE, 0x10) else { return };
    let groups = u32_at(&head, 0) as usize;
    let at = u64_at(&head, 8) as usize;
    if groups == 0 || groups > 1 << 16 {
        tracing::warn!("shop doors: {groups} groups at {at:#x}: not read");
        return;
    }
    let Some(all) = read(at, groups * 0x110) else {
        tracing::warn!("shop doors: {groups} groups at {at:#x} cannot be read");
        return;
    };
    let dir = switch("LARP_SHOP_DUMP").or_else(|| switch("TMP")).unwrap_or_else(|| ".".into());
    let path = std::path::Path::new(&dir).join(format!("doors-{}.txt", now / 1000));
    let mut text = String::new();
    let mut n = 0;
    for g in 0..groups {
        let group = &all[g * 0x110..(g + 1) * 0x110];
        for i in 0..16 {
            if group[i] & 0x80 != 0 {
                continue;
            }
            let key = u64_at(group, 0x10 + i * 16);
            let value = u64_at(group, 0x18 + i * 16) as usize;
            n += 1;
            let body = read(value, 0x100).unwrap_or_default();
            // The first three floats in a row that look like a place.
            let guess = (0..body.len().saturating_sub(12) / 4).map(|k| k * 4).find(|&o| {
                let (x, y, z) = (f32_at(&body, o), f32_at(&body, o + 4), f32_at(&body, o + 8));
                x.abs() > 20.0 && x.abs() < 9000.0 && y.abs() > 20.0 && y.abs() < 9000.0 && z > -60.0 && z < 600.0 && z != 0.0
            });
            let g = guess.map_or_else(String::new, |o| format!(" place? +{o:#x} ({:.2} {:.2} {:.2})", f32_at(&body, o), f32_at(&body, o + 4), f32_at(&body, o + 8)));
            text.push_str(&format!("door {key:#018x} at {value:#x}{g}\n  {}\n", hex(&body)));
        }
    }
    match std::fs::write(&path, text) {
        Ok(()) => tracing::info!("shop doors: {n} doors in {groups} groups written to {}", path.display()),
        Err(e) => tracing::warn!("shop doors: {} cannot be written: {e}", path.display()),
    }
}
