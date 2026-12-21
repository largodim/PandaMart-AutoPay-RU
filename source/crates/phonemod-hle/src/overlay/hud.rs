//! The panels on PengVIn's overlay, drawn anew each frame on its thread (see
//! the parent module). A panel or page is painted here once and given to the
//! host as one picture.

use std::sync::{Arc, Mutex};

use larp_gpu::phonescreen::{self as screen, Frame, text};

pub use larp_loader::pengvin::Overlay as Surface;

use super::{ALPHA, Band, CELL_H, CELL_W, DUMP, PAD, Panel, Tone, current, dump_bmp, generation, text_of};

/// What the picture on the host's side shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shown {
    Page(u64),
    Panel(u64),
}

struct Picture {
    canvas: u32,
    w: u32,
    h: u32,
    shown: Shown,
}

static PICTURE: Mutex<Option<Picture>> = Mutex::new(None);

enum Want {
    Page(Arc<Frame>),
    Panel(Panel, u64),
}

/// Puts `rgba` (opaque, w x h) in the picture, made again for another size.
fn give(s: &Surface, slot: &mut Option<Picture>, shown: Shown, w: u32, h: u32, rgba: &[[u8; 4]]) -> bool {
    if slot.as_ref().is_some_and(|p| (p.w, p.h) != (w, h)) {
        drop_picture(s, slot);
    }
    if slot.is_none() {
        let Some(canvas) = s.canvas_create(w, h) else { return false };
        *slot = Some(Picture { canvas, w, h, shown });
    }
    let Some(p) = slot.as_mut() else { return false };
    p.shown = shown;
    if !s.canvas_update(p.canvas, rgba.as_flattened(), w * 4) {
        drop_picture(s, slot);
        return false;
    }
    true
}

fn drop_picture(s: &Surface, slot: &mut Option<Picture>) {
    if let Some(p) = slot.take() {
        s.canvas_destroy(p.canvas);
    }
}

/// Draws what shows now: the shop's page in the middle, as tall as fits, or
/// a panel at the top left. A page the phone itself shows is not drawn here.
pub fn draw(s: &Surface) {
    let phone = crate::phonelayer::update();
    if s.width < 64.0 || s.height < 64.0 {
        return;
    }
    let want = match screen::window_frame(!phone) {
        Some(frame) => Some(Want::Page(frame)),
        None => {
            let n = generation();
            current().map(|p| Want::Panel(p, n))
        }
    };
    let mut slot = PICTURE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(want) = want else {
        drop_picture(s, &mut slot);
        return;
    };
    let now = match &want {
        Want::Page(f) => Shown::Page(f.number),
        Want::Panel(_, n) => Shown::Panel(*n),
    };
    if slot.as_ref().is_none_or(|p| p.shown != now) {
        let given = match &want {
            Want::Page(f) => {
                dump(512, 1024, &f.rgba, None);
                give(s, &mut slot, now, 512, 1024, &f.rgba)
            }
            Want::Panel(p, _) => {
                let (w, h, rgba) = render(p);
                dump(w, h, &rgba, Some(p));
                give(s, &mut slot, now, w, h, &rgba)
            }
        };
        if !given {
            return;
        }
    }
    let Some(p) = slot.as_ref() else { return };
    let (x, y, w, h, alpha) = match want {
        Want::Page(_) => {
            let h = s.height - 32.0;
            let w = h / 2.0;
            ((s.width - w) / 2.0, 16.0, w, h, 1.0)
        }
        // Laid out for a screen 1080 high.
        Want::Panel(..) => {
            let scale = (s.height / 1080.0).max(1.0);
            (32.0 * scale, 32.0 * scale, p.w as f32 * scale, p.h as f32 * scale, ALPHA as f32 / 255.0)
        }
    };
    if !s.canvas_draw(p.canvas, x, y, w, h, [1.0, 1.0, 1.0, alpha]) {
        drop_picture(s, &mut slot);
    }
}

fn color(tone: Tone) -> u32 {
    match tone {
        Tone::Heading => 0xffffff,
        Tone::Text => 0xdcdcdc,
        Tone::Value => 0x32c8c8, // the app's teal
        Tone::Dim => 0x969696,
        Tone::Now => 0xf0f0f0,
        Tone::Later => 0xf0c878,
        Tone::Rgb([r, g, b]) => u32::from_be_bytes([0, r, g, b]),
    }
}

/// Draws `panel` into opaque RGBA pixels: (width, height, pixels).
fn render(panel: &Panel) -> (u32, u32, Vec<[u8; 4]>) {
    let w = i32::from(panel.columns) * CELL_W + 2 * PAD;
    let h = panel.rows.len() as i32 * CELL_H + 2 * PAD;
    let mut picture = text::Surface::new(w, h);
    let mut fill = |x0: i32, y0: i32, x1: i32, y1: i32, rgb: u32| {
        let [_, r, g, b] = rgb.to_be_bytes();
        let bytes = picture.bytes();
        for y in y0..y1.min(h) {
            let row = &mut bytes[((y * w + x0) * 4) as usize..((y * w + x1) * 4) as usize];
            row.chunks_exact_mut(4).for_each(|p| p.copy_from_slice(&[b, g, r, 255]));
        }
    };
    fill(0, 0, w, h, 0x161a1e);
    for (r, row) in panel.rows.iter().enumerate() {
        let y = PAD + r as i32 * CELL_H;
        match row.band {
            Band::Selected => fill(PAD / 2, y, w - PAD / 2, y + CELL_H, 0x303a40),
            Band::Title => fill(PAD / 2, y, w - PAD / 2, y + CELL_H, 0x22282c),
            Band::Rule => fill(PAD / 2, y + CELL_H / 2, w - PAD / 2, y + CELL_H / 2 + 1, 0x404448),
            Band::Plain => {}
        }
    }
    let font = text::Font::new(CELL_H - 6, 400, "Consolas");
    for (r, row) in panel.rows.iter().enumerate() {
        for s in &row.spans {
            picture.text(&font, PAD + i32::from(s.column) * CELL_W, PAD + r as i32 * CELL_H + 3, color(s.tone), &s.text, [0, 0, w, h]);
        }
    }
    let rgba = picture.bytes().chunks_exact(4).map(|p| [p[2], p[1], p[0], 255]).collect();
    (w as u32, h as u32, rgba)
}

/// `PHONEMOD_PANEL_DUMP`: what is drawn, as files too (tests).
fn dump(w: u32, h: u32, rgba: &[[u8; 4]], panel: Option<&Panel>) {
    static COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let Some(folder) = DUMP.get() else { return };
    let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    let px: Vec<u32> = rgba.iter().map(|p| u32::from_le_bytes([p[2], p[1], p[0], 255])).collect();
    dump_bmp(&folder.to_string_lossy(), n, w as i32, h as i32, &px);
    tracing::info!("overlay: {n}: {}", panel.map_or_else(|| "a page".to_owned(), text_of));
}

#[test]
fn a_panel_has_its_size_and_its_text() {
    let row = |band, text: &str| super::Row { band, spans: vec![super::Span { column: 1, text: text.into(), tone: Tone::Heading }] };
    let (w, h, px) = render(&Panel { columns: 30, rows: vec![row(Band::Title, "Y   PandaMart"), row(Band::Rule, "")] });
    assert_eq!((w as i32, h as i32), (30 * CELL_W + 2 * PAD, 2 * CELL_H + 2 * PAD));
    assert_eq!(px.len(), (w * h) as usize);
    assert_eq!(px[0], [0x16, 0x1a, 0x1e, 255]);
    assert_eq!(text::available(), px.iter().any(|p| p[0] > 0xc0));
}
