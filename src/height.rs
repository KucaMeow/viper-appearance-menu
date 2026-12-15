//! Native GTA VI (1.0.2.1) Ped Height Scaling (`0.50x` to `2.00x` + Restore to Vanilla).
//!
//! Uses GTA VI's native `CEntity` `Mat34V` scale lanes (`col1.w` at `+0x5C`, `col2.w` at `+0x6C`),
//! verified directly from `game_scarlett_master.exe` 1.0.2.1:
//! - `0x1435A1BB0` (`CEntity::GetScaleXY`): `*(f32*)(ent + 0x5C) + 1.0`
//! - `0x1435A1BC0` (`CEntity::GetScaleZ`):  `*(f32*)(ent + 0x6C) + 1.0`
//! - `0x140B4B010` (`CPedMetaPedScale::ApplyScale`): writes `scale - 1.0` to `+0x5C` and `+0x6C`
//! - `0x1427AB7D0` (`CPed::GetNaturalMetaPedScale`): queries the ped's vanilla MetaPed scale
//! - `0x141A3A670` (`ENTITY_SET_HEADING`) & `0x14506DD20` (physics sync): preserve `+0x5C` & `+0x6C`
//!
//! Why native `Mat34V` scaling is strictly superior to skeleton hooks:
//! - **Zero hooks**: 100% compatible with `bbc-mods` / `vi_body.dll` CBBE (`ApplyBodyshape`,
//!   `crSkeleton::PoseAndUpdateFused`, `LookupFlex`), `VISF`, and `Outfit Tools`.
//! - **Full visual lockstep**: body geometry, CBBE morphs, hair/beard groom strands, simulated
//!   clothing, tattoos, weapons, shadows, and vehicle seating all scale together with zero seams.
//! - **Exact vanilla preservation**: keeps each protagonist's natural MetaPed height untouched when
//!   set to `1.00x (Vanilla)`, and restores the exact natural scale when resetting to vanilla.

use alloc::format;
use alloc::string::String;
use core::sync::atomic::{AtomicU32, Ordering};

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

/// Result of applying or verifying height scale on a live ped.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ApplyOutcome {
    /// Natural vanilla scale of this ped (e.g. `1.00`).
    pub natural: f32,
    /// Effective `Mat34V` scale (`natural * mult`) now stored on the ped.
    pub effective: f32,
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

    /// Reads the ped's current live `(scale_xy, scale_z)` from `Mat34V` (`+0x5C` / `+0x6C`).
    pub fn read_live_scale(ped_addr: usize) -> Option<(f32, f32)> {
        if !is_valid_ped_matrix(ped_addr) {
            return None;
        }
        let xy = decode_mat34v_scale(rd::<f32>(ped_addr + ENT_SCALE_XY_OFF)?);
        let z = decode_mat34v_scale(rd::<f32>(ped_addr + ENT_SCALE_Z_OFF)?);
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
        if is_vanilla(m) && !force_restore_vanilla {
            return None;
        }
        let natural = natural_scale_of(ped_addr, slot);
        let target_enc = encode_mat34v_scale(natural, m);
        let cur_xy = rd::<f32>(ped_addr + ENT_SCALE_XY_OFF)?;
        let cur_z = rd::<f32>(ped_addr + ENT_SCALE_Z_OFF)?;
        let effective = target_enc + 1.0;
        if (cur_xy - target_enc).abs() <= 0.0005 && (cur_z - target_enc).abs() <= 0.0005 {
            return Some(ApplyOutcome { natural, effective, wrote: false });
        }
        wr_f32(ped_addr + ENT_SCALE_XY_OFF, target_enc);
        wr_f32(ped_addr + ENT_SCALE_Z_OFF, target_enc);
        Some(ApplyOutcome { natural, effective, wrote: true })
    }
}

#[cfg(not(all(not(test), target_os = "windows", target_arch = "x86_64")))]
mod runtime {
    use super::*;

    pub fn read_live_scale(_ped_addr: usize) -> Option<(f32, f32)> {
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

/// Reads the live `(scale_xy, scale_z)` from a ped's native `Mat34V` (`+0x5C` / `+0x6C`).
#[allow(dead_code)]
pub fn read_live_scale(ped_addr: usize) -> Option<(f32, f32)> {
    runtime::read_live_scale(ped_addr)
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
}
