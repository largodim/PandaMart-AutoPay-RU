//! Hangar pickup requests and manual removal of parked road vehicles.
//! A button key never encodes a model or a bay to delete.
use super::{menu, removal::{self, Candidate, Pending}};
use crate::shoprooms::hangar;
use std::sync::{LazyLock, Mutex};

const ROOT: u32 = 0x474d_0100;
const NEXT: u32 = ROOT + 1;
const PREV: u32 = ROOT + 2;
const REVIEW: u32 = ROOT + 3;
const CONFIRM: u32 = ROOT + 4;
const BUTTONS: [(u32, &str); 5] = [
    (ROOT, "My Vehicles"),
    (NEXT, "Next vehicle"),
    (PREV, "Previous vehicle"),
    (REVIEW, "Review removal"),
    (CONFIRM, "Remove permanently"),
];
const DELAY: u64 = 1500;
const TIMEOUT: u64 = 15_000;

// Each vehicle already has a separate phone action. Route aircraft to
// the hangar here, before the road valet or the purchase dispatcher.
fn request_spec(key: u32) -> Option<u32> {
    crate::shopvalet::vehicle_key(key).filter(|&spec| crate::shopphone::aircraft_spec(spec))
}

pub(crate) fn is_ours(key: u32) -> bool {
    (ROOT..=CONFIRM).contains(&key) || request_spec(key).is_some()
}

pub(crate) fn rows() -> Vec<menu::Entry> {
    BUTTONS.iter().map(|&(key, name)| menu::Entry { key, name: name.into() }).collect()
}

pub(crate) fn detail(key: u32) -> Option<menu::Detail> {
    let &(_, name) = BUTTONS.iter().find(|&&(k, _)| k == key)?;
    Some(menu::Detail {
        key, group: "My Vehicles".into(), icon: ' ', name: Some(name.into()),
        parent: (key != ROOT).then_some(ROOT),
        about: if key == ROOT { "Manage empty PandaMart vehicles parked in your garages.".into() } else { String::new() },
        picture: None, picture2: None,
    })
}

#[derive(Default)]
struct State {
    generation: u64,
    cars: Vec<Candidate>,
    index: usize,
    review: Option<(Candidate, u64)>,
    armed: bool,
    pending: Option<(u32, Pending)>,
    trial: Option<[u32; 4]>,
    stage: usize,
}

static UI: LazyLock<Mutex<State>> = LazyLock::new(Default::default);

fn name(key: u32) -> String {
    menu::catalog().iter().find(|e| e.key == key).map_or_else(|| format!("#{key:08X}"), menu::shown)
}

pub(crate) fn live() -> (Vec<(u32, menu::Live)>, Vec<u32>) {
    let s = UI.lock().unwrap_or_else(|e| e.into_inner());
    let selected = s.cars.get(s.index);
    let busy = s.pending.is_some();
    let review = s.review.is_some();
    let mut lines = Vec::new();
    if busy {
        lines.push("Waiting for garage confirmation.".into());
    } else if let Some(car) = selected {
        lines.push(format!("Vehicle {} of {}: {}", s.index + 1, s.cars.len(), name(car.spec)));
        lines.push(format!("Garage: {}", name(car.property)));
        lines.push(format!("Bay {}: Serial {:08X}", car.bay, car.serial));
        if review { lines.push("Permanent removal. No refund. Choose Keep to cancel.".into()); }
    } else {
        lines.push("Refresh to see eligible vehicles. Move away from the garage first.".into());
    }
    let mut hidden = Vec::new();
    let mut live = Vec::new();
    for (key, label) in BUTTONS {
        let show = match key {
            ROOT => true,
            NEXT | PREV => !review && s.cars.len() > 1,
            REVIEW => !review && selected.is_some(),
            CONFIRM => review && s.armed,
            _ => false,
        };
        if !show || (busy && key != ROOT) { hidden.push(key); }
        let label = if key != ROOT { label } else if review { "Keep vehicle" } else { "Refresh parked list" };
        live.push((key, menu::Live {
            button: Some(label.into()), price: Some("No charge".into()),
            lines: if key == ROOT { std::mem::take(&mut lines) } else { Vec::new() },
            disabled: busy || !show, ..Default::default()
        }));
    }
    (live, hidden)
}

fn within_review(start: u64, now: u64) -> bool {
    (DELAY..TIMEOUT).contains(&now.saturating_sub(start))
}

impl State {
    fn reset_list(&mut self) {
        self.cars.clear();
        self.index = 0;
        self.review = None;
        self.armed = false;
    }

    fn update(&mut self, now: u64, generation: u64, ready: bool, on_page: bool) {
        if !ready || self.generation != generation {
            self.reset_list();
            self.trial = None;
            self.generation = generation;
        }
        if let Some((car, start)) = self.review {
            if !on_page || now.saturating_sub(start) >= TIMEOUT || self.cars.get(self.index) != Some(&car) {
                self.review = None;
                self.armed = false;
            } else {
                if !self.armed && within_review(start, now) {
                    menu::focus_first_action(ROOT);
                    self.armed = true;
                }
            }
        }
    }

    // SAFETY: only on the script thread in the normal purchase dispatcher.
    unsafe fn action(&mut self, image: usize, original: usize, key: u32, now: u64) -> Result<String, String> {
        if self.pending.is_some() { return Err("Wait for garage confirmation.".into()); }
        if key == ROOT {
            if self.review.take().is_some() {
                self.armed = false;
                return Ok("Vehicle kept.".into());
            }
            self.reset_list();
            let mut cars = unsafe { removal::scan(image, original, 0) }?;
            if *TRIAL {
                cars.retain(|c| c.spec == BMX && Some(c.guid) == self.trial);
            }
            self.cars = cars;
            tracing::info!("vehicle manager: found {} eligible parked vehicles", self.cars.len());
            return Ok(if self.cars.is_empty() { "No eligible parked vehicles found.".into() } else { "Parked list refreshed.".into() });
        }
        let Some(&car) = self.cars.get(self.index) else { return Err("Refresh the parked list first.".into()) };
        if let Some((reviewed, start)) = self.review {
            if key != CONFIRM || !self.armed || !within_review(start, now) || reviewed != car {
                return Err("Check the vehicle and choose Keep or Remove.".into());
            }
            // Consume this review even on rejection. Never re-submit on timeout.
            self.reset_list();
            let request = unsafe { removal::submit(image, original, reviewed) }?;
            self.pending = Some((reviewed.spec, request));
            return Ok("Checking your garage.".into());
        }
        match key {
            NEXT | PREV => {
                let n = self.cars.len();
                self.index = (self.index + if key == NEXT { 1 } else { n - 1 }) % n;
                Ok(format!("Vehicle {} of {n}", self.index + 1))
            }
            REVIEW => {
                self.review = Some((car, now));
                self.armed = false;
                Ok("Check the serial. Permanent removal pays no refund.".into())
            }
            _ => Err("Review the vehicle first.".into()),
        }
    }
}

pub(super) unsafe fn act(image: usize, original: usize, key: u32, now: u64) {
    if let Some(spec) = request_spec(key) {
        if !crate::modsave::ready() {
            menu::status("Wait for your save to load.");
        } else if !hangar::owned() || !hangar::contains(spec) || !hangar::supported(spec) {
            menu::status("This aircraft is not in your hangar.");
        } else {
            tracing::info!("hangar: phone request for {spec:#010x}");
            hangar::request(spec);
        }
        return;
    }
    let on_page = *TRIAL || menu::showing_item(ROOT);
    let result = {
        let Ok(mut s) = UI.try_lock() else { return };
        let ready = crate::modsave::ready();
        s.update(now, crate::modsave::generation(), ready, on_page);
        if !on_page || !ready { return; }
        unsafe { s.action(image, original, key, now) }
    };
    match result {
        Ok(text) => menu::status(text),
        Err(text) => {
            tracing::info!("vehicle manager: {text}");
            menu::status(text);
        }
    }
}

pub(super) unsafe fn tick(image: usize, original: usize, now: u64) -> bool {
    let Ok(mut s) = UI.try_lock() else { return true };
    if let Some((spec, pending)) = &mut s.pending {
        let Some(result) = (unsafe { removal::poll(image, original, pending) }) else { return true };
        let spec = *spec;
        s.pending = None;
        drop(s);
        match result {
            Ok(()) => {
                tracing::info!("vehicle manager: removed spec {spec:#010x}");
                menu::status("Vehicle removed. No refund.");
            }
            Err(text) => {
                tracing::info!("vehicle manager: {text}");
                menu::status(text);
            }
        }
        return true;
    }
    if s.cars.is_empty() && !*TRIAL { return false; }
    let on_page = s.review.is_none() || *TRIAL || menu::showing_item(ROOT);
    s.update(now, crate::modsave::generation(), crate::modsave::ready(), on_page);
    if *TRIAL && s.trial.is_some() {
        let steps = [(25_000, ROOT), (30_000, REVIEW), (34_000, CONFIRM)];
        if let Some(&(at, key)) = steps.get(s.stage) {
            if menu::world_ms().is_some_and(|ms| ms >= at) {
                s.stage += 1;
                menu::ask(key);
            }
        }
    }
    false
}

// A single fixed regression sequence, only on the disposable harness copy.
// No command accepts a vehicle from an existing save or a user-supplied ID.
const BMX: u32 = 0x45b7_21d7;
static TRIAL: LazyLock<bool> = LazyLock::new(|| {
    std::env::var("LARP_VEHICLE_MANAGER").as_deref() == Ok("scan@w25|review@w30|confirm@w34")
        && std::env::var("LARP_SHOP_BUY").as_deref() == Ok("bmx,w8")
        && std::env::var_os("LARP_DATA_DIR").is_some_and(|p| {
            let p = std::path::Path::new(&p);
            p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("vk-services-removebike-"))
                && p.parent().is_some_and(|d| d.ends_with("larp-data"))
        })
});

pub(super) fn test_purchase(spec: u32, id: [u32; 4]) {
    if *TRIAL && spec == BMX && id != [0; 4] {
        let mut s = UI.lock().unwrap_or_else(|e| e.into_inner());
        s.generation = crate::modsave::generation();
        s.trial = Some(id);
        tracing::info!("vehicle manager: test purchase {id:08x?}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn aircraft_requests_cannot_be_purchases_or_road_deliveries() {
        let plane = 0xcb7d_618d;
        let request = crate::shopvalet::action_key(plane).unwrap();
        assert_eq!(request_spec(request), Some(plane));
        assert!(is_ours(request));
        assert!(!is_ours(plane));
        assert!(!is_ours(hangar::AIRFIELD));
        assert!(!is_ours(crate::shopvalet::action_key(BMX).unwrap()));
        assert_eq!(request_spec(CONFIRM), None);
    }
    #[test]
    fn no_accidental_double_press_or_late_confirmation() {
        assert!(!within_review(300, 300));
        assert!(!within_review(300, 1799));
        assert!(within_review(300, 1800));
        assert!(!within_review(300, 15_300));
    }
    #[test]
    fn only_manager_parent_is_listed() {
        assert_eq!(rows().iter().filter(|r| detail(r.key).unwrap().parent.is_none()).count(), 1);
        assert!(rows().iter().all(|e| is_ours(e.key) && !crate::shopphone::aircraft_spec(e.key)));
        assert!(super::super::garage_eligible(0x97f0_1789).is_err());
        assert!(super::super::garage_eligible(BMX).is_ok());
    }
}
