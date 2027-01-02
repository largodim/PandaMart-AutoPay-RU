//! A way into the properties the player owns (house-entry work,
//! 2026-12-10): standing at a property's door with the shop on, the hint
//! panel offers "Y  Enter <name>"; Y puts the player inside the interior the
//! table names (pinned first, PIN_INTERIOR_IN_MEMORY 0x3e8e980, entered
//! when IS_INTERIOR_READY 0x3e8bdf0 says so or after 3 s); standing where he
//! came in, "Y  Leave" puts him back outside the door, facing away from it.
//! Only for properties the player's inventory holds (the item count, as the
//! shop's purchase checks). In memory only; the title's files are not
//! touched. `LARP_SHOP_ENTRY=0` turns it off.
//!
//! The table is data: a property key, its door (a place and the heading to
//! face when leaving) and the place inside (a place and a heading). The
//! garages' doors are their map points (CptnTrainer's map data, CC BY 4.0,
//! upstream GTAVIMap); the places inside are where GET_INTERIOR_AT_COORDS
//! found the garage's interior (`LARP_SHOP_SURVEY`, run 90).

use crate::modaddr::Addr;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::time::Instant;

use crate::shopprompt::Source;

use crate::shop::call;
use crate::shoprooms::doors::{self, PENTHOUSE};

const GET_ENTITY_COORDS: Addr = Addr(0x3c0_9d00);
const SET_ENTITY_COORDS: Addr = Addr(0x3c1_3760);
const SET_ENTITY_HEADING: Addr = Addr(0x3c1_3b80);
const GET_INTERIOR_FROM_ENTITY: Addr = Addr(0x3e8_5e00);
const GET_INTERIOR_AT_COORDS: Addr = Addr(0x3e8_5d40);
const PIN_INTERIOR: Addr = Addr(0x3e8_e980);
const UNPIN_INTERIOR: Addr = Addr(0x3e9_2fc0);
const IS_INTERIOR_READY: Addr = Addr(0x3e8_bdf0);
const REQUEST_COLLISION_AT_COORD: Addr = Addr(0x446_9e80);
const INVENTORY_ID_FROM_PED: Addr = Addr(0x3e8_a2d0);
const COUNT_WITH_ITEMID: Addr = Addr(0x3e8_a820);
/// IS_PED_IN_ANY_VEHICLE (ped 2 cells, three flags; handler 0x144bf5e90):
/// no door is offered from a vehicle (Y gets the player out of one).
const IN_ANY_VEHICLE: Addr = Addr(0x4bf_5e90);
/// GET_GROUND_Z_AND_NORMAL_FOR_3D_COORD (place 2 cells, ground out*,
/// normal out*; handler 0x143e85910): the first surface below a place.
const GROUND_Z: Addr = Addr(0x3e8_5910);
/// NEW_LOAD_SCENE_START_SPHERE (place 2, radius f32, flags) -> bool,
/// IS_LOAD_SCENE_LOADED () -> bool, NEW_LOAD_SCENE_STOP () [D: int13]. The
/// door area is loaded before the player is put back there (run 157: from
/// the condo, 3.4 km away, he saw low-detail blocks for a few seconds).
const LOAD_SCENE_SPHERE: Addr = Addr(0x446_0840);
const IS_LOAD_SCENE_LOADED: Addr = Addr(0x445_fa60);
const LOAD_SCENE_STOP: Addr = Addr(0x446_08b0);
/// How long the leave waits for the door area at most.
const LEAVE_WAIT_MS: u64 = 6000;

/// One way in: the property, its name on the hint, the point on the map
/// at its door and the place GET_INTERIOR_LOCATION_AND_NAMEHASH gives for
/// its interior (run 90's survey). The door outside and the place inside
/// are made from the two: [`Way::door`], [`Way::inside`].
pub(crate) struct Way {
    pub(crate) key: u32,
    pub(crate) name: &'static str,
    pub(crate) mark: [f32; 3],
    pub(crate) interior: [f32; 3],
    /// A way the mod makes itself (a property with no door of its own, put
    /// into an interior elsewhere): the door outside and the place inside,
    /// each x, y, z, heading. None for a garage (made from mark/interior).
    pub(crate) made: Option<([f32; 4], [f32; 4])>,
}

/// Heading (degrees, 0 north, counter-clockwise as the title's) that faces
/// along (dx, dy).
fn heading(dx: f32, dy: f32) -> f32 {
    (-dx).atan2(dy).to_degrees().rem_euclid(360.0)
}

impl Way {
    /// From the door towards the interior's place, flat, of length 1.
    fn inward(&self) -> (f32, f32) {
        let (dx, dy) = (self.interior[0] - self.mark[0], self.interior[1] - self.mark[1]);
        let n = (dx * dx + dy * dy).sqrt().max(0.01);
        (dx / n, dy / n)
    }

    /// Where the player stands to go in, and is put when he leaves: 1 m
    /// outside the map point, facing away from the door.
    pub(crate) fn door(&self) -> [f32; 4] {
        if let Some((door, _)) = self.made {
            if door == [0.0; 4] {
                // Found at run time (`find_door`) and kept.
                let found = FOUND.lock().unwrap_or_else(|e| e.into_inner());
                return found.iter().find(|f| f.0 == self.key).map_or([0.0, 0.0, -1000.0, 0.0], |f| f.1);
            }
            return door;
        }
        let (dx, dy) = self.inward();
        [self.mark[0] - dx, self.mark[1] - dy, self.mark[2] + 0.5, heading(-dx, -dy)]
    }

    /// Where the player is put inside: 1.5 m in from the map point, facing
    /// in (in run 90 a place 3 m in stood on the parked car).
    pub(crate) fn inside(&self) -> [f32; 4] {
        // A home the mod furnishes (shoprooms.rs table: `room ... home <key>
        // enter ...`) leads into its own room.
        if let Some(enter) = crate::shoprooms::home_inside(self.key) {
            return enter;
        }
        if let Some((_, inside)) = self.made {
            return inside;
        }
        let (dx, dy) = self.inward();
        [self.mark[0] + dx * 1.5, self.mark[1] + dy * 1.5, self.mark[2] + 0.5, heading(dx, dy)]
    }
}

/// The garages whose map point (CptnTrainer's map data, CC BY 4.0) has a
/// name of the shop's 30, with the interior run 90's survey found there
/// (the one with the most grid hits).
pub(crate) static WAYS: [Way; 34] = [
    Way { key: 0xd113_02f8, name: "7th Avenue Garage", mark: [-1406.87, -698.48, 3.71], interior: [-1407.81, -693.08, 2.17], made: None },
    Way { key: 0x2579_7657, name: "Atlantic Court Garage", mark: [1825.42, 1020.52, 4.0], interior: [1819.98, 1020.57, 2.85], made: None },
    Way { key: 0x3ce7_6600, name: "Mitchel Auto Center", mark: [-5449.5, 3593.83, 68.48], interior: [-5442.11, 3595.83, 67.0], made: None },
    Way { key: 0x54b8_0379, name: "McClane Garage", mark: [-2349.46, -3426.35, 9.65], interior: [-2343.72, -3427.03, 8.15], made: None },
    Way { key: 0x4b6d_c92f, name: "Store n' Bolt", mark: [-2919.57, 4216.14, 24.3], interior: [-2926.28, 4212.76, 22.62], made: None },
    Way { key: 0x7223_969a, name: "Wyatt Motors", mark: [-2681.13, 4032.7, 25.13], interior: [-2685.95, 4030.27, 23.47], made: None },
    Way { key: 0x4035_403b, name: "Vela Rota Drive Garage", mark: [-6836.04, 16.82, 9.45], interior: [-6841.39, 16.05, 8.11], made: None },
    Way { key: 0x1d29_20c4, name: "Bonita Court Garage", mark: [1510.8, 2053.22, 5.94], interior: [1507.82, 2057.77, 4.56], made: None },
    Way { key: 0xba1c_a319, name: "Domestic Timbers Garage", mark: [-1820.44, 442.46, 3.66], interior: [-1825.82, 442.06, 2.5], made: None },
    Way { key: 0x5f52_94a6, name: "Scuttlebutt Drive Garage", mark: [-2326.72, -5702.18, 4.37], interior: [-2325.49, -5705.67, 2.85], made: None },
    Way { key: 0x3a65_e599, name: "Paradise Garage", mark: [-3988.59, -3005.88, 5.15], interior: [-3989.62, -3000.59, 3.9], made: None },
    Way { key: 0xa5e2_22d4, name: "Caledonia Boulevard Garage", mark: [-670.73, 1385.55, 3.73], interior: [-673.11, 1382.71, 2.08], made: None },
    Way { key: 0x7225_4fb4, name: "Thompson Court Garage", mark: [1655.13, 443.26, 3.57], interior: [1660.64, 442.1, 2.02], made: None },
    Way { key: 0x8239_8b06, name: "Shore Court Garage", mark: [1951.15, 862.26, 4.71], interior: [1947.46, 862.53, 3.22], made: None },
    Way { key: 0x03a8_c82a, name: "Del Rio Boulevard Garage", mark: [-978.27, 1382.35, 5.05], interior: [-978.28, 1376.91, 3.49], made: None },
    Way { key: 0x6a1e_2fa5, name: "Southside Storage", mark: [-1410.8, -1281.43, 3.39], interior: [-1414.22, -1287.09, 2.1], made: None },
    Way { key: 0xbb1c_2bf6, name: "NE 15th Street Garage", mark: [-343.35, 1709.15, 3.92], interior: [-348.22, 1712.06, 2.04], made: None },
    Way { key: 0x6b73_f22b, name: "Port Gellhorn Station Garage", mark: [-6626.43, 3654.51, 5.42], interior: [-6628.1, 3659.89, 4.27], made: None },
    // Made by the mod (the owner: "make interiors if needed"): property
    // 01c675fb has no name and no place of its own (run 89/90); bought, it
    // is a penthouse: the door is Pegassi Residences' entrance (the game's
    // blip there, run 91), the place inside the penthouse at the top of the
    // tower (interior 0x60a01, where run 93's move stood ready).
    Way {
        key: 0x01c6_75fb,
        name: "Pegassi Penthouse",
        mark: [-28.60, -939.30, 9.70],
        interior: [0.47, -943.63, 183.33],
        made: Some(([-28.60, -939.30, 10.20, 0.0], [-6.43, -966.41, 186.0, 200.0])),
    },
    // The other eight places with no name of their own made into homes
    // (2026-12-11, lead's task). Interiors and the places inside: run 96's
    // scout (the interior's own place, 1 m up; the player stood there on a
    // floor, frames look96\frames). Doors: run 99's probe (open sky at the
    // floor's height next to the room; the player stood outside there,
    // look99\frames); Bayside's and the trailer's are the game's own markers;
    // a door of [0; 4] would be found at run time
    // (`find_door`). At the motel the open ground found by that probe was
    // behind the building. Use the three front portals, 1 m out on the walk.
    Way {
        key: 0x16aa_abe0,
        name: "Port Gellhorn Motel Room",
        mark: [-5365.56, 3490.00, 65.80],
        interior: [-5369.73, 3486.51, 65.80],
        made: Some(([-5365.56, 3490.00, 66.30, 299.0], [-5369.95, 3486.62, 66.3, 0.0])),
    },
    Way {
        key: 0x242f_09fb,
        name: "Bayside Apartment",
        mark: [-466.60, 1231.90, 3.80],
        interior: [-475.00, 1232.06, 11.10],
        made: Some(([-466.60, 1231.90, 4.30, 270.0], [-474.82, 1232.91, 7.9, 90.0])),
    },
    Way {
        key: 0x2bfc_1c7d,
        name: "Key Lento House",
        mark: [-2349.05, -5566.81, 3.43],
        interior: [-2349.05, -5566.81, 3.43],
        made: Some(([-2347.99, -5564.83, 3.06, 330.0], [-2348.99, -5566.56, 4.2, 0.0])),
    },
    Way {
        key: WATSON,
        name: "Watson Bay House",
        mark: [-4580.71, -2932.35, 5.23],
        interior: [-4580.71, -2932.35, 5.23],
        made: Some(([-4590.25, -2926.61, 5.73, 60.0], [-4580.72, -2932.11, 5.9, 0.0])),
    },
    Way {
        key: 0x3bbf_01dd,
        name: "Leonida Keys Trailer",
        mark: [-2675.45, -6052.9, 3.24],
        interior: [-2682.05, -6051.96, 2.93],
        made: Some(([-2675.45, -6052.9, 3.74, 270.0], [-2681.99, -6051.73, 3.8, 90.0])),
    },
    // Selected in the ground-floor lobby (0x92501). Use the same -0.70 m
    // as the normal exit when restoring a visit at the recorded standing Z.
    // The furnished condo still uses its own room, separate from Sky Loft.
    Way {
        key: VICE_SEVEN_CONDO,
        name: "Vice Seven Condo",
        mark: [-1050.49, -1049.05, 1.56],
        interior: [1359.30, 1381.40, 12.30],
        made: Some(([-1050.49, -1049.05, 2.06, 340.0], [1361.30, 1382.95, 12.30, 0.0])),
    },
    Way {
        key: 0x85e7_36e9,
        name: "Port Gellhorn Motel Suite",
        mark: [-5360.31, 3480.52, 65.80],
        interior: [-5364.48, 3477.03, 65.80],
        made: Some(([-5360.31, 3480.52, 66.30, 299.0], [-5364.69, 3477.16, 66.3, 0.0])),
    },
    // Run 98: a furnished living room (sofas, ceiling fan) 30 m east of the
    // game's "Jason's Keys House" blip; it may be that story home's own room.
    // (The Manatee Motel room of run 96/97 is a Kingfishers operation set.)
    Way {
        key: 0xcb30_8c9e,
        name: "Key Lento Beach House",
        mark: [-2321.70, -5526.19, 5.64],
        interior: [-2321.70, -5526.19, 5.64],
        made: Some(([-2316.04, -5520.29, 6.14, 315.0], [-2321.70, -5525.95, 6.2, 0.0])),
    },
    // Not a home: the strip club bought as a business (business.rs). Its
    // owner gets the mod's door line at any hour as well as the game's own
    // double door (run 551: prop_am_door_comind_08a_l/_r either side of
    // -6361.60 3588.82; the street east of it, the entrance hall west).
    Way {
        key: crate::shop::joaat(b"larp_business_delights_cabaret"),
        name: "Delights Cabaret",
        mark: [-6361.60, 3588.82, 6.69],
        interior: [-6373.51, 3575.68, 6.69],
        made: Some(([-6359.60, 3588.82, 7.69, 270.0], [-6363.20, 3588.80, 7.72, 90.0])),
    },
    // Appended because saved pack and main-home action keys use the way index.
    Way {
        key: BELVILLE,
        name: "RASPUTIN's vacation home",
        mark: [-1444.20, 2988.01, 14.24],
        interior: [-1443.49, 2993.86, 14.24],
        made: Some(([-1444.20, 2986.36, 15.19, 180.0], [-1444.20, 2990.02, 15.24, 0.0])),
    },
    Way {
        key: EAST_GRACE,
        name: "East Grace House",
        mark: [-1419.24, 2989.50, 13.84],
        interior: [-1414.44, 2995.35, 13.84],
        made: Some(([-1419.24, 2987.90, 14.35, 180.0], [-1419.24, 2991.40, 14.35, 0.0])),
    },
    Way {
        key: MOTOR_LODGE,
        name: "Gellhorn Motor Lodge",
        mark: [-5352.94, 3467.22, 65.80],
        interior: [-5357.11, 3463.73, 65.80],
        made: Some(([-5352.94, 3467.22, 66.30, 299.0], [-5357.33, 3463.84, 66.30, 0.0])),
    },
    Way {
        key: SKY_LOFT,
        name: "Vice Seven Sky Loft",
        // West sidewalk on the pedestrian route, clear of trucks. The walkway at
        // -1052.25,-1021.98 has no reliable ground, even after streaming.
        mark: [-1068.10, -1015.84, 2.20],
        interior: [-1025.28, -1013.21, 35.51],
        made: Some(([-1068.10, -1015.84, 2.70, 70.0], [-1025.33, -1012.98, 36.20, 0.0])),
    },
    // Keep these slots after the v5 deeds. Customize and primary-home
    // action keys use these indices across saved games.
    Way {
        key: STAR_POINT,
        name: "Star Point House",
        mark: [-7435.85, 668.13, 2.67],
        interior: [-7444.34, 670.55, 6.68],
        made: Some(([-7434.42, 667.67, 3.17, 252.0], [-7437.55, 668.68, 3.17, 72.0])),
    },
    Way {
        key: CUBA_UPSTAIRS,
        name: "Little Cuba Upstairs",
        mark: [-1138.00, 207.10, 5.41],
        interior: [-1142.07, 207.58, 5.41],
        made: Some(([-1137.22, 207.24, 5.91, 280.0], [-1139.58, 206.82, 5.91, 100.0])),
    },
];

const WATSON: u32 = 0x398a_64a7;
pub(crate) const VICE_SEVEN_CONDO: u32 = 0x5c9c_70e7;

// These properties have no inventory item. Store one h line per deed so
// older saves with a single Belville deed continue to load unchanged.
pub(crate) const BELVILLE: u32 = 0x504d_4801;
pub(crate) const EAST_GRACE: u32 = 0x504d_4802;
pub(crate) const MOTOR_LODGE: u32 = 0x504d_4803;
pub(crate) const SKY_LOFT: u32 = 0x504d_4804;
pub(crate) const STAR_POINT: u32 = 0x504d_4805;
pub(crate) const CUBA_UPSTAIRS: u32 = 0x504d_4806;
pub(crate) const DEED_KEYS: [u32; 6] = [BELVILLE, EAST_GRACE, MOTOR_LODGE, SKY_LOFT, STAR_POINT, CUBA_UPSTAIRS];
static DEEDS: AtomicU32 = AtomicU32::new(0);

// Keep the existing land bit at 31. Append upgrades below it without moving older saves.
const ISLAND_DEEDS: [u32; 6] = [
    crate::shopisland::KEY, crate::shopisland::MANSION, crate::shopisland::HELIPAD, crate::shopisland::DOCK,
    crate::shopisland::SECURITY, crate::shopisland::GYM,
];

fn deed_bit(key: u32) -> Option<u32> {
    if let Some(i) = ISLAND_DEEDS.iter().position(|k| *k == key) { return Some(1 << (31 - i)); }
    DEED_KEYS.iter().position(|k| *k == key).map(|i| 1 << i)
}

pub(crate) fn is_deed(key: u32) -> bool {
    deed_bit(key).is_some()
}

// Never move an owner or spawn their fixtures in a missing shell. Watson
// is an inventory purchase but may now be entered from the distant gate.
pub(crate) fn needs_ready_room(key: u32) -> bool {
    matches!(key, WATSON | VICE_SEVEN_CONDO) || DEED_KEYS.contains(&key)
}

fn deed_lines(bits: u32) -> Vec<String> {
    DEED_KEYS.iter().chain(ISLAND_DEEDS.iter()).copied()
        .filter(|&key| deed_bit(key).is_some_and(|bit| bits & bit != 0))
        .map(|key| format!("h {key:08x}")).collect()
}

pub(crate) fn save_deed() -> Vec<String> {
    deed_lines(DEEDS.load(Ordering::Acquire))
}

fn read_deeds(lines: &[String]) -> u32 {
    let bits = crate::modsave::tagged(lines, "h")
        .filter(|fields| fields.len() == 1)
        .filter_map(|fields| u32::from_str_radix(fields[0], 16).ok().and_then(deed_bit))
        .fold(0, |bits, bit| bits | bit);
    // Check after reading every row so the order of the records is irrelevant.
    if bits & (1 << 31) == 0 { bits & (u32::MAX >> ISLAND_DEEDS.len()) } else { bits }
}

pub(crate) fn restore_deed(lines: &[String]) {
    WALKED_IN.store(false, Ordering::Release);
    DEEDS.store(read_deeds(lines), Ordering::Release);
    NEW_DEED.store(true, Ordering::Release);
}

pub(crate) fn buy_deed(key: u32, price: u32) {
    let Some(bit) = deed_bit(key) else { return };
    let island = ISLAND_DEEDS.contains(&key);
    let name = if island {
        if crate::shopisland::refusal(key).is_some() { return; }
        crate::shopisland::upgrade(key).map_or(crate::shopisland::NAME, |(name, _)| name)
    } else if let Some(w) = WAYS.iter().find(|w| w.key == key) {
        w.name
    } else {
        return;
    };
    if DEEDS.fetch_or(bit, Ordering::AcqRel) & bit == 0 {
        if island {
            // A purchased row leaves the enabled list. Keep a repeat press
            // on the free marker instead of the next unpaid improvement.
            larp_hle::settings::shop::focus_first_action(crate::shopisland::KEY);
        } else {
            crate::shoprooms::home_bought(key);
        }
        let paid = crate::shopmoney::money(i64::from(price));
        tracing::info!("shop house: done: {}: bought for {paid}, mod deed {key:08x}", name);
        larp_hle::settings::shop::status(format!("{} is now yours, for {paid}.", name));
    }
}

/// Whether way `w` is one of the mod's homes (a made way that is not a
/// business's door).
pub(crate) fn is_home(w: &Way) -> bool {
    w.made.is_some() && !crate::business::is_business(w.key)
}

/// The title's text label for a mod-made home's blip: the label of the
/// title's own blip at that building where there is one (run 91), else 0
/// (the safehouse sprite's own name).
fn home_label(key: u32) -> u32 {
    match key {
        // "Pegassi Residences"
        0x01c6_75fb => 0xe8e1_9f36,
        // "Bayside Apartment"
        0x242f_09fb => 0x33d5_374f,
        // "Port Gellhorn Motel"
        0x16aa_abe0 | 0x85e7_36e9 | MOTOR_LODGE => 0x25da_b739,
        _ => 0,
    }
}

/// `LARP_SHOP_DOORPROBE=1` (a test): once the player is within 30 m of a
/// made way's place inside, 3 s later, the nearest place with open sky at
/// the room's floor height is looked for around it (the first surface below
/// a point 40 m up is within 1.2 m of the floor: no roof there) and the
/// player is put there; logged, to be written into the table.
///
/// # Safety
/// As `call`.
unsafe fn probe_door(image: usize, w: &Way) -> Option<[f32; 4]> {
    let inside = w.inside();
    // LARP_SHOP_DOORPROBE_AT=<name prefix>:<floor z>:<metres>: that way's
    // door at another height (a street below an upper-floor home), farther.
    let over = std::env::var("LARP_SHOP_DOORPROBE_AT").ok().and_then(|v| {
        let mut it = v.split(':');
        let (n, z, r) = (it.next()?, it.next()?.parse::<f32>().ok()?, it.next()?.parse::<f32>().ok()?);
        w.name.to_ascii_lowercase().starts_with(&n.to_ascii_lowercase()).then_some((z, r))
    });
    let floor = over.map_or(inside[2] - 0.5, |o| o.0);
    let steps = over.map_or(30, |o| ((o.1 - 2.0) / 0.5) as usize);
    let mut best: Option<(f32, f32, f32, f32)> = None;
    for step in 0..steps {
        let r = 2.0 + step as f32 * 0.5;
        for d in 0..24 {
            let a = d as f32 * std::f32::consts::TAU / 24.0;
            let (dx, dy) = (a.sin(), a.cos());
            let (x, y) = (inside[0] + dx * r, inside[1] + dy * r);
            let p = place([x, y, floor + 40.0, 0.0]);
            let mut ground = [0u64; 4];
            let mut normal = [0u64; 4];
            // SAFETY: by contract; the native writes a place into each buffer.
            let ok = unsafe { call(image + GROUND_Z, &[p[0], p[1], ground.as_mut_ptr() as u64, normal.as_mut_ptr() as u64]) }[0] & 0xff != 0;
            // One float at the first pointer [D: FUN_1419afe80 writes
            // *param_2 = z], not a place.
            let gz = f32::from_bits(ground[0] as u32);
            if ok && gz.is_finite() && (gz - floor).abs() < if over.is_some() { 2.0 } else { 1.2 } {
                best = Some((r, dx, dy, gz));
                break;
            }
        }
        if best.is_some() {
            break;
        }
    }
    let Some((r, dx, dy, gz)) = best else {
        tracing::info!("shop entry: probe {}: no open sky at the floor's height within 16.5 m", w.name);
        return None;
    };
    let door = [inside[0] + dx * r, inside[1] + dy * r, gz + 0.5, heading(dx, dy)];
    tracing::info!("shop entry: probe {}: door measured at ({:.2}, {:.2}, {:.2}, {:.0}), {r:.1} m from inside, ground {gz:.2}", w.name, door[0], door[1], door[2], door[3]);
    Some(door)
}

/// Doors found at run time (`find_door`): property key, door.
static FOUND: Mutex<Vec<(u32, [f32; 4])>> = Mutex::new(Vec::new());

/// A door for way `w` whose table gives none: from its place inside, in 16
/// directions, the first point (0.5 m steps, 3 to 24 m) that is in no
/// interior (GET_INTERIOR_AT_COORDS 0) at the place's height; the nearest of
/// them, 1 m further out, facing away. Logged with every direction's distance.
///
/// # Safety
/// As `call`.
unsafe fn find_door(image: usize, w: &Way) -> Option<[f32; 4]> {
    let inside = w.inside();
    let mut best: Option<(f32, f32, f32)> = None;
    let mut seen = Vec::new();
    for d in 0..16 {
        let a = d as f32 * std::f32::consts::TAU / 16.0;
        let (dx, dy) = (a.sin(), a.cos());
        let mut r = 3.0f32;
        let mut hit = None;
        while r <= 24.0 {
            let p = place([inside[0] + dx * r, inside[1] + dy * r, inside[2], 0.0]);
            // SAFETY: by contract.
            if unsafe { call(image + GET_INTERIOR_AT_COORDS, &[p[0], p[1]]) }[0] as i32 == 0 {
                hit = Some(r);
                break;
            }
            r += 0.5;
        }
        seen.push(hit.map_or_else(|| "-".to_owned(), |r| format!("{r:.1}")));
        if let Some(r) = hit {
            if best.is_none_or(|b| r < b.0) {
                best = Some((r, dx, dy));
            }
        }
    }
    tracing::info!("shop entry: {}: first place in no interior by direction (0 = north, clockwise 22.5 each): {}", w.name, seen.join(" "));
    let (r, dx, dy) = best?;
    let door = [inside[0] + dx * (r + 1.0), inside[1] + dy * (r + 1.0), inside[2], heading(dx, dy)];
    tracing::info!("shop entry: {}: door found at ({:.2} {:.2} {:.2}) heading {:.0}, {:.1} m out", w.name, door[0], door[1], door[2], door[3], r + 1.0);
    Some(door)
}

/// How near (metres, flat) the door or the place inside must be.
const NEAR: f32 = 2.5;
/// How long the interior may take to be ready before the move anyway (run
/// 97: 3 s was too short for the Keys house; the player stood on its patio).
const READY_WAIT_MS: u64 = 8000;

enum Where {
    Outside,
    /// The key was pressed at way `i`'s door; the interior is pinned.
    Entering { i: usize, since: u64, interior: i32, from: [f32; 4] },
    Inside { i: usize, interior: i32, from: [f32; 4], since: u64 },
    /// Y was held to leave way `i`: the door area loads, then he is put there.
    Leaving { i: usize, since: u64, from: [f32; 4], scene: bool },
}

struct State {
    at: Where,
    /// Frames to ask for (ms since the first call), with `LARP_CAPTURE`.
    shots: Vec<u64>,
    /// Per way: owned (refreshed every few seconds).
    owned: Vec<bool>,
    owned_at: u64,
    /// The way whose interior was pinned because the player came near.
    pinned: Option<(usize, i32)>,
    /// The doors of the table that are found at run time were looked for.
    doors_found: bool,
    /// `LARP_SHOP_DOORPROBE`: the way being probed and since when; done ones.
    probing: Option<(usize, u64)>,
    probed: Vec<usize>,
    session: (u64, [u64; 2]),
    access: doors::Access,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

struct Patient {
    session: (u64, [u64; 2]),
    home: u32,
    arrived: Instant,
}
static PATIENT: Mutex<Option<Patient>> = Mutex::new(None);

// Allow time to finish the exit animation and pin the normal entry. Moving
// away, changing character or changing save cancels the handoff.
fn patient_entry(pending: &mut Option<Patient>, session: (u64, [u64; 2]), door: Option<(u32, f32)>) -> bool {
    let Some(p) = pending.as_ref() else { return false };
    let elapsed = p.arrived.elapsed().as_millis();
    if session != p.session || elapsed > 6000 ||
        (elapsed > 500 && !door.is_some_and(|(key, distance)| key == p.home && distance <= 1.5)) {
        *pending = None;
        return false;
    }
    if elapsed < 2500 { return false; }
    *pending = None;
    true
}
static OFF: AtomicBool = AtomicBool::new(false);
// On Tequila Native 2.0 both pin and unpin can fault when the world is
// streaming. Select this before installing the shop, never during a visit.
static NATIVE_STREAMING: AtomicBool = AtomicBool::new(false);

pub(crate) fn use_native_streaming() {
    NATIVE_STREAMING.store(true, Ordering::Release);
    tracing::info!("shop entry: Tequila Native streaming, no proximity pins, wait for a ready interior on entry");
}

pub(crate) fn native_streaming() -> bool {
    NATIVE_STREAMING.load(Ordering::Acquire)
}

fn entry_timed_out(native: bool, key: u32, ready: bool, elapsed: u64) -> bool {
    (native || needs_ready_room(key)) && !ready && elapsed >= READY_WAIT_MS
}
static BUSY: AtomicBool = AtomicBool::new(false);
static NEXT_MS: AtomicU64 = AtomicU64::new(0);
static STARTED: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

fn place(v: [f32; 4]) -> [u64; 2] {
    [u64::from(v[0].to_bits()) | u64::from(v[1].to_bits()) << 32, u64::from(v[2].to_bits())]
}

fn nearby_owner(pos: [f32; 3], owned: &[bool], ready: bool) -> Option<usize> {
    let key = doors::nearby(pos)?;
    WAYS.iter().position(|w| w.key == key).filter(|&i| ready && owned.get(i) == Some(&true))
}

fn flat(a: [f32; 3], b: [f32; 4]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

// A save load or character change discards the previous visit. If the new
// owner is already inside, restore the Leave action without moving anyone.
// Resolve the shell at the current way's actual landing each time. The
// condo and loft share a tower but use different interiors.
fn resumed_visit(
    pos: [f32; 3],
    owned: &[bool],
    ready: bool,
    now: u64,
    inspect: impl FnOnce([f32; 4]) -> (i32, i32, bool),
) -> Option<Where> {
    if !ready {
        return None;
    }
    let (i, w) = WAYS.iter().enumerate().find(|(i, w)| {
        let radius = match w.key {
            VICE_SEVEN_CONDO => 10.0,
            SKY_LOFT => 22.0,
            EAST_GRACE => 12.0,
            MOTOR_LODGE | CUBA_UPSTAIRS => 8.0,
            STAR_POINT => 26.0,
            _ => return false,
        };
        // The villa has several floors in one shell. Only resume when
        // the native interior also matches the entrance below.
        let floors = if w.key == STAR_POINT { 6.0 } else { 3.0 };
        owned.get(*i) == Some(&true) && (pos[2] - w.interior[2]).abs() < floors
            && flat(pos, w.inside()) < radius && w.approach(pos).1.is_none()
    })?;
    let (interior, here, on_foot_and_loaded) = inspect(w.inside());
    (on_foot_and_loaded && interior != 0 && here == interior)
        .then(|| Where::Inside { i, interior, from: w.door(), since: now })
}

// GuardDrive: the lawn at the blip is a full storey below the veranda.
// Its gate is on the other side of the house, outside the 40 m pre-load
// radius. Keep one map marker and one deed. Leave returns to the actual
// spot where Y was held, facing away from the entrance.
pub(crate) const WATSON_GATE: [f32; 4] = [-4551.90, -2961.90, 3.20, 225.0];
const WATSON_YARD: [f32; 4] = [-4591.60, -2925.75, 2.40, 60.0];

impl Way {
    /// Horizontal distance for streaming and, if in reach, the exit heading.
    fn approach(&self, pos: [f32; 3]) -> (f32, Option<f32>) {
        let door = self.door();
        let d = flat(pos, door);
        if self.key == CUBA_UPSTAIRS {
            // The downstairs tenant shares the exact same doorway XY.
            return (d, (d < 1.65 && (pos[2] - door[2]).abs() < 1.4).then_some(door[3]));
        }
        if self.key == WATSON {
            let gate = flat(pos, WATSON_GATE);
            if gate < d {
                return (gate, (gate < 4.0 && (pos[2] - WATSON_GATE[2]).abs() < 2.0).then_some(WATSON_GATE[3]));
            }
            if pos[2] < 4.25 {
                let yard = flat(pos, WATSON_YARD);
                return (yard, (yard < 3.5 && (pos[2] - WATSON_YARD[2]).abs() < 2.0).then_some(WATSON_YARD[3]));
            }
        }
        (d, (d < NEAR && (pos[2] - door[2]).abs() < 3.0).then_some(door[3]))
    }
}

fn approaches(pos: [f32; 3], owned: &[bool], ready: bool) -> impl Iterator<Item = (usize, f32, Option<f32>)> + Clone + '_ {
    WAYS.iter().enumerate()
        .filter(move |(i, w)| owned.get(*i) == Some(&true) && (!matches!(w.key, WATSON | VICE_SEVEN_CONDO) || ready))
        .map(move |(i, w)| {
            let (dist, heading) = w.approach(pos);
            (i, dist, heading)
        })
}

// A player can walk in from the driveway or pool without using our front
// door. Verify the title's actual interior before enabling the house packs.
static WALKED_IN: AtomicBool = AtomicBool::new(false);
static NEW_DEED: AtomicBool = AtomicBool::new(false);

fn within_belville(pos: [f32; 3]) -> bool {
    (-1456.0..=-1431.5).contains(&pos[0]) && (2988.10..=2999.50).contains(&pos[1])
        && (14.0..=16.85).contains(&pos[2])
}

/// The home occupied via a mod door, or via a physical entrance in Belville.
pub(crate) fn inside_home() -> Option<u32> {
    match STATE.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|s| &s.at) {
        // (Still in while the door area loads: the room's things stay until he goes.)
        Some(Where::Inside { i, .. } | Where::Leaving { i, .. }) if is_deed(WAYS[*i].key) => owned(WAYS[*i].key).then_some(WAYS[*i].key),
        Some(Where::Inside { i, .. } | Where::Leaving { i, .. }) => Some(WAYS[*i].key),
        Some(Where::Outside) if WALKED_IN.load(Ordering::Acquire) && owned(BELVILLE) => Some(BELVILLE),
        _ => None,
    }
}

/// The home whose door the player is going through now (its room is being
/// made; he is still outside).
pub(crate) fn entering_home() -> Option<u32> {
    match STATE.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|s| &s.at) {
        Some(Where::Entering { i, .. }) => Some(WAYS[*i].key),
        _ => None,
    }
}

/// Whether the player owns the way with this property key (as last read).
pub(crate) fn owned(key: u32) -> bool {
    if let Some(bit) = deed_bit(key) {
        return crate::modsave::ready() && DEEDS.load(Ordering::Acquire) & bit != 0;
    }
    let Some(i) = WAYS.iter().position(|w| w.key == key) else { return false };
    STATE.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|s| s.owned.get(i).copied().unwrap_or(false))
}

/// The door of the way with this property key (where a save made inside
/// its furnished room resumes, shoprooms.rs).
pub(crate) fn door_of(key: u32) -> Option<[f32; 4]> {
    WAYS.iter().find(|w| w.key == key).map(Way::door)
}

/// On every call of the shop's hook (a script thread, inside a native call).
pub(crate) fn tick(image: usize, handler: usize) {
    if OFF.load(Ordering::Relaxed) || image == 0 || handler == 0 {
        return;
    }
    let now = STARTED.get_or_init(Instant::now).elapsed().as_millis() as u64;
    if now < NEXT_MS.load(Ordering::Relaxed) || BUSY.swap(true, Ordering::Acquire) {
        return;
    }
    NEXT_MS.store(now + 150, Ordering::Relaxed);
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        if std::env::var("LARP_SHOP_ENTRY").as_deref() == Ok("0") || WAYS.is_empty() {
            OFF.store(true, Ordering::Relaxed);
            drop(guard);
            BUSY.store(false, Ordering::Release);
            return;
        }
        tracing::info!("shop entry: on, {} ways in", WAYS.len());
        *guard = Some(State {
            at: Where::Outside, shots: Vec::new(), owned: vec![false; WAYS.len()], owned_at: 0, pinned: None, doors_found: false, probing: None, probed: Vec::new(),
            session: (0, [0; 2]), access: doors::Access::default(),
        });
    }
    if let Some(s) = guard.as_mut() {
        // SAFETY: on the hook's script thread inside a native call; the
        // natives are this build's and take these cells.
        unsafe { step(image, handler, s, now) };
    }
    drop(guard);
    BUSY.store(false, Ordering::Release);
}

/// The armored ambulance has finished its physical trip. Use exactly
/// the normal home exit, only after the caller confirms ground clearance.
/// # Safety
/// As `call`, for the live player on the script thread.
pub(crate) unsafe fn return_patient(image: usize, me: [u64; 2], home: u32, door: [f32; 4]) -> bool {
    if [REQUEST_COLLISION_AT_COORD, SET_ENTITY_COORDS, SET_ENTITY_HEADING, IN_ANY_VEHICLE, GET_INTERIOR_FROM_ENTITY]
        .iter().any(|a| image + *a == 0) {
        return false;
    }
    unsafe {
        if call(image + IN_ANY_VEHICLE, &[me[0], me[1], 0, 0, 0])[0] & 255 != 0
            || call(image + GET_INTERIOR_FROM_ENTITY, &me)[0] as u32 != 0 {
            return false;
        }
        put(image, me, door);
    }
    *PATIENT.lock().unwrap_or_else(|e| e.into_inner()) = Some(Patient {
        session: (crate::modsave::generation(), me), home, arrived: Instant::now(),
    });
    true
}

/// Puts the ped at `to` facing `to[3]`.
///
/// # Safety
/// As `call`.
unsafe fn put(image: usize, me: [u64; 2], to: [f32; 4]) {
    let p = place(to);
    // SAFETY: by contract; SET_ENTITY_COORDS with its nine cells (handler
    // 0x143c13760: entity, place, three axis flags, clear area, a float).
    unsafe {
        call(image + REQUEST_COLLISION_AT_COORD, &[p[0], p[1]]);
        call(image + SET_ENTITY_COORDS, &[me[0], me[1], p[0], p[1], 0, 0, 0, 0, 0]);
        call(image + SET_ENTITY_HEADING, &[me[0], me[1], u64::from(to[3].to_bits())]);
    }
    // (A door's put is a jump: the game's actions that come with it are not
    // ones at a fixture; a home's inside can be a few metres from its door.)
    crate::shophud::note_jump();
}

/// # Safety
/// As `call`.
unsafe fn step(image: usize, handler: usize, s: &mut State, now: u64) {
    // SAFETY: by contract, throughout.
    unsafe {
        let me = call(handler, &[]);
        if me[0] == 0 && me[1] == 0 {
            return;
        }
        let me = [me[0], me[1]];
        // The interiors' bounds are there a while after the world begins.
        if !s.doors_found && now >= 20_000 {
            s.doors_found = true;
            for w in WAYS.iter().filter(|w| w.made.is_some_and(|m| m.0 == [0.0; 4])) {
                if let Some(door) = find_door(image, w) {
                    FOUND.lock().unwrap_or_else(|e| e.into_inner()).push((w.key, door));
                }
            }
        }
        let r = call(image + GET_ENTITY_COORDS, &[me[0], me[1], 1]);
        let pos = [f32::from_bits(r[0] as u32), f32::from_bits((r[0] >> 32) as u32), f32::from_bits(r[1] as u32)];
        // A restored save can start in a different house. Never carry an
        // entry, an exit destination, or cached access across that load.
        if NEW_DEED.swap(false, Ordering::AcqRel) {
            s.owned_at = 0;
            if matches!(s.at, Where::Inside { i, .. } | Where::Entering { i, .. } | Where::Leaving { i, .. } if needs_ready_room(WAYS[i].key)) {
                s.at = Where::Outside;
            }
        }
        let walked_in = within_belville(pos) && owned(BELVILLE) && {
            let p = place([-1443.49, 2993.86, 15.24, 0.0]);
            let home = call(image + GET_INTERIOR_AT_COORDS, &[p[0], p[1]])[0] as u32;
            home != 0 && call(image + GET_INTERIOR_FROM_ENTITY, &me)[0] as u32 == home
        };
        if WALKED_IN.swap(walked_in, Ordering::AcqRel) != walked_in {
            tracing::info!("shop entry: Belville interior {walked_in} at {:.2} {:.2} {:.2}", pos[0], pos[1], pos[2]);
        }
        // LARP_SHOP_DOORPROBE=1 (every made way) or =<name prefix> (that one).
        let probe = std::env::var("LARP_SHOP_DOORPROBE").ok().filter(|v| !v.is_empty());
        if let Some(only) = probe {
            match s.probing {
                None => {
                    let next = (0..WAYS.len())
                        .filter(|i| WAYS[*i].made.is_some() && (only == "1" || WAYS[*i].name.to_ascii_lowercase().starts_with(&only.to_ascii_lowercase())) && !s.probed.contains(i) && flat(pos, WAYS[*i].inside()) < 30.0)
                        .min_by(|a, b| flat(pos, WAYS[*a].inside()).total_cmp(&flat(pos, WAYS[*b].inside())));
                    if let Some(i) = next {
                        s.probing = Some((i, now));
                    }
                }
                Some((i, since)) if now >= since + 3000 => {
                    s.probing = None;
                    s.probed.push(i);
                    if let Some(door) = probe_door(image, &WAYS[i]) {
                        put(image, me, [door[0], door[1], door[2], door[3]]);
                        s.shots.push(now + 4000);
                    }
                }
                _ => {}
            }
        }
        let generation = crate::modsave::generation();
        if s.session != (generation, me) {
            // Never reuse a panel handle or an in-progress terrace move in
            // another world, or a character's deed on the next character.
            if s.session.0 != generation {
                s.access = doors::Access::default();
            } else {
                s.access.reset_player();
            }
            s.session = (generation, me);
            s.owned_at = 0;
            if matches!(s.at, Where::Inside { i, .. } | Where::Entering { i, .. } | Where::Leaving { i, .. } if (WAYS[i].key == PENTHOUSE || needs_ready_room(WAYS[i].key))) {
                s.at = Where::Outside;
            }
        }
        if now >= s.owned_at {
            s.owned_at = now + 4000;
            let inventory = call(image + INVENTORY_ID_FROM_PED, &[me[0], me[1]])[0] as u32;
            for (i, w) in WAYS.iter().enumerate() {
                let owned = if is_deed(w.key) {
                    owned(w.key)
                } else {
                    call(image + COUNT_WITH_ITEMID, &[u64::from(inventory), u64::from(w.key), 0])[0] as i64 > 0 || crate::business::owns(w.key)
                };
                if owned != s.owned[i] {
                    tracing::info!("shop entry: {} ({:08x}) owned {owned}", w.name, w.key);
                }
                s.owned[i] = owned;
            }
            // The mod's own homes get a map blip at their door while owned
            // (the title marks the garages itself).
            let homes = (0..WAYS.len())
                .filter(|&i| s.owned[i] && is_home(&WAYS[i]))
                .map(|i| {
                    let d = WAYS[i].door();
                    crate::shopmap::Want { key: WAYS[i].key, at: [d[0], d[1], d[2] - 0.5], sprite: crate::shopmap::HOME_SPRITE, label: home_label(WAYS[i].key) }
                })
                .collect();
            crate::shopmap::set_homes(homes);
        }
        if let Some(p) = s.shots.iter().position(|&t| now >= t) {
            s.shots.remove(p);
            if let Ok(dir) = std::env::var("LARP_CAPTURE") {
                let _ = std::fs::write(std::path::Path::new(&dir).join("now"), b"");
                tracing::info!("shop entry: frame asked for");
            }
        }
        // The line goes through the prompt arbiter (shopprompt.rs: the
        // nearest spot's line shows); the press is taken before it is offered.
        // (No door move in the middle of a set at one of the mod's gym
        // pieces: shoprooms::gym_set_live.)
        let pressed = crate::shopprompt::pressed(Source::Door) && crate::shoprooms::gym_set_live().is_none();
        let ready = crate::modsave::ready();
        let owner = nearby_owner(pos, &s.owned, ready);
        if ready {
            s.access.tick(image, now, owner.map(|i| WAYS[i].key), pos);
        } else {
            s.access = doors::Access::default();
        }
        if matches!(s.at, Where::Inside { i, .. } | Where::Entering { i, .. } if (WAYS[i].key == PENTHOUSE || needs_ready_room(WAYS[i].key)) && (!ready || !s.owned[i])) {
            s.at = Where::Outside;
        }
        if matches!(s.at, Where::Outside)
            && let Some(visit @ Where::Inside { i, interior, .. }) = resumed_visit(pos, &s.owned, ready, now, |inside| {
                let p = place(inside);
                let shell = call(image + GET_INTERIOR_AT_COORDS, &[p[0], p[1]])[0] as i32;
                let here = call(image + GET_INTERIOR_FROM_ENTITY, &[me[0], me[1]])[0] as i32;
                let valid = shell != 0 && here == shell
                    && call(image + IS_INTERIOR_READY, &[shell as u32 as u64])[0] & 0xff != 0
                    && call(image + IN_ANY_VEHICLE, &[me[0], me[1], 0, 0, 0])[0] & 0xff == 0;
                (shell, here, valid)
            })
        {
            let w = &WAYS[i];
            crate::shoprooms::prepare(w.key);
            s.at = visit;
            tracing::info!("shop entry: resumed inside {} (interior {interior:#x})", w.name);
            // A queued Door press belongs to the old visit, never this exit.
            crate::shopprompt::offer(Source::Door, None);
            return;
        }
        if let Some(i) = owner.filter(|&i| WAYS[i].key == PENTHOUSE && (matches!(s.at, Where::Outside) || matches!(s.at, Where::Inside { i: j, .. } if i == j))) {
            let w = &WAYS[i];
            let on_foot = call(image + IN_ANY_VEHICLE, &[me[0], me[1], 0, 0, 0])[0] & 0xff == 0;
            let p = place(w.inside());
            let shell = call(image + GET_INTERIOR_AT_COORDS, &[p[0], p[1]])[0] as i32;
            if on_foot && doors::terrace(pos) {
                // A story load can leave the owner outside the glass and
                // outside the room radius. Keep a manual way in even when
                // this build has no registered door there. The next Leave
                // must lead to the street, never back onto the balcony.
                crate::shopprompt::offer(Source::Door, Some((0.0, format!("Hold Y   Enter {}", w.name))));
                if pressed {
                    if !native_streaming() && s.pinned != Some((i, shell)) {
                        if let Some((_, old)) = s.pinned.take().filter(|p| p.1 != 0) {
                            call(image + UNPIN_INTERIOR, &[old as u32 as u64]);
                        }
                        if shell != 0 {
                            call(image + PIN_INTERIOR, &[shell as u32 as u64]);
                        }
                        s.pinned = Some((i, shell));
                    }
                    tracing::info!("shop penthouse: terrace entry requested at {:.2} {:.2} {:.2}", pos[0], pos[1], pos[2]);
                    crate::shoprooms::prepare(w.key);
                    s.at = Where::Entering { i, since: now, interior: shell, from: w.door() };
                }
                return;
            }
            // Walked in through the actual panel or resumed in the room.
            // Adopt the visit in place so the normal gym exit works.
            if on_foot && matches!(s.at, Where::Outside) && pos[2] < 187.9 && shell != 0 && call(image + GET_INTERIOR_FROM_ENTITY, &[me[0], me[1]])[0] as i32 == shell {
                crate::shoprooms::prepare(w.key);
                s.at = Where::Inside { i, interior: shell, from: w.door(), since: now };
                tracing::info!("shop penthouse: resumed inside at {:.2} {:.2} {:.2}", pos[0], pos[1], pos[2]);
            }
        }
        match s.at {
            Where::Outside => {
                let in_vehicle = call(image + IN_ANY_VEHICLE, &[me[0], me[1], 0, 0, 0])[0] & 0xff != 0;
                let nearby = approaches(pos, &s.owned, ready);
                let at_door = nearby.clone()
                    .filter_map(|(i, d, h)| h.filter(|_| !in_vehicle).map(|heading| (i, d, heading)))
                    .min_by(|a, b| a.1.total_cmp(&b.1));
                // The interior is pinned once the player is within 40 m.
                // The nearest one (run 100: two motel rooms 10 m apart; the
                // first in the table was pinned for the other's door).
                let near = at_door.map(|a| a.0).or_else(|| {
                    nearby.filter(|(_, d, _)| *d < 40.0).min_by(|a, b| a.1.total_cmp(&b.1)).map(|a| a.0)
                });
                // The interior of the owned way within 40 m is pinned; the
                // one pinned before is let go when that changes (a move from
                // one way to another, run 94).
                if !native_streaming() && near != s.pinned.map(|p| p.0) {
                    if let Some((i, interior)) = s.pinned.take() {
                        if interior != 0 {
                            call(image + UNPIN_INTERIOR, &[interior as u32 as u64]);
                        }
                        tracing::info!("shop entry: away from {}: its interior {interior:#x} unpinned", WAYS[i].name);
                    }
                    if let Some(i) = near {
                        let p = place(WAYS[i].inside());
                        let interior = call(image + GET_INTERIOR_AT_COORDS, &[p[0], p[1]])[0] as i32;
                        if interior != 0 {
                            call(image + PIN_INTERIOR, &[interior as u32 as u64]);
                        }
                        tracing::info!("shop entry: near {}: its interior {interior:#x} pinned", WAYS[i].name);
                        s.pinned = Some((i, interior));
                    }
                }
                let medical = patient_entry(&mut PATIENT.lock().unwrap_or_else(|e| e.into_inner()),
                    s.session, at_door.filter(|(i, _, _)| is_home(&WAYS[*i]) && ready)
                        .map(|(i, distance, _)| (WAYS[i].key, distance)));
                match at_door {
                    Some((i, distance, heading)) => {
                        crate::shopprompt::offer(Source::Door, Some((distance, format!("Hold Y   Enter {}", WAYS[i].name))));
                        if pressed || medical {
                            let mut interior = s.pinned.filter(|p| p.0 == i).map_or(0, |p| p.1);
                            if !native_streaming() && interior == 0 {
                                let p = place(WAYS[i].inside());
                                interior = call(image + GET_INTERIOR_AT_COORDS, &[p[0], p[1]])[0] as i32;
                                if interior != 0 {
                                    call(image + PIN_INTERIOR, &[interior as u32 as u64]);
                                    s.pinned = Some((i, interior));
                                }
                            }
                            let action = if medical { "PandaMed" } else { "Y" };
                            tracing::info!("shop entry: {action} at the door of {}: entering (interior {interior:#x})", WAYS[i].name);
                            // Its props (if the mod furnishes it) are made first.
                            crate::shoprooms::prepare(WAYS[i].key);
                            // Where he stands now is where he goes back to.
                            let from = [pos[0], pos[1], pos[2] - 0.7, heading];
                            s.at = Where::Entering { i, since: now, interior, from };
                        }
                    }
                    None => crate::shopprompt::offer(Source::Door, None),
                }
            }
            Where::Entering { i, since, mut interior, from } => {
                crate::shopprompt::offer(Source::Door, Some((0.0, format!("Entering {}.", WAYS[i].name))));
                let native = native_streaming();
                if native || WAYS[i].key == WATSON {
                    // The gate may stream before the house. An initial zero
                    // is not a pinned shell, so resolve it again while waiting.
                    let p = place(WAYS[i].inside());
                    call(image + REQUEST_COLLISION_AT_COORD, &[p[0], p[1]]);
                    if native {
                        // The streamed shell can change while the request is pending.
                        interior = call(image + GET_INTERIOR_AT_COORDS, &[p[0], p[1]])[0] as i32;
                        s.at = Where::Entering { i, since, interior, from };
                    } else if interior == 0 {
                        interior = call(image + GET_INTERIOR_AT_COORDS, &[p[0], p[1]])[0] as i32;
                        if interior != 0 {
                            call(image + PIN_INTERIOR, &[interior as u32 as u64]);
                            s.pinned = Some((i, interior));
                            s.at = Where::Entering { i, since, interior, from };
                        }
                    }
                }
                let ready = interior != 0 && call(image + IS_INTERIOR_READY, &[interior as u32 as u64])[0] & 0xff != 0;
                let furnished = crate::shoprooms::prepared(WAYS[i].key);
                if entry_timed_out(native, WAYS[i].key, ready, now.saturating_sub(since)) {
                    crate::shoprooms::cancel_prepare(WAYS[i].key);
                    s.at = Where::Outside;
                    crate::shopprompt::offer(Source::Door, None);
                    larp_hle::settings::shop::status("Home still loading. Try the door again.");
                    tracing::warn!("shop entry: {} not ready, stayed outside", WAYS[i].name);
                } else if ready && furnished || now >= since + READY_WAIT_MS {
                    put(image, me, WAYS[i].inside());
                    tracing::info!("shop entry: {} entered after {} ms (interior ready {ready})", WAYS[i].name, now - since);
                    s.shots.extend([now + 3000, now + 8000]);
                    crate::shopprompt::offer(Source::Door, Some((0.0, format!("Hold Y   Leave {}", WAYS[i].name))));
                    s.at = Where::Inside { i, interior, from, since: now };
                }
            }
            Where::Inside { i, interior, from, since } => {
                let w = &WAYS[i];
                let here = call(image + GET_INTERIOR_FROM_ENTITY, &[me[0], me[1]])[0] as i32;
                // While one of the game's own prompts shows (a kettlebell, a
                // fridge of the game's) the Leave line reaches 1 m only: in a
                // small home the bed and kettlebell stand within 2.5 m of where
                // he came in, and a hold meant for them left the home (run 514).
                // (Any of the game's prompts, the standing ones and a locked
                // kettlebell's included: run 552's hold beside one left.)
                let reach = if crate::shophome::any_game_prompt_now(image) { 1.0 }
                    else if w.key == CUBA_UPSTAIRS { 1.65 } else { NEAR };
                let vertical = if w.key == CUBA_UPSTAIRS { 1.4 } else { 3.0 };
                if flat(pos, w.inside()) < reach && (pos[2] - w.inside()[2]).abs() < vertical {
                    crate::shopprompt::offer(Source::Door, Some((flat(pos, w.inside()), format!("Hold Y   Leave {}", w.name))));
                    if pressed {
                        let p = place(from);
                        call(image + REQUEST_COLLISION_AT_COORD, &[p[0], p[1]]);
                        let scene = call(image + LOAD_SCENE_SPHERE, &[p[0], p[1], u64::from(50f32.to_bits()), 0])[0] & 0xff != 0;
                        tracing::info!("shop entry: Y inside {}: the door area is loaded first (load scene started {scene})", w.name);
                        crate::shopprompt::offer(Source::Door, Some((0.0, format!("Leaving {}.", w.name))));
                        s.at = Where::Leaving { i, since: now, from, scene };
                    }
                } else {
                    crate::shopprompt::offer(Source::Door, None);
                    // Out another way: 60 m off, or outdoors at another owned
                    // home's door (run 177: the motel suite's door, 12 m from
                    // the motel room, offered nothing while he still counted
                    // as in the room; a pool terrace is outdoors too, so being
                    // outdoors alone is not enough).
                    let d = flat(pos, w.inside());
                    // The title can move a restored player back to the street.
                    // Re-arm that same entrance, as for Watson's gate.
                    let at_other_door = approaches(pos, &s.owned, ready)
                        .any(|(j, _, h)| h.is_some() && (j != i || matches!(w.key, WATSON | EAST_GRACE | MOTOR_LODGE | SKY_LOFT | STAR_POINT | CUBA_UPSTAIRS)));
                    if (here == 0 && at_other_door && now > since + 4000) || (d > 60.0 && here != interior) || (w.key == PENTHOUSE && pos[2] < 170.0) {
                        tracing::info!("shop entry: the player left {} another way ({d:.0} m off, interior {here:#x})", w.name);
                        s.at = Where::Outside;
                    }
                }
            }
            Where::Leaving { i, since, from, scene } => {
                let loaded = scene && call(image + IS_LOAD_SCENE_LOADED, &[])[0] & 0xff != 0;
                if loaded || !scene || now >= since + LEAVE_WAIT_MS {
                    put(image, me, from);
                    if scene {
                        call(image + LOAD_SCENE_STOP, &[]);
                    }
                    tracing::info!("shop entry: left {} after {} ms (door area loaded {loaded}) to where he came in ({:.2} {:.2} {:.2})", WAYS[i].name, now - since, from[0], from[1], from[2]);
                    s.shots.extend([now + 3000, now + 8000]);
                    crate::shopprompt::offer(Source::Door, None);
                    s.at = Where::Outside;
                } else {
                    crate::shopprompt::offer(Source::Door, Some((0.0, format!("Leaving {}.", WAYS[i].name))));
                }
            }
        }
    }
}

#[cfg(test)]
mod resume_tests {
    use super::*;

    #[test]
    fn native_timeout_never_moves_into_an_unloaded_penthouse_or_garage() {
        for key in [PENTHOUSE, 0x03a8_c82a, WATSON] {
            assert!(!entry_timed_out(true, key, false, READY_WAIT_MS - 1));
            assert!(entry_timed_out(true, key, false, READY_WAIT_MS));
            assert!(!entry_timed_out(true, key, true, READY_WAIT_MS));
        }
        assert!(!entry_timed_out(false, 0x03a8_c82a, false, READY_WAIT_MS));
        assert!(entry_timed_out(false, WATSON, false, READY_WAIT_MS));
    }

    #[test]
    fn medical_entry_is_one_shot_and_limited_to_the_same_patient_at_the_owned_door() {
        let session = (1, [42, 99]);
        let door = Some((VICE_SEVEN_CONDO, 0.6));
        let pending = |ms| Some(Patient {session, home: VICE_SEVEN_CONDO,
            arrived: Instant::now() - std::time::Duration::from_millis(ms)});
        let mut p = pending(2700);
        assert!(patient_entry(&mut p, session, door));
        assert!(!patient_entry(&mut p, session, door));
        assert!(!patient_entry(&mut pending(100), session, door));
        assert!(!patient_entry(&mut pending(6100), session, door));
        assert!(!patient_entry(&mut pending(2700), (2, session.1), door));
        assert!(!patient_entry(&mut pending(2700), (1, [99, 42]), door));
        for other in [None, Some((WATSON, 0.1)), Some((VICE_SEVEN_CONDO, 1.9))] {
            let mut p = pending(1000);
            assert!(!patient_entry(&mut p, session, other));
            assert!(!patient_entry(&mut p, session, door));
        }
    }

    #[test]
    fn vice_seven_condo_uses_the_lobby_and_keeps_the_loft_separate() {
        let condo = WAYS.iter().find(|w| w.key == VICE_SEVEN_CONDO).unwrap();
        assert!(!is_deed(condo.key) && needs_ready_room(condo.key));
        let lobby = [-1050.49, -1049.05, 2.76];
        let loft = WAYS.iter().find(|w| w.key == SKY_LOFT).unwrap();
        let [x, y, z, heading] = condo.door();
        assert_eq!([x, y], [lobby[0], lobby[1]]);
        assert!((z + 0.7 - lobby[2]).abs() < 0.001);
        assert_eq!(condo.approach(lobby).1, Some(heading));
        assert_eq!(condo.approach([-1050.33, -1012.98, 6.39]).1, None);
        assert_eq!(loft.approach(lobby).1, None);
        assert_eq!(loft.door(), [-1068.10, -1015.84, 2.70, 70.0]);
        assert_ne!(condo.inside(), loft.inside());
    }

    #[test]
    fn motel_prompts_follow_the_front_portals_and_exclude_the_service_lane() {
        // Each threshold is the center of the door, not its hinge.
        for (key, threshold, rear) in [
            (0x16aa_abe0, [-5366.43, 3489.51, 66.30], [-5374.71, 3483.87, 66.17]),
            (0x85e7_36e9, [-5361.18, 3480.03, 66.30], [-5369.45, 3474.41, 66.18]),
            (MOTOR_LODGE, [-5353.81, 3466.73, 66.30], [-5362.09, 3461.09, 66.17]),
        ] {
            let w = WAYS.iter().find(|w| w.key == key).unwrap();
            let [x, y, _, heading] = w.door();
            assert!((x - threshold[0] - 0.875).abs() < 0.02);
            assert!((y - threshold[1] - 0.485).abs() < 0.02);
            assert_eq!(heading, 299.0);
            assert_eq!(w.approach(threshold).1, Some(heading));
            assert!(w.approach(rear).1.is_none());
        }
    }

    #[test]
    fn upstairs_entry_needs_the_balcony_and_does_not_overlap_the_exit() {
        let w = WAYS.iter().find(|w| w.key == CUBA_UPSTAIRS).unwrap();
        let [x, y, z, heading] = w.door();
        assert_eq!(w.approach([x, y, z + 0.5]).1, Some(heading));
        assert_eq!(w.approach([x, y, z - 2.5]).1, None);
        let [a, b, c, _] = w.inside();
        assert_eq!(w.approach([a, b, c + 0.5]).1, None);
    }

    #[test]
    fn star_point_resumes_inside_and_does_not_treat_the_roof_as_the_front_door() {
        let owned = vec![true; WAYS.len()];
        let w = WAYS.iter().find(|w| w.key == STAR_POINT).unwrap();
        assert_eq!(w.approach([-7434.42, 667.67, 11.70]).1, None);
        for pos in [[-7437.55, 668.68, 3.70], [-7444.58, 670.58, 7.70]] {
            let visit = resumed_visit(pos, &owned, true, 0, |_| (0x38701, 0x38701, true));
            assert!(matches!(visit, Some(Where::Inside { i, .. }) if WAYS[i].key == STAR_POINT));
        }
    }

    #[test]
    fn restored_owners_leave_through_their_own_exterior() {
        // NewHomes 080957: both Vice Seven properties are owned.
        let mut owned = vec![true; WAYS.len()];
        for (key, pos, shell, door) in [
            (STAR_POINT, [-7437.55, 668.68, 3.70], 0x38701, [-7434.42, 667.67, 3.17, 252.0]),
            (CUBA_UPSTAIRS, [-1140.62, 207.50, 6.53], 0x99a01, [-1137.22, 207.24, 5.91, 280.0]),
            (VICE_SEVEN_CONDO, [1359.84, 1382.26, 12.33], 0x9ea01, [-1050.49, -1049.05, 2.06, 340.0]),
            (SKY_LOFT, [-1025.33, -1012.86, 36.53], 0x53f01, [-1068.10, -1015.84, 2.70, 70.0]),
            (EAST_GRACE, [-1419.24, 2991.40, 14.89], 0x60901, [-1419.24, 2987.90, 14.35, 180.0]),
            (MOTOR_LODGE, [-5357.33, 3463.84, 66.85], 0x18101, [-5352.94, 3467.22, 66.30, 299.0]),
        ] {
            let i = WAYS.iter().position(|w| w.key == key).unwrap();
            let visit = resumed_visit(pos, &owned, true, 1234, |at| {
                assert_eq!(at, WAYS[i].inside());
                (shell, shell, true)
            });
            let Some(Where::Inside { i: which, interior, from, since }) = visit else { panic!("missing visit for {key:x}") };
            assert_eq!((which, interior, from, since), (i, shell, door, 1234));
            assert!(flat(pos, WAYS[which].inside()) < NEAR);
            assert!(resumed_visit(pos, &owned, false, 0, |_| unreachable!()).is_none());
            assert!(resumed_visit([door[0], door[1], door[2]], &owned, true, 0, |_| unreachable!()).is_none());
            owned[i] = false;
            assert!(resumed_visit(pos, &owned, true, 0, |_| unreachable!()).is_none());
            owned[i] = true;
        }
    }

    #[test]
    fn loft_needs_the_matching_ready_shell_on_the_right_floor() {
        let owned: Vec<_> = WAYS.iter().map(|w| w.key == SKY_LOFT).collect();
        let bed = [-1021.60, -1006.44, 36.53];
        for probe in [(0, 0, true), (0x53f01, 0, true), (0x53f01, 0x9ea01, true), (0x53f01, 0x53f01, false)] {
            assert!(resumed_visit(bed, &owned, true, 0, |_| probe).is_none());
        }
        assert!(resumed_visit(bed, &owned, true, 0, |_| (0x53f01, 0x53f01, true)).is_some());
        for pos in [[-1021.60, -1006.44, 2.75], [-1068.10, -1015.84, 36.53], [1361.3, 1382.95, 12.3], [f32::NAN; 3]] {
            assert!(resumed_visit(pos, &owned, true, 0, |_| unreachable!()).is_none());
        }
    }
}

#[cfg(test)]
mod watson_tests {
    use super::*;

    #[test]
    fn only_a_loaded_watson_owner_gets_all_three_entrances() {
        let i = WAYS.iter().position(|w| w.key == WATSON).unwrap();
        assert!(!is_deed(WATSON) && needs_ready_room(WATSON));
        assert_eq!(WAYS[i].door(), [-4590.25, -2926.61, 5.73, 60.0]);
        let mut owned = vec![true; WAYS.len()];
        for (pos, heading) in [
            ([-4551.90, -2961.90, 3.20], 225.0), // gate
            ([-4592.70, -2925.13, 2.40], 60.0),  // yard
            ([-4590.25, -2926.61, 2.50], 60.0),  // below the blip
            ([-4590.25, -2926.61, 6.26], 60.0),  // veranda
        ] {
            owned[i] = false;
            assert!(!approaches(pos, &owned, true).any(|(_, _, h)| h.is_some()));
            owned[i] = true;
            assert!(!approaches(pos, &owned, false).any(|(_, _, h)| h.is_some()));
            let mut doors = approaches(pos, &owned, true).filter(|(_, _, h)| h.is_some());
            let (which, distance, h) = doors.next().unwrap();
            assert_eq!((which, h), (i, Some(heading)));
            assert!(distance < 4.0 && doors.next().is_none());
        }
        for pos in [
            [-4554.00, -2975.12, 3.75], // street
            [-4551.90, -2961.90, 9.20], // above gate
            [-4580.72, -2932.11, 6.26], // inside
            [-4590.25, -2926.61, 10.0], // roof
            [f32::NAN; 3],
        ] {
            assert!(WAYS[i].approach(pos).1.is_none());
        }
    }
}

#[cfg(test)]
mod penthouse_tests {
    use super::*;

    #[test]
    fn only_a_loaded_matching_owner_can_reenter_from_the_pool() {
        let i = WAYS.iter().position(|w| w.key == PENTHOUSE).unwrap();
        let at = [-4.71, -912.51, 184.05];
        let mut owned = vec![true; WAYS.len()];
        owned[i] = false;
        assert_eq!(nearby_owner(at, &owned, true), None);
        owned[i] = true;
        assert_eq!(nearby_owner(at, &owned, false), None);
        assert_eq!(nearby_owner(at, &owned, true), Some(i));
        assert_eq!(WAYS[i].door(), [-28.60, -939.30, 10.20, 0.0]);
        assert!(!doors::terrace(WAYS[i].interior));
        assert_eq!(nearby_owner([-28.60, -939.30, 10.20], &owned, true), None);
    }
}

#[cfg(test)]
mod belville_tests {
    use super::*;

    #[test]
    fn belville_footprint_includes_the_hall_and_garage_but_not_the_driveway_or_roof() {
        assert!(within_belville([-1437.00, 2998.15, 15.2]));
        assert!(within_belville([-1436.95, 2989.72, 15.2]));
        assert!(!within_belville([-1435.24, 2987.05, 15.2]));
        assert!(!within_belville([-1436.95, 2989.72, 18.2]));
    }

    #[test]
    fn only_an_explicit_saved_deed_confers_ownership() {
        assert_eq!(read_deeds(&[]), 0);
        assert_eq!(read_deeds(&["f 504d4801 1".into(), "h 398a64a7".into(), "h 504d4801 invalid".into(), "h 504d48ff".into()]), 0);
        assert_eq!(read_deeds(&["h 504d4801".into(), "h 504d4801".into()]), 1);
        assert!(DEED_KEYS.len() + ISLAND_DEEDS.len() <= u32::BITS as usize);
        assert!(!needs_ready_room(crate::shopisland::KEY));
        for bits in (0..(1u32 << DEED_KEYS.len())).flat_map(|b| [b, b | (1 << 31)]) {
            let lines = deed_lines(bits);
            assert_eq!(lines.len(), bits.count_ones() as usize);
            assert_eq!(read_deeds(&lines), bits);
        }
    }

    #[test]
    fn island_upgrades_round_trip_independently_with_the_land() {
        assert_eq!(deed_lines(1 << 31), ["h 504d4901"]);
        assert_eq!(deed_lines(0xfc00_0000), [
            "h 504d4901", "h 504d4903", "h 504d4904", "h 504d4905", "h 504d4907", "h 504d4908",
        ]);
        for mask in 0..32 {
            let bits = 1 | (mask << 26);
            let mut records = deed_lines(bits);
            records.push("h 504d4906".into()); // The stock sale is never a deed.
            assert_eq!(read_deeds(&records), 1);
            records.push("h 504d4901".into());
            records.extend(records.clone());
            let with_land = bits | (1 << 31);
            assert_eq!(read_deeds(&records), with_land);
            assert_eq!(read_deeds(&deed_lines(with_land)), with_land);
            assert_eq!(deed_lines(with_land).len(), with_land.count_ones() as usize);
        }
    }

    #[test]
    fn new_deeds_use_independent_doors_and_furnished_rooms() {
        for (i, key, price) in [(29, EAST_GRACE, 395_000), (30, MOTOR_LODGE, 35_000), (31, SKY_LOFT, 1_800_000),
            (32, STAR_POINT, 1_650_000), (33, CUBA_UPSTAIRS, 65_000)] {
            let home = &WAYS[i];
            assert_eq!(home.key, key);
            assert!(is_deed(key) && is_home(home));
            assert_eq!(crate::shop::home_price(key), Some(price));
            assert!(!crate::shop::HOUSES.contains(&key) && !crate::shop::HOMES.contains(&key));
            for other in WAYS.iter().filter(|w| is_home(w) && w.key != key) {
                let d = home.door();
                assert!(flat([d[0], d[1], d[2]], other.door()) > NEAR * 2.0);
                assert_ne!(home.inside(), other.inside());
            }
        }
    }

    #[test]
    fn belville_is_one_priced_home_outside_the_native_inventory() {
        let way = &WAYS[28];
        assert_eq!(way.key, BELVILLE);
        assert_eq!(way.name, "RASPUTIN's vacation home");
        assert!(is_home(way));
        assert_eq!(WAYS.iter().filter(|w| w.key == BELVILLE).count(), 1);
        assert!(!crate::shop::HOUSES.contains(&BELVILLE));
        assert!(!crate::shop::HOMES.contains(&BELVILLE));
        assert_eq!(crate::shop::home_price(BELVILLE), Some(475_000));
    }
}
