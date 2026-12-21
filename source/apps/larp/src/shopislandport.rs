//! Panda Key's south pier and landing lights. Coordinates are model origins
//! in world space. Keep collision on the pier and do not ground-snap it.
//! Measurements from IslandScout 20261216-095108-997, in metres.

type Piece = (&'static str, [f32; 3], f32);

/// Dry end of the pier, on the sand. This is not a boat spawn point.
pub(crate) const DOCK: [f32; 3] = [-7665.0, -5660.0, 1.20];
/// Landing surface above the scrub. The surveyed soil is at 2.2 to 2.4 m.
pub(crate) const PAD: [f32; 3] = [-7656.7, -5644.2, 3.10];

const GANGWAY: &str = "prop_am_gangway_01a";
const FLOAT: &str = "prop_am_pontoon_floats_01a";
const CLEAT: &str = "prop_am_dock_mooring_01a";

// The gangway's long axis is local +X. At 270 degrees that runs due south.
// Its origin is at the hinge, 67 cm from the shore end, not at mid-span.
const HINGE: f32 = 0.67334;
const LENGTH: f32 = HINGE + 11.231;
const STEP: f32 = LENGTH - 0.09;
const WIDTH: f32 = 4.4375;
const ROW: f32 = 1.850586;
const TOP: f32 = 1.03;
const FLOAT_TOP: f32 = 0.395508;

/// Seaward edge of the three spans and three pontoon rows.
pub(crate) const PIER_END: [f32; 3] = [DOCK[0], DOCK[1] - 3.0 * STEP - 3.0 * ROW, TOP];

/// Restrict owner cleanup at sea to the actual gangway and pontoon decks.
/// NPC positions are near waist height. Swimmers and boats passing beside
/// the pier are outside this volume.
pub(crate) fn on_dock([x, y, z]: [f32; 3]) -> bool {
    let dx = (x - DOCK[0]).abs();
    let dy = DOCK[1] - y;
    let head = 3.0 * STEP;
    (TOP..=TOP + 2.0).contains(&z)
        && ((dx <= 0.90 && (0.0..=head).contains(&dy))
            || (dx <= WIDTH && (head..=head + 3.0 * ROW).contains(&dy)))
}

pub(super) fn dock() -> Vec<Piece> {
    let [x, y, _] = DOCK;
    let mut pieces = Vec::new();
    // The handrails set the upper model bound. Start with the lower plate
    // embedded in the bank and step down 4 cm between consecutive spans.
    for i in 0..3 {
        let dy = HINGE + i as f32 * STEP;
        pieces.push((GANGWAY, [x, y - dy, 0.91 - i as f32 * 0.04], 270.0));
    }

    // The two pontoons in each row form a broad T. Leave the centre clear
    // for people coming down the gangway and place cleats on the outer edge.
    let head = y - 3.0 * STEP;
    for side in [-1.0, 1.0] {
        for row in 0..3 {
            let px = x + side * WIDTH * 0.5;
            let py = head - (row as f32 + 0.5) * ROW;
            pieces.push((FLOAT, [px, py, TOP - FLOAT_TOP], 0.0));
        }
        let edge = x + side * (WIDTH - 0.28);
        for dy in [0.65, ROW * 3.0 - 0.65] {
            pieces.push((CLEAT, [edge, head - dy, TOP], 90.0));
        }
    }
    pieces
}

pub(super) fn pad() -> Vec<Piece> {
    let [x, y, z] = PAD;
    let mut pieces = Vec::new();
    // Keep the skid samples off panel seams. Nine rows span 16.65 m.
    for col in 0..4 {
        let px = x + (col as f32 - 1.5) * WIDTH + 0.18;
        for row in -4..=4 {
            pieces.push((FLOAT, [px, y + row as f32 * ROW, z - FLOAT_TOP], 0.0));
        }
    }
    // The approaches face the house and pier. Overlap each lower slab
    // under the previous one so there is no seam across the route.
    for (side, steps) in [(1.0, 4), (-1.0, 5)] {
        for i in 1..=steps {
            let edge = 4.5 * ROW + 0.54 * i as f32;
            let py = y + side * (edge - 0.5 * ROW);
            pieces.push((FLOAT, [x, py, z - 0.15 * i as f32 - FLOAT_TOP], 0.0));
        }
    }
    pieces.push(("prop_am_light_helipad_rig_01a", PAD, 0.0));
    for i in 0..8 {
        let angle = i as f32 * 45.0;
        let (s, c) = angle.to_radians().sin_cos();
        pieces.push((
            "prop_am_light_helipad_01a",
            [x + 7.9 * s, y + 7.9 * c, z - 0.02],
            180.0 - angle,
        ));
    }
    pieces
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gangway_bounds_join_the_surveyed_bank_to_the_pontoon() {
        let pieces = dock();
        let mut edge = DOCK[1];
        for &(model, [x, y, _], heading) in &pieces[..3] {
            assert_eq!((model, x, heading), (GANGWAY, DOCK[0], 270.0));
            let overlap = y + HINGE - edge;
            assert!((-0.001..=0.10).contains(&overlap));
            edge = y - 11.231;
        }
        let floats: Vec<_> = pieces.iter().filter(|p| p.0 == FLOAT).collect();
        assert_eq!(floats.len(), 6);
        for side in floats.chunks_exact(3) {
            let mut end = edge;
            for &&(_, [x, y, z], _) in side {
                assert!((x - DOCK[0]).abs() <= WIDTH * 0.5 + 0.001);
                assert!((-0.001..=0.10).contains(&(y + ROW * 0.5 - end)));
                assert!((z + FLOAT_TOP - TOP).abs() < 0.001);
                end = y - ROW * 0.5;
            }
            assert!((-5702.0..-5700.0).contains(&end));
        }
        for (_, at, _) in pieces.iter().filter(|p| p.0 == CLEAT) {
            assert!((at[0] - DOCK[0]).abs() > 3.5);
        }
    }

    #[test]
    fn pier_coverage_ends_at_the_deck_edges() {
        for i in 0..=40 {
            assert!(on_dock([DOCK[0], DOCK[1] - i as f32, 2.0]));
        }
        for side in [-1.0, 1.0] {
            assert!(!on_dock([DOCK[0] + side, -5690., 2.0]));
            assert!(on_dock([DOCK[0] + 4.0 * side, -5698., 2.0]));
            assert!(!on_dock([DOCK[0] + 4.5 * side, -5698., 2.0]));
        }
        assert!(!on_dock([DOCK[0], -5702., 2.0]));
        assert!(!on_dock([DOCK[0], -5699., 0.2]));
        assert!(!on_dock([DOCK[0], -5699., 6.0]));
    }

    #[test]
    fn landing_lights_stay_low_and_away_from_the_pier() {
        let lights = pad();
        assert_eq!(lights[45].1, PAD);
        assert_eq!(lights.len(), 54);
        for i in 0..=8 {
            let (s, c) = (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
            let r = if i == 8 { 0.0 } else { 2.6 };
            assert!(lights[..36].iter().any(|&(model, [x, y, z], _)| {
                model == FLOAT && (z + FLOAT_TOP - PAD[2]).abs() < 0.001
                    && (x - PAD[0] - r * c).abs() < WIDTH * 0.5
                    && (y - PAD[1] - r * s).abs() < ROW * 0.5
            }));
        }
        for (_, [x, y, z], _) in &lights[46..] {
            assert!((x - PAD[0]).hypot(y - PAD[1]) > 7.8);
            assert!(z + 0.295 < PAD[2] + 0.5);
        }
        for (_, [x, y, _], _) in dock() {
            assert!((x - PAD[0]).hypot(y - PAD[1]) > 16.0);
        }
    }
}
