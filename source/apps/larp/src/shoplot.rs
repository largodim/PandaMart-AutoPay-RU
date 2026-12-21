//! The parking lot (phone-mod\design\PARKING-LOT.md, design B; the lead's
//! stage 2 of 2026-12-13). A lot the player buys in PandaMart (with the
//! garages): 50 bays on the Vice Dock car park for $1,500,000, 50 more for
//! $1,000,000, charged through shopmoney.
//!
//! Parking: in a stopped car inside the lot, hold Y. The car's look is read
//! (shoplotcopy.rs, the stage 1 gate: every look field) and the lot's file is
//! written with every parked car, read back and compared. He gets out and
//! the car goes to the nearest free bay, frozen. A car registered to him (or
//! to anyone) is refused: the lead's (c) after runs 923-925, where a car taken
//! out and then requested in the same session left an untied copy beside the
//! game's own. The code for registered cars below (the game's remove request
//! at park; at take-out the add request, the delivery data, a garage spot and
//! the tie, runs 919-922) is kept but no longer reached from play.
//!
//! Taking out: get in a parked car. It is a street car again.
//!
//! Cars are made from their records as he comes within 150 m (at most 20, the
//! nearest first, one at a time on the maker thread, behind the table guard)
//! and removed when he is 200 m away. A made car is a mission entity, frozen
//! and invincible until he is within 6 m.
//!
//! Saves: `l lot <bays>` in the mod's state (modsave.rs, matched to the
//! save's cash as every owner's lines). The cars in `lot-<container>.txt`
//! beside it, written (temporary file, then renamed) at each commit of that
//! save, and `lot-now.txt` at each park and take-out. At a load, a parked
//! car whose old item is still in the inventory (the title's snapshot came
//! before the park) is dropped: the save holds the car. A car taken out less
//! than a minute before a commit is written as `out` with its new item: at
//! the load it is back in its bay if the save does not hold that item.
//!
//! Test switches: `LARP_LOT_ASK=<what>@<when>,...` with what = buy, more,
//! park (the car he is in, as Hold Y), take<bay> (as if he got in),
//! enter<bay> or enter:<model> (he is put in that parked car: taken out as
//! in play),
//! car:<model> (a car made beside him, 12 shop slots customised, a plate
//! LOT<n>, dirt; he is put in it), fill<n> (test only: n more records, copies
//! of the parked cars' looks, not registered, in free bays), enternear:<model>
//! (he is put in the nearest such car), custom (the car he is in customised,
//! plate LOTBUF), carto:x/y/z/h (the car he is in put
//! there, facing h), visit (he is put inside the garage of
//! the last take-out), leave (he gets out), getin:<model> (he walks to the
//! nearest such car and gets in), count:<model> (those cars within 400 m and their ties,
//! and the model's items in the inventory);
//! `LARP_LOT_FREE=1` buys without charging (as the shop's free toggle).

pub(crate) use super::copy::audit_stored_build;
use super::copy::{self, Record};
use super::{poll, settle, start_vehicle, DELETE_VEHICLE, FREEZE, GET_COORDS, HAS_MODEL_LOADED, MISSION_ENTITY, MODEL_RELEASE, REQUEST_MODEL};
use crate::modaddr::Addr;
use crate::shop::call;
use crate::shopconfig::{self, K};
use crate::shopmoney::{money, Ask};
use crate::shopprompt::Source;
use larp_hle::settings::shop as menu;
use menu::lotlist::{self, Inventory, Vehicle};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The lot's row (buy, then its page) and its 50-more-bays button.
pub(crate) const LOT: u32 = lotlist::LOT;
pub(crate) const MORE: u32 = 0x504c_00fe;
const FIRST: usize = 50;
const MOST: usize = 100;
/// Made at once at most (the load test's knee lies between 12 and 24).
const AT_ONCE: usize = 20;
/// A made car whose rank by distance is past this is removed (no churn at
/// the edge of the 20).
const KEEP_RANK: usize = 24;
const COME: f32 = 150.0;
const GO: f32 = 200.0;
const NEAR_CAR: f32 = 6.0;
const OUT_KEPT: Duration = Duration::from_secs(60);

/// The bays: three rows of 12 measured in runs 902-904, lengthened to 17 and
/// widened to 6 rows (102; the first 100 used). Bay 0 at the south-west
/// corner; along a row heading 333.4 (3 m apart), the next row 9 m to the
/// right; the cars across the rows, heading 243.4 (odd rows 63.4).
pub(crate) const ORIGIN: [f32; 3] = [-60.85, 17.16, 1.95];
const CAR_H: f32 = 243.4;
const ROW_DIR: f32 = 333.4;
const STEP: f32 = 3.0;
const ROW_STEP: f32 = 9.0;
const PER_ROW: usize = 17;

const IN_ANY_VEHICLE: Addr = Addr(0x4bf_5e90);
const VEHICLE_USING: Addr = Addr(0x4bf_5050);
/// IS_PED_IN_VEHICLE (ped 2, vehicle 2, at get in, ..., ...).
const PED_IN_VEHICLE: Addr = Addr(0x4bf_5fa0);
/// GET_PED_IN_VEHICLE_SEAT (vehicle 2, seat; -1 the driver).
const PED_IN_SEAT: Addr = Addr(0x4a8_5110);
/// TASK_LEAVE_ANY_VEHICLE (ped 2, delay, flags).
const LEAVE_ANY_VEHICLE: Addr = Addr(0x44c_7440);
/// GET_ENTITY_SPEED (entity 2) -> f32.
const SPEED: Addr = Addr(0x3c0_a900);
const SET_INVINCIBLE: Addr = Addr(0x3c1_4370);
/// SET_PARKED_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME (f32); IS_ENTITY_A_MISSION_ENTITY (entity 2).
const PARKED_DENSITY: Addr = Addr(0x4a9_08c0);
const IS_MISSION: Addr = Addr(0x3c0_d820);
/// 0x0AAC99DD4E228B5E (inventory, GUID*): the item's personal-vehicle flag
/// (FUN_143ea7a50: bit 0 of the item entry's +0x44; the phone's check).
const IS_PERSONAL: Addr = Addr(0x3e8_a6a0);
/// TASK_ENTER_VEHICLE (ped 2, vehicle 2, timeout ms, seat, f32 speed, flags).
const ENTER_VEHICLE: Addr = Addr(0x4bf_a020);
/// SET_PED_INTO_VEHICLE (ped 2, vehicle 2, seat).
const INTO_VEHICLE: Addr = Addr(0x4bf_8ea0);
/// SET_VEHICLE_AS_NO_LONGER_NEEDED (pointer to the handle).
pub(in crate::shoprooms) const VEHICLE_RELEASE: Addr = Addr(0x3c1_3060);
/// IS_THIS_MODEL_A_BOAT and its two neighbours (helicopter, plane).
const KIND_QUESTIONS: [Addr; 3] = [Addr(0x4a8_97e0), Addr(0x4a8_98a0), Addr(0x4a8_9900)];
const INVENTORY_OF_PED: Addr = Addr(0x3e8_a2d0);
const SET_ITEM_FOR_ENTITY: Addr = Addr(0x3e9_0980);
const REMOVED: u32 = 0x2580_f5bb;
const ENTITY_MODEL: Addr = Addr(0x3c0_a460);
/// CLEAR_PED_TASKS_IMMEDIATELY (ped 2, ...); SET_ENTITY_COORDS (entity 2, v3, ...).
const CLEAR_NOW: Addr = Addr(0x44b_d5c0);
const SET_COORDS: Addr = Addr(0x3c1_3760);

fn dir(h: f32) -> [f32; 2] {
    let r = h.to_radians();
    [-r.sin(), r.cos()]
}

/// Bay `k`: x, y, z (ground), heading.
fn bay(k: usize) -> [f32; 4] {
    let (r, i) = (k / PER_ROW, k % PER_ROW);
    let u = dir(ROW_DIR);
    let w = dir(ROW_DIR - 90.0);
    let h = if r % 2 == 1 { (CAR_H + 180.0).rem_euclid(360.0) } else { CAR_H };
    let (a, b) = (STEP * i as f32, ROW_STEP * r as f32);
    [ORIGIN[0] + u[0] * a + w[0] * b, ORIGIN[1] + u[1] * a + w[1] * b, ORIGIN[2], h]
}

/// Whether `p` is on the lot: within the bays' rectangle (all 100) and 4 m.
pub(in crate::shoprooms) fn on_lot(p: [f32; 3]) -> bool {
    near_lot(p, 0.)
}

// Only the owner's approach expands. Keep parking interactions, pedestrians
// and guards inside the existing lot and on the same level as its bays.
pub(in crate::shoprooms) fn near_lot(p: [f32; 3], approach: f32) -> bool {
    let edge = 4.0 + approach;
    let u = dir(ROW_DIR);
    let w = dir(ROW_DIR - 90.0);
    let (dx, dy) = (p[0] - ORIGIN[0], p[1] - ORIGIN[1]);
    let a = dx * u[0] + dy * u[1];
    let b = dx * w[0] + dy * w[1];
    let rows = MOST.div_ceil(PER_ROW);
    a > -edge && a < STEP * (PER_ROW - 1) as f32 + edge
        && b > -edge && b < ROW_STEP * (rows - 1) as f32 + edge && (p[2] - ORIGIN[2]).abs() < 6.0
}

fn middle() -> [f32; 3] {
    let a = bay(0);
    let b = bay(MOST - 1);
    [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0, a[2]]
}

fn dist2(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

fn guid(g: [u32; 4]) -> String {
    format!("{:08x}:{:08x}", g[2], g[3])
}

/// What the game knew of a registered car: its item, where it was, its data.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Own {
    pub(super) item: u32,
    pub(super) guid: [u32; 4],
    pub(super) parent: [u32; 4],
    pub(super) slot: u32,
    pub(super) data: Option<[u64; 14]>,
    /// The personal-vehicle flag (0x0AAC99DD4E228B5E) it had.
    pub(super) personal: bool,
}

#[derive(Clone, Debug)]
struct Car {
    bay: usize,
    rec: Record,
    own: Option<Own>,
    /// The made car, if any.
    made: Option<[u64; 2]>,
    /// Unfrozen (he is near).
    loose: bool,
}

/// The car being made from its record.
struct Make {
    bay: usize,
    key: u64,
    step: u8,
    since: u64,
    task: usize,
    holder: [u64; 4],
    car: [u64; 2],
    round: u32,
    last: (usize, usize),
    stuck: u32,
    /// Finishes tried (run 915: the baller8's plate was not ready for the first).
    finishes: u32,
    missing: usize,
}

/// A car the game made for a taken-out item, given its record's look.
struct Fix {
    car: [u64; 2],
    guid: [u32; 4],
    rec: Record,
    step: u8,
    since: u64,
    round: u32,
    last: (usize, usize),
    stuck: u32,
    finishes: u32,
}

/// The park under way.
struct Park {
    car: [u64; 2],
    rec: Record,
    own: Option<Own>,
    bay: usize,
    step: u8,
    request: u64,
    since: u64,
    inventory: u32,
}

/// A take-out's registration under way.
struct Take {
    car: Car,
    handle: [u64; 2],
    step: u8,
    request: u64,
    since: u64,
    inventory: u32,
    had: Vec<[u32; 4]>,
    new: [u32; 4],
    /// Where it is registered: garage, slot, property id.
    target: ([u32; 4], u32, u32),
}

/// A test's car made beside him and customised.
struct Drive {
    key: u64,
    n: usize,
    step: u8,
    since: u64,
    task: usize,
    holder: [u64; 4],
    car: [u64; 2],
}

enum Asked {
    Buy,
    More,
}

struct State {
    started: Instant,
    bays: usize,
    cars: Vec<Car>,
    // A save taken during the expansion payment may load its earlier 50-bay
    // state. Preserve the second half on disk, but don't show or spawn it.
    reserved: Vec<Car>,
    marked: Option<usize>,
    /// Taken out and owned again: the car, its new item, when.
    out: Vec<(Car, [u32; 4], Instant)>,
    /// The save's folder and container, once a save was read or written.
    dir: Option<PathBuf>,
    container: Option<String>,
    /// A load's records still to be checked against the inventory.
    check: bool,
    asked: Option<Asked>,
    job: Option<(u64, u32, bool)>,
    park: Option<Park>,
    take: Option<Take>,
    make: Option<Make>,
    notices: Vec<String>,
    notice: Option<(String, Instant)>,
    hook_at: u64,
    asks: Vec<(String, u64, bool)>,
    /// He was in a lot car (its bay) at the last tick.
    inside: Option<usize>,
    drive: Option<Drive>,
    drives: usize,
    /// The garage (property id) and model of the last car taken out (the
    /// visit test step).
    last_garage: Option<(u32, u64)>,
    /// The look of each registered car taken out, by its new item; the
    /// game's cars checked against it (their handles), the one being fixed.
    watch: Vec<([u32; 4], Record)>,
    /// The car each take-out gave him (by its new item): removed when the
    /// game makes its own for that item (run 923: a Request made a second
    /// car while his stood 35 m away).
    copies: Vec<([u32; 4], [u64; 2])>,
    checked: Vec<[u64; 2]>,
    fix: Option<Fix>,
    scan_at: u64,
    tidy_at: u64,
}

impl State {
    fn new() -> Self {
        let asks = std::env::var("LARP_LOT_ASK")
            .map(|v| v.split(',').filter_map(|w| w.split_once('@').and_then(|(a, t)| crate::shopgoto::moment(t).map(|m| (a.trim().to_owned(), m, false)))).collect())
            .unwrap_or_default();
        Self { started: Instant::now(), bays: 0, cars: Vec::new(), reserved: Vec::new(), marked: None, out: Vec::new(), dir: None, container: None, check: false, asked: None, job: None, park: None, take: None, make: None, notices: Vec::new(), notice: None, hook_at: 0, asks, inside: None, drive: None, drives: 0, last_garage: None, watch: Vec::new(), copies: Vec::new(), checked: Vec::new(), fix: None, scan_at: 0, tidy_at: 0 }
    }

    fn ms(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }

    fn bought(&mut self, more: bool) {
        self.bays = if more { MOST } else { FIRST };
        if more {
            self.cars.append(&mut self.reserved);
        }
    }

    fn say(&mut self, line: String) {
        tracing::info!("lot: line: {line}");
        menu::status(line.clone());
        self.notices.push(line);
    }

    fn free_bay(&self, near: [f32; 3]) -> Option<usize> {
        (0..self.bays).filter(|k| !self.cars.iter().any(|c| c.bay == *k) && self.park.as_ref().is_none_or(|p| p.bay != *k)).min_by(|a, b| {
            let (pa, pb) = (bay(*a), bay(*b));
            dist2([pa[0], pa[1], pa[2]], near).total_cmp(&dist2([pb[0], pb[1], pb[2]], near))
        })
    }
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

// ---------------------------------------------------------------------------
// The lot's file.

fn own_line(bay: usize, o: &Own) -> String {
    let d = o.data.map_or_else(|| "-".to_owned(), |d| d.iter().map(|x| format!("{x:016x}")).collect::<Vec<_>>().join(","));
    format!(
        "own bay{bay} item {:08x} guid {} parent {} slot {:08x} personal {} data {d}",
        o.item,
        o.guid.iter().map(|x| format!("{x:08x}")).collect::<Vec<_>>().join(","),
        o.parent.iter().map(|x| format!("{x:08x}")).collect::<Vec<_>>().join(","),
        o.slot,
        u8::from(o.personal)
    )
}

fn hex4(s: &str) -> Option<[u32; 4]> {
    let v: Vec<u32> = s.split(',').filter_map(|x| u32::from_str_radix(x, 16).ok()).collect();
    (v.len() == 4).then(|| [v[0], v[1], v[2], v[3]])
}

fn own_of(line: &str) -> Option<(usize, Own)> {
    let w: Vec<&str> = line.split_whitespace().collect();
    if w.first() != Some(&"own") {
        return None;
    }
    let bay = w.get(1)?.strip_prefix("bay")?.parse().ok()?;
    let get = |k: &str| w.iter().position(|x| *x == k).and_then(|i| w.get(i + 1)).copied();
    let data = get("data").filter(|d| *d != "-").and_then(|d| {
        let v: Vec<u64> = d.split(',').filter_map(|x| u64::from_str_radix(x, 16).ok()).collect();
        (v.len() == 14).then(|| {
            let mut a = [0u64; 14];
            a.copy_from_slice(&v);
            a
        })
    });
    Some((bay, Own { item: u32::from_str_radix(get("item")?, 16).ok()?, guid: hex4(get("guid")?)?, parent: hex4(get("parent")?)?, slot: u32::from_str_radix(get("slot")?, 16).ok()?, data, personal: get("personal") == Some("1") }))
}

/// The label of a taken-out car's look in the file: `t` and its item's GUID.
fn watch_label(g: [u32; 4]) -> String {
    format!("t{:08x}{:08x}{:08x}{:08x}", g[0], g[1], g[2], g[3])
}

fn watch_guid(label: &str) -> Option<[u32; 4]> {
    let h = label.strip_prefix('t').filter(|h| h.len() == 32)?;
    let w = |k: usize| u32::from_str_radix(&h[k * 8..k * 8 + 8], 16).ok();
    Some([w(0)?, w(1)?, w(2)?, w(3)?])
}

/// The file's text: the lot, each car (its look and what the game knew),
/// each car taken out within the minute (its new item), and the look of each
/// registered car taken out (by its new item: the lead's "taken out" table).
fn compose(bays: usize, cars: &[Car], out: &[(Car, [u32; 4], Instant)], watch: &[([u32; 4], Record)], container: &str) -> String {
    let mut t = format!("larp-lot 1\ncontainer {container}\nbays {bays}\n");
    for c in cars {
        t.push_str(&copy::to_line(&format!("bay{}", c.bay), &c.rec, &[]));
        t.push('\n');
        if let Some(o) = &c.own {
            t.push_str(&own_line(c.bay, o));
            t.push('\n');
        }
    }
    for (c, new, at) in out.iter().filter(|o| o.2.elapsed() < OUT_KEPT) {
        t.push_str(&format!("out bay{} new {} age {}\n", c.bay, new.iter().map(|x| format!("{x:08x}")).collect::<Vec<_>>().join(","), at.elapsed().as_millis()));
        t.push_str(&copy::to_line(&format!("bay{}", c.bay), &c.rec, &[]));
        t.push('\n');
        if let Some(o) = &c.own {
            t.push_str(&own_line(c.bay, o));
            t.push('\n');
        }
    }
    for (g, rec) in watch {
        t.push_str(&copy::to_line(&watch_label(*g), rec, &[]));
        t.push('\n');
    }
    t
}

type Parsed = (Vec<Car>, Vec<(Car, [u32; 4])>, Vec<([u32; 4], Record)>);

/// The file read: (parked cars, cars taken out within the minute with their
/// new items, the taken-out looks by item).
fn parse(text: &str) -> Parsed {
    let mut watch: Vec<([u32; 4], Record)> = Vec::new();
    let mut cars: Vec<Car> = Vec::new();
    let mut out: Vec<(Car, [u32; 4])> = Vec::new();
    let mut outs: Vec<(usize, [u32; 4])> = Vec::new();
    let mut owns: Vec<(usize, Own)> = Vec::new();
    for l in text.lines() {
        if let Some((label, rec, _)) = copy::from_line(l) {
            if let Some(g) = watch_guid(&label) {
                watch.push((g, rec));
                continue;
            }
            let Some(b) = label.strip_prefix("bay").and_then(|x| x.parse::<usize>().ok()) else { continue };
            let car = Car { bay: b, rec, own: None, made: None, loose: false };
            match outs.iter().position(|o| o.0 == b) {
                Some(i) => out.push((car, outs.remove(i).1)),
                None => cars.push(car),
            }
        } else if let Some(o) = own_of(l) {
            owns.push(o);
        } else if let Some(rest) = l.strip_prefix("out bay") {
            let w: Vec<&str> = rest.split_whitespace().collect();
            if let (Some(b), Some(g)) = (w.first().and_then(|x| x.parse().ok()), w.get(2).and_then(|x| hex4(x))) {
                outs.push((b, g));
            }
        }
    }
    // An `own` line follows its car: the last car of that bay before it.
    for (b, o) in owns {
        if let Some(c) = out.iter_mut().map(|x| &mut x.0).chain(cars.iter_mut()).rfind(|c| c.bay == b && c.own.is_none()) {
            c.own = Some(o);
        }
    }
    (cars, out, watch)
}

/// Writes `text` to `path` safely: a temporary file, flushed, renamed over.
fn write_safe(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write as _;
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = path.with_extension("tmp");
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path)
}

fn file_of(dir: &Path, container: &str) -> PathBuf {
    dir.join(format!("lot-{}.txt", container.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' }).collect::<String>()))
}

/// The cars now written to `lot-now.txt` and read back: true if every
/// record reads back equal.
fn write_now(s: &State, extra: Option<&Car>) -> bool {
    let Some(dir) = s.dir.clone() else { return false };
    let mut cars = s.cars.clone();
    cars.extend_from_slice(&s.reserved);
    if let Some(e) = extra {
        cars.push(e.clone());
    }
    let text = compose(s.bays, &cars, &s.out, &s.watch, s.container.as_deref().unwrap_or("-"));
    let path = dir.join("lot-now.txt");
    if let Err(e) = write_safe(&path, &text) {
        tracing::warn!("lot: {} not written: {e}", path.display());
        return false;
    }
    let back = std::fs::read_to_string(&path).map(|t| parse(&t).0).unwrap_or_default();
    let same = cars.iter().all(|c| back.iter().any(|b| b.bay == c.bay && copy::differences(&c.rec, &b.rec).is_empty() && b.own == c.own));
    tracing::info!("lot: {} written ({} cars, {} bytes); read back equal: {same}", path.display(), cars.len(), text.len());
    same
}

// ---------------------------------------------------------------------------
// The mod's state (modsave.rs).

/// The state's line: `l lot <bays>` (none while not owned).
pub(crate) fn save_lines() -> Vec<String> {
    let g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    match g.as_ref() {
        Some(s) if s.bays > 0 => vec![format!("l lot {} # parking lot, {} cars parked", s.bays, s.cars.len())],
        _ => Vec::new(),
    }
}

/// The title committed a save (its saving thread): the cars written beside
/// the state.
pub(crate) fn saved(dir: &Path, container: &str) -> std::io::Result<()> {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let s = g.get_or_insert_with(State::new);
    s.dir = Some(dir.to_path_buf());
    s.container = Some(container.to_owned());
    // Overwriting a slot must replace its old vehicle file even when this
    // character owns no lot. Otherwise old cars return on a later purchase.
    s.out.retain(|o| o.2.elapsed() < OUT_KEPT);
    let text = snapshot(s, container);
    let path = file_of(dir, container);
    write_safe(&path, &text)?;
    tracing::info!("lot: the title saved {container}: {} written ({} cars, {} out, {} taken-out looks, {} bytes)", path.display(), s.cars.len(), s.out.len(), s.watch.len(), text.len());
    Ok(())
}

fn snapshot(s: &State, container: &str) -> String {
    if s.bays == 0 {
        return compose(0, &[], &[], &[], container);
    }
    let cars = if s.reserved.is_empty() {
        std::borrow::Cow::Borrowed(s.cars.as_slice())
    } else {
        std::borrow::Cow::Owned([s.cars.as_slice(), s.reserved.as_slice()].concat())
    };
    compose(s.bays, &cars, &s.out, &s.watch, container)
}

/// A load (or none): the lot from the state's lines, the cars from the file
/// of the save read. The made cars of before are left to the world (a load
/// makes the world anew).
pub(crate) fn restore(lines: &[String], save: Option<(PathBuf, String)>, lot_text: Option<&str>) {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let s = g.get_or_insert_with(State::new);
    let bays = crate::modsave::tagged(lines, "l").find(|w| w.first() == Some(&"lot")).and_then(|w| w.get(1).and_then(|b| b.parse().ok())).unwrap_or(0).min(MOST);
    restore_cars(s, bays, save, lot_text);
    let _ = lotlist::take_request();
    lotlist::publish(Inventory::default());
    crate::shopmap::refresh();
}

fn restore_cars(s: &mut State, bays: usize, save: Option<(PathBuf, String)>, lot_text: Option<&str>) {
    s.bays = bays;
    s.cars.clear();
    s.reserved.clear();
    s.marked = None;
    s.dir = None;
    s.container = None;
    s.check = false;
    s.asked = None;
    s.job = None;
    s.drive = None;
    s.notice = None;
    s.notices.clear();
    s.asks.retain(|(action, _, _)| !action.starts_with("do:"));
    s.out.clear();
    s.watch.clear();
    s.copies.clear();
    s.checked.clear();
    s.fix = None;
    s.park = None;
    s.take = None;
    s.make = None;
    s.inside = None;
    let Some((dir, container)) = save else {
        tracing::info!("lot: restored: {} bays, no save read", s.bays);
        return;
    };
    s.dir = Some(dir);
    s.container = Some(container);
    let Some(t) = lot_text.filter(|_| bays > 0) else { return };
    let (mut cars, out, watch) = parse(t);
    let mut used = [false; MOST];
    cars.retain(|c| c.bay < MOST && !std::mem::replace(&mut used[c.bay], true));
    (s.cars, s.reserved) = cars.into_iter().partition(|c| c.bay < bays);
    tracing::info!("lot: restored: {bays} bays, {} cars parked, {} held for expansion, {} taken out within the minute before the save", s.cars.len(), s.reserved.len(), out.len());
    s.watch = watch;
    s.out = out.into_iter().filter(|(c, _)| c.bay < bays).map(|(c, n)| (c, n, Instant::now())).collect();
    s.check = true;
}

// ---------------------------------------------------------------------------
// The phone.

fn model_name(model: u64) -> String {
    // Match the same 64-bit identity read when the vehicle was parked.
    // The catalogue's display names can finish loading after a save.
    static MODELS: std::sync::OnceLock<std::collections::HashMap<u64, menu::Entry>> = std::sync::OnceLock::new();
    let models = MODELS.get_or_init(|| {
        include_str!("vehicles.tsv").lines().filter_map(|line| {
            let (key, name) = line.split_once('\t')?;
            let key = u32::from_str_radix(key.trim_start_matches("0x"), 16).ok()?;
            let name = name.trim();
            Some((super::mm3(name), menu::Entry { key, name: name.to_owned() }))
        }).collect()
    });
    let Some(e) = models.get(&model) else { return "Street vehicle".into() };
    let mut name = menu::shown(e);
    if name == e.name {
        if let Some(first) = name.get_mut(..1) {
            first.make_ascii_uppercase();
        }
    }
    name
}

fn vehicle(c: &Car) -> Vehicle {
    let plate: String = copy::plate_of(&c.rec).into_iter().take_while(|b| *b != 0)
        .filter(|b| b.is_ascii_graphic() || *b == b' ').map(char::from).collect();
    Vehicle { bay: c.bay, model: c.rec.model, name: model_name(c.rec.model), plate: plate.trim().to_owned() }
}

fn publish(s: &State) {
    lotlist::publish(Inventory { bays: s.bays, cars: s.cars.iter().map(vehicle).collect(), marked: s.marked });
}

fn mark(s: &mut State, requested: &Vehicle) -> String {
    let Some(c) = s.cars.iter().find(|c| c.bay == requested.bay && c.rec.model == requested.model && vehicle(c).plate == requested.plate) else {
        return "That vehicle is no longer in this bay.".into();
    };
    let number = c.bay + 1;
    if s.marked == Some(c.bay) {
        s.marked = None;
        format!("Bay {number} unmarked.")
    } else {
        s.marked = Some(c.bay);
        format!("Bay {number} marked at Vice Dock.")
    }
}

/// The title's garage sprite. The map thread reads the same snapshot as
/// the phone so that it never has to lock the lot while holding the map.
pub(crate) fn marked_bay() -> Option<crate::shopmap::Want> {
    let inv = lotlist::inventory();
    let n = inv.marked?;
    if !crate::modsave::ready() || n >= inv.bays || !inv.cars.iter().any(|c| c.bay == n) {
        return None;
    }
    let [x, y, z, _] = bay(n);
    Some(crate::shopmap::Want { key: LOT, at: [x, y, z], sprite: 0x79b2_3f08, label: 0 })
}

pub(crate) fn marked_name() -> Option<String> {
    let inv = lotlist::inventory();
    let n = inv.marked?;
    let c = inv.cars.iter().find(|c| c.bay == n)?;
    Some(format!("Bay {} · {}", c.number(), c.name))
}

pub(crate) fn is_ours(key: u32) -> bool {
    key == LOT || key == MORE
}

pub(crate) fn rows() -> Vec<menu::Entry> {
    vec![menu::Entry { key: LOT, name: "  Parking lot".to_owned() }, menu::Entry { key: MORE, name: "  Parking lot: 50 more bays".to_owned() }]
}

/// The page a row is a button of, its name, its text.
pub(crate) fn detail(key: u32) -> Option<(Option<u32>, String, String)> {
    match key {
        LOT => Some((None, "Parking lot".to_owned(), "Street vehicles only at Vice Dock. Vehicles in My Vehicles cannot be parked here.".to_owned())),
        MORE => Some((Some(LOT), "50 more bays".to_owned(), "Adds 50 bays to your parking lot, up to 100.".to_owned())),
        _ => None,
    }
}

pub(crate) fn price_of(key: u32) -> Option<u32> {
    match key {
        LOT => Some(shopconfig::money(K::PARKING_LOT)),
        MORE => Some(shopconfig::money(K::PARKING_LOT_EXPANSION)),
        _ => None,
    }
}

fn current_price(more: bool) -> u32 {
    if menu::free() || std::env::var("LARP_LOT_FREE").as_deref() == Ok("1") {
        0
    } else {
        price_of(if more { MORE } else { LOT }).expect("a lot price")
    }
}

fn asking_price(more: bool) -> String {
    match current_price(more) {
        0 => "Free".to_owned(),
        price => money(i64::from(price)),
    }
}

/// The rows' live state and the keys to hide.
pub(crate) fn live() -> (Vec<(u32, menu::Live)>, Vec<u32>) {
    let Ok(mut g) = STATE.try_lock() else {
        let loading = menu::Live { disabled: true, tag: Some("Loading".into()), ..Default::default() };
        return (vec![(LOT, loading)], vec![MORE]);
    };
    let s = g.get_or_insert_with(State::new);
    let ready = crate::modsave::ready();
    publish(s);
    let mut live = Vec::new();
    let mut hidden = Vec::new();
    if s.bays == 0 {
        let lines = vec!["50 bays. Parked vehicles keep their paint, parts and plate.".to_owned()];
        let price = asking_price(false);
        let button = if price == "Free" { "Get it free".into() } else { "Buy".into() };
        let l = menu::Live { lines, button: Some(button), price: Some(price), tag: (!ready).then(|| "Loading".into()), disabled: !ready, ..Default::default() };
        live.push((LOT, l));
        hidden.push(MORE);
    } else {
        let lines = vec![
            format!("{} of {} bays used.", s.cars.len(), s.bays),
            "To park: drive in, stop and hold Y.".to_owned(),
            "To take a vehicle out: get in it.".to_owned(),
        ];
        live.push((LOT, menu::Live { lines, tag: Some("Owned".into()), price: Some("Owned".into()), button: Some("View parked vehicles".into()), disabled: !ready, ..Default::default() }));
        if s.bays < MOST {
            let price = asking_price(true);
            let button = if price == "Free" { "Add 50 bays free".into() } else { format!("Add 50 bays for {price}") };
            live.push((MORE, menu::Live { button: Some(button), price: Some(price), disabled: !ready, ..Default::default() }));
        } else {
            hidden.push(MORE);
        }
    }
    (live, hidden)
}

/// The menu asked for row `key`.
pub(crate) fn ask(key: u32) {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let s = g.get_or_insert_with(State::new);
    if !crate::modsave::ready() {
        menu::status("Nothing done. Wait until the game has loaded.");
        return;
    }
    if s.asked.is_some() || s.job.is_some() {
        menu::status("Not bought. Another payment is in progress. Try again in a moment.");
        return;
    }
    match key {
        LOT if s.bays == 0 => {
            s.asked = Some(Asked::Buy);
            menu::status_args("Parking lot. {0}.", &[&asking_price(false)]);
        }
        LOT => menu::status_args("You own the parking lot: {0} of {1} bays used.", &[&s.cars.len(), &s.bays]),
        MORE if s.bays == 0 => menu::status("Buy the parking lot first."),
        MORE if s.bays >= MOST => menu::status_args("Your parking lot has {0} bays, the most it can have.", &[&MOST]),
        MORE => {
            s.asked = Some(Asked::More);
            menu::status_args("Adding 50 bays. {0}.", &[&asking_price(true)]);
        }
        _ => {}
    }
}

// ---------------------------------------------------------------------------
// The hook's script thread: payments, the line, the prompt, test asks.

/// On the hook's calls (the shop's tick).
pub(crate) fn tick(image: usize, original: usize) {
    if image == 0 || original == 0 {
        return;
    }
    let Ok(mut g) = STATE.try_lock() else { return };
    let s = g.get_or_insert_with(State::new);
    let now = s.ms();
    if now < s.hook_at {
        return;
    }
    s.hook_at = now + if s.job.is_some() { 5 } else { 100 };
    if s.notice.as_ref().is_some_and(|n| n.1.elapsed() >= Duration::from_secs(6)) {
        s.notice = None;
    }
    if s.notice.is_none() && !s.notices.is_empty() {
        s.notice = Some((s.notices.remove(0), Instant::now()));
    }
    if !crate::modsave::ready() || menu::world_ms().is_none() {
        crate::shopprompt::offer(Source::Lot, s.notice.as_ref().map(|n| (0.0, n.0.clone())));
        return;
    }
    if let Some(requested) = lotlist::take_request() {
        let text = mark(s, &requested);
        publish(s);
        crate::shopmap::refresh();
        menu::status(text);
    }
    // SAFETY: on the hook's script thread inside a native call, throughout.
    unsafe {
        let me = call(original, &[]);
        let me = [me[0], me[1]];
        if me == [0, 0] {
            return;
        }
        let at = super::unplace(&call(image + GET_COORDS, &[me[0], me[1], 1]));
        // The line: a notice, else the lot's prompt where he is.
        let mut line = s.notice.as_ref().map(|n| (0.0, n.0.clone()));
        if line.is_none() && on_lot(at) {
            let in_car = call(image + IN_ANY_VEHICLE, &[me[0], me[1], 0, 0, 0])[0] & 0xff != 0;
            if s.bays == 0 {
                if !in_car && dist2(at, middle()) < 40.0 {
                    line = Some((dist2(at, middle()), format!("Parking lot for street vehicles. {} in PandaMart.", asking_price(false))));
                }
            } else if in_car && s.park.is_none() {
                let v = call(image + VEHICLE_USING, &[me[0], me[1], 0]);
                let driver = call(image + PED_IN_SEAT, &[v[0], v[1], u64::from(u32::MAX)]);
                let speed = f32::from_bits(call(image + SPEED, &[v[0], v[1]])[0] as u32);
                if [driver[0], driver[1]] == [me[0], me[1]] && speed < 1.0 {
                    let (inv, g) = tie(image, [v[0], v[1]]);
                    let text = if registered(inv, g) {
                        "Street vehicles only. This vehicle stays in My Vehicles.".to_owned()
                    } else if s.cars.len() >= s.bays {
                        format!("Your parking lot is full ({} of {}).", s.cars.len(), s.bays)
                    } else {
                        "Hold Y   Park this vehicle here".to_owned()
                    };
                    line = Some((0.5, text));
                }
            }
        }
        if line.is_none() {
            if let Some(n) = s.marked {
                let [x, y, z, _] = bay(n);
                let metres = dist2(at, [x, y, z]);
                if metres < 65.0 && (at[2] - z).abs() < 8.0 {
                    let number = n + 1;
                    let text = if metres < 2.0 {
                        format!("Bay {number}. Get in to take the vehicle out.")
                    } else {
                        format!("Bay {number} · {metres:.0} m")
                    };
                    line = Some((metres, text));
                }
            }
        }
        crate::shopprompt::offer(Source::Lot, line);
        if crate::shopprompt::pressed(Source::Lot) && s.bays > 0 && s.park.is_none() {
            s.asks.push(("park".into(), 0, false));
        }
        // Test asks, through the menu as the phone would.
        if let Some(n) = s.asks.iter().position(|a| !a.2 && !a.0.starts_with("do:") && crate::shopgoto::due(a.1, now)) {
            s.asks[n].2 = true;
            let what = s.asks[n].0.clone();
            tracing::info!("lot: asked: {what}");
            match what.as_str() {
                "buy" => {
                    drop(g);
                    menu::ask(LOT);
                    return;
                }
                "more" => {
                    drop(g);
                    menu::ask(MORE);
                    return;
                }
                _ => {}
            }
            // park and take<n> are done on the maker thread.
            s.asks.push((format!("do:{what}"), 0, false));
            s.asks[n].2 = true;
        }
        money_step(image, me, s);
    }
}

/// Starts an asked purchase and settles one that ended.
///
/// # Safety
/// As `call`, on the hook's script thread.
unsafe fn money_step(image: usize, me: [u64; 2], s: &mut State) {
    // SAFETY: by contract, throughout.
    unsafe {
        if let Some((ticket, price, more)) = s.job {
            let Some(o) = crate::shopmoney::take(ticket) else { return };
            s.job = None;
            if o.charged() {
                s.bought(more);
                tracing::info!("lot: {} for {}: cash {} -> {}; {} bays", if more { "50 bays added" } else { "the parking lot bought" }, money(i64::from(price)), money(o.before), money(o.after), s.bays);
                s.say(if more { format!("Added 50 bays for {}. Your parking lot has {} bays.", money(i64::from(price)), s.bays) } else { format!("The parking lot is now yours, for {}. Drive in, stop and hold Y to park.", money(i64::from(price))) });
            } else {
                tracing::warn!("lot: not bought: {o:?}");
                menu::status_args("Not bought: {0}. Nothing was taken.", &[&o.why()]);
            }
            return;
        }
        let Some(asked) = s.asked.take() else { return };
        let more = matches!(asked, Asked::More);
        let price = current_price(more);
        if price == 0 {
            s.bought(more);
            s.say(format!("No charge. Your parking lot has {} bays.", s.bays));
            return;
        }
        let inventory = call(image + INVENTORY_OF_PED, &[me[0], me[1]])[0] as u32;
        match crate::shopmoney::start(image, inventory, Ask::Charge(price), "the parking lot") {
            Ok(ticket) => s.job = Some((ticket, price, more)),
            Err(why) => menu::status_args("Not bought. {0}", &[&why]),
        }
    }
}

// ---------------------------------------------------------------------------
// The maker thread: park, take out, make and remove the cars.

/// The vehicle's inventory tie (as the copy module reads it).
///
/// # Safety
/// As `call`.
pub(crate) unsafe fn tie(image: usize, v: [u64; 2]) -> (u32, [u32; 4]) {
    // SAFETY: by contract.
    unsafe { copy::tie_of(image, v) }
}

/// What makes a parked car's record: its look (no game stored state: the
/// title's list of detailed states is the game's, 49 at most) and its fuel.
///
/// # Safety
/// As `call`; `v` live.
unsafe fn look(image: usize, v: [u64; 2]) -> Option<Record> {
    // SAFETY: by contract.
    unsafe {
        let model = call(image + ENTITY_MODEL, &[v[0], v[1]])[0];
        let mut r = copy::record_of(image, v, model)?;
        r.fuel = copy::fuel_now(image, v);
        Some(r)
    }
}

/// On the rooms' maker thread, each of its ticks.
///
/// # Safety
/// As `call`, on the rooms' maker thread.
pub(in crate::shoprooms) unsafe fn maker_tick(image: usize, native: usize, me: [u64; 2], now: u64) {
    let Ok(mut g) = STATE.try_lock() else { return };
    let s = g.get_or_insert_with(State::new);
    if !crate::modsave::ready() || s.bays == 0 {
        return;
    }
    // SAFETY: by contract, throughout.
    unsafe {
        let inventory = call(image + INVENTORY_OF_PED, &[me[0], me[1]])[0] as u32;
        if s.check {
            s.check = false;
            check_load(image, inventory, s);
        }
        s.out.retain(|o| o.2.elapsed() < OUT_KEPT);
        let at = super::unplace(&call(image + GET_COORDS, &[me[0], me[1], 1]));
        // Asks done here.
        if let Some(n) = s.asks.iter().position(|a| !a.2 && a.0.starts_with("do:")) {
            s.asks[n].2 = true;
            let what = s.asks[n].0[3..].to_owned();
            if what == "park" {
                park_start(image, me, inventory, s, now);
            } else if let Some(m) = what.strip_prefix("car:") {
                s.drives += 1;
                let key = super::mm3(&m.to_ascii_lowercase());
                call(image + REQUEST_MODEL, &[key]);
                s.drive = Some(Drive { key, n: s.drives, step: 0, since: now, task: 0, holder: [0; 4], car: [0; 2] });
            } else if let Some(b) = what.strip_prefix("enter:").and_then(|m| {
                let key = super::mm3(&m.to_ascii_lowercase());
                s.cars.iter().find(|c| c.rec.model == key).map(|c| c.bay)
            }).or_else(|| what.strip_prefix("enter").and_then(|x| x.parse::<usize>().ok())) {
                match s.cars.iter().find(|c| c.bay == b).and_then(|c| c.made) {
                    Some(h) => {
                        call(image + FREEZE, &[h[0], h[1], 0]);
                        call(image + INTO_VEHICLE, &[me[0], me[1], h[0], h[1], u64::from(u32::MAX)]);
                        tracing::info!("lot: enter{b}: he is put in the car");
                    }
                    None => tracing::warn!("lot: enter{b}: no made car in that bay"),
                }
            } else if let Some(m) = what.strip_prefix("enternear:") {
                let key = super::mm3(&m.to_ascii_lowercase());
                let mut list = super::super::vehicles_near(image, at, 120.0);
                list.retain(|v| v.0 == key);
                list.sort_by(|a, b| dist2(a.1, at).total_cmp(&dist2(b.1, at)));
                match list.first() {
                    Some(&(_, p, e)) => {
                        let h = super::super::entity_handle(image, e);
                        let (inv, g) = tie(image, h);
                        call(image + INTO_VEHICLE, &[me[0], me[1], h[0], h[1], u64::from(u32::MAX)]);
                        // Match stretch's stock driver on the private wheel comparison.
                        if m == "furia" && super::super::switch("LARP_FURIA_HUBS").as_deref() == Some("1")
                            && image + super::ENGINE_ON != 0
                        {
                            call(image + super::ENGINE_ON, &[h[0], h[1], 1, 1, 0]);
                            tracing::info!("lot: Furia matched engine start {:x}:{:x}", h[0], h[1]);
                        }
                        tracing::info!("lot: enternear:{m}: he is put in the one at ({:.1} {:.1} {:.1}), {:.0} m away, tied to {inv:#x} {}", p[0], p[1], p[2], dist2(p, at), guid(g));
                    }
                    None => tracing::warn!("lot: enternear:{m}: none within 120 m"),
                }
            } else if let Some(p) = what.strip_prefix("carto:") {
                // The car he is in put at x,y,z facing h (a garage door).
                let v: Vec<f32> = p.split([',', '/']).filter_map(|x| x.trim().parse().ok()).collect();
                if v.len() >= 4 && call(image + IN_ANY_VEHICLE, &[me[0], me[1], 0, 0, 0])[0] & 0xff != 0 {
                    let c = call(image + VEHICLE_USING, &[me[0], me[1], 0]);
                    let q = super::place([v[0], v[1], v[2] + 0.3]);
                    call(image + super::REQUEST_COLLISION, &[q[0], q[1]]);
                    call(image + super::SET_COORDS_NO_OFFSET, &[c[0], c[1], q[0], q[1], 0, 0, 0, 0]);
                    let rot = super::place([0.0, 0.0, v[3].to_radians()]);
                    call(image + super::SET_ROTATION, &[c[0], c[1], rot[0], rot[1], 2, 1]);
                    tracing::info!("lot: carto: his car put at ({:.1} {:.1} {:.1}) heading {:.0}", v[0], v[1], v[2], v[3]);
                } else {
                    tracing::warn!("lot: carto: not in a car");
                }
            } else if what == "custom" {
                // The car he is in customised as the test's own cars are.
                if call(image + IN_ANY_VEHICLE, &[me[0], me[1], 0, 0, 0])[0] & 0xff != 0 {
                    let c = call(image + VEHICLE_USING, &[me[0], me[1], 0]);
                    let c = [c[0], c[1]];
                    let (n, changed, _) = copy::customise_parts(image, c, "custom");
                    let ok = copy::plate_put(image, c, b"LOTBUF  ");
                    copy::dirt_put(image, c, 0.3);
                    tracing::info!("lot: custom: {changed} of {n} slots customised, plate LOTBUF put {ok}, dirt 0.3");
                }
            } else if what == "leave" {
                call(image + LEAVE_ANY_VEHICLE, &[me[0], me[1], 0, 0]);
                tracing::info!("lot: leave: he gets out");
            } else if let Some(m) = what.strip_prefix("getin:") {
                // He walks to the nearest such car and gets in as in play.
                let key = super::mm3(&m.to_ascii_lowercase());
                let mut list = super::super::vehicles_near(image, at, 60.0);
                list.retain(|v| v.0 == key);
                list.sort_by(|a, b| dist2(a.1, at).total_cmp(&dist2(b.1, at)));
                if let Some(&(_, p, e)) = list.first() {
                    let h = super::super::entity_handle(image, e);
                    call(image + ENTER_VEHICLE, &[me[0], me[1], h[0], h[1], 10_000, u64::from(u32::MAX), u64::from(1.0f32.to_bits()), 1]);
                    tracing::info!("lot: getin:{m}: he walks to the one at ({:.1} {:.1}), {:.0} m away", p[0], p[1], dist2(p, at));
                } else {
                    tracing::warn!("lot: getin:{m}: none within 60 m");
                }
            } else if what == "visit" {
                // The garage of the last take-out: he is put inside it.
                match s.last_garage.and_then(|(prop, _)| crate::shopentry::WAYS.iter().find(|w| w.key == prop)) {
                    Some(w) => {
                        let q = super::place([w.interior[0], w.interior[1], w.interior[2] + 0.5]);
                        call(image + SET_COORDS, &[me[0], me[1], q[0], q[1], 0, 0, 0, 0, 0]);
                        tracing::info!("lot: visit: he is put inside {} at ({:.1} {:.1} {:.1})", w.name, w.interior[0], w.interior[1], w.interior[2]);
                    }
                    None => tracing::warn!("lot: visit: no garage known ({:?})", s.last_garage),
                }
            } else if let Some(m) = what.strip_prefix("count:") {
                let key = super::mm3(&m.to_ascii_lowercase());
                let list: Vec<String> = super::super::vehicles_near(image, at, 400.0).into_iter().filter(|v| v.0 == key).map(|(_, p, e)| {
                    let h = super::super::entity_handle(image, e);
                    let (inv, g) = tie(image, h);
                    format!("({:.1} {:.1} {:.1}) {:.0} m, tied {inv:#x} {}", p[0], p[1], p[2], dist2(p, at), guid(g))
                }).collect();
                let detail = items_detail(image, inventory, crate::shop::spec_item_of(m).unwrap_or(0));
                tracing::info!("lot: count:{m}: {} within 400 m of him: {}; its items in the inventory: {}", list.len(), list.join("; "), detail);
            } else if let Some(n) = what.strip_prefix("fill").and_then(|x| x.parse::<usize>().ok()) {
                let looks: Vec<Record> = s.cars.iter().map(|c| c.rec.clone()).collect();
                let mut added = 0;
                for k in 0..n {
                    let Some(rec) = looks.get(k % looks.len().max(1)).cloned() else { break };
                    let Some(b) = (0..s.bays).find(|b| !s.cars.iter().any(|c| c.bay == *b)) else { break };
                    s.cars.push(Car { bay: b, rec, own: None, made: None, loose: false });
                    added += 1;
                }
                write_now(s, None);
                tracing::info!("lot: fill{n}: {added} records added (copies of {} parked looks); {} parked", looks.len(), s.cars.len());
            } else if let Some(b) = what.strip_prefix("take").and_then(|x| x.parse::<usize>().ok()) {
                if let Some(i) = s.cars.iter().position(|c| c.bay == b && c.made.is_some()) {
                    let car = s.cars.remove(i);
                    take_start(image, inventory, s, car, now);
                } else {
                    tracing::warn!("lot: take{b}: no made car in that bay");
                }
            }
        }
        if s.drive.is_some() {
            drive_step(image, native, me, s, now);
        }
        if s.park.is_some() {
            park_step(image, me, s, now);
            return;
        }
        if s.take.is_some() {
            take_step(image, s, now);
        }
        // He got into a parked car: it is taken out.
        let in_car = call(image + IN_ANY_VEHICLE, &[me[0], me[1], 0, 0, 0])[0] & 0xff != 0;
        if in_car && s.take.is_none() {
            if let Some(i) = s.cars.iter().position(|c| c.made.is_some_and(|h| call(image + PED_IN_VEHICLE, &[me[0], me[1], h[0], h[1], 0, 0, 0])[0] & 0xff != 0)) {
                let car = s.cars.remove(i);
                take_start(image, inventory, s, car, now);
            }
        }
        s.inside = None;
        // Loose when he is near (doors open to him), frozen again when he goes.
        for c in s.cars.iter_mut() {
            let Some(h) = c.made else { continue };
            let p = bay(c.bay);
            let near = dist2([p[0], p[1], p[2]], at) < NEAR_CAR;
            if near != c.loose {
                c.loose = near;
                call(image + FREEZE, &[h[0], h[1], u64::from(!near)]);
            }
        }
        // The cars the game makes for taken-out items (a Request, a garage, a
        // load) given their record's look.
        if !s.watch.is_empty() {
            watch_step(image, inventory, me, s, at, now);
        }
        // No new parked street cars while he is near (the bays are ours).
        if dist2(at, middle()) < COME {
            call(image + PARKED_DENSITY, &[u64::from(0.0f32.to_bits())]);
        }
        make_step(image, native, s, at, now);
    }
}

/// A street car parked in bay `k` removed before a lot car is put there:
/// only one that is not `keep` (the car being parked) nor near it, no
/// mission's, tied to no inventory (ids 0xc000_00xx), with nobody in the
/// driver's seat. How many were removed.
///
/// # Safety
/// As `call`, on the maker thread.
unsafe fn clear_bay(image: usize, k: usize, keep: [u64; 2]) -> usize {
    let p = bay(k);
    let mut n = 0;
    // SAFETY: by contract, throughout.
    unsafe {
        let kept = (keep != [0; 2]).then(|| super::unplace(&call(image + GET_COORDS, &[keep[0], keep[1], 1])));
        for (model, at, e) in super::super::vehicles_near(image, [p[0], p[1], p[2]], 2.6) {
            let h = super::super::entity_handle(image, e);
            if h == [0; 2] || h == keep || kept.is_some_and(|q| dist2(q, at) < 1.0) || call(image + IS_MISSION, &[h[0], h[1]])[0] & 0xff != 0 || tie(image, h).0 & 0xf000_0000 == 0xc000_0000 {
                continue;
            }
            let d = call(image + PED_IN_SEAT, &[h[0], h[1], u64::from(u32::MAX)]);
            if d[0] != 0 || d[1] != 0 {
                continue;
            }
            call(image + MISSION_ENTITY, &[h[0], h[1], 1, 1]);
            let mut hh = h;
            call(image + DELETE_VEHICLE, &[hh.as_mut_ptr() as u64]);
            tracing::info!("lot: bay {k}: a street car ({model:#018x}) at ({:.1} {:.1}) removed", at[0], at[1]);
            n += 1;
        }
    }
    n
}

/// The taken-out looks: every 10 s those whose item is gone are dropped;
/// every second the cars within 150 m tied to a watched item are checked
/// once each, and one that differs is given the record's look.
///
/// # Safety
/// As `call`, on the maker thread.
unsafe fn watch_step(image: usize, inventory: u32, me: [u64; 2], s: &mut State, at: [f32; 3], now: u64) {
    // SAFETY: by contract, throughout.
    unsafe {
        if now >= s.tidy_at {
            s.tidy_at = now + 10_000;
            let before = s.watch.len();
            s.watch.retain(|w| crate::shop::get_item(image, inventory, w.0).is_some());
            if s.watch.len() != before {
                tracing::info!("lot: {} taken-out looks dropped (their items are gone); {} kept", before - s.watch.len(), s.watch.len());
                write_now(s, None);
            }
            s.checked.retain(|h| call(image + super::DOES_EXIST, &[h[0], h[1]])[0] & 0xff != 0);
            // A take-out's car he left 300 m behind is let go to the game.
            let mut keep = Vec::new();
            for (g, c) in std::mem::take(&mut s.copies) {
                if call(image + super::DOES_EXIST, &[c[0], c[1]])[0] & 0xff == 0 {
                    continue;
                }
                let p = super::unplace(&call(image + GET_COORDS, &[c[0], c[1], 1]));
                let his = call(image + PED_IN_VEHICLE, &[me[0], me[1], c[0], c[1], 1, 0, 0])[0] & 0xff != 0;
                if !his && dist2(p, at) > 300.0 {
                    let mut cc = c;
                    call(image + VEHICLE_RELEASE, &[cc.as_mut_ptr() as u64]);
                    tracing::info!("lot: the take-out's car for item {} let go ({:.0} m away)", guid(g), dist2(p, at));
                    continue;
                }
                keep.push((g, c));
            }
            s.copies = keep;
        }
        if let Some(mut f) = s.fix.take() {
            if now < f.since {
                s.fix = Some(f);
                return;
            }
            if call(image + super::DOES_EXIST, &[f.car[0], f.car[1]])[0] & 0xff == 0 {
                tracing::warn!("lot: the car for item {} went before its look was given", guid(f.guid));
                return;
            }
            match f.step {
                0 => match copy::restore_round(image, f.car, &f.rec, &mut f.round, &mut f.last, &mut f.stuck) {
                    copy::Round::Again => f.since = now + 500,
                    copy::Round::Done(_) => f.step = 1,
                },
                _ => {
                    copy::finish_pub(image, f.car, &f.rec);
                    f.finishes += 1;
                    f.since = now + 500;
                    let d = look(image, f.car).map(|r| copy::differences(&f.rec, &r)).unwrap_or_default();
                    if !d.is_empty() && f.finishes < 40 {
                        s.fix = Some(f);
                        return;
                    }
                    tracing::info!("lot: the car for item {} given its look: {} differences{}", guid(f.guid), d.len(), if d.is_empty() { String::new() } else { format!(": {}", d.join("; ")) });
                    s.checked.push(f.car);
                    return;
                }
            }
            s.fix = Some(f);
            return;
        }
        if now < s.scan_at {
            return;
        }
        s.scan_at = now + 1000;
        for (_, p, e) in super::super::vehicles_near(image, at, 150.0) {
            let h = super::super::entity_handle(image, e);
            if h == [0; 2] || s.checked.contains(&h) {
                continue;
            }
            let (inv, g) = tie(image, h);
            if inv != inventory {
                continue;
            }
            let Some(rec) = s.watch.iter().find(|w| w.0 == g).map(|w| w.1.clone()) else { continue };
            // The game made its own car for the item: the one the take-out
            // gave him goes (unless he sits in it), so one car stands for it.
            if let Some(i) = s.copies.iter().position(|c| c.0 == g && c.1 != h) {
                let c = s.copies[i].1;
                let alive = call(image + super::DOES_EXIST, &[c[0], c[1]])[0] & 0xff != 0;
                let his = alive && me != [0; 2] && call(image + PED_IN_VEHICLE, &[me[0], me[1], c[0], c[1], 1, 0, 0])[0] & 0xff != 0;
                if alive && !his {
                    call(image + MISSION_ENTITY, &[c[0], c[1], 1, 1]);
                    let mut cc = c;
                    call(image + DELETE_VEHICLE, &[cc.as_mut_ptr() as u64]);
                    let gone = call(image + super::DOES_EXIST, &[c[0], c[1]])[0] & 0xff == 0;
                    tracing::info!("lot: the game made its own car for item {}: the take-out's car removed: {gone}", guid(g));
                } else {
                    tracing::info!("lot: the game made its own car for item {}; the take-out's car exists {alive}, he is in it {his}", guid(g));
                }
                s.copies.remove(i);
            }
            let now_look = look(image, h);
            let d = now_look.as_ref().map(|r| copy::differences(&rec, r)).unwrap_or_default();
            if d.is_empty() {
                tracing::info!("lot: the car for item {} at ({:.1} {:.1} {:.1}) has its look: 0 differences", guid(g), p[0], p[1], p[2]);
                s.checked.push(h);
                continue;
            }
            tracing::info!("lot: the car for item {} at ({:.1} {:.1} {:.1}): {} differences ({}); its look given", guid(g), p[0], p[1], p[2], d.len(), d.iter().map(|x| x.chars().take(60).collect::<String>()).collect::<Vec<_>>().join("; "));
            s.fix = Some(Fix { car: h, guid: g, rec, step: 0, since: now, round: 0, last: (0, 0), stuck: 0, finishes: 0 });
            return;
        }
    }
}

/// After a load: a parked car whose old item is in the inventory is dropped
/// (the save holds it); a car taken out whose new item is not is back.
///
/// # Safety
/// As `call`.
unsafe fn check_load(image: usize, inventory: u32, s: &mut State) {
    // SAFETY: by contract.
    unsafe {
        let before = s.cars.len();
        let mut dropped = Vec::new();
        s.cars.retain(|c| {
            let held = c.own.as_ref().is_some_and(|o| crate::shop::get_item(image, inventory, o.guid).is_some());
            if held {
                dropped.push(c.bay);
            }
            !held
        });
        let mut back = Vec::new();
        for (c, new, _) in std::mem::take(&mut s.out) {
            if crate::shop::get_item(image, inventory, new).is_none() && !s.cars.iter().any(|x| x.bay == c.bay) {
                back.push(c.bay);
                s.cars.push(c);
            }
        }
        tracing::info!("lot: the load checked against the inventory: {before} cars read, dropped (their item is in the save) {dropped:?}, back from out (the save has no new item) {back:?}; {} parked", s.cars.len());
    }
}

fn registered(inv: u32, guid: [u32; 4]) -> bool {
    inv & 0xf000_0000 == 0xc000_0000 && guid != [0; 4]
}

/// Starts a park: checks, the record written and verified.
///
/// # Safety
/// As `call`, on the maker thread.
unsafe fn park_start(image: usize, me: [u64; 2], inventory: u32, s: &mut State, now: u64) {
    // SAFETY: by contract, throughout.
    unsafe {
        if call(image + IN_ANY_VEHICLE, &[me[0], me[1], 0, 0, 0])[0] & 0xff == 0 {
            s.say("Get in a vehicle to park it here.".into());
            return;
        }
        let v = call(image + VEHICLE_USING, &[me[0], me[1], 0]);
        let v = [v[0], v[1]];
        let at = super::unplace(&call(image + GET_COORDS, &[v[0], v[1], 1]));
        if !on_lot(at) {
            s.say("Drive into your parking lot to park.".into());
            return;
        }
        let model = call(image + ENTITY_MODEL, &[v[0], v[1]])[0];
        if crate::shopphone::aircraft_model(model) || KIND_QUESTIONS.iter().any(|q| call(image + *q, &[model])[0] & 0xff != 0) {
            s.say("Boats and aircraft cannot be parked here.".into());
            return;
        }
        if s.cars.iter().any(|c| c.made == Some(v)) {
            return;
        }
        let Some(b) = s.free_bay(at) else {
            s.say(format!("Your parking lot is full ({} of {}).", s.cars.len(), s.bays));
            return;
        };
        if s.dir.is_none() {
            s.say("Not parked. Save the game once, then park here.".into());
            return;
        }
        let Some(rec) = look(image, v) else {
            s.say("Not parked. The vehicle could not be read.".into());
            return;
        };
        // A registered car: its item in his inventory.
        let (inv, g) = tie(image, v);
        let mut own = None;
        let tied = registered(inv, g);
        if tied {
            // The lead's (c), after runs 923-925: a car he owns is never parked.
            // Taken out in the same session it left an untied copy the game
            // would not let us delete, beside the car the game made for its item.
            tracing::info!("lot: park refused: the car is registered (inventory {inv:#x} item {}): owned cars stay in My Vehicles", guid(g));
            s.say("Not parked. Only vehicles you do not own can be parked. This one stays in My Vehicles.".into());
            return;
        }
        if tied && (inv != inventory || crate::shop::get_item(image, inventory, g).is_none()) {
            // Registered, but not to him or its item not found: never parked
            // as a street car (it would stay in My Vehicles too).
            tracing::warn!("lot: park refused: the car is tied to inventory {inv:#x} item {} (his inventory {inventory:#x}); the item found {}", guid(g), crate::shop::get_item(image, inventory, g).is_some());
            s.say("Not parked. This vehicle is registered, but its record was not found. Nothing changed.".into());
            return;
        }
        if tied {
            if let Some(item) = crate::shop::get_item(image, inventory, g) {
                // Its personal-vehicle flag (run 916: a garage car he requested
                // is under personal storage with the flag, as his own car is).
                let gbuf = [g[0], g[1], g[2], g[3], 0, 0, 0, 0];
                let personal = call(image + IS_PERSONAL, &[u64::from(inventory), gbuf.as_ptr() as u64])[0] & 0xff != 0;
                // Nothing is removed that cannot be given back (the lead): its
                // return needs a free garage spot.
                if std::env::var("LARP_LOT_RETURN").as_deref() != Ok("personal") && crate::shop::free_garage_spot(image, inventory).is_none() {
                    tracing::info!("lot: park refused: no free garage spot to return item {} to", guid(g));
                    s.say("No free garage spot to return this car to. Free one first.".into());
                    return;
                }
                let kids = crate::shop::children(image, inventory, g);
                let held: usize = kids.iter().map(|k| crate::shop::children(image, inventory, k.guid).len()).sum();
                if held > 0 {
                    tracing::info!("lot: park refused: the item {} has {held} things under its {} children (the trunk)", guid(g), kids.len());
                    s.say("Not parked. Empty the trunk first: the parking lot does not keep what is in a trunk.".into());
                    return;
                }
                own = Some(Own { item: item.id, guid: g, parent: item.parent, slot: item.slot, data: crate::shop::data_of(image, inventory, g), personal });
            }
        }
        let car = Car { bay: b, rec: rec.clone(), own: own.clone(), made: None, loose: false };
        if !write_now(s, Some(&car)) {
            s.say("Not parked. The parking lot's file could not be written. Nothing changed.".into());
            return;
        }
        tracing::info!("lot: park: bay {b}, model {:#018x}, {} items, plate {:?}, registered {}", rec.model, rec.items.len(), String::from_utf8_lossy(&copy::plate_of(&rec)), own.as_ref().map_or_else(|| "no".to_owned(), |o| format!("yes, item {:08x} {} under {} slot {:08x}, personal flag {}, {} children, data {:x?}", o.item, guid(o.guid), guid(o.parent), o.slot, o.personal, crate::shop::children(image, inventory, o.guid).len(), o.data)));
        let mut p = Park { car: v, rec, own, bay: b, step: 0, request: 0, since: now, inventory };
        if let Some(o) = &p.own {
            p.request = call(image + crate::shop::REMOVE_REQUEST, &[u64::from(inventory), crate::shop::remove_struct(o.item, o.guid, 1, REMOVED) as u64])[0] & 0xffff_ffff;
            tracing::info!("lot: park: the game's remove request {:#x} for item {}", p.request, guid(o.guid));
        } else {
            p.step = 1;
        }
        s.park = Some(p);
    }
}

/// The park's next step.
///
/// # Safety
/// As `call`, on the maker thread.
unsafe fn park_step(image: usize, me: [u64; 2], s: &mut State, now: u64) {
    let Some(mut p) = s.park.take() else { return };
    // SAFETY: by contract, throughout.
    unsafe {
        match p.step {
            // The remove request's end: the item must be gone.
            0 => {
                let end = crate::shopmoney::request_end(image, p.inventory, p.request);
                let ended = matches!(end, Some((5 | 6, _))) || end.is_none() && now > p.since + 1500;
                if !ended && now < p.since + 10_000 {
                    s.park = Some(p);
                    return;
                }
                let o = p.own.clone().expect("a registered park");
                if crate::shop::get_item(image, p.inventory, o.guid).is_some() {
                    tracing::warn!("lot: park: the remove request {:#x} ended {end:?} but item {} is still there: not parked", p.request, guid(o.guid));
                    write_now(s, None);
                    s.say("Not parked. The game kept the vehicle registered. Nothing changed.".into());
                    return;
                }
                tracing::info!("lot: park: item {} gone (request {:#x} ended {end:?})", guid(o.guid), p.request);
                // Parked again: its new record replaces the taken-out look.
                s.watch.retain(|w| w.0 != o.guid);
                s.copies.retain(|c| c.0 != o.guid);
                // The car's tie to the removed item cleared (the title's own
                // path for a zero GUID).
                let zero = [0u32; 8];
                call(image + SET_ITEM_FOR_ENTITY, &[u64::from(p.inventory), p.car[0], p.car[1], zero.as_ptr() as u64]);
                p.step = 1;
                p.since = now;
                s.park = Some(p);
            }
            // He gets out, and anyone with him (bodyguards).
            1 => {
                call(image + LEAVE_ANY_VEHICLE, &[me[0], me[1], 0, 0]);
                for seat in 0..6u64 {
                    let o = call(image + PED_IN_SEAT, &[p.car[0], p.car[1], seat]);
                    if (o[0] != 0 || o[1] != 0) && [o[0], o[1]] != me {
                        call(image + LEAVE_ANY_VEHICLE, &[o[0], o[1], 0, 0]);
                    }
                }
                p.step = 2;
                p.since = now;
                s.park = Some(p);
            }
            2 => {
                let still = call(image + PED_IN_VEHICLE, &[me[0], me[1], p.car[0], p.car[1], 1, 0, 0])[0] & 0xff != 0;
                if still && now < p.since + 8000 {
                    s.park = Some(p);
                    return;
                }
                if still {
                    // (Never stuck: put beside the car.)
                    tracing::info!("lot: park: still in the car after 8 s: put beside it");
                    call(image + CLEAR_NOW, &[me[0], me[1], 0, 0]);
                    let q = super::unplace(&call(image + GET_COORDS, &[p.car[0], p.car[1], 1]));
                    let d = dir(bay(p.bay)[3] - 90.0);
                    let w = super::place([q[0] + d[0] * 2.5, q[1] + d[1] * 2.5, q[2] + 0.5]);
                    call(image + SET_COORDS, &[me[0], me[1], w[0], w[1], 0, 0, 0, 0, 0]);
                }
                p.step = 3;
                p.since = now + 1500;
                s.park = Some(p);
            }
            // The car into its bay.
            _ => {
                if now < p.since {
                    s.park = Some(p);
                    return;
                }
                clear_bay(image, p.bay, p.car);
                let spot = bay(p.bay);
                settle(image, p.car, spot);
                call(image + SET_INVINCIBLE, &[p.car[0], p.car[1], 1]);
                let car = Car { bay: p.bay, rec: p.rec.clone(), own: p.own.clone(), made: Some(p.car), loose: false };
                let line = format!("Parked in bay {}. Get in it to take it out.", p.bay + 1);
                s.cars.push(car);
                write_now(s, None);
                tracing::info!("lot: parked in bay {}; {} of {} bays used", p.bay, s.cars.len(), s.bays);
                s.say(line);
            }
        }
    }
}

/// Starts a take-out. A street car is a street car again. A registered car
/// is registered again where its item was: a car he drove in (its item in
/// personal storage, as for every car he drives: run 916) into personal
/// storage with its old data and flag, the state the game gives a requested
/// garage car (the lead, 2026-12-13); an item that was in a garage, as the
/// PandaMart delivery registers a bought car, into its old spot if free, else
/// the first free one; with none, he keeps the car, stored nowhere.
///
/// # Safety
/// As `call`.
unsafe fn take_start(image: usize, inventory: u32, s: &mut State, car: Car, now: u64) {
    if car.own.as_ref().is_some_and(|o| crate::shopphone::aircraft_spec(o.item) || crate::shopphone::aircraft_model(car.rec.model)) {
        s.cars.push(car);
        publish(s);
        s.say(crate::shopphone::AIRCRAFT_UNAVAILABLE.into());
        return;
    }
    if s.marked == Some(car.bay) {
        s.marked = None;
        publish(s);
        crate::shopmap::refresh();
    }
    let handle = car.made.unwrap_or([0; 2]);
    // SAFETY: by contract.
    unsafe {
        call(image + FREEZE, &[handle[0], handle[1], 0]);
        call(image + SET_INVINCIBLE, &[handle[0], handle[1], 0]);
        let Some(o) = car.own.clone() else {
            // (No item to tell at a load whether the save has it: not kept as out.)
            let mut h = handle;
            call(image + VEHICLE_RELEASE, &[h.as_mut_ptr() as u64]);
            tracing::info!("lot: taken out of bay {}: not registered, a street car again", car.bay);
            write_now(s, None);
            s.say("Taken out of the parking lot.".into());
            return;
        };
        let storage = crate::shop::personal_storage();
        let old_free = crate::shop::get_item(image, inventory, o.parent).is_some() && !crate::shop::children(image, inventory, o.parent).iter().any(|c| c.slot == o.slot);
        // A car from personal storage goes back into a free garage spot (the
        // state the game gave the Baller in run 918; the lead's (a+), runs
        // 917-918: back in personal storage it was neither listed nor made).
        // LARP_LOT_RETURN=personal: the old way, for tests.
        let to_garage = std::env::var("LARP_LOT_RETURN").as_deref() != Ok("personal");
        let target = if o.parent == storage && to_garage {
            crate::shop::free_garage_spot(image, inventory)
        } else if o.parent == storage {
            Some((storage, if old_free { o.slot } else { crate::shop::storage_slot(o.item) }, 0))
        } else if old_free {
            let property = crate::shop::get_item(image, inventory, o.parent).and_then(|g| crate::shop::get_item(image, inventory, g.parent)).and_then(|h| crate::shop::get_item(image, inventory, h.parent)).map_or(0, |p| p.id);
            Some((o.parent, o.slot, property))
        } else {
            crate::shop::free_garage_spot(image, inventory)
        };
        let Some(target) = target else {
            let mut h = handle;
            call(image + VEHICLE_RELEASE, &[h.as_mut_ptr() as u64]);
            tracing::warn!("lot: take-out of bay {}: no free garage spot: the car is his but stored nowhere", car.bay);
            write_now(s, None);
            s.say("Taken out. Your garages are full, so it is not stored anywhere. Park it here again or free a garage spot.".into());
            return;
        };
        let had: Vec<[u32; 4]> = crate::shop::children(image, inventory, storage).iter().map(|c| c.guid).collect();
        let slot = if target.0 == storage { target.1 } else { crate::shop::storage_slot(o.item) };
        let req = call(image + crate::shop::ADD_REQUEST, &[u64::from(inventory), crate::shop::add_struct_paid(o.item, 1, storage, slot, crate::shop::FREE_KEY, &[]) as u64])[0] & 0xffff_ffff;
        tracing::info!("lot: take-out of bay {}: add request {req:#x} for item {:08x} into personal storage slot {slot:08x}; its place {} slot {:08x} property {:08x} ({})", car.bay, o.item, guid(target.0), target.1, target.2, if target.0 == storage { "personal storage, as before" } else if target.0 == o.parent { "its old garage spot" } else { "the first free garage spot" });
        s.take = Some(Take { car, handle, step: 0, request: req, since: now, inventory, had, new: [0; 4], target });
    }
}

/// The take-out's next step: add, data, move, then the tie.
///
/// # Safety
/// As `call`.
unsafe fn take_step(image: usize, s: &mut State, now: u64) {
    let Some(mut t) = s.take.take() else { return };
    // SAFETY: by contract, throughout.
    unsafe {
        let end = crate::shopmoney::request_end(image, t.inventory, t.request);
        let failed = t.request == 0 || matches!(end, Some((6, _)));
        let done = matches!(end, Some((5, _))) || end.is_none() && now > t.since + 1500;
        if !failed && !done && now < t.since + 15_000 {
            s.take = Some(t);
            return;
        }
        let o = t.car.own.clone().expect("a registered take-out");
        let (garage, slot, property) = t.target;
        if failed || (!done && t.step < 3) {
            tracing::warn!("lot: take-out of bay {}: request {:#x} (step {}) ended {end:?}", t.car.bay, t.request, t.step);
            if t.step == 0 {
                let mut h = t.handle;
                call(image + VEHICLE_RELEASE, &[h.as_mut_ptr() as u64]);
                write_now(s, None);
                s.say("Taken out, but the game did not register it again. It is not stored anywhere.".into());
                return;
            }
        }
        match t.step {
            0 => {
                let new = crate::shop::children(image, t.inventory, crate::shop::personal_storage()).into_iter().find(|c| c.id == o.item && !t.had.contains(&c.guid));
                let Some(new) = new else {
                    tracing::warn!("lot: take-out of bay {}: the add request {:#x} ended {end:?}, no new item", t.car.bay, t.request);
                    let mut h = t.handle;
                    call(image + VEHICLE_RELEASE, &[h.as_mut_ptr() as u64]);
                    write_now(s, None);
                    s.say("Taken out, but the game did not register it again. It is not stored anywhere.".into());
                    return;
                };
                t.new = new.guid;
                // Its old data with the spot's slot (+0x0c) and property (+0x28),
                // as buy_next writes a bought car's; +0x14 (its identity) kept.
                let data: &mut [u64; 14] = Box::leak(Box::new([0u64; 14]));
                let personal = garage == crate::shop::personal_storage();
                match o.data {
                    Some(d) => data.copy_from_slice(&d),
                    None if !personal => {
                        // No data of its own (a personal-storage item): a garage
                        // car's block as buy_next builds a bought car's: the
                        // type from a parked car, its own identity at +0x14,
                        // +0x34 = 1, the look fields zero.
                        if let Some(d) = crate::shop::garage_data_donor(image, t.inventory) {
                            data.copy_from_slice(&d);
                        }
                        data[2] = data[2] & 0xffff_ffff | u64::from(new.guid[3] ^ 0x5bd1_e995) << 32;
                        data[4] = 0;
                        data[6] = 1 << 32;
                        data[7] = 0;
                    }
                    None => {}
                }
                if !personal {
                    data[1] = data[1] & 0xffff_ffff | u64::from(slot) << 32;
                    data[5] = data[5] & !0xffff_ffff | u64::from(property);
                }
                t.request = call(image + crate::shop::EQUIP_REQUEST, &[u64::from(t.inventory), crate::shop::equip_struct(new.guid, if personal { o.personal } else { false }, data.as_ptr() as u64) as u64])[0] & 0xffff_ffff;
                tracing::info!("lot: take-out of bay {}: new item {}; data request {:#x}", t.car.bay, guid(new.guid), t.request);
                t.step = 1;
            }
            1 if garage == crate::shop::personal_storage() => {
                // Already where it belongs: no move.
                t.step = 2;
            }
            1 => {
                t.request = call(image + crate::shop::MOVE_REQUEST_AT, &[u64::from(t.inventory), crate::shop::move_struct_count(t.new, garage, slot, 1) as u64])[0] & 0xffff_ffff;
                tracing::info!("lot: take-out of bay {}: move request {:#x} into {} slot {slot:08x}", t.car.bay, t.request, guid(garage));
                t.step = 2;
            }
            _ => {
                // The script order, as the inventory natives give it (the native
                // turns it into its own).
                let g = [t.new[0], t.new[1], t.new[2], t.new[3], 0, 0, 0, 0];
                call(image + SET_ITEM_FOR_ENTITY, &[u64::from(t.inventory), t.handle[0], t.handle[1], g.as_ptr() as u64]);
                let (inv, tied) = tie(image, t.handle);
                let item = crate::shop::get_item(image, t.inventory, t.new);
                let data = crate::shop::data_of(image, t.inventory, t.new);
                let n = count_items(image, t.inventory, o.item);
                tracing::info!(
                    "lot: take-out of bay {}: registered again: item {} under {} slot {:08x} (asked {} {slot:08x}), data {:x?}, the car tied to {inv:#x} {} ({}); items {:08x} in the inventory: {n}",
                    t.car.bay,
                    guid(t.new),
                    item.map_or_else(|| "-".to_owned(), |i| guid(i.parent)),
                    item.map_or(0, |i| i.slot),
                    guid(garage),
                    data,
                    guid(tied),
                    if tied == t.new { "the new item" } else { "NOT the new item" },
                    o.item
                );
                s.last_garage = Some((property, t.car.rec.model));
                // The car stays ours (a mission entity) until the game makes its
                // own for the item, or he is 300 m from it: run 924, a released
                // car could not be deleted and stayed beside the game's, untied.
                let gbuf = [t.new[0], t.new[1], t.new[2], t.new[3], 0, 0, 0, 0];
                let flag = call(image + IS_PERSONAL, &[u64::from(t.inventory), gbuf.as_ptr() as u64])[0] & 0xff != 0;
                tracing::info!("lot: take-out of bay {}: the new item's personal flag {flag} (before {})", t.car.bay, o.personal);
                // Its look kept by the new item: the cars the game makes for it
                // are given this look (the lead's (a+)).
                s.watch.retain(|w| w.0 != t.new);
                s.watch.push((t.new, t.car.rec.clone()));
                s.copies.retain(|c| c.0 != t.new);
                s.copies.push((t.new, t.handle));
                s.checked.push(t.handle);
                s.out.push((t.car, t.new, Instant::now()));
                write_now(s, None);
                s.say(if garage == crate::shop::personal_storage() { "Taken out of the parking lot. It is registered to you again.".into() } else { "Taken out of the parking lot. It is in My Vehicles again, under Garage.".into() });
                return;
            }
        }
        t.since = now;
        s.take = Some(t);
    }
}

/// Each item `id` in the inventory: GUID, parent, slot, personal flag,
/// children (for the tests).
///
/// # Safety
/// As `call`.
unsafe fn items_detail(image: usize, inventory: u32, id: u32) -> String {
    // SAFETY: by contract.
    unsafe {
        let mut top = crate::shop::personal_storage();
        while let Some(i) = crate::shop::get_item(image, inventory, top) {
            if i.parent[2] == 0 && i.parent[3] == 0 || crate::shop::get_item(image, inventory, i.parent).is_none() {
                break;
            }
            top = i.parent;
        }
        let mut found = Vec::new();
        every_item_with(image, inventory, top, 7, id, &mut found);
        let list: Vec<String> = found.iter().map(|i| {
            let g = [i.guid[0], i.guid[1], i.guid[2], i.guid[3], 0, 0, 0, 0];
            let flag = call(image + IS_PERSONAL, &[u64::from(inventory), g.as_ptr() as u64])[0] & 0xff != 0;
            format!("{} under {} slot {:08x}, personal {flag}, {} children", guid(i.guid), guid(i.parent), i.slot, crate::shop::children(image, inventory, i.guid).len())
        }).collect();
        format!("{}: {}", found.len(), list.join("; "))
    }
}

/// Every item `id` under `guid`, `depth` levels down, garages included (the
/// shop's walk leaves garages out); cash stacks are not entered.
///
/// # Safety
/// As `call`.
unsafe fn every_item_with(image: usize, inventory: u32, guid: [u32; 4], depth: usize, id: u32, found: &mut Vec<crate::shop::Item>) {
    // SAFETY: by contract.
    for c in unsafe { crate::shop::children(image, inventory, guid) } {
        if c.id == id {
            found.push(c);
        } else if depth > 0 && c.id != 0x7c40_7083 {
            // SAFETY: by contract.
            unsafe { every_item_with(image, inventory, c.guid, depth - 1, id, found) };
        }
    }
}

/// How many items `id` the inventory holds (from its top, 7 levels down).
///
/// # Safety
/// As `call`.
unsafe fn count_items(image: usize, inventory: u32, id: u32) -> usize {
    // SAFETY: by contract.
    unsafe {
        let mut top = crate::shop::personal_storage();
        while let Some(i) = crate::shop::get_item(image, inventory, top) {
            if i.parent[2] == 0 && i.parent[3] == 0 || crate::shop::get_item(image, inventory, i.parent).is_none() {
                break;
            }
            top = i.parent;
        }
        let mut found = Vec::new();
        every_item_with(image, inventory, top, 7, id, &mut found);
        found.len()
    }
}

/// A test's car: made beside him, customised, he is put in it.
///
/// # Safety
/// As `call`, on the maker thread.
unsafe fn drive_step(image: usize, native: usize, me: [u64; 2], s: &mut State, now: u64) {
    let Some(mut d) = s.drive.take() else { return };
    // SAFETY: by contract, throughout.
    unsafe {
        match d.step {
            0 => {
                if call(image + HAS_MODEL_LOADED, &[d.key])[0] & 0xff == 0 && now < d.since + 15_000 {
                    s.drive = Some(d);
                    return;
                }
                let at = super::unplace(&call(image + GET_COORDS, &[me[0], me[1], 1]));
                let h = f32::from_bits(call(image + super::GET_HEADING, &[me[0], me[1]])[0] as u32).to_degrees();
                let side = dir(h - 90.0);
                match start_vehicle(image, native, d.key, [at[0] + side[0] * 4.0, at[1] + side[1] * 4.0, at[2], h]) {
                    Some((task, holder)) => {
                        d.task = task;
                        d.holder = holder;
                        d.since = now;
                        d.step = 1;
                        s.drive = Some(d);
                    }
                    None => tracing::warn!("lot: car{}: not started", d.n),
                }
            }
            1 => {
                let mut holder = d.holder;
                let Some((e, status)) = poll(image, d.task, &mut holder, d.since, now) else {
                    s.drive = Some(d);
                    return;
                };
                if e == [0; 2] {
                    tracing::warn!("lot: car{}: not made (status {status})", d.n);
                    return;
                }
                d.car = e;
                let (n, changed, _) = copy::customise_parts(image, e, &format!("car{}", d.n));
                let mut text = [b' '; 8];
                for (k, c) in format!("LOT{}", d.n).bytes().take(8).enumerate() {
                    text[k] = c;
                }
                d.step = 2;
                d.since = now + 2500;
                tracing::info!("lot: car{}: made, {changed} of {n} slots customised; plate {:?} next", d.n, String::from_utf8_lossy(&text));
                s.drive = Some(d);
            }
            2 => {
                if now < d.since {
                    s.drive = Some(d);
                    return;
                }
                let mut text = [b' '; 8];
                for (k, c) in format!("LOT{}", d.n).bytes().take(8).enumerate() {
                    text[k] = c;
                }
                let ok = copy::plate_put(image, d.car, &text);
                copy::dirt_put(image, d.car, 0.4);
                call(image + INTO_VEHICLE, &[me[0], me[1], d.car[0], d.car[1], u64::from(u32::MAX)]);
                tracing::info!("lot: car{}: plate put {ok}, dirt 0.4; he is put in it", d.n);
                call(image + MODEL_RELEASE, &[d.key]);
            }
            _ => {}
        }
    }
}

/// Makes the nearest cars (one at a time) and removes the far ones.
///
/// # Safety
/// As `call`, on the maker thread.
unsafe fn make_step(image: usize, native: usize, s: &mut State, at: [f32; 3], now: u64) {
    // SAFETY: by contract, throughout.
    unsafe {
        let far = dist2(at, middle()) > GO;
        // The cars by distance to him.
        let mut order: Vec<(f32, usize)> = s.cars.iter().enumerate().map(|(i, c)| {
            let p = bay(c.bay);
            (dist2([p[0], p[1], p[2]], at), i)
        }).collect();
        order.sort_by(|a, b| a.0.total_cmp(&b.0));
        // Removed: all when he is far, else those ranked past KEEP_RANK.
        for (rank, &(_, i)) in order.iter().enumerate() {
            let c = &mut s.cars[i];
            if let Some(h) = c.made.filter(|_| far || rank >= KEEP_RANK) {
                let mut hh = h;
                call(image + MISSION_ENTITY, &[h[0], h[1], 1, 1]);
                call(image + DELETE_VEHICLE, &[hh.as_mut_ptr() as u64]);
                tracing::info!("lot: bay {} removed ({})", c.bay, if far { "he left" } else { "not among the nearest" });
                c.made = None;
                c.loose = false;
            }
        }
        if let Some(m) = s.make.as_mut() {
            make_tick(image, native, m, &mut s.cars, now);
            if s.make.as_ref().is_some_and(|m| m.step == 9) {
                s.make = None;
            }
            return;
        }
        if far || dist2(at, middle()) > COME {
            return;
        }
        let made = s.cars.iter().filter(|c| c.made.is_some()).count();
        if made >= AT_ONCE {
            return;
        }
        let Some(&(_, i)) = order.iter().take(AT_ONCE).find(|(_, i)| s.cars[*i].made.is_none()) else { return };
        if !super::super::spawn_allowed(image) {
            return;
        }
        let c = &s.cars[i];
        call(image + REQUEST_MODEL, &[c.rec.model]);
        s.make = Some(Make { bay: c.bay, key: c.rec.model, step: 0, since: now, task: 0, holder: [0; 4], car: [0; 2], round: 0, last: (0, 0), stuck: 0, finishes: 0, missing: 0 });
    }
}

/// One car made from its record: the model, the car, its items (rounds),
/// its plate, dirt, fuel and lights. Step 9 when done.
///
/// # Safety
/// As `call`, on the maker thread.
unsafe fn make_tick(image: usize, native: usize, m: &mut Make, cars: &mut [Car], now: u64) {
    let Some(c) = cars.iter_mut().find(|c| c.bay == m.bay) else {
        m.step = 9;
        return;
    };
    // SAFETY: by contract, throughout.
    unsafe {
        match m.step {
            0 => {
                if call(image + HAS_MODEL_LOADED, &[m.key])[0] & 0xff == 0 && now < m.since + 15_000 {
                    return;
                }
                clear_bay(image, m.bay, [0; 2]);
                match start_vehicle(image, native, m.key, bay(m.bay)) {
                    Some((task, holder)) => {
                        m.task = task;
                        m.holder = holder;
                        m.since = now;
                        m.step = 1;
                    }
                    None => {
                        tracing::warn!("lot: bay {}: not started", m.bay);
                        m.step = 9;
                    }
                }
            }
            1 => {
                let mut holder = m.holder;
                let Some((e, status)) = poll(image, m.task, &mut holder, m.since, now) else { return };
                m.holder = holder;
                if e == [0; 2] {
                    tracing::warn!("lot: bay {}: not made (status {status})", m.bay);
                    m.step = 9;
                    return;
                }
                settle(image, e, bay(m.bay));
                call(image + SET_INVINCIBLE, &[e[0], e[1], 1]);
                m.car = e;
                c.made = Some(e);
                m.step = 2;
                m.since = now + 500;
            }
            2 => {
                if now < m.since {
                    return;
                }
                match copy::restore_round(image, m.car, &c.rec, &mut m.round, &mut m.last, &mut m.stuck) {
                    copy::Round::Again => m.since = now + 500,
                    copy::Round::Done(missing) => {
                        m.missing = missing;
                        m.step = 3;
                    }
                }
            }
            // Plate, dirt, fuel and lights; again until the look reads the
            // same (at most 40 times, 0.5 s apart: run 917 found the plates of cars made right after a load not ready for 3 s).
            3 => {
                if now < m.since {
                    return;
                }
                let plate = copy::finish_pub(image, m.car, &c.rec);
                m.finishes += 1;
                m.since = now + 500;
                let now_rec = look(image, m.car);
                let d = now_rec.as_ref().map(|r| copy::differences(&c.rec, r)).unwrap_or_default();
                if !d.is_empty() && m.finishes < 40 {
                    return;
                }
                tracing::info!("lot: bay {} made: {} items ({} missing), plate put {plate} (finish {}); {} differences{}", m.bay, c.rec.items.len(), m.missing, m.finishes, d.len(), if d.is_empty() { String::new() } else { format!(": {}", d.join("; ")) });
                call(image + MODEL_RELEASE, &[m.key]);
                m.step = 9;
            }
            _ => m.step = 9,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn street_car(bay: usize) -> Car {
        let mut rec = Record::default();
        rec.model = crate::shoprooms::mm3("sultan");
        Car { bay, rec, own: None, made: None, loose: false }
    }

    #[test]
    fn replacing_a_story_slot_without_a_lot_removes_its_cars() {
        let mut s = State::new();
        s.bays = FIRST;
        s.cars.push(street_car(17));
        s.marked = Some(17);
        let previous = snapshot(&s, "slot");
        restore_cars(&mut s, 0, Some((PathBuf::from("target"), "slot".into())), Some(&previous));
        assert!(s.marked.is_none());
        assert!(s.cars.is_empty());
        let new = snapshot(&s, "slot");
        assert_eq!(new, "larp-lot 1\ncontainer slot\nbays 0\n");
        s.bought(false);
        assert!(s.cars.is_empty());
        assert!(s.reserved.is_empty());
    }

    #[test]
    fn parked_cars_outside_the_paid_capacity_wait_for_the_expansion() {
        let mut s = State::new();
        let cars = vec![street_car(0), street_car(49), street_car(50), street_car(99)];
        let data = compose(MOST, &cars, &[], &[], "slot");
        let target = Some((PathBuf::from("write"), "slot".to_owned()));
        restore_cars(&mut s, FIRST, target.clone(), Some(&data));
        assert_eq!(s.cars.len(), 2);
        assert_eq!(s.reserved.len(), 2);
        let fresh = snapshot(&s, "slot");
        restore_cars(&mut s, FIRST, target, Some(&fresh));
        s.bought(true);
        assert_eq!(s.cars.len(), 4);
        assert_eq!(s.cars[3].bay, 99);
        assert_eq!(s.dir.as_deref(), Some(Path::new("write")));
    }

    #[test]
    fn a_mark_cannot_move_a_car_or_follow_a_reused_bay() {
        let mut s = State::new();
        s.bays = FIRST;
        s.cars = vec![street_car(0), street_car(1)];
        let mut requested = vehicle(&s.cars[1]);
        assert_eq!(requested.name, "Sultan");
        let before = snapshot(&s, "slot");
        mark(&mut s, &requested);
        assert_eq!(s.marked, Some(1));
        mark(&mut s, &requested);
        assert!(s.marked.is_none());
        requested.plate = "REPLACED".into();
        mark(&mut s, &requested);
        assert!(s.marked.is_none());
        assert_eq!(before, snapshot(&s, "slot"));
        assert!(registered(0xc000_0003, [0, 0, 1, 2]));
        assert!(!registered(0, [0; 4]));
    }

    #[test]
    fn advertised_prices_follow_the_lot_config() {
        assert_eq!(price_of(LOT), Some(1_500_000));
        assert_eq!(price_of(MORE), Some(1_000_000));
        let (_, _, text) = detail(LOT).unwrap();
        assert!(text.contains("Street vehicles only"));
        assert!(text.contains("My Vehicles"));
    }

    #[test]
    fn bays_lie_on_the_lot_and_apart() {
        for k in 0..MOST {
            let p = bay(k);
            assert!(on_lot([p[0], p[1], p[2]]), "bay {k}");
        }
        let (a, b) = (bay(0), bay(1));
        assert!((dist2([a[0], a[1], 0.0], [b[0], b[1], 0.0]) - STEP).abs() < 0.01);
        let c = bay(PER_ROW);
        assert!((dist2([a[0], a[1], 0.0], [c[0], c[1], 0.0]) - ROW_STEP).abs() < 0.01);
        assert!(!on_lot([0.0, 0.0, 2.0]));
    }

    #[test]
    fn the_file_reads_back_the_same() {
        let mut rec = Record::default();
        rec.model = 0x40992ee4e6b8203d;
        rec.items = vec![1, 2, 3];
        let own = Own { item: 0x3262a68d, guid: [0x8000_0000, 0, 0x40d8_afd4, 0x3f1b_abaf], parent: [0x8000_0000, 0, 0x40d8_afd4, 0xcf45_7ea7], slot: 0xd6aa_62eb, data: Some([7; 14]), personal: true };
        let cars = vec![Car { bay: 3, rec: rec.clone(), own: Some(own.clone()), made: None, loose: false }, Car { bay: 9, rec: rec.clone(), own: None, made: None, loose: false }];
        let out = vec![(Car { bay: 5, rec: rec.clone(), own: Some(own.clone()), made: None, loose: false }, [0x8000_0000, 0, 1, 2], Instant::now())];
        let watch = vec![([0x8000_0000, 0, 0x49388ac3, 0x4885e9d6], rec.clone())];
        let text = compose(50, &cars, &out, &watch, "SARC0001");
        let (c2, o2, w2) = parse(&text);
        assert_eq!(w2.len(), 1);
        assert_eq!(w2[0].0, watch[0].0);
        assert!(copy::differences(&w2[0].1, &rec).is_empty());
        assert_eq!(c2.len(), 2);
        assert_eq!(c2[0].bay, 3);
        assert_eq!(c2[0].own.as_ref(), Some(&own));
        assert!(c2[1].own.is_none());
        assert!(copy::differences(&c2[0].rec, &rec).is_empty());
        assert_eq!(o2.len(), 1);
        assert_eq!(o2[0].0.bay, 5);
        assert_eq!(o2[0].1, [0x8000_0000, 0, 1, 2]);
        assert_eq!(o2[0].0.own.as_ref(), Some(&own));
    }
}
