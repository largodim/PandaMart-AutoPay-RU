//! Island villa. Coordinates are metres from the finished floor, X east,
//! Y north. The public entrance faces south. All fixtures require fixed
//! origins, including the steps sunk into the sand.

use super::super::furnitureplan;

type Piece = (&'static str, [f32; 3], f32);

const ROOF: &str = "prop_am_mission_pergola_bk04_01a";
const GLASS: &str = "prop_am_glass_frag_bk04_apt_1m2_2m95";
const PANE: f32 = 1.23291;
const THICKNESS: f32 = 0.075195;

// IslandScout measured this panel's bounds. IslandBuy pier rays 36â€“40
// confirmed the top surface across consecutive panels at this offset.
const DECK: &str = "prop_am_pontoon_floats_01a";
const WIDTH: f32 = 4.4375;
const DEPTH: f32 = 1.850586;
const TOP: f32 = 0.395508;
const SOUTH: f32 = -4.5 * DEPTH;
const RISE: f32 = 0.155;
const RUN: f32 = 0.56;
const STEPS: usize = 8;

// A panel is 0.932 m thick. Recess the lower rim behind the fascia,
// from just inside the floor underside down to 1.61â€“1.63 m in the sand.
// Turn the short sides lengthwise so only three panels are needed per end.
fn foundation(out: &mut Vec<Piece>) {
    for side in [-1.0, 1.0] {
        for col in -3_i32..=3 {
            let x = col as f32 * WIDTH;
            // Offset the two corner joints on all axes so overlapping
            // faces never share the same plane at the ends of the run.
            let (x, inset, drop) = if col.abs() == 3 {
                (x - x.signum() * 0.12, 0.12, 0.92)
            } else {
                (x, 0.08, 0.90)
            };
            out.push((DECK, [x, side * (4.0 * DEPTH - inset), -TOP - drop], 0.0));
        }
        let x = side * (3.5 * WIDTH - 0.5 * DEPTH - 0.08);
        for y in [-WIDTH, 0.0, WIDTH] {
            out.push((DECK, [x, y, -TOP - 0.91], 90.0));
        }
    }
}

// Fixed BK04 glass measured at 1.233 x 0.075 x 3.017 m. The lower left
// corner is the origin. The quarter turn sends local +Y toward -X.
fn glazing(out: &mut Vec<Piece>, fixed: f32, along_y: bool, bays: std::ops::Range<i32>) {
    for i in bays {
        let edge = i as f32 * PANE;
        if along_y {
            out.push((GLASS, [fixed + THICKNESS * 0.5, edge, 0.0], 90.0));
        } else {
            out.push((GLASS, [edge, fixed - THICKNESS * 0.5, 0.0], 0.0));
        }
    }
}

pub(super) fn layout(interior: bool) -> Vec<Piece> {
    // Build the center aisle first. Each end of the hall sits on one
    // panel, with no longitudinal seam in the approach or the hall.
    let mut out = Vec::with_capacity(180);
    for column in [0, -1, 1, -2, 2, -3, 3] {
        for row in -4..=4 {
            let x = column as f32 * WIDTH;
            let y = row as f32 * DEPTH;
            out.push((DECK, [x, y, -TOP], 0.0));
        }
    }
    // Raise the terrace to 3.45 m above sea level. Expose only the south
    // 56 cm of each panel, tucking the rest under the previous tread.
    // The final rise from surveyed sand at 2.07 m is 14 cm.
    for step in 1..=STEPS {
        // A 5 mm reveal between side faces keeps them from flickering.
        let x = (step as f32 - 4.5) * 0.005;
        let y = SOUTH - step as f32 * RUN + DEPTH * 0.5;
        let z = -TOP - step as f32 * RISE;
        out.push((DECK, [x, y, z], 0.0));
    }
    // The submerged skirt cannot be seen from the hall. Free up its
    // slots for cash while keeping the complete floor and stairs live.
    if !interior {
        foundation(&mut out);
    }

    // Five double bays. The middle bay leaves a sightline across the
    // villa from the entry stairs to the north terrace.
    for column in -2..=2 {
        for y in [-3.78, 3.78] {
            out.push((ROOF, [column as f32 * 4.052, y, 0.0], 0.0));
        }
    }
    for side in [-1.0, 1.0] {
        // Open center doors and lateral terrace exits. The openings at
        // y = -4.932..-2.466 line up with the two furnished wings.
        glazing(
            &mut out,
            side * (6.0 * PANE + THICKNESS * 0.5),
            false,
            -8..-1,
        );
        glazing(&mut out, side * (6.0 * PANE + THICKNESS * 0.5), false, 1..8);
        glazing(
            &mut out,
            side * (8.0 * PANE - THICKNESS * 0.5),
            true,
            -6..-4,
        );
        glazing(&mut out, side * (8.0 * PANE - THICKNESS * 0.5), true, -2..6);
    }
    // Northwest bedroom. Leave a 2.47 m opening from the center hall.
    glazing(&mut out, 0.0, false, -8..-2);
    glazing(&mut out, -2.0 * PANE, true, 2..6);

    out.extend(furnitureplan::pieces(furnitureplan::DEFAULTS));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interior_only_sheds_the_below_floor_skirt() {
        let full = layout(false);
        let inside = layout(true);
        assert_eq!(full.len() - inside.len(), 20);
        let mut skirt = Vec::new();
        foundation(&mut skirt);
        assert!(full.iter().all(|p| inside.contains(p) || skirt.contains(p)));
    }

    #[test]
    fn floor_supports_the_villa_and_both_terraces() {
        let parts = layout(false);
        assert_eq!(parts.len(), 180);
        let floor: Vec<_> = parts
            .iter()
            .filter(|p| p.0 == DECK && p.1[2] == -TOP)
            .collect();
        assert_eq!(floor.len(), 63);
        for col in -3..=3 {
            for row in -4..=4 {
                let expected = [col as f32 * WIDTH, row as f32 * DEPTH, -TOP];
                assert!(floor.iter().any(|p| p.1 == expected && p.2 == 0.0));
            }
        }
    }

    #[test]
    fn recessed_foundation_reaches_the_sand_around_the_perimeter() {
        let mut rim = Vec::new();
        foundation(&mut rim);
        assert_eq!(rim.len(), 20);
        let edge_x = 3.5 * WIDTH - 0.15;
        let edge_y = 4.5 * DEPTH - 0.15;
        for side in [-1.0, 1.0] {
            for i in -160..=160 {
                let t = i as f32 / 160.0;
                for (x, y) in [(side * edge_x, t * edge_y), (t * edge_x, side * edge_y)] {
                    assert!(rim.iter().any(|&(_, [px, py, pz], heading)| {
                        let (w, d) = if heading == 0.0 {
                            (WIDTH, DEPTH)
                        } else {
                            (DEPTH, WIDTH)
                        };
                        (x - px).abs() <= 0.5 * w
                            && (y - py).abs() <= 0.5 * d
                            && pz + TOP >= -0.932
                            && 3.45 + pz - 0.536621 <= 2.0
                    }));
                }
            }
        }
    }

    #[test]
    fn entrance_has_continuous_walkable_treads_from_the_sand() {
        let parts = layout(false);
        // Sweep three paths up the stairs, across the threshold and
        // through the hall, taking the highest exposed panel at each sample.
        for x in [-1.0_f32, 0.0, 1.0] {
            let mut height = 2.07;
            let mut rises = 0;
            for sample in -265..=155 {
                let y = sample as f32 * 0.05;
                let mut top = 2.07_f32;
                for &(model, [px, py, pz], _) in &parts {
                    if model == DECK
                        && (x - px).abs() <= WIDTH * 0.5
                        && (y - py).abs() <= DEPTH * 0.5
                    {
                        top = top.max(3.45 + pz + TOP);
                    }
                }
                if top > height {
                    rises += 1;
                }
                assert!((0.0..=0.16).contains(&(top - height)));
                height = top;
            }
            assert_eq!(rises, STEPS + 1);
            assert!((height - 3.45).abs() < 0.001);
        }
    }

    #[test]
    fn glazing_and_furniture_leave_the_hall_and_terrace_exits_open() {
        let parts = layout(false);
        assert!(!parts.iter().any(|p| p.0.contains("door")));
        assert_eq!(parts.iter().filter(|p| p.0 == GLASS).count(), 58);
        for (model, [x, y, _], heading) in parts {
            if model == GLASS {
                if heading == 0.0 {
                    assert!(x + PANE <= -1.22 || x >= 1.22);
                } else {
                    assert!(x.abs() > 2.4);
                    assert!(y + PANE <= -4.92 || y >= -2.47);
                }
            } else if !matches!(model, ROOF | DECK) {
                assert!(x.abs() >= 3.0);
            }
        }
    }
}
