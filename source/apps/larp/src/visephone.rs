//! Optional native VISE Game UI v1, on PandaMart's existing script tick.
//! VISE v0.5.2 and v0.6.0 publish the same C ABI through phone_app_poll.
//! The caller supplies its prefix size and releases apps on a script tick.
//! No Luau script, plugin registration or private VISE state is needed.
//! <https://github.com/letilav0/VISE/blob/v0.5.2/core/include/vise/core_runtime.h#L80-L91>
//! <https://github.com/letilav0/VISE/blob/v0.6.0/core/include/vise/game_ui.hpp>

#[path = "visephone_lifecycle.rs"]
mod lifecycle;

use larp_hle::settings::shop::{self as menu, Screen};
use std::ffi::{CStr, c_char, c_void};
use std::io::{self, Write};
use std::path::{Component, Path};
use std::sync::{Mutex, OnceLock};

const OK: i32 = 0;
const UNSUPPORTED: i32 = 3;
const NOT_FOUND: i32 = 6;
const UNAVAILABLE: i32 = 7;
// Keep the branded overlay over a stock tile only if the host lacks pictures.
const STOCK_ICON: u64 = 0x59f8_0cd8_5776_d231;

// VISE tracks apps and pictures by name. They must be distinct even when
// a core only supports stock tile artwork.
#[derive(Clone, Copy)]
struct App {
    name: &'static CStr,
    label: &'static CStr,
    icon: &'static CStr,
    picture: &'static CStr,
    png: fn() -> &'static [u8],
}

const PANDAMART: App = App {
    name: c"pandamart.phone",
    label: c"PandaMart",
    icon: c"pandamart-icon.png",
    picture: c"pandamart_phone_icon",
    png: larp_gpu::phonescreen::panda_icon_png,
};
const PANDAKEA: App = App {
    name: c"pandakea.phone",
    label: c"Pandakea",
    icon: c"pandakea-icon.png",
    picture: c"pandakea_phone_icon",
    png: || include_bytes!("pandakea-icon.png"),
};

type Add = unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char, u64, *mut u32) -> i32;
type Remove = unsafe extern "C" fn(*mut c_void, u32) -> i32;
type LoadPicture = unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char, *mut u64) -> i32;
type PictureRgba = unsafe extern "C" fn(*mut c_void, *const c_char, u32, u32, *const u8, usize, *mut u64) -> i32;
type ReleasePicture = unsafe extern "C" fn(*mut c_void, u64) -> i32;
type IsOpen = unsafe extern "C" fn(*mut c_void, *mut i32) -> i32;
type Poll = unsafe extern "C" fn(*mut c_void, u32, *mut u32) -> i32;

// The getter returns a size-tagged prefix. Slots before phone_app_poll
// are stable in v1. Keep unused function pointers opaque.
#[repr(C)]
#[derive(Default)]
struct GameUi {
    size: u32,
    version: u32,
    available: u32,
    reserved: u32,
    ctx: *mut c_void,
    status_through_page_poll: [usize; 15],
    add: Option<Add>,
    remove: Option<Remove>,
    reminder_through_radio: [usize; 16],
    picture_load: Option<LoadPicture>,
    picture_release: Option<ReleasePicture>,
    bind_through_texture_release: [usize; 4],
    is_open: Option<IsOpen>,
    rect_through_contact_poll: [usize; 5],
    poll: Option<Poll>,
    mission_flag_get_through_messages: [usize; 25],
    picture_rgba: Option<PictureRgba>,
    after_rgba_through_text_clear: [usize; 4],
    phone_screen_state: Option<lifecycle::ReadState>,
    phone_overlay_set: Option<lifecycle::SetOverlay>,
}

impl GameUi {
    fn supported(&self) -> bool {
        self.size as usize >= std::mem::offset_of!(Self, mission_flag_get_through_messages)
            && self.version == 1
            && self.available != 0
            && !self.ctx.is_null()
            && self.add.is_some()
            && self.remove.is_some()
            && self.is_open.is_some()
            && self.poll.is_some()
    }
}

#[cfg(target_os = "linux")]
use larp_loader::win::{FreeLibrary, GetModuleHandleExA, GetProcAddress};
#[cfg(windows)]
unsafe extern "system" {
    fn GetModuleHandleExA(flags: u32, name: *const c_char, out: *mut usize) -> i32;
    fn GetModuleFileNameW(module: usize, path: *mut u16, size: u32) -> u32;
    fn GetProcAddress(module: usize, name: *const c_char) -> *const c_void;
    fn FreeLibrary(module: usize) -> i32;
}

struct Module(usize);

#[cfg(target_os = "linux")]
impl Module {
    // Never write into a VISE installation on PengVIn. Legacy hosts use
    // their stock picture if the memory upload isn't available.
    fn prepare_icon(&self, _app: App) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

#[cfg(windows)]
impl Module {
    fn prepare_icon(&self, app: App) -> io::Result<()> {
        use std::os::windows::ffi::OsStringExt;
        let mut buf = vec![0u16; 32768];
        // SAFETY: the module reference is held and buf has room for the given length.
        let n = unsafe { GetModuleFileNameW(self.0, buf.as_mut_ptr(), buf.len() as u32) } as usize;
        if n == 0 || n >= buf.len() {
            return Err(io::Error::last_os_error());
        }
        let file = std::ffi::OsString::from_wide(&buf[..n]);
        let root = Path::new(&file)
            .parent()
            .ok_or(io::ErrorKind::InvalidInput)?;
        stage_icon(root, app)
    }
}

// VISE only accepts images relative to its script directory. Respect a
// configured subdirectory without writing outside the host installation.
fn scripts_dir(ini: &str) -> io::Result<&Path> {
    let mut active = true;
    let mut dir = "scripts";
    for line in ini.trim_start_matches('\u{feff}').lines() {
        let line = line.split([';', '#']).next().unwrap_or_default().trim();
        if let Some(section) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            active = section.trim().eq_ignore_ascii_case("vise");
        } else if let Some((key, value)) = line.split_once('=') {
            if active && key.trim().eq_ignore_ascii_case("scripts_dir") {
                dir = value.trim();
            }
        }
    }
    let path = Path::new(dir);
    if dir.is_empty()
        || dir.contains(':')
        || !path.components().all(|p| matches!(p, Component::Normal(_)))
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(path)
}

fn stage_icon(root: &Path, app: App) -> io::Result<()> {
    use std::fs;
    let ini = match fs::read_to_string(root.join("vise.ini")) {
        Ok(ini) => ini,
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e),
    };
    let root = root.canonicalize()?;
    let mut dir = root.clone();
    for part in scripts_dir(&ini)?.components() {
        dir.push(part);
        if let Err(e) = fs::create_dir(&dir) {
            if e.kind() != io::ErrorKind::AlreadyExists {
                return Err(e);
            }
            if !dir.canonicalize()?.starts_with(&root) {
                return Err(io::ErrorKind::InvalidInput.into());
            }
        }
    }
    let path = dir.join(app.icon.to_str().unwrap());
    let png = (app.png)();
    match fs::File::create_new(&path) {
        Ok(mut file) => file.write_all(png),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            let meta = path.symlink_metadata()?;
            if meta.is_file() && meta.len() == png.len() as u64 && fs::read(path)? == png {
                Ok(())
            } else {
                Err(e)
            }
        }
        Err(e) => Err(e),
    }
}

// vise_core_status_info_t (core_runtime.h). The counter restarts with
// the runtime even when the DLL is reloaded at the same address.
#[repr(C)]
#[derive(Default)]
struct CoreStatus {
    size: u32,
    state: i32,
    loaded_plugins: u32,
    failed_plugins: u32,
    image: u64,
    ticks: u64,
    watch: u32,
    reserved: u32,
}

impl Drop for Module {
    fn drop(&mut self) {
        // SAFETY: balance only our own GetModuleHandleExA reference.
        unsafe {
            FreeLibrary(self.0);
        }
    }
}

// Never load a DLL or retain function pointers across a core reload.
fn with_api<T>(use_api: impl FnOnce(&GameUi, u64, &Module) -> T) -> Option<T> {
    let mut module = 0;
    // SAFETY: static NUL-terminated module name and a writable handle.
    if unsafe { GetModuleHandleExA(0, c"vise_core.dll".as_ptr(), &mut module) } == 0 {
        return None;
    }
    let module = Module(module);
    // SAFETY: this reference keeps the loaded module alive through use_api.
    let address = unsafe { GetProcAddress(module.0, c"vise_core_get_gameui_api".as_ptr()) };
    // SAFETY: same loaded core and bounded caller-owned status buffer.
    let status_fn = unsafe { GetProcAddress(module.0, c"vise_core_get_status".as_ptr()) };
    if address.is_null() || status_fn.is_null() {
        return None;
    }
    type Status = unsafe extern "C" fn(*mut CoreStatus) -> i32;
    let mut status = CoreStatus {
        size: size_of::<CoreStatus>() as u32,
        ..CoreStatus::default()
    };
    // SAFETY: public VISE status getter. Do not use a table from a
    // stopped core, even if its backing storage still exists.
    if unsafe { std::mem::transmute::<*const c_void, Status>(status_fn)(&mut status) } != 1
        || status.size < 32
        || status.state != 2
    {
        return None;
    }
    type GetApi = unsafe extern "C" fn(*mut GameUi, u32) -> i32;
    let mut api = GameUi::default();
    // SAFETY: public VISE getter, limited to the initialized v1 prefix.
    let copied = unsafe {
        std::mem::transmute::<*const c_void, GetApi>(address)(&mut api, size_of::<GameUi>() as u32)
    };
    (copied == 1 && api.supported()).then(|| use_api(&api, status.ticks, &module))
}

#[derive(Default)]
struct Session {
    observer: bool,
    id: Option<u32>,
    picture: Option<u64>,
    home: bool,
    next: u64,
    retiring: bool,
    core: Option<(usize, u64)>,
    suspended: bool,
}

impl Session {
    fn suspend(&mut self) {
        // A getter gap does not prove the old tile was removed. Keep
        // manual fills disabled while forgetting all callable identities.
        self.suspended |= self.id.take().is_some();
        self.picture = None;
        self.core = None;
        self.retiring = false;
        self.home = false;
    }

    fn observe_core(&mut self, api: &GameUi, ticks: u64) {
        let context = api.ctx as usize;
        if self
            .core
            .is_some_and(|(old, last)| old != context || ticks < last)
        {
            self.suspend();
            self.next = 0;
        }
        self.core = Some((context, ticks));
    }

    fn display_id(&self) -> Option<u32> {
        // Outside VISE's synthetic app range. This placeholder suppresses
        // the legacy fill and is never passed to poll/remove or launched.
        self.id.or(self.suspended.then_some(u32::MAX))
    }

    fn screen(&self, observed: Screen) -> Screen {
        // The Apps folder may hide the normal home event while still open.
        #[cfg(target_os = "linux")]
        if self.observer && self.home && self.id.is_some() && observed == Screen::Away {
            return Screen::Home;
        }
        if self.observer || self.id.is_none() {
            observed
        } else if self.home {
            Screen::Home
        } else {
            Screen::Away
        }
    }

    fn load_picture(&mut self, api: &GameUi, app: App, prepare: impl FnOnce() -> io::Result<()>) {
        #[cfg(target_os = "linux")]
        if api.size as usize >= std::mem::offset_of!(GameUi, after_rgba_through_text_clear)
            && let (Some(upload), Some(_)) = (api.picture_rgba, api.picture_release)
            && let Some((w, h, rgba)) = larp_gpu::phonescreen::icon_rgba((app.png)())
        {
            let mut key = 0;
            // SAFETY: the size-checked table and RGBA storage stay live for the call.
            let status = unsafe {
                upload(api.ctx, app.picture.as_ptr(), w, h, rgba.as_ptr(), rgba.len(), &mut key)
            };
            self.picture = (status == OK && key != 0).then_some(key);
            return;
        }
        let (Some(load), Some(_)) = (api.picture_load, api.picture_release) else {
            return;
        };
        if let Err(e) = prepare() {
            tracing::warn!(
                "phone grid: VISE icon file unavailable ({e}), using stock key {}",
                app.label.to_string_lossy()
            );
            return;
        }
        let mut key = 0;
        // SAFETY: the two C strings are static and key is writable for the call.
        let status = unsafe { load(api.ctx, app.icon.as_ptr(), app.picture.as_ptr(), &mut key) };
        if status == OK && key != 0 {
            self.picture = Some(key);
        } else {
            tracing::warn!(
                "phone grid: VISE picture_load status {status}, using stock key {}",
                app.label.to_string_lossy()
            );
        }
    }

    fn release_picture(&mut self, api: &GameUi) {
        if let (Some(key), Some(release)) = (self.picture.take(), api.picture_release) {
            // SAFETY: this key came from this core and our tile is gone.
            let status = unsafe { release(api.ctx, key) };
            if !matches!(status, OK | NOT_FOUND) {
                // A picture still in use remains cached by VISE under the same name.
                tracing::debug!("phone grid: VISE retained icon {key:#x}, status {status}");
            }
        }
    }

    fn retire(&mut self, api: &GameUi, id: u32) {
        // SAFETY: script-thread release of our own registration.
        let status = unsafe { api.remove.unwrap()(api.ctx, id) };
        self.retiring = !matches!(status, OK | NOT_FOUND);
        if !self.retiring {
            self.id = None;
            self.release_picture(api);
        }
    }

    #[cfg(test)]
    fn pump(&mut self, api: &GameUi, now: u64, ready: bool, observed: Screen) -> Option<u32> {
        self.pump_with_icon(api, PANDAMART, now, ready, observed, None, || Ok(()))
    }

    // The core can publish the table before all phone hooks are ready.
    // A queued id is a live registration even when add says unavailable.
    fn pump_with_icon(
        &mut self,
        api: &GameUi,
        app: App,
        now: u64,
        ready: bool,
        observed: Screen,
        sampled_home: Option<bool>,
        prepare: impl FnOnce() -> io::Result<()>,
    ) -> Option<u32> {
        self.next = now + 250;
        if let Some(id) = self.id {
            if !ready || self.retiring {
                self.retire(api, id);
                self.home = false;
                return None;
            }
        }
        self.home = false;
        if !ready {
            return None;
        }
        self.home = if let Some(home) = sampled_home {
            home
        } else {
            let mut open = 0;
            // SAFETY: legacy size-checked table on the game's script thread.
            if unsafe { api.is_open.unwrap()(api.ctx, &mut open) } != OK {
                return None;
            }
            open != 0
        };
        let id = if let Some(id) = self.id {
            id
        } else {
            // Do not take over a fill in which the legacy tile already landed.
            if self.home || observed != Screen::Away {
                return None;
            }
            self.load_picture(api, app, prepare);
            let add = |icon| {
                let mut id = 0;
                // SAFETY: static UTF-8 names, a nonzero picture key and writable output.
                let status = unsafe {
                    api.add.unwrap()(
                        api.ctx,
                        app.name.as_ptr(),
                        app.label.as_ptr(),
                        icon,
                        &mut id,
                    )
                };
                (status, id)
            };
            let (mut status, mut id) = add(self.picture.unwrap_or(STOCK_ICON));
            // Some cores decode PNGs without supporting custom phone pictures.
            // Never retry a queued tile that has already been assigned an id.
            if id == 0 && status == UNSUPPORTED && self.picture.is_some() {
                self.release_picture(api);
                (status, id) = add(STOCK_ICON);
            }
            if id == 0 || !matches!(status, OK | UNAVAILABLE) {
                self.release_picture(api);
                self.next = now + if status == UNAVAILABLE { 500 } else { 5_000 };
                return None;
            }
            self.id = Some(id);
            self.suspended = false;
            let native = self.picture.is_some();
            tracing::info!(
                "phone grid: VISE registered {} id {id:#x}, status {status}, native icon={native}",
                app.label.to_string_lossy()
            );
            id
        };
        self.next = now + 16;
        let mut opened = 0;
        // SAFETY: the poll is for our id only. Consume even a stale event
        // while closed so it cannot reopen the app on a later visit.
        match unsafe { api.poll.unwrap()(api.ctx, id, &mut opened) } {
            OK if self.home && opened == id && self.screen(observed) == Screen::Home => Some(id),
            NOT_FOUND => {
                self.id = None;
                self.release_picture(api);
                self.next = now + 250;
                None
            }
            UNSUPPORTED => {
                // A core may have grid writes but no launch events. Only
                // resume the legacy tile after the owned id is gone.
                self.retire(api, id);
                self.next = now + 5_000;
                tracing::warn!(
                    "phone grid: VISE launch events unavailable, retiring {} id {id:#x}",
                    app.label.to_string_lossy()
                );
                None
            }
            _ => None,
        }
    }
}

// Both apps share a single core lookup. Registration, picture lifetime,
// retry delays and pending launch events belong to each app separately.
#[derive(Default)]
struct Apps {
    mart: Session,
    kea: Session,
    control: lifecycle::Control,
    #[cfg(target_os = "linux")]
    observed: Screen,
    #[cfg(target_os = "linux")]
    pending: Option<u32>,
}

impl Apps {
    fn screen(&self, observed: Screen) -> Screen {
        if self.mart.id.is_some() {
            self.mart.screen(observed)
        } else {
            self.kea.screen(observed)
        }
    }

    fn pump(
        &mut self,
        api: &GameUi,
        ticks: u64,
        now: u64,
        ready: bool,
        observed: Screen,
        prepare: impl Fn(App) -> io::Result<()>,
    ) -> Option<u32> {
        if self
            .mart
            .core
            .is_some_and(|(ctx, last)| ctx != api.ctx as usize || ticks < last)
        {
            self.control.reset();
        }
        let sample = api.snapshot();
        let home = sample
            .as_ref()
            .map(|s| s.as_ref().is_ok_and(lifecycle::State::registered));
        let mut launch = None;
        // Poll both ids even after a launch so a second event can't
        // resurface on closing the first page.
        for (session, app) in [(&mut self.mart, PANDAMART), (&mut self.kea, PANDAKEA)] {
            session.observe_core(api, ticks);
            if now >= session.next {
                let opened =
                    session.pump_with_icon(api, app, now, ready, observed, home, || prepare(app));
                launch = launch.or(opened);
            }
        }
        let screen = self.screen(observed);
        let ids = [self.mart.id, self.kea.id];
        let active = (sample.is_some() || self.control.enabled) && menu::phone_page_open();
        self.control.sync(api, sample, screen, ids, launch, active)
    }

    fn suspend(&mut self, now: u64) {
        let blocked = self.control.enabled;
        self.control.reset();
        self.control.blocked = blocked;
        for session in [&mut self.mart, &mut self.kea] {
            session.suspend();
            session.next = now + 1_000;
        }
    }
}

static SESSION: OnceLock<Mutex<Apps>> = OnceLock::new();

pub(super) fn enable(observer: bool) {
    SESSION.get_or_init(|| {
        let session = || Session {
            observer,
            ..Session::default()
        };
        Mutex::new(Apps {
            mart: session(),
            kea: session(),
            ..Apps::default()
        })
    });
}

pub(super) fn tick(now: u64, observed: Screen) -> (Screen, Option<u32>) {
    let Some(session) = SESSION.get() else {
        return (observed, None);
    };
    let Ok(mut apps) = session.try_lock() else {
        return (menu::screen(), None);
    };
    #[cfg(target_os = "linux")]
    {
        let _ = now;
        apps.observed = observed;
        let screen = apps.screen(observed);
        let launch = apps.pending.take().filter(|_| screen == Screen::Home);
        (screen, launch)
    }
    #[cfg(windows)]
    poll_apps(&mut apps, now, observed)
}

// PengVIn only accepts VISE calls on the mod tick. Hand a launch to the
// title's script thread exactly once, while its original tile remains live.
#[cfg(target_os = "linux")]
pub(super) fn host_tick(now: u64) {
    let Some(Ok(mut apps)) = SESSION.get().map(|s| s.try_lock()) else { return };
    let observed = apps.observed;
    let (screen, launch) = poll_apps(&mut apps, now, observed);
    apps.pending = launch.or(apps.pending).filter(|&id| {
        screen == Screen::Home && !apps.control.blocked
            && [apps.mart.id, apps.kea.id].contains(&Some(id))
    });
}

fn poll_apps(apps: &mut Apps, now: u64, observed: Screen) -> (Screen, Option<u32>) {
    if now < apps.mart.next.min(apps.kea.next) {
        return (apps.screen(observed), None);
    }
    let launch = with_api(|api, ticks, module| {
        apps.pump(api, ticks, now, crate::modsave::ready(), observed, |app| {
            module.prepare_icon(app)
        })
    });
    if launch.is_none() {
        // Older VISE builds have no export. Keep their existing observer
        // and direct grid fill. Never poll an old id in a reloaded core.
        apps.suspend(now);
    }
    menu::set_vise_app(apps.mart.display_id(), apps.mart.picture.is_some());
    // No legacy Pandakea grid fill, so never publish the suspension marker.
    menu::set_pandakea_app(apps.kea.id);
    menu::vise_lifecycle(
        apps.control.enabled && (apps.mart.id.is_some() || apps.kea.id.is_some()),
        apps.control.blocked,
    );
    (apps.screen(observed), launch.flatten())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: u32 = 0x4c41_5003;
    const KEA_ID: u32 = ID + 1;
    const KEA_PICTURE: u64 = 0x3456_789a_bcde_f099;
    const PICTURE: u64 = 0x3456_789a_bcde_f012;

    #[derive(Default)]
    struct Host {
        home: bool,
        replacement: Option<u32>,
        add_status: i32,
        adds: usize,
        icon: u64,
        kea_icon: u64,
        missing: Option<u32>,
        picture_status: i32,
        loads: usize,
        released: u64,
        reject_picture: bool,
        polled: u32,
        result: u32,
        poll_status: i32,
        removed: u32,
        remove_status: i32,
    }

    // The mock host and its output cells remain live during each call.
    unsafe extern "C" fn add(
        ctx: *mut c_void,
        name: *const c_char,
        label: *const c_char,
        icon: u64,
        id: *mut u32,
    ) -> i32 {
        let h = unsafe { &mut *ctx.cast::<Host>() };
        h.adds += 1;
        let name = unsafe { CStr::from_ptr(name) };
        let label = unsafe { CStr::from_ptr(label) };
        let app_id = if name == c"pandamart.phone" && label == c"PandaMart" {
            h.icon = icon;
            h.replacement.unwrap_or(ID)
        } else if name == c"pandakea.phone" && label == c"Pandakea" {
            h.kea_icon = icon;
            KEA_ID
        } else {
            return NOT_FOUND;
        };
        if h.reject_picture && icon != STOCK_ICON {
            return UNSUPPORTED;
        }
        if icon != 0 && matches!(h.add_status, OK | UNAVAILABLE) {
            unsafe { *id = app_id };
        }
        h.add_status
    }

    unsafe extern "C" fn load(
        ctx: *mut c_void,
        path: *const c_char,
        name: *const c_char,
        key: *mut u64,
    ) -> i32 {
        let h = unsafe { &mut *ctx.cast::<Host>() };
        h.loads += 1;
        let path = unsafe { CStr::from_ptr(path) };
        let name = unsafe { CStr::from_ptr(name) };
        let picture = if path == c"pandamart-icon.png" && name == c"pandamart_phone_icon" {
            PICTURE
        } else if path == c"pandakea-icon.png" && name == c"pandakea_phone_icon" {
            KEA_PICTURE
        } else {
            return NOT_FOUND;
        };
        unsafe { *key = picture };
        h.picture_status
    }

    unsafe extern "C" fn release(ctx: *mut c_void, key: u64) -> i32 {
        unsafe { (*ctx.cast::<Host>()).released = key };
        OK
    }

    unsafe extern "C" fn remove(ctx: *mut c_void, id: u32) -> i32 {
        let h = unsafe { &mut *ctx.cast::<Host>() };
        h.removed = id;
        h.remove_status
    }

    unsafe extern "C" fn is_open(ctx: *mut c_void, result: *mut i32) -> i32 {
        unsafe { *result = i32::from((*ctx.cast::<Host>()).home) };
        OK
    }

    unsafe extern "C" fn poll(ctx: *mut c_void, id: u32, result: *mut u32) -> i32 {
        let h = unsafe { &mut *ctx.cast::<Host>() };
        h.polled = id;
        if h.missing == Some(id) {
            return NOT_FOUND;
        }
        if h.result == id {
            unsafe { *result = std::mem::take(&mut h.result) };
        }
        h.poll_status
    }

    fn table(host: &mut Host) -> GameUi {
        GameUi {
            size: size_of::<GameUi>() as u32,
            version: 1,
            available: 1,
            ctx: std::ptr::from_mut(host).cast(),
            add: Some(add),
            remove: Some(remove),
            is_open: Some(is_open),
            poll: Some(poll),
            ..GameUi::default()
        }
    }

    #[test]
    fn gameui_prefix_matches_win64_v1_and_rejects_partial_tables() {
        use std::mem::offset_of;
        assert_eq!(offset_of!(CoreStatus, ticks), 24);
        assert_eq!(size_of::<CoreStatus>(), 40);
        assert_eq!(offset_of!(GameUi, ctx), 16);
        assert_eq!(offset_of!(GameUi, add), 144);
        assert_eq!(offset_of!(GameUi, remove), 152);
        assert_eq!(offset_of!(GameUi, picture_load), 288);
        assert_eq!(offset_of!(GameUi, picture_release), 296);
        assert_eq!(offset_of!(GameUi, is_open), 336);
        assert_eq!(offset_of!(GameUi, poll), 384);
        assert_eq!(offset_of!(GameUi, mission_flag_get_through_messages), 392);
        assert_eq!(offset_of!(GameUi, picture_rgba), 592);
        assert_eq!(offset_of!(GameUi, after_rgba_through_text_clear), 600);
        assert_eq!(offset_of!(GameUi, phone_screen_state), 632);
        assert_eq!(offset_of!(GameUi, phone_overlay_set), 640);
        assert_eq!(size_of::<GameUi>(), 648);
        let mut h = Host::default();
        let mut api = table(&mut h);
        assert!(api.supported());
        api.size = 392;
        assert!(api.supported());
        assert!(!api.lifecycle());
        api.size -= 1;
        assert!(!api.supported());
        api.size += 1;
        api.version = 2;
        assert!(!api.supported());
        api.version = 1;
        api.poll = None;
        assert!(!api.supported());
    }

    fn pictures(h: &mut Host) -> GameUi {
        GameUi {
            picture_load: Some(load),
            picture_release: Some(release),
            ..table(h)
        }
    }

    #[test]
    fn two_queued_tiles_get_separate_pictures_and_poll_their_own_launches() {
        let mut h = Host {
            add_status: UNAVAILABLE,
            ..Host::default()
        };
        let mut apps = Apps::default();
        let api = pictures(&mut h);
        let prepare = |_: App| Ok(());
        assert_eq!(apps.pump(&api, 100, 0, true, Screen::Away, prepare), None);
        assert_eq!((h.loads, h.adds), (2, 2));
        assert_eq!((h.icon, h.kea_icon), (PICTURE, KEA_PICTURE));
        assert_eq!((apps.mart.id, apps.kea.id), (Some(ID), Some(KEA_ID)));
        h.home = true;
        for (tick, event) in [(1, KEA_ID), (2, ID), (3, 0), (4, KEA_ID)] {
            h.result = event;
            assert_eq!(
                apps.pump(&api, 100 + tick, 20 * tick, true, Screen::Home, prepare),
                (event != 0).then_some(event)
            );
        }
        // Removing one id leaves the other picture and launches intact.
        h.missing = Some(KEA_ID);
        h.result = ID;
        assert_eq!(
            apps.pump(&api, 105, 100, true, Screen::Home, prepare),
            Some(ID)
        );
        assert_eq!((apps.mart.id, apps.kea.id), (Some(ID), None));
        assert_eq!(
            (h.released, apps.mart.picture),
            (KEA_PICTURE, Some(PICTURE))
        );
        h.result = ID;
        assert_eq!(
            apps.pump(&api, 106, 120, true, Screen::Home, prepare),
            Some(ID)
        );
        assert_eq!(h.adds, 2);
        apps.pump(&api, 107, 140, false, Screen::Away, prepare);
        assert_eq!((h.removed, h.released), (ID, PICTURE));
    }

    #[test]
    fn missing_pandakea_icon_does_not_lose_the_mart_picture_or_replay_closed_events() {
        let mut h = Host::default();
        let api = pictures(&mut h);
        let mut apps = Apps::default();
        let prepare = |app: App| {
            if app.name == PANDAKEA.name {
                Err(io::ErrorKind::PermissionDenied.into())
            } else {
                Ok(())
            }
        };
        h.result = KEA_ID;
        assert_eq!(apps.pump(&api, 100, 0, true, Screen::Away, prepare), None);
        assert_eq!((h.icon, h.kea_icon), (PICTURE, STOCK_ICON));
        assert_eq!((h.adds, h.loads), (2, 1));
        h.home = true;
        assert_eq!(apps.pump(&api, 101, 20, true, Screen::Home, prepare), None);
        h.result = KEA_ID;
        assert_eq!(
            apps.pump(&api, 102, 40, true, Screen::Home, prepare),
            Some(KEA_ID)
        );
        apps.suspend(40);
        assert_eq!((apps.mart.id, apps.kea.id), (None, None));
        assert_eq!((apps.mart.picture, apps.kea.picture), (None, None));
        h.result = KEA_ID;
        h.polled = 0;
        assert_eq!(apps.pump(&api, 1, 1040, true, Screen::Home, prepare), None);
        assert_eq!((h.polled, h.removed, h.released), (0, 0, 0));
    }

    #[test]
    fn native_icon_kept_until_queued_tile_is_removed() {
        let mut h = Host {
            add_status: UNAVAILABLE,
            ..Host::default()
        };
        let mut s = Session::default();
        s.pump(&pictures(&mut h), 0, true, Screen::Away);
        assert_eq!(
            (s.id, s.picture, h.icon),
            (Some(ID), Some(PICTURE), PICTURE)
        );
        h.home = true;
        h.result = ID;
        assert_eq!(s.pump(&pictures(&mut h), 20, true, Screen::Home), Some(ID));
        h.remove_status = UNAVAILABLE;
        s.pump(&pictures(&mut h), 40, false, Screen::Away);
        assert_eq!((h.loads, h.adds, h.released), (1, 1, 0));
        h.remove_status = OK;
        s.pump(&pictures(&mut h), 300, false, Screen::Away);
        assert_eq!((s.id, s.picture, h.released), (None, None, PICTURE));
    }

    #[test]
    fn missing_image_unavailable_loader_or_refused_key_keeps_overlay_on_one_tile() {
        for case in 0..4 {
            let mut h = Host {
                picture_status: if case == 2 { UNSUPPORTED } else { OK },
                reject_picture: case == 3,
                ..Host::default()
            };
            let mut s = Session::default();
            let api = if case == 0 {
                table(&mut h)
            } else {
                pictures(&mut h)
            };
            s.pump_with_icon(&api, PANDAMART, 0, true, Screen::Away, None, || {
                if case == 1 {
                    Err(io::ErrorKind::PermissionDenied.into())
                } else {
                    Ok(())
                }
            });
            assert_eq!((s.id, s.picture, h.icon), (Some(ID), None, STOCK_ICON));
            assert_eq!(h.loads, usize::from(case >= 2));
            assert_eq!(h.adds, if case == 3 { 2 } else { 1 });
            assert_eq!(h.released, if case == 3 { PICTURE } else { 0 });
        }
    }

    #[test]
    fn scripts_path_is_scoped_to_vise_configuration() {
        assert_eq!(scripts_dir("").unwrap(), Path::new("scripts"));
        let ini = "[VISE]\nScripts_dir = custom/apps ; foo\n[luau]\nscripts_dir = other";
        assert_eq!(scripts_dir(ini).unwrap(), Path::new("custom/apps"));
        for bad in [
            "../outside",
            "scripts/../../outside",
            "C:/outside",
            "/tmp",
            "",
        ] {
            assert!(scripts_dir(&format!("scripts_dir = {bad}")).is_err());
        }
    }

    #[test]
    fn existing_icon_is_verified_and_never_overwritten() {
        use std::fs;
        let dir = std::env::temp_dir().join(format!("pandamart-icon-test-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        for app in [PANDAMART, PANDAKEA] {
            stage_icon(&dir, app).unwrap();
            stage_icon(&dir, app).unwrap();
        }
        let kea = dir.join("scripts/pandakea-icon.png");
        assert_eq!(fs::read(&kea).unwrap(), (PANDAKEA.png)());
        let path = dir.join("scripts").join("pandamart-icon.png");
        let mut changed = fs::read(&path).unwrap();
        changed[0] ^= 1;
        fs::write(&path, &changed).unwrap();
        assert!(stage_icon(&dir, PANDAMART).is_err());
        stage_icon(&dir, PANDAKEA).unwrap();
        fs::remove_file(kea).unwrap();
        assert_eq!(fs::read(&path).unwrap(), changed);
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir.join("scripts")).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn queued_registration_survives_reopens_and_only_our_live_launch_is_used() {
        let mut h = Host {
            add_status: UNAVAILABLE,
            ..Host::default()
        };
        let mut s = Session {
            observer: true,
            ..Session::default()
        };
        assert_eq!(s.pump(&table(&mut h), 0, true, Screen::Away), None);
        assert_eq!(s.id, Some(ID));
        h.home = true;
        h.result = ID + 1;
        assert_eq!(s.pump(&table(&mut h), 20, true, Screen::Home), None);
        assert_eq!(h.polled, ID);
        h.result = ID;
        assert_eq!(s.pump(&table(&mut h), 40, true, Screen::App(7)), None);
        h.result = ID;
        h.home = false;
        assert_eq!(s.pump(&table(&mut h), 60, true, Screen::Away), None);
        h.home = true;
        assert_eq!(s.pump(&table(&mut h), 80, true, Screen::Home), None);
        h.result = ID;
        assert_eq!(s.pump(&table(&mut h), 100, true, Screen::Home), Some(ID));
        assert_eq!(s.pump(&table(&mut h), 120, true, Screen::Home), None);
        assert_eq!(h.adds, 1);
        assert_eq!(s.pump(&table(&mut h), 140, false, Screen::Away), None);
        assert_eq!(h.removed, ID);
        assert_eq!(s.id, None);
    }

    #[test]
    fn legacy_fill_and_unavailable_events_never_create_two_tiles() {
        let mut h = Host {
            home: true,
            ..Host::default()
        };
        let mut s = Session::default();
        assert_eq!(s.pump(&table(&mut h), 0, true, Screen::Home), None);
        assert_eq!(h.adds, 0);
        h.home = false;
        h.add_status = UNSUPPORTED;
        assert_eq!(s.pump(&table(&mut h), 250, true, Screen::Away), None);
        assert_eq!(s.id, None);
        h.add_status = OK;
        h.poll_status = UNSUPPORTED;
        h.remove_status = UNAVAILABLE;
        assert_eq!(s.pump(&table(&mut h), 5250, true, Screen::Away), None);
        assert_eq!(h.removed, ID);
        assert!(s.retiring && s.id == Some(ID));
        h.remove_status = OK;
        assert_eq!(s.pump(&table(&mut h), 10250, true, Screen::Away), None);
        assert_eq!(s.id, None);
        assert_eq!(h.adds, 2);
    }

    #[test]
    fn getter_gap_or_reload_cannot_claim_another_apps_recycled_id() {
        for gap in [false, true] {
            let mut h = Host::default();
            let mut s = Session::default();
            s.observe_core(&table(&mut h), 1500);
            assert_eq!(s.pump(&table(&mut h), 0, true, Screen::Away), None);
            assert_eq!(s.id, Some(ID));
            h.polled = 0;
            h.home = true;
            h.result = ID; // Another mod owns the recycled id now.
            h.replacement = Some(ID + 1);
            if gap {
                s.suspend();
                s.observe_core(&table(&mut h), 1600);
            } else {
                // Same module and context, but the core tick counter reset.
                s.observe_core(&table(&mut h), 1);
            }
            assert!(s.display_id().is_some() && s.display_id() != Some(ID));
            assert_eq!(s.pump(&table(&mut h), 500, true, Screen::Home), None);
            assert_eq!(s.pump(&table(&mut h), 750, false, Screen::Away), None);
            assert_eq!((h.polled, h.removed), (0, 0));
            h.home = false;
            assert_eq!(s.pump(&table(&mut h), 1000, true, Screen::Away), None);
            assert_eq!((s.id, h.polled), (Some(ID + 1), ID + 1));
            h.home = true;
            h.result = ID;
            assert_eq!(s.pump(&table(&mut h), 1250, true, Screen::Home), None);
            h.result = ID + 1;
            assert_eq!(
                s.pump(&table(&mut h), 1500, true, Screen::Home),
                Some(ID + 1)
            );
            assert_eq!(s.pump(&table(&mut h), 1750, false, Screen::Away), None);
            assert_eq!(h.removed, ID + 1);
        }
    }

    #[test]
    fn api_only_uses_open_state_if_the_legacy_observer_could_not_install() {
        let mut h = Host::default();
        let mut s = Session::default();
        assert_eq!(s.pump(&table(&mut h), 0, true, Screen::Away), None);
        h.home = true;
        h.result = ID;
        assert_eq!(s.pump(&table(&mut h), 50, true, Screen::Away), Some(ID));
        assert_eq!(s.screen(Screen::Away), Screen::Home);
        h.home = false;
        assert_eq!(s.pump(&table(&mut h), 100, true, Screen::Away), None);
        assert_eq!(s.screen(Screen::Away), Screen::Away);
    }
}
