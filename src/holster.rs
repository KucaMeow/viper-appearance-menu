//! A worn leg holster takes the holstered pistol.
//!
//! The game keeps a holstered pistol on the ped's pistol-holster bones (skeleton bones 0x64EA453D
//! and 0x560A08BD), and moves those bones by tags that worn pieces' models carry (model property
//! 0xA2C6E7B9, applied when a piece is put on, taken away when it comes off). A leg holster's model
//! (tag 0xE4B09E80) puts them on the thigh holster bone 0x0C6F2411; a belt whose model carries
//! tag 0xC2B2A654 holds them on the hip instead, also when it has no holster of its own.
//! Measured on a headless game, 2026-12-09: belt models C41012376EE7B85A, 1BC79DF644C82011 and
//! 84287409C640DEBB (and 5BEF8A70F922F888) carry it, and with a leg holster the pistol stays on the
//! hip; FA81331786E5E270, 353B8AE6C9D954B4 and 14E4F55C6A727998 don't, and it goes into the leg
//! holster. With the tag taken out of C41012376EE7B85A and 1BC79DF644C82011, it goes into the leg
//! holster too (thigh bone offset as with the leg holster alone, within 1 cm).
//!
//! So while the player wears a leg holster, that tag is taken out of the worn pieces' models: the
//! piece comes off, the tag goes out of the model's list (the value moves to the end, the count
//! drops by one), the piece goes back on. When the leg holster comes off, the same in reverse. A
//! tag never changes while its piece is on, so what the game took away always matches what it put
//! on. Tags stay out over a hot reload; the next copy of the mod finds them and puts them back.

use alloc::collections::BTreeMap;
use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::sync::atomic::AtomicBool;

use viper::appearance::{Item, Outfit};
use viper::Game;
use viper_rt::engine::rd;
use viper_rt::link::game_addr;
use viper_rt::sys;

use crate::catalog;

/// The kind of piece of leg holsters.
const LEG_HOLSTER: u32 = 0xE193_801E;
/// `(model property, value)`: the tag that holds the pistol on the hip. (The hip pose set beside it,
/// 0x424402FA = 0x733BB1E9, doesn't decide it: taken out alone, the pistol stayed on the hip.)
pub const HIP_TAGS: [(u32, u32); 1] = [(0xA2C6_E7B9, 0xC2B2_A654)];
/// The fix is on (`leg_holster_first`, default on).
pub static AUTO: AtomicBool = AtomicBool::new(true);
/// The model registry: `{u32 groups, u32 count, ptr groups}`; groups of 16 control bytes and 16
/// slots of 0x28 bytes (`u64 id` first, the model's property list index at +0x24); the property
/// lists at +0x58 (16 bytes each: `{ptr properties, u16 count}`; a property is 24 bytes: `u32 key`,
/// `u32` at +8 (the number of values as made), `u32 count` at +12, `ptr values` at +16).
const REGISTRY: u32 = 0x09DC_62C8;
const GROUP: usize = 0x290;
const SLOT: usize = 0x28;
const SLOT_PROPS: usize = 0x24;
const LISTS: usize = 0x58;
const PROPERTY: usize = 24;
/// How long a step of the change of clothes may take.
const STEP_MS: u64 = 6000;

/// Region-cached safe memory reader: remembers the last committed readable region `(lo..hi)` so
/// probing the model registry costs ~2–4 `VirtualQuery` calls instead of 1,500–4,000 syscalls!
#[derive(Default)]
struct SafeMem {
    lo: usize,
    hi: usize,
}

impl SafeMem {
    #[inline]
    fn ok(&mut self, at: usize, len: usize) -> bool {
        if !(0x1_0000..0x7FFF_FFFE_0000).contains(&at) {
            return false;
        }
        let Some(end) = at.checked_add(len) else {
            return false;
        };
        let mut p = at;
        while p < end {
            if !(self.lo..self.hi).contains(&p) {
                match sys::query(p) {
                    Some(r) if r.readable() => (self.lo, self.hi) = (r.base, r.base + r.size),
                    _ => return false,
                }
            }
            if self.hi <= p {
                return false;
            }
            p = self.hi;
        }
        true
    }

    #[inline]
    fn get<T: Copy>(&mut self, at: usize) -> Option<T> {
        // SAFETY: committed and readable, checked via cached region bounds.
        self.ok(at, core::mem::size_of::<T>()).then(|| unsafe { rd(at) })
    }
}

fn put_u32(at: usize, v: u32) -> bool {
    match sys::query(at) {
        Some(r) if r.writable() && at + 4 <= r.base + r.size => {
            // SAFETY: the game's own heap data, writable, checked just now.
            unsafe { (at as *mut u32).write_unaligned(v) };
            true
        }
        _ => false,
    }
}

/// The address of the model property `key` of a model, if it has one.
fn model_property(mem: &mut SafeMem, model: u64, key: u32) -> Option<usize> {
    let head: usize = mem.get(game_addr(REGISTRY))?;
    let groups = mem.get::<u32>(head)? as usize;
    let array: usize = mem.get(head + 8)?;
    let lists: usize = mem.get(head + LISTS)?;
    if !groups.is_power_of_two() {
        return None;
    }
    let mut g = ((model & 0xFFFF_FFFF) as usize >> 7) & (groups - 1);
    let mut slot = None;
    'find: for _ in 0..groups {
        let grp = array + g * GROUP;
        let ctrl: [u8; 16] = mem.get(grp)?;
        let mut saw_empty = false;
        for (j, &c) in ctrl.iter().enumerate() {
            if c < 0x80 && mem.get::<u64>(grp + 16 + j * SLOT)? == model {
                slot = Some(grp + 16 + j * SLOT);
                break 'find;
            } else if c == 0x80 {
                saw_empty = true;
            }
        }
        if saw_empty {
            return None;
        }
        g = (g + 1) & (groups - 1);
    }
    let index = mem.get::<u16>(slot? + SLOT_PROPS)? as usize;
    if index == 0xFFFF {
        return None;
    }
    let list: usize = mem.get(lists + index * 16)?;
    let n = mem.get::<u16>(lists + index * 16 + 8)? as usize;
    (0..n.min(64)).map(|k| list + k * PROPERTY).find(|&p| mem.get::<u32>(p) == Some(key))
}

/// One hip tag taken out of a model property: where the property is, and the count before.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Taken {
    prop: usize,
    value: u32,
    count: u32,
}

impl Taken {
    /// A tag taken out before (by an earlier copy of the mod): the value just past the count, and
    /// the property made with one value more.
    fn found(mem: &mut SafeMem, prop: usize, value: u32) -> Option<Self> {
        let made = mem.get::<u32>(prop + 8)?;
        let count = mem.get::<u32>(prop + 12)?;
        let values: usize = mem.get(prop + 16)?;
        (made == count + 1 && count < 32 && mem.get::<u32>(values + 4 * count as usize) == Some(value))
            .then_some(Self { prop, value, count: count + 1 })
    }

    /// Takes the tag `value` out of the property at `prop`.
    fn take(mem: &mut SafeMem, prop: usize, value: u32) -> Option<Self> {
        let count = mem.get::<u32>(prop + 12)?;
        let values: usize = mem.get(prop + 16)?;
        if count == 0 || count > 32 {
            return None;
        }
        let i = (0..count as usize).find(|&i| mem.get::<u32>(values + 4 * i) == Some(value))?;
        let last = values + 4 * (count as usize - 1);
        // The last value takes its place, the tag goes last, out of the count.
        let other = mem.get::<u32>(last)?;
        if !(put_u32(values + 4 * i, other) && put_u32(last, value) && put_u32(prop + 12, count - 1)) {
            return None;
        }
        Some(Self { prop, value, count })
    }

    /// Puts it back in the count (the values stay in their new order).
    fn put_back(self, mem: &mut SafeMem) {
        let Some(values) = mem.get::<usize>(self.prop + 16) else { return };
        let last = values + 4 * (self.count as usize - 1);
        if mem.get::<u32>(self.prop + 12) == Some(self.count - 1) && mem.get::<u32>(last) == Some(self.value) {
            put_u32(self.prop + 12, self.count);
        }
    }
}

/// What a change does: the clothes without the belts whose tags change, the changes, then all
/// the clothes again.
pub struct Plan {
    pub without: Vec<Item>,
    pub full: Vec<Item>,
    take: Vec<u64>,
    give: Vec<u64>,
}

/// The state kept between ticks.
#[derive(Default)]
pub struct LegHolster {
    /// Cached piece kinds (`piece_hash -> kind_hash`, `0` = cached catalog miss) using O(1) Swiss lookup.
    known_kind: BTreeMap<u32, u32>,
    /// Cached piece models (`(piece, style) -> model`, `0` = cached miss) — populated lazily ONLY
    /// when a leg holster is actually worn or hip tags are currently taken out!
    known_model: BTreeMap<(u32, u32), u64>,
    /// Memoized `hip_tags` probe results per model (`model -> Vec<(prop_addr, value)>`).
    hip_tag_cache: BTreeMap<u64, Vec<(usize, u32)>>,
    /// The models whose hip tags are out.
    taken: BTreeMap<u64, Vec<Taken>>,
    /// The worn pieces last acted on, and the ones seen on the last tick (acted on once they stay
    /// the same for two ticks, so a change of clothes in progress is left alone).
    worn: Vec<Item>,
    seen: Vec<Item>,
    /// A change is in progress.
    pub busy: bool,
}

/// Whether a model carries one of the hip tags (in the count, or taken out by us).
fn hip_tags(mem: &mut SafeMem, model: u64) -> Vec<(usize, u32)> {
    let mut out = Vec::new();
    for &(key, value) in &HIP_TAGS {
        let Some(p) = model_property(mem, model, key) else { continue };
        let count = mem.get::<u32>(p + 12).unwrap_or(0).min(32) as usize;
        let values = mem.get::<usize>(p + 16).unwrap_or(0);
        let mut present = false;
        for i in 0..count {
            if mem.get::<u32>(values + 4 * i) == Some(value) {
                present = true;
                break;
            }
        }
        if present || Taken::found(mem, p, value).is_some() {
            out.push((p, value));
        }
    }
    out
}

impl LegHolster {
    fn kind_of(&mut self, piece_hash: u32) -> u32 {
        if let Some(&k) = self.known_kind.get(&piece_hash) {
            return k;
        }
        if self.known_kind.len() >= 2048 {
            self.known_kind.clear();
        }
        let k = catalog::kind_of_piece_fast(piece_hash).unwrap_or(0);
        self.known_kind.insert(piece_hash, k);
        k
    }

    fn model_of(&mut self, it: Item) -> u64 {
        let key = (it.hash, it.variant);
        if let Some(&m) = self.known_model.get(&key) {
            return m;
        }
        if self.known_model.len() >= 2048 {
            self.known_model.clear();
        }
        let m = catalog::model_of_fast(it.hash, it.variant).unwrap_or(0);
        self.known_model.insert(key, m);
        m
    }

    fn hip_tags_cached(&mut self, mem: &mut SafeMem, model: u64) -> Vec<(usize, u32)> {
        if let Some(cached) = self.hip_tag_cache.get(&model) {
            return cached.clone();
        }
        if self.hip_tag_cache.len() >= 512 {
            self.hip_tag_cache.clear();
        }
        let found = hip_tags(mem, model);
        self.hip_tag_cache.insert(model, found.clone());
        found
    }

    /// Looks at what the player wears. While a leg holster is worn, the worn pieces' models should
    /// have their hip tags out, otherwise in; a plan says how to get there.
    pub fn tick(&mut self, g: &Game<'_>) -> Option<Plan> {
        if self.busy {
            return None;
        }
        let me = g.player().ok()?;
        let o = Outfit::of(g, &me).ok()?;
        let mut items = o.items(g);
        o.release(g);
        items.sort_unstable_by_key(|i| (i.hash, i.variant));
        if items != self.seen {
            self.seen = items;
            return None;
        }
        if items == self.worn {
            return None;
        }
        self.worn = items.clone();
        let kinds: Vec<u32> = items.iter().map(|&it| self.kind_of(it.hash)).collect();
        let leg = kinds.iter().any(|&k| k == LEG_HOLSTER);

        // Strict fast-path gate: when NO leg holster is worn AND no hip tags are currently taken,
        // skip ALL model_of / model_property / hip_tags probes completely — eliminating 1,500–4,000
        // kernel VirtualQuery syscalls on every hat/glasses/mask/outfit toggle!
        if !leg && self.taken.is_empty() {
            return None;
        }

        let mut mem = SafeMem::default();
        let looked: Vec<(u32, u64)> = items
            .iter()
            .zip(kinds.iter())
            .map(|(&it, &k)| (k, self.model_of(it)))
            .collect();

        // Models taken out by an earlier copy of the mod are ours to put back.
        for &(_, model) in &looked {
            if model != 0 && !self.taken.contains_key(&model) {
                let tags = self.hip_tags_cached(&mut mem, model);
                let before: Vec<Taken> = tags
                    .into_iter()
                    .filter_map(|(p, v)| Taken::found(&mut mem, p, v))
                    .collect();
                if !before.is_empty() {
                    self.taken.insert(model, before);
                }
            }
        }
        let mut want: Vec<u64> = Vec::new();
        if leg {
            for &(kind, model) in &looked {
                if kind != LEG_HOLSTER
                    && model != 0
                    && !want.contains(&model)
                    && !self.hip_tags_cached(&mut mem, model).is_empty()
                {
                    want.push(model);
                }
            }
        }
        let give: Vec<u64> = self.taken.keys().copied().filter(|m| !want.contains(m)).collect();
        let take: Vec<u64> = want.iter().copied().filter(|m| !self.taken.contains_key(m)).collect();
        // A model no longer worn gets its tags back now: nothing of it is on the player.
        let worn_models: Vec<u64> = looked.iter().map(|l| l.1).collect();
        let (now, later): (Vec<u64>, Vec<u64>) = give.into_iter().partition(|m| !worn_models.contains(m));
        for m in now {
            self.give(&mut mem, m);
        }
        if take.is_empty() && later.is_empty() {
            return None;
        }
        let changing: Vec<u64> = take.iter().chain(&later).copied().collect();
        let without = items.iter().zip(&looked).filter(|(_, l)| !changing.contains(&l.1)).map(|(i, _)| *i).collect();
        self.busy = true;
        Some(Plan { without, full: items, take, give: later })
    }

    fn give(&mut self, mem: &mut SafeMem, m: u64) {
        if let Some(ts) = self.taken.remove(&m) {
            for t in ts {
                t.put_back(mem);
            }
            self.hip_tag_cache.remove(&m);
            viper::log!("holster: hip tags of model {m:016X} put back");
        }
    }

    /// The middle of a plan: the belts are off; their tags change.
    pub fn switch(&mut self, plan: &Plan) {
        let mut mem = SafeMem::default();
        for &m in &plan.give {
            self.give(&mut mem, m);
        }
        for &m in &plan.take {
            let tags = self.hip_tags_cached(&mut mem, m);
            let ts: Vec<Taken> = tags.into_iter().filter_map(|(p, v)| Taken::take(&mut mem, p, v)).collect();
            if !ts.is_empty() {
                self.hip_tag_cache.remove(&m);
                viper::log!("holster: leg holster worn; {} hip tag(s) of model {m:016X} taken out", ts.len());
                self.taken.insert(m, ts);
            }
        }
    }

    /// The end of a plan.
    pub fn done(&mut self) {
        self.busy = false;
    }
}

/// Dresses the player in `items`, then runs `then` with whether they are worn (given up after
/// [`STEP_MS`]).
fn dress(g: &Game<'_>, items: Vec<Item>, then: impl FnOnce(&Game<'_>, bool) + 'static) {
    let (Ok(me), Ok(ready)) = (g.player(), crate::fast::prepare(g, &items)) else {
        then(g, false);
        return;
    };
    let Ok(who) = me.entity().handle() else {
        ready.outfit.release(g);
        then(g, false);
        return;
    };
    let o = ready.outfit;
    let took = ready.items;
    let start = g.now_ms();
    let mut sent = false;
    g.when(
        STEP_MS,
        move |g| {
            if !sent && crate::fast::is_loaded(o) {
                sent = crate::fast::apply(o, who);
            }
            sent && g.ped_from_handle(who).is_some_and(|p| crate::fast::wears(g, &p, &took))
        },
        move |g, ok| {
            if !ok {
                viper::log!("holster: a change of clothes didn't show within {} ms", g.now_ms() - start);
            }
            g.after(2000, move |g| {
                o.release(g);
                Ok(())
            });
            then(g, ok);
            Ok(())
        },
    );
}

/// Runs a plan: the belts whose tags change come off, the tags change, the belts go back on (the
/// game applies a model's tags when the piece is put on and takes them away when it comes off, so
/// a tag must not change while its piece is worn). If the belts don't come off, nothing changes.
pub fn run(g: &Game<'_>, leg: Rc<RefCell<LegHolster>>, plan: Plan) {
    let full = plan.full.clone();
    let without = plan.without.clone();
    dress(g, without, move |g, off| {
        if off {
            leg.borrow_mut().switch(&plan);
        } else {
            viper::log!("holster: the belt didn't come off; the hip tags stay as they are");
        }
        let leg2 = leg.clone();
        dress(g, full, move |_, _| leg2.borrow_mut().done());
    });
}
