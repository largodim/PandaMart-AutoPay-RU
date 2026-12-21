//! The mod's prompts and notices in the title's own look (HUD work,
//! 2026-12-11; notes in phone-mod\HUD.md). The title draws them itself:
//!
//! - A line that asks for a held Y ("Hold Y   Collect $8,336 from The
//!   Vault") becomes one of the title's own interaction prompts, of the kind
//!   its scripts put on rental cars (round Y glyph with its hold ring, the
//!   action in the title's font, its fade), on the player's own entity beside
//!   him. Once the title has taken it up (drawn bright) the title takes the
//!   hold of Y and its end counts as the held Y; before that a hold is larp's
//!   own, as with its panel (`settings::shop::set_door_title_y`).
//! - A line that only tells ("Entering Bayside Apartment.", "Collected $1,806
//!   from RON Car Wash - Salton") is shown on the title's objective line.
//!
//! Text the mod chooses reaches the title through the one form its text
//! natives read: a script value whose +0x18 holds an object whose vtable
//! slot 3, called (object, 1), gives a C string [D: FUN_142055010 /
//! FUN_14100b8b0]. The natives copy the string at once
//! (SET_INTERACTION_ACTION_TEXT -> FUN_1420f48d0, _SHOW_OBJECTIVE_TEXT ->
//! FUN_141504870), so the value lives on the stack for the call.
//!
//! Off with `LARP_SHOP_HUD=0`, and by itself when this is not build
//! 1794606036 or a native is not where it was: then larp's overlay panel
//! shows every line, as before.

use crate::modaddr::Addr;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use larp_hle::settings::shop as menu;

use crate::shop::call;
use crate::shopprompt::Source;

/// The PE time stamp of build 1794606036.
const BUILD: u32 = 0x6af7_83d4;

/// Natives (offsets from the image start) with their ids, which each
/// handler stores when the script VM asks for it: the build check looks
/// for the id in the handler's first bytes.
/// The 12-cell create the scripts use (definition; place; entity; offset;
/// four flags), not CREATE_INTERACTION_PROMPT_WITH_PARAMS (run 300).
const CREATE_PROMPT: (Addr, u64) = (Addr(0x450_4dd0), 0x4c94_1fa2_c856_14fe);
const ADD_PROMPT_FLAG: (Addr, u64) = (Addr(0x44f_bf20), 0xcd4e_da68_0309_0afb);
const ADD_ACTION_FLAG: (Addr, u64) = (Addr(0x44f_bf70), 0x4822_6a6b_6c29_437c);
/// The progress of a hold (type 3) action, 0 to 1 (FUN_144516dd0).
const PROGRESS: (Addr, u64) = (Addr(0x450_1100), 0xbf38_fe57_eee3_bfbe);
const GET_ACTION: (Addr, u64) = (Addr(0x44f_bfc0), 0xa484_b343_073a_bc02);
const SET_ACTION_TEXT: (Addr, u64) = (Addr(0x450_77b0), 0xda93_2cae_e92f_54fb);
const REMOVE_PROMPT: (Addr, u64) = (Addr(0x450_a780), 0xd00b_bc05_ba38_c563);
const SHOW_OBJECTIVE: (Addr, u64) = (Addr(0x44c_d4f0), 0xbb8c_275a_f34a_2e1e);
const PRINT_OBJECTIVE: (Addr, u64) = (Addr(0x44c_cca0), 0x2138_e9ff_1666_faad);
const CLEAR_OBJECTIVE: (Addr, u64) = (Addr(0x44b_c7a0), 0xd884_be07_200f_2be8);
/// GET_ID_OF_THIS_THREAD (no argument).
const THIS_THREAD: Addr = Addr(0x446_8ff0);
const GET_ENTITY_COORDS: Addr = Addr(0x3c0_9d00);
const NATIVES: [(Addr, u64); 10] = [CREATE_PROMPT, ADD_PROMPT_FLAG, ADD_ACTION_FLAG, PROGRESS, GET_ACTION, SET_ACTION_TEXT, REMOVE_PROMPT, SHOW_OBJECTIVE, PRINT_OBJECTIVE, CLEAR_OBJECTIVE];

#[cfg(target_os = "linux")]
use larp_loader::win::{GetCurrentProcess, ReadProcessMemory};
#[cfg(windows)]
unsafe extern "system" {
    fn GetCurrentProcess() -> isize;
    fn ReadProcessMemory(process: isize, at: usize, to: *mut u8, len: usize, read: *mut usize) -> i32;
}

/// `len` bytes at `at`, or none if any of them cannot be read.
pub(crate) fn read(at: usize, len: usize) -> Option<Vec<u8>> {
    if at < 0x1_0000 || at >> 47 != 0 || len == 0 || len > 0x2000 {
        return None;
    }
    let mut to = vec![0u8; len];
    let mut got = 0usize;
    // SAFETY: writes at most `len` bytes into `to`; fails, not faults, on
    // memory that cannot be read.
    let ok = unsafe { ReadProcessMemory(GetCurrentProcess(), at, to.as_mut_ptr(), len, &mut got) };
    (ok != 0 && got == len).then_some(to)
}

fn read_u32(at: usize) -> Option<u32> {
    read(at, 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// Why this image is not the one the offsets are for, if it is not.
fn build_check(image: usize) -> Result<(), String> {
    if read(image, 2).as_deref() != Some(b"MZ") {
        return Err("no image header".into());
    }
    let pe = read_u32(image + 0x3c).ok_or("no PE offset")? as usize;
    let stamp = read_u32(image + pe + 8).ok_or("no PE time stamp")?;
    // With the resolver on, the natives below are found by id in any build.
    if stamp != BUILD && !crate::modaddr::resolving() {
        return Err(format!("time stamp {stamp:#x}, not build 1794606036's {BUILD:#x}"));
    }
    for (rva, id) in NATIVES {
        let body = read(image + rva, 0x100).ok_or_else(|| format!("title+{rva:#x} cannot be read"))?;
        if !body.windows(8).any(|w| w == id.to_le_bytes()) {
            return Err(format!("title+{rva:#x} is not native {id:#018x}"));
        }
    }
    Ok(())
}

/// 0 not yet checked, 1 on, 2 off.
static STATE: AtomicU8 = AtomicU8::new(0);

/// A text the title's text natives read (see the module's comment).
#[repr(C)]
struct TextObject {
    vtable: *const TextFn,
    text: [u8; 512],
}

type TextFn = extern "win64" fn(*const TextObject, u32) -> *const u8;

extern "win64" fn text_of(object: *const TextObject, _flag: u32) -> *const u8 {
    // SAFETY: only ever called on a TextObject made by `with_text`, while
    // it lives (the title copies the string inside the native call).
    unsafe { (*object).text.as_ptr() }
}

extern "win64" fn no_text(_object: *const TextObject, _flag: u32) -> *const u8 {
    std::ptr::null()
}

/// Slot 3 gives the text; the others are never called by the paths used
/// (FUN_142055010 calls slot 3 only) and give nothing if they were.
static VTABLE: [TextFn; 8] = [no_text, no_text, no_text, text_of, no_text, no_text, no_text, no_text];

/// The script value: +0x18 holds the text object.
#[repr(C)]
struct TextValue {
    unused: [u64; 3],
    object: *const TextObject,
}

/// Calls `f` with a script value holding `text` (at most 511 bytes; cut at
/// a character boundary).
pub(crate) fn with_text<R>(text: &str, f: impl FnOnce(u64) -> R) -> R {
    let mut object = TextObject { vtable: VTABLE.as_ptr(), text: [0; 512] };
    let mut end = text.len().min(511);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    object.text[..end].copy_from_slice(&text.as_bytes()[..end]);
    // '~' starts the title's text markup (button icons, colours): never ours.
    for b in &mut object.text[..end] {
        if *b == b'~' {
            *b = b'-';
        }
    }
    let value = TextValue { unused: [0; 3], object: &object };
    f(&value as *const TextValue as u64)
}

/// The prompt the title shows for the mod now.
struct Shown {
    prompt: u32,
    action: u32,
    text: String,
    made: Instant,
    /// The title's hold of it ended (counted once until it falls back).
    held: bool,
    /// Last logged: whether the title had taken it up, progress in tenths.
    seen: (u32, u32),
    /// The progress last read, and when Y was last seen down.
    last: f32,
    y_seen: Option<Instant>,
}

struct Hud {
    image: usize,
    /// PLAYER_PED_ID's handler as it was (the hook's trampoline).
    original: usize,
    /// The line shopprompt.rs wants shown now, and whose it is.
    want: Option<(Source, String)>,
    shown: Option<Shown>,
    /// Our text on the objective line, and since when.
    told: Option<(String, Instant)>,
    /// The title's cached objective our text replaced, put back after.
    saved: Option<String>,
    /// The player's place at the last step, and when he last jumped.
    last_pos: Option<[f32; 3]>,
    settle: Option<Instant>,
    /// The last line kept off the objective line (logged once).
    refused: Option<String>,
    /// Whether a vehicle was within reach at the last check, and when.
    vehicle: Option<(Instant, bool)>,
}

static HUD: Mutex<Option<Hud>> = Mutex::new(None);

/// The action object of the prompt this layer shows now (0: none), for
/// shoprooms' check of the game's own prompts, which must not count ours.
static OWN_ACTION: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn own_action() -> usize {
    OWN_ACTION.load(Ordering::Relaxed)
}

/// When the player last jumped (a teleport, a door, a load), for shoprooms:
/// the game's prompts that come with an arrival are not ones at a fixture.
static LAST_JUMP: Mutex<Option<Instant>> = Mutex::new(None);

/// A put by the mod's tests (shoprooms' probes) counts as a jump.
pub(crate) fn note_jump() {
    *LAST_JUMP.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
}

pub(crate) fn since_jump() -> Option<Duration> {
    LAST_JUMP.lock().unwrap_or_else(|e| e.into_inner()).map(|t| t.elapsed())
}

/// The line of `src` (shopprompt.rs's winner) shows from now on; `None`:
/// no line. Called from shopprompt.rs whenever its winner or line changes.
pub(crate) fn want(line: Option<(Source, String)>) {
    let mut g = HUD.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(h) = g.as_mut() {
        h.want = line;
    }
}

/// Called on every call of the shop's PLAYER_PED_ID hook (a script thread,
/// inside a native call).
pub(crate) fn tick(image: usize, original: usize) {
    // The hook called again on this thread before this call ends does
    // nothing here. Runs 301 and 303 hung the title: the HUD called
    // PLAYER_PED_ID's hooked handler, so the whole hook ran again inside it,
    // and a line offered there waited for the HUD's own lock. The player's
    // ped now comes from the handler as it was (`original`), as the other
    // modules take it; this guard stays for any other way back in.
    thread_local!(static INSIDE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });
    if INSIDE.with(|i| i.replace(true)) {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Ordering::Relaxed) {
            tracing::info!("hud: the hook was called again from inside one of its natives; that call does nothing");
        }
        return;
    }
    tick_once(image, original);
    INSIDE.with(|i| i.set(false));
}

fn tick_once(image: usize, original: usize) {
    if STATE.load(Ordering::Relaxed) == 0 {
        let off = std::env::var("LARP_SHOP_HUD").as_deref() == Ok("0");
        let verdict = if off { Err("LARP_SHOP_HUD=0".to_owned()) } else { build_check(image) };
        match verdict {
            Ok(()) => {
                tracing::info!("hud: on: the title shows the mod's prompts and notices");
                *HUD.lock().unwrap_or_else(|e| e.into_inner()) = Some(Hud { image, original, want: None, shown: None, told: None, saved: None, last_pos: None, settle: None, refused: None, vehicle: None });
                STATE.store(1, Ordering::Relaxed);
            }
            Err(e) => {
                tracing::warn!("hud: off ({e}); larp's panel shows the mod's lines");
                STATE.store(2, Ordering::Relaxed);
                menu::set_door_native(false);
            }
        }
    }
    if STATE.load(Ordering::Relaxed) != 1 {
        return;
    }
    let mut g = HUD.lock().unwrap_or_else(|e| e.into_inner());
    let Some(h) = g.as_mut() else { return };
    // SAFETY: on the hook's script thread inside a native call; the
    // natives were checked to be where this build has them.
    unsafe { step(h) };
    drop(g);
    // SAFETY: as above.
    unsafe { crate::shophudprobe::tick(image, original) };
}

/// The prompt definition and action of the title's car-rental prompts (run
/// 300): a Y action with the title's text, a price in it ("Rent Emerus
/// ($3,000)"); the flags the title adds to them.
const DEFINITION: u64 = 0xaf7c_55a7;
const ACTION: u64 = 0x8646_6347;
const PROMPT_FLAG: u64 = 0xf98f_e819;
const ACTION_FLAGS: [u64; 7] = [0x2661_375d, 0x2eee_ad62, 0x3a2a_b99a, 0x82f8_d523, 0xc567_1ae9, 0x1e51_4b43, 0x46fe_161c];
const GET_ENTITY_HEADING: Addr = Addr(0x3c0_9ed0);
/// The HUD log object (FUN_145809fc0): the objective's text at +0x130 (512
/// bytes), whether it shows at +0x535 [D: FUN_141504870, FUN_141503450].
const HUD_LOG: Addr = Addr(0x9e2_4de8);

/// The prompt's place on the player: right, ahead, up (metres). Straight
/// ahead: the title takes up (draws bright, takes the hold of) a prompt
/// there (run 304 at Bump & Grind Coffee); one 0.55 m right and 0.5 m ahead
/// was drawn dim there and its hold never ran (runs 305 and 307).
const OFFSET: [f32; 3] = [0.0, 1.2, 0.9];
/// A move this far between two steps is a jump (teleport, load).
const JUMP: f32 = 15.0;
/// No prompt is made this soon after a jump, the world's start or the
/// title's last blank half second (its fade and load after a teleport,
/// `larp_gpu::frametimes::last_blank`): a prompt made in the blank is never
/// drawn (run 304), one made 4 s after a teleport, past the blank, is (run
/// 305). Run 308's frames: the blank lasted 2 s, from 1.5 s after the move.
const SETTLE: Duration = Duration::from_millis(1500);
/// A jump with no blank this long after it had none (a short move).
const NO_BLANK: Duration = Duration::from_secs(5);

// (GET_CLOSEST_VEHICLE 0x4a824c0 was used here until run 554; the vehicle
// check reads the title's vehicle pool now: shoprooms::vehicle_within.)
/// A vehicle this near the player keeps the title's prompt away (see
/// `vehicle_near`).
const VEHICLE_REACH: f32 = 8.0;
/// How often the vehicle check runs while a "Hold Y" line shows.
const VEHICLE_EVERY: Duration = Duration::from_millis(500);

/// How long the objective line shows a line that only tells.
const TOLD_MS: u64 = 5000;
/// A line that only tells is not taken off the objective line sooner.
const TOLD_LEAST: Duration = Duration::from_millis(2500);

/// The player's ped (2 cells), place and heading (radians).
///
/// # Safety
/// As `shop::call`.
unsafe fn player(image: usize, original: usize) -> ([u64; 2], [f32; 3], f32) {
    // SAFETY: by contract.
    unsafe {
        let me = call(original, &[]);
        let r = call(image + GET_ENTITY_COORDS, &[me[0], me[1], 1]);
        let pos = [f32::from_bits(r[0] as u32), f32::from_bits((r[0] >> 32) as u32), f32::from_bits(r[1] as u32)];
        let heading = f32::from_bits(call(image + GET_ENTITY_HEADING, &[me[0], me[1]])[0] as u32).to_radians();
        ([me[0], me[1]], pos, heading)
    }
}

/// The handle pool of prompts and actions (FUN_1408bc570).
const HANDLE_POOL: Addr = Addr(0x98f_84a0);

/// The object behind a prompt or action id, as FUN_1408bc570 finds it.
pub(crate) fn object(image: usize, id: u32) -> Option<usize> {
    if id.wrapping_add(1) <= 1 {
        return None;
    }
    let pool = read(image + HANDLE_POOL, 8).map(|b| u64::from_le_bytes(b.try_into().unwrap_or_default()))? as usize;
    let head = read(pool, 0x38)?;
    let u64_at = |o: usize| u64::from_le_bytes(head[o..o + 8].try_into().unwrap_or_default()) as usize;
    let u32_at = |o: usize| u32::from_le_bytes(head[o..o + 4].try_into().unwrap_or_default());
    let (base, stride, flags, mask) = (u64_at(0), u32_at(8) as usize, u64_at(0x28), u32_at(0x30));
    let slot = (id >> 8) as usize;
    let word = read(flags + slot * 4, 4).map(|b| u32::from_le_bytes(b.try_into().unwrap_or_default()))?;
    if !word & mask != 0 || (word ^ (id << 24)) & 0x7f00_0000 != 0 || base == 0 {
        return None;
    }
    read(base + 0x18 + slot * stride, 8).map(|b| u64::from_le_bytes(b.try_into().unwrap_or_default()) as usize).filter(|&o| o != 0)
}

/// Height of a place prompt over the place's ground point (chest height).
const PLACE_UP: f32 = 1.1;
/// A table's spot farther than this from the player is not his place.
const PLACE_NEAR: f32 = 5.0;

/// The place of the line of `src` where the player stands, at chest height:
/// a garage's door point (shopentry.rs WAYS `mark`), a mod home's door spot,
/// a business's or an operation's or a buyer's spot. None for a source with
/// no table, or no spot near.
fn place(src: Source, pos: [f32; 3]) -> Option<[f32; 3]> {
    let flat = |p: [f32; 3]| ((p[0] - pos[0]).powi(2) + (p[1] - pos[1]).powi(2)).sqrt();
    let near = |list: &mut dyn Iterator<Item = [f32; 3]>| list.filter(|p| flat(*p) < PLACE_NEAR).min_by(|a, b| flat(*a).total_cmp(&flat(*b)));
    let ground = match src {
        Source::Door => near(&mut crate::shopentry::WAYS.iter().flat_map(|w| {
            let d = w.door();
            // Leaving: the way out is where the player is put inside.
            let i = w.inside();
            let door = if w.made.is_some() { [d[0], d[1], d[2] - 0.5] } else { w.mark };
            [door, [i[0], i[1], i[2] - 0.5]]
        })),
        Source::IslandSafe => Some(crate::shoprooms::islandcouriers::SAFE),
        Source::Business => near(&mut crate::business::BUSINESSES.iter().map(|b| [b.spot[0], b.spot[1], b.spot[2]])),
        Source::Empire => near(&mut crate::shopempire::OPS.iter().map(|o| [o.spot[0], o.spot[1], o.spot[2]]).chain(crate::shopempire::SELL_POINTS.iter().map(|p| p.spot))),
        // A source added in another branch (a room's furniture): on the player.
        #[allow(unreachable_patterns)]
        _ => None,
    }?;
    Some([ground[0], ground[1], ground[2].max(pos[2] - 1.0) + PLACE_UP])
}

/// The objective's text now, and whether it shows.
fn objective(image: usize) -> Option<(String, bool)> {
    let at = read(image + HUD_LOG, 8).map(|b| u64::from_le_bytes(b.try_into().unwrap_or_default()))? as usize;
    let text = read(at + 0x130, 0x200)?;
    let end = text.iter().position(|&b| b == 0).unwrap_or(text.len());
    let shows = read(at + 0x535, 1)?[0] == 1;
    Some((String::from_utf8_lossy(&text[..end]).into_owned(), shows))
}

/// Whether the title shows an objective of its own now (not a line of the
/// mod's): most likely a mission's (shopguards.rs keeps the bodyguards away).
pub(crate) fn title_objective_shows(image: usize) -> bool {
    let Some((text, shows)) = objective(image) else { return false };
    // (The HUD busy: not counted, as ours.)
    let Ok(h) = HUD.try_lock() else { return false };
    let ours = h.as_ref().and_then(|h| h.told.as_ref()).is_some_and(|t| t.0 == text);
    shows && !ours && !text.is_empty()
}

/// What a line asks for: the text of a prompt (a "Hold Y" line) or of a
/// notice.
fn split(line: &str) -> (bool, &str) {
    match line.strip_prefix("Hold Y") {
        Some(rest) => (true, rest.trim()),
        None => (false, line.trim()),
    }
}

/// The words of the title's prompt for an action line: the verb and at
/// most what it acts on, as the title's own prompts ("USE SNAP GUN", "BREAK
/// OPEN"). Amounts, counts, distances and names stay out of it; the whole
/// line goes on the objective line beside it. One table for every source,
/// so their lines need no change:
///   "Enter <home>", "Leave <home>"            -> "Enter", "Leave"
///   "Collect $8,336 from The Vault"           -> "Collect takings"
///   "Stash $100,000", "Take $1,000,000"       -> "Stash cash", "Take cash"
///   "Load 30 bags of weed (up to $X ...)"     -> "Load weed"
///   "Sell the 24 pills here for $X (...)"     -> "Sell pills here"
///   "Sell 40 pills for $X (6.8 km from ...)"  -> "Sell pills"
///   a line of three words or fewer with no number ("Sleep and save",
///   "Work out") stays as it is.
pub(crate) fn short(action: &str) -> String {
    let words: Vec<&str> = action.split_whitespace().collect();
    let Some(&verb) = words.first() else { return String::new() };
    let rest = &words[1..];
    let numeric = |w: &str| w.starts_with('$') || w.chars().next().is_some_and(|c| c.is_ascii_digit());
    if matches!(verb, "Enter" | "Leave") {
        return verb.to_owned();
    }
    if words.len() <= 3 && !words.iter().any(|w| numeric(w)) {
        return action.trim().to_owned();
    }
    let money_first = rest.first().is_some_and(|w| w.starts_with('$'));
    match verb {
        "Collect" if money_first => return "Collect takings".to_owned(),
        "Stash" | "Take" if money_first => return format!("{verb} cash"),
        _ => {}
    }
    let mut kept: Vec<&str> = Vec::new();
    for &w in rest {
        let lower = w.to_ascii_lowercase();
        if w.starts_with('(') || matches!(lower.as_str(), "for" | "from" | "at" | "to") {
            break;
        }
        if numeric(w) || matches!(lower.as_str(), "the" | "a" | "an") {
            continue;
        }
        kept.push(w);
    }
    let here = kept.last() == Some(&"here");
    if here {
        kept.pop();
    }
    // A product of several words keeps its noun: "bags of weed" -> weed,
    // "half bricks of cocaine" -> cocaine.
    let mut out = verb.to_owned();
    if let Some(noun) = kept.last() {
        out.push(' ');
        out.push_str(noun);
    }
    if here {
        out.push_str(" here");
    }
    out
}

// A point prompt cannot be moved by changing its caption. Doors on
// opposite sides of a wall can be closer than the jump threshold.
fn reanchor_door(src: Source, previous: &str, next: &str) -> bool {
    matches!(src, Source::Door) && previous != next
}

/// # Safety
/// As `shop::call`.
unsafe fn remove(h: &mut Hud) {
    if let Some(s) = h.shown.take() {
        // SAFETY: by contract.
        unsafe { call(h.image + REMOVE_PROMPT.0, &[u64::from(s.prompt)]) };
        tracing::info!("hud: prompt {:#x} removed ({})", s.prompt, s.text);
    }
}

/// # Safety
/// As `shop::call`.
unsafe fn step(h: &mut Hud) {
    let image = h.image;
    // Made, changed and removed on one long-lived script thread, the blips'
    // host (shopmap.rs): a script's things may go when its script ends.
    // SAFETY: by contract; a native with no argument.
    let thread = unsafe { call(image + THIS_THREAD, &[]) }[0] as u32;
    if crate::shopmap::host() != Some(thread) {
        return;
    }
    let want = h.want.clone();
    let mut native = false;
    let mut title_y = false;
    // SAFETY: by contract, throughout.
    unsafe {
        let (me, pos, _) = player(image, h.original);
        // A jump (a teleport, a load) puts the world in a load for some
        // seconds; a prompt made then is not drawn, or is taken up only at a
        // second press (runs 304, 305). Watched on every step, line or none.
        if h.last_pos.is_some_and(|p| ((p[0] - pos[0]).powi(2) + (p[1] - pos[1]).powi(2)).sqrt() > JUMP) {
            h.settle = Some(Instant::now());
            *LAST_JUMP.lock().unwrap_or_else(|e| e.into_inner()) = h.settle;
            remove(h);
        }
        h.last_pos = Some(pos);
        let hold_line = want.as_ref().is_some_and(|(_, line)| split(line).0);
        let near = hold_line && vehicle_near(h, pos);
        match want.as_ref().map(|(src, line)| (*src, split(line))) {
            // A vehicle within reach: the title gives a tap of Y to a prompt
            // it has taken up (run 505: a 150 ms tap ran the hold ring to
            // 0.19) and not to getting in. There larp's panel shows the line,
            // larp holds Y back and gives a tap to the title (run 504: such a
            // tap put him into a car 3 m away), as before the HUD.
            // The game's generic vehicle prompt can claim Y for an unrelated
            // car in traffic. Keep the pickup hold in the shared phone input
            // handler, even when the driver is a few metres beyond that car.
            Some((Source::Ride | Source::Chauffeur | Source::ArmsDealer, (true, _))) => {
                remove(h);
                if let Some((_, line)) = &want {
                    native = tell(h, line);
                }
            }
            // A moving lift prompt can repeatedly leave the title's hold ring
            // during one press. Use the same continuous hold as ride pickups.
            Some((Source::Yacht, (true, text))) if crate::shoprooms::cruise::moving_lift(text) => {
                remove(h);
                if let Some((_, line)) = &want {
                    native = tell(h, line);
                }
            }
            Some((_, (true, _))) if near => remove(h),
            Some((src, (true, text))) => {
                // Gone with its script, a load or the title's own clean-up.
                if h.shown.as_ref().is_some_and(|s| object(image, s.action).is_none()) {
                    tracing::info!("hud: prompt {:#x} is gone; made again", h.shown.as_ref().map_or(0, |s| s.prompt));
                    h.shown = None;
                }
                if h.shown.as_ref().is_some_and(|s| reanchor_door(src, &s.text, text)) {
                    remove(h);
                }
                // After a jump the title's blank comes ~2 s later and lasts
                // ~2 s (runs 308, 310: one draw a frame w7.8-w10 after a move
                // at w6); run 310's prompt made at w8.1, inside it. So: wait
                // for a blank after the jump and SETTLE past its end, or 5 s
                // with none.
                let blank = menu::last_blank();
                let settled = menu::world_ms().is_some_and(|w| w > 5000)
                    && blank.is_none_or(|b| b.elapsed() >= SETTLE)
                    && h.settle.is_none_or(|jump| match blank {
                        Some(b) if b > jump => b.elapsed() >= SETTLE,
                        _ => jump.elapsed() >= NO_BLANK,
                    });
                // A new exit must not consume the trailing hold that opened
                // the entrance. The next press starts with a fresh action.
                let settled = settled && !(matches!(src, Source::Door) && menu::y_down());
                if h.shown.is_none() && settled {
                    // At the place (the door, the counter, the buyer: the spot
                    // the source's table gives, at chest height): a point
                    // prompt is drawn where its point lands on screen (run 304),
                    // so the player standing there always has it beside him.
                    // A line from a source with no table (a room's bed or
                    // stash in the interiors branch) goes on the player's own
                    // entity, ahead of him (OFFSET), as the title's rental
                    // prompts sit on their cars (run 300).
                    let at = place(src, pos);
                    let cells = match at {
                        Some(p) => [DEFINITION, u64::from(p[0].to_bits()) | u64::from(p[1].to_bits()) << 32, u64::from(p[2].to_bits()), 0, 0, 0, 0, 1, 0, 0, 0, 0],
                        None => {
                            let off_xy = u64::from(OFFSET[0].to_bits()) | u64::from(OFFSET[1].to_bits()) << 32;
                            [DEFINITION, 0, 0, me[0], me[1], off_xy, u64::from(OFFSET[2].to_bits()), 1, 0, 0, 0, 0]
                        }
                    };
                    let prompt = call(image + CREATE_PROMPT.0, &cells)[0] as u32;
                    if prompt != 0 {
                        call(image + ADD_PROMPT_FLAG.0, &[u64::from(prompt), PROMPT_FLAG]);
                        let action = call(image + GET_ACTION.0, &[u64::from(prompt), ACTION])[0] as u32;
                        with_text(&larp_i18n::tr(&short(text)), |v| call(image + SET_ACTION_TEXT.0, &[u64::from(action), v]));
                        for f in ACTION_FLAGS {
                            call(image + ADD_ACTION_FLAG.0, &[u64::from(action), f]);
                        }
                        match at {
                            Some(p) => tracing::info!("hud: prompt {prompt:#x} action {action:#x} at the place ({:.2} {:.2} {:.2}), the player at ({:.2} {:.2} {:.2}): {}", p[0], p[1], p[2], pos[0], pos[1], pos[2], short(text)),
                            None => tracing::info!("hud: prompt {prompt:#x} action {action:#x} on the player at ({:.2} {:.2} {:.2}): {}", pos[0], pos[1], pos[2], short(text)),
                        }
                        h.shown = Some(Shown { prompt, action, text: text.to_owned(), made: Instant::now(), held: false, seen: (0, 0), last: 0.0, y_seen: None });
                    } else {
                        tracing::warn!("hud: the title made no prompt for {text}");
                    }
                }
                // While the world settles no prompt is drawn and none of
                // larp's panel either (run 308 showed the panel for those
                // 10 s); a hold then is larp's own, as before.
                if h.shown.is_none() && !settled {
                    native = true;
                }
                if let Some(s) = h.shown.as_mut() {
                    if s.text != text {
                        if short(&s.text) != short(text) {
                            with_text(&larp_i18n::tr(&short(text)), |v| call(image + SET_ACTION_TEXT.0, &[u64::from(s.action), v]));
                        }
                        s.text = text.to_owned();
                    }

                    // The title's hold ring: a hold that reached its end
                    // counts once, as larp's held Y did. Progress is read from
                    // the hold control of the ped the action is with (+0x1f0,
                    // set while the title shows it) [D: FUN_144516f10].
                    let progress = f32::from_bits(call(image + PROGRESS.0, &[u64::from(s.action)])[0] as u32);
                    let with = object(image, s.action).and_then(|o| read(o + 0x1f0, 8)).map_or(0, |b| u64::from_le_bytes(b.try_into().unwrap_or_default()));
                    // Taken up by the title (drawn bright, run 304): its hold
                    // counts. Not taken up (drawn dim, runs 305/307): a press
                    // that starts then is larp's own hold, as with its panel.
                    title_y = with != 0;
                    let seen = (u32::from(with != 0), (progress.max(0.0) * 10.0) as u32);
                    if seen != s.seen {
                        tracing::info!("hud: prompt {:#x}: {} the title's, progress {progress:.2}", s.prompt, if with != 0 { "taken up as" } else { "not" });
                        s.seen = seen;
                    }
                    // The title puts the progress back to 0 the moment a hold
                    // ends, often between two of our reads (run 305: 0.95,
                    // then 0.00 with Y still down). A fall from 0.75 or more
                    // to under 0.2 while Y is still down (or was a moment ago)
                    // is the end; a let-go before the end is Y up.
                    let ended = progress >= 0.999 || (s.last >= 0.75 && progress < 0.2 && (menu::y_down() || s.y_seen.is_some_and(|t| t.elapsed() < Duration::from_millis(60))));
                    if menu::y_down() {
                        s.y_seen = Some(Instant::now());
                    }
                    if ended && !s.held {
                        s.held = true;
                        tracing::info!("hud: the title's hold ended at {} ({} ms after the prompt came; progress {:.2} then {progress:.2})", s.text, s.made.elapsed().as_millis(), s.last);
                        menu::press_door_native();
                    } else if progress < 0.5 && !menu::y_down() {
                        s.held = false;
                    }
                    s.last = progress;
                    native = true;
                }
                // The whole line (its amount, count, place) beside the short
                // prompt, on the objective line, kept up to date.
                if h.shown.is_some() && short(text) != text {
                    tell(h, text);
                }
            }
            Some((_, (false, text))) => {
                remove(h);
                native = tell(h, text);
            }
            None => {
                remove(h);
                untell(h, false);
            }
        }
    }
    menu::set_door_title_y(title_y);
    menu::set_door_native(native);
    OWN_ACTION.store(h.shown.as_ref().and_then(|s| object(image, s.action)).unwrap_or(0), Ordering::Relaxed);
}

/// Whether a vehicle is within `VEHICLE_REACH` of the player (checked every
/// `VEHICLE_EVERY`; a change is logged).
///
/// # Safety
/// As `shop::call`.
unsafe fn vehicle_near(h: &mut Hud, pos: [f32; 3]) -> bool {
    if let Some((at, near)) = h.vehicle {
        if at.elapsed() < VEHICLE_EVERY {
            return near;
        }
    }
    // From the title's vehicle pool, not GET_CLOSEST_VEHICLE (run 554: the
    // title crashed inside that native beside parked motorcycles).
    let near = crate::shoprooms::vehicle_within(h.image, pos, VEHICLE_REACH).unwrap_or(false);
    if h.vehicle.is_none_or(|(_, was)| was != near) {
        if near {
            tracing::info!("hud: a vehicle within {VEHICLE_REACH} m: the line goes on larp's panel, a tap of Y goes to the title");
        } else {
            tracing::info!("hud: no vehicle within {VEHICLE_REACH} m: the title's prompt shows the line");
        }
    }
    h.vehicle = Some((Instant::now(), near));
    near
}

/// The line as the title shows it: a notice through the catalogue, a lift
/// prompt through the same table. The English line stays the key.
fn shown(text: &str) -> String {
    let translated = match text.strip_prefix("Hold Y") {
        Some(rest) => {
            let line = format!("Hold Y   {}", rest.trim());
            let tr = larp_i18n::tr(&line);
            if tr == line { text.to_owned() } else { tr }
        }
        None => larp_i18n::tr(text),
    };
    menu::pc_hint(&translated)
}

// Keep the dealer's directions and all counter pages visible while the
// player reads them. One-off notices from other sources still fade.
fn refresh_due(src: Source, line: &str, age: Duration) -> bool {
    (src == Source::ArmsDealer || line.starts_with("Hold Y"))
        && age >= Duration::from_millis(TOLD_MS - 1000)
}

/// A line that only tells goes on the title's objective line, unless the
/// title shows an objective of its own now: then larp's panel shows it.
///
/// # Safety
/// As `shop::call`.
unsafe fn tell(h: &mut Hud, text: &str) -> bool {
    let image = h.image;
    let translated = shown(text);
    if h.told.as_ref().is_some_and(|(previous, since)| {
        previous == &translated
            && !h.want.as_ref().is_some_and(|(src, _)| refresh_due(*src, text, since.elapsed()))
    }) {
        return true;
    }
    let text = translated.as_str();
    let Some((now, shows)) = objective(image) else { return false };
    let ours = h.told.as_ref().is_some_and(|t| t.0 == now);
    if shows && !ours && !now.is_empty() {
        if h.refused.as_deref() != Some(text) {
            tracing::info!("hud: the title's objective shows ({now}); not replaced by {text}");
            h.refused = Some(text.to_owned());
        }
        return false;
    }
    h.refused = None;
    // SAFETY: by contract.
    unsafe {
        with_text(text, |v| call(image + SHOW_OBJECTIVE.0, &[v]));
        call(image + PRINT_OBJECTIVE.0, &[TOLD_MS]);
    }
    // The title's cached objective (a mission's) is put back when ours is done.
    let saved = if ours { h.saved.take() } else { Some(now).filter(|t| !t.is_empty()) };
    h.saved = saved;
    tracing::info!("hud: objective line: {text}");
    h.told = Some((text.to_owned(), Instant::now()));
    true
}

/// The objective line's text of ours goes (once shown long enough, or
/// `now`), and the title's own cached objective comes back unseen.
///
/// # Safety
/// As `shop::call`.
unsafe fn untell(h: &mut Hud, now: bool) {
    let Some((text, since)) = h.told.as_ref() else { return };
    if !now && since.elapsed() < TOLD_LEAST {
        return;
    }
    let image = h.image;
    let Some((cached, shows)) = objective(image) else { return };
    if cached == *text {
        // SAFETY: by contract.
        unsafe {
            match h.saved.take() {
                // Put back while ours no longer shows, so it is not printed.
                Some(saved) if !shows => with_text(&saved, |v| call(image + SHOW_OBJECTIVE.0, &[v])),
                Some(saved) => {
                    h.saved = Some(saved);
                    return;
                }
                None => call(image + CLEAR_OBJECTIVE.0, &[]),
            };
        }
    }
    h.told = None;
}

/// The name of a home the mod makes (shopentry.rs WAYS with a room of its
/// own), for its map blip.
pub(crate) fn home_name(key: u32) -> Option<&'static str> {
    crate::shopentry::WAYS.iter().find(|w| w.key == key && crate::shopentry::is_home(w)).map(|w| w.name)
}

/// Native 0x44bc6e0 (id 0x6d506409f43f5177): a blip and a text; it stores
/// the text in the blip's label holder (+0x130: +8 the string, +0x10 its
/// hash) [D: FUN_1444f85e0, FUN_140c1b770; the holder is the one
/// _SET_BLIP_LABEL_KEY fills].
const NAME_BLIP: (Addr, u64) = (Addr(0x44b_c6e0), 0x6d50_6409_f43f_5177);

/// Gives blip `handle` the name `name` (on the script thread that made it).
///
/// # Safety
/// As `shop::call`; `handle` a blip this thread made.
pub(crate) unsafe fn name_blip(image: usize, handle: u32, name: &str) {
    static CHECKED: AtomicU8 = AtomicU8::new(0);
    if CHECKED.load(Ordering::Relaxed) == 0 {
        let ok = read(image + NAME_BLIP.0, 0x100).is_some_and(|b| b.windows(8).any(|w| w == NAME_BLIP.1.to_le_bytes()));
        CHECKED.store(if ok { 1 } else { 2 }, Ordering::Relaxed);
        if !ok {
            tracing::warn!("hud: title+{:#x} is not the blip-name native; blips keep no name", NAME_BLIP.0);
        }
    }
    if CHECKED.load(Ordering::Relaxed) != 1 {
        return;
    }
    // SAFETY: by contract; the handler was checked.
    with_text(name, |v| unsafe { call(image + NAME_BLIP.0, &[u64::from(handle), v]) });
    tracing::info!("hud: blip {handle:#x} named {name}");
}

#[cfg(test)]
mod tests {
    use super::{Duration, Source, TOLD_MS, place, reanchor_door, refresh_due, short};

    #[test]
    fn dealer_pages_refresh_before_fading_without_repeating_other_notices() {
        let due = Duration::from_millis(TOLD_MS - 1000);
        for line in ["Meet the dealer at the cab.   8 m", "A  Browse", "A  Review", "A  Buy for $450"] {
            assert!(!refresh_due(Source::ArmsDealer, line, due - Duration::from_millis(1)));
            assert!(refresh_due(Source::ArmsDealer, line, due));
        }
        assert!(refresh_due(Source::Ride, "Hold Y   Board", due));
        assert!(!refresh_due(Source::Business, "Collected $1,806", due + due));
    }

    #[test]
    fn east_grace_recreates_the_prompt_inside_even_after_a_short_move() {
        let front = [-1419.24, 2987.90, 14.88];
        let inside = [-1419.24, 2991.40, 14.89];
        let enter = "Enter East Grace House";
        let leave = "Leave East Grace House";
        assert!(reanchor_door(Source::Door, enter, leave));
        assert!(reanchor_door(Source::Door, leave, enter));
        assert!(!reanchor_door(Source::Door, leave, leave));
        assert!(!reanchor_door(Source::Business, "Collect $5", "Collect $6"));
        assert_eq!(place(Source::Door, front).unwrap()[1], front[1]);
        assert_eq!(place(Source::Door, inside).unwrap()[1], inside[1]);
    }

    /// Every action line the sources offer (phone-mod, the interiors branch's
    /// home and stash lines) and its prompt words.
    #[test]
    fn prompt_words() {
        for (line, words) in [
            ("Enter Vice Seven Condo", "Enter"),
            ("Leave Pegassi Penthouse", "Leave"),
            ("Collect $8,336 from The Vault", "Collect takings"),
            ("Stash $100,000", "Stash cash"),
            ("Take $1,000,000", "Take cash"),
            ("Load 10 pills (up to $3,535 at a buyer)", "Load pills"),
            ("Load 30 bags of weed (up to $14,000 at a buyer)", "Load weed"),
            ("Load 45 half bricks of cocaine (up to $52,014 at a buyer)", "Load cocaine"),
            ("Sell the 24 pills here for $3,600 (a buyer pays up to $8,485)", "Sell pills here"),
            ("Sell 40 pills for $10,901 (6.8 km from Sunrise RV Park Trailer)", "Sell pills"),
            ("Sell 80 bags of ecstasy for $88,585 (2.1 km from Farm Fix Lab)", "Sell ecstasy"),
            ("Sell the 1 kilo of cocaine here for $798 (a buyer pays up to $1,777)", "Sell cocaine here"),
            ("Sell your load for $1,808 (3 pills and 1 kilo of cocaine)", "Sell load"),
            ("Sell your load here for $1,248 (3 pills and 1 kilo of cocaine; a buyer pays up to $1,808)", "Sell load here"),
            ("Take a Stash Bag for the pills", "Take Bag"),
            ("Sleep", "Sleep"),
            ("Sleep and save", "Sleep and save"),
            ("Work out", "Work out"),
            ("Eat", "Eat"),
        ] {
            assert_eq!(short(line), words, "{line}");
        }
    }
}
