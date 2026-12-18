//! Cross-character targeting (`Current Player` / `Jason` / `Lucia`), offline staged edits,
//! and `Body Only` persisted body profiles for Jason (`slot 0`) and Lucia (`slot 1`).
//!
//! Stored in `mods/viper_appearance_menu/profiles.txt` so edits staged for an unspawned
//! protagonist and `Body Only` body/morph/hair profiles survive restarts, save loads, and
//! character switches.

use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use viper::appearance::Item;

use crate::body_hair::{self, BodyHairMap};

/// Persisted protagonist profiles file in `mods/viper_appearance_menu/`.
pub const FILE: &str = "profiles.txt";

/// Hard caps against malformed/corrupted files on disk.
const MAX_ITEMS: usize = 256;
const MAX_HASHES: usize = 128;

/// Who the Appearance Menu edits and applies presets to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TargetCharacter {
    /// Whoever the player controls right now (or an aimed/focused NPC when opened with LT/aim).
    #[default]
    CurrentPlayer,
    /// Jason (`LEAD_MAN`, protagonist slot `0`), live as active/companion or staged while offline.
    Jason,
    /// Lucia (`LEAD_WOMAN`, protagonist slot `1`), live as active/companion or staged while offline.
    Lucia,
}

impl TargetCharacter {
    pub fn next(self) -> Self {
        match self {
            Self::CurrentPlayer => Self::Jason,
            Self::Jason => Self::Lucia,
            Self::Lucia => Self::CurrentPlayer,
        }
    }

    pub fn lead_slot(self) -> Option<usize> {
        match self {
            Self::CurrentPlayer => None,
            Self::Jason => Some(0),
            Self::Lucia => Some(1),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::CurrentPlayer => "Current Player",
            Self::Jason => "Jason",
            Self::Lucia => "Lucia",
        }
    }
}

/// How presets and persistence apply clothing vs body parts/morphs/hair.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PresetMode {
    /// Load & persist everything: character model, all clothes, and the whole body.
    #[default]
    Full,
    /// Load & persist only clothes/accessories; keep current hair, skin, face, body, morphs, tattoos.
    ClothingOnly,
    /// Load & persist only body parts, morphs, and body/genital hair; leave clothing free for the regular wardrobe.
    BodyOnly,
    /// Nothing is put back automatically (pinned preset, Body Only profile, body hair, anchor,
    /// fallback outfit); wearing a preset from the menu loads all of it, as in [`Self::Full`].
    Off,
}

impl PresetMode {
    pub fn next(self) -> Self {
        match self {
            Self::Full => Self::ClothingOnly,
            Self::ClothingOnly => Self::BodyOnly,
            Self::BodyOnly => Self::Off,
            Self::Off => Self::Full,
        }
    }

    /// How a preset worn from the menu is applied in this mode (`Off` wears the whole preset).
    pub fn wear_mode(self) -> Self {
        match self {
            Self::Off => Self::Full,
            m => m,
        }
    }

    /// Whether the mod may put presets, the Body Only profile, body hair, the anchor or a
    /// fallback outfit back on its own.
    pub fn auto_apply(self) -> bool {
        self != Self::Off
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Full => "Full",
            Self::ClothingOnly => "Clothing Only",
            Self::BodyOnly => "Body Only",
            Self::Off => "Off",
        }
    }

    pub fn as_key(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::ClothingOnly => "clothing_only",
            Self::BodyOnly => "body_only",
            Self::Off => "off",
        }
    }

    pub fn parse_key(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "full" | "all" | "false" | "0" => Some(Self::Full),
            "clothing_only" | "clothing" | "clothes" | "clothes_only" | "true" | "1" | "on" => {
                Some(Self::ClothingOnly)
            }
            "body_only" | "body" => Some(Self::BodyOnly),
            "off" | "none" | "manual" | "disabled" => Some(Self::Off),
            _ => None,
        }
    }
}

/// Pending edits staged for a protagonist while they are not spawned in the world.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StagedEdits {
    /// Whether staged changes are waiting to be applied the next time this protagonist spawns.
    pub pending: bool,
    /// Optional preset path associated with these staged edits (for "Current preset" tracking).
    pub preset: Option<String>,
    /// Full replacement outfit staged from a full preset (`None` => apply incremental deltas below).
    pub full_items: Option<Vec<Item>>,
    /// Explicit body/genital hair overrides from a staged preset.
    pub preset_body_hair: BodyHairMap,
    /// Incrementally added/equipped items (clothing, body parts, morphs, hair).
    pub added: Vec<Item>,
    /// Item hashes explicitly removed / hidden while offline.
    pub removed_hashes: Vec<u32>,
    /// Body/morph/hair kind hashes whose existing piece on the live ped should be replaced.
    pub replaced_kinds: Vec<u32>,
    /// If true, clear all existing clothing items on the live ped before applying `added`
    /// (used when staging a Clothing-Only or launcher clothing preset while offline).
    pub replace_all_clothing: bool,
    /// If true, clear all existing identity/body items on the live ped before applying `added`
    /// (used when staging a Body-Only preset while offline).
    pub replace_all_body: bool,
}

impl StagedEdits {
    pub fn is_empty(&self) -> bool {
        !self.pending
            && self.preset.is_none()
            && self.full_items.is_none()
            && self.preset_body_hair.is_empty()
            && self.added.is_empty()
            && self.removed_hashes.is_empty()
            && self.replaced_kinds.is_empty()
            && !self.replace_all_clothing
            && !self.replace_all_body
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Stages adding/replacing one piece (or a body part / morph / hair piece).
    /// `conflicting_hashes` removes any previously staged item in `added` that this piece replaces.
    pub fn stage_add(
        &mut self,
        item: Item,
        body_kind: Option<u32>,
        conflicting_hashes: &[u32],
    ) {
        self.pending = true;
        self.preset = None;
        self.removed_hashes.retain(|&h| h != item.hash);
        if let Some(full) = self.full_items.as_mut() {
            full.retain(|i| i.hash != item.hash && !conflicting_hashes.contains(&i.hash));
            full.push(item);
        } else {
            self.added.retain(|i| i.hash != item.hash && !conflicting_hashes.contains(&i.hash));
            self.added.push(item);
            if let Some(kind) = body_kind {
                if !self.replaced_kinds.contains(&kind) && self.replaced_kinds.len() < MAX_HASHES {
                    self.replaced_kinds.push(kind);
                }
            }
        }
    }

    /// Stages taking off / hiding a specific item hash.
    pub fn stage_remove(&mut self, hash: u32) {
        self.pending = true;
        self.preset = None;
        if let Some(full) = self.full_items.as_mut() {
            full.retain(|i| i.hash != hash);
        } else {
            self.added.retain(|i| i.hash != hash);
            if !self.removed_hashes.contains(&hash) && self.removed_hashes.len() < MAX_HASHES {
                self.removed_hashes.push(hash);
            }
        }
    }

    /// Stages a full preset (replaces the protagonist's whole look on spawn/switch).
    pub fn stage_full_preset(&mut self, items: Vec<Item>, body_hair: BodyHairMap, path: Option<String>) {
        self.clear();
        self.pending = true;
        self.preset = path.filter(|p| !p.is_empty());
        self.full_items = Some(items);
        self.preset_body_hair = body_hair;
    }

    /// Stages a clothing-only preset (replaces clothing while keeping the protagonist's live body).
    pub fn stage_clothing_preset(&mut self, clothing_items: Vec<Item>, path: Option<String>) {
        self.pending = true;
        self.preset = path.filter(|p| !p.is_empty());
        self.full_items = None;
        self.replace_all_clothing = true;
        // Keep any previously staged body edits while replacing staged clothing items.
        self.added = clothing_items;
    }

    /// Stages a body-only preset (replaces body/morphs/hair while keeping the protagonist's live clothing).
    pub fn stage_body_preset(&mut self, body_items: Vec<Item>, body_hair: BodyHairMap, path: Option<String>) {
        self.pending = true;
        self.preset = path.filter(|p| !p.is_empty());
        self.full_items = None;
        self.replace_all_body = true;
        self.preset_body_hair = body_hair;
        self.added = body_items;
    }

    /// Applies these staged edits onto a live (or last-seen) outfit `base`, returning the target outfit.
    pub fn apply_onto<K, I>(
        &self,
        base: &[Item],
        kind_of: K,
        is_identity: I,
        refused: &[Item],
    ) -> Vec<Item>
    where
        K: Fn(u32) -> Option<u32>,
        I: Fn(u32) -> bool,
    {
        let mut out = if let Some(full) = &self.full_items {
            full.clone()
        } else {
            let removed: BTreeSet<u32> = self.removed_hashes.iter().copied().collect();
            let replaced_kinds: BTreeSet<u32> = self.replaced_kinds.iter().copied().collect();
            let added_hashes: BTreeSet<u32> = self.added.iter().map(|i| i.hash).collect();
            let mut items: Vec<Item> = base
                .iter()
                .copied()
                .filter(|i| {
                    if removed.contains(&i.hash) || added_hashes.contains(&i.hash) {
                        return false;
                    }
                    if self.replace_all_clothing && !is_identity(i.hash) {
                        return false;
                    }
                    if self.replace_all_body && is_identity(i.hash) {
                        return false;
                    }
                    if kind_of(i.hash).is_some_and(|k| replaced_kinds.contains(&k)) {
                        return false;
                    }
                    true
                })
                .collect();
            for &it in &self.added {
                if !items.iter().any(|existing| existing.hash == it.hash) {
                    items.push(it);
                }
            }
            items
        };

        if !self.preset_body_hair.is_empty() {
            if let Some(updated) = body_hair::apply_to_items(&out, &self.preset_body_hair, &kind_of, refused) {
                out = updated;
            }
        }
        out
    }
}

/// Persisted profile for one protagonist (`0 = Jason`, `1 = Lucia`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProtagonistProfile {
    /// Last live outfit observed on this protagonist (used to preview/inspect while offline).
    pub last_seen: Vec<Item>,
    /// Persisted identity/body/morph/hair items for `Body Only` persistence mode (independent of clothing).
    pub saved_body: Vec<Item>,
    /// Pending edits staged while this protagonist was not spawned in the world.
    pub staged: StagedEdits,
}

/// Container holding both lead protagonist profiles (`[0] = Jason`, `[1] = Lucia`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProfileStore {
    pub leads: [ProtagonistProfile; 2],
}

impl ProfileStore {
    pub fn has_any_pending(&self) -> bool {
        self.leads[0].staged.pending || self.leads[1].staged.pending
    }

    pub fn has_any_saved_body(&self) -> bool {
        !self.leads[0].saved_body.is_empty() || !self.leads[1].saved_body.is_empty()
    }

    /// Updates `saved_body` for `slot` with all identity/body/morph/hair items from `outfit`.
    /// Returns `true` if `saved_body` changed.
    pub fn update_saved_body<I: Fn(u32) -> bool>(&mut self, slot: usize, outfit: &[Item], is_identity: I) -> bool {
        if slot >= 2 {
            return false;
        }
        let mut body: Vec<Item> = outfit.iter().copied().filter(|i| i.hash != 0 && is_identity(i.hash)).collect();
        body.sort_unstable_by_key(|i| (i.hash, i.variant));
        body.dedup();
        body.truncate(MAX_ITEMS);
        if body.is_empty() || self.leads[slot].saved_body == body {
            return false;
        }
        self.leads[slot].saved_body = body;
        true
    }

    /// Clears persisted `saved_body` for `slot`.
    pub fn clear_saved_body(&mut self, slot: usize) -> bool {
        if slot >= 2 || self.leads[slot].saved_body.is_empty() {
            return false;
        }
        self.leads[slot].saved_body.clear();
        true
    }

    /// Formats `profiles.txt` deterministically.
    pub fn format(&self) -> String {
        let mut out = String::from("# Appearance Menu protagonist profiles (0=Jason, 1=Lucia)\n");
        for slot in 0..2 {
            let p = &self.leads[slot];
            if !p.saved_body.is_empty() {
                out.push_str(&format!("{slot}\tbody\t{}\n", fmt_items(&p.saved_body)));
            }
            if p.staged.pending {
                out.push_str(&format!("{slot}\tstaged_pending\t1\n"));
            }
            if let Some(ref path) = p.staged.preset {
                out.push_str(&format!("{slot}\tstaged_preset\t{path}\n"));
            }
            if let Some(ref full) = p.staged.full_items {
                out.push_str(&format!("{slot}\tstaged_full\t{}\n", fmt_items(full)));
            }
            if !p.staged.preset_body_hair.is_empty() {
                let toks = body_hair::format_preset_tokens(&p.staged.preset_body_hair);
                if !toks.is_empty() {
                    out.push_str(&format!("{slot}\tstaged_bh\t{}\n", toks.join(",")));
                }
            }
            if !p.staged.added.is_empty() {
                out.push_str(&format!("{slot}\tstaged_added\t{}\n", fmt_items(&p.staged.added)));
            }
            if !p.staged.removed_hashes.is_empty() {
                out.push_str(&format!("{slot}\tstaged_removed\t{}\n", fmt_hashes(&p.staged.removed_hashes)));
            }
            if !p.staged.replaced_kinds.is_empty() {
                out.push_str(&format!("{slot}\tstaged_kinds\t{}\n", fmt_hashes(&p.staged.replaced_kinds)));
            }
            if p.staged.replace_all_clothing {
                out.push_str(&format!("{slot}\tstaged_replace_clothing\t1\n"));
            }
            if p.staged.replace_all_body {
                out.push_str(&format!("{slot}\tstaged_replace_body\t1\n"));
            }
        }
        out
    }

    /// Parses `profiles.txt`, ignoring comments, BOM, and malformed lines.
    pub fn parse(text: &str) -> Self {
        let mut store = Self::default();
        for raw in text.trim_start_matches('\u{FEFF}').lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut parts = line.splitn(3, '\t');
            let Some(slot_s) = parts.next() else { continue };
            let Some(key) = parts.next() else { continue };
            let val = parts.next().unwrap_or("").trim();
            let slot: usize = match slot_s.trim() {
                "0" => 0,
                "1" => 1,
                _ => continue,
            };
            let p = &mut store.leads[slot];
            match key.trim() {
                "body" => p.saved_body = parse_items(val),
                "staged_pending" => p.staged.pending = val == "1" || val.eq_ignore_ascii_case("true"),
                "staged_preset" if !val.is_empty() => p.staged.preset = Some(val.to_string()),
                "staged_full" => p.staged.full_items = Some(parse_items(val)),
                "staged_bh" => {
                    for tok in val.split(',') {
                        if let Some((kind, maybe_item)) = body_hair::parse_preset_token(tok) {
                            match maybe_item {
                                None => {
                                    p.staged.preset_body_hair.entry(kind).or_insert(body_hair::HairSlot::Removed);
                                }
                                Some(it) => match p.staged.preset_body_hair.entry(kind) {
                                    alloc::collections::btree_map::Entry::Vacant(e) => {
                                        e.insert(body_hair::HairSlot::Items(alloc::vec![it]));
                                    }
                                    alloc::collections::btree_map::Entry::Occupied(mut e) => match e.get_mut() {
                                        body_hair::HairSlot::Items(v) => {
                                            if !v.contains(&it) {
                                                v.push(it);
                                            }
                                        }
                                        slot => *slot = body_hair::HairSlot::Items(alloc::vec![it]),
                                    },
                                },
                            }
                        }
                    }
                }
                "staged_added" => p.staged.added = parse_items(val),
                "staged_removed" => p.staged.removed_hashes = parse_hashes(val),
                "staged_kinds" => p.staged.replaced_kinds = parse_hashes(val),
                "staged_replace_clothing" => p.staged.replace_all_clothing = val == "1" || val.eq_ignore_ascii_case("true"),
                "staged_replace_body" => p.staged.replace_all_body = val == "1" || val.eq_ignore_ascii_case("true"),
                _ => {}
            }
        }
        store
    }
}

fn fmt_items(items: &[Item]) -> String {
    let mut out = Vec::with_capacity(items.len());
    for i in items.iter().take(MAX_ITEMS) {
        if i.hash != 0 {
            out.push(format!("{:08X}:{:08X}", i.hash, i.variant));
        }
    }
    out.join(",")
}

fn parse_items(s: &str) -> Vec<Item> {
    let mut out = Vec::new();
    for pair in s.split(',') {
        if out.len() >= MAX_ITEMS {
            break;
        }
        let Some((h, v)) = pair.trim().split_once(':') else { continue };
        let Ok(hash) = u32::from_str_radix(h.trim(), 16) else { continue };
        let Ok(variant) = u32::from_str_radix(v.trim(), 16) else { continue };
        if hash != 0 && !out.iter().any(|e: &Item| e.hash == hash && e.variant == variant) {
            out.push(Item { hash, variant });
        }
    }
    out
}

fn fmt_hashes(hashes: &[u32]) -> String {
    let mut out = Vec::with_capacity(hashes.len());
    for &h in hashes.iter().take(MAX_HASHES) {
        if h != 0 {
            out.push(format!("{h:08X}"));
        }
    }
    out.join(",")
}

fn parse_hashes(s: &str) -> Vec<u32> {
    let mut out = Vec::new();
    for tok in s.split(',') {
        if out.len() >= MAX_HASHES {
            break;
        }
        if let Ok(h) = u32::from_str_radix(tok.trim(), 16) {
            if h != 0 && !out.contains(&h) {
                out.push(h);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn it(hash: u32, variant: u32) -> Item {
        Item { hash, variant }
    }

    #[test]
    fn target_character_and_preset_mode_cycle_and_parse() {
        assert_eq!(TargetCharacter::CurrentPlayer.next(), TargetCharacter::Jason);
        assert_eq!(TargetCharacter::Jason.next(), TargetCharacter::Lucia);
        assert_eq!(TargetCharacter::Lucia.next(), TargetCharacter::CurrentPlayer);

        assert_eq!(PresetMode::Full.next(), PresetMode::ClothingOnly);
        assert_eq!(PresetMode::ClothingOnly.next(), PresetMode::BodyOnly);
        assert_eq!(PresetMode::BodyOnly.next(), PresetMode::Off);
        assert_eq!(PresetMode::Off.next(), PresetMode::Full);

        assert_eq!(PresetMode::parse_key("full"), Some(PresetMode::Full));
        assert_eq!(PresetMode::parse_key("clothing_only"), Some(PresetMode::ClothingOnly));
        assert_eq!(PresetMode::parse_key("body_only"), Some(PresetMode::BodyOnly));
        assert_eq!(PresetMode::parse_key("off"), Some(PresetMode::Off));
        // Legacy bool compatibility
        assert_eq!(PresetMode::parse_key("true"), Some(PresetMode::ClothingOnly));
        assert_eq!(PresetMode::parse_key("false"), Some(PresetMode::Full));
    }

    #[test]
    fn offline_staged_edits_apply_incrementally_onto_live_protagonist() {
        const KIND_MORPH: u32 = 0xE52A_2D00;
        const KIND_GENITAL_HAIR: u32 = 0x8C8F_5410;
        let kind_of = |h: u32| match h {
            0x2001 | 0x2002 => Some(KIND_MORPH),
            0x3001 | 0x3002 => Some(KIND_GENITAL_HAIR),
            _ => None,
        };
        let is_identity = |h: u32| h >= 0x2000;

        let mut staged = StagedEdits::default();
        // While Lucia is offline, user equips jacket 0x1002, swaps morph 0x2002, removes shirt 0x1001.
        staged.stage_add(it(0x1002, 5), None, &[]);
        staged.stage_add(it(0x2002, 1), Some(KIND_MORPH), &[]);
        staged.stage_remove(0x1001);

        // When Lucia spawns, she wears shirt 0x1001, pants 0x1009, old morph 0x2001, genital hair 0x3001.
        let live = vec![it(0x1001, 0), it(0x1009, 2), it(0x2001, 0), it(0x3001, 4)];
        let applied = staged.apply_onto(&live, kind_of, is_identity, &[]);
        assert!(!applied.iter().any(|i| i.hash == 0x1001), "staged removal applied");
        assert!(applied.contains(&it(0x1009, 2)), "untouched pants preserved");
        assert!(applied.contains(&it(0x1002, 5)), "staged jacket added");
        assert!(!applied.iter().any(|i| i.hash == 0x2001), "old morph replaced");
        assert!(applied.contains(&it(0x2002, 1)), "new morph added");
        assert!(applied.contains(&it(0x3001, 4)), "untouched hair preserved");
    }

    #[test]
    fn offline_staged_body_only_preset_preserves_live_wardrobe_clothes() {
        let is_identity = |h: u32| h >= 0x2000;
        let kind_of = |h: u32| match h {
            0x3001 => Some(0x8C8F_5410),
            _ => None,
        };

        let mut bh = BodyHairMap::new();
        bh.insert(0x8C8F_5410, body_hair::HairSlot::Removed);

        let mut staged = StagedEdits::default();
        staged.stage_body_preset(vec![it(0x2005, 0), it(0x2006, 3)], bh, Some("MyBody".into()));

        // Lucia spawns wearing new regular-wardrobe clothes 0x1050 + 0x1051 and old body 0x2001 + hair 0x3001.
        let live = vec![it(0x1050, 2), it(0x1051, 1), it(0x2001, 0), it(0x3001, 0)];
        let applied = staged.apply_onto(&live, kind_of, is_identity, &[]);
        assert!(applied.contains(&it(0x1050, 2)), "regular wardrobe top preserved");
        assert!(applied.contains(&it(0x1051, 1)), "regular wardrobe bottom preserved");
        assert!(applied.contains(&it(0x2005, 0)), "staged body part applied");
        assert!(applied.contains(&it(0x2006, 3)), "staged morph applied");
        assert!(!applied.iter().any(|i| i.hash == 0x2001), "old body part replaced");
        assert!(!applied.iter().any(|i| i.hash == 0x3001), "explicitly removed genital hair stripped");
    }

    #[test]
    fn profile_store_round_trip_and_corruption_tolerance() {
        let mut store = ProfileStore::default();
        let is_identity = |h: u32| h >= 0x2000;
        assert!(store.update_saved_body(0, &[it(0x1001, 0), it(0x2001, 3), it(0x2002, 4)], is_identity));
        store.leads[1].staged.stage_add(it(0x1010, 7), None, &[]);
        store.leads[1].staged.stage_add(it(0x2020, 1), Some(0xE52A_2D00), &[]);
        store.leads[1].staged.stage_remove(0x1005);
        store.leads[1].staged.preset_body_hair.insert(0x8C8F_5410, body_hair::HairSlot::Removed);

        let text = format!("\u{FEFF}# noise\nBAD\n9\tbody\t1:2\n{}", store.format());
        let parsed = ProfileStore::parse(&text);
        assert_eq!(parsed.leads[0].saved_body, store.leads[0].saved_body);
        assert_eq!(parsed.leads[1].staged, store.leads[1].staged);
        assert!(parsed.has_any_pending());
        assert!(parsed.has_any_saved_body());
    }
}
