//! Native GTA VI (1.0.2.1) Safehouse Wardrobe Integration (`CAT_WARDROBE = 0xD1F7_F979`,
//! `NODE_WARDROBE = 0x8B4A_FEEF`, `CHAN_SHOP_MENU = 0x4CE0_2008`).
//!
//! Injects a native `"Appearance Menu"` tab (`0xA99E_3000`, completely disjoint from `bbc-mods`'s
//! `0xBEBE_xxxx` namespace) directly into Jason & Lucia's safehouse wardrobe so saved Appearance
//! Menu presets, starred NPC & wardrobe clothing favorites, and quick NPC clothing outfits can be
//! browsed, previewed, and equipped right inside GTA VI's native wardrobe screen with native
//! camera and lighting.
//!
//! Safety & Coexistence (`bbc-mods` / `undress-wardrobe` / `Extended Shops`):
//! - Before patching any function, checks `viper_rt::hooks::is_prologue_patched` on all 3 sites
//!   (`RVA_CAT_SUBCATS`, `RVA_UI_PUSH_EVENT`, `RVA_TEXT_LOOKUP`). If another wardrobe/shop mod
//!   already detoured any of them, yields cleanly with zero double-hooks and zero crashes.
//! - Never executes outfit/streaming natives inside UI hooks: `hook_ui_push_event` only posts an
//!   atomic pending command that `Wardrobe::tick_native_wardrobe` drains safely on VIper's main
//!   script thread.
//! - Cleanly hides the injected tab (`wn.num_kids = orig_kids`) when disabled or unloaded.

use alloc::string::String;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use viper::appearance::Item;

/// Disjoint hash namespace (`0xA99E_3000..=0xA99E_307F`) — never collides with `bbc-mods` (`0xBEBE_xxxx`).
pub const TXT_NAMESPACE_MASK: u32 = 0xFFFF_FF00;
pub const TXT_TAB_AM: u32 = 0xA99E_3000;
pub const TXT_ITEM_BASE: u32 = 0xA99E_3010;
pub const MAX_ENTRIES: usize = 64;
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
    /// Apply a saved file or launcher preset by path/name.
    Preset {
        label: String,
        path: String,
        launcher_idx: Option<usize>,
    },
    /// Equip a single favorited NPC/wardrobe clothing item (respecting `replace` / `details`).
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
            Self::Preset { label, .. }
            | Self::FavoriteItem { label, .. }
            | Self::NpcSet { label, .. }
            | Self::RestoreOriginal { label } => label,
        }
    }
}

/// Pending action posted by `hook_ui_push_event` and drained on the VIper script thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PendingCommand {
    Preview(usize),
    Commit(usize),
    RestorePreview,
}

const CMD_NONE: u32 = 0;
const CMD_PREVIEW: u32 = 1;
const CMD_COMMIT: u32 = 2;
const CMD_RESTORE: u32 = 3;

static ENABLED: AtomicBool = AtomicBool::new(true);
static INSTALLED: AtomicBool = AtomicBool::new(false);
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
static ORIG_KIDS: AtomicU32 = AtomicU32::new(0);
static WARDROBE_NODE_PTR: AtomicUsize = AtomicUsize::new(0);
static AM_TAB_NODE_PTR: AtomicUsize = AtomicUsize::new(0);
static TREE_INJECTED: AtomicBool = AtomicBool::new(false);
static LAST_TAB_SWITCH_MS: AtomicU64 = AtomicU64::new(0);

// Static UTF-8 null-terminated label table served lock-free by `hook_text_lookup`.
static mut LABEL_BUF: [[u8; LABEL_CAP]; LABEL_SLOTS] = [[0u8; LABEL_CAP]; LABEL_SLOTS];
static LABEL_READY: [AtomicBool; LABEL_SLOTS] = [const { AtomicBool::new(false) }; LABEL_SLOTS];

/// Returns `true` if our native safehouse wardrobe hooks are installed.
pub fn is_installed() -> bool {
    INSTALLED.load(Ordering::Acquire)
}

/// Returns `true` if an external wardrobe/shop mod (`bbc-mods` / `Extended Shops`) was detected.
pub fn external_wardrobe_detected() -> bool {
    EXTERNAL_MOD.load(Ordering::Acquire)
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

fn set_tab_visibility(show: bool) {
    if !TREE_INJECTED.load(Ordering::Acquire) {
        return;
    }
    let wn_ptr = WARDROBE_NODE_PTR.load(Ordering::Acquire);
    let orig = ORIG_KIDS.load(Ordering::Acquire) as u16;
    if wn_ptr >= 0x1_0000 && orig > 0 {
        // SAFETY: `wn_ptr` is the verified live `NODE_WARDROBE` whose `kids` buffer has capacity `orig + 1`.
        unsafe {
            let wn = &mut *(wn_ptr as *mut CatalogNode);
            wn.num_kids = if show { orig + 1 } else { orig };
        }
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

/// Restores `NODE_WARDROBE.num_kids` cleanly on mod unload.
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

/// Builds a concise, ASCII-safe display label for a native wardrobe row (max 60 chars).
pub fn format_row_label(prefix: &str, name: &str) -> String {
    let mut out = String::new();
    if !prefix.is_empty() {
        out.push_str(prefix);
        out.push_str(": ");
    }
    let clean: String = name
        .chars()
        .filter(|&c| c >= ' ' && c != '\x7f')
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
    use alloc::vec::Vec;
    use core::ffi::c_void;
    use viper_rt::hooks;
    use viper_rt::sys;

    // Verified GTA VI 1.0.2.1 Wardrobe / SHOP_MENU RVAs & prologues.
    const RVA_CATALOG_TREE: usize = 0x0ABB_8E50;
    const RVA_CAT_FIND_ROOT: usize = 0x05EB_BD30;
    const RVA_CAT_SUBCATS: u32 = 0x03E9_B500;
    const RVA_UI_PUSH_EVENT: u32 = 0x01B9_6760;
    const RVA_TEXT_LOOKUP: u32 = 0x0375_D280;
    const RVA_TEXT_LOOKUP_HELPER: usize = 0x0375_80D0;
    const RVA_TEXT_LOOKUP_RESUME: usize = 0x0375_D291;

    const PROLOGUE_CAT_SUBCATS: &[u8] = &[
        0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC,
        0x58,
    ];
    const PROLOGUE_UI_PUSH_EVENT: &[u8] = &[
        0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC,
        0x78, 0x01, 0x00, 0x00,
    ];
    const PROLOGUE_TEXT_LOOKUP: &[u8] = &[
        0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x40, 0x45, 0x31, 0xC9, 0x31, 0xF6, 0xE8, 0x3F, 0xAE,
        0xFF, 0xFF,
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
    static TEXT_HELPER_ADDR: AtomicUsize = AtomicUsize::new(0);
    static TEXT_RESUME_ADDR: AtomicUsize = AtomicUsize::new(0);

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

    #[unsafe(naked)]
    unsafe extern "system" fn text_lookup_wrapper() {
        core::arch::naked_asm!(
            "mov eax, edx",
            "and eax, 0xFFFFFF00",
            "cmp eax, 0xA99E3000",
            "jne 2f",
            "push rcx",
            "push rdx",
            "push r8",
            "push r9",
            "push r10",
            "push r11",
            "sub rsp, 0x28",
            "mov ecx, edx",
            "call {lookup_local}",
            "add rsp, 0x28",
            "pop r11",
            "pop r10",
            "pop r9",
            "pop r8",
            "pop rdx",
            "pop rcx",
            "test rax, rax",
            "jnz 3f",
            "2:",
            "push rsi",
            "push rdi",
            "push rbx",
            "sub rsp, 0x40",
            "xor r9d, r9d",
            "xor esi, esi",
            "call qword ptr [rip + {text_helper}]",
            "jmp qword ptr [rip + {text_resume}]",
            "3:",
            "ret",
            lookup_local = sym lookup_local_label,
            text_helper = sym TEXT_HELPER_ADDR,
            text_resume = sym TEXT_RESUME_ADDR,
        );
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
                // Already injected? Avoid duplicating.
                if h == TXT_TAB_AM {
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

        let mut new_kids: Vec<*mut CatalogNode> = Vec::with_capacity(w_num as usize + 1);
        for i in 0..w_num as usize {
            let Some(p) = rd::<usize>(w_kids + i * 8) else { return };
            new_kids.push(p as *mut CatalogNode);
        }
        new_kids.push(tab_node_ptr);
        let new_kids_leaked: &'static mut [*mut CatalogNode] =
            Box::leak(new_kids.into_boxed_slice());

        let visible = show_tab && active_entries > 0;
        // SAFETY: `wardrobe_ptr` is the live `NODE_WARDROBE` `CatalogNode` (`0x38` bytes),
        // mutated on the script thread inside `GET_CATALOG_SUBCATEGORIES`.
        unsafe {
            let wn = &mut *(wardrobe_ptr as *mut CatalogNode);
            wn.kids = new_kids_leaked.as_mut_ptr();
            wn.cap_kids = w_num + 1;
            wn.num_kids = if visible { w_num + 1 } else { w_num };
        }

        WARDROBE_NODE_PTR.store(wardrobe_ptr, Ordering::Release);
        AM_TAB_NODE_PTR.store(tab_node_ptr as usize, Ordering::Release);
        ORIG_KIDS.store(u32::from(w_num), Ordering::Release);
        AM_TAB_IDX.store(u32::from(w_num), Ordering::Release);
        TREE_INJECTED.store(true, Ordering::Release);
        viper::log!(
            "wardrobe_native: injected 'Appearance Menu' tab into safehouse Wardrobe ({active_entries} entries, {pool_len} borrowed refs, orig_tabs={w_num}, shown={visible})"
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
        if catalog == CAT_WARDROBE {
            let show = ENABLED.load(Ordering::Acquire);
            sync_wardrobe_tree(show);
            let (count, elems) = read_path(path_arr);
            let now = sys::now_ms();
            if count == 1 && elems[0] == NODE_WARDROBE {
                IN_WARDROBE.store(true, Ordering::Release);
                CUR_TAB.store(0, Ordering::Release);
                leave_am_tab(true);
            } else if count == 2 && elems[0] == NODE_WARDROBE && elems[1] == TXT_TAB_AM {
                let last_sw = LAST_TAB_SWITCH_MS.load(Ordering::Acquire);
                if show && IN_WARDROBE.load(Ordering::Acquire) && now.saturating_sub(last_sw) <= 200 {
                    let am_idx = AM_TAB_IDX.load(Ordering::Acquire);
                    if am_idx != u32::MAX {
                        CUR_TAB.store(am_idx, Ordering::Release);
                    }
                    ON_AM_TAB.store(true, Ordering::Release);
                    FOCUSED_IDX.store(0, Ordering::Release);
                }
            } else if count >= 2 && elems[0] == NODE_WARDROBE && elems[1] != TXT_TAB_AM {
                let last_sw = LAST_TAB_SWITCH_MS.load(Ordering::Acquire);
                if count >= 3 || now.saturating_sub(last_sw) <= 200 {
                    leave_am_tab(true);
                }
            }
        } else if IN_WARDROBE.swap(false, Ordering::AcqRel) {
            leave_am_tab(false);
        }

        let orig: extern "win64" fn(u32, usize, u32) -> usize =
            core::mem::transmute(ORIG_CAT_SUBCATS.load(Ordering::Acquire));
        orig(catalog, path_arr, flags)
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
                if (ev[0] == EV_ITEM_SELECTED && is_exit_hk(ev[2]))
                    || (matches!(ev[0], EV_SCREEN_HOTKEY | EV_HOTKEY_ACTION)
                        && (is_exit_hk(ev[1]) || is_exit_hk(ev[2])))
                {
                    IN_WARDROBE.store(false, Ordering::Release);
                    leave_am_tab(true);
                } else if matches!(ev[0], EV_ITEM_SELECTED | EV_ITEM_FOCUSED)
                    && ev[2] == TAB_GROUP_ID
                {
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
                    let now = sys::now_ms();
                    LAST_TAB_SWITCH_MS.store(now, Ordering::Release);
                    let am_idx = AM_TAB_IDX.load(Ordering::Acquire);
                    let orig = ORIG_KIDS.load(Ordering::Acquire);
                    let total = if am_idx != u32::MAX && ENTRY_COUNT.load(Ordering::Acquire) > 0 {
                        am_idx + 1
                    } else {
                        orig
                    };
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
                                post_command(
                                    CMD_PREVIEW,
                                    ev[1],
                                    sys::now_ms().saturating_add(140),
                                );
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
                                PREVIEW_DIRTY.store(false, Ordering::Release);
                                post_command(CMD_COMMIT, idx, sys::now_ms());
                                // Swallow so the wardrobe stays on our tab instead of drilling into borrowed refs.
                                return;
                            }
                        }
                        EV_SCREEN_HOTKEY | EV_HOTKEY_ACTION
                            if is_select_hk(ev[1]) || is_select_hk(ev[2]) =>
                        {
                            let idx = FOCUSED_IDX.load(Ordering::Acquire);
                            if idx < count {
                                PREVIEW_DIRTY.store(false, Ordering::Release);
                                post_command(CMD_COMMIT, idx, sys::now_ms());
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

        // Check all 3 prologues BEFORE touching any memory so we never partially hook or
        // collide with `bbc-mods` (`undress-wardrobe` / `vi_body`) or `Extended Shops`.
        let subcats_patched = unsafe {
            hooks::is_prologue_patched(base, size, RVA_CAT_SUBCATS, PROLOGUE_CAT_SUBCATS)
        };
        let push_patched = unsafe {
            hooks::is_prologue_patched(base, size, RVA_UI_PUSH_EVENT, PROLOGUE_UI_PUSH_EVENT)
        };
        let text_patched = unsafe {
            hooks::is_prologue_patched(base, size, RVA_TEXT_LOOKUP, PROLOGUE_TEXT_LOOKUP)
        };
        if subcats_patched || push_patched || text_patched {
            EXTERNAL_MOD.store(true, Ordering::Release);
            viper::log!(
                "wardrobe_native: external wardrobe/shop mod detected (subcats={subcats_patched}, push={push_patched}, text={text_patched}) — yielding cleanly with zero conflict"
            );
            return;
        }

        TEXT_HELPER_ADDR.store(base + RVA_TEXT_LOOKUP_HELPER, Ordering::Release);
        TEXT_RESUME_ADDR.store(base + RVA_TEXT_LOOKUP_RESUME, Ordering::Release);

        // SAFETY: all 3 prologues are byte-verified against GTA VI 1.0.2.1.
        let r_text = unsafe {
            hooks::detour_prologue(
                base,
                size,
                RVA_TEXT_LOOKUP,
                PROLOGUE_TEXT_LOOKUP,
                text_lookup_wrapper as *const c_void,
                None,
            )
        };
        if !matches!(r_text, Ok(Some(_))) {
            viper::log!("wardrobe_native: text_lookup hook skipped: {r_text:?}");
            return;
        }

        let r_push = unsafe {
            hooks::detour_prologue(
                base,
                size,
                RVA_UI_PUSH_EVENT,
                PROLOGUE_UI_PUSH_EVENT,
                hook_ui_push_event as *const c_void,
                Some(&ORIG_UI_PUSH_EVENT),
            )
        };
        if !matches!(r_push, Ok(Some(_))) {
            viper::log!("wardrobe_native: ui_push_event hook skipped: {r_push:?}");
            return;
        }

        let r_sub = unsafe {
            hooks::detour_prologue(
                base,
                size,
                RVA_CAT_SUBCATS,
                PROLOGUE_CAT_SUBCATS,
                hook_cat_subcats as *const c_void,
                Some(&ORIG_CAT_SUBCATS),
            )
        };
        if !matches!(r_sub, Ok(Some(_))) {
            viper::log!("wardrobe_native: cat_subcats hook skipped: {r_sub:?}");
            return;
        }

        INSTALLED.store(true, Ordering::Release);
        viper::log!(
            "wardrobe_native: safehouse Wardrobe integration active (tab=0x{TXT_TAB_AM:08X}, enabled={enabled})"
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

/// Installs the native safehouse wardrobe hooks (yields cleanly if `bbc-mods` / Extended Shops already hooked them).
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
        assert_eq!((TXT_ITEM_BASE + MAX_ENTRIES as u32 - 1) & TXT_NAMESPACE_MASK, TXT_TAB_AM);
    }

    #[test]
    fn label_table_and_pending_command_round_trip() {
        let entries = vec![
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
        sync_entries(&entries);

        let tab_ptr = lookup_local_label(TXT_TAB_AM);
        assert!(!tab_ptr.is_null());
        let row0_ptr = lookup_local_label(TXT_ITEM_BASE);
        assert!(!row0_ptr.is_null());
        let row1_ptr = lookup_local_label(TXT_ITEM_BASE + 1);
        assert!(!row1_ptr.is_null());
        assert!(lookup_local_label(0xBEBE_3000).is_null());

        post_command(CMD_PREVIEW, 1, 500);
        assert!(has_pending());
        assert_eq!(poll_command(400), None);
        assert_eq!(poll_command(500), Some(PendingCommand::Preview(1)));
        assert!(!has_pending());
    }
}
