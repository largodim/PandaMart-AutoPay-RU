//! Aft and forward elevators on the moving ship. This is the model the original
//! ship brings to the doorway when the player calls an elevator.
use super::super::switch;
use super::{PROMENADE_Z, levels::Stop, walkway};

pub(super) const MODEL: u64 = 0x2d61_e850_2a06_7cec;
pub(super) const DOOR: [f32; 3] = [-121.975, 12.917, 9.53];
pub(super) const HEIGHT: f32 = 9.53;
// Project the forward cabin landing under the surveyed upper opening.
// Its two door faces are 3.377 m apart along the hull on the docked ship.
// Keep one vertical shaft without sliding the passenger at either end.
pub(super) const FORE_DOOR: [f32; 3] = [43.949, 12.996, HEIGHT];
pub(super) const CABIN_CENTER: [f32; 2] = [47.304, 10.496];
const DURATION: u64 = 14_000;

pub(super) fn enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| walkway::enabled() && switch("PHONEMOD_CRUISE_CAR").as_deref() == Some("1"))
}

pub(super) fn forward_enabled() -> bool {
    static FORE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FORE.get_or_init(|| enabled() && switch("PHONEMOD_CRUISE_FORE").as_deref() == Some("1"))
}

pub(super) fn forward(stop: Stop) -> bool {
    matches!(stop, Stop::Outside(2) | Stop::Cabins)
}

fn threshold(stop: Stop) -> [f32; 3] {
    if forward(stop) { FORE_DOOR } else { DOOR }
}

pub(super) fn portal(stop: Stop, [f, r]: [f32; 2]) -> bool {
    if forward(stop) {
        return (42.3..=46.65).contains(&f) && (12.68..=13.3).contains(&r);
    }
    matches!(stop, Stop::Lobby | Stop::Top) && (-123.62..=-119.75).contains(&f) && (12.65..=13.24).contains(&r)
}

#[derive(Default, Copy, Clone)]
pub(super) enum Ride {
    #[default]
    Ready,
    Riding(u64),
    Leaving,
}

impl Ride {
    pub(super) fn moving(self) -> bool {
        matches!(self, Self::Riding(_))
    }

    pub(super) fn floor(self, stop: Stop) -> f32 {
        let t = match self {
            Self::Riding(ms) => ms.min(DURATION) as f32 / DURATION as f32,
            _ => 0.,
        };
        // Smooth starts and stops. Largest rise per 100 ms is 29.2 cm.
        let fraction = t * t * (3. - 2. * t);
        if matches!(stop, Stop::Lobby | Stop::Passage | Stop::Cabins) {
            HEIGHT + (PROMENADE_Z - HEIGHT) * fraction
        } else {
            PROMENADE_Z - (PROMENADE_Z - HEIGHT) * fraction
        }
    }

    // Finish the frame at the destination height before changing the
    // passenger's coordinate system. Wait for a full exit before rearming.
    pub(super) fn arrive(&mut self, stop: Stop) -> Option<Stop> {
        if matches!(*self, Self::Riding(DURATION)) {
            *self = Self::Leaving;
            let to = match stop {
                Stop::Top => Stop::Lobby,
                Stop::Lobby => Stop::Top,
                Stop::Outside(2) => Stop::Cabins,
                Stop::Cabins => Stop::Outside(2),
                _ => return None,
            };
            tracing::info!("walk trial: car arrived at {}", to.title());
            Some(to)
        } else {
            None
        }
    }

    pub(super) fn advance(&mut self, stop: Stop, at: [f32; 2], dt: u64) -> bool {
        let depth = threshold(stop)[0] - at[0];
        match *self {
            Self::Leaving if depth <= -0.57 => *self = Self::Ready,
            Self::Ready if portal(stop, at) && depth >= 1.175 => {
                tracing::info!("walk trial: car leaving {} at {at:.2?}", stop.title());
                *self = Self::Riding(0);
            }
            Self::Riding(ms) => *self = Self::Riding((ms + dt.min(100)).min(DURATION)),
            _ => {}
        }
        self.moving()
    }
}

pub(super) fn camera_available(image: usize) -> bool {
    use crate::shoprooms::{self as rooms, stretch};
    stretch::follow_available(image)
        && [rooms::SCRIPT_OWNER, rooms::CREATE_CAMERA, rooms::SET_CAM_COORD, rooms::POINT_CAM_AT_COORD,
            rooms::SET_CAM_FOV, rooms::SET_CAM_ACTIVE, rooms::RENDER_SCRIPT_CAMS, rooms::DESTROY_CAM]
            .into_iter().all(|key| image + key != 0)
}

// The free camera can sit outside the shaft, behind an opaque wall.
// While the passenger cannot steer, attach a lens just inside the car.
// Release the attachment before another feature can reuse the camera.
pub(super) unsafe fn ride_view(image: usize, s: &mut super::Rooms, lift: Option<[u64; 2]>) {
    use crate::shoprooms::{self as rooms, stretch};
    if s.lift_cam.is_some_and(|id| id != s.cam) {
        s.lift_cam = None;
    }
    let Some(entity) = lift.filter(|_| s.shots.is_none()) else {
        if let Some(id) = s.lift_cam.take() {
            unsafe {
                rooms::cam_off(image, s);
                rooms::call(image + rooms::DESTROY_CAM, &[id as u64, 0]);
            }
            s.cam = 0;
            tracing::info!("cruise: lift view released");
        }
        return;
    };
    // Camera signatures are optional. Keep the free view if unavailable.
    if s.lift_cam.is_none() {
        if s.cam_on || !camera_available(image) { return; }
        let at = unsafe { rooms::unplace(&rooms::call(image + super::GET_COORDS, &[entity[0], entity[1], 1])) };
        if !unsafe { rooms::cam_point(image, s, [at[0], at[1], at[2] + 2.03], at, 72.) } { return; }
        s.lift_cam = Some(s.cam);
        tracing::info!("cruise: lift view attached");
    }
    unsafe { stretch::behind_frame(image, s.cam, entity, -0.16, 2.03, 1.26, 1.12) };
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn passenger_must_exit_before_the_car_can_return() {
        let mut ride = Ride::Ready;
        let mut stop = Stop::Top;
        for target in [Stop::Lobby, Stop::Top] {
            let at = [-123.3, 13.0];
            assert!(!ride.advance(stop, [-122., 13.0], 100));
            assert!(ride.advance(stop, at, 100));
            for _ in 0..140 {
                let prev = ride.floor(stop);
                assert!(ride.advance(stop, at, 300));
                assert!((ride.floor(stop) - prev).abs() < 0.30);
            }
            let final_z = ride.floor(stop);
            assert_eq!(ride.arrive(stop), Some(target));
            stop = target;
            assert!((ride.floor(stop) - final_z).abs() < 0.001);
            assert!(!ride.advance(stop, at, 100));
            assert!(!ride.advance(stop, [-121., 13.0], 100));
        }
    }
}
