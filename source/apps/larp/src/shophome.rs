//! Things to do at home: sleep in a bed, eat from a fridge, shower, work out
//! (stage 3 of the interiors work, 2026-12-11).
//!
//! Measured first (runs 164-167): in the mod's homes the game offers no prompt
//! of its own at beds, fridges, showers, wardrobes, TVs or gym pieces, also not
//! in the story's safehouse rooms the mod reuses (no interaction target from
//! GET_PLAYER_INTERACTION_TARGET_ENTITY, no prompt in the frames). The story
//! rooms hold hidden "prop_am_code_ib_*" objects (bed, bath, mirror, wardrobe
//! ...) that no code in the executable names; what drives them is not found.
//! So the mod offers these itself: a line at the spot through shopprompt.rs,
//! and on Hold Y the effect through the game's own natives.
//!
//! Effects [table rvas; ADD_TO_CLOCK_TIME and SET_ENTITY_HEALTH decompiled,
//! int17]:
//! - Sleep: the clock 8 hours on (ADD_TO_CLOCK_TIME), health to the ped's
//!   maximum. The title saves on its own about once a minute; a forced save
//!   is not available (_QUEUE_SAVEGAME_OPERATION queues no story save, run 114).
//! - Eat: health to the maximum, the clock 15 minutes on.
//! - Shower: blood, dirt and wetness cleared, the clock 20 minutes on.
//! - Work out: the clock 45 minutes on, stamina restored, the ped sweats.
//! No animation: the game's scenario names for these are not known.
//!
//! Spots: one table of (home key, kind, place of the object). The line shows
//! within 1.6 m (flat) of the object, only in the home the player came into
//! through its door (shopentry::inside_home).

use crate::modaddr::Addr;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

use crate::shop::call;
use crate::shopprompt::Source;

#[path = "shopwardrobe.rs"]
pub(crate) mod wardrobe;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Bed,
    Fridge,
    Shower,
    Weights,
}

impl Kind {
    fn line(self) -> &'static str {
        match self {
            Kind::Bed => "Hold Y   Sleep",
            Kind::Fridge => "Hold Y   Eat",
            Kind::Shower => "Hold Y   Shower",
            Kind::Weights => "Hold Y   Work out",
        }
    }
}

/// (home key, kind, the object's place). From the listings of runs 164-167
/// and the condo's own table.
/// The fourth field: the switchable fixture group of a fixture the mod adds
/// (shoprooms.rs FIXTURE_GROUPS), "" for a home's own.
const SPOTS: &[(u32, Kind, [f32; 3], &str)] = &[
    // Vice Seven Condo (the First Pointe flat): the flat's own fridge and
    // shower (its kettlebell is the game's, below).
    (0x5c9c_70e7, Kind::Fridge, [1354.18, 1383.23, 11.31], ""),
    (0x5c9c_70e7, Kind::Shower, [1354.40, 1376.79, 11.31], ""),
    // Belville, original fridge and shower. Both beds are ordinary game objects.
    (crate::shopentry::BELVILLE, Kind::Fridge, [-1438.91, 2992.44, 14.24], ""),
    (crate::shopentry::BELVILLE, Kind::Shower, [-1453.04, 2992.71, 14.24], ""),
    // Fridges the mod adds (shoprooms.txt "Kit" rooms). Its workout pieces
    // are the game's kettlebells (prop_am_weight_bell_01b and 01d since run 555), which carry the
    // game's own "(Y) KETTLEBELL SWINGS" (run 204): no line of ours there.
    (0x2bfc_1c7d, Kind::Fridge, [-2347.95, -5567.70, 3.44], "fridge"),
    (0x398a_64a7, Kind::Fridge, [-4575.35, -2927.20, 5.23], "fridge"),
    // (Bayside's fridge: the game's own answers his Y there (it opens, run
    // 296); our Eat line flickered against its prompt (run 512): the game's
    // wins, no line of ours.)
    // Port Gellhorn Motel Room: its bed, half fridge, bathroom.
    (0x16aa_abe0, Kind::Fridge, [-5374.48, 3486.47, 65.80], ""),
    (0x16aa_abe0, Kind::Shower, [-5370.36, 3483.00, 65.80], ""),
    (crate::shopentry::MOTOR_LODGE, Kind::Fridge, [-5361.86, 3463.69, 65.80], ""),
    (crate::shopentry::MOTOR_LODGE, Kind::Shower, [-5357.74, 3460.22, 65.80], ""),
    (crate::shopentry::SKY_LOFT, Kind::Fridge, [-1023.33, -1009.16, 35.51], "fridge"),
    // Star Point House, ground-floor kitchen counter by the coffee maker.
    (crate::shopentry::STAR_POINT, Kind::Fridge, [-7452.89, 665.39, 2.67], ""),
    // Little Cuba's native double mattress is in shophome_beds.txt.
    (crate::shopentry::CUBA_UPSTAIRS, Kind::Fridge, [-1143.35, 203.28, 5.41], ""),
    (crate::shopentry::CUBA_UPSTAIRS, Kind::Shower, [-1142.79, 211.59, 5.41], ""),
    // Port Gellhorn Motel Suite: its bed and fridge.
    (0x85e7_36e9, Kind::Fridge, [-5369.23, 3476.99, 65.80], ""),
    // Key Lento Beach House: the king bed and the kitchen fridge.
    (0xcb30_8c9e, Kind::Fridge, [-2317.08, -5528.87, 5.64], ""),
    // Watson Bay House: the bunk beds and the low bath upstairs.
    (0x398a_64a7, Kind::Shower, [-4584.93, -2935.22, 5.21], ""),
    // Leonida Keys Trailer: its fridge, and the built-in bed at its east end
    // (a map building with a cushion and a pillow on it, run 512: not in the
    // object pool, so the bed list cannot find it; its middle here).
    (0x3bbf_01dd, Kind::Fridge, [-2683.10, -6052.87, 3.07], ""),
    (0x3bbf_01dd, Kind::Bed, [-2677.40, -6052.80, 3.16], ""),
    // Pegassi Penthouse: the gym's power rack and dumbbell rack (its
    // treadmill has the game's own "(Y) RUN", run 167: no line of ours there).
    (0x01c6_75fb, Kind::Weights, [0.73, -965.49, 183.34], ""),
    (0x01c6_75fb, Kind::Weights, [-6.38, -969.70, 183.34], ""),
    // and its own under-counter fridge (prop_am_ld_bk04_int_fridge_01a, the
    // designer's find; the Kit bar fridge is gone).
    (0x01c6_75fb, Kind::Fridge, [-16.23, -928.28, 183.37], ""),
    // Bayside Apartment: its bed and bath (the story's hidden bed and bath
    // objects mark them).
    (0x242f_09fb, Kind::Shower, [-477.07, 1234.99, 7.10], ""),
    // The cruise ship's owner's terrace on the sun deck (design\cruise-ship.txt
    // second pass): the minibar and the hot tub.
    (0x4352_5553, Kind::Fridge, [411.97, -316.22, 39.76], "ship:suite"),
    (0x4352_5553, Kind::Shower, [409.20, -321.53, 39.76], "ship:suite"),
    // (The sun deck gym's Work out is gone: since the gym pin answer, runs
    // 834-835, the game's own treadmill, kettlebell and bench press run on its
    // pieces, with the game's own fitness gains.)
];

const NEAR: f32 = 1.6;

const GET_ENTITY_COORDS: Addr = Addr(0x3c0_9d00);
/// GET_ENTITY_HEADING (entity 2) -> f32 degrees; SET_ENTITY_COORDS (entity 2,
/// place 2, 0, 0, 0, 0, 0), SET_ENTITY_HEADING, REQUEST_COLLISION_AT_COORD
/// (place 2): to keep him where he stood after getting up.
const GET_ENTITY_HEADING: Addr = Addr(0x3c0_9ed0);
const SET_ENTITY_COORDS: Addr = Addr(0x3c1_3760);
const SET_ENTITY_HEADING: Addr = Addr(0x3c1_3b80);
const REQUEST_COLLISION_AT_COORD: Addr = Addr(0x446_9e80);
/// ADD_TO_CLOCK_TIME (hours, minutes, seconds) [D: 0x143ccd6d0].
const ADD_TO_CLOCK_TIME: Addr = Addr(0x3cc_d6d0);
const CLOCK_HOURS: Addr = Addr(0x3cd_0e10);
const CLOCK_MINUTES: Addr = Addr(0x3cd_0e60);
/// SET_ENTITY_HEALTH (entity 2, health, source entity 2, bool, bool) [D: 0x143c13be0].
const SET_ENTITY_HEALTH: Addr = Addr(0x3c1_3be0);
const GET_ENTITY_HEALTH: Addr = Addr(0x3c0_9f50);
/// GET_PED_MAX_HEALTH (ped 2).
const GET_PED_MAX_HEALTH: Addr = Addr(0x4bc_d2c0);
/// CLEAR_PED_BLOOD_DAMAGE, CLEAR_PED_ENV_DIRT, CLEAR_PED_WETNESS (ped 2).
const CLEAR_BLOOD: Addr = Addr(0x4bc_7ca0);
const CLEAR_DIRT: Addr = Addr(0x4bc_7e70);
const CLEAR_WETNESS: Addr = Addr(0x4bc_8650);
/// _GET_PED_STAMINA, _GET_PED_MAX_STAMINA (ped 2) -> float; _RESTORE_PED_STAMINA
/// (ped 2, float); SET_PED_SWEAT (ped 2, float).
const GET_STAMINA: Addr = Addr(0x4bc_d8d0);
const GET_MAX_STAMINA: Addr = Addr(0x4bc_d340);
const RESTORE_STAMINA: Addr = Addr(0x4bd_54c0);
const SET_PED_SWEAT: Addr = Addr(0x4bd_a790);

/// IS_PED_ON_FOOT (ped 2); GET_ENTITY_FORWARD_VECTOR (entity 2) -> vector;
/// GET_PLAYER_WANTED_LEVEL (ped 2); IS_PED_IN_COMBAT (ped 2, target 2);
/// GET_PLAYER_INTERACTION_TARGET_ENTITY (player, out*, 0, 1) [D: 0x1420f4c30];
/// INVENTORY_ID_FROM_PED (ped 2).
const IS_PED_ON_FOOT: Addr = Addr(0x4bd_1280);
const FORWARD_VECTOR: Addr = Addr(0x3c0_9e60);
const GET_PLAYER_WANTED_LEVEL: Addr = Addr(0x3e8_85a0);
const IS_PED_IN_COMBAT: Addr = Addr(0x3cd_46a0);
const INTERACTION_TARGET: Addr = Addr(0x450_1370);
const INVENTORY_ID_FROM_PED: Addr = Addr(0x3e8_a2d0);

static OFF: AtomicBool = AtomicBool::new(false);
static NEXT_MS: AtomicU64 = AtomicU64::new(0);
static HURT_DONE: AtomicU64 = AtomicU64::new(0);
static STARTED: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
/// A result line to show until (ms).
static NOTICE: Mutex<Option<(String, u64)>> = Mutex::new(None);

/// The bed's lie-down (the owner, 2026-12-12: "beds and workout equipment working
/// using the game mechanics"; design\ANIMATIONS.md B1/B2): the story bed's own
/// lying scenario (type 0xa5ef17d5, runs 866, 871) started on the mattress by
/// TASK_START_SCENARIO_AT_POSITION with its teleport flag (a point on the bed
/// cannot be walked to: run 876, he never reached it; no point, nothing to
/// leave behind); 3.5 s after he is down the screen fades, the sleep is the
/// same as before (8 hours, health, the save asked), he gets up by the
/// scenario's own exit. Not lying within 6 s: the sleep at once, as before.
/// B before the fade: he gets up by the scenario's exit, no sleep.
///
/// The pose: the game's REST recline (0xb83c2322, the story bed's other point:
/// against the headboard, phone in hand, wholly on the mattress, run 891
/// frame-8714), a quarter turn from the lying one; the lying one (0xa5ef17d5:
/// legs raised in the air at every bed, runs 881, 891) only on the beds in
/// LYING_ONLY (the lead, 2026-12-13: the raised legs look wrong).
const LIE_TYPE: u32 = 0xb83c_2322;
const LYING_TYPE: u32 = 0xa5ef_17d5;
/// The recline's heading from the lying one's: a quarter turn. (The recline
/// lies on his side, propped on an elbow; at the lying heading itself he lay
/// straight across the head of the bed, 981; half a turn face down, 980; the
/// other quarter reversed, 890. At a quarter turn his head is at the pillows
/// and his legs go down the bed, 945; its place is set further down the
/// mattress by RECLINE_SHIFT so he is not on the pillows.)
const RECLINE_TURN: f32 = std::f32::consts::FRAC_PI_2;
/// The recline's place from the mattress's middle toward the head: from the
/// bed's length, RECLINE_REACH less half of it, kept within -0.3..0.05 m. At
/// 0.2 m below the middle of the condo's 2.25 m bed his shoe went through the
/// footboard (run 984 frame-7103): the pose reaches about 1.0 m from its place
/// toward the feet; RECLINE_REACH keeps the feet 0.15 m inside the foot end.
const RECLINE_REACH: f32 = 1.15;
/// Bed models the recline does not fit (the lying pose there): Watson Bay
/// House's bunk bed (sitting up in the lower bunk, under the top one; run 893
/// could not frame him there).
const LYING_ONLY: [u64; 1] = [0x7cdb_9c7c_53dc_d64d];
/// (ped 2, type, place 2, heading rad, ms, sit, teleport, 0, -1.0, false):
/// vise's table.
const SCENARIO_AT: Addr = Addr(0x44c_8540);
const USING_SCENARIO: Addr = Addr(0x445_fc30);
const NORMAL_EXIT: Addr = Addr(0x446_24f0);
const CLEAR_TASKS: Addr = Addr(0x44b_d630);
/// CAMERA::_INITIATE_SCREEN_FADE_OUT (request hash, ms, 0, 0, 0, false, 0, 0)
/// and _REVOKE_SCREEN_FADE_OUT (request hash, fade-in ms, 0): keyed by this
/// script thread (vise's cam-hud-streaming notes); IS_SCREEN_FADED_OUT.
const FADE_OUT: Addr = Addr(0x3cd_38f0);
const FADE_REVOKE: Addr = Addr(0x3cd_6350);
const IS_FADED_OUT: Addr = Addr(0x3cd_4910);
const FADE_KEY: u32 = crate::shop::joaat(b"larp_home_sleep");
/// The sleep's fade, done on the rooms' maker thread (the request is keyed by
/// the calling script thread: asked on one thread and given back on another,
/// the screen stayed black 22 s after a sleep, run 883): 0 none, 1 asked, 2
/// out, 3 to give back; and when it went out (given back after 10 s whatever
/// happens).
static FADE: AtomicU64 = AtomicU64::new(0);
static FADE_SINCE: AtomicU64 = AtomicU64::new(0);

/// On the rooms' maker thread, every tick: the sleep's fade asked or given
/// back.
///
/// # Safety
/// As `call`, on the maker thread.
pub(crate) unsafe fn fades(image: usize, now: u64) {
    // SAFETY: by contract.
    unsafe {
        match FADE.load(Ordering::Relaxed) {
            1 => {
                call(image + FADE_OUT, &[u64::from(FADE_KEY), 800, 0, 0, 0, 0, 0, 0]);
                FADE_SINCE.store(now, Ordering::Relaxed);
                FADE.store(2, Ordering::Relaxed);
            }
            2 if now >= FADE_SINCE.load(Ordering::Relaxed) + 10_000 => {
                tracing::warn!("home: the sleep's fade given back after 10 s");
                FADE.store(3, Ordering::Relaxed);
            }
            3 => {
                call(image + FADE_REVOKE, &[u64::from(FADE_KEY), 800, 0]);
                FADE.store(0, Ordering::Relaxed);
            }
            _ => {}
        }
    }
}

struct Lie {
    at: [f32; 3],
    /// Where he stood before (and his heading): after getting up, if he
    /// drops or ends up away from it within 3 s, he is put back there (run
    /// 980: after B the condo's floor let him through, to the street below).
    stand: [f32; 4],
    owned: bool,
    since: u64,
    down: Option<u64>,
    /// 0 lying, 1 fading out, 2 up again.
    stage: u8,
    staged: u64,
}
static LIE: Mutex<Option<Lie>> = Mutex::new(None);

/// The wake time chosen at the bed (the owner, 2026-12-13: the game's own
/// sleep panel cannot be had at the mod's beds, runs 973-978, so "allow
/// players to set an alarm to sleep to whatever time in the game they want"):
/// after the Hold Y a line like the game's panel: the time now and "Sleep
/// until", sleep_hours (pandamart.ini, 8) ahead on the hour; Left and Right change it by whole
/// hours, A sleeps, B goes back. The game's 12-hour "pm" style (its panel
/// reads "12:54 pm").
struct Choose {
    at: [f32; 3],
    kind: Kind,
    owned: bool,
    hour: u32,
    since: u64,
}
static CHOOSE: Mutex<Option<Choose>> = Mutex::new(None);
/// The hour he wakes at, once chosen (taken by the sleep).
static WAKE: Mutex<Option<u32>> = Mutex::new(None);

/// "8:00 pm" from 20, 0.
fn clock_text(h: u32, m: u32) -> String {
    let h12 = if h % 12 == 0 { 12 } else { h % 12 };
    format!("{h12}:{m:02} {}", if h < 12 { "am" } else { "pm" })
}

/// The minutes from (h, m) to the hour `wake` (on the hour), the next day
/// when it is not later today; never 0.
fn minutes_to(h: u32, m: u32, wake: u32) -> u32 {
    let now = h * 60 + m;
    let to = wake * 60;
    let d = (to + 1440 - now) % 1440;
    if d == 0 { 1440 } else { d }
}
/// The camera while he lies (from, looking at): a set camera beyond the
/// bed's foot, 0.9 m to one side, 1.5 m up, looking at the pillows; drawn by
/// the rooms' maker thread (shoprooms.rs bed_camera) from when he is down to
/// the fade back or B. (The game's camera stayed where it was before he was
/// put on the bed: inside Bayside's duvet, run 881; a cut by heading from him
/// faced a closet or his head's back at some beds, run 894.)
static LIE_CAM_AT: Mutex<Option<([[f32; 3]; 4], [f32; 3])>> = Mutex::new(None);

/// The set camera wanted now, for the rooms' maker thread: while he lies,
/// until the sleep is done (the fade back shows the game's camera) or B.
pub(crate) fn bed_camera() -> Option<([[f32; 3]; 4], [f32; 3])> {
    let lie = LIE.lock().unwrap_or_else(|e| e.into_inner());
    match lie.as_ref() {
        Some(l) if l.stage < 2 && l.down.is_some() => *LIE_CAM_AT.lock().unwrap_or_else(|e| e.into_inner()),
        _ => None,
    }
}

/// A load: a lie-down under way ends without a trace (the fade given back
/// by the load itself).
pub(crate) fn reset_lie() {
    wardrobe::reset();
    if let Ok(mut g) = LIE.lock() {
        if let Some(l) = g.as_ref() {
            tracing::info!("home: a load ends the lie-down (stage {})", l.stage);
        }
        // (The task is the title's; a load has cleared it. The fade is given
        // back all the same.)
        *g = None;
        if let Ok(mut c) = CHOOSE.lock() {
            *c = None;
        }
        larp_hle::settings::shop::set_chooser(false);
        if let Ok(mut w) = WAKE.lock() {
            *w = None;
        }
        if FADE.load(Ordering::Relaxed) != 0 {
            FADE.store(3, Ordering::Relaxed);
        }
    }
}
/// Where the thing stands whose line is offered now (bed, fridge, shower,
/// workout piece), for a prompt drawn at it (the HUD's short prompts).
static PROMPT_AT: Mutex<Option<[f32; 3]>> = Mutex::new(None);

/// The place of the bed, fridge, shower or workout piece whose line the mod
/// offers now, if any.
pub(crate) fn prompt_at() -> Option<[f32; 3]> {
    *PROMPT_AT.lock().unwrap_or_else(|e| e.into_inner())
}

/// On every call of the shop's hook (a script thread, inside a native call).
pub(crate) fn tick(image: usize, handler: usize) {
    if OFF.load(Ordering::Relaxed) || image == 0 || handler == 0 {
        return;
    }
    if std::env::var("LARP_HOME").as_deref() == Ok("0") {
        OFF.store(true, Ordering::Relaxed);
        return;
    }
    let now = STARTED.get_or_init(Instant::now).elapsed().as_millis() as u64;
    if now < NEXT_MS.load(Ordering::Relaxed) {
        return;
    }
    NEXT_MS.store(now + 120, Ordering::Relaxed);
    // LARP_HOME_OFF=<from>-<to> (world s, a test): no line of the mod's in
    // the homes then, to see which prompt the game itself shows at a spot.
    if let (Some(w), Ok(v)) = (larp_hle::settings::shop::world_ms(), std::env::var("LARP_HOME_OFF")) {
        if let Some((a, b)) = v.split_once('-').and_then(|(a, b)| Some((a.trim().parse::<f64>().ok()?, b.trim().parse::<f64>().ok()?))) {
            if (a * 1000.0) as u64 <= w && w < (b * 1000.0) as u64 {
                crate::shopprompt::offer(Source::Home, None);
                return;
            }
        }
    }
    // SAFETY: on the hook's script thread inside a native call; the natives
    // are this build's and take these cells.
    unsafe { step(image, handler, now) };
}

/// # Safety
/// As `call`.
unsafe fn step(image: usize, handler: usize, now: u64) {
    // SAFETY: by contract, throughout.
    unsafe {
        let me = call(handler, &[]);
        if me[0] == 0 && me[1] == 0 {
            return;
        }
        let r = call(image + GET_ENTITY_COORDS, &[me[0], me[1], 1]);
        let pos = [f32::from_bits(r[0] as u32), f32::from_bits((r[0] >> 32) as u32), f32::from_bits(r[1] as u32)];
        // LARP_HOME_HURT=<world s>,...: health to half then (a test of eating and sleeping).
        if let (Some(w), Some(list)) = (larp_hle::settings::shop::world_ms(), std::env::var("LARP_HOME_HURT").ok()) {
            let due: Vec<u64> = list.split(',').filter_map(|t| t.trim().parse::<f64>().ok()).map(|t| (t * 1000.0) as u64).collect();
            let done = HURT_DONE.load(Ordering::Relaxed) as usize;
            if done < due.len() && w >= due[done] {
                HURT_DONE.store(done as u64 + 1, Ordering::Relaxed);
                let max = call(image + GET_PED_MAX_HEALTH, &[me[0], me[1]])[0] as u32;
                call(image + SET_ENTITY_HEALTH, &[me[0], me[1], u64::from(max / 2), 0, 0, 0, 0]);
                tracing::info!("home test: health set to {} of {max}", max / 2);
            }
        }
        // (The cruise ship's suite is his home while he is in it: its bed,
        // minibar and bath, shopcruise.rs.)
        let home = crate::shopentry::inside_home().or_else(crate::shoprooms::cruise::suite_home);
        save_nudge(image, [me[0], me[1]], now);
        // LARP_HOME_LIE_AT=<world s>,... (a test): the lie-down at the bed
        // nearest him (within 25 m) then, as his Hold Y would, to frame every
        // home's bed in one run.
        if let (Some(w), Ok(v)) = (larp_hle::settings::shop::world_ms(), std::env::var("LARP_HOME_LIE_AT")) {
            static LIE_AT_DONE: AtomicU64 = AtomicU64::new(0);
            for (k, t) in v.split(',').filter_map(|t| t.trim().trim_start_matches('w').parse::<f64>().ok()).enumerate().take(64) {
                let bit = 1u64 << k;
                if w < (t * 1000.0) as u64 || LIE_AT_DONE.load(Ordering::Relaxed) & bit != 0 {
                    continue;
                }
                LIE_AT_DONE.fetch_or(bit, Ordering::Relaxed);
                let d = |p: [f32; 3]| (p[0] - pos[0]).powi(2) + (p[1] - pos[1]).powi(2);
                let near = crate::shoprooms::objects_near_axes(image, pos, 25.0, &BEDS.0).into_iter().min_by(|a, b| d(a.1).total_cmp(&d(b.1)));
                match near {
                    Some((model, at, _, _)) => {
                        tracing::info!("home test: lie-down at the nearest bed {model:#018x} at ({:.2} {:.2} {:.2}), {:.1} m away; his home {home:?}", at[0], at[1], at[2], d(at).sqrt());
                        if !start_lie(image, [me[0], me[1]], at, home.is_some(), now) {
                            tracing::warn!("home test: no lie-down there");
                        }
                    }
                    None => tracing::warn!("home test: no bed within 25 m of ({:.2} {:.2} {:.2})", pos[0], pos[1], pos[2]),
                }
                break;
            }
        }
        // The wake time being chosen: its line, its buttons.
        if choose_step(image, [me[0], me[1]], pos, now) {
            return;
        }
        // A lie-down under way: kept, ended, or cancelled; no line meanwhile.
        if lie_step(image, [me[0], me[1]], pos, now) {
            crate::shopprompt::offer(Source::Home, None);
            return;
        }
        if wardrobe::step(image, [me[0], me[1]], home, pos, now) {
            return;
        }
        let spot = home.and_then(|key| {
            SPOTS
                .iter()
                .filter(|s| s.0 == key && (s.3.is_empty() || crate::shoprooms::has_fixture(key, s.3)))
                .filter_map(|s| {
                    // A stored upgrade has no eat prompt. Leave the fixed
                    // kitchen and ship appliances at their authored spots.
                    let at = if s.3 == "fridge" { crate::shoprooms::fridge_at(key)? } else { s.2 };
                    ((pos[2] - at[2]).abs() < 2.2)
                        .then(|| ((pos[0] - at[0]).hypot(pos[1] - at[1]), s.1, s.1 == Kind::Bed, at))
                })
                .filter(|s| s.0 < NEAR)
                .min_by(|a, b| a.0.total_cmp(&b.0))
        });
        // A fridge, shower or workout line yields to the game's own prompt there.
        let spot = spot.filter(|_| !game_prompt(image, now));
        let bed_at = SCAN.lock().unwrap_or_else(|e| e.into_inner()).1.map_or(pos, |b| b.1);
        let bed = bed_near(image, [me[0], me[1]], pos, now, home.is_some()).map(|(d, owned)| (d, Kind::Bed, owned, bed_at));
        let nearest = match (spot, bed) {
            (Some(a), Some(b)) => Some(if a.0 <= b.0 { a } else { b }),
            (a, b) => a.or(b),
        };
        let notice = NOTICE.lock().unwrap_or_else(|e| e.into_inner()).clone().filter(|n| now < n.1);
        match (notice, nearest) {
            (Some((line, _)), _) => crate::shopprompt::offer(Source::Home, Some((0.0, line))),
            (None, Some((d, kind, owned, at))) => {
                *PROMPT_AT.lock().unwrap_or_else(|e| e.into_inner()) = Some(at);
                let line = if kind == Kind::Bed && owned { "Hold Y   Sleep and save" } else { kind.line() };
                crate::shopprompt::offer(Source::Home, Some((d, line.to_owned())));
                if crate::shopprompt::pressed(Source::Home) {
                    // The bed: the wake time first (choose_step), then the
                    // game's lie-down (else the sleep at once).
                    if kind == Kind::Bed {
                        let h = call(image + CLOCK_HOURS, &[])[0] as u32 % 24;
                        *CHOOSE.lock().unwrap_or_else(|e| e.into_inner()) = Some(Choose { at: pos, kind, owned, hour: (h + crate::shopconfig::int(crate::shopconfig::K::SLEEP_HOURS) as u32) % 24, since: now });
                        larp_hle::settings::shop::set_chooser(true);
                        tracing::info!("home: the wake time asked at the bed");
                        return;
                    }
                    let line = act(image, [me[0], me[1]], kind);
                    if kind == Kind::Bed && owned {
                        let mut n = NUDGE.lock().unwrap_or_else(|e| e.into_inner());
                        *n = Some(Nudge { step: 0, ticket: None, since: now, writes: crate::modsave::writes() });
                        tracing::info!("home: a save is asked after sleeping (the title saves after a money request of the mod's: $1 out)");
                    }
                    *NOTICE.lock().unwrap_or_else(|e| e.into_inner()) = Some((line, now + 4000));
                }
            }
            (None, None) => {
                *PROMPT_AT.lock().unwrap_or_else(|e| e.into_inner()) = None;
                crate::shopprompt::offer(Source::Home, None);
            }
        }
    }
}

/// The wake time being chosen, a step: true while it holds the home's line.
/// Left/Right an hour less or more, A the sleep (the lie-down, else at once),
/// B back; gone after 30 s idle or 3 m away.
///
/// # Safety
/// As `call`.
unsafe fn choose_step(image: usize, me: [u64; 2], pos: [f32; 3], now: u64) -> bool {
    use larp_hle::settings::shop as hle;
    let mut g = CHOOSE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(c) = g.as_mut() else { return false };
    // SAFETY: by contract, throughout.
    unsafe {
        hle::chooser_keep();
        let pressed = hle::chooser_take();
        let far = ((pos[0] - c.at[0]).powi(2) + (pos[1] - c.at[1]).powi(2)).sqrt() > 3.0;
        if pressed & hle::CHOOSE_B != 0 || far || now > c.since + 30_000 {
            *g = None;
            hle::set_chooser(false);
            crate::shopprompt::offer(Source::Home, None);
            tracing::info!("home: no sleep (back)");
            return true;
        }
        if pressed & hle::CHOOSE_LEFT != 0 {
            c.hour = (c.hour + 23) % 24;
            c.since = now;
        }
        if pressed & hle::CHOOSE_RIGHT != 0 {
            c.hour = (c.hour + 1) % 24;
            c.since = now;
        }
        if pressed & hle::CHOOSE_A != 0 {
            let (wake, kind, owned) = (c.hour, c.kind, c.owned);
            *g = None;
            drop(g);
            hle::set_chooser(false);
            *WAKE.lock().unwrap_or_else(|e| e.into_inner()) = Some(wake);
            tracing::info!("home: sleep until {} chosen", clock_text(wake, 0));
            let bed_at = PROMPT_AT.lock().unwrap_or_else(|e| e.into_inner()).unwrap_or(pos);
            if !start_lie(image, me, bed_at, owned, now) {
                let line = act(image, me, kind);
                if owned {
                    let mut n = NUDGE.lock().unwrap_or_else(|e| e.into_inner());
                    *n = Some(Nudge { step: 0, ticket: None, since: now, writes: crate::modsave::writes() });
                }
                *NOTICE.lock().unwrap_or_else(|e| e.into_inner()) = Some((line, now + 4000));
            }
            return true;
        }
        let (h, m) = (call(image + CLOCK_HOURS, &[])[0] as u32 % 24, call(image + CLOCK_MINUTES, &[])[0] as u32 % 60);
        let line = format!("{}   Sleep until {}   Left/Right  Change   A  Sleep   B  Back", clock_text(h, m), clock_text(c.hour, 0));
        crate::shopprompt::offer(Source::Home, Some((0.0, line)));
        true
    }
}

/// A place from the cells a native returns.
fn unplace_cells(r: &[u64]) -> [f32; 3] {
    [f32::from_bits(r[0] as u32), f32::from_bits((r[0] >> 32) as u32), f32::from_bits(r[1] as u32)]
}

/// A place in two cells, as the natives take it.
fn place(v: [f32; 3]) -> [u64; 2] {
    [u64::from(v[0].to_bits()) | u64::from(v[1].to_bits()) << 32, u64::from(v[2].to_bits())]
}

/// The lie-down begins: the lying scenario on the bed's mattress (its middle
/// from the bed's place, axes and size; 0.55 m up), along the bed's longer
/// side, him put there by the task. False if no bed (the sleep at once).
///
/// # Safety
/// As `call`.
unsafe fn start_lie(image: usize, me: [u64; 2], bed_at: [f32; 3], owned: bool, now: u64) -> bool {
    // Where bed objects overlap (the motel room: its bed and a bed with its
    // nightstands, 2.80 x 2.75 m, run 880 laid him across it), the smallest
    // footprint: the bed itself.
    // SAFETY: by contract, throughout.
    unsafe {
        let found: Vec<_> = crate::shoprooms::objects_near_axes(image, bed_at, 0.5, &BEDS.0)
            .into_iter()
            .filter_map(|b| crate::shoprooms::dims(image, b.0).map(|d| (b, d)))
            .collect();
        let Some(((model, p, r, fw), (lo, hi))) = found.into_iter().min_by(|a, b| {
            let area = |d: &([f32; 3], [f32; 3])| (d.1[0] - d.0[0]) * (d.1[1] - d.0[1]);
            area(&a.1).total_cmp(&area(&b.1))
        }) else {
            return false;
        };
        let (cx, cy) = ((lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0);
        let top = (lo[2] + 0.55).min(hi[2]);
        // Along the bed's forward axis (its length in every bed seen); the
        // other only when that side is clearly longer (the ship's king bed,
        // 2.55 x 2.44 m, laid him across it by the longer side, run 882).
        let axis = if hi[0] - lo[0] > 1.25 * (hi[1] - lo[1]) { r } else { fw };
        // LARP_HOME_LIE_TYPE=<hex>,..., LARP_HOME_LIE_TURN=<radians>,... and
        // LARP_HOME_LIE_SHIFT=<m>,... (tests): another scenario type, an added
        // turn and the place's shift toward the head, one per lie-down in turn.
        static TRIES_T: AtomicU64 = AtomicU64::new(0);
        let kt = TRIES_T.fetch_add(1, Ordering::Relaxed) as usize;
        let nth = |name: &str| std::env::var(name).ok().and_then(|v| v.split(',').nth(kt).map(|t| t.trim().to_owned()));
        // The scenario lays him from its place toward his feet: from the
        // mattress's middle his feet were on the footboard (run 879); the
        // place 0.4 m toward the head.
        let recline_here = !LYING_ONLY.contains(&model) && nth("LARP_HOME_LIE_TYPE").is_none_or(|t| u32::from_str_radix(t.trim_start_matches("0x"), 16).ok() == Some(LIE_TYPE));
        let blen = if axis == fw { hi[1] - lo[1] } else { hi[0] - lo[0] };
        let recline_shift = (RECLINE_REACH - blen / 2.0).clamp(-0.3, 0.05);
        let shift = nth("LARP_HOME_LIE_SHIFT").and_then(|t| t.parse::<f32>().ok()).unwrap_or(if recline_here { recline_shift } else { 0.4 });
        let at = [p[0] + r[0] * cx + fw[0] * cy + axis[0] * shift, p[1] + r[1] * cx + fw[1] * cy + axis[1] * shift, p[2] + top];
        let turn = nth("LARP_HOME_LIE_TURN").and_then(|t| t.parse::<f32>().ok()).unwrap_or(0.0);
        let default_type = if LYING_ONLY.contains(&model) { LYING_TYPE } else { LIE_TYPE };
        let lie_type = nth("LARP_HOME_LIE_TYPE").and_then(|t| u32::from_str_radix(t.trim_start_matches("0x"), 16).ok()).unwrap_or(default_type);
        let turn = turn + if lie_type == LIE_TYPE { RECLINE_TURN } else { 0.0 };
        // The set camera: the bed's middle, its head along `axis`, its length.
        let len = if axis == fw { hi[1] - lo[1] } else { hi[0] - lo[0] };
        let side = [axis[1], -axis[0]];
        let mid = [p[0] + r[0] * cx + fw[0] * cy, p[1] + r[1] * cx + fw[1] * cy, p[2] + top];
        // Four places to try, in turn (the first with a clear view: beyond
        // the foot on either side, then beside the bed on either side; the
        // beach house's foot is a wall, run 970).
        // (Further back and higher than the first form, looking at the bed's
        // middle: at the beach house it stood close and low, his knee filling
        // the frame, run 984 frame-8899; the lead: the whole bed in view.)
        let at_ = |back: f32, aside: f32| [mid[0] - axis[0] * back + side[0] * aside, mid[1] - axis[1] * back + side[1] * aside, mid[2] + 1.6];
        let tries = [at_(len / 2.0 + 1.8, 0.9), at_(len / 2.0 + 1.8, -0.9), at_(0.0, 2.6), at_(0.0, -2.6)];
        let look = [mid[0] + axis[0] * 0.3, mid[1] + axis[1] * 0.3, mid[2] + 0.1];
        *LIE_CAM_AT.lock().unwrap_or_else(|e| e.into_inner()) = Some((tries, look));
        // (The scenario's heading points from his head to his feet: facing
        // the bed's head end he lay head at the foot, run 877. A bed's
        // forward axis points to its head: the prop's place rows say so for
        // the double beds, head north at heading 0.)
        let heading = (-axis[0]).atan2(axis[1]) + std::f32::consts::PI + turn;
        // LARP_HOME_LIE_SIT=<0|1>,... (a test): the task's sit flag, one per
        // lie-down in turn (default 0).
        static TRIES: AtomicU64 = AtomicU64::new(0);
        let k = TRIES.fetch_add(1, Ordering::Relaxed) as usize;
        let sit = std::env::var("LARP_HOME_LIE_SIT").ok().and_then(|v| v.split(',').nth(k).and_then(|t| t.trim().parse::<u64>().ok())).unwrap_or(0);
        let q = place(at);
        call(image + SCENARIO_AT, &[me[0], me[1], u64::from(lie_type), q[0], q[1], u64::from(heading.to_bits()), u64::from(u32::MAX), sit, 1, 0, u64::from((-1.0f32).to_bits()), 0]);
        tracing::info!("home: lie-down ({lie_type:#010x}) at the bed {model:#018x}: at ({:.2} {:.2} {:.2}) heading {heading:.2}, sit {sit} (the bed at ({:.2} {:.2} {:.2}), its size {:.2} x {:.2} x {:.2})", at[0], at[1], at[2], p[0], p[1], p[2], hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]);
        let here = unplace_cells(&call(image + GET_ENTITY_COORDS, &[me[0], me[1], 1]));
        let facing = f32::from_bits(call(image + GET_ENTITY_HEADING, &[me[0], me[1]])[0] as u32);
        *LIE.lock().unwrap_or_else(|e| e.into_inner()) = Some(Lie { at, stand: [here[0], here[1], here[2], facing], owned, since: now, down: None, stage: 0, staged: now });
        true
    }
}

/// A lie-down under way, a step: true while it holds the home's line.
///
/// # Safety
/// As `call`.
unsafe fn lie_step(image: usize, me: [u64; 2], pos: [f32; 3], now: u64) -> bool {
    let mut g = LIE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(l) = g.as_mut() else { return false };
    // SAFETY: by contract, throughout.
    unsafe {
        let using = call(image + USING_SCENARIO, &[me[0], me[1], 0])[0] & 0xff != 0;
        let far = ((pos[0] - l.at[0]).powi(2) + (pos[1] - l.at[1]).powi(2)).sqrt() > 4.0;
        match l.stage {
            0 => {
                if using && l.down.is_none() {
                    l.down = Some(now);
                    tracing::info!("home: he lies on the bed after {} ms", now - l.since);
                }
                match l.down {
                    // Never down: the sleep at once, as before.
                    None if now >= l.since + 6000 => {
                        call(image + CLEAR_TASKS, &[me[0], me[1], 1, 0]);
                        let owned = l.owned;
                        *g = None;
                        drop(g);
                        tracing::warn!("home: he did not lie down; the sleep at once");
                        finish_sleep(image, me, owned, now);
                        return true;
                    }
                    None => {}
                    // B: up by the scenario's own exit, no sleep (the game holds
                    // a scenario of the player's through his buttons: run 885).
                    Some(_) if larp_hle::settings::shop::b_down() => {
                        call(image + NORMAL_EXIT, &[me[0], me[1]]);
                        call(image + CLEAR_TASKS, &[me[0], me[1], 0, 0]);
                        l.stage = 2;
                        l.staged = now;
                        tracing::info!("home: B: he gets up before sleeping");
                        *WAKE.lock().unwrap_or_else(|e| e.into_inner()) = None;
                        *NOTICE.lock().unwrap_or_else(|e| e.into_inner()) = Some(("You got up.".to_owned(), now + 2500));
                        return true;
                    }
                    // Up again some other way, or gone: no sleep.
                    Some(_) if !using || far => {
                        *g = None;
                        tracing::info!("home: he got up before sleeping");
                        *WAKE.lock().unwrap_or_else(|e| e.into_inner()) = None;
                        *NOTICE.lock().unwrap_or_else(|e| e.into_inner()) = Some(("You got up.".to_owned(), now + 2500));
                        return true;
                    }
                    Some(t) if now >= t + 3500 => {
                        FADE.store(1, Ordering::Relaxed);
                        l.stage = 1;
                        l.staged = now;
                    }
                    Some(_) => {}
                }
                true
            }
            1 => {
                let dark = call(image + IS_FADED_OUT, &[])[0] & 0xff != 0;
                if dark || now >= l.staged + 2000 {
                    // Up by the scenario's own exit.
                    call(image + NORMAL_EXIT, &[me[0], me[1]]);
                    call(image + CLEAR_TASKS, &[me[0], me[1], 0, 0]);
                    let owned = l.owned;
                    l.stage = 2;
                    l.staged = now;
                    drop(g);
                    finish_sleep(image, me, owned, now);
                    FADE.store(3, Ordering::Relaxed);
                    tracing::info!("home: the sleep in bed done (faded out: {dark})");
                    return true;
                }
                true
            }
            _ => {
                // Up again: kept where he stood if he drops or strays.
                // (Dropped below both where he stood and the mattress, or more
                // than 4 m from both: run 981's first form fired with him still
                // on the bed, 6.6 m from where a test had started him.)
                let st = l.stand;
                let flat = |a: [f32; 3], b: [f32; 3]| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt();
                let dropped = pos[2] < st[2].min(l.at[2]) - 0.8;
                let away = flat(pos, [st[0], st[1], st[2]]) > 4.0 && flat(pos, l.at) > 4.0;
                if dropped || away {
                    let q = place([st[0], st[1], st[2]]);
                    call(image + REQUEST_COLLISION_AT_COORD, &[q[0], q[1]]);
                    call(image + SET_ENTITY_COORDS, &[me[0], me[1], q[0], q[1], 0, 0, 0, 0, 0]);
                    call(image + SET_ENTITY_HEADING, &[me[0], me[1], u64::from(st[3].to_bits())]);
                    tracing::warn!("home: after getting up he was at ({:.2} {:.2} {:.2}): put back where he stood ({:.2} {:.2} {:.2})", pos[0], pos[1], pos[2], st[0], st[1], st[2]);
                    *g = None;
                } else if now >= l.staged + 3000 {
                    *g = None;
                }
                false
            }
        }
    }
}

/// The sleep itself, as before: 8 hours, health, the line, the save asked
/// (his home's bed).
///
/// # Safety
/// As `call`.
unsafe fn finish_sleep(image: usize, me: [u64; 2], owned: bool, now: u64) {
    // SAFETY: by contract.
    let line = unsafe { act(image, me, Kind::Bed) };
    if owned {
        let mut n = NUDGE.lock().unwrap_or_else(|e| e.into_inner());
        *n = Some(Nudge { step: 0, ticket: None, since: now, writes: crate::modsave::writes() });
        tracing::info!("home: a save is asked after sleeping (the title saves after a money request of the mod's: $1 out)");
    }
    *NOTICE.lock().unwrap_or_else(|e| e.into_inner()) = Some((line, now + 4000));
}

/// How far from a bed's place its line reaches: its longer side and 0.6 m,
/// 2.4 m at least (sizes by GET_ENTITY_MODEL_DIMENSIONS through a bed made
/// in the world; known once per model).
fn bed_reach(image: usize, model: u64) -> f32 {
    static KNOWN: Mutex<Vec<(u64, f32)>> = Mutex::new(Vec::new());
    let mut k = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(&(_, r)) = k.iter().find(|x| x.0 == model) {
        return r;
    }
    // SAFETY: the dimension native reads the model's archetype.
    let r = unsafe { crate::shoprooms::dims(image, model) }.map_or(2.4, |(lo, hi)| ((hi[0] - lo[0]).max(hi[1] - lo[1]) + 0.6).clamp(2.4, 3.4));
    tracing::info!("home: bed {model:#018x} reaches {r:.1} m");
    k.push((model, r));
    r
}

/// Whether one of the game's own prompts shows now (the last reading of
/// [`game_prompt`], at most 250 ms old while he is in a home).
pub(crate) fn game_prompt_now(image: usize) -> bool {
    let now = STARTED.get_or_init(Instant::now).elapsed().as_millis() as u64;
    game_prompt(image, now)
}

/// Whether any of the game's prompts shows now, a standing one or one that
/// came with an arrival included (the door's Leave line, shopentry.rs).
pub(crate) fn any_game_prompt_now(image: usize) -> bool {
    let _ = game_prompt_now(image);
    crate::shoprooms::game_prompts_raw() > 0
}

/// Whether one of the game's own prompts shows (shoprooms::game_prompts_shown,
/// read at most four times a second; a change is logged).
fn game_prompt(image: usize, now: u64) -> bool {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    static LAST: AtomicBool = AtomicBool::new(false);
    if now < NEXT.load(Ordering::Relaxed) {
        return LAST.load(Ordering::Relaxed);
    }
    NEXT.store(now + 250, Ordering::Relaxed);
    let (n, kind, with) = crate::shoprooms::game_prompts_shown(image);
    let shown = n > 0;
    if LAST.swap(shown, Ordering::Relaxed) != shown {
        tracing::info!("home: the game's own prompt {} ({n} actions showing; the first of type {kind}, with {with:#x})", if shown { "shows: the mod's line yields" } else { "is gone" });
    }
    shown
}

/// The beds (shophome_beds.txt) and the game's own bed markers, by model key.
static BEDS: std::sync::LazyLock<(std::collections::HashSet<u64>, std::collections::HashSet<u64>)> = std::sync::LazyLock::new(|| {
    let beds = include_str!("shophome_beds.txt").lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).map(crate::shoprooms::mm3).collect();
    let marks = ["prop_am_code_ib_bed_01a", "prop_am_code_ib_bed_nb15b_01a"].iter().map(|n| crate::shoprooms::mm3(n)).collect();
    (beds, marks)
});
/// The last bed scan: when the next is due, what it found.
static SCAN: Mutex<(u64, Option<(u64, [f32; 3], bool)>)> = Mutex::new((0, None));

fn bed_offer(in_home: bool, marked: bool) -> Option<bool> {
    // A native marker stays present while its action prompt flickers.
    (in_home || !marked).then_some(in_home)
}

/// A bed within reach of the player on foot, roughly in front of him, when
/// he may sleep (not wanted, not in a fight, the game offering nothing of
/// its own there): its flat distance and whether it is his (in a home he
/// came into through its door). The story safehouses have their own sleep
/// prompt. One pool pass a second; four a second while a bed is near.
///
/// # Safety
/// As `call`.
unsafe fn bed_near(image: usize, me: [u64; 2], pos: [f32; 3], now: u64, in_home: bool) -> Option<(f32, bool)> {
    // SAFETY: by contract, throughout.
    unsafe {
        let mut scan = SCAN.lock().unwrap_or_else(|e| e.into_inner());
        if now >= scan.0 {
            let found = if call(image + IS_PED_ON_FOOT, &[me[0], me[1]])[0] & 0xff == 0 {
                None
            } else {
                let (beds, marks) = &*BEDS;
                let near = crate::shoprooms::objects_near(image, pos, 3.4, beds);
                let best = near.into_iter().min_by(|a, b| {
                    let d = |p: [f32; 3]| (p[0] - pos[0]).powi(2) + (p[1] - pos[1]).powi(2);
                    d(a.1).total_cmp(&d(b.1))
                });
                best.and_then(|(model, at)| {
                    let marked = !crate::shoprooms::objects_near(image, at, 3.0, marks).is_empty();
                    bed_offer(in_home, marked).map(|owned| (model, at, owned))
                })
            };
            if found.is_some() != scan.1.is_some() {
                match found {
                    Some((m, at, owned)) => tracing::info!("home: bed {m:#018x} at ({:.2} {:.2} {:.2}) near (his: {owned})", at[0], at[1], at[2]),
                    None => tracing::info!("home: no bed near"),
                }
            }
            scan.1 = found;
            scan.0 = now + if found.is_some() { 250 } else { 1000 };
        }
        let (model, at, owned) = scan.1?;
        let d = ((at[0] - pos[0]).powi(2) + (at[1] - pos[1]).powi(2)).sqrt();
        // In reach anywhere beside the bed, whatever he faces (the lead's
        // bar, 2026-12-11): a bed's place is one end of it, so the reach is
        // its length and 0.6 m (2.4 m at least).
        if d > bed_reach(image, model) {
            return None;
        }
        if (at[2] - pos[2]).abs() > 2.0 {
            return None;
        }
        if call(image + GET_PLAYER_WANTED_LEVEL, &[me[0], me[1]])[0] as i32 > 0 || call(image + IS_PED_IN_COMBAT, &[me[0], me[1], 0, 0])[0] & 0xff != 0 {
            return None;
        }
        let mut target = [0u64; 2];
        if call(image + INTERACTION_TARGET, &[0, target.as_mut_ptr() as u64, 0, 1])[0] & 0xff != 0 {
            // The game offers something of its own here: its prompt wins.
            return None;
        }
        // The game's own prompt shows (its "(Y) REST" at a story bed, run
        // 203; the interaction target above read 0 there): it wins.
        if game_prompt(image, now) {
            return None;
        }
        Some((d, owned))
    }
}

/// The save after sleeping in a bed of his: the title saves its story
/// container shortly after a money request of the mod's (FINDINGS, run 114:
/// 0.03-1.3 s after an add; _QUEUE_SAVEGAME_OPERATION queues no story save),
/// so $1 is taken through the one money route (shopmoney.rs), and kept.
struct Nudge {
    /// 0: take $1; 1: waiting; 2: give $1 (only when the $1 could not be taken); 3: waiting; 4: watching the save.
    step: u8,
    ticket: Option<u64>,
    since: u64,
    writes: u64,
}
static NUDGE: Mutex<Option<Nudge>> = Mutex::new(None);

/// # Safety
/// As `call`.
unsafe fn save_nudge(image: usize, me: [u64; 2], now: u64) {
    // SAFETY: by contract, throughout.
    unsafe {
        let mut guard = NUDGE.lock().unwrap_or_else(|e| e.into_inner());
        let Some(n) = guard.as_mut() else { return };
        if now > n.since + 30_000 {
            tracing::info!("home: no save seen 30 s after sleeping (step {})", n.step);
            *guard = None;
            return;
        }
        use crate::shopmoney::Ask;
        match n.step {
            0 | 2 => {
                let inventory = call(image + INVENTORY_ID_FROM_PED, &[me[0], me[1]])[0] as u32;
                let ask = if n.step == 0 { Ask::Charge(1) } else { Ask::Income(1) };
                if let Ok(t) = crate::shopmoney::start(image, inventory, ask, "a save after sleeping") {
                    n.ticket = Some(t);
                    n.step += 1;
                }
            }
            1 | 3 => {
                if let Some(o) = n.ticket.and_then(crate::shopmoney::take) {
                    tracing::info!("home: save nudge {:?}: {} -> {}", o.ask, o.before, o.after);
                    // A refused charge (no money that pays): the income alone.
                    // A paid charge: no $1 back (run 806: with BuckMe full, as
                    // in the owner's save, the $1 back brought up the game's
                    // "You have reached the limit of your BuckMe account" box
                    // after every sleep). The title saves after the one request.
                    n.step = if n.step == 1 && !o.charged() { 2 } else { 4 };
                    n.ticket = None;
                }
            }
            _ => {
                if crate::modsave::writes() > n.writes {
                    tracing::info!("home: the title saved after sleeping");
                    *NOTICE.lock().unwrap_or_else(|e| e.into_inner()) = Some(("Game saved.".to_owned(), now + 3000));
                    *guard = None;
                }
            }
        }
    }
}

/// A save of the title asked as after sleeping ($1 out through the
/// one money route; tests).
pub(crate) fn ask_save() {
    let now = STARTED.get_or_init(Instant::now).elapsed().as_millis() as u64;
    *NUDGE.lock().unwrap_or_else(|e| e.into_inner()) = Some(Nudge { step: 0, ticket: None, since: now, writes: crate::modsave::writes() });
}

/// A drink from a yacht's bartender (shopyacht.rs): the fridge's Eat, 15
/// minutes on and health full; answers the line to show.
///
/// # Safety
/// As `call`.
pub(crate) unsafe fn drink(image: usize, me: [u64; 2]) -> String {
    // SAFETY: by contract.
    let line = unsafe { act(image, me, Kind::Fridge) };
    if line.ends_with("restored.") { "You had a drink. Health restored.".to_owned() } else { "You had a drink.".to_owned() }
}

/// A meal from a home's housekeeper (shopstaff.rs): the fridge's Eat.
///
/// # Safety
/// As `call`.
pub(crate) unsafe fn meal(image: usize, me: [u64; 2]) -> String {
    // SAFETY: by contract.
    let line = unsafe { act(image, me, Kind::Fridge) };
    if line.ends_with("restored.") { "You had a meal. Health restored.".to_owned() } else { "You had a meal.".to_owned() }
}

/// Clear the same marks as a shower without advancing the clock.
unsafe fn clean_up(image: usize, me: [u64; 2]) {
    // SAFETY: a live player on the script thread.
    unsafe {
        call(image + CLEAR_BLOOD, &me);
        call(image + CLEAR_DIRT, &me);
        call(image + CLEAR_WETNESS, &me);
    }
}

/// Refill the current meter. Only a workout may increase the rank.
unsafe fn refill_stamina(image: usize, me: [u64; 2]) {
    // SAFETY: a live player on the script thread.
    unsafe {
        let full = f32::from_bits(call(image + GET_MAX_STAMINA, &me)[0] as u32);
        if full.is_finite() && full > 0.0 {
            call(image + RESTORE_STAMINA, &[me[0], me[1], u64::from(full.to_bits())]);
        }
    }
}

/// The butler has everything ready by the end of the meal. Time passes once.
///
/// # Safety
/// As `meal`, for the player at the butler's post.
pub(crate) unsafe fn get_ready(image: usize, me: [u64; 2]) {
    // SAFETY: by contract, throughout.
    unsafe {
        let _ = meal(image, me);
        clean_up(image, me);
        call(image + SET_PED_SWEAT, &[me[0], me[1], 0]);
        refill_stamina(image, me);
        let stamina = f32::from_bits(call(image + GET_STAMINA, &me)[0] as u32);
        tracing::info!("home: after the butler's service, stamina {stamina:.1}");
    }
}

/// Does `kind`'s thing for the player; answers the line to show.
///
/// # Safety
/// As `call`.
unsafe fn act(image: usize, me: [u64; 2], kind: Kind) -> String {
    // SAFETY: by contract, throughout.
    unsafe {
        let clock = || (call(image + CLOCK_HOURS, &[])[0] as i32, call(image + CLOCK_MINUTES, &[])[0] as i32);
        let health = || call(image + GET_ENTITY_HEALTH, &[me[0], me[1]])[0] as i32;
        let stamina = || f32::from_bits(call(image + GET_STAMINA, &[me[0], me[1]])[0] as u32);
        let (h0, s0, c0) = (health(), stamina(), clock());
        let max = call(image + GET_PED_MAX_HEALTH, &[me[0], me[1]])[0] as u32;
        let heal = || {
            if max > 0 {
                call(image + SET_ENTITY_HEALTH, &[me[0], me[1], u64::from(max), 0, 0, 0, 0]);
            }
        };
        let line = match kind {
            Kind::Bed => match WAKE.lock().unwrap_or_else(|e| e.into_inner()).take() {
                Some(wake) => {
                    let (h, m) = (call(image + CLOCK_HOURS, &[])[0] as u32 % 24, call(image + CLOCK_MINUTES, &[])[0] as u32 % 60);
                    let d = minutes_to(h, m, wake);
                    call(image + ADD_TO_CLOCK_TIME, &[u64::from(d / 60), u64::from(d % 60), 0]);
                    heal();
                    tracing::info!("home: slept from {} until {} ({} min)", clock_text(h, m), clock_text(wake, 0), d);
                    format!("You slept until {}.", clock_text(wake, 0))
                }
                None => {
                    // (No hour chosen: shopconfig's sleep_hours.)
                    let h = crate::shopconfig::int(crate::shopconfig::K::SLEEP_HOURS);
                    call(image + ADD_TO_CLOCK_TIME, &[h as u64, 0, 0]);
                    heal();
                    format!("You slept {}.", crate::shopconfig::count(h, "hour", "hours"))
                }
            },
            Kind::Fridge => {
                call(image + ADD_TO_CLOCK_TIME, &crate::shopconfig::clock(crate::shopconfig::int(crate::shopconfig::K::MEAL_MINUTES)));
                heal();
                // (Run 801: "Health restored" at full health, 198 of 198.)
                if max > 0 && h0 < max as i32 { "You ate. Health restored.".to_owned() } else { "You ate.".to_owned() }
            }
            Kind::Shower => {
                clean_up(image, me);
                call(image + ADD_TO_CLOCK_TIME, &crate::shopconfig::clock(crate::shopconfig::int(crate::shopconfig::K::SHOWER_MINUTES)));
                "You showered.".to_owned()
            }
            Kind::Weights => {
                let minutes = crate::shopconfig::count(crate::shopconfig::int(crate::shopconfig::K::WORKOUT_MINUTES), "minute", "minutes");
                call(image + ADD_TO_CLOCK_TIME, &crate::shopconfig::clock(crate::shopconfig::int(crate::shopconfig::K::WORKOUT_MINUTES)));
                refill_stamina(image, me);
                call(image + SET_PED_SWEAT, &[me[0], me[1], u64::from(100f32.to_bits())]);
                // The stamina rank's gain, once an in-game day (shopfitness.rs).
                match crate::shoprooms::fitness::train(image) {
                    Some(gain) => format!("You worked out for {minutes}. {gain}"),
                    None => format!("You worked out for {minutes}."),
                }
            }
        };
        if kind == Kind::Bed {
            crate::modsave::woke_up();
        }
        let (h1, s1, c1) = (health(), stamina(), clock());
        tracing::info!(
            "home: {kind:?} done: clock {:02}:{:02} -> {:02}:{:02}; health {h0} -> {h1} (max {max}); stamina {s0:.1} -> {s1:.1}",
            c0.0,
            c0.1,
            c1.0,
            c1.1
        );
        line
    }
}

#[cfg(test)]
mod alarm_tests {
    use super::{clock_text, minutes_to};

    #[test]
    fn a_story_bed_keeps_its_native_prompt_outside_owned_homes() {
        assert_eq!(super::bed_offer(false, true), None);
        assert_eq!(super::bed_offer(false, false), Some(false));
        assert_eq!(super::bed_offer(true, true), Some(true));
        assert_eq!(super::bed_offer(true, false), Some(true));
    }

    #[test]
    fn every_paid_fridge_has_its_own_interaction_on_the_original_floor() {
        let mut checked = 0;
        for &(home, _, at, group) in super::SPOTS {
            if group != "fridge" { continue; }
            let actual = crate::shoprooms::fridge_at(home).expect("missing fridge fixture");
            assert!(actual.iter().zip(at).all(|(&a, b)| (a - b).abs() < 0.002));
            checked += 1;
        }
        assert_eq!(checked, 3);
    }

    #[test]
    fn clock_text_is_twelve_hour() {
        assert_eq!(clock_text(0, 5), "12:05 am");
        assert_eq!(clock_text(12, 54), "12:54 pm");
        assert_eq!(clock_text(20, 0), "8:00 pm");
        assert_eq!(clock_text(7, 0), "7:00 am");
    }

    #[test]
    fn minutes_to_wake() {
        // 12:54, wake at 20:00: 7 h 6 min.
        assert_eq!(minutes_to(12, 54, 20), 426);
        // 12:54, wake at 12:00: the next day, 23 h 6 min.
        assert_eq!(minutes_to(12, 54, 12), 1386);
        // 07:00, wake at 07:00: a whole day, never nothing.
        assert_eq!(minutes_to(7, 0, 7), 1440);
        // 23:30, wake at 06:00: 6 h 30 min, over midnight.
        assert_eq!(minutes_to(23, 30, 6), 390);
    }
}
