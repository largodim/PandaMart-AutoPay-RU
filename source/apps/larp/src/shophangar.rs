//! One airfield deed and one example of each purchased aircraft per story
//! save. Only catalogue specs persist. The game's inventory, personal
//! vehicles, garage records and parking lot are independent of the hangar.

use crate::modsave;
use crate::shopphone::aircraft_spec;
use std::sync::Mutex;

#[path = "shophangar_pickup.rs"]
mod pickup;
pub(super) use pickup::tick;
pub(crate) use pickup::{available, request};

pub(crate) const AIRFIELD: u32 = 0xfac1_0001;
pub(crate) const PAD: [f32; 3] = [-4220.5, 5564., 108.15];
// Wait off the pad, north of the wings of the parked planes (y 5538).
pub(crate) const PICKUP: [f32; 3] = [PAD[0] - 26., PAD[1] - 15., PAD[2]];
pub(crate) const HEADING: f32 = 270.;

pub(super) fn ground_sites() -> [[f32; 3]; 6] {
    [PAD, PICKUP, [-4301.,5535.,108.], [-4260.,5535.,108.], [-4200.,5536.,108.], [-4140.,5537.,108.]]
}

// The catalogue's 72 m airliner exceeds the apron. The pickup also
// measures each streamed model and checks the ground and clearance.
const AIRLINER: u32 = 0x69e4_eb10;
const BAD_RECORD: &str = "invalid airfield or hangar record";

pub(crate) fn supported(spec: u32) -> bool {
    spec != AIRLINER && aircraft_spec(spec)
}

#[derive(Debug, Default, PartialEq)]
pub(crate) struct Hangar {
    owned: bool,
    aircraft: Vec<u32>,
}

static HANGAR: Mutex<Hangar> = Mutex::new(Hangar { owned: false, aircraft: Vec::new() });

impl Hangar {
    fn check(&self, key: u32) -> Result<(), &'static str> {
        if key == AIRFIELD {
            return if self.owned { Err("You already own the airfield.") } else { Ok(()) };
        }
        if !supported(key) {
            return Err("This aircraft cannot use the hangar.");
        }
        if !self.owned {
            return Err("Buy the airfield before buying an aircraft.");
        }
        if self.aircraft.contains(&key) {
            return Err("This aircraft is already in your hangar.");
        }
        Ok(())
    }

    fn add(&mut self, key: u32) -> Result<(), &'static str> {
        self.check(key)?;
        if key == AIRFIELD {
            self.owned = true;
        } else {
            self.aircraft.push(key);
        }
        Ok(())
    }

    // A single counted record keeps the deed and its aircraft together
    // in every cash snapshot. Missing records mean an unowned airfield.
    pub(crate) fn parse(lines: &[String]) -> Result<Self, &'static str> {
        let mut records = modsave::tagged(lines, "a");
        let Some(record) = records.next() else { return Ok(Self::default()) };
        let [key, count, specs @ ..] = record.as_slice() else { return Err(BAD_RECORD) };
        let id = |word: &str| {
            if word.len() != 8 || !word.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(BAD_RECORD);
            }
            u32::from_str_radix(word, 16).map_err(|_| BAD_RECORD)
        };
        if records.next().is_some() || id(key)? != AIRFIELD || count.parse::<usize>() != Ok(specs.len()) {
            return Err(BAD_RECORD);
        }
        let mut h = Self { owned: true, aircraft: Vec::new() };
        for spec in specs {
            h.add(id(spec)?).map_err(|_| BAD_RECORD)?;
        }
        Ok(h)
    }

    fn lines(&self) -> Vec<String> {
        if !self.owned {
            return Vec::new();
        }
        let mut line = format!("a {AIRFIELD:08x} {}", self.aircraft.len());
        for spec in &self.aircraft {
            line.push_str(&format!(" {spec:08x}"));
        }
        vec![line]
    }
}

pub(crate) fn restore(h: Hangar) {
    tracing::info!("hangar: restored airfield {}, {} aircraft", h.owned, h.aircraft.len());
    *HANGAR.lock().unwrap_or_else(|e| e.into_inner()) = h;
    crate::shopmap::refresh();
}

pub(crate) fn save_lines() -> Vec<String> {
    HANGAR.lock().unwrap_or_else(|e| e.into_inner()).lines()
}

pub(crate) fn owned() -> bool {
    HANGAR.lock().unwrap_or_else(|e| e.into_inner()).owned
}

pub(crate) fn contains(spec: u32) -> bool {
    HANGAR.lock().unwrap_or_else(|e| e.into_inner()).aircraft.contains(&spec)
}

pub(crate) fn aircraft() -> Vec<u32> {
    HANGAR.lock().unwrap_or_else(|e| e.into_inner()).aircraft.clone()
}

pub(crate) fn check(key: u32) -> Result<(), &'static str> {
    let h = HANGAR.lock().unwrap_or_else(|e| e.into_inner());
    if !modsave::ready() {
        return Err("Wait for your save to load.");
    }
    h.check(key)
}

/// Called only after the price was paid in full, or for a free purchase.
pub(crate) fn grant(key: u32, generation: u64) -> Result<(), &'static str> {
    let mut h = HANGAR.lock().unwrap_or_else(|e| e.into_inner());
    if !modsave::ready() || generation != modsave::generation() {
        return Err("Your save changed during the purchase.");
    }
    h.add(key)?;
    tracing::info!("hangar: granted {key:08x}, {} aircraft", h.aircraft.len());
    drop(h);
    crate::shopmap::refresh();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAMMATUS: u32 = 0xcb7d_618d;
    const SWIFT: u32 = 0x1573_4375;

    #[test]
    fn airfield_precedes_aircraft_and_only_unique_specs_can_be_bought() {
        let mut h = Hangar::default();
        assert!(h.add(MAMMATUS).is_err());
        assert!(h.lines().is_empty());
        h.add(AIRFIELD).unwrap();
        assert_eq!(h.lines(), ["a fac10001 0"]);
        assert!(h.add(AIRFIELD).is_err());
        h.add(MAMMATUS).unwrap();
        for invalid in [MAMMATUS, AIRLINER, 0, 0x909c_7668, crate::shopvalet::action_key(MAMMATUS).unwrap()] {
            assert!(h.add(invalid).is_err());
        }
        assert_eq!(h.aircraft, [MAMMATUS]);
        h.add(SWIFT).unwrap();
        assert_eq!(h.lines(), ["a fac10001 2 cb7d618d 15734375"]);
        assert_eq!(Hangar::parse(&h.lines()).unwrap(), h);
    }

    #[test]
    fn existing_garages_and_other_save_slots_never_populate_the_hangar() {
        let other = ["l lot 50".to_string(), "h cb7d618d".to_string()];
        assert_eq!(Hangar::parse(&other).unwrap(), Hangar::default());
        let mut owned = other.to_vec();
        owned.push("a fac10001 1 cb7d618d".into());
        assert_eq!(Hangar::parse(&owned).unwrap().aircraft, [MAMMATUS]);
        assert!(Hangar::parse(&[]).unwrap().lines().is_empty());
    }

    #[test]
    fn invalid_or_partial_records_block_an_overwrite() {
        for record in [
            "a fac10001",
            "a fac10001 2 cb7d618d",
            "a fac10001 0 cb7d618d",
            "a 00000000 0",
            "a fac10001 1 909c7668",
            "a fac10001 1 69e4eb10",
            "a fac10001 1 fac10001",
            "a fac10001 2 15734375 15734375",
        ] {
            assert_eq!(Hangar::parse(&[record.into()]), Err(BAD_RECORD), "{record}");
        }
        assert!(Hangar::parse(&["a fac10001 0".into(), "a fac10001 0".into()]).is_err());
    }
}
