//! Fast `250 ms` reactive fallback-outfit & anchor watchdog + chained `0x0277_8520`
//! (`S_APPLY_OUTFIT`) read-only external-apply observer + Modmee `T-BB10` partial-snapshot guard.
//!
//! Solves GTA VI's stock fallback outfit plague (sudden swap to blue jeans + black tank top after
//! Wardrobe/Intimacy/cutscene exit or 0-wearable strip) while keeping 100% coexistence with
//! `bbc-mods`, `vi_body.dll`, `mandy_overhaul.dll`, and `viper-outfit-lock` via a strict 3-strike
//! loop breaker.

use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use viper::appearance::Item;

use crate::anchor;

/// Minimum item count for a complete protagonist `Outfit::of` snapshot (`T-BB10` partial-snapshot
/// guard — never pass a 0..3 item mid-stream snapshot into `fast::apply`).
pub const MIN_COMPLETE_SNAPSHOT_ITEMS: usize = 4;

/// Maximum consecutive reactive fallback restores before tripping the loop breaker so we can never
/// tug-of-war with `bbc-mods` or `viper-outfit-lock`.
pub const MAX_FALLBACK_STRIKES: u8 = 3;

/// Minimum cooldown between reactive fallback restores (ms).
pub const FALLBACK_RESTORE_COOLDOWN_MS: u64 = 1_200;

/// Streaming window after an external `0x0277_8520` (`S_APPLY_OUTFIT`) call during which a
/// newly streamed-in forced fallback outfit (e.g. motel doorway clothing threshold) is still
/// recognized and reverted (GTA VI streams fallback drawables asynchronously over ~150..800 ms!).
pub const EXTERNAL_APPLY_WINDOW_MS: u64 = 2_500;

/// Returns `true` for small accessories, jewelry, piercings, headwear, eyewear, gloves, and nails
/// that GTA VI often KEEPS equipped across a motel-exit forced fallback swap.
///
/// Excluding these when comparing core clothing (`prev_core` vs `cur_core`) ensures that stripping
/// naked while still wearing earrings/rings/piercings/anchors (`prev_core = []`) and walking out of
/// the motel (`cur_core = [SHIRT, PANTS, SHOES]`) is ALWAYS caught as a forced fallback swap!
pub const fn is_accessory_or_piercing_kind(kind: u32) -> bool {
    if anchor::is_piercing_kind(kind) {
        return true;
    }
    matches!(
        kind,
        0x7939_AA29 // rings
            | 0xC612_EE21 // anklets
            | 0xE42F_A6F7 // bracelets
            | 0x192E_2C0B // bracelets_left
            | 0x7FE8_4E9E // watches
            | 0x284F_1925 // necklaces
            | 0x30A1_9102 // bodychains
            | 0xD49A_5421 // shades
            | 0xAA76_2282 // specs / glasses
            | 0x9925_C067 // hats
            | 0x119F_1244 // helmets
            | 0xB8F8_D0AE // headwear_shared
            | 0xEABE_0032 // gloves
            | 0x2BBA_24D3 // beltbuckles
            | 0xF833_735A // pins
            | 0xF964_BFB7 // tags
            | 0x3F7F_3587 // badges
            | 0x5374_A87E // patches
            | 0x759F_6B52 // masks
            | 0x560B_FB65 // fingernails
            | 0xC8BC_4E01 // toenails
    )
}

/// Coarse outerwear clothing category for distinguishing GTA VI's forced motel-exit fallback
/// outfit (`Top + Bottoms + Shoes`, spanning `>= 2` distinct outerwear categories) from single-slot
/// `UNDRESS` Clothes Wheel put-backs (e.g. `Underwear` = `undies` + `basebottoms`, or `Bra /
/// Pasties` = `bras` + `basetops`, or `Top` = `shirts` + `jackets`, each spanning `<= 1` outerwear
/// category).
pub const fn outerwear_category_bit(kind: u32) -> u8 {
    match kind {
        // Tops (`bit 0`)
        0x1B3E_549C // shirts
            | 0xB717_4333 // tshirts
            | 0xC2F6_269A // tshirt
            | 0x3F50_F104 // tanktops
            | 0x690F_FEE0 // sweatshirts
            | 0x70D4_BE6A // hoodies
            | 0xB82D_0DBA // jackets
            | 0xAC64_1C9A // gilets
            | 0x96B7_9275 // bodice
            | 0xBF71_8B3A // wraps
            => 1 << 0,
        // Bottoms (`bit 1`)
        0x1D4C_528A // pants
            | 0x9173_11A8 // shorts
            | 0xA0E3_AB7F // skirts
            => 1 << 1,
        // Shoes (`bit 2`)
        0xD7C6_BADD // shoes
            | 0x777E_C6EF // boots
            | 0x7B42_0F92 // socks
            => 1 << 2,
        // Underwear / base layers (`undies`, `bras`, `lingerie`, `basetops`, `basebottoms`) and
        // non-outerwear slots never contribute an outerwear category bit.
        _ => 0,
    }
}

/// Returns `true` iff `cur_core` looks like GTA VI's forced multi-category fallback outfit
/// (e.g. stock tank/shirt + jeans/pants + shoes -> `>= 2` distinct outerwear categories).
/// Single-slot `UNDRESS` put-backs (Underwear, Bra/Pasties, Top, Bottoms, Shoes) always span
/// `<= 1` outerwear category and therefore return `false`.
pub fn is_multi_category_outerwear<K>(cur_core: &[u32], kind_of: &K) -> bool
where
    K: Fn(u32) -> Option<u32>,
{
    let mut mask: u8 = 0;
    for &h in cur_core {
        if let Some(kind) = kind_of(h) {
            mask |= outerwear_category_bit(kind);
        }
    }
    mask.count_ones() >= 2
}

/// Returns `true` iff `items` looks like a complete protagonist outfit snapshot (Modmee `T-BB10`
/// guard): at least `MIN_COMPLETE_SNAPSHOT_ITEMS` non-zero items AND at least one recognized core
/// identity piece (head/body/hair) when `catalog_ready` is true.
pub fn has_core_identity_pieces<I>(
    items: &[Item],
    catalog_ready: bool,
    is_identity: I,
) -> bool
where
    I: Fn(u32) -> bool,
{
    let non_zero = items.iter().filter(|i| i.hash != 0).count();
    if non_zero < MIN_COMPLETE_SNAPSHOT_ITEMS {
        return false;
    }
    if !catalog_ready {
        return true;
    }
    items.iter().any(|i| i.hash != 0 && is_identity(i.hash))
}

/// Returns `true` iff `prev` and `cur` belong to the same character body identity (not a
/// `bbc-mods` Lucia <-> Mandy <-> Vicki character swap where core body/head pieces change).
pub fn same_body_identity<I>(prev: &[Item], cur: &[Item], is_identity: I) -> bool
where
    I: Fn(u32) -> bool,
{
    let prev_mandy = prev.iter().any(|i| crate::sliders::MANDY_BODY_PIECES.contains(&i.hash));
    let cur_mandy = cur.iter().any(|i| crate::sliders::MANDY_BODY_PIECES.contains(&i.hash));
    if prev_mandy != cur_mandy {
        return false;
    }
    let prev_vicki = prev.iter().any(|i| crate::sliders::VICKI_BODY_PIECES.contains(&i.hash));
    let cur_vicki = cur.iter().any(|i| crate::sliders::VICKI_BODY_PIECES.contains(&i.hash));
    if prev_vicki != cur_vicki {
        return false;
    }
    let prev_ids: Vec<u32> = prev
        .iter()
        .filter(|i| i.hash != 0 && is_identity(i.hash))
        .map(|i| i.hash)
        .collect();
    if prev_ids.is_empty() {
        return true;
    }
    let shared = prev_ids
        .iter()
        .filter(|&&h| cur.iter().any(|c| c.hash == h))
        .count();
    shared * 2 >= prev_ids.len()
}

/// Decision emitted by [`FallbackWatchdog::evaluate`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FallbackAction {
    /// Current outfit has valid body/identity pieces but `0` wearable anti-reset items: attach a
    /// tiny resident `bbc-safe` anchor immediately.
    AttachAnchor,
    /// Current outfit suffered a sudden forced fallback swap after an external apply: restore the
    /// last verified valid outfit snapshot (`Vec<Item>`).
    RestoreLastValid(Vec<Item>),
}

#[derive(Clone, Debug, Default)]
struct LeadWatchState {
    model: u64,
    last_valid: Option<Vec<Item>>,
    last_valid_had_wearables: bool,
    strikes: u8,
    tripped: bool,
    last_restore_ms: u64,
}

/// Per-protagonist (`0 = Jason`, `1 = Lucia`) fast reactive fallback watchdog with 3-strike
/// anti-tug-of-war loop breaker.
#[derive(Clone, Debug, Default)]
pub struct FallbackWatchdog {
    leads: [LeadWatchState; 2],
    last_seen_ext_gen: u32,
    last_ext_trigger_ms: u64,
}

impl FallbackWatchdog {
    /// Resets watchdog state for `slot` (e.g. on save reload or protagonist switch).
    pub fn reset_slot(&mut self, slot: usize) {
        if let Some(st) = self.leads.get_mut(slot) {
            *st = LeadWatchState::default();
        }
    }

    /// Resets both slots and syncs the external-apply generation counter.
    pub fn reset_all(&mut self) {
        self.leads = [LeadWatchState::default(), LeadWatchState::default()];
        self.last_seen_ext_gen = external_apply_gen();
        self.last_ext_trigger_ms = 0;
    }

    /// Records a player-initiated or confirmed-valid outfit snapshot, resetting the strike counter.
    pub fn record_valid_outfit<K, I>(
        &mut self,
        slot: usize,
        model: u64,
        items: &[Item],
        catalog_ready: bool,
        kind_of: K,
        is_identity: I,
    ) where
        K: Fn(u32) -> Option<u32>,
        I: Fn(u32) -> bool,
    {
        let Some(st) = self.leads.get_mut(slot) else { return };
        if model == 0 || !has_core_identity_pieces(items, catalog_ready, &is_identity) {
            return;
        }
        let has_wearable = anchor::has_anti_reset_item(items, &kind_of, &is_identity);
        if st.model != model {
            st.model = model;
            st.strikes = 0;
            st.tripped = false;
        }
        st.last_valid = Some(items.to_vec());
        st.last_valid_had_wearables = has_wearable;
        st.strikes = 0;
        st.tripped = false;
    }

    /// Returns whether the 3-strike loop breaker is currently tripped for `slot`.
    pub fn is_tripped(&self, slot: usize) -> bool {
        self.leads.get(slot).is_some_and(|s| s.tripped)
    }

    /// Returns whether `slot` has recorded at least one valid outfit baseline.
    pub fn has_baseline(&self, slot: usize) -> bool {
        self.leads.get(slot).is_some_and(|s| s.last_valid.is_some())
    }

    /// Evaluates the live ped snapshot on the fast `250 ms` reactive watchdog tick.
    ///
    /// - `ext_gen`: current `external_apply_gen()` from the chained `0x0277_8520` observer.
    /// - `just_exited_wardrobe_or_scene`: `true` right after leaving Safehouse Wardrobe / Intimacy.
    /// - `naked_fallback_only`: `true` in `PresetMode::Off` — never attaches an anchor and never
    ///   reverts clothed-to-clothed swaps, ONLY catches GTA VI's forced `naked -> multi-category
    ///   outerwear fallback` swap on motel/safehouse exit.
    pub fn evaluate<K, I>(
        &mut self,
        slot: usize,
        model: u64,
        cur_items: &[Item],
        catalog_ready: bool,
        ext_gen: u32,
        just_exited_wardrobe_or_scene: bool,
        external_outfit_mod_active: bool,
        naked_fallback_only: bool,
        now_ms: u64,
        keep_anchor: bool,
        kind_of: K,
        is_identity: I,
    ) -> Option<FallbackAction>
    where
        K: Fn(u32) -> Option<u32>,
        I: Fn(u32) -> bool,
    {
        let Some(st) = self.leads.get_mut(slot) else { return None };
        let external_triggered = ext_gen != self.last_seen_ext_gen;
        if external_triggered {
            self.last_seen_ext_gen = ext_gen;
            self.last_ext_trigger_ms = now_ms;
        }
        let external_recent = external_triggered
            || (self.last_ext_trigger_ms != 0
                && now_ms.saturating_sub(self.last_ext_trigger_ms) <= EXTERNAL_APPLY_WINDOW_MS);
        // NEVER evaluate `AttachAnchor` or `RestoreLastValid` before the outfit catalog is loaded:
        // without `by_hash`, unknown clothing items could be misclassified as identity pieces,
        // falsely firing anchor attachments onto fully clothed protagonists!
        if !catalog_ready || model == 0 || !has_core_identity_pieces(cur_items, true, &is_identity) {
            return None;
        }
        if st.model != model {
            st.model = model;
            st.last_valid = None;
            st.last_valid_had_wearables = false;
            st.strikes = 0;
            st.tripped = false;
        }

        let has_wearable = anchor::has_anti_reset_item(cur_items, &kind_of, &is_identity);

        // Case 1: 0-wearable bare outfit (prime trigger for GTA VI's jeans+tank fallback).
        // Always record the bare state into `st.last_valid` first so stripping naked via BBC
        // Undress NEVER leaves `st.last_valid` pointing at the old pre-undress clothed outfit!
        if !has_wearable {
            st.last_valid = Some(cur_items.to_vec());
            st.last_valid_had_wearables = false;
            if naked_fallback_only || !keep_anchor || st.tripped {
                return None;
            }
            if st.last_restore_ms != 0
                && now_ms.saturating_sub(st.last_restore_ms) < FALLBACK_RESTORE_COOLDOWN_MS
            {
                return None;
            }
            if st.strikes >= MAX_FALLBACK_STRIKES {
                st.tripped = true;
                return None;
            }
            st.strikes = st.strikes.saturating_add(1);
            st.last_restore_ms = now_ms;
            return Some(FallbackAction::AttachAnchor);
        }

        // Case 2: Forced GTA VI stock fallback outfit (jeans + tank + shoes) via `0x0277_8520`:
        // - `naked_to_clothed` (0 core clothes -> >= 2 distinct outerwear categories like Top +
        //   Bottoms/Shoes): runs on transition exits OR `external_recent` EVEN in `PresetMode::Off`
        //   and EVEN when another mod chained onto `0x0277_8520` after AM (`external_outfit_mod_active`),
        //   because single-slot `UNDRESS` Clothes Wheel put-backs never span >= 2 outerwear
        //   categories at once.
        // - `disjoint_core_swap` (clothed -> different clothed outfit): disabled in `PresetMode::Off`
        //   and yielded in freeroam whenever `external_outfit_mod_active` is true.
        let can_check_naked_fallback =
            !st.tripped && (just_exited_wardrobe_or_scene || external_recent);
        let can_check_disjoint_swap = !st.tripped
            && !naked_fallback_only
            && (just_exited_wardrobe_or_scene
                || (external_recent && !external_outfit_mod_active));
        if can_check_naked_fallback || can_check_disjoint_swap {
            if let Some(prev) = st.last_valid.as_ref() {
                if same_body_identity(prev, cur_items, &is_identity) {
                    let prev_core: Vec<u32> = prev
                        .iter()
                        .filter(|i| {
                            i.hash != 0
                                && !is_identity(i.hash)
                                && !kind_of(i.hash).is_some_and(is_accessory_or_piercing_kind)
                        })
                        .map(|i| i.hash)
                        .collect();
                    let cur_core: Vec<u32> = cur_items
                        .iter()
                        .filter(|i| {
                            i.hash != 0
                                && !is_identity(i.hash)
                                && !kind_of(i.hash).is_some_and(is_accessory_or_piercing_kind)
                        })
                        .map(|i| i.hash)
                        .collect();
                    let naked_to_clothed = can_check_naked_fallback
                        && prev_core.is_empty()
                        && cur_core.len() >= 2
                        && is_multi_category_outerwear(&cur_core, &kind_of);
                    let disjoint_core_swap = can_check_disjoint_swap
                        && !prev_core.is_empty()
                        && cur_core.len() >= 2
                        && prev_core.iter().all(|h| !cur_core.contains(h))
                        && (prev_core.len() <= 1
                            || (keep_anchor && cur_core.len() >= prev_core.len().min(2)));
                    if naked_to_clothed || disjoint_core_swap {
                        if st.last_restore_ms != 0
                            && now_ms.saturating_sub(st.last_restore_ms) < FALLBACK_RESTORE_COOLDOWN_MS
                        {
                            return None;
                        }
                        if st.strikes >= MAX_FALLBACK_STRIKES {
                            st.tripped = true;
                            return None;
                        }
                        st.strikes = st.strikes.saturating_add(1);
                        st.last_restore_ms = now_ms;
                        return Some(FallbackAction::RestoreLastValid(prev.clone()));
                    }
                }
            }
        }

        // Steady valid outfit -> update snapshot and clear strikes when stable past cooldown.
        st.last_valid = Some(cur_items.to_vec());
        st.last_valid_had_wearables = true;
        if st.strikes > 0
            && now_ms.saturating_sub(st.last_restore_ms) >= FALLBACK_RESTORE_COOLDOWN_MS * 3
        {
            st.strikes = 0;
        }
        None
    }
}

// =================================================================================================
// Chained `0x0277_8520` (`S_APPLY_OUTFIT`) Read-Only External-Apply Observer
// =================================================================================================

static PLAYER_PED_ADDR: AtomicUsize = AtomicUsize::new(0);
static LEAD_PED_ADDRS: [AtomicUsize; 2] = [AtomicUsize::new(0), AtomicUsize::new(0)];
static IN_WARDROBE_OR_SHOP: AtomicBool = AtomicBool::new(false);
static OWN_APPLY_DEPTH: AtomicU32 = AtomicU32::new(0);
static EXTERNAL_APPLY_GEN: AtomicU32 = AtomicU32::new(0);
static EXTERNAL_APPLY_MS: AtomicU64 = AtomicU64::new(0);

/// Publishes the live player ped pointer and wardrobe/shop state for the `0x0277_8520` observer.
#[inline]
pub fn publish_player_context(ped_addr: usize, in_wardrobe_or_shop: bool) {
    PLAYER_PED_ADDR.store(ped_addr, Ordering::Relaxed);
    IN_WARDROBE_OR_SHOP.store(in_wardrobe_or_shop, Ordering::Relaxed);
}

/// Records the ped address for protagonist `slot` (`0 = Jason`, `1 = Lucia`) so `0x0277_8520`
/// observer catches fallback swaps on EITHER protagonist during character switches.
#[inline]
pub fn publish_lead_ped(slot: usize, ped_addr: usize) {
    if slot < 2 && ped_addr != 0 {
        LEAD_PED_ADDRS[slot].store(ped_addr, Ordering::Relaxed);
    }
}

/// Lock-free deduped queue of ped addresses whose drawables were rebuilt via `S_APPLY_OUTFIT`
/// (`wardrobe_naked`, outfit swaps, Wardrobe, VISF, Hot-CofVIe), drained on the game thread to
/// emit `am:wardrobe_changed(ped_addr)` on the VIper bus.
static WARDROBE_CHANGED_PEDS: [AtomicUsize; 8] = [const { AtomicUsize::new(0) }; 8];

/// Records a ped address whose drawables were rebuilt (lock-free, deduped, safe from any thread).
pub fn record_wardrobe_changed(ped: usize) {
    if ped == 0 {
        return;
    }
    for slot in &WARDROBE_CHANGED_PEDS {
        if slot.load(Ordering::Acquire) == ped {
            return;
        }
    }
    for slot in &WARDROBE_CHANGED_PEDS {
        if slot.compare_exchange(0, ped, Ordering::AcqRel, Ordering::Relaxed).is_ok() {
            return;
        }
    }
}

/// Drains all pending `am:wardrobe_changed` ped addresses into `out` and returns the count written.
pub fn drain_wardrobe_changed(out: &mut [usize; 8]) -> usize {
    let mut n = 0usize;
    for slot in &WARDROBE_CHANGED_PEDS {
        let p = slot.swap(0, Ordering::AcqRel);
        if p != 0 && !out[..n].contains(&p) {
            out[n] = p;
            n += 1;
        }
    }
    n
}

/// Returns the monotonically increasing generation counter bumped whenever an external non-Wardrobe
/// caller invokes `0x0277_8520` (`S_APPLY_OUTFIT`) on the player ped.
#[inline]
pub fn external_apply_gen() -> u32 {
    EXTERNAL_APPLY_GEN.load(Ordering::Acquire)
}

#[allow(dead_code)]
#[inline]
pub fn last_external_apply_ms() -> u64 {
    EXTERNAL_APPLY_MS.load(Ordering::Relaxed)
}

/// RAII guard marking that Appearance Menu itself is applying an outfit so the `0x0277_8520`
/// observer does not flag our own calls as external fallback swaps.
pub struct OwnApplyGuard;

impl OwnApplyGuard {
    #[inline]
    pub fn enter() -> Self {
        OWN_APPLY_DEPTH.fetch_add(1, Ordering::SeqCst);
        Self
    }
}

impl Drop for OwnApplyGuard {
    #[inline]
    fn drop(&mut self) {
        OWN_APPLY_DEPTH.fetch_sub(1, Ordering::SeqCst);
    }
}

// Test builds use the stub on every host: the detour helper it needs is not built for tests.
#[cfg(all(not(test), target_os = "windows", target_arch = "x86_64"))]
mod hook_rt {
    use super::*;

    /// `S_APPLY_OUTFIT` (`0x0277_8520`, GTA VI 1.0.2.1): 19-byte zero-RIP-relative prologue.
    const RVA_APPLY_OUTFIT: u32 = 0x0277_8520;
    const APPLY_OUTFIT_PROLOGUE: [u8; 19] = [
        0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC,
        0x08, 0x01, 0x00, 0x00,
    ];

    static ORIG_APPLY_OUTFIT: AtomicUsize = AtomicUsize::new(0);
    static DETECTOR_ACTIVE: AtomicBool = AtomicBool::new(false);
    static TARGET_ADDR: AtomicUsize = AtomicUsize::new(0);
    static INSTALLED_ENTRY_5B: AtomicU64 = AtomicU64::new(0);

    unsafe extern "win64" fn observe_apply_outfit(ped: usize) {
        if ped != 0 {
            // Immediately invalidate stale `crFrame` / `groom` / `secmo` caches on ANY outfit
            // swap (own apply, Wardrobe, `bbc_mods`, VISF, or Hot-CofVIe) so newly allocated
            // cloth/hair buffers start clean on frame 0 with zero post-swap warmup flicker!
            crate::height::invalidate_for_ped(ped);
            record_wardrobe_changed(ped);
        }
        let is_tracked_lead = ped != 0
            && (ped == PLAYER_PED_ADDR.load(Ordering::Relaxed)
                || ped == LEAD_PED_ADDRS[0].load(Ordering::Relaxed)
                || ped == LEAD_PED_ADDRS[1].load(Ordering::Relaxed));
        if DETECTOR_ACTIVE.load(Ordering::Acquire)
            && is_tracked_lead
            && OWN_APPLY_DEPTH.load(Ordering::Acquire) == 0
            && !IN_WARDROBE_OR_SHOP.load(Ordering::Relaxed)
        {
            EXTERNAL_APPLY_GEN.fetch_add(1, Ordering::Release);
            EXTERNAL_APPLY_MS.store(viper_rt::sys::now_ms(), Ordering::Relaxed);
        }
    }

    /// 100% ABI-lossless naked pre-observer + direct tail-jump for `S_APPLY_OUTFIT` (`0x0277_8520`):
    /// preserves EVERY register (`rcx, rdx, r8, r9, xmm0..3`) AND EVERY stack argument (`[rsp+0x28]`,
    /// `[rsp+0x30]`, etc.) bit-for-bit across `bbc-mods` + GTA VI `APPLY_OUTFIT`!
    #[unsafe(naked)]
    unsafe extern "win64" fn hook_apply_outfit() {
        core::arch::naked_asm!(
            "push rcx",
            "push rdx",
            "push r8",
            "push r9",
            "sub rsp, 0x28",
            "call {obs}",
            "add rsp, 0x28",
            "pop r9",
            "pop r8",
            "pop rdx",
            "pop rcx",
            "jmp qword ptr [rip + {orig}]",
            obs = sym observe_apply_outfit,
            orig = sym ORIG_APPLY_OUTFIT,
        );
    }

    pub fn install_detector() {
        if DETECTOR_ACTIVE.load(Ordering::Acquire) {
            return;
        }
        match unsafe {
            crate::wardrobe_native::detour_or_chain_rva(
                RVA_APPLY_OUTFIT,
                &APPLY_OUTFIT_PROLOGUE,
                hook_apply_outfit as *const () as usize,
                &ORIG_APPLY_OUTFIT,
            )
        } {
            Ok(mode) => {
                let target = viper_rt::link::game_base().saturating_add(RVA_APPLY_OUTFIT as usize);
                if target != 0 {
                    let mut buf = [0u8; 8];
                    if crate::safe_mem::try_read_bytes(target, &mut buf[..5]) {
                        INSTALLED_ENTRY_5B.store(u64::from_le_bytes(buf), Ordering::Release);
                        TARGET_ADDR.store(target, Ordering::Release);
                    }
                }
                DETECTOR_ACTIVE.store(true, Ordering::Release);
                viper::log!(
                    "fallback_guard: 0x0277_8520 (S_APPLY_OUTFIT) observer installed ({mode})"
                );
            }
            Err(e) => {
                viper::log!("fallback_guard: 0x0277_8520 observer skipped ({e})");
            }
        }
    }

    /// True if another VIper outfit mod (e.g. `Outfit Tools v0.5.21`) chained onto `0x0277_8520`
    /// after `Appearance Menu` installed its observer, so Appearance Menu yields freeroam swaps.
    pub fn external_outfit_mod_active() -> bool {
        let target = TARGET_ADDR.load(Ordering::Acquire);
        let expected = INSTALLED_ENTRY_5B.load(Ordering::Acquire);
        if target == 0 || expected == 0 {
            return false;
        }
        let mut buf = [0u8; 8];
        if !crate::safe_mem::try_read_bytes(target, &mut buf[..5]) {
            return false;
        }
        u64::from_le_bytes(buf) != expected
    }

    pub fn shutdown_detector() {
        DETECTOR_ACTIVE.store(false, Ordering::SeqCst);
    }
}

#[cfg(not(all(not(test), target_os = "windows", target_arch = "x86_64")))]
mod hook_rt {
    pub fn install_detector() {}
    pub fn shutdown_detector() {}
    pub fn external_outfit_mod_active() -> bool {
        false
    }
}

pub use hook_rt::{external_outfit_mod_active, install_detector, shutdown_detector};

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    const BODY_UP: u32 = 0x1001;
    const BODY_LO: u32 = 0x1002;
    const HEAD: u32 = 0x1003;
    const HAIR: u32 = 0x1004;
    const STUD: u32 = 0x1C69_E1D1;
    const JEANS: u32 = 0x2001;
    const TANK: u32 = 0x2002;

    fn kind_of(h: u32) -> Option<u32> {
        match h {
            STUD => Some(0xCC22_98F7), // piercinginvearlobes
            JEANS => Some(0x1D4C_528A),
            TANK => Some(0xB717_4333),
            _ => Some(0xC8F7_2E9C),
        }
    }

    fn is_identity(h: u32) -> bool {
        matches!(h, BODY_UP | BODY_LO | HEAD | HAIR | STUD)
    }

    fn it(hash: u32) -> Item {
        Item { hash, variant: 1 }
    }

    #[test]
    fn t_bb10_partial_snapshot_guard_rejects_short_or_bodiless_snapshots() {
        assert!(!has_core_identity_pieces(&[], true, is_identity));
        assert!(!has_core_identity_pieces(&[it(BODY_UP), it(HEAD)], true, is_identity));
        assert!(!has_core_identity_pieces(
            &[it(JEANS), it(TANK), it(0x3001), it(0x3002)],
            true,
            is_identity
        ));
        assert!(has_core_identity_pieces(
            &[it(BODY_UP), it(BODY_LO), it(HEAD), it(HAIR)],
            true,
            is_identity
        ));
    }

    #[test]
    fn watchdog_detects_forced_fallback_swap_and_trips_after_3_strikes() {
        let mut wd = FallbackWatchdog::default();
        let naked_anchored = vec![it(BODY_UP), it(BODY_LO), it(HEAD), it(HAIR), it(STUD)];
        let fallback_outfit = vec![it(BODY_UP), it(BODY_LO), it(HEAD), it(HAIR), it(JEANS), it(TANK)];

        // Establish baseline valid minimal outfit.
        wd.record_valid_outfit(1, 0xABCD, &naked_anchored, true, kind_of, is_identity);

        // External apply on exit pushes stock jeans + tank -> strikes 1, 2, 3 restore `naked_anchored`.
        for strike in 1..=3u64 {
            let act = wd.evaluate(
                1,
                0xABCD,
                &fallback_outfit,
                true,
                strike as u32,
                true,
                false,
                false,
                strike * 2_000,
                true,
                kind_of,
                is_identity,
            );
            assert_eq!(act, Some(FallbackAction::RestoreLastValid(naked_anchored.clone())));
            assert!(!wd.is_tripped(1));
        }

        // 4th consecutive fallback fight -> 3-strike loop breaker trips cleanly!
        let act4 = wd.evaluate(
            1,
            0xABCD,
            &fallback_outfit,
            true,
            4,
            true,
            false,
            false,
            10_000,
            true,
            kind_of,
            is_identity,
        );
        assert_eq!(act4, None);
        assert!(wd.is_tripped(1));
    }

    #[test]
    fn watchdog_never_attaches_anchor_before_catalog_ready_and_respects_outfit_tools_freeroam_swaps() {
        let mut wd = FallbackWatchdog::default();
        let bare = vec![it(BODY_UP), it(BODY_LO), it(HEAD), it(HAIR)];
        // Before catalog is loaded (`catalog_ready = false`), watchdog MUST be a strict no-op!
        assert_eq!(
            wd.evaluate(1, 0xABCD, &bare, false, 0, true, false, false, 1_000, true, kind_of, is_identity),
            None
        );

        // In normal freeroam (`just_exited = false`), when `Outfit Tools` IS active
        // (`external_outfit_mod_active = true`), intentional clothed-to-clothed outfit swaps
        // MUST NEVER be reverted!
        let outfit_a = vec![it(BODY_UP), it(BODY_LO), it(HEAD), it(HAIR), it(0x3001), it(0x3002)];
        let outfit_b = vec![it(BODY_UP), it(BODY_LO), it(HEAD), it(HAIR), it(JEANS), it(TANK)];
        wd.record_valid_outfit(1, 0xABCD, &outfit_a, true, kind_of, is_identity);
        assert_eq!(
            wd.evaluate(1, 0xABCD, &outfit_b, true, 1, false, true, false, 5_000, true, kind_of, is_identity),
            None
        );
    }

    #[test]
    fn watchdog_attaches_anchor_on_zero_wearable_strip() {
        let mut wd = FallbackWatchdog::default();
        let bare = vec![it(BODY_UP), it(BODY_LO), it(HEAD), it(HAIR)];
        let act = wd.evaluate(0, 0x1234, &bare, true, 0, true, false, false, 5_000, true, kind_of, is_identity);
        assert_eq!(act, Some(FallbackAction::AttachAnchor));
    }

    #[test]
    fn watchdog_catches_motel_exit_fallback_on_clothed_custom_outfit_without_blocking_undress() {
        let mut wd = FallbackWatchdog::default();
        let custom_top = 0x3001u32;
        let custom_skirt = 0x3002u32;
        let custom_outfit = vec![
            it(BODY_UP),
            it(BODY_LO),
            it(HEAD),
            it(HAIR),
            it(custom_top),
            it(custom_skirt),
        ];
        let fallback_outfit = vec![it(BODY_UP), it(BODY_LO), it(HEAD), it(HAIR), it(JEANS), it(TANK)];
        let partial_undress = vec![it(BODY_UP), it(BODY_LO), it(HEAD), it(HAIR), it(custom_skirt)];

        wd.record_valid_outfit(1, 0xABCD, &custom_outfit, true, kind_of, is_identity);

        // Seamless freeroam motel-exit doorway (`just_exited=false`, `ext_gen=1`, no Outfit Tools)
        // replaces custom 2-piece outfit with disjoint jeans+tank -> restored immediately!
        let act = wd.evaluate(
            1,
            0xABCD,
            &fallback_outfit,
            true,
            1,
            false,
            false,
            false,
            3_000,
            true,
            kind_of,
            is_identity,
        );
        assert_eq!(act, Some(FallbackAction::RestoreLastValid(custom_outfit.clone())));

        // Intentional BBC Undress removes top (leaves overlapping skirt) -> NEVER treated as fallback!
        let act_undress = wd.evaluate(
            1,
            0xABCD,
            &partial_undress,
            true,
            2,
            false,
            false,
            false,
            6_000,
            true,
            kind_of,
            is_identity,
        );
        assert_eq!(act_undress, None);
    }

    #[test]
    fn watchdog_catches_character_switch_fallback_and_never_reverts_bbc_character_swap() {
        let mut wd = FallbackWatchdog::default();
        let custom_top = 0x3001u32;
        let custom_skirt = 0x3002u32;
        let custom_outfit = vec![
            it(BODY_UP),
            it(BODY_LO),
            it(HEAD),
            it(HAIR),
            it(custom_top),
            it(custom_skirt),
        ];
        let fallback_outfit = vec![it(BODY_UP), it(BODY_LO), it(HEAD), it(HAIR), it(JEANS), it(TANK)];
        let mandy_swap_outfit = vec![
            it(crate::sliders::MANDY_BODY_PIECES[0]),
            it(crate::sliders::MANDY_BODY_PIECES[1]),
            it(HEAD),
            it(HAIR),
            it(JEANS),
            it(TANK),
        ];

        wd.record_valid_outfit(1, 0xABCD, &custom_outfit, true, kind_of, is_identity);

        // Character switch back to Lucia (`just_exited=true`, `ext_gen=0`): MUST restore saved outfit!
        let act = wd.evaluate(
            1,
            0xABCD,
            &fallback_outfit,
            true,
            0,
            true,
            false,
            false,
            4_000,
            true,
            kind_of,
            is_identity,
        );
        assert_eq!(act, Some(FallbackAction::RestoreLastValid(custom_outfit.clone())));

        // `bbc-mods` Character Swap to Mandy (Mandy body pieces changed) -> NEVER reverted!
        let act_mandy = wd.evaluate(
            1,
            0xABCD,
            &mandy_swap_outfit,
            true,
            1,
            false,
            false,
            false,
            8_000,
            true,
            kind_of,
            is_identity,
        );
        assert_eq!(act_mandy, None);
    }

    #[test]
    fn watchdog_catches_motel_exit_naked_with_earring_to_clothed_fallback() {
        let mut wd = FallbackWatchdog::default();
        const RING: u32 = 0x4001;
        let kind_ext = |h: u32| -> Option<u32> {
            if h == RING {
                Some(0x7939_AA29) // rings
            } else {
                kind_of(h)
            }
        };
        let naked_with_ring = vec![it(BODY_UP), it(BODY_LO), it(HEAD), it(HAIR), it(RING)];
        let fallback_keeping_ring = vec![
            it(BODY_UP),
            it(BODY_LO),
            it(HEAD),
            it(HAIR),
            it(RING),
            it(JEANS),
            it(TANK),
        ];

        // 1. Lucia stripped naked (keeping her ring/earring -> 0 core clothing items).
        wd.record_valid_outfit(1, 0xABCD, &naked_with_ring, true, kind_ext, is_identity);

        // 2. Motel doorway fires `0x0277_8520` (`ext_gen = 1`) at t=10_000ms while fallback clothes
        //    are still streaming in (cur_items still naked at t=10_050ms -> no-op, arms 2.5 s window).
        let mid_stream = wd.evaluate(
            1,
            0xABCD,
            &naked_with_ring,
            true,
            1,
            false,
            false,
            false,
            10_050,
            true,
            kind_ext,
            is_identity,
        );
        assert_eq!(mid_stream, None);

        // 3. 450 ms later (still within `EXTERNAL_APPLY_WINDOW_MS`, `ext_gen` unchanged at 1),
        //    streamed-in Jeans + Tank land while keeping her ring -> MUST restore naked state!
        let act = wd.evaluate(
            1,
            0xABCD,
            &fallback_keeping_ring,
            true,
            1,
            false,
            false,
            false,
            10_500,
            true,
            kind_ext,
            is_identity,
        );
        assert_eq!(act, Some(FallbackAction::RestoreLastValid(naked_with_ring.clone())));

        // 4. Case 1 (`0` wearables with `keep_anchor = false`) still updates `last_valid` to naked
        //    so a subsequent motel-exit fallback restores naked instead of an old clothed outfit!
        let mut wd2 = FallbackWatchdog::default();
        let old_clothed = vec![it(BODY_UP), it(BODY_LO), it(HEAD), it(HAIR), it(JEANS), it(TANK)];
        let bare = vec![it(BODY_UP), it(BODY_LO), it(HEAD), it(HAIR)];
        wd2.record_valid_outfit(1, 0xABCD, &old_clothed, true, kind_ext, is_identity);
        assert_eq!(
            wd2.evaluate(1, 0xABCD, &bare, true, 0, false, false, false, 2_000, false, kind_ext, is_identity),
            None
        );
        let act2 = wd2.evaluate(
            1,
            0xABCD,
            &fallback_keeping_ring,
            true,
            1,
            false,
            false,
            false,
            4_000,
            false,
            kind_ext,
            is_identity,
        );
        assert_eq!(act2, Some(FallbackAction::RestoreLastValid(bare)));
    }

    #[test]
    fn watchdog_catches_motel_exit_naked_fallback_in_preset_mode_off() {
        let mut wd = FallbackWatchdog::default();
        const HOOP_A: u32 = 0x4F4A_1246;
        const FALLBACK_TOP: u32 = 0x78EB_0121;
        const FALLBACK_PANTS: u32 = 0x5D85_91E7;
        const FALLBACK_SHOES: u32 = 0xDC09_F658;
        let kind_real = |h: u32| -> Option<u32> {
            match h {
                HOOP_A => Some(0x1B2A_E76C),         // piercings (Hoop A)
                FALLBACK_TOP => Some(0xB717_4333),   // tshirts
                FALLBACK_PANTS => Some(0x1D4C_528A), // pants
                FALLBACK_SHOES => Some(0xD7C6_BADD), // shoes
                _ => kind_of(h),
            }
        };

        let bare = vec![it(BODY_UP), it(BODY_LO), it(HEAD), it(HAIR)];
        // In `PresetMode::Off` (`naked_fallback_only = true`), bare 0-wearable MUST NEVER attach an anchor!
        assert_eq!(
            wd.evaluate(1, 0xABCD, &bare, true, 0, false, false, true, 1_000, true, kind_real, is_identity),
            None
        );

        // Lucia exits Wardrobe naked wearing only Hoop A earrings (`0x1B2A_E76C:0x4F4A_1246`).
        let naked_with_hoop = vec![it(BODY_UP), it(BODY_LO), it(HEAD), it(HAIR), it(HOOP_A)];
        wd.record_valid_outfit(1, 0xABCD, &naked_with_hoop, true, kind_real, is_identity);

        // 12 seconds later she exits the motel -> GTA VI calls `0x0277_8520` (`ext_gen = 1`) and
        // forces stock top + pants + shoes -> MUST revert to `naked_with_hoop` even in `PresetMode::Off`!
        let motel_fallback = vec![
            it(BODY_UP),
            it(BODY_LO),
            it(HEAD),
            it(HAIR),
            it(HOOP_A),
            it(FALLBACK_TOP),
            it(FALLBACK_PANTS),
            it(FALLBACK_SHOES),
        ];
        let act = wd.evaluate(
            1,
            0xABCD,
            &motel_fallback,
            true,
            1,
            false,
            false,
            true, // PresetMode::Off
            12_000,
            false,
            kind_real,
            is_identity,
        );
        assert_eq!(act, Some(FallbackAction::RestoreLastValid(naked_with_hoop)));
    }

    #[test]
    fn watchdog_never_reverts_undress_wheel_putback_from_naked() {
        const HOOP_A: u32 = 0x4F4A_1246;
        const UNDIES: u32 = 0x4110_2F7B;
        const BASE_BOTTOMS: u32 = 0x5D61_BA5B;
        const BRA: u32 = 0x0C77_4CDF;
        const BASE_TOP: u32 = 0x0FC8_E536;
        const SHIRT: u32 = 0x5001;
        const JACKET: u32 = 0x5002;
        let kind_undress = |h: u32| -> Option<u32> {
            match h {
                HOOP_A => Some(0x1B2A_E76C),       // piercings
                UNDIES => Some(0x768B_C00A),       // undies
                BASE_BOTTOMS => Some(0x4E34_7DC1), // basebottoms
                BRA => Some(0xA997_270C),          // bras
                BASE_TOP => Some(0x3459_6CE1),     // basetops
                SHIRT => Some(0x1B3E_549C),        // shirts
                JACKET => Some(0xB82D_0DBA),       // jackets
                _ => kind_of(h),
            }
        };
        let naked = vec![it(BODY_UP), it(BODY_LO), it(HEAD), it(HAIR), it(HOOP_A)];

        // 1. UNDRESS Clothes Wheel puts back Underwear (`undies` + `basebottoms` in 1 atomic submit).
        let mut wd1 = FallbackWatchdog::default();
        wd1.record_valid_outfit(1, 0xABCD, &naked, true, kind_undress, is_identity);
        let underwear = vec![it(BODY_UP), it(BODY_LO), it(HEAD), it(HAIR), it(HOOP_A), it(UNDIES), it(BASE_BOTTOMS)];
        assert_eq!(
            wd1.evaluate(1, 0xABCD, &underwear, true, 1, false, false, true, 5_000, false, kind_undress, is_identity),
            None
        );

        // 2. UNDRESS Clothes Wheel puts back Bra / Pasties (`bras` + `basetops` in 1 atomic submit).
        let mut wd2 = FallbackWatchdog::default();
        wd2.record_valid_outfit(1, 0xABCD, &naked, true, kind_undress, is_identity);
        let bra_set = vec![it(BODY_UP), it(BODY_LO), it(HEAD), it(HAIR), it(HOOP_A), it(BRA), it(BASE_TOP)];
        assert_eq!(
            wd2.evaluate(1, 0xABCD, &bra_set, true, 1, false, false, true, 5_000, false, kind_undress, is_identity),
            None
        );

        // 3. UNDRESS Clothes Wheel puts back Top (`shirts` + `jackets` = 1 outerwear category).
        let mut wd3 = FallbackWatchdog::default();
        wd3.record_valid_outfit(1, 0xABCD, &naked, true, kind_undress, is_identity);
        let top_set = vec![it(BODY_UP), it(BODY_LO), it(HEAD), it(HAIR), it(HOOP_A), it(SHIRT), it(JACKET)];
        assert_eq!(
            wd3.evaluate(1, 0xABCD, &top_set, true, 1, false, false, true, 5_000, false, kind_undress, is_identity),
            None
        );
    }

    #[test]
    fn watchdog_catches_naked_motel_fallback_even_with_external_mod_chained_on_apply_outfit() {
        let mut wd = FallbackWatchdog::default();
        let naked = vec![it(BODY_UP), it(BODY_LO), it(HEAD), it(HAIR), it(STUD)];
        let fallback = vec![it(BODY_UP), it(BODY_LO), it(HEAD), it(HAIR), it(STUD), it(JEANS), it(TANK)];
        wd.record_valid_outfit(1, 0xABCD, &naked, true, kind_of, is_identity);

        // Even when another mod chained onto `0x0277_8520` after AM (`external_outfit_mod_active = true`),
        // a sudden `naked -> Top + Bottoms` fallback swap on motel exit MUST still be caught
        // (and still respects the 3-strike loop breaker).
        for strike in 1..=3u64 {
            let act = wd.evaluate(
                1,
                0xABCD,
                &fallback,
                true,
                strike as u32,
                false,
                true, // external_outfit_mod_active = true
                true, // PresetMode::Off
                strike * 2_000,
                false,
                kind_of,
                is_identity,
            );
            assert_eq!(act, Some(FallbackAction::RestoreLastValid(naked.clone())));
            assert!(!wd.is_tripped(1));
        }
        assert_eq!(
            wd.evaluate(1, 0xABCD, &fallback, true, 4, false, true, true, 10_000, false, kind_of, is_identity),
            None
        );
        assert!(wd.is_tripped(1));
    }

    #[test]
    fn watchdog_catches_motel_exit_fallback_via_kinds_find_without_loaded_pieces() {
        // Simulates `self.pieces.is_empty() == true` (Appearance Menu UI never opened), where
        // `is_identity_hash` classifies pieces in O(1) via `kinds::find(kind_hash)` directly.
        const HEAD_PC: u32 = 0xADB2_06B7;
        const HAIR_PC: u32 = 0x9B09_8D4E;
        const BODY_UP_PC: u32 = 0x144E_6EE3;
        const BODY_LO_PC: u32 = 0x9A20_772D;
        const HOOP_A: u32 = 0x4F4A_1246;
        const FB_TOP: u32 = 0x78EB_0121;
        const FB_PANTS: u32 = 0x5D85_91E7;
        const FB_SHOES: u32 = 0xDC09_F658;

        let kind_via_live_catalog = |h: u32| -> Option<u32> {
            match h {
                HEAD_PC => Some(0xF87B_A513),    // Body parts / Head
                HAIR_PC => Some(0xEA24_B45E),    // Hair / Head hair / Hairstyle
                BODY_UP_PC => Some(0x378A_D10C), // Body parts / Upper body
                BODY_LO_PC => Some(0x96ED_AE5C), // Body parts / Lower body
                HOOP_A => Some(0x1B2A_E76C),     // piercings (empty place)
                FB_TOP => Some(0xB717_4333),     // tshirts (empty place)
                FB_PANTS => Some(0x1D4C_528A),   // pants (empty place)
                FB_SHOES => Some(0xD7C6_BADD),   // shoes (empty place)
                _ => None,
            }
        };
        let is_id_via_kinds = |h: u32| -> bool {
            let Some(k) = kind_via_live_catalog(h) else { return false };
            crate::kinds::find(k).is_some_and(|(_, place)| !place.is_empty())
        };

        let mut wd = FallbackWatchdog::default();
        let naked = vec![
            it(HEAD_PC),
            it(HAIR_PC),
            it(BODY_UP_PC),
            it(BODY_LO_PC),
            it(HOOP_A),
        ];
        assert!(!wd.has_baseline(1));
        wd.record_valid_outfit(1, 0xABCD, &naked, true, kind_via_live_catalog, is_id_via_kinds);
        assert!(wd.has_baseline(1));

        let motel_fallback = vec![
            it(HEAD_PC),
            it(HAIR_PC),
            it(BODY_UP_PC),
            it(BODY_LO_PC),
            it(HOOP_A),
            it(FB_TOP),
            it(FB_PANTS),
            it(FB_SHOES),
        ];
        let act = wd.evaluate(
            1,
            0xABCD,
            &motel_fallback,
            true,
            1,
            false,
            true,
            true,
            12_000,
            false,
            kind_via_live_catalog,
            is_id_via_kinds,
        );
        assert_eq!(act, Some(FallbackAction::RestoreLastValid(naked)));
    }

    #[test]
    fn wardrobe_changed_queue_dedupes_and_drains() {
        let mut out = [0usize; 8];
        let _ = drain_wardrobe_changed(&mut out);

        record_wardrobe_changed(0);
        record_wardrobe_changed(0x1111_0000);
        record_wardrobe_changed(0x1111_0000);
        record_wardrobe_changed(0x2222_0000);

        let n = drain_wardrobe_changed(&mut out);
        assert_eq!(n, 2);
        assert!(out[..n].contains(&0x1111_0000));
        assert!(out[..n].contains(&0x2222_0000));
        assert_eq!(drain_wardrobe_changed(&mut out), 0);
    }
}
