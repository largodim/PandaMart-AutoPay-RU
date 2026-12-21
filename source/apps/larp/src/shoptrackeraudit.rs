//! Opt-in stock inspection on the lot maker thread. One isolated vehicle
//! at a time. Never buy it, change its parts or select a nearby vehicle.
use super::*;
use std::sync::LazyLock;

const TRACKER: u32 = crate::shop::joaat(b"tracker");
const PERCH: [f32; 4] = [-45.42, 27.89, 64.0, 0.0];

struct Row {
    spec: u32,
    name: &'static str,
    model: u64,
}

fn rows() -> Option<Vec<Row>> {
    include_str!("vehicles.tsv").lines().map(|line| {
        let (id, name) = line.split_once('\t')?;
        let spec = u32::from_str_radix(id.trim_start_matches("0x"), 16).ok()?;
        // The Pumper has a different world model from the inventory name.
        let model = mm3(if name == "firetruk" { "firetruk2" } else { name });
        Some(Row { spec, name, model })
    }).collect()
}

enum Step {
    Request,
    Load,
    Make(usize, [u64; 4]),
    Inspect([u64; 2]),
    Cleanup([u64; 2], u32, Vec<u32>),
}

struct Audit {
    list: Vec<Row>,
    first: usize,
    end: usize,
    index: usize,
    step: Step,
    since: u64,
}

impl Audit {
    fn new(selection: &str) -> Option<Self> {
        let (a, b) = selection.split_once(',')?;
        let (first, count) = (a.parse::<usize>().ok()?, b.parse::<usize>().ok()?);
        let end = first.checked_add(count)?;
        let list = rows()?;
        if count == 0 || end > list.len() { return None; }
        Some(Self { list, first, end, index: first, step: Step::Request, since: 0 })
    }

    fn record(&mut self, status: &str, slot: u32, items: &[u32], deleted: bool) {
        let row = &self.list[self.index];
        tracing::info!("tracker audit: row {} spec {:08x} name {} model {:016x} status {status} slot {slot:08x} items {} [{}] deleted {deleted}",
            self.index, row.spec, row.name, row.model, items.len(), hexes(items));
        self.index += 1;
        self.step = Step::Request;
        if self.index == self.end {
            tracing::info!("tracker audit: done {} {}", self.first, self.end - self.first);
        }
    }

    /// # Safety
    /// Called only on the lot maker thread with the current script image.
    unsafe fn advance(&mut self, image: usize, native: usize, now: u64) {
        if self.index == self.end { return; }
        let key = self.list[self.index].model;
        let elapsed = now.saturating_sub(self.since);
        // SAFETY: same creation, pinning and release contract as the lot.
        unsafe {
            match &mut self.step {
                Step::Request => {
                    if script_pool(image).is_some_and(|(used, cap)| used >= cap as i32 - RESERVE_FOR_GAME) { return; }
                    if call(image + super::super::IS_MODEL_IN_CDIMAGE, &[key])[0] & 0xff == 0 {
                        self.record("unavailable", 0, &[], false);
                        return;
                    }
                    call(image + REQUEST_MODEL, &[key]);
                    self.since = now;
                    self.step = Step::Load;
                }
                Step::Load => {
                    if call(image + HAS_MODEL_LOADED, &[key])[0] & 0xff == 0 {
                        if elapsed < 6000 { return; }
                        call(image + MODEL_RELEASE, &[key]);
                        self.record("timeout", 0, &[], false);
                    } else if let Some((task, holder)) = start_vehicle(image, native, key, PERCH) {
                        self.since = now;
                        self.step = Step::Make(task, holder);
                    } else {
                        call(image + MODEL_RELEASE, &[key]);
                        self.record("failed", 0, &[], false);
                    }
                }
                Step::Make(task, holder) => {
                    let Some((entity, _)) = poll(image, *task, holder, self.since, now) else { return };
                    if entity == [0; 2] {
                        call(image + MODEL_RELEASE, &[key]);
                        self.record("failed", 0, &[], false);
                        return;
                    }
                    call(image + MISSION_ENTITY, &[entity[0], entity[1], 1, 1]);
                    call(image + FREEZE, &[entity[0], entity[1], 1]);
                    self.since = now;
                    self.step = Step::Inspect(entity);
                }
                Step::Inspect(entity) => {
                    if elapsed < 450 { return; }
                    if call(image + DOES_EXIST, entity)[0] & 0xff == 0 ||
                        call(image + super::super::GET_ENTITY_MODEL, entity)[0] as u32 != key as u32 {
                        call(image + MODEL_RELEASE, &[key]);
                        self.record("mismatch", 0, &[], false);
                        return;
                    }
                    let items = items_on(image, *entity);
                    if items.is_empty() && elapsed < 1400 { return; }
                    let slot = call(image + ITEM_IN_SLOT, &[entity[0], entity[1], u64::from(TRACKER)])[0] as u32;
                    let mut handle = *entity;
                    call(image + DELETE_VEHICLE, &[handle.as_mut_ptr() as u64]);
                    self.since = now;
                    self.step = Step::Cleanup(*entity, slot, items);
                }
                Step::Cleanup(entity, slot, items) => {
                    let gone = call(image + DOES_EXIST, entity)[0] & 0xff == 0;
                    if !gone && elapsed < 2000 { return; }
                    call(image + MODEL_RELEASE, &[key]);
                    let (slot, items) = (*slot, std::mem::take(items));
                    self.record(if items.is_empty() { "empty" } else { "ok" }, slot, &items, gone);
                    // Do not accumulate test vehicles if the game refuses deletion.
                    if !gone { self.index = self.end; }
                }
            }
        }
    }
}

static TEST: LazyLock<Option<Mutex<Audit>>> = LazyLock::new(|| {
    let selection = super::super::switch("LARP_TRACKER_AUDIT")?;
    Audit::new(&selection).map(Mutex::new)
});

/// # Safety
/// Same as the lot tick. All handles and tasks stay on its maker thread.
pub(super) unsafe fn tick(image: usize, s: &Rooms, now: u64, world: u64) {
    let Some(state) = TEST.as_ref() else { return };
    if world < 8500 { return; }
    let Some(maker) = s.maker.as_ref() else { return };
    // SAFETY: evaluation is confined to the maker thread.
    unsafe { state.lock().unwrap_or_else(|e| e.into_inner()).advance(image, maker.native, now) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_the_entire_catalog_and_checks_range() {
        let audit = Audit::new("0,147").unwrap();
        assert_eq!(audit.end, audit.list.len());
        assert_eq!(audit.list[55].name, "firetruk");
        assert_eq!(audit.list[55].model as u32, 0xf0776a5b);
        assert_eq!(audit.list[117].name, "submersible");
        assert_eq!(TRACKER, 0x8c570222);
        for (i, row) in audit.list.iter().enumerate() {
            assert_eq!(crate::shopvalet::action_key(row.spec).and_then(crate::shopvalet::vehicle_key), Some(row.spec));
            if i != 55 { assert_eq!(Some(row.model), crate::shopvalet::vehicle_model(row.spec)); }
        }
        assert_eq!(Audit::new("146,1").unwrap().index, 146);
        for bad in ["", "0", "-1,2", "0,0", "1,147", "0,1,2", "1,18446744073709551615"] {
            assert!(Audit::new(bad).is_none());
        }
    }
}
