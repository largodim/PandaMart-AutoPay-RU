//! Equal totals can represent different characters. Ask the same read-only
//! placement walker as the HUD which account and cash slot each path visits.
//! No account is selected by character name, enumeration order or amount alone.
use super::{CASH, Item, Place, WALLET, bank_pair_matches, read, u32_at};

type Guid = [u32; 4];
type Visitor = unsafe extern "win64" fn(*mut VisitorBlock, usize, u32) -> u32;
type Walk = unsafe extern "win64" fn(usize, usize, *mut VisitorBlock);
const MAX_PATHS: usize = 32;

// The synchronous visitor receives the 16-byte aligned start of the block.
// Only the call target at +0x50 is used by the game's forwarding visitor.
// Keep the local output separate from the game's fixed-size callback area.
#[repr(C, align(16))]
struct VisitorBlock {
    output: *mut Visits,
    reserved: [usize; 9],
    visit: Visitor,
    unused: [usize; 2],
}
const _: () = assert!(std::mem::offset_of!(VisitorBlock, visit) == 0x50);

#[derive(Default)]
struct Visits {
    entries: [(usize, u32); MAX_PATHS],
    count: usize,
    invalid: bool,
}

// Never call back into the game, allocate, or let a panic cross the ABI.
unsafe extern "win64" fn visit(block: *mut VisitorBlock, account: usize, slot: u32) -> u32 {
    // SAFETY: the walker borrows our aligned block for this call only.
    let output = unsafe { &mut *(*block).output };
    if account == 0 || slot == 0 || output.count >= MAX_PATHS {
        output.invalid = true;
        return 0;
    }
    output.entries[output.count] = (account, slot);
    output.count += 1;
    1
}

// Only enable the extra read on the verified HUD implementation. Check the
// actual call instruction, the walker and the forwarding ABI independently.
// The normal counter and the existing inventory APIs work without this path.
fn supported(image: usize) -> bool {
    let Some(pe) = read(image + 0x3c, 4) else {
        return false;
    };
    let stamp = read(image + u32_at(&pe, 0) as usize + 8, 4);
    if stamp.as_deref() != Some(&0x6af7_83d4u32.to_le_bytes()[..])
        || image + super::BUCKET_COUNT != image + 0xb1_ef00
        || image + crate::modaddr::Addr(0xabb_75a0) != image + 0xabb_75a0
    {
        return false;
    }
    let checks: &[(usize, &[u8])] = &[
        (
            0xb1_ef2d,
            &[0x89, 0xf9, 0xe8, 0x0c, 0x9e, 0x81, 0x02, 0x48, 0x85, 0xc0],
        ),
        (
            0xb1_ef7b,
            &[
                0x48, 0x89, 0xf1, 0x48, 0x89, 0xc2, 0x49, 0x89, 0xd8, 0xe8, 0xd7, 0x83, 0x39, 0x02,
            ],
        ),
        (
            WALK,
            &[
                0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x81, 0xec, 0xf8, 0, 0, 0, 0x8b, 0x05, 0x3e,
                0xfd, 0xa3, 0x06,
            ],
        ),
        (0x2eb_73b0, &[0x48, 0x8d, 0x05, 0x89, 0x02, 0, 0]),
        (
            0x2eb_765d,
            &[
                0x48, 0x8b, 0x4f, 0x08, 0x48, 0x89, 0xc2, 0x41, 0x89, 0xf0, 0x4c, 0x8b, 0x49, 0x50,
                0x48, 0x83, 0xc1, 0x0f, 0x48, 0x83, 0xe1, 0xf0, 0x48, 0x83, 0xc4, 0x28, 0x5f, 0x5e,
                0x49, 0xff, 0xe1,
            ],
        ),
    ];
    checks
        .iter()
        .all(|&(offset, prefix)| read(image + offset, prefix.len()).as_deref() == Some(prefix))
}
const WALK: usize = 0x2eb_7360;

// Item objects hold two little-endian u64s. GET_ITEM exports each high
// word first (FUN_141079700). A raw [u32; 4] copy reverses each pair.
fn account_guid(object: usize) -> Option<Guid> {
    let b = read(object.checked_add(0x20)?, 16)?;
    let g = [u32_at(&b, 4), u32_at(&b, 0), u32_at(&b, 12), u32_at(&b, 8)];
    (g[0] == 0x8000_0000 && g[2..] != [0, 0]).then_some(g)
}

/// # Safety
/// The caller holds the command lock, has just counted this bucket
/// for this entity, and has checked the title build and the visitor ABI.
unsafe fn places(walk: Walk, entity: usize, definition: usize) -> Option<Vec<Place>> {
    let def = read(definition, 0x12)?;
    let count = usize::from(super::u16_at(&def, 0x10));
    if !(1..=MAX_PATHS).contains(&count) {
        return None;
    }
    read(super::u64_at(&def, 8) as usize, count * 4)?;
    let mut output = Visits::default();
    let mut visitor = VisitorBlock {
        output: &mut output,
        reserved: [0; 9],
        visit,
        unused: [0; 2],
    };
    // SAFETY: same entity and placement descriptor as BUCKET_COUNT. The
    // walker is synchronous and only accesses the visitor during this call.
    unsafe { walk(entity, definition, &mut visitor) };
    if output.invalid || output.count == 0 || output.count > count {
        return None;
    }
    output.entries[..output.count]
        .iter()
        .map(|&(ptr, slot)| Some((account_guid(ptr)?, slot)))
        .collect()
}

fn selection(
    buckets: [i64; 2],
    places: &[Vec<Place>; 2],
    all: &[Item],
    cache: &[(Guid, Option<Item>)],
) -> Option<Vec<Item>> {
    let mut selected = Vec::<Item>::new();
    let mut accounts = Vec::new();
    let mut masks = [0u32; 2];
    for (i, paths) in places.iter().enumerate() {
        let mut sum = 0i64;
        for &(parent, slot) in paths {
            let mut items = all.iter().filter(|c| c.parent == parent);
            // Empty slots don't contribute to the balance. Only simple
            // accounts can use this fallback, never a crowded or split slot.
            let Some(&c) = items.next() else { continue };
            if items.next().is_some()
                || c.id != CASH
                || c.count <= 0
                || (slot != super::TOP_SLOT && slot != c.slot)
                || c.guid[0] != 0x8000_0000
                || parent[0] != 0x8000_0000
                || all.iter().filter(|x| x.guid == c.guid).count() != 1
                || selected.iter().any(|x| x.parent == parent)
                || selected.len() >= 24
            {
                return None;
            }
            let account = cache.iter().find(|(g, _)| *g == parent)?.1?;
            if account.guid != parent || matches!(account.id, 0 | WALLET | CASH) {
                return None;
            }
            masks[i] |= 1 << selected.len();
            accounts.push(Some(account));
            selected.push(c);
            sum = sum.checked_add(c.count)?;
        }
        if sum != buckets[i] {
            return None;
        }
    }
    (!selected.is_empty() && bank_pair_matches(masks[0], masks[1], &accounts)?).then_some(selected)
}

// No raw data address can become a function pointer. Require a real direct
// call from the checked HUD counter to the matching entry point.
fn walker_address(image: usize) -> Option<usize> {
    if !supported(image) {
        return None;
    }
    let call = (image + super::BUCKET_COUNT).checked_add(0x84)?;
    let b = read(call, 5)?;
    if b[0] != 0xe8 {
        return None;
    }
    let target = call
        .checked_add(5)?
        .checked_add_signed(u32_at(&b, 1) as i32 as isize)?;
    (target == image.checked_add(WALK)?).then_some(target)
}

// One reason per failure stage per session. Do not log raw inventory data.
fn unavailable(stage: &'static str) -> Option<(Vec<Guid>, String)> {
    static LAST: std::sync::Mutex<&str> = std::sync::Mutex::new("");
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if *last != stage {
        tracing::warn!("money: HUD bank check stopped at {stage}");
        *last = stage;
    }
    None
}

/// # Safety
/// Called from purse on the inventory thread. An unavailable or inconsistent
/// observation cannot turn an ambiguous sum into a payment.
pub(super) unsafe fn resolve(
    image: usize,
    inventory: u32,
    buckets: [i64; 2],
    all: &[Item],
    cache: &[(Guid, Option<Item>)],
) -> Option<(Vec<Guid>, String)> {
    if buckets.iter().any(|&v| v < 0) || buckets == [0, 0] {
        return None;
    }
    let Some(address) = walker_address(image).filter(|_| super::checked(image)) else {
        return unavailable("build verification");
    };
    let save = crate::modsave::generation();
    // SAFETY: the extra call is enabled only for the checked HUD branch.
    let observed = unsafe {
        super::with_bank(image, |entity, current| {
            if current != buckets {
                return None;
            }
            let walk: Walk = std::mem::transmute(address);
            let mut paths = [Vec::new(), Vec::new()];
            for (i, &key) in super::BUCKETS.iter().enumerate() {
                if current[i] > 0 {
                    let def = crate::shopprobe::table_find(image, 0xb0, 0xb8, key)?;
                    paths[i] = places(walk, entity, def)?;
                }
            }
            Some(paths)
        })
    };
    let Some(Some(observed)) = observed else {
        return unavailable("bank path read");
    };
    let Some(picked) = selection(buckets, &observed, all, cache) else {
        return unavailable("cash slots or bucket totals");
    };
    // Release the command lock before any inventory native. Prove that
    // each named account still holds exactly the observed cash item.
    for &c in &picked {
        // SAFETY: the same inventory and script thread as purse.
        unsafe {
            if super::find(image, inventory, c.parent, CASH, c.slot) != Some(c.guid)
                || !crate::shop::get_item(image, inventory, c.guid)
                    .is_some_and(|v| super::same_cash(c, v))
            {
                return unavailable("inventory confirmation");
            }
        }
    }
    if unsafe { super::shown_bank(image) } != Some(buckets) || crate::modsave::generation() != save
    {
        return unavailable("balance or save changed");
    }
    let ids = picked.iter().map(|c| c.parent).collect();
    Some((
        ids,
        format!(
            "by the bank figure: verified {} accounts from HUD paths",
            picked.len()
        ),
    ))
}

/// Read the active card's placement descriptors even at zero balance.
/// The pending-transfer bucket is deliberately never visited here.
///
/// # Safety
/// Same thread and inventory guard as resolve. Release the command lock
/// before the caller inspects or sends a native request to any slot.
pub(super) unsafe fn card_paths(image: usize, balances: [i64; 2]) -> Option<Vec<Place>> {
    let address = walker_address(image).filter(|_| super::checked(image))?;
    unsafe {
        super::with_bank(image, |entity, current| {
            if current != balances || current.iter().any(|&v| v < 0) { return None; }
            let walk: Walk = std::mem::transmute(address);
            let def = crate::shopprobe::table_find(image, 0xb0, 0xb8, super::BUCKETS[0])?;
            places(walk, entity, def)
        })?
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    fn guid(n: u32) -> Guid {
        [0x8000_0000, 0, 5, n]
    }

    fn fixture() -> (Vec<Item>, Vec<(Guid, Option<Item>)>) {
        let mut all = vec![];
        let mut cache = vec![];
        for (n, amount, holder, id) in [
            (1, 15_000, 21, 0x2645_7c8e),
            (2, 85_000, 21, super::super::PRIMARY),
            (3, 5_000, 22, 103),
            (4, 95_000, 22, 104),
            (5, 603, 23, WALLET),
        ] {
            let account = Item {
                guid: guid(n),
                id,
                parent: guid(holder),
                slot: 9,
                count: 1,
            };
            cache.push((account.guid, Some(account)));
            all.push(Item {
                guid: guid(n + 10),
                id: CASH,
                parent: account.guid,
                slot: n + 40,
                count: amount,
            });
        }
        (all, cache)
    }

    fn paths(a: u32, b: u32) -> [Vec<Place>; 2] {
        [vec![(guid(a), a + 40), (guid(b), b + 40)], vec![]]
    }

    #[test]
    fn equal_totals_with_detached_holders_follow_hud_in_both_orders() {
        let (mut all, mut cache) = fixture();
        for _ in 0..2 {
            let ids: Vec<_> = cache.iter().map(|(g, v)| (*g, v.unwrap().id)).collect();
            assert!(
                super::super::bank_accounts([100_000, 0], &all, &ids, &cache, false, None)
                    .is_none()
            );
            for (a, b) in [(1, 2), (4, 3)] {
                let mut p = paths(a, b);
                p[0].push((guid(99), 100)); // unoccupied bank slot
                let picked = selection([100_000, 0], &p, &all, &cache).unwrap();
                assert_eq!(
                    picked.iter().map(|x| x.parent).collect::<Vec<_>>(),
                    vec![guid(a), guid(b)]
                );
                assert_eq!(super::super::total(&picked), 100_000);
            }
            all.reverse();
            cache.reverse();
        }
    }

    #[test]
    fn ambiguous_bank_with_secondary_deposit_still_needs_both_paths() {
        let (mut all, mut cache) = fixture();
        // A later deposit filled the first bucket to $100,000. There is
        // also $2,000 in the secondary bucket and no verified wallet.
        all.pop();
        cache.pop();
        let account = Item {
            guid: guid(6),
            id: 0x7215_1ac3,
            parent: guid(24),
            slot: 9,
            count: 1,
        };
        cache.push((account.guid, Some(account)));
        all.push(Item {
            guid: guid(16),
            id: CASH,
            parent: account.guid,
            slot: 46,
            count: 2_000,
        });
        let ids: Vec<_> = cache.iter().map(|(k, v)| (*k, v.unwrap().id)).collect();
        let sums = [100_000, 2_000];
        assert!(super::super::bank_accounts(sums, &all, &ids, &cache, false, None).is_none());
        let mut bank = paths(1, 2);
        assert!(selection(sums, &bank, &all, &cache).is_none());
        bank[1].push((guid(6), 46));
        let mine = selection(sums, &bank, &all, &cache).unwrap();
        assert_eq!(
            mine.iter().map(|c| c.parent).collect::<Vec<_>>(),
            [guid(1), guid(2), guid(6)]
        );
        let owners: Vec<_> = mine.iter().map(|c| c.parent).collect();
        let purse = super::super::payment_purse(&all, ids, &owners, None, true, "HUD".into());
        assert_eq!(purse.display(None), 100_000);
        assert_eq!(purse.display(Some(sums)), 100_000);
        assert_eq!(purse.display(Some([0, 2_000])), 0);
        // Only ordinary native requests reserve $2 per settled stack.
        // Full-balance business purchases use the separate exact route.
        assert_eq!(purse.available(None), 99_996);
        assert!(purse.regular_payer(&[], &[guid(11), guid(12)], &[]).is_none());
        assert!(purse.into.iter().all(|c| c.parent != guid(6)));
        assert!(purse.give_into(&[(guid(1), 41), (guid(2), 42)]).is_none());
        assert_eq!(purse.regular_payer(&[], &[], &[]).unwrap().count, 85_000);
        all.last_mut().unwrap().count -= 1;
        assert!(selection(sums, &bank, &all, &cache).is_none());
    }

    #[test]
    fn pending_transfer_is_not_a_payer_or_destination_even_after_other_funds_are_spent() {
        let (all, _) = fixture();
        for amount in [2, 2_000, 27_650] {
            let pending = Item { count: amount, ..all[0] };
            let parents = vec![(pending.parent, super::super::bank_pay::SECONDARY)];
            let p = super::super::payment_purse(
                &[pending], parents, &[pending.parent], None, true, "pending only".into(),
            );
            assert_eq!(p.display(Some([0, amount])), 0);
            assert_eq!(p.available(None), 0);
            assert!(p.mine.is_empty() && p.into.is_empty() && p.crowded.is_empty());
            assert!(p.regular_payer(&[], &[], &[]).is_none());
            assert!(p.give_into(&[]).is_none());
            assert!(!p.can_receive(&pending));
        }
    }

    #[test]
    fn the_same_amount_can_be_spent_once_posted_to_the_card() {
        let (all, _) = fixture();
        let settled = Item { count: 2_000, ..all[0] };
        let pending = Item { count: 2_000, ..all[1] };
        let ids = vec![(settled.parent, 0x2645_7c8e), (pending.parent, super::super::bank_pay::SECONDARY)];
        let owners = [pending.parent, settled.parent];
        let p = super::super::payment_purse(
            &[pending, settled], ids, &owners, None, true, "equal amounts".into(),
        );
        assert_eq!(p.display(Some([2_000, 2_000])), 2_000);
        assert_eq!(p.available(None), 1_998);
        assert_eq!(p.regular_payer(&[], &[], &[]).unwrap().guid, settled.guid);
        assert!(p.regular_payer(&[], &[settled.guid], &[]).is_none());
        assert_eq!(p.give_into(&[]).unwrap().guid, settled.guid);
        assert!(p.give_into(&[(settled.parent, settled.slot)]).is_none());
    }

    #[test]
    fn a_unique_total_cannot_swap_the_pending_and_card_accounts() {
        let (all, mut cache) = fixture();
        cache[1].1.as_mut().unwrap().id = super::super::bank_pay::SECONDARY;
        let ids: Vec<_> = cache[..2].iter().map(|(k, v)| (*k, v.unwrap().id)).collect();
        let resolve = |sums| super::super::bank_accounts(sums, &all[..2], &ids, &cache, false, None);
        assert!(resolve([15_000, 85_000]).is_some());
        assert!(resolve([85_000, 15_000]).is_none());
        assert!(resolve([100_000, 0]).is_none());
    }

    #[test]
    fn reported_liquor_store_budget_preserves_native_reserves() {
        let (all, cache) = fixture();
        let accounts = selection([100_000, 0], &paths(1, 2), &all, &cache).unwrap();
        let mut purse = super::super::Purse {
            confirmed: true,
            mine: accounts.clone(),
            into: accounts,
            wallet: None,
            pocket: 0,
            ids: cache.iter().map(|(k, v)| (*k, v.unwrap().id)).collect(),
            crowded: vec![],
        };
        assert_eq!(purse.available(None), 99_996);
        let wallet = Item {
            slot: super::super::CASH_SLOT,
            ..all[4]
        };
        purse.wallet = Some(wallet.guid);
        purse.pocket = wallet.count;
        purse.mine.push(wallet);
        assert_eq!(purse.display(None), 100_000);
        assert_eq!(purse.available(None), 100_597);
        assert_eq!(purse.regular_payer(&[], &[], &[]).unwrap().count, 85_000);
        // If $1,890 reaches the bank, both parts have room without cash.
        purse.mine[0].count += 1_890;
        purse.mine.pop();
        purse.wallet = None;
        purse.pocket = 0;
        assert_eq!(purse.available(None), 101_886);
        assert!(super::super::shortfall(100_000, purse.available(None)).is_none());
        // The later $98,750 observation resolves the same two accounts.
        let mut spent = all;
        spent[0].count -= 1_250;
        let (ids, _) =
            super::super::bank_accounts([98_750, 0], &spent, &purse.ids, &cache, false, None)
                .unwrap();
        assert_eq!(ids, vec![guid(1), guid(2)]);
    }

    #[test]
    fn slot_and_ownership_fail_closed() {
        let (mut all, mut cache) = fixture();
        let p = paths(1, 2);
        assert!(selection([100_000, 0], &p, &all, &[]).is_none());
        assert!(selection([100_001, 0], &p, &all, &cache).is_none());
        assert!(selection([100_000, 0], &[vec![], vec![]], &all, &cache).is_none());
        assert!(selection([30_000, 0], &paths(1, 1), &all, &cache).is_none());
        assert!(selection([110_000, 0], &paths(1, 4), &all, &cache).is_none());
        assert!(
            selection(
                [15_000, 85_000],
                &[vec![(guid(1), 41)], vec![(guid(2), 42)]],
                &all,
                &cache
            )
            .is_none()
        );
        all[0].slot += 1;
        assert!(selection([100_000, 0], &p, &all, &cache).is_none());
        all[0].slot -= 1;
        all.push(all[0]);
        assert!(selection([100_000, 0], &p, &all, &cache).is_none());
        all.pop();
        cache[0].1.as_mut().unwrap().id = WALLET;
        assert!(selection([100_000, 0], &p, &all, &cache).is_none());
    }

    #[test]
    fn native_visitor_reads_aligned_context_and_high_words_first() {
        unsafe extern "win64" fn mock(entity: usize, _: usize, block: *mut VisitorBlock) {
            // Mirror the title's +0x50 dispatch and align-up of the context.
            let p = block as usize;
            let callback: Visitor = unsafe { ((p + 0x50) as *const Visitor).read() };
            unsafe { callback(((p + 15) & !15) as *mut VisitorBlock, entity, 0x81cc_2559) };
        }
        let item = [0u64, 0, 0, 0, 0x8000_0000_0000_0000, 0x0000_0005_0000_0002];
        let path = [123u32];
        let mut definition = [0u64, path.as_ptr() as u64, 1];
        let observe =
            |def: &[u64]| unsafe { places(mock, item.as_ptr() as usize, def.as_ptr() as usize) };
        assert_eq!(observe(&definition), Some(vec![(guid(2), 0x81cc_2559)]));
        definition[2] = 0;
        assert!(observe(&definition).is_none());
        definition[2] = (MAX_PATHS + 1) as u64;
        assert!(observe(&definition).is_none());
        definition[2] = 1;
        definition[1] = 0;
        assert!(observe(&definition).is_none());
    }

    #[test]
    fn invalid_or_excess_callbacks_cannot_authorize_a_partial_sample() {
        let mut output = Visits::default();
        let mut visitor = VisitorBlock {
            output: &mut output,
            reserved: [0; 9],
            visit,
            unused: [0; 2],
        };
        for _ in 0..MAX_PATHS {
            assert_eq!(unsafe { visit(&mut visitor, 1, 1) }, 1);
        }
        assert_eq!(unsafe { visit(&mut visitor, 1, 1) }, 0);
        assert!(output.invalid);
        assert_eq!(output.count, MAX_PATHS);
    }

    #[test]
    fn local_hud_layout_when_provided() {
        let Some(path) = std::env::var_os("PANDAMART_TEST_HUD_IMAGE") else {
            return;
        };
        let bytes = std::fs::read(path).unwrap();
        let image = modsig::Image::from_file(&bytes).unwrap();
        assert!(image.is_code(WALK as u32));
        assert!(!image.is_code(super::super::COMMAND_LOCK.0 as u32));
        assert!(image.is_code(super::super::LOCK.0 as u32));
        assert!(image.is_code(super::super::UNLOCK.0 as u32));
        let call = super::super::BUCKET_COUNT.0 as u32 + 0x84;
        assert_eq!(image.read(call, 1), Some(&[0xe8][..]));
        assert_eq!(
            i64::from(call + 5) + i64::from(image.i32_at(call + 1).unwrap()),
            WALK as i64
        );
        let base = image.bytes().as_ptr() as usize;
        assert_eq!(walker_address(base), Some(base + WALK));
        for &(offset, prefix) in &super::super::PROLOGUES {
            assert_eq!(image.read(offset.0 as u32, prefix.len()), Some(prefix));
        }
        assert_eq!(
            image.read(super::super::FIND_ITEM.0 as u32, 14),
            Some(&super::super::FIND_ITEM_PROLOGUE[..])
        );
        eprintln!(
            "HUD reader verified against the supplied PE, timestamp {:#x}",
            image.timestamp
        );
    }
}
