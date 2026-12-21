//! Fixed posts for the cruise ship's Private Security upgrade.
//! The ship owns these staff. They do not occupy personal bodyguard slots.

use super::{PROMENADE_Z, car};

// Security detail, in the same order of preference as shopguards.
pub(super) const MODELS: &[&str] = &[
    "s_m_x_privatesecuritybodyguard_00",
    "s_m_x_aa_privatesecurityhigh_00",
    "s_m_x_aa_securityguard_00",
];

// Forward, right, standing surface and facing in degrees relative to
// the bow. Keep the patrol on the rail side of the running lane. Use
// the wider sections between the cabanas, stair openings and loungers.
pub(super) const POSTS: &[[f32; 4]] = &[
    // Promenade, from the stern to the forward lift.
    [-132., -7., PROMENADE_Z, 310.],
    [-133., 28., PROMENADE_Z, 55.],
    [-98., -9.5, PROMENADE_Z, 245.],
    [-98., 30.5, PROMENADE_Z, 120.],
    [-65., -7., PROMENADE_Z, 325.],
    [-65., 28., PROMENADE_Z, 65.],
    [-43., -7., PROMENADE_Z, 225.],
    [-13., 28., PROMENADE_Z, 130.],
    [12., -9.5, PROMENADE_Z, 300.],
    [5., 30.5, PROMENADE_Z, 55.],
    [27., -7., PROMENADE_Z, 215.],
    [63., 28., PROMENADE_Z, 135.],
    // Sun deck, above the aft promenade.
    [-127., 27., 39.76, 95.],
    [-115., -5., 39.76, 250.],
    // Deck 4. Leave both car sills and the central carpet free.
    [-120.05, 10.4, car::HEIGHT, 20.],
    [48.55, 8.50, car::HEIGHT, 225.],
    [-117.5, 12.95, car::HEIGHT, 160.],
    [48.5, 12.60, car::HEIGHT, 140.],
    // Deck 3. Face down the stores passage from the bay behind its turn.
    [-108.75, 3.5, 6.52, 0.],
];

#[cfg(test)]
mod tests {
    use super::super::{levels::{self, Stop}, walkway};
    use super::*;

    #[test]
    fn posts_are_clear_of_the_lifts_and_on_the_surveyed_floor() {
        for &[f, r, z, turn] in POSTS {
            assert!(turn.is_finite() && (0.0..360.0).contains(&turn));
            if z < car::HEIGHT {
                // ShipFloors measured this level bay beyond the narrower
                // player mask, which turns into the stairs at f=-107.125.
                assert_eq!(z, 6.52);
                assert!((-109.0..=-108.5).contains(&f) && (3.25..=3.75).contains(&r));
                continue;
            }
            let floor = if z == PROMENADE_Z {
                assert!(!levels::cabana_at([f, r]));
                Stop::Top
            } else if z == car::HEIGHT {
                if f > 0. { Stop::Cabins } else { Stop::Lobby }
            } else {
                Stop::Outside(3)
            };
            assert!(!car::portal(floor, [f, r]));
            assert!((walkway::height(floor, [f, r]) - z).abs() < 0.01);

            // Use the actual passenger collision checks. Each post must
            // have space for a 16 cm step in all four directions.
            let at = walkway::sub([f, r], floor.offset());
            for stick in [[1., 0.], [-1., 0.], [0., 1.], [0., -1.]] {
                let point = walkway::steer(floor, at, stick, 0., 0., 100, &mut None, 0, false);
                let [df, dr] = walkway::sub(point, at);
                assert!(df.hypot(dr) > 0.15, "blocked post at {f}, {r}, {z}");
            }
        }
    }

    #[test]
    fn security_covers_both_rails_without_crowding_the_helm_or_aisle() {
        let mut sides = [0usize; 2];
        for (i, &[f, r, z, _]) in POSTS.iter().enumerate() {
            if z == PROMENADE_Z {
                assert!(r <= -6.5 || r >= 27.);
                sides[usize::from(r > 0.)] += 1;
            }
            for &[x, y, h, _] in &POSTS[..i] {
                assert!((f - x).hypot(r - y).hypot(z - h) >= 2.);
            }
        }
        assert!(sides.into_iter().all(|n| n >= 4));
    }
}
