//! The shop as a real app in the phone's home grid: a prototype, off unless
//! `LARP_SHOP_PHONE_GRIDAPP=1` (owner: "I cant use dpad to select app"; the
//! title's own cursor and ring would then reach it like any other app).
//!
//! Re-derived from VISE (github.com/letilav0/VISE, MIT licence, Copyright
//! (c) 2026 letilav0; commit b76f6f2, docs/ui/phone.md "Phone grid app (M1)"
//! and core/src/game_ui.cpp `append_phone_app`), which says of its own path:
//! "It is not run in game". What it says [C], for this build (its profile's
//! COFF stamp 0x6AF783D4 = 1794606036, ours):
//! - the home screen's script object (screen 0x5af9e133, class type
//!   0x910D6A0F at class+0x18) holds the grid at field +0x28 (fields are
//!   counted from object+8): a list (storage +0x8, count +0x10, changes
//!   +0x14) whose storage has its length at +0x8, its room at +0xC and its
//!   elements from +0x28 (14 apps in room for 16);
//! - each element is a wrapper (class type 0x3300F2B0: item at +0x8, a word
//!   at +0x10) of an item (class type 0x5E564F80, 0x20 bytes of fields: +0
//!   app id, +4 label text hash, +8 icon asset key, +0x10 red dot);
//! - the script fills the grid after the UI is told the list was cleared
//!   (native 0x44cc860 on the grid's field) and makes the text 0xA7853678
//!   right after: items are added only in that window, with the script
//!   heap's allocator 0x7cd470 (out, class), the array store 0x3dfdbb0
//!   (array, index, value), then the UI told of each field (0x1517f10) and
//!   of the append (0x44d1310), under the scripts' UI lock (object
//!   0xaad44e0; lock 0x4b40, unlock 0x4d9dab0). Every address is read again
//!   after each allocation (the collector may move things).
//!
//! Every function's first bytes are checked against VISE's table before
//! anything is hooked; a mismatch leaves the prototype off. It writes the
//! title's script heap: a test switch only until a run proves it.

use crate::modaddr::Addr;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

pub(crate) const CLEARED: Addr = Addr(0x44c_c860);
pub(crate) const CREATE_TEXT: Addr = Addr(0x375_89b0);
const NEW: Addr = Addr(0x7c_d470);
const ARRAY_STORE: Addr = Addr(0x3df_dbb0);
const FIELD_NOTIFY: Addr = Addr(0x151_7f10);
const APPENDED_NOTIFY: Addr = Addr(0x44d_1310);
const LOCK: Addr = Addr(0x4b40);
const UNLOCK: Addr = Addr(0x4d9_dab0);
const LOCK_OBJECT: Addr = Addr(0xaad_44e0);

/// First bytes of each function (VISE's table, `phone_symbols`).
const PROLOGUES: [(Addr, &[u8]); 8] = [
    (CLEARED, &[0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xCE, 0x78, 0x28]),
    (CREATE_TEXT, &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x30, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xCE, 0x78, 0x44]),
    (NEW, &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x30, 0x48, 0x8D, 0x5C, 0x24, 0x28, 0x48, 0x89, 0xCE, 0x48, 0x89, 0xD7]),
    (ARRAY_STORE, &[0x4C, 0x8B, 0x49, 0x20, 0x48, 0x89, 0xC8, 0x45, 0x8B, 0x51, 0x6C, 0x41, 0xF6, 0xC2, 0x1C, 0x74, 0x50]),
    (FIELD_NOTIFY, &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x30, 0x48, 0x89, 0xCE, 0xE8]),
    (APPENDED_NOTIFY, &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x60, 0x48, 0x8D, 0x54, 0x24, 0x20, 0x48, 0xC7, 0x02, 0x00, 0x00, 0x00, 0x00, 0xE8]),
    (LOCK, &[0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x28, 0x8B, 0x69, 0x1C]),
    (UNLOCK, &[0x48, 0x8B, 0x01, 0xFF, 0x49, 0x10, 0x75, 0x2A, 0x49, 0xB8, 0x00, 0x00, 0x00, 0x00, 0xFF, 0xFF]),
    // (Not the open-screen native: shopphonepage.rs has detoured it by now,
    // run 238.)
];

const HOME_CLASS: u32 = 0x910D_6A0F;
const WRAPPER_CLASS: u32 = 0x3300_F2B0;
const ITEM_CLASS: u32 = 0x5E56_4F80;
const CARD_TEXT: u32 = 0xA785_3678;
const GRID_FIELD: u64 = 0x28;
/// Our app's id in the grid (a value no stock app has: "SHOP").
pub(crate) const APP_ID: u32 = 0x5348_4F50;

static IMAGE: AtomicUsize = AtomicUsize::new(0);
static ON: AtomicBool = AtomicBool::new(false);
/// The home object's field base (object + 8), 0 when none.
static HOME: AtomicU64 = AtomicU64::new(0);
static FILL: AtomicBool = AtomicBool::new(false);
static CLEARED_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static TEXT_ORIGINAL: AtomicUsize = AtomicUsize::new(0);

#[repr(C)]
struct Context {
    args: *mut u64,
    results: *mut u64,
    argc: i32,
    reserved: u32,
}

#[cfg(target_os = "linux")]
use larp_loader::win::{GetCurrentProcess, ReadProcessMemory};
#[cfg(windows)]
unsafe extern "system" {
    fn GetCurrentProcess() -> isize;
    fn ReadProcessMemory(process: isize, at: usize, to: *mut u8, len: usize, read: *mut usize) -> i32;
}

fn read<const N: usize>(at: u64) -> Option<[u8; N]> {
    if at < 0x1_0000 || at >> 47 != 0 {
        return None;
    }
    let mut b = [0u8; N];
    let mut got = 0usize;
    // SAFETY: writes at most N bytes into `b`; fails, not faults.
    let ok = unsafe { ReadProcessMemory(GetCurrentProcess(), at as usize, b.as_mut_ptr(), N, &mut got) };
    (ok != 0 && got == N).then_some(b)
}

fn r64(at: u64) -> Option<u64> {
    read::<8>(at).map(u64::from_le_bytes)
}

fn r32(at: u64) -> Option<u32> {
    read::<4>(at).map(u32::from_le_bytes)
}

/// Writes to memory just read (the grid's own objects).
///
/// # Safety
/// `at` must be a field of a live object of the grid.
unsafe fn w<T: Copy>(at: u64, v: T) {
    // SAFETY: by contract.
    unsafe { std::ptr::write_unaligned(at as *mut T, v) };
}

/// On unless `LARP_SHOP_PHONE_GRIDAPP=0` (run 240: added at every fill,
/// reached by the title's own cursor, nothing broke).
pub(crate) fn wanted() -> bool {
    std::env::var("LARP_SHOP_PHONE_GRIDAPP").as_deref() != Ok("0")
}

/// Whether the prototype is on (switch set, every function as expected).
pub(crate) fn on() -> bool {
    ON.load(Ordering::Acquire)
}

/// Hooks the grid's clear and the card text (with the switch set and every
/// prologue as VISE lists it). Before the title runs.
pub(crate) fn install(image: usize) {
    if !wanted() {
        return;
    }
    if !prepare(image, false) {
        return;
    }
    install_direct(image);
}

/// VISE owns clear and text in shared mode. Check the remaining helpers
/// used to append the tile, without requiring either handler to be untouched.
pub(crate) fn prepare(image: usize, shared: bool) -> bool {
    let bad: Vec<String> = PROLOGUES
        .iter()
        .skip(if shared { 2 } else { 0 })
        .filter(|(rva, bytes)| read::<20>((image + *rva) as u64).is_none_or(|b| &b[..bytes.len()] != *bytes))
        .map(|(rva, _)| format!("{rva:#x}"))
        .collect();
    if !bad.is_empty() {
        tracing::warn!("phone grid: off: this build differs at {bad:?}");
        return false;
    }
    IMAGE.store(image, Ordering::Release);
    true
}

pub(crate) fn enable_shared() {
    ON.store(true, Ordering::Release);
    tracing::info!("phone grid: on (native app via script events, phone handlers left for VISE)");
}

fn install_direct(image: usize) {
    for (rva, hook, original) in [(CLEARED, cleared as *const () as usize, &CLEARED_ORIGINAL), (CREATE_TEXT, text_made as *const () as usize, &TEXT_ORIGINAL)] {
        let at = image + rva;
        // SAFETY: a native handler of this image (prologue checked); the hook
        // has a handler's shape and calls the original first.
        if let Err(e) = unsafe { larp_loader::detour_found(at, at + 0x30, hook, original) } {
            tracing::warn!("phone grid: off: the native at title+{rva:#x} not hooked: {e}");
            return;
        }
    }
    ON.store(true, Ordering::Release);
    tracing::info!("phone grid: on (a test: the shop is added to the phone's home grid as it fills)");
}

/// A screen opened (shopphonepage.rs): the home object, if it is.
pub(crate) fn opened(hash: u32, object: u64) {
    if !on() || hash != crate::shopphonepage::HOME {
        return;
    }
    let Some(class) = r64(object) else { return };
    if r32(class + 0x18) != Some(HOME_CLASS) {
        tracing::info!("phone grid: home screen object {object:#x} of another class ({:?})", r32(class + 0x18));
        return;
    }
    let home = object + 8;
    if HOME.swap(home, Ordering::AcqRel) != home {
        tracing::info!("phone grid: home object {object:#x}");
    }
}

/// A view closed (shopphonepage.rs).
pub(crate) fn closed(view: u64) {
    if on() && HOME.load(Ordering::Acquire) == view + 8 {
        HOME.store(0, Ordering::Release);
        larp_hle::settings::shop::set_grid_slot(None);
        FILL.store(false, Ordering::Release);
    }
}

extern "win64" fn cleared(context: *mut Context) {
    // SAFETY: the handler as it was, first.
    unsafe {
        let handler: extern "win64" fn(*mut Context) = std::mem::transmute(CLEARED_ORIGINAL.load(Ordering::Acquire));
        handler(context);
    }
    // SAFETY: the context a native handler is given: one cell.
    on_clear(unsafe { *(*context).args });
}

pub(crate) fn on_clear(field: u64) {
    let home = HOME.load(Ordering::Acquire);
    if home != 0 && field == home + GRID_FIELD {
        larp_hle::settings::shop::set_grid_slot(None);
        FILL.store(true, Ordering::Release);
        tracing::info!("phone grid: the grid cleared (home {home:#x}); filling");
    }
}

extern "win64" fn text_made(context: *mut Context) {
    // SAFETY: the handler as it was, first.
    unsafe {
        let handler: extern "win64" fn(*mut Context) = std::mem::transmute(TEXT_ORIGINAL.load(Ordering::Acquire));
        handler(context);
    }
    // SAFETY: the context a native handler is given: its cells.
    unsafe { on_text((*context).argc, (*context).args); }
}

/// True when the caller should read back VISE's tile after the handler.
/// # Safety
/// The text call's live arguments on the phone script's thread.
pub(crate) unsafe fn on_text(argc: i32, args: *mut u64) -> bool {
    if !FILL.load(Ordering::Acquire) || args.is_null() {
        return false;
    }
    // The label at the end of a fill depends on the notification count.
    let card = (0..argc.clamp(0, 3) as usize).any(|i| {
        matches!(unsafe { *args.add(i) } as u32, CARD_TEXT | 0xCC80_8DDD | 0xB779_D600)
    });
    if !card || !FILL.swap(false, Ordering::AcqRel) {
        return false;
    }
    let home = HOME.load(Ordering::Acquire);
    if home == 0 {
        return false;
    }
    if larp_hle::settings::shop::vise_app().is_some() {
        // VISE owns this fill. Never allocate a second PandaMart tile.
        return true;
    }
    // SAFETY: on the phone script's thread, inside its own fill.
    match unsafe { append(home) } {
        Ok(slot) => {
            tracing::info!("phone grid: the shop added to the grid as app {} (id {APP_ID:#x})", slot + 1);
            larp_hle::settings::shop::set_grid_slot(Some(slot as u8));
        }
        Err(e) => {
            tracing::warn!("phone grid: the shop not added: {e}");
            larp_hle::settings::shop::set_grid_slot(None);
        }
    }
    false
}

/// A VISE page can have a different mod or a page button in the same
/// position. Track our verified id for focus and any fallback overlay.
pub(crate) fn sync_vise_slot() {
    use larp_hle::settings::shop as menu;
    let Some(id) = menu::vise_app() else { return };
    let home = HOME.load(Ordering::Acquire);
    if home == 0 || FILL.load(Ordering::Acquire) {
        return;
    }
    let slot = grid_for(home, id).and_then(|g| g.ours).filter(|&i| i < 16).map(|i| i as u8);
    if menu::grid_slot() != slot {
        tracing::info!("phone grid: VISE app {id:#x} slot {slot:?}");
        menu::set_grid_slot(slot);
    }
}

struct Grid {
    list: u64,
    storage: u64,
    length: u32,
    count: u32,
    changes: u32,
    room: u32,
    wrapper_class: u64,
    item_class: u64,
    item: u64,
    word: u64,
    icon: u64,
    ours: Option<u32>,
}

fn grid(home: u64) -> Option<Grid> {
    grid_for(home, APP_ID)
}

fn grid_for(home: u64, target: u32) -> Option<Grid> {
    let list = r64(home + GRID_FIELD).filter(|&l| l != 0)?;
    let storage = r64(list + 8).filter(|&s| s != 0)?;
    let (length, count, changes, room) = (r32(storage + 8)?, r32(list + 0x10)?, r32(list + 0x14)?, r32(storage + 0xC)?);
    if count == 0 || count > room || room > 64 || length < count || length > 64 {
        return None;
    }
    let mut g = Grid { list, storage, length, count, changes, room, wrapper_class: 0, item_class: 0, item: 0, word: 0, icon: 0, ours: None };
    let mut have = false;
    for i in (0..count).rev() {
        let Some(wrapper) = r64(storage + 0x28 + u64::from(i) * 8).filter(|&p| p != 0) else { continue };
        let Some(wc) = r64(wrapper) else { continue };
        if r32(wc + 0x18) != Some(WRAPPER_CLASS) || r32(wc + 0x6C).is_none_or(|f| f & 0x405C != 0) {
            continue;
        }
        let Some(item) = r64(wrapper + 8).filter(|&p| p != 0) else { continue };
        let Some(ic) = r64(item) else { continue };
        if r32(ic + 0x18) != Some(ITEM_CLASS) {
            continue;
        }
        if r32(item + 8) == Some(target) {
            g.ours = Some(i);
        }
        let (Some(word), Some(icon)) = (r64(wrapper + 0x10), r64(item + 8 + 8)) else { continue };
        if !have || (g.icon == 0 && icon != 0) {
            (g.wrapper_class, g.item_class, g.item, g.word, g.icon) = (wc, ic, item, word, icon);
            have = true;
        }
    }
    have.then_some(g)
}

#[test]
fn vise_tile_follows_its_id_not_another_app_or_the_page_button() {
    let mut wrapper_class = [0u32; 28];
    wrapper_class[6] = WRAPPER_CLASS;
    let mut item_class = [0u32; 7];
    item_class[6] = ITEM_CLASS;
    let our_id = 0x4c41_5003;
    let other_id = 0x4c41_5001u32;
    let ours = [item_class.as_ptr() as u64, u64::from(our_id), 1];
    let other = [item_class.as_ptr() as u64, u64::from(other_id), 2];
    let a = [wrapper_class.as_ptr() as u64, ours.as_ptr() as u64, 0];
    let b = [wrapper_class.as_ptr() as u64, other.as_ptr() as u64, 0];
    let page = |first: &[u64; 3], second: &[u64; 3]| {
        let storage = [0u64, 2 | (16 << 32), 0, 0, 0, first.as_ptr() as u64, second.as_ptr() as u64];
        let list = [0, storage.as_ptr() as u64, 2];
        let home = [0, 0, 0, 0, 0, list.as_ptr() as u64];
        let home = home.as_ptr() as u64;
        assert!(grid(home).unwrap().ours.is_none());
        grid_for(home, our_id).unwrap().ours
    };
    assert_eq!(page(&a, &b), Some(0));
    assert_eq!(page(&b, &a), Some(1));
    assert_eq!(page(&b, &b), None);
}

/// Calls a notify (one address) under the scripts' UI lock.
///
/// # Safety
/// On the script thread; `field` a field of the home object's grid.
unsafe fn notify(image: usize, rva: Addr, field: u64) {
    // SAFETY: by contract; the functions' shapes are VISE's
    // (`phone_notify_one`, `phone_take_lock`).
    unsafe {
        let lock: extern "win64" fn(usize) = std::mem::transmute(image + LOCK);
        let unlock: extern "win64" fn(usize) = std::mem::transmute(image + UNLOCK);
        let f: extern "win64" fn(u64) = std::mem::transmute(image + rva);
        lock(image + LOCK_OBJECT);
        f(field);
        unlock(image + LOCK_OBJECT);
    }
}

/// Appends the shop to the grid; the slot it takes.
///
/// # Safety
/// On the phone script's thread, inside its grid fill.
unsafe fn append(home: u64) -> Result<u32, String> {
    let image = IMAGE.load(Ordering::Acquire);
    // SAFETY: by contract, throughout; every address is read again after an
    // allocation (VISE `append_phone_app`).
    unsafe {
        let new: extern "win64" fn(*mut u64, u64) = std::mem::transmute(image + NEW);
        let store: extern "win64" fn(u64, u32, u64) = std::mem::transmute(image + ARRAY_STORE);
        let g = grid(home).ok_or("the grid could not be read")?;
        if let Some(slot) = g.ours {
            return Ok(slot);
        }
        if g.count >= g.room || g.count >= 16 {
            return Err(format!("the grid is full ({} of {})", g.count, g.room));
        }
        tracing::info!("phone grid: adding: count {} room {} length {} template icon {:#x}", g.count, g.room, g.length, g.icon);
        let mut wrapper = 0u64;
        new(&mut wrapper, g.wrapper_class);
        if wrapper == 0 {
            return Err("no wrapper made".into());
        }
        let g = grid(home).ok_or("the grid could not be read after the wrapper")?;
        if g.count >= g.room {
            return Err("the grid is full after the wrapper".into());
        }
        store(g.storage, g.count, wrapper);
        w(g.storage + 8, g.length.max(g.count + 1));
        let mut item = 0u64;
        new(&mut item, g.item_class);
        if item == 0 {
            return Err("no item made".into());
        }
        let g = grid(home).ok_or("the grid could not be read after the item")?;
        let live_wrapper = r64(g.storage + 0x28 + u64::from(g.count) * 8).filter(|&p| p != 0).ok_or("the new wrapper is not in the grid")?;
        // The template's fields, then ours (its label and stock icon kept:
        // the shop's own icon is drawn over it, phonescreen).
        let fields = read::<0x20>(g.item + 8).ok_or("the template's fields could not be read")?;
        std::ptr::copy_nonoverlapping(fields.as_ptr(), (item + 8) as *mut u8, 0x20);
        w(item + 8, APP_ID);
        w::<u8>(item + 8 + 0x10, 0);
        w(live_wrapper + 8, item);
        w(live_wrapper + 0x10, g.word);
        for off in [0u64, 8, 0x10, 4] {
            notify(image, FIELD_NOTIFY, item + 8 + off);
        }
        let f = grid(home).ok_or("the grid could not be read before the count")?;
        if f.count != g.count {
            return Err("the grid changed meanwhile".into());
        }
        let back = r64(f.storage + 0x28 + u64::from(f.count) * 8).and_then(|wp| r64(wp + 8)).and_then(|it| r32(it + 8));
        if back != Some(APP_ID) {
            return Err(format!("the new item is not ours ({back:?})"));
        }
        w(f.storage + 8, f.length.max(f.count + 1));
        w(f.list + 0x10, f.count + 1);
        w(f.list + 0x14, f.changes + 1);
        notify(image, APPENDED_NOTIFY, home + GRID_FIELD);
        Ok(f.count)
    }
}

// ---------------------------------------------------------------------------
// The UI's focus messages (read only, `LARP_SHOP_PHONE_FOCUS=1`): every UI
// widget message passes 0x591110 (widget, message); "focus gained" and
// "focus lost" messages have the vtables 0x6317300 / 0x6317340 (VISE
// core/src/game_ui.cpp, its pause-menu rows). Logged while the phone's home
// screen shows, to see whether its icons are such widgets.

const SEND: Addr = Addr(0x59_1110);
const SEND_PROLOGUE: &[u8] = &[0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x8B, 0x01, 0x48, 0x89, 0xD6, 0x48, 0x89, 0xCF];
const FOCUS_GAINED: Addr = Addr(0x631_7300);
const FOCUS_LOST: Addr = Addr(0x631_7340);
static SEND_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static FOCUS_SEEN: AtomicU64 = AtomicU64::new(0);
/// The widget that last gained focus while the home screen showed.
pub(crate) static FOCUSED: AtomicU64 = AtomicU64::new(0);

extern "win64" fn send(widget: u64, message: u64) {
    let image = IMAGE.load(Ordering::Relaxed);
    if image != 0 && message != 0 {
        // SAFETY: a message object: its first word is its vtable.
        let vt = unsafe { std::ptr::read_unaligned(message as *const usize) };
        if (vt == image + FOCUS_GAINED || vt == image + FOCUS_LOST) && larp_hle::settings::shop::screen() == larp_hle::settings::shop::Screen::Home {
            let gained = vt == image + FOCUS_GAINED;
            if gained {
                FOCUSED.store(widget, Ordering::Relaxed);
            }
            if FOCUS_SEEN.fetch_add(1, Ordering::Relaxed) < 300 {
                tracing::info!("phone focus: {} widget {widget:#x} (vtable {:#x}): {}", if gained { "gained" } else { "lost" }, r64(widget).unwrap_or(0), r64(widget + 0x40).map_or("?".into(), |v| format!("+0x40 {v:#x}")));
            }
        }
    }
    // SAFETY: the function as it was (the detour's trampoline).
    unsafe {
        let f: extern "win64" fn(u64, u64) = std::mem::transmute(SEND_ORIGINAL.load(Ordering::Acquire));
        f(widget, message);
    }
}

/// Hooks the widget messages (`LARP_SHOP_PHONE_FOCUS=1`, a test).
pub(crate) fn install_focus(image: usize) {
    if std::env::var("LARP_SHOP_PHONE_FOCUS").as_deref() != Ok("1") {
        return;
    }
    if read::<15>((image + SEND) as u64).is_none_or(|b| b != SEND_PROLOGUE) {
        tracing::warn!("phone focus: off: this build differs at {SEND:#x}");
        return;
    }
    IMAGE.store(image, Ordering::Release);
    let at = image + SEND;
    // SAFETY: a function of this image (prologue checked: no branch in the
    // bytes moved); the hook has its shape and calls it.
    match unsafe { larp_loader::detour_found(at, at + 0x30, send as *const () as usize, &SEND_ORIGINAL) } {
        Ok(()) => tracing::info!("phone focus: on (focus messages logged on the home screen)"),
        Err(e) => tracing::warn!("phone focus: off: {e}"),
    }
}
