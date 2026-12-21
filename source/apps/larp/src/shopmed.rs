//! PandaMed Platinum. The policy belongs to the save, never to a specific
//! building. Dispatch resolves the current main home when it needs one.
use crate::{modsave, shopconfig, shopentry, shopstash};
use larp_hle::settings::shop::Live;
use std::sync::Mutex;

pub(crate) const KEY: u32 = 0x504d_4d01;
pub(crate) const NAME: &str = "PandaMed Platinum";
pub(crate) const ABOUT: &str = "Pay once. At 35% health or less on foot, fresh damage calls six armed medics. Fly home or ride armored if landing is unsafe. Dispatch resets in 90 seconds.";
const RECORD: &str = "pandamed platinum";
static COVERED: Mutex<bool> = Mutex::new(false);

pub(crate) fn price() -> u32 {
    shopconfig::money(shopconfig::K::PANDAMED_PLATINUM)
}

pub(crate) fn owned() -> bool {
    let covered = COVERED.lock().unwrap_or_else(|e| e.into_inner());
    modsave::ready() && *covered
}

// Saving and restoring also run while the slot is still being applied.
// Don't use owned() here. Old saves have no record and stay unchanged.
pub(crate) fn save_line() -> Option<String> {
    let covered = COVERED.lock().unwrap_or_else(|e| e.into_inner());
    (*covered).then(|| RECORD.to_owned())
}

/// Pure ownership lookup for a single selected snapshot. An isolated test
/// can seed a copied slot without a runtime switch that affects live play.
pub(crate) fn has_policy(lines: &[String]) -> bool {
    lines.iter().any(|line| line.trim() == RECORD)
}

pub(crate) fn restore(lines: &[String]) {
    *COVERED.lock().unwrap_or_else(|e| e.into_inner()) = has_policy(lines);
}

type Destination = (u32, &'static str, [f32; 4]);

fn home(main: Option<u32>, owns: impl FnOnce(u32) -> bool) -> Option<Destination> {
    let key = main?;
    let way = shopentry::WAYS.iter().find(|w| w.key == key)?;
    recovery_home(way, owns)
}

fn recovery_home(way: &shopentry::Way, owns: impl FnOnce(u32) -> bool) -> Option<Destination> {
    if !shopentry::is_home(way) || !owns(way.key) {
        return None;
    }
    // A missing dynamic door has z = -1000. Never send the crew there
    // or to an interior that may be miles from its street entrance.
    let door = way.door();
    (door[2] > -100.0 && door.iter().all(|v| v.is_finite()) && door != [0.0; 4])
        .then_some((way.key, way.name, door))
}

fn main_home() -> Option<Destination> {
    home(shopstash::main_home(), shopentry::owned)
}

pub(crate) fn destination() -> Option<Destination> {
    let generation = modsave::generation();
    if !owned() {
        return None;
    }
    main_home().filter(|_| modsave::ready() && generation == modsave::generation())
}

fn pending() -> bool {
    super::PREPAY.lock().unwrap_or_else(|e| e.into_inner()).is_some_and(|p| p.0 == KEY)
}

fn eligibility(ready: bool, paying: bool, covered: bool, has_home: bool) -> Result<(), &'static str> {
    if !ready {
        Err("Wait for your save to load.")
    } else if paying {
        Err("Your PandaMed payment is pending.")
    } else if covered {
        Err("You already own PandaMed Platinum.")
    } else if !has_home {
        Err("Choose an owned home under Homes and make it your main home first.")
    } else {
        Ok(())
    }
}

pub(super) fn check() -> Result<(), &'static str> {
    eligibility(modsave::ready(), pending(), owned(), main_home().is_some())
}

/// Called only for a verified charge or the shop's explicit free route.
/// A main-home change during checkout must not lose a paid policy.
pub(super) fn grant(generation: u64, paid: u32) -> &'static str {
    let mut covered = COVERED.lock().unwrap_or_else(|e| e.into_inner());
    if !modsave::ready() || generation != modsave::generation() {
        tracing::warn!("PandaMed: discarded payment from a previous save");
        return "Save changed. Coverage was not transferred.";
    }
    if *covered {
        return "You already own PandaMed Platinum.";
    }
    *covered = true;
    tracing::info!("PandaMed: Platinum purchased for {paid}");
    "PandaMed Platinum purchased. Your main home is your recovery address."
}

fn listing(ready: bool, paying: bool, covered: bool, address: Option<&str>, owns: impl Fn(u32) -> bool) -> Live {
    let mut row = Live {
        disabled: eligibility(ready, paying, covered, address.is_some()).is_err(),
        ..Default::default()
    };
    if !ready {
        row.price = Some("Loading".into());
    } else if paying {
        row.price = Some("Payment pending".into());
    } else {
        if covered {
            row.price = Some("Owned".into());
        }
        if let Some(name) = address {
            row.lines.push(format!("Recovery address: {name}"));
        } else {
            // A link opens the existing property page. Only its explicit
            // main-home action can move the stash or change dispatch.
            row.links = shopentry::WAYS.iter()
                .filter_map(|way| recovery_home(way, &owns))
                .map(|(key, name, _)| (key, format!("View {name}")))
                .collect();
            if covered {
                row.lines.push("Coverage paused. Set a main home to resume at no charge.".into());
            }
            row.lines.push(if row.links.is_empty() {
                "You need an eligible home. Open Homes to choose one.".into()
            } else {
                "Open a home below, select Make it your main home, then press Back.".into()
            });
        }
    }
    row
}

pub(crate) fn live() -> Live {
    listing(modsave::ready(), pending(), owned(), main_home().map(|(_, name, _)| name), shopentry::owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn policy_is_per_slot_and_only_the_paid_record_enables_it() {
        assert!(!has_policy(&[]));
        assert!(!has_policy(&["s main 504d4801".into(), "pandamed pending".into(), "pandamed platinum 0".into()]));
        assert!(has_policy(&["pandamed platinum".into()]));
        assert_eq!(eligibility(true, false, false, true), Ok(()));
        for args in [(false, false, false, true), (true, true, false, true), (true, false, true, true), (true, false, false, false)] {
            assert!(eligibility(args.0, args.1, args.2, args.3).is_err());
        }
    }

    #[test]
    fn missing_address_links_to_owned_homes_without_charging_or_selecting_one() {
        let condo = shopentry::VICE_SEVEN_CONDO;
        let owns = |key| key == condo || key == 0x1d29_20c4; // an owned garage is not an address
        for covered in [true, false] {
            let page = listing(true, false, covered, None, owns);
            assert!(page.disabled);
            assert_eq!(page.links, [(condo, "View Vice Seven Condo".to_owned())]);
            let selected = listing(true, false, covered, Some("Vice Seven Condo"), owns);
            assert!(selected.links.is_empty());
            assert_eq!(selected.disabled, covered);
        }
        let empty = listing(true, false, false, None, |_| false);
        assert!(empty.disabled && empty.links.is_empty() && empty.lines[0].contains("Homes"));
        for (ready, pending) in [(false, false), (true, true)] {
            let blocked = listing(ready, pending, false, None, |_| panic!("not ready to show homes"));
            assert!(blocked.disabled && blocked.links.is_empty());
        }
    }

    #[test]
    fn changing_main_home_moves_the_destination_without_rebuying() {
        let owns = |key| [shopentry::BELVILLE, shopentry::EAST_GRACE].contains(&key);
        for key in [shopentry::BELVILLE, shopentry::EAST_GRACE] {
            let (k, name, door) = home(Some(key), owns).unwrap();
            assert_eq!(key, k);
            assert_eq!(Some(door), shopentry::door_of(key));
            let row = listing(true, false, true, Some(name), owns);
            assert!(row.disabled && row.lines[0].contains(name));
        }
        assert!(home(None, owns).is_none());
        assert!(home(Some(shopentry::STAR_POINT), owns).is_none());
        assert!(home(Some(0x1d29_20c4), |_| true).is_none()); // Garage
        let paused = listing(true, false, true, None, owns);
        assert!(paused.disabled && paused.lines[0].contains("paused"));
        assert_eq!(paused.price.as_deref(), Some("Owned"));
    }
}
