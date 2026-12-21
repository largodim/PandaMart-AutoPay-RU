//! The mods-folder DLL's host side (apps\phonemod), standing in for the
//! parts of larp-hle the mod's shared files call: `settings::shop` is
//! larp-hle's own file, compiled here as it is; `settings::menu` is the
//! shop page drawn in a window of the DLL's own; `modules::xgamesave` sees
//! the title's save calls through the runtime object the title asks for;
//! `input` reads and filters the pad through the title's own GameInput.
//! On Linux `overlay` and `input` work through PengVIn's mod host.

pub mod input;
pub mod modules;
pub mod overlay;
#[cfg(target_os = "linux")]
mod phonelayer;
#[cfg(windows)]
pub mod phonescreen;
pub mod runtime;
pub mod settings;
pub mod title;
