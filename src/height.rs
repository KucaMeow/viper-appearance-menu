//! Native GTA VI (1.0.2.1) Ped Height Scaling (`0.50x` to `2.00x` + Restore to Vanilla).
//!
//! Uses GTA VI's native `CEntity` `Mat34V` scale lanes (`col1.w` at `+0x5C`, `col2.w` at `+0x6C`)
//! combined with a chained detour on `CPedMetaPedScale::ApplyScale` (`0x140B4B010`), verified
//! directly from `game_scarlett_master.exe` 1.0.2.1:
//! - `0x1435A1BB0` (`CEntity::GetScaleXY`): `*(f32*)(ent + 0x5C) + 1.0`
//! - `0x1435A1BC0` (`CEntity::GetScaleZ`):  `*(f32*)(ent + 0x6C) + 1.0`
//! - `0x140B4B010` (`CPedMetaPedScale::ApplyScale`): writes `natural - 1.0` to `+0x5C` and `+0x6C`
//!   (13-byte PIC prologue `56 48 83 EC 30 48 8B 71 08 48 8B 41 40`, zero RIP-relative ops!)
//! - `0x1427AB7D0` (`CPed::GetNaturalMetaPedScale`): queries the ped's vanilla MetaPed scale
//! - `0x141A3A670` (`ENTITY_SET_HEADING`) & `0x14506DD20` (physics sync): preserve `+0x5C` & `+0x6C`
//!
//! Why native `Mat34V` scaling + `ApplyScale` post-hook is rock-solid and zero-flicker:
//! - **Zero skeleton/CBBE hook conflicts**: never touches `ApplyBodyshape`, `crSkeleton`, or
//!   `LookupFlex` — 100% compatible with `bbc-mods` / `vi_body.dll` CBBE, `VISF`, and `Outfit Tools`.
//! - **Zero oscillation on rebuilds**: whenever GTA VI or `vi_body` rebuilds a ped and calls
//!   `CPedMetaPedScale::ApplyScale`, our post-hook re-stamps the user's height multiplier
//!   **before `ApplyScale` returns** (before the renderer sees a single frame at the wrong scale!).
//! - **Clean external synced-scene yield**: `ExternalLockGuard` detects when an external synced-scene
//!   mod (e.g. `bbc-mods` VISF `anchor_ped_matrix`) locks a ped's `Mat34V` to exact `0.0` (`1.00x`)
//!   every frame, yields cleanly for the duration of the scene (preventing scale tug-of-war and
//!   floating watches/accessories), and restores saved height automatically once the scene ends.

use alloc::format;
use alloc::string::String;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

/// Minimum user-selectable height multiplier (`0.50x`).
pub const MIN_SCALE: f32 = 0.50;
/// Maximum user-selectable height multiplier (`2.00x`).
pub const MAX_SCALE: f32 = 2.00;
/// Default / vanilla height multiplier (`1.00x`).
pub const VANILLA_SCALE: f32 = 1.00;

/// Minimum integer hundredths representation (`50` = `0.50x`).
pub const MIN_X100: u16 = 50;
/// Maximum integer hundredths representation (`200` = `2.00x`).
pub const MAX_X100: u16 = 200;
/// Vanilla integer hundredths representation (`100` = `1.00x`).
pub const VANILLA_X100: u16 = 100;

/// Classic Appearance Menu quick-preset rows inside `Height scale`.
pub const CLASSIC_PRESETS: &[(f32, &str)] = &[
    (0.50, "0.50x (Half)"),
    (0.75, "0.75x (Short)"),
    (0.90, "0.90x (Slightly short)"),
    (1.10, "1.10x (Tall)"),
    (1.25, "1.25x (Very tall)"),
    (1.50, "1.50x (Giant)"),
    (2.00, "2.00x (2x Max)"),
];

/// Native Safehouse Wardrobe `Height Scale` submenu rows (hover previews live on the mirror ped;
/// Select commits & saves; Back restores previous height cleanly).
pub const WARDROBE_PRESETS: &[(u16, &str)] = &[
    (VANILLA_X100, "Restore Height to Vanilla (1.00x)"),
    (MIN_X100, "0.50x (Half)"),
    (60, "0.60x"),
    (70, "0.70x"),
    (75, "0.75x (Short)"),
    (80, "0.80x"),
    (85, "0.85x"),
    (90, "0.90x"),
    (95, "0.95x"),
    (VANILLA_X100, "1.00x (Vanilla)"),
    (105, "1.05x"),
    (110, "1.10x"),
    (115, "1.15x"),
    (120, "1.20x"),
    (125, "1.25x (Tall)"),
    (130, "1.30x"),
    (140, "1.40x"),
    (150, "1.50x (Giant)"),
    (165, "1.65x"),
    (175, "1.75x"),
    (190, "1.90x"),
    (MAX_X100, "2.00x (2x Max)"),
];

/// Clamps `v` into `[MIN_SCALE, MAX_SCALE]` (`0.50..=2.00`) and rounds to `0.01`.
/// Non-finite inputs return `VANILLA_SCALE` (`1.00`).
#[inline]
pub fn clamp(v: f32) -> f32 {
    if !v.is_finite() {
        return VANILLA_SCALE;
    }
    let c = v.clamp(MIN_SCALE, MAX_SCALE);
    ((c * 100.0 + 0.5) as i32) as f32 / 100.0
}

/// Returns `true` when `v` is effectively `1.00x` (Vanilla, untouched).
#[inline]
pub fn is_vanilla(v: f32) -> bool {
    (clamp(v) - VANILLA_SCALE).abs() < 0.005
}

/// Converts a height multiplier to clamped integer hundredths (`50..=200`).
#[inline]
pub fn to_x100(v: f32) -> u16 {
    let c = clamp(v);
    ((c * 100.0 + 0.5) as i32).clamp(MIN_X100 as i32, MAX_X100 as i32) as u16
}

/// Converts integer hundredths (`50..=200`) back to a clamped `f32` multiplier.
#[inline]
pub fn from_x100(x100: u16) -> f32 {
    clamp(f32::from(x100.clamp(MIN_X100, MAX_X100)) / 100.0)
}

/// Steps a height multiplier by `delta`, clamping cleanly to `[0.50, 2.00]`.
#[inline]
pub fn step(cur: f32, delta: f32) -> f32 {
    clamp(clamp(cur) + delta)
}

/// Encodes `(natural_scale * mult)` into GTA VI's `Mat34V` `col1.w` / `col2.w` representation
/// (`encoded = effective_scale - 1.0`, so `0.0` == `1.00x`).
#[inline]
pub fn encode_mat34v_scale(natural: f32, mult: f32) -> f32 {
    let nat = if natural.is_finite() && (0.50..=1.50).contains(&natural) {
        natural
    } else {
        1.0
    };
    let effective = (nat * clamp(mult)).clamp(0.35, 2.50);
    effective - 1.0
}

/// Decodes GTA VI's `Mat34V` `col1.w` / `col2.w` float back into a live scale multiplier (`>= 1.0` for `>= 0.0`).
#[inline]
pub fn decode_mat34v_scale(encoded: f32) -> f32 {
    if encoded.is_finite() {
        encoded + 1.0
    } else {
        1.0
    }
}

/// Formats a height multiplier for in-game menus and toasts.
pub fn format_scale(mult: f32) -> String {
    let c = clamp(mult);
    if is_vanilla(c) {
        String::from("1.00x (Vanilla)")
    } else {
        format!("{c:.2}x")
    }
}

/// Parses an optional launcher TOML or file height value (`0.50..=2.00`, or `"vanilla"` -> `1.00`).
pub fn parse_value(s: &str) -> Option<f32> {
    let t = s.trim();
    if t.eq_ignore_ascii_case("vanilla") || t.eq_ignore_ascii_case("default") {
        return Some(VANILLA_SCALE);
    }
    let clean = t.trim_end_matches(|c: char| c == 'x' || c == 'X');
    let v = clean.parse::<f32>().ok()?;
    v.is_finite().then(|| clamp(v))
}

/// Cached vanilla natural MetaPed scales for Jason (`slot 0`) and Lucia (`slot 1`), stored as `f32::to_bits`
/// (`0` = not yet sampled).
static NATURAL_SCALE_BITS: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];

/// Lock-free tracked protagonist ped table read inside `CPedMetaPedScale::ApplyScale` (`0x140B4B010`).
/// Supports up to 4 concurrent live peds (Jason player, Lucia player, companion, Wardrobe mirror clone).
const MAX_TRACKED_PEDS: usize = 4;
static HOOK_ENABLED: AtomicBool = AtomicBool::new(false);
static TRACKED_ADDR: [AtomicUsize; MAX_TRACKED_PEDS] = [
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
];
static TRACKED_SLOT: [AtomicU32; MAX_TRACKED_PEDS] = [
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
];
static TRACKED_MULT_X100: [AtomicU32; MAX_TRACKED_PEDS] = [
    AtomicU32::new(VANILLA_X100 as u32),
    AtomicU32::new(VANILLA_X100 as u32),
    AtomicU32::new(VANILLA_X100 as u32),
    AtomicU32::new(VANILLA_X100 as u32),
];
static SLOT_YIELDING: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(false)];
static APPLY_SCALE_HITS: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];

fn cached_natural_scale(slot: usize) -> Option<f32> {
    if slot >= 2 {
        return None;
    }
    let bits = NATURAL_SCALE_BITS[slot].load(Ordering::Acquire);
    if bits == 0 {
        return None;
    }
    let v = f32::from_bits(bits);
    (v.is_finite() && (0.50..=1.50).contains(&v)).then_some(v)
}

fn store_natural_scale(slot: usize, scale: f32) {
    if slot < 2 && scale.is_finite() && (0.50..=1.50).contains(&scale) {
        NATURAL_SCALE_BITS[slot].store(scale.to_bits(), Ordering::Release);
    }
}

/// Registers (or updates) a live protagonist ped address for instant zero-flicker post-override
/// inside `CPedMetaPedScale::ApplyScale`.
pub fn track_ped(ped_addr: usize, slot: usize, mult: f32) {
    if ped_addr < 0x1_0000 || slot >= 2 {
        return;
    }
    let mx = u32::from(to_x100(mult));
    // First update existing entry if already tracked.
    for i in 0..MAX_TRACKED_PEDS {
        if TRACKED_ADDR[i].load(Ordering::Acquire) == ped_addr {
            TRACKED_SLOT[i].store(slot as u32, Ordering::Release);
            TRACKED_MULT_X100[i].store(mx, Ordering::Release);
            return;
        }
    }
    // Otherwise take the first empty slot (or recycle the last slot for the same protagonist).
    let mut target_i = None;
    for i in 0..MAX_TRACKED_PEDS {
        if TRACKED_ADDR[i].load(Ordering::Acquire) == 0 {
            target_i = Some(i);
            break;
        }
    }
    let idx = target_i.unwrap_or_else(|| {
        for i in (0..MAX_TRACKED_PEDS).rev() {
            if TRACKED_SLOT[i].load(Ordering::Acquire) as usize == slot {
                return i;
            }
        }
        MAX_TRACKED_PEDS - 1
    });
    TRACKED_SLOT[idx].store(slot as u32, Ordering::Release);
    TRACKED_MULT_X100[idx].store(mx, Ordering::Release);
    TRACKED_ADDR[idx].store(ped_addr, Ordering::Release);
}

/// Updates the desired multiplier for all currently tracked peds of `slot` (e.g. on user edit or
/// reset to vanilla).
pub fn set_slot_mult(slot: usize, mult: f32) {
    if slot >= 2 {
        return;
    }
    let mx = u32::from(to_x100(mult));
    for i in 0..MAX_TRACKED_PEDS {
        if TRACKED_ADDR[i].load(Ordering::Acquire) != 0
            && TRACKED_SLOT[i].load(Ordering::Acquire) as usize == slot
        {
            TRACKED_MULT_X100[i].store(mx, Ordering::Release);
        }
    }
}

/// Clears all tracked ped entries (called on shutdown / save reset).
pub fn clear_tracked_peds() {
    for i in 0..MAX_TRACKED_PEDS {
        TRACKED_ADDR[i].store(0, Ordering::Release);
        TRACKED_MULT_X100[i].store(VANILLA_X100 as u32, Ordering::Release);
    }
}

/// Looks up `(slot, mult_x100)` for `ped_addr` in the lock-free hook table.
#[inline]
fn lookup_tracked_ped(ped_addr: usize) -> Option<(usize, u16)> {
    if ped_addr < 0x1_0000 {
        return None;
    }
    for i in 0..MAX_TRACKED_PEDS {
        if TRACKED_ADDR[i].load(Ordering::Acquire) == ped_addr {
            let slot = TRACKED_SLOT[i].load(Ordering::Acquire) as usize;
            let mx = TRACKED_MULT_X100[i].load(Ordering::Acquire) as u16;
            if slot < 2 {
                return Some((slot, mx));
            }
        }
    }
    None
}

/// Sets whether `slot` is currently yielding to an external synced-scene matrix lock (e.g. VISF).
pub fn set_slot_yielding(slot: usize, yielding: bool) {
    if slot < 2 {
        SLOT_YIELDING[slot].store(yielding, Ordering::Release);
    }
}

/// Returns the monotonic `CPedMetaPedScale::ApplyScale` hit counter for `slot`.
pub fn apply_scale_hits(slot: usize) -> u32 {
    if slot < 2 {
        APPLY_SCALE_HITS[slot].load(Ordering::Acquire)
    } else {
        0
    }
}

/// Action decided by [`ExternalLockGuard`] on each frame tick for a scaled protagonist ped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncAction {
    /// Safe to write/maintain `target_enc` on `CPed +0x5C/+0x6C`.
    Apply,
    /// First frame entering external-scene yield (external mod is forcing `0.0` every frame).
    EnteredYield,
    /// Still yielding cleanly (skip all writes so paired animations & props stay synced).
    Yielding,
    /// External scene ended (ped moved or `ApplyScale` fired) — resume applying saved height!
    ExitedYield,
}

/// Per-protagonist guard that detects when an external synced-scene mod (such as `bbc-mods` VISF
/// `anchor_ped_matrix`) locks a ped's `Mat34V` transform to exact `0.0` (`1.00x`) every frame.
/// Yields cleanly while the ped stays anchored so watches/props never float and scales never fight,
/// then restores the player's saved height automatically once the scene ends.
#[derive(Clone, Copy, Debug)]
pub struct ExternalLockGuard {
    ped_addr: usize,
    last_pos: [f32; 3],
    last_write_ms: u64,
    last_written_enc: Option<f32>,
    last_apply_hits: u32,
    ext_zero_streak: u8,
    yielding: bool,
    yield_pos: [f32; 3],
    yield_started_ms: u64,
}

impl Default for ExternalLockGuard {
    fn default() -> Self {
        Self {
            ped_addr: 0,
            last_pos: [0.0; 3],
            last_write_ms: 0,
            last_written_enc: None,
            last_apply_hits: 0,
            ext_zero_streak: 0,
            yielding: false,
            yield_pos: [0.0; 3],
            yield_started_ms: 0,
        }
    }
}

#[inline]
fn dist_sq(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    dx * dx + dy * dy + dz * dz
}

impl ExternalLockGuard {
    /// Clears any active yield/streak immediately (e.g. when the player explicitly adjusts height).
    pub fn reset(&mut self) {
        self.ext_zero_streak = 0;
        self.yielding = false;
        self.last_written_enc = None;
    }

    /// Returns `true` while yielding to an external per-frame matrix lock.
    #[allow(dead_code)]
    pub fn is_yielding(&self) -> bool {
        self.yielding
    }

    /// Records that we just wrote `enc` to `ped_addr` at `now_ms`.
    pub fn note_write(&mut self, ped_addr: usize, pos: [f32; 3], enc: f32, now_ms: u64, apply_hits: u32) {
        self.ped_addr = ped_addr;
        self.last_pos = pos;
        self.last_written_enc = Some(enc);
        self.last_write_ms = now_ms;
        self.last_apply_hits = apply_hits;
    }

    /// Evaluates the live ped matrix state on each frame tick.
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        now_ms: u64,
        ped_addr: usize,
        pos: [f32; 3],
        cur_xy_enc: f32,
        cur_z_enc: f32,
        target_enc: f32,
        apply_hits: u32,
    ) -> SyncAction {
        if ped_addr != self.ped_addr {
            self.ped_addr = ped_addr;
            self.last_pos = pos;
            self.last_written_enc = None;
            self.last_apply_hits = apply_hits;
            self.ext_zero_streak = 0;
            if self.yielding {
                self.yielding = false;
                return SyncAction::ExitedYield;
            }
            return SyncAction::Apply;
        }

        if self.yielding {
            // Stay yielded while the external scene keeps the ped anchored at `0.0` scale.
            // Exit yield once >= 250 ms elapsed AND either the ped moved > 0.25 m (unlock/walk/teleport),
            // GTA VI's `ApplyScale` fired (post-scene outfit restore), or `+0x5C/+0x6C` left `0.0`.
            let elapsed = now_ms.saturating_sub(self.yield_started_ms);
            let moved = dist_sq(pos, self.yield_pos) > 0.0625; // 0.25 m^2 (well above +0.037m stage floor lifts)
            let rebuilt = apply_hits != self.last_apply_hits;
            let left_zero = cur_xy_enc.abs() > 0.002 || cur_z_enc.abs() > 0.002;
            if elapsed >= 250 && (moved || rebuilt || left_zero) {
                self.yielding = false;
                self.ext_zero_streak = 0;
                self.last_pos = pos;
                self.last_apply_hits = apply_hits;
                self.last_written_enc = None;
                return SyncAction::ExitedYield;
            }
            return SyncAction::Yielding;
        }

        // Not yielding: check whether an external mod overwrote BOTH `+0x5C` and `+0x6C` to exact `0.0`
        // right after we wrote a non-zero `target_enc`, without `ApplyScale` firing and while the ped
        // stayed anchored (`< 0.20 m` movement — matching `pos_lock on`).
        let zeroed = cur_xy_enc.abs() < 1e-4 && cur_z_enc.abs() < 1e-4;
        let wrote_nonzero = self
            .last_written_enc
            .is_some_and(|w| w.abs() > 0.01 && now_ms.saturating_sub(self.last_write_ms) <= 250);
        let anchored = dist_sq(pos, self.last_pos) < 0.04; // 0.20 m^2
        let no_engine_rebuild = apply_hits == self.last_apply_hits;

        if zeroed && wrote_nonzero && anchored && no_engine_rebuild && target_enc.abs() > 0.01 {
            self.ext_zero_streak = self.ext_zero_streak.saturating_add(1);
            if self.ext_zero_streak >= 3 {
                self.yielding = true;
                self.yield_pos = pos;
                self.yield_started_ms = now_ms;
                self.last_apply_hits = apply_hits;
                return SyncAction::EnteredYield;
            }
        } else if (cur_xy_enc - target_enc).abs() <= 0.002 && (cur_z_enc - target_enc).abs() <= 0.002 {
            self.ext_zero_streak = 0;
        }

        self.last_pos = pos;
        self.last_apply_hits = apply_hits;
        SyncAction::Apply
    }
}

/// Result of applying or verifying height scale on a live ped.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ApplyOutcome {
    /// Natural vanilla scale of this ped (e.g. `1.00`).
    pub natural: f32,
    /// Effective `Mat34V` scale (`natural * mult`) now stored on the ped.
    pub effective: f32,
    /// Encoded `Mat34V` float (`effective - 1.0`) stored at `+0x5C`/`+0x6C`.
    pub encoded: f32,
    /// `true` if `+0x5C`/`+0x6C` were actually written (changed); `false` if already exact.
    pub wrote: bool,
}

#[cfg(all(not(test), target_os = "windows", target_arch = "x86_64"))]
mod runtime {
    use super::*;
    use viper_rt::hooks;

    const ENT_KIND_OFF: usize = 0x30;
    const ENT_KIND_PED: u8 = 3;
    const ENT_RIGHT_OFF: usize = 0x40;
    const ENT_FWD_OFF: usize = 0x50;
    const ENT_SCALE_XY_OFF: usize = 0x5C;
    const ENT_SCALE_Z_OFF: usize = 0x6C;

    /// Verified GTA VI 1.0.2.1 `CPed::GetNaturalMetaPedScale(CPed*) -> f32` (`0x1427AB7D0`).
    const RVA_GET_NATURAL_METAPED_SCALE: u32 = 0x027A_B7D0;
    const PROLOGUE_GET_NATURAL_METAPED_SCALE: &[u8] = &[
        0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x30,
    ];

    /// Verified GTA VI 1.0.2.1 `CPedMetaPedScale::ApplyScale(this, f32)` (`0x140B4B010`).
    /// 13-byte PIC prologue (`push rsi; sub rsp, 0x30; mov rsi, [rcx+8]; mov rax, [rcx+0x40]`).
    const RVA_APPLY_SCALE: u32 = 0x00B4_B010;
    const PROLOGUE_APPLY_SCALE: &[u8] = &[
        0x56, 0x48, 0x83, 0xEC, 0x30, 0x48, 0x8B, 0x71, 0x08, 0x48, 0x8B, 0x41, 0x40,
    ];

    static ORIG_APPLY_SCALE: AtomicUsize = AtomicUsize::new(0);

    #[inline]
    fn valid_ptr(p: usize) -> bool {
        (0x1_0000..=0x7FFF_FFFF_FFFF).contains(&p)
    }

    #[inline]
    fn rd<T: Copy>(addr: usize) -> Option<T> {
        if !valid_ptr(addr) {
            return None;
        }
        // SAFETY: `addr` is checked canonical inside a live GTA VI 1.0.2.1 `CPed`.
        Some(unsafe { viper_rt::engine::rd::<T>(addr) })
    }

    #[inline]
    fn wr_f32(addr: usize, val: f32) {
        if valid_ptr(addr) && val.is_finite() {
            // SAFETY: writing the verified `CEntity` `Mat34V` scale float (`+0x5C` / `+0x6C`).
            unsafe { (addr as *mut f32).write_unaligned(val) };
        }
    }

    /// Validates that `ped_addr` points to a live `CPed` (`kind == 3`) with a sane orthonormal basis.
    fn is_valid_ped_matrix(ped_addr: usize) -> bool {
        if !valid_ptr(ped_addr) {
            return false;
        }
        if rd::<u8>(ped_addr + ENT_KIND_OFF) != Some(ENT_KIND_PED) {
            return false;
        }
        let Some(r) = rd::<[f32; 3]>(ped_addr + ENT_RIGHT_OFF) else {
            return false;
        };
        let Some(f) = rd::<[f32; 3]>(ped_addr + ENT_FWD_OFF) else {
            return false;
        };
        let r2 = r[0] * r[0] + r[1] * r[1] + r[2] * r[2];
        let f2 = f[0] * f[0] + f[1] * f[1] + f[2] * f[2];
        r2.is_finite() && f2.is_finite() && (0.50..=1.50).contains(&r2) && (0.50..=1.50).contains(&f2)
    }

    /// Chained post-hook on `CPedMetaPedScale::ApplyScale(this, scale_override)`:
    /// lets GTA VI compute and write the exact natural MetaPed scale, then immediately applies the
    /// tracked protagonist's custom height multiplier **before returning** so zero frames ever render
    /// at the wrong scale during `vi_body` rebuilds, outfit changes, or Wardrobe refreshes!
    unsafe extern "win64" fn hook_apply_scale(this: usize, scale_override: f32) {
        let orig = ORIG_APPLY_SCALE.load(Ordering::Acquire);
        if orig != 0 {
            let f: unsafe extern "win64" fn(usize, f32) = core::mem::transmute(orig);
            f(this, scale_override);
        }
        if !HOOK_ENABLED.load(Ordering::Acquire) || !valid_ptr(this) {
            return;
        }
        let Some(raw_ped) = rd::<usize>(this + 8) else {
            return;
        };
        let ped = raw_ped & !0xFusize;
        let Some((slot, mult_x100)) = lookup_tracked_ped(ped) else {
            return;
        };
        APPLY_SCALE_HITS[slot].fetch_add(1, Ordering::AcqRel);
        if !is_valid_ped_matrix(ped) {
            return;
        }
        // Refresh cached vanilla natural scale directly from what `ApplyScale` just computed!
        if let Some(nat_enc) = rd::<f32>(ped + ENT_SCALE_XY_OFF) {
            let nat = decode_mat34v_scale(nat_enc);
            if (0.50..=1.50).contains(&nat) {
                store_natural_scale(slot, nat);
            }
        }
        if mult_x100 == VANILLA_X100 || SLOT_YIELDING[slot].load(Ordering::Acquire) {
            return;
        }
        let natural = cached_natural_scale(slot).unwrap_or(1.0);
        let target_enc = encode_mat34v_scale(natural, from_x100(mult_x100));
        wr_f32(ped + ENT_SCALE_XY_OFF, target_enc);
        wr_f32(ped + ENT_SCALE_Z_OFF, target_enc);
    }

    /// Installs (or cleanly chains) the `CPedMetaPedScale::ApplyScale` zero-flicker post-hook.
    pub fn install() {
        HOOK_ENABLED.store(true, Ordering::Release);
        // SAFETY: verified 13-byte PIC prologue at `0x00B4_B010`, chained safely via `detour_or_chain_rva`.
        match unsafe {
            crate::wardrobe_native::detour_or_chain_rva(
                RVA_APPLY_SCALE,
                PROLOGUE_APPLY_SCALE,
                hook_apply_scale as *const () as usize,
                &ORIG_APPLY_SCALE,
            )
        } {
            Ok(mode) => {
                viper::log!("height: installed CPedMetaPedScale::ApplyScale hook ({mode})");
            }
            Err(e) => {
                viper::log!("height: ApplyScale hook skipped ({e}) — using per-frame fallback");
            }
        }
    }

    /// Disables the `ApplyScale` post-hook cleanly on unload.
    pub fn shutdown() {
        HOOK_ENABLED.store(false, Ordering::Release);
        SLOT_YIELDING[0].store(false, Ordering::Release);
        SLOT_YIELDING[1].store(false, Ordering::Release);
        clear_tracked_peds();
    }

    /// Reads the ped's current live `(scale_xy, scale_z)` from `Mat34V` (`+0x5C` / `+0x6C`).
    pub fn read_live_scale(ped_addr: usize) -> Option<(f32, f32)> {
        if !is_valid_ped_matrix(ped_addr) {
            return None;
        }
        let xy = decode_mat34v_scale(rd::<f32>(ped_addr + ENT_SCALE_XY_OFF)?);
        let z = decode_mat34v_scale(rd::<f32>(ped_addr + ENT_SCALE_Z_OFF)?);
        Some((xy, z))
    }

    /// Reads the raw encoded `(xy_enc, z_enc)` floats at `ped + 0x5C` / `ped + 0x6C`.
    pub fn read_live_encoded(ped_addr: usize) -> Option<(f32, f32)> {
        if !is_valid_ped_matrix(ped_addr) {
            return None;
        }
        let xy = rd::<f32>(ped_addr + ENT_SCALE_XY_OFF)?;
        let z = rd::<f32>(ped_addr + ENT_SCALE_Z_OFF)?;
        Some((xy, z))
    }

    /// Queries GTA VI's native `CPed::GetNaturalMetaPedScale(ped)` (`0x1427AB7D0`) when prologue
    /// matches, returning the ped's vanilla MetaPed height scale if present.
    fn query_engine_natural_scale(ped_addr: usize) -> Option<f32> {
        let base = hooks::game_base();
        let size = hooks::game_size();
        if base == 0 || !is_valid_ped_matrix(ped_addr) {
            return None;
        }
        // SAFETY: checking immutable `.text` prologue bytes inside the mapped game image.
        let intact = unsafe {
            !hooks::is_prologue_patched(
                base,
                size,
                RVA_GET_NATURAL_METAPED_SCALE,
                PROLOGUE_GET_NATURAL_METAPED_SCALE,
            )
        };
        if !intact {
            return None;
        }
        // SAFETY: exact verified 1.0.2.1 `CPed::GetNaturalMetaPedScale(CPed*) -> f32` ABI.
        let f: unsafe extern "system" fn(usize) -> f32 =
            unsafe { core::mem::transmute(base + RVA_GET_NATURAL_METAPED_SCALE as usize) };
        let s = unsafe { f(ped_addr) };
        (s.is_finite() && (0.50..=1.50).contains(&s)).then_some(s)
    }

    /// Resolves and caches the vanilla natural scale for `ped_addr` (and optional protagonist `slot`).
    pub fn natural_scale_of(ped_addr: usize, slot: Option<usize>) -> f32 {
        if let Some(s) = slot.and_then(cached_natural_scale) {
            return s;
        }
        if let Some(s) = query_engine_natural_scale(ped_addr) {
            if let Some(sl) = slot {
                store_natural_scale(sl, s);
            }
            return s;
        }
        if let Some((xy, _)) = read_live_scale(ped_addr) {
            if (0.75..=1.25).contains(&xy) {
                if let Some(sl) = slot {
                    store_natural_scale(sl, xy);
                }
                return xy;
            }
        }
        1.0
    }

    /// Applies `mult` (`0.50..=2.00`) onto `ped_addr`'s native `Mat34V` scale lanes (`+0x5C` / `+0x6C`).
    ///
    /// When `is_vanilla(mult)` and `!force_restore_vanilla`, does nothing (`None`) so vanilla peds
    /// are never touched unnecessarily. When `force_restore_vanilla` is `true`, restores the exact
    /// cached/engine `natural_scale` (`natural - 1.0`) back to `+0x5C` and `+0x6C`.
    pub fn apply_to_ped(
        ped_addr: usize,
        slot: Option<usize>,
        mult: f32,
        force_restore_vanilla: bool,
    ) -> Option<ApplyOutcome> {
        if !is_valid_ped_matrix(ped_addr) {
            return None;
        }
        let m = clamp(mult);
        if let Some(sl) = slot {
            track_ped(ped_addr, sl, m);
        }
        if is_vanilla(m) && !force_restore_vanilla {
            return None;
        }
        let natural = natural_scale_of(ped_addr, slot);
        let target_enc = encode_mat34v_scale(natural, m);
        let cur_xy = rd::<f32>(ped_addr + ENT_SCALE_XY_OFF)?;
        let cur_z = rd::<f32>(ped_addr + ENT_SCALE_Z_OFF)?;
        let effective = target_enc + 1.0;
        if (cur_xy - target_enc).abs() <= 0.0005 && (cur_z - target_enc).abs() <= 0.0005 {
            return Some(ApplyOutcome { natural, effective, encoded: target_enc, wrote: false });
        }
        wr_f32(ped_addr + ENT_SCALE_XY_OFF, target_enc);
        wr_f32(ped_addr + ENT_SCALE_Z_OFF, target_enc);
        Some(ApplyOutcome { natural, effective, encoded: target_enc, wrote: true })
    }
}

#[cfg(not(all(not(test), target_os = "windows", target_arch = "x86_64")))]
mod runtime {
    use super::*;

    pub fn install() {
        HOOK_ENABLED.store(true, Ordering::Release);
    }

    pub fn shutdown() {
        HOOK_ENABLED.store(false, Ordering::Release);
        SLOT_YIELDING[0].store(false, Ordering::Release);
        SLOT_YIELDING[1].store(false, Ordering::Release);
        clear_tracked_peds();
    }

    pub fn read_live_scale(_ped_addr: usize) -> Option<(f32, f32)> {
        None
    }

    pub fn read_live_encoded(_ped_addr: usize) -> Option<(f32, f32)> {
        None
    }

    pub fn natural_scale_of(_ped_addr: usize, slot: Option<usize>) -> f32 {
        slot.and_then(cached_natural_scale).unwrap_or(1.0)
    }

    pub fn apply_to_ped(
        _ped_addr: usize,
        _slot: Option<usize>,
        _mult: f32,
        _force_restore_vanilla: bool,
    ) -> Option<ApplyOutcome> {
        None
    }
}

/// Installs the zero-flicker `CPedMetaPedScale::ApplyScale` post-hook.
pub fn install() {
    runtime::install();
}

/// Disables the `ApplyScale` post-hook cleanly on unload.
pub fn shutdown() {
    runtime::shutdown();
}

/// Reads the live `(scale_xy, scale_z)` from a ped's native `Mat34V` (`+0x5C` / `+0x6C`).
#[allow(dead_code)]
pub fn read_live_scale(ped_addr: usize) -> Option<(f32, f32)> {
    runtime::read_live_scale(ped_addr)
}

/// Reads the raw encoded `(xy_enc, z_enc)` floats at `ped + 0x5C` / `ped + 0x6C`.
pub fn read_live_encoded(ped_addr: usize) -> Option<(f32, f32)> {
    runtime::read_live_encoded(ped_addr)
}

/// Resolves the ped's vanilla natural MetaPed scale (caching per protagonist slot).
#[allow(dead_code)]
pub fn natural_scale_of(ped_addr: usize, slot: Option<usize>) -> f32 {
    runtime::natural_scale_of(ped_addr, slot)
}

/// Applies `mult` (`0.50..=2.00`) to `ped_addr`'s native `Mat34V` scale (`+0x5C` / `+0x6C`).
pub fn apply_to_ped(
    ped_addr: usize,
    slot: Option<usize>,
    mult: f32,
    force_restore_vanilla: bool,
) -> Option<ApplyOutcome> {
    runtime::apply_to_ped(ped_addr, slot, mult, force_restore_vanilla)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamp_and_vanilla_semantics() {
        assert_eq!(clamp(0.10), 0.50);
        assert_eq!(clamp(0.50), 0.50);
        assert_eq!(clamp(1.00), 1.00);
        assert_eq!(clamp(1.374), 1.37);
        assert_eq!(clamp(1.376), 1.38);
        assert_eq!(clamp(2.00), 2.00);
        assert_eq!(clamp(5.00), 2.00);
        assert_eq!(clamp(f32::NAN), 1.00);
        assert_eq!(clamp(f32::INFINITY), 1.00);

        assert!(is_vanilla(1.00));
        assert!(is_vanilla(1.002));
        assert!(!is_vanilla(0.98));
        assert!(!is_vanilla(1.02));
        assert!(!is_vanilla(0.50));
        assert!(!is_vanilla(2.00));
    }

    #[test]
    fn mat34v_scale_encoding_preserves_natural_height() {
        // Default 1.00 natural scale: 1.00x -> 0.0, 0.50x -> -0.5, 2.00x -> +1.0.
        assert!((encode_mat34v_scale(1.0, 1.0) - 0.0).abs() < 1e-6);
        assert!((encode_mat34v_scale(1.0, 0.5) - (-0.5)).abs() < 1e-6);
        assert!((encode_mat34v_scale(1.0, 2.0) - 1.0).abs() < 1e-6);
        assert!((decode_mat34v_scale(-0.5) - 0.5).abs() < 1e-6);
        assert!((decode_mat34v_scale(1.0) - 2.0).abs() < 1e-6);

        // Non-1.0 natural protagonist scale (e.g. Lucia at 0.94):
        // Vanilla (1.00x) MUST restore -0.06 (0.94), NOT 0.0 (1.00)!
        let lucia_nat = 0.94;
        let enc_vanilla = encode_mat34v_scale(lucia_nat, 1.00);
        assert!((decode_mat34v_scale(enc_vanilla) - 0.94).abs() < 1e-5);
        let enc_double = encode_mat34v_scale(lucia_nat, 2.00);
        assert!((decode_mat34v_scale(enc_double) - 1.88).abs() < 1e-5);
        let enc_half = encode_mat34v_scale(lucia_nat, 0.50);
        assert!((decode_mat34v_scale(enc_half) - 0.47).abs() < 1e-5);
    }

    #[test]
    fn x100_and_parse_round_trip() {
        assert_eq!(to_x100(0.50), 50);
        assert_eq!(to_x100(1.00), 100);
        assert_eq!(to_x100(2.00), 200);
        assert_eq!(from_x100(50), 0.50);
        assert_eq!(from_x100(100), 1.00);
        assert_eq!(from_x100(200), 2.00);
        assert_eq!(from_x100(10), 0.50);
        assert_eq!(from_x100(999), 2.00);

        assert_eq!(parse_value("1.50"), Some(1.50));
        assert_eq!(parse_value("0.50x"), Some(0.50));
        assert_eq!(parse_value("2.00X"), Some(2.00));
        assert_eq!(parse_value("vanilla"), Some(1.00));
        assert_eq!(parse_value("invalid"), None);

        assert_eq!(format_scale(1.00), "1.00x (Vanilla)");
        assert_eq!(format_scale(0.50), "0.50x");
        assert_eq!(format_scale(2.00), "2.00x");
    }

    #[test]
    fn wardrobe_and_classic_presets_cover_full_050_to_200_range_with_vanilla_restore() {
        assert_eq!(WARDROBE_PRESETS[0].0, 100);
        assert!(WARDROBE_PRESETS[0].1.contains("Restore"));
        assert!(WARDROBE_PRESETS.iter().any(|&(x, _)| x == 50));
        assert!(WARDROBE_PRESETS.iter().any(|&(x, _)| x == 200));
        for &(x, _) in WARDROBE_PRESETS {
            assert!((MIN_X100..=MAX_X100).contains(&x));
        }
        assert!(CLASSIC_PRESETS.iter().any(|&(v, _)| (v - 0.50).abs() < 1e-4));
        assert!(CLASSIC_PRESETS.iter().any(|&(v, _)| (v - 2.00).abs() < 1e-4));
    }

    #[test]
    fn tracked_ped_table_tracks_updates_and_clears_lock_free() {
        clear_tracked_peds();
        let lucia = 0x2_6248_86C0usize;
        let mirror = 0x2_6248_E0C0usize;
        let jason = 0x2_6248_92C0usize;

        track_ped(lucia, 1, 0.75);
        track_ped(mirror, 1, 0.75);
        track_ped(jason, 0, 1.25);
        assert_eq!(lookup_tracked_ped(lucia), Some((1, 75)));
        assert_eq!(lookup_tracked_ped(mirror), Some((1, 75)));
        assert_eq!(lookup_tracked_ped(jason), Some((0, 125)));

        // Updating Lucia's slot propagates to both player and Wardrobe mirror ped.
        set_slot_mult(1, 1.50);
        assert_eq!(lookup_tracked_ped(lucia), Some((1, 150)));
        assert_eq!(lookup_tracked_ped(mirror), Some((1, 150)));
        assert_eq!(lookup_tracked_ped(jason), Some((0, 125)));

        clear_tracked_peds();
        assert_eq!(lookup_tracked_ped(lucia), None);
    }

    #[test]
    fn external_lock_guard_yields_during_visf_intimacy_and_restores_on_exit() {
        let mut g = ExternalLockGuard::default();
        let ped = 0x2_6248_86C0usize;
        let anchor = [-5635.65, 3601.76, 83.13];
        let target_enc = encode_mat34v_scale(0.942, 0.60); // -0.435

        // Normal gameplay: scale sticks -> Apply, never yields.
        assert_eq!(g.step(1000, ped, anchor, target_enc, target_enc, target_enc, 0), SyncAction::Apply);
        g.note_write(ped, anchor, target_enc, 1000, 0);
        assert_eq!(g.step(1016, ped, anchor, target_enc, target_enc, target_enc, 0), SyncAction::Apply);
        assert!(!g.is_yielding());

        // VISF intimacy starts: `anchor_ped_matrix` overwrites `+0x5C/+0x6C` to exact `0.0` every frame
        // while keeping ped locked at `anchor`. After 3 consecutive frames -> EnteredYield!
        assert_eq!(g.step(2000, ped, anchor, 0.0, 0.0, target_enc, 0), SyncAction::Apply);
        g.note_write(ped, anchor, target_enc, 2000, 0);
        assert_eq!(g.step(2016, ped, anchor, 0.0, 0.0, target_enc, 0), SyncAction::Apply);
        g.note_write(ped, anchor, target_enc, 2016, 0);
        assert_eq!(g.step(2032, ped, anchor, 0.0, 0.0, target_enc, 0), SyncAction::Apply);
        g.note_write(ped, anchor, target_enc, 2032, 0);
        assert_eq!(g.step(2048, ped, anchor, 0.0, 0.0, target_enc, 0), SyncAction::EnteredYield);
        assert!(g.is_yielding());

        // Stage switch adds +0.037m floor clearance lift: MUST stay cleanly yielded!
        let lifted = [-5635.65, 3601.76, 83.167];
        assert_eq!(g.step(3000, ped, lifted, 0.0, 0.0, target_enc, 0), SyncAction::Yielding);
        assert!(g.is_yielding());

        // Scene exits -> ped teleports back to pre-scene pos (> 0.25m away) -> ExitedYield!
        let restored = [-5634.50, 3602.10, 83.13];
        assert_eq!(g.step(4000, ped, restored, 0.0, 0.0, target_enc, 0), SyncAction::ExitedYield);
        assert!(!g.is_yielding());

        // Also verify ApplyScale hit (post-scene outfit restore) exits yield even without walking!
        g.note_write(ped, anchor, target_enc, 5000, 1);
        assert_eq!(g.step(5016, ped, anchor, 0.0, 0.0, target_enc, 1), SyncAction::Apply);
        g.note_write(ped, anchor, target_enc, 5016, 1);
        assert_eq!(g.step(5032, ped, anchor, 0.0, 0.0, target_enc, 1), SyncAction::Apply);
        g.note_write(ped, anchor, target_enc, 5032, 1);
        assert_eq!(g.step(5048, ped, anchor, 0.0, 0.0, target_enc, 1), SyncAction::EnteredYield);
        assert_eq!(g.step(5400, ped, anchor, 0.0, 0.0, target_enc, 2), SyncAction::ExitedYield);
        assert!(!g.is_yielding());
    }
}
