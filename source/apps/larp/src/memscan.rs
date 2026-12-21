//! A difference scan for the phone home screen's selection (lead,
//! 2026-12-11: the owner "cant use dpad to select app"; the screen read-back
//! of runs 227-230 never saw the cursor). A test tool, driven by the phone
//! drive (`shopphone.rs`, steps `scan:<slot>` and `scanend`): nothing runs
//! unless a drive asks.
//!
//! At the first step every committed, writable, cacheable private or mapped
//! region in the title's address range (4 GiB up) is copied (smaller regions
//! first, at most `LARP_SCAN_TOTAL_MB`, 5,000 by default). At the second
//! step each aligned 32-bit word is compared with the copy: those that
//! changed are kept with both values, and the copy is let go. From then on
//! only the kept words are read, and a word stays while it is a function of
//! the cursor's slot: the same value whenever the cursor is on the same
//! slot (the drive's moves bring it back to slots it was on). Any encoding
//! passes this (an index, an index + 1, a pointer to the chosen item, a
//! float place), a byte or half inside the word too; counters, timers and
//! "last button" fields fail it. `scanend` writes what is left, with each
//! word's value per step, to the log and to `scan.tsv` in `LARP_CAPTURE`.
//!
//! Memory is read with ReadProcessMemory (a region freed meanwhile fails
//! the read; it never faults). Read only, except `scanpoke`.

use std::sync::Mutex;

#[cfg(target_os = "linux")]
use larp_loader::win::{GetCurrentProcess, GetCurrentThreadStackLimits, ReadProcessMemory, VirtualQuery, WriteProcessMemory};
#[cfg(windows)]
unsafe extern "system" {
    fn GetCurrentProcess() -> isize;
    fn ReadProcessMemory(process: isize, at: usize, to: *mut u8, len: usize, read: *mut usize) -> i32;
    fn WriteProcessMemory(process: isize, at: usize, from: *const u8, len: usize, written: *mut usize) -> i32;
    fn VirtualQuery(at: usize, info: *mut Info, len: usize) -> usize;
    fn GetCurrentThreadStackLimits(low: *mut usize, high: *mut usize);
}

/// The calling thread's stack (run 236: the only words that followed the
/// slot exactly were the scanner's own argument on its stack, and writing
/// them crashed the run).
fn own_stack() -> (usize, usize) {
    let (mut low, mut high) = (0usize, 0usize);
    // SAFETY: two outputs.
    unsafe { GetCurrentThreadStackLimits(&mut low, &mut high) };
    (low, high)
}

/// MEMORY_BASIC_INFORMATION (x64).
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Info {
    base: usize,
    allocation_base: usize,
    allocation_protect: u32,
    partition: u16,
    pad: u16,
    size: usize,
    state: u32,
    protect: u32,
    kind: u32,
    pad2: u32,
}

const MEM_COMMIT: u32 = 0x1000;
const MEM_IMAGE: u32 = 0x100_0000;
const WRITABLE: u32 = 0x04 | 0x08 | 0x40 | 0x80;
/// Guard, no-cache and write-combine (reading those is slow or traps).
const ODD: u32 = 0x100 | 0x200 | 0x400;

fn read_into(at: usize, to: &mut [u8]) -> bool {
    let mut got = 0usize;
    // SAFETY: writes at most `to.len()` bytes into `to`; fails, not faults,
    // on memory that cannot be read.
    let ok = unsafe { ReadProcessMemory(GetCurrentProcess(), at, to.as_mut_ptr(), to.len(), &mut got) };
    ok != 0 && got == to.len()
}

fn read_u32(at: usize) -> Option<u32> {
    let mut b = [0u8; 4];
    read_into(at, &mut b).then(|| u32::from_le_bytes(b))
}

/// The regions scanned: committed, writable, cacheable, not an image, from
/// 4 GiB up; smaller first, up to `total` bytes.
fn regions(total: usize) -> (Vec<(usize, usize)>, String) {
    let mut all = Vec::new();
    let mut at = 1usize << 32;
    let end = 1usize << 47;
    let mut info = Info::default();
    while at < end {
        // SAFETY: VirtualQuery fills `info` for the region at `at`.
        if unsafe { VirtualQuery(at, &mut info, std::mem::size_of::<Info>()) } == 0 {
            break;
        }
        let next = info.base.saturating_add(info.size.max(0x1000));
        let (sl, sh) = own_stack();
        let on_stack = info.base < sh && info.base + info.size > sl;
        if info.state == MEM_COMMIT && info.kind != MEM_IMAGE && info.protect & WRITABLE != 0 && info.protect & ODD == 0 && !on_stack {
            all.push((info.base, info.size));
        }
        if next <= at {
            break;
        }
        at = next;
    }
    let found: usize = all.iter().map(|r| r.1).sum();
    let mut by_size = all.clone();
    by_size.sort_by_key(|r| r.1);
    let mut taken = Vec::new();
    let mut sum = 0usize;
    for r in by_size {
        if sum + r.1 > total {
            continue;
        }
        sum += r.1;
        taken.push(r);
    }
    taken.sort();
    let biggest = all.iter().map(|r| r.1).max().unwrap_or(0);
    let note = format!("{} regions of {} MB found (biggest {} MB); {} taken, {} MB", all.len(), found >> 20, biggest >> 20, taken.len(), sum >> 20);
    (taken, note)
}

struct Scan {
    /// The cursor's slot at each step so far.
    slots: Vec<usize>,
    /// Step 0: the regions and their copies.
    copy: Vec<(usize, Vec<u8>)>,
    /// Step 1: the words that changed, both values (16 bytes each).
    first: Vec<(usize, u32, u32)>,
    /// From step 2: the kept words and their value at each step.
    kept: Vec<(usize, Vec<u32>)>,
    /// Too many changed words at step 1: the scan gave up.
    gave_up: bool,
}

static SCAN: Mutex<Option<Scan>> = Mutex::new(None);
/// Most words kept at step 1.
const MOST: usize = 60_000_000;

fn total_mb() -> usize {
    std::env::var("LARP_SCAN_TOTAL_MB").ok().and_then(|v| v.parse().ok()).unwrap_or(5000)
}

/// One step: the cursor is now on `slot` (0..14 row by row; the drive
/// knows it from its own moves).
pub(crate) fn step(slot: usize) {
    let started = std::time::Instant::now();
    let mut guard = SCAN.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        let (list, note) = regions(total_mb() << 20);
        let mut copy = Vec::with_capacity(list.len());
        let mut bytes = 0usize;
        for (base, size) in list {
            let mut b = vec![0u8; size];
            if read_into(base, &mut b) {
                bytes += size;
                copy.push((base, b));
            }
        }
        tracing::info!("memscan: step 0 (slot {slot}): {note}; {} regions copied, {} MB, in {} ms", copy.len(), bytes >> 20, started.elapsed().as_millis());
        *guard = Some(Scan { slots: vec![slot], copy, first: Vec::new(), kept: Vec::new(), gave_up: false });
        return;
    }
    let Some(s) = guard.as_mut() else { return };
    if s.gave_up {
        return;
    }
    let n = s.slots.len();
    s.slots.push(slot);
    if n == 1 {
        // Every word that changed, with both values.
        let copy = std::mem::take(&mut s.copy);
        let mut buf = Vec::new();
        for (base, old) in &copy {
            buf.resize(old.len(), 0);
            if !read_into(*base, &mut buf) {
                continue;
            }
            for (i, (a, b)) in old.chunks_exact(4).zip(buf.chunks_exact(4)).enumerate() {
                if a != b {
                    if s.first.len() >= MOST {
                        s.gave_up = true;
                        break;
                    }
                    s.first.push((base + i * 4, u32::from_le_bytes([a[0], a[1], a[2], a[3]]), u32::from_le_bytes([b[0], b[1], b[2], b[3]])));
                }
            }
            if s.gave_up {
                break;
            }
        }
        drop(copy);
        if s.gave_up {
            s.first = Vec::new();
            tracing::warn!("memscan: step 1: more than {MOST} words changed; the scan gave up");
            return;
        }
        // Only words that changed with the cursor's slot.
        if s.slots[0] == s.slots[1] {
            s.first.clear();
        }
        tracing::info!("memscan: step 1 (slot {slot}): {} words changed, in {} ms", s.first.len(), started.elapsed().as_millis());
        return;
    }
    // Read the kept words (page by page) and keep those still a function
    // of the slot.
    let slots = s.slots.clone();
    let mut page_at = usize::MAX;
    let mut page = vec![0u8; 0x1000];
    let mut page_ok = false;
    if n == 2 {
        // (From the compact step-1 list: only the words that pass become
        // full entries.)
        let first = std::mem::take(&mut s.first);
        for (at, v0, v1) in first {
            let p = at & !0xfff;
            if p != page_at {
                page_at = p;
                page_ok = read_into(p, &mut page);
            }
            if !page_ok {
                continue;
            }
            let o = at - p;
            let v = u32::from_le_bytes([page[o], page[o + 1], page[o + 2], page[o + 3]]);
            if (slots[0] != slot || v0 == v) && (slots[1] != slot || v1 == v) {
                s.kept.push((at, vec![v0, v1, v]));
            }
        }
        tracing::info!("memscan: step 2 (slot {slot}): {} words left, in {} ms", s.kept.len(), started.elapsed().as_millis());
        return;
    }
    s.kept.retain_mut(|(at, values)| {
        let p = *at & !0xfff;
        if p != page_at {
            page_at = p;
            page_ok = read_into(p, &mut page);
        }
        if !page_ok {
            return false;
        }
        let o = *at - p;
        let v = u32::from_le_bytes([page[o], page[o + 1], page[o + 2], page[o + 3]]);
        values.push(v);
        // The same slot before: the same value.
        (0..n).filter(|&j| slots[j] == slot).all(|j| values[j] == v)
    });
    tracing::info!("memscan: step {n} (slot {slot}): {} words left, in {} ms", s.kept.len(), started.elapsed().as_millis());
}

/// How a kept word's values follow the slots.
fn kind_of(slots: &[usize], values: &[u32]) -> &'static str {
    let follows = |f: &dyn Fn(usize) -> u32| slots.iter().zip(values).all(|(s, v)| f(*s) == *v);
    if follows(&|s| s as u32) {
        "index"
    } else if follows(&|s| s as u32 + 1) {
        "index+1"
    } else if follows(&|s| s as u32 & 0xff) || slots.iter().zip(values).all(|(s, v)| (*v & 0xff) == *s as u32) {
        "index (low byte)"
    } else if slots.iter().zip(values).all(|(s, v)| (*v >> 8 & 0xff) == *s as u32) {
        "index (byte 1)"
    } else if slots.iter().zip(values).all(|(s, v)| (*v >> 16 & 0xff) == *s as u32) {
        "index (byte 2)"
    } else if slots.iter().zip(values).all(|(s, v)| (*v >> 24) == *s as u32) {
        "index (byte 3)"
    } else {
        // Distinct slots, distinct values: an encoding of the slot.
        let mut pairs: Vec<(usize, u32)> = slots.iter().copied().zip(values.iter().copied()).collect();
        pairs.sort();
        pairs.dedup();
        let mut vals: Vec<u32> = pairs.iter().map(|p| p.1).collect();
        vals.sort();
        vals.dedup();
        if vals.len() == pairs.len() { "one value per slot" } else { "shared values" }
    }
}

/// The words left, written out; the scan ends.
pub(crate) fn end() {
    let Some(s) = SCAN.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
    let mut text = String::from("address\tregion\tkind\tvalues per step\n");
    let mut info = Info::default();
    let mut listed = 0;
    let mut kinds: Vec<(&str, usize)> = Vec::new();
    for (at, values) in &s.kept {
        let kind = kind_of(&s.slots, values);
        match kinds.iter_mut().find(|k| k.0 == kind) {
            Some(k) => k.1 += 1,
            None => kinds.push((kind, 1)),
        }
        if listed >= 400 && kind == "shared values" {
            continue;
        }
        listed += 1;
        // SAFETY: as in `regions`.
        unsafe { VirtualQuery(*at, &mut info, std::mem::size_of::<Info>()) };
        let vals: Vec<String> = values.iter().map(|v| format!("{v:#x}")).collect();
        text.push_str(&format!("{at:#x}\t{:#x}+{:#x} ({} MB, alloc {:#x})\t{kind}\t{}\n", info.base, at - info.base, info.size >> 20, info.allocation_base, vals.join(" ")));
        if kind != "shared values" && listed <= 60 {
            tracing::info!("memscan: left {at:#x} ({kind}; region {:#x}, {} MB): {}", info.base, info.size >> 20, vals.join(" "));
        }
    }
    tracing::info!("memscan: end: slots {:?}; {} words left; by kind {:?}", s.slots, s.kept.len(), kinds);
    if let Some(dir) = std::env::var_os("LARP_CAPTURE") {
        let _ = std::fs::write(std::path::PathBuf::from(dir).join("scan.tsv"), text);
    }
    *POKE.lock().unwrap_or_else(|e| e.into_inner()) = s.kept.iter().filter(|(_, v)| kind_of(&s.slots, v).starts_with("index")).map(|(a, v)| (*a, kind_of(&s.slots, v), v.last().copied().unwrap_or(0))).collect();
}

/// The index words found (address, kind, last value), for `poke`.
static POKE: Mutex<Vec<(usize, &'static str, u32)>> = Mutex::new(Vec::new());

/// Writes `slot` into every index word found (as its kind says), to see
/// whether the game's ring moves: a test (`scanpoke:<slot>`).
pub(crate) fn poke(slot: usize) {
    if std::env::var("LARP_SCAN_POKE").as_deref() != Ok("1") {
        tracing::info!("memscan: poke left out (LARP_SCAN_POKE is not 1)");
        return;
    }
    for &(at, kind, _) in POKE.lock().unwrap_or_else(|e| e.into_inner()).iter() {
        let Some(old) = read_u32(at) else { continue };
        let new = match kind {
            "index" => slot as u32,
            "index+1" => slot as u32 + 1,
            "index (low byte)" => old & !0xff | slot as u32,
            "index (byte 1)" => old & !0xff00 | (slot as u32) << 8,
            "index (byte 2)" => old & !0xff_0000 | (slot as u32) << 16,
            "index (byte 3)" => old & !0xff00_0000 | (slot as u32) << 24,
            _ => continue,
        };
        let mut done = 0usize;
        // SAFETY: four bytes from `new` into a word the scan found
        // writable; fails, not faults, if it went away.
        let ok = unsafe { WriteProcessMemory(GetCurrentProcess(), at, (&raw const new).cast(), 4, &mut done) } != 0;
        tracing::info!("memscan: poke {at:#x} ({kind}): {old:#x} -> {new:#x} ({})", if ok { "written" } else { "NOT written" });
    }
}

/// The index words' values now (the drive logs them at each frame).
pub(crate) fn values() -> String {
    POKE.lock().unwrap_or_else(|e| e.into_inner()).iter().take(8).map(|&(at, kind, _)| format!("{at:#x} {kind} = {}", read_u32(at).map_or("?".to_owned(), |v| format!("{v:#x}")))).collect::<Vec<_>>().join("; ")
}

// ---------------------------------------------------------------------------
// An exact-value scan of all of the title's writable memory (no copy): the
// words or bytes equal to the slot (or the slot + 1) at the first step,
// kept while they follow the slot.

struct Exact {
    slots: Vec<usize>,
    /// (address, kind: 0 u32 = slot, 1 u32 = slot + 1, 2 u8 = slot), values.
    kept: Vec<(usize, u8)>,
}

static EXACT: Mutex<Option<Exact>> = Mutex::new(None);
const EXACT_MOST: usize = 80_000_000;

fn want(kind: u8, slot: usize) -> u32 {
    if kind == 1 { slot as u32 + 1 } else { slot as u32 }
}

/// One step of the exact-value scan: the cursor is on `slot` now.
pub(crate) fn exact(slot: usize) {
    let started = std::time::Instant::now();
    let mut guard = EXACT.lock().unwrap_or_else(|e| e.into_inner());
    let Some(e) = guard.as_mut() else {
        let (list, note) = regions(usize::MAX);
        let mut kept = Vec::new();
        let mut buf = vec![0u8; 64 << 20];
        let (w0, w1, b0) = (slot as u32, slot as u32 + 1, slot as u8);
        'all: for (base, size) in list {
            let mut off = 0;
            while off < size {
                let n = (size - off).min(buf.len());
                if !read_into(base + off, &mut buf[..n]) {
                    off += n;
                    continue;
                }
                for (i, w) in buf[..n].chunks_exact(4).enumerate() {
                    let v = u32::from_le_bytes([w[0], w[1], w[2], w[3]]);
                    let at = base + off + i * 4;
                    if v == w0 {
                        kept.push((at, 0));
                    } else if v == w1 {
                        kept.push((at, 1));
                    }
                    for (j, &byte) in w.iter().enumerate() {
                        // (A byte equal to the slot in a word that is not
                        // itself the slot.)
                        if byte == b0 && v != w0 {
                            kept.push((at + j, 2));
                        }
                    }
                    if kept.len() >= EXACT_MOST {
                        tracing::warn!("memscan: exact: more than {EXACT_MOST} matches; the rest of memory is left out");
                        break 'all;
                    }
                }
                off += n;
            }
        }
        tracing::info!("memscan: exact step 0 (slot {slot}): {note}; {} matches in {} ms", kept.len(), started.elapsed().as_millis());
        *guard = Some(Exact { slots: vec![slot], kept });
        return;
    };
    e.slots.push(slot);
    let mut page_at = usize::MAX;
    let mut page = vec![0u8; 0x1000];
    let mut page_ok = false;
    e.kept.retain(|&(at, kind)| {
        let p = at & !0xfff;
        if p != page_at {
            page_at = p;
            page_ok = read_into(p, &mut page);
        }
        if !page_ok {
            return false;
        }
        let o = at - p;
        if kind == 2 {
            return u32::from(page[o]) == want(kind, slot);
        }
        if o + 4 > page.len() {
            return false;
        }
        u32::from_le_bytes([page[o], page[o + 1], page[o + 2], page[o + 3]]) == want(kind, slot)
    });
    let n = e.slots.len() - 1;
    tracing::info!("memscan: exact step {n} (slot {slot}): {} left in {} ms", e.kept.len(), started.elapsed().as_millis());
    if e.kept.len() <= 40 {
        let mut info = Info::default();
        for &(at, kind) in e.kept.iter().take(40) {
            // SAFETY: as in `regions`.
            unsafe { VirtualQuery(at, &mut info, std::mem::size_of::<Info>()) };
            tracing::info!("memscan: exact left {at:#x} ({}; region {:#x}, {} KB, allocation {:#x})", ["u32 = slot", "u32 = slot + 1", "byte = slot"][usize::from(kind)], info.base, info.size >> 10, info.allocation_base);
        }
    }
}
