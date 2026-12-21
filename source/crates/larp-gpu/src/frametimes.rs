//! Frame times for timed test runs, and when the world began.
//!
//! (PandaMart on VODKA, 2026-12-13: our larp-base's `frametimes.rs`, which
//! VODKA does not have, without the calls into our fps work's modules that
//! VODKA lacks (`firstuse`, `slowframe`, `stall`, `ownedheap`,
//! `firstframes`, the heap pass's second, `rt::refusals`). The mod reads
//! [`world_began_at`] and [`last_blank`]; the input script's `w<s>` steps
//! and `menu` presses read [`world_began_at`]; the test harness reads the log
//! line "frame times: the world began" and the two files.)
//!
//! `LARP_FRAME_TIMES=<folder>` (default off: nothing is written) writes two
//! files there, made anew at the start:
//!
//! - `frames.csv`, a line per frame of the title the host presents, counted
//!   as the frame line counts them (`host`'s meter, on either present path):
//!   `frame,t_ms,interval_ms,draws`: the frame's number from 1; when its
//!   present returned, in ms since the first's; the time since the present
//!   before (empty for the first); the draws run on the host since the
//!   present before.
//! - `seconds.csv`, a line at each of the frame line's seconds:
//!   `t_ms,unix_ms,frames,fps,card_busy_pct,card_budget_mb,card_used_mb,shared_budget_mb,shared_used_mb,pipelines_making,rt_builds_refused,rt_refused_no_copy,rt_prebuilds_zero,rt_other_refused`
//!   (the four ray-tracing counts are always 0 here: VODKA keeps no such
//!   count).
//!
//! The presenting thread only adds lines to two texts; at each second they go
//! to a thread of their own that writes them, so a disk that stalls holds no
//! present.
//!
//! The world begins at the first presented frame of [`WORLD_DRAWS`] draws or
//! more (menus and loading screens draw tens): said once in the log.

use std::fmt::Write as _;
use std::io::Write as _;
use std::path::PathBuf;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// Draws in one frame from which the world has begun.
pub const WORLD_DRAWS: u64 = 1000;

/// When the first frame of the world was presented.
static WORLD: OnceLock<Instant> = OnceLock::new();

/// When the world began: the present of its first frame ([`WORLD_DRAWS`]).
pub fn world_began_at() -> Option<Instant> {
    WORLD.get().copied()
}

/// The end of the last half second whose frames all drew under
/// [`BLANK_DRAWS`]: the title's fade to black and load after a teleport.
static BLANK: Mutex<Option<Instant>> = Mutex::new(None);
/// The half second being looked at: its start and its most draws.
static BLANK_WINDOW: Mutex<Option<(Instant, u64)>> = Mutex::new(None);
const BLANK_DRAWS: u64 = 100;

/// When the title last showed a blank half second (see [`BLANK`]).
pub fn last_blank() -> Option<Instant> {
    *BLANK.lock().unwrap_or_else(|e| e.into_inner())
}

fn note_blank(now: Instant, draws: u64) {
    let mut w = BLANK_WINDOW.lock().unwrap_or_else(|e| e.into_inner());
    let (start, most) = w.get_or_insert((now, 0));
    *most = (*most).max(draws);
    if now.duration_since(*start).as_millis() >= 500 {
        if *most < BLANK_DRAWS && WORLD.get().is_some() {
            *BLANK.lock().unwrap_or_else(|e| e.into_inner()) = Some(now);
        }
        *w = Some((now, 0));
    }
}

const FRAMES_HEAD: &str = "frame,t_ms,interval_ms,draws\n";
const SECONDS_HEAD: &str = "t_ms,unix_ms,frames,fps,card_busy_pct,card_budget_mb,card_used_mb,shared_budget_mb,\
                            shared_used_mb,pipelines_making,rt_builds_refused,rt_refused_no_copy,rt_prebuilds_zero,\
                            rt_other_refused\n";

struct State {
    first: Option<Instant>,
    last: Option<Instant>,
    frame: u64,
    drawn: u64,
    out: Option<Out>,
}

struct Out {
    frames: String,
    seconds: String,
    writer: Sender<(String, String)>,
}

fn state() -> MutexGuard<'static, State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    STATE
        .get_or_init(|| Mutex::new(State { first: None, last: None, frame: 0, drawn: crate::draw::drawn(), out: open() }))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

fn open() -> Option<Out> {
    let folder = PathBuf::from(std::env::var_os("LARP_FRAME_TIMES").filter(|v| !v.is_empty())?);
    let made = std::fs::create_dir_all(&folder).and_then(|()| {
        Ok((std::fs::File::create(folder.join("frames.csv"))?, std::fs::File::create(folder.join("seconds.csv"))?))
    });
    let (mut frames, mut seconds) = match made {
        Ok(files) => files,
        Err(e) => {
            tracing::warn!(folder = %folder.display(), error = %e, "frame times: the files are not made, none are written");
            return None;
        }
    };
    let (writer, lines) = channel::<(String, String)>();
    let spawned = std::thread::Builder::new().name("larp-frame-times".into()).spawn(move || {
        for (f, s) in lines {
            if let Err(e) = frames.write_all(f.as_bytes()).and_then(|()| seconds.write_all(s.as_bytes())) {
                tracing::warn!(error = %e, "frame times: a write failed, nothing more is written");
                return;
            }
        }
    });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "frame times: no thread to write them, none are written");
        return None;
    }
    tracing::info!(
        folder = %folder.display(),
        "frame times: a line per presented frame in frames.csv and per second in seconds.csv (LARP_FRAME_TIMES)"
    );
    Some(Out { frames: FRAMES_HEAD.to_owned(), seconds: SECONDS_HEAD.to_owned(), writer })
}

/// A frame of the title was presented; `now` is when its present returned.
pub(crate) fn frame(now: Instant) {
    let mut s = state();
    s.frame += 1;
    let drawn = crate::draw::drawn();
    let draws = drawn.saturating_sub(std::mem::replace(&mut s.drawn, drawn));
    let first = *s.first.get_or_insert(now);
    let before = s.last.replace(now);
    let frame = s.frame;
    note_blank(now, draws);
    if draws >= WORLD_DRAWS && WORLD.get().is_none() && WORLD.set(now).is_ok() {
        tracing::info!(frame, draws, "frame times: the world began: the first presented frame of 1000 draws or more");
    }
    if let Some(out) = s.out.as_mut() {
        let t = (now - first).as_secs_f64() * 1e3;
        let _ = match before {
            Some(before) => writeln!(out.frames, "{frame},{t:.3},{:.3},{draws}", (now - before).as_secs_f64() * 1e3),
            None => writeln!(out.frames, "{frame},{t:.3},,{draws}"),
        };
    }
}

/// The frame line's second ended: `frames` presented in it, `fps`, and the
/// card's busy share in percent.
pub(crate) fn second(frames: f64, fps: f64, busy: f64) {
    let mut s = state();
    let Some(first) = s.first else { return };
    let Some(out) = s.out.as_mut() else { return };
    let t = first.elapsed().as_secs_f64() * 1e3;
    let unix = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let memory = match crate::host::host().and_then(|h| h.video_memory_groups()) {
        Some([own, shared]) => format!("{},{},{},{}", own[0] >> 20, own[1] >> 20, shared[0] >> 20, shared[1] >> 20),
        None => ",,,".to_owned(),
    };
    let making = crate::pipeline::making();
    let _ = writeln!(out.seconds, "{t:.3},{unix},{frames:.0},{fps:.2},{busy:.1},{memory},{making},0,0,0,0");
    let lines = (std::mem::take(&mut out.frames), std::mem::take(&mut out.seconds));
    if out.writer.send(lines).is_err() {
        s.out = None;
    }
}
