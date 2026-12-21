//! Pads and keys from PengVIn's host, on its input thread: every pad poll
//! (also while no pad is connected) and every key the title is to get.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Instant;

use super::{GamepadState, give, note_walk};
use crate::settings::menu::{self, Share};
use crate::settings::shop::furniture;

/// The keys (Windows key codes) that work the shop as the pad's buttons do.
const KEYS: [(u8, u32); 20] = [
    (0x26, menu::UP),
    (0x28, menu::DOWN),
    (0x25, menu::LEFT),
    (0x27, menu::RIGHT),
    (0x0d, menu::CONFIRM),
    (0x20, menu::CONFIRM),
    (0x08, menu::BACK),
    (0x1b, menu::BACK),
    (0x51, menu::PREV_PAGE), // Q
    (0x45, menu::NEXT_PAGE), // E
    (0x59, menu::SHOP_KEY),  // Y
    (0x58, menu::EDIT_FURNITURE), // X
    // Editor controls have no menu action. Track them for key releases.
    (0x57, 0), (0x41, 0), (0x53, 0), (0x44, 0), // WASD
    (0x09, 0), (0x11, 0), (0x43, 0), (0x46, 0), // Tab, Ctrl, C, F
];

/// The slot of the pad in use: the last one something was pressed on.
static SLOT: AtomicU32 = AtomicU32::new(0);
/// The keys down, a bit for each of [`KEYS`].
static DOWN: AtomicU32 = AtomicU32::new(0);
/// The menu has the keys now: the title gets none of [`KEYS`].
static TAKEN: AtomicBool = AtomicBool::new(false);

fn stamp() -> u64 {
    static STARTED: OnceLock<Instant> = OnceLock::new();
    STARTED.get_or_init(Instant::now).elapsed().as_nanos() as u64 + 1
}

fn actions(down: u32) -> u32 {
    KEYS.iter().enumerate().filter(|(i, _)| down & 1 << i != 0).fold(0, |held, (_, (_, action))| held | action)
}

/// `down` without the keys let go unseen: the host keeps a key's release from
/// this mod while another one has the input.
fn held(down: u32, is_down: impl Fn(u8) -> bool) -> u32 {
    KEYS.iter().enumerate().filter(|(i, (vk, _))| down & 1 << i != 0 && is_down(*vk)).fold(0, |held, (i, _)| held | 1 << i)
}

// Only feed virtual buttons to the editor. Once capture ends, the physical
// pad and title receive their normal inputs, even on a timeout.
pub(super) fn editor_input(buttons: u32, stick: [f32; 2]) -> (u32, [f32; 2]) {
    let down = DOWN.load(Ordering::Relaxed);
    if down == 0 || !furniture::capturing() {
        return (buttons, stick);
    }
    edit_keys(buttons, stick, down)
}

fn edit_keys(mut buttons: u32, mut stick: [f32; 2], down: u32) -> (u32, [f32; 2]) {
    let mut movement = [0i8; 2];
    for (i, &(vk, _)) in KEYS.iter().enumerate() {
        if down & (1 << i) == 0 {
            continue;
        }
        match vk {
            0x57 => movement[1] += 1,
            0x41 => movement[0] -= 1,
            0x53 => movement[1] -= 1,
            0x44 => movement[0] += 1,
            0x26 => buttons |= super::UP,
            0x28 => buttons |= super::DOWN,
            0x25 => buttons |= super::LEFT,
            0x27 => buttons |= super::RIGHT,
            0x0d | 0x20 => buttons |= super::A,
            0x08 | 0x1b => buttons |= super::B,
            0x58 => buttons |= super::X,
            0x46 | 0x59 => buttons |= super::Y,
            0x09 => buttons |= super::LEFT_SHOULDER,
            0x51 => buttons |= super::RIGHT_SHOULDER,
            0x11 => buttons |= 0x1000, // LS
            0x43 => buttons |= 0x2000, // RS
            _ => {}
        }
    }
    if movement != [0, 0] {
        stick = movement.map(f32::from);
    }
    (buttons, stick)
}

/// The keys that stand for `buttons` in the title's own phone.
fn title_keys(buttons: u32) -> impl Iterator<Item = u8> {
    [(super::UP, 0x26), (super::DOWN, 0x28), (super::LEFT, 0x25), (super::RIGHT, 0x27), (super::A, 0x0d), (super::B, 0x08)]
        .into_iter()
        .filter(move |(button, _)| buttons & button != 0)
        .map(|(_, vk)| vk)
}

/// Without a pad the menu's own presses for the title (the way to a car in
/// My Vehicles) go to it as keys; `buttons` are the ones it holds now.
fn press(buttons: u32) {
    static PRESSED: AtomicU32 = AtomicU32::new(0);
    let was = PRESSED.swap(buttons, Ordering::Relaxed);
    let Some(host) = larp_loader::host::get().filter(|_| was != buttons) else { return };
    for vk in title_keys(was & !buttons) {
        host.inject_key(vk, false);
    }
    for vk in title_keys(buttons & !was) {
        host.inject_key(vk, true);
    }
}

/// One poll of the pad in `slot`; `state` is what the title will read.
pub fn pad(slot: u32, connected: bool, state: &mut GamepadState) {
    if connected && state.buttons != 0 {
        SLOT.store(slot, Ordering::Relaxed);
    }
    if slot != SLOT.load(Ordering::Relaxed) {
        return;
    }
    if let Some(host) = larp_loader::host::get() {
        let down = DOWN.load(Ordering::Relaxed);
        DOWN.fetch_and(!(down & !held(down, |vk| host.is_key_down(vk))), Ordering::Relaxed);
    }
    // Without a pad the menu still sees the keys, polled as a pad is.
    let mut none = GamepadState::default();
    let share = give(if connected { state } else { &mut none }, stamp(), actions(DOWN.load(Ordering::Relaxed)));
    press(none.buttons);
    TAKEN.store(matches!(share, Share::Nothing | Share::Pad(_)), Ordering::Relaxed);
    if !connected {
        note_walk(None);
    }
}

/// A key went down or up; whether the title does not get it. A key the
/// title saw go down is always let go for it too.
pub fn key(vk: u8, down: bool, repeats: u16) -> bool {
    static SEEN: AtomicU32 = AtomicU32::new(0);
    let Some(bit) = KEYS.iter().position(|(k, _)| *k == vk).map(|i| 1u32 << i) else {
        return down && menu::phone_owns_keys();
    };
    if !down {
        DOWN.fetch_and(!bit, Ordering::Relaxed);
        return SEEN.fetch_and(!bit, Ordering::Relaxed) & bit == 0;
    }
    DOWN.fetch_or(bit, Ordering::Relaxed);
    let taken = TAKEN.load(Ordering::Relaxed) || menu::phone_owns_keys() || furniture::capturing();
    if !taken && repeats <= 1 {
        SEEN.fetch_or(bit, Ordering::Relaxed);
    }
    taken
}

#[test]
fn a_key_is_the_button_it_stands_for() {
    assert_eq!(actions(0), 0);
    assert_eq!(actions(1 | 1 << 4), menu::UP | menu::CONFIRM);
    assert_eq!(actions(1 << 10), menu::SHOP_KEY);
}

#[test]
fn a_key_let_go_unseen_is_no_longer_held() {
    let (up, enter) = (1, 1 << 4);
    assert_eq!(held(up | enter, |vk| vk == 0x0d), enter);
    assert_eq!(held(enter, |_| true), enter);
}

#[test]
fn the_menus_presses_have_a_key_each() {
    let keys: Vec<u8> = title_keys(super::RIGHT | super::A).collect();
    assert_eq!(keys, [0x27, 0x0d]);
    assert_eq!(title_keys(0).count(), 0);
}

#[test]
fn keyboard_tracks_editor_prompts_without_generating_menu_input() {
    let bit = |key| 1u32 << KEYS.iter().position(|&(vk, _)| vk == key).unwrap();
    let movement = bit(0x57) | bit(0x44) | bit(0x09) | bit(0x11);
    assert_eq!(actions(movement), 0);
    assert_eq!(edit_keys(0, [0.0; 2], movement), (super::LEFT_SHOULDER | 0x1000, [1.0, 1.0]));
    assert_eq!(edit_keys(super::A, [0.5, 0.0], bit(0x58)), (super::A | super::X, [0.5, 0.0]));
    assert_eq!(actions(bit(0x58)), menu::EDIT_FURNITURE);
    assert_eq!(title_keys(super::B).collect::<Vec<_>>(), [0x08]);
}
