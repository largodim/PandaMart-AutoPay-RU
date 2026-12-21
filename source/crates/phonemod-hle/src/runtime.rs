//! What the mod asks of the loader's runtime.

use std::path::PathBuf;

/// The file the module at `base` was loaded from (for the title under larp:
/// its prepared copy in the cache, whose code is the exe's).
#[cfg(windows)]
pub fn image_path(base: usize) -> Option<PathBuf> {
    use windows_sys::Win32::System::LibraryLoader::GetModuleFileNameW;
    let mut buf = vec![0u16; 32_768];
    // SAFETY: `base` is a module handle or the call fails; the buffer is ours.
    let n = unsafe { GetModuleFileNameW(base as _, buf.as_mut_ptr(), buf.len() as u32) } as usize;
    (n > 0 && n < buf.len()).then(|| PathBuf::from(String::from_utf16_lossy(&buf[..n])))
}

/// The file mapped at `base`, when the title's image is one.
#[cfg(target_os = "linux")]
pub fn image_path(base: usize) -> Option<PathBuf> {
    let maps = std::fs::read_to_string("/proc/self/maps").ok()?;
    let line = maps.lines().find(|l| l.split('-').next().is_some_and(|from| usize::from_str_radix(from, 16) == Ok(base)))?;
    line.find('/').map(|at| PathBuf::from(&line[at..]))
}
