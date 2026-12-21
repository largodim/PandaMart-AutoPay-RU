//! PandaMart's numbers that the player can change (owner, 2026-12-13: "a
//! config file that allows players to edit all the numbers, cost, drug sell
//! price etc"). One table, [`TABLE`], holds each number's key, default,
//! range and text. The parser and the default file are both made from it,
//! so the file and the code cannot differ.
//!
//! The file is `pandamart.ini` beside larp.exe (where the phone's photos are
//! looked for too), or the file `LARP_PANDAMART_INI` names (a test). It is
//! read once, at the first number asked for. No file: every number is the
//! built-in one and nothing is written. `larp pandamart-ini [path]` writes
//! the default file (never over an existing one).
//!
//! Each number is clamped to its range; a line that cannot be read (an
//! unknown key, a value that is not a number) is skipped with one log line
//! and the built-in number is used. Nothing here is saved: the mod's state
//! file keeps ownership and progress only, so a change applies from the next
//! start and never touches a save.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::OnceLock;

/// The file's name, beside larp.exe.
pub(crate) const FILE_NAME: &str = "pandamart.ini";

/// Highest price of anything: one charge is a u32 of dollars plus the $1
/// the title gives back (shopmoney.rs), and a normal save's bank holds about
/// $505,000, so this is far above any purchase that can be paid.
const MONEY: i64 = 1_000_000_000;
/// Highest takings or wage a day: an upgrade multiplies takings in u32.
const DAILY: i64 = 10_000_000;

/// One number the player can change.
pub(crate) struct Tunable {
    pub(crate) id: K,
    /// The section it is listed under in the file (the key alone finds it).
    pub(crate) section: &'static str,
    pub(crate) key: &'static str,
    pub(crate) default: f64,
    pub(crate) min: f64,
    pub(crate) max: f64,
    /// Digits after the point; 0: whole numbers only.
    pub(crate) decimals: u8,
    /// The unit, in the words the file uses.
    pub(crate) unit: &'static str,
    pub(crate) doc: &'static str,
}

macro_rules! tunables {
    ($($id:ident: $sec:literal $key:literal $def:literal [$min:tt, $max:tt] $dec:literal $unit:literal $doc:literal;)*) => {
        /// The numbers, by name (`K::LOOK_PRICE as usize` is its row in TABLE).
        #[allow(non_camel_case_types, clippy::upper_case_acronyms)]
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub(crate) enum K { $($id),* }
        pub(crate) static TABLE: &[Tunable] = &[$(Tunable { id: K::$id, section: $sec, key: $key, default: $def as f64, min: $min as f64, max: $max as f64, decimals: $dec, unit: $unit, doc: $doc }),*];
    };
}

/// The sections in the file's order, with the lines above their keys.
pub(crate) const SECTIONS: &[(&str, &str)] = &[
    ("vehicles", "Set each model to a price in whole dollars from 0 to 1000000000. Use 0 for free.\nReplace default with a number to override the game price or unsold_vehicle.\nFor Yakuruna and Dibnah, default uses the price in [yachts]."),
    ("homes", "Homes. The price of each home PandaMart sells."),
    ("garages", "Prices for all garages, Northern Airfield and the Vice Dock parking lot."),
    ("yachts", "Yachts, their crew and their deck furniture. Crew and deck prices are the same on both yachts."),
    ("cruise_ship", "The cruise ship and its upgrades."),
    (
        "fixtures",
        "Things for your homes and garages (Customize). A home's fixture price goes by the home's class:\n\
         budget = Leonida Keys Trailer, Port Gellhorn Motel Room, Motel Suite, Gellhorn Motor Lodge, Little Cuba Upstairs\n\
         mid = Key Lento House, Bayside Apartment, Watson Bay House, RASPUTIN's vacation home, East Grace House, Vice Seven Condo\n\
         upper = Key Lento Beach House, Star Point House\n\
         luxury = Pegassi Penthouse, Vice Seven Sky Loft.\n\
         0 makes it free.",
    ),
    ("staff", "House staff. The fee is taken once; there is no wage. 0 makes it free."),
    ("furniture", "Set item prices for Pandakea and the furniture editor. Use 0 for free."),
    ("pets", "Pay once per pet at each home. 0 makes it free. Cats and dogs are available at every home. Other pets require an upper or luxury home."),
    ("home_life", "Sleeping, eating, the shower and working out."),
    ("businesses", "Businesses: the price, the takings each in-game day before upgrades, and how long takings wait."),
    ("business_upgrades", "The three upgrades on each business's Upgrades page, and what they do."),
    ("operations", "The operations of the drug empire. One supply makes one unit of product."),
    ("operation_upgrades", "The three upgrades on each operation's Upgrades page, and what they do."),
    ("empire", "Sales, raids, the police and the equipment, staff and security of the operations."),
    ("bribes", "The Bribes tab: Clear wanted level, Police look away and Clear the road."),
    ("bodyguards", "Bodyguards: the fee to hire one, and the wage taken at midnight, in-game, each day."),
    ("insurance", "One-time cost of emergency medical extraction. Set to 0 for free coverage."),
];

tunables! {
    UNSOLD_VEHICLE: "vehicles" "unsold_vehicle" 5_400 [0, MONEY] 0 "dollars" "A vehicle the game never sells (helicopters, planes, service vehicles). Built in: the Sultan's price.";

    HOME_LEONIDA_KEYS_TRAILER: "homes" "leonida_keys_trailer" 45_000 [0, MONEY] 0 "dollars" "Leonida Keys Trailer.";
    HOME_PORT_GELLHORN_MOTEL_ROOM: "homes" "port_gellhorn_motel_room" 60_000 [0, MONEY] 0 "dollars" "Port Gellhorn Motel Room.";
    HOME_PORT_GELLHORN_MOTEL_SUITE: "homes" "port_gellhorn_motel_suite" 60_000 [0, MONEY] 0 "dollars" "Port Gellhorn Motel Suite.";
    HOME_BAYSIDE_APARTMENT: "homes" "bayside_apartment" 180_000 [0, MONEY] 0 "dollars" "Bayside Apartment.";
    HOME_KEY_LENTO_HOUSE: "homes" "key_lento_house" 350_000 [0, MONEY] 0 "dollars" "Key Lento House.";
    HOME_WATSON_BAY_HOUSE: "homes" "watson_bay_house" 400_000 [0, MONEY] 0 "dollars" "Watson Bay House.";
    HOME_BELVILLE_POOL_HOUSE: "homes" "belville_pool_house" 475_000 [0, MONEY] 0 "dollars" "RASPUTIN's vacation home.";
    HOME_EAST_GRACE: "homes" "east_grace" 395_000 [0, MONEY] 0 "dollars" "East Grace House.";
    HOME_MOTOR_LODGE: "homes" "motor_lodge" 35_000 [0, MONEY] 0 "dollars" "Gellhorn Motor Lodge.";
    HOME_STAR_POINT: "homes" "star_point_house" 1_650_000 [0, MONEY] 0 "dollars" "Star Point House.";
    HOME_CUBA_UPSTAIRS: "homes" "little_cuba_upstairs" 65_000 [0, MONEY] 0 "dollars" "Little Cuba Upstairs.";
    PRIVATE_ISLAND: "homes" "private_island" 8_500_000 [0, MONEY] 0 "dollars" "Panda Key Private Island.";
    ISLAND_MANSION: "homes" "island_mansion" 3_500_000 [0, MONEY] 0 "dollars" "Panda Key mansion.";
    ISLAND_HELIPAD: "homes" "island_helipad" 350_000 [0, MONEY] 0 "dollars" "Panda Key helipad.";
    ISLAND_DOCK: "homes" "island_dock" 250_000 [0, MONEY] 0 "dollars" "Panda Key private dock.";
    ISLAND_SECURITY: "homes" "island_security" 450_000 [0, MONEY] 0 "dollars" "Panda Key private security.";
    ISLAND_GYM: "homes" "island_gym" 150_000 [0, MONEY] 0 "dollars" "Panda Key gym.";
    HOME_SKY_LOFT: "homes" "sky_loft" 1_800_000 [0, MONEY] 0 "dollars" "Vice Seven Sky Loft.";
    HOME_KEY_LENTO_BEACH_HOUSE: "homes" "key_lento_beach_house" 650_000 [0, MONEY] 0 "dollars" "Key Lento Beach House.";
    HOME_VICE_SEVEN_CONDO: "homes" "vice_seven_condo" 850_000 [0, MONEY] 0 "dollars" "Vice Seven Condo.";
    HOME_PEGASSI_PENTHOUSE: "homes" "pegassi_penthouse" 2_500_000 [0, MONEY] 0 "dollars" "Pegassi Penthouse.";

    GARAGE_DEL_RIO_BOULEVARD: "garages" "del_rio_boulevard_garage" 25_000 [0, MONEY] 0 "dollars" "Del Rio Boulevard Garage.";
    GARAGE_11: "garages" "garage_11" 9_500 [0, MONEY] 0 "dollars" "Garage (11).";
    GARAGE_SCUTTLEBUTT_DRIVE: "garages" "scuttlebutt_drive_garage" 30_000 [0, MONEY] 0 "dollars" "Scuttlebutt Drive Garage.";
    GARAGE_SOUTHSIDE_STORAGE: "garages" "southside_storage" 8_000 [0, MONEY] 0 "dollars" "Southside Storage.";
    GARAGE_THOMPSON_COURT: "garages" "thompson_court_garage" 42_500 [0, MONEY] 0 "dollars" "Thompson Court Garage.";
    GARAGE_AIRFIELD: "garages" "northern_airfield" 1_500_000 [0, MONEY] 0 "dollars" "Northern Airfield and its aircraft hangar.";
    GARAGE_SHORE_COURT: "garages" "shore_court_garage" 45_000 [0, MONEY] 0 "dollars" "Shore Court Garage.";
    GARAGE_CALEDONIA_BOULEVARD: "garages" "caledonia_boulevard_garage" 25_000 [0, MONEY] 0 "dollars" "Caledonia Boulevard Garage.";
    GARAGE_NE_15TH_STREET: "garages" "ne_15th_street_garage" 15_000 [0, MONEY] 0 "dollars" "NE 15th Street Garage.";
    GARAGE_04: "garages" "garage_04" 30_000 [0, MONEY] 0 "dollars" "Garage (04).";
    GARAGE_BONITA_COURT: "garages" "bonita_court_garage" 42_500 [0, MONEY] 0 "dollars" "Bonita Court Garage.";
    GARAGE_ATLANTIC_COURT: "garages" "atlantic_court_garage" 50_000 [0, MONEY] 0 "dollars" "Atlantic Court Garage.";
    GARAGE_PARADISE: "garages" "paradise_garage" 5_300 [0, MONEY] 0 "dollars" "Paradise Garage.";
    GARAGE_MITCHEL_AUTO_CENTER: "garages" "mitchel_auto_center" 5_000 [0, MONEY] 0 "dollars" "Mitchel Auto Center.";
    GARAGE_VELA_ROTA_DRIVE: "garages" "vela_rota_drive_garage" 30_000 [0, MONEY] 0 "dollars" "Vela Rota Drive Garage.";
    GARAGE_STORE_N_BOLT: "garages" "store_n_bolt" 21_000 [0, MONEY] 0 "dollars" "Store n' Bolt.";
    GARAGE_MCCLANE: "garages" "mcclane_garage" 4_400 [0, MONEY] 0 "dollars" "McClane Garage.";
    GARAGE_PORT_GELLHORN_STATION: "garages" "port_gellhorn_station_garage" 5_000 [0, MONEY] 0 "dollars" "Port Gellhorn Station Garage.";
    GARAGE_WYATT_MOTORS: "garages" "wyatt_motors" 27_000 [0, MONEY] 0 "dollars" "Wyatt Motors.";
    GARAGE_24: "garages" "garage_24" 9_500 [0, MONEY] 0 "dollars" "Garage (24).";
    GARAGE_DOMESTIC_TIMBERS: "garages" "domestic_timbers_garage" 5_700 [0, MONEY] 0 "dollars" "Domestic Timbers Garage.";
    GARAGE_7TH_AVENUE: "garages" "7th_avenue_garage" 15_000 [0, MONEY] 0 "dollars" "7th Avenue Garage.";
    PARKING_LOT: "garages" "parking_lot" 1_500_000 [0, MONEY] 0 "dollars" "Vice Dock parking lot, 50 bays for street vehicles.";
    PARKING_LOT_EXPANSION: "garages" "parking_lot_expansion" 1_000_000 [0, MONEY] 0 "dollars" "Add 50 bays to the Vice Dock parking lot.";

    YACHT_YAKURUNA: "yachts" "yakuruna_yacht" 7_500_000 [0, MONEY] 0 "dollars" "The Yakuruna yacht.";
    YACHT_DIBNAH: "yachts" "dibnah_yacht" 6_000_000 [0, MONEY] 0 "dollars" "The Dibnah yacht.";
    YACHT_DECKHAND: "yachts" "yacht_deckhand" 40_000 [0, MONEY] 0 "dollars" "A deckhand for a yacht.";
    YACHT_BARTENDER: "yachts" "yacht_bartender" 60_000 [0, MONEY] 0 "dollars" "A bartender for a yacht.";
    YACHT_STEWARD: "yachts" "yacht_steward" 50_000 [0, MONEY] 0 "dollars" "A steward for a yacht.";
    YACHT_SUN_DECK: "yachts" "yacht_sun_deck" 30_000 [0, MONEY] 0 "dollars" "Sunbeds for a yacht's sun deck.";
    YACHT_DINING_TABLE: "yachts" "yacht_dining_table" 20_000 [0, MONEY] 0 "dollars" "A dining table for a yacht.";
    YACHT_LOUNGE_TABLE: "yachts" "yacht_lounge_table" 15_000 [0, MONEY] 0 "dollars" "A lounge table for a yacht.";

    CRUISE_SHIP: "cruise_ship" "cruise_ship" 15_000_000 [0, MONEY] 0 "dollars" "The cruise ship.";
    CRUISE_TERRACE: "cruise_ship" "cruise_owners_terrace" 1_500_000 [0, MONEY] 0 "dollars" "Owner's terrace.";
    CRUISE_GYM: "cruise_ship" "cruise_sun_deck_gym" 100_000 [0, MONEY] 0 "dollars" "Sun deck gym.";
    CRUISE_CREW: "cruise_ship" "cruise_crew" 750_000 [0, MONEY] 0 "dollars" "Crew.";
    CRUISE_SECURITY: "cruise_ship" "cruise_security" 2_000_000 [0, MONEY] 0 "dollars" "Private security.";
    CRUISE_PARTY: "cruise_ship" "cruise_party" 500_000 [0, MONEY] 0 "dollars" "Party boat.";
    CRUISE_STASH: "cruise_ship" "cruise_stash" 250_000 [0, MONEY] 0 "dollars" "Cash stashes.";

    FRIDGE_BUDGET: "fixtures" "fridge_budget" 1_200 [0, MONEY] 0 "dollars" "Fridge, budget home.";
    FRIDGE_MID: "fixtures" "fridge_mid" 1_800 [0, MONEY] 0 "dollars" "Fridge, mid home.";
    FRIDGE_UPPER: "fixtures" "fridge_upper" 2_500 [0, MONEY] 0 "dollars" "Fridge, upper home.";
    FRIDGE_LUXURY: "fixtures" "fridge_luxury" 2_500 [0, MONEY] 0 "dollars" "Fridge, luxury home.";
    SHOWER_BUDGET: "fixtures" "shower_budget" 1_200 [0, MONEY] 0 "dollars" "Shower, budget home.";
    SHOWER_MID: "fixtures" "shower_mid" 1_800 [0, MONEY] 0 "dollars" "Shower, mid home.";
    SHOWER_UPPER: "fixtures" "shower_upper" 2_500 [0, MONEY] 0 "dollars" "Shower, upper home.";
    SHOWER_LUXURY: "fixtures" "shower_luxury" 2_500 [0, MONEY] 0 "dollars" "Shower, luxury home.";
    KETTLEBELL_BUDGET: "fixtures" "kettlebell_budget" 900 [0, MONEY] 0 "dollars" "Kettlebell (35 lb), budget home.";
    KETTLEBELL_MID: "fixtures" "kettlebell_mid" 1_200 [0, MONEY] 0 "dollars" "Kettlebell (35 lb), mid home.";
    KETTLEBELL_UPPER: "fixtures" "kettlebell_upper" 1_500 [0, MONEY] 0 "dollars" "Kettlebell (35 lb), upper home.";
    KETTLEBELL_LUXURY: "fixtures" "kettlebell_luxury" 1_500 [0, MONEY] 0 "dollars" "Kettlebell (35 lb), luxury home.";
    KETTLEBELL2_BUDGET: "fixtures" "kettlebell_53lb_budget" 600 [0, MONEY] 0 "dollars" "53 lb kettlebell, budget home.";
    KETTLEBELL2_MID: "fixtures" "kettlebell_53lb_mid" 800 [0, MONEY] 0 "dollars" "53 lb kettlebell, mid home.";
    KETTLEBELL2_UPPER: "fixtures" "kettlebell_53lb_upper" 1_000 [0, MONEY] 0 "dollars" "53 lb kettlebell, upper home.";
    KETTLEBELL2_LUXURY: "fixtures" "kettlebell_53lb_luxury" 1_000 [0, MONEY] 0 "dollars" "53 lb kettlebell, luxury home.";
    TREADMILL_BUDGET: "fixtures" "treadmill_budget" 3_500 [0, MONEY] 0 "dollars" "Treadmill, budget home.";
    TREADMILL_MID: "fixtures" "treadmill_mid" 4_500 [0, MONEY] 0 "dollars" "Treadmill, mid home.";
    TREADMILL_UPPER: "fixtures" "treadmill_upper" 6_000 [0, MONEY] 0 "dollars" "Treadmill, upper home.";
    TREADMILL_LUXURY: "fixtures" "treadmill_luxury" 6_000 [0, MONEY] 0 "dollars" "Treadmill, luxury home.";
    BENCH_BUDGET: "fixtures" "bench_press_budget" 3_000 [0, MONEY] 0 "dollars" "Bench press, budget home.";
    BENCH_MID: "fixtures" "bench_press_mid" 3_000 [0, MONEY] 0 "dollars" "Bench press, mid home.";
    BENCH_UPPER: "fixtures" "bench_press_upper" 4_000 [0, MONEY] 0 "dollars" "Bench press, upper home.";
    BENCH_LUXURY: "fixtures" "bench_press_luxury" 4_000 [0, MONEY] 0 "dollars" "Bench press, luxury home.";
    SNACKS_BUDGET: "fixtures" "snack_machine_budget" 4_500 [0, MONEY] 0 "dollars" "Snack machine, budget home.";
    SNACKS_MID: "fixtures" "snack_machine_mid" 4_500 [0, MONEY] 0 "dollars" "Snack machine, mid home.";
    SNACKS_UPPER: "fixtures" "snack_machine_upper" 4_500 [0, MONEY] 0 "dollars" "Snack machine, upper home.";
    SNACKS_LUXURY: "fixtures" "snack_machine_luxury" 4_500 [0, MONEY] 0 "dollars" "Snack machine, luxury home.";
    TV_BUDGET: "fixtures" "tv_budget" 1_500 [0, MONEY] 0 "dollars" "TV, budget home.";
    TV_MID: "fixtures" "tv_mid" 2_200 [0, MONEY] 0 "dollars" "TV, mid home.";
    TV_UPPER: "fixtures" "tv_upper" 3_000 [0, MONEY] 0 "dollars" "TV, upper home.";
    TV_LUXURY: "fixtures" "tv_luxury" 3_000 [0, MONEY] 0 "dollars" "TV, luxury home.";
    WARDROBE_BUDGET: "fixtures" "wardrobe_budget" 1_000 [0, MONEY] 0 "dollars" "Wardrobe, budget home.";
    WARDROBE_MID: "fixtures" "wardrobe_mid" 1_500 [0, MONEY] 0 "dollars" "Wardrobe, mid home.";
    WARDROBE_UPPER: "fixtures" "wardrobe_upper" 2_000 [0, MONEY] 0 "dollars" "Wardrobe, upper home.";
    WARDROBE_LUXURY: "fixtures" "wardrobe_luxury" 3_000 [0, MONEY] 0 "dollars" "Wardrobe, luxury home.";
    GARAGE_SHELF: "fixtures" "garage_steel_shelf" 800 [0, MONEY] 0 "dollars" "Steel shelf, in a garage.";
    GARAGE_TOOLS: "fixtures" "garage_tool_cabinet" 1_200 [0, MONEY] 0 "dollars" "Tool cabinet, in a garage.";
    GARAGE_BENCH: "fixtures" "garage_bench_vice" 900 [0, MONEY] 0 "dollars" "Bench vice and grinder, in a garage.";

    HOUSEKEEPER_MID: "staff" "housekeeper_mid" 20_000 [0, MONEY] 0 "dollars" "Housekeeper in Key Lento House, Bayside Apartment, Watson Bay House, RASPUTIN's vacation home, East Grace House, Vice Seven Condo or Little Cuba Upstairs.";
    HOUSEKEEPER_UPPER: "staff" "housekeeper_upper" 30_000 [0, MONEY] 0 "dollars" "Housekeeper in Key Lento Beach House or Star Point House.";
    HOUSEKEEPER_LUXURY: "staff" "housekeeper_luxury" 40_000 [0, MONEY] 0 "dollars" "Housekeeper in Pegassi Penthouse or Vice Seven Sky Loft.";
    BUTLER: "staff" "butler" 50_000 [0, MONEY] 0 "dollars" "Butler in Pegassi Penthouse.";
    COOK: "staff" "cook" 30_000 [0, MONEY] 0 "dollars" "Cook in Vice Seven Condo.";
    ROOM_SERVICE: "staff" "room_service" 5_000 [0, MONEY] 0 "dollars" "Room service in Port Gellhorn Motel Room, Motel Suite or Gellhorn Motor Lodge.";

    FURNITURE_SOFA: "furniture" "furniture_sofa" 899 [0, MONEY] 0 "dollars" "Sofa.";
    FURNITURE_YACHT_SOFA: "furniture" "furniture_yacht_sofa" 3_499 [0, MONEY] 0 "dollars" "Yacht sofa.";
    FURNITURE_WOODEN_CHAIR: "furniture" "furniture_wooden_chair" 79 [0, MONEY] 0 "dollars" "Wooden chair.";
    FURNITURE_COFFEE_TABLE: "furniture" "furniture_coffee_table" 179 [0, MONEY] 0 "dollars" "Coffee table.";
    FURNITURE_NARROW_TABLE: "furniture" "furniture_narrow_table" 129 [0, MONEY] 0 "dollars" "Narrow table.";
    FURNITURE_ROUND_TABLE: "furniture" "furniture_round_table" 249 [0, MONEY] 0 "dollars" "Square table.";
    FURNITURE_SIDE_TABLE: "furniture" "furniture_side_table" 49 [0, MONEY] 0 "dollars" "Side table.";
    FURNITURE_BEDSIDE_LAMP: "furniture" "furniture_bedside_lamp" 99 [0, MONEY] 0 "dollars" "Night light set.";
    FURNITURE_FLOOR_LAMP: "furniture" "furniture_floor_lamp" 89 [0, MONEY] 0 "dollars" "Floor lamp.";
    FURNITURE_TV_AND_STAND: "furniture" "furniture_tv_and_stand" 1_299 [0, MONEY] 0 "dollars" "TV and stand.";
    FURNITURE_LARGE_PLANTER: "furniture" "furniture_large_planter" 299 [0, MONEY] 0 "dollars" "Large planter.";
    FURNITURE_SNAKE_PLANT: "furniture" "furniture_snake_plant" 125 [0, MONEY] 0 "dollars" "Snake plant.";
    FURNITURE_KING_BED: "furniture" "furniture_king_bed" 1_499 [0, MONEY] 0 "dollars" "King bed.";
    FURNITURE_DOUBLE_BED: "furniture" "furniture_double_bed" 699 [0, MONEY] 0 "dollars" "Double bed.";
    FURNITURE_WARDROBE: "furniture" "furniture_wardrobe" 599 [0, MONEY] 0 "dollars" "Wardrobe.";
    FURNITURE_DRAWERS: "furniture" "furniture_drawers" 199 [0, MONEY] 0 "dollars" "Drawers.";
    FURNITURE_STRIPED_RUG: "furniture" "furniture_striped_rug" 249 [0, MONEY] 0 "dollars" "Striped rug.";
    FURNITURE_SQUARE_RUG: "furniture" "furniture_square_rug" 79 [0, MONEY] 0 "dollars" "Round rug.";
    FURNITURE_SUNBED: "furniture" "furniture_sunbed" 349 [0, MONEY] 0 "dollars" "Sunbed.";
    FURNITURE_HOT_TUB: "furniture" "furniture_hot_tub" 8_999 [0, MONEY] 0 "dollars" "Hot tub.";
    FURNITURE_CLUB_ARMCHAIR: "furniture" "furniture_club_armchair" 349 [0, MONEY] 0 "dollars" "Club armchair.";
    FURNITURE_WICKER_CHAIR: "furniture" "furniture_wicker_chair" 129 [0, MONEY] 0 "dollars" "Wicker chair.";
    FURNITURE_SLAT_CHAIR: "furniture" "furniture_slat_chair" 59 [0, MONEY] 0 "dollars" "Lyre chair.";
    FURNITURE_STEEL_CHAIR: "furniture" "furniture_steel_chair" 69 [0, MONEY] 0 "dollars" "Steel chair.";
    FURNITURE_ROCKING_CHAIR: "furniture" "furniture_rocking_chair" 199 [0, MONEY] 0 "dollars" "Rocking chair.";
    FURNITURE_LEATHER_CHAIR: "furniture" "furniture_leather_chair" 499 [0, MONEY] 0 "dollars" "Leather chair.";
    FURNITURE_GAMING_CHAIR: "furniture" "furniture_gaming_chair" 249 [0, MONEY] 0 "dollars" "Gaming chair.";
    FURNITURE_BAR_STOOL: "furniture" "furniture_bar_stool" 89 [0, MONEY] 0 "dollars" "Woven stool.";
    FURNITURE_LOVESEAT: "furniture" "furniture_loveseat" 649 [0, MONEY] 0 "dollars" "Loveseat.";
    FURNITURE_DEEP_SOFA: "furniture" "furniture_deep_sofa" 1_099 [0, MONEY] 0 "dollars" "Deep sofa.";
    FURNITURE_MODERN_SOFA: "furniture" "furniture_modern_sofa" 1_299 [0, MONEY] 0 "dollars" "Modern sofa.";
    FURNITURE_READING_SEAT: "furniture" "furniture_reading_seat" 399 [0, MONEY] 0 "dollars" "Reading seat.";
    FURNITURE_FOOTSTOOL: "furniture" "furniture_footstool" 79 [0, MONEY] 0 "dollars" "Petal ottoman.";
    FURNITURE_HALL_BENCH: "furniture" "furniture_hall_bench" 179 [0, MONEY] 0 "dollars" "Hall bench.";
    FURNITURE_WOODEN_BENCH: "furniture" "furniture_wooden_bench" 149 [0, MONEY] 0 "dollars" "Wooden bench.";
    FURNITURE_FOLDING_CHAIR: "furniture" "furniture_folding_chair" 29 [0, MONEY] 0 "dollars" "Folding chair.";
    FURNITURE_DINING_TABLE: "furniture" "furniture_dining_table" 399 [0, MONEY] 0 "dollars" "Linen table.";
    FURNITURE_FAMILY_TABLE: "furniture" "furniture_family_table" 549 [0, MONEY] 0 "dollars" "Bistro table.";
    FURNITURE_LOUIS_CONSOLE: "furniture" "furniture_louis_console" 749 [0, MONEY] 0 "dollars" "Gilded console.";
    FURNITURE_CAFE_TABLE: "furniture" "furniture_cafe_table" 149 [0, MONEY] 0 "dollars" "Cafe table.";
    FURNITURE_CARVED_TABLE: "furniture" "furniture_carved_table" 899 [0, MONEY] 0 "dollars" "Carved table.";
    FURNITURE_GLASS_TABLE: "furniture" "furniture_glass_table" 349 [0, MONEY] 0 "dollars" "Glass table.";
    FURNITURE_PETITE_TABLE: "furniture" "furniture_petite_table" 39 [0, MONEY] 0 "dollars" "Round side table.";
    FURNITURE_LOW_TABLE: "furniture" "furniture_low_table" 159 [0, MONEY] 0 "dollars" "Low table.";
    FURNITURE_WRITING_DESK: "furniture" "furniture_writing_desk" 199 [0, MONEY] 0 "dollars" "Writing desk.";
    FURNITURE_METAL_DESK: "furniture" "furniture_metal_desk" 229 [0, MONEY] 0 "dollars" "Metal desk.";
    FURNITURE_OFFICE_DESK: "furniture" "furniture_office_desk" 329 [0, MONEY] 0 "dollars" "Corner desk.";
    FURNITURE_OFFICE_CHAIR: "furniture" "furniture_office_chair" 129 [0, MONEY] 0 "dollars" "Office chair.";
    FURNITURE_EXECUTIVE_CHAIR: "furniture" "furniture_executive_chair" 349 [0, MONEY] 0 "dollars" "Executive chair.";
    FURNITURE_OFFICE_CABINET: "furniture" "furniture_office_cabinet" 249 [0, MONEY] 0 "dollars" "Office cart.";
    FURNITURE_FILING_CABINET: "furniture" "furniture_filing_cabinet" 149 [0, MONEY] 0 "dollars" "Filing cabinet.";
    FURNITURE_PAPER_BASKET: "furniture" "furniture_paper_basket" 9 [0, MONEY] 0 "dollars" "Paper basket.";
    FURNITURE_BOOKCASE: "furniture" "furniture_bookcase" 149 [0, MONEY] 0 "dollars" "Bookcase.";
    FURNITURE_CUBE_SHELVES: "furniture" "furniture_cube_shelves" 179 [0, MONEY] 0 "dollars" "Cube shelves.";
    FURNITURE_BAMBOO_SHELVES: "furniture" "furniture_bamboo_shelves" 139 [0, MONEY] 0 "dollars" "Bamboo shelves.";
    FURNITURE_METAL_SHELVES: "furniture" "furniture_metal_shelves" 119 [0, MONEY] 0 "dollars" "Metal shelves.";
    FURNITURE_STORAGE_RACK: "furniture" "furniture_storage_rack" 169 [0, MONEY] 0 "dollars" "Storage rack.";
    FURNITURE_OAK_SHELVES: "furniture" "furniture_oak_shelves" 329 [0, MONEY] 0 "dollars" "Oak shelves.";
    FURNITURE_DRINKS_CABINET: "furniture" "furniture_drinks_cabinet" 549 [0, MONEY] 0 "dollars" "Drinks cabinet.";
    FURNITURE_DISPLAY_CASE: "furniture" "furniture_display_case" 399 [0, MONEY] 0 "dollars" "Display case.";
    FURNITURE_TWIN_BED: "furniture" "furniture_twin_bed" 399 [0, MONEY] 0 "dollars" "Twin bed.";
    FURNITURE_LOW_QUEEN_BED: "furniture" "furniture_low_queen_bed" 799 [0, MONEY] 0 "dollars" "Low queen bed.";
    FURNITURE_QUEEN_BED: "furniture" "furniture_queen_bed" 999 [0, MONEY] 0 "dollars" "Queen bed.";
    FURNITURE_FOLDING_BED: "furniture" "furniture_folding_bed" 189 [0, MONEY] 0 "dollars" "Folding bed.";
    FURNITURE_CRIB: "furniture" "furniture_crib" 249 [0, MONEY] 0 "dollars" "Crib.";
    FURNITURE_CHEST_OF_DRAWERS: "furniture" "furniture_chest_of_drawers" 329 [0, MONEY] 0 "dollars" "Nightstand.";
    FURNITURE_VANITY_TABLE: "furniture" "furniture_vanity_table" 399 [0, MONEY] 0 "dollars" "Vanity table.";
    FURNITURE_COAT_STAND: "furniture" "furniture_coat_stand" 69 [0, MONEY] 0 "dollars" "Coat stand.";
    FURNITURE_REFRIGERATOR: "furniture" "furniture_refrigerator" 999 [0, MONEY] 0 "dollars" "Refrigerator.";
    FURNITURE_MINI_FRIDGE: "furniture" "furniture_mini_fridge" 219 [0, MONEY] 0 "dollars" "Mini fridge.";
    FURNITURE_CHEST_FREEZER: "furniture" "furniture_chest_freezer" 449 [0, MONEY] 0 "dollars" "Chest freezer.";
    FURNITURE_KITCHEN_RANGE: "furniture" "furniture_kitchen_range" 899 [0, MONEY] 0 "dollars" "Kitchen range.";
    FURNITURE_ELECTRIC_STOVE: "furniture" "furniture_electric_stove" 699 [0, MONEY] 0 "dollars" "Portable stovetop.";
    FURNITURE_MICROWAVE: "furniture" "furniture_microwave" 129 [0, MONEY] 0 "dollars" "Microwave.";
    FURNITURE_TOASTER: "furniture" "furniture_toaster" 39 [0, MONEY] 0 "dollars" "Toaster.";
    FURNITURE_COFFEE_MAKER: "furniture" "furniture_coffee_maker" 149 [0, MONEY] 0 "dollars" "Coffee maker.";
    FURNITURE_CLOTHES_DRYER: "furniture" "furniture_clothes_dryer" 649 [0, MONEY] 0 "dollars" "Clothes dryer.";
    FURNITURE_WASHING_MACHINE: "furniture" "furniture_washing_machine" 749 [0, MONEY] 0 "dollars" "Washing machine.";
    FURNITURE_INDOOR_BIN: "furniture" "furniture_indoor_bin" 29 [0, MONEY] 0 "dollars" "Indoor bin.";
    FURNITURE_RECYCLING_BIN: "furniture" "furniture_recycling_bin" 69 [0, MONEY] 0 "dollars" "Recycling bin.";
    FURNITURE_VACUUM_CLEANER: "furniture" "furniture_vacuum_cleaner" 169 [0, MONEY] 0 "dollars" "Vacuum cleaner.";
    FURNITURE_TOWER_FAN: "furniture" "furniture_tower_fan" 99 [0, MONEY] 0 "dollars" "Tower fan.";
    FURNITURE_PEDESTAL_FAN: "furniture" "furniture_pedestal_fan" 59 [0, MONEY] 0 "dollars" "Pedestal fan.";
    FURNITURE_FLOOR_FAN: "furniture" "furniture_floor_fan" 49 [0, MONEY] 0 "dollars" "Floor fan.";
    FURNITURE_HI_FI_SPEAKER: "furniture" "furniture_hi_fi_speaker" 349 [0, MONEY] 0 "dollars" "Hi-fi speaker.";
    FURNITURE_SPEAKER_DOCK: "furniture" "furniture_speaker_dock" 99 [0, MONEY] 0 "dollars" "Speaker dock.";
    FURNITURE_RECORD_PLAYER: "furniture" "furniture_record_player" 249 [0, MONEY] 0 "dollars" "Record player.";
    FURNITURE_STEREO: "furniture" "furniture_stereo" 299 [0, MONEY] 0 "dollars" "Boombox.";
    FURNITURE_GUITAR_AMP: "furniture" "furniture_guitar_amp" 449 [0, MONEY] 0 "dollars" "Guitar amp.";
    FURNITURE_JUKEBOX: "furniture" "furniture_jukebox" 2_999 [0, MONEY] 0 "dollars" "Jukebox.";
    FURNITURE_ARCADE_CABINET: "furniture" "furniture_arcade_cabinet" 1_799 [0, MONEY] 0 "dollars" "Arcade cabinet.";
    FURNITURE_PING_PONG_TABLE: "furniture" "furniture_ping_pong_table" 549 [0, MONEY] 0 "dollars" "Ping pong table.";
    FURNITURE_BARBECUE: "furniture" "furniture_barbecue" 499 [0, MONEY] 0 "dollars" "Barbecue.";
    FURNITURE_SMOKER: "furniture" "furniture_smoker" 849 [0, MONEY] 0 "dollars" "Smoker.";
    FURNITURE_GARDEN_BENCH: "furniture" "furniture_garden_bench" 249 [0, MONEY] 0 "dollars" "Garden bench.";
    FURNITURE_PICNIC_TABLE: "furniture" "furniture_picnic_table" 349 [0, MONEY] 0 "dollars" "Picnic table.";
    FURNITURE_WICKER_TABLE: "furniture" "furniture_wicker_table" 199 [0, MONEY] 0 "dollars" "Wicker table.";
    FURNITURE_CAMPING_CHAIR: "furniture" "furniture_camping_chair" 49 [0, MONEY] 0 "dollars" "Camping chair.";
    FURNITURE_LAWN_FLAMINGO: "furniture" "furniture_lawn_flamingo" 19 [0, MONEY] 0 "dollars" "Lawn flamingo.";
    FURNITURE_GARDEN_FOUNTAIN: "furniture" "furniture_garden_fountain" 1_499 [0, MONEY] 0 "dollars" "Garden fountain.";
    FURNITURE_PAPER_LAMP: "furniture" "furniture_paper_lamp" 39 [0, MONEY] 0 "dollars" "Slatted lamp.";
    FURNITURE_GLOBE_LAMP: "furniture" "furniture_globe_lamp" 49 [0, MONEY] 0 "dollars" "Globe lamp.";
    FURNITURE_TABLE_LAMP: "furniture" "furniture_table_lamp" 59 [0, MONEY] 0 "dollars" "Table lamp.";
    FURNITURE_GLASS_VASE: "furniture" "furniture_glass_vase" 29 [0, MONEY] 0 "dollars" "Ribbed vase.";
    FURNITURE_BAMBOO_VASE: "furniture" "furniture_bamboo_vase" 49 [0, MONEY] 0 "dollars" "Bamboo vase.";
    FURNITURE_BOOK_STACK: "furniture" "furniture_book_stack" 19 [0, MONEY] 0 "dollars" "Book stack.";
    FURNITURE_FRUIT_BOWL: "furniture" "furniture_fruit_bowl" 25 [0, MONEY] 0 "dollars" "Fruit bowl.";
    FURNITURE_FLOWER_BOUQUET: "furniture" "furniture_flower_bouquet" 39 [0, MONEY] 0 "dollars" "Flower bouquet.";
    FURNITURE_STUDIO_DRUM_KIT: "furniture" "furniture_studio_drum_kit" 899 [0, MONEY] 0 "dollars" "Studio drum kit.";
    FURNITURE_DJ_BOOTH: "furniture" "furniture_dj_booth" 1_499 [0, MONEY] 0 "dollars" "DJ booth.";
    FURNITURE_HUNTING_ARCADE: "furniture" "furniture_hunting_arcade" 1_299 [0, MONEY] 0 "dollars" "Hunting arcade.";
    FURNITURE_CHECKERS_TABLE: "furniture" "furniture_checkers_table" 189 [0, MONEY] 0 "dollars" "Checkers table.";
    FURNITURE_CONGA_DRUM: "furniture" "furniture_conga_drum" 249 [0, MONEY] 0 "dollars" "Conga drum.";
    FURNITURE_TABLETOP_ARCADE: "furniture" "furniture_tabletop_arcade" 149 [0, MONEY] 0 "dollars" "Tabletop arcade.";
    FURNITURE_TOUR_AMPLIFIER: "furniture" "furniture_tour_amplifier" 349 [0, MONEY] 0 "dollars" "Tour amplifier.";
    FURNITURE_BAMBOO_SOFA: "furniture" "furniture_bamboo_sofa" 999 [0, MONEY] 0 "dollars" "Bamboo sofa.";
    FURNITURE_RATTAN_LOVESEAT: "furniture" "furniture_rattan_loveseat" 599 [0, MONEY] 0 "dollars" "Rattan loveseat.";
    FURNITURE_HARBOR_ARMCHAIR: "furniture" "furniture_harbor_armchair" 449 [0, MONEY] 0 "dollars" "Harbor armchair.";
    FURNITURE_LAGOON_ARMCHAIR: "furniture" "furniture_lagoon_armchair" 499 [0, MONEY] 0 "dollars" "Lagoon armchair.";
    FURNITURE_BAY_ARMCHAIR: "furniture" "furniture_bay_armchair" 399 [0, MONEY] 0 "dollars" "Bay armchair.";
    FURNITURE_CLUB_CHAIR: "furniture" "furniture_club_chair" 349 [0, MONEY] 0 "dollars" "Club chair.";
    FURNITURE_FOUR_SEAT_SOFA: "furniture" "furniture_four_seat_sofa" 1_699 [0, MONEY] 0 "dollars" "Four-seat sofa.";
    FURNITURE_SUNSET_SOFA: "furniture" "furniture_sunset_sofa" 1_199 [0, MONEY] 0 "dollars" "Sunset sofa.";
    FURNITURE_PALM_LAMP: "furniture" "furniture_palm_lamp" 169 [0, MONEY] 0 "dollars" "Palm lamp.";
    FURNITURE_TOWER_LIGHT: "furniture" "furniture_tower_light" 119 [0, MONEY] 0 "dollars" "Tower light.";
    FURNITURE_UPLIGHTER: "furniture" "furniture_uplighter" 89 [0, MONEY] 0 "dollars" "Uplighter.";
    FURNITURE_LAVA_LAMP: "furniture" "furniture_lava_lamp" 39 [0, MONEY] 0 "dollars" "Lava lamp.";
    FURNITURE_BANKER_LAMP: "furniture" "furniture_banker_lamp" 59 [0, MONEY] 0 "dollars" "Banker lamp.";
    FURNITURE_SALT_LAMP: "furniture" "furniture_salt_lamp" 29 [0, MONEY] 0 "dollars" "Salt lamp.";
    FURNITURE_CUBE_LIGHT: "furniture" "furniture_cube_light" 39 [0, MONEY] 0 "dollars" "Cube light.";
    FURNITURE_DECK_CHAIR: "furniture" "furniture_deck_chair" 129 [0, MONEY] 0 "dollars" "Deck chair.";
    FURNITURE_PATIO_CHAIR: "furniture" "furniture_patio_chair" 89 [0, MONEY] 0 "dollars" "Patio chair.";
    FURNITURE_PATIO_TABLE: "furniture" "furniture_patio_table" 179 [0, MONEY] 0 "dollars" "Patio table.";
    FURNITURE_ORCHARD_TABLE: "furniture" "furniture_orchard_table" 249 [0, MONEY] 0 "dollars" "Orchard table.";
    FURNITURE_BARREL_TABLE: "furniture" "furniture_barrel_table" 179 [0, MONEY] 0 "dollars" "Barrel table.";
    FURNITURE_COURTYARD_BENCH: "furniture" "furniture_courtyard_bench" 269 [0, MONEY] 0 "dollars" "Courtyard bench.";
    FURNITURE_BOARDWALK_BENCH: "furniture" "furniture_boardwalk_bench" 219 [0, MONEY] 0 "dollars" "Boardwalk bench.";
    FURNITURE_CANVAS_CHAIR: "furniture" "furniture_canvas_chair" 69 [0, MONEY] 0 "dollars" "Canvas chair.";
    FURNITURE_RIVER_TABLE: "furniture" "furniture_river_table" 549 [0, MONEY] 0 "dollars" "River table.";
    FURNITURE_COCKTAIL_TABLE: "furniture" "furniture_cocktail_table" 159 [0, MONEY] 0 "dollars" "Cocktail table.";
    FURNITURE_HALL_CONSOLE: "furniture" "furniture_hall_console" 249 [0, MONEY] 0 "dollars" "Hall console.";
    FURNITURE_LIBRARY_SHELVES: "furniture" "furniture_library_shelves" 299 [0, MONEY] 0 "dollars" "Library shelves.";
    FURNITURE_SHOWCASE: "furniture" "furniture_showcase" 399 [0, MONEY] 0 "dollars" "Showcase.";
    FURNITURE_DRAWER_CABINET: "furniture" "furniture_drawer_cabinet" 189 [0, MONEY] 0 "dollars" "Drawer cabinet.";
    FURNITURE_BAMBOO_RACK: "furniture" "furniture_bamboo_rack" 159 [0, MONEY] 0 "dollars" "Bamboo rack.";
    FURNITURE_ENTRY_BENCH: "furniture" "furniture_entry_bench" 229 [0, MONEY] 0 "dollars" "Entry bench.";
    FURNITURE_STARTER_DESK: "furniture" "furniture_starter_desk" 89 [0, MONEY] 0 "dollars" "Starter desk.";
    FURNITURE_MANAGER_DESK: "furniture" "furniture_manager_desk" 349 [0, MONEY] 0 "dollars" "Manager desk.";
    FURNITURE_DRAFTING_TABLE: "furniture" "furniture_drafting_table" 279 [0, MONEY] 0 "dollars" "Drafting table.";
    FURNITURE_TASK_CHAIR: "furniture" "furniture_task_chair" 149 [0, MONEY] 0 "dollars" "Task chair.";
    FURNITURE_CONFERENCE_CHAIR: "furniture" "furniture_conference_chair" 229 [0, MONEY] 0 "dollars" "Conference chair.";
    FURNITURE_SWING_ARM_LAMP: "furniture" "furniture_swing_arm_lamp" 49 [0, MONEY] 0 "dollars" "Swing arm lamp.";
    FURNITURE_ARCHIVE_CABINET: "furniture" "furniture_archive_cabinet" 189 [0, MONEY] 0 "dollars" "Archive cabinet.";
    FURNITURE_WATER_COOLER: "furniture" "furniture_water_cooler" 179 [0, MONEY] 0 "dollars" "Water cooler.";
    FURNITURE_PARLOR_PIANO: "furniture" "furniture_parlor_piano" 4_999 [0, MONEY] 0 "dollars" "Parlor piano.";
    FURNITURE_PIANO_BENCH: "furniture" "furniture_piano_bench" 139 [0, MONEY] 0 "dollars" "Piano bench.";
    FURNITURE_ELECTRIC_KEYBOARD: "furniture" "furniture_electric_keyboard" 349 [0, MONEY] 0 "dollars" "Electric keyboard.";
    FURNITURE_MICROPHONE_STAND: "furniture" "furniture_microphone_stand" 69 [0, MONEY] 0 "dollars" "Microphone stand.";
    FURNITURE_STAGE_SPEAKER: "furniture" "furniture_stage_speaker" 449 [0, MONEY] 0 "dollars" "Stage speaker.";
    FURNITURE_GUITAR_CASE: "furniture" "furniture_guitar_case" 119 [0, MONEY] 0 "dollars" "Guitar case.";
    FURNITURE_PARTY_SPEAKER: "furniture" "furniture_party_speaker" 179 [0, MONEY] 0 "dollars" "Party speaker.";
    FURNITURE_MIXING_DESK: "furniture" "furniture_mixing_desk" 499 [0, MONEY] 0 "dollars" "Mixing desk.";
    FURNITURE_POOL_TABLE: "furniture" "furniture_pool_table" 1_899 [0, MONEY] 0 "dollars" "Pool table.";
    FURNITURE_RETRO_ARCADE: "furniture" "furniture_retro_arcade" 1_199 [0, MONEY] 0 "dollars" "Retro arcade.";
    FURNITURE_GAME_CONSOLE: "furniture" "furniture_game_console" 499 [0, MONEY] 0 "dollars" "Game console.";
    FURNITURE_GAME_CONTROLLER: "furniture" "furniture_game_controller" 59 [0, MONEY] 0 "dollars" "Game controller.";
    FURNITURE_CHESS_SET: "furniture" "furniture_chess_set" 49 [0, MONEY] 0 "dollars" "Chess set.";
    FURNITURE_CONSPIRACY_GAME: "furniture" "furniture_conspiracy_game" 29 [0, MONEY] 0 "dollars" "Conspiracy game.";
    FURNITURE_MOVIE_PROJECTOR: "furniture" "furniture_movie_projector" 389 [0, MONEY] 0 "dollars" "Movie projector.";
    FURNITURE_TABLE_RADIO: "furniture" "furniture_table_radio" 49 [0, MONEY] 0 "dollars" "Table radio.";
    FURNITURE_DOG_BED: "furniture" "furniture_dog_bed" 59 [0, MONEY] 0 "dollars" "Dog bed.";
    FURNITURE_PET_BED: "furniture" "furniture_pet_bed" 49 [0, MONEY] 0 "dollars" "Pet bed.";
    FURNITURE_FEEDING_TRAY: "furniture" "furniture_feeding_tray" 29 [0, MONEY] 0 "dollars" "Feeding tray.";
    FURNITURE_BIRDCAGE: "furniture" "furniture_birdcage" 89 [0, MONEY] 0 "dollars" "Birdcage.";
    FURNITURE_TEA_KETTLE: "furniture" "furniture_tea_kettle" 29 [0, MONEY] 0 "dollars" "Tea kettle.";
    FURNITURE_CAFE_MACHINE: "furniture" "furniture_cafe_machine" 189 [0, MONEY] 0 "dollars" "Cafe machine.";
    FURNITURE_BLENDER: "furniture" "furniture_blender" 59 [0, MONEY] 0 "dollars" "Blender.";
    FURNITURE_SANDWICH_PRESS: "furniture" "furniture_sandwich_press" 49 [0, MONEY] 0 "dollars" "Sandwich press.";
    FURNITURE_CONVECTION_OVEN: "furniture" "furniture_convection_oven" 199 [0, MONEY] 0 "dollars" "Convection oven.";
    FURNITURE_BAR_FRIDGE: "furniture" "furniture_bar_fridge" 429 [0, MONEY] 0 "dollars" "Bar fridge.";
    FURNITURE_KITCHEN_CABINET: "furniture" "furniture_kitchen_cabinet" 189 [0, MONEY] 0 "dollars" "Kitchen cabinet.";
    FURNITURE_SERVING_DOME: "furniture" "furniture_serving_dome" 39 [0, MONEY] 0 "dollars" "Serving dome.";
    FURNITURE_DRYING_RACK: "furniture" "furniture_drying_rack" 49 [0, MONEY] 0 "dollars" "Drying rack.";
    FURNITURE_LAUNDRY_CART: "furniture" "furniture_laundry_cart" 119 [0, MONEY] 0 "dollars" "Laundry cart.";
    FURNITURE_LAUNDRY_BASKET: "furniture" "furniture_laundry_basket" 19 [0, MONEY] 0 "dollars" "Laundry basket.";
    FURNITURE_PLASTIC_DRAWERS: "furniture" "furniture_plastic_drawers" 39 [0, MONEY] 0 "dollars" "Plastic drawers.";
    FURNITURE_WET_AND_DRY_VAC: "furniture" "furniture_wet_and_dry_vac" 149 [0, MONEY] 0 "dollars" "Wet and dry vac.";
    FURNITURE_PORTABLE_AC: "furniture" "furniture_portable_ac" 379 [0, MONEY] 0 "dollars" "Portable AC.";
    FURNITURE_DESK_FAN: "furniture" "furniture_desk_fan" 29 [0, MONEY] 0 "dollars" "Desk fan.";
    FURNITURE_WOOD_WORKBENCH: "furniture" "furniture_wood_workbench" 349 [0, MONEY] 0 "dollars" "Wood workbench.";
    FURNITURE_STEEL_WORKBENCH: "furniture" "furniture_steel_workbench" 429 [0, MONEY] 0 "dollars" "Steel workbench.";
    FURNITURE_TOOL_CABINET: "furniture" "furniture_tool_cabinet" 389 [0, MONEY] 0 "dollars" "Tool cabinet.";
    FURNITURE_TOOL_CHEST: "furniture" "furniture_tool_chest" 179 [0, MONEY] 0 "dollars" "Tool chest.";
    FURNITURE_TOOL_CART: "furniture" "furniture_tool_cart" 149 [0, MONEY] 0 "dollars" "Tool cart.";
    FURNITURE_BENCH_GRINDER: "furniture" "furniture_bench_grinder" 99 [0, MONEY] 0 "dollars" "Bench grinder.";
    FURNITURE_DRILL_PRESS: "furniture" "furniture_drill_press" 299 [0, MONEY] 0 "dollars" "Drill press.";
    FURNITURE_TOOLBOX: "furniture" "furniture_toolbox" 39 [0, MONEY] 0 "dollars" "Toolbox.";
    FURNITURE_LOUNGE_JUKEBOX: "furniture" "furniture_lounge_jukebox" 1_999 [0, MONEY] 0 "dollars" "Lounge jukebox.";
    FURNITURE_ARC_LAMP: "furniture" "furniture_arc_lamp" 189 [0, MONEY] 0 "dollars" "Arc lamp.";
    FURNITURE_DOG_BOWL: "furniture" "furniture_dog_bowl" 12 [0, MONEY] 0 "dollars" "Dog bowl.";
    FURNITURE_CHEW_TOY: "furniture" "furniture_chew_toy" 9 [0, MONEY] 0 "dollars" "Chew toy.";
    FURNITURE_CAT_TOY: "furniture" "furniture_cat_toy" 9 [0, MONEY] 0 "dollars" "Cat toy.";
    FURNITURE_WICKER_BASKET: "furniture" "furniture_wicker_basket" 39 [0, MONEY] 0 "dollars" "Wicker basket.";
    FURNITURE_FIRE_PIT: "furniture" "furniture_fire_pit" 239 [0, MONEY] 0 "dollars" "Fire pit.";
    FURNITURE_PATIO_GRILL: "furniture" "furniture_patio_grill" 399 [0, MONEY] 0 "dollars" "Patio grill.";
    FURNITURE_OUTDOOR_SINK: "furniture" "furniture_outdoor_sink" 379 [0, MONEY] 0 "dollars" "Outdoor sink.";
    FURNITURE_BEACH_UMBRELLA: "furniture" "furniture_beach_umbrella" 79 [0, MONEY] 0 "dollars" "Beach umbrella.";
    FURNITURE_BIRDBATH: "furniture" "furniture_birdbath" 99 [0, MONEY] 0 "dollars" "Birdbath.";
    FURNITURE_GARDEN_GNOME: "furniture" "furniture_garden_gnome" 25 [0, MONEY] 0 "dollars" "Garden gnome.";
    FURNITURE_WHEELBARROW: "furniture" "furniture_wheelbarrow" 99 [0, MONEY] 0 "dollars" "Wheelbarrow.";
    FURNITURE_MISTING_FAN: "furniture" "furniture_misting_fan" 149 [0, MONEY] 0 "dollars" "Misting fan.";
    FURNITURE_COVE_DINING_TABLE: "furniture" "furniture_cove_dining_table" 439 [0, MONEY] 0 "dollars" "Cove dining table.";
    FURNITURE_COVE_CHAIR: "furniture" "furniture_cove_chair" 99 [0, MONEY] 0 "dollars" "Cove chair.";
    FURNITURE_PALMS_DINING_TABLE: "furniture" "furniture_palms_dining_table" 649 [0, MONEY] 0 "dollars" "Palms dining table.";
    FURNITURE_CARVED_CHAIR: "furniture" "furniture_carved_chair" 189 [0, MONEY] 0 "dollars" "Carved chair.";
    FURNITURE_MODERN_TABLE: "furniture" "furniture_modern_table" 469 [0, MONEY] 0 "dollars" "Modern table.";
    FURNITURE_MODERN_CHAIR: "furniture" "furniture_modern_chair" 139 [0, MONEY] 0 "dollars" "Modern chair.";
    FURNITURE_COUNTER_STOOL: "furniture" "furniture_counter_stool" 69 [0, MONEY] 0 "dollars" "Counter stool.";
    FURNITURE_FOLDING_TABLE: "furniture" "furniture_folding_table" 79 [0, MONEY] 0 "dollars" "Folding table.";
    FURNITURE_ORNATE_DOUBLE_BED: "furniture" "furniture_ornate_double_bed" 1_399 [0, MONEY] 0 "dollars" "Ornate double bed.";
    FURNITURE_GUEST_TWIN_BED: "furniture" "furniture_guest_twin_bed" 349 [0, MONEY] 0 "dollars" "Guest twin bed.";
    FURNITURE_GUEST_QUEEN_BED: "furniture" "furniture_guest_queen_bed" 849 [0, MONEY] 0 "dollars" "Guest queen bed.";
    FURNITURE_BEDSIDE_TABLE: "furniture" "furniture_bedside_table" 109 [0, MONEY] 0 "dollars" "Bedside table.";
    FURNITURE_GUEST_DRESSER: "furniture" "furniture_guest_dresser" 299 [0, MONEY] 0 "dollars" "Guest dresser.";
    FURNITURE_DRESSING_TABLE: "furniture" "furniture_dressing_table" 299 [0, MONEY] 0 "dollars" "Dressing table.";
    FURNITURE_VANITY_STOOL: "furniture" "furniture_vanity_stool" 69 [0, MONEY] 0 "dollars" "Vanity stool.";
    FURNITURE_CLOCK_RADIO: "furniture" "furniture_clock_radio" 29 [0, MONEY] 0 "dollars" "Clock radio.";
    FURNITURE_NOTEBOOK_COMPUTER: "furniture" "furniture_notebook_computer" 799 [0, MONEY] 0 "dollars" "Notebook computer.";
    FURNITURE_COMPUTER_TOWER: "furniture" "furniture_computer_tower" 899 [0, MONEY] 0 "dollars" "Computer tower.";
    FURNITURE_LCD_MONITOR: "furniture" "furniture_lcd_monitor" 229 [0, MONEY] 0 "dollars" "LCD monitor.";
    FURNITURE_PRINTER: "furniture" "furniture_printer" 139 [0, MONEY] 0 "dollars" "Printer.";
    FURNITURE_VINTAGE_TELEPHONE: "furniture" "furniture_vintage_telephone" 79 [0, MONEY] 0 "dollars" "Vintage telephone.";
    FURNITURE_GLOBE: "furniture" "furniture_globe" 89 [0, MONEY] 0 "dollars" "Globe.";
    FURNITURE_NAUTICAL_BOOKS: "furniture" "furniture_nautical_books" 39 [0, MONEY] 0 "dollars" "Nautical books.";
    FURNITURE_ART_BOOKS: "furniture" "furniture_art_books" 49 [0, MONEY] 0 "dollars" "Art books.";
    FURNITURE_CORNER_SOFA: "furniture" "furniture_corner_sofa" 1_399 [0, MONEY] 0 "dollars" "Corner sofa.";
    FURNITURE_DOCKSIDE_LOVESEAT: "furniture" "furniture_dockside_loveseat" 649 [0, MONEY] 0 "dollars" "Dockside loveseat.";
    FURNITURE_GALLERY_CHAIR: "furniture" "furniture_gallery_chair" 179 [0, MONEY] 0 "dollars" "Gallery chair.";
    FURNITURE_PORCH_CHAIR: "furniture" "furniture_porch_chair" 129 [0, MONEY] 0 "dollars" "Porch chair.";
    FURNITURE_BAY_COFFEE_TABLE: "furniture" "furniture_bay_coffee_table" 199 [0, MONEY] 0 "dollars" "Bay coffee table.";
    FURNITURE_LOFT_COFFEE_TABLE: "furniture" "furniture_loft_coffee_table" 279 [0, MONEY] 0 "dollars" "Loft coffee table.";
    FURNITURE_ACCENT_TABLE: "furniture" "furniture_accent_table" 79 [0, MONEY] 0 "dollars" "Accent table.";
    FURNITURE_GRANDFATHER_CLOCK: "furniture" "furniture_grandfather_clock" 1_499 [0, MONEY] 0 "dollars" "Grandfather clock.";
    FURNITURE_ART_SCULPTURE: "furniture" "furniture_art_sculpture" 399 [0, MONEY] 0 "dollars" "Art sculpture.";
    FURNITURE_GALLERY_VASE: "furniture" "furniture_gallery_vase" 79 [0, MONEY] 0 "dollars" "Gallery vase.";
    FURNITURE_ROMAN_URN: "furniture" "furniture_roman_urn" 129 [0, MONEY] 0 "dollars" "Roman urn.";
    FURNITURE_BUD_VASE: "furniture" "furniture_bud_vase" 25 [0, MONEY] 0 "dollars" "Bud vase.";
    FURNITURE_CANDLE_LANTERN: "furniture" "furniture_candle_lantern" 29 [0, MONEY] 0 "dollars" "Candle lantern.";
    FURNITURE_BIRD_STATUE: "furniture" "furniture_bird_statue" 179 [0, MONEY] 0 "dollars" "Bird statue.";
    FURNITURE_PRINT_RACK: "furniture" "furniture_print_rack" 139 [0, MONEY] 0 "dollars" "Print rack.";
    FURNITURE_DOGHOUSE: "furniture" "furniture_doghouse" 229 [0, MONEY] 0 "dollars" "Doghouse.";
    FURNITURE_LAWN_WINDMILL: "furniture" "furniture_lawn_windmill" 89 [0, MONEY] 0 "dollars" "Garden windmill.";
    FURNITURE_LAWN_MUSHROOM: "furniture" "furniture_lawn_mushroom" 24 [0, MONEY] 0 "dollars" "Mushroom ornament.";
    FURNITURE_LAWN_SEAHORSE: "furniture" "furniture_lawn_seahorse" 49 [0, MONEY] 0 "dollars" "Seahorse ornament.";
    FURNITURE_SOAKING_TUB: "furniture" "furniture_soaking_tub" 649 [0, MONEY] 0 "dollars" "Soaking tub.";
    FURNITURE_VANITY_SINK: "furniture" "furniture_vanity_sink" 289 [0, MONEY] 0 "dollars" "Vanity sink.";
    FURNITURE_TOILET: "furniture" "furniture_toilet" 159 [0, MONEY] 0 "dollars" "Toilet.";
    FURNITURE_BAMBOO_MAT: "furniture" "furniture_bamboo_mat" 26 [0, MONEY] 0 "dollars" "Bamboo mat.";
    FURNITURE_BATHROOM_SCALE: "furniture" "furniture_bathroom_scale" 22 [0, MONEY] 0 "dollars" "Bathroom scale.";
    FURNITURE_GLOBE_BAR: "furniture" "furniture_globe_bar" 349 [0, MONEY] 0 "dollars" "Globe bar.";
    FURNITURE_BAR_CART: "furniture" "furniture_bar_cart" 149 [0, MONEY] 0 "dollars" "Bar cart.";
    FURNITURE_WINE_RACK: "furniture" "furniture_wine_rack" 119 [0, MONEY] 0 "dollars" "Wine rack.";
    FURNITURE_PARTY_KEG: "furniture" "furniture_party_keg" 89 [0, MONEY] 0 "dollars" "Party keg.";
    FURNITURE_ART_EASEL: "furniture" "furniture_art_easel" 69 [0, MONEY] 0 "dollars" "Painting easel.";
    FURNITURE_SOFTBOX: "furniture" "furniture_softbox" 109 [0, MONEY] 0 "dollars" "Studio softbox.";
    FURNITURE_MUSIC_STAND: "furniture" "furniture_music_stand" 35 [0, MONEY] 0 "dollars" "Music stand.";
    FURNITURE_GARMENT_RACK: "furniture" "furniture_garment_rack" 59 [0, MONEY] 0 "dollars" "Garment rack.";
    FURNITURE_GUITAR_STAND: "furniture" "furniture_guitar_stand" 159 [0, MONEY] 0 "dollars" "Guitar stand.";
    FURNITURE_STUDIO_CART: "furniture" "furniture_studio_cart" 1_499 [0, MONEY] 0 "dollars" "Studio gear cart.";
    FURNITURE_EXERCISE_BIKE: "furniture" "furniture_exercise_bike" 449 [0, MONEY] 0 "dollars" "Exercise bike.";
    FURNITURE_POWER_RACK: "furniture" "furniture_power_rack" 599 [0, MONEY] 0 "dollars" "Power rack.";
    FURNITURE_TRAINING_TIRE: "furniture" "furniture_training_tire" 119 [0, MONEY] 0 "dollars" "Training tire.";
    FURNITURE_YOGA_MAT: "furniture" "furniture_yoga_mat" 28 [0, MONEY] 0 "dollars" "Yoga mat.";
    FURNITURE_GYM_LOCKER: "furniture" "furniture_gym_locker" 159 [0, MONEY] 0 "dollars" "Gym locker.";
    FURNITURE_FOAM_CHAIR: "furniture" "furniture_foam_chair" 119 [0, MONEY] 0 "dollars" "Foam chair.";
    FURNITURE_RATTAN_CORNER_SEAT: "furniture" "furniture_rattan_corner_seat" 359 [0, MONEY] 0 "dollars" "Rattan corner seat.";
    FURNITURE_RETRO_CHAIR: "furniture" "furniture_retro_chair" 89 [0, MONEY] 0 "dollars" "Retro chair.";
    FURNITURE_BARBER_CHAIR: "furniture" "furniture_barber_chair" 679 [0, MONEY] 0 "dollars" "Barber chair.";
    FURNITURE_MARINA_LOVESEAT: "furniture" "furniture_marina_loveseat" 569 [0, MONEY] 0 "dollars" "Marina loveseat.";
    FURNITURE_PARLOR_BENCH: "furniture" "furniture_parlor_bench" 209 [0, MONEY] 0 "dollars" "Parlor bench.";
    FURNITURE_WIRE_SHELVING: "furniture" "furniture_wire_shelving" 95 [0, MONEY] 0 "dollars" "Wire shelving.";
    FURNITURE_LINEN_SHELVES: "furniture" "furniture_linen_shelves" 139 [0, MONEY] 0 "dollars" "Linen shelves.";
    FURNITURE_UTILITY_CUPBOARD: "furniture" "furniture_utility_cupboard" 219 [0, MONEY] 0 "dollars" "Utility cupboard.";
    FURNITURE_ROLLING_SHELVES: "furniture" "furniture_rolling_shelves" 109 [0, MONEY] 0 "dollars" "Rolling shelves.";
    FURNITURE_MAGAZINE_RACK: "furniture" "furniture_magazine_rack" 79 [0, MONEY] 0 "dollars" "Magazine rack.";
    FURNITURE_STORAGE_TOTE: "furniture" "furniture_storage_tote" 18 [0, MONEY] 0 "dollars" "Storage tote.";
    FURNITURE_PATIO_HEATER: "furniture" "furniture_patio_heater" 199 [0, MONEY] 0 "dollars" "Patio heater.";
    FURNITURE_POOL_DAYBED: "furniture" "furniture_pool_daybed" 799 [0, MONEY] 0 "dollars" "Pool daybed.";
    FURNITURE_ICE_CHEST: "furniture" "furniture_ice_chest" 65 [0, MONEY] 0 "dollars" "Ice chest.";
    FURNITURE_GARDEN_LIGHT: "furniture" "furniture_garden_light" 34 [0, MONEY] 0 "dollars" "Garden light.";
    FURNITURE_POTTING_SHELVES: "furniture" "furniture_potting_shelves" 129 [0, MONEY] 0 "dollars" "Potting shelves.";
    FURNITURE_SPRINKLER: "furniture" "furniture_sprinkler" 21 [0, MONEY] 0 "dollars" "Sprinkler.";
    FURNITURE_POTTED_YUCCA: "furniture" "furniture_potted_yucca" 69 [0, MONEY] 0 "dollars" "Potted yucca.";
    FURNITURE_ZZ_PLANT: "furniture" "furniture_zz_plant" 49 [0, MONEY] 0 "dollars" "ZZ plant.";
    FURNITURE_MAJESTY_PALM: "furniture" "furniture_majesty_palm" 129 [0, MONEY] 0 "dollars" "Majesty palm.";
    FURNITURE_MONEY_TREE: "furniture" "furniture_money_tree" 119 [0, MONEY] 0 "dollars" "Money tree.";
    FURNITURE_MONSTERA: "furniture" "furniture_monstera" 139 [0, MONEY] 0 "dollars" "Monstera.";
    FURNITURE_HALL_RUNNER: "furniture" "furniture_hall_runner" 59 [0, MONEY] 0 "dollars" "Hall runner.";
    FURNITURE_ARTISAN_RUG: "furniture" "furniture_artisan_rug" 229 [0, MONEY] 0 "dollars" "Artisan rug.";
    FURNITURE_FLAMINGO_MAT: "furniture" "furniture_flamingo_mat" 25 [0, MONEY] 0 "dollars" "Flamingo mat.";
    FURNITURE_PEACOCK_MAT: "furniture" "furniture_peacock_mat" 29 [0, MONEY] 0 "dollars" "Peacock mat.";
    FURNITURE_HOTEL_DOUBLE_BED: "furniture" "furniture_hotel_double_bed" 899 [0, MONEY] 0 "dollars" "Hotel double bed.";
    FURNITURE_SUITE_WARDROBE: "furniture" "furniture_suite_wardrobe" 539 [0, MONEY] 0 "dollars" "Suite wardrobe.";
    FURNITURE_MARBLE_SIDE_TABLE: "furniture" "furniture_marble_side_table" 219 [0, MONEY] 0 "dollars" "Marble side table.";
    FURNITURE_HOTEL_CABINET: "furniture" "furniture_hotel_cabinet" 299 [0, MONEY] 0 "dollars" "Hotel cabinet.";
    FURNITURE_READING_LAMP: "furniture" "furniture_reading_lamp" 79 [0, MONEY] 0 "dollars" "Reading lamp.";
    FURNITURE_SUITE_ARMCHAIR: "furniture" "furniture_suite_armchair" 349 [0, MONEY] 0 "dollars" "Suite armchair.";
    FURNITURE_TERRACE_CHAIR: "furniture" "furniture_terrace_chair" 69 [0, MONEY] 0 "dollars" "Terrace chair.";
    FURNITURE_TREE_STUMP_TABLE: "furniture" "furniture_tree_stump_table" 85 [0, MONEY] 0 "dollars" "Tree stump table.";
    FURNITURE_BEACH_BARBECUE: "furniture" "furniture_beach_barbecue" 14 [0, MONEY] 0 "dollars" "Beach barbecue.";
    FURNITURE_LION_STATUE: "furniture" "furniture_lion_statue" 529 [0, MONEY] 0 "dollars" "Lion statue.";
    FURNITURE_MERMAID_STATUE: "furniture" "furniture_mermaid_statue" 469 [0, MONEY] 0 "dollars" "Mermaid statue.";
    FURNITURE_GARDEN_SPHERE: "furniture" "furniture_garden_sphere" 59 [0, MONEY] 0 "dollars" "Garden sphere.";
    FURNITURE_BALL_CHAIR: "furniture" "furniture_ball_chair" 649 [0, MONEY] 0 "dollars" "Ball chair.";
    FURNITURE_WIRE_TABLE: "furniture" "furniture_wire_table" 89 [0, MONEY] 0 "dollars" "Wire table.";
    FURNITURE_CLUB_FLOOR_LAMP: "furniture" "furniture_club_floor_lamp" 159 [0, MONEY] 0 "dollars" "Club floor lamp.";
    FURNITURE_ARTISAN_CABINET: "furniture" "furniture_artisan_cabinet" 329 [0, MONEY] 0 "dollars" "Artisan cabinet.";
    FURNITURE_LECTERN: "furniture" "furniture_lectern" 169 [0, MONEY] 0 "dollars" "Lectern.";
    FURNITURE_PRIVACY_SCREEN: "furniture" "furniture_privacy_screen" 159 [0, MONEY] 0 "dollars" "Privacy screen.";
    FURNITURE_DRESS_MANNEQUIN: "furniture" "furniture_dress_mannequin" 119 [0, MONEY] 0 "dollars" "Dress mannequin.";
    FURNITURE_VANITY_FLOOR_LAMP: "furniture" "furniture_vanity_floor_lamp" 129 [0, MONEY] 0 "dollars" "Vanity floor lamp.";
    FURNITURE_ROLLER_CART: "furniture" "furniture_roller_cart" 89 [0, MONEY] 0 "dollars" "Roller cart.";
    FURNITURE_MASSAGE_TABLE: "furniture" "furniture_massage_table" 279 [0, MONEY] 0 "dollars" "Massage table.";
    FURNITURE_DINER_TABLE: "furniture" "furniture_diner_table" 219 [0, MONEY] 0 "dollars" "Diner table.";
    FURNITURE_HOST_STAND: "furniture" "furniture_host_stand" 189 [0, MONEY] 0 "dollars" "Host stand.";
    FURNITURE_ICE_CREAM_FREEZER: "furniture" "furniture_ice_cream_freezer" 749 [0, MONEY] 0 "dollars" "Ice cream freezer.";
    FURNITURE_SNACK_DISPENSER: "furniture" "furniture_snack_dispenser" 899 [0, MONEY] 0 "dollars" "Snack dispenser.";
    FURNITURE_TRAY_STAND: "furniture" "furniture_tray_stand" 45 [0, MONEY] 0 "dollars" "Tray stand.";
    FURNITURE_DISHWASHER: "furniture" "furniture_dishwasher" 469 [0, MONEY] 0 "dollars" "Dishwasher.";
    FURNITURE_PANTRY_CUPBOARD: "furniture" "furniture_pantry_cupboard" 249 [0, MONEY] 0 "dollars" "Pantry cupboard.";
    FURNITURE_PRODUCE_RACK: "furniture" "furniture_produce_rack" 119 [0, MONEY] 0 "dollars" "Produce rack.";
    FURNITURE_STORAGE_TABLE: "furniture" "furniture_storage_table" 179 [0, MONEY] 0 "dollars" "Storage table.";
    FURNITURE_VINTAGE_CRATE: "furniture" "furniture_vintage_crate" 39 [0, MONEY] 0 "dollars" "Vintage crate.";
    FURNITURE_UTILITY_SINK: "furniture" "furniture_utility_sink" 199 [0, MONEY] 0 "dollars" "Utility sink.";
    FURNITURE_SHOE_STOOL: "furniture" "furniture_shoe_stool" 49 [0, MONEY] 0 "dollars" "Shoe stool.";
    FURNITURE_CLEANING_CART: "furniture" "furniture_cleaning_cart" 139 [0, MONEY] 0 "dollars" "Cleaning cart.";
    FURNITURE_SUITCASE: "furniture" "furniture_suitcase" 79 [0, MONEY] 0 "dollars" "Suitcase.";
    FURNITURE_ENTRY_MAT: "furniture" "furniture_entry_mat" 19 [0, MONEY] 0 "dollars" "Entry mat.";
    FURNITURE_PEACE_LILY: "furniture" "furniture_peace_lily" 49 [0, MONEY] 0 "dollars" "Peace lily.";
    FURNITURE_CROTON: "furniture" "furniture_croton" 59 [0, MONEY] 0 "dollars" "Croton.";
    FURNITURE_FLOOR_FERN: "furniture" "furniture_floor_fern" 39 [0, MONEY] 0 "dollars" "Floor fern.";
    FURNITURE_DRACAENA: "furniture" "furniture_dracaena" 79 [0, MONEY] 0 "dollars" "Dracaena.";
    FURNITURE_ELEPHANT_EAR: "furniture" "furniture_elephant_ear" 89 [0, MONEY] 0 "dollars" "Elephant ear.";
    FURNITURE_VARIEGATED_FICUS: "furniture" "furniture_variegated_ficus" 99 [0, MONEY] 0 "dollars" "Variegated ficus.";
    FURNITURE_PAINT_TABLE: "furniture" "furniture_paint_table" 169 [0, MONEY] 0 "dollars" "Paint table.";
    FURNITURE_ARTIST_CART: "furniture" "furniture_artist_cart" 119 [0, MONEY] 0 "dollars" "Artist cart.";
    FURNITURE_STUDIO_STOOL: "furniture" "furniture_studio_stool" 69 [0, MONEY] 0 "dollars" "Studio stool.";
    FURNITURE_STUDIO_TUBE_LIGHT: "furniture" "furniture_studio_tube_light" 149 [0, MONEY] 0 "dollars" "Studio tube light.";
    FURNITURE_JAZZ_LOVESEAT: "furniture" "furniture_jazz_loveseat" 749 [0, MONEY] 0 "dollars" "Jazz loveseat.";
    FURNITURE_RECORD_CRATE: "furniture" "furniture_record_crate" 45 [0, MONEY] 0 "dollars" "Record crate.";
    FURNITURE_SAX_STAND: "furniture" "furniture_sax_stand" 59 [0, MONEY] 0 "dollars" "Saxophone stand.";
    FURNITURE_ENCORE_TABLE: "furniture" "furniture_encore_table" 189 [0, MONEY] 0 "dollars" "Encore table.";
    FURNITURE_LOUNGE_SIDEBOARD: "furniture" "furniture_lounge_sideboard" 379 [0, MONEY] 0 "dollars" "Lounge sideboard.";
    FURNITURE_BOX_FLOOR_LAMP: "furniture" "furniture_box_floor_lamp" 129 [0, MONEY] 0 "dollars" "Box floor lamp.";
    FURNITURE_MUSEUM_BENCH: "furniture" "furniture_museum_bench" 279 [0, MONEY] 0 "dollars" "Museum bench.";
    FURNITURE_DISPLAY_STAND: "furniture" "furniture_display_stand" 149 [0, MONEY] 0 "dollars" "Display stand.";
    FURNITURE_HEIRLOOM_CABINET: "furniture" "furniture_heirloom_cabinet" 349 [0, MONEY] 0 "dollars" "Heirloom cabinet.";
    FURNITURE_SORTING_DESK: "furniture" "furniture_sorting_desk" 329 [0, MONEY] 0 "dollars" "Mail sorting desk.";
    FURNITURE_VISITOR_CHAIR: "furniture" "furniture_visitor_chair" 99 [0, MONEY] 0 "dollars" "Visitor chair.";
    FURNITURE_OFFICE_COPIER: "furniture" "furniture_office_copier" 849 [0, MONEY] 0 "dollars" "Office copier.";
    FURNITURE_SHREDDER: "furniture" "furniture_shredder" 119 [0, MONEY] 0 "dollars" "Paper shredder.";
    FURNITURE_ARCHIVE_BOX: "furniture" "furniture_archive_box" 15 [0, MONEY] 0 "dollars" "Archive box.";
    FURNITURE_SURF_BENCH: "furniture" "furniture_surf_bench" 199 [0, MONEY] 0 "dollars" "Surf shop bench.";
    FURNITURE_ROD_DISPLAY: "furniture" "furniture_rod_display" 139 [0, MONEY] 0 "dollars" "Fishing rod rack.";
    FURNITURE_TACKLE_BOX: "furniture" "furniture_tackle_box" 39 [0, MONEY] 0 "dollars" "Tackle box.";
    FURNITURE_NET_CRATE: "furniture" "furniture_net_crate" 69 [0, MONEY] 0 "dollars" "Fishing net crate.";
    FURNITURE_DECK_BOX: "furniture" "furniture_deck_box" 219 [0, MONEY] 0 "dollars" "Dock storage box.";
    FURNITURE_BEACH_TOTE: "furniture" "furniture_beach_tote" 35 [0, MONEY] 0 "dollars" "Beach tote.";
    FURNITURE_CUSTOMS_TABLE: "furniture" "furniture_customs_table" 249 [0, MONEY] 0 "dollars" "Custom shop table.";
    FURNITURE_WORK_LIGHT: "furniture" "furniture_work_light" 79 [0, MONEY] 0 "dollars" "Work light.";
    FURNITURE_FLOOR_JACK: "furniture" "furniture_floor_jack" 129 [0, MONEY] 0 "dollars" "Floor jack.";
    FURNITURE_AIR_COMPRESSOR: "furniture" "furniture_air_compressor" 279 [0, MONEY] 0 "dollars" "Air compressor.";
    FURNITURE_PARTS_SHELVES: "furniture" "furniture_parts_shelves" 259 [0, MONEY] 0 "dollars" "Parts shelves.";
    FURNITURE_STYLIST_CHAIR: "furniture" "furniture_stylist_chair" 429 [0, MONEY] 0 "dollars" "Stylist chair.";
    FURNITURE_HOOD_DRYER: "furniture" "furniture_hood_dryer" 219 [0, MONEY] 0 "dollars" "Hood dryer.";
    FURNITURE_SALON_DRAWERS: "furniture" "furniture_salon_drawers" 109 [0, MONEY] 0 "dollars" "Rolling drawers.";
    FURNITURE_BRASS_RAIL: "furniture" "furniture_brass_rail" 169 [0, MONEY] 0 "dollars" "Brass clothes rail.";
    FURNITURE_LOBBY_BENCH: "furniture" "furniture_lobby_bench" 189 [0, MONEY] 0 "dollars" "Lobby bench.";
    FURNITURE_INK_CHAIR: "furniture" "furniture_ink_chair" 549 [0, MONEY] 0 "dollars" "Tattoo chair.";
    FURNITURE_BLOCK_TABLE: "furniture" "furniture_block_table" 109 [0, MONEY] 0 "dollars" "Block table.";
    FURNITURE_PLAY_CHAIR: "furniture" "furniture_play_chair" 29 [0, MONEY] 0 "dollars" "Plastic chair.";
    FURNITURE_GUMBALL_MACHINE: "furniture" "furniture_gumball_machine" 139 [0, MONEY] 0 "dollars" "Gumball machine.";
    FURNITURE_TOY_HELICOPTER: "furniture" "furniture_toy_helicopter" 39 [0, MONEY] 0 "dollars" "Toy helicopter.";
    FURNITURE_FLOOR_CUSHION: "furniture" "furniture_floor_cushion" 35 [0, MONEY] 0 "dollars" "Floor cushion.";
    FURNITURE_MINIBAR: "furniture" "furniture_minibar" 289 [0, MONEY] 0 "dollars" "Minibar.";
    FURNITURE_BELL_CART: "furniture" "furniture_bell_cart" 399 [0, MONEY] 0 "dollars" "Bellhop cart.";
    FURNITURE_LOBBY_LAMP: "furniture" "furniture_lobby_lamp" 139 [0, MONEY] 0 "dollars" "Lobby lamp.";
    FURNITURE_WELCOME_CONSOLE: "furniture" "furniture_welcome_console" 249 [0, MONEY] 0 "dollars" "Welcome console.";
    FURNITURE_PLAZA_SEAT: "furniture" "furniture_plaza_seat" 429 [0, MONEY] 0 "dollars" "Plaza seat.";
    FURNITURE_YACHT_TABLE: "furniture" "furniture_yacht_table" 699 [0, MONEY] 0 "dollars" "Yacht dining table.";
    FURNITURE_RESORT_LOUNGER: "furniture" "furniture_resort_lounger" 249 [0, MONEY] 0 "dollars" "Resort lounger.";
    FURNITURE_FAN_PALM: "furniture" "furniture_fan_palm" 89 [0, MONEY] 0 "dollars" "Fan palm.";
    FURNITURE_TERRACE_LIGHT: "furniture" "furniture_terrace_light" 89 [0, MONEY] 0 "dollars" "Terrace light.";
    FURNITURE_TIKI_STATUE: "furniture" "furniture_tiki_statue" 159 [0, MONEY] 0 "dollars" "Tiki statue.";
    FURNITURE_POTTING_TABLE: "furniture" "furniture_potting_table" 169 [0, MONEY] 0 "dollars" "Potting table.";
    FURNITURE_WATERING_CAN: "furniture" "furniture_watering_can" 19 [0, MONEY] 0 "dollars" "Watering can.";
    FURNITURE_SUNFLOWERS: "furniture" "furniture_sunflowers" 59 [0, MONEY] 0 "dollars" "Potted sunflower.";
    FURNITURE_BALL_TOPIARY: "furniture" "furniture_ball_topiary" 99 [0, MONEY] 0 "dollars" "Ball topiary.";
    FURNITURE_GARDEN_BUG: "furniture" "furniture_garden_bug" 29 [0, MONEY] 0 "dollars" "Insect ornament.";
    FURNITURE_HOSE_STAND: "furniture" "furniture_hose_stand" 59 [0, MONEY] 0 "dollars" "Garden hose stand.";
    FURNITURE_RIM_RACK: "furniture" "furniture_rim_rack" 349 [0, MONEY] 0 "dollars" "Wheel display.";
    FURNITURE_BIG_TEDDY: "furniture" "furniture_big_teddy" 99 [0, MONEY] 0 "dollars" "Giant teddy bear.";
    FURNITURE_BRUNCH_TABLE: "furniture" "furniture_brunch_table" 169 [0, MONEY] 0 "dollars" "Brunch counter.";
    FURNITURE_WAFFLE_IRON: "furniture" "furniture_waffle_iron" 49 [0, MONEY] 0 "dollars" "Waffle iron.";
    FURNITURE_COFFEE_GRINDER: "furniture" "furniture_coffee_grinder" 59 [0, MONEY] 0 "dollars" "Coffee grinder.";
    FURNITURE_MOKA_POT: "furniture" "furniture_moka_pot" 29 [0, MONEY] 0 "dollars" "Moka pot.";
    FURNITURE_JUICER: "furniture" "furniture_juicer" 89 [0, MONEY] 0 "dollars" "Juicer.";
    FURNITURE_BREAD_BIN: "furniture" "furniture_bread_bin" 24 [0, MONEY] 0 "dollars" "Bread bin.";
    FURNITURE_MOVIE_SOFA: "furniture" "furniture_movie_sofa" 799 [0, MONEY] 0 "dollars" "Cinema sofa.";
    FURNITURE_SNACK_TABLE: "furniture" "furniture_snack_table" 129 [0, MONEY] 0 "dollars" "Snack table.";
    FURNITURE_VIDEO_DECK: "furniture" "furniture_video_deck" 69 [0, MONEY] 0 "dollars" "VHS player.";
    FURNITURE_STEREO_AMP: "furniture" "furniture_stereo_amp" 199 [0, MONEY] 0 "dollars" "Stereo amplifier.";
    FURNITURE_CINEMA_RUG: "furniture" "furniture_cinema_rug" 149 [0, MONEY] 0 "dollars" "Lounge rug.";
    FURNITURE_PINEAPPLE_LAMP: "furniture" "furniture_pineapple_lamp" 39 [0, MONEY] 0 "dollars" "Pineapple lamp.";
    FURNITURE_SEWING_DESK: "furniture" "furniture_sewing_desk" 189 [0, MONEY] 0 "dollars" "Sewing desk.";
    FURNITURE_CRAFT_CHAIR: "furniture" "furniture_craft_chair" 69 [0, MONEY] 0 "dollars" "Craft chair.";
    FURNITURE_MAGNIFIER: "furniture" "furniture_magnifier" 59 [0, MONEY] 0 "dollars" "Magnifying lamp.";
    FURNITURE_WIRE_BASKET: "furniture" "furniture_wire_basket" 16 [0, MONEY] 0 "dollars" "Wire basket.";
    FURNITURE_PUB_COUNTER: "furniture" "furniture_pub_counter" 899 [0, MONEY] 0 "dollars" "Wooden bar.";
    FURNITURE_BEER_TAP: "furniture" "furniture_beer_tap" 119 [0, MONEY] 0 "dollars" "Beer tap.";
    FURNITURE_PUB_TABLE: "furniture" "furniture_pub_table" 199 [0, MONEY] 0 "dollars" "Round pub table.";
    FURNITURE_CLUB_SEAT: "furniture" "furniture_club_seat" 349 [0, MONEY] 0 "dollars" "Backroom seat.";
    FURNITURE_SPIRITS_DISPLAY: "furniture" "furniture_spirits_display" 99 [0, MONEY] 0 "dollars" "Spirits display.";
    FURNITURE_CEO_DESK: "furniture" "furniture_ceo_desk" 1_199 [0, MONEY] 0 "dollars" "CEO desk.";
    FURNITURE_BOARD_TABLE: "furniture" "furniture_board_table" 799 [0, MONEY] 0 "dollars" "Boardroom table.";
    FURNITURE_MAIL_CUBBIES: "furniture" "furniture_mail_cubbies" 139 [0, MONEY] 0 "dollars" "Mail cubbies.";
    FURNITURE_WHITEBOARD: "furniture" "furniture_whiteboard" 109 [0, MONEY] 0 "dollars" "Whiteboard.";
    FURNITURE_INTERCOM: "furniture" "furniture_intercom" 49 [0, MONEY] 0 "dollars" "Desk intercom.";
    FURNITURE_BILL_COUNTER: "furniture" "furniture_bill_counter" 179 [0, MONEY] 0 "dollars" "Bill counter.";
    FURNITURE_BROADCAST_DESK: "furniture" "furniture_broadcast_desk" 249 [0, MONEY] 0 "dollars" "Broadcast desk.";
    FURNITURE_HOST_CHAIR: "furniture" "furniture_host_chair" 139 [0, MONEY] 0 "dollars" "Host chair.";
    FURNITURE_DESK_MIC: "furniture" "furniture_desk_mic" 89 [0, MONEY] 0 "dollars" "Desk microphone.";
    FURNITURE_CRT_MONITOR: "furniture" "furniture_crt_monitor" 79 [0, MONEY] 0 "dollars" "CRT monitor.";
    FURNITURE_FLIGHT_CASE: "furniture" "furniture_flight_case" 129 [0, MONEY] 0 "dollars" "Flight case.";
    FURNITURE_TEAM_BENCH: "furniture" "furniture_team_bench" 399 [0, MONEY] 0 "dollars" "Team bench.";
    FURNITURE_BALL_RACK: "furniture" "furniture_ball_rack" 119 [0, MONEY] 0 "dollars" "Basketball rack.";
    FURNITURE_BIKE_STAND: "furniture" "furniture_bike_stand" 69 [0, MONEY] 0 "dollars" "Wooden bike stand.";
    FURNITURE_FOOTBALL_HELMET: "furniture" "furniture_football_helmet" 99 [0, MONEY] 0 "dollars" "Football helmet.";
    FURNITURE_WINNERS_CUP: "furniture" "furniture_winners_cup" 45 [0, MONEY] 0 "dollars" "Team trophy.";
    FURNITURE_GYM_VENDING: "furniture" "furniture_gym_vending" 1_099 [0, MONEY] 0 "dollars" "Gym vending machine.";
    FURNITURE_HOUSEBOAT_RUG: "furniture" "furniture_houseboat_rug" 89 [0, MONEY] 0 "dollars" "Houseboat rug.";
    FURNITURE_OIL_LAMP: "furniture" "furniture_oil_lamp" 39 [0, MONEY] 0 "dollars" "Oil lamp.";
    FURNITURE_MODEL_BOAT: "furniture" "furniture_model_boat" 59 [0, MONEY] 0 "dollars" "Boat ornament.";
    FURNITURE_SHELL_BOWL: "furniture" "furniture_shell_bowl" 24 [0, MONEY] 0 "dollars" "Seashell bowl.";
    FURNITURE_WOOD_GATOR: "furniture" "furniture_wood_gator" 79 [0, MONEY] 0 "dollars" "Wooden alligator.";
    FURNITURE_CRAFT_SHELVES: "furniture" "furniture_craft_shelves" 129 [0, MONEY] 0 "dollars" "Craft shelves.";
    FURNITURE_COAST_CABINET: "furniture" "furniture_coast_cabinet" 229 [0, MONEY] 0 "dollars" "Cabin cabinet.";
    FURNITURE_SUNDAY_QUEEN: "furniture" "furniture_sunday_queen" 699 [0, MONEY] 0 "dollars" "Weekend queen bed.";
    FURNITURE_WOOD_ARMOIRE: "furniture" "furniture_wood_armoire" 399 [0, MONEY] 0 "dollars" "Wooden armoire.";
    FURNITURE_SLEEP_TABLE: "furniture" "furniture_sleep_table" 79 [0, MONEY] 0 "dollars" "Bedside stand.";
    FURNITURE_SUNDAY_SEAT: "furniture" "furniture_sunday_seat" 289 [0, MONEY] 0 "dollars" "Bedroom armchair.";
    FURNITURE_BED_TRAY: "furniture" "furniture_bed_tray" 79 [0, MONEY] 0 "dollars" "Rolling bed tray.";
    FURNITURE_SPA_SHELVES: "furniture" "furniture_spa_shelves" 99 [0, MONEY] 0 "dollars" "Bathroom shelves.";
    FURNITURE_BATH_RUG: "furniture" "furniture_bath_rug" 24 [0, MONEY] 0 "dollars" "Large bath mat.";
    FURNITURE_TOWEL_SET: "furniture" "furniture_towel_set" 29 [0, MONEY] 0 "dollars" "Folded towel set.";
    FURNITURE_SPA_CANDLES: "furniture" "furniture_spa_candles" 14 [0, MONEY] 0 "dollars" "Candle set.";
    FURNITURE_SUPPER_TABLE: "furniture" "furniture_supper_table" 239 [0, MONEY] 0 "dollars" "Supper table.";
    FURNITURE_TEA_SOFA: "furniture" "furniture_tea_sofa" 529 [0, MONEY] 0 "dollars" "Tea room loveseat.";
    FURNITURE_TEA_TROLLEY: "furniture" "furniture_tea_trolley" 139 [0, MONEY] 0 "dollars" "Serving trolley.";
    FURNITURE_TEAPOT: "furniture" "furniture_teapot" 24 [0, MONEY] 0 "dollars" "Teapot.";
    FURNITURE_CAKE_STAND: "furniture" "furniture_cake_stand" 29 [0, MONEY] 0 "dollars" "Cake stand.";
    FURNITURE_GEM_COUNTER: "furniture" "furniture_gem_counter" 499 [0, MONEY] 0 "dollars" "Jewelry counter.";
    FURNITURE_GEM_LAMP: "furniture" "furniture_gem_lamp" 79 [0, MONEY] 0 "dollars" "Gem inspection lamp.";
    FURNITURE_NECKLACE_BUST: "furniture" "furniture_necklace_bust" 25 [0, MONEY] 0 "dollars" "Necklace bust.";
    FURNITURE_WATCH_STAND: "furniture" "furniture_watch_stand" 19 [0, MONEY] 0 "dollars" "Watch stand.";
    FURNITURE_GEM_DRAWERS: "furniture" "furniture_gem_drawers" 39 [0, MONEY] 0 "dollars" "Mini drawers.";
    FURNITURE_DIGITAL_CLOCK: "furniture" "furniture_digital_clock" 199 [0, MONEY] 0 "dollars" "Jumbo clock.";
    FURNITURE_CERAMIC_JUG: "furniture" "furniture_ceramic_jug" 19 [0, MONEY] 0 "dollars" "Ceramic jug.";
    FURNITURE_LISTENING_SEAT: "furniture" "furniture_listening_seat" 579 [0, MONEY] 0 "dollars" "Listening loveseat.";
    FURNITURE_VIP_TABLE: "furniture" "furniture_vip_table" 219 [0, MONEY] 0 "dollars" "VIP lounge table.";
    FURNITURE_DISC_RACK: "furniture" "furniture_disc_rack" 35 [0, MONEY] 0 "dollars" "CD rack.";
    FURNITURE_URN_LAMP: "furniture" "furniture_urn_lamp" 69 [0, MONEY] 0 "dollars" "Urn lamp.";
    FURNITURE_SHAG_RUG: "furniture" "furniture_shag_rug" 119 [0, MONEY] 0 "dollars" "Shag rug.";
    FURNITURE_ANTHURIUM: "furniture" "furniture_anthurium" 35 [0, MONEY] 0 "dollars" "Anthurium.";
    FURNITURE_ORCHID: "furniture" "furniture_orchid" 39 [0, MONEY] 0 "dollars" "Potted orchid.";
    FURNITURE_SPIDER_PLANT: "furniture" "furniture_spider_plant" 25 [0, MONEY] 0 "dollars" "Spider plant.";
    FURNITURE_ASPIDISTRA: "furniture" "furniture_aspidistra" 49 [0, MONEY] 0 "dollars" "Cast iron plant.";
    FURNITURE_BROMELIAD: "furniture" "furniture_bromeliad" 29 [0, MONEY] 0 "dollars" "Bromeliad.";
    FURNITURE_AGLAONEMA: "furniture" "furniture_aglaonema" 35 [0, MONEY] 0 "dollars" "Chinese evergreen.";
    FURNITURE_JOINERY_TABLE: "furniture" "furniture_joinery_table" 179 [0, MONEY] 0 "dollars" "Workshop table.";
    FURNITURE_SAWHORSE: "furniture" "furniture_sawhorse" 39 [0, MONEY] 0 "dollars" "Sawhorse.";
    FURNITURE_TABLE_SAW: "furniture" "furniture_table_saw" 379 [0, MONEY] 0 "dollars" "Table saw.";
    FURNITURE_MITER_SAW: "furniture" "furniture_miter_saw" 239 [0, MONEY] 0 "dollars" "Miter saw.";
    FURNITURE_BENCH_VISE: "furniture" "furniture_bench_vise" 69 [0, MONEY] 0 "dollars" "Bench vise.";
    FURNITURE_CORD_REEL: "furniture" "furniture_cord_reel" 49 [0, MONEY] 0 "dollars" "Extension cord reel.";
    FURNITURE_ORACLE_TABLE: "furniture" "furniture_oracle_table" 179 [0, MONEY] 0 "dollars" "Fortune table.";
    FURNITURE_PEW: "furniture" "furniture_pew" 259 [0, MONEY] 0 "dollars" "Pew bench.";
    FURNITURE_GLOW_LANTERN: "furniture" "furniture_glow_lantern" 49 [0, MONEY] 0 "dollars" "Parlor lantern.";
    FURNITURE_CRYSTAL_BALL: "furniture" "furniture_crystal_ball" 35 [0, MONEY] 0 "dollars" "Crystal ball.";
    FURNITURE_SINGING_BOWL: "furniture" "furniture_singing_bowl" 29 [0, MONEY] 0 "dollars" "Singing bowl.";
    FURNITURE_PEACOCK: "furniture" "furniture_peacock" 399 [0, MONEY] 0 "dollars" "Stuffed peacock.";
    FURNITURE_STARTER_SOFA: "furniture" "furniture_starter_sofa" 249 [0, MONEY] 0 "dollars" "Starter sofa.";
    FURNITURE_PLASTIC_TABLE: "furniture" "furniture_plastic_table" 39 [0, MONEY] 0 "dollars" "Plastic table.";
    FURNITURE_PLASTIC_CUPBOARD: "furniture" "furniture_plastic_cupboard" 69 [0, MONEY] 0 "dollars" "Plastic cupboard.";
    FURNITURE_CYLINDER_LAMP: "furniture" "furniture_cylinder_lamp" 25 [0, MONEY] 0 "dollars" "Cylinder lamp.";
    FURNITURE_RUBBER_MAT: "furniture" "furniture_rubber_mat" 12 [0, MONEY] 0 "dollars" "Rubber mat.";
    FURNITURE_SHOP_ANVIL: "furniture" "furniture_shop_anvil" 199 [0, MONEY] 0 "dollars" "Shop anvil.";
    FURNITURE_WHEEL_BALANCER: "furniture" "furniture_wheel_balancer" 949 [0, MONEY] 0 "dollars" "Wheel balancer.";
    FURNITURE_PLASMA_CART: "furniture" "furniture_plasma_cart" 379 [0, MONEY] 0 "dollars" "Plasma cutter cart.";
    FURNITURE_AXLE_STAND: "furniture" "furniture_axle_stand" 29 [0, MONEY] 0 "dollars" "Axle stand.";
    FURNITURE_MX_STAND: "furniture" "furniture_mx_stand" 69 [0, MONEY] 0 "dollars" "Motocross stand.";
    FURNITURE_MX_HELMET: "furniture" "furniture_mx_helmet" 149 [0, MONEY] 0 "dollars" "Motocross helmet.";
    FURNITURE_PREP_TABLE: "furniture" "furniture_prep_table" 169 [0, MONEY] 0 "dollars" "Metal prep table.";
    FURNITURE_STEEL_SINK: "furniture" "furniture_steel_sink" 299 [0, MONEY] 0 "dollars" "Steel sink.";
    FURNITURE_FLAT_GRILL: "furniture" "furniture_flat_grill" 749 [0, MONEY] 0 "dollars" "Commercial grill.";
    FURNITURE_DEEP_FRYER: "furniture" "furniture_deep_fryer" 549 [0, MONEY] 0 "dollars" "Deep fryer.";
    FURNITURE_KETTLE_URN: "furniture" "furniture_kettle_urn" 79 [0, MONEY] 0 "dollars" "Hot water urn.";
    FURNITURE_DISH_RACK: "furniture" "furniture_dish_rack" 19 [0, MONEY] 0 "dollars" "Dish rack.";
    FURNITURE_BALL_RETURN: "furniture" "furniture_ball_return" 899 [0, MONEY] 0 "dollars" "Ball return.";
    FURNITURE_BOWLING_RAMP: "furniture" "furniture_bowling_ramp" 149 [0, MONEY] 0 "dollars" "Bowling ramp.";
    FURNITURE_BOWLING_PIN: "furniture" "furniture_bowling_pin" 14 [0, MONEY] 0 "dollars" "Bowling pin.";
    FURNITURE_DEN_CHAIR: "furniture" "furniture_den_chair" 329 [0, MONEY] 0 "dollars" "Den armchair.";
    FURNITURE_DEN_TABLE: "furniture" "furniture_den_table" 139 [0, MONEY] 0 "dollars" "Wood desk with drawers.";
    FURNITURE_MODULAR_SHELF: "furniture" "furniture_modular_shelf" 115 [0, MONEY] 0 "dollars" "Utility shelving.";
    FURNITURE_MOTOR_BOOKS: "furniture" "furniture_motor_books" 35 [0, MONEY] 0 "dollars" "Car book set.";
    FURNITURE_MODEL_CAR: "furniture" "furniture_model_car" 39 [0, MONEY] 0 "dollars" "Model car.";
    FURNITURE_THROW_BLANKET: "furniture" "furniture_throw_blanket" 29 [0, MONEY] 0 "dollars" "Folded throw.";
    FURNITURE_CANDELABRA: "furniture" "furniture_candelabra" 59 [0, MONEY] 0 "dollars" "Candelabra.";
    FURNITURE_BOUILLOTTE: "furniture" "furniture_bouillotte" 99 [0, MONEY] 0 "dollars" "Bouillotte lamp.";
    FURNITURE_DRUM_LAMP: "furniture" "furniture_drum_lamp" 45 [0, MONEY] 0 "dollars" "Cordless drum lamp.";
    FURNITURE_VANITY_LIGHT: "furniture" "furniture_vanity_light" 49 [0, MONEY] 0 "dollars" "Vanity ring light.";
    FURNITURE_POLY_SHELVES: "furniture" "furniture_poly_shelves" 59 [0, MONEY] 0 "dollars" "Plastic shelving.";
    FURNITURE_STEP_PLATFORM: "furniture" "furniture_step_platform" 39 [0, MONEY] 0 "dollars" "Step platform.";
    FURNITURE_FLATBED_CART: "furniture" "furniture_flatbed_cart" 89 [0, MONEY] 0 "dollars" "Flatbed cart.";
    FURNITURE_PRESSURE_WASHER: "furniture" "furniture_pressure_washer" 169 [0, MONEY] 0 "dollars" "Pressure washer.";
    FURNITURE_MOP_BUCKET: "furniture" "furniture_mop_bucket" 29 [0, MONEY] 0 "dollars" "Mop bucket.";
    FURNITURE_POLY_BASKET: "furniture" "furniture_poly_basket" 12 [0, MONEY] 0 "dollars" "Plastic basket.";
    FURNITURE_BONSAI: "furniture" "furniture_bonsai" 69 [0, MONEY] 0 "dollars" "Bonsai tree.";
    FURNITURE_SUCCULENT: "furniture" "furniture_succulent" 15 [0, MONEY] 0 "dollars" "Potted succulent.";
    FURNITURE_PHILODENDRON: "furniture" "furniture_philodendron" 39 [0, MONEY] 0 "dollars" "Philodendron.";
    FURNITURE_PARSLEY: "furniture" "furniture_parsley" 9 [0, MONEY] 0 "dollars" "Potted parsley.";
    FURNITURE_ROSES: "furniture" "furniture_roses" 35 [0, MONEY] 0 "dollars" "Roses in a pitcher.";
    FURNITURE_EDIT_DESK: "furniture" "furniture_edit_desk" 199 [0, MONEY] 0 "dollars" "Editing desk.";
    FURNITURE_EDIT_CHAIR: "furniture" "furniture_edit_chair" 129 [0, MONEY] 0 "dollars" "Editing chair.";
    FURNITURE_GEAR_DRAWERS: "furniture" "furniture_gear_drawers" 99 [0, MONEY] 0 "dollars" "Equipment drawers.";
    FURNITURE_FILM_CAMERA: "furniture" "furniture_film_camera" 149 [0, MONEY] 0 "dollars" "Film camera.";
    FURNITURE_STUDIO_REFLECTOR: "furniture" "furniture_studio_reflector" 39 [0, MONEY] 0 "dollars" "Studio reflector.";
    FURNITURE_MAKEUP_CASE: "furniture" "furniture_makeup_case" 45 [0, MONEY] 0 "dollars" "Makeup case.";
    FURNITURE_GAME_NIGHT_TABLE: "furniture" "furniture_game_night_table" 179 [0, MONEY] 0 "dollars" "Game night table.";
    FURNITURE_PLAYER_CHAIR: "furniture" "furniture_player_chair" 49 [0, MONEY] 0 "dollars" "Game night chair.";
    FURNITURE_CRONYISM_GAME: "furniture" "furniture_cronyism_game" 24 [0, MONEY] 0 "dollars" "Cronyism board game.";
    FURNITURE_PARTY_MAT: "furniture" "furniture_party_mat" 19 [0, MONEY] 0 "dollars" "Party game mat.";
    FURNITURE_CANDY_BOWL: "furniture" "furniture_candy_bowl" 12 [0, MONEY] 0 "dollars" "Candy bowl.";
    FURNITURE_TORCHIERE: "furniture" "furniture_torchiere" 79 [0, MONEY] 0 "dollars" "Brass floor lamp.";
    FURNITURE_RECORD_CONSOLE: "furniture" "furniture_record_console" 149 [0, MONEY] 0 "dollars" "Carved console table.";
    FURNITURE_LISTENING_CHAIR: "furniture" "furniture_listening_chair" 299 [0, MONEY] 0 "dollars" "Tufted listening chair.";
    FURNITURE_TURNTABLE_CASE: "furniture" "furniture_turntable_case" 69 [0, MONEY] 0 "dollars" "Audio control box.";
    FURNITURE_SHELF_STEREO: "furniture" "furniture_shelf_stereo" 159 [0, MONEY] 0 "dollars" "Cassette boombox.";
    FURNITURE_TAPE_RECORDER: "furniture" "furniture_tape_recorder" 59 [0, MONEY] 0 "dollars" "Tape recorder.";
    FURNITURE_BAKE_TABLE: "furniture" "furniture_bake_table" 119 [0, MONEY] 0 "dollars" "Bake sale table.";
    FURNITURE_CASH_REGISTER: "furniture" "furniture_cash_register" 189 [0, MONEY] 0 "dollars" "Cash register.";
    FURNITURE_PASTRY_DISPLAY: "furniture" "furniture_pastry_display" 159 [0, MONEY] 0 "dollars" "Pastry display.";
    FURNITURE_BREAD_BASKET: "furniture" "furniture_bread_basket" 12 [0, MONEY] 0 "dollars" "Bread basket.";
    FURNITURE_CAKE_DOME: "furniture" "furniture_cake_dome" 29 [0, MONEY] 0 "dollars" "Cake dome.";
    FURNITURE_COFFEE_CARAFE: "furniture" "furniture_coffee_carafe" 19 [0, MONEY] 0 "dollars" "Coffee carafe.";
    FURNITURE_BOOK_CLUB_CASE: "furniture" "furniture_book_club_case" 219 [0, MONEY] 0 "dollars" "Library bookcase.";
    FURNITURE_BOOK_CLUB_CHAIR: "furniture" "furniture_book_club_chair" 329 [0, MONEY] 0 "dollars" "Library armchair.";
    FURNITURE_BOOK_CLUB_TABLE: "furniture" "furniture_book_club_table" 89 [0, MONEY] 0 "dollars" "Library side table.";
    FURNITURE_READER_LAMP: "furniture" "furniture_reader_lamp" 45 [0, MONEY] 0 "dollars" "Swing reading lamp.";
    FURNITURE_ARCHITECTURE_BOOKS: "furniture" "furniture_architecture_books" 49 [0, MONEY] 0 "dollars" "Architecture books.";
    FURNITURE_CARD_INDEX: "furniture" "furniture_card_index" 19 [0, MONEY] 0 "dollars" "Card index.";
    FURNITURE_TASTING_TABLE: "furniture" "furniture_tasting_table" 219 [0, MONEY] 0 "dollars" "Wine tasting table.";
    FURNITURE_TASTING_CHAIR: "furniture" "furniture_tasting_chair" 69 [0, MONEY] 0 "dollars" "Cellar chair.";
    FURNITURE_WINE_ROW: "furniture" "furniture_wine_row" 59 [0, MONEY] 0 "dollars" "Wine bottle set.";
    FURNITURE_SANGRIA: "furniture" "furniture_sangria" 24 [0, MONEY] 0 "dollars" "Sangria pitcher.";
    FURNITURE_DINNER_CANDLE: "furniture" "furniture_dinner_candle" 15 [0, MONEY] 0 "dollars" "Dinner candlestick.";
    FURNITURE_TERRARIUM_STAND: "furniture" "furniture_terrarium_stand" 169 [0, MONEY] 0 "dollars" "Terrarium console.";
    FURNITURE_REPTILE_TANK: "furniture" "furniture_reptile_tank" 129 [0, MONEY] 0 "dollars" "Reptile terrarium.";
    FURNITURE_SNAKE_RACK: "furniture" "furniture_snake_rack" 259 [0, MONEY] 0 "dollars" "Snake enclosure rack.";
    FURNITURE_PARROT_CAGE: "furniture" "furniture_parrot_cage" 99 [0, MONEY] 0 "dollars" "Round wire cage.";
    FURNITURE_PET_CRATE: "furniture" "furniture_pet_crate" 69 [0, MONEY] 0 "dollars" "Pet crate.";
    FURNITURE_TERMINAL_BENCH: "furniture" "furniture_terminal_bench" 219 [0, MONEY] 0 "dollars" "Airport lounge bench.";
    FURNITURE_TERMINAL_TABLE: "furniture" "furniture_terminal_table" 139 [0, MONEY] 0 "dollars" "Terminal coffee table.";
    FURNITURE_TERMINAL_RACK: "furniture" "furniture_terminal_rack" 59 [0, MONEY] 0 "dollars" "Lounge magazine stand.";
    FURNITURE_AIRPORT_CART: "furniture" "furniture_airport_cart" 159 [0, MONEY] 0 "dollars" "Airport luggage cart.";
    FURNITURE_TRAVEL_CASE: "furniture" "furniture_travel_case" 89 [0, MONEY] 0 "dollars" "Travel case.";
    FURNITURE_TRAVEL_GUIDES: "furniture" "furniture_travel_guides" 35 [0, MONEY] 0 "dollars" "Travel guides.";
    FURNITURE_STUDIO_HEADPHONES: "furniture" "furniture_studio_headphones" 89 [0, MONEY] 0 "dollars" "Studio headphones.";
    FURNITURE_CELLAR_RACK: "furniture" "furniture_cellar_rack" 99 [0, MONEY] 0 "dollars" "Cellar bottle rack.";
    FURNITURE_ARCADE_UPRIGHT: "furniture" "furniture_arcade_upright" 1_199 [0, MONEY] 0 "dollars" "Upright arcade.";
    FURNITURE_ARCADE_STOOL: "furniture" "furniture_arcade_stool" 59 [0, MONEY] 0 "dollars" "Arcade stool.";
    FURNITURE_ARCADE_SODA: "furniture" "furniture_arcade_soda" 949 [0, MONEY] 0 "dollars" "Soda machine.";
    FURNITURE_ARCADE_CANDY: "furniture" "furniture_arcade_candy" 89 [0, MONEY] 0 "dollars" "Candy counter display.";
    FURNITURE_ARCADE_PRIZES: "furniture" "furniture_arcade_prizes" 369 [0, MONEY] 0 "dollars" "Prize showcase.";
    FURNITURE_ARCADE_BEAR: "furniture" "furniture_arcade_bear" 19 [0, MONEY] 0 "dollars" "Prize teddy.";
    FURNITURE_WARD_BED: "furniture" "furniture_ward_bed" 1_499 [0, MONEY] 0 "dollars" "Recovery bed.";
    FURNITURE_WARD_CART: "furniture" "furniture_ward_cart" 349 [0, MONEY] 0 "dollars" "Clinic cart.";
    FURNITURE_WARD_VISITOR: "furniture" "furniture_ward_visitor" 99 [0, MONEY] 0 "dollars" "Waiting room chair.";
    FURNITURE_WARD_MONITOR: "furniture" "furniture_ward_monitor" 379 [0, MONEY] 0 "dollars" "Bedside monitor.";
    FURNITURE_WARD_STORAGE: "furniture" "furniture_ward_storage" 29 [0, MONEY] 0 "dollars" "Clinic supply bin.";
    FURNITURE_WARD_SCALE: "furniture" "furniture_ward_scale" 129 [0, MONEY] 0 "dollars" "Clinic scale.";
    FURNITURE_NIGHT_OFFICE_DESK: "furniture" "furniture_night_office_desk" 269 [0, MONEY] 0 "dollars" "Night shift desk.";
    FURNITURE_NIGHT_OFFICE_CHAIR: "furniture" "furniture_night_office_chair" 169 [0, MONEY] 0 "dollars" "Overtime chair.";
    FURNITURE_NIGHT_OFFICE_FILE: "furniture" "furniture_night_office_file" 149 [0, MONEY] 0 "dollars" "Archive drawers.";
    FURNITURE_NIGHT_OFFICE_FAX: "furniture" "furniture_night_office_fax" 129 [0, MONEY] 0 "dollars" "Fax machine.";
    FURNITURE_NIGHT_OFFICE_RACK: "furniture" "furniture_night_office_rack" 69 [0, MONEY] 0 "dollars" "Shift coat rack.";
    FURNITURE_NIGHT_OFFICE_COFFEE: "furniture" "furniture_night_office_coffee" 1_049 [0, MONEY] 0 "dollars" "Coffee vending machine.";
    FURNITURE_SUNROOM_LOVESEAT: "furniture" "furniture_sunroom_loveseat" 549 [0, MONEY] 0 "dollars" "Sunroom loveseat.";
    FURNITURE_SUNROOM_WICKER: "furniture" "furniture_sunroom_wicker" 149 [0, MONEY] 0 "dollars" "Wicker lounge chair.";
    FURNITURE_SUNROOM_COFFEE: "furniture" "furniture_sunroom_coffee" 169 [0, MONEY] 0 "dollars" "Sunroom coffee table.";
    FURNITURE_SUNROOM_LAMP: "furniture" "furniture_sunroom_lamp" 89 [0, MONEY] 0 "dollars" "Sunroom floor lamp.";
    FURNITURE_SUNROOM_BIRD: "furniture" "furniture_sunroom_bird" 29 [0, MONEY] 0 "dollars" "Garden bird ornament.";
    FURNITURE_SUNROOM_FAN: "furniture" "furniture_sunroom_fan" 59 [0, MONEY] 0 "dollars" "Sunroom fan.";
    FURNITURE_BEDSIDE_PERCH: "furniture" "furniture_bedside_perch" 49 [0, MONEY] 0 "dollars" "Small bedside table.";
    FURNITURE_BEDSIDE_BOX_LIGHT: "furniture" "furniture_bedside_box_light" 29 [0, MONEY] 0 "dollars" "Box shade lamp.";
    FURNITURE_BEDSIDE_RADIO: "furniture" "furniture_bedside_radio" 25 [0, MONEY] 0 "dollars" "Bedside radio.";
    FURNITURE_BEDSIDE_CUSHION: "furniture" "furniture_bedside_cushion" 15 [0, MONEY] 0 "dollars" "Throw cushion.";
    FURNITURE_BEDSIDE_BASKET: "furniture" "furniture_bedside_basket" 19 [0, MONEY] 0 "dollars" "Wicker catchall.";
    FURNITURE_BEDSIDE_BOOKS: "furniture" "furniture_bedside_books" 29 [0, MONEY] 0 "dollars" "Self-care books.";
    FURNITURE_STUDY_DESK: "furniture" "furniture_study_desk" 99 [0, MONEY] 0 "dollars" "Student desk.";
    FURNITURE_STUDY_CHAIR: "furniture" "furniture_study_chair" 89 [0, MONEY] 0 "dollars" "Study chair.";
    FURNITURE_STUDY_LIGHT: "furniture" "furniture_study_light" 35 [0, MONEY] 0 "dollars" "Study lamp.";
    FURNITURE_STUDY_TRAY: "furniture" "furniture_study_tray" 12 [0, MONEY] 0 "dollars" "Letter tray.";
    FURNITURE_STUDY_LAPTOP: "furniture" "furniture_study_laptop" 449 [0, MONEY] 0 "dollars" "Student laptop.";
    FURNITURE_STUDY_BIN: "furniture" "furniture_study_bin" 15 [0, MONEY] 0 "dollars" "Desk wastebasket.";
    FURNITURE_COUNTER_MICROWAVE: "furniture" "furniture_counter_microwave" 89 [0, MONEY] 0 "dollars" "Countertop microwave.";
    FURNITURE_COUNTER_COFFEE: "furniture" "furniture_counter_coffee" 89 [0, MONEY] 0 "dollars" "Espresso machine.";
    FURNITURE_COUNTER_PRESS: "furniture" "furniture_counter_press" 25 [0, MONEY] 0 "dollars" "Manual citrus press.";
    FURNITURE_COUNTER_MUGS: "furniture" "furniture_counter_mugs" 15 [0, MONEY] 0 "dollars" "Six coffee mugs.";
    FURNITURE_COUNTER_ROLL: "furniture" "furniture_counter_roll" 6 [0, MONEY] 0 "dollars" "Paper towel roll.";
    FURNITURE_PAIR_TABLE: "furniture" "furniture_pair_table" 119 [0, MONEY] 0 "dollars" "Two-seat dining table.";
    FURNITURE_PAIR_CHAIR: "furniture" "furniture_pair_chair" 49 [0, MONEY] 0 "dollars" "Wood dining chair.";
    FURNITURE_PAIR_SERVING_TRAY: "furniture" "furniture_pair_serving_tray" 19 [0, MONEY] 0 "dollars" "Wood serving tray.";
    FURNITURE_PAIR_BOWLS: "furniture" "furniture_pair_bowls" 19 [0, MONEY] 0 "dollars" "Nesting bowls.";
    FURNITURE_PAIR_CADDY: "furniture" "furniture_pair_caddy" 15 [0, MONEY] 0 "dollars" "Condiment caddy.";
    FURNITURE_PAIR_CANDLE: "furniture" "furniture_pair_candle" 9 [0, MONEY] 0 "dollars" "Dinner candle.";
    FURNITURE_THEATER_CABINET: "furniture" "furniture_theater_cabinet" 89 [0, MONEY] 0 "dollars" "Rolling media drawers.";
    FURNITURE_THEATER_TV: "furniture" "furniture_theater_tv" 59 [0, MONEY] 0 "dollars" "Retro antenna TV.";
    FURNITURE_THEATER_SPEAKER: "furniture" "furniture_theater_speaker" 159 [0, MONEY] 0 "dollars" "Tower speaker.";
    FURNITURE_THEATER_DVD_PLAYER: "furniture" "furniture_theater_dvd_player" 49 [0, MONEY] 0 "dollars" "DVD player.";
    FURNITURE_THEATER_DVD_ROW: "furniture" "furniture_theater_dvd_row" 35 [0, MONEY] 0 "dollars" "DVD collection.";
    FURNITURE_THEATER_SEAT: "furniture" "furniture_theater_seat" 119 [0, MONEY] 0 "dollars" "Cushioned movie chair.";
    FURNITURE_PREP_BOARD: "furniture" "furniture_prep_board" 19 [0, MONEY] 0 "dollars" "Cutting board.";
    FURNITURE_PREP_BLOCK: "furniture" "furniture_prep_block" 59 [0, MONEY] 0 "dollars" "Kitchen knife block.";
    FURNITURE_PREP_HERB_JAR: "furniture" "furniture_prep_herb_jar" 8 [0, MONEY] 0 "dollars" "Herb jar.";
    FURNITURE_PREP_PAN: "furniture" "furniture_prep_pan" 29 [0, MONEY] 0 "dollars" "Frying pan.";
    FURNITURE_PREP_PLATES: "furniture" "furniture_prep_plates" 25 [0, MONEY] 0 "dollars" "Dinner plate stack.";
    FURNITURE_PREP_HOLDER: "furniture" "furniture_prep_holder" 15 [0, MONEY] 0 "dollars" "Cooking utensil crock.";
    FURNITURE_CLOSET_DRAWERS: "furniture" "furniture_closet_drawers" 179 [0, MONEY] 0 "dollars" "Bedroom chest of drawers.";
    FURNITURE_CLOSET_HAMPER: "furniture" "furniture_closet_hamper" 25 [0, MONEY] 0 "dollars" "Clothes hamper.";
    FURNITURE_CLOSET_TUB: "furniture" "furniture_closet_tub" 19 [0, MONEY] 0 "dollars" "Closet organizer tray.";
    FURNITURE_CLOSET_SHOES: "furniture" "furniture_closet_shoes" 6 [0, MONEY] 0 "dollars" "Shoe box.";
    FURNITURE_CLOSET_CHAIR: "furniture" "furniture_closet_chair" 69 [0, MONEY] 0 "dollars" "Dressing chair.";
    FURNITURE_JAM_STOOL: "furniture" "furniture_jam_stool" 49 [0, MONEY] 0 "dollars" "Practice stool.";
    FURNITURE_JAM_ACOUSTIC: "furniture" "furniture_jam_acoustic" 149 [0, MONEY] 0 "dollars" "Acoustic guitar.";
    FURNITURE_JAM_MIC: "furniture" "furniture_jam_mic" 89 [0, MONEY] 0 "dollars" "Recording microphone.";
    FURNITURE_JAM_KEYS: "furniture" "furniture_jam_keys" 199 [0, MONEY] 0 "dollars" "Practice keyboard.";
    FURNITURE_CLOSET_BAG: "furniture" "furniture_closet_bag" 39 [0, MONEY] 0 "dollars" "Garment bag.";
    FURNITURE_JAM_ELECTRIC: "furniture" "furniture_jam_electric" 249 [0, MONEY] 0 "dollars" "Electric guitar.";
    FURNITURE_JAM_PHONES: "furniture" "furniture_jam_phones" 59 [0, MONEY] 0 "dollars" "Practice headphones.";
    FURNITURE_FAN_SEAT: "furniture" "furniture_fan_seat" 239 [0, MONEY] 0 "dollars" "Courtside armchair.";
    FURNITURE_FAN_TABLE: "furniture" "furniture_fan_table" 159 [0, MONEY] 0 "dollars" "Trophy console.";
    FURNITURE_FAN_GOLF: "furniture" "furniture_fan_golf" 119 [0, MONEY] 0 "dollars" "Golf bag.";
    FURNITURE_FAN_HOOPS: "furniture" "furniture_fan_hoops" 29 [0, MONEY] 0 "dollars" "Empty display case.";
    FURNITURE_FAN_FOOTBALL: "furniture" "furniture_fan_football" 79 [0, MONEY] 0 "dollars" "Signed football.";
    FURNITURE_FAN_PRIZE: "furniture" "furniture_fan_prize" 49 [0, MONEY] 0 "dollars" "Championship trophy.";
    FURNITURE_BATH_PERCH: "furniture" "furniture_bath_perch" 39 [0, MONEY] 0 "dollars" "Bathroom stool.";
    FURNITURE_BATH_ROLL: "furniture" "furniture_bath_roll" 12 [0, MONEY] 0 "dollars" "Rolled bath towel.";
    FURNITURE_BATH_TISSUE: "furniture" "furniture_bath_tissue" 5 [0, MONEY] 0 "dollars" "Tissue box.";
    FURNITURE_BATH_PUMP: "furniture" "furniture_bath_pump" 8 [0, MONEY] 0 "dollars" "Hand soap bottle.";
    FURNITURE_BATH_TOILETRIES: "furniture" "furniture_bath_toiletries" 25 [0, MONEY] 0 "dollars" "Guest toiletries.";
    FURNITURE_BATH_PAPER: "furniture" "furniture_bath_paper" 12 [0, MONEY] 0 "dollars" "Spare toilet rolls.";

    CAT: "pets" "cat" 1_500 [0, MONEY] 0 "dollars" "Rescue cat.";
    DOG: "pets" "dog" 3_000 [0, MONEY] 0 "dollars" "Labrador.";
    MACAW: "pets" "macaw" 15_000 [0, MONEY] 0 "dollars" "Blue-and-yellow macaw.";
    IGUANA: "pets" "iguana" 10_000 [0, MONEY] 0 "dollars" "Green iguana.";
    PET_BENGAL_TIGER: "pets" "pet_bengal_tiger" 3_000_000 [0, MONEY] 0 "dollars" "Bengal tiger.";
    PET_BLACK_PANTHER: "pets" "pet_black_panther" 1_500_000 [0, MONEY] 0 "dollars" "Black panther.";
    PET_FLORIDA_PANTHER: "pets" "pet_florida_panther" 1_000_000 [0, MONEY] 0 "dollars" "Florida panther.";
    PET_BOBCAT: "pets" "pet_bobcat" 175_000 [0, MONEY] 0 "dollars" "Bobcat.";
    PET_BLACK_BEAR: "pets" "pet_black_bear" 750_000 [0, MONEY] 0 "dollars" "Black bear.";
    PET_POLAR_BEAR: "pets" "pet_polar_bear" 2_500_000 [0, MONEY] 0 "dollars" "Polar bear.";
    PET_COYOTE: "pets" "pet_coyote" 85_000 [0, MONEY] 0 "dollars" "Coyote.";
    PET_GOLDEN_FOX: "pets" "pet_golden_fox" 500_000 [0, MONEY] 0 "dollars" "Rare golden fox.";
    PET_TWO_HEADED_ALLIGATOR: "pets" "pet_two_headed_alligator" 5_000_000 [0, MONEY] 0 "dollars" "Two-headed alligator.";
    PET_ALLIGATOR: "pets" "pet_alligator" 250_000 [0, MONEY] 0 "dollars" "American alligator.";
    PET_CROCODILE: "pets" "pet_crocodile" 350_000 [0, MONEY] 0 "dollars" "American crocodile.";
    PET_CAIMAN: "pets" "pet_caiman" 125_000 [0, MONEY] 0 "dollars" "Spectacled caiman.";
    PET_BURMESE_PYTHON: "pets" "pet_burmese_python" 95_000 [0, MONEY] 0 "dollars" "Burmese python.";
    PET_CORN_SNAKE: "pets" "pet_corn_snake" 5_000 [0, MONEY] 0 "dollars" "Corn snake.";
    PET_KING_SNAKE: "pets" "pet_king_snake" 8_000 [0, MONEY] 0 "dollars" "King snake.";
    PET_SNAPPING_TURTLE: "pets" "pet_snapping_turtle" 35_000 [0, MONEY] 0 "dollars" "Snapping turtle.";
    PET_RED_IGUANA: "pets" "pet_red_iguana" 45_000 [0, MONEY] 0 "dollars" "Red iguana.";
    PET_BEDAZZLED_TORTOISE: "pets" "pet_bedazzled_tortoise" 250_000 [0, MONEY] 0 "dollars" "Bedazzled tortoise.";
    PET_GERMAN_SHEPHERD: "pets" "pet_german_shepherd" 4_500 [0, MONEY] 0 "dollars" "German shepherd.";
    PET_ROTTWEILER: "pets" "pet_rottweiler" 5_000 [0, MONEY] 0 "dollars" "Rottweiler.";
    PET_DOBERMAN: "pets" "pet_doberman" 5_250 [0, MONEY] 0 "dollars" "Doberman.";
    PET_PIT_BULL: "pets" "pet_pit_bull" 3_000 [0, MONEY] 0 "dollars" "Pit bull.";
    PET_FRENCH_BULLDOG: "pets" "pet_french_bulldog" 4_500 [0, MONEY] 0 "dollars" "French bulldog.";
    PET_BOXER: "pets" "pet_boxer" 3_500 [0, MONEY] 0 "dollars" "Boxer.";
    PET_CHIHUAHUA: "pets" "pet_chihuahua" 2_500 [0, MONEY] 0 "dollars" "Chihuahua.";
    PET_DACHSHUND: "pets" "pet_dachshund" 2_750 [0, MONEY] 0 "dollars" "Dachshund.";
    PET_BORDER_COLLIE: "pets" "pet_border_collie" 4_250 [0, MONEY] 0 "dollars" "Border collie.";
    PET_AUSTRALIAN_SHEPHERD: "pets" "pet_australian_shepherd" 4_500 [0, MONEY] 0 "dollars" "Australian shepherd.";
    PET_BELGIAN_MALINOIS: "pets" "pet_belgian_malinois" 5_500 [0, MONEY] 0 "dollars" "Belgian Malinois.";
    PET_POODLE: "pets" "pet_poodle" 3_750 [0, MONEY] 0 "dollars" "Poodle.";
    PET_YORKSHIRE_TERRIER: "pets" "pet_yorkshire_terrier" 3_250 [0, MONEY] 0 "dollars" "Yorkshire terrier.";
    PET_MALTESE: "pets" "pet_maltese" 3_500 [0, MONEY] 0 "dollars" "Maltese.";
    PET_AMERICAN_SHORTHAIR: "pets" "pet_american_shorthair" 2_500 [0, MONEY] 0 "dollars" "American shorthair.";
    PET_SCARLET_MACAW: "pets" "pet_scarlet_macaw" 22_500 [0, MONEY] 0 "dollars" "Scarlet macaw.";
    PET_COCKATOO: "pets" "pet_cockatoo" 20_000 [0, MONEY] 0 "dollars" "Cockatoo.";
    PET_AMAZON_PARROT: "pets" "pet_amazon_parrot" 18_000 [0, MONEY] 0 "dollars" "Amazon parrot.";
    PET_PARAKEET: "pets" "pet_parakeet" 7_500 [0, MONEY] 0 "dollars" "Parakeet.";
    PET_CAPUCHIN: "pets" "pet_capuchin" 75_000 [0, MONEY] 0 "dollars" "Capuchin monkey.";
    PET_CHIMPANZEE: "pets" "pet_chimpanzee" 300_000 [0, MONEY] 0 "dollars" "Chimpanzee.";
    PET_RHESUS_MONKEY: "pets" "pet_rhesus_monkey" 120_000 [0, MONEY] 0 "dollars" "Rhesus monkey.";
    PET_PEACOCK: "pets" "pet_peacock" 35_000 [0, MONEY] 0 "dollars" "Peacock.";
    PET_FLAMINGO: "pets" "pet_flamingo" 30_000 [0, MONEY] 0 "dollars" "Flamingo.";
    PET_BARN_OWL: "pets" "pet_barn_owl" 25_000 [0, MONEY] 0 "dollars" "Barn owl.";
    PET_BALD_EAGLE: "pets" "pet_bald_eagle" 150_000 [0, MONEY] 0 "dollars" "Bald eagle.";
    PET_RIVER_OTTER: "pets" "pet_river_otter" 60_000 [0, MONEY] 0 "dollars" "River otter.";
    PET_RACCOON: "pets" "pet_raccoon" 15_000 [0, MONEY] 0 "dollars" "Raccoon.";
    PET_RED_FOX: "pets" "pet_red_fox" 40_000 [0, MONEY] 0 "dollars" "Red fox.";
    PET_ARMADILLO: "pets" "pet_armadillo" 12_500 [0, MONEY] 0 "dollars" "Armadillo.";
    PET_RABBIT: "pets" "pet_rabbit" 5_000 [0, MONEY] 0 "dollars" "Rabbit.";

    SLEEP_HOURS: "home_life" "sleep_hours" 8 [1, 23] 0 "in-game hours" "How far ahead the wake time starts when you sleep in a bed (Left and Right change it there).";
    MEAL_MINUTES: "home_life" "meal_minutes" 15 [0, 240] 0 "in-game minutes" "Time that passes when you eat at a fridge, have a meal from staff or a drink at a bar.";
    SHOWER_MINUTES: "home_life" "shower_minutes" 20 [0, 240] 0 "in-game minutes" "Time that passes in the shower.";
    WORKOUT_MINUTES: "home_life" "workout_minutes" 45 [0, 240] 0 "in-game minutes" "Time that passes at a Work out spot.";
    STAMINA_GAIN: "home_life" "workout_stamina_gain" 2 [1, 20] 0 "points of 100" "Stamina the first Work out of each in-game day adds, for good.";

    BIZ_BUMP_PRICE: "businesses" "bump_and_grind_coffee_price" 25_000 [0, MONEY] 0 "dollars" "Bump & Grind Coffee.";
    BIZ_BUMP_DAY: "businesses" "bump_and_grind_coffee_per_day" 358 [0, DAILY] 0 "dollars a day" "Bump & Grind Coffee's takings.";
    BIZ_WASH_PRICE: "businesses" "ron_car_wash_price" 60_000 [0, MONEY] 0 "dollars" "RON Car Wash - Salton.";
    BIZ_WASH_DAY: "businesses" "ron_car_wash_per_day" 858 [0, DAILY] 0 "dollars a day" "RON Car Wash - Salton's takings.";
    BIZ_RIVERBANK_PRICE: "businesses" "riverbank_waterside_bar_price" 120_000 [0, MONEY] 0 "dollars" "Riverbank Waterside Bar.";
    BIZ_RIVERBANK_DAY: "businesses" "riverbank_waterside_bar_per_day" 1_715 [0, DAILY] 0 "dollars a day" "Riverbank Waterside Bar's takings.";
    BIZ_ANCHOR_PRICE: "businesses" "rusty_anchor_price" 250_000 [0, MONEY] 0 "dollars" "The Rusty Anchor.";
    BIZ_ANCHOR_DAY: "businesses" "rusty_anchor_per_day" 3_572 [0, DAILY] 0 "dollars a day" "The Rusty Anchor's takings.";
    BIZ_CUSTOMS_PRICE: "businesses" "vice_auto_customs_price" 450_000 [0, MONEY] 0 "dollars" "Vice Auto Customs.";
    BIZ_CUSTOMS_DAY: "businesses" "vice_auto_customs_per_day" 6_429 [0, DAILY] 0 "dollars a day" "Vice Auto Customs' takings.";
    BIZ_VAULT_PRICE: "businesses" "the_vault_price" 750_000 [0, MONEY] 0 "dollars" "The Vault.";
    BIZ_VAULT_DAY: "businesses" "the_vault_per_day" 10_715 [0, DAILY] 0 "dollars a day" "The Vault's takings.";
    BIZ_CABARET_PRICE: "businesses" "delights_cabaret_price" 900_000 [0, MONEY] 0 "dollars" "Delights Cabaret.";
    BIZ_CABARET_DAY: "businesses" "delights_cabaret_per_day" 12_858 [0, DAILY] 0 "dollars a day" "Delights Cabaret's takings.";
    BIZ_DYNAMIX_PRICE: "businesses" "dynamix_fitness_price" 300_000 [0, MONEY] 0 "dollars" "Dynamix Fitness partnership.";
    BIZ_DYNAMIX_DAY: "businesses" "dynamix_fitness_per_day" 4_286 [0, DAILY] 0 "dollars a day" "Dynamix Fitness partnership takings.";
    BIZ_BAYSIDE_PRICE: "businesses" "bayside_247_price" 80_000 [0, MONEY] 0 "dollars" "247 - Bayside partnership.";
    BIZ_BAYSIDE_DAY: "businesses" "bayside_247_per_day" 1_143 [0, DAILY] 0 "dollars a day" "247 - Bayside partnership takings.";
    BIZ_ELECTRIC_PRICE: "businesses" "electric_boulevard_price" 200_000 [0, MONEY] 0 "dollars" "Electric Boulevard partnership.";
    BIZ_ELECTRIC_DAY: "businesses" "electric_boulevard_per_day" 2_858 [0, DAILY] 0 "dollars a day" "Electric Boulevard partnership takings.";
    BIZ_EMPOWERED_PRICE: "businesses" "empowered_electronics_price" 180_000 [0, MONEY] 0 "dollars" "Empowered Electronics partnership.";
    BIZ_EMPOWERED_DAY: "businesses" "empowered_electronics_per_day" 2_572 [0, DAILY] 0 "dollars a day" "Empowered Electronics partnership takings.";
    BIZ_LIQUOR_PRICE: "businesses" "liquor_store_nw_1st_price" 100_000 [0, MONEY] 0 "dollars" "Liquor Store partnership.";
    BIZ_LIQUOR_DAY: "businesses" "liquor_store_nw_1st_per_day" 1_429 [0, DAILY] 0 "dollars a day" "Liquor Store partnership takings.";
    BIZ_PEEWEES_PRICE: "businesses" "peewees_belville_price" 150_000 [0, MONEY] 0 "dollars" "Peewees - Belville partnership.";
    BIZ_PEEWEES_DAY: "businesses" "peewees_belville_per_day" 2_143 [0, DAILY] 0 "dollars a day" "Peewees - Belville partnership takings.";
    BIZ_SALON_PRICE: "businesses" "salon_belle_price" 50_000 [0, MONEY] 0 "dollars" "Salon Belle partnership.";
    BIZ_SALON_DAY: "businesses" "salon_belle_per_day" 715 [0, DAILY] 0 "dollars a day" "Salon Belle partnership takings.";
    BIZ_PANDAMART_PRICE: "businesses" "pandamart_price" 500_000_000 [0, MONEY] 0 "dollars" "Buy PandaMart outright.";
    BIZ_PANDAMART_DAY: "businesses" "pandamart_per_day" 2_500_000 [0, DAILY] 0 "dollars a day" "PandaMart dividend paid into BuckMe.";
    TAKINGS_WAIT_DAYS: "businesses" "takings_wait_days" 2 [1, 30] 0 "in-game days" "The most days of takings a business keeps for you to collect.";
    BIZ_EXPENSE_PERCENT: "businesses" "operating_expense_percent" 30 [0, 100] 0 "percent" "Operating costs deducted from legal business gross revenue.";
    AUTO_COLLECT: "businesses" "auto_collect" 1 [0, 1] 0 "switch" "Automatic daily business payments. 1 enables them, 0 keeps manual collection only.";

    UP_BUMP_1: "business_upgrades" "bump_and_grind_coffee_upgrade_1" 750 [0, MONEY] 0 "dollars" "Bump & Grind Coffee: Longer opening hours.";
    UP_BUMP_2: "business_upgrades" "bump_and_grind_coffee_upgrade_2" 900 [0, MONEY] 0 "dollars" "Bump & Grind Coffee: Pastry counter.";
    UP_BUMP_SAFE: "business_upgrades" "bump_and_grind_coffee_night_safe" 500 [0, MONEY] 0 "dollars" "Bump & Grind Coffee: Night safe.";
    UP_WASH_1: "business_upgrades" "ron_car_wash_upgrade_1" 1_800 [0, MONEY] 0 "dollars" "RON Car Wash: Second wash bay.";
    UP_WASH_2: "business_upgrades" "ron_car_wash_upgrade_2" 2_160 [0, MONEY] 0 "dollars" "RON Car Wash: Detailing service.";
    UP_WASH_SAFE: "business_upgrades" "ron_car_wash_night_safe" 1_200 [0, MONEY] 0 "dollars" "RON Car Wash: Night safe.";
    UP_RIVERBANK_1: "business_upgrades" "riverbank_waterside_bar_upgrade_1" 3_600 [0, MONEY] 0 "dollars" "Riverbank Waterside Bar: Terrace seating.";
    UP_RIVERBANK_2: "business_upgrades" "riverbank_waterside_bar_upgrade_2" 4_320 [0, MONEY] 0 "dollars" "Riverbank Waterside Bar: Happy hour.";
    UP_RIVERBANK_SAFE: "business_upgrades" "riverbank_waterside_bar_night_safe" 2_400 [0, MONEY] 0 "dollars" "Riverbank Waterside Bar: Night safe.";
    UP_ANCHOR_1: "business_upgrades" "rusty_anchor_upgrade_1" 7_500 [0, MONEY] 0 "dollars" "The Rusty Anchor: Live music nights.";
    UP_ANCHOR_2: "business_upgrades" "rusty_anchor_upgrade_2" 9_000 [0, MONEY] 0 "dollars" "The Rusty Anchor: Seafood kitchen.";
    UP_ANCHOR_SAFE: "business_upgrades" "rusty_anchor_night_safe" 5_000 [0, MONEY] 0 "dollars" "The Rusty Anchor: Night safe.";
    UP_CUSTOMS_1: "business_upgrades" "vice_auto_customs_upgrade_1" 13_500 [0, MONEY] 0 "dollars" "Vice Auto Customs: Second lift.";
    UP_CUSTOMS_2: "business_upgrades" "vice_auto_customs_upgrade_2" 16_200 [0, MONEY] 0 "dollars" "Vice Auto Customs: Paint booth.";
    UP_CUSTOMS_SAFE: "business_upgrades" "vice_auto_customs_night_safe" 9_000 [0, MONEY] 0 "dollars" "Vice Auto Customs: Night safe.";
    UP_VAULT_1: "business_upgrades" "the_vault_upgrade_1" 22_500 [0, MONEY] 0 "dollars" "The Vault: Guest DJs.";
    UP_VAULT_2: "business_upgrades" "the_vault_upgrade_2" 27_000 [0, MONEY] 0 "dollars" "The Vault: VIP tables.";
    UP_VAULT_SAFE: "business_upgrades" "the_vault_night_safe" 15_000 [0, MONEY] 0 "dollars" "The Vault: Night safe.";
    UP_CABARET_1: "business_upgrades" "delights_cabaret_upgrade_1" 27_000 [0, MONEY] 0 "dollars" "Delights Cabaret: Second stage.";
    UP_CABARET_2: "business_upgrades" "delights_cabaret_upgrade_2" 32_400 [0, MONEY] 0 "dollars" "Delights Cabaret: Champagne room.";
    UP_CABARET_SAFE: "business_upgrades" "delights_cabaret_night_safe" 18_000 [0, MONEY] 0 "dollars" "Delights Cabaret: Night safe.";
    UP_DYNAMIX_1: "business_upgrades" "dynamix_fitness_upgrade_1" 9_000 [0, MONEY] 0 "dollars" "Dynamix Fitness: Group classes.";
    UP_DYNAMIX_2: "business_upgrades" "dynamix_fitness_upgrade_2" 10_800 [0, MONEY] 0 "dollars" "Dynamix Fitness: Personal training.";
    UP_DYNAMIX_SAFE: "business_upgrades" "dynamix_fitness_night_safe" 6_000 [0, MONEY] 0 "dollars" "Dynamix Fitness: Night safe.";
    UP_BAYSIDE_1: "business_upgrades" "bayside_247_upgrade_1" 2_400 [0, MONEY] 0 "dollars" "247 - Bayside: Coffee refills.";
    UP_BAYSIDE_2: "business_upgrades" "bayside_247_upgrade_2" 2_880 [0, MONEY] 0 "dollars" "247 - Bayside: Lunch specials.";
    UP_BAYSIDE_SAFE: "business_upgrades" "bayside_247_night_safe" 1_600 [0, MONEY] 0 "dollars" "247 - Bayside: Night safe.";
    UP_ELECTRIC_1: "business_upgrades" "electric_boulevard_upgrade_1" 6_000 [0, MONEY] 0 "dollars" "Electric Boulevard: Accessory bundles.";
    UP_ELECTRIC_2: "business_upgrades" "electric_boulevard_upgrade_2" 7_200 [0, MONEY] 0 "dollars" "Electric Boulevard: Repair contracts.";
    UP_ELECTRIC_SAFE: "business_upgrades" "electric_boulevard_night_safe" 4_000 [0, MONEY] 0 "dollars" "Electric Boulevard: Night safe.";
    UP_EMPOWERED_1: "business_upgrades" "empowered_electronics_upgrade_1" 5_400 [0, MONEY] 0 "dollars" "Empowered Electronics: Trade-ins.";
    UP_EMPOWERED_2: "business_upgrades" "empowered_electronics_upgrade_2" 6_480 [0, MONEY] 0 "dollars" "Empowered Electronics: Home installation.";
    UP_EMPOWERED_SAFE: "business_upgrades" "empowered_electronics_night_safe" 3_600 [0, MONEY] 0 "dollars" "Empowered Electronics: Night safe.";
    UP_LIQUOR_1: "business_upgrades" "liquor_store_nw_1st_upgrade_1" 3_000 [0, MONEY] 0 "dollars" "Liquor Store: Cold storage.";
    UP_LIQUOR_2: "business_upgrades" "liquor_store_nw_1st_upgrade_2" 3_600 [0, MONEY] 0 "dollars" "Liquor Store: Special orders.";
    UP_LIQUOR_SAFE: "business_upgrades" "liquor_store_nw_1st_night_safe" 2_000 [0, MONEY] 0 "dollars" "Liquor Store: Night safe.";
    UP_PEEWEES_1: "business_upgrades" "peewees_belville_upgrade_1" 4_500 [0, MONEY] 0 "dollars" "Peewees - Belville: Breakfast specials.";
    UP_PEEWEES_2: "business_upgrades" "peewees_belville_upgrade_2" 5_400 [0, MONEY] 0 "dollars" "Peewees - Belville: Catering orders.";
    UP_PEEWEES_SAFE: "business_upgrades" "peewees_belville_night_safe" 3_000 [0, MONEY] 0 "dollars" "Peewees - Belville: Night safe.";
    UP_SALON_1: "business_upgrades" "salon_belle_upgrade_1" 1_500 [0, MONEY] 0 "dollars" "Salon Belle: Hair care products.";
    UP_SALON_2: "business_upgrades" "salon_belle_upgrade_2" 1_800 [0, MONEY] 0 "dollars" "Salon Belle: Bridal packages.";
    UP_SALON_SAFE: "business_upgrades" "salon_belle_night_safe" 1_000 [0, MONEY] 0 "dollars" "Salon Belle: Night safe.";
    TAKINGS_RISE_PERCENT: "business_upgrades" "takings_rise_percent" 20 [0, 400] 0 "percent" "Each of a business's first two upgrades raises its takings by this share of the base takings.";
    SAFE_WAIT_DAYS: "business_upgrades" "night_safe_wait_days" 4 [1, 30] 0 "in-game days" "The most days of takings a business with a night safe keeps (never fewer than takings_wait_days).";

    OP_TRAILER_PRICE: "operations" "sunrise_trailer_price" 150_000 [0, MONEY] 0 "dollars" "Sunrise RV Park Trailer (pills).";
    OP_TRAILER_RATE: "operations" "sunrise_trailer_per_hour" 8.0 [0.1, 1000] 1 "units an in-game hour" "Pills it makes while it has supplies.";
    OP_TRAILER_CAP: "operations" "sunrise_trailer_stock_most" 40 [1, 1000] 0 "units" "Most pills it holds.";
    OP_TRAILER_SUPPLY_CAP: "operations" "sunrise_trailer_supplies_most" 40 [1, 1000] 0 "units" "Most supplies it holds.";
    OP_TRAILER_SUPPLY_COST: "operations" "sunrise_trailer_supply_price" 7 [0, 1_000_000] 0 "dollars a unit" "Price of one supply.";
    OP_TRAILER_UNIT: "operations" "sunrise_trailer_sell_price" 27 [0, 1_000_000] 0 "dollars a unit" "What a buyer pays for one pill, before the distance bonus.";
    OP_GROW_PRICE: "operations" "weed_grow_price" 350_000 [0, MONEY] 0 "dollars" "Northern Weed Grow (bags of weed).";
    OP_GROW_RATE: "operations" "weed_grow_per_hour" 10.0 [0.1, 1000] 1 "units an in-game hour" "Bags of weed it makes while it has supplies.";
    OP_GROW_CAP: "operations" "weed_grow_stock_most" 60 [1, 1000] 0 "units" "Most bags of weed it holds.";
    OP_GROW_SUPPLY_CAP: "operations" "weed_grow_supplies_most" 60 [1, 1000] 0 "units" "Most supplies it holds.";
    OP_GROW_SUPPLY_COST: "operations" "weed_grow_supply_price" 13 [0, 1_000_000] 0 "dollars a unit" "Price of one supply.";
    OP_GROW_UNIT: "operations" "weed_grow_sell_price" 51 [0, 1_000_000] 0 "dollars a unit" "What a buyer pays for one bag of weed, before the distance bonus.";
    OP_WAREHOUSE_PRICE: "operations" "june_warehouse_price" 750_000 [0, MONEY] 0 "dollars" "June Warehouse (half bricks of cocaine).";
    OP_WAREHOUSE_RATE: "operations" "june_warehouse_per_hour" 10.0 [0.1, 1000] 1 "units an in-game hour" "Half bricks it makes while it has supplies.";
    OP_WAREHOUSE_CAP: "operations" "june_warehouse_stock_most" 60 [1, 1000] 0 "units" "Most half bricks it holds.";
    OP_WAREHOUSE_SUPPLY_CAP: "operations" "june_warehouse_supplies_most" 60 [1, 1000] 0 "units" "Most supplies it holds.";
    OP_WAREHOUSE_SUPPLY_COST: "operations" "june_warehouse_supply_price" 27 [0, 1_000_000] 0 "dollars a unit" "Price of one supply.";
    OP_WAREHOUSE_UNIT: "operations" "june_warehouse_sell_price" 109 [0, 1_000_000] 0 "dollars a unit" "What a buyer pays for one half brick, before the distance bonus.";
    OP_LAB_PRICE: "operations" "farm_fix_lab_price" 1_200_000 [0, MONEY] 0 "dollars" "Farm Fix Lab (bags of ecstasy).";
    OP_LAB_RATE: "operations" "farm_fix_lab_per_hour" 12.0 [0.1, 1000] 1 "units an in-game hour" "Bags of ecstasy it makes while it has supplies.";
    OP_LAB_CAP: "operations" "farm_fix_lab_stock_most" 80 [1, 1000] 0 "units" "Most bags of ecstasy it holds.";
    OP_LAB_SUPPLY_CAP: "operations" "farm_fix_lab_supplies_most" 80 [1, 1000] 0 "units" "Most supplies it holds.";
    OP_LAB_SUPPLY_COST: "operations" "farm_fix_lab_supply_price" 36 [0, 1_000_000] 0 "dollars a unit" "Price of one supply.";
    OP_LAB_UNIT: "operations" "farm_fix_lab_sell_price" 146 [0, 1_000_000] 0 "dollars a unit" "What a buyer pays for one bag of ecstasy, before the distance bonus.";
    OP_DOCK_PRICE: "operations" "palmer_dock_price" 2_000_000 [0, MONEY] 0 "dollars" "Palmer Fishing Dock (kilos of cocaine).";
    OP_DOCK_RATE: "operations" "palmer_dock_per_hour" 12.5 [0.1, 1000] 1 "units an in-game hour" "Kilos it makes while it has supplies.";
    OP_DOCK_CAP: "operations" "palmer_dock_stock_most" 100 [1, 1000] 0 "units" "Most kilos it holds.";
    OP_DOCK_SUPPLY_CAP: "operations" "palmer_dock_supplies_most" 100 [1, 1000] 0 "units" "Most supplies it holds.";
    OP_DOCK_SUPPLY_COST: "operations" "palmer_dock_supply_price" 58 [0, 1_000_000] 0 "dollars a unit" "Price of one supply.";
    OP_DOCK_UNIT: "operations" "palmer_dock_sell_price" 233 [0, 1_000_000] 0 "dollars a unit" "What a buyer pays for one kilo, before the distance bonus.";
    OP_WESTLINE_PRICE: "operations" "westline_warehouse_price" 2_400_000 [0, MONEY] 0 "dollars" "Westline Warehouse (bottles of cannabis vape oil).";
    OP_WESTLINE_RATE: "operations" "westline_warehouse_per_hour" 10.0 [0.1, 1000] 1 "units an in-game hour" "Bottles it makes while it has supplies.";
    OP_WESTLINE_CAP: "operations" "westline_warehouse_stock_most" 80 [1, 1000] 0 "units" "Most bottles it holds.";
    OP_WESTLINE_SUPPLY_CAP: "operations" "westline_warehouse_supplies_most" 80 [1, 1000] 0 "units" "Most supplies it holds.";
    OP_WESTLINE_SUPPLY_COST: "operations" "westline_warehouse_supply_price" 88 [0, 1_000_000] 0 "dollars a unit" "Price of one supply.";
    OP_WESTLINE_UNIT: "operations" "westline_warehouse_sell_price" 350 [0, 1_000_000] 0 "dollars a unit" "What a buyer pays for one bottle, before the distance bonus.";
    OP_NORTHWOOD_PRICE: "operations" "northwood_sawmill_price" 3_000_000 [0, MONEY] 0 "dollars" "Northwood Sawmill (skimmed bricks of cocaine).";
    OP_NORTHWOOD_RATE: "operations" "northwood_sawmill_per_hour" 12.5 [0.1, 1000] 1 "units an in-game hour" "Skimmed bricks it makes while it has supplies.";
    OP_NORTHWOOD_CAP: "operations" "northwood_sawmill_stock_most" 80 [1, 1000] 0 "units" "Most skimmed bricks it holds.";
    OP_NORTHWOOD_SUPPLY_CAP: "operations" "northwood_sawmill_supplies_most" 80 [1, 1000] 0 "units" "Most supplies it holds.";
    OP_NORTHWOOD_SUPPLY_COST: "operations" "northwood_sawmill_supply_price" 88 [0, 1_000_000] 0 "dollars a unit" "Price of one supply.";
    OP_NORTHWOOD_UNIT: "operations" "northwood_sawmill_sell_price" 350 [0, 1_000_000] 0 "dollars a unit" "What a buyer pays for one skimmed brick, before the distance bonus.";

    UP_TRAILER_BULK: "operation_upgrades" "sunrise_trailer_bulk_supplier" 1_200 [0, MONEY] 0 "dollars" "Sunrise RV Park Trailer: Bulk supplier.";
    UP_TRAILER_PREMIUM: "operation_upgrades" "sunrise_trailer_premium_product" 1_200 [0, MONEY] 0 "dollars" "Sunrise RV Park Trailer: Premium product.";
    UP_TRAILER_STOCKROOM: "operation_upgrades" "sunrise_trailer_bigger_stockroom" 3_000 [0, MONEY] 0 "dollars" "Sunrise RV Park Trailer: Bigger stockroom.";
    UP_GROW_BULK: "operation_upgrades" "weed_grow_bulk_supplier" 2_700 [0, MONEY] 0 "dollars" "Northern Weed Grow: Bulk supplier.";
    UP_GROW_PREMIUM: "operation_upgrades" "weed_grow_premium_product" 4_500 [0, MONEY] 0 "dollars" "Northern Weed Grow: Premium product.";
    UP_GROW_STOCKROOM: "operation_upgrades" "weed_grow_bigger_stockroom" 8_550 [0, MONEY] 0 "dollars" "Northern Weed Grow: Bigger stockroom.";
    UP_WAREHOUSE_BULK: "operation_upgrades" "june_warehouse_bulk_supplier" 5_400 [0, MONEY] 0 "dollars" "June Warehouse: Bulk supplier.";
    UP_WAREHOUSE_PREMIUM: "operation_upgrades" "june_warehouse_premium_product" 9_000 [0, MONEY] 0 "dollars" "June Warehouse: Premium product.";
    UP_WAREHOUSE_STOCKROOM: "operation_upgrades" "june_warehouse_bigger_stockroom" 18_450 [0, MONEY] 0 "dollars" "June Warehouse: Bigger stockroom.";
    UP_LAB_BULK: "operation_upgrades" "farm_fix_lab_bulk_supplier" 9_600 [0, MONEY] 0 "dollars" "Farm Fix Lab: Bulk supplier.";
    UP_LAB_PREMIUM: "operation_upgrades" "farm_fix_lab_premium_product" 16_800 [0, MONEY] 0 "dollars" "Farm Fix Lab: Premium product.";
    UP_LAB_STOCKROOM: "operation_upgrades" "farm_fix_lab_bigger_stockroom" 33_000 [0, MONEY] 0 "dollars" "Farm Fix Lab: Bigger stockroom.";
    UP_DOCK_BULK: "operation_upgrades" "palmer_dock_bulk_supplier" 18_000 [0, MONEY] 0 "dollars" "Palmer Fishing Dock: Bulk supplier.";
    UP_DOCK_PREMIUM: "operation_upgrades" "palmer_dock_premium_product" 34_500 [0, MONEY] 0 "dollars" "Palmer Fishing Dock: Premium product.";
    UP_DOCK_STOCKROOM: "operation_upgrades" "palmer_dock_bigger_stockroom" 65_625 [0, MONEY] 0 "dollars" "Palmer Fishing Dock: Bigger stockroom.";
    UP_WESTLINE_BULK: "operation_upgrades" "westline_warehouse_bulk_supplier" 21_600 [0, MONEY] 0 "dollars" "Westline Warehouse bulk supplier.";
    UP_WESTLINE_PREMIUM: "operation_upgrades" "westline_warehouse_premium_product" 42_000 [0, MONEY] 0 "dollars" "Westline Warehouse premium product.";
    UP_WESTLINE_STOCKROOM: "operation_upgrades" "westline_warehouse_bigger_stockroom" 78_600 [0, MONEY] 0 "dollars" "Westline Warehouse bigger stockroom.";
    UP_NORTHWOOD_BULK: "operation_upgrades" "northwood_sawmill_bulk_supplier" 21_600 [0, MONEY] 0 "dollars" "Northwood Sawmill bulk supplier.";
    UP_NORTHWOOD_PREMIUM: "operation_upgrades" "northwood_sawmill_premium_product" 42_000 [0, MONEY] 0 "dollars" "Northwood Sawmill premium product.";
    UP_NORTHWOOD_STOCKROOM: "operation_upgrades" "northwood_sawmill_bigger_stockroom" 78_600 [0, MONEY] 0 "dollars" "Northwood Sawmill bigger stockroom.";
    BULK_DISCOUNT_PERCENT: "operation_upgrades" "bulk_supplier_discount_percent" 20 [0, 100] 0 "percent" "What the bulk supplier takes off the price of supplies.";
    PREMIUM_PERCENT: "operation_upgrades" "premium_product_percent" 10 [0, 400] 0 "percent" "What premium product adds to a buyer's price.";
    STOCKROOM_PERCENT: "operation_upgrades" "bigger_stockroom_percent" 25 [0, 400] 0 "percent" "What the bigger stockroom adds to the most stock and supplies.";

    AT_SITE_PERCENT: "empire" "sale_at_operation_percent" 60 [0, 100] 0 "percent" "A sale at the operation pays this share of a buyer's price.";
    BONUS_PER_KM_PERCENT: "empire" "distance_bonus_percent_per_km" 5 [0, 100] 0 "percent" "A buyer pays this much more for each km from the operation (straight line).";
    BONUS_MOST_PERCENT: "empire" "distance_bonus_most_percent" 50 [0, 400] 0 "percent" "The most the distance bonus adds.";
    EQUIPMENT_PRICE_PERCENT: "empire" "equipment_price_percent" 30 [0, 400] 0 "percent" "An operation's equipment costs this share of the operation's price.";
    EQUIPMENT_RATE_PERCENT: "empire" "equipment_speed_percent" 150 [100, 500] 0 "percent" "With equipment an operation makes product at this share of its speed.";
    STAFF_PRICE_PERCENT: "empire" "staff_price_percent" 20 [0, 400] 0 "percent" "An operation's staff cost this share of the operation's price.";
    STAFF_ROOM_PERCENT: "empire" "staff_room_percent" 150 [100, 500] 0 "percent" "With staff an operation holds this share of its most stock and supplies.";
    SECURITY_PRICE_PERCENT: "empire" "security_price_percent" 15 [0, 400] 0 "percent" "An operation's security costs this share of the operation's price.";
    RAID_AFTER_HOURS: "empire" "raid_after_hours" 120 [1, 720] 0 "in-game hours" "Hours between inspections. Security halves the chance of a seizure.";
    RAID_CHANCE_PERCENT: "empire" "raid_chance_percent" 30 [0, 100] 0 "percent" "Chance of seizure at each inspection. Security halves this chance.";
    RAID_PERCENT: "empire" "raid_takes_percent" 25 [0, 100] 0 "percent" "The share of the stock a raid takes.";
    HEAT_PERCENT: "empire" "heat_chance_percent" 20 [0, 100] 0 "percent" "Chance of a wanted level at a sale to a buyer. Security halves it. 0: never.";
    HEAT_STARS: "empire" "heat_stars" 1 [1, 5] 0 "stars" "The wanted level a sale can bring.";

    CLEAR_FIRST_STAR: "bribes" "clear_wanted_one_star" 5_000 [0, 100_000_000] 0 "dollars" "Clear wanted level with one star.";
    CLEAR_STEP_PERCENT: "bribes" "clear_wanted_each_star_percent" 200 [100, 1000] 0 "percent" "Each star more costs this share of the price for one star fewer. 200 doubles it; 100 keeps it the same.";
    CLEAR_GRACE_SECONDS: "bribes" "clear_wanted_grace_seconds" 30 [0, 300] 0 "seconds" "After a clear, the police leave you alone this long to get away.";
    LOOK_PRICE: "bribes" "look_away_price" 25_000 [0, MONEY] 0 "dollars" "Police look away.";
    LOOK_MINUTES: "bribes" "look_away_minutes" 5 [1, 60] 0 "real minutes" "How long the police look away.";
    ROAD_BASE: "bribes" "clear_road_base_price" 5_000 [0, MONEY] 0 "dollars" "Clear the road: the price before the distance.";
    ROAD_PER_METRE: "bribes" "clear_road_price_per_metre" 10 [0, 100_000] 0 "dollars a metre" "Clear the road: the price for each metre to your marker (straight line).";
    ROAD_ROUND: "bribes" "clear_road_round_to" 500 [1, 1_000_000] 0 "dollars" "Clear the road: the price is rounded to the nearest multiple of this.";
    ROAD_MOST: "bribes" "clear_road_most_price" 60_000 [0, MONEY] 0 "dollars" "Clear the road: the highest price.";
    ROAD_MIN_METRES: "bribes" "clear_road_min_metres" 100 [10, 10_000] 0 "metres" "Clear the road: how far away your marker must be at least.";
    ROAD_TIME_SECONDS: "bribes" "clear_road_time_base_seconds" 60 [0, 600] 0 "seconds" "Clear the road: time you get before the distance.";
    ROAD_TIME_SPEED: "bribes" "clear_road_time_metres_per_second" 10 [1, 50] 0 "metres a second" "Clear the road: you get one more second for each this many metres to your marker.";
    ROAD_TIME_MOST: "bribes" "clear_road_time_most_minutes" 10 [1, 30] 0 "real minutes" "Clear the road: the most time you get.";

    GUARD_DOORMAN_FEE: "bodyguards" "doorman_fee" 5_000 [0, MONEY] 0 "dollars" "Hire a doorman.";
    GUARD_DOORMAN_WAGE: "bodyguards" "doorman_wage" 250 [0, DAILY] 0 "dollars a day" "A doorman's wage.";
    GUARD_DETAIL_FEE: "bodyguards" "security_detail_fee" 20_000 [0, MONEY] 0 "dollars" "Hire a security detail.";
    GUARD_DETAIL_WAGE: "bodyguards" "security_detail_wage" 750 [0, DAILY] 0 "dollars a day" "A security detail's wage.";
    GUARD_CONTRACTOR_FEE: "bodyguards" "private_contractor_fee" 75_000 [0, MONEY] 0 "dollars" "Hire a private contractor.";
    GUARD_CONTRACTOR_WAGE: "bodyguards" "private_contractor_wage" 2_500 [0, DAILY] 0 "dollars a day" "A private contractor's wage.";

    PANDAMED_PLATINUM: "insurance" "pandamed_platinum" 500_000 [0, MONEY] 0 "dollars" "PandaMed Platinum. Covers extraction to the selected main home.";
}

/// Every number's built-in value, in TABLE's order.
pub(crate) fn defaults() -> Vec<f64> {
    TABLE.iter().map(|t| t.default).collect()
}

/// A file read: each number, and one line per fault ("line 14: ...").
#[derive(Debug)]
pub(crate) struct Read {
    pub(crate) values: Vec<f64>,
    vehicle_prices: BTreeMap<u32, u32>,
    dealer_prices: BTreeMap<u32, u32>,
    pub(crate) faults: Vec<String>,
    /// How many keys the file set (each key once).
    pub(crate) set: usize,
}

/// A number as the file writes it: whole numbers without a point.
fn shown(t: &Tunable, v: f64) -> String {
    if t.decimals == 0 { format!("{}", v as i64) } else { format!("{:.*}", usize::from(t.decimals), v) }
}

/// A line quoted in a fault: control characters as '?', at most 60 chars.
fn quoted(line: &str) -> String {
    let clean: String = line.chars().map(|c| if c.is_control() { '?' } else { c }).collect();
    if clean.chars().count() > 60 { clean.chars().take(57).collect::<String>() + "..." } else { clean }
}

/// The value text of a key as a number: a leading `$` and the separators
/// `,` and `_` are allowed; digits, one point and a sign otherwise.
fn number(text: &str) -> Option<f64> {
    let t: String = text.trim().trim_start_matches('$').chars().filter(|c| *c != ',' && *c != '_').collect();
    let body = t.strip_prefix(['-', '+']).unwrap_or(&t);
    if body.is_empty() || body == "." || !body.chars().all(|c| c.is_ascii_digit() || c == '.') || body.matches('.').count() > 1 {
        return None;
    }
    t.parse::<f64>().ok().filter(|v| v.is_finite())
}

// Use the same specs as the ordering and payment code. Missing keys
// inherit the title's current price or the existing fallback.
fn models() -> &'static BTreeMap<&'static str, u32> {
    static MODELS: OnceLock<BTreeMap<&str, u32>> = OnceLock::new();
    MODELS.get_or_init(|| include_str!("vehicles.tsv").lines().filter_map(|line| {
        let (id, model) = line.split_once('\t')?;
        Some((model.trim(), u32::from_str_radix(id.trim_start_matches("0x"), 16).ok()?))
    }).collect())
}

pub(crate) fn dealer_price(key: u32, default: u32) -> u32 {
    VALUES.get_or_init(load).dealer_prices.get(&key).copied().unwrap_or(default)
}

pub(crate) fn vehicle_price(key: u32) -> Option<u32> {
    VALUES.get_or_init(load).vehicle_prices.get(&key).copied()
}

/// Reads the file's text. Never fails: what it cannot use is a fault and the
/// built-in number stays.
pub(crate) fn parse(text: &str) -> Read {
    let mut values = defaults();
    let mut vehicle_prices = BTreeMap::new();
    let mut vehicle_lines = BTreeMap::new();
    let mut dealer_prices = BTreeMap::new();
    let mut dealer_lines = BTreeMap::new();
    let mut faults = Vec::new();
    let mut seen: Vec<Option<usize>> = vec![None; TABLE.len()];
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    for (n, raw) in text.split('\n').enumerate() {
        let n = n + 1;
        let line = raw.trim_end_matches('\r');
        let body = line.split('#').next().unwrap_or("").trim();
        if body.is_empty() || body.starts_with(';') {
            continue;
        }
        if body.starts_with('[') {
            if !body.ends_with(']') {
                faults.push(format!("line {n}: '{}' is not a section like [homes]; skipped", quoted(body)));
            }
            continue;
        }
        let Some((key, value)) = body.split_once('=') else {
            faults.push(format!("line {n}: '{}' is not a 'key = number' line; skipped", quoted(body)));
            continue;
        };
        let key = key.trim().to_ascii_lowercase();
        let dealer = key.strip_prefix("dealer_").filter(|s| s.len() == 8)
            .and_then(|s| u32::from_str_radix(s, 16).ok())
            .filter(|id| crate::shoprooms::dealer::catalog().any(|item| item.id == *id));
        if let Some(spec) = dealer.or_else(|| models().get(key.as_str()).copied()) {
            let (prices, lines) = if dealer.is_some() {
                (&mut dealer_prices, &mut dealer_lines)
            } else {
                (&mut vehicle_prices, &mut vehicle_lines)
            };
            let raw = value.trim();
            if raw.eq_ignore_ascii_case("default") {
                prices.remove(&spec);
            } else if let Some(amount) = number(raw).filter(|n| n.fract() == 0.0) {
                let price = amount.clamp(0.0, MONEY as f64) as u32;
                if amount != f64::from(price) {
                    faults.push(format!("line {n}: '{key}' outside the price range, using {price}"));
                }
                prices.insert(spec, price);
            } else {
                faults.push(format!("line {n}: expected whole dollars or default for '{key}', skipped"));
                continue;
            }
            if let Some(m) = lines.insert(spec, n) {
                faults.push(format!("line {n}: '{key}' was set on line {m} too, using line {n}"));
            }
            continue;
        }
        let Some(i) = TABLE.iter().position(|t| t.key == key) else {
            faults.push(format!("line {n}: '{}' is not a key PandaMart knows; skipped", quoted(key.as_str())));
            continue;
        };
        let t = &TABLE[i];
        let value = value.trim();
        let Some(mut v) = number(value) else {
            faults.push(format!("line {n}: '{}' is not a number; using {}", quoted(body), shown(t, t.default)));
            continue;
        };
        if t.decimals == 0 && v.fract() != 0.0 {
            faults.push(format!("line {n}: '{}' is not a whole number; using {}", quoted(body), shown(t, t.default)));
            continue;
        }
        let scale = 10f64.powi(i32::from(t.decimals));
        v = (v * scale).round() / scale;
        if v < t.min {
            faults.push(format!("line {n}: '{}' is below {}, the lowest allowed; using {}", quoted(body), shown(t, t.min), shown(t, t.min)));
            v = t.min;
        } else if v > t.max {
            faults.push(format!("line {n}: '{}' is above {}, the highest allowed; using {}", quoted(body), shown(t, t.max), shown(t, t.max)));
            v = t.max;
        }
        if let Some(m) = seen[i] {
            faults.push(format!("line {n}: '{key}' was set on line {m} too; using line {n}"));
        }
        seen[i] = Some(n);
        values[i] = v;
    }
    let set: usize = seen.iter().filter(|s| s.is_some()).count();
    Read { values, faults, set: set + vehicle_lines.len() + dealer_lines.len(), vehicle_prices, dealer_prices }
}

/// The default file: every number with its text, unit, default and range,
/// in the sections' order.
pub(crate) fn default_file() -> String {
    let mut s = String::new();
    s.push_str("# PandaMart's numbers.\n");
    s.push_str("#\n");
    s.push_str("# To change a number, edit it after the = sign. Save the file, then start the game again.\n");
    s.push_str("# Money is in whole dollars. Write 850000, not $850,000 (both are read). 0 makes a price free.\n");
    s.push_str("# A number outside its range is set to the nearest end of the range.\n");
    s.push_str("# If a line cannot be read, PandaMart uses its own number for that key. The game's log names the line.\n");
    s.push_str("# To go back to PandaMart's own numbers, delete this file.\n");
    s.push_str("# The numbers apply to the next start. Things you own stay yours.\n");
    for (section, about) in SECTIONS {
        s.push_str(&format!("\n\n[{section}]\n"));
        for l in about.lines() {
            s.push_str(&format!("# {l}\n"));
        }
        for t in TABLE.iter().filter(|t| t.section == *section) {
            s.push_str(&format!("\n# {} Unit: {}. Default {}. From {} to {}.\n", t.doc, t.unit, shown(t, t.default), shown(t, t.min), shown(t, t.max)));
            s.push_str(&format!("{} = {}\n", t.key, shown(t, t.default)));
        }
        if *section == "vehicles" {
            s.push('\n');
            for model in models().keys() {
                s.push_str(&format!("{model} = default\n"));
            }
        }
    }
    s.push_str("\n\n[dealer]\n# Each line sets the total price for one order. Use 0 for free or default to reset.\n");
    for p in crate::shoprooms::dealer::catalog() {
        s.push_str(&format!("dealer_{:08x} = default  # {} | {} | {} x {} | ${}\n",
            p.id, p.customer(), p.category, p.count, p.name, p.price));
    }
    s
}

/// Where the file is looked for.
pub(crate) fn path() -> Option<PathBuf> {
    if let Some(p) = larp_core::given::var_os("LARP_PANDAMART_INI") {
        return Some(PathBuf::from(p));
    }
    std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join(FILE_NAME)))
}

/// The most fault lines logged; the rest are counted.
const FAULTS_LOGGED: usize = 40;

/// The file read (or the built-in numbers), logged.
#[cfg(not(test))]
fn load() -> Read {
    let Some(path) = path() else {
        tracing::info!("config: no folder for {FILE_NAME}; PandaMart uses its own numbers");
        return parse("");
    };
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            tracing::info!("config: no {} ({}); PandaMart uses its own numbers", FILE_NAME, path.display());
            return parse("");
        }
        Err(e) => {
            tracing::warn!("config: {} cannot be read ({e}); PandaMart uses its own numbers", path.display());
            return parse("");
        }
    };
    if bytes.len() > 1 << 20 {
        tracing::warn!("config: {} is {} bytes, more than 1 MB; not read; PandaMart uses its own numbers", path.display(), bytes.len());
        return parse("");
    }
    let read = parse(&String::from_utf8_lossy(&bytes));
    for f in read.faults.iter().take(FAULTS_LOGGED) {
        tracing::warn!("config: {f}");
    }
    if read.faults.len() > FAULTS_LOGGED {
        tracing::warn!("config: {} more lines with faults not logged", read.faults.len() - FAULTS_LOGGED);
    }
    let mut changed: Vec<String> = TABLE.iter().zip(&read.values).filter(|(t, v)| **v != t.default).map(|(t, v)| format!("{} = {} (built in {})", t.key, shown(t, *v), shown(t, t.default))).collect();
    for (&id, &price) in &read.dealer_prices {
        changed.push(format!("dealer_{id:08x} = {price}"));
    }
    for (model, spec) in models() {
        if let Some(price) = read.vehicle_prices.get(spec) {
            changed.push(format!("{model} = {price}"));
        }
    }
    tracing::info!(
        "config: {} read: {} keys set, {} lines with faults, {} numbers differ from the built-in ones: {}",
        path.display(),
        read.set,
        read.faults.len(),
        changed.len(),
        changed.join("; ")
    );
    read
}

#[cfg(test)]
fn load() -> Read {
    parse("")
}

static VALUES: OnceLock<Read> = OnceLock::new();

/// Reads the file now if it is not read yet (the shop's start calls this,
/// so the log shows it in order).
pub(crate) fn init() {
    let _ = VALUES.get_or_init(load);
}

/// The value of `k`.
pub(crate) fn get(k: K) -> f64 {
    debug_assert_eq!(TABLE[k as usize].id, k);
    VALUES.get_or_init(load).values.get(k as usize).copied().unwrap_or(TABLE[k as usize].default)
}

/// A whole number (money, counts, minutes).
pub(crate) fn int(k: K) -> i64 {
    get(k) as i64
}

/// Dollars: every money range fits a u32.
pub(crate) fn money(k: K) -> u32 {
    get(k).clamp(0.0, f64::from(u32::MAX - 1)) as u32
}

/// A percent as a share: 25 -> 0.25.
pub(crate) fn share(k: K) -> f64 {
    get(k) / 100.0
}

/// `n` and its noun: "1 minute", "15 minutes".
pub(crate) fn count(n: i64, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// A small number as a word, as the texts had it ("up to two days");
/// larger ones as numerals.
pub(crate) fn word(n: i64) -> String {
    const WORDS: [&str; 13] = ["no", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve"];
    usize::try_from(n).ok().and_then(|i| WORDS.get(i)).map_or_else(|| n.to_string(), |w| (*w).to_owned())
}

/// A text with the numbers of `home_life` filled in: `{meal}` and
/// `{shower}` become "15 minutes" and "20 minutes" (as configured).
pub(crate) fn fill(text: &str) -> String {
    if larp_i18n::current() == larp_i18n::Lang::RuRu {
        return text.replace("{meal}", &format!("{} мин", int(K::MEAL_MINUTES)))
            .replace("{shower}", &format!("{} мин", int(K::SHOWER_MINUTES)));
    }
    text.replace("{meal}", &count(int(K::MEAL_MINUTES), "minute", "minutes")).replace("{shower}", &count(int(K::SHOWER_MINUTES), "minute", "minutes"))
}

/// A price in a list row's name, short: "$25k" for whole thousands, else
/// "$7,500" (the rows' names are cut at 31 characters).
pub(crate) fn short_money(v: u32) -> String {
    if v >= 1000 && v % 1000 == 0 { format!("${}k", v / 1000) } else { crate::shopmoney::money(i64::from(v)) }
}

/// [h, m, s] for the title's ADD_TO_CLOCK_TIME from in-game minutes.
pub(crate) fn clock(minutes: i64) -> [u64; 3] {
    let m = minutes.max(0) as u64;
    [m / 60, m % 60, 0]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_whole() {
        for (i, t) in TABLE.iter().enumerate() {
            assert_eq!(t.id as usize, i, "{} is out of order", t.key);
            assert!(t.min <= t.default && t.default <= t.max, "{}: default {} outside {}..{}", t.key, t.default, t.min, t.max);
            assert!(SECTIONS.iter().any(|s| s.0 == t.section), "{}: section {} not listed", t.key, t.section);
            assert!(t.key.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'), "{}: key not plain", t.key);
            assert_eq!(TABLE.iter().filter(|o| o.key == t.key).count(), 1, "{}: key twice", t.key);
            assert!(t.max <= MONEY as f64);
            let scale = 10f64.powi(i32::from(t.decimals));
            assert_eq!((t.default * scale).round() / scale, t.default, "{}: default has more digits than allowed", t.key);
        }
    }

    #[test]
    fn the_default_file_reads_back_as_the_defaults() {
        let text = default_file();
        let r = parse(&text);
        assert!(r.faults.is_empty(), "{:?}", r.faults);
        assert_eq!(r.set, TABLE.len() + models().len() + crate::shoprooms::dealer::catalog().count());
        assert!(r.dealer_prices.is_empty());
        assert!(r.vehicle_prices.is_empty());
        assert_eq!(r.values, defaults());
        // CRLF, a BOM, and LF without a last newline read the same.
        let crlf = format!("\u{feff}{}", text.replace('\n', "\r\n"));
        let r = parse(&crlf);
        assert!(r.faults.is_empty(), "{:?}", r.faults);
        assert_eq!(r.values, defaults());
        let r = parse(text.trim_end());
        assert!(r.faults.is_empty());
        assert_eq!(r.values, defaults());
    }

    #[test]
    fn dealer_prices_are_distinct_and_overridable() {
        let r = parse("[dealer]\ndealer_63701876 = 0\ndealer_9519b992 = 1500\ndealer_743d4f54 = 99\n");
        assert!(r.faults.is_empty());
        assert_eq!(r.dealer_prices, BTreeMap::from([(0x63701876,0), (0x9519b992,1500), (0x743d4f54,99)]));
        assert!(r.vehicle_prices.is_empty());
        assert_eq!(parse("dealer_00000000 = 9").faults.len(), 1);
    }

    #[test]
    fn the_shipped_file_is_the_default_file() {
        // apps\larp\pandamart.ini is what the play folder ships; written by
        // `larp pandamart-ini apps\larp\pandamart.ini` after a change here.
        let shipped = include_str!("../pandamart.ini");
        assert!(shipped.replace("\r\n", "\n") == default_file(), "apps/larp/pandamart.ini is not the default file: write it again");
    }

    #[test]
    fn platinum_has_a_default_for_old_files_and_a_separate_one_time_price() {
        let price = K::PANDAMED_PLATINUM as usize;
        assert_eq!(parse("[bodyguards]\ndoorman_fee = 15\n").values[price], 500_000.);
        for amount in [0, 325_000] {
            let custom = parse(&format!("[insurance]\npandamed_platinum = {amount}\n"));
            assert!(custom.faults.is_empty());
            assert_eq!(custom.values[price], f64::from(amount));
        }
    }

    #[test]
    fn island_security_and_gym_prices_are_independent_in_old_and_new_files() {
        let prices = [K::ISLAND_DOCK, K::ISLAND_SECURITY, K::ISLAND_GYM];
        let old = parse("[homes]\nisland_dock = 123\n");
        assert!(old.faults.is_empty());
        assert_eq!(prices.map(|k| old.values[k as usize]), [123., 450_000., 150_000.]);
        let custom = parse("[homes]\nisland_security = 0\nisland_gym = 12500\n");
        assert!(custom.faults.is_empty());
        assert_eq!(prices.map(|k| custom.values[k as usize]), [250_000., 0., 12_500.]);
    }

    #[test]
    fn pandamart_terms_are_independent_of_storefronts_and_support_old_files() {
        let terms = [K::BIZ_PANDAMART_PRICE, K::BIZ_PANDAMART_DAY, K::BIZ_SALON_PRICE];
        let old = parse("[businesses]\nsalon_belle_price = 19\n");
        assert_eq!(terms.map(|k| old.values[k as usize]), [500_000_000., 2_500_000., 19.]);
        let custom = parse("[businesses]\npandamart_price = 1234\npandamart_per_day = 0\n");
        assert!(custom.faults.is_empty());
        assert_eq!(terms.map(|k| custom.values[k as usize]), [1_234., 0., 50_000.]);
    }

    #[test]
    fn every_spec_has_an_independent_price_and_legacy_files_still_work() {
        let mut ini = String::from("[vehicles]\n");
        let mut expected = BTreeMap::new();
        for (index, row) in include_str!("vehicles.tsv").lines().enumerate() {
            let (key, name) = row.split_once('\t').unwrap();
            let key = u32::from_str_radix(key.trim_start_matches("0x"), 16).unwrap();
            let price = 10_000 + index as u32;
            assert!(expected.insert(key, price).is_none());
            assert!(!TABLE.iter().any(|t| t.key == name));
            ini.push_str(&format!("{name} = {price}\n"));
        }
        let read = parse(&ini);
        assert!(read.faults.is_empty());
        assert_eq!(read.vehicle_prices, expected);
        let legacy = parse("[vehicles]\nunsold_vehicle = 19\n");
        assert!(legacy.vehicle_prices.is_empty());
        assert_eq!(legacy.values[K::UNSOLD_VEHICLE as usize], 19.);
        let priced = parse("BMX=0\nmammatus=$7,654\ncoquette4=12.5\nyakuruna=1_000_000_001\nairbus=1\nairbus=default\n");
        assert_eq!(priced.faults.len(), 3);
        assert_eq!(priced.vehicle_prices, BTreeMap::from([(0x45b721d7,0), (0xcb7d618d,7654), (0xd7bea08e,MONEY as u32)]));
    }

    #[test]
    fn older_furniture_prices_keep_their_overrides_after_pandakea_expansion() {
        let old = parse("[furniture]\nfurniture_sofa = 2200\nfurniture_snake_plant = 0\n");
        assert!(old.faults.is_empty());
        for item in TABLE.iter().filter(|t| t.section == "furniture") {
            let expected = match item.id {
                K::FURNITURE_SOFA => 2200.0,
                K::FURNITURE_SNAKE_PLANT => 0.0,
                _ => item.default,
            };
            assert_eq!(old.values[item.id as usize], expected, "{}", item.key);
        }
    }

    #[test]
    fn pet_prices_are_independent_and_older_settings_keep_the_defaults() {
        let pets = [K::CAT, K::DOG, K::MACAW, K::IGUANA];
        let old = parse("[staff]\nbutler = 1\n");
        assert_eq!(pets.map(|k| old.values[k as usize]), [1_500., 3_000., 15_000., 10_000.]);
        let custom = parse("[pets]\ncat = 0\ndog = 50\nmacaw = 7500\niguana = 12000\n");
        assert!(custom.faults.is_empty());
        assert_eq!(pets.map(|k| custom.values[k as usize]), [0., 50., 7_500., 12_000.]);
        // Editing an older file must leave every newly added price at its default.
        let mut overrides = String::from("[pets]\n");
        let all: Vec<_> = TABLE.iter().filter(|t| t.section == "pets").collect();
        for (i, pet) in all.iter().enumerate() {
            if !pets.contains(&pet.id) {
                assert_eq!(custom.values[pet.id as usize], pet.default);
            }
            overrides.push_str(&format!("{} = {i}\n", pet.key));
        }
        let edited = parse(&overrides);
        assert!(edited.faults.is_empty());
        for (i, pet) in all.iter().enumerate() {
            assert_eq!(edited.values[pet.id as usize], i as f64);
        }
    }

    #[test]
    fn a_number_set_is_used_and_the_rest_stay() {
        let r = parse("[homes]\nvice_seven_condo = 900000\n[bribes]\nlook_away_minutes = 7   # longer\nlook_away_price = $30,000\n");
        assert!(r.faults.is_empty(), "{:?}", r.faults);
        assert_eq!(r.set, 3);
        assert_eq!(r.values[K::HOME_VICE_SEVEN_CONDO as usize], 900_000.0);
        assert_eq!(r.values[K::LOOK_MINUTES as usize], 7.0);
        assert_eq!(r.values[K::LOOK_PRICE as usize], 30_000.0);
        assert_eq!(r.values[K::HOME_PEGASSI_PENTHOUSE as usize], 2_500_000.0);
        // The key alone finds it, in any section or none; case does not matter.
        let r = parse("Vice_Seven_Condo=1\n");
        assert_eq!(r.values[K::HOME_VICE_SEVEN_CONDO as usize], 1.0);
        assert!(r.faults.is_empty());
        // Decimals where the key has them.
        let r = parse("sunrise_trailer_per_hour = 9.25\n");
        assert_eq!(r.values[K::OP_TRAILER_RATE as usize], 9.3);
    }

    #[test]
    fn values_are_clamped_to_their_range() {
        let r = parse("vice_seven_condo = -5\nsleep_hours = 99\nheat_stars = 0\nlook_away_price = 99999999999999999999999999\nclear_road_round_to = 0\n");
        assert_eq!(r.faults.len(), 5, "{:?}", r.faults);
        assert_eq!(r.values[K::HOME_VICE_SEVEN_CONDO as usize], 0.0);
        assert_eq!(r.values[K::SLEEP_HOURS as usize], 23.0);
        assert_eq!(r.values[K::HEAT_STARS as usize], 1.0);
        assert_eq!(r.values[K::LOOK_PRICE as usize], MONEY as f64);
        assert_eq!(r.values[K::ROAD_ROUND as usize], 1.0);
        assert!(r.faults[0].starts_with("line 1: 'vice_seven_condo = -5' is below 0"), "{}", r.faults[0]);
        assert!(r.faults[1].contains("above 23"), "{}", r.faults[1]);
    }

    #[test]
    fn bad_lines_keep_the_default_and_say_why() {
        let text = "[homes]\nvice_seven_condo = abc\nno_such_key = 5\njust words\n[broken\nsleep_hours = 7.5\nmeal_minutes =\nlook_away_price = inf\nlook_away_minutes = NaN\ncook = 1e3\nfridge_mid = 1.2.3\n";
        let r = parse(text);
        assert_eq!(r.values, defaults());
        assert_eq!(r.set, 0);
        assert_eq!(r.faults.len(), 10, "{:?}", r.faults);
        assert_eq!(r.faults[0], "line 2: 'vice_seven_condo = abc' is not a number; using 850000");
        assert!(r.faults[1].contains("'no_such_key' is not a key"));
        assert!(r.faults[2].contains("is not a 'key = number' line"));
        assert!(r.faults[3].contains("is not a section"));
        assert!(r.faults[4].contains("is not a whole number; using 8"));
    }

    #[test]
    fn duplicates_use_the_last_line() {
        let r = parse("look_away_price = 1000\nlook_away_price = 2000\n");
        assert_eq!(r.values[K::LOOK_PRICE as usize], 2000.0);
        assert_eq!(r.set, 1);
        assert_eq!(r.faults, vec!["line 2: 'look_away_price' was set on line 1 too; using line 2".to_owned()]);
    }

    #[test]
    fn any_content_is_read_without_a_fault_of_ours() {
        // Empty, only a BOM, only blank lines, garbage bytes, a huge line.
        for text in ["", "\u{feff}", "\n\n\r\n", "\u{0}\u{1}\u{7f}=\u{2}", "=", "= 5", "[", "]", "#", ";x = 1"] {
            let r = parse(text);
            assert_eq!(r.values, defaults(), "{text:?}");
        }
        let garbage: Vec<u8> = (0..20_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
        let r = parse(&String::from_utf8_lossy(&garbage));
        assert_eq!(r.values.len(), TABLE.len());
        let big = format!("vice_seven_condo = {}", "9".repeat(300));
        let r = parse(&big);
        assert_eq!(r.values[K::HOME_VICE_SEVEN_CONDO as usize], MONEY as f64);
        assert!(r.faults[0].len() < 200);
        // Too long for a number at all (no finite value): the default.
        let long = format!("vice_seven_condo = {}", "9".repeat(5000));
        let r = parse(&long);
        assert_eq!(r.values[K::HOME_VICE_SEVEN_CONDO as usize], 850_000.0);
        assert!(r.faults[0].len() < 200);
    }

    #[test]
    fn texts() {
        assert_eq!(count(1, "minute", "minutes"), "1 minute");
        assert_eq!(count(15, "minute", "minutes"), "15 minutes");
        assert_eq!(word(2), "two");
        assert_eq!(word(30), "30");
        assert_eq!(fill("Eat: {meal} pass. Shower: {shower} pass."), "Eat: 15 minutes pass. Shower: 20 minutes pass.");
        assert_eq!(short_money(25_000), "$25k");
        assert_eq!(short_money(7_500), "$7,500");
        assert_eq!(short_money(500), "$500");
        assert_eq!(clock(45), [0, 45, 0]);
        assert_eq!(clock(150), [2, 30, 0]);
    }
}
