//! The DLL's start: settings, log, the title, the addresses, the hooks.

use std::path::{Path, PathBuf};
use std::time::Instant;
#[cfg(windows)]
use std::time::Duration;

/// Called from `DllMain`: the settings go into the environment now (the
/// mod's files read their switches there), the rest on a thread of its own.
#[cfg(windows)]
pub fn attach(module: usize) {
    // One copy per process: a second (as phonemod.asi and as xinput1_4.dll
    // both) stays a plain XInput forwarder.
    let name: Vec<u16> = format!("Local\\phonemod-{}", std::process::id()).encode_utf16().chain(Some(0)).collect();
    // SAFETY: a named mutex of our own, kept for the process's life.
    let first = unsafe {
        let m = windows_sys::Win32::System::Threading::CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        !m.is_null() && windows_sys::Win32::Foundation::GetLastError() != windows_sys::Win32::Foundation::ERROR_ALREADY_EXISTS
    };
    if !first {
        return;
    }
    let dir = dll_dir(module).unwrap_or_else(|| PathBuf::from("."));
    apply_settings(&dir);
    let _ = std::thread::Builder::new().name("phonemod".into()).spawn(move || run(&dir));
}

#[cfg(windows)]
fn dll_dir(module: usize) -> Option<PathBuf> {
    larp_hle::runtime::image_path(module).and_then(|p| p.parent().map(Path::to_path_buf))
}

/// The settings read through [`larp_core::given`].
#[cfg(target_os = "linux")]
const SETTINGS: [&str; 11] = [
    "LARP_SHOP", "LARP_SHOP_PICTURES", "LARP_PANDAMART_INI", "PHONEMOD_CRUISE_DECKS",
    "PHONEMOD_CRUISE_WALKWAYS", "PHONEMOD_CRUISE_CAR", "PHONEMOD_CRUISE_FORE",
    "PHONEMOD_CRUISE_NATIVE_WALK", "LARP_PANDAMART_LANG", "PHONEMOD_LANG", "LARP_GAME_LANGUAGE",
];

/// `phonemod.ini` beside the DLL: `NAME=value` lines for the mod's
/// switches (`LARP_*`, `PHONEMOD_*`; `#` starts a comment). A name already
/// set in the environment keeps its value. The shop is on unless the file
/// or the environment says `LARP_SHOP=0`. The window fallback uses Y on the phone home screen.
fn apply_settings(dir: &Path) {
    // Ship the walkable beta in the DLL. Keep the loader's original
    // surface and allow the normal environment or file overrides.
    // On Linux the host puts the page on the phone's own screen (phonelayer.rs).
    let mut pairs: Vec<(String, String)> = [
        "LARP_SHOP", #[cfg(windows)] "PHONEMOD_PHONE_SCREEN", "PHONEMOD_CRUISE_DECKS",
        "PHONEMOD_CRUISE_WALKWAYS", "PHONEMOD_CRUISE_CAR", "PHONEMOD_CRUISE_FORE",
    ].into_iter().map(|key| (key.to_owned(), "1".to_owned())).collect();
    for (key, name) in [("LARP_SHOP_PICTURES", "catalog"), ("LARP_PANDAMART_INI", "pandamart.ini")] {
        let path = dir.join(name);
        if path.exists() { pairs.push((key.into(), path.to_string_lossy().into_owned())); }
    }
    if let Ok(text) = std::fs::read_to_string(dir.join("phonemod.ini")) {
        for line in text.lines() {
            let line = line.split('#').next().unwrap_or("").trim();
            if let Some((k, v)) = line.split_once('=') {
                let k = k.trim();
                if k.starts_with("LARP_") || k.starts_with("PHONEMOD_") {
                    pairs.retain(|(n, _)| n != k);
                    pairs.push((k.to_owned(), v.trim().to_owned()));
                }
            }
        }
    }
    #[cfg(windows)]
    for (k, v) in pairs {
        if std::env::var_os(&k).is_none() {
            // SAFETY: in DllMain, while the loader loads its mods.
            unsafe { std::env::set_var(k, v) };
        }
    }
    // PengVIn's threads already run: the environment stays as it is.
    #[cfg(target_os = "linux")]
    {
        for (k, _) in pairs.iter().filter(|(k, _)| !SETTINGS.contains(&k.as_str())) {
            tracing::warn!("phonemod.ini: {k} has no effect here; a test switch is read from the environment");
        }
        larp_core::given::set(pairs.into_iter().collect());
    }
}

/// Where the log, the per-save files and the panel dumps go: the loader's
/// data folder when the environment names one (`LARP_DATA_DIR`: per test
/// run in our harness), else the DLL's own folder.
fn home(dir: &Path) -> PathBuf {
    std::env::var_os("LARP_DATA_DIR").map_or_else(|| dir.to_path_buf(), PathBuf::from)
}

#[cfg(windows)]
fn init_log(dir: &Path) {
    let path = std::env::var_os("PHONEMOD_LOG").map_or_else(|| home(dir).join("phonemod.log"), PathBuf::from);
    if let Ok(file) = std::fs::File::create(&path) {
        let _ = tracing_subscriber::fmt().with_writer(std::sync::Mutex::new(file)).with_ansi(false).with_target(true).try_init();
    }
}

#[cfg(windows)]
fn os_locale() -> Option<String> {
    let mut buf = [0u16; 85];
    // SAFETY: the OS receives the capacity in wide characters, including NUL.
    let n = unsafe { windows_sys::Win32::Globalization::GetUserDefaultLocaleName(buf.as_mut_ptr(), buf.len() as i32) };
    (n > 1).then(|| String::from_utf16_lossy(&buf[..(n as usize - 1).min(buf.len())]))
}

#[cfg(target_os = "linux")]
fn os_locale() -> Option<String> {
    ["LC_ALL", "LC_MESSAGES", "LANG"].into_iter().find_map(|key|
        std::env::var(key).ok().filter(|value| !value.trim().is_empty()))
}

fn init_language(dir: &Path) {
    let locale = os_locale();
    let lang = larp_i18n::init_with(Some(dir), locale.as_deref(), larp_core::given::var);
    let (skipped, repeated) = larp_i18n::stats();
    tracing::info!("phonemod: language {} ({}), {skipped} unread catalog rows, {repeated} repeated", lang.tag(), lang.name());
}

#[cfg(windows)]
fn run(dir: &Path) {
    init_log(dir);
    init_language(dir);
    tracing::info!("phonemod {}: loaded", env!("CARGO_PKG_VERSION"));
    if std::env::var("LARP_SHOP").as_deref() != Ok("1") {
        tracing::info!("phonemod: off (LARP_SHOP is not 1)");
        return;
    }
    let started = Instant::now();
    // Wait until the title and its mods have loaded before selecting a script host.
    let mut next_check = Duration::ZERO;
    let base = loop {
        if started.elapsed() >= next_check {
            crate::vicehook::check_api();
            next_check = started.elapsed() + Duration::from_secs(1);
        }
        if let Some(b) = larp_hle::title::find() {
            break b;
        }
        if started.elapsed() > Duration::from_secs(600) {
            crate::vicehook::warn_if_loaded();
            tracing::warn!("phonemod: no title image appeared in 10 minutes: off");
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let file = larp_hle::runtime::image_path(base);
    tracing::info!("phonemod: the title is at {base:#x} after {} ms ({})", started.elapsed().as_millis(), file.as_deref().map_or("no file".into(), |f| f.display().to_string()));
    crate::modaddr::set_in_dll(crate::world::tick);
    if let Err(e) = crate::modaddr::init(base, file.as_deref(), true) {
        crate::vicehook::warn_if_loaded();
        tracing::warn!("phonemod: off: {e}");
        return;
    }
    // Tequila 1.0 may report the root executable and offer GameInput in Native.
    // Its loaded Story API identifies the save backend independently of input.
    let native = crate::tequila_input::native(file.as_deref(), larp_hle::modules::xgamesave::has_tequila_story_api());
    if native {
        crate::shopentry::use_native_streaming();
    }
    match larp_hle::input::install(base) {
        Ok(()) => {
            if crate::shopphonepage::enable_test_dnd() {
                larp_hle::input::set_test_call_clock(crate::shopphonepage::test_call_age);
            }
        }
        Err(e) if native => {
            tracing::warn!("phonemod: input: {e}, using Tequila Native phone controls");
            crate::tequila_input::start();
        }
        Err(e) => tracing::warn!("phonemod: input: {e}; the shop page cannot be opened from the pad"),
    }
    if let Ok(d) = std::env::var("PHONEMOD_PANEL_DUMP") {
        larp_hle::overlay::dump_to(home(dir).join(d));
    }
    let saves = home(dir).join("phonemod-saves");
    let watch = if native {
        crate::modsave::use_story_events();
        larp_hle::modules::xgamesave::install_tequila(saves)
    } else {
        larp_hle::modules::xgamesave::install(base, saves)
    };
    if let Err(e) = watch {
        tracing::warn!("phonemod: saves: {e}; businesses and the empire are not kept per save");
    }
    if !crate::vicehook::install(base) {
        tracing::warn!("phonemod: off: the shop did not start");
        return;
    }
    tracing::info!("phonemod: on after {} ms; {}", started.elapsed().as_millis(), crate::modaddr::summary());
    // The page on the phone's own screen (PHONEMOD_PHONE_SCREEN=1), once the
    // loader's device exists: after the world began.
    if std::env::var("PHONEMOD_PHONE_SCREEN").as_deref() == Ok("1") {
        while larp_gpu::frametimes::world_began_at().is_none() {
            std::thread::sleep(Duration::from_secs(1));
        }
        if let Err(e) = larp_hle::phonescreen::install() {
            tracing::warn!("phonemod: phone screen: {e}; the page stays in its window");
        }
    }
    // The input counts now and then, for the log.
    loop {
        std::thread::sleep(Duration::from_secs(60));
        let (reads, changed) = larp_hle::input::counts();
        tracing::info!("phonemod: {reads} pad reads seen, {changed} changed for the shop; {} pages copied to the phone; {}", larp_hle::phonescreen::copies(), crate::modaddr::summary());
        if std::env::var("PHONEMOD_PHONE_SCREEN").as_deref() == Ok("1") {
            tracing::info!("phone screen: {}", larp_hle::phonescreen::seen());
        }
    }
}

/// The mod started for the title mapped at `base`, before any of its code
/// runs. `dir` is the mod's folder, `data` the one the host keeps its files
/// in. False: it stays off, and the log says why.
#[cfg(target_os = "linux")]
pub fn start(dir: &Path, data: &Path, base: usize) -> bool {
    let started = Instant::now();
    apply_settings(dir);
    init_language(dir);
    tracing::info!("phonemod {}: loaded from {}; the title is at {base:#x}", env!("CARGO_PKG_VERSION"), dir.display());
    if larp_core::given::var("LARP_SHOP").as_deref() != Some("1") {
        tracing::info!("phonemod: off (LARP_SHOP is not 1)");
        return true;
    }
    crate::modaddr::set_in_dll(crate::world::tick);
    if let Err(e) = crate::modaddr::init(base, larp_hle::runtime::image_path(base).as_deref(), true) {
        tracing::error!("phonemod: off: {e}");
        return false;
    }
    if !larp_gpu::phonescreen::text::available() {
        tracing::warn!("phonemod: no font found: the shop's pages have no text");
    }
    if let Ok(d) = std::env::var("PHONEMOD_PANEL_DUMP") {
        larp_hle::overlay::dump_to(home(data).join(d));
    }
    if let Err(e) = larp_hle::modules::xgamesave::install(base, home(data).join("phonemod-saves")) {
        tracing::warn!("phonemod: saves: {e}; businesses and the empire are not kept per save");
    }
    if !crate::shop::install(base, None) {
        tracing::error!("phonemod: off: the shop did not start");
        return false;
    }
    tracing::info!("phonemod: on after {} ms; {}", started.elapsed().as_millis(), crate::modaddr::summary());
    true
}
