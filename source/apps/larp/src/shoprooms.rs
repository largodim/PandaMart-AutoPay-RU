//! New rooms from the title's own props (interiors work, 2026-12-11).
//!
//! A room is a shell the game already has (an interior, e.g. a garage) plus
//! a list of props the mod places in it while the player is inside: each
//! prop is made with the title's own VI_CREATE_OBJECT_ASYNC (0x4c129c0),
//! held still, and deleted again when the player leaves. The world files are
//! not touched; nothing is saved: the props are made again from the table
//! on every visit. Measured in runs 142-143: 140 props made over 10 visits,
//! 0 failed, all gone 1.5 s after their delete, no crash.
//!
//! HOW AN ENTITY IS MADE (the method; [D] Ghidra int01-09, [M] runs 141-143):
//! 1. The native takes 11 cells [D: FUN_144c129c0]: model key (u64, the
//!    MurmurHash3_x64_128 low half of the lower-cased name), place (2 cells:
//!    x|y, z), flags in cells 3, 4, 6, 7 (cell 5 unused), a u32 (cell 8),
//!    a cancellation token (cell 9, 0 = none) and cell 10 = the index of the
//!    script type "System.Threading.Tasks.Task`1<RSGS.Core.Prop>" (type id
//!    0x5a67ca801eb43ec7 = MurmurHash3 of that name, case kept). We pass the
//!    game's own second call's shape: [model, xy, z, 0, 1, 0, 0, 0, 0, 0, index].
//! 2. The index is resolved in the CURRENT program (the innermost script
//!    frame's, FUN_14192d3c0), and the Task object gets that program's runtime
//!    type. Only the scripts' "Native" module (program name hash 0x48391b87,
//!    where RSGS.Core's PropMethods.CreateAsync lives) gives a Task the
//!    collector sizes right; any other program's Task<Prop> is sized 0x10
//!    bytes and the creation's writes at +0x12 / +0x28 corrupt the script
//!    heap (run 141: the collector's sweep FUN_14558f170 faulted 4 s later).
//!    So `with_program` pushes one script frame of the Native module on the
//!    calling script thread (thread +0x48 current frame; frame layout [C]
//!    scripthook-vi), the native is called with the Native module's OWN index
//!    of the type (0x5a3 in this build; found by `token_of` on the module the
//!    calling program imports under 0x48391b87), and the frame is popped.
//!    A task whose header (+0x00, its runtime type) is not inside the Native
//!    module stops all making for the run.
//! 3. The task is pinned at once (0x381a110(holder[4], task)): the native
//!    registers it under a weak handle and it would be collected.
//! 4. Polled on later ticks: +0x12 status (3 running, 5 done), +0x20 error,
//!    +0x28 the entity's 16-byte script handle. Then unpinned
//!    (0x205d410(holder)) on the SAME script thread, the entity placed
//!    (SET_ENTITY_COORDS_NO_OFFSET, SET_ENTITY_HEADING, optionally
//!    PLACE_OBJECT_ON_GROUND_PROPERLY) and frozen. 37-400 ms per prop.
//! 5. The entity belongs to the script instance that made it: DELETE_OBJECT
//!    (0x4c12de0, cell 0 = address of the handle) deletes only on that
//!    script thread (FUN_1419baf90 compares the owner); the delete is
//!    deferred (DOES_ENTITY_EXIST is still true right after, false 1.5 s on).
//! The maker thread is the first script thread whose program imports the
//! Native module (thread 0x7, script 0x5b5eeffe, in every run so far); a
//! creation refused at once (status 5, no entity) moves it to another thread.
//! The same pattern should make other async entities: the Native module also
//! holds the other Task<T> types (Task<Ped> 0x50c400f33d4a0d55; for vehicles
//! scripthook-vi reports Task<Vehicle> at index 0xafa there [C], type id
//! mm3("System.Threading.Tasks.Task`1<RSGS.Core.Vehicle>") = 0xb160382e3f59ff92
//! [our hash, not measured]); their natives' cells differ.
//! Credits: the task pin/unpin/poll pattern and PED_TASK are CptnTrainer's
//! scriptspawn (CptnMath, github.com/CptnMathh/CptnTrainer, AGPL-3.0 with
//! attribution terms; its script-thread files also credit "worldsmith by
//! worldsmithh", GPL-3.0-or-later); the script runtime layout (programs,
//! imports, threads, frames) and the Task<Prop> type name are
//! scripthook-vi's (github.com/modpapi/scripthook-vi, GPL-3.0-or-later,
//! NativeDB data CC BY 4.0). Re-measured here; no code of theirs is copied.
//!
//! Rooms are data (`parse`; shoprooms.txt built in, LARP_ROOMS_FILE replaces
//! it; its header lists every line kind). A room's shell interior is pinned
//! within 40 m and waited for. Owned shells share a population pass with
//! the grounds. A room may be BOUND TO A HOME (`home <key> enter
//! x y z h`): shopentry.rs's Hold Y door then lands the player at `enter`,
//! `prepare` makes the room first (the door waits for `prepared`, at most
//! its 8 s), and the room exists only through that door. Leaving deletes the
//! props. A save made inside resumes at the home's door (the title moves the
//! player out of the shell on load; the props are never in the save).
//! A shell is stripped for the room: `hide` lines take the shell's own
//! objects of those models out by handle (40 m down, unseen, held; put back
//! on leaving; passes again 1.5/4/9/15 s on for late ones; never the room's
//! own props), `hide ... map` hides a map building's model
//! (CREATE_MODEL_HIDE), `setoff`/`seton` switch the shell's entity sets.
//! The maker script thread can end during play (run 150: two did): its
//! IS_THREAD_ACTIVE is checked every 2 s and a new maker takes its props
//! over (SET_ENTITY_AS_MISSION_ENTITY) so they can still be deleted.
//!
//! Test switches (with `LARP_SHOP=1`; nothing runs without one):
//! - `LARP_ROOMS_WATCH=1`: the game's own object creations logged (cells,
//!   the type their index names, the task after 6 s). Detours two natives
//!   from the start; logs only once the world has begun.
//! - `LARP_ROOMS_TYPES=1`: per script program: type count, Task<Prop>'s record.
//! - `LARP_ROOMS_POOLS=<s>`: the title's pools (owner blocks near the known ones).
//! - `LARP_ROOMS_NEAR=<s>,...`: every pool entity within `LARP_ROOMS_RADIUS`
//!   m (12) of the player: type, model key, place (name them offline).
//! - `LARP_ROOMS_SETS=<s>,...` / `LARP_ROOMS_ALLSETS=<s>`: entity sets of
//!   the player's interior / of every live interior;
//!   `LARP_ROOMS_SETON=<interior>:<set>,...@<s>`: sets turned on.
//! - `LARP_ROOMS_TRY=<s>` with `LARP_ROOMS_MODEL=<name|0xkey>,...`: props in
//!   a row 2.5 m ahead, deleted 40 s later.
//! - `LARP_ROOMS_IPL=<name>,...@<s>[@<s>]`: map data asked for (and let go).
//! - `LARP_ROOMS_CAM=1`: frames of each visit's room (player and camera
//!   turned to it); `LARP_ROOMS_PRIVATE_AFTER=<ms>`: privacy delayed.
//! - `LARP_ROOMS_FILE=<file>`: rooms from a text table; `LARP_ROOMS=0`: off.

use crate::modaddr::Addr;
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::time::Instant;

use crate::shop::call;

#[path = "shopdoors.rs"]
pub(crate) mod doors;

/// The stretch goals' feasibility tests (vehicles, peds, attaching; off
/// unless LARP_STRETCH is set).
#[path = "shopfurnitureplan.rs"]
pub(crate) mod furnitureplan;
#[path = "shopstudio.rs"]
mod studio;
#[path = "shopfurniture.rs"]
mod furniture;
#[path = "shopislandclear.rs"]
pub(crate) mod islandclear;
#[path = "shopislandcouriers.rs"]
pub(crate) mod islandcouriers;
#[path = "shopislandcollect.rs"]
pub(crate) mod islandcollect;
#[path = "shopislandpiles.rs"]
mod islandpiles;
#[path = "shopislandvault.rs"]
mod islandvault;
#[path = "shopislandsecurity.rs"]
mod islandsecurity;
#[path = "shopislandgym.rs"]
pub(crate) mod islandgym;
#[path = "shopstretch.rs"]
mod stretch;
#[path = "shoppalmer.rs"]
mod palmer;
pub(crate) use palmer::has_local_gang;
/// Yachts: delivery to a berth, the crew aboard (shopyacht.rs).
#[path = "shopyacht.rs"]
pub(crate) mod yacht;
/// The cruise ship: sold, rigged on a hidden boat, its deck and helm
/// (shopcruise.rs).
#[path = "shopcruise.rs"]
pub(crate) mod cruise;
/// Home staff: a housekeeper in an owned home (shopstaff.rs).
#[path = "shopstaff.rs"]
pub(crate) mod staff;
/// Stamina from working out: the title's attribute ranks (shopfitness.rs).
#[path = "shopfitness.rs"]
pub(crate) mod fitness;
#[path = "shopgymmotion.rs"]
mod gymmotion;
/// Bribes: the wanted level cleared, the police look away (shopbribes.rs).
#[path = "shopair.rs"]
mod air;
#[path = "shoprides.rs"]
pub(crate) mod rides;
#[path = "shopdealertruck.rs"]
pub(crate) mod dealer_truck;
#[path = "shopdealer.rs"]
pub(crate) mod dealer;
#[path = "shoprescue.rs"]
mod rescue;
#[path = "shophangar.rs"]
pub(crate) mod hangar;

#[path = "shopbribes.rs"]
pub(crate) mod bribes;

/// Bodyguards hired in PandaMart: made and kept on the maker thread.
#[path = "shopguards.rs"]
pub(crate) mod guards;

/// The parking lot's go/no-go tests (off unless LARP_LOT_TEST is set).
#[path = "shoplottest.rs"]
mod lottest;
/// The parking lot (shoplot.rs, a child of the tests' module for its makers).
pub(crate) use lottest::lot;

const GET_ENTITY_COORDS: Addr = Addr(0x3c0_9d00);
const GET_ENTITY_HEADING: Addr = Addr(0x3c0_9ed0);
const GET_INTERIOR_FROM_ENTITY: Addr = Addr(0x3e8_5e00);
const GET_INTERIOR_AT_COORDS: Addr = Addr(0x3e8_5d40);
/// VI_CREATE_OBJECT_ASYNC (0xb5d931480f975ee7) and its V2, the ped and
/// model-request ones (watched only).
const CREATE_OBJECT: Addr = Addr(0x4c1_29c0);
const CREATE_OBJECT_V2: Addr = Addr(0x4c1_2a70);
const CREATE_PED: Addr = Addr(0x4bc_8dc0);
const REQUEST_MODEL_ASYNC: Addr = Addr(0x446_1000);
const DELETE_OBJECT: Addr = Addr(0x4c1_2de0);
const DOES_ENTITY_EXIST: Addr = Addr(0x3c0_7510);
const GET_ENTITY_MODEL: Addr = Addr(0x3c0_a460);
const FREEZE_ENTITY_POSITION: Addr = Addr(0x3c0_8a00);
/// PLACE_OBJECT_ON_GROUND_PROPERLY: entity 2, two flags [D: 0x144c16080].
const PLACE_ON_GROUND: Addr = Addr(0x4c1_6080);
const SET_ENTITY_HEADING: Addr = Addr(0x3c1_3b80);
/// SET_ENTITY_ROTATION (entity 2, rotation 2 (x|y, z; radians), order, bool)
/// [D: INTERIORS.md; M: the phone engineer's run 252].
const SET_ENTITY_ROTATION: Addr = Addr(0x3c1_4d00);
/// SET_ENTITY_COORDS_NO_OFFSET: entity 2, place 2, three flags, a u32.
const SET_ENTITY_COORDS_NO_OFFSET: Addr = Addr(0x3c1_36d0);
/// SET_ENTITY_COORDS (entity 2, place 2, three axis flags, clear area, f32)
/// and REQUEST_COLLISION_AT_COORD (place 2): the shop's teleport.
const SET_ENTITY_COORDS: Addr = Addr(0x3c1_3760);
const REQUEST_COLLISION_AT_COORD: Addr = Addr(0x446_9e80);
/// GET_ID_OF_THIS_THREAD, GET_HASH_OF_THIS_SCRIPT_NAME.
const THREAD_ID: Addr = Addr(0x446_8ff0);
const SCRIPT_HASH: Addr = Addr(0x445_e0b0);
const IS_MODEL_AN_OBJECT: Addr = Addr(0x446_05a0);
const IS_MODEL_IN_CDIMAGE: Addr = Addr(0x446_99e0);
/// IS_INTERIOR_ENTITY_SET_ACTIVE (interior, set hash).
const IS_SET_ACTIVE: Addr = Addr(0x3e9_3510);
/// ACTIVATE_INTERIOR_ENTITY_SET (interior, set hash, flags, bool) [D: 0x143e82440]
/// and DEACTIVATE_INTERIOR_ENTITY_SET (interior, set hash, bool) [D: 0x143e93140].
const ACTIVATE_SET: Addr = Addr(0x3e8_2440);
const DEACTIVATE_SET: Addr = Addr(0x3e9_3140);
/// GET_INTERIOR_LOCATION_AND_NAMEHASH (interior, place*, hash*).
const INTERIOR_LOCATION: Addr = Addr(0x3e8_5eb0);
/// START_EXPENSIVE_SYNCHRONOUS_SHAPE_TEST_LOS_PROBE (from 2, to 2, flags,
/// ignore entity 2, options) and GET_SHAPE_TEST_RESULT (handle, hit*, end*,
/// normal*, entity*, bool) [D: 0x144462e00, 0x14445f390].
const LOS_PROBE: Addr = Addr(0x446_2e00);
const SHAPE_RESULT: Addr = Addr(0x445_f390);
/// SET_ENTITY_AS_MISSION_ENTITY (entity 2, bool, bool): the calling script
/// becomes the owner [D: FUN_141852b70 passes the current script].
const SET_ENTITY_AS_MISSION_ENTITY: Addr = Addr(0x3c1_2f00);
/// IS_THREAD_ACTIVE (thread id, bool) [D: 0x144469a40].
const IS_THREAD_ACTIVE: Addr = Addr(0x446_9a40);
/// _QUEUE_SAVEGAME_OPERATION (op < 2) and _GET_STATUS_OF_SAVEGAME_OPERATION
/// (op) [D: FUN_143e9a200 queues a save of the current slot].
const QUEUE_SAVE: Addr = Addr(0x3e8_eb30);
const SAVE_STATUS: Addr = Addr(0x3e8_7d00);
/// CREATE_MODEL_HIDE (place 2, radius, model, bool, bool) / REMOVE_MODEL_HIDE
/// (place 2, radius, model, bool) [D: 0x143c06bc0, 0x143c11140].
const CREATE_MODEL_HIDE: Addr = Addr(0x3c0_6bc0);
const REMOVE_MODEL_HIDE: Addr = Addr(0x3c1_1140);
/// SET_PED_DESIRED_HEADING (ped 2, f32).
const SET_PED_DESIRED_HEADING: Addr = Addr(0x4bd_89b0);
/// Stage 3 [table rvas; the first two decompiled, int14-int16]:
/// GET_PLAYER_INTERACTION_TARGET_ENTITY (player, out handle*, from the
/// lock-on slot 0 / the other 1, bool) -> bool; TASK_TURN_PED_TO_FACE_COORD
/// (ped 2, place 2, ms); GET_ENTITY_HEALTH (entity 2); GET_CLOCK_HOURS,
/// GET_CLOCK_MINUTES; IS_PED_USING_ANY_SCENARIO (ped 2, bool).
const INTERACTION_TARGET: Addr = Addr(0x450_1370);
const TASK_TURN_TO_FACE_COORD: Addr = Addr(0x44c_8780);
const GET_ENTITY_HEALTH: Addr = Addr(0x3c0_9f50);
const CLOCK_HOURS: Addr = Addr(0x3cd_0e10);
const CLOCK_MINUTES: Addr = Addr(0x3cd_0e60);
const USING_ANY_SCENARIO: Addr = Addr(0x445_fc30);
/// IS_ENTITY_A_MISSION_ENTITY (entity 2) -> bool (NativeDB for this build).
const IS_MISSION_ENTITY: Addr = Addr(0x3c0_d820);
/// SET_ENTITY_VISIBLE (entity 2, bool).
const SET_ENTITY_VISIBLE: Addr = Addr(0x3c1_4f80);
/// _CUT_GAMEPLAY_CAM_TO_RELATIVE_HEADING_AND_PITCH (f32, f32) [D: 0x143cd0020].
const CAM_CUT: Addr = Addr(0x3cd_0020);
/// The script camera, as the phone engineer's shopphotos.rs uses it [D: ph50;
/// M: its runs 250-253]: CREATE_CAMERA (hash, bool) -> cam; SET_CAM_COORD
/// (cam, place 2, bool); POINT_CAM_AT_COORD (cam, place 2); SET_CAM_FOV (cam,
/// f32); SET_CAM_ACTIVE (cam, bool); RENDER_SCRIPT_CAMS (on, ease, ms, bool,
/// bool, int); DESTROY_CAM (cam, bool). A camera belongs to the script that
/// made it: only a script whose owner id (FUN_144f61e80) is not 0 may make
/// one, so it is made on the maker thread.
const CREATE_CAMERA: Addr = Addr(0x3cc_fe80);
const SET_CAM_COORD: Addr = Addr(0x3cd_6540);
const POINT_CAM_AT_COORD: Addr = Addr(0x3cd_5500);
const SET_CAM_FOV: Addr = Addr(0x3cd_6640);
const SET_CAM_ACTIVE: Addr = Addr(0x3cd_64a0);
const RENDER_SCRIPT_CAMS: Addr = Addr(0x3cd_5ee0);
const DESTROY_CAM: Addr = Addr(0x3cd_00e0);
const SCRIPT_OWNER: Addr = Addr(0x4f6_1e80);
/// joaat("default_scripted_camera").
const SCRIPTED_CAMERA: u64 = 0x0192_86a9;
/// GET_MODEL_DIMENSIONS (model u64, min*, max*) [D: ph50; M: the phone
/// engineer's vehicle sizes, run 251].
const MODEL_DIMENSIONS: Addr = Addr(0x3e8_67b0);
/// Loot and carry natives (names and cells from the NativeDB table,
/// phone-mod\natives-named.tsv; this build's handlers):
/// GET_LOOTING_PICKUP_TARGET_ENTITY (ped 2) -> entity; _IS_ENTITY_FULLY_LOOTED
/// (entity 2) -> bool; _SET_ENTITY_FULLY_LOOTED (entity 2, bool);
/// GET_IS_CARRIABLE_ENTITY (entity 2) -> bool; GET_CARRIABLE_ENTITY_STATE
/// (entity 2); MAKE_OBJECT_NOT_CARRIABLE (entity 2).
const LOOTING_TARGET: Addr = Addr(0x4bc_b520);
const IS_FULLY_LOOTED: Addr = Addr(0x3c0_de70);
const SET_FULLY_LOOTED: Addr = Addr(0x3c1_3a60);
const IS_CARRIABLE: Addr = Addr(0x44b_e8f0);
const CARRIABLE_STATE: Addr = Addr(0x3c0_8ec0);
const NOT_CARRIABLE: Addr = Addr(0x44c_11c0);
/// Scenarios [D: int15]: TASK_USE_NEAREST_SCENARIO_TO_COORD (ped 2, place 2,
/// radius f32, time u32, four flags); GET_SCENARIO_POINTS_IN_AREA (place 2,
/// radius f32, out array) -> count; CLEAR_PED_TASKS_IMMEDIATELY (ped 2,
/// bool, bool) [names: natives-named.tsv].
const USE_NEAREST_SCENARIO: Addr = Addr(0x44c_8ad0);
/// IS_NAVMESH_LOADED_IN_AREA (place 2, place 2) -> bool (G1 probe).
const IS_NAVMESH_LOADED_IN_AREA: Addr = Addr(0x4bc_fae0);
/// GET_SAFE_COORD_FOR_PED (place 2, on ground, out place, flags) -> bool.
const GET_SAFE_COORD_FOR_PED: Addr = Addr(0x4bc_e580);
/// ADD_NAVMESH_REQUIRED_REGION (x, y, radius as floats).
const ADD_NAVMESH_REQUIRED_REGION: Addr = Addr(0x4bc_63b0);
/// ARE_ALL_NAVMESH_REGIONS_LOADED () -> bool.
const ARE_ALL_NAVMESH_LOADED: Addr = Addr(0x4bc_6a80);
/// _GET_SCENARIO_POINT_ARRAY_FROM_ENTITY (entity 2, out) -> count (story
/// scripts read it at the game's bench press, run 654).
const SCEN_ARRAY_FROM_ENTITY: Addr = Addr(0x445_ee50);
/// DOES_SCENARIO_POINT_EXIST (point 2) -> bool.
const DOES_SCENARIO_POINT_EXIST: Addr = Addr(0x446_1ef0);
const SCENARIO_POINTS_IN_AREA: Addr = Addr(0x445_f170);
const CLEAR_PED_TASKS_NOW: Addr = Addr(0x44b_d5c0);
/// The ped pool's owner pointer (CptnTrainer's PED_POOL_RVA; type 3 entries, run 141).
const PED_POOL: Addr = Addr(0xabb_6918);
/// The object pool's owner pointer (the props the mod makes are in it).
const OBJECT_POOL: Addr = Addr(0xabb_e2e8);
/// The scenario points last decoded near him (handle, type).
static SCEN_POINTS: Mutex<Vec<([u64; 2], u32)>> = Mutex::new(Vec::new());

/// The elements of a managed array the title wrote (count u32 at +0x8, the
/// element size at +0x10, the elements from +0x28): scenario point handles,
/// two cells when the size is 16, else one.
fn managed_points(arr: usize) -> Vec<[u64; 2]> {
    let Some(h) = read(arr, 0x28) else { return Vec::new() };
    let n = u32::from_le_bytes([h[8], h[9], h[10], h[11]]) as usize;
    let size = u32::from_le_bytes([h[16], h[17], h[18], h[19]]) as usize;
    if !(1..=64).contains(&n) || !(4..=16).contains(&size) {
        tracing::info!("rooms scen watch: the array at {arr:#x} reads count {n}, size {size}: not followed");
        return Vec::new();
    }
    let Some(d) = read(arr + 0x28, n * size) else { return Vec::new() };
    let word = |o: usize, w: usize| -> u64 { (0..w).fold(0u64, |v, k| v | u64::from(d[o + k]) << (8 * k)) };
    (0..n)
        .map(|i| {
            let o = i * size;
            match size {
                16 => [word(o, 8), word(o + 8, 8)],
                8 => [word(o, 8), 0],
                _ => [word(o, 4), 0],
            }
        })
        .collect()
}

/// The title's entity -> script handle (entity*, out 16 bytes, 2 = make one
/// if it has none) [D: FUN_1402a6520, as GET_CLOSEST_OBJECT_OF_TYPE uses it].
const ENTITY_HANDLE: Addr = Addr(0x2a_6520);
/// REQUEST_IPL_HASH, REMOVE_IPL, IS_IPL_ACTIVE_HASH (u64: mm3 of the name).
const REQUEST_IPL: Addr = Addr(0x446_9f30);
const REMOVE_IPL: Addr = Addr(0x446_9d40);
const IS_IPL_ACTIVE: Addr = Addr(0x446_98f0);
/// PIN_INTERIOR_IN_MEMORY, UNPIN_INTERIOR, IS_INTERIOR_READY (interior id).
const PIN_INTERIOR: Addr = Addr(0x3e8_e980);
const UNPIN_INTERIOR: Addr = Addr(0x3e9_2fc0);
const IS_INTERIOR_READY: Addr = Addr(0x3e8_bdf0);
/// The title's task pin and unpin [D: they hold a task in the script
/// context's pin table, TLS block +0x1470 +0x1608] (CptnTrainer's RVAs,
/// matched in this build).
const TASK_PIN: Addr = Addr(0x381_a110);
const TASK_UNPIN: Addr = Addr(0x205_d410);
/// The engine's own script types (a task index with bit 31 set, bit 30 clear).
const GLOBAL_TYPES: Addr = Addr(0xabc_3cb0);
/// The interior pool's pointer [D: FUN_143eb97b0].
const INTERIOR_POOL: Addr = Addr(0x9e5_76c8);
/// The script task types: a type's id is MurmurHash3_x64_128 (low 64, seed
/// 0, case kept) of its full name: "System.Threading.Tasks.Task`1<RSGS.Core.Ped>"
/// gives 0x50c400f33d4a0d55, CptnTrainer's PED_TASK [checked here]; the type
/// names of the creation natives are scripthook-vi's NativeDB's [C].
const PED_TASK: u64 = 0x50c4_00f3_3d4a_0d55;
/// "System.Threading.Tasks.Task`1<RSGS.Core.Prop>": VI_CREATE_OBJECT_ASYNC's.
const PROP_TASK: u64 = 0x5a67_ca80_1eb4_3ec7;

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

fn i16_at(b: &[u8], at: usize) -> i16 {
    b.get(at..at + 2).map_or(0, |c| i16::from_le_bytes([c[0], c[1]]))
}

fn f32_at(b: &[u8], at: usize) -> f32 {
    f32::from_bits(u32_at(b, at))
}

fn read_u64(at: usize) -> Option<u64> {
    read(at, 8).map(|b| u64_at(&b, 0))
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

fn unplace(r: &[u64]) -> [f32; 3] {
    [f32::from_bits(r[0] as u32), f32::from_bits((r[0] >> 32) as u32), f32::from_bits(r[1] as u32)]
}

/// How far beyond a room's circle he may go before he is out of it (the
/// circle itself decides when he comes in).
const LEAVE_MARGIN: f32 = 2.5;

fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// Whether room `r` is a garage's (bound to a way that is no mod-made home):
/// a single-level shell (Domestic Timbers, 7th Avenue).
fn garage_room(r: &Room) -> bool {
    r.home.is_some_and(|h| crate::shopentry::WAYS.iter().any(|w| w.key == h && !crate::shopentry::is_home(w)))
}

/// Where a prop is asked for. The title makes an object with its box's bottom
/// at the asked height and files it under the interior it is made in; moving it
/// afterwards seems not to file it again. Run 718: a tool board 1 cm off a wall,
/// a parts rail made 0.2 m above the ceiling and 7th Avenue's cabinet made 2 mm
/// under its floor were all listed in place yet never drawn. So in a garage's
/// room a prop is made 0.4 m nearer the room's middle and 0.05 to 1.2 m above
/// its floor, then moved to its own place once made. Elsewhere (homes of more
/// than one level among them): its own place, as before.
fn make_spot(rooms: &[Room], at: [f32; 3]) -> [f32; 3] {
    let Some(r) = rooms.iter().find(|r| garage_room(r) && dist([r.at[0], r.at[1], 0.0], [at[0], at[1], 0.0]) < r.radius) else { return at };
    let (dx, dy) = (r.at[0] - at[0], r.at[1] - at[1]);
    let d = (dx * dx + dy * dy).sqrt();
    let k = if d > 0.01 { 0.4f32.min(d) / d } else { 0.0 };
    [at[0] + dx * k, at[1] + dy * k, at[2].clamp(r.at[2] + 0.05, r.at[2] + 1.2)]
}

fn switch(name: &str) -> Option<String> {
    larp_core::given::var(name).filter(|v| !v.trim().is_empty())
}

fn times(name: &str) -> Vec<u64> {
    switch(name).map_or_else(Vec::new, |v| v.split(',').filter_map(|t| t.trim().parse::<f64>().ok()).map(|s| (s * 1000.0) as u64).collect())
}

fn hexnum(v: &str) -> Option<u64> {
    u64::from_str_radix(v.trim().trim_start_matches("0x"), 16).ok()
}

// ---------------------------------------------------------------------------
// The script runtime: the calling thread's script block, its program, the
// program's types.

/// The vtables of the title's script threads (scripthook-vi's
/// src/games/gta6/vi_script.h [C]: base 0x14654fd20, story 0x146560430,
/// pooled 0x14654fde0).
const THREAD_VTABLES: [Addr; 3] = [Addr(0x654_fd20), Addr(0x656_0430), Addr(0x654_fde0)];

/// The calling thread's script block: the TLS slot whose +0x1478 holds a
/// script thread (one of the title's script-thread vtables).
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
        // Reads only from here on, so any vtable in the title will do; the
        // known ones are logged (thread_kind).
        (vt >= image && vt < image + 0xb20_0000).then_some(b)
    })
}

/// The calling thread's script-thread vtable: its index in THREAD_VTABLES,
/// or its offset in the title when it is none of them.
fn thread_kind(image: usize) -> String {
    let vt = script_block(image).and_then(|b| read_u64(b + 0x1478)).and_then(|t| read_u64(t as usize)).unwrap_or(0) as usize;
    THREAD_VTABLES.iter().position(|&v| vt == image + v).map_or_else(|| format!("vt title+{:#x}", vt.wrapping_sub(image)), |i| format!("kind {i}"))
}

/// The program of the calling thread's innermost script frame, by reads
/// only (what the thread's vtable slot 4 answers [D: FUN_14192d3c0 calls
/// it]; frame layout from scripthook-vi [C]: thread +0x40 frames base, +0x48
/// current frame, 56-byte frames, +0x08 program, +0x18 locals, 0 on engine
/// frames; a program has version 111 at +0x18).
fn program(image: usize) -> Option<usize> {
    let block = script_block(image)?;
    let thread = read_u64(block + 0x1478)? as usize;
    let h = read(thread, 0x60)?;
    let (base, mut f) = (u64_at(&h, 0x40) as usize, u64_at(&h, 0x48) as usize);
    for _ in 0..64 {
        if f < base || f == 0 {
            return None;
        }
        let fr = read(f, 0x20)?;
        if u64_at(&fr, 0x18) != 0 {
            let prog = u64_at(&fr, 8) as usize;
            let version = read(prog + 0x18, 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]));
            return (version == 111).then_some(prog);
        }
        f -= 56;
    }
    None
}

/// A program's name hash (+0x10).
fn program_name(prog: usize) -> u32 {
    read(prog + 0x10, 4).map_or(0, |b| u32_at(&b, 0))
}

/// Every type of a program: (index, record, hash).
fn types(prog: usize) -> Vec<(u32, usize, u64)> {
    let mut out = Vec::new();
    let (Some(tab), Some(head)) = (read_u64(prog + 0x148), read(prog + 0x144, 4)) else { return out };
    let n = u32_at(&head, 0).min(256) as usize;
    let Some(entries) = read(tab as usize, n * 24) else { return out };
    for i in 0..n {
        let m = u64_at(&entries, i * 24) as usize;
        let (first, end) = (u32_at(&entries, i * 24 + 16), u32_at(&entries, i * 24 + 20));
        if end <= first || end - first > 20_000 {
            continue;
        }
        let Some(recs) = read_u64(m + 0x30).map(|v| v as usize) else { continue };
        let Some(all) = read(recs, (end - first) as usize * 0x88) else { continue };
        for k in 0..(end - first) as usize {
            out.push((first + k as u32, recs + k * 0x88, u64_at(&all, k * 0x88 + 0x10)));
        }
    }
    out
}

/// The record a task index names in a program (FUN_14192d3c0's lookup).
fn record_of(image: usize, prog: usize, index: u32) -> Option<usize> {
    if (index as i32) < 0 {
        return (index >> 30 & 1 == 0).then(|| image + GLOBAL_TYPES + (index & 0x3fff_ffff) as usize * 0x88);
    }
    types(prog).into_iter().find(|t| t.0 == index).map(|t| t.1)
}

fn token_of(prog: usize, hash: u64) -> Option<u32> {
    types(prog).into_iter().find(|t| t.2 == hash).map(|t| t.0)
}

/// The program `prog` imports under name hash `name` (its import table:
/// 24-byte entries, +0x00 the program, +0x08 its name hash; entry 0 is the
/// program itself).
fn import_program(prog: usize, name: u32) -> Option<usize> {
    let (tab, head) = (read_u64(prog + 0x148)? as usize, read(prog + 0x144, 4)?);
    let n = (u32_at(&head, 0) as usize).min(4096);
    let entries = read(tab, n * 24)?;
    (0..n).find(|&i| u32_at(&entries, i * 24 + 8) == name).map(|i| u64_at(&entries, i * 24) as usize).filter(|&p| p != 0)
}

/// The scripts' "Native" module (RSGS.Core: PropMethods.CreateAsync calls
/// VI_CREATE_OBJECT_ASYNC there with its own Task<Prop>, run 141's watch).
const NATIVE_MODULE: u32 = 0x4839_1b87;

/// The calling thread's script thread (TLS block +0x1478).
fn script_thread(image: usize) -> Option<usize> {
    let b = script_block(image)?;
    read_u64(b + 0x1478).map(|t| t as usize).filter(|&t| t != 0)
}

/// Runs `f` with one script frame of program `prog` pushed on the calling
/// thread's script thread, so that natives resolve script types through
/// `prog` (what the thread's vtable slot 4 answers: the innermost frame
/// with locals). The frame is popped after. Thread layout [C: scripthook-vi
/// vi_script.h, "PushProgramFrame", re-made here]: +0x40 frames base, +0x48
/// current frame, +0x58 frames end, +0x70 locals top, +0x90 stack top;
/// 56-byte frames {pc, program, args, locals, saved locals top}; a
/// program's code at +0xe8. Why [M, run 141]: a Task<Prop> made with the
/// type index of the calling program 0x17ca1d94 got that program's runtime
/// type, whose objects the collector sizes at 0x10 bytes; the creation
/// wrote its status at +0x12 and its entity at +0x28, over the next
/// object, and the collector's sweep (FUN_14558f170) faulted 4 s later.
/// The game's own calls make their Task<Prop> in the Native module.
///
/// # Safety
/// On a script thread of the title, inside a native call (the VM is not
/// running this thread's frames meanwhile).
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

/// The script context's handle table (+0x1588): used, free.
fn handles(image: usize) -> (u32, u32) {
    let Some(b) = script_block(image) else { return (0, 0) };
    let Some(ctx) = read_u64(b + 0x1470) else { return (0, 0) };
    let v = read_u64(ctx as usize + 0x1588).unwrap_or(0);
    (v as u32, (v >> 48) as u32)
}

// ---------------------------------------------------------------------------
// The game's own creation calls (LARP_ROOMS_WATCH).

#[repr(C)]
struct Context {
    args: *mut u64,
    results: *mut u64,
    argc: i32,
    reserved: u32,
}

const WATCHED: [(Addr, &str, usize); 4] =
    [(CREATE_OBJECT, "VI_CREATE_OBJECT_ASYNC", 10), (CREATE_OBJECT_V2, "VI_CREATE_OBJECT_ASYNC_V2", 9), (CREATE_PED, "VI_CREATE_PED_FROM_MODEL_ASYNC", 12), (REQUEST_MODEL_ASYNC, "VI_REQUEST_MODEL_ASYNC", 2)];
/// The world has begun (the player's ped seen by the tick): the watch logs
/// only from then on (run 140 ended at the menu with the watch looking at
/// every call).
static WORLD: AtomicBool = AtomicBool::new(false);
static WATCH_ORIGINAL: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];
static WATCH_SEEN: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
static IMAGE: AtomicUsize = AtomicUsize::new(0);
/// Our own call is under way (not logged as the game's).
static OURS: AtomicBool = AtomicBool::new(false);
/// The object-creation task type the game's own call used.
static OBJECT_TASK: AtomicU64 = AtomicU64::new(0);
/// Tasks of the game's calls, dumped a few times after (task, since ms).
static GAME_TASKS: Mutex<Vec<(usize, u64, &'static str)>> = Mutex::new(Vec::new());

fn watch(slot: usize, context: *mut Context) {
    let original = WATCH_ORIGINAL[slot].load(Ordering::Acquire);
    // SAFETY: the handler as it was (the detour's trampoline).
    let handler: extern "win64" fn(*mut Context) = unsafe { std::mem::transmute(original) };
    let (rva, name, token_cell) = WATCHED[slot];
    let _ = rva;
    let seen = WATCH_SEEN[slot].fetch_add(1, Ordering::Relaxed);
    if OURS.load(Ordering::Relaxed) || !WORLD.load(Ordering::Relaxed) || seen >= 40 {
        handler(context);
        return;
    }
    let image = IMAGE.load(Ordering::Relaxed);
    // SAFETY: the context a native handler is given; argc cells.
    let cells: Vec<u64> = unsafe {
        let n = ((*context).argc.max(0) as usize).min(16);
        std::slice::from_raw_parts((*context).args, n).to_vec()
    };
    let prog = program(image).unwrap_or(0);
    let token = cells.get(token_cell).copied().unwrap_or(0) as u32;
    let record = if prog != 0 { record_of(image, prog, token) } else { None };
    let hash = record.and_then(|r| read_u64(r + 0x10)).unwrap_or(0);
    let (thread, script) = (0u32, program_name(prog));
    let before = handles(image);
    handler(context);
    // SAFETY: the handler wrote its result cell.
    let result = unsafe { *(*context).results };
    if slot == 0 && hash != 0 {
        OBJECT_TASK.store(hash, Ordering::Relaxed);
    }
    let rec = record.and_then(|r| read(r, 0x88)).map(|b| hex(&b)).unwrap_or_default();
    tracing::info!(
        "rooms watch: {name} #{seen} by script {script:#010x} thread {thread:#x} program {prog:#x}: cells {cells:x?}; task index {token:#x} -> type {hash:#018x} (record {rec}); returned {result:#x} -> {}; handles {before:?} -> {:?}",
        read(result as usize, 0x60).map(|b| hex(&b)).unwrap_or_else(|| "unreadable".into()),
        handles(image)
    );
    if result != 0 {
        let now = STARTED.get_or_init(Instant::now).elapsed().as_millis() as u64;
        let mut g = GAME_TASKS.lock().unwrap_or_else(|e| e.into_inner());
        if g.len() < 16 {
            g.push((result as usize, now, name));
        }
    }
}

extern "win64" fn watch0(c: *mut Context) {
    watch(0, c)
}
extern "win64" fn watch1(c: *mut Context) {
    watch(1, c)
}
extern "win64" fn watch2(c: *mut Context) {
    watch(2, c)
}
extern "win64" fn watch3(c: *mut Context) {
    watch(3, c)
}

/// The title's pool of interaction prompt and action handles (HUD.md: FUN_1408bc570;
/// the pool head as the blip pool's: +0 base, +8 stride, +0xc capacity, +0x28 flags,
/// +0x30 mask; an entry's object at base + 0x18 + slot * stride).
const PROMPT_POOL: Addr = Addr(0x98f_84a0);

/// Every action showing at the last look, the standing ones and those that
/// came with an arrival included (the door's Leave line keeps its reach
/// short while any shows: run 552, a hold at a locked kettlebell the
/// player was put beside left the home).
static RAW_PROMPTS: AtomicU32 = AtomicU32::new(0);

pub(crate) fn game_prompts_raw() -> u32 {
    RAW_PROMPTS.load(Ordering::Relaxed)
}

/// How many of the game's interaction actions show now: an action object
/// holds its type at +0x28 and, while it shows, the ped it is with at +0x1f0
/// (HUD.md, run 309). The mod makes none of its own in this build, so any
/// is the game's: its prompt at a bed, fridge or gym piece wins over ours.
/// Also the first such object's type and ped, for the log.
pub(crate) fn game_prompts_shown(image: usize) -> (u32, u64, u64) {
    let Some(pool) = read_u64(image + PROMPT_POOL).map(|p| p as usize) else { return (0, 0, 0) };
    let Some(head) = read(pool, 0x38) else { return (0, 0, 0) };
    let (base, stride, capacity, flags, mask) = (u64_at(&head, 0) as usize, u32_at(&head, 8) as usize, u32_at(&head, 0xc) as usize, u64_at(&head, 0x28) as usize, u32_at(&head, 0x30));
    if base == 0 || stride < 0x20 || stride > 0x400 || capacity == 0 || capacity > 20_000 || mask == 0 {
        return (0, 0, 0);
    }
    let Some(f) = read(flags, capacity * 4) else { return (0, 0, 0) };
    // Actions that show for 20 s on end are the game's standing ones (run
    // 219: three of type 3 showed all the time, everywhere, and every mod
    // line yielded to them), not a prompt at a fixture: left out.
    static SEEN: Mutex<Vec<(usize, u64)>> = Mutex::new(Vec::new());
    let now = STARTED.get_or_init(Instant::now).elapsed().as_millis() as u64;
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let mut showing_now: Vec<usize> = Vec::new();
    let mut n = 0;
    let mut raw = 0;
    let mut first = (0u64, 0u64);
    for slot in 0..capacity {
        if u32_at(&f, slot * 4) & mask != mask {
            continue;
        }
        let Some(obj) = read_u64(base + 0x18 + slot * stride).map(|o| o as usize).filter(|&o| o != 0) else { continue };
        // The HUD layer's own prompt (the mod's line drawn by the title)
        // is not one of the game's.
        if obj == crate::shophud::own_action() {
            continue;
        }
        let Some(b) = read(obj + 0x28, 8) else { continue };
        let kind = u32_at(&b, 0);
        if kind == 0 || kind > 16 {
            continue;
        }
        let Some(with) = read_u64(obj + 0x1f0) else { continue };
        if with != 0 && with & 7 == 0 && with < 0x0000_7fff_ffff_ffff && with > 0x1_0000_0000 {
            showing_now.push(obj);
            raw += 1;
            let since = seen.iter().find(|x| x.0 == obj).map_or(now, |x| x.1);
            if now.saturating_sub(since) > 20_000 {
                continue;
            }
            if n == 0 {
                first = (u64::from(kind), with);
            }
            n += 1;
        }
    }
    seen.retain(|x| showing_now.contains(&x.0));
    RAW_PROMPTS.store(raw, Ordering::Relaxed);
    if n != 0 && gym_ready() {
        GYM.lock().unwrap_or_else(|e| e.into_inner()).controls(first.0);
    }
    // Actions that come within 3 s of a jump came with the arrival (runs
    // 510-511: three of type 1 for 20 s after every entry into a home, so the
    // fixtures' lines yielded and a Hold Y meant for the fridge went to the
    // door's "Leave"): standing ones at once.
    let arrival = crate::shophud::since_jump().is_some_and(|d| d.as_millis() < 3000);
    for o in showing_now {
        if !seen.iter().any(|x| x.0 == o) {
            seen.push((o, if arrival { now.saturating_sub(21_000) } else { now }));
        }
    }
    (n, first.0, first.1)
}

/// The trace of the game's own calls of chosen natives (`LARP_ROOMS_TRACE=
/// <rva>,...`, at most 12; `LARP_ROOMS_TRACE_AT=<from s>-<to s>` world
/// seconds; `LARP_ROOMS_WATCH_ITEMS=1` = the six item-interaction natives).
/// Per call: the script programs on the calling thread (innermost first: the
/// scripts' Native module, then the script that called it), the cells, the
/// model of each entity handle among them, the 0x48 bytes at a pointer cell,
/// the result. Reads only, and two title functions that natives themselves
/// call (the handle resolver). Logs only after the world has begun.
const TRACE_NAMES: [(usize, &str); 19] = [
    (0x44b_cd60, "CAN_START_ITEM_INTERACTION"),
    (0x44c_40d0, "_START_ITEM_INTERACTION"),
    (0x4bf_99b0, "START_TASK_ITEM_INTERACTION"),
    (0x44b_e4f0, "_GET_AVAILABLE_ITEM_INTERACTION"),
    (0x44c_10f0, "_LOAD_PED_ITEM_INTERACTION"),
    (0x44f_fea0, "_GET_LOCAL_PLAYER_TARGET_OF_ITEM_INTERACTION"),
    (0x450_4dd0, "CREATE_INTERACTION_PROMPT (12 cells)"),
    (0x450_7870, "SET_INTERACTION_ACTION_LABEL"),
    (0x450_77b0, "SET_INTERACTION_ACTION_TEXT"),
    (0x44f_bfc0, "GET_INTERACTION_ACTION_ID"),
    (0x450_1100, "GET_INTERACTION_ACTION_HOLD_PROGRESS"),
    (0x450_a780, "REMOVE_INTERACTION_PROMPT"),
    (0x450_4ea0, "ADD_INTERACTION_ACTION_LISTENER"),
    (0x44f_bf20, "ADD_INTERACTION_PROMPT_FLAG"),
    (0x44f_bf70, "ADD_INTERACTION_ACTION_FLAG"),
    (0x44c_85f0, "TASK_START_SCENARIO_IN_PLACE_HASH"),
    (0x44c_8540, "TASK_START_SCENARIO_AT_POSITION"),
    (0x44c_8b70, "TASK_USE_SCENARIO_POINT"),
    (0x450_0eb0, "FIND_INTERACTION_ACTION_BY_INPUT"),
];
const ITEM_NATIVES: [Addr; 6] = [Addr(0x44b_cd60), Addr(0x44c_40d0), Addr(0x4bf_99b0), Addr(0x44b_e4f0), Addr(0x44c_10f0), Addr(0x44f_fea0)];
static TRACE_AT: [AtomicUsize; 12] = [const { AtomicUsize::new(0) }; 12];
static TRACE_ORIGINAL: [AtomicUsize; 12] = [const { AtomicUsize::new(0) }; 12];
static TRACE_SEEN: [AtomicU64; 12] = [const { AtomicU64::new(0) }; 12];
/// The world-ms window of the trace (0, MAX: always).
static TRACE_WINDOW: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(u64::MAX)];

/// The script programs of the calling thread's frames, innermost first.
fn program_chain(image: usize) -> Vec<u32> {
    let mut out = Vec::new();
    let Some(block) = script_block(image) else { return out };
    let Some(thread) = read_u64(block + 0x1478) else { return out };
    let Some(h) = read(thread as usize, 0x60) else { return out };
    let (base, mut f) = (u64_at(&h, 0x40) as usize, u64_at(&h, 0x48) as usize);
    for _ in 0..64 {
        if f < base || f == 0 || out.len() >= 8 {
            break;
        }
        let Some(fr) = read(f, 0x20) else { break };
        let prog = u64_at(&fr, 8) as usize;
        if prog != 0 && read(prog + 0x18, 2).is_some_and(|b| u16::from_le_bytes([b[0], b[1]]) == 111) {
            let name = program_name(prog);
            if out.last() != Some(&name) {
                out.push(name);
            }
        }
        f -= 56;
    }
    out
}

/// The model key of the entity a script handle names (0 if none), by
/// DOES_ENTITY_EXIST and GET_ENTITY_MODEL (called after the traced handler
/// has returned, on the same script thread).
/// LARP_GYM_PROBE's near step (see there).
///
/// # Safety
/// As `call`, on the rooms' maker thread.
unsafe fn gym_near(image: usize, me: [u64; 2], s: &Rooms, pos: [f32; 3], model: &str, d: f32) {
    let key = mm3(&model.to_ascii_lowercase());
    // SAFETY: by contract, throughout; the pool read as LARP_ROOMS_FIND does.
    unsafe {
        let Some(p) = read_u64(image + OBJECT_POOL).and_then(|o| pool_from(OBJECT_POOL.0, o as usize)) else { return };
        let mut best: Option<([f32; 3], [u64; 2])> = None;
        for k in live(&p) {
            let e = p.storage + k * p.stride;
            let Some(b) = read(e, 0x90) else { continue };
            if read_u64(u64_at(&b, 0x20) as usize + 0x60).unwrap_or(0) != key {
                continue;
            }
            let at = entity_place(&b);
            let mut h = [0u64; 2];
            let handle: extern "win64" fn(usize, *mut u64, i32) = std::mem::transmute(image + ENTITY_HANDLE);
            handle(e, h.as_mut_ptr(), 2);
            let ours = s.props.iter().any(|q| q.entity == h);
            tracing::info!("gym near {model}: one at ({:.2} {:.2} {:.2}) handle {h:x?}, ours {ours}, {:.1} m away", at[0], at[1], at[2], dist(at, pos));
            if !ours && best.is_none_or(|bb| dist(at, pos) < dist(bb.0, pos)) {
                best = Some((at, h));
            }
        }
        let Some((at, h)) = best else {
            tracing::info!("gym near {model}: none that is not ours");
            return;
        };
        let (dx, dy) = (pos[0] - at[0], pos[1] - at[1]);
        let l = (dx * dx + dy * dy).sqrt().max(0.01);
        let to = [at[0] + dx / l * d, at[1] + dy / l * d, at[2] + 1.0];
        let heading = (-(at[0] - to[0])).atan2(at[1] - to[1]).to_degrees().rem_euclid(360.0);
        put(image, me, [to[0], to[1], to[2], heading]);
        crate::shophud::note_jump();
        let interior = call(image + GET_INTERIOR_FROM_ENTITY, &[h[0], h[1]])[0] as u32;
        tracing::info!("gym near {model}: the player put at ({:.2} {:.2} {:.2}) facing the one at ({:.2} {:.2} {:.2}) (interior {interior:#x})", to[0], to[1], to[2], at[0], at[1], at[2]);
    }
}

/// LARP_GYM_PROBE's step for one model (see there).
///
/// # Safety
/// As `call`, on the rooms' maker thread.
unsafe fn gym_probe(image: usize, me: [u64; 2], s: &Rooms, pos: [f32; 3], model: &str) {
    let key = mm3(model);
    let Some(p) = s.props.iter().filter(|p| p.model == key && p.entity != [0; 2]).min_by(|a, b| dist(a.at, pos).total_cmp(&dist(b.at, pos))) else {
        tracing::info!("gym probe {model}: no made prop of that model");
        return;
    };
    let e = p.entity;
    // SAFETY: by contract, throughout; out blocks are ours and large.
    unsafe {
        let o = unplace(&call(image + GET_ENTITY_COORDS, &[e[0], e[1], 1]));
        let interior = call(image + GET_INTERIOR_FROM_ENTITY, &[e[0], e[1]])[0] as u32;
        // (GET_ENTITY_HEADING reads 0 for objects, runs 174-175: the table's.)
        let h = p.heading.to_radians();
        let fw = [-h.sin(), h.cos()];
        let anchor = [o[0] + 0.28 * fw[0], o[1] + 0.28 * fw[1], o[2]];
        let lo = place([anchor[0] - 2.0, anchor[1] - 2.0, anchor[2] - 2.0]);
        let hi = place([anchor[0] + 2.0, anchor[1] + 2.0, anchor[2] + 2.0]);
        let nav_box = call(image + IS_NAVMESH_LOADED_IN_AREA, &[lo[0], lo[1], hi[0], hi[1]])[0] & 0xff;
        let a = place(anchor);
        let nav_me = call(image + IS_NAVMESH_LOADED_IN_AREA, &[a[0], a[1], me[0], me[1]])[0] & 0xff;
        let mut out = [0u64; 4];
        let safe = call(image + GET_SAFE_COORD_FOR_PED, &[a[0], a[1], 1, out.as_mut_ptr() as u64, 0])[0] & 0xff;
        let sp = unplace(&out[..2]);
        tracing::info!("gym probe {model}: prop {:#x} at ({:.2} {:.2} {:.2}) (asked {:.2} {:.2} {:.2}, heading {:.0}, nosnap {}), interior {interior:#x}; anchor ({:.2} {:.2} {:.2}); navmesh loaded: corners {nav_box}, anchor+player {nav_me}; safe coord {safe} at ({:.2} {:.2} {:.2})", p.model, o[0], o[1], o[2], p.at[0], p.at[1], p.at[2], p.heading, p.nosnap, anchor[0], anchor[1], anchor[2], sp[0], sp[1], sp[2]);
        let mut arr = [0u64; 32];
        let n = call(image + SCEN_ARRAY_FROM_ENTITY, &[e[0], e[1], arr.as_mut_ptr() as u64])[0] as i64;
        let bytes: Vec<u8> = arr[..16].iter().flat_map(|x| x.to_le_bytes()).collect();
        tracing::info!("gym probe {model}: scenario point array: {n}; out {}", hex(&bytes));
        for (i, &c) in arr[..4].iter().enumerate() {
            if c > 0x1_0000 && c >> 47 == 0 {
                if let Some(b) = read(c as usize, 0x80) {
                    tracing::info!("gym probe {model}: out cell {i} -> {c:#x}: {}", hex(&b));
                }
            }
        }
        // Points as 2-cell handles: in the out block as pairs, and at the
        // block the first cell points to.
        let mut cands: Vec<[u64; 2]> = (0..8).map(|i| [arr[2 * i], arr[2 * i + 1]]).collect();
        if let Some(b) = (arr[0] > 0x1_0000 && arr[0] >> 47 == 0).then(|| read(arr[0] as usize, 0x80)).flatten() {
            cands.extend((0..8).map(|i| [u64_at(&b, i * 16), u64_at(&b, i * 16 + 8)]));
        }
        for pt in cands.into_iter().filter(|pt| pt[0] != 0 || pt[1] != 0).take(12) {
            let exists = call(image + DOES_SCENARIO_POINT_EXIST, &[pt[0], pt[1]])[0] & 0xff;
            if exists == 0 {
                continue;
            }
            let c = call(image + Addr(0x446_1e80), &[pt[0], pt[1], 0]);
            let at = unplace(&c[..2]);
            let ph = f32::from_bits(call(image + Addr(0x445_efb0), &[pt[0], pt[1], 0])[0] as u32);
            let ty = call(image + Addr(0x445_f260), &[pt[0], pt[1]])[0] as u32;
            let pe = call(image + Addr(0x445_f020), &[pt[0], pt[1]]);
            tracing::info!("gym probe {model}: point [{:x}, {:x}] type {ty:#010x} at ({:.2} {:.2} {:.2}) heading {ph:.1}, entity [{:x}, {:x}] (the prop: {})", pt[0], pt[1], at[0], at[1], at[2], pe[0], pe[1], [pe[0], pe[1]] == e);
        }
        // The points within 3 m of the anchor, as the bed probes read them.
        let mut buf = [0u64; 64];
        let k = call(image + SCENARIO_POINTS_IN_AREA, &[a[0], a[1], u64::from(3.0f32.to_bits()), buf.as_mut_ptr() as u64])[0] as i64;
        tracing::info!("gym probe {model}: {k} scenario points within 3 m of the anchor; array {}", hex(&buf[..8].iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>()));
    }
}

fn handle_model(image: usize, h: [u64; 2]) -> u64 {
    if h[0] == 0 || h[1] >> 48 != 0x2 {
        return 0;
    }
    // SAFETY: two entity natives of this build on the calling script thread.
    unsafe {
        if call(image + DOES_ENTITY_EXIST, &[h[0], h[1]])[0] & 0xff == 0 {
            return 0;
        }
        call(image + GET_ENTITY_MODEL, &[h[0], h[1]])[0]
    }
}

fn trace(slot: usize, context: *mut Context) {
    let original = TRACE_ORIGINAL[slot].load(Ordering::Acquire);
    // SAFETY: the handler as it was (the detour's trampoline).
    let handler: extern "win64" fn(*mut Context) = unsafe { std::mem::transmute(original) };
    let world = larp_hle::settings::shop::world_ms().unwrap_or(0);
    let open = WORLD.load(Ordering::Relaxed) && !OURS.load(Ordering::Relaxed) && world >= TRACE_WINDOW[0].load(Ordering::Relaxed) && world <= TRACE_WINDOW[1].load(Ordering::Relaxed);
    if !open || TRACE_SEEN[slot].load(Ordering::Relaxed) >= 80 {
        handler(context);
        return;
    }
    let seen = TRACE_SEEN[slot].fetch_add(1, Ordering::Relaxed);
    let rva = TRACE_AT[slot].load(Ordering::Relaxed);
    let name = TRACE_NAMES.iter().find(|x| x.0 == rva).map_or("native", |x| x.1);
    let image = IMAGE.load(Ordering::Relaxed);
    // SAFETY: the context a native handler is given; argc cells.
    let cells: Vec<u64> = unsafe {
        let n = ((*context).argc.max(0) as usize).min(12);
        std::slice::from_raw_parts((*context).args, n).to_vec()
    };
    handler(context);
    // SAFETY: the handler's result cell, when it has one.
    let result = unsafe { if (*context).results.is_null() { 0 } else { *(*context).results } };
    let chain = program_chain(image);
    // The calling thread's script name hash and id (GtaThread +0x2b8, +0x348;
    // VISE re-deep zones-pathfind-scripts 3.3).
    let (script, tid) = script_block(image).and_then(|b| read_u64(b + 0x1478)).and_then(|c| read_u64(c as usize + 8)).and_then(|t| read(t as usize + 0x2b8, 0x94)).map_or((0, 0), |b| (u32_at(&b, 0), u32_at(&b, 0x90)));
    let models: Vec<String> = (0..cells.len().saturating_sub(1)).filter_map(|i| {
        let m = handle_model(image, [cells[i], cells[i + 1]]);
        (m != 0).then(|| format!("cells {i}-{}: model {m:#018x}", i + 1))
    }).collect();
    let block = cells.iter().find(|&&c| c > 0x1_0000_0000 && c >> 47 == 0 && c >> 48 != 0x2).and_then(|&p| read(p as usize, 0x48)).map(|b| hex(&b)).unwrap_or_default();
    tracing::info!("rooms trace: {name} (title+{rva:#x}) #{seen} at world {world} by script {script:08x} thread {tid}, programs {chain:08x?}: cells {cells:x?}; {models:?}; block {block}; returned {result:#x}");
}

macro_rules! trace_hooks {
    ($($n:ident = $k:expr),*) => {
        $(extern "win64" fn $n(c: *mut Context) { trace($k, c) })*
        const TRACE_HOOKS: [extern "win64" fn(*mut Context); 12] = [$($n),*];
    };
}
trace_hooks!(t0 = 0, t1 = 1, t2 = 2, t3 = 3, t4 = 4, t5 = 5, t6 = 6, t7 = 7, t8 = 8, t9 = 9, t10 = 10, t11 = 11);

// ---------------------------------------------------------------------------
// The game's exercises at the mod's gym pieces (on by default since runs
// 834-835; `LARP_GYM_PIN=0` turns it off). Runs 832 and 833 (the script tracer, the penthouse's
// map treadmill against the ship's mod-made one): the gym script calls
// PIN_CLOSEST_MAP_ENTITY (model, place, flags) -> a pin id in both, then
// IS_MAP_ENTITY_PINNED(pin): 1 at the penthouse, 0 on the ship (no map
// entity of that model there), and only with 1 does it go on to
// _GET_PINNED_MAP_ENTITY(pin) -> the piece, DOES_ENTITY_EXIST and the
// exercise. Here a pin the game could not fill is answered with the mod's
// own piece of that model within 3 m of the asked place: pinned 1, and the
// piece's handle.

const PIN_CLOSEST_MAP_ENTITY: Addr = Addr(0x3c0_fa70);
const IS_MAP_ENTITY_PINNED: Addr = Addr(0x3c0_ed20);
const GET_PINNED_MAP_ENTITY: Addr = Addr(0x3c0_c030);
static PIN_ORIGINAL: [AtomicUsize; 3] = [const { AtomicUsize::new(0) }; 3];
/// The mod's gym pieces a pin may be answered with (run 834: the treadmill;
/// 835: the 35 lb bell and the bench, whose pin names the bench).
const GYM_PIECES: [&str; 4] = ["prop_am_weight_bell_01b", "prop_am_weight_bell_01d", "prop_am_gym_treadmill_01a", "prop_am_weight_bench_01a"];

fn gym_piece(model: u64) -> bool {
    static MODELS: std::sync::OnceLock<[u64; 4]> = std::sync::OnceLock::new();
    MODELS.get_or_init(|| GYM_PIECES.map(mm3)).contains(&model)
}

// Only advertise a mod-created exercise if all three operations are available.
// A partial install must never tell the gym script that a handle is ready.
static GYM_READY: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

fn gym_ready() -> bool {
    GYM_READY.get() == Some(&true)
}

pub(crate) fn gym_unavailable(group: &str) -> bool {
    matches!(group, "workout:kettlebell" | "workout:kettlebell2" | "workout:treadmill" | "workout:bench" | "ship:gym")
        && !gym_ready()
}

// Both loaders call shop::install. The DLL does not run the room diagnostics.
pub(crate) fn install_gym(image: usize) {
    let ready = GYM_READY.get_or_init(|| {
        if switch("LARP_GYM_PIN").as_deref() == Some("0") {
            return false;
        }
        let hooks: [(Addr, extern "win64" fn(*mut Context), &str); 3] = [
            (PIN_CLOSEST_MAP_ENTITY, pin_closest, "PIN_CLOSEST_MAP_ENTITY"),
            (IS_MAP_ENTITY_PINNED, pin_is_pinned, "IS_MAP_ENTITY_PINNED"),
            (GET_PINNED_MAP_ENTITY, pin_get, "_GET_PINNED_MAP_ENTITY"),
        ];
        if hooks.iter().any(|(key, _, _)| image + *key == 0) {
            return false;
        }
        for (slot, (rva, hook, name)) in hooks.iter().enumerate() {
            let at = image + *rva;
            // SAFETY: resolved native with its original ABI. The loader
            // verifies that the displaced code can be moved.
            match unsafe { larp_loader::detour_found(at, at + 0x30, *hook as *const () as usize, &PIN_ORIGINAL[slot]) } {
                Ok(()) => tracing::info!("gym pin: {name} (title+{:#x}) answered for our pieces", rva.0),
                Err(e) => {
                    tracing::warn!("gym pin: {name} at title+{:#x} not detoured: {e}", rva.0);
                    return false;
                }
            }
        }
        true
    });
    if !ready {
        tracing::warn!("gym pin: unavailable, skipping added exercise equipment for this session");
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct GymPiece {
    model: u64,
    at: [f32; 3],
    entity: [u64; 2],
}

struct GymPin {
    id: u32,
    piece: GymPiece,
    offered: bool,
    expires: u64,
}

#[derive(Default)]
struct Gym {
    player: [u64; 2],
    made: Vec<GymPiece>,
    pending: Vec<GymPin>,
    active: Option<GymPiece>,
    started: u64,
    saw_lift: bool,
}

static GYM: std::sync::LazyLock<Mutex<Gym>> = std::sync::LazyLock::new(Default::default);

fn gym_now() -> u64 {
    STARTED.get_or_init(Instant::now).elapsed().as_millis() as u64
}

impl Gym {
    // In the small homes a door can be inside the 2.5 m safety radius.
    // Only release our movement guard after the native lift controls have
    // given way to the normal interaction prompt. A blank frame during
    // the animation, including the put-down, is not an end signal.
    fn controls(&mut self, kind: u64) {
        let Some(piece) = self.active else { return };
        if self.saw_lift && kind == 1 {
            self.active = None;
            tracing::info!("gym handoff: normal interactions restored");
        } else if kind == 3 && gymmotion::is_lift(piece.model) {
            self.saw_lift = true;
        }
    }

    fn refresh(&mut self, player: [u64; 2], at: [f32; 3], made: Vec<GymPiece>, now: u64) {
        if player != self.player {
            self.pending.clear();
            self.active = None;
        }
        self.player = player;
        self.pending.retain(|p| now < p.expires && made.contains(&p.piece));
        // End a cancelled or finished set permanently on walking away.
        // Re-entering the corner cannot reactivate an earlier exercise.
        self.active = self.active.filter(|p| made.contains(p)
            && (at[0] - p.at[0]).hypot(at[1] - p.at[1]) < 2.5
            && (at[2] - p.at[2]).abs() < 3.);
        self.made = made;
    }

    fn request(&mut self, id: u32, model: u64, at: [f32; 3], now: u64) {
        // The game reuses small integer ids, including for unrelated props.
        self.pending.retain(|p| p.id != id && now < p.expires);
        if id == u32::MAX { return; }
        if let Some(&piece) = self.made.iter().filter(|p| p.model == model && dist(p.at, at) < 3.)
            .min_by(|a, b| dist(a.at, at).total_cmp(&dist(b.at, at))) {
            if self.pending.len() >= 32 { self.pending.remove(0); }
            self.pending.push(GymPin { id, piece, offered: false, expires: now + 5000 });
        }
    }

    fn offer(&mut self, id: u32, native: bool, now: u64) -> bool {
        self.pending.retain(|p| now < p.expires && !(p.id == id && native));
        let Some(p) = self.pending.iter_mut().find(|p| p.id == id) else { return false };
        p.offered = true;
        true
    }

    fn take(&mut self, id: u32, native: [u64; 2], now: u64) -> Option<[u64; 2]> {
        let i = self.pending.iter().position(|p| p.id == id)?;
        let p = self.pending.swap_remove(i);
        if native != [0; 2] || !p.offered || now >= p.expires { return None; }
        // A pin check alone is not a workout. Run 835 also shows the game
        // unpins immediately after this handoff, before the first swing.
        self.saw_lift = false;
        self.started = now;
        self.active = Some(p.piece);
        tracing::info!("gym handoff: model {:#018x} at {:.2?}", p.piece.model, p.piece.at);
        Some(p.piece.entity)
    }
}

/// Keep the room in place while exercising (run 836). Only the game owns
/// the exercise, its controls and the normal cancel action.
pub(crate) fn gym_set_live() -> Option<&'static str> {
    let used = GYM.lock().unwrap_or_else(|e| e.into_inner()).active?;
    Some(if used.model == mm3("prop_am_gym_treadmill_01a") {
        "Get off the treadmill first (hold B)."
    } else if used.model == mm3("prop_am_weight_bench_01a") {
        "Get up first (hold B)."
    } else {
        "Put the weight down first (hold B)."
    })
}

extern "win64" fn pin_closest(c: *mut Context) {
    // SAFETY: the original handler (the detour's trampoline) and its context.
    unsafe {
        let original: extern "win64" fn(*mut Context) = std::mem::transmute(PIN_ORIGINAL[0].load(Ordering::Acquire));
        let args = (gym_ready() && !(*c).args.is_null() && (*c).argc >= 3).then(|| {
            let cells = std::slice::from_raw_parts((*c).args, 3);
            (cells[0], unplace(&cells[1..3]))
        });
        original(c);
        if let Some((model, at)) = args && !(*c).results.is_null() {
            GYM.lock().unwrap_or_else(|e| e.into_inner()).request(*(*c).results as u32, model, at, gym_now());
        }
    }
}

extern "win64" fn pin_is_pinned(c: *mut Context) {
    // SAFETY: as pin_closest. A pin id occupies the low 32 bits of a cell.
    unsafe {
        let original: extern "win64" fn(*mut Context) = std::mem::transmute(PIN_ORIGINAL[1].load(Ordering::Acquire));
        let id = if (*c).args.is_null() || (*c).argc < 1 { u32::MAX } else { *(*c).args as u32 };
        original(c);
        if !gym_ready() || (*c).results.is_null() { return; }
        let native = *(*c).results & 0xff != 0;
        if GYM.lock().unwrap_or_else(|e| e.into_inner()).offer(id, native, gym_now()) {
            *(*c).results = 1;
        }
    }
}

extern "win64" fn pin_get(c: *mut Context) {
    // SAFETY: as pin_closest. An entity result is two cells.
    unsafe {
        let original: extern "win64" fn(*mut Context) = std::mem::transmute(PIN_ORIGINAL[2].load(Ordering::Acquire));
        let id = if (*c).args.is_null() || (*c).argc < 1 { u32::MAX } else { *(*c).args as u32 };
        original(c);
        if !gym_ready() || (*c).results.is_null() { return; }
        let r = std::slice::from_raw_parts_mut((*c).results, 2);
        let piece = GYM.lock().unwrap_or_else(|e| e.into_inner()).take(id, [r[0], r[1]], gym_now());
        if let Some(e) = piece {
            r.copy_from_slice(&e);
            gymmotion::wake();
            tracing::info!("gym pin: pin {id} answered with our piece {e:x?}");
        }
    }
}

// ---------------------------------------------------------------------------
// The script tracer (`LARP_SCRIPT_TRACE=<script hash hex>,...@<from s>-<to s>`,
// world seconds): every native the chosen scripts call in that window, with
// its handler, cells in, result cells and the cells after the call. The
// interpreter's native call site (title+0x3de7503: lea rcx,[rsp+0xa8];
// vzeroupper; call r15; VISE's tracer, design\VISE-UPDATE-2026-12-12.md 9)
// gets a call to a stub of ours in place of "vzeroupper; call r15"; the
// stub calls `script_native(context, handler)`, which calls the handler.
// Each handler is logged in full its first SCRIPT_TRACE_EACH times, then
// counted; the counts at the window's end. A test switch only: the hot path
// outside the window is one atomic load.

const SCRIPT_CALL_SITE: Addr = Addr(0x3de_7503 + 8);
const SCRIPT_CALL_OLD: [u8; 6] = [0xC5, 0xF8, 0x77, 0x41, 0xFF, 0xD7];
const SCRIPT_TRACE_EACH: u32 = 40;
static SCRIPT_TRACE_ON: AtomicBool = AtomicBool::new(false);
static SCRIPT_TRACE_DONE: AtomicBool = AtomicBool::new(false);
static SCRIPT_TRACE_FROM: AtomicU64 = AtomicU64::new(u64::MAX);
static SCRIPT_TRACE_TO: AtomicU64 = AtomicU64::new(0);
/// The chosen scripts' name hashes (up to 4; 0 unused).
static SCRIPT_TRACE_WHO: [AtomicU32; 4] = [const { AtomicU32::new(0) }; 4];

struct ScriptTrace {
    seen: std::collections::HashMap<(u32, usize), u32>,
    n: u64,
}

static SCRIPT_TRACE: Mutex<Option<ScriptTrace>> = Mutex::new(None);

thread_local! {
    /// The TLS slot of this OS thread's script block (script_block), once
    /// found: usize::MAX none, usize::MAX - 1 not looked yet.
    static SCRIPT_SLOT: std::cell::Cell<usize> = const { std::cell::Cell::new(usize::MAX - 1) };
}

/// The calling script thread's name hash, by raw reads through this OS
/// thread's script block slot (found once by the checked reads).
fn script_hash_fast(image: usize) -> u32 {
    let slot = SCRIPT_SLOT.with(|c| {
        if c.get() == usize::MAX - 1 {
            #[cfg(target_os = "linux")]
            if !larp_loader::win::title_thread() {
                return usize::MAX;
            }
            let t: usize;
            // SAFETY: the thread's own TLS array pointer.
            unsafe { std::arch::asm!("mov {}, gs:[0x58]", out(reg) t, options(nostack, readonly, preserves_flags)) };
            let found = script_block(image).and_then(|b| read(t, 64 * 8).and_then(|slots| (0..64).find(|&i| u64_at(&slots, i * 8) as usize == b)));
            c.set(found.unwrap_or(usize::MAX));
        }
        c.get()
    });
    if slot >= 64 {
        return 0;
    }
    // SAFETY: the slot was checked once (its block's +0x1478 a script
    // thread); each step is read through `read` when a pointer looks odd.
    unsafe {
        let t: usize;
        std::arch::asm!("mov {}, gs:[0x58]", out(reg) t, options(nostack, readonly, preserves_flags));
        let block = *((t + slot * 8) as *const usize);
        if block < 0x1_0000 {
            return 0;
        }
        let c = *((block + 0x1478) as *const usize);
        if c < 0x1_0000 || c >> 47 != 0 {
            return 0;
        }
        let th = *((c + 8) as *const usize);
        if th < 0x1_0000 || th >> 47 != 0 {
            return 0;
        }
        *((th + 0x2b8) as *const u32)
    }
}

extern "win64" fn script_native(context: *mut Context, handler: usize) {
    // SAFETY: the interpreter's handler for this call, as it was to be called.
    let call: extern "win64" fn(*mut Context) = unsafe { std::mem::transmute(handler) };
    if !SCRIPT_TRACE_ON.load(Ordering::Relaxed) {
        call(context);
        // SAFETY: on this game's script, after the original native.
        unsafe { ship_poll(handler) };
        return;
    }
    let world = larp_hle::settings::shop::world_ms().unwrap_or(0);
    let image = IMAGE.load(Ordering::Relaxed);
    let (from, to) = (SCRIPT_TRACE_FROM.load(Ordering::Relaxed), SCRIPT_TRACE_TO.load(Ordering::Relaxed));
    if world < from {
        call(context);
        return;
    }
    if world > to {
        call(context);
        if !SCRIPT_TRACE_DONE.swap(true, Ordering::Relaxed) {
            SCRIPT_TRACE_ON.store(false, Ordering::Relaxed);
            if let Some(t) = SCRIPT_TRACE.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
                let mut v: Vec<_> = t.seen.iter().collect();
                v.sort_by(|a, b| b.1.cmp(a.1));
                tracing::info!("script trace: done, {} calls; per script and handler: {}", t.n, v.iter().take(80).map(|((sc, h), n)| format!("{sc:08x} title+{:#x} x{n}", h.wrapping_sub(image))).collect::<Vec<_>>().join(", "));
            }
        }
        return;
    }
    let script = script_hash_fast(image);
    if script == 0 || !SCRIPT_TRACE_WHO.iter().any(|w| w.load(Ordering::Relaxed) == script) {
        call(context);
        return;
    }
    // SAFETY: the context a native handler is given; argc cells.
    let before: Vec<u64> = unsafe {
        let n = ((*context).argc.max(0) as usize).min(16);
        if (*context).args.is_null() { Vec::new() } else { std::slice::from_raw_parts((*context).args, n).to_vec() }
    };
    call(context);
    // SAFETY: the same cells after, and up to three result cells.
    let (after, results): (Vec<u64>, Vec<u64>) = unsafe {
        let n = before.len();
        let a = if (*context).args.is_null() { Vec::new() } else { std::slice::from_raw_parts((*context).args, n).to_vec() };
        let r = if (*context).results.is_null() { Vec::new() } else { std::slice::from_raw_parts((*context).results, 3).to_vec() };
        (a, r)
    };
    let count = {
        let mut g = SCRIPT_TRACE.lock().unwrap_or_else(|e| e.into_inner());
        let Some(t) = g.as_mut() else { return };
        t.n += 1;
        let e = t.seen.entry((script, handler)).or_insert(0);
        *e += 1;
        *e
    };
    if count > SCRIPT_TRACE_EACH {
        return;
    }
    let changed: Vec<String> = before.iter().zip(&after).enumerate().filter(|(_, (b, a))| b != a).map(|(i, (_, a))| format!("{i}={a:x}")).collect();
    let block = before.iter().find(|&&c| c > 0x1_0000_0000 && c >> 47 == 0 && c >> 48 != 0x2).and_then(|&p| read(p as usize, 0x30)).map(|b| hex(&b)).unwrap_or_default();
    tracing::info!("script trace {script:08x} w{world} title+{:#x} #{count}: cells {before:x?} -> results {results:x?}; cells changed [{}]{}", handler.wrapping_sub(image), changed.join(" "), if block.is_empty() { String::new() } else { format!("; at the first pointer {block}") });
}

/// The stub put at the interpreter's native call site: vzeroupper; mov rdx,
/// r15; sub rsp, 0x28; mov rax, script_native; call rax; add rsp, 0x28; ret.
fn script_stub(callback: usize) -> Vec<u8> {
    let mut v = vec![0xC5, 0xF8, 0x77, 0x4C, 0x89, 0xFA, 0x48, 0x83, 0xEC, 0x28, 0x48, 0xB8];
    v.extend_from_slice(&(callback as u64).to_le_bytes());
    v.extend_from_slice(&[0xFF, 0xD0, 0x48, 0x83, 0xC4, 0x28, 0xC3]);
    v
}

/// The voyages' stub on Linux: vzeroupper; sub rsp, 0x28; call r15;
/// mov rcx, r15; mov rax, script_polled; call rax; add rsp, 0x28; ret.
/// The stub lies beside the title's code and calls the native itself: a call
/// from this library would not count as the title's own (larp_loader::pengvin::Gate),
/// and the shop's work would never run.
#[cfg(target_os = "linux")]
fn poll_stub(callback: usize) -> Vec<u8> {
    let mut v = vec![0xC5, 0xF8, 0x77, 0x48, 0x83, 0xEC, 0x28, 0x41, 0xFF, 0xD7, 0x4C, 0x89, 0xF9, 0x48, 0xB8];
    v.extend_from_slice(&(callback as u64).to_le_bytes());
    v.extend_from_slice(&[0xFF, 0xD0, 0x48, 0x83, 0xC4, 0x28, 0xC3]);
    v
}

#[cfg(target_os = "linux")]
extern "win64" fn script_polled(handler: usize) {
    // SAFETY: on this game's script, after the original native.
    unsafe { ship_poll(handler) };
}

thread_local! {
    static IN_SCRIPT_DISPATCH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(crate) struct ScriptDispatchGuard(bool);

impl Drop for ScriptDispatchGuard {
    fn drop(&mut self) {
        IN_SCRIPT_DISPATCH.with(|c| c.set(self.0));
    }
}

/// Marks the current call as dispatched directly from the title's script interpreter
/// (`SCRIPT_CALL_SITE`), so `player_ped_id_from` recognizes it as a title call even though
/// the return address sits inside `phone_event` in this shared library.
pub(crate) fn enter_script_dispatch() -> ScriptDispatchGuard {
    let prev = IN_SCRIPT_DISPATCH.with(|c| c.replace(true));
    ScriptDispatchGuard(prev)
}

/// Consumes the script-dispatch marker so nested mod calls do not inherit it.
pub(crate) fn take_script_dispatch() -> bool {
    IN_SCRIPT_DISPATCH.with(|c| c.replace(false))
}

/// One interpreter observer shared by the VISE phone and deck motion.
/// Never replace an active script tracer or a different game build.
///
/// # Safety
/// During DLL startup. The callback has script_native's ABI and forwards
/// each call exactly once on the calling script thread.
pub(crate) unsafe fn observe_scripts(image: usize, callback: usize) -> Result<(), String> {
    // SAFETY: by contract.
    unsafe { observe_with(image, &script_stub(callback)) }
}

/// # Safety
/// As observe_scripts; `stub` calls the native in r15 once.
unsafe fn observe_with(image: usize, stub: &[u8]) -> Result<(), String> {
    let site = image + SCRIPT_CALL_SITE;
    if !crate::modaddr::resolving() || site == 0 || site != image + SCRIPT_CALL_SITE.0 {
        return Err("unknown game build".into());
    }
    if read(site - 8, 8).as_deref() != Some(&[0x48, 0x8d, 0x8c, 0x24, 0xa8, 0, 0, 0]) {
        return Err("unexpected script dispatch".into());
    }
    // SAFETY: same adapter and call convention as the script observer.
    unsafe { larp_loader::call_stub(site, &SCRIPT_CALL_OLD, stub) }.map_err(|e| e.to_string())?;
    let _ = SHIP_READS.set(ShipReads {
        image,
        regular: stretch::movement_reads(image),
        stops: stretch::stop_reads(image),
        voyage: stretch::voyage_reads(image),
    });
    Ok(())
}

// The shared phone path already owns this observer when VISE is present.
// Otherwise use the existing script callback, only on a supported build.
pub(crate) fn observe_voyages(image: usize) {
    if SCRIPT_TRACE_ON.load(Ordering::Relaxed) || switch("LARP_SCRIPT_TRACE").is_some() { return; }
    // SAFETY: called during the shop's startup, before scripts run.
    #[cfg(target_os = "linux")]
    let placed = unsafe { observe_with(image, &poll_stub(script_polled as *const () as usize)) };
    #[cfg(not(target_os = "linux"))]
    let placed = unsafe { observe_scripts(image, script_native as *const () as usize) };
    match placed {
        Ok(()) => tracing::info!("cruise: extra script updates available"),
        Err(e) => tracing::info!("cruise: using ordinary script updates ({e})"),
    }
}

/// Places the watch (`LARP_ROOMS_WATCH=1`). Call before the title runs.
pub(crate) fn install(image: usize) {
    IMAGE.store(image, Ordering::Relaxed);
    if let Some((list, window)) = switch("LARP_SCRIPT_TRACE").and_then(|v| v.split_once('@').map(|(a, b)| (a.to_owned(), b.to_owned()))) {
        let scripts: Vec<u32> = list.split(',').filter_map(|x| u32::from_str_radix(x.trim().trim_start_matches("0x"), 16).ok()).collect();
        let (from, to) = window.split_once('-').map_or((0, 0), |(a, b)| ((a.trim().parse::<f64>().unwrap_or(0.0) * 1000.0) as u64, (b.trim().parse::<f64>().unwrap_or(0.0) * 1000.0) as u64));
        *SCRIPT_TRACE.lock().unwrap_or_else(|e| e.into_inner()) = Some(ScriptTrace { seen: std::collections::HashMap::new(), n: 0 });
        for (i, sc) in scripts.iter().take(4).enumerate() {
            SCRIPT_TRACE_WHO[i].store(*sc, Ordering::Relaxed);
        }
        SCRIPT_TRACE_FROM.store(from, Ordering::Relaxed);
        SCRIPT_TRACE_TO.store(to, Ordering::Relaxed);
        // SAFETY: the interpreter's call site in this image, its six bytes
        // checked by call_stub; the stub does what they did (vzeroupper and
        // the call of r15, through script_native) and keeps every register
        // the title needs after a call; no title code runs yet.
        match unsafe { larp_loader::call_stub(image + SCRIPT_CALL_SITE, &SCRIPT_CALL_OLD, &script_stub(script_native as *const () as usize)) } {
            Ok(()) => {
                SCRIPT_TRACE_ON.store(true, Ordering::Relaxed);
                tracing::info!("script trace: on for {scripts:08x?} from {} s to {} s (the interpreter's call site title+{:#x})", from / 1000, to / 1000, SCRIPT_CALL_SITE.0);
            }
            Err(e) => tracing::warn!("script trace: the call site title+{:#x} not patched: {e}", SCRIPT_CALL_SITE.0),
        }
    }
    // (Keys: build 1794606036's RVAs, as LARP_ROOMS_TRACE names them.)
    let mut list: Vec<Addr> = switch("LARP_ROOMS_TRACE").map(|v| v.split(',').filter_map(|x| hexnum(x).map(|n| Addr(n as usize))).collect()).unwrap_or_default();
    if switch("LARP_ROOMS_WATCH_ITEMS").as_deref() == Some("1") {
        list.extend(ITEM_NATIVES.iter().filter(|r| !list.contains(r)).copied().collect::<Vec<_>>());
    }
    if let Some((a, b)) = switch("LARP_ROOMS_TRACE_AT").and_then(|v| v.split_once('-').map(|(a, b)| (a.trim().parse::<f64>().ok(), b.trim().parse::<f64>().ok()))) {
        TRACE_WINDOW[0].store(a.map_or(0, |a| (a * 1000.0) as u64), Ordering::Relaxed);
        TRACE_WINDOW[1].store(b.map_or(u64::MAX, |b| (b * 1000.0) as u64), Ordering::Relaxed);
    }
    for (slot, rva) in list.into_iter().take(12).enumerate() {
        let at = image + rva;
        TRACE_AT[slot].store(rva.0, Ordering::Relaxed);
        let name = TRACE_NAMES.iter().find(|x| x.0 == rva.0).map_or("native", |x| x.1);
        // SAFETY: as for the object watch below: a native handler of this
        // image, displaced bytes decoded and checked, no title code runs yet.
        match unsafe { larp_loader::detour_found(at, at + 0x30, TRACE_HOOKS[slot] as *const () as usize, &TRACE_ORIGINAL[slot]) } {
            Ok(()) => tracing::info!("rooms trace: {name} (title+{rva:#x}) watched"),
            Err(e) => tracing::warn!("rooms trace: {name} at title+{rva:#x} not detoured: {e}"),
        }
    }
    if switch("LARP_ROOMS_WATCH").as_deref() != Some("1") {
        return;
    }
    let hooks: [extern "win64" fn(*mut Context); 4] = [watch0, watch1, watch2, watch3];
    // The two object creators only (the ped and model ones are called all
    // through loading).
    for (slot, (rva, name, _)) in WATCHED.iter().enumerate().take(2) {
        let at = image + *rva;
        // SAFETY: a native handler of this exact image; the displaced bytes
        // are found by decoding and refused if they hold or are the target
        // of a branch; the hook has the handler's signature; no title code
        // runs yet.
        match unsafe { larp_loader::detour_found(at, at + 0x30, hooks[slot] as *const () as usize, &WATCH_ORIGINAL[slot]) } {
            Ok(()) => tracing::info!("rooms watch: {name} (title+{rva:#x}) watched"),
            Err(e) => tracing::warn!("rooms watch: {name} at title+{rva:#x} not detoured: {e}"),
        }
    }
}

// ---------------------------------------------------------------------------
// Pools and the entities in them.

/// A pool owner block: +0 storage, +8 stride, +0xc capacity, +0x28 flags
/// (u32 per slot), +0x30 mask (a slot is live when flags & mask == mask).
#[derive(Clone, Copy)]
struct Pool {
    rva: usize,
    storage: usize,
    stride: usize,
    capacity: usize,
    flags: usize,
    mask: u32,
}


fn pool_from(rva: usize, owner: usize) -> Option<Pool> {
    let h = read(owner, 0x38)?;
    let p = Pool { rva, storage: u64_at(&h, 0) as usize, stride: u32_at(&h, 8) as usize, capacity: u32_at(&h, 0xc) as usize, flags: u64_at(&h, 0x28) as usize, mask: u32_at(&h, 0x30) };
    (p.storage > 0x1_0000 && p.storage >> 47 == 0 && (0x20..=0x4000).contains(&p.stride) && (4..=400_000).contains(&p.capacity) && p.flags > 0x1_0000 && p.mask != 0 && p.mask & p.mask.wrapping_add(1) == 0)
        .then_some(p)
}

fn live(p: &Pool) -> Vec<usize> {
    let Some(f) = read(p.flags, p.capacity * 4) else { return Vec::new() };
    (0..p.capacity).filter(|&i| u32_at(&f, i * 4) & p.mask == p.mask).collect()
}

/// The pools found by the census (rva of the owner pointer).
static POOLS: Mutex<Vec<Pool>> = Mutex::new(Vec::new());

/// Owner pointers near the known ones (ped title+0xabb6918, vehicle
/// +0xabbe8c8, blip +0x7bc6828, interior +0x9e576c8).
fn census(image: usize) {
    let Some(ped) = read_u64(image + PED_POOL) else { return };
    let (lo, hi) = (ped.saturating_sub(0x40_0000_0000), ped + 0x40_0000_0000);
    let mut found = Vec::new();
    let mut seen = std::collections::HashSet::new();
    // The whole .data section of the image loaded (build 1794606036's three
    // ranges 0x7b00000.., 0x9e00000.., 0xa900000.. lie in it).
    for (start, end) in crate::modaddr::data_ranges(image) {
        let mut at = start;
        while at < end {
            let len = (end - at).min(0x10_0000);
            if let Some(b) = read(image + at, len) {
                for k in 0..len / 8 {
                    let v = u64_at(&b, k * 8);
                    if v < lo || v >= hi || v & 7 != 0 || !seen.insert(v) {
                        continue;
                    }
                    if let Some(p) = pool_from(at + k * 8, v as usize) {
                        found.push(p);
                    }
                }
            }
            at += len;
        }
    }
    tracing::info!("rooms pools: {} pool owners found", found.len());
    for p in &found {
        let l = live(p);
        let mut sample = String::new();
        for &i in l.iter().take(2) {
            let e = p.storage + i * p.stride;
            if let Some(b) = read(e, 0x90.min(p.stride)) {
                let vt = u64_at(&b, 0);
                let vt = if vt as usize >= image && (vt as usize) < image + 0xb20_0000 { format!("title+{:#x}", vt as usize - image) } else { format!("{vt:#x}") };
                let arch = u64_at(&b, 0x20) as usize;
                let key = read_u64(arch + 0x60).unwrap_or(0);
                sample.push_str(&format!(" [#{i} vt {vt} type {} arch {arch:#x} key {key:#x}]", b.get(0x30).copied().unwrap_or(0)));
            }
        }
        tracing::info!("rooms pools: title+{:#x}: stride {:#x} capacity {} live {} mask {:#x}{sample}", p.rva, p.stride, p.capacity, l.len(), p.mask);
    }
    *POOLS.lock().unwrap_or_else(|e| e.into_inner()) = found;
}

/// An entity's place: +0x70 x, y, z (floats) and the 32 m cells of x, y
/// as i16 at +0x7c / +0x7e (CptnTrainer's layout, measured on peds there).
/// Objects of the title's object pool with a model in `keys`, within
/// `radius` (flat) and 3 m up or down of `at`: (model, place). One pass
/// over the pool (about 3,400 live objects in the city).
/// As `objects_near`, with each object's right and forward axes (its
/// matrix's rows at +0x40 and +0x50, flat parts): a bed's frame.
pub(crate) fn objects_near_axes(image: usize, at: [f32; 3], radius: f32, keys: &std::collections::HashSet<u64>) -> Vec<(u64, [f32; 3], [f32; 2], [f32; 2])> {
    let mut out = Vec::new();
    let Some(p) = read_u64(image + OBJECT_POOL).and_then(|o| pool_from(OBJECT_POOL.0, o as usize)) else { return out };
    for k in live(&p) {
        let Some(b) = read(p.storage + k * p.stride, 0x90) else { continue };
        if b.get(0x30) != Some(&4) {
            continue;
        }
        let pos = entity_place(&b);
        if ((pos[0] - at[0]).powi(2) + (pos[1] - at[1]).powi(2)).sqrt() > radius || (pos[2] - at[2]).abs() > 3.0 {
            continue;
        }
        let model = read_u64(u64_at(&b, 0x20) as usize + 0x60).unwrap_or(0);
        if keys.contains(&model) {
            out.push((model, pos, [f32_at(&b, 0x40), f32_at(&b, 0x44)], [f32_at(&b, 0x50), f32_at(&b, 0x54)]));
        }
    }
    out
}

pub(crate) fn objects_near(image: usize, at: [f32; 3], radius: f32, keys: &std::collections::HashSet<u64>) -> Vec<(u64, [f32; 3])> {
    let mut out = Vec::new();
    let Some(p) = read_u64(image + OBJECT_POOL).and_then(|o| pool_from(OBJECT_POOL.0, o as usize)) else { return out };
    for k in live(&p) {
        let Some(b) = read(p.storage + k * p.stride, 0x90) else { continue };
        if b.get(0x30) != Some(&4) {
            continue;
        }
        let pos = entity_place(&b);
        if ((pos[0] - at[0]).powi(2) + (pos[1] - at[1]).powi(2)).sqrt() > radius || (pos[2] - at[2]).abs() > 3.0 {
            continue;
        }
        let model = read_u64(u64_at(&b, 0x20) as usize + 0x60).unwrap_or(0);
        if keys.contains(&model) {
            out.push((model, pos));
        }
    }
    out
}

fn entity_place(b: &[u8]) -> [f32; 3] {
    [f32_at(b, 0x70) + f32::from(i16_at(b, 0x7c)) * 32.0, f32_at(b, 0x74) + f32::from(i16_at(b, 0x7e)) * 32.0, f32_at(b, 0x78)]
}

/// Whether a vehicle stands within `r` m of `at`, read from the title's
/// vehicle pool (no native: run 554 crashed inside GET_CLOSEST_VEHICLE
/// next to the motorcycles parked at Delights Cabaret). None if the pool
/// cannot be read. (Until run 663 this read a pool found by its entries'
/// type bytes, which held no vehicles: run 662.)
pub(crate) fn vehicle_within(image: usize, at: [f32; 3], r: f32) -> Option<bool> {
    // (Inside a home's room no car can be got into: run 683, a car parked
    // outside Key Lento House's wall made the housekeeper's line a plain one.)
    if IN_ROOM.load(Ordering::Relaxed) {
        return Some(false);
    }
    // (Nor on the docked cruise ship's decks: the helipad's helicopter made its
    // lift line a plain one, run 793.)
    if cruise::below() {
        return Some(false);
    }
    read_u64(image + VEHICLE_POOL_OWNER).and_then(|o| pool_from(VEHICLE_POOL_OWNER.0, o as usize))?;
    // (Not the yachts: he stands on one beside the bartender, and their line
    // must be the game's prompt: lead's check of run 667 frame 8824.)
    let yachts = yacht::models();
    Some(vehicles_near(image, at, r).iter().any(|v| dist(v.1, at) < r && !yachts.contains(&v.0)))
}

/// Whether he is inside one of the rooms' homes now (the maker's room).
static IN_ROOM: AtomicBool = AtomicBool::new(false);

/// The vehicle pool's owner pointer (CptnTrainer's VEHICLE_POOL_RVA; a pool
/// found by its entries' type bytes held no vehicle models: run 662 read
/// heap pointers there).
const VEHICLE_POOL_OWNER: Addr = Addr(0xabb_e8c8);

/// The vehicles within `r` m of `at` (flat distance): model key, place and
/// the entry's address in the vehicle pool (an entity a script handle can be
/// made for).
pub(crate) fn vehicles_near(image: usize, at: [f32; 3], r: f32) -> Vec<(u64, [f32; 3], usize)> {
    let mut out = Vec::new();
    let Some(p) = read_u64(image + VEHICLE_POOL_OWNER).and_then(|o| pool_from(VEHICLE_POOL_OWNER.0, o as usize)) else { return out };
    for i in live(&p) {
        let e = p.storage + i * p.stride;
        let Some(b) = read(e, 0x90) else { continue };
        let pos = entity_place(&b);
        if pos.iter().all(|v| v.is_finite()) && ((pos[0] - at[0]).powi(2) + (pos[1] - at[1]).powi(2)).sqrt() < r {
            out.push((read_u64(u64_at(&b, 0x20) as usize + 0x60).unwrap_or(0), pos, e));
        }
    }
    out
}

/// A script handle for a pool entity (an entry of `vehicles_near`); zero if
/// none could be made.
///
/// # Safety
/// On a script thread, inside a native call; `entry` a live pool entry.
pub(crate) unsafe fn entity_handle(image: usize, entry: usize) -> [u64; 2] {
    let mut h = [0u64; 2];
    // SAFETY: the title's own function on a live entity of its pool, on a
    // script thread (by contract); it writes 16 bytes.
    let handle: extern "win64" fn(usize, *mut u64, i32) = unsafe { std::mem::transmute(image + ENTITY_HANDLE) };
    handle(entry, h.as_mut_ptr(), 2);
    h
}

/// The commonest object model of the last NEAR list (for the TRY).
static NEAR_MODEL: AtomicU64 = AtomicU64::new(0);

fn near(image: usize, at: [f32; 3], radius: f32, why: &str) {
    near_pool(image, at, radius, why, false);
}

// Test-only census. Sample the whole oriented hull at each streaming location.
// An origin inside the margin might still belong to the pier or to a visitor.
fn near_pool(image: usize, at: [f32; 3], radius: f32, why: &str, ship: bool) {
    let mut omitted = 0usize;
    let pools = POOLS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let mut counts: HashMap<(u8, u64), (u32, [f32; 3])> = HashMap::new();
    let mut lines = 0;
    for p in pools.iter().filter(|p| p.stride >= 0x90) {
        let l = live(p);
        // Only pools of entities: a vtable in the title and an archetype.
        let Some(first) = l.first().and_then(|&i| read(p.storage + i * p.stride, 0x90)) else { continue };
        let vt = u64_at(&first, 0) as usize;
        if vt < image || vt >= image + 0xb20_0000 {
            continue;
        }
        for &i in &l {
            let e = p.storage + i * p.stride;
            let Some(b) = read(e, 0x90) else { continue };
            let pos = entity_place(&b);
            if !pos.iter().all(|v| v.is_finite()) || dist(pos, at) > radius {
                continue;
            }
            let arch = u64_at(&b, 0x20) as usize;
            let key = read_u64(arch + 0x60).unwrap_or(0);
            let kind = b.get(0x30).copied().unwrap_or(0);
            if ship {
                let (dx, dy) = (pos[0] - at[0], pos[1] - at[1]);
                if (-0.9659258 * dx + 0.258819 * dy).abs() > 165.0
                    || (0.258819 * dx + 0.9659258 * dy).abs() > 28.0
                    || !(-9.0..=70.0).contains(&pos[2])
                {
                    continue;
                }
            }
            let c = counts.entry((kind, key)).or_insert((0, pos));
            c.0 += 1;
            if ship && lines >= 30_000 {
                omitted += 1;
            } else if ship || (lines < 3000 && !matches!(kind, 9 | 10 | 12 | 13)) {
                lines += 1;
                tracing::info!(
                    "rooms near ({why}): pool title+{:#x} #{i} type {kind} vt title+{:#x} model {key:#x} at ({:.2} {:.2} {:.2}) {:.1} m | +0x40 {}",
                    p.rva,
                    u64_at(&b, 0) as usize - image,
                    pos[0],
                    pos[1],
                    pos[2],
                    dist(pos, at),
                    hex(b.get(0x40..0x70).unwrap_or_default())
                );
            }
        }
    }
    let mut list: Vec<_> = counts.into_iter().collect();
    list.sort_by_key(|(_, (n, _))| std::cmp::Reverse(*n));
    if ship {
        tracing::info!("ship census: {why} recorded {lines} omitted {omitted}");
    } else if let Some(((_, key), _)) = list.iter().find(|((kind, key), _)| *kind == 4 && *key != 0) {
        NEAR_MODEL.store(*key, Ordering::Relaxed);
    }
    tracing::info!(
        "rooms near ({why}): {} kinds within {radius} m: {}",
        list.len(),
        list.iter().take(80).map(|((k, m), (n, p))| format!("{k}:{m:#x} x{n} ({:.1} {:.1} {:.1})", p[0], p[1], p[2])).collect::<Vec<_>>().join(", ")
    );
}

// Local dock survey, only enabled by the offline collision test. Rows are 0.5 m
// apart in the same boat frame as the fixture inventory. Height is centimetres
// relative to the selected surface. Hits above the target flag obstructions.
unsafe fn ship_collision_scan(image: usize, world: u64) {
    static ROW: AtomicU64 = AtomicU64::new(0);
    // World second, label, forward limits in metres, reference height.
    let passes = [
        (21, "stern", -180, -78, 36.76),
        (29, "sun", -175, -53, 39.76),
        (38, "pool", -175, -110, 37.86),
        (51, "mid", -86, 18, 36.76),
        (59, "fore", 8, 105, 36.76),
        (67, "theatre", -16, 86, 33.76),
        (75, "upper", -60, 85, 39.76),
        (91, "approach", 48, 142, 15.76),
        (99, "pad", 73, 142, 18.32),
        (111, "cabins", 20, 95, 9.53),
        (123, "lobby", -156, -76, 9.53),
        (130, "passage", -140, -63, 6.43),
    ];
    let mut done = ROW.load(Ordering::Relaxed);
    let Some(&(at, area, first, last, z)) = passes.get((done >> 32) as usize) else { return };
    if world < at * 1000 { return; }
    let mut index = done as i32;
    for _ in 0..4 {
        let f = first as f32 + 0.5 * index as f32;
        let mut row = String::with_capacity(321);
        for col in -32..=74 {
            let r = col as f32 * 0.5;
            let x = 331.25 - 0.9659258 * (f + 34.) + 0.258819 * (r - 8.);
            let y = -289.47 + 0.258819 * (f + 34.) + 0.9659258 * (r - 8.);
            // Static map only. The second test crosses the cell at shin and
            // chest level so a thin rail cannot disappear between two nodes.
            let floor = unsafe { ray(image, [x, y, z + 1.90], [x, y, z - 0.65], 1) };
            if let Some((_, hit)) = floor.filter(|(_, hit)| hit[2].is_finite()) {
                let dz = (hit[2] - z) * 100.;
                let mut clear = dz.abs() <= 38.;
                if clear {
                    for h in [hit[2] + 0.39, hit[2] + 1.14] {
                        for (dx, dy) in [(0.41, 0.11), (-0.11, 0.41)] {
                            if unsafe { ray(image, [x-dx, y-dy, h], [x+dx, y+dy, h], 1) }.is_some() {
                                clear = false;
                                break;
                            }
                        }
                        if !clear { break; }
                    }
                }
                let code = (dz.round() as i32 + 80).clamp(0, 300) + if clear { 0 } else { 512 };
                use std::fmt::Write;
                let _ = write!(row, "{code:03x}");
            } else {
                row.push_str("...");
            }
        }
        tracing::info!("ship surface: {area} {f:.1} {z:.2} {row}");
        index += 1;
        done += 1;
        if index > 2 * (last - first) {
            tracing::info!("ship surface: finished {area} {index} rows world {world}");
            done = ((done >> 32) + 1) << 32;
            break;
        }
    }
    ROW.store(done, Ordering::Relaxed);
}

/// The set hashes of an interior, quietly (for `auto`).
fn sets_of(image: usize, interior: u32) -> Vec<u32> {
    let mut out = Vec::new();
    let Some(pool) = read_u64(image + INTERIOR_POOL).and_then(|o| read(o as usize, 0x38)) else { return out };
    let (storage, stride) = (u64_at(&pool, 0) as usize, u32_at(&pool, 8) as usize);
    let inst = storage + (interior >> 8) as usize * stride;
    let Some(list) = read_u64(inst + 0xc8).and_then(|p| read_u64(p as usize + 0x20)).and_then(|a| read_u64(a as usize + 0xe8)).and_then(|l| read(l as usize, 0x10)) else { return out };
    let (at, n) = (u64_at(&list, 0) as usize, u32_at(&list, 8) as usize & 0xffff);
    if n == 0 || n > 512 || interior == 0 {
        return out;
    }
    if let Some(e) = read(at, n * 0x28) {
        out = (0..n).map(|k| u32_at(&e, k * 0x28)).collect();
    }
    out
}

/// Every live interior of the pool: id, place and name hash (the TOC name's
/// mm3), its entity set count; to a file (`LARP_ROOMS_INTERIORS=<s>`, file
/// `LARP_ROOMS_DUMP`). Answers (id, place) of each.
///
/// # Safety
/// As `call`.
unsafe fn interiors(image: usize, write: bool) -> Vec<(u32, [f32; 3], u64)> {
    let mut out = Vec::new();
    let Some(pool) = read_u64(image + INTERIOR_POOL).and_then(|o| read(o as usize, 0x38)) else { return out };
    let (storage, stride, capacity, flags, mask) = (u64_at(&pool, 0) as usize, u32_at(&pool, 8) as usize, u32_at(&pool, 0xc) as usize, u64_at(&pool, 0x28) as usize, u32_at(&pool, 0x30));
    let Some(f) = read(flags, capacity.min(100_000) * 4) else { return out };
    let mut text = String::new();
    for idx in 0..capacity.min(100_000) {
        let flag = u32_at(&f, idx * 4);
        if !flag & mask != 0 {
            continue;
        }
        let id = (idx as u32) << 8 | (flag >> 24 & 0x7f);
        let mut place = [0u64; 8];
        let mut hash = [0u64; 4];
        // SAFETY: by contract; the native writes a place and a hash.
        unsafe { call(image + INTERIOR_LOCATION, &[u64::from(id), place.as_mut_ptr() as u64, hash.as_mut_ptr() as u64]) };
        let pl = unplace(&place);
        let inst = storage + idx * stride;
        let sets = read_u64(inst + 0xc8)
            .and_then(|p| read_u64(p as usize + 0x20))
            .and_then(|a| read_u64(a as usize + 0xe8))
            .and_then(|l| read(l as usize, 0x10))
            .map_or(0, |l| u32_at(&l, 8) & 0xffff);
        text.push_str(&format!("{id:#x}\t{:.2}\t{:.2}\t{:.2}\t{:#018x}\t{sets}\n", pl[0], pl[1], pl[2], hash[0]));
        out.push((id, pl, hash[0]));
    }
    if write {
        let path = switch("LARP_ROOMS_DUMP").unwrap_or_else(|| "interiors.tsv".into());
        match std::fs::write(&path, text) {
            Ok(()) => tracing::info!("rooms interiors: {} live interiors written to {path}", out.len()),
            Err(e) => tracing::warn!("rooms interiors: {path}: {e}"),
        }
    }
    out
}

/// Puts the player at `to` (place, heading) as the shop's teleport does.
///
/// # Safety
/// As `call`.
unsafe fn put(image: usize, me: [u64; 2], to: [f32; 4]) {
    let p = place([to[0], to[1], to[2]]);
    // SAFETY: by contract; the cells as shopentry's `put`.
    unsafe {
        call(image + REQUEST_COLLISION_AT_COORD, &[p[0], p[1]]);
        call(image + SET_ENTITY_COORDS, &[me[0], me[1], p[0], p[1], 0, 0, 0, 0, 0]);
        call(image + SET_ENTITY_HEADING, &[me[0], me[1], u64::from(to[3].to_bits())]);
    }
}

/// One ray from `a` to `b` against the map (flags 1): the hit distance.
///
/// # Safety
/// As `call`.
unsafe fn ray(image: usize, a: [f32; 3], b: [f32; 3], flags: u64) -> Option<(f32, [f32; 3])> {
    let (pa, pb) = (place(a), place(b));
    // SAFETY: by contract; buffers of 32 bytes for each out pointer.
    unsafe {
        let h = call(image + LOS_PROBE, &[pa[0], pa[1], pb[0], pb[1], flags, 0, 0, 7])[0];
        let (mut hit, mut end, mut normal, mut ent) = ([0u64; 4], [0u64; 4], [0u64; 4], [0u64; 4]);
        call(image + SHAPE_RESULT, &[h, hit.as_mut_ptr() as u64, end.as_mut_ptr() as u64, normal.as_mut_ptr() as u64, ent.as_mut_ptr() as u64, 0]);
        if hit[0] & 0xff == 0 {
            return None;
        }
        let e = unplace(&end);
        Some((dist(a, e), e))
    }
}

/// A standing point beside the object at `obj` (its floor place) from which
/// the player can use it: on the floor (a ray down meets it within 0.35 m of
/// the object's floor), clear around (rays at knee and chest height meet
/// nothing within 0.35 m), with nothing between him and the object (a ray at
/// 0.8 m reaches within 0.45 m of it). Tried at 0.8, 1.0 and 1.3 m, starting
/// from the side that faces `toward` (a point in the room) and turning 30
/// degrees at a time. None if no place passes.
///
/// # Safety
/// As `call`.
pub(crate) unsafe fn stand_point(image: usize, obj: [f32; 3], toward: [f32; 3]) -> Option<[f32; 3]> {
    let base = (toward[1] - obj[1]).atan2(toward[0] - obj[0]);
    for d in [0.8f32, 1.0, 1.3, 1.7, 2.1] {
        for k in 0..12 {
            let turn = ((k + 1) / 2) as f32 * if k % 2 == 1 { 1.0 } else { -1.0 } * 30f32.to_radians();
            let a = base + turn;
            let p = [obj[0] + a.cos() * d, obj[1] + a.sin() * d, obj[2]];
            // SAFETY: by contract, throughout.
            unsafe {
                let Some((_, f)) = ray(image, [p[0], p[1], obj[2] + 1.5], [p[0], p[1], obj[2] - 1.0], 1) else { continue };
                if (f[2] - obj[2]).abs() > 0.35 {
                    continue;
                }
                let blocked = [0.5f32, 1.2].iter().any(|&h| {
                    (0..8).any(|j| {
                        let b = (j as f32 * 45.0).to_radians();
                        let o = [p[0], p[1], f[2] + h];
                        ray(image, o, [o[0] + b.cos() * 0.35, o[1] + b.sin() * 0.35, o[2]], 0xffff_ffff).is_some()
                    })
                });
                if blocked {
                    continue;
                }
                let eye = [p[0], p[1], f[2] + 0.8];
                let target = [obj[0], obj[1], obj[2] + 0.6];
                if let Some((_, e)) = ray(image, eye, target, 1) {
                    if dist(e, target) > 0.45 + 0.6 {
                        continue;
                    }
                }
                return Some([p[0], p[1], f[2] + 1.0]);
            }
        }
    }
    None
}

/// A floor map around `pos`: 24 x 24 rays straight down, 0.3 m apart (7.2 m
/// square, north up), against the map and objects, from 1.9 m above the
/// floor: per cell the height of what it meets: `.` floor, `-` up to 0.35 m
/// (rug, low things), `o` to 0.8 m (bed, table, sofa seat), `O` to 1.6 m, `#`
/// higher, ` ` nothing (a hole, or the start inside a wall). `@` is the
/// player. To choose free floor for a pile or a piece.
///
/// # Safety
/// As `call`.
unsafe fn floormap(image: usize, pos: [f32; 3], label: &str) {
    // SAFETY: by contract, throughout.
    unsafe {
        let Some((_, f)) = ray(image, pos, [pos[0], pos[1], pos[2] - 3.0], 1) else {
            tracing::info!("rooms floormap {label}: no floor under ({:.2} {:.2} {:.2})", pos[0], pos[1], pos[2]);
            return;
        };
        let floor = f[2];
        tracing::info!("rooms floormap {label}: centre ({:.2} {:.2}), floor z {floor:.2}; rows north to south, columns west to east, 0.3 m", pos[0], pos[1]);
        for gy in 0..24 {
            let mut row = String::with_capacity(24);
            for gx in 0..24 {
                let x = pos[0] + (gx as f32 - 11.5) * 0.3;
                let y = pos[1] + (11.5 - gy as f32) * 0.3;
                let c = if (x - pos[0]).abs() < 0.2 && (y - pos[1]).abs() < 0.2 {
                    '@'
                } else {
                    match ray(image, [x, y, floor + 1.9], [x, y, floor - 0.3], 0xffff_ffff) {
                        None => ' ',
                        Some((_, e)) => match e[2] - floor {
                            h if h < 0.06 => '.',
                            h if h < 0.35 => '-',
                            h if h < 0.8 => 'o',
                            h if h < 1.6 => 'O',
                            _ => '#',
                        },
                    }
                };
                row.push(c);
            }
            tracing::info!("rooms floormap {label}: {:+.2} {row}", (11.5 - gy as f32) * 0.3);
        }
    }
}

/// `LARP_ROOMS_WALLS=<s>,...`: rays from the player's place (0.6 m up) in
/// 36 directions (25 m) and up and down: the room's walls, floor, ceiling.
///
/// # Safety
/// As `call`.
unsafe fn walls(image: usize, pos: [f32; 3]) {
    let a = [pos[0], pos[1], pos[2] - 0.4];
    let mut list = Vec::new();
    let (mut minx, mut maxx, mut miny, mut maxy) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
    for d in 0..36 {
        let t = (d * 10) as f32;
        let r = t.to_radians();
        let b = [a[0] - r.sin() * 25.0, a[1] + r.cos() * 25.0, a[2]];
        // SAFETY: by contract.
        match unsafe { ray(image, a, b, 1) } {
            Some((dd, e)) => {
                minx = minx.min(e[0]);
                maxx = maxx.max(e[0]);
                miny = miny.min(e[1]);
                maxy = maxy.max(e[1]);
                list.push(format!("{t:.0}:{dd:.1}"));
            }
            None => list.push(format!("{t:.0}:-")),
        }
    }
    // SAFETY: by contract.
    let (up, down) = unsafe { (ray(image, a, [a[0], a[1], a[2] + 25.0], 1), ray(image, a, [a[0], a[1], a[2] - 25.0], 1)) };
    tracing::info!(
        "rooms walls: from ({:.2} {:.2} {:.2}): heading:distance {}; hits x {minx:.2}..{maxx:.2} y {miny:.2}..{maxy:.2}; ceiling {:?} floor {:?}",
        a[0],
        a[1],
        a[2],
        list.join(" "),
        up.map(|u| u.1[2]),
        down.map(|u| u.1[2])
    );
}

/// How many objects and people are within `r` m of `at` (scouting: how
/// empty a shell is).
fn crowd(image: usize, at: [f32; 3], r: f32) -> (u32, u32) {
    let mut n = (0, 0);
    for (rva, kind) in [(OBJECT_POOL, 4u8), (PED_POOL, 3u8)] {
        let Some(p) = read_u64(image + rva).and_then(|o| pool_from(rva.0, o as usize)) else { continue };
        for i in live(&p) {
            let Some(b) = read(p.storage + i * p.stride, 0x90) else { continue };
            if b.get(0x30) == Some(&kind) && dist(entity_place(&b), at) < r {
                if kind == 4 {
                    n.0 += 1;
                } else {
                    n.1 += 1;
                }
            }
        }
    }
    n
}

/// Every live interior of the pool that has entity sets: id, place, the
/// set hashes and which are active (`LARP_ROOMS_ALLSETS=<s>`).
///
/// # Safety
/// As `call`.
unsafe fn all_sets(image: usize) {
    let Some(pool) = read_u64(image + INTERIOR_POOL).and_then(|o| read(o as usize, 0x38)) else { return };
    let (storage, stride, capacity, flags, mask) = (u64_at(&pool, 0) as usize, u32_at(&pool, 8) as usize, u32_at(&pool, 0xc) as usize, u64_at(&pool, 0x28) as usize, u32_at(&pool, 0x30));
    let Some(f) = read(flags, capacity.min(100_000) * 4) else { return };
    let (mut live, mut with) = (0, 0);
    for idx in 0..capacity.min(100_000) {
        let flag = u32_at(&f, idx * 4);
        if !flag & mask != 0 {
            continue;
        }
        live += 1;
        let id = (idx as u32) << 8 | (flag >> 24 & 0x7f);
        let inst = storage + idx * stride;
        let Some(arch) = read_u64(inst + 0xc8).and_then(|p| read_u64(p as usize + 0x20)).map(|a| a as usize) else { continue };
        let Some(list) = read_u64(arch + 0xe8).and_then(|l| read(l as usize, 0x10)) else { continue };
        let (at, n) = (u64_at(&list, 0) as usize, u32_at(&list, 8) as usize & 0xffff);
        if n == 0 || n > 512 {
            continue;
        }
        let Some(entries) = read(at, n * 0x28) else { continue };
        with += 1;
        let mut place = [0u64; 8];
        let mut hash = [0u64; 4];
        // SAFETY: by contract; the native writes a place and a hash.
        unsafe { call(image + INTERIOR_LOCATION, &[u64::from(id), place.as_mut_ptr() as u64, hash.as_mut_ptr() as u64]) };
        let pl = unplace(&place);
        let list: Vec<String> = (0..n.min(24))
            .map(|k| {
                let h = u32_at(&entries, k * 0x28);
                // SAFETY: by contract.
                let on = unsafe { call(image + IS_SET_ACTIVE, &[u64::from(id), u64::from(h)]) }[0] & 0xff;
                format!("{h:08x}{}", if on != 0 { "*" } else { "" })
            })
            .collect();
        tracing::info!("rooms allsets: interior {id:#x} at ({:.2} {:.2} {:.2}) hash {:#x}: {n} sets: {}", pl[0], pl[1], pl[2], hash[0], list.join(" "));
    }
    tracing::info!("rooms allsets: {live} live interiors, {with} with entity sets (* = active)");
}

/// The entity sets of an interior: interior pool -> instance (+0xc8 ->
/// +0x20 the archetype) -> +0xe8 {entries of 0x28 bytes, hash at +0; u16
/// count at +8} [D: FUN_143e93940, FUN_14376cd30].
///
/// # Safety
/// As `call`.
unsafe fn sets(image: usize, interior: u32) -> Vec<u32> {
    let mut out = Vec::new();
    let Some(pool) = read_u64(image + INTERIOR_POOL).and_then(|o| read(o as usize, 0x38)) else { return out };
    let (storage, stride, flags, mask) = (u64_at(&pool, 0) as usize, u32_at(&pool, 8) as usize, u64_at(&pool, 0x28) as usize, u32_at(&pool, 0x30));
    let idx = (interior >> 8) as usize;
    let flag = read(flags + idx * 4, 4).map_or(0, |b| u32_at(&b, 0));
    if !flag & mask != 0 || (flag ^ interior << 24) & 0x7f00_0000 != 0 {
        tracing::info!("rooms sets: interior {interior:#x}: not live in the pool (flag {flag:#x})");
        return out;
    }
    let inst = storage + idx * stride;
    let Some(proxy) = read_u64(inst + 0xc8).map(|v| v as usize) else { return out };
    let Some(arch) = read_u64(proxy + 0x20).map(|v| v as usize) else { return out };
    let Some(list) = read_u64(arch + 0xe8).and_then(|l| read(l as usize, 0x10)) else {
        tracing::info!("rooms sets: interior {interior:#x}: archetype {arch:#x}: no set list");
        return out;
    };
    let (at, n) = (u64_at(&list, 0) as usize, u32_at(&list, 8) as usize & 0xffff);
    let Some(entries) = read(at, n * 0x28) else {
        tracing::info!("rooms sets: interior {interior:#x}: archetype {arch:#x}: {n} sets, unreadable");
        return out;
    };
    for k in 0..n.min(64) {
        let hash = u32_at(&entries, k * 0x28);
        // SAFETY: by contract; (interior, set hash) as the handler reads them.
        let active = unsafe { call(image + IS_SET_ACTIVE, &[u64::from(interior), u64::from(hash)]) }[0] & 0xff;
        tracing::info!("rooms sets: interior {interior:#x} set #{k} {hash:#010x} active {active} | {}", hex(&entries[k * 0x28..(k + 1) * 0x28]));
        out.push(hash);
    }
    tracing::info!("rooms sets: interior {interior:#x}: archetype {arch:#x}, {n} entity sets; instance {inst:#x} active list {} entries", read(inst + 0xfc, 4).map_or(0, |b| u32_at(&b, 0)));
    out
}

// ---------------------------------------------------------------------------
// Making and deleting props.

/// One prop asked for, being made, or in the world.
struct Prop {
    model: u64,
    at: [f32; 3],
    heading: f32,
    /// The task while it is made, and the pin holding it.
    task: usize,
    holder: [u64; 4],
    since: u64,
    /// The entity (two cells) once made.
    entity: [u64; 2],
    state: PropState,
    /// The room it belongs to (deleted when the player leaves it), or none
    /// for a test prop (deleted at `until`).
    room: Option<usize>,
    until: u64,
    /// The script thread that made it (it alone may delete it), and the
    /// tries so far (a creation refused at once is asked again).
    thread: u32,
    tries: u32,
    /// Left where it is put (not dropped onto the surface below).
    nosnap: bool,
    /// Tipped over about its own x axis (degrees), from an Extra.
    tilt: f32,
    /// Another module's prop for a home (set_extras): that home's key. It
    /// goes (until = now) when the player is out of the home or the module
    /// no longer wants it.
    extra: Option<u32>,
    /// The extras' channel (0 the stash pile, 1 a switchable fixture).
    channel: u8,
    // Match movable props by their saved group/part, even during a preview.
    furniture: Option<(u32, u8)>,
    preview: bool,
}

impl Prop {
    fn new(model: u64, at: [f32; 3], heading: f32, nosnap: bool, room: Option<usize>, until: u64, now: u64) -> Self {
        Prop { model, at, heading, task: 0, holder: [0; 4], since: now, entity: [0; 2], state: PropState::Asked, room, until, thread: 0, tries: 0, nosnap, tilt: 0.0, extra: None, channel: 0, furniture: None, preview: false }
    }
}

/// A prop another module wants in a home while the player is in it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Extra {
    pub(crate) model: u64,
    pub(crate) at: [f32; 3],
    pub(crate) heading: f32,
    pub(crate) nosnap: bool,
    /// Tipped over about its own x axis (degrees; 0 upright).
    pub(crate) tilt: f32,
}

/// (home key, channel) -> the props wanted there: channel 0 the stash's
/// pile (shopstash.rs), channel 1 the home's switchable fixtures (below).
static EXTRAS: Mutex<Vec<(u32, u8, Vec<Extra>)>> = Mutex::new(Vec::new());

/// The props `home` should have while the player is in it, from now on;
/// the ones that change are made or deleted at once, the rest stay.
pub(crate) fn set_extras(home: u32, list: Vec<Extra>) {
    set_extras_on(home, 0, list);
}

/// Places outside the homes whose extras are made while the player is within
/// their radius (the empire's drug piles at its load spots): key, middle,
/// radius. A key with extras and no site is a home's (made while he is in
/// it).
static SITES: Mutex<Vec<(u32, [f32; 3], f32)>> = Mutex::new(Vec::new());

/// The extras of `key` are made while the player is within `radius` m of
/// `at` (flat), and sent away when he is farther (or with radius 0).
pub(crate) fn set_site(key: u32, at: [f32; 3], radius: f32) {
    let mut v = SITES.lock().unwrap_or_else(|e| e.into_inner());
    v.retain(|x| x.0 != key);
    if radius > 0.0 {
        v.push((key, at, radius));
    }
}

/// The extras of `key` (a home's channel 0, or a site's) are `list` from now
/// on.
pub(crate) fn set_site_extras(key: u32, list: Vec<Extra>) {
    set_extras_on(key, 0, list);
}

/// How many props of site `key` stand in the world now (made).
pub(crate) fn site_made(key: u32) -> usize {
    SITE_MADE.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|x| x.0 == key).map_or(0, |x| x.1)
}
static SITE_MADE: Mutex<Vec<(u32, usize)>> = Mutex::new(Vec::new());

fn set_extras_on(home: u32, channel: u8, list: Vec<Extra>) {
    let mut e = EXTRAS.lock().unwrap_or_else(|e| e.into_inner());
    e.retain(|x| !(x.0 == home && x.1 == channel));
    if !list.is_empty() {
        e.push((home, channel, list));
    }
}

// ---------------------------------------------------------------------------
// Switchable fixtures (the owner, 2026-12-11: the app may sell them). A prop
// of the room table with `group <name>` after it is one of the fixtures the
// mod ADDS to a home: it is made (as an extra, channel 1) only while the
// home's owned flags have its group on. Beds stay on always; a home's own
// fixtures (the shell as built) are not in any group. The flags live in the
// per-save state (modsave line "f <home hex> <flags hex>").

/// When true, a home bought from now on has only its bed until its added
/// fixtures are bought (PandaMart's packs, shoppacks.rs, call
/// `set_fixture`). A home with no flags of its own in the save (owned before
/// this version, or the story's) keeps every fixture: nobody loses a fridge.
pub(crate) const FIXTURES_SOLD: bool = true;

/// The groups (bit = place in the list; new groups only at the end, the
/// saved flags keep their bits). "bed" is never switched off.
pub(crate) const FIXTURE_GROUPS: [&str; 27] = ["bed", "fridge", "shower", "workout:kettlebell", "workout:bench", "workout:treadmill", "snacks", "workout:kettlebell2", "tv", "wardrobe", "decor", "garage:storage", "garage:tools", "garage:bench", "staff", "ship:suite", "ship:gym", "ship:crew", "staff:cook", "staff:butler", "ship:security", "ship:party", "ship:stash", "pet:macaw", "pet:cat", "pet:dog", "pet:iguana"];

/// Packs no home had before they were sold: off by default, also in a home
/// (or garage) owned before this version.
const LOOK_GROUPS: [&str; 18] = ["tv", "wardrobe", "garage:storage", "garage:tools", "garage:bench", "staff", "ship:suite", "ship:gym", "ship:crew", "staff:cook", "staff:butler", "ship:security", "ship:party", "ship:stash", "pet:macaw", "pet:cat", "pet:dog", "pet:iguana"];

/// `unless` swaps out base furniture only while its replacement is
/// installed. Both halves use the same bit and the normal live extras diff.
#[derive(Clone, Copy)]
struct FixtureRule {
    bit: u8,
    installed: bool,
}

impl FixtureRule {
    fn parse(options: &[&str]) -> Option<Self> {
        options.windows(2).find_map(|pair| {
            let installed = match pair[0] {
                "group" => true,
                "unless" => false,
                _ => return None,
            };
            Some(Self { bit: group_bit(pair[1])?, installed })
        })
    }

    fn visible(self, flags: u32) -> bool {
        (flags & (1 << self.bit) != 0) == self.installed
    }
}

static FIXTURE_PROPS: Mutex<Vec<(u32, FixtureRule, Extra)>> = Mutex::new(Vec::new());
/// home key -> its flags where they differ from the default.
static FIXTURE_FLAGS: Mutex<Vec<(u32, u32)>> = Mutex::new(Vec::new());

/// Old saves without a fixture line retain the original furnishings.
/// An absent bit cannot grant new workout packs. Explicit paid bits,
/// including retired heavy weights at small homes, still win on restore.
fn fixture_default(_home: u32) -> u32 {
    LOOK_GROUPS.iter().copied()
        .chain(["workout:bench", "workout:treadmill", "workout:kettlebell2"])
        .filter_map(group_bit).fold(u32::MAX, |f, b| f & !(1 << b))
}

/// A home was just bought (shop.rs): with FIXTURES_SOLD it has its bed only
/// until its packs are bought (its flags are kept in the save from now on).
pub(crate) fn home_bought(home: u32) {
    if !FIXTURES_SOLD {
        return;
    }
    {
        let mut f = FIXTURE_FLAGS.lock().unwrap_or_else(|e| e.into_inner());
        f.retain(|x| x.0 != home);
        // The bed and the free "decor" group (rugs and plants).
        f.push((home, 1 | group_bit("decor").map_or(0, |b| 1 << b)));
    }
    tracing::info!("rooms fixtures: {home:08x} bought: the bed and decor only until its packs are bought");
    fixtures_to_extras(home);
}

/// The added-fixture groups (not the bed) the room table has for `home`,
/// in FIXTURE_GROUPS order.
pub(crate) fn fixture_groups_of(home: u32) -> Vec<&'static str> {
    let _ = table();
    let props = FIXTURE_PROPS.lock().unwrap_or_else(|e| e.into_inner());
    // (The staff groups have no props: a home with a place for that role has it.)
    FIXTURE_GROUPS.iter().enumerate().skip(1).filter(|(b, g)| props.iter().any(|x| x.0 == home && x.1.installed && usize::from(x.1.bit) == *b) || staff::has_place(home, g)).map(|(_, g)| *g).collect()
}

/// Only the upgrade carries an interaction. Buying another copy of its
/// model from Pandakea must not add a second prompt.
fn fixture_pose(home: u32, name: &str, model: &str) -> Option<([f32; 3], f32)> {
    let _ = table();
    let bit = group_bit(name)?;
    let model = mm3(model);
    let prop = FIXTURE_PROPS.lock().unwrap_or_else(|e| e.into_inner()).iter()
        .find(|(key, group, prop)| *key == home && group.installed && group.bit == bit && prop.model == model)
        .map(|(_, _, prop)| *prop)?;
    furniture::fixture_pose(home, prop)
}

pub(crate) fn wardrobe_at(home: u32) -> Option<([f32; 3], f32)> {
    fixture_pose(home, "wardrobe", "prop_am_wardrobe_01a")
}

pub(crate) fn fridge_at(home: u32) -> Option<[f32; 3]> {
    let (mut pos, _) = fixture_pose(home, "fridge", "prop_am_fridge_01a")?;
    // These fixtures drop from 10 cm above the listed floor.
    pos[2] -= 0.10;
    Some(pos)
}

fn group_bit(group: &str) -> Option<u8> {
    FIXTURE_GROUPS.iter().position(|g| *g == group).map(|i| i as u8)
}

fn fixture_flags(home: u32) -> u32 {
    FIXTURE_FLAGS.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|x| x.0 == home).map_or(fixture_default(home), |x| x.1) | 1
}

/// Whether `home` has the added fixture `group` ("fridge", "shower",
/// "workout:kettlebell" ...). Beds: always.
pub(crate) fn has_fixture(home: u32, group: &str) -> bool {
    group_bit(group).is_some_and(|b| fixture_flags(home) >> b & 1 == 1)
}

/// The app sells (on) or takes back (off) an added fixture of `home`. Its
/// props appear or go at once if he is inside; the next save keeps it.
/// False for an unknown group or the bed.
pub(crate) fn set_fixture(home: u32, group: &str, on: bool) -> bool {
    let Some(b) = group_bit(group).filter(|&b| b > 0) else { return false };
    {
        let mut f = FIXTURE_FLAGS.lock().unwrap_or_else(|e| e.into_inner());
        let old = f.iter().find(|x| x.0 == home).map_or(fixture_default(home), |x| x.1);
        let new = if on { old | 1 << b } else { old & !(1 << b) };
        f.retain(|x| x.0 != home);
        if new != fixture_default(home) {
            f.push((home, new));
        }
    }
    tracing::info!("rooms fixtures: {home:08x} {group} {}", if on { "on" } else { "off" });
    fixtures_to_extras(home);
    // Its group hides are applied again if he is inside (run 652: the
    // wardrobe's hide of the TV waited for an entry that never came, the
    // door goto outside stayed within the room's radius).
    HIDES_DIRTY.store(home, Ordering::Relaxed);
    true
}

/// A home whose fixture flags changed since its room's hides were worked out.
static HIDES_DIRTY: AtomicU32 = AtomicU32::new(0);

// A disabled gym must not leave a hovering barbell or remove the
// dining table. Keep the purchased flags intact for the next launch.
fn display_flags(flags: u32, gym: bool) -> u32 {
    if gym { return flags; }
    FIXTURE_GROUPS.iter().enumerate().filter(|(_, name)| name.starts_with("workout:"))
        .fold(flags, |mask, (bit, _)| mask & !(1 << bit))
}

/// The grouped props visible at home, as its channel-1 extras.
fn fixtures_to_extras(home: u32) {
    let flags = display_flags(fixture_flags(home), gym_ready());
    let list: Vec<Extra> = FIXTURE_PROPS.lock().unwrap_or_else(|e| e.into_inner()).iter().filter(|x| x.0 == home && x.1.visible(flags)).map(|x| x.2).collect();
    set_extras_on(home, 1, list);
}

/// The groups a save line written by this version knows (one bit a group).
fn fixture_known() -> u32 {
    if FIXTURE_GROUPS.len() >= 32 { u32::MAX } else { (1u32 << FIXTURE_GROUPS.len()) - 1 }
}

/// What a line without its third field knew: the groups up to "ship:crew"
/// (bits 0-17), every version before "staff:cook" (bit 18) was added. A
/// line's bits for groups it did not know are the default's, not the 1s an
/// older default left there (every saved line has bits 16-31 set: the cook
/// would have read as hired in every customized home).
const FIXTURE_KNOWN_LEGACY: u32 = (1 << 18) - 1;

/// The packs in the order they came, for a line without its third field:
/// tv and wardrobe as look packs with the free decor (b39e302, 01:49), the
/// garage's three (d591f03, 07:54), staff (0b1a555, 10:21), the ship's three
/// (434286e, 12:12). The bed to the second kettlebell were there from the
/// first packs (227d037, 01:09).
const LEGACY_BATCHES: [&[&str]; 4] = [&["tv", "wardrobe", "decor"], &["garage:storage", "garage:tools", "garage:bench"], &["staff"], &["ship:suite", "ship:gym", "ship:crew"]];

/// What a line without its third field knew. A line made when the home was
/// bought (home_bought) holds the bed and what was bought: the groups it did
/// not know are 0 already, so FIXTURE_KNOWN_LEGACY. A line made from the old
/// default (a home owned before the packs, then changed; bits 19-31 all set)
/// has every group its version did not know at 1: in old saves the staff
/// read as hired (the owner's report: a line written between 07:54 and 10:21
/// reads ffffc4ff with the fridge bought, staff's bit 14 and every bit after
/// it set; staff was not sold then). Its version knew a batch
/// when one of the batch's look packs is 0 (not bought), and every batch
/// before that one. (A batch bought whole with no later batch known reads as
/// not bought: only a Key Lento House housekeeper bought between 10:21 and
/// 12:12 can be lost that way.)
///
/// A home whose groups all came in one batch or later (the cruise ship: only
/// its three packs; no fridge or such from the first packs) can have no line
/// written before that batch: its batches up to there are known whatever the
/// bits say (the mg engineer, 2026-12-13: bench-saves-mg691's "f 43525553
/// ffff84ff", all three ship packs bought, read as none).
fn legacy_known(home: u32, saved: u32) -> u32 {
    if saved >> 19 != u32::MAX >> 19 {
        return FIXTURE_KNOWN_LEGACY;
    }
    let bits = |b: &[&str], looks: bool| b.iter().filter(|g| !looks || LOOK_GROUPS.contains(*g)).filter_map(|g| group_bit(g)).fold(0u32, |m, x| m | 1 << x);
    let by_bits = LEGACY_BATCHES.iter().rposition(|b| saved & bits(b, true) != bits(b, true));
    let batch_of = |g: &str| LEGACY_BATCHES.iter().position(|b| b.contains(&g));
    let groups = fixture_groups_of(home);
    let by_home = if groups.is_empty() || groups.iter().any(|g| batch_of(g).is_none()) { None } else { groups.iter().filter_map(|g| batch_of(g)).min() };
    let last = match (by_bits, by_home) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    };
    let first = (1u32 << 8) - 1;
    last.map_or(first, |k| LEGACY_BATCHES[..=k].iter().fold(first, |m, b| m | bits(b, false)))
}

/// A saved line's flags, its unknown groups at the home's default.
fn fixture_merge(home: u32, saved: u32, known: u32) -> u32 {
    (saved & known) | (fixture_default(home) & !known)
}

/// The per-save lines of the flags (only homes whose flags differ from the
/// default): home, flags, the groups this version knows.
pub(crate) fn fixture_save_lines() -> Vec<String> {
    let known = fixture_known();
    FIXTURE_FLAGS.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|(h, f)| format!("f {h:08x} {f:x} {known:x}")).collect()
}

/// The flags of a save read (no line: the default for every home).
pub(crate) fn fixture_restore(lines: &[String]) {
    *GYM.lock().unwrap_or_else(|e| e.into_inner()) = Gym::default();
    {
        let mut f = FIXTURE_FLAGS.lock().unwrap_or_else(|e| e.into_inner());
        f.clear();
        for w in crate::modsave::tagged(lines, "f") {
            if let (Some(h), Some(v)) = (w.first().and_then(|h| u32::from_str_radix(h, 16).ok()), w.get(1).and_then(|v| u32::from_str_radix(v, 16).ok())) {
                let known = w.get(2).and_then(|k| u32::from_str_radix(k, 16).ok()).unwrap_or_else(|| legacy_known(h, v));
                f.push((h, fixture_merge(h, v, known)));
            }
        }
    }
    let homes: Vec<u32> = FIXTURE_PROPS.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|x| x.0).collect();
    let mut seen = Vec::new();
    for h in homes {
        if !seen.contains(&h) {
            seen.push(h);
            fixtures_to_extras(h);
        }
    }
}

/// The extras of the home the player is in, and of the sites he is near,
/// against the props made for them: missing ones asked, unwanted ones sent
/// away.
fn sync_extras(image: usize, s: &mut Rooms, me: [u64; 2], pos: [f32; 3], now: u64) {
    let home = crate::shopentry::inside_home();
    // A site's prop the game took (a pickup of the empire's pile: the game
    // deletes it) is gone: asked again if it is still wanted. Twice a second.
    {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        if now >= NEXT.load(Ordering::Relaxed) {
            NEXT.store(now + 500, Ordering::Relaxed);
            let sites: Vec<u32> = SITES.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|x| x.0).collect();
            for p in s.props.iter_mut().filter(|p| p.state == PropState::Made && p.extra.is_some_and(|k| sites.contains(&k))) {
                // SAFETY: on the rooms' script thread, as every call here.
                if unsafe { call(image + DOES_ENTITY_EXIST, &[p.entity[0], p.entity[1]]) }[0] & 0xff == 0 {
                    tracing::info!("rooms extras: site {:x?} prop {:#x} at ({:.2} {:.2} {:.2}) is gone (taken)", p.extra, p.model, p.at[0], p.at[1], p.at[2]);
                    p.state = PropState::Deleted;
                    p.until = now;
                }
            }
        }
    }
    let mut active: Vec<u32> = home.into_iter().collect();
    // The cruise ship's packs (gym, terrace) while he is in its rooms (run
    // 692: the sun deck's room was made with none of its grouped props).
    active.extend(cruise::extras_home());
    let near: Vec<u32> = SITES.lock().unwrap_or_else(|e| e.into_inner()).iter().filter(|x| ((x.1[0] - pos[0]).powi(2) + (x.1[1] - pos[1]).powi(2)).sqrt() < x.2).map(|x| x.0).collect();
    active.extend(near.iter().copied().filter(|k| Some(*k) != home));
    // An unsupported gym prop still exposes the game's interact prompt,
    // which can leave the script waiting for a map entity indefinitely.
    let mut want: Vec<(u32, Extra, u8)> = EXTRAS.lock().unwrap_or_else(|e| e.into_inner()).iter()
        .filter(|x| active.contains(&x.0))
        .flat_map(|x| x.2.iter().map(move |e| (x.0, *e, x.1)))
        .filter(|(_, e, channel)| *channel != 1 || gym_ready() || !gym_piece(e.model))
        .collect();
    // The editor owns the movable subset, including each preview. The rest
    // of the room (including the vault and all floors) keeps its normal diff.
    // SAFETY: called only from step on the game's live script thread.
    unsafe { furniture::sync(image, me, s, pos, now, home, &mut want) };
    // A failed island piece stays failed until the next visit. Do not submit
    // it every frame and starve the remaining structure of creation slots.
    let live = |p: &Prop| (matches!(p.state, PropState::Asked | PropState::Making | PropState::Made | PropState::Late)
        || (p.state == PropState::Failed && p.extra.is_some_and(islandclear::installation))) && p.until > now;
    let mut gone = 0;
    for p in s.props.iter_mut().filter(|p| p.extra.is_some() && p.furniture.is_none()) {
        if live(p) && !want.iter().any(|(k, w, _)| p.extra == Some(*k) && w.model == p.model && w.at == p.at) {
            p.until = now;
            gone += 1;
        }
    }
    let mut added = 0;
    for (k, w, channel) in &want {
        if !s.props.iter().any(|p| p.furniture.is_none() && p.extra == Some(*k) && live(p) && p.model == w.model && p.at == w.at) {
            let mut p = Prop::new(w.model, w.at, w.heading, w.nosnap, None, u64::MAX, now);
            p.extra = Some(*k);
            p.channel = *channel;
            p.tilt = w.tilt;
            s.props.push(p);
            added += 1;
        }
    }
    // The sites' props in the world, for their owners (the empire's piles).
    {
        let mut m = SITE_MADE.lock().unwrap_or_else(|e| e.into_inner());
        m.clear();
        for k in &near {
            m.push((*k, s.props.iter().filter(|p| p.extra == Some(*k) && p.state == PropState::Made && p.until > now).count()));
        }
    }
    if gone > 0 {
        s.props.retain(|p| p.state != PropState::Failed || p.until > now || !p.extra.is_some_and(islandclear::installation));
    }
    if gone + added > 0 {
        tracing::info!("rooms extras: home {home:x?}, sites {near:x?}: {added} asked, {gone} sent away ({} wanted)", want.len());
    }
}

#[derive(PartialEq, Clone, Copy, Debug)]
enum PropState {
    Asked,
    Making,
    /// Still being made 6 s on: the visit no longer waits for it, but its
    /// task stays pinned and polled (unpinned while the engine still works
    /// on it, the collector could free it under the native's later writes;
    /// run 141's kind of heap damage) and its result, if any, is placed or
    /// deleted (run 155: 23 of 28 props still loading after 6 s).
    Late,
    Made,
    Failed,
    Deleted,
}

/// The script thread the props are made and deleted on, its program and
/// the creation task index there.
#[derive(Clone, Copy)]
struct Maker {
    thread: u32,
    script: u32,
    token: u32,
    hash: u64,
    /// The program the creation runs as (the Native module).
    native: usize,
}

struct Rooms {
    maker: Option<Maker>,
    palmer: palmer::Dock,
    pet_search: staff::PetSearch,
    island: islandclear::Clearing,
    editor: furniture::Editor,
    handoff: Option<studio::Handoff>,
    next_scan: u64,
    props: Vec<Prop>,
    moving_weight: Option<gymmotion::Lift>,
    /// The room the props are for (index into the table), and its interior.
    room: Option<usize>,
    /// Counters over the run: made, failed, deleted, delete refused.
    made: u32,
    failed: u32,
    deleted: u32,
    refused: u32,
    cycles: u32,
    programs: Vec<usize>,
    /// LARP_ROOMS_PROBE (stage 3, home objects): the probes left, the one
    /// running and its world ms of start.
    probes: Vec<Probe>,
    probing: Option<(Probe, u64, u8)>,
    /// LARP_ROOMS_THREADS=<s>,...: the script threads seen in the hook in
    /// the last 3 s are logged then (which scripts run where the player is).
    threads_at: Vec<u64>,
    near_at: Vec<u64>,
    sets_at: Vec<u64>,
    pools_at: Option<u64>,
    try_at: Option<u64>,
    allsets_at: Option<u64>,
    interiors_at: Option<u64>,
    scout_look: Option<(u32, u64)>,
    /// Camera cuts (relative heading) then, 1 s on, a frame (None).
    scout_cams: Vec<(u64, Option<f32>)>,
    walls_at: Vec<u64>,
    set_shot: Option<u64>,
    /// LARP_ROOMS_VIEWS=<s>,<s>...: at each, six camera views round the
    /// player (0, 60 ... 300 relative), a frame of each.
    views_at: Vec<u64>,
    /// The player turned to a heading (the camera follows), then a frame.
    turns: Vec<(u64, Option<f32>)>,
    /// The world began with the player inside this home's room; when (ms)
    /// he is put at its door (0: done).
    began_in: Option<(usize, u64)>,
    /// LARP_ROOMS_PERCH=<prop index>,...@<s>: the player dropped onto those
    /// props one after another (collision test), then put back.
    perch: Option<(Vec<usize>, u64)>,
    perch_back: Option<(u64, usize)>,
    perch_home: Option<[f32; 4]>,
    /// LARP_ROOMS_SCOUT=<x>,<y>,<radius>,<max>@<s> (or <id>,<id>,...@<s>):
    /// interiors to visit (id, place), the next, when; the one pinned.
    scout: Option<(Vec<(u32, [f32; 3])>, usize, u64, Option<u32>)>,
    /// LARP_ROOMS_SETON=<interior hex>:<set hex>,...@<s>: entity sets turned on.
    seton: Option<(Vec<(u32, u32)>, u64)>,
    /// LARP_ROOMS_SETSTEP=<interior>:<set>,...@<s>: each set switched (off if
    /// on, on if off) one at a time for 4 s with a frame, then back.
    setstep: Option<(Vec<(u32, u32)>, u64, Option<(u32, u32, bool)>)>,
    /// LARP_ROOMS_IPL=<name>,...@<s>[@<s off>]: map data asked for (and let go).
    ipl: Option<(Vec<String>, u64, Option<u64>)>,
    table: Vec<Room>,
    /// When the player was last seen away from the room (ms).
    away_since: Option<u64>,
    /// Threads whose creations were refused at once (no owning instance).
    bad_threads: Vec<u32>,
    /// Maker threads found gone (IS_THREAD_ACTIVE false, or LARP_ROOMS_MAKER_DEAD):
    /// their props are taken over by the next maker.
    dead_threads: Vec<u32>,
    maker_checked: u64,
    maker_dead_at: Option<u64>,
    /// LARP_ROOMS_SAVE=<s>,...: the game asked to save; its status watched until.
    save_at: Vec<u64>,
    save_watch: u64,
    /// When the player came into the room he is in (ms).
    entered: u64,
    /// No more props are made this run (a task of the wrong type was seen).
    stopped: bool,
    /// The table guard refuses requests now (one log line per burst).
    guard_refusing: bool,
    /// The shell interior pinned for a room, and whether it was ready.
    pinned: Option<(usize, u32)>,
    ready: bool,
    /// Props asked to go: entity, model, when (checked 1.5 s later: the
    /// delete is not immediate, run 142).
    going: Vec<([u64; 2], u64, u64)>,
    /// The shell's own objects taken out (hide lines): handle and where it
    /// stood; put back on leaving.
    stripped: Vec<([u64; 2], [f32; 3])>,
    /// When the strip pass runs again (objects that stream in late).
    strip_at: Vec<u64>,
    /// When the room's interior was first seen ready on this visit (the map
    /// hides are made again until 10 s after it).
    ready_at: Option<u64>,
    /// LARP_ROOMS_CAM=1: when to turn the player and the camera to the room
    /// (a frame of it), and the frames after.
    cam_due: Option<u64>,
    cam_shots: Vec<u64>,
    /// The script camera made on the maker thread (0: none), and whether it
    /// is the one drawn.
    cam: i32,
    cam_on: bool,
    lift_cam: Option<i32>,
    /// LARP_ROOMS_ALONE: models shown one at a time (see `alone`).
    alone: Option<Alone>,
    /// LARP_ROOMS_SHOTS: script-camera frames (see `shots`).
    shots: Option<Shots>,
}

/// LARP_ROOMS_ALONE=<x>,<y>,<z>@<world s>/<s each> with
/// LARP_ROOMS_MODEL=<name>,...: each model made alone on the floor at the
/// spot, the player 0.85 m south of it facing north. 2.3 s on: the game's
/// loot target and the prop's loot and carry state, a frame (the game's
/// prompt shows on the HUD); a prop the game would let him take is marked
/// fully looted (and not carriable) and checked again 0.9 s later, a frame;
/// then a script-camera frame of it alone, close.
struct Alone {
    spot: [f32; 3],
    /// The props' heading (degrees; `<x>,<y>,<z>,<heading>`, else 30).
    heading: f32,
    start: u64,
    each: u64,
    models: Vec<(String, u64)>,
    next: usize,
    stage: u8,
}

/// LARP_ROOMS_SHOTS=<world s>/<s each>|<label>[@<world s>]:cx,cy,cz[,fov]>tx,ty,tz[>px,py,pz]|...:
/// the script camera at c pointed at t, a frame 1.5 s on. With p the player
/// stands there (seen, facing the camera's target); without, he is unseen
/// where he is. A shot starts `each` after the one before, or at its own
/// time. Before a gap, and after the last one, the game's camera and the
/// player are back.
struct Shots {
    studio: bool,
    /// Label, camera (place, fov), target, the player's place, start (world ms).
    list: Vec<(String, [f32; 4], [f32; 3], Option<[f32; 4]>, u64)>,
    each: u64,
    next: usize,
    asked: bool,
    /// The game's camera and the player back at this world ms (a gap after
    /// a frame; not in the frame's own tick: the capture takes a frame two
    /// frames after it is asked for, run 186).
    off_at: Option<u64>,
}

/// Models the game offered to the player as loot (`alone`): props of these
/// models from other modules (test_props) are not made.
static LOOTABLE: Mutex<Vec<u64>> = Mutex::new(Vec::new());

/// Props another module asks for once, kept to the end of the run (a test).
static TEST_PROPS: Mutex<Vec<Extra>> = Mutex::new(Vec::new());

/// The object pool: entities in it and its capacity.
fn object_pool(image: usize) -> Option<(usize, usize)> {
    let p = read_u64(image + OBJECT_POOL).and_then(|o| pool_from(OBJECT_POOL.0, o as usize))?;
    Some((live(&p).len(), p.capacity))
}

/// Entries of the title's script entity table the mod always leaves free
/// for the game (its own peds, vehicles and props: see INTERIORS.md, the
/// table's headroom runs). Every mod prop takes one entry; a request is
/// refused while it would leave fewer than this free. Other spawners of the
/// mod (photos, the bag) should use the same check (`script_pool`).
pub(crate) const RESERVE_FOR_GAME: i32 = 120;

/// The title's table of entities registered with scripts (free list at
/// title+0x7bc4fd8 [D: int14, FUN_140cb5900]: +0x08 entry size, +0x0c [G]
/// its capacity, +0x10 entries in use). Every prop the mod makes takes one;
/// when the free list is empty the title stops on an assert (run 179: 250
/// props made, then the trap at title+0xcb5a5b).
/// Whether one more script entity may be asked for now: the check every
/// spawner of the mod goes through (the rooms' maker has its own copy that
/// also counts its requests still out). True when the table cannot be read
/// (as before the guard) or `LARP_ROOMS_GUARD=0`.
pub(crate) fn spawn_allowed(image: usize) -> bool {
    if switch("LARP_ROOMS_GUARD").as_deref() == Some("0") {
        return true;
    }
    match script_pool(image) {
        Some((in_use, capacity)) if capacity > 0 => in_use < capacity as i32 - RESERVE_FOR_GAME,
        _ => true,
    }
}

pub(crate) fn script_pool(image: usize) -> Option<(i32, u32)> {
    let p = read_u64(image + Addr(0x7bc_4fd8))? as usize;
    let b = read(p, 0x40)?;
    Some((u32_at(&b, 0x10) as i32, u32_at(&b, 0x0c)))
}

/// Whether `alone` found the game offering this model as loot.
pub(crate) fn lootable(model: u64) -> bool {
    LOOTABLE.lock().unwrap_or_else(|e| e.into_inner()).contains(&model)
}

/// Props made once and kept to the end of the run (a test of another
/// module's layout, e.g. the stash's pile away from a home).
pub(crate) fn test_props(list: Vec<Extra>) {
    TEST_PROPS.lock().unwrap_or_else(|e| e.into_inner()).extend(list);
}

/// A model's box from GET_MODEL_DIMENSIONS: min and max corners about its
/// origin, or none if the answer is not a usable box.
///
/// # Safety
/// As `call`.
pub(crate) unsafe fn dims(image: usize, model: u64) -> Option<([f32; 3], [f32; 3])> {
    // Keep the furniture size limit independent from the survey.
    unsafe { measured_box(image, model, 30.0) }
}

/// # Safety
/// As for dims. The read-only model survey also measures large buildings.
unsafe fn measured_box(image: usize, model: u64, limit: f32) -> Option<([f32; 3], [f32; 3])> {
    let mut lo = [0u64; 4];
    let mut hi = [0u64; 4];
    // SAFETY: by contract; the native writes one vector into each buffer.
    unsafe { call(image + MODEL_DIMENSIONS, &[model, lo.as_mut_ptr() as u64, hi.as_mut_ptr() as u64]) };
    let (lo, hi) = (unplace(&lo), unplace(&hi));
    let ok = (0..3).all(|k| lo[k].is_finite() && hi[k].is_finite() && hi[k] - lo[k] > 0.002 && hi[k] - lo[k] < limit);
    ok.then_some((lo, hi))
}

/// A room: a shell (a place inside an interior the game has) and the props
/// that make it new. See `parse` for the text form.
#[derive(Clone, Debug)]
pub(crate) struct Room {
    pub(crate) name: String,
    /// The middle of the room and how far from it the player counts as in.
    pub(crate) at: [f32; 3],
    pub(crate) radius: f32,
    /// Model key, place, heading, and whether it stays where it is put
    /// (`nosnap`; else it is dropped onto the surface below).
    pub(crate) props: Vec<(u64, [f32; 3], f32, bool)>,
    /// Legacy layout flag. Deed ownership now controls guest removal.
    pub(crate) private: bool,
    /// The business this room is (business.rs key).
    pub(crate) business: Option<u32>,
    /// The mod-made home this room is (shopentry.rs WAYS key): its Hold Y
    /// door leads to `enter` (place, heading) instead of the way's own
    /// place inside, and the props are made before the player is moved.
    pub(crate) home: Option<u32>,
    pub(crate) enter: Option<[f32; 4]>,
    /// The shell's own objects hidden while the player is in (`hide <model>
    /// [radius]`: CREATE_MODEL_HIDE at the room's middle; REMOVE_MODEL_HIDE on
    /// leaving).
    pub(crate) hides: Vec<(u64, f32)>,
    /// `hide <model> <radius> map`: a map building's model (not in the
    /// object pool), hidden by CREATE_MODEL_HIDE instead.
    pub(crate) maphides: Vec<(u64, f32)>,
    /// `hide ... group <name>`: hidden only while the home has that group
    /// (a pack that takes a shell piece's place): model, radius, map, bit.
    pub(crate) group_hides: Vec<(u64, f32, bool, u8)>,
    /// The shell's entity sets switched while the player is in (`setoff
    /// <hash>` / `seton <hash>`), switched back on leaving.
    pub(crate) sets: Vec<(u32, bool)>,
}

/// The text table (LARP_ROOMS_FILE), one item per line, `#` comments:
/// ```text
/// room <name with no spaces> <x> <y> <z> <radius> [private]
/// prop <model key hex | model name> <x> <y> <z> <heading degrees> [nosnap]
/// ```
/// A model is its 64-bit key (MurmurHash3_x64_128 low half, seed 0, of the
/// lower-cased name) or its name, hashed here.
/// A `prop` belongs to the `room` above it. Places are world places.
pub(crate) fn parse(text: &str) -> Vec<Room> {
    let mut rooms: Vec<Room> = Vec::new();
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        let w: Vec<&str> = line.split_whitespace().collect();
        let f = |i: usize| w.get(i).and_then(|v| v.parse::<f32>().ok());
        match w.first().copied() {
            Some("room") => {
                if let (Some(name), Some(x), Some(y), Some(z), Some(r)) = (w.get(1), f(2), f(3), f(4), f(5)) {
                    // Then, in any order: `private`, `home <key hex>`,
                    // `enter <x> <y> <z> <heading>`.
                    let mut room = Room { name: name.replace('_', " "), at: [x, y, z], radius: r, props: Vec::new(), private: false, business: None, home: None, enter: None, hides: Vec::new(), maphides: Vec::new(), group_hides: Vec::new(), sets: Vec::new() };
                    let mut k = 6;
                    while k < w.len() {
                        match w[k] {
                            "private" => room.private = true,
                            "business" => {
                                room.business = w.get(k + 1).and_then(|v| hexnum(v)).map(|v| v as u32);
                                k += 1;
                            }
                            "home" => {
                                room.home = w.get(k + 1).and_then(|v| hexnum(v)).map(|v| v as u32);
                                k += 1;
                            }
                            "enter" => {
                                if let (Some(a), Some(b), Some(c), Some(d)) = (f(k + 1), f(k + 2), f(k + 3), f(k + 4)) {
                                    room.enter = Some([a, b, c, d]);
                                }
                                k += 4;
                            }
                            _ => {}
                        }
                        k += 1;
                    }
                    rooms.push(room);
                }
            }
            Some(kind @ ("setoff" | "seton")) => {
                if let (Some(room), Some(h)) = (rooms.last_mut(), w.get(1).and_then(|v| hexnum(v))) {
                    room.sets.push((h as u32, kind == "seton"));
                }
            }
            Some("hide") => {
                let model = w.get(1).and_then(|m| if m.starts_with("0x") { hexnum(m) } else { Some(mm3(&m.to_ascii_lowercase())) });
                if let (Some(room), Some(model)) = (rooms.last_mut(), model) {
                    let r = f(2).unwrap_or(room.radius);
                    let map = w[2..].contains(&"map");
                    let group = w.iter().position(|t| *t == "group").and_then(|i| w.get(i + 1)).and_then(|g| group_bit(g));
                    match group {
                        Some(b) => room.group_hides.push((model, r, map, b)),
                        None if map => room.maphides.push((model, r)),
                        None => room.hides.push((model, r)),
                    }
                }
            }
            Some("prop") => {
                let model = w.get(1).and_then(|m| if m.starts_with("0x") { hexnum(m) } else { Some(mm3(&m.to_ascii_lowercase())) });
                if let (Some(room), Some(model), Some(x), Some(y), Some(z), Some(h)) = (rooms.last_mut(), model, f(2), f(3), f(4), f(5)) {
                    let nosnap = w[6..].contains(&"nosnap");
                    let group = FixtureRule::parse(&w[6..]);
                    match (group, room.home) {
                        // A switchable fixture of a home: made as an extra.
                        (Some(b), Some(home)) => FIXTURE_PROPS.lock().unwrap_or_else(|e| e.into_inner()).push((home, b, Extra { model, at: [x, y, z], heading: h, nosnap, tilt: 0.0 })),
                        _ => room.props.push((model, [x, y, z], h, nosnap)),
                    }
                }
            }
            _ => {}
        }
    }
    rooms
}

/// MurmurHash3_x64_128 (Austin Appleby, public domain), seed 0: the low 64
/// bits, the title's model key of a (lower-cased) name. Written here from
/// the algorithm; checked against keys the game uses (prop_am_tv_04a
/// 0x5e8929157760868e).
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
    let d = text.as_bytes();
    let (mut h1, mut h2) = (0u64, 0u64);
    let blocks = d.len() / 16;
    let word = |b: &[u8]| b.iter().rev().fold(0u64, |a, &x| a << 8 | u64::from(x));
    for i in 0..blocks {
        let k1 = word(&d[i * 16..i * 16 + 8]).wrapping_mul(C1).rotate_left(31).wrapping_mul(C2);
        h1 ^= k1;
        h1 = h1.rotate_left(27).wrapping_add(h2).wrapping_mul(5).wrapping_add(0x52dc_e729);
        let k2 = word(&d[i * 16 + 8..i * 16 + 16]).wrapping_mul(C2).rotate_left(33).wrapping_mul(C1);
        h2 ^= k2;
        h2 = h2.rotate_left(31).wrapping_add(h1).wrapping_mul(5).wrapping_add(0x3849_5ab5);
    }
    let tail = &d[blocks * 16..];
    if tail.len() > 8 {
        h2 ^= word(&tail[8..]).wrapping_mul(C2).rotate_left(33).wrapping_mul(C1);
    }
    if !tail.is_empty() {
        h1 ^= word(&tail[..tail.len().min(8)]).wrapping_mul(C1).rotate_left(31).wrapping_mul(C2);
    }
    h1 ^= d.len() as u64;
    h2 ^= d.len() as u64;
    h1 = h1.wrapping_add(h2);
    h2 = h2.wrapping_add(h1);
    h1 = fmix(h1);
    h2 = fmix(h2);
    h1.wrapping_add(h2)
}

static STATE: Mutex<Option<Rooms>> = Mutex::new(None);
static STARTED: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
static BUSY: AtomicBool = AtomicBool::new(false);
static OFF: AtomicBool = AtomicBool::new(false);
static NEXT_MS: AtomicU64 = AtomicU64::new(0);
// A different script can claim every regular room scan. Reserve just
// the next maker callback for a missed production patrol in that case.
static PATROL_THREAD: AtomicU32 = AtomicU32::new(0);

// The title can skip PLAYER_PED_ID while still reading world entities.
// Cover active voyages and island walks only. Never tick the shop or
// create entities from this path. Both callers use the same frame ID.
static SHIP_UNTIL: AtomicU64 = AtomicU64::new(0);

static STOP_READS_UNTIL: AtomicU64 = AtomicU64::new(0);
struct ShipReads {
    image: usize,
    regular: [usize; 8],
    stops: [usize; 7],
    voyage: [usize; 12],
}
static SHIP_READS: std::sync::OnceLock<ShipReads> = std::sync::OnceLock::new();

/// # Safety
/// On the original game script thread, after its native handler returns.
pub(crate) unsafe fn ship_poll(handler: usize) {
    let until = SHIP_UNTIL.load(Ordering::Relaxed);
    let courier = islandcouriers::active();
    let extra = STOP_READS_UNTIL.load(Ordering::Relaxed);
    if until == 0 && extra == 0 && !courier { return; }
    let Some(reads) = SHIP_READS.get() else { return };
    let image = reads.image;
    if handler == 0 || OFF.load(Ordering::Relaxed) { return; }
    let regular = reads.regular.contains(&handler);
    // On a live voyage the engine can skip every ordinary entity read
    // for a frame. Use the same passive callbacks as a planted passenger,
    // even on native floors. rig_frame still accepts each frame ID once.
    let voyage_only = !regular && !reads.stops.contains(&handler);
    if voyage_only && (until == 0 || !reads.voyage.contains(&handler)) { return; }
    let Some(start) = STARTED.get() else { return };
    let now = start.elapsed().as_millis() as u64;
    if extra != 0 && now > extra {
        let _ = STOP_READS_UNTIL.compare_exchange(extra, 0, Ordering::Relaxed, Ordering::Relaxed);
    }
    if courier && regular {
        unsafe { islandcouriers::frame(image, now) };
    }
    if now <= until || (!voyage_only && now <= extra) {
        unsafe { stretch::rig_frame(image, now, true) };
    } else if until != 0 {
        // A new voyage may already have refreshed the deadline.
        let _ = SHIP_UNTIL.compare_exchange(until, 0, Ordering::Relaxed, Ordering::Relaxed);
    }
}

/// On every call of the shop's PLAYER_PED_ID hook (a script thread, inside
/// a native call); `handler` is PLAYER_PED_ID's own.
pub(crate) fn tick(image: usize, handler: usize) {
    if OFF.load(Ordering::Relaxed) || image == 0 || handler == 0 {
        return;
    }
    let now = STARTED.get_or_init(Instant::now).elapsed().as_millis() as u64;
    // SAFETY: on the current script callback, before maker-thread throttling.
    unsafe { palmer::compound_tick(image, handler, now) };
    // The thread census sees every call (not only one per 100 ms).
    if CENSUS.load(Ordering::Relaxed) {
        // SAFETY: two argument-less natives on the hook's script thread.
        let thread = unsafe { call(image + THREAD_ID, &[]) }[0] as u32;
        let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(e) = seen.get_mut(&thread) {
            e.2 = now;
        } else {
            let script = unsafe { call(image + SCRIPT_HASH, &[]) }[0] as u32;
            seen.insert(thread, (script, now, now));
        }
    }
    // The cruise ship rig's ship follows its boat on every call (shopstretch.rs).
    // SAFETY: on the hook's script thread inside a native call.
    unsafe { stretch::rig_frame(image, now, false) };
    // The hands animate faster than the 100 ms room scan.
    // SAFETY: the same live script callback as the ship rig.
    unsafe { furniture::frame(image, now) };
    unsafe { gymmotion::frame(image, now) };
    unsafe { islandcouriers::frame(image, now) };
    // The lot test's walk (shoplottest.rs; nothing without LARP_LOT_TEST).
    // SAFETY: as above.
    unsafe { lottest::frame(image, now) };
    if now < NEXT_MS.load(Ordering::Relaxed) {
        let wanted = PATROL_THREAD.load(Ordering::Relaxed);
        if wanted != 0 && !BUSY.load(Ordering::Relaxed) && image + THREAD_ID != 0
            && image + GET_ENTITY_COORDS != 0 && larp_hle::settings::shop::world_ms().is_some() {
            // SAFETY: validate the executing script, re-read the current
            // player and position here, and never retain a handle between worlds.
            unsafe {
                if call(image + THREAD_ID, &[])[0] as u32 == wanted
                    && let Ok(mut guard) = STATE.try_lock()
                    && let Some(s) = guard.as_mut()
                    && s.maker.is_some_and(|m| m.thread == wanted)
                    && PATROL_THREAD.compare_exchange(wanted, 0, Ordering::Relaxed, Ordering::Relaxed).is_ok() {
                    let h = call(handler, &[]);
                    let me = [h[0], h[1]];
                    if me != [0; 2] {
                        let pos = unplace(&call(image + GET_ENTITY_COORDS, &[me[0], me[1], 1]));
                        s.palmer.tick(image, me, pos, now);
                    }
                }
            }
        }
        return;
    }
    if BUSY.swap(true, Ordering::Acquire) { return; }
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        let table = table().to_vec();
        let s = Rooms {
            maker: None,
            palmer: palmer::Dock::default(),
            pet_search: staff::PetSearch::default(),
            island: islandclear::Clearing::default(),
            editor: furniture::Editor::default(),
            handoff: studio::Handoff::requested(),
            next_scan: 0,
            props: Vec::new(),
            moving_weight: None,
            room: None,
            made: 0,
            failed: 0,
            deleted: 0,
            refused: 0,
            cycles: 0,
            programs: Vec::new(),
            threads_at: times("LARP_ROOMS_THREADS"),
            probes: probes(),
            probing: None,
            near_at: times("LARP_ROOMS_NEAR"),
            sets_at: times("LARP_ROOMS_SETS"),
            pools_at: times("LARP_ROOMS_POOLS").first().copied(),
            try_at: times("LARP_ROOMS_TRY").first().copied(),
            allsets_at: times("LARP_ROOMS_ALLSETS").first().copied(),
            interiors_at: times("LARP_ROOMS_INTERIORS").first().copied(),
            scout_look: None,
            scout_cams: Vec::new(),
            walls_at: times("LARP_ROOMS_WALLS"),
            set_shot: None,
            views_at: times("LARP_ROOMS_VIEWS"),
            turns: Vec::new(),
            began_in: None,
            perch: switch("LARP_ROOMS_PERCH").and_then(|v| {
                let (list, at) = v.rsplit_once('@')?;
                Some((list.split(',').filter_map(|x| x.trim().parse().ok()).collect(), (at.trim().parse::<f64>().ok()? * 1000.0) as u64))
            }),
            perch_back: None,
            perch_home: None,
            scout: None,
            setstep: switch("LARP_ROOMS_SETSTEP").and_then(|v| {
                let (list, at) = v.rsplit_once('@')?;
                let sets = list.split(',').filter_map(|p| p.split_once(':').and_then(|(a, b)| Some((hexnum(a)? as u32, hexnum(b)? as u32)))).collect();
                Some((sets, (at.trim().parse::<f64>().ok()? * 1000.0) as u64, None))
            }),
            seton: switch("LARP_ROOMS_SETON").and_then(|v| {
                let (list, at) = v.rsplit_once('@')?;
                if list.trim() == "auto" {
                    return Some((Vec::new(), (at.trim().parse::<f64>().ok()? * 1000.0) as u64));
                }
                let sets = list.split(',').filter_map(|p| p.split_once(':').and_then(|(a, b)| Some((hexnum(a)? as u32, hexnum(b)? as u32)))).collect();
                Some((sets, (at.trim().parse::<f64>().ok()? * 1000.0) as u64))
            }),
            ipl: switch("LARP_ROOMS_IPL").and_then(|v| {
                let mut it = v.split('@');
                let names: Vec<String> = it.next()?.split(',').map(|n| n.trim().to_owned()).filter(|n| !n.is_empty()).collect();
                let on = (it.next()?.trim().parse::<f64>().ok()? * 1000.0) as u64;
                let off = it.next().and_then(|t| t.trim().parse::<f64>().ok()).map(|t| (t * 1000.0) as u64);
                Some((names, on, off))
            }),
            table,
            away_since: None,
            bad_threads: Vec::new(),
            dead_threads: Vec::new(),
            maker_checked: 0,
            maker_dead_at: times("LARP_ROOMS_MAKER_DEAD").first().copied(),
            save_at: times("LARP_ROOMS_SAVE"),
            save_watch: 0,
            entered: 0,
            stopped: false,
            guard_refusing: false,
            pinned: None,
            ready: false,
            going: Vec::new(),
            stripped: Vec::new(),
            strip_at: Vec::new(),
            ready_at: None,
            cam_due: None,
            cam_shots: Vec::new(),
            cam: 0,
            cam_on: false,
            lift_cam: None,
            alone: alone_switch(),
            shots: shots_switch(),
        };
        let any = s.alone.is_some() || s.shots.is_some() || !s.probes.is_empty() || switch("LARP_ROOMS_FIND").is_some() || s.ipl.is_some() || s.setstep.is_some() || !s.views_at.is_empty() || !s.turns.is_empty() || !s.walls_at.is_empty() || s.interiors_at.is_some() || switch("LARP_ROOMS_SCOUT").is_some() || s.allsets_at.is_some() || s.seton.is_some() || !s.table.is_empty() || !s.near_at.is_empty() || !s.sets_at.is_empty() || s.pools_at.is_some() || s.try_at.is_some() || switch("LARP_ROOMS_TYPES").is_some() || switch("LARP_ROOMS_WATCH").is_some();
        if !any {
            OFF.store(true, Ordering::Relaxed);
            drop(guard);
            BUSY.store(false, Ordering::Release);
            return;
        }
        tracing::info!(
            "rooms: on: {} rooms ({}), pools {:?}, near {:?}, sets {:?}, try {:?} (ms after the hook's first call)",
            s.table.len(),
            s.table.iter().map(|r| format!("{} with {} props", r.name, r.props.len())).collect::<Vec<_>>().join(", "),
            s.pools_at,
            s.near_at,
            s.sets_at,
            s.try_at
        );
        *guard = Some(s);
    }
    if let Some(s) = guard.as_mut() {
        // SAFETY: on the hook's script thread inside a native call; the
        // natives are this build's and take these cells.
        let busy_thread = unsafe { step(image, handler, s, now) };
        // Resume normal scans immediately when a preview needs a maker
        // thread. Editor-only ticks must never postpone the next room scan.
        if busy_thread {
            s.next_scan = 0;
        }
        NEXT_MS.store(next_tick(now, s.next_scan, s.editor.active()), Ordering::Relaxed);
    }
    drop(guard);
    BUSY.store(false, Ordering::Release);
}

/// The room table, read once (LARP_ROOMS_FILE, else the built-in one;
/// empty with LARP_ROOMS=0).
fn table() -> &'static [Room] {
    static TABLE: std::sync::OnceLock<Vec<Room>> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        if switch("LARP_ROOMS").as_deref() == Some("0") {
            return Vec::new();
        }
        FIXTURE_PROPS.lock().unwrap_or_else(|e| e.into_inner()).clear();
        let rooms = match switch("LARP_ROOMS_FILE") {
            Some(path) => std::fs::read_to_string(&path).map(|t| parse(&t)).unwrap_or_else(|e| {
                tracing::warn!("rooms: {path} cannot be read: {e}");
                Vec::new()
            }),
            None => parse(BUILT_IN),
        };
        // A macaw and its side table share one purchase bit and one position.
        // Register it here so normal fixture swaps and room exits handle it.
        if let Some(bit) = group_bit("pet:macaw") {
            let mut props = FIXTURE_PROPS.lock().unwrap_or_else(|e| e.into_inner());
            for (home, stand) in staff::macaw_stands() {
                if rooms.iter().any(|room| room.home == Some(home)) {
                    props.push((home, FixtureRule { bit, installed: true }, stand));
                }
            }
        }
        // Apply the saved fixture flags.
        let homes: Vec<u32> = FIXTURE_PROPS.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|x| x.0).collect();
        let mut seen = Vec::new();
        for h in homes {
            if !seen.contains(&h) {
                seen.push(h);
                fixtures_to_extras(h);
            }
        }
        tracing::info!("rooms fixtures: {} switchable props in {} homes (sold: {FIXTURES_SOLD})", FIXTURE_PROPS.lock().unwrap_or_else(|e| e.into_inner()).len(), seen.len());
        rooms
    })
}

/// For shopentry.rs: the place inside a mod-made home whose room is in the
/// table (`room ... home <key> enter x y z h`), in place of the way's own.
pub(crate) fn home_inside(key: u32) -> Option<[f32; 4]> {
    table().iter().find(|r| r.home == Some(key)).and_then(|r| r.enter)
}

/// For shopentry.rs: the player has asked to go into home `key`: its room's
/// props are made now, before he is moved (no props appear in his view).
pub(crate) fn prepare(key: u32) {
    if let Some(i) = table().iter().position(|r| r.home == Some(key)) {
        *PREPARE.lock().unwrap_or_else(|e| e.into_inner()) = Some((i, None));
        tracing::info!("rooms: {} to be made for its door", table()[i].name);
    }
}

/// Drop only the timed-out door request. Another room may have been requested since.
pub(crate) fn cancel_prepare(key: u32) {
    let mut prep = PREPARE.lock().unwrap_or_else(|e| e.into_inner());
    if prep.is_some_and(|(i, _)| table().get(i).and_then(|r| r.home) == Some(key)) {
        *prep = None;
    }
}

/// For shopcruise.rs: room `name` of the table is to be made now (the cruise
/// ship's rooms share one home key, so they are asked for by name).
pub(crate) fn prepare_room(name: &str) {
    if let Some(i) = table().iter().position(|r| r.name == name) {
        *PREPARE.lock().unwrap_or_else(|e| e.into_inner()) = Some((i, None));
        tracing::info!("rooms: {name} to be made (cruise ship)");
    }
}

/// For shopentry.rs: whether home `key`'s room is ready (its props made or
/// given up); true for a home with no room.
pub(crate) fn prepared(key: u32) -> bool {
    let Some(i) = table().iter().position(|r| r.home == Some(key)) else { return true };
    READY_ROOM.load(Ordering::Relaxed) == i as u64 + 1
}

/// A room asked for by its door (index, when the making began).
static PREPARE: Mutex<Option<(usize, Option<u64>)>> = Mutex::new(None);
/// The room whose props are all made or given up (index + 1; 0 none).
static READY_ROOM: AtomicU64 = AtomicU64::new(0);

/// The rooms the mod makes (built in; LARP_ROOMS_FILE replaces them).
/// A stage 3 probe: where the player stands, the point he turns to face,
/// a label, and its world start (ms).
#[derive(Clone)]
struct Probe {
    label: String,
    at: [f32; 3],
    face: [f32; 3],
    start: u64,
}

// A 180 degree test heading came back as 4.07 rad and a 90 degree
// heading as 2.04. Use radians for calibrated doorway walking trials.
fn probe_heading(face: [f32; 3], at: [f32; 3]) -> f32 {
    let h = (-(face[0] - at[0])).atan2(face[1] - at[1]).rem_euclid(std::f32::consts::TAU);
    if switch("LARP_PROBE_RADIANS").as_deref() == Some("1") { h } else { h.to_degrees() }
}

/// LARP_ROOMS_PROBE=<world s of the first>/<seconds each>|<label>[@<world s>]:x,y,z>fx,fy,fz|...
/// Each probe: the player put at x,y,z and turned to face fx,fy,fz; 2 s on
/// and 5 s on the interaction target, health, clock and scenario use are
/// logged with a frame (an input script can press a button between them).
fn probes() -> Vec<Probe> {
    let Some(v) = switch("LARP_ROOMS_PROBE") else { return Vec::new() };
    // ('|' between probes: the run scripts split their settings on ';'.)
    let mut parts = v.split(['|', ';']);
    let head = parts.next().unwrap_or("");
    let (first, each) = head.split_once('/').unwrap_or((head, "8"));
    let (Ok(first), Ok(each)) = (first.trim().parse::<f64>(), each.trim().parse::<f64>()) else { return Vec::new() };
    let num = |t: &str| -> Option<[f32; 3]> {
        let v: Vec<f32> = t.split(',').filter_map(|x| x.trim().parse().ok()).collect();
        (v.len() == 3).then(|| [v[0], v[1], v[2]])
    };
    parts
        .enumerate()
        .filter_map(|(k, p)| {
            let (label, rest) = p.split_once(':')?;
            let (a, f) = rest.split_once('>')?;
            // `label@<world s>`: its own start; else the next slot.
            let (label, start) = match label.split_once('@') {
                Some((l, t)) => (l, t.trim().parse::<f64>().ok()?),
                None => (label, first + k as f64 * each),
            };
            Some(Probe { label: label.trim().to_owned(), at: num(a)?, face: num(f)?, start: (start * 1000.0) as u64 })
        })
        .collect()
}

fn scenario_test() -> bool {
    switch("LARP_ROOMS_ALONE_SCENARIO").as_deref() == Some("1")
}

fn alone_switch() -> Option<Alone> {
    let v = switch("LARP_ROOMS_ALONE")?;
    let (at, when) = v.split_once('@')?;
    let (start, each) = when.split_once('/').unwrap_or((when, "5"));
    let p: Vec<f32> = at.split(',').filter_map(|x| x.trim().parse().ok()).collect();
    let models: Vec<(String, u64)> = switch("LARP_ROOMS_MODEL")?.split(',').map(|m| m.trim().to_ascii_lowercase()).filter(|m| !m.is_empty()).map(|m| (m.clone(), if m.starts_with("0x") { hexnum(&m).unwrap_or(0) } else { mm3(&m) })).collect();
    (p.len() >= 3 && !models.is_empty()).then(|| Alone {
        spot: [p[0], p[1], p[2]],
        heading: p.get(3).copied().unwrap_or(30.0),
        start: (start.trim().parse::<f64>().unwrap_or(30.0) * 1000.0) as u64,
        each: (each.trim().parse::<f64>().unwrap_or(5.0) * 1000.0) as u64,
        models,
        next: 0,
        stage: 0,
    })
}

fn shots_switch() -> Option<Shots> {
    if let Some(shots) = studio::schedule() { return Some(shots); }
    let v = switch("LARP_ROOMS_SHOTS")?;
    let mut parts = v.split('|');
    let head = parts.next()?;
    let (start, each) = head.split_once('/').unwrap_or((head, "3.5"));
    let num = |t: &str| -> Vec<f32> { t.split(',').filter_map(|x| x.trim().parse().ok()).collect() };
    let each = (each.trim().parse::<f64>().unwrap_or(3.5) * 1000.0) as u64;
    let mut at_ms = (start.trim().parse::<f64>().ok()? * 1000.0) as u64;
    let mut list = Vec::new();
    for (k, p) in parts.enumerate() {
        let Some((label, rest)) = p.split_once(':') else { continue };
        let (label, own) = match label.split_once('@') {
            Some((l, t)) => (l, t.trim().parse::<f64>().ok().map(|t| (t * 1000.0) as u64)),
            None => (label, None),
        };
        at_ms = own.unwrap_or(if k == 0 { at_ms } else { at_ms + each });
        let mut it = rest.split('>');
        let (Some(c), Some(t)) = (it.next().map(num), it.next().map(num)) else { continue };
        // (The player's place, and a heading as a fourth number: else he faces
        // the camera.)
        let player = it.next().map(num).filter(|v| v.len() == 3 || v.len() == 4).map(|v| [v[0], v[1], v[2], v.get(3).copied().unwrap_or(f32::NAN)]);
        if c.len() >= 3 && t.len() == 3 {
            list.push((label.trim().to_owned(), [c[0], c[1], c[2], c.get(3).copied().unwrap_or(55.0)], [t[0], t[1], t[2]], player, at_ms));
        }
    }
    (!list.is_empty()).then_some(Shots { list, each, next: 0, asked: false, off_at: None, studio: false })
}

/// The script camera at `from` pointed at `at`, drawn (made once, on the
/// maker thread). False if this script may own nothing.
///
/// # Safety
/// As `call`, on the maker thread.
unsafe fn cam_point(image: usize, s: &mut Rooms, from: [f32; 3], at: [f32; 3], fov: f32) -> bool {
    // SAFETY: by contract, throughout.
    unsafe {
        if s.cam == 0 {
            let mut owner = 0u32;
            let get_owner: extern "win64" fn(*mut u32) = std::mem::transmute(image + SCRIPT_OWNER);
            get_owner(&mut owner);
            if owner == 0 {
                tracing::warn!("rooms camera: this script may own nothing (owner id 0): no camera");
                return false;
            }
            let cam = call(image + CREATE_CAMERA, &[SCRIPTED_CAMERA, 1])[0] as i32;
            if cam == 0 || cam == -1 {
                tracing::warn!("rooms camera: CREATE_CAMERA gave {cam}");
                return false;
            }
            s.cam = cam;
            tracing::info!("rooms camera: script camera {cam} made");
        }
        let c = s.cam as u64;
        let (q, t) = (place(from), place(at));
        call(image + SET_CAM_COORD, &[c, q[0], q[1], 0]);
        call(image + POINT_CAM_AT_COORD, &[c, t[0], t[1]]);
        call(image + SET_CAM_FOV, &[c, u64::from(fov.to_bits())]);
        call(image + SET_CAM_ACTIVE, &[c, 1]);
        if !s.cam_on {
            call(image + RENDER_SCRIPT_CAMS, &[1, 0, 0, 1, 0, 0]);
            s.cam_on = true;
        }
        true
    }
}

/// The bed's set camera while he lies (shophome.rs): drawn while wanted, the
/// game's own camera back after (not while a test's shots hold the camera).
///
/// # Safety
/// As `call`, on the maker thread.
unsafe fn bed_camera(image: usize, s: &mut Rooms) {
    static SHOWN: AtomicBool = AtomicBool::new(false);
    if s.shots.is_some() {
        return;
    }
    // SAFETY: by contract.
    unsafe {
        match crate::shophome::bed_camera() {
            Some((tries, at)) => {
                if !SHOWN.swap(true, Ordering::Relaxed) {
                    // The first place with 2 m clear to where it looks; else the
                    // clearest, 0.3 m short of what it meets (a wall).
                    let mut best = (tries[0], -1.0f32);
                    for (k, t) in tries.iter().enumerate() {
                        let full = dist(at, *t);
                        let clear = ray(image, at, *t, 1).map_or(full, |(d, _)| d);
                        tracing::info!("home camera: place {k} clear {clear:.2} of {full:.2} m");
                        if clear >= full - 0.05 || clear >= 2.0 {
                            let f = if clear >= full - 0.05 { 1.0 } else { (clear - 0.3) / full };
                            best = ([at[0] + (t[0] - at[0]) * f, at[1] + (t[1] - at[1]) * f, at[2] + (t[2] - at[2]) * f], clear);
                            break;
                        }
                        if clear > best.1 {
                            let f = ((clear - 0.3) / full).max(0.2);
                            best = ([at[0] + (t[0] - at[0]) * f, at[1] + (t[1] - at[1]) * f, at[2] + (t[2] - at[2]) * f], clear);
                        }
                    }
                    // Cut short by a wall: higher (at most 0.6 m) rather than close.
                    let mut from = best.0;
                    let full0 = dist(at, tries[0]);
                    if best.1 < full0 - 0.05 {
                        let up = [from[0], from[1], from[2] + 0.6];
                        let clear_up = ray(image, from, up, 1).map_or(0.6, |(d, _)| d);
                        from[2] += (clear_up - 0.2).clamp(0.0, 0.6);
                    }
                    let ok = cam_point(image, s, from, at, 64.0);
                    tracing::info!("home camera: the bed's set camera at ({:.2} {:.2} {:.2}) looking at ({:.2} {:.2} {:.2}): {ok}", from[0], from[1], from[2], at[0], at[1], at[2]);
                }
            }
            None => {
                if SHOWN.swap(false, Ordering::Relaxed) {
                    cam_off(image, s);
                    tracing::info!("home camera: the game's camera back");
                }
            }
        }
    }
}

/// The game's own camera drawn again (the script camera kept for later).
///
/// # Safety
/// As `call`, on the maker thread.
unsafe fn cam_off(image: usize, s: &mut Rooms) {
    if s.cam_on {
        // SAFETY: by contract.
        unsafe { call(image + RENDER_SCRIPT_CAMS, &[0, 0, 0, 1, 0, 0]) };
        s.cam_on = false;
    }
}

/// What the game offers the player as loot now, and how it sees `entity`.
///
/// # Safety
/// As `call`.
unsafe fn loot_state(image: usize, me: [u64; 2], entity: [u64; 2]) -> (bool, String) {
    // SAFETY: by contract, throughout.
    unsafe {
        let t = call(image + LOOTING_TARGET, &[me[0], me[1]]);
        let target = [t[0], t[1]];
        let target_model = if target != [0; 2] && call(image + DOES_ENTITY_EXIST, &[target[0], target[1]])[0] & 0xff != 0 { call(image + GET_ENTITY_MODEL, &[target[0], target[1]])[0] } else { 0 };
        let mut it = [[0u64; 2]; 2];
        let i0 = call(image + INTERACTION_TARGET, &[0, it[0].as_mut_ptr() as u64, 0, 1])[0] & 0xff;
        let i1 = call(image + INTERACTION_TARGET, &[0, it[1].as_mut_ptr() as u64, 1, 1])[0] & 0xff;
        let (carriable, state, looted, heading) = if entity != [0; 2] {
            (
                call(image + IS_CARRIABLE, &[entity[0], entity[1]])[0] & 0xff,
                call(image + CARRIABLE_STATE, &[entity[0], entity[1]])[0] as i64,
                call(image + IS_FULLY_LOOTED, &[entity[0], entity[1]])[0] & 0xff,
                f32::from_bits(call(image + GET_ENTITY_HEADING, &[entity[0], entity[1]])[0] as u32),
            )
        } else {
            (0, 0, 0, 0.0)
        };
        let ours = entity != [0; 2] && target == entity;
        (
            ours,
            format!(
                "loot target {target:x?} model {target_model:#x} (ours {ours}); interaction targets {i0} {:x?} / {i1} {:x?}; ours: carriable {carriable} state {state} fully looted {looted} heading reads {heading:.3}",
                it[0], it[1]
            ),
        )
    }
}

/// Every item of `inventory` but cash and garages, by id with its count
/// (three levels down from the top item; the census's diff).
///
/// # Safety
/// As `call`.
unsafe fn held_items(image: usize, inventory: u32) -> Vec<(u32, i64)> {
    // SAFETY: by contract.
    unsafe {
        let mut out: Vec<(u32, i64)> = Vec::new();
        let Some(top) = crate::shopmoney::top_item(image, inventory) else { return out };
        let mut stack = vec![(top, 0usize)];
        while let Some((g, depth)) = stack.pop() {
            for c in crate::shop::children(image, inventory, g) {
                if c.id == 0x7c40_7083 {
                    continue;
                }
                match out.iter_mut().find(|x| x.0 == c.id) {
                    Some(x) => x.1 += c.count,
                    None => out.push((c.id, c.count)),
                }
                if depth < 3 && !crate::shop::is_garage_item(c.id) {
                    stack.push((c.guid, depth + 1));
                }
            }
        }
        out.sort_unstable();
        out
    }
}

/// INVENTORY_ID_FROM_PED (ped 2 cells) -> the ped's inventory (the census
/// logs what the player carries).
const ALONE_INVENTORY_ID_FROM_PED: Addr = Addr(0x3e8_a2d0);

/// LARP_ROOMS_ALONE, on the maker thread (see `Alone`).
///
/// # Safety
/// As `call`, on the maker thread.
unsafe fn alone(image: usize, me: [u64; 2], s: &mut Rooms, now: u64, world: u64) {
    let Some(a) = s.alone.as_ref() else { return };
    let k = a.next;
    let Some((name, model)) = a.models.get(k).cloned() else {
        if a.stage != 9 {
            // SAFETY: by contract.
            unsafe { cam_off(image, s) };
            let list = LOOTABLE.lock().unwrap_or_else(|e| e.into_inner()).clone();
            tracing::info!("rooms alone: done; offered as loot: {list:x?}");
            if let Some(a) = s.alone.as_mut() {
                a.stage = 9;
            }
        }
        return;
    };
    let (spot, t0, stage) = (a.spot, a.start + k as u64 * a.each, a.stage);
    // The stages at parts of the slot (percent): made (the player held 2.5 m
    // off: run 176 put him onto a treadmill whose size was not known yet),
    // the player put beside it from its box, a look, a look after the input
    // script's Y (at about 56 %), the scenario (if asked), a look after it,
    // the close camera, its frame, the game's camera back.
    let each = a.each;
    const DUE: [u64; 9] = [0, 30, 50, 62, 66, 80, 84, 92, 97];
    if world < t0 + each * DUE[stage as usize] / 100 {
        return;
    }
    let ours = s.props.iter().find(|p| p.room.is_none() && p.extra.is_none() && p.model == model && p.state == PropState::Made).map(|p| p.entity);
    let look = |label: &str| {
        let e = ours.unwrap_or([0; 2]);
        // SAFETY: by contract.
        unsafe {
            let (offered, text) = loot_state(image, me, e);
            let h = f32::from_bits(call(image + GET_ENTITY_HEADING, &[me[0], me[1]])[0] as u32);
            let scenario = call(image + USING_ANY_SCENARIO, &[me[0], me[1], 0])[0] & 0xff;
            let (hh, mm) = (call(image + CLOCK_HOURS, &[])[0] as i32, call(image + CLOCK_MINUTES, &[])[0] as i32);
            let health = call(image + GET_ENTITY_HEALTH, &[me[0], me[1]])[0] as i32;
            let at = unplace(&call(image + GET_ENTITY_COORDS, &[me[0], me[1], 1]));
            // What he carries of the empire's products and all his cash,
            // and whether the prop is still there (a pickup takes it).
            let inventory = call(image + ALONE_INVENTORY_ID_FROM_PED, &[me[0], me[1]])[0] as u32;
            let goods: Vec<i64> = crate::shopbag::PRODUCT_ITEMS.iter().map(|&i| crate::shopbag::carried(image, inventory, i)).collect();
            let cash = crate::shopmoney::total(&crate::shopmoney::stacks(image, inventory));
            let there = ours.is_some_and(|e| call(image + DOES_ENTITY_EXIST, &[e[0], e[1]])[0] & 0xff != 0);
            // Every item he holds (cash aside), against the last look: which
            // item a pickup gave, by id.
            let held = held_items(image, inventory);
            {
                static LAST: Mutex<Vec<(u32, i64)>> = Mutex::new(Vec::new());
                let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
                if !last.is_empty() {
                    let ids: std::collections::BTreeSet<u32> = held.iter().chain(last.iter()).map(|x| x.0).collect();
                    let changed: Vec<String> = ids
                        .into_iter()
                        .filter_map(|id| {
                            let (a, b) = (last.iter().find(|x| x.0 == id).map_or(0, |x| x.1), held.iter().find(|x| x.0 == id).map_or(0, |x| x.1));
                            (a != b).then(|| format!("{id:08x} {a} -> {b}"))
                        })
                        .collect();
                    if !changed.is_empty() {
                        tracing::info!("rooms alone {k}: {name} {label}: items changed since the last look: {}", changed.join(", "));
                    }
                }
                *last = held;
            }
            tracing::info!(
                "rooms alone {k}: {name} {label}: made {}; {text}; player at ({:.2} {:.2} {:.2}) heading reads {h:.3}, using a scenario {scenario}, clock {hh:02}:{mm:02}, health {health}; carries pills/weed/bricks/ecstasy/cocaine {goods:?}, cash {cash}; the prop still there {there}",
                ours.is_some(),
                at[0],
                at[1],
                at[2]
            );
            shot(&format!("alone {k} {name} {label}"));
            offered
        }
    };
    // SAFETY: by contract, throughout.
    unsafe {
        match stage {
            0 => {
                cam_off(image, s);
                call(image + CLEAR_PED_TASKS_NOW, &[me[0], me[1], 0, 0]);
                put(image, me, [spot[0], spot[1] - 2.5, spot[2] + 1.0, 0.0]);
                let (each, heading) = s.alone.as_ref().map_or((5000, 30.0), |a| (a.each, a.heading));
                s.props.push(Prop::new(model, [spot[0], spot[1], spot[2] + 0.1], heading, false, None, now + each - 300, now));
            }
            1 => {
                // South of the model, clear of its box (a bed is 2 m long).
                let d = dims(image, model);
                let half_y = d.map_or(0.35, |(lo, hi)| (hi[1] - lo[1]).max(hi[0] - lo[0]) / 2.0);
                let back = half_y + 0.45;
                put(image, me, [spot[0], spot[1] - back, spot[2] + 1.0, 0.0]);
                call(image + CAM_CUT, &[u64::from(0f32.to_bits()), u64::from((-20f32).to_bits())]);
                tracing::info!("rooms alone {k}: {name} ({model:#x}): made {}, box {d:?}; the player {back:.2} m south", ours.is_some());
            }
            2 => {
                let offered = look("game camera");
                if offered {
                    let e = ours.unwrap_or([0; 2]);
                    LOOTABLE.lock().unwrap_or_else(|e| e.into_inner()).push(model);
                    call(image + SET_FULLY_LOOTED, &[e[0], e[1], 1]);
                    tracing::info!("rooms alone {k}: {name} is offered as loot: marked fully looted");
                }
            }
            3 => {
                look("after Y");
            }
            4 if scenario_test() => {
                // LARP_ROOMS_ALONE_SCENARIO=1: the player sent to the nearest
                // scenario point at the model (the game's own animation, if
                // the model carries one).
                let q = place([spot[0], spot[1], spot[2] + 0.3]);
                let mut buf = [0u64; 128];
                buf[0] = 32;
                let points = call(image + SCENARIO_POINTS_IN_AREA, &[q[0], q[1], u64::from(2.5f32.to_bits()), buf.as_mut_ptr() as u64])[0] as i64;
                call(image + USE_NEAREST_SCENARIO, &[me[0], me[1], q[0], q[1], u64::from(2.5f32.to_bits()), 8000, 0, 0, 0, 0]);
                tracing::info!("rooms alone {k}: {name}: {points} scenario points within 2.5 m ({}); the player sent to the nearest", hex(&buf[..8].iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>()));
            }
            5 if scenario_test() => {
                look("scenario");
            }
            // (Without the scenario: a later look, 2.5 s after the Y, when a
            // pickup's animation is over.)
            5 => {
                look("later");
            }
            6 => {
                let d = dims(image, model);
                let size = d.map_or([0.3, 0.3, 0.3], |(lo, hi)| [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]]);
                let big = size[0].max(size[1]).max(size[2]);
                let r = (big * 1.7).clamp(0.9, 3.2);
                let from = [spot[0] + r * 0.82, spot[1] - r * 0.57, spot[2] + 0.35 + size[2] * 0.9];
                let at = [spot[0], spot[1], spot[2] + size[2] * 0.45];
                let ok = cam_point(image, s, from, at, 50.0);
                tracing::info!("rooms alone {k}: {name}: size {:.2} x {:.2} x {:.2} m; close camera {ok} at ({:.2} {:.2} {:.2}) {r:.1} m out", size[0], size[1], size[2], from[0], from[1], from[2]);
            }
            7 => shot(&format!("alone {k} {name} close")),
            8 => cam_off(image, s),
            _ => {}
        }
    }
    if let Some(a) = s.alone.as_mut() {
        if stage >= 8 {
            a.next += 1;
            a.stage = 0;
        } else {
            a.stage += 1;
        }
    }
}

/// LARP_ROOMS_SHOTS, on the maker thread (see `Shots`).
///
/// # Safety
/// As `call`, on the maker thread.
unsafe fn shots(image: usize, me: [u64; 2], s: &mut Rooms, world: u64) {
    let Some(sh) = s.shots.as_ref() else { return };
    let (k, asked, each, off_at) = (sh.next, sh.asked, sh.each, sh.off_at);
    let next_start = sh.list.get(k + 1).map(|x| x.4);
    // SAFETY: by contract, throughout.
    unsafe {
        if let Some(t) = off_at {
            if world < t {
                return;
            }
            cam_off(image, s);
            call(image + SET_ENTITY_VISIBLE, &[me[0], me[1], 1]);
            if let Some(sh) = s.shots.as_mut() {
                sh.off_at = None;
            }
        }
        let Some((label, cam, at, player, t0)) = s.shots.as_ref().and_then(|sh| sh.list.get(k).cloned()) else {
            cam_off(image, s);
            if s.cam != 0 {
                call(image + DESTROY_CAM, &[s.cam as u64, 0]);
                s.cam = 0;
            }
            call(image + SET_ENTITY_VISIBLE, &[me[0], me[1], 1]);
            tracing::info!("rooms shots: done; the game's camera and the player back");
            s.shots = None;
            return;
        };
        if world < t0 {
            return;
        }
        if !asked {
            match player {
                Some(p) => {
                    // Degrees, 0 north, counter-clockwise (as the props' table).
                    let h = if p[3].is_finite() { p[3] } else { (-(cam[0] - p[0])).atan2(cam[1] - p[1]).to_degrees().rem_euclid(360.0) };
                    put(image, me, [p[0], p[1], p[2], h]);
                    call(image + SET_ENTITY_VISIBLE, &[me[0], me[1], 1]);
                }
                // LARP_ROOMS_SHOTS_KEEP=1 (a test): no place given, he is left
                // where he is and seen (the bed's lie-down framed from a set
                // camera).
                None if switch("LARP_ROOMS_SHOTS_KEEP").is_some() => {
                    call(image + SET_ENTITY_VISIBLE, &[me[0], me[1], 1]);
                }
                None => {
                    call(image + SET_ENTITY_VISIBLE, &[me[0], me[1], 0]);
                }
            }
            let (cam, at) = if s.shots.as_ref().is_some_and(|sh| sh.studio) {
                studio::loaded_view(image, s, &label).unwrap_or((cam, at))
            } else {
                (cam, at)
            };
            let ok = cam_point(image, s, [cam[0], cam[1], cam[2]], at, cam[3]);
            tracing::info!("rooms shots {k} {label}: camera {ok} at ({:.2} {:.2} {:.2}) fov {:.0} pointed at ({:.2} {:.2} {:.2}); player {player:?}", cam[0], cam[1], cam[2], cam[3], at[0], at[1], at[2]);
            if let Some(sh) = s.shots.as_mut() {
                sh.asked = true;
            }
        } else if world >= t0 + 1500 {
            let (_, text) = loot_state(image, me, [0; 2]);
            let pos = unplace(&call(image + GET_ENTITY_COORDS, &[me[0], me[1], 1]));
            let made = s.props.iter().filter(|p| p.state == PropState::Made && p.room.is_none()).count();
            tracing::info!("rooms shots {k} {label}: frame; player at ({:.2} {:.2} {:.2}); {text}; {made} test props in the world, object pool {:?}, script entity table {:?}", pos[0], pos[1], pos[2], object_pool(image), script_pool(image));
            if s.shots.as_ref().is_some_and(|sh| sh.studio) {
                studio::report(image, s, &label);
            }
            shot(&format!("shots {k} {label}"));
            // A gap before the next one, or the end: the game's camera and
            // the player back 0.6 s on.
            let gap = next_start.is_none_or(|n| n > t0 + 2 * each);
            if let Some(sh) = s.shots.as_mut() {
                sh.next += 1;
                sh.asked = false;
                sh.off_at = gap.then_some(world + 600);
            }
        }
    }
}

/// Script threads seen in the hook: id -> (script hash, first and last ms).
static SEEN: std::sync::LazyLock<Mutex<HashMap<u32, (u32, u64, u64)>>> = std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));
static CENSUS: AtomicBool = AtomicBool::new(false);
static FIND_DONE: AtomicU64 = AtomicU64::new(0);

const BUILT_IN: &str = include_str!("shoprooms.txt");

/// # Safety
/// As `call`. Answers whether work waits for a particular script thread.
unsafe fn step(image: usize, handler: usize, s: &mut Rooms, now: u64) -> bool {
    // SAFETY: by contract, throughout.
    unsafe {
        let me = call(handler, &[]);
        if me[0] == 0 && me[1] == 0 {
            s.next_scan = now + 100;
            *GYM.lock().unwrap_or_else(|e| e.into_inner()) = Gym::default();
            s.editor.close();
            return false;
        }
        let me = [me[0], me[1]];
        WORLD.store(true, Ordering::Relaxed);
        if now < s.next_scan && s.editor.active() {
            let pos = unplace(&call(image + GET_ENTITY_COORDS, &[me[0], me[1], 1]));
            furniture::refresh(image, me, s, pos, now, crate::shopentry::inside_home());
            return needs_maker(s, now);
        }
        s.next_scan = now + 100;
        let thread = call(image + THREAD_ID, &[])[0] as u32;
        if !s.threads_at.is_empty() {
            CENSUS.store(true, Ordering::Relaxed);
            if let Some(k) = s.threads_at.iter().position(|&t| now >= t) {
                s.threads_at.remove(k);
                let seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
                let mut live: Vec<(u32, u32, u64)> = seen.iter().filter(|(_, v)| now < v.2 + 3000).map(|(t, v)| (*t, v.0, v.1)).collect();
                drop(seen);
                live.sort();
                let r = call(image + GET_ENTITY_COORDS, &[me[0], me[1], 1]);
                let p = unplace(&r);
                tracing::info!(
                    "rooms threads ({} s, player at {:.1} {:.1} {:.1}): {} seen in 3 s: {}",
                    now / 1000,
                    p[0],
                    p[1],
                    p[2],
                    live.len(),
                    live.iter().map(|x| format!("{:#x}:{:08x}@{}", x.0, x.1, x.2 / 1000)).collect::<Vec<_>>().join(" ")
                );
            }
        }
        // The program of this thread, once per program (types, the maker).
        if let Some(prog) = program(image) {
            if !s.programs.contains(&prog) && s.programs.len() < 64 {
                s.programs.push(prog);
                let t = types(prog);
                let script = call(image + SCRIPT_HASH, &[])[0] as u32;
                palmer::note_park_script(script, thread);
                let ped = t.iter().find(|x| x.2 == PED_TASK).map(|x| x.0);
                let obj = t.iter().find(|x| x.2 == PROP_TASK).map(|x| x.0);
                tracing::info!("rooms types: program {prog:#x} name {:#010x} script {script:#010x} thread {thread:#x} ({}): {} types; Task<Ped> {ped:x?}; Task<Prop> {obj:x?}", program_name(prog), thread_kind(image), t.len());
                if switch("LARP_ROOMS_TYPES").is_some() {
                    if let Some(&(_, rec, _)) = t.iter().find(|x| x.2 == PROP_TASK) {
                        tracing::info!("rooms types: Task<Prop>'s record here {}", read(rec, 0x88).map(|b| hex(&b)).unwrap_or_default());
                    }
                }
            }
            // The maker: the first thread whose program has the object task
            // type (the game's own, once seen) or else the ped task type.
            // The maker: a thread whose program imports the Native module;
            // the creation runs as that module (with_program), with the
            // module's own index of Task<Prop>.
            if s.maker.is_none() && !s.bad_threads.contains(&thread) && !s.stopped {
                let want = switch("LARP_ROOMS_TASK").and_then(|v| hexnum(&v)).unwrap_or(PROP_TASK);
                let native = if program_name(prog) == NATIVE_MODULE { Some(prog) } else { import_program(prog, NATIVE_MODULE) };
                if let Some((native, token)) = native.and_then(|n| token_of(n, want).map(|t| (n, t))) {
                    let script = call(image + SCRIPT_HASH, &[])[0] as u32;
                    tracing::info!("rooms: maker = thread {thread:#x} script {script:#010x} program {prog:#x}; the Native module {native:#x}: task type {want:#018x} is its index {token:#x}");
                    s.maker = Some(Maker { thread, script, token, hash: want, native });
                }
            }
        }
        let pos = unplace(&call(image + GET_ENTITY_COORDS, &[me[0], me[1], 1]));
        if s.pools_at.is_some_and(|t| now >= t) {
            s.pools_at = None;
            census(image);
        }
        if let Some(i) = s.near_at.iter().position(|&t| now >= t) {
            s.near_at.remove(i);
            if POOLS.lock().unwrap_or_else(|e| e.into_inner()).is_empty() {
                census(image);
            }
            let r = switch("LARP_ROOMS_RADIUS").and_then(|v| v.parse().ok()).unwrap_or(12.0);
            near(image, pos, r, &format!("{} s", now / 1000));
            shot("near");
        }
        if let Some(i) = s.sets_at.iter().position(|&t| now >= t) {
            s.sets_at.remove(i);
            let interior = call(image + GET_INTERIOR_FROM_ENTITY, &[me[0], me[1]])[0] as u32;
            if interior != 0 {
                sets(image, interior);
            } else {
                tracing::info!("rooms sets: the player is in no interior at ({:.2} {:.2} {:.2})", pos[0], pos[1], pos[2]);
            }
        }
        // The game's own tasks, a few looks after their calls.
        {
            let mut g = GAME_TASKS.lock().unwrap_or_else(|e| e.into_inner());
            g.retain(|&(task, since, name)| {
                let age = now.saturating_sub(since);
                if age > 6000 {
                    tracing::info!("rooms watch: {name} task {task:#x} after {age} ms: {}", read(task, 0x60).map(|b| hex(&b)).unwrap_or_else(|| "unreadable".into()));
                    false
                } else {
                    true
                }
            });
        }
        if let Some(t) = s.try_at.filter(|&t| now >= t) {
            // LARP_ROOMS_MODEL=<name or 0xkey>,...: in a row 2.5 m ahead.
            let models: Vec<u64> = switch("LARP_ROOMS_MODEL")
                .map(|v| v.split(',').filter_map(|m| if m.trim().starts_with("0x") { hexnum(m) } else { Some(mm3(&m.trim().to_ascii_lowercase())) }).collect())
                .unwrap_or_else(|| vec![NEAR_MODEL.load(Ordering::Relaxed)]);
            let model = models.first().copied().unwrap_or(0);
            if model != 0 && s.maker.is_some() {
                s.try_at = None;
                let h = f32::from_bits(call(image + GET_ENTITY_HEADING, &[me[0], me[1]])[0] as u32);
                let a = h.to_radians();
                let (fx, fy) = (-a.sin(), a.cos());
                let n = models.len() as f32;
                for (k, &model) in models.iter().enumerate() {
                    let side = (k as f32 - (n - 1.0) / 2.0) * 1.8;
                    let at = [pos[0] + fx * 2.5 + fy * side, pos[1] + fy * 2.5 - fx * side, pos[2] - 0.5];
                    let obj = call(image + IS_MODEL_AN_OBJECT, &[model])[0] & 0xff;
                    let cd = call(image + IS_MODEL_IN_CDIMAGE, &[model])[0] & 0xff;
                    tracing::info!("rooms try: model {model:#x} (object {obj}, in image {cd}) at ({:.2} {:.2} {:.2}) heading {h:.0}", at[0], at[1], at[2]);
                    s.props.push(Prop::new(model, at, h + 180.0, false, None, now + 40_000, now));
                }
            } else if now > t + 60_000 {
                s.try_at = None;
                tracing::info!("rooms try: given up (model {model:#x}, maker {})", s.maker.is_some());
            }
        }
        // Map data the game ships but streams only for its own reasons
        // (route 4): asked for by name, its state logged.
        if let Some((names, on, off)) = s.ipl.clone() {
            let state = |n: &str| call(image + IS_IPL_ACTIVE, &[mm3(&n.to_ascii_lowercase())])[0] & 0xff;
            if now >= on && on != u64::MAX {
                for n in &names {
                    let before = state(n);
                    call(image + REQUEST_IPL, &[mm3(&n.to_ascii_lowercase())]);
                    tracing::info!("rooms ipl: {n} ({:#018x}) active {before} -> asked -> {}", mm3(&n.to_ascii_lowercase()), state(n));
                }
                s.ipl = Some((names.clone(), u64::MAX, off));
            } else if off.is_some_and(|t| now >= t) {
                for n in &names {
                    call(image + REMOVE_IPL, &[mm3(&n.to_ascii_lowercase())]);
                    tracing::info!("rooms ipl: {n} let go -> active {}", state(n));
                }
                s.ipl = None;
            }
        }
        if s.interiors_at.is_some_and(|t| now >= t) {
            s.interiors_at = None;
            interiors(image, true);
        }
        // LARP_ROOMS_SCOUT: each interior pinned, the player put at its place
        // +1 m once it is ready (at most 6 s), a frame and its crowd 4 s on;
        // 11 s per interior.
        if s.scout.is_none() {
            if let Some((spec, at)) = switch("LARP_ROOMS_SCOUT").and_then(|v| v.rsplit_once('@').map(|(a, b)| (a.to_owned(), b.to_owned()))) {
                if at.trim().parse::<f64>().ok().map(|t| (t * 1000.0) as u64).is_some_and(|t| now >= t) {
                    let all = interiors(image, false);
                    let parts: Vec<&str> = spec.split(',').map(str::trim).collect();
                    let list: Vec<(u32, [f32; 3])> = if parts.iter().all(|p| p.starts_with("0x")) {
                        // `0x<id>` (at its census place) or `0x<id>:x:y:z` (there).
                        parts
                            .iter()
                            .filter_map(|p| {
                                let f: Vec<&str> = p.split(':').collect();
                                let id = hexnum(f[0])?;
                                let found = all.iter().find(|x| u64::from(x.0) == id)?;
                                let at = if f.len() == 4 { [f[1].parse().ok()?, f[2].parse().ok()?, f[3].parse().ok()?] } else { found.1 };
                                Some((found.0, at))
                            })
                            .collect()
                    } else {
                        let f = |i: usize| parts.get(i).and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
                        let (cx, cy, r, max) = (f(0), f(1), f(2), f(3) as usize);
                        let mut l: Vec<(u32, [f32; 3])> = all.iter().filter(|x| ((x.1[0] - cx).powi(2) + (x.1[1] - cy).powi(2)).sqrt() < r).map(|x| (x.0, x.1)).collect();
                        l.sort_by(|a, b| ((a.1[0] - cx).powi(2) + (a.1[1] - cy).powi(2)).total_cmp(&((b.1[0] - cx).powi(2) + (b.1[1] - cy).powi(2))));
                        l.truncate(max.max(1));
                        l
                    };
                    tracing::info!("rooms scout: {} interiors to visit: {}", list.len(), list.iter().map(|x| format!("{:#x}", x.0)).collect::<Vec<_>>().join(" "));
                    s.scout = Some((list, 0, now, None));
                }
            }
        }
        if let Some((list, next, due, pinned)) = s.scout.as_mut() {
            if *next < list.len() && now >= *due {
                let (id, at) = list[*next];
                if *pinned != Some(id) {
                    if let Some(old) = pinned.take() {
                        call(image + UNPIN_INTERIOR, &[u64::from(old)]);
                    }
                    call(image + PIN_INTERIOR, &[u64::from(id)]);
                    *pinned = Some(id);
                    *due = now + 25_000;
                    // There at once, held still, so the place streams in
                    // (run 147: put into a shell not yet there, the player
                    // fell, once to his death).
                    put(image, me, [at[0], at[1], at[2] + 1.0, 0.0]);
                    call(image + FREEZE_ENTITY_POSITION, &[me[0], me[1], 1]);
                    tracing::info!("rooms scout: #{} {id:#x} pinned; the player waits there, held", *next + 1);
                }
                let ready = call(image + IS_INTERIOR_READY, &[u64::from(id)])[0] & 0xff != 0;
                // A floor under the place first (run 687: "ready" with no
                // collision yet, the player fell through a ship's deck into the
                // sea): a ray down from 1.5 m above it to 8 m below.
                let floor = ray(image, [at[0], at[1], at[2] + 1.5], [at[0], at[1], at[2] - 8.0], 0xffff_ffff).map(|(_, e)| e[2]);
                if (ready && floor.is_some()) || now >= *due {
                    let z = floor.map_or(at[2] + 1.0, |f| f + 1.0);
                    put(image, me, [at[0], at[1], z, 0.0]);
                    call(image + FREEZE_ENTITY_POSITION, &[me[0], me[1], 0]);
                    tracing::info!("rooms scout: #{} {id:#x} at ({:.2} {:.2} {:.2}): ready {ready}, floor {floor:?}; player put at z {z:.2}", *next + 1, at[0], at[1], at[2]);
                    s.scout_look = Some((id, now + 4000));
                    *next += 1;
                    *due = now + 11_000;
                }
            }
        }
        if let Some((id, _)) = s.scout_look.filter(|x| now >= x.1) {
            s.scout_look = None;
            let here = call(image + GET_INTERIOR_FROM_ENTITY, &[me[0], me[1]])[0] as u32;
            let (objects, people) = crowd(image, pos, 8.0);
            walls(image, pos);
            // LARP_ROOMS_SCOUT_NEAR=1: what is in it (named offline), and two
            // more frames with the camera turned round (90 and 180).
            if switch("LARP_ROOMS_SCOUT_NEAR").as_deref() == Some("1") {
                if POOLS.lock().unwrap_or_else(|e| e.into_inner()).is_empty() {
                    census(image);
                }
                near(image, pos, 12.0, &format!("scout {id:#x}"));
                s.scout_cams = vec![(now + 1200, Some(90.0)), (now + 3200, Some(180.0)), (now + 5200, Some(270.0))];
            }
            tracing::info!("rooms scout: {id:#x}: player at ({:.2} {:.2} {:.2}) in interior {here:#x}; within 8 m: {objects} objects, {people} people (the player included)", pos[0], pos[1], pos[2]);
            shot("scout");
        }
        // The collision test: 1.6 m above a made prop, then where he stands;
        // after the last, back where he was.
        if let Some((t, k)) = s.perch_back.filter(|x| now >= x.0) {
            let _ = t;
            let at = s.props.iter().filter(|p| p.state == PropState::Made).nth(k).map(|p| unplace(&call(image + GET_ENTITY_COORDS, &[p.entity[0], p.entity[1], 1]))).unwrap_or([0.0; 3]);
            tracing::info!("rooms perch: on prop #{k}: player z {:.2}, the prop's z {:.2} (a body standing on it reads ~1 m above the prop's top)", pos[2], at[2]);
            shot("perch");
            s.perch_back = None;
            if s.perch.as_ref().is_none_or(|p| p.0.is_empty()) {
                if let Some(home) = s.perch_home.take() {
                    put(image, me, home);
                }
                s.perch = None;
            }
        }
        if s.perch_back.is_none() {
            if let Some((list, _)) = s.perch.as_mut().filter(|p| now >= p.1) {
                if !list.is_empty() {
                    let k = list.remove(0);
                    let made: Vec<&Prop> = s.props.iter().filter(|p| p.state == PropState::Made).collect();
                    if let Some(p) = made.get(k) {
                        let at = unplace(&call(image + GET_ENTITY_COORDS, &[p.entity[0], p.entity[1], 1]));
                        if s.perch_home.is_none() {
                            s.perch_home = Some([pos[0], pos[1], pos[2] - 0.9, 0.0]);
                        }
                        put(image, me, [at[0], at[1], at[2] + 1.6, 0.0]);
                        tracing::info!("rooms perch: player put 1.6 m above prop #{k} {:#x} at ({:.2} {:.2} {:.2})", p.model, at[0], at[1], at[2]);
                        s.perch_back = Some((now + 2500, k));
                    }
                }
            }
        }
        if let Some((list, due, cur)) = s.setstep.as_mut().filter(|x| now >= x.1) {
            // Back the one switched last, then the next.
            if let Some((interior, set, was)) = cur.take() {
                if was {
                    call(image + ACTIVATE_SET, &[u64::from(interior), u64::from(set), 0, 1]);
                } else {
                    call(image + DEACTIVATE_SET, &[u64::from(interior), u64::from(set), 1]);
                }
            }
            if list.is_empty() {
                s.setstep = None;
                tracing::info!("rooms setstep: done");
            } else {
                let (interior, set) = list.remove(0);
                let was = call(image + IS_SET_ACTIVE, &[u64::from(interior), u64::from(set)])[0] & 0xff != 0;
                if was {
                    call(image + DEACTIVATE_SET, &[u64::from(interior), u64::from(set), 1]);
                } else {
                    call(image + ACTIVATE_SET, &[u64::from(interior), u64::from(set), 0, 1]);
                }
                tracing::info!("rooms setstep: interior {interior:#x} set {set:#010x} switched {} (was {was})", if was { "off" } else { "on" });
                *cur = Some((interior, set, was));
                *due = now + 5000;
                // Three views round the player, each with a frame.
                s.scout_cams = vec![(now + 800, Some(0.0)), (now + 2100, Some(120.0)), (now + 3400, Some(240.0))];
            }
        }
        if s.set_shot.is_some_and(|t| now >= t) {
            s.set_shot = None;
            shot("set step");
        }
        if let Some(k) = s.walls_at.iter().position(|&t| now >= t) {
            s.walls_at.remove(k);
            walls(image, pos);
        }
        if let Some(world) = larp_hle::settings::shop::world_ms() {
            // LARP_ROOMS_FIND=<model>,...@<world s>,<world s>...: every object
            // of those models within 30 m: place, heading, handle.
            if let Some((models, at)) = switch("LARP_ROOMS_FIND").and_then(|v| v.split_once('@').map(|(a, b)| (a.to_owned(), b.to_owned()))) {
                let due: Vec<u64> = at.split(',').filter_map(|t| t.trim().parse::<f64>().ok()).map(|t| (t * 1000.0) as u64).collect();
                let done = FIND_DONE.load(Ordering::Relaxed) as usize;
                if done < due.len() && world >= due[done] {
                    FIND_DONE.store(done as u64 + 1, Ordering::Relaxed);
                    let keys: Vec<u64> = models.split(',').map(|m| mm3(&m.trim().to_ascii_lowercase())).collect();
                    if let Some(p) = read_u64(image + OBJECT_POOL).and_then(|o| pool_from(OBJECT_POOL.0, o as usize)) {
                        let mut n = 0;
                        for k in live(&p) {
                            let e = p.storage + k * p.stride;
                            let Some(b) = read(e, 0x90) else { continue };
                            let model = read_u64(u64_at(&b, 0x20) as usize + 0x60).unwrap_or(0);
                            let at = entity_place(&b);
                            if !keys.contains(&model) || dist(at, pos) > 30.0 {
                                continue;
                            }
                            let mut h = [0u64; 2];
                            // SAFETY: the title's own function on a live object of its pool.
                            let handle: extern "win64" fn(usize, *mut u64, i32) = std::mem::transmute(image + ENTITY_HANDLE);
                            handle(e, h.as_mut_ptr(), 2);
                            let heading = f32::from_bits(call(image + GET_ENTITY_HEADING, &[h[0], h[1]])[0] as u32);
                            tracing::info!("rooms find: model {model:#018x} at ({:.2} {:.2} {:.2}) heading {heading:.1} handle {h:x?}", at[0], at[1], at[2]);
                            n += 1;
                        }
                        tracing::info!("rooms find ({} ms world): {n} found within 30 m of ({:.1} {:.1} {:.1})", world, pos[0], pos[1], pos[2]);
                    }
                }
            }
            // LARP_ROOMS_SCEN_WATCH=<from s>-<to s> (world): once a second, the
            // scenario the player uses (type, point, its place, heading and
            // entity) and, at the start, the scenario points within 3 m: what
            // the game's bed REST plays (run 209: the house script polls
            // IS_PED_EXITING_SCENARIO while he lies there).
            if let Some((a, b)) = switch("LARP_ROOMS_SCEN_WATCH").and_then(|v| v.split_once('-').map(|(a, b)| (a.trim().parse::<f64>().ok(), b.trim().parse::<f64>().ok()))) {
                static NEXT_SCEN: AtomicU64 = AtomicU64::new(0);
                let (from, to) = (a.map_or(0, |a| (a * 1000.0) as u64), b.map_or(u64::MAX, |b| (b * 1000.0) as u64));
                if world >= from && world <= to && world >= NEXT_SCEN.load(Ordering::Relaxed) {
                    let first = NEXT_SCEN.swap(world + 1000, Ordering::Relaxed) == 0;
                    let using = call(image + Addr(0x445_fc30), &[me[0], me[1], 0])[0] & 0xff;
                    // LARP_ROOMS_USE_POINT=<type hex>@w<s>|...: the decoded point of
                    // that type given to him (TASK_USE_SCENARIO_POINT: ped, point,
                    // 0, -1, true, false, 0, false, -1.0, false, false; B2).
                    static USE_DONE: Mutex<Vec<usize>> = Mutex::new(Vec::new());
                    if let Some(v) = switch("LARP_ROOMS_USE_POINT") {
                        for (k, part) in v.split('|').enumerate() {
                            let Some((ty, at)) = part.split_once('@') else { continue };
                            let (Ok(ty), Some(at)) = (u32::from_str_radix(ty.trim().trim_start_matches("0x"), 16), at.trim().trim_start_matches('w').parse::<f64>().ok()) else { continue };
                            let mut done = USE_DONE.lock().unwrap_or_else(|e| e.into_inner());
                            if done.contains(&k) || world < (at * 1000.0) as u64 {
                                continue;
                            }
                            done.push(k);
                            let pt = SCEN_POINTS.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|p| p.1 == ty).map(|p| p.0);
                            match pt {
                                Some(pt) => {
                                    call(image + Addr(0x44c_8b70), &[me[0], me[1], pt[0], pt[1], 0, u64::from(u32::MAX), 1, 0, 0, 0, u64::from((-1.0f32).to_bits()), 0, 0]);
                                    tracing::info!("rooms scen watch: point type {ty:#010x} [{:x}, {:x}] given to him", pt[0], pt[1]);
                                }
                                None => tracing::info!("rooms scen watch: no decoded point of type {ty:#010x}"),
                            }
                        }
                    }
                    // LARP_ROOMS_MAKE_POINT=<type hex>:<x>,<y>,<z>,<heading>@w<s>: a point of
                    // that type made there (CREATE_SCENARIO_POINT_HASH: 0, 0, type,
                    // place, heading, 0, 0.0, false) and given to him (B2 at a
                    // mod bed).
                    static MAKE_DONE: Mutex<Vec<usize>> = Mutex::new(Vec::new());
                    if let Some(v) = switch("LARP_ROOMS_MAKE_POINT") {
                        for (k, part) in v.split('|').enumerate() {
                            let Some((spec, at)) = part.split_once('@') else { continue };
                            let Some((ty, xyz)) = spec.split_once(':') else { continue };
                            let n: Vec<f32> = xyz.split(',').filter_map(|t| t.trim().parse().ok()).collect();
                            let (Ok(ty), Some(at)) = (u32::from_str_radix(ty.trim().trim_start_matches("0x"), 16), at.trim().trim_start_matches('w').parse::<f64>().ok()) else { continue };
                            let mut done = MAKE_DONE.lock().unwrap_or_else(|e| e.into_inner());
                            if n.len() < 4 || done.contains(&k) || world < (at * 1000.0) as u64 {
                                continue;
                            }
                            done.push(k);
                            let q = place([n[0], n[1], n[2]]);
                            let pt = call(image + Addr(0x445_d190), &[0, 0, u64::from(ty), q[0], q[1], u64::from(n[3].to_bits()), 0, 0, 0]);
                            tracing::info!("rooms scen watch: point type {ty:#010x} made at ({:.2} {:.2} {:.2}) heading {}: [{:x}, {:x}]; script entity table {:?}", n[0], n[1], n[2], n[3], pt[0], pt[1], script_pool(image));
                            if pt[0] != 0 {
                                call(image + Addr(0x44c_8b70), &[me[0], me[1], pt[0], pt[1], 0, u64::from(u32::MAX), 1, 0, 0, 0, u64::from((-1.0f32).to_bits()), 0, 0]);
                            }
                        }
                    }
                    static LAST_USING: AtomicU64 = AtomicU64::new(u64::MAX);
                    let changed = LAST_USING.swap(using, Ordering::Relaxed) != using;
                    if first || changed {
                        let mut buf = [0u64; 64];
                        let q = place(pos);
                        let n = call(image + SCENARIO_POINTS_IN_AREA, &[q[0], q[1], u64::from(3.0f32.to_bits()), buf.as_mut_ptr() as u64])[0] as i64;
                        tracing::info!("rooms scen watch: {n} scenario points within 3 m of ({:.2} {:.2} {:.2}); array {}", pos[0], pos[1], pos[2], hex(&buf[..16].iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>()));
                        // B1 (design\ANIMATIONS.md): the out cell holds a managed
                        // array (count u32 at +0x8, element size at +0x10, the
                        // elements from +0x28, as the preset list's): each a point.
                        let mut kept = SCEN_POINTS.lock().unwrap_or_else(|e| e.into_inner());
                        kept.clear();
                        for (i, pt) in managed_points(buf[0] as usize).into_iter().enumerate() {
                            let c = call(image + Addr(0x446_1e80), &[pt[0], pt[1], 0]);
                            let at = unplace(&c[..2]);
                            let h = f32::from_bits(call(image + Addr(0x445_efb0), &[pt[0], pt[1], 0])[0] as u32);
                            let e = call(image + Addr(0x445_f020), &[pt[0], pt[1]]);
                            let ty = call(image + Addr(0x445_f260), &[pt[0], pt[1]])[0] as u32;
                            kept.push((pt, ty));
                            let m = handle_model(image, [e[0], e[1]]);
                            tracing::info!("rooms scen watch: point {i} [{:x}, {:x}] type {ty:#010x} at ({:.2} {:.2} {:.2}) heading {h:.1}; entity [{:x}, {:x}] model {m:#018x}", pt[0], pt[1], at[0], at[1], at[2], e[0], e[1]);
                        }
                    }
                    let active = call(image + Addr(0x445_fab0), &[me[0], me[1], 0])[0] & 0xff;
                    let ty = call(image + Addr(0x445_f1e0), &[me[0], me[1]])[0] as u32;
                    let pt = call(image + Addr(0x445_f080), &[me[0], me[1], 0]);
                    let mut more = String::new();
                    if pt[0] != 0 || pt[1] != 0 {
                        let c = call(image + Addr(0x446_1e80), &[pt[0], pt[1], 0]);
                        let at = unplace(&c[..2]);
                        let h = f32::from_bits(call(image + Addr(0x445_efb0), &[pt[0], pt[1], 0])[0] as u32);
                        let e = call(image + Addr(0x445_f020), &[pt[0], pt[1]]);
                        let ty2 = call(image + Addr(0x445_f260), &[pt[0], pt[1]])[0] as u32;
                        let m = handle_model(image, [e[0], e[1]]);
                        more = format!("; point type {ty2:#010x} at ({:.2} {:.2} {:.2}) heading {h:.1}, entity [{:x}, {:x}] model {m:#018x}", at[0], at[1], at[2], e[0], e[1]);
                    }
                    tracing::info!("rooms scen watch {world}: using {using} active {active}, type {ty:#010x}, point [{:x}, {:x}]{more}; player ({:.2} {:.2} {:.2})", pt[0], pt[1], pos[0], pos[1], pos[2]);
                }
            }
            // LARP_ROOMS_TABLE_LOG=<ms>: the script entity table's use (and our
            // props made, out, waiting) every <ms>: the game's own headroom.
            if let Some(every) = switch("LARP_ROOMS_TABLE_LOG").and_then(|v| v.parse::<u64>().ok()) {
                static NEXT_TAB: AtomicU64 = AtomicU64::new(0);
                if now >= NEXT_TAB.load(Ordering::Relaxed) {
                    NEXT_TAB.store(now + every.max(16), Ordering::Relaxed);
                    let made = s.props.iter().filter(|p| p.state == PropState::Made).count();
                    let out = s.props.iter().filter(|p| matches!(p.state, PropState::Making | PropState::Late)).count();
                    let asked = s.props.iter().filter(|p| p.state == PropState::Asked).count();
                    let wanted = call(image + Addr(0x3e8_85a0), &[me[0], me[1]])[0] as i32;
                    if let Some((in_use, cap)) = script_pool(image) {
                        tracing::info!("rooms table {world}: {in_use} of {cap} in use; ours made {made}, out {out}, waiting {asked}; wanted {wanted}; player ({:.0} {:.0} {:.0})", pos[0], pos[1], pos[2]);
                    }
                }
            }
            // LARP_ROOMS_FLOOD=<n>@<world s>[/<per s>]|...: n test props (a cash
            // bundle) in a grid 3 m ahead, all at once or <per s> a second,
            // gone 45 s after the first: when does a request take its entry?
            if let Some(v) = switch("LARP_ROOMS_FLOOD") {
                static FLOOD: Mutex<Vec<(u64, u64, u64, u64)>> = Mutex::new(Vec::new());
                static FLOOD_READ: AtomicBool = AtomicBool::new(false);
                let mut fl = FLOOD.lock().unwrap_or_else(|e| e.into_inner());
                if !FLOOD_READ.swap(true, Ordering::Relaxed) {
                    for x in v.split('|') {
                        let Some((n, rest)) = x.split_once('@') else { continue };
                        let (t, rate) = rest.split_once('/').map_or((rest, "0"), |(a, b)| (a, b));
                        if let (Ok(n), Ok(t), Ok(r)) = (n.trim().parse::<u64>(), t.trim().parse::<f64>(), rate.trim().parse::<u64>()) {
                            fl.push((n, (t * 1000.0) as u64, r, 0));
                        }
                    }
                }
                let model = mm3("prop_am_com_cash_bundle_01e");
                for f in fl.iter_mut() {
                    if world < f.1 || f.3 >= f.0 {
                        continue;
                    }
                    let due = if f.2 == 0 { f.0 } else { ((world - f.1) * f.2 / 1000 + 1).min(f.0) };
                    while f.3 < due {
                        let i = f.3;
                        let at = [pos[0] - 1.5 + (i % 20) as f32 * 0.15, pos[1] + 3.0 + (i / 20) as f32 * 0.25, pos[2] - 0.9];
                        let mut p = Prop::new(model, at, 0.0, true, None, now + 45_000 + (f.0 * 1000 / f.2.max(1)).min(120_000), now);
                        p.tries = 1;
                        s.props.push(p);
                        f.3 += 1;
                    }
                    if f.3 == f.0 {
                        tracing::info!("rooms flood: {} props asked (from world {} at {} a second)", f.0, f.1, if f.2 == 0 { "once".to_owned() } else { f.2.to_string() });
                    }
                }
            }
            // LARP_ROOMS_WANTED=<level>@<world s>: VI_RAISE_PLAYER_WANTED_LEVEL.
            if let Some((l, t)) = switch("LARP_ROOMS_WANTED").and_then(|v| v.split_once('@').and_then(|(l, t)| Some((l.trim().parse::<u64>().ok()?, (t.trim().parse::<f64>().ok()? * 1000.0) as u64)))) {
                static DONE_W: AtomicBool = AtomicBool::new(false);
                if world >= t && !DONE_W.swap(true, Ordering::Relaxed) {
                    call(image + Addr(0x3e9_1db0), &[me[0], me[1], l]);
                    tracing::info!("rooms wanted: raised to {l} (world {world})");
                }
            }
            // LARP_ROOMS_FIXTURE=<home hex>/<group>/<on|off>@<world s>|...: the
            // app's set_fixture, by a test.
            if let Some(v) = switch("LARP_ROOMS_FIXTURE") {
                static DONE_FIX: AtomicU64 = AtomicU64::new(0);
                let list: Vec<(u32, String, bool, u64)> = v.split('|').filter_map(|x| {
                    let (a, t) = x.split_once('@')?;
                    let mut it = a.split('/');
                    Some((u32::from_str_radix(it.next()?.trim(), 16).ok()?, it.next()?.trim().to_owned(), it.next()?.trim() == "on", (t.trim().parse::<f64>().ok()? * 1000.0) as u64))
                }).collect();
                let done = DONE_FIX.load(Ordering::Relaxed) as usize;
                if let Some((h, g, o, _)) = list.get(done).filter(|x| world >= x.3) {
                    DONE_FIX.store(done as u64 + 1, Ordering::Relaxed);
                    let ok = set_fixture(*h, g, *o);
                    tracing::info!("rooms fixture test: {h:08x} {g} {} -> {ok}; has {}", if *o { "on" } else { "off" }, has_fixture(*h, g));
                }
            }
            // LARP_GYM_PROBE=<model>@<world s>|navmesh:<x>,<y>,<r>@<world s>|...
            // (design\ANIMATIONS.md 1.3, G1 and G2; the owner wants the
            // game's own exercises): for the nearest made prop of the model,
            // its place, table heading and interior; the anchor 0.28 m on its
            // forward side (where the game walks him, run 650); navmesh there
            // (IS_NAVMESH_LOADED_IN_AREA as two corners, and as the anchor
            // and the player); GET_SAFE_COORD_FOR_PED at the anchor; the
            // prop's scenario point array (count, the out block, a block it
            // points to, and each point's type, place and heading). navmesh:
            // ADD_NAVMESH_REQUIRED_REGION there, then
            // ARE_ALL_NAVMESH_REGIONS_LOADED once a second for 15 s.
            if let Some(v) = switch("LARP_GYM_PROBE") {
                static DONE_GYM: AtomicU64 = AtomicU64::new(0);
                static NAV_UNTIL: AtomicU64 = AtomicU64::new(0);
                static NAV_NEXT: AtomicU64 = AtomicU64::new(0);
                let list: Vec<(String, u64)> = v.split('|').filter_map(|x| x.rsplit_once('@').and_then(|(a, t)| Some((a.trim().to_owned(), (t.trim().trim_start_matches('w').parse::<f64>().ok()? * 1000.0) as u64)))).collect();
                let done = DONE_GYM.load(Ordering::Relaxed) as usize;
                if let Some((what, _)) = list.get(done).filter(|x| world >= x.1) {
                    DONE_GYM.store(done as u64 + 1, Ordering::Relaxed);
                    if let Some(n) = what.strip_prefix("navmesh:") {
                        let v: Vec<f32> = n.split(',').filter_map(|x| x.trim().parse().ok()).collect();
                        if v.len() >= 3 {
                            call(image + ADD_NAVMESH_REQUIRED_REGION, &[u64::from(v[0].to_bits()), u64::from(v[1].to_bits()), u64::from(v[2].to_bits())]);
                            NAV_UNTIL.store(world + 15_000, Ordering::Relaxed);
                            tracing::info!("gym probe: navmesh region asked at ({:.2} {:.2}) radius {:.1}; all loaded now {}", v[0], v[1], v[2], call(image + ARE_ALL_NAVMESH_LOADED, &[])[0] & 0xff);
                        }
                    } else if let Some(rest) = what.strip_prefix("near:") {
                        // near:<model>[:<m>]: put him <m> (0.9) from the nearest
                        // object of that model in the pool that is not ours (a
                        // map piece, e.g. the condo's own kettlebells), on his
                        // side of it, facing it.
                        let (model, d) = rest.split_once(':').map_or((rest, 0.9f32), |(m, d)| (m, d.trim().parse().unwrap_or(0.9)));
                        gym_near(image, me, s, pos, model.trim(), d);
                    } else {
                        gym_probe(image, me, s, pos, what);
                    }
                }
                if world < NAV_UNTIL.load(Ordering::Relaxed) && world >= NAV_NEXT.load(Ordering::Relaxed) {
                    NAV_NEXT.store(world + 1000, Ordering::Relaxed);
                    tracing::info!("gym probe: navmesh regions all loaded {} (world {world})", call(image + ARE_ALL_NAVMESH_LOADED, &[])[0] & 0xff);
                }
            }
            // LARP_WALK_TO=<label>:<x>,<y>,<z>@<world s>|... (CRUISE-SHIP-REAL.md
            // E4: do the docked ship's decks join on foot?): the player sent
            // there by the game's path-finder (TASK_GO_TO_COORD_ANY_MEANS
            // 0x44c5ef0, running); his place logged every 2 s for 90 s, until
            // within 2 m ("reached") or 10 s in which he moved less than 0.5 m
            // ("stuck"; run 848's route first led away from the target).
            if let Some(v) = switch("LARP_WALK_TO") {
                static DONE_WALK: AtomicU64 = AtomicU64::new(0);
                static WALK: Mutex<Option<(String, [f32; 3], u64, u64, [f32; 3], u64)>> = Mutex::new(None);
                let list: Vec<(String, [f32; 3], u64)> = v.split('|').filter_map(|x| {
                    let (a, t) = x.rsplit_once('@')?;
                    let (label, xyz) = a.split_once(':')?;
                    let n: Vec<f32> = xyz.split(',').filter_map(|n| n.trim().parse().ok()).collect();
                    Some((label.trim().to_owned(), [*n.first()?, *n.get(1)?, *n.get(2)?], (t.trim().trim_start_matches('w').parse::<f64>().ok()? * 1000.0) as u64))
                }).collect();
                let done = DONE_WALK.load(Ordering::Relaxed) as usize;
                let mut walk = WALK.lock().unwrap_or_else(|e| e.into_inner());
                if let Some((label, to, _)) = list.get(done).filter(|x| world >= x.2) {
                    DONE_WALK.store(done as u64 + 1, Ordering::Relaxed);
                    let q = place(*to);
                    call(image + Addr(0x44c_5ef0), &[me[0], me[1], q[0], q[1], u64::from(2.0f32.to_bits()), 0, 0, 0, 0, 0]);
                    tracing::info!("walk {label}: from ({:.1} {:.1} {:.1}) to ({:.1} {:.1} {:.1}), {:.1} m (world {world})", pos[0], pos[1], pos[2], to[0], to[1], to[2], dist(pos, *to));
                    *walk = Some((label.clone(), *to, world, world + 2000, pos, world));
                }
                if let Some((label, to, since, next, anchor, anchor_at)) = walk.clone() {
                    if world >= next {
                        let d = dist(pos, to);
                        let (anchor, anchor_at) = if dist(pos, anchor) > 0.5 { (pos, world) } else { (anchor, anchor_at) };
                        let end = if d < 2.0 { Some("reached") } else if world > anchor_at + 10_000 { Some("stuck") } else if world > since + 90_000 { Some("out of time") } else { None };
                        tracing::info!("walk {label}: at ({:.1} {:.1} {:.1}), {d:.1} m to go after {} s{}", pos[0], pos[1], pos[2], (world - since) / 1000, end.map_or(String::new(), |e| format!(": {e}")));
                        *walk = if end.is_some() { None } else { Some((label, to, since, world + 2000, anchor, anchor_at)) };
                    }
                }
            }
            // LARP_PLACE_LOG=<from s>-<to s> (a test: does the game's own lift
            // carry him?): his place, heading and interior once a second.
            if let Some((a, b)) = switch("LARP_PLACE_LOG").and_then(|v| {
                let (a, b) = v.split_once('-')?;
                Some(((a.trim().trim_start_matches('w').parse::<f64>().ok()? * 1000.0) as u64, (b.trim().trim_start_matches('w').parse::<f64>().ok()? * 1000.0) as u64))
            }) {
                static NEXT_PLACE: AtomicU64 = AtomicU64::new(0);
                if world >= a && world <= b && world >= NEXT_PLACE.load(Ordering::Relaxed) {
                    NEXT_PLACE.store(world + 1000, Ordering::Relaxed);
                    let interior = call(image + GET_INTERIOR_FROM_ENTITY, &[me[0], me[1]])[0] as u32;
                    let hd = f32::from_bits(call(image + GET_ENTITY_HEADING, &[me[0], me[1]])[0] as u32);
                    tracing::info!("place: ({:.2} {:.2} {:.2}) heading {hd:.0}, interior {interior:#x} (world {world})", pos[0], pos[1], pos[2]);
                }
            }
            if switch("LARP_CRUISE_SURFACES").as_deref() == Some("1") {
                ship_collision_scan(image, world);
            }
            if switch("LARP_CRUISE_SCAN").as_deref() == Some("1") {
                static SHIP_SCAN: AtomicU64 = AtomicU64::new(0);
                let pass = SHIP_SCAN.load(Ordering::Relaxed);
                if pass < 8 && world >= 22_000 + pass * 11_000 {
                    SHIP_SCAN.store(pass + 1, Ordering::Relaxed);
                    if POOLS.lock().unwrap_or_else(|e| e.into_inner()).is_empty() {
                        census(image);
                    }
                    tracing::info!("ship census: observer {pos:?} world {world}");
                    near_pool(image, [317.96, -283.34, 30.0], 180.0, &format!("ship scan {}", pass + 1), true);
                }
            }
            // LARP_RAY_ENTITY=<label>:<x>,<y>,<z from>,<z to>@<world s>|... (E1):
            // a ray down; what it hit: place, entity handle, model, entity type.
            if let Some(v) = switch("LARP_RAY_ENTITY") {
                static DONE_RAY: AtomicU64 = AtomicU64::new(0);
                let list: Vec<(String, Vec<f32>, u64)> = v.split('|').filter_map(|x| {
                    let (a, t) = x.rsplit_once('@')?;
                    let (label, xyz) = a.split_once(':')?;
                    Some((label.trim().to_owned(), xyz.split(',').filter_map(|n| n.trim().parse().ok()).collect(), (t.trim().trim_start_matches('w').parse::<f64>().ok()? * 1000.0) as u64))
                }).collect();
                let done = DONE_RAY.load(Ordering::Relaxed) as usize;
                if let Some((label, n, _)) = list.get(done).filter(|x| world >= x.2 && x.1.len() >= 4) {
                    DONE_RAY.store(done as u64 + 1, Ordering::Relaxed);
                    let (pa, pb) = (place([n[0], n[1], n[2]]), place([n[0], n[1], n[3]]));
                    let h = call(image + LOS_PROBE, &[pa[0], pa[1], pb[0], pb[1], 0xffff_ffff, 0, 0, 7])[0];
                    let (mut hit, mut end, mut normal, mut ent) = ([0u64; 4], [0u64; 4], [0u64; 4], [0u64; 4]);
                    call(image + SHAPE_RESULT, &[h, hit.as_mut_ptr() as u64, end.as_mut_ptr() as u64, normal.as_mut_ptr() as u64, ent.as_mut_ptr() as u64, 0]);
                    let e = unplace(&end);
                    let handle = [ent[0], ent[1]];
                    let (model, kind) = if handle != [0; 2] { (call(image + GET_ENTITY_MODEL, &[ent[0], ent[1]])[0], call(image + Addr(0x3c0_a9e0), &[ent[0], ent[1]])[0]) } else { (0, 0) };
                    tracing::info!("ray {label}: hit {} at ({:.2} {:.2} {:.2}); entity {handle:x?} model {model:#018x} type {kind} (0 none, 1 ped, 2 vehicle, 3 object)", hit[0] & 0xff, e[0], e[1], e[2]);
                }
            }
            // LARP_ROOMS_USE_SCEN=<x>,<y>,<z>,<radius>[,<ms>]@<world s>|...: the
            // player sent to the nearest scenario point there
            // (TASK_USE_NEAREST_SCENARIO_TO_COORD): the game's bed REST played
            // by a native, its point and type read by LARP_ROOMS_SCEN_WATCH.
            if let Some(v) = switch("LARP_ROOMS_USE_SCEN") {
                static DONE_SCEN: AtomicU64 = AtomicU64::new(0);
                let list: Vec<(Vec<f32>, u64)> = v.split('|').filter_map(|x| x.split_once('@').and_then(|(a, t)| Some((a.split(',').filter_map(|n| n.trim().parse().ok()).collect(), (t.trim().parse::<f64>().ok()? * 1000.0) as u64)))).collect();
                let done = DONE_SCEN.load(Ordering::Relaxed) as usize;
                if let Some((p, _)) = list.get(done).filter(|x| world >= x.1 && x.0.len() >= 4) {
                    DONE_SCEN.store(done as u64 + 1, Ordering::Relaxed);
                    let q = place([p[0], p[1], p[2]]);
                    let ms = p.get(4).map_or(u64::from(u32::MAX), |&m| m as u64);
                    call(image + USE_NEAREST_SCENARIO, &[me[0], me[1], q[0], q[1], u64::from(p[3].to_bits()), ms, 0, 0, 0, 0]);
                    tracing::info!("rooms use scen: the player sent to the nearest scenario point within {:.1} m of ({:.2} {:.2} {:.2}) (world {world})", p[3], p[0], p[1], p[2]);
                }
            }
            if s.probing.is_none() && s.probes.first().is_some_and(|p| world >= p.start) {
                let mut p = s.probes.remove(0);
                // A label ending in '~': x,y,z is the object (its floor place),
                // fx,fy,fz a point in the room; he is put at a standing point
                // beside the object (stand_point), facing it.
                if p.label.ends_with('~') {
                    let obj = p.at;
                    match stand_point(image, obj, p.face) {
                        Some(sp) => {
                            tracing::info!("rooms probe {}: standing point ({:.2} {:.2} {:.2}) for the object at ({:.2} {:.2} {:.2})", p.label, sp[0], sp[1], sp[2], obj[0], obj[1], obj[2]);
                            p.at = sp;
                        }
                        None => {
                            tracing::info!("rooms probe {}: no standing point found for ({:.2} {:.2} {:.2}); 1 m toward the room", p.label, obj[0], obj[1], obj[2]);
                            let (dx, dy) = (p.face[0] - obj[0], p.face[1] - obj[1]);
                            let l = (dx * dx + dy * dy).sqrt().max(0.01);
                            p.at = [obj[0] + dx / l, obj[1] + dy / l, obj[2] + 1.0];
                        }
                    }
                    p.face = [obj[0], obj[1], obj[2] + 0.5];
                }
                put(image, me, [p.at[0], p.at[1], p.at[2], 0.0]);
                let f = place(p.face);
                let h = probe_heading(p.face, p.at);
                call(image + SET_ENTITY_HEADING, &[me[0], me[1], u64::from(h.to_bits())]);
                let _ = f;
                tracing::info!("rooms probe {}: player put at ({:.2} {:.2} {:.2}), turned to face ({:.2} {:.2} {:.2}) (world {} ms)", p.label, p.at[0], p.at[1], p.at[2], p.face[0], p.face[1], p.face[2], world);
                // (A put is a jump: the game's actions that come with it are
                // not ones at a fixture, as after a door.)
                crate::shophud::note_jump();
                s.probing = Some((p, world, 0));
            }
            if let Some((p, t0, stage)) = s.probing.clone() {
                // The put lands a frame or two later and leaves him facing
                // north (run 194: every probe read heading 0): the turn is
                // made again for 1.5 s.
                // The game picks what it offers (a bed's REST or the book on
                // the nightstand, runs 209 and 212) by where he and the camera
                // look: the camera is cut to look along his heading too.
                if world < t0 + 2500 {
                    let h = probe_heading(p.face, p.at);
                    call(image + SET_ENTITY_HEADING, &[me[0], me[1], u64::from(h.to_bits())]);
                    call(image + SET_PED_DESIRED_HEADING, &[me[0], me[1], u64::from(h.to_bits())]);
                    call(image + CAM_CUT, &[u64::from(0f32.to_bits()), u64::from((-15f32).to_bits())]);
                }
                let due = [2000u64, 5000, 7500];
                if (stage as usize) < due.len() && world >= t0 + due[stage as usize] {
                    let mut target = [[0u64; 2]; 2];
                    let got0 = call(image + INTERACTION_TARGET, &[0, target[0].as_mut_ptr() as u64, 0, 1])[0] & 0xff;
                    let got1 = call(image + INTERACTION_TARGET, &[0, target[1].as_mut_ptr() as u64, 1, 1])[0] & 0xff;
                    let what = |h: [u64; 2]| {
                        if h == [0; 2] {
                            return "none".to_owned();
                        }
                        let m = call(image + GET_ENTITY_MODEL, &[h[0], h[1]])[0] as u32;
                        let at = unplace(&call(image + GET_ENTITY_COORDS, &[h[0], h[1], 1]));
                        format!("model {m:#010x} at ({:.2} {:.2} {:.2})", at[0], at[1], at[2])
                    };
                    let health = call(image + GET_ENTITY_HEALTH, &[me[0], me[1]])[0] as i32;
                    let (hh, mm) = (call(image + CLOCK_HOURS, &[])[0] as i32, call(image + CLOCK_MINUTES, &[])[0] as i32);
                    let scenario = call(image + USING_ANY_SCENARIO, &[me[0], me[1], 0])[0] & 0xff;
                    let heading = f32::from_bits(call(image + GET_ENTITY_HEADING, &[me[0], me[1]])[0] as u32);
                    // IS_ENTITY_IN_WATER (a pool or the sea under him).
                    let wet = call(image + Addr(0x3c0_e0a0), &[me[0], me[1]])[0] & 0xff;
                    tracing::info!(
                        "rooms probe {} +{} ms: interaction target {got0} {} / {got1} {}; health {health}; clock {hh:02}:{mm:02}; using a scenario {scenario}; in water {wet}; player at ({:.2} {:.2} {:.2}) heading {heading:.0}",
                        p.label,
                        due[stage as usize],
                        what(target[0]),
                        what(target[1]),
                        pos[0],
                        pos[1],
                        pos[2]
                    );
                    shot(&format!("probe {} +{}", p.label, due[stage as usize]));
                    // LARP_ROOMS_PROBE_LOOK=1: at the first stage also the map
                    // rays (walls) and a 12 m listing from where he stands.
                    // LARP_ROOMS_PROBE_LOOK=2: the walls and a floor map.
                    // LARP_ROOMS_PROBE_LOOK=3: both (R10: the keys of a map
                    // object and the floor round it).
                    let look = switch("LARP_ROOMS_PROBE_LOOK");
                    if stage == 0 && matches!(look.as_deref(), Some("2") | Some("3")) {
                        walls(image, pos);
                        floormap(image, pos, &p.label);
                    }
                    if stage == 0 && matches!(look.as_deref(), Some("1") | Some("3")) {
                        if look.as_deref() == Some("1") {
                            walls(image, pos);
                        }
                        if POOLS.lock().unwrap_or_else(|e| e.into_inner()).is_empty() {
                            census(image);
                        }
                        near(image, pos, 12.0, &format!("probe {}", p.label));
                    }
                    s.probing = if stage as usize + 1 < due.len() { Some((p, t0, stage + 1)) } else { None };
                }
            }
        }
        if let Some(k) = s.views_at.iter().position(|&t| now >= t) {
            s.views_at.remove(k);
            tracing::info!("rooms views: six views from ({:.2} {:.2} {:.2})", pos[0], pos[1], pos[2]);
            // (Run 154: camera cuts alone did not turn the view; turning the
            // player does, as for LARP_ROOMS_CAM.)
            s.turns = (0..6).map(|j| (now + j * 2500, Some(j as f32 * 60.0))).collect();
        }
        if let Some(k) = s.turns.iter().position(|c| now >= c.0) {
            match s.turns.remove(k).1 {
                Some(h) => {
                    call(image + SET_ENTITY_HEADING, &[me[0], me[1], u64::from(h.to_bits())]);
                    call(image + SET_PED_DESIRED_HEADING, &[me[0], me[1], u64::from(h.to_bits())]);
                    call(image + CAM_CUT, &[u64::from(0f32.to_bits()), u64::from((-12f32).to_bits())]);
                    s.turns.push((now + 1800, None));
                }
                None => {
                    let h = f32::from_bits(call(image + GET_ENTITY_HEADING, &[me[0], me[1]])[0] as u32);
                    tracing::info!("rooms views: frame with the player facing {h:.0}");
                    shot("view");
                }
            }
        }
        if let Some(k) = s.scout_cams.iter().position(|c| now >= c.0) {
            // (Run 152: a frame asked in the same tick as the cut showed the
            // view before it.)
            match s.scout_cams.remove(k).1 {
                Some(rel) => {
                    call(image + CAM_CUT, &[u64::from(rel.to_bits()), u64::from((-15f32).to_bits())]);
                    s.scout_cams.push((now + 1000, None));
                }
                None => shot("turned"),
            }
        }
        if s.allsets_at.is_some_and(|t| now >= t) {
            s.allsets_at = None;
            all_sets(image);
        }
        if let Some((mut sets, at)) = s.seton.clone().filter(|x| now >= x.1) {
            let _ = at;
            s.seton = None;
            // `auto`: every inactive set of the player's interior.
            if sets.is_empty() {
                let interior = call(image + GET_INTERIOR_FROM_ENTITY, &[me[0], me[1]])[0] as u32;
                sets = sets_of(image, interior).into_iter().map(|h| (interior, h)).collect();
                tracing::info!("rooms seton: auto: interior {interior:#x}, {} sets", sets.len());
            }
            for (interior, set) in sets {
                let before = call(image + IS_SET_ACTIVE, &[u64::from(interior), u64::from(set)])[0] & 0xff;
                call(image + ACTIVATE_SET, &[u64::from(interior), u64::from(set), 0, 1]);
                let after = call(image + IS_SET_ACTIVE, &[u64::from(interior), u64::from(set)])[0] & 0xff;
                tracing::info!("rooms seton: interior {interior:#x} set {set:#010x}: active {before} -> {after}");
            }
            shot("set on");
        }
        // LARP_ROOMS_CAM=1 (frames): once a visit's props are in, the player
        // turned to the room's middle and the camera cut behind him; frames
        // 2.5 s and 5 s later.
        if let Some(t) = s.cam_due.filter(|&t| now >= t) {
            s.cam_due = None;
            if let (Some(i), Some("1")) = (s.room, switch("LARP_ROOMS_CAM").as_deref()) {
                let c = s.table[i].at;
                let view = (-(c[0] - pos[0])).atan2(c[1] - pos[1]).to_degrees().rem_euclid(360.0);
                call(image + SET_ENTITY_HEADING, &[me[0], me[1], u64::from(view.to_bits())]);
                call(image + SET_PED_DESIRED_HEADING, &[me[0], me[1], u64::from(view.to_bits())]);
                let actual = f32::from_bits(call(image + GET_ENTITY_HEADING, &[me[0], me[1]])[0] as u32);
                let mut rel = (view - actual + 540.0).rem_euclid(360.0) - 180.0;
                // LARP_ROOMS_CAM_REL=<deg>,... (one per visit, a test of the
                // cut's convention) and LARP_ROOMS_CAM_PITCH=<deg> (-10).
                if let Some(r) = switch("LARP_ROOMS_CAM_REL").and_then(|v| v.split(',').nth(s.cycles.saturating_sub(1) as usize).and_then(|x| x.trim().parse::<f32>().ok())) {
                    rel = r;
                }
                let pitch = switch("LARP_ROOMS_CAM_PITCH").and_then(|v| v.parse::<f32>().ok()).unwrap_or(-10.0);
                call(image + CAM_CUT, &[u64::from(rel.to_bits()), u64::from(pitch.to_bits())]);
                tracing::info!("rooms: camera: player turned to {view:.0} (reads {actual:.0}), camera cut {rel:.0} relative");
                s.cam_shots.extend([t + 2500, t + 5000]);
            }
        }
        if let Some(k) = s.cam_shots.iter().position(|&t| now >= t) {
            s.cam_shots.remove(k);
            shot("room view");
        }
        // The deletes, 1.5 s on: gone, or refused.
        if s.going.iter().any(|g| now >= g.2 + 1500) {
            let (mut gone_n, mut kept) = (0, 0);
            let mut left = Vec::new();
            for g in std::mem::take(&mut s.going) {
                if now < g.2 + 1500 {
                    left.push(g);
                } else if call(image + DOES_ENTITY_EXIST, &[g.0[0], g.0[1]])[0] & 0xff != 0 {
                    kept += 1;
                    tracing::info!("rooms: prop {:#x} entity {:x?} still exists 1.5 s after DELETE_OBJECT", g.1, g.0);
                } else {
                    gone_n += 1;
                }
            }
            s.going = left;
            s.deleted += gone_n;
            s.refused += kept;
            tracing::info!("rooms: deletes checked: {gone_n} gone, {kept} still there; totals made {} failed {} deleted {} refused {}", s.made, s.failed, s.deleted, s.refused);
        }
        // The maker's script thread still there? (IS_THREAD_ACTIVE every 2 s;
        // LARP_ROOMS_MAKER_DEAD=<s> pretends it went, a test of the take-over.)
        if let Some(m) = s.maker {
            let forced = s.maker_dead_at.is_some_and(|t| now >= t);
            if forced || now >= s.maker_checked + 2000 {
                s.maker_checked = now;
                let alive = !forced && call(image + IS_THREAD_ACTIVE, &[u64::from(m.thread), 0])[0] & 0xff != 0;
                if !alive {
                    s.maker_dead_at = None;
                    let owned = s.props.iter().filter(|p| p.thread == m.thread && p.state == PropState::Made).count();
                    tracing::warn!("rooms: maker thread {:#x} {} ({owned} props it made in the world): a new maker takes them over", m.thread, if forced { "treated as gone (test)" } else { "is gone" });
                    s.dead_threads.push(m.thread);
                    s.bad_threads.push(m.thread);
                    s.maker = None;
                }
            }
        }
        // LARP_ROOMS_SAVE=<s>: the game asked to write its save
        // (_QUEUE_SAVEGAME_OPERATION(0)); its status logged for 15 s.
        if let Some(k) = s.save_at.iter().position(|&t| now >= t) {
            s.save_at.remove(k);
            let queued = call(image + QUEUE_SAVE, &[0])[0] & 0xff;
            tracing::info!("rooms save: asked: queued {queued}, status {}; props in the world {}", call(image + SAVE_STATUS, &[0])[0] as i64, s.props.iter().filter(|p| p.state == PropState::Made).count());
            s.save_watch = now + 15_000;
        }
        if now < s.save_watch && now % 1000 < 110 {
            tracing::info!("rooms save: status {}", call(image + SAVE_STATUS, &[0])[0] as i64);
        }
        rooms(image, me, pos, s, now);
        sync_extras(image, s, me, pos, now);
        let patrol = s.maker.filter(|m| m.thread != thread && s.palmer.needs_patrol(pos));
        PATROL_THREAD.store(patrol.map_or(0, |m| m.thread), Ordering::Relaxed);
        // Tests on the maker thread (the script camera must be its own).
        if s.maker.is_some_and(|m| m.thread == thread) {
            if let Some(world) = larp_hle::settings::shop::world_ms() {
                alone(image, me, s, now, world);
                shots(image, me, s, world);
                stretch::tick(image, me, s, now, world);
                s.island.tick(image, pos, now);
                if crate::shopisland::listed() {
                    islandcouriers::tick(image, me, pos, s, now);
                    islandsecurity::tick(image, me, pos, s, now);
                    islandgym::tick(image, pos, s, now);
                    islandpiles::tick(image, pos, s, now);
                }
                s.palmer.tick(image, me, pos, now);
                lottest::tick(image, me, s, now, world);
                lottest::delivery::tick(image, me, now);
                yacht::tick(image, me, s, now);
                cruise::tick(image, me, s, now);
                staff::tick(image, me, s, now);
                fitness::tick(image, me, now);
                bribes::makers(image, s, now, pos);
                if s.handoff.is_some() { studio::check_handoff(image, me, s, pos, world); }
                crate::shophome::fades(image, now);
                bed_camera(image, s);
                cruise::tests(world);
                if guards::enabled() {
                    guards::maker_tick(image, me, s, now, world);
                }
                if let Some(native) = s.maker.as_ref().map(|m| m.native) {
                    lot::maker_tick(image, native, me, now);
                    rescue::tick(image, native, me, now);
                    rides::tick(image, native, me, now);
                    let open = dealer_truck::tick(image, native, me, now);
                    dealer::tick(image, native, me, now, open);
                    hangar::tick(image, native, me, now);
                }
            }
            let asked: Vec<Extra> = std::mem::take(&mut *TEST_PROPS.lock().unwrap_or_else(|e| e.into_inner()));
            let mut skipped = 0;
            for x in &asked {
                if lootable(x.model) {
                    skipped += 1;
                    continue;
                }
                let mut p = Prop::new(x.model, x.at, x.heading, x.nosnap, None, u64::MAX, now);
                p.tilt = x.tilt;
                s.props.push(p);
            }
            if !asked.is_empty() {
                tracing::info!("rooms: {} test props asked, {skipped} skipped (the game offered their model as loot); object pool {:?}, script entity table {:?} (in use, capacity)", asked.len() - skipped, object_pool(image), script_pool(image));
            }
        }
        let pending = needs_maker(s, now);
        let mine = s.maker.is_some_and(|m| m.thread == thread) || s.props.iter().any(|p| p.thread == thread && matches!(p.state, PropState::Making | PropState::Late | PropState::Made));
        // The new maker takes over the props of a gone one (SET_ENTITY_AS_MISSION_ENTITY
        // makes the calling script their owner), so they can be deleted.
        if s.maker.is_some_and(|m| m.thread == thread) {
            let mut n = 0;
            for p in s.props.iter_mut().filter(|p| p.state == PropState::Made && s.dead_threads.contains(&p.thread)) {
                call(image + SET_ENTITY_AS_MISSION_ENTITY, &[p.entity[0], p.entity[1], 1, 1]);
                p.thread = thread;
                n += 1;
            }
            if n > 0 {
                tracing::info!("rooms: {n} props taken over by thread {thread:#x}");
            }
        }
        let made_before = s.made;
        if mine {
            props(image, thread, s, now);
        }
        // The door waits on this visit even when an unrelated site has
        // exhausted the maker's budget. Hide-only rooms are ready at once.
        if let Some(i) = s.room {
            let ready = visit_furnished(&s.props, i, s.table[i].home, u64::from(s.cycles), now);
            READY_ROOM.store(if ready { i as u64 + 1 } else { 0 }, Ordering::Relaxed);
        }

        // Publish newly made pieces in the same step as placement. A prompt
        // can arrive well before the old one-second cache was refreshed.
        static NEXT_GYM: AtomicU64 = AtomicU64::new(0);
        if gym_ready() && (s.made != made_before || now >= NEXT_GYM.load(Ordering::Relaxed)) {
            NEXT_GYM.store(now + 100, Ordering::Relaxed);
            let mut pieces = Vec::new();
            for p in &s.props {
                if p.state != PropState::Made || p.entity == [0; 2] || gone(p, s.room, now) || p.preview || !gym_piece(p.model) {
                    continue;
                }
                if call(image + DOES_ENTITY_EXIST, &p.entity)[0] & 0xff != 0
                    && call(image + GET_ENTITY_MODEL, &p.entity)[0] == p.model {
                    pieces.push(GymPiece { model: p.model, at: p.at, entity: p.entity });
                }
            }
            if !pieces.is_empty() && call(image + Addr(0x4bd_0030), &[me[0], me[1], 1])[0] & 0xff != 0 {
                pieces.clear();
            }
            GYM.lock().unwrap_or_else(|e| e.into_inner()).refresh(me, pos, pieces, now);
        }
        pending
    }
}

fn next_tick(now: u64, scan: u64, editing: bool) -> u64 {
    if editing { (now + 16).min(scan) } else { scan }
}

fn needs_maker(s: &Rooms, now: u64) -> bool {
    air::active() || s.props.iter().any(|p| {
        matches!(p.state, PropState::Asked | PropState::Making | PropState::Late)
            || p.state == PropState::Made && gone(p, s.room, now)
    })
}

/// Whether a made prop is to go: its room is not the one the player is in,
/// or a test prop's time is up.
fn gone(p: &Prop, room: Option<usize>, now: u64) -> bool {
    match p.room {
        Some(r) => room != Some(r),
        None => now >= p.until,
    }
}

/// Static props use a visit number. Editable pieces, including purchased
/// groups, use a home key and expiry instead. Late tasks are polled in the
/// background and must not hold a door open indefinitely.
fn visit_furnished(props: &[Prop], room: usize, home: Option<u32>, visit: u64, now: u64) -> bool {
    !props.iter().any(|p| {
        matches!(p.state, PropState::Asked | PropState::Making)
            && match p.room {
                Some(i) => i == room && p.until == visit,
                None => p.furniture.is_some() && home.is_some() && p.extra == home && p.until > now,
            }
    })
}

/// Asks the capture for a frame (a file `now` in `LARP_CAPTURE`).
fn shot(why: &str) {
    if let Some(dir) = switch("LARP_CAPTURE") {
        let _ = std::fs::write(std::path::Path::new(&dir).join("now"), b"");
        tracing::info!("rooms: frame asked for ({why})");
    }
}

/// The rooms: the player in a room's radius (and in the interior there)
/// asks for its props; away from it for 1 s, they are deleted.
///
/// # Safety
/// As `call`.
unsafe fn rooms(image: usize, me: [u64; 2], pos: [f32; 3], s: &mut Rooms, now: u64) {
    // SAFETY: by contract, throughout.
    unsafe {
        // The shell's interior pinned once the player is within 40 m of a
        // room (else it may not be there when he is put inside: run 141),
        // let go beyond 60 m.
        // (A room bound to a home is pinned by shopentry.rs's door logic, not
        // here: run 150, unpinning it here made every later entry wait 8 s.)
        let native = crate::shopentry::native_streaming();
        let near = s.table.iter().position(|r| !native && r.home.is_none() && dist(pos, r.at) < r.radius + 40.0);
        if !native && let Some((i, interior)) = s.pinned {
            if dist(pos, s.table[i].at) > s.table[i].radius + 60.0 && s.room.is_none() {
                if interior != 0 {
                    call(image + UNPIN_INTERIOR, &[u64::from(interior)]);
                }
                tracing::info!("rooms: away from {}: its interior {interior:#x} unpinned", s.table[i].name);
                s.pinned = None;
                s.ready = false;
            }
        }
        if let (None, Some(i)) = (s.pinned, near) {
            let p = place(s.table[i].at);
            let interior = call(image + GET_INTERIOR_AT_COORDS, &[p[0], p[1]])[0] as u32;
            if interior != 0 {
                call(image + PIN_INTERIOR, &[u64::from(interior)]);
            }
            tracing::info!("rooms: near {}: its interior {interior:#x} pinned", s.table[i].name);
            s.pinned = Some((i, interior));
            s.ready = false;
        }
        // A save loaded with the player inside a home's room (the first 20 s
        // of the world). The props are not in the save (0 of the room's
        // models there, runs 152 and 158 to 161), and the title itself moves
        // him out about 4 s after the load (onto the street by the shell). He
        // is put at the home's door instead: a save in the condo resumes at
        // the condo's door.
        if now < 20_000 && s.room.is_none() && s.began_in.is_none() {
            if let Some(i) = (0..s.table.len()).find(|&i| s.table[i].home.is_some() && dist(pos, s.table[i].at) < s.table[i].radius) {
                let models: Vec<u64> = s.table[i].props.iter().map(|p| p.0).collect();
                let mut orphans = 0;
                if let Some(p) = read_u64(image + OBJECT_POOL).and_then(|o| pool_from(OBJECT_POOL.0, o as usize)) {
                    for k in live(&p) {
                        if let Some(b) = read(p.storage + k * p.stride, 0x90) {
                            let key = read_u64(u64_at(&b, 0x20) as usize + 0x60).unwrap_or(0);
                            if b.get(0x30) == Some(&4) && models.contains(&key) && dist(entity_place(&b), s.table[i].at) < s.table[i].radius {
                                orphans += 1;
                            }
                        }
                    }
                }
                tracing::info!("rooms: the world began with the player inside {} ({orphans} of its props' models already in the room): he goes to its door", s.table[i].name);
                // Not before 20 s: right after a load the title keeps the player
                // hanging where he is put until its own release at about 19 s, and
                // put 3.4 km away at 7 s he fell through the unloaded ground
                // (runs 160, 161; held with FREEZE or not).
                s.began_in = Some((i, 20_000));
            }
        }
        // Done once the door has been used (Hold Y while held there).
        if s.began_in.is_some_and(|b| b.1 != 0) && (s.room.is_some() || PREPARE.lock().unwrap_or_else(|e| e.into_inner()).is_some()) {
            call(image + FREEZE_ENTITY_POSITION, &[me[0], me[1], 0]);
            s.began_in = s.began_in.map(|b| (b.0, 0));
            tracing::info!("rooms: the door was used; the player no longer held at it");
        }
        // Put at the door, and again every 2 s until he is there (run 158: a
        // put just after the title's own move did not take), up to 40 s.
        if let Some((i, t)) = s.began_in.filter(|b| b.1 != 0 && now >= b.1) {
            // Still in the room (a story safehouse the title keeps him in): nothing to do.
            if t == 20_000 && dist(pos, s.table[i].at) < s.table[i].radius {
                s.began_in = Some((i, 0));
                tracing::info!("rooms: the player is still in {} 20 s after the load; left there", s.table[i].name);
            } else if let Some(door) = s.table[i].home.and_then(crate::shopentry::door_of) {
                let there = ((pos[0] - door[0]).powi(2) + (pos[1] - door[1]).powi(2)).sqrt() < 5.0;
                if there {
                    // Held still until the ground under the door is there (run
                    // 160: put 3.4 km away just after a load, he hung at z 7.42
                    // with no collision for 13 s, then fell through the world).
                    let ground = ray(image, [door[0], door[1], door[2] + 1.0], [door[0], door[1], door[2] - 6.0], 1);
                    if let Some((_, end)) = ground {
                        call(image + FREEZE_ENTITY_POSITION, &[me[0], me[1], 0]);
                        s.began_in = Some((i, 0));
                        tracing::info!("rooms: the player is at {}'s door, ground at z {:.2} ({} ms in)", s.table[i].name, end[2], now);
                    } else if now > 60_000 {
                        call(image + FREEZE_ENTITY_POSITION, &[me[0], me[1], 0]);
                        s.began_in = Some((i, 0));
                        tracing::info!("rooms: no ground under {}'s door after 60 s; the player let go", s.table[i].name);
                    } else {
                        call(image + FREEZE_ENTITY_POSITION, &[me[0], me[1], 1]);
                        s.began_in = Some((i, now + 1000));
                    }
                } else if now > 60_000 {
                    s.began_in = Some((i, 0));
                    tracing::info!("rooms: the player could not be put at {}'s door; he is at ({:.2} {:.2} {:.2})", s.table[i].name, pos[0], pos[1], pos[2]);
                } else {
                    put(image, me, door);
                    call(image + FREEZE_ENTITY_POSITION, &[me[0], me[1], 1]);
                    s.began_in = Some((i, now + 2000));
                    tracing::info!("rooms: the player put at {}'s door ({:.2} {:.2} {:.2}); he was at ({:.2} {:.2} {:.2}), {} ms in (planned {t})", s.table[i].name, door[0], door[1], door[2], pos[0], pos[1], pos[2], now);
                }
            } else {
                s.began_in = Some((i, 0));
            }
        }
        // A room bound to a home comes only through its door (prepare), not
        // by walking near (the shell may be a garage someone parks in).
        let prep_now = PREPARE.lock().unwrap_or_else(|e| e.into_inner()).map(|p| p.0);
        // The room he is in stays his until he is LEAVE_MARGIN beyond its
        // circle (2026-12-13: Bayside's housekeeper stands 9.58 m from its
        // middle, its circle 9 m: standing by her for her meal tore the room
        // down and took her, run 932; its second kettlebell is 9.17 m out).
        // Do not keep a private home active just because the pavement is
        // within its radius. An interrupted entry or a save change can
        // leave the owner at that spot with no current visit.
        let active = crate::shopentry::inside_home();
        let arriving = crate::shopentry::entering_home();
        let visiting = |r: &Room| !r.home.is_some_and(crate::shopentry::needs_ready_room)
            || active == r.home || arriving == r.home;
        let mut inside = s
            .room
            .filter(|&i| {
                i < s.table.len() && visiting(&s.table[i])
                    && (dist(pos, s.table[i].at) < s.table[i].radius + LEAVE_MARGIN
                        || (s.table[i].home == Some(doors::PENTHOUSE) && doors::terrace(pos)))
            })
            .or_else(|| {
                (0..s.table.len()).find(|&i| {
                    let r = &s.table[i];
                    dist(pos, r.at) < r.radius && visiting(r) && (r.home.is_none() || s.room == Some(i) || prep_now == Some(i)
                        || (r.home.is_some_and(crate::shopentry::needs_ready_room) && active == r.home))
                })
            });
        // A room asked for by its door is "in" until the player arrives
        // (or 20 s pass).
        {
            let mut prep = PREPARE.lock().unwrap_or_else(|e| e.into_inner());
            if let Some((i, since)) = prep.as_mut() {
                let t0 = *since.get_or_insert(now);
                // Done once the room is made (not merely "in": run 172, a
                // home whose door is within the room's radius cleared the ask
                // before the room was made, and it never was).
                if s.room == Some(*i) || !visiting(&s.table[*i]) || now > t0 + 20_000 {
                    *prep = None;
                } else if inside.is_none() {
                    inside = Some(*i);
                }
            }
        }
        match (s.room, inside) {
            (None, Some(i)) => {
                let r = &s.table[i];
                let here = call(image + GET_INTERIOR_FROM_ENTITY, &[me[0], me[1]])[0] as u32;
                let p = place(r.at);
                let shell = call(image + GET_INTERIOR_AT_COORDS, &[p[0], p[1]])[0] as u32;
                // Props only into a shell that is there (ready), or after
                // 8 s in the room anyway.
                let since = *s.away_since.get_or_insert(now);
                let ready = shell != 0 && call(image + IS_INTERIOR_READY, &[u64::from(shell)])[0] & 0xff != 0;
                if !ready && (r.home.is_some_and(crate::shopentry::needs_ready_room) || now < since + 8000) {
                    return;
                }
                s.ready = ready;
                s.cycles += 1;
                tracing::info!(
                    "rooms: in {} (visit {}): player interior {here:#x}, the room's {shell:#x} ready {ready} after {} ms; {} props asked; so far made {} failed {} deleted {} refused {}",
                    r.name,
                    s.cycles,
                    now - since,
                    r.props.len(),
                    s.made,
                    s.failed,
                    s.deleted,
                    s.refused
                );
                for &(model, at, heading, nosnap) in &r.props {
                    if furniture::base_kind(r, model, at).is_some() { continue; }
                    if s.cycles == 1 {
                        let obj = call(image + IS_MODEL_AN_OBJECT, &[model])[0] & 0xff;
                        let cd = call(image + IS_MODEL_IN_CDIMAGE, &[model])[0] & 0xff;
                        tracing::info!("rooms:   prop {model:#x} object {obj} in image {cd} at ({:.2} {:.2} {:.2}) heading {heading:.0}{}", at[0], at[1], at[2], if nosnap { " nosnap" } else { "" });
                    }
                    // (`until` holds a room prop's visit: a late one lands only in its own visit.)
                    s.props.push(Prop::new(model, at, heading, nosnap, Some(i), u64::from(s.cycles), now));
                }
                s.room = Some(i);
                // (A home's room, not a garage's: a garage's car can be got
                // into from inside.)
                let home_room = s.table[i].home.is_some_and(|h| crate::shopentry::WAYS.iter().any(|w| w.key == h && crate::shopentry::is_home(w)));
                IN_ROOM.store(home_room, Ordering::Relaxed);
                s.away_since = None;
                s.entered = now;
                // The hides of this visit: the room's own and those of the
                // home's groups that are on (`hide ... group <name>`).
                if let (Some(home), Some(orig)) = (s.table[i].home, table().get(i)) {
                    if !orig.group_hides.is_empty() {
                        let flags = display_flags(fixture_flags(home), gym_ready());
                        let on: Vec<&(u64, f32, bool, u8)> = orig.group_hides.iter().filter(|h| flags >> h.3 & 1 == 1).collect();
                        s.table[i].hides = orig.hides.iter().copied().chain(on.iter().filter(|h| !h.2).map(|h| (h.0, h.1))).collect();
                        s.table[i].maphides = orig.maphides.iter().copied().chain(on.iter().filter(|h| h.2).map(|h| (h.0, h.1))).collect();
                        tracing::info!("rooms: {} of {} grouped hides on this visit", on.len(), orig.group_hides.len());
                    }
                }
                let at = place(s.table[i].at);
                // The shell's own objects of the hide lines: those in the
                // object pool taken out by handle (put 40 m down, unseen,
                // held); the pass runs again as late ones stream in. Models
                // not found there (map buildings) get CREATE_MODEL_HIDE.
                let mine: Vec<[u64; 2]> = s.props.iter().map(|p| p.entity).collect();
                let found = strip(image, &s.table[i], &mut s.stripped, &mine);
                for &(model, r) in &s.table[i].maphides {
                    call(image + CREATE_MODEL_HIDE, &[at[0], at[1], u64::from(r.to_bits()), model, 1, 0]);
                }
                if !s.table[i].hides.is_empty() {
                    tracing::info!("rooms: strip: {} of the shell's objects taken out ({} of {} hide models found in the object pool so far); {} map models by CREATE_MODEL_HIDE", s.stripped.len(), found.len(), s.table[i].hides.len(), s.table[i].maphides.len());
                }
                // Again every 2 s for 60 s: a shell that was not ready when he
                // came (run 155: streaming stalled, the door's 8 s ran out and
                // the flat came in 30 s later) is stripped as it streams in.
                s.strip_at = (1..=30).map(|k| now + k * 2000).collect();
                s.ready_at = ready.then_some(now);
                if !s.table[i].sets.is_empty() {
                    let interior = call(image + GET_INTERIOR_AT_COORDS, &[at[0], at[1]])[0] as u32;
                    let mut n = 0;
                    for &(h, on) in &s.table[i].sets {
                        if on {
                            call(image + ACTIVATE_SET, &[u64::from(interior), u64::from(h), 0, 1]);
                        } else {
                            call(image + DEACTIVATE_SET, &[u64::from(interior), u64::from(h), 1]);
                        }
                        n += usize::from((call(image + IS_SET_ACTIVE, &[u64::from(interior), u64::from(h)])[0] & 0xff != 0) == on);
                    }
                    tracing::info!("rooms: interior {interior:#x}: {n} of {} entity sets switched as the room asks", s.table[i].sets.len());
                }

            }
            // (Not away while its door is still bringing him in: run 521's
            // second entry into the condo was made at the Y, and taken back
            // a second later as he still stood at the door.)
            (Some(i), None) if s.table[i].home.is_some() && crate::shopentry::entering_home() == s.table[i].home => {
                s.away_since = None;
            }
            (Some(i), None) => {
                let since = *s.away_since.get_or_insert(now);
                if now >= since + 1000 {
                    READY_ROOM.store(0, Ordering::Relaxed);
                    let at = place(s.table[i].at);
                    for &(model, r) in &s.table[i].maphides {
                        call(image + REMOVE_MODEL_HIDE, &[at[0], at[1], u64::from(r.to_bits()), model, 0]);
                    }
                    let back = s.stripped.len();
                    for (h, was) in std::mem::take(&mut s.stripped) {
                        if call(image + DOES_ENTITY_EXIST, &[h[0], h[1]])[0] & 0xff != 0 {
                            let q = place(was);
                            call(image + SET_ENTITY_COORDS_NO_OFFSET, &[h[0], h[1], q[0], q[1], 0, 0, 0, 0]);
                            call(image + SET_ENTITY_VISIBLE, &[h[0], h[1], 1]);
                        }
                    }
                    s.strip_at.clear();
                    if back > 0 {
                        tracing::info!("rooms: strip: {back} of the shell's objects put back");
                    }
                    if !s.table[i].sets.is_empty() {
                        let interior = call(image + GET_INTERIOR_AT_COORDS, &[at[0], at[1]])[0] as u32;
                        for &(h, on) in &s.table[i].sets {
                            if on {
                                call(image + DEACTIVATE_SET, &[u64::from(interior), u64::from(h), 1]);
                            } else {
                                call(image + ACTIVATE_SET, &[u64::from(interior), u64::from(h), 0, 1]);
                            }
                        }
                    }
                    tracing::info!("rooms: out of {}: its {} props to delete", s.table[i].name, s.props.iter().filter(|p| p.state != PropState::Deleted).count());
                    s.room = None;
                    IN_ROOM.store(false, Ordering::Relaxed);
                    s.away_since = None;
                }
            }
            (Some(i), Some(_)) => {
                s.away_since = None;
                // The home's fixture flags changed while he is inside: its
                // group hides worked out again and applied now. A group turned
                // off gives its objects back (all are put back, then the
                // strip takes again what the new list hides).
                let dirty = HIDES_DIRTY.load(Ordering::Relaxed);
                if dirty != 0 && s.table[i].home == Some(dirty) {
                    HIDES_DIRTY.store(0, Ordering::Relaxed);
                    if let Some(orig) = table().get(i) {
                        let flags = display_flags(fixture_flags(dirty), gym_ready());
                        let on: Vec<&(u64, f32, bool, u8)> = orig.group_hides.iter().filter(|h| flags >> h.3 & 1 == 1).collect();
                        let hides: Vec<(u64, f32)> = orig.hides.iter().copied().chain(on.iter().filter(|h| !h.2).map(|h| (h.0, h.1))).collect();
                        let maphides: Vec<(u64, f32)> = orig.maphides.iter().copied().chain(on.iter().filter(|h| h.2).map(|h| (h.0, h.1))).collect();
                        let at = place(s.table[i].at);
                        let fewer = s.table[i].hides.iter().any(|h| !hides.contains(h));
                        if fewer {
                            for (h, was) in std::mem::take(&mut s.stripped) {
                                if call(image + DOES_ENTITY_EXIST, &[h[0], h[1]])[0] & 0xff != 0 {
                                    let q = place(was);
                                    call(image + SET_ENTITY_COORDS_NO_OFFSET, &[h[0], h[1], q[0], q[1], 0, 0, 0, 0]);
                                    call(image + SET_ENTITY_VISIBLE, &[h[0], h[1], 1]);
                                }
                            }
                        }
                        for &(model, r) in &s.table[i].maphides {
                            call(image + REMOVE_MODEL_HIDE, &[at[0], at[1], u64::from(r.to_bits()), model, 0]);
                        }
                        s.table[i].hides = hides;
                        s.table[i].maphides = maphides;
                        let mine: Vec<[u64; 2]> = s.props.iter().map(|p| p.entity).collect();
                        let before = s.stripped.len();
                        let _ = strip(image, &s.table[i], &mut s.stripped, &mine);
                        for &(model, r) in &s.table[i].maphides {
                            call(image + CREATE_MODEL_HIDE, &[at[0], at[1], u64::from(r.to_bits()), model, 1, 0]);
                        }
                        tracing::info!("rooms: {}'s fixtures changed while inside: {} of {} grouped hides on now; {} objects taken out by the new list ({} in all)", s.table[i].name, on.len(), orig.group_hides.len(), s.stripped.len().saturating_sub(if fewer { 0 } else { before }), s.stripped.len());
                    }
                }
                // A room not ready at the first passes: passes go on until it
                // is (two minutes at most) and for 10 s after.
                if s.strip_at.is_empty() && s.ready_at.is_none() && now < s.entered + 120_000 {
                    s.strip_at.push(now + 2000);
                }
                if let Some(k) = s.strip_at.iter().position(|&t| now >= t) {
                    s.strip_at.remove(k);
                    let before = s.stripped.len();
                    let mine: Vec<[u64; 2]> = s.props.iter().map(|p| p.entity).collect();
                    let _ = strip(image, &s.table[i], &mut s.stripped, &mine);
                    if s.stripped.len() > before {
                        tracing::info!("rooms: strip: {} more of the shell's objects taken out (late ones), {} in all", s.stripped.len() - before, s.stripped.len());
                    }
                    // The map hides made again on the first five passes (10
                    // s): a hide made before its map object streams in does
                    // not take (the condo's blue cloth pile stayed when the
                    // room was ready after 1.4-1.8 s, R9 runs 600-601; it went
                    // when ready after 2.9 s, R1 run 295). Removed first, so
                    // one hide per model stands.
                    // Until 10 s after the room's interior is ready (run 652:
                    // Key Lento House was ready 55 s after the door, the
                    // first five passes' hides missed the cardboard).
                    if s.ready_at.is_none() {
                        let p = place(s.table[i].at);
                        let shell = call(image + GET_INTERIOR_AT_COORDS, &[p[0], p[1]])[0] as u32;
                        if shell != 0 && call(image + IS_INTERIOR_READY, &[u64::from(shell)])[0] & 0xff != 0 {
                            s.ready_at = Some(now);
                            tracing::info!("rooms: {}'s interior ready {} ms after the visit began; map hides made again for 10 s", s.table[i].name, now - s.entered);
                            while s.strip_at.len() < 6 {
                                let last = s.strip_at.last().copied().unwrap_or(now);
                                s.strip_at.push(last + 2000);
                            }
                        }
                    }
                    if s.ready_at.is_none_or(|t| now < t + 10_000) && !s.table[i].maphides.is_empty() {
                        let at = place(s.table[i].at);
                        for &(model, r) in &s.table[i].maphides {
                            call(image + REMOVE_MODEL_HIDE, &[at[0], at[1], u64::from(r.to_bits()), model, 0]);
                            call(image + CREATE_MODEL_HIDE, &[at[0], at[1], u64::from(r.to_bits()), model, 1, 0]);
                        }
                    }
                }
            }
            (None, None) => s.away_since = None,
        }
    }
}

/// Takes out the shell's own objects of room `r`'s hide lines: object pool
/// entries of those models within each line's radius of the room's middle,
/// each by its script handle - put 40 m below where it stands, unseen and
/// held (no collision left in the room); `stripped` keeps where it stood.
/// Answers the hide models found in the object pool.
///
/// # Safety
/// As `call`.
unsafe fn strip(image: usize, r: &Room, stripped: &mut Vec<([u64; 2], [f32; 3])>, mine: &[[u64; 2]]) -> Vec<u64> {
    let mut found = Vec::new();
    if r.hides.is_empty() {
        return found;
    }
    let Some(p) = read_u64(image + OBJECT_POOL).and_then(|o| pool_from(OBJECT_POOL.0, o as usize)) else { return found };
    for i in live(&p) {
        let e = p.storage + i * p.stride;
        let Some(b) = read(e, 0x90) else { continue };
        if b.get(0x30) != Some(&4) {
            continue;
        }
        let at = entity_place(&b);
        let model = read_u64(u64_at(&b, 0x20) as usize + 0x60).unwrap_or(0);
        if !r.hides.iter().any(|h| h.0 == model && dist(at, r.at) < h.1) || at[2] < r.at[2] - 20.0 {
            continue;
        }
        if !found.contains(&model) {
            found.push(model);
        }
        let mut h = [0u64; 2];
        // SAFETY: the title's own function on a live object of its pool, on
        // a script thread; it writes 16 bytes.
        let handle: extern "win64" fn(usize, *mut u64, i32) = unsafe { std::mem::transmute(image + ENTITY_HANDLE) };
        handle(e, h.as_mut_ptr(), 2);
        // (The room's own props may be of a hidden model: never taken - by
        // handle once made, and by being at a prop's own spot while made.)
        if h == [0; 2] || stripped.iter().any(|x| x.0 == h) || mine.contains(&h) || r.props.iter().any(|q| q.0 == model && dist(q.1, at) < 0.15) {
            continue;
        }
        // SAFETY: by contract; entity handle cells.
        unsafe {
            let q = place([at[0], at[1], at[2] - 40.0]);
            call(image + SET_ENTITY_VISIBLE, &[h[0], h[1], 0]);
            call(image + FREEZE_ENTITY_POSITION, &[h[0], h[1], 1]);
            call(image + SET_ENTITY_COORDS_NO_OFFSET, &[h[0], h[1], q[0], q[1], 0, 0, 0, 0]);
        }
        stripped.push((h, at));
    }
    found
}

// Keep only fixed survey coordinates here. Shell IDs are streamed and deeds
// change on purchase, character change and reload, so resolve both live.
#[derive(Clone, Copy)]
struct InteriorSite {
    site: palmer::Site,
    at: [f32; 3],
    radius: f32,
}

fn interior_sites() -> &'static [InteriorSite] {
    use palmer::Site;
    static SITES: std::sync::OnceLock<Vec<InteriorSite>> = std::sync::OnceLock::new();
    SITES.get_or_init(|| {
        let mut sites = Vec::new();
        for way in &crate::shopentry::WAYS {
            if crate::business::is_business(way.key) { continue; }
            // Use the furnished shell even when the deed points to a
            // different building (Vice Seven Condo and Sky Loft).
            let (at, radius) = if let Some(room) = table().iter().find(|r| r.home == Some(way.key)) {
                (room.at, room.radius)
            } else {
                let [x, y, z] = way.interior;
                ([x, y, z + 1.], 10.)
            };
            sites.push(InteriorSite { site: Site::Way(way.key), at, radius });
        }
        // look146/interiors-named.tsv. A collection marker on a public
        // sidewalk is not a valid interior probe. Two sites are open air.
        for b in &crate::business::BUSINESSES {
            let at = match b.name {
                "Bump & Grind Coffee" => [-1381.42, 799.37, 4.66],
                "The Rusty Anchor" => [-2255.13, -5267.83, 3.96],
                "Vice Auto Customs" => [-1607.74, 396.21, 3.35],
                "The Vault" => [-772.17, 473.88, 4.42],
                "Delights Cabaret" => [-6373.51, 3575.68, 7.69],
                "Dynamix Fitness" => [-357.85, 1508.49, 3.19],
                "247 - Bayside" => [-422.30, 1623.83, 3.98],
                "Electric Boulevard" => [-388.48, 1567.29, 3.11],
                "Empowered Electronics" => [-1311.38, 2901.79, 11.42],
                "Liquor Store" => [-1300.22, -403.22, 3.34],
                "Peewees - Belville" => [-1383.94, 2881.83, 11.12],
                "Salon Belle" => [-1307.10, 810.45, 6.54],
                _ => continue,
            };
            let radius = if matches!(b.name, "Dynamix Fitness" | "The Vault") { 30. } else { 22. };
            sites.push(InteriorSite { site: Site::Business(b.key), at, radius });
        }
        for (i, op) in crate::shopempire::OPS.iter().enumerate() {
            let at = match op.name {
                "Sunrise RV Park Trailer" => [-3494.15, -4516.91, 3.26],
                "Northern Weed Grow" => [-1360.24, 7118.12, 32.18],
                "June Warehouse" => [-6498.72, 3558.94, 5.20],
                "Farm Fix Lab" => [-1189.91, 3744.78, 35.45],
                "Palmer Fishing Dock" => [-5359.35, -3130.31, 4.18],
                "Westline Warehouse" => [-4400.04, -250.93, 13.12],
                "Northwood Sawmill" => [-4010.36, 6860.60, 100.83],
                _ => continue,
            };
            sites.push(InteriorSite { site: Site::Operation(i), at, radius: 23. });
        }
        sites
    })
}

fn nearby_interior(pos: [f32; 3]) -> Option<InteriorSite> {
    // Resolve the nearest parcel before checking its deed. Do not reach
    // through an unowned neighbour to the next owned motel room.
    interior_sites().iter().copied().filter_map(|s| {
        let d = dist(pos, s.at);
        (d <= s.radius + 8.).then_some((d, s))
    }).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, s)| s)
}

/// # Safety
/// Maker thread, live title image and current player handle. The shared
/// population pass compares each guest's own interior and distance.
pub(super) unsafe fn owned_interior(image: usize, me: [u64; 2], pos: [f32; 3], _now: u64)
    -> Option<(&'static str, u32, [f32; 3], f32)>
{
    if !crate::modsave::ready() || image + GET_INTERIOR_AT_COORDS == 0 { return None; }
    let s = nearby_interior(pos)?;
    unsafe {
        if !s.site.owns(image, me) { return None; }
        let shell = call(image + GET_INTERIOR_AT_COORDS, &place(s.at))[0] as u32;
        (shell != 0).then_some((s.site.label(), shell, s.at, s.radius))
    }
}

fn protected_guest_model(model: u64) -> bool {
    // Both versions of each protagonist in shoplook::protagonist,
    // including the one not currently controlled.
    matches!(model, 0 | 0xf531_fc25_3ec0_dcaa /* herring gull */ | 0x6b13_b6b4_3f95_9856 | 0xa6b9_10d6_4a40_0959
        | 0xfbf1_dae4_1545_b75d | 0xb743_1d4f_0c0a_634f)
}

/// # Safety
/// Maker thread only, immediately before acting on a live pool candidate.
pub(super) unsafe fn ambient_guest(image: usize, me: [u64; 2], ped: [u64; 2], model: u64) -> bool {
    unsafe { palmer::ambient(image, ped, model) && unaccompanied_guest(image, me, ped, model) }
}

/// # Safety
/// Live matching handle verified by the ambient or compound owner check.
unsafe fn unaccompanied_guest(image: usize, me: [u64; 2], ped: [u64; 2], model: u64) -> bool {
    use crate::shop::joaat;
    // Same group calls and full two-cell handles as shopguards.
    const IN_ANY_VEHICLE: Addr = Addr(0x4bf_5e90);
    const GROUP_OF: Addr = Addr(0x4bc_c890);
    const GROUP_EXISTS: Addr = Addr(0x4bc_9780);
    const IS_MEMBER: Addr = Addr(0x4bd_0840);
    if me == [0; 2] || ped == [0; 2] || ped == me || protected_guest_model(model)
        || [IN_ANY_VEHICLE, GROUP_OF, GROUP_EXISTS, IS_MEMBER, palmer::GET_REL].iter().any(|&a| image + a == 0)
        || staff::is_mod_actor(ped) {
        return false;
    }
    unsafe {
        if call(image + IN_ANY_VEHICLE, &[ped[0], ped[1], 0, 0, 0])[0] & 255 != 0 { return false; }
        let rel = call(image + palmer::GET_REL, &ped)[0] as u32;
        if rel == 0 || rel == joaat(b"rel_player_ally") || rel == joaat(b"rel_player")
            || rel == call(image + palmer::GET_REL, &me)[0] as u32 {
            return false;
        }
        let g = call(image + GROUP_OF, &me);
        [g[0], g[1]] == [0; 2] || call(image + GROUP_EXISTS, &[g[0], g[1]])[0] & 255 == 0
            || call(image + IS_MEMBER, &[ped[0], ped[1], g[0], g[1], 0])[0] & 255 == 0
    }
}

/// The people of the ped pool within `r` m of `at` (the player, standing
/// there, left out): script handle, model key, place.
///
/// # Safety
/// As `call`, on a script thread.
unsafe fn people_within(image: usize, at: [f32; 3], r: f32) -> Vec<([u64; 2], u64, [f32; 3])> {
    // SAFETY: caller supplies a live player-centred search.
    unsafe { people_in_radius(image, at, r, true) }
}

/// # Safety
/// Same as people_within. A site scan includes its centre; the caller
/// must still exclude the player's actual handle.
unsafe fn people_in_radius(image: usize, at: [f32; 3], r: f32, skip_centre: bool) -> Vec<([u64; 2], u64, [f32; 3])> {
    let mut v = Vec::new();
    let Some(p) = read_u64(image + PED_POOL).and_then(|o| pool_from(PED_POOL.0, o as usize)) else { return v };
    for i in live(&p) {
        let e = p.storage + i * p.stride;
        let Some(b) = read(e, 0x90) else { continue };
        let place = entity_place(&b);
        let d = dist(place, at);
        if b.get(0x30) != Some(&3) || !d.is_finite() || d > r || (skip_centre && d < 0.3) {
            continue;
        }
        let mut h = [0u64; 2];
        // SAFETY: the title's own function on a live ped of its pool, on a
        // script thread; it writes 16 bytes.
        let handle: extern "win64" fn(usize, *mut u64, i32) = unsafe { std::mem::transmute(image + ENTITY_HANDLE) };
        handle(e, h.as_mut_ptr(), 2);
        if h != [0; 2] {
            v.push((h, read_u64(u64_at(&b, 0x20) as usize + 0x60).unwrap_or(0), place));
        }
    }
    v
}

/// The props' work on script thread `thread`: the tasks it made polled
/// (and unpinned there), the props it made held still and, when their room
/// is left, deleted; with the maker's thread, one new creation per call.
///
/// # Safety
/// As `call`, on script thread `thread`.
unsafe fn props(image: usize, thread: u32, s: &mut Rooms, now: u64) {
    // SAFETY: by contract, throughout.
    unsafe {
        let mut refused_here = false;
        // Polls.
        let active = s.room;
        let visit = u64::from(s.cycles);
        let mut late_deleted = Vec::new();
        for p in s.props.iter_mut().filter(|p| matches!(p.state, PropState::Making | PropState::Late) && p.thread == thread) {
            let Some(b) = read(p.task, 0x40) else { continue };
            let status = b.get(0x12).copied().unwrap_or(0);
            let done = status == 5 || status == 6 || status == 7;
            // 6 s at most: a model that does not stream skips its prop (never
            // blocks); its task is kept and polled (Late) up to 120 s.
            if !done && p.state == PropState::Making && now > p.since + 6000 {
                p.state = PropState::Late;
                s.failed += 1;
                tracing::info!("rooms: prop {:#x} still being made after 6 s (status {status}): the visit goes on without it; its task is kept and polled", p.model);
                continue;
            }
            if p.state == PropState::Late {
                if !done && now <= p.since + 120_000 {
                    continue;
                }
                let entity = [u64_at(&b, 0x28), u64_at(&b, 0x30)];
                let mut h = p.holder;
                let unpin: extern "win64" fn(*mut u64) = std::mem::transmute(image + TASK_UNPIN);
                unpin(h.as_mut_ptr());
                let exists = done && entity[0] != 0 && call(image + DOES_ENTITY_EXIST, &[entity[0], entity[1]])[0] & 0xff != 0;
                if !exists {
                    p.state = PropState::Failed;
                    tracing::info!("rooms: late prop {:#x}: {} after {} ms, no entity", p.model, if done { "finished" } else { "given up" }, now - p.since);
                } else if (active.is_some() && active == p.room && p.until == visit) || (p.room.is_none() && p.until > now) {
                    let q = place(p.at);
                    call(image + SET_ENTITY_COORDS_NO_OFFSET, &[entity[0], entity[1], q[0], q[1], 0, 0, 0, 0]);
                    call(image + SET_ENTITY_HEADING, &[entity[0], entity[1], u64::from(p.heading.to_bits())]);
                    let rot = place([p.tilt.to_radians(), 0.0, p.heading.to_radians()]);
                    call(image + SET_ENTITY_ROTATION, &[entity[0], entity[1], rot[0], rot[1], 2, 1]);
                    if !p.nosnap {
                        call(image + PLACE_ON_GROUND, &[entity[0], entity[1], 0, 0]);
                    }
                    call(image + FREEZE_ENTITY_POSITION, &[entity[0], entity[1], 1]);
                    p.entity = entity;
                    p.state = PropState::Made;
                    s.made += 1;
                    s.failed -= 1;
                    let inside = call(image + GET_INTERIOR_FROM_ENTITY, &[entity[0], entity[1]])[0] as u32;
                    tracing::info!("rooms: late prop {:#x} made after {} ms: placed in the room it was asked for (interior {inside:#x})", p.model, now - p.since);
                } else {
                    let mut handle = entity;
                    call(image + DELETE_OBJECT, &[handle.as_mut_ptr() as u64]);
                    late_deleted.push((entity, p.model, now));
                    p.state = PropState::Deleted;
                    tracing::info!("rooms: late prop {:#x} made after {} ms, its room already left: deleted at once", p.model, now - p.since);
                }
                continue;
            }
            if done {
                let error = u64_at(&b, 0x20);
                let entity = [u64_at(&b, 0x28), u64_at(&b, 0x30)];
                let mut h = p.holder;
                let unpin: extern "win64" fn(*mut u64) = std::mem::transmute(image + TASK_UNPIN);
                unpin(h.as_mut_ptr());
                let exists = entity[0] != 0 && call(image + DOES_ENTITY_EXIST, &[entity[0], entity[1]])[0] & 0xff != 0;
                if status == 5 && exists {
                    let model = call(image + GET_ENTITY_MODEL, &[entity[0], entity[1]])[0];
                    let at = unplace(&call(image + GET_ENTITY_COORDS, &[entity[0], entity[1], 1]));
                    let q = place(p.at);
                    call(image + SET_ENTITY_COORDS_NO_OFFSET, &[entity[0], entity[1], q[0], q[1], 0, 0, 0, 0]);
                    call(image + SET_ENTITY_HEADING, &[entity[0], entity[1], u64::from(p.heading.to_bits())]);
                    // Also as a rotation (yaw in radians, the phone engineer's
                    // run 252): GET_ENTITY_HEADING reads 0 for every object
                    // (runs 174, 175), so the heading alone is not proven.
                    let rot = place([p.tilt.to_radians(), 0.0, p.heading.to_radians()]);
                    call(image + SET_ENTITY_ROTATION, &[entity[0], entity[1], rot[0], rot[1], 2, 1]);
                    let snapped = !p.nosnap && call(image + PLACE_ON_GROUND, &[entity[0], entity[1], 0, 0])[0] & 0xff != 0;
                    call(image + FREEZE_ENTITY_POSITION, &[entity[0], entity[1], 1]);
                    let end = unplace(&call(image + GET_ENTITY_COORDS, &[entity[0], entity[1], 1]));
                    let inside = call(image + GET_INTERIOR_FROM_ENTITY, &[entity[0], entity[1]])[0] as u32;
                    p.entity = entity;
                    p.state = PropState::Made;
                    s.made += 1;
                    tracing::info!(
                        "rooms: prop {:#x} made after {} ms (try {}): entity {:x?} model {model:#x} at ({:.2} {:.2} {:.2}) -> put at ({:.2} {:.2} {:.2}) heading {:.0}, on the ground {snapped}: ({:.2} {:.2} {:.2}), interior {inside:#x}",
                        p.model,
                        now - p.since,
                        p.tries,
                        entity,
                        at[0],
                        at[1],
                        at[2],
                        p.at[0],
                        p.at[1],
                        p.at[2],
                        p.heading,
                        end[0],
                        end[1],
                        end[2]
                    );
                } else if status == 5 && entity[0] == 0 && now < p.since + 400 && p.tries < 6 {
                    // Refused at once (scripthook-vi [C]: no instance on this
                    // thread may own entities): asked again, on another thread.
                    refused_here = true;
                    p.state = PropState::Asked;
                    tracing::info!("rooms: prop {:#x} refused at once on thread {thread:#x} (try {}) | task {}", p.model, p.tries, hex(&b));
                } else {
                    p.state = PropState::Failed;
                    s.failed += 1;
                    tracing::info!("rooms: prop {:#x} not made: status {status} error {error:#x} entity {entity:x?} exists {exists} after {} ms | task {}", p.model, now - p.since, hex(&b));
                }
            }
        }
        s.going.extend(late_deleted);
        // Deletes when the room is left (also of props asked but not made).
        let room = s.room;
        if s.props.iter().any(|p| matches!(p.state, PropState::Made | PropState::Asked) && gone(p, room, now)) {
            let mut n = 0;
            for p in s.props.iter_mut().filter(|p| p.state == PropState::Made && p.thread == thread && gone(p, room, now)) {
                let mut handle = p.entity;
                call(image + DELETE_OBJECT, &[handle.as_mut_ptr() as u64]);
                s.going.push((p.entity, p.model, now));
                n += 1;
                p.state = PropState::Deleted;
            }
            for p in s.props.iter_mut().filter(|p| p.state == PropState::Asked && gone(p, room, now)) {
                p.state = PropState::Deleted;
            }
            if n > 0 {
                tracing::info!("rooms: {n} props asked to go (DELETE_OBJECT on thread {thread:#x}); handles {:?}", handles(image));
            }
            // What is still being made stays (its result is deleted when it lands).
            s.props.retain(|p| !matches!(p.state, PropState::Deleted | PropState::Failed)
                || (p.state == PropState::Failed && p.until > now && p.extra.is_some_and(islandclear::installation)));
        }
        if refused_here {
            if let Some(m) = s.maker.take() {
                tracing::info!("rooms: thread {:#x} is no longer the maker", m.thread);
                s.bad_threads.push(m.thread);
            }
            return;
        }
        let Some(maker) = s.maker.filter(|m| m.thread == thread) else { return };
        // Props whose model the game does not have are skipped.
        for p in s.props.iter_mut().filter(|p| p.state == PropState::Asked && p.tries == 0) {
            if call(image + IS_MODEL_IN_CDIMAGE, &[p.model])[0] & 0xff == 0 {
                tracing::info!("rooms: prop {:#x}: the game has no such model; skipped", p.model);
                p.state = PropState::Failed;
                s.failed += 1;
            }
        }
        // The guard on the title's table of script entities (capacity 400;
        // run 179 asked 419 at once and the title stopped on its assert at
        // the 250th made): a request goes out only while the entries in use,
        // our requests still out and this one leave RESERVE_FOR_GAME free.
        // Furniture (a room's own props) goes before another module's props
        // (the stash pile), so a pile shrinks first.
        let pending = s.props.iter().filter(|p| matches!(p.state, PropState::Making | PropState::Late)).count() as i32;
        let room_first = s.props.iter().position(|p| p.state == PropState::Asked && (p.extra.is_none() || p.channel == 1)).or_else(|| s.props.iter().position(|p| p.state == PropState::Asked));
        // An owned island streams several buildings together. A single burst
        // of 260 left the last ten task results unconfirmed (IslandBuy 110541).
        // Bound outstanding creations independently of the entity reserve.
        // With the gym installed even 20 at once can stall the dock pontoons.
        if pending >= 8 && room_first.is_some_and(|i| s.props[i].extra.is_some_and(islandclear::installation)) {
            return;
        }
        let guard_on = switch("LARP_ROOMS_GUARD").as_deref() != Some("0");
        if let (true, Some(_), Some((in_use, capacity))) = (guard_on, room_first, script_pool(image)) {
            // The entries in use already count our requests still out: a
            // request takes its entry when it is made, not when its prop lands
            // (run 292: 300 asked at once, in use 7 -> 309 with 267 made and
            // 33 out; at 10 a second the title stopped at 400 of 400).
            if capacity > 0 && in_use + 1 > capacity as i32 - RESERVE_FOR_GAME {
                if !s.guard_refusing {
                    s.guard_refusing = true;
                    let asked = s.props.iter().filter(|p| p.state == PropState::Asked).count();
                    tracing::warn!("rooms guard: the script entity table has {in_use} of {capacity} in use and {pending} of our requests out; {asked} props wait (the game keeps {RESERVE_FOR_GAME} free)");
                }
                return;
            }
            if s.guard_refusing {
                s.guard_refusing = false;
                tracing::info!("rooms guard: room again ({in_use} of {capacity} in use, {pending} out)");
            }
        }
        // One new creation per call.
        let table = &s.table;
        if let Some(p) = room_first.and_then(|i| s.props.get_mut(i)) {
            let q = place(make_spot(table, p.at));
            // Cells [D: FUN_144c129c0]: model, place (2), network 0, script
            // host 0, unused, dynamic 0, 0, 0, the task pair (0, index).
            // As the game's own second call (run 141): flag 4 set, the
            // rest 0, no cancellation token.
            let cells = [p.model, q[0], q[1], 0, 1, 0, 0, 0, 0, 0, u64::from(maker.token)];
            let before = handles(image);
            let mut holder = [0u64; 4];
            OURS.store(true, Ordering::Relaxed);
            let made = with_program(image, maker.native, || {
                let r = call(image + CREATE_OBJECT, &cells);
                let task = r[0] as usize;
                if task != 0 {
                    let pin: extern "win64" fn(*mut u64, u64) = std::mem::transmute(image + TASK_PIN);
                    pin(holder.as_mut_ptr(), task as u64);
                }
                task
            });
            OURS.store(false, Ordering::Relaxed);
            let Some(task) = made else {
                tracing::info!("rooms: prop {:#x}: the script thread's frames do not look right; not made", p.model);
                p.state = PropState::Failed;
                s.failed += 1;
                return;
            };
            // The task's runtime type must be the Native module's (the
            // game's own: its header points into that module); else stop
            // making props this run (run 141's crash).
            let header = read_u64(task).unwrap_or(0) as usize;
            if task != 0 && !(maker.native..maker.native + 0x400_0000).contains(&header) {
                tracing::warn!("rooms: prop {:#x}: task {task:#x} has the runtime type {header:#x}, not the Native module's ({:#x}): no more props are made this run", p.model, maker.native);
                s.stopped = true;
                s.maker = None;
            }
            p.task = task;
            p.holder = holder;
            p.since = now;
            p.thread = thread;
            p.tries += 1;
            if task == 0 || holder[0] as u32 == 0 {
                p.state = PropState::Failed;
                s.failed += 1;
                tracing::info!("rooms: prop {:#x}: creation gave task {task:#x}, pin {:#x}: failed", p.model, holder[0]);
            } else {
                p.state = PropState::Making;
                if s.made + s.failed < 3 {
                    tracing::info!(
                        "rooms: prop {:#x} asked at ({:.2} {:.2} {:.2}) with task type {:#018x} index {:#x}: task {task:#x} pin {:#x}; handles {before:?} -> {:?} | {}",
                        p.model,
                        p.at[0],
                        p.at[1],
                        p.at[2],
                        maker.hash,
                        maker.token,
                        holder[0],
                        handles(image),
                        read(task, 0x40).map(|b| hex(&b)).unwrap_or_default()
                    );
                }
            }
        }
        if !s.props.is_empty() && s.props.iter().all(|p| matches!(p.state, PropState::Made | PropState::Failed | PropState::Late)) && s.props.iter().any(|p| p.state == PropState::Made) {
            // All of a visit's props are in: once, a frame.
            static LAST: AtomicU64 = AtomicU64::new(u64::MAX);
            let n = u64::from(s.made);
            if LAST.swap(n, Ordering::Relaxed) != n {
                tracing::info!("rooms: all {} props of this visit in the world; totals made {} failed {} deleted {} refused {}", s.props.len(), s.made, s.failed, s.deleted, s.refused);
                // (Not for test props alone: their own switches ask for frames.)
                if s.room.is_some() {
                    shot("props in");
                }
                s.cam_due = Some(now + 500);
                // LARP_ROOMS_RAYS=1: a ray straight down onto each prop
                // (everything, flags -1): where it stops says whether the
                // prop has collision.
                if switch("LARP_ROOMS_RAYS").as_deref() == Some("1") {
                    let mut list = Vec::new();
                    for p in s.props.iter().filter(|p| p.state == PropState::Made) {
                        let at = unplace(&call(image + GET_ENTITY_COORDS, &[p.entity[0], p.entity[1], 1]));
                        let hit = ray(image, [at[0], at[1], at[2] + 3.0], [at[0], at[1], at[2] - 1.0], 0xffff_ffff);
                        list.push(format!("{:#x}:{}", p.model, hit.map_or("-".into(), |h| format!("{:+.2}", h.1[2] - at[2]))));
                    }
                    tracing::info!("rooms rays: hit height above each prop's base (props in table order): {}", list.join(" "));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editing_never_delays_room_scans_or_the_maker_thread() {
        assert_eq!(next_tick(100, 200, false), 200);
        assert_eq!(next_tick(100, 200, true), 116);
        assert_eq!(next_tick(196, 200, true), 200);
        assert_eq!(next_tick(196, 0, true), 0);
        assert_eq!(next_tick(196, 0, false), 0);
    }

    #[test]
    fn entry_waits_for_all_parts_of_the_current_homes_furniture() {
        let home = Some(crate::shopentry::EAST_GRACE);
        let ready = |props: &[Prop]| visit_furnished(props, 2, home, 7, 500);
        let mut parts = Vec::new();
        for part in 0..2 {
            let mut p = Prop::new(1, [0.; 3], 0., true, None, u64::MAX, 0);
            p.extra = home;
            p.furniture = Some((0x10009, part));
            parts.push(p);
        }
        assert!(!ready(&parts));
        parts[0].state = PropState::Made;
        parts[1].state = PropState::Making;
        assert!(!ready(&parts));
        for state in [PropState::Late, PropState::Failed, PropState::Deleted, PropState::Made] {
            parts[1].state = state;
            assert!(ready(&parts));
        }
    }

    #[test]
    fn hide_only_room_ignores_other_sites_expired_edits_and_earlier_visits() {
        let home = Some(crate::shopentry::EAST_GRACE);
        let ready = |props: &[Prop]| visit_furnished(props, 2, home, 7, 500);
        assert!(ready(&[]));
        let mut p = Prop::new(1, [0.; 3], 0., true, None, u64::MAX, 0);
        p.extra = home; // A non-furniture extra, such as a cash pile.
        assert!(ready(std::slice::from_ref(&p)));
        p.furniture = Some((0x10002, 0));
        p.extra = Some(crate::shopentry::BELVILLE);
        assert!(ready(std::slice::from_ref(&p)));
        p.extra = home;
        p.until = 500;
        let mut props = vec![p, Prop::new(2, [0.; 3], 0., false, Some(2), 6, 0)];
        assert!(ready(&props));
        props[1].until = 7;
        assert!(!ready(&props));
        props[1].state = PropState::Made;
        assert!(ready(&props));
    }

    #[test]
    fn owned_room_survey_matches_approach_and_avoids_overlapping_deeds() {
        use palmer::Site;
        let east = nearby_interior([-1419.24, 2987.90, 14.35]).unwrap();
        assert_eq!(east.site, Site::Way(crate::shopentry::EAST_GRACE));
        assert!(dist(east.at, [-1413.05, 2998.57, 14.81]) <= east.radius);
        assert_eq!(nearby_interior([1361.3, 1382.95, 12.3]).unwrap().site, Site::Way(0x5c9c_70e7));
        assert_eq!(nearby_interior([-1025.33, -1012.98, 36.2]).unwrap().site, Site::Way(crate::shopentry::SKY_LOFT));
        assert!(nearby_interior([-1068.10, -1015.84, 2.70]).is_none());
        assert!(nearby_interior([f32::NAN; 3]).is_none());
        let sites = interior_sites();
        assert_eq!(sites.iter().filter(|s| matches!(s.site, Site::Operation(_))).count(), crate::shopempire::OPS.len());
        assert_eq!(sites.iter().filter(|s| matches!(s.site, Site::Business(_))).count(), crate::business::BUSINESSES.len() - 2);
    }

    #[test]
    fn no_story_protagonist_can_be_a_guest() {
        assert!(protected_guest_model(0));
        assert!(protected_guest_model(mm3("player_story000_00")));
        assert!(protected_guest_model(mm3("player_story000_01")));
        assert!(protected_guest_model(0xa6b9_10d6_4a40_0959));
        assert!(protected_guest_model(0xb743_1d4f_0c0a_634f));
        assert!(!protected_guest_model(0x1234));
    }

    #[test]
    fn kettlebells_keep_legacy_weights_and_add_the_beach_gym() {
        let mut home = 0;
        let mut bells = Vec::new();
        for line in BUILT_IN.lines() {
            let cols: Vec<_> = line.split('#').next().unwrap().split_whitespace().collect();
            if cols.first() == Some(&"room") {
                home = cols.windows(2).find(|x| x[0] == "home")
                    .map_or(0, |x| u32::from_str_radix(x[1], 16).unwrap());
            }
            if cols.first() != Some(&"prop") || !cols[1].starts_with("prop_am_weight_bell_") { continue; }
            assert!(gym_piece(mm3(cols[1])));
            let heavy = cols[1] == "prop_am_weight_bell_01d";
            let group = if home == 0x4352_5553 { "ship:gym" }
                else if heavy { "workout:kettlebell2" } else { "workout:kettlebell" };
            assert!(cols.windows(2).any(|x| x == ["group", group]));
            bells.push((home, heavy));
        }
        for key in [0x5c9c_70e7, 0x16aa_abe0, 0x85e7_36e9, 0x242f_09fb, crate::shopentry::BELVILLE, crate::shopentry::EAST_GRACE, crate::shopentry::MOTOR_LODGE, crate::shopentry::SKY_LOFT, crate::shopentry::STAR_POINT, 0x4352_5553] {
            assert!(bells.contains(&(key, false)) && bells.contains(&(key, true)));
        }
        for key in [0x3bbf_01dd, 0x2bfc_1c7d, 0x398a_64a7, 0xcb30_8c9e] {
            assert!(bells.contains(&(key, false)));
        }
        assert!(bells.contains(&(0xcb30_8c9e, true)));
        assert!(bells.contains(&(crate::shopentry::CUBA_UPSTAIRS, false)));
        assert!(!bells.contains(&(crate::shopentry::CUBA_UPSTAIRS, true)));
        assert_eq!(bells.len(), 26);
        let heavy = 1 << group_bit("workout:kettlebell2").unwrap();
        let lodge = crate::shopentry::MOTOR_LODGE;
        assert_eq!(fixture_merge(lodge, heavy, heavy) & heavy, heavy);
        assert_eq!(fixture_merge(lodge, heavy, 0) & heavy, 0);
    }

    #[test]
    fn condo_dining_nook_switches_as_one_with_the_bench() {
        let lines = BUILT_IN.split("room Vice_Seven_Condo ").nth(1).unwrap();
        let lines = lines.split("\nroom ").next().unwrap();
        let bit = group_bit("workout:bench").unwrap();
        let mut rules = Vec::new();
        let mut chairs = Vec::new();
        for line in lines.lines() {
            let words: Vec<_> = line.split('#').next().unwrap().split_whitespace().collect();
            if words.first() != Some(&"prop") {
                continue;
            }
            assert!(!matches!(words[1], "prop_am_table_dining_01a" | "prop_am_con_bowl_fruit_01a"));
            if words[1] == "prop_am_chair_wood_01a" {
                chairs.push([words[2], words[3], words[4], words[5], words[6]]);
            }
            if let Some(rule) = FixtureRule::parse(&words[6..]) && rule.bit == bit {
                rules.push((words[1], rule));
            }
        }
        assert_eq!(chairs, [
            ["1359.20", "1383.50", "11.34", "270", "nosnap"],
            ["1359.20", "1384.40", "11.34", "270", "nosnap"],
        ]);
        let visible = |flags, gym| rules.iter()
            .filter(|(_, rule)| rule.visible(display_flags(flags, gym)))
            .map(|(name, _)| *name).collect::<Vec<_>>();
        let dining = ["prop_am_chair_wood_01a", "prop_am_chair_wood_01a"];
        assert_eq!(visible(1, true), dining);
        assert_eq!(visible(u32::MAX, true), ["prop_am_weight_bench_01a", "prop_am_barbell_benchpress_castiron_01a"]);
        assert_eq!(visible(u32::MAX, false), dining);
    }

    #[test]
    fn gym_handoff_only_guards_the_piece_actually_delivered() {
        let mut gym = Gym::default();
        let p = GymPiece { model: mm3(GYM_PIECES[0]), at: [1., 0., 0.], entity: [10, 20] };
        let q = GymPiece { model: mm3(GYM_PIECES[1]), entity: [10, 21], ..p };
        let me = [1, 2];
        let empty = [0; 2];
        assert_eq!(p.model, 0x97e3_6ecf_6715_b6d0);
        gym.refresh(me, p.at, vec![p, q], 0);
        gym.request(1, p.model, p.at, 1);
        assert!(!gym.offer(1, true, 2));
        assert_eq!(gym.take(1, empty, 3), None);
        gym.request(1, p.model, p.at, 4);
        assert!(gym.offer(1, false, 5));
        assert_eq!(gym.take(1, [77, 33], 6), None);
        assert_eq!(gym.active, None);
        gym.request(1, q.model, q.at, 7);
        assert!(gym.offer(1, false, 8));
        assert_eq!(gym.active, None);
        assert_eq!(gym.take(1, empty, 9), Some(q.entity));
        assert_eq!(gym.take(1, empty, 10), None);
        assert_eq!(gym.active, Some(q));
        gym.refresh(me, [10., 0., 0.], vec![p, q], 11);
        gym.refresh(me, p.at, vec![p, q], 12);
        assert_eq!(gym.active, None);
    }

    #[test]
    fn a_finished_set_releases_a_door_beside_the_weight() {
        for index in [0, 1, 3] {
            let mut gym = Gym::default();
            gym.active = Some(GymPiece { model: mm3(GYM_PIECES[index]), at: [0.; 3], entity: [1, 2] });
            for kind in [1, 0, 3, 3, 0] {
                gym.controls(kind);
                assert!(gym.active.is_some());
            }
            gym.controls(1);
            assert!(gym.active.is_none());
        }
    }

    #[test]
    fn gym_cancellation_replacement_and_switch_clear_state() {
        let mut gym = Gym::default();
        let p = GymPiece { model: mm3(GYM_PIECES[0]), at: [0.; 3], entity: [11, 22] };
        let me = [1, 2];
        gym.refresh(me, p.at, vec![p], 0);
        gym.request(1, p.model, [5., 0., 0.], 1);
        assert!(!gym.offer(1, false, 2));
        gym.request(1, p.model, p.at, 3);
        assert!(gym.offer(1, false, 4));
        gym.request(1, 0, p.at, 5);
        assert_eq!(gym.take(1, [0; 2], 6), None);
        gym.request(1, p.model, p.at, 7);
        assert!(gym.offer(1, false, 8));
        assert_eq!(gym.take(1, [0; 2], 5100), None);
        assert_eq!(gym.active, None);
        for (next, pieces) in [(me, vec![]), ([5, 6], vec![p]), (me, vec![GymPiece { entity: [1, 3], ..p }])] {
            gym.refresh(me, p.at, vec![p], 5200);
            gym.request(1, p.model, p.at, 5201);
            assert!(gym.offer(1, false, 5202));
            assert_eq!(gym.take(1, [0; 2], 5203), Some(p.entity));
            gym.request(2, p.model, p.at, 5204);
            assert!(gym.offer(2, false, 5205));
            gym.refresh(next, p.at, pieces, 5206);
            assert_eq!(gym.active, None);
            assert_eq!(gym.take(2, [0; 2], 5207), None);
        }
    }

    #[test]
    fn pet_upgrades_are_opt_in_even_with_old_all_ones_fixture_masks() {
        let home = crate::shopentry::STAR_POINT;
        let old = (1u32 << 23) - 1;
        for (i, name) in ["pet:macaw", "pet:cat", "pet:dog", "pet:iguana"].iter().enumerate() {
            let bit = 1 << (23 + i);
            assert_eq!(group_bit(name), Some((23 + i) as u8));
            assert_eq!(fixture_default(home) & bit, 0);
            for known in [old, legacy_known(home, u32::MAX)] {
                assert_eq!(fixture_merge(home, u32::MAX, known) & bit, 0);
            }
            assert_eq!(fixture_merge(home, bit, fixture_known()) & !old & fixture_known(), bit);
        }
    }

    /// Every home has its own room, and every fixture group is known.
    #[test]
    fn built_in_table() {
        let rooms = parse(BUILT_IN);
        assert_eq!(rooms.len(), 19);
        assert_eq!(rooms.iter().filter(|r| r.home.is_some()).count(), 18);
        for key in crate::shopentry::DEED_KEYS {
            assert_eq!(rooms.iter().filter(|r| r.home == Some(key)).count(), 1);
            let groups = fixture_groups_of(key);
            assert_eq!(groups.contains(&"workout:kettlebell2"), key != crate::shopentry::CUBA_UPSTAIRS);
            for group in ["workout:kettlebell", "staff", "decor"] {
                assert!(groups.contains(&group), "{key:08x} {group}");
            }
            assert_eq!(groups.contains(&"wardrobe"), key != crate::shopentry::MOTOR_LODGE);
        }
        assert!(rooms.iter().any(|r| r.home == Some(crate::shopentry::SKY_LOFT) && r.private));
        let home = crate::shopentry::BELVILLE;
        assert_eq!(rooms.iter().filter(|r| r.home == Some(home)).count(), 1);
        assert_eq!(fixture_groups_of(home), ["workout:kettlebell", "workout:treadmill", "workout:kettlebell2", "wardrobe", "decor", "staff", "pet:cat", "pet:dog"]);
        // The cruise ship's sun deck (design\cruise-ship.txt: gym and terrace).
        assert_eq!(rooms.iter().filter(|r| r.home == Some(0x4352_5553)).count(), 1);
        // Domestic Timbers Garage: bound to its way for its groups, no landing
        // point of its own (the way's own, 1.5 m in from the roller door).
        let garage = rooms.iter().find(|r| r.home == Some(0xba1c_a319)).expect("the garage's room");
        assert!(garage.enter.is_none() && garage.props.is_empty() && garage.group_hides.len() == 10);
        // 7th Avenue Garage: the same lines carried over (revision 2).
        let seventh = rooms.iter().find(|r| r.home == Some(0xd113_02f8)).expect("7th Avenue's room");
        assert!(seventh.enter.is_none() && seventh.props.is_empty() && seventh.group_hides.len() == 10);
        assert_eq!(fixture_groups_of(0xd113_02f8), fixture_groups_of(0xba1c_a319));
        assert_eq!(fixture_default(0xba1c_a319) >> group_bit("garage:tools").unwrap() & 1, 0);
        assert_eq!(fixture_default(0xba1c_a319) >> group_bit("decor").unwrap() & 1, 1);
        // A line of a version before "staff:cook": its 1s above the groups it
        // knew are not purchases (the cook stays off); a line that knows the
        // cook keeps it.
        let cook = group_bit("staff:cook").unwrap();
        assert_eq!(cook, 18);
        // (The built-in table's groups: legacy_known looks at each home's.)
        let _ = parse(BUILT_IN);
        let staff = group_bit("staff").unwrap();
        // The cruise ship's line from before the third field, all three packs
        // bought: kept (its groups all came with its packs).
        let ship = [group_bit("ship:suite").unwrap(), group_bit("ship:gym").unwrap(), group_bit("ship:crew").unwrap()];
        let cruise = fixture_merge(0x4352_5553, 0xffff_84ff, legacy_known(0x4352_5553, 0xffff_84ff));
        assert!(ship.iter().all(|b| cruise >> b & 1 == 1));
        // A line from the old default by a version that knew the garage packs
        // but not staff (bits 14-31 set): neither the cook nor the housekeeper
        // hired.
        assert_eq!(legacy_known(0x2bfc_1c7d, 0xffff_c4ff), 0x3fff);
        assert_eq!(fixture_merge(0x2bfc_1c7d, 0xffff_c4ff, legacy_known(0x2bfc_1c7d, 0xffff_c4ff)) >> cook & 1, 0);
        assert_eq!(fixture_merge(0x2bfc_1c7d, 0xffff_c4ff, legacy_known(0x2bfc_1c7d, 0xffff_c4ff)) >> staff & 1, 0);
        // The fridge it holds stays bought; a version before the look packs
        // (tv and wardrobe on): they read as not bought, as b39e302 meant.
        assert_eq!(fixture_merge(0x2bfc_1c7d, 0xffff_c4ff, legacy_known(0x2bfc_1c7d, 0xffff_c4ff)) >> group_bit("fridge").unwrap() & 1, 1);
        assert_eq!(fixture_merge(0x2bfc_1c7d, 0xffff_ffff, legacy_known(0x2bfc_1c7d, 0xffff_ffff)) >> group_bit("tv").unwrap() & 1, 0);
        // Each age of line, by the batches it knew: 01:49-07:54 (tv and
        // wardrobe off, the garage's and later bits set): the look packs and
        // decor known, the garage's not; 10:21-12:12 (staff off, the ship's
        // bits set): through staff.
        assert_eq!(legacy_known(0xba1c_a319, 0xffff_fcff), 0x7ff);
        assert_eq!(fixture_merge(0xba1c_a319, 0xffff_fcff, legacy_known(0xba1c_a319, 0xffff_fcff)) >> group_bit("garage:tools").unwrap() & 1, 0);
        assert_eq!(legacy_known(0x2bfc_1c7d, 0xffff_84ff), 0x7fff);
        assert_eq!(fixture_merge(0x2bfc_1c7d, 0xffff_84ff, legacy_known(0x2bfc_1c7d, 0xffff_84ff)) >> group_bit("ship:suite").unwrap() & 1, 0);
        // A version that knew the ship's packs (one off): staff as saved.
        let ship_known = 0xffff_c4ff & !(1 << group_bit("ship:gym").unwrap());
        assert_eq!(fixture_merge(0x2bfc_1c7d, ship_known, legacy_known(0x2bfc_1c7d, ship_known)) >> staff & 1, 1);
        // A line made when the home was bought (bed, decor, fridge): as saved.
        assert_eq!(legacy_known(0x2bfc_1c7d, 0x403), FIXTURE_KNOWN_LEGACY);
        assert_eq!(fixture_merge(0x2bfc_1c7d, 0x403, legacy_known(0x2bfc_1c7d, 0x403)) >> staff & 1, 0);
        assert_eq!(fixture_merge(0x2bfc_1c7d, 0x0004_44ff, fixture_known()) >> cook & 1, 1);
        let club = rooms.iter().find(|r| r.business.is_some()).expect("the club's room");
        assert_eq!(club.business, Some(crate::shop::joaat(b"larp_business_delights_cabaret")));
        assert!(!club.private && club.props.is_empty());
        for line in BUILT_IN.lines().map(str::trim).filter(|l| l.starts_with("prop ")) {
            let words: Vec<&str> = line.split('#').next().unwrap().split_whitespace().collect();
            if let Some(i) = words.iter().position(|w| *w == "group") {
                assert!(FIXTURE_GROUPS.contains(&words[i + 1]), "{line}");
            }
        }
        // A grouped hide line is held apart from the room's own hides.
        let r = parse("room A 0 0 0 5 home 1\nhide prop_am_desk_01a 4 group wardrobe\nhide prop_am_rub_litter_06a 4 map group decor\nhide prop_am_chair_01a 4");
        assert_eq!((r[0].hides.len(), r[0].maphides.len(), r[0].group_hides.len()), (1, 0, 2));
        assert!(r[0].group_hides[1].2);
        // Look packs start off, even in a home owned before them.
        assert_eq!(fixture_default(0x2bfc_1c7d) >> group_bit("tv").unwrap() & 1, 0);
        assert_eq!(fixture_default(0x2bfc_1c7d) >> group_bit("fridge").unwrap() & 1, 1);
        // Garage props are made inside the room's volume, then moved (run
        // 718); a home's are made at their own place.
        let a = make_spot(&rooms, [-1826.52, 438.37, 4.20]);
        assert!((a[2] - 3.70).abs() < 1e-3 && a[1] > 438.70 && a[1] < 438.80, "{a:?}");
        assert_eq!(make_spot(&rooms, [-2353.30, -5561.02, 3.54]), [-2353.30, -5561.02, 3.54]);
        // The trailer has no Kit bed (shophome.rs gives its own bed a spot).
        assert!(!BUILT_IN.lines().any(|l| l.starts_with("prop prop_am_bed_double_02a            -2678.70")));
    }
}

/// The title's script call through the stub: the native runs once, called
/// from beside the title and not from this library, then the poll.
#[cfg(all(test, target_os = "linux"))]
#[test]
fn a_native_under_the_voyages_stub_is_still_called_by_the_title() {
    use larp_loader::{native_hook, pengvin::is_title_code};
    static SEEN: Mutex<Vec<(&str, usize)>> = Mutex::new(Vec::new());
    extern "win64" fn native(context: *mut std::ffi::c_void, caller: usize) {
        assert_eq!(context as usize, 0x77);
        SEEN.lock().unwrap().push(("native", caller));
    }
    native_hook!(fn hooked => native);
    extern "win64" fn polled(handler: usize) {
        SEEN.lock().unwrap().push(("poll", handler));
    }
    unsafe extern "C" {
        fn mmap(at: *mut u8, len: usize, prot: i32, flags: i32, fd: i32, offset: i64) -> *mut u8;
    }
    // push r15; sub rsp, 0x20; mov r15, rdx; call the stub; add rsp, 0x20; pop r15; ret
    let mut code = vec![0x41, 0x57, 0x48, 0x83, 0xEC, 0x20, 0x49, 0x89, 0xD7, 0xE8, 7, 0, 0, 0, 0x48, 0x83, 0xC4, 0x20, 0x41, 0x5F, 0xC3];
    code.extend(poll_stub(polled as *const () as usize));
    // SAFETY: a new private page in the low 2 GB (MAP_32BIT), as the title's code is low, with whole code in it.
    unsafe {
        let page = mmap(std::ptr::null_mut(), 4096, 7, 0x62, -1, 0);
        assert_ne!(page as isize, -1);
        std::ptr::copy_nonoverlapping(code.as_ptr(), page, code.len());
        let script: extern "win64" fn(usize, usize) = std::mem::transmute(page);
        script(0x77, hooked as *const () as usize);
    }
    let seen = SEEN.lock().unwrap();
    assert_eq!(seen.len(), 2);
    assert!(seen[0].0 == "native" && is_title_code(seen[0].1));
    assert_eq!(seen[1], ("poll", hooked as *const () as usize));
}
