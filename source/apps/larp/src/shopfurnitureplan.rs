//! Movable furnishings in metres from the finished floor. The same model
//! bounds serve the placement preview, clearance checks and saved layouts.
use crate::shopconfig::{self, K};

pub(crate) const ORIGIN: [f32; 3] = [-7632.7, -5602.2, 3.45];
// Count physical props. The full vault, gym, guards and courier also
// need room in the island's shared object pool.
pub(crate) const MAX_SLOTS: usize = 21;
const HALF_WIDTH: f32 = 3.5 * 4.4375;
const HALF_DEPTH: f32 = 4.5 * 1.850586;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Placement {
    pub(crate) kind: u16,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) heading: f32,
}

pub(crate) struct Item {
    pub(crate) name: &'static str,
    key: K,
    model: &'static str,
    atop: Option<(&'static str, f32, f32)>,
    bounds: [f32; 4],
    height: f32,
    lift: f32,
}

const fn item(
    key: K,
    name: &'static str,
    model: &'static str,
    bounds: [f32; 4],
    height: f32,
) -> Item {
    Item {
        name,
        key,
        model,
        bounds,
        height,
        atop: None,
        lift: 0.,
    }
}

impl Item {
    pub(crate) fn bounds(&self) -> [f32; 4] {
        self.bounds
    }

    pub(crate) fn slots(&self) -> usize {
        1 + usize::from(self.atop.is_some())
    }

    const fn with(mut self, model: &'static str, depth: f32, elevation: f32) -> Self {
        self.atop = Some((model, depth, elevation));
        self
    }

    // Some model pivots sit above the lowest point. Offset the physical
    // prop while keeping the editor's saved Z at finished floor level.
    const fn lifted(mut self, amount: f32) -> Self {
        self.lift = amount;
        self
    }

    const fn rug(self) -> Self {
        self.lifted(0.01)
    }
}

// IDs are saved by index. Append new items only. Bounds are local X/Y
// minima and maxima relative to the model pivot, including bed headboards.
// Use room survey dimensions where measured and conservative estimates for
// smaller fixtures. Both heights and footprints cover the whole group.
#[rustfmt::skip]
pub(crate) const CATALOG: &[Item] = &[
    item(K::FURNITURE_SOFA, "Sofa", "prop_am_sofa_01a_3s", [-1.28, -0.84, 1.27, 0.18], 1.00),
    item(K::FURNITURE_YACHT_SOFA, "Yacht sofa", "mint_yacht_seat_01a", [-1.867, -0.78, 1.867, 0.78], 0.89),
    item(K::FURNITURE_WOODEN_CHAIR, "Wooden chair", "prop_am_chair_wood_01a", [-0.296, -0.294, 0.298, 0.322], 0.946),
    item(K::FURNITURE_COFFEE_TABLE, "Coffee table", "prop_am_table_coffee_01a", [-0.667, -0.342, 0.667, 0.342], 0.618),
    item(K::FURNITURE_NARROW_TABLE, "Narrow table", "mint_yacht_coffee_table_01d", [-0.61, -0.31, 0.61, 0.311], 0.40),
    item(K::FURNITURE_ROUND_TABLE, "Square table", "mint_yacht_coffee_table_01c", [-0.61, -0.61, 0.61, 0.61], 0.41),
    item(K::FURNITURE_SIDE_TABLE, "Side table", "prop_am_table_side_02a", [-0.45, -0.45, 0.45, 0.45], 0.755),
    item(K::FURNITURE_BEDSIDE_LAMP, "Night light set", "prop_am_table_side_02a", [-0.45, -0.45, 0.45, 0.45], 0.971).with("prop_am_light_table_01a", 0., 0.755),
    item(K::FURNITURE_FLOOR_LAMP, "Floor lamp", "prop_am_light_floor_lamp_03a", [-0.21, -0.28, 0.21, 0.28], 2.23),
    item(K::FURNITURE_TV_AND_STAND, "TV and stand", "prop_am_tv_stand_01a", [-0.702, -0.603, 0.702, 0.002], 1.582).with("prop_am_tv_04a", -0.30, 0.806),
    item(K::FURNITURE_LARGE_PLANTER, "Large planter", "veg_pot_plantmix_lrg_01", [-1.314, -0.60, 1.07, 0.572], 1.711).lifted(0.0093),
    item(K::FURNITURE_SNAKE_PLANT, "Snake plant", "veg_pot_snakeplant_int_02", [-0.306, -0.346, 0.271, 0.345], 1.35).lifted(0.0191),
    item(K::FURNITURE_KING_BED, "King bed", "prop_am_bed_king_02a", [-1.32, -2.44, 1.24, 0.00], 1.16),
    item(K::FURNITURE_DOUBLE_BED, "Double bed", "prop_am_bed_double_02a", [-0.90, -2.25, 0.90, 0.01], 0.93),
    item(K::FURNITURE_WARDROBE, "Wardrobe", "prop_am_wardrobe_01a", [-0.74, -0.70, 0.74, 0.01], 2.22),
    item(K::FURNITURE_DRAWERS, "Drawers", "prop_am_drawers_unit_01b", [-0.311, -0.501, 0.32, 0.096], 0.801),
    item(K::FURNITURE_STRIPED_RUG, "Striped rug", "mint_rug_03b", [-1.55, -0.91, 1.55, 0.91], 0.04).rug(),
    item(K::FURNITURE_SQUARE_RUG, "Round rug", "mint_rug_19a", [-0.754, -0.755, 0.752, 0.751], 0.032).rug(),
    // The solid plinths sit on the floor at the authored origin. Their
    // bounds include invisible geometry below the base. Lifting by -min.z
    // leaves a visible gap under the sunbed and hot tub.
    item(K::FURNITURE_SUNBED, "Sunbed", "mint_yacht_sunbed_01a", [-1.14, -0.86, 1.13, 0.86], 0.62),
    item(K::FURNITURE_HOT_TUB, "Hot tub", "prefab_am_garden_hottub_01a", [-1.533, -1.64, 1.536, 1.39], 0.949),
    // Chairs
    item(K::FURNITURE_CLUB_ARMCHAIR, "Club armchair", "prop_am_chair_arm_01a", [-0.554, -0.95, 0.556, 0.031], 0.991),
    item(K::FURNITURE_WICKER_CHAIR, "Wicker chair", "prop_am_chair_wicker_02a", [-0.289, -0.283, 0.29, 0.354], 1.034).lifted(0.0031),
    item(K::FURNITURE_SLAT_CHAIR, "Lyre chair", "prop_am_chair_wood_20a", [-0.251, -0.279, 0.253, 0.286], 0.954),
    item(K::FURNITURE_STEEL_CHAIR, "Steel chair", "prop_am_chair_metal_07a", [-0.231, -0.315, 0.231, 0.262], 0.965).lifted(0.0042),
    item(K::FURNITURE_ROCKING_CHAIR, "Rocking chair", "prop_am_chair_rocking_01a", [-0.386, -0.475, 0.386, 0.558], 1.205),
    item(K::FURNITURE_LEATHER_CHAIR, "Leather chair", "prop_am_chair_leather_01a", [-0.343, -0.344, 0.34, 0.44], 1.021),
    item(K::FURNITURE_GAMING_CHAIR, "Gaming chair", "prop_am_chair_gaming_01a", [-0.372, -0.32, 0.372, 0.437], 1.303),
    item(K::FURNITURE_BAR_STOOL, "Woven stool", "prop_am_chair_stool_39a", [-0.227, -0.308, 0.231, 0.307], 0.408),
    // Lounge
    item(K::FURNITURE_LOVESEAT, "Loveseat", "prop_am_sofa_01a_2s", [-0.895, -0.799, 0.897, 0.16], 0.991),
    item(K::FURNITURE_DEEP_SOFA, "Deep sofa", "prop_am_sofa_02a_3s", [-1.308, -1.024, 1.311, 0.02], 0.978),
    item(K::FURNITURE_MODERN_SOFA, "Modern sofa", "prop_am_sofa_modern_01a", [-1.65, -0.534, 1.65, 0.552], 0.859),
    item(K::FURNITURE_READING_SEAT, "Reading seat", "prop_am_sofa_03a_1s", [-0.38, -0.461, 0.38, 0.416], 1.15),
    item(K::FURNITURE_FOOTSTOOL, "Petal ottoman", "mint_footstool_01a", [-0.719, -0.719, 0.719, 0.719], 0.506),
    item(K::FURNITURE_HALL_BENCH, "Hall bench", "prop_am_bench_int_01a", [-0.60, -0.225, 0.601, 0.226], 0.451),
    item(K::FURNITURE_WOODEN_BENCH, "Wooden bench", "prop_am_bench_wood_01a", [-1.019, -0.591, 1.014, 0.307], 0.96),
    item(K::FURNITURE_FOLDING_CHAIR, "Folding chair", "prop_am_chair_fold_01a", [-0.351, -0.402, 0.351, 0.308], 0.938),
    // Dining
    item(K::FURNITURE_DINING_TABLE, "Linen table", "prop_am_table_dining_01a", [-0.49, -0.476, 0.482, 0.487], 0.764).lifted(0.0079),
    item(K::FURNITURE_FAMILY_TABLE, "Bistro table", "prop_am_table_dining_02a", [-0.425, -0.425, 0.425, 0.425], 0.75),
    item(K::FURNITURE_LOUIS_CONSOLE, "Gilded console", "prop_am_table_console_louisxv_01a", [-1.076, -0.423, 1.076, 0.423], 0.956),
    item(K::FURNITURE_CAFE_TABLE, "Cafe table", "prop_am_table_wood_cafe_01a", [-0.50, -0.50, 0.50, 0.50], 0.75),
    item(K::FURNITURE_CARVED_TABLE, "Carved table", "prop_am_table_ornate_01a", [-0.903, -0.904, 0.906, 0.905], 0.765),
    item(K::FURNITURE_GLASS_TABLE, "Glass table", "prop_am_table_glass_01a", [-0.517, -0.515, 0.513, 0.515], 0.551),
    item(K::FURNITURE_PETITE_TABLE, "Round side table", "prop_am_table_side_small_07a", [-0.507, -0.507, 0.507, 0.507], 0.55),
    item(K::FURNITURE_LOW_TABLE, "Low table", "prop_am_table_coffee_19a", [-0.615, -0.389, 0.615, 0.389], 0.45),
    // Study
    item(K::FURNITURE_WRITING_DESK, "Writing desk", "prop_am_desk_wood_01a", [-0.851, -0.303, 0.851, 0.303], 0.75),
    item(K::FURNITURE_METAL_DESK, "Metal desk", "prop_am_desk_metal_01a", [-0.761, -0.408, 0.761, 0.307], 0.77).lifted(0.0194),
    item(K::FURNITURE_OFFICE_DESK, "Corner desk", "prop_am_desk_office_01a", [-1.125, -1.851, 1.097, 0.00], 0.756),
    item(K::FURNITURE_OFFICE_CHAIR, "Office chair", "prop_am_chair_office_01a", [-0.294, -0.311, 0.285, 0.34], 0.904),
    item(K::FURNITURE_EXECUTIVE_CHAIR, "Executive chair", "prop_am_chair_manager_01a", [-0.422, -0.379, 0.422, 0.355], 1.142),
    item(K::FURNITURE_OFFICE_CABINET, "Office cart", "prop_am_cabinet_office_09b", [-0.477, -0.328, 0.485, 0.322], 0.911),
    item(K::FURNITURE_FILING_CABINET, "Filing cabinet", "prop_am_cabinet_filing_01a", [-0.251, -0.652, 0.25, 0.00], 1.602),
    item(K::FURNITURE_PAPER_BASKET, "Paper basket", "prop_am_bin_paper_04a", [-0.145, -0.144, 0.138, 0.142], 0.361),
    // Storage
    item(K::FURNITURE_BOOKCASE, "Bookcase", "prop_am_shelf_book_01a", [-0.485, -0.438, 0.485, 0.048], 0.906),
    item(K::FURNITURE_CUBE_SHELVES, "Cube shelves", "mint_shelf_cubes_01a", [-0.596, -0.298, 0.582, 0.004], 1.157),
    item(K::FURNITURE_BAMBOO_SHELVES, "Bamboo shelves", "prop_am_shelf_bamboo_01a", [-0.54, -0.342, 0.54, 0.004], 1.642),
    item(K::FURNITURE_METAL_SHELVES, "Metal shelves", "prop_am_shelf_metal_01a", [-0.795, -0.27, 0.795, 0.269], 2.001),
    item(K::FURNITURE_STORAGE_RACK, "Storage rack", "prop_am_shelf_storage_01a", [-0.713, -0.308, 0.624, 0.308], 2.247),
    item(K::FURNITURE_OAK_SHELVES, "Oak shelves", "prop_am_shelf_wood_02a", [-0.888, -0.372, 0.847, 0.01], 0.648).lifted(0.0195),
    item(K::FURNITURE_DRINKS_CABINET, "Drinks cabinet", "prop_am_cabinet_drinks_01a", [-0.215, -0.479, 0.212, 0.485], 1.576),
    item(K::FURNITURE_DISPLAY_CASE, "Display case", "prop_am_cabinet_display_01a", [-0.742, -0.487, 0.742, 0.00], 1.968),
    // Beds & dressers
    item(K::FURNITURE_TWIN_BED, "Twin bed", "prop_am_bed_twin_02a", [-0.688, -2.267, 0.672, -0.001], 1.16),
    item(K::FURNITURE_LOW_QUEEN_BED, "Low queen bed", "prop_am_bed_queen_01a", [-0.855, -2.258, 0.855, -0.005], 0.618),
    item(K::FURNITURE_QUEEN_BED, "Queen bed", "prop_am_bed_queen_02a", [-1.021, -2.42, 0.995, 0.00], 1.162),
    item(K::FURNITURE_FOLDING_BED, "Folding bed", "prop_am_bed_fold_01a", [-0.63, -1.054, 0.628, 1.051], 0.83).lifted(0.0038),
    item(K::FURNITURE_CRIB, "Crib", "prop_am_bed_crib_01a", [-0.426, -0.751, 0.426, 0.751], 0.901),
    item(K::FURNITURE_CHEST_OF_DRAWERS, "Nightstand", "prop_am_drawers_unit_01a", [-0.311, -0.523, 0.311, 0.00], 0.601),
    item(K::FURNITURE_VANITY_TABLE, "Vanity table", "prop_am_table_dressing_01a", [-0.432, -0.277, 0.426, 0.277], 0.767).lifted(0.0166),
    item(K::FURNITURE_COAT_STAND, "Coat stand", "prop_am_coatrack_01a", [-0.248, -0.321, 0.304, 0.281], 1.866),
    // Kitchen
    item(K::FURNITURE_REFRIGERATOR, "Refrigerator", "prop_am_fridge_01a", [-0.443, -0.90, 0.445, 0.003], 1.651),
    item(K::FURNITURE_MINI_FRIDGE, "Mini fridge", "prop_am_fridge_half_01a", [-0.352, -0.703, 0.261, 0.003], 0.843),
    item(K::FURNITURE_CHEST_FREEZER, "Chest freezer", "prop_am_fridge_chest_01a", [-0.656, -0.992, 0.657, 0.00], 0.842),
    item(K::FURNITURE_KITCHEN_RANGE, "Kitchen range", "prop_am_cooker_01a", [-0.358, -0.715, 0.356, 0.019], 1.141),
    item(K::FURNITURE_ELECTRIC_STOVE, "Portable stovetop", "prop_am_stove_electric_01a", [-0.25, -0.153, 0.25, 0.138], 0.066),
    item(K::FURNITURE_MICROWAVE, "Microwave", "prop_am_microwave_01a", [-0.293, -0.479, 0.292, 0.005], 0.353),
    item(K::FURNITURE_TOASTER, "Toaster", "prop_am_toaster_01a", [-0.177, -0.09, 0.154, 0.09], 0.227),
    item(K::FURNITURE_COFFEE_MAKER, "Coffee maker", "prop_am_coffee_machine_01a", [-0.51, -0.375, 0.51, 0.262], 0.481),
    // Utility
    item(K::FURNITURE_CLOTHES_DRYER, "Clothes dryer", "prop_am_dryer_01a", [-0.329, -0.66, 0.343, 0.036], 1.084),
    item(K::FURNITURE_WASHING_MACHINE, "Washing machine", "prop_am_washing_machine_01a", [-0.33, -0.652, 0.344, 0.023], 1.067),
    item(K::FURNITURE_INDOOR_BIN, "Indoor bin", "prop_am_bin_int_01a", [-0.197, -0.193, 0.197, 0.193], 0.899),
    item(K::FURNITURE_RECYCLING_BIN, "Recycling bin", "prop_am_bin_recycle_01a", [-0.302, -0.343, 0.302, 0.343], 1.301),
    item(K::FURNITURE_VACUUM_CLEANER, "Vacuum cleaner", "prop_am_vacuum_01a", [-0.17, -0.42, 0.17, 0.00], 1.193).lifted(0.0341),
    item(K::FURNITURE_TOWER_FAN, "Tower fan", "prop_am_fan_tower_01a", [-0.143, -0.142, 0.142, 0.142], 1.023),
    item(K::FURNITURE_PEDESTAL_FAN, "Pedestal fan", "prop_am_fan_stand_01a", [-0.352, -0.316, 0.353, 0.315], 1.497),
    item(K::FURNITURE_FLOOR_FAN, "Floor fan", "prop_am_fan_floor_01a", [-0.358, -0.221, 0.358, 0.22], 0.775),
    // Music & games
    item(K::FURNITURE_HI_FI_SPEAKER, "Hi-fi speaker", "prop_am_speaker_04a", [-0.131, -0.147, 0.131, 0.149], 0.549),
    item(K::FURNITURE_SPEAKER_DOCK, "Speaker dock", "prop_am_speaker_dock_01a", [-0.204, -0.111, 0.204, 0.001], 0.154),
    item(K::FURNITURE_RECORD_PLAYER, "Record player", "prop_am_turntable_01a", [-0.261, -0.218, 0.221, 0.222], 0.16),
    item(K::FURNITURE_STEREO, "Boombox", "prop_am_stereo_01a", [-0.311, -0.109, 0.286, 0.078], 0.353),
    item(K::FURNITURE_GUITAR_AMP, "Guitar amp", "prop_am_guitar_amp_01a", [-0.326, -0.19, 0.325, 0.19], 0.662),
    item(K::FURNITURE_JUKEBOX, "Jukebox", "prop_am_jukebox_01a", [-0.459, -0.324, 0.457, 0.357], 1.601),
    item(K::FURNITURE_ARCADE_CABINET, "Arcade cabinet", "prop_am_arcade_game_01a", [-0.365, -0.851, 0.364, 0.019], 1.849).lifted(0.0034),
    item(K::FURNITURE_PING_PONG_TABLE, "Ping pong table", "prop_am_table_tennis_01a", [-0.92, -1.381, 0.91, 1.364], 0.913),
    // Garden
    item(K::FURNITURE_BARBECUE, "Barbecue", "prop_am_bbq_01a", [-0.303, -0.362, 0.303, 0.303], 1.099),
    item(K::FURNITURE_SMOKER, "Smoker", "prop_am_bbq_smoker_01a", [-0.948, -0.371, 0.846, 0.428], 1.396),
    item(K::FURNITURE_GARDEN_BENCH, "Garden bench", "prop_am_bench_garden_01a", [-0.742, -0.23, 0.745, 0.381], 0.463),
    item(K::FURNITURE_PICNIC_TABLE, "Picnic table", "prop_am_table_picnic_01a", [-0.75, -0.825, 0.75, 0.826], 0.757),
    item(K::FURNITURE_WICKER_TABLE, "Wicker table", "prop_am_table_wicker_01a", [-0.251, -0.235, 0.251, 0.235], 0.451),
    item(K::FURNITURE_CAMPING_CHAIR, "Camping chair", "prop_am_chair_camping_01a", [-0.448, -0.313, 0.448, 0.257], 0.951),
    item(K::FURNITURE_LAWN_FLAMINGO, "Lawn flamingo", "prop_am_garden_ornament_flamingo_01a", [-0.192, -0.369, 0.191, 0.435], 1.277),
    item(K::FURNITURE_GARDEN_FOUNTAIN, "Garden fountain", "prop_am_garden_fountain_01a", [-0.952, -0.952, 0.952, 0.952], 1.397),
    // Decor
    item(K::FURNITURE_PAPER_LAMP, "Slatted lamp", "prop_am_light_floor_lamp_01a", [-0.295, -0.299, 0.293, 0.288], 1.803),
    item(K::FURNITURE_GLOBE_LAMP, "Globe lamp", "prop_am_light_globe_lamp_01b", [-0.135, -0.135, 0.135, 0.135], 0.27).lifted(0.022),
    item(K::FURNITURE_TABLE_LAMP, "Table lamp", "prop_am_light_table_02a", [-0.332, -0.334, 0.332, 0.331], 0.629),
    item(K::FURNITURE_GLASS_VASE, "Ribbed vase", "prop_am_vase_01a", [-0.122, -0.121, 0.121, 0.121], 0.358),
    item(K::FURNITURE_BAMBOO_VASE, "Bamboo vase", "prop_am_vase_bamboo_01a", [-0.169, -0.111, 0.189, 0.183], 1.864),
    item(K::FURNITURE_BOOK_STACK, "Book stack", "prop_am_book_art_stack_01a", [-0.13, -0.161, 0.131, 0.161], 0.104),
    item(K::FURNITURE_FRUIT_BOWL, "Fruit bowl", "prop_am_con_bowl_fruit_01a", [-0.21, -0.21, 0.21, 0.21], 0.186),
    item(K::FURNITURE_FLOWER_BOUQUET, "Flower bouquet", "veg_pot_bouquet_int_15", [-0.153, -0.153, 0.145, 0.14], 0.333),
    // Club room
    item(K::FURNITURE_STUDIO_DRUM_KIT, "Studio drum kit", "prop_am_drum_kit_01a", [-0.89166504, -0.5840647, 0.8905822, 0.45687345], 1.27015788).lifted(0.10395688),
    item(K::FURNITURE_DJ_BOOTH, "DJ booth", "prop_am_dj_desk_01a", [-0.825195, -0.405273, 0.825195, 0.405273], 1.091098531).lifted(0.011232631),
    item(K::FURNITURE_HUNTING_ARCADE, "Hunting arcade", "prop_am_arcade_game_hunting_01a", [-0.35806012, -0.687988, 0.3559634, 0.3579372], 1.7974649456).lifted(0.0009851456),
    item(K::FURNITURE_CHECKERS_TABLE, "Checkers table", "prop_am_table_checkers_01a", [-1.0995607, -1.0995607, 1.0995607, 1.0995607], 0.8572850566).lifted(0.0005236566),
    item(K::FURNITURE_CONGA_DRUM, "Conga drum", "prop_am_drum_conga_01a", [-0.3184488, -0.32085595, 0.32021484, 0.31780794], 0.82118607),
    item(K::FURNITURE_TABLETOP_ARCADE, "Tabletop arcade", "prop_am_desktop_arcade_01a", [-0.057196, -0.055247, 0.057196, 0.059606582], 0.1905734),
    item(K::FURNITURE_TOUR_AMPLIFIER, "Tour amplifier", "prop_am_guitar_amp_02a", [-0.37207, -0.14907059, 0.37207, 0.15488294], 0.62207020302832).lifted(0.00000020302832),
    // Relax
    item(K::FURNITURE_BAMBOO_SOFA, "Bamboo sofa", "prop_am_sofa_bamboo_01a_3s", [-1.1610938, -0.4001767, 1.1800231, 0.4234767], 0.9321338428774).lifted(0.0000048428774),
    item(K::FURNITURE_RATTAN_LOVESEAT, "Rattan loveseat", "prop_am_sofa_ratan_01a_2s", [-0.615723, -0.38646433, 0.61084, 0.46501505], 0.7766274335).lifted(0.0020287335),
    item(K::FURNITURE_HARBOR_ARMCHAIR, "Harbor armchair", "prop_am_chair_arm_04a", [-0.71504885, -0.7537811, 0.7165398, 0.212603], 0.7895871212835).lifted(0.0000126212835),
    item(K::FURNITURE_LAGOON_ARMCHAIR, "Lagoon armchair", "prop_am_chair_arm_11a", [-0.26616338, -0.34639397, 0.26620898, 0.2168183], 1.0452394386).lifted(0.0011731386),
    item(K::FURNITURE_BAY_ARMCHAIR, "Bay armchair", "prop_am_chair_arm_18a", [-0.35193545, -0.31295598, 0.34950322, 0.32875004], 0.8523750164).lifted(0.0045332164),
    item(K::FURNITURE_CLUB_CHAIR, "Club chair", "prop_am_chair_club_01a", [-0.36422837, -0.4445544, 0.37024692, 0.3093356], 0.8112418814).lifted(0.0041142814),
    item(K::FURNITURE_FOUR_SEAT_SOFA, "Four-seat sofa", "prop_am_sofa_39a_4s", [-1.6642247, -0.472168, 1.6673295, 0.63022196], 0.7763539893).lifted(0.0064485893),
    item(K::FURNITURE_SUNSET_SOFA, "Sunset sofa", "prop_am_sofa_34a_3s", [-1.24512, -0.82033914, 1.24512, 0.0022232607], 0.89458585),
    // Statement lights
    item(K::FURNITURE_PALM_LAMP, "Palm lamp", "prop_am_light_floor_palm_lamp_01a", [-0.3607316, -0.31976035, 0.282715, 0.36704087], 1.72754),
    item(K::FURNITURE_TOWER_LIGHT, "Tower light", "prop_am_light_floor_tower_01a", [-0.15288705, -0.15361872, 0.15273672, 0.15127167], 1.374378574).lifted(0.003617674),
    item(K::FURNITURE_UPLIGHTER, "Uplighter", "prop_am_light_floor_torchiere_02a", [-0.27131835, -0.27131835, 0.27131835, 0.27131835], 1.61426),
    item(K::FURNITURE_LAVA_LAMP, "Lava lamp", "prop_am_light_table_liquid_lamp_01a", [-0.09140526, -0.09140426, 0.09140326, 0.09140426], 0.42705),
    item(K::FURNITURE_BANKER_LAMP, "Banker lamp", "prop_am_light_table_task_banker_01a", [-0.14860623, -0.160645, 0.14765023, 0.09915648], 0.4136669961).lifted(0.0007298961),
    item(K::FURNITURE_SALT_LAMP, "Salt lamp", "prop_am_lamp_salt_01a", [-0.091002606, -0.09169098, 0.09694261, 0.093246974], 0.311075301).lifted(0.009200901),
    item(K::FURNITURE_CUBE_LIGHT, "Cube light", "prop_am_light_table_cube_01a", [-0.16893317, -0.1466523, 0.16543718, 0.14463829], 0.4298001),
    // Patio
    item(K::FURNITURE_DECK_CHAIR, "Deck chair", "prop_am_chair_deck_01a", [-0.34540355, -0.4734806, 0.34540355, 0.46508402], 0.989100870113).lifted(0.000027120113),
    item(K::FURNITURE_PATIO_CHAIR, "Patio chair", "prop_am_chair_metalpatio_01a", [-0.28522623, -0.28280428, 0.28554225, 0.29381585], 0.93682295).lifted(0.02018112),
    item(K::FURNITURE_PATIO_TABLE, "Patio table", "prop_am_table_metalpatio_01a", [-0.49487394, -0.49422988, 0.49508792, 0.49573186], 0.761144951).lifted(0.011144951),
    item(K::FURNITURE_ORCHARD_TABLE, "Orchard table", "prop_am_table_garden_03a", [-0.8502579, -0.50307864, 0.850098, 0.5030776], 0.7500167),
    item(K::FURNITURE_BARREL_TABLE, "Barrel table", "prop_am_table_barrel_01a", [-0.59847045, -0.59847045, 0.59847045, 0.59847045], 1.050068041459).lifted(0.000002041459),
    item(K::FURNITURE_COURTYARD_BENCH, "Courtyard bench", "prop_am_bench_garden_02a", [-0.6520163, -0.22607383, 0.649414, 0.22597757], 0.462183097252903).lifted(0.000000037252903),
    item(K::FURNITURE_BOARDWALK_BENCH, "Boardwalk bench", "prop_am_bench_wood_03a", [-0.90502626, -0.286609, 0.90647066, 0.30014905], 1.0140911),
    item(K::FURNITURE_CANVAS_CHAIR, "Canvas chair", "prop_am_chair_canvas_01a", [-0.33466727, -0.2912082, 0.3351658, 0.28400493], 1.003589431877).lifted(0.000012531877),
    // Entry hall
    item(K::FURNITURE_RIVER_TABLE, "River table", "prop_am_table_river_01a", [-0.9020771, -0.5000961, 0.91462916, 0.5000961], 0.75764371455268).lifted(0.00000011455268),
    item(K::FURNITURE_COCKTAIL_TABLE, "Cocktail table", "prop_am_table_cocktail_01a", [-0.3587444, -0.3587444, 0.3587444, 0.3587444], 1.2011973185).lifted(0.0010073185),
    item(K::FURNITURE_HALL_CONSOLE, "Hall console", "prop_am_table_console_04a", [-0.958008, -0.3184078, 0.958008, 0.318359], 0.79999768574).lifted(0.00004285574),
    item(K::FURNITURE_LIBRARY_SHELVES, "Library shelves", "prop_am_shelf_book_res_01a", [-0.410156, -0.35669178, 0.43568993, 0.003913015], 1.005927406154).lifted(0.000013206154),
    item(K::FURNITURE_SHOWCASE, "Showcase", "prop_am_cabinet_display_02a", [-0.5187522, -0.4719509, 0.5189148, 0.], 2.07178),
    item(K::FURNITURE_DRAWER_CABINET, "Drawer cabinet", "prop_am_cabinet_drawers_01a", [-0.603516, -0.339356, 0.603516, 0.302246], 0.89993566),
    item(K::FURNITURE_BAMBOO_RACK, "Bamboo rack", "prop_am_shelf_bamboo_02a", [-0.010126982, -0.34901822, 0.40189257, 0.3512636], 1.96070827204).lifted(0.00094497204),
    item(K::FURNITURE_ENTRY_BENCH, "Entry bench", "prop_am_bench_int_04a", [-0.949219, -0.8162585, 0.9759118, 0.048312232], 0.98354002).lifted(0.06882292),
    // Studio
    item(K::FURNITURE_STARTER_DESK, "Starter desk", "prop_am_desk_cheap_01a", [-0.605011, -0.57428575, 0.60498905, 0.0003798306], 0.7500086426735).lifted(0.0000086426735),
    item(K::FURNITURE_MANAGER_DESK, "Manager desk", "prop_am_desk_office_07a", [-0.034999847, -2.2070646, 2.2150002, 0.042969], 1.181796179596).lifted(0.000011179596),
    item(K::FURNITURE_DRAFTING_TABLE, "Drafting table", "prop_am_table_drawing_01a", [-0.6776469, -0.40130308, 0.820312, 0.407715], 1.6797866704).lifted(0.0001642704),
    item(K::FURNITURE_TASK_CHAIR, "Task chair", "prop_am_chair_office_06a", [-0.38988084, -0.34512866, 0.38865182, 0.39900377], 1.0097169065).lifted(0.0053196065),
    item(K::FURNITURE_CONFERENCE_CHAIR, "Conference chair", "prop_am_chair_office_10a", [-0.3413977, -0.333496, 0.34140253, 0.4192252], 1.11965299795).lifted(0.00055699795),
    item(K::FURNITURE_SWING_ARM_LAMP, "Swing arm lamp", "prop_am_light_table_task_swing_01a", [-0.119466856, -0.102723464, 0.3868425, 0.10415946], 0.59598374),
    item(K::FURNITURE_ARCHIVE_CABINET, "Archive cabinet", "prop_am_cabinet_filing_04a", [-0.248047, -0.6518708, 0.248047, 0.], 1.32031),
    item(K::FURNITURE_WATER_COOLER, "Water cooler", "prop_am_watercooler_01a", [-0.22328, -0.3968, 0.22416054, -0.020049], 1.5746865737434).lifted(0.0000069737434),
    // Music room
    item(K::FURNITURE_PARLOR_PIANO, "Parlor piano", "prop_am_piano_01a", [-0.8570701, -1.1345737, 0.8566796, 1.1391983], 1.923456655).lifted(0.018110055),
    item(K::FURNITURE_PIANO_BENCH, "Piano bench", "prop_am_piano_bench_01a", [-0.427734, -0.18814524, 0.427734, 0.188477], 0.455078),
    item(K::FURNITURE_ELECTRIC_KEYBOARD, "Electric keyboard", "prop_am_piano_keyboard_01a", [-0.72085047, -0.15860984, 0.720851, 0.16995957], 0.291252285).lifted(0.019653285),
    item(K::FURNITURE_MICROPHONE_STAND, "Microphone stand", "prop_am_microphone_stand_01a", [-0.18257777, -0.29901153, 0.3415927, 0.29935604], 1.546616846).lifted(0.004007846),
    item(K::FURNITURE_STAGE_SPEAKER, "Stage speaker", "prop_am_speaker_stage_01a", [-0.386719, -0.25952747, 0.3849961, 0.263184], 0.34449237134).lifted(-0.00076682866),
    item(K::FURNITURE_GUITAR_CASE, "Guitar case", "prop_am_guitar_case_01a", [-0.28682625, -0.37738314, 0.2852919, 0.9630539], 0.1906941747).lifted(0.0010738447),
    item(K::FURNITURE_PARTY_SPEAKER, "Party speaker", "prop_am_speaker_portable_01a", [-0.07592228, -0.172852, 0.07625829, 0.173828], 0.152180593).lifted(0.008440293),
    item(K::FURNITURE_MIXING_DESK, "Mixing desk", "prop_am_analoguemixer_01a", [-0.14392498, -0.205977, 0.154433, 0.199196], 0.113218),
    // Rec room
    item(K::FURNITURE_POOL_TABLE, "Pool table", "prop_am_pool_table_01a", [-0.9027879, -1.4653143, 0.9036207, 1.5143318], 0.8057328777).lifted(0.0020160377),
    item(K::FURNITURE_RETRO_ARCADE, "Retro arcade", "prop_am_arcade_game_faile_01a", [-0.3869173, -1.087076, 0.38697106, 0.0010042489], 1.8494598119).lifted(-0.0004555881),
    item(K::FURNITURE_GAME_CONSOLE, "Game console", "prop_am_game_console_01a", [-0.13047309, -0.16874069, 0.13047709, 0.16866052], 0.091360892).lifted(0.002016522),
    item(K::FURNITURE_GAME_CONTROLLER, "Game controller", "prop_am_game_controller_01a", [-0.099012464, -0.0547325, 0.09856111, 0.07266277], 0.0701170624).lifted(0.0060540624),
    item(K::FURNITURE_CHESS_SET, "Chess set", "prop_am_chess_01a", [-0.2881546, -0.288574, 0.2881546, 0.28874955], 0.1875),
    item(K::FURNITURE_CONSPIRACY_GAME, "Conspiracy game", "prop_am_boardgame_conspiracy_01a", [-0.07138598, -0.135742, 0.07138598, 0.135742], 0.098633),
    item(K::FURNITURE_MOVIE_PROJECTOR, "Movie projector", "prop_am_projector_s_01a", [-0.1666, -0.145996, 0.1666, 0.130371], 0.09194512),
    item(K::FURNITURE_TABLE_RADIO, "Table radio", "prop_am_radio_01a", [-0.12854373, -0.0422863, 0.12912647, 0.033203], 0.150002),
    // Pet corner
    item(K::FURNITURE_DOG_BED, "Dog bed", "prop_am_dog_bed_01a", [-0.407059, -0.290039, 0.40311402, 0.32995605], 0.28691375).lifted(0.01744163),
    item(K::FURNITURE_PET_BED, "Pet bed", "prop_am_bed_animal_m_01a", [-0.414062, -0.366211, 0.409668, 0.412109], 0.25551903278).lifted(-0.00046476722),
    item(K::FURNITURE_FEEDING_TRAY, "Feeding tray", "prop_am_dog_foodtray_01a", [-0.23882166, -0.13905968, 0.23846248, 0.13905968], 0.108398),
    item(K::FURNITURE_BIRDCAGE, "Birdcage", "prop_am_birdcage_01a", [-0.43923336, -0.27077296, 0.44321132, 0.26893705], 0.7099344353005).lifted(0.0000035353005),
    // Breakfast bar
    item(K::FURNITURE_TEA_KETTLE, "Tea kettle", "prop_am_kettle_01a", [-0.17895065, -0.14660166, 0.141602, 0.14686765], 0.28587838).lifted(0.000488),
    item(K::FURNITURE_CAFE_MACHINE, "Cafe machine", "prop_am_coffee_machine_03a", [-0.36736304, -0.17495702, 0.36598104, 0.16748405], 0.7686889898).lifted(0.0035519898),
    item(K::FURNITURE_BLENDER, "Blender", "prop_am_blender_01a", [-0.12823415, -0.16846292, 0.12856472, 0.171387], 0.74217355),
    item(K::FURNITURE_SANDWICH_PRESS, "Sandwich press", "prop_am_grill_sandwich_01a", [-0.210938, -0.2575648, 0.211392, 0.251465], 0.3070905252).lifted(0.0009987652),
    item(K::FURNITURE_CONVECTION_OVEN, "Convection oven", "prop_am_oven_convection_01a", [-0.302246, -0.368652, 0.300293, 0.309082], 0.44000143),
    item(K::FURNITURE_BAR_FRIDGE, "Bar fridge", "prop_am_bar_fridge_01a", [-0.619134, -0.39952803, 0.61899996, 0.0015250333], 0.850116),
    item(K::FURNITURE_KITCHEN_CABINET, "Kitchen cabinet", "prop_am_cabinet_kitchen_01a", [-0.361328, -0.35009894, 0.361328, 0.35009894], 0.906702268).lifted(0.006800268),
    item(K::FURNITURE_SERVING_DOME, "Serving dome", "prop_am_plate_cloche_01a", [-0.152344, -0.152832, 0.152832, 0.152832], 0.1874047373).lifted(0.0017047673),
    // Laundry room
    item(K::FURNITURE_DRYING_RACK, "Drying rack", "prop_am_clothes_horse_01a", [-0.33011803, -0.23635632, 0.32480922, 0.25442633], 1.400469139).lifted(0.009142339),
    item(K::FURNITURE_LAUNDRY_CART, "Laundry cart", "prop_am_laundry_cart_01a", [-0.47921088, -0.6506314, 0.5164649, 0.68569195], 1.054406968).lifted(0.021206968),
    item(K::FURNITURE_LAUNDRY_BASKET, "Laundry basket", "prop_am_washing_basket_01a", [-0.3770495, -0.2663764, 0.37840715, 0.26373994], 0.34375),
    item(K::FURNITURE_PLASTIC_DRAWERS, "Plastic drawers", "prop_am_drawer_plastic_01a", [-0.29747963, -0.21453348, 0.297363, 0.21792738], 1.0573244173).lifted(0.0069935173),
    item(K::FURNITURE_WET_AND_DRY_VAC, "Wet and dry vac", "prop_am_vacuum_industrial_01a", [-0.27251, -0.26464075, 0.272502, 0.3158578], 1.06532851).lifted(0.01645751),
    item(K::FURNITURE_PORTABLE_AC, "Portable AC", "prop_am_aircon_portable_01a", [-0.19355239, -0.1852202, 0.20312147, 0.17799868], 0.845896114).lifted(0.009814074),
    item(K::FURNITURE_DESK_FAN, "Desk fan", "prop_am_fan_desk_02a", [-0.1926014, -0.13298342, 0.19205366, 0.15057632], 0.49514957).lifted(0.000488),
    // Workshop
    item(K::FURNITURE_WOOD_WORKBENCH, "Wood workbench", "prop_am_workbench_wood_01a", [-1.0003284, -0.351562, 1.0038998, 0.354004], 1.4899147),
    item(K::FURNITURE_STEEL_WORKBENCH, "Steel workbench", "prop_am_workbench_metal_01a", [-0.9764421, -0.350098, 0.9596538, 0.350098], 1.06115478).lifted(0.02060958),
    item(K::FURNITURE_TOOL_CABINET, "Tool cabinet", "prop_am_tool_cabinet_01a", [-0.223633, -0.293457, 0.22318308, 0.294434], 1.062996377697).lifted(0.000006377697),
    item(K::FURNITURE_TOOL_CHEST, "Tool chest", "prop_am_tool_topchest_01a", [-0.5127705, -0.78773725, 0.51274043, 0.33942738], 1.396266523).lifted(0.016722023),
    item(K::FURNITURE_TOOL_CART, "Tool cart", "prop_am_tool_trolley_01a", [-0.711914, -0.489746, 0.657534, 0.], 1.103671981).lifted(0.020171981),
    item(K::FURNITURE_BENCH_GRINDER, "Bench grinder", "prop_am_tool_bench_grinder_01a", [-0.20919956, -0.153809, 0.20919828, 0.12741907], 0.3267182447).lifted(0.0061820447),
    item(K::FURNITURE_DRILL_PRESS, "Drill press", "prop_am_tool_drillpress_01a", [-0.18919909, -0.3408655, 0.20877925, 0.41635576], 1.7020441).lifted(0.000488),
    item(K::FURNITURE_TOOLBOX, "Toolbox", "prop_am_toolbox_01a", [-0.26520863, -0.1159769, 0.26478663, 0.087402], 0.20616063),
    // Club room 2
    item(K::FURNITURE_LOUNGE_JUKEBOX, "Lounge jukebox", "prop_am_jukebox_03a", [-0.4208814, -0.17836073, 0.36957824, 0.], 0.96699025).lifted(-0.75878775),
    // Statement lights 2
    item(K::FURNITURE_ARC_LAMP, "Arc lamp", "prop_am_light_floor_arc_01a", [-0.3636835, -2.2605915, 0.3639255, 0.28318462], 2.83123270674).lifted(0.00012100674),
    // Pet corner 2
    item(K::FURNITURE_DOG_BOWL, "Dog bowl", "prop_am_dog_bowl_01a", [-0.17569304, -0.17572804, 0.17578903, 0.17575403], 0.091309).lifted(0.043457),
    item(K::FURNITURE_CHEW_TOY, "Chew toy", "prop_am_dog_toy_04a", [-0.1672869, -0.023382688, 0.16069724, 0.020854687], 0.052419182).lifted(0.026067337),
    item(K::FURNITURE_CAT_TOY, "Cat toy", "prop_am_cat_toy_01a", [-0.022461, -0.022461, 0.022461, 0.022461], 0.045898).lifted(0.022949),
    // Laundry room 2
    item(K::FURNITURE_WICKER_BASKET, "Wicker basket", "prop_am_basket_wicker_02a", [-0.28206775, -0.28144172, 0.28112373, 0.2817497], 0.90004717).lifted(0.18026227),
    // Courtyard
    item(K::FURNITURE_FIRE_PIT, "Fire pit", "prop_am_firepit_01a", [-0.450947, -0.46476907, 0.45369238, 0.450175], 0.6320374608).lifted(0.0048348308),
    item(K::FURNITURE_PATIO_GRILL, "Patio grill", "prop_am_bbq_04a", [-0.42469266, -0.3437475, 0.42128423, 0.34676054], 0.503420644).lifted(0.016796224),
    item(K::FURNITURE_OUTDOOR_SINK, "Outdoor sink", "prop_am_bbq_sink_01a", [-1.2496672, -0.45161992, 1.2464142, 0.28776225], 1.4368386),
    item(K::FURNITURE_BEACH_UMBRELLA, "Beach umbrella", "prop_am_parasol_beach_01a", [-1.36084, -1.362038, 1.3605008, 1.3584241], 2.858883).lifted(0.300293),
    item(K::FURNITURE_BIRDBATH, "Birdbath", "prop_am_birdbath_01a", [-0.32152474, -0.3215158, 0.32152474, 0.3215338], 0.69844754138).lifted(0.00009854138),
    item(K::FURNITURE_GARDEN_GNOME, "Garden gnome", "prop_am_gnome_01a", [-0.368164, -0.166016, 0.128418, 0.15979902], 0.530498),
    item(K::FURNITURE_WHEELBARROW, "Wheelbarrow", "prop_am_wheelbarrow_01a", [-0.8097625, -0.3671418, 0.8341923, 0.3526302], 0.6535921076).lifted(0.0015285076),
    item(K::FURNITURE_MISTING_FAN, "Misting fan", "prop_am_fan_misting_01a", [-0.3568601, -0.42805153, 0.35679418, 0.285156], 1.997543972).lifted(0.024607472),
    // Dining room
    item(K::FURNITURE_COVE_DINING_TABLE, "Cove dining table", "prop_am_table_dining_08a", [-1.5, -0.5, 1.5, 0.5], 0.75),
    item(K::FURNITURE_COVE_CHAIR, "Cove chair", "prop_am_chair_wood_08a", [-0.418945, -0.648925, 0.4292608, 0.45451498], 1.029112342).lifted(0.024385542),
    item(K::FURNITURE_PALMS_DINING_TABLE, "Palms dining table", "prop_am_table_dining_20a", [-0.427246, -0.427246, 0.427246, 0.427246], 0.750025091412).lifted(0.000024851412),
    item(K::FURNITURE_CARVED_CHAIR, "Carved chair", "prop_am_chair_ornate_01a", [-0.37544867, -0.34496278, 0.38014808, 0.3769657], 1.183819517).lifted(0.019819617),
    item(K::FURNITURE_MODERN_TABLE, "Modern table", "prop_am_table_modern_03a", [-1.2251, -0.50528497, 1.2285346, 0.5019641], 0.754232206).lifted(0.004232146),
    item(K::FURNITURE_MODERN_CHAIR, "Modern chair", "prop_am_chair_modern_14a", [-0.391541, -0.4036544, 0.391682, 0.3874806], 0.7529408471).lifted(0.0009924471),
    item(K::FURNITURE_COUNTER_STOOL, "Counter stool", "prop_am_chair_stool_02a", [-0.27607965, -0.27607965, 0.27607965, 0.27607965], 0.75555959).lifted(0.00427559),
    item(K::FURNITURE_FOLDING_TABLE, "Folding table", "prop_am_table_plastic_folding_01a", [-0.34668, -0.278482, 0.35468617, 0.277518], 0.75784786).lifted(0.00757886),
    // Guest room
    item(K::FURNITURE_ORNATE_DOUBLE_BED, "Ornate double bed", "prop_am_bed_double_ornate_01a", [-0.92041, -2.66992, 0.8724761, 0.005428441], 1.150458068504).lifted(0.000068068504),
    item(K::FURNITURE_GUEST_TWIN_BED, "Guest twin bed", "prop_am_bed_twin_03a", [-0.54800355, -2.1782758, 0.54800355, 0.0000039190054], 0.92041),
    item(K::FURNITURE_GUEST_QUEEN_BED, "Guest queen bed", "prop_am_bed_queen_04a", [-0.873047, -2.3277879, 0.873047, 0.0000033415854], 0.92041),
    item(K::FURNITURE_BEDSIDE_TABLE, "Bedside table", "prop_am_table_side_12a", [-0.0049038623, -0.4125135, 0.41030177, 0.004903868], 0.8716787),
    item(K::FURNITURE_GUEST_DRESSER, "Guest dresser", "prop_am_drawers_unit_03a", [-0.360352, -0.54243726, 0.360352, 0.], 1.4996917),
    item(K::FURNITURE_DRESSING_TABLE, "Dressing table", "prop_am_table_makeup_01a", [-0.4629223, -0.30733043, 0.4629224, 0.31550336], 1.4473658193).lifted(0.0009921193),
    item(K::FURNITURE_VANITY_STOOL, "Vanity stool", "prop_am_table_makeup_stool_01a", [-0.31483135, -0.31404236, 0.31413135, 0.31492034], 0.456543).lifted(0.000488),
    item(K::FURNITURE_CLOCK_RADIO, "Clock radio", "prop_am_radio_alarm_01a", [-0.085449, -0.06900917, 0.085449, 0.06899117], 0.070313),
    // Home office
    item(K::FURNITURE_NOTEBOOK_COMPUTER, "Notebook computer", "prop_am_laptop_01a", [-0.1997244, -0.22675401, 0.1997244, 0.09617401], 0.253077579939).lifted(-0.000008000061),
    item(K::FURNITURE_COMPUTER_TOWER, "Computer tower", "prop_am_pc_tower_02a", [-0.113281, -0.25183833, 0.12609562, 0.25779033], 0.53226926903).lifted(0.00068309903),
    item(K::FURNITURE_LCD_MONITOR, "LCD monitor", "prop_am_monitor_lcd_01a", [-0.272566, -0.08751626, 0.27258, 0.0719803], 0.414328).lifted(0.000757),
    item(K::FURNITURE_PRINTER, "Printer", "prop_am_printer_01a", [-0.24810731, -0.229981, 0.24810731, 0.233887], 0.415568064703484).lifted(0.000000044703484),
    item(K::FURNITURE_VINTAGE_TELEPHONE, "Vintage telephone", "prop_am_phone_vintage_01a", [-0.14525518, -0.13199928, 0.14510643, 0.12278351], 0.150054391).lifted(0.000745391),
    item(K::FURNITURE_GLOBE, "Globe", "prop_am_globe_01a", [-0.2316199, -0.15737987, 0.19074754, 0.15737987], 0.4878079),
    item(K::FURNITURE_NAUTICAL_BOOKS, "Nautical books", "prop_am_books_nautical_01a", [-0.206543, -0.139648, 0.206543, 0.13665032], 0.026273001),
    item(K::FURNITURE_ART_BOOKS, "Art books", "prop_am_books_artisan_01a", [-0.13303147, -0.15841973, 0.13480146, 0.17264172], 0.08300830361116).lifted(0.00000030361116),
    // Living room
    item(K::FURNITURE_CORNER_SOFA, "Corner sofa", "prop_am_sofa_corner_02a", [-1.2698135, -0.9173879, 1.3106157, 0.89833015], 0.9016539447).lifted(0.0020421147),
    item(K::FURNITURE_DOCKSIDE_LOVESEAT, "Dockside loveseat", "prop_am_sofa_07a_2s", [-0.8291436, -0.428809, 0.82817465, 0.40471873], 0.8662044),
    item(K::FURNITURE_GALLERY_CHAIR, "Gallery chair", "prop_am_chair_modern_23a", [-0.311354, -0.36513263, 0.31151402, 0.33514446], 0.977916131).lifted(0.005043231),
    item(K::FURNITURE_PORCH_CHAIR, "Porch chair", "prop_am_chair_wicker_07a", [-0.3356195, -0.3111517, 0.35135692, 0.373047], 0.8701408),
    item(K::FURNITURE_BAY_COFFEE_TABLE, "Bay coffee table", "prop_am_table_coffee_12a", [-0.71096057, -0.7127037, 0.7128881, 0.7120852], 0.4511152957).lifted(0.0009202957),
    item(K::FURNITURE_LOFT_COFFEE_TABLE, "Loft coffee table", "prop_am_table_coffee_31a", [-0.4985577, -0.36386558, 0.50200224, 0.3590825], 0.5202777063).lifted(0.0009790063),
    item(K::FURNITURE_ACCENT_TABLE, "Accent table", "prop_am_table_side_small_04a", [-0.3522374, -0.3634691, 0.353027, 0.36377], 0.450195),
    // Gallery
    item(K::FURNITURE_GRANDFATHER_CLOCK, "Grandfather clock", "prop_am_clock_grandfather_01a", [-0.30666614, -0.26416, 0.30666614, 0.16102451], 2.2768663279).lifted(0.0004963279),
    item(K::FURNITURE_ART_SCULPTURE, "Art sculpture", "prop_am_art_sculpture_01a", [-0.38039887, -0.18999809, 0.2603489, 0.18999809], 1.8988793),
    item(K::FURNITURE_GALLERY_VASE, "Gallery vase", "prop_am_art_vase_01a", [-0.23605618, -0.23862466, 0.24360618, 0.24106267], 0.775965643635).lifted(0.000012643635),
    item(K::FURNITURE_ROMAN_URN, "Roman urn", "prop_am_pot_roman_01a", [-0.2926099, -0.2902367, 0.28835487, 0.28750622], 0.4820520427).lifted(0.0009546727),
    item(K::FURNITURE_BUD_VASE, "Bud vase", "prop_am_vase_06a", [-0.26740676, -0.26740673, 0.26740676, 0.26740673], 1.01211154667).lifted(0.00036534667),
    item(K::FURNITURE_CANDLE_LANTERN, "Candle lantern", "prop_am_lamp_candle_01a", [-0.192383, -0.192383, 0.192383, 0.192383], 0.79719203).lifted(0.001953),
    item(K::FURNITURE_BIRD_STATUE, "Bird statue", "prop_am_statue_bird_01a", [-0.9771911, -0.13976872, 0.7748083, 0.14598578], 1.60537734483).lifted(0.00090384483),
    item(K::FURNITURE_PRINT_RACK, "Print rack", "prop_am_art_browser_01a", [-0.34838277, -0.51391834, 0.3353003, 0.47318774], 0.78168709184).lifted(0.00048819184),
    // Pet corner 3
    item(K::FURNITURE_DOGHOUSE, "Doghouse", "prop_am_doghouse_01a", [-0.50452816, -0.4520967, 0.47598323, 0.4532367], 0.9111539125574).lifted(0.0000071525574),
    // Lawn art
    item(K::FURNITURE_LAWN_WINDMILL, "Garden windmill", "prop_am_garden_ornament_windmill_01a", [-0.18369657, -0.07100104, 0.18369856, 0.08129], 1.0099245),
    item(K::FURNITURE_LAWN_MUSHROOM, "Mushroom ornament", "prop_am_garden_ornament_mushroom_01a", [-0.25323159, -0.30007857, 0.30420756, 0.25736058], 0.69366006308).lifted(0.00041036308),
    item(K::FURNITURE_LAWN_SEAHORSE, "Seahorse ornament", "prop_am_garden_ornament_seahorse_01a", [-0.158, -0.1665255, 0.158, 0.17968377], 0.8272732),
    // Bathroom
    item(K::FURNITURE_SOAKING_TUB, "Soaking tub", "mint_bath_low_01a", [-0.072840095, -0.97596973, 1.804809, 0.035844862], 2.7228346044).lifted(0.0010004044),
    item(K::FURNITURE_VANITY_SINK, "Vanity sink", "mint_sink_unit_05a", [-0.3306183, -0.48245698, 0.3423106, -0.00021100044], 1.04190729802322).lifted(0.00000029802322),
    item(K::FURNITURE_TOILET, "Toilet", "mint_toilet_01a", [-0.19611338, -0.642578, 0.19844726, 0.016491681], 0.8862390695).lifted(0.0140812695),
    item(K::FURNITURE_BAMBOO_MAT, "Bamboo mat", "prop_am_mat_bamboo_01a", [-0.073048, -0.49275574, 0.073952, 0.49276975], 0.149414).lifted(0.074707),
    item(K::FURNITURE_BATHROOM_SCALE, "Bathroom scale", "prop_am_scales_bathroom_01a", [-0.141, -0.141, 0.141, 0.141], 0.023017999),
    // Home bar
    item(K::FURNITURE_GLOBE_BAR, "Globe bar", "prop_am_drinks_globe_01a", [-0.4411994, -0.44119138, 0.4411994, 0.44120735], 0.98119897),
    item(K::FURNITURE_BAR_CART, "Bar cart", "prop_am_drinks_trolley_01a", [-0.44043, -0.25625774, 0.42725116, 0.26114774], 1.151131274).lifted(0.021709174),
    item(K::FURNITURE_WINE_RACK, "Wine rack", "prop_am_wine_displayrack_01a", [-0.36198175, -0.43181276, 0.36288753, 0.0065017752], 1.387349806).lifted(0.005862206),
    item(K::FURNITURE_PARTY_KEG, "Party keg", "prop_am_keg_01a", [-0.2344342, -0.23369521, 0.23384221, 0.2345812], 0.64084303),
    // Creative space
    item(K::FURNITURE_ART_EASEL, "Painting easel", "prop_am_painting_easel_01a", [-0.904297, -0.39798182, 0.927246, 0.4597038], 2.5046825381).lifted(0.0012625381),
    item(K::FURNITURE_SOFTBOX, "Studio softbox", "prop_am_light_studio_softbox_01a", [-0.4902953, -0.6100023, 0.48192275, 0.48915502], 2.807671286).lifted(0.012638986),
    item(K::FURNITURE_MUSIC_STAND, "Music stand", "prop_am_music_stand_01a", [-0.14511473, -0.24982148, 0.2695207, 0.2504555], 1.3702567595).lifted(0.0018363595),
    item(K::FURNITURE_GARMENT_RACK, "Garment rack", "prop_am_rack_clothes_01a", [-0.7580259, -0.38228402, 0.75605005, 0.403716], 1.4331995),
    item(K::FURNITURE_GUITAR_STAND, "Guitar stand", "prop_am_guitar_stand_01a", [-0.26021564, -0.19662525, 0.26009566, 0.28587475], 1.27427515184).lifted(0.00003515184),
    item(K::FURNITURE_STUDIO_CART, "Studio gear cart", "prop_am_studio_equipmentcart_01a", [-0.79066527, -0.36533362, 0.79067904, 0.45411777], 1.9196802044).lifted(0.0016057044),
    // Gym decor
    item(K::FURNITURE_EXERCISE_BIKE, "Exercise bike", "prop_am_exercise_bike_01a", [-0.28522918, -0.505859, 0.276323, 0.6283265], 1.084841),
    item(K::FURNITURE_POWER_RACK, "Power rack", "prop_am_gym_rack_power_01a", [-0.852051, -1.16162, 0.852539, 1.16211], 2.300038780835).lifted(0.000020980835),
    item(K::FURNITURE_TRAINING_TIRE, "Training tire", "prop_am_gym_tyre_01a", [-0.7393848, -0.7457596, 0.7393911, 0.74576855], 0.5852308696).lifted(0.0012468696),
    item(K::FURNITURE_YOGA_MAT, "Yoga mat", "prop_am_yogamat_01a", [-0.089110926, -0.3047466, 0.10195872, 0.3047466], 0.173299812).lifted(0.023376912),
    item(K::FURNITURE_GYM_LOCKER, "Gym locker", "prop_am_locker_changing_01a", [-0.350098, -0.533691, 0.350098, 0.00090900064], 1.9502),
    // Den seating
    item(K::FURNITURE_FOAM_CHAIR, "Foam chair", "prop_am_sofa_foam_01a_1s", [-0.41999012, -0.49563256, 0.42000294, 0.455078], 0.754307297).lifted(0.004750937),
    item(K::FURNITURE_RATTAN_CORNER_SEAT, "Rattan corner seat", "prop_am_sofa_ratan_corner_01a", [-0.381836, -0.382324, 0.40790778, 0.3991197], 0.774055638184226).lifted(0.000000038184226),
    item(K::FURNITURE_RETRO_CHAIR, "Retro chair", "prop_am_chair_dated_02a", [-0.31243736, -0.6367616, 0.3124382, 0.0018537045], 0.8780132885).lifted(0.0001411885),
    item(K::FURNITURE_BARBER_CHAIR, "Barber chair", "prop_am_chair_barber_01a", [-0.45724162, -0.625, 0.45756963, 0.5501103], 1.3614743),
    item(K::FURNITURE_MARINA_LOVESEAT, "Marina loveseat", "prop_am_sofa_34a_2s", [-0.852051, -0.81995136, 0.8524579, 0.0022232607], 0.89457965),
    item(K::FURNITURE_PARLOR_BENCH, "Parlor bench", "prop_am_bench_int_08a", [-0.962402, -0.268555, 0.962402, 0.270508], 0.460938),
    // Tidy up
    item(K::FURNITURE_WIRE_SHELVING, "Wire shelving", "prop_am_shelf_metal_wire_01a", [-0.89327604, -0.299226, 0.89327604, 0.29762998], 2.244871747487).lifted(0.000013947487),
    item(K::FURNITURE_LINEN_SHELVES, "Linen shelves", "prop_am_shelf_clothes_01a", [-0.7270637, -0.35750678, 0.7269203, 0.35806566], 2.256045000603).lifted(0.000018000603),
    item(K::FURNITURE_UTILITY_CUPBOARD, "Utility cupboard", "prop_am_storage_cabinet_01a", [-0.66999346, -0.402529, 0.66999346, 0.397471], 1.1059999814).lifted(0.0008289814),
    item(K::FURNITURE_ROLLING_SHELVES, "Rolling shelves", "prop_am_shelf_trolley_01a", [-0.6275542, -0.2556729, 0.6255672, 0.25718477], 1.037455249).lifted(0.017435249),
    item(K::FURNITURE_MAGAZINE_RACK, "Magazine rack", "prop_am_shelf_magazine_01a", [-0.6501823, -0.57373, 0.6404172, 0.00071436167], 1.99084487156).lifted(0.00005677156),
    item(K::FURNITURE_STORAGE_TOTE, "Storage tote", "prop_am_storage_tub_01a", [-0.378906, -0.232422, 0.378906, 0.232422], 0.3127334815).lifted(0.0010347515),
    // Poolside
    item(K::FURNITURE_PATIO_HEATER, "Patio heater", "prop_am_patio_heater_01a", [-0.49348295, -0.49238062, 0.49132097, 0.49239862], 2.2598425807).lifted(0.0054525807),
    item(K::FURNITURE_POOL_DAYBED, "Pool daybed", "prop_am_lounger_bed_01a", [-0.7501711, -1.082756, 0.750194, 1.0545115], 0.6672151),
    item(K::FURNITURE_ICE_CHEST, "Ice chest", "prop_am_coolbox_03a", [-0.21875, -0.144965, 0.21875, 0.14613457], 0.43620703),
    item(K::FURNITURE_GARDEN_LIGHT, "Garden light", "prop_am_garden_light_01a", [-0.08223879, -0.082006, 0.08223879, 0.081994005], 0.39330005).lifted(0.073242),
    item(K::FURNITURE_POTTING_SHELVES, "Potting shelves", "prop_am_garden_shelves_01a", [-0.354004, -0.25898397, 0.356445, 0.245386], 0.7573414604).lifted(0.0009934604),
    item(K::FURNITURE_SPRINKLER, "Sprinkler", "prop_am_garden_sprinkler_01a", [-0.08657609, -0.16657087, 0.09848696, 0.09426032], 0.115375595).lifted(0.014648),
    // Houseplants
    item(K::FURNITURE_POTTED_YUCCA, "Potted yucca", "veg_pot_yucca_int_02", [-0.712857, -0.46875, 0.667261, 0.560547], 2.23682),
    item(K::FURNITURE_ZZ_PLANT, "ZZ plant", "veg_pot_zamioculous_int_01", [-0.3925066, -0.4507588, 0.4660457, 0.537598], 1.811611878).lifted(0.018981278),
    item(K::FURNITURE_MAJESTY_PALM, "Majesty palm", "veg_pot_majesty_palm_int_02", [-0.8371842, -0.81318855, 0.86986804, 0.90646434], 2.387478362875).lifted(0.000077962875),
    item(K::FURNITURE_MONEY_TREE, "Money tree", "veg_pot_moneytree_lrg_01", [-0.6466781, -0.66614544, 0.7353492, 0.6503894], 2.0687602),
    item(K::FURNITURE_MONSTERA, "Monstera", "veg_pot_monstera_lrg_01", [-0.45918316, -0.48584, 0.535645, 0.48809347], 2.1547090404).lifted(0.0010673404),
    // Rugs and mats
    item(K::FURNITURE_HALL_RUNNER, "Hall runner", "mint_rug_runner_01a", [-1.7742249, -0.498047, 1.7743012, 0.498047], 0.00938847641858).lifted(0.00000023841858),
    item(K::FURNITURE_ARTISAN_RUG, "Artisan rug", "mint_rug_artisan_01a", [-1.49999, -2.00001, 1.49999, 2.00001], 0.009666854),
    item(K::FURNITURE_FLAMINGO_MAT, "Flamingo mat", "mint_mat_flamingo_01a", [-0.405273, -0.251465, 0.405273, 0.250977], 0.018066),
    item(K::FURNITURE_PEACOCK_MAT, "Peacock mat", "mint_mat_peacock_01a", [-0.69047, -0.468137, 0.690488, 0.468125], 0.01483),
    // Hotel suite
    item(K::FURNITURE_HOTEL_DOUBLE_BED, "Hotel double bed", "prop_am_bed_double_nb15b_hotel_01a", [-0.927246, -2.48291, 0.912598, 0.], 0.898438),
    item(K::FURNITURE_SUITE_WARDROBE, "Suite wardrobe", "prop_am_furnset02_wardrobe_01a", [-0.8410717, -1.4064227, 0.78773385, 0.00855881], 2.299999994415).lifted(0.000030994415),
    item(K::FURNITURE_MARBLE_SIDE_TABLE, "Marble side table", "mint_table_side_marble_01a", [-0.25124338, -0.2518494, 0.25125113, 0.25064516], 0.60765898).lifted(0.00461483),
    item(K::FURNITURE_HOTEL_CABINET, "Hotel cabinet", "mint_hotel_cabinet_01a", [-1.00146, -0.351074, 1.00098, 0.350586], 0.908203).lifted(0.000488),
    item(K::FURNITURE_READING_LAMP, "Reading lamp", "prop_am_light_floor_task_01a", [-0.1366006, -0.49889725, 0.1349666, 0.17150912], 1.5084335),
    item(K::FURNITURE_SUITE_ARMCHAIR, "Suite armchair", "prop_am_chair_arm_15a", [-0.41531003, -0.36824626, 0.4339405, 0.44724524], 1.026267748).lifted(0.006224148),
    // Garden dining
    item(K::FURNITURE_TERRACE_CHAIR, "Terrace chair", "prop_am_chair_metalpatio_02a", [-0.30262434, -0.30262434, 0.30262434, 0.30262434], 0.8957276301).lifted(0.0009920001),
    item(K::FURNITURE_TREE_STUMP_TABLE, "Tree stump table", "mint_table_side_stump_01a", [-0.904297, -0.74630666, 0.92372733, 0.74623466], 0.54296614).lifted(0.03965944),
    item(K::FURNITURE_BEACH_BARBECUE, "Beach barbecue", "prop_am_beach_bbq_01a", [-0.296997, -0.187012, 0.296997, 0.187012], 0.1363220683).lifted(0.0010160683),
    // Sculpture garden
    item(K::FURNITURE_LION_STATUE, "Lion statue", "prop_am_statue_lion_01a", [-0.38277173, -0.712891, 0.37, 0.69466066], 1.37277502).lifted(0.03968802),
    item(K::FURNITURE_MERMAID_STATUE, "Mermaid statue", "prop_am_statue_mermaid_02a", [-0.333984, -0.24682572, 0.22325973, 0.24680972], 0.8604741979213).lifted(0.0000021979213),
    item(K::FURNITURE_GARDEN_SPHERE, "Garden sphere", "prop_am_garden_ornament_ball_02a", [-0.33888584, -0.3348458, 0.33048183, 0.3345218], 0.5710501),
    // Reading nook
    item(K::FURNITURE_BALL_CHAIR, "Ball chair", "mint_lounge_ball_chair_01a_1s", [-0.55308735, -0.5205492, 0.55932343, 0.5464405], 0.749042626).lifted(0.030106366),
    item(K::FURNITURE_WIRE_TABLE, "Wire table", "mint_table_wire_01a", [-0.9091067, -0.3755822, 0.9109307, 0.39364418], 1.26005773).lifted(0.06458783),
    item(K::FURNITURE_CLUB_FLOOR_LAMP, "Club floor lamp", "prop_am_light_floor_club_shade_01a", [-0.27967668, -0.27967644, 0.2796852, 0.27968496], 1.7129858),
    item(K::FURNITURE_ARTISAN_CABINET, "Artisan cabinet", "mint_artisan_cabinet_01a", [-0.7215052, -0.7572946, 0.7215212, 0.026860416], 1.887463124).lifted(0.027944624),
    item(K::FURNITURE_LECTERN, "Lectern", "prop_am_lectern_01a", [-0.3464995, -0.32525674, 0.3464995, 0.30199072], 1.1710799),
    // Dressing room
    item(K::FURNITURE_PRIVACY_SCREEN, "Privacy screen", "prop_am_screen_privacy_01a", [-1.2233788, -0.23704672, 1.20487, 0.26241168], 2.025253895).lifted(0.008883895),
    item(K::FURNITURE_DRESS_MANNEQUIN, "Dress mannequin", "prop_am_mannequin_01a", [-0.3118858, -0.3121258, 0.31177178, 0.31153178], 1.57861032410026).lifted(0.00000032410026),
    item(K::FURNITURE_VANITY_FLOOR_LAMP, "Vanity floor lamp", "prop_am_light_floor_vanity_01a", [-0.23813963, -0.14293349, 0.23609668, 0.26264927], 1.874324465).lifted(0.019477665),
    item(K::FURNITURE_ROLLER_CART, "Roller cart", "prop_am_trolley_hairroller_01a", [-0.25091702, -0.20010175, 0.2555866, 0.18959777], 0.7833618627).lifted(0.0076648127),
    item(K::FURNITURE_MASSAGE_TABLE, "Massage table", "prop_am_table_massage_01a", [-0.449281, -1.1365545, 0.44128734, 1.1569339], 0.918062033).lifted(0.012755573),
    // Home diner
    item(K::FURNITURE_DINER_TABLE, "Diner table", "mint_table_diner_01a", [-0.35070905, -0.649902, 0.35117903, 0.649902], 0.751953),
    item(K::FURNITURE_HOST_STAND, "Host stand", "prop_am_maitre_stand_01a", [-0.36924985, -0.35222372, 0.36924985, 0.31562772], 1.285985),
    item(K::FURNITURE_ICE_CREAM_FREEZER, "Ice cream freezer", "mint_fridge_icecream_01a", [-0.65241504, -0.6386002, 0.055309057, 0.040946186], 1.300831334).lifted(0.049993634),
    item(K::FURNITURE_SNACK_DISPENSER, "Snack dispenser", "prop_am_vending_snacks_01a", [-0.570313, -0.464844, 0.569336, 0.445313], 1.96289),
    item(K::FURNITURE_TRAY_STAND, "Tray stand", "prop_am_waiter_tray_stand_01a", [-0.12308641, -0.28329718, 0.12276314, 0.28329718], 1.0014871261).lifted(0.0009971261),
    // Pantry
    item(K::FURNITURE_DISHWASHER, "Dishwasher", "prop_am_dishwasher_01a", [-0.375, -0.72043204, 0.375, 0.029567987], 0.8511214).lifted(0.000488),
    item(K::FURNITURE_PANTRY_CUPBOARD, "Pantry cupboard", "prop_am_cupboard_01a", [-0.503906, -0.138672, 0.503906, 0.124023], 1.20117),
    item(K::FURNITURE_PRODUCE_RACK, "Produce rack", "prop_am_shelf_fruit_02a", [-0.844579, -0.807621, 0.853451, 0.092812985], 1.988870013969839).lifted(0.000000013969839),
    item(K::FURNITURE_STORAGE_TABLE, "Storage table", "prop_am_table_storage_01a", [-1.2385123, -0.32666, 1.2385123, 0.32666], 0.750015664846).lifted(0.000015664846),
    item(K::FURNITURE_VINTAGE_CRATE, "Vintage crate", "prop_am_crate_wood_vintage_01a", [-0.376465, -0.177664, 0.3652183, 0.182482], 0.3328676).lifted(0.002659),
    // Mudroom
    item(K::FURNITURE_UTILITY_SINK, "Utility sink", "mint_sink_utility_01a", [-0.2986038, -0.59316504, 0.29861635, 0.042767376], 1.0440023),
    item(K::FURNITURE_SHOE_STOOL, "Shoe stool", "prop_am_stool_shoe_01a", [-0.2133485, -0.4006666, 0.21501826, 0.388184], 0.4779946197).lifted(0.0009845197),
    item(K::FURNITURE_CLEANING_CART, "Cleaning cart", "prop_am_cleaning_trolley_01a", [-0.34375, -0.84577525, 0.36267918, 0.7189883], 1.644736705).lifted(0.007876605),
    item(K::FURNITURE_SUITCASE, "Suitcase", "prop_am_luggage_06a", [-0.388672, -0.17041, 0.388672, 0.166504], 0.3740460633).lifted(0.0009990633),
    item(K::FURNITURE_ENTRY_MAT, "Entry mat", "mint_mat_door_res_01a", [-0.330078, -0.19249599, 0.331471, 0.19249998], 0.017748044351742).lifted(0.000000022351742),
    // Winter garden
    item(K::FURNITURE_PEACE_LILY, "Peace lily", "veg_pot_peacelily_int_01", [-0.254883, -0.194336, 0.265137, 0.234375], 0.5649837505).lifted(0.0000427505),
    item(K::FURNITURE_CROTON, "Croton", "veg_pot_croton_int_01", [-0.426758, -0.385254, 0.369629, 0.495117], 1.2990169709).lifted(0.0006769709),
    item(K::FURNITURE_FLOOR_FERN, "Floor fern", "veg_pot_fern_med_02", [-0.59494114, -0.68097067, 0.5324391, 0.57308024], 1.274085),
    item(K::FURNITURE_DRACAENA, "Dracaena", "veg_pot_dracaena_med_01", [-0.36377, -0.4990131, 0.280273, 0.29555425], 1.073376),
    item(K::FURNITURE_ELEPHANT_EAR, "Elephant ear", "veg_pot_ear_med_01", [-0.48992234, -0.30204862, 0.566406, 0.277832], 0.482422),
    item(K::FURNITURE_VARIEGATED_FICUS, "Variegated ficus", "veg_pot_ficus_vari_med_01", [-0.511719, -0.355957, 0.560547, 0.378418], 0.780274).lifted(0.004883),
    // Artist loft
    item(K::FURNITURE_PAINT_TABLE, "Paint table", "prop_am_table_paints_01a", [-0.41204262, -0.99153405, 0.41938856, 0.99153405], 1.3734708116).lifted(0.0050533116),
    item(K::FURNITURE_ARTIST_CART, "Artist cart", "prop_am_trolley_painting_01a", [-0.78206533, -0.457031, 0.76892143, 0.45376903], 1.12514232).lifted(0.02407232),
    item(K::FURNITURE_STUDIO_STOOL, "Studio stool", "prop_am_chair_stool_26a", [-0.21617965, -0.24865007, 0.22193645, 0.22968331], 1.00390876594).lifted(0.00066396594),
    item(K::FURNITURE_STUDIO_TUBE_LIGHT, "Studio tube light", "mint_light_floor_mod_tube_01a", [-0.4204259, -0.25640807, 0.42184156, 0.4816041], 2.4892666593).lifted(0.0055006593),
    // Jazz lounge
    item(K::FURNITURE_JAZZ_LOVESEAT, "Jazz loveseat", "prop_am_sofa_21a_2s", [-0.8000007, -0.517578, 0.803223, 0.500977], 0.8745835),
    item(K::FURNITURE_RECORD_CRATE, "Record crate", "prop_am_crate_plastic_vinyl_01a", [-0.201566, -0.2871698, 0.206699, 0.29706103], 0.3254479),
    item(K::FURNITURE_SAX_STAND, "Saxophone stand", "prop_am_saxophone_stand_01a", [-0.25498134, -0.15883085, 0.25328478, 0.2829139], 0.3593498680354).lifted(0.0000018980354),
    item(K::FURNITURE_ENCORE_TABLE, "Encore table", "prop_am_table_hipster_01a", [-0.686223, -0.6875208, 0.688687, 0.68738884], 0.75269648245).lifted(0.00019642245),
    item(K::FURNITURE_LOUNGE_SIDEBOARD, "Lounge sideboard", "mint_sideboard_wood_01a", [-0.90542626, -0.25800467, 0.90487885, 0.25684646], 0.979349946).lifted(0.079349846),
    item(K::FURNITURE_BOX_FLOOR_LAMP, "Box floor lamp", "prop_am_light_floor_club_box_01a", [-0.23188786, -0.23158509, 0.23179129, 0.23262163], 1.7618747004).lifted(-0.0002229996),
    // Collector suite
    item(K::FURNITURE_MUSEUM_BENCH, "Museum bench", "prop_am_bench_int_11a", [-1.263835, -0.262833, 1.039032, 0.26716697], 0.49783),
    item(K::FURNITURE_DISPLAY_STAND, "Display stand", "mint_display_stand_01a", [-0.24679312, -0.34691235, 0.24622312, 0.348145], 0.396484),
    item(K::FURNITURE_HEIRLOOM_CABINET, "Heirloom cabinet", "mint_oldcabinet_wood_01a", [-0.607422, -0.212891, 0.607422, 0.3076767], 2.254887).lifted(0.000977),
    // Back office
    item(K::FURNITURE_SORTING_DESK, "Mail sorting desk", "mint_desk_mail_sorting_01a", [-0.9458051, -0.462891, 0.9352877, 0.47441882], 2.377447).lifted(0.000977),
    item(K::FURNITURE_VISITOR_CHAIR, "Visitor chair", "prop_am_chair_waiting_02a", [-0.2578919, -0.2892539, 0.26054034, 0.36948526], 0.9929759).lifted(0.001465),
    item(K::FURNITURE_OFFICE_COPIER, "Office copier", "prop_am_copier_01a", [-0.74513614, -0.9290474, 0.799018, 0.00857269], 1.33646),
    item(K::FURNITURE_SHREDDER, "Paper shredder", "prop_am_shredder_01a", [-0.22756128, -0.187299, 0.2168547, 0.19332534], 0.815337869).lifted(0.008378299),
    item(K::FURNITURE_ARCHIVE_BOX, "Archive box", "prop_am_box_filing_01a", [-0.13995, -0.183105, 0.14005, 0.18496801], 0.2794035),
    // Boathouse
    item(K::FURNITURE_SURF_BENCH, "Surf shop bench", "prop_am_bench_shop_surf_01a", [-1.1093695, -0.31150317, 1.1092391, 0.2053437], 1.1114434561).lifted(0.0010227561),
    item(K::FURNITURE_ROD_DISPLAY, "Fishing rod rack", "prop_am_fish_rod_display_01a", [-0.1776158, -0.71236175, 0.23112428, 0.7123628], 1.344674247).lifted(0.024284147),
    item(K::FURNITURE_TACKLE_BOX, "Tackle box", "prop_am_fishing_tacklebox_01a", [-0.242676, -0.128906, 0.242676, 0.128418], 0.21895443983).lifted(0.00071199983),
    item(K::FURNITURE_NET_CRATE, "Fishing net crate", "prop_am_fishingnet_crate_01a", [-0.700195, -0.7188279, 0.724609, 0.725098], 1.094657875323).lifted(0.000000375323),
    item(K::FURNITURE_DECK_BOX, "Dock storage box", "prop_am_marina_storebox_01a", [-0.837891, -0.3541782, 0.837891, 0.341309], 0.650206),
    item(K::FURNITURE_BEACH_TOTE, "Beach tote", "prop_am_beach_bag_02a", [-0.299316, -0.253906, 0.282227, 0.530273], 0.151817524).lifted(0.022519764),
    // Motor lounge
    item(K::FURNITURE_CUSTOMS_TABLE, "Custom shop table", "prop_am_table_coffee_modshop_01a", [-0.96921384, -0.450195, 0.9682334, 0.450195], 0.39999992),
    item(K::FURNITURE_WORK_LIGHT, "Work light", "prop_am_worklight_01a", [-0.42625108, -0.3556366, 0.41791883, 0.35029447], 1.725440985).lifted(0.009130985),
    item(K::FURNITURE_FLOOR_JACK, "Floor jack", "prop_am_car_jack_01a", [-0.1935609, -0.32916874, 0.19433889, 1.2951157], 1.166949662).lifted(0.025958262),
    item(K::FURNITURE_AIR_COMPRESSOR, "Air compressor", "prop_am_compressor_01a", [-0.7769019, -0.3667716, 0.937988, 0.36104563], 1.27775305459955).lifted(0.00000015459955),
    item(K::FURNITURE_PARTS_SHELVES, "Parts shelves", "prop_am_modshop_shelf_carparts_03a", [-0.713425, -0.649439, 0.7134231, 0.009996921], 2.225506044).lifted(0.010004044),
    // Home salon
    item(K::FURNITURE_STYLIST_CHAIR, "Stylist chair", "prop_am_chair_hair_01a", [-0.375488, -0.5544841, 0.375488, 0.49714363], 1.1987176),
    item(K::FURNITURE_HOOD_DRYER, "Hood dryer", "prop_am_hairhood_01a", [-0.3739372, -0.33908656, 0.34094152, 0.40853515], 1.4953089935).lifted(0.0123583935),
    item(K::FURNITURE_SALON_DRAWERS, "Rolling drawers", "prop_am_trolley_drawers_01a", [-0.20713899, -0.28220487, 0.20755285, 0.28182182], 0.936828969).lifted(0.007893169),
    item(K::FURNITURE_BRASS_RAIL, "Brass clothes rail", "gmt_rail_stand_high_01a_brass", [-0.732422, -0.229004, 0.73149866, 0.229004], 1.7052431).lifted(-0.012207),
    item(K::FURNITURE_LOBBY_BENCH, "Lobby bench", "prop_am_bench_wait_02a", [-1.2406429, -1.334182, 1.2480965, 0.8244896], 0.5393216518).lifted(0.0019724518),
    item(K::FURNITURE_INK_CHAIR, "Tattoo chair", "prop_am_chair_tattoo_01a", [-0.39621195, -0.80929804, 0.39859107, 0.706153], 1.5547017),
    // Playroom
    item(K::FURNITURE_BLOCK_TABLE, "Block table", "prop_am_table_blocks_01a", [-0.5380164, -0.393066, 0.53929836, 0.42627], 0.700195),
    item(K::FURNITURE_PLAY_CHAIR, "Plastic chair", "prop_am_chair_plastic_05a", [-0.34233165, -0.39369893, 0.33729312, 0.3654766], 1.03706888).lifted(0.03295158),
    item(K::FURNITURE_GUMBALL_MACHINE, "Gumball machine", "prop_am_gumball_01a", [-0.3092559, -0.19165635, 0.3092576, 0.19166237], 1.2397699201).lifted(0.0009999201),
    item(K::FURNITURE_TOY_HELICOPTER, "Toy helicopter", "prop_am_toy_helicopter_01a", [-0.068716, -0.140592, 0.079957, 0.103219], 0.082993).lifted(-0.000022),
    item(K::FURNITURE_FLOOR_CUSHION, "Floor cushion", "prop_am_cushion_06a", [-0.228516, -0.23584, 0.239746, 0.230469], 0.152832).lifted(0.075684),
    // Hotel getaway
    item(K::FURNITURE_MINIBAR, "Minibar", "prop_am_hotel_fridge_01a", [-0.400391, -0.375488, 0.40035248, 0.380371], 0.902344),
    item(K::FURNITURE_BELL_CART, "Bellhop cart", "prop_am_trolley_porter_01a", [-0.37547278, -0.7010138, 0.37548423, 0.70103526], 1.9046163823).lifted(0.0054240823),
    item(K::FURNITURE_LOBBY_LAMP, "Lobby lamp", "prop_am_light_floor_lamp_07a", [-0.3772169, -0.137695, 0.3782309, 0.13916], 1.984224374505806).lifted(0.000000074505806),
    item(K::FURNITURE_WELCOME_CONSOLE, "Welcome console", "prop_am_table_console_10a", [-0.787109, -0.31648296, 0.787109, 0.315918], 0.60010204194).lifted(0.00000404194),
    item(K::FURNITURE_PLAZA_SEAT, "Plaza seat", "prop_am_sofa_11a_1s", [-0.5368065, -0.4822571, 0.5368114, 0.45806816], 0.87219408568).lifted(0.00005492568),
    // Island terrace
    item(K::FURNITURE_YACHT_TABLE, "Yacht dining table", "mint_yacht_dining_table_01a", [-1.800956, -0.6031509, 1.8010108, 0.60316926], 0.751328),
    item(K::FURNITURE_RESORT_LOUNGER, "Resort lounger", "prop_am_lounger_22a", [-0.38916, -1.0640006, 0.3896201, 0.871486], 0.944596226).lifted(0.038973026),
    item(K::FURNITURE_FAN_PALM, "Fan palm", "veg_pot_fan_palm_med_01", [-0.652344, -0.650391, 0.583063, 0.633301], 2.020080).lifted(0.000488),
    item(K::FURNITURE_TERRACE_LIGHT, "Terrace light", "prop_am_floorlight_patio_01a", [-0.100171, -0.100705, 0.100743, 0.100481], 0.33201323688).lifted(0.00025425688),
    item(K::FURNITURE_TIKI_STATUE, "Tiki statue", "prop_am_tikiman_01a", [-0.24241894, -0.262207, 0.24242628, 0.2349574], 1.5052658297).lifted(0.0009664297),
    // Potting corner
    item(K::FURNITURE_POTTING_TABLE, "Potting table", "prop_am_table_garden_06a", [-0.754395, -0.425293, 0.754395, 0.425293], 0.7519684339).lifted(0.0009914339),
    item(K::FURNITURE_WATERING_CAN, "Watering can", "prop_am_wateringcan_01a", [-0.19293842, -0.1420787, 0.28647938, 0.14207071], 0.3575950925).lifted(0.0009810925),
    item(K::FURNITURE_SUNFLOWERS, "Potted sunflower", "veg_pot_sunflower_lrg_01", [-0.45930955, -0.48476386, 0.39766428, 0.48185146], 1.015485056810677).lifted(0.000000056810677),
    item(K::FURNITURE_BALL_TOPIARY, "Ball topiary", "veg_pot_topiary_ball_med_02", [-0.6179192, -0.50767183, 0.6315172, 0.5072359], 2.0861204).lifted(-0.000488),
    item(K::FURNITURE_GARDEN_BUG, "Insect ornament", "prop_am_garden_ornament_insect_01a", [-0.15710607, -0.16501765, 0.13714144, 0.15244366], 0.9619598997).lifted(0.0064375997),
    item(K::FURNITURE_HOSE_STAND, "Garden hose stand", "prop_am_hose_stand_01", [-0.5135656, -0.2570707, 0.200195, 0.2564887], 1.2414086).lifted(0.004395),
    // Collectibles
    item(K::FURNITURE_RIM_RACK, "Wheel display", "mint_rack_tyre_rim_01a", [-0.913086, -0.736328, 0.993164, 0.000029839575], 0.79788195).lifted(0.35940495),
    item(K::FURNITURE_BIG_TEDDY, "Giant teddy bear", "mint_toy_teddy_large_01a", [-0.42561883, -0.28863916, 0.46699566, 0.6517477], 0.972647267).lifted(0.057000667),
    // Brunch club
    item(K::FURNITURE_BRUNCH_TABLE, "Brunch counter", "mint_kitchen_table_01a", [-0.78763497, -0.442801, 0.789343, 0.44372702], 1.23999991).lifted(0.11107701),
    item(K::FURNITURE_WAFFLE_IRON, "Waffle iron", "mint_waffle_maker_01a", [-0.25299937, -0.2578883, 0.25299835, 0.17041], 0.22746888739352).lifted(0.00000015739352),
    item(K::FURNITURE_COFFEE_GRINDER, "Coffee grinder", "prop_am_coffee_grinder_01a", [-0.102761015, -0.2168853, 0.104981, 0.10714102], 0.4860529).lifted(-0.000488),
    item(K::FURNITURE_MOKA_POT, "Moka pot", "prop_am_coffee_mokka_pot_01a", [-0.06964143, -0.06727823, 0.089417666, 0.06783136], 0.16050082665).lifted(0.00053382665),
    item(K::FURNITURE_JUICER, "Juicer", "prop_am_juicer_01a", [-0.098633, -0.13221379, 0.13951445, 0.1118089], 0.42287638).lifted(0.000977),
    item(K::FURNITURE_BREAD_BIN, "Bread bin", "prop_am_breadbin_01a", [-0.196289, -0.121094, 0.196777, 0.121094], 0.32070773726).lifted(0.00075271726),
    // Movie night
    item(K::FURNITURE_MOVIE_SOFA, "Cinema sofa", "prop_am_sofa_33a_3s", [-1.20816, -0.42794982, 1.20584, 0.46457845], 0.88892317),
    item(K::FURNITURE_SNACK_TABLE, "Snack table", "prop_am_table_coffee_ky35_01a", [-0.600098, -0.29999974, 0.600098, 0.29999974], 0.40015596),
    item(K::FURNITURE_VIDEO_DECK, "VHS player", "prop_am_vcr_01a", [-0.236816, -0.164551, 0.236816, 0.16745198], 0.111816),
    item(K::FURNITURE_STEREO_AMP, "Stereo amplifier", "prop_am_stereo_amp_01a", [-0.2187, -0.21144778, 0.218699, 0.217579], 0.155399),
    item(K::FURNITURE_CINEMA_RUG, "Lounge rug", "prop_am_rug_ky35_01a", [-1.2499357, -1.52539, 1.25, 1.5178995], 0.031592467).lifted(0.005859),
    item(K::FURNITURE_PINEAPPLE_LAMP, "Pineapple lamp", "prop_am_light_pineapple_lamp_01a", [-0.3713804, -0.37439033, 0.36509436, 0.36159232], 0.71742396263297).lifted(0.00000026263297),
    // Craft room
    item(K::FURNITURE_SEWING_DESK, "Sewing desk", "mint_desk_wood_01a", [-0.860352, -0.40541828, 0.858887, 0.40332], 0.751954).lifted(0.000977),
    item(K::FURNITURE_CRAFT_CHAIR, "Craft chair", "prop_am_chair_bk04_01a", [-0.25409955, -0.29553637, 0.2548619, 0.23681809], 0.76170797955).lifted(0.00008147955),
    item(K::FURNITURE_MAGNIFIER, "Magnifying lamp", "prop_am_lamp_magnifying_01a", [-0.6367328, -0.29878008, 0.5748871, 0.40038607], 1.3897687095).lifted(0.0091078095),
    item(K::FURNITURE_WIRE_BASKET, "Wire basket", "prop_am_wire_basket_01a", [-0.30730465, -0.29934305, 0.307305, 0.29828206], 0.341215639851).lifted(0.000010999851),
    // Speakeasy
    item(K::FURNITURE_PUB_COUNTER, "Wooden bar", "mint_bar_wood_01a", [-1.5997638, -0.274902, 1.6260898, 0.28333583], 1.0577535038).lifted(0.0038318038),
    item(K::FURNITURE_BEER_TAP, "Beer tap", "prop_am_bar_pump_01a", [-0.262695, -0.17229638, 0.263184, 0.063656114], 0.641601).lifted(-0.000977),
    item(K::FURNITURE_PUB_TABLE, "Round pub table", "mint_wood_roundtable_01a", [-0.326172, -0.326172, 0.3261103, 0.326172], 0.6028860408).lifted(0.0018120408),
    item(K::FURNITURE_CLUB_SEAT, "Backroom seat", "prop_am_sofa_10a_1s", [-0.53094673, -0.38436294, 0.54688215, 0.5691619], 0.75432247),
    item(K::FURNITURE_SPIRITS_DISPLAY, "Spirits display", "prop_am_bar_display_spirits_01a", [-0.13827692, -0.38461724, 0.15891373, 0.47888994], 0.3741627613367).lifted(0.0000043213367),
    // Panda HQ
    item(K::FURNITURE_CEO_DESK, "CEO desk", "mint_dn10_desk_ornate_01a", [-1.17236, -0.498047, 1.17236, 0.503131], 0.75840306),
    item(K::FURNITURE_BOARD_TABLE, "Boardroom table", "prop_am_table_conference_01a", [-1.8212931, -0.6670632, 1.820493, 0.66870314], 0.756677),
    item(K::FURNITURE_MAIL_CUBBIES, "Mail cubbies", "mint_office_pigeonhole_01a", [-0.695801, -0.375488, 0.695801, 0.001], 2.27002),
    item(K::FURNITURE_WHITEBOARD, "Whiteboard", "prop_am_whiteboard_02a", [-1.3083453, -0.41703779, 1.3071964, 0.41703779], 2.252652475).lifted(0.021115575),
    item(K::FURNITURE_INTERCOM, "Desk intercom", "prop_am_intercom_desktop_01a", [-0.122002, -0.0849442, 0.14913365, 0.0849442], 0.166438494).lifted(0.013478104),
    item(K::FURNITURE_BILL_COUNTER, "Bill counter", "prop_am_cash_counter_01a", [-0.13795444, -0.19423482, 0.1380159, 0.16384475], 0.247063085).lifted(0.018748835),
    // Radio booth
    item(K::FURNITURE_BROADCAST_DESK, "Broadcast desk", "prop_am_bk04_apt1b_desk_01a", [-1.1658142, -0.4420593, 1.1669251, 0.44018432], 0.76173043),
    item(K::FURNITURE_HOST_CHAIR, "Host chair", "prop_am_chair_office_sn42_01a", [-0.29375055, -0.3148146, 0.30128196, 0.3519212], 0.8742214).lifted(0.0138155),
    item(K::FURNITURE_DESK_MIC, "Desk microphone", "prop_am_mic_recording_desk_01a", [-0.11629817, -0.2028575, 0.11629817, 0.116298184], 0.40521516292439).lifted(0.00000031292439),
    item(K::FURNITURE_CRT_MONITOR, "CRT monitor", "prop_am_monitor_crt_01a", [-0.22857311, -0.18396029, 0.22832617, 0.32014778], 0.4707704585).lifted(0.0047560185),
    item(K::FURNITURE_FLIGHT_CASE, "Flight case", "prop_am_flightcase_01a", [-0.296, -0.37852433, 0.29600602, 0.37993577], 0.838018),
    // Game day
    item(K::FURNITURE_TEAM_BENCH, "Team bench", "mint_padded_bench_seat_01a_5s", [-2.0482855, -1.0243771, 2.0770311, 1.3117373], 0.91686812).lifted(0.08140892),
    item(K::FURNITURE_BALL_RACK, "Basketball rack", "prop_am_basketball_rack_01a", [-0.1348729, -0.13447988, 0.13467689, 0.16142298], 0.7381303),
    item(K::FURNITURE_BIKE_STAND, "Wooden bike stand", "mint_wood_bike_stand_01a", [-0.176758, -0.189941, 0.179199, 0.191406], 0.504883),
    item(K::FURNITURE_FOOTBALL_HELMET, "Football helmet", "prop_am_football_helmet_01a", [-0.12276128, -0.18054336, 0.12179629, 0.16675234], 0.262268689).lifted(0.015456349),
    item(K::FURNITURE_WINNERS_CUP, "Team trophy", "prop_am_trophy_generic_01a", [-0.12181143, -0.073580466, 0.122384176, 0.07946847], 0.39798927),
    item(K::FURNITURE_GYM_VENDING, "Gym vending machine", "prop_am_gym_vending_machine_01a", [-0.570312, -0.464844, 0.569336, 0.453697], 1.96289),
    // Coastal den
    item(K::FURNITURE_HOUSEBOAT_RUG, "Houseboat rug", "mint_rug_raulhouseboat_01", [-1.03662, -0.75610924, 1.03662, 0.764761], 0.0307600603).lifted(0.0009750603),
    item(K::FURNITURE_OIL_LAMP, "Oil lamp", "prop_am_light_oil_lamp_01a", [-0.13459548, -0.13499542, 0.13500747, 0.13460742], 0.5410485085).lifted(0.0017784685),
    item(K::FURNITURE_MODEL_BOAT, "Boat ornament", "prop_am_boat_decoration_01a", [-0.4119496, -0.13817199, 0.4102516, 0.13817197], 0.87207),
    item(K::FURNITURE_SHELL_BOWL, "Seashell bowl", "prop_am_decor_bowl_shells_01a", [-0.21425247, -0.21041682, 0.21425903, 0.20382032], 0.130529923).lifted(0.003017813),
    item(K::FURNITURE_WOOD_GATOR, "Wooden alligator", "prop_am_wooden_alligator_01a", [-0.146484, -0.09721158, 0.3117302, 0.088867], 0.16938398).lifted(0.0196989),
    // Display shelves
    item(K::FURNITURE_CRAFT_SHELVES, "Craft shelves", "mint_shelves_wooden_01a", [-0.9999113, -0.33720016, 0.999883, 0.00008392334], 1.034062).lifted(0.517031),
    item(K::FURNITURE_COAST_CABINET, "Cabin cabinet", "mint_cabinet_wood_01a", [-0.513184, -0.445801, 0.513184, 0.001953], 1.01710085).lifted(0.50879985),
    // Sunday morning
    item(K::FURNITURE_SUNDAY_QUEEN, "Weekend queen bed", "prop_am_bed_queen_nb13b_01a", [-0.914062, -2.3237228, 0.90864444, 0.], 1.1023587),
    item(K::FURNITURE_WOOD_ARMOIRE, "Wooden armoire", "mint_wardrobe_wooden_01a", [-0.825195, -0.29612473, 0.82525826, 0.2960709], 2.002925).lifted(0.001465),
    item(K::FURNITURE_SLEEP_TABLE, "Bedside stand", "mint_table_side_01a", [-0.32684126, -0.32655853, 0.32770455, 0.32792825], 0.5747079036).lifted(0.0009779036),
    item(K::FURNITURE_SUNDAY_SEAT, "Bedroom armchair", "prop_am_sofa_35a_1s", [-0.47929698, -0.61008805, 0.47930574, 0.56012046], 0.83286875),
    item(K::FURNITURE_BED_TRAY, "Rolling bed tray", "prop_am_bedtray_01a", [-0.511719, -0.2772285, 0.4888938, 0.27722052], 1.05335001585).lifted(0.00043001585),
    // Spa day
    item(K::FURNITURE_SPA_SHELVES, "Bathroom shelves", "prop_am_bathroom_shelving_01a", [-0.512585, -0.44848827, 0.493365, 0.004891], 1.86355),
    item(K::FURNITURE_BATH_RUG, "Large bath mat", "mint_mat_bathroom_large_01a", [-0.87207, -0.644043, 0.87207, 0.644043], 0.009999955),
    item(K::FURNITURE_TOWEL_SET, "Folded towel set", "prop_am_towel_pile_3h_01a", [-0.25076082, -0.17869584, 0.2569948, 0.19855839], 0.17099414229).lifted(0.00009614229),
    item(K::FURNITURE_SPA_CANDLES, "Candle set", "prop_am_candles_01a", [-0.08, -0.20266545, 0.2430602, 0.12551142], 0.2085277527).lifted(0.0014967527),
    // Tea room
    item(K::FURNITURE_SUPPER_TABLE, "Supper table", "prop_am_table_dinner_01a", [-0.702514, -0.70310295, 0.70478004, 0.70419097], 0.7548738108).lifted(0.0033907108),
    item(K::FURNITURE_TEA_SOFA, "Tea room loveseat", "prop_am_sofa_18a_2s", [-0.98086447, -0.42334, 0.98945355, 0.419434], 0.8141510334).lifted(0.0077083334),
    item(K::FURNITURE_TEA_TROLLEY, "Serving trolley", "prop_am_trolley_servery_01a", [-0.48294514, -0.33204514, 0.496395, 0.33972374], 1.0976848112).lifted(0.0006756112),
    item(K::FURNITURE_TEAPOT, "Teapot", "prop_am_teapot_01a", [-0.08781008, -0.09429605, 0.105970055, 0.09429605], 0.155762),
    item(K::FURNITURE_CAKE_STAND, "Cake stand", "prop_am_cake_stand_01a", [-0.289221, -0.288715, 0.289221, 0.28972703], 0.257324),
    // Jewel box
    item(K::FURNITURE_GEM_COUNTER, "Jewelry counter", "prop_am_jewel_counter_w_01a", [-0.600586, -0.33082375, 0.6006259, 0.33107576], 0.9102259503).lifted(0.0078109503),
    item(K::FURNITURE_GEM_LAMP, "Gem inspection lamp", "prop_am_lamp_jewel_01a", [-0.55434704, -0.41869107, 0.087402, 0.047852], 0.670898),
    item(K::FURNITURE_NECKLACE_BUST, "Necklace bust", "prop_am_jewel_bust_01a", [-0.12537399, -0.09990451, 0.12552199, 0.11165713], 0.420314914).lifted(0.024288714),
    item(K::FURNITURE_WATCH_STAND, "Watch stand", "gmt_acc_watch_display_stand_01", [-0.10112036, -0.06469835, 0.099121, 0.042850155], 0.16421455861).lifted(0.00016114861),
    item(K::FURNITURE_GEM_DRAWERS, "Mini drawers", "prop_am_drawers_mini_02a", [-0.228516, -0.069824, 0.22759734, 0.068848], 0.284179).lifted(0.000488),
    // Sunday morning 2
    item(K::FURNITURE_DIGITAL_CLOCK, "Jumbo clock", "prop_am_clock_digital_01a", [-0.955086, -0.12557061, 0.955086, 0.], 0.90).lifted(0.45),
    // Tea room 2
    item(K::FURNITURE_CERAMIC_JUG, "Ceramic jug", "prop_am_jug_ceramic_01a", [-0.10669679, -0.10519979, 0.10496079, 0.10645779], 0.288086).lifted(0.102539),
    // Listening room
    item(K::FURNITURE_LISTENING_SEAT, "Listening loveseat", "prop_am_sofa_31a_2s", [-1.0256507, -0.381348, 1.023689, 0.56904596], 0.89068425),
    item(K::FURNITURE_VIP_TABLE, "VIP lounge table", "mint_vip_lounge_table_sb01_clb1b_01a", [-0.30131888, -0.3000002, 0.29999924, 0.3000002], 1.052297).lifted(0.000977),
    item(K::FURNITURE_DISC_RACK, "CD rack", "prop_am_cd_storage_01a", [-0.109948464, -0.08793921, 0.108468466, 0.06361844], 0.15209),
    item(K::FURNITURE_URN_LAMP, "Urn lamp", "prop_am_light_table_urn_01a", [-0.26041728, -0.26245147, 0.26041815, 0.26066205], 0.8751032725).lifted(0.0001032725),
    item(K::FURNITURE_SHAG_RUG, "Shag rug", "mint_rugfluffy_01a", [-1.0689056, -1.0737274, 1.0569427, 1.0521209], 0.01488295).lifted(0.004883),
    // Conservatory
    item(K::FURNITURE_ANTHURIUM, "Anthurium", "veg_pot_anthurium_int_01", [-0.32161012, -0.2354863, 0.287109, 0.32500464], 0.687012),
    item(K::FURNITURE_ORCHID, "Potted orchid", "veg_pot_orchid_int_01", [-0.14892037, -0.12664483, 0.187988, 0.121845454], 0.59251857),
    item(K::FURNITURE_SPIDER_PLANT, "Spider plant", "veg_pot_spider_med_01", [-0.533691, -0.48267215, 0.532227, 0.51485616], 0.8754138146).lifted(0.0016426146),
    item(K::FURNITURE_ASPIDISTRA, "Cast iron plant", "veg_pot_aspidistra_int_01", [-0.32959, -0.394531, 0.260254, 0.25094336], 0.715821).lifted(0.000977),
    item(K::FURNITURE_BROMELIAD, "Bromeliad", "veg_pot_bromeliad_int_01", [-0.38325366, -0.38406065, 0.35877958, 0.32563508], 0.754141).lifted(0.01),
    item(K::FURNITURE_AGLAONEMA, "Chinese evergreen", "veg_pot_aglaonema_med_01", [-0.54248, -0.471191, 0.425293, 0.553223], 1.6054352956).lifted(0.0028952956),
    // Woodshop
    item(K::FURNITURE_JOINERY_TABLE, "Workshop table", "prop_am_tool_table_01a", [-0.49535382, -1.0506595, 0.49707, 1.0070428], 0.899902),
    item(K::FURNITURE_SAWHORSE, "Sawhorse", "prop_am_tool_sawhorse_01a", [-0.3957619, -0.20048326, 0.3957619, 0.200195], 0.89646643),
    item(K::FURNITURE_TABLE_SAW, "Table saw", "prop_am_tool_tablesaw_01a", [-0.5078447, -0.48059526, 0.5232718, 0.40541714], 0.9399608148).lifted(0.0009958148),
    item(K::FURNITURE_MITER_SAW, "Miter saw", "prop_am_tool_mitresaw_01a", [-0.40784132, -0.32675773, 0.40605783, 0.2904948], 0.623924048).lifted(0.016042978),
    item(K::FURNITURE_BENCH_VISE, "Bench vise", "prop_am_tool_bench_vice_01a", [-0.20809966, -0.2755945, 0.20835906, 0.288934], 0.320800).lifted(0.000488),
    item(K::FURNITURE_CORD_REEL, "Extension cord reel", "prop_am_tool_powerreel_01a", [-0.152832, -0.19021279, 0.13771668, 0.19019285], 0.379863652).lifted(0.003985852),
    // Fortune parlor
    item(K::FURNITURE_ORACLE_TABLE, "Fortune table", "prop_am_table_spiritual_01a", [-0.7048288, -0.70322776, 0.7024568, 0.7040578], 0.7607882067).lifted(0.0054701567),
    item(K::FURNITURE_PEW, "Pew bench", "prop_am_bench_pew_01a", [-1.0138, -0.342285, 1.0138, 0.342285], 1.02898669975).lifted(0.00048699975),
    item(K::FURNITURE_GLOW_LANTERN, "Parlor lantern", "prop_am_light_lantern_01b", [-0.0942687, -0.094367735, 0.094588704, 0.09448973], 0.286133),
    item(K::FURNITURE_CRYSTAL_BALL, "Crystal ball", "prop_am_orn_crystal_ball_01a", [-0.08, -0.080175, 0.08, 0.079825], 0.177967),
    item(K::FURNITURE_SINGING_BOWL, "Singing bowl", "prop_am_orn_spiritual_bowl_singing_01a", [-0.087517425, -0.08717851, 0.08784716, 0.08784714], 0.1141633357).lifted(0.0046685357),
    item(K::FURNITURE_PEACOCK, "Stuffed peacock", "mint_peacock_taxidermy_01", [-0.252359, -0.38887662, 1.0295092, 0.927734], 2.062885295).lifted(0.069235295),
    // Starter flat
    item(K::FURNITURE_STARTER_SOFA, "Starter sofa", "prop_am_sofa_13a_2s", [-1.7551872, -0.526855, 1.7559371, 0.4546008], 0.885601104).lifted(0.011287704),
    item(K::FURNITURE_PLASTIC_TABLE, "Plastic table", "prop_am_table_plastic_01a", [-0.850098, -0.4991187, 0.8497596, 0.50062066], 0.748535),
    item(K::FURNITURE_PLASTIC_CUPBOARD, "Plastic cupboard", "prop_am_cupboard_plastic_01a", [-0.456543, -0.26024657, 0.456543, 0.250292], 1.830568).lifted(0.000488),
    item(K::FURNITURE_CYLINDER_LAMP, "Cylinder lamp", "prop_am_light_table_cylinder_02a", [-0.124384426, -0.12474042, 0.12478643, 0.12443042], 0.6631103617).lifted(0.0009917617),
    item(K::FURNITURE_RUBBER_MAT, "Rubber mat", "mint_mat_rubber_01a", [-0.899971, -0.51123, 0.90244293, 0.60369617], 0.017578),
    // Service bay
    item(K::FURNITURE_SHOP_ANVIL, "Shop anvil", "prop_am_tool_anvil_01a", [-0.15556836, -0.09190121, 0.2582599, 0.09190121], 0.196434658923).lifted(0.000041998923),
    item(K::FURNITURE_WHEEL_BALANCER, "Wheel balancer", "prop_am_wheel_balancer_01a", [-0.6568615, -0.605957, 0.66951346, 0.5568048], 1.140341908).lifted(0.000990808),
    item(K::FURNITURE_PLASMA_CART, "Plasma cutter cart", "prop_am_trolley_cutterplasma_01a", [-0.60961413, -0.34399298, 0.5869879, 0.34449297], 1.3509114),
    item(K::FURNITURE_AXLE_STAND, "Axle stand", "prop_am_axle_stand_01a", [-0.137207, -0.131348, 0.137207, 0.131348], 0.6650717),
    item(K::FURNITURE_MX_STAND, "Motocross stand", "prop_am_racing_stand_mxbike_01a", [-0.22132973, -0.21699663, 0.22132437, 0.21693593], 0.4635222386).lifted(0.0048301686),
    item(K::FURNITURE_MX_HELMET, "Motocross helmet", "prop_am_helmet_motorbike_offroad_01a", [-0.117676, -0.24407405, 0.117676, 0.116211], 0.30785841).lifted(0.08617841),
    // Test kitchen
    item(K::FURNITURE_PREP_TABLE, "Metal prep table", "prop_am_table_metal_01a", [-0.9230156, -0.7600009, 0.923365, 0.014073072], 0.860109019617).lifted(-0.000007480383),
    item(K::FURNITURE_STEEL_SINK, "Steel sink", "mint_sink_steel_01a", [-0.78099275, -0.6264098, 0.788748, 0.09901196], 1.54733223).lifted(0.32127303),
    item(K::FURNITURE_FLAT_GRILL, "Commercial grill", "mint_grill_commercial_01a", [-0.509766, -0.4031701, 0.508789, 0.40420073], 1.048951).lifted(0.519304),
    item(K::FURNITURE_DEEP_FRYER, "Deep fryer", "mint_fryer_commercial_01a", [-0.36779892, -0.33846235, 0.36779892, 0.34354797], 0.402344),
    item(K::FURNITURE_KETTLE_URN, "Hot water urn", "prop_am_kettle_urn_01a", [-0.22807223, -0.23163697, 0.2271567, 0.22762455], 0.501970072).lifted(0.007341072),
    item(K::FURNITURE_DISH_RACK, "Dish rack", "prop_am_dishrack_01a", [-0.22064011, -0.219727, 0.21987611, 0.2239896], 0.1302432144).lifted(0.0003290344),
    // Bowling night
    item(K::FURNITURE_BALL_RETURN, "Ball return", "mint_bowling_ball_dispenser_01a", [-0.34112364, -1.6081982, 0.3328356, 1.6085328], 1.2200434).lifted(0.1901933),
    item(K::FURNITURE_BOWLING_RAMP, "Bowling ramp", "prop_am_bowling_ramp_01a", [-0.316406, -1.49316, 0.316406, 0.007324], 0.60514564131).lifted(0.00016564131),
    item(K::FURNITURE_BOWLING_PIN, "Bowling pin", "prop_am_bowling_pin_01a", [-0.07586338, -0.07586505, 0.07586569, 0.07586735], 0.485281105).lifted(0.091334105),
    // Collector den
    item(K::FURNITURE_DEN_CHAIR, "Den armchair", "prop_am_sofa_20a_1s", [-0.4307967, -0.426758, 0.4308245, 0.4431568], 0.861457859).lifted(0.003111519),
    item(K::FURNITURE_DEN_TABLE, "Wood desk with drawers", "prop_am_table_wood_03a", [-0.850586, -0.425293, 0.850586, 0.425293], 0.750977),
    item(K::FURNITURE_MODULAR_SHELF, "Utility shelving", "prop_am_shelf_wood_modular_01a", [-1.04785, -0.2837979, 1.04785, 0.283203], 1.97119),
    item(K::FURNITURE_MOTOR_BOOKS, "Car book set", "prop_am_books_cars_01a", [-0.40473908, -0.157227, 0.41206443, 0.15442756], 0.3084088155).lifted(0.0009972155),
    item(K::FURNITURE_MODEL_CAR, "Model car", "prop_am_orn_car_01a", [-0.13200256, -0.0653508, 0.13200256, 0.067552805], 0.08702568235).lifted(-0.00037631765),
    item(K::FURNITURE_THROW_BLANKET, "Folded throw", "prop_am_blanket_fold_01a", [-0.28894585, -0.354492, 0.285645, 0.342773], 0.1163716699).lifted(0.0006486699),
    // Accent lighting
    item(K::FURNITURE_CANDELABRA, "Candelabra", "prop_am_candelabra_01a", [-0.20139138, -0.16429403, 0.202148, 0.16429403], 0.512207),
    item(K::FURNITURE_BOUILLOTTE, "Bouillotte lamp", "prop_am_light_table_bouillotte_01a", [-0.15557705, -0.1896898, 0.19650377, 0.17841852], 0.5824931).lifted(0.000977),
    item(K::FURNITURE_DRUM_LAMP, "Cordless drum lamp", "prop_am_light_table_cordless_drum_01a", [-0.066, -0.066, 0.066, 0.066], 0.271462),
    item(K::FURNITURE_VANITY_LIGHT, "Vanity ring light", "prop_am_light_table_vanity_01a", [-0.24015728, -0.063268974, 0.24550101, 0.034032814], 0.5797924).lifted(0.000977),
    // Utility room
    item(K::FURNITURE_POLY_SHELVES, "Plastic shelving", "prop_am_shelf_plastic_01a", [-0.5037302, -0.46085587, 0.50426996, 0.004215244], 1.864293959).lifted(0.007294059),
    item(K::FURNITURE_STEP_PLATFORM, "Step platform", "prop_am_step_platform_01a", [-0.17435937, -0.614258, 0.17435937, 0.614258], 0.200195),
    item(K::FURNITURE_FLATBED_CART, "Flatbed cart", "prop_am_trolley_flatbed_01a", [-0.307, -0.6022126, 0.307, 0.6082141], 1.09183041).lifted(0.05321911),
    item(K::FURNITURE_PRESSURE_WASHER, "Pressure washer", "prop_am_pressurewasher_electric_01a", [-0.16505717, -0.163574, 0.18511218, 0.25483418], 0.856606375).lifted(0.033514805),
    item(K::FURNITURE_MOP_BUCKET, "Mop bucket", "prop_am_mopbucket_01a", [-0.341797, -0.243164, 0.3639101, 0.243164], 0.982365217).lifted(0.014867917),
    item(K::FURNITURE_POLY_BASKET, "Plastic basket", "prop_am_basket_plastic_01a", [-0.16854629, -0.209961, 0.17054147, 0.209961], 0.13352197),
    // Window garden
    item(K::FURNITURE_BONSAI, "Bonsai tree", "veg_pot_bonsai_int_01", [-0.19444047, -0.17554411, 0.26498199, 0.12927732], 0.529953),
    item(K::FURNITURE_SUCCULENT, "Potted succulent", "veg_pot_succulent_int_01", [-0.057143837, -0.057143874, 0.057143837, 0.057143874], 0.104349755),
    item(K::FURNITURE_PHILODENDRON, "Philodendron", "veg_pot_philodendron_int_01", [-0.374512, -0.464356, 0.392578, 0.452637], 1.735431299).lifted(0.012281299),
    item(K::FURNITURE_PARSLEY, "Potted parsley", "veg_pot_parsley_int_01", [-0.199707, -0.20166, 0.213867, 0.254395], 0.56351217419).lifted(0.00003517419),
    item(K::FURNITURE_ROSES, "Roses in a pitcher", "veg_pot_roses_int_03", [-0.174316, -0.133789, 0.15332, 0.12793], 0.4435365),
    // Photo studio
    item(K::FURNITURE_EDIT_DESK, "Editing desk", "prop_am_desk_office_08a", [-1.0734484, -0.9282398, 1.072552, 0.901367], 1.182630406598).lifted(0.000010406598),
    item(K::FURNITURE_EDIT_CHAIR, "Editing chair", "prop_am_chair_office_05a", [-0.3411352, -0.290039, 0.34468412, 0.45647642], 1.1962149365).lifted(0.0063097365),
    item(K::FURNITURE_GEAR_DRAWERS, "Equipment drawers", "prop_am_cabinet_drawers_03a", [-0.225098, -0.2836979, 0.225098, 0.28272992], 0.6501188581).lifted(0.0010007881),
    item(K::FURNITURE_FILM_CAMERA, "Film camera", "prop_am_camera_analog_01a", [-0.068501, -0.038492747, 0.068501, 0.036979], 0.090497).lifted(0.000497),
    item(K::FURNITURE_STUDIO_REFLECTOR, "Studio reflector", "prop_am_camera_reflector_01a", [-0.7645875, -0.015, 0.76246953, 0.015], 1.52705721).lifted(0.16410261),
    item(K::FURNITURE_MAKEUP_CASE, "Makeup case", "prop_am_case_makeup_01a", [-0.367041, -0.257812, 0.367147, 0.227539], 0.2567987437).lifted(-0.0012895763),
    // Game night
    item(K::FURNITURE_GAME_NIGHT_TABLE, "Game night table", "prop_am_table_dining_04a", [-0.46443927, -0.46359098, 0.46443927, 0.46359095], 0.7500002719462).lifted(0.0000002719462),
    item(K::FURNITURE_PLAYER_CHAIR, "Game night chair", "prop_am_chair_wood_09a", [-0.2909136, -0.26656616, 0.29048002, 0.33358997], 0.98862579407).lifted(0.00033709407),
    item(K::FURNITURE_CRONYISM_GAME, "Cronyism board game", "prop_am_boardgame_cronyism_01a", [-0.11084, -0.19938804, 0.090826854, 0.19938804], 0.083985).lifted(0.001465),
    item(K::FURNITURE_PARTY_MAT, "Party game mat", "prop_am_boardgame_twister_mat_01a", [-0.79999197, -0.54999447, 0.79999197, 0.54999447], 0.020025),
    item(K::FURNITURE_CANDY_BOWL, "Candy bowl", "prop_am_candy_bowl_01a", [-0.19970752, -0.19970852, 0.19970952, 0.19970852], 0.13723375),
    item(K::FURNITURE_TORCHIERE, "Brass floor lamp", "prop_am_light_floor_torchiere_01a", [-0.23055547, -0.23892286, 0.24025226, 0.24062908], 1.689615),
    // Record shop
    item(K::FURNITURE_RECORD_CONSOLE, "Carved console table", "prop_am_table_console_03a", [-0.79346484, -0.6936805, 0.79346484, 0.012884527], 0.80002450475).lifted(0.00004300475),
    item(K::FURNITURE_LISTENING_CHAIR, "Tufted listening chair", "prop_am_chair_leather_02a", [-0.50185245, -0.44387147, 0.49187243, 0.42120764], 1.1782583934).lifted(0.0025337934),
    item(K::FURNITURE_TURNTABLE_CASE, "Audio control box", "prop_am_turntable_box_01a", [-0.11170824, -0.021722, 0.103778, 0.02172527], 0.10686807),
    item(K::FURNITURE_SHELF_STEREO, "Cassette boombox", "prop_am_stereo_02a", [-0.305176, -0.08684838, 0.30569857, 0.088724285], 0.192936197).lifted(0.008366197),
    item(K::FURNITURE_TAPE_RECORDER, "Tape recorder", "prop_am_tape_recorder_01a", [-0.073498264, -0.144043, 0.0735005, 0.11737901], 0.0529922022).lifted(0.0009906702),
    // Bake sale
    item(K::FURNITURE_BAKE_TABLE, "Bake sale table", "mint_table_display_01a", [-0.9029535, -0.68388605, 0.8872498, 0.7033088], 1.63327765).lifted(0.50715005),
    item(K::FURNITURE_CASH_REGISTER, "Cash register", "prop_am_till_01a", [-0.229004, 0.040925443, 0.229004, 0.4809213], 0.3903286),
    item(K::FURNITURE_PASTRY_DISPLAY, "Pastry display", "prop_am_display_food_01a", [-0.6024196, -0.3226388, 0.6000004, 0.32108164], 0.7536918566).lifted(0.0009880066),
    item(K::FURNITURE_BREAD_BASKET, "Bread basket", "prop_am_bread_basket_01a", [-0.20816225, -0.18313596, 0.23468304, 0.19860451], 0.293107671).lifted(0.002515301),
    item(K::FURNITURE_CAKE_DOME, "Cake dome", "prop_am_cake_dome_01a", [-0.26153457, -0.26106662, 0.2606026, 0.2610706], 0.21129955),
    item(K::FURNITURE_COFFEE_CARAFE, "Coffee carafe", "prop_am_coffee_jug_01a", [-0.15709266, -0.15709266, 0.15709266, 0.1574844], 0.234375),
    // Book club
    item(K::FURNITURE_BOOK_CLUB_CASE, "Library bookcase", "prop_am_shelf_book_02a", [-0.280762, -0.38540363, 0.28179628, 0.0000009536743], 0.906250).lifted(0.000977),
    item(K::FURNITURE_BOOK_CLUB_CHAIR, "Library armchair", "prop_am_chair_arm_12a", [-0.41225785, -0.5598224, 0.41874683, 0.42803454], 1.06057168).lifted(0.04022798),
    item(K::FURNITURE_BOOK_CLUB_TABLE, "Library side table", "prop_am_table_side_14a", [-0.350098, -0.245605, 0.350098, 0.223922], 0.60010699937).lifted(0.00000899937),
    item(K::FURNITURE_READER_LAMP, "Swing reading lamp", "prop_am_light_table_task_swing_03a", [-0.4481389, -0.09362235, 0.28710163, 0.09362569], 0.69326689).lifted(0.00099729),
    item(K::FURNITURE_ARCHITECTURE_BOOKS, "Architecture books", "prop_am_book_architecture_stack_01a", [-0.120605, -0.15005188, 0.1696281, 0.193848], 0.06369627),
    item(K::FURNITURE_CARD_INDEX, "Card index", "prop_am_cardindex_01a", [-0.08939112, -0.11534989, 0.089355, 0.09028006], 0.212758996).lifted(0.031221576),
    // Tasting room
    item(K::FURNITURE_TASTING_TABLE, "Wine tasting table", "prop_am_table_dining_09a", [-0.432, -0.43220264, 0.432, 0.43220264], 0.75),
    item(K::FURNITURE_TASTING_CHAIR, "Cellar chair", "prop_am_chair_wood_15a", [-0.24984744, -0.2652211, 0.24984735, 0.3323533], 0.902557119).lifted(0.002037719),
    item(K::FURNITURE_WINE_ROW, "Wine bottle set", "prop_am_wine_row_01a", [-0.45856464, -0.16446544, 0.4620678, 0.1611298], 0.336657572536).lifted(0.000044092536),
    item(K::FURNITURE_SANGRIA, "Sangria pitcher", "prop_am_jug_sangria_01a", [-0.08302584, -0.08302584, 0.12986924, 0.08302584], 0.265137),
    item(K::FURNITURE_DINNER_CANDLE, "Dinner candlestick", "prop_am_candlestick_02a", [-0.09255323, -0.09255324, 0.09255323, 0.09255324], 0.541504),
    // Animal room
    item(K::FURNITURE_TERRARIUM_STAND, "Terrarium console", "prop_am_table_console_06a", [-0.6910435, -0.257, 0.6910435, 0.257], 0.801269).lifted(0.000488),
    item(K::FURNITURE_REPTILE_TANK, "Reptile terrarium", "prop_am_terrarium_reptile_01a", [-0.6217771, -0.320312, 0.629395, 0.321289], 0.636825035).lifted(0.027925685),
    item(K::FURNITURE_SNAKE_RACK, "Snake enclosure rack", "prop_am_rack_wood_snake_01a", [-0.321289, -0.3462454, 0.32373, 0.533691], 2.266719472).lifted(0.027459472),
    item(K::FURNITURE_PARROT_CAGE, "Round wire cage", "prop_am_birdcage_02a", [-0.537157, -0.536547, 0.53764504, 0.53825504], 0.313965),
    item(K::FURNITURE_PET_CRATE, "Pet crate", "prop_am_cage_pet_01a", [-0.19012669, -0.303998, 0.19012669, 0.297852], 0.361328),
    // Departures
    item(K::FURNITURE_TERMINAL_BENCH, "Airport lounge bench", "prop_am_bench_wait_03a", [-1.015173, -0.6845354, 1.0147179, 0.0071089976], 0.993266214533).lifted(0.000043414533),
    item(K::FURNITURE_TERMINAL_TABLE, "Terminal coffee table", "prop_am_table_coffee_27a", [-0.69000566, -0.691752, 0.6919817, 0.690242], 0.46015034371).lifted(0.00006417371),
    item(K::FURNITURE_TERMINAL_RACK, "Lounge magazine stand", "prop_am_magazine_rack_02a", [-0.3395403, -0.15824169, 0.30510992, 0.27444744], 1.03959766297).lifted(0.00093126297),
    item(K::FURNITURE_AIRPORT_CART, "Airport luggage cart", "prop_am_airport_trolley_02a", [-0.335481, -0.7679192, 0.33551902, 0.76760644], 1.023998348).lifted(0.010996148),
    item(K::FURNITURE_TRAVEL_CASE, "Travel case", "prop_am_luggage_04a", [-0.303334, -0.111328, 0.28932655, 0.116815016], 0.49284810872).lifted(0.00005672872),
    item(K::FURNITURE_TRAVEL_GUIDES, "Travel guides", "prop_am_book_travel_stack_01a", [-0.14985016, -0.17148843, 0.14033628, 0.1696656], 0.129590362024).lifted(0.000042662024),
    // Record shop 2
    item(K::FURNITURE_STUDIO_HEADPHONES, "Studio headphones", "prop_am_headphones_pro_01a", [-0.128418, -0.06083264, 0.12800084, 0.061636638], 0.22162663).lifted(0.11540564),
    // Tasting room 2
    item(K::FURNITURE_CELLAR_RACK, "Cellar bottle rack", "prop_am_winerack_01a", [-0.312988, -0.44106546, 0.312988, 0.00014747679], 0.59380506).lifted(0.58989906),
    // Penny arcade
    item(K::FURNITURE_ARCADE_UPRIGHT, "Upright arcade", "prop_am_arcade_game_02a", [-0.349476, -0.850438, 0.36298302, 0.018193819], 1.848988844).lifted(0.003427744),
    item(K::FURNITURE_ARCADE_STOOL, "Arcade stool", "prop_am_chair_stool_03a", [-0.28665546, -0.28605247, 0.28567347, 0.28627646], 0.7510388378).lifted(-0.0028671622),
    item(K::FURNITURE_ARCADE_SODA, "Soda machine", "prop_am_vending_soda_01a", [-0.5425902, -0.5151236, 0.54957837, 0.475098], 1.85156084045).lifted(0.00097084045),
    item(K::FURNITURE_ARCADE_CANDY, "Candy counter display", "prop_am_candy_disp_01a", [-0.462891, -0.13951756, 0.512695, 0.13883783], 0.1122123822).lifted(0.0009979382),
    item(K::FURNITURE_ARCADE_PRIZES, "Prize showcase", "prop_am_cabinet_display_04a", [-0.8117396, -0.47469032, 0.81174165, 0.041982338], 1.89307),
    item(K::FURNITURE_ARCADE_BEAR, "Prize teddy", "prop_am_toy_teddy_01a", [-0.2392288, -0.24084775, 0.22728856, 0.16734846], 0.542385158).lifted(0.010555498),
    // PandaMed suite
    item(K::FURNITURE_WARD_BED, "Recovery bed", "prop_am_bed_medical_01a", [-0.6142471, -1.1750194, 0.61547935, 1.1602621], 1.0618403),
    item(K::FURNITURE_WARD_CART, "Clinic cart", "prop_am_cart_medical_02a", [-0.3378485, -0.276855, 0.33391675, 0.26815248], 1.034367699).lifted(0.002342999),
    item(K::FURNITURE_WARD_VISITOR, "Waiting room chair", "prop_am_chair_waiting_03a", [-0.5352564, -0.53481346, 0.5343704, 0.53481346], 0.6512217188669).lifted(0.0000010188669),
    item(K::FURNITURE_WARD_MONITOR, "Bedside monitor", "prop_am_monitor_medical_01a", [-0.18171206, -0.52474695, 0.272135, 0.000977], 0.81586516),
    item(K::FURNITURE_WARD_STORAGE, "Clinic supply bin", "prop_am_storage_medical_01a", [-0.230548, -0.16466713, 0.27286106, 0.16594358], 0.2766134058).lifted(0.0026874058),
    item(K::FURNITURE_WARD_SCALE, "Clinic scale", "prop_am_scale_medical_01a", [-0.17391749, -0.27856255, 0.17392279, 0.3536564], 1.0317981),
    // Late shift
    item(K::FURNITURE_NIGHT_OFFICE_DESK, "Night shift desk", "prop_am_desk_office_05a", [-0.8812923, -0.43998316, 1.12012, 1.26025], 0.755371059604645).lifted(0.000000059604645),
    item(K::FURNITURE_NIGHT_OFFICE_CHAIR, "Overtime chair", "prop_am_chair_office_08a", [-0.3077171, -0.31917518, 0.30771792, 0.35993245], 0.9186874939).lifted(0.0009974539),
    item(K::FURNITURE_NIGHT_OFFICE_FILE, "Archive drawers", "prop_am_cabinet_filing_05a", [-0.14993572, -0.320313, 0.14993763, 0.32148987], 0.626465),
    item(K::FURNITURE_NIGHT_OFFICE_FAX, "Fax machine", "prop_am_fax_01a", [-0.19671473, -0.1899477, 0.1982378, 0.2095284], 0.344150867).lifted(0.001155287),
    item(K::FURNITURE_NIGHT_OFFICE_RACK, "Shift coat rack", "prop_am_coatrack_02a", [-0.32009465, -0.28395876, 0.17284572, 0.2844473], 1.6414614375).lifted(0.0010617375),
    item(K::FURNITURE_NIGHT_OFFICE_COFFEE, "Coffee vending machine", "prop_am_vending_coffee_01a", [-0.4027806, -0.4256191, 0.405762, 0.416016], 1.8405),
    // Sunroom
    item(K::FURNITURE_SUNROOM_LOVESEAT, "Sunroom loveseat", "prop_am_sofa_36a_2s", [-0.96687907, -0.48116702, 0.9582487, 0.44773546], 0.8865012227).lifted(0.0009870827),
    item(K::FURNITURE_SUNROOM_WICKER, "Wicker lounge chair", "prop_am_chair_wicker_04a", [-0.2816639, -0.3455516, 0.291233, 0.34199625], 0.9289290234).lifted(0.0009960234),
    item(K::FURNITURE_SUNROOM_COFFEE, "Sunroom coffee table", "prop_am_table_coffee_17a", [-0.346191, -0.346191, 0.346191, 0.346191], 0.450195),
    item(K::FURNITURE_SUNROOM_LAMP, "Sunroom floor lamp", "prop_am_light_floor_lamp_05a", [-0.310547, -0.30957, 0.310059, 0.310547], 1.5304084867).lifted(-0.0008415133),
    item(K::FURNITURE_SUNROOM_BIRD, "Garden bird ornament", "prop_am_garden_ornament_bird_02a", [-0.13414577, -0.17082262, 0.13574013, 0.2948802], 0.4841387363).lifted(0.0044823363),
    item(K::FURNITURE_SUNROOM_FAN, "Sunroom fan", "prop_am_fan_03a", [-0.3224937, -0.046409436, 0.32342967, 0.102539], 0.690703835112).lifted(0.000039935112),
    // Bedside basics
    item(K::FURNITURE_BEDSIDE_PERCH, "Small bedside table", "prop_am_table_side_small_05a", [-0.48894113, -0.48997617, 0.4902411, 0.4892062], 0.7519723678).lifted(0.0009953678),
    item(K::FURNITURE_BEDSIDE_BOX_LIGHT, "Box shade lamp", "prop_am_light_table_box_02a", [-0.18469633, -0.10791, 0.18568142, 0.10840989], 0.87516209).lifted(0.00933129),
    item(K::FURNITURE_BEDSIDE_RADIO, "Bedside radio", "prop_am_radio_alarm_01b", [-0.11901772, -0.086482, 0.11913572, 0.082095], 0.079837).lifted(-0.000217),
    item(K::FURNITURE_BEDSIDE_CUSHION, "Throw cushion", "prop_am_cushion_03a", [-0.266113, -0.161133, 0.26123, 0.169922], 0.137313164).lifted(0.065536164),
    item(K::FURNITURE_BEDSIDE_BASKET, "Wicker catchall", "prop_am_basket_wicker_01a", [-0.20997883, -0.157715, 0.207031, 0.157715], 0.302781),
    item(K::FURNITURE_BEDSIDE_BOOKS, "Self-care books", "prop_am_book_selfcare_stack_01a", [-0.119629, -0.155273, 0.1216346, 0.155762], 0.12295054).lifted(-0.000488),
    // Study corner
    item(K::FURNITURE_STUDY_DESK, "Student desk", "prop_am_desk_cheap_02a", [-0.7504858, -0.45086232, 0.75, 0.432129], 0.750049020267).lifted(0.000005990267),
    item(K::FURNITURE_STUDY_CHAIR, "Study chair", "prop_am_chair_office_03a", [-0.41416422, -0.42495537, 0.416927, 0.409578], 0.988762118).lifted(0.006571818),
    item(K::FURNITURE_STUDY_LIGHT, "Study lamp", "prop_am_light_table_task_02a", [-0.09157626, -0.14364111, 0.33437592, 0.10721911], 0.622597230780516).lifted(0.000000070780516),
    item(K::FURNITURE_STUDY_TRAY, "Letter tray", "prop_am_tray_filing_01a", [-0.148351, -0.20843753, 0.14829001, 0.2093263], 0.179698602176).lifted(0.000010602176),
    item(K::FURNITURE_STUDY_LAPTOP, "Student laptop", "prop_am_laptop_02a", [-0.18090357, -0.211044, 0.18220001, 0.09748963], 0.22862251).lifted(0.000488),
    item(K::FURNITURE_STUDY_BIN, "Desk wastebasket", "prop_am_bin_paper_03a", [-0.253671, -0.25367117, 0.253671, 0.25367117], 0.38437092),
    // Kitchenette
    item(K::FURNITURE_COUNTER_MICROWAVE, "Countertop microwave", "prop_am_microwave_04a", [-0.236856, -0.18082367, 0.236816, 0.177246], 0.286403),
    item(K::FURNITURE_COUNTER_COFFEE, "Espresso machine", "prop_am_coffee_machine_02a", [-0.312988, -0.21861975, 0.3157, 0.22709619], 0.5151460152025).lifted(0.0000090152025),
    item(K::FURNITURE_COUNTER_PRESS, "Manual citrus press", "prop_am_juicer_manual_01a", [-0.09116025, -0.091089584, 0.09116025, 0.09123158], 0.15931618),
    item(K::FURNITURE_COUNTER_MUGS, "Six coffee mugs", "prop_am_cup_mug_stack_01a", [-0.083008, -0.14057696, 0.21902531, 0.14047377], 0.1105608012).lifted(0.0008546412),
    item(K::FURNITURE_COUNTER_ROLL, "Paper towel roll", "prop_am_kitchen_roll_02a", [-0.05635364, -0.055797644, 0.05529764, 0.056152], 0.278809),
    // Table for two
    item(K::FURNITURE_PAIR_TABLE, "Two-seat dining table", "prop_am_table_dining_02b", [-0.91918224, -0.91713953, 0.9181803, 0.9202235], 0.768314622).lifted(0.018313492),
    item(K::FURNITURE_PAIR_CHAIR, "Wood dining chair", "prop_am_chair_wood_17a", [-0.30471852, -0.2905627, 0.2972881, 0.3823575], 0.815788283556).lifted(0.000072583556),
    item(K::FURNITURE_PAIR_SERVING_TRAY, "Wood serving tray", "prop_am_tray_wood_01a", [-0.268627, -0.17745501, 0.268627, 0.17850001], 0.05098934),
    item(K::FURNITURE_PAIR_BOWLS, "Nesting bowls", "prop_am_bowl_stack_01a", [-0.1025, -0.10271231, 0.1025, 0.10243831], 0.10848977).lifted(0.000977),
    item(K::FURNITURE_PAIR_CADDY, "Condiment caddy", "prop_am_caddy_condiment_02a", [-0.07672796, -0.040000007, 0.07672596, 0.040000007], 0.195312),
    item(K::FURNITURE_PAIR_CANDLE, "Dinner candle", "prop_am_candle_03a", [-0.04184572, -0.041874725, 0.04177172, 0.041742723], 0.11537189),
    // Home theater
    item(K::FURNITURE_THEATER_CABINET, "Rolling media drawers", "prop_am_cabinet_drawers_04a", [-0.20167938, -0.283203, 0.194336, 0.25999475], 0.653955803).lifted(0.004053803),
    item(K::FURNITURE_THEATER_TV, "Retro antenna TV", "prop_am_tv_07a", [-0.264137, -0.18395601, 0.264137, 0.182092], 0.63899894).lifted(0.000632),
    item(K::FURNITURE_THEATER_SPEAKER, "Tower speaker", "prop_am_speaker_03a", [-0.18771684, -0.237305, 0.18771684, 0.23261316], 2.15869),
    item(K::FURNITURE_THEATER_DVD_PLAYER, "DVD player", "prop_am_dvd_player_01a", [-0.2047512, -0.16363119, 0.20474887, 0.17436887], 0.06524119507).lifted(0.00030019507),
    item(K::FURNITURE_THEATER_DVD_ROW, "DVD collection", "prop_am_dvd_row_02a", [-0.105469, -0.068359, 0.109492995, 0.068359], 0.192871),
    item(K::FURNITURE_THEATER_SEAT, "Cushioned movie chair", "prop_am_chair_arm_08a", [-0.4558202, -0.82686937, 0.45557618, 0.0419389], 0.94206375),
    // Meal prep
    item(K::FURNITURE_PREP_BOARD, "Cutting board", "prop_am_chopping_board_02a", [-0.220215, -0.16077204, 0.220215, 0.16077204], 0.048132002),
    item(K::FURNITURE_PREP_BLOCK, "Kitchen knife block", "prop_am_knife_block_01a", [-0.06562895, -0.15062931, 0.06562895, 0.201172], 0.44610276).lifted(0.08732486),
    item(K::FURNITURE_PREP_HERB_JAR, "Herb jar", "prop_am_jar_herb_01a", [-0.11421776, -0.11421777, 0.11421776, 0.11421777], 0.232422),
    item(K::FURNITURE_PREP_PAN, "Frying pan", "prop_am_pan_01a", [-0.27594185, -0.17593987, 0.26146954, 0.17593987], 0.114131056),
    item(K::FURNITURE_PREP_PLATES, "Dinner plate stack", "prop_am_plate_stack_01a", [-0.20223492, -0.20192996, 0.20162493, 0.20192996], 0.105349078308).lifted(0.000031538308),
    item(K::FURNITURE_PREP_HOLDER, "Cooking utensil crock", "prop_am_utensils_holder_01a", [-0.12668326, -0.09035151, 0.093906924, 0.09876908], 0.358311657054).lifted(0.000036627054),
    // Closet storage
    item(K::FURNITURE_CLOSET_DRAWERS, "Bedroom chest of drawers", "prop_am_drawers_unit_02a", [-0.551001, -0.52002, 0.5507116, 0.004843], 0.905762),
    item(K::FURNITURE_CLOSET_HAMPER, "Clothes hamper", "prop_am_laundrybasket_02a", [-0.2251688, -0.2144885, 0.22273433, 0.21449056], 0.6596543806).lifted(0.0009934306),
    item(K::FURNITURE_CLOSET_TUB, "Closet organizer tray", "prop_am_storage_tub_03a", [-0.21229969, -0.15964888, 0.21239968, 0.16028489], 0.0864592204).lifted(0.0031356104),
    item(K::FURNITURE_CLOSET_SHOES, "Shoe box", "prop_am_shoe_box_generic_01a", [-0.11209311, -0.1666708, 0.11209311, 0.1666708], 0.12072388),
    item(K::FURNITURE_CLOSET_CHAIR, "Dressing chair", "prop_am_chair_modern_09a", [-0.4144795, -0.37926883, 0.4404109, 0.5477532], 0.9994461309).lifted(0.0029063309),
    // Jam session
    item(K::FURNITURE_JAM_STOOL, "Practice stool", "prop_am_chair_stool_08a", [-0.25249916, -0.2724113, 0.25247973, 0.20680875], 0.461066213).lifted(0.010871213),
    item(K::FURNITURE_JAM_ACOUSTIC, "Acoustic guitar", "prop_am_guitar_acoustic_01a", [-0.22233886, -0.0669, 0.22234565, 0.083702244], 1.167592).lifted(0.003092),
    item(K::FURNITURE_JAM_MIC, "Recording microphone", "prop_am_mic_recording_01a", [-0.30272084, -0.48420006, 0.29946926, 0.29364857], 1.681680468).lifted(0.003913168),
    item(K::FURNITURE_JAM_KEYS, "Practice keyboard", "prop_am_piano_keyboard_02a", [-0.72085047, -0.190003, 0.720851, 0.190001], 1.1768453724).lifted(0.0077773724),
    // Backstage
    item(K::FURNITURE_CLOSET_BAG, "Garment bag", "prop_am_luggage_garment_01a", [-0.311035, -0.060547, 0.30920434, 0.061035], 1.061528).lifted(1.03809),
    item(K::FURNITURE_JAM_ELECTRIC, "Electric guitar", "prop_am_guitar_electric_02a", [-0.15855739, -0.056185514, 0.16277245, 0.0670895], 0.98802386).lifted(0.492267),
    item(K::FURNITURE_JAM_PHONES, "Practice headphones", "prop_am_headphones_01a", [-0.10770966, -0.059255894, 0.10817257, 0.059075896], 0.209639374).lifted(0.112300284),
    // Fan lounge
    item(K::FURNITURE_FAN_SEAT, "Courtside armchair", "prop_am_chair_arm_06a", [-0.41231734, -0.738281, 0.41217178, 0.032423675], 1.0260623983).lifted(0.0076242983),
    item(K::FURNITURE_FAN_TABLE, "Trophy console", "prop_am_table_console_05a", [-0.8089126, -0.2827878, 0.80902445, 0.28278822], 0.80562547).lifted(0.00543347),
    item(K::FURNITURE_FAN_GOLF, "Golf bag", "prop_am_golf_bag_01a", [-0.23476085, -0.181152, 0.21379885, 0.24779986], 0.99250877395).lifted(0.00091302395),
    item(K::FURNITURE_FAN_HOOPS, "Empty display case", "prop_am_orn_basketball_signed_01a", [-0.152832, -0.152832, 0.152832, 0.152832], 0.30566425425106).lifted(0.00000025425106),
    item(K::FURNITURE_FAN_FOOTBALL, "Signed football", "prop_am_orn_football_signed_01a", [-0.162061, -0.13502425, 0.165431, 0.13740224], 0.272423698).lifted(0.010549858),
    item(K::FURNITURE_FAN_PRIZE, "Championship trophy", "prop_am_trophy_generic_03a", [-0.08438467, -0.078045644, 0.08438467, 0.078045644], 0.53613339860606).lifted(0.00000039860606),
    // Guest bath
    item(K::FURNITURE_BATH_PERCH, "Bathroom stool", "prop_am_chair_stool_11a", [-0.31359926, -0.31338733, 0.31757328, 0.31778532], 0.755859),
    item(K::FURNITURE_BATH_ROLL, "Rolled bath towel", "prop_am_towel_roll_01a", [-0.116699, -0.34905517, 0.116699, 0.374512], 0.210581).lifted(0.001465),
    item(K::FURNITURE_BATH_TISSUE, "Tissue box", "prop_am_tissue_box_02a", [-0.072754, -0.07237731, 0.072266, 0.071777], 0.175293),
    item(K::FURNITURE_BATH_PUMP, "Hand soap bottle", "prop_am_soap_bottle_02a", [-0.040817287, -0.06260635, 0.040817287, 0.040027108], 0.20287599915).lifted(-0.00032401085),
    item(K::FURNITURE_BATH_TOILETRIES, "Guest toiletries", "prop_am_toiletries_row_01a", [-0.53960454, -0.14751783, 0.5786918, 0.10878241], 0.248946887).lifted(0.006813027),
    item(K::FURNITURE_BATH_PAPER, "Spare toilet rolls", "prop_am_toiletroll_pack_01a", [-0.110352, -0.05590247, 0.106445, 0.055631895], 0.2229848701).lifted(0.0009588301),
];

const fn at(kind: u16, x: f32, y: f32, heading: f32) -> Placement {
    Placement {
        kind,
        x,
        y,
        heading,
    }
}

// Stable IDs for the originally furnished mansion, including the terraces.
pub(crate) const DEFAULTS: &[Placement] = &[
    // Northwest bedroom
    at(12, -6.20, 6.65, 0.),
    at(7, -8.05, 6.22, 0.),
    at(7, -4.35, 6.22, 0.),
    at(16, -6.20, 2.39, 0.),
    // South lounges
    at(0, -6.10, -0.67, 0.),
    at(0, -6.10, -6.63, 180.),
    at(3, -6.10, -2.38, 0.),
    at(1, 6.10, -1.05, 0.),
    at(4, 6.10, -2.63, 0.),
    at(10, 3.55, -6.27, 0.),
    at(10, -3.44, -6.27, 0.),
    // North salon, clear of the vault and the pergola post
    at(1, 5.65, 6.10, 0.),
    at(1, 8.69, 3.48, 270.),
    at(5, 7.03, 3.88, 0.),
    at(10, 3.72, 3.95, 90.),
    // Terrace and spa
    at(18, -12.48, 1.22, 0.),
    at(4, -12.48, 2.59, 0.),
    at(18, -12.48, 3.96, 0.),
    at(19, 12.47, 2.42, 0.),
];

fn definition(kind: u16) -> Option<&'static Item> {
    CATALOG.get(usize::from(kind))
}

pub(crate) fn price(kind: u16) -> u32 {
    definition(kind).map_or(0, |item| shopconfig::money(item.key))
}

pub(crate) fn height(kind: u16) -> f32 {
    definition(kind).map_or(f32::INFINITY, |item| item.height)
}

pub(crate) fn fits_height(kind: u16, available: f32) -> bool {
    available.is_finite() && height(kind) <= available
}

// A single side table is kind 6. Only the grouped version supplies a lamp.
// Match room fixtures without hashing the whole catalog on each room update.
pub(crate) fn kind_of(model: u64) -> Option<u16> {
    static MODELS: std::sync::OnceLock<[u64; CATALOG.len()]> = std::sync::OnceLock::new();
    MODELS
        .get_or_init(|| std::array::from_fn(|i| super::mm3(CATALOG[i].model)))
        .iter()
        .position(|&key| key == model)
        .map(|i| i as u16)
}

pub(crate) fn slots(plan: &[Placement]) -> usize {
    plan.iter()
        .map(|p| definition(p.kind).map_or(0, Item::slots))
        .sum()
}

pub(crate) fn pieces(plan: &[Placement]) -> Vec<(&'static str, [f32; 3], f32)> {
    let mut out = Vec::with_capacity(slots(plan));
    for &p in plan {
        let Some(item) = definition(p.kind) else {
            continue;
        };
        out.push((item.model, [p.x, p.y, item.lift], p.heading));
        if let Some((model, depth, z)) = item.atop {
            // The TV stand's pivot is at its rear edge. Keep the screen
            // centered over the shelf at every saved orientation.
            let (sin, cos) = p.heading.to_radians().sin_cos();
            out.push((model, [p.x - sin * depth, p.y + cos * depth, z], p.heading));
        }
    }
    out
}

pub(crate) fn contains([x, y, z]: [f32; 3]) -> bool {
    (x - ORIGIN[0]).abs() <= HALF_WIDTH
        && (y - ORIGIN[1]).abs() <= HALF_DEPTH
        && (-0.1..=2.2).contains(&(z - ORIGIN[2]))
}

type Point = [f32; 2];

#[derive(Clone, Copy)]
struct Rect {
    centre: Point,
    axes: [Point; 2],
    half: Point,
}

fn dot(a: Point, b: Point) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}

impl Rect {
    fn aligned([left, bottom, right, top]: [f32; 4]) -> Self {
        Self {
            centre: [(left + right) * 0.5, (bottom + top) * 0.5],
            axes: [[1., 0.], [0., 1.]],
            half: [(right - left) * 0.5, (top - bottom) * 0.5],
        }
    }

    fn placed(p: Placement) -> Option<Self> {
        if !p.x.is_finite() || !p.y.is_finite() || !p.heading.is_finite() {
            return None;
        }
        let mut r = Self::aligned(definition(p.kind)?.bounds);
        let (s, c) = p.heading.to_radians().sin_cos();
        let [x, y] = r.centre;
        r.centre = [p.x + c * x - s * y, p.y + s * x + c * y];
        r.axes = [[c, s], [-s, c]];
        Some(r)
    }

    fn corners(self) -> [Point; 4] {
        let [w, h] = self.half;
        [[-w, -h], [w, -h], [w, h], [-w, h]].map(|[x, y]| {
            std::array::from_fn(|i| self.centre[i] + x * self.axes[0][i] + y * self.axes[1][i])
        })
    }

    fn radius(self, axis: Point) -> f32 {
        self.half[0] * dot(self.axes[0], axis).abs() + self.half[1] * dot(self.axes[1], axis).abs()
    }

    // Separating axes avoid false hits at the corners of tilted furniture.
    fn intersects(self, other: Self) -> bool {
        let delta = [
            other.centre[0] - self.centre[0],
            other.centre[1] - self.centre[1],
        ];
        self.axes
            .into_iter()
            .chain(other.axes)
            .all(|axis| dot(delta, axis).abs() < self.radius(axis) + other.radius(axis) + 0.04)
    }
}

pub(crate) fn footprint(item: Placement) -> [[f32; 2]; 4] {
    Rect::placed(item).map_or([[0.; 2]; 4], Rect::corners)
}

pub(crate) fn overlaps(a: Placement, b: Placement) -> bool {
    match (Rect::placed(a), Rect::placed(b)) {
        (Some(a), Some(b)) => a.intersects(b),
        _ => true,
    }
}

pub(crate) fn blocks_player(item: Placement, world: [f32; 3]) -> bool {
    // Rugs can be laid at the player's feet.
    if height(item.kind) < 0.05 {
        return false;
    }
    let x = world[0] - ORIGIN[0];
    let y = world[1] - ORIGIN[1];
    let player = Rect::aligned([x - 0.34, y - 0.34, x + 0.34, y + 0.34]);
    Rect::placed(item).is_none_or(|r| r.intersects(player))
}

// Protected even with all stock furnishings in storage. These rectangles
// cover the glass, through routes and the largest vault configuration.
const RESERVED: &[[f32; 4]] = &[
    // Front and rear doors, stairs and courier route
    [-1.35, -8.33, 1.35, 8.33],
    [-2.25, -8.33, 2.25, -7.35],
    // Keep both terrace exits connected to the hall
    [-15.54, -4.85, 15.54, -3.97],
    [-10.58, -4.94, -9.12, -2.46],
    [9.12, -4.94, 10.58, -2.46],
    // Glass shell (the exits above cover the gaps in the side walls)
    [-9.87, -7.48, 9.87, -7.39],
    [-9.87, 7.39, 9.87, 7.48],
    [-9.87, -7.40, -9.78, 7.40],
    [9.78, -7.40, 9.87, 7.40],
    // Bedroom partitions
    [-9.87, -0.04, -2.46, 0.04],
    [-2.54, 2.46, -2.46, 7.40],
    // Vault, asymmetric frame and open door, even before purchase
    [-3.00, 1.11, 3.00, 7.41],
    [0.00, 1.10, 4.96, 1.95],
    [0.77, 0.27, 4.01, 1.25],
    // Bedroom approach, salon passage and approach to the outdoor gym
    [-4.20, 0.04, -1.25, 1.10],
    [-4.15, -3.97, -3.05, 0.00],
    [8.32, -3.95, 9.53, 1.33],
    [-15.54, -8.33, -13.90, -4.60],
];

fn hits_post(rect: Rect) -> bool {
    // Six column lines at both edges and seams of the five pergola bays.
    for x in [-10.13, -6.078, -2.026, 2.026, 6.078, 10.13] {
        for y in [-7.56, -3.78, 0., 3.78, 7.56] {
            if rect.intersects(Rect::aligned([x - 0.20, y - 0.20, x + 0.20, y + 0.20])) {
                return true;
            }
        }
    }
    false
}

/// Pass the active furnishings without the one currently being moved.
pub(crate) fn check(item: Placement, others: &[Placement]) -> Result<(), &'static str> {
    let rect = Rect::placed(item).ok_or("Choose a valid item and position.")?;
    if rect
        .corners()
        .into_iter()
        .any(|[x, y]| x.abs() > HALF_WIDTH - 0.10 || y.abs() > HALF_DEPTH - 0.10)
    {
        return Err("Keep the whole item on the mansion floor.");
    }
    if RESERVED
        .iter()
        .any(|&bounds| rect.intersects(Rect::aligned(bounds)))
        || hits_post(rect)
    {
        return Err("Keep walls, walkways and the vault clear.");
    }
    if others.iter().any(|&other| overlaps(item, other)) {
        return Err("Move clear of other furniture.");
    }
    if slots(others) + slots(&[item]) > MAX_SLOTS {
        return Err("Store some furniture to make room.");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_fit_the_finished_mansion_and_full_island_budget() {
        assert_eq!(DEFAULTS.len(), 19);
        assert_eq!(slots(DEFAULTS), MAX_SLOTS);
        assert_eq!(pieces(DEFAULTS).len(), MAX_SLOTS);
        for (i, &p) in DEFAULTS.iter().enumerate() {
            let mut others = DEFAULTS.to_vec();
            others.remove(i);
            assert_eq!(check(p, &others), Ok(()), "group {i} {p:?}");
        }
        let tv = at(9, 12., -1., 0.);
        assert!(check(tv, DEFAULTS).is_err());
        // One chair or table only frees one slot. A lamp group frees two.
        let mut one_free = DEFAULTS.to_vec();
        one_free.remove(0);
        assert!(check(tv, &one_free).is_err());
        one_free.remove(0);
        assert_eq!(check(tv, &one_free), Ok(()));
    }

    #[test]
    fn grouped_accessories_keep_their_support_and_heading() {
        for (kind, model, depth, z) in [
            (7, "prop_am_light_table_01a", 0., 0.755),
            (9, "prop_am_tv_04a", -0.30, 0.806),
        ] {
            let item = at(kind, -3.5, 6.5, 115.);
            let parts = pieces(&[item]);
            assert_eq!(parts.len(), 2);
            assert_eq!(parts[0].1, [-3.5, 6.5, 0.]);
            assert_eq!(parts[1].0, model);
            assert_eq!(parts[1].2, 115.);
            assert_eq!(parts[1].1[2], z);
            let (sin, cos) = 115_f32.to_radians().sin_cos();
            let [x, y, _] = parts[1].1;
            let (dx, dy) = (x + 3.5, y - 6.5);
            assert!((dx * cos + dy * sin).abs() < 1e-5);
            assert!((dy * cos - dx * sin - depth).abs() < 1e-5);
            assert!(!fits_height(kind, z));
            assert!(fits_height(kind, height(kind)));
        }
        assert_eq!(
            kind_of(super::super::mm3("prop_am_table_side_02a")),
            Some(6)
        );
        assert!(kind_of(super::super::mm3("prop_am_light_table_01a")).is_none());
    }

    #[test]
    fn protect_doors_posts_glass_vault_gym_and_edges() {
        for (x, y) in [
            (0., -7.5),
            (0., 7.5),
            (-9.86, -3.5),
            (9.86, -3.5),
            (2.026, 0.),
            (6.078, 3.78),
            (-6., 0.),
            (9.82, 3.),
            (2., 5.),
            (4.5, 1.5),
            (3.75, 0.55),
            (-3., 0.8),
            (-15., -6.),
        ] {
            assert!(
                check(at(11, x, y, 0.), &[]).is_err(),
                "should reserve {x}, {y}"
            );
        }
        let world = [ORIGIN[0] + 15., ORIGIN[1], ORIGIN[2] + 1.];
        assert!(contains(world));
        assert!(check(at(0, 15., 0., 30.), &[]).is_err());
        assert!(!contains([ORIGIN[0] + 16., world[1], world[2]]));
        assert!(!contains([world[0], world[1], ORIGIN[2] - 1.]));
        for kind in 0..CATALOG.len() {
            assert_eq!(check(at(kind as u16, 12.5, 2.7, 0.), &[]), Ok(()));
        }
    }

    #[test]
    fn turn_around_the_model_pivot_and_test_between_rotated_edges() {
        let bed = at(12, 0., 0., 90.);
        let points = footprint(bed);
        assert!((points[0][0] - 2.44).abs() < 0.001);
        assert!((points[0][1] + 1.32).abs() < 0.001);
        let player = [ORIGIN[0] + 2., ORIGIN[1], ORIGIN[2] + 1.];
        assert!(blocks_player(bed, player));
        assert!(!blocks_player(at(12, 0., 0., 0.), player));
        assert!(!blocks_player(at(16, 2., 0., 0.), player));
        let table = at(4, 0., 0., 45.);
        // Parallel table corners overlap in world X and Y only.
        assert!(!overlaps(table, at(4, 0.5, -0.5, 45.)));
        let crossing = at(4, 0.5, -0.5, -45.);
        assert!(overlaps(table, crossing));
        assert!(overlaps(crossing, table));
        assert!(check(at(u16::MAX, 12., 1., 0.), &[]).is_err());
        assert!(check(at(0, f32::NAN, 1., 0.), &[]).is_err());
        assert!(check(at(0, 12., 1., f32::INFINITY), &[]).is_err());
        assert!(!fits_height(u16::MAX, 3.));
    }

    #[test]
    fn catalog_models_round_trip_to_their_saved_kinds() {
        let mut models = std::collections::HashSet::new();
        for (index, item) in CATALOG.iter().enumerate() {
            let key = super::super::mm3(item.model);
            // The original bedside lamp is sold with a matching side table.
            if index != 7 {
                assert!(
                    models.insert(key),
                    "duplicate furniture model {}",
                    item.model
                );
            }
            assert_eq!(kind_of(key), Some(if index == 7 { 6 } else { index as u16 }));
            let [left, bottom, right, top] = item.bounds();
            assert!(left < right && bottom < top && item.height > 0.);
            let pose = at(index as u16, 0., 0., 0.);
            let parts = pieces(&[pose]);
            assert_eq!(parts.len(), item.slots());
            assert_eq!(parts[0].0, item.model);
        }
    }

    #[test]
    fn each_catalog_item_has_one_independent_price_with_legacy_defaults() {
        let old = shopconfig::parse("[staff]\nbutler = 1\n");
        let mut ini = String::from("[furniture]\n");
        assert!((100..=1024).contains(&CATALOG.len()));
        assert_eq!(
            shopconfig::TABLE
                .iter()
                .filter(|row| row.section == "furniture")
                .count(),
            CATALOG.len()
        );
        for (i, item) in CATALOG.iter().enumerate() {
            let row = &shopconfig::TABLE[item.key as usize];
            assert_eq!(row.section, "furniture");
            assert_eq!(old.values[item.key as usize], row.default);
            assert!(!CATALOG[..i].iter().any(|other| other.name == item.name));
            ini.push_str(&format!("{} = {i}\n", row.key));
        }
        let custom = shopconfig::parse(&ini);
        assert!(custom.faults.is_empty());
        for (i, item) in CATALOG.iter().enumerate() {
            assert_eq!(custom.values[item.key as usize], i as f64);
        }
    }
}
