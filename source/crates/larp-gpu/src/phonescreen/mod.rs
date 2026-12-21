//! The shop's app on the title's phone (phone-mod\PHONEAPP.md, route C):
//! the title draws its phone's screen into a texture of its own and the
//! phone in the player's hand is drawn with that texture. While the shop's
//! app is shown, the layer copies its page (drawn on the processor,
//! [`page`]) into that texture after the title has drawn the screen and
//! before the phone is drawn, so the page is on the phone, in perspective,
//! under the thumb and the glass like the title's own apps.
//!
//! The screen's texture is found by its shape (`LARP_PHONE_SCREEN=<w>x<h>`
//! or the measured default): a render target of that size the title draws
//! into while the phone is out. Nothing happens unless a page is shown.

mod page;
mod png;
mod text;

pub use page::{Page, Row, RowKind, Showroom, panda_icon_png};
static FURNITURE_PHOTOS: &[&[u8]] = &[];

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

/// The page shown, and its number (changes with every new page).
static PAGE: Mutex<Option<Page>> = Mutex::new(None);
static NUMBER: AtomicU64 = AtomicU64::new(0);
static SHOWN: AtomicBool = AtomicBool::new(false);

/// Shows `page` on the phone's screen from the next frame the title draws
/// it in.
pub fn show(page: Page) {
    {
        let mut slot = PAGE.lock().unwrap_or_else(|e| e.into_inner());
        if slot.as_ref() == Some(&page) && SHOWN.load(Ordering::Acquire) {
            return;
        }
        *slot = Some(page);
        NUMBER.fetch_add(1, Ordering::AcqRel);
        SHOWN.store(true, Ordering::Release);
    }
    // Drawn by a thread of its own: a page with new photos takes 100 ms
    // and more, and a short press fell into that on the input's thread
    // (run 233: a B was lost).
    painter().1.notify_one();
}

/// The drawing thread's wake-up (started at the first page).
fn painter() -> &'static (Mutex<()>, std::sync::Condvar) {
    static PAINTER: std::sync::OnceLock<(Mutex<()>, std::sync::Condvar)> = std::sync::OnceLock::new();
    PAINTER.get_or_init(|| {
        let spawned = std::thread::Builder::new().name("phone screen".into()).spawn(|| {
            let (lock, wake) = painter();
            let mut done = u64::MAX;
            loop {
                let number = NUMBER.load(Ordering::Acquire);
                if number != done && SHOWN.load(Ordering::Acquire) {
                    let (w, h) = screen_size();
                    draw_now(w, h);
                    done = number;
                    continue;
                }
                let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
                let _ = wake.wait_timeout(guard, std::time::Duration::from_millis(100));
            }
        });
        if let Err(e) = spawned {
            tracing::warn!("phone screen: no drawing thread ({e}); pages are drawn when the screen is finished");
        }
        (Mutex::new(()), std::sync::Condvar::new())
    })
}

/// The latest page drawn: number, size, pixels.
static DRAWN: Mutex<Option<(u64, u32, u32, std::sync::Arc<Vec<[u8; 4]>>)>> = Mutex::new(None);
/// The kind of the page drawn last (0 a page, 1 the home-screen icon, 2 a
/// banner): an older drawing stands in for a new page only of its kind.
static DRAWN_KIND: AtomicUsize = AtomicUsize::new(usize::MAX);

fn kind_of(p: &Page) -> usize {
    if p.home_icon {
        1
    } else if p.banner {
        2
    } else {
        0
    }
}

/// Draws the page now shown at `width` x `height` (the drawing thread).
fn draw_now(width: u32, height: u32) {
    let number = NUMBER.load(Ordering::Acquire);
    let Some(page) = PAGE.lock().unwrap_or_else(|e| e.into_inner()).clone() else { return };
    let started = std::time::Instant::now();
    // The home-screen icon is drawn over the last clean picture of the
    // home screen (the last app's place without the ring; the label strip
    // as the wallpaper beside it), so the boxes it copies match around.
    let base = page.home_icon.then(|| home_base(width, height)).flatten();
    let px = std::sync::Arc::new(page::draw_on(&page, width, height, base.as_deref()));
    tracing::debug!(width, height, ms = started.elapsed().as_millis() as u64, "phone screen: page drawn");
    *DRAWN.lock().unwrap_or_else(|e| e.into_inner()) = Some((number, width, height, px));
    DRAWN_KIND.store(kind_of(&page), Ordering::Release);
}

/// Whether the screen's texture is looked for (the phone's vehicle app is
/// out, `larp_hle`'s shop says): only then does a target change cost more
/// than this flag.
static WATCH: AtomicBool = AtomicBool::new(false);

pub fn watch(on: bool) {
    WATCH.store(on, Ordering::Relaxed);
}

/// The phone's screen is the title's again.
pub fn hide() {
    if SHOWN.swap(false, Ordering::AcqRel) {
        *PAGE.lock().unwrap_or_else(|e| e.into_inner()) = None;
        NUMBER.fetch_add(1, Ordering::AcqRel);
    }
}

/// When the screen's texture was last drawn into by the title (ms since
/// the layer's start, 0 never).
static SEEN_MS: AtomicU64 = AtomicU64::new(0);
/// The title's texture (its object) taken for the screen.
static TARGET: AtomicUsize = AtomicUsize::new(0);

fn now_ms() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64 + 1
}

/// Whether the phone's screen was drawn by the title in the last second.
pub fn found() -> bool {
    let seen = SEEN_MS.load(Ordering::Relaxed);
    seen != 0 && now_ms() < seen + 1000
}

/// The screen texture's size: `LARP_PHONE_SCREEN=<w>x<h>` or the measured one.
pub(crate) fn screen_size() -> (u32, u32) {
    static SIZE: std::sync::OnceLock<(u32, u32)> = std::sync::OnceLock::new();
    *SIZE.get_or_init(|| {
        std::env::var("LARP_PHONE_SCREEN")
            .ok()
            .and_then(|v| {
                let (w, h) = v.split_once('x')?;
                Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
            })
            .unwrap_or(DEFAULT_SIZE)
    })
}

/// Measured in run 220 (phone-mod\PHONEAPP.md): the phone's screen is a
/// 512 x 1024 render target of R8G8B8A8_UNORM_SRGB (the only one of that
/// format in the frames dumped).
const DEFAULT_SIZE: (u32, u32) = (512, 1024);
/// DXGI_FORMAT_R8G8B8A8_UNORM_SRGB, and its UNORM twin.
const SCREEN_FORMATS: [i32; 2] = [29, 28];

/// The latest page drawn at `width` x `height` (never drawn here: a
/// recording thread must not wait for GDI); none before the first.
pub(crate) fn pixels(width: u32, height: u32) -> Option<(u64, std::sync::Arc<Vec<[u8; 4]>>)> {
    if !SHOWN.load(Ordering::Acquire) {
        return None;
    }
    let drawn = DRAWN.lock().unwrap_or_else(|e| e.into_inner());
    let (n, w, h, px) = drawn.as_ref()?;
    (*w == width && *h == height).then(|| (*n, px.clone()))
}

/// The host textures (raw pointers) taken for the phone's screen, newest
/// last: the title makes the screen's texture anew now and then (runs 220:
/// another object in the gallery).
static SCREENS: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];
static NEXT_SCREEN: AtomicUsize = AtomicUsize::new(0);

fn is_screen(raw: usize) -> bool {
    raw != 0 && SCREENS.iter().any(|s| s.load(Ordering::Relaxed) == raw)
}

/// A recording thread binds `texture` as a render target with a view of
/// `format` (`crate::draw`): the phone's screen if it has its shape.
pub(crate) fn bound(texture: &windows::Win32::Graphics::Direct3D12::ID3D12Resource, format: Option<i32>) {
    use windows::core::Interface;
    if !WATCH.load(Ordering::Relaxed) {
        return;
    }
    let raw = texture.as_raw() as usize;
    if is_screen(raw) {
        SEEN_MS.store(now_ms(), Ordering::Relaxed);
        return;
    }
    if format.is_some_and(|f| !SCREEN_FORMATS.contains(&f)) {
        return;
    }
    // SAFETY: a live host texture.
    let desc = unsafe { texture.GetDesc() };
    let (w, h) = screen_size();
    if desc.Width != u64::from(w) || desc.Height != h || !SCREEN_FORMATS.contains(&desc.Format.0) {
        return;
    }
    let at = NEXT_SCREEN.fetch_add(1, Ordering::Relaxed) % SCREENS.len();
    SCREENS[at].store(raw, Ordering::Relaxed);
    SEEN_MS.store(now_ms(), Ordering::Relaxed);
    TARGET.store(raw, Ordering::Relaxed);
    tracing::info!(texture = format_args!("{raw:#x}"), format = desc.Format.0, "phone screen: the phone's screen texture found ({w}x{h})");
}

/// Whether a page is shown (the title's barriers are looked at then).
pub(crate) fn wanted() -> bool {
    SHOWN.load(Ordering::Relaxed) || DUMP_WANTED.load(Ordering::Relaxed)
}

/// A picture of the phone's screen asked for (`request_dump`): its name
/// and when it was asked (ms). The title's screen is copied at every finish
/// for [`DUMP_COPY_MS`] after the ask (the last copy of a frame is its whole
/// screen), then read once the copy has surely run.
static DUMP: Mutex<Option<(String, u64)>> = Mutex::new(None);
static DUMP_WANTED: AtomicBool = AtomicBool::new(false);
const DUMP_COPY_MS: u64 = 600;

/// Saves the phone's screen as the title drew it as `<name>.png` in
/// `LARP_CAPTURE`'s folder, at the screen's own 512 x 1024; with a page of
/// the shop's shown, that page as drawn (`<name>-ours.png`, at once). A
/// test's flat pictures, to set the app beside the title's own apps.
pub fn request_dump(name: &str) {
    let Some(dir) = std::env::var_os("LARP_CAPTURE").map(std::path::PathBuf::from) else { return };
    let ours = PAGE.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|p| !p.home_icon && !p.banner);
    if ours && SHOWN.load(Ordering::Acquire) {
        let (w, h) = screen_size();
        if let Some((_, px)) = pixels(w, h) {
            write_png(&dir.join(format!("{name}-ours.png")), w, h, &px);
            tracing::info!("phone screen: {name}-ours.png saved (the shop's page as drawn)");
        }
        return;
    }
    *DUMP.lock().unwrap_or_else(|e| e.into_inner()) = Some((name.to_owned(), now_ms()));
    DUMP_WANTED.store(true, Ordering::Release);
}

/// Writes RGBA rows (`w` x `h`) as an RGB PNG.
fn write_png(path: &std::path::Path, w: u32, h: u32, px: &[[u8; 4]]) {
    let png = png::encode(w, h, px, false);
    if let Err(e) = std::fs::write(path, png) {
        tracing::warn!("phone screen: {} not written: {e}", path.display());
    }
}

/// The upload buffers holding the page as the screen's texels: the newest
/// (page number, size, buffer, footprint) and the ones before it, kept a
/// while for the lists that copy from them.
struct Uploaded {
    number: u64,
    size: (u32, u32),
    format: i32,
    buffer: windows::Win32::Graphics::Direct3D12::ID3D12Resource,
    footprint: windows::Win32::Graphics::Direct3D12::D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
}

static UPLOADED: Mutex<Vec<Uploaded>> = Mutex::new(Vec::new());
const KEEP: usize = 12;

/// The title's barrier takes `texture` (a host texture) out of the
/// render-target layout in `list`: the title has drawn the screen into it.
/// If it is the phone's screen and a page is shown, the page is copied
/// over it first (the texture is still in the render-target layout here).
pub(crate) fn finished(list: &crate::host::HostList, texture: &windows::Win32::Graphics::Direct3D12::ID3D12Resource, from: u32) {
    use windows::Win32::Graphics::Direct3D12::*;
    use windows::core::Interface;
    let shown = SHOWN.load(Ordering::Acquire);
    let dump = DUMP_WANTED.load(Ordering::Acquire);
    if !(shown || dump) || !is_screen(texture.as_raw() as usize) {
        return;
    }
    // SAFETY: a live host texture.
    let desc = unsafe { texture.GetDesc() };
    let (w, h) = (desc.Width as u32, desc.Height);
    // (A pointer taken for the screen may since name another texture.)
    if (w, h) != screen_size() || !SCREEN_FORMATS.contains(&desc.Format.0) {
        return;
    }
    FINISHED.fetch_add(1, Ordering::Relaxed);
    if !shown {
        // Only a picture asked for: the title's screen as it is.
        copy_screen(list, texture, &desc, from);
        return;
    }
    let Some((number, px)) = pixels(w, h) else { return };
    let (banner, home, boxes) = match PAGE.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        // (A drawing of another kind of page waits for the new one.)
        Some(p) if kind_of(p) == DRAWN_KIND.load(Ordering::Acquire) => (p.banner, p.home_icon, page::region(p, w, h)),
        _ => return,
    };
    let mut uploaded = UPLOADED.lock().unwrap_or_else(|e| e.into_inner());
    let fresh = uploaded.last().is_some_and(|u| u.number == number && u.size == (w, h) && u.format == desc.Format.0);
    if !fresh {
        let Some(host) = crate::host::host() else { return };
        let pitch = (u64::from(w) * 4).next_multiple_of(u64::from(D3D12_TEXTURE_DATA_PITCH_ALIGNMENT));
        let Some((buffer, data)) = host.upload_buffer(crate::hostmem::Pool::Upload, pitch * u64::from(h)) else { return };
        for y in 0..h as usize {
            let row = &px[y * w as usize..(y + 1) * w as usize];
            // SAFETY: the new mapped buffer holds `pitch` bytes for each of
            // the `h` rows; nothing reads it yet.
            unsafe { std::ptr::copy_nonoverlapping(row.as_ptr().cast::<u8>(), data.add(y * pitch as usize), w as usize * 4) };
        }
        let footprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
            Offset: 0,
            Footprint: D3D12_SUBRESOURCE_FOOTPRINT { Format: desc.Format, Width: w, Height: h, Depth: 1, RowPitch: pitch as u32 },
        };
        uploaded.push(Uploaded { number, size: (w, h), format: desc.Format.0, buffer, footprint });
        if uploaded.len() > KEEP {
            uploaded.remove(0);
        }
        tracing::info!(number, banner, "phone screen: page {number} put on the phone's screen ({w}x{h})");
    }
    let Some(u) = uploaded.last() else { return };
    // On the home screen: now and then the screen as the title drew it is
    // copied back to read where its cursor is (`home_cursor`).
    // The home screen copied back a few times a second: the clean picture
    // the chosen icon is drawn over (and the cursor, if read).
    static COPIED_MS: AtomicU64 = AtomicU64::new(0);
    let due = home && now_ms() >= COPIED_MS.load(Ordering::Relaxed) + if cursor_reading() { 0 } else { 300 };
    if dump || due {
        COPIED_MS.store(now_ms(), Ordering::Relaxed);
        copy_screen(list, texture, &desc, from);
    }
    // Into the copy destination for our copy (already there after the
    // title's own copies) and back to where the title left it.
    let [to, back] = crate::barriers::around(texture, [0, 0, 0, 0, 0, 0], from, crate::barriers::ACCESS_COPY_DEST);
    let bracket = from != crate::barriers::LAYOUT_COPY_DEST;
    let source = D3D12_TEXTURE_COPY_LOCATION {
        // SAFETY: a borrowed pointer the location never releases.
        pResource: unsafe { std::mem::transmute_copy(&u.buffer) },
        Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: u.footprint },
    };
    let dest = D3D12_TEXTURE_COPY_LOCATION {
        // SAFETY: as above.
        pResource: unsafe { std::mem::transmute_copy(texture) },
        Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
    };
    if bracket {
        crate::barriers::record_textures(&list.list, &[to]);
    }
    for [x0, y0, x1, y1] in boxes {
        let part = D3D12_BOX { left: x0, top: y0, front: 0, right: x1, bottom: y1, back: 1 };
        // SAFETY: an open list; the texture is a copy destination between
        // the two barriers; the box is inside both; the buffer is kept
        // (UPLOADED) past the list's run.
        unsafe { list.list.CopyTextureRegion(&dest, x0, y0, 0, &source, Some(&part)) };
    }
    if bracket {
        crate::barriers::record_textures(&list.list, &[back]);
    }
    COPIES.fetch_add(1, Ordering::Relaxed);
}

/// Copies recorded (for the log).
static COPIES: AtomicU64 = AtomicU64::new(0);

// ---------------------------------------------------------------------------
// The screen as the title drew it, copied back: the home screen's cursor and
// tests' flat pictures.
// ---------------------------------------------------------------------------

/// The title's selection ring: white, just outside the chosen icon (run 220's
/// dump: the 12 samples at 44-46 px from WhatUp's centre read 248-249 in
/// every channel, the other slots' at most 209).
const RING_AT: [f32; 2] = [44.0, 46.0];
const RING_WHITE: u8 = 236;
/// The slots of the home screen's grid that hold the title's apps, row by
/// row (14: three full rows and two in the fourth); the last is Settings.
const SLOTS: usize = 14;
const COLUMNS: [f32; 4] = [100.0, 206.0, 310.0, 416.0];
const ROWS: [f32; 4] = [372.0, 490.0, 606.0, 724.0];

/// The slot the title's cursor is on, plus one (0: not known).
static CURSOR: AtomicUsize = AtomicUsize::new(0);
/// When the cursor was last read (ms).
static CURSOR_MS: AtomicU64 = AtomicU64::new(0);
/// Calls of `finished` on the screen so far (for the log).
static FINISHED: AtomicU64 = AtomicU64::new(0);

/// The readback buffer: the screen's latest copy, when it was recorded and
/// whether it was read since.
struct Back {
    buffer: windows::Win32::Graphics::Direct3D12::ID3D12Resource,
    footprint: windows::Win32::Graphics::Direct3D12::D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
    written: u64,
    read: bool,
}

static BACK: Mutex<Option<Back>> = Mutex::new(None);
/// A copy is read this long after it was recorded (its list has run by
/// then: the title finishes the screen in bursts within a frame).
const SETTLE_MS: u64 = 150;
/// The screen as last read back while the last app was not chosen (RGBA
/// rows, w x h): the clean pieces the chosen icon is drawn with.
static LAST: Mutex<Option<(u32, u32, Vec<[u8; 4]>, usize)>> = Mutex::new(None);

/// The slot of the title's cursor on the home screen (0..14, 13 the last
/// app), read in the last second. Reads a settled copy first (any thread).
pub fn home_cursor() -> Option<usize> {
    poll_readback();
    let ms = CURSOR_MS.load(Ordering::Relaxed);
    let c = CURSOR.load(Ordering::Relaxed);
    (c != 0 && ms != 0 && now_ms() < ms + 1000).then(|| c - 1)
}

/// Per slot, how many of its ring samples read white.
fn ring_whites(px: &[[u8; 4]], w: u32, h: u32) -> Vec<u8> {
    let s = w as f32 / 512.0;
    (0..SLOTS)
        .map(|slot| {
            let (cx, cy) = (COLUMNS[slot % 4] * s, ROWS[slot / 4] * s);
            let mut white = 0u8;
            for r in RING_AT {
                for (dx, dy) in [(0.0, -1.0), (0.0, 1.0), (-1.0, 0.0), (1.0, 0.0)] {
                    let (x, y) = ((cx + dx * r * s) as u32, (cy + dy * r * s) as u32);
                    if x < w && y < h && px[(y * w + x) as usize][..3].iter().all(|&c| c >= RING_WHITE) {
                        white += 1;
                    }
                }
            }
            white
        })
        .collect()
}

/// The slot a white ring marks (5 of its 8 samples white), if exactly one.
fn ring_slot(px: &[[u8; 4]], w: u32, h: u32) -> Option<usize> {
    let whites = ring_whites(px, w, h);
    let mut marked = (0..SLOTS).filter(|&s| whites[s] >= 5);
    let first = marked.next();
    if marked.next().is_some() { None } else { first }
}

/// Records a copy of the screen (in `layout`) into the readback buffer.
fn copy_screen(list: &crate::host::HostList, texture: &windows::Win32::Graphics::Direct3D12::ID3D12Resource, desc: &windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_DESC, layout: u32) {
    use windows::Win32::Graphics::Direct3D12::*;
    let Some(host) = crate::host::host() else { return };
    let mut back = BACK.lock().unwrap_or_else(|e| e.into_inner());
    if back.is_none() {
        let mut footprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
        let mut total = 0;
        // SAFETY: a description and outputs for one subresource.
        unsafe { host.device.GetCopyableFootprints(desc, 0, 1, 0, Some(&mut footprint), None, None, Some(&mut total)) };
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() };
        let bd = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: total,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        let mut buffer: Option<ID3D12Resource> = None;
        // SAFETY: plain creation.
        let made = unsafe { host.device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &bd, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut buffer) };
        let Some(buffer) = buffer.filter(|_| made.is_ok()) else {
            tracing::warn!("phone screen: no readback buffer; the screen is not read back");
            return;
        };
        crate::hostmem::committed(crate::hostmem::Pool::Diagnostics, &heap, &buffer);
        *back = Some(Back { buffer, footprint, written: 0, read: true });
    }
    let Some(b) = back.as_mut() else { return };
    let [to, from_back] = crate::barriers::around(texture, [0, 0, 0, 0, 0, 0], layout, crate::barriers::ACCESS_COPY_SOURCE);
    let dest = D3D12_TEXTURE_COPY_LOCATION {
        // SAFETY: a borrowed pointer the location never releases.
        pResource: unsafe { std::mem::transmute_copy(&b.buffer) },
        Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: b.footprint },
    };
    let from = D3D12_TEXTURE_COPY_LOCATION {
        // SAFETY: as above.
        pResource: unsafe { std::mem::transmute_copy(texture) },
        Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
    };
    crate::barriers::record_textures(&list.list, &[to]);
    // SAFETY: an open list; the texture is a copy source between the two
    // barriers; the buffer is ours and lives on (BACK).
    unsafe { list.list.CopyTextureRegion(&dest, 0, 0, 0, &from, None) };
    crate::barriers::record_textures(&list.list, &[from_back]);
    b.written = now_ms();
    b.read = false;
}

/// Reads the latest copy once it has settled (any thread): the home
/// screen's cursor, a clean picture, and a test's flat picture asked for.
pub fn poll_readback() {
    let px = {
        let mut back = BACK.lock().unwrap_or_else(|e| e.into_inner());
        let Some(b) = back.as_mut() else { return };
        if b.read || now_ms() < b.written + SETTLE_MS {
            return;
        }
        b.read = true;
        let f = b.footprint.Footprint;
        let mut data = std::ptr::null_mut();
        // SAFETY: a readback buffer whose copy has run (settled); mapped
        // for reading its rows.
        if unsafe { b.buffer.Map(0, None, Some(&mut data)) }.is_err() {
            return;
        }
        let (w, h, pitch) = (f.Width, f.Height, f.RowPitch as usize);
        // SAFETY: the mapping holds `pitch` bytes for each row.
        let bytes = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), pitch * h as usize) };
        let mut px = Vec::with_capacity((w * h) as usize);
        for y in 0..h as usize {
            for x in 0..w as usize {
                let o = y * pitch + x * 4;
                px.push([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]);
            }
        }
        // SAFETY: mapped above.
        unsafe { b.buffer.Unmap(0, None) };
        (w, h, px, b.written)
    };
    let (w, h, px, written) = px;
    let slot = ring_slot(&px, w, h);
    let was = CURSOR.swap(slot.map_or(0, |s| s + 1), Ordering::Relaxed);
    CURSOR_MS.store(now_ms(), Ordering::Relaxed);
    if was != slot.map_or(0, |s| s + 1) {
        tracing::info!("phone screen: the home screen's cursor on slot {slot:?} (ring whites {:?})", ring_whites(&px, w, h));
    }
    let mut dump = DUMP.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((name, asked)) = dump.as_ref() {
        // A copy recorded after the copying window: the screen as finished.
        if written >= asked + DUMP_COPY_MS {
            if let Some(dir) = std::env::var_os("LARP_CAPTURE") {
                write_png(&std::path::PathBuf::from(dir).join(format!("{name}.png")), w, h, &px);
                tracing::info!("phone screen: {name}.png saved (the screen as the title drew it); ring whites {:?}; {} finishes so far", ring_whites(&px, w, h), FINISHED.load(Ordering::Relaxed));
            }
            *dump = None;
            DUMP_WANTED.store(false, Ordering::Release);
        }
    }
    drop(dump);
    // The latest picture of the home screen (a ring in it is painted over
    // where it matters, page.rs `draw_on`). Only while the icon shows
    // there: an app's screen is not the home screen.
    let home = PAGE.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|p| p.home_icon);
    if home && SHOWN.load(Ordering::Acquire) {
        *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some((w, h, px, slot.unwrap_or(0)));
    }
}

/// Whether the home screen's cursor is read (`LARP_SHOP_PHONE_CURSOR=1`:
/// the icon chosen with the d-pad; off by default until it is proven).
pub fn cursor_reading() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_SHOP_PHONE_CURSOR").as_deref() == Ok("1"))
}

/// The last clean picture of the home screen with its label strip made
/// wallpaper again (each row blended between the strip's two sides).
fn home_base(w: u32, h: u32) -> Option<Vec<[u8; 4]>> {
    let last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let (lw, lh, px, _) = last.as_ref()?;
    if (*lw, *lh) != (w, h) {
        return None;
    }
    let mut base = px.clone();
    let s = w as f32 / 512.0;
    let [x0, y0, x1, y1] = page::LABEL_BOX.map(|v| (v as f32 * s) as u32);
    let (x0, x1) = (x0.saturating_sub(1), (x1 + 1).min(w - 1));
    for y in y0..y1.min(h) {
        let (a, z) = (px[(y * w + x0) as usize], px[(y * w + x1) as usize]);
        for x in x0..=x1 {
            let t = (x - x0) as f32 / (x1 - x0).max(1) as f32;
            let mix = |i: usize| (f32::from(a[i]) * (1.0 - t) + f32::from(z[i]) * t).round() as u8;
            base[(y * w + x) as usize] = [mix(0), mix(1), mix(2), 255];
        }
    }
    Some(base)
}
