//! The mod's state per story save (merge of 2026-12-11): ONE store and ONE
//! writer for the businesses (business.rs) and the drug empire
//! (shopempire.rs). The save itself is never touched: beside the save
//! folder (`<data>\7952987A\larp-mod\`, never inside a provider folder,
//! which xgamesave would take for a container) each story save container
//! has one small text file, `state-<container>.txt`, written each time the
//! title commits that container (`xgamesave::on_write`, on the title's
//! saving thread) and read when the title reads a container whole (a load,
//! `xgamesave::last_load`). Loading an older save brings back that save's
//! state; another slot has its own file.
//!
//! The mods-folder DLL writes under phonemod-saves. A slot missing there
//! can start from the built-in mod's state and parking lot. Both files
//! come from one folder. The built-in files are only read. The title's
//! next save writes the state in play to the DLL folder as usual.
//!
//! THE SAVE'S OWN MONEY PICKS THE STATE (version 3). The title takes its
//! snapshot a moment before it commits, so a purchase or sale of the mod's
//! made in between is in the mod's state at the commit but its money is not
//! in the save (or the other way). The mod therefore samples (the cash total
//! of the inventory, the owners' lines) whenever no money request is out
//! (after each one that ends, and once a second), and at the commit writes
//! the state now plus the states of the last minute, each with its cash
//! total. At a load the inventory's cash total is read and the state with
//! the same total is taken (the newest such; the state now when it
//! matches). Each of the mod's money actions moves the total by its own
//! amount, so the state taken is the one the save's money belongs to,
//! whichever side of the snapshot the action fell. No match (the player's
//! own money moved in that moment too): the state now, with a warning.
//!
//! The file: a version line, the container and version it was written with,
//! `cash <total>` (the state's), then one line per thing, tagged by its owner
//! (`b` a business, `e` the empire), `tag name value ...`; `#` starts a
//! comment. Then the earlier states: `alt <k> cash <total> age <ms>` and
//! their lines prefixed `@<k> `. Each owner takes only its own tag and
//! ignores names it does not know; other lines are kept out of the way.
//! Written to a temporary file, then renamed over the old one. Versions 1
//! (`business-<container>.txt`) and 2 are read (the state now only).
//!
//! When the state of a save is not read yet (the title saving before the
//! world), nothing is written (the file of the last mod save stays).

use crate::modaddr::Addr;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

use larp_hle::modules::xgamesave::{self, SaveSeen};

const VERSION: u32 = 3;
const INVENTORY_ID_FROM_PED: Addr = Addr(0x3e8_a2d0);
/// Earlier states kept for a commit: this old at most, this many at most.
const KEEP_MS: u128 = 60_000;
const KEEP: usize = 40;

/// The state of the save in play has been read (or there is no save).
static READY: AtomicBool = AtomicBool::new(false);
// Native reports story loads explicitly, including reloads that reuse the same ped.
static STORY_EVENTS: AtomicBool = AtomicBool::new(false);

pub(crate) fn use_story_events() {
    STORY_EVENTS.store(true, Ordering::Release);
}

fn story_write_allowed(applied: u64, reported: u64, existing: bool) -> bool {
    applied == reported && (reported != 0 || !existing)
}
// The title saves on another thread. Post the warning from a game tick.
static WRITE_FAILED: AtomicBool = AtomicBool::new(false);
/// Counts the loads applied (each owner restores once per new value).
static GENERATION: AtomicU64 = AtomicU64::new(0);
/// Held while a load is applied and while a save is written, so a save
/// never sees half of a load. Taken BEFORE an owner's own lock, never after.
static WRITE: Mutex<()> = Mutex::new(());

struct Store {
    /// Loads seen (xgamesave), when a new one was noticed in the world, and
    /// the player's ped then.
    loads: u64,
    noticed: Option<Instant>,
    ped: [u64; 2],
    /// The container whose state is in play, and its version when read.
    container: Option<String>,
    version: u64,
}

static STORE: Mutex<Store> = Mutex::new(Store { loads: 0, noticed: None, ped: [0; 2], container: None, version: 0 });
static NEXT_MS: AtomicU64 = AtomicU64::new(0);

/// A sampled state: when, the inventory's cash total, the owners' lines.
#[derive(Clone)]
struct Point {
    at: Instant,
    cash: i64,
    lines: Vec<String>,
}

/// The states sampled since the last load (a leaf lock: taken last).
static POINTS: Mutex<Vec<Point>> = Mutex::new(Vec::new());
static SAMPLE_NEXT: AtomicU64 = AtomicU64::new(0);
static SAMPLE_ENDED: AtomicU64 = AtomicU64::new(u64::MAX);

/// The home clock has just jumped. Check the new date on the next idle
/// inventory sample, before the bed requests a native save. The normal
/// save guard, BuckMe readback and paid-through dates still apply.
pub(crate) fn woke_up() {
    SAMPLE_NEXT.store(0, Ordering::Relaxed);
}

/// Whether the state of the save in play has been read.
pub(crate) fn ready() -> bool {
    READY.load(Ordering::Acquire)
}

/// Starts the store (with the shop): the title's commits are watched. Once.
pub(crate) fn install() {
    xgamesave::on_write(saved);
}

fn safe(name: &str) -> String {
    name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' }).collect()
}

fn file_of(seen: &SaveSeen) -> PathBuf {
    seen.mod_dir.join(format!("state-{}.txt", safe(&seen.name)))
}

fn legacy_file_of(seen: &SaveSeen) -> PathBuf {
    seen.mod_dir.join(format!("business-{}.txt", safe(&seen.name)))
}

fn owners_lines() -> Vec<String> {
    let mut lines = crate::business::save_lines();
    lines.extend(crate::shopempire::save_lines());
    lines.extend(crate::shopstash::save_lines());
    lines.extend(crate::shopentry::save_deed());
    lines.extend(crate::shoprooms::fixture_save_lines());
    lines.extend(crate::shoplayout::save_lines());
    lines.extend(crate::shoppets::save_lines());
    lines.extend(crate::shoprooms::yacht::save_lines());
    lines.extend(crate::shoprooms::cruise::save_lines());
    lines.extend(crate::shoprooms::guards::save_lines());
    lines.extend(crate::shop::med::save_line());
    lines.extend(crate::business::upgrades::save_lines());
    lines.extend(crate::shoprooms::fitness::save_lines());
    lines.extend(crate::shoprooms::lot::save_lines());
    lines.extend(crate::shoprooms::hangar::save_lines());
    lines
}

fn strip(l: &str) -> String {
    l.split('#').next().unwrap_or("").trim().to_owned()
}

/// The file's text: the state now (`lines`, with the cash total it goes
/// with if known) and the earlier states (newest first, one per total).
fn compose(seen: &SaveSeen, from: &str, lines: &[String], cash: Option<i64>, earlier: &[(i64, u128, Vec<String>)]) -> String {
    let mut text = format!("larp-mod-state {VERSION}\ncontainer {} version {}\nfrom {from}\ncash {}\n", seen.name, seen.version, cash.map_or_else(|| "-".to_owned(), |c| c.to_string()));
    for l in lines {
        text.push_str(l);
        text.push('\n');
    }
    for (k, (c, age, ls)) in earlier.iter().enumerate() {
        text.push_str(&format!("alt {} cash {c} age {age}\n", k + 1));
        for l in ls {
            text.push_str(&format!("@{} {l}\n", k + 1));
        }
    }
    text
}

/// The title committed a save (its saving thread): the state is written
/// beside it, if it is the state of the game in play.
fn saved(seen: &SaveSeen) {
    // Story saves only (the title also commits its profile, `Player`).
    if !seen.name.starts_with("SARC") {
        return;
    }
    let _write = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    if !READY.load(Ordering::Acquire) {
        tracing::info!("mod state: the title saved {} v{} before the state of the save in play was read; nothing written", seen.name, seen.version);
        return;
    }
    let from = {
        let s = STORE.lock().unwrap_or_else(|e| e.into_inner());
        if STORY_EVENTS.load(Ordering::Acquire) {
            let reported = xgamesave::last_load().0;
            let existing = s.container.is_none() && file_of(seen).try_exists().unwrap_or(true);
            if !story_write_allowed(s.loads, reported, existing) {
                tracing::warn!("mod state: protecting {} until its story load is applied", seen.name);
                return;
            }
        }
        s.container.as_ref().map_or_else(|| "-".to_owned(), |c| format!("{c} version {}", s.version))
    };
    let mut lines = owners_lines();
    // The cash total the state now goes with (the newest sample, if it is
    // this state), and the earlier states of the last minute, newest first,
    // one per cash total.
    let (cash, earlier) = {
        let points = POINTS.lock().unwrap_or_else(|e| e.into_inner());
        // The newest sample's total is the state now's, unless a money
        // request ended after it (the state may hold that request's
        // outcome, the sample not): then unknown. A change of the state with
        // no money (a load picked up) leaves the total as it was.
        let fresh = SAMPLE_ENDED.load(Ordering::Relaxed) == crate::shopmoney::ended();
        // Save callbacks run off the script thread. Only pair the
        // BuckMe record with the very same inventory observation.
        let latest = points.last().filter(|_| fresh);
        if let Some(p) = latest {
            lines.extend(p.lines.iter().filter(|l| l.starts_with("buckme ")).cloned());
        }
        let cash = latest.map(|p| p.cash);
        let mut earlier: Vec<(i64, u128, Vec<String>)> = Vec::new();
        for p in points.iter().rev() {
            let age = p.at.elapsed().as_millis();
            if age > KEEP_MS || earlier.len() >= KEEP {
                break;
            }
            if Some(p.cash) == cash || earlier.iter().any(|e| e.0 == p.cash) {
                continue;
            }
            earlier.push((p.cash, age, p.lines.clone()));
        }
        (cash, earlier)
    };
    let text = compose(seen, &from, &lines, cash, &earlier);
    let path = file_of(seen);
    let tmp = path.with_extension("tmp");
    let done = std::fs::create_dir_all(&seen.mod_dir)
        .and_then(|()| std::fs::write(&tmp, text.as_bytes()))
        .and_then(|()| crate::shoprooms::lot::saved(&seen.mod_dir, &seen.name))
        .and_then(|()| std::fs::rename(&tmp, &path));
    match done {
        Ok(()) => {
            // The save in play is this container now (a save to another slot).
            let mut s = STORE.lock().unwrap_or_else(|e| e.into_inner());
            s.container = Some(seen.name.clone());
            s.version = seen.version;
            drop(s);
            WRITES.fetch_add(1, Ordering::AcqRel);
            tracing::info!(
                "mod state: the title saved {} v{}; state written to {} ({} lines, cash {cash:?}, {} earlier states {:?}): {}",
                seen.name,
                seen.version,
                path.display(),
                lines.len(),
                earlier.len(),
                earlier.iter().map(|e| (e.0, e.1)).collect::<Vec<_>>(),
                lines.join("; ")
            );
        }
        Err(e) => {
            tracing::warn!("mod state: state for {} not written to {}: {e}", seen.name, path.display());
            WRITE_FAILED.store(true, Ordering::Release);
        }
    }
}

/// A state file, read.
#[derive(Debug, Default, PartialEq)]
struct Parsed {
    version: u32,
    /// The container version it was written with.
    written: Option<u64>,
    /// The state now and its cash total.
    lines: Vec<String>,
    cash: Option<i64>,
    /// The earlier states: (cash total, lines).
    earlier: Vec<(i64, Vec<String>)>,
}

fn parse(text: &str) -> Parsed {
    let mut p = Parsed::default();
    for line in text.lines() {
        let line = strip(line);
        let mut words = line.split_whitespace();
        match words.next() {
            Some("larp-mod-state") => p.version = words.next().and_then(|v| v.parse().ok()).unwrap_or(0),
            Some("larp-business") => p.version = 1,
            Some("container") => p.written = words.nth(1).filter(|w| *w == "version").and_then(|_| words.next()).and_then(|v| v.parse().ok()),
            Some("cash") => p.cash = words.next().and_then(|v| v.parse().ok()),
            Some("from") => {}
            Some("alt") => {
                let w: Vec<&str> = words.collect();
                if let Some(c) = field::<i64>(&w, "cash") {
                    p.earlier.push((c, Vec::new()));
                }
            }
            Some(at) if at.starts_with('@') => {
                let k: usize = at[1..].parse().unwrap_or(0);
                if let Some(e) = k.checked_sub(1).and_then(|k| p.earlier.get_mut(k)) {
                    e.1.push(words.collect::<Vec<_>>().join(" "));
                }
            }
            Some(_) => p.lines.push(line.clone()),
            None => {}
        }
    }
    p
}

/// Which state of a file goes with a save whose inventory holds `cash`:
/// the state now when its total matches (or is unknown and nothing else
/// matches), else the newest earlier state with that total. Its lines and
/// a word for the log.
fn choose(p: &Parsed, cash: Option<i64>) -> (Vec<String>, String) {
    let Some(cash) = cash else { return (p.lines.clone(), "the state now (the save's cash not read)".into()) };
    if p.cash == Some(cash) {
        return (p.lines.clone(), format!("the state now (cash {cash} matches)"));
    }
    if let Some((k, e)) = p.earlier.iter().enumerate().find(|(_, e)| e.0 == cash) {
        return (e.1.clone(), format!("EARLIER STATE {} (cash {cash} matches it; the state now was at {:?}): the save was taken before the mod's last money action(s)", k + 1, p.cash));
    }
    if p.cash.is_none() && p.earlier.is_empty() {
        return (p.lines.clone(), format!("the state now (a version {} file: no cash recorded)", p.version));
    }
    (p.lines.clone(), format!("the state now, but NO recorded state has the save's cash {cash} (the state now: {:?}; earlier: {:?}): the player's own money moved too; check", p.cash, p.earlier.iter().map(|e| e.0).collect::<Vec<_>>()))
}

#[derive(Default, Debug)]
struct Slot {
    buckme: Option<crate::shopmoney::buckme::Snapshot>,
    lines: Vec<String>,
    lot: Option<String>,
    hangar: crate::shoprooms::hangar::Hangar,
}

fn read_optional(path: &Path) -> Result<Option<String>, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("cannot read {}: {e}", path.display())),
    }
}

/// Only an absent slot may fall back. A damaged or newer DLL file must
/// never be replaced with an older built-in copy on the next autosave.
fn read_slot(seen: &SaveSeen, cash: Option<i64>, imported: bool) -> Result<Option<Slot>, String> {
    let mut path = file_of(seen);
    let lot_path = seen.mod_dir.join(format!("lot-{}.txt", safe(&seen.name)));
    let text = match read_optional(&path)? {
        Some(text) => text,
        None => {
            path = legacy_file_of(seen);
            let Some(text) = read_optional(&path)? else {
                if lot_path.try_exists().map_err(|e| format!("cannot check {}: {e}", lot_path.display()))? {
                    return Err(format!("{} has no matching state file", lot_path.display()));
                }
                return Ok(None);
            };
            text
        }
    };
    let p = parse(&text);
    let container = text.lines().find_map(|line| line.strip_prefix("container ")?.split_whitespace().next());
    if !(1..=VERSION).contains(&p.version) || p.written.is_none() || container != Some(seen.name.as_str()) {
        return Err(format!("{} has an invalid header, unsupported version or different slot", path.display()));
    }
    if !imported && let Some(w) = p.written.filter(|w| *w < seen.version) {
        tracing::warn!("mod state: {} was written at v{w}, the save read is v{}; the older state is used", path.display(), seen.version);
    }
    // Recover only from a matching revision in this DLL slot. A stale
    // file, imported state or different sum cannot change the account.
    let (effective, buckme) = match cash {
        Some(c) if !imported && p.written == Some(seen.version) && p.cash != Some(c) => {
            p.cash.map(|v| (v, &p.lines)).into_iter()
                .chain(p.earlier.iter().map(|(v, lines)| (*v, lines)))
                .find_map(|(v, lines)| {
                    if v == c { return Some((cash, None)) }
                    crate::shopmoney::buckme::Snapshot::matched(lines, v, c).map(|b| (Some(v), Some(b)))
                }).unwrap_or((cash, None))
        }
        _ => (cash, None),
    };
    let (lines, why) = choose(&p, effective);
    let hangar = crate::shoprooms::hangar::Hangar::parse(&lines)
        .map_err(|why| format!("{}: {why}", path.display()))?;
    let lot = if tagged(&lines, "l").any(|w| w.first() == Some(&"lot")) {
        let data = read_optional(&lot_path)?.ok_or_else(|| format!("{} is missing its parking lot file", path.display()))?;
        let mut header = data.lines();
        if header.next() != Some("larp-lot 1")
            || header.next().and_then(|l| l.strip_prefix("container ")) != Some(seen.name.as_str())
            || !matches!(header.next(), Some("bays 50" | "bays 100"))
        {
            return Err(format!("{} has an invalid header or different slot", lot_path.display()));
        }
        Some(data)
    } else {
        None
    };
    tracing::info!("mod state: state of {} (read v{}) from {} (version {}): {why}; {} lines: {}", seen.name, seen.version, path.display(), p.version, lines.len(), lines.join("; "));
    Ok(Some(Slot { lines, lot, buckme, hangar }))
}

fn read_state(seen: &SaveSeen, cash: Option<i64>, built_in: Option<&Path>) -> Result<Slot, String> {
    if let Some(slot) = read_slot(seen, cash, false)? {
        if built_in.is_some() {
            tracing::info!("mod state: {} uses the existing DLL slot; built-in files are ignored", seen.name);
        }
        return Ok(slot);
    }
    if let Some(dir) = built_in {
        let source = SaveSeen { mod_dir: dir.to_owned(), ..seen.clone() };
        if let Some(slot) = read_slot(&source, cash, true)? {
            tracing::info!("mod state: {} read from built-in PandaMart; future saves go to {}", seen.name, seen.mod_dir.display());
            return Ok(slot);
        }
    }
    tracing::info!("mod state: {} has no state file; nothing owned", seen.name);
    Ok(Slot::default())
}

fn load_slot(seen: Option<&SaveSeen>, cash: Option<i64>) -> Result<Slot, String> {
    let Some(seen) = seen else { return Ok(Slot::default()) };
    // VODKA chooses LARP_DATA_DIR, portable data or the user's default.
    // This reads its path settings without creating a loader directory.
    let built_in = if crate::modaddr::in_dll() {
        Some(larp_core::Config::load().map_err(|e| e.to_string())?.data_dir.join("7952987A").join("larp-mod"))
    } else {
        None
    };
    read_state(seen, cash, built_in.as_deref())
}

/// Applies each owner and the matching BuckMe balance to a new world.
///
/// # Safety
/// On the script thread with the loaded inventory, as tick.
unsafe fn apply(seen: Option<SaveSeen>, image: usize, inventory: u32) {
    // SAFETY: the caller verified that the new inventory is ready.
    let all = unsafe { crate::shopmoney::stacks(image, inventory) };
    let cash = Some(crate::shopmoney::total(&all));
    let _write = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    READY.store(false, Ordering::Release);
    let loaded = load_slot(seen.as_ref(), cash);
    let mut valid = loaded.is_ok();
    let Slot { lines, lot, buckme, hangar } = loaded.unwrap_or_else(|why| {
        tracing::warn!("mod state: {why}; writes blocked until another slot is loaded");
        Slot::default()
    });
    if let Some(saved) = buckme {
        // SAFETY: validated slot, matching inventory snapshot, script thread.
        valid = unsafe { saved.restore(image, inventory, &all) };
        if valid {
            tracing::info!("mod state: restored the saved BuckMe balance after the game applied its limit");
        } else {
            tracing::warn!("mod state: could not verify BuckMe on load; writes blocked until another slot is loaded");
        }
    }
    let destination = if valid {
        seen.as_ref().map(|v| (v.mod_dir.clone(), v.name.clone()))
    } else {
        None
    };
    {
        let mut s = STORE.lock().unwrap_or_else(|e| e.into_inner());
        s.container = seen.as_ref().map(|v| v.name.clone());
        s.version = seen.as_ref().map_or(0, |v| v.version);
    }
    crate::business::restore(&lines);
    crate::shopempire::restore(&lines);
    crate::shopstash::restore(&lines);
    crate::shopentry::restore_deed(&lines);
    // Replace all homes before the room fixtures are rebuilt. Older slots
    // have no layout records and start with the original furnishings.
    crate::shoplayout::restore(if valid { &lines } else { &[] });
    crate::shoprooms::fixture_restore(&lines);
    crate::shoppets::restore(&lines);
    crate::shoprooms::yacht::restore(&lines);
    crate::shoprooms::cruise::restore(&lines);
    crate::shoprooms::guards::restore(&lines);
    crate::shop::med::restore(if valid { &lines } else { &[] });
    crate::business::upgrades::restore(&lines);
    crate::shoprooms::fitness::restore(&lines);
    crate::shoprooms::lot::restore(&lines, destination, lot.as_deref());
    crate::shoprooms::hangar::restore(hangar);
    // (A load ends the police's look-away: it is not saved.)
    crate::shoprooms::bribes::reset();
    crate::shophome::reset_lie();
    // What the owners hold now, as they would write it (a check against the
    // lines taken: the same but for comments and line order).
    // Compare sets of owner records. The account sample is kept separately.
    // ("s amount 0", written by builds before 4756bef, is what no stash line
    // restores: left out on both sides.)
    let tags = ["b ", "e ", "s ", "h ", "f ", "layout ", "furniture ", "pets ", "g ", "pandamed ", "u ", "y ", "c ", "t ", "l ", "a "];
    let read: Vec<String> = lines.iter()
        .filter(|l| tags.iter().any(|t| l.starts_with(t)))
        .map(|l| strip(l)).filter(|l| l != "s amount 0").collect();
    let held: Vec<String> = owners_lines().iter().map(|l| strip(l)).collect();
    let same = read.iter().collect::<std::collections::BTreeSet<_>>() == held.iter().collect::<std::collections::BTreeSet<_>>();
    tracing::info!("mod state: applied; the owners hold {} lines, {} the lines taken: {}", held.len(), if same { "the same as" } else { "NOT the same as" }, held.join("; "));
    POINTS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    SAMPLE_NEXT.store(0, Ordering::Relaxed);
    GENERATION.fetch_add(1, Ordering::AcqRel);
    READY.store(valid, Ordering::Release);
    if !valid {
        larp_hle::settings::shop::status("PandaMart could not read this save. Check the save files before reloading.");
    }
}

/// The number of loads applied so far.
/// State files written so far (one per story save the title commits).
static WRITES: AtomicU64 = AtomicU64::new(0);

pub(crate) fn writes() -> u64 {
    WRITES.load(Ordering::Acquire)
}

pub(crate) fn generation() -> u64 {
    GENERATION.load(Ordering::Acquire)
}

/// On the hook's calls: the first time in the world, the state of the save
/// read whole (or none); a save read whole later counts as a load once the
/// player's ped is another (the world made anew); a read with the same ped
/// (the title checking a slot) is left alone after a minute. While ready:
/// the state sampled with its cash total (after each money request that
/// ended, and once a second) when no request is out.
///
/// # Safety
/// On the hook's script thread inside a native call (as `shop::call`).
pub(crate) unsafe fn tick(image: usize, handler: usize, now: u64) {
    if now < NEXT_MS.load(Ordering::Relaxed) || image == 0 || handler == 0 {
        return;
    }
    NEXT_MS.store(now + 100, Ordering::Relaxed);
    if WRITE_FAILED.swap(false, Ordering::AcqRel) {
        larp_hle::settings::shop::status("PandaMart could not save your purchases. Check the save folder and disk space.");
    }
    // SAFETY: by contract, throughout.
    let me = unsafe { crate::shop::call(handler, &[]) };
    let me = [me[0], me[1]];
    if me == [0, 0] {
        return;
    }
    // SAFETY: by contract.
    let inventory = unsafe { crate::shop::call(image + INVENTORY_ID_FROM_PED, &[me[0], me[1]]) }[0] as u32;
    // SAFETY: by contract.
    if !unsafe { crate::shopmoney::inventory_ready(image, inventory) } {
        return;
    }
    let (loads, seen) = xgamesave::last_load();
    let mut s = STORE.lock().unwrap_or_else(|e| e.into_inner());
    let first = !READY.load(Ordering::Acquire) && s.noticed.is_none() && GENERATION.load(Ordering::Acquire) == 0;
    if first {
        s.loads = loads;
        s.ped = me;
        drop(s);
        // SAFETY: by contract.
        unsafe { apply(seen, image, inventory) };
        return;
    }
    if loads != s.loads {
        let since = *s.noticed.get_or_insert_with(|| {
            tracing::info!("mod state: a save was read whole ({:?}) while in the world; waiting for the world to be made anew", seen.as_ref().map(|v| (&v.name, v.version)));
            Instant::now()
        });
        if me != s.ped || STORY_EVENTS.load(Ordering::Acquire) {
            // A new world: nothing is acted on until its state is read.
            READY.store(false, Ordering::Release);
            if since.elapsed().as_secs() < 5 {
                return;
            }
            s.loads = loads;
            s.ped = me;
            s.noticed = None;
            drop(s);
            // SAFETY: by contract.
            unsafe { apply(seen, image, inventory) };
            return;
        } else if since.elapsed().as_secs() >= 60 {
            tracing::info!("mod state: the read of {:?} was no load (same player ped a minute on); state kept", seen.as_ref().map(|v| &v.name));
            s.loads = loads;
            s.noticed = None;
        }
    }
    s.ped = me;
    let stable = s.noticed.is_none();
    drop(s);
    // A vault transfer owns the money slot until its single bank request
    // settles. Never require another hold or the player to stay in the room.
    if stable && ready() && crate::shopmoney::vault::busy() {
        let Ok(_write) = WRITE.try_lock() else { return };
        // SAFETY: the current idle world and inventory were verified above.
        unsafe {
            if let Some(text) = crate::shopempire::island_settle(image, inventory, now) {
                sample(image, inventory, &crate::shopmoney::stacks(image, inventory));
                crate::shoprooms::islandcollect::notice(text, now);
            }
        }
        return;
    }
    // Resolve physical safe interactions against the same idle cash sample
    // and save guard used for daily business deposits.
    let collect = crate::shopisland::listed()
        && unsafe { crate::shoprooms::islandcollect::prompt(image, me, stable, now) };
    // A sample of (cash, state) when they agree: no request out.
    let ended = crate::shopmoney::ended();
    if READY.load(Ordering::Acquire) && (collect || now >= SAMPLE_NEXT.load(Ordering::Relaxed) || ended != SAMPLE_ENDED.load(Ordering::Relaxed)) && crate::shopmoney::idle() {
        // A native save may have captured the cash just before a deposit.
        // Keep both observations until its callback can choose by cash.
        // Never wait on the saving thread from a game native.
        let Ok(_write) = WRITE.try_lock() else { return };
        SAMPLE_NEXT.store(now + 1000, Ordering::Relaxed);
        SAMPLE_ENDED.store(ended, Ordering::Relaxed);
        // SAFETY: the same idle inventory and script thread throughout.
        unsafe {
            let all = crate::shopmoney::stacks(image, inventory);
            sample(image, inventory, &all);
            if stable && crate::shopempire::island_credit_outstanding() {
                if let Some(text) = crate::shopempire::island_settle(image, inventory, now) {
                    sample(image, inventory, &crate::shopmoney::stacks(image, inventory));
                    crate::shoprooms::islandcollect::notice(text, now);
                } else if collect {
                    crate::shoprooms::islandcollect::notice(crate::shopmoney::vault::HELD.into(), now);
                }
            } else if stable && collect {
                if let Some(after) = crate::shoprooms::islandcollect::deposit(image, inventory, &all, now) {
                    sample(image, inventory, &after);
                }
            } else if stable && let Some(after) = crate::business::deposit_due(image, inventory, &all, now) {
                sample(image, inventory, &after);
            }
        }
    }
}

/// # Safety
/// On the script thread, with the save guard and an idle cash sample.
unsafe fn sample(image: usize, inventory: u32, all: &[crate::shop::Item]) {
    let cash = crate::shopmoney::total(all);
    let mut lines = owners_lines();
    // SAFETY: by contract.
    lines.extend(unsafe { crate::shopmoney::buckme::sample(image, inventory, all) });
    let mut points = POINTS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(p) = points.last_mut().filter(|p| p.cash == cash && p.lines == lines) {
        p.at = Instant::now();
        return;
    }
    points.push(Point { at: Instant::now(), cash, lines });
    points.retain(|p| p.at.elapsed().as_millis() <= KEEP_MS * 2);
    let n = points.len();
    if n > KEEP * 2 {
        points.drain(..n - KEEP * 2);
    }
}

/// The words after `tag` of each line of `lines` that starts with it.
pub(crate) fn tagged<'a>(lines: &'a [String], tag: &str) -> impl Iterator<Item = Vec<&'a str>> + 'a {
    let tag = tag.to_owned();
    lines.iter().filter_map(move |l| {
        let mut w = l.split_whitespace();
        (w.next() == Some(tag.as_str())).then(|| w.collect())
    })
}

/// The value after `name` in `words` (name value pairs), parsed.
pub(crate) fn field<T: std::str::FromStr>(words: &[&str], name: &str) -> Option<T> {
    words.windows(2).find(|p| p[0] == name).and_then(|p| p[1].parse().ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "run alone with PANDAMART_IMPORT_TEST pointing at a copy of state-SARC0015.txt"]
    fn story_import_roundtrip() {
        let source = std::env::var_os("PANDAMART_IMPORT_TEST").unwrap();
        with_slots(|dll, _| {
            let input = SaveSeen { version: 4042, ..dll.clone() };
            std::fs::copy(source, file_of(&input)).unwrap();
            let old = read_state(&input, Some(20077), None).unwrap();
            assert!(old.buckme.is_none());
            crate::business::install();
            crate::shopempire::install();
            crate::business::restore(&old.lines);
            crate::shopempire::restore(&old.lines);
            crate::business::upgrades::restore(&old.lines);
            let records = |lines: &[String]| lines.iter().filter(|l| l.starts_with("b ") || l.starts_with("e ") || l.starts_with("u "))
                .map(|l| strip(l).to_string()).collect::<std::collections::BTreeSet<_>>();
            let expected = records(&old.lines);
            let businesses = expected.iter().filter(|l| l.starts_with("b ")).count();
            assert!(businesses > 0);
            eprintln!("Checking {businesses} business records and Sunrise");
            assert!(expected.iter().any(|l| l.starts_with("e op 1 owned 1") && l.contains("equipment 1 staff 1 security 1")));
            assert!(expected.contains("u o 0 7"));
            assert_eq!(records(&owners_lines()), expected);
            READY.store(true, Ordering::Release);
            for (name, version) in [("SARC0000", 3), ("SARC0015", 4043)] {
                let dst = SaveSeen { name: name.into(), version, ..dll.clone() };
                saved(&dst);
                assert_eq!(parse(&std::fs::read_to_string(file_of(&dst)).unwrap()).written, Some(version));
                assert_eq!(records(&read_state(&dst, None, None).unwrap().lines), expected);
            }
        });
    }

    #[test]
    fn story_commits_wait_for_load_and_protect_unidentified_existing_slots() {
        assert!(!story_write_allowed(0, 0, true));
        assert!(story_write_allowed(0, 0, false));
        assert!(!story_write_allowed(1, 2, false));
        assert!(story_write_allowed(2, 2, true));
    }

    #[test]
    fn native_import_and_save_as_keep_the_original_slot() {
        with_slots(|dll, _| {
            let old = SaveSeen { version: 3045, ..dll.clone() };
            let native = SaveSeen { version: 4042, ..dll.clone() };
            let lines = vec!["b 4d4a6161 1 1571990488 0".to_string(),
                "e op 1 owned 1 supplies 0 stock 75 progress 0 equipment 1 staff 1 security 1".to_string(),
                "u o 0 7".to_string()];
            let previous = compose(&old, "-", &lines, Some(184493), &[]);
            std::fs::write(file_of(&old), &previous).unwrap();
            let imported = read_state(&native, Some(20077), None).unwrap();
            assert_eq!(imported.lines, lines);
            assert!(imported.buckme.is_none());
            let manual = SaveSeen { name: "SARC0000".into(), version: 3, ..dll.clone() };
            let mut changed = imported.lines;
            changed.push("s amount 500".into());
            std::fs::write(file_of(&manual), compose(&manual, "SARC0015 version 4042", &changed, Some(19577), &[])).unwrap();
            assert_eq!(read_state(&manual, Some(19577), None).unwrap().lines, changed);
            assert_eq!(std::fs::read_to_string(file_of(&old)).unwrap(), previous);
        });
    }

    fn with_slots(test: impl FnOnce(&SaveSeen, &SaveSeen)) {
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("pandamart-slots-{}-{stamp}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let dll = SaveSeen { name: "SARC0015".into(), version: 1, mod_dir: root.join("phonemod-saves") };
        let built_in = SaveSeen { version: 97, mod_dir: root.join("7952987A").join("larp-mod"), ..dll.clone() };
        std::fs::create_dir(&dll.mod_dir).unwrap();
        std::fs::create_dir_all(&built_in.mod_dir).unwrap();
        test(&dll, &built_in);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn pandamed_only_follows_the_paid_cash_snapshot() {
        let slot = SaveSeen { name: "SARC0015".into(), version: 64, mod_dir: PathBuf::new() };
        let before = vec!["s main 504d4801".into(), "h 504d4801".into()];
        let mut after = before.clone();
        after.push("pandamed platinum".into());
        let parsed = parse(&compose(&slot, "-", &after, Some(100), &[(500_100, 1000, before)]));
        assert!(crate::shop::med::has_policy(&choose(&parsed, Some(100)).0));
        assert!(!crate::shop::med::has_policy(&choose(&parsed, Some(500_100)).0));
        assert!(!crate::shop::med::has_policy(&parse("larp-mod-state 3\ncash 100\n").lines));
    }

    #[test]
    fn furniture_follows_the_cash_snapshot_and_does_not_leak_into_older_slots() {
        with_slots(|dll, built_in| {
            let before = vec!["layout 504d4805 00000000 -7444 670 2.67 90 1".into()];
            let mut after = before.clone();
            after.push("furniture 504d4805 a0000001".into());
            after.push("layout 504d4805 a0000001 -7440 669 2.67 45 0".into());
            let text = compose(dll, "-", &after, Some(100), &[(200, 1000, before.clone())]);
            std::fs::write(file_of(dll), text).unwrap();
            assert_eq!(read_state(dll, Some(100), None).unwrap().lines, after);
            assert_eq!(read_state(dll, Some(200), None).unwrap().lines, before);
            let other = SaveSeen { name: "SARC0000".into(), ..dll.clone() };
            assert!(read_state(&other, Some(100), None).unwrap().lines.is_empty());
            let old = SaveSeen { mod_dir: built_in.mod_dir.clone(), ..other.clone() };
            std::fs::write(file_of(&old), compose(&old, "-", &["h 504d4805".into()], Some(100), &[])).unwrap();
            let legacy = read_state(&other, Some(100), Some(&built_in.mod_dir)).unwrap();
            assert_eq!(legacy.lines, ["h 504d4805"]);
        });
    }

    #[test]
    fn hangar_follows_the_selected_cash_snapshot_and_slot() {
        use crate::shoprooms::hangar::Hangar;
        with_slots(|dll, _| {
            let now = vec!["a fac10001 1 cb7d618d".to_string()];
            let before = vec!["a fac10001 0".to_string()];
            let text = compose(dll, "-", &now, Some(100), &[(200, 1000, before.clone()), (300, 2000, vec![])]);
            std::fs::write(file_of(dll), text).unwrap();
            let load = |cash| read_state(dll, Some(cash), None).unwrap().hangar;
            assert_eq!(load(100), Hangar::parse(&now).unwrap());
            assert_eq!(load(200), Hangar::parse(&before).unwrap());
            assert_eq!(load(300), Hangar::default());
            let other = SaveSeen { name: "SARC0000".into(), ..dll.clone() };
            assert_eq!(read_state(&other, Some(100), None).unwrap().hangar, Hangar::default());
            let broken = compose(dll, "-", &["a fac10001 2 cb7d618d".into()], Some(100), &[]);
            std::fs::write(file_of(dll), broken).unwrap();
            assert!(read_state(dll, Some(100), None).is_err());
        });
    }

    #[test]
    fn buckme_restore_is_bound_to_slot_version_and_matching_total() {
        with_slots(|dll, _| {
            let lines = vec!["buckme 3000000 80000000000000000000000500000001 80000000000000000000000500000002".into()];
            std::fs::write(file_of(dll), compose(dll, "-", &lines, Some(3_001_000), &[])).unwrap();
            assert!(read_state(dll, Some(401_000), None).unwrap().buckme.is_some());
            assert!(read_state(dll, Some(401_001), None).unwrap().buckme.is_none());
            assert!(read_state(dll, Some(3_001_000), None).unwrap().buckme.is_none());
            let newer = SaveSeen { version: 2, ..dll.clone() };
            assert!(read_state(&newer, Some(401_000), None).unwrap().buckme.is_none());
        });
    }

    #[test]
    fn dll_carries_over_one_slot_without_writing_to_either_folder() {
        with_slots(|dll, built_in| {
            let original = compose(built_in, "-", &["s amount 700".into(), "l lot 50".into()], Some(300), &[(1000, 500, vec![])]);
            let cars = "larp-lot 1\ncontainer SARC0015\nbays 50\nlot-rt bay1 model 000000000000001a\n";
            let lot = built_in.mod_dir.join("lot-SARC0015.txt");
            std::fs::write(file_of(built_in), &original).unwrap();
            std::fs::write(&lot, cars).unwrap();
            let load = |save, cash| read_state(save, Some(cash), Some(&built_in.mod_dir)).unwrap();
            let slot = load(dll, 300);
            assert_eq!(slot.lines, ["s amount 700", "l lot 50"]);
            assert_eq!(slot.lot.as_deref(), Some(cars));
            let before_purchase = load(dll, 1000);
            assert!(before_purchase.lines.is_empty() && before_purchase.lot.is_none());
            let other = SaveSeen { name: "SARC0000".into(), ..dll.clone() };
            assert!(load(&other, 300).lines.is_empty());
            assert_eq!(std::fs::read_dir(&dll.mod_dir).unwrap().count(), 0);
            assert_eq!(std::fs::read_to_string(file_of(built_in)).unwrap(), original);
            assert_eq!(std::fs::read_to_string(lot).unwrap(), cars);
        });
    }

    #[test]
    fn dll_wins_even_at_lower_version_and_never_mixes_lots() {
        with_slots(|dll, built_in| {
            let original = compose(built_in, "-", &["s amount 700".into(), "l lot 50".into()], Some(300), &[]);
            std::fs::write(file_of(built_in), original).unwrap();
            std::fs::write(built_in.mod_dir.join("lot-SARC0015.txt"), "larp-lot 1\ncontainer SARC0015\nbays 50\n").unwrap();
            let load = || read_state(dll, Some(300), Some(&built_in.mod_dir));
            std::fs::write(legacy_file_of(dll), "larp-business 1\ncontainer SARC0015 version 1\nb 4d4a6161 1 15\n").unwrap();
            assert_eq!(load().unwrap().lines, ["b 4d4a6161 1 15"]);
            std::fs::write(file_of(dll), compose(dll, "-", &["s amount 40".into()], Some(300), &[])).unwrap();
            let slot = load().unwrap();
            assert_eq!(slot.lines, ["s amount 40"]);
            assert!(slot.lot.is_none());
            std::fs::write(file_of(dll), compose(dll, "-", &["l lot 50".into()], Some(300), &[])).unwrap();
            assert!(load().is_err());
            std::fs::write(dll.mod_dir.join("lot-SARC0015.txt"), "larp-lot 1\ncontainer SARC0000\nbays 50\n").unwrap();
            assert!(load().is_err());
        });
    }

    #[test]
    fn unreadable_or_mismatched_dll_files_block_fallback() {
        with_slots(|dll, built_in| {
            std::fs::write(file_of(built_in), compose(built_in, "-", &["s amount 700".into()], Some(300), &[])).unwrap();
            let load = || read_state(dll, Some(300), Some(&built_in.mod_dir));
            std::fs::write(dll.mod_dir.join("lot-SARC0015.txt"), "larp-lot 1\ncontainer SARC0015\nbays 50\n").unwrap();
            assert!(load().is_err());
            for text in ["", "larp-mod-state 3\n", "larp-mod-state 4\ncontainer SARC0015 version 1\n", "larp-mod-state 3\ncontainer SARC0000 version 1\n"] {
                std::fs::write(file_of(dll), text).unwrap();
                assert!(load().is_err());
                assert_eq!(std::fs::read_to_string(file_of(dll)).unwrap(), text);
            }
            std::fs::write(file_of(dll), [0xff]).unwrap();
            assert!(load().is_err());
        });
    }

    #[test]
    fn parses_every_version_and_ignores_unknown_lines() {
        let v1 = "larp-business 1\ncontainer SARC0015 version 28\nfrom SARC0015\nb 4d4a6161 1 1567370531 # Bump & Grind Coffee\n";
        let p = parse(v1);
        assert_eq!((p.version, p.written, p.cash), (1, Some(28), None));
        assert_eq!(p.lines, vec!["b 4d4a6161 1 1567370531".to_owned()]);
        let v2 = "larp-mod-state 2\ncontainer SARC0015 version 30\nfrom SARC0015 version 28\nb 4d4a6161 1 15\ne op 1 owned 1 stock 4 future 9\nz something new\n";
        let p = parse(v2);
        assert_eq!((p.version, p.written), (2, Some(30)));
        let e: Vec<Vec<&str>> = tagged(&p.lines, "e").collect();
        assert_eq!(e.len(), 1);
        assert_eq!(field::<u32>(&e[0], "stock"), Some(4));
        assert_eq!(field::<u32>(&e[0], "missing"), None);
        assert_eq!(tagged(&p.lines, "b").count(), 1);
    }

    #[test]
    fn the_saves_cash_picks_the_state() {
        let seen = SaveSeen { name: "SARC0015".into(), version: 31, mod_dir: PathBuf::from(".") };
        // Now: two businesses at cash 940,000; a minute ago one at 1,000,000.
        let now = vec!["b 4d4a6161 1 15 # Bump".to_owned(), "b ea17bc53 1 20 # RON".to_owned()];
        let before = vec!["b 4d4a6161 1 15 # Bump".to_owned()];
        let text = compose(&seen, "SARC0015 version 30", &now, Some(940_000), &[(1_000_000, 1800, before.clone())]);
        let p = parse(&text);
        assert_eq!((p.version, p.cash, p.earlier.len()), (3, Some(940_000), 1));
        // The save has the purchase's money taken: the state now.
        assert_eq!(choose(&p, Some(940_000)).0.len(), 2);
        // The save was taken before it: the state before it.
        assert_eq!(choose(&p, Some(1_000_000)).0, vec!["b 4d4a6161 1 15".to_owned()]);
        // Neither: the state now, with a warning.
        let (l, why) = choose(&p, Some(5));
        assert_eq!(l.len(), 2);
        assert!(why.contains("NO recorded state"));
        // Owners never see the earlier states' lines.
        assert_eq!(tagged(&p.lines, "b").count(), 2);
    }
}
