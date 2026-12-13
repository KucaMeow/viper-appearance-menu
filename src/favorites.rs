//! Per-character favorited appearance parts (`mods/viper_appearance_menu/favorites.txt`) and
//! conflict-free edge-triggered favorite toggling (`Tab` on keyboard, `Y` / `Triangle` on Xbox &
//! DualSense controllers).

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use viper::Key;
use viper_rt::keys::{self, KeyState, KeyTable};

/// Stored in `mods/viper_appearance_menu/favorites.txt`.
pub const FILE: &str = "favorites.txt";
/// Maximum starred parts kept per character model hash (guards against runaway/corrupt files).
pub const MAX_PER_MODEL: usize = 512;
/// Maximum distinct character models tracked in `favorites.txt`.
pub const MAX_MODELS: usize = 64;

/// GameInput `GameInputGamepadY` bit (`Y` on Xbox, `Triangle` on DualSense).
const GAMEINPUT_Y: u32 = 0x0020;
/// Game pad-device button bit index for `Y` / `Triangle` (`PAD_DEVICE_BUTTON_BITS`: `(4, 0x0020)`).
#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
const PAD_DEVICE_Y_BIT: u32 = 1 << 4;

/// A single starred appearance piece and the style/variant selected when it was starred.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Favorite {
    pub hash: u32,
    pub variant: u32,
}

/// Outcome of toggling a part's favorite state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToggleResult {
    Added,
    Removed,
    CapacityFull,
}

/// Per-character favorite pieces, keyed by ped model hash (e.g. Jason vs Lucia vs NPCs).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Favorites {
    by_model: BTreeMap<u64, Vec<Favorite>>,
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

impl Favorites {
    /// Parses `favorites.txt` (`MODEL_HEX|PIECE_HEX:VARIANT_HEX` per line).
    /// Blank lines, `#` comments, UTF-8 BOM, and corrupted lines are handled gracefully.
    pub fn parse(text: &str) -> Self {
        let mut out = Self::default();
        for raw in text.trim_start_matches('\u{FEFF}').lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((model_s, piece_s)) = line.split_once('|') else { continue };
            let Some(model) = parse_u64_hex(model_s).filter(|&m| m != 0) else { continue };
            let (hash_s, var_s) = match piece_s.split_once(':') {
                Some((h, v)) => (h, Some(v)),
                None => (piece_s, None),
            };
            let Some(hash) = parse_u32_hex(hash_s).filter(|&h| h != 0) else { continue };
            let variant = match var_s {
                Some(v) => match parse_u32_hex(v) {
                    Some(val) => val,
                    None => continue,
                },
                None => 0,
            };
            let _ = out.add(model, hash, variant);
        }
        out
    }

    /// Formats all favorites deterministically for `favorites.txt`.
    pub fn format(&self) -> String {
        let mut out = String::from("# Appearance Menu favorites (model|piece:variant)\n");
        for (&model, list) in &self.by_model {
            for f in list {
                out += &format!("{model:016X}|{:08X}:{:08X}\n", f.hash, f.variant);
            }
        }
        out
    }

    /// Adds `(hash, variant)` under `model`, deduplicating by `hash` and enforcing capacity bounds.
    /// Returns `true` if newly inserted, `false` if already present or rejected by bounds/zero IDs.
    pub fn add(&mut self, model: u64, hash: u32, variant: u32) -> bool {
        if model == 0 || hash == 0 {
            return false;
        }
        if let Some(list) = self.by_model.get(&model) {
            if list.iter().any(|f| f.hash == hash) || list.len() >= MAX_PER_MODEL {
                return false;
            }
        } else if self.by_model.len() >= MAX_MODELS {
            return false;
        }
        self.by_model.entry(model).or_default().push(Favorite { hash, variant });
        true
    }

    /// Removes `hash` from `model`'s favorites. Returns `true` if it was present.
    pub fn remove(&mut self, model: u64, hash: u32) -> bool {
        let Some(list) = self.by_model.get_mut(&model) else { return false };
        let Some(pos) = list.iter().position(|f| f.hash == hash) else { return false };
        list.remove(pos);
        if list.is_empty() {
            self.by_model.remove(&model);
        }
        true
    }

    /// Toggles `hash` for `model`. Removing always succeeds; adding enforces deduplication and bounds.
    pub fn toggle(&mut self, model: u64, hash: u32, variant: u32) -> ToggleResult {
        if self.remove(model, hash) {
            return ToggleResult::Removed;
        }
        if self.add(model, hash, variant) {
            ToggleResult::Added
        } else {
            ToggleResult::CapacityFull
        }
    }

    /// Removes every favorite for `model` only; returns how many were cleared.
    pub fn clear_model(&mut self, model: u64) -> usize {
        self.by_model.remove(&model).map_or(0, |v| v.len())
    }

    pub fn is_favorite(&self, model: u64, hash: u32) -> bool {
        self.by_model.get(&model).is_some_and(|list| list.iter().any(|f| f.hash == hash))
    }

    /// Saved style/variant hash for a favorited piece, if any.
    pub fn variant(&self, model: u64, hash: u32) -> Option<u32> {
        self.by_model.get(&model)?.iter().find(|f| f.hash == hash).map(|f| f.variant)
    }

    pub fn list(&self, model: u64) -> &[Favorite] {
        self.by_model.get(&model).map_or(&[], Vec::as_slice)
    }

    pub fn count(&self, model: u64) -> usize {
        self.by_model.get(&model).map_or(0, Vec::len)
    }

    pub fn total_count(&self) -> usize {
        self.by_model.values().map(Vec::len).sum()
    }
}

/// Edge-triggered detector for the Favorite toggle (`Tab` on keyboard, `Y` / `Triangle` on Xbox &
/// DualSense controllers). Never repeats while held.
#[derive(Clone, Copy, Debug, Default)]
pub struct FavInput {
    down: bool,
}

impl FavInput {
    /// Latches the current button state so holding `Tab` or `Y` while entering a screen won't fire.
    pub fn sync(&mut self) {
        self.down = read_fav_button_down();
    }

    /// Returns `true` once on the rising edge when `Tab` or `Y` / `Triangle` is pressed.
    pub fn poll_pressed(&mut self) -> bool {
        self.update(read_fav_button_down())
    }

    fn update(&mut self, now_down: bool) -> bool {
        let pressed = now_down && !self.down;
        self.down = now_down;
        pressed
    }
}

fn keyboard_busy(table: &KeyTable) -> bool {
    (0x08u8..=0xFE).any(|vk| table.vk_down(vk))
}

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
fn game_device_y_down() -> bool {
    use viper_rt::layout::game as g;
    if !viper_rt::link::is_linked() {
        return false;
    }
    let vtable = viper_rt::link::game_addr(g::PAD_DEVICE_VTABLE);
    for i in 0..g::PAD_DEVICE_COUNT {
        let dev = viper_rt::link::game_addr(g::PAD_DEVICES) + i * g::PAD_DEVICE_STRIDE;
        // SAFETY: static pad-device array of the linked game image; verified by vtable match.
        unsafe {
            use core::ptr::read_volatile as rd;
            if rd(dev as *const usize) != vtable {
                continue;
            }
            if rd((dev + g::PAD_DEVICE_CONNECTED) as *const u8) != 1 {
                continue;
            }
            if rd((dev + g::PAD_DEVICE_BUTTONS) as *const u32) & PAD_DEVICE_Y_BIT != 0 {
                return true;
            }
        }
    }
    false
}

#[cfg(not(all(target_os = "windows", target_arch = "x86_64")))]
fn game_device_y_down() -> bool {
    false
}

/// Reads `Tab` (keyboard) and `Y` / `Triangle` (XInput, GameInput, and game `PAD_DEVICES` so both
/// Xbox and native DualSense controllers work while game controls are suppressed by the menu).
fn read_fav_button_down() -> bool {
    let table = keys::read_game_keyboard();
    if table.is_down(Key::Tab) {
        return true;
    }
    if viper_rt::win32::focused_window().is_some() {
        for user_index in 0..4u32 {
            if let Some(st) = viper_rt::win32::xinput_get_state(user_index) {
                if st.gamepad.buttons & viper_rt::pad::BTN_Y != 0 {
                    return true;
                }
            }
        }
    }
    if !keyboard_busy(&table) {
        if let Some(gi) = viper_rt::pad::read_gameinput() {
            if gi.buttons & GAMEINPUT_Y != 0 {
                return true;
            }
        }
        if game_device_y_down() {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    const JASON: u64 = 0xFBF1_DAE4_1545_B75D;
    const LUCIA: u64 = 0x6B13_B6B4_3F95_9856;

    #[test]
    fn add_remove_toggle_and_deduplication() {
        let mut favs = Favorites::default();
        assert!(!favs.is_favorite(JASON, 0x1111_2222));
        assert_eq!(favs.count(JASON), 0);

        assert_eq!(favs.toggle(JASON, 0x1111_2222, 0x44E2_1C90), ToggleResult::Added);
        assert!(favs.is_favorite(JASON, 0x1111_2222));
        assert_eq!(favs.variant(JASON, 0x1111_2222), Some(0x44E2_1C90));
        assert_eq!(favs.count(JASON), 1);

        // Adding the same piece again deduplicates rather than creating a second entry.
        assert!(!favs.add(JASON, 0x1111_2222, 0x9999_9999));
        assert_eq!(favs.count(JASON), 1);
        assert_eq!(favs.variant(JASON, 0x1111_2222), Some(0x44E2_1C90));

        // Toggling again removes it cleanly.
        assert_eq!(favs.toggle(JASON, 0x1111_2222, 0x44E2_1C90), ToggleResult::Removed);
        assert!(!favs.is_favorite(JASON, 0x1111_2222));
        assert_eq!(favs.count(JASON), 0);
        assert_eq!(favs.total_count(), 0);
    }

    #[test]
    fn per_character_scoping_keeps_jason_and_lucia_isolated() {
        let mut favs = Favorites::default();
        assert_eq!(favs.toggle(JASON, 0xAAAA_0001, 0x10), ToggleResult::Added);
        assert_eq!(favs.toggle(JASON, 0xAAAA_0002, 0x20), ToggleResult::Added);
        assert_eq!(favs.toggle(LUCIA, 0xBBBB_0001, 0x30), ToggleResult::Added);

        assert!(favs.is_favorite(JASON, 0xAAAA_0001));
        assert!(!favs.is_favorite(LUCIA, 0xAAAA_0001));
        assert!(favs.is_favorite(LUCIA, 0xBBBB_0001));
        assert!(!favs.is_favorite(JASON, 0xBBBB_0001));
        assert_eq!(favs.count(JASON), 2);
        assert_eq!(favs.count(LUCIA), 1);

        // Clearing Jason leaves Lucia untouched.
        assert_eq!(favs.clear_model(JASON), 2);
        assert_eq!(favs.count(JASON), 0);
        assert_eq!(favs.count(LUCIA), 1);
        assert!(favs.is_favorite(LUCIA, 0xBBBB_0001));
    }

    #[test]
    fn round_trip_serialization_and_bom_comments() {
        let mut favs = Favorites::default();
        favs.add(JASON, 0x0326_6A09, 0x44E2_1C90);
        favs.add(JASON, 0xA994_9B0E, 0);
        favs.add(LUCIA, 0x05F2_2A05, 0x1234_5678);

        let text = favs.format();
        let parsed = Favorites::parse(&text);
        assert_eq!(parsed, favs);

        // BOM + CRLF + comments + 0x prefixes + missing variant all parse cleanly.
        let messy = "\u{FEFF}# comment\r\n\r\n0xFBF1DAE41545B75D|0x03266A09:0x44E21C90\r\nFBF1DAE41545B75D|A9949B0E\r\n6B13B6B43F959856|05F22A05:12345678\r\n";
        assert_eq!(Favorites::parse(messy), favs);
    }

    #[test]
    fn corrupted_empty_and_zero_entries_handled_gracefully() {
        assert_eq!(Favorites::parse(""), Favorites::default());
        assert_eq!(Favorites::parse("   \n# only comments\n"), Favorites::default());

        let corrupt = "\
not_a_valid_line
|12345678:44E21C90
0000000000000000|12345678:44E21C90
FBF1DAE41545B75D|00000000:44E21C90
FBF1DAE41545B75D|ZZZZZZZZ:44E21C90
FBF1DAE41545B75D|12345678:NOTHEX
FBF1DAE41545B75D|123456789:44E21C90
FBF1DAE41545B75D|03266A09:44E21C90
FBF1DAE41545B75D|03266A09:99999999
";
        let parsed = Favorites::parse(corrupt);
        assert_eq!(parsed.total_count(), 1);
        assert_eq!(parsed.variant(JASON, 0x0326_6A09), Some(0x44E2_1C90));
    }

    #[test]
    fn capacity_bounds_enforced_per_model_and_across_models() {
        let mut favs = Favorites::default();
        for i in 1..=(MAX_PER_MODEL as u32) {
            assert_eq!(favs.toggle(JASON, i, 1), ToggleResult::Added);
        }
        assert_eq!(favs.count(JASON), MAX_PER_MODEL);
        // One more exceeds MAX_PER_MODEL cleanly.
        assert_eq!(favs.toggle(JASON, (MAX_PER_MODEL as u32) + 1, 1), ToggleResult::CapacityFull);
        assert_eq!(favs.count(JASON), MAX_PER_MODEL);
        // Removing an existing favorite still works at full capacity.
        assert_eq!(favs.toggle(JASON, 1, 1), ToggleResult::Removed);
        assert_eq!(favs.count(JASON), MAX_PER_MODEL - 1);

        // Enforce MAX_MODELS distinct models.
        let mut many = Favorites::default();
        for m in 1..=(MAX_MODELS as u64) {
            assert!(many.add(m, 0x100, 0x1));
        }
        assert!(!many.add((MAX_MODELS as u64) + 1, 0x100, 0x1));
        assert_eq!(many.toggle((MAX_MODELS as u64) + 1, 0x100, 0x1), ToggleResult::CapacityFull);
    }

    #[test]
    fn edge_trigger_does_not_repeat_while_held() {
        let mut inp = FavInput::default();
        assert!(!inp.update(false));
        assert!(inp.update(true));
        assert!(!inp.update(true));
        assert!(!inp.update(true));
        assert!(!inp.update(false));
        assert!(inp.update(true));
    }
}
