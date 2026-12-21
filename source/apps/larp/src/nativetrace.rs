//! A trace of the script natives the title calls (`LARP_NATIVE_TRACE=<file>`),
//! for finding what the game's own scripts use (phone-mod\FINDINGS.md).
//!
//! Every native handler takes one lock, the title's 0x14aad44e0, through
//! the title's general lock function at +0x4b40. That function is detoured:
//! a call for that lock counts its return address, which lies in the
//! handler. A thread of ours writes, once a second, the natives first seen
//! and the rare ones whose count moved, and every ten seconds all counts
//! (`<file>.counts`). Nothing of the title's data is written.
//!
//! Each count is kept per calling script: the key is the script thread's
//! name hash (GtaThread +0x2b8; 0 off a script thread) and the return rva;
//! the lines read "<script hash>:<rva>". `LARP_NATIVE_TRACE_SCRIPTS=<name
//! hash>,...` (hex): only those scripts' calls are counted.

use crate::modaddr::Addr;
use std::io::Write as _;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// The title's general lock function and its first instructions (six
/// pushes: no relative operand).
const LOCK_FN: Addr = Addr(0x4b40);
const LOCK_ENTRY: &[u8] = &[0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53];
/// The lock the native handlers take.
const NATIVE_LOCK: Addr = Addr(0xaad_44e0);
/// A native counted this often or less is listed each second it moves.
const RARE: u32 = 400;

const SLOTS: usize = 1 << 15;
static KEYS: [AtomicU64; SLOTS] = [const { AtomicU64::new(0) }; SLOTS];
static COUNTS: [AtomicU32; SLOTS] = [const { AtomicU32::new(0) }; SLOTS];
static ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static LOCK_AT: AtomicUsize = AtomicUsize::new(0);
static IMAGE: AtomicUsize = AtomicUsize::new(0);
/// The scripts counted (none: every caller).
static SCRIPTS: [AtomicU32; 32] = [const { AtomicU32::new(0) }; 32];
static SCRIPT_COUNT: AtomicUsize = AtomicUsize::new(0);

/// The name hash of the calling script thread: the title's TLS slot (what
/// the lock function's `[gs:58h][0]` reads once larp redirects it) +0x1478, the VM context; +8 its thread; +0x2b8 the
/// name (VISE re-deep, zones-pathfind-scripts 3.2-3.3). 0 when unset.
fn caller_script() -> u32 {
    let t: usize;
    // SAFETY: the thread's own TLS array pointer; read only.
    unsafe { std::arch::asm!("mov {}, gs:[0x58]", out(reg) t, options(nostack, readonly, preserves_flags)) };
    // SAFETY: the lock function reads slot 0 of this array on every thread,
    // so it is mapped; each pointer after it is checked for null and lies in
    // the title's script objects while a native runs.
    unsafe {
        if t == 0 {
            return 0;
        }
        let Some(index) = larp_loader::title_tls_index() else { return 0 };
        let slot0 = *((t + index as usize * 8) as *const usize);
        if slot0 == 0 {
            return 0;
        }
        let ctx = *((slot0 + 0x1478) as *const usize);
        if ctx == 0 {
            return 0;
        }
        let thread = *((ctx + 8) as *const usize);
        if thread == 0 {
            return 0;
        }
        *((thread + 0x2b8) as *const u32)
    }
}

/// In place of the title's lock function: counts the caller when the lock
/// is the natives', then goes on into the function as it was, with its
/// arguments and stack as they came.
#[unsafe(naked)]
unsafe extern "C" fn hook() {
    core::arch::naked_asm!(
        "cmp rcx, qword ptr [rip + {lock}]",
        "jne 2f",
        "push rcx",
        "push rdx",
        "push r8",
        "push r9",
        "sub rsp, 0x28",
        "mov rcx, qword ptr [rsp + 0x48]",
        "call {record}",
        "add rsp, 0x28",
        "pop r9",
        "pop r8",
        "pop rdx",
        "pop rcx",
        "2:",
        "jmp qword ptr [rip + {original}]",
        lock = sym LOCK_AT,
        record = sym record,
        original = sym ORIGINAL,
    );
}

/// Counts the return address `ret` (an address in a native handler).
extern "C" fn record(ret: usize) {
    let rva = ret.wrapping_sub(IMAGE.load(Ordering::Relaxed)) as u32;
    if rva == 0 {
        return;
    }
    let script = caller_script();
    let n = SCRIPT_COUNT.load(Ordering::Relaxed);
    if n > 0 && !(0..n).any(|k| SCRIPTS[k].load(Ordering::Relaxed) == script) {
        return;
    }
    let rva = (u64::from(script) << 32) | u64::from(rva);
    let mut i = ((rva ^ (rva >> 29)).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 49) as usize;
    for _ in 0..SLOTS {
        let k = KEYS[i].load(Ordering::Relaxed);
        if k == rva {
            COUNTS[i].fetch_add(1, Ordering::Relaxed);
            return;
        }
        if k == 0 {
            match KEYS[i].compare_exchange(0, rva, Ordering::Relaxed, Ordering::Relaxed) {
                Ok(_) => {
                    COUNTS[i].fetch_add(1, Ordering::Relaxed);
                    return;
                }
                Err(other) if other == rva => {
                    COUNTS[i].fetch_add(1, Ordering::Relaxed);
                    return;
                }
                Err(_) => {}
            }
        }
        i = (i + 1) & (SLOTS - 1);
    }
}

/// Places the trace when `LARP_NATIVE_TRACE` names a file. Call before the
/// title runs, with the image mapped at `image`.
pub(crate) fn install(image: usize) {
    let Ok(path) = std::env::var("LARP_NATIVE_TRACE") else { return };
    if path.is_empty() {
        return;
    }
    IMAGE.store(image, Ordering::Relaxed);
    LOCK_AT.store(image + NATIVE_LOCK, Ordering::Relaxed);
    // Run 201: slot 0 is not the title's in larp; every count read script 0.
    tracing::info!("native trace: the title's TLS slot is {:?} now", larp_loader::title_tls_index());
    if let Ok(list) = std::env::var("LARP_NATIVE_TRACE_SCRIPTS") {
        let hashes: Vec<u32> = list.split(',').filter_map(|h| u32::from_str_radix(h.trim().trim_start_matches("0x"), 16).ok()).take(32).collect();
        for (k, &h) in hashes.iter().enumerate() {
            SCRIPTS[k].store(h, Ordering::Relaxed);
        }
        SCRIPT_COUNT.store(hashes.len(), Ordering::Release);
        tracing::info!("native trace: only the scripts {hashes:08x?}");
    }
    // SAFETY: the entry bytes are compared before anything is written; they
    // are whole instructions without a relative operand; the hook keeps the
    // function's arguments and stack and lives as long as the process; no
    // title code runs yet.
    match unsafe { larp_loader::detour(image + LOCK_FN, LOCK_ENTRY, &[], hook as *const () as usize, &ORIGINAL) } {
        Ok(()) => tracing::info!("native trace: on (LARP_NATIVE_TRACE), writing {path}"),
        Err(e) => {
            tracing::warn!("native trace: the lock function at title+{LOCK_FN:#x} not detoured: {e}; no trace");
            return;
        }
    }
    let _ = std::thread::Builder::new().name("larp native trace".into()).spawn(move || write(&path));
}

fn write(path: &str) {
    let Ok(mut events) = std::fs::File::create(path) else {
        tracing::warn!("native trace: {path} cannot be made");
        return;
    };
    let _ = writeln!(events, "# ms since the trace began, wall clock, kind (first|rare), calling script's name hash:return rva in the handler, count");
    let started = Instant::now();
    let mut before = vec![0u32; SLOTS];
    let mut tick = 0u64;
    loop {
        std::thread::sleep(Duration::from_secs(1));
        tick += 1;
        let ms = started.elapsed().as_millis();
        let clock = clock();
        for i in 0..SLOTS {
            let key = KEYS[i].load(Ordering::Relaxed);
            if key == 0 {
                continue;
            }
            let count = COUNTS[i].load(Ordering::Relaxed);
            if count == before[i] {
                continue;
            }
            if before[i] == 0 {
                let _ = writeln!(events, "{ms} {clock} first {:08x}:{:#x} {count}", key >> 32, key as u32);
            } else if count <= RARE {
                let _ = writeln!(events, "{ms} {clock} rare {:08x}:{:#x} {count}", key >> 32, key as u32);
            }
            before[i] = count;
        }
        let _ = events.flush();
        if tick % 10 == 0 {
            let mut all = String::from("# calling script's name hash:return rva in the handler, calls so far\n");
            for i in 0..SLOTS {
                let key = KEYS[i].load(Ordering::Relaxed);
                if key != 0 {
                    all.push_str(&format!("{:08x}:{:#x} {}\n", key >> 32, key as u32, COUNTS[i].load(Ordering::Relaxed)));
                }
            }
            let _ = std::fs::write(format!("{path}.counts"), all);
        }
    }
}

/// The local-free wall clock as HH:MM:SS (UTC), for matching the trace to
/// what was done in the game.
fn clock() -> String {
    let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    format!("{:02}:{:02}:{:02}Z", s / 3600 % 24, s / 60 % 60, s % 60)
}
