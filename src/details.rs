//! Preserves lower-body details (genitals, genital hair, body hair, and optionally lower-body /
//! leg skin & toenails) when wearing leg tights, stockings, leggings, socks, underwear, and other
//! lower-body clothing.
//!
//! GTA VI modifies lower-body details through two verified catalog mechanisms on 1.0.2.1:
//! 1. **Detail-hide variant trigger (`0x6E40_CCF6`)**: Lower-body garments (`basebottoms` tights,
//!    `undies`, `lingerie`, `pants`, `shorts`, `dress`, `swimsuit`, `fullbody`) list `0x6E40_CCF6`
//!    in `VARIANT + 0x48`. During outfit composition, the engine checks `HAS_STYLE(piece, 0x6E40_CCF6)`
//!    and switches matching body-detail base records (`bodygenitals2`, `bodygenitals`, `genitalhair`,
//!    `bodyhair`) to a blank placeholder mesh (`0x1A49_A1C5_BB7D_A0A2`). Even sheer female tights
//!    (`FEDBE4B4`), g-strings, thongs, and teddies with zero body-cull masks trigger this swap.
//! 2. **Body-cull bitmasks (`VARIANT + 0x60` `HIDES`)**: Opaque leggings, sports tights, high socks,
//!    briefs, swimwear, and lingerie bodysuits also set 256-bit culling masks on `layer_2`
//!    (`0xE062_2B84` — `bodylowers`, `bodygenitals`, `bodygenitals2`, `genitalhair`, `leghair`),
//!    including female-only bit 251 (index 250), plus `layer_5` (`0xEDF7_46AE`, toenails) on socks.
//!
//! Performance & zero-hitch design:
//! - Uses a multi-entry sorted [`RegionCache`] so an entire catalog sweep issues only ~15–40
//!   `VirtualQuery` syscalls instead of tens of thousands.
//! - Never scans the full catalog periodically when NPC sets stream in/out of the world. After the
//!   one-time time-sliced sweep completes (4 ms per-tick budget, normally 1 tick / ~2 ms), periodic
//!   ticks do zero work and zero syscalls.
//! - Newly streamed clothing items previewed or equipped by the player are patched on demand via
//!   O(1) Swiss-table lookup in [`State::patch_items`] right before `fast::prepare`.
//! - All in-memory patches record original bytes and restore them cleanly when disabled or unloaded.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use viper::appearance::Item;

#[cfg(not(test))]
use crate::catalog::{
    self, PiecesTable, HIDES, HIDE_COUNT, HIDE_SIZE, PARENT, PIECE_KIND, PIECE_SIZE, VARIANTS,
    VARIANT_COUNT, VARIANT_MODEL, VARIANT_SIZE,
};
#[cfg(not(test))]
use viper_rt::engine::rd;
#[cfg(not(test))]
use viper_rt::sys;

/// Persisted file in the mod's store folder (`mods/viper_appearance_menu/body_details.txt`).
pub const OPTIONS_FILE: &str = "body_details.txt";

/// Style hash triggered via `VARIANT + 0x48` on lower-body clothing that swaps `bodygenitals2`,
/// `bodygenitals`, `genitalhair`, and `bodyhair` to a blank placeholder mesh.
pub const DETAIL_HIDE_STYLE: u32 = 0x6E40_CCF6;

/// Non-matching sentinel hash written in place of [`DETAIL_HIDE_STYLE`] while
/// `keep_lower_details` is enabled. Also filtered out by `catalog::variants()`.
pub const SUPPRESSED_DETAIL_STYLE: u32 = 0x6E40_CCF7;

/// Blank placeholder drawable GUID referenced by the `0x6E40_CCF6` variants on all 6 body-detail
/// base records.
pub const BLANK_MODEL: u64 = 0x1A49_A1C5_BB7D_A0A2;

/// Known core body-detail base piece hashes that carry the `0x6E40_CCF6` blank-mesh variant.
/// Patched immediately via O(1) lookups before any catalog sweep.
pub const CORE_DETAIL_BASES: [u32; 6] = [
    0xDC18_0DCE, // bodygenitals2 parent (female lower-body detail)
    0x6D06_9BF3, // bodygenitals parent
    0x04B7_A85F, // genitalhair base 1
    0x0C3E_F4A5, // genitalhair base 2
    0x99FF_E38D, // bodyhair base 1
    0xFB4E_B459, // bodyhair base 2
];

/// `layer_2`: `bodylowers`, `bodygenitals`, `bodygenitals2`, `genitalhair`, `leghair`.
pub const LAYER_LOWER: u32 = 0xE062_2B84;
/// `layer_5`: `toenails`, `fingernails`, `bras`.
pub const LAYER_NAILS: u32 = 0xEDF7_46AE;

/// 0-based bit index for 1-based region 251 on `layer_2` (`0xE062_2B84`), set only on female
/// (`FR1`) lower garments (`basebottoms`, `pantsleggings`, `undies`, `lingerie`).
pub const FEMALE_PELVIS_BIT: usize = 250;

/// Max milliseconds spent in a single chunk of the one-time/on-toggle catalog sweep.
const SWEEP_BUDGET_MS: u64 = 4;
/// Check clock every N Swiss-table groups (64 groups = up to 1,024 slots).
const SWEEP_CHECK_STRIDE: usize = 64;
/// Max cached OS memory regions in [`RegionCache`].
const MAX_CACHED_REGIONS: usize = 256;

// Verified kind hashes from `kinds.rs`.
const KIND_BASEBOTTOMS: u32 = 0x4E34_7DC1;
const KIND_SOCKS: u32 = 0x7B42_0F92;
const KIND_UNDIES: u32 = 0x768B_C00A;
const KIND_LINGERIE: u32 = 0xB26E_035D;
const KIND_PANTS: u32 = 0x1D4C_528A;
const KIND_SHORTS: u32 = 0x9173_11A8;
const KIND_SKIRTS: u32 = 0xA0E3_AB7F;
const KIND_BODYSUIT: u32 = 0x9088_52AF;
const KIND_SWIMSUIT: u32 = 0x1FA3_2872;
const KIND_DRESS: u32 = 0xE067_789F;
const KIND_FULLBODY: u32 = 0xAC82_AD6B;

/// Known leggings model GUIDs under `KIND_PANTS` (fast O(1) check before falling back to
/// `mesh::name_of` only on `KIND_PANTS` variants with a `LAYER_LOWER` hide mask).
const KNOWN_LEGGINGS_MODELS: [u64; 11] = [
    0x01C1_49BA_DAC9_E22F,
    0x4FCD_B66D_6EA5_AFFE,
    0x57CD_D615_3EFD_4690,
    0x6ADE_EBE5_1D83_1FC7,
    0x6EA2_26BD_CE97_C060,
    0xA41B_B05F_A0C6_417D,
    0xCF88_6E5E_7264_5512,
    0xD6E2_547D_66BD_87C2,
    0xDDAE_6DD3_299B_DF17,
    0xE733_9E06_5CE6_AD21,
    0xF61F_D83B_8D6D_513E,
];

/// Returns `true` for lower-body / full-body garment kinds whose `layer_2` (`0xE062_2B84`) mask
/// can carry female pelvis/genital bit 251.
pub fn is_lower_garment_kind(kind_hash: u32) -> bool {
    matches!(
        kind_hash,
        KIND_BASEBOTTOMS
            | KIND_UNDIES
            | KIND_LINGERIE
            | KIND_PANTS
            | KIND_SHORTS
            | KIND_SKIRTS
            | KIND_BODYSUIT
            | KIND_SWIMSUIT
            | KIND_DRESS
            | KIND_FULLBODY
    )
}

/// Returns `true` for leg tights, leggings, socks/stockings, underwear, and lingerie whose
/// `layer_2` (and `layer_5` toenails on socks) body-cull mask should be cleared when
/// `no_tights_cull` is enabled.
pub fn is_tights_or_socks_kind(kind_hash: u32, model_name: Option<&str>) -> bool {
    if matches!(kind_hash, KIND_BASEBOTTOMS | KIND_SOCKS | KIND_UNDIES | KIND_LINGERIE) {
        return true;
    }
    if kind_hash == KIND_PANTS {
        if let Some(name) = model_name {
            let lower = name.to_ascii_lowercase();
            return lower.contains("legging") || lower.contains("tight") || lower.contains("stocking");
        }
    }
    false
}

/// Fast leggings/tights check for `KIND_PANTS` that avoids scanning `models.bin` for known GUIDs
/// and only calls `lookup_name` when `kind_hash == KIND_PANTS`.
pub fn is_tights_or_socks_fast<F: FnOnce(u64) -> Option<&'static str>>(
    kind_hash: u32,
    model_id: u64,
    lookup_name: F,
) -> bool {
    if matches!(kind_hash, KIND_BASEBOTTOMS | KIND_SOCKS | KIND_UNDIES | KIND_LINGERIE) {
        return true;
    }
    if kind_hash == KIND_PANTS && model_id != 0 {
        if KNOWN_LEGGINGS_MODELS.contains(&model_id) {
            return true;
        }
        return is_tights_or_socks_kind(kind_hash, lookup_name(model_id));
    }
    false
}

/// Pure transformation for one 32-byte `HIDES` mask on `(layer, kind_hash, model_name)`.
/// Returns `Some(patched)` only when at least one bit changes; `None` if untouched.
#[cfg(test)]
pub fn compute_patched_mask(
    orig: [u8; 32],
    layer: u32,
    kind_hash: u32,
    model_name: Option<&str>,
    keep_lower_details: bool,
    no_tights_cull: bool,
) -> Option<[u8; 32]> {
    let mut next = orig;
    if no_tights_cull && is_tights_or_socks_kind(kind_hash, model_name) {
        if layer == LAYER_LOWER || (layer == LAYER_NAILS && kind_hash == KIND_SOCKS) {
            next = [0u8; 32];
        }
    } else if keep_lower_details && layer == LAYER_LOWER && is_lower_garment_kind(kind_hash) {
        next[FEMALE_PELVIS_BIT / 8] &= !(1u8 << (FEMALE_PELVIS_BIT % 8));
    }
    (next != orig).then_some(next)
}

/// Lazy version of [`compute_patched_mask`] that only resolves `model_name` when
/// `no_tights_cull && layer == LAYER_LOWER && kind_hash == KIND_PANTS`.
pub fn compute_patched_mask_lazy<F: FnOnce(u64) -> Option<&'static str>>(
    orig: [u8; 32],
    layer: u32,
    kind_hash: u32,
    model_id: u64,
    keep_lower_details: bool,
    no_tights_cull: bool,
    lookup_name: F,
) -> Option<[u8; 32]> {
    let mut next = orig;
    let clear_all = no_tights_cull
        && ((layer == LAYER_LOWER && is_tights_or_socks_fast(kind_hash, model_id, lookup_name))
            || (layer == LAYER_NAILS && kind_hash == KIND_SOCKS));
    if clear_all {
        next = [0u8; 32];
    } else if keep_lower_details && layer == LAYER_LOWER && is_lower_garment_kind(kind_hash) {
        next[FEMALE_PELVIS_BIT / 8] &= !(1u8 << (FEMALE_PELVIS_BIT % 8));
    }
    (next != orig).then_some(next)
}

// =================================================================================================
// Multi-region OS memory cache (eliminates per-piece VirtualQuery syscall storms)
// =================================================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CachedRegion {
    pub base: usize,
    pub end: usize,
    pub readable: bool,
    pub writable: bool,
}

/// Sorted cache of OS virtual memory regions queried during one pass.
/// Binary-searched in O(log R) so thousands of catalog reads across a handful of heap arenas make
/// only ~10–40 `VirtualQuery` syscalls instead of 50,000+.
#[derive(Default)]
pub struct RegionCache {
    regions: Vec<CachedRegion>,
    pub queries: usize,
}

impl RegionCache {
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.regions.len()
    }

    fn find(&self, addr: usize) -> Option<CachedRegion> {
        let idx = self.regions.partition_point(|r| r.end <= addr);
        let r = self.regions.get(idx).copied()?;
        (r.base <= addr && addr < r.end).then_some(r)
    }

    fn insert(&mut self, reg: CachedRegion) {
        if reg.end <= reg.base {
            return;
        }
        if self.regions.len() >= MAX_CACHED_REGIONS {
            // Drop oldest-half style eviction? Keeping sorted order: clear and start fresh is rare
            // (>256 distinct OS arenas in one pass) and keeps worst-case O(log 256).
            self.regions.clear();
        }
        let idx = self.regions.partition_point(|r| r.base < reg.base);
        if let Some(existing) = self.regions.get_mut(idx) {
            if existing.base == reg.base {
                *existing = reg;
                return;
            }
        }
        self.regions.insert(idx, reg);
    }

    /// Checks `[at, at + len)` for readability (and optionally writability), calling `query_fn`
    /// only on cache misses.
    pub fn check_with<F>(&mut self, at: usize, len: usize, need_write: bool, mut query_fn: F) -> bool
    where
        F: FnMut(usize) -> Option<CachedRegion>,
    {
        if !(0x1_0000..0x7FFF_FFFE_0000).contains(&at) {
            return false;
        }
        let Some(end) = at.checked_add(len) else {
            return false;
        };
        let mut p = at;
        while p < end {
            let reg = match self.find(p) {
                Some(r) => r,
                None => {
                    self.queries += 1;
                    let Some(r) = query_fn(p) else { return false };
                    if r.end <= p {
                        return false;
                    }
                    self.insert(r);
                    r
                }
            };
            if !reg.readable || (need_write && !reg.writable) || reg.end <= p {
                return false;
            }
            p = reg.end;
        }
        true
    }

    #[cfg(not(test))]
    pub fn ok_read(&mut self, at: usize, len: usize) -> bool {
        self.check_with(at, len, false, query_os_region)
    }

    #[cfg(not(test))]
    pub fn ok_write(&mut self, at: usize, len: usize) -> bool {
        self.check_with(at, len, true, query_os_region)
    }

    #[cfg(not(test))]
    pub fn get<T: Copy>(&mut self, at: usize) -> Option<T> {
        // SAFETY: range verified committed and readable via RegionCache.
        self.ok_read(at, core::mem::size_of::<T>()).then(|| unsafe { rd(at) })
    }
}

#[cfg(not(test))]
fn query_os_region(addr: usize) -> Option<CachedRegion> {
    let r = sys::query(addr)?;
    let end = r.base.checked_add(r.size)?;
    Some(CachedRegion { base: r.base, end, readable: r.readable(), writable: r.writable() })
}

// =================================================================================================
// Options persistence (body_details.txt + TOML override resolution)
// =================================================================================================

/// Parsed options from `body_details.txt`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ParsedOptions {
    pub keep_lower_details: Option<bool>,
    pub no_tights_cull: Option<bool>,
    pub toml_keep: Option<Option<bool>>,
    pub toml_cull: Option<Option<bool>>,
}

fn parse_bool(v: &str) -> Option<bool> {
    match v.trim() {
        "true" | "1" | "yes" | "on" => Some(true),
        "false" | "0" | "no" | "off" => Some(false),
        _ => None,
    }
}

fn parse_opt_bool(v: &str) -> Option<Option<bool>> {
    match v.trim() {
        "none" => Some(None),
        other => parse_bool(other).map(Some),
    }
}

fn fmt_opt_bool(v: Option<bool>) -> &'static str {
    match v {
        Some(true) => "true",
        Some(false) => "false",
        None => "none",
    }
}

pub fn parse_options(text: &str) -> ParsedOptions {
    let mut out = ParsedOptions::default();
    for line in text.trim_start_matches('\u{FEFF}').lines() {
        let Some((k, v)) = line.trim().split_once('=') else { continue };
        match k.trim() {
            "keep_lower_details" => out.keep_lower_details = parse_bool(v),
            "no_tights_cull" => out.no_tights_cull = parse_bool(v),
            "toml_keep" => out.toml_keep = parse_opt_bool(v),
            "toml_cull" => out.toml_cull = parse_opt_bool(v),
            _ => {}
        }
    }
    out
}

pub fn format_options(
    keep_lower_details: bool,
    no_tights_cull: bool,
    toml_keep: Option<bool>,
    toml_cull: Option<bool>,
) -> String {
    format!(
        "keep_lower_details={keep_lower_details}\nno_tights_cull={no_tights_cull}\ntoml_keep={}\ntoml_cull={}\n",
        fmt_opt_bool(toml_keep),
        fmt_opt_bool(toml_cull),
    )
}

/// Resolves effective `(keep_lower_details, no_tights_cull, should_rewrite_file)` from startup
/// TOML settings and `body_details.txt`.
pub fn resolve_options(
    toml_keep: Option<bool>,
    toml_cull: Option<bool>,
    file_text: Option<&str>,
) -> (bool, bool, bool) {
    let Some(text) = file_text else {
        return (toml_keep.unwrap_or(false), toml_cull.unwrap_or(false), false);
    };
    let parsed = parse_options(text);
    let mut rewrite = false;
    let keep = if let Some(prev) = parsed.toml_keep {
        if prev != toml_keep {
            rewrite = true;
            toml_keep.unwrap_or(false)
        } else {
            parsed.keep_lower_details.unwrap_or_else(|| toml_keep.unwrap_or(false))
        }
    } else {
        parsed.keep_lower_details.unwrap_or_else(|| toml_keep.unwrap_or(false))
    };
    let cull = if let Some(prev) = parsed.toml_cull {
        if prev != toml_cull {
            rewrite = true;
            toml_cull.unwrap_or(false)
        } else {
            parsed.no_tights_cull.unwrap_or_else(|| toml_cull.unwrap_or(false))
        }
    } else {
        parsed.no_tights_cull.unwrap_or_else(|| toml_cull.unwrap_or(false))
    };
    (keep, cull, rewrite)
}

// =================================================================================================
// O(1) Swiss-table piece lookup & incremental patcher
// =================================================================================================

#[cfg(not(test))]
fn lookup_piece(tbl: &PiecesTable, mem: &mut RegionCache, hash: u32) -> Option<usize> {
    if hash == 0 {
        return None;
    }
    let tag = (hash & 0x7F) as u8;
    let mask = tbl.group_count - 1;
    let mut g = ((hash >> 7) as usize) & mask;
    let max_index = tbl.group_count * 16;
    for _ in 0..tbl.group_count {
        let base = tbl.groups + g * 0xD0;
        let ctrl: [u8; 16] = mem.get(base)?;
        let mut saw_empty = false;
        for (i, &c) in ctrl.iter().enumerate() {
            if c == tag {
                let [k, index]: [u32; 2] = mem.get(base + 0x10 + 12 * i)?;
                if k == hash && (index as usize) < max_index {
                    let rec = tbl.records + index as usize * PIECE_SIZE;
                    if mem.get::<u32>(rec) == Some(hash) {
                        return Some(rec);
                    }
                }
            } else if c == 0x80 {
                saw_empty = true;
            }
        }
        if saw_empty {
            return None;
        }
        g = (g + 1) & mask;
    }
    None
}

#[cfg(not(test))]
fn resolve_kind(tbl: &PiecesTable, mem: &mut RegionCache, mut rec: usize) -> u32 {
    for _ in 0..8 {
        match mem.get::<u32>(rec + PIECE_KIND) {
            Some(k) if k != 0 => return k,
            Some(_) => {}
            None => return 0,
        }
        let parent = mem.get::<u32>(rec + PARENT).unwrap_or(0);
        if parent == 0 {
            return 0;
        }
        let Some(next) = lookup_piece(tbl, mem, parent) else { return 0 };
        rec = next;
    }
    0
}

#[derive(Clone, Copy)]
struct MaskPatch {
    old: [u8; 32],
    new: [u8; 32],
}

/// Summary returned by one sweep/patch step.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StepStats {
    pub added_styles: usize,
    pub added_masks: usize,
    pub queries: usize,
    pub elapsed_ms: u64,
    pub completed: bool,
}

/// Tracks active lower-body detail preservation flags and all reversible in-memory patches.
#[derive(Default)]
pub struct State {
    pub keep_lower_details: bool,
    pub no_tights_cull: bool,
    pub toml_keep: Option<bool>,
    pub toml_cull: Option<bool>,
    applied_keep: bool,
    applied_cull: bool,
    /// One-time / on-toggle sweep cursor over `PIECES` Swiss-table groups.
    sweep_cursor: usize,
    sweep_done: bool,
    sweep_added_styles: usize,
    sweep_added_masks: usize,
    sweep_queries: usize,
    sweep_ms: u64,
    /// `(piece_hash, record_addr)` already processed in the current active mode.
    seen_pieces: BTreeSet<(u32, usize)>,
    /// Variant header addresses patched from `0x6E40_CCF6` -> `0x6E40_CCF7`.
    style_patches: BTreeSet<usize>,
    /// `HIDES` 32-byte mask addresses patched -> `(old, new)`.
    mask_patches: BTreeMap<usize, MaskPatch>,
}

impl State {
    pub fn new(toml_keep: Option<bool>, toml_cull: Option<bool>) -> Self {
        Self {
            keep_lower_details: toml_keep.unwrap_or(false),
            no_tights_cull: toml_cull.unwrap_or(false),
            toml_keep,
            toml_cull,
            ..Self::default()
        }
    }

    pub fn any_active(&self) -> bool {
        self.keep_lower_details || self.no_tights_cull
    }

    /// Returns `true` ONLY while an initial or post-toggle sweep still has remaining work.
    /// Once `sweep_done` is `true`, periodic ticks do zero work and zero `VirtualQuery` syscalls.
    pub fn needs_sweep(&self) -> bool {
        if !self.any_active() {
            return !self.style_patches.is_empty()
                || !self.mask_patches.is_empty()
                || self.applied_keep
                || self.applied_cull;
        }
        let mode_changed =
            self.keep_lower_details != self.applied_keep || self.no_tights_cull != self.applied_cull;
        mode_changed || !self.sweep_done
    }

    pub fn active_patch_counts(&self) -> (usize, usize) {
        (self.style_patches.len(), self.mask_patches.len())
    }

    /// Restores every active in-memory patch whose memory is still committed, writable, and still
    /// holds our patched bytes. Uses a [`RegionCache`] so restore issues only a handful of syscalls.
    pub fn restore_all(&mut self) {
        #[cfg(not(test))]
        {
            let mut mem = RegionCache::default();
            let mut restored_styles = 0usize;
            for at in core::mem::take(&mut self.style_patches) {
                if mem.ok_write(at, 4) && unsafe { rd::<u32>(at) } == SUPPRESSED_DETAIL_STYLE {
                    // SAFETY: page verified readable+writable and still holds our sentinel hash.
                    unsafe { core::ptr::write_unaligned(at as *mut u32, DETAIL_HIDE_STYLE) };
                    restored_styles += 1;
                }
            }
            let mut restored_masks = 0usize;
            for (at, p) in core::mem::take(&mut self.mask_patches) {
                if mem.ok_write(at, 32) && unsafe { rd::<[u8; 32]>(at) } == p.new {
                    // SAFETY: page verified readable+writable and still holds our patched mask.
                    unsafe { core::ptr::copy_nonoverlapping(p.old.as_ptr(), at as *mut u8, 32) };
                    restored_masks += 1;
                }
            }
            if restored_styles > 0 || restored_masks > 0 {
                viper::log!(
                    "appearance: restored {restored_styles} detail-hide style(s) and {restored_masks} body-cull mask(s) ({} queries)",
                    mem.queries,
                );
            }
        }
        #[cfg(test)]
        {
            self.style_patches.clear();
            self.mask_patches.clear();
        }
        self.seen_pieces.clear();
        self.applied_keep = false;
        self.applied_cull = false;
        self.sweep_cursor = 0;
        self.sweep_done = false;
        self.sweep_added_styles = 0;
        self.sweep_added_masks = 0;
        self.sweep_queries = 0;
        self.sweep_ms = 0;
    }

    /// Patches one piece record's own variants (never walks the whole table).
    #[cfg(not(test))]
    fn patch_record(
        &mut self,
        tbl: &PiecesTable,
        mem: &mut RegionCache,
        rec: usize,
        want_keep: bool,
        want_cull: bool,
        recheck_existing: bool,
    ) -> (usize, usize) {
        let n = mem.get::<i32>(rec + VARIANT_COUNT).unwrap_or(0).clamp(0, 256) as usize;
        if n == 0 {
            return (0, 0);
        }
        let list: usize = mem.get(rec + VARIANTS).unwrap_or(0);
        if list == 0 || !mem.ok_read(list, n * VARIANT_SIZE) {
            return (0, 0);
        }

        let mut added_styles = 0usize;
        let mut added_masks = 0usize;
        let mut cached_kind: Option<u32> = None;

        for k in 0..n {
            let v = list + k * VARIANT_SIZE;
            // SAFETY: `[list, list + n * VARIANT_SIZE)` was verified readable above.
            let variant_hash: u32 = unsafe { rd(v) };
            let hide_count: u16 = unsafe { rd(v + HIDE_COUNT) };

            // Fast skip: ~95% of variants have neither 0x6E40_CCF6 nor any HIDES masks.
            let check_style = want_keep && variant_hash == DETAIL_HIDE_STYLE;
            if !check_style && hide_count == 0 {
                continue;
            }

            if check_style && !self.style_patches.contains(&v) {
                let model_id: u64 = unsafe { rd(v + VARIANT_MODEL) };
                if model_id == BLANK_MODEL && mem.ok_write(v, 4) {
                    // SAFETY: page verified writable and variant matches blank-mesh detail swap.
                    unsafe { core::ptr::write_unaligned(v as *mut u32, SUPPRESSED_DETAIL_STYLE) };
                    self.style_patches.insert(v);
                    added_styles += 1;
                }
            }

            if hide_count == 0 {
                continue;
            }
            let masks: usize = unsafe { rd(v + HIDES) };
            let count = usize::from(hide_count.min(64));
            if masks == 0 || !mem.ok_read(masks, count * HIDE_SIZE) {
                continue;
            }

            // Quick scan: skip resolving `kind_hash` unless a mask actually targets layer_2 / layer_5.
            let mut has_target_layer = false;
            for i in 0..count {
                let layer: u32 = unsafe { rd(masks + i * HIDE_SIZE) };
                if layer == LAYER_LOWER || (want_cull && layer == LAYER_NAILS) {
                    has_target_layer = true;
                    break;
                }
            }
            if !has_target_layer {
                continue;
            }

            let kind_hash = *cached_kind.get_or_insert_with(|| resolve_kind(tbl, mem, rec));
            if want_cull {
                if !is_lower_garment_kind(kind_hash) && kind_hash != KIND_SOCKS {
                    continue;
                }
            } else if !is_lower_garment_kind(kind_hash) {
                continue;
            }
            let model_id: u64 = unsafe { rd(v + VARIANT_MODEL) };

            for i in 0..count {
                let one = masks + i * HIDE_SIZE;
                let layer: u32 = unsafe { rd(one) };
                if layer != LAYER_LOWER && !(want_cull && layer == LAYER_NAILS && kind_hash == KIND_SOCKS) {
                    continue;
                }
                let mask_addr = one + 4;
                if let Some(existing) = self.mask_patches.get(&mask_addr).copied() {
                    if recheck_existing && mem.ok_write(mask_addr, 32) {
                        let cur: [u8; 32] = unsafe { rd(mask_addr) };
                        if cur != existing.new {
                            // Asset was streamed out and reloaded with fresh bytes; re-apply patch.
                            if let Some(new) = compute_patched_mask_lazy(
                                cur,
                                layer,
                                kind_hash,
                                model_id,
                                want_keep,
                                want_cull,
                                crate::mesh::name_of,
                            ) {
                                unsafe {
                                    core::ptr::copy_nonoverlapping(new.as_ptr(), mask_addr as *mut u8, 32);
                                }
                                self.mask_patches.insert(mask_addr, MaskPatch { old: cur, new });
                            }
                        }
                    }
                    continue;
                }

                let orig: [u8; 32] = unsafe { rd(mask_addr) };
                let Some(new) = compute_patched_mask_lazy(
                    orig,
                    layer,
                    kind_hash,
                    model_id,
                    want_keep,
                    want_cull,
                    crate::mesh::name_of,
                ) else {
                    continue;
                };
                if mem.ok_write(mask_addr, 32) {
                    // SAFETY: page verified writable.
                    unsafe { core::ptr::copy_nonoverlapping(new.as_ptr(), mask_addr as *mut u8, 32) };
                    self.mask_patches.insert(mask_addr, MaskPatch { old: orig, new });
                    added_masks += 1;
                }
            }
        }

        (added_styles, added_masks)
    }

    /// Patches the 6 core `0x6E40_CCF6` base records + every piece in `items` (and their `0..8`
    /// parent chains) via O(1) Swiss-table lookups. Takes < 0.1 ms and does NOT scan the catalog.
    #[cfg(not(test))]
    pub fn patch_items(&mut self, items: &[Item]) {
        if !self.any_active() {
            return;
        }
        let Some(tbl) = catalog::pieces_table() else { return };
        let mut mem = RegionCache::default();
        let want_keep = self.keep_lower_details;
        let want_cull = self.no_tights_cull;
        let mut added_styles = 0usize;
        let mut added_masks = 0usize;

        if want_keep && self.style_patches.len() < CORE_DETAIL_BASES.len() {
            for &h in &CORE_DETAIL_BASES {
                if let Some(rec) = lookup_piece(&tbl, &mut mem, h) {
                    let (s, m) = self.patch_record(&tbl, &mut mem, rec, want_keep, want_cull, false);
                    added_styles += s;
                    added_masks += m;
                    self.seen_pieces.insert((h, rec));
                }
            }
        }

        for item in items {
            let mut at = item.hash;
            for _ in 0..8 {
                if at == 0 {
                    break;
                }
                let Some(rec) = lookup_piece(&tbl, &mut mem, at) else { break };
                let (s, m) = self.patch_record(&tbl, &mut mem, rec, want_keep, want_cull, true);
                added_styles += s;
                added_masks += m;
                self.seen_pieces.insert((at, rec));
                at = mem.get::<u32>(rec + PARENT).unwrap_or(0);
            }
        }

        if added_styles > 0 || added_masks > 0 {
            viper::log!(
                "appearance: body details on-demand patch: +{added_styles} style(s) (total {}), +{added_masks} mask(s) (total {}) ({} queries)",
                self.style_patches.len(),
                self.mask_patches.len(),
                mem.queries,
            );
        }
    }

    #[cfg(test)]
    pub fn patch_items(&mut self, _items: &[Item]) {}

    /// Runs one time-sliced chunk (budget: `SWEEP_BUDGET_MS` = 4 ms) of the one-time / post-toggle
    /// sweep. Immediately returns with zero syscalls once the sweep has completed.
    #[cfg(not(test))]
    pub fn step_sweep(&mut self, now_ms: impl Fn() -> u64, priority_items: &[Item]) -> StepStats {
        let want_keep = self.keep_lower_details;
        let want_cull = self.no_tights_cull;

        if !want_keep && !want_cull {
            if !self.style_patches.is_empty()
                || !self.mask_patches.is_empty()
                || self.applied_keep
                || self.applied_cull
            {
                self.restore_all();
            }
            return StepStats { completed: true, ..StepStats::default() };
        }

        let mode_changed = want_keep != self.applied_keep || want_cull != self.applied_cull;
        if !mode_changed && self.sweep_done {
            return StepStats { completed: true, ..StepStats::default() };
        }

        let Some(tbl) = catalog::pieces_table() else {
            return StepStats::default();
        };

        if mode_changed {
            self.restore_all();
            self.applied_keep = want_keep;
            self.applied_cull = want_cull;
            self.sweep_cursor = 0;
            self.sweep_done = false;
            self.sweep_added_styles = 0;
            self.sweep_added_masks = 0;
            self.sweep_queries = 0;
            self.sweep_ms = 0;
        }

        let start = now_ms();
        let mut mem = RegionCache::default();
        let mut added_styles = 0usize;
        let mut added_masks = 0usize;

        // On the very first chunk, immediately patch the 6 core detail bases + currently worn items
        // so the player sees the effect on frame 0 even if a large catalog spans multiple chunks.
        if self.sweep_cursor == 0 {
            if want_keep {
                for &h in &CORE_DETAIL_BASES {
                    if let Some(rec) = lookup_piece(&tbl, &mut mem, h) {
                        if self.seen_pieces.insert((h, rec)) {
                            let (s, m) = self.patch_record(&tbl, &mut mem, rec, want_keep, want_cull, false);
                            added_styles += s;
                            added_masks += m;
                        }
                    }
                }
            }
            for item in priority_items {
                let mut at = item.hash;
                for _ in 0..8 {
                    if at == 0 {
                        break;
                    }
                    let Some(rec) = lookup_piece(&tbl, &mut mem, at) else { break };
                    if self.seen_pieces.insert((at, rec)) {
                        let (s, m) = self.patch_record(&tbl, &mut mem, rec, want_keep, want_cull, false);
                        added_styles += s;
                        added_masks += m;
                    }
                    at = mem.get::<u32>(rec + PARENT).unwrap_or(0);
                }
            }
        }

        let max_index = tbl.group_count * 16;
        let mut g = self.sweep_cursor;
        let mut groups_this_step = 0usize;
        while g < tbl.group_count {
            if groups_this_step > 0
                && groups_this_step % SWEEP_CHECK_STRIDE == 0
                && now_ms().saturating_sub(start) >= SWEEP_BUDGET_MS
            {
                break;
            }
            let base = tbl.groups + g * 0xD0;
            let Some(ctrl) = mem.get::<[u8; 16]>(base) else { break };
            for (i, &c) in ctrl.iter().enumerate() {
                if c >= 0x80 {
                    continue;
                }
                let Some([hash, index]) = mem.get::<[u32; 2]>(base + 0x10 + 12 * i) else { continue };
                if (index as usize) >= max_index {
                    continue;
                }
                let rec = tbl.records + index as usize * PIECE_SIZE;
                if !self.seen_pieces.insert((hash, rec)) {
                    continue;
                }
                if mem.get::<u32>(rec) != Some(hash) {
                    continue;
                }
                let (s, m) = self.patch_record(&tbl, &mut mem, rec, want_keep, want_cull, false);
                added_styles += s;
                added_masks += m;
            }
            g += 1;
            groups_this_step += 1;
        }

        let elapsed = now_ms().saturating_sub(start);
        self.sweep_cursor = g;
        self.sweep_added_styles += added_styles;
        self.sweep_added_masks += added_masks;
        self.sweep_queries += mem.queries;
        self.sweep_ms += elapsed;

        if self.sweep_cursor >= tbl.group_count {
            self.sweep_done = true;
            viper::log!(
                "appearance: body details sync (keep_lower={want_keep}, no_tights_cull={want_cull}): +{} style(s) (total {}), +{} mask(s) (total {}) in {} ms ({} queries, {} pieces)",
                self.sweep_added_styles,
                self.style_patches.len(),
                self.sweep_added_masks,
                self.mask_patches.len(),
                self.sweep_ms,
                self.sweep_queries,
                self.seen_pieces.len(),
            );
        }

        StepStats {
            added_styles,
            added_masks,
            queries: mem.queries,
            elapsed_ms: elapsed,
            completed: self.sweep_done,
        }
    }

    #[cfg(test)]
    pub fn step_sweep(&mut self, _now_ms: impl Fn() -> u64, _priority_items: &[Item]) -> StepStats {
        if !self.any_active() {
            self.restore_all();
        } else {
            self.applied_keep = self.keep_lower_details;
            self.applied_cull = self.no_tights_cull;
            self.sweep_done = true;
        }
        StepStats { completed: true, ..StepStats::default() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mask_with_bits(bits_1based: &[usize]) -> [u8; 32] {
        let mut m = [0u8; 32];
        for &b in bits_1based {
            let idx = b - 1;
            m[idx / 8] |= 1u8 << (idx % 8);
        }
        m
    }

    #[test]
    fn keep_lower_details_clears_only_female_pelvis_bit_251() {
        let orig = mask_with_bits(&[1, 2, 15, 60, 210, 251]);
        let patched = compute_patched_mask(orig, LAYER_LOWER, KIND_BASEBOTTOMS, None, true, false)
            .expect("bit 251 should be cleared");
        assert_eq!(patched, mask_with_bits(&[1, 2, 15, 60, 210]));
        let male = mask_with_bits(&[1, 2, 15, 60, 210]);
        assert_eq!(compute_patched_mask(male, LAYER_LOWER, KIND_BASEBOTTOMS, None, true, false), None);
        assert_eq!(compute_patched_mask(orig, 0xB4D9_D470, KIND_BASEBOTTOMS, None, true, false), None);
    }

    #[test]
    fn no_tights_cull_clears_lower_and_sock_toenails_but_not_regular_pants() {
        let lower = mask_with_bits(&[1, 50, 210, 251]);
        let nails = mask_with_bits(&[21, 22, 25, 30]);

        for kind in [KIND_BASEBOTTOMS, KIND_SOCKS, KIND_UNDIES, KIND_LINGERIE] {
            assert_eq!(
                compute_patched_mask(lower, LAYER_LOWER, kind, None, false, true),
                Some([0u8; 32])
            );
        }
        assert_eq!(
            compute_patched_mask(nails, LAYER_NAILS, KIND_SOCKS, None, false, true),
            Some([0u8; 32])
        );
        assert_eq!(
            compute_patched_mask(nails, LAYER_NAILS, KIND_BASEBOTTOMS, None, false, true),
            None
        );
        assert_eq!(
            compute_patched_mask(
                lower,
                LAYER_LOWER,
                KIND_PANTS,
                Some("pantsleggings_fr1_008_compression_hw_long_full"),
                false,
                true,
            ),
            Some([0u8; 32])
        );
        assert_eq!(
            compute_patched_mask(
                lower,
                LAYER_LOWER,
                KIND_PANTS,
                Some("pantsjeans_fr1_001_slim_mw_long_full"),
                false,
                true,
            ),
            None
        );
        assert_eq!(
            compute_patched_mask(
                lower,
                LAYER_LOWER,
                KIND_PANTS,
                Some("pantsjeans_fr1_001_slim_mw_long_full"),
                true,
                true,
            ),
            Some(mask_with_bits(&[1, 50, 210]))
        );
    }

    #[test]
    fn lazy_mask_never_calls_name_lookup_for_non_pants_or_known_leggings() {
        let lower = mask_with_bits(&[1, 50, 210, 251]);
        let mut calls = 0usize;
        // Basebottoms: never invokes model-name lookup.
        let r = compute_patched_mask_lazy(lower, LAYER_LOWER, KIND_BASEBOTTOMS, 0x1234, true, true, |_| {
            calls += 1;
            None
        });
        assert_eq!(r, Some([0u8; 32]));
        assert_eq!(calls, 0);

        // Known pantsleggings GUID: O(1) match, zero linear model-name lookup.
        let r2 = compute_patched_mask_lazy(
            lower,
            LAYER_LOWER,
            KIND_PANTS,
            KNOWN_LEGGINGS_MODELS[0],
            true,
            true,
            |_| {
                calls += 1;
                None
            },
        );
        assert_eq!(r2, Some([0u8; 32]));
        assert_eq!(calls, 0);

        // Unknown pants GUID with no_tights_cull=false: zero lookup.
        let r3 = compute_patched_mask_lazy(lower, LAYER_LOWER, KIND_PANTS, 0xDEAD_BEEF, true, false, |_| {
            calls += 1;
            None
        });
        assert_eq!(r3, Some(mask_with_bits(&[1, 50, 210])));
        assert_eq!(calls, 0);

        // Unknown pants GUID with no_tights_cull=true: falls back to name lookup once.
        let r4 = compute_patched_mask_lazy(lower, LAYER_LOWER, KIND_PANTS, 0xDEAD_BEEF, false, true, |_| {
            calls += 1;
            Some("custom_pantsleggings_fr1")
        });
        assert_eq!(r4, Some([0u8; 32]));
        assert_eq!(calls, 1);
    }

    #[test]
    fn region_cache_coalesces_thousands_of_reads_into_one_query_per_arena() {
        let arenas = [
            CachedRegion { base: 0x1_0000_0000, end: 0x1_0400_0000, readable: true, writable: true },
            CachedRegion { base: 0x2_0000_0000, end: 0x2_0200_0000, readable: true, writable: false },
        ];
        let query = |addr: usize| arenas.iter().copied().find(|r| r.base <= addr && addr < r.end);
        let mut cache = RegionCache::default();

        // Simulate 10,000 alternating reads across both arenas (like Swiss groups + records).
        for i in 0..5_000usize {
            assert!(cache.check_with(0x1_0000_0000 + i * 0xD0, 0xD0, true, query));
            assert!(cache.check_with(0x2_0000_0000 + i * 0x58, 0x58, false, query));
        }
        // Only 2 OS queries total instead of 10,000!
        assert_eq!(cache.queries, 2);
        assert_eq!(cache.len(), 2);

        // Read-only arena rejects write checks without re-querying OS.
        assert!(!cache.check_with(0x2_0000_1000, 32, true, query));
        assert_eq!(cache.queries, 2);

        // Unmapped address returns false.
        assert!(!cache.check_with(0x3_0000_0000, 16, false, query));
        assert_eq!(cache.queries, 3);
    }

    #[test]
    fn needs_sweep_is_false_after_completion_eliminating_periodic_rescans() {
        let mut st = State::new(Some(false), Some(false));
        assert!(!st.needs_sweep());

        st.keep_lower_details = true;
        assert!(st.needs_sweep());

        let stats = st.step_sweep(|| 0, &[]);
        assert!(stats.completed);
        assert!(!st.needs_sweep(), "completed sweep must not re-run on periodic ticks");

        // Changing mode re-arms sweep once.
        st.no_tights_cull = true;
        assert!(st.needs_sweep());
        st.step_sweep(|| 0, &[]);
        assert!(!st.needs_sweep());

        // Turning both off triggers restore once, then becomes idle.
        st.keep_lower_details = false;
        st.no_tights_cull = false;
        assert!(st.needs_sweep());
        st.step_sweep(|| 0, &[]);
        assert!(!st.needs_sweep());
    }

    #[test]
    fn options_round_trip_and_toml_override_resolution() {
        assert_eq!(resolve_options(None, None, None), (false, false, false));
        assert_eq!(resolve_options(Some(true), Some(false), None), (true, false, false));

        let saved = format_options(true, true, None, None);
        assert_eq!(resolve_options(None, None, Some(&saved)), (true, true, false));
        assert_eq!(resolve_options(Some(false), None, Some(&saved)), (false, true, true));

        let saved2 = format_options(true, false, Some(false), None);
        assert_eq!(resolve_options(Some(false), None, Some(&saved2)), (true, false, false));
        assert_eq!(resolve_options(Some(true), None, Some("garbage\n=bad\n")), (true, false, false));
    }

    #[test]
    fn sentinel_hash_differs_from_trigger_and_both_are_nonzero() {
        assert_ne!(DETAIL_HIDE_STYLE, SUPPRESSED_DETAIL_STYLE);
        assert_ne!(DETAIL_HIDE_STYLE, 0);
        assert_ne!(SUPPRESSED_DETAIL_STYLE, 0);
    }
}
