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
//! All in-memory patches verify `SITES` and page writability first, record original bytes, and
//! restore them cleanly when disabled or on mod unload.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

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
/// base records (`DC180DCE`, `6D069BF3`, `04B7A85F`, `0C3EF4A5`, `99FFE38D`, `FB4EB459`).
pub const BLANK_MODEL: u64 = 0x1A49_A1C5_BB7D_A0A2;

/// `layer_2`: `bodylowers`, `bodygenitals`, `bodygenitals2`, `genitalhair`, `leghair`.
pub const LAYER_LOWER: u32 = 0xE062_2B84;
/// `layer_5`: `toenails`, `fingernails`, `bras`.
pub const LAYER_NAILS: u32 = 0xEDF7_46AE;

/// 0-based bit index for 1-based region 251 on `layer_2` (`0xE062_2B84`), set only on female
/// (`FR1`) lower garments (`basebottoms`, `pantsleggings`, `undies`, `lingerie`).
pub const FEMALE_PELVIS_BIT: usize = 250;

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

/// Pure transformation for one 32-byte `HIDES` mask on `(layer, kind_hash, model_name)`.
/// Returns `Some(patched)` only when at least one bit changes; `None` if untouched.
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

struct StylePatch {
    at: usize,
}

struct MaskPatch {
    at: usize,
    old: [u8; 32],
    new: [u8; 32],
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
    last_catalog_count: usize,
    style_patches: Vec<StylePatch>,
    mask_patches: Vec<MaskPatch>,
}

#[cfg(not(test))]
fn rw_ok(at: usize, len: usize) -> bool {
    if !(0x1_0000..0x7FFF_FFFE_0000).contains(&at) {
        return false;
    }
    let Some(end) = at.checked_add(len) else {
        return false;
    };
    let mut p = at;
    while p < end {
        match sys::query(p) {
            Some(r) if r.readable() && r.writable() && r.base + r.size > p => p = r.base + r.size,
            _ => return false,
        }
    }
    true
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

    pub fn active_patch_counts(&self) -> (usize, usize) {
        (self.style_patches.len(), self.mask_patches.len())
    }

    /// Restores every active in-memory patch whose memory is still committed, writable, and still
    /// holds our patched bytes. Safe to call repeatedly or during `on_unload`.
    pub fn restore_all(&mut self) {
        #[cfg(not(test))]
        {
            let mut restored_styles = 0usize;
            for p in self.style_patches.drain(..) {
                if rw_ok(p.at, 4) && unsafe { rd::<u32>(p.at) } == SUPPRESSED_DETAIL_STYLE {
                    // SAFETY: page verified readable+writable and still holds our sentinel hash.
                    unsafe { core::ptr::write_unaligned(p.at as *mut u32, DETAIL_HIDE_STYLE) };
                    restored_styles += 1;
                }
            }
            let mut restored_masks = 0usize;
            for p in self.mask_patches.drain(..) {
                if rw_ok(p.at, 32) && unsafe { rd::<[u8; 32]>(p.at) } == p.new {
                    // SAFETY: page verified readable+writable and still holds our patched mask.
                    unsafe { core::ptr::copy_nonoverlapping(p.old.as_ptr(), p.at as *mut u8, 32) };
                    restored_masks += 1;
                }
            }
            if restored_styles > 0 || restored_masks > 0 {
                viper::log!(
                    "appearance: restored {restored_styles} detail-hide style(s) and {restored_masks} body-cull mask(s)"
                );
            }
        }
        #[cfg(test)]
        {
            self.style_patches.clear();
            self.mask_patches.clear();
        }
        self.applied_keep = false;
        self.applied_cull = false;
        self.last_catalog_count = 0;
    }

    /// Synchronizes in-memory catalog patches with the current flags and currently loaded pieces.
    /// Fast O(1) no-op when flags and catalog count are unchanged.
    #[cfg(not(test))]
    pub fn sync(&mut self) {
        let want_keep = self.keep_lower_details;
        let want_cull = self.no_tights_cull;
        let cur_count = crate::catalog::count().unwrap_or(0);

        if !want_keep && !want_cull {
            if !self.style_patches.is_empty() || !self.mask_patches.is_empty() || self.applied_keep || self.applied_cull {
                self.restore_all();
            }
            return;
        }

        if cur_count == 0 {
            return;
        }

        let mode_changed = want_keep != self.applied_keep || want_cull != self.applied_cull;
        if !mode_changed && cur_count == self.last_catalog_count {
            return;
        }
        if mode_changed {
            self.restore_all();
        }

        let mut added_styles = 0usize;
        let mut added_masks = 0usize;
        crate::catalog::scan_variants(|v| {
            // 1. Neutralize 0x6E40_CCF6 blank-mesh detail swap on body-detail base records.
            if want_keep && v.variant_hash == DETAIL_HIDE_STYLE && v.model_id == BLANK_MODEL {
                if !self.style_patches.iter().any(|p| p.at == v.variant_addr) && rw_ok(v.variant_addr, 4) {
                    // SAFETY: address verified readable+writable and matches expected variant hash.
                    unsafe { core::ptr::write_unaligned(v.variant_addr as *mut u32, SUPPRESSED_DETAIL_STYLE) };
                    self.style_patches.push(StylePatch { at: v.variant_addr });
                    added_styles += 1;
                }
            }

            // 2. Patch layer_2 (and layer_5 toenails on socks) HIDES bitmasks as requested.
            let model_name = (v.model_id != 0).then(|| crate::mesh::name_of(v.model_id)).flatten();
            for &(layer, mask_addr) in &v.hides {
                if self.mask_patches.iter().any(|p| p.at == mask_addr) || !rw_ok(mask_addr, 32) {
                    continue;
                }
                // SAFETY: `rw_ok` verified 32 readable+writable bytes at `mask_addr`.
                let orig = unsafe { rd::<[u8; 32]>(mask_addr) };
                if let Some(new) = compute_patched_mask(orig, layer, v.kind_hash, model_name, want_keep, want_cull) {
                    // SAFETY: page verified readable+writable.
                    unsafe { core::ptr::copy_nonoverlapping(new.as_ptr(), mask_addr as *mut u8, 32) };
                    self.mask_patches.push(MaskPatch { at: mask_addr, old: orig, new });
                    added_masks += 1;
                }
            }
        });

        self.applied_keep = want_keep;
        self.applied_cull = want_cull;
        self.last_catalog_count = cur_count;

        if added_styles > 0 || added_masks > 0 || mode_changed {
            viper::log!(
                "appearance: body details sync (keep_lower={want_keep}, no_tights_cull={want_cull}): +{} style(s) (total {}), +{} mask(s) (total {})",
                added_styles,
                self.style_patches.len(),
                added_masks,
                self.mask_patches.len(),
            );
        }
    }

    #[cfg(test)]
    pub fn sync(&mut self) {
        if !self.keep_lower_details && !self.no_tights_cull {
            self.restore_all();
        } else {
            self.applied_keep = self.keep_lower_details;
            self.applied_cull = self.no_tights_cull;
        }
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
        // Real Lucia sports leggings / tights mask has bits 1..210 + 251.
        let orig = mask_with_bits(&[1, 2, 15, 60, 210, 251]);
        let patched = compute_patched_mask(orig, LAYER_LOWER, KIND_BASEBOTTOMS, None, true, false)
            .expect("bit 251 should be cleared");
        assert_eq!(patched, mask_with_bits(&[1, 2, 15, 60, 210]));
        // Male tights (no bit 251) stay untouched when only keep_lower_details is enabled.
        let male = mask_with_bits(&[1, 2, 15, 60, 210]);
        assert_eq!(compute_patched_mask(male, LAYER_LOWER, KIND_BASEBOTTOMS, None, true, false), None);
        // Upper body layer is untouched.
        assert_eq!(compute_patched_mask(orig, 0xB4D9_D470, KIND_BASEBOTTOMS, None, true, false), None);
    }

    #[test]
    fn no_tights_cull_clears_lower_and_sock_toenails_but_not_regular_pants() {
        let lower = mask_with_bits(&[1, 50, 210, 251]);
        let nails = mask_with_bits(&[21, 22, 25, 30]);

        // Tights / basebottoms, undies, lingerie, socks: layer_2 fully cleared.
        for kind in [KIND_BASEBOTTOMS, KIND_SOCKS, KIND_UNDIES, KIND_LINGERIE] {
            assert_eq!(
                compute_patched_mask(lower, LAYER_LOWER, kind, None, false, true),
                Some([0u8; 32])
            );
        }
        // Socks also clear layer_5 (toenails), whereas basebottoms do not touch layer_5.
        assert_eq!(
            compute_patched_mask(nails, LAYER_NAILS, KIND_SOCKS, None, false, true),
            Some([0u8; 32])
        );
        assert_eq!(
            compute_patched_mask(nails, LAYER_NAILS, KIND_BASEBOTTOMS, None, false, true),
            None
        );
        // Leggings under `pants` kind are detected via model name; regular jeans are NOT cleared.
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
        // With both keep_lower_details and no_tights_cull ON, regular jeans still clear bit 251 only.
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
    fn options_round_trip_and_toml_override_resolution() {
        assert_eq!(resolve_options(None, None, None), (false, false, false));
        assert_eq!(resolve_options(Some(true), Some(false), None), (true, false, false));

        let saved = format_options(true, true, None, None);
        assert_eq!(resolve_options(None, None, Some(&saved)), (true, true, false));

        // Changing TOML `keep_lower_details` to false takes effect & flags rewrite, while
        // unchanged `no_tights_cull` keeps the in-game toggle value.
        assert_eq!(resolve_options(Some(false), None, Some(&saved)), (false, true, true));

        // Persisting the updated choice keeps it across subsequent boots with the same TOML.
        let saved2 = format_options(true, false, Some(false), None);
        assert_eq!(resolve_options(Some(false), None, Some(&saved2)), (true, false, false));

        // Corrupt/empty file falls back cleanly to TOML defaults.
        assert_eq!(resolve_options(Some(true), None, Some("garbage\n=bad\n")), (true, false, false));
    }

    #[test]
    fn sentinel_hash_differs_from_trigger_and_both_are_nonzero() {
        assert_ne!(DETAIL_HIDE_STYLE, SUPPRESSED_DETAIL_STYLE);
        assert_ne!(DETAIL_HIDE_STYLE, 0);
        assert_ne!(SUPPRESSED_DETAIL_STYLE, 0);
    }
}
