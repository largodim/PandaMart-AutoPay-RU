//! When the world began, for the shop's prompts and the tests' `w<s>` times.
//! larp takes the first presented frame of 1000 draws or more; the DLL sees
//! no draws, so it takes the moment the player's character has a place and
//! the game clock has run for two seconds (four checks, 500 ms apart).

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::Instant;

use crate::modaddr::Addr;

const GET_ENTITY_COORDS: Addr = Addr(0x3c0_9d00);
const VI_GET_CLOCK_EPOCH_SECONDS: Addr = Addr(0x3cd_3220);

static NEXT_MS: AtomicU64 = AtomicU64::new(0);
static STEADY: AtomicU32 = AtomicU32::new(0);
static CLOCK: AtomicU64 = AtomicU64::new(0);

/// On the shop's hook (a script thread, inside a native call).
pub fn tick(image: usize, original: usize) {
    #[cfg(windows)]
    crate::tequila_input::isolate_grid(image);
    if larp_gpu::frametimes::world_began_at().is_some() {
        return;
    }
    static STARTED: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    let now = STARTED.get_or_init(Instant::now).elapsed().as_millis() as u64;
    if now < NEXT_MS.load(Ordering::Relaxed) {
        return;
    }
    NEXT_MS.store(now + 500, Ordering::Relaxed);
    // SAFETY: on the script thread inside a native call, as the shop's calls.
    let me = unsafe { crate::shop::call(original, &[]) };
    if me[0] == 0 {
        STEADY.store(0, Ordering::Relaxed);
        return;
    }
    // SAFETY: as above.
    let (pos, clock) = unsafe { (crate::shop::call(image + GET_ENTITY_COORDS, &[me[0], me[1], 1]), crate::shop::call(image + VI_GET_CLOCK_EPOCH_SECONDS, &[])[0]) };
    let placed = pos[0] != 0 || pos[1] != 0;
    let ran = clock > CLOCK.swap(clock, Ordering::Relaxed);
    if placed && ran {
        if STEADY.fetch_add(1, Ordering::Relaxed) + 1 >= 4 {
            larp_gpu::frametimes::set_world_began();
            tracing::info!("world: began ({} s after the shop's first tick)", now / 1000);
        }
    } else {
        STEADY.store(0, Ordering::Relaxed);
    }
}
