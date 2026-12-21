//! Test probe of the title's prompt and text natives (HUD work,
//! 2026-12-11): nothing runs without `LARP_HUD_TEST`. Called on every call
//! of the shop's PLAYER_PED_ID hook.
//!
//! `LARP_HUD_TEST=<step>@<t>|...` (times as `shopgoto::moment`):
//! - `prompt:<def>:<action>[:<flags>]` an interaction prompt of definition
//!   `<def>` 1.5 m ahead of the player, 1 m up; its action `<action>` gets
//!   the text of `LARP_HUD_TEST_TEXT`; `<flags>` `game` adds the flags the
//!   title's own car-rental prompts add (run 300);
//! - `near:<def>:<action>` the same at the player's own place, 0.9 m up;
//! - `ped:<def>:<action>` the same on the player's entity with an offset;
//! - `remove` the prompt goes;
//! - `defs` the title's prompt definitions to `LARP_HUD_TEST_DUMP`; `types` its
//!   prompt types there;
//! - `mission` a stand-in mission objective shown until `clearmission`;
//! - `blipnames` every blip whose label holder carries a string;
//! - `objective` the objective line shows `LARP_HUD_TEST_TEXT` for 6 s;
//! - `t330`, `tde0` natives 0x44ce240 / 0x44cd910 get the text.
//! While a prompt of the probe exists its action's type, states and progress
//! are logged every 100 ms, and its object's changed words on each change.

use crate::modaddr::Addr;
use std::sync::Mutex;
use std::time::Instant;

use crate::shop::call;
use crate::shophud::{object, read, with_text};


const CREATE_PROMPT: Addr = Addr(0x450_4dd0);
const ADD_PROMPT_FLAG: Addr = Addr(0x44f_bf20);
const ADD_ACTION_FLAG: Addr = Addr(0x44f_bf70);
const GET_ACTION: Addr = Addr(0x44f_bfc0);
const SET_ACTION_TEXT: Addr = Addr(0x450_77b0);
const PROMPT_SETTING: Addr = Addr(0x450_7350);
const REMOVE_PROMPT: Addr = Addr(0x450_a780);
const PROGRESS: Addr = Addr(0x450_1100);
const SHOW_OBJECTIVE: Addr = Addr(0x44c_d4f0);
const PRINT_OBJECTIVE: Addr = Addr(0x44c_cca0);
const TEXT_330: Addr = Addr(0x44c_e240);
const TEXT_DE0: Addr = Addr(0x44c_d910);
const GET_ENTITY_COORDS: Addr = Addr(0x3c0_9d00);
const GET_ENTITY_HEADING: Addr = Addr(0x3c0_9ed0);

/// Flags the title's rental prompts add (run 300).
const RENTAL_PROMPT_FLAG: u64 = 0xf98f_e819;
const RENTAL_ACTION_FLAGS: [u64; 7] = [0x2661_375d, 0x2eee_ad62, 0x3a2a_b99a, 0x82f8_d523, 0xc567_1ae9, 0x1e51_4b43, 0x46fe_161c];

struct Probe {
    steps: Vec<(u64, String, bool)>,
    first: Instant,
    prompt: Option<(u32, u32)>,
    last_log: u64,
    last_words: Vec<u8>,
}

static PROBE: Mutex<Option<Probe>> = Mutex::new(None);

fn hex(s: &str) -> u64 {
    u64::from_str_radix(s.trim_start_matches("0x"), 16).unwrap_or(0)
}

/// # Safety
/// On the hook's script thread inside a native call, build checked.
pub(crate) unsafe fn tick(image: usize, original: usize) {
    let mut g = PROBE.lock().unwrap_or_else(|e| e.into_inner());
    if g.is_none() {
        let Ok(spec) = std::env::var("LARP_HUD_TEST") else { return };
        let steps = spec
            .split('|')
            .filter_map(|s| {
                let (what, at) = s.rsplit_once('@')?;
                Some((crate::shopgoto::moment(at)?, what.to_owned(), false))
            })
            .collect::<Vec<_>>();
        tracing::info!("hud test: on, {} steps", steps.len());
        *g = Some(Probe { steps, first: Instant::now(), prompt: None, last_log: 0, last_words: Vec::new() });
    }
    let Some(p) = g.as_mut() else { return };
    let now = p.first.elapsed().as_millis() as u64;
    let text = std::env::var("LARP_HUD_TEST_TEXT").unwrap_or_else(|_| "Collect $8,336 from The Vault".to_owned());
    // On the blips' host thread only, as shophud.rs.
    // SAFETY: by contract; a native with no argument.
    let thread = unsafe { call(image + Addr(0x446_8ff0), &[]) }[0] as u32;
    if crate::shopmap::host() != Some(thread) {
        return;
    }
    let due: Vec<usize> = (0..p.steps.len()).filter(|&i| !p.steps[i].2 && crate::shopgoto::due(p.steps[i].0, now)).collect();
    for i in due {
        p.steps[i].2 = true;
        let what = p.steps[i].1.clone();
        // SAFETY: by contract, throughout.
        unsafe {
            let me = call(original, &[]);
            let r = call(image + GET_ENTITY_COORDS, &[me[0], me[1], 1]);
            let pos = [f32::from_bits(r[0] as u32), f32::from_bits((r[0] >> 32) as u32), f32::from_bits(r[1] as u32)];
            let heading = f32::from_bits(call(image + GET_ENTITY_HEADING, &[me[0], me[1]])[0] as u32).to_radians();
            let parts: Vec<&str> = what.split(':').collect();
            tracing::info!("hud test: step {what} at ({:.2} {:.2} {:.2})", pos[0], pos[1], pos[2]);
            match parts[0] {
                "prompt" | "near" | "ped" if parts.len() >= 3 => {
                    if let Some((prompt, _)) = p.prompt.take() {
                        call(image + REMOVE_PROMPT, &[u64::from(prompt)]);
                    }
                    let at = if parts[0] == "prompt" { [pos[0] - 1.5 * heading.sin(), pos[1] + 1.5 * heading.cos(), pos[2] + 1.0] } else { [pos[0], pos[1], pos[2] + 0.9] };
                    let xy = u64::from(at[0].to_bits()) | u64::from(at[1].to_bits()) << 32;
                    tracing::info!("hud test: create (player cells {:#x} {:#x})", me[0], me[1]);
                    // `ped`: on the player's entity as the title's rental prompts are on their
                    // cars (run 300), 1.2 m ahead and 0.9 m up as an offset.
                    let cells = if parts[0] == "ped" {
                        let off = u64::from(0f32.to_bits()) | u64::from(1.2f32.to_bits()) << 32;
                        [hex(parts[1]), 0, 0, me[0], me[1], off, u64::from(0.9f32.to_bits()), 1, 0, 0, 0, 0]
                    } else {
                        [hex(parts[1]), xy, u64::from(at[2].to_bits()), 0, 0, 0, 0, 1, 0, 0, 0, 0]
                    };
                    // `c8` / `c10` after the flags: cell 8 (FUN_144513e70's other create, FUN_1436d47f0,
                    // which marks the prompt +0x14d) or cell 10 (an older prompt of the key there goes) set.
                    let mut cells = cells;
                    for t in parts.iter().skip(4) {
                        match *t {
                            "c8" => cells[8] = 1,
                            "c10" => cells[10] = 1,
                            _ => {}
                        }
                    }
                    let prompt = call(image + CREATE_PROMPT, &cells)[0] as u32;
                    let game = parts.get(3) == Some(&"game");
                    if game {
                        call(image + ADD_PROMPT_FLAG, &[u64::from(prompt), RENTAL_PROMPT_FLAG]);
                    }
                    if parts.get(3) == Some(&"tip") {
                        call(image + PROMPT_SETTING, &[u64::from(prompt), 0x099d_f089]);
                        call(image + ADD_PROMPT_FLAG, &[u64::from(prompt), 0x82f0_455f]);
                        call(image + ADD_PROMPT_FLAG, &[u64::from(prompt), 0x1f24_3d4a]);
                    }
                    tracing::info!("hud test: prompt {prompt:#x}; its action");
                    let action = call(image + GET_ACTION, &[u64::from(prompt), hex(parts[2])])[0] as u32;
                    tracing::info!("hud test: action {action:#x}; its text");
                    with_text(&text, |v| call(image + SET_ACTION_TEXT, &[u64::from(action), v]));
                    if game {
                        for f in RENTAL_ACTION_FLAGS {
                            call(image + ADD_ACTION_FLAG, &[u64::from(action), f]);
                        }
                    }
                    let po = object(image, prompt);
                    let ao = object(image, action);
                    tracing::info!(
                        "hud test: {what}: prompt {prompt:#x} (object {po:x?}) action {action:#x} (object {ao:x?}, type {:?}) at ({:.2} {:.2} {:.2}), player ({:.2} {:.2} {:.2}) heading {:.1}",
                        ao.and_then(|o| read(o + 0x28, 4)).map(|b| b[0]),
                        at[0], at[1], at[2], pos[0], pos[1], pos[2], heading.to_degrees()
                    );
                    p.prompt = Some((prompt, action));
                    p.last_words.clear();
                }
                "defs" => {
                    // The prompt definitions (FUN_141cf90c0: image+0x9e24fa0 rows of 0x58 bytes,
                    // count at +8) and the 0x100 bytes behind each of a row's action entries.
                    use std::fmt::Write as _;
                    let table = read(image + Addr(0x9e2_4fa0), 0x10).unwrap_or_default();
                    let at = table.get(0..8).map_or(0, |b| u64::from_le_bytes(b.try_into().unwrap_or_default())) as usize;
                    let n = table.get(8..12).map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap_or_default())) as usize;
                    let mut out = String::new();
                    for i in 0..n.min(4000) {
                        let Some(row) = read(at + i * 0x58, 0x58) else { break };
                        let _ = writeln!(out, "def {i} {}", row.iter().map(|b| format!("{b:02x}")).collect::<String>());
                        let list = u64::from_le_bytes(row[0x48..0x50].try_into().unwrap_or_default()) as usize;
                        let count = u16::from_le_bytes(row[0x50..0x52].try_into().unwrap_or_default()) as usize;
                        for j in 0..count.min(16) {
                            let Some(e) = read(list + j * 0x10, 0x10) else { break };
                            let ptr = u64::from_le_bytes(e[8..16].try_into().unwrap_or_default()) as usize;
                            let body = read(ptr, 0x100).unwrap_or_default();
                            let _ = writeln!(out, "  entry {j} key {:08x} {}", u32::from_le_bytes(e[0..4].try_into().unwrap_or_default()), body.iter().map(|b| format!("{b:02x}")).collect::<String>());
                        }
                    }
                    let path = std::env::var("LARP_HUD_TEST_DUMP").unwrap_or_else(|_| "hud-defs.txt".to_owned());
                    let _ = std::fs::write(&path, out);
                    tracing::info!("hud test: {n} prompt definitions written to {path}");
                }
                "remove" => {
                    if let Some((prompt, _)) = p.prompt.take() {
                        call(image + REMOVE_PROMPT, &[u64::from(prompt)]);
                        tracing::info!("hud test: prompt {prompt:#x} removed");
                    }
                }
                "types" => {
                    // The title's prompt types (FUN_140c84880: image+0x99aaca0, a u16 count at
                    // +8, 0x50-byte rows sorted by key): the 12-cell create's cell 0 is one.
                    use std::fmt::Write as _;
                    let head = read(image + Addr(0x99a_aca0), 0x10).unwrap_or_default();
                    let at = head.get(0..8).map_or(0, |b| u64::from_le_bytes(b.try_into().unwrap_or_default())) as usize;
                    let n = head.get(8..10).map_or(0, |b| u16::from_le_bytes(b.try_into().unwrap_or_default())) as usize;
                    let mut out = String::new();
                    for i in 0..n.min(512) {
                        let Some(row) = read(at + i * 0x50, 0x50) else { break };
                        let _ = writeln!(out, "type {i} {}", row.iter().map(|b| format!("{b:02x}")).collect::<String>());
                    }
                    let path = std::env::var("LARP_HUD_TEST_DUMP").unwrap_or_else(|_| "hud-types.txt".to_owned());
                    let _ = std::fs::write(&path, out);
                    tracing::info!("hud test: {n} prompt types written to {path}");
                }
                "mission" => {
                    // A stand-in for a mission's objective: shown until cleared.
                    with_text("Meet Pete at the docks.", |v| call(image + SHOW_OBJECTIVE, &[v]));
                    call(image + PRINT_OBJECTIVE, &[u64::from(u32::MAX)]);
                    tracing::info!("hud test: a mission's objective stands in, shown until cleared");
                }
                "clearmission" => {
                    call(image + Addr(0x44b_c7a0), &[]);
                    tracing::info!("hud test: the objective cleared");
                }
                "blipnames" => {
                    // Every blip whose label holder (+0x130) carries a string (+8).
                    let pool = read(image + Addr(0x7bc_6828), 8).map_or(0, |b| u64::from_le_bytes(b.try_into().unwrap_or_default())) as usize;
                    let head = read(pool, 0x38).unwrap_or_default();
                    let u64_at = |b: &[u8], o: usize| b.get(o..o + 8).map_or(0, |c| u64::from_le_bytes(c.try_into().unwrap_or_default())) as usize;
                    let u32_at = |b: &[u8], o: usize| b.get(o..o + 4).map_or(0, |c| u32::from_le_bytes(c.try_into().unwrap_or_default()));
                    let (base, stride, capacity, flags, mask) = (u64_at(&head, 0), u32_at(&head, 8) as usize, u32_at(&head, 0xc) as usize, u64_at(&head, 0x28), u32_at(&head, 0x30));
                    let mut named = 0;
                    if (0x150..0x1000).contains(&stride) && capacity > 0 && capacity < 20_000 {
                        let f = read(flags, capacity * 4).unwrap_or_default();
                        for i in 0..capacity {
                            if !u32_at(&f, i * 4) & mask != 0 {
                                continue;
                            }
                            let Some(b) = read(base + i * stride, 0x150) else { continue };
                            let Some(holder) = read(u64_at(&b, 0x130), 0x18) else { continue };
                            let text = u64_at(&holder, 8);
                            if text == 0 {
                                continue;
                            }
                            let name = read(text, 64).map(|t| String::from_utf8_lossy(&t[..t.iter().position(|&c| c == 0).unwrap_or(t.len())]).into_owned()).unwrap_or_default();
                            named += 1;
                            tracing::info!("hud test: blip #{i} id {:#x} holder label {:#010x} text \"{name}\"", u32_at(&b, 0x140), u32_at(&holder, 0x10));
                        }
                    }
                    tracing::info!("hud test: {named} blips carry a string");
                }
                "objective" => {
                    with_text(&text, |v| call(image + SHOW_OBJECTIVE, &[v]));
                    call(image + PRINT_OBJECTIVE, &[6000]);
                    tracing::info!("hud test: objective line asked for ({text})");
                }
                "t330" => {
                    with_text(&format!("{text} (330)"), |v| call(image + TEXT_330, &[v]));
                    tracing::info!("hud test: 0x44ce240 given the text");
                }
                "tde0" => {
                    with_text(&format!("{text} (DE0)"), |v| call(image + TEXT_DE0, &[v]));
                    tracing::info!("hud test: 0x44cd910 given the text");
                }
                other => tracing::warn!("hud test: unknown step {other}"),
            }
        }
    }
    if let Some((_, action)) = p.prompt {
        if now >= p.last_log + 100 {
            p.last_log = now;
            let Some(o) = object(image, action) else {
                tracing::info!("hud test: action {action:#x} has no object");
                return;
            };
            // SAFETY: by contract.
            let progress = f32::from_bits(unsafe { call(image + PROGRESS, &[u64::from(action)]) }[0] as u32);
            let words = read(o, 0x900).unwrap_or_default();
            let at = |off: usize| words.get(off..off + 4).map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap_or_default()));
            let mut changed = String::new();
            if words.len() == p.last_words.len() {
                for off in (0..words.len()).step_by(4) {
                    if words[off..off + 4] != p.last_words[off..off + 4] && changed.len() < 900 {
                        changed.push_str(&format!(" +{off:#x}:{:x}->{:x}", u32::from_le_bytes(p.last_words[off..off + 4].try_into().unwrap_or_default()), at(off)));
                    }
                }
            } else {
                changed = format!(" first dump {}", words.iter().map(|b| format!("{b:02x}")).collect::<String>());
            }
            tracing::info!(
                "hud test: action {action:#x} type {} +0x78 {} +0x80 {} +0x5f8 {} +0x5fc {} progress {progress:.3};{changed}",
                at(0x28),
                at(0x78),
                at(0x80),
                f32::from_bits(at(0x5f8)),
                at(0x5fc) & 0xff
            );
            p.last_words = words;
        }
    }
}
