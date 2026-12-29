//! The shop as an app on the title's phone (phone-mod\PHONEAPP.md): Y opens
//! it ON the phone's screen (`larp_gpu::phonescreen` puts the page into the
//! texture the phone's screen is drawn from). Pages: the shop's groups
//! (vehicles by class, garages, homes, businesses, the empire) and the price
//! setting; a group's items with their prices (a sort row on top); an item
//! with its photo, a line about it, its live state (owned, takings, bars)
//! and its buttons (the empire's operations have one per action). A selects
//! or buys, B goes back (B on the first page closes the app), up and down
//! move (held: faster), left/right and the shoulders jump a page. The
//! purchase itself is the shop's (`shop::ask`), as the panel asks it; its
//! status line comes up as a notice.
//!
//! `LARP_SHOP_PHONE=0` keeps the old panel (menu.rs) instead; the panel is
//! also what Y opens while the phone's screen has not been found, and the
//! app's "Text list" row opens it.

#[path = "lotpage.rs"]
mod lotpage;
#[path = "pandakea.rs"]
mod pandakea;

use std::time::{Duration, Instant};

use larp_gpu::phonescreen::{self as screen, Page, Row, RowKind};
use larp_i18n::{tr, tr_args, tr_n};

use super::menu::{BACK, CONFIRM, DOWN, LEFT, NEXT_PAGE, PREV_PAGE, RIGHT, UP};
use super::shop::{self, Detail};

/// A direction held repeats after this, then this often; after
/// [`FAST_AFTER`] of holding, [`REPEAT_FAST`].
const REPEAT_AFTER: Duration = Duration::from_millis(480);
const REPEAT_EVERY: Duration = Duration::from_millis(155);
const FAST_AFTER: Duration = Duration::from_millis(1500);
const REPEAT_FAST: Duration = Duration::from_millis(85);
/// Rows a page jump moves.
const PAGE_ROWS: usize = 8;
/// How long a notice stays.
const NOTICE_FOR: Duration = Duration::from_secs(7);

/// The home page's tabs and the groups each holds, in the owner's order
/// (2026-12-12: "vics, houses, business, drugs, then a tab for my new idea
/// bribes"; the bodyguards fit none of them, a sixth tab). A group in none of
/// them goes on the first. LB/RB or left/right on the home page change tab.
const TABS: [(&str, &[&str]); 8] = [
    ("Vehicles", &["Cars", "Motorcycles & bicycles", "Trucks, vans & service", "Boats", "Helicopters", "Planes", "Other", "My Vehicles"]),
    ("Homes", &["Garages", "Homes"]),
    ("Businesses", &["Businesses"]),
    ("Drugs", &["Empire"]),
    ("Bribes", &["Bribes"]),
    ("Guards", &["Bodyguards"]),
    ("Services", &["Private transport", "Medical cover", "Arms dealer"]),
    ("Pets", &["Predators", "Cats", "Dogs", "Birds", "Reptiles", "Exotics"]),
];

/// The tab that holds group `name`.
fn tab_of(name: &str) -> usize {
    TABS.iter().position(|t| t.1.contains(&name)).unwrap_or(0)
}

/// The groups (indices into [`groups`]) on tab `tab`.
fn on_tab(groups: &[Group], tab: usize) -> Vec<usize> {
    (0..groups.len()).filter(|&i| tab_of(&groups[i].name) == tab).collect()
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
enum Level {
    #[default]
    Home,
    List,
    Item,
}

#[derive(Default)]
struct App {
    lot: lotpage::Browser,
    pandakea: Option<pandakea::Browser>,
    open: bool,
    level: Level,
    /// The home page's tab.
    tab: usize,
    /// The cursor on each level; the group open; the item open.
    home_at: usize,
    /// On a group's list: 0 the sort row, then the items.
    list_at: usize,
    item_at: usize,
    group: usize,
    item: u32,
    /// The exact offer being reviewed. Only a second press at this price may submit it.
    acquisition: Option<u64>,
    /// The pages a button opened from (a home's Customize page: its home).
    came_from: Vec<(u32, usize)>,
    /// The lists sorted by price (else by name).
    by_price: bool,
    held: u32,
    repeat: Option<(u32, Instant, Instant)>,
    notice: Option<(String, Instant)>,
    notice_refused: bool,
    /// The number of the shop's status line last shown.
    status_seen: u64,
    /// The app's icon shows on the phone's home screen (the app closed),
    /// and whether it is the chosen one (RIGHT from the last app, read from
    /// the screen: `larp_gpu::phonescreen::home_cursor`).
    icon: bool,
    selected: bool,
}

static APP: std::sync::Mutex<Option<App>> = std::sync::Mutex::new(None);
/// The row the cursor is on (for tests that move to a row by its name).
static AT: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

pub(super) fn showing_item(key: u32) -> bool {
    with(|a| a.open && matches!(a.level, Level::Item) && a.item == key)
}

// A confirmation replaces the old buttons. Do not carry the cursor from
// the previous page state onto a destructive action in the new list.
pub(super) fn focus_first_action(key: u32) {
    with(|a| {
        if a.open && matches!(a.level, Level::Item) && a.item == key {
            a.item_at = 0;
        }
    });
}

/// Whether the app is open, its level, and the row the cursor is on.
pub(super) fn state() -> (bool, String, String) {
    let (open, level) = with(|a| (a.open, format!("{:?}", a.level)));
    (open, level, AT.lock().unwrap_or_else(|e| e.into_inner()).clone())
}

fn with<R>(f: impl FnOnce(&mut App) -> R) -> R {
    let mut guard = APP.lock().unwrap_or_else(|e| e.into_inner());
    f(guard.get_or_insert_with(App::default))
}

/// Whether the phone app is wanted (`LARP_SHOP_PHONE` not 0).
pub(super) fn enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_SHOP_PHONE").as_deref() != Ok("0"))
}

/// Whether Y can open the app now: wanted, and the phone's screen found.
pub(super) fn usable() -> bool {
    enabled() && screen::found()
}

pub(super) fn is_open() -> bool {
    with(|a| a.open)
}

/// A group of the shop: its name, symbol and listed entries (key, name).
struct Group {
    name: String,
    icon: char,
    items: Vec<(u32, String)>,
}

/// The listed entries in their groups, in the order of the details given;
/// an entry that is another's action is not listed (its button is on that
/// entry's page).
fn groups(by_price: bool) -> Vec<Group> {
    let details = shop::details();
    let mut groups: Vec<Group> = Vec::new();
    for e in shop::listed() {
        let d = details.iter().find(|d| d.key == e.key);
        if d.is_some_and(|d| d.parent.is_some()) {
            continue;
        }
        let (name, icon) = d.map_or(("Other".to_owned(), '\u{1F6CD}'), |d: &Detail| (d.group.clone(), d.icon));
        let at = match groups.iter().position(|g| g.name == name) {
            Some(at) => at,
            None => {
                groups.push(Group { name, icon, items: Vec::new() });
                groups.len() - 1
            }
        };
        groups[at].items.push((e.key, d.and_then(|d| d.name.clone()).unwrap_or_else(|| shop::shown(e))));
    }
    let order = |g: &Group| details.iter().position(|d| d.group == g.name).unwrap_or(usize::MAX);
    groups.sort_by_key(order);
    for g in &mut groups {
        // The empire and the bodyguards keep their own order (the summary
        // first, the bodyguards' tiers by price).
        if g.name == "Empire" || g.name == "Bodyguards" {
            continue;
        }
        if by_price {
            g.items.sort_by_key(|i| (shop::price(i.0).unwrap_or(u64::MAX), i.1.to_lowercase()));
        } else {
            g.items.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
        }
    }
    groups
}

/// The buttons of entry `key`'s page: its own, then its actions'.
fn buttons(key: u32) -> Vec<u32> {
    let mut v = vec![key];
    v.extend(shop::details().iter().filter(|d| d.parent == Some(key)).map(|d| d.key));
    v
}

fn money(v: u64) -> String {
    format!("${}", larp_i18n::num(v))
}

fn price_text(key: u32) -> String {
    if let Some(p) = shop::live(key).price {
        return p;
    }
    match shop::price(key) {
        _ if shop::free() => "Free".into(),
        Some(0) => "No charge".into(),
        Some(p) => money(p),
        None => "Price at checkout".into(),
    }
}

fn acquisition_price() -> Option<u64> {
    if shop::live(shop::PANDAMART).disabled {
        None
    } else if shop::free() {
        Some(0)
    } else {
        shop::price(shop::PANDAMART)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    Item,
    Link,
    Furniture,
}

/// A price or a state in the app's words. The tokens stay English inside
/// (`"Owned"`, `"Free"`, `"Price at checkout"`): they are what the shop and
/// the pages compare, not what the player reads.
fn price_word(token: &str) -> String {
    match token {
        // Live shop prices use English grouping internally. Parse only
        // whole dollar displays, leaving counts and composite lines alone.
        amount if amount.starts_with('$') => amount[1..].replace(',', "").parse::<u64>()
            .map(money).unwrap_or_else(|_| amount.to_owned()),
        "Owned" => tr("Owned"),
        "Price at checkout" => tr("Price at checkout"),
        "Free" => tr("Free"),
        "No charge" => tr("No charge"),
        // A state word the app gives ("Active"), or money as it is.
        other => tr(other),
    }
}

/// A group's name in the app's words. The group keeps its English name
/// inside: the tabs, the photos and the shop's own order are keyed by it.
fn group_word(name: &str) -> String {
    tr(name)
}

/// One action of an item's page: a button (`enabled`) with its label and
/// price, or a line of state (label, value) for what cannot be done now
/// (owned, bought, full): no dead buttons.
struct Action {
    key: u32,
    label: String,
    value: Option<String>,
    enabled: bool,
    target: Target,
    /// A second line (a pack's line of text on its Customize page).
    detail: Option<String>,
}

/// Whether row `key` has actions of its own: its button opens its page (a
/// home's Customize) instead of asking.
fn opens(key: u32) -> bool {
    shop::details().iter().any(|d| d.parent == Some(key))
}

/// The title of a page that is no group's item (a page a button opened):
/// "<its parent's name>: <its name>".
fn title_of(key: u32) -> String {
    let details = shop::details();
    let Some(d) = details.iter().find(|d| d.key == key) else { return format!("item {key:#x}") };
    let own = d.name.clone().unwrap_or_default();
    let parent = d.parent.and_then(|p| details.iter().find(|x| x.key == p)).and_then(|x| x.name.clone());
    match parent {
        Some(p) => format!("{own}: {p}"),
        None => own,
    }
}

/// The actions of item `item`'s page: its own purchase, then its own
/// actions' (the empire's supplies and upgrades).
fn actions(item: u32) -> Vec<Action> {
    let mut v = Vec::new();
    // On a page opened by a button (Customize), each action shows its text.
    let opened = shop::details().iter().any(|d| d.key == item && d.parent.is_some());
    let text = |key: u32| opened.then(|| shop::details().iter().find(|d| d.key == key).map(|d| d.about.clone())).flatten().filter(|t| !t.is_empty());
    for key in buttons(item) {
        // (A hidden action is not offered: a home's packs before it is his.)
        if key != item && shop::is_hidden(key) {
            continue;
        }
        // (A page a button opened has no button of its own: the home's
        // Customize page. A home's or an operation's own purchase stays.)
        if key == item && opened {
            continue;
        }
        let l = shop::live(key);
        let price = price_text(key);
        // Never ask for the company before its actual price can be quoted.
        if key == shop::PANDAMART && acquisition_price().is_none() {
            continue;
        }
        if l.disabled {
            // The item's own "Owned": its price chip says it already.
            // (Also when its line would say the same twice: "Owned  Owned".)
            if key == item && (l.tag.is_none() || l.tag == l.button) {
                continue;
            }
            v.push(Action { key, label: l.button.clone().unwrap_or_default(), value: l.tag.clone(), enabled: false, target: Target::Item, detail: None });
            continue;
        }
        // Keep raw labels and prices for decisions and the diagnostic log.
        let label = l.button.clone().unwrap_or_else(|| match price.as_str() {
            "Free" | "No charge" => "Get it free".to_owned(),
            _ => "Buy".to_owned(),
        });
        // (A free button says so in its label; a label with its price,
        // "Pay $11,000", has no chip repeating it.)
        let value = (!matches!(price.as_str(), "Owned" | "Price at checkout" | "Free" | "No charge") && !label.contains(price.as_str())).then_some(price);
        v.push(Action { key, label, value, enabled: true, target: Target::Item, detail: text(key) });
    }
    append_page_actions(&mut v, item, shop::live(item));
    v
}

fn append_page_actions(v: &mut Vec<Action>, item: u32, page: shop::Live) {
    v.extend(page.links.into_iter().map(|(key, label)| Action {
        key, label, value: None, enabled: true, target: Target::Link, detail: None,
    }));
    if page.edit_furniture {
        v.push(Action {
            key: item, label: "Edit furniture".into(), value: None,
            enabled: true, target: Target::Furniture, detail: None,
        });
    }
}

/// A short description below the tab's groups.
fn tab_line(tab: &str) -> Option<&'static str> {
    match tab {
        "Pets" => Some("Cats and dogs for every home. Other pets need an upper or luxury home. Choose a pet, then choose its home."),
        "Homes" => Some("Find the airfield under Garages. Hold Y at the door of a home you own to go in."),
        "Businesses" => Some("Own a business to open the Drugs tab. BuckMe pays daily. Hold Y at a storefront to collect early, or buy PandaMart itself."),
        "Drugs" => Some("Operations make stock as game time passes. Load it at the door and sell it to a buyer."),
        "Bribes" => Some("Arrangements with the police, paid by the job. Some prices depend on your wanted level or the distance to your map marker."),
        "Guards" => Some("Hire up to three bodyguards for your personal protection."),
        "Services" => Some("Book a chauffeur or helicopter, get PandaMed Platinum cover, or call the arms dealer for weapons and luxury clothing."),
        _ => None,
    }
}

/// The groups whose listings have photos (a page without one says so).
const PHOTO_GROUPS: [&str; 9] = ["Cars", "Motorcycles & bicycles", "Trucks, vans & service", "Boats", "Helicopters", "Planes", "Garages", "Homes", "Businesses"];

/// The line at the foot of the first page and of an item's page.
const FOOT: &str = "PandaMart Private Clients. Discretion is included in the price.";

/// A group's line on the first page: how many are listed, then a dry word
/// on the kind (the "private broker" voice, owner's choice 2026-12-13).
fn count_line(group: &str, n: usize) -> String {
    let clause = tr(match group {
        "Private transport" => "Your driver is discreet.",
        "Cars" => "Clean papers, unclear history.",
        "Motorcycles & bicycles" => "Light, quick, forgettable.",
        "Trucks, vans & service" => "Nobody looks twice at a van.",
        "Boats" => "The sea keeps no records.",
        "Helicopters" => "Airspace by arrangement.",
        "Planes" => "Flight plans are optional.",
        "Garages" => "Roller doors. No questions.",
        "Homes" => "The neighbours do not ask questions.",
        "Businesses" => "Every one of them legitimate.",
        "Empire" => "The less said, the better.",
        "Bodyguards" => "They do not discuss their work.",
        "Medical cover" => "We make house calls. In reverse.",
        "Arms dealer" => "Dress to kill.",
        "Bribes" => "Strictly donations.",
        "Predators" => "Upper homes. House-trained.",
        "Cats" => "Any home. Ask the cat.",
        "Dogs" => "Any home. Loyalty included.",
        "Birds" => "Upper homes. Mind the gossip.",
        "Reptiles" => "Upper homes. Cold-blooded.",
        "Exotics" => "Upper homes. Unusual guests.",
        _ => "Available on request.",
    });
    tr_n("{0} listed. {1}", "{0} listed. {1}", n as u64, &[clause.as_str()])
}

/// The app's words for a state: "Owned" is "Yours".
fn voice_word(s: &str) -> String {
    match s.strip_prefix("Owned") {
        Some("") => tr("Yours"),
        // "Owned x2" is two of them.
        Some(rest) => match rest.strip_prefix(" x") {
            Some(n) => tr_args("Yours x{0}", &[n]),
            None => format!("{}{rest}", tr("Yours")),
        },
        None => price_word(s),
    }
}

/// Whether a notice reports a refusal (drawn as one).
fn refused(text: &str) -> bool {
    let t = text.to_lowercase();
    t.contains("not bought") || t.contains("failed") || t.contains("refused") || t.contains("not paid") || t.contains("not enough")
}

/// `text` with every "$<digits>" given thousands commas (the shop's status
/// lines write "$24500").
fn commas(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('$') {
        out.push_str(&rest[..at]);
        let digits: String = rest[at + 1..].chars().take_while(char::is_ascii_digit).collect();
        match digits.parse::<u64>() {
            Ok(v) if !digits.is_empty() => out.push_str(&money(v)),
            _ => out.push('$'),
        }
        rest = &rest[at + 1 + digits.len()..];
    }
    out.push_str(rest);
    out
}

/// Opens the app on its first page.
pub(super) fn open() {
    open_app(None);
}

pub(super) fn open_pandakea() {
    open_app(Some(pandakea::Browser::default()));
}

fn open_app(browser: Option<pandakea::Browser>) {
    let showroom = browser.is_some();
    let opened = with(|a| {
        if shop::vise_blocked() {
            return false;
        }
        a.pandakea = browser;
        a.open = true;
        a.acquisition = None;
        a.lot = Default::default();
        a.level = Level::Home;
        a.repeat = None;
        // Whatever is held now (the A that opened the app) is not a press
        // in the app until let go (run 236: it opened the first group).
        a.held = u32::MAX;
        a.status_seen = shop::status_numbered().0;
        a.notice = None;
        shop::set_phone_page(true);
        true
    });
    if !opened {
        return;
    }
    if showroom {
        tracing::info!("Pandakea: opened");
    } else {
        *AT.lock().unwrap_or_else(|e| e.into_inner()) = groups(false).first().map_or(String::new(), |g| g.name.clone());
        tracing::info!("phone shop: opened on the phone's screen");
    }
    redraw();
}

pub(super) fn close() {
    let was = with(|a| {
        if shop::vise_managed() {
            // Invalidate the worker's frame before the script releases the token.
            screen::hide();
        }
        // Handing off to the Home text list must not drop the VISE lease.
        if !PANEL.load(std::sync::atomic::Ordering::Acquire) {
            shop::set_phone_page(false);
        }
        if a.pandakea.take().is_some() {
            tracing::info!("Pandakea: closed");
            a.open = false;
            return false;
        }
        a.acquisition = None;
        std::mem::replace(&mut a.open, false)
    });
    if was {
        tracing::info!("phone shop: closed");
    }
    redraw();
}

/// The phone's vehicle app came or went: true if the app takes care of the
/// shop's entry (its icon on the home screen), so the panel's hint is not
/// wanted in My Vehicles.
pub(super) fn hint(_phone: bool) -> bool {
    usable()
}

/// Whether Y opens the app now: on the phone's home screen, with its grid.
pub(super) fn on_home() -> bool {
    shop::screen() == shop::Screen::Home && !shop::reminders()
}

// ---------------------------------------------------------------------------
// The title's cursor on the home screen, and our icon chosen with the d-pad.
//
// The title keeps its cursor to itself (the screen's read-back did not show
// it, runs 227-230), so it is followed from the pad (dead reckoning): the
// slot it starts on when the home screen opens, every d-pad press (and the
// left stick, as the menu reads it) moved by the title's own grid rules, set
// again whenever the home screen opens an app the slot of which is known.
// It can go wrong if the title drops a press (while its screen animates),
// if the stick crosses the title's threshold but not ours or the other way,
// or if something else moves the cursor; it is right again at the next app
// opened from the home screen or the next time the phone is taken out.

/// The slots (row by row, four to a row) of the title's apps with known
/// screens: WhatUp, My Vehicles, Camera, Settings (shopphonepage.rs logs).
const KNOWN_APPS: [(u32, u8); 4] = [(0xface_6fbe, 0), (0x824b_06cf, 1), (0xafa5_c049, 4), (0x5069_a1d9, 13)];
/// The title's apps on the home screen (14: three rows of four, two).
const SLOTS: u8 = 14;
/// Where the cursor stands when the home screen opens from away.
const START_SLOT: u8 = 0;
/// Our icon's place: row 4, column 3 (slot 14 of a full grid). From the
/// last app (13) RIGHT, from the app above (10) DOWN reach it.
const LEFT_OF_OURS: u8 = 13;
const ABOVE_OURS: u8 = 10;

struct Track {
    /// The title's cursor, if known.
    slot: Option<u8>,
    /// The screen last seen.
    screen: shop::Screen,
    /// App screens met on the home screen and the slot they were opened
    /// from (learned when A opened them).
    learned: Vec<(u32, u8)>,
    /// When A was last pressed on the home screen.
    a_at: Option<Instant>,
    /// Our icon is chosen: the title's slot whose ring is hidden.
    ours: Option<u8>,
}

static TRACK: std::sync::Mutex<Track> = std::sync::Mutex::new(Track { slot: None, screen: shop::Screen::Away, learned: Vec::new(), a_at: None, ours: None });

fn track<R>(f: impl FnOnce(&mut Track) -> R) -> R {
    f(&mut TRACK.lock().unwrap_or_else(|e| e.into_inner()))
}

/// The title's own move from `slot` on a d-pad direction (its grid rules,
/// measured from its focus messages in run 237: RIGHT at a row's end goes on
/// to the next row's first app; LEFT and UP at the first app stay; DOWN where
/// nothing is below goes to the last app of the row below, and stays on the
/// last row).
fn game_move(slot: u8, dir: u32) -> u8 {
    let row = slot / 4;
    match dir {
        RIGHT if slot + 1 < SLOTS => slot + 1,
        LEFT if slot > 0 => slot - 1,
        UP if row > 0 => slot - 4,
        DOWN if slot + 4 < SLOTS => slot + 4,
        DOWN if row + 1 < (SLOTS + 3) / 4 => SLOTS - 1,
        _ => slot,
    }
}

/// The presses that take the title's cursor from `from` to `to` (its own
/// rules, shortest first), if any.
fn path(from: u8, to: u8) -> Vec<u32> {
    let mut seen = [None::<(u8, u32)>; SLOTS as usize];
    let mut queue = std::collections::VecDeque::from([from]);
    seen[usize::from(from)] = Some((from, 0));
    while let Some(s) = queue.pop_front() {
        if s == to {
            break;
        }
        for dir in [UP, DOWN, LEFT, RIGHT] {
            let n = game_move(s, dir);
            if seen[usize::from(n)].is_none() {
                seen[usize::from(n)] = Some((s, dir));
                queue.push_back(n);
            }
        }
    }
    let mut out = Vec::new();
    let mut at = to;
    while at != from {
        let Some((prev, dir)) = seen[usize::from(at)] else { return Vec::new() };
        out.push(dir);
        at = prev;
    }
    out.reverse();
    out
}

/// The title's cursor now: read back from the screen (`LARP_SHOP_PHONE_CURSOR=1`)
/// or followed from the pad.
pub(super) fn cursor() -> Option<u8> {
    if screen::cursor_reading() {
        return screen::home_cursor().map(|s| s as u8);
    }
    track(|t| t.slot)
}

/// Whether our icon is chosen, and the title's slot whose ring is hidden.
pub(super) fn chosen() -> Option<u8> {
    track(|t| t.ours)
}

/// Whether the d-pad reaches our icon (`LARP_SHOP_PHONE_DPAD`, on unless 0).
fn dpad() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    // (Not while the shop is a real app in the grid: the title's own cursor
    // reaches it then.)
    *ON.get_or_init(|| std::env::var("LARP_SHOP_PHONE_DPAD").as_deref() != Ok("0")) && !shop::grid_app()
}

/// VISE can consume the next app's focus message. A must never reopen
/// PandaMart once its native tile has lost focus.
pub(super) fn release_tile(old: u8) {
    track(|t| {
        if t.slot == Some(old) {
            t.slot = None;
        }
    });
    DIRTY.store(true, std::sync::atomic::Ordering::Release);
}

/// Whether the title's cursor is on the shop as a real grid app.
fn on_grid_app() -> bool {
    shop::grid_slot().is_some_and(|slot| cursor() == Some(slot))
}

/// The reminders came over the grid or went away: the icon with them.
pub(super) fn reminders_changed(open: bool) {
    tracing::info!("phone shop: the reminders are {}", if open { "open" } else { "closed" });
    DIRTY.store(true, std::sync::atomic::Ordering::Release);
}

pub(super) fn grid_changed() {
    track(|t| t.ours = None);
    DIRTY.store(true, std::sync::atomic::Ordering::Release);
}

fn choose(ring_off: Option<u8>) {
    track(|t| t.ours = ring_off);
    with(|a| a.selected = ring_off.is_some());
    DIRTY.store(true, std::sync::atomic::Ordering::Release);
    redraw();
}

/// What the home screen does with a press while the app is closed: true if
/// the press is ours (the title must not get it). Every press the title
/// gets moves the followed cursor. RIGHT on the last app or DOWN on the app
/// above our place chooses our icon (the title's ring is hidden where its
/// cursor stays); while it is chosen A (or Y) opens the app, LEFT and UP
/// give the choice back (the title's cursor taken to the app left of or
/// above our place, by presses given to it), B lets go and goes to the
/// title.
pub(super) fn home_press(pressed: u32) -> bool {
    // A hosted app opens from VISE's launch queue. Keep the real
    // direction and confirm presses available to VISE and its other apps.
    if is_open() || shop::vise_managed() || shop::vise_app().is_some() {
        return false;
    }
    if !usable() || !on_home() {
        if chosen().is_some() {
            choose(None);
        }
        return false;
    }
    if pressed & CONFIRM != 0 {
        track(|t| t.a_at = Some(Instant::now()));
    }
    // The shop as a real grid app: A on it opens the shop (the title never
    // gets that A: its script does not know the app).
    if pressed & CONFIRM != 0 && on_grid_app() {
        tracing::info!("phone shop: A on the shop in the grid");
        open();
        return true;
    }
    if !dpad() {
        return false;
    }
    if let Some(ring_off) = chosen() {
        if pressed & CONFIRM != 0 {
            tracing::info!("phone shop: A on the chosen icon");
            open();
            return true;
        }
        let back_to = if pressed & LEFT != 0 {
            Some(LEFT_OF_OURS)
        } else if pressed & UP != 0 {
            Some(ABOVE_OURS)
        } else {
            None
        };
        if let Some(to) = back_to {
            let moves = path(ring_off, to);
            tracing::info!("phone shop: the icon let go to slot {to} (the title's cursor on {ring_off}; {} presses given to it)", moves.len());
            if !moves.is_empty() {
                super::menu::give_presses(&moves);
                track(|t| t.slot = Some(to));
            }
            choose(None);
            return true;
        }
        if pressed & (DOWN | RIGHT) != 0 {
            // Nothing beyond or below our place: stay.
            return true;
        }
        if pressed & BACK != 0 {
            choose(None);
        }
        return false;
    }
    let Some(at) = cursor() else { return false };
    // (DOWN from the last app of the row above too: the title itself goes
    // to the last app of the row below from there, which is ours now.)
    if (pressed & RIGHT != 0 && at == LEFT_OF_OURS) || (pressed & DOWN != 0 && (at == ABOVE_OURS || at == ABOVE_OURS + 1)) {
        tracing::info!("phone shop: the icon chosen (from slot {at})");
        choose(Some(at));
        return true;
    }
    // The title's move.
    let mut s = at;
    for dir in [UP, DOWN, LEFT, RIGHT] {
        if pressed & dir != 0 {
            s = game_move(s, dir);
        }
    }
    if s != at {
        track(|t| t.slot = Some(s));
        tracing::debug!("phone shop: the title's cursor {at} -> {s}");
    }
    false
}

/// The title's UI told its script where the home screen's cursor is (one
/// message per move, run 237): the cursor is that, whatever was followed.
pub(crate) fn focused(slot: u8) {
    let (was, ours) = track(|t| (std::mem::replace(&mut t.slot, Some(slot)), t.ours));
    if was != Some(slot) {
        // (The shop's label follows the title's cursor onto the grid app.)
        if shop::grid_slot().is_some_and(|ours| was == Some(ours) || slot == ours) {
            DIRTY.store(true, std::sync::atomic::Ordering::Release);
        }
        if was.is_some() {
            tracing::debug!("phone shop: the title's cursor on {slot} (followed: {was:?})");
        }
        // Our icon chosen while the title's cursor went elsewhere (a move
        // we did not see): the choice is the title's again.
        if ours.is_some_and(|r| r != slot) {
            tracing::info!("phone shop: the title's cursor moved to {slot}; the icon let go");
            choose(None);
        }
    }
}

/// The followed cursor kept with what the phone shows (the screen changed).
fn follow_screen(now: shop::Screen) {
    track(|t| {
        let was = std::mem::replace(&mut t.screen, now);
        let slot_of = |h: u32, t: &Track| KNOWN_APPS.iter().chain(t.learned.iter()).find(|(k, _)| *k == h).map(|(_, s)| *s);
        match (was, now) {
            (shop::Screen::Away, shop::Screen::Home) => {
                t.slot = Some(START_SLOT);
                tracing::info!("phone shop: home screen open; the title's cursor taken as on slot {START_SLOT}");
            }
            (shop::Screen::App(h), shop::Screen::Home) => {
                if let Some(s) = slot_of(h, t) {
                    t.slot = Some(s);
                }
                tracing::info!("phone shop: back on the home screen from {h:#010x}; the title's cursor on {:?}", t.slot);
            }
            (shop::Screen::Home, shop::Screen::App(h)) => {
                let by_a = t.a_at.is_some_and(|at| at.elapsed() < Duration::from_millis(1500));
                match slot_of(h, t) {
                    Some(s) => {
                        if t.slot != Some(s) {
                            tracing::info!("phone shop: app {h:#010x} opened from slot {s}; the followed cursor said {:?} (set right)", t.slot);
                        }
                        t.slot = Some(s);
                    }
                    None if by_a => {
                        if let Some(s) = t.slot {
                            t.learned.push((h, s));
                            tracing::info!("phone shop: app {h:#010x} opened from slot {s} (learned)");
                        }
                    }
                    None => {}
                }
            }
            (_, shop::Screen::Away) => t.slot = None,
            _ => {}
        }
    });
}

/// Drop the displayed frame as well as any pending paint. A peer can
/// claim the phone without a screen transition or another controller poll.
pub(super) fn interrupt() {
    let was_open = with(|a| {
        PANEL.store(false, std::sync::atomic::Ordering::Release);
        shop::set_phone_page(false);
        a.pandakea = None;
        a.acquisition = None;
        std::mem::take(&mut a.open)
    });
    screen::hide();
    if was_open {
        tracing::info!("phone shop: closed (VISE released the screen)");
    }
}

/// The phone's page changed (the application's script thread): the app
/// closes if the phone went away or another screen came (a call), and the
/// icon follows; drawn at the input's next poll.
pub(crate) fn screen_changed() {
    let s = shop::screen();
    follow_screen(s);
    screen::watch(enabled() && s != shop::Screen::Away);
    if s != shop::Screen::Home && shop::vise_managed() {
        interrupt();
    } else if s != shop::Screen::Home && with(|a| a.open) {
        with(|a| {
            shop::set_phone_page(false);
            a.open = false;
            a.pandakea = None;
            a.acquisition = None;
        });
        tracing::info!("phone shop: closed (the phone shows {s:?})");
    }
    DIRTY.store(true, std::sync::atomic::Ordering::Release);
}

/// At every poll of the input: pages changed from the script thread are
/// drawn here, and the home-screen icon follows whether it is wanted.
/// Some (shown) when the icon changed.
pub(super) fn poll(_phone: bool) -> Option<bool> {
    screen::watch(enabled() && shop::screen() != shop::Screen::Away);
    // A settled copy of the screen (the cursor, a test's picture).
    screen::poll_readback();
    let dirty = DIRTY.swap(false, std::sync::atomic::Ordering::AcqRel);
    let on = usable() && on_home();
    let changed = with(|a| {
        if a.icon != on && !a.open {
            a.icon = on;
            Some(on)
        } else {
            None
        }
    });
    if dirty || changed.is_some() {
        redraw();
    }
    changed
}

/// The panel was asked for from the app (its "Text list" row): taken by
/// [`input`]'s caller.
static PANEL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

impl App {
    fn pressed(&mut self, held: u32) -> u32 {
        held & !std::mem::replace(&mut self.held, held)
    }

    /// Only called on the company page. The ordinary action handler receives
    /// CONFIRM once, after release and a new press for the same displayed offer.
    fn review_acquisition(&mut self, act: u32, price: Option<u64>) -> u32 {
        if act == 0 {
            return 0;
        }
        let reviewed = self.acquisition.take();
        if (self.held | act) & (BACK | UP | DOWN | LEFT | RIGHT | PREV_PAGE | NEXT_PAGE) != 0
            || act & CONFIRM == 0 || price.is_none()
        {
            return act & !CONFIRM;
        }
        if reviewed == price {
            return act;
        }
        self.acquisition = price;
        self.notice = None;
        0
    }

    // A held direction must not wrap the two Homes choices or cross
    // several tabs. Only scrolling a list repeats. A selection cancels
    // the repeat, including while the next page is opening.
    fn navigate(&mut self, held: u32, act: u32, now: Instant) -> u32 {
        if held & (BACK | CONFIRM) != 0 || self.level != Level::List {
            self.repeat = None;
            return act;
        }
        if act & (UP | DOWN | LEFT | RIGHT | PREV_PAGE | NEXT_PAGE) != 0 {
            self.repeat = match act & (UP | DOWN | LEFT | RIGHT | PREV_PAGE | NEXT_PAGE) {
                d @ (UP | DOWN) => Some((d, now, now + REPEAT_AFTER)),
                _ => None,
            };
            return act;
        }
        if let Some((d, since, at)) = self.repeat {
            if held & d == 0 {
                self.repeat = None;
            } else if now >= at {
                let every = if now.duration_since(since) >= FAST_AFTER { REPEAT_FAST } else { REPEAT_EVERY };
                self.repeat = Some((d, since, now + every));
                return d;
            }
        }
        act
    }
}

#[cfg(test)]
mod navigation_tests {
    use super::*;

    #[test]
    fn layout_editor_is_an_explicit_non_purchase_action_on_the_owned_page() {
        let mut buttons = Vec::new();
        append_page_actions(&mut buttons, 7, shop::Live::default());
        assert!(buttons.is_empty());
        let page = shop::Live {
            disabled: true,
            edit_furniture: true,
            links: vec![(9, "View listing".to_owned())],
            ..Default::default()
        };
        append_page_actions(&mut buttons, 7, page);
        assert_eq!(buttons.len(), 2);
        assert!(buttons[0].target == Target::Link);
        let edit = &buttons[1];
        assert!(edit.enabled && edit.target == Target::Furniture);
        assert_eq!(edit.key, 7);
        assert_eq!(edit.label, "Edit furniture");
        assert!(edit.value.is_none());
    }

    fn offer(app: &mut App, held: u32, quote: Option<u64>) -> u32 {
        let act = app.pressed(held);
        app.review_acquisition(act, quote)
    }

    #[test]
    fn buying_pandamart_requires_a_fresh_second_press_at_the_displayed_price() {
        let mut app = App { level: Level::Item, item: shop::PANDAMART, held: CONFIRM, ..Default::default() };
        let quote = Some(500_000_000);
        // Holding the button that opened the listing must not arm a purchase.
        assert_eq!(offer(&mut app, CONFIRM, quote), 0);
        assert_eq!(app.acquisition, None);
        assert_eq!(offer(&mut app, 0, quote), 0);
        assert_eq!(offer(&mut app, CONFIRM, quote), 0);
        assert_eq!(app.acquisition, quote);
        assert_eq!(offer(&mut app, CONFIRM, quote), 0);
        assert_eq!(offer(&mut app, 0, quote), 0);
        assert_eq!(offer(&mut app, CONFIRM, quote), CONFIRM);
        assert_eq!(app.acquisition, None);
        assert_eq!(offer(&mut app, CONFIRM, quote), 0);
    }

    #[test]
    fn company_review_cancels_on_navigation_and_rechecks_the_quote() {
        let quote = Some(500_000_000);
        for dir in [BACK, UP, DOWN, LEFT, RIGHT, PREV_PAGE, NEXT_PAGE] {
            let mut app = App { acquisition: quote, ..Default::default() };
            assert_eq!(offer(&mut app, dir | CONFIRM, quote), dir);
            assert_eq!(app.acquisition, None);
            offer(&mut app, 0, quote);
            assert_eq!(offer(&mut app, CONFIRM, quote), 0);
            assert_eq!(app.acquisition, quote);
        }
        let mut app = App { acquisition: Some(0), ..Default::default() };
        assert_eq!(offer(&mut app, CONFIRM, quote), 0);
        assert_eq!(app.acquisition, quote);
        offer(&mut app, 0, quote);
        assert_eq!(offer(&mut app, CONFIRM, None), 0);
        assert_eq!(app.acquisition, None);
    }

    #[test]
    fn services_are_separate_from_vehicle_sales_and_bodyguards() {
        for name in ["Private transport", "Medical cover", "Arms dealer"] {
            assert_eq!(TABS[tab_of(name)].0, "Services");
            assert_eq!(TABS.iter().filter(|t| t.1.contains(&name)).count(), 1);
        }
        assert_eq!(TABS[tab_of("Helicopters")].0, "Vehicles");
        assert_eq!(TABS[tab_of("Bodyguards")].0, "Guards");
    }

    #[test]
    fn left_from_vehicles_reaches_pets_then_services() {
        assert_eq!(TABS[0].0, "Vehicles");
        assert_eq!(TABS[TABS.len() - 1].0, "Pets");
        assert_eq!(TABS[TABS.len() - 2].0, "Services");
    }

    #[test]
    fn animals_are_in_pets_and_never_in_the_homes_or_vehicle_groups() {
        let pets = tab_of("Predators");
        assert_eq!(TABS[pets].0, "Pets");
        for group in ["Cats", "Dogs", "Exotics", "Reptiles", "Birds"] {
            assert_eq!(tab_of(group), pets);
        }
        assert_ne!(tab_of("Homes"), pets);
        assert_ne!(tab_of("Cars"), pets);
    }

    #[test]
    fn one_move_per_tab_or_home_choice_even_if_held() {
        let mut app = App::default();
        let now = Instant::now();
        for dir in [RIGHT, LEFT, DOWN, UP] {
            assert_eq!(app.navigate(dir, dir, now), dir);
            assert_eq!(app.navigate(dir, 0, now + Duration::from_secs(2)), 0);
        }
    }

    #[test]
    fn list_scroll_waits_and_stops_when_the_user_selects_a_row() {
        let mut app = App { level: Level::List, ..Default::default() };
        let now = Instant::now();
        assert_eq!(app.navigate(DOWN, DOWN, now), DOWN);
        assert_eq!(app.navigate(DOWN, 0, now + Duration::from_millis(400)), 0);
        assert_eq!(app.navigate(DOWN, 0, now + REPEAT_AFTER), DOWN);
        assert_eq!(app.navigate(DOWN | CONFIRM, CONFIRM, now + FAST_AFTER), CONFIRM);
        assert_eq!(app.navigate(DOWN, 0, now + FAST_AFTER + REPEAT_EVERY), 0);
    }
}

/// Pad input while the app is open: `held` the actions held now. True if
/// the app asks for the old panel instead (it closed itself).
pub(super) fn input(held: u32) -> bool {
    // A second A within this of the last is taken as the pad's chatter, not
    // a press: the owner's first play, 2026-12-12, had three asks for one
    // lounge table 50 and 44 ms apart from a real controller (a person
    // cannot press that fast). Three taps half a second apart still count.
    const CONFIRM_GAP: Duration = Duration::from_millis(250);
    static LAST_CONFIRM: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
    let now = Instant::now();
    let act = with(|a| {
        let mut act = a.pressed(held);
        if act & CONFIRM != 0 {
            let mut last = LAST_CONFIRM.lock().unwrap_or_else(|e| e.into_inner());
            if last.is_some_and(|t| now.duration_since(t) < CONFIRM_GAP) {
                tracing::info!("phone shop: A again {} ms after the last: not a press", last.map_or(0, |t| now.duration_since(t).as_millis()));
                act &= !CONFIRM;
            } else {
                *last = Some(now);
            }
        }
        a.navigate(held, act, now)
    });
    if act != 0 {
        act_on(act);
        redraw();
    } else if with(|a| a.notice.as_ref().is_some_and(|(_, at)| at.elapsed() > NOTICE_FOR)) {
        with(|a| a.notice = None);
        redraw();
    }
    PANEL.swap(false, std::sync::atomic::Ordering::AcqRel)
}

/// `at` moved by the act on a list of `n` (up/down wrap; page jumps stop
/// at the ends).
fn moved(at: usize, n: usize, act: u32) -> usize {
    if n == 0 {
        return 0;
    }
    if act & UP != 0 {
        (at + n - 1) % n
    } else if act & DOWN != 0 {
        (at + 1) % n
    } else if act & (LEFT | PREV_PAGE) != 0 {
        at.saturating_sub(PAGE_ROWS)
    } else if act & (RIGHT | NEXT_PAGE) != 0 {
        (at + PAGE_ROWS).min(n - 1)
    } else {
        at
    }
}

fn act_on(act: u32) {
    let action = with(|a| a.pandakea.as_mut().map(|browser| browser.act(act, &shop::furniture::store())));
    if let Some(action) = action {
        if !shop::vise_blocked() && action.execute() { close(); }
        return;
    }
    let by_price = with(|a| a.by_price);
    let groups = groups(by_price);
    let mut close_now = false;
    let moves = UP | DOWN | LEFT | RIGHT | PREV_PAGE | NEXT_PAGE;
    with(|a| {
        // Ownership can change between reading the pad and building the list.
        if !a.open || shop::vise_blocked() || lotpage::act(a, act) { return; }
        let at_text;
        match a.level {
            Level::Home => {
                // The tab's groups, then the price row, then the old text list.
                // Left/right and the bumpers change tab.
                if act & (LEFT | PREV_PAGE) != 0 {
                    a.tab = (a.tab + TABS.len() - 1) % TABS.len();
                    a.home_at = 0;
                } else if act & (RIGHT | NEXT_PAGE) != 0 {
                    a.tab = (a.tab + 1) % TABS.len();
                    a.home_at = 0;
                }
                let shown = on_tab(&groups, a.tab);
                // (The price switch and the text list: on the Vehicles tab only.)
                let extra = if a.tab == 0 { 2 } else { 0 };
                let n = (shown.len() + extra).max(1);
                a.home_at = a.home_at.min(n - 1);
                if act & (UP | DOWN) != 0 {
                    a.home_at = moved(a.home_at, n, act & (UP | DOWN));
                } else if act & CONFIRM != 0 && extra > 0 && a.home_at == shown.len() {
                    shop::set_free(!shop::free());
                } else if act & CONFIRM != 0 && extra > 0 && a.home_at == shown.len() + 1 {
                    PANEL.store(true, std::sync::atomic::Ordering::Release);
                    close_now = true;
                } else if act & CONFIRM != 0 && a.home_at < shown.len() {
                    a.group = shown[a.home_at];
                    a.list_at = 1;
                    a.level = Level::List;
                } else if act & BACK != 0 {
                    close_now = true;
                }
                let tab = TABS[a.tab].0;
                at_text = shown.get(a.home_at).map_or_else(|| if a.home_at == shown.len() { format!("{tab}: price") } else { format!("{tab}: text list") }, |&g| format!("{tab}: {}", groups[g].name));
            }
            Level::List => {
                let Some(g) = groups.get(a.group) else {
                    a.level = Level::Home;
                    return;
                };
                // Row 0 sorts; the items follow.
                let n = g.items.len() + 1;
                a.list_at = a.list_at.min(n - 1);
                if act & moves != 0 {
                    a.list_at = moved(a.list_at, n, act);
                } else if act & CONFIRM != 0 && a.list_at == 0 {
                    a.by_price = !a.by_price;
                } else if act & CONFIRM != 0 {
                    if let Some(&(key, _)) = g.items.get(a.list_at - 1) {
                        a.item = key;
                        a.item_at = 0;
                        a.level = Level::Item;
                    }
                } else if act & BACK != 0 {
                    a.level = Level::Home;
                }
                at_text = if a.list_at == 0 { "sort".to_owned() } else { g.items.get(a.list_at - 1).map_or(String::new(), |i| i.1.clone()) };
            }
            Level::Item => {
                let act = if a.item == shop::PANDAMART {
                    let next = a.review_acquisition(act, acquisition_price());
                    if next == 0 { return; }
                    next
                } else {
                    act
                };
                // The cursor moves over the buttons only.
                let live: Vec<Action> = actions(a.item).into_iter().filter(|x| x.enabled).collect();
                if !live.is_empty() {
                    a.item_at = a.item_at.min(live.len() - 1);
                }
                if act & (UP | DOWN) != 0 && !live.is_empty() {
                    a.item_at = moved(a.item_at, live.len(), act & (UP | DOWN));
                } else if act & CONFIRM != 0 && live.get(a.item_at).is_some_and(|x| x.target == Target::Furniture) {
                    if act & BACK == 0 {
                        shop::furniture::request(a.item);
                        close_now = true;
                    }
                } else if act & CONFIRM != 0 && live.get(a.item_at).is_some_and(|x| x.target == Target::Link || (x.key != a.item && opens(x.key))) {
                    // A link only opens the other listing, even if it has no child buttons.
                    let to = live[a.item_at].key;
                    a.came_from.push((a.item, a.item_at));
                    a.item = to;
                    a.item_at = 0;
                } else if act & CONFIRM != 0 {
                    if let Some(x) = live.get(a.item_at) {
                        let name = groups.iter().flat_map(|g| &g.items).find(|i| i.0 == a.item).map_or_else(|| title_of(a.item), |i| i.1.clone());
                        shop::ask(x.key);
                        let mut what = tr(&x.label).to_lowercase();
                        if let Some(v) = &x.value {
                            what.push(' ');
                            what.push_str(&tr_args("for {0}", &[&price_word(v)]));
                        }
                        a.notice_refused = false;
                        a.notice = Some((format!("{}: {what}...", tr(&name)), Instant::now()));
                        tracing::info!("phone shop: asked for {name} ({:#x}): {}", x.key, x.label);
                        if let Some(value) = &x.value {
                            tracing::info!("phone shop: displayed {:#x} {value}", x.key);
                        }
                    }
                } else if act & BACK != 0 {
                    match a.came_from.pop() {
                        Some((item, at)) => {
                            a.item = item;
                            a.item_at = at;
                        }
                        None => a.level = Level::List,
                    }
                }
                at_text = groups.iter().flat_map(|g| &g.items).find(|i| i.0 == a.item).map_or_else(|| title_of(a.item), |i| i.1.clone());
            }
        }
        // Report the selection after changing levels. A newly opened list
        // already has its first item selected, even if no arrow was pressed.
        let at_text = if a.level == Level::List && a.list_at > 0 {
            groups.get(a.group).and_then(|g| g.items.get(a.list_at - 1)).map_or(at_text, |i| i.1.clone())
        } else {
            at_text
        };
        tracing::info!("phone shop: at {at_text} ({:?})", a.level);
        *AT.lock().unwrap_or_else(|e| e.into_inner()) = at_text;
    });
    if close_now {
        close();
    }
}

/// A page change waits for the input's next poll ([`poll`]).
static DIRTY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn refresh_pandakea() {
    DIRTY.store(true, std::sync::atomic::Ordering::Release);
}

/// The shop's status, prices or live state changed (on the title's script
/// thread): shown, if the app is open, at the input's next poll.
pub(crate) fn refresh() {
    let (number, text, english) = shop::status_numbered();
    let changed = with(|a| {
        if a.pandakea.is_some() {
            return a.open;
        }
        if a.open && number != a.status_seen && !text.is_empty() {
            a.status_seen = number;
            a.notice_refused = refused(&english);
            a.notice = Some((commas(&text), Instant::now()));
            tracing::info!("phone shop: notice: {english}");
            true
        } else {
            a.open
        }
    });
    if changed {
        DIRTY.store(true, std::sync::atomic::Ordering::Release);
    }
}

/// The page for the app as it stands, given to the phone's screen (or
/// taken away).
fn redraw() {
    if shop::vise_blocked() {
        return;
    }
    if with(|a| a.open && a.pandakea.is_some()) {
        let store = shop::furniture::store();
        let cash = shop::money_now().map(|m| money(m.max(0) as u64));
        let page = with(|a| a.pandakea.as_mut().map(|browser| browser.page(&store, cash)));
        if let Some(page) = page {
            if let Some(row) = page.chosen.and_then(|i| page.rows.get(i)) {
                *AT.lock().unwrap_or_else(|e| e.into_inner()) = row.label.clone();
            }
            publish(page);
        }
        return;
    }
    let by_price = with(|a| a.by_price);
    let groups = groups(by_price);
    let details = shop::details();
    let cash = shop::money_now().map(|m| money(m.max(0) as u64));
    let page = with(|a| {
        if a.notice.as_ref().is_some_and(|(_, at)| at.elapsed() > NOTICE_FOR) {
            a.notice = None;
        }
        if !a.open {
            // The app's icon in the home screen's empty place, with a "Y".
            // The title's ring on our grid app is its own; we add the label.
            let home_slot = shop::grid_slot();
            let grid = home_slot.is_some();
            if shop::vise_picture() || (!grid && (shop::vise_managed() || shop::vise_app().is_some())) {
                // Native VISE tiles have their own picture and label. When
                // using an overlay, never draw on another page's slot.
                return None;
            }
            let ring_off = if grid { None } else { chosen() };
            let selected = if grid { cursor() == home_slot } else { ring_off.is_some() };
            return (a.icon && on_home()).then(|| Page { title: "SideDeal".into(), home_icon: true, home_slot, lucia: shop::lucia(), home_selected: selected, ring_off, game_ring: grid, no_badge: grid || dpad(), ..Page::default() });
        }
        let notice = a.notice.as_ref().map(|(t, _)| t.clone());
        let notice_refused = notice.is_some() && a.notice_refused;
        if a.lot.open { return Some(lotpage::page(a, cash, notice, notice_refused)); }
        let page = match a.level {
            Level::Home => {
                // Each group shows a photo of one of its items.
                let photo = |g: &Group| g.items.iter().find_map(|(k, _)| details.iter().find(|d| d.key == *k).and_then(|d| d.picture.clone()).filter(|p| p.exists()));
                let shown = on_tab(&groups, a.tab);
                let mut rows: Vec<Row> = shown
                    .iter()
                    .map(|&i| &groups[i])
                    .map(|g| Row { detail: Some(count_line(&g.name, g.items.len())), more: true, thumb: photo(g), ..Row::item(None, group_word(&g.name)) })
                    .collect();
                // An empty tab says why (the operations show once a business is owned).
                let empty = rows.is_empty();
                if empty {
                    let why = if TABS[a.tab].0 == "Drugs" {
                        tr("These are offered to business owners only. Buy a business first, and the operations show here.")
                    } else {
                        tr("Nothing on offer here at present.")
                    };
                    rows.push(Row { detail: Some(why), ..Row::of(RowKind::Note, None, "") });
                }
                // A tab with one or two groups: a photo across the page and a line
                // on what the tab is for (run 1092: the page stood mostly empty).
                // (Another of its photos than the row's own, where it has one.)
                let hero = (a.tab != 0 && (1..=2).contains(&shown.len()))
                    .then(|| {
                        let g = &groups[shown[0]];
                        g.items.iter().filter_map(|(k, _)| details.iter().find(|d| d.key == *k).and_then(|d| d.picture.clone()).filter(|p| p.exists())).nth(1).or_else(|| photo(g))
                    })
                    .flatten();
                if !empty && (shown.len() <= 2 || TABS[a.tab].0 == "Services") {
                    if let Some(line) = tab_line(TABS[a.tab].0) {
                        rows.push(Row { detail: Some(tr(line)), ..Row::of(RowKind::Note, None, "") });
                    }
                }
                if a.tab == 0 {
                    rows.push(Row {
                        detail: Some(tr("Press A to switch")),
                        value: Some(if shop::free() { tr("Free") } else { tr("Game's price") }),
                        ..Row::item(None, tr("Price"))
                    });
                    rows.push(Row { detail: Some(tr("Every listing on one plain page")), more: true, ..Row::item(None, tr("The full list")) });
                }
                let chosen = a.home_at + usize::from(empty);
                Page {
                    title: "SideDeal".into(),
                    title_mark: true,
                    back: true,
                    back_to: Some(tr("Phone")),
                    kicker: Some(tr(if shop::live(shop::PANDAMART).tag.as_deref() == Some(shop::CHAIRMAN) {
                        "Welcome back, Chairman."
                    } else {
                        "Private Clients"
                    })),
                    footer: Some(tr(FOOT).replace("PandaMart", "SideDeal")),
                    chosen: Some(chosen.min(rows.len() - 1)),
                    rows,
                    notice,
                    notice_refused,
                    money: cash,
                    tabs: TABS.iter().map(|t| tr(t.0)).collect(),
                    tab: a.tab,
                    picture: hero,
                    ..Page::default()
                }
            }
            Level::List => {
                let g = groups.get(a.group)?;
                let mut rows = vec![Row { value: Some(if a.by_price { tr("By price") } else { tr("A to Z") }), ..Row::item(None, tr("Sort")) }];
                rows.extend(g.items.iter().map(|(key, name)| {
                    let live = shop::live(*key);
                    let price = price_text(*key);
                    // "Owned" as a second line ("Owned" in the price chip
                    // already says it): no badge beside the name.
                    let owned = live.tag.clone().filter(|_| price != "Owned").map(|t| voice_word(&t));
                    let thumb = details.iter().find(|d| d.key == *key).and_then(|d| d.picture.clone()).filter(|p| p.exists());
                    // "Yours" faint at the right, not a price.
                    let (value, tag) = if price.starts_with("Owned") { (None, Some(voice_word(&price))) } else { (Some(price_word(&price)), None) };
                    Row { value, tag, detail: owned, thumb, ..Row::item(None, tr(&name)) }
                }));
                if g.items.is_empty() {
                    rows.push(Row { detail: Some(tr("Nothing on offer here at present.")), ..Row::of(RowKind::Note, None, "") });
                }
                let n = g.items.len();
                let footer = Some(if a.list_at == 0 {
                    tr("Prices are final. So is everything else.")
                } else {
                    let (at, of) = (a.list_at.to_string(), n.to_string());
                    tr_args("{0} of {1}", &[at.as_str(), of.as_str()])
                });
                let kicker = Some(tr_n("1 listing", "{0} listings", n as u64, &[]));
                Page { title: group_word(&g.name), back: true, back_to: Some("SideDeal".into()), kicker, chosen: Some(a.list_at.min(rows.len() - 1)), rows, notice, notice_refused, footer, money: cash, ..Page::default() }
            }
            Level::Item => {
                let name = groups.iter().flat_map(|g| &g.items).find(|i| i.0 == a.item).map_or_else(|| title_of(a.item), |i| i.1.clone());
                let d = details.iter().find(|d| d.key == a.item);
                let live = shop::live(a.item);
                let mut about = d.map_or_else(String::new, |d| d.about.clone());
                // Look up each sentence before joining live details. A
                // recovery address or earnings line changes on every save.
                let mut shown_about = tr(&about);
                // Short "Label: value." lines are lines of state; the rest
                // go with the text.
                let mut states: Vec<(String, String)> = Vec::new();
                for line in &live.lines {
                    let short = line.trim_end_matches('.');
                    match short.split_once(": ") {
                        Some((label, value)) if !value.contains(". ") && value.len() <= 28 && label.len() <= 24 => states.push((label.to_owned(), value.to_owned())),
                        // (Not a sentence the text already has: run 1092, a
                        // business's "Hold Y at its door to collect them." twice.)
                        _ if about.to_lowercase().contains(&short.to_lowercase()) => {}
                        _ => {
                            about.push(' ');
                            about.push_str(line);
                            shown_about.push(' ');
                            shown_about.push_str(&tr(line));
                        }
                    }
                }
                let price = price_text(a.item);
                let mut all = actions(a.item);
                if a.item == shop::PANDAMART && let Some(quote) = a.acquisition {
                    if acquisition_price() == Some(quote)
                        && let Some(button) = all.iter_mut().find(|x| x.key == shop::PANDAMART && x.enabled)
                    {
                        about = "Buy PandaMart outright? The sale is final. Press Back to cancel.".into();
                        shown_about = tr(&about);
                        button.label = "Confirm purchase".into();
                        button.value = Some(money(quote));
                    } else {
                        a.acquisition = None;
                    }
                }
                // (A price a button's label says, "Pay $11,000", is not shown
                // again at the top: the price once.)
                // (Nor when the item's own button is there: "Buy  $6,000,000",
                // "Get it free". Run 1091 showed the price twice.)
                let on_button = all.iter().any(|x| x.enabled && x.target != Target::Furniture && (x.key == a.item || x.label.contains(price.as_str())));
                // (An owned item whose text already says it is his has no
                // "Yours" row as well.)
                let says_owned = price.starts_with("Owned") && (about.contains(" is yours") || about.contains("You own"));
                // (An owned vehicle's count is in its lines.)
                // The serif sales line, then the facts: the price (when no
                // button says it), the item's own lines, and for a home the
                // previous owner.
                let group_name = d.map_or(String::new(), |d| d.group.clone());
                let about_lc = about.to_lowercase();
                let mut rows = vec![Row { detail: Some(shown_about), ..Row::of(RowKind::Note, None, "") }];
                // (Not on a bribe's page: its price comes with the asking, on
                // its button; the catalogue's lent price would mislead.)
                // (Nor when a fact row says the same: run 1092's Summary read
                // "Status 1 of 5" over "Operations owned 1 of 5".)
                let repeated = states.iter().any(|(_, v)| *v == price);
                if !on_button && !says_owned && !repeated && group_name != "Bribes" {
                    // "Price" only over money; a count is a state ("0 of 3"
                    // bodyguards hired: on the payroll); "Yours" is a status.
                    let money_like = price.starts_with('$') || matches!(price.as_str(), "Free" | "No charge" | "Price at checkout");
                    let label = if money_like { tr("Price") } else if group_name == "Bodyguards" { tr("On the payroll") } else { tr("Status") };
                    rows.push(Row { value: Some(voice_word(&price)), ..Row::of(RowKind::State, None, label) });
                }
                for (label, value) in &states {
                    rows.push(Row { value: Some(voice_word(value)), ..Row::of(RowKind::State, None, tr(label)) });
                }
                for (label, value) in &live.facts {
                    rows.push(Row { value: Some(value.clone()), ..Row::of(RowKind::State, None, tr(label)) });
                }
                if group_name == "Homes" && d.is_some_and(|d| d.parent.is_none()) {
                    rows.push(Row { value: Some(tr("Unavailable for comment")), ..Row::of(RowKind::State, None, tr("Previous owner")) });
                }
                for (label, value, most, text) in &live.bars {
                    rows.push(Row { value: Some(tr(text)), fill: if *most == 0 { 0.0 } else { *value as f32 / *most as f32 }, ..Row::of(RowKind::Bar, None, tr(label)) });
                }
                // Buttons first (the cursor's), then the lines of state.
                let first_button = rows.len();
                let enabled: Vec<&Action> = all.iter().filter(|x| x.enabled).collect();
                for x in &enabled {
                    rows.push(Row { value: x.value.as_deref().map(price_word), detail: x.detail.as_deref().map(tr), ..Row::of(RowKind::Button, None, tr(&x.label)) });
                }
                for x in all.iter().filter(|x| !x.enabled) {
                    // (A state the text already says is not said again, and one
                    // named as the page is "Status": run 1092's "Clear wanted
                    // level  Not wanted" under "You are not wanted.")
                    let value = x.value.as_deref().map(voice_word);
                    if value.as_deref().is_some_and(|v| !v.starts_with('$') && about_lc.contains(&v.to_lowercase())) {
                        continue;
                    }
                    let label = if x.label == name { tr("Status") } else { voice_word(&x.label) };
                    rows.push(Row { value, ..Row::of(RowKind::State, None, label) });
                }
                let chosen = (!enabled.is_empty()).then(|| first_button + a.item_at.min(enabled.len() - 1));
                // "Listing 3 of 9 Â· Homes": its place in its group's list.
                let kicker = groups
                    .iter()
                    .find_map(|g| {
                        let at = g.items.iter().position(|i| i.0 == a.item)?;
                        let (of_at, of, group) = ((at + 1).to_string(), g.items.len().to_string(), group_word(&g.name));
                        Some(tr_args("Listing {0} of {1} \u{b7} {2}", &[of_at.as_str(), of.as_str(), group.as_str()]))
                    })
                    .or_else(|| (!group_name.is_empty()).then(|| group_word(&group_name)));
                // (A page a button opened goes back to its owner's page, named:
                // run 1092's "Back" over Customize, Crew and Upgrades.)
                let parent_name = a.came_from.last().map(|&(key, _)| key).or_else(|| d.and_then(|d| d.parent))
                    .map(|p| groups.iter().flat_map(|g| &g.items).find(|i| i.0 == p).map_or_else(|| title_of(p), |i| i.1.clone()));
                let back_to = parent_name
                    .map(|n| tr(&n))
                    .or_else(|| groups.iter().find(|g| g.items.iter().any(|i| i.0 == a.item)).map(|g| group_word(&g.name)))
                    .or_else(|| Some(tr("Back")));
                Page {
                    title: tr(&name),
                    back: true,
                    back_to,
                    kicker,
                    footer: Some(tr(FOOT).replace("PandaMart", "SideDeal")),
                    chosen,
                    rows,
                    picture: d.and_then(|d| d.picture.clone()),
                    picture2: d.and_then(|d| d.picture2.clone()),
                    // (Where a photo is expected and there is none, a strip says
                    // so; the page does not just start with its text.)
                    no_picture: (a.item != shop::PANDAMART && d.is_some_and(|d| d.parent.is_none() && PHOTO_GROUPS.contains(&d.group.as_str()))).then(|| tr("No photograph on file.")),
                    notice,
                    notice_refused,
                    money: cash,
                    ..Page::default()
                }
            }
        };
        Some(page)
    });
    match page {
        Some(page) => publish(page),
        None => screen::hide(),
    }
}

// A redraw started just before an interruption can finish after it. Pair
// the final ownership check with interrupt() under the same app lock.
fn pc_phone_text(text: &str, shop_key: &str) -> String {
    let mut text = text.to_owned();
    for (from, to) in [
        ("Hold Y", "Hold"), ("hold Y", "hold"), ("Press Y", "Press"), ("press Y", "press"),
        ("Удерживайте Y", "Удерживайте"), ("удерживайте Y", "удерживайте"),
        ("Удерживай Y", "Удерживай"), ("удерживай Y", "удерживай"),
        ("Нажмите Y", "Нажмите"), ("нажмите Y", "нажмите"),
    ] {
        text = text.replace(from, &format!("{to} {shop_key}"));
    }
    text.replace("Press A to switch", "Press Enter to switch")
        .replace("Нажмите A, чтобы сменить", "Нажмите Enter, чтобы сменить")
}

fn publish(mut page: Page) {
    // The phone's menu accepts the physical arrow keys directly.
    page.tab_keys = Some(("←".into(), "→".into()));
    // VODKA's Classic keyboard layout maps the phone's Y action to F.
    let shop_key = "F";
    page.home_key = Some(shop_key.to_owned());
    for row in &mut page.rows {
        row.label = pc_phone_text(&row.label, shop_key);
        for text in [&mut row.detail, &mut row.value, &mut row.tag].into_iter().flatten() {
            *text = pc_phone_text(text, shop_key);
        }
    }
    for text in [&mut page.notice, &mut page.footer, &mut page.kicker].into_iter().flatten() {
        *text = pc_phone_text(text, shop_key);
    }
    with(|a| {
        let matches = if page.home_icon {
            !a.open && on_home()
        } else {
            a.open && a.pandakea.is_some() == page.showroom.is_some()
        };
        if matches && !shop::vise_blocked() {
            screen::show(page);
        }
    });
}
