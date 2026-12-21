//! Local fixture references for the active stop. The source ship stays in place.
//! The maker owns all requests, including any that finish after the lift leaves.
use super::{
    FREEZE, GET_COORDS, Handle, IS_MODEL_IN_CDIMAGE, Prop, PropState, Rooms, Stop, call, deck, live, stretch, unplace,
};
use crate::shoprooms::{RESERVE_FOR_GAME, script_pool};

// The busiest page is the promenade with both service areas. Keep
// the game reserve and two-at-a-time streaming limit on every page.
const LIMIT: usize = 200;
const BATCH: usize = 8;

// The page and both crew types share the script pool with the cash
// display. Preserve the ten-layer maximum even with an empty balance.
// The running strip, stairs, plates and room shells are never paged out.
fn furniture_budget(staff: bool, cash: bool) -> usize {
    LIMIT - usize::from(staff) * super::super::crew::LIMIT - usize::from(cash) * 10
}

// (model, [forward, right, height], heading relative to the boat)
// Ordered by proximity and usefulness. No asset files are part of this list.
type Pose = (u64, [f32; 3], f32);
include!("shipfixtures.rs");
include!("shippromenade.rs");

// The stairs have one continuously visible set of lights and fittings.
// Each stop still uses its own local frame when converted to hull axes.
fn page_at(at: Stop, connected: bool, ahead: f32, previous: Option<Stop>) -> Stop {
    if !connected {
        return at;
    }
    if super::super::walkway::lower(at) {
        return Stop::Lobby;
    }
    // The theatre aisle and stairs overlook each other. Retiring the stairs
    // during descent emptied the landing until long after the return climb.
    if at == Stop::Outside(1) {
        return Stop::Outside(0);
    }
    // The starboard lane uses the theatre's coordinate frame until f=-32.
    // Keep the promenade loaded past the turn, with separate thresholds
    // for someone approaching from the theatre and someone heading back.
    if at == Stop::Outside(0) && (ahead <= -12. || (previous == Some(Stop::Top) && ahead <= -6.)) {
        return Stop::Top;
    }
    at
}

fn plan(at: Stop, connected: bool) -> Vec<Pose> {
    let mut poses = Vec::with_capacity(LIMIT);
    let mut add = |owner| {
        poses.extend(fixtures(owner).iter().map(|&(model, offset, turn)| {
            let (loc, turn) = super::mounted(owner, offset, turn);
            (model, loc, turn)
        }));
    };
    add(at);
    if connected && at == Stop::Outside(0) {
        add(Stop::Outside(1));
    } else if connected && at == Stop::Outside(2) && super::super::car::forward_enabled() {
        poses.extend_from_slice(FORWARD_LANDING);
    } else if connected && at == Stop::Cabins && super::super::car::forward_enabled() {
        poses.extend_from_slice(CABIN_TRIM);
    } else if connected && at == Stop::Lobby {
        add(Stop::Passage);
        poses.extend_from_slice(STAIRS);
    }
    poses
}

struct CopyJob {
    pose: Pose,
    origin: [f32; 3],
    entity: Handle,
    since: u64,
    done: bool,
}

impl CopyJob {
    fn matches(&self, p: &Prop) -> bool {
        p.model == self.pose.0 && p.at == self.origin && p.room.is_none() && p.extra.is_none() && p.until == u64::MAX
    }
}

#[derive(Default)]
pub(super) struct Page {
    at: Option<Stop>,
    jobs: Vec<CopyJob>,
    poses: Vec<Pose>,
    aft: bool,
    cursor: usize,
    next: u64,
    verify_at: u64,
    generation: u32,
    skipped: usize,
}

fn capacity(used: i32, total: u32, queued: usize, owned: usize) -> usize {
    if used < 0 || total > i32::MAX as u32 {
        return 0;
    }
    let free = i64::from(total) - i64::from(used) - i64::from(RESERVE_FOR_GAME);
    (free.max(0) as usize)
        .saturating_sub(queued)
        .min(LIMIT.saturating_sub(owned))
        .min(BATCH)
}

// Hull-aligned centre and half-extents from the measured local model
// bounds. The rotated planter includes the fronds at both ends.
fn footprint((model, [f, r, _], turn): Pose) -> Option<([f32; 2], [f32; 2])> {
    if model == CAGE && (-105.0..-103.0).contains(&f) {
        return Some(([f, r], [0.66, 0.49]));
    }
    if f > -19. {
        // The survey already checked the stair passage. Account for the
        // new floor props beside it, including the stacked chair tables.
        if !(-3.0..=7.0).contains(&f) || !(-3.0..=5.0).contains(&r) { return None; }
        let half = match model {
            0xa614_947d_9e2d_1477 => [0.47, 0.36], // floor cleaner
            0xed06_7f24_e698_4b80 => [0.51, 0.46],
            0xece1_15f1_1dd5_40f5 if r > 2. => [0.25, 0.25],
            0x8c4c_9d1d_b2e8_cb6a => [0.27, 0.22],
            PLANT => [0.70, 0.77],
            _ => return None,
        };
        return Some(([f, r], half));
    }
    match model {
        LOUNGER if turn.abs() == 90. => Some(([f, r + turn.signum() * 0.258], [0.353, 1.074])),
        LOUNGER => Some(([f + if turn == 0. { -0.258 } else { 0.258 }, r], [1.074, 0.353])),
        PLANT if turn.abs() == 90. => Some(([f, r + turn.signum() * 0.062], [1.295, 0.751])),
        PLANT => Some(([f + if turn == 0. { -0.062 } else { 0.062 }, r], [0.751, 1.295])),
        // Wooden sides, back and built-in seating fill this whole bay.
        super::CANOPY => Some(([f, r], [2.042, 1.228])),
        _ => None,
    }
}

// Never trap somebody standing in a bay as its furniture finishes loading.
pub(super) fn enters(pose: Pose, from: [f32; 2], to: [f32; 2]) -> bool {
    let Some(([f, r], [length, width])) = footprint(pose) else { return false };
    let inside = |[x, y]: [f32; 2]| (x - f).abs() < length + 0.30 && (y - r).abs() < width + 0.30;
    inside(to) && !inside(from)
}

impl Page {
    pub(super) fn around_seats(&self, from: [f32; 2], to: [f32; 2], fixed: &[super::Piece],
        mut present: impl FnMut(Handle, u64) -> bool) -> [f32; 2] {
        let helm = (-4.0..=8.0).contains(&to[0]) && (-4.0..=5.5).contains(&to[1])
            && matches!(self.at, Some(Stop::Top | Stop::Outside(0)));
        if from == to { return to; }
        let lower = self.at == Some(Stop::Lobby);
        if lower {
            if !(-106.0..-102.0).contains(&to[0]) { return to; }
        } else if !helm && !(-100.0..=-18.).contains(&to[0]) { return to; }
        // Test the handle and model only when crossing a footprint. The
        // rig skips expired handles, so they must stop blocking immediately.
        let seated = helm || (self.at == Some(Stop::Top) && self.aft);
        let mut clear = |p| {
            // Apply the same sliding rule beside the stores trolley.
            if lower {
                return !self.jobs.iter().any(|j| j.pose.0 == CAGE && j.entity != [0; 2]
                    && enters(j.pose, from, p) && present(j.entity, j.pose.0));
            }
            // Structural cabanas are already mounted while loose seating streams.
            let cabana = fixed.iter().any(|part| {
                part.model == super::CANOPY && part.handle != [0; 2]
                    && enters((part.model, part.loc, part.turn), from, p)
                    && present(part.handle, part.model)
            });
            !cabana && !(seated && self.jobs.iter().any(|j| {
                j.entity != [0; 2] && enters(j.pose, from, p) && present(j.entity, j.pose.0)
            }))
        };
        // The original walk mask already checked both axis components.
        if clear(to) { to }
        else if from[0] != to[0] && clear([to[0], from[1]]) { [to[0], from[1]] }
        else if clear([from[0], to[1]]) { [from[0], to[1]] }
        else { from }
    }

    pub(super) fn expire(&mut self, s: &mut Rooms, now: u64) {
        let mut n = 0;
        for job in self.jobs.drain(..) {
            if let Some(p) = s.props.iter_mut().find(|p| job.matches(p)) {
                p.until = now;
                n += 1;
            }
        }
        if let Some(at) = self.at.take() {
            tracing::info!("ship details: retired {n} in {}, {} skipped", at.title(), self.skipped);
        }
    }

    pub(super) fn leave(&mut self, boat: Handle, s: &mut Rooms, now: u64) {
        if self.at.is_some() {
            stretch::rig_details(boat, Vec::new());
            self.expire(s, now);
        }
    }

    pub(super) unsafe fn tick(&mut self, image: usize, s: &mut Rooms, boat: Handle, ship: Handle, at: Stop, ahead: f32, now: u64, fixed: &[super::Piece]) {
        let connected = super::super::walkway::enabled();
        let at = page_at(at, connected, ahead, self.at);
        if self.at != Some(at) {
            if !stretch::rig_details(boat, Vec::new()) {
                return;
            }
            self.expire(s, now);
            self.at = Some(at);
            self.poses = plan(at, connected);
            if connected { service_areas(at, &mut self.poses, fixed); }
            self.aft = false;
            self.cursor = 0;
            self.skipped = 0;
            self.generation = self.generation.wrapping_add(1);
            self.next = now;
            self.verify_at = now + 1500;
            tracing::info!(
                "ship details: {} candidates in {} pool {:?}",
                self.poses.len(),
                at.title(),
                script_pool(image)
            );
        }
        // The bays are visible from the helm at anchor. Wait for the
        // frames to mount before filling them. On the walk aft, continue
        // with available bays even if a canopy could not be streamed.
        let ready = || fixed.iter().filter(|p| p.model == super::CANOPY && p.handle != [0; 2]).count() == CABANAS.len();
        if connected && at == Stop::Top && !self.aft && (ahead < -5. || ready()) {
            self.aft = true;
            promenade(&mut self.poses, self.cursor, ahead, fixed);
            tracing::info!("ship details: promenade extended to {} at {ahead:.1}", self.poses.len());
        }
        if now < self.next {
            return;
        }
        self.next = now + 150;
        let budget = if connected && self.poses.len() > furniture_budget(true, true) {
            use super::super::KEY;
            use crate::shoprooms::has_fixture;
            furniture_budget(has_fixture(KEY, "ship:security") || has_fixture(KEY, "ship:party"),
                has_fixture(KEY, "ship:stash"))
        } else { LIMIT };
        let mut changed = false;
        // A pack can be bought on a fully loaded deck. Retire the last
        // (most distant) furnishings before publishing the smaller page.
        if self.jobs.len() > budget {
            for job in self.jobs.drain(budget..) {
                if let Some(p) = s.props.iter_mut().find(|p| job.matches(p)) {
                    p.until = now;
                }
            }
            changed = true;
        }
        for job in self.jobs.iter_mut().filter(|j| !j.done) {
            let Some(p) = s.props.iter_mut().find(|p| job.matches(p)) else {
                job.done = true;
                self.skipped += 1;
                continue;
            };
            if p.state == PropState::Made && unsafe { live(image, p.entity, p.model) } {
                let [a, b] = p.entity;
                unsafe { call(image + FREEZE, &[a, b, 1]) };
                job.entity = p.entity;
                job.done = true;
                changed = true;
            } else if now.saturating_sub(job.since) > 5500
                || matches!(p.state, PropState::Failed | PropState::Deleted | PropState::Made)
            {
                p.until = now;
                job.done = true;
                self.skipped += 1;
            }
        }
        if changed {
            let parts = self
                .jobs
                .iter()
                .filter(|j| j.entity != [0; 2])
                .map(|j| {
                    let (model, loc, turn) = j.pose;
                    stretch::RoomMount {
                        entity: j.entity,
                        model,
                        loc,
                        turn,
                    }
                })
                .collect();
            if !stretch::rig_details(boat, parts) {
                self.expire(s, now);
                return;
            }
        } else if now >= self.verify_at && !self.jobs.is_empty() {
            self.verify_at = now
                + if crate::shoprooms::switch("LARP_CRUISE_TEST").is_some() {
                    2000
                } else {
                    30_000
                };
            unsafe { self.check(image, ship, at) };
        }
        let poses = &self.poses;
        if self.cursor == poses.len() || self.jobs.len() >= budget {
            return;
        }
        let Some((used, total)) = script_pool(image) else {
            return;
        };
        let queued = s.props.iter().filter(|p| p.state == PropState::Asked).count();
        let available = capacity(used, total, queued, self.jobs.len()).min(budget - self.jobs.len());
        // A page change while underway must leave time for the rig
        // to update before asking the engine for more scenery.
        let available = if super::super::walkway::enabled() { available.min(2) } else { available };
        for _ in 0..available {
            let Some(&pose) = poses.get(self.cursor) else { break };
            self.cursor += 1;
            if unsafe { call(image + IS_MODEL_IN_CDIMAGE, &[pose.0])[0] & 255 == 0 } {
                self.skipped += 1;
                tracing::info!("ship details: unavailable {:#x} at {:.3?} in {}", pose.0, pose.1, at.title());
                continue;
            }
            // Separate the staging slots by visit, away from the boat and the source.
            // A late job from an older visit already has a finite deadline.
            let slot = self.jobs.len();
            let origin = [
                330. + 8. * (slot % 8) as f32,
                -275. + 8. * (slot / 8) as f32,
                145. + (self.generation % 32) as f32 * 5.,
            ];
            s.props.push(Prop::new(pose.0, origin, 0., true, None, u64::MAX, now));
            self.jobs.push(CopyJob {
                pose,
                origin,
                entity: [0; 2],
                since: now,
                done: false,
            });
        }
    }

    unsafe fn check(&self, image: usize, ship: Handle, at: Stop) {
        let mut n = 0;
        let mut gap = 0f32;
        let mut angle = 0f32;
        unsafe {
            let (b, h, _, _) = deck::hull_pose(image, ship);
            for job in &self.jobs {
                let (model, [f, r, z], turn) = job.pose;
                if !live(image, job.entity, model) {
                    continue;
                }
                let [a, c] = job.entity;
                let actual = unplace(&call(image + GET_COORDS, &[a, c, 1]));
                let face = f32::from_bits(call(image + super::super::GET_HEADING, &job.entity)[0] as u32);
                if !actual.iter().chain(&b).all(|v| v.is_finite()) || !face.is_finite() || !h.is_finite() {
                    tracing::warn!("ship details: invalid pose on {}", at.title());
                    continue;
                }
                let turn = match model {
                    stretch::STAIR_DOOR | stretch::GLASS_LEFT | stretch::GLASS_RIGHT =>
                        turn + stretch::door_angle(ship, model),
                    _ => turn,
                };
                let (s, c) = (face - h - turn.to_radians()).sin_cos();
                gap = gap.max(super::super::dist3(deck::world(b, h, [f, r], z), actual));
                angle = angle.max(s.atan2(c).to_degrees().abs());
                n += 1;
            }
        }
        tracing::info!(
            "ship details: {n}/{} in {} gap {gap:.3} angle {angle:.3} skipped {} pool {:?}",
            self.jobs.len(),
            at.title(),
            self.skipped,
            script_pool(image)
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connected_rooms_share_their_fixture_page() {
        assert_eq!(page_at(Stop::Passage, false, -100., None), Stop::Passage);
        assert_eq!(page_at(Stop::Lobby, true, -119., None), page_at(Stop::Passage, true, -100., None));
        let lower = plan(Stop::Lobby, true);
        assert_eq!(lower.len(), fixtures(Stop::Lobby).len() + fixtures(Stop::Passage).len() + STAIRS.len());
        assert!(lower.len() <= LIMIT);
    }

    #[test]
    fn stores_trolley_keeps_a_continuous_passage_in_both_directions() {
        let trolley = *STAIRS.iter().find(|p| p.0 == CAGE).unwrap();
        for i in 0..=130 {
            let p = [-107. + i as f32 * 0.05, 3.5];
            assert!(!enters(trolley, [-107., 3.5], p));
            assert!(!enters(trolley, [-100.5, 3.5], p));
        }
        assert!(enters(trolley, [-104., 3.5], [-104., 4.]));
        assert!(!enters(trolley, [-104., 4.], [-104., 3.5]));
        let mut page = Page { at: Some(Stop::Lobby), ..Page::default() };
        page.jobs.push(CopyJob {
            pose: trolley, origin: [0.; 3], entity: [1, 2], since: 0, done: true,
        });
        let loaded = |e, m| e == [1, 2] && m == CAGE;
        for f in [-104.4, -104.6] {
            let from = [-104.5, 3.55];
            let to = [f, 3.65];
            assert_eq!(page.around_seats(from, to, &[], loaded), [f, from[1]]);
            assert_eq!(page.around_seats(from, to, &[], |_, _| false), to);
            assert_eq!(page.around_seats(to, from, &[], loaded), from);
        }
    }

    #[test]
    fn cabin_side_doors_keep_both_the_car_and_corridor_clear() {
        let [x, y] = super::super::super::car::CABIN_CENTER;
        let [lift_x, lift_y, _] = super::super::super::car::FORE_DOOR;
        for (i, &(model, [f, r, z], _)) in CABIN_TRIM.iter().enumerate() {
            assert!(!CABIN_TRIM[..i].contains(&CABIN_TRIM[i]));
            assert!((f - lift_x).hypot(r - lift_y) > 1.5);
            assert!(z >= 9.53);
            if model == 0x654b_5a61_7d77_50b2 {
                assert!(f > x + 3. && (r - y).abs() < 4.);
            } else if model == 0x3d72_7d75_f39d_c4e2 || model == 0x0a99_4ffe_0492_2ca7 {
                assert!((r - y).abs() > 12.);
            }
        }
        assert!(CABIN_TRIM.len() + fixtures(Stop::Cabins).len() < LIMIT);
        assert_eq!(plan(Stop::Cabins, false).len(), fixtures(Stop::Cabins).len());
    }

    #[test]
    fn starboard_turn_keeps_the_first_bay_loaded_in_both_directions() {
        let stairs = Stop::Outside(0);
        for f in [-8.5, -10.5, -23., -31., -23., -10.5, -8.5] {
            assert_eq!(page_at(stairs, true, f, Some(Stop::Top)), Stop::Top);
        }
        assert_eq!(page_at(stairs, true, -12., Some(stairs)), Stop::Top);
        assert_eq!(page_at(stairs, true, -8., Some(stairs)), stairs);
        assert_eq!(page_at(stairs, true, -5., Some(Stop::Top)), stairs);
        assert_eq!(page_at(stairs, false, -23., Some(Stop::Top)), stairs);
    }

    #[test]
    fn furnishing_a_deck_requires_the_shell_and_reuses_existing_props() {
        let mut fixed = Vec::new();
        for &(model, loc, turn) in super::super::SERVICE_TRIM.iter()
            .chain(super::super::PROMENADE).chain(super::super::THEATRE_TRIM)
        {
            fixed.push(super::super::Piece {
                model, loc, turn, origin: [0.; 3], handle: [1, 2],
                stop: Stop::Top, cosmetic: true, floor: false,
            });
        }
        for stop in [Stop::Top, Stop::Outside(0), Stop::Outside(3)] {
            let mut poses = plan(stop, true);
            let base = poses.clone();
            service_areas(stop, &mut poses, &[]);
            assert_eq!(poses, base);
            service_areas(stop, &mut poses, &fixed);
            let first = poses.clone();
            service_areas(stop, &mut poses, &fixed);
            assert_eq!(poses, first);
            if stop == Stop::Outside(0) {
                assert!(poses.len() <= furniture_budget(true, true));
                assert!(HELM_SET.iter().all(|pose| poses.contains(pose)));
                assert!(poses.starts_with(THEATRE_DOORS));
                for (x, y) in [(23.993, -0.853), (23.985, 21.825)] {
                    assert_eq!(poses.iter().filter(|(key, p, _)|
                        *key == 0x9b2e_fc7b_656f_08f5 && *p == [x, y, 33.770]).count(), 1);
                }
            } else {
                assert!(THEATRE_DOORS.iter().all(|pose| !poses.contains(pose)));
            }
            if stop == Stop::Top {
                promenade(&mut poses, 0, 0., &fixed);
                assert_eq!(poses.len(), 200);
                assert!(HELM_SET.iter().all(|pose| poses.contains(pose)));
            }
            if stop != Stop::Outside(0) {
                for &original in BAR_SET {
                    assert!(!poses.contains(&original));
                    assert!(poses.contains(&bar_pose(original)));
                }
            }
            assert!(poses.len() <= LIMIT);
            for (i, p) in poses.iter().enumerate() { assert!(!poses[..i].contains(p)); }
        }
        fixed.iter_mut().find(|p| p.model == super::super::SUN_BAR).unwrap().handle = [0; 2];
        let mut poses = Vec::new();
        service_areas(Stop::Top, &mut poses, &fixed);
        assert_eq!(poses, HELM_SET);
    }

    #[test]
    fn helm_equipment_keeps_the_captain_and_each_departure_path_clear() {
        let origin = [0.; 2];
        for &pose in HELM_SET {
            for (a, b) in [
                (origin, [1.2, 1.]), (origin, [-4.5, 2.5]), (origin, [-5.5, -1.5]),
                (origin, [-1.5, -1.]), ([-1.5, -1.], [0.5, -8.5]),
                (origin, [3., 0.]), ([3., 0.], [7.5, 6.]),
            ] {
                for i in 0..=100 {
                    let point = [0, 1].map(|k| a[k] + (b[k] - a[k]) * (i as f32 / 100.));
                    assert!(!enters(pose, origin, point), "{pose:?} at {point:?}");
                }
            }
        }
        let cleaner = *HELM_SET.iter().find(|p| p.0 == 0xa614_947d_9e2d_1477).unwrap();
        assert!(enters(cleaner, origin, [0., 1.75]));
        assert!(!enters(cleaner, [0., 1.75], origin));
    }

    #[test]
    fn cabana_furniture_stays_in_its_bay_and_within_the_page_budget() {
        let mut fixed = Vec::new();
        for &(model, loc, turn) in super::super::PROMENADE {
            if model != super::super::CANOPY { continue; }
            fixed.push(super::super::Piece {
                model, loc, turn, origin: [0.; 3], handle: [1, 2],
                stop: Stop::Top, cosmetic: true, floor: false,
            });
        }
        let mut poses = plan(Stop::Top, true);
        promenade(&mut poses, 0, -62., &fixed);
        assert!(poses.len() <= LIMIT);
        for pose in CABANAS.iter().flatten() {
            assert!(poses.contains(pose));
            assert!(super::super::cabana_at([pose.1[0], pose.1[1]]));
        }
        fixed[0].handle = [0; 2];
        poses.clear();
        promenade(&mut poses, 0, -62., &fixed);
        assert!(CABANAS[0].iter().all(|p| !poses.contains(p)));
    }

    #[test]
    fn mounted_cabanas_stop_crossings_but_leave_a_clear_running_lane() {
        let page = Page::default();
        for &(model, loc, turn) in super::super::PROMENADE {
            if model != super::super::CANOPY { continue; }
            let fixed = [super::super::Piece {
                model, loc, turn, origin: [0.; 3], handle: [1, 2],
                stop: Stop::Top, cosmetic: true, floor: false,
            }];
            let [f, r, _] = loc;
            let start = [f - 2.5, r];
            let enters = [f - 2.2, r];
            let loaded = |e, m| e == [1, 2] && m == model;
            assert_eq!(page.around_seats(start, enters, &fixed, loaded), start);
            assert_eq!(page.around_seats(enters, start, &fixed, loaded), start);
            assert_eq!(page.around_seats(start, enters, &fixed, |_, _| false), enters);
            let lane = [f, -4.5];
            assert_eq!(page.around_seats([f - 0.1, -4.5], lane, &fixed, loaded), lane);
        }
    }

    #[test]
    fn extending_promenade_preserves_requested_handles_and_routes() {
        for (ahead, cursor) in [(-6., 15), (-120., 0), (-23., fixtures(Stop::Top).len())] {
            let mut poses = plan(Stop::Top, true);
            let prefix = poses[..cursor].to_vec();
            promenade(&mut poses, cursor, ahead, &[]);
            assert_eq!(prefix, &poses[..cursor]);
            assert!(poses.len() <= LIMIT && poses.len() > fixtures(Stop::Top).len());
            if cursor == 0 { assert!(poses[0].1[0] < -115.); }
            for (i, &(_, [f, r, z], yaw)) in poses.iter().enumerate() {
                assert!(!poses[..i].contains(&poses[i]));
                assert!([f, r, z, yaw].into_iter().all(f32::is_finite));
            }
        }
    }

    include!("shipwalkmap.rs");

    #[test]
    fn promenade_fits_the_survey_and_leaves_the_track_clear() {
        let mut poses = Vec::new();
        promenade(&mut poses, 0, -6., &[]);
        let cells = |x: f32, half: f32| ((x - half) * 2.).round() as i32..=((x + half) * 2.).round() as i32;
        for (i, &pose) in poses.iter().enumerate() {
            let Some(([f, r], [df, dr])) = footprint(pose) else { continue };
            assert!(matches!(pose.2.abs(), 0. | 90. | 180.));
            for x in cells(f, df) {
                for y in cells(r, dr) {
                    assert_ne!(FLOOR[(x - FIRST_FORWARD) as usize] & (1u128 << (y + 32)), 0, "{pose:?}");
                }
            }
            for ([x, y], [dx, dy]) in poses[..i].iter().copied().filter_map(footprint) {
                assert!((x - f).abs() > dx + df || (y - r).abs() > dy + dr, "{pose:?}");
            }
            // Keep at least two body radii between fronds and lane
            // centre, and a full metre away from the other furniture.
            let clearance = if pose.0 == PLANT && pose.2.abs() != 90. { 0.60 } else if pose.0 == LOUNGER && pose.2.abs() == 90. { 0.95 } else { 1. };
            for lane in [-4.5, 25.5] {
                assert!((r - lane).abs() > dr + clearance, "{pose:?}");
            }
            assert!(r > 0. || (f + 44.5).abs() > df + 0.75);
            assert!(TEST_ROUTE.iter().all(|&p| !enters(pose, [0.; 2], p)));
            // Cover the full segments, including the shoulder camera
            // on the return and its pan in the gap between two cabanas.
            for [aft, fore, port, starboard] in [
                [-111., -89., -9., -6.7],
                [-89., -81., -8., -6.7],
                [-81., -75., -7.8, -4.3],
                [-75., -20., -4.6, -4.3],
                [-60.85, -59.10, -7.8, -4.3],
                [-107., -78., 25.5, 29.],
                [-78., -11., 25.5, 25.5],
            ] {
                assert!(f + df + 0.30 < aft || f - df - 0.30 > fore
                    || r + dr + 0.30 < port || r - dr - 0.30 > starboard, "{pose:?}");
            }
        }
    }

    #[test]
    fn rail_view_and_player_fit_between_the_port_planters() {
        use super::super::super::walkway::{RAIL_STOP, RAIL_TURN};
        for pose in AFT_BAYS {
            for i in 0..=60 {
                let r = RAIL_TURN[1] + (RAIL_STOP[1] - RAIL_TURN[1]) * i as f32 / 60.;
                for f in [RAIL_STOP[0] - 0.95, RAIL_STOP[0], RAIL_STOP[0] + 0.65] {
                    assert!(!enters(*pose, [0.; 2], [f, r]), "{pose:?} {f} {r}");
                }
            }
        }
    }

    #[test]
    fn each_aft_bay_blocks_only_a_live_prop_and_leaves_an_exit() {
        for &pose in AFT_BAYS {
            let ([f, r], [_, width]) = footprint(pose).unwrap();
            let side = if r < -4.5 { 1. } else { -1. };
            let outside = [f, r + side * (width + 0.38)];
            let inside = [f, r + side * (width + 0.24)];
            let mut page = Page { at: Some(Stop::Top), aft: true, ..Page::default() };
            page.jobs.push(CopyJob {
                pose, origin: [0.; 3], entity: [1, 2], since: 0, done: true,
            });
            let loaded = |e, model| e == [1, 2] && model == pose.0;
            assert_eq!(page.around_seats(outside, inside, &[], loaded), outside);
            assert_eq!(page.around_seats(inside, outside, &[], loaded), outside);
            assert_eq!(page.around_seats(outside, inside, &[], |_, _| false), inside);
        }
    }

    #[test]
    fn seats_allow_a_late_arrival_to_step_back_out() {
        let pose = (LOUNGER, [-46.5, -2.55, 36.77], 0.);
        assert!(enters(pose, [-46.5, -3.3], [-46.5, -3.15]));
        assert!(!enters(pose, [-46.5, -2.55], [-46.5, -2.7]));
        assert!(!enters(pose, [-46., -7.], [-46.1, -7.]));
        let planter = (PLANT, [-20.7, -6.75, 36.76], 90.);
        assert!(enters(planter, [-19., -6.75], [-19.15, -6.75]));
    }

    #[test]
    fn invisible_or_reused_handles_cannot_block_a_step() {
        let mut page = Page { at: Some(Stop::Top), aft: true, ..Page::default() };
        page.jobs.push(CopyJob {
            pose: (LOUNGER, [-23.5, 27.6, 36.77], 180.),
            origin: [0.; 3], entity: [1, 2], since: 0, done: true,
        });
        let from = [-23.5, 26.9];
        let to = [-23.4, 27.];
        assert_eq!(page.around_seats(from, to, &[], |e, m| e == [1, 2] && m == LOUNGER), [to[0], from[1]]);
        assert_eq!(page.around_seats(from, to, &[], |_, _| false), to);
        let lane = [-23.5, 25.5];
        assert_eq!(page.around_seats(from, lane, &[], |_, _| panic!("unnecessary native check")), lane);
        page.jobs[0].entity = [0; 2];
        assert_eq!(page.around_seats(from, to, &[], |_, _| panic!("null handle")), to);
    }

    #[test]
    fn fixtures_keep_the_game_reserve_and_limit_calls() {
        assert_eq!(capacity(276, 400, 3, 0), 1);
        assert_eq!(capacity(280, 400, 0, 0), 0);
        assert_eq!(capacity(10, 400, 0, LIMIT - 1), 1);
        assert_eq!(capacity(0, 400, 0, 0), BATCH);
        assert_eq!(capacity(-1, 400, 0, 0), 0);
        assert_eq!(capacity(10, 0, 0, 0), 0);
    }

    #[test]
    fn paid_extras_keep_their_space_even_when_the_stash_starts_empty() {
        assert_eq!(furniture_budget(false, false), 200);
        assert_eq!(furniture_budget(false, true), 190);
        assert_eq!(furniture_budget(true, false), 190);
        let budget = furniture_budget(true, true);
        // 72 non-page entities before staging the domes and fore lobby.
        let fixed = 72 + super::super::THEATRE_MASTS.len() + super::super::FORE_LOBBY.len();
        assert!(budget + fixed + 10 + 10 <= 400 - RESERVE_FOR_GAME as usize);
        assert!(budget >= 180);
    }

    #[test]
    fn connected_theatre_keeps_the_same_fixtures_across_the_stairs() {
        let stairs = Stop::Outside(0);
        let theatre = Stop::Outside(1);
        let landing = Stop::Outside(2);
        let page = page_at(theatre, true, 24., Some(stairs));
        assert_eq!(page, stairs);
        assert_eq!(page_at(stairs, true, 18., Some(page)), page);
        assert_eq!(page_at(landing, true, 44., Some(page)), landing);
        assert_eq!(page_at(theatre, false, 24., Some(stairs)), theatre);
        let mut separate = plan(stairs, false);
        separate.extend(plan(theatre, false));
        assert_eq!(plan(page, true), separate);
    }

    #[test]
    fn theatre_exit_pairs_close_inward_from_the_jamb_edges_and_clear_the_stairs() {
        assert_eq!(THEATRE_DOORS.len(), 6);
        for exit in THEATRE_DOORS.chunks_exact(3) {
            let (model, [f, r, z], turn) = exit[0];
            assert_eq!(model, PASSAGE_JAMB);
            assert_eq!(z, 33.76);
            // The player aisle runs from r=10 to r=11. Keep both door
            // pairs at least 11 m from either walking edge.
            assert!((r - 10.).abs().min((r - 11.).abs()) > 11.);
            assert!((f - 26.05).abs() < 0.005);
            assert_eq!(exit[1].2, turn);
            assert_eq!((exit[2].2 - turn).abs(), 180.);
            assert_eq!(turn.abs(), 78.);
            for &leaf in &exit[1..] {
                let (key, [x, y, h], yaw) = leaf;
                assert_eq!(key, PASSAGE_LEAF);
                assert_eq!(h, z);
                // A one-metre leaf extends along its local right axis.
                // Both tips meet in the frame with a slight inset.
                let (s, c) = yaw.to_radians().sin_cos();
                assert!((x + s - f).abs() < 0.006);
                assert!((y + c - r).abs() < 0.015);
                let slope = if r > 10. { -0.21 } else { 0.21 };
                assert!((y - r - slope * (x - f)).abs() < 0.016);
                assert!(x < 28.); // first side stair tread at f=28.39
                assert!(footprint(leaf).is_none());
            }
        }
        assert!((THEATRE_DOORS[0].1[1] + THEATRE_DOORS[3].1[1] - 2. * 10.487).abs() < 0.001);
    }

    #[test]
    fn helm_door_sits_forward_of_the_hull_at_the_original_height() {
        let &(_, [f, r, z], turn) = super::super::SERVICE_TRIM.iter()
            .find(|p| p.0 == super::super::HELM_STAIRS).unwrap();
        assert!((f + 0.881).abs() < 0.001);
        assert_eq!((r, z, turn), (10.484, 37.350, 90.));
    }

    #[test]
    fn forward_lobby_is_not_requested_twice_or_retired_at_the_lift() {
        let shells = super::super::FORE_LOBBY;
        assert_eq!(shells.len(), 2);
        for &(model, [f, r, z], yaw) in shells {
            assert_eq!((f, r, yaw), (47.172, 10.496, -90.));
            assert!((z - 38.19).abs() < 0.06);
            assert!(FORWARD_LANDING.iter().all(|p| p.0 != model));
            assert!(fixtures(Stop::Outside(2)).iter().all(|p| p.0 != model));
        }
        assert!(FORWARD_LANDING.iter().any(|p| p.0 == super::super::FRAME));
        assert!(FORWARD_LANDING.iter().any(|p| p.0 == super::super::LIFT_B));
    }

    #[test]
    fn both_sides_of_the_theatre_keep_their_stairs_and_fittings() {
        let structural = super::super::THEATRE_TRIM;
        assert!(structural.iter().any(|p| p.0 == 0x3e22_8fab_bafe_bb12 && p.1[1] < 0.));
        assert!(structural.iter().any(|p| p.0 == 0x0694_e0e6_2087_61fa && p.1[1] > 25.));
        let masts = super::super::THEATRE_MASTS;
        assert_eq!(masts.len(), 4);
        assert!(masts.iter().all(|p| p.0 == super::super::THEATRE_DOME));
        for forward in [false, true] {
            for starboard in [false, true] {
                assert!(masts.iter().any(|p| (p.1[0] > 20.) == forward && (p.1[1] > 10.) == starboard));
            }
        }
        for i in 0..=2 {
            let page = plan(Stop::Outside(i), true);
            assert!(page.len() <= LIMIT);
            assert!(page.iter().all(|p| p.0 != super::super::THEATRE_DOME));
            assert!(page.iter().all(|p| !structural.contains(p)));
        }
    }

    #[test]
    fn fixtures_are_finite_distinct_and_clear_of_the_lift() {
        let mut count = 0;
        let mut at = Stop::Top;
        for _ in 0..10 {
            let poses = fixtures(at);
            assert!(!poses.is_empty() && poses.len() <= LIMIT);
            let [x, y] = at.offset();
            for (i, &(key, [f, r, z], yaw)) in poses.iter().enumerate() {
                assert_ne!(key, 0);
                assert!(!poses[..i].contains(&poses[i]));
                assert!([f, r, z, yaw].into_iter().all(f32::is_finite));
                assert!((f - x).hypot(r - y) < 28.);
                assert!((z - at.floor()).abs() < 3.5);
                assert!((f - x).hypot(r - y) > 1.3 || z > at.floor() + 2.3);
                count += 1;
            }
            at = at.next(true);
        }
        assert_eq!(at, Stop::Top);
        assert!(count > 100);
    }
}
