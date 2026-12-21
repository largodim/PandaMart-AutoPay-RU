//! Stream one owned item onto the live story ped. The inventory's "worn"
//! byte is independent of the visible outfit (Belville 163905). Only change a copy of
//! the outfit, and never discard any story equipment or unknown items.
//!
//! ABI references: VISE, scarlett_runtime.cpp (MIT, Copyright (c) 2026
//! letilav0), and Kerosene (MIT, Copyright (c) 2026 ACDevkit and the
//! Kerosene contributors). The callbacks below belong entirely to the game.

use super::{Addr, JASON_BODY, LUCIA_BODY, call};
use crate::shophud::read;

const COLLECTIONS: Addr = Addr(0x78a_34d0);
const REMOVE: Addr = Addr(0x3e8_f0b0);
const STORY: Addr = Addr(0x4bc_dfe0);
const POOL: Addr = Addr(0xabb_6918);
const COMPONENT: Addr = Addr(0x3e8_bf70);
const CATEGORY: Addr = Addr(0x3e8_c160);
const PRESET: Addr = Addr(0x3e8_55a0);

// Restrict all ten functions, including the callbacks, to the exact
// 1794606036 image (resolver) and recheck the loaded bytes before use.
#[rustfmt::skip]
const HELPERS: [(Addr, &[u8]);10] = [
    (Addr(0x526e340), b"\x56\x48\x83\xec\x20\xe8"), // PedResolve
    (Addr(0x1ad8d40), b"\x56\x57\x53\x48\x83\xec\x20\x48\x89\xce"), // LookNewInv
    (Addr(0x1ad8a60), b"\x41\xb0\x02\xe9\xa8\x03\x00\x00"), // LookAttachPed
    (Addr(0x2772770), b"\x55\x41\x57\x41\x56\x41\x55\x41\x54\x56\x57\x53\x48\x81\xec\xa8"), // LookFillItem
    (Addr(0x27993d0), b"\x41\x56\x56\x57\x53\x48\x81\xec\x98\x00\x00\x00\x89\xce"), // OutfitCollectionRequest
    (Addr(0x384fd20), b"\x56\x57\x48\x83\xec\x78\x44\x8b\x01\x49\x81\xf8\xff\xff\x01\x00"), // LookOnBuilt
    (Addr(0x2fa9450), b"\x48\x85\xc9\x74\x0e\x8b\x02\x89\x01"), // LookCopy20
    (Addr(0x2799220), b"\x8b\x09\xe9\x99\x92\xfd\xff"), // LookOnFailedFree
    (Addr(0x13b41f0), b"\x48\x85\xc9\x74\x04\x8b\x02\x89\x01\xc3"), // LookCopy4
    (Addr(0x4380), b"\xc3"), // LookDestroyNop
];

fn word<const N: usize>(bytes: &[u8], offset: usize) -> Option<[u8; N]> {
    bytes.get(offset..offset + N)?.try_into().ok()
}

fn pointer(addr: usize) -> Option<usize> {
    let p = usize::from_le_bytes(word(&read(addr, 8)?, 0)?);
    (0x1_0000..(1usize << 47)).contains(&p).then_some(p)
}

// The game callback needs a pool handle (including its generation), not
// the script's two-cell handle. Only an aligned live ped slot qualifies.
const MASK: u32 = 0x1_ffff;
fn slot(base: usize, stride: usize, cap: usize, ped: usize) -> Option<u32> {
    let delta = ped.checked_sub(base)?;
    if !(0x40..=0x4000).contains(&stride)
        || !(1..=16_384).contains(&cap)
        || !delta.is_multiple_of(stride)
        || delta / stride >= cap
    {
        return None;
    }
    Some((delta / stride) as u32)
}

fn protagonist(model: u64, body: u32) -> bool {
    // The 0 m ped in TrimBends was the second story archetype.
    matches!(
        (model, body),
        (0xfbf1_dae4_1545_b75d | 0xb743_1d4f_0c0a_634f, JASON_BODY)
            | (0x6b13_b6b4_3f95_9856 | 0xa6b9_10d6_4a40_0959, LUCIA_BODY)
    )
}

pub(super) struct Actor {
    image: usize,
    body: u32,
    funcs: [usize; 10],
    ped: usize,
    handle: u32,
}

/// # Safety
/// Called only on the title script thread after checking the player, save,
/// owning inventory and the unique body item again.
pub(super) unsafe fn prepare(image: usize, player: [u64; 2], body: u32) -> Option<Actor> {
    if !crate::modaddr::resolving()
        || player == [0; 2]
        || [
            POOL,
            COMPONENT,
            CATEGORY,
            PRESET,
            COLLECTIONS,
            REMOVE,
            STORY,
        ]
        .iter()
        .any(|&addr| image + addr == 0)
    {
        return None;
    }
    let funcs = HELPERS.map(|(key, _)| image + key);
    for (ptr, (key, sig)) in funcs.into_iter().zip(HELPERS) {
        if ptr == 0 || read(ptr, sig.len()).as_deref() != Some(sig) {
            tracing::warn!("home wardrobe: visual helper {key:#x} unavailable");
            return None;
        }
    }
    #[repr(align(16))]
    struct Player([u64; 2]);
    // SAFETY: validated signature, aligned copy of this tick's live handle.
    let resolve: unsafe extern "win64" fn(*const [u64; 2]) -> usize =
        unsafe { std::mem::transmute(funcs[0]) };
    let ped = unsafe { resolve(&Player(player).0) };
    let pool = read(pointer(image + POOL)?, 0x38)?;
    let base = usize::from_le_bytes(word(&pool, 0)?);
    let stride = u32::from_le_bytes(word(&pool, 8)?) as usize;
    let capacity = u32::from_le_bytes(word(&pool, 12)?) as usize;
    let flags = usize::from_le_bytes(word(&pool, 0x28)?);
    if !(0x1_0000..(1usize << 47)).contains(&base)
        || !(0x1_0000..(1usize << 47)).contains(&flags)
        || u32::from_le_bytes(word(&pool, 0x30)?) != MASK
    {
        return None;
    }
    let index = slot(base, stride, capacity, ped)?;
    let state = u32::from_le_bytes(word(&read(flags + 4 * index as usize, 4)?, 0)?);
    if state & MASK != MASK || read(ped + 0x30, 1)? != [3] {
        return None;
    }
    let mi = pointer(ped + 0x20)?;
    let model = u64::from_le_bytes(word(&read(mi + 0x60, 8)?, 0)?);
    let kind = u32::from_le_bytes(word(&read(mi + 0x264, 4)?, 0)?);
    tracing::info!("home wardrobe: visual actor {model:016x} type {kind:08x} body {body:08x}");
    if !protagonist(model, body) {
        return None;
    }
    let story = unsafe {
        call(
            image + STORY,
            &[if body == JASON_BODY {
                0x072b3ff4
            } else {
                0xd058819f
            }],
        )[0] as u32
    };
    tracing::info!("home wardrobe: story outfit {story:08x}");
    Some(Actor {
        image,
        body,
        funcs,
        ped,
        handle: (state & !MASK) | index,
    })
}

// Context copies are made by the title before the request returns. There
// are no DLL callbacks and no pointers retained by our menu between ticks.
#[repr(C)]
struct Callback {
    context: *const u32,
    invoke: usize,
    copy: usize,
    destroy: usize,
}
const _: () = assert!(size_of::<Callback>() == 32);

// The existing shirt can be part of a story character's look even
// without a worn inventory GUID. Inspect the temporary outfit, which is
// game owned, and let the game remove only another known ordinary top.
// Layout per VISE read_collection_pairs. No pool pointer escapes this tick.
fn pieces(image: usize, look: u32) -> Option<Vec<u32>> {
    let pool = image + COLLECTIONS;
    let cap = u32::from_le_bytes(word(&read(pool + 4, 4)?, 0)?);
    let index = look & 0xffff;
    if cap > 4096 || index >= cap {
        return None;
    }
    let entry = read(pool + 8 + index as usize * 0x80, 0x80)?;
    if u16::from_le_bytes(word(&entry, 0x78)?) != (look >> 16) as u16 || entry[0x7b] != 1 {
        return None;
    }
    let count = u32::from_le_bytes(word(&entry, 0x4c)?) as usize;
    let ptr = usize::from_le_bytes(word(&entry, 0x50)?);
    if count == 0 {
        return Some(Vec::new());
    }
    if count > 64 || !(0x1_0000..(1usize << 47)).contains(&ptr) {
        return None;
    }
    read(ptr, count * 8)?
        .chunks_exact(8)
        .map(|pair| Some(u32::from_le_bytes(word(pair, 0)?)))
        .collect()
}

fn other_tops(body: u32, item: u32, ids: &[u32]) -> Vec<u32> {
    if super::clothing_kind(body, item) != Some("top") {
        return Vec::new();
    }
    ids.iter()
        .copied()
        .filter(|&id| id != item && super::clothing_kind(body, id) == Some("top"))
        .collect()
}

impl Actor {
    /// # Safety
    /// Only in the same script tick as prepare, after the inventory has
    /// confirmed this exact owned GUID. No raw pointer survives this call.
    pub(super) unsafe fn queue(self, item: u32, refresh: bool) -> bool {
        let [
            _,
            new,
            attach,
            fill,
            submit,
            done,
            copy_done,
            abort,
            copy_abort,
            drop_ctx,
        ] = self.funcs;
        type Submit = unsafe extern "win64" fn(u32, u8, *const Callback, *const Callback) -> u8;
        type Fill = unsafe extern "win64" fn(u32, usize, *const u32, u64, u64, u32) -> u64;
        // SAFETY: prepare validated all function entries on this game
        // build. The temporary look starts from the player's current
        // outfit. The title owns the look only once submit succeeds.
        unsafe {
            let allocate: unsafe extern "win64" fn(*mut u32, *mut u8, u8) -> u64 =
                std::mem::transmute(new);
            let copy: unsafe extern "win64" fn(usize, u32) -> u8 = std::mem::transmute(attach);
            let insert: Fill = std::mem::transmute(fill);
            let request: Submit = std::mem::transmute(submit);
            let free: unsafe extern "win64" fn(*const u32) = std::mem::transmute(abort);
            let mut look = u32::MAX;
            let mut created = 0u8;
            allocate(&mut look, &mut created, 2);
            if look as u16 == u16::MAX {
                return false;
            }
            if copy(self.ped, look) == 0 {
                free(&look);
                return false;
            }
            let before = pieces(self.image, look);
            tracing::info!("home wardrobe: copied {before:08x?}");
            let pair = [item, 0u32];
            let rc = insert(look, self.ped, pair.as_ptr(), 0, 0, 0);
            tracing::info!("home wardrobe: visual {item:08x} look {look:08x} fill {rc:#x}");
            let filled = pieces(self.image, look);
            tracing::info!("home wardrobe: filled {filled:08x?}");
            if rc as u32 == 0 {
                free(&look);
                return false;
            }
            if refresh {
                // A previous, confirmed request already streamed the item.
                // Never edit the live actor or inventory to reveal it.
                let Some(ids) = filled.filter(|ids| ids.contains(&item)) else {
                    free(&look);
                    return false;
                };
                for old in other_tops(self.body, item, &ids) {
                    let removed =
                        call(self.image + REMOVE, &[u64::from(look), u64::from(old)])[0] & 255 != 0;
                    tracing::info!(
                        "home wardrobe: copy replaced {old:08x} with {item:08x} removed {removed}"
                    );
                }
                let updated = pieces(self.image, look);
                tracing::info!("home wardrobe: updated {updated:08x?}");
                if !updated.is_some_and(|ids| {
                    ids.contains(&item) && other_tops(self.body, item, &ids).is_empty()
                }) {
                    free(&look);
                    return false;
                }
            }
            let data = [self.handle, look, 0, 0, 0];
            let success = Callback {
                context: data.as_ptr(),
                invoke: done,
                copy: copy_done,
                destroy: drop_ctx,
            };
            let failure = Callback {
                context: &look,
                invoke: abort,
                copy: copy_abort,
                destroy: drop_ctx,
            };
            if request(look, 1, &success, &failure) == 0 {
                free(&look);
                return false;
            }
            true
        }
    }
}

/// # Safety
/// Read-only live checks on the same script thread and validated player.
/// These component/category keys differ from the inventory slot. Log the
/// category change separately, since it alone cannot prove the exact piece.
pub(super) unsafe fn check(image: usize, ped: [u64; 2], item: u32, elapsed: u64) -> bool {
    // SAFETY: verified PED handlers. No outfit or story state is written.
    unsafe {
        let exact = call(image + COMPONENT, &[ped[0], ped[1], u64::from(item)])[0] & 255 != 0;
        let [tee, tank, shirt, sweat, hoodie] = [
            0xb717_4333u32,
            0x3f50_f104,
            0x1b3e_549c,
            0x690f_fee0,
            0x70d4_be6a,
        ]
        .map(|tag| call(image + CATEGORY, &[ped[0], ped[1], u64::from(tag)])[0] & 255 != 0);
        let preset = call(image + PRESET, &ped)[0] as u32;
        tracing::info!(
            "home wardrobe: visual {item:08x} after {elapsed} ms component {exact} tee {tee} tank {tank} shirt {shirt} sweat {sweat} hoodie {hoodie} preset {preset:08x}"
        );
        exact
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn top_swap_preserves_other_items_and_unknown_kits() {
        let chosen = 0x6042df35;
        let old = 0xeb51a0a5;
        let pieces = [0, old, chosen, 0x45e381a0, JASON_BODY, 0x4a19048d];
        assert_eq!(other_tops(JASON_BODY, chosen, &pieces), [old]);
        assert!(other_tops(LUCIA_BODY, chosen, &pieces).is_empty());
        assert!(other_tops(JASON_BODY, JASON_BODY, &pieces).is_empty());
        assert!(other_tops(JASON_BODY, old, &[old, 0]).is_empty());
    }

    #[test]
    fn only_complete_ped_slots_inside_the_live_pool() {
        assert_eq!(slot(0x10000, 256, 600, 0x10100), Some(1));
        assert_eq!(slot(0x10000, 0, 600, 0x10100), None);
        assert_eq!(slot(0x10000, 256, 600, 0x10101), None);
        assert_eq!(slot(0x10000, 256, 600, 0xffff), None);
        assert_eq!(slot(0x10000, 256, 600, 0x10000 + 600 * 256), None);
    }

    #[test]
    fn story_character_must_match_wardrobe_marker() {
        for (model, body) in [
            (0xfbf1_dae4_1545_b75d, JASON_BODY),
            (0x6b13_b6b4_3f95_9856, LUCIA_BODY),
        ] {
            assert!(protagonist(model, body));
            assert!(!protagonist(model, body ^ JASON_BODY ^ LUCIA_BODY));
            assert!(!protagonist(0, body));
        }
    }
}
