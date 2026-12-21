//! Reversible island scenery. Do not move terrain, pickups, scripted entities,
//! the camera or the player's attachments. Model IDs are from the island
//! survey. A circular hide on the entire island would reach the northern cay.
use super::{CREATE_MODEL_HIDE, REMOVE_MODEL_HIDE, call, dist, place};
use crate::shopisland;

const ZONES: [([f32; 3], f32); 3] = [
    ([-7587.0, -5607.0, 2.0], 112.0),
    ([-7710.0, -5628.0, 2.0], 88.0),
    ([-7474.0, -5640.0, 2.0], 79.0),
];

// Scenery from the type-4 pool only. Include the shoreline models that
// stream in when walking to the far tips. Keep the local static clusters
// even when the name table has no display name for the model.
const MODELS: &[u64] = &[
    0x254de5ef0cd2f8bb, // veg_bush_mangrove_lrg_01
    0x016044b3cf7196d5, // veg_bush_mangrove_lrg_02
    0x9dd9566ce51ef5e1, // veg_bush_mangrove_med_dead_01
    0xe6a46e72c5636a3c, // veg_bush_mangrove_sml_01
    0xa2d37677c80fdcfe, // veg_grass_sea_oat_lrg_02
    0x7920e48062319d74, // veg_grass_sea_oat_lrg_02_pm
    0x9718d10680b9c6b1, // veg_tree_black_mangrove_lrg_if_01
    0x1a7509c86ced077e, // veg_tree_black_mangrove_lrg_if_02
    0x3cb5247ecb0777e8, // veg_tree_black_mangrove_med_01
    0x334fd4253bb7d03a, // veg_tree_black_mangrove_med_02
    0x07332b1c8c4c02c4, // veg_tree_black_mangrove_med_if_01
    0xe7b29bd72f7b3064, // veg_tree_black_mangrove_sap_01
    0xcb6508d558ba3341, // veg_tree_button_mangrove_lrg_01
    0x3c50ffee431d43ce, // veg_tree_button_mangrove_med_01
    0x1cba3bce69d69128, // veg_tree_maple_sap_02
    0x5a07bb0d4d4afe2f, // veg_tree_maple_sap_04
    0x0acf555130da916e, // veg_tree_red_mangrove_sap_01
    0x0a142c919c83a9c6, // veg_tree_red_mangrove_sml_01
    0x6c673c6baaf47324, // veg_tree_seagrape_sml_01
    0xc5d4afdb7a8c21f8, // veg_tree_red_mangrove_sml_02
    0xa9a9e45429da0427, // veg_tree_red_mangrove_med_01
    0xf28d605ee6811f69, // veg_tree_red_mangrove_lrg_if_01
    0xba6f19591f242897, // veg_tree_red_mangrove_lrg_01
    0x07391cd28d06e070, // veg_bush_sea_lavander_med_01
    0xb3d43a06b1dcba85,
    0x404122fbc09e1074,
    0x5fd8dad6360f796a,
    0x81e4e2863f7b6039,
    0xaf1c201e163ae2f0,
    0x441b27d5568ac28c,
    0x2b66367e8f9e8832,
];

#[path = "shopislandport.rs"]
mod port;
#[path = "shopislandvilla.rs"]
mod villa;
pub(crate) use port::{DOCK, PAD, PIER_END, on_dock};

const VILLA: [f32; 3] = [-7632.7, -5602.2, 3.45];
const UPGRADES: [u32; 3] = [shopisland::MANSION, shopisland::HELIPAD, shopisland::DOCK];
const CENTRES: [[f32; 3]; 3] = [VILLA, PAD, DOCK];

pub(super) fn installation(key: u32) -> bool {
    UPGRADES.contains(&key) || key == shopisland::GYM || key == super::islandcouriers::SAFE_SITE || key == super::islandpiles::SITE
}

fn pieces(index: usize, interior: bool) -> Vec<super::Extra> {
    let list = match index {
        0 => villa::layout(interior),
        1 => port::pad(),
        2 => port::dock(),
        _ => return Vec::new(),
    };
    // From the hall the pier's cleats and far pad lamps are out of
    // view. Keep the rig, stairs and every walking/landing surface.
    list.into_iter()
        .filter(|(name, _, _)| {
            !interior || !matches!(*name, "prop_am_dock_mooring_01a" | "prop_am_light_helipad_01a")
        })
        .map(|(name, mut at, heading)| {
            if index == 0 {
                for i in 0..3 {
                    at[i] += VILLA[i];
                }
            }
            super::Extra {
                model: super::mm3(name),
                at,
                heading,
                nosnap: true,
                tilt: 0.0,
            }
        })
        .collect()
}

fn selection(owned: bool, mut has: impl FnMut(u32) -> bool) -> [bool; 3] {
    UPGRADES.map(|key| owned && has(key))
}

impl Clearing {
    // The regular site manager retains each requested prop until the player
    // leaves. It owns all creation limits, handle validation and cleanup.
    fn sync_upgrades(&mut self, now: u64, owned: bool, pos: [f32; 3]) {
        if now < self.next_check && owned {
            return;
        }
        self.next_check = now + 500;
        let want = selection(owned, shopisland::has);
        // Hysteresis keeps trim from streaming in and out on the threshold.
        let margin = if self.interior { 0.8 } else { 0. };
        let interior = want == [true; 3]
            && (pos[0] - VILLA[0]).abs() < 8.5 + margin
            && (pos[1] - VILLA[1]).abs() < 7.0 + margin
            && (pos[2] - VILLA[2] - 1.).abs() < 1.2;
        for (i, key) in UPGRADES.into_iter().enumerate() {
            if want[i] != self.enabled[i] || self.interior != interior {
                let list = if want[i] { pieces(i, interior) } else { Vec::new() };
                self.expected[i] = list.len();
                self.counts[i] = 0;
                super::set_site_extras(key, list);
                super::set_site(key, CENTRES[i], if want[i] { 275.0 } else { 0.0 });
                tracing::info!(
                    "island upgrade {key:08x}: {} pieces requested",
                    self.expected[i]
                );
            }
            if want[i] {
                let n = super::site_made(key);
                if self.counts[i] != n {
                    tracing::info!(
                        "island upgrade {key:08x}: {n}/{} pieces present",
                        self.expected[i]
                    );
                    self.counts[i] = n;
                }
            }
        }
        self.interior = interior;
        self.enabled = want;
    }
}

const COUNT: usize = MODELS.len() * ZONES.len();

#[derive(Default)]
pub(super) struct Clearing {
    applied: usize,
    enabled: [bool; 3],
    pub(super) interior: bool,
    expected: [usize; 3],
    counts: [usize; 3],
    next_check: u64,
    pub(super) trial: bool,
}

impl Clearing {
    // Run on the room maker thread. The test path is controlled exclusively by
    // the isolated stretch script. Normal gameplay requires an active deed.
    pub(super) unsafe fn tick(&mut self, image: usize, pos: [f32; 3], now: u64) {
        let listed = shopisland::listed();
        if !listed && !self.trial && self.applied == 0 && !self.enabled.contains(&true) {
            return;
        }
        let deed = listed && crate::modsave::ready() && crate::shopentry::owned(shopisland::KEY);
        let owned = self.trial || deed;
        // The pilot checks the platform before descending. A route that
        // climbed over an obstacle can still be above the 420 m sphere.
        let mut approach = pos;
        if deed && super::air::active() && shopisland::has(shopisland::HELIPAD) {
            approach[2] = ZONES[0].0[2];
        }
        let close = dist(approach, ZONES[0].0) < if self.applied == 0 { 420.0 } else { 500.0 };
        let target = if owned && close { COUNT } else { 0 };
        if deed || self.enabled.contains(&true) {
            self.sync_upgrades(now, deed && close && self.applied == COUNT, pos);
        }
        if self.applied == target {
            return;
        }
        // Bound work per frame, including reversal mid-stream. Match each
        // removal to the exact center, radius and key used to set that hide.
        for _ in 0..6 {
            let add = self.applied < target;
            let i = if add { self.applied } else { self.applied - 1 };
            let (center, radius) = ZONES[i % ZONES.len()];
            let model = MODELS[i / ZONES.len()];
            let [a, b] = place(center);
            let r = u64::from(radius.to_bits());
            // SAFETY: fixed surveyed coordinates and map keys, maker thread.
            unsafe {
                if add {
                    call(image + CREATE_MODEL_HIDE, &[a, b, r, model, 1, 0]);
                    self.applied += 1;
                } else {
                    call(image + REMOVE_MODEL_HIDE, &[a, b, r, model, 0]);
                    self.applied -= 1;
                }
            }
            if self.applied == target {
                tracing::info!("island scenery: applied {target} of {COUNT} model hides");
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deed_alone_places_nothing_and_each_addition_stands_alone() {
        assert_eq!(selection(false, |_| true), [false; 3]);
        assert_eq!(selection(true, |_| false), [false; 3]);
        for mask in 0u8..8 {
            let expect = [mask & 1 != 0, mask & 2 != 0, mask & 4 != 0];
            let actual = selection(true, |key| {
                expect[UPGRADES.iter().position(|&k| k == key).unwrap()]
            });
            assert_eq!(actual, expect);
        }
        for (i, center) in CENTRES.into_iter().enumerate() {
            let kit = pieces(i, false);
            assert!(!kit.is_empty());
            for (j, part) in kit.iter().enumerate() {
                assert!(part.nosnap && dist(part.at, center) < 60.0);
                assert!(
                    !kit[..j]
                        .iter()
                        .any(|p| p.model == part.model && p.at == part.at)
                );
            }
        }
    }

    #[test]
    fn full_vault_and_courier_fit_the_room_budget() {
        use super::super::{RESERVE_FOR_GAME, islandgym, islandpiles, islandsecurity, islandvault};
        let buildings = |inside| (0..3).map(|i| pieces(i, inside).len()).sum::<usize>();
        let shared = islandvault::layout().len() + islandsecurity::COUNT + 2; // courier and bag
        let left = 400 - RESERVE_FOR_GAME as usize - shared;
        assert!(buildings(true) + islandpiles::FULL <= left);
        assert!(buildings(false) + islandpiles::OUTSIDE + islandgym::PIECES <= left);
        assert!(installation(shopisland::GYM));
    }

    #[test]
    fn covers_shores_and_excludes_the_adjoining_cay() {
        let inside = |x, y| ZONES.iter().any(|&(p, r)| dist([x, y, 2.0], p) < r);
        for [x, y] in [
            [-7782.0, -5605.0],
            [-7772.0, -5646.0],
            [-7673.0, -5565.0],
            [-7614.0, -5527.0],
            [-7521.0, -5533.0],
            [-7420.0, -5659.0],
            [-7486.0, -5674.0],
            [-7654.0, -5670.0],
            [shopisland::SITE[0], shopisland::SITE[1]],
            [shopisland::LANDING[0], shopisland::LANDING[1]],
        ] {
            assert!(inside(x, y));
        }
        assert!(!inside(-7716.0, -5502.0));
        for (i, key) in MODELS.iter().enumerate() {
            assert!(!MODELS[..i].contains(key));
        }
        for key in [
            0xb072bc680cd105c7,
            0xf6cdfa62d56fe9cb,
            0xc6fa8aa85abc6724,
            0xe6fa369264867aa8,
        ] {
            assert!(!MODELS.contains(&key));
        }
    }
}
