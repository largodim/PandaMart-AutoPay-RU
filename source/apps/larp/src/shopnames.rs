//! The shop's rows get the names the title's own text gives its items.
//!
//! Route (build 1794606036, offsets from the image start; Ghidra batch
//! pm57 and the listings beside it):
//! 1. An item's labels, from the item database's localisation table:
//!    `_ITEMDATABASE_LOCALIZATION_GET_NUM_LABEL_TYPES` (0x3e8e100: key, 0),
//!    `_GET_TYPE` (0x3e8e1c0: key, index, 0), `_GET_NUM_VALUES` (0x3e8e160:
//!    key, type, 0) and `_GET_VALUE` (0x3e8e220: key, type, index, 0), which
//!    gives a label hash.
//! 2. A label hash's text, as native 0x2383CE86E9D52467 (0x37589b0) makes it
//!    but without its script object: under the script command lock
//!    (`image+0xaad44e0`; 0x4b40 takes it, 0x4d9dab0 gives it back),
//!    0x3756d50(holder, hint, label, null, 0, 0, null) puts a pooled,
//!    counted label string at holder+8 (vtable `image+0x6501920`; an unset
//!    hint makes it search every loaded text block). The vtable's slot 3,
//!    0x100b8d0(string, 0), gives its text: a C string the text block keeps,
//!    or null when no loaded block has the label. 0x11e2830 gives the count
//!    back (the string goes back to its pool at zero).
//!
//! Which label is the name, as the title's own code picks it (FUN_14308a310,
//! FUN_143061ef0 with its flag set; pm58): the first value of type
//! 0x00dca6e6 (`label_type_alt_name`) when not zero, else the first of
//! 0x73186832 (`label_type_label`), else the item's key itself. Here a label
//! counts only when it has text; then any other type's first text, then
//! item info cell 4 (a guess). Every candidate is logged
//! (`shop names detail:`). A row keeps its own name when nothing is found.
//! `LARP_SHOP_NAMES=0` turns this off; `LARP_SHOP_NAMES_LABELS=<hex>,...`
//! logs those labels' text (a probe).

use crate::modaddr::Addr;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

use larp_hle::settings::shop as menu;

const NUM_TYPES: Addr = Addr(0x3e8_e100);
const NUM_VALUES: Addr = Addr(0x3e8_e160);
const GET_TYPE: Addr = Addr(0x3e8_e1c0);
const GET_VALUE: Addr = Addr(0x3e8_e220);
const ITEM_INFO: Addr = Addr(0x3e8_cf10);
const LOCK: Addr = Addr(0x4b40);
const UNLOCK: Addr = Addr(0x4d9_dab0);
const COMMAND_LOCK: Addr = Addr(0xaad_44e0);
const MAKE: Addr = Addr(0x375_6d50);
const GET_TEXT: Addr = Addr(0x100_b8d0);
const RELEASE: Addr = Addr(0x11e_2830);
const LABEL_VTABLE: Addr = Addr(0x650_1920);
/// A text-block hint that names no block: every loaded block is searched.
const NO_HINT: u64 = 0xffff_ffff_0000_0000;
/// The PE time stamp of build 1794606036.
const BUILD: u32 = 0x6af7_83d4;

/// The first bytes of the functions called directly (not natives): this
/// build's, checked before the first call.
const PROLOGUES: [(Addr, &[u8]); 5] = [
    (LOCK, &[0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x28]),
    (UNLOCK, &[0x48, 0x8b, 0x01, 0xff, 0x49, 0x10]),
    (MAKE, &[0x56, 0x57, 0x48, 0x83, 0xec, 0x48, 0x48, 0x89, 0xce]),
    (GET_TEXT, &[0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x20]),
    (RELEASE, &[0x56, 0x48, 0x83, 0xec, 0x20, 0x48, 0x89, 0xce]),
];

/// The label types the title's code takes a name from, in its order
/// (constants in FUN_14308a310 / FUN_143061ef0; the names are the strings
/// whose hashes they are).
const ALT_NAME: u32 = 0x00dc_a6e6;
const LABEL: u32 = 0x7318_6832;
/// A third type seen in run 89: the item's specific name ("Del Rio Boulevard
/// Garage" where the label is only "Garage"; the same as the label for vehicles).
const SPECIFIC: u32 = 0x1e32_a1bb;
const _: () = assert!(ALT_NAME == joaat(b"label_type_alt_name") && LABEL == joaat(b"label_type_label"));

/// The first try this long after the first call, then one every
/// `PERIOD_MS`, at most `PER_TICK` items each, for at most `MAX_PASSES`
/// passes over the list.
/// (Few items per call: each label lookup scans the title's pool of label
/// strings while the script thread waits.)
const START_MS: u64 = 20_000;
const PERIOD_MS: u64 = 2_000;
const PER_TICK: usize = 16;
const MAX_PASSES: u32 = 20;
/// Longest name the menu's row shows (its value column starts 32 on).
const MAX_SHOWN: usize = 31;

const fn joaat(name: &[u8]) -> u32 {
    let mut h: u32 = 0;
    let mut i = 0;
    while i < name.len() {
        h = h.wrapping_add(name[i].to_ascii_lowercase() as u32);
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
        i += 1;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h.wrapping_add(h << 15)
}

#[cfg(target_os = "linux")]
use larp_loader::win::{GetCurrentProcess, ReadProcessMemory};
#[cfg(windows)]
unsafe extern "system" {
    fn GetCurrentProcess() -> isize;
    fn ReadProcessMemory(process: isize, at: usize, to: *mut u8, len: usize, read: *mut usize) -> i32;
}

/// `len` bytes at `at`, or none if any of them cannot be read.
fn read(at: usize, len: usize) -> Option<Vec<u8>> {
    if at < 0x1_0000 || at >> 47 != 0 || len == 0 || len > 0x1000 {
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

fn read_u64(at: usize) -> Option<u64> {
    read(at, 8).map(|b| u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
}

/// The C string at `at`, at most `cap` bytes of it (never reading past a
/// readable page), or none if its first byte cannot be read.
fn c_string(at: usize, cap: usize) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    while out.len() < cap {
        let from = at + out.len();
        let len = (0x1000 - (from & 0xfff)).min(32).min(cap - out.len());
        let Some(chunk) = read(from, len) else {
            return (!out.is_empty()).then_some(out);
        };
        match chunk.iter().position(|b| *b == 0) {
            Some(end) => {
                out.extend_from_slice(&chunk[..end]);
                return Some(out);
            }
            None => out.extend_from_slice(&chunk),
        }
    }
    Some(out)
}

/// Why this build is not the one the offsets are for, if it is not.
pub(crate) fn build_check(image: usize) -> Result<(), String> {
    if read(image, 2).as_deref() != Some(b"MZ") {
        return Err("no image header".into());
    }
    let pe = read_u32(image + 0x3c).ok_or("no PE offset")? as usize;
    let stamp = read_u32(image + pe + 8).ok_or("no PE time stamp")?;
    if stamp != BUILD && !crate::modaddr::resolving() {
        return Err(format!("time stamp {stamp:#x}, not build 1794606036's {BUILD:#x}"));
    }
    // With the native trace on, the lock's first bytes are its detour
    // (nativetrace.rs), which takes the lock as before (run 90).
    let traced = std::env::var_os("LARP_NATIVE_TRACE").is_some();
    for (rva, bytes) in PROLOGUES {
        if rva == LOCK && traced {
            continue;
        }
        if read(image + rva, bytes.len()).as_deref() != Some(bytes) {
            return Err(format!("title+{rva:#x} does not start as expected"));
        }
    }
    if read_u64(image + LABEL_VTABLE + 0x18) != Some((image + GET_TEXT) as u64) {
        return Err("the label string's vtable is not as expected".into());
    }
    Ok(())
}

/// What a native handler is given (as in `shop.rs`).
#[repr(C)]
struct Context {
    args: *mut u64,
    results: *mut u64,
    argc: i32,
    reserved: u32,
}

/// The first result cell of the native handler at `at` called with `args`
/// (at most 8).
///
/// # Safety
/// On a script thread of the title, inside a native call; `at` is a native
/// handler of this build and `args` are what it takes.
unsafe fn native(at: usize, args: &[u64]) -> u64 {
    if at < 0x1_0000 {
        return 0;
    }
    let mut cells = [0u64; 8];
    cells[..args.len()].copy_from_slice(args);
    let mut results = [0u64; 4];
    let mut context = Context { args: cells.as_mut_ptr(), results: results.as_mut_ptr(), argc: args.len() as i32, reserved: 0 };
    // SAFETY: by contract.
    let handler: extern "win64" fn(*mut Context) = unsafe { std::mem::transmute(at) };
    handler(&mut context);
    results[0]
}

/// Set when a label string was not what this build makes: no more calls.
static WRONG: AtomicBool = AtomicBool::new(false);

/// The text the title's loaded text gives `label`, as bytes (UTF-8 by all
/// signs; not checked), or none.
///
/// # Safety
/// As [`native`], and `build_check(image)` passed.
pub(crate) unsafe fn text_of(image: usize, label: u32) -> Option<Vec<u8>> {
    if label == 0 || WRONG.load(Ordering::Relaxed) {
        return None;
    }
    type Lock = unsafe extern "win64" fn(usize);
    type Make = unsafe extern "win64" fn(*mut u64, u64, u32, *const u8, u8, i32, *const u8) -> u8;
    type GetText = unsafe extern "win64" fn(usize, u8) -> usize;
    type Release = unsafe extern "win64" fn(usize);
    // SAFETY: functions of this build with these shapes (build_check).
    let (lock, unlock, make, get_text, release) = unsafe {
        (
            std::mem::transmute::<usize, Lock>(image + LOCK),
            std::mem::transmute::<usize, Lock>(image + UNLOCK),
            std::mem::transmute::<usize, Make>(image + MAKE),
            std::mem::transmute::<usize, GetText>(image + GET_TEXT),
            std::mem::transmute::<usize, Release>(image + RELEASE),
        )
    };
    let mut holder = [0u64; 2];
    // SAFETY: what native 0x37589b0 does on a script thread: the command
    // lock, the pooled label string made into holder+8 (only that cell is
    // read and written), the lock given back.
    unsafe {
        lock(image + COMMAND_LOCK);
        make(holder.as_mut_ptr(), NO_HINT, label, std::ptr::null(), 0, 0, std::ptr::null());
        unlock(image + COMMAND_LOCK);
    }
    let string = holder[1] as usize;
    if string == 0 {
        return None;
    }
    if !string.is_multiple_of(8) || read_u64(string) != Some((image + LABEL_VTABLE) as u64) || read(string, 0x30).is_none() {
        // Not the object this build makes: left alone, and no more calls.
        WRONG.store(true, Ordering::Relaxed);
        tracing::warn!("shop names summary: label {label:#010x} gave {string:#x}, not a label string of this build; names stop here");
        return None;
    }
    // SAFETY: a label string of this build, counted for us: its text (null
    // when there is none), then our count given back.
    unsafe {
        let text = get_text(string, 0);
        let bytes = if text == 0 { None } else { c_string(text, 192) };
        release(string);
        bytes.filter(|b| !b.is_empty())
    }
}

/// `raw` as the menu's font can draw it: markup (`~x~`, `<x>`) left out,
/// common accented letters and quotes made plain, other characters left
/// out, spaces collapsed.
pub(crate) fn plain(raw: &[u8]) -> String {
    let text = String::from_utf8_lossy(raw);
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        i += 1;
        let close = match c {
            '~' => Some('~'),
            '<' => Some('>'),
            _ => None,
        };
        if let Some(n) = close.and_then(|close| chars[i..].iter().take(32).position(|x| *x == close)) {
            i += n + 1;
            continue;
        }
        let mapped: &str = match c {
            ' '..='~' => {
                out.push(c);
                continue;
            }
            c if c.is_whitespace() => " ",
            '\u{2018}' | '\u{2019}' | '\u{00b4}' => "'",
            '\u{201c}' | '\u{201d}' => "\"",
            '\u{2013}' | '\u{2014}' | '\u{2212}' => "-",
            '\u{2026}' => "...",
            '\u{c0}'..='\u{c5}' => "A",
            '\u{e0}'..='\u{e5}' => "a",
            '\u{c6}' => "AE",
            '\u{e6}' => "ae",
            '\u{c7}' => "C",
            '\u{e7}' => "c",
            '\u{c8}'..='\u{cb}' => "E",
            '\u{e8}'..='\u{eb}' => "e",
            '\u{cc}'..='\u{cf}' => "I",
            '\u{ec}'..='\u{ef}' => "i",
            '\u{d1}' => "N",
            '\u{f1}' => "n",
            '\u{d2}'..='\u{d6}' | '\u{d8}' => "O",
            '\u{f2}'..='\u{f6}' | '\u{f8}' => "o",
            '\u{d9}'..='\u{dc}' => "U",
            '\u{f9}'..='\u{fc}' => "u",
            '\u{dd}' => "Y",
            '\u{fd}' | '\u{ff}' => "y",
            '\u{df}' => "ss",
            _ => "",
        };
        out.push_str(mapped);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// At most `max` characters of `s` (all ASCII after [`plain`]).
fn cut(s: &str, max: usize) -> String {
    s.chars().take(max).collect::<String>().trim_end().to_owned()
}

/// `Candidate::type_index` of the item's key tried as a label, and of item
/// info cell 4.
const KEY_AS_LABEL: u32 = u32::MAX - 1;
const INFO_CELL_4: u32 = u32::MAX;

/// One label of an item and its text.
pub(crate) struct Candidate {
    /// Index of the label type, or [`KEY_AS_LABEL`] / [`INFO_CELL_4`].
    pub(crate) type_index: u32,
    pub(crate) kind: u32,
    pub(crate) value_index: u32,
    pub(crate) label: u32,
    pub(crate) text: Option<String>,
}

/// An item's labels with their texts, and the name taken from them.
///
/// # Safety
/// As [`text_of`].
pub(crate) unsafe fn item_name(image: usize, key: u32) -> (Option<String>, u32, Vec<Candidate>) {
    let k = u64::from(key);
    // SAFETY: by contract; the four natives only read the database.
    let types = (unsafe { native(image + NUM_TYPES, &[k, 0]) } as u32 & 0xffff).min(12);
    let mut found = Vec::new();
    for t in 0..types {
        // SAFETY: as above.
        let kind = unsafe { native(image + GET_TYPE, &[k, u64::from(t), 0]) } as u32;
        // SAFETY: as above.
        let values = (unsafe { native(image + NUM_VALUES, &[k, u64::from(kind), 0]) } as u32 & 0xffff).min(6);
        for v in 0..values {
            // SAFETY: as above.
            let label = unsafe { native(image + GET_VALUE, &[k, u64::from(kind), u64::from(v), 0]) } as u32;
            // SAFETY: as above.
            let text = unsafe { text_of(image, label) }.map(|b| plain(&b)).filter(|s| !s.is_empty());
            found.push(Candidate { type_index: t, kind, value_index: v, label, text });
        }
    }
    // The title's order: alt name, label (first values); then any type's
    // first text, unless it is long (more like a description) and a short
    // one exists.
    let first_of = |kind: u32| found.iter().find(|c| c.kind == kind && c.value_index == 0 && c.text.is_some());
    let mut pick = first_of(ALT_NAME).or_else(|| first_of(SPECIFIC)).or_else(|| first_of(LABEL));
    if pick.is_none() {
        let with_text = |c: &&Candidate| c.text.is_some();
        let first = found.iter().find(with_text);
        pick = match first {
            Some(c) if c.text.as_ref().is_some_and(|s| s.len() > 40) => found.iter().filter(with_text).find(|c| c.text.as_ref().is_some_and(|s| s.len() <= 40)).or(first),
            other => other,
        };
    }
    let mut name = pick.and_then(|c| c.text.clone());
    if name.is_none() {
        // The key itself as a label (the title's own last resort), then
        // item info cell 4 (FUN_1420a0750: the record's +0x14; a guess).
        let mut out = [0u64; 16];
        // SAFETY: as above; the native writes 0x28 bytes into `out`.
        unsafe { native(image + ITEM_INFO, &[k, out.as_mut_ptr() as u64, 0]) };
        let cell = out[4] as u32;
        for (source, label) in [(KEY_AS_LABEL, key), (INFO_CELL_4, cell)] {
            if label == 0 || (source == INFO_CELL_4 && cell == key) {
                continue;
            }
            // SAFETY: as above.
            let text = unsafe { text_of(image, label) }.map(|b| plain(&b)).filter(|s| !s.is_empty());
            found.push(Candidate { type_index: source, kind: 0, value_index: 0, label, text: text.clone() });
            if text.is_some() {
                name = text;
                break;
            }
        }
    }
    (name, types, found)
}

/// The garages' names as the title's own labels give them (runs 823 and
/// 931's "shop names" lines; "Garage (NN)" for the three whose label is the
/// bare "Garage"), shown from the start: the title's labels are looked up
/// row by row from 20 s on and the houses were named only about a minute in,
/// so a list opened early showed "house_02_03a8c82a" (the photographer's run
/// 931, frame ph-list-garages). The homes are named by shopentry's table.
const GARAGE_NAMES: [(u32, &str); 21] = [
    (0x03a8_c82a, "Del Rio Boulevard Garage"),
    (0x1d28_5cdb, "Garage (04)"),
    (0x1d29_20c4, "Bonita Court Garage"),
    (0x2579_7657, "Atlantic Court Garage"),
    (0x3a65_e599, "Paradise Garage"),
    (0x3bb3_ec12, "Garage (11)"),
    (0x3ce7_6600, "Mitchel Auto Center"),
    (0x4035_403b, "Vela Rota Drive Garage"),
    (0x4b6d_c92f, "Store n' Bolt"),
    (0x54b8_0379, "McClane Garage"),
    (0x5f52_94a6, "Scuttlebutt Drive Garage"),
    (0x6a1e_2fa5, "Southside Storage"),
    (0x6b73_f22b, "Port Gellhorn Station Garage"),
    (0x7223_969a, "Wyatt Motors"),
    (0x7225_4fb4, "Thompson Court Garage"),
    (0x8239_8b06, "Shore Court Garage"),
    (0x846a_e545, "Garage (24)"),
    (0xa5e2_22d4, "Caledonia Boulevard Garage"),
    (0xba1c_a319, "Domestic Timbers Garage"),
    (0xbb1c_2bf6, "NE 15th Street Garage"),
    (0xd113_02f8, "7th Avenue Garage"),
];

fn garage_name(key: u32) -> Option<&'static str> {
    GARAGE_NAMES.iter().find(|g| g.0 == key).map(|g| g.1)
}

/// A row to name.
struct Want {
    key: u32,
    /// The row's own name (the fallback).
    own: String,
    /// The name found, once found.
    name: Option<String>,
    /// Why there is none yet ("" before the first look).
    why: &'static str,
    /// The "kept" line / the named line was logged.
    kept_logged: bool,
    named_logged: bool,
}

struct State {
    wants: Vec<Want>,
    cursor: usize,
    passes: u32,
    /// Some item had label types since the start.
    typed: bool,
    finished: bool,
    /// The names last given to the menu.
    given: Vec<(u32, String)>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
static OFF: AtomicBool = AtomicBool::new(false);
static BUSY: AtomicBool = AtomicBool::new(false);
static NEXT_MS: AtomicU64 = AtomicU64::new(0);
static STARTED: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

/// Called on every call of the shop's PLAYER_PED_ID hook (a script thread,
/// inside a native call): now and then, the names of a few more rows.
pub(crate) fn tick(image: usize) {
    if image != 0 && crate::shopphonepage::banktrace::pending() {
        // SAFETY: same script thread and checked label lookup as step().
        if crate::shopphonepage::banktrace::checked(|| build_check(image).is_ok()) {
            crate::shopphonepage::banktrace::resolve(|label| unsafe { text_of(image, label) }.map(|b| plain(&b)));
        }
    }
    if OFF.load(Ordering::Relaxed) || image == 0 {
        return;
    }
    let now = STARTED.get_or_init(Instant::now).elapsed().as_millis() as u64;
    if now < NEXT_MS.load(Ordering::Relaxed) || BUSY.swap(true, Ordering::Acquire) {
        return;
    }
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if state.is_none() {
        // First call: the list, the switches, the build.
        let list = menu::catalog();
        let off = std::env::var("LARP_SHOP_NAMES").as_deref() == Ok("0");
        let check = build_check(image);
        if list.is_empty() || off || check.is_err() {
            if let Err(why) = check {
                tracing::warn!("shop names summary: off: {why}");
            } else if off {
                tracing::info!("shop names summary: off (LARP_SHOP_NAMES=0)");
            }
            OFF.store(true, Ordering::Relaxed);
            BUSY.store(false, Ordering::Release);
            return;
        }
        // The businesses and the drug empire are no items of the title (business.rs and shopempire.rs name them).
        let wants = list.iter().filter(|e| e.key != crate::shop::med::KEY && e.key != crate::shoprooms::dealer::KEY && !crate::shoprooms::rides::is_ours(e.key) && !crate::shopempire::is_ours(e.key) && !crate::business::is_business(e.key) && !crate::shoprooms::yacht::keep_name(e.key)).map(|e| Want { key: e.key, own: e.name.clone(), name: None, why: "", kept_logged: false, named_logged: false }).collect();
        // The garages' names at once (GARAGE_NAMES), the lookup after.
        let first: Vec<(u32, String)> = list.iter().filter_map(|e| garage_name(e.key).map(|n| (e.key, n.to_owned()))).collect();
        if !first.is_empty() {
            menu::rename(first.clone());
        }
        *state = Some(State { wants, cursor: 0, passes: 0, typed: false, finished: false, given: first });
        NEXT_MS.store(now + START_MS, Ordering::Relaxed);
        tracing::info!("shop names summary: looking up the title's names for {} rows from {} s on", list.len(), START_MS / 1000);
        drop(state);
        BUSY.store(false, Ordering::Release);
        return;
    }
    NEXT_MS.store(now + PERIOD_MS, Ordering::Relaxed);
    if let Some(s) = state.as_mut() {
        if s.cursor == 0 && matches!(s.passes, 0 | 5 | 20) {
            // SAFETY: on the hook's script thread; build checked.
            unsafe { probe(image) };
        }
        // SAFETY: as above.
        unsafe { step(image, s) };
        if s.finished {
            OFF.store(true, Ordering::Relaxed);
        }
    }
    drop(state);
    BUSY.store(false, Ordering::Release);
}

/// `LARP_SHOP_NAMES_LABELS=<hex>,...`: those labels' text, logged at the
/// start of passes 0, 5 and 20.
///
/// # Safety
/// As [`text_of`].
unsafe fn probe(image: usize) {
    let Ok(list) = std::env::var("LARP_SHOP_NAMES_LABELS") else { return };
    for label in list.split(',').filter_map(|t| u32::from_str_radix(t.trim().trim_start_matches("0x"), 16).ok()) {
        // SAFETY: by contract.
        let text = unsafe { text_of(image, label) };
        match text {
            Some(b) => tracing::info!("shop names probe: label {label:#010x} -> \"{}\" (plain \"{}\")", String::from_utf8_lossy(&b), plain(&b)),
            None => tracing::info!("shop names probe: label {label:#010x} -> no text"),
        }
    }
}

/// Up to `PER_TICK` more rows looked up; after a whole pass, the rows'
/// names given to the menu and one line logged for each row: its name once
/// it has one, or the name it keeps (once, when the database answered or
/// after three passes).
///
/// # Safety
/// As [`text_of`].
unsafe fn step(image: usize, s: &mut State) {
    let mut done = 0;
    while done < PER_TICK && s.cursor < s.wants.len() {
        let w = &mut s.wants[s.cursor];
        s.cursor += 1;
        if w.name.is_some() {
            continue;
        }
        done += 1;
        // SAFETY: by contract.
        let (name, types, found) = unsafe { item_name(image, w.key) };
        s.typed |= types > 0;
        let why = if name.is_some() {
            "named"
        } else if types == 0 {
            "no label types"
        } else if found.iter().all(|c| c.text.is_none()) {
            "labels without loaded text"
        } else {
            "no usable label text"
        };
        // The candidates, whenever what was found changes.
        if why != w.why {
            let list: Vec<String> = found
                .iter()
                .map(|c| {
                    let text = c.text.as_deref().map_or_else(|| "-".to_owned(), |t| format!("\"{}\"", cut(t, 48)));
                    match c.type_index {
                        KEY_AS_LABEL => format!("key {:08x} {text}", c.label),
                        INFO_CELL_4 => format!("info4 {:08x} {text}", c.label),
                        t => format!("t{t} {:08x}#{} {:08x} {text}", c.kind, c.value_index, c.label),
                    }
                })
                .collect();
            tracing::info!("shop names detail: {:08x} ({}) {why}, types {types}: {}", w.key, w.own, list.join(", "));
        }
        w.why = why;
        w.name = name;
    }
    if s.cursor < s.wants.len() {
        return;
    }
    // A whole pass: names to the menu, one line per row.
    s.cursor = 0;
    s.passes += 1;
    let mut renames = Vec::new();
    for w in &s.wants {
        // (A garage the lookup has not named keeps its name from the table.)
        let Some(name) = w.name.as_deref().or(garage_name(w.key)) else { continue };
        // Two rows with one name: each gets its own name (or house number)
        // after it.
        let shared = s.wants.iter().filter(|o| o.name.as_deref() == Some(name)).count() > 1;
        let tag = w.own.strip_prefix("house_").and_then(|r| r.get(..2)).unwrap_or(w.own.as_str());
        let shown = if shared { format!("{} ({tag})", cut(name, MAX_SHOWN.saturating_sub(tag.len() + 3).max(8))) } else { cut(name, MAX_SHOWN) };
        renames.push((w.key, shown));
    }
    let all = s.wants.iter().all(|w| w.name.is_some());
    let last = all || s.passes >= MAX_PASSES;
    for w in &mut s.wants {
        if let Some((_, shown)) = renames.iter().find(|(k, _)| *k == w.key) {
            if !w.named_logged {
                tracing::info!("shop names: {:08x} -> {shown}", w.key);
                w.named_logged = true;
            }
        } else if !w.kept_logged && (s.typed || s.passes >= 3 || last) {
            tracing::info!("shop names: {:08x} -> {} (kept: {})", w.key, w.own, w.why);
            w.kept_logged = true;
        }
    }
    let named = renames.len();
    let houses = s.wants.iter().filter(|w| w.own.starts_with("house_")).count();
    let houses_named = s.wants.iter().filter(|w| w.own.starts_with("house_") && w.name.is_some()).count();
    if renames != s.given {
        s.given = renames.clone();
        menu::rename(renames);
    }
    if last {
        s.finished = true;
        tracing::info!(
            "shop names summary: pass {}: {named} of {} rows named ({houses_named} of {houses} houses); {}",
            s.passes,
            s.wants.len(),
            if all { "all named" } else { "the rest keep their own names" }
        );
    } else if s.passes == 1 || s.passes.is_multiple_of(10) {
        tracing::info!("shop names summary: pass {}: {named} of {} rows named ({houses_named} of {houses} houses) so far", s.passes, s.wants.len());
    }
}
