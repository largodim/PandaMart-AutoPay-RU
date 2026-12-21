//! The phone only sees the cars on file. No world handles or ownership
//! requests pass through the browser.

use std::sync::{Arc, Mutex};

pub const LOT: u32 = 0x504c_00ff;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Vehicle {
    /// Zero based, like the save. The player sees 1 through 100.
    pub bay: usize,
    pub model: u64,
    pub name: String,
    pub plate: String,
}

impl Vehicle {
    pub fn number(&self) -> usize {
        self.bay + 1
    }

    pub fn matches(&self, query: &str) -> bool {
        if query.is_empty() {
            return true;
        }
        let q = plain(query);
        self.number().to_string().contains(&q) || plain(&self.name).contains(&q) || plain(&self.plate).contains(&q)
    }

    pub fn continuations(&self, query: &str, out: &mut std::collections::BTreeSet<char>) {
        // Compare every offset, including overlapping matches in plates such as 1112.
        for field in [self.number().to_string(), plain(&self.name), plain(&self.plate)] {
            for i in 0..field.len().saturating_sub(query.len()) {
                if let Some(rest) = field[i..].strip_prefix(query) {
                    out.insert(rest.as_bytes()[0] as char);
                }
            }
        }
    }
}

fn plain(s: &str) -> String {
    s.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_uppercase()).collect()
}

#[derive(Default, Debug, PartialEq, Eq)]
pub struct Inventory {
    pub bays: usize,
    pub cars: Vec<Vehicle>,
    pub marked: Option<usize>,
}

static VIEW: Mutex<Option<Arc<Inventory>>> = Mutex::new(None);
static REQUEST: Mutex<Option<Vehicle>> = Mutex::new(None);

pub fn publish(next: Inventory) {
    {
        let mut view = VIEW.lock().unwrap_or_else(|e| e.into_inner());
        if view.as_deref() == Some(&next) {
            return;
        }
        *view = Some(Arc::new(next));
    }
    // Never hold VIEW while taking the app lock. Input reads in the other order.
    super::super::phoneapp::refresh();
}

pub fn inventory() -> Arc<Inventory> {
    VIEW.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default()
}

pub fn toggle(car: &Vehicle) {
    *REQUEST.lock().unwrap_or_else(|e| e.into_inner()) = Some(car.clone());
}

pub fn take_request() -> Option<Vehicle> {
    REQUEST.lock().unwrap_or_else(|e| e.into_inner()).take()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn match_model_plate_or_the_number_on_the_sign() {
        let car = Vehicle { bay: 99, model: 1, name: "Baller ST-D".into(), plate: "BK0  82G".into() };
        assert!(car.matches("lerstD"));
        assert!(car.matches("k08"));
        assert!(car.matches("100"));
        assert!(!car.matches("99"));
        assert!(!car.matches("Sultan"));
    }
}
