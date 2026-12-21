//! A display of the delivered, uncollected balance. All pieces go through
//! the room maker. Only the vault's collection prompt can move money.
use super::islandcouriers::{SAFE, occupied_slots, safe_ready};
use super::{
    Extra, PropState, RESERVE_FOR_GAME, Rooms, dist, lootable, mm3, script_pool, set_site,
    set_site_extras, site_made,
};
use std::sync::Mutex;

pub(super) const SITE: u32 = 0x504d_4943;

// The non-pickup models from the home stash. Run 178 measured these
// origins after loading, including the small negative Z on the wheels.
const BUNDLE: &str = "prop_am_com_cash_bundle_01e";
const NOTES: &str = "prop_am_cs_cash_scatter_01a";
const BAG: &str = "prop_am_com_cash_binbag_01a";
const CART: &str = "prop_am_ld_mission_air_cash_trolley_01b";
const HEIGHT: f32 = 0.11815;
pub(super) const FULL: usize = 46;
// Leave room for the outdoor gym, the full patrol and one active delivery.
pub(super) const OUTSIDE: usize = 8;

// Twenty pieces give the vault three courses of banknotes and six full
// carts. Reserve the upper courses for larger balances with room to grow.
const TIERS: &[(i64, usize)] = &[
    (1, 1),
    (5_000, 2),
    (10_000, 4),
    (15_000, 6),
    (25_000, 8),
    (50_000, 12),
    (75_000, 14),
    (100_000, 18),
    (150_000, 20),
    (200_000, 22),
    (300_000, 26),
    (350_000, 28),
    (375_000, 30),
    (400_000, 32),
    (425_000, 34),
    (440_000, 36),
    (455_000, 38),
    (470_000, 40),
    (480_000, 42),
    (490_000, 44),
    (500_000, FULL),
];

fn count(balance: i64, slots: usize) -> usize {
    TIERS
        .iter()
        .rev()
        .find(|&&(amount, n)| amount <= balance && n <= slots)
        .map_or(0, |&(_, n)| n)
}

fn piece(name: &str, x: f32, y: f32, z: f32, heading: f32) -> Extra {
    Extra {
        model: mm3(name),
        at: [SAFE[0] + x, SAFE[1] + y, SAFE[2] + z],
        heading: heading.rem_euclid(360.),
        nosnap: true,
        tilt: 0.,
    }
}

fn layout(n: usize) -> Vec<Extra> {
    if n == 0 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(FULL);
    for (level, pairs) in [3, 2, 2, 2, 1, 1].into_iter().enumerate() {
        // A bundle is 86 x 186 x 118 mm. Cross the seams on alternate
        // courses, tapering towards the courier's landing point at the top.
        for i in 0..pairs {
            for side in [-1., 1.] {
                let (x, y, yaw) = if level % 2 == 0 {
                    (side * (0.049 + i as f32 * 0.098), 0., 0.)
                } else {
                    (
                        0.196 * (i as f32 - (pairs - 1) as f32 * 0.5),
                        side * 0.049,
                        90.,
                    )
                };
                out.push(piece(BUNDLE, x, y, level as f32 * HEIGHT, yaw + side * 1.2));
            }
        }
        if level < 4 {
            // The rear pair face the door. The other glass fronts face
            // the centre aisle, leaving over two metres between the carts.
            for side in [-1., 1.] {
                if level == 0 {
                    out.push(piece(CART, side * 1.45, -0.29, 0.024, 0.));
                } else {
                    out.push(piece(
                        CART,
                        side * 1.675,
                        -0.25 - level as f32 * 1.25,
                        0.024,
                        -side * 90.,
                    ));
                }
            }
        }
        if level == 2 {
            for side in [-1., 1.] {
                out.push(piece(BAG, side * 0.62, -0.04, 0.007, side * 4.));
            }
        }
        if level == 3 {
            for side in [-1., 1.] {
                out.push(piece(NOTES, side * 0.44, -0.61, 0.010, 180.));
            }
        }
    }
    // Banknotes on the floor between the carts and the aisle. Keep the
    // central footpath clear. The last four spills sit on loaded carts.
    for (x, y, z, heading) in [
        (-0.77, -1.32, 0.011, 175.),
        (0.79, -1.48, 0.013, 9.),
        (-0.76, -2.12, 0.012, 6.),
        (0.68, -2.31, 0.014, 170.),
        (-0.72, -2.96, 0.013, 190.),
        (0.74, -3.28, 0.012, 6.),
        (-0.78, -3.96, 0.012, 355.),
        (0.76, -4.16, 0.013, 187.),
        (-1.45, -0.29, 1.236, 4.),
        (1.45, -0.29, 1.236, 176.),
        (-1.675, -2.75, 1.236, 87.),
        (1.675, -4.0, 1.236, 269.),
    ] {
        out.push(piece(NOTES, x, y, z, heading));
    }
    out.truncate(n);
    out
}

fn budget((used, capacity): (i32, u32), displayed: usize, waiting: usize, courier: usize) -> usize {
    if used < 0 || used as u32 > capacity || displayed > used as usize {
        return 0;
    }
    // Making and Late already occupy slots. Reserve the porter and bag
    // once so a new trip cannot shrink a pile the player is watching.
    (capacity as usize)
        .saturating_sub(RESERVE_FOR_GAME as usize + 2usize.saturating_sub(courier))
        .saturating_sub(used as usize - displayed)
        .saturating_sub(waiting)
}

fn space(image: usize, rooms: &Rooms, now: u64) -> usize {
    let Some(pool) = script_pool(image) else {
        return 0;
    };
    let mut displayed = 0;
    let mut waiting = 0;
    for p in rooms.props.iter().filter(|p| p.until > now) {
        if p.extra == Some(SITE) {
            if matches!(
                p.state,
                PropState::Making | PropState::Late | PropState::Made
            ) {
                displayed += 1;
            }
        } else if p.state == PropState::Asked {
            waiting += 1;
        }
    }
    budget(pool, displayed, waiting, occupied_slots())
}

// Only decrease a display for a smaller balance or when leaving the villa.
// The script table charges tasks before the creation callback. Resizing
// every frame from this transient count caused repeated delete/create loops.
fn target(balance: i64, inside: bool, previous: usize, available: usize) -> usize {
    let ceiling = if inside { FULL } else { OUTSIDE };
    let wanted = count(balance, ceiling);
    previous
        .min(wanted)
        .max(count(balance, available.min(ceiling)))
}

struct Display {
    requested: usize,
    made: usize,
    top: f32,
}

static DISPLAY: Mutex<Display> = Mutex::new(Display {
    requested: 0,
    made: 0,
    top: SAFE[2],
});

/// Follow the top of the bundles actually standing in the vault, including
/// while a partial collection removes the upper courses.
pub(super) fn drop_point() -> [f32; 3] {
    let display = DISPLAY.lock().unwrap_or_else(|e| e.into_inner());
    [SAFE[0], SAFE[1], display.top]
}

pub(super) fn tick(image: usize, pos: [f32; 3], rooms: &Rooms, now: u64) {
    let active = safe_ready() && crate::shopisland::complete() && dist(pos, SAFE) < 75.;
    let balance = if active {
        // A busy ledger should not blink the pile off for a frame.
        let Some(view) = crate::shopempire::island_view() else {
            return;
        };
        view.safe
    } else {
        0
    };
    let mut display = DISPLAY.lock().unwrap_or_else(|e| e.into_inner());
    let capacity = if balance > 0 && display.requested < FULL {
        space(image, rooms, now)
    } else {
        0
    };
    let n = target(balance, rooms.island.interior, display.requested, capacity);
    if n != display.requested {
        let mut pieces = layout(n);
        pieces.retain(|p| !lootable(p.model));
        let requested = pieces.len();
        set_site_extras(SITE, pieces);
        set_site(SITE, SAFE, if requested > 0 { 80. } else { 0. });
        tracing::info!("island cash: {requested} pieces requested for {balance} in the vault");
        display.requested = n;
        display.made = 0;
    }
    display.top = SAFE[2];
    if n > 0 {
        let bundle = mm3(BUNDLE);
        for p in rooms.props.iter().filter(|p| {
            p.extra == Some(SITE)
                && p.state == PropState::Made
                && p.model == bundle
                && p.until > now
        }) {
            display.top = display.top.max(p.at[2] + HEIGHT);
        }
        let made = site_made(SITE);
        if made != display.made {
            tracing::info!("island cash: {made} pieces present");
            display.made = made;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiers_add_only_new_pieces_and_empty_with_the_vault() {
        let mut last = layout(count(0, 100));
        assert!(last.is_empty());
        for &(amount, n) in TIERS {
            assert_eq!(count(amount - 1, 100), last.len());
            let pile = layout(count(amount, 100));
            assert_eq!(pile.len(), n);
            assert!(pile.starts_with(&last));
            assert!(pile.iter().all(|p| p.nosnap && !lootable(p.model)));
            last = pile;
        }
        assert_eq!(count(i64::MAX, 100), FULL);
        assert_eq!(last.iter().filter(|p| p.model == mm3(NOTES)).count(), 14);
        assert_eq!(last.iter().filter(|p| p.model == mm3(CART)).count(), 8);
        let first = layout(count(25_000, 20));
        assert_eq!(first.iter().filter(|p| p.model == mm3(BUNDLE)).count(), 6);
        assert_eq!(first.iter().filter(|p| p.model == mm3(CART)).count(), 2);
        assert_eq!(
            layout(20).iter().filter(|p| p.model == mm3(CART)).count(),
            6
        );
    }

    #[test]
    fn display_does_not_flicker_as_tasks_stream_in() {
        let mut n = 0;
        for free in [18, 20, 22, 16, 38, 6, 46, 18, 0] {
            let next = target(500_000, true, n, free);
            assert!(next >= n);
            n = next;
        }
        assert_eq!(n, FULL);
        assert_eq!(target(500_000, false, n, 0), OUTSIDE);
        assert_eq!(target(25_000, true, n, 0), 8);
        assert_eq!(target(0, true, n, 46), 0);
    }

    #[test]
    fn cash_yields_to_buildings_and_preserves_courier_space() {
        assert_eq!(count(i64::MAX, budget((244, 400), 0, 0, 0)), 34);
        for courier in 0..=2 {
            assert_eq!(
                count(
                    i64::MAX,
                    budget((278 + courier as i32, 400), 20, 0, courier)
                ),
                20
            );
        }
        assert_eq!(count(i64::MAX, budget((250, 400), 0, 5, 0)), 22);
        assert_eq!(count(i64::MAX, budget((278, 400), 0, 0, 0)), 0);
    }

    #[test]
    fn bundle_courses_support_the_duffel_at_the_centre() {
        for (n, layers) in [(8, 1), (12, 2), (20, 3), (26, 4), (32, 5), (34, 6)] {
            let pile = layout(n);
            for layer in 0..layers {
                let z = SAFE[2] + layer as f32 * HEIGHT;
                let course: Vec<_> = pile
                    .iter()
                    .filter(|p| p.model == mm3(BUNDLE) && p.at[2] == z)
                    .collect();
                assert!(course.iter().any(|p| p.at[0] <= SAFE[0]));
                assert!(course.iter().any(|p| p.at[0] >= SAFE[0]));
                assert!(course.iter().all(|p| (p.at[1] - SAFE[1]).abs() <= 0.05));
            }
        }
    }

    #[test]
    fn cash_stays_clear_of_the_vault_walls_courier_and_walkway() {
        for p in layout(FULL) {
            // Conservative extents from the loaded model boxes, including yaw.
            let (rx, ry) = if p.model == mm3(CART) && p.heading == 0. {
                (0.579, 0.478)
            } else if p.model == mm3(CART) {
                (0.478, 0.579)
            } else if p.model == mm3(NOTES) {
                let dx = (p.at[0] - SAFE[0]).abs();
                // Flat scatter can lie beside the path or on a trolley.
                assert!(dx <= 1.7 && (p.at[2] <= SAFE[2] + 0.015 || dx > 1.4));
                continue;
            } else if p.model == mm3(BAG) {
                (0.173, 0.225)
            } else {
                let (s, c) = p.heading.to_radians().sin_cos();
                (
                    0.044 * c.abs() + 0.094 * s.abs(),
                    0.044 * s.abs() + 0.094 * c.abs(),
                )
            };
            let x = p.at[0] - SAFE[0];
            let y = p.at[1] - SAFE[1];
            assert!(y - ry > -0.95 || x.abs() - rx > 1.15);
            assert!(x.abs() + rx < 2.17);
            assert!(y - ry > -4.85 && y + ry < 0.20);
        }
    }
}
