//! The shop's icon, name and pages on the phone's own screen on Linux:
//! PengVIn lays them over the screen's texture where the title is done with
//! it, as phonescreen.rs does through D3D12 on Windows.

use std::sync::Mutex;

use larp_gpu::phonescreen::{self as app, Frame};
use larp_loader::host;

/// The phone's screen (phonescreen.rs).
const WIDTH: u32 = 512;
const HEIGHT: u32 = 1024;
/// What the icon's picture has around the icon and the name.
const AROUND: [u8; 4] = [0x0b, 0x0c, 0x0f, 255];

struct Shown {
    number: u64,
    /// The host's count of the times it put a picture on the screen.
    laid: u64,
}

static SHOWN: Mutex<Option<Shown>> = Mutex::new(None);

/// Gives the host what the phone shows now. False: the host cannot put it
/// there.
pub fn update() -> bool {
    let Some(host) = host::get() else { return false };
    let mut shown = SHOWN.lock().unwrap_or_else(|e| e.into_inner());
    let Some(frame) = app::current() else {
        if shown.take().is_some() {
            host.clear_layer(WIDTH, HEIGHT);
        }
        return true;
    };
    if shown.as_ref().is_none_or(|s| s.number != frame.number) {
        if !host.set_layer(WIDTH, HEIGHT, frame.rgba.as_flattened(), &parts(&frame)) {
            return false;
        }
        let laid = shown.as_ref().map_or(0, |s| s.laid);
        *shown = Some(Shown { number: frame.number, laid });
    }
    let laid = host.laid(WIDTH, HEIGHT);
    if let Some(s) = shown.as_mut().filter(|s| s.laid != laid) {
        if s.laid == 0 {
            tracing::info!("phone screen: the shop is on the phone's own screen");
        }
        s.laid = laid;
        app::copied(frame.number);
    }
    true
}

/// The parts of the screen the frame covers. Around the icon and its name
/// the phone's wallpaper stays.
fn parts(frame: &Frame) -> Vec<[u32; 4]> {
    if !frame.icon {
        return frame.regions.clone();
    }
    let mut parts = Vec::new();
    for &[left, top, right, bottom] in &frame.regions {
        for y in top..bottom {
            let row = &frame.rgba[(y * WIDTH + left) as usize..(y * WIDTH + right) as usize];
            let Some(first) = row.iter().position(|&p| p != AROUND) else { continue };
            let last = row.iter().rposition(|&p| p != AROUND).unwrap_or(first);
            parts.push([left + first as u32, y, left + last as u32 + 1, y + 1]);
        }
    }
    parts
}

#[test]
fn the_name_is_laid_without_the_strip_around_it() {
    let page = app::Page { home_icon: true, home_slot: Some(12), home_selected: true, game_ring: true, no_badge: true, ..Default::default() };
    let frame = Frame { number: 1, icon: true, regions: app::region(&page, WIDTH, HEIGHT), rgba: app::draw(&page, WIDTH, HEIGHT) };
    let parts = parts(&frame);
    // The icon in the grid's fourth row, then the name under the grid.
    let (icon, name): (Vec<[u32; 4]>, Vec<_>) = parts.iter().partition(|p| p[1] < 800);
    assert!((75..=80).contains(&icon.len()), "{}", icon.len());
    assert!(icon.iter().all(|p| p[0] >= 58 && p[2] <= 142));
    assert!((36..=40).contains(&name.len()), "{}", name.len());
    assert!(name.iter().all(|p| p[0] > 80 && p[2] < 432));
}
