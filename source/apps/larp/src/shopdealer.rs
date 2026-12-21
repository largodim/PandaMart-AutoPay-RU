//! A private counter at the parked Stockade. The phone orders a visit only.
//! UI, ownership reads and payment all run on the same maker script.
use super::{TASK_PIN, TASK_UNPIN, call, dealer_truck as truck, read, token_of, with_program};
use crate::{
    modaddr::Addr,
    modsave, shopconfig,
    shophome::wardrobe,
    shopmoney::{self, Ask, money},
    shopprompt::{self, Source},
};
use larp_hle::settings::shop as ui;
use std::sync::Mutex;

#[path = "shopdealerluxury.rs"]
mod luxury;
#[path = "shopdealerstock.rs"]
mod stock;

pub(crate) const KEY: u32 = 0x504d_444c;
pub(crate) const NAME: &str = "Arms & Atelier";

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Weapon,
    Ammo,
    Garment(u8),
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Product {
    pub(crate) id: u32,
    pub(crate) category: &'static str,
    pub(crate) name: &'static str,
    pub(crate) count: u32,
    pub(crate) price: u32,
    kind: Kind,
}
impl Product {
    pub(crate) fn customer(self) -> &'static str {
        match self.kind {
            Kind::Garment(1) => "Jason",
            Kind::Garment(2) => "Lucia",
            _ => "Both",
        }
    }
    fn label(self) -> String {
        if self.count == 1 {
            self.name.into()
        } else {
            format!("{} x{}", self.name, self.count)
        }
    }
    fn available(self, character: u32) -> bool {
        match self.kind {
            Kind::Garment(body) => matches!((body, character), (1, 0x072b_3ff4) | (2, 0xd058_819f)),
            _ => true,
        }
    }
}

pub(crate) fn garment_ids() -> impl ExactSizeIterator<Item = u32> {
    luxury::LUXURY.iter().map(|row| row.0)
}

pub(crate) fn catalog() -> impl Iterator<Item = Product> {
    stock::STOCK
        .iter()
        .map(|&(id, category, name, count, price)| Product {
            id,
            category,
            name,
            count,
            price,
            kind: if category == "Ammo" {
                Kind::Ammo
            } else {
                Kind::Weapon
            },
        })
        .chain(
            luxury::LUXURY
                .iter()
                .map(|&(id, body, category, name, price)| Product {
                    id,
                    category,
                    name,
                    count: 1,
                    price,
                    kind: Kind::Garment(body),
                }),
        )
}

const CHARACTER: Addr = Addr(0x450_0a90);
const GIVE: Addr = Addr(0x4a8_7f20);
const MAX: Addr = Addr(0x4a8_42e0);
const AMMO: Addr = Addr(0x4a8_4f50);
const AMMO_TYPE: Addr = Addr(0x4a8_4fb0);
const HAS: Addr = Addr(0x4a8_81d0);
const CARRY: Addr = Addr(0x4a8_92b0);
const VALID: Addr = Addr(0x4a8_ba90);
const SET_AMMO: Addr = Addr(0x4a9_0910);
// VI_GIVE_ITEM_TO_PED_ASYNC uses its own closed task type. Resolve the
// Native module's local token by hash, as the game's item scripts do.
const GIVE_ITEM_TASK: u64 = 0x8dd8_5191_8fcd_cca4;
type Ped = [u64; 2];

#[derive(Clone, Copy, Debug, PartialEq)]
struct Buyer {
    save: u64,
    ped: Ped,
    character: u32,
    inv: u32,
}
impl Buyer {
    unsafe fn current(image: usize, ped: Ped) -> Option<Self> {
        if !modsave::ready() || ped == [0; 2] {
            return None;
        }
        unsafe {
            let inv = call(image + crate::shop::INVENTORY_ID_FROM_PED, &ped)[0] as u32;
            let character = call(image + CHARACTER, &[0])[0] as u32;
            (inv != 0 && inv != u32::MAX && matches!(character, 0x072b_3ff4 | 0xd058_819f))
                .then_some(Self {
                    save: modsave::generation(),
                    ped,
                    character,
                    inv,
                })
        }
    }
    // A respawn can replace the ped handle. The inventory and protagonist
    // still have to match the one that confirmed the order.
    fn same_owner(self, other: Self) -> bool {
        self.save == other.save && self.character == other.character && self.inv == other.inv
    }

    unsafe fn has(self, image: usize, spec: u32) -> bool {
        let [a, b] = self.ped;
        unsafe {
            call(image + HAS, &[a, b, spec.into(), 0, 0])[0] & 255 != 0
                || call(image + CARRY, &[a, b, spec.into()])[0] & 255 != 0
        }
    }
    unsafe fn quantity(self, image: usize, p: Product) -> Option<u32> {
        let [a, b] = self.ped;
        unsafe {
            match p.kind {
                Kind::Weapon => Some(u32::from(self.has(image, p.id))),
                Kind::Garment(_) => {
                    wardrobe::dealer_owned(image, self.inv, self.character, p.id).map(u32::from)
                }
                Kind::Ammo => {
                    u32::try_from(call(image + AMMO, &[a, b, p.id.into()])[0] as i32).ok()
                }
            }
        }
    }
    unsafe fn ammo_cap(self, image: usize, id: u32) -> Option<u32> {
        let [a, b] = self.ped;
        unsafe {
            for gun in catalog().filter(|g| g.kind == Kind::Weapon) {
                let spec = u64::from(gun.id);
                if call(image + VALID, &[spec])[0] & 255 == 0
                    || !self.has(image, gun.id)
                    || call(image + AMMO_TYPE, &[a, b, spec])[0] as u32 != id
                {
                    continue;
                }
                let mut cap = 0u64;
                if call(
                    image + MAX,
                    &[a, b, std::ptr::addr_of_mut!(cap) as u64, spec],
                )[0] & 255
                    != 0
                    && (1..=i32::MAX as u64).contains(&cap)
                {
                    return Some(cap as u32);
                }
            }
        }
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Delivery {
    Ammo { before: u32, after: u32 },
    Wardrobe,
    Item { token: u32 },
}

fn pack(before: u32, count: u32, cap: u32) -> Option<Delivery> {
    let after = before.checked_add(count)?;
    (after <= cap && after > before).then_some(Delivery::Ammo { before, after })
}

unsafe fn check(
    image: usize,
    native: usize,
    b: Buyer,
    p: Product,
) -> Result<Delivery, &'static str> {
    let required: &[Addr] = match p.kind {
        Kind::Weapon => &[HAS, CARRY, VALID, GIVE, TASK_PIN, TASK_UNPIN],
        Kind::Ammo => &[HAS, CARRY, VALID, AMMO_TYPE, AMMO, SET_AMMO, MAX],
        Kind::Garment(_) => &[crate::shop::ADD_REQUEST],
    };
    if !p.available(b.character) || required.iter().any(|&a| image + a == 0) {
        return Err("Unavailable in this game.");
    }
    unsafe {
        if !shopmoney::inventory_ready(image, b.inv) {
            return Err("Inventory not ready.");
        }
        if p.kind == Kind::Weapon && call(image + VALID, &[p.id.into()])[0] & 255 == 0 {
            return Err("Unavailable weapon.");
        }
        let have = b.quantity(image, p).ok_or("Cannot verify inventory.")?;
        if p.kind == Kind::Ammo {
            let cap = b
                .ammo_cap(image, p.id)
                .ok_or("You need a compatible firearm.")?;
            return pack(have, p.count, cap).ok_or("No room for the full pack.");
        }
        if have != 0 {
            return Err("Already owned.");
        }
        if matches!(p.kind, Kind::Garment(_)) {
            return (p.count == 1 && shopmoney::garment_ready(image, p.id))
                .then_some(Delivery::Wardrobe)
                .ok_or("Wardrobe delivery unavailable.");
        }
    }
    token_of(native, GIVE_ITEM_TASK)
        .filter(|_| p.count == 1)
        .map(|token| Delivery::Item { token })
        .ok_or("Delivery unavailable.")
}

// The item task is not an entity. Pin it on the maker thread until completion,
// but never infer ownership from a return pointer or task state alone.
struct Task {
    address: usize,
    pin: [u64; 4],
}
impl Task {
    fn args([a, b]: Ped, p: Product, token: u32) -> Option<[u64; 10]> {
        // Single-item pickup, with no drop or removal in the upper word.
        let fit = match p.kind {
            Kind::Weapon => 1,
            Kind::Ammo | Kind::Garment(_) => return None,
        };
        Some([
            a,
            b,
            0,
            0,
            p.id.into(),
            // One item uses the engine's default amount. The low word is
            // the mode (2), the high word the signed count (-1).
            0xffff_ffff_0000_0002,
            0xe4df_46d5_0000_0000,
            fit,
            0,
            u64::from(token),
        ])
    }
    unsafe fn start(image: usize, native: usize, b: Buyer, p: Product, token: u32) -> Option<Self> {
        let args = Self::args(b.ped, p, token)?;
        unsafe {
            with_program(image, native, || {
                let address = call(image + GIVE, &args)[0] as usize;
                if address < 0x10000 {
                    return None;
                }
                let state = read(address, 0x40)?[0x12];
                let mut pin = [0; 4];
                let hold: extern "win64" fn(*mut u64, u64) = std::mem::transmute(image + TASK_PIN);
                hold(pin.as_mut_ptr(), address as u64);
                tracing::info!(
                    "dealer: item {:#010x} task type {token:#x}, initial state {state}, pinned {}",
                    p.id, pin[0] as u32 != 0
                );
                (pin[0] as u32 != 0).then_some(Self { address, pin })
            })
            .flatten()
        }
    }
    unsafe fn release(mut self, image: usize) {
        let unpin: extern "win64" fn(*mut u64) = unsafe { std::mem::transmute(image + TASK_UNPIN) };
        unpin(self.pin.as_mut_ptr());
    }
}

enum Phase {
    Paying(u64),
    Submit,
    Verify {
        task: Option<Task>,
        request: Option<u32>,
        since: u64,
        next: u64,
    },
    Refund {
        left: u32,
        ticket: Option<u64>,
        next: u64,
    },
}
struct Order {
    buyer: Buyer,
    product: Product,
    delivery: Delivery,
    phase: Phase,
}

impl Order {
    unsafe fn start(image: usize, native: usize, buyer: Buyer, p: Product) -> Result<Self, String> {
        let delivery = unsafe { check(image, native, buyer, p) }?;
        let phase = if p.price == 0 {
            Phase::Submit
        } else {
            let ticket = unsafe {
                shopmoney::start(
                    image,
                    buyer.inv,
                    Ask::Charge(p.price),
                    shopmoney::DEALER_PURCHASE,
                )
            }?;
            Phase::Paying(ticket)
        };
        tracing::info!(
            "dealer: confirmed {} ({:#010x}) for ${}",
            p.name,
            p.id,
            p.price
        );
        Ok(Self {
            buyer,
            product: p,
            delivery,
            phase,
        })
    }

    fn refund(&mut self, amount: u32) -> Option<String> {
        if amount == 0 {
            return Some("Delivery failed. No charge.".into());
        }
        self.phase = Phase::Refund {
            left: amount,
            ticket: None,
            next: 0,
        };
        None
    }

    // A ticket is consumed once. Walking away closes the controls immediately,
    // but does not discard a pending payment, delivery or refund.
    unsafe fn advance(
        &mut self,
        image: usize,
        native: usize,
        current: Option<Buyer>,
        at_counter: bool,
        now: u64,
    ) -> Option<String> {
        let p = self.product;
        let b = self.buyer;
        unsafe {
            match &mut self.phase {
                Phase::Paying(id) => {
                    let result = shopmoney::take(*id)?;
                    if !result.charged() {
                        if result.charged_some() {
                            let taken = (-result.delta()).min(i64::from(p.price)) as u32;
                            return self.refund(taken);
                        }
                        return Some(format!("Order declined. {}", result.why()));
                    }
                    self.phase = Phase::Submit;
                }
                Phase::Submit => {}
                Phase::Verify { task, request, since, next } => {
                    if now < *next {
                        return None;
                    }
                    *next = now + 250;
                    let elapsed = now.saturating_sub(*since);
                    let have = current
                        .filter(|c| c.same_owner(b) && shopmoney::inventory_ready(image, c.inv))
                        .and_then(|c| c.quantity(image, p));
                    let wanted = match self.delivery {
                        Delivery::Ammo { after, .. } => after,
                        Delivery::Item { .. } | Delivery::Wardrobe => 1,
                    };
                    let delivered = have == Some(wanted);
                    if let Some(id) = *request {
                        if have.is_some() {
                            let end = shopmoney::request_end(image, b.inv, id.into());
                            if matches!(end, Some((5 | 6, _))) || (end.is_none() && elapsed >= 3500) {
                                tracing::info!("dealer: wardrobe request {id:#x} ended {end:?}");
                                *request = None;
                            }
                        }
                    }
                    let finished = request.is_none() && task.as_ref().is_none_or(|t| {
                        read(t.address + 0x12, 1).is_some_and(|bytes| matches!(bytes[0], 5..=7))
                    });
                    // Missing inventory during character switches, or a task
                    // still in progress, is not proof of a failed purchase.
                    if !delivered && (!finished || elapsed < 3500 || have.is_none()) {
                        if elapsed > 15_000 {
                            *next = now + 2000;
                        }
                        return None;
                    }
                    if let Some(t) = task.take() {
                        t.release(image);
                    }
                    tracing::info!(
                        "dealer: {} verified count {:?}, expected {wanted}",
                        p.name,
                        have
                    );
                    if delivered {
                        let where_to = if matches!(p.kind, Kind::Garment(_)) {
                            "In your wardrobe"
                        } else {
                            "Purchased"
                        };
                        return Some(format!("{where_to}    {}", p.label()));
                    }
                    return self.refund(p.price);
                }
                Phase::Refund { left, ticket, next } => {
                    if let Some(id) = *ticket {
                        let outcome = shopmoney::take(id)?;
                        *ticket = None;
                        *left = left.saturating_sub(outcome.paid_in() as u32);
                        if *left == 0 {
                            return Some("Order cancelled. Payment returned.".into());
                        }
                        *next = now + 2500;
                    }
                    if now >= *next
                        && current.is_some_and(|c| {
                            c.same_owner(b) && shopmoney::inventory_ready(image, c.inv)
                        })
                    {
                        match shopmoney::start(
                            image,
                            b.inv,
                            Ask::Income(*left),
                            shopmoney::DEALER_REFUND,
                        ) {
                            Ok(id) => *ticket = Some(id),
                            Err(reason) => {
                                tracing::warn!(
                                    "dealer: waiting to return ${} for {}: {reason}",
                                    *left,
                                    p.name
                                );
                                *next = now + 2500;
                            }
                        }
                    }
                    return None;
                }
            }
            if !at_counter || current != Some(b) || check(image, native, b, p) != Ok(self.delivery)
            {
                return self.refund(p.price);
            }
            let mut request = None;
            let task = match self.delivery {
                Delivery::Item { token } => Task::start(image, native, b, p, token),
                Delivery::Wardrobe => {
                    let Some(add) = wardrobe::dealer_add(image, b.inv, b.character, p.id) else {
                        return self.refund(p.price);
                    };
                    let id = call(image + crate::shop::ADD_REQUEST, &[b.inv.into(), add as u64])[0] as u32;
                    tracing::info!("dealer: item {:#010x} wardrobe request {id:#x}", p.id);
                    request = (id != 0 && id != u32::MAX).then_some(id);
                    None
                }
                Delivery::Ammo { after, .. } => {
                    call(
                        image + SET_AMMO,
                        &[b.ped[0], b.ped[1], p.id.into(), after.into(), 0],
                    );
                    if b.quantity(image, p) == Some(after) {
                        return Some(format!("Purchased    {}", p.label()));
                    }
                    None
                }
            };
            self.phase = Phase::Verify {
                task,
                request,
                since: now,
                next: now + 100,
            };
            None
        }
    }
}

// The same game HUD and left/right, confirm and back controls as the home
// wardrobe. Buying always requires a separate review and a fresh confirmation.
#[derive(PartialEq, Debug, Clone, Copy)]
enum Page {
    Categories,
    Items,
    Review,
}
struct Counter {
    buyer: Buyer,
    pages: Vec<Vec<Product>>,
    page: Page,
    group: usize,
    item: usize,
    confirm_after: u64,
    last: u64,
    notice: Option<(String, u64)>,
}
impl Counter {
    fn new(buyer: Buyer, now: u64) -> Self {
        let mut pages: Vec<Vec<Product>> = Vec::new();
        for mut p in catalog().filter(|p| p.available(buyer.character)) {
            p.price = if ui::free() {
                0
            } else {
                shopconfig::dealer_price(p.id, p.price)
            };
            if let Some(page) = pages.iter_mut().find(|g| g[0].category == p.category) {
                page.push(p);
            } else {
                pages.push(vec![p]);
            }
        }
        Self {
            buyer,
            pages,
            page: Page::Categories,
            group: 0,
            item: 0,
            confirm_after: now + 250,
            last: now,
            notice: None,
        }
    }

    fn focus(&self) -> Product {
        self.pages[self.group][self.item]
    }

    fn key(&mut self, key: u32, now: u64) -> Action {
        if key == 0 {
            return Action::Wait;
        }
        self.last = now;
        if key & ui::CHOOSE_B != 0 {
            self.notice = None;
            self.page = match self.page {
                Page::Categories => return Action::Exit,
                Page::Items => Page::Categories,
                Page::Review => Page::Items,
            };
            return Action::Wait;
        }
        if key & (ui::CHOOSE_LEFT | ui::CHOOSE_RIGHT) != 0 {
            self.notice = None;
            if self.page == Page::Review {
                self.page = Page::Items;
            }
            let (index, n) = if self.page == Page::Categories {
                self.item = 0;
                (&mut self.group, self.pages.len())
            } else {
                (&mut self.item, self.pages[self.group].len())
            };
            *index = (*index + if key & ui::CHOOSE_LEFT != 0 { n - 1 } else { 1 }) % n;
        } else if key & ui::CHOOSE_A != 0 && now >= self.confirm_after {
            self.confirm_after = now + 300;
            if self.notice.take().is_some() {
                return Action::Wait;
            }
            match self.page {
                Page::Categories => self.page = Page::Items,
                Page::Items => self.page = Page::Review,
                Page::Review => {
                    self.page = Page::Items;
                    return Action::Purchase;
                }
            }
        }
        Action::Wait
    }

    fn line(&mut self, now: u64) -> String {
        if let Some((line, until)) = &self.notice {
            if now < *until {
                return line.clone();
            }
            self.notice = None;
        }
        let p = self.focus();
        match self.page {
            Page::Categories => format!(
                "{} / {}    {} ({})    Left/Right    A  Browse    B  Leave",
                self.group + 1,
                self.pages.len(),
                p.category,
                self.pages[self.group].len()
            ),
            Page::Items => format!(
                "{} / {}    {}   {}    A  Review    B  Back",
                self.item + 1,
                self.pages[self.group].len(),
                p.label(),
                money(i64::from(p.price))
            ),
            Page::Review => format!(
                "{}    A  Buy for {}    B  Cancel",
                p.label(),
                money(i64::from(p.price))
            ),
        }
    }
}
#[derive(Debug, PartialEq)]
enum Action {
    Wait,
    Exit,
    Purchase,
}

static STATE: Mutex<(Option<Counter>, Option<Order>)> = Mutex::new((None, None));

fn close(counter: &mut Option<Counter>) {
    if counter.take().is_some() {
        ui::set_chooser(false);
        shopprompt::offer(Source::ArmsDealer, None);
    }
    truck::close_shop();
}

/// # Safety
/// On the current world maker's script thread, with the live player handle.
pub(super) unsafe fn tick(image: usize, native: usize, me: Ped, now: u64, open: bool) {
    let Ok(mut state) = STATE.try_lock() else {
        return;
    };
    let (counter, order) = &mut *state;
    if !open && counter.is_none() && order.is_none() {
        return;
    }
    let buyer = unsafe { Buyer::current(image, me) };
    let near = truck::shopping() && !ui::phone() && ui::screen() == ui::Screen::Away;
    if order
        .as_ref()
        .is_some_and(|o| o.buyer.save != modsave::generation())
    {
        // The previous world's inventory and pin are no longer valid.
        *order = None;
    }
    if counter.as_ref().is_some_and(|c| {
        !near
            || Some(c.buyer) != buyer
            || !ui::chooser_on()
            || (order.is_none() && now.saturating_sub(c.last) > 90_000)
    }) {
        tracing::info!("dealer: closing counter, near {near}, buyer unchanged {}, chooser {}",
            counter.as_ref().is_some_and(|c| Some(c.buyer) == buyer), ui::chooser_on());
        close(counter);
    }
    if open && counter.is_none() {
        if let Some(b) = buyer.filter(|_| near && !ui::chooser_on()) {
            *counter = Some(Counter::new(b, now));
            ui::set_chooser(true);
        } else {
            truck::close_shop();
            ui::status("Dealer unavailable. Finish other interactions first.");
        }
    }

    if let Some(o) = order {
        if let Some(message) = unsafe { o.advance(image, native, buyer, counter.is_some() && truck::can_checkout(), now) } {
            tracing::info!("dealer: {message}");
            ui::status(message.clone());
            if let Some(c) = counter.as_mut() {
                c.notice = Some((message, now + 3200));
                c.last = now;
            }
            *order = None;
        }
    }
    let Some(c) = counter.as_mut() else {
        return;
    };
    ui::chooser_keep();
    let key = ui::chooser_take();
    let line = if let Some(o) = order {
        if key & ui::CHOOSE_B != 0 {
            close(counter);
            return;
        }
        match o.phase {
            Phase::Refund { .. } => "Returning payment...",
            Phase::Paying(_) => "Processing payment...",
            _ => "Checking delivery...",
        }
        .into()
    } else {
        match c.key(key, now) {
            Action::Exit => {
                close(counter);
                return;
            }
            Action::Purchase if !truck::can_checkout() => {
                c.page = Page::Review;
                c.notice = Some(("Move closer to the dealer's window.".into(), now + 1500));
            }
            Action::Purchase => match unsafe { Order::start(image, native, c.buyer, c.focus()) } {
                Ok(o) => {
                    *order = Some(o);
                    c.notice = Some(("Checking order...".into(), now + 1000));
                }
                Err(reason) => {
                    c.notice = Some((reason, now + 3200));
                }
            },
            Action::Wait => {}
        }
        c.line(now)
    };
    shopprompt::offer(Source::ArmsDealer, Some((0., line)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    fn shopper(character: u32) -> Counter {
        Counter::new(
            Buyer {
                character,
                ped: [1, 2],
                save: 1,
                inv: 2,
            },
            0,
        )
    }

    #[test]
    fn all_items_have_unique_keys_valid_pack_sizes_and_prices() {
        let mut ids = BTreeSet::from([KEY]);
        for p in catalog() {
            assert!(ids.insert(p.id) && p.id != 0 && p.price > 0 && p.price <= 1_000_000_000);
            assert!(!p.name.is_empty() && !p.category.is_empty());
            assert_eq!(p.count > 1, p.kind == Kind::Ammo);
        }
        assert_eq!(ids.len(), 172);
        assert!(!include_str!("vehicles.tsv").contains("0x504d444c"));
    }

    #[test]
    fn only_weapons_use_the_give_task_and_garments_have_distinct_delivery_costs() {
        assert_eq!(GIVE_ITEM_TASK, 0x8dd851918fcdcca4);
        let garments: BTreeSet<_> = garment_ids().collect();
        assert_eq!(garments.len(), 100);
        let mut totals = [0; 3];
        for p in catalog() {
            let args = Task::args([10, 20], p, 0x8c4);
            assert_eq!(garments.contains(&p.id), matches!(p.kind, Kind::Garment(_)));
            let fit = match p.kind {
                Kind::Weapon => {
                    totals[0] += 1;
                    1
                }
                Kind::Garment(_) => {
                    totals[1] += 1;
                    assert!(args.is_none());
                    continue;
                }
                Kind::Ammo => {
                    totals[2] += 1;
                    assert!(args.is_none());
                    continue;
                }
            };
            assert_eq!(p.count, 1);
            assert_eq!(args, Some([
                10, 20, 0, 0, u64::from(p.id), (u64::from(u32::MAX) << 32) | 2,
                0xe4df46d5 << 32, fit, 0, 0x8c4,
            ]));
        }
        assert_eq!(totals, [65, 100, 6]);
    }

    #[test]
    fn an_order_cannot_refund_the_other_character() {
        let b = shopper(0x072b_3ff4).buyer;
        assert!(b.same_owner(Buyer { ped: [3, 4], ..b }));
        assert!(!b.same_owner(Buyer { inv: 99, ..b }));
        assert!(!b.same_owner(Buyer { save: 99, ..b }));
        assert!(!b.same_owner(shopper(0xd058_819f).buyer));
    }

    #[test]
    fn separate_wardrobes_and_shared_weapon_catalog() {
        for (character, count, watches) in [(0x072b_3ff4, 57, 16), (0xd058_819f, 43, 11)] {
            let c = shopper(character);
            assert_eq!(c.pages.len(), 15);
            assert_eq!(c.pages.iter().flatten().count(), 71 + count);
            assert_eq!(
                c.pages
                    .iter()
                    .flatten()
                    .filter(|p| p.category == "Watches")
                    .count(),
                watches
            );
            assert!(c.pages.iter().flatten().all(|p| p.available(character)));
        }
        assert!(
            catalog()
                .filter(|p| p.available(0))
                .all(|p| !matches!(p.kind, Kind::Garment(_)))
        );
    }

    #[test]
    fn held_confirm_cannot_buy_and_back_is_safe() {
        let mut c = shopper(0x072b_3ff4);
        c.key(ui::CHOOSE_LEFT, 300);
        assert_eq!(c.focus().category, "Watches");
        c.key(ui::CHOOSE_A, 400);
        c.key(ui::CHOOSE_LEFT, 500);
        assert_eq!(c.item, 15);
        c.key(ui::CHOOSE_A, 800);
        assert_eq!(c.page, Page::Review);
        assert_eq!(c.key(ui::CHOOSE_A, 820), Action::Wait);
        assert_eq!(c.key(ui::CHOOSE_B | ui::CHOOSE_A, 1200), Action::Wait);
        assert_eq!(c.page, Page::Items);
        c.key(ui::CHOOSE_A, 1600);
        assert_eq!(c.key(ui::CHOOSE_A, 2000), Action::Purchase);
        assert_eq!(c.key(ui::CHOOSE_A, 2010), Action::Wait);
        c.key(ui::CHOOSE_B, 2100);
        assert_eq!(c.key(ui::CHOOSE_B, 2200), Action::Exit);
    }
    #[test]
    fn packs_never_replace_existing_ammo_or_take_payment_for_overflow() {
        assert_eq!(
            pack(46, 24, 70),
            Some(Delivery::Ammo {
                before: 46,
                after: 70
            })
        );
        assert_eq!(pack(47, 24, 70), None);
        assert_eq!(pack(u32::MAX, 1, u32::MAX), None);
    }
}
