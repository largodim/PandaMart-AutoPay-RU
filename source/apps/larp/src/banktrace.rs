//! Diagnostic build only. No writes to phone fields or payment requests.
use std::sync::{Mutex, OnceLock, atomic::{AtomicBool, AtomicUsize, Ordering}};

pub(crate) const ENABLED: bool = option_env!("PANDAMART_BANK_TRACE").is_some();
// Observed during the bank walkthrough. This is NOT a unique page ID.
const APP: u32 = 0xafa5_c049;
static ACTIVE: AtomicBool = AtomicBool::new(false);
static EVENTS: AtomicUsize = AtomicUsize::new(0);
static QUEUED: AtomicBool = AtomicBool::new(false);
static CHECK: OnceLock<bool> = OnceLock::new();
static LABELS: Mutex<(Vec<u32>, usize)> = Mutex::new((Vec::new(), 0));

pub(crate) fn screen(hash: u32) {
    if ENABLED && ACTIVE.swap(hash == APP, Ordering::Relaxed) != (hash == APP) {
        tracing::info!("bank trace: candidate app active={}", hash == APP);
    }
}

pub(crate) fn active() -> bool { ENABLED && ACTIVE.load(Ordering::Relaxed) }

pub(crate) fn event(kind: u32, slot: u32) {
    if active() && EVENTS.fetch_add(1, Ordering::Relaxed) < 400 {
        let index = (slot < 256).then_some(slot);
        tracing::info!("bank trace: ui kind={kind:08x} index candidate={index:?}");
    }
}

fn label_key(cell: u64) -> Option<u32> {
    let key = cell as u32;
    (key > 65535 && key != u32::MAX && (cell == u64::from(key) || cell == key as i32 as u64)).then_some(key)
}

pub(crate) fn candidate(cell: u64) {
    // Only numeric label candidates. Never follow pointers from a UI event.
    if let Some(key) = label_key(cell) && let Ok(mut q) = LABELS.try_lock()
        && q.0.len() < 512 && !q.0.contains(&key) {
        q.0.push(key);
        QUEUED.store(true, Ordering::Release);
    }
}

pub(crate) fn pending() -> bool {
    ENABLED && QUEUED.load(Ordering::Acquire) && CHECK.get() != Some(&false)
}

pub(crate) fn checked(f: impl FnOnce() -> bool) -> bool {
    *CHECK.get_or_init(|| {
        let ok = f();
        tracing::info!("bank trace: label lookup verified={ok}");
        ok
    })
}

fn category(text: &str) -> Option<&'static str> {
    match text.trim().to_lowercase().as_str() {
        "неизвестный номер" | "unknown number" => Some("unknown sender"),
        "транзакции" | "transactions" => Some("transactions"),
        "buckme" => Some("bank"),
        _ => None,
    }
}

pub(crate) fn resolve(mut lookup: impl FnMut(u32) -> Option<String>) {
    // One label per tick, outside the UI callback. Never log arbitrary text.
    let key = {
        let Ok(mut q) = LABELS.try_lock() else { return };
        let Some(&key) = q.0.get(q.1) else { return };
        q.1 += 1;
        QUEUED.store(q.1 < q.0.len(), Ordering::Release);
        key
    };
    if let Some(text) = lookup(key) && let Some(name) = category(&text) {
        tracing::info!("bank trace: label {key:08x} = {name}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn labels_only() {
        assert_eq!(label_key(0x1d0c346910), None);
        assert_eq!(label_key(7), None);
        assert_eq!(label_key(0xffffffffa7853678), Some(0xa7853678));
        assert_eq!(category(" Неизвестный номер "), Some("unknown sender"));
        assert_eq!(category("TRANSACTIONS"), Some("transactions"));
        assert_eq!(category("Some other message"), None);
    }
}
