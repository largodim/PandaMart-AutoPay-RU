//! Animate only the room's movable weight after a successful game pin.
//! The native exercise controls the player, timing and cancellation. The
//! bench itself is the pinned anchor. Its separate bar is never pinned.

use super::{
    DOES_ENTITY_EXIST, GET_ENTITY_COORDS, GET_ENTITY_MODEL, GYM, GYM_PIECES, GymPiece, Prop,
    PropState, SET_ENTITY_COORDS_NO_OFFSET, SET_ENTITY_ROTATION, STATE, call, dist, mm3, place,
    unplace,
};
use crate::modaddr::Addr;
use crate::shop::joaat;
use std::sync::atomic::{AtomicU64, Ordering};

// Local VISE streaming-physics-ai reference and SHVI natives_full.hpp:
// GET_ENTITY_BONE_INDEX_BY_NAME(entity 2, name hash), then
// GET_WORLD_POSITION_OF_ENTITY_BONE(entity 2, index) -> packed Vec3.
pub(super) const BONE_INDEX: Addr = Addr(0x3c0_9b00);
pub(super) const BONE_POSITION: Addr = Addr(0x3c0_ccf0);
const IS_ATTACHED: Addr = Addr(0x3c0_dc90);
const COLLISION_DISABLED: Addr = Addr(0x3c0_9ca0);
const SET_COLLISION: Addr = Addr(0x3c1_34d0);
const GET_ROTATION: Addr = Addr(0x3c0_a7b0);
const BAR: &str = "prop_am_barbell_benchpress_castiron_01a";
// At rest the shared grip reads 13.5 cm above the prop origin. The
// visible shaft must pass through that grip when off the rack as well.
const SHAFT_HEIGHT: f32 = 0.135;
const HANDS: [[u32; 2]; 2] = [
    [joaat(b"ph_l_hand"), joaat(b"ph_r_hand")],
    [joaat(b"skel_l_hand"), joaat(b"skel_r_hand")],
];

type Point = [f32; 3];
type Handle = [u64; 2];

static NEXT: AtomicU64 = AtomicU64::new(u64::MAX);

pub(super) fn wake() {
    NEXT.store(0, Ordering::Release);
}

pub(super) fn is_lift(model: u64) -> bool {
    [0, 1, 3].iter().any(|&i| model == mm3(GYM_PIECES[i]))
}

fn weight(piece: GymPiece, props: &[Prop]) -> Option<&Prop> {
    let made = |p: &&Prop| p.state == PropState::Made && p.entity != [0; 2];
    let anchor = props.iter().filter(made).find(|p| p.entity == piece.entity && p.model == piece.model)?;
    if piece.model != mm3(GYM_PIECES[3]) {
        return is_lift(piece.model).then_some(anchor);
    }
    // The bar rests 0.57 m behind and 0.86 m above the bench origin.
    let bar = mm3(BAR);
    props.iter().filter(made).find(|p| {
        p.room == anchor.room && p.model == bar
            && (p.at[2] - anchor.at[2] - 0.86).abs() < 0.15
            && (p.at[0] - anchor.at[0]).hypot(p.at[1] - anchor.at[1]) < 0.85
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Pose {
    at: Point,
    radians: Point,
}

// Wait for a two-handed grip near the resting handle, then track that
// grip through the whole rep. Never move the prop on approach alone.
fn pose(rest: Pose, handle_height: f32, hands: [Point; 2], held: bool) -> Option<Pose> {
    let [a, b] = hands;
    let span = dist(a, b);
    let bar = handle_height == 0.;
    // During the bench exercise both PH hand bones point to the same
    // bar centre. Only the reach before and after the set has two distinct
    // targets. A direction derived from centimetres of jitter would spin
    // the bar, so preserve the rack axis through the entire exercise.
    let valid = if bar { 0.0..=0.08 } else { 0.025..=0.50 };
    if !valid.contains(&span) || (a[2] - b[2]).abs() > 0.28 {
        return None;
    }
    let mut grip = std::array::from_fn(|i| (a[i] + b[i]) * 0.5);
    let [x, y, z] = rest.at;
    let reach = dist(grip, [x, y, z + handle_height]);
    let limit = match (bar, held) {
        // A selected bar can already be at the chest when the game
        // resumes the animation. The rack is above and behind the grip.
        (true, false) if (z - 0.46..=z + 0.42).contains(&grip[2]) => 0.80,
        (true, false) => return None,
        (true, true) => 1.1,
        (false, false) => 0.32,
        (false, true) => 2.2,
    };
    if !reach.is_finite() || reach > limit {
        return None;
    }
    if bar {
        grip[2] -= SHAFT_HEIGHT;
        return Some(Pose { at: grip, radians: rest.radians });
    }
    // A symmetric handle has the same orientation after a half turn.
    // Use the hand span for yaw, keeping the nearest resting direction.
    let yaw = rest.radians[2];
    let turn = (b[1] - a[1]).atan2(b[0] - a[0]) - yaw;
    let yaw = yaw + (turn * 2.).sin().atan2((turn * 2.).cos()) * 0.5;
    // Bell origins are at the bottom. Pivot about the handle as the
    // hands swing out, keeping the bottom above the measured floor.
    let (s, c) = yaw.sin_cos();
    let forward = (grip[1] - y) * c - (grip[0] - x) * s;
    let pitch = (forward * 1.5).clamp(-1.2, 1.2)
        * ((grip[2] - z - handle_height) * 2.).clamp(0., 1.);
    let offset = handle_height * pitch.sin();
    grip[0] -= s * offset;
    grip[1] += c * offset;
    grip[2] = (grip[2] - handle_height * pitch.cos()).max(z);
    Some(Pose { at: grip, radians: [pitch, 0., yaw] })
}

pub(super) struct Lift {
    piece: GymPiece,
    started: u64,
    player: Handle,
    entity: Handle,
    model: u64,
    hands: [u64; 2],
    rest: Pose,
    collision: bool,
    last_grip: Option<u64>,
    bar_contact: Option<u64>,
    next_sample: Option<u64>,
}

// The player brushes the bar while lying down, then lets go to choose a
// weight. Only a sustained grip moves it. Keep listening after that menu.
fn on_bar(contact: &mut Option<u64>, now: u64, near: bool) -> bool {
    if !near {
        *contact = None;
        return false;
    }
    now.saturating_sub(*contact.get_or_insert(now)) >= 180
}

unsafe fn exists(image: usize, e: Handle, model: u64) -> bool {
    unsafe {
        call(image + DOES_ENTITY_EXIST, &e)[0] & 255 != 0
            && call(image + GET_ENTITY_MODEL, &e)[0] == model
    }
}

impl Lift {
    unsafe fn begin(image: usize, player: Handle, piece: GymPiece, started: u64, props: &[Prop]) -> Option<Self> {
        let p = weight(piece, props)?;
        let entity = p.entity;
        if [BONE_INDEX, BONE_POSITION, IS_ATTACHED, COLLISION_DISABLED, SET_COLLISION,
            GET_ROTATION, SET_ENTITY_COORDS_NO_OFFSET, SET_ENTITY_ROTATION]
            .iter().any(|&key| image + key == 0) {
            return None;
        }
        // SAFETY: this is the script callback and both handles are checked.
        unsafe {
            if !exists(image, entity, p.model) || call(image + DOES_ENTITY_EXIST, &player)[0] & 255 == 0 {
                return None;
            }
            let hands = HANDS.iter().find_map(|pair| {
                let ids = pair.map(|key| call(image + BONE_INDEX, &[player[0], player[1], u64::from(key)])[0] as i32);
                (ids[0] > 0 && ids[1] > 0 && ids[0] != ids[1]).then(|| ids.map(|i| i as u64))
            })?;
            let [a, b] = entity;
            // Capture the actual ground-snapped position, never the
            // requested spawn height. GET returns degrees, SET uses radians.
            let at = unplace(&call(image + GET_ENTITY_COORDS, &[a, b, 1]));
            let radians = unplace(&call(image + GET_ROTATION, &[a, b, 2])).map(f32::to_radians);
            if dist(at, p.at) > 0.45 || !at.iter().chain(&radians).all(|v| v.is_finite()) {
                return None;
            }
            Some(Self {
                piece, started, player, entity, model: p.model, hands,
                rest: Pose { at, radians },
                collision: call(image + COLLISION_DISABLED, &entity)[0] & 255 == 0,
                last_grip: None,
                bar_contact: None,
                next_sample: (p.model == mm3(BAR) && super::switch("LARP_ROOMS_PROBE").is_some()).then_some(started),
            })
        }
    }

    unsafe fn put(&self, image: usize, pose: Pose) {
        let [a, b] = self.entity;
        let at = place(pose.at);
        let r = place(pose.radians);
        // Keep the regular room freeze. A direct pose on the frozen
        // weight avoids gravity between frames and preserves ownership.
        unsafe {
            call(image + SET_ENTITY_COORDS_NO_OFFSET, &[a, b, at[0], at[1], 0, 0, 0, 0]);
            call(image + SET_ENTITY_ROTATION, &[a, b, r[0], r[1], 2, 1]);
        }
    }

    unsafe fn restore(&self, image: usize) {
        if self.last_grip.is_none() {
            return;
        }
        // A native attachment or a deleted prop belongs to the game now.
        unsafe {
            if !exists(image, self.entity, self.model) {
                return;
            }
            let [a, b] = self.entity;
            if call(image + IS_ATTACHED, &self.entity)[0] & 255 == 0 {
                self.put(image, self.rest);
            }
            if self.collision {
                call(image + SET_COLLISION, &[a, b, 1, 1, 0]);
            }
            tracing::info!("gym motion: restored weight {:#x}", self.model);
        }
    }

    unsafe fn update(&mut self, image: usize, now: u64) -> bool {
        unsafe {
            if !exists(image, self.entity, self.model)
                || call(image + IS_ATTACHED, &self.entity)[0] & 255 != 0
                || call(image + DOES_ENTITY_EXIST, &self.player)[0] & 255 == 0 {
                return false;
            }
            let [a, b] = self.player;
            let hands = self.hands.map(|id| unplace(&call(image + BONE_POSITION, &[a, b, id])));
            let height = if self.model == mm3(BAR) { 0. } else if self.model == mm3(GYM_PIECES[0]) { 0.24 } else { 0.27 };
            let target = pose(self.rest, height, hands, self.last_grip.is_some());
            let bar = height == 0.;
            let checking = bar && now.saturating_sub(self.started) < 120_000;
            if self.next_sample.is_some_and(|next| now >= next) {
                let elapsed = now.saturating_sub(self.started);
                let delta = hands.map(|hand| std::array::from_fn::<_, 3, _>(|i| hand[i] - self.rest.at[i]));
                tracing::info!("gym probe: bar +{elapsed} ms, hands relative to rack {delta:.3?}, valid {}", target.is_some());
                self.next_sample = (elapsed < 24_000).then_some(now + 250);
            }
            if self.last_grip.is_none() && checking {
                if !on_bar(&mut self.bar_contact, now, target.is_some()) {
                    return true;
                }
            }
            let Some(target) = target else {
                if checking {
                    if self.last_grip.is_some_and(|t| now.saturating_sub(t) >= 400) {
                        self.restore(image);
                        self.last_grip = None;
                        self.bar_contact = None;
                    }
                    return true;
                }
                // Ignore one missing animation frame. On cancellation or
                // separation the weight goes back even without a prompt.
                return match self.last_grip {
                    Some(t) => now.saturating_sub(t) < 400,
                    None => now.saturating_sub(self.started) < 12_000,
                };
            };
            if self.last_grip.is_none() {
                let [a, b] = self.entity;
                // Yield if the title already picked the weight up.
                if dist(unplace(&call(image + GET_ENTITY_COORDS, &[a, b, 1])), self.rest.at) > 0.08 {
                    return false;
                }
                if self.collision {
                    call(image + SET_COLLISION, &[a, b, 0, 1, 0]);
                    if call(image + COLLISION_DISABLED, &self.entity)[0] & 255 == 0 {
                        call(image + SET_COLLISION, &[a, b, 1, 1, 0]);
                        return false;
                    }
                }
                tracing::info!("gym motion: tracking weight {:#x} with hand bones {:?}", self.model, self.hands);
            }
            self.last_grip = Some(now);
            self.put(image, target);
            true
        }
    }
}

/// # Safety
/// Called on the room script callback, before the slower prop scan.
pub(super) unsafe fn frame(image: usize, now: u64) {
    if now < NEXT.load(Ordering::Acquire) {
        return;
    }
    let Ok(mut world) = STATE.try_lock() else { return };
    let Some(room) = world.as_mut() else { return };
    let (active, player, started) = {
        let Ok(g) = GYM.try_lock() else { return };
        NEXT.store(now + 8, Ordering::Release);
        (g.active.filter(|p| is_lift(p.model)), g.player, g.started)
    };
    // Never call game functions while holding the pin lock.
    unsafe {
        if room.moving_weight.as_ref().is_some_and(|w| {
            Some(w.piece) != active || player != w.player || started != w.started
        }) && let Some(old) = room.moving_weight.take() {
            old.restore(image);
        }
        if let Some(piece) = active {
            if room.moving_weight.is_none() {
                room.moving_weight = Lift::begin(image, player, piece, started, &room.props);
                if room.moving_weight.is_none() {
                    tracing::debug!("gym motion: no movable prop or valid hand pair for {:#x}", piece.model);
                }
            }
            if let Some(lift) = room.moving_weight.as_mut() {
                if lift.update(image, now) {
                    return;
                }
                lift.restore(image);
                room.moving_weight = None;
            }
        }
    }
    // A later handoff can arrive while reading the pose. Only sleep if
    // this frame still belongs to the same set.
    let g = GYM.lock().unwrap_or_else(|e| e.into_inner());
    if g.started == started && g.player == player {
        NEXT.store(u64::MAX, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prop(model: &str, at: Point, id: u64) -> Prop {
        let mut p = Prop::new(mm3(model), at, 0., true, Some(3), 0, 0);
        p.state = PropState::Made;
        p.entity = [1, id];
        p
    }

    #[test]
    fn sky_loft_moves_the_bar_and_each_own_bell_only() {
        let mut props = [
            prop(GYM_PIECES[3], [-1027.10, -1011.11, 35.61], 1),
            prop(BAR, [-1026.87, -1010.59, 36.47], 2),
            prop(GYM_PIECES[0], [-1027.92, -1017.17, 35.61], 3),
            prop(GYM_PIECES[1], [-1028.48, -1016.97, 35.61], 4),
            prop(GYM_PIECES[2], [-1028., -1014., 35.61], 5),
        ];
        let pieces = props.each_ref().map(|p| GymPiece { model: p.model, at: p.at, entity: p.entity });
        for (anchor, movable) in [(0, 1), (2, 2), (3, 3)] {
            assert_eq!(weight(pieces[anchor], &props).unwrap().entity, props[movable].entity);
        }
        assert!(weight(pieces[4], &props).is_none());
        props[1].room = Some(4);
        assert!(weight(pieces[0], &props).is_none());
        props[1].room = Some(3);
        props[1].state = PropState::Deleted;
        assert!(weight(pieces[0], &props).is_none());
    }

    #[test]
    fn lying_down_can_touch_the_bar_before_the_weight_menu() {
        let mut contact = None;
        assert!(!on_bar(&mut contact, 3400, true));
        assert!(!on_bar(&mut contact, 3560, true));
        assert!(!on_bar(&mut contact, 3580, false));
        assert!(!on_bar(&mut contact, 17000, true));
        assert!(on_bar(&mut contact, 17180, true));
        assert!(!on_bar(&mut contact, 18000, false));
    }

    #[test]
    fn the_bench_uses_a_shared_bar_anchor_until_the_hands_separate() {
        let rest = Pose { at: [0.; 3], radians: [0., 0., 1.24] };
        for (held, hands) in [
            (false, [[-0.039, -0.009, 0.135], [-0.019, -0.009, 0.137]]),
            (true, [[-0.028, -0.292, 0.256], [-0.028, -0.291, 0.256]]),
            (true, [[-0.027, -0.465, -0.226], [-0.027, -0.465, -0.226]]),
        ] {
            let target = pose(rest, 0., hands, held).unwrap();
            assert_eq!(target.radians, rest.radians);
            let [x, y, z] = target.at;
            assert!(dist([x, y, z + SHAFT_HEIGHT], hands[0]) < 0.012);
        }
        assert!(pose(rest, 0., [[0.018, -0.454, 0.152], [-0.120, -0.118, 0.049]], true).is_none());
    }

    #[test]
    fn grip_begins_at_the_handle_and_tracks_the_rep() {
        let rest = Pose { at: [0.; 3], radians: [0.; 3] };
        let hands = |w: f32, y: f32, z: f32| [[-w, y, z], [w, y, z]];
        assert!(pose(rest, 0., hands(0.4, 0., 0.6), false).is_none());
        assert_eq!(pose(rest, 0., hands(0., 0., SHAFT_HEIGHT), false), Some(rest));
        assert!(pose(rest, 0., hands(0.4, 0., 0.), false).is_none());
        assert!(pose(rest, 0., hands(0., 0.85, -0.30), false).is_none());
        assert_eq!(pose(rest, 0., hands(0.01, 0., 0.6), true).unwrap().at, [0., 0., 0.6 - SHAFT_HEIGHT]);
        for height in [0.24, 0.27] {
            assert_eq!(pose(rest, height, hands(0.10, 0., height), false), Some(rest));
            let raised = pose(rest, height, hands(0.1, 0.6, 1.2), true).unwrap();
            assert!(raised.at[1] > 0.6 && raised.at[2] > 0.9 && raised.radians[0] > 0.);
            assert!(pose(rest, height, hands(0.45, 0., 1.), true).is_none());
            assert!(pose(rest, height, hands(0.1, 4., 1.), true).is_none());
            assert!(pose(rest, height, hands(0.1, f32::NAN, 1.), true).is_none());
        }
    }
}
