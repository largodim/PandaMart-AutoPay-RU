//! The title's GameInput, wrapped (see the parent module).

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use super::{GamepadState, give, note_walk};
use crate::settings::menu;
use crate::title;

const CURRENT: usize = 4;
const NEXT: usize = 5;
const PREVIOUS: usize = 6;
const TIMESTAMP: usize = 5;
const KEY_COUNT: usize = 14;
const KEY_STATE: usize = 15;
const GAMEPAD_STATE: usize = 22;

static ORIGINAL_CURRENT: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_NEXT: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_PREVIOUS: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_STATE: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_COUNT: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_KEYS: AtomicUsize = AtomicUsize::new(0);
static READING_WRAPPED: AtomicBool = AtomicBool::new(false);
type Current = unsafe extern "system" fn(*mut c_void, u32, *mut c_void, *mut *mut c_void) -> i32;
type Other = unsafe extern "system" fn(*mut c_void, *mut c_void, u32, *mut c_void, *mut *mut c_void) -> i32;
type Timestamp = unsafe extern "system" fn(*mut c_void) -> u64;
type Count = unsafe extern "system" fn(*mut c_void) -> u32;
type Keys = unsafe extern "system" fn(*mut c_void, u32, *mut c_void) -> u32;
type State = unsafe extern "system" fn(*mut c_void, *mut GamepadState) -> bool;

/// Wraps the title's input once the loader has bound its GameInput import.
pub fn install(title_base: usize) -> Result<(), String> {
    let slot = title::import_slot_or(title_base, "gameinput.dll", "GameInputCreate", Some(1)).ok_or("the title imports no GameInputCreate")?;
    let create = title::bound(title_base, slot, 600).ok_or("GameInputCreate was not bound within 10 minutes")?;
    // SAFETY: the loader's GameInputCreate, as the title calls it.
    let create: unsafe extern "system" fn(*mut *mut c_void) -> i32 = unsafe { std::mem::transmute(create) };
    let mut input: *mut c_void = std::ptr::null_mut();
    // SAFETY: as above; `input` receives the object.
    let hr = unsafe { create(&mut input) };
    if hr < 0 || input.is_null() {
        return Err(format!("GameInputCreate failed ({:#010x})", hr as u32));
    }
    // SAFETY: a COM-style object: its first word is its method table.
    let table = unsafe { *(input as *const *mut usize) };
    // SAFETY: slots 4..6 of IGameInput take these signatures.
    unsafe {
        let was = title::swap_slot(table.add(CURRENT) as usize, current as *const () as usize).ok_or("the input object's table is not writable")?;
        ORIGINAL_CURRENT.store(was, Ordering::Release);
        if let Some(was) = title::swap_slot(table.add(NEXT) as usize, next as *const () as usize) {
            ORIGINAL_NEXT.store(was, Ordering::Release);
        }
        if let Some(was) = title::swap_slot(table.add(PREVIOUS) as usize, previous as *const () as usize) {
            ORIGINAL_PREVIOUS.store(was, Ordering::Release);
        }
        let release: unsafe extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(*table.add(2));
        release(input);
    }
    tracing::info!("input: the title's GameInput is wrapped (object {input:p}): the pad reaches the shop menu first");
    Ok(())
}

/// The first reading's method table gets the gamepad wrapper (one table
/// serves every reading).
fn reading(out: *mut *mut c_void) {
    if READING_WRAPPED.load(Ordering::Acquire) || out.is_null() {
        return;
    }
    // SAFETY: the loader wrote a reading object (or null) there.
    let r = unsafe { *out };
    if r.is_null() || READING_WRAPPED.swap(true, Ordering::AcqRel) {
        return;
    }
    // SAFETY: IGameInputReading methods, matching the loader's READING table.
    unsafe {
        let table = *(r as *const *mut usize);
        match title::swap_slot(table.add(GAMEPAD_STATE) as usize, gamepad_state as *const () as usize) {
            Some(was) => {
                ORIGINAL_STATE.store(was, Ordering::Release);
                tracing::info!("input: the readings' gamepad state is wrapped");
                // Publish the forwarding addresses before other readers can
                // observe our wrappers. These two methods share one policy.
                let count = table.add(KEY_COUNT);
                let keys = table.add(KEY_STATE);
                ORIGINAL_COUNT.store(*count, Ordering::Release);
                ORIGINAL_KEYS.store(*keys, Ordering::Release);
                if title::swap_slot(count as usize, key_count as *const () as usize).is_none() {
                    tracing::warn!("input: phone keyboard isolation unavailable");
                } else if title::swap_slot(keys as usize, key_state as *const () as usize).is_none() {
                    let _ = title::swap_slot(count as usize, ORIGINAL_COUNT.load(Ordering::Acquire));
                    tracing::warn!("input: phone keyboard isolation unavailable");
                } else {
                    tracing::info!("input: mapped keys stay with the active phone shop");
                }
            }
            None => tracing::warn!("input: the reading's table is not writable; the pad does not reach the shop"),
        }
    }
}

fn keyboard_read(captured: bool, native: impl FnOnce() -> u32) -> u32 {
    if captured { 0 } else { native() }
}

unsafe extern "system" fn key_count(this: *mut c_void) -> u32 {
    // SAFETY: original GetKeyCount with its unmodified reading.
    keyboard_read(menu::phone_owns_keys(), || unsafe {
        std::mem::transmute::<usize, Count>(ORIGINAL_COUNT.load(Ordering::Acquire))(this)
    })
}

unsafe extern "system" fn key_state(this: *mut c_void, count: u32, out: *mut c_void) -> u32 {
    // SAFETY: forward GetKeyState with the caller's original buffer.
    keyboard_read(menu::phone_owns_keys(), || unsafe {
        std::mem::transmute::<usize, Keys>(ORIGINAL_KEYS.load(Ordering::Acquire))(this, count, out)
    })
}

unsafe extern "system" fn current(this: *mut c_void, kind: u32, device: *mut c_void, out: *mut *mut c_void) -> i32 {
    // SAFETY: the method we replaced, with its own arguments.
    let hr = unsafe { std::mem::transmute::<usize, Current>(ORIGINAL_CURRENT.load(Ordering::Acquire))(this, kind, device, out) };
    if hr >= 0 {
        reading(out);
    }
    hr
}

unsafe extern "system" fn next(this: *mut c_void, from: *mut c_void, kind: u32, device: *mut c_void, out: *mut *mut c_void) -> i32 {
    // SAFETY: as above.
    let hr = unsafe { std::mem::transmute::<usize, Other>(ORIGINAL_NEXT.load(Ordering::Acquire))(this, from, kind, device, out) };
    if hr >= 0 {
        reading(out);
    }
    hr
}

unsafe extern "system" fn previous(this: *mut c_void, from: *mut c_void, kind: u32, device: *mut c_void, out: *mut *mut c_void) -> i32 {
    // SAFETY: as above.
    let hr = unsafe { std::mem::transmute::<usize, Other>(ORIGINAL_PREVIOUS.load(Ordering::Acquire))(this, from, kind, device, out) };
    if hr >= 0 {
        reading(out);
    }
    hr
}

unsafe extern "system" fn gamepad_state(this: *mut c_void, state: *mut GamepadState) -> bool {
    // SAFETY: the method we replaced.
    let ok = unsafe { std::mem::transmute::<usize, State>(ORIGINAL_STATE.load(Ordering::Acquire))(this, state) };
    if !ok || state.is_null() {
        note_walk(None);
        return ok;
    }
    // SAFETY: successful GetGamepadState on this IGameInputReading.
    // Its timestamp stays the same when a held state is read again.
    let stamp = unsafe {
        let table = *(this as *const *const usize);
        std::mem::transmute::<usize, Timestamp>(*table.add(TIMESTAMP))(this)
    };
    // SAFETY: the loader filled the state.
    let _ = give(unsafe { &mut *state }, stamp, 0);
    ok
}

#[test]
fn keyboard_duplicate_is_never_sent_with_a_mapped_phone_press() {
    // GetKeyCount and GetKeyState return zero while captured. Other apps
    // receive the original result and untouched forwarding behaviour.
    let mut written = false;
    assert_eq!(keyboard_read(true, || 2), 0);
    assert_eq!(keyboard_read(true, || { written = true; 2 }), 0);
    assert!(!written);
    assert_eq!(keyboard_read(false, || 2), 2);
    assert_eq!(keyboard_read(false, || { written = true; 2 }), 2);
    assert!(written);
}
