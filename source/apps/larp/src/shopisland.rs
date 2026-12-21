//! Outdoor deed. The map pin and estate boundary refer to the chosen
//! site. The owner's flight waypoint follows their helipad upgrade.
use crate::{modaddr::Addr, shop::call, shopconfig::K, shopentry};
use larp_hle::settings::shop::{self as menu, Detail, Live};
use std::path::Path;

pub(crate) const KEY: u32 = 0x504d_4901;
pub(crate) const MARK: u32 = 0x504d_4902;
pub(crate) const MANSION: u32 = 0x504d_4903;
pub(crate) const HELIPAD: u32 = 0x504d_4904;
pub(crate) const DOCK: u32 = 0x504d_4905;
pub(crate) const SELL: u32 = 0x504d_4906;
pub(crate) const SECURITY: u32 = 0x504d_4907;
pub(crate) const GYM: u32 = 0x504d_4908;
pub(crate) const NAME: &str = "Panda Key Private Island";
pub(crate) const UPGRADES: [(u32, &str, K); 5] = [
    (MANSION, "Mansion", K::ISLAND_MANSION),
    (HELIPAD, "Helipad", K::ISLAND_HELIPAD),
    (DOCK, "Private dock", K::ISLAND_DOCK),
    (SECURITY, "Roving security", K::ISLAND_SECURITY),
    (GYM, "Workout area", K::ISLAND_GYM),
];

pub(crate) const fn listed() -> bool {
    true
}

pub(crate) fn upgrade(key: u32) -> Option<(&'static str, K)> {
    UPGRADES.iter().find(|row| row.0 == key).map(|&(_, label, price)| (label, price))
}

pub(crate) fn has(key: u32) -> bool {
    listed() && shopentry::owned(KEY) && (key == KEY || (upgrade(key).is_some() && shopentry::owned(key)))
}

// Check the deed both before starting payment and before granting the purchase.
// A stale phone action must never start a charge for an unavailable upgrade.
pub(crate) fn refusal(key: u32) -> Option<&'static str> {
    if key != KEY && upgrade(key).is_none() {
        return None;
    }
    if !listed() {
        return Some("The island is not for sale.");
    }
    if key != KEY && !shopentry::owned(KEY) {
        return Some("Buy the island first.");
    }
    if key == GYM && !crate::shoprooms::islandgym::available() {
        return Some("Workout equipment is unavailable.");
    }
    None
}

// Dec 16 IslandScout manual survey. SITE.z is standing position, not a
// measured floor height. LANDING.z is the accepted pickup surface (the
// aircraft started its approach 35 m above it). Normal flight checks apply.
pub(crate) const SITE: [f32; 3] = [-7632.90, -5617.07, 3.12];
pub(crate) const LANDING: [f32; 3] = [-7635.04, -5647.56, 1.668];
pub(crate) const RADIUS: f32 = 65.;
fn landing(has_pad: bool) -> ([f32; 3], &'static str, &'static str) {
    if has_pad {
        (crate::shoprooms::islandclear::PAD, "Your helipad is southwest of the island marker.", "Helipad marked.")
    } else {
        (LANDING, "The clearing is 31 m south of the island marker.", "Southern clearing marked.")
    }
}

const WAYPOINT: Addr = Addr(0x44c_3730);
const ACTIVE: Addr = Addr(0x44c_0de0);
const POSITION: Addr = Addr(0x44b_e440);

pub(crate) fn details(dir: &Path, details: &mut Vec<(usize, Detail)>) {
    let photo = dir.join("buildings").join(format!("{KEY:08x}.png"));
    let row = |key, parent, label: &str, about: &str| Detail {
        key,
        parent,
        name: Some(label.into()),
        group: "Homes".into(),
        icon: ' ',
        about: about.into(),
        picture: None,
        picture2: None,
    };
    let mut main = row(
        KEY,
        None,
        NAME,
        "Start with a private island and a landing clearing. Buy the mansion, helipad, dock and roving security to unlock the vault and stock sales. The outdoor gym is optional.",
    );
    if photo.is_file() {
        main.picture = Some(photo);
    }
    let mansion = dir.join("buildings").join(format!("{MANSION:08x}.png"));
    if mansion.is_file() {
        main.picture2 = Some(mansion);
    }
    details.push((7, main));
    details.push((7, row(MARK, Some(KEY), "Mark landing", "")));
    for (key, name, _) in UPGRADES {
        details.push((7, row(key, Some(KEY), name, "")));
    }
    details.push((7, row(SELL, Some(KEY), "Sell all stock (-20%)", "")));
}

fn buttons(ready: bool, owned: bool, has_pad: bool) -> (Live, Option<Live>) {
    if !ready {
        return (
            Live {
                disabled: true,
                price: Some("Loading".into()),
                ..Default::default()
            },
            None,
        );
    }
    if !owned {
        return (
            Live {
                button: Some("Buy island".into()),
                ..Default::default()
            },
            None,
        );
    }
    (
        Live {
            price: Some("Owned".into()),
            tag: Some("Owned".into()),
            button: Some("Owned".into()),
            lines: vec![landing(has_pad).1.into()],
            disabled: true,
            ..Default::default()
        },
        Some(Live {
            button: Some(if has_pad { "Mark helipad" } else { "Mark landing" }.into()),
            price: Some("Free".into()),
            ..Default::default()
        }),
    )
}

fn rows(ready: bool, gym_ready: bool, owned: impl Fn(u32) -> bool, out: &mut Vec<(u32, Live)>) -> Vec<u32> {
    let (mut deed, marker) = buttons(ready, owned(KEY), owned(HELIPAD));
    deed.edit_furniture = ready && owned(KEY) && (owned(MANSION) || owned(GYM));
    out.push((KEY, deed));
    let Some(button) = marker else {
        let mut hidden = vec![MARK];
        hidden.extend(UPGRADES.map(|row| row.0));
        return hidden;
    };
    out.push((MARK, button));
    for (key, name, _) in UPGRADES {
        let bought = owned(key);
        let unavailable = key == GYM && !bought && !gym_ready;
        out.push((key, Live {
            button: Some(name.into()),
            disabled: bought || unavailable,
            price: if unavailable { Some("Unavailable".into()) } else { bought.then(|| "Owned".into()) },
            tag: if unavailable { Some("Unavailable".into()) } else { bought.then(|| "Owned".into()) },
            ..Default::default()
        }));
    }
    Vec::new()
}

fn vault_unlocked(owned: impl Fn(u32) -> bool) -> bool {
    [KEY, MANSION, HELIPAD, DOCK, SECURITY].into_iter().all(owned)
}

pub(crate) fn complete() -> bool {
    listed() && crate::modsave::ready() && vault_unlocked(shopentry::owned)
}

pub(crate) fn live(out: &mut Vec<(u32, Live)>) {
    let first = out.len();
    let mut hidden = rows(crate::modsave::ready(), crate::shoprooms::islandgym::available(), shopentry::owned, out);
    if !complete() {
        hidden.push(SELL);
    } else {
        let mut sale = Live {
            button: Some("Sell all stock (-20%)".into()),
            price: Some("Loading".into()),
            disabled: true,
            ..Default::default()
        };
        if let Some(view) = crate::shopempire::island_view() {
            let money = crate::shopmoney::money;
            let bags = view.pending.iter().filter(|&&n| n > 0).count();
            let on_way = view.pending.iter().copied().fold(0_i64, i64::saturating_add);
            let lines = &mut out[first].1.lines;
            lines.push(format!("Walk-in vault    {}", money(view.safe)));
            if bags != 0 {
                lines.push(format!("In transit    {} in {} bag{}", money(on_way), bags, if bags == 1 { "" } else { "s" }));
                lines.push("Wait in the mansion hall for the couriers.".into());
                sale.price = Some("In transit".into());
            } else {
                sale.price = Some(if view.quote > 0 { format!("+{}", money(view.quote)) } else { "No stock".into() });
                sale.disabled = view.quote <= 0;
                lines.push("Couriers bring 80% of stock value to your vault.".into());
            }
        }
        if sale.disabled {
            sale.tag = sale.price.clone();
        }
        out.push((SELL, sale));
    }
    menu::set_hidden_part("island", hidden);
}

pub(crate) fn sell() {
    if !complete() {
        menu::status("Buy the island, mansion, dock, helipad and security first.");
        return;
    }
    match crate::shopempire::island_sell() {
        Ok(total) => {
            menu::focus_first_action(KEY);
            menu::status(format!("Stock sold. Couriers are taking {} to your vault.", crate::shopmoney::money(total)));
        }
        Err(why) => menu::status(why),
    }
}

/// # Safety
/// On the shop native thread. This opt-in navigation action never moves the
/// player. Do not fall through to a purchase on stale or unowned actions.
pub(crate) unsafe fn mark(image: usize) {
    if !has(KEY) {
        menu::status("Buy the island first.");
        return;
    }
    let ([x, y, z], hint, success) = landing(has(HELIPAD));
    if image == 0 || image + WAYPOINT == 0 || image + ACTIVE == 0 || image + POSITION == 0 {
        menu::status(hint);
        return;
    }
    // SAFETY: the same single-coordinate waypoint calls used by shopbribes.
    let marked = unsafe {
        let f = |n: f32| u64::from(n.to_bits());
        call(image + WAYPOINT, &[f(x), f(y), f(z), 0]);
        if call(image + ACTIVE, &[])[0] & 255 == 0 {
            false
        } else {
            let pt = call(image + POSITION, &[]);
            let dx = f32::from_bits(pt[0] as u32) - x;
            let dy = f32::from_bits((pt[0] >> 32) as u32) - y;
            dx.hypot(dy) < 15.
        }
    };
    tracing::info!("island: owner waypoint verified={marked} target=({x}, {y}, {z})");
    menu::status(if marked { success } else { hint });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_land_is_included_and_each_upgrade_has_its_own_button_and_price() {
        let mut details = Vec::new();
        super::details(Path::new(""), &mut details);
        assert_eq!(details.len(), 8);
        assert!(details.iter().any(|(_, d)| d.key == SELL && d.parent == Some(KEY)));
        assert!(!shopentry::is_deed(SELL));
        assert_eq!(crate::shop::home_price(SELL), None);
        assert!(!vault_unlocked(|k| k != KEY));
        for (key, price) in [(MANSION, 3_500_000), (HELIPAD, 350_000), (DOCK, 250_000), (SECURITY, 450_000), (GYM, 150_000)] {
            assert!(shopentry::is_deed(key));
            assert_eq!(crate::shop::home_price(key), Some(price));
            assert!(details.iter().any(|(_, d)| d.key == key && d.parent == Some(KEY)));
        }
        for (ready, owns) in [(false, true), (true, false)] {
            let mut out = Vec::new();
            let hidden = rows(ready, true, |_| owns, &mut out);
            assert_eq!(hidden, [MARK, MANSION, HELIPAD, DOCK, SECURITY, GYM]);
            assert_eq!(out.len(), 1);
        }
        let mut unavailable = Vec::new();
        rows(true, false, |k| k == KEY, &mut unavailable);
        let gym = &unavailable.iter().find(|(k, _)| *k == GYM).unwrap().1;
        assert!(gym.disabled);
        assert_eq!(gym.price.as_deref(), Some("Unavailable"));
        assert_eq!(gym.tag, gym.price);
        assert!(!unavailable.iter().find(|(k, _)| *k == SECURITY).unwrap().1.disabled);
        for mask in 0..32 {
            let mut out = Vec::new();
            let owned = |key| key == KEY || UPGRADES.iter().enumerate()
                .any(|(i, row)| row.0 == key && mask & (1 << i) != 0);
            assert_eq!(vault_unlocked(owned), mask & 15 == 15);
            assert!(rows(true, true, owned, &mut out).is_empty());
            for (key, name, _) in UPGRADES {
                let (_, button) = out.iter().find(|(k, _)| *k == key).unwrap();
                assert_eq!(button.button.as_deref(), Some(name));
                assert_eq!(button.disabled, owned(key));
                assert_eq!(button.price.as_deref(), owned(key).then_some("Owned"));
            }
        }
    }

    #[test]
    fn landing_follows_the_helipad_and_config_prices_are_independent() {
        assert_eq!(landing(false).0, LANDING);
        assert_eq!(landing(true).0, crate::shoprooms::islandclear::PAD);
        assert_ne!(landing(true).0, LANDING);
        assert_eq!(buttons(true, true, true).1.unwrap().button.as_deref(), Some("Mark helipad"));
        let parsed = crate::shopconfig::parse(
            "[homes]\nprivate_island = 111\nisland_mansion = 222\nisland_helipad = 0\nisland_dock = 333\n",
        );
        assert!(parsed.faults.is_empty());
        assert_eq!(parsed.values[K::PRIVATE_ISLAND as usize], 111.);
        for ((_, _, setting), expected) in UPGRADES.into_iter().zip([222., 0., 333., 450_000., 150_000.]) {
            assert_eq!(parsed.values[setting as usize], expected);
        }
    }

    #[test]
    fn outdoor_deed_is_independent_and_only_owners_can_mark() {
        let distance = (SITE[0] - LANDING[0]).hypot(SITE[1] - LANDING[1]);
        assert_eq!(distance.round(), 31.);
        assert!(LANDING[1] < SITE[1] && distance < RADIUS);
        assert!(shopentry::is_deed(KEY));
        assert!(!shopentry::is_deed(MARK));
        assert!(!shopentry::WAYS.iter().any(|w| w.key == KEY));
        assert_eq!(crate::shop::home_price(KEY), Some(8_500_000));
        assert_eq!(crate::shop::home_price(MARK), None);
        for (ready, owns) in [(false, false), (false, true), (true, false), (true, true)] {
            let (purchase, marker) = buttons(ready, owns, false);
            assert_eq!(!purchase.disabled, ready && !owns);
            assert_eq!(marker.is_some(), ready && owns);
        }
    }
}
