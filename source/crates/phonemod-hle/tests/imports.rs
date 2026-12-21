//! The title's import slots, found as the DLL finds them, on the exe laid out
//! in memory (read only; skipped without the exe): with its own import
//! directory, and with the directory moved to the descriptors' terminator as
//! larp's prepared copy has it.

fn image() -> Option<Vec<u8>> {
    let path = std::env::var("MODSIG_EXE").unwrap_or_else(|_| r"E:\crash\game\game_scarlett_master.exe".into());
    let file = std::fs::read(path).ok()?;
    Some(modsig::Image::from_file(&file).ok()?.bytes().to_vec())
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

#[test]
fn slots_by_name_and_by_ordinal_in_both_layouts() {
    let Some(mut mem) = image() else { return };
    let pe = u32_at(&mem, 0x3c) as usize;
    let dir_at = pe + 24 + 112 + 8;
    for prepared in [false, true] {
        if prepared {
            // As larp-loader prepare.rs: the directory points at the terminator.
            let rva = u32_at(&mem, dir_at) as usize;
            let mut n = 0;
            while u32_at(&mem, rva + n * 20 + 12) != 0 {
                n += 1;
            }
            let end = (rva + n * 20) as u32;
            mem[dir_at..dir_at + 4].copy_from_slice(&end.to_le_bytes());
        }
        let base = mem.as_ptr() as usize;
        let load = phonemod_hle::title::import_slot(base, "api-ms-win-core-libraryloader-l1-2-0.dll", "LoadLibraryExA");
        let proc = phonemod_hle::title::import_slot(base, "api-ms-win-core-libraryloader-l1-2-0.dll", "GetProcAddress");
        let input = phonemod_hle::title::import_slot_or(base, "gameinput.dll", "GameInputCreate", Some(1));
        // Slots measured on build 1794606036 (PATCH.md 1.6: LoadLibraryExW 0x6793540).
        assert_eq!(load.map(|s| s - base), Some(0x679_3538), "prepared {prepared}");
        assert_eq!(proc.map(|s| s - base), Some(0x679_3530), "prepared {prepared}");
        assert_eq!(input.map(|s| s - base), Some(0x679_3f10), "prepared {prepared}");
        assert!(phonemod_hle::title::import_slot(base, "gameinput.dll", "GameInputCreate").is_none(), "by name only: run 401");
    }
}
