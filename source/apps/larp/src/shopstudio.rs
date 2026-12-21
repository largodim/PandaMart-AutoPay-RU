//! Controlled showroom photography in the copied Belville test room.
//! Reuse the same paid group definition, transforms and streaming loop as
//! the editor. No wallet, ownership, layout or game-save writes.
use super::mm3;
use super::{Extra, PropState, Rooms, Shots, furnitureplan as plan, switch};
use larp_hle::settings::shop as menu;

const HOME: u32 = 0x504d4801;
const CENTER: [f32; 3] = [-1435.70, 2993.25, 14.235666];
// Start after the room settles. A combined private shoot leaves the room
// free for the controller, wardrobe and original decor checks first.
const START: u64 = 75_000;
const AFTER_EDITOR: u64 = 386_000;
const EACH: u64 = 3_000;
const KEY: u32 = 0x8000_0000;

// A private shoot can audition new models before they have a price,
// inventory ID or photograph. Never register them in the player's catalog.
struct Sample {
    id: u16,
    model: String,
    angle: f32,
    lift: f32,
}

fn samples(spec: &str) -> Option<Vec<Sample>> {
    let mut out = Vec::new();
    for entry in spec.split(',') {
        let mut fields = entry.split(':');
        let id = fields.next()?.parse().ok()?;
        let model = fields.next()?;
        let angle: f32 = fields.next()?.parse().ok()?;
        let lift: f32 = fields.next()?.parse().ok()?;
        if fields.next().is_some() || model.is_empty() || model.len() > 80
            || !model.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            || !(0.0..360.).contains(&angle) || !(-3.0..=3.).contains(&lift)
            || out.iter().any(|s: &Sample| s.id == id || s.model == model) {
            return None;
        }
        out.push(Sample { id, model: model.to_owned(), angle, lift });
    }
    Some(out)
}

fn preview(id: u16) -> Option<&'static Sample> {
    static ITEMS: std::sync::OnceLock<Vec<Sample>> = std::sync::OnceLock::new();
    ITEMS.get_or_init(|| switch("LARP_PANDAKEA_SAMPLES").and_then(|s| samples(&s)).unwrap_or_default())
        .iter().find(|s| s.id == id)
}

fn slots(id: u16) -> usize {
    if preview(id).is_some() { 1 } else { plan::CATALOG[id as usize].slots() }
}

fn angle(id: u16) -> f32 {
    match id {
        1 => 180.,
        58 | 64 | 91 => 270.,
        _ => 0.,
    }
}

/// Frame the projected corners, including the near feet and far upper edge.
/// The game's field of view is vertical at the test fixture's 16:9 aspect.
fn frame([x, y, z]: [f32; 3], w: f32, d: f32, h: f32) -> ([f32; 4], [f32; 3]) {
    let span = w.max(1.65 * h).max(d * 1.15);
    let reach = (span * 0.95 + 0.47 * d).clamp(0.62, 3.65);
    let slope = if h < 0.15 {
        0.92
    } else if h < 0.8 {
        0.44
    } else {
        0.23
    };
    let up = (reach * slope).min((CENTER[2] + 2.2 - z).max(0.));
    let side = reach * 0.26;
    let flat = reach.hypot(side);
    let dist = flat.hypot(up);
    let mut tangent = 0.0_f32;
    for dx in [-0.5 * w, 0.5 * w] {
        for dy in [-0.5 * d, 0.5 * d] {
            let right = (reach * dx + side * dy) / flat;
            let back = (side * dx - reach * dy) / flat;
            for dz in [-0.5 * h, 0.5 * h] {
                let above = (dz * flat - back * up) / dist;
                let depth = dist - (back * flat + dz * up) / dist;
                tangent = tangent.max(above.abs().max(right.abs() * 9. / 16.) / depth.max(0.1));
            }
        }
    }
    let fov = (2. * (1.13 * tangent).atan().to_degrees()).clamp(22., 70.);
    ([x + side, y - reach, z + up, fov], [x, y, z])
}

fn view(id: u16) -> ([f32; 4], [f32; 3]) {
    if preview(id).is_some() {
        return frame([CENTER[0], CENTER[1], CENTER[2]+0.6], 1.6, 1.2, 1.2);
    }
    let [xmin, ymin, xmax, ymax] = plan::CATALOG[id as usize].bounds();
    let h = plan::height(id);
    let [x, y, z] = CENTER;
    frame([x, y, z + h * 0.5], xmax - xmin, ymax - ymin, h)
}

fn product(label: &str) -> Option<u16> {
    label
        .strip_prefix("pk")?
        .parse::<u16>()
        .ok()
        .filter(|&i| preview(i).is_some() || (i as usize) < plan::CATALOG.len())
}

/// # Safety
/// Only the live script thread may ask the game about loaded models.
pub(super) unsafe fn loaded_view(
    image: usize,
    s: &Rooms,
    label: &str,
) -> Option<([f32; 4], [f32; 3])> {
    let id = product(label)?;
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    for part in 0..slots(id) {
        let p = s.props.iter().find(|p| {
            p.extra == Some(HOME)
                && p.furniture == Some((KEY + u32::from(id), part as u8))
                && p.state == PropState::Made
        })?;
        // SAFETY: invoked from the same room tick that created this prop.
        let (lo, hi) = unsafe { super::dims(image, p.model) }?;
        let (sin, cos) = p.heading.to_radians().sin_cos();
        for x in [lo[0], hi[0]] {
            for y in [lo[1], hi[1]] {
                let v = [cos * x - sin * y, sin * x + cos * y];
                for i in 0..2 {
                    min[i] = min[i].min(p.at[i] + v[i]);
                    max[i] = max[i].max(p.at[i] + v[i]);
                }
            }
        }
        min[2] = min[2].min(p.at[2] + lo[2]);
        max[2] = max[2].max(p.at[2] + hi[2]);
    }
    let mid = std::array::from_fn(|i| (min[i] + max[i]) * 0.5);
    Some(frame(
        mid,
        max[0] - min[0],
        max[1] - min[1],
        max[2] - min[2],
    ))
}

// Private tests only. The idle check alone cannot move the player. A
// separate, matching sample request must opt in to the Belville shoot.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum AfterRun { Road, Ship }

pub(super) struct Handoff {
    mode: AfterRun,
    completed: bool,
    clear_since: Option<u64>,
    reported: bool,
}

impl Handoff {
    pub(super) fn requested() -> Option<Self> {
        let check = switch("LARP_AFTER_RUN_CHECK")?;
        if switch("LARP_TEST_DND").as_deref() != Some("1") { return None; }
        let mode = match check.as_str() {
            "road" if switch("LARP_LOT_ASK").is_some_and(|s|
                s.contains("653.5/-640.5/14.3/55@w214,leave@w222")) => AfterRun::Road,
            "ship" if switch("LARP_CRUISE_TEST").is_some_and(|s|
                s.contains("sail1@w306") && s.ends_with("ashore@w440")) => AfterRun::Ship,
            _ => return None,
        };
        Some(Self { mode, completed: false, clear_since: None, reported: false })
    }

    pub(super) fn mark(&mut self, mode: AfterRun) {
        if self.mode == mode { self.completed = true; }
    }

    fn shoot_window(&self, requested: &str, time: u64) -> Option<u64> {
        // Allow the last normal capture to complete. Never shorten the
        // streaming interval if the game takes too long to clean up.
        let end = match (self.mode, requested) {
            (AfterRun::Ship, "ship") => 459_000,
            (AfterRun::Road, "road") => 239_000,
            _ => return None,
        };
        (end..=end + 5_000).contains(&time).then_some(end + 36_000)
    }

    fn ready(&mut self, time: u64, clear: bool) -> bool {
        if !self.completed || self.reported || !clear {
            self.clear_since = None;
            return false;
        }
        let since = *self.clear_since.get_or_insert(time);
        self.reported = time.saturating_sub(since) >= 750;
        self.reported
    }
}

/// # Safety
/// Called on the maker thread with the current player.
pub(super) unsafe fn check_handoff(image: usize, me: [u64; 2], s: &mut Rooms, pos: [f32; 3], world: u64) {
    use super::{bribes, call, cruise};
    let Some(check) = &mut s.handoff else { return };
    if !check.completed || check.reported { return; }
    let (name, clear) = match check.mode {
        AfterRun::Road if world >= 224_000 => ("road", bribes::patrols_drained()
            && super::dist(pos, [653.5, -640.5, 14.3]) < 18.),
        AfterRun::Ship if world >= 442_000 => ("ship", s.made > 0 && s.made == s.deleted
            && s.failed == 0 && s.refused == 0 && s.going.is_empty() && s.props.is_empty()
            && cruise::ashore_and_drained(pos)),
        _ => return,
    };
    let shoot = switch("LARP_PANDAKEA_AFTER");
    let start = match shoot.as_deref() {
        Some(request) => match check.shoot_window(request, world) {
            Some(t) => Some(t),
            None => return,
        },
        None => None,
    };
    let foot = image + cruise::IS_PED_ON_FOOT;
    let seated = image + bribes::IN_ANY_VEHICLE;
    // SAFETY: same read-only player queries as the two source scenarios.
    let idle = clear && foot != 0 && seated != 0 && unsafe {
        call(foot, &me)[0] & 255 != 0
            && call(seated, &[me[0], me[1], 0, 0, 0])[0] & 255 == 0
    };
    if !check.ready(world, idle) { return; }
    tracing::info!("after run: {name} idle on foot true in vehicle false pending 0");
    let Some(start) = start else { return };
    if s.shots.is_some() || s.probing.is_some() || !s.probes.is_empty()
        || switch("LARP_CAPTURE").is_none() || switch("LARP_PANDAKEA_STUDIO").is_some()
        || !crate::shopentry::owned(HOME) { return; }
    let Some(items) = switch("LARP_PANDAKEA_SAMPLES").and_then(|v| samples(&v)) else { return };
    if !(1..=24).contains(&items.len()) { return; }
    let Some(shots) = studio_shots(items.iter().map(|item| item.id).collect(), start) else { return };
    // SAFETY: same maker thread as the normal room probe. Both prior
    // tasks are inactive and the player is on foot on the test copy.
    unsafe { super::put(image, me, [-1435.24, 2985.20, 15.20, 0.]); }
    crate::shophud::note_jump();
    tracing::info!("after run: {name} moved to Belville at -1435.24,2985.20,15.20,0 world {world}");
    s.probes.push(super::Probe {
        label: "studio".to_owned(),
        at: [-1436.85, 2988.70, 15.20],
        face: [-1435.70, 2993.25, 15.20],
        start: world + 13_000,
    });
    s.shots = Some(shots);
}

#[test]
fn handoff_needs_matching_completion_and_continuous_idle() {
    let mut h = Handoff { mode: AfterRun::Road, completed: false, clear_since: None, reported: false };
    h.mark(AfterRun::Ship);
    assert!(!h.ready(10, true));
    assert!(!h.ready(880, true));
    h.mark(AfterRun::Road);
    assert!(!h.ready(900, true));
    assert!(!h.ready(1500, false));
    assert!(!h.ready(1800, true));
    assert!(!h.ready(2549, true));
    assert!(h.ready(2550, true));
    assert!(!h.ready(4000, true));
}

#[test]
fn private_shoot_requires_the_matching_run_and_full_streaming_time() {
    for (mode, name, other, end) in [
        (AfterRun::Ship, "ship", "road", 459_000),
        (AfterRun::Road, "road", "ship", 239_000),
    ] {
        let h = Handoff { mode, completed: true, clear_since: None, reported: false };
        assert_eq!(h.shoot_window(other, end), None);
        assert_eq!(h.shoot_window(name, end - 1), None);
        assert_eq!(h.shoot_window(name, end), Some(end + 36_000));
        assert_eq!(h.shoot_window(name, end + 5_000), Some(end + 36_000));
        assert_eq!(h.shoot_window(name, end + 5_001), None);
    }
}

pub(super) fn schedule() -> Option<Shots> {
    let spec = switch("LARP_PANDAKEA_STUDIO")?;
    if switch("LARP_CAPTURE").is_none() || switch("LARP_ROOMS_PROBE").is_none() {
        return None;
    }
    let start = match switch("LARP_PANDAKEA_AFTER").as_deref() {
        None => START,
        Some("editor") if switch("LARP_PANDAKEA_SAMPLES").is_some()
            && switch("LARP_SHOP_PHONE_DRIVE").is_some() => AFTER_EDITOR,
        _ => return None,
    };
    let ids: Vec<u16> = if spec == "1" {
        (0..plan::CATALOG.len()).map(|k| k as u16).collect()
    } else {
        spec.strip_prefix("items=")?
            .split(',')
            .filter_map(|s| s.parse().ok())
            .filter(|&k| preview(k).is_some() || (k as usize) < plan::CATALOG.len())
            .take(256)
            .collect()
    };
    studio_shots(ids, start)
}

fn studio_shots(ids: Vec<u16>, start: u64) -> Option<Shots> {
    if ids.is_empty() {
        return None;
    }
    let list = ids
        .into_iter()
        .enumerate()
        .map(|(i, id)| {
            let (camera, target) = view(id);
            (
                format!("pk{id}"),
                camera,
                target,
                None,
                start + i as u64 * EACH,
            )
        })
        .collect();
    Some(Shots {
        list,
        each: EACH,
        next: 0,
        asked: false,
        off_at: None,
        studio: true,
    })
}

pub(super) fn stage(s: &Rooms, home: u32) -> Option<Vec<(u32, (u32, u8), Extra, bool)>> {
    let shots = s.shots.as_ref()?;
    if !shots.studio || home != HOME {
        return None;
    }
    // Keep the final item staged until the backend has read the last frame.
    let current = shots
        .list
        .get(shots.next)
        .or_else(|| shots.off_at.and_then(|_| shots.list.last()))?;
    let (label, _, _, _, t) = current;
    // The capture backend consumes requests asynchronously. Keep the last
    // product through its exposure, then give the next group a second to load.
    let now = menu::world_ms()?;
    let label = if now + 1000 < *t {
        &shots.list.get(shots.next.checked_sub(1)?)?.0
    } else {
        label
    };
    let id = product(label)?;
    if let Some(sample) = preview(id) {
        let mut at = CENTER;
        at[2] += sample.lift;
        let e = Extra { model: mm3(&sample.model), at, heading: sample.angle, nosnap: true, tilt: 0. };
        return Some(vec![(HOME, (KEY + u32::from(id), 0), e, false)]);
    }
    let [x0, y0, x1, y1] = plan::CATALOG[id as usize].bounds();
    let heading = angle(id);
    let (sin, cos) = heading.to_radians().sin_cos();
    let placement = plan::Placement {
        kind: id,
        x: CENTER[0] - 0.5 * (cos * (x0 + x1) - sin * (y0 + y1)),
        y: CENTER[1] - 0.5 * (sin * (x0 + x1) + cos * (y0 + y1)),
        heading,
    };
    Some(
        plan::pieces(&[placement])
            .into_iter()
            .enumerate()
            .map(|(index, (name, mut at, heading))| {
                at[2] += CENTER[2];
                let e = Extra {
                    model: mm3(name),
                    at,
                    heading,
                    nosnap: true,
                    tilt: 0.,
                };
                (HOME, (KEY + u32::from(id), index as u8), e, false)
            })
            .collect(),
    )
}

/// # Safety
/// Called from the room tick on the script thread with a live game image.
pub(super) unsafe fn report(image: usize, s: &Rooms, label: &str) {
    let Some(id) = product(label) else { return };
    let expected = slots(id);
    let made = s
        .props
        .iter()
        .filter(|p| {
            p.extra == Some(HOME)
                && p.furniture.is_some_and(|(key, _)| key == KEY + id as u32)
                && p.state == PropState::Made
        })
        .count();
    tracing::info!("Pandakea: studio {id} ready {made}/{expected}");
    if made == expected {
        if let Some(sample) = preview(id) {
            let name = &sample.model;
            // SAFETY: same live image and script context as the caller.
            let bounds = unsafe { super::dims(image, mm3(name)) };
            tracing::info!("Pandakea: measured {id} {name} box {bounds:?}");
            return;
        }
        let at = plan::Placement {
            kind: id,
            x: 0.,
            y: 0.,
            heading: 0.,
        };
        for (name, _, _) in plan::pieces(&[at]) {
            // SAFETY: same live image and script context as the caller.
            let bounds = unsafe { super::dims(image, mm3(name)) };
            tracing::info!("Pandakea: measured {id} {name} box {bounds:?}");
        }
    }
}

#[test]
fn sample_batches_require_distinct_identifiers_and_sane_transforms() {
    assert_eq!(samples("108:prop_test:0:0,256:chair_2:90:0.3").unwrap().len(), 2);
    for bad in ["", "1:x:0:0,1:y:0:0", "1:x:0:0,2:x:0:0", "65536:test:0:0", "1:../test:0:0", "1:x:0:NaN"] {
        assert!(samples(bad).is_none());
    }
}

#[test]
fn studio_fits_the_lit_room() {
    for k in 0..plan::CATALOG.len() {
        let (camera, at) = view(k as u16);
        assert!(camera.iter().chain(&at).all(|n| n.is_finite()));
        assert!(camera[2] < 17.1 && camera[1] > 2989.0);
    }
}
