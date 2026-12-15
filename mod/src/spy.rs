//! Test: a "spy" archive device, to learn which device methods the engine uses to load a file.
//!
//! The spy is an object whose method table holds small thunks: each counts its call and jumps to
//! the same method of the real archive with the real archive in `rcx`. Method +0x78 (which gives
//! the archive behind a device) returns the spy itself, so later calls come to it too. A slot whose
//! file handle names the spy loads as before, and the counts show the methods that were used.

use core::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use viper_rt::engine::rd;
use viper_rt::link::game_addr;
use viper_rt::win32;

/// The device lists: `*(RVA 0x98D4B30)`, list 0 at +0x10 and list 1 (numbers from 0x3E8) at +0x20.
const DEVICES: u32 = 0x098D_4B30;
const METHODS: usize = 0x90;
const THUNK: usize = 32;
const ARCHIVE: usize = 0x78 / 8;

static COUNTS: AtomicUsize = AtomicUsize::new(0);

fn put<T>(at: usize, v: T) {
    // SAFETY: memory of our own allocation, or a game table checked by the caller.
    unsafe { (at as *mut T).write_unaligned(v) }
}

/// Makes the spy for the device of `handle` and gives back a handle on it for the same entry.
pub fn make(handle: u32) -> Option<u32> {
    let lists: usize = unsafe { rd(game_addr(DEVICES)) };
    let (second, device) = (handle >= 0x03E8_0000, (handle >> 16) as usize);
    let at = lists + 0x10 + usize::from(second) * 0x10;
    // SAFETY: the game's device lists. The second list has no count of its own: its devices run
    // up to the first empty place, and the places after it are zero (room for packs to come).
    let list = unsafe { rd::<usize>(at) };
    let count = if second { 0x1000 } else { unsafe { rd::<u32>(at + 8) as usize } };
    let index = if second { device - 0x3E8 } else { device };
    let real: usize = unsafe { rd(list + index * 8) };
    if real == 0 {
        return None;
    }
    // The archive behind the device (method +0x78; the usual one returns device+0x58).
    let vt: usize = unsafe { rd(real) };
    let get: extern "system" fn(usize) -> usize = unsafe { core::mem::transmute(rd::<usize>(vt + 0x78)) };
    let archive = get(real);
    let avt: usize = unsafe { rd(archive) };
    // A free place in the same list.
    let free = (1..count).find(|&i| unsafe { rd::<usize>(list + i * 8) == 0 && rd::<usize>(list + (i - 1) * 8) != 0 })?;
    let api = win32::api()?;
    // Layout: [device copy 0x60] [archive copy] [vtable] [thunks] [counts]. The copies keep every
    // field of the real ones (the runner reads some fields directly); only the archive's method
    // table is ours, and the device copy names the archive copy at +0x58.
    let (dev_len, arc_len) = (0x60, 0x400);
    let size = dev_len + arc_len + METHODS * 8 + METHODS * THUNK + METHODS * 4;
    // SAFETY: a fresh allocation of our own.
    let mem = unsafe { (api.virtual_alloc)(core::ptr::null(), size, win32::MEM_COMMIT | 0x2000, win32::PAGE_EXECUTE_READWRITE) } as usize;
    if mem == 0 {
        return None;
    }
    let (dev, arc) = (mem, mem + dev_len);
    let (table, code) = (arc + arc_len, arc + arc_len + METHODS * 8);
    let counts = code + METHODS * THUNK;
    // SAFETY: the real objects are live; our allocation is large enough.
    unsafe {
        core::ptr::copy_nonoverlapping(real as *const u8, dev as *mut u8, dev_len);
        core::ptr::copy_nonoverlapping(archive as *const u8, arc as *mut u8, arc_len);
    }
    put(dev + 0x58, arc);
    put(arc, table);
    let spy = dev;
    for i in 0..METHODS {
        let t = code + i * THUNK;
        put(table + i * 8, t);
        let mut c: alloc::vec::Vec<u8> = alloc::vec::Vec::new();
        // lock inc dword ptr [rip + to counts[i]]
        let next = t + 7;
        let rel = (counts + i * 4) as i64 - next as i64;
        c.extend_from_slice(&[0xF0, 0xFF, 0x05]);
        c.extend_from_slice(&(rel as i32).to_le_bytes());
        let target: usize = unsafe { rd(avt + i * 8) };
        // mov rcx, archive; mov rax, target; jmp rax
        c.extend_from_slice(&[0x48, 0xB9]);
        c.extend_from_slice(&(archive as u64).to_le_bytes());
        c.extend_from_slice(&[0x48, 0xB8]);
        c.extend_from_slice(&(target as u64).to_le_bytes());
        c.extend_from_slice(&[0xFF, 0xE0]);
        for (k, b) in c.iter().enumerate() {
            put(t + k, *b);
        }
    }
    let _ = ARCHIVE;
    COUNTS.store(counts, Relaxed);
    put(list + free * 8, spy);
    let number = if second { free + 0x3E8 } else { free };
    viper::log!("spy: device {device:X} (archive {archive:X}) seen through {spy:X} as device {number:X} (list place {free} of {count})");
    Some((number as u32) << 16 | (handle & 0xFFFF))
}

/// Logs the methods used so far.
pub fn report() {
    let counts = COUNTS.load(Relaxed);
    if counts == 0 {
        return;
    }
    let mut used = alloc::vec::Vec::new();
    for i in 0..METHODS {
        // SAFETY: our own allocation.
        let n = unsafe { rd::<u32>(counts + i * 4) };
        if n != 0 {
            used.push((i * 8, n));
        }
    }
    viper::log!("spy: methods used (offset, calls): {used:X?}");
}
