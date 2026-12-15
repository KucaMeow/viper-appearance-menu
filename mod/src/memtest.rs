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
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};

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

/// Whether to actually repoint a model's handle at our pack (trigger file `repoint.on`). Off = mount
/// the pack only, for inspecting it without streaming from it (so the game does not crash).
pub fn repoint_on() -> bool {
    let dir = sys::exe_dir();
    sys::read_file(&sys::WidePath::join(&[&dir], "mods\\viper_appearance_menu\\repoint.on"), 16).is_some()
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
