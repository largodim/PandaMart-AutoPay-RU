//! Owner access to the few streamed doors at owned homes. Match the registry
//! to a live object first. Never call a door getter over a list of hashes.

use super::{Addr, OBJECT_POOL, Pool, call, entity_place, pool_from, read, read_u64, u32_at, u64_at};
use crate::shopentry::{BELVILLE, STAR_POINT};

const DOOR_TABLE: Addr = Addr(0x7c2_2880);
const REQUEST_DOOR_FLAGS: Addr = Addr(0x3cd_5ff0);
const SET_DOOR_OPEN_RATIO: Addr = Addr(0x3cd_6e50);
pub(crate) const PENTHOUSE: u32 = 0x01c6_75fb;

/// The pool side of the living floor (run 236). Do not extend the entire
/// spherical room: that would include the lift, storage and other floors.
pub(crate) fn terrace([x, y, z]: [f32; 3]) -> bool {
    (-23.0..=10.0).contains(&x) && (-919.0..=-902.0).contains(&y) && (182.8..=185.9).contains(&z)
}

pub(crate) fn nearby([x, y, z]: [f32; 3]) -> Option<u32> {
    if (-31.0..=18.0).contains(&x) && (-974.0..=-895.0).contains(&y) && (182.0..=190.0).contains(&z) {
        Some(PENTHOUSE)
    } else if (-1458.0..=-1415.0).contains(&x) && (2970.0..=3015.0).contains(&y) && (11.0..=20.0).contains(&z) {
        Some(BELVILLE)
    } else if (-7447.0..=-7432.0).contains(&x) && (661.0..=676.0).contains(&y) && (9.0..=13.5).contains(&z) {
        Some(STAR_POINT)
    } else {
        None
    }
}

// bk04 penthouse sliding_door_01..04 and the corresponding prop. The same
// model occurs at z 193.55 in the storage area. Never unlock that one.
const SLIDERS: [u64; 5] = [
    0x16b3_13cd_6f64_1afe,
    0xc1b1_7267_43ff_2a6c,
    0x57e1_6daf_ce88_1f59,
    0x7389_2fa1_afa3_e3e0,
    0xb605_d1ba_8418_86db,
];
// Measured hinges, run trimbends-142845. The kitchen door model is reused.
// Site, model, closed hinge and opening distance. A repeated model elsewhere
// (in particular, the front door at Star Point) is not an owner entrance here.
const PANELS: [(u32, u64, [f32; 3], f32); 3] = [
    (BELVILLE, 0x70b7_4a41_ea47_b688, [-1436.45, 2997.01, 14.24], 2.5),
    (BELVILLE, 0x3ec0_4287_db34_4401, [-1435.24, 2988.12, 14.23], 5.0),
    (STAR_POINT, 0x97ad_e274_d15a_e599, [-7439.77, 668.77, 10.67], 3.0),
];

fn matches_panel(key: u32, model: u64, at: [f32; 3]) -> bool {
    match key {
        PENTHOUSE => SLIDERS.contains(&model) && (-26.0..=13.0).contains(&at[0]) && (-926.0..=-901.0).contains(&at[1]) && (182.5..=186.5).contains(&at[2]),
        BELVILLE | STAR_POINT => PANELS.iter().any(|&(k, m, p, _)| key == k && model == m && (0..3).all(|i| (at[i] - p[i]).abs() <= 0.20)),
        _ => false,
    }
}

fn valid_slot(handle: u32, flags: u32, mask: u32) -> bool {
    handle & 0x1_ffff != 0x1_ffff && flags & mask == mask && flags & 0x07fe_0000 == handle & 0xfffe_0000
}

fn panel(pool: &Pool, handle: u32) -> Option<(u64, [f32; 3])> {
    let i = (handle & 0x1_ffff) as usize;
    if i >= pool.capacity || pool.stride < 0x80 {
        return None;
    }
    let slot = read(pool.flags.checked_add(i * 4)?, 4)?;
    if !valid_slot(handle, u32_at(&slot, 0), pool.mask) {
        return None;
    }
    let body = read(pool.storage.checked_add(i * pool.stride)?, 0x80)?;
    if body[0x30] != 4 {
        return None;
    }
    let model = read_u64((u64_at(&body, 0x20) as usize).checked_add(0x60)?)?;
    Some((model, entity_place(&body)))
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Door {
    id: u64,
    record: usize,
    handle: u32,
    panel_index: Option<usize>,
}

// Physics stores half floats in the registry. Read the current and target
// independently: a target of 1 does not prove the panel has moved yet.
#[derive(Clone, Copy, Debug)]
struct Status {
    flags: u32,
    current: u16,
    target: u16,
    mode: u8,
}

impl Status {
    fn closed(self) -> bool {
        // Magnitude at most 1/32, including signed zero.
        self.current & 0x7fff <= 0x2800 && self.target & 0x7fff <= 0x2800
    }

    fn our_target(self) -> bool {
        self.mode == 2 && self.target == 0x3c00 // +1.0
    }

    fn broken(self) -> bool {
        self.flags & 0x28_0000 == 0x08_0000
    }

    fn can_drive(self, in_range: bool) -> bool {
        in_range && self.flags & 1 == 0 && !self.broken() && self.closed()
    }
}

impl Door {
    fn status(self) -> Option<Status> {
        let b = read(self.record, 0x101)?;
        (u64_at(&b, 0x10) == self.id && u32_at(&b, 0x2c) == self.handle).then(|| Status {
            flags: u32_at(&b, 0x34),
            current: u16::from_le_bytes([b[0xea], b[0xeb]]),
            target: u16::from_le_bytes([b[0xee], b[0xef]]),
            mode: b[0x100],
        })
    }

    fn in_range(self, pos: [f32; 3], held: bool) -> bool {
        let Some(i) = self.panel_index else { return false };
        let (site, _, p, r) = PANELS[i];
        let height = if site == STAR_POINT { 1.8 } else { 3.0 };
        let reach = if held { r + 2.0 } else { r };
        (pos[2] - p[2]).abs() < height && (pos[0] - p[0]).powi(2) + (pos[1] - p[1]).powi(2) <= reach * reach
    }
}

struct Approach {
    door: Door,
    recheck: Option<u64>,
    accepted: bool,
}

/// The same registry layout as shopgoto's door survey. Snapshot the matches
/// before requesting any change; a door without a live handle is skipped.
fn listed(image: usize, key: u32, opening: &[Approach]) -> Option<Vec<Door>> {
    let pool = pool_from(OBJECT_POOL.0, read_u64(image + OBJECT_POOL)? as usize)?;
    let head = read(image + DOOR_TABLE, 16)?;
    let groups = u32_at(&head, 0) as usize;
    if !(1..=4096).contains(&groups) {
        return None;
    }
    let table = read(u64_at(&head, 8) as usize, groups * 0x110)?;
    let mut out = Vec::new();
    for g in table.chunks_exact(0x110) {
        for i in 0..16 {
            if g[i] & 0x80 != 0 {
                continue;
            }
            let id = u64_at(g, 0x10 + i * 16);
            let record = u64_at(g, 0x18 + i * 16) as usize;
            let Some(b) = read(record, 0x38) else { continue };
            let handle = u32_at(&b, 0x2c);
            if id == 0 || id != u64_at(&b, 0x10) || handle & 0x1_ffff == 0x1_ffff {
                continue;
            }
            let Some((model, at)) = panel(&pool, handle) else { continue };
            let panel_index = PANELS.iter().position(|p| p.0 == key && p.1 == model);
            let door = Door { id, record, handle, panel_index };
            // A rising overhead panel can leave the closed-position tolerance.
            // Track only the exact instance first verified while shut.
            if matches_panel(key, model, at) || (panel_index == Some(1) && opening.iter().any(|o| o.door == door)) {
                out.push(door);
            }
        }
    }
    Some(out)
}

fn unlockable(flags: u32, in_range: bool) -> bool {
    // A hard lock gets one ordinary native request only at an exact,
    // measured panel. Never drive through a refused lock.
    flags & 1 != 0 && (flags != 0x0100_0001 || in_range) && flags & 0x28_0000 != 0x08_0000
}

#[derive(Default)]
pub(crate) struct Access {
    key: Option<u32>,
    next: u64,
    found: usize,
    changed: Vec<Door>,
    refused: Vec<Door>,
    seen: Vec<Door>,
    opening: Vec<Approach>,
}

impl Access {
    pub(crate) fn reset_player(&mut self) {
        // Forget decisions for the old character. Keep only outstanding
        // restores until the next owner check in the same world.
        self.next = 0;
        self.seen.clear();
        self.refused.clear();
        self.opening.retain(|o| o.accepted);
    }

    /// Only while near an owned property. Restore only a lock we changed on
    /// this exact object. A new save discards this state with the old world.
    /// # Safety
    /// On the shop's script thread, as for shop::call.
    pub(crate) unsafe fn tick(&mut self, image: usize, now: u64, near_owned: Option<u32>, pos: [f32; 3]) {
        let leaving = self.key != near_owned;
        if !leaving && now < self.next {
            return;
        }
        if leaving && self.changed.is_empty() && self.opening.is_empty() {
            *self = Self {
                key: near_owned,
                ..Self::default()
            };
        }
        let Some(key) = self.key else { return };
        let restore = Some(key) != near_owned;
        self.next = now + if matches!(key, BELVILLE | STAR_POINT) { 500 } else { 1000 };
        let request = image + REQUEST_DOOR_FLAGS;
        let drive = if matches!(key, BELVILLE | STAR_POINT) { image + SET_DOOR_OPEN_RATIO } else { 0 };
        let Some(doors) = listed(image, key, &self.opening) else {
            if restore {
                *self = Self::default();
            }
            return;
        };
        if !restore && (self.found != doors.len() || leaving) {
            self.found = doors.len();
            tracing::info!("shop doors: owned {key:08x} matched {} streamed panels", self.found);
        }
        self.changed.retain(|door| doors.contains(door));
        self.refused.retain(|door| doors.contains(door));
        self.seen.retain(|door| doors.contains(door));
        self.opening.retain(|o| doors.contains(&o.door));
        for door in doors {
            let first = !self.seen.contains(&door);
            if first {
                self.seen.push(door);
            }
            let Some(status) = door.status() else {
                if first {
                    tracing::info!("shop doors: {key:08x} id {:#018x} unreadable status", door.id);
                }
                continue;
            };
            let flags = status.flags;
            let in_range = !restore && door.in_range(pos, false);
            if first {
                tracing::info!(
                    "shop doors: {key:08x} id {:#018x} panel_index {:?} flags {flags:#010x} current {:#06x} target {:#06x} mode {} in range {in_range} unlock {} drive {}",
                    door.id,
                    door.panel_index,
                    status.current,
                    status.target,
                    status.mode,
                    request != 0,
                    drive != 0
                );
            }
            if let Some(i) = self.opening.iter().position(|o| o.door == door) {
                let o = &mut self.opening[i];
                let away = restore || !door.in_range(pos, true);
                if o.recheck.is_some_and(|t| now >= t || away) {
                    o.recheck = None;
                    o.accepted |= status.our_target();
                    tracing::info!("shop doors: {key:08x} id {:#018x} ratio recheck {status:x?}", door.id);
                }
                if !away {
                    continue;
                }
                // Restore only the closed target we changed. A subsequent
                // script-controlled movement takes priority.
                let accepted = self.opening.swap_remove(i).accepted;
                if accepted && status.our_target() && !status.broken() && flags & 1 == 0 && drive != 0 {
                    // SAFETY: same live record, handle and model at readback.
                    unsafe { call(drive, &[door.id, 0, 0, 2]) };
                    tracing::info!("shop doors: {key:08x} id {:#018x} closing -> {:x?}", door.id, door.status());
                    return;
                }
            }
            if status.can_drive(in_range) && drive != 0 {
                // SAFETY: only measured panels, after unlock was
                // observed. The native takes a door id, f32 ratio, bool, mode.
                unsafe { call(drive, &[door.id, u64::from(1f32.to_bits()), 0, 2]) };
                let after = door.status();
                tracing::info!("shop doors: {key:08x} id {:#018x} opening -> {after:x?}", door.id);
                self.opening.push(Approach {
                    door,
                    recheck: Some(now + 3000),
                    accepted: after.is_some_and(Status::our_target),
                });
                return;
            }
            if request == 0 {
                continue;
            }
            if restore {
                if !self.changed.contains(&door) || flags & 1 != 0 || status.broken() {
                    continue;
                }
            } else if (door.panel_index.is_some() && !in_range) || !unlockable(flags, in_range) || self.refused.contains(&door) {
                continue;
            }
            // SAFETY: exact streamed panel above. Native 395269f19e3f424e
            // accepts (u64 id, request, mask, value, 0). Change bit 0 only.
            unsafe { call(request, &[door.id, 1, 1, u64::from(restore), 0]) };
            let after = door.status().map(|s| s.flags);
            tracing::info!("shop doors: {key:08x} id {:#018x} restore {restore} flags {flags:#x} -> {after:#x?}", door.id);
            if restore {
                self.changed.retain(|d| *d != door);
            } else if after.is_none_or(|f| f & 1 != 0) {
                self.refused.push(door);
            } else if !self.changed.contains(&door) {
                self.changed.push(door);
            }
            // At most one request on a tick. Never call a native per record.
            self.next = now + 150;
            return;
        }
        if restore {
            *self = Self::default();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pool_terrace_excludes_the_street_roof_and_living_room() {
        let balcony = [-4.71, -912.51, 184.05];
        assert_eq!(nearby(balcony), Some(PENTHOUSE));
        assert!(terrace(balcony));
        for pos in [
            [-4.71, -924.31, 184.93],
            [-28.60, -939.30, 10.20],
            [-4.71, -912.51, 188.33],
            [-4.71, -912.51, 193.55],
            [f32::NAN, -912.51, 184.05],
        ] {
            assert!(!terrace(pos));
        }
    }

    #[test]
    fn only_exterior_panels_of_the_matching_property() {
        let at = [-4.71, -913.5, 183.33];
        assert!(matches_panel(PENTHOUSE, SLIDERS[0], at));
        assert!(!matches_panel(PENTHOUSE, SLIDERS[0], [-7.79, -963.35, 193.55]));
        assert!(!matches_panel(PENTHOUSE, PANELS[0].1, at));
        assert!(!matches_panel(BELVILLE, SLIDERS[0], at));
        for (key, model, p, _) in PANELS {
            assert_eq!(nearby(p), Some(key));
            assert!(matches_panel(key, model, p));
            assert!(!matches_panel(PENTHOUSE, model, p));
            assert!(!matches_panel(key, model, [p[0] + 0.5, p[1], p[2]]));
        }
    }

    #[test]
    fn excludes_unloaded_reused_inert_and_broken_objects() {
        assert!(valid_slot(0x02_0005, 0x03_ffff, 0x01_ffff));
        assert!(!valid_slot(0x02_0005, 0x05_ffff, 0x01_ffff));
        assert!(!valid_slot(0x02_0005, 0x02_0000, 0x01_ffff));
        assert!(!valid_slot(0x01_ffff, 0x01_ffff, 0x01_ffff));
        assert!(unlockable(0x0100_10c3, false));
        assert!(!unlockable(0x0100_10c2, true));
        assert!(!unlockable(0x0100_0001, false));
        assert!(unlockable(0x0100_0001, true));
        assert!(!unlockable(0x0108_0001, true));
    }

    #[test]
    fn roof_door_is_limited_to_the_top_landing() {
        let roof = Door { id: 1, record: 2, handle: 3, panel_index: Some(2) };
        let landing = [-7440.60, 669.61, 11.70];
        assert!(roof.in_range(landing, false));
        assert_eq!(nearby(landing), Some(STAR_POINT));
        assert!(roof.in_range([-7436.22, 668.20, 11.70], true));
        assert!(!roof.in_range([-7439.77, 668.77, 7.69], false));
        assert!(!matches_panel(STAR_POINT, PANELS[2].1, [-7436.15, 667.18, 2.67]));
        assert!(!matches_panel(BELVILLE, PANELS[2].1, PANELS[2].2));
    }

    #[test]
    fn only_the_measured_thresholds_drive_on_approach() {
        let hall = Door {
            id: 1,
            record: 2,
            handle: 3,
            panel_index: Some(0),
        };
        let drive = Door { panel_index: Some(1), ..hall };
        let start = [-1436.92, 2998.47, 15.27]; // run 160733, before crossing
        assert!(hall.in_range(start, false));
        assert!(!drive.in_range(start, false));
        assert!(drive.in_range([-1435.24, 2985.20, 15.21], false));
        assert!(!Door { panel_index: None, ..hall }.in_range(start, true));
        assert!(!hall.in_range([-1437.0, 2994.05, 15.27], false));
        assert!(hall.in_range([-1437.0, 2994.05, 15.27], true));
        assert!(!hall.in_range([-1437.0, 2989.93, 15.27], true));
        assert!(!hall.in_range([-1437.0, 2997.01, 19.5], false));
    }

    #[test]
    fn drive_requires_verified_unlock_and_a_resting_closed_panel() {
        let shut = Status {
            flags: 0x0100_10c2,
            current: 0,
            target: 0,
            mode: 0,
        };
        assert!(shut.can_drive(true));
        assert!(!shut.can_drive(false));
        for flags in [0x0100_0001, 0x0100_10c3, 0x0108_0000] {
            assert!(!Status { flags, ..shut }.can_drive(true));
        }
        assert!(!Status { current: 0xbc00, ..shut }.can_drive(true));
        let opening = Status { target: 0x3c00, mode: 2, ..shut };
        assert!(!opening.can_drive(true));
        assert!(opening.our_target());
        assert!(!Status { mode: 3, ..opening }.our_target());
        assert!(!Status { target: 0, ..opening }.our_target());
    }
}
