//! The picture a page is drawn into and the text on it, on Linux: the
//! system's own fonts drawn by ab_glyph, under the names larp-gpu's GDI
//! version has (crates\larp-gpu\src\phonescreen\text.rs).
//!
//! The pages name Windows faces. Without them the nearest common face is
//! taken; `PHONEMOD_FONT_SANS` and `PHONEMOD_FONT_SERIF` name a font file.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use ab_glyph::{Font as _, FontVec, PxScale, ScaleFont as _, point};

/// Font files by kind, the first one present is taken.
const SANS: &[&str] = &["segoeui", "NotoSans-Regular", "OpenSans-Regular", "Inter-Regular", "LiberationSans-Regular", "Arimo-Regular", "Roboto-Regular", "Ubuntu-R", "DejaVuSans"];
const BOLD: &[&str] = &["segoeuib", "NotoSans-Bold", "OpenSans-Bold", "Inter-Bold", "LiberationSans-Bold", "Arimo-Bold", "Roboto-Bold", "Ubuntu-B", "DejaVuSans-Bold"];
const SERIF: &[&str] = &["georgia", "Gelasio-Regular", "NotoSerif-Regular", "LiberationSerif-Regular", "Tinos-Regular", "DejaVuSerif", "FreeSerif"];
const MONO: &[&str] = &["consola", "NotoSansMono-Regular", "LiberationMono-Regular", "JetBrainsMono-Regular", "Cousine-Regular", "DejaVuSansMono"];
/// Looked through for a character the chosen face does not have.
const SYMBOLS: &[&str] = &["seguisym", "NotoSansSymbols2-Regular", "NotoSansSymbols-Regular", "DejaVuSans", "NotoSansMath-Regular"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Sans,
    Bold,
    Serif,
    Mono,
}

struct Faces {
    sans: Option<FontVec>,
    bold: Option<FontVec>,
    serif: Option<FontVec>,
    mono: Option<FontVec>,
    symbols: Vec<FontVec>,
}

fn folders() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        out.push(std::env::var_os("XDG_DATA_HOME").map_or_else(|| home.join(".local/share"), PathBuf::from).join("fonts"));
        out.push(home.join(".fonts"));
    }
    out.extend(["/usr/local/share/fonts", "/usr/share/fonts", "/run/host/fonts", "/run/current-system/sw/share/X11/fonts"].map(PathBuf::from));
    out
}

/// Every .ttf and .otf under `dir`, by its name in lower case without the
/// extension; a name seen first stays.
fn walk(dir: &Path, depth: u32, all: &mut HashMap<String, PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for path in entries.flatten().map(|e| e.path()) {
        if path.is_dir() {
            if depth > 0 {
                walk(&path, depth - 1, all);
            }
        } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("ttf") || e.eq_ignore_ascii_case("otf"))
            && let Some(stem) = path.file_stem()
        {
            all.entry(stem.to_string_lossy().to_lowercase()).or_insert(path);
        }
    }
}

fn open(path: &Path) -> Option<FontVec> {
    FontVec::try_from_vec(std::fs::read(path).ok()?).ok()
}

fn faces() -> &'static Faces {
    static FACES: OnceLock<Faces> = OnceLock::new();
    FACES.get_or_init(|| {
        let mut all = HashMap::new();
        for dir in folders() {
            walk(&dir, 6, &mut all);
        }
        let first = |names: &[&str]| names.iter().find_map(|n| all.get(&n.to_lowercase()).and_then(|p| open(p)));
        // Without any of the faces above: the first font in name order.
        let any = || {
            let mut names: Vec<_> = all.iter().collect();
            names.sort();
            names.into_iter().find_map(|(_, p)| open(p).filter(|f| f.glyph_id('a').0 != 0))
        };
        Faces {
            sans: first(SANS).or_else(any),
            bold: first(BOLD),
            serif: first(SERIF),
            mono: first(MONO),
            symbols: SYMBOLS.iter().filter_map(|n| all.get(&n.to_lowercase()).and_then(|p| open(p))).collect(),
        }
    })
}

/// Whether any font was found: without one the pages have no text.
pub fn available() -> bool {
    faces().sans.is_some()
}

/// A face at a size.
pub struct Font {
    kind: Kind,
    px: f32,
}

impl Font {
    /// `px` is the height of the em square.
    pub fn new(px: i32, weight: i32, face: &str) -> Font {
        let kind = match face {
            "Georgia" => Kind::Serif,
            "Consolas" => Kind::Mono,
            _ if weight >= 600 => Kind::Bold,
            _ => Kind::Sans,
        };
        Font { kind, px: px.max(1) as f32 }
    }

    /// Where the base line is under the text's top: the Windows face's own
    /// ascent, so a line sits where the page was laid out for it.
    fn base(&self) -> f32 {
        self.px * if self.kind == Kind::Serif { 0.917 } else if self.kind == Kind::Mono { 0.91 } else { 1.079 }
    }

    fn face(&self) -> Option<&'static FontVec> {
        let f = faces();
        match self.kind {
            Kind::Sans => None,
            Kind::Bold => f.bold.as_ref(),
            Kind::Serif => f.serif.as_ref(),
            Kind::Mono => f.mono.as_ref(),
        }
        .or(f.sans.as_ref())
    }

    /// The text's glyphs: the face each is from, its id and its x.
    fn layout(&self, text: &str) -> (Vec<(&'static FontVec, ab_glyph::GlyphId, f32)>, f32) {
        let (mut out, mut x) = (Vec::new(), 0f32);
        let Some(main) = self.face() else { return (out, x) };
        let mut last: Option<(&'static FontVec, ab_glyph::GlyphId)> = None;
        for c in text.chars() {
            let font = if main.glyph_id(c).0 != 0 { main } else { faces().symbols.iter().find(|f| f.glyph_id(c).0 != 0).unwrap_or(main) };
            let id = font.glyph_id(c);
            let scaled = font.as_scaled(scale(font, self.px));
            if let Some((before, left)) = last
                && std::ptr::eq(before, font)
            {
                x += scaled.kern(left, id);
            }
            out.push((font, id, x));
            x += scaled.h_advance(id);
            last = Some((font, id));
        }
        (out, x)
    }
}

/// ab_glyph's scale (ascent to descent) for an em square of `px`.
fn scale(font: &FontVec, px: f32) -> PxScale {
    PxScale::from(px * font.height_unscaled() / font.units_per_em().unwrap_or(1000.0))
}

/// A 32-bit BGRA picture, top-down.
pub struct Surface {
    w: i32,
    h: i32,
    bits: Vec<u8>,
}

impl Surface {
    pub fn new(w: i32, h: i32) -> Surface {
        Surface { w, h, bits: vec![0; (w.max(0) * h.max(0) * 4) as usize] }
    }

    /// The BGRA bytes, row by row.
    pub fn bytes(&mut self) -> &mut [u8] {
        &mut self.bits
    }

    pub fn flush(&mut self) {}

    /// The width of `text` in pixels.
    pub fn measure(&self, font: &Font, text: &str) -> i32 {
        font.layout(text).1.ceil() as i32
    }

    /// `text` (0xRRGGBB) with its top left at (x, y), cut to `clip`
    /// (left, top, right, bottom).
    pub fn text(&mut self, font: &Font, x: i32, y: i32, rgb: u32, text: &str, clip: [i32; 4]) {
        let [left, top, right, bottom] = [clip[0].max(0), clip[1].max(0), clip[2].min(self.w), clip[3].min(self.h)];
        let base = y as f32 + font.base();
        let ink = [(rgb & 0xff) as f32, (rgb >> 8 & 0xff) as f32, (rgb >> 16 & 0xff) as f32];
        for (face, id, at) in font.layout(text).0 {
            let glyph = id.with_scale_and_position(scale(face, font.px), point(x as f32 + at, base.round()));
            let Some(outline) = face.outline_glyph(glyph) else { continue };
            let from = outline.px_bounds().min;
            outline.draw(|gx, gy, cover| {
                let (px, py) = (from.x as i32 + gx as i32, from.y as i32 + gy as i32);
                if px < left || px >= right || py < top || py >= bottom {
                    return;
                }
                let i = ((py * self.w + px) * 4) as usize;
                let c = cover.clamp(0.0, 1.0);
                for k in 0..3 {
                    self.bits[i + k] = (f32::from(self.bits[i + k]) * (1.0 - c) + ink[k] * c).round() as u8;
                }
                self.bits[i + 3] = 255;
            });
        }
    }
}
