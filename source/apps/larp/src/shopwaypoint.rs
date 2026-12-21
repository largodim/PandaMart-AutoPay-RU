//! Phone-only navigation actions. A listing's key still means buy/manage.
//! Only confirming its separate child action can change the player's GPS.
use crate::{
    business,
    modaddr::Addr,
    shopentry, shopempire, shopphotos,
    shoprooms::{hangar, lot},
};
use larp_hle::settings::shop::{self as menu, Detail, Live};
use std::sync::OnceLock;

const LABEL: &str = "Set waypoint";
const BASE: u32 = 0x5750_0000;
const SET_WAYPOINT: Addr = Addr(0x44c_3730);
const ACTIVE: Addr = Addr(0x44c_0de0);
const POSITION: Addr = Addr(0x44b_e440);

// The phone catalog is installed once. Keep action and listing keys apart
// and resolve the current entrance again when the button is pressed.
static ROUTES: OnceLock<Vec<(u32, u32)>> = OnceLock::new();

fn destination(key: u32) -> Option<[f32; 3]> {
    // The island has its own purchase-gated landing marker.
    if key == 0 || key == crate::shopisland::KEY {
        return None;
    }
    let point = if key == hangar::AIRFIELD {
        hangar::PICKUP
    } else if key == lot::LOT {
        lot::ORIGIN
    } else if shopempire::is_ours(key) {
        if key & 0xf != 0 {
            return None;
        }
        let [x, y, z, _] = shopempire::OPS.get(((key >> 4) & 0xfff) as usize)?.spot;
        [x, y, z]
    } else if let Some(b) = business::BUSINESSES.iter().find(|b| b.key == key) {
        // Delights collects indoors but has a separate street entrance.
        let [x, y, z, _] = b.spot;
        b.blip.unwrap_or([x, y, z])
    } else if let Some([x, y, z, _]) = shopentry::door_of(key) {
        // Use the outdoor door at ground level, as in shopmap.
        [x, y, z - 0.5]
    } else {
        // Only Persistence Road has a confirmed key among these garages.
        shopphotos::LOOSE_GARAGES.iter().find(|g| g.0 == key)?.2
    };
    (point[2] > -1000. && point.iter().all(|v| v.is_finite())).then_some(point)
}

fn attach(details: &mut Vec<(usize, Detail)>) -> Vec<(u32, u32)> {
    let pages = details.iter().filter(|(_, d)| d.parent.is_none() && destination(d.key).is_some());
    let slots = (BASE..=BASE + 0xffff).filter(|key| !details.iter().any(|(_, d)| d.key == *key));
    let mut routes = Vec::new();
    let mut buttons = Vec::new();
    for ((group, page), key) in pages.zip(slots) {
        routes.push((key, page.key));
        buttons.push((*group, Detail {
            key,
            parent: Some(page.key),
            group: page.group.clone(),
            icon: ' ',
            name: Some(LABEL.into()),
            about: String::new(),
            picture: None,
            picture2: None,
        }));
    }
    details.extend(buttons);
    routes
}

pub(crate) fn install(details: &mut Vec<(usize, Detail)>) {
    let _ = ROUTES.set(attach(details));
}

pub(crate) fn live(out: &mut Vec<(u32, Live)>) {
    if let Some(routes) = ROUTES.get() {
        for &(key, _) in routes {
            out.push((key, Live {
                button: Some(LABEL.into()),
                price: Some("Free".into()),
                ..Default::default()
            }));
        }
    }
}

fn parent(key: u32) -> Option<u32> {
    ROUTES.get()?.iter().find(|r| r.0 == key).map(|r| r.1)
}

pub(crate) fn is_ours(key: u32) -> bool {
    key & 0xffff_0000 == BASE && parent(key).is_some()
}

fn matches_position(at: [f32; 3], xy: u64) -> bool {
    let dx = f32::from_bits(xy as u32) - at[0];
    let dy = f32::from_bits((xy >> 32) as u32) - at[1];
    dx.hypot(dy) < 5.
}

/// # Safety
/// Must run on the shop's native script thread with the current title image.
pub(crate) unsafe fn mark(image: usize, key: u32) {
    let Some(at) = parent(key).and_then(destination) else {
        menu::status("This listing has no confirmed entrance.");
        return;
    };
    if image == 0 || image + SET_WAYPOINT == 0 || image + ACTIVE == 0 || image + POSITION == 0 {
        menu::status("Waypoints are unavailable.");
        return;
    }
    let [x, y, z] = at.map(|v| u64::from(v.to_bits()));
    // SAFETY: same script-thread natives and packed XY result as shopbribes.
    let marked = unsafe {
        super::call(image + SET_WAYPOINT, &[x, y, z, 0]);
        super::call(image + ACTIVE, &[])[0] & 0xff != 0
            && matches_position(at, super::call(image + POSITION, &[])[0])
    };
    menu::status(if marked {
        "Waypoint set."
    } else {
        "Could not verify the waypoint. Check your map."
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_property_entrances_are_routable() {
        for &(key, _) in &crate::shop::HOME_PRICES {
            assert_eq!(destination(key).is_some(), key != crate::shopisland::KEY, "{key:08x}");
        }
        for &(key, _) in &crate::shop::GARAGE_PRICES {
            let unknown = matches!(key, 0x1d28_5cdb | 0x3bb3_ec12);
            assert_eq!(destination(key).is_some(), !unknown, "{key:08x}");
        }
        assert_eq!(destination(hangar::AIRFIELD), Some(hangar::PICKUP));
        assert_eq!(destination(lot::LOT), Some(lot::ORIGIN));
        assert_eq!(destination(0x846a_e545), Some([-1709.16, 2633.99, 14.01]));
        assert_eq!(destination(0x01c6_75fb), Some([-28.60, -939.30, 9.70]));
        for b in &business::BUSINESSES {
            let [x, y, z, _] = b.spot;
            assert_eq!(destination(b.key), Some(b.blip.unwrap_or([x, y, z])));
        }
        for (i, op) in shopempire::OPS.iter().enumerate() {
            let key = 0xe3e0_0000 | (i as u32) << 4;
            let [x, y, z, _] = op.spot;
            assert_eq!(destination(key), Some([x, y, z]));
            assert_eq!(destination(key | 1), None);
        }
        for key in [0, 0xe3e0_fff0, menu::PANDAMART, crate::shopisland::MARK] {
            assert_eq!(destination(key), None);
        }
    }

    #[test]
    fn actions_are_appended_only_to_listings_and_skip_collisions() {
        let page = |key, parent| (7, Detail {
            key, parent, group: "Homes".into(), icon: ' ', name: None,
            about: String::new(), picture: None, picture2: None,
        });
        let home = shopentry::VICE_SEVEN_CONDO;
        let mut details = vec![
            page(home, None),
            page(BASE, Some(home)),
            page(shopentry::BELVILLE, Some(home)),
            page(0x3bb3_ec12, None),
        ];
        let routes = attach(&mut details);
        assert_eq!(routes, [(BASE + 1, home)]);
        assert_eq!(details.len(), 5);
        assert_eq!(details[1].1.key, BASE);
        let button = &details[4].1;
        assert_eq!(button.parent, Some(home));
        assert_eq!(button.key, routes[0].0);
        assert_eq!(button.name.as_deref(), Some(LABEL));
    }

    #[test]
    fn an_old_active_pin_is_not_confirmation() {
        let [x, y, z] = hangar::PICKUP;
        let xy = u64::from(x.to_bits()) | (u64::from(y.to_bits()) << 32);
        assert!(matches_position([x, y, z], xy));
        assert!(!matches_position([x, y + 10., z], xy));
    }
}
