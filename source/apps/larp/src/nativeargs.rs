//! A dump of the arguments of chosen script natives
//! (`LARP_NATIVE_ARGS=<file>`, `LARP_NATIVE_ARGS_AT=<rva>,<rva>...`, at most
//! sixteen handlers): each chosen handler is detoured; a call writes its
//! argument cells, what the cells that are pointers point at (two levels),
//! and its result cells. Read only: the handler runs as it was.

use std::io::Write as _;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

const MOST: usize = 320;
/// Calls of one handler written at most.
const CALLS: usize = 40;
static ORIGINAL: [AtomicUsize; MOST] = [const { AtomicUsize::new(0) }; MOST];
static RVA: [AtomicUsize; MOST] = [const { AtomicUsize::new(0) }; MOST];
static SEEN: [AtomicUsize; MOST] = [const { AtomicUsize::new(0) }; MOST];
static OUT: Mutex<Option<std::fs::File>> = Mutex::new(None);
static IMAGE: AtomicUsize = AtomicUsize::new(0);
/// Plain functions (not native handlers) whose four register arguments
/// are dumped: `LARP_REQ_DUMP_AT=<rva>,...`, at most eight.
const REQS: usize = 8;
static REQ_ORIGINAL: [AtomicUsize; REQS] = [const { AtomicUsize::new(0) }; REQS];
static REQ_RVA: [AtomicUsize; REQS] = [const { AtomicUsize::new(0) }; REQS];
static REQ_SEEN: [AtomicUsize; REQS] = [const { AtomicUsize::new(0) }; REQS];

unsafe extern "system" {
    fn GetCurrentProcess() -> isize;
    fn ReadProcessMemory(process: isize, at: usize, to: *mut u8, len: usize, read: *mut usize) -> i32;
}

fn read(at: usize, len: usize) -> Option<Vec<u8>> {
    if at < 0x1_0000 || at >> 47 != 0 {
        return None;
    }
    let mut to = vec![0u8; len];
    let mut got = 0usize;
    // SAFETY: writes at most `len` bytes into `to`; fails, not faults, on
    // memory that cannot be read.
    let ok = unsafe { ReadProcessMemory(GetCurrentProcess(), at, to.as_mut_ptr(), len, &mut got) };
    (ok != 0 && got == len).then_some(to)
}

fn hex(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len() * 2 + b.len() / 8);
    for (i, x) in b.iter().enumerate() {
        if i != 0 && i % 8 == 0 {
            s.push(' ');
        }
        s.push_str(&format!("{x:02x}"));
    }
    s
}

fn cells(b: &[u8]) -> Vec<u64> {
    b.chunks_exact(8).map(|c| u64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]])).collect()
}

/// What `at` points at, and what the pointers in it point at, `depth`
/// levels down (0x200, 0x100, 0x80 bytes), each address once.
fn deep(at: usize, depth: usize, seen: &mut Vec<usize>, text: &mut String) {
    use std::fmt::Write as _;
    const SIZES: [usize; 3] = [0x200, 0x100, 0x80];
    if depth >= SIZES.len() || seen.len() > 160 || seen.contains(&at) {
        return;
    }
    let Some(p) = read(at, SIZES[depth]) else { return };
    seen.push(at);
    let _ = writeln!(text, "{:w$}@{at:#x} -> {}", "", hex(&p), w = 4 + depth * 2);
    for (j, w) in cells(&p).into_iter().enumerate() {
        let image = IMAGE.load(Ordering::Relaxed);
        let w = w as usize;
        if w >= image && w < image + 0xb20_0000 {
            continue;
        }
        if read(w, 8).is_some() && !seen.contains(&w) {
            let _ = writeln!(text, "{:w$}[{:#x}]", "", j * 8, w = 4 + depth * 2);
            deep(w, depth + 1, seen, text);
        }
    }
}

fn dump(slot: usize, ctx: usize, after: bool, text: &mut String) {
    use std::fmt::Write as _;
    let Some(head) = read(ctx, 24) else { return };
    let h = cells(&head);
    let (args, ret) = (h[0] as usize, h[1] as usize);
    let argc = (h[2] as u32 as usize).min(20);
    if after {
        if let Some(r) = read(ret, 32) {
            let _ = writeln!(text, "  result {}", hex(&r));
            // A result that is an address: what it points at.
            let at = cells(&r)[0] as usize;
            if read(at, 8).is_some() {
                let _ = writeln!(text, "  result memory");
                deep(at, 0, &mut Vec::new(), text);
            }
        }
        // What the pointer arguments hold after the call (out values).
        if let Some(a) = read(args, argc.max(1) * 8) {
            for (i, v) in cells(&a).into_iter().enumerate() {
                if let Some(p) = read(v as usize, 0xc0) {
                    let _ = writeln!(text, "  after arg{i} @{v:#x} -> {}", hex(&p));
                }
            }
        }
        return;
    }
    let _ = writeln!(text, "call title+{:#x} argc {argc} clock {}", RVA[slot].load(Ordering::Relaxed), clock());
    let Some(a) = read(args, argc.max(1) * 8) else { return };
    for (i, v) in cells(&a).into_iter().enumerate() {
        let _ = writeln!(text, "  arg{i} {v:#018x}");
        deep(v as usize, 0, &mut Vec::new(), text);
    }
}

fn clock() -> String {
    let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    format!("{:02}:{:02}:{:02}Z", s / 3600 % 24, s / 60 % 60, s % 60)
}

/// Calls of one handler written at most: `LARP_NATIVE_ARGS_CALLS`, else
/// [`CALLS`].
fn calls() -> usize {
    static N: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *N.get_or_init(|| std::env::var("LARP_NATIVE_ARGS_CALLS").ok().and_then(|v| v.parse().ok()).unwrap_or(CALLS))
}

/// `LARP_NATIVE_ARGS_GATE=<file>`: calls are written (and counted) only
/// while the file exists, looked for ten times a second: to dump what the
/// title does in chosen seconds of a run.
fn gate_open() -> bool {
    static GATE: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
    static STARTED: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    static NEXT_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    static OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let Some(file) = GATE.get_or_init(|| std::env::var_os("LARP_NATIVE_ARGS_GATE").filter(|p| !p.is_empty()).map(Into::into)) else {
        return true;
    };
    let now = STARTED.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64;
    if now >= NEXT_MS.load(Ordering::Relaxed) {
        NEXT_MS.store(now + 100, Ordering::Relaxed);
        OPEN.store(file.exists(), Ordering::Relaxed);
    }
    OPEN.load(Ordering::Relaxed)
}

fn on_call(slot: usize, ctx: usize) {
    let original = ORIGINAL[slot].load(Ordering::Acquire);
    if !gate_open() {
        // SAFETY: the handler as it was, with its one argument.
        let call: extern "C" fn(usize) = unsafe { std::mem::transmute(original) };
        call(ctx);
        return;
    }
    let seen = SEEN[slot].fetch_add(1, Ordering::Relaxed);
    // SAFETY: the handler as it was (the detour's trampoline), with its one
    // argument.
    let call: extern "C" fn(usize) = unsafe { std::mem::transmute(original) };
    if seen >= calls() {
        call(ctx);
        return;
    }
    let mut text = String::new();
    dump(slot, ctx, false, &mut text);
    call(ctx);
    dump(slot, ctx, true, &mut text);
    if let Ok(mut out) = OUT.lock() {
        if let Some(f) = out.as_mut() {
            let _ = f.write_all(text.as_bytes());
            let _ = f.flush();
        }
    }
}

macro_rules! slots {
    ($($n:literal $name:ident),*) => {
        $(extern "C" fn $name(ctx: usize) { on_call($n, ctx) })*
        const HOOKS: [extern "C" fn(usize); MOST] = [$($name),*];
    };
}
slots!(0 s0, 1 s1, 2 s2, 3 s3, 4 s4, 5 s5, 6 s6, 7 s7, 8 s8, 9 s9, 10 s10, 11 s11, 12 s12, 13 s13, 14 s14, 15 s15, 16 s16, 17 s17, 18 s18, 19 s19, 20 s20, 21 s21, 22 s22, 23 s23, 24 s24, 25 s25, 26 s26, 27 s27, 28 s28, 29 s29, 30 s30, 31 s31, 32 s32, 33 s33, 34 s34, 35 s35, 36 s36, 37 s37, 38 s38, 39 s39, 40 s40, 41 s41, 42 s42, 43 s43, 44 s44, 45 s45, 46 s46, 47 s47, 48 s48, 49 s49, 50 s50, 51 s51, 52 s52, 53 s53, 54 s54, 55 s55, 56 s56, 57 s57, 58 s58, 59 s59, 60 s60, 61 s61, 62 s62, 63 s63, 64 s64, 65 s65, 66 s66, 67 s67, 68 s68, 69 s69, 70 s70, 71 s71, 72 s72, 73 s73, 74 s74, 75 s75, 76 s76, 77 s77, 78 s78, 79 s79, 80 s80, 81 s81, 82 s82, 83 s83, 84 s84, 85 s85, 86 s86, 87 s87, 88 s88, 89 s89, 90 s90, 91 s91, 92 s92, 93 s93, 94 s94, 95 s95, 96 s96, 97 s97, 98 s98, 99 s99, 100 s100, 101 s101, 102 s102, 103 s103, 104 s104, 105 s105, 106 s106, 107 s107, 108 s108, 109 s109, 110 s110, 111 s111, 112 s112, 113 s113, 114 s114, 115 s115, 116 s116, 117 s117, 118 s118, 119 s119, 120 s120, 121 s121, 122 s122, 123 s123, 124 s124, 125 s125, 126 s126, 127 s127, 128 s128, 129 s129, 130 s130, 131 s131, 132 s132, 133 s133, 134 s134, 135 s135, 136 s136, 137 s137, 138 s138, 139 s139, 140 s140, 141 s141, 142 s142, 143 s143, 144 s144, 145 s145, 146 s146, 147 s147, 148 s148, 149 s149, 150 s150, 151 s151, 152 s152, 153 s153, 154 s154, 155 s155, 156 s156, 157 s157, 158 s158, 159 s159, 160 s160, 161 s161, 162 s162, 163 s163, 164 s164, 165 s165, 166 s166, 167 s167, 168 s168, 169 s169, 170 s170, 171 s171, 172 s172, 173 s173, 174 s174, 175 s175, 176 s176, 177 s177, 178 s178, 179 s179, 180 s180, 181 s181, 182 s182, 183 s183, 184 s184, 185 s185, 186 s186, 187 s187, 188 s188, 189 s189, 190 s190, 191 s191, 192 s192, 193 s193, 194 s194, 195 s195, 196 s196, 197 s197, 198 s198, 199 s199, 200 s200, 201 s201, 202 s202, 203 s203, 204 s204, 205 s205, 206 s206, 207 s207, 208 s208, 209 s209, 210 s210, 211 s211, 212 s212, 213 s213, 214 s214, 215 s215, 216 s216, 217 s217, 218 s218, 219 s219, 220 s220, 221 s221, 222 s222, 223 s223, 224 s224, 225 s225, 226 s226, 227 s227, 228 s228, 229 s229, 230 s230, 231 s231, 232 s232, 233 s233, 234 s234, 235 s235, 236 s236, 237 s237, 238 s238, 239 s239, 240 s240, 241 s241, 242 s242, 243 s243, 244 s244, 245 s245, 246 s246, 247 s247, 248 s248, 249 s249, 250 s250, 251 s251, 252 s252, 253 s253, 254 s254, 255 s255, 256 s256, 257 s257, 258 s258, 259 s259, 260 s260, 261 s261, 262 s262, 263 s263, 264 s264, 265 s265, 266 s266, 267 s267, 268 s268, 269 s269, 270 s270, 271 s271, 272 s272, 273 s273, 274 s274, 275 s275, 276 s276, 277 s277, 278 s278, 279 s279, 280 s280, 281 s281, 282 s282, 283 s283, 284 s284, 285 s285, 286 s286, 287 s287, 288 s288, 289 s289, 290 s290, 291 s291, 292 s292, 293 s293, 294 s294, 295 s295, 296 s296, 297 s297, 298 s298, 299 s299, 300 s300, 301 s301, 302 s302, 303 s303, 304 s304, 305 s305, 306 s306, 307 s307, 308 s308, 309 s309, 310 s310, 311 s311, 312 s312, 313 s313, 314 s314, 315 s315, 316 s316, 317 s317, 318 s318, 319 s319);

fn on_request(slot: usize, a: usize, b: usize, c: usize, d: usize) -> usize {
    use std::fmt::Write as _;
    let seen = REQ_SEEN[slot].fetch_add(1, Ordering::Relaxed);
    let original = REQ_ORIGINAL[slot].load(Ordering::Acquire);
    // SAFETY: the function as it was (the detour's trampoline), with its
    // four register arguments; it takes none on the stack.
    let call: extern "C" fn(usize, usize, usize, usize) -> usize = unsafe { std::mem::transmute(original) };
    if seen >= CALLS {
        return call(a, b, c, d);
    }
    let mut text = String::new();
    let _ = writeln!(text, "request title+{:#x} clock {} args {a:#x} {b:#x} {c:#x} {d:#x}", REQ_RVA[slot].load(Ordering::Relaxed), clock());
    let mut seen_at = Vec::new();
    for (i, v) in [a, c].into_iter().enumerate() {
        let _ = writeln!(text, "  {}", if i == 0 { "first argument" } else { "third argument (the request)" });
        deep(v, 0, &mut seen_at, &mut text);
    }
    let result = call(a, b, c, d);
    if let Some(r) = read(b, 16) {
        let _ = writeln!(text, "  returned {result:#x}, second argument now {}", hex(&r));
    }
    if let Ok(mut out) = OUT.lock() {
        if let Some(f) = out.as_mut() {
            let _ = f.write_all(text.as_bytes());
            let _ = f.flush();
        }
    }
    result
}

macro_rules! requests {
    ($($n:literal $name:ident),*) => {
        $(extern "C" fn $name(a: usize, b: usize, c: usize, d: usize) -> usize { on_request($n, a, b, c, d) })*
        const REQ_HOOKS: [extern "C" fn(usize, usize, usize, usize) -> usize; REQS] = [$($name),*];
    };
}
requests!(0 r0, 1 r1, 2 r2, 3 r3, 4 r4, 5 r5, 6 r6, 7 r7);

/// Places the dumps. Call before the title runs, with the image at `image`.
pub(crate) fn install(image: usize) {
    let (Ok(path), Ok(list)) = (std::env::var("LARP_NATIVE_ARGS"), std::env::var("LARP_NATIVE_ARGS_AT")) else { return };
    IMAGE.store(image, Ordering::Relaxed);
    let Ok(file) = std::fs::File::create(&path) else {
        tracing::warn!("native args: {path} cannot be made");
        return;
    };
    if let Ok(mut out) = OUT.lock() {
        *out = Some(file);
    }
    let mut placed = 0;
    for (slot, text) in list.split(',').filter(|t| !t.trim().is_empty()).take(MOST).enumerate() {
        let Ok(rva) = usize::from_str_radix(text.trim().trim_start_matches("0x"), 16) else { continue };
        RVA[slot].store(rva, Ordering::Relaxed);
        // SAFETY: a native handler of this exact image (the scan in
        // phone-mod); the bytes displaced are found by decoding and refused
        // if they hold or are the target of a branch; the hook has the
        // handler's signature; no title code runs yet.
        match unsafe { larp_loader::detour_found(image + rva, image + rva + 0x30, HOOKS[slot] as *const () as usize, &ORIGINAL[slot]) } {
            Ok(()) => placed += 1,
            Err(e) => tracing::warn!("native args: the handler at title+{rva:#x} not detoured: {e}"),
        }
    }
    let mut requests = 0;
    for (slot, text) in std::env::var("LARP_REQ_DUMP_AT").unwrap_or_default().split(',').filter(|t| !t.trim().is_empty()).take(REQS).enumerate() {
        let Ok(rva) = usize::from_str_radix(text.trim().trim_start_matches("0x"), 16) else { continue };
        REQ_RVA[slot].store(rva, Ordering::Relaxed);
        // SAFETY: the start of a function of this exact image that takes
        // four register arguments (the inventory's request senders); the
        // displaced bytes are found by decoding and refused if they hold or
        // are the target of a branch; no title code runs yet.
        match unsafe { larp_loader::detour_found(image + rva, image + rva + 0x30, REQ_HOOKS[slot] as *const () as usize, &REQ_ORIGINAL[slot]) } {
            Ok(()) => requests += 1,
            Err(e) => tracing::warn!("native args: the function at title+{rva:#x} not detoured: {e}"),
        }
    }
    tracing::info!("native args: on (LARP_NATIVE_ARGS), {placed} handlers and {requests} request senders, writing {path}");
}
