//! A pet is a stationary, non-contact actor. Only change the particular
//! animal made by this home. Never alter a relationship between whole groups.

use super::{BLOCK_EVENTS, DELETE_PED, DOES_EXIST, INVINCIBLE, KEEP_TASK, SET_MISSION_ENTITY, call};
use super::super::{CLEAR_PED_TASKS_NOW, FREEZE_ENTITY_POSITION, GET_ENTITY_HEALTH, GET_ENTITY_MODEL, palmer};
use crate::{modaddr::Addr, shop::joaat};

type Ped = [u64; 2];

// Same resolved calls as palmer, guards, yacht and cruise crew.
const PLAYER_ALLY: u32 = joaat(b"rel_player_ally");
const SET_REL: Addr = Addr(0x4bd_a5d0);
const EVENTS_BLOCKED: Addr = Addr(0x4bc_a690);
const IS_A_PLAYER: Addr = Addr(0x4bc_fb50);
const COMBAT_ATTR: Addr = Addr(0x3cd_7a40);
const ALWAYS_FIGHT: u64 = 7;
const STAND_STILL: Addr = Addr(0x44c_84e0);
const SET_COLLISION: Addr = Addr(0x3c1_34d0);
const COLLISION_DISABLED: Addr = Addr(0x3c0_9ca0);

/// Check before creating the actor. A missing query would otherwise read
/// as zero (e.g. a misleading negative result from IS_PED_IN_COMBAT).
pub(super) fn available(image: usize) -> bool {
    image != 0 && [
        DOES_EXIST, IS_A_PLAYER, GET_ENTITY_MODEL, SET_MISSION_ENTITY, DELETE_PED,
        SET_REL, palmer::GET_REL, BLOCK_EVENTS, EVENTS_BLOCKED, COMBAT_ATTR,
        INVINCIBLE, KEEP_TASK, FREEZE_ENTITY_POSITION, STAND_STILL,
        SET_COLLISION, COLLISION_DISABLED, palmer::IN_COMBAT, CLEAR_PED_TASKS_NOW,
        GET_ENTITY_HEALTH,
    ].iter().all(|&key| image + key != 0)
}

/// Verify identity before setup or removal. A stale handle can never grant
/// permission to change an unrelated actor or a player.
///
/// # Safety
/// On the room maker thread with the current game image.
pub(super) unsafe fn live(image: usize, pet: Ped, expected_model: u64) -> bool {
    // SAFETY: the maker polls the same two-cell handles used by cruise crew.
    unsafe {
        expected_model != 0 && pet != [0; 2] && image + IS_A_PLAYER != 0
            && call(image + DOES_EXIST, &pet)[0] & 255 != 0
            && call(image + GET_ENTITY_MODEL, &pet)[0] == expected_model
            && call(image + IS_A_PLAYER, &pet)[0] & 255 == 0
    }
}

#[derive(Default)]
pub(super) struct Watch {
    ready: bool,
    next_log: u64,
    last_health: Option<(i32, i32)>,
}

#[derive(Debug, Clone, Copy)]
struct State {
    group: u32,
    blocked: bool,
    isolated: bool,
    owner_combat: bool,
    combat: bool,
}

impl State {
    fn calm(self) -> bool {
        self.group == PLAYER_ALLY && self.blocked && self.isolated && !self.owner_combat && !self.combat
    }
}

impl Watch {
    /// Apply on the first maker tick with a live handle, then check every
    /// tick. False means clear this pet from its slot immediately. No retry
    /// on this visit. A newly requested animal must start with a fresh Watch.
    ///
    /// # Safety
    /// On the maker thread, after live() verified this household pet's model.
    pub(super) unsafe fn tick(&mut self, image: usize, me: Ped, pet: Ped, now: u64, name: &str) -> bool {
        static AUDIT: std::sync::LazyLock<bool> =
            std::sync::LazyLock::new(|| super::super::switch("LARP_PET_AUDIT").as_deref() == Some("1"));
        let [a, b] = pet;
        if pet == me || pet == [0; 2] || me == [0; 2] || (!self.ready && !available(image)) {
            tracing::warn!("pet unsafe: {name} invalid actor or missing controls");
            return false;
        }
        // SAFETY: only this pet receives commands. The player is queried only.
        unsafe {
            if !self.ready {
                call(image + SET_MISSION_ENTITY, &[a, b, 1, 1]);
                call(image + BLOCK_EVENTS, &[a, b, 1]);
                call(image + SET_REL, &[a, b, u64::from(PLAYER_ALLY)]);
                call(image + COMBAT_ATTR, &[a, b, ALWAYS_FIGHT, 0]);
                call(image + INVINCIBLE, &[a, b, 1]);
                call(image + FREEZE_ENTITY_POSITION, &[a, b, 1]);
                call(image + SET_COLLISION, &[a, b, 0, 1, 0]);
                call(image + KEEP_TASK, &[a, b, 1]);
                call(image + STAND_STILL, &[a, b, u64::from(u32::MAX)]);
                self.ready = true;
            }
            // The null target tests combat with anyone, including other pets.
            let state = State {
                group: call(image + palmer::GET_REL, &pet)[0] as u32,
                blocked: call(image + EVENTS_BLOCKED, &pet)[0] & 255 != 0,
                isolated: call(image + COLLISION_DISABLED, &pet)[0] & 255 != 0,
                owner_combat: call(image + palmer::IN_COMBAT, &[a, b, me[0], me[1]])[0] & 255 != 0,
                combat: call(image + palmer::IN_COMBAT, &[a, b, 0, 0])[0] & 255 != 0,
            };
            if !state.calm() {
                call(image + CLEAR_PED_TASKS_NOW, &[a, b, 0, 0]);
                tracing::warn!("pet unsafe: {name} {state:?}");
                return false;
            }
            if *AUDIT {
                let health = call(image + GET_ENTITY_HEALTH, &pet)[0] as i32;
                let player = call(image + GET_ENTITY_HEALTH, &me)[0] as i32;
                if let Some((h, p)) = self.last_health.replace((health, player))
                    && (health < h || player < p)
                {
                    tracing::warn!("pet health loss: {name} health {h} -> {health} player {p} -> {player}");
                }
                if now >= self.next_log {
                    self.next_log = now.saturating_add(2000);
                    let State { group, blocked, owner_combat, combat, .. } = state;
                    tracing::info!("pet audit: {name} calm group {group:08x} blocked {blocked} owner_combat {owner_combat} combat {combat} health {health} player {player}");
                }
            }
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pet_is_only_safe_if_all_protections_hold_and_neither_combat_query_fires() {
        let calm = State { group: PLAYER_ALLY, blocked: true, isolated: true, owner_combat: false, combat: false };
        assert!(calm.calm());
        assert!(!State { combat: true, ..calm }.calm());
        assert!(!State { owner_combat: true, ..calm }.calm());
        assert!(!State { isolated: false, ..calm }.calm());
        assert!(!State { blocked: false, ..calm }.calm());
        assert!(!State { group: 0, ..calm }.calm());
        assert!(!available(0));
    }
}
