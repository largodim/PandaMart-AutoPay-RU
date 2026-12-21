//! City airport access goes with the airfield deed on this save.
//! The airport warns first, then starts a separate police incident.
//! Decline the warning while the player is still completely clean.
//! No wanted ceiling, ignore flag, crime record edits or timed grace.
use super::{Addr, CLEAR_WANTED, call};

const DISPATCH: Addr = Addr(0x3e8_4fa0);
const AREA: Addr = Addr(0x4bd_2410);
// The north strip shows this warning about six seconds before
// airport_law_response. Never clear the active response or existing stars.
const WARNING: u32 = 0x51b1_978e;

// Ground bounds from map landmarks. The game must also confirm restricted
// ground and the exact airport warning. Exclude public parking and streets.
fn airside([x, y, z]: [f32; 3]) -> bool {
    if !(-4.0..=90.0).contains(&z) || !(-3710.0..=-1970.0).contains(&x) {
        return false;
    }
    let south = -575.0 - (x + 3584.0) * 0.6304;
    (-560.0..=-45.0).contains(&y)
        || (x < -2450.0 && y <= -500.0 && y >= south - 130.0)
        || (x <= -2050.0 && (y - south).abs() <= 145.0)
}

fn eligible(
    owner: bool,
    mission: bool,
    pos: [f32; 3],
    stars: i32,
    score: i32,
    incident: i32,
) -> bool {
    owner && !mission && airside(pos) && stars == 0 && score == 0 && incident == -1
}

#[derive(Default)]
pub(super) struct Pass {
    last: Option<(u32, bool)>,
}

impl Pass {
    // SAFETY: same script-thread contract as the wanted level poll.
    pub(super) unsafe fn update(
        &mut self,
        image: usize,
        me: [u64; 2],
        pos: [f32; 3],
        stars: i32,
        score: i32,
        incident: i32,
        mission: bool,
    ) {
        if !airside(pos)
            || !eligible(
                super::super::hangar::owned(),
                mission,
                pos,
                stars,
                score,
                incident,
            )
        {
            self.last = None;
            return;
        }
        let (area, dispatch, clear) = (image + AREA, image + DISPATCH, image + CLEAR_WANTED);
        if area == 0 || dispatch == 0 || clear == 0 {
            return;
        }
        let inside = unsafe { call(area, &[me[0], me[1], 1])[0] as u8 == 1 };
        let kind = unsafe { call(dispatch, &[me[0], me[1], 0, 0])[0] as u32 };
        let changed = self.last.replace((kind, inside)) != Some((kind, inside));
        if changed {
            tracing::info!("airport: owner at {pos:?}, restricted {inside}, dispatch {kind:08x}");
        }
        if inside && kind == WARNING {
            unsafe {
                call(clear, &me);
            }
            if changed {
                let after = unsafe { call(dispatch, &[me[0], me[1], 0, 0])[0] as u32 };
                tracing::info!("airport: owner warning, dispatch after request {after:08x}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_an_unwanted_owner_on_the_airside_can_decline_a_warning() {
        let runway = [-2554.73, -270., 4.68];
        for p in [
            runway,
            [-2554.73, -118.84, 4.32],
            [-2855., -1035., 4.],
            [-2056., -482., 4.],
        ] {
            assert!(eligible(true, false, p, 0, 0, -1));
        }
        for p in [
            [-2110.2, -790.9, 4.4],
            [-1595.55, -667.36, 3.86],
            [-2554., -270., 300.],
            [f32::NAN, -200., 4.],
        ] {
            assert!(!eligible(true, false, p, 0, 0, -1));
        }
        assert!(!eligible(false, false, runway, 0, 0, -1));
        assert!(!eligible(true, true, runway, 0, 0, -1));
        assert!(!eligible(true, false, runway, 1, 0, -1));
        assert!(!eligible(true, false, runway, 0, 1, -1));
        assert!(!eligible(true, false, runway, 0, 0, 0));
    }
}
