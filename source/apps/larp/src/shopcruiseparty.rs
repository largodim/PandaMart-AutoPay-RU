//! Party Boat. The crew manager owns streaming, movement and cleanup.
//! Use each performer's default outfit and a standing dance with no
//! partner, stage prop or fixed world-space scenario point.

use super::{PROMENADE_Z, car};

pub(super) const MODELS: &[&str] = &[
    "s_f_x_pg_stripclubdancers_00",
    "s_f_y_aa_dancernine1nine_00",
    "s_f_y_aa_dancernine1ninecuban_00",
];

// Cycle independently of MODELS so nearby performers vary their routines.
pub(super) const SCENARIOS: &[&str] = &[
    "stand_dance_hiphop_sexy_high",
    "stand_dance_latin_sexy_handsinair_high",
    "stand_dance_techno_sexy_med",
    "stand_dance_hiphop_med",
    "stand_dance_techno_handsinair_high",
    "stand_dance_rock_sexy_high",
    "stand_dance_latin_sexy_high",
];

// Forward, right, floor level and facing, all relative to the ship.
// Alternate venues while the crew arrives. Keep the centre aisle of the
// theatre, the running lanes, the aft stair mouth and both lifts clear.
pub(super) const POSTS: &[[f32; 4]] = &[
    [-6.5, 6., PROMENADE_Z, 340.],   // forward bar
    [26., 8.5, 33.96, 190.],         // theatre stage, facing the seats
    [-114., 9., 39.76, 160.],        // sun deck
    [-79., 9., PROMENADE_Z, 350.],   // aft cross passage
    [-31., 27.5, PROMENADE_Z, 95.],  // starboard sunbeds
    [-140., -3., PROMENADE_Z, 285.], // stern
    [56., 16., PROMENADE_Z, 165.],   // bow
    [-83., -4., PROMENADE_Z, 65.],   // port bend
    [-6.5, 13., PROMENADE_Z, 15.],
    [26., 12.5, 33.96, 170.],
    [-115.5, 12., 39.76, 205.],
    [56., 4., PROMENADE_Z, 195.],
    [-84., 24.5, PROMENADE_Z, 280.], // starboard bend
    [-140., 24., PROMENADE_Z, 75.],
    [-79., 12., PROMENADE_Z, 10.],
    [-30.5, -6.5, PROMENADE_Z, 270.], // port cabanas
    [-119.7, 7.85, car::HEIGHT, 305.], // aft lobby, off the carpet
    [46.15, 8.63, car::HEIGHT, 330.],  // forward lobby, opposite the stash
    [-100.15, -4.25, 6.22, 270.],      // flat landing beyond the stores ramp
];

#[cfg(test)]
mod tests {
    use super::super::{joaat, levels::{self, Stop}, mm3, walkway};
    use super::*;

    #[test]
    fn performers_and_dances_match_the_game_catalogues() {
        assert_eq!(
            MODELS.iter().map(|s| mm3(s)).collect::<Vec<_>>(),
            [0x56b0_67bc_55b5_3e42u64, 0xfceb_0d55_b80d_cc92, 0xe40e_6405_a4e8_de3c]
        );
        assert_eq!(
            SCENARIOS.iter().map(|s| joaat(s)).collect::<Vec<_>>(),
            [0xcb4a_4e11u32, 0x53c3_0afb, 0x84b1_1560, 0x2d4b_22b4, 0xc3ed_327f, 0xd5b7_3992, 0x1a2f_6c3c]
        );
    }

    #[test]
    fn dancers_have_room_on_their_own_decks() {
        for (i, &[f, r, z, yaw]) in POSTS.iter().enumerate() {
            assert!((0.0..360.0).contains(&yaw));
            for &[a, b, ..] in &POSTS[..i] {
                assert!((a - f).hypot(b - r) >= 2.5, "crowded post {i}");
            }
            if z < car::HEIGHT {
                // The surveyed 6.22 m apron is beyond the player's ramp.
                // Keep clear of the yellow signs and the glass exit.
                assert_eq!(z, 6.22);
                assert!((-100.5..=-100.0).contains(&f) && (-5.0..=-4.0).contains(&r));
                assert!((f + 101.300).hypot(r + 4.622) > 1.);
                assert!((f + 101.304).hypot(r + 5.138) > 1.);
                assert!(r + 6.676 > 1.5);
                continue;
            }
            if z > car::HEIGHT && z < PROMENADE_Z {
                // Only the centre of the raised stage is in the walking
                // survey. Stand on either wing outside the player's aisle.
                let stage = Stop::Outside(1);
                let local = walkway::sub([f, r], stage.offset());
                assert_eq!(stage.confine(local, local), local);
                assert!((r - 10.5).abs() >= 2.0);
                assert!((walkway::height(stage, [f, 10.5]) - z).abs() < 0.001);
                continue;
            }
            let stop = if z == car::HEIGHT {
                if f > 0. { Stop::Cabins } else { Stop::Lobby }
            } else if z > PROMENADE_Z { Stop::Outside(3) } else { Stop::Top };
            assert!(!car::portal(stop, [f, r]));
            assert!(!levels::cabana_at([f, r]));
            assert!((walkway::height(stop, [f, r]) - z).abs() < 0.001);
            // A short step in each direction must succeed on the surveyed floor.
            let at = walkway::sub([f, r], stop.offset());
            for stick in [[0., 1.], [0., -1.], [1., 0.], [-1., 0.]] {
                let mut p = at;
                for _ in 0..3 {
                    p = walkway::steer(stop, p, stick, 0., 0., 100, &mut None, 0, false);
                }
                let [a, b] = walkway::sub(p, at);
                assert!(a.hypot(b) > 0.4, "obstruction near post {i}");
            }
        }
    }
}
