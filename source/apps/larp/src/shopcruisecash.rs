//! One shared stash, accessed from different decks. Only the nearest
//! display uses script entities. The interaction works even on an empty
//! balance or when the room maker has no spare slots.

use super::super::{GET_ENTITY_MODEL, IS_MODEL_IN_CDIMAGE, Prop, PropState, RESERVE_FOR_GAME, Rooms, script_pool, stretch};
use super::{DOES_EXIST, FREEZE, call};
use crate::shopstash;

type Handle = [u64; 2];

// Floor centres in the same [forward, right, absolute height] frame as
// the moving rooms. Stay off the stair flight, lift thresholds, running
// lanes and the water in the pool.
pub(super) const SPOTS: [[f32; 3]; 7] = [
    [-100.00,  4.00,  6.53], // Deck 3, end of the stores passage
    [-117.75, 10.50,  9.53], // Deck 4, aft lobby
    [  48.65, 10.50,  9.53], // Deck 4, forward cabin landing
    [   4.25, -3.85, 36.76], // Port of the helm
    [ -47.00, 28.00, 36.76], // Starboard promenade
    [-112.00,  7.00, 39.76], // Sun deck, clear of the bar stools
    [-139.55, 18.90, 38.14], // Poolside landing
];

fn nearest([f, r, z]: [f32; 3]) -> Option<usize> {
    SPOTS.iter().enumerate().filter_map(|(i, &[x, y, floor])| {
        let d = (x - f).powi(2) + (y - r).powi(2);
        ((floor - z).abs() < 0.75 && d <= 15.0 * 15.0).then_some((i, d))
    }).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i)
}

fn available((used, total): (i32, u32), queued: usize) -> usize {
    if used < 0 || total > i32::MAX as u32 { return 0; }
    // The pool already counts Making and Late. Asked is still in the queue.
    let free = i64::from(total) - i64::from(used) - i64::from(RESERVE_FOR_GAME);
    (free.max(0) as usize).saturating_sub(queued).min(2)
}

struct Job {
    model: u64,
    origin: [f32; 3],
    since: u64,
    entity: Handle,
}

impl Job {
    fn matches(&self, p: &Prop) -> bool {
        p.model == self.model && p.at == self.origin && p.room.is_none() && p.extra.is_none() && p.until == u64::MAX
    }
}

pub(super) struct Cash {
    boat: Handle,
    spot: Option<usize>,
    jobs: Vec<Job>,
    mounted: usize,
    serial: u32,
    next: u64,
}

impl Cash {
    pub(super) const fn new() -> Self {
        Self { boat: [0; 2], spot: None, jobs: Vec::new(), mounted: 0, serial: 0, next: 0 }
    }

    fn retire(&mut self, props: &mut [Prop], now: u64, keep: usize) {
        for job in self.jobs.drain(keep..) {
            if let Some(p) = props.iter_mut().find(|p| job.matches(p)) {
                // The original maker polls any outstanding task and deletes
                // its result on its own script thread, even if it lands late.
                p.until = now;
            }
        }
    }

    pub(super) unsafe fn clear(&mut self, s: &mut Rooms, now: u64) {
        shopstash::ship_spot(None);
        if self.mounted != 0 {
            stretch::rig_cash(self.boat, Vec::new());
        }
        self.retire(&mut s.props, now, 0);
        self.mounted = 0;
        self.spot = None;
        self.boat = [0; 2];
        self.next = 0;
    }

    pub(super) unsafe fn tick(&mut self, image: usize, s: &mut Rooms, boat: Handle, b: [f32; 3], h: f32, local: [f32; 3], now: u64) {
        let Some(spot) = nearest(local).filter(|_| boat != [0; 2] && h.is_finite() && b.iter().all(|x| x.is_finite())) else {
            unsafe { self.clear(s, now) };
            return;
        };
        if self.boat != boat || self.spot != Some(spot) {
            unsafe { self.clear(s, now) };
            self.boat = boat;
            self.spot = Some(spot);
        }
        let [f, r, z] = SPOTS[spot];
        // The maker selects the deck and spot. The rig projects it on each
        // frame, even when the balance is zero or props are still streaming.
        shopstash::ship_spot(Some((boat, [f, r, z])));
        if now < self.next { return; }
        self.next = now + 150;

        let pieces = shopstash::ship_piles();
        // Each tier adds one piece. Keep the existing base through changes
        // and show a top layer only once all pieces underneath are present.
        let wanted = self.jobs.len().min(pieces.len());
        let mut keep = wanted;
        let mut ready = 0;
        for (i, job) in self.jobs.iter_mut().take(wanted).enumerate() {
            let Some(p) = s.props.iter_mut().find(|p| job.matches(p)) else {
                keep = i;
                break;
            };
            if p.state == PropState::Made {
                let e = p.entity;
                if e == [0; 2] || unsafe { call(image + DOES_EXIST, &e)[0] & 255 == 0 || call(image + GET_ENTITY_MODEL, &e)[0] != job.model } {
                    // Never send a recycled handle to the maker for deletion.
                    p.state = PropState::Deleted;
                    keep = i;
                    break;
                }
                if job.entity == [0; 2] {
                    unsafe { call(image + FREEZE, &[e[0], e[1], 1]) };
                    job.entity = e;
                }
                if ready == i { ready += 1; }
            } else if matches!(p.state, PropState::Failed | PropState::Deleted) || now.saturating_sub(job.since) > 6_000 {
                keep = i;
                break;
            }
        }
        if ready != self.mounted {
            let mounts = self.jobs.iter().zip(&pieces).take(ready).map(|(job, &(model, [df, dr, dz], turn))| {
                stretch::RoomMount { entity: job.entity, model, loc: [f + df, r + dr, z + dz], turn }
            }).collect();
            if !stretch::rig_cash(boat, mounts) {
                unsafe { self.clear(s, now) };
                return;
            }
            self.mounted = ready;
            tracing::info!("ship stash: {} of {} mounted at {spot}", ready, pieces.len());
        }
        self.retire(&mut s.props, now, keep);
        if keep < wanted {
            self.next = now + 2_000;
            return;
        }
        if keep == pieces.len() { return; }
        let Some(pool) = script_pool(image) else { return };
        let queued = s.props.iter().filter(|p| p.state == PropState::Asked).count();
        for &(model, _, _) in pieces.iter().skip(keep).take(available(pool, queued)) {
            if super::super::lootable(model) || unsafe { call(image + IS_MODEL_IN_CDIMAGE, &[model])[0] & 255 == 0 } {
                self.next = now + 5_000;
                break;
            }
            // Distinct from the staging rows used by the rooms and details.
            // Expired visits already have finite deadlines and cannot match.
            let slot = self.serial % 256;
            self.serial = self.serial.wrapping_add(1);
            let origin = [520. + 3. * (slot % 16) as f32, -290., 150. + 3. * (slot / 16) as f32];
            s.props.push(Prop::new(model, origin, 0., true, None, u64::MAX, now));
            self.jobs.push(Job { model, origin, since: now, entity: [0; 2] });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{levels::Stop, walkway};

    #[test]
    fn spots_are_reachable_from_their_deck_and_not_from_above() {
        let approaches = [
            (Stop::Passage, [-100.5, 3.5]),
            (Stop::Lobby, [-119., 10.5]),
            (Stop::Cabins, [47.304, 10.496]),
            (Stop::Top, [4.25, -2.5]),
            (Stop::Top, [-47., 25.5]),
            (Stop::Outside(3), [-112., 10.4]),
            (Stop::Outside(4), [-139., 17.5]),
        ];
        assert_eq!(SPOTS.len(), approaches.len());
        for (i, (stop, mut from)) in approaches.into_iter().enumerate() {
            let [f, r, z] = SPOTS[i];
            assert!((walkway::height(stop, [f, r]) - z).abs() < 0.01);
            assert_eq!(nearest([f, r, z + 3.]), None);
            assert_eq!(nearest([f, r, z]), Some(i));
            for _ in 0..32 {
                let [df, dr] = walkway::sub([f, r], from);
                if df.hypot(dr) < 0.16 { break; }
                let offset = stop.offset();
                let at = walkway::sub(from, offset);
                let length = df.hypot(dr);
                let step = walkway::steer(stop, at, [dr / length, df / length], 0., 0., 100, &mut None, 0, false);
                from = walkway::add(offset, step);
            }
            assert!((from[0] - f).hypot(from[1] - r) < 0.17, "{i}: stopped at {from:?}");
        }
    }

    #[test]
    fn stale_jobs_expire_without_unpinning_or_touching_other_props() {
        let mut cash = Cash::new();
        let mut props = Vec::new();
        for (i, state) in [PropState::Made, PropState::Asked, PropState::Making, PropState::Late].into_iter().enumerate() {
            let origin = [0., i as f32, 150.];
            let mut p = Prop::new(42, origin, 0., true, None, u64::MAX, 0);
            p.state = state;
            p.task = i;
            props.push(p);
            cash.jobs.push(Job { model: 42, origin, since: 0, entity: [0; 2] });
        }
        props.push(Prop::new(42, [1., 1., 1.], 0., true, None, u64::MAX, 0));
        cash.retire(&mut props, 200, 1);
        assert_eq!(cash.jobs.len(), 1);
        assert_eq!(props[0].until, u64::MAX);
        assert_eq!(props[4].until, u64::MAX);
        assert!(props[1..4].iter().all(|p| p.until == 200));
        assert_eq!(props[3].task, 3);
        assert_eq!(props[3].state, PropState::Late);
        cash.retire(&mut props, 450, 0);
        assert_eq!(props[0].until, 450);
        assert_eq!(props[3].until, 200);
    }

    #[test]
    fn display_respects_the_script_reserve_and_room_queue() {
        let limit = 400 - RESERVE_FOR_GAME;
        assert_eq!(available((0, 400), 0), 2);
        assert_eq!(available((limit - 2, 400), 1), 1);
        assert_eq!(available((limit - 1, 400), 1), 0);
        assert_eq!(available((limit, 400), 0), 0);
        assert_eq!(available((-1, 400), 0), 0);
    }
}
