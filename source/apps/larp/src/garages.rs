//! A read-only probe of the title's garages (`LARP_GARAGE_PROBE=1`): every
//! 30 seconds a thread of ours logs the title's garage list and its table
//! of vehicles stored in safehouse garages. Nothing of the title is
//! written. Offsets are for the one build the hooks table knows
//! (fault-sites notes: phone-mod\FINDINGS.md).

use crate::modaddr::Addr;
use std::time::Duration;

/// The garage list: a pointer, then a u16 count and a u16 capacity.
const LIST_AT: Addr = Addr(0xa9e_90e8);
const COUNT_AT: Addr = Addr(0xa9e_90f0);
/// The number of safehouses (i32).
const SAFEHOUSES_AT: Addr = Addr(0xa9e_9104);
/// Two stored vehicles of [`SLOT`] bytes per safehouse.
const STORED_AT: Addr = Addr(0xa9e_9110);
const GARAGE: usize = 0x60;
const SLOT: usize = 0xe0;
/// Safehouses logged at most.
const MOST: usize = 32;

unsafe extern "system" {
    fn GetCurrentProcess() -> isize;
    fn ReadProcessMemory(process: isize, at: usize, to: *mut u8, len: usize, read: *mut usize) -> i32;
}

/// `len` bytes of our own process at `at`, or None where they cannot be
/// read (the title may free the list while we look).
fn read(at: usize, len: usize) -> Option<Vec<u8>> {
    let mut to = vec![0u8; len];
    let mut got = 0usize;
    // SAFETY: the call writes at most `len` bytes into `to` and fails, not
    // faults, on memory that is not readable.
    let ok = unsafe { ReadProcessMemory(GetCurrentProcess(), at, to.as_mut_ptr(), len, &mut got) };
    (ok != 0 && got == len).then_some(to)
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn f32_at(b: &[u8], at: usize) -> f32 {
    f32::from_bits(u32_at(b, at))
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Starts the probe when `LARP_GARAGE_PROBE=1`, with the image at `image`.
pub(crate) fn install(image: usize) {
    if std::env::var("LARP_GARAGE_PROBE").as_deref() != Ok("1") {
        return;
    }
    tracing::info!("garage probe: on (LARP_GARAGE_PROBE), read only, every 30 s");
    let _ = std::thread::Builder::new().name("larp garage probe".into()).spawn(move || {
        let mut last = String::new();
        let mut tables = false;
        loop {
            std::thread::sleep(Duration::from_secs(30));
            if !tables {
                tables = database(image);
            }
            let text = snapshot(image);
            if text != last {
                for line in text.lines() {
                    tracing::info!("garage probe: {line}");
                }
                last = text;
            }
        }
    });
}

fn snapshot(image: usize) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    let Some(head) = read(image + LIST_AT, 0x20) else {
        return "the list's globals are not readable".into();
    };
    let list = u64::from_le_bytes(head[..8].try_into().unwrap_or_default()) as usize;
    let count = u16::from_le_bytes([head[COUNT_AT - LIST_AT], head[COUNT_AT - LIST_AT + 1]]) as usize;
    let safehouses = (u32_at(&head, SAFEHOUSES_AT - LIST_AT) as usize).min(MOST);
    let _ = writeln!(out, "{count} garages at {list:#x}, {safehouses} safehouses");
    if list != 0 {
        for i in 0..count.min(256) {
            let Some(g) = read(list + i * GARAGE, GARAGE) else {
                let _ = writeln!(out, "garage {i}: not readable");
                break;
            };
            let _ = writeln!(
                out,
                "garage {i}: name {:#010x} type {} state {} safehouse {} flags {:#04x} mode {} counter {} box ({:.1} {:.1} {:.1})..({:.1} {:.1} {:.1}) raw38 {}",
                u32_at(&g, 0x44),
                g[0x58],
                g[0x59],
                g[0x5b] as i8,
                g[0x5c],
                g[0x5d],
                u32_at(&g, 0x54),
                f32_at(&g, 0),
                f32_at(&g, 4),
                f32_at(&g, 8),
                f32_at(&g, 0x10),
                f32_at(&g, 0x14),
                f32_at(&g, 0x18),
                hex(&g[0x30..0x60]),
            );
        }
    }
    for s in 0..safehouses {
        for slot in 0..2 {
            let Some(v) = read(image + STORED_AT + (s * 2 + slot) * SLOT, SLOT) else { continue };
            if v.iter().all(|&x| x == 0) {
                continue;
            }
            let _ = writeln!(out, "stored safehouse {s} slot {slot}: {}", hex(&v));
        }
    }
    out
}

/// The item database's object (a pointer in the image) and its three
/// sorted tables: (pointer at, count at, bytes an entry).
const DATABASE_AT: Addr = Addr(0xabb_9aa8);
const TABLES: [(usize, usize, usize); 3] = [(0x18, 0x20, 0x40), (0x30, 0x38, 0x28), (0x48, 0x50, 0x28)];

/// Writes the item database's three tables, once it is there, to the file
/// `LARP_DATABASE_DUMP` names; true when written (or not asked for).
fn database(image: usize) -> bool {
    use std::fmt::Write as _;
    let Ok(path) = std::env::var("LARP_DATABASE_DUMP") else { return true };
    let Some(p) = read(image + DATABASE_AT, 8) else { return false };
    let base = u64::from_le_bytes(p[..8].try_into().unwrap_or_default()) as usize;
    if base == 0 {
        return false;
    }
    let Some(head) = read(base, 0x60) else { return false };
    let mut out = format!("database at {base:#x}: {}
", hex(&head));
    for (n, (at, count_at, size)) in TABLES.into_iter().enumerate() {
        let table = u64::from_le_bytes(head[at..at + 8].try_into().unwrap_or_default()) as usize;
        let count = u16::from_le_bytes([head[count_at], head[count_at + 1]]) as usize;
        let _ = writeln!(out, "table {n}: {count} entries of {size:#x} bytes at {table:#x}");
        if count == 0 {
            continue;
        }
        let Some(all) = read(table, count * size) else {
            let _ = writeln!(out, "  not readable");
            continue;
        };
        for e in all.chunks_exact(size) {
            let _ = writeln!(out, "  {}", hex(e));
        }
    }
    if out.lines().count() < 8 {
        return false;
    }
    tracing::info!("garage probe: the item database's tables written to {path}");
    std::fs::write(&path, out).is_ok()
}
