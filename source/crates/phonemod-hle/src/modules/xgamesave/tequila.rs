//! Tequila Native Story events v1 (recompdev/tequila #147).
//! The host owns the save bytes. We share only the slot and revision with modsave.
use super::{LOADED, MOD_DIR, ON_WRITE, SaveSeen};
use std::path::PathBuf;
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};

type Listener = extern "system" fn(u32, u32, u64, u64, u64);
type Subscribe = unsafe extern "system" fn(Listener, u32) -> u32;

fn story_api() -> Result<Subscribe, &'static str> {
    let dll: Vec<_> = "tequila_native.dll\0".encode_utf16().collect();
    // SAFETY: both names are terminated. Native is loaded for the process lifetime.
    let address = unsafe {
        let module = GetModuleHandleW(dll.as_ptr());
        if module.is_null() {
            return Err("tequila_native.dll is not loaded");
        }
        GetProcAddress(module, c"tequila_story_subscribe_v1".as_ptr().cast())
    }
    .ok_or("Tequila Native has no Story events v1")?;
    // SAFETY: this named v1 export takes a listener and a subscription mode.
    Ok(unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, Subscribe>(address) })
}

pub fn has_tequila_story_api() -> bool {
    story_api().is_ok()
}

pub fn install_tequila(dir: PathBuf) -> Result<(), String> {
    let subscribe = story_api()?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    // Registering can replay the last load synchronously.
    MOD_DIR
        .set(dir.clone())
        .map_err(|_| "save directory already set")?;
    // SAFETY: the v1 export takes a process-lifetime listener and mode 1 to register.
    if unsafe { subscribe(listener, 1) } != 1 {
        return Err("Tequila Native refused the Story listener (only one is supported)".into());
    }
    tracing::info!(
        "saves: Tequila Native Story v1 subscribed, files in {}",
        dir.display()
    );
    Ok(())
}

extern "system" fn listener(kind: u32, slot: u32, version: u64, _low: u64, _high: u64) {
    let Some(dir) = MOD_DIR.get() else { return };
    route(
        kind,
        slot,
        version,
        dir,
        |save| {
            tracing::info!(
                "saves: Tequila Native loaded {} v{}",
                save.name,
                save.version
            );
            let mut last = LOADED.lock().unwrap_or_else(|e| e.into_inner());
            last.0 += 1;
            last.1 = Some(save);
        },
        |save| {
            tracing::info!(
                "saves: Tequila Native committed {} v{}",
                save.name,
                save.version
            );
            if let Some(write) = ON_WRITE.get() {
                write(&save);
            }
        },
    );
}

fn route(
    kind: u32,
    slot: u32,
    version: u64,
    dir: &std::path::Path,
    load: impl FnOnce(SaveSeen),
    commit: impl FnOnce(SaveSeen),
) {
    if slot > 9999 || version == 0 {
        return;
    }
    let save = SaveSeen {
        name: format!("SARC{slot:04}"),
        version,
        mod_dir: dir.to_owned(),
    };
    match kind {
        1 => load(save),
        2 => commit(save),
        _ => (),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_events_keep_slot_and_version() {
        let dir = std::path::Path::new("phonemod-saves");
        let mut events = Vec::new();
        route(1, 15, 4042, dir, |s| events.push(s), |_| unreachable!());
        route(2, 0, 3, dir, |_| unreachable!(), |s| events.push(s));
        route(2, 15, 4043, dir, |_| unreachable!(), |s| events.push(s));
        assert_eq!(
            events
                .iter()
                .map(|s| (s.name.as_str(), s.version))
                .collect::<Vec<_>>(),
            [("SARC0015", 4042), ("SARC0000", 3), ("SARC0015", 4043)]
        );
        assert!(events.iter().all(|s| s.mod_dir == dir));
        for (kind, slot, version) in [(0, 15, 1), (1, 10000, 1), (2, 0, 0)] {
            route(
                kind,
                slot,
                version,
                dir,
                |_| unreachable!(),
                |_| unreachable!(),
            );
        }
    }
}
