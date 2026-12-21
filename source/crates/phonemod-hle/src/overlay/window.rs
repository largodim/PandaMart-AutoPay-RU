//! The panels in a window of the DLL's own (see the parent module).

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, ClientToScreen, CreateCompatibleDC,
    CreateDIBSection, CreateFontW, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject, SetBkMode,
    SetTextColor, TRANSPARENT, TextOutW,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, EnumWindows, GetClientRect, GetWindowThreadProcessId, IsWindowVisible,
    GWLP_HWNDPARENT, MSG, PM_REMOVE, PeekMessageW, PostMessageW, RegisterClassW, SW_HIDE, SetWindowLongPtrW, SW_SHOWNOACTIVATE, ShowWindow, TranslateMessage, ULW_ALPHA,
    UpdateLayeredWindow, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
    WS_POPUP,
};

use super::{ALPHA, Band, Content, CELL_H, CELL_W, DUMP, GENERATION, PAD, Panel, Tone, WANT, dump_bmp, text_of};

#[path = "../placement.rs"]
mod placement;
use super::EditorHud;

static STARTED: AtomicBool = AtomicBool::new(false);

pub(crate) fn start() {
    if STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    let _ = std::thread::Builder::new().name("phonemod overlay".into()).spawn(window_thread);
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// The game's window, once found (the panel is owned by it).
static GAME: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    const WM_CLOSE: u32 = 0x0010;
    const WM_SYSCOMMAND: u32 = 0x0112;
    const SC_CLOSE: usize = 0xF060;
    // A close meant for the game that reached the panel (run 402: a tool took
    // the topmost panel for the process's main window) goes on to the game,
    // and the panel stays.
    if msg == WM_CLOSE || (msg == WM_SYSCOMMAND && w & 0xfff0 == SC_CLOSE) {
        let game = GAME.load(Ordering::Relaxed);
        if game != 0 {
            // SAFETY: posting a close to the game's own window.
            unsafe { PostMessageW(game as HWND, WM_SYSCOMMAND, SC_CLOSE, 0) };
        }
        return 0;
    }
    // SAFETY: the default handling of our own window's messages.
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

/// The largest visible top-level window of this process other than `ours`:
/// the game's. Its client area on the screen.
fn game_rect(ours: HWND) -> Option<RECT> {
    struct Find {
        ours: HWND,
        best: Option<(i64, HWND)>,
    }
    unsafe extern "system" fn each(hwnd: HWND, data: LPARAM) -> i32 {
        // SAFETY: `data` is the `Find` passed below.
        let f = unsafe { &mut *(data as *mut Find) };
        let mut pid = 0u32;
        // SAFETY: plain window queries.
        unsafe {
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == GetCurrentProcessId() && hwnd != f.ours && IsWindowVisible(hwnd) != 0 {
                let mut r: RECT = std::mem::zeroed();
                GetClientRect(hwnd, &mut r);
                let area = i64::from(r.right - r.left) * i64::from(r.bottom - r.top);
                if f.best.is_none_or(|(a, _)| area > a) {
                    f.best = Some((area, hwnd));
                }
            }
        }
        1
    }
    let mut f = Find { ours, best: None };
    // SAFETY: the callback only reads windows; `f` outlives the call.
    unsafe { EnumWindows(Some(each), &mut f as *mut Find as LPARAM) };
    let (_, hwnd) = f.best?;
    // Owned by the game's window: never taken for the process's main window
    // (an owned window is not), and kept above the game.
    if GAME.swap(hwnd as usize, Ordering::Relaxed) != hwnd as usize {
        // SAFETY: setting our own window's owner.
        unsafe { SetWindowLongPtrW(ours, GWLP_HWNDPARENT, hwnd as isize) };
    }
    let mut r: RECT = unsafe { std::mem::zeroed() };
    let mut p = POINT { x: 0, y: 0 };
    // SAFETY: plain window queries.
    unsafe {
        GetClientRect(hwnd, &mut r);
        ClientToScreen(hwnd, &mut p);
    }
    Some(RECT { left: p.x, top: p.y, right: p.x + r.right, bottom: p.y + r.bottom })
}

fn color(tone: Tone) -> u32 {
    // COLORREF is 0x00BBGGRR.
    match tone {
        Tone::Heading => 0x00ff_ffff,
        Tone::Text => 0x00dc_dcdc,
        Tone::Value => 0x00c8_c832, // the app's teal
        Tone::Dim => 0x0096_9696,
        Tone::Now => 0x00f0_f0f0,
        Tone::Later => 0x0078_c8f0,
        Tone::Rgb([r, g, b]) => u32::from_le_bytes([r, g, b, 0]),
    }
}

/// Draws `panel` into premultiplied BGRA pixels: (width, height, pixels).
fn render(panel: &Panel) -> (i32, i32, Vec<u32>) {
    render_cells(panel, CELL_W, CELL_H)
}

/// `render` at another character cell size (the phone's screen is 512 wide).
pub fn render_cells(panel: &Panel, cell_w: i32, cell_h: i32) -> (i32, i32, Vec<u32>) {
    let w = i32::from(panel.columns) * cell_w + 2 * PAD;
    let h = panel.rows.len() as i32 * cell_h + 2 * PAD;
    let mut pixels = vec![0u32; (w * h) as usize];
    // SAFETY: GDI on a memory DC and a DIB of our own, freed below.
    unsafe {
        let screen = GetDC(std::ptr::null_mut());
        let dc = CreateCompatibleDC(screen);
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let dib = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        let old_bmp = SelectObject(dc, dib);
        let px = std::slice::from_raw_parts_mut(bits as *mut u32, (w * h) as usize);
        // Background and bands (0x00RRGGBB in the DIB).
        px.fill(0x0016_1a1e);
        for (r, row) in panel.rows.iter().enumerate() {
            let y0 = PAD + r as i32 * cell_h;
            let fill = match row.band {
                Band::Selected => Some((0x0030_3a40, 0, cell_h)),
                Band::Title => Some((0x0022_282c, 0, cell_h)),
                Band::Rule => Some((0x0040_4448, cell_h / 2, cell_h / 2 + 1)),
                Band::Plain => None,
            };
            if let Some((c, from, to)) = fill {
                for y in (y0 + from)..(y0 + to).min(h) {
                    px[(y * w + PAD / 2) as usize..(y * w + w - PAD / 2) as usize].fill(c);
                }
            }
        }
        let face = wide("Consolas");
        let font = CreateFontW(-(cell_h - 6), 0, 0, 0, 400, 0, 0, 0, 0, 0, 0, 5, 0, face.as_ptr());
        let old_font = SelectObject(dc, font);
        SetBkMode(dc, TRANSPARENT as i32);
        for (r, row) in panel.rows.iter().enumerate() {
            for s in &row.spans {
                SetTextColor(dc, color(s.tone));
                let text: Vec<u16> = s.text.encode_utf16().collect();
                TextOutW(dc, PAD + i32::from(s.column) * cell_w, PAD + r as i32 * cell_h + 3, text.as_ptr(), text.len() as i32);
            }
        }
        pixels.copy_from_slice(px);
        SelectObject(dc, old_font);
        DeleteObject(font);
        SelectObject(dc, old_bmp);
        DeleteObject(dib);
        DeleteDC(dc);
        ReleaseDC(std::ptr::null_mut(), screen);
    }
    // GDI leaves alpha at 0: one opacity for the whole panel, premultiplied.
    for p in &mut pixels {
        let (r, g, b) = ((*p >> 16) & 0xff, (*p >> 8) & 0xff, *p & 0xff);
        *p = ALPHA << 24 | (r * ALPHA / 255) << 16 | (g * ALPHA / 255) << 8 | (b * ALPHA / 255);
    }
    (w, h, pixels)
}

fn window_thread() {
    let class = wide("phonemod-panel");
    // SAFETY: a window class and window of our own, used on this thread only.
    let hwnd = unsafe {
        let module = GetModuleHandleW(std::ptr::null());
        let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: module, lpszClassName: class.as_ptr(), ..std::mem::zeroed() };
        RegisterClassW(&wc);
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW,
            class.as_ptr(),
            class.as_ptr(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            module,
            std::ptr::null(),
        )
    };
    if hwnd.is_null() {
        tracing::warn!("overlay: no window could be made; the shop page is not drawn");
        return;
    }
    let dump = DUMP.get().map(|d| d.display().to_string());
    let (mut drawn, mut shown, mut dumped) = (u64::MAX, false, 0u64);
    let mut last: Option<(i32, i32, Vec<u32>)> = None;
    let mut ticks = 0u32;
    let mut last_page = None;
    loop {
        let mut msg: MSG = unsafe { std::mem::zeroed() };
        // SAFETY: our thread's message queue.
        while unsafe { PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) } != 0 {
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        let generation = GENERATION.load(Ordering::Acquire);
        let frame = larp_gpu::phonescreen::window_frame(std::env::var_os("PHONEMOD_WINDOW").is_some());
        let page_id = frame.as_ref().map(|f| f.number);
        let changed = page_id != last_page;
        last_page = page_id;
        ticks = ticks.wrapping_add(1);
        // Redraw on a change, and follow the game's window every half second.
        if changed || generation != drawn || (shown && ticks % 16 == 0) {
            if let Some(frame) = frame {
                if let Some(game) = game_rect(hwnd) {
                    let h = ((game.bottom - game.top - 32).min(1024) & !1).max(2);
                    let w = h / 2;
                    if changed || last.as_ref().is_none_or(|r| r.1 != h) {
                        let mut px = Vec::with_capacity((w * h) as usize);
                        for y in 0..h {
                            let row = (y * 1024 / h) * 512;
                            for x in 0..w {
                                let [r, g, b, _] = frame.rgba[(row + x * 512 / w) as usize];
                                px.push(u32::from_le_bytes([b, g, r, 255]));
                            }
                        }
                        if let Some(folder) = &dump {
                            dumped += 1;
                            dump_bmp(folder, dumped, w, h, &px);
                        }
                        last = Some((w, h, px));
                    }
                    if let Some((_, _, px)) = &last {
                        present(hwnd, game.left + (game.right - game.left - w)/2, game.top + (game.bottom - game.top - h)/2, w, h, px);
                        if !shown {
                            unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
                            shown = true;
                        }
                    }
                    drawn = generation;
                } else { last_page = None; }
                std::thread::sleep(Duration::from_millis(30));
                continue;
            }
            let panel = WANT.lock().unwrap_or_else(|e| e.into_inner()).clone();
            match panel {
                None => {
                    if shown {
                        // SAFETY: our window.
                        unsafe { ShowWindow(hwnd, SW_HIDE) };
                        shown = false;
                    }
                    last = None;
                }
                Some(p) => {
                    let game = game_rect(hwnd);
                    let editor = matches!(p, Content::Editor(_));
                    let width = game.as_ref().map(placement::width).unwrap_or(360);
                    let resized = editor && last.as_ref().is_some_and(|r| r.0 != width);
                    if changed || generation != drawn || last.is_none() || resized {
                        let r = match &p {
                            Content::Panel(panel) => render(panel),
                            Content::Editor(hud) => placement::render(hud, width),
                        };
                        if let Some(folder) = &dump {
                            dumped += 1;
                            dump_bmp(folder, dumped, r.0, r.1, &r.2);
                            match &p {
                                Content::Panel(panel) => tracing::info!("overlay: panel {dumped}: {}", text_of(panel)),
                                Content::Editor(hud) => tracing::info!("overlay: panel {dumped}: {} | {} | {:?}", hud.title, hud.detail, hud.prompts),
                            }
                        }
                        last = Some(r);
                    }
                    if let (Some((w, h, px)), Some(game)) = (&last, game) {
                        let (x,y) = if editor {
                            let margin = (width / 10).max(8);
                            ((game.right - w - margin).max(game.left), (game.bottom - h - margin).max(game.top))
                        } else {
                            (game.left + 32, game.top + 32)
                        };
                        present(hwnd, x, y, *w, *h, px);
                        if !shown {
                            // SAFETY: our window.
                            unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
                            shown = true;
                        }
                    }
                }
            }
            drawn = generation;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}

fn present(hwnd: HWND, x: i32, y: i32, w: i32, h: i32, px: &[u32]) {
    // SAFETY: GDI objects of our own, freed here; the window is ours.
    unsafe {
        let screen = GetDC(std::ptr::null_mut());
        let dc = CreateCompatibleDC(screen);
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let dib = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        if !dib.is_null() && !bits.is_null() {
            std::ptr::copy_nonoverlapping(px.as_ptr(), bits as *mut u32, px.len());
            let old = SelectObject(dc, dib);
            let at = POINT { x, y };
            let size = SIZE { cx: w, cy: h };
            let from = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            UpdateLayeredWindow(hwnd, screen, &at, &size, dc, &from, 0, &blend, ULW_ALPHA);
            SelectObject(dc, old);
            DeleteObject(dib);
        }
        DeleteDC(dc);
        ReleaseDC(std::ptr::null_mut(), screen);
    }
}
