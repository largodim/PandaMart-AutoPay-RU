//! Stamina from working out (owner: "stamina increasers"). The title keeps
//! four attribute ranks per character (0-100), the second of them stamina,
//! read and written through PLAYER::_GET/_SET_CHARACTER_STAT_VALUE
//! (character hash, index; the paired statistic at index + 30) and kept in
//! the save as stats (STATS::STAT_ID_*, a 16-byte id: kind, item, scope,
//! index -1). Names and ids from CptnTrainer's `set_attribute` and vise's
//! verified table (refs, read only); the addresses are this image's.
//!
//! The mod's Work out (shophome.rs) raises the player's stamina rank by STEP
//! once an in-game day; the day is kept per save (tag `t`).
//!
//! Test switches: `LARP_STAT_LOG=<seconds>`: every rank and stat of both
//! characters logged when any changes, and at least every that many
//! seconds. `LARP_FITNESS_TRAIN=w<s>|...`: a Work out's gain at those times.
//! `LARP_FITNESS_SET=<rank>@w<s>|...`: the player's stamina rank set (a
//! test's start below the top; the bench saves read 99 everywhere, run 748).

use std::sync::Mutex;

use super::call;
use crate::modaddr::Addr;

/// PLAYER::_GET_CHARACTER_STAT_VALUE (u32 character, i32 index) -> i32.
const GET_CHAR_STAT: Addr = Addr(0x4bf_3c60);
/// PLAYER::_SET_CHARACTER_STAT_VALUE (i32 character, i32 index, i32 value).
pub(crate) const SET_CHAR_STAT: Addr = Addr(0x4bf_8730);
/// STATS::STAT_ID_GET_INT (id*, out i32*) -> bool.
const STAT_ID_GET_INT: Addr = Addr(0x446_3de0);
/// STATS::STAT_ID_SET_INT (id*, i32) -> bool.
pub(crate) const STAT_ID_SET_INT: Addr = Addr(0x446_40b0);
/// PLAYER::VI_GET_PLAYER_CHARACTER_HASH (player index) -> the character's
/// hash; the player's index is 0 (GET_PLAYER_INDEX writes a constant 0).
const PLAYER_CHARACTER: Addr = Addr(0x450_0a90);

/// A Work out's gain in stamina rank (0-100).
/// (shopconfig's `workout_stamina_gain`.)
pub(crate) fn step() -> i32 {
    crate::shopconfig::int(crate::shopconfig::K::STAMINA_GAIN) as i32
}
/// PED::_GET_PED_MAX_STAMINA (ped) -> f32 (shophome.rs uses it too).
const GET_MAX_STAMINA: Addr = Addr(0x4bc_d340);
/// The player character hashes VI_GET_PLAYER_CHARACTER_HASH answers
/// (joaat "player_lucia", "player_jason"; run 748 read 0x072B3FF4), by the
/// index of the same character in CHARS (joaat "lucia", "jason").
const PLAYER_HASHES: [u32; 2] = [0xD058_819F, 0x072B_3FF4];

/// The two characters: name, character hash, stat scope (CptnTrainer's
/// CHARACTERS and SCOPES; its Lucia page uses index 0, Jason's 1).
pub(crate) const CHARS: [(&str, u32, u32); 2] = [("Lucia", 0x2FE5_AF54, 0xB363_4B85), ("Jason", 0x257E_5BAC, 0x2535_0E5C)];
/// The four attribute items (the second is stamina) and the two stat kinds.
pub(crate) const ITEMS: [u32; 4] = [0x9DCA_FF51, 0xBCE5_4899, 0x5370_CE85, 0x3FCF_821A];
pub(crate) const KINDS: [u32; 2] = [0xE118_B47E, 0x87F4_1B44];

/// A stat id: kind and item, scope and index -1 (two slots).
pub(crate) fn stat_id(kind: u32, item: u32, scope: u32) -> [u64; 2] {
    [u64::from(kind) | u64::from(item) << 32, u64::from(scope) | 0xFFFF_FFFF_0000_0000]
}

/// One character's attribute rank `index` (0-3, or 30-33 for the paired
/// statistic).
///
/// # Safety
/// As `call`, on a script thread.
pub(crate) unsafe fn rank(image: usize, character: u32, index: i32) -> i32 {
    // SAFETY: by contract.
    unsafe { call(image + GET_CHAR_STAT, &[u64::from(character), index as u32 as u64])[0] as u32 as i32 }
}

/// A stat's int, if the title answers for that id.
///
/// # Safety
/// As `call`, on a script thread.
pub(crate) unsafe fn stat(image: usize, kind: u32, item: u32, scope: u32) -> Option<i32> {
    let id = stat_id(kind, item, scope);
    let mut out = [0i32; 4];
    // SAFETY: by contract; the native reads 16 bytes at id and writes an i32 at out.
    let ok = unsafe { call(image + STAT_ID_GET_INT, &[id.as_ptr() as u64, out.as_mut_ptr() as u64])[0] } & 0xff != 0;
    ok.then_some(out[0])
}

/// Everything the probe reads, as one line's text.
///
/// # Safety
/// As `call`, on a script thread.
unsafe fn snapshot(image: usize, me: [u64; 2]) -> String {
    // SAFETY: by contract.
    let max = unsafe { f32::from_bits(call(image + GET_MAX_STAMINA, &[me[0], me[1]])[0] as u32) };
    let mut parts = vec![format!("player max stamina {max:.1}")];
    for &(name, ch, scope) in &CHARS {
        // SAFETY: by contract, throughout.
        let ranks: Vec<String> = [0, 1, 2, 3, 30, 31, 32, 33].iter().map(|&i| format!("{i}={}", unsafe { rank(image, ch, i) })).collect();
        let stats: Vec<String> = ITEMS
            .iter()
            .enumerate()
            .flat_map(|(a, &item)| KINDS.iter().enumerate().map(move |(k, &kind)| (a, k, item, kind)))
            .map(|(a, k, item, kind)| format!("{a}{}={}", ["a", "b"][k], unsafe { stat(image, kind, item, scope) }.map_or("-".to_owned(), |v| v.to_string())))
            .collect();
        parts.push(format!("{name}: ranks {} stats {}", ranks.join(" "), stats.join(" ")));
    }
    parts.join("; ")
}

static LAST: Mutex<(String, u64)> = Mutex::new((String::new(), 0));

/// On the rooms' maker thread: the probe's line when anything changed (or
/// every LARP_STAT_LOG seconds).
///
/// # Safety
/// As `call`, on a script thread.
pub(super) unsafe fn tick(image: usize, me: [u64; 2], now: u64) {
    // SAFETY: by contract.
    unsafe { tests(image) };
    static EVERY: std::sync::OnceLock<Option<u64>> = std::sync::OnceLock::new();
    let Some(every) = *EVERY.get_or_init(|| super::switch("LARP_STAT_LOG").and_then(|v| v.trim().parse::<f64>().ok()).map(|s| (s * 1000.0) as u64)) else { return };
    // Twice a second at most.
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    if now < NEXT.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    NEXT.store(now + 500, std::sync::atomic::Ordering::Relaxed);
    // SAFETY: by contract.
    let line = unsafe { snapshot(image, me) };
    let mut l = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if line != l.0 || now >= l.1 + every {
        tracing::info!("fitness: {}{line}", if line != l.0 && !l.0.is_empty() { "CHANGED " } else { "" });
        *l = (line, now);
    }
}

/// The player's character (name, stat hash, scope), if Jason or Lucia.
///
/// # Safety
/// As `call`, on a script thread.
unsafe fn player_character(image: usize) -> Option<(&'static str, u32, u32)> {
    // SAFETY: by contract.
    let p = unsafe { call(image + PLAYER_CHARACTER, &[0])[0] } as u32;
    let found = PLAYER_HASHES.iter().position(|&h| h == p).map(|i| CHARS[i]);
    if found.is_none() {
        tracing::warn!("fitness: the player's character {p:#x} is neither Jason nor Lucia");
    }
    found
}

/// Test only: the player's stamina rank set to `value` (as a gain sets it).
///
/// # Safety
/// As `call`, on a script thread.
unsafe fn set_stamina(image: usize, value: i32) {
    // SAFETY: by contract, throughout.
    unsafe {
        let Some((name, ch, scope)) = player_character(image) else { return };
        let before = rank(image, ch, 1);
        call(image + SET_CHAR_STAT, &[u64::from(ch), 1, value as u32 as u64]);
        call(image + SET_CHAR_STAT, &[u64::from(ch), 31, value as u32 as u64]);
        for kind in KINDS {
            let id = stat_id(kind, ITEMS[1], scope);
            call(image + STAT_ID_SET_INT, &[id.as_ptr() as u64, value as u32 as u64]);
        }
        tracing::info!("fitness test: {name}'s stamina rank set {before} -> {value}; reads {} / {}", rank(image, ch, 1), rank(image, ch, 31));
    }
}

/// The day each character last gained from a Work out (character, day).
static TRAINED: Mutex<Vec<(u32, i64)>> = Mutex::new(Vec::new());

/// A Work out's gain for the player's character: his stamina rank up by
/// STEP (to 100 at most) once an in-game day, the paired statistic with it
/// where it moved with the rank, and the saved stats. The line to show.
///
/// # Safety
/// As `call`, on a script thread.
pub(crate) unsafe fn train(image: usize) -> Option<String> {
    // SAFETY: by contract, throughout.
    unsafe {
        let Some((name, ch, scope)) = player_character(image) else { return None };
        let epoch = crate::shopclock::epoch(image);
        let day = epoch.div_euclid(86_400);
        let done = TRAINED.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|t| t.0 == ch && t.1 == day);
        if epoch > 0 && done {
            tracing::info!("fitness: {name} already gained today (day {day})");
            return Some("Your stamina rises once a day. Work out again tomorrow to raise it.".to_owned());
        }
        let (before, paired) = (rank(image, ch, 1), rank(image, ch, 31));
        if !(0..=100).contains(&before) {
            tracing::warn!("fitness: {name}'s stamina rank reads {before}; no gain");
            return None;
        }
        if before >= 100 {
            return Some("Your stamina is at its highest.".to_owned());
        }
        let after = (before + step()).min(100);
        call(image + SET_CHAR_STAT, &[u64::from(ch), 1, after as u32 as u64]);
        if paired == before {
            call(image + SET_CHAR_STAT, &[u64::from(ch), 31, after as u32 as u64]);
        }
        for kind in KINDS {
            let id = stat_id(kind, ITEMS[1], scope);
            call(image + STAT_ID_SET_INT, &[id.as_ptr() as u64, after as u32 as u64]);
        }
        let back = (rank(image, ch, 1), rank(image, ch, 31), KINDS.map(|k| stat(image, k, ITEMS[1], scope)));
        tracing::info!("fitness: {name}'s stamina rank {before} -> {after} (paired {paired}); reads back {back:?}; day {day}");
        if epoch > 0 {
            let mut t = TRAINED.lock().unwrap_or_else(|e| e.into_inner());
            t.retain(|x| x.0 != ch);
            t.push((ch, day));
        }
        Some(format!("Your stamina rose from {before} to {after}."))
    }
}

/// Lines for the mod's state file: each character's last day of gain.
pub(crate) fn save_lines() -> Vec<String> {
    TRAINED.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|(c, d)| format!("t {c:08x} {d}")).collect()
}

/// The days from a save's state lines.
pub(crate) fn restore(lines: &[String]) {
    let mut t = TRAINED.lock().unwrap_or_else(|e| e.into_inner());
    t.clear();
    for w in crate::modsave::tagged(lines, "t") {
        if let (Some(c), Some(d)) = (w.first().and_then(|c| u32::from_str_radix(c, 16).ok()), w.get(1).and_then(|d| d.parse::<i64>().ok())) {
            t.push((c, d));
        }
    }
}

/// LARP_FITNESS_TRAIN: a Work out's gain at each listed time.
///
/// # Safety
/// As `call`, on a script thread.
unsafe fn tests(image: usize) {
    static DONE: Mutex<Vec<usize>> = Mutex::new(Vec::new());
    static SET: Mutex<Vec<usize>> = Mutex::new(Vec::new());
    let Some(world) = larp_hle::settings::shop::world_ms() else { return };
    // LARP_FITNESS_SET=<rank>@w<s>|...: the rank set at those times.
    if let Some(v) = super::switch("LARP_FITNESS_SET") {
        let mut set = SET.lock().unwrap_or_else(|e| e.into_inner());
        for (i, part) in v.split('|').enumerate() {
            let Some((r, t)) = part.split_once('@') else { continue };
            let (Ok(r), Ok(at)) = (r.trim().parse::<i32>(), t.trim().trim_start_matches('w').parse::<f64>()) else { continue };
            if set.contains(&i) || (world as f64) < at * 1000.0 {
                continue;
            }
            set.push(i);
            // SAFETY: by contract.
            unsafe { set_stamina(image, r.clamp(0, 100)) };
        }
    }
    let Some(v) = super::switch("LARP_FITNESS_TRAIN") else { return };
    let mut done = DONE.lock().unwrap_or_else(|e| e.into_inner());
    for (i, t) in v.split('|').enumerate() {
        let Ok(at) = t.trim().trim_start_matches('w').parse::<f64>() else { continue };
        if done.contains(&i) || (world as f64) < at * 1000.0 {
            continue;
        }
        done.push(i);
        // SAFETY: by contract.
        let line = unsafe { train(image) };
        tracing::info!("fitness test: a Work out's gain at w{at}: {line:?}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_and_lines() {
        // CptnTrainer's layout: kind | item << 32, scope | index -1 << 32.
        assert_eq!(stat_id(KINDS[0], ITEMS[1], CHARS[1].2), [0xBCE5_4899_E118_B47E, 0xFFFF_FFFF_2535_0E5C]);
        restore(&["t 257e5bac 18140".to_owned(), "x 1 2".to_owned()]);
        assert_eq!(save_lines(), ["t 257e5bac 18140"]);
        restore(&[]);
        assert!(save_lines().is_empty());
    }
}
