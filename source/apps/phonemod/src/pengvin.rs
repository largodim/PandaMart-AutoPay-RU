//! The Linux library: a native mod of PengVIn. Its host loads the `.so`
//! before the title starts, with the image mapped and its imports bound, so
//! there is nothing to wait for: the entry finds the addresses and places
//! the hooks, and the mod then runs inside the title's own calls as it does
//! on Windows. The host's callbacks give it the pad, the keys and an overlay
//! to draw the shop's page on.

use std::path::Path;

use larp_loader::host;
use larp_loader::pengvin::{Host, LogLevel, Mod, Overlay, Pad};

struct PandaMart;

/// Puts the title's code back, also when the start fails half way.
struct Undo;

impl Drop for Undo {
    fn drop(&mut self) {
        host::restore();
    }
}

impl Mod for PandaMart {
    fn start(h: Host) -> Result<(), String> {
        let undo = Undo;
        let _ = tracing_subscriber::fmt().with_writer(HostLog).with_ansi(false).with_level(false).without_time().try_init();
        if !crate::front::start(Path::new(h.mod_dir()), Path::new(h.data_dir()), h.title_base()) {
            h.toast("PandaMart did not start. Its log says why.", 8_000);
            return Err("PandaMart is off".to_owned());
        }
        std::mem::forget(undo);
        Ok(())
    }

    fn tick() {
        crate::shopphonepage::host_tick();
    }

    fn overlay(surface: &Overlay) {
        larp_hle::overlay::draw(surface);
    }

    fn key(vk: u8, down: bool, repeats: u16) -> bool {
        larp_hle::input::key(vk, down, repeats)
    }

    fn pad(slot: u32, connected: bool, pad: &mut Pad) {
        larp_hle::input::pad(slot, connected, pad);
    }

    fn stop() {
        drop(Undo);
    }
}

larp_loader::pengvin_mod!(PandaMart);

/// The log's lines, for the host's log of this mod.
struct Lines(tracing::Level);

impl std::io::Write for Lines {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let level = match self.0 {
            tracing::Level::ERROR => LogLevel::Error,
            tracing::Level::WARN => LogLevel::Warn,
            tracing::Level::INFO => LogLevel::Info,
            _ => LogLevel::Debug,
        };
        if let Some(h) = host::get() {
            h.log(level, String::from_utf8_lossy(bytes).trim_end());
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

struct HostLog;

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for HostLog {
    type Writer = Lines;

    fn make_writer(&'a self) -> Lines {
        Lines(tracing::Level::INFO)
    }

    fn make_writer_for(&'a self, meta: &tracing::Metadata<'_>) -> Lines {
        Lines(*meta.level())
    }
}
