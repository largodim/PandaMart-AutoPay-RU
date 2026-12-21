//! Staff (owner: "Npc servants"; the cruise ship's crew): people the mod
//! keeps at fixed posts while the player is near, each with a calm standing
//! scenario and maybe a service line. A home's housekeeper (every home but the
//! trailer: its Customize page, fixture group "staff"; room service in the
//! motels), the condo's cook and the penthouse's butler appear inside that home
//! (design\staff.txt, STAFF.md; guard engineer, 2026-12-12);
//! the cruise ship's crew (its "Crew" pack, design\cruise-ship.txt) while he is
//! near their posts in the docked ship. Made as the yachts' crew are
//! (shopyacht.rs: the Native module's ped task, inside the entity-table
//! guard), let go when he leaves; never saved as entities: the fixture flags
//! are the save.

use std::sync::Mutex;

use super::{Rooms, call, mm3, place, read, token_of, u64_at, unplace, with_program, TASK_PIN, TASK_UNPIN};
use crate::modaddr::Addr;

/// When a post is staffed: while he is in the home's room, or while he is
/// within NEAR_POST of it.
#[derive(Clone, Copy, PartialEq)]
enum When {
    InHome,
    Near,
}

struct Post {
    who: &'static str,
    /// The home (or ship) key whose fixture flags gate it, and those groups.
    home: u32,
    groups: &'static [&'static str],
    model: &'static str,
    /// x, y, the floor's height (her feet), heading in degrees (the game's:
    /// 0 north, 90 west; made with it in radians, the task's heading cell
    /// takes radians: given degrees, run 735's stood side-on; set again after).
    at: [f32; 4],
    when: When,
    /// The service line and what it says after (the fridge's Eat).
    line: Option<(&'static str, &'static str)>,
    /// Her idle at the post, a scenario type name (design\ANIMATIONS.md 6.2,
    /// the lead: by role; on the ship's decks the plain stand, dps_stand);
    /// not taken within 5 s, dps_stand. LARP_STAFF_IDLE=<who>:<name>,... (a
    /// test) gives another.
    scen: &'static str,
}

const CRUISE: u32 = 0x4352_5553;
const PENTHOUSE: u32 = 0x01c6_75fb;
const BUTLER: &str = "staff:butler";

/// Pets share the maker, ownership checks and ambient cleanup protection
/// with home staff. They retain their species' own idle and have no services.
#[path = "shoppetspots.rs"]
mod petspots;
#[path = "shoppetspace.rs"]
mod space;
pub(super) use space::PetSearch;
#[path = "shopetpassive.rs"]
mod passive;

pub(crate) fn pets_ready(image: usize) -> bool {
    passive::available(image) && space::available(image)
}

#[path = "shoppettrial.rs"]
mod trial;
use crate::shoppets;
const LARGE: Pet = Pet { name: "large pet", group: &["pet:large"], model: "" };


struct Pet {
    name: &'static str,
    group: &'static [&'static str],
    model: &'static str,
}

const CAT: Pet = Pet { name: "cat", group: &["pet:cat"], model: "crm_cat_feral_m_00" };
const DOG: Pet = Pet { name: "Labrador", group: &["pet:dog"], model: "crm_dog_retrieverlabrador_m_00" };
const MACAW: Pet = Pet { name: "macaw", group: &["pet:macaw"], model: "crb_parrot_macawblueyellow_m_00" };
const IGUANA: Pet = Pet { name: "iguana", group: &["pet:iguana"], model: "crr_iguana_green_m_00" };

const fn pet(home: u32, species: Pet, at: [f32; 4]) -> Post {
    Post { home, at, who: species.name, model: species.model, groups: species.group,
        when: When::InHome, line: None, scen: "" }
}

impl Post {
    fn is_pet(&self) -> bool {
        self.groups[0].starts_with("pet:")
    }

    fn pet_slot(&self) -> Option<usize> {
        match self.groups[0] {
            "pet:macaw" => Some(0),
            "pet:cat" => Some(1),
            "pet:dog" => Some(2),
            "pet:iguana" => Some(3),
            "pet:large" => Some(4),
            _ => None,
        }
    }

    fn variant(&self, slots: &[Option<usize>; 5]) -> Option<usize> {
        slots[self.pet_slot()?]
    }

    fn stand(&self) -> super::Extra {
        // Same table and floor snap as the living-room lamp in Vice Seven.
        let [x, y, floor, heading] = self.at;
        super::Extra { model: mm3("prop_am_table_side_02a"), at: [x, y, floor + 0.10],
            heading, nosnap: false, tilt: 0.0 }
    }

    /// Do not request the bird until this home's actual stand is in place.
    /// Height is relative to the placed table, including the game's ground snap.
    unsafe fn spawn_at(&self, image: usize, rooms: &Rooms) -> Option<[f32; 4]> {
        if self.groups != MACAW.group {
            return Some(self.at);
        }
        let stand = self.stand();
        let prop = rooms.props.iter().find(|p| p.extra == Some(self.home) && p.channel == 1
            && p.model == stand.model && p.at == stand.at && p.state == super::PropState::Made)?;
        let [a, b] = prop.entity;
        // SAFETY: only a live prop belonging to the current room, on its maker thread.
        unsafe {
            if call(image + DOES_EXIST, &[a, b])[0] & 255 == 0 { return None; }
            let [x, y, z] = unplace(&call(image + GET_COORDS, &[a, b, 1]));
            let top = super::dims(image, stand.model).map_or(0.62, |(_, hi)| hi[2]);
            let height = z + top;
            if !((height - self.at[2]) > 0.25 && (height - self.at[2]) < 1.2) { return None; }
            Some([x, y, height, self.at[3]])
        }
    }
}

pub(super) fn macaw_stands() -> impl Iterator<Item = (u32, super::Extra)> {
    POSTS.iter().filter(|p| p.groups == MACAW.group).map(|p| (p.home, p.stand()))
}

static POSTS: std::sync::LazyLock<Vec<Post>> = std::sync::LazyLock::new(|| {
    STAFF_POSTS.into_iter().chain(petspots::SPOTS).collect()
});

/// Key Lento House's housekeeper (runs 681-686), the cruise ship's crew
/// (design\cruise-ship.txt crew lines; inside the ship the formal servers in
/// white shirt and black tie, lead 2026-12-12: run 691's yacht crew steward
/// wore a polo and shorts), then every other home's staff from the designer's
/// design\staff.txt (each 2 m or more from every Hold Y line of its home; her
/// feet at the floor: the file's z less 0.67; revisions 2 and 3, R30, R31): no
/// staff in the trailer, a cook (the formal kitchen staff, run 733) in the condo
/// only (the penthouse's and the beach house's were dropped: a cook bought there
/// has no post, so nobody is made and the flag is left as it is).
const STAFF_POSTS: [Post; 20] = [
    // Key Lento House, revision 3 (R31): back inside at run 681's spot, facing east-north-east over the rug (at 30
    // the fridge's Eat took the Y in front of her, 736; on the porch she was outside the interior, 747).
    Post { who: "housekeeper", home: 0x2bfc_1c7d, groups: &["staff"], model: "s_f_x_aa_mansionstaffhousekeeper_00", at: [-2346.90, -5570.00, 3.43, 295.0], when: When::InHome, line: Some(("Hold Y   Have a meal", "You had a meal. Health restored.")) , scen: "stand_sweep_withpushbroom" },
    Post { who: "bartender", home: CRUISE, groups: &["ship:crew"], model: "cs_hotel_bartender", at: [417.36, -311.92, 39.76, 75.0], when: When::Near, line: Some(("Hold Y   Have a drink", "You had a drink. Health restored.")) , scen: "dps_stand" },
    Post { who: "steward", home: CRUISE, groups: &["ship:crew"], model: "s_m_x_aa_barstaffformal_00", at: [248.51, -264.53, 9.53, 255.0], when: When::Near, line: None , scen: "dps_stand" },
    Post { who: "receptionist", home: CRUISE, groups: &["ship:crew"], model: "s_f_x_aa_barstaffformal_00", at: [411.90, -308.57, 9.53, 255.0], when: When::Near, line: Some(("Hold Y   Have a coffee", "You had a coffee. Health restored.")) , scen: "dps_stand" },
    Post { who: "terrace housekeeper", home: CRUISE, groups: &["ship:crew", "ship:suite"], model: "s_f_x_aa_mansionstaffhousekeeper_00", at: [403.64, -316.00, 39.76, 255.0], when: When::Near, line: Some(("Hold Y   Have a meal", "You had a meal. Health restored.")) , scen: "dps_stand" },
    // Pegassi Penthouse: living room, between the kitchen and the south seating
    Post { who: "housekeeper", home: 0x01c6_75fb, groups: &["staff"], model: "s_f_x_aa_mansionstaffhousekeeper_00", at: [-17.30, -931.40, 183.37, 270.0], when: When::InHome, line: Some(("Hold Y   Have a meal", "You had a meal. Health restored.")) , scen: "stand_sweep_withpushbroom" },
    // Port Gellhorn Motel Room, revision 2: north-east corner, 3.9 m from the arrival (the Leave line reaches 2.5 m), facing the room
    Post { who: "housekeeper", home: 0x16aa_abe0, groups: &["staff"], model: "s_f_x_aa_mansionstaffhousekeeper_00", at: [-5366.95, 3489.15, 65.80, 130.0], when: When::InHome, line: Some(("Hold Y   Have a meal", "You had a meal. Health restored.")) , scen: "stand_sweep_withpushbroom" },
    // Port Gellhorn Motel Suite, revision 2: the same corner
    Post { who: "housekeeper", home: 0x85e7_36e9, groups: &["staff"], model: "s_f_x_aa_mansionstaffhousekeeper_00", at: [-5361.69, 3479.69, 65.80, 130.0], when: When::InHome, line: Some(("Hold Y   Have a meal", "You had a meal. Health restored.")) , scen: "stand_sweep_withpushbroom" },
    // Bayside Apartment: lounge, west side, facing the doorway from the hall
    Post { who: "housekeeper", home: 0x242f_09fb, groups: &["staff"], model: "s_f_x_aa_mansionstaffhousekeeper_00", at: [-470.60, 1241.60, 7.09, 170.0], when: When::InHome, line: Some(("Hold Y   Have a meal", "You had a meal. Health restored.")) , scen: "stand_sweep_withpushbroom" },
    // Watson Bay House: lounge, south of the armchairs, facing the arrival
    Post { who: "housekeeper", home: 0x398a_64a7, groups: &["staff"], model: "s_f_x_aa_mansionstaffhousekeeper_00", at: [-4578.20, -2928.60, 5.23, 145.0], when: When::InHome, line: Some(("Hold Y   Have a meal", "You had a meal. Health restored.")) , scen: "stand_sweep_withpushbroom" },
    // Vice Seven Condo, revision 2: bedroom's west side between the console and the bed's foot, facing along it
    Post { who: "housekeeper", home: 0x5c9c_70e7, groups: &["staff"], model: "s_f_x_aa_mansionstaffhousekeeper_00", at: [1360.25, 1379.25, 11.31, 200.0], when: When::InHome, line: Some(("Hold Y   Have a meal", "You had a meal. Health restored.")) , scen: "stand_sweep_withpushbroom" },
    // Vice Seven Condo, revision 2: back to the north counter, facing the kitchen floor south of the dining table
    // (Facing the stove and counter behind his place: facing the room he
    // wiped the air, run 887; the lead, 2026-12-13.)
    Post { who: "cook", home: 0x5c9c_70e7, groups: &["staff:cook"], model: "s_m_x_aa_kitchenstaffformal_00", at: [1356.60, 1384.95, 11.34, 30.0], when: When::InHome, line: Some(("Hold Y   Have a meal", "You had a meal. Health restored.")) , scen: "stand_clean_counter" },
    // Key Lento Beach House: lounge, north-east part, facing the arrival
    Post { who: "housekeeper", home: 0xcb30_8c9e, groups: &["staff"], model: "s_f_x_aa_mansionstaffhousekeeper_00", at: [-2321.20, -5521.80, 5.64, 180.0], when: When::InHome, line: Some(("Hold Y   Have a meal", "You had a meal. Health restored.")) , scen: "stand_sweep_withpushbroom" },
    // North of the stash in the gym, facing the arrival. Run 194's
    // pent_map_gymwest covers both his post and the floor in front.
    Post { who: "butler", home: PENTHOUSE, groups: &[BUTLER], model: "s_m_x_aa_barstaffformal_00", at: [-9.65, -963.02, 183.38, 240.0], when: When::InHome, line: Some(("Hold Y   Get ready", "You are ready.")), scen: "dps_stand" },
    // Belville, on the kitchen side of the breakfast bar.
    Post { who: "housekeeper", home: crate::shopentry::BELVILLE, groups: &["staff"], model: "s_f_x_aa_mansionstaffhousekeeper_00", at: [-1441.05, 2996.82, 14.24, 115.0], when: When::InHome, line: Some(("Hold Y   Have a meal", "You had a meal. Health restored.")) , scen: "stand_sweep_withpushbroom" },
    Post { who: "housekeeper", home: crate::shopentry::EAST_GRACE, groups: &["staff"], model: "s_f_x_aa_mansionstaffhousekeeper_00", at: [-1416.25, 2998.42, 13.84, 170.0], when: When::InHome, line: Some(("Hold Y   Have a meal", "You had a meal. Health restored.")) , scen: "stand_sweep_withpushbroom" },
    Post { who: "housekeeper", home: crate::shopentry::MOTOR_LODGE, groups: &["staff"], model: "s_f_x_aa_mansionstaffhousekeeper_00", at: [-5354.33, 3466.37, 65.80, 130.0], when: When::InHome, line: Some(("Hold Y   Have a meal", "You had a meal. Health restored.")) , scen: "stand_sweep_withpushbroom" },
    Post { who: "housekeeper", home: crate::shopentry::SKY_LOFT, groups: &["staff"], model: "s_f_x_aa_mansionstaffhousekeeper_00", at: [-1026.28, -1008.69, 35.51, 200.0], when: When::InHome, line: Some(("Hold Y   Have a meal", "You had a meal. Health restored.")) , scen: "stand_sweep_withpushbroom" },
    Post { who: "housekeeper", home: crate::shopentry::STAR_POINT, groups: &["staff"], model: "s_f_x_aa_mansionstaffhousekeeper_00", at: [-7441.73, 669.36, 2.67, 60.0], when: When::InHome, line: Some(("Hold Y   Have a meal", "You had a meal. Health restored.")), scen: "stand_sweep_withpushbroom" },
    Post { who: "housekeeper", home: crate::shopentry::CUBA_UPSTAIRS, groups: &["staff"], model: "s_f_x_aa_mansionstaffhousekeeper_00", at: [-1143.42, 205.54, 5.41, 190.0], when: When::InHome, line: Some(("Hold Y   Have a meal", "You had a meal. Health restored.")), scen: "stand_sweep_withpushbroom" },
];

/// A post near the player is staffed within this distance (flat) and height.
const NEAR_POST: f32 = 30.0;
const NEAR_POST_UP: f32 = 8.0;
/// A service line reaches this far (flat; run 694: at 1.8 m the terrace
/// housekeeper took the minibar's Y, 1.65 m from her).
const NEAR: f32 = 1.4;

/// mm3("System.Threading.Tasks.Task`1<RSGS.Core.Ped>").
const PED_TASK: u64 = 0x50c4_00f3_3d4a_0d55;
const CREATE_PED: Addr = Addr(0x4bc_8dc0);
const DELETE_PED: Addr = Addr(0x4bc_9280);
const DOES_EXIST: Addr = Addr(0x3c0_7510);
const GET_COORDS: Addr = Addr(0x3c0_9d00);
const SET_MISSION_ENTITY: Addr = Addr(0x3c1_2f00);
const BLOCK_EVENTS: Addr = Addr(0x4bd_5cb0);
const KEEP_TASK: Addr = Addr(0x4bd_95e0);
const FLEE_ATTRIBUTES: Addr = Addr(0x4bd_8d60);
pub(super) const SCENARIO_IN_PLACE: Addr = Addr(0x44c_85f0);
const INVINCIBLE: Addr = Addr(0x3c1_4370);
/// SET_ENTITY_HEADING (entity 2, degrees).
const SET_HEADING: Addr = Addr(0x3c1_3b80);

fn f(v: f32) -> u64 {
    u64::from(v.to_bits())
}

fn joaat(text: &str) -> u32 {
    let mut h: u32 = 0;
    for c in text.to_ascii_lowercase().bytes() {
        h = h.wrapping_add(u32::from(c));
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h.wrapping_add(h << 15)
}

/// Whether `home` has a post for fixture group `group` (a housekeeper's
/// "staff", a cook's "staff:cook"): the rooms list the group for that home and
/// its Customize page sells it.
pub(crate) fn has_place(home: u32, group: &str) -> bool {
    POSTS.iter().any(|p| p.when == When::InHome && p.home == home && p.groups.first() == Some(&group))
}

/// Whether a cook of `home` is hired: his is the meal, the housekeeper's line
/// is the tidy-up (STAFF.md).
pub(crate) fn cook_hired(home: u32) -> bool {
    has_place(home, "staff:cook") && super::has_fixture(home, "staff:cook")
}

/// A post's line and what it says after: a home's housekeeper tidies up
/// while the home's cook is hired.
fn line_of(post: usize) -> Option<(&'static str, &'static str)> {
    let p = POSTS.get(post)?;
    if p.when == When::InHome && p.groups.first() == Some(&"staff") && cook_hired(p.home) {
        return Some(("Hold Y   Tidy up", "The rooms are tidy."));
    }
    p.line
}

/// The same figures as the phone, read after the meal. Cash stays at each
/// business. If the books are busy the butler gives no estimate.
fn report(rows: &[(u32, bool, u32)]) -> Option<String> {
    let mut owned = rows.iter().filter(|(_, mine, _)| *mine).peekable();
    owned.peek()?;
    let total: i64 = owned.map(|(_, _, amount)| i64::from(*amount)).sum();
    Some(if total == 0 {
        "No takings to collect.".to_owned()
    } else {
        format!("{} to collect from your businesses.", crate::shopmoney::money(total))
    })
}

struct Staff {
    post: usize,
    variant: Option<usize>,
    watch: passive::Watch,
    failed: bool,
    same_room: bool,
    task: Option<(usize, [u64; 4], u64)>,
    entity: [u64; 2],
    set_up: bool,
    thread: u32,
    /// Service location for staff, reserved foot position for a pending or live pet.
    at: Option<[f32; 3]>,
    /// When she was set up, and whether her interior was checked (3 s on).
    set_at: u64,
    checked: bool,
    /// A failed pet creation can retry once after the room finishes streaming.
    retry_at: Option<u64>,
    /// Let go on the next tick to be made again.
    redo: bool,
    /// How often her idle was looked at (5: done).
    idle_checked: u8,
}

impl Staff {
    /// # Safety
    /// Only for a verified owned pet on the maker thread.
    unsafe fn remove_pet(&mut self, image: usize, id: usize) {
        self.failed = true;
        let old = self.entity;
        // SAFETY: retain only the original, revalidated handle for a retry.
        unsafe {
            call(image + DELETE_PED, &[self.entity.as_mut_ptr() as u64]);
            self.entity = if passive::live(image, old, mm3(shoppets::model(id))) { old } else { [0; 2] };
        }
    }
}

/// A post's idle (its `scen`, or LARP_STAFF_IDLE's for its role).
fn idle_of(p: &Post) -> String {
    if let Ok(v) = std::env::var("LARP_STAFF_IDLE") {
        if let Some(n) = v.split(',').filter_map(|t| t.split_once(':')).find(|(w, _)| w.trim() == p.who).map(|(_, n)| n.trim().to_owned()) {
            return n;
        }
    }
    p.scen.to_owned()
}

static STAFF: Mutex<Vec<Staff>> = Mutex::new(Vec::new());

/// IS_PED_USING_ANY_SCENARIO (ped 2, 0) and _GET_SCENARIO_TYPE_OF_POINT_PED_IS_USING
/// (ped 2) -> type (the rooms' scenario watch).
pub(super) const USING_SCENARIO: Addr = Addr(0x445_fc30);
const SCENARIO_TYPE_USED: Addr = Addr(0x445_f1e0);

/// The scenario sweep (design\ANIMATIONS.md 6.1): which, who, when it began,
/// the step and what was logged of it.
struct Sweep {
    names: Vec<String>,
    who: [u64; 2],
    start: u64,
    step: usize,
    logged: u8,
}
static SWEEP: Mutex<Option<Sweep>> = Mutex::new(None);
const SWEEP_STEP_MS: u64 = 7000;

/// LARP_STAFF_SCEN=<name>|<name>|...@w<s> (a test): the first person set up is
/// given each scenario in turn for 7 s (TASK_START_SCENARIO_IN_PLACE_HASH at
/// her post, as dps_stand); at 2.5 s and 6 s whether she uses one, its type,
/// her distance from the post and the script entity table; a frame at 6 s;
/// dps_stand again at the end.
///
/// # Safety
/// As `call`, on the maker thread.
unsafe fn sweep(image: usize, e: [u64; 2], p: &Post) {
    let Some(world) = larp_hle::settings::shop::world_ms() else { return };
    let mut g = SWEEP.lock().unwrap_or_else(|e| e.into_inner());
    if g.is_none() {
        let Some(v) = super::switch("LARP_STAFF_SCEN") else { return };
        let Some((list, at)) = v.rsplit_once('@') else { return };
        let Some(start) = at.trim().trim_start_matches('w').parse::<f64>().ok().map(|x| (x * 1000.0) as u64) else { return };
        *g = Some(Sweep { names: list.split('|').map(|n| n.trim().to_owned()).filter(|n| !n.is_empty()).collect(), who: e, start, step: usize::MAX, logged: 0 });
    }
    let Some(sw) = g.as_mut() else { return };
    if sw.who != e || world < sw.start || sw.step == usize::MAX - 1 {
        return;
    }
    let step = ((world - sw.start) / SWEEP_STEP_MS) as usize;
    let ms = (world - sw.start) % SWEEP_STEP_MS;
    // SAFETY: by contract, throughout.
    unsafe {
        if step >= sw.names.len() {
            call(image + SCENARIO_IN_PLACE, &[e[0], e[1], u64::from(joaat("dps_stand")), 0, 1, 0, f(-1.0), 0]);
            tracing::info!("staff scen: the sweep done; dps_stand again");
            sw.step = usize::MAX - 1;
            return;
        }
        let name = sw.names[step].clone();
        if step != sw.step {
            sw.step = step;
            sw.logged = 0;
            call(image + SET_HEADING, &[e[0], e[1], f(p.at[3])]);
            call(image + SCENARIO_IN_PLACE, &[e[0], e[1], u64::from(joaat(&name)), 0, 1, 0, f(-1.0), 0]);
            tracing::info!("staff scen {step}: {name} ({:#010x}) asked of the {}; script entity table {:?}", joaat(&name), p.who, super::script_pool(image));
        }
        for (mark, bit, frame) in [(2500u64, 1u8, false), (6000, 2, true)] {
            if ms >= mark && sw.logged & bit == 0 {
                sw.logged |= bit;
                let using = call(image + USING_SCENARIO, &[e[0], e[1], 0])[0] & 0xff;
                let ty = call(image + SCENARIO_TYPE_USED, &[e[0], e[1]])[0] as u32;
                let at = unplace(&call(image + GET_COORDS, &[e[0], e[1], 1]));
                let d = ((at[0] - p.at[0]).powi(2) + (at[1] - p.at[1]).powi(2)).sqrt();
                tracing::info!("staff scen {step}: {name} at {:.1} s: using {using}, type {ty:#010x}, {d:.2} m from the post; script entity table {:?}", mark as f32 / 1000.0, super::script_pool(image));
                if frame {
                    if let Some(dir) = std::env::var_os("LARP_CAPTURE") {
                        let dir = std::path::PathBuf::from(dir);
                        let tmp = dir.join("now.tmp");
                        if std::fs::write(&tmp, format!("ph-scen-{step:02}-{name}")).is_ok() {
                            let _ = std::fs::rename(&tmp, dir.join("now"));
                        }
                    }
                }
            }
        }
    }
}
/// Posts made again this visit (once: run 741, the condo's two made outside
/// his interior were not drawn).
static REMADE: Mutex<Vec<usize>> = Mutex::new(Vec::new());
/// The line held: the post whose service is due on the next maker tick.
static PRESSED: Mutex<Option<usize>> = Mutex::new(None);
/// The service's line, shown until then.
static NOTICE: Mutex<Option<(String, u64)>> = Mutex::new(None);

/// The nearest staffed post's line (shopyacht.rs's prompt source shows it):
/// distance, text, the post (None for a notice).
pub(crate) fn line(pos: [f32; 3]) -> Option<(f32, String, Option<usize>)> {
    if let Some((t, until)) = NOTICE.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        if crate::shop::now_ms() < *until {
            return Some((0.0, t.clone(), None));
        }
    }
    let staff = STAFF.lock().unwrap_or_else(|e| e.into_inner());
    staff
        .iter()
        .filter_map(|s| {
            let at = s.at?;
            let (text, _) = line_of(s.post)?;
            let d = ((at[0] - pos[0]).powi(2) + (at[1] - pos[1]).powi(2)).sqrt();
            (d < NEAR && (at[2] - pos[2]).abs() < 2.0).then(|| (d, text.to_owned(), Some(s.post)))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
}

/// Whether `e` is one of the staff made now (a private room's people
/// hiding leaves them: run 743).
pub(crate) fn is_staff(e: [u64; 2]) -> bool {
    e != [0; 2] && protected_by(&STAFF, |staff| staff.iter().any(|s| s.entity == e))
}

// Skip a candidate when its owner is updating or unavailable. Each
// lookup drops its guard before the next registry or a game call.
pub(super) fn protected_by<T>(registry: &Mutex<T>, contains: impl FnOnce(&T) -> bool) -> bool {
    registry.try_lock().map_or(true, |state| contains(&state))
}

/// A completed staff or crew task can supply a handle before the maker
/// claims mission ownership. Keep those actors out of ambient cleanup.
pub(super) fn is_mod_actor(ped: [u64; 2]) -> bool {
    super::rescue::is_medic(ped) || other_mod_actor(ped)
}

// Called by the response team while it holds its own registry lock.
pub(super) fn other_mod_actor(ped: [u64; 2]) -> bool {
    ped == [0; 2]
        || is_staff(ped)
        || super::guards::is_mod_actor(ped)
        || super::islandcouriers::is_courier(ped)
        || super::islandsecurity::is_guard(ped)
        || super::rides::is_mod_actor(ped)
        || super::dealer_truck::is_mod_actor(ped)
        || super::air::is_mod_actor(ped)
        || super::yacht::is_mod_actor(ped)
        || super::cruise::is_mod_actor(ped)
        || super::bribes::is_mod_actor(ped)
}

/// A post's line was held: its service on the next maker tick.
pub(crate) fn pressed(post: usize) {
    *PRESSED.lock().unwrap_or_else(|e| e.into_inner()) = Some(post);
}

/// The posts staffed now: their home's flags on, he in the home or near.
fn wanted(s: &Rooms, pos: [f32; 3], slots: &mut [Option<usize>;5]) -> Vec<usize> {
    let room_home = s.room.and_then(|i| s.table.get(i)).and_then(|r| r.home);
    let inside = room_home.filter(|&home| crate::shopentry::inside_home() == Some(home));
    let owned = inside.filter(|&home| crate::modsave::ready() && crate::shopentry::owned(home));
    if let Some(home) = owned { *slots = shoppets::current(home); }
    trial::choice(owned,slots);
    POSTS
        .iter()
        .enumerate()
        .filter(|(_, p)| match p.when {
            // Once he is inside, not while the door's room loads (run 741: the
            // condo's two made 0.6 s before it was entered were not drawn).
            When::InHome if p.is_pet() => owned == Some(p.home) && p.variant(slots).is_some(),
            When::InHome => inside == Some(p.home),
            When::Near => ((p.at[0] - pos[0]).powi(2) + (p.at[1] - pos[1]).powi(2)).sqrt() < NEAR_POST && (p.at[2] - pos[2]).abs() < NEAR_POST_UP,
        })
        .filter(|(_, p)| p.is_pet() || p.groups.iter().all(|g| super::has_fixture(p.home, g)) && (p.home != CRUISE || super::cruise::owned()))
        .map(|(i, _)| i)
        .collect()
}

/// On the rooms' maker thread, every tick: the wanted posts staffed (one
/// person asked a tick), the others let go.
///
/// # Safety
/// As `call`, on the maker thread.
pub(super) unsafe fn tick(image: usize, me: [u64; 2], s: &mut Rooms, now: u64) {
    let Some(maker) = s.maker else { return };
    // SAFETY: by contract, throughout.
    unsafe {
        let pos = unplace(&call(image + GET_COORDS, &[me[0], me[1], 1]));
        let mut slots = [None;5];
        let want = wanted(s, pos, &mut slots);
        if slots == [None; 5] { s.pet_search = PetSearch::default(); }
        let mut released = true;
        let mut staff = STAFF.lock().unwrap_or_else(|e| e.into_inner());
        // Let go: posts no longer wanted.
        let mut kept = Vec::new();
        for mut st in std::mem::take(&mut *staff) {
            // Let a pending pet request complete, even on a quick exit. The
            // next pass then deletes its handle instead of orphaning a pet.
            let p = &POSTS[st.post];
            if (want.contains(&st.post) && !st.redo && st.variant == p.variant(&slots)) || (st.task.is_some() && p.is_pet()) {
                kept.push(st);
                continue;
            }
            if let Some((_, holder, _)) = st.task.take() {
                let unpin: extern "win64" fn(*mut u64) = std::mem::transmute(image + TASK_UNPIN);
                let mut h = holder;
                unpin(h.as_mut_ptr());
            }
            let old = st.entity;
            if old != [0; 2] && match st.variant {
                Some(id) => passive::live(image, old, mm3(shoppets::model(id))),
                None => call(image + DOES_EXIST, &old)[0] & 255 != 0,
            } {
                call(image + SET_MISSION_ENTITY, &[old[0], old[1], 1, 1]);
                call(image + DELETE_PED, &[st.entity.as_mut_ptr() as u64]);
                if let Some(id) = st.variant
                    && passive::live(image, old, mm3(shoppets::model(id)))
                {
                    // Don't abandon a live pet or admit its replacement if
                    // the title deferred deletion to the following frame.
                    released = false;
                    st.entity = old;
                    st.redo = true;
                    kept.push(st);
                    continue;
                }
            }
            if st.variant != p.variant(&slots) {
                REMADE.lock().unwrap_or_else(|e|e.into_inner()).retain(|&i|i != st.post);
            }
            tracing::info!("staff: the {} let go", st.variant.map_or(p.who,shoppets::name));
        }
        *staff = kept;
        REMADE.lock().unwrap_or_else(|e| e.into_inner()).retain(|p| want.contains(p));
        // Polls, set-ups.
        for st in staff.iter_mut() {
            let p = &POSTS[st.post];
            let who = st.variant.map_or(p.who,shoppets::name);
            if let Some((task, holder, since)) = st.task {
                let Some(b) = read(task, 0x40) else { continue };
                let status = b.get(0x12).copied().unwrap_or(0);
                if status == 5 || status == 6 || status == 7 || now > since + 30_000 {
                    let e = [u64_at(&b, 0x28), u64_at(&b, 0x30)];
                    let unpin: extern "win64" fn(*mut u64) = std::mem::transmute(image + TASK_UNPIN);
                    let mut h = holder;
                    unpin(h.as_mut_ptr());
                    st.task = None;
                    if e[0] != 0 && call(image + DOES_EXIST, &[e[0], e[1]])[0] & 0xff != 0 {
                        st.entity = e;
                        tracing::info!("staff: the {} made after {} ms; script entity table {:?}", who, now - since, super::script_pool(image));
                    } else {
                        tracing::warn!("staff: the {} not made (status {status})", who);
                        // Only retry a completed request. A timed-out task could still
                        // produce a second animal. Share the once-per-visit retry limit.
                        if p.is_pet() && matches!(status, 5..=7) && e[0] == 0 {
                            let mut remade = REMADE.lock().unwrap_or_else(|e| e.into_inner());
                            if !remade.contains(&st.post) {
                                remade.push(st.post);
                                st.retry_at = Some(now + 2000);
                            }
                        }
                    }
                }
                if !p.is_pet() || st.task.is_some() {continue;}
            }
            if st.entity == [0; 2] {
                st.redo = st.retry_at.is_some_and(|retry| now >= retry);
                continue;
            }
            if let Some(id) = st.variant {
                if !passive::live(image, st.entity, mm3(shoppets::model(id))) {
                    tracing::warn!("home pet: {who} no longer a valid owned actor in {:08x}",p.home);
                    st.entity = [0;2];
                    st.failed = true;
                    continue;
                }
                // Protect the actor immediately, even when the player leaves
                // before an asynchronous request finishes.
                if st.failed || !st.watch.tick(image,me,st.entity,now,who) {
                    st.remove_pet(image, id);
                    continue;
                }
                if !want.contains(&st.post) || p.variant(&slots) != Some(id) {continue;}
            }
            if st.thread != maker.thread {
                call(image + SET_MISSION_ENTITY, &[st.entity[0], st.entity[1], 1, 1]);
                st.thread = maker.thread;
            }
            // 3 s on: in his interior? Made again once a visit if not.
            if st.set_up && !st.checked && now >= st.set_at + 3000 {
                st.checked = true;
                let e = st.entity;
                let (hers, his) = (call(image + super::GET_INTERIOR_FROM_ENTITY, &[e[0], e[1]])[0] as u32, call(image + super::GET_INTERIOR_FROM_ENTITY, &[me[0], me[1]])[0] as u32);
                if p.is_pet() {
                    st.same_room = hers == his && his != 0;
                    let at = unplace(&call(image + GET_COORDS, &[e[0], e[1], 1]));
                    tracing::info!("home pet: {} in {:08x} at ({:.2} {:.2} {:.2}) interior {hers:#x} player {his:#x}", who, p.home, at[0], at[1], at[2]);
                }
                let mut remade = REMADE.lock().unwrap_or_else(|e| e.into_inner());
                if p.when == When::InHome && his != 0 && hers != his && !remade.contains(&st.post) {
                    remade.push(st.post);
                    st.redo = true;
                    tracing::warn!("staff: the {} is in interior {hers:#x}, not his {his:#x}: made again", who);
                } else {
                    tracing::info!("staff: the {} is in interior {hers:#x} (his {his:#x})", who);
                }
            }
            if !st.set_up {
                st.set_up = true;
                st.set_at = now;
                let e = st.entity;
                call(image + SET_HEADING, &[e[0], e[1], f(p.at[3])]);
                if p.is_pet() {
                    let at = unplace(&call(image + GET_COORDS, &[e[0], e[1], 1]));
                    if let Some(foot) = &mut st.at {
                        foot[..2].copy_from_slice(&at[..2]);
                    }
                    tracing::info!("home pet: {} placed in {:08x} at ({:.2} {:.2} {:.2})", who, p.home, at[0], at[1], at[2]);
                    continue;
                }
                call(image + BLOCK_EVENTS, &[e[0], e[1], 1]);
                call(image + KEEP_TASK, &[e[0], e[1], 1]);
                call(image + FLEE_ATTRIBUTES, &[e[0], e[1], 0, 0]);
                call(image + INVINCIBLE, &[e[0], e[1], 1]);
                let idle = idle_of(p);
                call(image + SCENARIO_IN_PLACE, &[e[0], e[1], u64::from(joaat(&idle)), 0, 1, 0, f(-1.0), 0]);
                tracing::info!("staff: the {} idles with {idle}", who);
                let at = unplace(&call(image + GET_COORDS, &[e[0], e[1], 1]));
                st.at = Some([p.at[0], p.at[1], p.at[2] + 1.0]);
                tracing::info!("staff: the {} stands at ({:.2} {:.2} {:.2}) facing {:.0}", who, at[0], at[1], at[2], p.at[3]);
            }
            if p.is_pet() { continue; }
            // Her idle not taken: the plain stand. Looked at once a second from
            // 4 s to 8 s (a scenario reads "not in use" between its parts:
            // run 879's sweeping housekeeper, broom in hand, read 0 at 5 s).
            if st.set_up && st.idle_checked < 5 && now >= st.set_at + 4000 + 1000 * u64::from(st.idle_checked) {
                let idle = idle_of(p);
                let e = st.entity;
                if idle == "dps_stand" {
                    st.idle_checked = 5;
                } else if call(image + USING_SCENARIO, &[e[0], e[1], 0])[0] & 0xff != 0 {
                    st.idle_checked = 5;
                    tracing::info!("staff: the {} keeps {idle}", who);
                } else {
                    st.idle_checked += 1;
                    if st.idle_checked == 5 {
                        call(image + SCENARIO_IN_PLACE, &[e[0], e[1], u64::from(joaat("dps_stand")), 0, 1, 0, f(-1.0), 0]);
                        tracing::warn!("staff: the {} did not take {idle}; dps_stand", who);
                    }
                }
            }
            if st.set_up {
                sweep(image, st.entity, p);
            }
        }
        trial::record(&staff,slots[4],released);
        // A press can land a tick after the player leaves the room.
        if let Some(post) = PRESSED.lock().unwrap_or_else(|e| e.into_inner()).take() {
            if let Some((_, done)) = line_of(post).filter(|_| want.contains(&post)) {
                let (done, duration) = if POSTS[post].groups == [BUTLER] {
                    let present = staff.iter().any(|st| st.post == post && !st.redo && st.at.is_some_and(|a| {
                        (a[2] - pos[2]).abs() < 2.0 && (a[0] - pos[0]).hypot(a[1] - pos[1]) < NEAR
                    }));
                    if !present {
                        return;
                    }
                    if let Some(why) = super::gym_set_live() {
                        (why.to_owned(), 4000)
                    } else {
                        crate::shophome::get_ready(image, me);
                        let books = crate::business::phone_view(image).and_then(|rows| report(&rows));
                        (books.map_or_else(|| done.to_owned(), |text| format!("{done} {text}")), 6500)
                    }
                } else if done == "The rooms are tidy." {
                    (done.to_owned(), 4000)
                } else {
                    let _ = crate::shophome::meal(image, me);
                    (done.to_owned(), 4000)
                };
                tracing::info!("staff: the {}'s service: {done}", POSTS[post].who);
                *NOTICE.lock().unwrap_or_else(|e| e.into_inner()) = Some((done, now + duration));
            }
        }
        // Ask one missing person a tick, inside the guard.
        let Some((post, at)) = want.iter().find_map(|&i| {
            if staff.iter().any(|st| st.post == i) { return None; }
            let p = &POSTS[i];
            if !p.is_pet() { return Some((i, p.at)); }
            let id = p.variant(&slots)?;
            if !pets_ready(image) { return None; }
            let index = s.pet_search.candidate(p, id, now)?;
            // Every route, including switching animals and remakes, passes here.
            let at = space::check(image, me, s, &staff, p, id, index, now);
            if at.is_none() && index == 24 {
                tracing::info!("home pet: no clear spot for {} in {:08x}, retry later", shoppets::name(id), p.home);
            }
            at.map(|at| (i, at))
        }) else { return };
        let p = &POSTS[post];
        let variant = p.variant(&slots);
        let model = variant.map_or(p.model,shoppets::model);
        let Some((task, holder)) = ask(image, maker, mm3(model), at) else { return };
        if variant.is_some() { s.pet_search.placed(p); }
        staff.push(Staff { post, variant, watch: passive::Watch::default(), failed:false, same_room:false, task: Some((task, holder, now)), entity: [0; 2], set_up: false, thread: maker.thread, at: variant.map(|_| [at[0], at[1], at[2]]), set_at: 0, checked: false, retry_at: None, redo: false, idle_checked: 0 });
        tracing::info!("staff: the {} asked ({}) at ({:.2} {:.2} {:.2})", variant.map_or(p.who,shoppets::name), model, at[0], at[1], at[2]);
    }
}

/// Start one staff request at foot height, with a heading in degrees.
///
/// # Safety
/// On the maker thread. The caller must unpin a returned task exactly once.
pub(super) unsafe fn ask(image: usize, maker: super::Maker, model: u64, at: [f32; 4]) -> Option<(usize, [u64; 4])> {
    if !super::spawn_allowed(image) || image + TASK_PIN == 0 || image + TASK_UNPIN == 0 {
        return None;
    }
    let token = token_of(maker.native, PED_TASK)?;
    let q = place([at[0], at[1], at[2]]);
    // The task's heading cell takes radians (run 735).
    let cells = [model, q[0], q[1], f(at[3].to_radians()), 0, 1, 0, 0, 0, 1, 0, 0, u64::from(token)];
    unsafe {
        let mut holder = [0u64; 4];
        let task = with_program(image, maker.native, || {
            let t = call(image + CREATE_PED, &cells)[0] as usize;
            if t != 0 {
                let pin: extern "win64" fn(*mut u64, u64) = std::mem::transmute(image + TASK_PIN);
                pin(holder.as_mut_ptr(), t as u64);
            }
            t
        })
        .unwrap_or(0);
        if task == 0 || holder[0] as u32 == 0 {
            tracing::warn!("staff: model {model:#x} not asked (task {task:#x})");
            return None;
        }
        // As for bodyguards, only poll a Task<Ped> from the Native module.
        let header = super::read_u64(task).unwrap_or(0) as usize;
        if !(maker.native..maker.native.saturating_add(0x400_0000)).contains(&header) {
            let unpin: extern "win64" fn(*mut u64) = std::mem::transmute(image + TASK_UNPIN);
            unpin(holder.as_mut_ptr());
            tracing::warn!("staff: unexpected task type for model {model:#x}");
            return None;
        }
        Some((task, holder))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actor_checks_match_both_handle_cells_and_skip_busy_registries() {
        let registry = Mutex::new([[12u64, 34]]);
        assert!(protected_by(&registry, |actors| actors.contains(&[12, 34])));
        assert!(!protected_by(&registry, |actors| actors.contains(&[12, 99])));
        let _busy = registry.try_lock().unwrap();
        assert!(protected_by(&registry, |_| panic!("must skip busy registry")));
    }

    #[test]
    fn butler_reports_only_owned_takings_without_overflow() {
        assert_eq!(report(&[(1, false, 500)]), None);
        assert_eq!(report(&[(1, true, 0)]).as_deref(), Some("No takings to collect."));
        assert_eq!(report(&[(1, true, u32::MAX), (2, true, 1), (3, false, 400)]).as_deref(), Some("$4,294,967,296 to collect from your businesses."));
    }

    #[test]
    fn the_butler_is_clear_of_the_entrance_and_the_stash() {
        let posts: Vec<_> = POSTS.iter().filter(|p| p.groups == [BUTLER]).collect();
        assert_eq!(posts.len(), 1);
        let p = posts[0];
        assert_eq!(p.home, PENTHOUSE);
        let (s, c) = p.at[3].to_radians().sin_cos();
        for d in [0.0, 0.8, 1.2] {
            let (x, y) = (p.at[0] - s * d, p.at[1] + c * d);
            assert!((x + 6.43).hypot(y + 966.41) > 2.5);
            assert!((x + 11.0).hypot(y + 965.8) > 2.0);
            assert!((x + 11.0).hypot(y + 959.0) > 1.6);
        }
    }

    #[test]
    fn pet_spots_are_home_only_and_never_offer_human_interactions() {
        assert_eq!(macaw_stands().count(), 5);
        for p in POSTS.iter().filter(|p| p.is_pet()) {
            assert!(p.when == When::InHome && p.line.is_none() && p.scen.is_empty());
            assert!(p.at.iter().all(|v| v.is_finite()));
            assert!(crate::shopentry::WAYS.iter().any(|w| w.key == p.home && crate::shopentry::is_home(w)));
            for other in POSTS.iter().filter(|q| q.home == p.home && q.groups != p.groups) {
                let [x, y, z, _] = other.at;
                assert!((p.at[2] - z).abs() > 1.0 || (p.at[0] - x).hypot(p.at[1] - y) > 0.65,
                    "{} overlaps {} at {:08x}", p.who, other.who, p.home);
            }
        }
    }

    #[test]
    fn posts() {
        // Every post's groups are fixture groups; one post a group in a home
        // (the cruise ship's crew share theirs).
        for (i, p) in POSTS.iter().enumerate() {
            for g in p.groups {
                assert!(*g == "pet:large" || super::super::FIXTURE_GROUPS.contains(g), "{g}");
            }
            if p.when == When::InHome {
                assert!(!POSTS[i + 1..].iter().any(|q| q.home == p.home && q.groups == p.groups), "{} {:08x}", p.who, p.home);
            }
        }
        // design\staff.txt: a housekeeper in every home but the trailer, cooks
        // in the condo only (revision 3).
        let homes: Vec<u32> = POSTS.iter().filter(|p| p.when == When::InHome && p.groups == ["staff"]).map(|p| p.home).collect();
        assert_eq!(homes.len(), 14);
        assert!(has_place(crate::shopentry::BELVILLE, "staff"));
        assert!(!has_place(0x3bbf_01dd, "staff") && has_place(0x2bfc_1c7d, "staff") && !has_place(0x2bfc_1c7d, "fridge"));
        let cooks: Vec<u32> = POSTS.iter().filter(|p| p.groups == ["staff:cook"]).map(|p| p.home).collect();
        assert_eq!(cooks, [0x5c9c_70e7]);
        assert!(!has_place(0xcb30_8c9e, "staff:cook"));
        assert!(!has_place(0x01c6_75fb, "staff:cook"));
        // The cruise ship's crew are not a home's staff.
        assert!(!has_place(CRUISE, "ship:crew"));
    }
}
