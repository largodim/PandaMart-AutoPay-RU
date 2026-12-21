//! PandaMart's sales lines, in the voice the owner chose on 2026-12-13
//! ("private broker"): a discreet luxury broker for criminals, dry, deadpan
//! and polite. One line goes before an item's own text on its page; the
//! item's text after it keeps saying plainly what the item does and what to
//! press. A line claims nothing the mod does not do.

/// The sales line for catalogue row `key` of group `group` (shopphone's
/// GROUPS index), its shown name `name` (or the model's), if it has one.
pub(crate) fn pitch(key: u32, group: usize, name: &str) -> Option<&'static str> {
    let n = name.to_ascii_lowercase();
    // Homes, by their keys (shopentry's homes).
    let home = match key {
        0x01c6_75fb => Some("A penthouse with a view of everything and a lift that sees nothing."),
        0x16aa_abe0 => Some("The rate is weekly. The guest book is blank."),
        0x242f_09fb => Some("A sea view, thin walls and neighbours who have learned not to listen."),
        0x2bfc_1c7d => Some("Waterfront adjacent. The neighbours do not ask questions. Neither do we."),
        crate::shopentry::BELVILLE => Some("The pool is private. The flamingo stays."),
        crate::shopentry::EAST_GRACE => Some("The neighbours already have a story for you."),
        crate::shopentry::MOTOR_LODGE => Some("No check-out time. No forwarding address."),
        crate::shopentry::STAR_POINT => Some("Pool out back. Ocean just beyond it."),
        crate::shopentry::CUBA_UPSTAIRS => Some("Upstairs in Little Cuba. The previous tenant left the computer."),
        crate::shopentry::SKY_LOFT => Some("The bar stays. The regulars have other plans."),
        0x398a_64a7 => Some("A quiet street. It stays quiet."),
        0x3bbf_01dd => Some("Modest, private, and a long way from anyone who might ask."),
        0x5c9c_70e7 => Some("A doorman, a concierge, and a shared understanding that you were never here."),
        0x85e7_36e9 => Some("The motel's best room. The management remembers nothing."),
        0xcb30_8c9e => Some("Sand at the door and nobody within shouting distance."),
        _ => None,
    };
    if home.is_some() {
        return home;
    }
    // Businesses, by their keys (business.rs).
    let business = match key {
        // (Not naming the kind: the text after it starts "A coffee shop.", run 1092.)
        0x4d4a_6161 => Some("A steady trade and very tidy books."),
        0xea17_bc53 => Some("Cars come out clean. So does everything else."),
        0x58b6_a980 => Some("By the water. The regulars have short memories."),
        0xd77b_c105 => Some("Out in the Keys, where nobody gives their real name."),
        0x58e5_6bff => Some("Loyal customers and no paperwork worth reading."),
        0x9d02_47d1 => Some("The cash is counted in the back room, twice."),
        0x23c5_7523 => Some("Entertainment for adults. Discretion for the owner."),
        _ => None,
    };
    if business.is_some() {
        return business;
    }
    // The empire's operations and its summary, by name.
    let op = match name {
        "Sunrise RV Park Trailer" => Some("A trailer with excellent ventilation and no visitors."),
        "Northern Weed Grow" => Some("Agriculture, broadly speaking."),
        "June Warehouse" => Some("Storage and distribution. The inventory is not itemised."),
        "Farm Fix Lab" => Some("Chemistry, practised a long way from town."),
        "Palmer Fishing Dock" => Some("Imports arrive by sea. Customs are not involved."),
        "Westline Warehouse" => Some("The night shift keeps its own books."),
        "Northwood Sawmill" => Some("On paper, the mill deals exclusively in timber."),
        "Summary" if group == 9 => Some("Your interests at a glance. Keep this page to yourself."),
        _ => None,
    };
    if op.is_some() {
        return op;
    }
    if crate::shoprooms::cruise::is_ship(key) {
        return Some("Beta No Refunds.");
    }
    if crate::shoprooms::cruise::is_dest(key) {
        return Some("The captain will take her there. Arrival is not announced.");
    }
    if crate::shoprooms::cruise::is_pack(key) {
        return Some("An addition to the ship, billed quietly.");
    }
    if crate::shoprooms::yacht::yacht_of(key).is_some() {
        return Some(if n.contains("dibnah") { "Larger, quieter, and moored wherever you prefer." } else { "For the client who finds dry land a little crowded." });
    }
    // (The pages only: run 1092 put the crew line on every role and on the
    // deck furniture too.)
    if crate::shoprooms::yacht::is_ours(key) {
        return if crate::shoprooms::yacht::is_crew_page(key) {
            Some("Discreet crew. They saw nothing, on every voyage.")
        } else if crate::shoprooms::yacht::is_deck_page(key) {
            Some("Furniture for the decks, delivered without a manifest.")
        } else {
            None
        };
    }
    if crate::shoprooms::bribes::is_ours(key) {
        return match name {
            "Clear wanted level" => Some("A donation to the right people. Your record is tidied accordingly."),
            "Police look away" => Some("A period of quiet, arranged in advance."),
            "Clear the road" => Some("The road is cleared for you, as it would be for any visiting dignitary."),
            _ => None,
        };
    }
    if crate::shoprooms::guards::is_ours(key) {
        return match name {
            "Doorman" => Some("Large, polite and very hard to get past."),
            "Security detail" => Some("A professional detail. They never ask why."),
            "Private contractor" => Some("Former employers unnamed. References unavailable."),
            // (Its own text already says "Your people on the payroll" and the
            // midnight wages: no second line.)
            _ => None,
        };
    }
    if crate::shoprooms::lot::is_ours(key) {
        return Some(if n.contains("more") { "For the client whose collection keeps growing." } else { "Security is visible. The paperwork is not." });
    }
    if crate::shoppacks::is_ours(key) {
        if crate::shoppacks::is_customize(key) {
            return Some("Improvements, fitted without a planning application.");
        }
        return if n.contains("housekeeper") {
            Some("Trained to clean everything and remember nothing.")
        } else if n.contains("cook") || n.contains("chef") {
            Some("Meals at any hour. Questions at none.")
        } else if n.contains("butler") || n.contains("staff") {
            Some("Staff with references we did not check.")
        } else {
            None
        };
    }
    if crate::shopempire::is_ours(key) || crate::shopstash::is_ours(key) || crate::business::is_privacy(key) || crate::business::upgrades::is_ours(key) {
        return None;
    }
    // Garages, then vehicles by class.
    match group {
        // (Not the roller door and map blip: its text says them, run 1092.)
        6 => Some("No curious neighbours. What you keep inside is your business."),
        0 => Some("Low mileage. Any earlier mileage is not discussed."),
        1 => Some("Light, quick, and easy to lose in traffic."),
        2 => Some("Nobody looks twice at a working vehicle. That is rather the point."),
        // (Not the first page's "The sea keeps no records." again.)
        3 => Some("Moored where you like. Logged nowhere."),
        4 => Some("For clients who find the roads tiresome."),
        5 => Some("For clients who would rather not queue at the airport."),
        11 => Some("Available on request. Requests are not recorded."),
        _ => None,
    }
}
