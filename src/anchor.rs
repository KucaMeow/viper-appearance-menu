//! Anti-outfit-reset anchor accessory protection (including `bbc-mods` / `vi_body` `Naked` wardrobe
//! coexistence).
//!
//! GTA VI forces a default outfit reset (blue jeans + black tank top) whenever a protagonist ped is
//! left with **0 wearable clothing or piercing items** (body, skin, hair, genitals, and tattoos do
//! not count as wearable clothes).
//!
//! Keeping **1 tiny unobtrusive accessory** prevents the reset completely while keeping the ped
//! visually bare:
//! - When `bbc-mods` (`undress-wardrobe` / `vi_body`) is detected or CBBE compat is yielding:
//!   prioritizes **`bbc-mods`-safe tiny anchors** that are **NOT** in `vi_body`'s 42-slot
//!   `FULL_NAKED_STRIP` list (`piercinginvearlobes` `0xCC22_98F7`, upper ear studs
//!   `0x3F69_BB8E`/`0x93D0_787E`, `bodypiercings` `0x8009_30D2`, `anklets` `0xC612_EE21`,
//!   `braceletleft` `0x192E_2C0B`, face piercings) — avoiding `rings` (`0x7939_AA29`) and generic
//!   `piercings` (`0x1B2A_E76C`) which `wardrobe_naked` strips! Zero fighting between mods.
//! - When standalone (no `bbc-mods` detected): matches `Outfit Tools v0.5.16` priority
//!   (`rings` -> `anklets` -> `bracelets` -> `watches` -> `necklaces` -> `piercings`).

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use viper::appearance::Item;

/// Verified piercing kind hashes in GTA VI 1.0.2.1 (`src/kinds.rs`).
pub const fn is_piercing_kind(kind: u32) -> bool {
    matches!(
        kind,
        0x1B2A_E76C // piercings (note: stripped by bbc-mods FULL_NAKED_STRIP!)
        | 0x8009_30D2 // bodypiercings
        | 0xCC22_98F7 // piercinginvearlobes (earrings)
        | 0x3F69_BB8E // piercinginvupearlt
        | 0x93D0_787E // piercinginvupearrt
        | 0x0F32_7CC6 // piercinginvlip
        | 0xDF1E_409B // piercinginvnose
        | 0x5C24_26FA // piercinginvbrowrt
        | 0xC003_799B // piercinginvbrowlt
    )
}

/// Returns `true` if `kind` is a tiny unobtrusive accessory/piercing that `bbc-mods`
/// (`vi_body`'s `FULL_NAKED_STRIP` 42-slot list) **never strips**, so keeping it prevents GTA VI's
/// 0-clothing default-outfit reset without ever fighting `bbc-mods`'s `Naked` wardrobe option.
#[allow(dead_code)]
pub const fn is_bbc_safe_anchor_kind(kind: u32) -> bool {
    matches!(
        kind,
        0xCC22_98F7 // piercinginvearlobes (tiny earlobe stud)
        | 0x3F69_BB8E // piercinginvupearlt
        | 0x93D0_787E // piercinginvupearrt
        | 0x8009_30D2 // bodypiercings
        | 0xC612_EE21 // anklets
        | 0x192E_2C0B // braceletleft
        | 0xDF1E_409B // piercinginvnose
        | 0x0F32_7CC6 // piercinginvlip
        | 0x5C24_26FA // piercinginvbrowrt
        | 0xC003_799B // piercinginvbrowlt
        | 0x30A1_9102 // bodychains
    )
}

/// Priority for picking 1 tiny unobtrusive anchor accessory (lower is preferred).
///
/// - `0..=5`: non-floating wrist/ankle/finger accessories eligible for catalog fallback and memory.
/// - `6`: other small accessories, used ONLY when the ped already wears them.
/// - `None`: never an anchor. Earrings and every other ear/face/body piercing are `None`: a
///   piercing counts as part of the body (`is_body(Slot::Piercing)`), so every later change of
///   clothes keeps it, and a piercing picked as an anchor stays on the character in every outfit,
///   the game's own wardrobe outfits included. The mod must never put on, or put back, a piercing the player didn't choose
///   (beta.2..beta.53 picked upper-ear "helix" pieces as anchors in bbc-mods mode). Also `None`:
///   bulky gear, necklaces/bodychains that clip through the chest, and slots stripped by
///   `bbc-mods`'s `FULL_NAKED_STRIP` when `bbc_safe_only == true`.
pub const fn anchor_priority(kind: u32, bbc_safe_only: bool) -> Option<u8> {
    if bbc_safe_only {
        return match kind {
            0xC612_EE21 => Some(0), // anklets (non-floating, bbc-safe)
            0x192E_2C0B => Some(1), // braceletleft (non-floating, bbc-safe)
            // Piercings/earrings: never an anchor (see above).
            _ => None,
        };
    }
    if is_piercing_kind(kind) {
        return None; // never an anchor, not even one already worn (see above)
    }
    match kind {
        0x7939_AA29 => Some(0),               // rings
        0xC612_EE21 => Some(1),               // anklets
        0xE42F_A6F7 | 0x192E_2C0B => Some(2), // bracelets / braceletleft
        0x7FE8_4E9E => Some(3),               // watches
        // NOTE: Never pick `necklaces` (`0x284F_1925`) or `bodychains` (`0x30A1_9102`) as
        // automatic anchors — cross-rigged necklaces clip straight through the chest!
        0xEABE_0032 // gloves
        | 0x2BBA_24D3 // beltbuckles
        | 0xF833_735A // pins
        | 0xF964_BFB7 // tags
        | 0x3F7F_3587 // badges
        | 0x5374_A87E // patches
        | 0xD49A_5421 // shades
        | 0xAA76_2282 // specs
        => Some(6),
        _ => None,
    }
}

/// Returns `true` if `items` already contains at least 1 wearable clothing piece or piercing/earring
/// that satisfies GTA VI's outfit validator (preventing the 0-clothing jeans+tank fallback).
///
/// `is_identity(hash)` must return `true` for body/skin/hair/face/makeup/tattoos/morphs and `false`
/// for wearable clothing/accessories. Piercings are classified as identity in `Clothing Only` mode,
/// so we explicitly count `is_piercing_kind` here because GTA VI treats piercings as valid anti-reset items!
pub fn has_anti_reset_item<K, I>(items: &[Item], kind_of: K, is_identity: I) -> bool
where
    K: Fn(u32) -> Option<u32>,
    I: Fn(u32) -> bool,
{
    items.iter().any(|i| {
        if i.hash == 0 {
            return false;
        }
        if !is_identity(i.hash) {
            return true;
        }
        kind_of(i.hash).is_some_and(is_piercing_kind)
    })
}

/// Picks the smallest unobtrusive anchor accessory in `items` (with `priority <= max_prio`) that
/// is not in `refused`.
pub fn best_anchor_in<K>(
    items: &[Item],
    kind_of: K,
    bbc_safe_only: bool,
    max_prio: u8,
    refused: &[Item],
) -> Option<Item>
where
    K: Fn(u32) -> Option<u32>,
{
    items
        .iter()
        .copied()
        .filter(|i| i.hash != 0 && !refused.contains(i))
        .filter_map(|i| {
            let k = kind_of(i.hash)?;
            let p = anchor_priority(k, bbc_safe_only)?;
            (p <= max_prio).then_some((p, i))
        })
        .min_by_key(|&(p, i)| (p, i.hash, i.variant))
        .map(|(_, i)| i)
}

/// Per-character memory of the smallest tiny anchor accessories seen during this session, separated
/// into standalone (`any`) and `bbc-mods`-safe (`bbc_safe`) pools so switching modes always picks an
/// appropriate anchor.
#[derive(Clone, Debug, Default)]
pub struct AnchorMemory {
    last_any: BTreeMap<u64, Item>,
    last_bbc_safe: BTreeMap<u64, Item>,
}

impl AnchorMemory {
    /// Observes the live ped's worn items and remembers its smallest tiny anchor accessory.
    pub fn observe<K>(&mut self, model: u64, items: &[Item], kind_of: K)
    where
        K: Fn(u32) -> Option<u32>,
    {
        if model == 0 {
            return;
        }
        if let Some(best) = best_anchor_in(items, &kind_of, false, 5, &[]) {
            self.last_any.insert(model, best);
        }
        if let Some(best_bbc) = best_anchor_in(items, &kind_of, true, 5, &[]) {
            self.last_bbc_safe.insert(model, best_bbc);
        }
    }

    pub fn remembered(&self, model: u64, bbc_safe_only: bool, refused: &[Item]) -> Option<Item> {
        let map = if bbc_safe_only {
            &self.last_bbc_safe
        } else {
            &self.last_any
        };
        map.get(&model).copied().filter(|i| !refused.contains(i))
    }
}

/// GTA VI's standard base variant hash (`USUAL_VARIANT` in `catalog.rs`).
pub const USUAL_VARIANT: u32 = 0x44E2_1C90;

/// Legacy `_mr1_` NPC ear/body piercing hashes that `beta.43..beta.52` previously used as
/// resident anchors:
/// - `0x59BC_045A`: `bodypiercingsmulti_mr1_000_combo_ws00_full` (multi-body/ear piercing combo
///   that clips/floats visibly near Jason's neck — ALWAYS strip!)
/// - `0x1C69_E1D1` / `0xD8BA_063D`: `piercinginvearlobesstud_mr1_000_regular_base_full` (standard
///   male earlobe stud — ONLY strip if worn as a bare 0-clothing anchor or in `saved_body`, NEVER
///   when the player intentionally equips Jason's standard wardrobe earrings on a clothed outfit!).
pub const LEGACY_FLOATING_ANCHORS: [u32; 3] = [0x1C69_E1D1, 0xD8BA_063D, 0x59BC_045A];
pub const LEGACY_ALWAYS_STRIP_ANCHORS: [u32; 1] = [0x59BC_045A];

#[inline]
pub const fn is_legacy_floating_anchor(hash: u32) -> bool {
    matches!(hash, 0x1C69_E1D1 | 0xD8BA_063D | 0x59BC_045A)
}

#[inline]
pub const fn is_legacy_always_strip_anchor(hash: u32) -> bool {
    matches!(hash, 0x59BC_045A)
}

/// Strips any stale `beta.43..beta.52` legacy floating piercing anchor hashes unconditionally
/// (used for cleaning `saved_body` profiles and bare 0-clothing peds).
/// Returns `Some(cleaned)` iff at least one stale hash was removed.
pub fn strip_legacy_floating_anchors(items: &[Item]) -> Option<Vec<Item>> {
    if !items.iter().any(|i| is_legacy_floating_anchor(i.hash)) {
        return None;
    }
    Some(
        items
            .iter()
            .copied()
            .filter(|i| !is_legacy_floating_anchor(i.hash))
            .collect(),
    )
}

/// Context-aware live ped cleanup for legacy `beta.43..beta.52` floating anchors:
/// - Always strips `0x59BC_045A` (`bodypiercingsmulti_mr1_000_combo_ws00_full`, which floats/clips
///   in the air near Jason's neck).
/// - Strips `0x1C69_E1D1` / `0xD8BA_063D` (`piercinginvearlobesstud_mr1_000_regular_base_full`)
///   ONLY when `!has_non_piercing_clothes` (i.e. it was attached as a bare anti-reset anchor, NOT
///   intentionally equipped by the player in the Safehouse Wardrobe!).
pub fn strip_legacy_floating_anchors_live(
    items: &[Item],
    has_non_piercing_clothes: bool,
) -> Option<Vec<Item>> {
    let should_strip = |h: u32| {
        if has_non_piercing_clothes {
            is_legacy_always_strip_anchor(h)
        } else {
            is_legacy_floating_anchor(h)
        }
    };
    if !items.iter().any(|i| should_strip(i.hash)) {
        return None;
    }
    Some(
        items
            .iter()
            .copied()
            .filter(|i| !should_strip(i.hash))
            .collect(),
    )
}

/// Verified always-resident base-game tiny NON-FLOATING anchor accessories from GTA VI 1.0.2.1
/// (`pieces.json`) strictly separated by skeleton gender (`_mr1_` on Jason, `_fr1_` on Lucia)
/// — NEVER earrings, face piercings, body piercings, or necklaces!
///
/// Each entry is `(piece_hash, variant_hash, bbc_safe)`:
/// - Male (`_mr1_`):
///   - `0xBD78_0BCC`: `braceletbangle_mr1_002_large_ws00_full` (`0x192E_2C0B` `braceletleft`, bbc-safe)
///   - `0x3C0C_BB33`: `ringssignet_mr1_002_regular_ws00_full` (`0x7939_AA29` `rings`, standalone)
///   - `0x82F4_0164`: `ringsassort_mr1_009_regular_ws00_full` (`0x7939_AA29` `rings`, standalone)
/// - Female (`_fr1_`):
///   - `0x71FA_0D78`: `ankletsprison_fr1_000_large_ws00_full` (`0xC612_EE21` `anklets`, bbc-safe)
///   - `0x2416_B112`: `ringsassort_fr1_004_regular_ws00_full` (`0x7939_AA29` `rings`, standalone)
const RESIDENT_ANCHORS_MALE: [(u32, u32, bool); 3] = [
    (0xBD78_0BCC, USUAL_VARIANT, true),
    (0x3C0C_BB33, USUAL_VARIANT, false),
    (0x82F4_0164, USUAL_VARIANT, false),
];

const RESIDENT_ANCHORS_FEMALE: [(u32, u32, bool); 2] = [
    (0x71FA_0D78, USUAL_VARIANT, true),
    (0x2416_B112, USUAL_VARIANT, false),
];

/// Returns an always-resident base-game tiny anchor accessory for `is_male`, skipping any item in
/// `refused` and respecting `bbc_safe_only`.
pub fn resident_fallback_anchor(is_male: bool, bbc_safe_only: bool, refused: &[Item]) -> Option<Item> {
    let pool = if is_male {
        &RESIDENT_ANCHORS_MALE[..]
    } else {
        &RESIDENT_ANCHORS_FEMALE[..]
    };
    pool.iter().find_map(|&(hash, variant, bbc_safe)| {
        if bbc_safe_only && !bbc_safe {
            return None;
        }
        let item = Item { hash, variant };
        (!refused.contains(&item)).then_some(item)
    })
}

/// Ensures `target` holds at least 1 wearable anti-reset item when `enabled` is `true` and `target`
/// would otherwise have 0 wearable clothing/piercing items.
///
/// Returns `Some(anchor)` if an anchor accessory was appended to `target`, or `None` if `target`
/// already has a wearable item (complete no-op) or no valid anchor candidate was found.
pub fn ensure_anchor<K, I, C>(
    enabled: bool,
    bbc_safe_only: bool,
    model: u64,
    memory: &AnchorMemory,
    cur_items: &[Item],
    before_items: &[Item],
    target: &mut Vec<Item>,
    kind_of: K,
    is_identity: I,
    catalog_fallback: C,
    refused: &[Item],
) -> Option<Item>
where
    K: Fn(u32) -> Option<u32>,
    I: Fn(u32) -> bool,
    C: FnOnce(bool) -> Option<Item>,
{
    if !enabled || target.is_empty() || has_anti_reset_item(target, &kind_of, &is_identity) {
        return None;
    }

    let anchor = best_anchor_in(cur_items, &kind_of, bbc_safe_only, 5, refused)
        .or_else(|| memory.remembered(model, bbc_safe_only, refused))
        .or_else(|| best_anchor_in(before_items, &kind_of, bbc_safe_only, 5, refused))
        .or_else(|| catalog_fallback(bbc_safe_only))
        .or_else(|| best_anchor_in(cur_items, &kind_of, bbc_safe_only, 6, refused));

    let item = anchor?;
    if !target.iter().any(|e| e.hash == item.hash && e.variant == item.variant) {
        target.push(item);
    }
    Some(item)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn bbc_safe_anchor_excludes_all_42_wardrobe_naked_strip_slots() {
        // Exact 42 slots from `bbc-mods` `wardrobe_naked.rs` `FULL_NAKED_STRIP`.
        const BBC_FULL_NAKED_STRIP: [u32; 42] = [
            0xB717_4333, 0x3F50_F104, 0x1B3E_549C, 0x70D4_BE6A, 0xB82D_0DBA, 0xAC64_1C9A,
            0x690F_FEE0, 0x96B7_9275, 0xE067_789F, 0xAC82_AD6B, 0xA292_6F9B, 0x8024_7D56,
            0xA90A_E93C, 0xBCFE_AD6C, 0xF2A8_5059, 0xE06D_30CE, 0x485E_E834, 0x1F46_FAEE,
            0x1B2A_E76C, 0x1D4C_528A, 0x9173_11A8, 0xA0E3_AB7F, 0xD7C6_BADD, 0x777E_C6EF,
            0x7B42_0F92, 0xA997_270C, 0x3459_6CE1, 0xB26E_035D, 0x1FA3_2872, 0x768B_C00A,
            0x4E34_7DC1, 0x284F_1925, 0xE42F_A6F7, 0x7FE8_4E9E, 0xD49A_5421, 0xB8F8_D0AE,
            0x7939_AA29, 0xB448_9362, 0x9925_C067, 0x2A22_B906, 0xA6D1_34C6, 0xEABE_0032,
        ];
        for k in BBC_FULL_NAKED_STRIP {
            assert!(
                !is_bbc_safe_anchor_kind(k),
                "kind {k:#010x} is stripped by bbc-mods wardrobe_naked and must NOT be bbc-safe"
            );
            assert_eq!(
                anchor_priority(k, true),
                None,
                "bbc-safe priority must reject stripped kind {k:#010x}"
            );
        }
        // Non-floating anklets & left bracelet are primary bbc-safe anchors (prio 0..=1);
        // piercings are never anchors.
        assert_eq!(anchor_priority(0xC612_EE21, true), Some(0));
        assert_eq!(anchor_priority(0x192E_2C0B, true), Some(1));
        assert_eq!(anchor_priority(0xCC22_98F7, true), None);
        assert_eq!(anchor_priority(0x3F69_BB8E, true), None);
        assert_eq!(anchor_priority(0x8009_30D2, true), None);
    }

    #[test]
    fn ensure_anchor_protects_zero_clothing_outfit_and_noops_when_clothed() {
        let body = Item { hash: 0x0001, variant: 1 };
        let jeans = Item { hash: 0x0002, variant: 1 };
        let ring = Item { hash: 0x0003, variant: 1 };
        let anklet = Item { hash: 0x0004, variant: 1 };
        let ear_stud = Item { hash: 0x0005, variant: 1 };

        let kind_of = |h: u32| match h {
            0x0001 => Some(0xC8F7_2E9C), // bodyuppers
            0x0002 => Some(0x1D4C_528A), // pants
            0x0003 => Some(0x7939_AA29), // rings (stripped by bbc-mods!)
            0x0004 => Some(0xC612_EE21), // anklets (non-floating, bbc-safe prio 0!)
            0x0005 => Some(0xCC22_98F7), // piercinginvearlobes (live-only prio 6!)
            _ => None,
        };
        let is_identity = |h: u32| matches!(h, 0x0001 | 0x0005);

        let mut mem = AnchorMemory::default();
        mem.observe(42, &[body, jeans, ring, anklet, ear_stud], kind_of);

        // 1. Clothed outfit -> complete no-op.
        let mut clothed = vec![body, jeans];
        assert_eq!(
            ensure_anchor(true, false, 42, &mem, &[], &[], &mut clothed, kind_of, is_identity, |_| None, &[]),
            None
        );
        assert_eq!(clothed, vec![body, jeans]);

        // 2. Bare outfit (standalone) -> picks ring (prio 0).
        let mut bare_standalone = vec![body];
        let added = ensure_anchor(
            true,
            false,
            42,
            &mem,
            &[],
            &[],
            &mut bare_standalone,
            kind_of,
            is_identity,
            |_| None,
            &[],
        );
        assert_eq!(added, Some(ring));
        assert!(bare_standalone.contains(&ring));

        // 3. Bare outfit (bbc-mods active) -> picks non-floating anklet (bbc-safe prio 0), NOT ring or earring!
        let mut bare_bbc = vec![body];
        let added_bbc = ensure_anchor(
            true,
            true,
            42,
            &mem,
            &[body, ring], // even if a ring was live, bbc_safe skips it!
            &[],
            &mut bare_bbc,
            kind_of,
            is_identity,
            |_| None,
            &[],
        );
        assert_eq!(added_bbc, Some(anklet));
        assert!(bare_bbc.contains(&anklet));
        assert!(!bare_bbc.contains(&ring));

        // 4. Bare outfit already wearing earlobe stud -> complete no-op (respects player's own piercing!).
        let mut already_anchored = vec![body, ear_stud];
        assert_eq!(
            ensure_anchor(true, true, 42, &mem, &[], &[], &mut already_anchored, kind_of, is_identity, |_| None, &[]),
            None
        );

        // 5. Fresh save with zero remembered anchors -> falls back cleanly to catalog non-floating anklet.
        let empty_mem = AnchorMemory::default();
        let mut bare_fresh = vec![body];
        let added_cat = ensure_anchor(
            true,
            true,
            99,
            &empty_mem,
            &[],
            &[],
            &mut bare_fresh,
            kind_of,
            is_identity,
            |bbc| bbc.then_some(anklet),
            &[],
        );
        assert_eq!(added_cat, Some(anklet));
    }

    #[test]
    fn resident_fallback_anchors_never_equip_floating_earrings_or_piercings_on_jason_or_lucia() {
        // Male (Jason) MUST receive non-floating wrist/finger anchors (`0xBD78_0BCC` bbc-safe left
        // bracelet, `0x3C0C_BB33` / `0x82F4_0164` standalone rings) — NEVER floating `_mr1_` earrings!
        let m_bbc = resident_fallback_anchor(true, true, &[]).expect("male bbc-safe left bracelet");
        assert_eq!(m_bbc.hash, 0xBD78_0BCC);
        assert!(!is_legacy_floating_anchor(m_bbc.hash));
        assert_eq!(resident_fallback_anchor(true, true, &[m_bbc]), None);

        let m_ring = resident_fallback_anchor(true, false, &[m_bbc]).expect("male standalone ring");
        assert_eq!(m_ring.hash, 0x3C0C_BB33);
        let m_ring2 = resident_fallback_anchor(true, false, &[m_bbc, m_ring]).expect("male second ring");
        assert_eq!(m_ring2.hash, 0x82F4_0164);

        // Female (Lucia) MUST receive non-floating `_fr1_` anklet / ring — NEVER earrings or piercings!
        let f_bbc = resident_fallback_anchor(false, true, &[]).expect("female bbc-safe anklet");
        assert_eq!(f_bbc.hash, 0x71FA_0D78);
        assert!(!is_legacy_floating_anchor(f_bbc.hash));
        assert_eq!(resident_fallback_anchor(false, true, &[f_bbc]), None);
        let f_ring = resident_fallback_anchor(false, false, &[f_bbc]).expect("female standalone ring");
        assert_eq!(f_ring.hash, 0x2416_B112);

        // Chest-clipping necklaces & auto-synthesized piercings must NEVER be priority <= 5.
        assert_eq!(anchor_priority(0x284F_1925, false), None);
        assert_eq!(anchor_priority(0x284F_1925, true), None);
        assert_eq!(anchor_priority(0xCC22_98F7, false), None);
        assert_eq!(anchor_priority(0x8009_30D2, false), None);

        // Legacy floating anchor cleanup removes stale beta.43..beta.52 hashes while keeping everything else.
        let body = Item { hash: 0x0001, variant: 1 };
        let jeans = Item { hash: 0x0002, variant: 1 };
        let stale_ear = Item { hash: 0x1C69_E1D1, variant: USUAL_VARIANT };
        let stale_body = Item { hash: 0x59BC_045A, variant: USUAL_VARIANT };
        assert_eq!(strip_legacy_floating_anchors(&[body, jeans]), None);
        assert_eq!(
            strip_legacy_floating_anchors(&[body, jeans, stale_ear, stale_body]),
            Some(vec![body, jeans])
        );
        // On a clothed ped, standard wardrobe earlobe studs (`0x1C69_E1D1`) MUST stay intact,
        // while the neck-floating multi-body piercing (`0x59BC_045A`) is still stripped!
        assert_eq!(
            strip_legacy_floating_anchors_live(&[body, jeans, stale_ear], true),
            None
        );
        assert_eq!(
            strip_legacy_floating_anchors_live(&[body, jeans, stale_ear, stale_body], true),
            Some(vec![body, jeans, stale_ear])
        );
        // On a bare 0-clothing ped, both legacy anchor hashes are cleaned cleanly.
        assert_eq!(
            strip_legacy_floating_anchors_live(&[body, stale_ear, stale_body], false),
            Some(vec![body])
        );
    }

    #[test]
    fn anchor_never_puts_back_or_adds_a_piercing() {
        // Prince Sora's report: an upper-ear (helix) piece stayed on Jason. Taking it off must
        // stick, and no anchor may ever be a piercing, worn or not.
        let body = Item { hash: 0x0001, variant: 1 };
        let helix = Item { hash: 0x0006, variant: 1 };
        let lobe = Item { hash: 0x0005, variant: 1 };
        let kind_of = |h: u32| match h {
            0x0001 => Some(0xC8F7_2E9C), // bodyuppers
            0x0005 => Some(0xCC22_98F7), // piercinginvearlobes
            0x0006 => Some(0x3F69_BB8E), // piercinginvupearlt (helix)
            _ => None,
        };
        let is_identity = |h: u32| matches!(h, 0x0001 | 0x0005 | 0x0006);
        let mut mem = AnchorMemory::default();
        mem.observe(7, &[body, helix, lobe], kind_of);
        for bbc in [false, true] {
            assert_eq!(mem.remembered(7, bbc, &[]), None);
            // The player takes the helix off a bare body: it must not come back as the anchor.
            let mut target = vec![body];
            let added = ensure_anchor(
                true, bbc, 7, &mem, &[body, helix, lobe], &[body, helix], &mut target, kind_of, is_identity,
                |_| None, &[],
            );
            assert_eq!(added, None);
            assert_eq!(target, vec![body]);
        }
        for k in [0x1B2A_E76C, 0x8009_30D2, 0xCC22_98F7, 0x3F69_BB8E, 0x93D0_787E, 0x0F32_7CC6, 0xDF1E_409B, 0x5C24_26FA, 0xC003_799B] {
            assert_eq!(anchor_priority(k, false), None);
            assert_eq!(anchor_priority(k, true), None);
        }
    }
}
