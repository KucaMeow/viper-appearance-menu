//! Skeleton-part guard: keeps a ped's merged skeleton under the game's bone limit.
//!
//! Why (bobinson's CharEdit setup): the game merges every skeleton part a dressed ped needs
//! (its own body skeleton plus the parts that clothes and rigs bring) and then stops on its own
//! fatal check (`int3`) when the merged skeleton has 1141 bones or more. The limit protects a fixed
//! `u16 map[1140]` in the draw code (`PedDrawData_BuildBoneRemapBuffer`), so it must not be raised.
//! The game removes duplicate parts only when two parts have the same skeleton-data id or the same
//! root bone (`SkelParts_CollectDedupe`). CharEdit's 232-bone helper rig is cloned onto three
//! pieces with different ids, so it can be counted three times (868 + 3 x 232 > 1141).
//!
//! The guard hooks `AnimSkel_SetParts` (GTA VI 1.0.2.1 `0x1447AF420`), which every path that can
//! rebuild the player's skeleton goes through (`AnimSkel_MergeParts` from the ped and entity draw
//! rebuilds, and the direct caller `0x1418C36B0`). It only acts when the parts it is given add up
//! to more than [`MAX_TOTAL_BONES`], i.e. only in a build the game would otherwise stop on. Then it
//! hands the game a shorter list:
//! 1. parts that are an EXACT duplicate of an earlier part in the list (same bone count and the same
//!    bone tags, root included), newest first, only as many as needed. Partial overlaps never count.
//! 2. if it is still over, the newest parts other than the body's own skeleton (part 0), as a last
//!    resort so the game does not stop.
//!
//! Why an exact duplicate can go without changing what moves (checked in the game code): after the
//! merge every user of a bone looks it up by tag through `crSkeleton_GetBoneIndexFromTag`
//! (`0x1400746E0`), which searches the parts in list order and returns the FIRST part that has the
//! tag (merged index = bones of the parts before it + the index inside that part). The per-mesh
//! skinning map (`0x14032A510`, built by `PedDrawData_RebuildBoneLists` for every component and
//! LOD) is made the same way, one tag at a time. So while a duplicate is in the skeleton, the
//! meshes bound to it (and anything else that asks for those tags, such as soft-body and cloth
//! bones) already resolve to the earlier copy; the later copy's bones are driven by nobody. The
//! guard always keeps the earliest copy, so every tag still resolves to the same bones.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write as _;

/// The game breaks when a merged skeleton reaches `0x475` (1141) bones, so at most 1140.
pub const MAX_TOTAL_BONES: u32 = 0x475 - 1;

/// `AnimSkel_SetParts` clamps the part list to 48.
pub const MAX_PARTS: usize = 48;

/// One skeleton part as the guard sees it (a `crSkeletonData`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Part {
    /// Skeleton-data id (`+100`), the game's own dedupe key.
    pub id: u32,
    /// Second id (`+104`), the one the game hashes to see if the part list changed.
    pub id2: u32,
    /// Root bone tag (`bones[0] + 28`).
    pub root_tag: u32,
    /// Root bone name hash (`bones[0] + 44`).
    pub root_name: u32,
    /// Bone count (`+108`).
    pub bones: u32,
    /// Already installed in the skeleton before this build (older than the new ones).
    pub installed: bool,
    /// Tags of every bone, root included, sorted (duplicates kept). Complete only when its length
    /// equals `bones`; an incomplete list never matches as a duplicate.
    pub tags: Vec<u32>,
}

impl Part {
    fn tags_complete(&self) -> bool {
        self.bones > 0 && self.tags.len() == self.bones as usize
    }

    /// Same bone count and the same tags, root included.
    pub fn exact_duplicate_of(&self, other: &Part) -> bool {
        self.tags_complete() && other.tags_complete() && self.bones == other.bones && self.tags == other.tags
    }
}

/// Why a part was left out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// Exact duplicate of the earlier, kept part with this index (which every tag lookup finds first).
    Duplicate { of: usize },
    /// Still over the limit after the duplicates went: newest non-base part (last resort).
    OverLimit,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub total_before: u32,
    pub total_after: u32,
    /// Indices into the given list, with the reason, in the order they were dropped.
    pub drops: Vec<(usize, Reason)>,
}

impl Plan {
    pub fn keeps(&self, idx: usize) -> bool {
        !self.drops.iter().any(|&(i, _)| i == idx)
    }
}

pub fn total_bones(parts: &[Part]) -> u32 {
    parts.iter().map(|p| p.bones).sum()
}

/// Oldest first: the body's own skeleton (index 0), then parts already installed in list order,
/// then the new ones in list order. The newest part is the last one.
pub fn age_order(parts: &[Part]) -> Vec<usize> {
    let mut order = Vec::with_capacity(parts.len());
    if !parts.is_empty() {
        order.push(0);
    }
    order.extend((1..parts.len()).filter(|&i| parts[i].installed));
    order.extend((1..parts.len()).filter(|&i| !parts[i].installed));
    order
}

/// For each part, the earliest part in LIST order that it exactly duplicates (that earlier copy is
/// the one the game's tag lookup returns). The earliest copy itself maps to `None`.
pub fn exact_duplicates(parts: &[Part]) -> Vec<Option<usize>> {
    let mut dup_of: Vec<Option<usize>> = alloc::vec![None; parts.len()];
    for i in 1..parts.len() {
        dup_of[i] = (0..i).find(|&k| dup_of[k].is_none() && parts[i].exact_duplicate_of(&parts[k]));
    }
    dup_of
}

/// Decides which parts to leave out so the total fits in `cap`. `None` when it already fits
/// (the guard then passes the game's list through untouched).
pub fn plan(parts: &[Part], cap: u32) -> Option<Plan> {
    let total_before = total_bones(parts);
    if total_before <= cap {
        return None;
    }
    let order = age_order(parts);
    let dup_of = exact_duplicates(parts);

    let mut drops = Vec::new();
    let mut total = total_before;
    // Pass 1: exact duplicates, newest first. The earliest copy always stays.
    for &i in order.iter().rev() {
        if total <= cap {
            break;
        }
        if let Some(of) = dup_of[i] {
            total -= parts[i].bones;
            drops.push((i, Reason::Duplicate { of }));
        }
    }
    // Pass 2 (last resort): newest non-base parts.
    for &i in order.iter().rev() {
        if total <= cap {
            break;
        }
        if i == 0 || drops.iter().any(|&(d, _)| d == i) || parts[i].bones == 0 {
            continue;
        }
        total -= parts[i].bones;
        drops.push((i, Reason::OverLimit));
    }
    Some(Plan { total_before, total_after: total, drops })
}

/// One log line per part.
pub fn describe_parts(parts: &[Part], plan: Option<&Plan>) -> String {
    let mut s = String::new();
    for (i, p) in parts.iter().enumerate() {
        let verdict = match plan.and_then(|pl| pl.drops.iter().find(|&&(d, _)| d == i)) {
            Some((_, Reason::Duplicate { of })) => {
                let k = &parts[*of];
                alloc::format!(
                    "DROPPED: exact duplicate ({} bones, same tags) of kept part {of} (id={:#010x} root_tag={:#06x}), which its meshes already use",
                    p.bones, k.id, k.root_tag
                )
            }
            Some((_, Reason::OverLimit)) => String::from(
                "DROPPED (last resort: newest part, not a duplicate; meshes bound only to it lose their bones in this build)",
            ),
            None => String::from("kept"),
        };
        let _ = writeln!(
            s,
            "  part {i:2}: id={:#010x} id2={:#010x} root_tag={:#06x} root_name={:#010x} bones={:4} {} {verdict}",
            p.id,
            p.id2,
            p.root_tag,
            p.root_name,
            p.bones,
            if p.installed { "installed" } else { "new      " },
        );
    }
    s
}

#[cfg(all(not(test), target_os = "windows", target_arch = "x86_64"))]
mod runtime {
    use super::*;
    use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
    use viper_rt::hooks;

    /// GTA VI 1.0.2.1 `AnimSkel_SetParts(animSkelComp, outFlags, nParts, parts[48], ids)` (`0x1447AF420`).
    const RVA_SET_PARTS: u32 = 0x047A_F420;
    /// `push r14; push rsi; push rdi; push rbp; push rbx; sub rsp, 0x40` (position independent).
    const PROLOGUE_SET_PARTS: &[u8] = &[0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x40];
    /// The instruction after the stolen bytes (`vmovdqa [rsp+0x30], xmm7`), checked as well.
    const NEXT_SET_PARTS: &[u8] = &[0xC5, 0xF9, 0x7F, 0x7C, 0x24, 0x30];

    const SD_BONES_PTR: usize = 40;
    const SD_ID: usize = 100;
    const SD_ID2: usize = 104;
    const SD_BONE_COUNT: usize = 108;
    const BONE_STRIDE: usize = 80;
    const BONE_TAG: usize = 28;
    const BONE_NAME: usize = 44;
    const SKEL_PART_COUNT: usize = 20;
    const SKEL_PARTS: usize = 24;
    const SKEL_TOTAL_BONES: usize = 0x1D4;

    static ENABLED: AtomicBool = AtomicBool::new(false);
    static ORIG: AtomicUsize = AtomicUsize::new(0);
    static ACTS: AtomicU32 = AtomicU32::new(0);
    static LAST_SIG: AtomicU64 = AtomicU64::new(0);
    static REPEATS: AtomicU32 = AtomicU32::new(0);
    static LAST_BEFORE: AtomicU32 = AtomicU32::new(0);
    static LAST_AFTER: AtomicU32 = AtomicU32::new(0);
    static LAST_DROPPED: AtomicU32 = AtomicU32::new(0);
    static LAST_MS: AtomicU64 = AtomicU64::new(0);

    type SetPartsFn = unsafe extern "win64" fn(usize, *mut u8, u32, *const usize, *const i32) -> usize;

    #[inline]
    fn rd<T: Copy>(addr: usize) -> Option<T> {
        if !crate::safe_mem::valid_range(addr, core::mem::size_of::<T>()) {
            return None;
        }
        crate::safe_mem::try_read::<T>(addr)
    }

    fn read_part(sd: usize, installed: bool, with_tags: bool) -> Option<Part> {
        let bones = rd::<u16>(sd + SD_BONE_COUNT)? as u32;
        let id = rd::<u32>(sd + SD_ID)?;
        let id2 = rd::<u32>(sd + SD_ID2)?;
        let bone_arr = rd::<usize>(sd + SD_BONES_PTR).unwrap_or(0);
        let (mut root_tag, mut root_name) = (0, 0);
        let mut tags = Vec::new();
        if bones > 0 && bone_arr != 0 {
            root_tag = rd::<u32>(bone_arr + BONE_TAG).unwrap_or(0);
            root_name = rd::<u32>(bone_arr + BONE_NAME).unwrap_or(0);
            if with_tags {
                tags.reserve(bones as usize);
                for b in 0..bones.min(4096) as usize {
                    match rd::<u32>(bone_arr + b * BONE_STRIDE + BONE_TAG) {
                        Some(t) => tags.push(t),
                        None => break,
                    }
                }
                tags.sort_unstable();
            }
        }
        Some(Part { id, id2, root_tag, root_name, bones, installed, tags })
    }

    /// The `crSkeleton` behind an anim skeleton component (`*(*(comp + 128) + 64)`).
    fn skeleton_of_component(comp: usize) -> usize {
        rd::<usize>(comp + 128)
            .filter(|&p| p != 0)
            .and_then(|p| rd::<usize>(p + 64))
            .unwrap_or(0)
    }

    fn installed_list(skel: usize) -> Vec<usize> {
        let mut v = Vec::new();
        if skel == 0 {
            return v;
        }
        let n = rd::<u32>(skel + SKEL_PART_COUNT).unwrap_or(0) as usize;
        for i in 0..n.min(MAX_PARTS) {
            if let Some(p) = rd::<usize>(skel + SKEL_PARTS + i * 8).filter(|&p| p != 0) {
                v.push(p);
            }
        }
        v
    }

    unsafe extern "win64" fn hook_set_parts(
        comp: usize,
        out: *mut u8,
        n: u32,
        parts: *const usize,
        ids: *const i32,
    ) -> usize {
        let orig: SetPartsFn = core::mem::transmute(ORIG.load(Ordering::Acquire));
        if !ENABLED.load(Ordering::Acquire) || parts.is_null() {
            return orig(comp, out, n, parts, ids);
        }
        let count = (n as usize).min(MAX_PARTS);
        // Fast path: sum the bone counts, as the game will.
        let mut total = 0u32;
        for i in 0..count {
            let sd = *parts.add(i);
            if sd != 0 {
                total += rd::<u16>(sd + SD_BONE_COUNT).unwrap_or(0) as u32;
            }
        }
        if total <= MAX_TOTAL_BONES {
            return orig(comp, out, n, parts, ids);
        }

        let installed = installed_list(skeleton_of_component(comp));
        let mut infos: Vec<Part> = Vec::with_capacity(count);
        let mut ptrs: Vec<usize> = Vec::with_capacity(count);
        for i in 0..count {
            let sd = *parts.add(i);
            let p = if sd == 0 {
                Part::default()
            } else {
                read_part(sd, installed.contains(&sd), true).unwrap_or_default()
            };
            infos.push(p);
            ptrs.push(sd);
        }
        let Some(plan) = plan(&infos, MAX_TOTAL_BONES) else {
            return orig(comp, out, n, parts, ids);
        };

        let mut new_parts = [0usize; MAX_PARTS];
        let mut new_ids = [0i32; MAX_PARTS + 1];
        let mut kept = 0usize;
        for i in 0..count {
            if plan.keeps(i) {
                new_parts[kept] = ptrs[i];
                if !ids.is_null() {
                    new_ids[kept] = *ids.add(i);
                }
                kept += 1;
            }
        }
        // The id list keeps its count right after the 48 entries (`+192`), as the game builds it.
        new_ids[MAX_PARTS] = kept as i32;

        note_action(&infos, &plan, kept);
        let ids_ptr = if ids.is_null() { core::ptr::null() } else { new_ids.as_ptr() };
        orig(comp, out, kept as u32, new_parts.as_ptr(), ids_ptr)
    }

    fn note_action(infos: &[Part], plan: &Plan, kept: usize) {
        ACTS.fetch_add(1, Ordering::AcqRel);
        LAST_BEFORE.store(plan.total_before, Ordering::Release);
        LAST_AFTER.store(plan.total_after, Ordering::Release);
        LAST_DROPPED.store(plan.drops.len() as u32, Ordering::Release);
        LAST_MS.store(viper_rt::sys::now_ms(), Ordering::Release);
        // One full log per distinct situation; the game may rebuild the same list many times.
        let mut sig: u64 = 0xcbf2_9ce4_8422_2325 ^ infos.len() as u64;
        for &(i, _) in &plan.drops {
            sig = (sig ^ ((infos[i].id as u64) << 32 | infos[i].id2 as u64)).wrapping_mul(0x100_0000_01b3);
        }
        for p in infos {
            sig = (sig ^ p.id as u64).wrapping_mul(0x100_0000_01b3);
        }
        if LAST_SIG.swap(sig, Ordering::AcqRel) == sig {
            REPEATS.fetch_add(1, Ordering::AcqRel);
            return;
        }
        let repeats = REPEATS.swap(0, Ordering::AcqRel);
        viper::log!(
            "skeleton guard: this build would stop the game ({} parts / {} bones, limit {}, the game stops at {}); \
             gave it {kept} parts / {} bones, dropped {} (earlier situation repeated {repeats} more times):\n{}",
            infos.len(),
            plan.total_before,
            MAX_TOTAL_BONES,
            MAX_TOTAL_BONES + 1,
            plan.total_after,
            plan.drops.len(),
            describe_parts(infos, Some(plan)),
        );
        if plan.total_after > MAX_TOTAL_BONES {
            viper::log!("skeleton guard: WARNING still {} bones after dropping every part but the body's own", plan.total_after);
        }
    }

    pub fn install() {
        let base = hooks::game_base();
        let size = hooks::game_size();
        if base == 0 || (RVA_SET_PARTS as usize) + 16 > size {
            viper::log!("skeleton guard: not installed (game image unavailable)");
            return;
        }
        // The stolen bytes are checked by detour_or_chain; also check the instruction after them so
        // a different build with the same first ten bytes is not patched.
        let next = (base + RVA_SET_PARTS as usize + PROLOGUE_SET_PARTS.len()) as *const u8;
        let first = unsafe { *((base + RVA_SET_PARTS as usize) as *const u8) };
        let next_ok =
            unsafe { core::slice::from_raw_parts(next, NEXT_SET_PARTS.len()) } == NEXT_SET_PARTS;
        if first != 0xE9 && first != 0xFF && !next_ok {
            viper::log!("skeleton guard: not installed (AnimSkel_SetParts bytes differ from GTA VI 1.0.2.1)");
            return;
        }
        let res = unsafe {
            crate::wardrobe_native::detour_or_chain_rva(
                RVA_SET_PARTS,
                PROLOGUE_SET_PARTS,
                hook_set_parts as *const () as usize,
                &ORIG,
            )
        };
        match res {
            Ok(mode) => {
                ENABLED.store(true, Ordering::Release);
                viper::log!(
                    "skeleton guard: AnimSkel_SetParts (0x1447AF420) hooked ({mode}); keeps skeletons at or under {MAX_TOTAL_BONES} bones"
                );
            }
            Err(e) => viper::log!("skeleton guard: not installed: {e}"),
        }
    }

    pub fn shutdown() {
        ENABLED.store(false, Ordering::Release);
    }

    pub fn dump(who: &str, skel: usize) {
        let acts = ACTS.load(Ordering::Acquire);
        let guard = if ENABLED.load(Ordering::Acquire) { "on" } else { "OFF (not installed)" };
        let last = if acts == 0 {
            String::from("it has not had to act yet")
        } else {
            alloc::format!(
                "acted {acts} times, last {} ms ago: {} -> {} bones, {} parts dropped",
                viper_rt::sys::now_ms().saturating_sub(LAST_MS.load(Ordering::Acquire)),
                LAST_BEFORE.load(Ordering::Acquire),
                LAST_AFTER.load(Ordering::Acquire),
                LAST_DROPPED.load(Ordering::Acquire),
            )
        };
        if skel == 0 {
            viper::log!("[SKELETON PARTS] {who}: no skeleton found (guard {guard}; {last})");
            return;
        }
        let total = rd::<i32>(skel + SKEL_TOTAL_BONES).unwrap_or(-1);
        let list = installed_list(skel);
        let infos: Vec<Part> = list.iter().map(|&sd| read_part(sd, true, false).unwrap_or_default()).collect();
        viper::log!(
            "[SKELETON PARTS] {who}: skel={skel:#x}, {} parts, total bones {total} (sum {}; the game stops at {}); guard {guard}; {last}\n{}",
            infos.len(),
            total_bones(&infos),
            MAX_TOTAL_BONES + 1,
            describe_parts(&infos, None),
        );
    }
}

#[cfg(not(all(not(test), target_os = "windows", target_arch = "x86_64")))]
mod runtime {
    pub fn install() {}
    pub fn shutdown() {}
    pub fn dump(_who: &str, _skel: usize) {}
}

pub fn install() {
    runtime::install();
}

pub fn shutdown() {
    runtime::shutdown();
}

/// Logs the live skeleton parts of `ped_addr` (`Height scale > Dump skeleton parts`).
pub fn dump(who: &str, ped_addr: usize) {
    runtime::dump(who, crate::height::skeleton_of(ped_addr));
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    /// A part whose bones are `root` plus `tags`.
    fn part(id: u32, root: u32, tags: core::ops::Range<u32>, installed: bool) -> Part {
        let mut all: Vec<u32> = tags.collect();
        all.push(root);
        all.sort_unstable();
        Part { id, id2: id, root_tag: root, root_name: root, bones: all.len() as u32, installed, tags: all }
    }

    #[test]
    fn under_the_limit_changes_nothing() {
        let parts = vec![part(1, 0, 1..868, true), part(2, 900, 1000..1231, false)];
        assert_eq!(total_bones(&parts), 868 + 232);
        assert_eq!(plan(&parts, MAX_TOTAL_BONES), None);
    }

    #[test]
    fn under_the_limit_keeps_even_exact_duplicates() {
        let parts = vec![part(1, 0, 1..500, true), part(10, 7, 3000..3231, true), part(11, 7, 3000..3231, false)];
        assert_eq!(total_bones(&parts), 500 + 2 * 232);
        assert_eq!(plan(&parts, MAX_TOTAL_BONES), None);
    }

    #[test]
    fn exactly_1140_passes_and_1141_does_not() {
        let at = vec![part(1, 0, 1..1140, true)];
        assert_eq!(total_bones(&at), 1140);
        assert_eq!(plan(&at, MAX_TOTAL_BONES), None);
        let over = vec![part(1, 0, 1..1000, true), part(2, 5000, 6000..6140, false)];
        assert_eq!(total_bones(&over), 1141);
        assert!(plan(&over, MAX_TOTAL_BONES).is_some());
    }

    #[test]
    fn rig_cloned_three_times_keeps_the_first_copy() {
        // Body (868) + the same 232-bone rig (same root tag) on three pieces with different ids.
        let parts = vec![
            part(1, 0, 1..868, true),
            part(10, 0x7001, 3000..3231, true),
            part(11, 0x7001, 3000..3231, false),
            part(12, 0x7001, 3000..3231, false),
        ];
        assert_eq!(total_bones(&parts), 868 + 3 * 232);
        let p = plan(&parts, MAX_TOTAL_BONES).unwrap();
        // Newest copy goes first, then the next; the first copy (which tag lookups find) stays.
        assert_eq!(p.drops, vec![(3, Reason::Duplicate { of: 1 }), (2, Reason::Duplicate { of: 1 })]);
        assert_eq!(p.total_after, 868 + 232);
        assert!(p.keeps(0) && p.keeps(1));
    }

    #[test]
    fn drops_only_as_many_duplicates_as_needed() {
        // 700 + 3 x 200 = 1300: dropping one copy (1100) is enough.
        let parts = vec![
            part(1, 0, 1..700, true),
            part(10, 9, 3000..3199, false),
            part(11, 9, 3000..3199, false),
            part(12, 9, 3000..3199, false),
        ];
        let p = plan(&parts, MAX_TOTAL_BONES).unwrap();
        assert_eq!(p.drops, vec![(3, Reason::Duplicate { of: 1 })]);
        assert_eq!(p.total_after, 1100);
    }

    #[test]
    fn keeps_the_earliest_copy_in_list_order_even_if_it_is_new() {
        // Index 1 is new, index 2 already installed: index 2 is the duplicate of index 1, because
        // the game's tag lookup returns the earliest part in the list.
        let parts = vec![
            part(1, 0, 1..868, true),
            part(10, 9, 3000..3231, false),
            part(11, 9, 3000..3231, true),
        ];
        let p = plan(&parts, MAX_TOTAL_BONES).unwrap();
        assert_eq!(p.drops, vec![(2, Reason::Duplicate { of: 1 })]);
    }

    #[test]
    fn partial_overlap_is_never_a_duplicate() {
        // Subset of a kept part.
        let subset = vec![
            part(1, 0, 1..800, true),
            part(10, 9, 3000..3300, true),
            part(11, 9, 3100..3200, false),
        ];
        assert_eq!(exact_duplicates(&subset), vec![None, None, None]);
        // Same bones but a different root tag.
        let other_root = vec![part(1, 0, 1..868, true), part(10, 0x7001, 3000..3231, true), part(11, 0x7002, 3000..3231, false)];
        assert_eq!(exact_duplicates(&other_root), vec![None, None, None]);
        // One bone more.
        let longer = vec![part(1, 0, 1..868, true), part(10, 9, 3000..3231, true), part(11, 9, 3000..3232, false)];
        assert_eq!(exact_duplicates(&longer), vec![None, None, None]);
        // Over the limit these go through the last-resort pass instead.
        let p = plan(&other_root, MAX_TOTAL_BONES).unwrap();
        assert_eq!(p.drops, vec![(2, Reason::OverLimit)]);
    }

    #[test]
    fn incomplete_tag_lists_never_match() {
        let mut a = part(10, 9, 3000..3231, true);
        let mut b = part(11, 9, 3000..3231, false);
        assert!(b.exact_duplicate_of(&a));
        b.tags.pop();
        assert!(!b.exact_duplicate_of(&a));
        a.tags.clear();
        b = part(11, 9, 3000..3231, false);
        assert!(!b.exact_duplicate_of(&a));
    }

    #[test]
    fn unique_parts_fall_back_to_newest_non_base() {
        let parts = vec![
            part(1, 0, 1..868, true),
            part(10, 0x7001, 3000..3231, true),
            part(11, 0x7002, 4000..4231, false),
            part(12, 0x7003, 5000..5050, false),
        ];
        let p = plan(&parts, MAX_TOTAL_BONES).unwrap();
        // Newest first: 3 (51 bones) is not enough, 2 (232) brings it under.
        assert_eq!(p.drops, vec![(3, Reason::OverLimit), (2, Reason::OverLimit)]);
        assert_eq!(p.total_after, 868 + 232);
    }

    #[test]
    fn duplicates_go_before_any_unique_part() {
        let parts = vec![
            part(1, 0, 1..800, true),
            part(10, 9, 3000..3199, true),
            part(20, 8, 7000..7100, false), // unique and newest
            part(11, 9, 3000..3199, true),  // exact duplicate of part 1
        ];
        let p = plan(&parts, MAX_TOTAL_BONES).unwrap();
        assert_eq!(p.drops, vec![(3, Reason::Duplicate { of: 1 })]);
        assert!(p.keeps(2));
    }

    #[test]
    fn never_drops_the_body_skeleton() {
        let parts = vec![part(1, 0, 1..1300, true), part(2, 9, 2000..2010, false)];
        let p = plan(&parts, MAX_TOTAL_BONES).unwrap();
        assert_eq!(p.drops, vec![(1, Reason::OverLimit)]);
        assert!(p.keeps(0));
        assert!(p.total_after > MAX_TOTAL_BONES);
    }

    #[test]
    fn age_order_is_base_installed_then_new() {
        let parts = vec![
            part(1, 0, 1..3, true),
            part(2, 9, 10..12, false),
            part(3, 9, 20..22, true),
            part(4, 9, 30..32, false),
        ];
        assert_eq!(age_order(&parts), vec![0, 2, 1, 3]);
    }

    #[test]
    fn describe_names_the_covering_part() {
        let parts = vec![part(1, 0, 1..600, true), part(10, 7, 3000..3300, false), part(11, 7, 3000..3300, false)];
        let p = plan(&parts, MAX_TOTAL_BONES).unwrap();
        assert_eq!(p.drops, vec![(2, Reason::Duplicate { of: 1 })]);
        let s = describe_parts(&parts, Some(&p));
        assert!(s.contains("part  2"));
        assert!(s.contains("exact duplicate (301 bones, same tags) of kept part 1 (id=0x0000000a root_tag=0x0007)"));
        assert_eq!(s.lines().count(), 3);
    }
}
