//! The title's saves, seen by the mods-folder DLL: the same two things larp's
//! xgamesave module gives the mod (crates\larp-hle\src\modules\xgamesave.rs):
//! a call after each committed save, and the last container read whole.
//!
//! The title reaches its game-save API through `QueryApiImpl` of
//! `xgameruntime.dll`, which the loader answers. The DLL asks for the same
//! object through the title's own bound imports (`LoadLibraryExA`,
//! `GetProcAddress`) and wraps seven of its methods (slot order of the GDK's
//! XGameSave interface, as larp's table lists it): 16 create container,
//! 20 read blobs, 21 read async, 22 read result, 23 create update,
//! 28 submit async, 29 submit result.
//!
//! The DLL still writes to `phonemod-saves` under LARP_DATA_DIR or beside
//! the DLL. The shared modsave module can read a built-in PandaMart slot
//! when this folder has no copy. Only the DLL counts its own commits in
//! `versions.txt`. Those numbers cannot rank the two copies of a slot.

use std::collections::HashMap;
use std::ffi::{CStr, c_char, c_void};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use crate::title;

#[derive(Clone, Debug)]
pub struct SaveSeen {
    pub name: String,
    pub version: u64,
    pub mod_dir: PathBuf,
}

/// Reads of at least this many bytes are a load (larp's rule: story saves
/// are some 590 KB, a slot's header blob 296 bytes).
const LOAD_BYTES: usize = 64 << 10;

/// How long to wait for the title's imports. PengVIn binds them before it
/// loads a mod, and waits for the mod.
const BIND_SECS: u64 = if cfg!(windows) { 600 } else { 0 };

static LOADED: Mutex<(u64, Option<SaveSeen>)> = Mutex::new((0, None));
static ON_WRITE: OnceLock<fn(&SaveSeen)> = OnceLock::new();
static MOD_DIR: OnceLock<PathBuf> = OnceLock::new();

#[cfg(windows)]
mod tequila;
#[cfg(windows)]
pub use tequila::{has_tequila_story_api, install_tequila};

/// How many loads there were, and the last one.
pub fn last_load() -> (u64, Option<SaveSeen>) {
    LOADED.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// `f` is called after every committed save from now on. Once.
pub fn on_write(f: fn(&SaveSeen)) {
    let _ = ON_WRITE.set(f);
}

#[repr(C)]
struct Guid(u32, u16, u16, [u8; 8]);

/// The game-save area's provider id and the interface id this title asks
/// for (larp-hle xgamesave.rs PROVIDER, IID_2026).
const PROVIDER: Guid = Guid(0x704c_3f58, 0xe629, 0x4cc2, [0xb1, 0x97, 0x30, 0x51, 0x1b, 0x99, 0x6f, 0xe2]);
const IID_2026: Guid = Guid(0x1bff_f3af, 0xf14a, 0x40a3, [0x8e, 0x35, 0x9a, 0xda, 0x90, 0x65, 0x93, 0xf9]);

const CREATE_CONTAINER: usize = 16;
const READ_BLOBS: usize = 20;
const READ_ASYNC: usize = 21;
const READ_RESULT: usize = 22;
const CREATE_UPDATE: usize = 23;
const SUBMIT_ASYNC: usize = 28;
const SUBMIT_RESULT: usize = 29;

static ORIGINALS: [AtomicUsize; 30] = [const { AtomicUsize::new(0) }; 30];

#[derive(Default)]
struct Names {
    /// container handle -> name; update handle -> container name; async block -> container name.
    containers: HashMap<usize, String>,
    updates: HashMap<usize, String>,
    submits: HashMap<usize, String>,
    reads: HashMap<usize, usize>,
    versions: HashMap<String, u64>,
}

static NAMES: Mutex<Option<Names>> = Mutex::new(None);

fn names() -> std::sync::MutexGuard<'static, Option<Names>> {
    let mut g = NAMES.lock().unwrap_or_else(|e| e.into_inner());
    if g.is_none() {
        let mut n = Names::default();
        if let Some(dir) = MOD_DIR.get()
            && let Ok(text) = std::fs::read_to_string(dir.join("versions.txt"))
        {
            for line in text.lines() {
                if let Some((name, v)) = line.rsplit_once(' ')
                    && let Ok(v) = v.parse()
                {
                    n.versions.insert(name.to_owned(), v);
                }
            }
        }
        *g = Some(n);
    }
    g
}

fn text(p: *const c_char) -> Option<String> {
    // SAFETY: the title passes NUL-terminated names (or null).
    (!p.is_null()).then(|| unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned())
}

fn original(slot: usize) -> usize {
    ORIGINALS[slot].load(Ordering::Acquire)
}

fn seen(name: &str, version: u64) -> SaveSeen {
    SaveSeen { name: name.to_owned(), version, mod_dir: MOD_DIR.get().cloned().unwrap_or_default() }
}

/// Wraps the title's game-save methods. `mod_dir`: where the mod's per-save
/// files go.
pub fn install(title_base: usize, mod_dir: PathBuf) -> Result<(), String> {
    let _ = std::fs::create_dir_all(&mod_dir);
    let _ = MOD_DIR.set(mod_dir);
    let loader = "api-ms-win-core-libraryloader-l1-2-0.dll";
    let load = title::import_slot(title_base, loader, "LoadLibraryExA").ok_or("the title imports no LoadLibraryExA")?;
    let proc = title::import_slot(title_base, loader, "GetProcAddress").ok_or("the title imports no GetProcAddress")?;
    let load = title::bound(title_base, load, BIND_SECS).ok_or("LoadLibraryExA not bound")?;
    let proc = title::bound(title_base, proc, BIND_SECS).ok_or("GetProcAddress not bound")?;
    // SAFETY: the loader's functions the title's imports are bound to, called as the title calls them.
    let object = unsafe {
        let load: unsafe extern "win64" fn(*const c_char, *mut c_void, u32) -> *mut c_void = std::mem::transmute(load);
        let proc: unsafe extern "win64" fn(*mut c_void, *const c_char) -> *mut c_void = std::mem::transmute(proc);
        let runtime = load(c"xgameruntime.dll".as_ptr(), std::ptr::null_mut(), 0);
        if runtime.is_null() {
            return Err("xgameruntime.dll did not load".into());
        }
        let query = proc(runtime, c"QueryApiImpl".as_ptr());
        if query.is_null() {
            return Err("no QueryApiImpl".into());
        }
        let query: unsafe extern "win64" fn(*const Guid, *const Guid, *mut *mut c_void) -> i32 = std::mem::transmute(query);
        let mut object: *mut c_void = std::ptr::null_mut();
        if query(&PROVIDER, &IID_2026, &mut object) < 0 || object.is_null() {
            object = std::ptr::null_mut();
            if query(&PROVIDER, &PROVIDER, &mut object) < 0 || object.is_null() {
                return Err("the loader has no game-save object".into());
            }
        }
        object
    };
    // SAFETY: a COM-style object; the slots take the signatures below.
    unsafe {
        let table = *(object as *const *mut usize);
        for (slot, to) in [
            (CREATE_CONTAINER, create_container as *const () as usize),
            (READ_BLOBS, read_blobs as *const () as usize),
            (READ_ASYNC, read_async as *const () as usize),
            (READ_RESULT, read_result as *const () as usize),
            (CREATE_UPDATE, create_update as *const () as usize),
            (SUBMIT_ASYNC, submit_async as *const () as usize),
            (SUBMIT_RESULT, submit_result as *const () as usize),
        ] {
            let was = title::swap_slot(table.add(slot) as usize, to).ok_or("the game-save table is not writable")?;
            ORIGINALS[slot].store(was, Ordering::Release);
        }
    }
    tracing::info!("saves: the title's game-save calls are watched (object {object:p}); the mod's files go in {}", MOD_DIR.get().map(|d| d.display().to_string()).unwrap_or_default());
    Ok(())
}

unsafe extern "win64" fn create_container(this: *mut c_void, provider: *mut c_void, name: *const c_char, out: *mut *mut c_void) -> i32 {
    type F = unsafe extern "win64" fn(*mut c_void, *mut c_void, *const c_char, *mut *mut c_void) -> i32;
    // SAFETY: the method we replaced.
    let hr = unsafe { std::mem::transmute::<usize, F>(original(CREATE_CONTAINER))(this, provider, name, out) };
    if hr >= 0
        && !out.is_null()
        && let Some(name) = text(name)
    {
        // SAFETY: the loader wrote the handle.
        let handle = unsafe { *out } as usize;
        if let Some(n) = names().as_mut() {
            n.containers.insert(handle, name);
        }
    }
    hr
}

unsafe extern "win64" fn create_update(this: *mut c_void, container: *mut c_void, display: *const c_char, out: *mut *mut c_void) -> i32 {
    type F = unsafe extern "win64" fn(*mut c_void, *mut c_void, *const c_char, *mut *mut c_void) -> i32;
    // SAFETY: the method we replaced.
    let hr = unsafe { std::mem::transmute::<usize, F>(original(CREATE_UPDATE))(this, container, display, out) };
    if hr >= 0 && !out.is_null() {
        // SAFETY: the loader wrote the handle.
        let update = unsafe { *out } as usize;
        if let Some(n) = names().as_mut()
            && let Some(name) = n.containers.get(&(container as usize)).cloned()
        {
            n.updates.insert(update, name);
        }
    }
    hr
}

unsafe extern "win64" fn submit_async(this: *mut c_void, update: *mut c_void, block: *mut c_void) -> i32 {
    type F = unsafe extern "win64" fn(*mut c_void, *mut c_void, *mut c_void) -> i32;
    if let Some(n) = names().as_mut()
        && let Some(name) = n.updates.get(&(update as usize)).cloned()
    {
        n.submits.insert(block as usize, name);
    }
    // SAFETY: the method we replaced.
    unsafe { std::mem::transmute::<usize, F>(original(SUBMIT_ASYNC))(this, update, block) }
}

unsafe extern "win64" fn submit_result(this: *mut c_void, block: *mut c_void) -> i32 {
    type F = unsafe extern "win64" fn(*mut c_void, *mut c_void) -> i32;
    // SAFETY: the method we replaced.
    let hr = unsafe { std::mem::transmute::<usize, F>(original(SUBMIT_RESULT))(this, block) };
    let committed = {
        let mut g = names();
        let n = g.as_mut();
        n.and_then(|n| {
            let name = n.submits.remove(&(block as usize))?;
            if hr < 0 {
                return None;
            }
            let v = n.versions.entry(name.clone()).or_insert(0);
            *v += 1;
            let version = *v;
            let text: String = n.versions.iter().map(|(k, v)| format!("{k} {v}\n")).collect();
            if let Some(dir) = MOD_DIR.get() {
                let _ = std::fs::write(dir.join("versions.txt"), text);
            }
            Some((name, version))
        })
    };
    if let Some((name, version)) = committed
        && let Some(f) = ON_WRITE.get()
    {
        f(&seen(&name, version));
    }
    hr
}

fn note_load(container: usize, size: usize) {
    if size < LOAD_BYTES {
        return;
    }
    let (name, version) = {
        let g = names();
        let Some(n) = g.as_ref() else { return };
        let Some(name) = n.containers.get(&container).cloned() else { return };
        let version = n.versions.get(&name).copied().unwrap_or(0);
        (name, version)
    };
    tracing::info!("saves: {name} read whole ({size} bytes): a load");
    let mut loaded = LOADED.lock().unwrap_or_else(|e| e.into_inner());
    loaded.0 += 1;
    loaded.1 = Some(seen(&name, version));
}

unsafe extern "win64" fn read_blobs(this: *mut c_void, container: *mut c_void, names_: *const *const c_char, count: *mut u32, size: usize, out: *mut u8) -> i32 {
    type F = unsafe extern "win64" fn(*mut c_void, *mut c_void, *const *const c_char, *mut u32, usize, *mut u8) -> i32;
    // SAFETY: the method we replaced.
    let hr = unsafe { std::mem::transmute::<usize, F>(original(READ_BLOBS))(this, container, names_, count, size, out) };
    if hr >= 0 {
        note_load(container as usize, size);
    }
    hr
}

unsafe extern "win64" fn read_async(this: *mut c_void, container: *mut c_void, names_: *const *const c_char, count: u32, block: *mut c_void) -> i32 {
    type F = unsafe extern "win64" fn(*mut c_void, *mut c_void, *const *const c_char, u32, *mut c_void) -> i32;
    if let Some(n) = names().as_mut() {
        n.reads.insert(block as usize, container as usize);
    }
    // SAFETY: the method we replaced.
    unsafe { std::mem::transmute::<usize, F>(original(READ_ASYNC))(this, container, names_, count, block) }
}

unsafe extern "win64" fn read_result(this: *mut c_void, block: *mut c_void, size: usize, out: *mut u8, count: *mut u32) -> i32 {
    type F = unsafe extern "win64" fn(*mut c_void, *mut c_void, usize, *mut u8, *mut u32) -> i32;
    // SAFETY: the method we replaced.
    let hr = unsafe { std::mem::transmute::<usize, F>(original(READ_RESULT))(this, block, size, out, count) };
    let container = names().as_mut().and_then(|n| n.reads.remove(&(block as usize)));
    if hr >= 0
        && let Some(c) = container
    {
        note_load(c, size);
    }
    hr
}
