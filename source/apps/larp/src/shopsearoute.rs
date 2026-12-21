//! Offline planning for a captain trip to the player's map marker.
//! The chart describes open water, not depth or newly streamed obstacles.
//! Use the existing ship controller for live checks, steering and arrival.
use std::cmp::Reverse;
use std::collections::BinaryHeap;

include!("shopseamap.rs");

const COUNT: usize = WIDTH * HEIGHT;
const COAST_LIMIT: f32 = 300.;
const OUTSIDE: &str = "That waypoint is outside the captain's chart.";
const INSHORE: &str = "The ship needs more room. Take the helm and move into open water first.";
const UNREACHABLE: &str = "No safe approach within 300 m. Move the waypoint farther out to sea.";
const BLOCKED: &str = "The captain couldn't find an open sea route to that waypoint.";

fn marked(bits: &[u64], i: usize) -> bool {
    bits[i / 64] & (1u64 << (i % 64)) != 0
}

fn cell([x, y]: [f32; 2]) -> Option<usize> {
    let col = (x - ORIGIN[0]) / STEP;
    let row = (y - ORIGIN[1]) / STEP;
    if !(0.0..=(WIDTH - 1) as f32).contains(&col) || !(0.0..=(HEIGHT - 1) as f32).contains(&row) {
        return None;
    }
    Some(row.round() as usize * WIDTH + col.round() as usize)
}

fn center(i: usize) -> [f32; 2] {
    [ORIGIN[0] + (i % WIDTH) as f32 * STEP, ORIGIN[1] + (i / WIDTH) as f32 * STEP]
}

fn destination(mark: [f32; 2]) -> Result<(usize, [f32; 2]), &'static str> {
    let i = cell(mark).ok_or(OUTSIDE)?;
    if marked(&OPEN, i) {
        return Ok((i, mark));
    }
    if marked(&INLAND, i) {
        return Err("That water is cut off from the sea. Choose a coastal waypoint.");
    }
    // OPEN contains only the component connected to the open ocean.
    // Do not pick another isolated bay just because its centre is nearer.
    let mut closest = None;
    let mut best = COAST_LIMIT * COAST_LIMIT;
    for j in 0..COUNT {
        if marked(&OPEN, j) {
            let p = center(j);
            let d2 = (p[0] - mark[0]).powi(2) + (p[1] - mark[1]).powi(2);
            if d2 <= best {
                best = d2;
                closest = Some((j, p));
            }
        }
    }
    closest.ok_or(UNREACHABLE)
}

// Input cells must be adjacent. Check the two side cells on a diagonal so
// that neither A* nor straightening can cross an unsurveyed headland.
fn reachable_step(a: usize, b: usize) -> bool {
    marked(&OPEN, b)
        && marked(&OPEN, a / WIDTH * WIDTH + b % WIDTH)
        && marked(&OPEN, b / WIDTH * WIDTH + a % WIDTH)
}

pub(super) fn straight(from: [f32; 2], to: [f32; 2]) -> bool {
    let Some(mut last) = cell(from).filter(|&i| marked(&OPEN, i)) else { return false };
    if cell(to).is_none() {
        return false;
    }
    let [dx, dy] = [to[0] - from[0], to[1] - from[1]];
    // At most half a cell per axis per check. Any two boundaries crossed
    // in one step form a diagonal and must clear both intervening cells.
    let n = (dx.abs().max(dy.abs()) / (STEP * 0.5)).ceil().max(1.) as usize;
    for k in 1..=n {
        let t = k as f32 / n as f32;
        let p = if k == n { to } else { [from[0] + dx * t, from[1] + dy * t] };
        let Some(next) = cell(p) else { return false };
        if !reachable_step(last, next) {
            return false;
        }
        last = next;
    }
    true
}

// Octile distance. Orthogonal steps cost 10, diagonals 14.
fn cost(a: usize, b: usize) -> u32 {
    let dx = (a % WIDTH).abs_diff(b % WIDTH) as u32;
    let dy = (a / WIDTH).abs_diff(b / WIDTH) as u32;
    10 * dx.max(dy) + 4 * dx.min(dy)
}

fn search(start: usize, goal: usize) -> Option<Vec<[f32; 2]>> {
    let mut best = vec![u32::MAX; COUNT];
    let mut parent = vec![usize::MAX; COUNT];
    let mut queue = BinaryHeap::new();
    best[start] = 0;
    queue.push(Reverse((cost(start, goal), 0u32, start)));
    while let Some(Reverse((_, spent, at))) = queue.pop() {
        if spent != best[at] {
            continue;
        }
        if at == goal {
            let mut path = vec![center(goal)];
            let mut i = goal;
            while i != start {
                i = parent[i];
                path.push(center(i));
            }
            path.reverse();
            return Some(path);
        }
        let (x, y) = (at % WIDTH, at / WIDTH);
        for row in y.saturating_sub(1)..=(y + 1).min(HEIGHT - 1) {
            for col in x.saturating_sub(1)..=(x + 1).min(WIDTH - 1) {
                let next = row * WIDTH + col;
                if next == at || !reachable_step(at, next) {
                    continue;
                }
                let travel = spent + cost(at, next);
                if travel < best[next] {
                    best[next] = travel;
                    parent[next] = at;
                    queue.push(Reverse((travel + cost(next, goal), travel, next)));
                }
            }
        }
    }
    None
}

/// Plan from the live rig, without a pilot transfer or an unverified leg to
/// a fixed route. The last point is the real arrival, including any coastal
/// adjustment. A caller can compare it with the recorded marker for the UI.
pub(super) fn plan(from: [f32; 2], mark: [f32; 2]) -> Result<Vec<[f32; 2]>, &'static str> {
    if !mark.iter().all(|v| v.is_finite()) {
        return Err("Set a valid waypoint on the map first.");
    }
    let start = cell(from).ok_or("The ship is outside the captain's chart.")?;
    if !marked(&OPEN, start) {
        return Err(INSHORE);
    }
    let (goal, arrival) = destination(mark)?;
    if straight(from, arrival) {
        return Ok(vec![arrival]);
    }
    let mut path = search(start, goal).ok_or(BLOCKED)?;
    path.push(arrival);
    let mut legs = Vec::new();
    let mut p = from;
    let mut first = 0;
    while first < path.len() {
        let next = (first..path.len()).rev().find(|&k| straight(p, path[k])).ok_or(BLOCKED)?;
        p = path[next];
        legs.push(p);
        first = next + 1;
    }
    Ok(legs)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: [f32; 2] = [1487.9, -2318.2];

    #[test]
    fn marker_positions_are_preserved_in_open_water() {
        for p in [[1690., -2650.], [1600., -2550.], [1500., -2600.], HOME] {
            assert_eq!(plan(HOME, p).unwrap(), vec![p]);
        }
    }

    #[test]
    fn detour_around_the_keys_is_sailable_in_both_directions() {
        let keys = [-1900., -6000.];
        for (from, to) in [(HOME, keys), (keys, HOME)] {
            assert!(!straight(from, to));
            let legs = plan(from, to).unwrap();
            assert!(legs.len() > 1);
            assert_eq!(legs.last(), Some(&to));
            let mut at = from;
            for p in legs {
                assert!(straight(at, p));
                at = p;
            }
        }
    }

    #[test]
    fn nearby_coast_gets_an_offshore_arrival_but_inland_does_not() {
        for mark in [[2100., -750.], [-400., -3050.], [2350., -1450.]] {
            let p = *plan(HOME, mark).unwrap().last().unwrap();
            assert_ne!(p, mark);
            assert!((p[0] - mark[0]).hypot(p[1] - mark[1]) <= COAST_LIMIT);
            assert!(marked(&OPEN, cell(p).unwrap()));
        }
        assert_eq!(plan(HOME, [0., 0.]), Err(UNREACHABLE));
        assert!(plan(HOME, [-2750., 1500.]).unwrap_err().contains("cut off"));
        // The fixed pilot transfer is not available for arbitrary markers.
        assert_eq!(plan([150., -100.], HOME), Err(INSHORE));
        assert_eq!(plan(HOME, [150., -100.]), Err(UNREACHABLE));
    }

    #[test]
    fn straightening_rejects_a_diagonal_across_a_dry_corner() {
        let a = [250., -2450.];
        let b = [300., -2400.];
        assert!(marked(&OPEN, cell(a).unwrap()) && marked(&OPEN, cell(b).unwrap()));
        assert!(!straight(a, b));
        assert!(!straight(b, a));
        assert!(plan(a, b).unwrap().len() >= 2);
    }

    #[test]
    fn rejects_nonfinite_and_uncharted_positions() {
        for p in [[f32::NAN, -2600.], [f32::INFINITY, 0.], [0., f32::NEG_INFINITY]] {
            assert!(plan(HOME, p).is_err());
            assert!(plan(p, HOME).is_err());
        }
        for p in [[3501., 0.], [-3501., 0.], [0., -7001.], [0., 1501.]] {
            assert_eq!(plan(HOME, p), Err(OUTSIDE));
        }
    }
}
