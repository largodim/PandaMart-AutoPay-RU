//! Check new catalogue locations against every existing property and each other.
//! Measure across the map so different floors of one building count as neighbours.

use crate::{business::BUSINESSES, shopempire::OPS, shopentry::WAYS, shopisland, shoprooms::hangar};

#[test]
fn new_listings_respect_the_property_spacing_policy() {
    // The v5 catalogue is grandfathered. Append new rows after these saved
    // indices, keeping the original cutoffs even as the catalogue grows.
    const OLD_WAYS: usize = 32;
    const OLD_BUSINESSES: usize = 14;
    const OLD_OPS: usize = 5;

    // These older locations have no WAYS row. The garage map points come
    // from shopphotos::LOOSE_GARAGES (CptnTrainer map data, CC BY 4.0).
    let mut sites = vec![
        ("Persistence Road Garage", [-1709.16, 2633.99], false),
        ("Diablo Roofing", [-1364.96, -378.16], false),
        ("Pegassi Residences Garage", [-2.88, -1002.5], false),
        ("Northern Airfield", [hangar::PICKUP[0], hangar::PICKUP[1]], false),
        // Fixed berths, home port, jetty and first bay from shopyacht,
        // shopcruise and shoplot. A player's actual ships and cars move.
        ("Dalton Island marina", [-1092.30, -2292.80], false),
        ("Keys yacht berth", [-2164.20, -5985.00], false),
        ("Cruise ship", [1500., -2600.], false),
        ("Port Vice City harbour", [150., -100.], false),
        ("Dalton Island jetty", [-1104.19, -2297.34], false),
        ("Vice Dock parking", [-60.85, 17.16], false),
    ];
    for (i, way) in WAYS.iter().enumerate() {
        let [x, y, ..] = way.door();
        sites.push((way.name, [x, y], i >= OLD_WAYS));
    }
    for (i, business) in BUSINESSES.iter().enumerate() {
        let [x, y, z, _] = business.spot;
        let [x, y, _] = business.blip.unwrap_or([x, y, z]);
        sites.push((business.name, [x, y], i >= OLD_BUSINESSES));
    }
    for (i, op) in OPS.iter().enumerate() {
        let [x, y, ..] = op.spot;
        sites.push((op.name, [x, y], i >= OLD_OPS));
    }
    // Check the selected site even while the listing is in development.
    let [x, y, _] = shopisland::SITE;
    sites.push((shopisland::NAME, [x, y], true));

    for (i, &(name, [x, y], new)) in sites.iter().enumerate() {
        for &(other, [u, v], other_new) in &sites[..i] {
            if !new && !other_new { continue; }
            let metres = (x - u).hypot(y - v);
            // The specifically requested Little Cuba apartment has two
            // existing commercial neighbours. Keep the normal 500 m rule
            // for homes and every other pair, including future listings.
            let minimum = match (name, other) {
                ("Riverbank Waterside Bar", "Little Cuba Upstairs") => 340.,
                ("The Vault", "Little Cuba Upstairs") => 440.,
                _ => 500.,
            };
            assert!(metres >= minimum, "{name} and {other} are only {metres:.1} m apart");
        }
    }
}
