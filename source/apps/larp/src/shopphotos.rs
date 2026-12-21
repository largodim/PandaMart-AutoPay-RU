//! Photos for the shop's sales pages (photo engineer, 2026-12-11; the
//! owner: "spawn in each vic and screenshot for sales page and teleport to
//! each building to screenshot for sale"). A test tool: nothing runs unless
//! `LARP_SHOP_PHOTOS` is set (with `LARP_SHOP=1`, whose PLAYER_PED_ID hook
//! calls [`tick`]), and it needs `LARP_CAPTURE` for the pictures.
//!
//! `LARP_SHOP_PHOTOS=<job>[,<job>...]`, a job being
//! - `vehicles[:from[:count]]`: the catalogue's vehicle rows (the shop's
//!   list at run time, `vehicles.tsv` order: the rows whose key is
//!   joaat("vehiclespec_<model>_base_spec_item")), from row `from` of them;
//! - `buildings[:from[:count]]`: the garages and homes (the 30 property
//!   rows), the businesses and the empire's operations;
//! - `scout`: a picture of each photo spot with nothing in it.
//!
//! A vehicle is made with the title's VI_CREATE_VEHICLE_ASYNC (0x4a80260)
//! the way the interiors engineer makes props (base-larp-int, shoprooms.rs;
//! phone-mod\INTERIORS.md): on one script thread, with one script frame of
//! the scripts' Native module pushed so its own Task`1<RSGS.Core.Vehicle>
//! index is used (0xafa in the title's own calls, phone-mod\args-smoke.txt),
//! the task pinned (0x381a110 / 0x205d410) until it is done (+0x12 == 5,
//! entity at +0x28). The block is the 12 cells the title's own calls pass
//! [M: args-smoke.txt, the phone's delivery]: model key (u64: MurmurHash3
//! of the lower-cased model name), 0, 0, -1 << 32, place, 0, flags 0x10100,
//! 0, 1, -1.0f << 32, 0; then the cancellation token (0) and the task type.
//! It is placed on the ground, made clean, held still, photographed from a
//! three-quarter front view scaled to GET_MODEL_DIMENSIONS, deleted
//! (DELETE_VEHICLE on the same thread) and checked gone 1 s later.
//!
//! The camera is a script camera [D, Ghidra ph50; the sequence is
//! scripthook-vi's trainer freecam (GPL-3.0-or-later), re-made here]:
//! CREATE_CAMERA 0x3ccfe80 (0x019286a9 "default_scripted_camera", 1),
//! SET_CAM_ACTIVE 0x3cd64a0, RENDER_SCRIPT_CAMS 0x3cd5ee0 (1, 0, 0, 1, 0, 0),
//! SET_CAM_COORD 0x3cd6540 (cam, place 2, 0), POINT_CAM_AT_COORD 0x3cd5500
//! (cam, place 2), SET_CAM_FOV 0x3cd6640, DESTROY_CAM 0x3cd00e0. A camera belongs to the script that
//! made it: it is made on the maker thread, after a creation there
//! succeeded (a thread that may own things). The player is made invisible
//! and held still near the camera, so the world streams around it.
//!
//! Buildings: the place to show is the door (shopentry.rs WAYS: door with
//! the heading that faces out), the business spot (business.rs: the heading
//! faces the building) or the empire operation's spot (no heading). The
//! camera goes 12 to 18 m out from it, 3 m above the ground there, looking
//! at it: the first direction (from the facing out, then 30 degrees either
//! side, and so on) whose ground stays low all the way out (GET_GROUND_Z
//! 0x3e85910 from 40 m up; a roof or a wall in between reads high). Homes
//! also get a picture from the place inside (`<key>-inside`).
//!
//! Pictures are asked for by name (`veh-<key>`, `bld-<key>`,
//! `bld-<key>-inside`, `spot-<name>`): the capture saves the next frame
//! under that name (crates/larp-gpu capture.rs, a `now` file with text).
//!
//! Script runtime reads (`script_block`, `program`, `types`,
//! `import_program`, `with_program`) and `mm3` are the interiors engineer's
//! (base-larp-int shoprooms.rs, which credits scripthook-vi's vi_script.h
//! layout and CptnTrainer's scriptspawn pin/unpin RVAs, AGPL-3.0 with
//! attribution terms), copied here so this branch does not depend on it.

use crate::modaddr::Addr;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

use crate::shop::call;

const GET_ENTITY_COORDS: Addr = Addr(0x3c0_9d00);
const SET_ENTITY_COORDS: Addr = Addr(0x3c1_3760);
const SET_ENTITY_COORDS_NO_OFFSET: Addr = Addr(0x3c1_36d0);
const SET_ENTITY_HEADING: Addr = Addr(0x3c1_3b80);
const GET_ENTITY_HEADING: Addr = Addr(0x3c0_9ed0);
/// SET_ENTITY_ROTATION (entity 2, rot 2, order u32, bool) [D: INTERIORS.md].
/// SET_ENTITY_HEADING did not turn a made vehicle (run 251: every one
/// faced north, its rear to the camera). Its angles are RADIANS [M, run
/// 252: a yaw of 140 turned the car to 140 rad = 101 degrees, and
/// GET_ENTITY_HEADING read 1.77].
const SET_ENTITY_ROTATION: Addr = Addr(0x3c1_4d00);
const FREEZE_ENTITY_POSITION: Addr = Addr(0x3c0_8a00);
const SET_ENTITY_VISIBLE: Addr = Addr(0x3c1_4f80);
const SET_ENTITY_AS_MISSION_ENTITY: Addr = Addr(0x3c1_2f00);
const DOES_ENTITY_EXIST: Addr = Addr(0x3c0_7510);
const GET_ENTITY_MODEL: Addr = Addr(0x3c0_a460);
const REQUEST_COLLISION_AT_COORD: Addr = Addr(0x446_9e80);
/// SET_FOCUS_POS_AND_VEL (place 2, velocity 2) / CLEAR_FOCUS () [D: ph54]:
/// the world streams around the boats' water spot while the player stays
/// on land (run 252: a player put over the water swam, and the game's swim
/// box showed in the pictures).
const SET_FOCUS: Addr = Addr(0x446_a220);
const CLEAR_FOCUS: Addr = Addr(0x445_c750);
/// SET_ENTITY_INVINCIBLE (entity 2, bool) [D: ph54] (run 252: the player,
/// held in the air behind the camera, was hurt: red edges and the health
/// box in the pictures).
const SET_ENTITY_INVINCIBLE: Addr = Addr(0x3c1_4370);
/// Wanted level [D: ph55]: CLEAR_PLAYER_WANTED_LEVEL 0x3e83400 (ped 2),
/// GET_PLAYER_WANTED_LEVEL 0x3e885a0 (ped 2), SET_MAX_WANTED_LEVEL 0x3e90b70
/// (int), GET_MAX_WANTED_LEVEL 0x3e86760 (). Run 253: the player standing
/// on the airport's apron got three stars after ~30 vehicles; the game then
/// showed its map box and the stars in every picture, and police came.
const CLEAR_WANTED: Addr = Addr(0x3e8_3400);
const GET_WANTED: Addr = Addr(0x3e8_85a0);
const SET_MAX_WANTED: Addr = Addr(0x3e9_0b70);
const GET_MAX_WANTED: Addr = Addr(0x3e8_6760);
/// HAS_MODEL_LOADED (model u64): run 253's riata was made and in place
/// but not drawn when shot 1.5 s later.
const HAS_MODEL_LOADED: Addr = Addr(0x446_95e0);
/// GET_GROUND_Z (place 2, float out*, place out*) [D: handler 0x143e85910;
/// it writes one float, run 98].
const GROUND_Z: Addr = Addr(0x3e8_5910);
/// GET_WATER_HEIGHT (place 2, float out*) [D: ph51 0x144a879a0].
const WATER_HEIGHT: Addr = Addr(0x4a8_79a0);
const GET_INTERIOR_AT_COORDS: Addr = Addr(0x3e8_5d40);
const LOS_PROBE: Addr = Addr(0x446_2e00);
const SHAPE_RESULT: Addr = Addr(0x445_f390);
const PIN_INTERIOR: Addr = Addr(0x3e8_e980);
const UNPIN_INTERIOR: Addr = Addr(0x3e9_2fc0);
const IS_INTERIOR_READY: Addr = Addr(0x3e8_bdf0);
/// CLEAR_AREA (place 2, radius, flags u64) [D: ph51 0x143e82f40].
const CLEAR_AREA: Addr = Addr(0x3e8_2f40);
const PED_DENSITY: Addr = Addr(0x4bd_8960);
const SCENARIO_DENSITY: Addr = Addr(0x4bd_b5e0);
const AMBIENT_DENSITY: Addr = Addr(0x4bd_bd40);
const VEHICLE_DENSITY: Addr = Addr(0x4a9_2990);
const PARKED_DENSITY: Addr = Addr(0x4a9_08c0);
const RANDOM_DENSITY: Addr = Addr(0x4a9_0fd0);
/// VI_CREATE_VEHICLE_ASYNC: 12 block cells, token, task type [D: 0x144a80260
/// -> 0x144ab82c0(&cells, cell 12, cell 13 as u32)].
const CREATE_VEHICLE: Addr = Addr(0x4a8_0260);
/// DELETE_VEHICLE (pointer to the 2-cell handle) [D: ph50 0x144a80530].
const DELETE_VEHICLE: Addr = Addr(0x4a8_0530);
/// SET_VEHICLE_ON_GROUND_PROPERLY (vehicle 2, bool, int, bool) -> bool [D: ph50].
const VEHICLE_ON_GROUND: Addr = Addr(0x4a9_4020);
/// SET_VEHICLE_DIRT_LEVEL (vehicle 2, float) [D: ph51].
const VEHICLE_DIRT: Addr = Addr(0x4a9_2aa0);
/// GET_MODEL_DIMENSIONS (model u64, min*, max*) [D: ph50 0x143e867b0].
const MODEL_DIMENSIONS: Addr = Addr(0x3e8_67b0);
/// IS_THIS_MODEL_A_BOAT / helicopter / plane (model u64) (shop.rs).
const IS_BOAT: Addr = Addr(0x4a8_97e0);
const IS_HELI: Addr = Addr(0x4a8_98a0);
const IS_PLANE: Addr = Addr(0x4a8_9900);
/// IS_MODEL_IN_CDIMAGE (model u64) (shoprooms.rs).
const IS_MODEL_IN_CDIMAGE: Addr = Addr(0x446_99e0);
/// Catalogue rows whose item name is not the model's (run 252: firetruk
/// refused at once, status 7): the model names tried instead, first one
/// the title has (scripthook-vi's model list [C]: "firetruk2" = Pumper).
const ALIASES: [(&str, &[&str]); 2] = [("firetruk", &["firetruk2", "firetruk"]), ("submersible", &["submersible", "submersible2", "sub", "submarine"])];
const CREATE_CAMERA: Addr = Addr(0x3cc_fe80);
const SET_CAM_ACTIVE: Addr = Addr(0x3cd_64a0);
const RENDER_SCRIPT_CAMS: Addr = Addr(0x3cd_5ee0);
const SET_CAM_COORD: Addr = Addr(0x3cd_6540);
const POINT_CAM_AT_COORD: Addr = Addr(0x3cd_5500);
const SET_CAM_FOV: Addr = Addr(0x3cd_6640);
const DESTROY_CAM: Addr = Addr(0x3cd_00e0);
/// The running script's owner id [D: FUN_144f61e80(u32 out*); ph52/ph53]:
/// 0 when the script on this thread may own nothing. CREATE_CAMERA goes
/// through FUN_140a54d90, which then gives a null handler and the camera's
/// registration (FUN_140d3b910) calls through it: so no camera without one.
const SCRIPT_OWNER: Addr = Addr(0x4f6_1e80);
/// joaat("default_scripted_camera") (scripthook-vi's script hash names).
const SCRIPTED_CAMERA: u64 = 0x0192_86a9;
/// SET_CLOCK_TIME (h, m, s, bool), PAUSE_CLOCK (bool, bool) [D: ph50].
const SET_CLOCK_TIME: Addr = Addr(0x3cd_69a0);
const PAUSE_CLOCK: Addr = Addr(0x3cd_53c0);
/// SET_WEATHER_TYPE (hash, 4 bools, float, 2 bools) [D: ph50]; 0x614a1f91
/// sunny (scripthook-vi's trainer list [C]).
const SET_WEATHER_TYPE: Addr = Addr(0x3e9_20d0);
const WEATHER_SUNNY: u64 = 0x614a_1f91;
const THREAD_ID: Addr = Addr(0x446_8ff0);
const SCRIPT_HASH: Addr = Addr(0x445_e0b0);
const TASK_PIN: Addr = Addr(0x381_a110);
const TASK_UNPIN: Addr = Addr(0x205_d410);
/// MurmurHash3 of "System.Threading.Tasks.Task`1<RSGS.Core.Vehicle>"
/// (scripthook-vi's NativeDB names the type [C]; phone-mod\tools\mm3.py).
const VEHICLE_TASK: u64 = 0xb160_382e_3f59_ff92;
/// The scripts' "Native" module (RSGS.Core).
const NATIVE_MODULE: u32 = 0x4839_1b87;

#[cfg(target_os = "linux")]
use larp_loader::win::{GetCurrentProcess, ReadProcessMemory};
#[cfg(windows)]
unsafe extern "system" {
    fn GetCurrentProcess() -> isize;
    fn ReadProcessMemory(process: isize, at: usize, to: *mut u8, len: usize, read: *mut usize) -> i32;
}

/// `len` bytes at `at`, or none if any cannot be read.
fn read(at: usize, len: usize) -> Option<Vec<u8>> {
    if at < 0x1_0000 || at >> 47 != 0 || len == 0 || len > 0x40_0000 {
        return None;
    }
    let mut to = vec![0u8; len];
    let mut got = 0usize;
    // SAFETY: writes at most `len` bytes into `to`; fails, not faults, on
    // memory that cannot be read.
    let ok = unsafe { ReadProcessMemory(GetCurrentProcess(), at, to.as_mut_ptr(), len, &mut got) };
    (ok != 0 && got == len).then_some(to)
}

fn u64_at(b: &[u8], at: usize) -> u64 {
    b.get(at..at + 8).map_or(0, |c| u64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]]))
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    b.get(at..at + 4).map_or(0, |c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
}

fn read_u64(at: usize) -> Option<u64> {
    read(at, 8).map(|b| u64_at(&b, 0))
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// A place as natives take it: x and y in the first cell, z in the second.
fn place(v: [f32; 3]) -> [u64; 2] {
    [u64::from(v[0].to_bits()) | u64::from(v[1].to_bits()) << 32, u64::from(v[2].to_bits())]
}

fn unplace(r: &[u64]) -> [f32; 3] {
    [f32::from_bits(r[0] as u32), f32::from_bits((r[0] >> 32) as u32), f32::from_bits(r[1] as u32)]
}

fn f(v: f32) -> u64 {
    u64::from(v.to_bits())
}

fn switch(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.trim().is_empty())
}

/// Heading (degrees, 0 north, counter-clockwise as the title's) that faces
/// along (dx, dy); and the flat direction a heading faces.
fn heading(dx: f32, dy: f32) -> f32 {
    (-dx).atan2(dy).to_degrees().rem_euclid(360.0)
}

fn facing(h: f32) -> (f32, f32) {
    let a = h.to_radians();
    (-a.sin(), a.cos())
}

// ---------------------------------------------------------------------------
// The script runtime (the interiors engineer's reads, shoprooms.rs).

/// The calling thread's script block: the TLS slot whose +0x1478 holds a
/// script thread.
fn script_block(image: usize) -> Option<usize> {
    #[cfg(target_os = "linux")]
    if !larp_loader::win::title_thread() {
        return None;
    }
    let t: usize;
    // SAFETY: reads the thread's own TLS array pointer (gs:[0x58] on x64
    // Windows); nothing is written.
    unsafe { std::arch::asm!("mov {}, gs:[0x58]", out(reg) t, options(nostack, readonly, preserves_flags)) };
    let slots = read(t, 64 * 8)?;
    (0..64).find_map(|i| {
        let b = u64_at(&slots, i * 8) as usize;
        let thread = read_u64(b + 0x1478)? as usize;
        let vt = read_u64(thread)? as usize;
        (vt >= image && vt < image + 0xb20_0000).then_some(b)
    })
}

fn script_thread(image: usize) -> Option<usize> {
    let b = script_block(image)?;
    read_u64(b + 0x1478).map(|t| t as usize).filter(|&t| t != 0)
}

/// The program of the calling thread's innermost script frame (reads only).
fn program(image: usize) -> Option<usize> {
    let thread = script_thread(image)?;
    let h = read(thread, 0x60)?;
    let (base, mut fr) = (u64_at(&h, 0x40) as usize, u64_at(&h, 0x48) as usize);
    for _ in 0..64 {
        if fr < base || fr == 0 {
            return None;
        }
        let b = read(fr, 0x20)?;
        if u64_at(&b, 0x18) != 0 {
            let prog = u64_at(&b, 8) as usize;
            let version = read(prog + 0x18, 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]));
            return (version == 111).then_some(prog);
        }
        fr -= 56;
    }
    None
}

fn program_name(prog: usize) -> u32 {
    read(prog + 0x10, 4).map_or(0, |b| u32_at(&b, 0))
}

/// The index of the type with id `hash` in a program's type table.
fn token_of(prog: usize, hash: u64) -> Option<u32> {
    let (tab, head) = (read_u64(prog + 0x148)?, read(prog + 0x144, 4)?);
    let n = u32_at(&head, 0).min(256) as usize;
    let entries = read(tab as usize, n * 24)?;
    for i in 0..n {
        let m = u64_at(&entries, i * 24) as usize;
        let (first, end) = (u32_at(&entries, i * 24 + 16), u32_at(&entries, i * 24 + 20));
        if end <= first || end - first > 20_000 {
            continue;
        }
        let Some(recs) = read_u64(m + 0x30).map(|v| v as usize) else { continue };
        let Some(all) = read(recs, (end - first) as usize * 0x88) else { continue };
        for k in 0..(end - first) as usize {
            if u64_at(&all, k * 0x88 + 0x10) == hash {
                return Some(first + k as u32);
            }
        }
    }
    None
}

fn import_program(prog: usize, name: u32) -> Option<usize> {
    let (tab, head) = (read_u64(prog + 0x148)? as usize, read(prog + 0x144, 4)?);
    let n = (u32_at(&head, 0) as usize).min(4096);
    let entries = read(tab, n * 24)?;
    (0..n).find(|&i| u32_at(&entries, i * 24 + 8) == name).map(|i| u64_at(&entries, i * 24) as usize).filter(|&p| p != 0)
}

/// Runs `f` with one script frame of program `prog` pushed on the calling
/// thread's script thread (shoprooms.rs `with_program`: natives then make
/// their Task objects with `prog`'s runtime types).
///
/// # Safety
/// On a script thread of the title, inside a native call.
unsafe fn with_program<R>(image: usize, prog: usize, f: impl FnOnce() -> R) -> Option<R> {
    let t = script_thread(image)?;
    let h = read(t, 0x98)?;
    let (base, cur, end) = (u64_at(&h, 0x40) as usize, u64_at(&h, 0x48) as usize, u64_at(&h, 0x58) as usize);
    let (locals, stack) = (u64_at(&h, 0x70) as usize, u64_at(&h, 0x90) as usize);
    let code = read_u64(prog + 0xe8)? as usize;
    if base == 0 || cur == 0 || locals == 0 || stack == 0 || code == 0 || cur + 56 < base || (cur + 56 - base) % 56 != 0 {
        return None;
    }
    let frame = cur + 56;
    if frame + 56 > end {
        return None;
    }
    // SAFETY: the next frame slot of this thread's own frame area (checked
    // in bounds above), unused while this thread is inside a native call;
    // the current frame pointer is put back before returning.
    unsafe {
        std::ptr::write_bytes(frame as *mut u8, 0, 56);
        *(frame as *mut usize) = code;
        *((frame + 0x08) as *mut usize) = prog;
        *((frame + 0x10) as *mut usize) = stack;
        *((frame + 0x18) as *mut usize) = locals;
        *((frame + 0x20) as *mut usize) = locals;
        *((t + 0x48) as *mut usize) = frame;
    }
    let r = f();
    // SAFETY: as above.
    unsafe { *((t + 0x48) as *mut usize) = cur };
    Some(r)
}

/// MurmurHash3_x64_128 (seed 0), low 64 bits: the title's 64-bit model keys
/// (of the lower-cased name) and script type ids (shoprooms.rs `mm3`).
pub(crate) fn mm3(text: &str) -> u64 {
    const C1: u64 = 0x87c3_7b91_1142_53d5;
    const C2: u64 = 0x4cf5_ad43_2745_937f;
    fn fmix(mut k: u64) -> u64 {
        k ^= k >> 33;
        k = k.wrapping_mul(0xff51_afd7_ed55_8ccd);
        k ^= k >> 33;
        k = k.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
        k ^ (k >> 33)
    }
    let data = text.as_bytes();
    let (mut h1, mut h2) = (0u64, 0u64);
    let blocks = data.len() / 16;
    for i in 0..blocks {
        let b = &data[i * 16..i * 16 + 16];
        let mut k1 = u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]);
        let mut k2 = u64::from_le_bytes([b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]]);
        k1 = k1.wrapping_mul(C1).rotate_left(31).wrapping_mul(C2);
        h1 ^= k1;
        h1 = h1.rotate_left(27).wrapping_add(h2).wrapping_mul(5).wrapping_add(0x52dc_e729);
        k2 = k2.wrapping_mul(C2).rotate_left(33).wrapping_mul(C1);
        h2 ^= k2;
        h2 = h2.rotate_left(31).wrapping_add(h1).wrapping_mul(5).wrapping_add(0x3849_5ab5);
    }
    let tail = &data[blocks * 16..];
    let (mut k1, mut k2) = (0u64, 0u64);
    for i in (8..tail.len()).rev() {
        k2 ^= u64::from(tail[i]) << ((i - 8) * 8);
    }
    if tail.len() > 8 {
        h2 ^= k2.wrapping_mul(C2).rotate_left(33).wrapping_mul(C1);
    }
    for i in (0..tail.len().min(8)).rev() {
        k1 ^= u64::from(tail[i]) << (i * 8);
    }
    if !tail.is_empty() {
        h1 ^= k1.wrapping_mul(C1).rotate_left(31).wrapping_mul(C2);
    }
    let len = data.len() as u64;
    h1 ^= len;
    h2 ^= len;
    h1 = h1.wrapping_add(h2);
    h2 = h2.wrapping_add(h1);
    h1 = fmix(h1);
    h2 = fmix(h2);
    h1.wrapping_add(h2)
}

// ---------------------------------------------------------------------------
// What is photographed.

/// One building: the row's key, its name, the point to show and the
/// heading that faces out from it (None: not known, the open side is
/// looked for), and for a home the place inside (x, y, z, heading).
#[derive(Clone)]
struct Site {
    key: u32,
    /// The picture's name after `bld-`: the key in hex, or `pt-<name>` for
    /// a place whose row is not known.
    file: String,
    name: String,
    at: [f32; 3],
    out: Option<f32>,
    inside: Option<[f32; 4]>,
}

/// The three garages of the 30 property rows that shopentry.rs has no way
/// for (their shown name is only "Garage"): map points of CptnTrainer's map
/// data (CC BY 4.0; shopgoto.rs POINTS). Persistence Road Garage is
/// 846ae545 (its blip, FINDINGS.md run 91); Diablo Roofing and Pegassi
/// Residences Garage are 1d285cdb / 3bb3ec12 in an order not known, so
/// they are photographed under their place names (key 0).
pub(crate) const LOOSE_GARAGES: [(u32, &str, [f32; 3]); 3] = [
    (0x846a_e545, "Persistence Road Garage", [-1709.16, 2633.99, 14.01]),
    (0, "Diablo Roofing", [-1364.96, -378.16, 4.17]),
    (0, "Pegassi Residences Garage", [-2.88, -1002.5, 5.33]),
];

fn slug(name: &str) -> String {
    let s: String = name.to_ascii_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    s.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-")
}

fn sites() -> Vec<Site> {
    let mut v = Vec::new();
    let catalog = larp_hle::settings::shop::catalog();
    let shown = |key: u32| catalog.iter().find(|e| e.key == key).map(larp_hle::settings::shop::shown);
    for &key in crate::shop::HOUSES.iter().chain(crate::shopentry::DEED_KEYS.iter()) {
        let name = shown(key).unwrap_or_else(|| format!("{key:08x}"));
        if let Some(w) = crate::shopentry::WAYS.iter().find(|w| w.key == key) {
            let door = w.door();
            if door[2] < -100.0 {
                continue;
            }
            let inside = w.made.map(|_| w.inside());
            v.push(Site { key, file: format!("{key:08x}"), name, at: [door[0], door[1], door[2]], out: Some(door[3]), inside });
        } else if let Some((_, n, at)) = LOOSE_GARAGES.iter().find(|(k, _, _)| *k == key) {
            v.push(Site { key, file: format!("{key:08x}"), name: (*n).to_owned(), at: *at, out: None, inside: None });
        } else {
            tracing::info!("photos: property row {key:08x} \"{name}\": no place known (Diablo Roofing or Pegassi Residences Garage, shot by place name)");
        }
    }
    for (k, n, at) in LOOSE_GARAGES.iter().filter(|g| g.0 == 0) {
        v.push(Site { key: *k, file: format!("pt-{}", slug(n)), name: (*n).to_owned(), at: *at, out: None, inside: None });
    }
    for b in crate::business::BUSINESSES.iter() {
        // The spot's heading faces the building: out is the other way.
        v.push(Site { key: b.key, file: format!("{:08x}", b.key), name: b.name.to_owned(), at: [b.spot[0], b.spot[1], b.spot[2]], out: Some((b.spot[3] + 180.0).rem_euclid(360.0)), inside: None });
    }
    for (i, op) in crate::shopempire::OPS.iter().enumerate() {
        let key = 0xe3e0_0000 | (i as u32) << 4;
        // Photograph the greenhouses from their original roof position.
        let [x, y, z, _] = op.spot;
        let at = if i == 1 { [-1383.70, 7131.30, 39.3] } else { [x, y, z] };
        v.push(Site { key, file: format!("{key:08x}"), name: op.name.to_owned(), at, out: None, inside: None });
    }
    v
}

/// A vehicle row: its key, model name and the model's 64-bit key.
#[derive(Clone)]
struct Car {
    key: u32,
    model: String,
    model_key: u64,
}

fn cars() -> Vec<Car> {
    larp_hle::settings::shop::catalog()
        .iter()
        .filter(|e| crate::shop::joaat(format!("vehiclespec_{}_base_spec_item", e.name).as_bytes()) == e.key)
        .map(|e| Car { key: e.key, model: e.name.clone(), model_key: mm3(&e.name.to_ascii_lowercase()) })
        .collect()
}

/// Photo spots. Land: around each seed (street height), the flattest open
/// place (no interior, a 36 m grid within 0.6 m, at the seed's height) is
/// looked for on rings out to 110 m (run 251: the map points themselves
/// were in hangars or on the terminal's roof): the airport (CptnTrainer's
/// map point of a parked Shamal, CC BY 4.0), Ambrosia's farmland and the
/// Grassrivers (CptnTrainer's teleport list). Water: a map point of a
/// Marquis at sea level (z 0.3), Dalton Island. `LARP_SHOP_PHOTOS_LAND` /
/// `_WATER=x,y,z` put another first.
/// The first is the apron runs 252-255 shot on (found there by the rings).
const LAND: [[f32; 3]; 4] = [[-2554.73, -118.84, 3.29], [-2490.06, -92.05, 3.33], [-2878.4, 4182.5, 23.7], [-4901.0, -2512.8, 2.8]];
const WATER: [[f32; 3]; 2] = [[-1000.51, -2372.87, 0.3], [1593.33, -1249.47, 0.3]];

fn spot_switch(name: &str) -> Option<[f32; 3]> {
    let v: Vec<f32> = switch(name)?.split(',').filter_map(|t| t.trim().parse().ok()).collect();
    (v.len() >= 3).then(|| [v[0], v[1], v[2]])
}

// ---------------------------------------------------------------------------
// The state.

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Land,
    Water,
}

#[derive(Clone)]
enum Job {
    Vehicles { from: usize, count: usize },
    Buildings { from: usize, count: usize },
    Scout,
    /// The Pegassi Penthouse showcase (owner, 2026-12-11: "pictures of the
    /// penthouse and the view").
    Penthouse,
}

/// Where a job stands.
enum Step {
    /// Nothing under way: the next item is begun.
    Next,
    /// The player went to a spot; its ground and the camera are read at `at`.
    Arrive { item: usize, at: u64, tries: u32 },
    /// A vehicle asked for: its task, pin holder, when.
    Making { item: usize, task: usize, holder: [u64; 4], since: u64 },
    /// A vehicle made: placed, the camera set; the picture at `shoot`.
    Pose { item: usize, entity: [u64; 2], shoot: u64 },
    /// The picture asked for; the vehicle goes at `at`.
    Taken { item: usize, entity: Option<[u64; 2]>, at: u64 },
    /// Deleted; checked at `at`.
    Gone { item: usize, entity: [u64; 2], at: u64 },
    /// A home's inside: interior pinned, picture at `shoot` once ready.
    Inside { item: usize, interior: u32, since: u64, shoot: Option<u64> },
    /// Extra views of a building (`LARP_SHOP_PHOTOS_VARIANTS`): the `k`th,
    /// pictured at `shoot` once set (None: not set yet).
    Variant { item: usize, k: usize, shoot: Option<u64> },
}

struct Photos {
    jobs: Vec<Job>,
    job: usize,
    /// Within the job: the index of the item (vehicle or site) under way.
    index: usize,
    step: Step,
    cars: Vec<Car>,
    sites: Vec<Site>,
    /// The maker: thread, Native module, its Task<Vehicle> index.
    maker: Option<(u32, usize, u32)>,
    bad_threads: Vec<u32>,
    cam: i32,
    /// The spot the vehicles are shown at, per kind (found flat or wet).
    land: Option<[f32; 3]>,
    water: Option<[f32; 3]>,
    /// Where the player was put last and when.
    put_at: Option<[f32; 3]>,
    /// Where the streaming focus is held (water), if anywhere.
    focus: Option<[f32; 3]>,
    /// The game's most stars, put back at the end.
    max_wanted: u64,
    /// Times the picture under way was asked for again.
    again: u32,
    /// Whether the clock and the weather were set.
    sky: bool,
    /// Counts.
    shot: u32,
    failed: u32,
    left: u32,
    /// When the tool began (ms).
    started: u64,
}

static STATE: Mutex<Option<Photos>> = Mutex::new(None);
static STARTED: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
static BUSY: AtomicBool = AtomicBool::new(false);
static OFF: AtomicBool = AtomicBool::new(false);
static NEXT_MS: AtomicU64 = AtomicU64::new(0);

fn jobs() -> Vec<Job> {
    let Some(v) = switch("LARP_SHOP_PHOTOS") else { return Vec::new() };
    v.split(',')
        .filter_map(|j| {
            let mut p = j.trim().split(':');
            let what = p.next()?.to_ascii_lowercase();
            let from = p.next().and_then(|t| t.trim().parse().ok()).unwrap_or(0);
            let count = p.next().and_then(|t| t.trim().parse().ok()).unwrap_or(usize::MAX);
            match what.as_str() {
                "vehicles" | "vehicle" | "cars" => Some(Job::Vehicles { from, count }),
                "buildings" | "building" | "sites" => Some(Job::Buildings { from, count }),
                "scout" => Some(Job::Scout),
                "penthouse" => Some(Job::Penthouse),
                _ => None,
            }
        })
        .collect()
}

/// `LARP_SHOP_PHOTOS_VARIANTS=<file>:<heading>/<metres>,...|<file>:...`
/// (sites split by '|': the run script joins switches with ';'):
/// extra views of a building, pictured as `bld-<file>-h<heading>d<metres>`
/// (for a site whose own choice was poor: the best is then taken by hand).
fn variants(file: &str) -> Vec<(f32, f32)> {
    switch("LARP_SHOP_PHOTOS_VARIANTS").map_or_else(Vec::new, |v| {
        v.split(['|', ';'])
            .filter_map(|site| site.split_once(':'))
            .filter(|(f, _)| f.trim() == file)
            .flat_map(|(_, list)| {
                list.split(',')
                    .filter_map(|hd| {
                        let (h, d) = hd.split_once('/').unwrap_or((hd, "15"));
                        Some((h.trim().parse().ok()?, d.trim().parse().ok()?))
                    })
                    .collect::<Vec<_>>()
            })
            .collect()
    })
}

/// Whether the capture saved `<name>.png`.
fn saved(name: &str) -> bool {
    switch("LARP_CAPTURE").is_none_or(|dir| std::path::Path::new(&dir).join(format!("{name}.png")).exists())
}

/// Asks the capture for the next frame under `name`.
fn shot(name: &str) {
    if let Some(dir) = switch("LARP_CAPTURE") {
        let dir = std::path::Path::new(&dir);
        let tmp = dir.join("now.tmp");
        if std::fs::write(&tmp, name.as_bytes()).is_ok() {
            let _ = std::fs::rename(&tmp, dir.join("now"));
        }
        tracing::info!("photos: picture {name} asked for");
    }
}

/// On every call of the shop's PLAYER_PED_ID hook (a script thread, inside
/// a native call); `handler` is PLAYER_PED_ID's own.
pub(crate) fn tick(image: usize, handler: usize) {
    if OFF.load(Ordering::Relaxed) || image == 0 || handler == 0 {
        return;
    }
    let now = STARTED.get_or_init(Instant::now).elapsed().as_millis() as u64;
    if now < NEXT_MS.load(Ordering::Relaxed) || BUSY.swap(true, Ordering::Acquire) {
        return;
    }
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        let jobs = jobs();
        if jobs.is_empty() {
            OFF.store(true, Ordering::Relaxed);
            drop(guard);
            BUSY.store(false, Ordering::Release);
            return;
        }
        // The world first, then 15 s for the save's own start scripts.
        let world = larp_hle::settings::shop::world_ms().unwrap_or(0);
        if world < 15_000 {
            drop(guard);
            NEXT_MS.store(now + 500, Ordering::Relaxed);
            BUSY.store(false, Ordering::Release);
            return;
        }
        let mut cars = cars();
        // LARP_SHOP_PHOTOS_KEYS=<hex>,...: only those rows (a catalogue row
        // still without a photo).
        if let Some(keys) = switch("LARP_SHOP_PHOTOS_KEYS") {
            let want: Vec<u32> = keys.split(',').filter_map(|k| u32::from_str_radix(k.trim().trim_start_matches("0x"), 16).ok()).collect();
            cars.retain(|c| want.contains(&c.key));
        }
        let sites = sites();
        tracing::info!("photos: on: jobs {:?}; {} vehicle rows, {} buildings", switch("LARP_SHOP_PHOTOS"), cars.len(), sites.len());
        for (i, s) in sites.iter().enumerate() {
            tracing::info!("photos: building {i}: {:08x} {} \"{}\" at ({:.2} {:.2} {:.2}) out {:?} inside {:?}", s.key, s.file, s.name, s.at[0], s.at[1], s.at[2], s.out, s.inside);
        }
        *guard = Some(Photos {
            jobs,
            job: 0,
            index: 0,
            step: Step::Next,
            cars,
            sites,
            maker: None,
            bad_threads: Vec::new(),
            cam: 0,
            land: None,
            water: None,
            put_at: None,
            focus: None,
            max_wanted: 5,
            again: 0,
            sky: false,
            shot: 0,
            failed: 0,
            left: 0,
            started: now,
        });
        if let Some(p) = guard.as_mut() {
            p.index = job_from(p.jobs.first());
        }
    }
    if let Some(p) = guard.as_mut() {
        // SAFETY: on the hook's script thread inside a native call; the
        // natives are this build's and take these cells.
        let done = unsafe { step(image, handler, p, now) };
        if done {
            OFF.store(true, Ordering::Relaxed);
        }
    }
    drop(guard);
    BUSY.store(false, Ordering::Release);
}

fn job_from(j: Option<&Job>) -> usize {
    match j {
        Some(Job::Vehicles { from, .. } | Job::Buildings { from, .. }) => *from,
        _ => 0,
    }
}

/// # Safety
/// As `call`. True when every job is done (the tool switches off).
unsafe fn step(image: usize, handler: usize, p: &mut Photos, now: u64) -> bool {
    // SAFETY: by contract, throughout.
    unsafe {
        let me = call(handler, &[]);
        if me[0] == 0 && me[1] == 0 {
            return false;
        }
        let me = [me[0], me[1]];
        let thread = call(image + THREAD_ID, &[])[0] as u32;
        if p.maker.is_none() && !p.bad_threads.contains(&thread) {
            if let Some(prog) = program(image) {
                let native = if program_name(prog) == NATIVE_MODULE { Some(prog) } else { import_program(prog, NATIVE_MODULE) };
                if let Some((native, token)) = native.and_then(|n| token_of(n, VEHICLE_TASK).map(|t| (n, t))) {
                    let script = call(image + SCRIPT_HASH, &[])[0] as u32;
                    tracing::info!("photos: maker = thread {thread:#x} script {script:#010x} program {prog:#x}; the Native module {native:#x}: Task<Vehicle> {VEHICLE_TASK:#018x} is its index {token:#x}");
                    p.maker = Some((thread, native, token));
                }
            }
        }
        let Some((maker, native, token)) = p.maker else { return false };
        if thread != maker {
            return false;
        }
        // How often the maker comes by (all work is done on its calls).
        static CALLS: AtomicU64 = AtomicU64::new(0);
        let calls = CALLS.fetch_add(1, Ordering::Relaxed) + 1;
        if calls == 300 {
            tracing::info!("photos: the maker came by 300 times in {} ms", now.saturating_sub(p.started));
        }
        // Every frame of the maker: no people or traffic in the pictures.
        for d in [PED_DENSITY, SCENARIO_DENSITY, AMBIENT_DENSITY, VEHICLE_DENSITY, PARKED_DENSITY, RANDOM_DENSITY] {
            call(image + d, &[f(0.0)]);
        }
        if !p.sky {
            p.sky = true;
            call(image + SET_CLOCK_TIME, &[13, 0, 0, 0]);
            call(image + PAUSE_CLOCK, &[1, 0]);
            call(image + SET_WEATHER_TYPE, &[WEATHER_SUNNY, 1, 1, 0, f(0.0), 0, 1]);
            call(image + SET_ENTITY_VISIBLE, &[me[0], me[1], 0]);
            call(image + SET_ENTITY_INVINCIBLE, &[me[0], me[1], 1]);
            p.max_wanted = call(image + GET_MAX_WANTED, &[])[0] as u32 as u64;
            call(image + SET_MAX_WANTED, &[0]);
            tracing::info!("photos: clock 13:00 held, weather sunny, the player hidden and unhurtable, no wanted level (max was {})", p.max_wanted);
        }
        // No stars: the airport's apron is a place the police care about.
        let wanted = call(image + GET_WANTED, &[me[0], me[1]])[0] as u32;
        if wanted != 0 {
            call(image + CLEAR_WANTED, &[me[0], me[1]]);
            static SEEN: AtomicU64 = AtomicU64::new(0);
            if SEEN.fetch_add(1, Ordering::Relaxed) < 5 {
                tracing::info!("photos: wanted level {wanted} cleared");
            }
        }
        let Some(job) = p.jobs.get(p.job).cloned() else {
            finish(image, me, p);
            return true;
        };
        match job {
            Job::Vehicles { from, count } => vehicles(image, me, p, now, native, token, from, count),
            Job::Buildings { from, count } => buildings(image, me, p, now, from, count),
            Job::Scout => scout(image, me, p, now),
            Job::Penthouse => penthouse(image, me, p, now),
        }
        false
    }
}

/// The next job, or the end.
fn next_job(p: &mut Photos) {
    p.job += 1;
    p.index = job_from(p.jobs.get(p.job));
    p.step = Step::Next;
}

/// # Safety
/// As `call`.
unsafe fn finish(image: usize, me: [u64; 2], p: &mut Photos) {
    // SAFETY: by contract.
    unsafe {
        if p.cam != 0 {
            call(image + RENDER_SCRIPT_CAMS, &[0, 0, 0, 1, 0, 0]);
            call(image + DESTROY_CAM, &[p.cam as u64, 0]);
            p.cam = 0;
        }
        call(image + FREEZE_ENTITY_POSITION, &[me[0], me[1], 0]);
        call(image + SET_ENTITY_VISIBLE, &[me[0], me[1], 1]);
        call(image + SET_ENTITY_INVINCIBLE, &[me[0], me[1], 0]);
        call(image + CLEAR_FOCUS, &[]);
        call(image + SET_MAX_WANTED, &[p.max_wanted]);
        call(image + PAUSE_CLOCK, &[0, 0]);
    }
    tracing::info!("photos: done: {} pictures, {} failed, {} vehicles left behind, in {} s", p.shot, p.failed, p.left, (STARTED.get_or_init(Instant::now).elapsed().as_millis() as u64).saturating_sub(p.started) / 1000);
}

/// Puts the player at `to` (held still, hidden), the collision there asked for.
///
/// # Safety
/// As `call`.
unsafe fn put(image: usize, me: [u64; 2], p: &mut Photos, to: [f32; 3]) {
    let q = place(to);
    // SAFETY: by contract; SET_ENTITY_COORDS with its nine cells.
    unsafe {
        call(image + FREEZE_ENTITY_POSITION, &[me[0], me[1], 0]);
        call(image + REQUEST_COLLISION_AT_COORD, &[q[0], q[1]]);
        call(image + SET_ENTITY_COORDS, &[me[0], me[1], q[0], q[1], 0, 0, 0, 0, 0]);
        call(image + FREEZE_ENTITY_POSITION, &[me[0], me[1], 1]);
        call(image + SET_ENTITY_VISIBLE, &[me[0], me[1], 0]);
    }
    p.put_at = Some(to);
}

/// The world streamed around `at` (the player elsewhere).
///
/// # Safety
/// As `call`.
unsafe fn focus(image: usize, p: &mut Photos, at: [f32; 3]) {
    let q = place(at);
    // SAFETY: by contract; SET_FOCUS_POS_AND_VEL's four cells.
    unsafe {
        call(image + REQUEST_COLLISION_AT_COORD, &[q[0], q[1]]);
        call(image + SET_FOCUS, &[q[0], q[1], 0, 0]);
    }
    p.focus = Some(at);
}

/// The first surface below (x, y) from `top` down, if any.
///
/// # Safety
/// As `call`.
unsafe fn ground(image: usize, x: f32, y: f32, top: f32) -> Option<f32> {
    let q = place([x, y, top]);
    let mut out = [0u64; 4];
    let mut normal = [0u64; 4];
    // SAFETY: by contract; the native writes one float at the first pointer.
    let ok = unsafe { call(image + GROUND_Z, &[q[0], q[1], out.as_mut_ptr() as u64, normal.as_mut_ptr() as u64]) }[0] & 0xff != 0;
    let z = f32::from_bits(out[0] as u32);
    (ok && z.is_finite()).then_some(z)
}

/// Whether something stands between `a` and `b`: a synchronous line-of-
/// sight probe, START_EXPENSIVE_SYNCHRONOUS_SHAPE_TEST_LOS_PROBE 0x4462e00
/// (from 2, to 2, flags, entity to ignore 2, u32) and GET_SHAPE_TEST_RESULT
/// 0x445f390 (handle, hit u32*, end*, normal*, entity*, bool) -> 2 when
/// ready [D: ph56/ph57; the end place is not given back]. Flags 511 (all
/// kinds, GTA V's meaning [G]); the player (`ignore`) is left out. None
/// when the probe did not answer.
///
/// # Safety
/// As `call`.
unsafe fn sight(image: usize, a: [f32; 3], b: [f32; 3], ignore: [u64; 2]) -> Option<bool> {
    let (qa, qb) = (place(a), place(b));
    // SAFETY: by contract; the cells as the handlers read them.
    unsafe {
        let handle = call(image + LOS_PROBE, &[qa[0], qa[1], qb[0], qb[1], 511, ignore[0], ignore[1], 0])[0];
        let mut hit = [0u64; 2];
        let mut end = [0u64; 4];
        let mut normal = [0u64; 4];
        let mut entity = [0u64; 4];
        let status = call(image + SHAPE_RESULT, &[handle, hit.as_mut_ptr() as u64, end.as_mut_ptr() as u64, normal.as_mut_ptr() as u64, entity.as_mut_ptr() as u64, 0])[0] as u32;
        (status == 2).then_some(hit[0] as u32 != 0)
    }
}

/// The water's surface at (x, y), if there is water.
///
/// # Safety
/// As `call`.
pub(crate) unsafe fn water(image: usize, x: f32, y: f32, z: f32) -> Option<f32> {
    if image + WATER_HEIGHT == 0 { return None; }
    let q = place([x, y, z]);
    let mut out = [0u64; 2];
    // SAFETY: by contract; the native writes one float.
    let ok = unsafe { call(image + WATER_HEIGHT, &[q[0], q[1], out.as_mut_ptr() as u64]) }[0] & 0xff != 0;
    let h = f32::from_bits(out[0] as u32);
    (ok && h.is_finite()).then_some(h)
}

/// The script camera, made once (on the maker thread), placed at `from`
/// and pointed at `at`.
///
/// # Safety
/// As `call`.
unsafe fn camera(image: usize, p: &mut Photos, from: [f32; 3], at: [f32; 3], fov: f32) -> bool {
    // SAFETY: by contract.
    unsafe {
        if p.cam == 0 {
            let mut owner = 0u32;
            let get_owner: extern "win64" fn(*mut u32) = std::mem::transmute(image + SCRIPT_OWNER);
            get_owner(&mut owner);
            if owner == 0 {
                tracing::warn!("photos: this script may own nothing (owner id 0): no camera made here");
                return false;
            }
            let cam = call(image + CREATE_CAMERA, &[SCRIPTED_CAMERA, 1])[0] as i32;
            if cam == 0 || cam == -1 {
                tracing::warn!("photos: CREATE_CAMERA gave {cam}: no camera");
                return false;
            }
            p.cam = cam;
            tracing::info!("photos: script camera {cam} made");
        }
        let c = p.cam as u64;
        let q = place(from);
        let t = place(at);
        call(image + SET_CAM_COORD, &[c, q[0], q[1], 0]);
        call(image + POINT_CAM_AT_COORD, &[c, t[0], t[1]]);
        call(image + SET_CAM_FOV, &[c, f(fov)]);
        call(image + SET_CAM_ACTIVE, &[c, 1]);
        call(image + RENDER_SCRIPT_CAMS, &[1, 0, 0, 1, 0, 0]);
        true
    }
}

/// A camera looking straight along a heading (inside a room), no point.
///
/// # Safety
/// As `call`.
unsafe fn camera_look(image: usize, p: &mut Photos, from: [f32; 3], h: f32, pitch: f32, fov: f32) -> bool {
    let (fx, fy) = facing(h);
    let d = 10.0;
    let at = [from[0] + fx * d, from[1] + fy * d, from[2] + d * pitch.to_radians().tan()];
    // SAFETY: by contract.
    unsafe { camera(image, p, from, at, fov) }
}

// ---------------------------------------------------------------------------
// Vehicles.

/// # Safety
/// As `call`.
#[allow(clippy::too_many_arguments)]
unsafe fn vehicles(image: usize, me: [u64; 2], p: &mut Photos, now: u64, native: usize, token: u32, from: usize, count: usize) {
    // SAFETY: by contract, throughout.
    unsafe {
        let end = from.saturating_add(count).min(p.cars.len());
        match std::mem::replace(&mut p.step, Step::Next) {
            Step::Next => {
                if p.index >= end {
                    tracing::info!("photos: vehicles {from}..{end} done ({} pictures so far, {} failed)", p.shot, p.failed);
                    next_job(p);
                    return;
                }
                // A row whose model the title does not have under its item's
                // name: the aliases, else skipped at once.
                if call(image + IS_MODEL_IN_CDIMAGE, &[p.cars[p.index].model_key])[0] & 0xff == 0 {
                    let name = p.cars[p.index].model.clone();
                    let found = ALIASES.iter().find(|a| a.0 == name).and_then(|a| a.1.iter().map(|m| (*m, mm3(m))).find(|(_, k)| call(image + IS_MODEL_IN_CDIMAGE, &[*k])[0] & 0xff != 0));
                    match found {
                        Some((m, k)) => {
                            tracing::info!("photos: {name}: the title has no model of that name; {m} ({k:#018x}) is used");
                            p.cars[p.index].model_key = k;
                        }
                        None => {
                            tracing::warn!("photos: {name} ({:08x}): no model of that name (nor an alias) in the title: skipped", p.cars[p.index].key);
                            p.failed += 1;
                            p.index += 1;
                            return;
                        }
                    }
                }
                let car = p.cars[p.index].clone();
                let kind = if call(image + IS_BOAT, &[car.model_key])[0] & 0xff != 0 || crate::shoprooms::yacht::water::catalogue_boat(&car.model) { Kind::Water } else { Kind::Land };
                let spot = match kind {
                    Kind::Land => p.land,
                    Kind::Water => p.water,
                };
                let Some(spot) = spot else {
                    // The spot is found first: the player goes to a land
                    // candidate; for water the world is streamed there.
                    let list: Vec<[f32; 3]> = match kind {
                        Kind::Land => spot_switch("LARP_SHOP_PHOTOS_LAND").into_iter().chain(LAND).collect(),
                        Kind::Water => spot_switch("LARP_SHOP_PHOTOS_WATER").into_iter().chain(WATER).collect(),
                    };
                    let tries = 0u32;
                    let c = list[0];
                    match kind {
                        Kind::Land => {
                            // The streaming focus off first (run 258: left on the
                            // water, no ground at the airport answered: every land
                            // seed failed).
                            if p.focus.take().is_some() {
                                call(image + CLEAR_FOCUS, &[]);
                            }
                            put(image, me, p, [c[0], c[1] - 12.0, c[2] + 4.0]);
                        }
                        Kind::Water => {
                            // The water is drawn white for a while after arriving
                            // (runs 255, 258): 30 s there before the first boat.
                            focus(image, p, c);
                            put(image, me, p, [c[0], c[1] - 20.0, c[2] + 4.0]);
                        }
                    }
                    p.step = Step::Arrive { item: p.index, at: now + if kind == Kind::Water { 30_000 } else { 6000 }, tries };
                    tracing::info!("photos: {kind:?} spot: candidate {tries} ({:.2} {:.2} {:.2}): the player (land) or the streaming focus (water) sent there", c[0], c[1], c[2]);
                    return;
                };
                // Land: the player near the spot. Water: the focus there.
                match kind {
                    Kind::Land if p.put_at.is_none_or(|a| (a[0] - spot[0]).hypot(a[1] - spot[1]) > 60.0) || p.focus.is_some() => {
                        if p.focus.take().is_some() {
                            call(image + CLEAR_FOCUS, &[]);
                        }
                        put(image, me, p, [spot[0], spot[1] - 30.0, spot[2] + 1.0]);
                        p.step = Step::Arrive { item: p.index, at: now + 5000, tries: u32::MAX };
                        return;
                    }
                    Kind::Water if p.focus.is_none_or(|a| (a[0] - spot[0]).hypot(a[1] - spot[1]) > 1.0) || p.put_at.is_none_or(|a| (a[0] - spot[0]).hypot(a[1] - spot[1]) > 60.0) => {
                        // The focus alone left the water undrawn (run 253: white
                        // water), and so did a player in the water 30 m south (run
                        // 255); run 251's scout, whose water was drawn, had him held
                        // 4 m above it: so that.
                        focus(image, p, spot);
                        put(image, me, p, [spot[0], spot[1] - 20.0, spot[2] + 4.0]);
                        p.step = Step::Arrive { item: p.index, at: now + 6000, tries: u32::MAX };
                        return;
                    }
                    _ => {}
                }
                // The script entity table's guard (shoprooms): a vehicle takes
                // one entry like a prop; asked again on a later tick.
                if !crate::shoprooms::spawn_allowed(image) {
                    static SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
                    if !SAID.swap(true, Ordering::Relaxed) {
                        tracing::warn!("photos: the script entity table is near full ({:?}); the vehicle waits", crate::shoprooms::script_pool(image));
                    }
                    return;
                }
                let q = place(spot);
                call(image + CLEAR_AREA, &[q[0], q[1], f(60.0), 0]);
                let at = place([spot[0], spot[1], spot[2] + if kind == Kind::Water { 0.5 } else { 1.0 }]);
                // The title's own block (args-smoke.txt, the phone's delivery);
                // cell 6 the heading in radians (the title's: -1.57, 1.56, 2.48).
                let h = pose_heading();
                let cells = [car.model_key, 0, 0, 0xffff_ffff_0000_0000, at[0], at[1], f(h.to_radians()), 0x1_0100, 0, 1, 0xbf80_0000_0000_0000, 0, 0, u64::from(token)];
                let mut holder = [0u64; 4];
                let made = with_program(image, native, || {
                    let r = call(image + CREATE_VEHICLE, &cells);
                    let task = r[0] as usize;
                    if task != 0 {
                        let pin: extern "win64" fn(*mut u64, u64) = std::mem::transmute(image + TASK_PIN);
                        pin(holder.as_mut_ptr(), task as u64);
                    }
                    task
                });
                let Some(task) = made.filter(|&t| t != 0) else {
                    tracing::warn!("photos: {} ({:08x}): no task (frames {}): skipped", car.model, car.key, made.is_some());
                    p.failed += 1;
                    p.index += 1;
                    return;
                };
                let header = read_u64(task).unwrap_or(0) as usize;
                if !(native..native + 0x400_0000).contains(&header) {
                    tracing::warn!("photos: task {task:#x} has the runtime type {header:#x}, not the Native module's ({native:#x}): photos stopped");
                    p.jobs.clear();
                    return;
                }
                p.step = Step::Making { item: p.index, task, holder, since: now };
            }
            Step::Arrive { item, at, tries } => {
                if now < at {
                    p.step = Step::Arrive { item, at, tries };
                    return;
                }
                if tries == u32::MAX {
                    return; // arrived next to a known spot: Next makes the vehicle
                }
                let car = &p.cars[item];
                let water_kind = call(image + IS_BOAT, &[car.model_key])[0] & 0xff != 0 || crate::shoprooms::yacht::water::catalogue_boat(&car.model);
                let list: Vec<[f32; 3]> = if water_kind {
                    spot_switch("LARP_SHOP_PHOTOS_WATER").into_iter().chain(WATER).collect()
                } else {
                    spot_switch("LARP_SHOP_PHOTOS_LAND").into_iter().chain(LAND).collect()
                };
                let c = list[(tries as usize).min(list.len() - 1)];
                let last = tries as usize + 1 >= list.len();
                if water_kind {
                    // Rings out to 120 m: water, its bed 3 m down or more,
                    // and water all round 12 m out (not by a pier or a bank).
                    let mut found = None;
                    let mut looked = 0;
                    'rings: for r in [0.0f32, 20.0, 40.0, 60.0, 80.0, 100.0, 120.0] {
                        for k in 0..if r == 0.0 { 1 } else { 16 } {
                            let a = k as f32 * std::f32::consts::TAU / 16.0;
                            let (x0, y0) = (c[0] + r * a.cos(), c[1] + r * a.sin());
                            looked += 1;
                            let Some(h) = water(image, x0, y0, c[2] + 5.0) else { continue };
                            let deep = |x: f32, y: f32| ground(image, x, y, h + 30.0).is_none_or(|b| b < h - 3.0) && water(image, x, y, h + 5.0).is_some();
                            if deep(x0, y0) && (0..8).all(|j| {
                                let b = j as f32 * std::f32::consts::TAU / 8.0;
                                deep(x0 + 12.0 * b.cos(), y0 + 12.0 * b.sin())
                            }) {
                                found = Some([x0, y0, h]);
                                break 'rings;
                            }
                        }
                    }
                    tracing::info!("photos: water seed {tries} ({:.2} {:.2}): {looked} places looked at, open deep water {found:?}", c[0], c[1]);
                    if found.is_some() || last {
                        let w = found.unwrap_or(c);
                        p.water = Some(w);
                        focus(image, p, w);
                        tracing::info!("photos: water spot = ({:.2} {:.2} {:.2})", w[0], w[1], w[2]);
                        p.step = Step::Arrive { item, at: now + 4000, tries: u32::MAX };
                    } else {
                        // Next candidate.
                        let n = list[(tries as usize + 1).min(list.len() - 1)];
                        focus(image, p, n);
                        p.step = Step::Arrive { item, at: now + 6000, tries: tries + 1 };
                    }
                    return;
                }
                // The flattest open place on rings around the seed: a 7 x 7
                // grid 36 m across, no interior, at the seed's height.
                let mut best: Option<(f32, [f32; 3])> = None;
                let mut looked = 0;
                for r in [0.0f32, 30.0, 50.0, 70.0, 90.0, 110.0] {
                    for k in 0..if r == 0.0 { 1 } else { 16 } {
                        let a = k as f32 * std::f32::consts::TAU / 16.0;
                        let (x0, y0) = (c[0] + r * a.cos(), c[1] + r * a.sin());
                        looked += 1;
                        if call(image + GET_INTERIOR_AT_COORDS, &place([x0, y0, c[2] + 1.0]))[0] as u32 != 0 {
                            continue;
                        }
                        let mut zs = Vec::new();
                        for i in 0..7 {
                            for j in 0..7 {
                                if let Some(z) = ground(image, x0 - 18.0 + i as f32 * 6.0, y0 - 18.0 + j as f32 * 6.0, c[2] + 40.0) {
                                    zs.push(z);
                                }
                            }
                        }
                        let (lo, hi) = zs.iter().fold((f32::MAX, f32::MIN), |(lo, hi), &z| (lo.min(z), hi.max(z)));
                        let Some(gz) = ground(image, x0, y0, c[2] + 40.0) else { continue };
                        if zs.len() < 45 || (gz - c[2]).abs() > 4.0 {
                            continue;
                        }
                        if best.is_none_or(|b| hi - lo < b.0) {
                            best = Some((hi - lo, [x0, y0, gz]));
                        }
                    }
                }
                tracing::info!("photos: land seed {tries} ({:.2} {:.2} {:.2}): {looked} places looked at, flattest {best:?}", c[0], c[1], c[2]);
                let flat = best.is_some_and(|b| b.0 < 0.6);
                if flat || last {
                    let mid = best.map_or(c, |b| b.1);
                    let gz = mid[2];
                    p.land = Some([mid[0], mid[1], gz]);
                    tracing::info!("photos: land spot = ({:.2} {:.2} {gz:.2}) (flat {flat})", mid[0], mid[1]);
                } else {
                    let n = list[(tries as usize + 1).min(list.len() - 1)];
                    put(image, me, p, [n[0], n[1] - 12.0, n[2] + 4.0]);
                    p.step = Step::Arrive { item, at: now + 6000, tries: tries + 1 };
                }
            }
            Step::Making { item, task, mut holder, since } => {
                let b = read(task, 0x40).unwrap_or_default();
                let status = b.get(0x12).copied().unwrap_or(0);
                if !(status == 5 || status == 6 || status == 7 || now > since + 25_000) {
                    p.step = Step::Making { item, task, holder, since };
                    return;
                }
                let entity = [u64_at(&b, 0x28), u64_at(&b, 0x30)];
                let unpin: extern "win64" fn(*mut u64) = std::mem::transmute(image + TASK_UNPIN);
                unpin(holder.as_mut_ptr());
                let car = p.cars[item].clone();
                let exists = entity[0] != 0 && call(image + DOES_ENTITY_EXIST, &[entity[0], entity[1]])[0] & 0xff != 0;
                if !(status == 5 && exists) {
                    if status == 5 && entity[0] == 0 && now < since + 400 {
                        // Refused at once: this thread may not own things.
                        tracing::info!("photos: {} refused at once on thread {:#x}: another maker is looked for", car.model, p.maker.map_or(0, |m| m.0));
                        if let Some(m) = p.maker.take() {
                            p.bad_threads.push(m.0);
                        }
                        return; // the same item again, on another thread
                    }
                    tracing::warn!("photos: {} ({:08x}, model {:#018x}) not made: status {status}, error {:#x}, entity {entity:x?} after {} ms | {}", car.model, car.key, car.model_key, u64_at(&b, 0x20), now - since, hex(&b));
                    p.failed += 1;
                    p.index += 1;
                    return;
                }
                pose(image, me, p, now, item, entity, since);
            }
            Step::Pose { item, entity, shoot } => {
                let loaded = call(image + HAS_MODEL_LOADED, &[p.cars[item].model_key])[0] & 0xff != 0;
                if now < shoot || !loaded && now < shoot + 6000 {
                    p.step = Step::Pose { item, entity, shoot };
                    return;
                }
                if !loaded {
                    tracing::warn!("photos: {}: model not loaded 6 s after the planned picture: shot anyway (CHECK)", p.cars[item].model);
                }
                // Still there, and where it was put?
                let at = unplace(&call(image + GET_ENTITY_COORDS, &[entity[0], entity[1], 1]));
                tracing::info!("photos: {} at ({:.2} {:.2} {:.2}) when shot", p.cars[item].model, at[0], at[1], at[2]);
                shot(&format!("veh-{:08x}", p.cars[item].key));
                p.shot += 1;
                p.step = Step::Taken { item, entity: Some(entity), at: now + 700 };
            }
            Step::Taken { item, entity, at } => {
                if now < at {
                    p.step = Step::Taken { item, entity, at };
                    return;
                }
                let Some(entity) = entity else {
                    p.index = item + 1;
                    return;
                };
                // The picture on disk, or asked for again (run 255: one of
                // 115 never came).
                let name = format!("veh-{:08x}", p.cars[item].key);
                if !saved(&name) && p.again < 2 {
                    p.again += 1;
                    tracing::warn!("photos: {name}.png not saved: asked again ({})", p.again);
                    shot(&name);
                    p.step = Step::Taken { item, entity: Some(entity), at: now + 1200 };
                    return;
                }
                p.again = 0;
                call(image + SET_ENTITY_AS_MISSION_ENTITY, &[entity[0], entity[1], 1, 1]);
                let mut handle = entity;
                call(image + DELETE_VEHICLE, &[handle.as_mut_ptr() as u64]);
                p.step = Step::Gone { item, entity, at: now + 1000 };
            }
            Step::Gone { item, entity, at } => {
                if now < at {
                    p.step = Step::Gone { item, entity, at };
                    return;
                }
                if call(image + DOES_ENTITY_EXIST, &[entity[0], entity[1]])[0] & 0xff != 0 {
                    // Not gone: put out of sight below the spot, held.
                    let s = place([0.0, 0.0, -150.0]);
                    let pos = unplace(&call(image + GET_ENTITY_COORDS, &[entity[0], entity[1], 1]));
                    let s = [u64::from(pos[0].to_bits()) | u64::from(pos[1].to_bits()) << 32, s[1]];
                    call(image + SET_ENTITY_COORDS_NO_OFFSET, &[entity[0], entity[1], s[0], s[1], 0, 0, 0, 0]);
                    call(image + FREEZE_ENTITY_POSITION, &[entity[0], entity[1], 1]);
                    p.left += 1;
                    tracing::warn!("photos: {} still there 1 s after DELETE_VEHICLE: put 150 m down", p.cars[item].model);
                }
                p.index = item + 1;
            }
            other => p.step = other,
        }
    }
}

/// The vehicles' heading: the camera looks from the south (the sun at
/// 13:00 [G]); the vehicle is turned `LARP_SHOP_PHOTOS_ANGLE` (40) degrees
/// from it so its front and left side show.
fn pose_heading() -> f32 {
    let angle = switch("LARP_SHOP_PHOTOS_ANGLE").and_then(|v| v.parse().ok()).unwrap_or(40.0f32);
    let cam_dir = (0.0f32, -1.0f32);
    let a = (-angle).to_radians();
    let fwd = (cam_dir.0 * a.cos() - cam_dir.1 * a.sin(), cam_dir.0 * a.sin() + cam_dir.1 * a.cos());
    heading(fwd.0, fwd.1)
}

/// The made vehicle: put on the spot, facing so the camera sees its front
/// three-quarter from the south side, the camera set by its size.
///
/// # Safety
/// As `call`.
unsafe fn pose(image: usize, me: [u64; 2], p: &mut Photos, now: u64, item: usize, entity: [u64; 2], since: u64) {
    // SAFETY: by contract, throughout.
    unsafe {
        let car = p.cars[item].clone();
        let water_kind = call(image + IS_BOAT, &[car.model_key])[0] & 0xff != 0 || crate::shoprooms::yacht::water::catalogue_boat(&car.model);
        let spot = if water_kind { p.water } else { p.land }.unwrap_or([0.0, 0.0, 0.0]);
        let heli = call(image + IS_HELI, &[car.model_key])[0] & 0xff != 0;
        let plane = call(image + IS_PLANE, &[car.model_key])[0] & 0xff != 0;
        let mut lo = [0u64; 4];
        let mut hi = [0u64; 4];
        call(image + MODEL_DIMENSIONS, &[car.model_key, lo.as_mut_ptr() as u64, hi.as_mut_ptr() as u64]);
        let lo = unplace(&lo);
        let hi = unplace(&hi);
        let mut size = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
        if !size.iter().all(|s| s.is_finite() && *s > 0.2 && *s < 120.0) {
            tracing::warn!("photos: {}: model size {size:?} not usable: 5 x 2 x 1.5 m taken", car.model);
            size = [2.0, 5.0, 1.5];
        }
        let cam_dir = (0.0f32, -1.0f32);
        let h = pose_heading();
        let base = [spot[0], spot[1], spot[2] + if water_kind { 0.0 } else { 0.3 }];
        let q = place(base);
        call(image + SET_ENTITY_COORDS_NO_OFFSET, &[entity[0], entity[1], q[0], q[1], 0, 0, 0, 0]);
        call(image + SET_ENTITY_HEADING, &[entity[0], entity[1], f(h)]);
        let rot = place([0.0, 0.0, h.to_radians()]);
        call(image + SET_ENTITY_ROTATION, &[entity[0], entity[1], rot[0], rot[1], 2, 1]);
        let grounded = if water_kind { false } else { call(image + VEHICLE_ON_GROUND, &[entity[0], entity[1], 0, 0, 0])[0] & 0xff != 0 };
        call(image + VEHICLE_DIRT, &[entity[0], entity[1], f(0.0)]);
        if !water_kind {
            call(image + FREEZE_ENTITY_POSITION, &[entity[0], entity[1], 1]);
        }
        let at = unplace(&call(image + GET_ENTITY_COORDS, &[entity[0], entity[1], 1]));
        let model = call(image + GET_ENTITY_MODEL, &[entity[0], entity[1]])[0];
        let reads = f32::from_bits(call(image + GET_ENTITY_HEADING, &[entity[0], entity[1]])[0] as u32).to_degrees();
        // Framing: the bounding sphere fills about 62 % of the picture's
        // width (fov 40 vertical, 16:9).
        let fov = 40.0f32;
        let r = 0.5 * (size[0] * size[0] + size[1] * size[1] + size[2] * size[2]).sqrt();
        let hfov = 2.0 * ((fov.to_radians() / 2.0).tan() * 16.0 / 9.0).atan();
        // Huge ones (the 020 airliner: 72 m, 106 m out, not drawn in run
        // 255) fill more of the picture.
        let fill = if r > 20.0 { 0.85 } else { 0.62 };
        let d = (r * 0.85 / (fill * (hfov / 2.0).tan())).max(3.5);
        let pitch = 12.0f32.to_radians();
        // The box's middle in the world (x right, y forward of the heading):
        // long vehicles have their origin off the middle (run 253's bus).
        let (fx, fy) = facing(h);
        let (cx, cy) = ((0.5 * (lo[0] + hi[0])).clamp(-10.0, 10.0), (0.5 * (lo[1] + hi[1])).clamp(-20.0, 20.0));
        let target = [at[0] + fy * cx + fx * cy, at[1] - fx * cx + fy * cy, at[2] + 0.5 * (lo[2] + hi[2]).clamp(-5.0, 10.0)];
        let from = [target[0] + cam_dir.0 * d * pitch.cos(), target[1] + cam_dir.1 * d * pitch.cos(), target[2] + d * pitch.sin()];
        let ok = camera(image, p, from, target, fov);
        // Land: the player 6 m behind the camera on the ground, out of the
        // picture. Water: he stays on land (the focus streams the water).
        let behind = [from[0] + cam_dir.0 * 6.0, from[1] + cam_dir.1 * 6.0, spot[2] + 1.0];
        if !water_kind && p.put_at.is_none_or(|a| (a[0] - behind[0]).hypot(a[1] - behind[1]) > 2.0) {
            put(image, me, p, behind);
        }
        tracing::info!(
            "photos: {} ({:08x}) made after {} ms: entity {entity:x?} model {model:#x} (asked {:#x}), size {:.1} x {:.1} x {:.1} m, heli {heli} plane {plane} water {water_kind}, at ({:.2} {:.2} {:.2}) heading {h:.0} (reads {reads:.0}), on the ground {grounded}; camera {ok} {d:.1} m out at ({:.2} {:.2} {:.2})",
            car.model,
            car.key,
            now - since,
            car.model_key,
            size[0],
            size[1],
            size[2],
            at[0],
            at[1],
            at[2],
            from[0],
            from[1],
            from[2]
        );
        // Streaming and settling: bigger things longer.
        let wait = if water_kind { 2500 } else { 1500 } + if r > 8.0 { 1000 } else { 0 };
        p.step = Step::Pose { item, entity, shoot: now + wait };
    }
}

// ---------------------------------------------------------------------------
// Buildings.

/// # Safety
/// As `call`.
unsafe fn buildings(image: usize, me: [u64; 2], p: &mut Photos, now: u64, from: usize, count: usize) {
    // SAFETY: by contract, throughout.
    unsafe {
        let end = from.saturating_add(count).min(p.sites.len());
        match std::mem::replace(&mut p.step, Step::Next) {
            Step::Next => {
                if p.index >= end {
                    tracing::info!("photos: buildings {from}..{end} done");
                    next_job(p);
                    return;
                }
                let s = p.sites[p.index].clone();
                // Stand 8 m out first (the facing out, else north) so the
                // ground around streams in.
                let (fx, fy) = facing(s.out.unwrap_or(0.0));
                put(image, me, p, [s.at[0] + fx * 8.0, s.at[1] + fy * 8.0, s.at[2] + 2.0]);
                p.step = Step::Arrive { item: p.index, at: now + 6500, tries: 0 };
                tracing::info!("photos: building {} {:08x} \"{}\": the player sent near", p.index, s.key, s.name);
            }
            Step::Arrive { item, at, tries } => {
                if now < at {
                    p.step = Step::Arrive { item, at, tries };
                    return;
                }
                let s = p.sites[item].clone();
                // The street at the door (from 1.5 m up: run 254 took the
                // garage's own roof from 3 m up at Persistence Road).
                let base = ground(image, s.at[0], s.at[1], s.at[2] + 1.5).unwrap_or(s.at[2] - 1.0);
                // What the camera looks at: 2 m up, 1.5 m out from the door
                // towards the camera (the door itself is on the wall).
                // Directions: the facing out first, then 30 degrees either
                // side and so on; without a facing, all twelve. A place is
                // taken where the ground there is street height (not a roof,
                // not a pit) and nothing stands between it and the door
                // (a line-of-sight probe; run 254: cameras behind walls).
                let first = s.out.unwrap_or(0.0);
                let mut chosen = None;
                let mut fallback = None;
                let mut log = Vec::new();
                'dirs: for k in 0..12u32 {
                    let off = match k {
                        0 => 0.0,
                        k if k % 2 == 1 => 30.0 * k.div_ceil(2) as f32,
                        k => -30.0 * (k / 2) as f32,
                    };
                    let h = (first + off).rem_euclid(360.0);
                    let (fx, fy) = facing(h);
                    let target = [s.at[0] + fx * 1.5, s.at[1] + fy * 1.5, base + 2.0];
                    let mut why = "";
                    for d in [18.0f32, 15.0, 12.0, 9.0] {
                        let (x, y) = (s.at[0] + fx * d, s.at[1] + fy * d);
                        let Some(gz) = ground(image, x, y, base + 30.0) else {
                            why = "no ground";
                            continue;
                        };
                        if gz > base + 2.0 || gz < base - 3.0 {
                            why = "roof or pit";
                            continue;
                        }
                        let from = [x, y, gz + 2.5];
                        fallback.get_or_insert((h, d, from, off));
                        match sight(image, from, target, me) {
                            Some(false) => {
                                chosen = Some((h, d, from, off));
                                break 'dirs;
                            }
                            Some(true) => why = "blocked",
                            None => why = "probe not ready",
                        }
                    }
                    log.push(format!("{h:.0} {why}"));
                }
                let clear = chosen.is_some();
                let (h, d, from, off) = chosen.or(fallback).unwrap_or_else(|| {
                    let (fx, fy) = facing(first);
                    (first, 10.0, [s.at[0] + fx * 10.0, s.at[1] + fy * 10.0, base + 3.0], f32::NAN)
                });
                let (fx, fy) = facing(h);
                let target = [s.at[0] + fx * 1.5, s.at[1] + fy * 1.5, base + 2.0];
                let ok = camera(image, p, from, target, 50.0);
                put(image, me, p, [from[0] + fx * 4.0, from[1] + fy * 4.0, from[2] - 1.5]);
                let note = if !clear {
                    "NO CLEAR VIEW (CHECK): the first street-height place, or 10 m out along the facing".to_owned()
                } else if off != 0.0 || s.out.is_none() {
                    format!("ADJUSTED: {off:+.0} degrees from {}", s.out.map_or("north (no facing known)".to_owned(), |o| format!("the facing out {o:.0}")))
                } else {
                    "as planned".to_owned()
                };
                tracing::info!("photos: building {item} {:08x} \"{}\": street {base:.2}; camera {ok} {d:.0} m out heading {h:.0} at ({:.2} {:.2} {:.2}): {note}; passed over {:?}", s.key, s.name, from[0], from[1], from[2], log);
                // 4.5 s to stream (run 256: Watson Bay's house still blocky
                // after 2.5 s from 9 m out).
                p.step = Step::Pose { item, entity: [0, 0], shoot: now + 4500 };
            }
            Step::Pose { item, entity, shoot } => {
                if now < shoot {
                    p.step = Step::Pose { item, entity, shoot };
                    return;
                }
                let s = p.sites[item].clone();
                shot(&format!("bld-{}", s.file));
                p.shot += 1;
                if !variants(&s.file).is_empty() {
                    p.step = Step::Variant { item, k: 0, shoot: None };
                    return;
                }
                match s.inside {
                    Some(i) => {
                        put(image, me, p, [i[0], i[1], i[2]]);
                        p.step = Step::Inside { item, interior: 0, since: now, shoot: None };
                    }
                    None => p.step = Step::Taken { item, entity: None, at: now + 700 },
                }
            }
            Step::Variant { item, k, shoot } => {
                let s = p.sites[item].clone();
                let list = variants(&s.file);
                if let Some(t) = shoot {
                    if now < t {
                        p.step = Step::Variant { item, k, shoot };
                        return;
                    }
                    let (h, d) = list[k];
                    shot(&format!("bld-{}-h{:03.0}d{:02.0}", s.file, h, d));
                    p.shot += 1;
                    if k + 1 < list.len() {
                        p.step = Step::Variant { item, k: k + 1, shoot: None };
                    } else if let Some(i) = s.inside {
                        put(image, me, p, [i[0], i[1], i[2]]);
                        p.step = Step::Inside { item, interior: 0, since: now, shoot: None };
                    } else {
                        p.step = Step::Taken { item, entity: None, at: now + 700 };
                    }
                    return;
                }
                if k >= list.len() {
                    p.step = Step::Taken { item, entity: None, at: now + 700 };
                    return;
                }
                // A view asked for by hand: heading out from the door, metres.
                let (h, d) = list[k];
                let base = ground(image, s.at[0], s.at[1], s.at[2] + 1.5).unwrap_or(s.at[2] - 1.0);
                let (fx, fy) = facing(h);
                let (x, y) = (s.at[0] + fx * d, s.at[1] + fy * d);
                let gz = ground(image, x, y, base + 30.0).filter(|z| *z <= base + 2.0 && *z >= base - 3.0).unwrap_or(base);
                let from = [x, y, gz + 2.5];
                let target = [s.at[0] + fx * 1.5, s.at[1] + fy * 1.5, base + 2.0];
                let seen = sight(image, from, target, me).map(|hit| !hit);
                let ok = camera(image, p, from, target, 50.0);
                put(image, me, p, [from[0] + fx * 4.0, from[1] + fy * 4.0, from[2] - 1.5]);
                tracing::info!("photos: building {item} {:08x} \"{}\" variant {k}: heading {h:.0}, {d:.0} m out at ({:.2} {:.2} {:.2}), camera {ok}, line of sight clear {seen:?}", s.key, s.name, from[0], from[1], from[2]);
                p.step = Step::Variant { item, k, shoot: Some(now + 4500) };
            }
            Step::Inside { item, mut interior, since, shoot } => {
                let s = p.sites[item].clone();
                let Some(i) = s.inside else {
                    p.index = item + 1;
                    return;
                };
                if let Some(t) = shoot {
                    if now >= t {
                        shot(&format!("bld-{}-inside", s.file));
                        p.shot += 1;
                        p.step = Step::Taken { item, entity: None, at: now + 700 };
                        if interior != 0 {
                            call(image + UNPIN_INTERIOR, &[u64::from(interior)]);
                        }
                    } else {
                        p.step = Step::Inside { item, interior, since, shoot };
                    }
                    return;
                }
                if interior == 0 && now > since + 1500 {
                    interior = call(image + GET_INTERIOR_AT_COORDS, &place([i[0], i[1], i[2]]))[0] as u32;
                    if interior != 0 {
                        call(image + PIN_INTERIOR, &[u64::from(interior)]);
                    }
                }
                let ready = interior != 0 && call(image + IS_INTERIOR_READY, &[u64::from(interior)])[0] & 0xff != 0;
                if ready && now > since + 2500 || now > since + 15_000 {
                    // Eye height, a little down, along the most open of 12
                    // headings (clear lines of 2, 4, 6, 8 m; the heading in
                    // first on a tie: run 254 looked at walls).
                    let eye = [i[0], i[1], i[2] + 0.7];
                    let mut best = (i[3], -1.0f32);
                    for k in 0..12 {
                        let h = (i[3] + k as f32 * 30.0).rem_euclid(360.0);
                        let (fx, fy) = facing(h);
                        let mut clear = 0.0;
                        for r in [2.0f32, 4.0, 6.0, 8.0] {
                            if sight(image, eye, [eye[0] + fx * r, eye[1] + fy * r, eye[2] - 0.3], me) == Some(false) {
                                clear = r;
                            } else {
                                break;
                            }
                        }
                        if clear > best.1 {
                            best = (h, clear);
                        }
                    }
                    let ok = camera_look(image, p, eye, best.0, -8.0, 65.0);
                    tracing::info!("photos: building {item} {:08x} \"{}\" inside: interior {interior:#x} ready {ready} after {} ms; camera {ok} at ({:.2} {:.2} {:.2}) heading {:.0} (clear {} m; heading in {:.0})", s.key, s.name, now - since, eye[0], eye[1], eye[2], best.0, best.1, i[3]);
                    p.step = Step::Inside { item, interior, since, shoot: Some(now + 2500) };
                } else {
                    p.step = Step::Inside { item, interior, since, shoot: None };
                }
            }
            Step::Taken { item, at, .. } => {
                if now < at {
                    p.step = Step::Taken { item, entity: None, at };
                    return;
                }
                p.index = item + 1;
            }
            other => p.step = other,
        }
    }
}

/// `scout`: pictures of the photo spots from where the camera would be.
///
/// # Safety
/// As `call`.
unsafe fn scout(image: usize, me: [u64; 2], p: &mut Photos, now: u64) {
    // SAFETY: by contract.
    unsafe {
        let spots: Vec<[f32; 3]> = LAND.iter().chain(WATER.iter()).copied().collect();
        match std::mem::replace(&mut p.step, Step::Next) {
            Step::Next => {
                if p.index >= spots.len() {
                    next_job(p);
                    return;
                }
                let c = spots[p.index];
                put(image, me, p, [c[0], c[1] - 20.0, c[2] + 4.0]);
                p.step = Step::Arrive { item: p.index, at: now + 6000, tries: 0 };
            }
            Step::Arrive { item, at, tries } => {
                if now < at {
                    p.step = Step::Arrive { item, at, tries };
                    return;
                }
                let c = spots[item];
                let ok = camera(image, p, [c[0], c[1] - 15.0, c[2] + 4.0], c, 50.0);
                tracing::info!("photos: scout spot {item} ({:.2} {:.2} {:.2}): camera {ok}", c[0], c[1], c[2]);
                p.step = Step::Pose { item, entity: [0, 0], shoot: now + 2000 };
            }
            Step::Pose { item, entity, shoot } => {
                if now < shoot {
                    p.step = Step::Pose { item, entity, shoot };
                    return;
                }
                shot(&format!("spot-{item}"));
                p.index = item + 1;
            }
            other => p.step = other,
        }
    }
}

// ---------------------------------------------------------------------------
// The Pegassi Penthouse showcase (lead, 2026-12-11: the owner asked for
// "pictures of the penthouse and the view").

/// Its street door, the place inside the player is put at (upper level) and
/// the interior's own place (the gym level, z 183.3): shopentry.rs WAYS
/// 01c675fb and INTERIORS.md run 164.
const PENT_DOOR: [f32; 3] = [-28.60, -939.30, 10.20];
const PENT_UPPER: [f32; 3] = [-6.43, -966.41, 186.0];
const PENT_GYM: [f32; 3] = [0.47, -943.63, 184.33];

/// One picture of the showcase: its name, the camera (place, heading,
/// pitch, field of view), where the player waits (hidden), the clock.
#[derive(Clone)]
struct Show {
    name: String,
    cam: [f32; 3],
    h: f32,
    pitch: f32,
    fov: f32,
    player: [f32; 3],
    clock: (u64, u64),
}

static SHOWS: Mutex<Vec<Show>> = Mutex::new(Vec::new());
static PENT_INTERIOR: AtomicU64 = AtomicU64::new(0);

/// Clear metres from `from` along heading `h` (steps out to 25 m).
///
/// # Safety
/// As `call`.
unsafe fn clear_along(image: usize, from: [f32; 3], h: f32, me: [u64; 2]) -> f32 {
    let (fx, fy) = facing(h);
    let mut clear = 0.0;
    for r in [1.0f32, 2.0, 3.0, 4.5, 6.0, 8.0, 10.0, 13.0, 16.0, 20.0, 25.0] {
        // SAFETY: by contract.
        if unsafe { sight(image, from, [from[0] + fx * r, from[1] + fy * r, from[2]], me) } == Some(false) {
            clear = r;
        } else {
            break;
        }
    }
    clear
}

/// # Safety
/// As `call`.
unsafe fn penthouse(image: usize, me: [u64; 2], p: &mut Photos, now: u64) {
    // SAFETY: by contract, throughout.
    unsafe {
        match std::mem::replace(&mut p.step, Step::Next) {
            // 0: at the street door; 1: inside, the interior pinned and
            // ready; then the pictures.
            Step::Next if p.index == 0 => {
                put(image, me, p, PENT_DOOR);
                tracing::info!("photos: penthouse: at its street door");
                p.index = 1;
                p.step = Step::Arrive { item: 0, at: now + 5000, tries: 0 };
            }
            Step::Arrive { item: 0, at, tries } => {
                if now < at {
                    p.step = Step::Arrive { item: 0, at, tries };
                    return;
                }
                put(image, me, p, PENT_UPPER);
                p.step = Step::Inside { item: 0, interior: 0, since: now, shoot: None };
            }
            Step::Inside { item: 0, mut interior, since, .. } => {
                if interior == 0 && now > since + 1500 {
                    interior = call(image + GET_INTERIOR_AT_COORDS, &place([PENT_UPPER[0], PENT_UPPER[1], PENT_UPPER[2] + 1.0]))[0] as u32;
                    if interior != 0 {
                        call(image + PIN_INTERIOR, &[u64::from(interior)]);
                        PENT_INTERIOR.store(u64::from(interior), Ordering::Relaxed);
                    }
                }
                let ready = interior != 0 && call(image + IS_INTERIOR_READY, &[u64::from(interior)])[0] & 0xff != 0;
                if !(ready && now > since + 4000 || now > since + 20_000) {
                    p.step = Step::Inside { item: 0, interior, since, shoot: None };
                    return;
                }
                tracing::info!("photos: penthouse: interior {interior:#x} ready {ready} after {} ms", now - since);
                let upper_eye = [PENT_UPPER[0], PENT_UPPER[1], PENT_UPPER[2] + 0.6];
                let gym_eye = [PENT_GYM[0], PENT_GYM[1], PENT_GYM[2] + 0.6];
                let show = |name: &str, cam: [f32; 3], h: f32, player: [f32; 3]| Show { name: name.to_owned(), cam, h, pitch: -6.0, fov: 70.0, player, clock: (10, 0) };
                // The rooms: the views that came out well in run 235 (where
                // the camera was, measured), then two more from the hall
                // north of the stairs and any floor above it.
                let mut shows = vec![
                    show("pent-gym-wide", upper_eye, 90.0, PENT_UPPER),
                    show("pent-gym-mats", [-15.63, -966.41, 186.6], 270.0, PENT_UPPER),
                    show("pent-hall-stairs", [-4.71, -924.31, 184.93], 195.0, PENT_GYM),
                    show("pent-gallery", [-3.46, -958.31, 184.93], 345.0, PENT_GYM),
                    show("pent-hall-north", gym_eye, 15.0, PENT_GYM),
                    show("pent-lift-lobby", gym_eye, 165.0, PENT_GYM),
                ];
                let hall = [-4.71, -924.31, 184.93];
                let lines: Vec<(f32, f32)> = (0..24).map(|k| (k as f32 * 15.0, clear_along(image, hall, k as f32 * 15.0, me))).collect();
                tracing::info!("photos: penthouse hall: clear metres per 15 degrees {:?}", lines.iter().map(|l| l.1).collect::<Vec<_>>());
                let mut longest = lines.clone();
                longest.sort_by(|a, b| b.1.total_cmp(&a.1));
                let mut picked: Vec<f32> = Vec::new();
                for (h, d) in longest {
                    if picked.len() == 2 || d < 6.0 {
                        break;
                    }
                    if picked.iter().any(|p| {
                        let x = (h - p).rem_euclid(360.0);
                        x.min(360.0 - x) < 60.0
                    }) {
                        continue;
                    }
                    picked.push(h);
                    shows.push(show(&format!("pent-hall-h{h:03.0}"), hall, h, PENT_GYM));
                }
                // A floor above the hall (the stairs go up): the first
                // surface below 196 m over a 5 m grid around it, between
                // 187 and 194 m.
                let mut upstairs = None;
                'grid: for dx in [-10.0f32, -5.0, 0.0, 5.0, 10.0] {
                    for dy in [-10.0f32, -5.0, 0.0, 5.0, 10.0] {
                        if let Some(z) = ground(image, hall[0] + dx, hall[1] + dy, 196.0).filter(|z| (187.0..194.0).contains(z)) {
                            upstairs = Some([hall[0] + dx, hall[1] + dy, z + 1.6]);
                            break 'grid;
                        }
                    }
                }
                tracing::info!("photos: penthouse: a floor above the hall: {upstairs:?}");
                if let Some(u) = upstairs {
                    let ulines: Vec<(f32, f32)> = (0..24).map(|k| (k as f32 * 15.0, clear_along(image, u, k as f32 * 15.0, me))).collect();
                    if let Some(&(h, d)) = ulines.iter().max_by(|a, b| a.1.total_cmp(&b.1)) {
                        let (fx, fy) = facing(h);
                        let back = (d - 0.8).clamp(0.5, 20.0);
                        let far = [u[0] + fx * back, u[1] + fy * back, u[2]];
                        shows.push(show("pent-upstairs-1", far, (h + 180.0).rem_euclid(360.0), [u[0], u[1], u[2] - 1.0]));
                        shows.push(show("pent-upstairs-2", u, h, [u[0], u[1], u[2] - 1.0]));
                    }
                }
                // The view: run 235's three places just outside the glass
                // (east, south, west), and north looked for again from the
                // hall and the gym level's middle.
                let mut outside = vec![("east", 270.0f32, [6.37, -966.41, 186.6]), ("south", 180.0, [-6.43, -974.21, 186.6]), ("west", 90.0, [-18.23, -966.41, 186.6])];
                'north: for from in [hall, gym_eye, upper_eye] {
                    let (fx, fy) = facing(0.0);
                    let wall = clear_along(image, from, 0.0, me);
                    for k in 0..30 {
                        let r = wall + 0.8 + k as f32;
                        let c = [from[0] + fx * r, from[1] + fy * r, from[2]];
                        if clear_along(image, c, 0.0, me) >= 25.0 {
                            tracing::info!("photos: penthouse: view north from {from:?}: open air at {c:?}");
                            outside.insert(0, ("north", 0.0, c));
                            break 'north;
                        }
                    }
                }
                // Night and sunset first, day last (run 235: a phone call's
                // notice covered the day views made early).
                for (when, clock) in [("night", (22u64, 30u64)), ("sunset", (19, 30)), ("day", (10, 0)), ("day2", (10, 30))] {
                    for &(way, h, c) in &outside {
                        shows.push(Show { name: format!("pent-view-{way}-{when}"), cam: c, h, pitch: -6.0, fov: 65.0, player: PENT_UPPER, clock });
                    }
                }
                tracing::info!("photos: penthouse: {} pictures planned", shows.len());
                *SHOWS.lock().unwrap_or_else(|e| e.into_inner()) = shows;
                p.index = 0;
                p.step = Step::Variant { item: 0, k: 0, shoot: None };
            }
            Step::Variant { item: 0, k, shoot } => {
                let shows = SHOWS.lock().unwrap_or_else(|e| e.into_inner()).clone();
                let Some(s) = shows.get(k).cloned() else {
                    if let Some(i) = Some(PENT_INTERIOR.load(Ordering::Relaxed)).filter(|i| *i != 0) {
                        call(image + UNPIN_INTERIOR, &[i]);
                    }
                    tracing::info!("photos: penthouse: done");
                    next_job(p);
                    return;
                };
                match shoot {
                    None => {
                        let before = k.checked_sub(1).and_then(|j| shows.get(j)).map(|b| (b.clock, b.player));
                        if before.map(|b| b.0) != Some(s.clock) {
                            call(image + SET_CLOCK_TIME, &[s.clock.0, s.clock.1, 0, 0]);
                            call(image + PAUSE_CLOCK, &[1, 0]);
                        }
                        if before.map(|b| b.1) != Some(s.player) {
                            put(image, me, p, s.player);
                        }
                        let ok = camera_look(image, p, s.cam, s.h, s.pitch, s.fov);
                        // A new time of day or place: light and the far city settle.
                        let wait = if before.map(|b| b.0) != Some(s.clock) { 9000 } else if before.map(|b| b.1) != Some(s.player) { 6000 } else { 2500 };
                        tracing::info!("photos: penthouse: {} camera {ok} at ({:.2} {:.2} {:.2}) heading {:.0} clock {:02}:{:02}", s.name, s.cam[0], s.cam[1], s.cam[2], s.h, s.clock.0, s.clock.1);
                        p.step = Step::Variant { item: 0, k, shoot: Some(now + wait) };
                    }
                    Some(t) if now < t => p.step = Step::Variant { item: 0, k, shoot: Some(t) },
                    Some(_) => {
                        shot(&s.name);
                        p.shot += 1;
                        // Held still until the capture saved it (run 235:
                        // each picture showed the next camera).
                        p.step = Step::Variant { item: 1, k, shoot: Some(now + 5000) };
                    }
                }
            }
            Step::Variant { item: 1, k, shoot: Some(t) } => {
                let name = SHOWS.lock().unwrap_or_else(|e| e.into_inner()).get(k).map(|s| s.name.clone()).unwrap_or_default();
                if saved(&name) || now >= t {
                    if !saved(&name) {
                        tracing::warn!("photos: penthouse: {name} not saved in 5 s");
                    }
                    p.step = Step::Variant { item: 0, k: k + 1, shoot: None };
                } else {
                    p.step = Step::Variant { item: 1, k, shoot: Some(t) };
                }
            }
            other => p.step = other,
        }
    }
}
