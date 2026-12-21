//! Private builds can supply the prepared 16:9 catalogue PNGs. The DLL embeds
//! the images so its users never need the build machine's photo directory.
use std::collections::HashSet;
use std::path::PathBuf;
use std::{env, fs};
fn main() {
    println!("cargo:rerun-if-env-changed=PANDAKEA_PHOTOS");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let mut rows = String::from("&[\n");
    if let Some(folder) = env::var_os("PANDAKEA_PHOTOS") {
        let folder = PathBuf::from(folder);
        let mut unique = HashSet::new();
        // IDs append in save order. Refuse gaps and unrelated PNG files
        // instead of silently shifting the remaining catalog by a slot.
        println!("cargo:rerun-if-changed={}", folder.display());
        let count = fs::read_dir(&folder).expect("Pandakea photo directory")
            .map(|e| e.expect("Pandakea directory entry").path())
            .filter(|p| p.extension().is_some_and(|ext| ext == "png"))
            .count();
        assert!((108..=1024).contains(&count), "Unexpected Pandakea photo count {count}");
        for id in 0..count {
            let name = format!("{id:02}.png");
            let file = folder.join(&name);
            println!("cargo:rerun-if-changed={}", file.display());
            let bytes =
                fs::read(&file).unwrap_or_else(|e| panic!("Missing Pandakea photo {name}: {e}"));
            assert!(
                (33..=1024 * 1024).contains(&bytes.len())
                    && bytes.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
                    && bytes[16..20] == 480u32.to_be_bytes()
                    && bytes[20..24] == 270u32.to_be_bytes()
                    && bytes[24] == 8
                    && matches!(bytes[25], 2 | 6)
                    && bytes[28] == 0,
                "Expected a 480 x 270 RGB or RGBA photo for {name}"
            );
            let dest = out.join(&name);
            if fs::read(&dest).as_ref().ok() != Some(&bytes) {
                fs::write(dest, &bytes).unwrap();
            }
            assert!(unique.insert(bytes), "Duplicate photo in slot {id}");
            rows.push_str(&format!("include_bytes!({name:?}).as_slice(),\n"));
        }
    }
    rows.push(']');
    fs::write(out.join("furniture_photos.rs"), rows).unwrap();
}
