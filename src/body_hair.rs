//! Per-character persistence and preset serialization for body hair and genital hair.
//!
//! GTA VI reverts customized or removed body/genital hair on startup, save load, and character
//! switches. This module tracks all 10 body & genital hair MetaPed kinds (style + color) per
//! character model in `body_hair.txt`, serializes them explicitly into Appearance Menu presets
//! (backward-compatible with older preset files and the launcher UI), and re-applies only the
//! customized body/genital hair slots without touching clothing or fighting `Outfit Tools`.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use viper::appearance::Item;

/// Persisted per-character body & genital hair file in `mods/viper_appearance_menu/`.
pub const FILE: &str = "body_hair.txt";

/// Bounds against malformed/corrupted files on disk.
const MAX_MODELS: usize = 64;
const MAX_ITEMS_PER_KIND: usize = 8;

/// Key body/genital hair kind hashes (also used by native Wardrobe quick-shave / cycle controls).
pub const KIND_GENITAL_HAIR: u32 = 0x8C8F_5410;
pub const KIND_GENITAL_HAIR_COLOR: u32 = 0xCEAA_17C8;
pub const KIND_BODY_HAIR: u32 = 0xA228_CC57;
pub const KIND_BODY_HAIR_COLOR: u32 = 0x1A6F_9D53;
pub const KIND_CHEST_HAIR: u32 = 0x7751_84B7;
pub const KIND_LEG_HAIR: u32 = 0x904B_B7CE;

/// All 10 MetaPed kinds representing body hair and genital hair (style + color).
/// Matches `src/kinds.rs` and `Outfit Tools` (`outfit-lock`) 1-to-1.
pub const BODY_HAIR_KINDS: [u32; 10] = [
    KIND_GENITAL_HAIR,       // genitalhair       ("Body parts / Genitals / Hair")
    KIND_GENITAL_HAIR_COLOR, // genitalhaircolor  ("Body parts / Genitals / Hair color")
    KIND_BODY_HAIR,          // bodyhair          ("Hair / Body hair / Style")
    KIND_BODY_HAIR_COLOR,    // bodyhaircolor     ("Hair / Body hair / Color")
    KIND_CHEST_HAIR,         // chesthair         ("Hair / Chest hair / Style")
    0xC551_E613,             // chesthaircolor    ("Hair / Chest hair / Color")
    0x13CF_4B00,             // armpithair        ("Hair / Armpit hair / Style")
    0x6F31_50CE,             // armpithaircolor   ("Hair / Armpit hair / Color")
    KIND_LEG_HAIR,           // leghair           ("Hair / Leg hair / Style")
    0x926F_8865,             // leghaircolor      ("Hair / Leg hair / Color")
];

/// Pairs of `(hair_style_kind, hair_color_kind)` — when a style is explicitly `Removed` (shaved),
/// any orphaned color override for that same hair region must be cleared so the game never tries
/// to stream/equip a color piece onto a shaved slot.
const HAIR_STYLE_COLOR_PAIRS: &[(u32, u32)] = &[
    (KIND_GENITAL_HAIR, KIND_GENITAL_HAIR_COLOR),
    (KIND_BODY_HAIR, KIND_BODY_HAIR_COLOR),
    (KIND_CHEST_HAIR, 0xC551_E613),
    (0x13CF_4B00, 0x6F31_50CE),
    (KIND_LEG_HAIR, 0x926F_8865),
];

/// Returns `true` if `kind_hash` is one of the 10 body/genital hair MetaPed kinds.
pub fn is_body_hair_kind(kind_hash: u32) -> bool {
    BODY_HAIR_KINDS.contains(&kind_hash)
}

/// Built-in fallback for known body/genital hair piece hashes that external mods (such as
/// `bbc-mods`'s `wardrobe_naked.rs`) may stream and apply mid-session after `Wardrobe::load`.
pub const fn known_piece_kind(hash: u32) -> Option<u32> {
    match hash {
        // `ITEM_FR1_PUBIC_HAIR` forced onto Lucia/Mandy/Vicky by `bbc-mods` `wardrobe_naked.rs`.
        0x1058_A252 => Some(0xA228_CC57), // bodyhair
        _ => None,
    }
}

/// Persisted user preference for a single body/genital hair kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HairSlot {
    /// Player explicitly hid/removed all pieces of this kind (e.g. shaved / bare).
    Removed,
    /// Player chose exact piece(s) and style/variant(s) for this kind.
    Items(Vec<Item>),
}

/// Sparse map from body/genital hair `kind_hash` -> saved [`HairSlot`].
/// Kinds absent from the map are left at whatever the ped currently wears.
pub type BodyHairMap = BTreeMap<u32, HairSlot>;

/// Normalizes an item slice into sorted, deduplicated non-zero items.
fn normalize_items(items: &[Item]) -> Vec<Item> {
    let mut out: Vec<Item> = items.iter().copied().filter(|i| i.hash != 0).collect();
    out.sort_unstable_by_key(|i| (i.hash, i.variant));
    out.dedup();
    out.truncate(MAX_ITEMS_PER_KIND);
    out
}

fn parse_u32_hex(s: &str) -> Option<u32> {
    let s = s.trim();
    let s = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")).unwrap_or(s);
    if s.is_empty() || s.len() > 8 {
        return None;
    }
    u32::from_str_radix(s, 16).ok()
}

fn parse_u64_hex(s: &str) -> Option<u64> {
    let s = s.trim();
    let s = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")).unwrap_or(s);
    if s.is_empty() || s.len() > 16 {
        return None;
    }
    u64::from_str_radix(s, 16).ok()
}

/// Groups all body/genital hair items present in `items` by their `kind_hash`.
pub fn extract_from_items<F: Fn(u32) -> Option<u32>>(items: &[Item], kind_of: F) -> BTreeMap<u32, Vec<Item>> {
    let mut grouped: BTreeMap<u32, Vec<Item>> = BTreeMap::new();
    for &item in items {
        if item.hash == 0 {
            continue;
        }
        if let Some(kind) = kind_of(item.hash).filter(|&k| is_body_hair_kind(k)) {
            grouped.entry(kind).or_default().push(item);
        }
    }
    for v in grouped.values_mut() {
        *v = normalize_items(v);
    }
    grouped
}

/// Builds the explicit [`BodyHairMap`] to serialize into a preset (and any saved body/genital hair
/// items to include in `preset.items` if the game temporarily stripped them before saving).
pub fn snapshot_for_preset<F: Fn(u32) -> Option<u32>>(
    items: &[Item],
    saved: Option<&BodyHairMap>,
    kind_of: F,
) -> (BodyHairMap, Vec<Item>) {
    let live = extract_from_items(items, kind_of);
    let mut map = BodyHairMap::new();
    let mut extra = Vec::new();
    for &kind in &BODY_HAIR_KINDS {
        if let Some(live_items) = live.get(&kind).filter(|v| !v.is_empty()) {
            map.insert(kind, HairSlot::Items(live_items.clone()));
        } else if let Some(slot) = saved.and_then(|s| s.get(&kind)) {
            match slot {
                HairSlot::Removed => {
                    map.insert(kind, HairSlot::Removed);
                }
                HairSlot::Items(saved_items) if !saved_items.is_empty() => {
                    let norm = normalize_items(saved_items);
                    if !norm.is_empty() {
                        for &it in &norm {
                            if !items.iter().any(|existing| existing.hash == it.hash) {
                                extra.push(it);
                            }
                        }
                        map.insert(kind, HairSlot::Items(norm));
                    }
                }
                _ => {}
            }
        }
    }
    (map, extra)
}

/// Applies `hair` onto `base`, modifying ONLY the customized body/genital hair kinds in `hair` and
/// leaving every other clothing, body, face, head-hair, tattoo, morph, and untouched hair slot
/// completely intact.
///
/// Returns `Some(updated)` only when the resulting item set actually differs from `base` (order-
/// independent), or `None` when `base` already matches `hair` (preventing redundant outfit applies).
pub fn apply_to_items<F: Fn(u32) -> Option<u32>>(
    base: &[Item],
    hair: &BodyHairMap,
    kind_of: F,
    refused: &[Item],
) -> Option<Vec<Item>> {
    if hair.is_empty() {
        return None;
    }

    // Build effective per-kind actions, skipping Items slots whose pieces were all refused
    // and skipping orphaned color overrides whose parent style kind is explicitly `Removed`.
    let mut active: BTreeMap<u32, HairSlot> = BTreeMap::new();
    for (&kind, slot) in hair {
        if !is_body_hair_kind(kind) {
            continue;
        }
        if HAIR_STYLE_COLOR_PAIRS
            .iter()
            .any(|&(style_k, color_k)| color_k == kind && hair.get(&style_k) == Some(&HairSlot::Removed))
        {
            continue;
        }
        match slot {
            HairSlot::Removed => {
                active.insert(kind, HairSlot::Removed);
            }
            HairSlot::Items(wanted) => {
                let allowed: Vec<Item> = normalize_items(wanted)
                    .into_iter()
                    .filter(|i| !refused.contains(i))
                    .collect();
                if !allowed.is_empty() {
                    active.insert(kind, HairSlot::Items(allowed));
                }
            }
        }
    }
    if active.is_empty() {
        return None;
    }

    // Also build a direct hash -> kind fallback from `active` in case a piece isn't in `by_hash`.
    let mut known_hashes: BTreeMap<u32, u32> = BTreeMap::new();
    for (&kind, slot) in &active {
        if let HairSlot::Items(v) = slot {
            for i in v {
                known_hashes.insert(i.hash, kind);
            }
        }
    }
    let resolve_kind = |hash: u32| {
        kind_of(hash)
            .or_else(|| known_piece_kind(hash))
            .or_else(|| known_hashes.get(&hash).copied())
    };

    let mut out: Vec<Item> = base
        .iter()
        .copied()
        .filter(|i| resolve_kind(i.hash).is_none_or(|k| !active.contains_key(&k)))
        .collect();

    for slot in active.values() {
        if let HairSlot::Items(wanted) = slot {
            for &it in wanted {
                if !out.iter().any(|e| e.hash == it.hash && e.variant == it.variant) {
                    out.push(it);
                }
            }
        }
    }

    let mut a: Vec<(u32, u32)> = base.iter().map(|i| (i.hash, i.variant)).collect();
    let mut b: Vec<(u32, u32)> = out.iter().map(|i| (i.hash, i.variant)).collect();
    a.sort_unstable();
    b.sort_unstable();
    (a != b).then_some(out)
}

/// Encodes `hair` into preset field-3 tokens (`BH=<KIND>=<HASH>=<VARIANT>` and `BH-<KIND>`).
/// Uses `=` / `-` (no `:`) so older Appearance Menu builds and `viper_appearance_menu.ui.html`
/// safely ignore them while newer builds preserve exact body/genital hair pieces and removals.
pub fn format_preset_tokens(hair: &BodyHairMap) -> Vec<String> {
    let mut out = Vec::new();
    for (&kind, slot) in hair {
        if !is_body_hair_kind(kind) {
            continue;
        }
        match slot {
            HairSlot::Removed => out.push(format!("BH-{kind:08X}")),
            HairSlot::Items(items) => {
                for it in normalize_items(items) {
                    out.push(format!("BH={kind:08X}={:08X}={:08X}", it.hash, it.variant));
                }
            }
        }
    }
    out
}

/// Parses one preset body/genital hair token (`BH=<KIND>=<HASH>=<VARIANT>` or `BH-<KIND>`).
pub fn parse_preset_token(token: &str) -> Option<(u32, Option<Item>)> {
    let t = token.trim();
    if let Some(rest) = t.strip_prefix("BH-") {
        let kind = parse_u32_hex(rest)?;
        return is_body_hair_kind(kind).then_some((kind, None));
    }
    if let Some(rest) = t.strip_prefix("BH=") {
        let mut parts = rest.split('=');
        let kind = parse_u32_hex(parts.next()?)?;
        let hash = parse_u32_hex(parts.next()?)?;
        let variant = parse_u32_hex(parts.next()?)?;
        if parts.next().is_some() || !is_body_hair_kind(kind) || hash == 0 {
            return None;
        }
        return Some((kind, Some(Item { hash, variant })));
    }
    None
}

/// Per-character persisted body & genital hair store (`body_hair.txt`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Store {
    by_model: BTreeMap<u64, BodyHairMap>,
}

impl Store {
    pub fn is_empty(&self) -> bool {
        self.by_model.values().all(|m| m.is_empty())
    }

    pub fn get(&self, model: u64) -> Option<&BodyHairMap> {
        self.by_model.get(&model).filter(|m| !m.is_empty())
    }

    pub fn count(&self, model: u64) -> usize {
        self.by_model.get(&model).map_or(0, |m| m.len())
    }

    pub fn clear_model(&mut self, model: u64) -> bool {
        self.by_model.remove(&model).is_some_and(|m| !m.is_empty())
    }

    /// Marks both genital hair (`0x8C8F_5410`) and body hair (`0xA228_CC57`, which includes
    /// Lucia's `0x1058_A252` pubic hair) as explicitly shaved/removed for `model`, clearing any
    /// leftover color or secondary body-hair overrides so shaved peds never try to stream/equip
    /// orphaned hair colors.
    /// Returns `true` if persisted state changed.
    pub fn set_shaved_genital_and_body(&mut self, model: u64) -> bool {
        if model == 0 {
            return false;
        }
        if !self.by_model.contains_key(&model) && self.by_model.len() >= MAX_MODELS {
            return false;
        }
        let mut next = BodyHairMap::new();
        next.insert(KIND_GENITAL_HAIR, HairSlot::Removed);
        next.insert(KIND_BODY_HAIR, HairSlot::Removed);
        let prev = self.by_model.insert(model, next.clone());
        prev.as_ref() != Some(&next)
    }

    /// Removes orphaned hair-color overrides whose parent style kind is explicitly `Removed`
    /// (e.g. stale `CEAA17C8` / `1A6F9D53` entries left in `body_hair.txt` before shaving).
    /// Returns how many stale entries were cleaned.
    pub fn sanitize(&mut self) -> usize {
        let mut removed = 0usize;
        for map in self.by_model.values_mut() {
            for &(style_k, color_k) in HAIR_STYLE_COLOR_PAIRS {
                if map.get(&style_k) == Some(&HairSlot::Removed) && map.remove(&color_k).is_some() {
                    removed += 1;
                }
            }
        }
        self.by_model.retain(|_, m| !m.is_empty());
        removed
    }

    /// Compares `old` and `new` outfits for `model` and persists any body/genital hair kind that
    /// changed (new piece/variant chosen, or kind explicitly removed/hidden).
    /// Returns `true` if persisted state changed.
    pub fn record_diff<F: Fn(u32) -> Option<u32>>(
        &mut self,
        model: u64,
        old: &[Item],
        new: &[Item],
        kind_of: F,
    ) -> bool {
        if model == 0 {
            return false;
        }
        let old_map = extract_from_items(old, &kind_of);
        let new_map = extract_from_items(new, &kind_of);
        let mut changed = false;
        for &kind in &BODY_HAIR_KINDS {
            let prev = old_map.get(&kind).map(Vec::as_slice).unwrap_or(&[]);
            let next = new_map.get(&kind).map(Vec::as_slice).unwrap_or(&[]);
            if prev == next {
                continue;
            }
            if !self.by_model.contains_key(&model) && self.by_model.len() >= MAX_MODELS {
                break;
            }
            let slot = if next.is_empty() {
                HairSlot::Removed
            } else {
                HairSlot::Items(next.to_vec())
            };
            let entry = self.by_model.entry(model).or_default();
            if entry.get(&kind) != Some(&slot) {
                entry.insert(kind, slot);
                changed = true;
            }
        }
        if let Some(m) = self.by_model.get(&model) {
            if m.is_empty() {
                self.by_model.remove(&model);
            }
        }
        changed
    }

    /// Syncs `model`'s persisted body/genital hair state after wearing a full (non-clothing-only)
    /// preset, so subsequent startup / save load / character switches preserve the preset's look
    /// rather than reverting to an older override.
    ///
    /// Legacy presets saved before `v0.1.20` (no explicit `BH=` / `BH-` tokens AND no body-hair
    /// pieces in `preset_items`) preserve any existing `HairSlot::Removed` (shaved) overrides so
    /// wearing an older preset never accidentally un-shaves genital/body hair.
    /// Returns `true` if persisted state changed.
    pub fn sync_from_full_preset<F: Fn(u32) -> Option<u32>>(
        &mut self,
        model: u64,
        preset_items: &[Item],
        preset_body_hair: &BodyHairMap,
        kind_of: F,
    ) -> bool {
        if model == 0 {
            return false;
        }
        let from_items = extract_from_items(preset_items, kind_of);
        let legacy_no_hair_metadata = preset_body_hair.is_empty() && from_items.is_empty();
        let mut next = BodyHairMap::new();
        for &kind in &BODY_HAIR_KINDS {
            if let Some(slot) = preset_body_hair.get(&kind) {
                match slot {
                    HairSlot::Removed => {
                        next.insert(kind, HairSlot::Removed);
                    }
                    HairSlot::Items(v) => {
                        let norm = normalize_items(v);
                        if !norm.is_empty() {
                            next.insert(kind, HairSlot::Items(norm));
                        }
                    }
                }
            } else if let Some(v) = from_items.get(&kind).filter(|v| !v.is_empty()) {
                next.insert(kind, HairSlot::Items(v.clone()));
            } else if legacy_no_hair_metadata {
                // Keep explicit shaved/removed overrides intact when wearing legacy presets.
                if let Some(HairSlot::Removed) = self.by_model.get(&model).and_then(|m| m.get(&kind)) {
                    next.insert(kind, HairSlot::Removed);
                }
            }
        }
        let changed = if next.is_empty() {
            self.by_model.remove(&model).is_some()
        } else {
            if !self.by_model.contains_key(&model) && self.by_model.len() >= MAX_MODELS {
                return false;
            }
            let prev = self.by_model.insert(model, next.clone());
            prev.as_ref() != Some(&next)
        };
        changed
    }

    /// Parses `body_hair.txt` (`<MODEL_16HEX>\t<KIND>=<HASH>:<VARIANT>[,...];<KIND>=NONE`).
    pub fn parse(text: &str) -> Self {
        let mut store = Self::default();
        for raw in text.trim_start_matches('\u{FEFF}').lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((model_s, entries_s)) = line.split_once('\t') else { continue };
            let Some(model) = parse_u64_hex(model_s).filter(|&m| m != 0) else { continue };
            if !store.by_model.contains_key(&model) && store.by_model.len() >= MAX_MODELS {
                continue;
            }
            let mut map = BodyHairMap::new();
            for entry in entries_s.split(';') {
                let entry = entry.trim();
                if entry.is_empty() {
                    continue;
                }
                let Some((kind_s, val_s)) = entry.split_once('=') else { continue };
                let Some(kind) = parse_u32_hex(kind_s).filter(|&k| is_body_hair_kind(k)) else { continue };
                let val = val_s.trim();
                if val.eq_ignore_ascii_case("NONE") {
                    map.insert(kind, HairSlot::Removed);
                    continue;
                }
                let items: Vec<Item> = val
                    .split(',')
                    .filter_map(|pair| {
                        let (h, v) = pair.trim().split_once(':')?;
                        let hash = parse_u32_hex(h).filter(|&x| x != 0)?;
                        let variant = parse_u32_hex(v)?;
                        Some(Item { hash, variant })
                    })
                    .collect();
                let norm = normalize_items(&items);
                if !norm.is_empty() {
                    map.insert(kind, HairSlot::Items(norm));
                }
            }
            if !map.is_empty() {
                store.by_model.entry(model).or_default().extend(map);
            }
        }
        store
    }

    /// Formats `body_hair.txt` deterministically.
    pub fn format(&self) -> String {
        let mut out = String::from("# Appearance Menu body & genital hair (per character)\n");
        for (&model, map) in &self.by_model {
            if model == 0 || map.is_empty() {
                continue;
            }
            let mut parts: Vec<String> = Vec::new();
            for (&kind, slot) in map {
                if !is_body_hair_kind(kind) {
                    continue;
                }
                match slot {
                    HairSlot::Removed => parts.push(format!("{kind:08X}=NONE")),
                    HairSlot::Items(items) => {
                        let norm = normalize_items(items);
                        if !norm.is_empty() {
                            let pairs: Vec<String> =
                                norm.iter().map(|i| format!("{:08X}:{:08X}", i.hash, i.variant)).collect();
                            parts.push(format!("{kind:08X}={}", pairs.join(",")));
                        }
                    }
                }
            }
            if !parts.is_empty() {
                out.push_str(&format!("{model:016X}\t{}\n", parts.join(";")));
            }
        }
        out
    }
}

/// Rolling rate-limiter / circuit breaker for background body/genital hair restores.
///
/// Prevents a tug-of-war loop (and repeated outfit rebuild morph flashes!) if an external mod
/// (such as `bbc-mods` `wardrobe_naked` or `undress-wardrobe`) keeps re-adding `0x1058_A252`
/// right after Appearance Menu strips it:
/// - Tracks both identical-outfit stuck retries (`3s -> 8s -> 20s -> 45s`) AND a 45-second rolling
///   window (if >= 3 background restores fire within 45 seconds, pauses background hair restores
///   for 60s — even if brief clean ticks or outfit changes happen in between!).
/// - `note_clean(now_ms)` only clears stuck/window counters after 15 seconds of continuous clean
///   ticks so a single 1.5s clean gap during tug-of-war never defeats the circuit breaker.
/// - Resets immediately on manual hair edits, character switches, save reloads, or wardrobe exit.
#[derive(Clone, Debug, Default)]
pub struct RestoreGuard {
    last_sig: u64,
    same_sig_retries: u8,
    backoff_until_ms: u64,
    window_start_ms: u64,
    window_hits: u8,
    tripped_until_ms: u64,
    clean_since_ms: u64,
}

impl RestoreGuard {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Call when the ped's hair matches saved preferences. Only resets stuck/window counters after
    /// 15 seconds of continuous stability so brief 1.5s gaps during external-mod tug-of-war never
    /// reset the rolling circuit breaker back to `retry=0`.
    pub fn note_clean(&mut self, now_ms: u64) {
        if self.clean_since_ms == 0 {
            self.clean_since_ms = now_ms.max(1);
            return;
        }
        if now_ms.saturating_sub(self.clean_since_ms) >= 15_000 {
            self.last_sig = 0;
            self.same_sig_retries = 0;
            self.backoff_until_ms = 0;
            self.window_start_ms = 0;
            self.window_hits = 0;
        }
    }

    /// Decides whether a background hair restore may run at `now_ms` for outfit signature `sig`.
    /// Returns `Ok(hit_count)` if allowed, or `Err(just_tripped)` if blocked (`just_tripped == true`
    /// the single time the 60s tug-of-war breaker engages so callers can log once).
    pub fn allow(&mut self, now_ms: u64, sig: u64) -> Result<u8, bool> {
        self.clean_since_ms = 0;
        if now_ms < self.tripped_until_ms {
            return Err(false);
        }
        if sig == self.last_sig && now_ms < self.backoff_until_ms {
            return Err(false);
        }
        if self.window_start_ms == 0 || now_ms.saturating_sub(self.window_start_ms) > 45_000 {
            self.window_start_ms = now_ms;
            self.window_hits = 0;
        }
        if self.window_hits >= 3 {
            self.tripped_until_ms = now_ms.saturating_add(60_000);
            self.window_hits = 0;
            return Err(true);
        }
        let prior_hits = self.window_hits;
        self.window_hits = self.window_hits.saturating_add(1);
        if sig == self.last_sig {
            self.same_sig_retries = self.same_sig_retries.saturating_add(1);
            let delay_ms = match self.same_sig_retries {
                1 => 8_000,
                2 => 20_000,
                _ => 45_000,
            };
            self.backoff_until_ms = now_ms.saturating_add(delay_ms);
        } else {
            self.last_sig = sig;
            self.same_sig_retries = 0;
            self.backoff_until_ms = now_ms.saturating_add(3_000);
        }
        Ok(self.same_sig_retries.max(prior_hits))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    const JASON: u64 = 0x1111_2222_3333_4444;
    const LUCIA: u64 = 0x5555_6666_7777_8888;
    const KIND_GENITAL_HAIR: u32 = 0x8C8F_5410;
    const KIND_GENITAL_COLOR: u32 = 0xCEAA_17C8;
    const KIND_BODY_HAIR: u32 = 0xA228_CC57;
    const KIND_BODY_COLOR: u32 = 0x1A6F_9D53;
    const KIND_CHEST_HAIR: u32 = 0x7751_84B7;
    const KIND_PANTS: u32 = 0x1D4C_528A;

    fn it(hash: u32, variant: u32) -> Item {
        Item { hash, variant }
    }

    fn test_kind(hash: u32) -> Option<u32> {
        match hash {
            0x04B7_A85F | 0x0C3E_F4A5 => Some(KIND_GENITAL_HAIR),
            0x1111_0001 => Some(KIND_GENITAL_COLOR),
            0x99FF_E38D | 0xFB4E_B459 => Some(KIND_BODY_HAIR),
            0x2222_0002 => Some(KIND_BODY_COLOR),
            0x3333_0003 => Some(KIND_CHEST_HAIR),
            0xAAAA_0001 | 0xAAAA_0002 => Some(KIND_PANTS),
            _ => None,
        }
    }

    #[test]
    fn all_ten_body_and_genital_hair_kinds_recognized() {
        for &k in &BODY_HAIR_KINDS {
            assert!(is_body_hair_kind(k));
        }
        assert!(!is_body_hair_kind(KIND_PANTS));
        assert!(!is_body_hair_kind(0x864B_03AE)); // head hair is NOT body/genital hair
    }

    #[test]
    fn store_round_trip_per_character_isolation_and_corrupt_tolerance() {
        let mut s = Store::default();
        // Jason equips body hair + chest hair; removes genital hair.
        assert!(s.record_diff(
            JASON,
            &[it(0xAAAA_0001, 0), it(0x04B7_A85F, 1)],
            &[it(0xAAAA_0001, 0), it(0x99FF_E38D, 2), it(0x3333_0003, 5)],
            test_kind,
        ));
        // Lucia equips genital hair + color; leaves body hair untouched.
        assert!(s.record_diff(
            LUCIA,
            &[it(0xAAAA_0002, 0)],
            &[it(0xAAAA_0002, 0), it(0x0C3E_F4A5, 3), it(0x1111_0001, 7)],
            test_kind,
        ));

        let serialized = s.format();
        let with_noise = format!(
            "\u{FEFF}# leading comment\n\n{serialized}BAD_LINE\n0\t8C8F5410=NONE\nDEADBEEF\tFFFFFFFF=1:2;8C8F5410=0:0\n"
        );
        let parsed = Store::parse(&with_noise);
        assert_eq!(parsed, s);
        assert_eq!(parsed.count(JASON), 3);
        assert_eq!(parsed.count(LUCIA), 2);
        assert_eq!(
            parsed.get(JASON).unwrap().get(&KIND_GENITAL_HAIR),
            Some(&HairSlot::Removed)
        );
        assert_eq!(
            parsed.get(LUCIA).unwrap().get(&KIND_GENITAL_HAIR),
            Some(&HairSlot::Items(vec![it(0x0C3E_F4A5, 3)]))
        );
        assert!(parsed.get(LUCIA).unwrap().get(&KIND_CHEST_HAIR).is_none());
    }

    #[test]
    fn apply_to_items_restores_body_and_genital_hair_without_touching_clothing() {
        let mut s = Store::default();
        // Player chose genital hair 0x0C3E_F4A5:3 + color 0x1111_0001:7 and hid body hair.
        s.record_diff(
            LUCIA,
            &[it(0x99FF_E38D, 0), it(0x04B7_A85F, 0)],
            &[it(0x0C3E_F4A5, 3), it(0x1111_0001, 7)],
            test_kind,
        );
        let saved = s.get(LUCIA).unwrap();

        // After save load / character switch: game reverted hair and player wears Outfit Tools pants.
        let reverted_ped = vec![
            it(0xAAAA_0002, 9), // clothing from Outfit Tools
            it(0x99FF_E38D, 0), // reverted default body hair (should be stripped)
            it(0x04B7_A85F, 0), // reverted default genital hair (should be replaced)
        ];
        let restored = apply_to_items(&reverted_ped, saved, test_kind, &[]).expect("should restore");
        assert!(restored.contains(&it(0xAAAA_0002, 9)), "clothing must stay untouched");
        assert!(restored.contains(&it(0x0C3E_F4A5, 3)), "genital hair restored");
        assert!(restored.contains(&it(0x1111_0001, 7)), "genital hair color restored");
        assert!(!restored.iter().any(|i| i.hash == 0x99FF_E38D), "hidden body hair stripped");
        assert!(!restored.iter().any(|i| i.hash == 0x04B7_A85F), "old default genital hair replaced");

        // Second check on already-restored ped is a no-op (prevents loops / fighting Outfit Tools).
        assert_eq!(apply_to_items(&restored, saved, test_kind, &[]), None);
    }

    #[test]
    fn apply_to_items_respects_refused_items_without_stripping_or_looping() {
        let mut map = BodyHairMap::new();
        map.insert(KIND_GENITAL_HAIR, HairSlot::Items(vec![it(0x0C3E_F4A5, 3)]));
        let ped = vec![it(0xAAAA_0001, 0), it(0x04B7_A85F, 0)];
        // If 0x0C3E_F4A5:3 was refused by the game, do not strip existing hair or retry forever.
        assert_eq!(apply_to_items(&ped, &map, test_kind, &[it(0x0C3E_F4A5, 3)]), None);
    }

    #[test]
    fn preset_tokens_round_trip_and_snapshot_captures_removed_and_present() {
        let mut s = Store::default();
        s.record_diff(
            JASON,
            &[it(0x04B7_A85F, 0)],
            &[it(0x99FF_E38D, 4), it(0x2222_0002, 8)],
            test_kind,
        );
        let live_items = vec![it(0xAAAA_0001, 1), it(0x99FF_E38D, 4), it(0x2222_0002, 8)];
        let (snap, extra) = snapshot_for_preset(&live_items, s.get(JASON), test_kind);
        assert!(extra.is_empty());
        assert_eq!(snap.get(&KIND_GENITAL_HAIR), Some(&HairSlot::Removed));
        assert_eq!(snap.get(&KIND_BODY_HAIR), Some(&HairSlot::Items(vec![it(0x99FF_E38D, 4)])));
        assert_eq!(snap.get(&KIND_BODY_COLOR), Some(&HairSlot::Items(vec![it(0x2222_0002, 8)])));

        let tokens = format_preset_tokens(&snap);
        // Every token has NO ':' so older parsers & launcher UI safely ignore them.
        assert!(tokens.iter().all(|t| !t.contains(':')));

        let mut rebuilt = BodyHairMap::new();
        for tok in &tokens {
            let (kind, item) = parse_preset_token(tok).expect("valid token");
            match item {
                None => {
                    rebuilt.entry(kind).or_insert(HairSlot::Removed);
                }
                Some(it) => match rebuilt.entry(kind) {
                    alloc::collections::btree_map::Entry::Vacant(e) => {
                        e.insert(HairSlot::Items(vec![it]));
                    }
                    alloc::collections::btree_map::Entry::Occupied(mut e) => match e.get_mut() {
                        HairSlot::Items(v) => v.push(it),
                        slot => *slot = HairSlot::Items(vec![it]),
                    },
                },
            }
        }
        assert_eq!(rebuilt, snap);
    }

    #[test]
    fn sync_from_full_preset_clears_stale_overrides_absent_from_preset() {
        let mut s = Store::default();
        s.record_diff(JASON, &[], &[it(0x99FF_E38D, 4)], test_kind);
        assert_eq!(s.count(JASON), 1);

        // Wearing an older full preset with genital hair only replaces stale body hair override.
        assert!(s.sync_from_full_preset(
            JASON,
            &[it(0xAAAA_0001, 0), it(0x0C3E_F4A5, 2)],
            &BodyHairMap::new(),
            test_kind,
        ));
        assert_eq!(s.count(JASON), 1);
        assert_eq!(
            s.get(JASON).unwrap().get(&KIND_GENITAL_HAIR),
            Some(&HairSlot::Items(vec![it(0x0C3E_F4A5, 2)]))
        );
        assert!(s.get(JASON).unwrap().get(&KIND_BODY_HAIR).is_none());
    }

    #[test]
    fn legacy_preset_without_hair_tokens_preserves_shaved_overrides_and_strips_pubic_hair() {
        let mut s = Store::default();
        assert!(s.set_shaved_genital_and_body(LUCIA));
        assert_eq!(s.get(LUCIA).unwrap().get(&KIND_BODY_HAIR), Some(&HairSlot::Removed));
        assert_eq!(s.get(LUCIA).unwrap().get(&KIND_GENITAL_HAIR), Some(&HairSlot::Removed));

        // Legacy preset saved before v0.1.20 (only clothing/body items, zero BH= tokens).
        assert!(!s.sync_from_full_preset(
            LUCIA,
            &[it(0xAAAA_0002, 0)],
            &BodyHairMap::new(),
            test_kind,
        ));
        assert_eq!(s.get(LUCIA).unwrap().get(&KIND_BODY_HAIR), Some(&HairSlot::Removed));
        assert_eq!(s.get(LUCIA).unwrap().get(&KIND_GENITAL_HAIR), Some(&HairSlot::Removed));

        // Even if bbc-mods or GTA VI re-adds Lucia's `0x1058_A252` pubic hair, `apply_to_items` strips it.
        let ped = vec![it(0xAAAA_0002, 0), it(0x1058_A252, 0x44E2_1C90)];
        let stripped = apply_to_items(&ped, s.get(LUCIA).unwrap(), |_| None, &[])
            .expect("must strip 0x1058_A252");
        assert_eq!(stripped, vec![it(0xAAAA_0002, 0)]);
    }

    #[test]
    fn restore_guard_prevents_external_mod_tug_of_war_loops() {
        let mut g = RestoreGuard::default();
        // 3 restores within 45s (even with changing outfit signatures AND brief clean ticks in
        // between, matching bobinson's 233s -> 250s -> 255s log!) escalate hit counts and trip
        // the 60-second tug-of-war circuit breaker!
        assert_eq!(g.allow(233_000, 101), Ok(0));
        g.note_clean(235_000); // brief 2s clean gap must NOT reset tug-of-war counter!
        assert_eq!(g.allow(250_000, 102), Ok(1));
        g.note_clean(252_000);
        assert_eq!(g.allow(255_000, 103), Ok(2));
        assert_eq!(g.allow(260_000, 104), Err(true)); // breaker tripped!
        assert_eq!(g.allow(290_000, 105), Err(false)); // stays quiet during 60s pause
        // After 60s cooldown expires, allows again cleanly.
        assert_eq!(g.allow(321_000, 106), Ok(0));
        // Continuous 15s clean period resets counters cleanly.
        g.note_clean(322_000);
        g.note_clean(338_000);
        assert_eq!(g.allow(340_000, 107), Ok(0));
        // Reset (character switch / manual edit / wardrobe exit) clears breaker immediately.
        assert_eq!(g.allow(342_000, 108), Ok(1));
        assert_eq!(g.allow(344_000, 109), Ok(2));
        assert_eq!(g.allow(346_000, 110), Err(true));
        g.reset();
        assert_eq!(g.allow(347_000, 111), Ok(0));
    }

    #[test]
    fn shave_and_sanitize_strip_orphan_hair_color_overrides() {
        // Exact state from bobinson_am_beta5_2.log: Lucia shaved genital + body hair, yet old
        // genitalhaircolor (CEAA17C8) & bodyhaircolor (1A6F9D53) lingered in body_hair.txt.
        let raw = "6B13B6B43F959856\t8C8F5410=NONE;A228CC57=NONE;CEAA17C8=11110001:1;1A6F9D53=22220002:1\n";
        let mut s = Store::parse(raw);
        let lucia = 0x6B13_B6B4_3F95_9856u64;
        assert_eq!(s.count(lucia), 4);
        // Even before sanitize, apply_to_items ignores orphan colors whose parent hair is Removed!
        let shaved_ped = vec![it(0xAAAA_0001, 0)];
        assert_eq!(apply_to_items(&shaved_ped, s.get(lucia).unwrap(), test_kind, &[]), None);

        // Sanitize strips both orphan colors permanently so body_hair.txt drops from 4 -> 2 kinds.
        assert_eq!(s.sanitize(), 2);
        assert_eq!(s.count(lucia), 2);
        assert_eq!(s.get(lucia).unwrap().get(&KIND_GENITAL_HAIR), Some(&HairSlot::Removed));
        assert_eq!(s.get(lucia).unwrap().get(&KIND_BODY_HAIR), Some(&HairSlot::Removed));

        // Shaving from scratch after picking colors also wipes orphan color overrides immediately.
        s.record_diff(lucia, &[], &[it(0x1111_0001, 1), it(0x2222_0002, 1)], test_kind);
        assert_eq!(s.count(lucia), 4);
        assert!(s.set_shaved_genital_and_body(lucia));
        assert_eq!(s.count(lucia), 2);
    }
}
