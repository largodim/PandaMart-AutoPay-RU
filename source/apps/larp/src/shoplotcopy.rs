//! The parking lot's gate (the owner, 2026-12-13: "making sure all cars
//! parked in the new parking lot garage don't lose ANY customization"): a
//! car's whole look read into a record, the car removed, made again from the
//! record and compared field by field, and once more after a save and a load.
//! A child of shoplottest (its makers, settle and look readers); test steps of
//! `LARP_LOT_TEST` only, nothing runs without them.
//!
//! Steps (in `LARP_LOT_TEST`):
//! - `rt:<label>:<source>:x,y,z,h`: the round trip. Source `make=<model>`:
//!   the car made at the spot and customised part by part as the game's
//!   shops do it (every mod slot the car has, another item of the slot's own
//!   list, a plate text, dirt, mud and inside dirt), read, deleted, made
//!   again at the same spot and restored. Source `using`: the car the player
//!   sits in; `near=<r>[,<model name or 0x key>]`: the nearest vehicle within
//!   r m of him (of that model). Those are read and left where they are; the copy is
//!   made at the spot.
//! - `rtload:<label>:x,y,z,h`: the record of that label read back from the
//!   record file (after a save and a load) and made again at the spot.
//! - `rtsave`: the game asked to save (_QUEUE_SAVEGAME_OPERATION 0).
//!
//! What a record holds, and how each part is put back:
//! - the mod items in the game's order (_GET_MOD_ITEMS_ON_VEHICLE): items the
//!   new car has and the record lacks taken off (_REMOVE_MOD_ITEM_FROM_VEHICLE
//!   0x4a8cf40, vehicle 2, item), the record's items added
//!   (_ADD_MOD_ITEM_TO_VEHICLE), read back 1.5 s later, again until equal
//!   (vise's recipe: adds land late);
//! - the plate text as the car shows it (the plate data's glyphs decoded,
//!   FUN_1412941f0), its 8-byte copy in the mod component (+0x508) and the
//!   byte after it (+0x510): put back with the title's own setter
//!   FUN_1438a34c0 (plate data, text, 0, 8) and FUN_143d3b2b0 (the plate
//!   shader), under the vehicle natives' lock, the copy written as the
//!   title's plate reset does;
//! - dirt, mud and inside dirt (GET/SET natives), set last;
//! - for the comparison only: the four paint slots' items, window tint, plate
//!   type, the fitted mod kit (+0x2e0), mod component +0x350, the vehicle's
//!   +0xf8 word, the shader component's +0x80, extras 0-20, the roof.
//! The proof beside the record: the title's own "detailed stored vehicle
//! state" of each car (_ADD_VEHICLE_TO_STORED_STATES 0x4a7e690 (vehicle 2,
//! true) -> id; the 0xE0-byte state FUN_141c729d0 fills: kit, items, plate
//! text, extras, damage parts, dirt...), found by its id in the title's list
//! (title+0xa4b9c28 capacity, +0xa4b9c2c count, +0xa4b9c30 the pointers) and
//! compared offset by offset, the id and pointers left out (a pointer's first
//! 0x40 bytes compared instead). Those test states stay in the title's list
//! (save copies only).

use super::{call, hexes, items_on, poll, read, settle, start_vehicle, u32_at, u64_at, unplace, DELETE_VEHICLE, DIRT_GET, DIRT_SET, DOES_EXIST, GET_COORDS, HAS_MODEL_LOADED, ITEM_IN_SLOT, MISSION_ENTITY, MODEL_RELEASE, MOD_COMPONENT, PAINT_SLOTS, PLATE_TYPE, REQUEST_MODEL, TINT, VEHICLE_OF_HANDLE};
use crate::modaddr::Addr;
use std::fmt::Write as _;
use std::sync::Mutex;

const REMOVE_MOD_ITEM: Addr = Addr(0x4a8_cf40);
const ADD_MOD_ITEM: Addr = Addr(0x4a7_e390);
const MOD_SLOTS: Addr = Addr(0x4a8_45c0);
const ITEMS_IN_SLOT: Addr = Addr(0x4a8_4490);
const MUD_GET: Addr = Addr(0x4a8_49e0);
const MUD_SET: Addr = Addr(0x4a9_06d0);
const IDIRT_GET: Addr = Addr(0x4a8_3710);
const IDIRT_SET: Addr = Addr(0x4a9_0070);
const EXTRA_ON: Addr = Addr(0x4a8_a040);
const IS_CONVERTIBLE: Addr = Addr(0x4a8_9c00);
const ROOF_STATE: Addr = Addr(0x4a8_2590);
const STORE_STATE: Addr = Addr(0x4a7_e690);
/// _GET_LIGHTS_STATE (vehicle 2, group) -> bool; _SET_LIGHTS_STATE (vehicle 2,
/// group, on, mode, p4); GET_VEHICLE_BODY_HEALTH (vehicle 2) -> f32;
/// SET_VEHICLE_BODY_HEALTH (vehicle 2, f32); IS_VEHICLE_TYRE_BURST (vehicle 2,
/// tyre, bool) -> bool; SET_VEHICLE_TYRE_BURST (vehicle 2, tyre, on rim, f32).
const LIGHTS_GET: Addr = Addr(0x4a8_3f70);
const LIGHTS_SET: Addr = Addr(0x4a9_0310);
pub(super) const BODY_GET: Addr = Addr(0x4a8_6150);
const BODY_SET: Addr = Addr(0x4a9_1fd0);
const TYRE_BURST_IS: Addr = Addr(0x4a8_aaf0);
const TYRE_BURST: Addr = Addr(0x4a9_4c70);
/// SMASH_VEHICLE_WINDOW (vehicle 2, index); SET_VEHICLE_DOOR_BROKEN (vehicle
/// 2, door, delete).
const SMASH_WINDOW: Addr = Addr(0x4a9_5660);
const DOOR_BROKEN: Addr = Addr(0x4a9_2bc0);
/// _GET_VEHICLE_CHILD_MOD_ITEMS / _GET_MOD_ITEM_LINKED_ITEMS (item u32, out
/// slot) -> bool: managed arrays of item hashes.
const CHILD_ITEMS: Addr = Addr(0x4a8_6220);
const LINKED_ITEMS: Addr = Addr(0x4a8_43d0);
/// _SET_PETROL_LEVEL_FRACTION (vehicle 2, f32).
const FUEL_SET: Addr = Addr(0x4a9_0d90);
const VEHICLE_USING: Addr = Addr(0x4bf_5050);
const IN_ANY_VEHICLE: Addr = Addr(0x4bf_5e90);
const QUEUE_SAVE: Addr = Addr(0x3e8_eb30);
const SAVE_STATUS: Addr = Addr(0x3e8_7d00);
/// The title's own functions (read the plate; write it as its plate reset
/// does), its vehicle natives' lock, the stored states' list.
const SHADER_COMPONENT: Addr = Addr(0x4ec_8c40);
const PLATE_DATA: Addr = Addr(0x37_d880);
const PLATE_GET: Addr = Addr(0x129_41f0);
const PLATE_SET: Addr = Addr(0x38a_34c0);
const PLATE_APPLY: Addr = Addr(0x3d3_b2b0);
const LOCK: Addr = Addr(0x4b40);
const UNLOCK: Addr = Addr(0x4d9_dab0);
const VEHICLE_LOCK: Addr = Addr(0xaad_44e0);
const STATES: Addr = Addr(0xa4b_9c28);
/// Item order on the mod component: +0x304 count, +0x308 the item pointers.
const MAX_ROUNDS: u32 = 8;

/// A car's look.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Record {
    pub(super) model: u64,
    pub(super) items: Vec<u32>,
    paints: [i32; 4],
    plate: [u8; 8],
    mirror: [u8; 8],
    mflag: u8,
    kit: u32,
    v350: u32,
    vf8: u16,
    c16_80: u32,
    dirt: f32,
    mud: f32,
    idirt: f32,
    tint: i32,
    ptype: i32,
    extras: u32,
    roof: i32,
    /// The fuel fraction the title's stored state keeps (+0xb0).
    pub(super) fuel: f32,
    /// Light groups on (a bit per LIGHT_GROUPS entry, _GET_LIGHTS_STATE).
    lights: u32,
    /// Damage, compared but not put back: body health, burst tyres 0-5.
    body: f32,
    tyres: u32,
}

/// The light groups refs\vise names [C]: low beams, full beams, side lights,
/// cabin, brake, left and right indicators, taxi sign.
const LIGHT_GROUPS: [u32; 8] = [0xc6a2_c4f2, 0xe3a0_bac9, 0x3edd_8f5c, 0xbd3f_844b, 0x6d5b_c0dc, 0xe91d_4563, 0xf9c8_d7fc, 0x5d24_f2b3];

fn f(v: f32) -> u64 {
    u64::from(v.to_bits())
}

fn hex8(b: &[u8; 8]) -> String {
    b.iter().map(|c| format!("{c:02x}")).collect()
}

fn unhex8(s: &str) -> [u8; 8] {
    let mut out = [0u8; 8];
    for (k, o) in out.iter_mut().enumerate() {
        *o = s.get(k * 2..k * 2 + 2).and_then(|x| u8::from_str_radix(x, 16).ok()).unwrap_or(0);
    }
    out
}

fn text8(b: &[u8; 8]) -> String {
    b.iter().map(|&c| if c.is_ascii_graphic() || c == b' ' { c as char } else { '.' }).collect()
}

/// The vehicle's CVehicle, its ECS id (+0x9c), its mod component and its
/// shader component (the plate and dirt owner).
///
/// # Safety
/// On a script thread; `v` a live vehicle.
unsafe fn parts(image: usize, v: [u64; 2]) -> Option<(usize, usize, usize)> {
    // SAFETY: the title's own lookups (no writes), by contract.
    unsafe {
        let of_handle: extern "win64" fn(*const u64) -> usize = std::mem::transmute(image + VEHICLE_OF_HANDLE);
        let veh = of_handle(v.as_ptr());
        if veh == 0 {
            return None;
        }
        let id = u32_at(&read(veh + 0x9c, 4)?, 0);
        let modc: extern "win64" fn(u32) -> usize = std::mem::transmute(image + MOD_COMPONENT);
        let shc: extern "win64" fn(u32) -> usize = std::mem::transmute(image + SHADER_COMPONENT);
        Some((veh, modc(id), shc(id)))
    }
}

/// The plate data (FUN_14037d880 on the shader component's +8 owner).
///
/// # Safety
/// As `parts`.
unsafe fn plate_data(image: usize, shader: usize) -> Option<(usize, usize)> {
    if shader == 0 {
        return None;
    }
    let owner = u64_at(&read(shader + 8, 8)?, 0) as usize;
    // SAFETY: the title's lookup (masks the owner, reads its +0x28).
    let data: extern "win64" fn(usize) -> usize = unsafe { std::mem::transmute(image + PLATE_DATA) };
    let d = data(owner);
    (d != 0).then_some((owner, d))
}

/// The plate as the car shows it: its glyphs decoded by the title.
///
/// # Safety
/// As `parts`.
unsafe fn plate_shown(image: usize, shader: usize) -> [u8; 8] {
    let mut out = [b' '; 8];
    // SAFETY: by contract.
    unsafe {
        let Some((_, d)) = plate_data(image, shader) else { return [0; 8] };
        let get: extern "win64" fn(usize) -> usize = std::mem::transmute(image + PLATE_GET);
        let s = get(d);
        if s == 0 {
            return [0; 8];
        }
        if let Some(b) = read(s, 8) {
            for k in 0..8 {
                if b[k] == 0 {
                    break;
                }
                out[k] = b[k];
            }
        }
    }
    out
}

/// The plate text put back as the title's own reset does it: the text set in
/// the plate data, the plate shader given it, the 8 bytes copied to the mod
/// component's +0x508; under the vehicle natives' lock.
///
/// # Safety
/// On the maker thread; `v` a live vehicle of ours.
pub(super) unsafe fn plate_put(image: usize, v: [u64; 2], text: &[u8; 8]) -> bool {
    // SAFETY: by contract; the title's own setter and shader upload, with a
    // NUL-ended copy of the text on our stack.
    unsafe {
        let Some((_, modc, shader)) = parts(image, v) else { return false };
        let Some((owner, d)) = plate_data(image, shader) else { return false };
        let lock: extern "win64" fn(usize) = std::mem::transmute(image + LOCK);
        let unlock: extern "win64" fn(usize) = std::mem::transmute(image + UNLOCK);
        let set: extern "win64" fn(usize, *const u8, i32, i32) -> i32 = std::mem::transmute(image + PLATE_SET);
        let apply: extern "win64" fn(usize, usize) = std::mem::transmute(image + PLATE_APPLY);
        let mut buf = [0u8; 16];
        buf[..8].copy_from_slice(text);
        lock(image + VEHICLE_LOCK);
        set(d, buf.as_ptr(), 0, 8);
        apply(owner, d);
        if modc != 0 {
            std::ptr::copy_nonoverlapping(text.as_ptr(), (modc + 0x508) as *mut u8, 8);
        }
        unlock(image + VEHICLE_LOCK);
        true
    }
}

/// A car's look now.
///
/// # Safety
/// As `call`, on a script thread; `v` a live vehicle.
pub(super) unsafe fn record_of(image: usize, v: [u64; 2], model: u64) -> Option<Record> {
    // SAFETY: by contract, throughout.
    unsafe {
        let (veh, modc, shader) = parts(image, v)?;
        let mut r = Record { model, items: items_on(image, v), ..Default::default() };
        for (k, (slot, _)) in PAINT_SLOTS.iter().enumerate() {
            r.paints[k] = call(image + ITEM_IN_SLOT, &[v[0], v[1], u64::from(*slot)])[0] as i32;
        }
        r.plate = plate_shown(image, shader);
        if modc != 0 {
            let m = read(modc, 0x520)?;
            r.mirror.copy_from_slice(&m[0x508..0x510]);
            r.mflag = m[0x510];
            r.kit = u32_at(&m, 0x2e0);
            r.v350 = u32_at(&m, 0x350);
        }
        r.vf8 = read(veh + 0xf8, 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]));
        if shader != 0 {
            r.c16_80 = read(shader + 0x80, 4).map_or(0, |b| u32_at(&b, 0));
        }
        r.dirt = f32::from_bits(call(image + DIRT_GET, &[v[0], v[1]])[0] as u32);
        r.mud = f32::from_bits(call(image + MUD_GET, &[v[0], v[1]])[0] as u32);
        r.idirt = f32::from_bits(call(image + IDIRT_GET, &[v[0], v[1]])[0] as u32);
        r.tint = call(image + TINT, &[v[0], v[1]])[0] as i32;
        r.ptype = call(image + PLATE_TYPE, &[v[0], v[1]])[0] as i32;
        for k in 0..21u64 {
            if call(image + EXTRA_ON, &[v[0], v[1], k])[0] & 0xff != 0 {
                r.extras |= 1 << k;
            }
        }
        r.roof = if call(image + IS_CONVERTIBLE, &[v[0], v[1], 0])[0] & 0xff != 0 { call(image + ROOF_STATE, &[v[0], v[1]])[0] as i32 } else { -1 };
        for (k, grp) in LIGHT_GROUPS.iter().enumerate() {
            if call(image + LIGHTS_GET, &[v[0], v[1], u64::from(*grp)])[0] & 0xff != 0 {
                r.lights |= 1 << k;
            }
        }
        r.body = f32::from_bits(call(image + BODY_GET, &[v[0], v[1]])[0] as u32);
        for k in 0..6u64 {
            if call(image + TYRE_BURST_IS, &[v[0], v[1], k, 0])[0] & 0xff != 0 {
                r.tyres |= 1 << k;
            }
        }
        Some(r)
    }
}

/// The record as one line of the record file.
pub(super) fn to_line(label: &str, r: &Record, state: &[(usize, String)]) -> String {
    let mut s = format!(
        "lot-rt {label} model {:016x} items {} {} paints {} plate {} mirror {} mflag {:02x} kit {:08x} v350 {:08x} vf8 {:04x} c16_80 {:08x} dirt {:08x} mud {:08x} idirt {:08x} tint {} ptype {} extras {:08x} roof {} fuel {:08x} lights {:02x} body {:08x} tyres {:02x}",
        r.model,
        r.items.len(),
        r.items.iter().map(|i| format!("{i:08x}")).collect::<Vec<_>>().join(","),
        r.paints.iter().map(|p| format!("{:08x}", *p as u32)).collect::<Vec<_>>().join(","),
        hex8(&r.plate),
        hex8(&r.mirror),
        r.mflag,
        r.kit,
        r.v350,
        r.vf8,
        r.c16_80,
        r.dirt.to_bits(),
        r.mud.to_bits(),
        r.idirt.to_bits(),
        r.tint,
        r.ptype,
        r.extras,
        r.roof,
        r.fuel.to_bits(),
        r.lights,
        r.body.to_bits(),
        r.tyres
    );
    s.push_str(" state ");
    s.push_str(&state.iter().map(|(o, v)| format!("{o:x}={v}")).collect::<Vec<_>>().join(";"));
    s
}

/// A line of the record file read back: label, record, the game's state.
pub(super) fn from_line(line: &str) -> Option<(String, Record, Vec<(usize, String)>)> {
    let w: Vec<&str> = line.split_whitespace().collect();
    if w.first() != Some(&"lot-rt") || w.len() < 4 {
        return None;
    }
    let label = w[1].to_owned();
    let get = |k: &str| w.iter().position(|x| *x == k).and_then(|i| w.get(i + 1)).copied();
    let hx = |k: &str| get(k).and_then(|v| u64::from_str_radix(v, 16).ok()).unwrap_or(0);
    let mut r = Record { model: hx("model"), ..Default::default() };
    if let Some(i) = w.iter().position(|x| *x == "items") {
        let n: usize = w.get(i + 1).and_then(|v| v.parse().ok()).unwrap_or(0);
        if n > 0 {
            r.items = w.get(i + 2).map(|v| v.split(',').filter_map(|x| u32::from_str_radix(x, 16).ok()).collect()).unwrap_or_default();
        }
    }
    if let Some(p) = get("paints") {
        for (k, x) in p.split(',').take(4).enumerate() {
            r.paints[k] = u32::from_str_radix(x, 16).unwrap_or(0) as i32;
        }
    }
    r.plate = unhex8(get("plate").unwrap_or(""));
    r.mirror = unhex8(get("mirror").unwrap_or(""));
    r.mflag = hx("mflag") as u8;
    r.kit = hx("kit") as u32;
    r.v350 = hx("v350") as u32;
    r.vf8 = hx("vf8") as u16;
    r.c16_80 = hx("c16_80") as u32;
    r.dirt = f32::from_bits(hx("dirt") as u32);
    r.mud = f32::from_bits(hx("mud") as u32);
    r.idirt = f32::from_bits(hx("idirt") as u32);
    r.tint = get("tint").and_then(|v| v.parse().ok()).unwrap_or(0);
    r.ptype = get("ptype").and_then(|v| v.parse().ok()).unwrap_or(0);
    r.extras = hx("extras") as u32;
    r.roof = get("roof").and_then(|v| v.parse().ok()).unwrap_or(-1);
    r.fuel = f32::from_bits(hx("fuel") as u32);
    r.lights = hx("lights") as u32;
    r.body = f32::from_bits(hx("body") as u32);
    r.tyres = hx("tyres") as u32;
    let state = get("state")
        .map(|s| s.split(';').filter_map(|e| e.split_once('=').and_then(|(o, v)| Some((usize::from_str_radix(o, 16).ok()?, v.to_owned())))).collect())
        .unwrap_or_default();
    Some((label, r, state))
}

/// Every field that differs between the record `a` and the car's look `b`.
pub(super) fn differences(a: &Record, b: &Record) -> Vec<String> {
    let mut d = Vec::new();
    if a.model != b.model {
        d.push(format!("model {:x} / {:x}", a.model, b.model));
    }
    let only_a: Vec<String> = a.items.iter().filter(|x| !b.items.contains(x)).map(|x| format!("{x:08x}")).collect();
    let only_b: Vec<String> = b.items.iter().filter(|x| !a.items.contains(x)).map(|x| format!("{x:08x}")).collect();
    if !only_a.is_empty() || !only_b.is_empty() || a.items.len() != b.items.len() {
        d.push(format!("items: {} / {}, only in the record [{}], only on the car [{}]", a.items.len(), b.items.len(), only_a.join(" "), only_b.join(" ")));
    }
    let mut field = |name: &str, same: bool, av: String, bv: String| {
        if !same {
            d.push(format!("{name} {av} / {bv}"));
        }
    };
    field("paints", a.paints == b.paints, format!("{:08x?}", a.paints.map(|x| x as u32)), format!("{:08x?}", b.paints.map(|x| x as u32)));
    field("plate", a.plate == b.plate, format!("{:?}", text8(&a.plate)), format!("{:?}", text8(&b.plate)));
    field("plate copy (+0x508)", a.mirror == b.mirror, hex8(&a.mirror), hex8(&b.mirror));
    field("plate flag (+0x510)", a.mflag == b.mflag, format!("{:02x}", a.mflag), format!("{:02x}", b.mflag));
    field("mod kit", a.kit == b.kit, format!("{:08x}", a.kit), format!("{:08x}", b.kit));
    field("mod component +0x350", a.v350 == b.v350, format!("{:08x}", a.v350), format!("{:08x}", b.v350));
    field("vehicle +0xf8", a.vf8 == b.vf8, format!("{:04x}", a.vf8), format!("{:04x}", b.vf8));
    field("shader +0x80", a.c16_80 == b.c16_80, format!("{:08x}", a.c16_80), format!("{:08x}", b.c16_80));
    field("dirt", (a.dirt - b.dirt).abs() < 0.005, format!("{:.3}", a.dirt), format!("{:.3}", b.dirt));
    field("mud", (a.mud - b.mud).abs() < 0.005, format!("{:.3}", a.mud), format!("{:.3}", b.mud));
    field("inside dirt", (a.idirt - b.idirt).abs() < 0.005, format!("{:.3}", a.idirt), format!("{:.3}", b.idirt));
    field("window tint", a.tint == b.tint, a.tint.to_string(), b.tint.to_string());
    field("plate type", a.ptype == b.ptype, a.ptype.to_string(), b.ptype.to_string());
    field("extras", a.extras == b.extras, format!("{:x}", a.extras), format!("{:x}", b.extras));
    field("roof", a.roof == b.roof, a.roof.to_string(), b.roof.to_string());
    field("fuel", (a.fuel - b.fuel).abs() < 0.001, format!("{:.4}", a.fuel), format!("{:.4}", b.fuel));
    field("lights", a.lights == b.lights, format!("{:02x}", a.lights), format!("{:02x}", b.lights));
    d
}

/// Damage the copy does not get back (the lead: dents need not be kept; say
/// what happens): body health and burst tyres, source / copy.
pub(super) fn damage_notes(a: &Record, b: &Record) -> String {
    format!("body health {:.0} / {:.0}, burst tyres {:02x} / {:02x}", a.body, b.body, a.tyres, b.tyres)
}

/// Vehicle audit only. Compare the inventory's candidate key against the
/// existing IDs. Calling game_state here would create another stored state.
pub(crate) fn audit_stored_build(image: usize, key: u32) -> Option<(usize, bool)> {
    let at = image + STATES;
    let head = read(at, 0x10)?;
    let count = u32_at(&head, 4) as usize;
    if count == 0 || count > 4096 || count > u32_at(&head, 0) as usize {
        return None;
    }
    let list = u64_at(&head, 8) as usize;
    let ptrs = read(list, count * 8)?;
    let mut found = false;
    for i in 0..count {
        let obj = u64_at(&ptrs, i * 8) as usize;
        let id = read(obj.checked_add(0x10)?, 4)?;
        if u32_at(&id, 0) == key {
            found = true;
            break;
        }
    }
    // An unreadable or changing list cannot establish a missing ID.
    (read(at, 0x10)? == head && read(list, count * 8)? == ptrs).then_some((count, found))
}

/// The title's detailed stored state of a car, offset by offset: the id
/// (low half of +0x10) and array capacities left out, a pointer replaced by
/// its first 0x40 bytes (an array's by its elements).
///
/// # Safety
/// As `call`, on a script thread; `v` a live vehicle.
pub(super) unsafe fn game_state(image: usize, v: [u64; 2]) -> Option<(u32, Vec<(usize, String)>)> {
    // SAFETY: by contract; the native adds a state, the list is read only.
    unsafe {
        let id = call(image + STORE_STATE, &[v[0], v[1], 1])[0] as u32;
        if id == 0 {
            return None;
        }
        let head = read(image + STATES, 0x10)?;
        let (count, data) = (u32_at(&head, 4) as usize, u64_at(&head, 8) as usize);
        let ptrs = read(data, count.min(4096) * 8)?;
        let obj = (0..count.min(4096)).map(|k| u64_at(&ptrs, k * 8) as usize).find(|&o| read(o + 0x10, 4).is_some_and(|b| u32_at(&b, 0) == id))?;
        let b = read(obj, 0xe0)?;
        let looks_ptr = |q: u64| (0x1_0000_0000..0x8000_0000_0000).contains(&q) && q & 7 == 0;
        let hexb = |x: &[u8]| x.iter().map(|c| format!("{c:02x}")).collect::<String>();
        let raw = |o: usize, w: usize| hexb(&b[o..o + w]);
        let follow = |o: usize| {
            let q = u64_at(&b, o);
            if looks_ptr(q) { format!("p{}", read(q as usize, 0x40).map_or_else(|| "?".to_owned(), |x| hexb(&x))) } else { format!("{q:016x}") }
        };
        let array = |o: usize, size: usize| {
            let n = (u64_at(&b, o) >> 32) as usize;
            if n == 0 { "n0".to_owned() } else { format!("n{n}:{}", read(u64_at(&b, o + 8) as usize, (n * size).min(0x4000)).map_or_else(|| "?".to_owned(), |x| hexb(&x))) }
        };
        // What FUN_141c729d0 writes, at its widths (the constructor FUN_141a36c70
        // leaves +0x16, +0x6c and +0xdc unset: they hold stale bytes).
        let mut out = vec![(0x00, raw(0x00, 8)), (0x08, raw(0x08, 8)), (0x14, raw(0x14, 2)), (0x18, raw(0x18, 4)), (0x1c, raw(0x1c, 4)), (0x20, array(0x20, 4)), (0x30, follow(0x30)), (0x38, follow(0x38)), (0x40, array(0x40, 0x20)), (0x50, follow(0x50)), (0x58, follow(0x58)), (0x60, raw(0x60, 8)), (0x68, raw(0x68, 4))];
        for o in (0x70..0xa0).step_by(8) {
            out.push((o, follow(o)));
        }
        out.extend([(0xa0, array(0xa0, 4)), (0xb0, raw(0xb0, 4)), (0xb4, raw(0xb4, 4)), (0xb8, raw(0xb8, 8)), (0xc0, follow(0xc0)), (0xc8, raw(0xc8, 1)), (0xd0, raw(0xd0, 4)), (0xd4, raw(0xd4, 4)), (0xd8, raw(0xd8, 4))]);
        Some((id, out))
    }
}

/// The fuel fraction in a stored state (+0xb0, an f32).
fn fuel_of(st: &[(usize, String)]) -> f32 {
    st.iter().find(|(o, _)| *o == 0xb0).and_then(|(_, v)| u32::from_str_radix(v, 16).ok()).map_or(0.0, |x| f32::from_bits(u32::from_be(x)))
}

pub(super) fn state_differences(a: &[(usize, String)], b: &[(usize, String)]) -> Vec<String> {
    let mut d = Vec::new();
    // The stored item list (+0x20) compared as a set: the title orders a car's
    // list itself (runs 906-907: taking every item off and putting the record's
    // on in its order gave the same order again).
    let set = |v: &str| {
        let mut x: Vec<String> = v.split_once(':').map_or("", |p| p.1).as_bytes().chunks(8).map(|c| String::from_utf8_lossy(c).into_owned()).collect();
        x.sort();
        x
    };
    for (o, va) in a {
        match b.iter().find(|(ob, _)| ob == o) {
            Some((_, vb)) if *o == 0x20 && set(va) == set(vb) && va.split(':').next() == vb.split(':').next() => {}
            Some((_, vb)) if vb == va => {}
            Some((_, vb)) => d.push(format!("state +{o:#x}: {} / {}", short(va), short(vb))),
            None => d.push(format!("state +{o:#x}: missing")),
        }
    }
    d
}

fn short(s: &str) -> String {
    if s.len() > 48 { format!("{}..({} chars)", &s[..48], s.len()) } else { s.to_owned() }
}

/// Dirt put on a car (the test's look).
///
/// # Safety
/// As `call`; `v` ours.
pub(super) unsafe fn dirt_put(image: usize, v: [u64; 2], level: f32) {
    // SAFETY: by contract.
    unsafe { call(image + DIRT_SET, &[v[0], v[1], f(level)]) };
}

/// The record's plate text.
pub(super) fn plate_of(r: &Record) -> [u8; 8] {
    r.plate
}

/// _GET_VEHICLE_PETROL_CAPACITY_AND_LEVEL (vehicle 2, capacity*, level*).
const PETROL: Addr = Addr(0x4a8_6fc0);

/// The fuel fraction now (level over capacity; 0 when unknown), read without
/// adding a stored state to the title's list.
///
/// # Safety
/// As `call`; `v` live.
pub(super) unsafe fn fuel_now(image: usize, v: [u64; 2]) -> f32 {
    let (mut cap, mut lvl) = (0u64, 0u64);
    // SAFETY: by contract; the native writes one value into each slot.
    unsafe { call(image + PETROL, &[v[0], v[1], &mut cap as *mut u64 as u64, &mut lvl as *mut u64 as u64]) };
    let (c, l) = (f32::from_bits(cap as u32), f32::from_bits(lvl as u32));
    if c > 0.0 && c.is_finite() && l.is_finite() { (l / c).clamp(0.0, 1.0) } else { 0.0 }
}

/// The lot's own restore of a car's items (one round per call).
pub(super) enum Round {
    Again,
    /// Done; the number of record items still missing.
    Done(usize),
}

/// One round of putting the record's items on `car`: extra items off, then
/// missing ones on; never every item off (run 908 crashed the game a frame
/// after a car was emptied).
///
/// # Safety
/// As `call`, on the maker thread; `car` ours.
pub(super) unsafe fn restore_round(image: usize, car: [u64; 2], rec: &Record, round: &mut u32, last: &mut (usize, usize), stuck: &mut u32) -> Round {
    // SAFETY: by contract.
    unsafe {
        let on = items_on(image, car);
        let missing = rec.items.iter().filter(|x| !on.contains(x)).count();
        let extra = on.iter().filter(|x| !rec.items.contains(x)).count();
        if missing == 0 && extra == 0 {
            return Round::Done(0);
        }
        *stuck = if (missing, extra) == *last && *round >= 2 { *stuck + 1 } else { 0 };
        *last = (missing, extra);
        if *stuck >= 2 || *round >= MAX_ROUNDS {
            return Round::Done(missing);
        }
        *round += 1;
        if extra > 0 && *round % 2 == 1 {
            if extra >= on.len() {
                tracing::warn!("lot: every item of the car would come off ({extra} of {}): refused", on.len());
                return Round::Done(missing);
            }
            for &x in on.iter().filter(|x| !rec.items.contains(x)) {
                call(image + REMOVE_MOD_ITEM, &[car[0], car[1], u64::from(x)]);
            }
        } else {
            for &x in rec.items.iter().filter(|x| !on.contains(x)) {
                call(image + ADD_MOD_ITEM, &[car[0], car[1], u64::from(x)]);
            }
        }
        Round::Again
    }
}

/// The record's plate, dirt, fuel and lights put on the car (as the round
/// trip's last step).
///
/// # Safety
/// As `finish`.
pub(super) unsafe fn finish_pub(image: usize, v: [u64; 2], rec: &Record) -> bool {
    // SAFETY: by contract.
    unsafe { finish(image, v, rec) }
}

/// A managed array the title put in a slot: its u32 elements.
fn array(slot: u64) -> Vec<u32> {
    super::array_u32(slot)
}

/// The car's mod slots, each with the items the slot offers and the item on
/// the car now.
///
/// # Safety
/// As `call`, on a script thread.
unsafe fn slots(image: usize, v: [u64; 2]) -> Vec<(u32, Vec<u32>, Vec<u32>)> {
    // SAFETY: by contract; the natives fill managed arrays into our slots. The
    // filter is an empty array (count 0 at +8; the title reads it).
    unsafe {
        let mut slot = 0u64;
        call(image + MOD_SLOTS, &[v[0], v[1], &mut slot as *mut u64 as u64]);
        let list = array(slot);
        let on = items_on(image, v);
        // (Run 906: _GET_MOD_ITEMS_FOR_SLOT with an empty filter gives none;
        // _GET_MOD_ITEMS_IN_SLOT_ON_VEHICLE gives the slot's whole list, e.g.
        // 249 paints, about 1,700 in LIVERY 0x805d8f10.)
        list.into_iter()
            .map(|s| {
                let mut c = 0u64;
                call(image + ITEMS_IN_SLOT, &[v[0], v[1], u64::from(s), &mut c as *mut u64 as u64]);
                let offered = array(c);
                let current: Vec<u32> = offered.iter().copied().filter(|x| on.contains(x)).collect();
                (s, offered, current)
            })
            .collect()
    }
}

fn mix(label: &str, slot: u32) -> usize {
    let mut h: u32 = 0x811c_9dc5;
    for b in label.bytes().chain(slot.to_le_bytes()) {
        h ^= u32::from(b);
        h = h.wrapping_mul(0x0100_0193);
    }
    h as usize
}

/// The car customised part by part, as a shop does: in every slot that
/// offers more than the item on the car, another item of the slot's list
/// (chosen from the label). (slots, changed).
///
/// # Safety
/// As `call`, on the maker thread.
pub(super) unsafe fn customise_parts(image: usize, v: [u64; 2], label: &str) -> (usize, usize, Vec<String>) {
    // SAFETY: by contract.
    unsafe {
        let all = slots(image, v);
        let wanted = shop_slots();
        let mut changed = 0;
        let mut notes = Vec::new();
        for (s, offered, on) in all.iter().filter(|x| wanted.is_empty() || wanted.contains(&x.0)) {
            // Another item of the slot whose own slot is this one (an add alone,
            // as run 909's Sanchez: 0 differences; taking the old part off first
            // left two parts in more slots, run 910).
            let free: Vec<u32> = offered.iter().copied().filter(|x| !on.contains(x)).collect();
            let pick = (0..free.len().min(16)).map(|k| free[(mix(label, *s) + k) % free.len()]).find(|&x| call(image + super::ITEM_SLOT, &[u64::from(x)])[0] as u32 == *s);
            let Some(item) = pick else {
                notes.push(format!("{s:08x}:{}/{}", offered.len(), on.len()));
                continue;
            };
            call(image + ADD_MOD_ITEM, &[v[0], v[1], u64::from(item)]);
            changed += 1;
            notes.push(format!("{s:08x}:{}/{}->{item:08x}", offered.len(), on.len()));
        }
        (all.len(), changed, notes)
    }
}

/// The slots a shop changes in the test (`LARP_LOT_RT_SLOTS=<hex>,...`, `all`):
/// by default the four paint slots, LIVERY 0x805d8f10 and seven other slots
/// with a list (run 907's slot lists).
fn shop_slots() -> Vec<u32> {
    match super::super::switch("LARP_LOT_RT_SLOTS").as_deref() {
        Some("all") => Vec::new(),
        Some(v) => v.split(',').filter_map(|x| u32::from_str_radix(x.trim().trim_start_matches("0x"), 16).ok()).collect(),
        None => vec![0xfdb5_08cb, 0x9685_3611, 0x5a3d_8325, 0x32a8_7bf6, 0x805d_8f10, 0x4508_0836, 0xfb1f_80ff, 0x4626_8fee, 0x1b06_0a0c, 0xcabb_242f, 0xd0f9_73d1, 0x18ea_4fe3],
    }
}

/// Slots that hold more than one of the car's items (by each item's own slot).
///
/// # Safety
/// As `call`.
unsafe fn doubles(image: usize, items: &[u32]) -> Vec<(u32, Vec<u32>)> {
    let mut by: Vec<(u32, Vec<u32>)> = Vec::new();
    for &x in items {
        // SAFETY: by contract.
        let sl = unsafe { call(image + super::ITEM_SLOT, &[u64::from(x)]) }[0] as u32;
        if sl == u32::MAX || sl == 0 {
            continue;
        }
        match by.iter_mut().find(|e| e.0 == sl) {
            Some(e) => e.1.push(x),
            None => by.push((sl, vec![x])),
        }
    }
    by.retain(|e| e.1.len() > 1);
    by
}

/// The record's plate, dirt, mud and inside dirt put on the car.
///
/// # Safety
/// As `call`, on the maker thread.
unsafe fn finish(image: usize, v: [u64; 2], rec: &Record) -> bool {
    // SAFETY: by contract.
    unsafe {
        let shown = parts(image, v).map(|(_, _, sh)| plate_shown(image, sh));
        let mut plate = true;
        if shown != Some(rec.plate) && rec.plate != [0; 8] {
            plate = plate_put(image, v, &rec.plate);
        }
        call(image + MUD_SET, &[v[0], v[1], f(rec.mud.clamp(0.0, 1.0))]);
        call(image + IDIRT_SET, &[v[0], v[1], f(rec.idirt.clamp(0.0, 1.0))]);
        call(image + DIRT_SET, &[v[0], v[1], f(rec.dirt.clamp(0.0, 1.0))]);
        if rec.fuel > 0.0 {
            call(image + FUEL_SET, &[v[0], v[1], f(rec.fuel.clamp(0.0, 1.0))]);
        }
        for (k, grp) in LIGHT_GROUPS.iter().enumerate() {
            let on = rec.lights >> k & 1 != 0;
            if (call(image + LIGHTS_GET, &[v[0], v[1], u64::from(*grp)])[0] & 0xff != 0) != on {
                call(image + LIGHTS_SET, &[v[0], v[1], u64::from(*grp), u64::from(on), 0, 0]);
            }
        }
        // The vehicle's random seed (+0xf8, a u16 the title keeps in its stored
        // state and draws random choices from), written back.
        if let Some((veh, _, _)) = parts(image, v) {
            std::ptr::write_unaligned((veh + 0xf8) as *mut u16, rec.vf8);
        }
        plate
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Src {
    Make,
    Using,
    Near(f32, u64),
    Load,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Step {
    Ask,
    MakeSource,
    WaitSource,
    Customise,
    Dirt,
    Read,
    Store,
    Gone,
    AskCopy,
    WaitCopy,
    Rounds,
    Finish,
    Verify,
    Done,
}

struct Job {
    label: String,
    src: Src,
    key: u64,
    spot: [f32; 4],
    step: Step,
    next: u64,
    task: usize,
    holder: [u64; 4],
    since: u64,
    source: [u64; 2],
    copy: [u64; 2],
    rec: Option<Record>,
    state: Vec<(usize, String)>,
    round: u32,
    passes: u32,
    /// Rounds: (missing, extra) after the last, rounds without change, the
    /// empty-car pass done, the next round adds (after an emptying).
    last: (usize, usize),
    stuck: u32,
    emptied: bool,
    adds_only: bool,
    tries: u32,
    dmg: bool,
    lights: bool,
    log: Vec<String>,
}

static JOBS: Mutex<Vec<Job>> = Mutex::new(Vec::new());

fn file() -> std::path::PathBuf {
    let dir = std::env::var("LARP_LOT_RT_DIR").or_else(|_| std::env::var("LARP_DATA_DIR")).unwrap_or_else(|_| ".".into());
    std::path::Path::new(&dir).join("lot-rt-records.txt")
}

/// Adds a job from a test step.
pub(super) fn ask(label: &str, source: &str, spot: [f32; 4], opts: &str) {
    let (src, key) = match source.split_once('=') {
        Some(("make", m)) => (Src::Make, super::mm3(&m.to_ascii_lowercase())),
        Some(("near", r)) => {
            let mut it = r.split(',');
            let radius = it.next().and_then(|x| x.parse().ok()).unwrap_or(30.0);
            let model = it.next().map_or(0, |m| m.strip_prefix("0x").and_then(|h| u64::from_str_radix(h, 16).ok()).unwrap_or_else(|| super::mm3(&m.to_ascii_lowercase())));
            (Src::Near(radius, model), model)
        }
        _ if source == "using" => (Src::Using, 0),
        _ if source == "load" => (Src::Load, 0),
        _ => {
            tracing::warn!("lot rt {label}: source {source:?} not understood");
            return;
        }
    };
    JOBS.lock().unwrap_or_else(|e| e.into_inner()).push(Job { label: label.to_owned(), src, key, spot, step: Step::Ask, next: 0, task: 0, holder: [0; 4], since: 0, source: [0; 2], copy: [0; 2], rec: None, state: Vec::new(), round: 0, passes: 0, last: (0, 0), stuck: 0, emptied: false, adds_only: false, tries: 0, dmg: opts.contains("dmg"), lights: opts.contains("lights"), log: Vec::new() });
}

/// The game asked to save; its status logged.
///
/// # Safety
/// As `call`.
pub(super) unsafe fn save(image: usize) {
    // SAFETY: by contract.
    unsafe {
        let queued = call(image + QUEUE_SAVE, &[0])[0] & 0xff;
        tracing::info!("lot rt: the game asked to save: queued {queued}, status {}", call(image + SAVE_STATUS, &[0])[0] as i64);
    }
}

fn camera_for(spot: [f32; 4]) -> ([f32; 3], [f32; 3]) {
    let fwd = super::dir(spot[3]);
    let right = super::dir(spot[3] - 90.0);
    let t = [spot[0], spot[1], spot[2] + 0.7];
    ([t[0] + fwd[0] * 5.0 - right[0] * 3.5, t[1] + fwd[1] * 5.0 - right[1] * 3.5, t[2] + 1.3], t)
}

/// On the maker thread: the jobs, one at a time.
///
/// # Safety
/// As `call`, on the rooms' maker thread.
pub(super) unsafe fn tick(image: usize, native: usize, me: [u64; 2], now: u64, world: u64, shots: &mut Vec<(String, [f32; 3], [f32; 3], u64)>) {
    let Ok(mut jobs) = JOBS.try_lock() else { return };
    let Some(j) = jobs.iter_mut().find(|j| j.step != Step::Done) else { return };
    if now < j.next || !shots.is_empty() {
        return;
    }
    // SAFETY: by contract, throughout.
    unsafe {
        match j.step {
            Step::Ask => match j.src {
                Src::Make => {
                    call(image + REQUEST_MODEL, &[j.key]);
                    j.since = now;
                    j.step = Step::MakeSource;
                }
                Src::Using => {
                    if call(image + IN_ANY_VEHICLE, &[me[0], me[1], 0, 0, 0])[0] & 0xff == 0 {
                        tracing::warn!("lot rt {}: the player is in no vehicle", j.label);
                        j.step = Step::Done;
                        return;
                    }
                    let v = call(image + VEHICLE_USING, &[me[0], me[1], 0]);
                    j.source = [v[0], v[1]];
                    j.key = call(image + super::super::GET_ENTITY_MODEL, &[v[0], v[1]])[0];
                    j.step = Step::Read;
                }
                Src::Near(r, model) => {
                    let at = unplace(&call(image + GET_COORDS, &[me[0], me[1], 1]));
                    let mut list = super::super::vehicles_near(image, at, r);
                    list.retain(|(m, _, _)| model == 0 || *m == model);
                    list.sort_by(|a, b| super::super::dist(a.1, at).total_cmp(&super::super::dist(b.1, at)));
                    match list.first() {
                        Some(&(m, p, e)) => {
                            j.source = super::super::entity_handle(image, e);
                            j.key = m;
                            tracing::info!("lot rt {}: source: model {m:#018x} at ({:.1} {:.1} {:.1})", j.label, p[0], p[1], p[2]);
                            j.step = Step::Read;
                        }
                        None => {
                            tracing::warn!("lot rt {}: no vehicle within {r} m", j.label);
                            j.step = Step::Done;
                        }
                    }
                }
                Src::Load => {
                    let text = std::fs::read_to_string(file()).unwrap_or_default();
                    match text.lines().filter_map(from_line).filter(|(l, _, _)| *l == j.label).last() {
                        Some((_, r, st)) => {
                            tracing::info!("lot rt {}: record read back from {}: model {:#018x}, {} items, plate {:?}", j.label, file().display(), r.model, r.items.len(), text8(&r.plate));
                            j.key = r.model;
                            j.rec = Some(r);
                            j.state = st;
                            j.step = Step::AskCopy;
                        }
                        None => {
                            tracing::warn!("lot rt {}: no record in {}", j.label, file().display());
                            j.step = Step::Done;
                        }
                    }
                }
            },
            Step::MakeSource | Step::AskCopy => {
                if j.step == Step::AskCopy {
                    call(image + REQUEST_MODEL, &[j.key]);
                    if j.since == 0 {
                        j.since = now;
                    }
                }
                if call(image + HAS_MODEL_LOADED, &[j.key])[0] & 0xff == 0 && now < j.since + 15_000 {
                    return;
                }
                if !super::super::spawn_allowed(image) {
                    j.next = now + 1000;
                    return;
                }
                match start_vehicle(image, native, j.key, j.spot) {
                    Some((task, holder)) => {
                        j.task = task;
                        j.holder = holder;
                        j.since = now;
                        j.step = if j.step == Step::MakeSource { Step::WaitSource } else { Step::WaitCopy };
                    }
                    None if j.tries < 5 => {
                        // (Run 911: three copies were refused once, a second after
                        // their source was deleted; tried again.)
                        j.tries += 1;
                        tracing::info!("lot rt {}: not started, try {} again in 1 s", j.label, j.tries);
                        j.next = now + 1000;
                    }
                    None => {
                        tracing::warn!("lot rt {}: not started", j.label);
                        j.step = Step::Done;
                    }
                }
            }
            Step::WaitSource | Step::WaitCopy => {
                let mut holder = j.holder;
                let Some((e, status)) = poll(image, j.task, &mut holder, j.since, now) else { return };
                j.holder = holder;
                if e == [0; 2] {
                    tracing::warn!("lot rt {}: not made (status {status})", j.label);
                    j.step = Step::Done;
                    return;
                }
                settle(image, e, j.spot);
                if j.step == Step::WaitSource {
                    j.source = e;
                    j.step = Step::Customise;
                } else {
                    j.copy = e;
                    j.round = 0;
                    j.stuck = 0;
                    j.emptied = false;
                    j.step = Step::Rounds;
                }
                j.next = now + 1500;
            }
            Step::Customise => {
                let (n, changed, notes) = customise_parts(image, j.source, &j.label);
                tracing::info!("lot rt {}: customised: {n} slots, {changed} changed; slot:offered/on->chosen {}", j.label, notes.join(" "));
                let mut text = [b' '; 8];
                let t = format!("LOT{}", j.label.to_ascii_uppercase().chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>());
                for (k, c) in t.bytes().take(8).enumerate() {
                    text[k] = c;
                }
                // (The plate after the items: a plate style item sets its own text.)
                j.log.push(format!("custom plate {:?}", text8(&text)));
                j.rec = Some(Record { plate: text, ..Default::default() });
                j.step = Step::Dirt;
                j.next = now + 3000;
            }
            Step::Dirt => {
                if j.dmg {
                    call(image + TYRE_BURST, &[j.source[0], j.source[1], 0, 1, f(1000.0)]);
                    call(image + BODY_SET, &[j.source[0], j.source[1], f(0.4)]);
                    call(image + SMASH_WINDOW, &[j.source[0], j.source[1], 0]);
                    call(image + SMASH_WINDOW, &[j.source[0], j.source[1], 1]);
                    call(image + DOOR_BROKEN, &[j.source[0], j.source[1], 0, 0]);
                    tracing::info!("lot rt {}: damaged: front left tyre burst, body health 0.4, front windows smashed, front left door broken off", j.label);
                }
                if j.lights {
                    for grp in [LIGHT_GROUPS[0], LIGHT_GROUPS[5]] {
                        call(image + LIGHTS_SET, &[j.source[0], j.source[1], u64::from(grp), 1, 0, 0]);
                    }
                    tracing::info!("lot rt {}: low beams and the left indicator on", j.label);
                }
                let want = j.rec.as_ref().map_or([b' '; 8], |r| r.plate);
                let ok = plate_put(image, j.source, &want);
                call(image + MUD_SET, &[j.source[0], j.source[1], f(0.35)]);
                call(image + IDIRT_SET, &[j.source[0], j.source[1], f(0.25)]);
                call(image + DIRT_SET, &[j.source[0], j.source[1], f(0.55)]);
                tracing::info!("lot rt {}: plate {:?} put ({ok}); mud 0.35, inside dirt 0.25, dirt 0.55 set", j.label, text8(&want));
                j.rec = None;
                j.step = Step::Read;
                j.next = now + 2000;
            }
            Step::Read => {
                let Some(r) = record_of(image, j.source, j.key) else {
                    tracing::warn!("lot rt {}: the source could not be read", j.label);
                    j.step = Step::Done;
                    return;
                };
                let dbl = doubles(image, &r.items);
                if !dbl.is_empty() {
                    tracing::warn!("lot rt {}: the source has {} slots with two or more items: {}", j.label, dbl.len(), dbl.iter().map(|(sl, l)| format!("{sl:08x}: {}", hexes(l))).collect::<Vec<_>>().join("; "));
                }
                let st = game_state(image, j.source).map(|x| x.1).unwrap_or_default();
                if st.is_empty() {
                    tracing::warn!("lot rt {}: the game's stored state of the source could not be had", j.label);
                }
                let mut r = r;
                r.fuel = fuel_of(&st);
                let line = to_line(&j.label, &r, &st);
                let path = file();
                let written = {
                    use std::io::Write as _;
                    std::fs::OpenOptions::new().create(true).append(true).open(&path).and_then(|mut fh| writeln!(fh, "{line}").and_then(|_| fh.sync_all()))
                };
                tracing::info!("lot rt {}: record: model {:#018x}, {} items, paints {:08x?}, plate {:?} (copy {:?}, flag {:02x}), kit {:08x}, dirt {:.2}, mud {:.2}, inside dirt {:.2}, tint {}, plate type {}, extras {:x}, roof {}; game state {} fields; {} bytes written to {} ({:?})", j.label, r.model, r.items.len(), r.paints.map(|x| x as u32), text8(&r.plate), text8(&r.mirror), r.mflag, r.kit, r.dirt, r.mud, r.idirt, r.tint, r.ptype, r.extras, r.roof, st.len(), line.len() + 1, path.display(), written.as_ref().err());
                // Read back what was written before the car may go.
                let back = std::fs::read_to_string(&path).ok().and_then(|t| t.lines().filter_map(from_line).filter(|(l, _, _)| *l == j.label).last());
                let verified = back.as_ref().is_some_and(|(_, b, s)| differences(&r, b).is_empty() && state_differences(&st, s).is_empty());
                tracing::info!("lot rt {}: the record read back from the file equals the car's look: {verified}", j.label);
                let (cam, at) = camera_for(j.spot);
                if j.src == Src::Make {
                    shots.push((format!("rt-{}-before", j.label), cam, at, world));
                } else {
                    let p = unplace(&call(image + GET_COORDS, &[j.source[0], j.source[1], 1]));
                    let h = f32::from_bits(call(image + super::GET_HEADING, &[j.source[0], j.source[1]])[0] as u32).to_degrees();
                    let (c2, a2) = camera_for([p[0], p[1], p[2] - 0.5, h]);
                    shots.push((format!("rt-{}-source", j.label), c2, a2, world));
                }
                j.rec = Some(r);
                j.state = st;
                if !verified {
                    tracing::warn!("lot rt {}: the record file does not hold the look: the car is kept", j.label);
                    j.step = Step::Done;
                    return;
                }
                if j.src == Src::Make {
                    // Deleted once its frame is taken (the jobs wait while a frame is due).
                    j.step = Step::Store;
                } else {
                    j.since = 0;
                    j.step = Step::AskCopy;
                    j.next = now + 2500;
                }
            }
            Step::Store => {
                let e = j.source;
                call(image + MISSION_ENTITY, &[e[0], e[1], 1, 1]);
                let mut h = e;
                call(image + DELETE_VEHICLE, &[h.as_mut_ptr() as u64]);
                j.step = Step::Gone;
                j.next = now + 1500;
            }
            Step::Gone => {
                let gone = call(image + DOES_EXIST, &[j.source[0], j.source[1]])[0] & 0xff == 0;
                tracing::info!("lot rt {}: the car removed: {gone}", j.label);
                j.since = 0;
                j.step = Step::AskCopy;
            }
            Step::Rounds => {
                let Some(rec) = j.rec.clone() else { return };
                let on = items_on(image, j.copy);
                let missing = rec.items.iter().filter(|x| !on.contains(x)).count();
                let extra = on.iter().filter(|x| !rec.items.contains(x)).count();
                if missing == 0 && extra == 0 {
                    tracing::info!("lot rt {}: items after {} rounds: {} of {}, the same set (order equal {})", j.label, j.round, on.len(), rec.items.len(), on == rec.items);
                    j.step = Step::Finish;
                    return;
                }
                if (missing, extra) == j.last && j.round >= 2 {
                    j.stuck += 1;
                } else {
                    j.stuck = 0;
                }
                j.last = (missing, extra);
                if j.stuck >= 2 || j.round >= MAX_ROUNDS {
                    if !j.emptied && missing > 0 {
                        // (Never every item off: run 908 crashed the game one frame after it.)
                        // A missing item that comes with another (a child or linked item of
                        // a record item): that parent taken off once, to be put on again with it.
                        j.emptied = true;
                        let lost: Vec<u32> = rec.items.iter().copied().filter(|x| !on.contains(x)).collect();
                        let mut parents = Vec::new();
                        for &par in rec.items.iter().filter(|x| on.contains(x)) {
                            for native in [CHILD_ITEMS, LINKED_ITEMS] {
                                let mut a = 0u64;
                                call(image + native, &[u64::from(par), &mut a as *mut u64 as u64]);
                                if super::array_u32(a).iter().any(|c| lost.contains(c)) && !parents.contains(&par) {
                                    parents.push(par);
                                }
                            }
                        }
                        let slots: Vec<String> = lost.iter().map(|&x| format!("{x:08x} slot {:08x}", call(image + super::ITEM_SLOT, &[u64::from(x)])[0] as u32)).collect();
                        for &par in &parents {
                            call(image + REMOVE_MOD_ITEM, &[j.copy[0], j.copy[1], u64::from(par)]);
                        }
                        tracing::info!("lot rt {}: {missing} missing after {} rounds ({}); parents among the record's items: [{}], taken off to be put on again", j.label, j.round, slots.join(", "), hexes(&parents));
                        j.round = 0;
                        j.stuck = 0;
                        j.adds_only = true;
                        j.next = now + 1500;
                        return;
                    }
                    tracing::info!("lot rt {}: items after {} rounds: {missing} missing [{}], {extra} extra", j.label, j.round, hexes(&rec.items.iter().copied().filter(|x| !on.contains(x)).collect::<Vec<_>>()));
                    j.step = Step::Finish;
                    return;
                }
                j.round += 1;
                if extra > 0 && extra >= on.len() {
                    // Never every item off a car (run 908: the game crashed a frame later).
                    tracing::warn!("lot rt {}: every item of the car would come off ({extra} of {}): refused; the record is not used", j.label, on.len());
                    j.step = Step::Done;
                    return;
                }
                if extra > 0 && !j.adds_only {
                    let mut n = 0;
                    for &x in on.iter().filter(|x| !rec.items.contains(x)) {
                        call(image + REMOVE_MOD_ITEM, &[j.copy[0], j.copy[1], u64::from(x)]);
                        n += 1;
                    }
                    tracing::info!("lot rt {}: round {}: {n} taken off", j.label, j.round);
                } else {
                    j.adds_only = false;
                    let mut n = 0;
                    for &x in rec.items.iter().filter(|x| !on.contains(x)) {
                        call(image + ADD_MOD_ITEM, &[j.copy[0], j.copy[1], u64::from(x)]);
                        n += 1;
                    }
                    if extra > 0 {
                        j.adds_only = false;
                    }
                    tracing::info!("lot rt {}: round {}: {n} added", j.label, j.round);
                }
                j.next = now + 1500;
            }
            Step::Finish => {
                let Some(rec) = j.rec.clone() else { return };
                let ok = finish(image, j.copy, &rec);
                tracing::info!("lot rt {}: plate, mud, inside dirt and dirt put (plate {ok})", j.label);
                j.step = Step::Verify;
                j.next = now + 2000;
            }
            Step::Verify => {
                let Some(rec) = j.rec.clone() else { return };
                let Some(mut now_rec) = record_of(image, j.copy, j.key) else { return };
                let st = game_state(image, j.copy).map(|x| x.1).unwrap_or_default();
                now_rec.fuel = fuel_of(&st);
                let mut d = differences(&rec, &now_rec);
                if j.state.is_empty() || st.is_empty() {
                    d.push(format!("game state not had (record {} fields, copy {})", j.state.len(), st.len()));
                }
                d.extend(state_differences(&j.state, &st));
                if !d.is_empty() && j.passes < 1 {
                    j.passes += 1;
                    tracing::info!("lot rt {}: pass {}: {} differences, again: {}", j.label, j.passes, d.len(), d.join("; "));
                    j.round = 0;
                    j.step = Step::Rounds;
                    return;
                }
                let mut s = String::new();
                let _ = write!(s, "lot rt {}: {} differences", j.label, d.len());
                if !d.is_empty() {
                    let _ = write!(s, ": {}", d.join("; "));
                }
                let _ = write!(s, " ({} items, plate {:?}, {} game-state fields compared; {}; damage not put back: {})", rec.items.len(), text8(&rec.plate), j.state.len(), if j.src == Src::Load { "after the save and load" } else { "store, remove, make again" }, damage_notes(&rec, &now_rec));
                if d.is_empty() {
                    tracing::info!("{s}");
                } else {
                    tracing::warn!("{s}");
                }
                let (cam, at) = camera_for(j.spot);
                shots.push((format!("rt-{}-after", j.label), cam, at, world));
                call(image + MODEL_RELEASE, &[j.key]);
                j.step = Step::Done;
            }
            Step::Done => {}
        }
    }
}

// ---------------------------------------------------------------------------
// Ownership (the lead, 2026-12-13: the lot must take the owner's registered
// cars and give them back owned). Test steps:
// - `ownof:<label>:using|near=<r>[,<model>]`: the car's tie to its inventory
//   item (the vehicle extension FUN_1450da490: +0x1030 inventory id, +0x1038
//   item GUID, written by _SET_ITEM_FOR_ENTITY's FUN_143e96110), the item, its
//   parent, slot and children;
// - `unown:<label>`: the game's remove request (kind "removed") for that item;
//   2.5 s later whether the item, its children and its spot are gone;
// - `rmcar:<label>`: the player out of the car and the car deleted;
// - `owned:<spec item hex>`: every item of that id in the inventory;
// - `reown:<label>:<spec item hex>`: the round trip's copy of <label> tied to
//   the newest item of that id that has no car tied (_SET_ITEM_FOR_ENTITY
//   0x3e90980: inventory, entity 2, GUID*).

const VEHICLE_EXTENSION: Addr = Addr(0x50d_a490);
const SET_ITEM_FOR_ENTITY: Addr = Addr(0x3e9_0980);
const INVENTORY_OF_PED: Addr = Addr(0x3e8_a2d0);
const CLEAR_NOW: Addr = Addr(0x44b_d5c0);
const SET_COORDS: Addr = Addr(0x3c1_3760);
const REMOVED: u32 = 0x2580_f5bb;

#[derive(Clone, Debug)]
struct Owned {
    car: [u64; 2],
    inventory: u32,
    guid: [u32; 4],
    item: u32,
    parent: [u32; 4],
    slot: u32,
    data: Option<[u64; 14]>,
    kids: Vec<(u32, u32, i64)>,
}

static OWNED: Mutex<Vec<(String, Owned)>> = Mutex::new(Vec::new());
static OWN_CHECKS: Mutex<Vec<(String, u64)>> = Mutex::new(Vec::new());

/// The inventory id and item GUID a vehicle is tied to (none: 0).
///
/// # Safety
/// On a script thread; `v` a live vehicle.
pub(super) unsafe fn tie_of(image: usize, v: [u64; 2]) -> (u32, [u32; 4]) {
    if [VEHICLE_OF_HANDLE, MOD_COMPONENT, SHADER_COMPONENT, VEHICLE_EXTENSION].iter().any(|&a| image + a == 0) {
        return (0, [0; 4]);
    }
    // SAFETY: the title's lookups, read only.
    unsafe {
        let Some((veh, _, _)) = parts(image, v) else { return (0, [0; 4]) };
        let Some(id) = read(veh + 0x9c, 4).map(|b| u32_at(&b, 0)) else { return (0, [0; 4]) };
        let ext: extern "win64" fn(u32) -> usize = std::mem::transmute(image + VEHICLE_EXTENSION);
        let e = ext(id);
        if e == 0 {
            return (0, [0; 4]);
        }
        let Some(b) = read(e + 0x1030, 0x18) else { return (0, [0; 4]) };
        // FUN_1410ff7b0 turns the script GUID words w0..w3 into the qwords
        // w1|w0<<32 and w3|w2<<32 before FUN_145de4a50 stores them here: the
        // extension holds w1 w0 w3 w2 (run 913: 3f1babaf 40d8afd4 last).
        (u32_at(&b, 0), [u32_at(&b, 12), u32_at(&b, 8), u32_at(&b, 20), u32_at(&b, 16)])
    }
}

fn g(guid: [u32; 4]) -> String {
    format!("{:08x}:{:08x}", guid[2], guid[3])
}

/// The ownership steps (see above).
///
/// # Safety
/// As `call`, on the maker thread.
pub(super) unsafe fn own_step(image: usize, me: [u64; 2], now: u64, parts_: &[&str]) {
    // SAFETY: by contract, throughout.
    unsafe {
        let inventory = call(image + INVENTORY_OF_PED, &[me[0], me[1]])[0] as u32;
        match parts_ {
            ["ownof", label, src] => {
                let car = if *src == "using" {
                    let v = call(image + VEHICLE_USING, &[me[0], me[1], 0]);
                    [v[0], v[1]]
                } else {
                    let (r, model) = src.trim_start_matches("near=").split_once(',').map_or((15.0f32, 0u64), |(a, b)| (a.parse().unwrap_or(15.0), b.strip_prefix("0x").and_then(|h| u64::from_str_radix(h, 16).ok()).unwrap_or_else(|| super::mm3(b))));
                    let at = unplace(&call(image + GET_COORDS, &[me[0], me[1], 1]));
                    let mut list = super::super::vehicles_near(image, at, r);
                    list.retain(|(m, _, _)| model == 0 || *m == model);
                    list.sort_by(|a, b| super::super::dist(a.1, at).total_cmp(&super::super::dist(b.1, at)));
                    list.first().map_or([0; 2], |&(_, _, e)| super::super::entity_handle(image, e))
                };
                let (inv, guid) = tie_of(image, car);
                let item = crate::shop::get_item(image, inventory, guid);
                tracing::info!("lot own {label}: the tie's GUID as read {:08x?}; the item found {}", guid, item.is_some());
                let kids = crate::shop::children(image, inventory, guid);
                let data = crate::shop::data_of(image, inventory, guid);
                // What each child holds (the trunk's contents).
                let held: Vec<String> = kids.iter().map(|k| {
                    let under = crate::shop::children(image, inventory, k.guid);
                    format!("{:08x}@{:08x} x{} [{} under{}]", k.id, k.slot, k.count, under.len(), under.iter().take(6).map(|u| format!(" {:08x}x{}", u.id, u.count)).collect::<String>())
                }).collect();
                tracing::info!("lot own {label}: car {car:x?} tied to inventory {inv:#x} item {} (the player's inventory {inventory:#x}); item {:?}; data {:x?}; {} children: {}", g(guid), item.as_ref().map(|i| (format!("{:08x}", i.id), g(i.parent), format!("{:08x}", i.slot))), data, kids.len(), held.join(" "));
                if let Some(i) = item {
                    OWNED.lock().unwrap_or_else(|e| e.into_inner()).push(((*label).to_owned(), Owned { car, inventory: inv, guid, item: i.id, parent: i.parent, slot: i.slot, data, kids: kids.iter().map(|k| (k.id, k.slot, k.count)).collect() }));
                }
            }
            ["unown", label] => {
                let Some(o) = OWNED.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|x| x.0 == *label).map(|x| x.1.clone()) else {
                    tracing::warn!("lot own {label}: not read (ownof first)");
                    return;
                };
                let before = crate::shop::children(image, inventory, o.parent).len();
                let req = call(image + crate::shop::REMOVE_REQUEST, &[u64::from(inventory), crate::shop::remove_struct(o.item, o.guid, 1, REMOVED) as u64])[0] & 0xffff_ffff;
                tracing::info!("lot own {label}: remove request {req:#x} for item {:08x} {} (its parent {} held {before} items)", o.item, g(o.guid), g(o.parent));
                OWN_CHECKS.lock().unwrap_or_else(|e| e.into_inner()).push(((*label).to_owned(), now + 2500));
            }
            ["rmcar", label] => {
                let Some(o) = OWNED.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|x| x.0 == *label).map(|x| x.1.clone()) else { return };
                if call(image + IN_ANY_VEHICLE, &[me[0], me[1], 0, 0, 0])[0] & 0xff != 0 {
                    call(image + CLEAR_NOW, &[me[0], me[1], 0, 0]);
                    let p = unplace(&call(image + GET_COORDS, &[o.car[0], o.car[1], 1]));
                    let q = super::place([p[0] + 4.0, p[1], p[2] + 0.5]);
                    call(image + SET_COORDS, &[me[0], me[1], q[0], q[1], 0, 0, 0, 0, 0]);
                }
                let e = o.car;
                call(image + MISSION_ENTITY, &[e[0], e[1], 1, 1]);
                let mut h = e;
                call(image + DELETE_VEHICLE, &[h.as_mut_ptr() as u64]);
                tracing::info!("lot own {label}: the player out, the car deleted");
            }
            ["owned", key] => {
                let id = u32::from_str_radix(key.trim_start_matches("0x"), 16).unwrap_or(0);
                let mut top = crate::shop::personal_storage();
                while let Some(i) = crate::shop::get_item(image, inventory, top) {
                    if i.parent[2] == 0 && i.parent[3] == 0 || crate::shop::get_item(image, inventory, i.parent).is_none() {
                        break;
                    }
                    top = i.parent;
                }
                let mut found = Vec::new();
                crate::shop::items_with(image, inventory, top, 6, id, &mut found);
                tracing::info!("lot own: {} items {id:08x}: {}", found.len(), found.iter().map(|i| format!("{} under {} slot {:08x}, {} children", g(i.guid), g(i.parent), i.slot, crate::shop::children(image, inventory, i.guid).len())).collect::<Vec<_>>().join("; "));
            }
            ["reown", label, key] => {
                let id = u32::from_str_radix(key.trim_start_matches("0x"), 16).unwrap_or(0);
                let copy = JOBS.lock().unwrap_or_else(|e| e.into_inner()).iter().rev().find(|j| j.label == *label).map(|j| j.copy);
                let Some(copy) = copy.filter(|c| *c != [0; 2]) else {
                    tracing::warn!("lot own {label}: no copy made");
                    return;
                };
                let mut top = crate::shop::personal_storage();
                while let Some(i) = crate::shop::get_item(image, inventory, top) {
                    if i.parent[2] == 0 && i.parent[3] == 0 || crate::shop::get_item(image, inventory, i.parent).is_none() {
                        break;
                    }
                    top = i.parent;
                }
                let mut found = Vec::new();
                crate::shop::items_with(image, inventory, top, 6, id, &mut found);
                // The newest: the last found whose GUID is not the tie of any car near.
                let Some(item) = found.last().copied() else {
                    tracing::warn!("lot own {label}: no item {id:08x}");
                    return;
                };
                let gbuf = [item.guid[0], item.guid[1], item.guid[2], item.guid[3], 0, 0, 0, 0];
                call(image + SET_ITEM_FOR_ENTITY, &[u64::from(inventory), copy[0], copy[1], gbuf.as_ptr() as u64]);
                let (inv, guid) = tie_of(image, copy);
                tracing::info!("lot own {label}: the copy tied to item {} (under {} slot {:08x}): its tie reads inventory {inv:#x} item {}", g(item.guid), g(item.parent), item.slot, g(guid));
            }
            // `cmp:<label>:<r>,<model>`: the nearest car of that model (e.g. one the
            // game delivered) compared with the record file's <label>.
            ["cmp", label, near] => {
                let (r, model) = near.split_once(',').map_or((30.0f32, 0u64), |(a, b)| (a.parse().unwrap_or(30.0), b.strip_prefix("0x").and_then(|h| u64::from_str_radix(h, 16).ok()).unwrap_or_else(|| super::mm3(b))));
                let at = unplace(&call(image + GET_COORDS, &[me[0], me[1], 1]));
                let mut list = super::super::vehicles_near(image, at, r);
                list.retain(|(m, _, _)| model == 0 || *m == model);
                list.sort_by(|a, b| super::super::dist(a.1, at).total_cmp(&super::super::dist(b.1, at)));
                let text = std::fs::read_to_string(file()).unwrap_or_default();
                let rec = text.lines().filter_map(from_line).filter(|(l, _, _)| l == label).last();
                match (list.first(), rec) {
                    (Some(&(m, p, e)), Some((_, r, st))) => {
                        let car = super::super::entity_handle(image, e);
                        let Some(mut now_rec) = record_of(image, car, m) else { return };
                        let st2 = game_state(image, car).map(|x| x.1).unwrap_or_default();
                        now_rec.fuel = fuel_of(&st2);
                        let mut d = differences(&r, &now_rec);
                        d.extend(state_differences(&st, &st2));
                        let (inv, guid) = tie_of(image, car);
                        tracing::info!("lot cmp {label}: the car at ({:.1} {:.1} {:.1}), tied to {inv:#x} {}: {} differences against the record: {}", p[0], p[1], p[2], g(guid), d.len(), d.join("; "));
                    }
                    (car, rec) => tracing::warn!("lot cmp {label}: car {} record {}", car.is_some(), rec.is_some()),
                }
            }
            // `reg:<label>`: the round trip's copy of <label> owned again: the
            // add request for the item read by ownof (free cost key) under its
            // old parent and slot, its old data with the active flag, the tie.
            ["reg", label] => {
                let Some(o) = OWNED.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|x| x.0 == *label).map(|x| x.1.clone()) else {
                    tracing::warn!("lot reg {label}: not read (ownof first)");
                    return;
                };
                let copy = JOBS.lock().unwrap_or_else(|e| e.into_inner()).iter().rev().find(|j| j.label == *label).map(|j| j.copy).unwrap_or([0; 2]);
                let had: Vec<[u32; 4]> = crate::shop::children(image, inventory, o.parent).iter().map(|c| c.guid).collect();
                let req = call(image + crate::shop::ADD_REQUEST, &[u64::from(inventory), crate::shop::add_struct_paid(o.item, 1, o.parent, o.slot, crate::shop::FREE_KEY, &[]) as u64])[0] & 0xffff_ffff;
                tracing::info!("lot reg {label}: add request {req:#x} for item {:08x} under {} slot {:08x} (free cost key); the copy {copy:x?}", o.item, g(o.parent), o.slot);
                REGS.lock().unwrap_or_else(|e| e.into_inner()).push(Reg { label: (*label).to_owned(), o, copy, had, request: req, step: 0, since: now, inventory, new: [0; 4] });
            }
            _ => tracing::warn!("lot own: step {parts_:?} not understood"),
        }
    }
}

struct Reg {
    label: String,
    o: Owned,
    copy: [u64; 2],
    had: Vec<[u32; 4]>,
    request: u64,
    /// 0 add sent, 1 data sent, 2 done.
    step: u8,
    since: u64,
    inventory: u32,
    new: [u32; 4],
}

static REGS: Mutex<Vec<Reg>> = Mutex::new(Vec::new());

/// The registration's next step once its request has ended.
///
/// # Safety
/// As `call`.
unsafe fn reg_tick(image: usize, now: u64) {
    let mut regs = REGS.lock().unwrap_or_else(|e| e.into_inner());
    for r in regs.iter_mut().filter(|r| r.step < 2) {
        // SAFETY: by contract.
        unsafe {
            let end = crate::shopmoney::request_end(image, r.inventory, r.request);
            let done = match end {
                Some((5, _)) => true,
                Some((6, code)) => {
                    tracing::warn!("lot reg {}: request {:#x} refused, code {code:#x}", r.label, r.request);
                    r.step = 2;
                    continue;
                }
                Some(_) => false,
                None => now > r.since + 1500,
            };
            if !done {
                if now > r.since + 15_000 {
                    tracing::warn!("lot reg {}: request {:#x} still not ended after 15 s", r.label, r.request);
                    r.step = 2;
                }
                continue;
            }
            if r.step == 0 {
                let Some(new) = crate::shop::children(image, r.inventory, r.o.parent).into_iter().find(|c| c.id == r.o.item && !r.had.contains(&c.guid)) else {
                    tracing::warn!("lot reg {}: no new item {:08x} under {}", r.label, r.o.item, g(r.o.parent));
                    r.step = 2;
                    continue;
                };
                r.new = new.guid;
                // (Leaked: the request may read it after this call.)
                let data: &mut [u64; 14] = Box::leak(Box::new([0u64; 14]));
                if let Some(d) = r.o.data {
                    data.copy_from_slice(&d);
                }
                let req = call(image + crate::shop::EQUIP_REQUEST, &[u64::from(r.inventory), crate::shop::equip_struct(new.guid, true, if r.o.data.is_some() { data.as_ptr() as u64 } else { 0 }) as u64])[0] & 0xffff_ffff;
                tracing::info!("lot reg {}: new item {} slot {:08x}; data request {req:#x} (old data {})", r.label, g(new.guid), new.slot, r.o.data.is_some());
                r.request = req;
                r.since = now;
                r.step = 1;
            } else {
                let gbuf = [r.new[0], r.new[1], r.new[2], r.new[3], 0, 0, 0, 0];
                let alive = r.copy != [0; 2] && call(image + DOES_EXIST, &[r.copy[0], r.copy[1]])[0] & 0xff != 0;
                if alive {
                    call(image + SET_ITEM_FOR_ENTITY, &[u64::from(r.inventory), r.copy[0], r.copy[1], gbuf.as_ptr() as u64]);
                }
                let (inv, tie) = if alive { tie_of(image, r.copy) } else { (0, [0; 4]) };
                let data = crate::shop::data_of(image, r.inventory, r.new);
                let kids = crate::shop::children(image, r.inventory, r.new);
                tracing::info!("lot reg {}: done: item {} data {:x?}; {} children {}; the copy exists {alive}, tied to {inv:#x} {} ({})", r.label, g(r.new), data, kids.len(), kids.iter().map(|k| format!("{:08x}@{:08x}", k.id, k.slot)).collect::<Vec<_>>().join(" "), g(tie), if tie == r.new { "the new item" } else { "NOT the new item" });
                r.step = 2;
            }
        }
    }
}

/// The checks 2.5 s after a remove request.
///
/// # Safety
/// As `call`.
pub(super) unsafe fn own_tick(image: usize, me: [u64; 2], now: u64) {
    // SAFETY: by contract.
    unsafe { reg_tick(image, now) };
    let due: Vec<String> = {
        let mut c = OWN_CHECKS.lock().unwrap_or_else(|e| e.into_inner());
        let d = c.iter().filter(|x| now >= x.1).map(|x| x.0.clone()).collect::<Vec<_>>();
        c.retain(|x| now < x.1);
        d
    };
    for label in due {
        let Some(o) = OWNED.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|x| x.0 == label).map(|x| x.1.clone()) else { continue };
        // SAFETY: by contract.
        unsafe {
            let inventory = call(image + INVENTORY_OF_PED, &[me[0], me[1]])[0] as u32;
            let still = crate::shop::get_item(image, inventory, o.guid);
            let kids = crate::shop::children(image, inventory, o.guid).len();
            let parent = crate::shop::children(image, inventory, o.parent).len();
            let orphans: usize = o.kids.len();
            let alive = call(image + DOES_EXIST, &[o.car[0], o.car[1]])[0] & 0xff != 0;
            let (inv, guid) = if alive { tie_of(image, o.car) } else { (0, [0; 4]) };
            tracing::info!("lot own {label}: 2.5 s after the remove: item {} {}; {kids} of its {orphans} children left; its parent now holds {parent} items; the car exists {alive}, its tie reads {inv:#x} {}", g(o.guid), if still.is_some() { "STILL THERE" } else { "gone" }, g(guid));
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_record_line_reads_back_the_same() {
        let r = super::Record { model: 0x1234_5678_9abc_def0, items: vec![1, 0xdead_beef], paints: [1, -1, 3, 4], plate: *b"LOT 1 AB", mirror: *b"LOT 1 AB", mflag: 1, kit: 7, v350: 8, vf8: 9, c16_80: 10, dirt: 0.55, mud: 0.35, idirt: 0.25, tint: 1, ptype: 2, extras: 5, roof: -1, fuel: 0.75, lights: 3, body: 400.0, tyres: 1 };
        let st = vec![(0x18, "00000007".to_owned()), (0x28, "aa".to_owned())];
        let line = super::to_line("a1", &r, &st);
        let (l, back, s) = super::from_line(&line).unwrap();
        assert_eq!(l, "a1");
        assert_eq!(back, r);
        assert_eq!(s, st);
        assert!(super::differences(&r, &back).is_empty());
    }

    #[test]
    fn differences_name_items_and_fields() {
        let a = super::Record { items: vec![1, 2, 3], dirt: 0.5, ..Default::default() };
        let b = super::Record { items: vec![1, 2, 4], dirt: 0.2, ..Default::default() };
        let d = super::differences(&a, &b);
        assert_eq!(d.len(), 2, "{d:?}");
        assert!(d[0].contains("00000003") && d[0].contains("00000004"));
        let c = super::Record { items: vec![2, 1, 3], dirt: 0.5, ..Default::default() };
        assert!(super::differences(&a, &c).is_empty(), "the order is the title's own");
    }
}
