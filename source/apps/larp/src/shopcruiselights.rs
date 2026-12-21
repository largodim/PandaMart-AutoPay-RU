//! The copied interiors have no native lighting. Keep each light fixed to
//! the surveyed ceiling while the player walks and the ship turns.
use super::super::stretch::Walk;
use super::{PLATE_TOP, call, car, deck, f, place, walkway};
use crate::modaddr::Addr;

// Ship coordinates from instances.tsv, bottom of deck 3 to the lift lobby.
// Sample representative fixtures only. The stair flight uses up to
// three lamps. A fourth lights the far end of deck 3 at the exit.
const CEILING: [[f32; 3]; 9] = [
    [-100.323, 0.842, 9.160],
    [-103.653, 3.597, 9.200],
    [-106.282, 3.598, 9.200],
    [-108.999, 1.148, 9.230],
    [-111.857, 1.147, 10.680], // sloped stair light
    [-115.139, 1.147, 12.230],
    [-117.752, 3.679, 12.230],
    [-117.949, 7.273, 12.480],
    [-119.072, 11.466, 12.480],
];

// The top landing is inside the funnel despite being part of the
// exterior walk. Keep lights below its ceiling, away from the sun deck.
const LANDING: [[f32; 3]; 5] = [
    [-117.422, -3.511, 39.54],
    [-117.425, 1.231, 39.54],
    [-117.416, 5.515, 39.22],
    [-118.440, 9.340, 39.71],
    [-119.551, 13.541, 39.71],
];

// Paired recessed spots share one emitter above each forward door.
// The lower assembly uses the rotated cabin room, not aft-lobby axes.
const FORE_UPPER: [[f32; 3]; 2] = [
    [44.561, 7.997, 39.46],
    [44.565, 12.996, 39.46],
];
const FORE_LOWER: [[f32; 3]; 4] = [
    [47.168, 6.346, 12.23],
    [47.328, 11.542, 12.48],
    [45.658, 10.488, 12.23],
    [47.174, 14.637, 12.23],
];

// Hull yaw changes every frame. Preserve the two other axes of
// fixtures on the sloping deck 3 ceiling and stair flight. The same
// models on the level landings must stay flat.
fn fixture_tilt(model: u64, at: [f32; 3]) -> [f32; 2] {
    let [x, _, z] = at;
    match model {
        // This fitting spans the flight along local X. With a negative
        // roll its collision fell towards the upper landing, down to
        // 1.40 m above the stairs at F -112.88 during a turn.
        0x3d60_1437_246c_5a59 if at == CEILING[4] => [0., 37.8616_f32.to_radians()],
        0xa5f6_dad5_debd_5461 if (x + 100.323).abs() < 0.01 && (8.9..9.2).contains(&z) =>
            [3.60415_f32.to_radians(), 0.],
        0x079c_51c1_37f8_b7af if at == [-101.194, 0.837, 9.19] => [3.20016_f32.to_radians(), 0.],
        _ => [0.; 2],
    }
}

// SET_ROTATION order 2 applies yaw first. Compose the slope in
// the ship frame before turning it with the hull, then decompose
// Rz(yaw) Rx(pitch) Ry(roll) for the native Ry Rx Rz order. The
// native pitch sign is opposite the matrix convention. Changing it
// alone left the heading 9.174 degrees off at 148.28. Apply the
// fixture slope before computing all three native angles.
pub(in crate::shoprooms) fn rotation(model: u64, at: [f32; 3], yaw: f32) -> [f32; 3] {
    let [pitch, roll] = fixture_tilt(model, at);
    if pitch == 0. && roll == 0. { return [0., 0., yaw]; }
    let (sx, cx) = pitch.sin_cos();
    let (sy, cy) = roll.sin_cos();
    let (sz, cz) = yaw.sin_cos();
    // The long stair fixture carries collision along its local X axis.
    // Its underside was level at anchor and sloped down towards the
    // upper landing in a turn. Keep the local incline constant instead
    // of mixing it into pitch. Undo the projected heading compression.
    if roll != 0. {
        return [0., -roll, sz.atan2(cy * cz)];
    }
    [
        -(cz * sx * cy - sz * sy).clamp(-1., 1.).asin(),
        (cz * sy + sz * sx * cy).atan2(cx * cy),
        (sz * cy + cz * sx * sy).atan2(cz * cx),
    ]
}

fn fade(distance: f32, full: f32, end: f32) -> f32 {
    let t = ((end - distance) / (end - full)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn lamps(walk: Walk, mut emit: impl FnMut([f32; 3], f32, f32)) {
    let floor = walk.z + PLATE_TOP;
    if walk.support.is_none() {
        // The cabin corridor and the separate, vertically stacked copies.
        if walk.enclosed {
            for ahead in [-4., 0., 4.] {
                emit([walk.offset[0] + ahead, walk.offset[1], floor + 2.35], 7., 160.);
            }
        }
        return;
    }

    let [x, y] = walkway::add(walk.offset, walk.step);
    // The model's origin is the threshold. Light the cabin before it moves
    // and until the passenger has stepped out, including at the open deck.
    let mut cabin = 0.;
    if let Some((_, z)) = walk.car {
        let [a, b, _] = if x > 0. { car::FORE_DOOR } else { car::DOOR };
        let center = a - 1.22;
        cabin = fade((x - center).hypot(y - b), 0.7, 2.3);
        if cabin > 0. {
            emit([center, b, z + 2.1], 3.5, 140. * cabin);
        }
    }
    if cabin >= 1. {
        return;
    }
    // Keep some light on the far end of the passage, even when
    // facing away from the stairs. The twin doors are outside the
    // support grid, so the player can never reach these fixtures.
    if walk.enclosed && (x + 100.32).abs() < 3.5 && floor < 7. {
        let end = fade((x + 100.32).hypot(y + 1.26), 2.1, 4.5);
        if end > 0. { emit([-100.326, -1.259, 8.74], 5.8, 106. * end); }
    }
    let fixtures = if walk.enclosed && x > 0. {
        &FORE_LOWER[..]
    } else if walk.enclosed {
        &CEILING[..]
    } else if walk.car.is_some() && (floor - super::PROMENADE_Z).abs() < 0.1 && (x - 45.).abs() < 6. {
        &FORE_UPPER[..]
    } else if walk.car.is_some() && (floor - super::PROMENADE_Z).abs() < 0.1 && (x + 118.).abs() < 6. {
        &LANDING[..]
    } else {
        return;
    };
    // Fade at the edge of each light's influence instead of swapping
    // sources abruptly when crossing the landing or changing floors.
    for &[a, b, z] in fixtures {
        let distance = ((x - a).powi(2) + (y - b).powi(2) + (floor + 2.7 - z).powi(2)).sqrt();
        // The approach is visible from the end of deck 3. Let the two
        // strip lights fade past the corner rather than going out just
        // behind the player. Keep the original falloff toward the stairs.
        let approach = [a, b, z] == CEILING[1] || [a, b, z] == CEILING[2];
        let near = fade(distance, 2.5, 4.3);
        let power = if approach && x > a {
            near + (fade(distance, 5.8, 9.) - near) * (1. - fade(x - a, 0., 2.))
        } else if [a, b, z] == CEILING[4] {
            // The middle of the flight is visible from both doorways.
            // Keep the sloped lamp at half power as the player leaves
            // the stairs, then fade it around the corridor corners.
            near + (1. - near) * 0.5 * fade(distance, 5.1, 6.4)
        } else {
            near
        } * (1. - cabin);
        if power > 0. {
            // The recessed trim hangs below both the sloped ceiling and
            // the upper lift soffit. Allow a frame of motion at each.
            let low = [a, b, z] == CEILING[4] || [a, b, z] == LANDING[3] || [a, b, z] == LANDING[4];
            let drop = if low { 0.65 } else { 0.30 };
            emit([a, b, z - drop], 6., 160. * power);
        }
    }
}

// The blue lobby lights must reach the carpet, 2.26 m below the lamps.
// Keep the original short throw above the outdoor track and blend out
// on the approach to each car. Both levels have warm number lights.
const LOWER_ACCENT: (f32, f32, f32) = (0.44, 4.35, 18_000.);
const COOL_TRIM: [u64; 3] = [8, 86, 255];
const TRACK_ACCENT: (f32, f32, f32) = (0.08, 1.75, 18.);
const CABIN_SPOTS: [[f32; 2]; 2] = [[47.024, 9.439], [47.328, 11.542]];
// The two ceiling lamps are staggered. Keep the lower pair on the
// runner, clear of the guests along the sides. The 36k trial already
// showed a hot spot at the edge of the carpet.
const FORE_RUNNER: f32 = 47.304;
const CARPET_POWER: f32 = 24_000.;

// Keep the soft bounced light low and local. Raising the ceiling
// intensity alone washes out the ceiling before the carpet is visible.
// Fade away from nearby feet instead of casting light through the player.
fn carpet([x,y]: [f32; 2], [a,b]: [f32; 2], power: f32,
    emit: &mut impl FnMut([f32; 3], [u64; 3], f32, f32)) {
    let fraction = 1. - fade((x-a).hypot(y-b), 0.48, 1.18);
    if fraction > 0. {
        emit([a, b, car::HEIGHT + 0.92], [62, 115, 255], 2.15, power * fraction);
    }
}

fn lobby(walk: Walk, mut emit: impl FnMut([f32; 3], [u64; 3], f32, f32)) {
    if walk.riding || walk.support.is_none() || walk.car.is_none() { return; }
    let floor = walk.z + PLATE_TOP;
    let [x, y] = walkway::add(walk.offset, walk.step);
    let (ceiling, tint) = if walk.enclosed && (floor - car::HEIGHT).abs() < 0.1 {
        (12.23, COOL_TRIM)
    } else if !walk.enclosed && (floor - super::PROMENADE_Z).abs() < 0.1 {
        (39.46, [255, 24, 180])
    } else {
        return;
    };
    // The forward cabin lobby has the same blue ceiling recess and
    // two illuminated numbers. Positions include the shaft correction.
    if x > 0. {
        let reach = fade((x - FORE_RUNNER).hypot(y - 10.496), 3.5, 6.) * fade(-x, -44.5, -43.6);
        if reach <= 0. { return; }
        let (spots, doors, (drop, range, intensity)) = if walk.enclosed {
            (CABIN_SPOTS, [[45.015, 10.557], [49.507, 10.554]], LOWER_ACCENT)
        } else {
            ([[47.026, 9.448], [47.330, 11.551]], [[45.014, 10.557], [49.509, 10.564]], TRACK_ACCENT)
        };
        for [a, b] in spots {
            emit([a, b, ceiling - drop], tint, range, intensity * reach);
            if walk.enclosed { carpet([x,y], [FORE_RUNNER,b], CARPET_POWER * reach, &mut emit); }
        }
        for [a, b] in doors {
            emit([a, b, ceiling - 0.35], [255, 220, 178], 2.55, 38. * reach);
        }
        return;
    }
    let reach = fade((x + 118.75).hypot(y - 10.4), 3.6, 6.) * fade(-x, 121.4, 122.8);
    if reach <= 0. { return; }
    for [a, b] in [[-118.44, 9.34], [-119.07, 11.44]] {
        let (drop, range, intensity) = if walk.enclosed { LOWER_ACCENT } else { TRACK_ACCENT };
        emit([a, b, ceiling - drop], tint, range, intensity * reach);
        if walk.enclosed { carpet([x,y], [a,b], CARPET_POWER * reach, &mut emit); }
    }
    for [a, b] in [[-116.501, 10.395], [-121.006, 10.390]] {
        emit([a, b, ceiling - 0.35], [255, 220, 178], 2.55, 38. * reach);
    }
}

/// # Safety
/// Called from the rig on the game's script thread. The game clears the
/// temporary lights each frame, so none survive leaving the ship.
pub(in crate::shoprooms) unsafe fn draw(
    image: usize, boat: [f32; 3], heading: f32, walk: Walk,
    comparison: &mut Option<(&'static str, bool)>,
) {
    const DRAW_LIGHT_WITH_RANGE: Addr = Addr(0x3c0_7a90);
    let light = image + DRAW_LIGHT_WITH_RANGE;
    if light == 0 {
        return;
    }
    let mut emit = |[a, b, z]: [f32; 3], [red, green, blue]: [u64; 3], range, intensity| {
        let q = place(deck::world(boat, heading, [a, b], z));
        // SAFETY: invoked synchronously on the rig's script thread.
        unsafe { call(light, &[q[0], q[1], red, green, blue, f(range), f(intensity)]) };
    };
    // Only the private cabinlight step requests this controlled comparison.
    // Compare one unobstructed lamp with no script lamps at the same spot.
    if let Some((mode, first)) = *comparison {
        let [x, y] = walkway::add(walk.offset, walk.step);
        if walk.enclosed && !walk.riding && (x - 47.3).abs() < 1. && (y - 13.).abs() < 0.8 {
            // Point the same lens at the floor and ceiling. A mid-air
            // lamp alone cannot distinguish falloff from a missing draw.
            let point = match mode {
                "ceiling" => [47.024, 9.439, 12.36],
                "carpet" => [FORE_RUNNER, 9.45, car::HEIGHT + 0.17],
                _ => [CABIN_SPOTS[0][0], CABIN_SPOTS[0][1], 12.23 - LOWER_ACCENT.0],
            };
            match mode {
                // Sample the actual pair at the normal height and range.
                "blue" | "medium" | "strong" | "wash" => {
                    let power = match mode {
                        "blue" => 3_000.,
                        "medium" => 12_000.,
                        "strong" => 36_000.,
                        _ => 96_000.,
                    };
                    for [a,b] in CABIN_SPOTS {
                        emit([a, b, point[2]], COOL_TRIM, LOWER_ACCENT.1, LOWER_ACCENT.2);
                        carpet([x,y], [FORE_RUNNER,b], power, &mut emit);
                    }
                }
                "ceiling" | "carpet" => emit(point, [0, 0, 255], 1.75, 18.),
                _ => {}
            }
            if first {
                let q = deck::world(boat, heading, [point[0], point[1]], point[2]);
                tracing::info!("cruise lamp: {mode} at {q:.3?} for [{x:.2}, {y:.2}]");
                *comparison = (mode != "normal").then_some((mode, false));
            }
            if mode != "normal" { return; }
        }
    }
    lamps(walk, |point, range, intensity| {
        let passage = walk.enclosed && !walk.riding && range > 4.
            && (-108.0..-96.0).contains(&point[0]);
        let tint = if passage {
            [120, 168, 255]
        } else if walk.enclosed && !walk.riding && range > 4. {
            [175, 206, 255]
        } else if point[0] < -115. && point[1] >= 7. && !walk.riding && range > 4. {
            [200, 218, 255]
        } else {
            [255, 239, 220]
        };
        // The distant wall between the stair and outdoor portal has
        // little ambient light at sea. Keep these lamps off the car.
        let gain = if passage { 1.8 } else { 1. };
        emit(point, tint, range, intensity * gain);
    });
    lobby(walk, emit);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn passenger(x: f32, y: f32, floor: f32) -> Walk {
        Walk {
            offset: [-119., 11.5],
            step: [x + 119., y - 11.5],
            z: floor - PLATE_TOP,
            enclosed: true,
            support: Some([1, 1]),
            followers: [[0; 2]; 4],
            rise: 0.,
            car: Some(([2, 2], car::HEIGHT)),
            riding: false,
        }
    }

    fn sample(walk: Walk) -> Vec<([f32; 3], f32)> {
        let mut result = vec![];
        lamps(walk, |point, _, intensity| result.push((point, intensity)));
        result
    }

    #[test]
    fn inclined_fixtures_follow_the_surveyed_basis_only_on_the_sloped_ceiling() {
        let spot = 0xa5f6_dad5_debd_5461;
        assert_eq!(fixture_tilt(spot, CEILING[3]), [0.; 2]);
        assert_eq!(fixture_tilt(spot, [-100.323, 0.842, 39.46]), [0.; 2]);
        assert_eq!(fixture_tilt(0x079c_51c1_37f8_b7af, [-106.357, 0.460, 9.23]), [0.; 2]);
        let [pitch, roll] = fixture_tilt(0x3d60_1437_246c_5a59, CEILING[4]);
        assert_eq!(pitch, 0.);
        assert!((roll.sin() - 0.613756).abs() < 0.00001);
        // Follow the rise of the measured treads towards negative F.
        let z = |f| super::super::walkway::height(super::super::levels::Stop::Lobby, [f, 1.125]);
        let rise = z(-112.5) - z(-111.5);
        assert!((roll.tan() - rise).abs() < 0.03);
        for xyz in [CEILING[0], [-100.326, -1.259, 9.04], [-100.321, -3.362, 8.92]] {
            assert!((fixture_tilt(spot, xyz)[0].sin() - 0.062863).abs() < 0.00001);
        }
    }

    #[test]
    fn turning_preserves_the_inclined_light_axes_and_heading() {
        for (key, at) in [(0x3d60_1437_246c_5a59, CEILING[4]), (0xa5f6_dad5_debd_5461, CEILING[0])] {
            let [pitch, roll] = fixture_tilt(key, at);
            for degrees in [0., 58.280_f32, 59.809, 90., 143., 179., 237., 270., 333.] {
                let angle = degrees.to_radians();
                let [x,y,z] = rotation(key, at, angle);
                let (sx,cx) = (-x).sin_cos();
                let (sy,cy) = y.sin_cos();
                let (sz,cz) = z.sin_cos();
                if roll != 0. {
                    assert_eq!(x, 0.);
                    assert!((-sy - 0.613756).abs() < 1e-5);
                    // At the uphill end the stair rises roughly 0.95 m
                    // in 1.2 m of travel, irrespective of the hull yaw.
                    assert!((-1.2 * y.tan() - 0.95).abs() < 0.03);
                } else {
                    let right_z = sy * -cz + cy * sx * sz;
                    let forward_z = sy * sz + cy * sx * cz;
                    assert!(right_z.abs() < 1e-5);
                    assert!((forward_z - pitch.sin()).abs() < 1e-5);
                }
                let actual = (cy * sz - sy * sx * cz).atan2(cx * cz);
                assert!((actual - angle).cos() > 0.999999);
            }
        }
    }

    #[test]
    fn forward_light_tracks_the_car_but_not_the_landing() {
        for z in [car::HEIGHT, 23., super::super::PROMENADE_Z] {
            let mut walk = passenger(42.62, 13., z);
            walk.car = Some(([3, 3], z));
            walk.riding = true;
            let lit = sample(walk);
            assert_eq!(lit.len(), 1);
            assert_eq!(lit[0].0[2], z + 2.1);
        }
        assert!(!sample(passenger(47.304, 4.5, car::HEIGHT)).is_empty());
    }

    #[test]
    fn both_passage_strips_are_still_lit_at_the_corner() {
        let light = sample(passenger(-100.5, -0.5, 6.53));
        for [x, y, _] in [CEILING[1], CEILING[2]] {
            assert!(light.iter().any(|(p, intensity)| p[0] == x && p[1] == y && *intensity > 40.));
        }
        assert!(light.len() <= 4);
    }

    #[test]
    fn stair_light_is_visible_from_both_doorways_but_stays_out_of_the_lobby() {
        let power = |x, y, floor| {
            let lights = sample(passenger(x, y, floor));
            assert!(lights.len() <= 4);
            lights.into_iter().find(|(p, _)| p[0] == CEILING[4][0]).map_or(0., |(_, power)| power)
        };
        for (x, y, floor) in [(-107.12, 2.13, 6.53), (-116.21, 1.20, 9.53)] {
            assert!((76.0..=85.).contains(&power(x, y, floor)));
        }
        assert_eq!(power(-112., 1.125, 7.93), 160.);
        assert_eq!(power(-119., 9., 9.53), 0.);
        assert_eq!(power(-104., 3.5, 6.53), 0.);
    }

    #[test]
    fn lights_stay_on_the_same_fixtures_across_the_stairs() {
        let mut walk = passenger(-112., 1.125, 7.93);
        let before = sample(walk);
        assert!(before.iter().any(|(p, _)| p[0] == CEILING[4][0] && p[2] <= CEILING[4][2] - 0.6));
        walk.offset = [-100.5, -0.5];
        walk.step = [-11.5, 1.625];
        assert_eq!(before, sample(walk));
        for i in 0..=160 {
            let x = -116. + i as f32 * 0.05;
            let floor = walkway::height(super::super::levels::Stop::Lobby, [x, 1.125]);
            let lit = sample(passenger(x, 1.125, floor));
            assert!((1..=3).contains(&lit.len()));
            assert!(lit.iter().map(|p| p.1).sum::<f32>() > 120.);
        }
    }

    #[test]
    fn each_lobby_has_its_own_accent_and_the_lift_has_none() {
        let mut walk = passenger(-119., 10., car::HEIGHT);
        let colours = |w| {
            let mut lit = vec![];
            lobby(w, |point, rgb, range, power| {
                let height = point[2] - (w.z + PLATE_TOP);
                if rgb == [62, 115, 255] {
                    assert!(w.enclosed && (height - 0.92).abs() < 0.01);
                    assert!(range < 2.2 && power > 0. && power <= CARPET_POWER);
                    return;
                }
                assert!(height > 2.2 && power > 0.);
                if w.enclosed && rgb == COOL_TRIM {
                    assert!(range > height && range < 4.5 && power <= LOWER_ACCENT.2);
                } else {
                    assert!(range < 2.6 && power < 40.);
                }
                lit.push(rgb);
            });
            lit
        };
        assert_eq!(colours(walk)[0], COOL_TRIM);
        let mut forward = passenger(47.304, 10.496, car::HEIGHT);
        forward.car = walk.car;
        assert_eq!(colours(forward), colours(walk));
        forward.riding = true;
        assert!(colours(forward).is_empty());
        assert!(colours(passenger(42.62, 13., car::HEIGHT)).is_empty());
        walk.enclosed = false;
        walk.z = super::super::PROMENADE_Z - PLATE_TOP;
        let top = colours(walk);
        assert_eq!(top[0], [255, 24, 180]);
        assert_eq!(top.len(), 4);
        forward.riding = false;
        forward.enclosed = false;
        forward.z = walk.z;
        assert_eq!(colours(forward), top);
        assert!(sample(walk).iter().all(|(p, _)| p[2] < 39.1));
        walk.riding = true;
        assert!(colours(walk).is_empty());
        walk.riding = false;
        walk.step = [0., -15.];
        assert!(colours(walk).is_empty());
    }

    #[test]
    fn forward_carpet_follows_runner_without_moving_the_ceiling_spots() {
        let mut lamps = vec![];
        let mut floor = vec![];
        lobby(passenger(FORE_RUNNER, 13., car::HEIGHT), |[x,y,_], rgb, _, power| {
            if rgb == COOL_TRIM { lamps.push([x,y]); }
            if rgb == [62, 115, 255] {
                assert_eq!(power, CARPET_POWER);
                floor.push([x,y]);
            }
        });
        assert_eq!(lamps, CABIN_SPOTS);
        assert_eq!(floor, CABIN_SPOTS.map(|[_,y]| [FORE_RUNNER,y]));
    }

    #[test]
    fn low_lights_fade_out_at_the_passengers_feet() {
        let mut previous = 0.;
        for i in 0..=30 {
            let x = i as f32 * 0.05;
            let mut value = 0.;
            carpet([x, 0.], [0., 0.], 1., &mut |_, _, _, power| value = power);
            if x < 0.48 { assert_eq!(value, 0.); }
            assert!(value >= previous && value - previous < 0.11);
            previous = value;
        }
        assert_eq!(previous, 1.);
    }

    #[test]
    fn doorway_fades_into_one_moving_cabin_light() {
        let mut previous = 0.;
        for i in 0..=120 {
            let x = -120.8 - i as f32 * 0.02;
            let lit = sample(passenger(x, 13., car::HEIGHT));
            assert!((1..=3).contains(&lit.len()));
            let power = lit.iter().find(|(p, _)| p[0] < -122.).map_or(0., |p| p.1);
            assert!(power >= previous && power - previous < 3.);
            previous = power;
        }
        assert_eq!(previous, 140.);
        for z in [car::HEIGHT, 22., super::super::PROMENADE_Z] {
            let mut walk = passenger(-123.2, 13., z);
            walk.car = Some(([2, 2], z));
            walk.riding = true;
            let lit = sample(walk);
            assert_eq!(lit.len(), 1);
            assert_eq!(lit[0].0[2], z + 2.1);
        }
        let mut top = passenger(-119., 13., super::super::PROMENADE_Z);
        top.enclosed = false;
        assert!(!sample(top).is_empty());
        for i in 0..=140 {
            top.step = [1.5, i as f32 * 0.1 - 16.];
            assert!((1..=3).contains(&sample(top).len()));
        }
        top.step = [28., -18.5];
        assert!(sample(top).is_empty());
    }
}
