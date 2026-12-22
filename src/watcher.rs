//! Log-only watch of archive mounting, to learn (1) whether the engine reads an archive whose table
//! is in the clear and (2) whether any mount skips the signature check.
//!
//! - RVA 0xA348A0 parses an archive's table when it is mounted. For a table whose cipher byte
//!   (header +0x2E) is 0 it returns at once (a plain table is accepted). We count every call as one
//!   mount, and log the plain ones.
//! - RVA 0xDAED40 is the signature verify; it is reached only from the mount's signature check, which
//!   runs only when the mounting device's flag bit is clear. We count every call. Comparing the two
//!   counts after the mod is loaded says whether every mount enforces a signature (counts equal) or
//!   some mount skips it (fewer verifies) — a mount path a from-scratch archive with no signature
//!   could ride.
//!
//! Nothing is changed; both real functions run as before, through their trampolines.

extern crate alloc;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};

use viper_rt::engine::rd;
use viper_rt::hooks;
use viper_rt::sys;

fn readable(at: usize, len: usize) -> bool {
    if !(0x1_0000..0x7FFF_FFFE_0000).contains(&at) {
        return false;
    }
    let mut p = at;
    while p < at + len {
        match sys::query(p) {
            Some(r) if r.readable() && r.base + r.size > p => p = r.base + r.size,
            _ => return false,
        }
    }
    true
}

fn get<T: Copy>(at: usize) -> Option<T> {
    readable(at, core::mem::size_of::<T>()).then(|| unsafe { rd(at) })
}

/// Object-pointer slot addresses of our Phase 2 copy: 3 pairs interleaved as
/// [copy0, orig0, copy1, orig1, copy2, orig2]. Set by `test_pieces` from the
/// `Copy`'s `parts` so `on_build` can tell whose resource it is building.
static COPY_SLOTS: [AtomicUsize; 6] = [const { AtomicUsize::new(0) }; 6];

/// Records the copy's and original's object-pointer slot addresses (Copy::parts).
pub fn set_copy_slots(parts: &[(usize, usize)]) {
    for (i, &(c, o)) in parts.iter().take(3).enumerate() {
        COPY_SLOTS[i * 2].store(c, Relaxed);
        COPY_SLOTS[i * 2 + 1].store(o, Relaxed);
    }
}

/// Classifies a resource address `at` as our COPY's object, the ORIGINAL's object,
/// or neither, by the nearest loaded object at or below it (like copy::Copy::holds).
fn classify(at: usize) -> &'static str {
    let mut best: Option<(usize, &'static str)> = None;
    for i in 0..3 {
        for (k, tag) in [(i * 2, "COPY"), (i * 2 + 1, "ORIG")] {
            let slot = COPY_SLOTS[k].load(Relaxed);
            if slot == 0 {
                continue;
            }
            let o: usize = get(slot).unwrap_or(0);
            if o != 0 && o <= at && at - o <= 0x0400_0000 && best.is_none_or(|b| o > b.0) {
                best = Some((o, tag));
            }
        }
    }
    best.map_or("other", |b| b.1)
}

/// The body of the table check (0xA34890 is a jump to it).
const CHECK: u32 = 0x00A3_48A0;
/// push rsi; push rdi; push rbx; sub rsp,0x50; mov rax,[rcx+8]; mov rdi,rcx
const CHECK_BYTES: [u8; 14] = [0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x50, 0x48, 0x8b, 0x41, 0x08, 0x48, 0x89, 0xcf];
/// The signature verify (RSA over the table ranges).
const VERIFY: u32 = 0x00DA_ED40;
/// sub rsp,0x48; mov r8b,[rdx]; movzx r9d,[rdx+2]; lea rax,[rsp+0x28]
const VERIFY_BYTES: [u8; 17] = [0x48, 0x83, 0xec, 0x48, 0x44, 0x8a, 0x02, 0x44, 0x0f, 0xb7, 0x4a, 0x02, 0x48, 0x8d, 0x44, 0x24, 0x28];
/// The "mount an archive from an in-memory buffer through a device" method (the runtime mount path).
const MOUNT: u32 = 0x00FA_87E0;
/// push rsi; push rdi; sub rsp,0x28; mov r8,[rcx+0x18]; lea rdi,[rcx+0x28]
const MOUNT_BYTES: [u8; 14] = [0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x4c, 0x8b, 0x41, 0x18, 0x48, 0x8d, 0x79, 0x28];
/// The resource-descriptor builder on the placement path (its output's block table traps when empty).
const BUILD: u32 = 0x050E_A770;
/// push r14; push rsi; push rdi; push rbx; sub rsp,0x48; mov rdx,[rcx]; mov r9d,[rcx+8]
const BUILD_BYTES: [u8; 16] = [0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x48, 0x48, 0x8b, 0x11, 0x44, 0x8b, 0x49, 0x08];
/// The dependent-resource binding loop (crashes on a null `[entry+0x30]` sub-pointer for our copy).
const BIND: u32 = 0x0046_9440;
/// push r15/r14/r13/r12; push rsi/rdi/rbx; sub rsp,0x20; mov rsi,rcx
const BIND_BYTES: [u8; 18] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x20, 0x48, 0x89, 0xce];
/// The id->entry getter the binding loop calls (rcx = descriptor table, edx = 22-bit id -> entry ptr).
const GETTER_RVA: usize = 0x0003_B530;
/// The descriptor-table base the loop passes to the getter (lea rdi target in every dl path).
const BIND_TABLE_RVA: usize = 0x0A92_E700;
/// The not-found `int3` in the relocation range-lookup 0x4DA62D0. NOP it so the not-found path
/// returns delta 0 (its own `xor eax,eax; ret`), leaving an already-absolute pointer unchanged
/// instead of asserting. Normal resources never hit not-found (their pointers are in the table),
/// so this is inert for them.
const RELOC_INT3: u32 = 0x04DA_6315;

// --- Phase 3 content-capture (log-only) -------------------------------------------------------
// Installed only when the trigger file `dlccap.on` is present. Logs the native content-pack
// dispatcher and the content-struct builder while the game loads its OWN packs, to learn the real
// pack-path, fileType, and content-struct layout. The setup2.xml schema and the mount-as device
// name are runtime-only (see phase3-native-dlc-plan.md); the real pack-paths captured here let us
// then read a genuine setup2.xml off disk. Prologue bytes verified against the EXE (pushes + sub
// only, no rip-relative instructions -> trivially relocatable).
/// Content-pack dispatcher 0x2759E60(rcx = content-struct, rdx = pack-path, r8d = fileType 0..3).
const DISPATCH: u32 = 0x0275_9E60;
/// push r15/r14/r13/r12; push rsi/rdi/rbp/rbx; sub rsp,0x328
const DISPATCH_BYTES: [u8; 19] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xec, 0x28, 0x03, 0x00, 0x00];
/// Content-struct builder/walker 0x275ABD0(rdx = content-struct: [+4] count, [+8] array, stride 0x10).
const CONTENT_BUILD: u32 = 0x0275_ABD0;
/// push r15/r14/r13/r12; push rsi/rdi/rbp/rbx; sub rsp,0x38
const CONTENT_BUILD_BYTES: [u8; 16] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x38];

static CHECK_TRAMP: AtomicUsize = AtomicUsize::new(0);
static VERIFY_TRAMP: AtomicUsize = AtomicUsize::new(0);
static MOUNT_TRAMP: AtomicUsize = AtomicUsize::new(0);
static BUILD_TRAMP: AtomicUsize = AtomicUsize::new(0);
static BIND_TRAMP: AtomicUsize = AtomicUsize::new(0);
static BIND_LOG: AtomicUsize = AtomicUsize::new(0);
static BIND_FIX: AtomicUsize = AtomicUsize::new(0);
static MOUNTS: AtomicUsize = AtomicUsize::new(0);
static SIGS: AtomicUsize = AtomicUsize::new(0);
static MOUNTED: AtomicUsize = AtomicUsize::new(0);

/// When set, `on_verify` returns `true` WITHOUT running the real RSA check (0xDAED40), so an UNSIGNED
/// archive mounts. `load_pack` turns this on only around its own `execute-all` call (scoped to OUR
/// pack's archive open), gated by the `sigbypass.on` trigger, and off again right after. Count of
/// bypassed verifies, for the log.
static SIG_BYPASS: AtomicBool = AtomicBool::new(false);
static SIGS_BYPASSED: AtomicUsize = AtomicUsize::new(0);

/// Turn the scoped signature bypass on/off (called by `memtest::load_pack` around `execute-all`).
pub fn set_sig_bypass(on: bool) {
    SIG_BYPASS.store(on, Relaxed);
}

/// (archive table checks, signature verifies, runtime mounts) so far, to see whether a call opened archives.
pub fn archive_counts() -> (usize, usize, usize) {
    (MOUNTS.load(Relaxed), SIGS.load(Relaxed), MOUNTED.load(Relaxed))
}
static SAID_PLAIN: AtomicUsize = AtomicUsize::new(0);
static BUILD_SEEN: AtomicUsize = AtomicUsize::new(0);
static ARMED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
static DISPATCH_TRAMP: AtomicUsize = AtomicUsize::new(0);
static CBUILD_TRAMP: AtomicUsize = AtomicUsize::new(0);
static DISPATCH_SEEN: AtomicUsize = AtomicUsize::new(0);
static CBUILD_SEEN: AtomicUsize = AtomicUsize::new(0);
static CAPTURE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
/// The content-manager singleton (dispatcher's rcx), stashed from the first native dispatch so our own
/// active register call can reuse it. Stable across a run (same address for every native pack).
static CONTENT_STRUCT: AtomicUsize = AtomicUsize::new(0);

/// Starts the resource-descriptor logging (called after our pack is mounted, so it does not flood).
pub fn arm() {
    ARMED.store(true, Relaxed);
}

/// Stands in for the resource-descriptor builder: once armed, logs the input (whose size/count feeds
/// the block table) so we can see whether the 0-block case comes in already empty. Then runs the real.
extern "system" fn on_build(rcx: usize, rdx: usize, r8: usize, r9: usize) -> usize {
    let real: extern "system" fn(usize, usize, usize, usize) -> usize = unsafe { core::mem::transmute(BUILD_TRAMP.load(Relaxed)) };
    if ARMED.load(Relaxed) {
        let n = BUILD_SEEN.fetch_add(1, Relaxed);
        if n < 150 {
            // Input: rcx -> {p0=[rcx], count=[rcx+8], p10=[rcx+0x10]}, sub=[p0+8].
            let p0 = unsafe { *(rcx as *const usize) };
            let count = unsafe { *((rcx + 8) as *const u32) };
            let p10 = unsafe { *((rcx + 0x10) as *const usize) };
            let sub = if p0 > 0x10000 { unsafe { *((p0 + 8) as *const usize) } } else { 0 };
            viper::log!("watcher: build #{n}: rcx {rcx:X} [rcx]={p0:X} count={count:X} [rcx+0x10]={p10:X} [[rcx]+8]={sub:X}");
            // Dump the builder input p0 and the resource header [p0+8], so a
            // native resource's data can be compared with ours (the dev 0x1148
            // copy). The crashing build is matched post-hoc by res= from the
            // crashlog. A valid RSC resource starts with a recognisable header;
            // a zlib stream / garbage means the read did not inflate+place it.
            let q = |a: usize| -> u64 { get::<u64>(a).unwrap_or(0xDEAD_DEAD_DEAD_DEAD) };
            if p0 > 0x10000 {
                viper::log!("watcher: build #{n}: p0=[{:X} {:X} {:X} {:X}]", q(p0), q(p0 + 8), q(p0 + 0x10), q(p0 + 0x18));
            }
            if sub > 0x10000 {
                let class = classify(sub);
                viper::log!(
                    "watcher: build #{n}: res={sub:X} class={class} hdr=[{:X} {:X} {:X} {:X} {:X} {:X}]",
                    q(sub), q(sub + 8), q(sub + 0x10), q(sub + 0x18), q(sub + 0x20), q(sub + 0x28)
                );
                // Current object values of our copy/original slots, read at THIS instant, so the
                // crashing build's res can be correlated with them in the same log line (no timing
                // gap). c = copy object, o = original object, per part 0..2.
                let sv = |k: usize| -> usize {
                    let a = COPY_SLOTS[k].load(Relaxed);
                    if a == 0 { 0 } else { get::<usize>(a).unwrap_or(0) }
                };
                viper::log!(
                    "watcher: build #{n}: objs c0={:X} o0={:X} c1={:X} o1={:X} c2={:X} o2={:X}",
                    sv(0), sv(1), sv(2), sv(3), sv(4), sv(5)
                );
            }
        }
    }
    real(rcx, rdx, r8, r9)
}

/// Field offsets each `dl` path of the binding loop resolves (the ids that reach the
/// `getter -> [entry] -> [entry+0x30] -> [entry]` deref). dl>2 only zero-fills, no deref.
fn bind_fields(dl: u8) -> &'static [usize] {
    match dl {
        0 => &[0x2c, 0x28, 0x30],
        1 => &[0x2c, 0x28],
        2 => &[0x2c],
        _ => &[],
    }
}

/// Pre-pass over the binding loop's input records: resolve each id through the real getter and,
/// where the resolved entry's `+0x30` sub-pointer is null (the exact deref the loop does WITHOUT a
/// null check -> the Run 5 crash), log it and rewrite that id's low 22 bits to the sentinel
/// (0x3FFFFF) so the original loop zero-fills the output field instead of dereferencing null.
/// Only acts on the would-crash case; normal resources never have a null here.
fn guard_bindings(s: usize, dl: u8) {
    let fields = bind_fields(dl);
    if fields.is_empty() {
        return;
    }
    let base = hooks::game_base();
    let tbl = base + BIND_TABLE_RVA;
    // The descriptor table must be live (the getter reads [tbl+0x38/0x40/0x60]).
    if get::<usize>(tbl + 0x60).unwrap_or(0) < 0x1_0000 {
        return;
    }
    let count = get::<u32>(s + 0x1c).unwrap_or(0) as usize;
    let in_base = get::<usize>(s + 0x20).unwrap_or(0);
    if count == 0 || in_base < 0x1_0000 {
        return;
    }
    let getter: extern "system" fn(usize, u32) -> usize = unsafe { core::mem::transmute(base + GETTER_RVA) };
    let mut fixed = 0usize;
    for i in 0..count.min(0x2_0000) {
        let rec = in_base + i * 0x110;
        for &off in fields {
            let raw = match get::<u32>(rec + off) {
                Some(v) => v,
                None => continue,
            };
            let id = raw & 0x003F_FFFF;
            if id == 0x003F_FFFF {
                continue; // already a sentinel
            }
            let result = getter(tbl, id);
            if result < 0x1_0000 {
                continue; // getter returned null (bit clear) -> loop's own null path, no crash
            }
            let entry = get::<usize>(result).unwrap_or(0);
            if entry < 0x1_0000 {
                continue; // [result]==0 -> loop's own null check catches it
            }
            let sub = get::<usize>(entry + 0x30).unwrap_or(1); // default non-zero: only act on a real 0
            if sub == 0 {
                if BIND_LOG.fetch_add(1, Relaxed) < 40 {
                    viper::log!(
                        "bind-guard: NULL [entry+0x30] dl={dl} rec#{i} off={off:X} id={id:X} result={result:X} entry={entry:X} class={} tbl=[base={:X} scale={:X} bits={:X}]",
                        classify(entry),
                        get::<usize>(tbl + 0x38).unwrap_or(0),
                        get::<u32>(tbl + 0x40).unwrap_or(0),
                        get::<usize>(tbl + 0x60).unwrap_or(0)
                    );
                }
                // SAFETY: rec+off is a readable 32-bit id the engine is about to resolve; setting its
                // low 22 bits to the sentinel makes the original loop zero-fill the field (its own
                // handling) rather than dereferencing the null sub-pointer and crashing.
                unsafe { ((rec + off) as *mut u32).write_unaligned((raw & 0xFFC0_0000) | 0x003F_FFFF) };
                fixed += 1;
            }
        }
    }
    if fixed != 0 && BIND_FIX.fetch_add(1, Relaxed) < 20 {
        viper::log!("bind-guard: neutralized {fixed} null binding(s) (dl={dl}, count={count})");
    }
}

/// Stands in for the binding loop: once armed, neutralizes any null `[entry+0x30]` so the loop
/// cannot crash, then runs the real loop.
extern "system" fn on_bind(rcx: usize, rdx: usize, r8: usize, r9: usize) -> usize {
    let real: extern "system" fn(usize, usize, usize, usize) -> usize = unsafe { core::mem::transmute(BIND_TRAMP.load(Relaxed)) };
    if ARMED.load(Relaxed) {
        guard_bindings(rcx, (rdx & 0xff) as u8);
    }
    real(rcx, rdx, r8, r9)
}

/// Reads up to 96 bytes of a path at `p` as text, trying narrow then wide (UTF-16).
fn path_text(p: usize) -> alloc::string::String {
    if p == 0 {
        return alloc::string::String::from("<null>");
    }
    // SAFETY: a path pointer the engine passed; we read at most 96 bytes and stop at a terminator.
    let bytes = unsafe { core::slice::from_raw_parts(p as *const u8, 96) };
    // Narrow if the second byte is non-zero printable-ish, wide if it is a zero (UTF-16 ASCII).
    if bytes.len() >= 2 && bytes[0] != 0 && bytes[1] == 0 {
        let mut s = alloc::string::String::new();
        let mut i = 0;
        while i + 1 < 96 {
            let c = bytes[i] as u16 | (bytes[i + 1] as u16) << 8;
            if c == 0 {
                break;
            }
            s.push(char::from_u32(c as u32).unwrap_or('?'));
            i += 2;
        }
        s
    } else {
        let end = bytes.iter().position(|&b| b == 0).unwrap_or(96);
        alloc::string::String::from_utf8_lossy(&bytes[..end]).into_owned()
    }
}

/// Stands in for the table check: counts the mount, logs plain tables, runs the real check.
extern "system" fn on_check(archive: usize) -> bool {
    let real: extern "system" fn(usize) -> bool = unsafe { core::mem::transmute(CHECK_TRAMP.load(Relaxed)) };
    let m = MOUNTS.fetch_add(1, Relaxed) + 1;
    let header = unsafe { *((archive + 8) as *const usize) };
    let cipher = if header != 0 { unsafe { *((header + 0x2e) as *const u8) } } else { 0xFF };
    // A line for the first mounts, with the running signature-verify count.
    if m <= 300 {
        viper::log!("watcher: mount #{m} (table cipher {cipher:02X}), signatures verified so far: {}", SIGS.load(Relaxed));
    }
    if cipher == 0 && SAID_PLAIN.fetch_add(1, Relaxed) < 8 {
        let magic = unsafe { *(header as *const u32) };
        viper::log!("watcher: PLAIN table at mount #{m} (magic {magic:08X})");
    }
    real(archive)
}

/// Stands in for the signature verify: counts it, then runs the real verify. When the scoped bypass is
/// on (set by `load_pack` around its own execute-all), returns `true` without the RSA check so an
/// UNSIGNED archive mounts — and never touches any other mount, because the bypass is on only for the
/// duration of OUR pack's archive open.
extern "system" fn on_verify(archive: usize, chunk: usize) -> bool {
    if SIG_BYPASS.load(Relaxed) {
        let n = SIGS_BYPASSED.fetch_add(1, Relaxed) + 1;
        viper::log!("watcher: signature bypass #{n} -> forcing verify=true (unsigned archive)");
        return true;
    }
    let real: extern "system" fn(usize, usize) -> bool = unsafe { core::mem::transmute(VERIFY_TRAMP.load(Relaxed)) };
    let s = SIGS.fetch_add(1, Relaxed) + 1;
    if s <= 300 {
        viper::log!("watcher: signature verified #{s} (mount #{} so far)", MOUNTS.load(Relaxed));
    }
    real(archive, chunk)
}

/// Stands in for the runtime mount: logs the mounting device and buffers, then runs the real mount.
/// `reader`: +8 = device, +0x18 / +0x28 = the in-memory buffers it mounts from.
extern "system" fn on_mount(reader: usize) -> usize {
    let real: extern "system" fn(usize) -> usize = unsafe { core::mem::transmute(MOUNT_TRAMP.load(Relaxed)) };
    let n = MOUNTED.fetch_add(1, Relaxed) + 1;
    if n <= 60 {
        let device = unsafe { *((reader + 8) as *const usize) };
        let (devvt, flag) = if device != 0 {
            (unsafe { *(device as *const usize) }, unsafe { *((device + 8) as *const u8) })
        } else {
            (0, 0xFF)
        };
        let base = hooks::game_base();
        let devvt_rva = devvt.wrapping_sub(base);
        let buf18 = unsafe { *((reader + 0x18) as *const usize) };
        let buf28 = unsafe { *((reader + 0x28) as *const usize) };
        viper::log!(
            "watcher: mount-from-buffer #{n}: device {device:X} (vtable rva {devvt_rva:X}, flag byte+8 {flag:02X}), buf18 {buf18:X}, buf28 {buf28:X}"
        );
    }
    real(reader)
}

/// Eight qwords at `s` as a hex window (for an as-yet-unknown struct header).
fn hdr8(s: usize) -> alloc::string::String {
    let q = |a: usize| -> u64 { get::<u64>(a).unwrap_or(0xDEAD_DEAD_DEAD_DEAD) };
    alloc::format!(
        "[{:X} {:X} {:X} {:X} {:X} {:X} {:X} {:X}]",
        q(s), q(s + 8), q(s + 0x10), q(s + 0x18), q(s + 0x20), q(s + 0x28), q(s + 0x30), q(s + 0x38)
    )
}

/// Reads up to `len` bytes at `at` as printable ASCII (non-printable -> '.', stops at NUL). Safe:
/// only reads when the whole range is mapped.
fn ascii_at(at: usize, len: usize) -> alloc::string::String {
    if at < 0x1_0000 || !readable(at, len) {
        return alloc::string::String::new();
    }
    // SAFETY: the full `len` range is readable (checked above).
    let bytes = unsafe { core::slice::from_raw_parts(at as *const u8, len) };
    let mut s = alloc::string::String::new();
    for &b in bytes {
        if b == 0 {
            break;
        }
        s.push(if (0x20..0x7f).contains(&b) { b as char } else { '.' });
    }
    s
}

/// Dumps a content-struct with an explicit layout (count at +`coff`, array at +`aoff`, entry `stride`).
/// Log-only, bounded. Each entry shows its first three qwords, the validity byte at +0xf, the +0 pointer
/// read as text where it looks like one, and the entry's own inline ASCII (names seen stored inline).
fn dump_struct(tag: &str, n: usize, s: usize, coff: usize, aoff: usize, stride: usize) {
    if s < 0x1_0000 {
        viper::log!("content-{tag} #{n}: struct {s:X} not readable");
        return;
    }
    viper::log!("content-{tag} #{n}: struct {s:X} hdr {}", hdr8(s));
    let count = get::<u32>(s + coff).unwrap_or(0) as usize;
    let array = get::<usize>(s + aoff).unwrap_or(0);
    if array < 0x1_0000 || count == 0 || count > 0x1_0000 {
        viper::log!("content-{tag} #{n}: count/array not plausible (count={count} array={array:X})");
        return;
    }
    viper::log!("content-{tag} #{n}: count={count} array={array:X} stride={stride:X}");
    let q = |a: usize| -> u64 { get::<u64>(a).unwrap_or(0xDEAD_DEAD_DEAD_DEAD) };
    for i in 0..count.min(24) {
        let e = array + i * stride;
        let p0 = get::<usize>(e).unwrap_or(0);
        let vb = get::<u8>(e + 0xf).unwrap_or(0);
        let ptxt = if p0 > 0x1_0000 && readable(p0, 2) { path_text(p0) } else { alloc::string::String::new() };
        let inl = ascii_at(e, core::cmp::min(stride, 0x30));
        viper::log!(
            "content-{tag} #{n}:   ent#{i}@{e:X} [{:X} {:X} {:X}] vb={vb:02X} ptr\"{ptxt}\" inl\"{inl}\"",
            q(e), q(e + 8), q(e + 0x10)
        );
    }
}

/// Stands in for the content-pack dispatcher: logs pack-path, fileType, and the content-struct, then
/// runs the real dispatcher. Capture-only; installed only with `dlccap.on`. SIX args: the dispatcher
/// reads two STACK args ([rsp+0x390]/[rsp+0x398] -> r12/rdi), so the stand-in must receive and forward
/// all six, or the recall corrupts them and the real dispatcher crashes.
extern "system" fn on_dispatch(rcx: usize, rdx: usize, r8: usize, r9: usize, a5: usize, a6: usize) -> usize {
    let real: extern "system" fn(usize, usize, usize, usize, usize, usize) -> usize = unsafe { core::mem::transmute(DISPATCH_TRAMP.load(Relaxed)) };
    // Stash the content-manager singleton the first time, so our active register call can reuse it.
    if CONTENT_STRUCT.load(Relaxed) == 0 && rcx > 0x1_0000 {
        CONTENT_STRUCT.store(rcx, Relaxed);
    }
    if CAPTURE.load(Relaxed) {
        let n = DISPATCH_SEEN.fetch_add(1, Relaxed);
        if n < 120 {
            let ft = r8 & 0xff;
            let path = if readable(rdx, 2) { path_text(rdx) } else { alloc::format!("<{rdx:X}>") };
            viper::log!("content-dispatch #{n}: fileType={ft} packpath=\"{path}\" (rdx={rdx:X}) struct(rcx)={rcx:X} r9={r9:X} a5={a5:X} a6={a6:X}");
            if n < 40 {
                dump_struct("dispatch", n, rcx, 0xc, 0x10, 0x200);
            }
        }
    }
    let ret = real(rcx, rdx, r8, r9, a5, a6);
    // In-context boot-injection experiment: register our pack from the content phase (gated by
    // `bootinject.on`, re-entrancy-guarded internally). Inert on a normal run.
    crate::memtest::boot_on_dispatch();
    ret
}

/// Stands in for the content-struct builder/walker: logs the content-struct (rdx), then runs the real.
/// The builder takes register args only (verified prologue), so four args are correct here.
extern "system" fn on_cbuild(rcx: usize, rdx: usize, r8: usize, r9: usize) -> usize {
    let real: extern "system" fn(usize, usize, usize, usize) -> usize = unsafe { core::mem::transmute(CBUILD_TRAMP.load(Relaxed)) };
    if CAPTURE.load(Relaxed) {
        let n = CBUILD_SEEN.fetch_add(1, Relaxed);
        if n < 40 {
            viper::log!("content-build #{n}: mgr(rcx)={rcx:X} struct(rdx)={rdx:X} r8={r8:X} r9={r9:X}");
            dump_struct("build", n, rdx, 4, 8, 0x10);
        }
    }
    real(rcx, rdx, r8, r9)
}

/// Whether to install the Phase 3 content-capture hooks (trigger file `dlccap.on`).
fn capture_on() -> bool {
    let dir = sys::exe_dir();
    sys::read_file(&sys::WidePath::join(&[&dir], "mods\\viper_appearance_menu\\dlccap.on"), 16).is_some()
}

/// Puts the watches in once. Called when the mod is loaded.
pub fn start() {
    if CHECK_TRAMP.load(Relaxed) != 0 {
        return;
    }
    let base = hooks::game_base();
    let size = hooks::game_size();
    // SAFETY: the bytes are checked first; each stand-in runs the real function through the trampoline.
    let a = unsafe { hooks::detour_prologue(base, size, CHECK, &CHECK_BYTES, on_check as *const c_void, Some(&CHECK_TRAMP)) };
    let b = unsafe { hooks::detour_prologue(base, size, VERIFY, &VERIFY_BYTES, on_verify as *const c_void, Some(&VERIFY_TRAMP)) };
    let c = unsafe { hooks::detour_prologue(base, size, MOUNT, &MOUNT_BYTES, on_mount as *const c_void, Some(&MOUNT_TRAMP)) };
    let d = unsafe { hooks::detour_prologue(base, size, BUILD, &BUILD_BYTES, on_build as *const c_void, Some(&BUILD_TRAMP)) };
    let e = unsafe { hooks::detour_prologue(base, size, BIND, &BIND_BYTES, on_bind as *const c_void, Some(&BIND_TRAMP)) };
    // X-guard: NOP the not-found int3 in the relocation range-lookup so already-absolute pointers
    // pass through unchanged (delta 0) instead of asserting. Inert for normal resources.
    let f = unsafe { hooks::patch_bytes(base, size, RELOC_INT3, &[0xCC], &[0x90], true) };
    viper::log!(
        "watcher: mounts {}, signature verify {}, mount-from-buffer {}, build {}, bind-guard {}, reloc-guard {}",
        if a.is_ok() { "watched" } else { "FAILED" },
        if b.is_ok() { "watched" } else { "FAILED" },
        if c.is_ok() { "watched" } else { "FAILED" },
        if d.is_ok() { "watched" } else { "FAILED" },
        if e.is_ok() { "installed" } else { "FAILED" },
        match &f { Ok(s) => alloc::format!("{s:?}"), Err(_) => alloc::string::String::from("FAILED") }
    );
    for (what, r) in [("table check", a), ("signature verify", b), ("mount-from-buffer", c), ("build", d), ("bind-guard", e)] {
        if let Err(e) = r {
            viper::log!("watcher: {what} not in place: {e}");
        }
    }
    if let Err(err) = &f {
        viper::log!("watcher: reloc-guard not in place: {err}");
    }
    // Diagnostic: report trigger resolution so a missing capture is debuggable from the log alone.
    {
        let dir = sys::exe_dir();
        let probe = |name: &str| sys::read_file(&sys::WidePath::join(&[&dir], &alloc::format!("mods\\viper_appearance_menu\\{name}")), 16).is_some();
        viper::log!(
            "watcher: trigger probe: exe_dir_len={} dlccap.on={} repoint.on={} disk.on={}",
            dir.len(), probe("dlccap.on"), probe("repoint.on"), probe("disk.on")
        );
    }
    // Phase 3: the content-pack dispatcher hook is ALWAYS installed — it stashes the content-manager
    // singleton (CONTENT_STRUCT) that the active register (register_pack) reuses, and it is inert on a
    // normal run (it only forwards). Verbose per-pack logging and the content-struct builder hook are
    // installed only with the `dlccap.on` trigger.
    CAPTURE.store(capture_on(), Relaxed);
    let g = unsafe { hooks::detour_prologue(base, size, DISPATCH, &DISPATCH_BYTES, on_dispatch as *const c_void, Some(&DISPATCH_TRAMP)) };
    viper::log!("watcher: content dispatcher {} (capture logging {})", if g.is_ok() { "hooked" } else { "FAILED" }, if CAPTURE.load(Relaxed) { "on" } else { "off" });
    if let Err(e) = g {
        viper::log!("watcher: content-dispatch not in place: {e}");
    }
    if capture_on() {
        let h = unsafe { hooks::detour_prologue(base, size, CONTENT_BUILD, &CONTENT_BUILD_BYTES, on_cbuild as *const c_void, Some(&CBUILD_TRAMP)) };
        viper::log!("watcher: content-struct builder {}", if h.is_ok() { "installed" } else { "FAILED" });
        if let Err(e) = h {
            viper::log!("watcher: content-builder not in place: {e}");
        }
    }
}

/// Whether the content-manager singleton has been captured (a native dispatch has run). The active
/// register needs it; poll this from an in-game timer before calling [`register_pack`].
pub fn content_ready() -> bool {
    CONTENT_STRUCT.load(Relaxed) != 0
}

/// Active content-pack register: calls the native dispatcher 0x2759E60 ourselves with our mounted
/// pack path, the stashed content-manager singleton, fileType=0, and the three optional args
/// (r9/a5/a6) null. The fileType-0 branch (0x2759FDB) null-checks r13(=r9) and r12(=a5) and tolerates
/// a null rdi(=a6) string ctor (native packs #0-#4 passed a6=0 without crashing), so all-null is the
/// minimal safe call. The dispatcher runs its own `0x58D3380(path)` check, builds `<path>/setup2.xml`
/// and confirms it resolves, then registers the pack's content into the singleton. `path` is a
/// NUL-terminated device mount (e.g. b"vipertest000:/\0"). Returns the dispatcher's result, or None if
/// the content-struct was not captured yet (needs `dlccap.on` so the hook saw a native dispatch).
pub fn register_pack(path: &[u8]) -> Option<usize> {
    let s = CONTENT_STRUCT.load(Relaxed);
    if s == 0 {
        viper::log!("register: content-struct not captured (need dlccap.on + a native dispatch first)");
        return None;
    }
    let base = hooks::game_base();
    let txt = path_text(path.as_ptr() as usize);
    // Content-struct entry count (struct+0xc), read before and after, so we can tell whether the
    // dispatcher actually ADDED our pack (count grows) rather than just returning 0 at a gate.
    let before = get::<u32>(s + 0xc).unwrap_or(0);
    viper::log!("register: calling dispatch(struct={s:X}, \"{txt}\", ft=0, r9=0, a5=0, a6=0) count={before}");
    // SAFETY: the dispatcher's 6-arg ABI is verified; calling the hooked entry re-enters our own logger,
    // which forwards to the real through the trampoline. All optional args are null (see doc comment).
    let f: extern "system" fn(usize, usize, usize, usize, usize, usize) -> usize =
        unsafe { core::mem::transmute(base + DISPATCH as usize) };
    let r = f(s, path.as_ptr() as usize, 0, 0, 0, 0);
    let after = get::<u32>(s + 0xc).unwrap_or(0);
    viper::log!(
        "register: dispatch -> {r:X} ({}); content-struct count {before} -> {after} ({})",
        if r != 0 { "OK" } else { "rejected/0" },
        if after > before { "ADDED" } else { "unchanged" }
    );
    Some(r)
}
