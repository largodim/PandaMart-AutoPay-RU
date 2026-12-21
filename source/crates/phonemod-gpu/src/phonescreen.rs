//! Pages, photos and icon geometry shared with the built-in shop. The DLL
//! can display the same frame either on the phone or in its owned window.
#[path = "../../larp-gpu/src/phonescreen/page.rs"]
mod page;
#[path = "../../larp-gpu/src/phonescreen/png.rs"]
mod png;
#[cfg(windows)]
#[path = "../../larp-gpu/src/phonescreen/text.rs"]
mod text;
#[cfg(target_os = "linux")]
pub mod text;
#[cfg(target_os = "linux")]
pub use page::{draw, region};
#[cfg(target_os = "linux")]
pub use png::icon_rgba;
pub use page::{Page, Row, RowKind, Showroom, panda_icon_png};

static FURNITURE_PHOTOS: &[&[u8]] = include!(concat!(env!("OUT_DIR"), "/furniture_photos.rs"));

use std::sync::{Arc, Mutex, OnceLock};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

pub struct Frame {
    pub number: u64,
    pub rgba: Vec<[u8; 4]>,
    pub regions: Vec<[u32; 4]>,
    pub icon: bool,
}
static PAGE: Mutex<Option<Page>> = Mutex::new(None);
const TEXTURE_TIMEOUT: Duration = Duration::from_millis(600);

// Painting a new tab is asynchronous. A pending page does not mean the
// phone has stopped accepting copies. Keep the last successful copy across
// page changes, and allow one timeout for the first upload on opening.
#[derive(Default)]
struct Display {
    frame: Option<Arc<Frame>>,
    last_texture: Option<Instant>,
}

impl Display {
    fn publish(&mut self, frame: Frame, now: Instant) {
        if frame.icon {
            self.last_texture = None;
        } else {
            self.last_texture.get_or_insert(now);
        }
        self.frame = Some(Arc::new(frame));
    }

    fn copied(&mut self, n: u64, now: Instant) {
        // Ignore late callbacks after closing the app or replacing a frame.
        if self.frame.as_ref().is_some_and(|f| !f.icon && f.number == n) {
            self.last_texture = Some(now);
        }
    }

    fn window(&self, forced: bool, now: Instant) -> Option<Arc<Frame>> {
        let frame = self.frame.as_ref()?;
        if frame.icon || (!forced && self.last_texture.is_some_and(|t| now.saturating_duration_since(t) < TEXTURE_TIMEOUT)) {
            return None;
        }
        Some(Arc::clone(frame))
    }
}

static DISPLAY: Mutex<Display> = Mutex::new(Display { frame: None, last_texture: None });
static NUMBER: AtomicU64 = AtomicU64::new(0);
static WATCH: AtomicBool = AtomicBool::new(false);
static PAINTER: OnceLock<std::thread::Thread> = OnceLock::new();

pub fn watch(on: bool) { WATCH.store(on, Ordering::Release); }
pub fn found() -> bool { WATCH.load(Ordering::Acquire) }
pub fn number() -> u64 { NUMBER.load(Ordering::Acquire) }
pub fn copied(n: u64) {
    DISPLAY.lock().unwrap_or_else(|e| e.into_inner()).copied(n, Instant::now());
}

/// Check the frame and the timeout together so a repaint cannot race the decision.
pub fn window_frame(forced: bool) -> Option<Arc<Frame>> {
    DISPLAY.lock().unwrap_or_else(|e| e.into_inner()).window(forced, Instant::now())
}

pub fn current() -> Option<Arc<Frame>> {
    DISPLAY.lock().unwrap_or_else(|e| e.into_inner()).frame.clone()
}

pub fn hide() {
    let mut slot = PAGE.lock().unwrap_or_else(|e| e.into_inner());
    if slot.take().is_some() {
        NUMBER.fetch_add(1, Ordering::Release);
        *DISPLAY.lock().unwrap_or_else(|e| e.into_inner()) = Display::default();
    }
}

pub fn show(page: Page) {
    let mut slot = PAGE.lock().unwrap_or_else(|e| e.into_inner());
    if slot.as_ref() == Some(&page) { return; }
    // Invalidate the previous paint before clearing its frame. The painter
    // checks this number under DISPLAY and reads the new page under PAGE.
    NUMBER.fetch_add(1, Ordering::Release);
    if slot.as_ref().is_some_and(|old| old.home_icon != page.home_icon) {
        *DISPLAY.lock().unwrap_or_else(|e| e.into_inner()) = Display::default();
    }
    *slot = Some(page);
    drop(slot);
    PAINTER.get_or_init(|| std::thread::spawn(paint).thread().clone()).unpark();
}

fn paint() {
    loop {
        std::thread::park();
        let (n, page) = {
            let request = PAGE.lock().unwrap_or_else(|e| e.into_inner());
            (number(), request.clone())
        };
        let Some(page) = page else { continue };
        let frame = Frame {
            number: n, icon: page.home_icon,
            regions: page::region(&page, 512, 1024),
            rgba: page::draw(&page, 512, 1024),
        };
        let mut out = DISPLAY.lock().unwrap_or_else(|e| e.into_inner());
        if number() == n { out.publish(frame, Instant::now()); }
    }
}

// Grid focus comes from the title's UI messages in a DLL.
pub fn home_cursor() -> Option<usize> { None }
pub fn cursor_reading() -> bool { false }
pub fn poll_readback() {}
pub fn request_dump(_name: &str) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(number: u64, icon: bool) -> Frame {
        Frame { number, icon, rgba: vec![], regions: vec![] }
    }

    #[test]
    fn tab_changes_stay_on_the_phone_between_paint_and_upload() {
        let mut d = Display::default();
        let t = Instant::now();
        for n in 1..=18 {
            let paint = t + Duration::from_millis(n * 120);
            d.publish(frame(n, false), paint);
            assert!(d.window(false, paint + Duration::from_millis(50)).is_none());
            d.copied(n, paint + Duration::from_millis(80));
        }
    }

    #[test]
    fn continuous_repainting_cannot_mask_texture_loss_or_prevent_recovery() {
        let t = Instant::now();
        let mut d = Display::default();
        d.publish(frame(1, false), t);
        d.copied(1, t);
        d.publish(frame(2, false), t + Duration::from_millis(300));
        d.copied(1, t + Duration::from_millis(550));
        assert!(d.window(false, t + Duration::from_millis(599)).is_none());
        assert_eq!(d.window(false, t + TEXTURE_TIMEOUT).unwrap().number, 2);
        d.copied(2, t + TEXTURE_TIMEOUT);
        assert!(d.window(false, t + TEXTURE_TIMEOUT).is_none());
    }

    #[test]
    fn first_upload_gets_one_grace_period_and_force_never_shows_an_icon() {
        let t = Instant::now();
        let mut d = Display::default();
        d.publish(frame(1, true), t);
        d.copied(1, t);
        assert!(d.window(true, t).is_none());
        d.publish(frame(2, false), t);
        assert!(d.window(false, t).is_none());
        assert_eq!(d.window(true, t).unwrap().number, 2);
        d.publish(frame(3, false), t + Duration::from_millis(500));
        assert_eq!(d.window(false, t + TEXTURE_TIMEOUT).unwrap().number, 3);
        d = Display::default();
        assert!(d.window(true, t + TEXTURE_TIMEOUT).is_none());
        d.publish(frame(5, false), t + TEXTURE_TIMEOUT);
        assert!(d.window(false, t + TEXTURE_TIMEOUT).is_none());
    }
}
