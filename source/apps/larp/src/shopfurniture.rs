//! Placement is an edit to a room's requested furniture, never to its shell.
//! A preview borrows the real prop. Only confirmation writes a save record.
use super::{Extra, Prop, PropState, Room, Rooms, furnitureplan as plan, mm3};
use crate::modaddr::Addr;
use crate::{
    modsave, shopentry, shopisland as island,
    shoplayout::{self as layout, Placement},
    shopmoney,
};
use larp_hle::settings::shop::{self as menu, furniture as input};

type Point = [f32; 3];
type Handle = [u64; 2];
type Wanted = (u32, Extra, u8);
const CAMERA: Addr = Addr(0x3cd_1fc0);
const COLLISION: Addr = Addr(0x3c1_34d0);
// Legacy saves use 0x01CCKK (copy CC, product KK). Preserve every old ID.
// New purchases starting at product 255 use 0x02KKKKCC so a second sofa
// can never become product 256 on reload.
const PURCHASE: u32 = 0x1_0000;
const EXTENDED: u32 = 0x0200_0000;
const COPIES: u32 = 256;
const HOUSE_SLOTS: usize = 48;
const DEPARTMENTS: &[(u16, &str)] = &[
    (0, "Seating"),
    (3, "Tables"),
    (7, "Lighting & TV"),
    (10, "Plants"),
    (12, "Bedroom"),
    (16, "Rugs"),
    (18, "Outdoor"),
    (20, "Chairs"),
    (28, "Lounge"),
    (36, "Dining"),
    (44, "Study"),
    (52, "Storage"),
    (60, "Beds & dressers"),
    (68, "Kitchen"),
    (76, "Utility"),
    (84, "Music & games"),
    (92, "Garden"),
    (100, "Decor"),
    (108, "Club room"),
    (115, "Relax"),
    (123, "Statement lights"),
    (130, "Patio"),
    (138, "Entry hall"),
    (146, "Studio"),
    (154, "Music room"),
    (162, "Rec room"),
    (170, "Pet corner"),
    (174, "Breakfast bar"),
    (182, "Laundry room"),
    (189, "Workshop"),
    (197, "Club room 2"),
    (198, "Statement lights 2"),
    (199, "Pet corner 2"),
    (202, "Laundry room 2"),
    (203, "Courtyard"),
    (211, "Dining room"),
    (219, "Guest room"),
    (227, "Home office"),
    (235, "Living room"),
    (242, "Gallery"),
    (250, "Pet corner 3"),
    (251, "Lawn art"),
    (254, "Bathroom"),
    (259, "Home bar"),
    (263, "Creative space"),
    (269, "Gym decor"),
    (274, "Den seating"),
    (280, "Tidy up"),
    (286, "Poolside"),
    (292, "Houseplants"),
    (297, "Rugs and mats"),
    (301, "Hotel suite"),
    (307, "Garden dining"),
    (310, "Sculpture garden"),
    (313, "Reading nook"),
    (318, "Dressing room"),
    (323, "Home diner"),
    (328, "Pantry"),
    (333, "Mudroom"),
    (338, "Winter garden"),
    (344, "Artist loft"),
    (348, "Jazz lounge"),
    (354, "Collector suite"),
    (357, "Back office"),
    (362, "Boathouse"),
    (368, "Motor lounge"),
    (373, "Home salon"),
    (379, "Playroom"),
    (384, "Hotel getaway"),
    (389, "Island terrace"),
    (394, "Potting corner"),
    (400, "Collectibles"),
    (402, "Brunch club"),
    (408, "Movie night"),
    (414, "Craft room"),
    (418, "Speakeasy"),
    (423, "Panda HQ"),
    (429, "Radio booth"),
    (434, "Game day"),
    (440, "Coastal den"),
    (445, "Display shelves"),
    (447, "Sunday morning"),
    (452, "Spa day"),
    (456, "Tea room"),
    (461, "Jewel box"),
    (466, "Sunday morning 2"),
    (467, "Tea room 2"),
    (468, "Listening room"),
    (473, "Conservatory"),
    (479, "Woodshop"),
    (485, "Fortune parlor"),
    (491, "Starter flat"),
    (496, "Service bay"),
    (502, "Test kitchen"),
    (508, "Bowling night"),
    (511, "Collector den"),
    (517, "Accent lighting"),
    (521, "Utility room"),
    (527, "Window garden"),
    (532, "Photo studio"),
    (538, "Game night"),
    (544, "Record shop"),
    (549, "Bake sale"),
    (555, "Book club"),
    (561, "Tasting room"),
    (566, "Animal room"),
    (571, "Departures"),
    (577, "Record shop 2"),
    (578, "Tasting room 2"),
    (579, "Penny arcade"),
    (585, "PandaMed suite"),
    (591, "Late shift"),
    (597, "Sunroom"),
    (603, "Bedside basics"),
    (609, "Study corner"),
    (615, "Kitchenette"),
    (620, "Table for two"),
    (626, "Home theater"),
    (632, "Meal prep"),
    (638, "Closet storage"),
    (643, "Jam session"),
    (647, "Backstage"),
    (650, "Fan lounge"),
    (656, "Guest bath"),
];

fn department(kind: u16) -> usize {
    DEPARTMENTS.partition_point(|&(first, _)| first <= kind) - 1
}

fn purchase_id(kind: u16, copy: u32) -> u32 {
    debug_assert!(copy < COPIES);
    if kind < 255 {
        PURCHASE | (copy << 8) | u32::from(kind)
    } else {
        EXTENDED | (u32::from(kind) << 8) | copy
    }
}

fn purchase_parts(id: u32) -> Option<(u16, u32)> {
    if id >> 16 == PURCHASE >> 16 && id & 0xff != 0xff {
        Some(((id & 0xff) as u16, (id >> 8) & 0xff))
    } else if id & 0xff00_0000 == EXTENDED {
        let kind = (id >> 8) as u16;
        (kind >= 255).then_some((kind, id & 0xff))
    } else {
        None
    }
}

fn known_purchase(id: u32) -> Option<(u16, u32)> {
    purchase_parts(id).filter(|&(kind, _)| (kind as usize) < plan::CATALOG.len())
}
const VILLA: u32 = 0x200;
const GYM: u32 = 0x300;
const GYM_NAMES: [&str; 4] = [
    "35 lb kettlebell",
    "53 lb kettlebell",
    "Treadmill",
    "Weight bench",
];
const GYM_CENTER: Point = [-7653.2, -5608.85, 3.2];
const STORED: Placement = Placement {
    at: [0.; 3],
    heading: 0.,
    stored: true,
};

fn add(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] + b[i])
}
fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}
fn flat(a: Point, b: Point) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
fn rotate([x, y, z]: Point, angle: f32) -> Point {
    let (s, c) = angle.sin_cos();
    [c * x - s * y, s * x + c * y, z]
}
fn regular(home: u32) -> bool {
    shopentry::WAYS
        .iter()
        .any(|w| w.key == home && shopentry::is_home(w))
}
fn portable(model: u64) -> Option<u16> {
    // Independent pieces only. Supported objects and interactive fixtures
    // belong to the room or upgrade that actually supplied them.
    plan::kind_of(model).filter(|&k| matches!(k, 0..=5 | 8 | 10 | 11 | 16..=18))
}

// These decorative variants have no separate Pandakea listing. Use a
// comparable footprint for clearance, keeping their original models.
fn variant(model: u64) -> Option<(u16, &'static str)> {
    static MODELS: std::sync::LazyLock<[(u64, u16, &str); 7]> = std::sync::LazyLock::new(|| [
        (mm3("mint_rug_01a"), 16, "Area rug"),
        (mm3("mint_rug_10a"), 16, "Area rug"),
        (mm3("veg_pot_flwr_arrng_med_01"), 11, "Flowers"),
        (mm3("veg_pot_floral_lrg_02"), 10, "Large flowers"),
        (mm3("veg_pot_bougainvillea_sml_01"), 11, "Bougainvillea"),
        (mm3("veg_tree_palm_date_sml_03"), 10, "Palm"),
        (mm3("prop_am_gym_vending_machine_01a"), 14, "Snack machine"),
    ]);
    MODELS.iter().find(|m| m.0 == model).map(|&(_, k, name)| (k, name))
}

fn upgrade_kind(model: u64) -> Option<u16> {
    portable(model)
        .or_else(|| plan::kind_of(model).filter(|&k| matches!(k, 9 | 13 | 14 | 68)))
        .or_else(|| variant(model).map(|v| v.0))
}

// A side table registered by the pet pack is a macaw perch. Only take
// room-table side tables, never loose copies from the upgrade channel.
fn base_root(model: u64) -> Option<u16> {
    portable(model)
        .or_else(|| plan::kind_of(model).filter(|&k| matches!(k, 6 | 13 | 15 | 20 | 100)))
        .or_else(|| variant(model).map(|v| v.0))
}

fn tabletop(model: u64) -> Option<u16> {
    static ITEMS: std::sync::LazyLock<[(u64, u16); 8]> = std::sync::LazyLock::new(|| [
        (mm3("prop_am_orn_bowl_01a"), 3),
        (mm3("prop_am_books_01a"), 3),
        (mm3("prop_am_book_art_stack_01a"), 3),
        (mm3("prop_am_light_table_01a"), 6),
        (mm3("prop_am_light_table_02a"), 15),
        (mm3("prop_am_light_globe_lamp_01b"), 15),
        (mm3("prop_am_radio_alarm_01b"), 15),
        (mm3("mint_frame_photo_04h"), 15),
    ]);
    ITEMS.iter().find(|i| i.0 == model).map(|i| i.1)
}

// Keep each accessory with exactly one support, even with several
// identical bedside units or repeated coffee tables in a room.
fn support(r: &Room, model: u64, at: Point) -> Option<usize> {
    let kind = tabletop(model)?;
    r.props.iter().enumerate().filter_map(|(i, &(base, p, _, _))| {
        let d = flat(at, p);
        (d < 0.55 && (0.20..=0.90).contains(&(at[2] - p[2]))
            && base_root(base).is_some_and(|k| k == kind
                || (k == 15 && model == mm3("prop_am_book_art_stack_01a"))))
            .then_some((i, d))
    }).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i)
}

pub(super) fn base_kind(r: &Room, model: u64, at: Point) -> Option<u16> {
    if !r.home.is_some_and(regular) {
        return None;
    }
    base_root(model).or_else(|| base_root(r.props[support(r, model, at)?].0))
}

#[derive(Clone, Debug)]
struct Group {
    site: u32,
    id: u32,
    kind: Option<u16>,
    name: &'static str,
    base: Placement,
    parts: Vec<Extra>,
}
impl Group {
    fn original(&self) -> bool {
        ORIGINALS.iter().any(|o| o.id == self.id && o.home == self.site)
    }
    fn is_gym(&self) -> bool {
        self.kind.is_none()
    }
    fn home_bed(&self) -> bool {
        !self.bought() && self.site != island::MANSION && self.kind == Some(13)
    }
    fn on_floor(&self) -> bool {
        // Placed upgrades with player interactions need the character
        // standing at floor level. Catalog-only furniture is independent.
        self.is_gym() || self.home_bed() || (!self.bought() && matches!(self.kind, Some(14 | 68)))
    }
    fn bought(&self) -> bool {
        self.id >= PURCHASE
    }
    fn new(site: u32, id: u32, kind: Option<u16>, parts: Vec<Extra>) -> Self {
        let first = parts[0];
        let name = match kind {
            None => GYM_NAMES[(id - GYM) as usize],
            Some(k) => variant(first.model).map_or(plan::CATALOG[k as usize].name, |v| v.1),
        };
        Self {
            site,
            id,
            name,
            kind,
            base: Placement {
                at: first.at,
                heading: first.heading,
                stored: false,
            },
            parts,
        }
    }
    fn from_plan(site: u32, id: u32, item: plan::Placement, origin: Point) -> Self {
        let parts = plan::pieces(&[item])
            .into_iter()
            .map(|(name, p, heading)| Extra {
                model: mm3(name),
                at: add(origin, p),
                heading,
                nosnap: true,
                tilt: 0.,
            })
            .collect();
        let mut g = Self::new(site, id, Some(item.kind), parts);
        g.base = Placement {
            at: add(origin, [item.x, item.y, 0.]),
            heading: item.heading,
            stored: false,
        };
        g
    }
    fn catalog(home: u32, kind: u16) -> Self {
        Self::copy(home, kind, 0)
    }
    fn copy(home: u32, kind: u16, copy: u32) -> Self {
        debug_assert!(copy < COPIES);
        let site = if home == island::KEY {
            island::MANSION
        } else {
            home
        };
        Self::from_plan(
            site,
            purchase_id(kind, copy),
            plan::Placement {
                kind,
                x: 0.,
                y: 0.,
                heading: 0.,
            },
            [0.; 3],
        )
    }
    fn copy_number(&self) -> u32 {
        purchase_parts(self.id).expect("purchased group").1
    }
    fn label(&self) -> String {
        if self.bought() {
            format!("{} #{}", self.name, 1 + self.copy_number())
        } else {
            self.name.into()
        }
    }
    fn default_pose(&self) -> Placement {
        if self.bought() { STORED } else { self.base }
    }
    fn base_clear_of_player(&self, pos: Point) -> bool {
        if self.is_gym() {
            flat(self.base.at, pos) > 1.35
        } else {
            !plan::blocks_player(self.shape(self.base), pos)
        }
    }
    fn shape(&self, p: Placement) -> plan::Placement {
        let [x, y, _] = sub(p.at, plan::ORIGIN);
        plan::Placement {
            kind: self.kind.unwrap_or_default(),
            x,
            y,
            heading: p.heading,
        }
    }
    fn part(&self, index: usize, p: Placement) -> Extra {
        let e = self.parts[index];
        let angle = p.heading - self.base.heading;
        Extra {
            at: add(p.at, rotate(sub(e.at, self.base.at), angle.to_radians())),
            nosnap: e.nosnap
                || (!self.is_gym() && !self.bought() && p.at[2] > self.base.at[2] + 0.01),
            heading: e.heading + angle,
            ..e
        }
    }
}
fn fixture_id(e: Extra) -> u32 {
    // A model can appear twice, and adding an upgrade changes list order.
    let mut h = (e.model as u32) ^ ((e.model >> 32) as u32);
    for v in e.at {
        h = (h ^ v.to_bits()).wrapping_mul(16777619);
    }
    0x8000 | (h & 0x7fff)
}

// The room renderer and the interaction prompts must resolve the same
// confirmed position. Stored pieces have no prompt, even at the old spot.
fn room_pose(base: Placement, saved: Placement, bounds: Option<(Point, f32)>, bought: bool) -> Placement {
    if bounds.is_none_or(|(at, r)| flat(at, saved.at) > r || (at[2] - saved.at[2]).abs() > 9.)
        || (!bought && super::dist(base.at, saved.at) > 12.)
    {
        base
    } else {
        saved
    }
}

fn interaction_pose(e: Extra, saved: Option<Placement>, bounds: Option<(Point, f32)>) -> Option<(Point, f32)> {
    let base = Placement { at: e.at, heading: e.heading, stored: false };
    let saved = saved.unwrap_or(base);
    if saved.stored { return None; }
    let p = room_pose(base, saved, bounds, false);
    Some((p.at, p.heading))
}

pub(super) fn fixture_pose(home: u32, e: Extra) -> Option<(Point, f32)> {
    let bounds = super::table().iter().find(|r| r.home == Some(home)).map(|r| (r.at, r.radius));
    interaction_pose(e, layout::get(home, fixture_id(e)), bounds)
}

// Fixed map decor has no spawned parts. Each entry targets one measured
// pivot. Never derive a hide from a purchased item's model or a save pose.
struct Original {
    home: u32,
    id: u32,
    label: &'static str,
    model: &'static str,
    at: Point,
    heading: f32,
    radius: f32,
}

// Belville surveys 161651 and 171316. These identical rugs have different
// local axes and independent save IDs. Neither owns a spawned copy.
const ORIGINALS: &[Original] = &[
    Original {
        home: shopentry::BELVILLE,
        id: 0x0400,
        label: "Hall runner (original)",
        model: "mint_rug_runner_01a",
        at: [-1436.99, 2998.15, 14.24],
        heading: 180.,
        radius: 0.50,
    },
    Original {
        home: shopentry::BELVILLE,
        id: 0x0401,
        label: "Lounge runner (original)",
        model: "mint_rug_runner_01a",
        at: [-1449.36, 2994.01, 14.24],
        heading: 90.,
        radius: 0.50,
    },
    // Belville garage. Three rays in 055424 hit the cabinet at 16.50 m,
    // the floor at 14.24 m while hidden, then the cabinet again.
    Original {
        home: shopentry::BELVILLE,
        id: 0x0402,
        label: "Garage cabinet (original)",
        model: "mint_oldcabinet_wood_01a",
        at: [-1432.75, 2996.17, 14.25],
        heading: 0.,
        radius: 0.50,
    },
];

impl Original {
    fn group(&self) -> Option<Group> {
        Some(Group {
            site: self.home,
            id: self.id,
            kind: Some(plan::kind_of(mm3(self.model))?),
            name: self.label,
            base: Placement { at: self.at, heading: self.heading, stored: false },
            parts: Vec::new(),
        })
    }
}

// The engine keeps a hide until its exact inverse is called. A new save
// can own the same house, so the generation is part of the active state.
#[derive(Default)]
struct Hidden([Option<u64>; ORIGINALS.len()]);

impl Hidden {
    fn update(&mut self, scene: &Scene, active: Option<u64>, mut apply: impl FnMut(&Original, bool)) {
        for (last, item) in self.0.iter_mut().zip(ORIGINALS) {
            let next = active.filter(|_| {
                scene.home == item.home
                    && scene.find(item.id).is_some_and(|i| scene.placements[i].stored)
            });
            if *last != next {
                if last.is_some() {
                    apply(item, false);
                }
                if next.is_some() {
                    apply(item, true);
                }
                *last = next;
            }
        }
    }
}

#[derive(Default)]
struct Scene {
    originals: bool,
    home: u32,
    room: Option<usize>,
    bounds: Option<(Point, f32)>,
    villa: bool,
    raw: Vec<Wanted>,
    groups: Vec<Group>,
    placements: Vec<Placement>,
    revision: u64,
}
impl Scene {
    fn rebuild(&mut self, r: Option<&Room>) {
        self.groups.clear();
        self.bounds = r.map(|r| (r.at, r.radius));
        if self.villa {
            for (i, &p) in plan::DEFAULTS.iter().enumerate() {
                self.groups.push(Group::from_plan(
                    island::MANSION,
                    VILLA + i as u32,
                    p,
                    plan::ORIGIN,
                ));
            }
        }
        if let Some(r) = r.filter(|r| r.home.is_some_and(regular)) {
            let mut attachments = vec![Vec::new(); r.props.len()];
            for &(model, at, heading, _) in &r.props {
                if let Some(i) = support(r, model, at) {
                    attachments[i].push(Extra { model, at, heading, nosnap: true, tilt: 0. });
                }
            }
            for (i, &(model, at, heading, nosnap)) in r.props.iter().enumerate() {
                if let Some(kind) = base_root(model) {
                    let mut parts = vec![Extra { model, at, heading, nosnap, tilt: 0. }];
                    parts.append(&mut attachments[i]);
                    self.groups.push(Group::new(self.home, 0x1000 + i as u32, Some(kind), parts));
                }
            }
        }
        for &(site, e, _) in &self.raw {
            if let Some(i) = super::GYM_PIECES.iter().position(|s| mm3(s) == e.model) {
                let mut parts = vec![e];
                if i == 3 {
                    parts.extend(
                        self.raw
                            .iter()
                            .filter(|(k, p, _)| {
                                *k == site && is_bar(p.model) && flat(e.at, p.at) < 0.86
                            })
                            .map(|x| x.1),
                    );
                }
                self.groups
                    .push(Group::new(site, GYM + i as u32, None, parts));
            } else if let Some(k) = upgrade_kind(e.model) {
                let mut parts = vec![e];
                if k == 9 {
                    parts.extend(self.raw.iter().filter(|(key, p, _)| {
                        *key == site && p.model == mm3("prop_am_tv_04a") && flat(e.at, p.at) < 0.5
                            && (0.2..1.2).contains(&(p.at[2] - e.at[2]))
                    }).map(|x| x.1));
                }
                self.groups.push(Group::new(site, fixture_id(e), Some(k), parts));
            }
        }
        if self.originals {
            self.groups.extend(ORIGINALS.iter()
                .filter(|item| item.home == self.home)
                .filter_map(Original::group));
        }
        self.restore();
    }
    fn restore(&mut self) {
        self.revision = layout::revision();
        self.groups.retain(|g| !g.bought());
        if self.home != island::KEY || self.villa {
            for id in layout::owned_ids(self.home) {
                if let Some((k, copy)) = known_purchase(id) {
                    self.groups
                        .push(Group::copy(self.home, k, copy));
                }
            }
        }
        let entries = layout::entries(self.home);
        self.placements = self
            .groups
            .iter()
            .map(|g| {
                let fallback = g.default_pose();
                let Some(&(_, p)) = entries.iter().find(|x| x.0 == g.id) else {
                    return fallback;
                };
                if g.original() {
                    return if p.stored { STORED } else { fallback };
                }
                if p.stored {
                    return p;
                }
                if self.home == island::KEY {
                    if g.is_gym() {
                        if !gym_inside(p.at) {
                            return fallback;
                        }
                    } else if !plan::contains(p.at)
                        || !(-0.01..=1.22).contains(&(p.at[2] - plan::ORIGIN[2]))
                    {
                        return fallback;
                    }
                } else {
                    return room_pose(fallback, p, self.bounds, g.bought());
                }
                p
            })
            .collect();
    }
    // Reuse a stored purchase before moving the nearest placed copy.
    // Original fixtures stay under My furniture and never count as paid stock.
    fn copies(&self, kind: u16) -> impl Iterator<Item = usize> + '_ {
        self.groups
            .iter()
            .enumerate()
            .filter_map(move |(i, g)| (g.bought() && g.kind == Some(kind)).then_some(i))
    }
    fn reuse(&self, kind: u16, pos: Point) -> Option<usize> {
        self.copies(kind).min_by_key(|&i| {
            let p = self.placements[i];
            (!p.stored, (super::dist(pos, p.at) * 100.) as u32)
        })
    }
    fn fresh(&self, kind: u16) -> Option<Group> {
        let mut used = [false; COPIES as usize];
        for i in self.copies(kind) {
            used[self.groups[i].copy_number() as usize] = true;
        }
        let copy = used.iter().position(|taken| !taken)?;
        Some(Group::copy(self.home, kind, copy as u32))
    }
    fn product(&self, kind: u16, extra: bool, pos: Point) -> Option<Group> {
        plan::CATALOG.get(kind as usize)?;
        if !extra && let Some(i) = self.reuse(kind, pos) {
            return Some(self.groups[i].clone());
        }
        self.fresh(kind)
    }

    // Build Pandakea from the same items and paid copies the editor uses.
    // A distant villa or a home being streamed must not supply a destination.
    fn store(&self, home: Option<u32>) -> input::Store {
        let mut items: Vec<_> = plan::CATALOG
            .iter()
            .enumerate()
            .map(|(index, item)| {
                let kind = index as u16;
                input::Product {
                    kind,
                    name: item.name,
                    department: DEPARTMENTS[department(kind)].1,
                    price: plan::price(kind),
                    slots: item.slots(),
                    bought: 0,
                    stored: 0,
                }
            })
            .collect();
        let mut free = 0;
        if let Some(key) = home {
            let site = if key == island::KEY {
                island::MANSION
            } else {
                key
            };
            free = capacity(site).saturating_sub(occupied(self, site, None));
            for (group, p) in self.groups.iter().zip(&self.placements) {
                if group.site == site
                    && group.bought()
                    && let Some(kind) = group.kind
                {
                    let row = &mut items[kind as usize];
                    row.bought += 1;
                    row.stored += usize::from(p.stored);
                }
            }
        }
        input::Store { home, free, items }
    }

    fn find(&self, id: u32) -> Option<usize> {
        self.groups.iter().position(|g| g.id == id)
    }
    // The island keeps both sites loaded, but only the room that the
    // player can see should participate in selection and storage.
    fn local(&self, i: usize, pos: Point) -> bool {
        let in_gym = !(self.villa && plan::contains(pos)) && flat(pos, GYM_CENTER) < 6.8;
        self.home != island::KEY || self.groups[i].is_gym() == in_gym
    }
    fn indices(&self, pos: Point) -> impl Iterator<Item = usize> + '_ {
        (0..self.groups.len()).filter(move |&i| self.local(i, pos))
    }
    fn nearest(&self, pos: Point) -> Option<usize> {
        self.indices(pos)
            .map(|i| (i, &self.placements[i]))
            .min_by_key(|(_, p)| {
                if p.stored {
                    u32::MAX
                } else {
                    (super::dist(pos, p.at) * 100.) as u32
                }
            })
            .map(|(i, _)| i)
    }
    fn here(&self, player: Point, inside: Option<u32>) -> bool {
        if self.home == island::KEY {
            (self.villa && plan::contains(player) && island::has(island::MANSION))
                || (island::has(island::GYM)
                    && flat(player, GYM_CENTER) < 6.8
                    && (player[2] - 4.2).abs() < 1.6)
        } else {
            self.home != 0 && inside == Some(self.home) && shopentry::owned(self.home)
        }
    }
}
fn gym_inside([x, y, z]: Point) -> bool {
    (-7657.4..=-7650.15).contains(&x)
        && (-5611.8..=-5606.1).contains(&y)
        && (2.6..=3.85).contains(&z)
}
fn is_bar(model: u64) -> bool {
    model == mm3("prop_am_barbell_benchpress_castiron_01a")
}

// The preview can move every frame. Ray casts cross the native boundary and
// need only keep up with visual feedback. Never reuse a preview to authorize
// a placement, even on the same frame or at the same position.
#[derive(Clone, Default)]
struct Sample<K, V>(Option<(u64, K, V)>);

impl<K: PartialEq, V: Copy> Sample<K, V> {
    fn get(
        &mut self,
        now: u64,
        key: K,
        confirm: bool,
        moving_ms: u64,
        read: impl FnOnce() -> V,
    ) -> V {
        if !confirm && let Some((at, previous, result)) = &self.0 {
            let ttl = if *previous == key { 400 } else { moving_ms };
            if now.saturating_sub(*at) < ttl {
                return *result;
            }
        }
        let result = read();
        self.0 = Some((now, key, result));
        result
    }
}

#[derive(Clone, Default)]
struct Probes {
    floor: Sample<Point, Option<f32>>,
    clearance: Clearance,
}

// A complete pose needs 14 synchronous collision queries. Spread the
// preview over frames. Confirm always takes a fresh, complete sample.
#[derive(Clone, Default)]
struct Clearance {
    next: usize,
    last: Option<(u64, (Point, f32, f32))>,
    pending: usize,
    errors: [Option<&'static str>; 5],
}
impl Clearance {
    fn sample(&mut self, now: u64, key: (Point, f32, f32), accept: bool,
              mut read: impl FnMut(usize) -> Option<&'static str>) -> Option<&'static str> {
        if accept {
            self.errors.fill(None);
            for i in 0..5 {
                self.errors[i] = read(i);
                if self.errors[i].is_some() { break; }
            }
            self.pending = 0;
            self.next = 0;
            self.last = Some((now, key));
        } else {
            if self.last.is_none_or(|(_, previous)| previous != key) {
                self.pending = 5;
            }
            let elapsed = self.last.map_or(u64::MAX, |(t, _)| now.saturating_sub(t));
            if elapsed >= 400 { self.pending = 5; }
            if self.pending > 0 && elapsed >= 22 {
                self.errors[self.next] = read(self.next);
                self.next = (self.next + 1) % 5;
                self.pending -= 1;
                self.last = Some((now, key));
            }
        }
        self.errors.iter().copied().flatten().next()
    }
}

#[derive(Clone)]
struct Draft {
    probes: Probes,
    g: Group,
    pose: Placement,
    cursor: Point,
    angle: f32,
    // Paid pieces remember the player's chosen lift above the actual floor.
    lift: Option<f32>,
    started: u64,
    snap: bool,
    error: Option<&'static str>,
    ready: bool,
}
struct Session {
    home: u32,
    generation: u64,
    last: u64,
    selected: u32,
    catalog: bool,
    kind: u16,
    moving: Option<Draft>,
    reset: Option<bool>,
    message: Option<(String, u64)>,
}
// The lamp only lasts for the current frame. Publish a short-lived copy
// from the room tick so drawing never needs to lock the room manager.
use std::sync::{
    Mutex,
    atomic::{AtomicU32, AtomicU64, Ordering},
};
static LIGHT_UNTIL: AtomicU64 = AtomicU64::new(0);
static LIGHT: Mutex<Option<(Point, [u64; 3])>> = Mutex::new(None);
static LIGHT_FRAME: AtomicU32 = AtomicU32::new(u32::MAX);

fn highlight(scene: &Scene, s: &Session, now: u64, waiting: bool) {
    LIGHT_UNTIL.store(0, Ordering::Release);
    if waiting || s.reset == Some(true) {
        return;
    }
    let (group, pose, color) = if let Some(d) = &s.moving {
        let color = if d.error.is_some() {
            [255, 35, 24]
        } else if !d.ready {
            [255, 184, 35]
        } else {
            [34, 255, 90]
        };
        (&d.g, d.pose, color)
    } else {
        if s.catalog {
            return;
        }
        let Some(i) = scene.find(s.selected) else {
            return;
        };
        (&scene.groups[i], scene.placements[i], [30, 198, 255])
    };
    if pose.stored {
        return;
    }
    let mut at = pose.at;
    if let Some(k) = group.kind {
        let corners = plan::footprint(group.shape(pose));
        for i in 0..2 {
            at[i] = plan::ORIGIN[i] + (corners[0][i] + corners[2][i]) * 0.5;
        }
        at[2] += plan::height(k).min(1.5) + 0.28;
    } else {
        at[2] += 0.63;
    }
    *LIGHT.lock().unwrap_or_else(|e| e.into_inner()) = Some((at, color));
    LIGHT_UNTIL.store(now + 250, Ordering::Release);
}

/// # Safety
/// Called on the live script callback alongside the gym animation.
pub(super) unsafe fn frame(image: usize, now: u64) {
    if now >= LIGHT_UNTIL.load(Ordering::Acquire) {
        return;
    }
    // The script hook runs many times per frame. Avoid repeating the
    // frame-count native for each callback in the same millisecond.
    static LAST_POLL: AtomicU64 = AtomicU64::new(u64::MAX);
    if LAST_POLL.swap(now, Ordering::Relaxed) == now {
        return;
    }
    let light = image + Addr(0x3c0_7a90);
    let counter = image + super::stretch::GET_FRAME_COUNT;
    if light == 0 || counter == 0 {
        return;
    }
    let frame = unsafe { super::call(counter, &[])[0] as u32 };
    if LIGHT_FRAME.swap(frame, Ordering::Relaxed) == frame {
        return;
    }
    let Some((at, [r, g, b])) = LIGHT.try_lock().ok().and_then(|v| *v) else {
        return;
    };
    let q = super::place(at);
    unsafe {
        super::call(
            light,
            &[
                q[0],
                q[1],
                r,
                g,
                b,
                u64::from(1.65_f32.to_bits()),
                u64::from(25_f32.to_bits()),
            ],
        )
    };
}

struct Order {
    home: u32,
    id: u32,
    generation: u64,
    ticket: u64,
    amount: u32,
    at: Placement,
}
#[derive(Default)]
pub(super) struct Editor {
    scene: Scene,
    hidden: Hidden,
    session: Option<Session>,
    order: Option<Order>,
    test: u8,
    reopen: u64,
    // Destination, current save and saved placements. A scene rebuild
    // also invalidates this when upgrades add or remove fixtures.
    store_stamp: Option<(Option<u32>, u64, u64)>,
}
impl Editor {
    fn publish_store(&mut self, pos: Point, inside: Option<u32>) -> Option<u32> {
        let scene = &self.scene;
        let home = (scene.home != 0
            && modsave::ready()
            && (if scene.home == island::KEY {
                scene.villa && plan::contains(pos) && island::has(island::MANSION)
            } else {
                scene.here(pos, inside)
            })
            && self.order.is_none()
            && super::gym_set_live().is_none())
        .then_some(scene.home);
        let generation = layout::generation();
        let stamp = (home, generation, scene.revision);
        if self.store_stamp != Some(stamp) {
            input::publish_store(scene.store(home), generation, scene.revision);
            self.store_stamp = Some(stamp);
        }
        home
    }

    pub(super) fn active(&self) -> bool {
        self.session.is_some()
    }
    pub(super) fn close(&mut self) {
        if self.session.take().is_some() {
            LIGHT_UNTIL.store(0, Ordering::Release);
            input::set_active(false);
            tracing::info!("furniture: closed");
        }
    }
    fn settle(&mut self, now: u64) {
        let Some(o) = &self.order else { return };
        let Some(ok) =
            layout::finish_purchase(o.home, o.id, o.generation, o.ticket, o.amount, Some(o.at))
        else {
            return;
        };
        let msg = if ok {
            tracing::info!(
                "furniture: bought {:x} for {} home {:x}",
                o.id,
                o.amount,
                o.home
            );
            format!(
                "Bought for {}. Save your game to keep it.",
                shopmoney::money(o.amount.into())
            )
        } else {
            "Payment could not be confirmed.".to_owned()
        };
        if let Some(s) = &mut self.session
            && s.home == o.home
            && s.generation == o.generation
        {
            if ok {
                s.catalog = false;
                s.selected = o.id;
            }
            s.moving = None;
            s.message = Some((msg, now + 2200));
        }
        self.order = None;
    }
}
fn xform(mut cursor: Point, movement: [f32; 2], yaw: f32, dt: f32, snap: bool) -> (Point, Point) {
    let r = movement[0].hypot(movement[1]);
    if r.is_finite() && r > 0.0 {
        let [dx, dy, _] = rotate([movement[0], movement[1], 0.], yaw);
        let v = 3.1 * r.min(1.).powi(2) * dt / r;
        cursor[0] += dx * v;
        cursor[1] += dy * v;
    }
    let mut at = cursor;
    if snap {
        for x in &mut at[..2] {
            *x = (*x * 4.).round() * 0.25;
        }
    }
    (cursor, at)
}
fn turn(angle: f32, key: &input::Input, dt: f32, snap: bool) -> (f32, f32) {
    // Keep the continuous angle separate so small stick-frame increments
    // accumulate on a grid. A D-pad tap goes to the next exact 15 degree mark.
    let angle = if key.select < 0 {
        ((angle / 15.).floor() - key.select as f32) * 15.
    } else if key.select > 0 {
        ((angle / 15.).ceil() - key.select as f32) * 15.
    } else {
        angle - key.turn * dt * 95.
    }
    .rem_euclid(360.);
    let visible = if snap {
        ((angle / 15.).round() * 15.).rem_euclid(360.)
    } else {
        angle
    };
    (angle, visible)
}

fn clearance(a: &Group, p: Placement, b: &Group, q: Placement) -> bool {
    if (p.at[2] - q.at[2]).abs() > 2.0 {
        return true;
    }
    // Only another floor covering conflicts with a thin original rug.
    // Chairs and tables still belong on top of it.
    if (a.original() || b.original()) && !a.is_gym() && !b.is_gym()
        && (plan::height(a.kind.unwrap()) < 0.05) != (plan::height(b.kind.unwrap()) < 0.05)
    {
        return true;
    }
    if a.is_gym() || b.is_gym() {
        let radius = |g: &Group| match g.id {
            GYM..=0x301 => 0.28,
            0x302 | 0x303 => 1.2,
            _ => 0.70,
        };
        return flat(p.at, q.at) > radius(a) + radius(b);
    }
    !plan::overlaps(a.shape(p), b.shape(q))
}
fn check(
    scene: &Scene,
    g: &Group,
    p: Placement,
    player: Point,
    room: Option<&Room>,
) -> Result<(), &'static str> {
    let others = scene
        .groups
        .iter()
        .zip(&scene.placements)
        .filter(|(b, q)| b.id != g.id && !q.stored);
    if p.stored || !p.at.iter().all(|x| x.is_finite()) || !p.heading.is_finite() {
        return Err("Choose a position.");
    }
    if g.is_gym() {
        if scene.home == island::KEY && !gym_inside(p.at) {
            return Err("Stay on the gym lawn.");
        }
        if flat(player, p.at) < 1.35 {
            return Err("Move away from your feet.");
        }
        if others.clone().any(|(b, q)| !clearance(g, p, b, *q)) {
            return Err("Leave room to exercise.");
        }
    } else {
        let k = g.kind.unwrap();
        if plan::blocks_player(g.shape(p), player) {
            return Err("Move away from your feet.");
        }
        if scene.home == island::KEY {
            let pieces: Vec<_> = others
                .filter(|(b, _)| !b.is_gym())
                .map(|(b, q)| b.shape(*q))
                .collect();
            if p.at[2] < plan::ORIGIN[2] - 0.01
                || !plan::fits_height(k, 3.0 - (p.at[2] - plan::ORIGIN[2]))
            {
                return Err("Check the floor and ceiling.");
            }
            return plan::check(g.shape(p), &pieces);
        }
        if others.clone().any(|(b, q)| !clearance(g, p, b, *q)) {
            return Err("Another piece is here.");
        }
    }
    if scene.home != island::KEY {
        let Some(r) = room else {
            return Err("Enter the home first.");
        };
        if flat(p.at, r.at) > r.radius
            || flat(p.at, player) > 7.0
            || (player[2] - p.at[2]).abs() > 2.0
            || (!g.bought() && super::dist(p.at, g.base.at) > 11.9)
        {
            return Err("Keep this piece in the room.");
        }
        let blocks = |q: [f32; 4]| {
            if (p.at[2] - q[2]).abs() >= 3. {
                return false;
            }
            let entry = [q[0], q[1], q[2]];
            if flat(p.at, entry) < 2.0 {
                return true;
            }
            if g.is_gym() {
                return flat(p.at, entry) < 2.5;
            }
            let mut relative = g.shape(p);
            for [x, y] in plan::footprint(relative) {
                if (x + plan::ORIGIN[0] - q[0]).hypot(y + plan::ORIGIN[1] - q[1]) < 1.25 {
                    return true;
                }
            }
            relative.kind = 17;
            relative.x = q[0] - plan::ORIGIN[0];
            relative.y = q[1] - plan::ORIGIN[1];
            relative.heading = 0.;
            plan::overlaps(g.shape(p), relative)
        };
        if r.enter.is_some_and(blocks)
            || shopentry::WAYS
                .iter()
                .find(|w| w.key == scene.home)
                .is_some_and(|w| blocks(w.inside()) || blocks(w.door()))
        {
            return Err("Keep the entrance clear.");
        }
    }
    Ok(())
}
fn capacity(site: u32) -> usize {
    if site == island::MANSION {
        plan::MAX_SLOTS
    } else {
        HOUSE_SLOTS
    }
}

fn occupied(scene: &Scene, site: u32, except: Option<u32>) -> usize {
    scene
        .groups
        .iter()
        .zip(&scene.placements)
        .filter(|(b, p)| b.site == site && Some(b.id) != except && !p.stored)
        .map(|(b, _)| b.parts.len())
        .sum()
}

fn has_space(scene: &Scene, g: &Group) -> bool {
    // An overfull room may still move existing pieces. Restoring one
    // from storage must obey the same budget as placing a new item.
    if scene
        .find(g.id)
        .is_some_and(|i| !scene.placements[i].stored)
    {
        return true;
    }
    occupied(scene, g.site, Some(g.id)) + g.parts.len() <= capacity(g.site)
}

// Player Z is only an estimate. A centimetre matters for low rugs. Sample
// underneath the pivot and preserve the requested offset as the piece moves.
unsafe fn measured_floor(image: usize, [x, y, _]: Point, guess: f32) -> Option<f32> {
    if image + super::LOS_PROBE == 0 || image + super::SHAPE_RESULT == 0 {
        return None;
    }
    let (_, hit) = unsafe { super::ray(image, [x, y, guess + 0.29], [x, y, guess - 0.46], 511) }?;
    ((hit[2] - guess).abs() <= 0.26).then_some(hit[2])
}

fn lift_above(previous: Option<f32>, z: f32, floor: f32, key: &input::Input, dt: f32) -> f32 {
    if key.store {
        0.
    } else {
        (previous.unwrap_or(z - floor) + key.lift * dt * 0.65).clamp(0., 1.20)
    }
}

// Keep a free-standing preview on its current floor. Check the actual room
// collision, including built-in props that have no PandaMart identifier.
unsafe fn clear_world(
    image: usize,
    me: Handle,
    g: &Group,
    p: Placement,
    floor_z: f32,
    index: usize,
) -> Result<(), &'static str> {
    if image + super::LOS_PROBE == 0 || image + super::SHAPE_RESULT == 0 {
        return Err("Waiting for the floor.");
    }
    let [x, y, z] = p.at;
    let corners = if g.is_gym() {
        let d = if g.id < GYM + 2 { 0.25 } else { 0.78 };
        [[-d, -d], [d, -d], [d, d], [-d, d]].map(|[a, b]| [x + a, y + b])
    } else {
        plan::footprint(g.shape(p)).map(|[a, b]| [a + plan::ORIGIN[0], b + plan::ORIGIN[1]])
    };
    let h = g.kind.map_or(1.6, plan::height).max(0.20);
    {
        let [a, b] = corners.get(index).copied().unwrap_or([x, y]);
        // SAFETY: live script thread and an existing player handle.
        let Some((_, floor)) =
            (unsafe { super::ray(image, [a, b, floor_z + 0.29], [a, b, floor_z - 0.46], 511) })
        else {
            return Err("Find a level floor.");
        };
        let tolerance = if g.bought() { 0.08 } else { 0.26 };
        if !floor[2].is_finite() || (floor[2] - floor_z).abs() > tolerance {
            return Err("Keep every corner on the floor.");
        }
        if unsafe {
            super::air::probe(
                image,
                [a, b, floor[2] + 0.09],
                [a, b, (z + h).max(floor[2] + 0.20)],
                me,
            )
        }
        .is_err()
        {
            return Err("Something is in the way.");
        }
    }
    // Check between the corners as well. A thin partition may lie
    // entirely between two vertical rays, even on a level floor.
    if !g.is_gym() && index < 4 {
        let [a, b] = corners[index];
        let [c, d] = corners[(index + 1) % 4];
        let mid = z + h * 0.5;
        if unsafe { super::air::probe(image, [a, b, mid], [c, d, mid], me) }.is_err() {
            return Err("Keep the furniture clear of walls.");
        }
    }
    Ok(())
}
fn pick_spot(scene: &Scene, g: &Group, pos: Point, yaw: f32, room: Option<&Room>) -> Placement {
    let mut p = Placement {
        at: pos,
        heading: 0.,
        stored: false,
    };
    let villa = scene.home == island::KEY;
    p.at[2] = if villa { plan::ORIGIN[2] } else { pos[2] - 1.0 };
    for r in [2.25, 3.25, 4.25, 5.25, 6.25] {
        for ang in [
            0., 0.45, -0.45, 0.9, -0.9, 1.35, -1.35, 1.8, -1.8, 2.25, -2.25, 2.7, -2.7, 3.14,
        ] {
            let d = rotate([0., r, 0.], yaw + ang);
            p.at[0] = pos[0] + d[0];
            p.at[1] = pos[1] + d[1];
            if check(scene, g, p, pos, room).is_ok() {
                return p;
            }
        }
    }
    p.at[0] = pos[0];
    p.at[1] = pos[1] + 2.;
    p
}

fn offset_index(i: usize, d: i32, len: usize) -> usize {
    (i as i32 + d).rem_euclid(len as i32) as usize
}
impl Session {
    fn notice(&mut self, text: impl Into<String>, now: u64) {
        self.message = Some((text.into(), now + 1950));
    }
    fn panel(&self, scene: &Scene, pos: Point, now: u64, waiting: bool) {
        let msg = self
            .message
            .as_ref()
            .filter(|(_, end)| now < *end)
            .map(|(s, _)| s.clone());
        const LEFT_RIGHT_CHANGE_SCOPE: input::Prompt = ("D-Pad L/R", "← →", "Change scope");
        const A_CONFIRM: input::Prompt = ("A", "Enter", "Confirm");
        const B_CANCEL: input::Prompt = ("B", "Backspace", "Cancel");
        const LB_RB_TURN: input::Prompt = ("LB / RB", "Tab / Q", "Rotate");
        const LEFT_RIGHT_15_DEG: input::Prompt = ("D-Pad L/R", "← →", "Turn 15°");
        const LS_GRID: input::Prompt = ("LS Click", "Ctrl", "Snap grid");
        const A_PLACE: input::Prompt = ("A", "Enter", "Place");
        const UP_DOWN_HEIGHT: input::Prompt = ("D-Pad U/D", "↑ ↓", "Height");
        const X_FLOOR: input::Prompt = ("X", "X", "On floor");
        const A_BUY_PLACE: input::Prompt = ("A", "Enter", "Buy & place");
        const Y_CATALOG: input::Prompt = ("Y", "F", "Catalog");
        const B_EXIT: input::Prompt = ("B", "Backspace", "Exit");
        const LEFT_RIGHT_BROWSE: input::Prompt = ("D-Pad L/R", "← →", "Browse");
        const A_RESTORE: input::Prompt = ("A", "Enter", "Restore");
        const RS_RESET: input::Prompt = ("RS Click", "C", "Reset");
        const X_HIDE: input::Prompt = ("X", "X", "Hide");
        const A_RETRIEVE_FREE: input::Prompt = ("A", "Enter", "Retrieve free");
        const A_MOVE: input::Prompt = ("A", "Enter", "Move");
        const X_STORE: input::Prompt = ("X", "X", "Store");
        const MOVE: input::Prompt = ("LS", "WASD", "Move");
        const LOOK: input::Prompt = ("RS", "Mouse", "Look");
        let paint = |title: String, line: String, controls: &'static [input::Prompt], ok: bool| {
            input::hint(title, msg.clone().unwrap_or(line), controls, ok);
        };
        if waiting {
            return input::hint(
                "PandaMart Home".into(),
                "Confirming payment...".into(),
                &[B_EXIT],
                true,
            );
        }
        if let Some(all) = self.reset {
            return paint(
                if all {
                    "Reset this home?"
                } else {
                    "Reset this item?"
                }
                .into(),
                "Purchased pieces return to storage. You keep everything you paid for.".into(),
                &[LEFT_RIGHT_CHANGE_SCOPE, A_CONFIRM, B_CANCEL],
                true,
            );
        }
        if let Some(d) = &self.moving {
            let g = &d.g;
            let price = if g.bought() && scene.find(g.id).is_none() {
                format!(
                    "  {}",
                    shopmoney::money(plan::price(g.kind.unwrap()).into())
                )
            } else {
                String::new()
            };
            let status = d.error.unwrap_or(if d.ready {
                "Ready"
            } else {
                "Waiting for furniture..."
            });
            let line = format!(
                "{}  |  {:.0} deg  |  {}",
                if d.snap {
                    "Grid 25 cm / 15 deg"
                } else {
                    "Free"
                },
                d.pose.heading,
                status
            );
            return paint(
                format!("{}{}", g.label(), price),
                line,
                if g.on_floor() {
                    &[MOVE, LOOK, LB_RB_TURN, LEFT_RIGHT_15_DEG, LS_GRID, A_PLACE, B_CANCEL]
                } else if price.is_empty() {
                    &[MOVE, LOOK, LB_RB_TURN, LEFT_RIGHT_15_DEG, UP_DOWN_HEIGHT, X_FLOOR, LS_GRID, A_PLACE, B_CANCEL]
                } else {
                    &[MOVE, LOOK, LB_RB_TURN, LEFT_RIGHT_15_DEG, UP_DOWN_HEIGHT, X_FLOOR, LS_GRID, A_BUY_PLACE, B_CANCEL]
                },
                d.error.is_none() && d.ready,
            );
        }
        if self.catalog {
            let section = department(self.kind);
            let (first, name) = DEPARTMENTS[section];
            let end = DEPARTMENTS
                .get(section + 1)
                .map_or(plan::CATALOG.len(), |d| d.0 as usize);
            let rows = (first as usize..end)
                .map(|i| {
                    let k = i as u16;
                    let stored = scene
                        .copies(k)
                        .filter(|&j| scene.placements[j].stored)
                        .count();
                    (
                        plan::CATALOG[i].name.into(),
                        shopmoney::money(plan::price(k).into()),
                        scene.copies(k).count(),
                        stored,
                    )
                })
                .collect();
            let g = Group::catalog(self.home, self.kind);
            let used = occupied(scene, g.site, None);
            let free = capacity(g.site).saturating_sub(used);
            let needed = g.parts.len();
            let detail = msg.unwrap_or_else(|| {
                if needed > free {
                    format!("{free} free  |  New piece needs {needed}. Store furniture first.")
                } else {
                    format!(
                        "Free slots   {free}/{}   |   New piece uses {needed}",
                        capacity(g.site)
                    )
                }
            });
            let action = match scene.reuse(self.kind, pos) {
                Some(i) if scene.placements[i].stored => "Enter  Retrieve free    X  Preview new",
                Some(_) => "Enter  Move owned    X  Preview new",
                None => "Enter  Preview",
            };
            return input::catalog(
                format!(
                    "Pandakea   |   {name}   {}/{}",
                    section + 1,
                    DEPARTMENTS.len()
                ),
                rows,
                (self.kind - first) as usize,
                detail,
                format!("{action}  F  My furniture  Backspace  Back"),
            );
        }
        let Some(i) = scene.find(self.selected) else {
            return paint(
                "My furniture".into(),
                "No movable pieces in this room.".into(),
                &[Y_CATALOG, B_EXIT],
                true,
            );
        };
        let g = &scene.groups[i];
        let num = scene.indices(pos).take_while(|&v| v < i).count() + 1;
        let title = format!("{}  |  {} / {}", g.label(), num, scene.indices(pos).count());
        if g.original() {
            return if scene.placements[i].stored {
                paint(title, "Hidden at this home".into(),
                    &[LEFT_RIGHT_BROWSE, A_RESTORE, Y_CATALOG, RS_RESET, B_EXIT], true)
            } else {
                paint(title, "Original decor".into(),
                    &[LEFT_RIGHT_BROWSE, X_HIDE, Y_CATALOG, RS_RESET, B_EXIT], true)
            };
        }
        let status = if scene.placements[i].stored {
            "In storage"
        } else if g.is_gym() {
            "Exercise station"
        } else {
            "In place"
        };
        let mut line = status.to_owned();
        if !g.is_gym() {
            let used = occupied(scene, g.site, None);
            line.push_str(&format!("   |   Space used   {used}/{}", capacity(g.site)));
        }
        paint(
            title,
            line,
            if self.home == island::KEY && g.is_gym() {
                if scene.placements[i].stored {
                    &[LEFT_RIGHT_BROWSE, A_RETRIEVE_FREE, RS_RESET, B_EXIT]
                } else {
                    &[LEFT_RIGHT_BROWSE, A_MOVE, X_STORE, RS_RESET, B_EXIT]
                }
            } else if scene.placements[i].stored {
                &[LEFT_RIGHT_BROWSE, A_RETRIEVE_FREE, Y_CATALOG, RS_RESET, B_EXIT]
            } else {
                &[LEFT_RIGHT_BROWSE, A_MOVE, X_STORE, Y_CATALOG, RS_RESET, B_EXIT]
            },
            true,
        )
    }
    fn start_move(
        &mut self,
        scene: &Scene,
        g: Group,
        pos: Point,
        yaw: f32,
        r: Option<&Room>,
        now: u64,
    ) {
        if !has_space(scene, &g) {
            self.notice("Store a piece to make room first.", now);
            return;
        }
        let mut pose = scene.find(g.id).map_or(STORED, |i| scene.placements[i]);
        let from_storage = pose.stored;
        if pose.stored {
            pose = if g.bought() {
                pick_spot(scene, &g, pos, yaw, r)
            } else {
                g.base
            };
        }
        if scene.home != island::KEY
            && (flat(pose.at, pos) > 7.0 || (pose.at[2] - pos[2]).abs() > 2.0)
        {
            self.notice("Stand closer to this piece before moving it.", now);
            return;
        }
        tracing::info!(
            "furniture: preview {} {:x} at {:.2?}",
            g.name,
            g.id,
            pose.at
        );
        self.message = None;
        self.moving = Some(Draft {
            probes: Probes::default(),
            g,
            pose,
            cursor: pose.at,
            angle: pose.heading,
            lift: from_storage.then_some(0.),
            started: now,
            snap: false,
            error: None,
            ready: false,
        });
    }
    fn preview_product(
        &mut self,
        scene: &Scene,
        extra: bool,
        pos: Point,
        yaw: f32,
        r: Option<&Room>,
        now: u64,
    ) {
        if let Some(g) = scene.product(self.kind, extra, pos) {
            self.start_move(scene, g, pos, yaw, r, now);
        } else {
            self.notice("No room for another copy.", now);
        }
    }

    fn browse(
        &mut self,
        scene: &Scene,
        key: &input::Input,
        pos: Point,
        yaw: f32,
        r: Option<&Room>,
        now: u64,
    ) -> bool {
        if let Some(all) = self.reset {
            if key.back {
                self.reset = None;
            } else if key.select != 0 {
                self.reset = Some(!all);
            } else if key.accept {
                self.reset = None;
                let safe = scene
                    .groups
                    .iter()
                    .filter(|g| all || g.id == self.selected)
                    .all(|g| g.bought() || g.base_clear_of_player(pos));
                if !safe {
                    self.notice("Stand clear of the original furniture first.", now);
                    return true;
                }
                if all {
                    layout::reset(self.home);
                    tracing::info!("furniture: reset all {:x}", self.home);
                } else if let Some(i) = scene.find(self.selected) {
                    let g = &scene.groups[i];
                    if !g.bought()
                        && (!has_space(scene, g)
                            || (scene.home == island::KEY
                                && check(scene, g, g.base, pos, r).is_err())
                            || scene.groups.iter().zip(&scene.placements).any(|(b, p)| {
                                b.id != g.id
                                    && !p.stored
                                    && *p != b.base
                                    && !clearance(g, g.base, b, *p)
                            }))
                    {
                        self.notice("Make space at the original spot first.", now);
                        return true;
                    }
                    layout::set(self.home, self.selected, None);
                    tracing::info!("furniture: reset item {:x}", self.selected);
                }
                self.notice("Reset. Save your game to keep the change.", now);
            }
            return true;
        }
        if key.back {
            if self.catalog {
                self.catalog = false;
                self.message = None;
                return true;
            }
            return false;
        }
        if key.catalog {
            if self.home == island::KEY && (!scene.villa || !plan::contains(pos)) {
                self.notice("Open the catalog inside your mansion.", now);
                return true;
            }
            self.message = None;
            self.catalog = !self.catalog;
            tracing::info!("furniture: catalog {}", self.catalog);
        } else if self.catalog {
            if key.department != 0 {
                self.message = None;
                let section =
                    offset_index(department(self.kind), key.department, DEPARTMENTS.len());
                self.kind = DEPARTMENTS[section].0;
                tracing::info!("furniture: department {}", DEPARTMENTS[section].1);
            } else if key.select != 0 {
                self.message = None;
                self.kind = offset_index(self.kind as usize, key.select, plan::CATALOG.len()) as u16;
            } else if key.accept || (key.store && scene.copies(self.kind).next().is_some()) {
                self.preview_product(scene, !key.accept, pos, yaw, r, now);
            }
        } else if let Some(i) = scene
            .find(self.selected)
            .filter(|&i| scene.local(i, pos))
            .or_else(|| scene.nearest(pos))
        {
            let g = &scene.groups[i];
            self.selected = g.id;
            if key.select != 0 {
                self.message = None;
                let visible: Vec<_> = scene.indices(pos).collect();
                if let Some(n) = visible.iter().position(|&v| v == i) {
                    let index = visible[offset_index(n, key.select, visible.len())];
                    self.selected = scene.groups[index].id;
                }
            } else if key.reset {
                self.reset = Some(false);
                self.message = None;
            } else if g.original() {
                let hidden = scene.placements[i].stored;
                if key.store && !hidden {
                    if layout::set(self.home, g.id, Some(STORED)) {
                        self.notice("Hidden. Press A to restore it.", now);
                    } else {
                        self.notice("Cannot save another change at this home.", now);
                    }
                } else if key.accept && hidden {
                    if !g.base_clear_of_player(pos) {
                        self.notice("Stand clear of the original furniture first.", now);
                    } else if scene.groups.iter().zip(&scene.placements).any(|(b, p)| {
                        b.id != g.id && !p.stored && !clearance(g, g.base, b, *p)
                    }) {
                        self.notice("Clear the original spot first.", now);
                    } else if layout::set(self.home, g.id, None) {
                        self.notice("Restored to its original spot.", now);
                    }
                }
            } else if key.store {
                if scene.placements[i].stored {
                    self.notice("Press A to take this out of storage.", now);
                } else if layout::set(self.home, g.id, Some(STORED)) {
                    tracing::info!("furniture: stored {} {:x}", g.name, g.id);
                    self.notice(if g.home_bed() {
                        "Bed stored. Press A to put it back before sleeping."
                    } else {
                        "In storage. Press A to put it back."
                    }, now);
                } else {
                    self.notice("Storage is full. The item is still in place.", now);
                }
            } else if key.accept {
                self.start_move(scene, g.clone(), pos, yaw, r, now);
            }
        }
        true
    }
}
unsafe fn confirm(
    image: usize,
    me: Handle,
    s: &mut Session,
    d: &Draft,
    order: &mut Option<Order>,
    now: u64,
) -> bool {
    let g = &d.g;
    if !modsave::ready() || s.generation != layout::generation() {
        return false;
    }
    if g.bought() && !layout::owned(s.home, g.id) {
        let price = plan::price(g.kind.unwrap());
        if !layout::can_grant(s.home, g.id) || !layout::has_placement_slot(s.home, g.id) {
            s.notice("Storage is full.", now);
            return false;
        }
        if price > 0 {
            // SAFETY: same live player and inventory as home upgrades.
            let inventory = image + Addr(0x3e8_a2d0);
            if inventory == 0 {
                s.notice("Your account is unavailable.", now);
                return false;
            }
            let inv = unsafe { super::call(inventory, &me) }[0] as u32;
            match unsafe {
                shopmoney::start(image, inv, shopmoney::Ask::Charge(price), "home furniture")
            } {
                Ok(ticket) => {
                    *order = Some(Order {
                        home: s.home,
                        id: g.id,
                        generation: s.generation,
                        ticket,
                        amount: price,
                        at: d.pose,
                    });
                    tracing::info!("furniture: paying {price} for {} #{ticket}", g.name);
                }
                Err(why) => s.notice(why, now),
            }
            return false;
        }
        if !layout::grant(s.home, g.id) {
            return false;
        }
        tracing::info!("furniture: bought {:x} at no charge", g.id);
    }
    if !layout::set(s.home, g.id, Some(d.pose)) {
        s.notice("Unable to save the placement.", now);
        return false;
    }
    s.catalog = false;
    s.selected = g.id;
    s.notice("Placed. Save your game to keep the change.", now);
    tracing::info!(
        "furniture: placed {} {:x} at {:.3?} heading {:.1}",
        g.name,
        g.id,
        d.pose.at,
        d.pose.heading
    );
    true
}

unsafe fn entity_matches(image: usize, p: &Prop) -> bool {
    let [a, b] = p.entity;
    unsafe {
        super::call(image + super::DOES_ENTITY_EXIST, &[a, b])[0] & 255 != 0
            && super::call(image + super::GET_ENTITY_MODEL, &[a, b])[0] == p.model
    }
}

// A finished load is not enough. Never charge for a grouped purchase if a
// part vanished, was replaced, or is still solid in the world.
fn preview_state(
    g: &Group,
    props: &[Prop],
    now: u64,
    mut live: impl FnMut(&Prop) -> bool,
) -> Result<bool, &'static str> {
    let mut ready = true;
    for (i, piece) in g.parts.iter().enumerate() {
        let Some(p) = props.iter().find(|p| {
            p.extra == Some(g.site)
                && p.furniture == Some((g.id, i as u8))
                && p.model == piece.model
                && p.until > now
                && p.state != PropState::Deleted
        }) else {
            ready = false;
            continue;
        };
        if p.state == PropState::Failed {
            return Err("Furniture failed to load. Try again.");
        }
        if p.state != PropState::Made || !p.preview {
            ready = false;
        } else if !live(p) {
            return Err("Furniture disappeared. Try again.");
        }
    }
    Ok(ready)
}

fn valid_request(
    home: u32,
    destination: Option<u32>,
    generation: u64,
    revision: u64,
    item: input::ProductRequest,
) -> bool {
    home != 0
        && destination == Some(home)
        && item.generation == generation
        && item.revision == revision
        && (item.kind as usize) < plan::CATALOG.len()
}

unsafe fn update(
    image: usize,
    me: Handle,
    editor: &mut Editor,
    player: Point,
    now: u64,
    inside: Option<u32>,
    room: Option<&Room>,
    props: &[Prop],
) {
    editor.settle(now);
    let scene = &editor.scene;
    if scene.revision != layout::revision() && scene.home != 0 {
        editor.scene.restore()
    }
    let destination = editor.publish_store(player, inside);
    let scene = &editor.scene;
    static TEST: std::sync::OnceLock<u8> = std::sync::OnceLock::new();
    let test = *TEST.get_or_init(|| {
        super::switch("LARP_FURNITURE_TEST")
            .and_then(|s| s.parse().ok())
            .unwrap_or(0)
    });
    let auto = editor.session.is_none()
        && match test {
            1 => {
                scene.villa
                    && plan::contains(player)
                    && ((editor.test == 0 && menu::world_ms().is_some_and(|w| w >= 5000))
                        || (editor.test == 1 && editor.reopen != 0 && now >= editor.reopen))
            }
            2 => {
                editor.test == 0
                    && scene.home == island::KEY
                    && scene.find(GYM).is_some()
                    && flat(player, GYM_CENTER) < 5.
            }
            _ => false,
        };
    let request = input::take_request().or_else(|| auto.then_some((island::KEY, None)));
    if let Some((home, product)) = request {
        if let Some(item) = product
            && !valid_request(
                home,
                destination,
                layout::generation(),
                scene.revision,
                item,
            )
        {
            input::set_active(false);
            menu::status("Reopen Pandakea inside your home to choose this item.");
            tracing::info!(
                "Pandakea: expired selection for {home:#x}, kind {}",
                item.kind
            );
            return;
        }
        if !modsave::ready()
            || scene.home != home
            || !scene.here(player, inside)
            || super::gym_set_live().is_some()
        {
            input::set_active(false);
            menu::status("Enter your home and finish any workout before editing.");
            tracing::info!(
                "furniture: refused home {home:x}, active {:x}, player {player:.2?}",
                scene.home
            );
            return;
        }
        let selected = if auto {
            editor.test += 1;
            if test == 2 { GYM } else { VILLA + 10 }
        } else {
            scene.nearest(player).map_or(0, |i| scene.groups[i].id)
        };
        editor.session = Some(Session {
            home,
            generation: layout::generation(),
            last: now,
            selected,
            catalog: product.is_some(),
            kind: product.map_or(11, |item| item.kind),
            moving: None,
            reset: None,
            message: None,
        });
        tracing::info!(
            "furniture: opened {home:x}, selected {selected:x}, {} groups",
            scene.groups.len()
        );
    }
    let Some(s) = editor.session.as_mut() else {
        return;
    };
    if !modsave::ready()
        || s.generation != layout::generation()
        || now.saturating_sub(s.last) > 1500
        || scene.home != s.home
        || scene
            .find(s.selected)
            .is_some_and(|i| !scene.local(i, player))
        || !scene.here(player, inside)
        || super::gym_set_live().is_some()
    {
        editor.close();
        return;
    }
    input::set_active(true);
    let dt = (now.saturating_sub(s.last) as f32 * 0.001).min(0.10);
    s.last = now;
    let key = input::take_input();
    let yaw = if image + CAMERA != 0 {
        let z = super::unplace(&unsafe { super::call(image + CAMERA, &[2]) })[2];
        if !z.is_finite() {
            0.
        } else if z.abs() > 6.30 {
            z.to_radians()
        } else {
            z
        }
    } else {
        0.
    };
    if editor.order.is_some() {
        if key.back {
            editor.close();
            return;
        }
    } else if let Some((_, Some(item))) = request {
        // Consume the launch input here. Only a new press on the loaded
        // preview can reach confirm(), even if the phone was slow to close.
        s.preview_product(scene, item.extra, player, yaw, room, now);
    } else if let Some(mut d) = s.moving.take() {
        if key.back {
            s.message = None;
            tracing::info!(
                "furniture: cancelled preview {:x} at {:.3?} heading {:.1}",
                d.g.id,
                d.pose.at,
                d.pose.heading
            );
        } else if scene.find(d.g.id).is_none() && !d.g.bought() {
            s.notice("This item is no longer loaded.", now);
        } else {
            let g = &d.g;
            // SAFETY: Only verify made entities while accepting. Normal updates
            // also revalidate before moving a prop, without extra per-frame calls.
            let state = preview_state(g, props, now, |p| {
                !key.accept || unsafe { entity_matches(image, p) }
            });
            match state {
                Ok(false) if now.saturating_sub(d.started) > 12_000 => {
                    tracing::warn!("furniture: preview timed out for {:x}", g.id);
                    s.notice("Furniture took too long to load. Try again.", now);
                    s.panel(scene, player, now, false);
                    LIGHT_UNTIL.store(0, Ordering::Release);
                    return;
                }
                Err(why) => {
                    tracing::warn!("furniture: preview failed for {:x}: {why}", g.id);
                    s.notice(why, now);
                    s.panel(scene, player, now, false);
                    LIGHT_UNTIL.store(0, Ordering::Release);
                    return;
                }
                Ok(ready) => d.ready = ready,
            }
            if !d.ready {
                d.probes = Probes::default();
            }
            if key.grid {
                // Leaving the grid keeps the visible placement.
                if d.snap {
                    d.cursor = d.pose.at;
                    d.angle = d.pose.heading;
                }
                d.snap = !d.snap;
            }
            (d.cursor, d.pose.at) = xform(d.cursor, key.movement, yaw, dt, d.snap);
            (d.angle, d.pose.heading) = turn(d.angle, &key, dt, d.snap);
            let mut floor = if g.site == island::MANSION {
                plan::ORIGIN[2]
            } else if g.bought() {
                player[2] - 1.0
            } else {
                g.base.at[2]
            };
            let mut missing_floor = false;
            if g.site == island::GYM {
                // SAFETY: same outdoor terrain query used to place the gym.
                if let Some(z) =
                    unsafe { super::air::ground(image, [d.pose.at[0], d.pose.at[1], 10.]) }
                {
                    d.pose.at[2] = z + 0.1;
                } else {
                    d.pose.at[2] = floor;
                }
            } else if g.on_floor() {
                d.pose.at[2] = floor;
            } else {
                if g.bought() && g.site != island::MANSION {
                    // The preview's collision has to be off before sampling.
                    if d.ready {
                        let at = d.pose.at;
                        // Ignore sub-centimetre player bob in the cache key.
                        // The actual ray and every confirmation use the exact height.
                        let base = [at[0], at[1], (floor * 100.).round()];
                        if let Some(z) = d.probes.floor.get(now, base, key.accept, 32, || unsafe {
                            measured_floor(image, at, floor)
                        }) {
                            floor = z;
                        } else {
                            missing_floor = true;
                        }
                    } else {
                        missing_floor = true;
                    }
                }
                if !missing_floor {
                    let lift = lift_above(d.lift, d.cursor[2], floor, &key, dt);
                    d.lift = Some(lift);
                    d.cursor[2] = floor + lift;
                    d.pose.at[2] = d.cursor[2];
                }
            }
            let origin = if g.site == island::MANSION {
                plan::ORIGIN
            } else if g.site == island::GYM {
                GYM_CENTER
            } else {
                player
            };
            let range = if g.site == island::MANSION { 16. } else { 8. };
            for i in 0..2 {
                d.pose.at[i] = d.pose.at[i].clamp(origin[i] - range, origin[i] + range);
                d.cursor[i] = d.cursor[i].clamp(origin[i] - range, origin[i] + range);
            }
            let mut error = check(scene, g, d.pose, player, room).err();
            if error.is_none() && d.ready && missing_floor {
                error = Some("Find a level floor.");
            }
            if error.is_none() && d.ready && g.site != island::MANSION {
                // SAFETY: query while the preview is non-solid.
                let floor_z = if g.site == island::GYM {
                    d.pose.at[2]
                } else {
                    floor
                };
                let pose = d.pose;
                error = d.probes.clearance.sample(
                    now,
                    (pose.at, pose.heading, floor_z),
                    key.accept,
                    |i| unsafe { clear_world(image, me, g, pose, floor_z, i) }.err(),
                );
            }
            if error != d.error {
                tracing::info!("furniture: validation {:?} for {:x}", error, g.id);
            }
            d.error = error;
            let done = if key.accept && d.ready && d.error.is_none() {
                // SAFETY: live inventory on the same script callback.
                unsafe { confirm(image, me, s, &d, &mut editor.order, now) }
            } else {
                if key.accept {
                    tracing::info!(
                        "furniture: cannot place {:x}, ready {} error {:?}",
                        g.id,
                        d.ready,
                        d.error
                    );
                }
                false
            };
            if !done {
                s.moving = Some(d)
            }
        }
    } else if !s.browse(scene, &key, player, yaw, room, now) {
        editor.reopen = now + 2400;
        editor.close();
        return;
    }
    if editor.scene.revision != layout::revision() {
        editor.scene.restore();
    }
    highlight(&editor.scene, s, now, editor.order.is_some());
    s.panel(&editor.scene, player, now, editor.order.is_some());
    // Settle synchronous debits before the next save sampler can see
    // the wallet. A pending ticket keeps its preview until the next poll.
    if editor.order.is_some() {
        editor.settle(now);
    }
    if editor.scene.revision != layout::revision() {
        editor.scene.restore();
    }
}

fn is_movable(k: u32, e: Extra, ch: u8, home: u32) -> bool {
    if k == island::GYM {
        return true;
    }
    k == home
        && ch == 1
        && (super::gym_piece(e.model) || is_bar(e.model)
            || upgrade_kind(e.model).is_some() || e.model == mm3("prop_am_tv_04a"))
}

type Part = (u32, (u32, u8), Extra, bool);
fn render(scene: &Scene, draft: Option<&Draft>) -> Vec<Part> {
    let mut list = Vec::new();
    let mut add = |g: &Group, p: Placement, moving: bool| {
        if p.stored {
            return;
        }
        for i in 0..g.parts.len() {
            list.push((g.site, (g.id, i as u8), g.part(i, p), moving));
        }
    };
    for (g, p) in scene.groups.iter().zip(&scene.placements) {
        if !draft.is_some_and(|d| d.g.id == g.id) {
            add(g, *p, false);
        }
    }
    if let Some(d) = draft {
        add(&d.g, d.pose, true);
    }
    list
}

unsafe fn put(image: usize, p: &mut Prop, next: Extra, preview: bool) {
    let [a, b] = p.entity;
    // SAFETY: validate the handle and model before editing the prop in place.
    unsafe {
        if !entity_matches(image, p) {
            p.state = PropState::Deleted;
            p.until = 0;
            return;
        }
        if preview && !p.preview && image + COLLISION != 0 {
            super::call(image + COLLISION, &[a, b, 0, 1, 0]);
        }
        let dragging = preview && p.preview;
        if !dragging || p.at != next.at {
            let [xy, z] = super::place(next.at);
            super::call(image + super::SET_ENTITY_COORDS_NO_OFFSET, &[a, b, xy, z, 0, 0, 0, 0]);
        }
        if !dragging || p.heading != next.heading || p.tilt != next.tilt {
            let rot = super::place([next.tilt.to_radians(), 0., next.heading.to_radians()]);
            super::call(image + super::SET_ENTITY_ROTATION, &[a, b, rot[0], rot[1], 2, 1]);
        }
        if !preview {
            if p.preview && image + COLLISION != 0 {
                super::call(image + COLLISION, &[a, b, 1, 1, 0]);
            }
            if !next.nosnap {
                super::call(image + super::PLACE_ON_GROUND, &[a, b, 0, 0]);
            }
        }
        if !dragging {
            super::call(image + super::FREEZE_ENTITY_POSITION, &[a, b, 1]);
        }
    }
    p.preview = preview;
}
pub(super) unsafe fn sync(
    image: usize,
    me: Handle,
    s: &mut Rooms,
    pos: Point,
    now: u64,
    inside: Option<u32>,
    want: &mut Vec<Wanted>,
) {
    let room = s
        .room
        .and_then(|i| s.table.get(i))
        .filter(|r| r.home.is_some_and(regular));
    let villa = want.iter().any(|w| w.0 == island::MANSION);
    let gym = want.iter().any(|w| w.0 == island::GYM);
    let home = if villa || gym {
        island::KEY
    } else {
        room.and_then(|r| r.home).unwrap_or_default()
    };
    let mut source = Vec::new();
    if home != 0 {
        // The final villa entries are the default groups. Extract only
        // those entries and leave streaming of the shell untouched.
        let mut count = want.iter().filter(|x| x.0 == island::MANSION).count();
        want.retain(|&(k, e, ch)| {
            if k == island::MANSION {
                count -= 1;
                return count >= plan::MAX_SLOTS;
            }
            if is_movable(k, e, ch, home) {
                source.push((k, e, ch));
                return false;
            }
            true
        });
    }
    let scene = &mut s.editor.scene;
    let originals = ORIGINALS.iter().any(|item| item.home == home)
        && image + super::CREATE_MODEL_HIDE != 0 && image + super::REMOVE_MODEL_HIDE != 0;
    if scene.home != home || scene.villa != villa || scene.room != s.room || scene.raw != source
        || scene.originals != originals {
        scene.originals = originals;
        scene.home = home;
        scene.villa = villa;
        scene.raw = source;
        scene.room = s.room;
        scene.rebuild(room);
        s.editor.store_stamp = None;
    }
    // SAFETY: called by the active room script after the player check.
    unsafe { refresh(image, me, s, pos, now, inside) };
}

// On input ticks between room scans reuse the active scene. update still
// verifies the live player, home, ownership, save generation and entities.
pub(super) unsafe fn refresh(
    image: usize,
    me: Handle,
    s: &mut Rooms,
    pos: Point,
    now: u64,
    inside: Option<u32>,
) {
    let home = s.editor.scene.home;
    let room = s
        .room
        .and_then(|i| s.table.get(i))
        .filter(|r| r.home.is_some_and(regular));
    unsafe { update(image, me, &mut s.editor, pos, now, inside, room, &s.props) };
    // Reconcile stored map items on the next layout refresh. Keep tracking
    // applied hides after a room change until the old pivots are restored.
    if s.editor.scene.originals || s.editor.hidden.0.iter().any(Option::is_some) {
        let scene = &s.editor.scene;
        let active = (scene.originals && modsave::ready() && scene.here(pos, inside))
            .then(layout::generation);
        s.editor.hidden.update(scene, active, |item, hide| {
            let p = super::place(item.at);
            let radius = u64::from(item.radius.to_bits());
            let model = mm3(item.model);
            // SAFETY: both model-hide natives are resolved for the maker
            // thread and share the same fixed pivot on hide and restore.
            unsafe {
                if hide {
                    super::call(image + super::CREATE_MODEL_HIDE, &[p[0], p[1], radius, model, 1, 0]);
                } else {
                    super::call(image + super::REMOVE_MODEL_HIDE, &[p[0], p[1], radius, model, 0]);
                }
            }
            tracing::info!("furniture: original {:x} {:x} hidden {hide}", item.home, item.id);
        });
    }
    let draft = s.editor.session.as_ref().and_then(|u| u.moving.as_ref());
    let mut parts = super::studio::stage(s, home).unwrap_or_else(|| render(&s.editor.scene, draft));
    // A failed preview suppresses retries only while the same part remains
    // requested. Dropping the draft or starting a new one releases that block.
    s.props.retain(|p| {
        let Some(id) = p.furniture else { return true };
        if p.state == PropState::Deleted {
            return false;
        }
        p.state != PropState::Failed
            || (p.until > now
                && parts.iter().any(|&(site, key, _, _)| {
                    p.extra == Some(site)
                        && key == id
                        && !draft.is_some_and(|d| d.started == now && d.g.id == id.0)
                }))
    });
    for p in s.props.iter_mut().filter(|p| {
        p.furniture.is_some()
            && p.until > now
            && !matches!(p.state, PropState::Deleted | PropState::Failed)
    }) {
        let Some(i) = parts.iter().position(|&(site, id, e, _)| {
            p.extra == Some(site) && p.furniture == Some(id) && p.model == e.model
        }) else {
            p.until = now;
            continue;
        };
        let (_, _, e, moving) = parts.swap_remove(i);
        if p.state == PropState::Made
            && (p.at != e.at
                || p.heading != e.heading
                || p.preview != moving
                || p.nosnap != e.nosnap)
        {
            // SAFETY: put checks the current model and entity.
            unsafe { put(image, p, e, moving) };
        }
        p.at = e.at;
        p.heading = e.heading;
        p.nosnap = e.nosnap;
    }
    for (site, id, e, _) in parts {
        if s.props.iter().any(|p| {
            p.state == PropState::Failed
                && p.extra == Some(site)
                && p.furniture == Some(id)
                && p.until > now
        }) {
            continue;
        }
        let mut p = Prop::new(e.model, e.at, e.heading, e.nosnap, None, u64::MAX, now);
        p.furniture = Some(id);
        p.extra = Some(site);
        p.tilt = e.tilt;
        p.channel = 1;
        s.props.push(p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stored_station_leaves_the_editor_entry_and_retrieves_all_its_parts() {
        let mut scene = Scene { home: island::KEY, ..Scene::default() };
        let e = Extra { model: mm3(super::super::GYM_PIECES[3]), at: GYM_CENTER, heading: 0., nosnap: true, tilt: 0. };
        let g = Group::new(island::GYM, GYM+3, None, vec![e, e]);
        let base = g.base;
        scene.groups.push(g);
        scene.placements.push(STORED);
        assert!(render(&scene, None).is_empty());
        assert_eq!(scene.nearest(GYM_CENTER), Some(0));
        assert!(has_space(&scene, &scene.groups[0]));
        scene.placements[0] = base;
        assert_eq!(render(&scene, None).len(), 2);
    }

    #[test]
    fn clearance_work_scales_with_sample_rate_instead_of_frame_rate() {
        let mut cache = Probes::default();
        let mut casts = 0;
        for ms in (0..1000).step_by(16) {
            let pose = ([ms as f32 * 0.001, 1., 2.], 0., 2.);
            cache.clearance.sample(ms, pose, false, |_| {
                casts += 1;
                None
            });
        }
        assert_eq!(casts, 32); // one corner per 32ms here, never a 14-ray burst
        let still = ([0., 1., 2.], 0., 2.);
        let mut steps = Vec::new();
        assert_eq!(cache.clearance.sample(1000, still, true, |i| {
            steps.push(i);
            (i == 4).then_some("wall")
        }), Some("wall"));
        assert_eq!(steps, vec![0, 1, 2, 3, 4]);
        assert_eq!(cache.clearance.sample(1001, still, true, |_| None), None);
        assert_eq!(cache.clearance.sample(1100, still, false, |_| panic!()), None);
    }

    #[test]
    fn preview_samples_are_bounded_but_accept_always_rechecks() {
        let mut sample = Sample::default();
        assert_eq!(sample.get(0, 1, false, 90, || None), None);
        assert_eq!(sample.get(16, 2, false, 90, || panic!()), None);
        assert_eq!(sample.get(90, 2, false, 90, || Some("wall")), Some("wall"));
        assert_eq!(sample.get(489, 2, false, 90, || panic!()), Some("wall"));
        assert_eq!(sample.get(490, 2, false, 90, || None), None);
        assert_eq!(
            sample.get(490, 2, true, 90, || Some("occupied")),
            Some("occupied")
        );
        assert_eq!(sample.get(491, 3, true, 90, || None), None);
        // Pivot height follows every changed position, including a missing floor.
        assert_eq!(sample.get(492, 4, false, 0, || Some("gap")), Some("gap"));
    }

    #[test]
    fn extra_copies_keep_old_save_ids_and_storage_takes_priority() {
        let mut scene = Scene {
            home: island::KEY,
            villa: true,
            ..Scene::default()
        };
        let original = scene.fresh(2).unwrap();
        assert_eq!(original.id, 0x10002);
        scene.groups.push(original);
        let pos = Placement {
            at: plan::ORIGIN,
            heading: 15.,
            stored: false,
        };
        scene.placements.push(pos);
        let extra = scene.fresh(2).unwrap();
        assert_eq!(extra.id, 0x10102);
        assert_eq!(extra.label(), "Wooden chair #2");
        scene.groups.push(extra);
        scene.placements.push(STORED);
        assert_eq!(scene.reuse(2, pos.at), Some(1));
        assert_eq!(scene.fresh(2).unwrap().id, 0x10202);
        assert_eq!(scene.fresh(3).unwrap().id, 0x10003);
        assert_eq!(render(&scene, None).len(), 1);
        scene.placements[1] = Placement {
            at: add(pos.at, [2., 0., 0.]),
            ..pos
        };
        assert_eq!(scene.reuse(2, pos.at), Some(0));
        assert_eq!(scene.reuse(2, scene.placements[1].at), Some(1));
        assert_eq!(render(&scene, None).len(), 2);
        assert_eq!(known_purchase(0x10102), Some((2, 1)));
        assert_eq!(known_purchase(0x1ff02), Some((2, 255)));
        assert_eq!(known_purchase(0x20002), None);
        assert_eq!(known_purchase(0xffff), None);
        assert_eq!(known_purchase(0x100ff), None);
    }

    #[test]
    fn purchase_ids_preserve_legacy_copies_and_reject_aliases() {
        assert_eq!(purchase_id(0, 1), 0x10100);
        assert_eq!(purchase_id(254, 255), 0x1fffe);
        assert_eq!(purchase_id(255, 0), 0x0200_ff00);
        assert_eq!(purchase_id(256, 0), 0x0201_0000);
        for kind in 0..1024 {
            for copy in [0, 1, 127, 255] {
                assert_eq!(purchase_parts(purchase_id(kind, copy)), Some((kind, copy)));
            }
        }
        for bad in [0xffff, 0x100ff, 0x1ffff, 0x20000, EXTENDED, 0x0200_feff, 0x0301_0000] {
            assert_eq!(purchase_parts(bad), None);
        }
    }

    #[test]
    fn catalog_pages_cover_every_item_without_reordering_existing_ids() {
        assert_eq!(DEPARTMENTS[0].0, 0);
        assert!((100..=1024).contains(&plan::CATALOG.len()));
        for (i, &(first, _)) in DEPARTMENTS.iter().enumerate() {
            let end = DEPARTMENTS
                .get(i + 1)
                .map_or(plan::CATALOG.len(), |d| d.0 as usize);
            assert!((1..=10).contains(&(end - first as usize)));
            for k in first as usize..end {
                assert_eq!(department(k as u16), i);
                assert_eq!(known_purchase(purchase_id(k as u16, 0)).map(|x| x.0), Some(k as u16));
            }
        }
    }

    #[test]
    fn pandakea_shows_the_entire_catalog_and_only_the_current_homes_purchases() {
        let mut scene = Scene {
            home: island::KEY,
            villa: true,
            ..Scene::default()
        };
        let bundled = Group::from_plan(island::MANSION, VILLA, plan::DEFAULTS[0], plan::ORIGIN);
        let initial = bundled.parts.len();
        scene.placements.push(bundled.base);
        scene.groups.push(bundled);
        for (copy, pose) in [
            (
                0,
                Placement {
                    at: plan::ORIGIN,
                    heading: 0.,
                    stored: false,
                },
            ),
            (1, STORED),
        ] {
            scene.groups.push(Group::copy(island::KEY, 9, copy));
            scene.placements.push(pose);
        }
        let away = scene.store(None);
        assert!(away.home.is_none());
        assert_eq!(away.free, 0);
        assert_eq!(away.items.len(), plan::CATALOG.len());
        for (i, row) in away.items.iter().enumerate() {
            assert_eq!(row.kind as usize, i);
            assert_eq!(row.name, plan::CATALOG[i].name);
            assert_eq!(row.department, DEPARTMENTS[department(row.kind)].1);
            assert_eq!(row.price, plan::price(row.kind));
            assert_eq!(row.slots, Group::catalog(scene.home, row.kind).parts.len());
            assert_eq!((row.bought, row.stored), (0, 0));
        }
        let at_home = scene.store(Some(scene.home));
        assert_eq!(at_home.home, Some(island::KEY));
        assert_eq!(at_home.free, plan::MAX_SLOTS - initial - 2);
        assert_eq!(at_home.items[9].bought, 2);
        assert_eq!(at_home.items[9].stored, 1);
        assert_eq!(at_home.items.iter().map(|p| p.bought).sum::<usize>(), 2);
        assert_eq!(scene.product(9, false, plan::ORIGIN).unwrap().id, 0x10109);
        assert_eq!(scene.product(9, true, plan::ORIGIN).unwrap().id, 0x10209);
        assert_eq!(scene.product(8, false, plan::ORIGIN).unwrap().id, 0x10008);
        assert!(scene.product(u16::MAX, true, plan::ORIGIN).is_none());
        assert_eq!(scene.store(Some(scene.home)), at_home);
    }

    #[test]
    fn catalog_copies_retrieve_and_increment_across_the_byte_boundary() {
        let mut scene = Scene { home: island::KEY, villa: true, ..Scene::default() };
        for kind in 0..plan::CATALOG.len() as u16 {
            scene.groups.push(Group::copy(scene.home, kind, 1));
            scene.placements.push(STORED);
            let restored = scene.product(kind, false, plan::ORIGIN).unwrap();
            assert_eq!(known_purchase(restored.id), Some((kind, 1)));
            assert!(restored.label().ends_with(" #2"));
            let first = scene.product(kind, true, plan::ORIGIN).unwrap();
            assert_eq!(known_purchase(first.id), Some((kind, 0)));
        }
    }

    #[test]
    fn pandakea_refuses_a_stale_destination_save_or_product_before_a_preview() {
        let item = input::ProductRequest {
            kind: 7,
            extra: true,
            generation: 5,
            revision: 3,
        };
        assert!(valid_request(1, Some(1), 5, 3, item));
        assert!(!valid_request(1, None, 5, 3, item));
        assert!(!valid_request(1, Some(2), 5, 3, item));
        assert!(!valid_request(1, Some(1), 6, 3, item));
        assert!(!valid_request(1, Some(1), 5, 4, item));
        assert!(!valid_request(
            1,
            Some(1),
            5,
            3,
            input::ProductRequest { kind: u16::MAX, ..item }
        ));
    }

    #[test]
    fn precise_turns_and_floor_return_work_without_stick_drift() {
        let left = input::Input {
            select: -1,
            ..Default::default()
        };
        let right = input::Input {
            select: 1,
            ..Default::default()
        };
        assert_eq!(turn(0., &left, 0.016, false), (15., 15.));
        assert_eq!(turn(0., &right, 0.032, false), (345., 345.));
        assert_eq!(turn(359., &left, 0.1, true).1, 0.);
        assert_eq!(turn(31., &right, 0., false).1, 30.);
        let held = input::Input {
            turn: -1.,
            ..Default::default()
        };
        let mut angle = 0.;
        for _ in 0..9 {
            angle = turn(angle, &held, 0.01, true).0;
        }
        assert_eq!(turn(angle, &input::Input::default(), 0., true).1, 15.);
        let drop = input::Input {
            store: true,
            lift: 1.,
            ..Default::default()
        };
        assert_eq!(lift_above(Some(1.0), 5., 4., &drop, 0.05), 0.);
        assert_eq!(
            lift_above(Some(0.), 35.53, 35.51, &Default::default(), 0.),
            0.
        );
        assert_eq!(lift_above(None, 13.81, 13.84, &Default::default(), 0.), 0.);
        assert_eq!(lift_above(Some(0.5), 4., 3.1, &Default::default(), 0.), 0.5);
    }

    #[test]
    fn all_parts_must_be_live_before_accepting_a_purchase() {
        let g = Group::catalog(island::KEY, 9);
        let mut props: Vec<_> = g
            .parts
            .iter()
            .enumerate()
            .map(|(i, part)| {
                let mut p = Prop::new(part.model, part.at, part.heading, true, None, 100, 0);
                p.furniture = Some((g.id, i as u8));
                p.extra = Some(g.site);
                p.state = PropState::Made;
                p.preview = true;
                p
            })
            .collect();
        assert_eq!(preview_state(&g, &props, 50, |_| true), Ok(true));
        assert_eq!(preview_state(&g, &props[..1], 50, |_| true), Ok(false));
        assert!(preview_state(&g, &props, 50, |p| p.model == g.parts[0].model).is_err());
        props[1].state = PropState::Failed;
        assert!(preview_state(&g, &props, 50, |_| true).is_err());
        assert_eq!(preview_state(&g, &props, 100, |_| true), Ok(false));
    }

    #[test]
    fn original_runner_has_no_spawned_parts_or_charge_and_restores_on_exit() {
        let mut s = Scene { home: shopentry::BELVILLE, originals: true, ..Scene::default() };
        s.rebuild(None);
        let i = s.find(0x0400).unwrap();
        let g = &s.groups[i];
        let kind = g.kind.unwrap();
        assert_eq!(plan::kind_of(mm3("mint_rug_runner_01a")), Some(kind));
        assert!(!g.bought() && g.original() && g.parts.is_empty());
        assert_eq!(s.copies(kind).count(), 0);
        assert_eq!(occupied(&s, s.home, None), 0);
        assert_eq!(s.nearest(g.base.at), Some(i));
        assert!(render(&s, None).is_empty());
        let mut seen = Vec::new();
        let mut hidden = Hidden::default();
        let mut apply = |item: &Original, hide| seen.push((item.home, item.id, hide));
        hidden.update(&s, Some(1), &mut apply);
        s.placements[i] = STORED;
        hidden.update(&s, Some(1), &mut apply);
        hidden.update(&s, Some(1), &mut apply);
        assert!(s.indices([0.; 3]).any(|n| n == i));
        // Changing save with the same house must undo the previous hide.
        hidden.update(&s, Some(2), &mut apply);
        hidden.update(&s, None, &mut apply);
        hidden.update(&s, None, &mut apply);
        hidden.update(&s, Some(2), &mut apply);
        s.placements[i] = g.base;
        hidden.update(&s, Some(2), &mut apply);
        assert_eq!(seen, [true,false,true,false,true,false].map(|v| (shopentry::BELVILLE, 0x0400, v)));
        let copy = Group::copy(s.home, kind, 0);
        assert!(!copy.original());
        assert!(!clearance(g, g.base, &copy, g.base));
        assert!(clearance(g, g.base, &Group::copy(s.home, 0, 0), g.base));
        s.home = shopentry::EAST_GRACE;
        s.rebuild(None);
        assert!(s.find(0x0400).is_none());
    }

    #[test]
    fn original_cabinet_uses_surveyed_footprint_without_spawning_a_copy() {
        let mut scene = Scene { home: shopentry::BELVILLE, originals: true, ..Scene::default() };
        scene.rebuild(None);
        let i = scene.find(0x402).expect("cabinet available without test settings");
        let cabinet = &scene.groups[i];
        assert_eq!(scene.nearest(cabinet.base.at), Some(i));
        assert_eq!(occupied(&scene, scene.home, None), 0);
        assert!(cabinet.original() && !cabinet.bought() && cabinet.parts.is_empty());
        assert_eq!(cabinet.base.at, [-1432.75, 2996.17, 14.25]);
        let kind = cabinet.kind.unwrap();
        assert_eq!(Some(kind), plan::kind_of(mm3("mint_oldcabinet_wood_01a")));
        let bought = Group::copy(cabinet.site, kind, 0);
        assert!(!clearance(cabinet, cabinet.base, &bought, cabinet.base));
        let mut separated = cabinet.base;
        separated.at[0] += 2.;
        assert!(clearance(cabinet, cabinet.base, &bought, separated));
    }

    #[test]
    fn restoring_a_cabinet_needs_player_clearance_but_a_runner_does_not() {
        let mut scene = Scene { home: shopentry::BELVILLE, originals: true, ..Scene::default() };
        scene.rebuild(None);
        let cabinet = &scene.groups[scene.find(0x402).unwrap()];
        let rug = &scene.groups[scene.find(0x400).unwrap()];
        let [x, y, z] = cabinet.base.at;
        assert!(!cabinet.base_clear_of_player([x, y, z + 1.]));
        assert!(cabinet.base_clear_of_player([x + 3., y, z + 1.]));
        assert!(rug.base_clear_of_player(rug.base.at));
    }

    #[test]
    fn matching_rugs_restore_independently_and_do_not_fill_purchase_slots() {
        let mut s = Scene { home: shopentry::BELVILLE, originals: true, ..Scene::default() };
        s.rebuild(None);
        let hall = s.find(0x400).unwrap();
        let lounge = s.find(0x401).unwrap();
        let at = s.groups[lounge].base.at;
        assert_eq!(s.nearest(at), Some(lounge));
        assert_eq!(s.groups[lounge].kind, s.groups[hall].kind);
        assert!(clearance(&s.groups[hall], s.placements[hall], &s.groups[lounge], s.placements[lounge]));
        let mut hidden = Hidden::default();
        let mut seen = Vec::new();
        let mut apply = |o: &Original, hide| seen.push((o.id, o.at, hide));
        s.placements[lounge] = STORED;
        hidden.update(&s, Some(1), &mut apply);
        s.placements[hall] = STORED;
        hidden.update(&s, Some(1), &mut apply);
        s.placements[lounge] = s.groups[lounge].base;
        hidden.update(&s, Some(1), &mut apply);
        hidden.update(&s, None, &mut apply);
        let other = s.groups[hall].base.at;
        assert_eq!(seen, [(0x401, at, true), (0x400, other, true), (0x401, at, false), (0x400, other, false)]);
        assert_eq!(occupied(&s, s.home, None), 0);
        assert!(render(&s, None).is_empty());
    }

    #[test]
    fn rotating_the_bench_keeps_the_bar_on_its_rack() {
        let p = Extra {
            model: mm3(super::super::GYM_PIECES[3]),
            at: [2., 3., 1.],
            heading: 0.,
            nosnap: false,
            tilt: 0.,
        };
        let bar = Extra {
            at: [2.03, 3.57, 1.86],
            nosnap: true,
            ..p
        };
        let g = Group::new(island::GYM, GYM + 3, None, vec![p, bar]);
        let dest = Placement {
            at: [14., 10., 5.],
            heading: 90.,
            stored: false,
        };
        let e = g.part(1, dest);
        assert!(super::super::dist(e.at, [13.43, 10.03, 5.86]) < 0.001);
        assert!(e.nosnap && !g.part(0, dest).nosnap && e.heading == 90.);
    }
    #[test]
    fn authored_tables_keep_lamps_and_clutter_through_rotation_and_storage() {
        for home in [0x5c9c_70e7, 0x2bfc_1c7d] {
            let room = super::super::table().iter().find(|r| r.home == Some(home)).unwrap();
            let mut scene = Scene { home, ..Default::default() };
            scene.rebuild(Some(room));
            for (kind, count) in [(3, 3), (6, 2), (15, 2)] {
                let i = scene.groups.iter().position(|g| g.kind == Some(kind)).unwrap();
                let g = &scene.groups[i];
                assert!(g.parts.len() >= count);
                let base = g.base;
                let child = g.parts[1];
                let [dx, dy, dz] = sub(child.at, base.at);
                let pose = Placement { at: [1., 2., 3.], heading: base.heading + 90., stored: false };
                let moved = g.part(1, pose);
                assert!(super::super::dist(moved.at, [1. - dy, 2. + dx, 3. + dz]) < 0.001);
                assert!(moved.nosnap);
                scene.placements[i] = STORED;
                assert!(render(&scene, None).iter().all(|p| p.1.0 != g.id));
                scene.placements[i] = base;
            }
            for &(model, at, _, _) in &room.props {
                if tabletop(model).is_some() {
                    assert!(base_kind(room, model, at).is_some());
                    assert_eq!(scene.groups.iter().flat_map(|g| &g.parts)
                        .filter(|p| p.model == model && p.at == at).count(), 1);
                }
            }
        }
    }
    #[test]
    fn paid_pack_groups_follow_the_fixture_id_without_duplicate_screens_or_perches() {
        let home = 0x5c9c_70e7;
        let room = super::super::table().iter().find(|r| r.home == Some(home)).unwrap();
        let extra = |model: &str, z| Extra {
            model: mm3(model), at: [1362.35, 1382.30, z], nosnap: true, heading: 0., tilt: 0.,
        };
        let stand = extra("prop_am_tv_stand_01a", 11.41);
        let screen = extra("prop_am_tv_04a", 11.86);
        let wardrobe = extra("prop_am_wardrobe_01a", 11.41);
        let fridge = extra("prop_am_fridge_01a", 11.41);
        let vending = extra("prop_am_gym_vending_machine_01a", 11.41);
        let bed = extra("prop_am_bed_double_02a", 11.41);
        let mut scene = Scene { home, ..Default::default() };
        for e in [screen, stand, wardrobe, fridge, vending, bed] {
            assert!(is_movable(home, e, 1, home));
            assert!(!is_movable(home, e, 0, home));
            assert!(!is_movable(home, e, 1, shopentry::BELVILLE));
            scene.raw.push((home, e, 1));
        }
        for model in ["prop_am_table_side_02a", "prop_am_door_res_04a_l", "mint_painting_low_02b"] {
            assert!(!is_movable(home, extra(model, 11.41), 1, home));
        }
        scene.rebuild(Some(room));
        let tv = &scene.groups[scene.find(fixture_id(stand)).unwrap()];
        assert_eq!(tv.parts, [stand, screen]);
        assert!(scene.find(fixture_id(screen)).is_none());
        assert!(scene.groups[scene.find(fixture_id(bed)).unwrap()].home_bed());
        scene.raw.reverse();
        scene.rebuild(Some(room));
        for e in [wardrobe, fridge, vending] {
            let i = scene.find(fixture_id(e)).unwrap();
            let g = &scene.groups[i];
            assert!(g.on_floor() && !g.bought() && !g.is_gym());
            let moved = Placement { at: room.at, heading: 90., stored: false };
            assert_eq!(room_pose(g.base, moved, scene.bounds, false), moved);
            assert_eq!(interaction_pose(e, Some(moved), scene.bounds), Some((room.at, 90.)));
            assert_eq!(interaction_pose(e, Some(STORED), scene.bounds), None);
            assert_eq!(interaction_pose(e, None, scene.bounds), Some((e.at, e.heading)));
            let outside = Placement { at: [0.; 3], ..moved };
            assert_eq!(room_pose(g.base, outside, scene.bounds, false), g.base);
            assert_eq!(interaction_pose(e, Some(outside), scene.bounds), Some((e.at, e.heading)));
            scene.placements[i] = STORED;
            assert!(render(&scene, None).iter().all(|p| p.1.0 != g.id));
        }
    }
    #[test]
    fn locked_fixtures_and_perches_stay_fixed() {
        for name in [
            "prop_am_wardrobe_01a",
            "prop_am_table_side_02a",
            "prop_am_drawers_unit_01b",
            "prop_am_bed_king_02a",
        ] {
            assert_eq!(portable(mm3(name)), None);
        }
        assert!(portable(mm3("veg_pot_snakeplant_int_02")).is_some());
    }
    #[test]
    fn island_gym_and_mansion_only_offer_local_items() {
        let station = Extra {
            model: mm3(super::super::GYM_PIECES[0]),
            at: GYM_CENTER,
            heading: 0.,
            nosnap: false,
            tilt: 0.,
        };
        let mut scene = Scene {
            home: island::KEY,
            villa: true,
            ..Default::default()
        };
        scene.groups.push(Group::from_plan(
            island::MANSION,
            VILLA,
            plan::DEFAULTS[0],
            plan::ORIGIN,
        ));
        scene
            .groups
            .push(Group::new(island::GYM, GYM, None, vec![station]));
        scene.placements = vec![STORED, scene.groups[1].base];
        assert_eq!(scene.nearest(plan::ORIGIN), Some(0));
        let terrace = [-7648., -5608., 4.47];
        assert!(flat(terrace, GYM_CENTER) < 6.8);
        assert_eq!(scene.indices(terrace).collect::<Vec<_>>(), vec![0]);
        assert_eq!(scene.indices(GYM_CENTER).collect::<Vec<_>>(), vec![1]);
        assert_eq!(scene.indices(plan::ORIGIN).collect::<Vec<_>>(), vec![0]);
    }
    #[test]
    fn editor_snap_retains_subgrid_movement_and_camera_axes() {
        let mut cursor = [0.; 3];
        let mut at = cursor;
        for _ in 0..5 {
            (cursor, at) = xform(cursor, [0., 1.], std::f32::consts::FRAC_PI_2, 0.016, true);
        }
        assert_eq!(at, [-0.25, 0., 0.]);
        assert_ne!(at, cursor);
        assert_eq!(xform(cursor, [0.; 2], 0., 0.016, false).1, cursor);
    }
    #[test]
    fn a_preview_reuses_the_original_group_and_never_occupies_two_slots() {
        let mut scene = Scene {
            home: island::KEY,
            villa: true,
            ..Default::default()
        };
        for (i, &p) in plan::DEFAULTS.iter().enumerate() {
            let g = Group::from_plan(island::MANSION, VILLA + i as u32, p, plan::ORIGIN);
            scene.placements.push(g.base);
            scene.groups.push(g);
        }
        let g = scene.groups[1].clone();
        let pose = Placement {
            heading: 45.,
            ..g.base
        };
        let draft = Draft {
            probes: Probes::default(),
            g,
            pose,
            cursor: pose.at,
            angle: pose.heading,
            lift: None,
            started: 0,
            snap: false,
            error: None,
            ready: false,
        };
        let parts = render(&scene, Some(&draft));
        assert_eq!(parts.len(), plan::MAX_SLOTS);
        assert_eq!(parts.iter().filter(|p| p.3).count(), 2);
        let plant = Group::catalog(island::KEY, 11);
        assert!(!has_space(&scene, &plant));
        scene.placements[10] = STORED;
        assert!(has_space(&scene, &plant));
        let player = add(plan::ORIGIN, [-4., -4., 1.02]);
        let p = pick_spot(&scene, &plant, player, 0., None);
        assert!(check(&scene, &plant, p, player, None).is_ok());
        assert_eq!(render(&scene, None).len(), 20);
    }
}
