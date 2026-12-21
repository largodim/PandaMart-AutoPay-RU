//! Measured locomotion in the local frame of the last *displayed* hull.
//! The passenger owns their walking animation, speed, heading and controls.
//! The two solid supports take turns. Never recenter one beneath its occupant.
use super::super::{Mode, WORLD, levels::Stop};
use super::*;
use std::sync::{Mutex, OnceLock};

type Entity = [u64; 2];
const PAD: Stop = Stop::Outside(5);
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Control {
    Waiting,
    Native,
    Mapped,
}

pub(in crate::shoprooms::cruise) fn active(w: &super::super::World) -> bool {
    w.walk.as_ref().is_some_and(|walk| walk.control == Control::Native)
}

// Production may select the physics controller, never the boarding commands.
// Only explicitly opted-in private tests use it in a scripted session.
pub(in crate::shoprooms) fn player_test() -> bool {
    static PLAYER: OnceLock<bool> = OnceLock::new();
    *PLAYER.get_or_init(|| switch("LARP_TEST_DND").as_deref() == Some("1")
        && switch("LARP_CRUISE_NATIVE_PLAYER").as_deref() == Some("1")
        && switch("LARP_CRUISE_TEST").is_some() && !trial())
}

pub(in crate::shoprooms) fn preferred() -> bool {
    static PLAYER: OnceLock<bool> = OnceLock::new();
    *PLAYER.get_or_init(|| trial() || (car::forward_enabled()
        && switch("PHONEMOD_CRUISE_NATIVE_WALK").as_deref() != Some("0")
        && switch("LARP_CRUISE_WALK").as_deref() != Some("0")
        && switch("LARP_STRETCH").is_none()
        && switch("LARP_CRUISE_NATIVE_HELM").is_none()
        && (switch("LARP_CRUISE_TEST").is_none() || player_test())))
}

pub(in crate::shoprooms) fn trial() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| {
        walkway::enabled()
            && switch("LARP_TEST_DND").as_deref() == Some("1")
            && switch("LARP_CRUISE_NATIVE_ROUTES").as_deref() == Some("1")
            && switch("LARP_CRUISE_TEST").is_some()
            && switch("LARP_STRETCH").is_none()
    })
}
struct Entry {
    name: String,
    stop: Stop,
    at: [f32; 2],
}
static NEXT: Mutex<Option<Entry>> = Mutex::new(None);

// Only the private harness can board a new station. A single placement
// between trials keeps setup separate from the movement being measured.
pub(in crate::shoprooms) fn request(text: &str) {
    if !trial() {
        return;
    }
    let mut fields = text.split(':');
    let name = fields.next().unwrap_or("");
    let (stop, mut at) = match name {
        "helm" | "longtrack" => (Stop::Top, [-30., -4.5]),
        "lobby" => (Stop::Lobby, [-117.5, 2.25]),
        "cabins" => (Stop::Cabins, [47.304, 5.5]),
        "passage" => (Stop::Passage, [-106.75, 3.375]),
        "stairs" => (Stop::Outside(0), [8.25, 8.75]),
        "theatre" => (Stop::Outside(1), [19.6, 10.5]),
        "track" => (Stop::Outside(2), [27.25, 24.5]),
        "sun" => (Stop::Outside(3), [-112.5, 6.75]),
        "pool" => (Stop::Outside(4), [-144.25, 8.5]),
        "pad" => (PAD, [110.4, 10.45]),
        "lowerstairs" => (Stop::Lobby, [-115.8, 1.125]),
        "lift" => (Stop::Lobby, [-123.32, 13.]),
        "forelift" => (Stop::Cabins, [42.62, 13.]),
        "finish" => (Stop::Top, [0.; 2]),
        _ => return,
    };
    if let (Some(a), Some(b)) = (fields.next(), fields.next()) {
        let (Ok(x), Ok(y)) = (a.parse::<f32>(), b.parse::<f32>()) else {
            return;
        };
        if (at[0] - x).hypot(at[1] - y) <= 10. {
            at = [x, y];
        }
    }
    *NEXT.lock().unwrap_or_else(|e| e.into_inner()) = Some(Entry {
        name: name.into(),
        stop,
        at,
    });
}

fn floor(stop: Stop, at: [f32; 2]) -> f32 {
    if stop == PAD {
        stop.center([0.; 3], 0.)[2]
    } else {
        walkway::height(stop, at)
    }
}
fn next_stop(prev: Stop, at: [f32; 2]) -> Stop {
    if prev == PAD || car::portal(prev, at) {
        prev
    } else {
        walkway::nearest(at, prev)
    }
}

#[derive(Default)]
pub(in crate::shoprooms) struct Surface {
    pub(in crate::shoprooms) id: Entity,
    pub(in crate::shoprooms) mobile: Entity,
    pub(in crate::shoprooms) pad: Entity,
    pub(in crate::shoprooms) lift: Option<Entity>,
    pub(in crate::shoprooms) anchor: [f32; 2],
    pub(in crate::shoprooms) reserve_at: Option<[f32; 2]>,
    pub(in crate::shoprooms) z: f32,
    pub(in crate::shoprooms) name: Option<String>,
    pub(in crate::shoprooms) next_pos: u64,
    pub(in crate::shoprooms) next_ray: u64,
    pub(in crate::shoprooms) board: Option<[f32; 2]>,
    pub(in crate::shoprooms) settle_after: u64,
    pub(in crate::shoprooms) retiring: bool,
    pub(in crate::shoprooms) lift_moving: bool,
    lift_wait: Option<(u64, f32)>,
    next_check: u64,
    last: u64,
}

// A passenger can be inside the threshold before the physics engine
// has acquired the cabin floor. Wait for stable relative height. Leaving
// the portal or dropping through the first contact restarts this window.
fn lift_settled(since: &mut Option<(u64, f32)>, now: u64, waiting: bool, height: f32) -> bool {
    if !waiting || !(2.94..=3.07).contains(&height) {
        *since = None;
        return false;
    }
    let (start, initial) = *since.get_or_insert((now, height));
    if (height - initial).abs() > 0.004 {
        *since = Some((now, height));
        return false;
    }
    now.saturating_sub(start) >= 300
}

// Sample long physics steps at less than half the survey grid spacing.
// This also enforces both corner checks and the upper theatre drop.
fn clear_stride(stop: Stop, from: [f32; 2], to: [f32; 2], door: bool) -> bool {
    let [f, r] = walkway::sub(to, from);
    if !f.is_finite() || !r.is_finite() || f.hypot(r) > 9.5 {
        return false;
    }
    let steps = ((f.abs().max(r.abs()) / 0.19).ceil() as u32).max(1);
    let mut last = from;
    for i in 1..=steps {
        let t = i as f32 / steps as f32;
        let p = if i == steps { to } else { walkway::add(from, [f * t, r * t]) };
        if walkway::constrain(stop, last, p, door) != p {
            return false;
        }
        last = p;
    }
    true
}

fn needs_swap(anchor: [f32; 2], at: [f32; 2]) -> bool {
    (anchor[0] - at[0]).abs() > 8.5 || (anchor[1] - at[1]).abs() > 3.7
}
impl Surface {
    pub(in crate::shoprooms) fn leave(&mut self) {
        self.retiring = self.id != [0; 2];
    }

    // No waiting on WORLD while holding the rig. Never invent a step when
    // a script call is missed. Vertical travel belongs to the moving floor.
    // SAFETY: only called in rig_frame on the script thread.
    pub(in crate::shoprooms) unsafe fn update(
        &mut self,
        image: usize,
        me: Entity,
        boat: Entity,
        measured: [f32; 2],
        actor_z: f32,
        foot: bool,
        now: u64,
    ) -> Option<stretch::Walk> {
        let mut lock = WORLD.try_lock().ok()?;
        let w = &mut *lock;
        if w.boat != boat
            || w.mode != Mode::Deck
            || w.ashore
            || w.travel.is_some()
            || w.pilot.is_some()
            || w.put_at.is_some()
            || w.sail.is_some_and(|(_, skip)| skip)
        {
            return None;
        }
        let scripted = trial();
        let first = !active(w) || self.id == [0; 2];
        if !scripted && (w.walk_failed || w.act.is_some() || w.take_helm
            || w.walk.as_ref().is_some_and(|walk| walk.control == Control::Mapped
                || (first && (!walk.manual() || now.saturating_sub(walk.survey_start) > 1500))))
        {
            return None;
        }
        let l = w.levels.as_mut()?;
        let spare = l.support()?;
        // Two spare floors, never the fixed helm anchor used by the crew.
        let main = l.plate(Stop::Lobby, [0; 2]);
        let pad = l.plate(PAD, [0; 2]);
        if [spare, main, pad].contains(&[0; 2])
            || !measured.iter().all(|x| x.is_finite())
            || !actor_z.is_finite()
        {
            return None;
        }
        let mut at = measured;
        let mut reset = false;
        let request = if scripted {
            NEXT.lock().unwrap_or_else(|e| e.into_inner()).take()
        } else {
            None
        };
        if let Some(entry) = request {
            if let Some(old) = self.name.take() {
                tracing::info!("native route: end {old} t {now}");
            }
            if entry.name != "finish" {
                self.name = Some(entry.name);
                at = entry.at;
                l.at = entry.stop;
                self.board = Some(at);
                self.next_pos = now;
                self.next_ray = now;
                reset = true;
            }
        }
        if !reset {
            let expected = if first {
                floor(l.at, at)
            } else {
                self.z + PLATE_TOP
            };
            // A fresh transfer can still report the old passenger pose. Do
            // not pull a plate off the ship after an exit, swim or flight.
            if !foot || (actor_z - expected - 1.).abs() > if first { 0.60 } else { 1.8 } {
                return None;
            }
            if let Some(watch) = w.walk.as_ref().filter(|watch| watch.ride.moving()) {
                at = walkway::add(l.at.offset(), watch.at);
            } else {
                let door = l.car_handle().is_some();
                if !scripted {
                    if first {
                        if !grounded(actor_z, expected - PLATE_TOP)
                            || !unsafe { l.native_ready(image, w.plate) }
                        {
                            return None;
                        }
                        self.next_check = now + 1000;
                    } else if let Some(watch) = w.walk.as_mut() {
                        let origin = l.at.offset();
                        let from = walkway::add(origin, watch.at);
                        let delta = walkway::sub(at, from);
                        // A hitch or a jump can skip several steps. Resume
                        // only after confirming contact on our own floor.
                        // Do not pull a swimmer or someone ashore back.
                        let gap = delta[0].hypot(delta[1]);
                        if gap > 1.8 {
                            if gap > 9.5 || !grounded(actor_z, self.z)
                                || image + super::super::super::LOS_PROBE == 0
                                || image + super::super::super::SHAPE_RESULT == 0 {
                                return None;
                            }
                            let p = unsafe { unplace(&call(image + GET_COORDS, &[me[0], me[1], 1])) };
                            let (status, hit, z, ent) = unsafe {
                                vertical_probe(image, me, p, p[2] + 0.25, p[2] - 2.)
                            };
                            if status != 2 || !hit || ent != self.id || !(0.82..=1.2).contains(&(p[2] - z)) {
                                return None;
                            }
                        }
                        let supported = now < self.next_check || {
                            self.next_check = now + 1000;
                            unsafe { l.native_ready(image, w.plate) }
                        };
                        let target = walkway::sub(at, origin);
                        let clear = clear_stride(l.at, from, at, door)
                            && unsafe { l.around_seats(image, watch.at, target) } == target;
                        if !supported || !clear || actor_z < self.z + PLATE_TOP + 0.58 {
                            // Reuse the last safe target and the normal mapped
                            // controller for the rest of this boarding.
                            watch.control = Control::Mapped;
                            watch.sample = ([watch.at[0], watch.at[1], 1.], now);
                            watch.input_frame = now;
                            watch.last = now;
                            self.retiring = true;
                            tracing::info!("native route: release t {now} clear {clear} supported {supported} at {at:.3?}");
                            return None;
                        }
                    }
                }
                if !walkway::surveyed(l.at, at, door) {
                    return None;
                }
            }
        }
        if reset || first {
            if !scripted {
                tracing::info!("native route: activated t {now}");
            }
            w.walk = Some(Watch {
                control: Control::Native,
                pace: Pace::default(),
                trace_back: false,
                trial: None,
                survey_start: now,
                path: 0,
                ride: car::Ride::Ready,
                lag: None,
                at: walkway::sub(at, l.at.offset()),
                last: now,
                input_frame: now,
                input_samples: 0,
                sample: ([0.; 3], now),
                next_log: now,
                trace: false,
                plate_z: floor(l.at, at) - PLATE_TOP,
            });
            self.reserve_at = None;
            self.mobile = main;
            self.pad = pad;
            self.id = if l.at == PAD { pad } else { main };
            self.settle_after = now;
            self.lift_wait = None;
            self.anchor = if l.at == PAD { PAD.offset() } else { at };
            self.z = floor(l.at, at) - PLATE_TOP;
        }
        let watch = w.walk.as_mut()?;
        let dt = now.saturating_sub(self.last).min(40);
        self.last = now;
        let stop = l.at;
        let next = watch.ride.arrive(stop).unwrap_or_else(|| {
            if watch.ride.moving() {
                stop
            } else {
                next_stop(stop, at)
            }
        });
        if stop != next {
            l.handoff(next);
        }
        let cabin = l.car_handle();
        let level = (actor_z - self.z - PLATE_TOP - 1.).abs() < 0.32;
        let waiting = !reset && cabin.is_some() && matches!(watch.ride, car::Ride::Ready)
            && car::portal(next, at);
        let ready = lift_settled(&mut self.lift_wait, now, waiting, actor_z - self.z);
        let riding = cabin.is_some()
            && !reset
            && (watch.ride.moving() || level)
            && (!waiting || ready)
            && watch.ride.advance(next, at, dt);
        self.lift_moving = riding;
        self.lift = cabin.filter(|_| riding || car::portal(next, at));
        let target = if riding {
            watch.ride.floor(next)
        } else {
            floor(next, at)
        };
        let z = target - PLATE_TOP;
        if riding || (z - self.z).abs() > 0.001 {
            self.settle_after = now + 300;
        }
        // The theatre aisle borders the upper surface, 3 m above it.
        // A sideways step must never catapult a passenger up a storey.
        if (z - self.z).abs() < 0.85 || riding || reset {
            self.z = z;
        }
        let delta = walkway::sub(at, self.anchor);
        // Stage the unoccupied floor parallel to the first one. Give it
        // the same hull motion before enabling contact. On the exchange
        // frame keep the outgoing floor moving through its final step.
        if self.id == pad || riding {
            self.reserve_at = None;
        } else if needs_swap(self.anchor, at) {
            self.id = if self.id == main { spare } else { main };
            let approach = self
                .reserve_at
                .filter(|&p| !needs_swap(p, at))
                .unwrap_or(at);
            self.reserve_at = Some(self.anchor);
            self.anchor = approach;
            tracing::info!("native route: handover t {now} at {at:.3?} deck {next:?}");
        } else if delta[0].abs() > 7.7 || delta[1].abs() > 3.15 {
            if self.reserve_at.is_none_or(|p| needs_swap(p, at)) {
                self.reserve_at = Some(at);
            }
        } else {
            self.reserve_at = None;
        }
        watch.at = walkway::sub(at, next.offset());
        watch.plate_z = self.z;
        watch.last = now;
        Some(stretch::Walk {
            offset: next.offset(),
            step: watch.at,
            z: self.z,
            enclosed: next.enclosed() || riding,
            support: Some(spare),
            rise: 0.,
            car: cabin.map(|e| (e, watch.ride.floor(next))),
            riding,
            followers: [[0; 2]; 4],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lift_waits_for_stable_footing_and_restarts_on_reentry() {
        let mut since = None;
        assert!(!lift_settled(&mut since, 0, true, 3.004));
        assert!(!lift_settled(&mut since, 65, true, 2.992));
        assert!(!lift_settled(&mut since, 310, true, 2.991));
        assert!(lift_settled(&mut since, 370, true, 2.993));
        assert!(!lift_settled(&mut since, 400, false, 2.993));
        assert!(!lift_settled(&mut since, 900, true, 3.007));
        assert!(!lift_settled(&mut since, 1200, true, 2.86));
        assert!(!lift_settled(&mut since, 1500, true, 3.007));
        assert!(lift_settled(&mut since, 1800, true, 3.007));
    }

    #[test]
    fn lift_release_retires_only_an_active_surface() {
        let mut surface = Surface::default();
        surface.leave();
        assert!(!surface.retiring);
        surface.id = [1, 2];
        surface.leave();
        assert!(surface.retiring);
        assert_eq!(surface.id, [1, 2]); // retained until collision is restored
    }

    #[test]
    fn native_clearance_checks_theatre_drop_and_lobby_steps() {
        assert!(clear_stride(Stop::Lobby, [-115.8, 1.125], [-115.4, 1.125], true));
        assert!(clear_stride(Stop::Outside(1), [19.6, 10.5], [22.5, 10.5], false));
        assert!(clear_stride(Stop::Outside(1), [19.6, 10.5], [20., 10.5], false));
        assert!(!clear_stride(Stop::Outside(1), [19.6, 10.5], [19.6, 11.2], false));
        assert!(!clear_stride(Stop::Top, [0., 0.], [f32::NAN, 0.], true));
        assert!(!clear_stride(Stop::Top, [0., 0.], [10., 0.], true));
    }

    #[test]
    fn safe_overlap_before_either_rim() {
        assert!(!needs_swap([1., 1.], [9., 4.5]));
        for p in [[10., 1.], [-8., 1.], [1., 5.], [1., -3.]] {
            assert!(needs_swap([1., 1.], p));
            assert!(!needs_swap(p, p));
        }
    }
    #[test]
    fn rejects_off_ship_and_wrong_deck() {
        assert!(walkway::surveyed(PAD, PAD.offset(), false));
        assert!(!walkway::surveyed(PAD, [20., 11.], false));
        assert!(walkway::surveyed(Stop::Lobby, [-117.5, 2.25], true));
        assert!(!walkway::surveyed(Stop::Lobby, [120., 0.], true));
        assert!(!walkway::surveyed(Stop::Top, [f32::NAN, 0.], true));
    }
    #[test]
    fn isolated_pad_and_lower_stairs_use_their_own_levels() {
        let at = [113.4, 10.45];
        assert_eq!(next_stop(PAD, at), PAD);
        assert_eq!(floor(PAD, at), 18.32);
        assert_eq!(floor(Stop::Lobby, [-114., 1.125]), 9.53);
        assert_eq!(floor(Stop::Passage, [-110., 1.125]), 6.53);
        assert_eq!(next_stop(Stop::Lobby, [-109.8, 1.125]), Stop::Passage);
        assert_eq!(next_stop(Stop::Passage, [-111., 1.125]), Stop::Lobby);
    }
}
