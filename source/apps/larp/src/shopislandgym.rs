//! Panda Key's outdoor gym. The ordinary room maker publishes these
//! stations to the same game exercises and lift controls as the home gyms.
use super::{
    Extra, GYM_PIECES, Rooms, air, dist, gym_ready, mm3, set_site, set_site_extras, site_made,
};
use crate::{modsave, shopisland};
use std::sync::Mutex;

type Point = [f32; 3];

// The cleared ground west of the terrace measured 3.1 to 3.3 m in
// IslandScout 095108. Leave the south side open for the swing approaches.
const CENTRE: Point = [-7653.20, -5608.85, 3.2];
const STATIONS: [[f32; 2]; GYM_PIECES.len()] = [
    [-7654.75, -5610.35], // 35 lb
    [-7651.65, -5610.35], // 53 lb
    [-7651.65, -5607.35], // treadmill
    [-7656.25, -5607.35], // bench, with space to mount the treadmill from the west
];
const BAR: &str = "prop_am_barbell_benchpress_castiron_01a";
pub(super) const PIECES: usize = STATIONS.len() + 1;

pub(crate) fn available() -> bool {
    gym_ready()
}

fn layout(mut ground: impl FnMut(Point) -> Option<f32>) -> Option<Vec<Extra>> {
    let mut pieces = Vec::with_capacity(PIECES);
    for (name, [x, y]) in GYM_PIECES.into_iter().zip(STATIONS) {
        let z = ground([x, y, 10.])?;
        if !(2.65..=3.65).contains(&z) {
            return None;
        }
        // Match the home stations' 10 cm clearance before ground placement.
        pieces.push(Extra {
            model: mm3(name),
            at: [x, y, z + 0.10],
            heading: 0.,
            nosnap: false,
            tilt: 0.,
        });
    }
    // gymmotion pairs the separate weight with the bench's requested
    // position. Only the bench snaps down, leaving the bar on its supports.
    let [x, y, z] = pieces[3].at;
    pieces.push(Extra {
        model: mm3(BAR),
        at: [x + 0.03, y + 0.57, z + 0.86],
        heading: 0.,
        nosnap: true,
        tilt: 0.,
    });
    Some(pieces)
}

fn nearby(pos: Point, interior: bool, loaded: bool) -> bool {
    !interior && dist(pos, CENTRE) < if loaded { 28. } else { 25. }
}

struct Display {
    generation: Option<u64>,
    made: usize,
    retry: u64,
}

static DISPLAY: Mutex<Display> = Mutex::new(Display {
    generation: None,
    made: 0,
    retry: 0,
});

/// # Safety
/// Called on the room maker's script thread with the current world position.
pub(super) unsafe fn tick(image: usize, pos: Point, rooms: &Rooms, now: u64) {
    let Ok(mut display) = DISPLAY.try_lock() else {
        return;
    };
    let loaded = display.generation.is_some();
    let wanted = nearby(pos, rooms.island.interior, loaded)
        && available()
        && modsave::ready()
        && shopisland::has(shopisland::GYM);
    let generation = modsave::generation();
    if loaded && (!wanted || display.generation != Some(generation)) {
        set_site_extras(shopisland::GYM, Vec::new());
        set_site(shopisland::GYM, CENTRE, 0.);
        display.generation = None;
        display.made = 0;
        display.retry = 0;
        tracing::info!("island gym: equipment retired");
        return;
    }
    if !wanted {
        return;
    }
    if !loaded {
        if now < display.retry {
            return;
        }
        // Sample only on arrival. A missing collision tile delays the whole
        // set so the bar cannot float above a bench on unloaded terrain.
        // SAFETY: ground uses the same native on this script thread.
        let Some(pieces) = layout(|p| unsafe { air::ground(image, p) }) else {
            display.retry = now + 500;
            return;
        };
        set_site_extras(shopisland::GYM, pieces);
        set_site(shopisland::GYM, CENTRE, 30.);
        display.generation = Some(generation);
        tracing::info!("island gym: {PIECES} pieces requested");
    }
    let made = site_made(shopisland::GYM);
    if made != display.made {
        display.made = made;
        tracing::info!("island gym: {made}/{PIECES} pieces present");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_native_stations_fit_with_room_for_both_swings() {
        let pieces = layout(|_| Some(3.2)).unwrap();
        assert_eq!(pieces.len(), PIECES);
        assert_eq!(PIECES, 5);
        for (i, station) in pieces[..4].iter().enumerate() {
            assert!(super::super::gym_piece(station.model));
            assert!(!station.nosnap);
            assert!(station.at[0] < -7648.);
            assert!(pieces[..i].iter().all(|p| dist(station.at, p.at) > 2.9));
        }
        assert_eq!(pieces[0].model, 0x97e3_6ecf_6715_b6d0);
        assert_eq!(pieces[1].model, 0xd9d0_32f5_4ab9_474c);
        assert_eq!(pieces[2].model, 0x8c70_002e_3fc3_f2a3);
        assert_eq!(pieces[3].model, 0xb824_137e_01b6_1cbe);
    }

    #[test]
    fn bench_and_bar_share_the_same_ground_measurement() {
        let pieces =
            layout(|[x, y, _]| Some(if [x, y] == STATIONS[3] { 3.27 } else { 3.1 })).unwrap();
        let bench = pieces[3];
        let bar = pieces[4];
        assert!(bar.nosnap);
        assert_eq!(bar.model, 0xddfe_43f3_0d1a_8276);
        for (i, offset) in [0.03, 0.57, 0.86].into_iter().enumerate() {
            assert!((bar.at[i] - bench.at[i] - offset).abs() < 0.001);
        }
        assert!((bar.at[2] - (3.27 + 0.96)).abs() < 0.001);
    }

    #[test]
    fn wait_for_all_four_ground_samples_and_yield_slots_inside_the_villa() {
        for bad in [None, Some(0.), Some(f32::NAN), Some(6.)] {
            assert!(
                layout(|[x, y, _]| if [x, y] == STATIONS[2] {
                    bad
                } else {
                    Some(3.2)
                })
                .is_none()
            );
        }
        assert!(nearby(CENTRE, false, false));
        assert!(!nearby(CENTRE, true, true));
        let edge = [CENTRE[0] - 26., CENTRE[1], CENTRE[2]];
        assert!(!nearby(edge, false, false));
        assert!(nearby(edge, false, true));
    }
}
