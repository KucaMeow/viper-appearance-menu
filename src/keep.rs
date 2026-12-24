//! Gives a character a piece of clothing for good, so the game's own wardrobe has it.
//!
//! The game shows a piece in the wardrobe when three things are there: the piece has a row in the item database,
//! the wardrobe's list names it, and the character's inventory holds it. Most clothes of the game (those of
//! people in the street) and all pieces of packs have neither row nor place in the list, and a second database file
//! would replace the game's own. So both are added while the game runs, copied from a piece of the same kind that
//! has them. Only the inventory is saved by the game.
//!
//! What was kept is written down (`wardrobe.txt`), as the game drops a saved item that has no row when a save is
//! loaded: the row is there as soon as the game asks for it. A piece whose pack is gone gets no row, so the game
//! drops it and nothing else happens; it is given again when the pack is back.
//!
//! How the item database, the lists and the inventory work was learned from VISE (`core/src/native_items.cpp`,
//! MIT, licenses/VISE-LICENSE).

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::safe_mem;

pub const FILE: &str = "wardrobe.txt";
/// The most pieces that are kept, for all characters together.
pub const MOST: usize = 256;

/// Each main character has a wardrobe list of their own among the game's item lists: whose, and which.
const WARDROBES: [(u64, u32); 2] = [(0xFBF1_DAE4_1545_B75D, 0x5843_69CB), (0x6B13_B6B4_3F95_9856, 0xD1F7_F979)];
/// The wardrobe's section of whole outfits.
const OUTFITS: u32 = 0x0EBA_FD9B;
const ENTRY: usize = 0x18;
const LISTS_MOST: u16 = 4096;

const UI_ROW: usize = 0x30;
const UI_LABEL: usize = 0x18;
const UI_RECORD: usize = 0x18;
const NAME: u32 = 0x7318_6832;
const OTHER_NAME: u32 = 0x00DC_A6E6;

/// Tables of the database that are sorted by their first number: where they are in it, and a row's length.
const UI: (usize, usize) = (0x110, UI_ROW);
const TINT: (usize, usize) = (0xC8, 0x0C);

/// A piece a character keeps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kept {
    /// Whose it is: the character's model.
    pub model: u64,
    pub hash: u32,
    pub style: u32,
    /// The piece of the game its row and its place are copied from (itself, when it has both).
    pub like: u32,
    pub label: String,
}

/// `model \t piece \t style \t like \t name` per line.
pub fn parse(text: &str) -> Vec<Kept> {
    let mut out: Vec<Kept> = Vec::new();
    for l in text.trim_start_matches('\u{FEFF}').lines() {
        let f: Vec<&str> = l.splitn(5, '\t').collect();
        let [model, hash, style, like, label] = f[..] else { continue };
        let hex = |s: &str| u32::from_str_radix(s.trim(), 16).ok();
        let (Ok(model), Some(hash), Some(style), Some(like)) = (u64::from_str_radix(model.trim(), 16), hex(hash), hex(style), hex(like)) else {
            continue;
        };
        if hash != 0 && like != 0 {
            put(&mut out, Kept { model, hash, style, like, label: label.trim().to_string() });
        }
    }
    out
}

pub fn format(list: &[Kept]) -> String {
    list.iter()
        .map(|k| format!("{:016X}\t{:08X}\t{:08X}\t{:08X}\t{}\n", k.model, k.hash, k.style, k.like, k.label.replace(['\t', '\n', '\r'], " ")))
        .collect()
}

/// Notes a piece; a character keeps it in one style. `false`: there is no room.
pub fn put(list: &mut Vec<Kept>, new: Kept) -> bool {
    if let Some(k) = list.iter_mut().find(|k| k.model == new.model && k.hash == new.hash) {
        *k = new;
        return true;
    }
    if list.len() >= MOST {
        return false;
    }
    list.push(new);
    true
}

/// Reads game memory; `None` when it isn't there.
fn rd<T: Copy>(at: usize) -> Option<T> {
    safe_mem::try_read(at)
}

/// An array of the game: where it is, and how many it holds.
fn array(at: usize) -> Option<(usize, u16)> {
    let (p, n) = (rd::<usize>(at)?, rd::<u16>(at + 8)?);
    if n == 0 {
        return Some((0, 0));
    }
    (safe_mem::valid_range(p, 8) && p % 4 == 0).then_some((p, n))
}

fn bytes(at: usize, len: usize) -> Option<Vec<u8>> {
    let mut v = alloc::vec![0u8; len];
    safe_mem::try_read_bytes(at, &mut v).then_some(v)
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// Memory of the game's own allocator, so that the game may free what it is given.
type Alloc<'a> = &'a dyn Fn(usize) -> Option<usize>;

fn store(alloc: Alloc<'_>, data: &[u8]) -> Option<usize> {
    let at = alloc(data.len())?;
    safe_mem::try_write_bytes(at, data).then_some(at)
}

/// Puts a longer array in an old one's place: first where it is, then how many, so a reader sees one or the other.
fn publish(at: usize, new: usize, count: u16) -> bool {
    let old = rd::<u16>(at + 8).unwrap_or(0);
    let room = rd::<u16>(at + 10).unwrap_or(0);
    safe_mem::try_write_bytes(at, &new.to_le_bytes())
        && safe_mem::try_write_bytes(at + 8, &count.to_le_bytes())
        && (room < old || safe_mem::try_write_bytes(at + 10, &count.to_le_bytes()))
}

/// The lists of a character's wardrobe (where each one's array is) outside of whole outfits, with what they hold.
pub fn lists(db: usize, model: u64) -> Vec<(usize, Vec<u8>)> {
    let mut out = Vec::new();
    let Some(wardrobe) = WARDROBES.iter().find(|w| w.0 == model).map(|w| w.1) else { return out };
    let Some((sets, n)) = array(db + 0x10).filter(|a| a.1 < LISTS_MOST) else { return out };
    for i in 0..n as usize {
        let set = sets + i * 0x28;
        if rd::<u32>(set) != Some(wardrobe) {
            continue;
        }
        let mut open: Vec<(usize, u32)> = nodes(set + 8).into_iter().map(|n| (n, 0)).collect();
        let mut left = 4096;
        while let Some((node, depth)) = open.pop() {
            left -= 1;
            if left == 0 {
                break;
            }
            if rd::<u32>(node).is_none_or(|k| k == OUTFITS) {
                continue;
            }
            if let Some((at, n)) = array(node + 0x28).filter(|a| a.1 > 0 && a.1 < LISTS_MOST) {
                if let Some(b) = bytes(at, n as usize * ENTRY) {
                    out.push((node + 0x28, b));
                }
            }
            if depth < 10 {
                open.extend(nodes(node + 0x18).into_iter().map(|n| (n, depth + 1)));
            }
        }
    }
    out
}

fn nodes(at: usize) -> Vec<usize> {
    let Some((p, n)) = array(at).filter(|a| a.1 < LISTS_MOST) else { return Vec::new() };
    (0..n as usize).filter_map(|i| rd::<usize>(p + i * 8)).filter(|&n| safe_mem::valid_range(n, 0x38)).collect()
}

fn names(list: &[u8]) -> impl Iterator<Item = u32> + '_ {
    list.chunks_exact(ENTRY).map(|e| u32_at(e, 0))
}

/// Lists `hash` right after `like`. `false`: `like` isn't listed, or there was no memory.
fn list_after(lists: &[(usize, Vec<u8>)], hash: u32, like: u32, alloc: Alloc<'_>) -> bool {
    for (at, list) in lists {
        let Some(i) = names(list).position(|h| h == like) else { continue };
        let end = (i + 1) * ENTRY;
        let mut new = Vec::with_capacity(list.len() + ENTRY);
        new.extend_from_slice(&list[..end]);
        new.extend_from_slice(&hash.to_le_bytes());
        new.extend_from_slice(&list[i * ENTRY + 4..end]);
        new.extend_from_slice(&list[end..]);
        let count = (new.len() / ENTRY) as u16;
        return store(alloc, &new).is_some_and(|p| publish(*at, p, count));
    }
    false
}

/// Takes `hash` out of the lists.
fn unlist(lists: &[(usize, Vec<u8>)], hash: u32, alloc: Alloc<'_>) {
    for (at, list) in lists {
        if !names(list).any(|h| h == hash) {
            continue;
        }
        let new: Vec<u8> = list.chunks_exact(ENTRY).filter(|e| u32_at(e, 0) != hash).flatten().copied().collect();
        let count = (new.len() / ENTRY) as u16;
        // Shorter: first how many, then where.
        if let Some(p) = store(alloc, if new.is_empty() { &[0; ENTRY] } else { &new }) {
            let _ = safe_mem::try_write_bytes(at + 8, &count.to_le_bytes()) && publish(*at, p, count);
        }
    }
}

/// Where `key` is in a sorted table, or would be: its place, and whether it is there.
fn find(table: usize, count: u16, len: usize, key: u32) -> Option<(usize, bool)> {
    let (mut lo, mut hi) = (0, count as usize);
    while lo < hi {
        let mid = (lo + hi) / 2;
        if rd::<u32>(table + mid * len)? < key {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    Some((lo, lo < count as usize && rd::<u32>(table + lo * len)? == key))
}

fn row(mgr: usize, (at, len): (usize, usize), key: u32) -> Option<Vec<u8>> {
    let (p, n) = array(mgr + at)?;
    let (i, there) = find(p, n, len, key)?;
    there.then(|| bytes(p + i * len, len))?
}

/// Adds a row (its key first) to a sorted table that doesn't have it.
fn add_row(mgr: usize, (at, len): (usize, usize), new: &[u8], alloc: Alloc<'_>) -> bool {
    let Some((p, n)) = array(mgr + at).filter(|a| a.1 < u16::MAX) else { return false };
    let Some((i, false)) = find(p, n, len, u32_at(new, 0)) else { return false };
    let Some(old) = (if n == 0 { Some(Vec::new()) } else { bytes(p, n as usize * len) }) else { return false };
    let mut all = Vec::with_capacity(old.len() + len);
    all.extend_from_slice(&old[..i * len]);
    all.extend_from_slice(new);
    all.extend_from_slice(&old[i * len..]);
    store(alloc, &all).is_some_and(|q| publish(mgr + at, q, n + 1))
}

/// A copy of the texts and pictures of `like` for `hash`, called `name` (a text's number).
fn ui_copy(src: &[u8], like: u32, hash: u32, name: u32, alloc: Alloc<'_>) -> Option<Vec<u8>> {
    let mut out = src.to_vec();
    out[..4].copy_from_slice(&hash.to_le_bytes());
    if u32_at(src, 8) == like {
        out[8..12].copy_from_slice(&hash.to_le_bytes());
    }
    let list = |at: usize| {
        let p = u64::from_le_bytes(src[at..at + 8].try_into().ok()?) as usize;
        Some((p, u16::from_le_bytes([src[at + 8], src[at + 9]]) as usize)).filter(|l| l.1 <= 512)
    };
    // The arrays are the copy's own, so the game can free both.
    let place = |out: &mut Vec<u8>, at: usize, p: usize, n: usize| {
        out[at..at + 8].copy_from_slice(&p.to_le_bytes());
        out[at + 8..at + 10].copy_from_slice(&(n as u16).to_le_bytes());
        out[at + 10..at + 12].copy_from_slice(&(n as u16).to_le_bytes());
    };
    let (p, n) = list(0x10)?;
    let mut labels = if n == 0 { Vec::new() } else { bytes(p, n * UI_LABEL)? };
    if !labels.chunks_exact(UI_LABEL).any(|l| u32_at(l, 0) == NAME) {
        let mut l = [0u8; UI_LABEL];
        l[..4].copy_from_slice(&NAME.to_le_bytes());
        labels.extend_from_slice(&l);
    }
    for l in labels.chunks_exact_mut(UI_LABEL) {
        let texts = if matches!(u32_at(l, 0), NAME | OTHER_NAME) {
            name.to_le_bytes().to_vec()
        } else {
            let (p, n) = (u64::from_le_bytes(l[8..16].try_into().ok()?) as usize, u16::from_le_bytes([l[16], l[17]]) as usize);
            match n {
                0 => Vec::new(),
                1..=512 => bytes(p, n * 4)?,
                _ => return None,
            }
        };
        let p = if texts.is_empty() { 0 } else { store(alloc, &texts)? };
        let n = (texts.len() / 4) as u16;
        l[8..16].copy_from_slice(&p.to_le_bytes());
        l[16..18].copy_from_slice(&n.to_le_bytes());
        l[18..20].copy_from_slice(&n.to_le_bytes());
    }
    let n = labels.len() / UI_LABEL;
    place(&mut out, 0x10, store(alloc, &labels)?, n);
    let (p, n) = list(0x20)?;
    let p = if n == 0 { 0 } else { store(alloc, &bytes(p, n * UI_RECORD)?)? };
    place(&mut out, 0x20, p, n);
    Some(out)
}

/// What keeping a piece came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Given {
    Now,
    Already,
}

#[cfg(all(not(test), target_os = "windows", target_arch = "x86_64"))]
pub use runtime::*;

#[cfg(all(not(test), target_os = "windows", target_arch = "x86_64"))]
mod runtime {
    use super::*;
    use alloc::boxed::Box;
    use alloc::collections::BTreeSet;
    use core::ffi::c_void;
    use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, AtomicUsize, Ordering};
    use viper_rt::{hooks, sys};

    /// Pointers of the game: the item database, and the item lists.
    const DATABASE: usize = 0x0ABB_75A0;
    const SETS: usize = 0x0ABB_8E50;

    /// Functions of the game that are called or watched, with the bytes they begin with.
    const LOOKUP: (u32, &[u8]) = (0x00B1_ED80, &[0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x89, 0xD6, 0x48, 0x89, 0xCF]);
    const UNLOCKS: [(u32, &[u8]); 3] = [
        (0x044D_2510, &[0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x8B, 0x3D]),
        (0x0150_0390, &[0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x8B, 0x3D]),
        (0x020F_4290, &[0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x8B, 0x3D]),
    ];
    /// As many of those bytes as are moved to make room for the jump.
    const MOVED: usize = 6;
    const TEXT: (u32, &[u8]) = (0x0375_D280, &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x40, 0x45, 0x31, 0xC9, 0x31, 0xF6]);
    const FACTORY: (u32, &[u8]) = (0x02EB_AE30, &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x30, 0x48, 0x8B, 0x79, 0x60]);
    const ALLOC: (u32, &[u8]) = (0x04D9_C140, &[0x48, 0x89, 0xC8, 0x48, 0x89, 0xD1, 0x48, 0x89, 0xC2, 0xE9]);
    const INVENTORY: (u32, &[u8]) = (0x02ED_E700, &[0x48, 0x8B, 0x05]);
    const ID_FIND: (u32, &[u8]) = (0x0541_6470, &[0x48, 0x83, 0x3A, 0x00, 0x74, 0x18, 0x48, 0x83, 0x7A, 0x08, 0x00, 0x49, 0x89, 0xD0]);
    const ID_ADD: (u32, &[u8]) = (0x0179_1CF0, &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x30]);
    const PIECE_THERE: (u32, &[u8]) = (0x01A6_7880, &[0x48, 0x83, 0xEC, 0x28, 0xE8]);
    /// Methods, checked against the objects' own tables.
    const SET_COUNT: usize = 0x02EB_B700;
    const ADD_CHILD: usize = 0x02EB_B590;

    /// The slot every kind of clothing also has; the other one is the kind's own.
    const ANY_SLOT: u32 = 0x1B69_504D;
    /// The first number of the names given here; the last three digits are the piece's place in the table.
    const TEXTS: u32 = 0xA99E_4000;
    /// The ID of an item given here: this, then the piece's hash. The same every time.
    const ID: (u64, u64) = (0x8000_0000_0000_0000, 0x414D_5744_0000_0000);

    #[allow(clippy::declare_interior_mutable_const)]
    const N: AtomicU32 = AtomicU32::new(0);
    #[allow(clippy::declare_interior_mutable_const)]
    const P: AtomicUsize = AtomicUsize::new(0);
    /// The kept pieces, for the game's threads: never taken out, only switched off.
    static HASHES: [AtomicU32; MOST] = [N; MOST];
    static LIKES: [AtomicU32; MOST] = [N; MOST];
    static OFF: [AtomicU32; MOST] = [N; MOST];
    /// Rows made for them; the game's items point at them, so they stay.
    static ROWS: [AtomicUsize; MOST] = [P; MOST];
    #[allow(clippy::declare_interior_mutable_const)]
    const T: AtomicPtr<u8> = AtomicPtr::new(core::ptr::null_mut());
    static NAMES: [AtomicPtr<u8>; MOST] = [T; MOST];
    static COUNT: AtomicUsize = AtomicUsize::new(0);

    static LOOKUP_ON: AtomicUsize = AtomicUsize::new(0);
    static UNLOCK_ON: [AtomicUsize; 3] = [P; 3];
    static TEXT_ON: AtomicUsize = AtomicUsize::new(0);
    static TRIED: AtomicBool = AtomicBool::new(false);
    static TEXT_TRIED: AtomicBool = AtomicBool::new(false);
    static READY: AtomicBool = AtomicBool::new(false);

    type Lookup = unsafe extern "win64" fn(usize, u32) -> usize;
    type Unlock = unsafe extern "win64" fn(u32, u32) -> u8;

    fn starts(f: (u32, &[u8])) -> bool {
        bytes(hooks::game_base() + f.0 as usize, f.1.len()).is_some_and(|b| b == f.1)
    }

    fn at(f: (u32, &[u8])) -> usize {
        hooks::game_base() + f.0 as usize
    }

    fn known(hash: u32) -> Option<usize> {
        let n = COUNT.load(Ordering::Acquire);
        (0..n).find(|&i| HASHES[i].load(Ordering::Relaxed) == hash)
    }

    /// Whether the game has the piece itself (its pack is loaded).
    pub fn piece_there(hash: u32) -> bool {
        if !starts(PIECE_THERE) {
            return false;
        }
        // SAFETY: the function begins as expected; it only looks the piece up.
        let f: unsafe extern "win64" fn(u8, u32) -> u8 = unsafe { core::mem::transmute(at(PIECE_THERE)) };
        unsafe { f(0, hash) != 0 }
    }

    /// The row made for a kept piece, from its like's. The game may ask on any thread.
    fn own_row(mgr: usize, hash: u32) -> usize {
        let Some(i) = known(hash) else { return 0 };
        let there = ROWS[i].load(Ordering::Acquire);
        if there != 0 {
            return there + 8;
        }
        if !piece_there(hash) {
            return 0;
        }
        // SAFETY: the game's own lookup, on the database it was called for.
        let f: Lookup = unsafe { core::mem::transmute(LOOKUP_ON.load(Ordering::Acquire)) };
        let like = LIKES[i].load(Ordering::Relaxed);
        let from = unsafe { f(mgr, like) };
        let Some(mut row) = (from != 0).then(|| rd::<[u32; 26]>(from - 8)).flatten().filter(|r| r[0] == like) else { return 0 };
        // The row's key, the item and its piece.
        (row[0], row[4], row[12]) = (hash, hash, hash);
        let new = Box::into_raw(Box::new(Row(row))) as usize;
        match ROWS[i].compare_exchange(0, new, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => new + 8,
            Err(other) => {
                // SAFETY: made just above, and nobody else has seen it.
                drop(unsafe { Box::from_raw(new as *mut Row) });
                other + 8
            }
        }
    }

    #[repr(C, align(16))]
    struct Row([u32; 26]);

    unsafe extern "win64" fn on_lookup(mgr: usize, hash: u32) -> usize {
        let f: Lookup = core::mem::transmute(LOOKUP_ON.load(Ordering::Acquire));
        match f(mgr, hash) {
            0 if mgr != 0 => own_row(mgr, hash),
            r => r,
        }
    }

    /// The wardrobe shows only what is unlocked.
    unsafe fn unlock<const I: usize>(hash: u32, arg: u32) -> u8 {
        let f: Unlock = core::mem::transmute(UNLOCK_ON[I].load(Ordering::Acquire));
        match f(hash, arg) {
            0 => u8::from(known(hash).is_some_and(|i| OFF[i].load(Ordering::Relaxed) == 0)),
            r => r,
        }
    }
    unsafe extern "win64" fn on_visible(hash: u32, arg: u32) -> u8 {
        unlock::<0>(hash, arg)
    }
    unsafe extern "win64" fn on_unlocked(hash: u32, arg: u32) -> u8 {
        unlock::<1>(hash, arg)
    }
    unsafe extern "win64" fn on_flag(hash: u32, arg: u32) -> u8 {
        unlock::<2>(hash, arg)
    }

    unsafe extern "win64" fn on_text(ctx: usize, hash: u32, raw: u32) -> *const u8 {
        if hash & 0xFFFF_F000 == TEXTS {
            if let Some(p) = NAMES.get((hash & 0xFFF) as usize).map(|n| n.load(Ordering::Acquire)).filter(|p| !p.is_null()) {
                return p;
            }
        }
        let f: unsafe extern "win64" fn(usize, u32, u32) -> *const u8 = core::mem::transmute(TEXT_ON.load(Ordering::Acquire));
        f(ctx, hash, raw)
    }

    fn watch(f: (u32, &[u8]), moved: usize, to: *const c_void, orig: &AtomicUsize) -> bool {
        let first = rd::<u8>(at(f));
        // Another mod's jump is followed; else the function must be the one expected.
        if !matches!(first, Some(0xE9 | 0xFF)) && !starts(f) {
            viper::log!("keep: {:#x} isn't the function expected", f.0);
            return false;
        }
        // SAFETY: the start was checked, and the replacement has the function's signature.
        match unsafe { crate::wardrobe_native::detour_or_chain_rva(f.0, &f.1[..moved], to as usize, orig) } {
            Ok(_) => true,
            Err(e) => {
                viper::log!("keep: {:#x} not watched: {e}", f.0);
                false
            }
        }
    }

    /// Watches the lookups. Done once, and only when a piece is kept: other mods may count on untouched code.
    fn prepare() -> bool {
        if TRIED.swap(true, Ordering::AcqRel) {
            return READY.load(Ordering::Acquire);
        }
        let calls = [FACTORY, ALLOC, INVENTORY, ID_FIND, ID_ADD, PIECE_THERE];
        if hooks::game_base() == 0 || !calls.iter().all(|&f| starts(f)) {
            viper::log!("keep: another version of the game: nothing can be kept");
            return false;
        }
        let ok = watch(LOOKUP, MOVED, on_lookup as *const c_void, &LOOKUP_ON)
            && watch(UNLOCKS[0], MOVED, on_visible as *const c_void, &UNLOCK_ON[0])
            && watch(UNLOCKS[1], MOVED, on_unlocked as *const c_void, &UNLOCK_ON[1])
            && watch(UNLOCKS[2], MOVED, on_flag as *const c_void, &UNLOCK_ON[2]);
        READY.store(ok, Ordering::Release);
        ok
    }

    /// Makes a piece known to the game's threads.
    fn know(k: &Kept) -> Option<usize> {
        let i = match known(k.hash) {
            Some(i) => i,
            None => {
                let i = COUNT.load(Ordering::Acquire);
                if i >= MOST {
                    return None;
                }
                LIKES[i].store(k.like, Ordering::Relaxed);
                HASHES[i].store(k.hash, Ordering::Relaxed);
                let mut name = k.label.replace('\0', " ").into_bytes();
                name.push(0);
                NAMES[i].store(Box::leak(name.into_boxed_slice()).as_mut_ptr(), Ordering::Release);
                COUNT.store(i + 1, Ordering::Release);
                i
            }
        };
        OFF[i].store(0, Ordering::Relaxed);
        Some(i)
    }

    /// Reads what is kept. Before any save is loaded: the game drops saved items it has no row for.
    pub fn start() -> Vec<Kept> {
        let path = sys::WidePath::join(&[&sys::exe_dir()], &format!("mods\\viper_appearance_menu\\{FILE}"));
        let list = sys::read_file(&path, 1 << 20).map(|b| parse(&String::from_utf8_lossy(&b))).unwrap_or_default();
        if !list.is_empty() {
            for k in &list {
                know(k);
            }
            let ok = prepare();
            viper::log!("keep: {} pieces kept in the wardrobe, watched: {ok}", list.len());
        }
        list
    }

    fn game_alloc(len: usize) -> Option<usize> {
        // SAFETY: the game's allocator (alignment, length), checked in `prepare`.
        let f: unsafe extern "win64" fn(usize, usize) -> usize = unsafe { core::mem::transmute(at(ALLOC)) };
        let p = unsafe { f(16, len) };
        (p != 0).then_some(p)
    }

    fn database() -> Option<usize> {
        rd::<usize>(hooks::game_base() + DATABASE).filter(|&p| safe_mem::valid_range(p, 0x120))
    }

    fn info(hash: u32) -> Option<usize> {
        let mgr = database()?;
        // SAFETY: the game's lookup (with `on_lookup` before it), on its own database.
        let f: Lookup = unsafe { core::mem::transmute(at(LOOKUP)) };
        Some(unsafe { f(mgr, hash) }).filter(|&p| p != 0)
    }

    /// Every piece the character's wardrobe lists.
    pub fn listed(model: u64) -> BTreeSet<u32> {
        let db = rd::<usize>(hooks::game_base() + SETS).unwrap_or(0);
        lists(db, model).iter().flat_map(|(_, l)| names(l).collect::<Vec<_>>()).collect()
    }

    /// Gives a piece its row, its name and its place in the wardrobe's list, where they are missing.
    fn show(k: &Kept, i: usize) -> Result<(), &'static str> {
        let mgr = database().ok_or("no item database")?;
        info(k.hash).ok_or("no row")?;
        let table = array(mgr + UI.0).ok_or("no texts")?;
        if !find(table.0, table.1, UI.1, k.hash).ok_or("texts")?.1 {
            if !TEXT_TRIED.swap(true, Ordering::AcqRel) {
                watch(TEXT, TEXT.1.len(), on_text as *const c_void, &TEXT_ON);
            }
            let src = row(mgr, UI, k.like).ok_or("no texts to copy")?;
            // Without the names' lookup it is called what its like is called.
            if TEXT_ON.load(Ordering::Acquire) != 0 {
                let new = ui_copy(&src, k.like, k.hash, TEXTS | i as u32, &game_alloc).ok_or("texts not copied")?;
                if !add_row(mgr, UI, &new, &game_alloc) {
                    return Err("texts not added");
                }
            }
        }
        if let (None, Some(mut t)) = (row(mgr, TINT, k.hash), row(mgr, TINT, k.like)) {
            t[..4].copy_from_slice(&k.hash.to_le_bytes());
            add_row(mgr, TINT, &t, &game_alloc);
        }
        let lists = lists(rd::<usize>(hooks::game_base() + SETS).unwrap_or(0), k.model);
        if lists.is_empty() {
            return Err("no wardrobe list");
        }
        if !lists.iter().any(|(_, l)| names(l).any(|h| h == k.hash)) && !list_after(&lists, k.hash, k.like, &game_alloc) {
            return Err("not listed");
        }
        Ok(())
    }

    /// The player's clothes: the inventory, its part for clothes, and the items in it.
    struct Clothes {
        inventory: usize,
        part: usize,
        items: Vec<usize>,
    }

    fn clothes() -> Option<Clothes> {
        // SAFETY: the game's own function for the player's inventory; it takes nothing and changes nothing.
        let f: unsafe extern "win64" fn() -> usize = unsafe { core::mem::transmute(at(INVENTORY)) };
        let inventory = Some(unsafe { f() }).filter(|&p| p != 0)?;
        let part = rd::<usize>(inventory + 0x90).filter(|&p| safe_mem::valid_range(p, 0x48))?;
        let (list, n) = array(part + 8).filter(|a| a.1 <= 8192)?;
        let items = (0..n as usize).filter_map(|i| rd::<usize>(list + i * 8)).filter(|&p| p != 0).collect();
        Some(Clothes { inventory, part, items })
    }

    fn hash_of(item: usize) -> Option<u32> {
        rd::<u32>(rd::<usize>(item + 0x38)? + 8)
    }

    fn by_id(core: usize, id: usize) -> usize {
        // SAFETY: `core` is the inventory's table of IDs (checked by its own container), `id` 16 readable bytes.
        let f: unsafe extern "win64" fn(usize, usize) -> usize = unsafe { core::mem::transmute(at(ID_FIND)) };
        unsafe { f(core, id) }
    }

    /// The slot of a kind of clothing, from the database's table of kinds.
    fn slot_of(info: usize) -> Option<u32> {
        let kind = rd::<u32>(info + 0xC)?;
        let (kinds, n) = array(database()? + 8)?;
        let (i, there) = find(kinds, n, 0x38, kind)?;
        let (slots, n) = array(kinds + i * 0x38 + 0x28).filter(|a| there && a.1 > 0 && a.1 < 16)?;
        (0..n as usize).filter_map(|i| rd::<u32>(slots + i * 4)).find(|&s| s != ANY_SLOT && s != 0)
    }

    #[repr(C, align(16))]
    struct Order([u8; 0x100]);
    #[repr(C, align(16))]
    struct Place {
        groups: usize,
        room: u32,
        index: u32,
        new: u8,
        pad: [u8; 47],
    }

    /// Puts the item into the player's clothes. `restyle`: an item that is there gets this style.
    fn give(k: &Kept, restyle: bool) -> Result<Given, &'static str> {
        let base = hooks::game_base();
        let c = clothes().ok_or("no inventory")?;
        if let Some(&have) = c.items.iter().find(|&&i| hash_of(i) == Some(k.hash)) {
            if restyle && k.style != 0 && rd::<u32>(have + 0x54) != Some(k.style) {
                safe_mem::try_write_bytes(have + 0x54, &k.style.to_le_bytes());
            }
            return Ok(Given::Already);
        }
        let info = info(k.hash).ok_or("no row")?;
        let slot = slot_of(info).ok_or("no slot")?;
        // The table of IDs is the one that knows the part for clothes itself.
        let core = [rd::<usize>(c.inventory + 0x10).unwrap_or(0), c.inventory]
            .into_iter()
            .filter(|&p| rd::<u32>(p + 0x60).is_some_and(|n| n > 0 && n < 0x100_0000) && rd::<usize>(p + 0x68).is_some_and(|g| rd::<u64>(g).is_some()))
            .find(|&p| by_id(p, c.part + 0x20) == c.part)
            .ok_or("no table of IDs")?;
        let method = |object: usize, at: usize| rd::<usize>(object).and_then(|t| rd::<usize>(t + at));
        if method(c.part, 0x48) != Some(base + ADD_CHILD) {
            return Err("another kind of container");
        }
        let mut order = Order([0; 0x100]);
        order.0[..8].copy_from_slice(&ID.0.to_le_bytes());
        order.0[8..16].copy_from_slice(&(ID.1 | u64::from(k.hash)).to_le_bytes());
        order.0[0x38..0x3C].copy_from_slice(&k.hash.to_le_bytes());
        order.0[0x3C..0x40].copy_from_slice(&slot.to_le_bytes());
        order.0[0x60..0x68].copy_from_slice(&info.to_le_bytes());
        if by_id(core, order.0.as_ptr() as usize) != 0 {
            return Err("its ID is taken");
        }
        // The first half of the style's pair, as an item of the same kind has it.
        let kind = rd::<u32>(info + 0xC);
        let half = c
            .items
            .iter()
            .filter(|&&i| rd::<usize>(i + 0x38).and_then(|f| rd::<u32>(f + 0xC)) == kind)
            .filter_map(|&i| rd::<[u32; 2]>(i + 0x50))
            .find(|p| p[1] != 0)
            .map_or(0, |p| p[0]);
        // SAFETY: the game's own functions, checked in `prepare` and by the objects' tables, called the way the game
        // does it when it gives an item: made, counted, put into the container, and entered by its ID.
        unsafe {
            let make: unsafe extern "win64" fn(*mut u8) -> usize = core::mem::transmute(at(FACTORY));
            let item = make(order.0.as_mut_ptr());
            if item == 0 || method(item, 0x80) != Some(base + SET_COUNT) {
                return Err("not made");
            }
            let set_count: unsafe extern "win64" fn(usize, u64) = core::mem::transmute(base + SET_COUNT);
            set_count(item, 1);
            safe_mem::try_write_bytes(item + 0x40, &slot.to_le_bytes());
            safe_mem::try_write_bytes(item + 0x50, &half.to_le_bytes());
            safe_mem::try_write_bytes(item + 0x54, &k.style.to_le_bytes());
            let add: unsafe extern "win64" fn(usize, usize, u32) -> u8 = core::mem::transmute(base + ADD_CHILD);
            if add(c.part, item, slot) == 0 {
                return Err("not taken");
            }
            let enter: unsafe extern "win64" fn(usize, *mut Place, usize) = core::mem::transmute(at(ID_ADD));
            let mut p = Place { groups: 0, room: 0, index: 0, new: 0, pad: [0; 47] };
            enter(core + 0x60, &mut p, item + 0x20);
            if p.new == 0 || p.groups == 0 || p.index >= p.room {
                return Err("ID not entered");
            }
            let id = rd::<[u8; 16]>(item + 0x20).ok_or("ID")?;
            let place = p.groups + (p.index as usize >> 4) * 0x190 + (p.index as usize & 0xF) * 0x18;
            safe_mem::try_write_bytes(place + 0x10, &id);
            safe_mem::try_write_bytes(place + 0x20, &item.to_le_bytes());
            if by_id(core, item + 0x20) != item {
                return Err("ID not found again");
            }
        }
        Ok(Given::Now)
    }

    /// Keeps a piece for the player, now.
    pub fn keep(k: &Kept) -> Result<Given, &'static str> {
        let i = know(k).ok_or("no room")?;
        if !prepare() {
            return Err("not this version of the game");
        }
        show(k, i)?;
        give(k, true)
    }

    /// No longer lists a piece for a character. `last`: nobody else keeps it. Its item stays with the character
    /// unseen; without a row it isn't loaded again.
    pub fn forget(model: u64, hash: u32, last: bool) {
        if let Some(i) = known(hash).filter(|_| last) {
            OFF[i].store(1, Ordering::Relaxed);
        }
        if READY.load(Ordering::Acquire) {
            unlist(&lists(rd::<usize>(hooks::game_base() + SETS).unwrap_or(0), model), hash, &game_alloc);
        }
    }

    /// What the player has.
    pub fn owned() -> BTreeSet<u32> {
        if hooks::game_base() == 0 || !starts(INVENTORY) {
            return BTreeSet::new();
        }
        clothes().map(|c| c.items.iter().filter_map(|&i| hash_of(i)).collect()).unwrap_or_default()
    }

    /// Sees to it that kept pieces are listed and with their character; for a timer.
    #[derive(Default)]
    pub struct Watch {
        /// The inventory as last seen, and how often in a row it was the same: one that is being loaded changes.
        seen: (usize, usize),
        still: u32,
        failed: BTreeSet<(u64, u32)>,
        said: BTreeSet<u32>,
    }

    impl Watch {
        pub fn tick(&mut self, list: &[Kept], model: u64) {
            if list.is_empty() || !READY.load(Ordering::Acquire) {
                return;
            }
            let Some(c) = clothes() else {
                self.still = 0;
                return;
            };
            let now = (c.part, c.items.len());
            if now != self.seen {
                if now.0 != self.seen.0 {
                    self.failed.clear();
                }
                (self.seen, self.still) = (now, 0);
                return;
            }
            self.still += 1;
            // Every few seconds; the first time once the inventory has been the same for a while.
            if self.still < 4 || self.still % 4 != 0 {
                return;
            }
            let have: BTreeSet<u32> = c.items.iter().filter_map(|&i| hash_of(i)).collect();
            let mut given = 0;
            for k in list {
                let Some(i) = known(k.hash) else { continue };
                if !piece_there(k.hash) {
                    continue;
                }
                if let Err(e) = show(k, i) {
                    if self.said.insert(k.hash) {
                        viper::log!("keep: {:08X} not shown: {e}", k.hash);
                    }
                    continue;
                }
                if k.model != model || have.contains(&k.hash) || given >= 4 || self.failed.contains(&(k.model, k.hash)) {
                    continue;
                }
                let r = give(k, false);
                viper::log!("keep: {:08X} was missing, given again: {r:?}", k.hash);
                given += 1;
                if r.is_err() {
                    self.failed.insert((k.model, k.hash));
                }
            }
        }
    }
}

#[cfg(not(all(not(test), target_os = "windows", target_arch = "x86_64")))]
pub use stand_in::*;

#[cfg(not(all(not(test), target_os = "windows", target_arch = "x86_64")))]
mod stand_in {
    use super::*;
    use alloc::collections::BTreeSet;

    #[derive(Default)]
    pub struct Watch;
    impl Watch {
        pub fn tick(&mut self, _: &[Kept], _: u64) {}
    }
    pub fn start() -> Vec<Kept> {
        Vec::new()
    }
    pub fn piece_there(_: u32) -> bool {
        false
    }
    pub fn listed(_: u64) -> BTreeSet<u32> {
        BTreeSet::new()
    }
    pub fn owned() -> BTreeSet<u32> {
        BTreeSet::new()
    }
    pub fn keep(_: &Kept) -> Result<Given, &'static str> {
        Err("no game")
    }
    pub fn forget(_: u64, _: u32, _: bool) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::boxed::Box;
    use alloc::vec;

    fn kept(model: u64, hash: u32, style: u32) -> Kept {
        Kept { model, hash, style, like: 7, label: String::from("Hat") }
    }

    fn mem(len: usize) -> Option<usize> {
        Some(Box::leak(vec![0u64; len.div_ceil(8) + 1].into_boxed_slice()).as_mut_ptr() as usize)
    }

    fn write(at: usize, b: &[u8]) {
        assert!(safe_mem::try_write_bytes(at, b));
    }

    fn set_array(at: usize, p: usize, n: u16) {
        write(at, &p.to_le_bytes());
        write(at + 8, &n.to_le_bytes());
        write(at + 10, &n.to_le_bytes());
    }

    fn list(hashes: &[u32]) -> usize {
        let p = mem(hashes.len() * ENTRY).unwrap();
        for (i, h) in hashes.iter().enumerate() {
            write(p + i * ENTRY, &h.to_le_bytes());
            write(p + i * ENTRY + 4, &(h + 100).to_le_bytes());
        }
        p
    }

    const MAN: u64 = WARDROBES[0].0;
    const WOMAN: u64 = WARDROBES[1].0;

    /// A database with a shop's list and both wardrobes'; the man's has a section of outfits and one of pieces.
    fn sets() -> usize {
        safe_mem::install();
        let node = |key: u32, hashes: &[u32], kids: &[usize]| {
            let n = mem(0x38).unwrap();
            write(n, &key.to_le_bytes());
            set_array(n + 0x28, list(hashes), hashes.len() as u16);
            let k = mem(kids.len() * 8 + 8).unwrap();
            for (i, c) in kids.iter().enumerate() {
                write(k + i * 8, &c.to_le_bytes());
            }
            set_array(n + 0x18, k, kids.len() as u16);
            n
        };
        let root = node(1, &[], &[node(OUTFITS, &[7, 8], &[]), node(3, &[5, 7, 9], &[])]);
        let shop = node(4, &[7], &[]);
        let hers = node(1, &[], &[node(3, &[17, 7], &[])]);
        let (db, recs) = (mem(0x20).unwrap(), mem(0x78).unwrap());
        for (i, (key, n)) in [(1u32, shop), (WARDROBES[0].1, root), (WARDROBES[1].1, hers)].into_iter().enumerate() {
            write(recs + i * 0x28, &key.to_le_bytes());
            let l = mem(8).unwrap();
            write(l, &n.to_le_bytes());
            set_array(recs + i * 0x28 + 8, l, 1);
        }
        set_array(db + 0x10, recs, 3);
        db
    }

    fn all(db: usize, model: u64) -> Vec<Vec<u32>> {
        lists(db, model).iter().map(|(_, l)| names(l).collect()).collect()
    }

    #[test]
    fn the_file_reads_back_and_bad_lines_are_left_out() {
        let l = vec![kept(0xA, 1, 2), kept(0xB, 1, 3)];
        assert_eq!(parse(&format(&l)), l);
        assert_eq!(parse("nonsense\n0\t1\n\n000A\tzz\t1\t1\tx\n"), []);
        let mut tab = kept(1, 1, 1);
        tab.label = String::from("a\tb");
        assert_eq!(parse(&format(&[tab]))[0].label, "a b");
    }

    #[test]
    fn a_character_keeps_a_piece_once() {
        let mut l = vec![kept(0xA, 1, 2)];
        assert!(put(&mut l, kept(0xA, 1, 9)) && put(&mut l, kept(0xB, 1, 2)));
        assert_eq!((l.len(), l[0].style), (2, 9));
        for i in 0..MOST as u32 {
            put(&mut l, kept(0xC, i + 1, 0));
        }
        assert_eq!(l.len(), MOST);
        assert!(!put(&mut l, kept(0xD, 1, 0)) && put(&mut l, kept(0xA, 1, 1)));
    }

    #[test]
    fn a_piece_is_listed_after_its_like_only_in_its_owners_wardrobe() {
        let db = sets();
        assert_eq!(all(db, MAN), [vec![5, 7, 9]], "neither the shop nor the outfits");
        assert_eq!(all(db, 5), Vec::<Vec<u32>>::new(), "others have no wardrobe");
        assert!(list_after(&lists(db, MAN), 6, 7, &mem));
        assert_eq!(all(db, MAN), [vec![5, 7, 6, 9]]);
        assert_eq!(all(db, WOMAN), [vec![17, 7]], "hers is as it was");
        let l = lists(db, MAN);
        assert_eq!(u32_at(&l[0].1, 2 * ENTRY + 4), 107, "with its like's tag");
        assert!(!list_after(&l, 6, 17, &mem), "her piece is nothing to go by for him");
        assert!(list_after(&lists(db, WOMAN), 6, 17, &mem));
        unlist(&l, 6, &mem);
        assert_eq!((all(db, MAN), all(db, WOMAN)), (vec![vec![5, 7, 9]], vec![vec![17, 6, 7]]));
    }

    #[test]
    fn rows_stay_sorted_and_texts_are_copied() {
        safe_mem::install();
        let mgr = mem(0x140).unwrap();
        let (rows, labels, text) = (mem(2 * UI_ROW).unwrap(), mem(2 * UI_LABEL).unwrap(), mem(8).unwrap());
        write(text, &55u32.to_le_bytes());
        for (i, kind) in [NAME, 0x1234].into_iter().enumerate() {
            write(labels + i * UI_LABEL, &kind.to_le_bytes());
            set_array(labels + i * UI_LABEL + 8, text, 1);
        }
        for (i, key) in [10u32, 30].into_iter().enumerate() {
            write(rows + i * UI_ROW, &key.to_le_bytes());
            write(rows + i * UI_ROW + 8, &key.to_le_bytes());
            set_array(rows + i * UI_ROW + 0x10, labels, 2);
        }
        set_array(mgr + UI.0, rows, 2);
        for hash in [20u32, 5, 40] {
            let new = ui_copy(&row(mgr, UI, 30).unwrap(), 30, hash, 99, &mem).unwrap();
            assert!(add_row(mgr, UI, &new, &mem));
            assert!(!add_row(mgr, UI, &new, &mem), "it is there");
        }
        let (p, n) = array(mgr + UI.0).unwrap();
        let keys: Vec<u32> = (0..n as usize).map(|i| rd(p + i * UI_ROW).unwrap()).collect();
        assert_eq!(keys, [5, 10, 20, 30, 40]);
        let new = row(mgr, UI, 20).unwrap();
        assert_eq!(u32_at(&new, 8), 20);
        let labels = u64::from_le_bytes(new[0x10..0x18].try_into().unwrap()) as usize;
        let said = |i: usize| rd::<u32>(rd::<usize>(labels + i * UI_LABEL + 8).unwrap()).unwrap();
        assert_eq!((said(0), said(1)), (99, 55), "its own name, the rest as its like's");
        assert_eq!(rd::<u32>(text), Some(55), "the like keeps its name");
    }
}
