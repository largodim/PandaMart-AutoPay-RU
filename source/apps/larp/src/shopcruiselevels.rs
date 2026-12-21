//! Preview copies of the deck 4 lobby, cabin corridor and deck 3 passage.
//! The visual pieces bring no floor collision. Each landing has its own plate.
use super::super::{GET_ENTITY_MODEL, IS_MODEL_IN_CDIMAGE, Prop, PropState, stretch};
use super::{
    DOES_EXIST, FREEZE, GET_COORDS, IS_PED_ON_FOOT, PLATE, PLATE_TOP, PROMENADE_Z, Rooms, SET_VISIBLE, World, call,
    deck, flat, mm3, place, put, unplace,
};

#[path = "shopcruisedetails.rs"]
mod details;

type Handle = [u64; 2];
pub(super) const LIFT: u8 = 4;
// Keep deck 3 below the two deck 4 copies. A full plate, its underside
// and the room beneath it need more clearance than the original decks.
const PASSAGE: f32 = 9.53;
const LOBBY: f32 = 18.60;
const CABINS: f32 = 27.67;
const CABIN_RUN: f32 = 6.4;
const DOOR: f32 = 0.55;
const JUNCTION: f32 = 3.8;
const ARM: f32 = 4.6;

#[derive(Copy, Clone, Default, PartialEq, Debug)]
pub(super) enum Stop {
    #[default]
    Top,
    Lobby,
    Cabins,
    Passage,
    Outside(usize),
}

// The exterior is one visual model. These walking areas use that same
// model, with the landings shifted off the pool, awnings and seating.
struct Deck {
    title: &'static str,
    offset: [f32; 2],
    z: f32,
    half: [f32; 2],
}

const OUTER: [Deck; 6] = [
    Deck { title: "stairs deck", offset: stretch::STAIR_LANDING, z: 36.76, half: [1.25, 3.] },
    Deck { title: "theatre deck", offset: [26.4, 10.4], z: 33.76, half: [1.45, 4.] },
    Deck { title: "deck 14 track", offset: [32.5, 27.3], z: 36.76, half: [6., 1.15] },
    Deck { title: "sun deck", offset: stretch::AFT_TERRACE, z: 39.76, half: [2.25, 4.35] },
    Deck { title: "pool deck", offset: [-145.6, 25.2], z: 37.86, half: [5.8, 1.85] },
    // Run 793 measured the pad itself. The 15.76 m point from run
    // 1032 is the lower approach behind it, below the painted H.
    Deck { title: "helipad", offset: [113.4, 10.45], z: 18.32, half: [4.2, 4.] },
];
// Close-range track strips. A 3 cm reveal keeps the running lanes
// just above the distant hull mesh without changing walking height.
const TRACK_Z: f32 = 35.86 + 0.03;
const TRACK: &[(u64, [f32; 3])] = &[
    (0x61b0_90f7_3707_80db, [-28.378, -4.594, TRACK_Z]),
    (0x94f6_ce8f_107f_5e4e, [-56.453, -4.588, TRACK_Z]),
    (0x489c_f243_32d3_2da3, [-28.384, 25.482, TRACK_Z]),
    (0xe3e0_a9fc_e685_37cd, [-55.889, 25.491, TRACK_Z]),
    // The two turns are one cross-deck model each. Their origins
    // sit half a metre above the tread, unlike the straight sections.
    (0x6944_f320_75f6_991e, [-115.845, 10.488, 37.29]),
    (0x84bf_d7bb_abb5_2dd8, [-3.052, 10.485, 37.29]),
    // The broad forward piece carries both lanes around the theatre.
    (0x3d75_a136_9ef7_a363, [42.573, 10.486, 37.29]),
];
// Upper promenade, measured on the docked ship. Keep the lane strips
// and canopy frames at +90 degrees, the glazing and handrail at -90.
// Each location gets just one detailed assembly, never both LODs.
// The forward lobby shell and its carpet disappear from the model
// index offshore. Load them at boarding, alongside the aft landing.
// The open lift and individual fixtures still follow the active floor.
const FORE_LOBBY: &[(u64, [f32; 3], f32)] = &[
    (0x99a8_1c31_41b4_0866, [47.172, 10.496, 38.240], -90.),
    (0x3920_ccaa_3244_8bd6, [47.172, 10.496, 38.140], -90.),
];
// ShipUpper comparison. The lobby shell and its blue carpet / ceiling
// are separate. The third part includes the outside stair and curved
// floor. Keep this floor just above the hull like the adjoining track.
const LANDING_TRIM: &[(u64, [f32; 3], f32)] = &[
    (0xf122_f455_3cea_12aa, [-118.750, 10.386, 38.240], -90.),
    (0xf6c4_6f41_a6a4_7d9f, [-118.750, 10.386, 38.140], -90.),
    (0x17c6_6258_7a5e_47cf, [-93.982, -5.671, 35.780], 90.),
    // Port stair railing and the near sun terrace above the bend.
    (0x35db_4165_0634_5ff9, [-115.665, -3.060, 38.750], 10.014),
    (0x0389_9141_5425_3cae, [-114.521, 10.485, 42.350], 89.996),
    // The pool-side stair and curved glazing at the first canopy.
    (0xdca3_4999_fdbe_18c6, [-75.230, 10.413, 35.860], 90.045),
    // Plank and hatch detail around the midships pools. Match the
    // running strip's 3 cm separation from the distant shell.
    (0x4c2a_2383_48bb_677e, [-42.579, 10.485, 35.190 + 0.03], 90.),
    // Midships basin and the four matching fixtures over the spa bays.
    (0x667b_6abf_3c26_2873, [-59.952, 10.481, 33.930 + 0.03], 90.),
    (0xa98a_ffea_caf7_b0f9, [-19.561, 19.888, 35.04], -75.),
    (0xa98a_ffea_caf7_b0f9, [-32.364, 1.122, 35.04], 110.),
    (0xa98a_ffea_caf7_b0f9, [-53.536, 1.122, 35.04], -20.),
    (0xa98a_ffea_caf7_b0f9, [-66.356, 19.848, 35.04], 160.),
];
// ShipDetail confirmed the near counter with its lettering and shelves,
// the curved stair glass, and the shaped water surfaces. Other models at
// these locations are simpler alternatives, including a square pool sheet.
const SUN_BAR: u64 = 0x7bd3_5262_9456_7e82;
const HELM_STAIRS: u64 = 0xbea7_0ec9_945a_61d4;
// Bring the inset wooden door just ahead of the distant hull's painted door.
const HELM_FORWARD: f32 = 0.08;
// The distant hull seals the back of the bar in front of the shelves.
// Move the counter and fittings together just clear of that blank wall.
// A small vertical separation keeps its worktop clear of the old surface.
const BAR_FORWARD: f32 = 0.54;
const BAR_RISE: f32 = 0.018;
// Verified separately by ShipParts. Keep the stairs, railings and
// stepped seating visible from both sides of a page transition. These
// are cosmetic pieces only. The surveyed walk surfaces carry the player.
const THEATRE_TRIM: &[(u64, [f32; 3], f32)] = &[
    (0x3e22_8fab_bafe_bb12, [14.422, -5.668, 35.780], 90.),
    (0x0694_e0e6_2087_61fa, [14.425, 26.642, 35.780], 90.),
    (RAIL, [33.523, -8.105, 35.580], -90.),
    (RAIL, [33.575, 29.068, 35.580], 90.),
    (0xb35f_d90f_3ca7_3e9d, [20.780, 10.487, 35.890], 90.),
    (0x1950_1c02_0ff0_4381, [31.970, 10.480, 40.040], -90.001),
];
// The near dome can disappear from the model index offshore. Stage both
// pairs at boarding and keep them attached as the player crosses the stairs.
const THEATRE_DOME: u64 = 0x2429_ca9e_942e_9d71;
const THEATRE_MASTS: &[(u64, [f32; 3], f32)] = &[
    (THEATRE_DOME, [39.924, -2.025, 41.320], -75.),
    (THEATRE_DOME, [39.930, 22.996, 41.320], -75.),
    (THEATRE_DOME, [8.712, -0.629, 41.320], -75.),
    (THEATRE_DOME, [8.715, 21.598, 41.320], -75.),
];
const SERVICE_TRIM: &[(u64, [f32; 3], f32)] = &[
    (SUN_BAR, [-124.956 + BAR_FORWARD, 10.486, 46.020 + BAR_RISE], 90.),
    (HELM_STAIRS, [-0.961 + HELM_FORWARD, 10.484, 37.350], 90.),
];
// The survey gives the actual surface elevation. Keep the physics
// support separate. No ocean height or character state changes here.
const POOL_WATER: &[(u64, [f32; 3], f32)] = &[
    (0x71af_4b5d_6547_4a9f, [-59.899, 10.488, 33.790], -75.),
    (0x3993_f5b7_34f3_693e, [-54.050, 1.405, 34.690], -75.),
    (0x9eaa_f224_4851_1815, [-65.828, 19.655, 34.690], -75.),
    (0x825b_e93a_9aa1_c82f, [-31.826, 1.392, 34.690], -75.),
    (0x06c3_c4c3_1479_72ac, [-20.007, 19.655, 34.690], -75.),
    (0x875f_479d_4ed4_b530, [-19.733, 9.975, 33.910], -75.),
    (0xaddd_230b_8fc9_2e12, [-32.127, 11.049, 33.910], -75.),
    (0xe53c_a07e_2321_0b6e, [-139.473, 10.939, 36.640], -75.),
];
const CANOPY: u64 = 0x61f9_7299_760a_b574;
const RAIL: u64 = 0xd3e5_3941_a518_a127;
const BEND: u64 = 0x4bf6_36e7_7e42_148d;
const PROMENADE: &[(u64, [f32; 3], f32)] = &[
    (CANOPY, [-68.449, -6.664, 38.320], 90.),
    (CANOPY, [-51.450, -6.663, 38.320], 90.),
    (CANOPY, [-34.450, -6.663, 38.320], 90.),
    (RAIL, [-119.481, -8.105, 35.580], -90.),
    (BEND, [-93.979, -9.368, 35.580], -90.),
    (RAIL, [-68.483, -8.104, 35.580], -90.),
    (RAIL, [-51.474, -8.106, 35.580], -90.),
];
#[cfg(test)]
pub(super) fn cabana_at(point: [f32; 2]) -> bool {
    PROMENADE.iter().any(|&pose| pose.0 == CANOPY && details::enters(pose, [0.; 2], point))
}
const FRAME: u64 = 0x85bd_1b09_2a13_4c65;
const LIFT_A: u64 = 0xf40b_7dc2_9b98_9a4b;
const LIFT_B: u64 = 0x01b8_bc8c_a532_6679;

// Run 689. The door faces point into opposite sides of the landing.
// Only fill the side openings. The doors across the carpet stay open.
fn panels() -> [(Stop, u64, [f32; 3]); 6] {
    [
        (Stop::Lobby, LIFT_A, [-2.541, -3.222, LOBBY]),
        (Stop::Lobby, LIFT_A, [2.458, 3.224, LOBBY]),
        (Stop::Lobby, LIFT_B, [-2.539, 3.237, LOBBY]),
        (Stop::Lobby, LIFT_B, [2.459, -3.226, LOBBY]),
        (Stop::Cabins, LIFT_A, [2.500, 3.355, CABINS + 0.01]),
        (Stop::Cabins, LIFT_B, [-2.499, 3.359, CABINS + 0.01]),
    ]
}

fn panel_turn(model: u64, r: f32) -> f32 {
    if matches!(model, LIFT_A | LIFT_B) { -90. * r.signum() } else { 0. }
}

// The old preview stacked these interiors vertically under the helm.
// In the connected build restore the dock survey's positions and quarter turn.
// Passage geometry starts 22 cm below its walking surface.
fn mounted(stop: Stop, [f, r, z]: [f32; 3], turn: f32) -> ([f32; 3], f32) {
    if super::walkway::enabled() {
        match stop {
            Stop::Cabins if super::car::forward_enabled() => {
                let [x, y] = super::car::CABIN_CENTER;
                return ([x - r, y + f, z - CABINS + super::car::HEIGHT], turn - 90.);
            }
            Stop::Passage => return ([-100.321-r, -0.498+f, z-3.32], turn-90.),
            Stop::Lobby => return ([-118.751-r, 10.459+f, z-9.07], turn-90.),
            _ => {}
        }
    }
    ([f, r, z], turn)
}

impl Stop {
    fn next(self, outer: bool) -> Self {
        match self {
            Self::Top => Self::Lobby,
            Self::Lobby => Self::Cabins,
            Self::Cabins => Self::Passage,
            Self::Passage if outer => Self::Outside(0),
            Self::Outside(i) if i + 1 < OUTER.len() => Self::Outside(i + 1),
            Self::Passage | Self::Outside(_) => Self::Top,
        }
    }
    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Top => "promenade",
            Self::Lobby => "deck 4 lobby",
            Self::Cabins => "cabin corridor",
            Self::Passage => "deck 3 passage",
            Self::Outside(i) => OUTER[i].title,
        }
    }
    fn floor(self) -> f32 {
        if super::walkway::enabled() && super::walkway::lower(self) {
            return super::walkway::height(self, self.offset());
        }
        match self {
            Self::Cabins if super::car::forward_enabled() => super::car::HEIGHT,
            Self::Top => PROMENADE_Z,
            Self::Lobby => LOBBY,
            Self::Cabins => CABINS,
            Self::Passage => PASSAGE,
            Self::Outside(i) => OUTER[i].z,
        }
    }
    pub(super) fn offset(self) -> [f32; 2] {
        if super::walkway::enabled() && super::walkway::lower(self) {
            if self == Self::Passage { stretch::AFT_PASSAGE } else { stretch::AFT_LOBBY }
        } else if self == Self::Cabins && super::car::forward_enabled() {
            super::car::CABIN_CENTER
        } else if self == Self::Outside(4) && super::walkway::enabled() {
            super::walkway::POOL_OFFSET
        } else if self == Self::Outside(2) && super::walkway::enabled() {
            [32.5, 24.5]
        } else if let Self::Outside(i) = self { OUTER[i].offset } else { [0.; 2] }
    }
    pub(super) fn center(self, b: [f32; 3], h: f32) -> [f32; 3] {
        deck::world(b, h, self.offset(), self.floor())
    }
    pub(super) fn enclosed(self) -> bool {
        matches!(self, Self::Lobby | Self::Cabins | Self::Passage)
    }
    pub(super) fn on_lift_deck(self) -> bool {
        self != Self::Top
    }
    // The copies have no wall collision. These limits follow the open
    // paths measured from above, leaving room for the passenger's shoulders.
    pub(super) fn confine(self, previous: [f32; 2], [f, r]: [f32; 2]) -> [f32; 2] {
        match self {
            Self::Top => [f, r],
            Self::Outside(i) => {
                let [ahead, across] = OUTER[i].half;
                [f.clamp(-ahead, ahead), r.clamp(-across, across)]
            }
            // Stop short of the dividers between the pairs of lift doors.
            Self::Lobby => [f.clamp(-3.25, 3.25), r.clamp(-1.85, 1.85)],
            Self::Cabins => {
                // Narrow the central room gradually into the two open doors.
                let width = (3.55 - f.abs()).clamp(DOOR, 1.65);
                [f.clamp(-CABIN_RUN, CABIN_RUN), r.clamp(-width, width)]
            }
            Self::Passage => {
                // A T, not a box. Once in a side arm stay in it until the
                // player walks back into the stem, even on a diagonal step.
                // Resuming after a skip can put the player a centimetre
                // outside a wall. A lateral error in the stem is not a turn.
                let in_arm = previous[0] >= JUNCTION - 0.10 && previous[1].abs() > DOOR;
                if f >= JUNCTION || in_arm {
                    [f.clamp(JUNCTION, ARM), r.clamp(-1.95, 3.8)]
                } else {
                    [f.clamp(-5.1, JUNCTION), r.clamp(-DOOR, DOOR)]
                }
            }
        }
    }

    fn edges(self) -> Vec<[f32; 2]> {
        if super::walkway::enabled() && super::walkway::lower(self) {
            return vec![[-0.35, 0.], [0.35, 0.], [0., -0.35], [0., 0.35]];
        }
        let corners = |[f, r]: [f32; 2]| vec![[-f, -r], [-f, r], [f, -r], [f, r]];
        match self {
            Self::Top => vec![],
            Self::Outside(i) => corners(OUTER[i].half),
            Self::Lobby => corners([3.25, 1.85]),
            Self::Cabins => vec![[-CABIN_RUN, 0.], [CABIN_RUN, 0.]],
            Self::Passage => vec![[-5.1, 0.], [ARM, -1.95], [ARM, 3.8]],
        }
    }
}

/// Each origin is a temporary spawn point, never a static harbour entity.
struct Piece {
    model: u64,
    origin: [f32; 3],
    loc: [f32; 3], // forward, right, world height
    handle: Handle,
    stop: Stop,
    floor: bool,
    cosmetic: bool,
    turn: f32, // optional lift faces have a quarter turn relative to the ship
}

pub(super) struct Levels {
    pieces: Vec<Piece>,
    details: details::Page,
    pub(super) at: Stop,
    pub(super) heading: f32,
    outer: bool,
    bypass: Option<(Stop, Stop)>,
    since: u64,
    ready: bool,
}

pub(super) fn enabled() -> bool {
    super::port_copy()
        && (super::deck_preview() || matches!(super::super::switch("LARP_CRUISE_LEVELS").as_deref(), Some("1" | "all")))
        && super::super::switch("LARP_CRUISE_WALK").as_deref() != Some("0")
}

// Pivot differences from runs 689 and 842, rotated from the original
// heading of -15 degrees into room coordinates, keeping the carpet centred.
fn layout(plate: u64) -> [(Stop, u64, [f32; 3]); 9] {
    [
        (Stop::Lobby, plate, [0., 0., LOBBY - PLATE_TOP]),
        (Stop::Lobby, 0xc6d6_8a70_9ad6_e934, [0., 0., LOBBY + 1.47]),
        (Stop::Lobby, 0xb9cd_687a_390c_0f6b, [-0.081, -0.651, LOBBY + 1.47]),
        (Stop::Cabins, plate, [0., 0., CABINS - PLATE_TOP]),
        // Offset each pair together. The model pivots are beside the open
        // carpet (1.25 m) and deck 3 stem (3.58 m), not in their centres.
        (Stop::Cabins, 0x914a_c741_cf19_cedb, [0., 1.25, CABINS + 1.47]),
        (Stop::Cabins, 0x8d3c_ad48_1f6a_b44b, [0., 1.478, CABINS + 1.35]),
        (Stop::Passage, plate, [0., 0., PASSAGE - PLATE_TOP]),
        (Stop::Passage, 0x4e5c_0312_292c_1d52, [0., 3.58, PASSAGE + 1.51]),
        (Stop::Passage, 0xf5e3_c442_d6eb_f568, [0., 3.58, PASSAGE + 1.51]),
    ]
}

impl Levels {
    /// Called once by the maker before it moves the player out of the port.
    pub(super) unsafe fn ask(image: usize, s: &mut Rooms, now: u64) -> Option<Self> {
        let plate = mm3(PLATE);
        let outer = super::deck_preview() || super::super::switch("LARP_CRUISE_LEVELS").as_deref() == Some("all");
        let mut parts = layout(plate).to_vec();
        if outer {
            for (i, area) in OUTER.iter().enumerate() {
                let [f, r] = Stop::Outside(i).offset();
                parts.push((Stop::Outside(i), plate, [f, r, area.z - PLATE_TOP]));
            }
            if super::walkway::enabled() {
                // Park the travelling support below the keel until the
                // walking controller identifies the occupied deck.
                parts.push((Stop::Top, plate, [0., 0., -50.]));
                if super::car::enabled() {
                    // Reuse the car and the near shaft shell in the same
                    // positions measured at the aft door. Leave that door open.
                    parts.push((Stop::Top, super::car::MODEL, super::car::DOOR));
                    if super::car::forward_enabled() {
                        parts.push((Stop::Top, super::car::MODEL, super::car::FORE_DOOR));
                        // Only the near shaft. The distant casing covers
                        // the entrance with two opaque triangles.
                        parts.push((Stop::Top, stretch::FORE_SHAFT, [43.839, 10.499, 24.59]));
                    }
                    parts.push((Stop::Top, 0x763b_2d5e_4342_fe9a, [-118.427,10.393,24.6]));
                }
                // The two stair shells in the gap beside the aft lobby.
                for key in [0x1b1b_a2d7_f253_9722, 0xfb6b_acbc_cbf9_5e07] {
                    parts.push((Stop::Passage, key, [-112.115, 1.921, 9.43]));
                }
            }
            // Only the collision experiment needs this independently
            // surveyed frame. Normal boarding does not depend on it.
            if super::super::switch("LARP_CRUISE_FRAME_TEST").as_deref() == Some("1")
                && unsafe { call(image + IS_MODEL_IN_CDIMAGE, &[FRAME])[0] & 255 != 0 }
            {
                parts.push((Stop::Passage, FRAME, [-5.9, 0., PASSAGE]));
            }
        }
        if outer {
            // These cosmetic parts never gate access to a floor.
            for (stop, key, at) in panels() {
                let active = (super::car::enabled() && stop == Stop::Lobby)
                    || (super::car::forward_enabled() && stop == Stop::Cabins);
                if active && at[1] > 0. && key == LIFT_A {
                    continue;
                }
                if unsafe { call(image + IS_MODEL_IN_CDIMAGE, &[key])[0] & 255 != 0 } {
                    parts.push((stop, key, at));
                }
            }
        }
        for &(_, key, _) in &parts {
            if unsafe { call(image + IS_MODEL_IN_CDIMAGE, &[key])[0] & 255 == 0 } {
                tracing::warn!("ship levels: missing model {key:#x}, promenade only");
                return None;
            }
        }
        let mut pieces = Vec::with_capacity(parts.len());
        for (i, (stop, model, loc)) in parts.into_iter().enumerate() {
            let origin = [330. + 22. * (i % 9) as f32, -275. + 44. * (i / 9) as f32, 85.];
            s.props.push(Prop::new(model, origin, 0., true, None, u64::MAX, now));
            let (loc, turn) = if model == plate {
                if (super::walkway::enabled() && super::walkway::lower(stop))
                    || (super::car::forward_enabled() && stop == Stop::Cabins) {
                    let [f, r] = stop.offset();
                    ([f, r, stop.floor() - PLATE_TOP], 0.)
                } else { (loc, 0.) }
            } else if model == super::car::MODEL {
                (loc,-180.)
            } else if matches!(model, 0x763b_2d5e_4342_fe9a |
                stretch::FORE_SHAFT | 0x1b1b_a2d7_f253_9722 | 0xfb6b_acbc_cbf9_5e07) {
                (loc, -90.)
            } else {
                mounted(stop, loc, panel_turn(model, loc[1]))
            };
            pieces.push(Piece {
                model,
                origin,
                loc,
                handle: [0; 2],
                stop,
                floor: model == plate,
                cosmetic: matches!(model, LIFT_A | LIFT_B),
                turn,
            });
        }
        // Stage these while the terminal is streamed. Offshore the same
        // requests can be unavailable. Only the existing plates bear weight.
        if outer && super::walkway::enabled() {
            let trim = TRACK.iter().map(|&(model, loc)| (model, loc, 90.))
                .chain(PROMENADE.iter().copied())
                .chain(LANDING_TRIM.iter().copied())
                .chain(SERVICE_TRIM.iter().copied())
                .chain(THEATRE_TRIM.iter().copied())
                .chain(POOL_WATER.iter().copied())
                .chain(THEATRE_MASTS.iter().copied())
                .chain(FORE_LOBBY.iter().copied().filter(|_| super::car::forward_enabled()));
            for (i, (model, loc, turn)) in trim.enumerate() {
                if unsafe { call(image + IS_MODEL_IN_CDIMAGE, &[model])[0] & 255 == 0 } {
                    tracing::info!("ship track: unavailable {model:#x}");
                    continue;
                }
                let origin = [340. + 45. * (i % 2) as f32, -325. + 20. * (i / 2) as f32, 112.];
                s.props.push(Prop::new(model, origin, 0., true, None, u64::MAX, now));
                pieces.push(Piece {
                    model, origin, loc, handle: [0; 2], stop: Stop::Top,
                    floor: false, cosmetic: true, turn,
                });
            }
        }
        Some(Self {
            pieces,
            details: details::Page::default(),
            at: Stop::Top,
            heading: 0.,
            outer,
            bypass: None,
            since: now,
            ready: false,
        })
    }

    pub(super) fn expire(mut self, s: &mut Rooms, now: u64) {
        self.details.expire(s, now);
        for p in s
            .props
            .iter_mut()
            .filter(|p| p.room.is_none() && p.extra.is_none() && p.until == u64::MAX)
        {
            if self
                .pieces
                .iter()
                .any(|part| part.origin == p.at && part.model == p.model)
            {
                p.until = now;
            }
        }
    }

    // Require every structural part. A missing decorative door must
    // never remove the plate under a passenger.
    pub(super) unsafe fn mount(&mut self, image: usize, s: &mut Rooms, boat: Handle, ship: Handle, aboard: Option<f32>, now: u64) -> Result<bool, ()> {
        if self.ready {
            for piece in &self.pieces {
                if !piece.cosmetic && !unsafe { live(image, piece.handle, piece.model) } {
                    return Err(());
                }
            }
            if self.outer && super::deck_preview() {
                if let Some(ahead) = aboard {
                    unsafe { self.details.tick(image, s, boat, ship, self.at, ahead, now, &self.pieces) };
                } else {
                    self.details.leave(boat, s, now);
                }
            }
            return Ok(true);
        }
        if now.saturating_sub(self.since) > 15_000 {
            return Err(());
        }
        let mut mounts: Vec<stretch::RoomMount> = Vec::with_capacity(self.pieces.len());
        for part in &mut self.pieces {
            let Some(p) = s.props.iter().find(|p| {
                p.at == part.origin
                    && p.model == part.model
                    && p.until == u64::MAX
                    && p.room.is_none()
                    && p.extra.is_none()
                    && p.state == PropState::Made
            }) else {
                if part.cosmetic && now.saturating_sub(self.since) > 3_000 {
                    if let Some(p) = s.props.iter_mut().find(|p| p.at == part.origin && p.model == part.model
                        && p.until == u64::MAX && p.room.is_none() && p.extra.is_none()) {
                        p.until = now;
                    }
                    part.handle = [0; 2];
                    continue;
                }
                return Ok(false);
            };
            let e = p.entity;
            // SAFETY: the rooms maker owns each matching temporary copy.
            unsafe {
                if !live(image, e, part.model) || mounts.iter().any(|m| m.entity == e) {
                    if part.cosmetic {
                        part.handle = [0; 2];
                        continue;
                    }
                    return Err(());
                }
            }
            part.handle = e;
            mounts.push(stretch::RoomMount { entity: e, model: part.model, loc: part.loc, turn: part.turn });
        }
        for part in &self.pieces {
            if part.handle == [0; 2] { continue; }
            let [a, b] = part.handle;
            unsafe {
                call(image + FREEZE, &[a, b, 1]);
                if part.floor {
                    call(image + SET_VISIBLE, &[a, b, 0]);
                }
            }
            tracing::info!(
                "ship levels: mounted {} {:#x} {:x?} at {:?}",
                part.stop.title(),
                part.model,
                part.handle,
                part.loc
            );
        }
        if !stretch::rig_rooms(boat, mounts) {
            return Err(());
        }
        self.ready = true;
        Ok(true)
    }

    pub(super) unsafe fn around_seats(&self, image: usize, from: [f32; 2], to: [f32; 2]) -> [f32; 2] {
        if !matches!(self.at, Stop::Top | Stop::Outside(0) | Stop::Lobby | Stop::Passage) {
            return to;
        }
        // Starboard uses the theatre origin for part of the promenade.
        // Seats are always mounted in the hull's frame.
        let origin = self.at.offset();
        let target = super::walkway::add(origin, to);
        let result = self.details.around_seats(super::walkway::add(origin, from), target, &self.pieces, |entity, model| {
            unsafe { live(image, entity, model) }
        });
        if result == target { to } else { super::walkway::sub(result, origin) }
    }

    // The mobile floors replace fixed landings. Keep the old walking
    // system if a missing lift or floor could leave a passenger stranded.
    pub(super) unsafe fn native_ready(&self, image: usize, top: Handle) -> bool {
        if !self.ready || !self.outer || !super::car::forward_enabled() {
            return false;
        }
        let floors = [top, self.support().unwrap_or_default(),
            self.plate(Stop::Lobby, [0; 2]), self.plate(Stop::Outside(5), [0; 2])];
        let barge = super::super::mm3(super::PLATE);
        floors.iter().enumerate().all(|(i, &e)| !floors[..i].contains(&e)
            && unsafe { live(image, e, barge) })
            && [super::car::DOOR, super::car::FORE_DOOR].iter().all(|&door|
                self.pieces.iter().any(|p| p.model == super::car::MODEL && p.loc == door
                    && unsafe { live(image, p.handle, p.model) }))
    }

    pub(super) fn car_handle(&self) -> Option<Handle> {
        // Both cars use the same model. A mount is identified by its
        // immutable surveyed threshold, never by creation order.
        let door = if super::car::forward(self.at) { super::car::FORE_DOOR } else { super::car::DOOR };
        self.pieces.iter().find(|p| p.model == super::car::MODEL && p.loc == door && p.handle != [0; 2]).map(|p|p.handle)
    }

    pub(super) fn support(&self) -> Option<Handle> {
        self.pieces.iter().find(|p| p.floor && p.stop == Stop::Top && p.handle != [0;2]).map(|p| p.handle)
    }

    // Lower both overlapping landing plates together. Leaving one at
    // lobby height would put its solid underside across the staircase.
    pub(super) fn followers(&self, at: [f32; 2], riding: bool) -> [Handle; 4] {
        // The aft shaft passes through the footprint of both the lobby
        // and the sun-deck plate. Clear both before rising or descending.
        if riding && super::car::forward(self.at) {
            // Keep the two nearby outdoor plates below the forward car
            // until the passenger has crossed the cabin sill.
            return [Stop::Cabins, Stop::Outside(2), Stop::Outside(1), Stop::Outside(0)]
                .map(|s| self.plate(s, [0; 2]));
        }
        if riding {
            return [Stop::Lobby, Stop::Passage, Stop::Outside(3), Stop::Outside(4)]
                .map(|s|self.plate(s,[0; 2]));
        }
        let [a,b] = match self.at {
            Stop::Lobby | Stop::Passage => [self.plate(Stop::Passage, [0; 2]), self.plate(Stop::Lobby, [0; 2])],
            Stop::Outside(0..=1) => [
                self.plate(Stop::Outside(0), [0; 2]), self.plate(Stop::Outside(1), [0; 2])
            ],
            _ if super::walkway::aft(self.at) || at[0] < -92. =>
                [self.plate(Stop::Outside(3), [0; 2]), self.plate(Stop::Outside(4), [0; 2])],
            _ => [[0; 2]; 2],
        };
        [a,b,[0; 2],[0; 2]]
    }

    pub(super) fn contact(&self, top: Handle, hit: Handle) -> bool {
        hit != [0;2] && (hit == top || self.car_handle() == Some(hit) || self.pieces.iter()
            .any(|p| p.floor && p.handle == hit && super::walkway::joined(p.stop)
                && (p.stop != Stop::Outside(1) || matches!(self.at, Stop::Outside(0..=1)))))
    }

    pub(super) fn handoff(&mut self, next: Stop) {
        tracing::info!("walk trial: on foot from {} to {}", self.at.title(), next.title());
        self.at = next;
        self.bypass = None;
    }

    pub(super) fn plate(&self, stop: Stop, top: Handle) -> Handle {
        if stop == Stop::Top { return top; }
        self.pieces
            .iter()
            .find(|p| p.floor && p.stop == stop)
            .map_or(top, |p| p.handle)
    }

    fn destination(&self) -> Stop {
        match self.bypass {
            Some((from, alternative)) if from == self.at => alternative,
            _ => self.at.next(self.outer),
        }
    }

    fn bypass_failed(&mut self, unavailable: Stop) {
        // Offer the following landing for verification on the next press.
        // Always retry the promenade instead of taking the passenger round again.
        if unavailable != Stop::Top {
            self.bypass = Some((self.at, unavailable.next(self.outer)));
        }
    }

    pub(super) fn prompt(&self, pos: [f32; 3], mid: [f32; 3]) -> Option<(f32, String, u8)> {
        if self.car_handle().is_some() && (matches!(self.at, Stop::Passage | Stop::Top)
            || (super::car::forward_enabled() && matches!(self.at, Stop::Lobby | Stop::Cabins))) {
            return None;
        }
        if self.support().is_some() && matches!(self.at, Stop::Outside(0..=3)) {
            // All these landings now connect by walking. Only offer the
            // old lift at a transfer to an unconnected part of the ship.
            return None;
        }
        let d = flat(pos, self.at.center(mid, self.heading));
        // Leave the outer ring on the promenade for the original Go below
        // route to the furnished ship. Each moving room has just one exit.
        let reach = if self.support().is_some() && super::walkway::joined(self.at) && self.at.on_lift_deck() {
            // Do not put lift instructions across a stair or doorway.
            1.65
        } else if self.at.on_lift_deck() { 9.5 } else { 4.0 };
        (self.ready && d < reach && (pos[2] - self.at.floor() - 1.).abs() < 1.8)
            .then(|| (d, format!("Hold Y   Lift to the {}", self.destination().title()), LIFT))
    }

    // Check the actual entities, including the room walls, against their
    // intended transforms. A command to position them is not evidence of motion.
    unsafe fn gap(&self, image: usize, stop: Stop, b: [f32; 3], h: f32, plate_z: f32) -> Option<(f32, f32)> {
        let mut error = 0.0_f32;
        let mut heading_error = 0.0_f32;
        for piece in self.pieces.iter().filter(|p| p.stop == stop && stop != Stop::Top && !matches!(p.model, LIFT_A | LIFT_B)) {
            let [a, c] = piece.handle;
            let xyz = unsafe {
                if !live(image, piece.handle, piece.model) {
                    return None;
                }
                let angle = f32::from_bits(call(image + super::GET_HEADING, &piece.handle)[0] as u32);
                if !angle.is_finite() {
                    return None;
                }
                let (sin, cos) = (angle - h - piece.turn.to_radians()).sin_cos();
                heading_error = heading_error.max(sin.atan2(cos).to_degrees().abs());
                unplace(&call(image + GET_COORDS, &[a, c, 1]))
            };
            let [f, r, z] = piece.loc;
            let want = deck::world(b, h, [f, r], if piece.floor { plate_z } else { z });
            let d = super::dist3(want, xyz);
            if !d.is_finite() {
                return None;
            }
            error = error.max(d);
        }
        Some((error, heading_error))
    }

    /// False means the passenger still needs this floor until the shore transfer.
    pub(super) unsafe fn recover(&self, image: usize, me: Handle, b: [f32; 3], h: f32, top: Handle) -> bool {
        if !self.at.on_lift_deck() {
            return true;
        }
        unsafe {
            let p = unplace(&call(image + GET_COORDS, &[me[0], me[1], 1]));
            if flat(p, self.at.center(b, h)) < 24.0 && (p[2] - self.at.floor()).abs() < 6.0
                && call(image + IS_PED_ON_FOOT, &me)[0] & 255 != 0
                && call(image + deck::DEAD_OR_DYING, &[me[0], me[1], 1])[0] & 255 == 0
            {
                if !solid(image, top, b, b, PROMENADE_Z) {
                    return false;
                }
                put(image, me, [b[0], b[1], PROMENADE_Z], h.to_degrees());
            }
        }
        true
    }

    pub(super) unsafe fn ride(&mut self, image: usize, me: Handle, b: [f32; 3], h: f32, top: Handle) -> bool {
        let next = self.destination();
        let landing = next.center(b, h);
        let edges = next.edges();
        let to = next.floor();
        let plate = self.plate(next, top);
        // SAFETY: live player and rig handles on the maker thread. Only land
        // on the requested floor, never a room mesh or a different vessel.
        unsafe {
            let p = unplace(&call(image + GET_COORDS, &[me[0], me[1], 1]));
            if self.prompt(p, b).is_none()
                || call(image + IS_PED_ON_FOOT, &me)[0] & 255 == 0
                || call(image + deck::DEAD_OR_DYING, &[me[0], me[1], 1])[0] & 255 != 0
            {
                return false;
            }
            if !self.gap(image, next, b, h, to - PLATE_TOP).is_some_and(|(g, yaw)| g < 0.6 && yaw < 5.0)
                || !solid(image, plate, landing, landing, to)
                || !edges.iter().all(|&edge| {
                    let point = deck::world(landing, h, edge, to);
                    solid(image, plate, landing, point, to)
                })
            {
                self.bypass_failed(next);
                tracing::warn!("ship levels: unsafe landing for {} at {b:.2?}", next.title());
                return false;
            }
            tracing::info!("ship levels: verified {} floor points for {}", 1 + edges.len(), next.title());
            // SET_COORDS adds the player's root height. Supplying it again
            // leaves the player floating when the moving rig starts carrying.
            put(image, me, landing, h.to_degrees());
            // Start facing along the carpet instead of through the nearest
            // open lift door. The player controls the view after the fade.
            if next.on_lift_deck() {
                call(image + super::super::CAM_CUT, &[super::f(0.), super::f(-12.)]);
            }
        }
        self.at = next;
        self.bypass = None;
        tracing::info!("ship levels: lift to {} at {b:.2?} floor {to:.2}", next.title());
        true
    }

    pub(super) unsafe fn measure(&self, image: usize, b: [f32; 3], h: f32, p: [f32; 3], plate_z: f32) -> bool {
        if !self.at.on_lift_deck() {
            return true;
        }
        let (gap, yaw) = unsafe { self.gap(image, self.at, b, h, plate_z) }.unwrap_or((f32::INFINITY, f32::INFINITY));
        // Measure the panel poses independently from the safety checks.
        // A missing panel should never strand a passenger.
        if matches!(self.at, Stop::Lobby | Stop::Cabins) && self.outer {
            let mut count = 0;
            let (mut error, mut yaw_error) = (0.0f32, 0.0f32);
            for panel in self.pieces.iter().filter(|p| p.stop == self.at && matches!(p.model, LIFT_A | LIFT_B)) {
                let [a, c] = panel.handle;
                unsafe {
                    if !live(image, panel.handle, panel.model) { continue; }
                    let [f, r, z] = panel.loc;
                    let actual = unplace(&call(image + GET_COORDS, &[a, c, 1]));
                    let facing = f32::from_bits(call(image + super::GET_HEADING, &panel.handle)[0] as u32);
                    let (s, c) = (facing - h - panel.turn.to_radians()).sin_cos();
                    error = error.max(super::dist3(deck::world(b, h, [f, r], z), actual));
                    yaw_error = yaw_error.max(s.atan2(c).to_degrees().abs());
                    count += 1;
                }
            }
            tracing::info!("ship levels: {count} lift panels in {} gap {error:.3} angle {yaw_error:.3}", self.at.title());
        }
        // In the moving passage, verify that the moving frame itself still
        // blocks its jambs. Hits on the surrounding shells do not count.
        if self.at == Stop::Passage && self.outer {
            if let Some(part) = self.pieces.iter().find(|part| part.model == FRAME) {
                if let Some(bounds) = unsafe { super::super::measured_box(image, FRAME, 5.) } {
                    let [f, r, z] = part.loc;
                    let at = deck::world(b, h, [f, r], z);
                    let (mask, done) = unsafe { stretch::cross_section(image, part.handle, at, bounds, h.to_degrees() + part.turn) };
                    tracing::info!("ship levels: frame at {at:.2?} blocked {} of {done} probes, mask {mask}", mask.count_ones());
                }
            }
        }
        let height = p[2] - plate_z - PLATE_TOP;
        tracing::info!(
            "ship levels: riding {} gap {gap:.3} player {p:.2?} height {height:.3} angle error {yaw:.3}",
            self.at.title()
        );
        gap < 1.0 && yaw < 5.0
    }
}

unsafe fn live(image: usize, e: Handle, model: u64) -> bool {
    unsafe {
        e != [0; 2] && call(image + DOES_EXIST, &e)[0] & 255 != 0 && call(image + GET_ENTITY_MODEL, &e)[0] == model
    }
}

unsafe fn solid(image: usize, floor: Handle, center: [f32; 3], p: [f32; 3], z: f32) -> bool {
    // Also check the top plate on return. It belongs to the captain's rig,
    // so it is absent from the room assemblies.
    unsafe {
        if !live(image, floor, mm3(PLATE)) {
            return false;
        }
        let at = unplace(&call(image + GET_COORDS, &[floor[0], floor[1], 1]));
        if !(flat(at, center) < 0.6 && (at[2] + PLATE_TOP - z).abs() < 0.2) {
            return false;
        }
    }
    let a = place([p[0], p[1], z + 0.7]);
    let b = place([p[0], p[1], z - 0.7]);
    let (mut hit, mut end, mut normal, mut entity) = ([0u64; 4], [0u64; 4], [0u64; 4], [0u64; 4]);
    // SAFETY: synchronous probe with full vector and entity output buffers.
    unsafe {
        let ray = call(image + super::super::LOS_PROBE, &[a[0], a[1], b[0], b[1], 511, 0, 0, 0])[0];
        let state = call(
            image + super::super::SHAPE_RESULT,
            &[
                ray,
                hit.as_mut_ptr() as u64,
                end.as_mut_ptr() as u64,
                normal.as_mut_ptr() as u64,
                entity.as_mut_ptr() as u64,
                0,
            ],
        )[0] as u32;
        let seen = [entity[0], entity[1]];
        let found = unplace(&end)[2];
        tracing::info!("ship levels: landing probe {state} expected {floor:x?} at {z:.2} got {seen:x?} at {found:.2}");
        state == 2 && hit[0] & 255 != 0 && seen == floor && (found - z).abs() < 0.25
    }
}

pub(super) fn center(w: &World, b: [f32; 3], h: f32) -> [f32; 3] {
    w.levels.as_ref().map_or(b, |l| l.at.center(b, h))
}

pub(super) fn walking(w: &World) -> (Stop, Handle, f32) {
    if let Some(l) = w.levels.as_ref().filter(|l| l.at.on_lift_deck()) {
        (l.at, l.plate(l.at, w.plate), l.at.floor() - PLATE_TOP)
    } else {
        (Stop::Top, w.plate, super::plate_z())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn water_matches_the_berth_heading_and_stays_with_the_helm() {
        assert_eq!(POOL_WATER.len(), 8);
        for (i, &(model, [x, y, z], angle)) in POOL_WATER.iter().enumerate() {
            assert!(!POOL_WATER[..i].iter().any(|p| p.0 == model || p.1 == [x, y, z]));
            assert_eq!(angle + 75., 0.);
            for heading in [0_f32, 75., 357.4] {
                let origin = [1487.95, -2318.2, 0.];
                let p = deck::world(origin, heading.to_radians(), [x, y], z);
                let local = deck::local(p, origin, heading.to_radians());
                assert!((local[0] - x).hypot(local[1] - y) < 0.001);
                assert_eq!(p[2], z);
            }
        }
    }

    #[test]
    fn promenade_rail_sections_meet_along_the_track() {
        let mut end = None::<f32>;
        for &(model, [x, _, z], turn) in PROMENADE {
            if model == CANOPY {
                assert_eq!(turn, 90.);
                continue;
            }
            let half = match model { RAIL => 8.527, BEND => 17.024, _ => unreachable!() };
            assert_eq!(turn, -90.);
            assert!((z + 2.216 - super::super::PROMENADE_Z - 1.04).abs() < 0.01);
            if let Some(previous) = end {
                assert!((x - half - previous).abs() < 0.06);
            }
            end = Some(x + half);
        }
        assert!(end.unwrap() > -43.);
    }

    #[test]
    fn distinct_floors_clear_the_barge_above() {
        let parts = layout(42);
        let mut stop = Stop::Top;
        for lower in [Stop::Lobby, Stop::Cabins, Stop::Passage] {
            stop = stop.next(false);
            assert_eq!(stop, lower);
            let deck: Vec<_> = parts.iter().filter(|(s, _, _)| *s == stop).collect();
            assert_eq!(deck.len(), 3);
            assert_eq!(deck[0].1, 42);
            assert!((deck[0].2[2] + PLATE_TOP - stop.floor()).abs() < 0.001);
        }
        assert_eq!(stop.next(false), Stop::Top);
        for (lower, upper) in [(PASSAGE, LOBBY), (LOBBY, CABINS), (CABINS, PROMENADE_Z)] {
            assert!(upper - PLATE_TOP - 2.16 > lower + 3.0);
        }
    }

    #[test]
    fn walking_out_to_the_old_lift_releases_the_new_prompt() {
        let mut levels = Levels { pieces: vec![], details: Default::default(), at: Stop::Top, heading: 0., outer: true, bypass: None, since: 0, ready: true };
        let near = [2., 0., PROMENADE_Z + 1.];
        let outer = [super::super::BELOW_AHEAD, 0., PROMENADE_Z + 1.];
        assert!(levels.prompt(near, [0.; 3]).is_some());
        assert!(levels.prompt(outer, [0.; 3]).is_none());
        levels.at = Stop::Cabins;
        assert!(levels.prompt(near, [0.; 3]).is_none());
        assert!(levels.prompt([6., 0., CABINS + 1.], [0.; 3]).is_some());
    }

    #[test]
    fn carpet_narrows_at_both_cabin_doors() {
        let p = [0.; 2];
        assert_eq!(Stop::Top.confine(p, [7., -4.]), [7., -4.]);
        assert_eq!(Stop::Lobby.confine(p, [-7., 4.]), [-3.25, 1.85]);
        for sign in [-1., 1.] {
            assert_eq!(Stop::Cabins.confine(p, [1., sign * 2.]), [1., sign * 1.65]);
            assert_eq!(Stop::Cabins.confine(p, [sign * 7., -4.]), [sign * CABIN_RUN, -DOOR]);
        }
    }

    #[test]
    fn a_failed_landing_skips_only_that_stop_and_keeps_the_current_floor() {
        let mut l = Levels { pieces: vec![], details: Default::default(), at: Stop::Passage, heading: 0., outer: true, bypass: None, since: 0, ready: true };
        for i in 0..OUTER.len() {
            assert_eq!(l.destination(), Stop::Outside(i));
            l.bypass_failed(l.destination());
            assert_eq!(l.at, Stop::Passage);
        }
        l.bypass_failed(Stop::Top);
        assert_eq!(l.destination(), Stop::Top);
        l.at = Stop::Top;
        assert_eq!(l.destination(), Stop::Lobby);
    }

    #[test]
    fn each_outside_landing_turns_with_the_ship_and_can_return() {
        let mut stop = Stop::Passage;
        let boat = [1420., -2360., 0.2];
        for (i, area) in OUTER.iter().enumerate() {
            stop = stop.next(true);
            assert_eq!(stop, Stop::Outside(i));
            assert!(!stop.enclosed());
            for h in [0., 1.7, -2.1, 6.2] {
                let center = stop.center(boat, h);
                assert_eq!(center[2], area.z);
                let mut l = Levels { pieces: vec![], details: Default::default(), at: stop, heading: h, outer: true, bypass: None, since: 0, ready: true };
                for point in stop.edges() {
                    assert_eq!(stop.confine(point, point), point);
                    let p = deck::world(center, h, point, area.z + 1.02);
                    assert!(l.prompt(p, boat).is_some());
                    l.heading = h + 3.0;
                    assert!(l.prompt(p, boat).is_none());
                    l.heading = h;
                }
            }
        }
        assert_eq!(stop.next(true), Stop::Top);
    }

    #[test]
    fn lift_faces_are_outside_the_walking_area_and_face_the_carpet() {
        let mut count = [0, 0];
        for (stop, key, [f, r, z]) in panels() {
            assert!((z - stop.floor()).abs() < 0.02);
            let inside = stop.confine([0.; 2], [f, r]);
            assert!((r - inside[1]).abs() > 1.);
            assert_eq!(panel_turn(key, r), if r > 0. { -90. } else { 90. });
            count[usize::from(stop == Stop::Cabins)] += 1;
        }
        assert_eq!(count, [4, 2]);
        assert_eq!(panel_turn(FRAME, 2.), 0.);
    }

    #[test]
    fn deck_three_turn_is_walkable_but_cannot_cut_the_corner() {
        let path = Stop::Passage;
        let drifted = [-5.11, -0.56]; // actual arrival at sea
        assert_eq!(path.confine(drifted, drifted), [-5.1, -DOOR]);
        let wall = path.confine([0.; 2], [2., 3.]);
        assert_eq!(wall, [2., DOOR]);
        let arm = path.confine(wall, [4., 2.]);
        assert_eq!(arm, [4., 2.]);
        assert_eq!(path.confine(arm, [2., 2.]), [JUNCTION, 2.]);
        let back = path.confine(arm, [3., 0.]);
        assert_eq!(path.confine(back, [-9., -3.]), [-5.1, -DOOR]);
        for stop in [Stop::Lobby, Stop::Cabins, Stop::Passage] {
            for point in stop.edges() {
                assert_eq!(stop.confine(point, point), point);
            }
        }
    }
}
