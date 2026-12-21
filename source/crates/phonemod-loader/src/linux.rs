//! The Linux side: a native mod of PengVIn has no Windows API under it and
//! places its hooks through its host.

use std::sync::atomic::AtomicUsize;

use crate::DetourError;

/// PengVIn's host, for the whole mod.
pub mod host {
    use std::path::Path;
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
    use std::sync::{Mutex, OnceLock};

    use crate::pengvin::{EVENT_EXCLUDE_SELF, Host, LogLevel, Utf8};

    static HOST: OnceLock<Host> = OnceLock::new();
    pub(super) static VISE_API_PTR: AtomicUsize = AtomicUsize::new(0);
    pub(super) static VISE_TICKS_PTR: AtomicUsize = AtomicUsize::new(0);
    static VISE_SUB: AtomicU64 = AtomicU64::new(0);

    fn parse_json_hex_field(body: &str, key: &str) -> Option<usize> {
        let needle = format!("\"{key}\":\"");
        let start = body.find(&needle)? + needle.len();
        let rest = &body[start..];
        let end = rest.find('"')?;
        let val = rest[..end].trim();
        let hex = val.strip_prefix("0x").or_else(|| val.strip_prefix("0X"))?;
        usize::from_str_radix(hex, 16).ok()
    }

    unsafe extern "C" fn on_vise_gameui_event(_user: usize, _name: Utf8, payload: Utf8) {
        let _ = std::panic::catch_unwind(|| {
            // SAFETY: host event callback payload is valid UTF-8 for the call duration.
            let Some(body) = (unsafe { payload.text(1024) }) else { return };
            if let Some(api) = parse_json_hex_field(body, "api") {
                let ticks = parse_json_hex_field(body, "ticks").unwrap_or(0);
                VISE_TICKS_PTR.store(ticks, Ordering::Release);
                VISE_API_PTR.store(api, Ordering::Release);
                if let Some(h) = get() {
                    h.log(LogLevel::Info, &format!("phone grid: bound native VISE GameUI bridge ({api:#x})"));
                }
            }
        });
    }

    pub(super) fn vise_present() -> bool {
        if VISE_API_PTR.load(Ordering::Acquire) != 0 {
            return true;
        }
        let Some(h) = get() else { return false };
        let Some(mods_root) = Path::new(h.mod_dir()).parent() else { return false };
        let vise_dir = mods_root.join("vise");
        if !vise_dir.join("libvise.so").is_file() {
            return false;
        }
        if let Ok(state) = std::fs::read_to_string(mods_root.join(".pengvin/state.toml")) {
            for line in state.lines() {
                let trimmed = line.split('#').next().unwrap_or("").trim();
                if let Some((k, v)) = trimmed.split_once('=')
                    && k.trim() == "vise"
                {
                    return v.trim() == "true";
                }
            }
        }
        if let Ok(manifest) = std::fs::read_to_string(vise_dir.join("mod.toml")) {
            for line in manifest.lines() {
                let trimmed = line.split('#').next().unwrap_or("").trim();
                if let Some((k, v)) = trimmed.split_once('=')
                    && k.trim() == "enabled"
                {
                    return v.trim() != "false";
                }
            }
        }
        true
    }

    pub fn set(host: Host) {
        let _ = HOST.set(host);
        if let Some(sub) = host.subscribe("vise.gameui.ready", on_vise_gameui_event) {
            VISE_SUB.store(sub, Ordering::Release);
        }
        let _ = host.emit("vise.gameui.query", "{}", EVENT_EXCLUDE_SELF);
    }

    /// None in the tests, which run without one.
    pub fn get() -> Option<Host> {
        HOST.get().copied()
    }

    /// What [`write`] changed: the address, the bytes before and after.
    type Change = (usize, Vec<u8>, Vec<u8>);
    static WRITTEN: Mutex<Vec<Change>> = Mutex::new(Vec::new());

    fn live(at: usize, old: &[u8], new: &[u8]) -> bool {
        // SAFETY: the host writes only where `old` is found.
        get().is_some_and(|h| unsafe { h.patch_live(at, old, new) })
    }

    /// Replaces `old` at `at` with `new` (the same length) until [`restore`].
    pub fn write(at: usize, old: &[u8], new: &[u8]) -> bool {
        if !live(at, old, new) {
            return false;
        }
        WRITTEN.lock().unwrap_or_else(|e| e.into_inner()).push((at, old.to_vec(), new.to_vec()));
        true
    }

    /// Puts back what [`write`] changed, last first (the host takes its own
    /// detours back). Bytes someone else changed since are left.
    pub fn restore() {
        let sub = VISE_SUB.swap(0, Ordering::AcqRel);
        if sub != 0
            && let Some(h) = get()
        {
            h.unsubscribe(sub);
        }
        VISE_API_PTR.store(0, Ordering::Release);
        VISE_TICKS_PTR.store(0, Ordering::Release);
        while let Some((at, old, new)) = { WRITTEN.lock().unwrap_or_else(|e| e.into_inner()).pop() } {
            if !live(at, &new, &old)
                && let Some(h) = get()
            {
                h.log(LogLevel::Warn, &format!("the {} bytes at {at:#x} were changed by others and stay", old.len()));
            }
        }
    }
}

/// The few Windows calls the mod's files make, under their own names.
#[allow(non_snake_case)]
pub mod win {
    use std::ffi::{c_char, c_ulong, c_void};
    use std::sync::OnceLock;

    #[repr(C)]
    struct IoVec {
        base: *mut c_void,
        len: usize,
    }

    unsafe extern "C" {
        fn getpid() -> i32;
        fn process_vm_readv(pid: i32, local: *const IoVec, locals: c_ulong, remote: *const IoVec, remotes: c_ulong, flags: c_ulong) -> isize;
    }

    pub fn GetCurrentProcess() -> isize {
        -1
    }

    /// Reads this process's memory: 1 when all `len` bytes were read. An
    /// unreadable page fails the call, it does not fault. The host reads it:
    /// much of the title's heap is mapped by the graphics driver, which
    /// `process_vm_readv` refuses (that one is for the tests, without a host).
    ///
    /// # Safety
    /// `to` takes `len` bytes; `read` takes the count.
    pub unsafe fn ReadProcessMemory(_process: isize, at: usize, to: *mut u8, len: usize, read: *mut usize) -> i32 {
        // SAFETY: by contract.
        let into = unsafe { std::slice::from_raw_parts_mut(to, len) };
        if let Some(ok) = super::host::get().map(|h| h.read(at, into)) {
            // SAFETY: by contract.
            unsafe { read.write(if ok { len } else { 0 }) };
            return i32::from(ok);
        }
        static PID: OnceLock<i32> = OnceLock::new();
        // SAFETY: no arguments.
        let pid = *PID.get_or_init(|| unsafe { getpid() });
        let (local, remote) = (IoVec { base: to.cast(), len }, IoVec { base: at as *mut c_void, len });
        // SAFETY: one range each; the kernel checks the remote one.
        let got = unsafe { process_vm_readv(pid, &local, 1, &remote, 1, 0) }.max(0) as usize;
        // SAFETY: by contract.
        unsafe { read.write(got) };
        i32::from(got == len)
    }

    /// Whether the `len` bytes at `at` can be read.
    pub fn readable(at: usize, len: usize) -> bool {
        if at < 0x1_0000 || at >> 47 != 0 {
            return false;
        }
        let mut page = [0u8; 4096];
        let (mut from, end) = (at, at.saturating_add(len));
        while from < end {
            let n = (end - from).min(page.len());
            let mut got = 0;
            // SAFETY: at most the buffer's length.
            if unsafe { ReadProcessMemory(-1, from, page.as_mut_ptr(), n, &mut got) } == 0 {
                return false;
            }
            from += n;
        }
        true
    }

    /// Whether the calling thread is one of the title's own.
    pub fn title_thread() -> bool {
        super::host::get().is_some_and(|h| h.title_tls_block() != 0)
    }

    // memscan.rs, a test tool: no regions, no writes.

    /// # Safety
    /// None needed: it answers nothing.
    pub unsafe fn WriteProcessMemory(_process: isize, _at: usize, _from: *const u8, _len: usize, _written: *mut usize) -> i32 {
        0
    }

    /// # Safety
    /// None needed: it answers nothing.
    pub unsafe fn VirtualQuery<T>(_at: usize, _info: *mut T, _len: usize) -> usize {
        0
    }

    /// # Safety
    /// None needed: the caller's zeros stay.
    pub unsafe fn GetCurrentThreadStackLimits(_low: *mut usize, _high: *mut usize) {}

    // Native Linux VISE bridge (published over PengVIn's cross-mod event bus).

    const VISE_HANDLE: usize = 1;

    #[repr(C)]
    struct ViseCoreStatus {
        size: u32,
        state: i32,
        loaded_plugins: u32,
        failed_plugins: u32,
        image: u64,
        ticks: u64,
        watch: u32,
        reserved: u32,
    }

    unsafe extern "C" fn pengvin_vise_get_status(out: *mut ViseCoreStatus) -> i32 {
        use std::sync::atomic::{AtomicU64, Ordering};
        if out.is_null() {
            return 0;
        }
        let api = super::host::VISE_API_PTR.load(Ordering::Acquire);
        if api == 0 {
            return 0;
        }
        let ticks_ptr = super::host::VISE_TICKS_PTR.load(Ordering::Acquire);
        let ticks = if ticks_ptr != 0 {
            // SAFETY: VISE keeps its static atomic tick counter live while loaded.
            unsafe { (*(ticks_ptr as *const AtomicU64)).load(Ordering::Acquire) }
        } else {
            1
        };
        // SAFETY: caller passed a writable ViseCoreStatus with `size` initialized.
        unsafe {
            let cap = (*out).size as usize;
            if cap < 32 {
                return 0;
            }
            (*out).size = size_of::<ViseCoreStatus>().min(cap) as u32;
            (*out).state = 2;
            (*out).ticks = ticks;
        }
        1
    }

    unsafe extern "C" fn pengvin_vise_get_gameui_api(out: *mut u8, out_size: u32) -> i32 {
        use std::sync::atomic::Ordering;
        if out.is_null() || out_size < 4 {
            return 0;
        }
        let api = super::host::VISE_API_PTR.load(Ordering::Acquire);
        if api == 0 {
            return 0;
        }
        // SAFETY: VISE's published `vise_gameui_api_v1` begins with its u32 `size`.
        unsafe {
            let src_size = *(api as *const u32);
            let n = (out_size as usize).min(src_size as usize);
            if n < 4 {
                return 0;
            }
            std::ptr::copy_nonoverlapping(api as *const u8, out, n);
        }
        1
    }

    fn is_vise_wstr(name: *const u16) -> bool {
        if name.is_null() {
            return false;
        }
        let mut s = String::new();
        for i in 0..64 {
            // SAFETY: NUL-terminated UTF-16 module name from caller.
            let c = unsafe { *name.add(i) };
            if c == 0 {
                break;
            }
            if let Some(ch) = char::from_u32(u32::from(c)) {
                s.push(ch);
            }
        }
        s.eq_ignore_ascii_case("vise_core.dll") || s.eq_ignore_ascii_case("libvise.so")
    }

    fn is_vise_cstr(name: *const c_char) -> bool {
        if name.is_null() {
            return false;
        }
        // SAFETY: NUL-terminated ASCII module name from caller.
        let Ok(s) = (unsafe { std::ffi::CStr::from_ptr(name) }).to_str() else { return false };
        s.eq_ignore_ascii_case("vise_core.dll") || s.eq_ignore_ascii_case("libvise.so")
    }

    /// # Safety
    /// `name` is null or a NUL-terminated UTF-16 string.
    pub unsafe fn GetModuleHandleW(name: *const u16) -> *mut c_void {
        if is_vise_wstr(name) && super::host::vise_present() {
            VISE_HANDLE as *mut c_void
        } else {
            std::ptr::null_mut()
        }
    }

    /// # Safety
    /// `name` is a NUL-terminated ASCII string and `out` is writable.
    pub unsafe fn GetModuleHandleExA(_flags: u32, name: *const c_char, out: *mut usize) -> i32 {
        use std::sync::atomic::Ordering;
        if is_vise_cstr(name) && super::host::VISE_API_PTR.load(Ordering::Acquire) != 0 {
            if !out.is_null() {
                // SAFETY: caller provided writable `out`.
                unsafe { out.write(VISE_HANDLE) };
            }
            1
        } else {
            0
        }
    }

    /// # Safety
    /// `name` is a NUL-terminated ASCII export name.
    pub unsafe fn GetProcAddress(module: usize, name: *const c_char) -> *const c_void {
        if module != VISE_HANDLE || name.is_null() {
            return std::ptr::null();
        }
        // SAFETY: NUL-terminated ASCII string from caller.
        let Ok(s) = (unsafe { std::ffi::CStr::from_ptr(name) }).to_str() else {
            return std::ptr::null();
        };
        match s {
            "vise_core_get_gameui_api" => pengvin_vise_get_gameui_api as *const () as *const c_void,
            "vise_core_get_status" => pengvin_vise_get_status as *const () as *const c_void,
            _ => std::ptr::null(),
        }
    }

    /// # Safety
    /// Balances `GetModuleHandleExA` on our sentinel handle.
    pub unsafe fn FreeLibrary(module: usize) -> i32 {
        i32::from(module == VISE_HANDLE)
    }
}

/// Detours the `len` first bytes at `target`; `original` gets the trampoline
/// before a call can reach `hook`.
///
/// # Safety
/// `len` readable bytes of whole instructions; `hook` takes their place.
pub(crate) unsafe fn detour(target: usize, len: usize, hook: usize, original: &AtomicUsize) -> Result<(), DetourError> {
    // SAFETY: by contract.
    let first = unsafe { std::slice::from_raw_parts(target as *const u8, len) }.to_vec();
    // SAFETY: by contract.
    let placed = host::get().is_some_and(|h| unsafe { h.detour(target, &first, hook, original) });
    if placed { Ok(()) } else { Err(DetourError::Refused(target)) }
}

/// Stages a chainable pre-boot entry observer at `target` (allowing other mods such as
/// Garage Lens to chain onto the same native handler without colliding on runtime detours).
///
/// # Safety
/// `expected` matches whole relocatable instructions at `target`.
pub unsafe fn stage_entry(
    target: usize,
    expected: &[u8],
    before: Option<crate::pengvin::HookCallback>,
    after: Option<crate::pengvin::HookCallback>,
) -> Result<(), DetourError> {
    let placed = host::get().is_some_and(|h| unsafe {
        h.stage_entry(target, expected, before, after)
    });
    if placed { Ok(()) } else { Err(DetourError::Refused(target)) }
}

/// The game's script call sent through `stub` (shoprooms.rs).
///
/// # Safety
/// As on Windows: the site was checked and the stub has its ABI.
pub unsafe fn call_stub(target: usize, old: &[u8], stub: &[u8]) -> Result<(), DetourError> {
    if target == 0 || old != [0xc5, 0xf8, 0x77, 0x41, 0xff, 0xd7] || stub.is_empty() {
        return Err(DetourError::OtherCode(target));
    }
    // SAFETY: by contract the code is valid.
    let adapter = host::get().and_then(|h| unsafe { h.near_stub(stub) }).ok_or(DetourError::NoRoom(target))?;
    let distance = i32::try_from(adapter as i64 - (target as i64 + 5)).map_err(|_| DetourError::NoRoom(target))?;
    let mut call = [0x90; 6];
    call[0] = 0xe8;
    call[1..5].copy_from_slice(&distance.to_le_bytes());
    // SAFETY: by contract.
    unsafe { patch(target, old, &call) }
}

/// Replaces `old` at `target` with `new` (the same length or shorter).
///
/// # Safety
/// `target` is code of the mapped title and `new` is valid there.
pub unsafe fn patch(target: usize, old: &[u8], new: &[u8]) -> Result<(), DetourError> {
    if new.len() > old.len() {
        return Err(DetourError::Mismatch(target));
    }
    let mut whole = old.to_vec();
    whole[..new.len()].copy_from_slice(new);
    if host::write(target, old, &whole) { Ok(()) } else { Err(DetourError::Mismatch(target)) }
}
