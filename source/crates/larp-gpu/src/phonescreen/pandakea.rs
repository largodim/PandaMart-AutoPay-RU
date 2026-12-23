//! Pandakea's phone pages. All positions are logical phone units, using
//! the same texture and input as the other phone apps.
use super::{Canvas, Page, SANS, Showroom, Source, scaled_photo};

const NAVY: u32 = 0x092b54;
const BLUE: u32 = 0x0055b8;
const SUN: u32 = 0xffda36;
const WHITE: u32 = 0xffffff;
const MUTED: u32 = 0x52667a;
const PAPER: u32 = 0xf4f5f4;
const BLACK: &str = "Arial Black";

struct Shop<'a>(&'a mut Canvas);
impl Shop<'_> {
    fn block(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, color: u32) {
        let c = &mut self.0;
        c.round_rect(c.px(x), c.px(y), c.px(x + w), c.px(y + h), r * c.u, color);
    }

    fn print(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        size: f32,
        weight: i32,
        ink: u32,
        line: &str,
        align: u8,
    ) {
        let c = &mut self.0;
        c.text(
            c.px(x),
            c.px(y),
            size,
            weight,
            if weight >= 900 { BLACK } else { SANS },
            ink,
            line,
            c.px(w),
            align,
        )
    }

    fn art(&mut self, id: u16, x: f32, y: f32, w: f32, h: f32) {
        let c = &mut self.0;
        let (x0, y0, x1, y1) = (c.px(x), c.px(y), c.px(x + w), c.px(y + h));
        if let Some(photo) = scaled_photo(Source::Furniture(id), (x1 - x0) as u32, (y1 - y0) as u32)
        {
            c.paint_photo(&photo, x0, y0, x1, y1, c.u * 3.);
            return;
        }
        // Missing or damaged picture: show the box and the article number.
        self.block(x, y, w, h, 3., 0xe2ebf4);
        self.block(x + 0.21 * w, y + 0.2 * h, w * 0.58, h * 0.64, 1., 0xddac6e);
        self.block(x + 0.44 * w, y + 0.2 * h, w * 0.12, h * 0.64, 0., 0xf5cf94);
        self.block(x + 0.29 * w, y + 0.38 * h, w * 0.42, h * 0.30, 0., WHITE);
        self.print(
            x + 0.50 * w,
            y + 0.4 * h,
            w * 0.37,
            (h * 0.17).clamp(10., 25.),
            700,
            NAVY,
            &format!("#{:03}", id + 1),
            1,
        );
    }

    fn header(&mut self, p: &Page) {
        self.block(0., 0., 320., 67., 0., BLUE);
        self.block(13., 14., 141., 38., 19., SUN);
        self.print(83.5, 19., 130., 20., 900, BLUE, "PANDAKEA", 1);
        self.print(305., 10., 140., 11.5, 700, WHITE, "AVAILABLE", 2);
        self.print(
            305.,
            26.,
            142.,
            18.,
            700,
            WHITE,
            p.money.as_deref().unwrap_or("—"),
            2,
        );
    }

    fn list(&mut self, p: &Page, icons: &[u16], home: bool) {
        let at = p.chosen.unwrap_or(0);
        let height = if home { 52. } else { 83. };
        let visible = if home { 8 } else { 5 };
        let start = (at / visible) * visible;
        let end = (start + visible).min(p.rows.len());
        self.print(
            15.,
            76.,
            284.,
            13.5,
            600,
            BLUE,
            &format!("‹  {}", p.back_to.as_deref().unwrap_or("Back")),
            0,
        );
        self.print(15., 97., 223., 22., 800, NAVY, &p.title, 0);
        self.print(
            305.,
            104.,
            70.,
            13.,
            600,
            MUTED,
            p.kicker.as_deref().unwrap_or_default(),
            2,
        );
        for (index, row) in p.rows.iter().enumerate().take(end).skip(start) {
            let y = 137. + (index - start) as f32 * height;
            let active = at == index;
            let bg = if active { SUN } else { WHITE };
            let fg = if row.disabled { MUTED } else { NAVY };
            self.block(11., y, 298., height - 4., 4., bg);
            if home {
                if let Some(&kind) = icons.get(index) {
                    self.art(kind, 16., y + 5., 65., 38.);
                } else {
                    self.block(16., y + 5., 65., 38., 3., BLUE);
                    self.print(48., y + 6., 52., 23., 700, WHITE, "⌂", 1);
                }
                self.print(92., y + 11., 154., 17., 700, fg, &row.label, 0);
                self.print(
                    269.,
                    y + 13.,
                    31.,
                    14.,
                    600,
                    fg,
                    row.value.as_deref().unwrap_or(""),
                    2,
                );
            } else {
                if let Some(&kind) = icons.get(index) {
                    self.art(kind, 16., y + 6., 112., 67.);
                }
                self.print(
                    138.,
                    y + 6.,
                    150.,
                    13.,
                    800,
                    BLUE,
                    row.detail.as_deref().unwrap_or(""),
                    0,
                );
                self.print(138., y + 23., 145., 16., 600, fg, &row.label, 0);
                self.print(
                    138.,
                    y + 45.,
                    80.,
                    17.,
                    800,
                    NAVY,
                    row.value.as_deref().unwrap_or(""),
                    0,
                );
                self.print(
                    285.,
                    y + 49.,
                    65.,
                    11.,
                    600,
                    MUTED,
                    row.tag.as_deref().unwrap_or(""),
                    2,
                );
            }
            self.print(294., y + height * 0.5 - 19., 18., 22., 600, BLUE, "›", 1);
        }
        if end - start < visible {
            let y = 137. + (end - start) as f32 * height + 8.;
            self.block(11., y, 298., 63., 4., BLUE);
            self.print(24., y + 6., 270., 17., 800, SUN, "Assembly included.", 0);
            self.print(
                24.,
                y + 30.,
                270.,
                14.,
                500,
                WHITE,
                "Some rearranging required.",
                0,
            );
        }
        let total = p.rows.len().div_ceil(visible).max(1);
        self.print(
            15.,
            558.,
            199.,
            13.,
            600,
            BLUE,
            if total > 1 {
                "‹  Previous    ·    Next  ›"
            } else {
                "Choose a piece"
            },
            0,
        );
        self.print(
            304.,
            558.,
            81.,
            13.,
            700,
            NAVY,
            &format!("{} / {}", start / visible + 1, total),
            2,
        );
    }

    fn product(&mut self, p: &Page, id: u16) {
        self.print(
            15.,
            75.,
            200.,
            14.,
            600,
            BLUE,
            &format!("‹  {}", p.back_to.as_deref().unwrap_or("Back")),
            0,
        );
        self.print(
            305.,
            77.,
            83.,
            12.,
            600,
            MUTED,
            &format!("ART. {:03}", id + 1),
            2,
        );
        self.art(id, 11., 104., 298., 168.);
        self.print(
            14.,
            284.,
            195.,
            23.,
            900,
            NAVY,
            p.kicker.as_deref().unwrap_or(""),
            0,
        );
        self.print(14., 317., 200., 18., 600, NAVY, &p.title, 0);
        self.print(
            14.,
            348.,
            292.,
            14.,
            500,
            MUTED,
            p.notice.as_deref().unwrap_or(""),
            0,
        );
        let Some(n) = p.rows.len().checked_sub(2) else {
            return;
        };
        let price = &p.rows[n];
        self.block(214., 286., 94., 43., 2., SUN);
        self.print(
            261.,
            294.,
            86.,
            19.,
            900,
            NAVY,
            price.value.as_deref().unwrap_or(""),
            1,
        );
        self.block(14., 380., 292., 1., 0., 0xcfd9df);
        self.print(14., 390., 292., 14., 600, NAVY, &p.rows[n + 1].label, 0);
        self.print(
            14.,
            414.,
            292.,
            14.,
            500,
            MUTED,
            price.detail.as_deref().unwrap_or(""),
            0,
        );
        for (i, row) in p.rows.iter().take(n).enumerate() {
            let on = Some(i) == p.chosen;
            let y = 454. + i as f32 * 57.;
            let fg = if on { WHITE } else { BLUE };
            self.block(12., y, 296., 50., 25., if on { BLUE } else { 0xdfe8f2 });
            self.print(29., y + 12., 170., 17., 700, fg, &row.label, 0);
            self.print(
                292.,
                y + 14.,
                90.,
                15.,
                700,
                if on { SUN } else { NAVY },
                row.value.as_deref().unwrap_or("›"),
                2,
            );
        }
    }
}

pub(super) fn paint(canvas: &mut Canvas, p: &Page, view: &Showroom) {
    let mut s = Shop(canvas);
    s.block(0., 0., 320., 640., 0., PAPER);
    s.header(p);
    match view {
        Showroom::Departments(icons) => s.list(p, icons, true),
        Showroom::Products(icons) => s.list(p, icons, false),
        Showroom::Item(id) => s.product(p, *id),
    }
    s.block(0., 587., 320., 53., 0., NAVY);
    s.print(
        160.,
        601.,
        295.,
        14.,
        600,
        WHITE,
        p.footer.as_deref().unwrap_or(""),
        1,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn external_gallery_decodes_by_id() {
        let Some(dir) = std::env::var_os("PANDAMART_TEST_CATALOG") else { return };
        let dir = std::path::Path::new(&dir);
        for id in 0..662 {
            assert!(super::super::furniture_photo(dir, id).is_some(), "photo {id}");
        }
        assert!(super::super::furniture_photo(dir, 9999).is_none());
    }

    #[test]
    fn all_packaged_photos_decode() {
        let photos = super::super::super::FURNITURE_PHOTOS;
        if photos.is_empty() {
            return;
        }
        assert!((108..=1024).contains(&photos.len()));
        for (kind, _) in photos.iter().enumerate() {
            assert!(
                scaled_photo(Source::Furniture(kind as u16), 105, 61).is_some(),
                "photo {kind}"
            );
        }
    }
}
