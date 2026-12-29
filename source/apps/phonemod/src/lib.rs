//! The phone mod as a DLL for a loader's mods folder. Stock LARP loads every
//! `.asi` and `.dll` in its `mods` folders with `LoadLibraryW` before it maps
//! the title, and gives a mod nothing else (phone-mod\PATCH.md 1.3). This DLL
//! starts a thread, waits for the title, finds every address the mod uses in
//! whatever exe the user has (crates\modsig), and runs the mod's own files,
//! the same files larp compiles in (apps\larp\src), with `larp_hle`,
//! `larp_loader` and `larp_gpu` given by the DLL's stand-ins.
//!
//! On Linux the same crate is a native mod of PengVIn (pengvin.rs).

// The mod's files carry test switches and probes a player build never uses.
#![allow(dead_code, unused_imports, clippy::all)]

#[path = "../../larp/src/business.rs"]
mod business;
#[path = "../../larp/src/modaddr.rs"]
mod modaddr;
#[path = "../../larp/src/modsave.rs"]
mod modsave;
#[path = "../../larp/src/shoplayout.rs"]
mod shoplayout;
#[path = "../../larp/src/shop.rs"]
mod shop;
#[path = "../../larp/src/shopbag.rs"]
mod shopbag;
#[path = "../../larp/src/shopclock.rs"]
mod shopclock;
#[path = "../../larp/src/shopconfig.rs"]
mod shopconfig;
#[path = "../../larp/src/shopempire.rs"]
mod shopempire;
#[path = "../../larp/src/shopentry.rs"]
mod shopentry;
#[path = "../../larp/src/shopgoto.rs"]
mod shopgoto;
#[path = "../../larp/src/shopmap.rs"]
mod shopmap;
#[path = "../../larp/src/shopmoney.rs"]
mod shopmoney;
#[path = "../../larp/src/shopnames.rs"]
mod shopnames;
#[path = "../../larp/src/shopprobe.rs"]
mod shopprobe;
#[path = "../../larp/src/shopprompt.rs"]
mod shopprompt;
#[path = "../../larp/src/shophud.rs"]
mod shophud;
#[path = "../../larp/src/shophudprobe.rs"]
mod shophudprobe;
#[path = "../../larp/src/shopphone.rs"]
mod shopphone;
#[path = "../../larp/src/shopphonepage.rs"]
mod shopphonepage;
#[path = "../../larp/src/shopphotos.rs"]
mod shopphotos;
#[path = "../../larp/src/phonegrid.rs"]
mod phonegrid;
#[path = "../../larp/src/memscan.rs"]
mod memscan;
#[path = "../../larp/src/shoprooms.rs"]
mod shoprooms;
#[cfg(test)]
#[path = "../../larp/src/shopspacing.rs"]
mod shopspacing;
#[path = "../../larp/src/shophome.rs"]
mod shophome;
#[path = "../../larp/src/shoppacks.rs"]
mod shoppacks;
#[path = "../../larp/src/shoppets.rs"]
mod shoppets;
#[path = "../../larp/src/shopisland.rs"]
mod shopisland;
#[path = "../../larp/src/shopstash.rs"]
mod shopstash;
#[path = "../../larp/src/shopvoice.rs"]
mod shopvoice;
#[path = "../../larp/src/shopvalet.rs"]
mod shopvalet;

mod front;
#[cfg(target_os = "linux")]
mod pengvin;
#[cfg(windows)]
mod vicehook;
mod world;
#[cfg(windows)]
mod xinput;
#[cfg(windows)]
mod tequila_input;

#[cfg(windows)]
use std::ffi::c_void;

#[cfg(windows)]
use windows_sys::Win32::Foundation::HINSTANCE;
#[cfg(windows)]
use windows_sys::Win32::System::LibraryLoader::DisableThreadLibraryCalls;
#[cfg(windows)]
use windows_sys::Win32::System::SystemServices::DLL_PROCESS_ATTACH;

#[cfg(windows)]
#[unsafe(no_mangle)]
extern "system" fn DllMain(module: HINSTANCE, reason: u32, _: *mut c_void) -> i32 {
    if reason == DLL_PROCESS_ATTACH {
        // SAFETY: our own module handle.
        unsafe { DisableThreadLibraryCalls(module) };
        front::attach(module as usize);
    }
    1
}
