//! Native GTA VI (1.0.2.1) Safehouse Wardrobe Integration (`CAT_WARDROBE = 0xD1F7_F979`,
//! `NODE_WARDROBE = 0x8B4A_FEEF`, `CHAN_SHOP_MENU = 0x4CE0_2008`).
//!
//! Injects a native `"Appearance Menu"` tab (`0xA99E_3000`, completely disjoint from `bbc-mods`'s
//! `0xBEBE_xxxx` namespace) directly into Jason & Lucia's safehouse wardrobe so saved Appearance
//! Menu presets, body & genital hair controls, non-conflicting body parts & variants, starred
//! favorites, and quick NPC clothing outfits can be browsed, previewed, and equipped right inside
//! GTA VI's native wardrobe screen with native camera and lighting.
//!
//! Safety & True Coexistence (`bbc-mods` / `undress-wardrobe` / `vi_body` / `Extended Shops`):
//! - Uses cross-DLL `E9 rel32` / `FF 25 abs64` hook chaining (`detour_or_chain`, zero Windows
//!   imports via `viper_rt::win32::api()`) on all 3 sites (`RVA_TEXT_LOOKUP`, `RVA_UI_PUSH_EVENT`,
//!   `RVA_CAT_SUBCATS`), so `"Appearance Menu"` coexists side-by-side with `bbc-mods`'s
//!   `"Body Studio"`, `"Mandy and Vicki"`, and `"Naked"` options with zero double-hook corruption!
//! - Splices ONLY `TXT_TAB_AM` (`0xA99E_3000`) into/out of `NODE_WARDROBE.kids` (never truncating
//!   tabs added by external mods) and re-syncs the live `AM_TAB_IDX` & `TOTAL_TABS` after chaining
//!   to `orig_cat_subcats(...)` so RB/LB tab wraparound works across all tabs.
//! - Never executes outfit/streaming natives inside UI hooks: `hook_ui_push_event` only posts an
//!   atomic pending command that `Wardrobe::tick_native_wardrobe` drains safely on VIper's main
//!   script thread.

use alloc::string::String;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use viper::appearance::Item;

/// Disjoint hash namespace (`0xA99E_3000..=0xA99E_307F`) — never collides with `bbc-mods` (`0xBEBE_xxxx`).
pub const TXT_NAMESPACE_MASK: u32 = 0xFFFF_FF00;
pub const TXT_TAB_AM: u32 = 0xA99E_3000;
pub const TXT_ITEM_BASE: u32 = 0xA99E_3010;
pub const MAX_ENTRIES: usize = 96;
const LABEL_SLOTS: usize = 128;
const LABEL_CAP: usize = 96;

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
const _: () = assert!((TXT_ITEM_BASE & 0xFF) as usize + MAX_ENTRIES <= LABEL_SLOTS);

/// What selecting or hovering an entry inside the native `"Appearance Menu"` wardrobe tab does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NativeEntry {
    /// Strip all worn MetaPed `bodyshape*` morph pieces so external CBBE / `vi_body` presets
    /// never flash or fight old Appearance Menu body-shape morphs saved on the ped.
    ClearBodyShapeMorphs {
        label: String,
    },
    /// Shave / remove body & genital hair and persist `Removed` in `body_hair.txt`.
    ShaveBodyHair {
        label: String,
    },
    /// Cycle the next available piece or style/color in a specific MetaPed kind (body hair,
    /// genital hair, head hair, eyebrows, eyelashes, eyes, makeup, etc. — 100% CBBE-safe!).
    CycleKind {
        label: String,
        kind_hash: u32,
        /// If true, cycles color/variant styles on the currently worn piece of `kind_hash`
        /// before advancing to the next piece; if false, advances piece directly.
        cycle_variants: bool,
    },
    /// Cycle the color/style variant of the currently worn clothing item (CBBE-safe).
    CycleWornVariant {
        label: String,
    },
    /// Apply a saved file or launcher preset by path/name.
    Preset {
        label: String,
        path: String,
        launcher_idx: Option<usize>,
    },
    /// Equip a single favorited NPC/wardrobe clothing or non-CBBE body item.
    FavoriteItem {
        label: String,
        item: Item,
    },
    /// Equip a curated NPC clothing set (index into `Wardrobe::sets`).
    NpcSet {
        label: String,
        set_idx: usize,
    },
    /// Restore the character's original outfit from before Appearance Menu edits.
    RestoreOriginal {
        label: String,
    },
}

impl NativeEntry {
    pub fn label(&self) -> &str {
        match self {
            Self::ClearBodyShapeMorphs { label }
            | Self::ShaveBodyHair { label }
            | Self::CycleKind { label, .. }
            | Self::CycleWornVariant { label }
            | Self::Preset { label, .. }
            | Self::FavoriteItem { label, .. }
            | Self::NpcSet { label, .. }
            | Self::RestoreOriginal { label } => label,
        }
    }

    /// Returns `true` if hovering this row should trigger live 3D preview (false for action/cycle
    /// rows that only fire on explicit Select so scrolling down doesn't accidentally shave/cycle).
    pub fn preview_on_hover(&self) -> bool {
        matches!(
            self,
            Self::Preset { .. } | Self::FavoriteItem { .. } | Self::NpcSet { .. }
        )
    }
}

/// Pending action posted by `hook_ui_push_event` and drained on the VIper script thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PendingCommand {
    Preview(usize),
    Commit(usize),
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

const CMD_NONE: u32 = 0;
const CMD_PREVIEW: u32 = 1;
const CMD_COMMIT: u32 = 2;
const CMD_RESTORE: u32 = 3;

static ENABLED: AtomicBool = AtomicBool::new(true);
static INSTALLED: AtomicBool = AtomicBool::new(false);
static CHAINED: AtomicBool = AtomicBool::new(false);
static EXTERNAL_MOD: AtomicBool = AtomicBool::new(false);
static ENTRY_COUNT: AtomicU32 = AtomicU32::new(0);

static PENDING_KIND: AtomicU32 = AtomicU32::new(CMD_NONE);
static PENDING_IDX: AtomicU32 = AtomicU32::new(0);
static PENDING_AT_MS: AtomicU64 = AtomicU64::new(0);
static HAS_PENDING: AtomicBool = AtomicBool::new(false);

// Wardrobe UI state tracked across `hook_cat_subcats` and `hook_ui_push_event`.
static IN_WARDROBE: AtomicBool = AtomicBool::new(false);
static ON_AM_TAB: AtomicBool = AtomicBool::new(false);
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

// Static UTF-8 null-terminated label table served lock-free by `hook_text_lookup`.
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
    IN_WARDROBE.load(Ordering::Acquire)
}

/// Returns `true` if there is a pending command waiting for the script thread (fast 1-load check).
pub fn has_pending() -> bool {
    HAS_PENDING.load(Ordering::Acquire)
}

/// Updates whether the injected `"Appearance Menu"` tab is shown in the safehouse wardrobe.
pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Release);
    if !on {
        ON_AM_TAB.store(false, Ordering::Release);
        PREVIEW_DIRTY.store(false, Ordering::Release);
        set_tab_visibility(false);
    } else if TREE_INJECTED.load(Ordering::Acquire) && ENTRY_COUNT.load(Ordering::Acquire) > 0 {
        set_tab_visibility(true);
    }
}

/// Writes a null-terminated UTF-8 string into our static label buffer for `hash` (`0xA99E_30xx`).
pub fn set_label(hash: u32, text: &str) {
    if (hash & TXT_NAMESPACE_MASK) != TXT_TAB_AM {
        return;
    }
    let slot = (hash & 0xFF) as usize;
    if slot >= LABEL_SLOTS {
        return;
    }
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

/// Syncs the dynamic list of entries shown inside the native `"Appearance Menu"` safehouse tab.
pub fn sync_entries(entries: &[NativeEntry]) {
    set_label(TXT_TAB_AM, "Appearance Menu");
    let count = entries.len().min(MAX_ENTRIES);
    for (i, entry) in entries.iter().take(count).enumerate() {
        set_label(TXT_ITEM_BASE + i as u32, entry.label());
    }
    ENTRY_COUNT.store(count as u32, Ordering::Release);
    update_injected_count(count);
}

/// Polls and takes the next ready command (respecting the 140 ms hover preview debounce).
pub fn poll_command(now_ms: u64) -> Option<PendingCommand> {
    if !HAS_PENDING.load(Ordering::Acquire) {
        return None;
    }
    let at = PENDING_AT_MS.load(Ordering::Acquire);
    if now_ms < at {
        return None;
    }
    let kind = PENDING_KIND.swap(CMD_NONE, Ordering::AcqRel);
    let idx = PENDING_IDX.load(Ordering::Acquire) as usize;
    HAS_PENDING.store(false, Ordering::Release);
    match kind {
        CMD_PREVIEW => Some(PendingCommand::Preview(idx)),
        CMD_COMMIT => Some(PendingCommand::Commit(idx)),
        CMD_RESTORE => Some(PendingCommand::RestorePreview),
        _ => None,
    }
}

fn post_command(kind: u32, idx: u32, at_ms: u64) {
    PENDING_IDX.store(idx, Ordering::Release);
    PENDING_AT_MS.store(at_ms, Ordering::Release);
    PENDING_KIND.store(kind, Ordering::Release);
    HAS_PENDING.store(true, Ordering::Release);
}

/// Coexistence-safe tab visibility splice: adds or removes ONLY `TXT_TAB_AM` (`AM_TAB_NODE_PTR`)
/// from `NODE_WARDROBE.kids`, preserving any external mod tabs (`Body Studio`, `Mandy and Vicki`)
/// appended before or after ours!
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
            let mut next = alloc::vec::Vec::with_capacity(n + 1);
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
            // Shift subsequent tabs (e.g. `Body Studio` / `Mandy and Vicki`) left by 1 cleanly.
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

fn update_injected_count(count: usize) {
    let tab_ptr = AM_TAB_NODE_PTR.load(Ordering::Acquire);
    if tab_ptr >= 0x1_0000 {
        let clamped = count.min(MAX_ENTRIES) as u16;
        // SAFETY: `tab_ptr` is our leaked static `CatalogNode` with `cap_kids == MAX_ENTRIES`.
        unsafe {
            let tn = &mut *(tab_ptr as *mut CatalogNode);
            tn.num_kids = clamped;
        }
        set_tab_visibility(ENABLED.load(Ordering::Acquire) && clamped > 0);
    }
}

/// Removes ONLY `TXT_TAB_AM` from `NODE_WARDROBE.kids` cleanly on mod unload (preserving any
/// external mod tabs).
pub fn shutdown() {
    ENABLED.store(false, Ordering::Release);
    ON_AM_TAB.store(false, Ordering::Release);
    IN_WARDROBE.store(false, Ordering::Release);
    HAS_PENDING.store(false, Ordering::Release);
    set_tab_visibility(false);
}

/// Pure label lookup helper shared by `hook_text_lookup` and unit tests.
pub extern "system" fn lookup_local_label(hash: u32) -> *const u8 {
    if (hash & TXT_NAMESPACE_MASK) != TXT_TAB_AM {
        return core::ptr::null();
    }
    let slot = (hash & 0xFF) as usize;
    if slot >= LABEL_SLOTS || !LABEL_READY[slot].load(Ordering::Acquire) {
        return core::ptr::null();
    }
    // SAFETY: `LABEL_BUF[slot]` is static, null-terminated, and written before `LABEL_READY[slot]` Release.
    unsafe { (*core::ptr::addr_of!(LABEL_BUF))[slot].as_ptr() }
}

/// Builds a concise, ASCII-safe display label for a native wardrobe row (max 60 chars; strips
/// `<` and `>` because GTA VI's Scaleform text parser interprets angle brackets as XML tags).
pub fn format_row_label(prefix: &str, name: &str) -> String {
    let mut out = String::new();
    if !prefix.is_empty() {
        out.push_str(prefix);
        out.push_str(": ");
    }
    let clean: String = name
        .chars()
        .filter(|&c| c >= ' ' && c != '\x7f' && c != '<' && c != '>')
        .take(52)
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
    use alloc::vec::Vec;
    use core::ffi::c_void;
    use viper_rt::hooks;
    use viper_rt::sys;
    use viper_rt::win32::{
        self, MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, PAGE_READWRITE,
    };

    // Verified GTA VI 1.0.2.1 Wardrobe / SHOP_MENU RVAs & PIC prologues (0 RIP-relative bytes!).
    const RVA_CATALOG_TREE: usize = 0x0ABB_8E50;
    const RVA_CAT_FIND_ROOT: usize = 0x05EB_BD30;
    const RVA_CAT_SUBCATS: u32 = 0x03E9_B500;
    const RVA_UI_PUSH_EVENT: u32 = 0x01B9_6760;
    const RVA_TEXT_LOOKUP: u32 = 0x0375_D280;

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

    // Catalog & SHOP_MENU hashes verified against GTA VI 1.0.2.1.
    const CAT_WARDROBE: u32 = 0xD1F7_F979;
    const NODE_WARDROBE: u32 = 0x8B4A_FEEF;
    const NODE_OUTFITS: u32 = 0x0EBA_FD9B;
    const NODE_TOPS: u32 = 0xF037_FB2C;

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

    static ORIG_CAT_SUBCATS: AtomicUsize = AtomicUsize::new(0);
    static ORIG_UI_PUSH_EVENT: AtomicUsize = AtomicUsize::new(0);
    static ORIG_TEXT_LOOKUP: AtomicUsize = AtomicUsize::new(0);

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

                // Publish previous hook destination BEFORE redirecting `target`.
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
                let tramp = relay + 16; // 16-byte aligned trampoline inside our 64-byte slot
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

                // Publish trampoline BEFORE patching `target`.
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

    /// Chained `CTheText` lookup hook (`0x0375_D280`): resolves our disjoint `0xA99E_30xx`
    /// labels lock-free and forwards all other hashes (including `bbc-mods`'s `0xBEBE_xxxx`
    /// and stock GTA VI strings) to the previous hook or stock trampoline.
    unsafe extern "win64" fn hook_text_lookup(ctx: usize, hash: u32, flag: u32) -> *const u8 {
        if (hash & TXT_NAMESPACE_MASK) == TXT_TAB_AM {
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
            set_tab_visibility(show_tab && ENTRY_COUNT.load(Ordering::Acquire) > 0);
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

        // Borrow authentic metadata bytes from sibling `Tops` (or first sibling with children).
        let mut tab_meta = [0u8; 13];
        let mut leaf_meta = [0u8; 13];
        let mut donor_tab = 0usize;
        for i in 0..w_num as usize {
            if let Some(c) = rd::<usize>(w_kids + i * 8).filter(|&p| valid_ptr(p)) {
                let h = rd::<u32>(c).unwrap_or(0);
                // Already injected? Sync pointers and return.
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
            tab_meta = rd::<[u8; 13]>(donor_tab + 4).unwrap_or([0; 13]);
            leaf_meta = find_leaf_meta(donor_tab, 0).unwrap_or(tab_meta);
        }

        // Borrow authentic `ItemRef`s from non-Outfits tabs so every synthetic row passes
        // the wardrobe ownership check without forging hashes into savegames.
        let mut pool: Vec<[u8; 0x18]> = Vec::new();
        for i in 0..w_num as usize {
            if let Some(child) = rd::<usize>(w_kids + i * 8).filter(|&p| valid_ptr(p)) {
                if rd::<u32>(child) != Some(NODE_OUTFITS) {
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

        // Pre-allocate `MAX_ENTRIES` child nodes; active row count is controlled via `tab_node.num_kids`.
        let mut child_nodes: Vec<CatalogNode> = Vec::with_capacity(MAX_ENTRIES);
        for i in 0..MAX_ENTRIES {
            child_nodes.push(CatalogNode {
                hash: TXT_ITEM_BASE + i as u32,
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
        let children_leaked: &'static mut [CatalogNode] = Box::leak(child_nodes.into_boxed_slice());
        let mut child_ptrs: Vec<*mut CatalogNode> = Vec::with_capacity(MAX_ENTRIES);
        for node in children_leaked.iter_mut() {
            child_ptrs.push(node as *mut CatalogNode);
        }
        let child_ptrs_leaked: &'static mut [*mut CatalogNode] =
            Box::leak(child_ptrs.into_boxed_slice());

        let active_entries = (ENTRY_COUNT.load(Ordering::Acquire) as usize).min(MAX_ENTRIES) as u16;
        let tab_node: &'static mut CatalogNode = Box::leak(Box::new(CatalogNode {
            hash: TXT_TAB_AM,
            meta: tab_meta,
            _pad0: [0; 7],
            kids: child_ptrs_leaked.as_mut_ptr(),
            num_kids: active_entries,
            cap_kids: MAX_ENTRIES as u16,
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

        let visible = show_tab && active_entries > 0;
        if visible {
            set_tab_visibility(true);
        } else {
            refresh_live_tab_indices();
        }
        viper::log!(
            "wardrobe_native: injected 'Appearance Menu' tab into safehouse Wardrobe ({active_entries} entries, {pool_len} borrowed refs, tab_idx={}, total_tabs={}, chained={}, shown={visible})",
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

    fn leave_am_tab(restore_if_dirty: bool) {
        if ON_AM_TAB.swap(false, Ordering::AcqRel) {
            if restore_if_dirty && PREVIEW_DIRTY.swap(false, Ordering::AcqRel) {
                post_command(CMD_RESTORE, 0, sys::now_ms().saturating_add(160));
            } else {
                PREVIEW_DIRTY.store(false, Ordering::Release);
            }
        }
    }

    unsafe extern "win64" fn hook_cat_subcats(catalog: u32, path_arr: usize, flags: u32) -> usize {
        let mut resync_tabs = false;
        if catalog == CAT_WARDROBE {
            let show = ENABLED.load(Ordering::Acquire);
            sync_wardrobe_tree(show);
            let (count, elems) = read_path(path_arr);
            let now = sys::now_ms();
            if count == 1 && elems[0] == NODE_WARDROBE {
                resync_tabs = true;
                IN_WARDROBE.store(true, Ordering::Release);
                CUR_TAB.store(0, Ordering::Release);
                leave_am_tab(true);
            } else if count == 2 && elems[0] == NODE_WARDROBE && elems[1] == TXT_TAB_AM {
                let last_sw = LAST_TAB_SWITCH_MS.load(Ordering::Acquire);
                if show && IN_WARDROBE.load(Ordering::Acquire) && now.saturating_sub(last_sw) <= 250 {
                    refresh_live_tab_indices();
                    let am_idx = AM_TAB_IDX.load(Ordering::Acquire);
                    if am_idx != u32::MAX {
                        CUR_TAB.store(am_idx, Ordering::Release);
                    }
                    ON_AM_TAB.store(true, Ordering::Release);
                    FOCUSED_IDX.store(0, Ordering::Release);
                }
            } else if count >= 2 && elems[0] == NODE_WARDROBE && elems[1] != TXT_TAB_AM {
                let last_sw = LAST_TAB_SWITCH_MS.load(Ordering::Acquire);
                if count >= 3 || now.saturating_sub(last_sw) <= 250 {
                    leave_am_tab(true);
                }
            }
        } else if !ON_AM_TAB.load(Ordering::Acquire) && IN_WARDROBE.swap(false, Ordering::AcqRel) {
            leave_am_tab(false);
        }

        let orig: extern "win64" fn(u32, usize, u32) -> usize =
            core::mem::transmute(ORIG_CAT_SUBCATS.load(Ordering::Acquire));
        let ret = orig(catalog, path_arr, flags);
        if resync_tabs {
            // Re-sync live `AM_TAB_IDX` & `TOTAL_TABS` AFTER chained external mods (`vi_body` /
            // `undress-wardrobe`) finish appending their own tabs (`Body Studio`, `Mandy and Vicki`)!
            refresh_live_tab_indices();
        }
        ret
    }

    #[inline]
    fn is_select_hk(h: u32) -> bool {
        matches!(h, HK_SELECT_LO | HK_SELECT_KEPT)
    }

    #[inline]
    fn is_back_or_exit_hk(h: u32) -> bool {
        matches!(h, HK_BACK_LO | HK_BACK_KEPT | HK_EXIT_LO | HK_EXIT_KEPT)
    }

    #[inline]
    fn is_exit_hk(h: u32) -> bool {
        matches!(h, HK_EXIT_LO | HK_EXIT_KEPT)
    }

    unsafe extern "win64" fn hook_ui_push_event(
        mgr: usize,
        channel: u32,
        ev_ptr: *const [u32; 6],
    ) {
        if channel == CHAN_SHOP_MENU && ENABLED.load(Ordering::Acquire) && valid_ptr(ev_ptr as usize)
        {
            if let Some(ev) = rd::<[u32; 6]>(ev_ptr as usize) {
                let now = sys::now_ms();
                if (ev[0] == EV_ITEM_SELECTED && is_exit_hk(ev[2]))
                    || (matches!(ev[0], EV_SCREEN_HOTKEY | EV_HOTKEY_ACTION)
                        && (is_exit_hk(ev[1]) || is_exit_hk(ev[2])))
                {
                    IN_WARDROBE.store(false, Ordering::Release);
                    leave_am_tab(true);
                } else if matches!(ev[0], EV_ITEM_SELECTED | EV_ITEM_FOCUSED)
                    && ev[2] == TAB_GROUP_ID
                {
                    LAST_TAB_SWITCH_MS.store(now, Ordering::Release);
                    refresh_live_tab_indices();
                    let am_idx = AM_TAB_IDX.load(Ordering::Acquire);
                    CUR_TAB.store(ev[1], Ordering::Release);
                    if am_idx != u32::MAX && IN_WARDROBE.load(Ordering::Acquire) {
                        if ev[1] == am_idx {
                            ON_AM_TAB.store(true, Ordering::Release);
                            FOCUSED_IDX.store(0, Ordering::Release);
                        } else {
                            leave_am_tab(true);
                        }
                    }
                } else if matches!(ev[0], EV_TAB_NEXT | EV_TAB_PREV) {
                    LAST_TAB_SWITCH_MS.store(now, Ordering::Release);
                    refresh_live_tab_indices();
                    let am_idx = AM_TAB_IDX.load(Ordering::Acquire);
                    let total = TOTAL_TABS.load(Ordering::Acquire);
                    let prev = CUR_TAB.load(Ordering::Acquire);
                    if IN_WARDROBE.load(Ordering::Acquire) && total > 1 && prev < total {
                        let next = if ev[0] == EV_TAB_NEXT {
                            (prev + 1) % total
                        } else {
                            (prev + total - 1) % total
                        };
                        CUR_TAB.store(next, Ordering::Release);
                        if am_idx != u32::MAX && next == am_idx {
                            ON_AM_TAB.store(true, Ordering::Release);
                            FOCUSED_IDX.store(0, Ordering::Release);
                        } else {
                            leave_am_tab(true);
                        }
                    }
                } else if ON_AM_TAB.load(Ordering::Acquire) {
                    let count = ENTRY_COUNT.load(Ordering::Acquire);
                    match ev[0] {
                        EV_ITEM_FOCUSED if ev[2] != TAB_GROUP_ID => {
                            if ev[1] < count {
                                FOCUSED_IDX.store(ev[1], Ordering::Release);
                                PREVIEW_DIRTY.store(true, Ordering::Release);
                                post_command(CMD_PREVIEW, ev[1], now.saturating_add(140));
                            }
                        }
                        EV_ITEM_SELECTED if is_back_or_exit_hk(ev[2]) => {
                            leave_am_tab(true);
                        }
                        EV_ITEM_SELECTED => {
                            let idx = if ev[1] < count {
                                ev[1]
                            } else {
                                FOCUSED_IDX.load(Ordering::Acquire)
                            };
                            if idx < count {
                                // Debounce: GTA VI emits both `EV_ITEM_SELECTED` and `EV_SCREEN_HOTKEY(Select)`.
                                if now.saturating_sub(LAST_SELECT_MS.load(Ordering::Acquire)) >= 160 {
                                    LAST_SELECT_MS.store(now, Ordering::Release);
                                    PREVIEW_DIRTY.store(false, Ordering::Release);
                                    post_command(CMD_COMMIT, idx, now);
                                }
                                // Swallow so the wardrobe stays on our tab instead of drilling into borrowed refs.
                                return;
                            }
                        }
                        EV_SCREEN_HOTKEY | EV_HOTKEY_ACTION
                            if is_select_hk(ev[1]) || is_select_hk(ev[2]) =>
                        {
                            let idx = FOCUSED_IDX.load(Ordering::Acquire);
                            if idx < count {
                                if now.saturating_sub(LAST_SELECT_MS.load(Ordering::Acquire)) >= 160 {
                                    LAST_SELECT_MS.store(now, Ordering::Release);
                                    PREVIEW_DIRTY.store(false, Ordering::Release);
                                    post_command(CMD_COMMIT, idx, now);
                                }
                                return;
                            }
                        }
                        EV_SCREEN_HOTKEY | EV_HOTKEY_ACTION
                            if is_back_or_exit_hk(ev[1]) || is_back_or_exit_hk(ev[2]) =>
                        {
                            leave_am_tab(true);
                        }
                        _ => {}
                    }
                }
            }
        }

        let orig: extern "win64" fn(usize, u32, *const [u32; 6]) =
            core::mem::transmute(ORIG_UI_PUSH_EVENT.load(Ordering::Acquire));
        orig(mgr, channel, ev_ptr);
    }

    pub fn install(enabled: bool) {
        ENABLED.store(enabled, Ordering::Release);
        set_label(TXT_TAB_AM, "Appearance Menu");
        let base = hooks::game_base();
        let size = hooks::game_size();
        if base == 0 {
            return;
        }

        // Pre-verify ALL 3 sites are either pristine OR valid `E9`/`FF 25` hooks BEFORE patching
        // any byte so we never leave a partial hook set on an unknown game binary.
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

        if matches!(k_text, EntryKind::Mismatch)
            || matches!(k_push, EntryKind::Mismatch)
            || matches!(k_sub, EntryKind::Mismatch)
        {
            viper::log!(
                "wardrobe_native: unsupported entry bytes (text={k_text:?}, push={k_push:?}, subcats={k_sub:?}) — skipping safely"
            );
            return;
        }

        // SAFETY: all 3 sites passed strict prologue / `E9` / `FF 25` verification above.
        let m_text = match unsafe {
            detour_or_chain(
                base,
                size,
                RVA_TEXT_LOOKUP,
                PROLOGUE_TEXT_LOOKUP,
                hook_text_lookup as *const () as usize,
                &ORIG_TEXT_LOOKUP,
            )
        } {
            Ok(m) => m,
            Err(e) => {
                viper::log!("wardrobe_native: text_lookup hook failed: {e}");
                return;
            }
        };

        let m_push = match unsafe {
            detour_or_chain(
                base,
                size,
                RVA_UI_PUSH_EVENT,
                PROLOGUE_UI_PUSH_EVENT,
                hook_ui_push_event as *const () as usize,
                &ORIG_UI_PUSH_EVENT,
            )
        } {
            Ok(m) => m,
            Err(e) => {
                viper::log!("wardrobe_native: ui_push_event hook failed: {e}");
                return;
            }
        };

        let m_sub = match unsafe {
            detour_or_chain(
                base,
                size,
                RVA_CAT_SUBCATS,
                PROLOGUE_CAT_SUBCATS,
                hook_cat_subcats as *const () as usize,
                &ORIG_CAT_SUBCATS,
            )
        } {
            Ok(m) => m,
            Err(e) => {
                viper::log!("wardrobe_native: cat_subcats hook failed: {e}");
                return;
            }
        };

        CHAINED.store(any_external, Ordering::Release);
        INSTALLED.store(true, Ordering::Release);
        viper::log!(
            "wardrobe_native: safehouse Wardrobe integration active (tab=0x{TXT_TAB_AM:08X}, text={m_text}, push={m_push}, subcats={m_sub}, external_coexist={any_external}, enabled={enabled})"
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
        assert_eq!(
            (TXT_ITEM_BASE + MAX_ENTRIES as u32 - 1) & TXT_NAMESPACE_MASK,
            TXT_TAB_AM
        );
    }

    #[test]
    fn classify_entry_bytes_handles_fresh_e9_ff25_and_mismatch() {
        let target: usize = 0x1_4375_D280;
        let expected: [u8; 12] = [0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x40, 0x45, 0x31, 0xC9, 0x31, 0xF6];

        // 1. Pristine stock bytes -> Fresh
        let mut buf = [0u8; 16];
        buf[..12].copy_from_slice(&expected);
        assert_eq!(classify_entry_bytes(&buf, &expected, target), EntryKind::Fresh);

        // 2. Existing 5-byte `E9 rel32` (bbc-mods / vi_body / MinHook) -> ChainedE9(prev_dest)
        let prev_dest: usize = target + 0x12_3450;
        let e9 = encode_e9(target, prev_dest).expect("in rel32 range");
        let mut e9_buf = [0xCCu8; 16];
        e9_buf[..5].copy_from_slice(&e9);
        assert_eq!(
            classify_entry_bytes(&e9_buf, &expected, target),
            EntryKind::ChainedE9(prev_dest)
        );

        // Negative displacement (relay allocated below image base)
        let prev_lo: usize = target - 0x40_0000;
        let e9_lo = encode_e9(target, prev_lo).expect("negative rel32 in range");
        e9_buf[..5].copy_from_slice(&e9_lo);
        assert_eq!(
            classify_entry_bytes(&e9_buf, &expected, target),
            EntryKind::ChainedE9(prev_lo)
        );

        // 3. Existing 14-byte `FF 25 abs64` -> ChainedFf25(prev_dest)
        let abs_dest: usize = 0x7FF8_1234_5678;
        let ff25 = encode_ff25(abs_dest);
        let mut ff_buf = [0x90u8; 16];
        ff_buf[..14].copy_from_slice(&ff25);
        assert_eq!(
            classify_entry_bytes(&ff_buf, &expected, target),
            EntryKind::ChainedFf25(abs_dest)
        );

        // 4. Unknown bytes -> Mismatch
        let garbage = [0x48u8; 16];
        assert_eq!(
            classify_entry_bytes(&garbage, &expected, target),
            EntryKind::Mismatch
        );
    }

    #[test]
    fn label_table_strips_scaleform_tags_and_pending_command_round_trip() {
        assert_eq!(format_row_label("Hair", "<Body> & Style"), "Hair: Body & Style");
        let entries = vec![
            NativeEntry::ShaveBodyHair {
                label: format_row_label("Body Hair", "Shave / Remove All"),
            },
            NativeEntry::CycleKind {
                label: format_row_label("Genital Hair", "Next Style"),
                kind_hash: 0x8C8F_5410,
                cycle_variants: false,
            },
            NativeEntry::Preset {
                label: format_row_label("Preset", "Beach Look"),
                path: String::from("Beach Look"),
                launcher_idx: None,
            },
            NativeEntry::FavoriteItem {
                label: format_row_label("Fav", "Leather Jacket"),
                item: Item { hash: 0x1234_5678, variant: 0x9ABC_DEF0 },
            },
        ];
        assert!(!entries[0].preview_on_hover());
        assert!(!entries[1].preview_on_hover());
        assert!(entries[2].preview_on_hover());
        assert!(entries[3].preview_on_hover());

        sync_entries(&entries);

        let tab_ptr = lookup_local_label(TXT_TAB_AM);
        assert!(!tab_ptr.is_null());
        for i in 0..entries.len() as u32 {
            assert!(!lookup_local_label(TXT_ITEM_BASE + i).is_null());
        }
        assert!(lookup_local_label(0xBEBE_3000).is_null());
        assert!(lookup_local_label(0xBEBE_6000).is_null());

        post_command(CMD_PREVIEW, 2, 500);
        assert!(has_pending());
        assert_eq!(poll_command(400), None);
        assert_eq!(poll_command(500), Some(PendingCommand::Preview(2)));
        assert!(!has_pending());
    }
}
