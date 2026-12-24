//! A second, independent copy of a piece's model, under a model id of its own.
//!
//! The clothing store (`DwdStore`) gets a free slot whose file is the original model's file; the new
//! id is put into the store's key map and the model registry. A style that names the new id makes
//! the game stream its own copy into that slot, so the copy can be changed and the original stays.
//! The slot stays taken until the game ends: a loaded object can't be taken away safely.

use alloc::vec::Vec;

use viper_rt::link::game_addr;
use viper_rt::sys;

/// The clothing store, and its fields.
const STORE: u32 = 0x0A92_E700;
const BASE: usize = 0x08;
const CAP: usize = 0x10;
const OBJECTS: usize = 0x38;
const IN_USE: usize = 0x60;
const POOL: usize = 0x80;
const POOL_COUNT: usize = 0x88;
const BUCKETS: usize = 0x90;
const BUCKET_COUNT: usize = 0x98;
/// A pool entry: `{u64 key, u32 slot, u32 next}`.
const ENTRY: usize = 16;
const END: u32 = 0xFFFF_FFFF;
/// Free slots link to the next free one; this ends the list.
const FREE_END: u64 = 0xFFFF_FFFE;
/// The model registry: `{u32 groups, u32 count, ptr}`; groups of 16 control bytes and 16 slots.
const REGISTRY: u32 = 0x09DC_62C8;
const GROUP: usize = 0x290;
const SLOT: usize = 0x28;
const EMPTY: u8 = 0x80;
/// The file of each object (by global index), and the bits of objects that have one.
const FILES: u32 = 0x0ABC_C598;
const FILE_BITS: u32 = 0x0ABC_C5B0;

/// The models a copy is made of: the model and its related ones (the closer, more detailed
/// versions), each with the addresses of its slot's and the original slot's object pointers.
const PARTS: usize = 3;

#[derive(Clone, Copy)]
pub struct Copy {
    pub id: u64,
    pub original: u64,
    pub parts: [(usize, usize); PARTS],
    /// Where the model's own slot keeps its file handle (the object -> file table).
    pub file_at: usize,
}

impl Copy {
    /// The loaded copy of the model itself, or 0.
    pub fn object(&self) -> usize {
        get::<usize>(self.parts[0].0).unwrap_or(0)
    }

    /// The loaded copies of all parts.
    pub fn objects(&self) -> impl Iterator<Item = usize> + '_ {
        self.parts.iter().filter(|p| p.0 != 0).filter_map(|p| get::<usize>(p.0)).filter(|&o| o != 0)
    }

    pub fn original_object(&self) -> usize {
        get::<usize>(self.parts[0].1).unwrap_or(0)
    }

    /// Whether memory at `at` belongs to one of the copies: the nearest loaded object below it
    /// (of the copies and the originals) is a copy.
    pub fn holds(&self, at: usize) -> bool {
        let mut best: Option<(usize, bool)> = None;
        for p in self.parts.iter().filter(|p| p.0 != 0) {
            for (slot, mine) in [(p.0, true), (p.1, false)] {
                let o = get::<usize>(slot).unwrap_or(0);
                if o != 0 && o <= at && at - o <= 0x0400_0000 && best.is_none_or(|b| o > b.0) {
                    best = Some((o, mine));
                }
            }
        }
        best.is_some_and(|b| b.1)
    }
}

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

fn get<T: core::marker::Copy>(at: usize) -> Option<T> {
    // Asking the system about an address takes up to milliseconds in a large heap; this doesn't ask.
    crate::safe_mem::try_read(at)
}

/// The device lists, to name the archive a file handle `(device << 16) | entry` streams from.
const DEVLISTS: u32 = 0x098D_4B30;
fn archive_name(device_number: u32) -> alloc::string::String {
    use alloc::string::String;
    let Some(lists) = get::<usize>(game_addr(DEVLISTS)) else { return String::new() };
    let idx = device_number as i64 - 0x3E8;
    if !(0..8000).contains(&idx) {
        return alloc::format!("(list0 dev {device_number:X})");
    }
    let Some(l1) = get::<usize>(lists + 0x20) else { return String::new() };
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

fn put<T>(at: usize, v: T) {
    // SAFETY: game data that was read just before; a plain write, as the game's own.
    unsafe { (at as *mut T).write_unaligned(v) }
}

struct Registry {
    head: usize,
    groups: usize,
    array: usize,
}

impl Registry {
    fn new() -> Option<Self> {
        let head: usize = get(game_addr(REGISTRY))?;
        let groups = get::<u32>(head)? as usize;
        let array: usize = get(head + 8)?;
        (groups.is_power_of_two() && readable(array, groups * GROUP)).then_some(Self { head, groups, array })
    }

    /// The slot holding `key`, or with `empty` the first free place on its way.
    fn place(&self, key: u64, empty: bool) -> Option<(usize, usize)> {
        let mut g = ((key & 0xFFFF_FFFF) as usize >> 7) & (self.groups - 1);
        for _ in 0..self.groups {
            let grp = self.array + g * GROUP;
            for j in 0..16 {
                let c: u8 = get(grp + j)?;
                if !empty && c < EMPTY && get::<u64>(grp + 16 + j * SLOT)? == key {
                    return Some((grp + j, grp + 16 + j * SLOT));
                }
            }
            for j in 0..16 {
                if get::<u8>(grp + j)? == EMPTY {
                    return empty.then_some((grp + j, grp + 16 + j * SLOT));
                }
            }
            g = (g + 1) & (self.groups - 1);
        }
        None
    }
}

struct Store {
    at: usize,
    base: u32,
    cap: usize,
    objects: usize,
    in_use: usize,
    pool: usize,
    buckets: usize,
    count: usize,
}

impl Store {
    fn new() -> Option<Self> {
        let at = game_addr(STORE);
        let cap = get::<u32>(at + CAP)? as usize;
        let s = Self {
            at,
            base: get(at + BASE)?,
            cap,
            objects: get(at + OBJECTS)?,
            in_use: get(at + IN_USE)?,
            pool: get(at + POOL)?,
            buckets: get(at + BUCKETS)?,
            count: get::<u32>(at + BUCKET_COUNT)? as usize,
        };
        let ok = get::<usize>(at + POOL_COUNT)? == cap
            && s.count > 0
            && readable(s.objects, cap * 8)
            && readable(s.pool, cap * ENTRY)
            && readable(s.in_use, cap.div_ceil(8))
            && readable(s.buckets, s.count * 4);
        ok.then_some(s)
    }

    fn slot_of(&self, key: u64) -> Option<u32> {
        let mut e: u32 = get(self.buckets + (key % self.count as u64) as usize * 4)?;
        for _ in 0..self.cap {
            if e == END {
                return None;
            }
            let at = self.pool + e as usize * ENTRY;
            if get::<u64>(at)? == key {
                return get(at + 8);
            }
            e = get(at + 12)?;
        }
        None
    }

    fn used(&self, s: usize) -> bool {
        get::<u8>(self.in_use + s / 8).is_some_and(|b| b & (1 << (s % 8)) != 0)
    }

    /// Free slots near the end, with the free slot that links to each.
    fn free_slots(&self, want: usize) -> Vec<(usize, usize)> {
        // SAFETY: the whole array was checked in `new`.
        let objs = unsafe { core::slice::from_raw_parts(self.objects as *const u64, self.cap) };
        let mut out = Vec::new();
        for s in (0..self.cap).rev() {
            if out.len() == want {
                break;
            }
            let free = !self.used(s) && (objs[s] == FREE_END || objs[s] < self.cap as u64);
            if !free || get::<u64>(self.pool + s * ENTRY) != Some(0) || out.iter().any(|o: &(usize, usize)| o.0 == s) {
                continue;
            }
            if let Some(p) = (0..self.cap).find(|&p| objs[p] == s as u64 && !self.used(p)) {
                out.push((s, p));
            }
        }
        out
    }

    /// Takes a free slot out of the free list.
    fn unlink(&self, s: usize, before: usize) {
        let next: u64 = get(self.objects + s * 8).unwrap_or(FREE_END);
        put(self.objects + before * 8, next);
        put(self.objects + s * 8, FREE_END);
    }
}

/// One model in a new slot under a new id: (new id, the copy's and the original's object pointer
/// addresses). The registry gets an entry for the new id if the original has one.
fn copy_one(store: &Store, reg: &Registry, original: u64) -> Result<(u64, usize, usize, usize), &'static str> {
    let theirs = store.slot_of(original).ok_or("the model isn't in the clothing store")? as usize;
    let files: usize = get(game_addr(FILES)).ok_or("no file table")?;
    let file_bits: usize = get(game_addr(FILE_BITS)).ok_or("no file table")?;
    let (gs, go) = (store.base as usize, store.base as usize + theirs);
    let file: u32 = get(files + go * 4).filter(|&f| f != END).ok_or("the model has no file")?;
    // A new id that nobody uses.
    let id = (1..64u64)
        .map(|n| original ^ (n << 40))
        .find(|&k| store.slot_of(k).is_none() && reg.place(k, false).is_none())
        .ok_or("no free id")?;
    let free = store.free_slots(2);
    let [(s, s_before), (a, a_before)] = free[..] else { return Err("no free slots") };
    let g = gs + s;
    if !readable(files + g * 4, 4) || !readable(file_bits + g / 32 * 4, 4) {
        return Err("no file table");
    }
    // The slot: its own entry names the original (not in any bucket), its file is the original's.
    store.unlink(s, s_before);
    store.unlink(a, if a_before == s { s_before } else { a_before });
    put(store.pool + s * ENTRY, original);
    put(store.pool + s * ENTRY + 8, s as u32);
    put(store.pool + s * ENTRY + 12, END);
    put(store.objects + s * 8, 0u64);
    let bit = store.in_use + s / 8;
    put(bit, get::<u8>(bit).unwrap_or(0) | 1 << (s % 8));
    put(files + g * 4, file);
    let fb = file_bits + g / 32 * 4;
    put(fb, get::<u32>(fb).unwrap_or(0) | 1 << (g % 32));
    // The new id finds the slot through a second entry, which stays out of the free list.
    let b = store.buckets + (id % store.count as u64) as usize * 4;
    put(store.pool + a * ENTRY, id);
    put(store.pool + a * ENTRY + 8, s as u32);
    put(store.pool + a * ENTRY + 12, get::<u32>(b).unwrap_or(END));
    put(b, a as u32);
    // The registry: the original's entry under the new id.
    if let Some((_, value)) = reg.place(original, false) {
        let (ctrl, place) = reg.place(id, true).ok_or("the registry is full")?;
        let mut v: [u8; SLOT] = get(value).ok_or("the registry moved")?;
        v[..8].copy_from_slice(&id.to_le_bytes());
        v[8..16].copy_from_slice(&id.to_le_bytes());
        put(place, v);
        put(ctrl, (id & 0x7F) as u8);
        put(reg.head + 4, get::<u32>(reg.head + 4).unwrap_or(0) + 1);
    }
    viper::log!("copy: model {original:016X} -> {id:016X} in slot {s:X} (file {file:08X}, dev {:X} ent {}, archive {}, alias {a:X})", file >> 16, file & 0xFFFF, archive_name(file >> 16));
    Ok((id, store.objects + s * 8, store.objects + theirs * 8, files + g * 4))
}

/// The game's "read the registry files that wait": it runs only in the game's loading phases, so
/// files of a pack loaded later stay in the queue. Does nothing when none wait.
const READ_WAITING: u32 = 0x058E_E0C0;
const FILES_WAIT: u32 = 0x0875_B588;
/// "Finish the files in the queue" and the list that keeps the memory of the finished ones: the pair
/// the game's own loading phase uses. A registry file is used where it was read, so with no list to
/// keep it the game stops on its own check (seen 2026-12-23 when only `READ_WAITING` was called).
const FINISH_QUEUE: u32 = 0x01D7_26D0;
const KEEPERS: u32 = 0x078A_9780;

/// Has the game read the registry files our pack put in its queue. On the game's thread only.
pub fn read_waiting() {
    if get::<u8>(game_addr(FILES_WAIT)) != Some(1) || get::<[u8; 2]>(game_addr(READ_WAITING)) != Some([0x80, 0x3D]) {
        return;
    }
    if get::<[u8; 4]>(game_addr(FINISH_QUEUE)) != Some([0x41, 0x57, 0x41, 0x56]) {
        return;
    }
    // Rows in the registry's five tables.
    let rows = || {
        let head: usize = get(game_addr(REGISTRY)).unwrap_or(0);
        [0usize, 1, 2, 3, 4].map(|i| get::<u32>(head + i * 16 + 4).unwrap_or(0))
    };
    let before = rows();
    // SAFETY: the game's own functions, in the order its loading phase runs them; the list is the
    // game's. A file it can't read is dropped. The second finds an empty queue and clears the flag.
    unsafe {
        let finish: extern "system" fn(usize) = core::mem::transmute(game_addr(FINISH_QUEUE));
        finish(game_addr(KEEPERS));
        let f: extern "system" fn() = core::mem::transmute(game_addr(READ_WAITING));
        f();
    }
    viper::log!("registry: the game read the waiting files, rows {before:?} -> {:?}", rows());
}

/// Whether the game's model registry has a row for `id`.
pub fn in_registry(id: u64) -> bool {
    Registry::new().is_some_and(|r| r.place(id, false).is_some())
}

/// The loaded object of model `id`: `None` if the clothing store doesn't know it, 0 if not loaded.
pub fn object_of(id: u64) -> Option<usize> {
    let store = Store::new()?;
    get(store.objects + store.slot_of(id)? as usize * 8)
}

/// Makes a copy of the model `original`, and of its related models.
pub fn make(original: u64) -> Result<Copy, &'static str> {
    let store = Store::new().ok_or("the clothing store isn't where it was")?;
    let reg = Registry::new().ok_or("the model registry isn't where it was")?;
    let (_, value) = reg.place(original, false).ok_or("the model isn't in the registry")?;
    let v: [u8; SLOT] = get(value).ok_or("the registry moved")?;
    let (id, mine, theirs, file_at) = copy_one(&store, &reg, original)?;
    let mut parts = [(0, 0); PARTS];
    parts[0] = (mine, theirs);
    // The related models (16 and 24 bytes into the entry) get copies too, and the new entry names them.
    let (_, place) = reg.place(id, false).ok_or("the copy isn't in the registry")?;
    for (k, off) in [16usize, 24].into_iter().enumerate() {
        let related = u64::from_le_bytes(v[off..off + 8].try_into().unwrap_or([0; 8]));
        if related == 0 || store.slot_of(related).is_none() {
            continue;
        }
        match copy_one(&store, &reg, related) {
            Ok((rid, m, t, _)) => {
                put(place + off, rid);
                parts[k + 1] = (m, t);
            }
            Err(e) => viper::log!("copy: related model {related:016X}: {e}"),
        }
    }
    Ok(Copy { id, original, parts, file_at })
}

/// The clothing catalogue: a hash table of pieces (`{u32 hash, u32 record, u32 1}` keys in groups
/// of 16 behind 16 control bytes) and an array of records.
const PIECES: u32 = 0x0AB5_66C0;
const CAPACITY: usize = 0x08;
const COUNT: usize = 0x0C;
const RECORDS: usize = 0x10;
const GROUPS_N: usize = 0x18;
const KEYS_COUNT: usize = 0x1C;
const GROUPS: usize = 0x20;
const PIECE_GROUP: usize = 0xD0;
const KEY: usize = 12;
const PIECE: usize = 0x58;
const PARENT: usize = 0x04;
const VARIANT_CAP: usize = 0x08;
const VARIANT_COUNT: usize = 0x0C;
const VARIANTS: usize = 0x10;
const VARIANT: usize = 0xB8;
const VARIANT_MODEL: usize = 8;

struct Catalog {
    at: usize,
    records: usize,
    groups: usize,
    n: usize,
}

impl Catalog {
    fn new() -> Option<Self> {
        let at: usize = get(game_addr(PIECES))?;
        let n = (get::<u32>(at + GROUPS_N)? & 0x0FFF_FFFF) as usize;
        let c = Self { at, records: get(at + RECORDS)?, groups: get(at + GROUPS)?, n };
        (n.is_power_of_two() && readable(c.groups, n * PIECE_GROUP)).then_some(c)
    }

    /// The record of `hash`, or with `empty` the free key place on its way.
    fn find(&self, hash: u32, empty: bool) -> Option<(usize, usize)> {
        let mut g = (hash as usize >> 7) & (self.n - 1);
        for _ in 0..self.n {
            let grp = self.groups + g * PIECE_GROUP;
            for j in 0..16 {
                let key = grp + 16 + j * KEY;
                if !empty && get::<u8>(grp + j)? < EMPTY && get::<u32>(key)? == hash {
                    return Some((grp + j, self.records + get::<u32>(key + 4)? as usize * PIECE));
                }
            }
            for j in 0..16 {
                if get::<u8>(grp + j)? == EMPTY {
                    return empty.then_some((grp + j, grp + 16 + j * KEY));
                }
            }
            g = (g + 1) & (self.n - 1);
        }
        None
    }

    /// The variant record that names the model of `hash` in `variant` (its own or inherited).
    fn style(&self, mut hash: u32, variant: u32) -> Option<usize> {
        for _ in 0..8 {
            let (_, rec) = self.find(hash, false)?;
            let n = get::<i32>(rec + VARIANT_COUNT)?.clamp(0, 256) as usize;
            let list: usize = get(rec + VARIANTS)?;
            for k in 0..n {
                let v = list + k * VARIANT;
                if get::<u64>(v + VARIANT_MODEL)? != 0 && get::<u32>(v)? == variant {
                    return Some(v);
                }
            }
            hash = get(rec + PARENT)?;
            if hash == 0 {
                break;
            }
        }
        None
    }
}

/// A piece hash for a custom model, the same in every game, that no piece of the game has.
pub fn piece_hash(name: &str) -> u32 {
    let mut h = name.bytes().fold(0x811C_9DC5u32, |h, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193));
    if let Some(cat) = Catalog::new() {
        // A game piece with this hash: step on (made pieces keep theirs, as they hold one variant).
        for _ in 0..64 {
            match cat.find(h, false) {
                Some((_, rec)) if get::<u32>(rec + VARIANT_COUNT) != Some(1) || get::<u32>(rec + VARIANT_CAP) != Some(1) => h = h.wrapping_add(1),
                _ => break,
            }
        }
    }
    h
}

/// Whether the catalogue has a piece `hash`.
pub fn has_piece(hash: u32) -> bool {
    Catalog::new().is_some_and(|c| c.find(hash, false).is_some())
}
