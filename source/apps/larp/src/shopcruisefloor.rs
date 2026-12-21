//! Sampled map collision for the docked 36.76 m deck, in half-metre cells.
//! Restrict lateral movement to the component containing the helm. A separate
//! level plate supplies contact with the game physics while the ship turns.
use super::super::switch;
use super::{deck, levels::Stop};

include!("shipwalkmap.rs");
include!("shiplowerwalk.rs");
include!("shippoolwalk.rs");

// A route through the upper survey from the helm to the aft steps.
// The surface above it occupies some of the same horizontal cells.
const AFT: [[f32; 2]; 9] = [
    [0., 0.],
    [-4.5, 2.5],
    [-8., 4.],
    [-8.5, 18.5],
    [-10.5, 25.],
    [-78., 25.5],
    [-79.5, 27.5],
    [-106., 29.],
    [-142., 25.],
];

pub(super) fn aft(stop: Stop) -> bool {
    matches!(stop, Stop::Outside(3) | Stop::Outside(4))
}

// Pass the cabanas on the running lane. Turn toward the rail before
// the gap in the floor at f=-80. The camera follows these turns in
// reverse after the second lift ride.
pub(super) const PORT_LANE: [f32; 2] = [-75., -4.5];
pub(super) const PORT_BEND: [f32; 2] = [-81., -7.5];
pub(super) const RAIL_TURN: [f32; 2] = [-59.9, -4.5];
pub(super) const RAIL_STOP: [f32; 2] = [RAIL_TURN[0], -7.5];

// Keep marks 6 and 7 on one straight for the 31 s outbound recording.
// The overlapping door point is used on both floors, exactly as in port.
const APPROACH: [[f32; 2]; 17] = [
    [0., 0.],
    [-5.5, -1.5],
    [-8.5, -2.5],
    [-10., -4.5],
    [-15., -4.5],
    [-20., -4.5],
    PORT_LANE,
    PORT_BEND,
    [-108., -8.],
    [-117.5, -6.],
    [-117.5, 7.],
    [-119.5, 13.],
    [-121., 13.],
    [-123.30, 13.],
    [-121., 13.],
    [-119., 13.],
    [-119., 11.5],
];

// Follow the surveyed outer rail around the theatre void. The two
// short runs on either side of the lift use the same door centre.
const FORE_WALK: [[f32; 2]; 18] = [
    [0., 0.], [-1.5, -1.], [0.5, -8.5], [19., -8.], [21.5, -5.5], [37., -4.],
    [49., -4.], [49., 1.5], [47.5, 5.], [47.5, 7.], [46.5, 13.], [44.9, 13.],
    [42.62, 13.], [44.9, 13.], [46.5, 13.], [47.304, 13.], [47.304, 10.5], [47.304, 4.5],
];

fn forward_goal(n: usize) -> Option<&'static [f32; 2]> {
    FORE_WALK.iter().chain(FORE_WALK.iter().rev().skip(1)).nth(n)
}

// Reuse the round trip up from deck 3 to mark 53, then turn through
// the open bay between the first two cabanas for the ocean view.
fn film_goal(n: usize) -> Option<&'static [f32; 2]> {
    match n {
        0..=52 => through_goal(n),
        53 => Some(&RAIL_TURN),
        54 => Some(&RAIL_STOP),
        _ => None,
    }
}

fn through_goal(n: usize) -> Option<&'static [f32; 2]> {
    let leg = APPROACH.iter().chain(LOWER_ROUTE[..LOWER_ROUTE.len() - 1].iter().rev());
    leg.clone().chain(leg.rev().skip(1)).nth(n)
}

// Combined inspection uses the same two working lifts and return
// paths as the individual trials. The paired views are taken at anchor.
pub(super) const INTERIOR_SURVEY: u8 = 7;
const FORWARD_TRIP: usize = FORE_WALK.len() * 2 - 1;

fn survey_goal(n: usize) -> Option<&'static [f32; 2]> {
    if n < FORWARD_TRIP { forward_goal(n) } else { through_goal(n - FORWARD_TRIP) }
}

pub(super) fn survey_hold(mark: Option<usize>, elapsed: u64) -> bool {
    let until = match mark {
        Some(16) => 107_000, // cabin carpet
        Some(52) => 350_000, // aft lift lobby
        Some(55) => 383_000, // stair landing
        Some(65) => 434_000, // deck 3
        _ => return false,
    };
    elapsed < until
}

fn aft_goal(n: usize) -> Option<&'static [f32; 2]> {
    let leg = AFT.iter().chain(POOL_ROUTE.iter());
    leg.clone().chain(leg.rev().skip(1)).nth(n)
}

// Keep the lower footprint independent from the outdoor path directly
// above it. Only the corridor between the two stair landings joins them.
pub(super) fn lower(stop: Stop) -> bool {
    matches!(stop, Stop::Passage | Stop::Lobby)
}

// Camera only. Keep the passenger's narrow door and stair limits intact.
// The half-metre survey already reserves shoulder space around the path.
// The smaller lens can approach within 0.42 m of a free cell centre.
pub(super) fn lower_lens([f, r]: [f32; 2]) -> bool {
    // The stores trolley stands beside the deck 3 passage. Include
    // its raised rail and taper the setback around both ends.
    let end = ((f + 104.178).abs() - 0.66).max(0.);
    if end < 0.48 && r > 3.77 + 1.4 * end { return false; }
    // The surveyed map has the stair door shut. In motion the door
    // swings toward the lobby, from (-116.274, 0.581) to (-117.37, 0.581).
    // Keep the lens clear of the open leaf, its handle and the far jamb.
    if (-117.53..=-116.14).contains(&f) && r < 0.73 { return false; }
    if (-116.48..=-116.10).contains(&f) && r > 1.53 { return false; }
    if (-123.84..=-119.9).contains(&f) && (12.34..=13.57).contains(&r) {
        return true;
    }
    if !(-120.5..=-99.5).contains(&f) || !(-1.5..=13.5).contains(&r) { return false; }
    let row = f * 2. + 241.;
    let col = r * 2. + 2.;
    for i in (row - 0.84).ceil() as usize..=(row + 0.84) as usize {
        for j in (col - 0.84).ceil() as usize..=(col + 0.84) as usize {
            if LOWER_FLOOR[i] & (1u32 << j) != 0 { return true; }
        }
    }
    false
}

fn aisle([f, r]: [f32; 2]) -> bool {
    (9.0..=28.0).contains(&f) && (10.0..=11.0).contains(&r)
}

pub(super) fn height(stop: Stop, p: [f32; 2]) -> f32 {
    if stop == Stop::Cabins {
        super::car::HEIGHT
    } else if lower(stop) {
        lower_z(p)
    } else if aft(stop) {
        pool_z(p)
    } else if aisle(p) {
        super::PROMENADE_Z - ((p[0] - 10.) / 3.).clamp(0., 3.) + ((p[0] - 25.) * 0.4).clamp(0., 0.2)
    } else {
        super::PROMENADE_Z
    }
}

pub(super) fn enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| super::deck_preview() && switch("PHONEMOD_CRUISE_WALKWAYS").as_deref() == Some("1"))
}

pub(super) fn joined(stop: Stop) -> bool {
    lower(stop) || aft(stop) || matches!(stop, Stop::Top | Stop::Outside(0..=2))
        || (stop == Stop::Cabins && super::car::forward_enabled())
}

fn valid([f, r]: [f32; 2]) -> bool {
    if aisle([f, r]) {
        return true;
    }
    if !(-180.0..=144.0).contains(&f) || !(-16.0..=37.0).contains(&r) {
        return false;
    }
    let row = (f * 2.).round() as i32 - FIRST_FORWARD;
    let bit = (r * 2.).round() as i32 + 32;
    FLOOR.get(row as usize).is_some_and(|v| v & (1u128 << bit) != 0)
}

// The aft lift is on both levels. Keep camera probes on the surveyed
// promenade footprint until the car takes over, even above the stairs.
pub(super) fn promenade_lens(p: [f32; 2]) -> bool {
    valid(p) || super::car::portal(Stop::Top, p)
}

pub(super) fn add([x, y]: [f32; 2], [a, b]: [f32; 2]) -> [f32; 2] {
    [x + a, y + b]
}
pub(super) fn sub([x, y]: [f32; 2], [a, b]: [f32; 2]) -> [f32; 2] {
    [x - a, y - b]
}

pub(super) fn nearest(at: [f32; 2], current: Stop) -> Stop {
    if current == Stop::Cabins { return current; }
    if lower(current) {
        // Change frames near the foot of the stairs, where both
        // landings are flat. Keep 75 cm of hysteresis for reversals.
        return match current {
            Stop::Lobby if at[0] >= -110. => Stop::Passage,
            Stop::Passage if at[0] <= -110.75 => Stop::Lobby,
            _ => current,
        };
    }
    // The stair mouth is the only connection to the layered afterdeck.
    // Switch on level ground, with distinct entry and exit thresholds.
    let [f, r] = at;
    let mouth = (-142.7..=-140.8).contains(&f) && (21.75..=22.75).contains(&r);
    if aft(current) {
        if mouth && r >= 22.30 && valid(at) {
            return Stop::Top;
        }
        return match current {
            Stop::Outside(4) if f >= -135.5 => Stop::Outside(3),
            Stop::Outside(3) if f < -138.5 => Stop::Outside(4),
            _ => current,
        };
    }
    if mouth && r <= 22.1 && pool_valid(at) {
        return Stop::Outside(4);
    }
    if aisle(at) {
        return if f >= 19.25 { Stop::Outside(1) } else { Stop::Outside(0) };
    }
    let distance = |s: Stop| {
        let [f, r] = sub(at, s.offset());
        f.hypot(r)
    };
    let mut best = current;
    for next in [Stop::Top, Stop::Outside(0), Stop::Outside(2)] {
        if distance(next) + 2. < distance(best) {
            best = next;
        }
    }
    best
}

// Only hand a moving floor to a passenger over the surveyed footprint.
// This query has no side effects on player input or position.
pub(super) fn surveyed(stop: Stop, q: [f32; 2], door: bool) -> bool {
    if !q.iter().all(|x| x.is_finite()) { return false; }
    if stop == Stop::Outside(5) {
        let p = sub(q, stop.offset());
        return stop.confine(p, p) == p;
    }
    if door && super::car::portal(stop, q) {
        return true;
    }
    if stop == Stop::Cabins {
        // The corridor's long axis runs across the ship. Its narrower
        // doorways still use the clearance of the original room.
        let [along, cross] = sub(q, super::car::CABIN_CENTER);
        let local = [cross, -along];
        return stop.confine(local, local) == local;
    }
    if lower(stop) {
        return lower_valid(q);
    }
    if aft(stop) {
        return pool_valid(q);
    }
    valid(q)
}

// The existing stick step is at most 0.192 m, shorter than one cell.
// Reject diagonal shortcuts through a pair of walls. Sliding along a
// remaining clear axis makes a handrail feel like a wall.
pub(super) fn constrain(stop: Stop, p: [f32; 2], target: [f32; 2], door: bool) -> [f32; 2] {
    let valid = |q| {
        let upper = !lower(stop) && !aft(stop) && stop != Stop::Cabins;
        surveyed(stop, q, door) && (!upper || (door && super::car::portal(stop, q))
            || aisle(p) == aisle(q) || p[0].max(q[0]) <= 10.)
    };
    let a = [target[0], p[1]];
    let b = [p[0], target[1]];
    if valid(target) && valid(a) && valid(b) {
        target
    } else if valid(a) && a[0] != p[0] {
        a
    } else if valid(b) {
        b
    } else {
        p
    }
}

pub(super) fn steer(
    stop: Stop,
    at: [f32; 2],
    stick: [f32; 2],
    camera: f32,
    h: f32,
    ms: u64,
    test: &mut Option<usize>,
    path: u8,
    door: bool,
) -> [f32; 2] {
    let p = add(at, stop.offset());
    let mut control = stick;
    if let Some(index) = test {
        control = [0.; 2];
        let goal = if path == INTERIOR_SURVEY {
            survey_goal(*index)
        } else if path == 6 {
            film_goal(*index)
        } else if path == 5 {
            forward_goal(*index)
        } else if path == 4 {
            through_goal(*index)
        } else if path == 3 {
            aft_goal(*index)
        } else if lower(stop) {
            LOWER_ROUTE.iter().rev().chain(LOWER_ROUTE.iter().skip(1)).nth(*index)
        } else {
            TEST_ROUTE.get(*index)
        };
        if let Some(&goal) = goal {
            let [df, dr] = sub(goal, p);
            let distance = df.hypot(dr);
            if distance < 0.10 {
                *index += 1;
                tracing::info!("walk trial: waypoint {} reached at {p:.2?}", *index);
            } else {
                // Inverse camera transform. Feed the normal walking code a
                // stick vector without setting the player or the ship position.
                let (s, c) = (camera - h).sin_cos();
                let scale = (0.18 + 0.82 * (distance / (0.0016 * ms.clamp(1, 120) as f32)).min(1.)) / distance;
                control = [(s * df + c * dr) * scale, (c * df - s * dr) * scale];
            }
        }
    }
    let delta = deck::step([0.; 2], control, camera, h, ms);
    advance(stop, at, delta, door)
}

pub(super) fn advance(stop: Stop, at: [f32; 2], delta: [f32; 2], door: bool) -> [f32; 2] {
    let p = add(at, stop.offset());
    sub(constrain(stop, p, add(p, delta), door), stop.offset())
}

// When a nearly straight push catches the edge of a narrow doorway,
// spend this frame's step sliding along the jamb. Keep the surveyed
// clearance, both corner tests and the original speed budget. This is
// only for live input. A release or a deliberate turn is never guided.
pub(super) fn manual_advance(stop: Stop, at: [f32; 2], delta: [f32; 2], door: bool) -> [f32; 2] {
    let origin = stop.offset();
    let p @ [f, r] = add(at, origin);
    let next = constrain(stop, p, add(p, delta), door);
    let along = usize::from(delta[1].abs() > delta[0].abs());
    let across = 1 - along;
    let length = delta[along].abs();
    if length == 0. || delta[across].abs() > 0.20 * length {
        return sub(next, origin);
    }
    let toward_car = door && along == 0 && delta[0] < 0. && (r - 13.).abs() <= 0.50
        && super::car::portal(stop, [f, 13.]);
    // The cabin wall tapers into the forward lift. Once flush with that
    // wall there is no valid sideways step. Line up in the short overlap
    // with the car before reaching the taper, only on its narrow side.
    let taper = toward_car && stop == Stop::Cabins && r < 13. && !super::car::portal(stop, p);
    if next[along] != p[along] && !taper {
        return sub(next, origin);
    }

    let centre = if along == 0 && lower(stop) && (r - 1.125).abs() <= 0.50
        && ((-116.90..=-115.90).contains(&f) || (-109.90..=-109.60).contains(&f))
    {
        1.125
    } else if along == 1 && lower(stop) && (f + 107.125).abs() <= 0.48
        && (1.65..=2.90).contains(&r)
    {
        -107.125
    } else if along == 1 && stop == Stop::Cabins
        && (f - super::car::CABIN_CENTER[0]).abs() <= 0.85
        && (2.55..=3.15).contains(&(r - super::car::CABIN_CENTER[1]).abs())
    {
        super::car::CABIN_CENTER[0]
    } else if toward_car {
        13.
    } else {
        return sub(next, origin);
    };
    let mut slide = p;
    slide[across] += (centre - p[across]).clamp(-length, length);
    sub(constrain(stop, p, slide, door), origin)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn surveyed_walk_reaches_track_and_returns_through_turns() {
        for ms in [50, 100, 118, 150] {
            let mut test = Some(0);
            let mut pos = [0.; 2];
            let mut stop = Stop::Top;
            let mut reached = false;
            let mut stage = false;
            for i in 0..3000 {
                stop = nearest(pos, stop);
                reached |= stop == Stop::Outside(2);
                stage |= stop == Stop::Outside(1) && (height(stop, pos) - 33.96).abs() < 0.02;
                pos = add(
                    stop.offset(),
                    steer(
                        stop,
                        sub(pos, stop.offset()),
                        [0.; 2],
                        i as f32 * 0.09,
                        i as f32 * 0.23,
                        ms,
                        &mut test,
                        1,
                        false,
                    ),
                );
                assert!(valid(pos));
                if test == Some(TEST_ROUTE.len()) {
                    break;
                }
            }
            assert!(reached && stage);
            assert_eq!(test, Some(TEST_ROUTE.len()));
            assert_eq!(stop, Stop::Top);
            assert!(pos[0].hypot(pos[1]) < 0.12);
        }
    }
    #[test]
    fn stairs_to_lower_passage_and_back() {
        for ms in [16, 50, 100, 118, 150] {
            let mut direction = Some(0);
            let mut stop = Stop::Lobby;
            // The unit harness has both preview INI flags off. The
            // surveyed lobby is still in the ship's absolute axes.
            let mut pos = *LOWER_ROUTE.last().unwrap();
            let mut low = false;
            for i in 0..6000 {
                stop = nearest(pos, stop);
                low |= stop == Stop::Passage && height(stop, pos) < 6.46;
                let updated = add(
                    stop.offset(),
                    steer(
                        stop,
                        sub(pos, stop.offset()),
                        [0.; 2],
                        0.09 * i as f32,
                        -0.23 * i as f32,
                        ms,
                        &mut direction,
                        2,
                        false,
                    ),
                );
                assert!(lower_valid(updated), "{updated:?}");
                assert!((height(stop, pos) - height(stop, updated)).abs() < 0.17);
                pos = updated;
                if direction == Some(2 * LOWER_ROUTE.len() - 1) {
                    break;
                }
            }
            assert!(low && stop == Stop::Lobby);
            assert_eq!(direction, Some(2 * LOWER_ROUTE.len() - 1));
            assert_eq!(height(stop, pos), 9.53);
        }
    }

    #[test]
    fn aft_round_trip_stays_on_its_own_level() {
        let finish = Some((AFT.len() + POOL_ROUTE.len()) * 2 - 1);
        for ms in [16, 50, 100, 118, 150] {
            let mut stop = Stop::Top;
            let mut at = [0.; 2];
            let mut n = Some(0);
            let mut high = false;
            let mut pool = false;
            for i in 0..26000 {
                let z = height(stop, at);
                stop = nearest(at, stop);
                let origin = stop.offset();
                at = add(
                    origin,
                    steer(
                        stop,
                        sub(at, origin),
                        [0.; 2],
                        0.11 * i as f32,
                        0.07 * i as f32,
                        ms,
                        &mut n,
                        3,
                        false,
                    ),
                );
                let floor = height(stop, at);
                assert!((z - floor).abs() < 0.17, "{stop:?} {at:?} {z} to {floor}");
                high |= stop == Stop::Outside(3) && floor > 39.7;
                pool |= stop == Stop::Outside(4) && (floor - 37.86).abs() < 0.02;
                if n == finish {
                    break;
                }
            }
            assert_eq!(n, finish, "{stop:?} at {at:?} with {ms} ms steps");
            assert!(high && pool && stop == Stop::Top);
        }
    }

    #[test]
    fn recording_lane_fits_both_directions_and_the_capture_window() {
        let start = *through_goal(5).unwrap();
        assert_eq!(start[1], PORT_LANE[1]);
        assert!(start[0] - PORT_LANE[0] >= 1.6 * 34.);
        for i in 0..=((start[0] - PORT_LANE[0]) * 2.) as usize {
            let p = [start[0] - i as f32 * 0.5, start[1]];
            assert!(valid(p) && !super::super::levels::cabana_at(p), "{p:?}");
        }
        assert_eq!(film_goal(51), Some(&PORT_BEND));
        assert_eq!(film_goal(52), Some(&PORT_LANE));
        assert_eq!(through_goal(53), Some(&start));
        assert_eq!(film_goal(53), Some(&RAIL_TURN));
        assert_eq!(film_goal(54), Some(&RAIL_STOP));
    }

    #[test]
    fn walk_aboard_ride_to_passage_and_return() {
        for ms in [16, 50, 100, 118, 150] {
            let mut ride = super::super::car::Ride::Ready;
            let mut index = Some(0);
            let mut stop = Stop::Top;
            let mut p = [0.; 2];
            let mut rides = 0;
            let mut low = false;
            for i in 0..30000 {
                if let Some(to) = ride.arrive(stop) {
                    stop = to;
                    rides += 1;
                }
                stop = nearest(p, stop);
                if !ride.advance(stop, p, ms) {
                    let offset = stop.offset();
                    p = add(
                        offset,
                        steer(
                            stop,
                            sub(p, offset),
                            [0.; 2],
                            i as f32 * 0.047,
                            i as f32 * 0.14,
                            ms,
                            &mut index,
                            4,
                            true,
                        ),
                    );
                }
                assert!(!super::super::levels::cabana_at(p), "{p:?} at mark {index:?}");
                low |= stop == Stop::Passage && height(stop, p) < 6.46;
                if through_goal(index.unwrap()).is_none() {
                    break;
                }
            }
            assert!(
                low && rides == 2 && stop == Stop::Top && p[0].hypot(p[1]) < 0.1,
                "stopped at {p:?} in {stop:?}, goal {index:?}, rides {rides}"
            );
        }
    }

    #[test]
    fn interior_survey_pauses_in_the_right_rooms_then_returns_to_the_helm() {
        for ms in [50_u64, 100, 118] {
            let mut ride = super::super::car::Ride::Ready;
            let mut mark = Some(0);
            let mut stop = Stop::Top;
            let mut p = [0.; 2];
            let mut rides = 0;
            let mut seen = Vec::new();
            for i in 0..(780_000 / ms) {
                if let Some(to) = ride.arrive(stop) {
                    stop = to;
                    rides += 1;
                }
                stop = nearest(p, stop);
                if ride.advance(stop, p, ms) { continue; }
                if survey_hold(mark, i * ms) {
                    let n = mark.unwrap();
                    if seen.last() != Some(&n) {
                        assert_eq!(stop, match n {
                            16 => Stop::Cabins, 52 | 55 => Stop::Lobby, 65 => Stop::Passage,
                            _ => unreachable!(),
                        });
                        seen.push(n);
                    }
                    continue;
                }
                let offset = stop.offset();
                p = add(offset, steer(stop, sub(p, offset), [0.; 2], i as f32 * 0.07,
                    i as f32 * 0.14, ms, &mut mark, INTERIOR_SURVEY, true));
                if survey_goal(mark.unwrap()).is_none() { break; }
            }
            assert_eq!(seen, [16, 52, 55, 65]);
            assert_eq!((rides, stop, mark), (4, Stop::Top, Some(94)));
            assert!(p[0].hypot(p[1]) < 0.1);
        }
    }

    #[test]
    fn film_walk_finishes_on_the_port_rail() {
        for ms in [16, 50, 100, 118, 150] {
            let mut ride = super::super::car::Ride::Ready;
            let mut index = Some(0);
            let mut stop = Stop::Top;
            let mut p = [0.; 2];
            let mut rides = 0;
            for i in 0..30000 {
                if let Some(to) = ride.arrive(stop) {
                    stop = to;
                    rides += 1;
                }
                stop = nearest(p, stop);
                if !ride.advance(stop, p, ms) {
                    let offset = stop.offset();
                    p = add(offset, steer(stop, sub(p, offset), [0.; 2],
                        i as f32 * 0.047, i as f32 * 0.14, ms, &mut index, 6, true));
                }
                assert!(!super::super::levels::cabana_at(p), "{p:?} at mark {index:?}");
                if film_goal(index.unwrap()).is_none() { break; }
            }
            assert!(rides == 2 && stop == Stop::Top && index == Some(55) &&
                (p[0]-RAIL_STOP[0]).hypot(p[1]-RAIL_STOP[1])<0.1 && valid(p), "{ms} {p:?} {index:?}");
        }
    }

    #[test]
    fn forward_shaft_requires_a_car_and_returns_to_the_helm() {
        use super::super::car;
        assert_eq!(constrain(Stop::Outside(2), [44.35,13.], [44.2,13.], false), [44.35,13.]);
        assert_eq!(constrain(Stop::Cabins,[47.8,5.], [48.,5.], true), [47.8,5.]);
        for ms in [16, 50, 100, 118, 150] {
            let mut ride = car::Ride::Ready;
            let mut index = Some(0);
            let mut stop = Stop::Top;
            let mut p = [0.; 2];
            let mut rides = 0;
            let mut corridor = false;
            for i in 0..20000 {
                if let Some(to) = ride.arrive(stop) {
                    assert!(car::forward(to));
                    rides += 1;
                    stop = to;
                }
                stop = nearest(p, stop);
                if !ride.advance(stop, p, ms) {
                    let offset = stop.offset();
                    p = add(offset, steer(stop, sub(p, offset), [0.; 2],
                        i as f32 * 0.047, i as f32 * 0.14, ms, &mut index, 5, true));
                }
                corridor |= stop == Stop::Cabins && p[1] < 4.7 && height(stop,p) == car::HEIGHT;
                if forward_goal(index.unwrap()).is_none() { break; }
            }
            assert!(corridor && rides == 2 && index == Some(35) && stop == Stop::Top && p[0].hypot(p[1]) < 0.1,
                "stopped at {p:?} in {stop:?}, goal {index:?}, rides {rides}");
        }
    }

    #[test]
    fn a_straight_stick_clears_slightly_off_centre_doorways_in_both_directions() {
        for dt in [8, 16, 33, 50] {
            for (stop, start, axis, end) in [
                (Stop::Lobby, [-117.5, 1.40], 0, -115.3),
                (Stop::Lobby, [-115.5, 0.90], 0, -117.4),
                (Stop::Passage, [-109.2, 1.54], 0, -110.6),
                (Stop::Passage, [-107.35, 3.5], 1, 1.20),
                (Stop::Passage, [-106.80, 1.125], 1, 3.5),
                (Stop::Cabins, [48.05, 10.5], 1, 5.0),
                (Stop::Cabins, [46.55, 10.5], 1, 15.5),
                (Stop::Cabins, [47.30, 12.60], 0, 42.7),
                (Stop::Lobby, [-119., 12.60], 0, -123.2),
                (Stop::Outside(2), [47.30, 13.41], 0, 42.7),
                (Stop::Top, [-119., 12.54], 0, -123.2),
            ] {
                let mut p = start;
                let dir = f32::signum(end - p[axis]);
                let mut stick = [0.; 2];
                stick[1 - axis] = dir;
                let delta = deck::step([0.; 2], stick, 0., 0., dt);
                let offset = stop.offset();
                for _ in 0..(6000 / dt) {
                    let local = manual_advance(stop, sub(p, offset), delta, true);
                    let next = add(offset, local);
                    let [df, dr] = sub(next, p);
                    assert!(df.hypot(dr) <= dt as f32 * 0.0016 + 0.00002);
                    assert_eq!(constrain(stop, p, next, true), next);
                    if lower(stop) {
                        assert!(lower_valid(next) || super::super::car::portal(stop, next));
                    }
                    p = next;
                    if dir * (p[axis] - end) >= 0. { break; }
                }
                assert!(dir * (p[axis] - end) >= 0., "{dt} ms from {start:?} stuck at {p:?}");
            }
        }
    }

    #[test]
    fn no_guidance_after_release_on_a_turn_at_a_wall_or_without_a_car() {
        for (stop, p, delta, door) in [
            (Stop::Lobby, [-116.76, 1.40], [0., 0.], true),
            (Stop::Lobby, [-116.76, 1.40], [0.025, 0.015], true),
            (Stop::Lobby, [-116.76, 2.40], [0.025, 0.], true),
            (Stop::Lobby, [-120.24, 12.60], [-0.025, 0.], false),
            (Stop::Cabins, [46.4, 12.60], [-0.025, 0.], false),
            (Stop::Cabins, [46.4, 12.60], [0.025, 0.], true),
            (Stop::Cabins, [48.60, 8.25], [0., -0.025], true),
            (Stop::Outside(0), [17., 11.], [0., 0.025], true),
        ] {
            let at = sub(p, stop.offset());
            assert_eq!(manual_advance(stop, at, delta, door), advance(stop, at, delta, door));
        }
    }

    #[test]
    fn missing_floors_and_barriers_are_closed() {
        let side = [17., 11.];
        assert_eq!(constrain(Stop::Outside(0), side, [17., 11.1], false), side);
        assert!(!valid([f32::NAN, 0.]));
        assert!(!valid([32.5, 27.3]));
        assert!(valid([32.5, 24.5]));
        assert!(!valid([3.0, 10.]));
        let mut p = [0.; 2];
        for _ in 0..120 {
            p = constrain(Stop::Top, p, [0., p[1] + 0.15], false);
        }
        assert!(p[1] < 4.0);
    }
}
