//! The picture a page is drawn into and the text on it, by GDI (grey-scale
//! smoothing). phonemod-gpu has the same two types for Linux.

use windows::Win32::Foundation::{COLORREF, RECT, SIZE};
use windows::Win32::Graphics::Gdi::*;
use windows::core::PCWSTR;

/// A GDI font, deleted when dropped.
pub(super) struct Font(HFONT);

impl Font {
    /// `px` is the height of the em square.
    pub(super) fn new(px: i32, weight: i32, face: &str) -> Font {
        let name: Vec<u16> = face.encode_utf16().chain([0]).collect();
        // SAFETY: a plain font creation; the name lives through the call.
        Font(unsafe {
            CreateFontW(
                -px,
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_TT_ONLY_PRECIS,
                CLIP_DEFAULT_PRECIS,
                ANTIALIASED_QUALITY,
                0,
                PCWSTR(name.as_ptr()),
            )
        })
    }
}

impl Drop for Font {
    fn drop(&mut self) {
        // SAFETY: our font, selected into no DC outside a call below.
        unsafe {
            let _ = DeleteObject(self.0.into());
        }
    }
}

/// A GDI memory picture: 32-bit BGRA, top-down.
pub(super) struct Surface {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    len: usize,
}

impl Surface {
    pub(super) fn new(w: i32, h: i32) -> Surface {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        // SAFETY: plain GDI object creation; the bits live as long as the
        // bitmap, which `Drop` deletes after the DC lets go of it.
        unsafe {
            let dc = CreateCompatibleDC(None);
            let bitmap = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0).unwrap_or_default();
            let old = SelectObject(dc, bitmap.into());
            SetBkMode(dc, TRANSPARENT);
            Surface { dc, bitmap, old, bits: bits.cast(), len: (w * h * 4) as usize }
        }
    }

    /// The BGRA bytes, row by row; empty when the picture could not be made.
    pub(super) fn bytes(&mut self) -> &mut [u8] {
        if self.bits.is_null() {
            return &mut [];
        }
        // SAFETY: the bitmap's w x h x 4 bytes, borrowed with the surface.
        unsafe { std::slice::from_raw_parts_mut(self.bits, self.len) }
    }

    /// Text drawn so far is in `bytes` after this.
    pub(super) fn flush(&mut self) {
        // SAFETY: GDI's queued drawing is finished.
        unsafe {
            let _ = GdiFlush();
        }
    }

    /// The width of `text` in pixels.
    pub(super) fn measure(&self, font: &Font, text: &str) -> i32 {
        let wide: Vec<u16> = text.encode_utf16().collect();
        let mut size = SIZE::default();
        // SAFETY: a live DC and font; `size` is written.
        unsafe {
            let old = SelectObject(self.dc, font.0.into());
            let _ = GetTextExtentPoint32W(self.dc, &wide, &mut size);
            SelectObject(self.dc, old);
        }
        size.cx
    }

    /// `text` (0xRRGGBB) with its top left at (x, y), cut to `clip`
    /// (left, top, right, bottom).
    pub(super) fn text(&mut self, font: &Font, x: i32, y: i32, rgb: u32, text: &str, clip: [i32; 4]) {
        let wide: Vec<u16> = text.encode_utf16().collect();
        let [left, top, right, bottom] = clip;
        // SAFETY: a live DC and font; the font is let go of after.
        unsafe {
            let old = SelectObject(self.dc, font.0.into());
            SetTextColor(self.dc, COLORREF(rgb_to_colorref(rgb)));
            let cut = RECT { left, top, right, bottom };
            let _ = ExtTextOutW(self.dc, x, y, ETO_CLIPPED, Some(&cut as *const RECT), PCWSTR(wide.as_ptr()), wide.len() as u32, None);
            SelectObject(self.dc, old);
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        // SAFETY: the objects made in `new`, let go of in order.
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

/// 0xRRGGBB as GDI's 0x00BBGGRR.
fn rgb_to_colorref(rgb: u32) -> u32 {
    ((rgb & 0xff) << 16) | (rgb & 0xff00) | ((rgb >> 16) & 0xff)
}
