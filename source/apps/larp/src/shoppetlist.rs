//! Indices are saved per home. Append new species without reordering existing entries.
//! The first four match the original fixture bits 23 through 26.

use crate::shopconfig::K;

#[derive(Clone, Copy, Debug)]
pub(super) struct Species {
    pub name: &'static str,
    pub model: &'static str,
    pub about: &'static str,
    pub price: K,
    pub group: &'static str,
    /// Perch, small mammal, dog, small reptile, or large floor space.
    pub slot: usize,
    /// Includes other animals that need predator precautions, regardless of their tab.
    pub predator: bool,
}

pub(super) const SPECIES: [Species; 53] = [
    Species { // 0
        name: "Blue-and-yellow macaw", model: "crb_parrot_macawblueyellow_m_00", price: K::MACAW,
        group: "Birds", slot: 0, predator: false, about: "We recommend taking business calls in another room.",
    },
    Species { // 1
        name: "Rescue cat", model: "crm_cat_feral_m_00", price: K::CAT,
        group: "Cats", slot: 1, predator: false, about: "The deed remains in your name as a courtesy.",
    },
    Species { // 2
        name: "Labrador", model: "crm_dog_retrieverlabrador_m_00", price: K::DOG,
        group: "Dogs", slot: 2, predator: false, about: "A warm welcome, regardless of the hour.",
    },
    Species { // 3
        name: "Green iguana", model: "crr_iguana_green_m_00", price: K::IGUANA,
        group: "Reptiles", slot: 3, predator: false, about: "An excellent listener with very little to declare.",
    },
    Species { // 4
        name: "Bengal tiger", model: "crm_tiger_bengal_m_00", price: K::PET_BENGAL_TIGER,
        group: "Predators", slot: 4, predator: true, about: "Our largest cat. The scratching post is now a structural expense.",
    },
    Species { // 5
        name: "Black panther", model: "crm_panther_black_m_00", price: K::PET_BLACK_PANTHER,
        group: "Predators", slot: 4, predator: true, about: "Black tie for the living room. Black fur for the white sofa.",
    },
    Species { // 6
        name: "Florida panther", model: "crm_panther_florida_m_00", price: K::PET_FLORIDA_PANTHER,
        group: "Predators", slot: 4, predator: true, about: "A local celebrity who appreciates a private address.",
    },
    Species { // 7
        name: "Bobcat", model: "crm_bobcat_florida_m_00", price: K::PET_BOBCAT,
        group: "Predators", slot: 4, predator: true, about: "For clients who read the cat policy very carefully.",
    },
    Species { // 8
        name: "Black bear", model: "crm_bear_blackamerican_m_00", price: K::PET_BLACK_BEAR,
        group: "Predators", slot: 4, predator: true, about: "Excellent company until the pantry inventory comes due.",
    },
    Species { // 9
        name: "Polar bear", model: "crm_bear_polar_f_00", price: K::PET_POLAR_BEAR,
        group: "Predators", slot: 4, predator: true, about: "A compelling reason to upgrade the air conditioning.",
    },
    Species { // 10
        name: "Coyote", model: "crm_coyote_m_00", price: K::PET_COYOTE,
        group: "Predators", slot: 4, predator: true, about: "Our most independent client in the canine division.",
    },
    Species { // 11
        name: "Rare golden fox", model: "crm_fox_raregolden_m_00", price: K::PET_GOLDEN_FOX,
        group: "Predators", slot: 4, predator: true, about: "The only gold in our catalog that sheds.",
    },
    Species { // 12
        name: "Two-headed alligator", model: "crr_alligator_twohead_m_00", price: K::PET_TWO_HEADED_ALLIGATOR,
        group: "Predators", slot: 4, predator: true, about: "Two opinions on dinner. A single line on the invoice.",
    },
    Species { // 13
        name: "American alligator", model: "crr_alligator_american_m_00", price: K::PET_ALLIGATOR,
        group: "Predators", slot: 4, predator: true, about: "The neighborhood association has requested a meeting.",
    },
    Species { // 14
        name: "American crocodile", model: "crr_crocodile_american_m_00", price: K::PET_CROCODILE,
        group: "Predators", slot: 4, predator: true, about: "A smile worthy of a waterfront listing.",
    },
    Species { // 15
        name: "Spectacled caiman", model: "crr_caiman_spectacled_m_00", price: K::PET_CAIMAN,
        group: "Predators", slot: 4, predator: true, about: "For collectors who prefer their crocodilians compact.",
    },
    Species { // 16
        name: "Burmese python", model: "crr_snake_pythonburmese_m_00", price: K::PET_BURMESE_PYTHON,
        group: "Predators", slot: 4, predator: true, about: "Length quoted in feet. Delivery quoted in coils.",
    },
    Species { // 17
        name: "Corn snake", model: "crr_snake_corn_m_00", price: K::PET_CORN_SNAKE,
        group: "Reptiles", slot: 3, predator: true, about: "The easiest way to add a splash of orange to the room.",
    },
    Species { // 18
        name: "King snake", model: "crr_snake_kingflorida_m_00", price: K::PET_KING_SNAKE,
        group: "Reptiles", slot: 3, predator: true, about: "Royalty with remarkably little luggage.",
    },
    Species { // 19
        name: "Snapping turtle", model: "crr_turtle_snappingflorida_m_00", price: K::PET_SNAPPING_TURTLE,
        group: "Reptiles", slot: 3, predator: true, about: "An old soul with a firm position on personal space.",
    },
    Species { // 20
        name: "Red iguana", model: "crr_iguana_rarered_m_00", price: K::PET_RED_IGUANA,
        group: "Reptiles", slot: 3, predator: false, about: "Our sunniest client in a limited color.",
    },
    Species { // 21
        name: "Bedazzled tortoise", model: "crr_tortoise_bedazzled_m_00", price: K::PET_BEDAZZLED_TORTOISE,
        group: "Reptiles", slot: 3, predator: false, about: "The jewelry department is still looking for this one.",
    },
    Species { // 22
        name: "German shepherd", model: "crm_dog_shepherdgerman_m_00", price: K::PET_GERMAN_SHEPHERD,
        group: "Dogs", slot: 2, predator: false, about: "Always the first to know the mail has arrived.",
    },
    Species { // 23
        name: "Rottweiler", model: "crm_dog_rottweiler_m_00", price: K::PET_ROTTWEILER,
        group: "Dogs", slot: 2, predator: false, about: "A generous lap dog by its own assessment.",
    },
    Species { // 24
        name: "Doberman", model: "crm_dog_pinscherdoberman_m_00", price: K::PET_DOBERMAN,
        group: "Dogs", slot: 2, predator: false, about: "Impeccable posture, even on a day off.",
    },
    Species { // 25
        name: "Pit bull", model: "crm_dog_terrierbullpitamerican_m_00", price: K::PET_PIT_BULL,
        group: "Dogs", slot: 2, predator: false, about: "A broad smile and a serious appetite for attention.",
    },
    Species { // 26
        name: "French bulldog", model: "crm_dog_bulldogfrench_m_00", price: K::PET_FRENCH_BULLDOG,
        group: "Dogs", slot: 2, predator: false, about: "Small enough for a studio. Snores like a tenant upstairs.",
    },
    Species { // 27
        name: "Boxer", model: "crm_dog_boxer_m_00", price: K::PET_BOXER,
        group: "Dogs", slot: 2, predator: false, about: "Formal expression. Entirely informal manners.",
    },
    Species { // 28
        name: "Chihuahua", model: "crm_dog_chihuahua_m_00", price: K::PET_CHIHUAHUA,
        group: "Dogs", slot: 2, predator: false, about: "A management position in a very small package.",
    },
    Species { // 29
        name: "Dachshund", model: "crm_dog_dachshund_m_00", price: K::PET_DACHSHUND,
        group: "Dogs", slot: 2, predator: false, about: "Twice the usual dog per inch of height.",
    },
    Species { // 30
        name: "Border collie", model: "crm_dog_collieborder_m_00", price: K::PET_BORDER_COLLIE,
        group: "Dogs", slot: 2, predator: false, about: "Already has a better plan for the furniture.",
    },
    Species { // 31
        name: "Australian shepherd", model: "crm_dog_shepherdaustralian_m_00", price: K::PET_AUSTRALIAN_SHEPHERD,
        group: "Dogs", slot: 2, predator: false, about: "Keeps an accurate head count at family dinners.",
    },
    Species { // 32
        name: "Belgian Malinois", model: "crm_dog_malinoisbelgian_m_00", price: K::PET_BELGIAN_MALINOIS,
        group: "Dogs", slot: 2, predator: false, about: "An early riser with strong opinions about your schedule.",
    },
    Species { // 33
        name: "Poodle", model: "crm_dog_poodlestandard_m_00", price: K::PET_POODLE,
        group: "Dogs", slot: 2, predator: false, about: "A regular appointment at the salon is customary.",
    },
    Species { // 34
        name: "Yorkshire terrier", model: "crm_dog_terrieryorkshire_m_00", price: K::PET_YORKSHIRE_TERRIER,
        group: "Dogs", slot: 2, predator: false, about: "A full social calendar in a carry-on size.",
    },
    Species { // 35
        name: "Maltese", model: "crm_dog_maltese_m_00", price: K::PET_MALTESE,
        group: "Dogs", slot: 2, predator: false, about: "Your black trousers will remember every visit.",
    },
    Species { // 36
        name: "American shorthair", model: "crm_cat_shorthairamerican_m_00", price: K::PET_AMERICAN_SHORTHAIR,
        group: "Cats", slot: 1, predator: false, about: "Our furniture inspector works entirely on its own schedule.",
    },
    Species { // 37
        name: "Scarlet macaw", model: "crb_parrot_macawscarlet_m_00", price: K::PET_SCARLET_MACAW,
        group: "Birds", slot: 0, predator: false, about: "A splash of red and a running commentary.",
    },
    Species { // 38
        name: "Cockatoo", model: "crb_cockatoo_crestedyellow_m_00", price: K::PET_COCKATOO,
        group: "Birds", slot: 0, predator: false, about: "Our staff tries to match that enthusiasm every morning.",
    },
    Species { // 39
        name: "Amazon parrot", model: "crb_parrot_amazonredcrowned_m_00", price: K::PET_AMAZON_PARROT,
        group: "Birds", slot: 0, predator: false, about: "Choose your words carefully around the new tenant.",
    },
    Species { // 40
        name: "Parakeet", model: "crb_parakeet_monk_m_00", price: K::PET_PARAKEET,
        group: "Birds", slot: 0, predator: false, about: "A modest investment in lively conversation.",
    },
    Species { // 41
        name: "Capuchin monkey", model: "crm_monkey_capuchinwhiteheaded_m_00", price: K::PET_CAPUCHIN,
        group: "Exotics", slot: 1, predator: true, about: "Kindly check your pockets before filing a missing item report.",
    },
    Species { // 42
        name: "Chimpanzee", model: "crm_chimpanzee_western_m_00", price: K::PET_CHIMPANZEE,
        group: "Exotics", slot: 4, predator: true, about: "A distinguished guest with no interest in table manners.",
    },
    Species { // 43
        name: "Rhesus monkey", model: "crm_macaque_rhesus_m_00", price: K::PET_RHESUS_MONKEY,
        group: "Exotics", slot: 4, predator: true, about: "Your snack budget is now a shared account.",
    },
    Species { // 44
        name: "Peacock", model: "crb_peafowl_indian_m_00", price: K::PET_PEACOCK,
        group: "Birds", slot: 4, predator: false, about: "At last, someone in the house who dresses for dinner.",
    },
    Species { // 45
        name: "Flamingo", model: "crb_flamingo_american_m_00", price: K::PET_FLAMINGO,
        group: "Birds", slot: 4, predator: false, about: "A local classic, now available without the plastic lawn stake.",
    },
    Species { // 46
        name: "Barn owl", model: "crb_owl_barnamerican_m_00", price: K::PET_BARN_OWL,
        group: "Birds", slot: 0, predator: true, about: "A discreet companion for clients who keep late hours.",
    },
    Species { // 47
        name: "Bald eagle", model: "crb_eagle_bald_m_00", price: K::PET_BALD_EAGLE,
        group: "Birds", slot: 0, predator: true, about: "A stately profile for your next family portrait.",
    },
    Species { // 48
        name: "River otter", model: "crm_otter_riveramericannorth_m_00", price: K::PET_RIVER_OTTER,
        group: "Exotics", slot: 1, predator: true, about: "Consider the good towels spoken for.",
    },
    Species { // 49
        name: "Raccoon", model: "crm_raccoon_northern_m_00", price: K::PET_RACCOON,
        group: "Exotics", slot: 1, predator: true, about: "A hands-on consultant for your waste management needs.",
    },
    Species { // 50
        name: "Red fox", model: "crm_fox_redamerican_m_00", price: K::PET_RED_FOX,
        group: "Exotics", slot: 4, predator: true, about: "A fine coat and an excellent poker face.",
    },
    Species { // 51
        name: "Armadillo", model: "crm_armadillo_ninebanded_m_00", price: K::PET_ARMADILLO,
        group: "Exotics", slot: 1, predator: false, about: "Comes with its own luggage.",
    },
    Species { // 52
        name: "Rabbit", model: "crm_rabbit_cottontaileastern_m_00", price: K::PET_RABBIT,
        group: "Exotics", slot: 1, predator: false, about: "A soft spot in a hard property market.",
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn pet_ids_have_distinct_models_and_editable_prices() {
        let mut models = BTreeSet::new();
        let mut price_keys = BTreeSet::new();
        for (id, animal) in SPECIES.iter().enumerate() {
            assert!(models.insert(animal.model), "duplicate pet model at {id}");
            assert!(animal.slot < 5 && !animal.name.is_empty() && !animal.about.is_empty());
            let price = &crate::shopconfig::TABLE[animal.price as usize];
            assert_eq!(price.section, "pets");
            assert!(price_keys.insert(price.key), "duplicate pet price at {id}");
            if animal.group == "Predators" {
                assert!(animal.predator, "missing precautions for {}", animal.name);
            }
        }
        assert_eq!(SPECIES[..4].iter().map(|s| s.price).collect::<Vec<_>>(), [K::MACAW, K::CAT, K::DOG, K::IGUANA]);
        assert_eq!(SPECIES.iter().filter(|s| matches!(s.group, "Cats" | "Dogs")).count(), 17);
    }
}
