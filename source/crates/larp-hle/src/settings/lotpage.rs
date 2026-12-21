//! A controller search. Only offer letters and digits which still have a hit.
//! This works in the phone's normal input loop without capturing the keyboard.

use super::{AT, App, BACK, CONFIRM, DOWN, LEFT, Level, NEXT_PAGE, PREV_PAGE, Page, RIGHT, Row, RowKind, UP, moved, shop};
use shop::lotlist::{self, Inventory, Vehicle};

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
enum Sort {
    #[default]
    Bay,
    Model,
    Plate,
}

impl Sort {
    fn label(self) -> &'static str {
        match self {
            Self::Bay => "Bay",
            Self::Model => "Model",
            Self::Plate => "Plate",
        }
    }

    fn step(self, reverse: bool) -> Self {
        match (self, reverse) {
            (Self::Bay, false) | (Self::Plate, true) => Self::Model,
            (Self::Model, false) | (Self::Bay, true) => Self::Plate,
            _ => Self::Bay,
        }
    }
}

#[derive(Default)]
pub(super) struct Browser {
    pub(super) open: bool,
    query: String,
    letter: usize,
    sort: Sort,
    at: usize,
}

const SEARCH: usize = 0;
const SORT: usize = 1;
const FIRST: usize = 2;

impl Browser {
    fn found<'a>(&self, inv: &'a Inventory) -> Vec<&'a Vehicle> {
        let mut rows: Vec<_> = inv.cars.iter().filter(|c| c.matches(&self.query)).collect();
        match self.sort {
            Sort::Bay => rows.sort_by_key(|c| c.bay),
            Sort::Model => rows.sort_by_cached_key(|c| (c.name.to_lowercase(), c.bay)),
            Sort::Plate => rows.sort_by_cached_key(|c| (c.plate.is_empty(), c.plate.to_uppercase(), c.bay)),
        }
        rows
    }

    fn letters(&self, found: &[&Vehicle]) -> Vec<char> {
        let mut letters = std::collections::BTreeSet::new();
        for c in found {
            c.continuations(&self.query, &mut letters);
        }
        letters.into_iter().collect()
    }

    fn input(&mut self, inv: &Inventory, act: u32) {
        let found = self.found(inv);
        let n = FIRST + found.len();
        self.at = self.at.min(n - 1);
        if act & BACK != 0 {
            if self.at == SEARCH && !self.query.is_empty() {
                self.query.pop();
                self.letter = 0;
            } else {
                self.open = false;
            }
        } else if inv.cars.is_empty() {
            self.at = SEARCH;
            self.query.clear();
        } else if act & (UP | DOWN | PREV_PAGE | NEXT_PAGE) != 0 {
            self.at = moved(self.at, n, act);
        } else if self.at == SEARCH {
            let letters = self.letters(&found);
            if !letters.is_empty() {
                let count = letters.len();
                self.letter %= count;
                if act & LEFT != 0 {
                    self.letter = (self.letter + count - 1) % count;
                } else if act & RIGHT != 0 {
                    self.letter = (self.letter + 1) % count;
                } else if act & CONFIRM != 0 {
                    self.query.push(letters[self.letter]);
                    self.letter = 0;
                }
            }
        } else if self.at == SORT && act & (CONFIRM | LEFT | RIGHT) != 0 {
            self.sort = self.sort.step(act & LEFT != 0);
        } else if act & CONFIRM != 0 {
            if let Some(c) = self.at.checked_sub(FIRST).and_then(|i| found.get(i)) {
                lotlist::toggle(c);
            }
        } else {
            self.at = moved(self.at, n, act);
        }
    }
}

pub(super) fn act(a: &mut App, act: u32) -> bool {
    let b = &mut a.lot;
    if !b.open && (a.level != Level::Item || a.item != lotlist::LOT || a.item_at != 0 || act & CONFIRM == 0) {
        return false;
    }
    let inv = lotlist::inventory();
    if b.open {
        b.input(&inv, act);
    } else if inv.bays != 0 && shop::live(a.item).price.as_deref() == Some("Owned") {
        *b = Browser { open: true, at: if inv.cars.is_empty() { SEARCH } else { FIRST }, ..Browser::default() };
        a.notice = None;
    } else {
        return false;
    }
    let label = if !b.open {
        "Parking lot".to_owned()
    } else if b.at == SEARCH {
        "Search".to_owned()
    } else if b.at == SORT {
        "Sort".to_owned()
    } else {
        b.found(&inv).get(b.at - FIRST).map_or_else(String::new, |c| format!("Bay {} {}", c.number(), c.name))
    };
    tracing::info!("phone shop: at {label} (parking lot)");
    *AT.lock().unwrap_or_else(|e| e.into_inner()) = label;
    true
}

pub(super) fn page(a: &mut App, money: Option<String>, notice: Option<String>, notice_refused: bool) -> Page {
    let b = &mut a.lot;
    let inv = lotlist::inventory();
    let found = b.found(&inv);
    b.at = b.at.min(SORT + found.len());
    let mut p = Page {
        title: "Parked vehicles".into(),
        back: true,
        back_to: Some("Parking lot".into()),
        kicker: Some(format!("Vice Dock · {} of {} bays used", inv.cars.len(), inv.bays)),
        notice,
        notice_refused,
        money,
        ..Page::default()
    };
    if inv.cars.is_empty() {
        b.at = SEARCH;
        b.query.clear();
        let text =
            if inv.bays == 0 { "You do not own the parking lot." } else { "No vehicles parked. Stop a street vehicle at Vice Dock and hold Y." };
        p.rows.push(Row { detail: Some(text.into()), ..Row::of(RowKind::Note, None, "") });
        return p;
    }
    let searching = b.at == SEARCH;
    let letters = b.letters(&found);
    let next = letters.get(b.letter % letters.len().max(1));
    let label = if b.query.is_empty() { "Search".into() } else { b.query.clone() };
    p.rows.push(Row {
        value: if searching { next.map(|letter| format!("< {letter} >")) } else { Some(format!("{} found", found.len())) },
        detail: Some(if searching { format!("{} found", found.len()) } else { "Model, plate or bay".into() }),
        ..Row::item(None, label)
    });
    p.rows.push(Row { value: Some(b.sort.label().into()), ..Row::item(None, "Sort by") });
    for c in &found {
        let mut plate = if c.plate.is_empty() { "No plate".to_owned() } else { c.plate.clone() };
        if inv.marked == Some(c.bay) {
            plate.push_str(" · Marked");
        }
        p.rows.push(Row { value: Some(format!("Bay {}", c.number())), detail: Some(plate), ..Row::item(None, c.name.clone()) });
    }
    if found.is_empty() {
        p.rows.push(Row { detail: Some("No matches. Press B on Search to erase a character.".into()), ..Row::of(RowKind::Note, None, "") });
    }
    p.chosen = Some(b.at);
    p.footer = Some(
        match b.at {
            SEARCH if next.is_none() => "B erases. Down shows the results.",
            SEARCH => "Left or right to choose. A adds a letter or digit. B erases.",
            SORT => "A changes the order. Up to search.",
            i if inv.marked == Some(found[i - FIRST].bay) => "A removes the mark. LB or RB jumps 8.",
            _ => "A marks the bay on the map. LB or RB jumps 8.",
        }
        .into(),
    );
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    fn full() -> Inventory {
        Inventory {
            bays: 100,
            cars: (0..100).rev().map(|bay| Vehicle { bay, name: "Baller ST-D".into(), model: 1, plate: format!("PM {bay:02}") }).collect(),
            marked: None,
        }
    }

    #[test]
    fn every_bay_is_reachable_by_number_and_plate() {
        let inv = full();
        for i in 0..100 {
            let mut b = Browser::default();
            for ch in format!("PM{i:02}").chars() {
                let choices = b.letters(&b.found(&inv));
                b.letter = choices.iter().position(|c| *c == ch).unwrap();
                b.input(&inv, CONFIRM);
            }
            assert_eq!(b.found(&inv).len(), 1);
            assert_eq!(b.found(&inv)[0].bay, i);
        }
        let b = Browser { query: "100".into(), ..Browser::default() };
        assert_eq!(b.found(&inv)[0].number(), 100);
    }

    #[test]
    fn page_jumps_wrap_and_erase_are_separate() {
        let inv = full();
        let mut b = Browser { open: true, ..Browser::default() };
        b.input(&inv, UP);
        assert_eq!(b.at, 101);
        b.input(&inv, PREV_PAGE);
        assert_eq!(b.at, 93);
        b.input(&inv, NEXT_PAGE);
        b.input(&inv, DOWN);
        b.input(&inv, CONFIRM);
        assert_eq!(b.query.len(), 1);
        b.input(&inv, BACK);
        assert!(b.open && b.query.is_empty());
        b.input(&inv, BACK);
        assert!(!b.open);
    }
}
