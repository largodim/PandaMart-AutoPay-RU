//! The shop page and its one-line hints, drawn by the DLL in a window of its
//! own over the game's (a layered, topmost, click-through window; GDI text).
//! larp draws the same panels inside its D3D12 layer (larp-gpu overlay); a
//! mods-folder DLL has no such layer, and a window needs none.
//!
//! The panel is laid out in character columns, as larp's is. With
//! `PHONEMOD_PANEL_DUMP=<folder>` every panel drawn is also written there as
//! a .bmp, and its text goes to the log, so a test can check what showed.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

#[cfg(windows)]
mod window;
#[cfg(windows)]
pub use window::render_cells;
#[cfg(windows)]
pub(crate) use window::start;
#[cfg(target_os = "linux")]
mod hud;
#[cfg(target_os = "linux")]
pub use hud::{Surface, draw};

// The PengVIn host draws every frame.
#[cfg(target_os = "linux")]
pub(crate) fn start() {}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Band {
    Title,
    Plain,
    Selected,
    Rule,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tone {
    Heading,
    Text,
    Value,
    Dim,
    Now,
    Later,
    Rgb([u8; 3]),
}

#[derive(Clone, Debug)]
pub struct Span {
    pub column: u16,
    pub text: String,
    pub tone: Tone,
}

#[derive(Clone, Debug)]
pub struct Row {
    pub band: Band,
    pub spans: Vec<Span>,
}

#[derive(Clone, Debug)]
pub struct Panel {
    pub columns: u16,
    pub rows: Vec<Row>,
}

use crate::settings::shop::furniture::EditorHud;

#[derive(Clone)]
enum Content {
    Panel(Panel),
    Editor(EditorHud),
}

static WANT: Mutex<Option<Content>> = Mutex::new(None);
static GENERATION: AtomicU64 = AtomicU64::new(0);
static DUMP: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

/// Every panel drawn from now on is also written into `folder` (tests).
pub fn dump_to(folder: std::path::PathBuf) {
    let _ = DUMP.set(folder);
}

/// `panel` is shown from now on (the window thread draws it within 30 ms).
pub fn show(panel: Panel) {
    *WANT.lock().unwrap_or_else(|e| e.into_inner()) = Some(Content::Panel(panel));
    GENERATION.fetch_add(1, Ordering::Release);
    start();
}

pub(crate) fn show_editor(hud: EditorHud) {
    let mut want = WANT.lock().unwrap_or_else(|e| e.into_inner());
    if matches!(want.as_ref(), Some(Content::Editor(old)) if old == &hud) {
        return;
    }
    *want = Some(Content::Editor(hud));
    drop(want);
    GENERATION.fetch_add(1, Ordering::Release);
    start();
}

pub fn hide() {
    *WANT.lock().unwrap_or_else(|e| e.into_inner()) = None;
    GENERATION.fetch_add(1, Ordering::Release);
}

const CELL_W: i32 = 11;
const CELL_H: i32 = 24;
const PAD: i32 = 12;
/// The panel's opacity: the game shows a little through it.
const ALPHA: u32 = 0xe0;

/// The panel showing now, if any (the phone screen draws it too).
pub fn current() -> Option<Panel> {
    match &*WANT.lock().unwrap_or_else(|e| e.into_inner()) {
        Some(Content::Panel(p)) => Some(p.clone()),
        #[cfg(target_os = "linux")]
        Some(Content::Editor(hud)) => Some(editor_panel(hud)),
        _ => None,
    }
}

// PengVIn uses the same live editor state as the Windows placement window.
#[cfg(target_os = "linux")]
fn editor_panel(hud: &EditorHud) -> Panel {
    let row = |band, tone, text| Row { band, spans: vec![Span { column: 0, text, tone }] };
    let mut rows = vec![
        row(Band::Title, Tone::Heading, hud.title.clone()),
        row(Band::Plain, if hud.valid { Tone::Value } else { Tone::Later }, hud.detail.clone()),
    ];
    for &(pad, key, action) in hud.prompts {
        rows.push(row(Band::Plain, Tone::Text, format!("{pad} / {key}   {action}")));
    }
    let width = rows.iter().map(|r| r.spans[0].text.chars().count()).max().unwrap_or(0);
    Panel { columns: width.clamp(24, 72) as u16, rows }
}

/// A change counter: a new value means a new panel.
pub fn generation() -> u64 {
    GENERATION.load(Ordering::Acquire)
}

fn text_of(panel: &Panel) -> String {
    panel
        .rows
        .iter()
        .map(|r| {
            let mut line = String::new();
            for s in &r.spans {
                while line.chars().count() < s.column as usize {
                    line.push(' ');
                }
                line.push_str(&s.text);
            }
            line
        })
        .collect::<Vec<_>>()
        .join(" | ")
}

fn dump_bmp(folder: &str, n: u64, w: i32, h: i32, px: &[u32]) {
    let mut out = Vec::with_capacity(54 + px.len() * 4);
    let size = 54 + px.len() as u32 * 4;
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&w.to_le_bytes());
    out.extend_from_slice(&(-h).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&[0; 24]);
    for p in px {
        out.extend_from_slice(&p.to_le_bytes());
    }
    let _ = std::fs::create_dir_all(folder);
    let _ = std::fs::write(std::path::Path::new(folder).join(format!("panel-{n:04}.bmp")), out);
}
