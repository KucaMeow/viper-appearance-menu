//! Native GTA VI (1.0.2.1) Safehouse Wardrobe Integration (`CAT_WARDROBE = 0xD1F7_F979`,
//! `NODE_WARDROBE = 0x8B4A_FEEF`, `CHAN_SHOP_MENU = 0x4CE0_2008`).
//!
//! Injects a native `"Appearance Menu"` tab (`0xA99E_3000`, completely disjoint from `bbc-mods`'s
//! `0xBEBE_xxxx` namespace) with **browsable category submenus** directly into Jason & Lucia's
//! safehouse wardrobe:
//!
//! `NODE_WARDROBE` -> `"Appearance Menu"` (`0xA99E_3000`) -> Categories (`0xA99E_3010..`) ->
//! individual browsable pieces, presets, favorites, NPC outfits, and tools (`0xA99E_3100..`).
//!
//! Hovering an item inside any submenu previews it LIVE on both `player_ped` and the onscreen
//! Safehouse Wardrobe preview/clone ped; pressing Select equips/commits it (or cycles color/style
//! variants on an already-worn multi-variant piece), and pressing Back returns cleanly to the
//! category list while restoring any uncommitted hover preview.
//!
//! Safety & True Coexistence (`bbc-mods` v0.7.27/v0.7.28 / `undress-wardrobe` / `vi_body` /
//! `Extended Shops`):
//! - Uses cross-DLL `E9 rel32` / `FF 25 abs64` hook chaining (`detour_or_chain`, zero Windows
//!   imports via `viper_rt::win32::api()`) on all 3 sites (`RVA_TEXT_LOOKUP`, `RVA_UI_PUSH_EVENT`,
//!   `RVA_CAT_SUBCATS`), so `"Appearance Menu"` coexists side-by-side with `bbc-mods`'s
//!   `"Body Studio"`, `"Mandy and Vicki"`, and `"Naked"` options with zero double-hook corruption.
//! - Splices ONLY `TXT_TAB_AM` (`0xA99E_3000`) into/out of `NODE_WARDROBE.kids` (never truncating
//!   tabs added by external mods) and re-syncs the live `AM_TAB_IDX` & `TOTAL_TABS` after chaining
//!   to `orig_cat_subcats(...)` so RB/LB tab wraparound works across all tabs.
//! - Never executes outfit/streaming natives inside UI hooks: `hook_ui_push_event` and
//!   `hook_cat_subcats` only post lock-free atomic commands drained on VIper's script thread.

use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use viper::appearance::Item;

/// Disjoint hash namespace (`0xA99E_3000..=0xA99E_37FF`) — never collides with `bbc-mods` (`0xBEBE_xxxx`).
pub const TXT_NAMESPACE_MASK: u32 = 0xFFFF_F800;
pub const TXT_TAB_AM: u32 = 0xA99E_3000;
pub const TXT_CAT_BASE: u32 = 0xA99E_3010;
pub const TXT_LEAF_BASE: u32 = 0xA99E_3100;

pub const MAX_CATS: usize = 16;
pub const MAX_LEAVES_PER_CAT: usize = 96;
const LABEL_SLOTS: usize = 0x700; // covers 0x000..=0x6FF (1 tab + 16 cats + 16*96=1536 leaves <= 0x800)
/// Bytes; a letter outside Latin takes two or three.
const LABEL_CAP: usize = 128;

/// Native `CatalogNode` (`0x38` bytes), verified against GTA VI 1.0.2.1 `0x143e9b500`.
#[repr(C)]
pub struct CatalogNode {
    pub hash: u32,
    pub meta: [u8; 13],
    pub _pad0: [u8; 7],
    pub kids: *mut *mut CatalogNode,
    pub num_kids: u16,
    pub cap_kids: u16,
    pub _pad1: u32,
    pub items: *mut u8,
    pub num_items: u16,
    pub cap_items: u16,
    pub _pad2: u32,
}

const _: () = assert!(core::mem::size_of::<CatalogNode>() == 0x38);
const _: () = assert!(((TXT_CAT_BASE + MAX_CATS as u32) & 0x7FF) <= (TXT_LEAF_BASE & 0x7FF));
const _: () =
    assert!(((TXT_LEAF_BASE & 0x7FF) as usize) + MAX_CATS * MAX_LEAVES_PER_CAT <= LABEL_SLOTS);
const _: () = assert!(LABEL_SLOTS <= 0x800);

/// Returns the custom `CTheText` / `CatalogNode` hash for category `cat_idx`.
#[inline]
pub const fn cat_hash(cat_idx: usize) -> u32 {
    TXT_CAT_BASE + cat_idx as u32
}

/// Decodes a category `CatalogNode` hash back to its `0..MAX_CATS` index.
#[inline]
pub const fn decode_cat_hash(hash: u32) -> Option<usize> {
    if hash >= TXT_CAT_BASE && hash < TXT_CAT_BASE + MAX_CATS as u32 {
        Some((hash - TXT_CAT_BASE) as usize)
    } else {
        None
    }
}

/// Returns the custom `CTheText` / `CatalogNode` hash for `(cat_idx, item_idx)`.
#[inline]
pub const fn leaf_hash(cat_idx: usize, item_idx: usize) -> u32 {
    TXT_LEAF_BASE + (cat_idx * MAX_LEAVES_PER_CAT + item_idx) as u32
}

/// Decodes a leaf `CatalogNode` / `CTheText` hash back to `(cat_idx, item_idx)`.
#[inline]
pub const fn decode_leaf_hash(hash: u32) -> Option<(usize, usize)> {
    if hash >= TXT_LEAF_BASE {
        let off = (hash - TXT_LEAF_BASE) as usize;
        let cat = off / MAX_LEAVES_PER_CAT;
        let idx = off % MAX_LEAVES_PER_CAT;
        if cat < MAX_CATS && idx < MAX_LEAVES_PER_CAT {
            return Some((cat, idx));
        }
    }
    None
}

#[inline]
const fn pack_idx(cat: u32, idx: u32) -> u32 {
    ((cat & 0xFFFF) << 16) | (idx & 0xFFFF)
}

#[inline]
const fn unpack_idx(packed: u32) -> (usize, usize) {
    (((packed >> 16) & 0xFFFF) as usize, (packed & 0xFFFF) as usize)
}

/// One browsable category submenu shown inside the native `"Appearance Menu"` wardrobe tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeCategory {
    pub label: String,
    pub entries: Vec<NativeEntry>,
}

/// What hovering or selecting a leaf entry inside a native `"Appearance Menu"` submenu does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NativeEntry {
    /// Equip a browsable catalog piece (hover previews live on the Wardrobe clone ped; Select
    /// commits it, or cycles its next color/style variant if already wearing that piece).
    Piece {
        label: String,
        piece_idx: usize,
        variant: u32,
    },
    /// Apply a saved file or launcher preset by path/name (hover previews live; Select commits).
    Preset {
        label: String,
        path: String,
        launcher_idx: Option<usize>,
    },
    /// Equip a single favorited clothing or non-CBBE body item (hover previews live; Select
    /// commits or cycles variants if already wearing that piece).
    FavoriteItem {
        label: String,
        item: Item,
    },
    /// Equip a curated NPC clothing set (hover previews live; Select commits).
    NpcSet {
        label: String,
        set_idx: usize,
    },
    /// Cycle the color/style variant of a specific currently worn clothing piece (Select only).
    CyclePieceVariant {
        label: String,
        hash: u32,
    },
    /// Strip all worn MetaPed `bodyshape*` morph pieces so external CBBE / `vi_body` presets
    /// never flash or fight old Appearance Menu body-shape morphs saved on the ped (Select only).
    ClearBodyShapeMorphs {
        label: String,
    },
    /// Shave / remove body & genital hair and persist `Removed` in `body_hair.txt` (Select only).
    ShaveBodyHair {
        label: String,
    },
    /// Restore the character's original outfit from before Appearance Menu edits (Select only).
    RestoreOriginal {
        label: String,
    },
    /// Native `Mat34V` ped height multiplier (`50..=200` = `0.50x..=2.00x`, `100` = Restore to Vanilla).
    /// Hover previews live on both `player_ped` and the Safehouse Wardrobe mirror ped; Select commits.
    HeightScale {
        label: String,
        scale_x100: u16,
    },
    /// Independent Head Size Scale (`25..=300` = `25%..=300%`, `100` = Restore to Vanilla).
    /// Hover previews live on both `player_ped` and the Safehouse Wardrobe mirror ped; Select commits.
    HeadScale {
        label: String,
        scale_x100: u16,
    },
    /// Bone-based Face Sculptor starter preset (`0` = Restore Face to Vanilla, `1..` = curated styles).
    /// Hover previews live on both `player_ped` and the Safehouse Wardrobe mirror ped; Select commits.
    FacePreset {
        label: String,
        preset_idx: usize,
    },
    /// Breast Jiggle Physics multiplier (`0..=250` = `0%..=250%`, `100` = Vanilla).
    /// Hover previews live on both `player_ped` and the Safehouse Wardrobe mirror ped; Select commits.
    BreastJiggle {
        label: String,
        scale_x100: u16,
    },
    /// Toggles `Reset scale during intimacy` (`yield_scale_in_intimacy`) live (Select only).
    ToggleYieldIntimacy {
        label: String,
    },
    /// Removes a specific currently worn clothing/accessory piece cleanly on Select (Select only).
    RemovePiece {
        label: String,
        hash: u32,
    },
    /// Strips all worn non-body clothing pieces cleanly on Select (Select only).
    StripAllClothing {
        label: String,
    },
}

impl NativeEntry {
    pub fn label(&self) -> &str {
        match self {
            Self::Piece { label, .. }
            | Self::Preset { label, .. }
            | Self::FavoriteItem { label, .. }
            | Self::NpcSet { label, .. }
            | Self::CyclePieceVariant { label, .. }
            | Self::ClearBodyShapeMorphs { label }
            | Self::ShaveBodyHair { label }
            | Self::RestoreOriginal { label }
            | Self::HeightScale { label, .. }
            | Self::HeadScale { label, .. }
            | Self::FacePreset { label, .. }
            | Self::BreastJiggle { label, .. }
            | Self::ToggleYieldIntimacy { label }
            | Self::RemovePiece { label, .. }
            | Self::StripAllClothing { label } => label,
        }
    }

    /// Returns `true` if hovering this leaf row triggers live 3D preview on the Wardrobe clone ped
    /// (`false` for destructive/cycle/toggle tool rows that only fire on explicit Select).
    pub fn preview_on_hover(&self) -> bool {
        matches!(
            self,
            Self::Piece { .. }
                | Self::Preset { .. }
                | Self::FavoriteItem { .. }
                | Self::NpcSet { .. }
                | Self::HeightScale { .. }
                | Self::HeadScale { .. }
                | Self::FacePreset { .. }
                | Self::BreastJiggle { .. }
        )
    }
}

/// Pending command posted by `hook_cat_subcats` / `hook_ui_push_event` and drained on the script thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PendingCommand {
    /// Player just entered the native Safehouse Wardrobe (sync categories + apply saved body/genital hair once).
    WardrobeOpened,
    /// Player just exited the native Safehouse Wardrobe (verify committed edits + saved hair stick).
    WardrobeExited,
    /// Player switched onto the `"Appearance Menu"` tab (or backed out of a leaf submenu to the AM
    /// Category list) — refreshes `Worn Pieces (Remove)` and `[Worn]` labels from the live ped outfit!
    EnteredAmTab,
    /// Hover preview of leaf `(cat, idx)` inside an open `"Appearance Menu"` category submenu.
    Preview { cat: usize, idx: usize },
    /// Explicit Select commit of leaf `(cat, idx)` inside an open `"Appearance Menu"` category submenu.
    Commit { cat: usize, idx: usize },
    /// Restore uncommitted hover preview when backing out of a submenu or switching tabs.
    RestorePreview,
}

/// Classification of the live bytes at a hook target before installing or chaining a detour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    /// Pristine stock GTA VI 1.0.2.1 prologue bytes.
    Fresh,
    /// Already hooked with a 5-byte `0xE9 <rel32>` jump (e.g. `bbc-mods`, `vi_body`, MinHook).
    ChainedE9(usize),
    /// Already hooked with a 14-byte `FF 25 00 00 00 00 <abs64>` jump.
    ChainedFf25(usize),
    /// Unknown or incompatible prologue bytes (refuse safely without patching).
    Mismatch,
}

const JMP_FF25_PREFIX: [u8; 6] = [0xFF, 0x25, 0x00, 0x00, 0x00, 0x00];

/// Classifies `cur` (live bytes read at `target`) against `expected` (stock PIC prologue).
pub fn classify_entry_bytes(cur: &[u8], expected: &[u8], target: usize) -> EntryKind {
    if cur.len() < expected.len() || expected.len() < 5 {
        return EntryKind::Mismatch;
    }
    if &cur[..expected.len()] == expected {
        return EntryKind::Fresh;
    }
    if cur[0] == 0xE9 {
        let rel = i32::from_le_bytes([cur[1], cur[2], cur[3], cur[4]]);
        let dest = target.wrapping_add(5).wrapping_add_signed(rel as isize);
        if (0x1_0000..=0x7FFF_FFFF_FFFF).contains(&dest) {
            return EntryKind::ChainedE9(dest);
        }
        return EntryKind::Mismatch;
    }
    if cur.len() >= 14 && cur[0..6] == JMP_FF25_PREFIX {
        let dest = u64::from_le_bytes([
            cur[6], cur[7], cur[8], cur[9], cur[10], cur[11], cur[12], cur[13],
        ]) as usize;
        if (0x1_0000..=0x7FFF_FFFF_FFFF).contains(&dest) {
            return EntryKind::ChainedFf25(dest);
        }
        return EntryKind::Mismatch;
    }
    EntryKind::Mismatch
}

/// Encodes a 5-byte `jmp rel32` (`0xE9`) from `from` to `to`, or `None` if out of `±2 GiB` range.
pub fn encode_e9(from: usize, to: usize) -> Option<[u8; 5]> {
    let next = from.checked_add(5)?;
    let disp = i32::try_from(to as i128 - next as i128).ok()?;
    let mut out = [0xE9u8; 5];
    out[1..5].copy_from_slice(&disp.to_le_bytes());
    Some(out)
}

/// Encodes a 14-byte `jmp qword ptr [rip + 0]` (`FF 25 00 00 00 00 <abs64>`) to `to`.
pub fn encode_ff25(to: usize) -> [u8; 14] {
    let mut out = [0u8; 14];
    out[0..6].copy_from_slice(&JMP_FF25_PREFIX);
    out[6..14].copy_from_slice(&(to as u64).to_le_bytes());
    out
}

static ENABLED: AtomicBool = AtomicBool::new(true);
static INSTALLED: AtomicBool = AtomicBool::new(false);
static CHAINED: AtomicBool = AtomicBool::new(false);
static EXTERNAL_MOD: AtomicBool = AtomicBool::new(false);

static CAT_COUNT: AtomicU32 = AtomicU32::new(0);
static CAT_LEAF_COUNTS: [AtomicU32; MAX_CATS] = [const { AtomicU32::new(0) }; MAX_CATS];
static CAT_NODE_PTRS: [AtomicUsize; MAX_CATS] = [const { AtomicUsize::new(0) }; MAX_CATS];

// Disjoint non-clobbering command channels so a trailing `EV_ITEM_FOCUSED` preview or `Back`
// restore can NEVER overwrite and drop an explicit `Commit`!
static WARDROBE_OPENED_PENDING: AtomicBool = AtomicBool::new(false);
static WARDROBE_EXITED_PENDING: AtomicBool = AtomicBool::new(false);
static AM_TAB_ENTERED_PENDING: AtomicBool = AtomicBool::new(false);
static LAST_OPEN_MS: AtomicU64 = AtomicU64::new(0);

static COMMIT_PENDING: AtomicBool = AtomicBool::new(false);
static COMMIT_IDX: AtomicU32 = AtomicU32::new(0);

static RESTORE_PENDING: AtomicBool = AtomicBool::new(false);
static RESTORE_AT_MS: AtomicU64 = AtomicU64::new(0);

static PREVIEW_PENDING: AtomicBool = AtomicBool::new(false);
static PREVIEW_IDX: AtomicU32 = AtomicU32::new(0);
static PREVIEW_AT_MS: AtomicU64 = AtomicU64::new(0);

// Wardrobe UI state tracked across `hook_cat_subcats`, `hook_ui_push_event`, and `hook_text_lookup`.
static IN_WARDROBE: AtomicBool = AtomicBool::new(false);
static ON_AM_TAB: AtomicBool = AtomicBool::new(false);
static ACTIVE_CAT: AtomicU32 = AtomicU32::new(u32::MAX);
static PENDING_DRILL_CAT: AtomicU32 = AtomicU32::new(u32::MAX);
static LAST_CLOSED_CAT: AtomicU32 = AtomicU32::new(u32::MAX);
static TAB_BAR_VISIBLE: AtomicBool = AtomicBool::new(true);
static PREVIEW_DIRTY: AtomicBool = AtomicBool::new(false);
static FOCUSED_IDX: AtomicU32 = AtomicU32::new(0);
static CUR_TAB: AtomicU32 = AtomicU32::new(u32::MAX);
static AM_TAB_IDX: AtomicU32 = AtomicU32::new(u32::MAX);
static TOTAL_TABS: AtomicU32 = AtomicU32::new(0);
static WARDROBE_NODE_PTR: AtomicUsize = AtomicUsize::new(0);
static AM_TAB_NODE_PTR: AtomicUsize = AtomicUsize::new(0);
static TREE_INJECTED: AtomicBool = AtomicBool::new(false);
static LAST_TAB_SWITCH_MS: AtomicU64 = AtomicU64::new(0);
static LAST_SELECT_MS: AtomicU64 = AtomicU64::new(0);
static LAST_ANY_SELECT_MS: AtomicU64 = AtomicU64::new(0);
static LAST_CAT_SELECT_MS: AtomicU64 = AtomicU64::new(0);
static LAST_BACK_MS: AtomicU64 = AtomicU64::new(0);
static ENTERED_CAT_AT_MS: AtomicU64 = AtomicU64::new(0);
// Scaleform live text-render ground truth (self-heals `ON_AM_TAB` / `ACTIVE_CAT` across cached
// submenus, external mod tab shifts, and save reloads).
static LAST_LEAF_RENDER_CAT: AtomicU32 = AtomicU32::new(u32::MAX);
static LAST_LEAF_RENDER_MS: AtomicU64 = AtomicU64::new(0);
static LAST_LEAF_RENDER_HASH: AtomicU32 = AtomicU32::new(0);
static LAST_CAT_RENDER_HASH: AtomicU32 = AtomicU32::new(0);
static LAST_CAT_RENDER_MS: AtomicU64 = AtomicU64::new(0);
static CAT_BURST_COUNT: AtomicU32 = AtomicU32::new(0);
static CAT_BURST_START_MS: AtomicU64 = AtomicU64::new(0);
/// Set whenever the user presses Select inside a NON-Appearance-Menu Safehouse Wardrobe tab
/// (`Outfits -> Naked`, `Mandy and Vicki`, vanilla tabs, `Body Studio`) so Appearance Menu clears
/// any earlier `native_committed` snapshot and NEVER overwrites their later external Wardrobe choice
/// when exiting the Safehouse Wardrobe!
static EXTERNAL_WARDROBE_COMMIT: AtomicBool = AtomicBool::new(false);

/// Returns `true` once if the user committed an outfit/piece in a non-AM Wardrobe tab since last check.
pub fn take_external_commit() -> bool {
    EXTERNAL_WARDROBE_COMMIT.swap(false, Ordering::AcqRel)
}

/// When `true` (Lucia's `KIND_BODY_HAIR` is persisted as `Removed`, `persist_body_hair` is On,
/// When `SHAVE_BLOCK_FR1_PUBIC` or `SHAVE_BLOCK_MR1_GENITAL` is armed (`persist_body_hair = true`
/// and Lucia/Jason have shaved pubic/genital hair persisted in `body_hair.txt`), `hook_req_add`
/// (`0x141D8E120`) cleanly skips re-adding `ITEM_FR1_PUBIC_HAIR` (`0x1058_A252`) or
/// `ITEM_MR1_GENITAL_HAIR` (`0x7697_8833`), preventing `bbc-mods` (`wardrobe_naked` / `undress` /
/// `intimacy`), GTA VI's Wardrobe mirror clone builder, and other mods from re-applying shaved
/// genital hair onto either the active player OR the partner NPC during scenes.
pub const ITEM_FR1_PUBIC_HAIR: u32 = 0x1058_A252;
pub const ITEM_MR1_GENITAL_HAIR: u32 = 0x7697_8833;
static SHAVE_BLOCK_FR1_PUBIC: AtomicBool = AtomicBool::new(false);
static SHAVE_BLOCK_MR1_GENITAL: AtomicBool = AtomicBool::new(false);
static PLAYER_IS_LUCIA: AtomicBool = AtomicBool::new(true);
static REQ_ADD_INSTALLED: AtomicBool = AtomicBool::new(false);
static REQ_ADD_BLOCKED_COUNT: AtomicU32 = AtomicU32::new(0);

/// Enables or disables `RVA_REQ_ADD` filtering of Lucia's default pubic hair (`0x1058_A252`).
pub fn set_shave_block_fr1_pubic(block: bool) {
    SHAVE_BLOCK_FR1_PUBIC.store(block, Ordering::Release);
}

/// Enables or disables `RVA_REQ_ADD` filtering of Jason's default genital hair (`0x7697_8833`).
pub fn set_shave_block_mr1_genital(block: bool) {
    SHAVE_BLOCK_MR1_GENITAL.store(block, Ordering::Release);
}

/// Tracks whether the active player is currently on Lucia's model.
pub fn set_player_is_lucia(is_lucia: bool) {
    PLAYER_IS_LUCIA.store(is_lucia, Ordering::Release);
}

/// Pure helper deciding whether `req_add` should drop `piece_hash`.
///
/// Only yields for a real `coexist::Hold` (CharEdit / big rig / bone cap), NOT `PresetMode::Off`,
/// and never gates `ITEM_FR1_PUBIC_HAIR` / `ITEM_MR1_GENITAL_HAIR` on `PLAYER_IS_LUCIA` so both
/// protagonists stay shaved whether they are the active player OR the partner NPC in a scene.
#[inline]
pub fn should_block_req_add(piece_hash: u32) -> bool {
    if crate::coexist::rig_hold_active() {
        return false;
    }
    (piece_hash == ITEM_FR1_PUBIC_HAIR && SHAVE_BLOCK_FR1_PUBIC.load(Ordering::Acquire))
        || (piece_hash == ITEM_MR1_GENITAL_HAIR && SHAVE_BLOCK_MR1_GENITAL.load(Ordering::Acquire))
}

/// Clears transient Safehouse Wardrobe session/navigation state (called on save reloads, character
/// switches, and Wardrobe close) while preserving the injected `CatalogNode` tree and labels.
pub fn reset_session_state() {
    IN_WARDROBE.store(false, Ordering::Release);
    ON_AM_TAB.store(false, Ordering::Release);
    ACTIVE_CAT.store(u32::MAX, Ordering::Release);
    PENDING_DRILL_CAT.store(u32::MAX, Ordering::Release);
    LAST_CLOSED_CAT.store(u32::MAX, Ordering::Release);
    TAB_BAR_VISIBLE.store(true, Ordering::Release);
    PREVIEW_DIRTY.store(false, Ordering::Release);
    FOCUSED_IDX.store(0, Ordering::Release);
    CUR_TAB.store(u32::MAX, Ordering::Release);
    LAST_TAB_SWITCH_MS.store(0, Ordering::Release);
    LAST_SELECT_MS.store(0, Ordering::Release);
    LAST_ANY_SELECT_MS.store(0, Ordering::Release);
    LAST_CAT_SELECT_MS.store(0, Ordering::Release);
    LAST_BACK_MS.store(0, Ordering::Release);
    ENTERED_CAT_AT_MS.store(0, Ordering::Release);
    LAST_LEAF_RENDER_CAT.store(u32::MAX, Ordering::Release);
    LAST_LEAF_RENDER_MS.store(0, Ordering::Release);
    LAST_LEAF_RENDER_HASH.store(0, Ordering::Release);
    LAST_CAT_RENDER_HASH.store(0, Ordering::Release);
    LAST_CAT_RENDER_MS.store(0, Ordering::Release);
    CAT_BURST_COUNT.store(0, Ordering::Release);
    CAT_BURST_START_MS.store(0, Ordering::Release);
    EXTERNAL_WARDROBE_COMMIT.store(false, Ordering::Release);
    AM_TAB_ENTERED_PENDING.store(false, Ordering::Release);
    PREVIEW_PENDING.store(false, Ordering::Release);
    RESTORE_PENDING.store(false, Ordering::Release);
}

// Static UTF-8 null-terminated label table served lock-free by `hook_text_lookup` (.bss, 0 bytes on disk).
static mut LABEL_BUF: [[u8; LABEL_CAP]; LABEL_SLOTS] = [[0u8; LABEL_CAP]; LABEL_SLOTS];
static LABEL_READY: [AtomicBool; LABEL_SLOTS] = [const { AtomicBool::new(false) }; LABEL_SLOTS];

/// Returns `true` if our native safehouse wardrobe hooks are installed (fresh OR chained).
pub fn is_installed() -> bool {
    INSTALLED.load(Ordering::Acquire)
}

/// Returns `true` if our native wardrobe hooks chained cleanly alongside an external wardrobe mod.
pub fn is_chained() -> bool {
    CHAINED.load(Ordering::Acquire)
}

/// Returns `true` if an external wardrobe/shop mod (`bbc-mods` / `Extended Shops`) was detected.
pub fn external_wardrobe_detected() -> bool {
    EXTERNAL_MOD.load(Ordering::Acquire)
}

/// Returns `true` if the player is currently inside GTA VI's native Safehouse Wardrobe.
/// Used by `persist_tick` so background outfit/hair restores never fire while browsing the
/// Wardrobe or `bbc-mods` / `vi_body` Body Studio.
pub fn is_in_wardrobe() -> bool {
    IN_WARDROBE.load(Ordering::Acquire) || crate::height::is_shop_menu_active()
}

/// Returns `true` if there is any pending Wardrobe event/command waiting for the script thread.
pub fn has_pending() -> bool {
    WARDROBE_OPENED_PENDING.load(Ordering::Acquire)
        || WARDROBE_EXITED_PENDING.load(Ordering::Acquire)
        || AM_TAB_ENTERED_PENDING.load(Ordering::Acquire)
        || COMMIT_PENDING.load(Ordering::Acquire)
        || RESTORE_PENDING.load(Ordering::Acquire)
        || PREVIEW_PENDING.load(Ordering::Acquire)
}

/// Updates whether the injected `"Appearance Menu"` tab is shown in the safehouse wardrobe.
pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Release);
    if !on {
        ON_AM_TAB.store(false, Ordering::Release);
        ACTIVE_CAT.store(u32::MAX, Ordering::Release);
        PREVIEW_DIRTY.store(false, Ordering::Release);
        set_tab_visibility(false);
    } else if TREE_INJECTED.load(Ordering::Acquire) && CAT_COUNT.load(Ordering::Acquire) > 0 {
        set_tab_visibility(true);
    }
}

/// Writes a null-terminated UTF-8 string into our static label buffer for `hash` (`0xA99E_3xxx`).
pub fn set_label(hash: u32, text: &str) {
    if (hash & TXT_NAMESPACE_MASK) != TXT_TAB_AM {
        return;
    }
    let slot = (hash & 0x7FF) as usize;
    if slot >= LABEL_SLOTS {
        return;
    }
    let text = crate::lang::tr(text);
    let mut end = text.len().min(LABEL_CAP - 1);
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    LABEL_READY[slot].store(false, Ordering::Release);
    // SAFETY: written only on the VIper script thread while `LABEL_READY[slot]` is false.
    unsafe {
        let dst = &mut (*core::ptr::addr_of_mut!(LABEL_BUF))[slot];
        dst.fill(0);
        for (i, &b) in text.as_bytes()[..end].iter().enumerate() {
            dst[i] = if b == 0 { b' ' } else { b };
        }
        dst[end] = 0;
    }
    LABEL_READY[slot].store(true, Ordering::Release);
}

/// Syncs the dynamic 2-level category -> leaf tree shown inside the native `"Appearance Menu"` tab.
pub fn sync_categories(categories: &[NativeCategory]) {
    set_label(TXT_TAB_AM, "Appearance Menu");
    let cat_n = categories.len().min(MAX_CATS);
    let mut total_leaves = 0usize;
    for (ci, cat) in categories.iter().take(cat_n).enumerate() {
        set_label(cat_hash(ci), &cat.label);
        let leaf_n = cat.entries.len().min(MAX_LEAVES_PER_CAT);
        for (li, entry) in cat.entries.iter().take(leaf_n).enumerate() {
            set_label(leaf_hash(ci, li), entry.label());
        }
        total_leaves += leaf_n;
        CAT_LEAF_COUNTS[ci].store(leaf_n as u32, Ordering::Release);
    }
    for ci in cat_n..MAX_CATS {
        CAT_LEAF_COUNTS[ci].store(0, Ordering::Release);
    }
    CAT_COUNT.store(cat_n as u32, Ordering::Release);
    update_injected_counts(cat_n);
    if TREE_INJECTED.load(Ordering::Acquire) && cat_n > 0 {
        #[cfg(not(test))]
        viper::log!(
            "wardrobe_native: synced {cat_n} categories ({total_leaves} entries) into live Wardrobe tree"
        );
        #[cfg(test)]
        let _ = total_leaves;
    }
}

/// Polls and takes the next ready command (draining lifecycle open/exit/tab-enter events and
/// immediate `Commit`s first so trailing hover previews or Back restores can NEVER drop a Commit!).
pub fn poll_command(now_ms: u64) -> Option<PendingCommand> {
    if WARDROBE_OPENED_PENDING.swap(false, Ordering::AcqRel) {
        return Some(PendingCommand::WardrobeOpened);
    }
    if WARDROBE_EXITED_PENDING.swap(false, Ordering::AcqRel) {
        return Some(PendingCommand::WardrobeExited);
    }
    if COMMIT_PENDING.swap(false, Ordering::AcqRel) {
        let (cat, idx) = unpack_idx(COMMIT_IDX.load(Ordering::Acquire));
        return Some(PendingCommand::Commit { cat, idx });
    }
    if AM_TAB_ENTERED_PENDING.swap(false, Ordering::AcqRel) {
        return Some(PendingCommand::EnteredAmTab);
    }
    if RESTORE_PENDING.load(Ordering::Acquire) && now_ms >= RESTORE_AT_MS.load(Ordering::Acquire) {
        if RESTORE_PENDING.swap(false, Ordering::AcqRel) {
            return Some(PendingCommand::RestorePreview);
        }
    }
    if PREVIEW_PENDING.load(Ordering::Acquire) && now_ms >= PREVIEW_AT_MS.load(Ordering::Acquire) {
        if PREVIEW_PENDING.swap(false, Ordering::AcqRel) {
            let (cat, idx) = unpack_idx(PREVIEW_IDX.load(Ordering::Acquire));
            return Some(PendingCommand::Preview { cat, idx });
        }
    }
    None
}

fn post_commit(packed: u32) {
    PREVIEW_PENDING.store(false, Ordering::Release);
    COMMIT_IDX.store(packed, Ordering::Release);
    COMMIT_PENDING.store(true, Ordering::Release);
}

fn post_preview(packed: u32, at_ms: u64) {
    PREVIEW_IDX.store(packed, Ordering::Release);
    PREVIEW_AT_MS.store(at_ms, Ordering::Release);
    PREVIEW_PENDING.store(true, Ordering::Release);
}

fn post_restore(at_ms: u64) {
    PREVIEW_PENDING.store(false, Ordering::Release);
    RESTORE_AT_MS.store(at_ms, Ordering::Release);
    RESTORE_PENDING.store(true, Ordering::Release);
}

/// Coexistence-safe tab visibility splice: adds or removes ONLY `TXT_TAB_AM` (`AM_TAB_NODE_PTR`)
/// from `NODE_WARDROBE.kids`, preserving any external mod tabs (`Body Studio`, `Mandy and Vicki`)
/// appended before or after ours.
fn set_tab_visibility(show: bool) {
    if !TREE_INJECTED.load(Ordering::Acquire) {
        return;
    }
    let wn_ptr = WARDROBE_NODE_PTR.load(Ordering::Acquire);
    let tab_ptr = AM_TAB_NODE_PTR.load(Ordering::Acquire) as *mut CatalogNode;
    if wn_ptr < 0x1_0000 || (tab_ptr as usize) < 0x1_0000 {
        return;
    }
    // SAFETY: `wn_ptr` is the verified live `NODE_WARDROBE` `CatalogNode`; we only read existing
    // pointers in `[0..num_kids]` and either shift in-place (on hide) or replace `kids` with a
    // leaked `Box<[*mut CatalogNode]>` containing every existing tab plus `tab_ptr` (on show).
    unsafe {
        let wn = &mut *(wn_ptr as *mut CatalogNode);
        let n = (wn.num_kids as usize).min(64);
        if wn.kids.is_null() {
            return;
        }
        let slice = core::slice::from_raw_parts_mut(wn.kids, n);
        let pos = slice
            .iter()
            .position(|&p| !p.is_null() && (*p).hash == TXT_TAB_AM);
        if show {
            if let Some(i) = pos {
                AM_TAB_IDX.store(i as u32, Ordering::Release);
                TOTAL_TABS.store(n as u32, Ordering::Release);
                return;
            }
            let mut next = Vec::with_capacity(n + 1);
            next.extend_from_slice(slice);
            let idx = next.len() as u32;
            next.push(tab_ptr);
            let new_len = next.len() as u16;
            let leaked = alloc::boxed::Box::leak(next.into_boxed_slice());
            wn.kids = leaked.as_mut_ptr();
            wn.cap_kids = new_len;
            wn.num_kids = new_len;
            AM_TAB_IDX.store(idx, Ordering::Release);
            TOTAL_TABS.store(u32::from(new_len), Ordering::Release);
        } else if let Some(i) = pos {
            for k in i..(n - 1) {
                slice[k] = slice[k + 1];
            }
            wn.num_kids = (n - 1) as u16;
            AM_TAB_IDX.store(u32::MAX, Ordering::Release);
            TOTAL_TABS.store((n - 1) as u32, Ordering::Release);
        }
    }
}

/// Refreshes `AM_TAB_IDX` and `TOTAL_TABS` from the live `NODE_WARDROBE.kids` array (essential
/// after chained external mods like `vi_body` / `undress-wardrobe` append their own tabs!).
fn refresh_live_tab_indices() {
    let wn_ptr = WARDROBE_NODE_PTR.load(Ordering::Acquire);
    if wn_ptr < 0x1_0000 {
        return;
    }
    // SAFETY: `wn_ptr` is the verified live `NODE_WARDROBE`.
    unsafe {
        let wn = &*(wn_ptr as *const CatalogNode);
        let n = (wn.num_kids as usize).min(64);
        if wn.kids.is_null() {
            return;
        }
        let slice = core::slice::from_raw_parts(wn.kids, n);
        let pos = slice
            .iter()
            .position(|&p| !p.is_null() && (*p).hash == TXT_TAB_AM)
            .map_or(u32::MAX, |i| i as u32);
        AM_TAB_IDX.store(pos, Ordering::Release);
        TOTAL_TABS.store(n as u32, Ordering::Release);
    }
}

fn update_injected_counts(cat_count: usize) {
    let tab_ptr = AM_TAB_NODE_PTR.load(Ordering::Acquire);
    if tab_ptr >= 0x1_0000 {
        let clamped_cats = cat_count.min(MAX_CATS) as u16;
        // SAFETY: `tab_ptr` and `CAT_NODE_PTRS[ci]` are our leaked static `CatalogNode`s with
        // fixed capacities `MAX_CATS` and `MAX_LEAVES_PER_CAT`.
        unsafe {
            for ci in 0..MAX_CATS {
                let cp = CAT_NODE_PTRS[ci].load(Ordering::Acquire);
                if cp >= 0x1_0000 {
                    let cn = &mut *(cp as *mut CatalogNode);
                    cn.num_kids = (CAT_LEAF_COUNTS[ci].load(Ordering::Acquire) as usize)
                        .min(MAX_LEAVES_PER_CAT) as u16;
                }
            }
            let tn = &mut *(tab_ptr as *mut CatalogNode);
            tn.num_kids = clamped_cats;
        }
        set_tab_visibility(ENABLED.load(Ordering::Acquire) && clamped_cats > 0);
    }
}

/// Removes ONLY `TXT_TAB_AM` from `NODE_WARDROBE.kids` cleanly on mod unload (preserving any
/// external mod tabs).
pub fn shutdown() {
    ENABLED.store(false, Ordering::Release);
    SHAVE_BLOCK_FR1_PUBIC.store(false, Ordering::Release);
    SHAVE_BLOCK_MR1_GENITAL.store(false, Ordering::Release);
    reset_session_state();
    COMMIT_PENDING.store(false, Ordering::Release);
    WARDROBE_OPENED_PENDING.store(false, Ordering::Release);
    WARDROBE_EXITED_PENDING.store(false, Ordering::Release);
    set_tab_visibility(false);
}

// Catalog & SHOP_MENU event hashes shared by runtime hooks and state-machine unit tests.
const CAT_WARDROBE: u32 = 0xD1F7_F979;
const NODE_WARDROBE: u32 = 0x8B4A_FEEF;
const CHAN_SHOP_MENU: u32 = 0x4CE0_2008;
const EV_ITEM_FOCUSED: u32 = 0x9847_50E7;
const EV_ITEM_SELECTED: u32 = 0xB841_988C;
const EV_SCREEN_HOTKEY: u32 = 0x7344_6E9B;
const EV_HOTKEY_ACTION: u32 = 0x3710_4AFD;
const EV_TAB_NEXT: u32 = 0x29EB_385C;
const EV_TAB_PREV: u32 = 0xD4E9_057D;
const TAB_GROUP_ID: u32 = 0x26D9_6F23;
const HK_SELECT_LO: u32 = 0xAE6E_6837;
const HK_SELECT_KEPT: u32 = 0x8D53_25BC;
const HK_BACK_LO: u32 = 0x32CE_DAF3;
const HK_BACK_KEPT: u32 = 0xD27D_430A;
const HK_EXIT_LO: u32 = 0x728E_4B44;
const HK_EXIT_KEPT: u32 = 0x7D8F_BFBA;

#[inline]
fn is_select_hk(h: u32) -> bool {
    matches!(h, HK_SELECT_LO | HK_SELECT_KEPT)
}

#[inline]
fn is_back_hk(h: u32) -> bool {
    matches!(h, HK_BACK_LO | HK_BACK_KEPT)
}

#[inline]
fn is_exit_hk(h: u32) -> bool {
    matches!(h, HK_EXIT_LO | HK_EXIT_KEPT)
}

fn leave_am_tab_at(restore_if_dirty: bool, now: u64) {
    let prev = ACTIVE_CAT.swap(u32::MAX, Ordering::AcqRel);
    if prev != u32::MAX {
        LAST_CLOSED_CAT.store(prev, Ordering::Release);
    }
    PENDING_DRILL_CAT.store(u32::MAX, Ordering::Release);
    LAST_LEAF_RENDER_CAT.store(u32::MAX, Ordering::Release);
    if ON_AM_TAB.swap(false, Ordering::AcqRel) {
        if restore_if_dirty && PREVIEW_DIRTY.swap(false, Ordering::AcqRel) {
            post_restore(now.saturating_add(120));
        } else {
            PREVIEW_DIRTY.store(false, Ordering::Release);
        }
    }
}

/// Self-heals `ON_AM_TAB` and `ACTIVE_CAT` directly from Scaleform's live `CTheText::Lookup`
/// requests whenever our synthetic category (`0xA99E_3010..`) or leaf (`0xA99E_3100..`) labels
/// are rendered on screen. Because `GET_CATALOG_SUBCATEGORIES` never calls `CTheText::Lookup`,
/// seeing our leaf hashes rendered guarantees the player is viewing that Appearance Menu submenu —
/// even across cached submenus, external `bbc-mods` tab shifts, or save reloads.
fn observe_text_lookup(hash: u32, now: u64) {
    if !ENABLED.load(Ordering::Acquire) || !IN_WARDROBE.load(Ordering::Acquire) {
        return;
    }
    let am_idx = AM_TAB_IDX.load(Ordering::Acquire);
    let cur_tab = CUR_TAB.load(Ordering::Acquire);
    let on_different_tab = am_idx != u32::MAX && cur_tab != am_idx;

    if let Some((ci, _li)) = decode_leaf_hash(hash) {
        if on_different_tab || !ON_AM_TAB.load(Ordering::Acquire) {
            // Never allow cached/background Scaleform text lookups from a previously visited
            // Appearance Menu submenu (e.g. `Height Scale`) to hijack sibling tabs like
            // `Body Studio` (tab 7) or `Mandy and Vicki` (tab 8)!
            return;
        }
        let cat_u32 = ci as u32;
        let pending_cat = PENDING_DRILL_CAT.load(Ordering::Acquire);
        let matches_pending = pending_cat == cat_u32;
        let prev = ACTIVE_CAT.load(Ordering::Acquire);
        if prev == cat_u32 {
            LAST_LEAF_RENDER_CAT.store(cat_u32, Ordering::Release);
            LAST_LEAF_RENDER_HASH.store(hash, Ordering::Release);
            LAST_LEAF_RENDER_MS.store(now, Ordering::Release);
            return;
        }
        // CRITICAL: when the user explicitly clicked a different category (`pending_cat != u32::MAX`),
        // Scaleform flushes cached `CTheText::Lookup` leaf hashes from the PREVIOUS category right
        // before drawing `pending_cat`! NEVER let `C_prev` steal `ACTIVE_CAT` from `pending_cat`!
        if pending_cat != u32::MAX && !matches_pending {
            return;
        }
        let last_back = LAST_BACK_MS.load(Ordering::Acquire);
        // Also ignore residual cached leaves from the category the player just backed out of
        // unless they explicitly re-selected that same category (`matches_pending`).
        if !matches_pending
            && cat_u32 == LAST_CLOSED_CAT.load(Ordering::Acquire)
            && now.saturating_sub(last_back) <= 1500
        {
            return;
        }
        let prev_leaf_cat = LAST_LEAF_RENDER_CAT.swap(cat_u32, Ordering::AcqRel);
        let prev_leaf_hash = LAST_LEAF_RENDER_HASH.swap(hash, Ordering::AcqRel);
        let prev_leaf_ms = LAST_LEAF_RENDER_MS.swap(now, Ordering::AcqRel);
        let last_sel = LAST_CAT_SELECT_MS
            .load(Ordering::Acquire)
            .max(LAST_ANY_SELECT_MS.load(Ordering::Acquire));
        let recent_select_leaf_burst = pending_cat == u32::MAX
            && prev_leaf_cat == cat_u32
            && prev_leaf_hash != 0
            && prev_leaf_hash != hash
            && now.saturating_sub(prev_leaf_ms) <= 150
            && now.saturating_sub(last_sel) <= 1500
            && last_sel >= last_back
            && now.saturating_sub(last_back) > 250;
        if prev == u32::MAX && (matches_pending || recent_select_leaf_burst) {
            ACTIVE_CAT.store(cat_u32, Ordering::Release);
            PENDING_DRILL_CAT.store(u32::MAX, Ordering::Release);
            TAB_BAR_VISIBLE.store(false, Ordering::Release);
            PREVIEW_DIRTY.store(false, Ordering::Release);
            ENTERED_CAT_AT_MS.store(now, Ordering::Release);
            FOCUSED_IDX.store(0, Ordering::Release);
        }
    } else if decode_cat_hash(hash).is_some() {
        // Inside a leaf submenu, GTA VI's header breadcrumb only looks up ONE `cat_hash`
        // (the active category's title). On the top-level Category list, Scaleform looks up
        // MULTIPLE distinct `cat_hash`es within a few milliseconds!
        let prev_h = LAST_CAT_RENDER_HASH.swap(hash, Ordering::AcqRel);
        let prev_ms = LAST_CAT_RENDER_MS.swap(now, Ordering::AcqRel);
        let burst_n = if prev_h != 0 && prev_h != hash && now.saturating_sub(prev_ms) <= 150 {
            let start = CAT_BURST_START_MS.load(Ordering::Acquire);
            if start == 0 || now.saturating_sub(start) > 250 {
                CAT_BURST_START_MS.store(now, Ordering::Release);
                CAT_BURST_COUNT.store(2, Ordering::Release);
                2
            } else {
                CAT_BURST_COUNT.fetch_add(1, Ordering::AcqRel).saturating_add(1)
            }
        } else if prev_h != hash {
            CAT_BURST_START_MS.store(now, Ordering::Release);
            CAT_BURST_COUNT.store(1, Ordering::Release);
            1
        } else {
            CAT_BURST_COUNT.load(Ordering::Acquire)
        };

        // If `CUR_TAB` had drifted (e.g. after `Outfits -> Naked` auto-returned to the tab bar
        // without sending `Back`), a genuine burst of >= 3 distinct `cat_hash`es right after a
        // tab switch / Back press proves Scaleform is rendering the `Appearance Menu` Category list!
        if on_different_tab {
            let last_nav = LAST_TAB_SWITCH_MS
                .load(Ordering::Acquire)
                .max(LAST_BACK_MS.load(Ordering::Acquire));
            if burst_n >= 3 && now.saturating_sub(last_nav) <= 2500 {
                if am_idx != u32::MAX {
                    CUR_TAB.store(am_idx, Ordering::Release);
                }
                if !ON_AM_TAB.swap(true, Ordering::AcqRel) {
                    AM_TAB_ENTERED_PENDING.store(true, Ordering::Release);
                }
                ACTIVE_CAT.store(u32::MAX, Ordering::Release);
                PENDING_DRILL_CAT.store(u32::MAX, Ordering::Release);
                TAB_BAR_VISIBLE.store(true, Ordering::Release);
            }
            return;
        }
        if prev_h != 0 && prev_h != hash && now.saturating_sub(prev_ms) <= 250 {
            let cur_active = ACTIVE_CAT.load(Ordering::Acquire);
            let last_back = LAST_BACK_MS.load(Ordering::Acquire);
            let last_cat_sel = LAST_CAT_SELECT_MS
                .load(Ordering::Acquire)
                .max(LAST_ANY_SELECT_MS.load(Ordering::Acquire));
            let backed_out = last_back > 0 && last_back > last_cat_sel;
            if cur_active == u32::MAX {
                ON_AM_TAB.store(true, Ordering::Release);
                TAB_BAR_VISIBLE.store(true, Ordering::Release);
                if am_idx != u32::MAX {
                    CUR_TAB.store(am_idx, Ordering::Release);
                }
            } else if backed_out
                || (now.saturating_sub(LAST_LEAF_RENDER_MS.load(Ordering::Acquire)) > 300
                    && now.saturating_sub(last_back) <= 1500)
            {
                // Confirmed backed out to the top-level Category list.
                LAST_CLOSED_CAT.store(cur_active, Ordering::Release);
                ACTIVE_CAT.store(u32::MAX, Ordering::Release);
                PENDING_DRILL_CAT.store(u32::MAX, Ordering::Release);
                LAST_LEAF_RENDER_CAT.store(u32::MAX, Ordering::Release);
                ON_AM_TAB.store(true, Ordering::Release);
                TAB_BAR_VISIBLE.store(true, Ordering::Release);
                AM_TAB_ENTERED_PENDING.store(true, Ordering::Release);
                if am_idx != u32::MAX {
                    CUR_TAB.store(am_idx, Ordering::Release);
                }
            }
        }
    }
}

/// Core state transition for `GET_CATALOG_SUBCATEGORIES(catalog, path, flags)`.
/// Returns `true` when the caller should re-sync live tab indices & visibility after `orig(...)`.
fn handle_cat_subcats(catalog: u32, count: u32, elems: [u32; 3], now: u64, show: bool) -> bool {
    if catalog == CAT_WARDROBE {
        if count == 1 && elems[0] == NODE_WARDROBE {
            let was_in = IN_WARDROBE.swap(true, Ordering::AcqRel);
            TAB_BAR_VISIBLE.store(true, Ordering::Release);
            CUR_TAB.store(0, Ordering::Release);
            ENTERED_CAT_AT_MS.store(0, Ordering::Release);
            LAST_LEAF_RENDER_MS.store(0, Ordering::Release);
            LAST_CAT_RENDER_HASH.store(0, Ordering::Release);
            leave_am_tab_at(true, now);
            let prev_open = LAST_OPEN_MS.load(Ordering::Acquire);
            if !was_in || now.saturating_sub(prev_open) >= 2500 {
                LAST_OPEN_MS.store(now, Ordering::Release);
                WARDROBE_OPENED_PENDING.store(true, Ordering::Release);
            }
            return true;
        } else if count == 2 && elems[0] == NODE_WARDROBE && elems[1] == TXT_TAB_AM {
            let cur_cat = ACTIVE_CAT.load(Ordering::Acquire);
            let last_sw = LAST_TAB_SWITCH_MS.load(Ordering::Acquire);
            let last_back = LAST_BACK_MS.load(Ordering::Acquire);
            if cur_cat != u32::MAX {
                // CRITICAL: only leave `ACTIVE_CAT` if the user actually pressed Back or switched
                // tabs *after* entering `cur_cat`! Background `SHOP_MENU` refreshes right after
                // opening or equipping inside a category must NEVER wipe `ACTIVE_CAT`.
                let entered_at = ENTERED_CAT_AT_MS.load(Ordering::Acquire);
                if (last_back >= entered_at && now.saturating_sub(last_back) <= 1000)
                    || (last_sw >= entered_at && now.saturating_sub(last_sw) <= 600)
                {
                    LAST_CLOSED_CAT.store(cur_cat, Ordering::Release);
                    ACTIVE_CAT.store(u32::MAX, Ordering::Release);
                    PENDING_DRILL_CAT.store(u32::MAX, Ordering::Release);
                    LAST_LEAF_RENDER_CAT.store(u32::MAX, Ordering::Release);
                    TAB_BAR_VISIBLE.store(true, Ordering::Release);
                    ON_AM_TAB.store(true, Ordering::Release);
                    AM_TAB_ENTERED_PENDING.store(true, Ordering::Release);
                    if PREVIEW_DIRTY.swap(false, Ordering::AcqRel) {
                        post_restore(now.saturating_add(100));
                    }
                }
            } else if show
                && IN_WARDROBE.load(Ordering::Acquire)
                && (now.saturating_sub(last_sw) <= 1000
                    || (AM_TAB_IDX.load(Ordering::Acquire) != u32::MAX
                        && CUR_TAB.load(Ordering::Acquire) == AM_TAB_IDX.load(Ordering::Acquire)))
            {
                let am_idx = AM_TAB_IDX.load(Ordering::Acquire);
                if am_idx != u32::MAX {
                    CUR_TAB.store(am_idx, Ordering::Release);
                }
                TAB_BAR_VISIBLE.store(true, Ordering::Release);
                ON_AM_TAB.store(true, Ordering::Release);
                FOCUSED_IDX.store(0, Ordering::Release);
            }
        } else if count >= 3 && elems[0] == NODE_WARDROBE && elems[1] == TXT_TAB_AM {
            // Native catalog prefetches can arrive for several categories after a single
            // click. An explicit selection owns the transition. Repeated reads of an open
            // category must not reset focus or discard a pending preview either.
            if let Some(cat_idx) = decode_cat_hash(elems[2]) {
                let pending = PENDING_DRILL_CAT.load(Ordering::Acquire);
                let last_sel = LAST_ANY_SELECT_MS.load(Ordering::Acquire)
                    .max(LAST_CAT_SELECT_MS.load(Ordering::Acquire));
                let recover = pending == u32::MAX
                    && last_sel > LAST_BACK_MS.load(Ordering::Acquire)
                    && last_sel > LAST_TAB_SWITCH_MS.load(Ordering::Acquire)
                    && now.saturating_sub(last_sel) <= 1500;
                if (pending == cat_idx as u32 || recover)
                    && ACTIVE_CAT.compare_exchange(u32::MAX, cat_idx as u32, Ordering::AcqRel, Ordering::Acquire).is_ok()
                {
                    ON_AM_TAB.store(true, Ordering::Release);
                    PENDING_DRILL_CAT.store(u32::MAX, Ordering::Release);
                    TAB_BAR_VISIBLE.store(false, Ordering::Release);
                    FOCUSED_IDX.store(0, Ordering::Release);
                    PREVIEW_DIRTY.store(false, Ordering::Release);
                    ENTERED_CAT_AT_MS.store(now, Ordering::Release);
                }
            }
        } else if count >= 2 && elems[0] == NODE_WARDROBE && elems[1] != TXT_TAB_AM {
            let last_sw = LAST_TAB_SWITCH_MS.load(Ordering::Acquire);
            let last_back = LAST_BACK_MS.load(Ordering::Acquire);
            let last_sel = LAST_ANY_SELECT_MS.load(Ordering::Acquire);
            if count >= 3 {
                // Only hide tab bar / leave AM on user-driven native drill-down (ignore pre-scans).
                if now.saturating_sub(last_sel) <= 1500 {
                    TAB_BAR_VISIBLE.store(false, Ordering::Release);
                    leave_am_tab_at(true, now);
                }
            } else if now.saturating_sub(last_sw) <= 1000 || now.saturating_sub(last_back) <= 1000 {
                TAB_BAR_VISIBLE.store(true, Ordering::Release);
                leave_am_tab_at(true, now);
            }
        }
    } else if !ON_AM_TAB.load(Ordering::Acquire) && IN_WARDROBE.swap(false, Ordering::AcqRel) {
        TAB_BAR_VISIBLE.store(true, Ordering::Release);
        leave_am_tab_at(false, now);
    }
    false
}

/// Core `CHAN_SHOP_MENU` event handler shared by `hook_ui_push_event` and unit tests.
/// Returns `true` if the event MUST be swallowed (never forwarded to GTA VI's `SHOP_MENU` or
/// downstream hooks), `false` to pass through.
fn handle_shop_menu_event(ev: [u32; 6], now: u64, refresh_tabs: impl FnOnce()) -> bool {
    if !ENABLED.load(Ordering::Acquire) {
        return false;
    }

    // 1. Exit hotkey always closes our Wardrobe session cleanly.
    if (ev[0] == EV_ITEM_SELECTED && is_exit_hk(ev[2]))
        || (matches!(ev[0], EV_SCREEN_HOTKEY | EV_HOTKEY_ACTION)
            && (is_exit_hk(ev[1]) || is_exit_hk(ev[2])))
    {
        let was_in = IN_WARDROBE.swap(false, Ordering::AcqRel);
        reset_session_state();
        if was_in {
            WARDROBE_EXITED_PENDING.store(true, Ordering::Release);
        }
        return false;
    }

    // 2. Top-level tab bar direct click/focus.
    if matches!(ev[0], EV_ITEM_SELECTED | EV_ITEM_FOCUSED) && ev[2] == TAB_GROUP_ID {
        LAST_TAB_SWITCH_MS.store(now, Ordering::Release);
        refresh_tabs();
        let am_idx = AM_TAB_IDX.load(Ordering::Acquire);
        TAB_BAR_VISIBLE.store(true, Ordering::Release);
        CUR_TAB.store(ev[1], Ordering::Release);
        if am_idx != u32::MAX && IN_WARDROBE.load(Ordering::Acquire) {
            if ev[1] == am_idx {
                if !ON_AM_TAB.swap(true, Ordering::AcqRel) {
                    AM_TAB_ENTERED_PENDING.store(true, Ordering::Release);
                }
                ACTIVE_CAT.store(u32::MAX, Ordering::Release);
                PENDING_DRILL_CAT.store(u32::MAX, Ordering::Release);
                LAST_LEAF_RENDER_CAT.store(u32::MAX, Ordering::Release);
                FOCUSED_IDX.store(0, Ordering::Release);
            } else {
                leave_am_tab_at(true, now);
            }
        }
        return false;
    }

    // 3. RB / LB tab switching.
    //    NOTE: Equipping an outfit inside `Outfits` (e.g. `vi_body` `Naked`) auto-returns to the
    //    top-level tab bar WITHOUT sending a Back event, leaving `TAB_BAR_VISIBLE == false` if we
    //    gated RB/LB on it! Whenever we are NOT inside an Appearance Menu leaf submenu
    //    (`ACTIVE_CAT == u32::MAX`), GTA VI firing `EV_TAB_NEXT`/`EV_TAB_PREV` guarantees the tab
    //    bar is active — always advance `CUR_TAB` so it never drifts and leaks Select to borrowed refs!
    if matches!(ev[0], EV_TAB_NEXT | EV_TAB_PREV) {
        LAST_TAB_SWITCH_MS.store(now, Ordering::Release);
        refresh_tabs();
        let am_idx = AM_TAB_IDX.load(Ordering::Acquire);
        let total = TOTAL_TABS.load(Ordering::Acquire);
        let prev = CUR_TAB.load(Ordering::Acquire);
        if IN_WARDROBE.load(Ordering::Acquire)
            && ACTIVE_CAT.load(Ordering::Acquire) == u32::MAX
            && total > 1
            && prev < total
        {
            TAB_BAR_VISIBLE.store(true, Ordering::Release);
            let next = if ev[0] == EV_TAB_NEXT {
                (prev + 1) % total
            } else {
                (prev + total - 1) % total
            };
            CUR_TAB.store(next, Ordering::Release);
            if am_idx != u32::MAX && next == am_idx {
                if !ON_AM_TAB.swap(true, Ordering::AcqRel) {
                    AM_TAB_ENTERED_PENDING.store(true, Ordering::Release);
                }
                ACTIVE_CAT.store(u32::MAX, Ordering::Release);
                PENDING_DRILL_CAT.store(u32::MAX, Ordering::Release);
                LAST_LEAF_RENDER_CAT.store(u32::MAX, Ordering::Release);
                FOCUSED_IDX.store(0, Ordering::Release);
            } else {
                leave_am_tab_at(true, now);
            }
        }
        return false;
    }

    let is_back = (ev[0] == EV_ITEM_SELECTED && is_back_hk(ev[2]))
        || (matches!(ev[0], EV_SCREEN_HOTKEY | EV_HOTKEY_ACTION)
            && (is_back_hk(ev[1]) || is_back_hk(ev[2])));
    let is_select = (ev[0] == EV_ITEM_SELECTED && !is_back && ev[2] != TAB_GROUP_ID)
        || (matches!(ev[0], EV_SCREEN_HOTKEY | EV_HOTKEY_ACTION)
            && (is_select_hk(ev[1]) || is_select_hk(ev[2])));

    if IN_WARDROBE.load(Ordering::Acquire) {
        if is_back {
            LAST_BACK_MS.store(now, Ordering::Release);
            if !ON_AM_TAB.load(Ordering::Acquire) {
                // Never leave `TAB_BAR_VISIBLE` stuck `false` after backing out of a native tab!
                TAB_BAR_VISIBLE.store(true, Ordering::Release);
            }
        } else if is_select {
            LAST_ANY_SELECT_MS.store(now, Ordering::Release);
            if !ON_AM_TAB.load(Ordering::Acquire) {
                // User selected something inside a non-AM Wardrobe tab (`Outfits -> Naked`,
                // `Mandy and Vicki`, vanilla clothing, `Body Studio`): clear any earlier AM
                // exit-preserve snapshot so exiting Wardrobe NEVER clobbers their latest choice!
                EXTERNAL_WARDROBE_COMMIT.store(true, Ordering::Release);
            }
        }
    }

    if !ON_AM_TAB.load(Ordering::Acquire) {
        return false;
    }

    let active_cat = ACTIVE_CAT.load(Ordering::Acquire);
    if active_cat == u32::MAX {
        // Top-level Category list inside `"Appearance Menu"`:
        // record the category index being opened and pass Select through so GTA VI opens the submenu.
        match ev[0] {
            EV_ITEM_FOCUSED if ev[2] != TAB_GROUP_ID => {
                FOCUSED_IDX.store(ev[1], Ordering::Release);
            }
            _ if is_back => {
                leave_am_tab_at(true, now);
            }
            _ if is_select => {
                // Guard against GTA VI firing a paired `EV_SCREEN_HOTKEY(HK_SELECT)` 0–20 ms after
                // `EV_ITEM_SELECTED(ci)` overwriting `PENDING_DRILL_CAT` with a stale `FOCUSED_IDX`.
                let prev_pending = PENDING_DRILL_CAT.load(Ordering::Acquire);
                let prev_sel_ms = LAST_CAT_SELECT_MS.load(Ordering::Acquire);
                if prev_pending == u32::MAX || now.saturating_sub(prev_sel_ms) >= 120 {
                    let cat_n = CAT_COUNT.load(Ordering::Acquire);
                    let ci = if ev[0] == EV_ITEM_SELECTED && ev[1] < cat_n {
                        ev[1]
                    } else {
                        FOCUSED_IDX.load(Ordering::Acquire)
                    };
                    if ci < cat_n {
                        PENDING_DRILL_CAT.store(ci, Ordering::Release);
                    }
                    LAST_CAT_SELECT_MS.store(now, Ordering::Release);
                }
            }
            _ => {}
        }
        return false;
    }

    if (active_cat as usize) < MAX_CATS {
        // Inside a browsable Category submenu (`active_cat`):
        // Hover previews live on the Wardrobe clone ped; Select ALWAYS swallows so GTA VI's
        // `SHOP_MENU` can NEVER drill into our synthetic leaf's borrowed `pool_ptr` store screen!
        let count = CAT_LEAF_COUNTS[active_cat as usize].load(Ordering::Acquire);
        match ev[0] {
            EV_ITEM_FOCUSED if ev[2] != TAB_GROUP_ID => {
                if ev[1] < count
                    && now.saturating_sub(LAST_SELECT_MS.load(Ordering::Acquire)) >= 350
                {
                    FOCUSED_IDX.store(ev[1], Ordering::Release);
                    PREVIEW_DIRTY.store(true, Ordering::Release);
                    post_preview(pack_idx(active_cat, ev[1]), now.saturating_add(120));
                }
            }
            _ if is_back => {
                LAST_CLOSED_CAT.store(active_cat, Ordering::Release);
                ACTIVE_CAT.store(u32::MAX, Ordering::Release);
                PENDING_DRILL_CAT.store(u32::MAX, Ordering::Release);
                LAST_LEAF_RENDER_CAT.store(u32::MAX, Ordering::Release);
                TAB_BAR_VISIBLE.store(true, Ordering::Release);
                FOCUSED_IDX.store(0, Ordering::Release);
                AM_TAB_ENTERED_PENDING.store(true, Ordering::Release);
                if PREVIEW_DIRTY.swap(false, Ordering::AcqRel) {
                    post_restore(now.saturating_add(100));
                }
            }
            _ if is_select => {
                let entered_at = ENTERED_CAT_AT_MS.load(Ordering::Acquire);
                let since_enter = now.saturating_sub(entered_at);
                let since_sel = now.saturating_sub(LAST_SELECT_MS.load(Ordering::Acquire));
                let idx = if ev[0] == EV_ITEM_SELECTED && ev[1] < count {
                    ev[1]
                } else {
                    FOCUSED_IDX.load(Ordering::Acquire)
                };
                if since_enter >= 200 && since_sel >= 160 && idx < count {
                    LAST_SELECT_MS.store(now, Ordering::Release);
                    PREVIEW_DIRTY.store(false, Ordering::Release);
                    post_commit(pack_idx(active_cat, idx));
                }
                // Always swallow Select inside any Appearance Menu leaf submenu!
                return true;
            }
            _ => {}
        }
    }
    false
}

/// Pure label lookup helper shared by `hook_text_lookup` and unit tests.
pub extern "system" fn lookup_local_label(hash: u32) -> *const u8 {
    if (hash & TXT_NAMESPACE_MASK) != TXT_TAB_AM {
        return core::ptr::null();
    }
    let slot = (hash & 0x7FF) as usize;
    if slot >= LABEL_SLOTS || !LABEL_READY[slot].load(Ordering::Acquire) {
        return core::ptr::null();
    }
    // SAFETY: `LABEL_BUF[slot]` is static, null-terminated, and written before `LABEL_READY[slot]` Release.
    unsafe { (*core::ptr::addr_of!(LABEL_BUF))[slot].as_ptr() }
}

/// Builds a concise, ASCII-safe display label for a native wardrobe row (max 56 chars; strips
/// `<` and `>` because GTA VI's Scaleform text parser interprets angle brackets as XML tags).
pub fn format_row_label(prefix: &str, name: &str) -> String {
    let mut out = String::new();
    if !prefix.is_empty() {
        out.push_str(prefix);
        out.push_str(": ");
    }
    let max_body = 56usize.saturating_sub(out.len()).max(16);
    let clean: String = name
        .chars()
        .filter(|&c| c >= ' ' && c != '\x7f' && c != '<' && c != '>')
        .take(max_body)
        .collect();
    out.push_str(clean.trim());
    if out.is_empty() {
        out.push_str("Item");
    }
    out
}

#[cfg(all(not(test), target_os = "windows", target_arch = "x86_64"))]
mod runtime {
    use super::*;
    use alloc::boxed::Box;
    use alloc::format;
    use core::ffi::c_void;
    use viper_rt::hooks;
    use viper_rt::sys;
    use viper_rt::win32::{
        self, MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, PAGE_READWRITE,
    };

    // Verified GTA VI 1.0.2.1 Wardrobe / SHOP_MENU & outfit composer RVAs & PIC prologues (0 RIP-relative bytes!).
    const RVA_CATALOG_TREE: usize = 0x0ABB_8E50;
    const RVA_CAT_FIND_ROOT: usize = 0x05EB_BD30;
    const RVA_CAT_SUBCATS: u32 = 0x03E9_B500;
    const RVA_UI_PUSH_EVENT: u32 = 0x01B9_6760;
    const RVA_TEXT_LOOKUP: u32 = 0x0375_D280;
    const RVA_REQ_ADD: u32 = 0x01D8_E120;

    // 16-byte PIC prologue at `0x143E9B500` (all pushes + `sub rsp, 0x58`).
    const PROLOGUE_CAT_SUBCATS: &[u8] = &[
        0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC,
        0x58,
    ];
    // 19-byte PIC prologue at `0x141B96760` (all pushes + `sub rsp, 0x178`).
    const PROLOGUE_UI_PUSH_EVENT: &[u8] = &[
        0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC,
        0x78, 0x01, 0x00, 0x00,
    ];
    // 12-byte PIC prologue at `0x14375D280` (`push rsi; push rdi; push rbx; sub rsp, 0x40; xor r9d,r9d; xor esi,esi`).
    // Matches `bbc-mods` (`pause_entries.rs` / `vi_body`) byte-for-byte with 0 RIP-relative ops!
    const PROLOGUE_TEXT_LOOKUP: &[u8] = &[
        0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x40, 0x45, 0x31, 0xC9, 0x31, 0xF6,
    ];
    // 19-byte PIC prologue at `0x141D8E120` (all pushes + `sub rsp, 0x28; mov rsi, rcx`).
    const PROLOGUE_REQ_ADD: &[u8] = &[
        0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC,
        0x28, 0x48, 0x89, 0xCE,
    ];

    // Verified GTA VI 1.0.2.1 `CatalogNode.meta` defaults (also borrowed dynamically from `NODE_TOPS`).
    const FALLBACK_TAB_META: [u8; 13] = [0x24, 0x5C, 0xEE, 0xBA, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    const FALLBACK_SUBCAT_META: [u8; 13] = [0x34, 0xE4, 0xFD, 0xB9, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    const FALLBACK_LEAF_META: [u8; 13] = [0x9A, 0x4F, 0xBA, 0x89, 0, 0, 0, 0, 0, 0, 0, 0, 0];

    // Donor vanilla node hashes verified against GTA VI 1.0.2.1.
    const NODE_OUTFITS: u32 = 0x0EBA_FD9B;
    const NODE_TOPS: u32 = 0xF037_FB2C;

    static ORIG_CAT_SUBCATS: AtomicUsize = AtomicUsize::new(0);
    static ORIG_UI_PUSH_EVENT: AtomicUsize = AtomicUsize::new(0);
    static ORIG_TEXT_LOOKUP: AtomicUsize = AtomicUsize::new(0);
    static ORIG_REQ_ADD: AtomicUsize = AtomicUsize::new(0);

    // Relay/trampoline bump allocator within `±2 GiB` of the game image (zero Windows imports!).
    const PAGE_LEN: usize = 0x1000;
    const SLOT_LEN: usize = 64;
    static RELAY_PAGE: AtomicUsize = AtomicUsize::new(0);
    static RELAY_USED: AtomicUsize = AtomicUsize::new(0);

    #[inline]
    fn valid_ptr(p: usize) -> bool {
        (0x1_0000..=0x7FFF_FFFF_FFFF).contains(&p)
    }

    #[inline]
    fn rd<T: Copy>(addr: usize) -> Option<T> {
        if !valid_ptr(addr) {
            return None;
        }
        // SAFETY: `addr` is a canonical user-mode pointer inside a live GTA VI 1.0.2.1 struct.
        Some(unsafe { viper_rt::engine::rd::<T>(addr) })
    }

    fn alloc_near_page(target: usize) -> Result<usize, String> {
        let api = win32::api().ok_or_else(|| String::from("host Win32 APIs unavailable"))?;
        const GRANULE: usize = 0x1_0000;
        let above = (target.saturating_add(GRANULE - 1)) & !(GRANULE - 1);
        for k in 0..(1usize << 14) {
            for hint in [
                target.checked_sub(GRANULE + k * GRANULE),
                above.checked_add(k * GRANULE),
            ] {
                let Some(addr) = hint.filter(|&a| a >= 0x1_0000) else { continue };
                if addr.abs_diff(target) > 0x7000_0000 {
                    continue;
                }
                // SAFETY: probing unmapped VA space near `target` with hint address.
                let p = unsafe {
                    (api.virtual_alloc)(
                        addr as *const c_void,
                        PAGE_LEN,
                        MEM_RESERVE | MEM_COMMIT,
                        PAGE_READWRITE,
                    )
                };
                if !p.is_null() {
                    return Ok(p as usize);
                }
            }
        }
        Err(format!("no free relay page within 2 GiB of {target:#x}"))
    }

    fn alloc_relay_slot(target: usize) -> Result<(usize, usize), String> {
        let mut page = RELAY_PAGE.load(Ordering::Acquire);
        let used = RELAY_USED.load(Ordering::Acquire);
        if page == 0 || page.abs_diff(target) > 0x6000_0000 || used + SLOT_LEN > PAGE_LEN {
            page = alloc_near_page(target)?;
            RELAY_PAGE.store(page, Ordering::Release);
            RELAY_USED.store(SLOT_LEN, Ordering::Release);
            return Ok((page, page));
        }
        RELAY_USED.store(used + SLOT_LEN, Ordering::Release);
        Ok((page, page + used))
    }

    /// Places a 5-byte `E9 rel32` detour at `target` (pristine GTA VI prologue) OR safely chains
    /// in front of an existing `E9 rel32` / `FF 25 abs64` detour (e.g. `bbc-mods` / `vi_body` /
    /// `undress-wardrobe` / `Extended Shops`), publishing the previous target in `orig_out` BEFORE
    /// patching `target`.
    unsafe fn detour_or_chain(
        image_base: usize,
        image_size: usize,
        rva: u32,
        expected: &[u8],
        replacement: usize,
        orig_out: &AtomicUsize,
    ) -> Result<&'static str, String> {
        let api = win32::api().ok_or_else(|| String::from("host Win32 APIs unavailable"))?;
        let end = (rva as usize)
            .checked_add(expected.len().max(14))
            .ok_or_else(|| String::from("RVA overflow"))?;
        if end > image_size {
            return Err(format!("RVA {rva:#x} outside image"));
        }
        let target = image_base + rva as usize;
        let read_len = expected.len().max(14);
        let cur = core::slice::from_raw_parts(target as *const u8, read_len);
        let kind = classify_entry_bytes(cur, expected, target);

        match kind {
            EntryKind::ChainedE9(prev_dest) => {
                let (page, relay) = alloc_relay_slot(target)?;
                let relay_stub = encode_ff25(replacement);
                let new_e9 = encode_e9(target, relay)
                    .ok_or_else(|| format!("relay {relay:#x} out of rel32 reach of {target:#x}"))?;
                let mut old_p = 0u32;
                if (api.virtual_protect)(
                    page as *const c_void,
                    PAGE_LEN,
                    PAGE_EXECUTE_READWRITE,
                    &mut old_p,
                ) == 0
                {
                    return Err(format!("VirtualProtect(RWX relay {page:#x}) failed"));
                }
                core::ptr::copy_nonoverlapping(relay_stub.as_ptr(), relay as *mut u8, relay_stub.len());
                let mut unused = 0u32;
                (api.virtual_protect)(page as *const c_void, PAGE_LEN, PAGE_EXECUTE_READ, &mut unused);
                (api.flush_instruction_cache)((api.get_current_process)(), relay as *const c_void, relay_stub.len());

                orig_out.store(prev_dest, Ordering::Release);

                let mut old_t = 0u32;
                if (api.virtual_protect)(
                    target as *const c_void,
                    5,
                    PAGE_EXECUTE_READWRITE,
                    &mut old_t,
                ) == 0
                {
                    return Err(format!("VirtualProtect(RWX chain-e9 {target:#x}) failed"));
                }
                core::ptr::copy_nonoverlapping(new_e9[1..5].as_ptr(), (target + 1) as *mut u8, 4);
                (api.virtual_protect)(target as *const c_void, 5, old_t, &mut unused);
                (api.flush_instruction_cache)((api.get_current_process)(), target as *const c_void, 5);
                Ok("chained-e9")
            }
            EntryKind::ChainedFf25(prev_dest) => {
                orig_out.store(prev_dest, Ordering::Release);
                let mut old_t = 0u32;
                if (api.virtual_protect)(
                    (target + 6) as *const c_void,
                    8,
                    PAGE_EXECUTE_READWRITE,
                    &mut old_t,
                ) == 0
                {
                    return Err(format!("VirtualProtect(RWX chain-ff25 {target:#x}) failed"));
                }
                let bytes = (replacement as u64).to_le_bytes();
                core::ptr::copy_nonoverlapping(bytes.as_ptr(), (target + 6) as *mut u8, 8);
                let mut unused = 0u32;
                (api.virtual_protect)((target + 6) as *const c_void, 8, old_t, &mut unused);
                (api.flush_instruction_cache)((api.get_current_process)(), target as *const c_void, 14);
                Ok("chained-ff25")
            }
            EntryKind::Fresh => {
                let (page, relay) = alloc_relay_slot(target)?;
                let relay_stub = encode_ff25(replacement);
                let tramp = relay + 16;
                let back_jmp = encode_ff25(target + expected.len());
                if 16 + expected.len() + back_jmp.len() > SLOT_LEN {
                    return Err(format!("prologue too long ({}) for relay slot", expected.len()));
                }
                let entry_e9 = encode_e9(target, relay)
                    .ok_or_else(|| format!("relay {relay:#x} out of rel32 reach of {target:#x}"))?;

                let mut old_p = 0u32;
                if (api.virtual_protect)(
                    page as *const c_void,
                    PAGE_LEN,
                    PAGE_EXECUTE_READWRITE,
                    &mut old_p,
                ) == 0
                {
                    return Err(format!("VirtualProtect(RWX relay {page:#x}) failed"));
                }
                core::ptr::copy_nonoverlapping(relay_stub.as_ptr(), relay as *mut u8, relay_stub.len());
                core::ptr::copy_nonoverlapping(expected.as_ptr(), tramp as *mut u8, expected.len());
                core::ptr::copy_nonoverlapping(
                    back_jmp.as_ptr(),
                    (tramp + expected.len()) as *mut u8,
                    back_jmp.len(),
                );
                let mut unused = 0u32;
                (api.virtual_protect)(page as *const c_void, PAGE_LEN, PAGE_EXECUTE_READ, &mut unused);
                (api.flush_instruction_cache)((api.get_current_process)(), relay as *const c_void, SLOT_LEN);

                orig_out.store(tramp, Ordering::Release);

                let mut old_t = 0u32;
                if (api.virtual_protect)(
                    target as *const c_void,
                    expected.len(),
                    PAGE_EXECUTE_READWRITE,
                    &mut old_t,
                ) == 0
                {
                    return Err(format!("VirtualProtect(RWX fresh {target:#x}) failed"));
                }
                let entry = core::slice::from_raw_parts_mut(target as *mut u8, expected.len());
                entry[0..5].copy_from_slice(&entry_e9);
                entry[5..].fill(0x90);
                (api.virtual_protect)(target as *const c_void, expected.len(), old_t, &mut unused);
                (api.flush_instruction_cache)((api.get_current_process)(), target as *const c_void, expected.len());
                Ok("fresh")
            }
            EntryKind::Mismatch => Err(format!(
                "entry bytes mismatch at {rva:#x} (got {:02X?})",
                &cur[..cur.len().min(8)]
            )),
        }
    }

    /// Chained outfit-composer `req_add` hook (`0x01D8_E120`): cleanly skips adding Lucia's default
    /// pubic hair (`0x1058_A252`) when the player has persisted shaved body/genital hair, preventing
    /// GTA VI's Wardrobe mirror builder and external mods (`bbc-mods` `wardrobe_naked` / `undress` /
    /// `intimacy`) from re-adding it and fighting Appearance Menu.
    unsafe extern "win64" fn hook_req_add(
        pair: *const [u32; 2],
        req_id: u32,
        flag1: u32,
        flag2: u32,
    ) -> u8 {
        if valid_ptr(pair as usize) {
            if let Some(piece_hash) = rd::<u32>(pair as usize) {
                if should_block_req_add(piece_hash) {
                    let n = REQ_ADD_BLOCKED_COUNT.fetch_add(1, Ordering::Relaxed);
                    if n == 0 {
                        viper::log!(
                            "body_hair: blocked re-add of shaved piece 0x{piece_hash:08X} at req_add (shave persisted cleanly)"
                        );
                    }
                    return 0;
                }
            }
        }
        let orig = ORIG_REQ_ADD.load(Ordering::Acquire);
        if orig != 0 {
            let f: unsafe extern "win64" fn(*const [u32; 2], u32, u32, u32) -> u8 =
                core::mem::transmute(orig);
            return f(pair, req_id, flag1, flag2);
        }
        0
    }

    /// Chained `CTheText` lookup hook (`0x0375_D280`): resolves our disjoint `0xA99E_3xxx`
    /// labels lock-free, self-heals `ON_AM_TAB`/`ACTIVE_CAT` from Scaleform's live rendered rows,
    /// and forwards all other hashes (including `bbc-mods`'s `0xBEBE_xxxx` and stock GTA VI strings)
    /// to the previous hook or stock trampoline.
    #[allow(dead_code)]
    unsafe extern "win64" fn hook_text_lookup(ctx: usize, hash: u32, flag: u32) -> *const u8 {
        if (hash & TXT_NAMESPACE_MASK) == TXT_TAB_AM {
            observe_text_lookup(hash, sys::now_ms());
            let p = lookup_local_label(hash);
            if !p.is_null() {
                return p;
            }
        }
        let orig = ORIG_TEXT_LOOKUP.load(Ordering::Acquire);
        if orig != 0 {
            let f: unsafe extern "win64" fn(usize, u32, u32) -> *const u8 =
                core::mem::transmute(orig);
            return f(ctx, hash, flag);
        }
        core::ptr::null()
    }

    fn collect_item_refs(node_ptr: usize, depth: usize, out: &mut Vec<[u8; 0x18]>) {
        if !valid_ptr(node_ptr) || depth > 5 || out.len() >= 48 {
            return;
        }
        if let Some(items_ptr) = rd::<usize>(node_ptr + 0x28).filter(|&p| valid_ptr(p)) {
            let num_items = rd::<u16>(node_ptr + 0x30).unwrap_or(0) as usize;
            for i in 0..num_items.min(8) {
                if out.len() >= 48 {
                    break;
                }
                if let Some(raw) = rd::<[u8; 0x18]>(items_ptr + i * 0x18) {
                    if !out.contains(&raw) {
                        out.push(raw);
                    }
                }
            }
        }
        if let Some(kids_ptr) = rd::<usize>(node_ptr + 0x18).filter(|&p| valid_ptr(p)) {
            let num_kids = rd::<u16>(node_ptr + 0x20).unwrap_or(0) as usize;
            for i in 0..num_kids.min(64) {
                if let Some(child) = rd::<usize>(kids_ptr + i * 8) {
                    collect_item_refs(child, depth + 1, out);
                }
            }
        }
    }

    fn find_subcat_meta(donor_tab: usize) -> Option<[u8; 13]> {
        if !valid_ptr(donor_tab) {
            return None;
        }
        let kids_ptr = rd::<usize>(donor_tab + 0x18).filter(|&p| valid_ptr(p))?;
        let num_kids = rd::<u16>(donor_tab + 0x20).unwrap_or(0) as usize;
        for i in 0..num_kids.min(32) {
            if let Some(child) = rd::<usize>(kids_ptr + i * 8).filter(|&p| valid_ptr(p)) {
                let ck = rd::<u16>(child + 0x20).unwrap_or(0);
                let ci = rd::<u16>(child + 0x30).unwrap_or(0);
                if ck > 0 && ci == 0 {
                    return rd::<[u8; 13]>(child + 4);
                }
            }
        }
        None
    }

    fn find_leaf_meta(node_ptr: usize, depth: usize) -> Option<[u8; 13]> {
        if !valid_ptr(node_ptr) || depth > 4 {
            return None;
        }
        if rd::<u16>(node_ptr + 0x30).unwrap_or(0) > 0 {
            return rd::<[u8; 13]>(node_ptr + 4);
        }
        let kids_ptr = rd::<usize>(node_ptr + 0x18).filter(|&p| valid_ptr(p))?;
        let num_kids = rd::<u16>(node_ptr + 0x20).unwrap_or(0) as usize;
        for i in 0..num_kids.min(32) {
            if let Some(child) = rd::<usize>(kids_ptr + i * 8) {
                if let Some(m) = find_leaf_meta(child, depth + 1) {
                    return Some(m);
                }
            }
        }
        None
    }

    fn sync_wardrobe_tree(show_tab: bool) {
        if TREE_INJECTED.load(Ordering::Acquire) {
            set_tab_visibility(show_tab && CAT_COUNT.load(Ordering::Acquire) > 0);
            return;
        }
        let base = hooks::game_base();
        if base == 0 {
            return;
        }
        let Some(cat_tree) = rd::<usize>(base + RVA_CATALOG_TREE).filter(|&p| valid_ptr(p)) else {
            return;
        };
        let (Some(arr), Some(count)) = (
            rd::<usize>(cat_tree + 0x10).filter(|&p| valid_ptr(p)),
            rd::<u16>(cat_tree + 0x18),
        ) else {
            return;
        };
        // SAFETY: `RVA_CAT_FIND_ROOT` is GTA VI's read-only catalog root lookup.
        let root = unsafe {
            let f: extern "win64" fn(usize, u32, u32) -> usize =
                core::mem::transmute(base + RVA_CAT_FIND_ROOT);
            f(arr, u32::from(count), CAT_WARDROBE)
        };
        if !valid_ptr(root) {
            return;
        }
        let (Some(root_kids), Some(root_num)) = (
            rd::<usize>(root + 0x08).filter(|&p| valid_ptr(p)),
            rd::<u16>(root + 0x10),
        ) else {
            return;
        };
        let mut wardrobe_ptr = 0usize;
        for i in 0..(root_num as usize).min(64) {
            if let Some(child) = rd::<usize>(root_kids + i * 8).filter(|&p| valid_ptr(p)) {
                if rd::<u32>(child) == Some(NODE_WARDROBE) {
                    wardrobe_ptr = child;
                    break;
                }
            }
        }
        if !valid_ptr(wardrobe_ptr) {
            return;
        }
        let (Some(w_kids), Some(w_num)) = (
            rd::<usize>(wardrobe_ptr + 0x18).filter(|&p| valid_ptr(p)),
            rd::<u16>(wardrobe_ptr + 0x20),
        ) else {
            return;
        };
        if w_num == 0 || w_num > 64 {
            return;
        }

        // Borrow authentic metadata bytes from sibling `Tops` (`tab_meta = 0xBAEE_5C24`,
        // `subcat_meta = 0xB9FD_E434` for folder categories with `kids > 0, items == 0`,
        // and `leaf_meta = 0x89BA_4F9A` for selectable leaf rows with `kids == 0, items > 0`).
        let mut tab_meta = FALLBACK_TAB_META;
        let mut subcat_meta = FALLBACK_SUBCAT_META;
        let mut leaf_meta = FALLBACK_LEAF_META;
        let mut donor_tab = 0usize;
        for i in 0..w_num as usize {
            if let Some(c) = rd::<usize>(w_kids + i * 8).filter(|&p| valid_ptr(p)) {
                let h = rd::<u32>(c).unwrap_or(0);
                if h == TXT_TAB_AM {
                    WARDROBE_NODE_PTR.store(wardrobe_ptr, Ordering::Release);
                    AM_TAB_NODE_PTR.store(c, Ordering::Release);
                    TREE_INJECTED.store(true, Ordering::Release);
                    refresh_live_tab_indices();
                    return;
                }
                if h == NODE_TOPS {
                    donor_tab = c;
                    break;
                }
                if donor_tab == 0 && rd::<u16>(c + 0x20).unwrap_or(0) > 0 {
                    donor_tab = c;
                }
            }
        }
        if valid_ptr(donor_tab) {
            tab_meta = rd::<[u8; 13]>(donor_tab + 4).unwrap_or(FALLBACK_TAB_META);
            subcat_meta = find_subcat_meta(donor_tab).unwrap_or(FALLBACK_SUBCAT_META);
            leaf_meta = find_leaf_meta(donor_tab, 0).unwrap_or(FALLBACK_LEAF_META);
        }

        // Borrow authentic `ItemRef`s strictly from vanilla non-Outfits tabs (never from
        // `bbc-mods`'s `0xBEBE_xxxx` tabs or our own tab) so every synthetic leaf passes
        // the wardrobe ownership check without forging hashes into savegames.
        let mut pool: Vec<[u8; 0x18]> = Vec::new();
        for i in 0..w_num as usize {
            if let Some(child) = rd::<usize>(w_kids + i * 8).filter(|&p| valid_ptr(p)) {
                let ch = rd::<u32>(child).unwrap_or(0);
                if ch != NODE_OUTFITS
                    && ch != TXT_TAB_AM
                    && (ch & 0xFFFF_0000) != 0xBEBE_0000
                {
                    collect_item_refs(child, 1, &mut pool);
                }
            }
        }
        if pool.is_empty() {
            collect_item_refs(wardrobe_ptr, 0, &mut pool);
        }
        if pool.is_empty() {
            return;
        }
        let pool_len = pool.len() as u16;
        let pool_leaked: &'static mut [[u8; 0x18]] = Box::leak(pool.into_boxed_slice());
        let pool_ptr = pool_leaked.as_mut_ptr() as *mut u8;

        // Build 2-level browsable tree under `TXT_TAB_AM`:
        // `tab_node` -> `cat_nodes[0..MAX_CATS]` -> `leaf_nodes[ci][0..MAX_LEAVES_PER_CAT]`.
        let mut cat_ptrs: Vec<*mut CatalogNode> = Vec::with_capacity(MAX_CATS);
        let mut total_leaves = 0usize;
        for ci in 0..MAX_CATS {
            let mut leaves: Vec<CatalogNode> = Vec::with_capacity(MAX_LEAVES_PER_CAT);
            for li in 0..MAX_LEAVES_PER_CAT {
                leaves.push(CatalogNode {
                    hash: leaf_hash(ci, li),
                    meta: leaf_meta,
                    _pad0: [0; 7],
                    kids: core::ptr::null_mut(),
                    num_kids: 0,
                    cap_kids: 0,
                    _pad1: 0,
                    items: pool_ptr,
                    num_items: pool_len,
                    cap_items: pool_len,
                    _pad2: 0,
                });
            }
            let leaves_leaked: &'static mut [CatalogNode] = Box::leak(leaves.into_boxed_slice());
            let mut leaf_ptrs: Vec<*mut CatalogNode> = Vec::with_capacity(MAX_LEAVES_PER_CAT);
            for node in leaves_leaked.iter_mut() {
                leaf_ptrs.push(node as *mut CatalogNode);
            }
            let leaf_ptrs_leaked: &'static mut [*mut CatalogNode] =
                Box::leak(leaf_ptrs.into_boxed_slice());
            let leaf_count = (CAT_LEAF_COUNTS[ci].load(Ordering::Acquire) as usize)
                .min(MAX_LEAVES_PER_CAT) as u16;
            total_leaves += usize::from(leaf_count);
            let cat_node: &'static mut CatalogNode = Box::leak(Box::new(CatalogNode {
                hash: cat_hash(ci),
                meta: subcat_meta,
                _pad0: [0; 7],
                kids: leaf_ptrs_leaked.as_mut_ptr(),
                num_kids: leaf_count,
                cap_kids: MAX_LEAVES_PER_CAT as u16,
                _pad1: 0,
                items: core::ptr::null_mut(),
                num_items: 0,
                cap_items: 0,
                _pad2: 0,
            }));
            let cp = cat_node as *mut CatalogNode;
            CAT_NODE_PTRS[ci].store(cp as usize, Ordering::Release);
            cat_ptrs.push(cp);
        }
        let cat_ptrs_leaked: &'static mut [*mut CatalogNode] =
            Box::leak(cat_ptrs.into_boxed_slice());

        let active_cats = (CAT_COUNT.load(Ordering::Acquire) as usize).min(MAX_CATS) as u16;
        let tab_node: &'static mut CatalogNode = Box::leak(Box::new(CatalogNode {
            hash: TXT_TAB_AM,
            meta: tab_meta,
            _pad0: [0; 7],
            kids: cat_ptrs_leaked.as_mut_ptr(),
            num_kids: active_cats,
            cap_kids: MAX_CATS as u16,
            _pad1: 0,
            items: core::ptr::null_mut(),
            num_items: 0,
            cap_items: 0,
            _pad2: 0,
        }));
        let tab_node_ptr = tab_node as *mut CatalogNode;

        WARDROBE_NODE_PTR.store(wardrobe_ptr, Ordering::Release);
        AM_TAB_NODE_PTR.store(tab_node_ptr as usize, Ordering::Release);
        TREE_INJECTED.store(true, Ordering::Release);

        let visible = show_tab && active_cats > 0;
        if visible {
            set_tab_visibility(true);
        } else {
            refresh_live_tab_indices();
        }
        viper::log!(
            "wardrobe_native: injected 'Appearance Menu' tab into safehouse Wardrobe ({active_cats} categories, {total_leaves} entries, {pool_len} borrowed refs, tab_idx={}, total_tabs={}, chained={}, shown={visible})",
            AM_TAB_IDX.load(Ordering::Relaxed),
            TOTAL_TABS.load(Ordering::Relaxed),
            CHAINED.load(Ordering::Relaxed),
        );
    }

    fn read_path(path_arr: usize) -> (u32, [u32; 3]) {
        if !valid_ptr(path_arr) {
            return (0, [0; 3]);
        }
        let count = rd::<u32>(path_arr + 0x08).unwrap_or(0);
        let stride = rd::<u32>(path_arr + 0x10).unwrap_or(4) as usize;
        let mut elems = [0u32; 3];
        for (i, slot) in elems.iter_mut().enumerate() {
            if (i as u32) < count {
                *slot = rd::<u32>(path_arr + 0x28 + i * stride).unwrap_or(0);
            }
        }
        (count, elems)
    }

    #[allow(dead_code)]
    unsafe extern "win64" fn hook_cat_subcats(catalog: u32, path_arr: usize, flags: u32) -> usize {
        let show = ENABLED.load(Ordering::Acquire);
        let (count, elems) = if catalog == CAT_WARDROBE {
            sync_wardrobe_tree(show);
            read_path(path_arr)
        } else {
            (0, [0; 3])
        };
        let now = sys::now_ms();
        let resync_tabs = handle_cat_subcats(catalog, count, elems, now, show);

        let orig: extern "win64" fn(u32, usize, u32) -> usize =
            core::mem::transmute(ORIG_CAT_SUBCATS.load(Ordering::Acquire));
        let ret = orig(catalog, path_arr, flags);
        if resync_tabs {
            // Re-ensure our tab stays spliced cleanly even if a downstream chained mod rewrote
            // `NODE_WARDROBE.num_kids`, then refresh live `AM_TAB_IDX` & `TOTAL_TABS`.
            if show && CAT_COUNT.load(Ordering::Acquire) > 0 {
                set_tab_visibility(true);
            }
            refresh_live_tab_indices();
        }
        ret
    }

    #[allow(dead_code)]
    unsafe extern "win64" fn hook_ui_push_event(
        mgr: usize,
        channel: u32,
        ev_ptr: *const [u32; 6],
    ) {
        if channel == CHAN_SHOP_MENU && valid_ptr(ev_ptr as usize) {
            if let Some(ev) = rd::<[u32; 6]>(ev_ptr as usize) {
                if handle_shop_menu_event(ev, sys::now_ms(), refresh_live_tab_indices) {
                    return;
                }
            }
        }

        let orig: extern "win64" fn(usize, u32, *const [u32; 6]) =
            core::mem::transmute(ORIG_UI_PUSH_EVENT.load(Ordering::Acquire));
        orig(mgr, channel, ev_ptr);
    }

    /// Shared safe detour/chainer for other modules (e.g. `height.rs` `CPedMetaPedScale::ApplyScale`).
    pub(crate) unsafe fn detour_or_chain_rva(
        rva: u32,
        expected: &[u8],
        replacement: usize,
        orig_out: &AtomicUsize,
    ) -> Result<&'static str, String> {
        let base = hooks::game_base();
        let size = hooks::game_size();
        if base == 0 {
            return Err(String::from("game image base unavailable"));
        }
        detour_or_chain(base, size, rva, expected, replacement, orig_out)
    }

    pub fn install(_enabled: bool) {
        // v0.1.22-beta.41: leave GTA VI's native Safehouse Wardrobe (`SHOP_MENU`, `CTheText::Lookup`,
        // `UIScriptEventMgr::PushEvent`, `GET_CATALOG_SUBCATEGORIES`, and `CatalogNode` tree)
        // 100% UNTOUCHED so real `bbc-mods` + `VICBBE` own them completely with zero interference!
        ENABLED.store(false, Ordering::Release);
        INSTALLED.store(false, Ordering::Release);
        CHAINED.store(false, Ordering::Release);
        set_label(TXT_TAB_AM, "Appearance Menu");
        let base = hooks::game_base();
        let size = hooks::game_size();
        if base == 0 {
            return;
        }

        // Read-only probe for external Wardrobe mods (`bbc-mods` / `vi_body`) so `bbc_safe_anchor_mode`
        // stays automatically aware without placing ANY hooks on `SHOP_MENU` or `CTheText::Lookup`.
        let check_site = |rva: u32, expected: &[u8]| -> EntryKind {
            let need = expected.len().max(14);
            if (rva as usize).saturating_add(need) > size {
                return EntryKind::Mismatch;
            }
            let target = base + rva as usize;
            // SAFETY: checked within `[base..base + size]`.
            let cur = unsafe { core::slice::from_raw_parts(target as *const u8, need) };
            classify_entry_bytes(cur, expected, target)
        };

        let k_text = check_site(RVA_TEXT_LOOKUP, PROLOGUE_TEXT_LOOKUP);
        let k_push = check_site(RVA_UI_PUSH_EVENT, PROLOGUE_UI_PUSH_EVENT);
        let k_sub = check_site(RVA_CAT_SUBCATS, PROLOGUE_CAT_SUBCATS);

        let any_external = matches!(k_text, EntryKind::ChainedE9(_) | EntryKind::ChainedFf25(_))
            || matches!(k_push, EntryKind::ChainedE9(_) | EntryKind::ChainedFf25(_))
            || matches!(k_sub, EntryKind::ChainedE9(_) | EntryKind::ChainedFf25(_));
        if any_external {
            EXTERNAL_MOD.store(true, Ordering::Release);
        }

        // Install ONLY `RVA_REQ_ADD` (`0x01D8_E120`) cleanly via `detour_or_chain` so persisted
        // shaved pubic hair (`0x1058_A252`) stays respected without affecting `bbc-mods`'s
        // `Outfits -> Naked`, `Mandy and Vicki`, or `Loadout Wheel` undress.
        let m_req = match unsafe {
            detour_or_chain(
                base,
                size,
                RVA_REQ_ADD,
                PROLOGUE_REQ_ADD,
                hook_req_add as *const () as usize,
                &ORIG_REQ_ADD,
            )
        } {
            Ok(m) => {
                REQ_ADD_INSTALLED.store(true, Ordering::Release);
                m
            }
            Err(e) => {
                viper::log!("wardrobe_native: req_add shave guard skipped: {e}");
                "off"
            }
        };

        viper::log!(
            "wardrobe_native: SHOP_MENU / CTheText::Lookup left 100% untouched for BBC/VICBBE (req_add={m_req}, external_detected={any_external})"
        );
    }
}

#[cfg(not(all(not(test), target_os = "windows", target_arch = "x86_64")))]
mod runtime {
    use super::*;

    pub fn install(enabled: bool) {
        ENABLED.store(enabled, Ordering::Release);
        set_label(TXT_TAB_AM, "Appearance Menu");
    }
}

/// Shared cross-DLL `E9`/`FF 25` detour/chainer exposed for `height.rs` (Windows runtime only).
#[cfg(all(not(test), target_os = "windows", target_arch = "x86_64"))]
pub(crate) unsafe fn detour_or_chain_rva(
    rva: u32,
    expected: &[u8],
    replacement: usize,
    orig_out: &AtomicUsize,
) -> Result<&'static str, String> {
    runtime::detour_or_chain_rva(rva, expected, replacement, orig_out)
}

/// Installs (or cleanly chains alongside `bbc-mods` / Extended Shops) the native safehouse wardrobe hooks.
pub fn install(enabled: bool) {
    runtime::install(enabled);
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn catalog_node_size_and_disjoint_hash_namespace() {
        assert_eq!(core::mem::size_of::<CatalogNode>(), 0x38);
        // Must never overlap `bbc-mods` (`0xBEBE_xxxx`).
        assert_ne!(TXT_TAB_AM & 0xFFFF_0000, 0xBEBE_0000);
        assert_eq!(TXT_TAB_AM & TXT_NAMESPACE_MASK, TXT_TAB_AM);
        assert_eq!(cat_hash(MAX_CATS - 1) & TXT_NAMESPACE_MASK, TXT_TAB_AM);
        assert_eq!(
            leaf_hash(MAX_CATS - 1, MAX_LEAVES_PER_CAT - 1) & TXT_NAMESPACE_MASK,
            TXT_TAB_AM
        );
        for c in 0..MAX_CATS {
            assert_eq!(decode_cat_hash(cat_hash(c)), Some(c));
        }
        assert_eq!(decode_cat_hash(TXT_TAB_AM), None);
        assert_eq!(decode_cat_hash(leaf_hash(0, 0)), None);
    }

    #[test]
    fn classify_entry_bytes_handles_fresh_e9_ff25_and_mismatch() {
        let target: usize = 0x1_4375_D280;
        let expected: [u8; 12] = [0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x40, 0x45, 0x31, 0xC9, 0x31, 0xF6];

        let mut buf = [0u8; 16];
        buf[..12].copy_from_slice(&expected);
        assert_eq!(classify_entry_bytes(&buf, &expected, target), EntryKind::Fresh);

        let prev_dest: usize = target + 0x12_3450;
        let e9 = encode_e9(target, prev_dest).expect("in rel32 range");
        let mut e9_buf = [0xCCu8; 16];
        e9_buf[..5].copy_from_slice(&e9);
        assert_eq!(
            classify_entry_bytes(&e9_buf, &expected, target),
            EntryKind::ChainedE9(prev_dest)
        );

        let prev_lo: usize = target - 0x40_0000;
        let e9_lo = encode_e9(target, prev_lo).expect("negative rel32 in range");
        e9_buf[..5].copy_from_slice(&e9_lo);
        assert_eq!(
            classify_entry_bytes(&e9_buf, &expected, target),
            EntryKind::ChainedE9(prev_lo)
        );

        let abs_dest: usize = 0x7FF8_1234_5678;
        let ff25 = encode_ff25(abs_dest);
        let mut ff_buf = [0x90u8; 16];
        ff_buf[..14].copy_from_slice(&ff25);
        assert_eq!(
            classify_entry_bytes(&ff_buf, &expected, target),
            EntryKind::ChainedFf25(abs_dest)
        );

        let garbage = [0x48u8; 16];
        assert_eq!(
            classify_entry_bytes(&garbage, &expected, target),
            EntryKind::Mismatch
        );
    }

    #[test]
    fn category_tree_labels_and_lifecycle_commands_round_trip() {
        assert_eq!(format_row_label("Hair", "<Body> & Style"), "Hair: Body & Style");
        let cats = vec![
            NativeCategory {
                label: String::from("Body & Genital Hair"),
                entries: vec![
                    NativeEntry::ShaveBodyHair {
                        label: String::from("Shave / Remove All"),
                    },
                    NativeEntry::Piece {
                        label: String::from("Genitals hair 1"),
                        piece_idx: 42,
                        variant: 0x44E2_1C90,
                    },
                ],
            },
            NativeCategory {
                label: String::from("Saved Presets"),
                entries: vec![NativeEntry::Preset {
                    label: String::from("Beach Look"),
                    path: String::from("Beach Look"),
                    launcher_idx: None,
                }],
            },
        ];
        assert!(!cats[0].entries[0].preview_on_hover());
        assert!(cats[0].entries[1].preview_on_hover());
        assert!(cats[1].entries[0].preview_on_hover());

        sync_categories(&cats);

        assert!(!lookup_local_label(TXT_TAB_AM).is_null());
        assert!(!lookup_local_label(cat_hash(0)).is_null());
        assert!(!lookup_local_label(cat_hash(1)).is_null());
        assert!(!lookup_local_label(leaf_hash(0, 0)).is_null());
        assert!(!lookup_local_label(leaf_hash(0, 1)).is_null());
        assert!(!lookup_local_label(leaf_hash(1, 0)).is_null());
        assert!(lookup_local_label(0xBEBE_3000).is_null());
        assert!(lookup_local_label(0xBEBE_6000).is_null());

        // Lifecycle open/exit events drain immediately and never get dropped by a hover preview.
        post_preview(pack_idx(1, 0), 500);
        WARDROBE_OPENED_PENDING.store(true, Ordering::Release);
        assert!(has_pending());
        assert_eq!(poll_command(400), Some(PendingCommand::WardrobeOpened));
        assert_eq!(poll_command(400), None);
        assert_eq!(poll_command(500), Some(PendingCommand::Preview { cat: 1, idx: 0 }));
        assert!(!has_pending());

        // Commit can NEVER be overwritten or dropped by a trailing hover preview or Back restore!
        post_commit(pack_idx(0, 1));
        post_preview(pack_idx(0, 0), 505);
        post_restore(505);
        assert_eq!(poll_command(505), Some(PendingCommand::Commit { cat: 0, idx: 1 }));
        assert_eq!(poll_command(505), Some(PendingCommand::RestorePreview));
        assert!(!has_pending());

        WARDROBE_EXITED_PENDING.store(true, Ordering::Release);
        assert_eq!(poll_command(510), Some(PendingCommand::WardrobeExited));
        assert!(!has_pending());

        // Verify `req_add` shave guard:
        // 1. Stays active even when `PresetMode::Off` sets `auto_restores_paused(true)`, yielding
        //    ONLY when a real `coexist::rig_hold_active()` (CharEdit/bone cap) is active.
        // 2. Blocks Lucia's `ITEM_FR1_PUBIC_HAIR` (`0x1058_A252`) both as player AND as partner NPC
        //    (when `PLAYER_IS_LUCIA == false`, e.g. playing Jason in an intimacy scene with Lucia).
        // 3. Blocks Jason's `ITEM_MR1_GENITAL_HAIR` (`0x7697_8833`) when Jason is shaved.
        crate::coexist::set_rig_hold_active(false);
        crate::coexist::set_auto_restores_paused(true); // simulates PresetMode::Off
        set_player_is_lucia(true);
        set_shave_block_fr1_pubic(false);
        set_shave_block_mr1_genital(false);
        assert!(!should_block_req_add(ITEM_FR1_PUBIC_HAIR));
        assert!(!should_block_req_add(ITEM_MR1_GENITAL_HAIR));

        set_shave_block_fr1_pubic(true);
        assert!(should_block_req_add(ITEM_FR1_PUBIC_HAIR));
        assert!(!should_block_req_add(0x5BA5_864B)); // genitals never blocked!
        assert!(!should_block_req_add(0xC4A5_0FF5)); // nipples never blocked!
        assert!(!should_block_req_add(ITEM_MR1_GENITAL_HAIR)); // Jason not shaved yet

        // Playing as Jason (Lucia is partner NPC in scene): Lucia's pubic hair STILL blocked!
        set_player_is_lucia(false);
        assert!(should_block_req_add(ITEM_FR1_PUBIC_HAIR));

        // Shave Jason too: Jason's default genital hair (`0x7697_8833`) is also blocked!
        set_shave_block_mr1_genital(true);
        assert!(should_block_req_add(ITEM_MR1_GENITAL_HAIR));

        // Real CharEdit/rig hold pauses the shave guard cleanly.
        crate::coexist::set_rig_hold_active(true);
        assert!(!should_block_req_add(ITEM_FR1_PUBIC_HAIR));
        assert!(!should_block_req_add(ITEM_MR1_GENITAL_HAIR));

        // Reset test statics.
        crate::coexist::set_rig_hold_active(false);
        crate::coexist::set_auto_restores_paused(false);
        set_player_is_lucia(true);
        set_shave_block_fr1_pubic(false);
        set_shave_block_mr1_genital(false);
    }

    #[test]
    fn leaf_hash_decode_and_wardrobe_state_machine_prevent_store_hijack_and_recover_across_reloads() {
        for c in 0..MAX_CATS {
            for li in [0usize, 1, 17, MAX_LEAVES_PER_CAT - 1] {
                assert_eq!(decode_leaf_hash(leaf_hash(c, li)), Some((c, li)));
            }
        }
        assert_eq!(decode_leaf_hash(TXT_TAB_AM), None);
        assert_eq!(decode_leaf_hash(cat_hash(0)), None);
        assert_eq!(decode_leaf_hash(0xBEBE_4000), None);

        // Set up 3 categories (0=Body Hair, 1=Height Scale, 2=Tops).
        ENABLED.store(true, Ordering::Release);
        reset_session_state();
        AM_TAB_IDX.store(6, Ordering::Release);
        TOTAL_TABS.store(8, Ordering::Release); // 0..5 vanilla, 6=Appearance Menu, 7=Mandy & Vicki
        CAT_COUNT.store(3, Ordering::Release);
        CAT_LEAF_COUNTS[0].store(4, Ordering::Release);
        CAT_LEAF_COUNTS[1].store(22, Ordering::Release);
        CAT_LEAF_COUNTS[2].store(12, Ordering::Release);

        // 1. Open Wardrobe (`count == 1`).
        assert!(handle_cat_subcats(CAT_WARDROBE, 1, [NODE_WARDROBE, 0, 0], 1000, true));
        assert!(is_in_wardrobe());
        assert_eq!(poll_command(1000), Some(PendingCommand::WardrobeOpened));

        // 2. Simulate putting on an item in Body Studio (tab 7) / Mandy & Vicki (tab 8):
        //    background Scaleform lookups of cached `Height Scale` (`leaf_hash(1, 5)`) or
        //    `cat_hash(0..2)` while on tab 7/8 MUST NEVER hijack `ON_AM_TAB` or `ACTIVE_CAT`!
        TOTAL_TABS.store(9, Ordering::Release); // 0..5 vanilla, 6=Appearance Menu, 7=Body Studio, 8=Mandy & Vicki
        assert!(!handle_shop_menu_event([EV_ITEM_SELECTED, 7, TAB_GROUP_ID, 0, 0, 0], 1200, || {}));
        assert!(!ON_AM_TAB.load(Ordering::Acquire));
        observe_text_lookup(leaf_hash(1, 5), 1250);
        observe_text_lookup(cat_hash(0), 1251);
        observe_text_lookup(cat_hash(1), 1252);
        assert!(!ON_AM_TAB.load(Ordering::Acquire));
        assert_eq!(ACTIVE_CAT.load(Ordering::Acquire), u32::MAX);
        // Clicking row 4 in Body Studio MUST pass through (never swallowed as Height Scale!)
        // AND flag `EXTERNAL_WARDROBE_COMMIT` so AM clears any stale exit-preserve snapshot!
        assert!(!take_external_commit());
        assert!(!handle_shop_menu_event([EV_ITEM_SELECTED, 4, 0, 0, 0, 0], 1300, || {}));
        assert!(take_external_commit());
        assert!(!take_external_commit());
        assert_eq!(poll_command(1300), None);

        // 3. Switch via LB from Body Studio (tab 7) to Appearance Menu (tab 6):
        assert!(!handle_shop_menu_event([EV_TAB_PREV, 0, 0, 0, 0, 0], 1500, || {}));
        assert!(ON_AM_TAB.load(Ordering::Acquire));
        assert_eq!(ACTIVE_CAT.load(Ordering::Acquire), u32::MAX);
        // Entering AM tab fires `EnteredAmTab` so `Worn Pieces (Remove)` refreshes from live ped!
        assert_eq!(poll_command(1500), Some(PendingCommand::EnteredAmTab));
        // Stale background `leaf_hash(1, 5)` while sitting on Category list MUST NOT hijack `ACTIVE_CAT`!
        observe_text_lookup(leaf_hash(1, 5), 1520);
        assert_eq!(ACTIVE_CAT.load(Ordering::Acquire), u32::MAX);

        // Select category 2 (Tops) -> passed through so GTA VI opens Tops submenu.
        assert!(!handle_shop_menu_event([EV_ITEM_SELECTED, 2, 0, 0, 0, 0], 1600, || {}));
        handle_cat_subcats(CAT_WARDROBE, 3, [NODE_WARDROBE, TXT_TAB_AM, cat_hash(2)], 1620, true);
        assert_eq!(ACTIVE_CAT.load(Ordering::Acquire), 2);

        // Stray duplicate Select hotkey 10 ms after entering category 2 MUST be swallowed WITHOUT committing!
        assert!(handle_shop_menu_event(
            [EV_SCREEN_HOTKEY, HK_SELECT_LO, 0, 0, 0, 0],
            1630,
            || {},
        ));
        assert_eq!(poll_command(1630), None);

        // Real click on leaf 5 in Tops at t=2000 -> SWALLOWED and posts Commit(2, 5).
        assert!(handle_shop_menu_event([EV_ITEM_SELECTED, 5, 0, 0, 0, 0], 2000, || {}));
        assert_eq!(poll_command(2000), Some(PendingCommand::Commit { cat: 2, idx: 5 }));

        // 4. REGRESSION TEST FOR BUG 1: equipping a clothing item triggers a background
        //    `count == 2` (`[NODE_WARDROBE, TXT_TAB_AM]`) catalog refresh WITHOUT pressing Back!
        //    `ACTIVE_CAT` MUST NOT be wiped to `u32::MAX`!
        handle_cat_subcats(CAT_WARDROBE, 2, [NODE_WARDROBE, TXT_TAB_AM, 0], 2100, true);
        assert_eq!(ACTIVE_CAT.load(Ordering::Acquire), 2);
        // Next click inside Tops MUST still be swallowed (never leaks to native store screen)!
        assert!(handle_shop_menu_event([EV_ITEM_SELECTED, 6, 0, 0, 0, 0], 2300, || {}));
        assert_eq!(poll_command(2300), Some(PendingCommand::Commit { cat: 2, idx: 6 }));

        // 5. Press Back -> cleanly returns to Category list (and schedules `EnteredAmTab` refresh).
        assert!(!handle_shop_menu_event([EV_SCREEN_HOTKEY, HK_BACK_LO, 0, 0, 0, 0], 2500, || {}));
        assert_eq!(ACTIVE_CAT.load(Ordering::Acquire), u32::MAX);
        assert!(TAB_BAR_VISIBLE.load(Ordering::Acquire));
        assert_eq!(poll_command(2500), Some(PendingCommand::EnteredAmTab));

        // 5b. REGRESSION TEST FOR C_PREV CATEGORY STEAL (proven in beta.14 live log!):
        //     User just backed out of Tops (cat 2) and clicks Height Scale (cat 1) at t=3000.
        //     Scaleform flushes cached leaves from Tops (`leaf_hash(2, 0)` + `leaf_hash(2, 1)`)
        //     at t=3010 BEFORE drawing Height Scale (`leaf_hash(1, 0)` at t=3020)!
        //     `C_prev` (cat 2) MUST NEVER steal `ACTIVE_CAT` from `PENDING_DRILL_CAT` (cat 1)!
        assert!(!handle_shop_menu_event([EV_ITEM_SELECTED, 1, 0, 0, 0, 0], 3000, || {}));
        // Catalog prefetches can report the same stale path before the new leaves appear.
        handle_cat_subcats(CAT_WARDROBE, 3, [NODE_WARDROBE, TXT_TAB_AM, cat_hash(2)], 3005, true);
        assert_eq!(PENDING_DRILL_CAT.load(Ordering::Acquire), 1);
        assert_eq!(ACTIVE_CAT.load(Ordering::Acquire), u32::MAX);
        observe_text_lookup(leaf_hash(2, 0), 3010);
        observe_text_lookup(leaf_hash(2, 1), 3011);
        assert_eq!(ACTIVE_CAT.load(Ordering::Acquire), u32::MAX);
        assert_eq!(PENDING_DRILL_CAT.load(Ordering::Acquire), 1);
        observe_text_lookup(leaf_hash(1, 0), 3020);
        observe_text_lookup(leaf_hash(1, 1), 3021);
        // A late prefetch must not replace the category confirmed by the rendered leaves.
        handle_cat_subcats(CAT_WARDROBE, 3, [NODE_WARDROBE, TXT_TAB_AM, cat_hash(2)], 3025, true);
        assert!(ON_AM_TAB.load(Ordering::Acquire));
        assert_eq!(ACTIVE_CAT.load(Ordering::Acquire), 1);

        // Selecting Height Scale option 17 (1.50x) MUST be swallowed and commit (1, 17) even if
        // Back is pressed immediately afterward before the next script-thread poll!
        assert!(handle_shop_menu_event([EV_ITEM_SELECTED, 17, 0, 0, 0, 0], 3400, || {}));
        // Trailing `EV_ITEM_FOCUSED` 20 ms after commit MUST NOT overwrite the commit with a stale preview!
        assert!(!handle_shop_menu_event([EV_ITEM_FOCUSED, 4, 0, 0, 0, 0], 3420, || {}));
        assert_eq!(poll_command(3600), Some(PendingCommand::Commit { cat: 1, idx: 17 }));

        // 7. REGRESSION TEST FOR BACK-PRESS SCALEFORM RACE:
        //    Inside Height Scale (cat 1), press Back at t=4000; Scaleform repaints one outgoing
        //    frame of Height Scale leaves (`leaf_hash(1, 5)`) at t=4033, then renders the Category
        //    list burst (`cat_hash(0)`, `cat_hash(1)`) at t=4050. `ACTIVE_CAT` MUST stay cleared
        //    so clicking Category 2 (Tops) at t=4300 passes through and opens Tops!
        assert!(!handle_shop_menu_event([EV_ITEM_SELECTED, 0, HK_BACK_LO, 0, 0, 0], 4000, || {}));
        assert_eq!(ACTIVE_CAT.load(Ordering::Acquire), u32::MAX);
        assert_eq!(poll_command(4000), Some(PendingCommand::EnteredAmTab));
        // A stale catalog path after Back cannot reopen the category using the last leaf click.
        handle_cat_subcats(CAT_WARDROBE, 3, [NODE_WARDROBE, TXT_TAB_AM, cat_hash(1)], 4020, true);
        assert_eq!(ACTIVE_CAT.load(Ordering::Acquire), u32::MAX);
        // Outgoing Scaleform leaf frame 33ms after Back MUST be ignored!
        observe_text_lookup(leaf_hash(1, 5), 4033);
        assert_eq!(ACTIVE_CAT.load(Ordering::Acquire), u32::MAX);
        // Category list burst at t=4050 keeps us cleanly on Category list.
        observe_text_lookup(cat_hash(0), 4050);
        observe_text_lookup(cat_hash(1), 4051);
        assert!(ON_AM_TAB.load(Ordering::Acquire));
        assert_eq!(ACTIVE_CAT.load(Ordering::Acquire), u32::MAX);
        // Even if `ACTIVE_CAT` was still set from before Back, 2 distinct `cat_hash`es when
        // `LAST_BACK_MS > LAST_CAT_SELECT_MS` clear `ACTIVE_CAT` immediately (no 300ms delay!).
        ACTIVE_CAT.store(1, Ordering::Release);
        observe_text_lookup(cat_hash(0), 4060);
        observe_text_lookup(cat_hash(2), 4061);
        assert_eq!(ACTIVE_CAT.load(Ordering::Acquire), u32::MAX);
        assert_eq!(poll_command(4061), Some(PendingCommand::EnteredAmTab));
        // Clicking Category 2 (Tops) at t=4300 passes through (returns false) and drills into Tops!
        assert!(!handle_shop_menu_event([EV_ITEM_SELECTED, 2, 0, 0, 0, 0], 4300, || {}));
        // Even within 500ms of Back, `matches_pending` lets the newly clicked category enter!
        observe_text_lookup(leaf_hash(2, 0), 4320);
        assert_eq!(ACTIVE_CAT.load(Ordering::Acquire), 2);
        // Clicking leaf 3 in Tops at t=4600 is swallowed and commits (2, 3)!
        assert!(handle_shop_menu_event([EV_ITEM_SELECTED, 3, 0, 0, 0, 0], 4600, || {}));
        assert_eq!(poll_command(4600), Some(PendingCommand::Commit { cat: 2, idx: 3 }));

        // 8. REGRESSION TEST FOR "BLACK HALTERNECK MINI DRESS" BORROWED-REF REDIRECT:
        //    User equips `Naked` inside `Outfits` (tab 0 -> `count == 3` sets `TAB_BAR_VISIBLE=false`),
        //    and GTA VI auto-returns to the top-level tab bar WITHOUT sending Back. Pressing LB/RB
        //    MUST still switch tabs cleanly (and a 3-category burst self-heals even if `CUR_TAB` drifted!),
        //    so clicking a category and selecting a leaf is 100% swallowed (never leaks to borrowed refs!).
        assert!(!handle_shop_menu_event([EV_ITEM_SELECTED, 0, TAB_GROUP_ID, 0, 0, 0], 5000, || {}));
        assert!(!handle_shop_menu_event([EV_ITEM_SELECTED, 2, 0, 0, 0, 0], 5050, || {})); // Select Naked
        handle_cat_subcats(CAT_WARDROBE, 3, [NODE_WARDROBE, 0x0EBA_FD9B, 0xBEBE_1234], 5060, true);
        assert!(!TAB_BAR_VISIBLE.load(Ordering::Acquire)); // Native drill hid tab bar, no Back sent!
        // Now press LB 3 times from tab 0 -> 8 -> 7 -> 6 (Appearance Menu) across 9 tabs!
        assert!(!handle_shop_menu_event([EV_TAB_PREV, 0, 0, 0, 0, 0], 5200, || {}));
        assert!(!handle_shop_menu_event([EV_TAB_PREV, 0, 0, 0, 0, 0], 5300, || {}));
        assert!(!handle_shop_menu_event([EV_TAB_PREV, 0, 0, 0, 0, 0], 5400, || {}));
        assert!(ON_AM_TAB.load(Ordering::Acquire));
        assert_eq!(CUR_TAB.load(Ordering::Acquire), 6);
        assert_eq!(poll_command(5400), Some(PendingCommand::EnteredAmTab));
        // Even if `CUR_TAB` had drifted to 5, a 3-category burst right after tab switch self-heals it!
        CUR_TAB.store(5, Ordering::Release);
        ON_AM_TAB.store(false, Ordering::Release);
        observe_text_lookup(cat_hash(0), 5420);
        observe_text_lookup(cat_hash(1), 5425);
        observe_text_lookup(cat_hash(2), 5430);
        assert!(ON_AM_TAB.load(Ordering::Acquire));
        assert_eq!(CUR_TAB.load(Ordering::Acquire), 6);
        assert_eq!(poll_command(5430), Some(PendingCommand::EnteredAmTab));
        // Click category 1 via explicit `EV_ITEM_SELECTED(1)` -> enters cat 1!
        assert!(!handle_shop_menu_event([EV_ITEM_SELECTED, 1, 0, 0, 0, 0], 5500, || {}));
        observe_text_lookup(leaf_hash(1, 0), 5530);
        observe_text_lookup(leaf_hash(1, 1), 5535);
        assert_eq!(ACTIVE_CAT.load(Ordering::Acquire), 1);
        // Select inside cat 1 MUST be swallowed (returns true, NEVER leaks to borrowed_refs[0]!).
        assert!(handle_shop_menu_event([EV_ITEM_SELECTED, 2, 0, 0, 0, 0], 5800, || {}));
        assert_eq!(poll_command(5800), Some(PendingCommand::Commit { cat: 1, idx: 2 }));

        // 9. Save reload calls `reset_session_state()` -> zero stale state leaks across saves.
        reset_session_state();
        assert!(!is_in_wardrobe());
        assert!(!ON_AM_TAB.load(Ordering::Acquire));
        assert_eq!(ACTIVE_CAT.load(Ordering::Acquire), u32::MAX);
        assert!(TAB_BAR_VISIBLE.load(Ordering::Acquire));
    }
}
