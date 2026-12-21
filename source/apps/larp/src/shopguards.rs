//! Bodyguards hired in PandaMart (the owner, 2026-12-12: "Body guards yoy can
//! buy that follow you around different tiers have better weapons").
//!
//! A child of shoprooms: the guards are made, kept and deleted on the rooms'
//! maker thread with shopstretch.rs's method (one frame of the scripts'
//! Native module pushed so its own Task<Ped> type is used, the task pinned
//! until done; STRETCH.md section 3), and every creation passes the guard on
//! the title's 400-entry script entity table (RESERVE_FOR_GAME stays free).
//! The money (hire fee, daily wage) runs on the shop's hook through
//! shopmoney, as the businesses' does.
//!
//! The game's own AI does the guarding. A guard joins the player's ped group
//! (the 16-byte group from GET_PED_GROUP_INDEX, SET_PED_AS_GROUP_MEMBER, the
//! leader teleport, the group's follow switch) and gets the scripts' buddy
//! mode and the "buddy_on_mission" behaviour tag, as the game's own mission
//! companions do. Relationship group rel_player_ally (the scripts' own, 737
//! sites in script_hashes.tsv); combat attributes AlwaysFight,
//! DisableFleeFromCombat, UseCover, no fleeing; config flag
//! DontInfluenceWantedLevel (7). Weapons are the game's loadouts
//! (_GIVE_WEAPON_COLLECTION_TO_PED with the scripts' own loadout names),
//! stowed while he follows and drawn in a fight. Where the group may not do a job, the mod gives the
//! game's tasks: a guard not in the player's car 3 s after he got in is sent
//! to a free seat (TASK_ENTER_VEHICLE) and put in it when far or slow; one
//! drifting on foot gets a short follow task before the 60 m recovery.
//! A person in combat with the player within 50 m is given to every guard
//! not already fighting
//! (TASK_COMBAT_PED). Guards never get a task against anyone else, so they
//! attack the police or bystanders only when those attack the player.
//!
//! At most 3 guards. The group itself takes 19 members [C: vise, the member
//! cap compare in SET_PED_AS_GROUP_MEMBER's handler] and the entity table
//! has room for many; the limit is the car: a four-seat car takes the player
//! and three guards, so all of them ride with him.
//!
//! Life of a guard: he exists only while hired; dead, he is gone (a line
//! says so; hiring again costs the fee again). He waits off the map while
//! the player is inside a mod home or garage (shopentry.rs) and while a
//! mission or cutscene seems to run (a cutscene playing, a person in the
//! player's group who is not a guard, or the title showing an objective of
//! its own: latched 30-90 s), and is made again near the player after it,
//! after a load and when left far behind. The per-save state keeps the
//! guards' tiers, the day their wages are paid to and wait/follow
//! (modsave tag `g`), never the peds.
//!
//! Wages: at each in-game midnight (shopclock's day number) every hired
//! guard's wage is taken through shopmoney, for each day passed (at most 7).
//! If the money is short, the guard with the highest wage leaves (a line
//! says so) and the rest is asked again.
//!
//! Test switches (with LARP_SHOP=1; times as shopgoto::moment, `w<s>` after
//! the world began):
//! - `LARP_GUARDS_HIRE=<tier 1-3>@<t>|...`: the shop asked for that tier then,
//!   as the phone would.
//! - `LARP_GUARDS_DO=wait@<t>|follow@<t>|dismiss<slot 1-3>@<t>|...`: the
//!   summary's button or a dismiss row pressed then.
//! - `LARP_GUARDS_KILL=<slot 1-3>@<t>|...`: that guard's health set to 0.
//! - `LARP_GUARDS_HOSTILE=<ped model>@<t>|...`: one armed person made 12 m
//!   ahead of the player, in rel_player_enemy, told to fight him (behind the
//!   same table guard); let go 90 s on or when dead.
//! - `LARP_GUARDS_LOOK=<slot 1-3>@<t>|...`: the rooms' script camera 2.6 m in
//!   front of that guard, a frame `gd-look<slot>` 1.5 s on.
//! - `LARP_GUARDS_LOG=<s>`: a state line that often (places, distances, seats,
//!   group, health, armour, weapon, combat, the entity table).
//! - `LARP_GUARDS_SHOTS=1`: frames when a guard is ready and when one dies.
//! - `LARP_GUARDS_MODELS=<tier>:<model>,...`: another model for a tier.
//! - `LARP_GUARDS_LOADOUTS=<tier>:<hash hex>,<hash hex>|...`: other loadouts for
//!   a tier, tried in that order (run 700: the SMG and carbine loadouts showed
//!   no weapon in hand).
//! - `LARP_GUARDS_AWAY=0`: no mission or cutscene check.
//! - `LARP_GUARDS_RECIPE=<word>,...`: `nobuddy` (no buddy mode or tag),
//!   `noarmed` (no buddy_force_armed tag), `nogroup` (follow by task only),
//!   `link` (also CptnTrainer's follower call 0xC753288C9B024633, unknown).
//!
//! Credits: CptnTrainer (CptnMath, github.com/CptnMathh/CptnTrainer,
//! AGPL-3.0 with attribution terms; its bodyguard set-up credits worldsmith
//! by worldsmithh, GPL-3.0-or-later): the set of calls that makes a guard
//! (the player's group, leader teleport, group follow, buddy mode, the
//! buddy_on_mission tag, rel_player_ally, a loadout and the best weapon
//! drawn) was followed, re-measured, no code copied. vise (MIT): the cell
//! layouts of the group, buddy, armour and combat natives and the numbers of
//! the combat attributes and config flags; each cell layout used here was
//! checked against the handler's disassembly [D]. Kerosene (ACDevkit, MIT,
//! through vise's ped catalogue): the guards' model names. ScriptHook VI's
//! name tables (CC BY 4.0): loadout and relationship group names.

use super::{call, cam_off, cam_point, dist, mm3, people_within, place, ray, read, script_pool, token_of, u64_at, unplace, with_program, Rooms, IS_MODEL_IN_CDIMAGE, PED_TASK, RESERVE_FOR_GAME, TASK_PIN, TASK_UNPIN};
use crate::modaddr::Addr;
use crate::shopmoney::{Ask, money};
use crate::shopprompt::Source;
use larp_hle::settings::shop as menu;
use std::sync::Mutex;
use std::time::{Duration, Instant};

// Natives (handler RVAs of build 1794606036; cells checked against each
// handler's reads [D: phone-mod disassembly of the stubs, 2026-12-12]).
const GET_COORDS: Addr = Addr(0x3c0_9d00);
const GET_HEADING: Addr = Addr(0x3c0_9ed0);
/// SET_ENTITY_COORDS (entity 2, place 2, five flags).
const SET_COORDS: Addr = Addr(0x3c1_3760);
const DOES_EXIST: Addr = Addr(0x3c0_7510);
/// VI_CREATE_PED_FROM_MODEL_ASYNC (13 cells: model, place 2, heading in
/// radians [C: vise, the handler wraps it by 2 pi], flags, the Native
/// module's index of Task<Ped> in cell 12).
const CREATE_PED: Addr = Addr(0x4bc_8dc0);
/// DELETE_PED / SET_PED_AS_NO_LONGER_NEEDED (cell 0: the address of the
/// 16-byte handle; both write 16 zero bytes there [C: vise]).
const DELETE_PED: Addr = Addr(0x4bc_9280);
const NO_LONGER_NEEDED: Addr = Addr(0x3c1_2f70);
/// SET_ENTITY_AS_MISSION_ENTITY (entity 2, two flags): the calling script
/// takes the entity (another maker thread's guard can then be deleted).
const MISSION_ENTITY: Addr = Addr(0x3c1_2f00);
pub(super) const IS_MODEL_A_PED: Addr = Addr(0x446_04e0);
/// IS_PED_DEAD_OR_DYING (ped 2, flag).
const DEAD_OR_DYING: Addr = Addr(0x4bd_0030);
const GET_HEALTH: Addr = Addr(0x3c0_9f50);
const GET_MAX_HEALTH: Addr = Addr(0x3c0_a3e0);
/// SET_ENTITY_HEALTH (entity 2, health, the one who did it 2, flag, int).
const SET_HEALTH: Addr = Addr(0x3c1_3be0);
const SET_MAX_HEALTH: Addr = Addr(0x3c1_4790);
/// _FORCE_SET_PED_ARMOUR_ON_BODY_PART (ped 2, f32 value, zone 0-5, flag) and
/// its reader (ped 2, zone) -> f32 [C: vise names; D: cells].
const ARMOUR_SET: Addr = Addr(0x4bc_a200);
const ARMOUR_GET: Addr = Addr(0x4bc_b960);
/// GET_PED_GROUP_INDEX (ped 2) -> the 16-byte group; CREATE_GROUP () ->
/// group; DOES_GROUP_EXIST (group 2).
const GROUP_OF: Addr = Addr(0x4bc_c890);
const CREATE_GROUP: Addr = Addr(0x4bc_8c20);
const GROUP_EXISTS: Addr = Addr(0x4bc_9780);
/// SET_PED_AS_GROUP_LEADER (ped 2, group 2, replace flag).
const SET_LEADER: Addr = Addr(0x4bd_7af0);
/// SET_PED_AS_GROUP_MEMBER (ped 2, group 2).
const SET_MEMBER: Addr = Addr(0x4bd_7b80);
/// IS_PED_GROUP_MEMBER (ped 2, group 2, pending flag).
const IS_MEMBER: Addr = Addr(0x4bd_0840);
/// GET_GROUP_SIZE (group 2, has-leader out, count out); GET_PED_AS_GROUP_MEMBER
/// (group 2, index) -> ped 2.
const GROUP_SIZE: Addr = Addr(0x4bc_ae70);
const GROUP_MEMBER: Addr = Addr(0x4bc_ba60);
const REMOVE_FROM_GROUP: Addr = Addr(0x4bd_43f0);
/// SET_GROUP_SEPARATION_RANGE (group 2, f32 m).
const SEPARATION: Addr = Addr(0x4bd_70a0);
/// SET_PED_CAN_TELEPORT_TO_GROUP_LEADER (ped 2, group 2, flag).
const TELEPORT_TO_LEADER: Addr = Addr(0x4bd_8430);
/// _SET_ENABLE_GROUP_FOLLOW (group 2, flag) [C: vise name].
const GROUP_FOLLOW: Addr = Addr(0x4bd_6ab0);
/// _SET_ENABLE_BUDDY_MODE (ped 2, flag) [C: vise name].
const BUDDY_MODE: Addr = Addr(0x4bd_6a30);
/// _BUDDY_ADD_PED (owner 2, buddy 2) [C: vise name]: recipe `buddyadd`.
const BUDDY_ADD: Addr = Addr(0x4bc_6fa0);
/// 0xC753288C9B024633 (ped 2, ped 2, flag, flag) and its undo
/// 0xF3043095112DFF9F: CptnTrainer's guard calls them; what they do is not
/// known (recipe `link`).
const FOLLOWER_LINK: Addr = Addr(0x4bd_5b20);
const FOLLOWER_UNLINK: Addr = Addr(0x4bd_3de0);
/// _ADD_PED_BEHAVIOR_TAG (ped 2, tag hash).
const BEHAVIOR_TAG: Addr = Addr(0x4bd_3a00);
/// SET_PED_RELATIONSHIP_GROUP_HASH (ped 2, hash).
const SET_REL: Addr = Addr(0x4bd_a5d0);
const GET_REL: Addr = Addr(0x4bc_d6a0);
/// SET_RELATIONSHIP_BETWEEN_GROUPS (kind 0-5, hash, hash).
const REL_BETWEEN: Addr = Addr(0x4bd_b410);
/// SET_PED_COMBAT_ATTRIBUTES (ped 2, attribute, flag).
const COMBAT_ATTR: Addr = Addr(0x3cd_7a40);
const COMBAT_ABILITY: Addr = Addr(0x3cd_79c0);
const ACCURACY: Addr = Addr(0x4bd_78e0);
/// SET_PED_CONFIG_FLAG (ped 2, flag number, on).
const CONFIG_FLAG: Addr = Addr(0x4bd_8670);
const FLEE_ATTRIBUTES: Addr = Addr(0x4bd_8d60);
const BLOCK_EVENTS: Addr = Addr(0x4bd_5cb0);
/// _GIVE_WEAPON_COLLECTION_TO_PED (ped 2, loadout hash, joaat("loadout")).
const GIVE_LOADOUT: Addr = Addr(0x4a8_7ea0);
/// GET_BEST_PED_WEAPON (ped 2, two ints) -> weapon hash.
const BEST_WEAPON: Addr = Addr(0x4a8_21a0);
/// SET_CURRENT_PED_WEAPON (ped 2, weapon, five ints: CptnTrainer's 1 0 0 0 4).
const SET_WEAPON: Addr = Addr(0x4a8_eca0);
/// _GET_PED_CURRENT_HELD_WEAPON (ped 2) -> weapon hash.
const HELD_WEAPON: Addr = Addr(0x4a8_5c40);
const IS_ARMED: Addr = Addr(0x4a8_9230);
const IS_PISTOL: Addr = Addr(0x4a8_b550);
const IS_RIFLE: Addr = Addr(0x4a8_b670);
const IS_SHOTGUN: Addr = Addr(0x4a8_b790);
/// IS_PED_IN_ANY_VEHICLE (ped 2, three flags); GET_VEHICLE_PED_IS_USING
/// (ped 2, int) -> vehicle 2.
const IN_ANY_VEHICLE: Addr = Addr(0x4bf_5e90);
const VEHICLE_USING: Addr = Addr(0x4bf_5050);
/// IS_VEHICLE_SEAT_FREE (vehicle 2, seat); GET_VEHICLE_MAX_NUMBER_OF_PASSENGERS.
const SEAT_FREE: Addr = Addr(0x4a8_a720);
const PASSENGERS: Addr = Addr(0x4a8_4370);
/// SET_PED_INTO_VEHICLE (ped 2, vehicle 2, seat).
const INTO_VEHICLE: Addr = Addr(0x4bf_8ea0);
/// TASK_ENTER_VEHICLE (ped 2, vehicle 2, timeout ms (not 0), seat, f32
/// speed, flags).
const ENTER_VEHICLE: Addr = Addr(0x4bf_a020);
const GETTING_IN: Addr = Addr(0x4bf_5b70);
/// TASK_LEAVE_ANY_VEHICLE (ped 2, int, int).
const LEAVE_ANY_VEHICLE: Addr = Addr(0x44c_7440);
/// TASK_FOLLOW_TO_OFFSET_OF_ENTITY (ped 2, target 2, offset 2, f32 speed,
/// timeout, f32 stop range, two unread cells, persist, an unread cell, flag).
const FOLLOW_OFFSET: Addr = Addr(0x44c_58a0);
/// TASK_STAND_STILL (ped 2, ms; -1 forever).
const STAND_STILL: Addr = Addr(0x44c_84e0);
/// TASK_START_SCENARIO_IN_PLACE_HASH (ped 2, type, 0, enter anim, 0, heading
/// -1.0, false): the wait pose, "stand_police_guard" (0x797321EB; shown to
/// hold on Clear the road's officers, run 855) instead of a bare stand.
/// LARP_GUARDS_WAIT_POSE=<scenario name> (a test) tries another.
const SCENARIO_IN_PLACE: Addr = Addr(0x44c_85f0);
pub(super) const WAIT_POSE: u32 = 0x7973_21eb;
/// CLEAR_PED_TASKS (entity 2, flag, any).
const CLEAR_TASKS: Addr = Addr(0x44b_d630);
/// TASK_COMBAT_PED (ped 2, target 2, four ints: CptnTrainer's 0 0 -1 0).
const COMBAT_PED: Addr = Addr(0x44c_4990);
/// IS_PED_IN_COMBAT (ped 2, target 2; 0 = anyone).
const IN_COMBAT: Addr = Addr(0x3cd_46a0);
/// _IS_CUTSCENE_PLAYING () [C: vise name; the scripts call it].
const CUTSCENE: Addr = Addr(0x4bf_56c0);
const FADED_OUT: Addr = Addr(0x3cd_4910);
const SWITCHING: Addr = Addr(0x445_fe00);
const INVENTORY_ID_FROM_PED: Addr = Addr(0x3e8_a2d0);
/// GET_PLAYER_WANTED_LEVEL (ped 2) [C: vise, a ped handle in this build].
const WANTED: Addr = Addr(0x3e8_85a0);

/// joaat("rel_player_ally") and joaat("rel_player_enemy") (script_hashes.tsv).
const REL_PLAYER_ALLY: u32 = 0xa448_ef1c;
const REL_PLAYER_ENEMY: u32 = 0x4bad_542c;
/// joaat("loadout"): the second argument of every loadout call (639 sites).
const LOADOUT_STAGE: u32 = 0x0665_32dd;
/// Behaviour tags of the game's mission companions.
const TAG_ON_MISSION: u32 = 0xe0d2_835f;
const TAG_FORCE_ARMED: u32 = 0xc078_c60e;
/// The armed person of the fight test (LARP_GUARDS_HOSTILE): lo_criminal.
const HOSTILE_LOADOUT: u32 = 0xad84_84f0;

/// Combat attributes (alphabetical enum, 163 entries [C: vise]).
const CA_EQUIP_BEST: u64 = 6;
const CA_ALWAYS_FIGHT: u64 = 7;
const CA_ALWAYS_FLEE: u64 = 8;
const CA_DISABLE_FLEE: u64 = 43;
const CA_DRIVEBYS: u64 = 61;
const CA_LEAVE_VEHICLES: u64 = 75;
const CA_USE_COVER: u64 = 102;
/// Config flags [C: vise]: 7 DontInfluenceWantedLevel, 222 NeverLeavesGroup.
const PCF_NO_WANTED: u64 = 7;
const PCF_NEVER_LEAVES_GROUP: u64 = 222;
/// LAW::_SUPPRESS_WITNESSES_FOR_PED and _SUPPRESS_WITNESS_REPORTS_FOR_PED
/// (ped 2, on) [vise's table: medium and low confidence]: a guard's shots and
/// kills not seen or reported as crimes (the owner's play, 19:02: 2 stars 18 s
/// after his guards' fight, though they have DontInfluenceWantedLevel). Off
/// with LARP_GUARDS_WITNESS=0 (a comparison run).
const SUPPRESS_WITNESSES: Addr = Addr(0x3e9_2890);
const SUPPRESS_REPORTS: Addr = Addr(0x3e9_2830);
/// LAW::_SET_ALL_PEDS_IGNORE_PED_CRIMES (ped, b) [law flags bit 27] and
/// config flag 113 CantWitnessCrimes, as vise sets on its companions: nobody
/// reacts to a guard's crimes (the owner's play: guards' fights brought 2
/// stars). LARP_GUARDS_CRIMES=0 leaves them off (a comparison run).
const ALL_IGNORE_CRIMES: Addr = Addr(0x3e8_fef0);
const PCF_CANT_WITNESS_CRIMES: u64 = 113;

/// At most this many guards (see the module text).
pub(crate) const CAP: usize = 3;
/// Wages for at most this many days at once (a clock jump, a long sleep).
const MOST_DAYS: i64 = 7;

/// A tier: what the player buys.
pub(crate) struct Tier {
    /// The phone's name and the name inside a sentence.
    pub(crate) name: &'static str,
    pub(crate) one: &'static str,
    pub(crate) weapon: &'static str,
    /// The hire fee and the daily wage: shopconfig's (read with fee() and
    /// wage()).
    pub(crate) fee: crate::shopconfig::K,
    pub(crate) wage: crate::shopconfig::K,
    /// Models in order of choice (the first one the title has is used).
    pub(super) models: &'static [&'static str],
    /// Loadouts in order of choice (the next one if the first left him unarmed).
    loadouts: &'static [u32],
    /// Health as a share of the model's own; armour on each of the six zones.
    health: f32,
    armour: f32,
    accuracy: u64,
    ability: u64,
    about: &'static str,
}

impl Tier {
    pub(crate) fn fee(&self) -> u32 {
        crate::shopconfig::money(self.fee)
    }

    pub(crate) fn wage(&self) -> u32 {
        crate::shopconfig::money(self.wage)
    }
}

/// Loadouts: LO_MISSION_DEFAULT_PISTOL 8db35c42, _REVOLVER_COMPACT 4bd78a34,
/// _SMG_TACTICAL 6484b32e, _SHOTGUN_PUMP 2eb5fe5b, _CARBINE 17f4910c,
/// _ASSAULT b7180766 (loadouts.tsv; the scripts give each with
/// _GIVE_WEAPON_COLLECTION_TO_PED). Models: vise's ped catalogue, to be
/// confirmed by a frame (handoffmod section 21 run plan).
pub(crate) static TIERS: [Tier; 3] = [
    Tier {
        name: "Doorman",
        one: "doorman",
        weapon: "pistol",
        fee: crate::shopconfig::K::GUARD_DOORMAN_FEE,
        wage: crate::shopconfig::K::GUARD_DOORMAN_WAGE,
        models: &["s_m_x_aa_bouncerlow_00", "s_m_m_aa_bouncerhigh_00", "cs_delights_bouncer"],
        loadouts: &[0x8db3_5c42, 0x4bd7_8a34],
        health: 1.0,
        armour: 0.0,
        accuracy: 35,
        ability: 1,
        about: "A doorman, armed with a pistol. He follows you on foot, rides in your car and fights anyone who attacks you, without being asked.",
    },
    Tier {
        name: "Security detail",
        one: "security detail",
        weapon: "submachine gun",
        fee: crate::shopconfig::K::GUARD_DETAIL_FEE,
        wage: crate::shopconfig::K::GUARD_DETAIL_WAGE,
        models: &["s_m_x_privatesecuritybodyguard_00", "s_m_x_aa_privatesecurityhigh_00", "s_m_x_aa_securityguard_00"],
        loadouts: &[0x6484_b32e, 0x2eb5_fe5b],
        health: 1.5,
        armour: 0.0,
        accuracy: 50,
        ability: 2,
        about: "A security detail, armed with a submachine gun, with half again a doorman's health. He follows you, rides in your car and fights anyone who attacks you, without being asked.",
    },
    Tier {
        name: "Private contractor",
        one: "private contractor",
        weapon: "carbine rifle",
        fee: crate::shopconfig::K::GUARD_CONTRACTOR_FEE,
        wage: crate::shopconfig::K::GUARD_CONTRACTOR_WAGE,
        models: &["s_m_x_aa_privatesecurityhighend_00", "s_m_x_di_privatesecurity_00", "s_m_x_aa_privatesecurityhigh_00"],
        loadouts: &[0x17f4_910c, 0xb718_0766],
        health: 2.5,
        armour: 0.0,
        accuracy: 65,
        ability: 2,
        about: "A private contractor, armed with a carbine rifle, with two and a half times a doorman's health. He follows you, rides in your car and fights anyone who attacks you, without being asked.",
    },
];

// ---------------------------------------------------------------------------
// Catalogue keys: 0x4247_0000 ("BG") | 0xff the summary, | 1-3 a tier,
// | 0x100 + slot a dismiss row (the shop's other ranges: 0x5041_0000 packs,
// 0x5354_4100 stash, 0x5052_5600 privacy, 0xe3e0_0000 the empire).

const KEY_BASE: u32 = 0x4247_0000;
const KEY_MASK: u32 = 0xffff_0000;
pub(crate) const SUMMARY: u32 = KEY_BASE | 0xff;

fn tier_key(t: usize) -> u32 {
    KEY_BASE | (t as u32 + 1)
}

fn dismiss_key(slot: usize) -> u32 {
    KEY_BASE | 0x100 | slot as u32
}

pub(crate) fn is_ours(key: u32) -> bool {
    key & KEY_MASK == KEY_BASE && (key == SUMMARY || (1..=3).contains(&(key & 0xffff)) || (0x100..0x100 + CAP as u32).contains(&(key & 0xffff)))
}

fn tier_of_key(key: u32) -> Option<usize> {
    (key & KEY_MASK == KEY_BASE).then(|| (key & 0xffff) as usize).filter(|k| (1..=3).contains(k)).map(|k| k - 1)
}

fn slot_of_key(key: u32) -> Option<usize> {
    (key & KEY_MASK == KEY_BASE).then(|| (key & 0xffff) as usize).filter(|k| (0x100..0x100 + CAP).contains(k)).map(|k| k - 0x100)
}

/// The rows for the catalogue: the summary, the three tiers, the dismiss
/// rows (buttons on the summary's page).
/// Bodyguards are on (proven in runs 700-729; the lead, 2026-12-12); a test
/// may turn them off with `LARP_GUARDS=0`: no rows (the phone's Bodyguards
/// group does not show), no ticks; their save lines are kept as they were.
pub(crate) fn enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| !std::env::var("LARP_GUARDS").is_ok_and(|v| v.trim() == "0"))
}

/// Whether the player's place has had 6 s to stream in since he last jumped
/// more than 50 m (guards are made only then; those with him stay).
static SETTLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Where the guards wait while the player is somewhere they do not follow:
/// 0 nowhere, 1 a home, 2 his yacht, 3 the cruise ship, 4 a business's room
/// (the club). Set by the maker tick, read by the summary's lines.
static OFF_PLACE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// The place the guards stay out of now (OFF_PLACE's numbers): a home or a
/// business entered through its door, aboard his yacht (on its deck, inside its box), aboard or below on
/// the cruise ship, or inside a business's room such as the club.
///
/// # Safety
/// As `call`.
unsafe fn off_place(image: usize, me: [u64; 2], pos: [f32; 3]) -> u8 {
    if let Some(k) = crate::shopentry::inside_home().or_else(crate::shopentry::entering_home) {
        return if crate::business::is_business(k) { 4 } else { 1 };
    }
    // SAFETY: by contract.
    if unsafe { aboard_yacht(image, pos) } {
        return 2;
    }
    if super::cruise::aboard() {
        return 3;
    }
    // Inside a business's room: within its radius and in an interior (the
    // club's radius reaches the street outside its door, where they stay;
    // through the door itself a business is a way, inside_home above).
    // SAFETY: by contract.
    if super::table().iter().any(|r| r.business.is_some() && dist(r.at, pos) < r.radius) && unsafe { call(image + super::GET_INTERIOR_FROM_ENTITY, &[me[0], me[1]])[0] as u32 } != 0 {
        return 4;
    }
    0
}

/// Whether the player stands on his yacht: inside its model's box (1 m of
/// margin round it) and above its origin by a metre or more (on a deck, not
/// in the water beside it).
///
/// # Safety
/// As `call`.
unsafe fn aboard_yacht(image: usize, pos: [f32; 3]) -> bool {
    let Some(h) = super::yacht::his_yacht() else { return false };
    // SAFETY: by contract, throughout.
    unsafe {
        if !yes(call(image + super::DOES_ENTITY_EXIST, &[h[0], h[1]])) {
            return false;
        }
        let at = coords(image, h);
        if pos[2] < at[2] + 1.0 || dist([at[0], at[1], 0.0], [pos[0], pos[1], 0.0]) > 60.0 {
            return false;
        }
        let model = call(image + super::GET_ENTITY_MODEL, &[h[0], h[1]])[0];
        let Some((lo, hi)) = super::dims(image, model) else { return dist([at[0], at[1], 0.0], [pos[0], pos[1], 0.0]) < 20.0 };
        // (GET_ENTITY_HEADING answers radians.)
        let r = f32::from_bits(call(image + GET_HEADING, &[h[0], h[1]])[0] as u32);
        let (dx, dy) = (pos[0] - at[0], pos[1] - at[1]);
        // Heading r turns local +y to (-sin r, cos r) and local +x to (cos r, sin r).
        let (lx, ly) = (dx * r.cos() + dy * r.sin(), -dx * r.sin() + dy * r.cos());
        lx > lo[0] - 1.0 && lx < hi[0] + 1.0 && ly > lo[1] - 1.0 && ly < hi[1] + 1.0 && pos[2] < at[2] + hi[2] + 3.0
    }
}

/// The fee of a tier's row (the catalogue's price for it; none for the
/// summary and the dismiss rows).
pub(crate) fn fee_of(key: u32) -> Option<u32> {
    tier_of_key(key).map(|t| TIERS[t].fee())
}

pub(crate) fn rows() -> Vec<menu::Entry> {
    let mut v = vec![menu::Entry { key: SUMMARY, name: "  Bodyguards: wait or follow".to_owned() }];
    for (t, tier) in TIERS.iter().enumerate() {
        v.push(menu::Entry { key: tier_key(t), name: format!("  Hire {} {}", tier.one, crate::shopconfig::short_money(tier.fee())) });
    }
    for slot in 0..CAP {
        v.push(menu::Entry { key: dismiss_key(slot), name: format!("  {}", larp_i18n::tr_args("Dismiss guard {0}", &[&(slot + 1).to_string()])) });
    }
    v
}

/// The phone's description of row `key`: the page it is a button of (a
/// dismiss row: the summary), its name, its text.
pub(crate) fn detail(key: u32) -> Option<(Option<u32>, String, String)> {
    if key == SUMMARY {
        return Some((None, "Your bodyguards".to_owned(), "Your people on the payroll. Tell them to wait here or to follow you, or dismiss one. Their wages are taken from your money at midnight, game time.".to_owned()));
    }
    if let Some(t) = tier_of_key(key) {
        return Some((None, TIERS[t].name.to_owned(), TIERS[t].about.to_owned()));
    }
    let slot = slot_of_key(key)?;
    Some((Some(SUMMARY), format!("Guard {}", slot + 1), String::new()))
}

// ---------------------------------------------------------------------------
// Pure rules (unit-tested).

/// The days of wages owed at day `today` when they are paid to `paid`: none
/// when the clock is behind (an older save), at most MOST_DAYS.
fn days_owed(paid: i64, today: i64) -> i64 {
    (today - paid).clamp(0, MOST_DAYS)
}

/// One day's wages of the guards hired.
fn daily(hired: &[Option<usize>; CAP]) -> u32 {
    hired.iter().flatten().map(|&t| TIERS[t].wage()).sum()
}

/// Who leaves when the wages cannot be paid: the highest wage, the last
/// hired slot of those.
fn leaver(hired: &[Option<usize>; CAP]) -> Option<usize> {
    (0..CAP).filter(|&i| hired[i].is_some()).max_by_key(|&i| (hired[i].map_or(0, |t| TIERS[t].wage()), i))
}

/// The first free slot.
fn free_slot(hired: &[Option<usize>; CAP]) -> Option<usize> {
    (0..CAP).find(|&i| hired[i].is_none())
}

/// The day number of in-game second `epoch` (midnight starts a day).
fn day_of(epoch: i64) -> i64 {
    epoch.div_euclid(86_400)
}

// ---------------------------------------------------------------------------
// State.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Here {
    /// Not in the world.
    No,
    /// Asked of the title; the task polled.
    Making,
    /// In the world.
    Yes,
}

const REGROUP_MS: u32 = 3_000;

/// A group member can walk away in response to an ambient event without
/// leaving the group. Give normal group pathfinding time to catch up first.
#[derive(Clone, Copy)]
struct Regroup {
    sample: Option<(u64, f32)>,
    retry_at: u64,
}

impl Regroup {
    const NEW: Self = Self { sample: None, retry_at: 0 };

    fn due(&mut self, now: u64, distance: f32, free_on_foot: impl FnOnce() -> bool) -> bool {
        if now < self.retry_at || !(8.0..=60.0).contains(&distance) || !free_on_foot() {
            self.sample = None;
            return false;
        }
        let (since, previous) = *self.sample.get_or_insert((now, distance));
        if now.saturating_sub(since) < 1_000 {
            return false;
        }
        // A guard already closing the gap should keep his current path.
        if previous - distance >= 0.75 {
            self.sample = Some((now, distance));
            return false;
        }
        self.sample = None;
        self.retry_at = now + u64::from(REGROUP_MS) + 2_000;
        true
    }
}

/// A guard's body in the world (the maker's side).
#[derive(Clone, Copy)]
struct Body {
    here: Here,
    ped: [u64; 2],
    task: usize,
    holder: [u64; 4],
    /// Rooms ms of the request, then of the making.
    since: u64,
    thread: u32,
    tier: usize,
    /// No new request before this (rooms ms).
    retry_at: u64,
    fails: u32,
    /// The weapon check: when, how many loadouts tried.
    arm_at: u64,
    armed_tries: usize,
    /// In the player's group (last check), group checks failed in a row,
    /// the fallback follow task given.
    member: bool,
    joins_failed: u32,
    follow_task: bool,
    group_check_at: u64,
    regroup: Regroup,
    /// The player's car: since when he is in it without this guard; when the
    /// next enter task may be given; the seat asked for.
    car_since: Option<u64>,
    enter_at: u64,
    seat: Option<i32>,
    leave_at: u64,
    /// Left behind on foot since.
    far_since: Option<u64>,
    /// Wait mode: where he waits; whether he was told to.
    wait_at: Option<[f32; 3]>,
    told_wait: bool,
    /// A frame of him once he is ready (LARP_GUARDS_SHOTS).
    shot_at: u64,
}

impl Body {
    const fn none() -> Body {
        Body {
            here: Here::No,
            ped: [0; 2],
            task: 0,
            holder: [0; 4],
            since: 0,
            thread: 0,
            tier: 0,
            retry_at: 0,
            fails: 0,
            arm_at: 0,
            armed_tries: 0,
            member: false,
            joins_failed: 0,
            follow_task: false,
            group_check_at: 0,
            regroup: Regroup::NEW,
            car_since: None,
            enter_at: 0,
            seat: None,
            leave_at: 0,
            far_since: None,
            wait_at: None,
            told_wait: false,
            shot_at: 0,
        }
    }
}

/// What the phone asked for, done on the hook's next tick.
#[derive(Clone, Copy, Debug)]
enum Asked {
    Hire(usize),
}

/// A money request out: its ticket and what it is for.
#[derive(Clone, Copy, Debug)]
enum Job {
    Hire { tier: usize, fee: u32 },
    Wages { amount: u32, days: i64 },
}

/// The fight test's person.
struct Hostile {
    task: usize,
    holder: [u64; 4],
    since: u64,
    ped: [u64; 2],
    until: u64,
    thread: u32,
}

#[path = "shopguardspair.rs"]
mod pair;

struct State {
    pair: Option<pair::Drill>,
    /// The tier of the guard in each slot (saved).
    hired: [Option<usize>; CAP],
    /// The day their wages are paid to (saved; 0 not known yet).
    paid_day: i64,
    /// Wait here (true) or follow (saved).
    wait: bool,
    asked: Option<Asked>,
    job: Option<(u64, Job)>,
    /// The next wage request not before this (hook ms).
    wage_retry: u64,
    /// The hook's next step (100 ms apart; 5 ms while a request is out).
    hook_at: u64,
    /// The line shown to the player, until.
    notice: Option<(String, Instant)>,
    /// Lines waiting their turn.
    notices: Vec<String>,
    bodies: [Body; CAP],
    /// A load was applied: the bodies are made anew.
    reload: bool,
    /// The player's group, as last read.
    group: [u64; 2],
    groups_ranged: Vec<[u64; 2]>,
    /// Mission or cutscene: guards kept away until (rooms ms), and why.
    away_until: u64,
    away_why: &'static str,
    /// The guards are kept away now (for the phone's lines).
    away: bool,
    /// LARP_GUARDS_AWAY=0: no mission check (a test).
    away_check: bool,
    assist_at: u64,
    step_at: u64,
    log_every: u64,
    log_at: u64,
    shots: bool,
    /// Test switches: (what, moment, done).
    hires: Vec<(usize, u64, bool)>,
    dos: Vec<(String, u64, bool)>,
    kills: Vec<(usize, u64, bool)>,
    hostiles: Vec<(String, u64, bool)>,
    looks: Vec<(usize, u64, bool)>,
    /// The camera test under way: slot, frame at, camera off at.
    look: Option<(usize, u64, u64)>,
    hostile: Option<Hostile>,
    recipe: Vec<String>,
    models: [Option<(String, u64)>; 3],
    /// Models checked (tier -> the one the title has).
    chosen: [Option<(String, u64)>; 3],
    guard_refusing: bool,
    started: Instant,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

pub(super) fn is_mod_actor(ped: [u64; 2]) -> bool {
    super::staff::protected_by(&STATE, |state| {
        state.as_ref().is_some_and(|s| s.bodies.iter().any(|b| b.ped == ped))
    })
}

/// LARP_GUARDS_LOADOUTS: a test's own loadouts by tier (empty: the tier's).
static LOADOUTS: Mutex<[Vec<u32>; 3]> = Mutex::new([Vec::new(), Vec::new(), Vec::new()]);

/// The loadouts tried for tier `t`: a test's, else the tier's own.
fn loadouts_of(t: usize) -> Vec<u32> {
    let own = LOADOUTS.lock().unwrap_or_else(|e| e.into_inner())[t].clone();
    if own.is_empty() { TIERS[t].loadouts.to_vec() } else { own }
}

fn switch(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.trim().is_empty())
}

/// `<what>@<moment>|...` test lists.
fn timed(name: &str) -> Vec<(String, u64, bool)> {
    switch(name).map_or_else(Vec::new, |v| {
        v.split('|')
            .filter_map(|t| {
                let (what, at) = t.trim().rsplit_once('@')?;
                Some((what.trim().to_owned(), crate::shopgoto::moment(at)?, false))
            })
            .collect()
    })
}

fn slot_list(name: &str) -> Vec<(usize, u64, bool)> {
    timed(name).into_iter().filter_map(|(w, t, d)| Some((w.parse::<usize>().ok().filter(|n| (1..=3).contains(n))? - 1, t, d))).collect()
}

impl State {
    fn new() -> State {
        let mut models: [Option<(String, u64)>; 3] = [None, None, None];
        if let Some(v) = switch("LARP_GUARDS_LOADOUTS") {
            let mut l = LOADOUTS.lock().unwrap_or_else(|e| e.into_inner());
            for part in v.split('|') {
                if let Some((t, list)) = part.split_once(':') {
                    if let Some(t) = t.trim().parse::<usize>().ok().filter(|t| (1..=3).contains(t)) {
                        l[t - 1] = list.split(',').filter_map(|h| u32::from_str_radix(h.trim().trim_start_matches("0x"), 16).ok()).collect();
                    }
                }
            }
        }
        if let Some(v) = switch("LARP_GUARDS_MODELS") {
            for part in v.split(',') {
                if let Some((t, m)) = part.split_once(':') {
                    if let Some(t) = t.trim().parse::<usize>().ok().filter(|t| (1..=3).contains(t)) {
                        let m = m.trim().to_ascii_lowercase();
                        models[t - 1] = Some((m.clone(), mm3(&m)));
                    }
                }
            }
        }
        // Pair consumes the one fixture order. Never leak it through
        // to the single-actor serial queue, even on a rejected drill.
        let pair = (switch("LARP_GUARDS_MED_PAIR").as_deref() == Some("1"))
            .then(pair::Drill::default);
        let s = State {
            hired: [None; CAP],
            paid_day: 0,
            wait: false,
            asked: None,
            job: None,
            wage_retry: 0,
            hook_at: 0,
            notice: None,
            notices: Vec::new(),
            bodies: [Body::none(); CAP],
            reload: false,
            group: [0; 2],
            groups_ranged: Vec::new(),
            away_until: 0,
            away_why: "",
            away: false,
            away_check: switch("LARP_GUARDS_AWAY").as_deref() != Some("0"),
            assist_at: 0,
            step_at: 0,
            log_every: switch("LARP_GUARDS_LOG").and_then(|v| v.parse::<u64>().ok()).unwrap_or(0) * 1000,
            log_at: 0,
            shots: switch("LARP_GUARDS_SHOTS").as_deref() == Some("1"),
            hires: slot_list("LARP_GUARDS_HIRE"),
            dos: timed("LARP_GUARDS_DO"),
            kills: slot_list("LARP_GUARDS_KILL"),
            hostiles: if pair.is_some() { Vec::new() } else { timed("LARP_GUARDS_HOSTILE") },
            pair,
            looks: slot_list("LARP_GUARDS_LOOK"),
            look: None,
            hostile: None,
            recipe: switch("LARP_GUARDS_RECIPE").map_or_else(Vec::new, |v| v.split(',').map(|w| w.trim().to_owned()).collect()),
            models,
            chosen: [None, None, None],
            guard_refusing: false,
            started: Instant::now(),
        };
        tracing::info!(
            "guards: {}, at most {CAP}; tiers {}; test hires {:?}, actions {:?}, kills {:?}, hostiles {:?}, looks {:?}, log every {} s, recipe {:?}, models {:?}",
            if enabled() { "on" } else { "off (LARP_GUARDS=0)" },
            TIERS.iter().map(|t| format!("{} {} + {} a day", t.name, money(i64::from(t.fee())), money(i64::from(t.wage())))).collect::<Vec<_>>().join(", "),
            s.hires,
            s.dos,
            s.kills,
            s.hostiles,
            s.looks,
            s.log_every / 1000,
            s.recipe,
            s.models
        );
        s
    }

    fn ms(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }

    fn has(&self, word: &str) -> bool {
        self.recipe.iter().any(|w| w == word)
    }

    fn say(&mut self, line: String) {
        tracing::info!("guards: line: {line}");
        menu::status(line.clone());
        self.notices.push(line);
    }

    fn count(&self) -> usize {
        self.hired.iter().flatten().count()
    }
}

fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(State::new))
}

// ---------------------------------------------------------------------------
// The phone's side.

// A hire still goes on the payroll while the guard waits elsewhere.
fn hire_delay(away: bool, place: u8) -> Option<&'static str> {
    match (away, place) {
        (true, _) => Some("Guards return after the mission."),
        (_, 2 | 3) => Some("Guards wait ashore."),
        (_, 1 | 4) => Some("Guards wait outside."),
        _ => None,
    }
}

fn hire_status(away: bool, title: &str, price: &str) -> String {
    let delay = hire_delay(away, OFF_PLACE.load(std::sync::atomic::Ordering::Relaxed));
    format!("Hired a {title} for {price}. {}", delay.unwrap_or("He comes to you now."))
}

/// The rows' live state and the keys to hide (dismiss rows of empty slots).
pub(crate) fn live() -> (Vec<(u32, menu::Live)>, Vec<u32>) {
    let Ok(mut g) = STATE.try_lock() else { return (Vec::new(), Vec::new()) };
    let s = g.get_or_insert_with(State::new);
    let ready = crate::modsave::ready();
    let n = s.count();
    let mut live = Vec::new();
    let mut hidden = Vec::new();
    // The summary.
    let mut lines = vec![if n == 0 { "You have no bodyguards. Hire one from this list.".to_owned() } else { // ("On the payroll": the owner's word for the count, 2026-12-13.)
        format!("On the payroll: {n} of {CAP}.") }];
    for i in 0..CAP {
        if let Some(t) = s.hired[i] {
            let where_ = match s.bodies[i].here {
                Here::Yes if s.wait => "waiting where you left him",
                Here::Yes => "with you",
                Here::Making => "on his way",
                Here::No if s.away => "off duty until the mission ends",
                Here::No if OFF_PLACE.load(std::sync::atomic::Ordering::Relaxed) == 1 => "waiting outside",
                Here::No if matches!(OFF_PLACE.load(std::sync::atomic::Ordering::Relaxed), 2 | 3) => "waiting ashore",
                Here::No if OFF_PLACE.load(std::sync::atomic::Ordering::Relaxed) == 4 => "waiting outside",
                Here::No => "on his way",
            };
            lines.push(format!("Guard {}: {}, {}.", i + 1, TIERS[t].one, where_));
        }
    }
    if n > 0 {
        // (The text above says when: midnight once, run 1092.)
        lines.push(format!("Wages: {} a day.", money(i64::from(daily(&s.hired)))));
    }
    let summary = if n == 0 || !ready {
        menu::Live { lines, disabled: true, price: Some(format!("{n} of {CAP}")), ..Default::default() }
    } else {
        menu::Live { lines, button: Some(if s.wait { "Follow me".into() } else { "Wait here".into() }), price: Some("No charge".into()), ..Default::default() }
    };
    live.push((SUMMARY, summary));
    for (t, tier) in TIERS.iter().enumerate() {
        let have = s.hired.iter().flatten().filter(|&&x| x == t).count();
        let mut lines = vec![format!("Weapon: {}.", tier.weapon), format!("Wage: {} a day, at midnight.", money(i64::from(tier.wage()))), format!("Hired: {have}."), format!("On the payroll: {n} of {CAP}.")];
        if let Some(delay) = hire_delay(s.away, OFF_PLACE.load(std::sync::atomic::Ordering::Relaxed)) {
            lines.push(delay.into());
        }
        let button = format!("Hire a {}", tier.one);
        // (The fee in every state: without one the page's chip fell back to
        // the catalogue's lent price, the Sultan's $5,400, run 730.)
        let fee = Some(money(i64::from(tier.fee())));
        let l = if !ready {
            menu::Live { lines, button: Some(button), price: fee, tag: Some("Loading".into()), disabled: true, ..Default::default() }
        } else if n >= CAP {
            menu::Live { lines, button: Some(button), price: fee, tag: Some(format!("{CAP} of {CAP} hired")), disabled: true, ..Default::default() }
        } else {
            menu::Live { lines, button: Some(button), price: Some(money(i64::from(tier.fee()))), ..Default::default() }
        };
        live.push((tier_key(t), l));
    }
    for i in 0..CAP {
        match s.hired[i] {
            Some(t) if ready => live.push((dismiss_key(i), menu::Live { button: Some(larp_i18n::tr_args("Dismiss guard {0}", &[&(i + 1).to_string()])), price: Some(TIERS[t].name.into()), ..Default::default() })),
            _ => hidden.push(dismiss_key(i)),
        }
    }
    (live, hidden)
}

/// The shop's menu asked for row `key` (the phone or the panel).
pub(crate) fn ask(key: u32) {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let s = g.get_or_insert_with(State::new);
    if !crate::modsave::ready() {
        menu::status("Nothing done. Wait until the game has loaded.");
        return;
    }
    if key == SUMMARY {
        if s.count() == 0 {
            menu::status("You have no bodyguards. Hire one in PandaMart.");
            return;
        }
        s.wait = !s.wait;
        for b in s.bodies.iter_mut() {
            b.told_wait = false;
        }
        let line = if s.wait { "Your bodyguards wait here." } else { "Your bodyguards follow you." };
        tracing::info!("guards: mode {}", if s.wait { "wait" } else { "follow" });
        s.say(line.to_owned());
        return;
    }
    if let Some(slot) = slot_of_key(key) {
        let Some(t) = s.hired[slot] else {
            menu::status_args("Guard {0} is not hired.", &[&(slot + 1).to_string()]);
            return;
        };
        s.hired[slot] = None;
        tracing::info!("guards: guard {} ({}) dismissed", slot + 1, TIERS[t].name);
        s.say(format!("Dismissed guard {}, your {}.", slot + 1, TIERS[t].one));
        return;
    }
    let Some(t) = tier_of_key(key) else { return };
    let tier = &TIERS[t];
    if s.count() >= CAP {
        menu::status_args("Not hired. You have {0} bodyguards, the most you can have.", &[&CAP]);
        return;
    }
    if s.asked.is_some() || s.job.is_some() {
        menu::status("Not hired. Another payment is in progress. Try again in a moment.");
        return;
    }
    s.asked = Some(Asked::Hire(t));
    menu::status_args("Hiring a {0} for {1}.", &[&tier.one, &money(i64::from(tier.fee()))]);
}

/// The state's lines for the save being written: one per guard,
/// `g <slot> <tier>`, and `g paid <day> <wait 0/1>`; none with no guard.
pub(crate) fn save_lines() -> Vec<String> {
    let g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(s) = g.as_ref() else { return Vec::new() };
    lines_of(&s.hired, s.paid_day, s.wait)
}

fn lines_of(hired: &[Option<usize>; CAP], paid_day: i64, wait: bool) -> Vec<String> {
    let mut v: Vec<String> = (0..CAP).filter_map(|i| hired[i].map(|t| format!("g {} {} # {}", i + 1, t + 1, TIERS[t].name))).collect();
    if !v.is_empty() {
        v.push(format!("g paid {paid_day} {}", u8::from(wait)));
    }
    v
}

/// What `lines` (a save's state) say: the guards, the day paid to, wait.
fn parse_lines(lines: &[String]) -> ([Option<usize>; CAP], i64, bool) {
    let mut hired = [None; CAP];
    let (mut paid, mut wait) = (0, false);
    for w in crate::modsave::tagged(lines, "g") {
        match w.first().copied() {
            Some("paid") => {
                paid = w.get(1).and_then(|d| d.parse().ok()).unwrap_or(0);
                wait = w.get(2).is_some_and(|x| *x == "1");
            }
            Some(slot) => {
                let slot = slot.parse::<usize>().ok().filter(|n| (1..=CAP).contains(n));
                let tier = w.get(1).and_then(|t| t.parse::<usize>().ok()).filter(|n| (1..=TIERS.len()).contains(n));
                if let (Some(slot), Some(tier)) = (slot, tier) {
                    hired[slot - 1] = Some(tier - 1);
                }
            }
            None => {}
        }
    }
    (hired, paid, wait)
}

/// The state of the save loaded: its guards (made anew near the player).
pub(crate) fn restore(lines: &[String]) {
    let (hired, paid, wait) = parse_lines(lines);
    with_state(|s| {
        s.hired = hired;
        s.paid_day = paid;
        s.wait = wait;
        s.asked = None;
        s.job = None;
        s.reload = true;
        tracing::info!("guards: state restored: {:?}, wages paid to day {paid}, {}", hired.iter().map(|h| h.map(|t| TIERS[t].name)).collect::<Vec<_>>(), if wait { "wait" } else { "follow" });
    });
}

// ---------------------------------------------------------------------------
// The hook's side: money, the line, test asks.

/// On every call of the shop's hook (a script thread, inside a native call).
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
    // The line: one at a time, 6 s each (the title's objective line).
    if s.notice.as_ref().is_some_and(|n| n.1.elapsed() >= Duration::from_secs(6)) {
        s.notice = None;
    }
    if s.notice.is_none() && !s.notices.is_empty() {
        s.notice = Some((s.notices.remove(0), Instant::now()));
    }
    crate::shopprompt::offer(Source::Guards, s.notice.as_ref().map(|n| (0.0, n.0.clone())));
    if !crate::modsave::ready() || menu::world_ms().is_none() {
        return;
    }
    // Test asks, through the menu as the phone would.
    if let Some(n) = s.hires.iter().position(|h| !h.2 && crate::shopgoto::due(h.1, now)) {
        s.hires[n].2 = true;
        tracing::info!("guards: LARP_GUARDS_HIRE asks for a {}", TIERS[s.hires[n].0].one);
        menu::ask(tier_key(s.hires[n].0));
    }
    if let Some(n) = s.dos.iter().position(|d| !d.2 && crate::shopgoto::due(d.1, now)) {
        s.dos[n].2 = true;
        let what = s.dos[n].0.clone();
        let key = match what.as_str() {
            "wait" | "follow" => Some(SUMMARY).filter(|_| (what == "wait") != s.wait),
            d => d.strip_prefix("dismiss").and_then(|n| n.parse::<usize>().ok()).filter(|n| (1..=CAP).contains(n)).map(|n| dismiss_key(n - 1)),
        };
        tracing::info!("guards: LARP_GUARDS_DO {what}: {key:x?}");
        if let Some(k) = key {
            menu::ask(k);
        }
    }
    // SAFETY: on the hook's script thread inside a native call.
    unsafe { money_step(image, original, s, now) };
}

/// Starts an asked hire or the day's wages, and settles a request that ended.
///
/// # Safety
/// As `call`, on the hook's script thread.
unsafe fn money_step(image: usize, original: usize, s: &mut State, now: u64) {
    // SAFETY: by contract, throughout.
    unsafe {
        if let Some((ticket, job)) = s.job {
            let Some(o) = crate::shopmoney::take(ticket) else { return };
            s.job = None;
            match job {
                Job::Hire { tier, fee } => {
                    let t = &TIERS[tier];
                    if o.charged() {
                        match free_slot(&s.hired) {
                            Some(i) => {
                                if s.count() == 0 {
                                    s.paid_day = day_of(crate::shopclock::epoch(image));
                                }
                                s.hired[i] = Some(tier);
                                tracing::info!("guards: hired a {} as guard {} for {}: cash {} -> {}", t.one, i + 1, money(i64::from(fee)), money(o.before), money(o.after));
                                s.say(hire_status(s.away, t.one, &money(i64::from(fee))));
                            }
                            None => {
                                // (Full meanwhile: the check was at the ask.)
                                tracing::warn!("guards: a {} was paid for but every slot is taken", t.one);
                                s.say(format!("Not hired. You have {CAP} bodyguards, the most you can have."));
                            }
                        }
                    } else {
                        tracing::warn!("guards: a {} not hired: {o:?}", t.one);
                        menu::status_args("Not hired: {0}. Nothing was taken.", &[&o.why()]);
                    }
                }
                Job::Wages { amount, days } => {
                    if o.charged() {
                        s.paid_day += days;
                        tracing::info!("guards: wages of {} for {days} day(s) paid: cash {} -> {}; paid to day {}", money(i64::from(amount)), money(o.before), money(o.after), s.paid_day);
                        s.say(format!("Paid {} in bodyguard wages.", money(i64::from(amount))));
                    } else if o.insufficient_funds() {
                        unpaid(s);
                    } else {
                        tracing::warn!("guards: wages of {} not paid: {o:?}; asked again in 10 s", money(i64::from(amount)));
                        s.wage_retry = now + 10_000;
                    }
                }
            }
            return;
        }
        let me = call(original, &[]);
        if me[0] == 0 && me[1] == 0 {
            return;
        }
        let inventory = call(image + INVENTORY_ID_FROM_PED, &[me[0], me[1]])[0] as u32;
        if let Some(Asked::Hire(t)) = s.asked.take() {
            let tier = &TIERS[t];
            if free_slot(&s.hired).is_none() {
                menu::status_args("Not hired. You have {0} bodyguards, the most you can have.", &[&CAP]);
                return;
            }
            if menu::free() {
                let i = free_slot(&s.hired).unwrap_or(0);
                if s.count() == 0 {
                    s.paid_day = day_of(crate::shopclock::epoch(image));
                }
                s.hired[i] = Some(t);
                s.say(hire_status(s.away, tier.one, "free"));
                return;
            }
            match crate::shopmoney::start(image, inventory, Ask::Charge(tier.fee()), "a bodyguard") {
                Ok(ticket) => s.job = Some((ticket, Job::Hire { tier: t, fee: tier.fee() })),
                Err(why) => menu::status_args("Not hired. {0}", &[&why]),
            }
            return;
        }
        // The wages, at the first tick of a new in-game day.
        let epoch = crate::shopclock::epoch(image);
        if epoch <= 0 || s.count() == 0 {
            return;
        }
        let today = day_of(epoch);
        if s.paid_day == 0 || s.paid_day > today {
            // Not known yet, or a save older than the state: from today.
            if s.paid_day > today {
                tracing::info!("guards: the clock (day {today}) is behind the wages' day {}; counted from today", s.paid_day);
            }
            s.paid_day = today;
            return;
        }
        let days = days_owed(s.paid_day, today);
        if days == 0 || now < s.wage_retry || !crate::shopmoney::idle() {
            return;
        }
        if today - s.paid_day > MOST_DAYS {
            tracing::info!("guards: {} days since the wages were paid; {MOST_DAYS} are taken", today - s.paid_day);
            s.paid_day = today - MOST_DAYS;
        }
        let amount = daily(&s.hired) * days as u32;
        if amount == 0 {
            // (Wages of $0 in pandamart.ini: nothing to take.)
            s.paid_day = today;
            return;
        }
        match crate::shopmoney::start(image, inventory, Ask::Charge(amount), "bodyguard wages") {
            Ok(ticket) => {
                tracing::info!("guards: day {today}: wages of {} for {days} day(s) asked", money(i64::from(amount)));
                s.job = Some((ticket, Job::Wages { amount, days }));
            }
            Err(why) if why.starts_with("Not enough money") => unpaid(s),
            Err(why) => {
                tracing::info!("guards: wages not asked yet: {why}");
                s.wage_retry = now + 5000;
            }
        }
    }
}

/// The wages cannot be paid: the guard with the highest wage leaves (the
/// rest is asked again on the next tick).
fn unpaid(s: &mut State) {
    let Some(i) = leaver(&s.hired) else { return };
    let t = s.hired[i].map_or(0, |t| t);
    s.hired[i] = None;
    tracing::info!("guards: wages short: guard {} ({}) leaves", i + 1, TIERS[t].name);
    s.say(format!("Your {} left. You could not pay the {} wage.", TIERS[t].one, money(i64::from(TIERS[t].wage()))));
}

// ---------------------------------------------------------------------------
// The maker's side: the bodies.

fn f(v: f32) -> u64 {
    u64::from(v.to_bits())
}

fn yes(r: [u64; 4]) -> bool {
    r[0] & 0xff != 0
}

/// Asks the capture for a frame named `gd-<name>`.
fn shot(name: &str) {
    if let Some(dir) = switch("LARP_CAPTURE") {
        let dir = std::path::PathBuf::from(dir);
        let tmp = dir.join("now.tmp");
        if std::fs::write(&tmp, format!("gd-{name}")).is_ok() {
            let _ = std::fs::rename(&tmp, dir.join("now"));
        }
        tracing::info!("guards: frame gd-{name} asked for");
    }
}

/// # Safety
/// As `call`.
unsafe fn exists(image: usize, e: [u64; 2]) -> bool {
    // SAFETY: by contract.
    e != [0; 2] && yes(unsafe { call(image + DOES_EXIST, &[e[0], e[1]]) })
}

/// # Safety
/// As `call`.
unsafe fn coords(image: usize, e: [u64; 2]) -> [f32; 3] {
    // SAFETY: by contract.
    unplace(&unsafe { call(image + GET_COORDS, &[e[0], e[1], 1]) })
}

/// The vehicle the ped is in, if any.
///
/// # Safety
/// As `call`.
unsafe fn vehicle_of(image: usize, ped: [u64; 2]) -> Option<[u64; 2]> {
    // SAFETY: by contract.
    unsafe {
        if !yes(call(image + IN_ANY_VEHICLE, &[ped[0], ped[1], 0, 0, 0])) {
            return None;
        }
        let v = call(image + VEHICLE_USING, &[ped[0], ped[1], 0]);
        Some([v[0], v[1]]).filter(|v| *v != [0; 2])
    }
}

/// Deleted at once (the calling script takes him first).
///
/// # Safety
/// As `call`, on the maker thread.
unsafe fn delete(image: usize, ped: [u64; 2]) {
    // SAFETY: by contract; the native writes 16 bytes at the handle's address.
    unsafe {
        call(image + MISSION_ENTITY, &[ped[0], ped[1], 1, 1]);
        let mut h = ped;
        call(image + DELETE_PED, &[h.as_mut_ptr() as u64]);
    }
}

/// Handed to the game, which removes him when he is out of sight.
///
/// # Safety
/// As `call`.
pub(super) unsafe fn let_go(image: usize, ped: [u64; 2]) {
    // SAFETY: by contract; the native writes 16 bytes at the handle's address.
    unsafe {
        let mut h = ped;
        call(image + NO_LONGER_NEEDED, &[h.as_mut_ptr() as u64]);
    }
}

/// Returning a former employee to ambient AI can restore a hostile
/// faction right beside the player. Keep him friendly until removal.
///
/// # Safety
/// Call on the maker thread, for a live guard created by this slot.
unsafe fn retire(image: usize, me: [u64; 2], ped: [u64; 2], link: bool) -> bool {
    unsafe {
        call(image + REMOVE_FROM_GROUP, &ped);
        if link {
            call(image + FOLLOWER_UNLINK, &[me[0], me[1], ped[0], ped[1], 1, 1]);
        }
        delete(image, ped);
        !exists(image, ped)
    }
}

/// The model for tier `t`: the switch's, else the first of the tier's list
/// the title has as a ped (checked once).
///
/// # Safety
/// As `call`.
unsafe fn model_of(image: usize, s: &mut State, t: usize) -> Option<u64> {
    if let Some((_, key)) = &s.models[t] {
        return Some(*key);
    }
    if let Some((_, key)) = &s.chosen[t] {
        return Some(*key);
    }
    for name in TIERS[t].models {
        let key = mm3(name);
        // SAFETY: by contract.
        let (have, ped) = unsafe { (yes(call(image + IS_MODEL_IN_CDIMAGE, &[key])), yes(call(image + IS_MODEL_A_PED, &[key]))) };
        tracing::info!("guards: model {name} ({key:#018x}) for the {}: in the image {have}, a ped {ped}", TIERS[t].one);
        if have && ped {
            s.chosen[t] = Some(((*name).to_owned(), key));
            return Some(key);
        }
    }
    tracing::warn!("guards: no model of the {} list is in the title", TIERS[t].one);
    None
}

/// A place for a guard to appear near the player: behind him (slot to the
/// side), else in front, left or right; clear of walls by a ray at chest
/// height from him.
///
/// # Safety
/// As `call`.
/// An entity's heading in degrees (0 north, 90 west). GET_ENTITY_HEADING
/// answers radians in this title (shoprooms.rs: the ib markers read 1.6, 3.9,
/// 5.2; run 740: staff asked 270 read 4.71); read as degrees before, every
/// guard's place and heading were taken as if he faced north.
///
/// # Safety
/// As `call`.
unsafe fn heading_deg(image: usize, e: [u64; 2]) -> f32 {
    // SAFETY: by contract.
    unsafe { heading_rad(image, e) }.to_degrees().rem_euclid(360.0)
}

/// On the maker thread, with a verified live vehicle or ped.
pub(super) unsafe fn heading_rad(image: usize, e: [u64; 2]) -> f32 {
    if image + GET_HEADING == 0 { return 0.0; }
    let yaw = f32::from_bits(unsafe { call(image + GET_HEADING, &e) }[0] as u32);
    if yaw.is_finite() { yaw } else { 0.0 }
}

unsafe fn spot_near(image: usize, me: [u64; 2], pos: [f32; 3], slot: usize) -> ([f32; 3], f32) {
    // SAFETY: by contract.
    let h = unsafe { heading_deg(image, me) };
    let a = h.to_radians();
    let (fw, rt) = ([-a.sin(), a.cos()], [a.cos(), a.sin()]);
    let side = slot as f32 - 1.0;
    let tries = [(-2.6, side * 1.3), (2.6, side * 1.3), (side * 0.8, -2.4), (side * 0.8, 2.4)];
    for (ahead, right) in tries {
        let at = [pos[0] + fw[0] * ahead + rt[0] * right, pos[1] + fw[1] * ahead + rt[1] * right, pos[2]];
        // Clear of walls, and with ground under it within 2 m (run 731: on the
        // Dalton jetty the contractor was made beside it, over the water, and
        // died there).
        // SAFETY: by contract.
        let clear = unsafe { ray(image, [pos[0], pos[1], pos[2] + 0.3], [at[0], at[1], at[2] + 0.3], 1) }.is_none();
        // SAFETY: by contract.
        let ground = unsafe { ray(image, [at[0], at[1], at[2] + 1.0], [at[0], at[1], at[2] - 2.0], 1) }.is_some();
        if clear && ground {
            return (at, h);
        }
    }
    // Nowhere clear with ground: right behind him, where he stands.
    ([pos[0] - fw[0] * 0.8, pos[1] - fw[1] * 0.8, pos[2]], h)
}

/// The player's group, made (with him as its leader) if he has none.
///
/// # Safety
/// As `call`.
unsafe fn player_group(image: usize, me: [u64; 2], s: &mut State) -> [u64; 2] {
    // SAFETY: by contract, throughout.
    unsafe {
        let r = call(image + GROUP_OF, &[me[0], me[1]]);
        let mut g = [r[0], r[1]];
        if g == [0; 2] || !yes(call(image + GROUP_EXISTS, &[g[0], g[1]])) {
            let r = call(image + CREATE_GROUP, &[]);
            g = [r[0], r[1]];
            call(image + SET_LEADER, &[me[0], me[1], g[0], g[1], 1]);
            tracing::info!("guards: the player had no group; group {g:x?} made with him as leader");
        }
        if !s.groups_ranged.contains(&g) {
            s.groups_ranged.push(g);
            call(image + SEPARATION, &[g[0], g[1], f(300.0)]);
            call(image + GROUP_FOLLOW, &[g[0], g[1], 1]);
            tracing::info!("guards: the player's group {g:x?}: separation range 300 m, group follow on");
        }
        s.group = g;
        g
    }
}

/// The guard joins the player's group (and, per the recipe, his buddy
/// links); whether the game counts him a member now.
///
/// # Safety
/// As `call`, on the maker thread.
unsafe fn join(image: usize, me: [u64; 2], ped: [u64; 2], s: &mut State) -> bool {
    // SAFETY: by contract, throughout.
    unsafe {
        let g = player_group(image, me, s);
        let p = ped;
        call(image + SET_MEMBER, &[p[0], p[1], g[0], g[1]]);
        call(image + TELEPORT_TO_LEADER, &[p[0], p[1], g[0], g[1], 1]);
        if s.has("link") {
            call(image + FOLLOWER_LINK, &[me[0], me[1], p[0], p[1], 1, 0]);
        }
        if s.has("buddyadd") {
            call(image + BUDDY_ADD, &[me[0], me[1], p[0], p[1]]);
        }
        yes(call(image + IS_MEMBER, &[p[0], p[1], g[0], g[1], 0]))
    }
}

/// A permanent walking fallback for guards outside the group, or a short
/// jog back into formation for a member whose normal follow has stalled.
///
/// # Safety
/// As `call`.
unsafe fn follow_task(image: usize, me: [u64; 2], ped: [u64; 2], slot: usize, regroup: bool) {
    let off = place([slot as f32 - 1.0, -2.5, 0.0]);
    let (speed, timeout, persist) = if regroup { (3.0, REGROUP_MS, 0) } else { (2.0, u32::MAX, 1) };
    // SAFETY: by contract.
    unsafe { call(image + FOLLOW_OFFSET, &[ped[0], ped[1], me[0], me[1], off[0], off[1], f(speed), u64::from(timeout), f(1.5), 0, 0, persist, 0, 1]) };
}

/// Weapons: the tier's loadout `n` (the last one if past the list) given; the
/// best weapon read at once (it reads 0 until the loadout lands: run 700).
/// Nothing is drawn here: a guard's weapon stays stowed until a fight.
///
/// # Safety
/// As `call`.
unsafe fn arm(image: usize, ped: [u64; 2], t: usize, n: usize) -> u32 {
    let list = loadouts_of(t);
    let lo = list[n.min(list.len() - 1)];
    // SAFETY: by contract, throughout.
    unsafe {
        call(image + GIVE_LOADOUT, &[ped[0], ped[1], u64::from(lo), u64::from(LOADOUT_STAGE)]);
        let w = call(image + BEST_WEAPON, &[ped[0], ped[1], 0, 1])[0] as u32;
        tracing::info!("guards: the {} given loadout {lo:08x}: best weapon {w:08x}", TIERS[t].one);
        w
    }
}

/// Give a stationary employee the existing Security detail role without
/// enrolling them in the player's following group or payroll.
///
/// # Safety
/// On the maker thread, for a newly created member of our staff.
pub(super) unsafe fn posted_security(image: usize, ped: [u64; 2]) {
    unsafe { post_tier(image, ped, 1) }
}

/// Use the matching existing staff tier for a stationary or patrolling employee.
/// Called by the maker thread with a validated member of our own staff.
pub(super) unsafe fn post_tier(image: usize, ped: [u64; 2], tier: usize) {
    unsafe {
        make_ally(image, ped);
        arm(image, ped, tier, 0);
    }
}

/// Assign only a newly created employee. Emergency drivers should share
/// the team's allegiance without inheriting its combat task or leaving the cab.
pub(super) unsafe fn make_ally(image: usize, ped: [u64; 2]) {
    unsafe { call(image + SET_REL, &[ped[0], ped[1], u64::from(REL_PLAYER_ALLY)]); }
}

/// What the guard holds, for the log: hash, armed, the weapon's kind.
///
/// # Safety
/// As `call`.
unsafe fn weapon_text(image: usize, ped: [u64; 2]) -> (u32, String) {
    // SAFETY: by contract, throughout.
    unsafe {
        let w = call(image + HELD_WEAPON, &[ped[0], ped[1]])[0] as u32;
        let armed = yes(call(image + IS_ARMED, &[ped[0], ped[1], 6]));
        let kind = if w == 0 {
            "none"
        } else if yes(call(image + IS_PISTOL, &[u64::from(w)])) {
            "pistol"
        } else if yes(call(image + IS_RIFLE, &[u64::from(w)])) {
            "rifle"
        } else if yes(call(image + IS_SHOTGUN, &[u64::from(w)])) {
            "shotgun"
        } else {
            "other (an SMG has no check of its own)"
        };
        (w, format!("held {w:08x} ({kind}), armed {armed}"))
    }
}

/// A made guard's set-up: relationship, combat, wanted level, buddy tags,
/// health, armour, weapons, then follow or wait.
///
/// # Safety
/// As `call`, on the maker thread.
unsafe fn configure(image: usize, me: [u64; 2], s: &mut State, i: usize, now: u64) {
    let b = s.bodies[i];
    let (p, t) = (b.ped, b.tier);
    let tier = &TIERS[t];
    // SAFETY: by contract, throughout.
    unsafe {
        call(image + MISSION_ENTITY, &[p[0], p[1], 1, 1]);
        call(image + SET_REL, &[p[0], p[1], u64::from(REL_PLAYER_ALLY)]);
        call(image + BLOCK_EVENTS, &[p[0], p[1], 0]);
        call(image + FLEE_ATTRIBUTES, &[p[0], p[1], 0, 0]);
        for (a, on) in [(CA_ALWAYS_FIGHT, 1), (CA_DISABLE_FLEE, 1), (CA_ALWAYS_FLEE, 0), (CA_USE_COVER, 1), (CA_LEAVE_VEHICLES, 1), (CA_EQUIP_BEST, 1), (CA_DRIVEBYS, 1)] {
            call(image + COMBAT_ATTR, &[p[0], p[1], a, on]);
        }
        call(image + COMBAT_ABILITY, &[p[0], p[1], tier.ability]);
        call(image + ACCURACY, &[p[0], p[1], tier.accuracy]);
        call(image + CONFIG_FLAG, &[p[0], p[1], PCF_NO_WANTED, 1]);
        call(image + CONFIG_FLAG, &[p[0], p[1], PCF_NEVER_LEAVES_GROUP, 1]);
        if switch("LARP_GUARDS_WITNESS").as_deref() != Some("0") {
            call(image + SUPPRESS_WITNESSES, &[p[0], p[1], 1]);
            call(image + SUPPRESS_REPORTS, &[p[0], p[1], 1]);
        }
        if switch("LARP_GUARDS_CRIMES").as_deref() != Some("0") {
            call(image + ALL_IGNORE_CRIMES, &[p[0], p[1], 1]);
            call(image + CONFIG_FLAG, &[p[0], p[1], PCF_CANT_WITNESS_CRIMES, 1]);
        }
        if !s.has("nobuddy") {
            call(image + BEHAVIOR_TAG, &[p[0], p[1], u64::from(TAG_ON_MISSION)]);
            call(image + BUDDY_MODE, &[p[0], p[1], 1]);
        }
        if !s.has("noarmed") {
            call(image + BEHAVIOR_TAG, &[p[0], p[1], u64::from(TAG_FORCE_ARMED)]);
        }
        let base = call(image + GET_MAX_HEALTH, &[p[0], p[1], 0])[0] as i32;
        let most = ((base.max(100) as f32) * tier.health).round() as i32;
        call(image + SET_MAX_HEALTH, &[p[0], p[1], most as u64]);
        call(image + SET_HEALTH, &[p[0], p[1], most as u64, 0, 0, 0, 0]);
        let health = call(image + GET_HEALTH, &[p[0], p[1]])[0] as i32;
        let mut armour = Vec::new();
        for zone in 0..6u64 {
            let before = f32::from_bits(call(image + ARMOUR_GET, &[p[0], p[1], zone])[0] as u32);
            let answer = if tier.armour > 0.0 { Some(call(image + ARMOUR_SET, &[p[0], p[1], f(tier.armour), zone, 0])[0]) } else { None };
            let after = f32::from_bits(call(image + ARMOUR_GET, &[p[0], p[1], zone])[0] as u32);
            armour.push(match answer {
                Some(r) => format!("{before:.0}->{after:.0} (set answered {r:#x})"),
                None => format!("{before:.0}->{after:.0}"),
            });
        }
        let w = arm(image, p, t, 0);
        let rel = call(image + GET_REL, &[me[0], me[1]])[0] as u32;
        tracing::info!(
            "guards: guard {} ({}) set up: health {base} -> {most} (reads {health}), armour by zone {}, weapon {w:08x}; the player's relationship group {rel:08x}",
            i + 1,
            tier.name,
            armour.join(" ")
        );
        let b = &mut s.bodies[i];
        b.arm_at = now + 2500;
        b.armed_tries = 1;
        b.member = false;
        b.joins_failed = 0;
        b.follow_task = false;
        b.group_check_at = 0;
        b.told_wait = false;
        b.shot_at = if s.shots { now + 2500 } else { 0 };
    }
}

/// On the maker thread, with the world begun (shoprooms' step).
///
/// # Safety
/// As `call`, on the rooms' maker thread.
pub(super) unsafe fn maker_tick(image: usize, me: [u64; 2], rooms: &mut Rooms, now: u64, world: u64) {
    let Some(maker) = rooms.maker else { return };
    let Ok(mut g) = STATE.try_lock() else { return };
    let s = g.get_or_insert_with(State::new);
    // SAFETY: by contract, throughout.
    unsafe {
        poll(image, me, s, maker.thread, now);
        if now < s.step_at {
            return;
        }
        s.step_at = now + 250;
        let pos = coords(image, me);
        // A load: every old body goes (the new ones are made near him).
        if s.reload {
            s.reload = false;
            for b in s.bodies.iter_mut() {
                if b.here == Here::Yes && exists(image, b.ped) {
                    delete(image, b.ped);
                    tracing::info!("guards: a guard of the state before the load deleted");
                }
                let retry = b.retry_at;
                *b = Body::none();
                b.retry_at = retry;
            }
        }
        // Bodies of another maker thread (it ended): this one takes them.
        for b in s.bodies.iter_mut().filter(|b| b.here == Here::Yes && b.thread != maker.thread) {
            call(image + MISSION_ENTITY, &[b.ped[0], b.ped[1], 1, 1]);
            tracing::info!("guards: a guard of thread {:#x} taken over by thread {:#x}", b.thread, maker.thread);
            b.thread = maker.thread;
        }
        let away = away_now(image, me, s, now);
        let player_ok = !yes(call(image + DEAD_OR_DYING, &[me[0], me[1], 1])) && !yes(call(image + FADED_OUT, &[])) && !yes(call(image + SWITCHING, &[]));
        let place = off_place(image, me, pos);
        if OFF_PLACE.swap(place, std::sync::atomic::Ordering::Relaxed) != place && place != 0 {
            tracing::info!("guards: the player is in {}: the guards wait there", ["", "a home", "his yacht", "the cruise ship", "a business's room"][usize::from(place)]);
        }
        let in_home = place != 0;
        s.away = away.is_some();
        // A jump of more than 50 m since the last tick (going ashore, a
        // teleport): 6 s for the place to stream in before guards are made
        // there (run 731: made 8.6 s into a 5 km jump they stood T-posed a
        // metre off the unloaded ground).
        let settled = {
            static LAST: std::sync::Mutex<([f32; 3], u64)> = std::sync::Mutex::new(([0.0; 3], 0));
            let mut l = LAST.lock().unwrap_or_else(|e| e.into_inner());
            if dist(l.0, pos) > 50.0 {
                l.1 = now + 6000;
            }
            l.0 = pos;
            now >= l.1
        };
        SETTLED.store(settled, std::sync::atomic::Ordering::Relaxed);
        let ok = crate::modsave::ready() && world >= 10_000 && player_ok && !in_home && away.is_none();
        let my_car = vehicle_of(image, me);
        for i in 0..CAP {
            slot_step(image, me, pos, my_car, s, i, maker, ok, now);
        }
        assist(image, me, pos, s, now);
        if let Some(drill) = &mut s.pair {
            let safe = ok && settled && s.away_check && s.hired.iter().all(Option::is_none)
                && s.hires.is_empty() && s.kills.is_empty() && s.looks.is_empty() && s.dos.is_empty();
            drill.step(image, maker, me, pos, now, safe);
        }
        tests(image, me, pos, rooms, s, maker, now);
        if s.log_every != 0 && now >= s.log_at {
            s.log_at = now + s.log_every;
            log_line(image, me, pos, my_car, s, ok, in_home, away);
        }
    }
}

/// Requests out: their end (status 5, 6 or 7 at +0x12, the entity at +0x28),
/// unpinned on this thread.
///
/// # Safety
/// As `call`, on the maker thread.
unsafe fn poll(image: usize, me: [u64; 2], s: &mut State, thread: u32, now: u64) {
    // SAFETY: by contract, throughout.
    unsafe {
        for i in 0..CAP {
            let b = s.bodies[i];
            if b.here != Here::Making {
                continue;
            }
            if b.thread != thread {
                // Pinned on a thread that ended: given up (its pin stays).
                if now > b.since + 30_000 {
                    s.bodies[i].here = Here::No;
                }
                continue;
            }
            let Some(blk) = read(b.task, 0x40) else { continue };
            let status = blk.get(0x12).copied().unwrap_or(0);
            if !(status == 5 || status == 6 || status == 7 || now > b.since + 30_000) {
                continue;
            }
            let entity = [u64_at(&blk, 0x28), u64_at(&blk, 0x30)];
            let unpin: extern "win64" fn(*mut u64) = std::mem::transmute(image + TASK_UNPIN);
            let mut h = b.holder;
            unpin(h.as_mut_ptr());
            if exists(image, entity) {
                let at = coords(image, entity);
                s.bodies[i].ped = entity;
                s.bodies[i].here = Here::Yes;
                s.bodies[i].since = now;
                s.bodies[i].fails = 0;
                tracing::info!("guards: guard {} ({}) made after {} ms at ({:.2} {:.2} {:.2}); script entity table {:?}", i + 1, TIERS[b.tier].name, now - b.since, at[0], at[1], at[2], script_pool(image));
                if s.hired[i] == Some(b.tier) {
                    configure(image, me, s, i, now);
                } else {
                    // Dismissed while he was being made.
                    delete(image, entity);
                    s.bodies[i] = Body::none();
                }
            } else {
                s.bodies[i].here = Here::No;
                s.bodies[i].fails += 1;
                s.bodies[i].retry_at = now + 5000 * u64::from(s.bodies[i].fails.min(12));
                tracing::warn!("guards: guard {} not made: status {status} after {} ms (try {})", i + 1, now - b.since, s.bodies[i].fails);
            }
        }
    }
}

/// Why the guards keep away now, if they do: a cutscene, a person in the
/// player's group who is not a guard (a mission companion), or the title's
/// own objective showing (each latched: a mission's objective shows only now
/// and then).
///
/// # Safety
/// As `call`.
unsafe fn away_now(image: usize, me: [u64; 2], s: &mut State, now: u64) -> Option<&'static str> {
    if !s.away_check {
        return None;
    }
    // SAFETY: by contract, throughout.
    unsafe {
        if yes(call(image + CUTSCENE, &[])) {
            s.away_until = now + 15_000;
            s.away_why = "a cutscene";
        }
        if s.group != [0; 2] && yes(call(image + GROUP_EXISTS, &[s.group[0], s.group[1]])) {
            let (mut leader, mut count) = ([0u64; 1], [0u64; 1]);
            call(image + GROUP_SIZE, &[s.group[0], s.group[1], leader.as_mut_ptr() as u64, count.as_mut_ptr() as u64]);
            let ours: Vec<[u64; 2]> = s.bodies.iter().filter(|b| b.here == Here::Yes).map(|b| b.ped).collect();
            let members = (count[0] as u32).min(19);
            // Each member by index: one that exists and is neither the player
            // nor a guard is someone else's companion.
            let other = (0..members).map(|k| call(image + GROUP_MEMBER, &[s.group[0], s.group[1], u64::from(k)])).map(|r| [r[0], r[1]]).find(|m| *m != [0; 2] && *m != me && !ours.contains(m) && exists(image, *m));
            if let Some(m) = other {
                if s.away_why != "a companion in his group" || now >= s.away_until {
                    tracing::info!("guards: the player's group has {members} members (leader {}), {m:x?} not a guard: a mission's companion", leader[0] as u32);
                }
                s.away_until = now + 30_000;
                s.away_why = "a companion in his group";
            }
        }
        if crate::shophud::title_objective_shows(image) {
            if now >= s.away_until {
                tracing::info!("guards: the title shows an objective of its own: a mission");
            }
            s.away_until = now + 90_000;
            s.away_why = "the title's objective";
        }
        (now < s.away_until).then_some(s.away_why)
    }
}

/// One slot: made, kept, taken away.
///
/// # Safety
/// As `call`, on the maker thread.
#[allow(clippy::too_many_arguments)]
unsafe fn slot_step(image: usize, me: [u64; 2], pos: [f32; 3], my_car: Option<[u64; 2]>, s: &mut State, i: usize, maker: super::Maker, ok: bool, now: u64) {
    // SAFETY: by contract, throughout.
    unsafe {
        let b = s.bodies[i];
        // A slot can be hired again between the phone event and this
        // callback. Retire the old body before spawning a replacement.
        if b.here == Here::Yes && s.hired[i] != Some(b.tier) {
            if exists(image, b.ped) {
                if yes(call(image + DEAD_OR_DYING, &[b.ped[0], b.ped[1], 1])) {
                    let_go(image, b.ped);
                } else if !retire(image, me, b.ped, s.has("link")) {
                    // Keep ownership and retry on the next maker step.
                    return;
                }
            }
            tracing::info!("guards: guard {} removed from the world", i + 1);
            s.bodies[i] = Body::none();
            return;
        }
        match (s.hired[i], b.here) {
            (_, Here::Making) | (None, _) => {}
            (Some(t), Here::No) => {
                if !ok || now < b.retry_at {
                    return;
                }
                if let Some(v) = my_car {
                    let seats = (call(image + PASSENGERS, &[v[0], v[1]])[0] as i32).clamp(0, 15);
                    if !(0..seats).any(|k| yes(call(image + SEAT_FREE, &[v[0], v[1], k as u64]))) {
                        return;
                    }
                }
                if !SETTLED.load(std::sync::atomic::Ordering::Relaxed) {
                    return;
                }
                // Wait mode: made again at his waiting place, once the
                // player is near it; else near the player.
                let (at, heading) = match b.wait_at.filter(|_| s.wait) {
                    Some(w) if dist(w, pos) < 150.0 => (w, 0.0),
                    Some(_) => return,
                    None => spot_near(image, me, pos, i),
                };
                make(image, s, i, t, at, heading, maker, now);
            }
            (Some(_), Here::Yes) => {
                if !exists(image, b.ped) {
                    tracing::info!("guards: guard {} is gone from the world (not dead): made again", i + 1);
                    s.bodies[i] = Body { retry_at: now + 2000, wait_at: b.wait_at, ..Body::none() };
                    return;
                }
                if yes(call(image + DEAD_OR_DYING, &[b.ped[0], b.ped[1], 1])) {
                    let t = s.hired[i].unwrap_or(b.tier);
                    s.hired[i] = None;
                    tracing::info!("guards: guard {} ({}) died; health {}", i + 1, TIERS[t].name, call(image + GET_HEALTH, &[b.ped[0], b.ped[1]])[0] as i32);
                    if s.shots {
                        shot(&format!("dead{}", i + 1));
                    }
                    let_go(image, b.ped);
                    s.bodies[i] = Body::none();
                    s.say(format!("Your {} was killed. Hire a new one in PandaMart.", TIERS[t].one));
                    return;
                }
                if !ok {
                    delete(image, b.ped);
                    tracing::info!("guards: guard {} taken away (home, yacht, cruise ship, club, mission, load or the player down)", i + 1);
                    s.bodies[i] = Body { retry_at: now + 1000, wait_at: b.wait_at, ..Body::none() };
                    return;
                }
                behave(image, me, pos, my_car, s, i, now);
            }
        }
    }
}

/// Asks the title for guard `i`'s body (the table guard first).
///
/// # Safety
/// As `call`, on the maker thread.
#[allow(clippy::too_many_arguments)]
unsafe fn make(image: usize, s: &mut State, i: usize, t: usize, at: [f32; 3], heading: f32, maker: super::Maker, now: u64) {
    let pending = s.bodies.iter().filter(|b| b.here == Here::Making).count() as i32;
    if let Some((in_use, cap)) = script_pool(image) {
        if switch("LARP_ROOMS_GUARD").as_deref() != Some("0") && in_use + pending + 1 > cap as i32 - RESERVE_FOR_GAME {
            if !s.guard_refusing {
                tracing::warn!("guards: the script entity table has {in_use} of {cap} in use and {pending} of ours out; guard {} waits (the game keeps {RESERVE_FOR_GAME} free)", i + 1);
            }
            s.guard_refusing = true;
            s.bodies[i].retry_at = now + 2000;
            return;
        }
    }
    s.guard_refusing = false;
    // SAFETY: by contract, throughout.
    unsafe {
        let Some(model) = model_of(image, s, t) else {
            s.bodies[i].retry_at = now + 60_000;
            return;
        };
        let Some(token) = token_of(maker.native, PED_TASK) else {
            tracing::warn!("guards: no Task<Ped> type in the Native module");
            s.bodies[i].retry_at = now + 10_000;
            return;
        };
        let q = place(at);
        let cells = [model, q[0], q[1], f(heading.to_radians()), 0, 1, 0, 0, 0, 1, 0, 0, u64::from(token)];
        let mut holder = [0u64; 4];
        let task = with_program(image, maker.native, || {
            let r = call(image + CREATE_PED, &cells);
            let task = r[0] as usize;
            if task != 0 {
                let pin: extern "win64" fn(*mut u64, u64) = std::mem::transmute(image + TASK_PIN);
                pin(holder.as_mut_ptr(), task as u64);
            }
            task
        })
        .unwrap_or(0);
        let header = super::read_u64(task).unwrap_or(0) as usize;
        let typed = (maker.native..maker.native + 0x400_0000).contains(&header);
        if task == 0 || holder[0] as u32 == 0 || !typed {
            tracing::warn!("guards: guard {} not asked: task {task:#x}, pin {:#x}, its type in the Native module {typed}", i + 1, holder[0]);
            s.bodies[i].retry_at = now + 10_000;
            return;
        }
        tracing::info!("guards: guard {} ({}) asked at ({:.2} {:.2} {:.2})", i + 1, TIERS[t].name, at[0], at[1], at[2]);
        let wait_at = s.bodies[i].wait_at;
        s.bodies[i] = Body { here: Here::Making, task, holder, since: now, thread: maker.thread, tier: t, wait_at, ..Body::none() };
    }
}

/// A guard in the world: weapon check, follow or wait, the car, catching up.
///
/// # Safety
/// As `call`, on the maker thread.
unsafe fn behave(image: usize, me: [u64; 2], pos: [f32; 3], my_car: Option<[u64; 2]>, s: &mut State, i: usize, now: u64) {
    // SAFETY: by contract, throughout.
    unsafe {
        let b = s.bodies[i];
        let p = b.ped;
        let at = coords(image, p);
        let d = dist(at, pos);
        if b.shot_at != 0 && now >= b.shot_at {
            s.bodies[i].shot_at = 0;
            shot(&format!("ready{}", i + 1));
        }
        // The weapon: still unarmed 2.5 s on, the next loadout.
        // (Run 700: the best weapon reads 0 just after a loadout is given, so
        // it is read here, 2.5 s on. A weapon he has stays stowed while he
        // follows: drawn in a fight, or by LARP_GUARDS_LOOK for a frame; the
        // lead, 2026-12-12. Only when he has none is the next loadout tried.)
        if b.arm_at != 0 && now >= b.arm_at {
            let (w, text) = weapon_text(image, p);
            let best = call(image + BEST_WEAPON, &[p[0], p[1], 0, 1])[0] as u32;
            tracing::info!("guards: guard {} weapon check: {text}, best weapon {best:08x}", i + 1);
            let tries = loadouts_of(b.tier).len() + 1;
            if w == 0 && best == 0 && b.armed_tries < tries {
                arm(image, p, b.tier, b.armed_tries);
                s.bodies[i].armed_tries += 1;
                s.bodies[i].arm_at = now + 2500;
            } else {
                s.bodies[i].arm_at = 0;
            }
        }
        if s.wait {
            s.bodies[i].regroup = Regroup::NEW;
            if !b.told_wait {
                call(image + REMOVE_FROM_GROUP, &[p[0], p[1]]);
                call(image + CLEAR_TASKS, &[p[0], p[1], 1, 0]);
                call(image + STAND_STILL, &[p[0], p[1], u64::from(u32::MAX)]);
                let pose = switch("LARP_GUARDS_WAIT_POSE").map_or(WAIT_POSE, |n| crate::shop::joaat(n.trim().as_bytes()));
                call(image + SCENARIO_IN_PLACE, &[p[0], p[1], u64::from(pose), 0, 1, 0, u64::from((-1.0f32).to_bits()), 0]);
                let bm = &mut s.bodies[i];
                bm.told_wait = true;
                bm.member = false;
                bm.wait_at = Some(at);
                tracing::info!("guards: guard {} waits at ({:.2} {:.2} {:.2})", i + 1, at[0], at[1], at[2]);
            }
            // Far from his place: taken away, made again there when the
            // player comes back near it.
            if d > 300.0 {
                delete(image, p);
                tracing::info!("guards: guard {} waits off the map ({d:.0} m from the player)", i + 1);
                s.bodies[i] = Body { wait_at: b.wait_at.or(Some(at)), ..Body::none() };
            }
            return;
        }
        if b.told_wait || b.wait_at.is_some() {
            // Told to follow again.
            let bm = &mut s.bodies[i];
            bm.told_wait = false;
            bm.wait_at = None;
            bm.group_check_at = 0;
            call(image + CLEAR_TASKS, &[p[0], p[1], 1, 0]);
        }
        // Far behind (a teleport, a fast car he could not board): made again
        // near the player.
        if d > 250.0 {
            delete(image, p);
            tracing::info!("guards: guard {} left {d:.0} m behind: made again near the player", i + 1);
            s.bodies[i] = Body { retry_at: now + 500, ..Body::none() };
            return;
        }
        // In the group (checked each second; joined again if out).
        if now >= b.group_check_at {
            s.bodies[i].group_check_at = now + 1000;
            let member = !s.has("nogroup") && {
                let g = player_group(image, me, s);
                yes(call(image + IS_MEMBER, &[p[0], p[1], g[0], g[1], 0]))
            };
            if !member && !s.has("nogroup") && s.bodies[i].joins_failed < 3 {
                let now_member = join(image, me, p, s);
                tracing::info!("guards: guard {} joined the player's group: member {now_member}", i + 1);
                if now_member {
                    s.bodies[i].joins_failed = 0;
                } else {
                    s.bodies[i].joins_failed += 1;
                }
                s.bodies[i].member = now_member;
            } else {
                s.bodies[i].member = member;
            }
            if !s.bodies[i].member && !s.bodies[i].follow_task && my_car.is_none() && (s.has("nogroup") || s.bodies[i].joins_failed >= 3) {
                follow_task(image, me, p, i, false);
                s.bodies[i].follow_task = true;
                tracing::info!("guards: guard {} follows by task (not in the group)", i + 1);
            }
        }
        let his_car = vehicle_of(image, p);
        // Keep native events enabled so combat and boarding can take
        // priority. Only poll these natives while observing actual drift.
        let member = s.bodies[i].member;
        if s.bodies[i].regroup.due(now, d, || {
            member && my_car.is_none() && his_car.is_none()
                && now >= b.enter_at && now >= b.leave_at
                && !yes(call(image + GETTING_IN, &[me[0], me[1]]))
                && !yes(call(image + GETTING_IN, &[p[0], p[1]]))
                && !yes(call(image + IN_COMBAT, &[p[0], p[1], 0, 0]))
        }) {
            follow_task(image, me, p, i, true);
            tracing::info!("guards: guard {} regrouping on foot ({d:.1} m behind)", i + 1);
        }
        match my_car {
            Some(v) => {
                if his_car == Some(v) {
                    let bm = &mut s.bodies[i];
                    if bm.car_since.is_some() {
                        tracing::info!("guards: guard {} rides in the player's car", i + 1);
                    }
                    bm.car_since = None;
                    bm.seat = None;
                    bm.far_since = None;
                    return;
                }
                let since = *s.bodies[i].car_since.get_or_insert(now);
                // The group's own boarding first.
                if now < since + 3000 || yes(call(image + GETTING_IN, &[p[0], p[1]])) {
                    return;
                }
                let taken: Vec<i32> = (0..CAP).filter(|&j| j != i).filter_map(|j| s.bodies[j].seat).collect();
                let seats = (call(image + PASSENGERS, &[v[0], v[1]])[0] as i32).clamp(0, 15);
                let Some(seat) = (0..seats).find(|&k| !taken.contains(&k) && yes(call(image + SEAT_FREE, &[v[0], v[1], k as u64]))) else { return };
                let car_at = coords(image, v);
                if now >= since + 15_000 || dist(at, car_at) > 30.0 {
                    call(image + INTO_VEHICLE, &[p[0], p[1], v[0], v[1], seat as u64]);
                    tracing::info!("guards: guard {} put in seat {seat} of the player's car ({:.0} m away, {} s on)", i + 1, dist(at, car_at), (now - since) / 1000);
                    s.bodies[i].seat = Some(seat);
                } else if now >= b.enter_at {
                    call(image + ENTER_VEHICLE, &[p[0], p[1], v[0], v[1], 10_000, seat as u64, f(2.0), 1]);
                    tracing::info!("guards: guard {} sent to seat {seat} of the player's car", i + 1);
                    let bm = &mut s.bodies[i];
                    bm.enter_at = now + 6000;
                    bm.seat = Some(seat);
                }
            }
            None => {
                {
                    let bm = &mut s.bodies[i];
                    bm.car_since = None;
                    bm.seat = None;
                }
                if his_car.is_some() {
                    if now >= b.leave_at {
                        call(image + LEAVE_ANY_VEHICLE, &[p[0], p[1], 0, 0]);
                        s.bodies[i].leave_at = now + 4000;
                        tracing::info!("guards: guard {} told to leave the car (the player is on foot)", i + 1);
                    }
                    return;
                }
                // Left behind on foot: moved behind the player.
                if d > 60.0 {
                    let since = *s.bodies[i].far_since.get_or_insert(now);
                    if now >= since + 4000 {
                        let (spot, _) = spot_near(image, me, pos, i);
                        let q = place(spot);
                        call(image + SET_COORDS, &[p[0], p[1], q[0], q[1], 0, 0, 0, 0, 0]);
                        tracing::info!("guards: guard {} {d:.0} m behind: moved behind the player", i + 1);
                        s.bodies[i].far_since = None;
                    }
                } else {
                    s.bodies[i].far_since = None;
                }
            }
        }
    }
}

pub(super) const IS_PLAYER: Addr = Addr(0x4bc_fb50);
const MEDIC_PROTECTION: Addr = Addr(0x3c1_4370);
// Optional PED::_SET_PED_ACCURACY_PROFILE (ped, profileKey). The title's
// scripts use the perfectaccuracy key with this handler (build 1794606036).
const MEDIC_PROFILE: Addr = Addr(0x3cd_78c0);
const PERFECT_ACCURACY: u32 = crate::shop::joaat(b"perfectaccuracy");
const SKEL_HEAD: u32 = crate::shop::joaat(b"skel_head");

/// Emergency crews are temporary, never part of the saved guard payroll.
///
/// # Safety
/// Maker thread only, immediately after checking the newly created NPC.
pub(super) unsafe fn equip_medic(image:usize,ped:[u64;2]){
    let [a,b]=ped;
    unsafe {
        if image + MEDIC_PROTECTION != 0 {
            call(image + MEDIC_PROTECTION, &[a, b, 1]);
        }
        post_tier(image,ped,2);
        call(image+BLOCK_EVENTS,&[a,b,1]);
        call(image+FLEE_ATTRIBUTES,&[a,b,0,0]);
        for (attr,on) in [(CA_ALWAYS_FIGHT,1),(CA_DISABLE_FLEE,1),(CA_ALWAYS_FLEE,0),(CA_USE_COVER,1),(CA_EQUIP_BEST,1)] {
            call(image+COMBAT_ATTR,&[a,b,attr,on]);
        }
        call(image+COMBAT_ABILITY,&[a,b,2]);
        if image + MEDIC_PROFILE != 0 {
            call(image + MEDIC_PROFILE, &[a, b, u64::from(PERFECT_ACCURACY)]);
        }
        call(image+ACCURACY,&[a,b,100]);
        for zone in 0..6 {
            call(image+ARMOUR_SET,&[a,b,f(100.0),zone,0]);
        }
    }
}

// GIVE_LOADOUT streams asynchronously. Check the actual inventory once after
// the same grace period used by hired guards, without resetting a live fight.
pub(super) unsafe fn check_medic_weapon(image: usize, ped: [u64; 2]) {
    if [BEST_WEAPON, HELD_WEAPON, SET_WEAPON].into_iter().any(|a| image + a == 0) {
        return;
    }
    unsafe {
        let [a, b] = ped;
        let held = call(image + HELD_WEAPON, &ped)[0] as u32;
        let best = call(image + BEST_WEAPON, &[a, b, 0, 1])[0] as u32;
        if held == 0 && best == 0 {
            arm(image, ped, 2, 1);
        } else if held == 0 && best != 0 {
            call(image + SET_WEAPON, &[a, b, u64::from(best), 1, 0, 0, 0, 4]);
        }
        tracing::info!("PandaMed: medic {ped:x?} held {held:08x} best {best:08x}");
    }
}

pub(super) unsafe fn remove_medic(image:usize,ped:[u64;2]){
    unsafe {
        // Restore vulnerability even if deletion is deferred by the title.
        if image + MEDIC_PROTECTION != 0 {
            call(image + MEDIC_PROTECTION, &[ped[0], ped[1], 0]);
        }
        delete(image,ped);
    }
}

fn possible_attacker(h: [u64; 2], model: u64, me: [u64; 2], team: &[[u64; 2]]) -> bool {
    h != [0; 2] && h != me && !team.contains(&h) && !super::protected_guest_model(model)
}

fn defending(h: [u64; 2], prior: Option<&[[u64; 2]]>, patient: impl FnOnce() -> bool,
             responders: impl FnOnce() -> bool) -> bool {
    match prior {
        None => patient(),
        Some(confirmed) => confirmed.contains(&h) && (patient() || responders()),
    }
}

/// Use the same positive enemy check as the bodyguards. No blanket
/// hostility to a neighbourhood, faction, passers-by or the player's staff.
pub(super) unsafe fn attackers(image: usize, me: [u64; 2], pos: [f32; 3], team: &[[u64; 2]],
                               prior: Option<&[[u64; 2]]>) -> Vec<[u64; 2]> {
    unsafe {
        let targets: Vec<_> = people_within(image,pos,50.0).into_iter()
            .filter(|(h,model,_)| possible_attacker(*h, *model, me, team)
                && defending(*h, prior,
                    || yes(call(image + IN_COMBAT, &[h[0], h[1], me[0], me[1]])),
                    || team.iter().any(|p| *p != [0; 2] && exists(image, *p)
                        && yes(call(image + IN_COMBAT, &[h[0], h[1], p[0], p[1]]))))
                && image + IS_PLAYER != 0 && !yes(call(image + IS_PLAYER, h))
                && !yes(call(image+DEAD_OR_DYING,&[h[0],h[1],1]))
                && !super::staff::other_mod_actor(*h))
            .map(|(h,_,_)|h).collect();
        pair::observe(image, me, &targets, team);
        targets
    }
}

unsafe fn medic_head(image: usize, ped: [u64; 2]) -> Option<[f32; 3]> {
    use super::gymmotion::{BONE_INDEX, BONE_POSITION};
    unsafe {
        let [a, b] = ped;
        let bone = call(image + BONE_INDEX, &[a, b, u64::from(SKEL_HEAD)])[0] as i32;
        if bone <= 0 { return None; }
        let head = unplace(&call(image + BONE_POSITION, &[a, b, bone as u64]));
        (head != [0.; 3] && dist(head, coords(image, ped)) <= 2.2).then_some(head)
    }
}

fn exposed_head(status: u32, hit: bool, first: [u64; 2], target: [u64; 2]) -> bool {
    status == 2 && target != [0; 2] && (!hit || first == target)
}

/// The same synchronous shape probe as the rescue landing checks. Include
/// peds so a patient, another medic or a bystander can block the sight line.
unsafe fn sight_to_head(image: usize, p: [u64; 2], from: [f32; 3], target: [u64; 2]) -> bool {
    unsafe {
        let Some(to) = medic_head(image, target) else { return false };
        let (a, b) = (place(from), place(to));
        let (mut hit, mut end, mut normal, mut entity) = ([0u64; 4], [0u64; 4], [0u64; 4], [0u64; 4]);
        let ray = call(image + super::LOS_PROBE, &[a[0], a[1], b[0], b[1], 511, p[0], p[1], 0])[0];
        if ray == 0 { return false; }
        let status = call(image + super::SHAPE_RESULT, &[ray, hit.as_mut_ptr() as u64,
            end.as_mut_ptr() as u64, normal.as_mut_ptr() as u64, entity.as_mut_ptr() as u64, 0])[0];
        exposed_head(status as u32, hit[0] as u32 != 0, [entity[0], entity[1]], target)
    }
}

fn medic_target(targets: &[[u64; 2]], index: usize, mut visible: impl FnMut([u64; 2]) -> bool) -> Option<[u64; 2]> {
    if targets.is_empty() { return None; }
    // Split the team across attackers and limit synchronous probes per scan.
    targets.iter().copied().cycle().skip(index % targets.len()).take(targets.len().min(4))
        .find(|&h| visible(h))
}

/// Only assign a freshly confirmed attacker with a visible head. The
/// engine owns the weapon, cover, aim tracking, actual shots and damage.
pub(super) unsafe fn cover(image: usize, p: [u64; 2], targets: &[[u64; 2]], index: usize) {
    use super::gymmotion::{BONE_INDEX, BONE_POSITION};
    unsafe {
        if yes(call(image+DEAD_OR_DYING,&[p[0],p[1],1])) || yes(call(image+IN_COMBAT,&[p[0],p[1],0,0]))
            || [BONE_INDEX, BONE_POSITION, super::LOS_PROBE, super::SHAPE_RESULT]
                .into_iter().any(|a| image + a == 0) {
            return;
        }
        let Some(from) = medic_head(image, p) else { return };
        if let Some(target) = medic_target(targets, index, |h| sight_to_head(image, p, from, h)) {
            call(image+COMBAT_PED,&[p[0],p[1],target[0],target[1],0,0,u64::from(u32::MAX),0]);
            tracing::info!("PandaMed: assigned medic {p:x?} to defend patient against {target:x?}");
        }
    }
}

/// Anyone in combat with the player within 50 m is given to every guard not
/// already fighting (once a second). As `call`, on the maker thread.
unsafe fn assist(image: usize, me: [u64; 2], pos: [f32; 3], s: &mut State, now: u64) {
    if now < s.assist_at || !s.bodies.iter().any(|b| b.here == Here::Yes) {
        return;
    }
    s.assist_at = now + 1000;
    // SAFETY: by contract, throughout.
    unsafe {
        let ours: Vec<[u64; 2]> = s.bodies.iter().filter(|b| b.here == Here::Yes).map(|b| b.ped).collect();
        let attackers: Vec<([u64; 2], [f32; 3])> = people_within(image, pos, 50.0)
            .into_iter()
            .filter(|(h, _, _)| !ours.contains(h))
            .filter(|(h, _, _)| yes(call(image + IN_COMBAT, &[h[0], h[1], me[0], me[1]])) && !yes(call(image + DEAD_OR_DYING, &[h[0], h[1], 1])))
            .map(|(h, _, p)| (h, p))
            .collect();
        if attackers.is_empty() {
            return;
        }
        for i in 0..CAP {
            let b = s.bodies[i];
            if b.here != Here::Yes || yes(call(image + IN_COMBAT, &[b.ped[0], b.ped[1], 0, 0])) {
                continue;
            }
            let at = coords(image, b.ped);
            // (A guard waiting far off is not called over.)
            if dist(at, pos) > 80.0 {
                continue;
            }
            let Some((target, tp)) = attackers.iter().min_by(|a, c| dist(a.1, at).total_cmp(&dist(c.1, at))).copied() else { continue };
            call(image + COMBAT_PED, &[b.ped[0], b.ped[1], target[0], target[1], 0, 0, u64::from(u32::MAX), 0]);
            tracing::info!("guards: guard {} told to fight {target:x?} at ({:.1} {:.1} {:.1}), {:.0} m from him; {} in combat with the player", i + 1, tp[0], tp[1], tp[2], dist(tp, at), attackers.len());
        }
    }
}

/// The test switches of the maker's side.
///
/// # Safety
/// As `call`, on the maker thread.
unsafe fn tests(image: usize, me: [u64; 2], pos: [f32; 3], rooms: &mut Rooms, s: &mut State, maker: super::Maker, now: u64) {
    // SAFETY: by contract, throughout.
    unsafe {
        if let Some(n) = s.kills.iter().position(|k| !k.2 && crate::shopgoto::due(k.1, now)) {
            s.kills[n].2 = true;
            let i = s.kills[n].0;
            let b = s.bodies[i];
            if b.here == Here::Yes {
                call(image + SET_HEALTH, &[b.ped[0], b.ped[1], 0, 0, 0, 0, 0]);
                tracing::info!("guards: LARP_GUARDS_KILL: guard {}'s health set to 0", i + 1);
            } else {
                tracing::warn!("guards: LARP_GUARDS_KILL: guard {} is not in the world", i + 1);
            }
        }
        if let Some(n) = s.looks.iter().position(|k| !k.2 && crate::shopgoto::due(k.1, now)) {
            s.looks[n].2 = true;
            let i = s.looks[n].0;
            let b = s.bodies[i];
            if b.here == Here::Yes {
                let at = coords(image, b.ped);
                let h = f32::from_bits(call(image + GET_HEADING, &[b.ped[0], b.ped[1]])[0] as u32);
                let from = [at[0] - h.sin() * 2.6, at[1] + h.cos() * 2.6, at[2] + 0.4];
                if cam_point(image, rooms, from, [at[0], at[1], at[2] + 0.1], 50.0) {
                    // His weapon drawn for the frame (a buddy puts it away
                    // when nothing threatens: run 700).
                    let best = call(image + BEST_WEAPON, &[b.ped[0], b.ped[1], 0, 1])[0] as u32;
                    if best != 0 {
                        call(image + SET_WEAPON, &[b.ped[0], b.ped[1], u64::from(best), 1, 0, 0, 0, 4]);
                    }
                    s.look = Some((i, now + 1500, now + 2600));
                    tracing::info!("guards: LARP_GUARDS_LOOK: camera in front of guard {}", i + 1);
                }
            } else {
                tracing::warn!("guards: LARP_GUARDS_LOOK: guard {} is not in the world", i + 1);
            }
        }
        if let Some((i, frame, off)) = s.look {
            if frame != 0 && now >= frame {
                let (_, text) = weapon_text(image, s.bodies[i].ped);
                tracing::info!("guards: look at guard {}: {text}", i + 1);
                shot(&format!("look{}", i + 1));
                s.look = Some((i, 0, off));
            } else if frame == 0 && now >= off {
                cam_off(image, rooms);
                s.look = None;
            }
        }
        // The fight test's person.
        if let Some(h) = s.hostile.as_mut() {
            if h.task != 0 && h.thread == maker.thread {
                if let Some(blk) = read(h.task, 0x40) {
                    let status = blk.get(0x12).copied().unwrap_or(0);
                    if status == 5 || status == 6 || status == 7 || now > h.since + 30_000 {
                        let entity = [u64_at(&blk, 0x28), u64_at(&blk, 0x30)];
                        let unpin: extern "win64" fn(*mut u64) = std::mem::transmute(image + TASK_UNPIN);
                        let mut hh = h.holder;
                        unpin(hh.as_mut_ptr());
                        h.task = 0;
                        if exists(image, entity) {
                            h.ped = entity;
                            let e = entity;
                            call(image + MISSION_ENTITY, &[e[0], e[1], 1, 1]);
                            call(image + SET_REL, &[e[0], e[1], u64::from(REL_PLAYER_ENEMY)]);
                            call(image + REL_BETWEEN, &[5, u64::from(REL_PLAYER_ENEMY), u64::from(REL_PLAYER_ALLY)]);
                            call(image + COMBAT_ATTR, &[e[0], e[1], CA_ALWAYS_FIGHT, 1]);
                            call(image + GIVE_LOADOUT, &[e[0], e[1], u64::from(HOSTILE_LOADOUT), u64::from(LOADOUT_STAGE)]);
                            call(image + COMBAT_PED, &[e[0], e[1], me[0], me[1], 0, 0, u64::from(u32::MAX), 0]);
                            tracing::info!("guards: the hostile person made and told to fight the player");
                        } else {
                            tracing::warn!("guards: the hostile person was not made (status {status})");
                        }
                    }
                }
            } else if h.ped != [0; 2] {
                let dead = !exists(image, h.ped) || yes(call(image + DEAD_OR_DYING, &[h.ped[0], h.ped[1], 1]));
                if dead || now >= h.until {
                    tracing::info!("guards: the hostile person {}", if dead { "is down" } else { "is let go (90 s)" });
                    if exists(image, h.ped) {
                        let_go(image, h.ped);
                    }
                    s.hostile = None;
                }
            }
        }
        if s.hostile.is_none() {
            if let Some(n) = s.hostiles.iter().position(|k| !k.2 && crate::shopgoto::due(k.1, now)) {
                s.hostiles[n].2 = true;
                let name = s.hostiles[n].0.to_ascii_lowercase();
                let model = mm3(&name);
                let allowed = script_pool(image).is_none_or(|(u, c)| u + 1 <= c as i32 - RESERVE_FOR_GAME);
                let token = token_of(maker.native, PED_TASK);
                if allowed && let Some(token) = token {
                    let h = heading_deg(image, me);
                    let a = h.to_radians();
                    let at = [pos[0] - a.sin() * 12.0, pos[1] + a.cos() * 12.0, pos[2]];
                    let q = place(at);
                    let cells = [model, q[0], q[1], f((h + 180.0).to_radians()), 0, 1, 0, 0, 0, 1, 0, 0, u64::from(token)];
                    let mut holder = [0u64; 4];
                    let task = with_program(image, maker.native, || {
                        let r = call(image + CREATE_PED, &cells);
                        let task = r[0] as usize;
                        if task != 0 {
                            let pin: extern "win64" fn(*mut u64, u64) = std::mem::transmute(image + TASK_PIN);
                            pin(holder.as_mut_ptr(), task as u64);
                        }
                        task
                    })
                    .unwrap_or(0);
                    tracing::info!("guards: LARP_GUARDS_HOSTILE {name} asked at ({:.2} {:.2} {:.2}): task {task:#x}", at[0], at[1], at[2]);
                    if task != 0 && holder[0] as u32 != 0 {
                        s.hostile = Some(Hostile { task, holder, since: now, ped: [0; 2], until: now + 90_000, thread: maker.thread });
                    }
                } else {
                    tracing::warn!("guards: LARP_GUARDS_HOSTILE {name} refused (table guard {allowed}, Task<Ped> {token:?})");
                }
            }
        }
    }
}

/// LARP_GUARDS_LOG's line.
///
/// # Safety
/// As `call`.
#[allow(clippy::too_many_arguments)]
unsafe fn log_line(image: usize, me: [u64; 2], pos: [f32; 3], my_car: Option<[u64; 2]>, s: &mut State, ok: bool, in_home: bool, away: Option<&str>) {
    // SAFETY: by contract, throughout.
    unsafe {
        let wanted = call(image + WANTED, &[me[0], me[1]])[0] as i32;
        let mut parts = vec![format!(
            "player ({:.2} {:.2} {:.2}) car {:x?} wanted {wanted}; {} ; ok {ok} (home {in_home}, away {away:?}); group {:x?}",
            pos[0],
            pos[1],
            pos[2],
            my_car,
            if s.wait { "wait" } else { "follow" },
            s.group
        )];
        for i in 0..CAP {
            let b = s.bodies[i];
            let Some(t) = s.hired[i] else { continue };
            if b.here != Here::Yes {
                parts.push(format!("{} {} {:?}", i + 1, TIERS[t].one, b.here));
                continue;
            }
            let p = b.ped;
            let at = coords(image, p);
            let car = vehicle_of(image, p);
            let health = call(image + GET_HEALTH, &[p[0], p[1]])[0] as i32;
            let most = call(image + GET_MAX_HEALTH, &[p[0], p[1], 0])[0] as i32;
            let armour = f32::from_bits(call(image + ARMOUR_GET, &[p[0], p[1], 0])[0] as u32);
            let (_, weapon) = weapon_text(image, p);
            let combat = yes(call(image + IN_COMBAT, &[p[0], p[1], 0, 0]));
            parts.push(format!(
                "{} {} ({:.2} {:.2} {:.2}) {:.1} m, member {}, car {} (the player's {}), health {health}/{most}, armour zone0 {armour:.0}, {weapon}, combat {combat}",
                i + 1,
                TIERS[t].one,
                at[0],
                at[1],
                at[2],
                dist(at, pos),
                b.member,
                car.is_some(),
                car.is_some() && car == my_car
            ));
        }
        parts.push(format!("script entity table {:?}", script_pool(image)));
        tracing::info!("guards look: {}", parts.join("; "));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shop::joaat;

    #[test]
    fn medics_exclude_the_patient_the_team_and_both_protagonists() {
        assert_eq!(PERFECT_ACCURACY, 0x4db8_6ac8);
        assert_eq!(SKEL_HEAD, 0x34c5_3e77);
        let (me, ally, target) = ([1, 2], [1, 3], [1, 4]);
        for h in [[0, 0], me, ally] {
            assert!(!possible_attacker(h, 7, me, &[ally]));
        }
        for model in [0, 0x6b13_b6b4_3f95_9856, 0xfbf1_dae4_1545_b75d] {
            assert!(!possible_attacker(target, model, me, &[ally]));
        }
        assert!(possible_attacker(target, 7, me, &[ally]));
    }

    #[test]
    fn departure_cover_never_expands_to_new_or_inactive_targets() {
        let a = [1, 2];
        let confirmed = [[1, 2], [3, 4]];
        assert!(defending(a, None, || true, || unreachable!()));
        assert!(!defending(a, None, || false, || true));
        assert!(defending(a, Some(&confirmed), || false, || true));
        assert!(!defending(a, Some(&confirmed), || false, || false));
        assert!(!defending([9, 8], Some(&confirmed), || true, || true));
    }

    #[test]
    fn medic_sight_rejects_walls_people_and_unfinished_probes() {
        let h = [9, 3];
        assert!(exposed_head(2, true, h, h));
        assert!(exposed_head(2, false, [0; 2], h));
        assert!(!exposed_head(2, true, [0; 2], h));
        assert!(!exposed_head(2, true, [9, 2], h));
        assert!(!exposed_head(1, false, [0; 2], h));
        assert!(!exposed_head(0, true, h, h));
        let group = [h, [9, 4]];
        assert_eq!(medic_target(&group, 1, |_| true), Some(group[1]));
        assert_eq!(medic_target(&group, 1, |p| p == h), Some(h));
        assert_eq!(medic_target(&group, 0, |_| false), None);
        assert_eq!(medic_target(&[], 3, |_| true), None);
        let mut probes = 0;
        assert_eq!(medic_target(&[h; 20], 2, |_| { probes += 1; false }), None);
        assert_eq!(probes, 4);
    }

    #[test]
    fn hiring_explains_why_personal_guards_cannot_arrive_yet() {
        assert_eq!(hire_delay(false, 0), None);
        assert_eq!(hire_delay(false, 2), Some("Guards wait ashore."));
        assert_eq!(hire_delay(false, 3), Some("Guards wait ashore."));
        assert_eq!(hire_delay(false, 1), Some("Guards wait outside."));
        assert_eq!(hire_delay(false, 4), Some("Guards wait outside."));
        assert_eq!(hire_delay(true, 3), Some("Guards return after the mission."));
    }

    #[test]
    fn regroup_requires_sustained_drift_and_leaves_a_gap_between_tasks() {
        let mut r = Regroup::NEW;
        assert!(!r.due(0, 7.9, || panic!("nearby guard")));
        assert!(!r.due(250, 8.0, || true));
        assert!(!r.due(1_249, 9.0, || true));
        assert!(r.due(1_250, 10.0, || true));
        let retry = 1_250 + u64::from(REGROUP_MS) + 2_000;
        assert!(!r.due(retry - 1, 10.0, || panic!("cooldown")));
        assert!(!r.due(retry, 10.0, || true));
        assert!(r.due(retry + 1_000, 10.0, || true));
    }

    #[test]
    fn regroup_yields_to_progress_and_restarts_after_interruptions() {
        let mut r = Regroup::NEW;
        assert!(!r.due(0, 16.0, || true));
        assert!(!r.due(1_000, 14.0, || true));
        assert!(!r.due(2_000, 13.0, || true));
        assert!(!r.due(3_000, 15.0, || false)); // Combat or vehicle transition.
        assert!(!r.due(3_250, 16.0, || true));
        assert!(!r.due(4_250, 61.0, || panic!("long-distance recovery")));
        assert!(!r.due(4_500, 12.0, || true));
        assert!(!r.due(5_500, 5.0, || true));
        assert!(!r.due(5_750, 12.0, || true));
        assert!(r.due(6_750, 12.0, || true));
    }

    #[test]
    fn hashes_are_the_scripts_own() {
        // script_hashes.tsv / loadouts.tsv (ScriptHook VI name tables).
        assert_eq!(joaat(b"rel_player_ally"), REL_PLAYER_ALLY);
        assert_eq!(joaat(b"rel_player_enemy"), REL_PLAYER_ENEMY);
        assert_eq!(joaat(b"loadout"), LOADOUT_STAGE);
        assert_eq!(joaat(b"buddy_on_mission"), TAG_ON_MISSION);
        assert_eq!(joaat(b"buddy_force_armed"), TAG_FORCE_ARMED);
        assert_eq!(joaat(b"lo_criminal"), HOSTILE_LOADOUT);
        assert_eq!(joaat(b"lo_mission_default_pistol"), 0x8db3_5c42);
        assert_eq!(joaat(b"lo_mission_default_revolver_compact"), 0x4bd7_8a34);
        assert_eq!(joaat(b"lo_mission_default_smg_tactical"), 0x6484_b32e);
        assert_eq!(joaat(b"lo_mission_default_shotgun_pump"), 0x2eb5_fe5b);
        assert_eq!(joaat(b"lo_mission_default_carbine"), 0x17f4_910c);
        assert_eq!(joaat(b"lo_mission_default_assault"), 0xb718_0766);
    }

    #[test]
    fn model_keys_match_the_catalogue() {
        // vise's ped catalogue (Kerosene's names, MurmurHash3 low 64 bits).
        for (name, key) in [
            ("s_m_x_aa_bouncerlow_00", 0x3b0b_6383_38d4_0714u64),
            ("s_m_m_aa_bouncerhigh_00", 0xf634_49a8_e51d_b6a3),
            ("cs_delights_bouncer", 0x96d9_2d9f_2d39_d637),
            ("s_m_x_privatesecuritybodyguard_00", 0x4c52_6f3b_ba2d_8444),
            ("s_m_x_aa_privatesecurityhigh_00", 0x416b_e529_f932_4d33),
            ("s_m_x_aa_securityguard_00", 0x0f02_0235_cf8c_75c3),
            ("s_m_x_aa_privatesecurityhighend_00", 0x338c_29cb_996d_7d58),
            ("s_m_x_di_privatesecurity_00", 0xb665_2b39_f971_b7f6),
            ("cs_hotel_bartender", 0xee5d_d294_d292_8521),
        ] {
            assert_eq!(mm3(name), key, "{name}");
        }
        for t in &TIERS {
            assert!(!t.models.is_empty() && !t.loadouts.is_empty());
        }
    }

    #[test]
    fn keys_are_ours_and_apart() {
        assert!(is_ours(SUMMARY) && is_ours(tier_key(0)) && is_ours(tier_key(2)) && is_ours(dismiss_key(2)));
        assert!(!is_ours(KEY_BASE) && !is_ours(KEY_BASE | 4) && !is_ours(dismiss_key(3)) && !is_ours(0x5041_0001));
        assert_eq!(tier_of_key(tier_key(1)), Some(1));
        assert_eq!(slot_of_key(dismiss_key(1)), Some(1));
        assert_eq!(tier_of_key(SUMMARY), None);
        assert_eq!(rows().len(), 1 + TIERS.len() + CAP);
        // No vehicle or property item of the catalogue has a key in our range.
        for line in include_str!("vehicles.tsv").lines() {
            if let Some(k) = line.split('\t').next().and_then(|k| u32::from_str_radix(k.trim_start_matches("0x"), 16).ok()) {
                assert!(k & KEY_MASK != KEY_BASE, "{line}");
            }
        }
        for k in crate::shop::HOUSES {
            assert!(k & KEY_MASK != KEY_BASE);
        }
        for b in &crate::business::BUSINESSES {
            assert!(b.key & KEY_MASK != KEY_BASE);
        }
    }

    #[test]
    fn wages_and_who_leaves() {
        let hired = [Some(0), Some(2), Some(1)];
        assert_eq!(daily(&hired), 250 + 2_500 + 750);
        assert_eq!(daily(&[None, None, None]), 0);
        // The highest wage leaves first; of equal wages the last slot.
        assert_eq!(leaver(&hired), Some(1));
        assert_eq!(leaver(&[Some(0), None, Some(0)]), Some(2));
        assert_eq!(leaver(&[None, None, None]), None);
        assert_eq!(free_slot(&[Some(0), None, Some(1)]), Some(1));
        assert_eq!(free_slot(&hired), None);
        // Days: a midnight crossed is one day; a clock behind owes none; at most 7.
        assert_eq!(day_of(86_400 * 20 - 1), 19);
        assert_eq!(day_of(86_400 * 20), 20);
        assert_eq!(days_owed(19, 20), 1);
        assert_eq!(days_owed(20, 19), 0);
        assert_eq!(days_owed(1, 30), MOST_DAYS);
        // A night's sleep from 22:00 to 06:00 crosses one midnight.
        let (before, after) = (86_400 * 20 + 22 * 3600, 86_400 * 21 + 6 * 3600);
        assert_eq!(days_owed(day_of(before), day_of(after)), 1);
        assert_eq!(daily(&hired) * days_owed(day_of(before), day_of(after)) as u32, 3_500);
    }

    #[test]
    fn save_lines_read_back_the_same() {
        let hired = [Some(2), None, Some(0)];
        let lines = lines_of(&hired, 20_441, true);
        assert_eq!(lines, vec!["g 1 3 # Private contractor".to_owned(), "g 3 1 # Doorman".to_owned(), "g paid 20441 1".to_owned()]);
        // modsave strips comments before the owners see the lines.
        let stripped: Vec<String> = lines.iter().map(|l| l.split('#').next().unwrap_or("").trim().to_owned()).collect();
        assert_eq!(parse_lines(&stripped), (hired, 20_441, true));
        assert!(lines_of(&[None, None, None], 5, false).is_empty());
        // Unknown slots and tiers are left out; other tags ignored.
        let odd = vec!["g 4 1".to_owned(), "g 2 9".to_owned(), "b 4d4a6161 1 15".to_owned(), "g 2 2".to_owned()];
        assert_eq!(parse_lines(&odd), ([None, Some(1), None], 0, false));
    }

    #[test]
    fn texts_follow_the_style() {
        let mut all: Vec<String> = TIERS.iter().map(|t| t.about.to_owned()).collect();
        all.extend(rows().into_iter().map(|e| e.name));
        all.extend([SUMMARY, tier_key(0), tier_key(1), tier_key(2), dismiss_key(0)].iter().filter_map(|&k| detail(k)).map(|d| d.2));
        for t in &all {
            assert!(!t.contains('!') && !t.to_lowercase().contains("please") && !t.to_lowercase().contains("successfully"), "{t}");
        }
        // Each tier's text names its weapon; the wage is a line of its own
        // under it, so the text does not repeat it (run 727's page gave it
        // twice).
        for t in &TIERS {
            assert!(!t.about.contains(&money(i64::from(t.wage()))), "{}", t.name);
            assert!(t.about.to_lowercase().contains(t.weapon), "{}", t.name);
        }
        // The rows' names fit the panel's 31 characters.
        for e in rows() {
            assert!(e.name.len() <= 31, "{}", e.name);
        }
    }
}
