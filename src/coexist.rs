//! Coexistence with other mods that dress or rebuild the same character (CharEdit, and any mod
//! that adds its own skeleton parts to the player).
//!
//! Why (bobinson's CharEdit crash, beta.69 on VODKA): the game stopped on its own fatal check
//! (`int3`) in the function that merges a dressed body's skeleton parts into the ped's skeleton:
//! right after the merge it compares the skeleton's total bone count (`skel + 0x1D4`, the field
//! `height.rs` already reads as `total_bones`) with `0x475` (1141) and breaks if it is reached.
//! CharEdit's log shows its helper rig taking Lucia's skeleton to 1100 bones (868 + 232), and
//! 96 ms after CharEdit put on a whole look from another rig, our background "Body Only" restore
//! re-dressed her and took the skeleton from 1 part / 596 bones to 7 parts / 812 bones; CharEdit's
//! next build on that ped is the one that hit the limit. So we:
//! - never re-dress the character automatically while CharEdit (or a mod whose rig pushes the
//!   skeleton past [`RIG_EDITOR_BONES`]) is active: that mod owns the look, and two mods
//!   re-dressing the same ped in turn is what pushed the bone count up;
//! - never start an automatic restore while the skeleton is within [`BONE_HEADROOM`] of the limit;
//! - wait until the worn list has stayed the same for [`SETTLE_MS`] before any automatic restore,
//!   so we never write into an outfit another mod (or the game) is still building.
//!
//! Changes made from the menu are not affected.

/// The game's limit on a ped skeleton's total bone count (`cmp dword [skel + 0x1D4], 0x475` then
/// `int3`, in the skeleton-part merge called for every outfit build, GTA VI 1.0.2.1).
pub const GAME_SKELETON_BONE_CAP: i32 = 0x475;

/// Automatic restores are skipped while the skeleton has fewer than this many bones left.
pub const BONE_HEADROOM: i32 = 150;

/// A skeleton this large has been seen only with a mod that adds its own rig (CharEdit's helper
/// piece: 1100). The game's own Lucia with every body piece stayed at or below 892 bones.
pub const RIG_EDITOR_BONES: i32 = 1000;

/// How long the worn list must stay unchanged before an automatic restore may run.
pub const SETTLE_MS: u64 = 3_000;

/// How often the loaded-module list is checked for CharEdit.
const MODULE_RECHECK_MS: u64 = 10_000;

/// Set while automatic restores are paused (a [`Hold`], or Preset & persist mode Off).
static AUTO_RESTORES_PAUSED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
/// Set ONLY while a real [`Hold`] is active (CharEdit, big external rig >= 1000 bones, or bone
/// budget near 1141). Kept separate from `PresetMode::Off` so the `req_add` shave guard
/// (`persist_body_hair`) continues protecting shaved body/genital hair even when `PresetMode::Off`.
static RIG_HOLD_ACTIVE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

pub fn set_auto_restores_paused(paused: bool) {
    AUTO_RESTORES_PAUSED.store(paused, core::sync::atomic::Ordering::Release);
}

/// Whether automatic restores are paused (see [`set_auto_restores_paused`]).
#[allow(dead_code)]
pub fn auto_restores_paused() -> bool {
    AUTO_RESTORES_PAUSED.load(core::sync::atomic::Ordering::Acquire)
}

pub fn set_rig_hold_active(held: bool) {
    RIG_HOLD_ACTIVE.store(held, core::sync::atomic::Ordering::Release);
}

/// Whether a real [`Hold`] (CharEdit / big rig / bone budget) is active right now.
pub fn rig_hold_active() -> bool {
    RIG_HOLD_ACTIVE.load(core::sync::atomic::Ordering::Acquire)
}

/// Why automatic restores are held back right now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    /// CharEdit is loaded: it owns the character's look.
    CharEdit,
    /// Another mod's rig has pushed this skeleton past [`RIG_EDITOR_BONES`].
    RigMod(i32),
    /// The skeleton is too close to the game's bone limit for another build.
    BoneBudget(i32),
}

impl Hold {
    pub fn describe(self) -> alloc::string::String {
        match self {
            Hold::CharEdit => alloc::string::String::from(
                "CharEdit is loaded, so automatic restores (Body Only profile, pinned preset, body hair, anchor, fallback outfit) are paused and CharEdit keeps the look; changes from the menu still work",
            ),
            Hold::RigMod(b) => alloc::format!(
                "another mod's rig took this skeleton to {b} bones (the game stops at {GAME_SKELETON_BONE_CAP}), so automatic restores are paused; changes from the menu still work"
            ),
            Hold::BoneBudget(b) => alloc::format!(
                "the skeleton has {b} of the game's {GAME_SKELETON_BONE_CAP} bones, so an automatic restore was skipped"
            ),
        }
    }
}

#[derive(Default)]
pub struct Coexist {
    charedit: bool,
    checked_ms: u64,
    bones_high: i32,
    bones_now: Option<i32>,
    settle: [Option<(u64, u64)>; 2],
    logged: Option<Hold>,
}

impl Coexist {
    /// Refreshes CharEdit detection (every 10 s) and the player skeleton's bone count.
    pub fn refresh(&mut self, now_ms: u64, player_ped: usize) {
        if self.checked_ms == 0 || now_ms.saturating_sub(self.checked_ms) >= MODULE_RECHECK_MS {
            self.checked_ms = now_ms.max(1);
            self.charedit = crate::height::is_charedit_present();
        }
        self.bones_now = crate::height::skeleton_total_bones(player_ped);
        if let Some(b) = self.bones_now {
            self.bones_high = self.bones_high.max(b);
        }
    }

    #[cfg(test)]
    pub fn note_bones(&mut self, bones: Option<i32>, charedit: bool) {
        self.charedit = charedit;
        self.bones_now = bones;
        if let Some(b) = bones {
            self.bones_high = self.bones_high.max(b);
        }
    }

    /// Whether automatic restores must not run now, and why.
    pub fn hold(&self) -> Option<Hold> {
        if self.charedit {
            return Some(Hold::CharEdit);
        }
        if self.bones_high >= RIG_EDITOR_BONES {
            return Some(Hold::RigMod(self.bones_high));
        }
        match self.bones_now {
            Some(b) if b >= GAME_SKELETON_BONE_CAP - BONE_HEADROOM => Some(Hold::BoneBudget(b)),
            _ => None,
        }
    }

    /// Returns `Some(hold)` the first time a given hold applies (for one log line), else `None`.
    pub fn first_report(&mut self) -> Option<Hold> {
        let h = self.hold();
        let kind = |h: Option<Hold>| h.map(|h| core::mem::discriminant(&h));
        if h.is_some() && kind(h) != kind(self.logged) {
            self.logged = h;
            return h;
        }
        if h.is_none() {
            self.logged = None;
        }
        None
    }

    /// `true` once worn-list fingerprint `fp` of ped `idx` (`0` player, `1` partner) has stayed
    /// unchanged for [`SETTLE_MS`].
    pub fn settled(&mut self, idx: usize, fp: u64, now_ms: u64) -> bool {
        let Some(slot) = self.settle.get_mut(idx) else {
            return true;
        };
        match *slot {
            Some((seen, since)) if seen == fp => now_ms.saturating_sub(since) >= SETTLE_MS,
            _ => {
                *slot = Some((fp, now_ms));
                false
            }
        }
    }

    pub fn reset_settle(&mut self) {
        self.settle = [None, None];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn charedit_holds_restores() {
        let mut c = Coexist::default();
        c.note_bones(Some(596), true);
        assert_eq!(c.hold(), Some(Hold::CharEdit));
    }

    #[test]
    fn big_rig_holds_restores_even_after_it_is_removed() {
        let mut c = Coexist::default();
        c.note_bones(Some(1100), false);
        assert_eq!(c.hold(), Some(Hold::RigMod(1100)));
        c.note_bones(Some(812), false);
        assert_eq!(c.hold(), Some(Hold::RigMod(1100)));
    }

    #[test]
    fn vanilla_bodies_are_not_held() {
        let mut c = Coexist::default();
        for b in [596, 660, 743, 868, 892] {
            c.note_bones(Some(b), false);
            assert_eq!(c.hold(), None, "{b}");
        }
    }

    #[test]
    fn near_the_limit_is_held() {
        let mut c = Coexist { bones_high: 0, ..Default::default() };
        c.bones_now = Some(GAME_SKELETON_BONE_CAP - BONE_HEADROOM);
        assert!(matches!(c.hold(), Some(Hold::BoneBudget(_))));
    }

    #[test]
    fn settle_waits_for_a_stable_list() {
        let mut c = Coexist::default();
        assert!(!c.settled(0, 7, 1_000));
        assert!(!c.settled(0, 7, 3_999));
        assert!(c.settled(0, 7, 4_000));
        assert!(!c.settled(0, 8, 4_100));
        assert!(c.settled(0, 8, 7_100));
        assert!(!c.settled(1, 8, 7_100));
    }

    #[test]
    fn first_report_logs_once_per_reason() {
        let mut c = Coexist::default();
        c.note_bones(Some(600), true);
        assert_eq!(c.first_report(), Some(Hold::CharEdit));
        assert_eq!(c.first_report(), None);
    }
}
