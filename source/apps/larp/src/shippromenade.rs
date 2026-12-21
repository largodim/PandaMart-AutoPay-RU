// Additional dressing in ship coordinates. The track has its own
// structural mounts, so a late furnishing can never remove a surface.
// Deck-side service areas from the berth survey. No chair may be
// staged on the helm or over the first steps to the captain.
const HELM_SET: &[Pose] = &[
    // Planters under the stair landing
    (0x2d1a_bdbf_44d1_e8f3, [6.201, -2.120, 36.760], -0.054),
    (0x2d1a_bdbf_44d1_e8f3, [6.197, -0.628, 36.760], 179.946),
    (0x2d1a_bdbf_44d1_e8f3, [6.195, 0.874, 36.760], -0.054),
    // Tables and chairs along the curved wall
    (0xed06_7f24_e698_4b80, [-0.115, 2.554, 36.760], -177.864),
    (0xed06_7f24_e698_4b80, [-1.204, 2.546, 36.770], -174.034),
    (0xece1_15f1_1dd5_40f5, [1.264, 2.910, 36.760], -105.009),
    (0xece1_15f1_1dd5_40f5, [0.675, 2.798, 36.760], -93.495),
    (0xece1_15f1_1dd5_40f5, [-1.932, 2.844, 36.760], -83.973),
    (0xece1_15f1_1dd5_40f5, [0.003, 2.647, 37.520], -80.007),
    (0xece1_15f1_1dd5_40f5, [-0.622, 2.711, 37.520], -89.198),
    (0xece1_15f1_1dd5_40f5, [-1.262, 2.717, 37.520], -172.273),
    // Floor cleaner and bucket
    (0xa614_947d_9e2d_1477, [-0.051, 1.750, 36.770], -83.820),
    (0x8c4c_9d1d_b2e8_cb6a, [-2.596, 4.575, 36.760], 100.666),
];

const BAR_SET: &[Pose] = &[
    // Sun bar seats
    (0xde21_e1d2_51b5_d09b, [-120.437, 5.289, 39.760], -12.692),
    (0xde21_e1d2_51b5_d09b, [-120.659, 6.663, 39.760], -8.643),
    (0xde21_e1d2_51b5_d09b, [-120.818, 8.000, 39.760], -2.500),
    (0xde21_e1d2_51b5_d09b, [-120.853, 12.699, 39.760], -7.500),
    (0xde21_e1d2_51b5_d09b, [-120.664, 14.139, 39.760], 10.000),
    (0xde21_e1d2_51b5_d09b, [-120.458, 15.451, 39.760], 13.268),
    // Coolers under the counter
    (0x1867_364b_73ec_f974, [-124.350, 12.787, 39.770], -180.000),
    (0x1867_364b_73ec_f974, [-124.351, 11.545, 39.770], -180.000),
    (0x1867_364b_73ec_f974, [-124.352, 9.454, 39.770], -180.000),
    (0x1867_364b_73ec_f974, [-124.356, 8.203, 39.770], -180.000),
    // Taps, menus and cases
    (0x631a_ac60_9319_1ba7, [-121.928, 9.229, 40.770], -2.500),
    (0x631a_ac60_9319_1ba7, [-121.929, 11.735, 40.770], 2.500),
    (0x00d1_53cd_4ea9_6e7f, [-121.492, 8.346, 40.770], 138.108),
    (0x00d1_53cd_4ea9_6e7f, [-121.539, 14.157, 40.770], -156.892),
    (0x29c7_19ae_658d_1445, [-121.446, 7.589, 40.770], -75.000),
    (0xec24_5950_b44f_e539, [-121.462, 7.220, 40.760], 89.005),
    (0x29c7_19ae_658d_1445, [-121.446, 7.589, 41.040], -86.459),
    (0x29c7_19ae_658d_1445, [-121.466, 7.242, 41.030], 89.000),
    // Registers, glassware and shelf displays
    (0x2f2f_fa11_161e_d137, [-123.989, 8.839, 40.680], 179.983),
    (0x2f2f_fa11_161e_d137, [-123.996, 12.175, 40.680], 180.000),
    (0x0ac5_9e6e_83e6_a6e9, [-124.425, 11.306, 41.050], 0.000),
    (0xd588_fe8f_6cc2_d1f7, [-124.441, 10.824, 41.050], 0.000),
    (0x473e_c34a_a2c6_9bec, [-124.451, 10.050, 41.400], 0.000),
    (0x473e_c34a_a2c6_9bec, [-124.458, 9.214, 41.400], 0.000),
    (0xedb1_c2c2_40f2_0cc3, [-124.508, 9.144, 41.430], -87.958),
    (0xedb1_c2c2_40f2_0cc3, [-124.534, 10.052, 41.430], 90.000),
    (0xedb1_c2c2_40f2_0cc3, [-124.532, 11.024, 41.430], -88.079),
    (0x3c96_4361_3339_1438, [-124.606, 12.835, 41.050], 90.000),
    (0x3c96_4361_3339_1438, [-124.607, 8.156, 41.050], 90.000),
    (0x34a4_61ed_ce0b_3829, [-124.463, 11.669, 41.050], 0.001),
    (0x34a4_61ed_ce0b_3829, [-124.466, 12.042, 41.050], 0.000),
    // Six grouped displays in place of the fifty-one loose bottles on top.
    (0xedb1_c2c2_40f2_0cc3, [-124.530, 8.156, 41.875], 90.),
    (0xedb1_c2c2_40f2_0cc3, [-124.530, 9.144, 41.875], -90.),
    (0xedb1_c2c2_40f2_0cc3, [-124.530, 10.052, 41.875], 90.),
    (0xedb1_c2c2_40f2_0cc3, [-124.530, 11.024, 41.875], -90.),
    (0xedb1_c2c2_40f2_0cc3, [-124.530, 11.918, 41.875], 90.),
    (0xedb1_c2c2_40f2_0cc3, [-124.530, 12.835, 41.875], -90.),
];

fn bar_pose((model, [f, r, z], turn): Pose) -> Pose {
    // Leave the stools on the floor and just outside the walking lane.
    let stool = model == 0xde21_e1d2_51b5_d09b;
    let forward = if stool { 0.36 } else { super::BAR_FORWARD };
    let rise = if z > 40. { super::BAR_RISE } else { 0. };
    (model, [f + forward, r, z + rise], turn)
}

// The two side exits in the theatre shell look straight at the distant
// hull. The sailing shell projects about 1.4 m into the parked openings,
// hiding both bins and the doors. Fit to the inner face, mirrored at r=10.487.
// The two wall seams converge by 0.21 m per metre along the aisle.
// Turn both jambs and their hinge offsets 12 degrees inwards. Keeping
// them square buried the outer third of each forward leaf in the wall.
const THEATRE_SHELL: u64 = 0xb35f_d90f_3ca7_3e9d;
const PASSAGE_JAMB: u64 = 0x9825_dc6c_a951_3533;
const PASSAGE_LEAF: u64 = 0x8a23_2f1b_c22e_3149;
const THEATRE_DOORS: &[Pose] = &[
    (PASSAGE_JAMB, [26.050, 22.224, 33.760], -78.),
    (PASSAGE_LEAF, [27.028, 22.029, 33.760], -78.),
    (PASSAGE_LEAF, [25.072, 22.442, 33.760], 102.),
    (PASSAGE_JAMB, [26.050, -1.250, 33.760], 78.),
    (PASSAGE_LEAF, [25.077, -1.469, 33.760], 78.),
    (PASSAGE_LEAF, [27.032, -1.051, 33.760], -102.),
];

// Some loose props already belong to the sun deck and stair pages.
// Hold back items on counters unless the supporting shell has mounted.
fn service_areas(at: Stop, poses: &mut Vec<Pose>, fixed: &[super::Piece]) {
    let mounted = |key| fixed.iter().any(|p| p.model == key && p.handle != [0; 2]);
    if at == Stop::Outside(0) && mounted(THEATRE_SHELL) {
        // The bins share the door recesses. Only adjust the two original
        // survey points, once, when the shell is actually mounted.
        for (model, point, _) in poses.iter_mut() {
            if *model != 0x9b2e_fc7b_656f_08f5 { continue; }
            if *point == [23.993, -2.249, 33.770] { point[1] = -0.853; }
            if *point == [23.985, 23.221, 33.770] { point[1] = 21.825; }
        }
        // Load the two exits before the loose props on the shared page.
        for &p in THEATRE_DOORS.iter().rev() {
            if !poses.contains(&p) { poses.insert(0, p); }
        }
    }
    if matches!(at, Stop::Top | Stop::Outside(0)) && mounted(super::HELM_STAIRS) {
        for &p in HELM_SET {
            if !poses.contains(&p) { poses.push(p); }
        }
    }
    if matches!(at, Stop::Top | Stop::Outside(3)) && mounted(super::SUN_BAR) {
        for &original in BAR_SET {
            let shifted = bar_pose(original);
            if let Some(existing) = poses.iter_mut().find(|p| **p == original) {
                *existing = shifted;
            } else if !poses.contains(&shifted) {
                poses.push(shifted);
            }
        }
    }
}

const DOWNLIGHT: u64 = 0xa5f6_dad5_debd_5461;
const FLUSH: u64 = 0x5a00_a756_5e0a_1a01;
const EXIT: u64 = 0x0805_165c_169f_50b2;
const STRIP: u64 = 0x656e_f841_5d83_a04b;
const PLANT: u64 = 0x2d1a_bdbf_44d1_e8f3;
const LOUNGER: u64 = 0xcb73_3758_b3c8_018f;

// These poses are already in hull axes. The cabin fittings share
// the same forward-shaft correction as the carpet and columns.
// Keep the two doors across the walk clear. Only the side bays and
// the far ends of the corridors are closed.
const CABIN_TRIM: &[Pose] = &[
    (super::FRAME, [50.396, 7.997, 9.53], -180.),
    (super::FRAME, [50.397, 12.987, 9.53], -180.),
    (0x654b_5a61_7d77_50b2, [50.393, 8.992, 9.53], -180.),
    (0x654b_5a61_7d77_50b2, [50.396, 6.993, 9.53], 0.),
    (0x654b_5a61_7d77_50b2, [50.397, 13.991, 9.53], -180.),
    (0x654b_5a61_7d77_50b2, [50.400, 11.992, 9.53], 0.),
    (0x3d72_7d75_f39d_c4e2, [46.178, -2.644, 9.54], -90.),
    (0x0a99_4ffe_0492_2ca7, [48.177, -2.641, 9.54], -90.),
    (0x3d72_7d75_f39d_c4e2, [46.171, 23.602, 9.54], -90.),
    (0x0a99_4ffe_0492_2ca7, [48.176, 23.593, 9.54], -90.),
    (0xecc1_a378_994a_7051, [44.821, 10.454, 9.53], -90.),
    (0xb041_b8c9_6f06_cf1c, [45.908, 6.239, 11.03], 90.),
    (0xb041_b8c9_6f06_cf1c, [45.907, 14.738, 11.03], -90.),
    (0xf72a_1f7b_8b6d_4298, [45.949, 6.238, 11.34], 90.),
    (0xf72a_1f7b_8b6d_4298, [45.951, 14.747, 11.34], -90.),
];

// Fill the unlit gap between the two original room footprints. Keep
// these in hull axes rather than rotating the stair flight a second time.
const CAGE: u64 = 0xea4d_92ce_d72f_d6b2;
const STAIRS: &[Pose] = &[
    // Port-side landing and the passage bulkheads. The trolley sits
    // against the wall, leaving the straight route at r=3.5 clear.
    (PASSAGE_LEAF, [-97.542, 2.643, 6.53], 0.),
    (PASSAGE_LEAF, [-97.544, 4.642, 6.53], -180.),
    (PASSAGE_JAMB, [-97.554, 3.640, 6.53], 0.),
    // The exit portal (0xd622804619aa5576) is absent from the object
    // catalogue. Frame the leaves with the same two-metre passage jamb.
    (0x9825_dc6c_a951_3533, [-100.318, -6.676, 6.22], -90.),
    // The original exit portal supplies no movable leaves. Use the
    // matching paired doors from deck 4 at the surveyed threshold.
    (0x0a99_4ffe_0492_2ca7, [-99.319, -6.676, 6.22], -90.),
    (0x3d72_7d75_f39d_c4e2, [-101.317, -6.676, 6.22], -90.),
    (DOWNLIGHT, [-100.327, -5.472, 8.90], -90.),
    (0x145a_982b_5ae4_c33a, [-101.300, -4.622, 6.22], 170.),
    (0x145a_982b_5ae4_c33a, [-101.304, -5.138, 6.22], 130.),
    (CAGE, [-104.178, 4.366, 6.53], -95.001),
    (0x52b9_be80_771f_8edd, [-98.644, 2.545, 6.52], -179.999),
    (0x52b9_be80_771f_8edd, [-98.644, 4.750, 6.53], -0.001),
    (0x0a99_4ffe_0492_2ca7, [-118.448, 23.609, 9.54], -90.),
    (0x3d72_7d75_f39d_c4e2, [-120.447, 23.606, 9.54], -90.),
    (0x6889_3d0f_85a2_e0b3, [-120.600, 0.043, 9.53], -180.),
    (0x6889_3d0f_85a2_e0b3, [-120.602, 20.862, 9.53], -179.871),
    (0x2e83_8e84_4fa4_b41b, [-116.921, 22.816, 9.53], 1.704),
    // Deck 4. Use open frames where the passenger crosses the carpet.
    // Keep both lintels above standing clearance at the carpet seam.
    (super::FRAME, [-117.405, 6.133, 9.54], -90.),
    (super::FRAME, [-120.107, 6.133, 9.54], -90.),
    (super::FRAME, [-117.406, 14.706, 9.53], 90.),
    (super::FRAME, [-120.099, 14.702, 9.53], 90.),
    (0x7c36_445b_0c17_9f42, [-118.753, 6.163, 11.06], -180.),
    (0xb041_b8c9_6f06_cf1c, [-118.753, 6.163, 11.35], 90.),
    (0xf72a_1f7b_8b6d_4298, [-118.753, 6.163, 11.65], 90.),
    (0x7c36_445b_0c17_9f42, [-118.751, 14.672, 11.06], 0.),
    (0xb041_b8c9_6f06_cf1c, [-118.751, 14.672, 11.35], -90.),
    (0xf72a_1f7b_8b6d_4298, [-118.751, 14.672, 11.65], -90.),
    (DOWNLIGHT, [-121.759, 3.676, 12.23], 0.),
    (DOWNLIGHT, [-119.751, 3.677, 12.23], 0.),
    (DOWNLIGHT, [-120.006, -0.096, 12.30], 0.),
    (DOWNLIGHT, [-120.002, 1.425, 12.30], 0.),
    (DOWNLIGHT, [-120.000, -1.733, 12.30], 0.),
    (DOWNLIGHT, [-117.506, -1.739, 12.30], 0.),
    // Deck 3. The closed leaf is in a side bay. Keep both ends of the
    // stair lane open and the exit sign above the two-metre arch.
    // Sink the sill 2 cm so its collision does not compete with the
    // moving floor when the player stops in this doorway.
    (0x84d6_1947_5bb6_4c35, [-107.139, 2.295, 6.51], -90.),
    (0x84d6_1947_5bb6_4c35, [-102.772, 4.914, 6.53], -90.),
    (0x4f57_5737_4b22_7302, [-102.221, 4.922, 6.53], -90.),
    (0x9825_dc6c_a951_3533, [-100.327, 2.292, 6.53], -90.),
    (0x16ce_3210_a758_0e32, [-101.528, 2.448, 7.73], 90.),
    (0x7c36_445b_0c17_9f42, [-106.166, 2.449, 8.11], -180.),
    (0xab63_3631_2657_49f4, [-98.962, 2.444, 8.59], 90.),
    (0xc41a_4ad1_a0d0_3e60, [-103.123, 3.642, 9.20], -90.),
    // These fittings follow the stair and passage ceiling pitch.
    (0x3d60_1437_246c_5a59, [-111.857, 1.147, 10.68], -90.),
    (DOWNLIGHT, [-100.323, 0.842, 9.16], -90.),
    (DOWNLIGHT, [-100.326, -1.259, 9.04], -90.),
    (DOWNLIGHT, [-100.321, -3.362, 8.92], -90.),
    (0x079c_51c1_37f8_b7af, [-101.194, 0.837, 9.19], -90.),
    // Deck 4 exterior doors close the side of the lobby facing the water.
    // The open stair entrance and lift passage are separate openings.
    (0x0a99_4ffe_0492_2ca7, [-118.450, -2.635, 9.54], -90.),
    (0x3d72_7d75_f39d_c4e2, [-120.449, -2.638, 9.54], -90.),
    (EXIT, [-119.454, -2.480, 12.30], 0.),
    (0xd357_fffe_238b_d59c, [-116.272, 1.129, 9.53], 0.), // open frame
    (stretch::STAIR_DOOR, [-116.274, 0.581, 9.53], 0.),
    (0xede6_4ec7_06ba_e140, [-116.199, 1.866, 10.76], -180.),
    (0xede6_4ec7_06ba_e140, [-116.342, 1.873, 10.76], 0.),
    (0x60d7_42ee_603b_e8d5, [-108.191, 1.149, 9.20], -90.),
    (0x60d7_42ee_603b_e8d5, [-114.394, 1.144, 12.23], -90.),
    (0x60d7_42ee_603b_e8d5, [-118.760, -0.161, 12.30], -90.),
    (DOWNLIGHT, [-115.139, 1.147, 12.23], 0.),
    (DOWNLIGHT, [-115.753, 3.682, 12.23], 0.),
    (DOWNLIGHT, [-117.503, -0.104, 12.30], 0.),
    (DOWNLIGHT, [-117.509, 1.419, 12.30], 0.),
    (DOWNLIGHT, [-117.752, 3.679, 12.23], 0.),
    (DOWNLIGHT, [-107.323, 1.144, 9.23], 0.),
    (DOWNLIGHT, [-108.999, 1.148, 9.23], 0.),
    (STRIP, [-106.282, 3.598, 9.2], 0.),
    (STRIP, [-108.912, 3.599, 9.2], 0.),
    (0x2655_377d_496b_a328, [-108.114, 2.443, 7.85], -180.), // wall phone
    (0x079c_51c1_37f8_b7af, [-106.357, 0.460, 9.23], -90.), // camera
];

// Only dress the inactive lift bays. The forward car uses [43.949, 12.996]
// and the aft car uses [-121.983, 12.888] on this deck.
const FORWARD_LANDING: &[Pose] = &[
    (super::FRAME, [47.175, 6.220, 36.760], -90.),
    (super::LIFT_B, [43.945, 7.996, 36.76], -180.),
    (DOWNLIGHT, [44.562, 7.748, 39.46], 0.),
    (DOWNLIGHT, [44.560, 8.245, 39.46], 0.),
    (DOWNLIGHT, [44.566, 12.747, 39.46], 0.),
    (DOWNLIGHT, [44.564, 13.245, 39.46], 0.),
];

const LANDING: &[Pose] = &[
    (stretch::GLASS_LEFT, [-116.401, -4.955, 36.78], -90.),
    (stretch::GLASS_RIGHT, [-118.399, -4.957, 36.78], -90.),
    (0xecc1_a378_994a_7051, [-116.373, 10.412, 36.76], -90.),
    (super::FRAME, [-117.401, 6.111, 36.76], -90.),
    (super::FRAME, [-120.103, 6.111, 36.76], -90.),
    // Keep the unused stair bay closed. The passage runs through the
    // adjacent open frame, centred at -117.401.
    (0x302d_47a5_11ce_4919, [-119.101, 6.101, 36.76], -90.),
    (0x302d_47a5_11ce_4919, [-121.107, 6.111, 36.76], 90.),
    (EXIT, [-120.103, 6.266, 39.46], 0.),
    (DOWNLIGHT, [-116.501, 10.395, 39.46], 0.),
    (DOWNLIGHT, [-121.006, 10.390, 39.46], 0.),
    (0x7d06_1fd9_7f4c_7b28, [-34.447, -3.020, 37.96], -90.474),
    (0x7d06_1fd9_7f4c_7b28, [-51.447, -3.020, 37.96], -90.478),
    (0x7d06_1fd9_7f4c_7b28, [-68.446, -3.020, 37.96], -90.474),
    (super::LIFT_B, [-121.987, 7.889, 36.76], -180.),
    (super::LIFT_B, [-115.533, 12.889, 36.76], 0.),
    (super::LIFT_A, [-115.527, 7.887, 36.76], 0.),
    (EXIT, [-117.405, -4.799, 39.54], 0.),
    (EXIT, [-117.400, 6.267, 39.46], 0.),
    (EXIT, [-117.407, 14.55, 39.46], -180.),
    (EXIT, [-117.402, 25.616, 39.54], -180.),
    (DOWNLIGHT, [-117.422, -3.511, 39.54], -90.),
    (DOWNLIGHT, [-117.423, -1.275, 39.54], -90.),
    (DOWNLIGHT, [-117.425, 1.231, 39.54], -90.),
    (DOWNLIGHT, [-117.749, 3.689, 39.46], -90.),
    (DOWNLIGHT, [-117.416, 5.515, 39.22], -90.),
    (FLUSH, [-117.956, 7.244, 39.71], -90.),
    (FLUSH, [-118.440, 9.340, 39.71], -90.),
    (FLUSH, [-119.067, 11.444, 39.71], -90.),
    (FLUSH, [-119.551, 13.541, 39.71], -90.),
    (DOWNLIGHT, [-121.417, 12.643, 39.46], 0.),
    (DOWNLIGHT, [-121.418, 13.141, 39.46], 0.),
];

// Single loungers near the surveyed stacks on the bends. Align the
// seats along each rail and inset them to stay on the measured floor.
// Only the inboard recess is wide enough for the planter.
const AFT_BAYS: &[Pose] = &[
    (LOUNGER, [-97.85, -9.70, 36.77], 180.),
    (LOUNGER, [-91.104, -9.70, 36.77], 180.),
    (LOUNGER, [-87.268, -9.15, 36.77], 180.),
    (LOUNGER, [-84.7, -8.70, 36.77], 180.),
    (PLANT, [-80.8, -2.15, 36.76], -90.),
    // The paired sunbeds face across the ship. Inset the fronds by
    // 11 cm to leave them clear of the railing on the moving deck.
    (LOUNGER, [-73.133, -6.796, 36.77], 90.),
    (LOUNGER, [-72.243, -6.796, 36.77], 90.),
    (PLANT, [-61.936, -6.435, 36.76], 0.),
    (PLANT, [-57.825, -6.429, 36.76], 180.),
    (LOUNGER, [-90.176, 30.33, 36.77], 180.),
    (LOUNGER, [-86.604, 30.10, 36.77], 180.),
    (LOUNGER, [-71.944, 27.277, 36.77], 180.),
];

// Each daybed and its two side tables sit inside the wooden rails.
// The frame handles gate these furnishings, even when a model is late.
const DAYBED: u64 = 0x5e6b_129d_a19e_279c;
const TABLE: u64 = 0x0408_0749_2a98_2e97;
const PENDANT: u64 = 0xba19_1035_2291_6ae5;
const CABANAS: [[Pose; 4]; 3] = [
    [
        (DAYBED, [-68.400, -6.791, 36.77], 90.100),
        (TABLE, [-67.143, -6.889, 36.76], 90.),
        (TABLE, [-69.678, -6.883, 36.76], 90.),
        (PENDANT, [-68.448, -6.467, 39.64], 90.),
    ],
    [
        (DAYBED, [-51.411, -6.788, 36.76], 90.136),
        (TABLE, [-50.153, -6.886, 36.76], 90.),
        (TABLE, [-52.691, -6.890, 36.76], 90.),
        (PENDANT, [-51.449, -6.467, 39.64], 90.),
    ],
    [
        (DAYBED, [-34.576, -6.785, 36.76], 90.269),
        (TABLE, [-33.319, -6.883, 36.76], 90.),
        (TABLE, [-35.793, -6.883, 36.76], 90.034),
        (PENDANT, [-34.450, -6.467, 39.64], 90.),
    ],
];

fn promenade(poses: &mut Vec<Pose>, cursor: usize, ahead: f32, canopies: &[super::Piece]) {
    // The long axis is local X on the planter and Y on the seat.
    // Offset the reversed seats to account for the off-centre pivot.
    poses.extend_from_slice(&[
        (PLANT, [-20.7, -6.75, 36.76], 90.),
        (LOUNGER, [-23., -6.75, 36.77], 0.),
        (LOUNGER, [-25.5, -6.75, 36.77], 0.),
        (PLANT, [-28.4, -6.75, 36.76], 90.),
        // Only the wider port recesses clear both the stripe and the wall.
        // Leave the entrance at f=-44.5 open to the cross passage.
        (LOUNGER, [-46.5, -2.55, 36.77], 0.),
        (PLANT, [-59.7, -2.63, 36.76], 90.),
    ]);
    for shift in [0., -17., -34.] {
        poses.push((PLANT, [-20.7 + shift, 27.6, 36.76], -90.));
        poses.push((LOUNGER, [-23.5 + shift, 27.6, 36.77], 180.));
        poses.push((LOUNGER, [-26. + shift, 27.6, 36.77], 180.));
        poses.push((PLANT, [-28.4 + shift, 27.6, 36.76], -90.));
    }
    for bay in &CABANAS {
        if canopies.iter().any(|part| part.model == super::CANOPY && part.handle != [0; 2]
            && (part.loc[0] - bay[0].1[0]).abs() < 0.25) {
            poses.extend_from_slice(bay);
        }
    }
    poses.extend_from_slice(AFT_BAYS);
    poses.extend_from_slice(LANDING);
    // On a return by lift, prioritise the open doorway over the helm.
    poses[cursor..].sort_by(|a, b| (a.1[0] - ahead).abs().total_cmp(&(b.1[0] - ahead).abs()));
}
