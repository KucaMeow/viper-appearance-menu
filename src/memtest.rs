//! Phase 1 test: mount our own RPF9 from a memory buffer, through the engine's own archive open.
//!
//! The engine resolves a path by its "prefix:" namespace. The "memory:" namespace reads an archive
//! straight from a raw buffer named in the path itself: `memory:$<hex address>,<size>` (a RAGE-style
//! device). Archives mounted this way are archive devices whose flag skips the signature check, so an
//! unsigned archive of ours should mount. This reads `mods\viper_appearance_menu\test.rpf`, copies it
//! into a buffer, and calls the open with such a path. Log-only: it reports whether the archive
//! mounted (the returned object is non-null and its handle at +0x18 is not -1). Nothing is patched.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

use viper_rt::engine::rd;
use viper_rt::hooks;
use viper_rt::link::game_addr;
use viper_rt::sys;
use viper_rt::win32;

/// Archive open: `(out*, path, header)` -> writes the archive pointer to `*out` (0 on failure).
const OPEN: u32 = 0x00FC_21C0;

/// The clothing store, the object->file table, and the device lists (to name an archive).
const STORE: u32 = 0x0A92_E700;
const FILES: u32 = 0x0ABC_C598;
const DEVLISTS: u32 = 0x098D_4B30;

/// Streaming device-record table: `*(RVA 0xA9246E8)`, an array of 0x868-byte records indexed by
/// device NUMBER; the model streamer resolves an entry's resource LOCATION through its device's
/// record (getter RVA 0x5181E40 = `table + dev*0x868`). A device that was REGISTERED AS A STREAMING
/// IMAGE (the content system's job at boot) has a populated record (1.0f floats, heap pointers at
/// unaligned offsets); a device that was only mounted has an all-zero record, and its handles resolve
/// to an empty resource block table ("model isn't known"). This is the exact gap we are probing.
const STREAM_TABLE: u32 = 0x0A92_46E8;
const STREAM_STRIDE: usize = 0x868;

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

/// The name string an archive device keeps at (reader +0): e.g. "memory:$..." or a pack path.
fn archive_name(device_number: u32) -> String {
    let lists: usize = match get(game_addr(DEVLISTS)) {
        Some(l) => l,
        None => return String::new(),
    };
    let idx = device_number as i64 - 0x3E8;
    if !(0..8000).contains(&idx) {
        return String::new();
    }
    let l1: usize = match get(lists + 0x20) {
        Some(a) => a,
        None => return String::new(),
    };
    let dev: usize = get(l1 + idx as usize * 8).unwrap_or(0);
    if dev == 0 {
        return String::new();
    }
    let reader: usize = get(dev + 0x38).unwrap_or(0);
    if reader == 0 || !readable(reader, 96) {
        return String::new();
    }
    // SAFETY: 96 readable bytes; stop at the NUL.
    let bytes = unsafe { core::slice::from_raw_parts(reader as *const u8, 96) };
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(0);
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

/// Logs the loaded store models with a file handle, and which archive each streams from. A diagnostic
/// to pick the source archive to copy for Phase 2 (stream a model from our own archive).
fn dump_store() {
    let at = game_addr(STORE);
    let (Some(base), Some(cap)) = (get::<u32>(at + 0x08), get::<u32>(at + 0x10)) else {
        viper::log!("memtest: store not where expected");
        return;
    };
    let (base, cap) = (base as usize, cap as usize);
    let Some(pool) = get::<usize>(at + 0x80) else { return };
    let Some(files) = get::<usize>(game_addr(FILES)) else { return };
    if !readable(pool, cap * 16) || !readable(files, (base + cap) * 4) {
        viper::log!("memtest: store tables not readable");
        return;
    }
    let mut shown = 0;
    for s in 0..cap {
        let key: u64 = get(pool + s * 16).unwrap_or(0);
        let slot: u32 = get(pool + s * 16 + 8).unwrap_or(u32::MAX);
        if key == 0 || key >= 0xFFFF_FFFE || slot as usize >= cap {
            continue;
        }
        let g = base + slot as usize;
        let fh: u32 = get(files + g * 4).unwrap_or(0);
        if fh == 0 || fh == u32::MAX {
            continue;
        }
        let name = archive_name(fh >> 16);
        viper::log!("memtest: store key {key:016X} handle {fh:08X} (dev {:X} ent {}) <- {name}", fh >> 16, fh & 0xFFFF);
        shown += 1;
        if shown >= 20 {
            break;
        }
    }
    viper::log!("memtest: store dump done ({shown} loaded models with a file)");
}

/// Puts our file into a committed buffer that lives for the process; returns (address, size).
fn load_buffer(bytes: &[u8]) -> Option<(usize, usize)> {
    let api = win32::api()?;
    let size = bytes.len();
    // SAFETY: a fresh read/write allocation of our own, intentionally leaked (the archive reads it).
    let mem = unsafe { (api.virtual_alloc)(core::ptr::null(), size, win32::MEM_COMMIT | win32::MEM_RESERVE, win32::PAGE_READWRITE) } as usize;
    if mem == 0 {
        return None;
    }
    // SAFETY: our allocation is `size` bytes.
    unsafe { core::ptr::copy_nonoverlapping(bytes.as_ptr(), mem as *mut u8, size) };
    Some((mem, size))
}

/// Opens an archive at `path` (a NUL-terminated byte string) and returns the archive pointer, or 0.
fn open(path: &[u8]) -> usize {
    let base = hooks::game_base();
    let f: extern "system" fn(*mut usize, *const u8, usize) -> usize = unsafe { core::mem::transmute(base + OPEN as usize) };
    let mut slot: usize = 0;
    f(&mut slot, path.as_ptr(), 0);
    slot
}

/// Sets our mounted archive up as a streamable pack, the way the engine's own mount does
/// (RVA 0x22372C0): build the packfile via the device vtable +0x08 method with ALL-ZERO args
/// `[device+8](device, &out, 0,0,0,0,0)`, then register it by calling the packfile vtable +0x3B8
/// method `[packfile+0x3B8](packfile, name)`. `name` is the pack's path/name (NUL-terminated).
/// Does NOT set device+0x58 by hand - the engine's sequence handles the streaming registration.
fn setup_pack(archive: usize, name: &[u8]) {
    let vt = unsafe { *(archive as *const usize) };
    let build: extern "system" fn(usize, *mut usize, usize, usize, usize, usize, usize) -> usize = unsafe { core::mem::transmute(*((vt + 8) as *const usize)) };
    let mut packfile: usize = 0;
    build(archive, &mut packfile, 0, 0, 0, 0, 0);
    if packfile == 0 {
        viper::log!("memtest: setup_pack: build returned no packfile");
        return;
    }
    let pvt = unsafe { *(packfile as *const usize) };
    let finalize: extern "system" fn(usize, *const u8) -> usize = unsafe { core::mem::transmute(*((pvt + 0x3b8) as *const usize)) };
    let fr = finalize(packfile, name.as_ptr());
    // The finalize registered and filled the packfile but left device+0x58 = 0; the model stream
    // resolver reads the packfile from device+0x58, so point it at our (now filled) packfile.
    if fr != 0 && unsafe { *((archive + 0x58) as *const usize) } == 0 {
        unsafe { (( archive + 0x58) as *mut usize).write(packfile) };
    }
    // Match the real pack's structural fields that our finalize left different (the entry tables are
    // already byte-identical): +0x28 = 2 (the ctor's value, found cleared), +0x60/+0x68 = 0.
    unsafe {
        ((packfile + 0x28) as *mut u32).write(2);
        ((packfile + 0x60) as *mut usize).write(0);
        ((packfile + 0x68) as *mut usize).write(0);
    }
    let dev58 = unsafe { *((archive + 0x58) as *const usize) };
    viper::log!("memtest: setup_pack: packfile {packfile:X}, finalize ret {fr:X}, device+0x58 now {dev58:X}, +0x28 set to 2");
}

/// Resolves a mounted device NUMBER (e.g. 1148) to its device-object pointer via DEVLISTS, the same
/// way [`archive_name`] and [`swap_source_device`] do (`DEVLISTS -> +0x20 -> l1[dev-0x3E8]`).
fn device_object(device_number: u32) -> Option<usize> {
    let lists: usize = get(game_addr(DEVLISTS))?;
    let idx = device_number as i64 - 0x3E8;
    if !(0..8000).contains(&idx) {
        return None;
    }
    let l1: usize = get(lists + 0x20)?;
    let dev: usize = get(l1 + idx as usize * 8)?;
    (dev != 0).then_some(dev)
}

/// TEST (streaming-index registration): run the engine's own streamable-packfile registration
/// ([`setup_pack`]: build the packfile via device vtable +0x08, finalize via packfile vtable +0x3B8,
/// point device+0x58 at it) on a device that was already mounted through the NATIVE content path.
/// The native mount creates the device but leaves it un-finalized for streaming (device+0x58 = 0), so
/// its entries never enter the resource stores and a name64 lookup can't find them. This completes
/// that step so our archive's drawable becomes resolvable by its own name64 - no repoint.
/// Logs device+0x58 first (diagnostic): if it is already non-zero the native mount DID finalize and
/// the gap is the global name index instead, so we only log and leave it.
pub fn finalize_mounted_device(device_number: u32) -> bool {
    let Some(dev) = device_object(device_number) else {
        viper::log!("finalize: dev {device_number:X} object not found in DEVLISTS");
        return false;
    };
    let vt: usize = get(dev).unwrap_or(0);
    let pf0: usize = get(dev + 0x58).unwrap_or(0);
    let name = archive_name(device_number);
    viper::log!("finalize: dev {device_number:X} obj {dev:X} vtable {vt:X} +0x58 {pf0:X} name \"{name}\"");
    if pf0 != 0 {
        viper::log!("finalize: dev {device_number:X} ALREADY has a packfile (native mount finalized it); gap is the global name index, not device+0x58 - leaving as-is");
        return true;
    }
    if vt == 0 || !readable(vt, 0x3C0) {
        viper::log!("finalize: dev {device_number:X} vtable not readable; refusing to call it");
        return false;
    }
    // Pack name for the finalize = the device's own mount path, ending in '/'.
    let mut pn: Vec<u8> = if name.is_empty() { b"custom_rpf:".to_vec() } else { name.into_bytes() };
    if !matches!(pn.last(), Some(b'/') | Some(b'\\')) {
        pn.push(b'/');
    }
    pn.push(0);
    setup_pack(dev, &pn);
    true
}

/// Reads device `dev`'s 0x868 streaming record and logs whether it is POPULATED (registered as a
/// streaming image) or ALL-ZERO (only mounted). Returns `Some(true)` populated, `Some(false)` zero,
/// `None` if the table/record is unreadable (device out of the table's range). The decisive check
/// for whether our native content-execute path (run #4) ALSO performs the streaming-image
/// registration, or only opens the archive device.
pub fn dump_stream_record(dev: u32, label: &str) -> Option<bool> {
    let table: usize = get(game_addr(STREAM_TABLE))?;
    if table == 0 {
        viper::log!("streamrec: table *(A9246E8) is null");
        return None;
    }
    let rec = table + dev as usize * STREAM_STRIDE;
    if !readable(rec, STREAM_STRIDE) {
        viper::log!("streamrec: {label} dev {dev:X} rec {rec:X} NOT readable (device out of table range)");
        return None;
    }
    let mut nz = 0u32;
    let mut i = 0;
    while i < STREAM_STRIDE / 8 {
        if get::<u64>(rec + i * 8).unwrap_or(0) != 0 {
            nz += 1;
        }
        i += 1;
    }
    let h0: u64 = get(rec).unwrap_or(0);
    let h1: u64 = get(rec + 8).unwrap_or(0);
    let h2: u64 = get(rec + 16).unwrap_or(0);
    let h3: u64 = get(rec + 24).unwrap_or(0);
    let populated = nz > 0;
    viper::log!(
        "streamrec: {label} dev {dev:X} rec {rec:X} nz-qwords={nz}/{} head=[{h0:016X} {h1:016X} {h2:016X} {h3:016X}] -> {}",
        STREAM_STRIDE / 8,
        if populated { "POPULATED" } else { "ALL-ZERO" }
    );
    Some(populated)
}

/// Finds a device that is actively streamed from (a loaded model's source pack), to serve as a
/// known-POPULATED reference when checking whether OUR device got a streaming record. Scans the
/// clothing store like [`dump_store`] and returns the first real source-archive device number.
pub fn first_streamed_device() -> Option<u32> {
    let at = game_addr(STORE);
    let base = get::<u32>(at + 0x08)? as usize;
    let cap = get::<u32>(at + 0x10)? as usize;
    // Bound base/cap so a transient/garbage store (e.g. mid-load, before the store is sized) can never
    // drive the scan or `readable` into a multi-minute loop (the 178 s black screen seen in run #1).
    if cap == 0 || cap > 300_000 || base > 300_000 {
        return None;
    }
    let pool = get::<usize>(at + 0x80)?;
    let files = get::<usize>(game_addr(FILES))?;
    if !readable(pool, cap * 16) || !readable(files, (base + cap) * 4) {
        return None;
    }
    let mut s = 0;
    while s < cap {
        let key: u64 = get(pool + s * 16).unwrap_or(0);
        let slot: u32 = get(pool + s * 16 + 8).unwrap_or(u32::MAX);
        if key != 0 && key < 0xFFFF_FFFE && (slot as usize) < cap {
            let g = base + slot as usize;
            let fh: u32 = get(files + g * 4).unwrap_or(0);
            if fh != 0 && fh != u32::MAX && (fh >> 16) != 0 {
                return Some(fh >> 16);
            }
        }
        s += 1;
    }
    None
}

/// Whether to run the streaming-record check (trigger file `streamrec.on`): after mounting our pack
/// through the native content path, read device 0x868 records to see whether that path also
/// registered our archive as a streaming image.
pub fn streamrec_on() -> bool {
    let dir = sys::exe_dir();
    sys::read_file(&sys::WidePath::join(&[&dir], "mods\\viper_appearance_menu\\streamrec.on"), 16).is_some()
}

/// Whether to actually repoint a model's handle at our pack (trigger file `repoint.on`). Off = mount
/// the pack only, for inspecting it without streaming from it (so the game does not crash).
pub fn repoint_on() -> bool {
    let dir = sys::exe_dir();
    sys::read_file(&sys::WidePath::join(&[&dir], "mods\\viper_appearance_menu\\repoint.on"), 16).is_some()
}

/// TEST: whether to retarget the base mask's catalogue model id to our own unique name64
/// (trigger file `newid.on`), proving native id-resolution from our archive without repoint.
pub fn newid_on() -> bool {
    let dir = sys::exe_dir();
    sys::read_file(&sys::WidePath::join(&[&dir], "mods\\viper_appearance_menu\\newid.on"), 16).is_some()
}

/// The new name64 to retarget the base mask to (trigger file `newid.hex`, a `0x..` or bare hex u64).
/// Default = asset_id("plaguemask_viper_000_hc_un_full") = 0xA1872158B0A9E0CE, the name64 of the entry
/// in our test archive `mask_newid.rpf`.
pub fn newid_value() -> u64 {
    let dir = sys::exe_dir();
    let dflt = 0xA187_2158_B0A9_E0CE;
    let Some(bytes) = sys::read_file(
        &sys::WidePath::join(&[&dir], "mods\\viper_appearance_menu\\newid.hex"), 64) else { return dflt };
    let Some(s) = core::str::from_utf8(&bytes).ok() else { return dflt };
    let s = s.trim().trim_start_matches("0x").trim_start_matches("0X");
    u64::from_str_radix(s, 16).unwrap_or(dflt)
}

/// Optional override for the entry index the repoint targets inside our archive (trigger file
/// `entry.idx`, a decimal or `0x..` number). Our minimal mask_only.rpf holds the mask at row 0,
/// unlike the full source pack where it sits at `old & 0xFFFF`. Returns None when absent/unparsable,
/// so the caller keeps the original low-16 entry.
pub fn custom_entry_index() -> Option<u32> {
    let dir = sys::exe_dir();
    let bytes = sys::read_file(
        &sys::WidePath::join(&[&dir], "mods\\viper_appearance_menu\\entry.idx"), 64)?;
    let s = core::str::from_utf8(&bytes).ok()?;
    let s = s.trim();
    if let Some(h) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u32::from_str_radix(h, 16).ok()
    } else {
        s.parse::<u32>().ok()
    }
}

/// Whether to auto-register our test pack at game start (trigger file `register.on`). Off = only the
/// manual F7 action registers it. Keeps the in-boot auto path opt-in while it is under test.
pub fn auto_register_on() -> bool {
    let dir = sys::exe_dir();
    sys::read_file(&sys::WidePath::join(&[&dir], "mods\\viper_appearance_menu\\register.on"), 16).is_some()
}

/// Our test source archive's device number once mounted: 0 = not tried, 0xFFFF_FFFF = tried, failed.
static SRC_DEV: AtomicU32 = AtomicU32::new(0);

/// Mounts `test_src.rpf` (a byte-copy of a real model pack) from memory once, and returns the device
/// number the engine gave it (archive+0x0C), so a copied model's file handle can be repointed into
/// it. Returns None when the file is absent or the mount failed. Called in game (store populated),
/// not at load, so it does not disturb startup.
pub fn mount_src_device() -> Option<u32> {
    match SRC_DEV.load(Relaxed) {
        0 => {}
        0xFFFF_FFFF => return None,
        d => return Some(d),
    }
    SRC_DEV.store(0xFFFF_FFFF, Relaxed);
    let dir = sys::exe_dir();
    // Disk path (test): mount the mod folder from disk and open the archive through it, so the read
    // goes through a disk-backed device (which builds the resource block table). Our copy is signed,
    // so the disk device's signature check passes. Chosen by the trigger file `disk.on`.
    let disk = sys::read_file(&sys::WidePath::join(&[&dir], "mods\\viper_appearance_menu\\disk.on"), 16).is_some();
    // The path we open (kept, NUL-terminated, to reuse as the pack name in the finalize step).
    let name: alloc::vec::Vec<u8> = if disk {
        // The game folder as a narrow string (it is ASCII), then the mod folder under it.
        let g: alloc::string::String = dir.iter().take_while(|&&c| c != 0).map(|&c| c as u8 as char).collect();
        let folder = format!("{}\\mods\\viper_appearance_menu", g.trim_end_matches(['/', '\\']));
        let r = viper_rt::engine::files::mount_folder("vamt:/", &folder);
        viper::log!("memtest: mount_folder vamt:/ -> {folder}: {}", if r.is_ok() { "ok" } else { "err" });
        b"vamt:/test_src.rpf\0".to_vec()
    } else {
        let path = sys::WidePath::join(&[&dir], "mods\\viper_appearance_menu\\test_src.rpf");
        let bytes = sys::read_file(&path, 256 << 20)?;
        let (addr, size) = load_buffer(&bytes)?;
        format!("memory:${addr:016X},{size}\0").into_bytes()
    };
    let archive = open(&name);
    if archive == 0 || unsafe { *((archive + 0x18) as *const u64) } == u64::MAX {
        viper::log!("memtest: test_src.rpf mount failed (disk={disk})");
        return None;
    }
    // The device number the engine assigned (used as the high 16 bits of a file handle).
    let dev = unsafe { *((archive + 0x0c) as *const u16) } as u32;
    // The pack name for the finalize must be a mount point ending in '/' (not a file path).
    let mut pack_name: alloc::vec::Vec<u8> = name[..name.len() - 1].to_vec();
    if !matches!(pack_name.last(), Some(b'/') | Some(b'\\')) {
        pack_name.push(b'/');
    }
    pack_name.push(0);
    setup_pack(archive, &pack_name);
    SRC_DEV.store(dev, Relaxed);
    let pf = unsafe { *((archive + 0x58) as *const usize) };
    viper::log!("memtest: test_src.rpf mounted (disk={disk}), device {dev:X}, archive {archive:X}, packfile {pf:X}");
    crate::watcher::arm();
    Some(dev)
}

/// Whether to redirect the whole source pack device at our byte-copy (trigger `devswap.on`), so the
/// engine streams the model AND all its same-pack dependencies from our archive, not a mix.
pub fn devswap_on() -> bool {
    let dir = sys::exe_dir();
    sys::read_file(&sys::WidePath::join(&[&dir], "mods\\viper_appearance_menu\\devswap.on"), 16).is_some()
}

/// Points the whole source pack device `src_dev` at our mounted byte-copy (its device object replaces
/// the source's slot in the device list), so EVERY resource the engine would stream from the source
/// pack -- the model AND all its same-pack dependencies -- comes from our archive instead. Tests the
/// hypothesis that a mixed source (model from us, dependencies from the original) is what makes the
/// built resource inconsistent. Requires [`mount_src_device`] to have run (its device is the target).
/// Returns false if the device lists are not where expected.
pub fn swap_source_device(src_dev: u32) -> bool {
    let our = SRC_DEV.load(Relaxed);
    if our == 0 || our == 0xFFFF_FFFF {
        return false;
    }
    let (Some(lists), Some(l1)) = (
        get::<usize>(game_addr(DEVLISTS)),
        get::<usize>(game_addr(DEVLISTS)).and_then(|l| get::<usize>(l + 0x20)),
    ) else {
        return false;
    };
    let _ = lists;
    let (si, oi) = (src_dev as i64 - 0x3E8, our as i64 - 0x3E8);
    if !(0..8000).contains(&si) || !(0..8000).contains(&oi) {
        return false;
    }
    let (src_slot, our_slot) = (l1 + si as usize * 8, l1 + oi as usize * 8);
    if !readable(src_slot, 8) || !readable(our_slot, 8) {
        return false;
    }
    // SAFETY: both slots were checked readable; the source pack's device object is replaced by ours.
    let our_dev_obj: usize = unsafe { rd(our_slot) };
    let prev: usize = unsafe { rd(src_slot) };
    unsafe { (src_slot as *mut usize).write(our_dev_obj) };
    viper::log!("devswap: src dev {src_dev:X} slot {prev:X} -> our dev {our:X} obj {our_dev_obj:X}");
    true
}

/// Walks the mounted-device list cheaply (the pointer array read a page at a time, every access
/// guarded) and calls `f(device_number, name)` for each live archive; stops early when `f` returns
/// true. Safe on the home thread: a per-entry `readable`/VirtualQuery over 8000 slots froze the game
/// (~30 s) under emulation, so the array is bulk-checked per 4 KiB page instead.
fn for_each_device(mut f: impl FnMut(u32, &str) -> bool) {
    let Some(lists) = get::<usize>(game_addr(DEVLISTS)) else { return };
    let Some(l1) = get::<usize>(lists + 0x20) else { return };
    let mut buf = [0u8; 96];
    // Readable regions already queried: devices live in a few heap regions, so caching them turns
    // ~2 VirtualQuery calls per device (~7 s per walk under emulation) into a handful per walk.
    let mut ok: Vec<(usize, usize)> = Vec::new();
    let mut fast = |p: usize, len: usize| -> bool {
        if ok.iter().any(|&(b, e)| p >= b && p + len <= e) {
            return true;
        }
        if !readable(p, len) {
            return false;
        }
        if let Some(r) = sys::query(p) {
            if r.base + r.size >= p + len && ok.len() < 512 {
                ok.push((r.base, r.base + r.size));
            }
        }
        true
    };
    for i in 0..8000usize {
        // Guard the pointer array one page (512 entries) at a time, not per entry.
        if i % 512 == 0 && !readable(l1 + i * 8, 512 * 8) {
            break;
        }
        // SAFETY: the 512-entry page was just checked readable.
        let dev: usize = unsafe { rd(l1 + i * 8) };
        if dev == 0 || !fast(dev + 0x38, 8) {
            continue;
        }
        // SAFETY: dev+0x38 checked readable.
        let reader: usize = unsafe { rd(dev + 0x38) };
        if reader == 0 || !fast(reader, 96) {
            continue;
        }
        // SAFETY: 96 readable bytes; copy out and stop at the NUL.
        unsafe { core::ptr::copy_nonoverlapping(reader as *const u8, buf.as_mut_ptr(), 96) };
        let end = buf.iter().position(|&b| b == 0).unwrap_or(96);
        let name = core::str::from_utf8(&buf[..end]).unwrap_or("");
        if f(0x3E8 + i as u32, name) {
            break;
        }
    }
}

/// The device number of a mounted archive whose name contains `needle`, found via [`for_each_device`].
pub fn device_by_name(needle: &str) -> Option<u32> {
    let mut found = None;
    for_each_device(|dev, name| {
        if name.contains(needle) {
            found = Some(dev);
            true
        } else {
            false
        }
    });
    found
}

/// Extra-content manager pointer slot and the native pack-load steps that follow AddPack
/// (byte-checked, see notes/research/pack-load-consolidated.md):
/// find entry by name hash, ReadSetup (state 0 -> 1), Mount (1 -> 2), execute ALL changeset groups.
const PACK_MGR: u32 = 0x099A_A6C0;
const PACK_FIND: u32 = 0x0275_4A50; // (count, array, hash) -> entry or 0
const PACK_READ_SETUP: u32 = 0x0275_7EC0; // (entry) -> bool
const PACK_MOUNT: u32 = 0x0275_8180; // (entry) -> bool (state == 2)
const PACK_EXEC_ALL: u32 = 0x0275_AEF0; // (mgr, name hash) -> bool

/// Lowercase Jenkins one-at-a-time hash (the game's name hash).
fn joaat(s: &str) -> u32 {
    let mut h: u32 = 0;
    for c in s.bytes() {
        h = h.wrapping_add(c.to_ascii_lowercase() as u32);
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h.wrapping_add(h << 15)
}

/// Whether to run the native pack-load steps after AddPack (trigger `packload.on`).
pub fn pack_load_on() -> bool {
    let dir = sys::exe_dir();
    sys::read_file(&sys::WidePath::join(&[&dir], "mods\\viper_appearance_menu\\packload.on"), 16).is_some()
}

/// Whether to bypass the archive signature check during OUR pack's changeset execute (trigger
/// `sigbypass.on`): lets an UNSIGNED archive mount through the native content path. Scoped to the
/// execute-all call only, so no other mount is affected (see `watcher::set_sig_bypass`).
pub fn sig_bypass_on() -> bool {
    let dir = sys::exe_dir();
    sys::read_file(&sys::WidePath::join(&[&dir], "mods\\viper_appearance_menu\\sigbypass.on"), 16).is_some()
}

/// After AddPack registered pack `name`, drive the rest of the native load: ReadSetup, Mount and
/// execute every changeset group of the pack (what the engine does for its own packs). Stops at the
/// first failed step, because executing a changeset on an unmounted pack hits an engine int3.
/// Returns true when all groups were executed.
/// The engine's 16-byte small string at `at`: inline when the sign bit of byte 15 is set, else a pointer.
fn sso(at: usize) -> String {
    let Some(tag) = get::<u8>(at + 15) else { return String::new() };
    let (p, max) = if tag & 0x80 != 0 { (at, 15) } else { (get::<usize>(at).unwrap_or(0), 120) };
    if p == 0 || !readable(p, max) {
        return String::new();
    }
    // SAFETY: `max` bytes at `p` were just checked readable.
    let b = unsafe { core::slice::from_raw_parts(p as *const u8, max) };
    let end = b.iter().position(|&c| c == 0).unwrap_or(max);
    String::from_utf8_lossy(&b[..end]).into_owned()
}

/// The extra-content manager and the entry of pack `name` in it, if the pack is registered.
fn pack_entry(name: &str) -> Option<(usize, usize)> {
    let mgr = get::<usize>(game_addr(PACK_MGR)).filter(|&m| m > 0x1_0000)?;
    let (count, array) = (get::<u32>(mgr + 0xc)?, get::<usize>(mgr + 0x10)?);
    // SAFETY: game lookup with a byte-checked signature; arguments are the live manager's list.
    let find: extern "system" fn(u32, usize, u32) -> usize = unsafe { core::mem::transmute(game_addr(PACK_FIND)) };
    let entry = find(count, array, joaat(name));
    (entry != 0).then_some((mgr, entry))
}

pub fn load_pack(name: &str) -> bool {
    let hash = joaat(name);
    let Some((mgr, entry)) = pack_entry(name) else {
        viper::log!("packload: {name} ({hash:08X}) not in manager (or manager not ready)");
        return false;
    };
    let state = |e: usize| get::<u32>(e + 0x1e0).unwrap_or(0xFFFF_FFFF);
    let groups = get::<u16>(entry + 0x160).unwrap_or(0);
    viper::log!("packload: {name} entry {entry:X} state {} kind {} groups {groups}", state(entry), get::<u32>(entry + 0x1d8).unwrap_or(0));
    let read: extern "system" fn(usize) -> u8 = unsafe { core::mem::transmute(game_addr(PACK_READ_SETUP)) };
    let r = read(entry);
    let groups = get::<u16>(entry + 0x160).unwrap_or(0);
    viper::log!("packload: read setup -> {r}; state {} groups {groups}", state(entry));
    if r == 0 {
        return false;
    }
    let mount: extern "system" fn(usize) -> u8 = unsafe { core::mem::transmute(game_addr(PACK_MOUNT)) };
    let m = mount(entry);
    let st = state(entry);
    viper::log!("packload: mount -> {m}; state {st}");
    if m == 0 || st != 2 {
        viper::log!("packload: not mounted; NOT executing changesets (would hit an engine int3)");
        return false;
    }
    viper::log!("packload: executed records before {}", get::<u16>(entry + 0x1f0).unwrap_or(0));
    // A changeset with a file list runs only when manager +0x14c == 2 or +0x151 == 1 (0x2756ff2).
    viper::log!(
        "packload: mgr +14c {} +151 {}; root \"{}\" common \"{}\" target \"{}\"",
        get::<u32>(mgr + 0x14c).unwrap_or(0xFFFF_FFFF),
        get::<u8>(mgr + 0x151).unwrap_or(0xFF),
        sso(entry + 0x8),
        sso(entry + 0x18),
        sso(entry + 0x28)
    );
    let before = crate::watcher::archive_counts();
    // Scoped signature bypass: let an UNSIGNED archive mount through the native path. On only around
    // this execute-all (our pack's own archive open), so no other mount is affected.
    let bypass = sig_bypass_on();
    if bypass {
        viper::log!("packload: SIGNATURE BYPASS on for this execute-all (sigbypass.on)");
        crate::watcher::set_sig_bypass(true);
    }
    let exec: extern "system" fn(usize, u32) -> u8 = unsafe { core::mem::transmute(game_addr(PACK_EXEC_ALL)) };
    let e = exec(mgr, hash);
    if bypass {
        crate::watcher::set_sig_bypass(false);
    }
    let after = crate::watcher::archive_counts();
    viper::log!("packload: execute all groups -> {e}; executed records {}", get::<u16>(entry + 0x1f0).unwrap_or(0));
    viper::log!("packload: archive checks/verifies/mounts {before:?} -> {after:?}");
    e != 0
}

/// The nested `test_src.rpf` device once our `custom_rpf` content pack is registered.
static CUSTOM_DEV: AtomicU32 = AtomicU32::new(0);

/// Registers the `custom_rpf` content pack through the engine's OWN content path and returns the
/// device the engine gave the nested `test_src.rpf` (the changeset's RPF_FILE), so a fresh copy's file
/// handle can be repointed to stream from it. The point of the experiment: unlike the raw mount in
/// [`mount_src_device`] (which crashed because the resource block table was never built), going through
/// the content dispatcher is expected to make the engine build the block table. Steps: mount the loose
/// pack folder as `custom_rpf:/` (so setup2.xml resolves), call the content dispatcher, then locate the
/// nested archive. Memoized; called in game (content manager up).
pub fn register_custom_rpf() -> Option<u32> {
    match CUSTOM_DEV.load(Relaxed) {
        0 => {}
        0xFFFF_FFFF => return None,
        d => return Some(d),
    }
    CUSTOM_DEV.store(0xFFFF_FFFF, Relaxed);
    if !crate::watcher::content_ready() {
        viper::log!("register: custom_rpf: content manager not captured yet (needs dlccap.on)");
        return None;
    }
    // Already registered (boot-inject): a second dispatch is rejected and costs ~7 s, so skip it.
    if pack_entry("custom_rpf").is_some() {
        viper::log!("register: custom_rpf already registered; no second dispatch");
    } else {
        if !mount_custom_rpf() {
            return None;
        }
        let r = crate::watcher::register_pack(b"custom_rpf:/\0");
        viper::log!("register: custom_rpf dispatcher -> {r:?}");
    }
    if pack_load_on() {
        load_pack("custom_rpf");
    }
    // One walk: find the nested archive, and log related names plus the last live devices (newly
    // mounted archives go to the end), to see under what name the changeset's RPF_FILE appears.
    let mut found = None;
    let mut last: Vec<(u32, String)> = Vec::new();
    let mut live = 0u32;
    for_each_device(|dev, name| {
        live += 1;
        if name.contains("test_src.rpf") && found.is_none() {
            found = Some(dev);
        }
        if name.contains("custom_rpf") || name.contains("test_src") || name.contains("vamt") {
            viper::log!("register:   related dev {dev:X} <- {name}");
        }
        if last.len() == 8 {
            last.remove(0);
        }
        last.push((dev, String::from(name)));
        false
    });
    viper::log!("register: {live} live devices; last ones:");
    for (dev, name) in &last {
        viper::log!("register:   dev {dev:X} <- {name}");
    }
    match found {
        Some(dev) => {
            CUSTOM_DEV.store(dev, Relaxed);
            viper::log!("register: custom_rpf nested test_src.rpf at device {dev:X}");
            crate::watcher::arm();
            Some(dev)
        }
        None => {
            viper::log!("register: custom_rpf: nested test_src.rpf device NOT found");
            None
        }
    }
}

/// Whether to run the in-context boot-injection experiment (trigger `bootinject.on`): register our
/// `custom_rpf` pack from INSIDE the content phase (the first native content dispatch), on the content
/// thread with the singleton live and the placement/DirectStorage path active -- unlike the post-boot
/// F7 path. The hypothesis: with our pack in the content-manager list before the engine runs its own
/// changeset-execute pass, the engine mounts our RPF_FILE (`test_src.rpf`) itself, building the resource
/// block table the post-boot repoint never got. Log-only, no repoint, so it cannot crash the stream.
pub fn boot_inject_on() -> bool {
    let dir = sys::exe_dir();
    sys::read_file(&sys::WidePath::join(&[&dir], "mods\\viper_appearance_menu\\bootinject.on"), 16).is_some()
}

/// Done-once guard for the in-context register, a re-entrancy guard (our register call re-enters the
/// dispatcher hook), and the device the engine gave our nested `test_src.rpf` once it appears.
static BOOT_DONE: AtomicBool = AtomicBool::new(false);
static BOOT_BUSY: AtomicBool = AtomicBool::new(false);
static BOOT_DEV: AtomicU32 = AtomicU32::new(0);

/// Called from the content-pack dispatcher hook AFTER each real native dispatch (so we run in the
/// content phase, on the content thread). First call: mount `custom_rpf:/` and register our pack
/// through the native dispatcher, in-context. Later calls: poll for the engine having mounted our
/// nested `test_src.rpf` through its own changeset-execute (the step the post-boot path lacked).
/// Gated by `bootinject.on`; performs no repoint, so it is safe to leave armed.
pub fn boot_on_dispatch() {
    if !boot_inject_on() {
        return;
    }
    // Our register call below re-enters the (hooked) dispatcher -> this hook; don't recurse.
    if BOOT_BUSY.load(Relaxed) {
        return;
    }
    if !BOOT_DONE.swap(true, Relaxed) {
        BOOT_BUSY.store(true, Relaxed);
        viper::log!("boot-inject: content phase reached; registering custom_rpf in-context");
        if mount_custom_rpf() {
            let r = crate::watcher::register_pack(b"custom_rpf:/\0");
            viper::log!("boot-inject: in-context dispatcher -> {r:?}");
        }
        BOOT_BUSY.store(false, Relaxed);
        return;
    }
    // Subsequent dispatches: did the engine's changeset-execute mount our RPF_FILE yet?
    if BOOT_DEV.load(Relaxed) == 0 {
        if let Some(dev) = device_by_name("test_src.rpf") {
            BOOT_DEV.store(dev, Relaxed);
            viper::log!("boot-inject: test_src.rpf MOUNTED at device {dev:X} (engine changeset-execute did it)");
        }
    }
}

/// Mounts a mod-folder RPF9 (`file`) from a memory buffer UNSIGNED (open header=0 skips the signature
/// check) and registers it under the device mount `mount` (e.g. "vipertest000:/"), the way the engine's
/// own pack mount does, so `<mount>setup2.xml` resolves for the content dispatcher. Returns true on a
/// successful mount. Called on the home thread (an in-game action), not at load.
pub fn mount_pack_as(file: &str, mount: &str) -> bool {
    let dir = sys::exe_dir();
    let path = sys::WidePath::join(&[&dir], &format!("mods\\viper_appearance_menu\\{file}"));
    let Some(bytes) = sys::read_file(&path, 256 << 20) else {
        viper::log!("register: no {file}");
        return false;
    };
    let Some((addr, size)) = load_buffer(&bytes) else {
        viper::log!("register: {file}: could not allocate buffer");
        return false;
    };
    let open_path = format!("memory:${addr:016X},{size}\0");
    let archive = open(open_path.as_bytes());
    if archive == 0 || unsafe { *((archive + 0x18) as *const u64) } == u64::MAX {
        viper::log!("register: {file}: unsigned mount failed");
        return false;
    }
    // Register the packfile under the chosen device mount (NUL-terminated).
    let mut name: Vec<u8> = mount.as_bytes().to_vec();
    name.push(0);
    setup_pack(archive, &name);
    let dev = unsafe { *((archive + 0x0c) as *const u16) } as u32;
    viper::log!("register: {file} mounted as {mount} (dev {dev:X}, archive {archive:X}, {size} bytes)");
    true
}

/// Mounts a loose folder under the mod dir (`mods\viper_appearance_menu\<sub>`) as device `prefix`
/// (e.g. "vipertest000:/") via the engine's proven folder-device mount, so `<prefix>setup2.xml`
/// resolves as a real loose file. Used to test whether the content dispatcher accepts our pack once
/// its setup2.xml is path-resolvable (safe: reuses mount_folder, no raw-device poking). Returns true
/// on a successful mount.
pub fn mount_pack_folder(sub: &str, prefix: &str) -> bool {
    let dir = sys::exe_dir();
    let g: String = dir.iter().take_while(|&&c| c != 0).map(|&c| c as u8 as char).collect();
    let folder = format!("{}\\mods\\viper_appearance_menu\\{sub}", g.trim_end_matches(['/', '\\']));
    match viper_rt::engine::files::mount_folder(prefix, &folder) {
        Ok(()) => {
            viper::log!("register: mount_folder {prefix} -> {folder}: ok");
            true
        }
        Err(e) => {
            viper::log!("register: mount_folder {prefix} -> {folder}: err {e:?}");
            false
        }
    }
}

/// Mounts the `custom_rpf` folder under the pack's own device and the two devices the engine
/// substitutes for `$(common)` / `$(target)` in its changesets (`<dev>_common:/`, `<dev>_platform:/`,
/// seen in game). Without them `$(target)/test_src.rpf` resolves to a missing device and the engine's
/// changeset execute never opens the archive.
fn mount_custom_rpf() -> bool {
    let root = mount_pack_folder("custom_rpf", "custom_rpf:/");
    let platform = mount_pack_folder("custom_rpf", "custom_rpf_platform:/");
    let common = mount_pack_folder("custom_rpf", "custom_rpf_common:/");
    root && platform && common
}

/// Tries to mount one file from memory; logs the outcome.
fn try_one(dir: &[u16], name: &str) {
    let path = sys::WidePath::join(&[dir], &format!("mods\\viper_appearance_menu\\{name}"));
    let Some(bytes) = sys::read_file(&path, 64 << 20) else {
        viper::log!("memtest: no {name} (skipping)");
        return;
    };
    let Some((addr, size)) = load_buffer(&bytes) else {
        viper::log!("memtest: {name}: could not allocate the buffer");
        return;
    };
    viper::log!("memtest: {name} {size} bytes at {addr:X}; magic {:02X?}", &bytes[..4.min(bytes.len())]);
    // Try the two memory-device path forms seen in the engine's strings.
    for form in [format!("memory:${addr:016X},{size}\0"), format!("memory:${addr:016X},{size},{size}\0")] {
        let archive = open(form.as_bytes());
        let handle = if archive != 0 { unsafe { *((archive + 0x18) as *const u64) } } else { u64::MAX };
        let ok = archive != 0 && handle != u64::MAX;
        viper::log!("memtest: {name}: open \"{}\" -> archive {archive:X}, handle {handle:X} => {}", &form[..form.len() - 1], if ok { "MOUNTED" } else { "failed" });
        if ok {
            let reader = unsafe { *((archive + 0x28) as *const usize) };
            viper::log!("memtest: {name}: mounted ok; archive+0x28 reader {reader:X}");
            return;
        }
    }
}

/// Reads the test archives and tries to mount each from memory. Called when the mod is loaded, but
/// only when the trigger file `mods\viper_appearance_menu\memtest.on` is present: the mount puts our
/// archives into the pack device list, which can disturb world streaming and hang loading, so it is
/// off by default now that Phase 1 is proven.
pub fn start() {
    let dir = sys::exe_dir();
    let trigger = sys::WidePath::join(&[&dir], "mods\\viper_appearance_menu\\memtest.on");
    if sys::read_file(&trigger, 16).is_none() {
        let _ = (try_one as fn(&[u16], &str), dump_store as fn());
        let _ = Vec::<u8>::new();
        return;
    }
    viper::log!("memtest: trigger present; mounting test archives");
    try_one(&dir, "test_real.rpf");
    try_one(&dir, "test.rpf");
    dump_store();
}
