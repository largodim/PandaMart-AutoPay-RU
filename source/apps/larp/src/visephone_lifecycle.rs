//! Native VISE GameUI v1 phone coordination (0.7.0).
//! The app poll remains the sole source of launches. A highlighted tile is
//! not a launch. The overlay token is the nonzero registration ID assigned by
//! this core, never the tile index and never the force-release token 0.
use super::{App, GameUi, OK, Screen, UNSUPPORTED};
use std::ffi::{c_char, c_void};

pub(super) type ReadState = unsafe extern "C" fn(*mut c_void, *mut State) -> i32;
pub(super) type SetOverlay = unsafe extern "C" fn(*mut c_void, u32, i32, *const c_char) -> i32;

const FOCUS_OVERLAY: u32 = 2;

// vise_gameui_phone_state_v1 in the Windows x64 SDK, game_ui.hpp.
#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct State {
    size: u32,
    home_active: u32,
    home_fill_active: u32,
    native_overlay_busy: u32,
    focused_app_id: u32,
    focused_app_kind: u32,
    focused_tile_id: u32,
    focused_slot: i32,
    home_fill_generation: u64,
    home_clear_generation: u64,
    home_change_generation: u64,
    overlay_token: u32,
    reserved: u32,
    overlay_label: [c_char; 64],
}

impl State {
    fn new() -> Self {
        // SAFETY: plain integers and characters only, no pointers or enums.
        let mut s: Self = unsafe { std::mem::zeroed() };
        s.size = size_of::<Self>() as u32;
        s.focused_slot = -1;
        s
    }
    fn generation(&self) -> (u64, u64) {
        (self.home_fill_generation, self.home_clear_generation)
    }
    pub(super) fn registered(&self) -> bool {
        self.home_active != 0
    }

    fn stable(&self) -> bool {
        self.home_active != 0 && self.home_fill_active == 0
    }
    fn busy(&self) -> bool {
        self.native_overlay_busy != 0
            || self.overlay_token != 0
            || self.focused_app_kind == FOCUS_OVERLAY
    }
    fn owns(&self, token: u32) -> bool {
        token != 0
            && self.native_overlay_busy != 0
            && self.overlay_token == token
            && (self.focused_app_kind != FOCUS_OVERLAY || self.focused_app_id == token)
    }
}

impl GameUi {
    pub(super) fn lifecycle(&self) -> bool {
        self.size as usize >= size_of::<Self>()
            && self.phone_screen_state.is_some()
            && self.phone_overlay_set.is_some()
    }

    // None means a legacy table, not a temporary failure of a live reader.
    pub(super) fn snapshot(&self) -> Option<Result<State, i32>> {
        if !self.lifecycle() {
            return None;
        }
        let mut s = State::new();
        // SAFETY: size-checked public entry, current core, caller-owned out buffer.
        let status = unsafe { self.phone_screen_state?(self.ctx, &mut s) };
        match status {
            OK if s.size as usize >= size_of::<State>() => Some(Ok(s)),
            UNSUPPORTED => None,
            code => Some(Err(code)),
        }
    }

    fn set_owner(&self, id: u32, active: bool, app: App) -> bool {
        if !self.lifecycle() || id == 0 || id == u32::MAX {
            return false;
        }
        // SAFETY: table and context live within with_api. Both labels are
        // static, NUL-terminated and shorter than the SDK's 64 byte buffer.
        let status = unsafe {
            self.phone_overlay_set.unwrap()(self.ctx, id, i32::from(active), app.label.as_ptr())
        };
        tracing::info!(
            "phone grid: VISE overlay {} {} token {id:#x} status {status}",
            if active { "claim" } else { "release" },
            app.label.to_string_lossy()
        );
        status == OK
    }
}

#[derive(Clone, Copy)]
struct Lease {
    id: u32,
    app: App,
    grid: (u64, u64),
}

#[derive(Default)]
pub(super) struct Control {
    lease: Option<Lease>,
    pub(super) enabled: bool,
    pub(super) blocked: bool,
    last_grid: Option<(u64, u64)>,
}

impl Control {
    pub(super) fn reset(&mut self) {
        // Never call an old registration against a replacement core.
        *self = Self::default();
    }

    // No borrowed API pointer or label from the snapshot survives this tick.
    pub(super) fn sync(
        &mut self,
        api: &GameUi,
        sample: Option<Result<State, i32>>,
        screen: Screen,
        ids: [Option<u32>; 2],
        event: Option<u32>,
        open: bool,
    ) -> Option<u32> {
        let was = self.enabled;
        self.enabled = sample.is_some();
        if was != self.enabled {
            tracing::info!(
                "phone grid: VISE phone lifecycle {}",
                if self.enabled { "enabled" } else { "legacy" }
            );
        }
        self.blocked = false;
        let Some(sample) = sample else {
            self.last_grid = None;
            if let Some(lease) = self.lease.take() {
                api.set_owner(lease.id, false, lease.app);
                self.blocked = true;
                return None;
            }
            return event;
        };
        let Ok(s) = sample else {
            if let Some(lease) = self.lease.take() {
                api.set_owner(lease.id, false, lease.app);
            }
            self.blocked = true;
            return None;
        };
        let changed = self
            .last_grid
            .replace(s.generation())
            .is_some_and(|g| g != s.generation());
        let home = screen == Screen::Home && s.stable();
        if let Some(lease) = self.lease {
            let same = lease.grid == s.generation() && s.owns(lease.id);
            if same && home && open && ids.contains(&Some(lease.id)) {
                return None;
            }
            self.lease = None;
            // A clear, refill, unregister or competing owner already ended our
            // claim. Never issue a release against the new owner.
            if same {
                api.set_owner(lease.id, false, lease.app);
            }
            self.blocked = open || (!same && s.busy());
            return None;
        }
        // Drop polled events from a previous grid or while another app owns
        // the screen. Focus changes alone advance change_generation too.
        self.blocked = s.busy() || s.home_fill_active != 0 || open;
        if !home || changed || self.blocked {
            return None;
        }
        let id = event?;
        let app = match ids {
            [Some(mart), kea] if id == mart && kea != Some(id) => super::PANDAMART,
            [mart, Some(kea)] if id == kea && mart != Some(id) => super::PANDAKEA,
            _ => return None,
        };
        if !api.set_owner(id, true, app) {
            return None;
        }
        // Verify the claim before enabling either rendering or input. The UI
        // may have closed or rebuilt the grid during the call.
        match api.snapshot() {
            Some(Ok(after))
                if after.stable() && after.generation() == s.generation() && after.owns(id) =>
            {
                self.lease = Some(Lease {
                    id,
                    app,
                    grid: s.generation(),
                });
                tracing::info!(
                    "phone grid: VISE overlay verified {} id {id:#x} grid {:?} slot {}",
                    app.label.to_string_lossy(),
                    s.generation(),
                    s.focused_slot
                );
                Some(id)
            }
            other => {
                if !matches!(other, Some(Ok(after)) if after.overlay_token != id || after.generation() != s.generation())
                {
                    api.set_owner(id, false, app);
                }
                self.blocked = true;
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CStr;
    use std::mem::offset_of;

    const MART: u32 = 0x4c41_5001;
    const KEA: u32 = 0x4c41_5002;
    const IDS: [Option<u32>; 2] = [Some(MART), Some(KEA)];

    struct Host {
        s: State,
        writes: Vec<(u32, bool, String)>,
        deny: bool,
        race: bool,
        status: i32,
    }
    impl Host {
        fn new() -> Self {
            let mut s = State::new();
            s.home_active = 1;
            Self {
                s,
                writes: Vec::new(),
                deny: false,
                race: false,
                status: OK,
            }
        }
        fn table(&mut self) -> GameUi {
            GameUi {
                size: size_of::<GameUi>() as u32,
                ctx: std::ptr::from_mut(self).cast(),
                phone_screen_state: Some(read),
                phone_overlay_set: Some(write),
                ..Default::default()
            }
        }
        fn tick(&mut self, c: &mut Control, event: Option<u32>, open: bool) -> Option<u32> {
            let api = self.table();
            c.sync(&api, api.snapshot(), Screen::Home, IDS, event, open)
        }
    }

    unsafe extern "C" fn read(ctx: *mut c_void, state: *mut State) -> i32 {
        // SAFETY: Host and output cell stay alive during the synchronous mock call.
        unsafe {
            if (*state).size != 128 {
                return -1;
            }
            let h = &*ctx.cast::<Host>();
            *state = h.s;
            h.status
        }
    }
    unsafe extern "C" fn write(
        ctx: *mut c_void,
        id: u32,
        active: i32,
        label: *const c_char,
    ) -> i32 {
        // SAFETY: the mock receives a Host and our static, NUL-terminated label.
        let (h, name) = unsafe { (&mut *ctx.cast::<Host>(), CStr::from_ptr(label)) };
        h.writes
            .push((id, active != 0, name.to_string_lossy().into_owned()));
        if h.deny {
            return 7;
        }
        if active == 0 && id != h.s.overlay_token {
            return 6;
        }
        h.s.overlay_token = if h.race {
            999
        } else if active == 0 {
            0
        } else {
            id
        };
        h.s.native_overlay_busy = u32::from(active != 0);
        h.s.focused_app_kind = if active == 0 { 0 } else { FOCUS_OVERLAY };
        h.s.focused_app_id = h.s.overlay_token;
        OK
    }

    #[test]
    fn sdk_layout_requires_two_complete_functions_and_snapshot() {
        assert_eq!(size_of::<State>(), 128);
        assert_eq!(offset_of!(State, home_fill_generation), 32);
        assert_eq!(offset_of!(State, overlay_token), 56);
        assert_eq!(offset_of!(State, overlay_label), 64);
        let mut h = Host::new();
        let mut api = h.table();
        for size in [392, 632, 640, 647] {
            api.size = size;
            assert!(api.snapshot().is_none());
        }
        api.size = 648;
        assert!(api.snapshot().unwrap().is_ok());
        api.phone_overlay_set = None;
        assert!(api.snapshot().is_none());
        api.phone_screen_state = None;
        assert!(api.snapshot().is_none());
        h.s.size = 60;
        assert!(h.table().snapshot().unwrap().is_err());
    }

    #[test]
    fn each_app_owns_only_its_own_page_and_releases_on_exit() {
        let mut h = Host::new();
        let mut c = Control::default();
        for (id, label) in [(MART, "PandaMart"), (KEA, "Pandakea")] {
            h.s.focused_tile_id = id;
            assert_eq!(h.tick(&mut c, None, false), None);
            assert!(h.writes.is_empty());
            assert_eq!(h.tick(&mut c, Some(id), false), Some(id));
            h.s.home_change_generation += 1;
            assert_eq!(h.tick(&mut c, Some(KEA), true), None);
            assert!(!c.blocked);
            assert_eq!(h.tick(&mut c, None, false), None);
            assert_eq!(
                h.writes,
                vec![
                    (id, true, label.to_string()),
                    (id, false, label.to_string())
                ]
            );
            h.writes.clear();
        }
    }

    #[test]
    fn never_take_or_release_a_peer_overlay_even_during_a_race() {
        let mut h = Host::new();
        let mut c = Control::default();
        h.s.native_overlay_busy = 1;
        h.s.overlay_token = 77;
        assert_eq!(h.tick(&mut c, Some(MART), false), None);
        assert!(c.blocked && h.writes.is_empty());
        h.s.overlay_token = 0;
        h.s.native_overlay_busy = 0;
        h.race = true;
        assert_eq!(h.tick(&mut c, Some(KEA), false), None);
        assert!(c.blocked && c.lease.is_none());
        assert_eq!(h.s.overlay_token, 999);
        assert_eq!(h.writes.len(), 1);
        h.race = false;
        h.s = Host::new().s;
        h.deny = true;
        assert_eq!(h.tick(&mut c, Some(MART), false), None);
        assert!(c.lease.is_none());
    }

    #[test]
    fn grid_rebuild_call_and_failed_snapshot_end_the_lease() {
        for n in 0..6 {
            let mut h = Host::new();
            let mut c = Control::default();
            assert_eq!(h.tick(&mut c, Some(MART), false), Some(MART));
            let mut screen = Screen::Home;
            match n {
                0 => h.s.home_fill_generation += 1,
                1 => h.s.home_clear_generation += 1,
                2 => screen = Screen::App(0xdd43_96c6),
                3 => h.s.overlay_token = 99,
                4 => h.status = 7,
                _ => h.s.home_active = 0,
            }
            let api = h.table();
            assert_eq!(
                c.sync(&api, api.snapshot(), screen, IDS, Some(KEA), true),
                None
            );
            assert!(c.blocked && c.lease.is_none());
            assert!(h.writes.iter().all(|(id, _, _)| *id == MART));
            if matches!(n, 0 | 1 | 3) {
                assert_eq!(h.writes.len(), 1);
            }
        }
    }

    #[test]
    fn consume_stale_launches_and_preserve_legacy_polling() {
        let mut h = Host::new();
        let mut c = Control::default();
        h.s.home_fill_active = 1;
        assert_eq!(h.tick(&mut c, Some(KEA), false), None);
        h.s.home_fill_active = 0;
        h.s.home_fill_generation += 1;
        assert_eq!(h.tick(&mut c, Some(KEA), false), None);
        assert_eq!(h.tick(&mut c, Some(0), false), None);
        assert_eq!(h.tick(&mut c, Some(77), false), None);
        assert!(h.writes.is_empty());
        let api = h.table();
        assert_eq!(
            c.sync(&api, None, Screen::Home, IDS, Some(MART), false),
            Some(MART)
        );
        assert!(!c.enabled && !c.blocked);
    }
}
