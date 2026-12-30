//! Fallback for Native Tequila when GameInput is unavailable.
use larp_hle::settings::{menu, shop};
use std::time::{Duration, Instant};
use windows_sys::Win32::UI::{
    Input::{KeyboardAndMouse::GetAsyncKeyState, XboxController::*},
    WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId},
};

pub fn native(path: Option<&std::path::Path>, story_api: bool) -> bool {
    if story_api {
        return true;
    }
    let Some(path) = path else { return false };
    path.file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case("tequila.exe"))
        && path
            .parent()
            .and_then(|p| p.file_name())
            .is_some_and(|n| n.eq_ignore_ascii_case("native"))
}

fn keyboard(down: impl Fn(i32) -> bool) -> u32 {
    use menu::*;
    [
        (0x26, UP),
        (0x28, DOWN),
        (0x25, LEFT),
        (0x27, RIGHT),
        (0x0d, CONFIRM),
        (0x08, BACK),
        (0x1b, BACK),
        (0x09, PREV_PAGE),
        (0x51, NEXT_PAGE),
        (0x58, EDIT_FURNITURE),
        (0x46, SHOP_KEY),
        (0x20, EDIT_FURNITURE),
        (0x45, RIGHT),
        (0x52, BACK),
        (0x10, CONFIRM),
    ]
    .into_iter()
    .filter(|&(vk, _)| down(vk))
    .fold(0, |a, (_, b)| a | b)
}

fn buttons(bits: u16) -> u32 {
    use menu::*;
    [
        (XINPUT_GAMEPAD_DPAD_UP, UP),
        (XINPUT_GAMEPAD_DPAD_DOWN, DOWN),
        (XINPUT_GAMEPAD_DPAD_LEFT, LEFT),
        (XINPUT_GAMEPAD_DPAD_RIGHT, RIGHT),
        (XINPUT_GAMEPAD_A, CONFIRM),
        (XINPUT_GAMEPAD_B, BACK),
        (XINPUT_GAMEPAD_LEFT_SHOULDER, PREV_PAGE),
        (XINPUT_GAMEPAD_RIGHT_SHOULDER, NEXT_PAGE),
        (XINPUT_GAMEPAD_X, EDIT_FURNITURE),
        (XINPUT_GAMEPAD_Y, SHOP_KEY),
    ]
    .into_iter()
    .filter(|&(mask, _)| bits & mask != 0)
    .fold(0, |a, (_, b)| a | b)
}

fn focused() -> bool {
    let mut pid = 0;
    // SAFETY: valid output pointer, null window leaves pid zero.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut pid) };
    pid == std::process::id()
}

// VISE's ui_kit_game lists these three families in game menu, script pad,
// frontend order. Disable only the underlying grid, one script frame at a time.
const GRID: [[u32; 3]; 6] = [
    [0x911CB09E, 0x0DC15ADD, 0x6319DB71], // up
    [0x4403F97F, 0xB1DA5574, 0x05CA7C52], // down
    [0xAD7FCC5B, 0x1AF81D9E, 0xA65EBAB4], // left
    [0x65F9EC5B, 0x82A9B758, 0xDEB34313], // right
    [0x43DBF61F, 0x37933367, 0xC7B5340A], // accept
    [0x308588E6, 0x22A3B800, 0x156F7119], // back
];

pub fn isolate_grid(image: usize) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static LAST: AtomicU64 = AtomicU64::new(u64::MAX);
    if image == 0 || !crate::shop::isolating_grid() {
        return;
    }
    let now = crate::shop::now_ms();
    if LAST.swap(now, Ordering::Relaxed) == now {
        return;
    }
    let disable = image + crate::modaddr::Addr(0x4bc94f0);
    if disable == 0 {
        return;
    }
    for &action in GRID.iter().flatten() {
        // SAFETY: world tick runs on the script thread. Resolved PAD native
        // takes the input group, action id and disable flag.
        unsafe { crate::shop::call(disable, &[0, u64::from(action), 1]) };
    }
}

pub fn start() {
    crate::shop::enable_grid_isolation();
    std::thread::spawn(|| {
        let start = Instant::now();
        let mut active = false;
        let mut ready = false;
        let mut slot = None;
        let mut scan = start;
        let mut seen = false;
        loop {
            std::thread::sleep(Duration::from_millis(if active { 8 } else { 32 }));
            active = crate::shop::isolating_grid() && focused();
            if !active {
                ready = false;
                seen = false;
                continue;
            }
            // SAFETY: query only the menu's virtual keys while the game has focus.
            let mut held = keyboard(|vk| unsafe { GetAsyncKeyState(vk) < 0 });
            let mut stick = [0.0; 2];
            let now = Instant::now();
            if slot.is_some() || now >= scan {
                let previous = slot.take();
                for i in 0..4 {
                    if previous.is_some_and(|s| s != i) {
                        continue;
                    }
                    if let Some(pad) = crate::xinput::read_pad(i) {
                        slot = Some(i);
                        held |= buttons(pad.wButtons);
                        stick = [pad.sThumbLX, pad.sThumbLY].map(|v| f32::from(v) / 32768.0);
                        break;
                    }
                }
                scan = now + Duration::from_secs(1);
            }
            let any = held != 0 || stick.iter().any(|v| v.abs() > 0.35);
            // Do not carry the grid's launch press or a focus change into a purchase.
            ready |= !any;
            if ready && crate::shop::isolating_grid() {
                if any && !seen {
                    tracing::info!("Tequila Native: phone input detected");
                    seen = true;
                }
                menu::input(held, any, start.elapsed().as_micros() as u64, stick);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_native_tequila() {
        assert!(native(Some("Native/Tequila.exe".as_ref()), false));
        assert!(native(Some("tequila-win64/tequila.exe".as_ref()), true));
        assert!(native(None, true));
        assert!(!native(Some("tequila-win64/tequila.exe".as_ref()), false));
        assert!(!native(Some("native/vodka.exe".as_ref()), false));
        assert!(!native(None, false));
    }

    #[test]
    fn keyboard_and_pad_agree() {
        for (vk, bit, expected) in [
            (0x26, XINPUT_GAMEPAD_DPAD_UP, menu::UP),
            (0x28, XINPUT_GAMEPAD_DPAD_DOWN, menu::DOWN),
            (0x25, XINPUT_GAMEPAD_DPAD_LEFT, menu::LEFT),
            (0x27, XINPUT_GAMEPAD_DPAD_RIGHT, menu::RIGHT),
            (13, XINPUT_GAMEPAD_A, menu::CONFIRM),
            (8, XINPUT_GAMEPAD_B, menu::BACK),
            (9, XINPUT_GAMEPAD_LEFT_SHOULDER, menu::PREV_PAGE),
            (0x51, XINPUT_GAMEPAD_RIGHT_SHOULDER, menu::NEXT_PAGE),
        ] {
            assert_eq!(keyboard(|key| key == vk), expected);
            assert_eq!(buttons(bit), expected);
        }
        assert_eq!(keyboard(|_| false), 0);
        assert_eq!(buttons(XINPUT_GAMEPAD_START), 0);
    }
}
