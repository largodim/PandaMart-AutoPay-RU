//! Walk-in vault on the north side of the mansion. All coordinates are
//! relative to the cash drop. The south wall has a real circular opening.
use super::{Extra, islandcouriers::SAFE, mm3};

const PORTAL: &str = "mint_door_vault_02a_2m5_r";
const LEAF: &str = "mint_door_vault_02b_2m5_r";
const SIDE_WALL: &str = "prefab_am_wall_partition_04a";
const REAR_WALL: &str = "prefab_am_wall_partition_02a";
const RETURN: &str = "prop_am_wall_partition_01a";
const BOXES: &str = "prop_am_safety_deposit_boxes_01a";

pub(super) fn layout() -> Vec<Extra> {
    let mut out = Vec::with_capacity(13);
    let mut piece = |name: &str, x: f32, y: f32, z: f32, heading: f32| {
        out.push(Extra {
            model: mm3(name),
            at: [SAFE[0] + x, SAFE[1] + y, SAFE[2] + z],
            heading,
            nosnap: true,
            tilt: 0.,
        });
    };
    // The opening is at the model origin, not the centre of the
    // asymmetric 7.54 m plate. Park its separate leaf against the right
    // wing so both traffic directions can use the threshold.
    // Keep the whole 0.707 m deep bolt assembly north of the wooden
    // post at Y -5602.2. Even a 12 degree swing intersects that post.
    piece(PORTAL, 0., -5.0, -0.025, 0.);
    piece(LEAF, 1.21, -5.57, 0.394, 0.);
    // The portal wings disappear from inside the vault. IslandBuy 105133
    // measured a 1.50 m return that spans each jamb to the
    // side wall. Recess the panel between the two faces of the frame.
    // One 6 m backing covers both banks of boxes on each side, keeping
    // the two returns within the original 13 slots.
    for side in [-1., 1.] {
        let inward = if side < 0. { 90. } else { 270. };
        piece(RETURN, side * 2.03, -4.98, -0.54, 180.);
        piece(SIDE_WALL, side * 2.62, -2.33, -0.56, inward);
        for y in [-3.83, -0.83] {
            piece(BOXES, side * 2.56, y, 0., inward);
        }
        piece(REAR_WALL, side * 1.5, 0.69, -0.56, 0.);
    }
    piece(BOXES, 0., 0.63, 0., 0.);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walk_through_the_portal_to_the_cash() {
        let parts = layout();
        assert_eq!(parts.len(), 13);
        assert_eq!(parts.iter().filter(|p| p.model == mm3(BOXES)).count(), 5);
        for p in parts {
            let x = p.at[0] - SAFE[0];
            let y = p.at[1] - SAFE[1];
            assert!(p.nosnap);
            if p.model == mm3(PORTAL) {
                assert_eq!((x, y), (0., -5.0));
            } else if p.model == mm3(LEAF) {
                assert!(x > 1.1 && p.heading == 0.);
                // South edge of the bolts must clear the post's north face.
                assert!(p.at[1] - 0.707 > -5602.2 + 0.20);
            } else if p.model != mm3(RETURN) {
                assert!(x.abs() > 2.4 || y > 0.48);
            }
        }
    }

    #[test]
    fn returns_seal_both_jambs_without_clipping_the_opening_door_or_cash() {
        // Loaded model bounds from IslandBuy 105133, in metres.
        let parts = layout();
        let leaf = parts.iter().find(|p| p.model == mm3(LEAF)).unwrap();
        for side in [-1., 1.] {
            let on_side = |model: &str| {
                parts
                    .iter()
                    .find(|p| p.model == mm3(model) && side * (p.at[0] - SAFE[0]) > 0.)
                    .unwrap()
            };
            let panel = on_side(RETURN);
            let wall = on_side(SIDE_WALL);
            let x = side * (panel.at[0] - SAFE[0]);
            let y = panel.at[1] - SAFE[1];
            assert_eq!(panel.heading, 180.);
            // Leave the full 2.50 m bore and lap the inside of the jamb.
            assert!((1.25..1.40).contains(&(x - 0.75)));
            assert!(x + 0.75 > side * (wall.at[0] - SAFE[0]) + 0.11);
            assert!(panel.at[1] - 0.11 > wall.at[1] - 3.);
            assert!(panel.at[1] - 0.11 > leaf.at[1] + 0.26);
            assert!(y - 0.11 > -5.42 && y + 0.11 < -4.85);
            assert!(panel.at[2] < SAFE[2] && panel.at[2] + 3.59 > SAFE[2] + 3.);
        }
    }
}
