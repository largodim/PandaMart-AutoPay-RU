//! The part of PengVIn's native mod interface (ABI 1) this mod uses, so that
//! building it needs nothing of PengVIn's. The host passes one table of its
//! functions to `pengvin_mod_entry`; a table this mod leaves alone is here
//! only as room. The interface grows at its end, and the assertions below
//! hold the places.

use std::mem::{offset_of, size_of};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicPtr, AtomicU64, AtomicUsize, Ordering};
use std::time::Instant;

const ABI: u32 = 1;

/// Text lent for one call.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Utf8 {
    data: *const u8,
    len: usize,
}

impl Utf8 {
    fn new(text: &str) -> Self {
        Utf8 { data: text.as_ptr(), len: text.len() }
    }

    /// None for text longer than `most` bytes or not UTF-8.
    ///
    /// # Safety
    /// The bytes stay readable while the result is used.
    pub unsafe fn text(&self, most: usize) -> Option<&str> {
        if self.len == 0 {
            return Some("");
        }
        if self.data.is_null() || self.len > most {
            return None;
        }
        // SAFETY: by contract.
        std::str::from_utf8(unsafe { std::slice::from_raw_parts(self.data, self.len) }).ok()
    }
}

#[repr(u8)]
#[derive(Clone, Copy)]
pub enum LogLevel {
    Error = 0,
    Warn = 1,
    Info = 2,
    Debug = 3,
}

/// The registers of a staged hook's call. Only rcx, its first argument, is used.
#[repr(C)]
pub struct Regs {
    _before: [u8; 0x170],
    pub rcx: u64,
    _after: [u8; 0x18],
}

pub type HookCallback = unsafe extern "C" fn(user: usize, regs: *mut Regs);
pub type EventFn = unsafe extern "C" fn(user: usize, name: Utf8, payload: Utf8);

/// For [`Host::emit`]: not to this mod's own subscribers.
pub const EVENT_EXCLUDE_SELF: u32 = 2;

#[repr(C)]
struct MemoryApi {
    read: unsafe extern "C" fn(at: usize, into: *mut u8, len: usize) -> bool,
    _write_to_call: [usize; 4],
    title_tls_block: unsafe extern "C" fn() -> usize,
    _win32_tid: usize,
}

#[repr(C)]
struct HooksApi {
    ctx: usize,
    _stage_patch: usize,
    #[allow(clippy::type_complexity)]
    stage_entry: unsafe extern "C" fn(
        ctx: usize,
        at: usize,
        expected: *const u8,
        len: usize,
        before: Option<HookCallback>,
        after: Option<HookCallback>,
        user: usize,
        gate: *const u64,
    ) -> bool,
    _stage_call: usize,
    install_detour: unsafe extern "C" fn(ctx: usize, target: usize, expected: *const u8, len: usize, hook: usize, original: *mut usize) -> bool,
    _remove_detour: usize,
    _trampoline_for: usize,
    alloc_near_stub: unsafe extern "C" fn(code: *const u8, len: usize) -> usize,
}

#[repr(C)]
struct InputApi {
    _ctx_to_block: [usize; 3],
    is_key_down: unsafe extern "C" fn(vk: u8) -> bool,
    _pad_to_focused: [usize; 5],
}

#[repr(C)]
struct EventsApi {
    ctx: usize,
    subscribe: unsafe extern "C" fn(ctx: usize, name: Utf8, callback: EventFn, user: usize) -> u64,
    unsubscribe: unsafe extern "C" fn(ctx: usize, handle: u64) -> bool,
    emit: unsafe extern "C" fn(ctx: usize, name: Utf8, payload: Utf8, flags: u32) -> bool,
}

#[repr(C)]
struct MemoryExtApi {
    ctx: usize,
    _guarded_to_observer: [usize; 4],
    patch_live: unsafe extern "C" fn(ctx: usize, at: usize, expected: *const u8, new: *const u8, len: usize) -> bool,
    _output_size: usize,
}

#[repr(C)]
struct InputExtApi {
    ctx: usize,
    _block_key: usize,
    inject_key: unsafe extern "C" fn(ctx: usize, vk: u8, down: bool) -> bool,
    _want_to_pad_keys: [usize; 4],
}

#[repr(C)]
struct TextureLayer {
    size: u32,
    width: u32,
    height: u32,
    box_count: u32,
    rgba: *const u8,
    rgba_len: usize,
    boxes: *const [u32; 4],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct TextureLayersApi {
    ctx: usize,
    set: unsafe extern "C" fn(ctx: usize, layer: *const TextureLayer) -> bool,
    clear: unsafe extern "C" fn(ctx: usize, width: u32, height: u32) -> bool,
    laid: unsafe extern "C" fn(ctx: usize, width: u32, height: u32) -> u64,
}

/// What the host gives `pengvin_mod_entry`.
#[repr(C)]
pub struct HostApi {
    abi_version: u32,
    size: u32,
    title_base: usize,
    _title_size_and_time: [u32; 2],
    _mod_id: Utf8,
    data_dir: Utf8,
    ctx: usize,
    log: unsafe extern "C" fn(ctx: usize, level: u8, text: Utf8),
    toast: unsafe extern "C" fn(ctx: usize, text: Utf8, ms: u32),
    _actions_config_natives: [u8; 168],
    memory: MemoryApi,
    hooks: HooksApi,
    input: InputApi,
    _audio: [u8; 176],
    events: EventsApi,
    _world: [u8; 56],
    mod_dir: Utf8,
    _actions_ext: [u8; 32],
    memory_ext: MemoryExtApi,
    _gpu_fibers_draw2d: [u8; 240],
    input_ext: InputExtApi,
    _natives_ext: [u8; 32],
    /// From ABI 1.3 on.
    texture_layers: TextureLayersApi,
}

const _: () = {
    assert!(offset_of!(HostApi, data_dir) == 40);
    assert!(offset_of!(HostApi, log) == 64);
    assert!(offset_of!(HostApi, memory) == 248);
    assert!(offset_of!(HostApi, hooks) == 304);
    assert!(offset_of!(HostApi, input) == 368);
    assert!(offset_of!(HostApi, events) == 616);
    assert!(offset_of!(HostApi, mod_dir) == 704);
    assert!(offset_of!(HostApi, memory_ext) == 752);
    assert!(offset_of!(HostApi, input_ext) == 1048);
    assert!(offset_of!(HostApi, texture_layers) == 1136);
    assert!(size_of::<HostApi>() == 1168);
    assert!(offset_of!(Regs, rcx) == 0x170 && size_of::<Regs>() == 0x190);
    assert!(size_of::<TextureLayer>() == 40);
    assert!(offset_of!(Overlay, canvas_create) == 88 && size_of::<Overlay>() == 120);
    assert!(size_of::<Pad>() == 28);
    assert!(offset_of!(ModCallbacks, tick) == 16 && offset_of!(ModCallbacks, shutdown) == 56 && size_of::<ModCallbacks>() == 64);
};

/// The host's functions. Its table stays until after the mod's shutdown.
#[derive(Clone, Copy)]
pub struct Host(&'static HostApi);

// SAFETY: the table does not change, and the host takes these calls on any
// thread (`stage_entry` only during the entry, which it checks itself).
unsafe impl Send for Host {}
// SAFETY: as above.
unsafe impl Sync for Host {}

impl Host {
    /// None for another ABI, or a host from before ABI 1.3: it cannot draw on
    /// the phone's screen.
    ///
    /// # Safety
    /// `api` is null or the host's table, as given to the entry.
    unsafe fn new(api: *const HostApi) -> Option<Self> {
        // SAFETY: every host's table starts with these two fields.
        let fits = !api.is_null() && unsafe { (*api.cast::<[u32; 2]>())[0] == ABI && (*api.cast::<[u32; 2]>())[1] as usize >= size_of::<HostApi>() };
        // SAFETY: as long as the host says, and it stays.
        fits.then(|| Host(unsafe { &*api }))
    }

    pub fn title_base(&self) -> usize {
        self.0.title_base
    }

    /// The mod's own folder.
    pub fn mod_dir(&self) -> &'static str {
        // SAFETY: it stays as long as the table.
        unsafe { self.0.mod_dir.text(1 << 16) }.unwrap_or("")
    }

    /// The folder for what the mod saves.
    pub fn data_dir(&self) -> &'static str {
        // SAFETY: as above.
        unsafe { self.0.data_dir.text(1 << 16) }.unwrap_or("")
    }

    pub fn log(&self, level: LogLevel, text: &str) {
        // SAFETY: the text is lent for the call.
        unsafe { (self.0.log)(self.0.ctx, level as u8, Utf8::new(text)) }
    }

    pub fn toast(&self, text: &str, ms: u32) {
        // SAFETY: as above.
        unsafe { (self.0.toast)(self.0.ctx, Utf8::new(text), ms) }
    }

    /// Reads the title's memory; false where it cannot be read.
    pub fn read(&self, at: usize, into: &mut [u8]) -> bool {
        // SAFETY: the host checks the address and writes only `into`.
        unsafe { (self.0.memory.read)(at, into.as_mut_ptr(), into.len()) }
    }

    /// 0 on a thread that is not the title's.
    pub fn title_tls_block(&self) -> usize {
        // SAFETY: no arguments.
        unsafe { (self.0.memory.title_tls_block)() }
    }

    /// Replaces `old` at `at` with `new`, only where `old` is found.
    ///
    /// # Safety
    /// `new` is valid there while the title runs.
    pub unsafe fn patch_live(&self, at: usize, old: &[u8], new: &[u8]) -> bool {
        let m = &self.0.memory_ext;
        // SAFETY: both have the length given; by contract for the rest.
        !new.is_empty() && old.len() == new.len() && unsafe { (m.patch_live)(m.ctx, at, old.as_ptr(), new.as_ptr(), new.len()) }
    }

    /// Detours `target`, which starts with `first`; `original` gets the
    /// trampoline before a call can reach `hook`.
    ///
    /// # Safety
    /// `target` is a function and `hook` takes its place.
    pub unsafe fn detour(&self, target: usize, first: &[u8], hook: usize, original: &AtomicUsize) -> bool {
        let h = &self.0.hooks;
        // SAFETY: by contract.
        unsafe { (h.install_detour)(h.ctx, target, first.as_ptr(), first.len(), hook, original.as_ptr()) }
    }

    /// Calls `before` and `after` around the function at `at`, beside the
    /// other mods that do. Only during the entry.
    ///
    /// # Safety
    /// `expected` is whole instructions that can be moved.
    pub unsafe fn stage_entry(&self, at: usize, expected: &[u8], before: Option<HookCallback>, after: Option<HookCallback>) -> bool {
        let h = &self.0.hooks;
        // SAFETY: by contract; no gate.
        unsafe { (h.stage_entry)(h.ctx, at, expected.as_ptr(), expected.len(), before, after, 0, std::ptr::null()) }
    }

    /// `code` in executable memory within a near call of the title's.
    ///
    /// # Safety
    /// `code` is valid wherever it lies.
    pub unsafe fn near_stub(&self, code: &[u8]) -> Option<usize> {
        // SAFETY: the host copies it.
        let at = unsafe { (self.0.hooks.alloc_near_stub)(code.as_ptr(), code.len()) };
        (at != 0).then_some(at)
    }

    /// Whether the key (a Windows key code) is down.
    pub fn is_key_down(&self, vk: u8) -> bool {
        // SAFETY: any code will do.
        unsafe { (self.0.input.is_key_down)(vk) }
    }

    /// Sends the title a key as if typed.
    pub fn inject_key(&self, vk: u8, down: bool) -> bool {
        let i = &self.0.input_ext;
        // SAFETY: any code will do.
        unsafe { (i.inject_key)(i.ctx, vk, down) }
    }

    pub fn subscribe(&self, name: &str, callback: EventFn) -> Option<u64> {
        let e = &self.0.events;
        // SAFETY: the name is lent for the call, the callback stays.
        let handle = unsafe { (e.subscribe)(e.ctx, Utf8::new(name), callback, 0) };
        (handle != 0).then_some(handle)
    }

    pub fn unsubscribe(&self, handle: u64) -> bool {
        let e = &self.0.events;
        // SAFETY: the host checks the handle.
        unsafe { (e.unsubscribe)(e.ctx, handle) }
    }

    pub fn emit(&self, name: &str, payload: &str, flags: u32) -> bool {
        let e = &self.0.events;
        // SAFETY: both are lent for the call.
        unsafe { (e.emit)(e.ctx, Utf8::new(name), Utf8::new(payload), flags) }
    }

    /// Lays `boxes` ([left, top, right, bottom]) of the picture over every
    /// texture of the title's of that size, until [`Host::clear_layer`].
    pub fn set_layer(&self, width: u32, height: u32, rgba: &[u8], boxes: &[[u32; 4]]) -> bool {
        let l = &self.0.texture_layers;
        let Ok(box_count) = u32::try_from(boxes.len()) else { return false };
        let size = size_of::<TextureLayer>() as u32;
        let layer = TextureLayer { size, width, height, box_count, rgba: rgba.as_ptr(), rgba_len: rgba.len(), boxes: boxes.as_ptr() };
        // SAFETY: the host copies the picture and the boxes.
        unsafe { (l.set)(l.ctx, &layer) }
    }

    pub fn clear_layer(&self, width: u32, height: u32) -> bool {
        let l = &self.0.texture_layers;
        // SAFETY: numbers only.
        unsafe { (l.clear)(l.ctx, width, height) }
    }

    /// How often the picture of that size was laid.
    pub fn laid(&self, width: u32, height: u32) -> u64 {
        let l = &self.0.texture_layers;
        // SAFETY: numbers only.
        unsafe { (l.laid)(l.ctx, width, height) }
    }
}

/// What the overlay callback draws on, for that call only. The host's goes on
/// after these fields.
#[repr(C)]
pub struct Overlay {
    size: u32,
    ctx: usize,
    pub width: f32,
    pub height: f32,
    _rect_to_pop_clip: [usize; 8],
    canvas_create: unsafe extern "C" fn(ctx: usize, width: u32, height: u32) -> u32,
    canvas_update: unsafe extern "C" fn(ctx: usize, id: u32, rgba: *const u8, len: usize, stride: u32) -> i32,
    canvas_draw: unsafe extern "C" fn(ctx: usize, id: u32, x: f32, y: f32, w: f32, h: f32, r: f32, g: f32, b: f32, a: f32) -> i32,
    canvas_destroy: unsafe extern "C" fn(ctx: usize, id: u32),
}

impl Overlay {
    pub fn canvas_create(&self, width: u32, height: u32) -> Option<u32> {
        // SAFETY: the host lent this for the callback, as below.
        let id = unsafe { (self.canvas_create)(self.ctx, width, height) };
        (id != 0).then_some(id)
    }

    pub fn canvas_update(&self, id: u32, rgba: &[u8], stride: u32) -> bool {
        // SAFETY: the host copies the pixels.
        unsafe { (self.canvas_update)(self.ctx, id, rgba.as_ptr(), rgba.len(), stride) != 0 }
    }

    pub fn canvas_draw(&self, id: u32, x: f32, y: f32, w: f32, h: f32, [r, g, b, a]: [f32; 4]) -> bool {
        // SAFETY: numbers only.
        unsafe { (self.canvas_draw)(self.ctx, id, x, y, w, h, r, g, b, a) != 0 }
    }

    pub fn canvas_destroy(&self, id: u32) {
        // SAFETY: numbers only.
        unsafe { (self.canvas_destroy)(self.ctx, id) }
    }
}

/// One pad's state, with GameInput's button bits.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pad {
    pub buttons: u32,
    pub left_trigger: f32,
    pub right_trigger: f32,
    pub left_x: f32,
    pub left_y: f32,
    pub right_x: f32,
    pub right_y: f32,
}

/// What the entry fills in for the host to call. `user` is not used.
#[repr(C)]
pub struct ModCallbacks {
    size: u32,
    user: usize,
    tick: Option<unsafe extern "C" fn(user: usize, frame: u32, dt: f64, player_ready: bool)>,
    overlay: Option<unsafe extern "C" fn(user: usize, surface: *const Overlay)>,
    on_key: Option<unsafe extern "C" fn(user: usize, vk: u8, down: bool, repeats: u16, modifiers: u8) -> bool>,
    on_mouse: usize,
    on_gamepad: Option<unsafe extern "C" fn(user: usize, slot: u32, connected: bool, pad: *mut Pad) -> u32>,
    shutdown: Option<unsafe extern "C" fn(user: usize)>,
}

/// The mod, as the host calls it.
pub trait Mod {
    /// The mod stays loaded only when this is Ok.
    fn start(host: Host) -> Result<(), String>;
    /// Once a frame on the title's script thread. Other mods (VISE) take some
    /// calls only from here.
    fn tick();
    fn overlay(surface: &Overlay);
    /// True keeps the key from the title.
    fn key(vk: u8, down: bool, repeats: u16) -> bool;
    /// The title reads `pad` as this leaves it.
    fn pad(slot: u32, connected: bool, pad: &mut Pad);
    fn stop();
}

/// Runs `f`; a panic in it goes to the log and not into the host.
fn kept<R>(place: &str, otherwise: R, f: impl FnOnce() -> R) -> R {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|panic| {
        let why = panic.downcast_ref::<String>().map(String::as_str).or_else(|| panic.downcast_ref::<&str>().copied());
        if let Some(h) = crate::host::get() {
            h.log(LogLevel::Error, &format!("panic in {place}: {}", why.unwrap_or("no message")));
        }
        otherwise
    })
}

unsafe extern "C" fn tick<M: Mod>(_user: usize, _frame: u32, _dt: f64, _player_ready: bool) {
    kept("the tick", (), M::tick);
}

unsafe extern "C" fn overlay<M: Mod>(_user: usize, surface: *const Overlay) {
    // SAFETY: null or the host's surface, which starts with its size.
    if !surface.is_null() && unsafe { *surface.cast::<u32>() } as usize >= size_of::<Overlay>() {
        // SAFETY: it has all the fields, and is lent for this call.
        kept("the overlay", (), || M::overlay(unsafe { &*surface }));
    }
}

unsafe extern "C" fn key<M: Mod>(_user: usize, vk: u8, down: bool, repeats: u16, _modifiers: u8) -> bool {
    kept("a key", false, || M::key(vk, down, repeats))
}

unsafe extern "C" fn pad<M: Mod>(_user: usize, slot: u32, connected: bool, pad: *mut Pad) -> u32 {
    if !pad.is_null() {
        // SAFETY: the host's, this call's alone.
        kept("the pad", (), || M::pad(slot, connected, unsafe { &mut *pad }));
    }
    0 // no button is masked: the pad itself was changed
}

unsafe extern "C" fn shutdown<M: Mod>(_user: usize) {
    kept("the shutdown", (), M::stop);
}

/// The body of `pengvin_mod_entry` ([`pengvin_mod!`](crate::pengvin_mod)).
///
/// # Safety
/// Called by the host, with its table and the callbacks to fill in.
pub unsafe fn enter<M: Mod>(api: *const HostApi, callbacks: *mut ModCallbacks) -> bool {
    // SAFETY: by contract.
    let Some(host) = (unsafe { Host::new(api) }) else { return false };
    // SAFETY: null or the host's, which starts with its size.
    if callbacks.is_null() || (unsafe { *callbacks.cast::<u32>() } as usize) < size_of::<ModCallbacks>() {
        return false;
    }
    crate::host::set(host);
    if let Err(why) = kept("the start", Err("the start failed".to_owned()), || M::start(host)) {
        host.log(LogLevel::Error, &why);
        return false;
    }
    // SAFETY: it has all the fields, and is this call's alone.
    let c = unsafe { &mut *callbacks };
    c.tick = Some(tick::<M>);
    c.overlay = Some(overlay::<M>);
    c.on_key = Some(key::<M>);
    c.on_gamepad = Some(pad::<M>);
    c.shutdown = Some(shutdown::<M>);
    true
}

/// Exports the entry PengVIn looks for, for a [`Mod`](crate::pengvin::Mod).
#[macro_export]
macro_rules! pengvin_mod {
    ($mod:ty) => {
        /// # Safety
        /// Called by PengVIn's host.
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn pengvin_mod_entry(api: *const $crate::pengvin::HostApi, callbacks: *mut $crate::pengvin::ModCallbacks) -> bool {
            // SAFETY: by contract.
            unsafe { $crate::pengvin::enter::<$mod>(api, callbacks) }
        }
    };
}

/// Whether `at` is in the title's code: its image, or its script modules on
/// its heap. The host and the mods are loaded above both.
pub fn is_title_code(at: usize) -> bool {
    (0x1_0000..0x5000_0000_0000).contains(&at)
}

/// Defines `$name`, the detour of a native's handler. It passes the handler's
/// argument and the address the call returns to on to
/// `$body: extern "win64" fn(*mut T, usize)`.
#[macro_export]
macro_rules! native_hook {
    (fn $name:ident => $body:path) => {
        #[unsafe(naked)]
        extern "win64" fn $name(context: *mut ::core::ffi::c_void) {
            ::core::arch::naked_asm!("mov rdx, [rsp]", "jmp {}", sym $body)
        }
    };
}

/// How long work may take before it counts as stuck.
const STUCK_MS: u64 = 5000;

/// What [`Gate::run`] did with the work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pass {
    Done,
    /// The host or a mod called, not the title.
    NotTitle,
    /// Earlier work has not finished.
    Busy,
    /// Earlier work has not finished for seconds, most likely cut off in the
    /// step named here. Told once for each such work.
    Stuck(&'static str),
}

/// Runs a hook's work for the title's own calls, one at a time, without ever
/// waiting. The host and other mods call natives too, under a guard that
/// leaves a faulting call without unwinding: work cut off there would keep its
/// locks, and the next call would wait for them forever.
pub struct Gate {
    /// When the work under way started, in milliseconds from 1; 0: none is.
    started: AtomicU64,
    /// The start of the stuck work already told.
    told: AtomicU64,
    step: AtomicPtr<&'static str>,
}

impl Gate {
    #[allow(clippy::new_without_default)]
    pub const fn new() -> Self {
        Gate { started: AtomicU64::new(0), told: AtomicU64::new(0), step: AtomicPtr::new(std::ptr::null_mut()) }
    }

    /// Does `work` if `caller` is the title's code and no other is under way.
    pub fn run(&self, caller: usize, work: impl FnOnce()) -> Pass {
        static EPOCH: OnceLock<Instant> = OnceLock::new();
        self.run_at(EPOCH.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1, caller, work)
    }

    /// Names the part of the work that starts here: `gate.step(&"doors")`.
    pub fn step(&self, name: &'static &'static str) {
        self.step.store(std::ptr::from_ref(name).cast_mut(), Ordering::Relaxed);
    }

    fn run_at(&self, now: u64, caller: usize, work: impl FnOnce()) -> Pass {
        struct Finish<'a>(&'a AtomicU64);
        impl Drop for Finish<'_> {
            fn drop(&mut self) {
                self.0.store(0, Ordering::Release);
            }
        }
        if !is_title_code(caller) {
            return Pass::NotTitle;
        }
        if let Err(started) = self.started.compare_exchange(0, now, Ordering::Acquire, Ordering::Relaxed) {
            if now.saturating_sub(started) <= STUCK_MS || self.told.swap(started, Ordering::Relaxed) == started {
                return Pass::Busy;
            }
            // SAFETY: null or the 'static reference `step` stored.
            let step = unsafe { self.step.load(Ordering::Relaxed).as_ref() };
            return Pass::Stuck(step.copied().unwrap_or("its first step"));
        }
        let _finish = Finish(&self.started);
        work();
        Pass::Done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TITLE: usize = 0x1_4000_1000;

    #[test]
    fn only_the_titles_calls_do_the_work_one_at_a_time() {
        let gate = Gate::new();
        let host = only_the_titles_calls_do_the_work_one_at_a_time as *const () as usize;
        assert_eq!(gate.run(host, || panic!("not the title's call")), Pass::NotTitle);
        let outer = gate.run(TITLE, || {
            assert_eq!(gate.run(TITLE, || panic!("a second at once")), Pass::Busy);
        });
        assert_eq!(outer, Pass::Done);
        assert_eq!(gate.run(TITLE, || {}), Pass::Done);
    }

    #[test]
    fn work_cut_off_is_told_once_and_never_waited_for() {
        let gate = Gate::new();
        gate.step(&"doors");
        gate.started.store(10_000, Ordering::Relaxed);
        for (late, want) in [(STUCK_MS, Pass::Busy), (STUCK_MS + 1, Pass::Stuck("doors")), (STUCK_MS + 2, Pass::Busy)] {
            assert_eq!(gate.run_at(10_000 + late, TITLE, || panic!("behind stuck work")), want, "{late} ms late");
        }
    }

    #[test]
    fn another_abi_or_an_older_host_is_refused() {
        for head in [[ABI + 1, size_of::<HostApi>() as u32], [ABI, offset_of!(HostApi, texture_layers) as u32]] {
            // SAFETY: only the two fields are read of a table refused.
            assert!(unsafe { Host::new(head.as_ptr().cast()) }.is_none());
        }
    }
}
