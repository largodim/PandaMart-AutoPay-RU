//! Manual interior view and private return-walk camera. The support travels
//! exactly with the passenger, without the pitch and roll of the helm boat.
//! Let the lift's existing camera take over on both rides.
use crate::shoprooms::{self as rooms, stretch};
use super::{Rooms, World, car, deck, walkway, levels::Stop, PLATE_TOP, call, place};
use std::sync::{Mutex, atomic::{AtomicBool, AtomicU64, Ordering}};

type Point = [f32; 2];
type Handle = [u64; 2];

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Lens {
    Film(usize),
    Passenger(Stop),
}

struct Shot {
    owner: u32,
    camera: i32,
    plate: Handle,
    lens: Lens,
    reach: f32,
    report: u64,
    rail: Option<u64>,
    next: u64,
}

static SHOT: Mutex<Option<Shot>> = Mutex::new(None);
static ACTIVE: AtomicBool = AtomicBool::new(false);

// The stock chase view passes through the side of the narrow Deck 14
// crossing before the aft lift. Leave the open track and pool view alone.
fn passenger_zone(stop: Stop, [f, r]: Point) -> bool {
    walkway::lower(stop) || (stop == Stop::Top
        && (-123.75..=-116.5).contains(&f) && (-4.5..=14.5).contains(&r))
}

pub(super) fn request(w: &World) -> Option<(Handle, Lens, Point)> {
    // The legacy camera expects a plate centred under the player. The
    // native controller parks that plate, or hands it to another floor.
    // Leave the chase camera active. Ride cameras have their own owner.
    if deck::routes::active(w) { return None; }
    let walk = w.walk.as_ref()?;
    let levels = w.levels.as_ref()?;
    if w.ashore || w.fade.is_some() || walk.ride.moving() { return None; }
    let (lens, at) = if let Some((n, at)) = walk.film_step() {
        w.voyage.as_ref()?;
        (Lens::Film(n), at)
    } else {
        if super::menu::screen() != super::menu::Screen::Away
            || super::menu::phone() { return None; }
        let p = walk.passenger_at()?;
        if !passenger_zone(levels.at, walkway::add(levels.at.offset(), p)) { return None; }
        (Lens::Passenger(levels.at), p)
    };
    Some((levels.support()?, lens, walkway::add(levels.at.offset(), at)))
}

// Only the scripted return walk needs a turn cue. Give the game's turn
// animation four seconds, then close any remaining angle at walking speed.
// The film path uses the aft lift whose doors face along the ship.
pub(super) fn face_exit(ride: car::Ride, hull: f32, ped: f32, dt: u64) -> Option<(f32, bool)> {
    let car::Ride::Riding(ms) = ride else { return None };
    if ms < 2000 || !hull.is_finite() || !ped.is_finite() { return None; }
    let tau = std::f32::consts::TAU;
    if ms < 6000 { return Some((hull.rem_euclid(tau), false)); }
    let (s, c) = (hull - ped).sin_cos();
    let limit = 0.0011 * dt.min(100) as f32;
    let angle = ped + s.atan2(c).clamp(-limit, limit);
    Some((angle.rem_euclid(tau), true))
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

// Length along the route, rather than a straight offset behind the
// current heading. The lens follows through a doorway before turning.
fn trail(n: usize, p: Point, distance: f32) -> Point {
    const CORNERS: &[(usize, Point)] = &[
        (30, [-100.50, -0.50]), (31, [-100.50, 3.50]), (32, [-107.125, 3.50]),
        (33, [-107.125, 1.125]), (40, [-117.50, 1.125]), (41, [-117.50, 7.50]),
        (42, [-119., 9.]), (44, [-119., 13.]),
        (46, [-124., 13.]), // rear of the car on the return, look toward the doors
        (48, [-119.5, 13.]), (49, [-117.5, 7.]), (50, [-117.5, -6.]),
        (51, [-108., -8.]), (52, walkway::PORT_BEND), (53, walkway::PORT_LANE),
        (54, walkway::RAIL_TURN),
    ];
    let mut q = p;
    let mut remaining = distance;
    for &(k, a) in CORNERS.iter().rev() {
        if k > n { continue; }
        let [f, r] = walkway::sub(a, q);
        let length = f.hypot(r);
        if length > remaining {
            return [q[0] + remaining*f/length, q[1] + remaining*r/length];
        }
        q = a;
        remaining -= length;
        if k == 46 { break; }
    }
    q
}

// All positions are relative to the passenger's *floor*, in hull axes.
fn view(n: usize, p: Point, seconds: f32) -> ([f32; 3], [f32; 3], f32) {
    let outside = if n >= 50 { ease((p[0] + 117.5) / 7.) } else { 0. };
    let distance = 1.52 + outside * 1.15;
    let mut eye = trail(n, p, distance);
    if n == 30 { eye[1] = p[1] - 1.45; }
    let [f, r] = walkway::sub(eye, p);
    let slope = if n < 46 {
        walkway::height(Stop::Passage, eye) - walkway::height(Stop::Passage, p)
    } else { 0. };
    // The final cross-deck leg already brings the lens behind the
    // passenger. Ease into a shoulder view at a fixed distance instead
    // of adding a second setback that would take it across the lane.
    let pan = ease(seconds / 4.8);
    let drift = ease((seconds - 4.8) / 20.);
    let from = [
        f * (1. - pan) + (-0.95 + 1.05 * drift) * pan,
        (r + 0.16 * outside) * (1. - pan) + (2.13 + 0.16 * drift) * pan,
        2.10 + slope + 0.10 * outside - 0.17 * pan,
    ];
    // Aim along the lane until the rail. The pad driver uses this
    // same bearing to keep the walking animation facing forward.
    let at = [0.41 * outside + 0.24 * pan, -0.45 * outside - 0.63 * pan, 1.22 + 0.20 * outside + 0.10 * pan];
    (from, at, 69. - 13. * outside)
}

const FOLLOW: f32 = 1.75;

// Cast from the shoulders toward the camera, stopping at the *first*
// obstruction. Checking the endpoint alone can see through a corner.
// Retract immediately, but ease back into the corridor after a doorway.
fn passenger(stop: Stop, p: Point, bearing: f32, pitch: f32, limit: f32) -> ([f32; 3], [f32; 3], f32) {
    let (s, c) = bearing.sin_cos();
    let floor = |q| walkway::height(stop, q);
    let z = floor(p);
    let mut reach = 0.;
    for i in 1..=35 {
        let d = (i as f32 * 0.05).min(limit);
        let q = [p[0] - c*d, p[1] + s*d];
        let clear = if stop == Stop::Top { walkway::promenade_lens(q) } else { walkway::lower_lens(q) };
        if !clear { break; }
        reach = d;
        if d >= limit { break; }
    }
    // Keep a sightline over the head when the wall is close and follow
    // the change of tread height when looking up or down the stairs.
    let df = -c * reach;
    let dr = s * reach;
    let rise = floor([p[0] + df, p[1] + dr]) - z;
    let tight = ease(1. - reach / FOLLOW);
    let look = pitch.clamp(-1., 1.).tan();
    let eye = (1.93 + 0.18*tight - reach*look).clamp(0.46, 2.12) + rise;
    let focus = 1.34 + 0.46*tight + 0.40*look;
    ([df, dr, eye], [0.4*c, -0.4*s, focus], 70. + 12.*tight)
}

// The maker owns the script camera. Use the same world-offset attachment
// as the lift and keep both endpoints relative to the same live plate.
unsafe fn aim(image: usize, shot: &mut Shot, at: Point, now: u64) {
    let [a, b] = shot.plate;
    let elapsed = shot.rail.map_or(0., |t| now.saturating_sub(t) as f32 * 0.001);
    unsafe {
        let h = f32::from_bits(call(image + super::GET_HEADING, &[a, b])[0] as u32);
        if !h.is_finite() { return; }
        let (eye, target, fov) = match shot.lens {
            Lens::Film(n) => view(n, at, elapsed),
            Lens::Passenger(stop) => {
                let Some((pitch, yaw)) = deck::look(image) else { return };
                let dt = now.saturating_sub(shot.next.saturating_sub(7)).min(50);
                let pose = passenger(stop, at, yaw - h, pitch, shot.reach + dt as f32 * 0.003);
                shot.reach = pose.0[0].hypot(pose.0[1]);
                if now >= shot.report {
                    shot.report = now + 1000;
                    if super::super::switch("LARP_CRUISE_WALK").as_deref() == Some("1") {
                        tracing::info!("cruise lens: at {at:.2?} yaw {yaw:.4} pitch {pitch:.4} hull {h:.4} eye {:.2?}", pose.0);
                    }
                }
                pose
            }
        };
        shot.next = now + 7;
        let coords = |[f, r, z]: [f32; 3]| place(deck::world([0.; 3], h, [f, r], z + PLATE_TOP));
        let (q, t) = (coords(eye), coords(target));
        let id = shot.camera as u32 as u64;
        call(image + stretch::ATTACH_CAM, &[id, a, b, q[0], q[1], 0]);
        call(image + stretch::POINT_CAM_AT_ENTITY, &[id, a, b, t[0], t[1], 0]);
        call(image + rooms::SET_CAM_FOV, &[id, super::f(fov)]);
    }
}

// Called on the rig pass. Update only on the camera's owning script,
// including calls inside the normal 100 ms movement interval.
pub(in crate::shoprooms) unsafe fn frame(image: usize, walk: stretch::Walk, now: u64) {
    if !ACTIVE.load(Ordering::Relaxed) || walk.riding { return; }
    let Ok(mut guard) = SHOT.try_lock() else { return };
    let Some(shot) = guard.as_mut() else { return };
    if now < shot.next || walk.support != Some(shot.plate) { return; }
    unsafe {
        if call(image + rooms::THREAD_ID, &[])[0] as u32 != shot.owner { return; }
        aim(image, shot, walkway::add(walk.offset, walk.step), now);
    }
}

pub(super) unsafe fn update(image: usize, s: &mut Rooms, request: Option<(Handle, Lens, Point)>, now: u64) {
    // Release the lower-deck camera to the game's weapon wheel or aim
    // camera. Let the exit animation finish before taking it back.
    static RESUME: AtomicU64 = AtomicU64::new(0);
    let request = request.filter(|(_, lens, _)| {
        if !matches!(lens, Lens::Passenger(_)) { return true; }
        if larp_hle::settings::shop::walk_controls().2 {
            RESUME.store(now + 350, Ordering::Relaxed);
        }
        now >= RESUME.load(Ordering::Relaxed)
    });
    if request.is_none() && !ACTIVE.load(Ordering::Relaxed) { return; }
    let mut guard = SHOT.lock().unwrap_or_else(|e| e.into_inner());
    // The next maker may inherit the rooms state after its predecessor
    // has gone away. Never reattach or destroy that script's handle.
    if guard.as_ref().is_some_and(|shot| shot.camera == s.cam
        && !s.maker.is_some_and(|maker| maker.thread == shot.owner)) {
        unsafe { rooms::cam_off(image, s) };
        s.cam = 0;
    }
    if guard.as_ref().is_some_and(|shot| shot.camera != s.cam) {
        *guard = None;
        ACTIVE.store(false, Ordering::Relaxed);
    }
    let Some((plate, lens, p)) = request.filter(|_| s.shots.is_none()) else {
        if let Some(shot) = guard.take() {
            ACTIVE.store(false, Ordering::Relaxed);
            unsafe {
                rooms::cam_off(image, s);
                call(image + rooms::DESTROY_CAM, &[shot.camera as u64, 0]);
            }
            s.cam = 0;
            match shot.lens {
                Lens::Film(_) => tracing::info!("cruise film: camera released"),
                Lens::Passenger(_) => tracing::info!("cruise lens: released"),
            }
        }
        return;
    };
    if guard.is_none() {
        let Some(owner) = s.maker.map(|m| m.thread) else { return };
        if matches!(lens, Lens::Passenger(_)) && unsafe { deck::look(image) }.is_none() { return; }
        if s.lift_cam.is_some() { unsafe { car::ride_view(image, s, None) }; }
        if s.cam_on || !car::camera_available(image) || image + rooms::THREAD_ID == 0 { return; }
        let at = unsafe { rooms::unplace(&call(image + super::GET_COORDS, &[plate[0], plate[1], 1])) };
        if !unsafe { rooms::cam_point(image, s, [at[0], at[1], at[2] + 4.], at, 69.) } { return; }
        *guard = Some(Shot { owner, camera: s.cam, plate, lens, reach: FOLLOW, report: 0, rail: None, next: 0 });
        ACTIVE.store(true, Ordering::Relaxed);
        match lens {
            Lens::Film(segment) => tracing::info!("cruise film: camera attached on segment {segment}"),
            Lens::Passenger(_) => tracing::info!("cruise lens: attached"),
        }
    }
    if let Some(shot) = guard.as_mut() {
        shot.lens = lens;
        shot.plate = plate;
        if lens == Lens::Film(55) && shot.rail.is_none() {
            shot.rail = Some(now);
            tracing::info!("cruise film: looking over the rail");
        }
        if shot.next == 0 {
            unsafe { aim(image, shot, p, now) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn aft_lobby_retracts_the_player_camera_on_the_correct_floor() {
        for p in [[-117.506, -2.089], [-117.496, -1.522], [-117.496, -1.448]] {
            assert!(passenger_zone(Stop::Top, p));
            assert!(!passenger_zone(Stop::Outside(3), p));
            let (eye, aim, _) = passenger(Stop::Top, p, 3.032 - 6.2404, -0.13, FOLLOW);
            assert!((0.5..=0.8).contains(&eye[0]) && aim[0] < 0. && eye[2] > 1.9);
            for i in 0..=20 {
                let u = i as f32 / 20.;
                let q = [0, 1].map(|k| p[k] + u * eye[k]);
                assert!(walkway::promenade_lens(q), "{q:?}");
            }
        }
        assert!(passenger_zone(Stop::Top, [-118.53, 10.07]));
        assert!(!passenger_zone(Stop::Top, [-117.5, -6.]));
        assert!(!passenger_zone(Stop::Top, [-75., -4.5]));
        assert!(walkway::promenade_lens([-123.3, 13.]));
    }

    #[test]
    fn manual_camera_tracks_the_slope_and_looks_both_ways() {
        let p = [-112., 1.125];
        for bearing in [0., std::f32::consts::PI] {
            let (eye, target, _) = passenger(Stop::Passage, p, bearing, 0., FOLLOW);
            assert!(eye[0].abs() > 1.7 && eye[0]*target[0] < 0.);
            let rise = walkway::height(Stop::Passage, [p[0] + eye[0], p[1]])
                - walkway::height(Stop::Passage, p);
            assert!((eye[2] - rise - 1.93).abs() < 0.01);
            assert!(passenger(Stop::Passage, p, bearing, 0.3, FOLLOW).0[2] < eye[2]);
        }
    }

    #[test]
    fn landing_camera_clears_the_open_staff_door_during_free_look() {
        // Measured player, yaw and plate heading during the turn at anchor.
        let p = [-117.48, 1.13];
        for yaw in [-2.0325, -2.274, -2.037] {
            let (eye, _, _) = passenger(Stop::Lobby, p, yaw - 6.2383, 0., FOLLOW);
            assert!(p[1] + eye[1] >= 0.73 && eye[2] > 2.);
            assert!(eye[0].hypot(eye[1]) >= 0.39);
        }
        assert!(walkway::lower_lens([-116.274, 1.125]));
        assert!(!walkway::lower_lens([-116.274, 1.64]));
    }

    #[test]
    fn camera_stays_in_front_of_the_luggage_rail_during_a_turn() {
        for (p, yaw, h) in [([-103.56, 3.37], -1.9692, 3.0763), ([-104.37, 3.58], -1.968, 2.9791)] {
            let (eye, _, _) = passenger(Stop::Passage, p, yaw - h, 0., FOLLOW);
            assert!(p[1] + eye[1] <= 3.77);
            assert!(eye[2] > 2.04);
        }
        assert!(walkway::lower_lens([-105.5, 4.0]));
    }

    #[test]
    fn manual_camera_cannot_cross_either_stair_wall() {
        for bearing in [std::f32::consts::FRAC_PI_2, -std::f32::consts::FRAC_PI_2] {
            let (eye, target, _) = passenger(Stop::Passage, [-112., 1.125], bearing, 0., FOLLOW);
            assert!((0.48..=0.81).contains(&eye[1].abs()));
            assert!(eye[1]*target[1] < 0. && eye[2] > 2.);
        }
        assert!(!walkway::lower_lens([-112., 3.4]));
        assert!(walkway::lower_lens([-112., 1.8]));
        assert!(walkway::lower_lens([-123.3, 13.]));
        assert!(!walkway::lower_lens([-124., 13.]));
        let (eye, _, _) = passenger(Stop::Passage, [-112., 1.125], 0., 0., 0.72);
        assert!((eye[0] + 0.72).abs() < 0.001);
    }

    #[test]
    fn passenger_turns_in_the_car_before_the_return_walk() {
        use car::Ride::*;
        assert!(face_exit(Ready, 1., 2., 50).is_none());
        assert!(face_exit(Leaving, 1., 2., 50).is_none());
        assert!(face_exit(Riding(1999), 1., 2., 50).is_none());
        assert_eq!(face_exit(Riding(2000), 1., 2., 50), Some((1., false)));
        let mut ped = 6.;
        for t in (6000..14000).step_by(100) {
            let (next, apply) = face_exit(Riding(t), 8.87, ped, 100).unwrap();
            let (s, c) = (next - ped).sin_cos();
            assert!(apply && s.atan2(c).abs() < 0.111);
            ped = next;
        }
        assert!((ped - (8.87_f32 - std::f32::consts::TAU)).abs() < 0.001);
    }

    #[test]
    fn interior_lens_follows_the_stairs_and_stays_inside_the_car() {
        let (eye, _, _) = view(36, [-111.5, 1.125], 0.);
        assert!(eye[0] > 1.5 && eye[1].abs() < 0.01 && eye[2] < 1.2);
        let (eye, _, _) = view(46, [-123.30, 13.], 0.);
        assert!(eye[0] < -0.6 && eye[0] >= -0.71 && eye[1].abs() < 0.01);
    }
    #[test]
    fn lens_and_sightline_clear_the_cabanas_through_the_turn() {
        let clear = |mark, p: Point, time| {
            let (eye, target, _) = view(mark, p, time);
            for j in 0..=20 {
                let t = j as f32 / 20.;
                let at = [0, 1].map(|k| p[k] + eye[k] + (target[k] - eye[k]) * t);
                assert!(!super::super::levels::cabana_at(at), "{mark} at {p:?}: {at:?}");
            }
        };
        for (mark, a, b) in [
            (52, walkway::PORT_BEND, walkway::PORT_LANE),
            (53, walkway::PORT_LANE, walkway::RAIL_TURN),
            (54, walkway::RAIL_TURN, walkway::RAIL_STOP),
        ] {
            for i in 0..=160 {
                let p = [0, 1].map(|k| a[k] + (b[k] - a[k]) * (i as f32 / 160.));
                clear(mark, p, 0.);
            }
        }
        for i in 0..300 {
            let time = i as f32 * 0.1;
            clear(55, walkway::RAIL_STOP, time);
            let (eye, target, _) = view(55, walkway::RAIL_STOP, time);
            assert!(target[1] < 0. && eye[1] > 0.);
            assert!(eye[1] <= 3. && (-1.20..0.5).contains(&eye[0]));
        }
    }
}
