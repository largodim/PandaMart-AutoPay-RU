//! Finding the title in the process, its import slots, and patching method
//! tables, for a DLL that the loader gives nothing but a place in the
//! process (stock LARP's mods folder: LoadLibraryW before the title is
//! mapped, no export called, no API).

#[cfg(windows)]
use windows_sys::Win32::System::Memory::{PAGE_READWRITE, VirtualProtect, VirtualQuery, MEMORY_BASIC_INFORMATION, MEM_COMMIT};
#[cfg(windows)]
use windows_sys::Win32::System::ProcessStatus::{EnumProcessModules, GetModuleInformation, MODULEINFO};
#[cfg(windows)]
use windows_sys::Win32::System::Threading::GetCurrentProcess;

#[cfg(target_os = "linux")]
pub use larp_loader::win::readable;

/// Reads `len` bytes at `at` if they are committed and readable.
#[cfg(windows)]
pub fn readable(at: usize, len: usize) -> bool {
    if at < 0x1_0000 || at >> 47 != 0 {
        return false;
    }
    let mut info: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: a query of our own address space.
    let n = unsafe { VirtualQuery(at as *const _, &mut info, std::mem::size_of::<MEMORY_BASIC_INFORMATION>()) };
    n != 0 && info.State == MEM_COMMIT && info.Protect & 0x101 == 0 && at + len <= info.BaseAddress as usize + info.RegionSize
}

fn u16_at(at: usize) -> u16 {
    // SAFETY: callers check `readable` first.
    unsafe { (at as *const u16).read_unaligned() }
}

fn u32_at(at: usize) -> u32 {
    // SAFETY: callers check `readable` first.
    unsafe { (at as *const u32).read_unaligned() }
}

/// Whether the image at `base` is an Xbox title of at least 64 MB: a PE32+
/// with a section named `.xbld` (the console's build record). Not tied to
/// one build: the time stamp is not looked at.
pub fn is_title(base: usize) -> bool {
    if !readable(base, 0x400) || u16_at(base) != 0x5a4d {
        return false;
    }
    let pe = base + u32_at(base + 0x3c) as usize;
    if !readable(pe, 0x108) || u32_at(pe) != 0x4550 || u16_at(pe + 24) != 0x20b {
        return false;
    }
    let count = u16_at(pe + 6) as usize;
    let opt_size = u16_at(pe + 20) as usize;
    let size = u32_at(pe + 24 + 56) as usize;
    let table = pe + 24 + opt_size;
    if size < 64 << 20 || !readable(table, count * 40) {
        return false;
    }
    // SAFETY: checked readable.
    (0..count).any(|i| unsafe { std::slice::from_raw_parts((table + i * 40) as *const u8, 8) }.starts_with(b".xbld"))
}

/// The title's base: a loaded module that is a title (larp loads its prepared
/// copy as a DLL), else any image-shaped allocation that is one.
#[cfg(windows)]
pub fn find() -> Option<usize> {
    let mut modules = vec![std::ptr::null_mut(); 1024];
    let mut needed = 0u32;
    // SAFETY: our own process; the buffer is ours.
    let ok = unsafe { EnumProcessModules(GetCurrentProcess(), modules.as_mut_ptr(), (modules.len() * 8) as u32, &mut needed) } != 0;
    if ok {
        for &m in modules.iter().take(needed as usize / 8) {
            let mut info: MODULEINFO = unsafe { std::mem::zeroed() };
            // SAFETY: a module handle of our process.
            if unsafe { GetModuleInformation(GetCurrentProcess(), m, &mut info, std::mem::size_of::<MODULEINFO>() as u32) } != 0
                && is_title(info.lpBaseOfDll as usize)
            {
                return Some(info.lpBaseOfDll as usize);
            }
        }
    }
    // A loader that maps the title by hand: walk the allocations.
    let mut at = 0x1_0000usize;
    while at < 0x7fff_ffff_0000 {
        let mut info: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: a query of our own address space.
        if unsafe { VirtualQuery(at as *const _, &mut info, std::mem::size_of::<MEMORY_BASIC_INFORMATION>()) } == 0 {
            break;
        }
        let base = info.BaseAddress as usize;
        if base == info.AllocationBase as usize && info.State == MEM_COMMIT && is_title(base) {
            return Some(base);
        }
        at = base + info.RegionSize.max(0x1000);
    }
    None
}

/// The import slot of `dll!function` in the title at `base`. larp's prepared
/// copy points its import directory at the descriptors' terminator (crates\
/// larp-loader prepare.rs), so the descriptors are found walking back from
/// there as well as forward.
pub fn import_slot(base: usize, dll: &str, function: &str) -> Option<usize> {
    import_slot_or(base, dll, function, None)
}

/// As `import_slot`, also matching an import by `ordinal` (the title imports
/// GameInput.dll's GameInputCreate as ordinal 1, run 401).
pub fn import_slot_or(base: usize, dll: &str, function: &str, ordinal: Option<u16>) -> Option<usize> {
    let pe = base + u32_at(base + 0x3c) as usize;
    let dir = base + u32_at(pe + 24 + 112 + 8) as usize;
    let valid = |d: usize| -> Option<(String, usize, usize)> {
        if !readable(d, 20) {
            return None;
        }
        let (ilt, name, iat) = (u32_at(d) as usize, u32_at(d + 12) as usize, u32_at(d + 16) as usize);
        if name == 0 || iat == 0 || !readable(base + name, 1) {
            return None;
        }
        // SAFETY: a NUL-terminated name inside the image (checked readable at its start).
        let n = unsafe { std::ffi::CStr::from_ptr((base + name) as *const std::ffi::c_char) }.to_string_lossy().to_lowercase();
        n.ends_with(".dll").then_some((n, if ilt != 0 { ilt } else { iat }, iat))
    };
    let mut descriptors = Vec::new();
    let mut d = dir;
    while let Some(v) = valid(d) {
        descriptors.push(v);
        d += 20;
    }
    let mut d = dir.wrapping_sub(20);
    while let Some(v) = valid(d) {
        descriptors.push(v);
        d = d.wrapping_sub(20);
    }
    let (_, names, iat) = descriptors.into_iter().find(|(n, _, _)| n.eq_ignore_ascii_case(dll))?;
    for k in 0..4096usize {
        let entry_at = base + names + k * 8;
        if !readable(entry_at, 8) {
            return None;
        }
        // SAFETY: checked readable.
        let e = unsafe { (entry_at as *const u64).read_unaligned() };
        if e == 0 {
            return None;
        }
        if e >> 63 == 1 && ordinal == Some(e as u16) {
            return Some(base + iat + k * 8);
        }
        if e >> 63 == 0 && readable(base + (e as usize & 0x7fff_ffff) + 2, 1) {
            // SAFETY: the hint/name entry's name.
            let name = unsafe { std::ffi::CStr::from_ptr((base + (e as usize & 0x7fff_ffff) + 2) as *const std::ffi::c_char) };
            if name.to_bytes() == function.as_bytes() {
                return Some(base + iat + k * 8);
            }
        }
    }
    None
}

/// The value in an import slot once the loader has bound it, waiting up to
/// `secs`. Unbound, a slot holds the file's value: the RVA of the import's
/// name (or an ordinal with the top bit set). Bound, it holds an address
/// outside the title's image, above the image's size.
pub fn bound(base: usize, slot: usize, secs: u64) -> Option<usize> {
    let size = u32_at(base + u32_at(base + 0x3c) as usize + 24 + 56) as usize;
    let until = std::time::Instant::now() + std::time::Duration::from_secs(secs);
    loop {
        // SAFETY: the slot is inside the title's image.
        let v = unsafe { (slot as *const usize).read_volatile() };
        if v > size && v >> 63 == 0 && !(base..base + size).contains(&v) && readable(v, 1) {
            return Some(v);
        }
        if std::time::Instant::now() > until {
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

/// Puts `to` in the method table slot at `slot`; the old value.
///
/// # Safety
/// `slot` is a method table entry whose callers take `to`'s signature.
#[cfg(windows)]
pub unsafe fn swap_slot(slot: usize, to: usize) -> Option<usize> {
    if !readable(slot, 8) {
        return None;
    }
    let mut old = 0u32;
    // SAFETY: the table's page, made writable for the store only.
    unsafe {
        if VirtualProtect(slot as *const _, 8, PAGE_READWRITE, &mut old) == 0 {
            return None;
        }
        let was = std::sync::atomic::AtomicUsize::from_ptr(slot as *mut usize).swap(to, std::sync::atomic::Ordering::AcqRel);
        VirtualProtect(slot as *const _, 8, old, &mut old);
        Some(was)
    }
}

/// As on Windows; the host writes it, and it is put back when the mod stops.
///
/// # Safety
/// `slot` is a method table entry whose callers take `to`'s signature.
#[cfg(target_os = "linux")]
pub unsafe fn swap_slot(slot: usize, to: usize) -> Option<usize> {
    if !readable(slot, 8) {
        return None;
    }
    // SAFETY: checked readable.
    let was = unsafe { (slot as *const usize).read_volatile() };
    larp_loader::host::write(slot, &was.to_le_bytes(), &to.to_le_bytes()).then_some(was)
}
