//! Which page the title's phone shows (phone-mod\PHONEAPP.md, run 224):
//! the phone's scripts open a screen with native 0x44ccee0
//! (id 0xA6F162820AC173A1: a 32-bit screen hash, then a struct whose first
//! word is the screen's view type) and close it with 0x44ce460 (id
//! 0x74EC2C525D399F5C: the view, the same type in its first word) when B
//! goes back to the home screen. Measured hashes: My Vehicles 0x824b06cf,
//! WhatUp 0xface6fbe, Camera 0xafa5c049; taking the phone out opens the
//! phone's shell 0xdbc891b6 and its HOME SCREEN 0x5af9e133, putting it away
//! closes them (runs 224-225). So the home screen shows while 0x5af9e133 is
//! the newest screen open and the phone is out (its UI events are read
//! every frame: shop.rs PHONE_PEEK); an app shows while a screen opened
//! after it is open. Both natives are only watched: the handlers run as
//! they were.

use crate::modaddr::Addr;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use larp_hle::settings::shop::{self as menu, Screen};

#[path = "visephone.rs"]
mod visephone;

#[path = "banktrace.rs"]
pub(crate) mod banktrace;

const OPEN_SCREEN: Addr = Addr(0x44c_cee0);
const CLOSE_VIEW: Addr = Addr(0x44c_e460);
/// PLAYER::VI_GET_PLAYER_CHARACTER_HASH and its answer for Lucia
/// (shopfitness.rs).
const PLAYER_CHARACTER: Addr = Addr(0x450_0a90);
const LUCIA: u32 = 0xd058_819f;
/// The phone's home screen (runs 224-225).
pub(crate) const HOME: u32 = 0x5af9_e133;
/// My Vehicles' screen (run 224).
#[allow(dead_code)]
pub(crate) const MY_VEHICLES: u32 = 0x824b_06cf;

static OPEN_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static CLOSE_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
/// The screens open, oldest first: (view type, screen hash).
static STACK: Mutex<Vec<(u64, u32)>> = Mutex::new(Vec::new());
/// The home screens open, oldest first, by their view: the title opens a new
/// one before it closes the old one, and both have the same view type.
static HOMES: Mutex<Vec<u64>> = Mutex::new(Vec::new());

/// Which of `stack` closes with `view`, of type `kind`: the newest of that
/// type, but a home screen is found by its view (`homes`, as many as `stack`
/// has). None: a home screen that is not in `stack` any more.
fn closing(stack: &[(u64, u32)], homes: &[u64], kind: u64, view: u64) -> Option<usize> {
    let newest = stack.iter().rposition(|s| s.0 == kind)?;
    if stack[newest].1 != HOME {
        return Some(newest);
    }
    let nth = homes.iter().rposition(|&h| h == view)?;
    stack.iter().enumerate().filter(|(_, s)| s.1 == HOME).nth(nth).map(|(i, _)| i)
}

// Stock UiCallScreen, observed while Pete rings (run 224 and IslandScout).
// Incoming calls can appear with no phone peek, so track the registration
// itself. Only the isolated DLL runner installs the pad callback.
const CALL: u32 = 0xdd43_96c6;
const CALL_CLASS: u32 = 0x15d1_7818;
static TEST_DND: AtomicBool = AtomicBool::new(false);
static CALL_BEGAN: AtomicU64 = AtomicU64::new(0);

fn requested(dnd: Option<&str>) -> bool {
    dnd == Some("1")
}

pub(crate) fn enable_test_dnd() -> bool {
    let dnd = std::env::var("LARP_TEST_DND").ok();
    if !requested(dnd.as_deref()) { return false; }
    TEST_DND.store(true, Ordering::Release);
    tracing::info!("test DND: on, auto-decline only while the stock call screen is active");
    true
}

pub(crate) fn test_call_age() -> Option<u64> {
    let started = CALL_BEGAN.load(Ordering::Acquire);
    if started == 0 { return None; }
    crate::shop::now_ms().checked_sub(started)
}

fn call_screen(hash: u32, class: Option<u64>) -> bool {
    hash == CALL && class.is_some_and(|c| c as u32 == CALL_CLASS)
}

// A ringing notification has no home-screen peeks. The last app peek
// can predate the call by minutes. Preserve only the live call so the
// matching close can still disarm the test, with a cap for a lost close.
fn discard_stale_apps(stack: &mut Vec<(u64, u32)>, call_age: Option<u64>) {
    if call_age.is_some_and(|age| age < 30_000) {
        stack.retain(|&(_, hash)| hash == CALL);
    } else {
        stack.clear();
    }
}

fn disarm_call(reason: &str) {
    let started = CALL_BEGAN.swap(0, Ordering::AcqRel);
    if started != 0 {
        let elapsed = crate::shop::now_ms().saturating_sub(started);
        // Pete rings for about 15.4 s untouched. A view disappearing
        // on its own or being replaced is not evidence of a rejection.
        if elapsed >= 12_000 {
            tracing::warn!("test DND: timeout after {elapsed} ms ({reason}), rejection failed");
        } else if elapsed > 2600 || reason != "closed" {
            tracing::warn!("test DND: {reason} after {elapsed} ms, rejection unconfirmed");
        } else {
            tracing::info!("test DND: call screen closed after {elapsed} ms");
        }
    }
}

// Observed on Request: Home closes underneath My Vehicles, followed
// immediately by that same vehicle view. Back closes the app first.
// This is only a hint; delivery must independently verify the new entity.
#[derive(Default)]
struct VehicleClose {
    pending: Option<(u64, u64)>, // time, vehicle view type
    last: u64,
}

impl VehicleClose {
    fn observe(&mut self, now: u64, stack: &[(u64, u32)], closing: Option<usize>) {
        let previous = self.pending.take();
        let Some(i) = closing else { return };
        let Some(&(view, screen)) = stack.get(i) else { return };
        if screen == HOME && i + 2 == stack.len() && stack[i + 1].1 == MY_VEHICLES {
            self.pending = Some((now, stack[i + 1].0));
        } else if screen == MY_VEHICLES && i + 1 == stack.len()
            && previous.is_some_and(|(t, kind)| view == kind && now.checked_sub(t).is_some_and(|dt| dt <= 100))
        {
            self.last = now;
        }
    }
}

static VEHICLE_CLOSE: Mutex<VehicleClose> = Mutex::new(VehicleClose { pending: None, last: 0 });

pub(crate) fn vehicle_request_ms() -> u64 {
    VEHICLE_CLOSE.lock().unwrap_or_else(|e| e.into_inner()).last
}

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

/// The u64 at `at`, if it can be read.
fn word(at: u64) -> Option<u64> {
    if at < 0x1_0000 || at >> 47 != 0 {
        return None;
    }
    let mut v = 0u64;
    let mut got = 0usize;
    // SAFETY: writes at most 8 bytes into `v`; fails, not faults.
    let ok = unsafe { ReadProcessMemory(GetCurrentProcess(), at as usize, std::ptr::from_mut(&mut v).cast(), 8, &mut got) };
    (ok != 0 && got == 8).then_some(v)
}

extern "win64" fn open_screen(context: *mut Context) {
    // SAFETY: the context a native handler is given: two cells.
    let (hash, view) = unsafe { (*(*context).args as u32, *(*context).args.add(1)) };
    opened(hash, view);
    // SAFETY: the handler as it was (the detour's trampoline).
    unsafe {
        let handler: extern "win64" fn(*mut Context) = std::mem::transmute(OPEN_ORIGINAL.load(Ordering::Acquire));
        handler(context);
    }
}

fn opened(hash: u32, view: u64) {
    VEHICLE_CLOSE.lock().unwrap_or_else(|e| e.into_inner()).pending = None;
    crate::phonegrid::opened(hash, view);
    if let Some(kind) = word(view) {
        let mut stack = STACK.lock().unwrap_or_else(|e| e.into_inner());
        stack.push((kind, hash));
        banktrace::screen(hash);
        if hash == HOME {
            HOMES.lock().unwrap_or_else(|e| e.into_inner()).push(view);
        }
        if TEST_DND.load(Ordering::Relaxed) {
            if hash == CALL && call_screen(hash, kind.checked_add(0x18).and_then(word)) {
                CALL_BEGAN.store(crate::shop::now_ms().max(1), Ordering::Release);
                tracing::info!("test DND: call screen registered, declining");
            } else {
                // Do not send Back to a newer screen, even if unregister is late.
                disarm_call("another screen opened");
            }
        }
        tracing::info!("phone page: screen {hash:#010x} opened (view type {kind:#x}; {} open)", stack.len());
    }
}

extern "win64" fn close_view(context: *mut Context) {
    // SAFETY: the context a native handler is given: one cell.
    let view = unsafe { *(*context).args };
    closed(view);
    // SAFETY: as above.
    unsafe {
        let handler: extern "win64" fn(*mut Context) = std::mem::transmute(CLOSE_ORIGINAL.load(Ordering::Acquire));
        handler(context);
    }
}

fn closed(view: u64) {
    crate::phonegrid::closed(view);
    let kind = word(view);
    let mut stack = STACK.lock().unwrap_or_else(|e| e.into_inner());
    let mut homes = HOMES.lock().unwrap_or_else(|e| e.into_inner());
    let at = kind.and_then(|kind| closing(&stack, &homes, kind, view));
    let now = crate::shop::now_ms();
    let peek = crate::shop::PHONE_PEEK.load(Ordering::Relaxed);
    let live = peek != 0 && now < peek + 2000;
    VEHICLE_CLOSE.lock().unwrap_or_else(|e| e.into_inner()).observe(now, &stack, at.filter(|_| live));
    if let Some(at) = at {
        let (_, hash) = stack.remove(at);
        banktrace::screen(stack.last().map_or(0, |s| s.1));
        if hash == HOME
            && let Some(i) = homes.iter().rposition(|&h| h == view)
        {
            homes.remove(i);
        }
        if hash == CALL { disarm_call("closed"); }
        tracing::info!("phone page: screen {hash:#010x} closed ({} open)", stack.len());
    }
}

/// VISE registers the same five handlers used by the standalone phone.
/// Never split their ownership by trying the direct path one hook at a time.
pub(crate) fn share_with_vise() -> bool {
    if !crate::modaddr::in_dll() {
        return false;
    }
    match std::env::var("PHONEMOD_VISE").as_deref() {
        Ok("1") => true,
        Ok("0") => false,
        _ => {
            #[cfg(target_os = "linux")]
            use larp_loader::win::{GetModuleHandleW};
            #[cfg(windows)]
            unsafe extern "system" {
                fn GetModuleHandleW(name: *const u16) -> *mut std::ffi::c_void;
            }
            let name: Vec<u16> = "vise_core.dll".encode_utf16().chain(Some(0)).collect();
            // SAFETY: query only. Registration uses the public API at tick.
            !unsafe { GetModuleHandleW(name.as_ptr()) }.is_null()
        }
    }
}

struct PhoneCalls {
    open: usize,
    close: usize,
    clear: usize,
    text: usize,
    peek: usize,
}

static SHARED: std::sync::OnceLock<PhoneCalls> = std::sync::OnceLock::new();

pub(crate) fn install_shared(image: usize) {
    use crate::{phonegrid, shop, shoprooms};
    let calls = PhoneCalls {
        open: image + OPEN_SCREEN,
        close: image + CLOSE_VIEW,
        clear: image + phonegrid::CLEARED,
        text: image + phonegrid::CREATE_TEXT,
        peek: image + shop::PHONE_PEEK_AT,
    };
    if [calls.open, calls.close, calls.clear, calls.text, calls.peek].contains(&0)
        || !phonegrid::prepare(image, true) || SHARED.set(calls).is_err()
    {
        tracing::warn!("phone grid: observer unavailable on this build, trying the VISE phone API alone");
        visephone::enable(false);
        return;
    }
    // SAFETY: before gameplay, on the verified build. This observer uses
    // the same context and handler ABI as shoprooms' existing observer.
    match unsafe { shoprooms::observe_scripts(image, phone_event as *const () as usize) } {
        Ok(()) => {
            phonegrid::enable_shared();
            visephone::enable(true);
        }
        Err(e) => {
            tracing::warn!("phone grid: observer unavailable ({e}), trying the VISE phone API alone");
            visephone::enable(false);
        }
    }
}

/// The interpreter still invokes each original game handler exactly once,
/// including any VISE phone registration or notification processing.
/// Do not format strings, query the resolver or allocate on unrelated calls.
extern "win64" fn phone_event(ctx: *mut Context, handler: usize) {
    // SAFETY: this is the live script call on its original thread. Access
    // arguments only for known phone calls with enough input cells.
    unsafe {
        let original: extern "win64" fn(*mut Context) = std::mem::transmute(handler);
        let Some(c) = SHARED.get() else {
            let _in_script = crate::shoprooms::enter_script_dispatch();
            return original(ctx);
        };
        if handler != c.peek && handler != c.open && handler != c.close && handler != c.clear && handler != c.text {
            {
                let _in_script = crate::shoprooms::enter_script_dispatch();
                original(ctx);
            }
            crate::shoprooms::ship_poll(handler);
            return;
        }
        if ctx.is_null() || (*ctx).args.is_null() || (*ctx).argc < 1 {
            let _in_script = crate::shoprooms::enter_script_dispatch();
            return original(ctx);
        }
        let (args, argc) = ((*ctx).args, (*ctx).argc);
        let first = *args;
        let mut read_slot = false;
        if handler == c.open && argc >= 2 {
            opened(first as u32, *args.add(1));
        } else if handler == c.close {
            closed(first);
        } else if handler == c.text {
            if banktrace::active() {
                for i in 0..argc.min(3) as usize {
                    banktrace::candidate(*args.add(i));
                }
            }
            // Inspect the original arguments before VISE fills its page.
            // A hosted PandaMart tile is read back only after that fill.
            read_slot = crate::phonegrid::on_text(argc, args);
        }
        let phone = handler == c.peek && crate::shop::peek_channel(first as u32);
        {
            let _in_script = crate::shoprooms::enter_script_dispatch();
            original(ctx);
        }
        if phone {
            crate::shop::on_phone_event((*ctx).argc, (*ctx).args, (*ctx).results);
            // Pages may change without reopening the phone.
            read_slot = !(*ctx).results.is_null() && *(*ctx).results & 255 != 0;
        } else if handler == c.clear {
            crate::phonegrid::on_clear(first);
        }
        if read_slot {
            crate::phonegrid::sync_vise_slot();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dnd_requires_an_explicit_test_switch_and_the_exact_call_view() {
        assert!(requested(Some("1")));
        assert!(!requested(Some("true")));
        assert!(!requested(None));
        assert!(!requested(Some("0")));
        assert!(call_screen(CALL, Some(0x5a1_15d1_7818)));
        assert!(!call_screen(CALL, None));
        assert!(!call_screen(CALL, Some(0x910d_6a0f)));
        assert!(!call_screen(HOME, Some(CALL_CLASS as u64)));
        assert!(!call_screen(MY_VEHICLES, Some(CALL_CLASS as u64)));
    }

    #[test]
    fn stale_home_peek_does_not_cancel_a_new_ringing_notification() {
        let screens = vec![(1, HOME), (2, MY_VEHICLES), (3, CALL)];
        let mut stack = screens.clone();
        discard_stale_apps(&mut stack, Some(2));
        assert_eq!(stack, [(3, CALL)]);
        discard_stale_apps(&mut stack, Some(30_000));
        assert!(stack.is_empty());
        let mut regular = screens;
        discard_stale_apps(&mut regular, None);
        assert!(regular.is_empty());
    }

    #[test]
    fn vehicle_close_pair_requires_the_same_top_view() {
        let mut mark = VehicleClose::default();
        let open = [(1, HOME), (2, MY_VEHICLES)];
        mark.observe(100, &open, Some(0));
        assert_eq!(mark.last, 0);
        mark.observe(101, &open[1..], Some(0));
        assert_eq!(mark.last, 101);
        mark.observe(102, &open[1..], Some(0)); // cannot reuse the first half
        assert_eq!(mark.last, 101);
    }

    #[test]
    fn backing_out_interruption_or_timeout_never_counts_as_request() {
        let open = [(1, HOME), (2, MY_VEHICLES)];
        let mut mark = VehicleClose::default();
        mark.observe(100, &open, Some(1));
        mark.observe(101, &open[..1], Some(0));
        mark.observe(200, &open, Some(0));
        mark.observe(201, &[], None);
        mark.observe(202, &open[1..], Some(0));
        mark.observe(300, &open, Some(0));
        mark.observe(401, &open[1..], Some(0));
        mark.observe(500, &open, Some(0));
        mark.observe(501, &[(3, MY_VEHICLES)], Some(0));
        mark.observe(600, &[(1, HOME), (2, MY_VEHICLES), (3, 42)], Some(0));
        mark.observe(601, &open[1..], Some(0));
        assert_eq!(mark.last, 0);
    }

    #[test]
    fn an_old_home_screen_closes_under_the_new_one() {
        let open = [(1, HOME), (2, 42), (1, HOME)];
        assert_eq!(closing(&open, &[0x10, 0x20], 1, 0x10), Some(0));
        assert_eq!(closing(&open, &[0x10, 0x20], 1, 0x20), Some(2));
        assert_eq!(closing(&open, &[0x10, 0x20], 2, 0x30), Some(1));
        assert_eq!(closing(&open[1..], &[0x20], 1, 0x10), None); // forgotten while the phone was away
    }

    #[test]
    fn shared_observer_forwards_unrelated_calls_and_short_frames_once() {
        extern "win64" fn record(frame: *mut Context) {
            // SAFETY: this test supplies a live frame with one writable result.
            unsafe { *(*frame).results += 1 };
        }
        let handler = record as *const () as usize;
        let mut calls = 0;
        let mut frame = Context { args: std::ptr::null_mut(), results: &mut calls, argc: 0, reserved: 0 };
        phone_event(&mut frame, handler);
        assert_eq!(calls, 1);
        assert!(SHARED.set(PhoneCalls { open: handler, close: 1, clear: 2, text: 3, peek: 4 }).is_ok());
        phone_event(&mut frame, handler);
        assert_eq!(calls, 2);
        let mut arg = HOME as u64;
        frame.args = &mut arg;
        frame.argc = 1;
        phone_event(&mut frame, handler);
        assert_eq!(calls, 3);
        assert!(STACK.lock().unwrap().is_empty());
    }
}

/// Watches the two natives (with the shop on). Before the title runs.
pub(crate) fn install(image: usize) {
    for (rva, hook, original) in [(OPEN_SCREEN, open_screen as *const () as usize, &OPEN_ORIGINAL), (CLOSE_VIEW, close_view as *const () as usize, &CLOSE_ORIGINAL)] {
        let at = image + rva;
        // SAFETY: a native handler of this image (the shop checks the build);
        // the hook has a handler's shape and calls the original.
        if let Err(e) = unsafe { larp_loader::detour_found(at, at + 0x30, hook, original) } {
            tracing::warn!("phone page: the native at title+{rva:#x} not watched: {e}");
        }
    }
    crate::phonegrid::install(image);
    crate::phonegrid::install_focus(image);
}

/// On PengVIn's tick: what VISE takes from a mod only there.
#[cfg(target_os = "linux")]
pub(crate) fn host_tick() {
    visephone::host_tick(crate::shop::now_ms());
}

/// On the shop's hook, often: the page the phone shows, given to the menu
/// when it changes. The phone is away when its UI events have not been
/// read for 2 s (after 5 s more every screen is taken as closed, in case
/// a close was missed), or when its home screen is not open.
pub(crate) fn tick(image: usize) {
    let now = crate::shop::now_ms();
    let peek = crate::shop::PHONE_PEEK.load(Ordering::Relaxed);
    // (2 s: a purchase's hitch held the UI events back 0.8 s once and
    // closed the shop for nothing, run 232.)
    let out = peek != 0 && now < peek + 2000;
    let screen = {
        let mut stack = STACK.lock().unwrap_or_else(|e| e.into_inner());
        if !out {
            VEHICLE_CLOSE.lock().unwrap_or_else(|e| e.into_inner()).pending = None;
        }
        if !out && peek != 0 && now > peek + 7000 && !stack.is_empty() {
            discard_stale_apps(&mut stack, test_call_age());
            // Only a call can be left, never a home screen.
            HOMES.lock().unwrap_or_else(|e| e.into_inner()).clear();
            if stack.is_empty() { disarm_call("registration lost"); }
        }
        match stack.iter().rposition(|s| s.1 == HOME) {
            _ if !out => Screen::Away,
            None => Screen::Away,
            Some(at) if at + 1 == stack.len() => Screen::Home,
            Some(_) => stack.last().map_or(Screen::Away, |s| Screen::App(s.1)),
        }
    };
    let (screen, launch) = visephone::tick(now, screen);
    if menu::screen() != screen {
        banktrace::screen(if let Screen::App(hash) = screen { hash } else { 0 });
        tracing::info!("phone page: now {screen:?}");
        if screen == Screen::Home {
            // SAFETY: the shop's hook runs on a script thread; it only reads.
            let who = unsafe { crate::shop::call(image + PLAYER_CHARACTER, &[0])[0] } as u32;
            tracing::info!("phone page: the phone of {who:#010x}");
            menu::set_lucia(who == LUCIA);
        }
        menu::set_screen(screen);
    }
    if let Some(id) = launch {
        menu::launch_vise_app(id);
    }
}
