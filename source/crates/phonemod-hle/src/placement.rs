//! Compact right-hand furniture prompts for the DLL. The host translates
//! keyboard input to the same button samples as a pad, so show both glyphs
//! without inspecting raw key state or changing input focus.
use super::*;
use windows_sys::Win32::Graphics::Gdi::{
    CreateSolidBrush, DT_CENTER, DT_END_ELLIPSIS, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER,
    DT_WORDBREAK, DrawTextW, FillRect, GdiFlush, HDC,
};

pub(super) fn width(game: &RECT) -> i32 {
    ((game.bottom - game.top) * 400 / 1080)
        .min((game.right - game.left) / 3)
        .clamp(220, 650)
}

const WHITE: u32 = 0xf9f9fc;
const PINK: u32 = 0xff82ad;
const GREEN: u32 = 0x6ce5a9;
const INK: u32 = 0x161620;
const MUTED: u32 = 0xd5d5df;

fn bgr(rgb: u32) -> u32 {
    (rgb & 0xff00) | ((rgb & 255) << 16) | (rgb >> 16)
}

struct Canvas {
    dc: HDC,
    width: i32,
}

impl Canvas {
    fn scale(&self, n: i32) -> i32 {
        (n * self.width + 200) / 400
    }
    fn area(&self, a: [i32; 4]) -> RECT {
        let [left, top, right, bottom] = a.map(|n| self.scale(n));
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }
    fn fill(&self, a: [i32; 4], rgb: u32) {
        unsafe {
            let brush = CreateSolidBrush(bgr(rgb));
            if !brush.is_null() {
                FillRect(self.dc, &self.area(a), brush);
                DeleteObject(brush);
            }
        }
    }
    fn text(&self, a: [i32; 4], text: &str, size: i32, rgb: u32, align: u32) {
        let mut area = self.area(a);
        let flags = if align == DT_WORDBREAK {
            DT_WORDBREAK
        } else {
            align | DT_VCENTER | DT_SINGLELINE
        };
        let face = wide(if size >= 20 {
            "Bahnschrift Condensed"
        } else {
            "Segoe UI"
        });
        let letters = wide(text);
        unsafe {
            let font = CreateFontW(
                -self.scale(size),
                0,
                0,
                0,
                if size >= 20 { 700 } else { 600 },
                0,
                0,
                0,
                1,
                0,
                0,
                4,
                0,
                face.as_ptr(),
            );
            let old = SelectObject(self.dc, font);
            SetTextColor(self.dc, bgr(rgb));
            DrawTextW(
                self.dc,
                letters.as_ptr(),
                -1,
                &mut area,
                flags | DT_NOPREFIX | DT_END_ELLIPSIS,
            );
            SelectObject(self.dc, old);
            DeleteObject(font);
        }
    }
    fn draw(&self, hud: &EditorHud, height: i32) {
        let accent = if hud.valid { GREEN } else { PINK };
        self.fill([0, 0, 400, height], INK);
        self.fill([0, 0, 400, 68], 0x232331);
        self.fill([0, 0, 5, 68], PINK);
        let (name, right) = hud
            .title
            .split_once("  |  ")
            .or_else(|| {
                hud.title
                    .split_once("  $")
                    .map(|(left, _)| (left, hud.title[left.len()..].trim()))
            })
            .unwrap_or((&hud.title, ""));
        self.text([20, 5, 213, 30], "PANDAKEA", 20, PINK, 0);
        self.text([216, 4, 382, 32], right, 18, WHITE, DT_RIGHT);
        self.text([19, 28, 383, 65], &name.to_uppercase(), 28, WHITE, 0);
        let detail = hud
            .detail
            .replace(" deg", "°")
            .replace("   |   ", "    ·    ")
            .replace("  |  ", "   ·   ");
        let (info, status) = detail
            .strip_suffix("   ·   Ready")
            .map_or((detail.as_str(), ""), |info| (info, "READY"));
        if status.is_empty() {
            self.text(
                [19, 76, 381, 124],
                info,
                17,
                if hud.valid { MUTED } else { PINK },
                DT_WORDBREAK,
            );
        } else {
            self.text([19, 69, 295, 117], info, 17, MUTED, 0);
            self.text([295, 69, 381, 117], status, 20, accent, DT_RIGHT);
        }
        self.fill([19, 123, 381, 125], 0x555563);
        for (i, &(pad, key, action)) in hud.prompts.iter().enumerate() {
            let y = 131 + i as i32 * 35;
            let confirm = pad == "A";
            let pad_color = match pad {
                "A" => accent,
                "B" => PINK,
                "Y" => 0xffd776,
                "X" => 0x87cbff,
                _ => WHITE,
            };
            self.text(
                [19, y, 169, y + 34],
                &action.to_uppercase(),
                21,
                if confirm { accent } else { WHITE },
                0,
            );
            // Controller on the left, keyboard on the right.
            self.fill([173, y + 3, 272, y + 31], 0x373742);
            self.text([173, y + 2, 272, y + 31], pad, 16, pad_color, DT_CENTER);
            self.fill([281, y + 3, 381, y + 31], WHITE);
            self.text([281, y + 2, 381, y + 31], key, 16, INK, DT_CENTER);
        }
    }
}

pub(super) fn render(hud: &EditorHud, width: i32) -> (i32, i32, Vec<u32>) {
    let height = 141 + 35 * hud.prompts.len() as i32;
    let h = (height * width + 200) / 400;
    let mut pixels = vec![0u32; (width * h) as usize];
    // No screen DC or per-frame hooks. Called on the existing overlay
    // thread only when the displayed state or client dimensions change.
    unsafe {
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        if dc.is_null() {
            return (width, h, pixels);
        }
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        };
        let mut bits = std::ptr::null_mut();
        let dib = CreateDIBSection(
            dc,
            &info,
            DIB_RGB_COLORS,
            &mut bits,
            std::ptr::null_mut(),
            0,
        );
        if !dib.is_null() && !bits.is_null() {
            let old = SelectObject(dc, dib);
            SetBkMode(dc, TRANSPARENT as i32);
            Canvas { dc, width }.draw(hud, height);
            GdiFlush();
            std::ptr::copy_nonoverlapping(bits.cast::<u32>(), pixels.as_mut_ptr(), pixels.len());
            SelectObject(dc, old);
        }
        if !dib.is_null() {
            DeleteObject(dib);
        }
        DeleteDC(dc);
    }
    for pixel in &mut pixels {
        let b = *pixel & 255;
        let g = (*pixel >> 8) & 255;
        let r = (*pixel >> 16) & 255;
        let a = if r.max(g).max(b) > 105 { 255 } else { 218 };
        *pixel = (a << 24) | ((r * a / 255) << 16) | ((g * a / 255) << 8) | (b * a / 255);
    }
    (width, h, pixels)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn editor_fits_inside_the_right_third_and_has_legible_prompts() {
        let hud = EditorHud {
            title: "Walnut console  $1,250".into(),
            detail: "Grid 25 cm / 15 deg  |  90 deg  |  Ready".into(),
            valid: true,
            prompts: &[
                ("LS", "WASD", "Move"),
                ("RS", "Mouse", "Look"),
                ("LB / RB", "Tab / Q", "Rotate"),
                ("D-Pad L/R", "← →", "Turn 15°"),
                ("D-Pad U/D", "↑ ↓", "Height"),
                ("X", "X", "On floor"),
                ("LS Click", "Ctrl", "Snap grid"),
                ("A", "Enter", "Buy & place"),
                ("B", "Backspace", "Cancel"),
            ],
        };
        for y in [720, 1080, 1440] {
            let game = RECT {
                left: 0,
                top: 0,
                right: y * 16 / 9,
                bottom: y,
            };
            let (w, h, px) = render(&hud, width(&game));
            assert!(w <= game.right / 3 && h < y / 2);
            assert!(px.iter().any(|p| p & 0xffffff == PINK));
            assert!(px.iter().any(|p| p & 0xffffff == GREEN));
            assert!(px.iter().any(|p| p & 0xffffff == WHITE));
            if let Ok(dir) = std::env::var("PANDAMART_HUD_PREVIEW") {
                dump_bmp(&dir, y as u64, w, h, &px);
                let blocked = EditorHud {
                    valid: false,
                    detail: "Free  |  90 deg  |  Move away from the doorway".into(),
                    ..hud.clone()
                };
                let (w, h, px) = render(&blocked, w);
                dump_bmp(&dir, (y + 1) as u64, w, h, &px);
            }
        }
    }
}
