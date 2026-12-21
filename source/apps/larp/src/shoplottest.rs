//! The parking lot's two go/no-go tests (design\PARKING-LOT.md section 7,
//! steps 1 and 2; lot engineer, 2026-12-12). A child of shoprooms, as
//! shopstretch.rs: vehicles are made on the rooms' maker thread with one
//! frame of the scripts' Native module pushed (its Task<Vehicle> type), the
//! task pinned until done, and every request passes the guard on the title's
//! 400-entry script entity table (RESERVE_FOR_GAME kept free, the requests
//! still out counted). Nothing runs unless `LARP_LOT_TEST` is set; nothing is
//! kept or saved. It is not the feature: no lot is sold or remembered.
//!
//! `LARP_LOT_TEST=<step>@w<world s>|...`, a step being
//! - `scout`: where the player is (place, heading, interior at the spot and
//!   his own), the nearest road node and its heading, the wanted level, the
//!   vehicle pool and the script entity table, and the ground's height on a
//!   3 m grid 90 m across (rows south to north);
//! - `put:x,y,z,h`: the player put there facing h (degrees, 0 north,
//!   counter-clockwise) and the game's camera cut behind him;
//! - `cars:<n>`: the first n models of `LARP_LOT_MODELS` (else the built-in
//!   list) made one at a time into bays 0..n-1 of `LARP_LOT_GRID`: each model
//!   asked for (REQUEST_MODEL), the car made once it is loaded (or after
//!   15 s), made a mission entity, put in its bay, set on its wheels, frozen,
//!   engine off, and its model let go (SET_MODEL_AS_NO_LONGER_NEEDED). The
//!   next model is asked for `LARP_LOT_GAP` ms (500) after a car is done;
//! - `parked0`: the game's parked-car density 0 on every tick from now (the
//!   same in the control run, so both have the same street);
//! - `walk`: the player taken along `LARP_LOT_WALK=x,y,z+x,y,z+...[/m/s]` at
//!   that speed (1.4), frozen and put on every call of the hook, facing the
//!   way he goes; the game's camera cut behind him at each turn;
//! - `top:<height>` / `row:<r>`: a frame from the script camera above the
//!   grid's middle, or at street level down row r; named `pl-top`, `pl-row<r>`;
//! - `clear`: every car made here deleted; 2 s later the counts against the
//!   ones before the first car;
//! - `look:<model>:x,y,z,h`: the look test (step 2): car A made there, given
//!   its last possible preset, one other item in each paint slot and in up to
//!   six other slots of its kit, and dirt 0.7; its look read into a record
//!   (the items on it, the four paint slots, dirt, window tint, plate type,
//!   the plate bytes); car B of the same model made 3.5 m to its right, the
//!   record applied (_ADD_MOD_ITEM_TO_VEHICLE for each item, the dirt), read
//!   back and compared; frames of the two side by side (`pl-look-pair`) and
//!   of each from the same angle (`pl-look-a`, `pl-look-b`);
//! - `peek:<r>`: the record of every vehicle within r m (a car a save owns).
//! While anything runs: a line every second (cars alive, moved, model
//! loaded, the vehicle pool, the script entity table, the wanted level, the
//! player's place).
//!
//! `LARP_LOT_GRID=x,y,z,carh,rowdir,step,rowstep,perrow[,flip]`: bay 0's middle
//! (z the ground), the cars' heading, the direction along a row, the metres
//! between bays in a row and between rows (rows go to the right of the row
//! direction), bays per row; `flip`: odd rows face the other way.
//!
//! Cells (each read from the handler's disassembly, build 1794606036):
//! REQUEST_MODEL 0x4461060 and SET_MODEL_AS_NO_LONGER_NEEDED 0x4460770 (model
//! u64); _GET_MOD_ITEMS_ON_VEHICLE 0x4a844f0 and _GET_MOD_KIT_ITEMS 0x4a84550
//! (vehicle 2, out slot: the title puts a managed array there when it holds
//! 0: count u32 at +0x8, element size at +0x10, u32 item hashes from +0x28,
//! as the guard engineer read _GET_POSSIBLE_PRESETS_FOR_VEHICLE 0x4a85620);
//! _ADD_MOD_ITEM_TO_VEHICLE 0x4a7e390 (vehicle 2, item u32; a third cell is
//! not read); _GET_CURRENT_MOD_ITEM_IN_SLOT_ON_VEHICLE 0x4a82780 (vehicle 2,
//! slot u32) -> i32; _GET_VEHICLE_MOD_ITEM_SLOT 0x4a86c40 (item u32) -> i32;
//! GET_VEHICLE_DIRT_LEVEL 0x4a863a0 (vehicle 2) -> f32; SET_VEHICLE_DIRT_LEVEL
//! 0x4a92aa0 (vehicle 2, f32 0..1); _GET_VEHICLE_WINDOW_TINT 0x4a87500 (vehicle
//! 2) -> 1 or -1; GET_PLAYER_WANTED_LEVEL 0x3e885a0 (the player's ped 2).
//! Names and the paint slots' hashes (PAINT1/2/3_COLOUR 0xFDB508CB,
//! 0x96853611, 0x5A3D8325 and 0x32A87BF6) and the plate's 8 bytes at the
//! vehicle's mod component +0x508: refs\vise vehicle-paints-cosmetics [C].

use super::{call, dims, mm3, place, read, script_pool, token_of, u32_at, u64_at, unplace, with_program, Rooms, RESERVE_FOR_GAME, TASK_PIN, TASK_UNPIN};
use crate::modaddr::Addr;
use std::sync::Mutex;

/// The gate: a car's whole look kept and given back (shoplotcopy.rs).
#[path = "shoplotcopy.rs"]
mod copy;

#[path = "shoptrackeraudit.rs"]
mod tracker_audit;

/// Owned car checks run independently of the lot and of the test switches.
#[path = "shopdelivery.rs"]
pub(super) mod delivery;

/// The parking lot itself (shoplot.rs): built on the gate's record and the
/// makers here; on whether or not a test runs.
#[path = "shoplot.rs"]
pub(crate) mod lot;

const CREATE_VEHICLE: Addr = Addr(0x4a8_0260);
const DELETE_VEHICLE: Addr = Addr(0x4a8_0530);
const DOES_EXIST: Addr = Addr(0x3c0_7510);
const GET_COORDS: Addr = Addr(0x3c0_9d00);
const GET_HEADING: Addr = Addr(0x3c0_9ed0);
const SET_COORDS_NO_OFFSET: Addr = Addr(0x3c1_36d0);
const SET_COORDS: Addr = Addr(0x3c1_3760);
const SET_HEADING: Addr = Addr(0x3c1_3b80);
const SET_ROTATION: Addr = Addr(0x3c1_4d00);
const FREEZE: Addr = Addr(0x3c0_8a00);
const MISSION_ENTITY: Addr = Addr(0x3c1_2f00);
const ON_GROUND: Addr = Addr(0x4a9_4020);
const ENGINE_ON: Addr = Addr(0x4a9_3160);
const REQUEST_MODEL: Addr = Addr(0x446_1060);
const MODEL_RELEASE: Addr = Addr(0x446_0770);
const HAS_MODEL_LOADED: Addr = Addr(0x446_95e0);
const GET_WANTED: Addr = Addr(0x3e8_85a0);
const INTERIOR_AT: Addr = Addr(0x3e8_5d40);
const INTERIOR_OF: Addr = Addr(0x3e8_5e00);
const GROUND_Z: Addr = Addr(0x3e8_5910);
const CLOSEST_NODE_HEADING: Addr = Addr(0x445_dbe0);
const PARKED_DENSITY: Addr = Addr(0x4a9_08c0);
const CAM_CUT: Addr = Addr(0x3cd_0020);
const REQUEST_COLLISION: Addr = Addr(0x446_9e80);
const MOD_ITEMS: Addr = Addr(0x4a8_44f0);
const KIT_ITEMS: Addr = Addr(0x4a8_4550);
const ADD_MOD_ITEM: Addr = Addr(0x4a7_e390);
const ITEM_IN_SLOT: Addr = Addr(0x4a8_2780);
const ITEM_SLOT: Addr = Addr(0x4a8_6c40);
const DIRT_GET: Addr = Addr(0x4a8_63a0);
const DIRT_SET: Addr = Addr(0x4a9_2aa0);
const PRESETS: Addr = Addr(0x4a8_5620);
const APPLY_PRESET: Addr = Addr(0x4a7_e950);
const TINT: Addr = Addr(0x4a8_7500);
const PLATE_TYPE: Addr = Addr(0x4a8_7090);
/// The title's own lookups (no side effects): a script handle to its
/// CVehicle (FUN_140d35050), a vehicle's id (+0x9c) to its mod component
/// (FUN_144e68150). Read only; for the plate's bytes.
const VEHICLE_OF_HANDLE: Addr = Addr(0xd3_5050);
const MOD_COMPONENT: Addr = Addr(0x4e6_8150);
/// "System.Threading.Tasks.Task`1<RSGS.Core.Vehicle>".
const VEHICLE_TASK: u64 = 0xb160_382e_3f59_ff92;
const PAINT_SLOTS: [(u32, &str); 4] = [(0xfdb5_08cb, "PAINT1"), (0x9685_3611, "PAINT2"), (0x5a3d_8325, "PAINT3"), (0x32a8_7bf6, "PAINT4")];

/// 36 car models of the shop's list (vehicles.tsv), all made by the photo
/// tool (runs 251-255); the first 12 and 24 are the smaller loads.
const MODELS: [&str; 36] = [
    "sultan", "banshee", "buffalo", "elegy", "futo", "comet7", "dominator", "gauntlet4", "stanier", "primo", "tailgater2", "baller2", "cavalcade3", "asterope2", "buccaneer", "chino", "coquette", "cypher", "drafter", "emperor", "intruder", "jugular", "manana", "penumbra", "picador", "ruiner", "schafter3", "sugoi", "tulip", "vamos", "vectre", "vigero3", "windsor2", "zorrusso", "phoenix", "landstalker2",
];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Stage {
    Waiting,
    Asked,
    Making,
    Made,
    Failed,
    Deleted,
}

struct Car {
    name: String,
    key: u64,
    /// x, y, z (ground), heading degrees.
    bay: [f32; 4],
    stage: Stage,
    asked: u64,
    loaded: Option<u64>,
    task: usize,
    holder: [u64; 4],
    since: u64,
    made: u64,
    entity: [u64; 2],
    placed: [f32; 3],
    moved_max: f32,
    gone_at: Option<u64>,
    unloaded_seconds: u32,
    checked60: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum LookStage {
    MakeA,
    WaitA,
    ReadA,
    MakeB,
    WaitB,
    ReadB,
    Done,
}

struct Look {
    name: String,
    key: u64,
    at: [f32; 4],
    stage: LookStage,
    next: u64,
    task: usize,
    holder: [u64; 4],
    since: u64,
    a: [u64; 2],
    b: [u64; 2],
    record: Vec<u32>,
    dirt: f32,
}

struct Lot {
    steps: Vec<(String, u64, bool)>,
    cars: Vec<Car>,
    gap: u64,
    last_done: u64,
    parked0: bool,
    next_log: u64,
    /// The counts before the first car: script entity table (in use,
    /// capacity), vehicle pool live.
    before: Option<((i32, u32), usize)>,
    clear_check: Option<u64>,
    all_made_logged: bool,
    look: Option<Look>,
    /// Frames to take: label, camera, target, world ms.
    shots: Vec<(String, [f32; 3], [f32; 3], u64)>,
    shot_stage: u8,
}

static STATE: Mutex<Option<Lot>> = Mutex::new(None);

struct Walk {
    me: [u64; 2],
    pts: Vec<[f32; 3]>,
    speed: f32,
    start: u64,
    seg: usize,
    puts: u64,
}

/// The walk (`walk` step): the player put along the path on every call of
/// the hook (`frame`).
static WALK: Mutex<Option<Walk>> = Mutex::new(None);

fn f(v: f32) -> u64 {
    u64::from(v.to_bits())
}

fn nums(s: &str) -> Vec<f32> {
    s.split(',').filter_map(|x| x.trim().parse().ok()).collect()
}

/// Degrees (0 north, counter-clockwise) to a unit vector on the ground.
fn dir(h: f32) -> [f32; 2] {
    let r = h.to_radians();
    [-r.sin(), r.cos()]
}

/// The heading (degrees) of a move by dx, dy.
fn heading_of(dx: f32, dy: f32) -> f32 {
    (-dx).atan2(dy).to_degrees().rem_euclid(360.0)
}

struct Grid {
    origin: [f32; 3],
    carh: f32,
    rowdir: f32,
    step: f32,
    rowstep: f32,
    perrow: usize,
    flip: bool,
}

fn grid() -> Option<Grid> {
    let v = super::switch("LARP_LOT_GRID")?;
    let p = nums(&v);
    if p.len() < 8 {
        return None;
    }
    Some(Grid { origin: [p[0], p[1], p[2]], carh: p[3], rowdir: p[4], step: p[5], rowstep: p[6], perrow: (p[7] as usize).max(1), flip: v.contains("flip") })
}

impl Grid {
    /// Bay k: x, y, z, heading.
    fn bay(&self, k: usize) -> [f32; 4] {
        let (r, i) = (k / self.perrow, k % self.perrow);
        let u = dir(self.rowdir);
        let w = dir(self.rowdir - 90.0);
        let h = if self.flip && r % 2 == 1 { (self.carh + 180.0).rem_euclid(360.0) } else { self.carh };
        [self.origin[0] + u[0] * self.step * i as f32 + w[0] * self.rowstep * r as f32, self.origin[1] + u[1] * self.step * i as f32 + w[1] * self.rowstep * r as f32, self.origin[2], h]
    }
}

fn models() -> Vec<String> {
    super::switch("LARP_LOT_MODELS").map_or_else(|| MODELS.iter().map(|m| (*m).to_owned()).collect(), |v| v.split(',').map(|m| m.trim().to_ascii_lowercase()).filter(|m| !m.is_empty()).collect())
}

/// The vehicle pool: live entries and capacity (title+0xabbe8c8's owner).
fn vehicle_pool(image: usize) -> Option<(usize, usize)> {
    let p = super::read_u64(image + super::VEHICLE_POOL_OWNER).and_then(|o| super::pool_from(super::VEHICLE_POOL_OWNER.0, o as usize))?;
    Some((super::live(&p).len(), p.capacity))
}

/// A frame named `name` (the capture saves the next frame under it).
fn named_shot(name: &str) {
    if let Some(dir) = super::switch("LARP_CAPTURE") {
        let dir = std::path::Path::new(&dir);
        let tmp = dir.join("now.tmp");
        if std::fs::write(&tmp, name.as_bytes()).is_ok() {
            let _ = std::fs::rename(&tmp, dir.join("now"));
        }
        tracing::info!("lot: frame {name} asked for");
    }
}

/// A managed array the title put in `slot`: its u32 elements.
fn array_u32(slot: u64) -> Vec<u32> {
    read(slot as usize, 0x28)
        .map(|h| (u32_at(&h, 8), u32_at(&h, 0x10)))
        .filter(|&(n, size)| n <= 4096 && (4..=16).contains(&size))
        .and_then(|(n, size)| read(slot as usize + 0x28, (n * size) as usize).map(|d| (0..n as usize).map(|i| u32_at(&d, i * size as usize)).collect()))
        .unwrap_or_default()
}

/// The mod items on a vehicle.
///
/// # Safety
/// As `call`, on a script thread.
unsafe fn items_on(image: usize, v: [u64; 2]) -> Vec<u32> {
    let mut slot = 0u64;
    // SAFETY: by contract; the native writes one pointer into the slot.
    unsafe { call(image + MOD_ITEMS, &[v[0], v[1], &mut slot as *mut u64 as u64]) };
    array_u32(slot)
}

/// The items of a vehicle's mod kit (what can be fitted).
///
/// # Safety
/// As `call`, on a script thread.
unsafe fn kit_items(image: usize, v: [u64; 2]) -> (bool, Vec<u32>) {
    let mut slot = 0u64;
    // SAFETY: by contract; the native writes one pointer into the slot.
    let ok = unsafe { call(image + KIT_ITEMS, &[v[0], v[1], &mut slot as *mut u64 as u64]) }[0] & 0xff != 0;
    (ok, array_u32(slot))
}

/// The plate's 8 bytes mirrored in the vehicle's mod component (+0x508 [C]).
///
/// # Safety
/// On a script thread; `v` a live vehicle.
unsafe fn plate_bytes(image: usize, v: [u64; 2]) -> Option<[u8; 8]> {
    let at = image + VEHICLE_OF_HANDLE;
    let comp = image + MOD_COMPONENT;
    if at < 0x1_0000 || comp < 0x1_0000 {
        return None;
    }
    // SAFETY: the title's own lookups, read only (no writes in either: their
    // disassembly), on a script thread with a live handle.
    unsafe {
        let of_handle: extern "win64" fn(*const u64) -> usize = std::mem::transmute(at);
        let veh = of_handle(v.as_ptr());
        if veh == 0 {
            return None;
        }
        let id = u32_at(&read(veh + 0x9c, 4)?, 0);
        let component: extern "win64" fn(u32) -> usize = std::mem::transmute(comp);
        let mc = component(id);
        if mc == 0 {
            return None;
        }
        let b = read(mc + 0x508, 8)?;
        let mut out = [0u8; 8];
        out.copy_from_slice(&b);
        Some(out)
    }
}

fn plate_text(b: Option<[u8; 8]>) -> String {
    match b {
        None => "unread".to_owned(),
        Some(b) if b.iter().all(|&c| c == 0) => "empty".to_owned(),
        Some(b) => format!("{:?} ({})", b.iter().map(|&c| if c.is_ascii_graphic() || c == b' ' { c as char } else { '.' }).collect::<String>(), b.iter().map(|c| format!("{c:02x}")).collect::<String>()),
    }
}

/// One vehicle's look: items, paint slots, dirt, tint, plate type, plate.
///
/// # Safety
/// As `call`, on a script thread.
unsafe fn look_of(image: usize, v: [u64; 2]) -> (Vec<u32>, [i32; 4], f32, i32, i32, String) {
    // SAFETY: by contract, throughout.
    unsafe {
        let items = items_on(image, v);
        let mut paints = [0i32; 4];
        for (k, (slot, _)) in PAINT_SLOTS.iter().enumerate() {
            paints[k] = call(image + ITEM_IN_SLOT, &[v[0], v[1], u64::from(*slot)])[0] as i32;
        }
        let dirt = f32::from_bits(call(image + DIRT_GET, &[v[0], v[1]])[0] as u32);
        let tint = call(image + TINT, &[v[0], v[1]])[0] as i32;
        let plate_type = call(image + PLATE_TYPE, &[v[0], v[1]])[0] as i32;
        (items, paints, dirt, tint, plate_type, plate_text(plate_bytes(image, v)))
    }
}

fn hexes(list: &[u32]) -> String {
    list.iter().map(|h| format!("{h:08x}")).collect::<Vec<_>>().join(" ")
}

/// The record as it would sit in the mod's save line.
fn save_line(key: u64, dirt: f32, items: &[u32]) -> String {
    format!("l look {key:016x} {dirt:.2} {} {}", items.len(), hexes(items))
}

/// Starts a vehicle on the maker thread: (task, pin holder).
///
/// # Safety
/// As `call`, on the maker thread.
pub(super) unsafe fn start_vehicle(image: usize, native: usize, key: u64, at: [f32; 4]) -> Option<(usize, [u64; 4])> {
    let token = token_of(native, VEHICLE_TASK)?;
    let q = place([at[0], at[1], at[2] + 0.5]);
    let cells: Vec<u64> = vec![key, 0, 0, 0xffff_ffff_0000_0000, q[0], q[1], f(at[3].to_radians()), 0x1_0100, 0, 1, 0xbf80_0000_0000_0000, 0, 0, u64::from(token)];
    let mut holder = [0u64; 4];
    // SAFETY: by contract: the title's creation native with the cells its own
    // calls pass (shopphotos.rs), the task pinned until polled done.
    let task = unsafe {
        with_program(image, native, || {
            let r = call(image + CREATE_VEHICLE, &cells);
            let task = r[0] as usize;
            if task != 0 {
                let pin: extern "win64" fn(*mut u64, u64) = std::mem::transmute(image + TASK_PIN);
                pin(holder.as_mut_ptr(), task as u64);
            }
            task
        })
    }
    .unwrap_or(0);
    let header = super::read_u64(task).unwrap_or(0) as usize;
    let typed = (native..native + 0x400_0000).contains(&header);
    (task != 0 && holder[0] as u32 != 0 && typed).then_some((task, holder))
}

/// A task polled: None while it runs; Some(entity or zeros, status) when done.
///
/// # Safety
/// As `call`; `task` pinned by `holder`, unpinned here when done.
pub(super) unsafe fn poll(image: usize, task: usize, holder: &mut [u64; 4], since: u64, now: u64) -> Option<([u64; 2], u8)> {
    let b = read(task, 0x40)?;
    let status = b.get(0x12).copied().unwrap_or(0);
    if !(status == 5 || status == 6 || status == 7 || now > since + 30_000) {
        return None;
    }
    let entity = [u64_at(&b, 0x28), u64_at(&b, 0x30)];
    // SAFETY: by contract.
    unsafe {
        let unpin: extern "win64" fn(*mut u64) = std::mem::transmute(image + TASK_UNPIN);
        unpin(holder.as_mut_ptr());
        let exists = entity[0] != 0 && call(image + DOES_EXIST, &[entity[0], entity[1]])[0] & 0xff != 0;
        Some((if exists { entity } else { [0; 2] }, status))
    }
}

/// A made vehicle kept and put: mission entity, place, heading, wheels on
/// the ground, frozen, engine off. Its place read back.
///
/// # Safety
/// As `call`, on the maker thread (the vehicle's owner).
unsafe fn settle(image: usize, e: [u64; 2], at: [f32; 4]) -> ([f32; 3], bool) {
    // SAFETY: by contract, throughout.
    unsafe {
        call(image + MISSION_ENTITY, &[e[0], e[1], 1, 1]);
        let q = place([at[0], at[1], at[2] + 0.3]);
        call(image + SET_COORDS_NO_OFFSET, &[e[0], e[1], q[0], q[1], 0, 0, 0, 0]);
        let rot = place([0.0, 0.0, at[3].to_radians()]);
        call(image + SET_ROTATION, &[e[0], e[1], rot[0], rot[1], 2, 1]);
        let grounded = call(image + ON_GROUND, &[e[0], e[1], 0, 0, 0])[0] & 0xff != 0;
        call(image + FREEZE, &[e[0], e[1], 1]);
        call(image + ENGINE_ON, &[e[0], e[1], 0, 1, 0]);
        (unplace(&call(image + GET_COORDS, &[e[0], e[1], 1])), grounded)
    }
}

/// On every call of the shop's hook (any script thread, inside a native
/// call): the walk's player put along the path.
///
/// # Safety
/// As `call`.
pub(super) unsafe fn frame(image: usize, now: u64) {
    let Ok(mut guard) = WALK.try_lock() else { return };
    let Some(w) = guard.as_mut() else { return };
    let me = w.me;
    let t = now.saturating_sub(w.start) as f32 / 1000.0;
    let mut d = t * w.speed;
    let mut seg = 0;
    while seg + 1 < w.pts.len() {
        let (a, b) = (w.pts[seg], w.pts[seg + 1]);
        let len = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
        if d <= len {
            break;
        }
        d -= len;
        seg += 1;
    }
    // SAFETY: by contract; the player's own handle.
    unsafe {
        if seg + 1 >= w.pts.len() {
            call(image + FREEZE, &[me[0], me[1], 0]);
            let p = unplace(&call(image + GET_COORDS, &[me[0], me[1], 1]));
            tracing::info!("lot walk: ended at ({:.2} {:.2} {:.2}) after {} puts", p[0], p[1], p[2], w.puts);
            *guard = None;
            return;
        }
        let (a, b) = (w.pts[seg], w.pts[seg + 1]);
        let len = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt().max(0.01);
        let k = d / len;
        let p = [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k + 1.0];
        let h = heading_of(b[0] - a[0], b[1] - a[1]);
        let q = place(p);
        call(image + SET_COORDS_NO_OFFSET, &[me[0], me[1], q[0], q[1], 0, 0, 0, 0]);
        call(image + SET_HEADING, &[me[0], me[1], f(h)]);
        w.puts += 1;
        if seg != w.seg || w.puts == 1 {
            w.seg = seg;
            call(image + CAM_CUT, &[f(0.0), f(-10.0)]);
            tracing::info!("lot walk: leg {seg} from ({:.1} {:.1}) to ({:.1} {:.1}), heading {h:.0}", a[0], a[1], b[0], b[1]);
        }
    }
}

/// On the maker thread, with the world begun.
///
/// # Safety
/// As `call`, on the rooms' maker thread.
pub(super) unsafe fn tick(image: usize, me: [u64; 2], s: &mut Rooms, now: u64, world: u64) {
    // SAFETY: same maker thread, inactive outside explicit audit runs.
    unsafe { tracker_audit::tick(image, s, now, world) };
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        let Some(v) = super::switch("LARP_LOT_TEST") else { return };
        let steps = v
            .split('|')
            .filter_map(|g| {
                let (what, at) = g.trim().rsplit_once('@')?;
                Some((what.trim().to_owned(), (at.trim().trim_start_matches('w').parse::<f64>().ok()? * 1000.0) as u64, false))
            })
            .collect::<Vec<_>>();
        let gap = super::switch("LARP_LOT_GAP").and_then(|g| g.parse().ok()).unwrap_or(500);
        tracing::info!("lot: test on, {} steps, gap {gap} ms, grid {:?}, models {}", steps.len(), super::switch("LARP_LOT_GRID"), models().len());
        *guard = Some(Lot { steps, cars: Vec::new(), gap, last_done: 0, parked0: false, next_log: 0, before: None, clear_check: None, all_made_logged: false, look: None, shots: Vec::new(), shot_stage: 0 });
    }
    let Some(lot) = guard.as_mut() else { return };
    let Some(native) = s.maker.as_ref().map(|m| m.native) else { return };
    // SAFETY: by contract, throughout.
    unsafe {
        if lot.parked0 {
            call(image + PARKED_DENSITY, &[f(0.0)]);
        }
        let due: Vec<String> = lot
            .steps
            .iter_mut()
            .filter(|x| !x.2 && world >= x.1)
            .map(|x| {
                x.2 = true;
                x.0.clone()
            })
            .collect();
        for step in due {
            let parts: Vec<&str> = step.split(':').collect();
            match parts.as_slice() {
                ["scout"] => {
                    // Frames: from 70 m and 120 m above him, and at street
                    // level 40 m out to the north, west, south and east.
                    let p = scout(image, me);
                    lot.shots.push(("pl-scout-top70".to_owned(), [p[0], p[1] - 12.0, p[2] + 70.0], p, world));
                    lot.shots.push(("pl-scout-top120".to_owned(), [p[0], p[1] - 20.0, p[2] + 120.0], p, world));
                    for (label, h) in [("pl-scout-n", 0.0f32), ("pl-scout-w", 90.0), ("pl-scout-s", 180.0), ("pl-scout-e", 270.0)] {
                        let d = dir(h);
                        lot.shots.push((label.to_owned(), [p[0] - d[0] * 2.0, p[1] - d[1] * 2.0, p[2] + 1.0], [p[0] + d[0] * 40.0, p[1] + d[1] * 40.0, p[2] - 0.5], world));
                    }
                }
                ["put", at] => {
                    let p = nums(at);
                    if p.len() >= 4 {
                        let q = place([p[0], p[1], p[2] + 1.0]);
                        call(image + REQUEST_COLLISION, &[q[0], q[1]]);
                        call(image + SET_COORDS, &[me[0], me[1], q[0], q[1], 0, 0, 0, 0, 0]);
                        call(image + SET_HEADING, &[me[0], me[1], f(p[3])]);
                        call(image + CAM_CUT, &[f(0.0), f(-10.0)]);
                        tracing::info!("lot: {step}: the player put there");
                    }
                }
                ["parked0"] => {
                    lot.parked0 = true;
                    tracing::info!("lot: parked-car density 0 on every tick from now");
                }
                ["cars", n] => {
                    let n: usize = n.parse().unwrap_or(24);
                    let Some(g) = grid() else {
                        tracing::warn!("lot: {step}: no LARP_LOT_GRID");
                        continue;
                    };
                    let list = models();
                    lot.before = script_pool(image).zip(vehicle_pool(image).map(|p| p.0));
                    tracing::info!("lot: {n} cars asked; before: script entity table {:?}, vehicle pool {:?} (live, capacity)", script_pool(image), vehicle_pool(image));
                    for k in 0..n.min(list.len()) {
                        let key = mm3(&list[k]);
                        let have = call(image + super::IS_MODEL_IN_CDIMAGE, &[key])[0] & 0xff;
                        let d = dims(image, key);
                        let size = d.map(|(lo, hi)| [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]]);
                        let bay = g.bay(k);
                        tracing::info!("lot: bay {k} ({:.2} {:.2} {:.2}) heading {:.0}: {} {key:#018x}, in the image {have}, size {size:?}", bay[0], bay[1], bay[2], bay[3], list[k]);
                        lot.cars.push(Car { name: list[k].clone(), key, bay, stage: Stage::Waiting, asked: 0, loaded: None, task: 0, holder: [0; 4], since: 0, made: 0, entity: [0; 2], placed: [0.0; 3], moved_max: 0.0, gone_at: None, unloaded_seconds: 0, checked60: false });
                    }
                    lot.all_made_logged = false;
                }
                ["walk"] => {
                    let Some(v) = super::switch("LARP_LOT_WALK") else {
                        tracing::warn!("lot: walk: no LARP_LOT_WALK");
                        continue;
                    };
                    let (path, speed) = v.split_once('/').map_or((v.as_str(), 1.4f32), |(p, sp)| (p, sp.trim().parse().unwrap_or(1.4)));
                    let pts: Vec<[f32; 3]> = path.split(['+', ';']).map(nums).filter(|p| p.len() >= 3).map(|p| [p[0], p[1], p[2]]).collect();
                    if pts.len() < 2 {
                        continue;
                    }
                    let len: f32 = pts.windows(2).map(|w| ((w[1][0] - w[0][0]).powi(2) + (w[1][1] - w[0][1]).powi(2)).sqrt()).sum();
                    call(image + FREEZE, &[me[0], me[1], 1]);
                    tracing::info!("lot walk: started: {} points, {len:.0} m at {speed} m/s ({:.0} s)", pts.len(), len / speed);
                    *WALK.lock().unwrap_or_else(|e| e.into_inner()) = Some(Walk { me, pts, speed, start: now, seg: usize::MAX, puts: 0 });
                }
                ["top", h] => {
                    let h: f32 = h.parse().unwrap_or(70.0);
                    if let Some(m) = grid_middle(lot) {
                        lot.shots.push(("pl-top".to_owned(), [m[0], m[1] - 10.0, m[2] + h], m, world));
                    }
                }
                ["row", r] => {
                    let r: usize = r.parse().unwrap_or(0);
                    if let Some(g) = grid() {
                        let (a, b) = (g.bay(r * g.perrow), g.bay(r * g.perrow + g.perrow - 1));
                        let u = dir(g.rowdir);
                        let fwd = dir(a[3]);
                        let from = [a[0] - u[0] * 7.0 + fwd[0] * 4.5, a[1] - u[1] * 7.0 + fwd[1] * 4.5, a[2] + 1.7];
                        let to = [b[0] + fwd[0] * 1.0, b[1] + fwd[1] * 1.0, b[2] + 0.6];
                        lot.shots.push((format!("pl-row{r}"), from, to, world));
                    }
                }
                ["clear"] => {
                    let mut asked = 0;
                    for c in lot.cars.iter_mut().filter(|c| c.stage == Stage::Made) {
                        let e = c.entity;
                        call(image + MISSION_ENTITY, &[e[0], e[1], 1, 1]);
                        let mut h = e;
                        call(image + DELETE_VEHICLE, &[h.as_mut_ptr() as u64]);
                        c.stage = Stage::Deleted;
                        asked += 1;
                    }
                    lot.clear_check = Some(now + 2000);
                    tracing::info!("lot: clear: {asked} cars deleted; script entity table {:?}, vehicle pool {:?}", script_pool(image), vehicle_pool(image));
                }
                ["look", model, at] => {
                    let p = nums(at);
                    if p.len() >= 4 {
                        let name = model.to_ascii_lowercase();
                        lot.look = Some(Look { key: mm3(&name), name, at: [p[0], p[1], p[2], p[3]], stage: LookStage::MakeA, next: now, task: 0, holder: [0; 4], since: 0, a: [0; 2], b: [0; 2], record: Vec::new(), dirt: 0.0 });
                        tracing::info!("lot look: {step}: started");
                    }
                }
                ["rt", label, source, at, opts @ ..] => {
                    let p = nums(at);
                    if p.len() >= 4 {
                        copy::ask(label, source, [p[0], p[1], p[2], p[3]], &opts.join(","));
                        tracing::info!("lot rt {label}: asked ({source})");
                    }
                }
                ["rtload", label, at] => {
                    let p = nums(at);
                    if p.len() >= 4 {
                        copy::ask(label, "load", [p[0], p[1], p[2], p[3]], "");
                        tracing::info!("lot rt {label}: asked from the record file");
                    }
                }
                ["rtsave"] => copy::save(image),
                ["ownof" | "unown" | "rmcar" | "owned" | "reown" | "cmp" | "reg", ..] => copy::own_step(image, me, now, &parts),
                ["peek", r] => {
                    let r: f32 = r.parse().unwrap_or(30.0);
                    let at = unplace(&call(image + GET_COORDS, &[me[0], me[1], 1]));
                    let list = super::vehicles_near(image, at, r);
                    tracing::info!("lot peek: {} vehicles within {r} m", list.len());
                    for (model, p, e) in list.into_iter().take(8) {
                        let h = super::entity_handle(image, e);
                        if h == [0; 2] {
                            continue;
                        }
                        let (items, paints, dirt, tint, plate_type, plate) = look_of(image, h);
                        delivery::inspect_furia(image, model, h, &items);
                        tracing::info!("lot peek: model {model:#018x} at ({:.1} {:.1} {:.1}): {} items [{}]; paints {:08x?}; dirt {dirt:.2}; tint {tint}; plate type {plate_type}; plate {plate}; save line {} bytes", p[0], p[1], p[2], items.len(), hexes(&items), paints.map(|x| x as u32), save_line(model, dirt, &items).len());
                    }
                }
                _ => tracing::warn!("lot: step {step:?} not understood"),
            }
        }

        // The cars, one at a time.
        let busy = lot.cars.iter().any(|c| matches!(c.stage, Stage::Asked | Stage::Making));
        if !busy && now >= lot.last_done + lot.gap {
            if let Some(c) = lot.cars.iter_mut().find(|c| c.stage == Stage::Waiting) {
                let allowed = script_pool(image).is_none_or(|(in_use, cap)| in_use + 1 <= cap as i32 - RESERVE_FOR_GAME);
                if allowed {
                    let before = call(image + HAS_MODEL_LOADED, &[c.key])[0] & 0xff;
                    call(image + REQUEST_MODEL, &[c.key]);
                    c.stage = Stage::Asked;
                    c.asked = now;
                    tracing::info!("lot: {} asked for (loaded before {before})", c.name);
                } else if now % 5000 < 120 {
                    tracing::warn!("lot: {} waits: the guard refuses ({:?})", c.name, script_pool(image));
                }
            }
        }
        let mut made_n = lot.cars.iter().filter(|x| x.stage == Stage::Made).count();
        for c in lot.cars.iter_mut() {
            match c.stage {
                Stage::Asked => {
                    let loaded = call(image + HAS_MODEL_LOADED, &[c.key])[0] & 0xff != 0;
                    if loaded && c.loaded.is_none() {
                        c.loaded = Some(now);
                    }
                    if loaded || now > c.asked + 15_000 {
                        match start_vehicle(image, native, c.key, c.bay) {
                            Some((task, holder)) => {
                                c.task = task;
                                c.holder = holder;
                                c.since = now;
                                c.stage = Stage::Making;
                            }
                            None => {
                                tracing::warn!("lot: {} not started (no task)", c.name);
                                c.stage = Stage::Failed;
                                call(image + MODEL_RELEASE, &[c.key]);
                                lot.last_done = now;
                            }
                        }
                    }
                }
                Stage::Making => {
                    let mut holder = c.holder;
                    if let Some((e, status)) = poll(image, c.task, &mut holder, c.since, now) {
                        c.holder = holder;
                        lot.last_done = now;
                        if e == [0; 2] {
                            tracing::warn!("lot: {} not made: status {status} after {} ms", c.name, now - c.since);
                            c.stage = Stage::Failed;
                            call(image + MODEL_RELEASE, &[c.key]);
                            continue;
                        }
                        c.entity = e;
                        c.made = now;
                        let (at, grounded) = settle(image, e, c.bay);
                        c.placed = at;
                        call(image + MODEL_RELEASE, &[c.key]);
                        let still = call(image + HAS_MODEL_LOADED, &[c.key])[0] & 0xff;
                        c.stage = Stage::Made;
                        made_n += 1;
                        tracing::info!(
                            "lot: {} made: asked to loaded {:?} ms, loaded to made {} ms; at ({:.2} {:.2} {:.2}) heading {:.0}, on its wheels {grounded}; model let go (loaded after {still}); {made_n} made; script entity table {:?}, vehicle pool {:?}",
                            c.name,
                            c.loaded.map(|l| l - c.asked),
                            now - c.since,
                            at[0],
                            at[1],
                            at[2],
                            f32::from_bits(call(image + GET_HEADING, &[e[0], e[1]])[0] as u32).to_degrees(),
                            script_pool(image),
                            vehicle_pool(image)
                        );
                    }
                }
                _ => {}
            }
        }
        if !lot.all_made_logged && !lot.cars.is_empty() && lot.cars.iter().all(|c| matches!(c.stage, Stage::Made | Stage::Failed | Stage::Deleted)) {
            lot.all_made_logged = true;
            let made = lot.cars.iter().filter(|c| c.stage == Stage::Made).count();
            let first = lot.cars.iter().map(|c| c.asked).filter(|&t| t > 0).min().unwrap_or(now);
            tracing::info!("lot: all asked done: {made} of {} made, {} failed, in {} ms; script entity table {:?} (before {:?}), vehicle pool {:?} (before {:?})", lot.cars.len(), lot.cars.iter().filter(|c| c.stage == Stage::Failed).count(), now - first, script_pool(image), lot.before.map(|b| b.0), vehicle_pool(image), lot.before.map(|b| b.1));
        }
        if let Some(t) = lot.clear_check.filter(|&t| now >= t) {
            lot.clear_check = None;
            let left = lot.cars.iter().filter(|c| c.stage == Stage::Deleted && call(image + DOES_EXIST, &[c.entity[0], c.entity[1]])[0] & 0xff != 0).count();
            let _ = t;
            tracing::info!("lot: clear checked: {left} still exist; script entity table {:?} (before the cars {:?}), vehicle pool {:?} (before the cars {:?})", script_pool(image), lot.before.map(|b| b.0), vehicle_pool(image), lot.before.map(|b| b.1));
        }

        // The look test.
        if let Some(lk) = lot.look.as_mut() {
            look_tick(image, native, lk, now, world, &mut lot.shots);
        }
        // The gate's round trips.
        copy::tick(image, native, me, now, world, &mut lot.shots);
        copy::own_tick(image, me, now);

        // Frames: the script camera pointed, a frame 1.5 s on, back 0.6 s later.
        if let Some((label, from, to, t0)) = lot.shots.first().cloned() {
            if world >= t0 {
                match lot.shot_stage {
                    0 => {
                        let ok = super::cam_point(image, s, from, to, 55.0);
                        tracing::info!("lot: frame {label}: camera {ok} at ({:.1} {:.1} {:.1}) looking at ({:.1} {:.1} {:.1})", from[0], from[1], from[2], to[0], to[1], to[2]);
                        lot.shot_stage = 1;
                        lot.shots[0].3 = world;
                    }
                    1 if world >= t0 + 1500 => {
                        named_shot(&label);
                        lot.shot_stage = 2;
                    }
                    2 if world >= t0 + 2100 => {
                        lot.shots.remove(0);
                        lot.shot_stage = 0;
                        if lot.shots.first().is_none_or(|n| n.3 > world + 500) {
                            super::cam_off(image, s);
                        }
                    }
                    _ => {}
                }
            }
        }

        // A line a second.
        if now >= lot.next_log {
            lot.next_log = now + 1000;
            let mut alive = 0;
            let mut moved = 0;
            let mut unloaded = Vec::new();
            let mut gone = Vec::new();
            for c in lot.cars.iter_mut().filter(|c| c.stage == Stage::Made) {
                let e = c.entity;
                if call(image + DOES_EXIST, &[e[0], e[1]])[0] & 0xff == 0 {
                    if c.gone_at.is_none() {
                        c.gone_at = Some(now);
                        tracing::warn!("lot: {} is gone {} ms after it was made", c.name, now - c.made);
                    }
                    gone.push(c.name.clone());
                    continue;
                }
                alive += 1;
                let at = unplace(&call(image + GET_COORDS, &[e[0], e[1], 1]));
                let d = super::dist(at, c.placed);
                c.moved_max = c.moved_max.max(d);
                if d > 0.3 {
                    moved += 1;
                }
                if call(image + HAS_MODEL_LOADED, &[c.key])[0] & 0xff == 0 {
                    c.unloaded_seconds += 1;
                    unloaded.push(c.name.clone());
                }
                if !c.checked60 && now >= c.made + 60_000 {
                    c.checked60 = true;
                    tracing::info!("lot: {} 60 s on: exists, moved at most {:.2} m, model unloaded for {} s", c.name, c.moved_max, c.unloaded_seconds);
                }
            }
            let p = unplace(&call(image + GET_COORDS, &[me[0], me[1], 1]));
            let wanted = call(image + GET_WANTED, &[me[0], me[1]])[0] as i32;
            let busy = !lot.cars.is_empty() || lot.look.is_some() || WALK.lock().map(|w| w.is_some()).unwrap_or(false) || !lot.shots.is_empty();
            if busy || world % 5000 < 1000 {
                tracing::info!(
                    "lot second: w {}: cars made {} alive {alive} moved {moved} model not loaded {:?} gone {:?}; vehicle pool {:?}; script entity table {:?}; wanted {wanted}; player ({:.2} {:.2} {:.2})",
                    world / 1000,
                    lot.cars.iter().filter(|c| matches!(c.stage, Stage::Made)).count(),
                    unloaded,
                    gone,
                    vehicle_pool(image),
                    script_pool(image),
                    p[0],
                    p[1],
                    p[2]
                );
            }
        }
    }
}

/// The middle of the bays asked for (or of the grid's first 24).
fn grid_middle(lot: &Lot) -> Option<[f32; 3]> {
    let g = grid()?;
    let n = if lot.cars.is_empty() { 24 } else { lot.cars.len() };
    let bays: Vec<[f32; 4]> = (0..n).map(|k| g.bay(k)).collect();
    let m = bays.iter().fold([0.0f32; 3], |a, b| [a[0] + b[0], a[1] + b[1], a[2] + b[2]]);
    Some([m[0] / n as f32, m[1] / n as f32, m[2] / n as f32])
}

/// The look test's steps (see the module's head).
///
/// # Safety
/// As `call`, on the maker thread.
unsafe fn look_tick(image: usize, native: usize, lk: &mut Look, now: u64, world: u64, shots: &mut Vec<(String, [f32; 3], [f32; 3], u64)>) {
    if now < lk.next {
        return;
    }
    let right = dir(lk.at[3] - 90.0);
    let b_at = [lk.at[0] + right[0] * 3.5, lk.at[1] + right[1] * 3.5, lk.at[2], lk.at[3]];
    // SAFETY: by contract, throughout.
    unsafe {
        match lk.stage {
            LookStage::MakeA | LookStage::MakeB => {
                let at = if lk.stage == LookStage::MakeA { lk.at } else { b_at };
                if !script_pool(image).is_none_or(|(in_use, cap)| in_use + 1 <= cap as i32 - RESERVE_FOR_GAME) {
                    lk.next = now + 1000;
                    return;
                }
                if lk.since == 0 {
                    lk.since = now;
                    call(image + REQUEST_MODEL, &[lk.key]);
                }
                if call(image + HAS_MODEL_LOADED, &[lk.key])[0] & 0xff == 0 && now < lk.since + 15_000 {
                    return;
                }
                tracing::info!("lot look: model {} loaded after {} ms", lk.name, now - lk.since);
                match start_vehicle(image, native, lk.key, at) {
                    Some((task, holder)) => {
                        lk.task = task;
                        lk.holder = holder;
                        lk.since = now;
                        lk.stage = if lk.stage == LookStage::MakeA { LookStage::WaitA } else { LookStage::WaitB };
                    }
                    None => {
                        tracing::warn!("lot look: {} not started", lk.name);
                        lk.stage = LookStage::Done;
                    }
                }
            }
            LookStage::WaitA | LookStage::WaitB => {
                let mut holder = lk.holder;
                let Some((e, status)) = poll(image, lk.task, &mut holder, lk.since, now) else { return };
                lk.holder = holder;
                if e == [0; 2] {
                    tracing::warn!("lot look: {} not made: status {status}", lk.name);
                    lk.stage = LookStage::Done;
                    return;
                }
                let a_side = lk.stage == LookStage::WaitA;
                let (at, grounded) = settle(image, e, if a_side { lk.at } else { b_at });
                let (items, paints, dirt, _, _, plate) = look_of(image, e);
                tracing::info!("lot look: car {} ({}) made at ({:.2} {:.2} {:.2}), on its wheels {grounded}; stock: {} items [{}], paints {:08x?}, dirt {dirt:.2}, plate {plate}", if a_side { "A" } else { "B" }, lk.name, at[0], at[1], at[2], items.len(), hexes(&items), paints.map(|x| x as u32));
                if a_side {
                    lk.a = e;
                    customise(image, e);
                    lk.stage = LookStage::ReadA;
                } else {
                    lk.b = e;
                    for &item in &lk.record {
                        call(image + ADD_MOD_ITEM, &[e[0], e[1], u64::from(item)]);
                    }
                    call(image + DIRT_SET, &[e[0], e[1], f(lk.dirt)]);
                    tracing::info!("lot look: the record applied to car B: {} items, dirt {:.2}", lk.record.len(), lk.dirt);
                    lk.stage = LookStage::ReadB;
                }
                lk.next = now + 3000;
                lk.since = 0;
            }
            LookStage::ReadA => {
                let (items, paints, dirt, tint, plate_type, plate) = look_of(image, lk.a);
                lk.record = items.clone();
                lk.dirt = dirt;
                let line = save_line(lk.key, dirt, &items);
                tracing::info!("lot look: car A's record: {} items [{}]; paints {:08x?}; dirt {dirt:.2}; tint {tint}; plate type {plate_type}; plate {plate}", items.len(), hexes(&items), paints.map(|x| x as u32));
                tracing::info!("lot look: the save line ({} bytes): {line}", line.len());
                lk.stage = LookStage::MakeB;
                lk.next = now;
            }
            LookStage::ReadB => {
                let (a_items, a_paints, a_dirt, a_tint, a_plate_type, a_plate) = look_of(image, lk.a);
                let (b_items, b_paints, b_dirt, b_tint, b_plate_type, b_plate) = look_of(image, lk.b);
                let only_a: Vec<u32> = a_items.iter().copied().filter(|x| !b_items.contains(x)).collect();
                let only_b: Vec<u32> = b_items.iter().copied().filter(|x| !a_items.contains(x)).collect();
                tracing::info!("lot look: car B read back: {} items [{}]; paints {:08x?}; dirt {b_dirt:.2}; tint {b_tint}; plate type {b_plate_type}; plate {b_plate}", b_items.len(), hexes(&b_items), b_paints.map(|x| x as u32));
                tracing::info!(
                    "lot look: compared: items A {} B {}, only on A [{}], only on B [{}]; paints equal {} (A {:08x?}); dirt A {a_dirt:.2} B {b_dirt:.2}; tint A {a_tint} B {b_tint}; plate type A {a_plate_type} B {b_plate_type}; plate A {a_plate} B {b_plate}",
                    a_items.len(),
                    b_items.len(),
                    hexes(&only_a),
                    hexes(&only_b),
                    a_paints == b_paints,
                    a_paints.map(|x| x as u32)
                );
                // Frames: both from 8 m in front of their middle, then each
                // from the same angle (front three-quarter, 6 m).
                let fwd = dir(lk.at[3]);
                let mid = [(lk.at[0] + b_at[0]) / 2.0, (lk.at[1] + b_at[1]) / 2.0, lk.at[2] + 0.8];
                let pair_from = [mid[0] + fwd[0] * 8.0 - right[0] * 2.0, mid[1] + fwd[1] * 8.0 - right[1] * 2.0, mid[2] + 1.6];
                shots.push(("pl-look-pair".to_owned(), pair_from, mid, world));
                for (label, c) in [("pl-look-a", lk.at), ("pl-look-b", b_at)] {
                    let t = [c[0], c[1], c[2] + 0.7];
                    let from = [t[0] + fwd[0] * 4.5 - right[0] * 3.0, t[1] + fwd[1] * 4.5 - right[1] * 3.0, t[2] + 1.2];
                    shots.push((label.to_owned(), from, t, world));
                }
                let back = [mid[0] - fwd[0] * 8.0 + right[0] * 2.0, mid[1] - fwd[1] * 8.0 + right[1] * 2.0, mid[2] + 1.6];
                shots.push(("pl-look-rear".to_owned(), back, mid, world));
                lk.stage = LookStage::Done;
                call(image + MODEL_RELEASE, &[lk.key]);
            }
            LookStage::Done => {}
        }
    }
}

/// Car A customised: its last possible preset, one other item in each paint
/// slot and in up to six other slots of its kit, dirt 0.7.
///
/// # Safety
/// As `call`, on the maker thread.
unsafe fn customise(image: usize, e: [u64; 2]) {
    // SAFETY: by contract, throughout.
    unsafe {
        let mut slot = 0u64;
        call(image + PRESETS, &[e[0], e[1], &mut slot as *mut u64 as u64]);
        let presets = array_u32(slot);
        if let Some(&p) = presets.last() {
            call(image + APPLY_PRESET, &[e[0], e[1], u64::from(p)]);
        }
        let on = items_on(image, e);
        let (ok, kit) = kit_items(image, e);
        // The kit's items by slot.
        let mut slots: Vec<(u32, Vec<u32>)> = Vec::new();
        for &item in &kit {
            let sl = call(image + ITEM_SLOT, &[u64::from(item)])[0] as u32;
            match slots.iter_mut().find(|x| x.0 == sl) {
                Some(x) => x.1.push(item),
                None => slots.push((sl, vec![item])),
            }
        }
        tracing::info!("lot look: car A: {} possible presets [{}], the last given; then {} items on it; kit {ok}: {} items in {} slots: {}", presets.len(), hexes(&presets), on.len(), kit.len(), slots.len(), slots.iter().map(|(s, l)| format!("{s:08x}:{}", l.len())).collect::<Vec<_>>().join(" "));
        let paint_slots: Vec<u32> = PAINT_SLOTS.iter().map(|p| p.0).collect();
        let mut chosen = Vec::new();
        let mut others = 0;
        for (sl, list) in &slots {
            if list.len() < 2 || *sl == u32::MAX {
                continue;
            }
            let paint = paint_slots.contains(sl);
            if !paint && others >= 6 {
                continue;
            }
            // The middle of the slot's list that is not on it now.
            let free: Vec<u32> = list.iter().copied().filter(|x| !on.contains(x)).collect();
            if let Some(&item) = free.get(free.len() / 2) {
                call(image + ADD_MOD_ITEM, &[e[0], e[1], u64::from(item)]);
                chosen.push((*sl, item));
                if !paint {
                    others += 1;
                }
            }
        }
        call(image + DIRT_SET, &[e[0], e[1], f(0.7)]);
        tracing::info!("lot look: car A given {} items (slot:item) {}; dirt 0.7", chosen.len(), chosen.iter().map(|(s, i)| format!("{s:08x}:{i:08x}")).collect::<Vec<_>>().join(" "));
    }
}

/// The scout's lines (design\PARKING-LOT.md 5.1, items 1, 4, 5, 6, 7, 9).
///
/// # Safety
/// As `call`.
unsafe fn scout(image: usize, me: [u64; 2]) -> [f32; 3] {
    // SAFETY: by contract, throughout.
    unsafe {
        let p = unplace(&call(image + GET_COORDS, &[me[0], me[1], 1]));
        let h = f32::from_bits(call(image + GET_HEADING, &[me[0], me[1]])[0] as u32).to_degrees();
        let q = place([p[0], p[1], p[2]]);
        let interior_at = call(image + INTERIOR_AT, &[q[0], q[1]])[0] as u32;
        let interior_of = call(image + INTERIOR_OF, &[me[0], me[1]])[0] as u32;
        let wanted = call(image + GET_WANTED, &[me[0], me[1]])[0] as i32;
        let mut node = [0u64; 4];
        let mut nh = [0f32; 4];
        let found = call(image + CLOSEST_NODE_HEADING, &[q[0], q[1], node.as_mut_ptr() as u64, nh.as_mut_ptr() as u64, 1])[0] & 0xff != 0;
        let np = unplace(&node);
        tracing::info!(
            "lot scout: player ({:.2} {:.2} {:.2}) heading {h:.1}; interior at the spot {interior_at:#x}, his {interior_of:#x}; wanted {wanted}; road node found {found} at ({:.2} {:.2} {:.2}) heading {:.0}, {:.1} m off; vehicle pool {:?}; script entity table {:?}",
            p[0],
            p[1],
            p[2],
            np[0],
            np[1],
            np[2],
            nh[0],
            ((np[0] - p[0]).powi(2) + (np[1] - p[1]).powi(2)).sqrt(),
            vehicle_pool(image),
            script_pool(image)
        );
        // Ground heights: 3 m grid, 90 m across, rows from south to north.
        for j in 0..31 {
            let y = p[1] - 45.0 + j as f32 * 3.0;
            let row: Vec<String> = (0..31)
                .map(|i| {
                    let x = p[0] - 45.0 + i as f32 * 3.0;
                    let gq = place([x, y, p[2] + 40.0]);
                    let mut out = [0u64; 4];
                    let mut normal = [0u64; 4];
                    let ok = call(image + GROUND_Z, &[gq[0], gq[1], out.as_mut_ptr() as u64, normal.as_mut_ptr() as u64])[0] & 0xff != 0;
                    let z = f32::from_bits(out[0] as u32);
                    let inside = call(image + INTERIOR_AT, &place([x, y, z + 1.0]))[0] as u32 != 0;
                    if ok && z.is_finite() { format!("{z:6.1}{}", if inside { "i" } else { " " }) } else { "     . ".to_owned() }
                })
                .collect();
            tracing::info!("lot scout ground: y {y:8.1} (x from {:.1}, 3 m apart): {}", p[0] - 45.0, row.join(""));
        }
        p
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn bays_lie_along_and_across_the_rows() {
        let g = super::Grid { origin: [0.0, 0.0, 1.0], carh: 90.0, rowdir: 0.0, step: 3.0, rowstep: 8.0, perrow: 4, flip: true };
        let b1 = g.bay(1);
        assert!((b1[0]).abs() < 1e-4 && (b1[1] - 3.0).abs() < 1e-4);
        // The second row 8 m to the right of north (east), facing the other way.
        let b4 = g.bay(4);
        assert!((b4[0] - 8.0).abs() < 1e-4 && b4[1].abs() < 1e-4, "{b4:?}");
        assert!((b4[3] - 270.0).abs() < 1e-4);
    }

    #[test]
    fn headings_match_directions() {
        let d = super::dir(90.0);
        assert!((d[0] + 1.0).abs() < 1e-5 && d[1].abs() < 1e-5);
        assert!((super::heading_of(-1.0, 0.0) - 90.0).abs() < 1e-3);
        assert!((super::heading_of(0.0, 1.0)).abs() < 1e-3);
    }

    #[test]
    fn the_save_line_is_compact() {
        let line = super::save_line(0x1234, 0.7, &[0xdead_beef, 1]);
        assert_eq!(line, "l look 0000000000001234 0.70 2 deadbeef 00000001");
    }

    #[test]
    fn the_models_are_distinct() {
        let mut m = super::MODELS.to_vec();
        m.sort_unstable();
        m.dedup();
        assert_eq!(m.len(), 36);
    }
}
