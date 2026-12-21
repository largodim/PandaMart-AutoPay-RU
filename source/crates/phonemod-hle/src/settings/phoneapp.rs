//! What the shared `settings::shop` calls of larp-hle's phone app
//! (PandaMart, crates\larp-hle\src\settings\phoneapp.rs). The DLL does not
//! carry that app: its pages are drawn by larp-gpu's phonescreen inside
//! larp's own barrier translation. In the DLL the shop is the page of its
//! own window (`menu.rs`), so the app is never open here.

/// Whether the app is open, its level, and the row the cursor is on.
pub(super) fn state() -> (bool, String, String) {
    (false, String::new(), String::new())
}

pub(crate) fn focused(_slot: u8) {}

pub(crate) fn screen_changed() {}

pub(crate) fn refresh() {}
