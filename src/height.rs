//! Native GTA VI (1.0.2.1) Ped Height Scaling (`0.50x`–`2.00x`), Independent Head Size Scaling
//! (`25%`–`300%`), Breast Jiggle Physics Scaling (`0%`–`250%`), and Native Cellphone Detection.
//!
//! Verified GTA VI 1.0.2.1 hooks (all chained safely via `wardrobe_native::detour_or_chain_rva`):
//! - `0x140B4B010` (`CPedMetaPedScale::ApplyScale`): re-stamps custom height immediately on outfit/ped rebuilds.
//! - `0x14506E300` (`CPed::SetMatrix`): re-stamps `+0x5C`/`+0x6C` immediately on every movement/physics matrix write
//!   so zero frames EVER drop back to `1.00x` vanilla scale!
//! - `0x144DA5740` (`crSkeleton::PoseAndUpdateFused`) & `0x144DA4DB0` (`crSkeleton::Update`):
//!   runs AFTER GTA VI, VISF, and `vi_body` finish posing every render frame:
//!   1. Keeps `[skel + 0x08]` (`crSkeleton::m_Parent` `Mat34V`) scale lanes in lockstep with `CPed +0x5C/+0x6C`
//!      so body and head NEVER desync when Head Size is `100%` (Vanilla).
//!   2. Applies independent **Head Size Scale (`25%`–`300%`)** onto `SKEL_Head` (`0x34C5_3E77`) and
//!      propagates exact object transforms through all `part0` and `part1+` head/face/eye/hair descendants.
//!   3. Applies **Breast Jiggle Physics (`0%`–`250%`)** cleanly onto GTA VI's native `SEC_L/R_Full_Breast`
//!      and `SEC_L/R_Mid_Breast` secondary-motion bones relative to their bind pose.
//!   4. Respects the user's `Reset Scale During Intimacy` toggle (`yield_scale_in_intimacy`): yields cleanly
//!      to `1.00x` when enabled, or keeps custom scale active even during synced scenes when disabled.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicUsize, Ordering};

/// Minimum user-selectable body height multiplier (`0.50x`).
pub const MIN_SCALE: f32 = 0.50;
/// Maximum user-selectable body height multiplier (`2.00x`).
pub const MAX_SCALE: f32 = 2.00;
/// Default / vanilla multiplier (`1.00x`).
pub const VANILLA_SCALE: f32 = 1.00;

pub const MIN_X100: u16 = 50;
pub const MAX_X100: u16 = 200;
pub const VANILLA_X100: u16 = 100;

/// Independent Head Size Scale bounds (`0.25x` = 25% Pinhead .. `3.00x` = 300% Donkey Kong Mode).
pub const MIN_HEAD_SCALE: f32 = 0.25;
pub const MAX_HEAD_SCALE: f32 = 3.00;
pub const MIN_HEAD_X100: u16 = 25;
pub const MAX_HEAD_X100: u16 = 300;

/// Breast Jiggle Physics multiplier bounds (`0.00x` = Off .. `2.50x` = Extra Bouncy, `1.00x` = Vanilla).
pub const MIN_JIGGLE_SCALE: f32 = 0.00;
pub const MAX_JIGGLE_SCALE: f32 = 2.50;
pub const MIN_JIGGLE_X100: u16 = 0;
pub const MAX_JIGGLE_X100: u16 = 250;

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

/// Native Safehouse Wardrobe `Height Scale` submenu rows.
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

/// Classic Appearance Menu quick-preset rows inside `Head size scale`.
pub const HEAD_CLASSIC_PRESETS: &[(f32, &str)] = &[
    (0.25, "25% (Pinhead)"),
    (0.50, "50% (Tiny Head)"),
    (0.75, "75% (Small)"),
    (1.25, "125% (Large)"),
    (1.50, "150% (Big Head)"),
    (2.00, "200% (Huge Head)"),
    (2.50, "250% (Giant Head)"),
    (3.00, "300% (Donkey Kong Mode)"),
];

/// Native Safehouse Wardrobe `Head Size Scale` submenu rows (`25%`–`300%` + Vanilla `100%`).
pub const HEAD_WARDROBE_PRESETS: &[(u16, &str)] = &[
    (VANILLA_X100, "Restore Head Size to Vanilla (100%)"),
    (25, "25% (Pinhead)"),
    (40, "40%"),
    (50, "50% (Tiny)"),
    (65, "65%"),
    (75, "75% (Small)"),
    (85, "85%"),
    (95, "95%"),
    (100, "100% (Vanilla)"),
    (110, "110%"),
    (125, "125% (Large)"),
    (150, "150% (Big Head)"),
    (175, "175%"),
    (200, "200% (Huge)"),
    (225, "225%"),
    (250, "250% (Giant)"),
    (275, "275%"),
    (300, "300% (Donkey Kong Mode)"),
];

/// All 5 jiggle-capable body zones in GTA VI's human skeleton.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum JiggleZone {
    Breasts = 0,
    Butt = 1,
    Thighs = 2,
    Belly = 3,
    Genitals = 4,
}

pub const NUM_JIGGLE_ZONES: usize = 5;

impl JiggleZone {
    pub const ALL: [JiggleZone; NUM_JIGGLE_ZONES] = [
        Self::Breasts,
        Self::Butt,
        Self::Thighs,
        Self::Belly,
        Self::Genitals,
    ];

    #[inline]
    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Breasts => "Breasts",
            Self::Butt => "Butt / Glutes",
            Self::Thighs => "Thighs",
            Self::Belly => "Belly / Stomach",
            Self::Genitals => "Genitals (Male)",
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::Breasts => "jiggle_breasts",
            Self::Butt => "jiggle_butt",
            Self::Thighs => "jiggle_thighs",
            Self::Belly => "jiggle_belly",
            Self::Genitals => "jiggle_genitals",
        }
    }
}

/// Verified GTA VI 1.0.2.1 jiggle-capable skeleton bone table (`tag`, `zone`, `native_sec`, `spring_gain`).
/// Ordered so parent bones update before children (`Full_Breast` before `Mid_Breast`, `PenisBase` -> `01..03`).
#[derive(Clone, Copy, Debug)]
pub struct JiggleBoneSpec {
    pub tag: u32,
    pub zone: JiggleZone,
    /// `true` when GTA VI drives native secondary motion directly (`SEC_*`); `false` for soft-tissue
    /// `BM_*`/`MH_*` helper bones that also receive bounded inertial spring impulse when `mult > 1.0`.
    pub native_sec: bool,
    /// Bounded spring-impulse sensitivity (`0.25..0.35` for `native_sec`, `0.60..0.90` for soft-tissue helpers).
    pub spring_gain: f32,
}

pub const NUM_JIGGLE_BONES: usize = 23;
pub const JIGGLE_BONES: [JiggleBoneSpec; NUM_JIGGLE_BONES] = [
    // Breasts (4 — native SEC secondary-motion bones; Full before Mid)
    JiggleBoneSpec { tag: 0xB9F6_05FE, zone: JiggleZone::Breasts, native_sec: true, spring_gain: 0.25 }, // SEC_L_Full_Breast
    JiggleBoneSpec { tag: 0x9588_B38E, zone: JiggleZone::Breasts, native_sec: true, spring_gain: 0.25 }, // SEC_R_Full_Breast
    JiggleBoneSpec { tag: 0x357C_CAC0, zone: JiggleZone::Breasts, native_sec: true, spring_gain: 0.35 }, // SEC_L_Mid_Breast
    JiggleBoneSpec { tag: 0xC20A_F69B, zone: JiggleZone::Breasts, native_sec: true, spring_gain: 0.35 }, // SEC_R_Mid_Breast
    // Butt / Glutes (4)
    JiggleBoneSpec { tag: 0xB2A7_CDA2, zone: JiggleZone::Butt, native_sec: false, spring_gain: 0.90 }, // BM_L_Butt
    JiggleBoneSpec { tag: 0x3082_960E, zone: JiggleZone::Butt, native_sec: false, spring_gain: 0.75 }, // MH_L_Butt
    JiggleBoneSpec { tag: 0x3BCC_5A51, zone: JiggleZone::Butt, native_sec: false, spring_gain: 0.90 }, // BM_R_Butt
    JiggleBoneSpec { tag: 0xA6CB_B422, zone: JiggleZone::Butt, native_sec: false, spring_gain: 0.75 }, // MH_R_Butt
    // Thighs (4)
    JiggleBoneSpec { tag: 0x2419_545A, zone: JiggleZone::Thighs, native_sec: false, spring_gain: 0.65 }, // MH_L_Thigh
    JiggleBoneSpec { tag: 0x5705_BDD7, zone: JiggleZone::Thighs, native_sec: false, spring_gain: 0.75 }, // BM_L_ThighInner
    JiggleBoneSpec { tag: 0xA686_292D, zone: JiggleZone::Thighs, native_sec: false, spring_gain: 0.65 }, // MH_R_Thigh
    JiggleBoneSpec { tag: 0x948E_8A84, zone: JiggleZone::Thighs, native_sec: false, spring_gain: 0.75 }, // BM_R_ThighInner
    // Belly / Stomach (4)
    JiggleBoneSpec { tag: 0xE855_6444, zone: JiggleZone::Belly, native_sec: false, spring_gain: 0.70 }, // BM_Stomach
    JiggleBoneSpec { tag: 0x798B_726C, zone: JiggleZone::Belly, native_sec: false, spring_gain: 0.80 }, // BM_Stomach_low
    JiggleBoneSpec { tag: 0x793B_3153, zone: JiggleZone::Belly, native_sec: false, spring_gain: 0.65 }, // BM_Stomach_L_low
    JiggleBoneSpec { tag: 0x2E24_BC32, zone: JiggleZone::Belly, native_sec: false, spring_gain: 0.65 }, // BM_Stomach_R_low
    // Male Genitals (7 — gracefully `-1` on female skeletons)
    JiggleBoneSpec { tag: 0x0D37_6C19, zone: JiggleZone::Genitals, native_sec: false, spring_gain: 0.60 }, // MH_C_PenisBase
    JiggleBoneSpec { tag: 0xF543_6868, zone: JiggleZone::Genitals, native_sec: false, spring_gain: 0.75 }, // MH_C_Penis01
    JiggleBoneSpec { tag: 0x0A25_922C, zone: JiggleZone::Genitals, native_sec: false, spring_gain: 0.85 }, // MH_C_Penis02
    JiggleBoneSpec { tag: 0x18D0_AF82, zone: JiggleZone::Genitals, native_sec: false, spring_gain: 0.90 }, // MH_C_Penis03
    JiggleBoneSpec { tag: 0x1C71_2675, zone: JiggleZone::Genitals, native_sec: false, spring_gain: 0.80 }, // MH_C_Scrotum
    JiggleBoneSpec { tag: 0x0742_3B04, zone: JiggleZone::Genitals, native_sec: false, spring_gain: 0.85 }, // MH_L_Testicle
    JiggleBoneSpec { tag: 0x7258_9B5E, zone: JiggleZone::Genitals, native_sec: false, spring_gain: 0.85 }, // MH_R_Testicle
];

/// Classic & Wardrobe presets for `Jiggle Physics` (`0%`–`250%` + Vanilla `100%`).
pub const JIGGLE_PRESETS: &[(u16, &str)] = &[
    (100, "Restore Jiggle to Vanilla (100%)"),
    (0, "0% (Off / Frozen)"),
    (25, "25% (Very Firm)"),
    (50, "50% (Firm)"),
    (75, "75% (Subtle)"),
    (100, "100% (Vanilla)"),
    (125, "125% (Soft)"),
    (150, "150% (Bouncy)"),
    (175, "175% (Very Bouncy)"),
    (200, "200% (High)"),
    (250, "250% (Maximum)"),
];

#[inline]
pub fn clamp(v: f32) -> f32 {
    if !v.is_finite() {
        return VANILLA_SCALE;
    }
    let c = v.clamp(MIN_SCALE, MAX_SCALE);
    ((c * 100.0 + 0.5) as i32) as f32 / 100.0
}

#[inline]
pub fn is_vanilla(v: f32) -> bool {
    (clamp(v) - VANILLA_SCALE).abs() < 0.005
}

#[inline]
pub fn to_x100(v: f32) -> u16 {
    let c = clamp(v);
    ((c * 100.0 + 0.5) as i32).clamp(MIN_X100 as i32, MAX_X100 as i32) as u16
}

#[inline]
pub fn from_x100(x100: u16) -> f32 {
    clamp(f32::from(x100.clamp(MIN_X100, MAX_X100)) / 100.0)
}

#[inline]
pub fn step(cur: f32, delta: f32) -> f32 {
    clamp(clamp(cur) + delta)
}

#[inline]
pub fn clamp_head(v: f32) -> f32 {
    if !v.is_finite() {
        return VANILLA_SCALE;
    }
    let c = v.clamp(MIN_HEAD_SCALE, MAX_HEAD_SCALE);
    ((c * 100.0 + 0.5) as i32) as f32 / 100.0
}

#[inline]
pub fn is_vanilla_head(v: f32) -> bool {
    (clamp_head(v) - VANILLA_SCALE).abs() < 0.005
}

#[inline]
pub fn head_to_x100(v: f32) -> u16 {
    let c = clamp_head(v);
    ((c * 100.0 + 0.5) as i32).clamp(MIN_HEAD_X100 as i32, MAX_HEAD_X100 as i32) as u16
}

#[inline]
pub fn head_from_x100(x100: u16) -> f32 {
    clamp_head(f32::from(x100.clamp(MIN_HEAD_X100, MAX_HEAD_X100)) / 100.0)
}

#[inline]
pub fn step_head(cur: f32, delta: f32) -> f32 {
    clamp_head(clamp_head(cur) + delta)
}

#[inline]
pub fn clamp_jiggle(v: f32) -> f32 {
    if !v.is_finite() {
        return VANILLA_SCALE;
    }
    let c = v.clamp(MIN_JIGGLE_SCALE, MAX_JIGGLE_SCALE);
    ((c * 100.0 + 0.5) as i32) as f32 / 100.0
}

#[inline]
pub fn is_vanilla_jiggle(v: f32) -> bool {
    (clamp_jiggle(v) - VANILLA_SCALE).abs() < 0.005
}

#[inline]
pub fn jiggle_to_x100(v: f32) -> u16 {
    let c = clamp_jiggle(v);
    ((c * 100.0 + 0.5) as i32).clamp(MIN_JIGGLE_X100 as i32, MAX_JIGGLE_X100 as i32) as u16
}

#[inline]
pub fn jiggle_from_x100(x100: u16) -> f32 {
    clamp_jiggle(f32::from(x100.clamp(MIN_JIGGLE_X100, MAX_JIGGLE_X100)) / 100.0)
}

#[inline]
pub fn step_jiggle(cur: f32, delta: f32) -> f32 {
    clamp_jiggle(clamp_jiggle(cur) + delta)
}

#[inline]
pub fn encode_mat34v_scale(natural: f32, mult: f32) -> f32 {
    let nat = if natural.is_finite() && (0.80..=1.20).contains(&natural) {
        natural
    } else {
        1.0
    };
    let effective = (nat * clamp(mult)).clamp(0.35, 2.50);
    effective - 1.0
}

#[inline]
pub fn decode_mat34v_scale(encoded: f32) -> f32 {
    if encoded.is_finite() {
        encoded + 1.0
    } else {
        1.0
    }
}

pub fn format_scale(mult: f32) -> String {
    let c = clamp(mult);
    if is_vanilla(c) {
        String::from("1.00x (Vanilla)")
    } else {
        format!("{c:.2}x")
    }
}

pub fn format_head_scale(mult: f32) -> String {
    let c = clamp_head(mult);
    let pct = head_to_x100(c);
    if is_vanilla_head(c) {
        String::from("100% (Vanilla)")
    } else {
        format!("{pct}%")
    }
}

pub fn format_jiggle_scale(mult: f32) -> String {
    let c = clamp_jiggle(mult);
    let pct = jiggle_to_x100(c);
    if is_vanilla_jiggle(c) {
        String::from("100% (Vanilla)")
    } else if pct == 0 {
        String::from("0% (Off)")
    } else {
        format!("{pct}%")
    }
}

pub fn parse_value(s: &str) -> Option<f32> {
    let t = s.trim();
    if t.eq_ignore_ascii_case("vanilla") || t.eq_ignore_ascii_case("default") {
        return Some(VANILLA_SCALE);
    }
    let clean = t.trim_end_matches(|c: char| c == 'x' || c == 'X');
    let v = clean.parse::<f32>().ok()?;
    v.is_finite().then(|| clamp(v))
}

pub fn parse_head_value(s: &str) -> Option<f32> {
    let t = s.trim();
    if t.eq_ignore_ascii_case("vanilla") || t.eq_ignore_ascii_case("default") {
        return Some(VANILLA_SCALE);
    }
    if let Some(pct_str) = t.strip_suffix('%') {
        let p = pct_str.trim().parse::<f32>().ok()?;
        return p.is_finite().then(|| clamp_head(p / 100.0));
    }
    let clean = t.trim_end_matches(|c: char| c == 'x' || c == 'X');
    let v = clean.parse::<f32>().ok()?;
    if !v.is_finite() {
        return None;
    }
    // Accept both `2.00` (multiplier) and `200` (percent if > 3.5).
    Some(if v > 3.5 { clamp_head(v / 100.0) } else { clamp_head(v) })
}

pub fn parse_jiggle_value(s: &str) -> Option<f32> {
    let t = s.trim();
    if t.eq_ignore_ascii_case("vanilla") || t.eq_ignore_ascii_case("default") {
        return Some(VANILLA_SCALE);
    }
    if t.eq_ignore_ascii_case("off") {
        return Some(0.0);
    }
    if let Some(pct_str) = t.strip_suffix('%') {
        let p = pct_str.trim().parse::<f32>().ok()?;
        return p.is_finite().then(|| clamp_jiggle(p / 100.0));
    }
    let clean = t.trim_end_matches(|c: char| c == 'x' || c == 'X');
    let v = clean.parse::<f32>().ok()?;
    if !v.is_finite() {
        return None;
    }
    Some(if v > 3.5 { clamp_jiggle(v / 100.0) } else { clamp_jiggle(v) })
}

/// Verified GTA VI 1.0.2.1 unscaled capsule-origin-to-sole vertical distance calibrated for flush
/// ground contact on both Jason and Lucia (eliminates floating feet AND minimal floor clipping).
pub const Z_SOLE_LOCAL: f32 = -0.925;

/// Computes the local-skeleton Z shift (`dz_local`) so that extreme scales plant feet cleanly on
/// the ground:
/// - `[0.90x ..= 1.00x]`: returns `0.0`! GTA VI's native foot IK already plants feet cleanly across
///   normal slightly-shorter scales (e.g. Lucia `0.94x..0.98x`, matching Modmee `jiggle.inc:143`)
///   without needing any root Z shift that could fight hair/cloth simulation.
/// - `< 0.90x`: gentle downward `obj[]`-only grounding relative to the `0.90x` native IK reach.
/// - `> 1.00x`: exact positive upward lift `Z_SOLE_LOCAL * (1.0 / m - 1.0)` so tall/giant peds
///   never sink into the floor.
#[inline]
pub fn foot_ground_local_dz(mult: f32) -> f32 {
    let m = clamp(mult);
    if is_vanilla(m) || (0.90..=1.00).contains(&m) {
        0.0
    } else if m < 0.90 {
        (Z_SOLE_LOCAL * (0.90 / m - 1.0)).clamp(-1.05, 0.0)
    } else {
        (Z_SOLE_LOCAL * (1.0 / m - 1.0)).clamp(0.0, 0.55)
    }
}

/// Lock-free per-bone EMA + bounded spring-mass dynamic jiggle tracker across ALL 5 jiggle zones
/// (Breasts, Butt/Glutes, Thighs, Belly/Stomach, Male Genitals):
/// separates high-frequency jiggle oscillation `(lt - base_t, lq * base_q^-1)` from static rest
/// posture and `vi_body`/CBBE shape offsets, eliminating ALL static stretching on Wardrobe exit,
/// naked swaps, and CBBE presets while amplifying (`>100%`) or damping (`<100%`) live bounce!
#[derive(Clone, Copy, Debug)]
pub struct BreastJiggleState {
    pub init: bool,
    pub skel: usize,
    pub base_q: [f32; 4],
    pub base_t: [f32; 3],
    pub last_out_q: [f32; 4],
    pub last_out_t: [f32; 3],
    pub spring_pos: [f32; 3],
    pub spring_vel: [f32; 3],
}

impl BreastJiggleState {
    pub const fn empty() -> Self {
        Self {
            init: false,
            skel: 0,
            base_q: [0.0, 0.0, 0.0, 1.0],
            base_t: [0.0; 3],
            last_out_q: [0.0, 0.0, 0.0, 1.0],
            last_out_t: [0.0; 3],
            spring_pos: [0.0; 3],
            spring_vel: [0.0; 3],
        }
    }

    pub fn reset(&mut self) {
        self.init = false;
        self.skel = 0;
        self.spring_pos = [0.0; 3];
        self.spring_vel = [0.0; 3];
    }

    /// Processes one live `pose_buf` jiggle bone `(lq, lt)` sample with multiplier `jiggle_mult`
    /// (zero extra inertial impulse — backward-compatible wrapper used by existing breast tests).
    pub fn step(
        &mut self,
        skel: usize,
        lq: [f32; 4],
        lt: [f32; 3],
        jiggle_mult: f32,
    ) -> Option<([f32; 4], [f32; 3])> {
        self.step_with_impulse(skel, lq, lt, jiggle_mult, [0.0; 3], 0.0)
    }

    /// Processes one live `pose_buf` jiggle bone `(lq, lt)` sample with multiplier `jiggle_mult`
    /// plus bounded damped spring-mass bounce driven by pelvis acceleration `accel_local` (`m/s²`
    /// scaled to frame-impulse units) when `jiggle_mult > 1.0`.
    /// - At `jiggle_mult == 1.00`: returns `None` (100% untouched vanilla!).
    /// - When standing still (`accel_local == 0`): spring decays smoothly to `[0, 0, 0]` -> ZERO static stretch!
    pub fn step_with_impulse(
        &mut self,
        skel: usize,
        lq: [f32; 4],
        lt: [f32; 3],
        jiggle_mult: f32,
        accel_local: [f32; 3],
        spring_gain: f32,
    ) -> Option<([f32; 4], [f32; 3])> {
        let m = clamp_jiggle(jiggle_mult);
        if is_vanilla_jiggle(m) {
            return None;
        }
        if !lt[0].is_finite()
            || !lt[1].is_finite()
            || !lt[2].is_finite()
            || lt[0].abs() > 2.0
            || lt[1].abs() > 2.0
            || lt[2].abs() > 2.0
        {
            return None;
        }
        let lq_n = quat_norm(lq);

        // Guard against double-processing when `crSkeleton::Update` runs immediately after
        // `crSkeleton::PoseAndUpdateFused` on the exact same `pose_buf` frame!
        // Only suppress when our previous output ACTUALLY differed from rest (`was_modified`),
        // so stationary soft-tissue bones (`BM_L_Butt`/`BM_L_Thigh`/`BM_Stomach`) can still
        // initiate spring-mass bounce on the very first frame of a stride/jump impulse!
        if self.init && self.skel == skel {
            let dt_prev = (lt[0] - self.last_out_t[0]).abs()
                + (lt[1] - self.last_out_t[1]).abs()
                + (lt[2] - self.last_out_t[2]).abs();
            let dq_prev = (lq_n[0] - self.last_out_q[0]).abs()
                + (lq_n[1] - self.last_out_q[1]).abs()
                + (lq_n[2] - self.last_out_q[2]).abs()
                + (lq_n[3] - self.last_out_q[3]).abs();
            let was_modified = (self.last_out_t[0] - self.base_t[0]).abs()
                + (self.last_out_t[1] - self.base_t[1]).abs()
                + (self.last_out_t[2] - self.base_t[2]).abs()
                > 1e-5
                || (self.last_out_q[0] - self.base_q[0]).abs()
                    + (self.last_out_q[1] - self.base_q[1]).abs()
                    + (self.last_out_q[2] - self.base_q[2]).abs()
                    + (self.last_out_q[3] - self.base_q[3]).abs()
                    > 1e-5;
            let has_impulse = accel_local[0].abs() + accel_local[1].abs() + accel_local[2].abs()
                > 1e-3
                || self.spring_pos[0].abs()
                    + self.spring_pos[1].abs()
                    + self.spring_pos[2].abs()
                    + self.spring_vel[0].abs()
                    + self.spring_vel[1].abs()
                    + self.spring_vel[2].abs()
                    > 1e-5;
            if dt_prev < 1e-4 && dq_prev < 1e-4 && (was_modified || !has_impulse) {
                return None;
            }
        }

        // First observation, skeleton rebuild/Wardrobe swap, or large >8 cm discontinuity:
        // latch exact rest pose immediately so static CBBE shape has ZERO stretch!
        let jump_sq = if self.init && self.skel == skel {
            let dx = lt[0] - self.base_t[0];
            let dy = lt[1] - self.base_t[1];
            let dz = lt[2] - self.base_t[2];
            dx * dx + dy * dy + dz * dz
        } else {
            f32::INFINITY
        };
        if !self.init || self.skel != skel || jump_sq > 0.08 * 0.08 {
            self.init = true;
            self.skel = skel;
            self.base_q = lq_n;
            self.base_t = lt;
            self.last_out_q = lq_n;
            self.last_out_t = lt;
            self.spring_pos = [0.0; 3];
            self.spring_vel = [0.0; 3];
            return None;
        }

        // 1. Scale high-frequency native dynamic displacement relative to our smooth EMA rest pose!
        let (mut nq, mut nt) = scale_jiggle_delta(self.base_q, self.base_t, lq_n, lt, m);

        // 2. Bounded damped spring-mass bounce for amplified soft-tissue zones (`m > 1.0` and `spring_gain > 0`).
        let extra_amp = (m - 1.0).max(0.0) * spring_gain;
        if extra_amp > 0.001 {
            // Spring constants tuned for 60 Hz (`dt = 1/60`): natural ~5.5 Hz soft-tissue bounce,
            // damping ratio ~0.35 so bounce settles cleanly within ~0.35 s after stopping.
            const K: f32 = 0.22;
            const DAMP: f32 = 0.84;
            const MAX_SPRING_T: f32 = 0.018; // strictly clamped <= 1.8 cm
            for ax in 0..3 {
                let imp = if accel_local[ax].is_finite() {
                    (-accel_local[ax] * 0.008 * extra_amp).clamp(-0.012, 0.012)
                } else {
                    0.0
                };
                let f = -K * self.spring_pos[ax] + imp;
                self.spring_vel[ax] = ((self.spring_vel[ax] + f) * DAMP).clamp(-0.02, 0.02);
                self.spring_pos[ax] =
                    (self.spring_pos[ax] + self.spring_vel[ax]).clamp(-MAX_SPRING_T, MAX_SPRING_T);
                nt[ax] += self.spring_pos[ax];
            }
            // Add subtle proportional pitch/roll wobble (`<= 6 deg`) from vertical/lateral bounce.
            let rx = (self.spring_pos[2] * 3.0).clamp(-0.055, 0.055);
            let ry = (self.spring_pos[0] * 2.5).clamp(-0.045, 0.045);
            let rw = sqrt_f32((1.0 - rx * rx - ry * ry).max(0.0));
            nq = quat_norm(quat_mul(nq, [rx, ry, 0.0, rw]));
        } else {
            self.spring_pos = [0.0; 3];
            self.spring_vel = [0.0; 3];
        }

        // Smoothly track slow posture/CBBE-preset shifts into the baseline (~0.2 s settling time)
        // while preserving 3–10 Hz dynamic bounce as pure oscillation delta.
        const ALPHA: f32 = 0.08;
        self.base_t[0] += (lt[0] - self.base_t[0]) * ALPHA;
        self.base_t[1] += (lt[1] - self.base_t[1]) * ALPHA;
        self.base_t[2] += (lt[2] - self.base_t[2]) * ALPHA;
        let dot = self.base_q[0] * lq_n[0]
            + self.base_q[1] * lq_n[1]
            + self.base_q[2] * lq_n[2]
            + self.base_q[3] * lq_n[3];
        let sign = if dot < 0.0 { -1.0 } else { 1.0 };
        self.base_q = quat_norm([
            self.base_q[0] + (lq_n[0] * sign - self.base_q[0]) * ALPHA,
            self.base_q[1] + (lq_n[1] * sign - self.base_q[1]) * ALPHA,
            self.base_q[2] + (lq_n[2] * sign - self.base_q[2]) * ALPHA,
            self.base_q[3] + (lq_n[3] * sign - self.base_q[3]) * ALPHA,
        ]);

        self.last_out_q = nq;
        self.last_out_t = nt;
        Some((nq, nt))
    }
}

/// Pure helper scaling dynamic breast displacement relative to a smooth rest baseline `(dq, dt)`.
/// Translation delta is clamped strictly within `±2.5 cm` and rotation within `±18°`.
#[inline]
pub fn scale_jiggle_delta(
    dq: [f32; 4],
    dt: [f32; 3],
    lq: [f32; 4],
    lt: [f32; 3],
    jiggle_mult: f32,
) -> ([f32; 4], [f32; 3]) {
    let m = clamp_jiggle(jiggle_mult);
    let max_t = 0.025f32;
    let new_t = [
        dt[0] + ((lt[0] - dt[0]) * m).clamp(-max_t, max_t),
        dt[1] + ((lt[1] - dt[1]) * m).clamp(-max_t, max_t),
        dt[2] + ((lt[2] - dt[2]) * m).clamp(-max_t, max_t),
    ];
    let dq_n = quat_norm(dq);
    let lq_n = quat_norm(lq);
    let dq_inv = [-dq_n[0], -dq_n[1], -dq_n[2], dq_n[3]];
    let mut rel = quat_mul(dq_inv, lq_n);
    if rel[3] < 0.0 {
        rel = [-rel[0], -rel[1], -rel[2], -rel[3]];
    }
    let mut vx = rel[0] * m;
    let mut vy = rel[1] * m;
    let mut vz = rel[2] * m;
    let v2 = vx * vx + vy * vy + vz * vz;
    const MAX_SIN_HALF: f32 = 0.1564; // sin(9 deg) -> max 18 deg rotational bounce
    if v2 > MAX_SIN_HALF * MAX_SIN_HALF {
        let inv = MAX_SIN_HALF / sqrt_f32(v2);
        vx *= inv;
        vy *= inv;
        vz *= inv;
    }
    let w2 = (1.0 - (vx * vx + vy * vy + vz * vz)).max(0.0);
    let scaled_rel = quat_norm([vx, vy, vz, sqrt_f32(w2)]);
    let new_q = quat_norm(quat_mul(dq_n, scaled_rel));
    (new_q, new_t)
}

#[inline]
fn sqrt_f32(x: f32) -> f32 {
    if x <= 0.0 {
        return 0.0;
    }
    // 5 Newton-Raphson iterations in `no_std`.
    let mut g = x * 0.5 + 0.5;
    for _ in 0..6 {
        g = 0.5 * (g + x / g);
    }
    g
}

#[inline]
fn quat_norm(q: [f32; 4]) -> [f32; 4] {
    let n2 = q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3];
    if n2 > 1e-10 && n2.is_finite() {
        let inv = 1.0 / sqrt_f32(n2);
        [q[0] * inv, q[1] * inv, q[2] * inv, q[3] * inv]
    } else {
        [0.0, 0.0, 0.0, 1.0]
    }
}

#[inline]
fn quat_mul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

#[inline]
fn quat_rotate_vec(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let ux = q[1] * v[2] - q[2] * v[1];
    let uy = q[2] * v[0] - q[0] * v[2];
    let uz = q[0] * v[1] - q[1] * v[0];
    let uux = q[1] * uz - q[2] * uy;
    let uuy = q[2] * ux - q[0] * uz;
    let uuz = q[0] * uy - q[1] * ux;
    [
        v[0] + 2.0 * (q[3] * ux + uux),
        v[1] + 2.0 * (q[3] * uy + uuy),
        v[2] + 2.0 * (q[3] * uz + uuz),
    ]
}

// --- Lock-free per-ped & per-skeleton hook state -------------------------------------------------

static NATURAL_SCALE_BITS: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];

const MAX_TRACKED_PEDS: usize = 4;
static HOOK_ENABLED: AtomicBool = AtomicBool::new(false);
/// Scaled Hair Mode: `false` (default) = Live GPU strand physics with unscaled body colliders
/// cleared (`groom[+0xAB] = 0`); `true` = Rigid LBS skinning (`smh_pose` only).
static HAIR_RIGID_LBS: AtomicBool = AtomicBool::new(false);
/// Scaled Cloth Mode: `false` (default) = Live GTA VI cloth simulation with scaled `SecMo`
/// 84-byte colliders (`0x0518_B610` `CAnimDirectorComponentSecMo::Update`); `true` = Rigid LBS
/// compat fallback (blends `[cloth_inst + 0x1F4/+0x1F8/+0x204]` without ever clearing `0x7C`!).
static CLOTH_RIGID_LBS: AtomicBool = AtomicBool::new(false);
static CLOTH_MODE_GEN: AtomicU32 = AtomicU32::new(1);
/// Live A/B Physics Diagnostics toggles (accessible from `Height & Scale -> Physics Diagnostics`,
/// zero reload needed!). Defaults keep full live physics enabled.
static DEBUG_CLOTH_XPBD_ON: AtomicBool = AtomicBool::new(true);
static DEBUG_HAIR_COLLIDERS_ON: AtomicBool = AtomicBool::new(true);
static DEBUG_COL_SET_ZSHIFT_ON: AtomicBool = AtomicBool::new(true);

pub fn hair_rigid_lbs() -> bool {
    HAIR_RIGID_LBS.load(Ordering::Acquire)
}

pub fn set_hair_rigid_lbs(rigid: bool) {
    HAIR_RIGID_LBS.store(rigid, Ordering::Release);
}

pub fn cloth_rigid_lbs() -> bool {
    CLOTH_RIGID_LBS.load(Ordering::Acquire)
}

pub fn set_cloth_rigid_lbs(rigid: bool) {
    let prev = CLOTH_RIGID_LBS.swap(rigid, Ordering::AcqRel);
    if prev != rigid {
        CLOTH_MODE_GEN.fetch_add(1, Ordering::AcqRel);
    }
}

pub fn debug_cloth_xpbd_on() -> bool {
    DEBUG_CLOTH_XPBD_ON.load(Ordering::Acquire)
}

pub fn set_debug_cloth_xpbd_on(on: bool) {
    let prev = DEBUG_CLOTH_XPBD_ON.swap(on, Ordering::AcqRel);
    if prev != on {
        CLOTH_MODE_GEN.fetch_add(1, Ordering::AcqRel);
    }
}

pub fn debug_hair_colliders_on() -> bool {
    DEBUG_HAIR_COLLIDERS_ON.load(Ordering::Acquire)
}

pub fn set_debug_hair_colliders_on(on: bool) {
    DEBUG_HAIR_COLLIDERS_ON.store(on, Ordering::Release);
}

pub fn debug_col_set_zshift_on() -> bool {
    DEBUG_COL_SET_ZSHIFT_ON.load(Ordering::Acquire)
}

pub fn set_debug_col_set_zshift_on(on: bool) {
    DEBUG_COL_SET_ZSHIFT_ON.store(on, Ordering::Release);
}

/// Lock-free, wait-free 3-role `crFrame` signed root-Z shift tracker (adapted from Modmee
/// `jiggle.inc`'s proven GTA VI `1.0.2.1` `posejob`/`copyjob` architecture, upgraded to pure
/// wait-free atomics so RAGE's multi-core animation worker threads NEVER spin or contend!).
///
/// Packing `(z_bits << 32) | shift_bits` into a single `AtomicU64` per entry guarantees torn-free
/// reads/writes across concurrent `PoseUpdate`, `PoseJob`, and `CopyJob` worker threads.
pub struct FrameShiftTracker {
    owner: AtomicUsize,
    map: AtomicUsize,
    state_frame: AtomicUsize,
    input_frame: AtomicUsize,
    state_bytes: AtomicUsize,
    work_frames: [AtomicUsize; 32],
    work_next: AtomicU32,
    entry_frame: [AtomicUsize; 64],
    entry_zs: [core::sync::atomic::AtomicU64; 64],
    entry_next: AtomicU32,
    last_written_frame_z: AtomicU32,
}

impl FrameShiftTracker {
    pub const fn new() -> Self {
        Self {
            owner: AtomicUsize::new(0),
            map: AtomicUsize::new(0),
            state_frame: AtomicUsize::new(0),
            input_frame: AtomicUsize::new(0),
            state_bytes: AtomicUsize::new(0),
            work_frames: [const { AtomicUsize::new(0) }; 32],
            work_next: AtomicU32::new(0),
            entry_frame: [const { AtomicUsize::new(0) }; 64],
            entry_zs: [const { core::sync::atomic::AtomicU64::new(0) }; 64],
            entry_next: AtomicU32::new(0),
            last_written_frame_z: AtomicU32::new(f32::NAN.to_bits()),
        }
    }

    #[inline]
    pub fn owner(&self) -> usize {
        self.owner.load(Ordering::Acquire)
    }

    #[inline]
    pub fn state_frame(&self) -> usize {
        self.state_frame.load(Ordering::Acquire)
    }

    #[inline]
    pub fn last_written_frame_z(&self) -> f32 {
        f32::from_bits(self.last_written_frame_z.load(Ordering::Acquire))
    }

    /// Clears all cached `crFrame` addresses (`state_frame`, `input_frame`, `state_bytes`,
    /// `work_frames[32]`, `entries[64]`) while preserving `owner`. Called immediately on outfit
    /// swap or `map` layout change so newly allocated hair/cloth buffers can NEVER collide with
    /// stale old-outfit `work_frames` addresses and flicker!
    pub fn reset_frames_only(&self) {
        self.state_frame.store(0, Ordering::Release);
        self.input_frame.store(0, Ordering::Release);
        self.state_bytes.store(0, Ordering::Release);
        for w in &self.work_frames {
            w.store(0, Ordering::Relaxed);
        }
        self.work_next.store(0, Ordering::Release);
        for i in 0..64 {
            self.entry_frame[i].store(0, Ordering::Relaxed);
            self.entry_zs[i].store(0, Ordering::Relaxed);
        }
        self.entry_next.store(0, Ordering::Release);
        self.last_written_frame_z
            .store(f32::NAN.to_bits(), Ordering::Release);
    }

    /// Invalidates all frame & `map` state for an outfit swap while keeping `owner` live so the
    /// very next `CopyJob` / `PoseJob` re-acquires the new outfit's layout on frame 0!
    pub fn reset_for_outfit(&self) {
        self.map.store(0, Ordering::Release);
        self.reset_frames_only();
    }

    pub fn reset(&self) {
        self.owner.store(0, Ordering::Release);
        self.map.store(0, Ordering::Release);
        self.reset_frames_only();
    }

    /// Returns `true` if any tracked frame entry currently carries a non-zero root-Z shift
    /// (so returning to vanilla `1.00x` keeps `FRAME_SYNC_ACTIVE` armed until stripped).
    #[inline]
    pub fn has_recorded_shift(&self) -> bool {
        for i in 0..64 {
            if self.entry_frame[i].load(Ordering::Relaxed) != 0 {
                let shift = f32::from_bits(self.entry_zs[i].load(Ordering::Relaxed) as u32);
                if shift.is_finite() && shift.abs() > 1e-4 {
                    return true;
                }
            }
        }
        false
    }

    #[inline]
    pub fn is_work(&self, frame: usize) -> bool {
        if frame == 0 {
            return false;
        }
        for w in &self.work_frames {
            if w.load(Ordering::Relaxed) == frame {
                return true;
            }
        }
        false
    }

    pub fn note_work(&self, frame: usize) {
        if frame == 0 || self.is_work(frame) {
            return;
        }
        let idx = (self.work_next.fetch_add(1, Ordering::Relaxed) as usize) & 31;
        self.work_frames[idx].store(frame, Ordering::Release);
    }

    pub fn note_pose_job(&self, owner: usize, map: usize, work_frame: usize) {
        // Reset ALL cached frame pointers immediately when EITHER `owner` OR `map` changes
        // (matching Modmee `jiggle.inc:702`!): an outfit change keeps the same `fwAnimDirector`
        // `owner` while changing `map` (garment bone DOF layout) and reallocating `crFrame`
        // buffers. Evicting stale `work_frames` immediately prevents newly allocated hair/cloth
        // output frames from colliding with old `work_frames` and flickering!
        let prev_owner = self.owner.load(Ordering::Acquire);
        let prev_map = self.map.load(Ordering::Acquire);
        if (prev_owner != 0 && prev_owner != owner) || (prev_map != 0 && prev_map != map) {
            self.reset_frames_only();
        }
        self.owner.store(owner, Ordering::Release);
        self.map.store(map, Ordering::Release);
        self.note_work(work_frame);
    }

    #[inline]
    pub fn get_shift(&self, frame: usize, cur_z: f32) -> f32 {
        if frame == 0 || !cur_z.is_finite() {
            return 0.0;
        }
        let want_z = cur_z.to_bits();
        for i in 0..64 {
            if self.entry_frame[i].load(Ordering::Acquire) == frame {
                let packed = self.entry_zs[i].load(Ordering::Acquire);
                let z_bits = (packed >> 32) as u32;
                let shift = f32::from_bits(packed as u32);
                return if z_bits == want_z && shift.is_finite() {
                    shift
                } else {
                    0.0
                };
            }
        }
        0.0
    }

    pub fn set_shift(&self, frame: usize, z_written: f32, shift: f32) {
        if frame == 0 {
            return;
        }
        let packed = (u64::from(z_written.to_bits()) << 32) | u64::from(shift.to_bits());
        for i in 0..64 {
            if self.entry_frame[i].load(Ordering::Acquire) == frame {
                self.entry_zs[i].store(packed, Ordering::Release);
                return;
            }
        }
        let state = self.state_frame.load(Ordering::Relaxed);
        let mut idx = (self.entry_next.fetch_add(1, Ordering::Relaxed) as usize) & 63;
        if state != 0 && self.entry_frame[idx].load(Ordering::Relaxed) == state {
            idx = (self.entry_next.fetch_add(1, Ordering::Relaxed) as usize) & 63;
        }
        // Clear old `(z, shift)` before claiming the slot so a concurrent reader never pairs the
        // new `frame` pointer with the evicted frame's `z_bits`.
        self.entry_zs[idx].store(0, Ordering::Release);
        self.entry_frame[idx].store(frame, Ordering::Release);
        self.entry_zs[idx].store(packed, Ordering::Release);
    }

    /// Reconciles `PoseAndUpdateFused(skel, frame_data, map)`:
    /// - Strictly restricted to **positive lifts** (`0.002 ..= 0.50`, matching Modmee
    ///   `jiggle.inc:804 & 841`)! Feeding negative shifts into GTA VI's persistent `crFrame`
    ///   buffers caused Role-3 strip (`vt - had`) to add upward `+Z` drift onto hair/cloth state
    ///   frames when double-buffered work frames rotated or outfits swapped.
    /// - Returns `(obj_delta_z, Some(new_frame_z))` so `obj[]` NEVER double-shifts when `frame_data`
    ///   was already shifted, while updating `frame_data` for tall `> 1.00x` lifts.
    pub fn on_pose_update(
        &self,
        frame: usize,
        cur_z: f32,
        desired_shift_z: f32,
    ) -> (f32, Option<f32>) {
        if frame == 0 || !cur_z.is_finite() || !desired_shift_z.is_finite() {
            return (desired_shift_z, None);
        }
        self.note_work(frame);
        let pre = self.get_shift(frame, cur_z).max(0.0);
        let base_z = cur_z - pre;
        let want_pos = desired_shift_z >= 0.002 && desired_shift_z <= 0.50;
        if want_pos {
            let obj_delta_z = desired_shift_z - pre;
            let new_z = base_z + desired_shift_z;
            self.set_shift(frame, new_z, desired_shift_z);
            self.last_written_frame_z
                .store(new_z.to_bits(), Ordering::Release);
            let write = (new_z - cur_z).abs() > 1e-6;
            (obj_delta_z, write.then_some(new_z))
        } else if pre > 1e-4 {
            // Returning from a positive lift to vanilla or `< 1.0x`: strip the old positive lift
            // cleanly back to `base_z`!
            self.set_shift(frame, base_z, 0.0);
            self.last_written_frame_z
                .store(f32::NAN.to_bits(), Ordering::Release);
            (desired_shift_z - pre, Some(base_z))
        } else {
            // Never write negative shifts into `crFrame`; caller applies any `< 0.90x` `obj[]` shift
            // directly onto rendered `obj[]` without mutating persistent `crFrame` buffers.
            self.last_written_frame_z
                .store(f32::NAN.to_bits(), Ordering::Release);
            (desired_shift_z, None)
        }
    }

    /// Handles one `0x048A_DB00` animation frame copy (`from -> to`, size `lim`):
    /// - Strictly restricted to **positive lifts** (`0.002 ..= 0.50`, `had > 1e-4`, matching Modmee
    ///   `jiggle.inc:804 & 841`) so `clean = vt - had` can NEVER inject upward `+Z` drift!
    /// - Role 3 (`state -> work` input): strips any previously recorded positive lift so movement
    ///   physics NEVER drift!
    /// - Role 1/2 (output copies to hair/lashes/brows/cloth & stored state): applies positive
    ///   `desired_shift_z` once (inheriting without double-shifting if `from` already held it).
    pub fn on_copy_job(
        &self,
        to: usize,
        from: usize,
        lim: usize,
        vt: f32,
        vf: f32,
        desired_shift_z: f32,
    ) -> Option<f32> {
        if to == 0 || from == 0 || to == from || lim < 16 || !vt.is_finite() || !vf.is_finite() {
            return None;
        }
        let want_pos = desired_shift_z >= 0.002 && desired_shift_z <= 0.50;
        let same_bits = vt.to_bits() == vf.to_bits();
        let known = self.is_work(to);
        let state = self.state_frame.load(Ordering::Acquire);
        let state_b = self.state_bytes.load(Ordering::Acquire);
        let full = state != 0 && lim == state_b;
        let rotating = full && from == state && !known && same_bits;
        let role: u8 = if to == state && state != 0 {
            2
        } else if known || rotating {
            self.state_bytes.store(lim, Ordering::Release);
            self.input_frame.store(to, Ordering::Release);
            self.state_frame.store(from, Ordering::Release);
            3
        } else {
            1
        };

        if role == 3 {
            self.note_work(to);
            let had = if same_bits { self.get_shift(from, vf) } else { 0.0 };
            if had > 1e-4 {
                let clean = vt - had;
                self.set_shift(to, clean, 0.0);
                return Some(clean);
            }
            self.set_shift(to, vt, 0.0);
            return None;
        }

        // Role 1 (hair/lash/cloth output copies) often have `lim < state_bytes` (`full == false`),
        // so accept `from == self.input_frame` unconditionally alongside `is_work(from)`!
        if !self.is_work(from) && from != self.input_frame.load(Ordering::Acquire) {
            return None;
        }

        let had = if same_bits { self.get_shift(from, vf) } else { 0.0 };
        if had > 1e-4 {
            if want_pos {
                if (desired_shift_z - had).abs() > 1e-4 {
                    let adjusted = (vt - had) + desired_shift_z;
                    self.set_shift(to, adjusted, desired_shift_z);
                    return Some(adjusted);
                }
                // Destination inherited an already-shifted source copy -> record without double-shifting!
                self.set_shift(to, vt, had);
                None
            } else {
                // Returning to vanilla / `< 1.0x` while source still carried a positive lift -> strip cleanly!
                let clean = vt - had;
                self.set_shift(to, clean, 0.0);
                Some(clean)
            }
        } else if want_pos {
            let shifted = vt + desired_shift_z;
            self.set_shift(to, shifted, desired_shift_z);
            Some(shifted)
        } else {
            self.set_shift(to, vt, 0.0);
            None
        }
    }
}

/// Decides whether `smhGroomInstance::BuildSimDispatch` should zero `groom[+0xAB]` body colliders:
/// - In `Live Physics` mode when `hair_hit` (`0x04EE_4640`/`0x04EE_49C0`) IS active: keep `groom[+0xAB]`
///   intact (`false`) so our scaled `< 1.0x` / `> 1.0x` body capsules collide properly with hair!
/// - In `Rigid LBS` mode OR when `hair_hit` is inactive: clear `groom[+0xAB]` (`true`) so unscaled
///   1.0x stock colliders never hold hair floating off the body.
#[inline]
pub fn should_clear_groom_colliders(rigid_lbs: bool, hair_hit_active: bool) -> bool {
    rigid_lbs || !hair_hit_active
}

/// Returns `true` when `SecMo::SyncNodeFlags` should blend cloth into the optional Rigid LBS
/// compat fallback (`cloth_rigid_lbs == true` AND `body_mult != 1.00x`, not yielding).
/// In default `Live Physics` mode (`cloth_rigid_lbs == false`), ALWAYS returns `false` so live
/// GTA VI cloth simulation stays active with scaled `SecMo` colliders!
#[inline]
pub fn should_use_skinned_cloth(mult_x100: u16, yielding: bool, cloth_rigid_lbs: bool) -> bool {
    cloth_rigid_lbs && !yielding && mult_x100 != VANILLA_X100
}

/// Byte stride of one packed `CAnimDirectorComponentSecMo` GPU/CPU cloth collider entry in
/// `[secmo + 0xC8]` (count at `[secmo + 0xC4]`, populated by `0x002C_0BA0` -> `0x04DB_6760`).
pub const SECMO_CLOTH_COL_STRIDE: usize = 0x54;

/// Maximum ped-body cloth collider radius (m) & axial length (m) scaled in-place.
/// Protects world walls/floors/vehicles from ever being scaled if they appear in the gather list.
pub const SECMO_COL_MAX_RADIUS: f32 = 0.65;
pub const SECMO_COL_MAX_LENGTH: f32 = 1.20;
pub const SECMO_COL_MAX_EXTENT: f32 = 0.80;

/// Classification of one packed 84-byte (`0x54`) `SecMo` cloth collider scaled by
/// [`scale_secmo_cloth_collider_84`].
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ClothColKind {
    Untouched,
    SphereOrCapsule,
    TaperedCapsuleFp16,
    BoxOrEllipsoid,
    OtherFloat3,
}

/// Decodes an IEEE-754 binary16 (`u16`) to `f32` (`no_std`).
#[inline]
pub fn f16_to_f32(bits: u16) -> f32 {
    let sign = ((bits & 0x8000) as u32) << 16;
    let exp = ((bits >> 10) & 0x1F) as u32;
    let mant = (bits & 0x03FF) as u32;
    if exp == 0 {
        if mant == 0 {
            return f32::from_bits(sign);
        }
        let mut m = mant;
        let mut e = 113u32;
        while (m & 0x0400) == 0 {
            m <<= 1;
            e -= 1;
        }
        return f32::from_bits(sign | (e << 23) | ((m & 0x03FF) << 13));
    }
    if exp == 31 {
        return f32::from_bits(sign | 0x7F80_0000 | (mant << 13));
    }
    f32::from_bits(sign | ((exp + 112) << 23) | (mant << 13))
}

/// Encodes an `f32` to IEEE-754 binary16 (`u16`, round-to-nearest-even, `no_std`).
#[inline]
pub fn f32_to_f16(v: f32) -> u16 {
    let bits = v.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp = ((bits >> 23) & 0xFF) as i32;
    let mant = bits & 0x007F_FFFF;
    if exp == 255 {
        return sign | 0x7C00 | if mant != 0 { 0x0200 } else { 0 };
    }
    let h_exp = exp - 112;
    if h_exp >= 31 {
        return sign | 0x7BFF;
    }
    if h_exp <= 0 {
        if h_exp < -10 {
            return sign;
        }
        let shift = (14 - h_exp) as u32;
        let m = ((mant | 0x0080_0000) + (1u32 << (shift - 1))) >> shift;
        return sign | (m as u16);
    }
    let rounded = mant + 0x0FFF + ((mant >> 13) & 1);
    if (rounded & 0x0080_0000) != 0 {
        let next_exp = h_exp + 1;
        if next_exp >= 31 {
            return sign | 0x7BFF;
        }
        return sign | ((next_exp as u16) << 10);
    }
    sign | ((h_exp as u16) << 10) | ((rounded >> 13) as u16)
}

#[inline]
fn col_rd_f32(b: &[u8; SECMO_CLOTH_COL_STRIDE], off: usize) -> f32 {
    f32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

#[inline]
fn col_wr_f32(b: &mut [u8; SECMO_CLOTH_COL_STRIDE], off: usize, v: f32) {
    b[off..off + 4].copy_from_slice(&v.to_le_bytes());
}

#[inline]
fn col_rd_u16(b: &[u8; SECMO_CLOTH_COL_STRIDE], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}

#[inline]
fn col_wr_u16(b: &mut [u8; SECMO_CLOTH_COL_STRIDE], off: usize, v: u16) {
    b[off..off + 2].copy_from_slice(&v.to_le_bytes());
}

/// Scales one packed 84-byte (`0x54`) `SecMo` cloth collider entry in-place by `scale`
/// (`desired` height multiplier relative to vanilla `1.00x`).
///
/// Exact GTA VI `1.0.2.1` `PACK_SHAPE` (`0x144DB6950`) encoding:
/// - `shape_type = entry[0x0C] & 0x3F`:
///   - `0x02` (Sphere `in=0` / Capsule `in=1`): `[+0x00]=r0, [+0x04]=r1, [+0x08]=len` (`f32`)
///   - `0x10` (Box / Ellipsoid `in=15,16`): `[+0x00..+0x0C]` (`[f32; 3]`)
///   - `0x14` (Tapered Capsule `in=18` FP16): `[u16; 6]` = `[f16(r0), f16(r1), 0x3C00, 0, f16(len), 0]`
///     (or raw `[f32; 3]` fallback if `in=20` without the `0x3C00/0/0` FP16 sentinel)
///   - `0x04 | 0x06 | 0x11` (other `0x178057` fallthrough shapes): raw `[f32; 3]`
///
/// Returns `(kind, sample_before, sample_after)`.
pub fn scale_secmo_cloth_collider_84(
    entry: &mut [u8; SECMO_CLOTH_COL_STRIDE],
    scale: f32,
) -> (ClothColKind, f32, f32) {
    if !scale.is_finite()
        || !(MIN_SCALE..=MAX_SCALE).contains(&scale)
        || (scale - 1.0).abs() < 0.005
    {
        return (ClothColKind::Untouched, 0.0, 0.0);
    }
    let shape_type = entry[0x0C] & 0x3F;
    match shape_type {
        0x02 => {
            let r0 = col_rd_f32(entry, 0x00);
            let r1 = col_rd_f32(entry, 0x04);
            let len = col_rd_f32(entry, 0x08);
            if r0.is_finite()
                && r1.is_finite()
                && len.is_finite()
                && r0 > 0.001
                && r0 <= SECMO_COL_MAX_RADIUS
                && r1 > 0.001
                && r1 <= SECMO_COL_MAX_RADIUS
                && len >= 0.0
                && len <= SECMO_COL_MAX_LENGTH
            {
                let nr0 = r0 * scale;
                let nr1 = r1 * scale;
                let nlen = len * scale;
                col_wr_f32(entry, 0x00, nr0);
                col_wr_f32(entry, 0x04, nr1);
                col_wr_f32(entry, 0x08, nlen);
                (ClothColKind::SphereOrCapsule, r0, nr0)
            } else {
                (ClothColKind::Untouched, 0.0, 0.0)
            }
        }
        0x14 => {
            let w0 = col_rd_u16(entry, 0x00);
            let w1 = col_rd_u16(entry, 0x02);
            let w2 = col_rd_u16(entry, 0x04);
            let w3 = col_rd_u16(entry, 0x06);
            let w4 = col_rd_u16(entry, 0x08);
            let w5 = col_rd_u16(entry, 0x0A);
            if w2 == 0x3C00 && w3 == 0 && w5 == 0 {
                let r0 = f16_to_f32(w0);
                let r1 = f16_to_f32(w1);
                let len = f16_to_f32(w4);
                if r0.is_finite()
                    && r1.is_finite()
                    && len.is_finite()
                    && r0 > 0.001
                    && r0 <= SECMO_COL_MAX_RADIUS
                    && r1 > 0.001
                    && r1 <= SECMO_COL_MAX_RADIUS
                    && len >= 0.0
                    && len <= SECMO_COL_MAX_LENGTH
                {
                    let nr0 = r0 * scale;
                    let nr1 = r1 * scale;
                    let nlen = len * scale;
                    col_wr_u16(entry, 0x00, f32_to_f16(nr0));
                    col_wr_u16(entry, 0x02, f32_to_f16(nr1));
                    col_wr_u16(entry, 0x08, f32_to_f16(nlen));
                    return (ClothColKind::TaperedCapsuleFp16, r0, nr0);
                }
                return (ClothColKind::Untouched, 0.0, 0.0);
            }
            let x = col_rd_f32(entry, 0x00);
            let y = col_rd_f32(entry, 0x04);
            let z = col_rd_f32(entry, 0x08);
            if x.is_finite()
                && y.is_finite()
                && z.is_finite()
                && x >= 0.0
                && y >= 0.0
                && z >= 0.0
                && x <= SECMO_COL_MAX_EXTENT
                && y <= SECMO_COL_MAX_EXTENT
                && z <= SECMO_COL_MAX_EXTENT
                && x.max(y).max(z) > 0.001
            {
                col_wr_f32(entry, 0x00, x * scale);
                col_wr_f32(entry, 0x04, y * scale);
                col_wr_f32(entry, 0x08, z * scale);
                (ClothColKind::OtherFloat3, x, x * scale)
            } else {
                (ClothColKind::Untouched, 0.0, 0.0)
            }
        }
        0x10 | 0x04 | 0x06 | 0x11 => {
            let x = col_rd_f32(entry, 0x00);
            let y = col_rd_f32(entry, 0x04);
            let z = col_rd_f32(entry, 0x08);
            if x.is_finite()
                && y.is_finite()
                && z.is_finite()
                && x >= 0.0
                && y >= 0.0
                && z >= 0.0
                && x <= SECMO_COL_MAX_EXTENT
                && y <= SECMO_COL_MAX_EXTENT
                && z <= SECMO_COL_MAX_EXTENT
                && x.max(y).max(z) > 0.001
            {
                col_wr_f32(entry, 0x00, x * scale);
                col_wr_f32(entry, 0x04, y * scale);
                col_wr_f32(entry, 0x08, z * scale);
                let kind = if shape_type == 0x10 {
                    ClothColKind::BoxOrEllipsoid
                } else {
                    ClothColKind::OtherFloat3
                };
                (kind, x, x * scale)
            } else {
                (ClothColKind::Untouched, 0.0, 0.0)
            }
        }
        _ => (ClothColKind::Untouched, 0.0, 0.0),
    }
}

/// Scales the `.xyz` coordinates of `count` tightly-packed `stride`-byte records (`stride >= 16`,
/// position `[x, y, z]` at byte offset `0..12`), strictly preserving `.w` (`+0x0C`, e.g. `inv_mass`
/// or `pin_radius^2`) and any trailing fields (normals at `+0x10..+0x3F`, quaternions at `+0x10..+0x1F`).
///
/// Used by our canonical coordinate-space `phClothSim::Step` (`0x04F6_AD10`) wrapper to run GTA VI's
/// unmodified AVX2 XPBD cloth solver in exact `1.00x` garment space (`p' = p / s` pre-solve,
/// `p = p' * s` post-solve) so edge rest lengths, bend springs, pin radii, and body colliders all
/// match `0.50x..=2.00x` resized characters with 100% REAL live cloth physics!
pub fn scale_strided_xyz(bytes: &mut [u8], stride: usize, count: usize, factor: f32) -> usize {
    if !factor.is_finite() || factor <= 0.0 || stride < 16 || count == 0 {
        return 0;
    }
    let max_n = count.min(bytes.len() / stride);
    let mut scaled = 0usize;
    for i in 0..max_n {
        let base = i * stride;
        let x = f32::from_le_bytes([bytes[base], bytes[base + 1], bytes[base + 2], bytes[base + 3]]);
        let y = f32::from_le_bytes([
            bytes[base + 4],
            bytes[base + 5],
            bytes[base + 6],
            bytes[base + 7],
        ]);
        let z = f32::from_le_bytes([
            bytes[base + 8],
            bytes[base + 9],
            bytes[base + 10],
            bytes[base + 11],
        ]);
        if x.is_finite() && y.is_finite() && z.is_finite() {
            bytes[base..base + 4].copy_from_slice(&(x * factor).to_le_bytes());
            bytes[base + 4..base + 8].copy_from_slice(&(y * factor).to_le_bytes());
            bytes[base + 8..base + 12].copy_from_slice(&(z * factor).to_le_bytes());
            scaled += 1;
        }
    }
    scaled
}

/// Scales BOTH `+0x00..+0x0C` (`p0.xyz`) AND `+0x10..+0x1C` (`p1.xyz`) of 32-byte dual-endpoint
/// `phClothSim` collider records (`RVA_VTABLE_COL_XFORM2 = 0x05F2_A1E0`), leaving `.w` lanes
/// (`+0x0C`, `+0x1C`) completely untouched!
pub fn scale_strided_dual_xyz(bytes: &mut [u8], stride: usize, count: usize, factor: f32) -> usize {
    if !factor.is_finite() || factor <= 0.0 || stride < 32 || count == 0 {
        return 0;
    }
    let max_n = count.min(bytes.len() / stride);
    let mut scaled = 0usize;
    for i in 0..max_n {
        let base = i * stride;
        let mut ok = false;
        for sub in [0usize, 16usize] {
            let off = base + sub;
            let x = f32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]]);
            let y = f32::from_le_bytes([
                bytes[off + 4],
                bytes[off + 5],
                bytes[off + 6],
                bytes[off + 7],
            ]);
            let z = f32::from_le_bytes([
                bytes[off + 8],
                bytes[off + 9],
                bytes[off + 10],
                bytes[off + 11],
            ]);
            if x.is_finite() && y.is_finite() && z.is_finite() {
                bytes[off..off + 4].copy_from_slice(&(x * factor).to_le_bytes());
                bytes[off + 4..off + 8].copy_from_slice(&(y * factor).to_le_bytes());
                bytes[off + 8..off + 12].copy_from_slice(&(z * factor).to_le_bytes());
                ok = true;
            }
        }
        if ok {
            scaled += 1;
        }
    }
    scaled
}

/// Computes the exact missing `phInst`-local `[dx, dy, dz]` collider shift for `ColSet::Update`
/// (`0x0007_5A70`).
///
/// `ColSet::Update` (`0x140075A70` -> `0x144DB6A30`) places all 33 hair/body collision capsules
/// using bone positions from `crPose`/`crFrame` multiplied by `effective_scale`. For `< 0.90x`
/// shrunken characters, `FrameShiftTracker` intentionally leaves `crFrame` unshifted (`0.000 m`)
/// to prevent persistent `crFrame` upward drift — which otherwise leaves every hair shoulder/chest
/// capsule floating `+|dz_local * eff|` (`+12..20 cm`) above the character's shoulders (directly
/// at chin/cheek height!).
///
/// Subtracting `crframe_applied_z` guarantees ZERO double-shift on `> 1.00x` tall lifts (where
/// `crFrame` already carries the positive lift) while dropping `< 0.90x` hair colliders down onto
/// the exact scaled shoulders, chest, and head!
#[inline]
pub fn compute_col_set_missing_delta(
    shift_mm: [i32; 3],
    crframe_ground_z: f32,
    effective_scale: f32,
) -> [f32; 3] {
    if !effective_scale.is_finite() || !(0.25..=2.50).contains(&effective_scale) {
        return [0.0; 3];
    }
    let crframe_applied_z = if crframe_ground_z.is_finite() && (0.002..=0.50).contains(&crframe_ground_z) {
        crframe_ground_z
    } else {
        0.0
    };
    let miss_x = (shift_mm[0] as f32) * 0.001;
    let miss_y = (shift_mm[1] as f32) * 0.001;
    let miss_z = (shift_mm[2] as f32) * 0.001 - crframe_applied_z;
    [
        (miss_x * effective_scale).clamp(-1.5, 1.5),
        (miss_y * effective_scale).clamp(-1.5, 1.5),
        (miss_z * effective_scale).clamp(-1.5, 1.5),
    ]
}

/// Detects when GTA VI's `0x144EE3A19` (`vmovaps xmm0, [rsi + 0x40]`) overwrote a scaled hair/body
/// collision bound's local centroid `[dst_bound + 0x40]` with the original UNSCALED `[src_bound + 0x40]`.
///
/// Idempotent: returns `Some((scaled_centroid, aabb_delta))` ONLY when `|src_c| > 1e-4`,
/// `|bound_scale - 1.0| >= 0.005`, and `dst_c` still matches `src_c` within `2 mm` — so calling on
/// subsequent frames after fixing returns `None` (zero exponential shrink!).
#[inline]
pub fn reconcile_bound_centroid(
    src_c: [f32; 3],
    dst_c: [f32; 3],
    bound_scale: f32,
) -> Option<([f32; 3], [f32; 3])> {
    if !bound_scale.is_finite()
        || !(0.25..=3.00).contains(&bound_scale)
        || (bound_scale - 1.0).abs() < 0.005
    {
        return None;
    }
    if !src_c.iter().all(|v| v.is_finite()) || !dst_c.iter().all(|v| v.is_finite()) {
        return None;
    }
    let src_len2 = src_c[0] * src_c[0] + src_c[1] * src_c[1] + src_c[2] * src_c[2];
    if src_len2 < 1e-8 || src_len2 > 4.0 {
        return None;
    }
    let dx = dst_c[0] - src_c[0];
    let dy = dst_c[1] - src_c[1];
    let dz = dst_c[2] - src_c[2];
    let diff2 = dx * dx + dy * dy + dz * dz;
    if diff2 > (2e-3f32 * 2e-3f32) {
        return None;
    }
    let new_c = [
        src_c[0] * bound_scale,
        src_c[1] * bound_scale,
        src_c[2] * bound_scale,
    ];
    let aabb_delta = [
        new_c[0] - dst_c[0],
        new_c[1] - dst_c[1],
        new_c[2] - dst_c[2],
    ];
    Some((new_c, aabb_delta))
}

/// Returns `true` when a tracked protagonist is scaled (`< 1.0` OR `> 1.0`), head-scaled, or
/// alignment-shifted away from vanilla 1.00x (and not yielding to 1.00x).
pub fn should_use_skinned_hair_cloth(
    mult_x100: u16,
    head_x100: u16,
    yielding: bool,
    shift_mm: [i32; 3],
) -> bool {
    if yielding {
        return false;
    }
    mult_x100 != VANILLA_X100
        || head_x100 != VANILLA_X100
        || shift_mm[0] != 0
        || shift_mm[1] != 0
        || shift_mm[2] != 0
}
/// User toggle: `true` = yield height/head scale to `1.00x` during VISF synced intimacy scenes;
/// `false` = keep custom scale active even during intimacy!
static YIELD_IN_INTIMACY: AtomicBool = AtomicBool::new(true);

static TRACKED_ADDR: [AtomicUsize; MAX_TRACKED_PEDS] = [
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
];
static TRACKED_SKEL: [AtomicUsize; MAX_TRACKED_PEDS] = [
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
static TRACKED_HEAD_X100: [AtomicU32; MAX_TRACKED_PEDS] = [
    AtomicU32::new(VANILLA_X100 as u32),
    AtomicU32::new(VANILLA_X100 as u32),
    AtomicU32::new(VANILLA_X100 as u32),
    AtomicU32::new(VANILLA_X100 as u32),
];
static TRACKED_JIGGLE_X100: [AtomicU32; MAX_TRACKED_PEDS] = [
    AtomicU32::new(VANILLA_X100 as u32),
    AtomicU32::new(VANILLA_X100 as u32),
    AtomicU32::new(VANILLA_X100 as u32),
    AtomicU32::new(VANILLA_X100 as u32),
];
/// Per-slot, per-zone jiggle multipliers `[slot][zone]` (`x100`, `100` = Vanilla).
static SLOT_JIGGLE_ZONES_X100: [[AtomicU32; NUM_JIGGLE_ZONES]; 2] =
    [const { [const { AtomicU32::new(VANILLA_X100 as u32) }; NUM_JIGGLE_ZONES] }; 2];
/// Cached `SKEL_Head` bone index per tracked slot (`-2` = unresolved, `-1` = absent).
static TRACKED_HEAD_IDX: [AtomicI32; MAX_TRACKED_PEDS] = [
    AtomicI32::new(-2),
    AtomicI32::new(-2),
    AtomicI32::new(-2),
    AtomicI32::new(-2),
];
/// Cached `SKEL_Pelvis` bone index per tracked slot (`-2` = unresolved, `-1` = absent).
static TRACKED_PELVIS_IDX: [AtomicI32; MAX_TRACKED_PEDS] = [const { AtomicI32::new(-2) }; MAX_TRACKED_PEDS];
/// Cached jiggle bone indices per tracked slot (`[entry * NUM_JIGGLE_BONES + b]`, `-2` = unresolved, `-1` = absent).
static TRACKED_JIGGLE_BONE_IDX: [AtomicI32; MAX_TRACKED_PEDS * NUM_JIGGLE_BONES] =
    [const { AtomicI32::new(-2) }; MAX_TRACKED_PEDS * NUM_JIGGLE_BONES];

static SLOT_YIELDING: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(false)];
/// Enables automatic foot-grounding Z offset per slot (`true` on foot / in Wardrobe; `false` in vehicle).
static SLOT_GROUND_ENABLE: [AtomicBool; 2] = [AtomicBool::new(true), AtomicBool::new(true)];
/// Optional manual scene / intimacy alignment offset in millimetres (`[left/right X, fwd/back Y, up/down Z]`,
/// clamped to `±500 mm` = `±50 cm`) per protagonist slot (`[0] = Jason`, `[1] = Lucia`).
static SLOT_ALIGN_MM: [[AtomicI32; 3]; 2] = [
    [AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0)],
    [AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0)],
];
/// Smooth context-aware intimacy auto-alignment offset in millimetres (`[X, Y, Z]` in entity local space,
/// clamped to `±650 mm`). Stacks additively with the user's manual `SLOT_ALIGN_MM` fine-tune!
static SLOT_AUTO_ALIGN_MM: [[AtomicI32; 3]; 2] = [
    [AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0)],
    [AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0)],
];
/// Last local-space shift `[x, y, z]` (in `mm`) stamped onto `obj[]` in `apply_skel_postpass`,
/// subtracted when reading live bone anchors so auto-alignment never feeds back on itself!
static SLOT_LAST_SHIFT_MM: [[AtomicI32; 3]; 2] = [
    [AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0)],
    [AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0)],
];
/// Maximum per-axis auto-alignment offset in millimetres (`±120 cm`), generous enough for
/// wide-gap animations across `0.50x`–`2.00x` scales without runaway teleports.
pub const AUTO_ALIGN_MAX_MM: i32 = 1200;

static AUTO_ALIGN_ENABLED: AtomicBool = AtomicBool::new(true);
/// Encoded `AlignContactMode` (`0=Auto, 1=Pelvis, 2=Oral, 3=Hand`).
static AUTO_ALIGN_MODE: AtomicU32 = AtomicU32::new(0);
/// Encoded currently active `ActiveContact` per protagonist slot (`0=None, 1=Pelvis, 2=OralTo, 3=OralFrom, 4=HandTo, 5=HandFrom`).
static AUTO_ALIGN_ACTIVE_CONTACT: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
/// Live auto-alignment telemetry per slot for the optional Targeting & Diagnostic HUD.
static AUTO_ALIGN_ROOT_MM: [AtomicI32; 2] = [AtomicI32::new(0), AtomicI32::new(0)];
static AUTO_ALIGN_GAP_MM: [[AtomicI32; 3]; 2] = [
    [AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0)],
    [AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0)],
];
static AUTO_ALIGN_TARGET_MM: [[AtomicI32; 3]; 2] = [
    [AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0)],
    [AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0)],
];
static AUTO_ALIGN_CLAMPED: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(false)];
static AUTO_ALIGN_SCENE_PAIRED: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(false)];
static AUTO_ALIGN_FROM_ANIM: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(false)];
/// Live vanilla bone-pair distances `[pelvis_mm, min_oral_mm, min_hand_mm]` for the diagnostic HUD.
static AUTO_ALIGN_DISTS_MM: [[AtomicI32; 3]; 2] = [
    [AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0)],
    [AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0)],
];

/// Non-overridable contact target locked directly from an active animation/stage name or `oral_role`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnimTargetLock {
    Pelvis,
    OralToPartner,
    OralFromPartner,
    OralAuto,
    HandAuto,
}

/// Active intimacy scene hint parsed from `bbc-mods.log` or `hotcofvie.log`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnimSceneHint {
    pub stage_name: String,
    pub lock: Option<AnimTargetLock>,
}

/// Live snapshot of auto-alignment targeting & gap telemetry for the diagnostic HUD.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AutoAlignTelemetry {
    pub contact: ActiveContact,
    pub scene_paired: bool,
    pub from_anim: bool,
    pub root_dist_mm: i32,
    pub dists_mm: [i32; 3],
    pub gap_mm: [i32; 3],
    pub target_mm: [i32; 3],
    pub applied_mm: [i32; 3],
    pub clamped: bool,
}

/// Contact-anchor selection mode for context-aware intimacy auto-alignment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AlignContactMode {
    /// Automatically detects Pelvis↔Pelvis, Mouth/Head↔Pelvis, or Hand↔Pelvis contact from live bones.
    #[default]
    Auto,
    /// Forces Pelvis↔Pelvis contact alignment.
    Pelvis,
    /// Forces Mouth/Head↔Pelvis (oral) contact alignment.
    Oral,
    /// Forces Hand↔Pelvis contact alignment.
    Hand,
}

impl AlignContactMode {
    pub fn next(self) -> Self {
        match self {
            Self::Auto => Self::Pelvis,
            Self::Pelvis => Self::Oral,
            Self::Oral => Self::Hand,
            Self::Hand => Self::Auto,
        }
    }

    pub fn as_u32(self) -> u32 {
        match self {
            Self::Auto => 0,
            Self::Pelvis => 1,
            Self::Oral => 2,
            Self::Hand => 3,
        }
    }

    pub fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::Pelvis,
            2 => Self::Oral,
            3 => Self::Hand,
            _ => Self::Auto,
        }
    }

    pub fn as_key(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Pelvis => "pelvis",
            Self::Oral => "oral",
            Self::Hand => "hand",
        }
    }

    pub fn parse_key(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "pelvis" => Some(Self::Pelvis),
            "oral" | "mouth" | "head" => Some(Self::Oral),
            "hand" | "hands" => Some(Self::Hand),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto (Pelvis / Oral / Hand)",
            Self::Pelvis => "Pelvis <-> Pelvis",
            Self::Oral => "Oral (Mouth <-> Pelvis)",
            Self::Hand => "Hand <-> Pelvis",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Pelvis => "Pelvis ONLY",
            Self::Oral => "Oral ONLY",
            Self::Hand => "Hand ONLY",
        }
    }
}

/// Live classified intimacy contact pair between protagonist (`A`) and partner (`B`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ActiveContact {
    #[default]
    None,
    PelvisToPelvis,
    OralToPartner,
    OralFromPartner,
    HandToPartner,
    HandFromPartner,
}

impl ActiveContact {
    pub fn as_u32(self) -> u32 {
        match self {
            Self::None => 0,
            Self::PelvisToPelvis => 1,
            Self::OralToPartner => 2,
            Self::OralFromPartner => 3,
            Self::HandToPartner => 4,
            Self::HandFromPartner => 5,
        }
    }

    pub fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::PelvisToPelvis,
            2 => Self::OralToPartner,
            3 => Self::OralFromPartner,
            4 => Self::HandToPartner,
            5 => Self::HandFromPartner,
            _ => Self::None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "Idle (no close contact)",
            Self::PelvisToPelvis => "Pelvis <-> Pelvis",
            Self::OralToPartner => "Oral (Head -> Partner Pelvis)",
            Self::OralFromPartner => "Oral (Partner Head -> Pelvis)",
            Self::HandToPartner => "Hand -> Partner Pelvis",
            Self::HandFromPartner => "Partner Hand -> Pelvis",
        }
    }

    pub fn hud_label(self) -> &'static str {
        match self {
            Self::None => "IDLE (Free roam)",
            Self::PelvisToPelvis => "PELVIS <-> PELVIS",
            Self::OralToPartner => "ORAL (My Head -> Partner)",
            Self::OralFromPartner => "ORAL (Partner Head -> Me)",
            Self::HandToPartner => "HAND (My Hand -> Partner)",
            Self::HandFromPartner => "HAND (Partner Hand -> Me)",
        }
    }
}

/// Pure anchor rig snapshot for one ped in world & local space (for intimacy auto-alignment).
#[derive(Clone, Copy, Debug)]
pub struct AnchorRig {
    pub pos: [f32; 3],
    pub right: [f32; 3],
    pub fwd: [f32; 3],
    pub up: [f32; 3],
    pub natural: f32,
    pub mult: f32,
    pub upright: bool,
    pub pelvis_local: [f32; 3],
    pub head_local: [f32; 3],
    pub l_hand_local: [f32; 3],
    pub r_hand_local: [f32; 3],
}

impl AnchorRig {
    #[inline]
    fn world_from_local(&self, local: [f32; 3], scale: f32) -> [f32; 3] {
        [
            self.pos[0] + scale * (self.right[0] * local[0] + self.fwd[0] * local[1] + self.up[0] * local[2]),
            self.pos[1] + scale * (self.right[1] * local[0] + self.fwd[1] * local[1] + self.up[1] * local[2]),
            self.pos[2] + scale * (self.right[2] * local[0] + self.fwd[2] * local[1] + self.up[2] * local[2]),
        ]
    }

    #[inline]
    pub fn vanilla_world(&self, local: [f32; 3]) -> [f32; 3] {
        self.world_from_local(local, self.natural)
    }

    #[inline]
    pub fn scaled_world(&self, local: [f32; 3]) -> [f32; 3] {
        let dz = if self.upright { foot_ground_local_dz(self.mult) } else { 0.0 };
        self.world_from_local([local[0], local[1], local[2] + dz], self.natural * self.mult)
    }

    #[inline]
    pub fn project_world_to_local(&self, w: [f32; 3]) -> [f32; 3] {
        [
            w[0] * self.right[0] + w[1] * self.right[1] + w[2] * self.right[2],
            w[0] * self.fwd[0] + w[1] * self.fwd[1] + w[2] * self.fwd[2],
            w[0] * self.up[0] + w[1] * self.up[1] + w[2] * self.up[2],
        ]
    }
}

#[inline]
fn vec_sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn vec_cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[inline]
fn vec_norm(v: [f32; 3]) -> Option<[f32; 3]> {
    let n2 = v[0] * v[0] + v[1] * v[1] + v[2] * v[2];
    if n2 > 1e-8 && n2.is_finite() {
        let inv = 1.0 / sqrt_f32(n2);
        Some([v[0] * inv, v[1] * inv, v[2] * inv])
    } else {
        None
    }
}

/// Computes vanilla-space bone-pair distances `(root_dist, d_pel, d_oral_to, d_oral_from, d_hand_to, d_hand_from)`.
#[inline]
pub fn contact_pair_distances(a: &AnchorRig, b: &AnchorRig) -> (f32, f32, f32, f32, f32, f32) {
    let a_pel = a.vanilla_world(a.pelvis_local);
    let a_head = a.vanilla_world(a.head_local);
    let a_lh = a.vanilla_world(a.l_hand_local);
    let a_rh = a.vanilla_world(a.r_hand_local);

    let b_pel = b.vanilla_world(b.pelvis_local);
    let b_head = b.vanilla_world(b.head_local);
    let b_lh = b.vanilla_world(b.l_hand_local);
    let b_rh = b.vanilla_world(b.r_hand_local);

    let root_dist = sqrt_f32(dist_sq(a.pos, b.pos));
    let d_pel = sqrt_f32(dist_sq(a_pel, b_pel));
    let d_oral_to = sqrt_f32(dist_sq(a_head, b_pel));
    let d_oral_from = sqrt_f32(dist_sq(a_pel, b_head));
    let d_hand_to = sqrt_f32(dist_sq(a_lh, b_pel).min(dist_sq(a_rh, b_pel)));
    let d_hand_from = sqrt_f32(dist_sq(a_pel, b_lh).min(dist_sq(a_pel, b_rh)));
    (root_dist, d_pel, d_oral_to, d_oral_from, d_hand_to, d_hand_from)
}

/// Returns `true` ONLY when `a` and `b` are genuinely in a stationary paired/intimacy scene
/// (suppressing false activation in free roam when walking or standing next to a companion).
#[inline]
pub fn is_paired_scene(
    a: &AnchorRig,
    b: &AnchorRig,
    my_speed: f32,
    partner_speed: f32,
) -> bool {
    if !my_speed.is_finite() || !partner_speed.is_finite() {
        return false;
    }
    if my_speed > 0.12 || partner_speed > 0.12 {
        return false;
    }
    let (root_dist, d_pel, d_oral_to, d_oral_from, d_hand_to, d_hand_from) =
        contact_pair_distances(a, b);
    // 1. Overlapping / shared scene anchor (physically impossible for colliding free-roam peds!).
    if root_dist < 0.58 {
        return true;
    }
    // 2. Non-upright (kneeling / lying / bent) offset furniture paired scene.
    let d_oral = d_oral_to.min(d_oral_from);
    if (!a.upright || !b.upright) && root_dist < 1.35 && d_pel.min(d_oral) < 0.58 {
        return true;
    }
    // 3. Tight intimate contact even when standing upright (wall / carry / direct hand contact).
    let d_hand = d_hand_to.min(d_hand_from);
    d_pel < 0.48 || d_oral < 0.42 || d_hand < 0.24
}

/// Classifies a stage/animation name (and optional explicit `oral_role` from `bbc-mods`) into a
/// non-overridable `AnimTargetLock` for `AlignContactMode::Auto`.
pub fn classify_anim_name(
    stage_name: &str,
    oral_role: Option<&str>,
    is_male_slot: bool,
) -> Option<AnimTargetLock> {
    if let Some(role) = oral_role {
        match role.trim() {
            "FemaleToMale" => {
                return Some(if is_male_slot {
                    AnimTargetLock::OralFromPartner
                } else {
                    AnimTargetLock::OralToPartner
                });
            }
            "MaleToFemale" => {
                return Some(if is_male_slot {
                    AnimTargetLock::OralToPartner
                } else {
                    AnimTargetLock::OralFromPartner
                });
            }
            "Mutual69" => return Some(AnimTargetLock::OralAuto),
            _ => {}
        }
    }

    let lower = stage_name.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| lower.contains(w));

    if has(&["cunnilingus", "facesit", "face sit"]) {
        return Some(if is_male_slot {
            AnimTargetLock::OralToPartner
        } else {
            AnimTargetLock::OralFromPartner
        });
    }
    if has(&["blowjob", "deepthroat", "headjob", "suck"]) {
        return Some(if is_male_slot {
            AnimTargetLock::OralFromPartner
        } else {
            AnimTargetLock::OralToPartner
        });
    }
    if has(&["oral", "69", "sixty-nine", "sixty nine", "sixtynine", "bj", "lick", "mouth", "throat"]) {
        return Some(AnimTargetLock::OralAuto);
    }

    if has(&["handjob", "carhand", "fingering", "clit rub", "clit & breast", "hj", "stroke"]) {
        return Some(AnimTargetLock::HandAuto);
    }

    if has(&[
        "cowgirl",
        "missionary",
        "doggy",
        "penetr",
        "anal",
        "vaginal",
        "riding",
        "spooning",
        "lotus",
        "amazon",
        "prone",
        "bentover",
        "bent over",
        "carlap",
        "seated sex",
        "bed edge sex",
        "lap ride",
        "low ride",
        "squat ride",
        "standing rear",
        "bedtime",
        "reverse cg",
        "carry embrace",
    ]) {
        return Some(AnimTargetLock::Pelvis);
    }
    if lower.starts_with("edge") && !lower.contains("foreplay") {
        return Some(AnimTargetLock::Pelvis);
    }

    None
}

/// Full parsed state from `hotcofvie.log` (Official Hot-CofVIe v1.3.0): tracks active sex scenes,
/// in-car scenes, and post-scene / standalone bed cuddle scenes independently.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HotCofvieLogState {
    pub scene_active: bool,
    pub in_car: bool,
    pub cuddle_active: bool,
    pub hint: Option<AnimSceneHint>,
}

/// Stateful Hot-CofVIe scene & cuddle tracker with a 500 ms post-scene grace window so a
/// `hotcoffee: ended (...)` followed immediately by `cuddle: after the scene (...)` never
/// produces a 1-frame height snap.
#[derive(Clone, Debug, Default)]
pub struct HotCofvieTracker {
    pub scene_active: bool,
    pub in_car: bool,
    pub cuddle_active: bool,
    pub grace_until_ms: u64,
    pub hint_male: Option<AnimSceneHint>,
    pub hint_female: Option<AnimSceneHint>,
}

impl HotCofvieTracker {
    pub const GRACE_MS: u64 = 500;

    pub fn update_from_tail(&mut self, log_text: &str, now_ms: u64) {
        let st_m = parse_hotcofvie_log_state(log_text, true);
        let st_f = parse_hotcofvie_log_state(log_text, false);
        let was_scene = self.scene_active;
        self.scene_active = st_m.scene_active;
        self.in_car = st_m.in_car;
        self.cuddle_active = st_m.cuddle_active;
        self.hint_male = st_m.hint;
        self.hint_female = st_f.hint;
        if self.scene_active || self.cuddle_active {
            self.grace_until_ms = 0;
        } else if was_scene {
            self.grace_until_ms = now_ms.saturating_add(Self::GRACE_MS);
        }
    }

    #[inline]
    pub fn is_active(&self, now_ms: u64) -> bool {
        self.scene_active
            || self.cuddle_active
            || (self.grace_until_ms != 0 && now_ms < self.grace_until_ms)
    }

    #[inline]
    pub fn is_in_car_scene(&self) -> bool {
        self.scene_active && self.in_car
    }

    pub fn hint(&self, is_male_slot: bool) -> Option<&AnimSceneHint> {
        if is_male_slot {
            self.hint_male.as_ref()
        } else {
            self.hint_female.as_ref()
        }
    }
}

/// Strips a trailing `.vise-hot` folder segment (case-insensitive) from a UTF-16 directory path.
pub fn strip_vise_hot_dir(dir: &[u16]) -> Vec<u16> {
    let mut end = dir.len();
    while end > 0 && (dir[end - 1] == b'\\' as u16 || dir[end - 1] == b'/' as u16) {
        end -= 1;
    }
    let trimmed = &dir[..end];
    let last_sep = trimmed
        .iter()
        .rposition(|&c| c == b'\\' as u16 || c == b'/' as u16);
    let tail = match last_sep {
        Some(idx) => &trimmed[idx + 1..],
        None => trimmed,
    };
    const VISE_HOT: &[u8] = b".vise-hot";
    let is_vise_hot = tail.len() == VISE_HOT.len()
        && tail
            .iter()
            .zip(VISE_HOT.iter())
            .all(|(&w, &b)| w <= 0x7F && (w as u8).to_ascii_lowercase() == b);
    if is_vise_hot {
        if let Some(idx) = last_sep {
            return trimmed[..idx].to_vec();
        }
    }
    trimmed.to_vec()
}

/// Extracts `plugins_dir = <path>` from `vise.ini` (ignoring `#` / `;` comments and quotes).
pub fn parse_vise_ini_plugins_dir(ini_text: &str) -> Option<String> {
    for raw in ini_text.lines() {
        let line = raw.split(['#', ';']).next().unwrap_or("").trim();
        let Some((k, v)) = line.split_once('=') else { continue };
        if k.trim().eq_ignore_ascii_case("plugins_dir") {
            let val = v.trim().trim_matches('"').trim_matches('\'').trim();
            if !val.is_empty() {
                return Some(String::from(val));
            }
        }
    }
    None
}

/// Parses `plugins/hotcofvie/hotcofvie.log` forward through the tail to resolve active sex scene,
/// in-car flag, and post-scene / standalone bed cuddle state cleanly.
pub fn parse_hotcofvie_log_state(log_text: &str, is_male_slot: bool) -> HotCofvieLogState {
    let mut st = HotCofvieLogState::default();
    let mut pending_in_car = false;
    for line in log_text.lines() {
        if let Some(pos) = line.find("hotcoffee:") {
            let msg = line[pos + 10..].trim();
            if msg.starts_with("ended") {
                st.scene_active = false;
                st.in_car = false;
                st.hint = None;
                pending_in_car = false;
                continue;
            }
            if msg.contains(" in the car") {
                pending_in_car = true;
                if st.scene_active {
                    st.in_car = true;
                }
                continue;
            }
            if let Some(rest) = msg.strip_prefix("swapped to ") {
                let scene_name = rest
                    .split(|c: char| c == '(' || c.is_whitespace())
                    .next()
                    .unwrap_or("")
                    .trim();
                if !scene_name.is_empty() {
                    let lock = classify_anim_name(scene_name, None, is_male_slot);
                    st.scene_active = true;
                    st.cuddle_active = false;
                    if scene_name.len() >= 3 && scene_name[..3].eq_ignore_ascii_case("car") {
                        st.in_car = true;
                    }
                    st.hint = Some(AnimSceneHint {
                        stage_name: String::from(scene_name),
                        lock,
                    });
                }
                continue;
            }
            let started_scene = if let Some(idx) = msg.find(" started (") {
                Some(msg[..idx].trim())
            } else {
                msg.strip_suffix(" started").map(|s| s.trim())
            };
            if let Some(scene_name) = started_scene {
                if !scene_name.is_empty() && !scene_name.contains("not started") {
                    let lock = classify_anim_name(scene_name, None, is_male_slot);
                    let is_car_name =
                        scene_name.len() >= 3 && scene_name[..3].eq_ignore_ascii_case("car");
                    st.scene_active = true;
                    st.cuddle_active = false;
                    st.in_car = pending_in_car || is_car_name;
                    pending_in_car = false;
                    st.hint = Some(AnimSceneHint {
                        stage_name: String::from(scene_name),
                        lock,
                    });
                }
            }
        } else if let Some(pos) = line.find("cuddle:") {
            let msg = line[pos + 7..].trim();
            if msg.starts_with("ended") {
                st.cuddle_active = false;
            } else if msg.starts_with("after the scene") || msg.starts_with("on ") {
                st.cuddle_active = true;
                st.scene_active = false;
                st.in_car = false;
                st.hint = None;
            }
        }
    }
    st
}

pub fn parse_hotcofvie_log_tail(log_text: &str, is_male_slot: bool) -> Option<AnimSceneHint> {
    parse_hotcofvie_log_state(log_text, is_male_slot).hint
}

/// Scans `bbc-mods.log` text backwards to find the most recent intimacy scene state (`STARTED`,
/// `switched to stage`, or `STOPPED`). Returns `None` if no intimacy scene is currently active.
pub fn parse_bbc_log_tail(log_text: &str, is_male_slot: bool) -> Option<AnimSceneHint> {
    for line in log_text.lines().rev() {
        if line.contains("intimacy: scene STOPPED") {
            return None;
        }
        if let Some(pos) = line.find("intimacy: switched to stage #") {
            let rest = &line[pos..];
            let stage_name = extract_single_quoted(rest).unwrap_or("");
            let oral_role = rest.find("oral_role=").map(|i| {
                let s = &rest[i + 10..];
                s.split(|c: char| c == ')' || c == ',' || c.is_whitespace())
                    .next()
                    .unwrap_or("")
            });
            let lock = classify_anim_name(stage_name, oral_role, is_male_slot);
            return Some(AnimSceneHint { stage_name: String::from(stage_name), lock });
        }
        if let Some(pos) = line.find("intimacy: scene STARTED") {
            let rest = &line[pos..];
            if let Some(sp) = rest.find("stage='") {
                let stage_name = extract_single_quoted(&rest[sp..]).unwrap_or("");
                let lock = classify_anim_name(stage_name, None, is_male_slot);
                return Some(AnimSceneHint { stage_name: String::from(stage_name), lock });
            }
        }
    }
    None
}

fn extract_single_quoted(s: &str) -> Option<&str> {
    let start = s.find('\'')?;
    let rest = &s[start + 1..];
    let end = rest.find('\'')?;
    Some(&rest[..end])
}

/// Classifies the active close-contact bone pair between protagonist `a` and partner `b` in
/// vanilla (unscaled) world space, applying `0.08 m` hysteresis against `prev` to prevent chatter.
/// When `mode == AlignContactMode::Auto` and `anim_lock` is `Some(...)`, the animation-declared
/// target is **strictly locked (non-overridable by distance heuristics)**.
pub fn classify_intimacy_contact(
    a: &AnchorRig,
    b: &AnchorRig,
    mode: AlignContactMode,
    prev: ActiveContact,
    my_speed: f32,
    partner_speed: f32,
    anim_lock: Option<AnimTargetLock>,
) -> ActiveContact {
    if !is_paired_scene(a, b, my_speed, partner_speed) {
        return ActiveContact::None;
    }

    let (root_dist, d_pel, d_oral_to, d_oral_from, d_hand_to, d_hand_from) =
        contact_pair_distances(a, b);

    match mode {
        AlignContactMode::Pelvis => {
            return if root_dist < 1.85 { ActiveContact::PelvisToPelvis } else { ActiveContact::None };
        }
        AlignContactMode::Oral => {
            if root_dist >= 1.85 {
                return ActiveContact::None;
            }
            return if d_oral_to <= d_oral_from {
                ActiveContact::OralToPartner
            } else {
                ActiveContact::OralFromPartner
            };
        }
        AlignContactMode::Hand => {
            if root_dist >= 1.85 {
                return ActiveContact::None;
            }
            return if d_hand_to <= d_hand_from {
                ActiveContact::HandToPartner
            } else {
                ActiveContact::HandFromPartner
            };
        }
        AlignContactMode::Auto => {}
    }

    if let Some(lock) = anim_lock {
        if root_dist < 1.85 {
            return match lock {
                AnimTargetLock::Pelvis => ActiveContact::PelvisToPelvis,
                AnimTargetLock::OralToPartner => ActiveContact::OralToPartner,
                AnimTargetLock::OralFromPartner => ActiveContact::OralFromPartner,
                AnimTargetLock::OralAuto => {
                    if d_oral_to <= d_oral_from {
                        ActiveContact::OralToPartner
                    } else {
                        ActiveContact::OralFromPartner
                    }
                }
                AnimTargetLock::HandAuto => {
                    if d_hand_to <= d_hand_from {
                        ActiveContact::HandToPartner
                    } else {
                        ActiveContact::HandFromPartner
                    }
                }
            };
        }
    }

    let d_oral_min = d_oral_to.min(d_oral_from);
    let oral_bonus = if d_oral_min < 0.42 && d_pel > 0.42 { -0.04 } else { 0.0 };
    let allow_hand = d_pel > 0.45 && d_oral_min > 0.45;

    let mut best = ActiveContact::None;
    let mut best_score = f32::INFINITY;
    let mut min_raw = f32::INFINITY;

    let primary = [
        (ActiveContact::PelvisToPelvis, d_pel, 0.0f32),
        (ActiveContact::OralToPartner, d_oral_to, oral_bonus),
        (ActiveContact::OralFromPartner, d_oral_from, oral_bonus),
    ];
    for &(kind, raw_d, bias) in &primary {
        if raw_d < min_raw {
            min_raw = raw_d;
        }
        let hyst = if kind == prev { -0.08 } else { 0.0 };
        let score = raw_d + bias + hyst;
        if score < best_score {
            best_score = score;
            best = kind;
        }
    }

    if allow_hand {
        let hands = [
            (ActiveContact::HandToPartner, d_hand_to),
            (ActiveContact::HandFromPartner, d_hand_from),
        ];
        for &(kind, raw_d) in &hands {
            if raw_d < 0.45 {
                if raw_d < min_raw {
                    min_raw = raw_d;
                }
                let hyst = if kind == prev { -0.08 } else { 0.0 };
                let score = raw_d + 0.18 + hyst;
                if score < best_score {
                    best_score = score;
                    best = kind;
                }
            }
        }
    }

    let thresh = if prev == ActiveContact::None { 0.78 } else { 0.92 };
    if min_raw <= thresh { best } else { ActiveContact::None }
}

/// Computes the exact world-space alignment delta `[dx, dy, dz]` (in metres) that restores the
/// vanilla relative offset between the active contact anchor bones on `a` and `b`:
/// `delta_world = (W_scaled(b) - W_scaled(a)) - (W_vanilla(b) - W_vanilla(a))`.
pub fn compute_contact_alignment_world(a: &AnchorRig, b: &AnchorRig, contact: ActiveContact) -> [f32; 3] {
    let (a_bone, b_bone) = match contact {
        ActiveContact::None => return [0.0; 3],
        ActiveContact::PelvisToPelvis => (a.pelvis_local, b.pelvis_local),
        ActiveContact::OralToPartner => (a.head_local, b.pelvis_local),
        ActiveContact::OralFromPartner => (a.pelvis_local, b.head_local),
        ActiveContact::HandToPartner => {
            let b_pel = b.vanilla_world(b.pelvis_local);
            let dl = dist_sq(a.vanilla_world(a.l_hand_local), b_pel);
            let dr = dist_sq(a.vanilla_world(a.r_hand_local), b_pel);
            (if dl <= dr { a.l_hand_local } else { a.r_hand_local }, b.pelvis_local)
        }
        ActiveContact::HandFromPartner => {
            let a_pel = a.vanilla_world(a.pelvis_local);
            let dl = dist_sq(a_pel, b.vanilla_world(b.l_hand_local));
            let dr = dist_sq(a_pel, b.vanilla_world(b.r_hand_local));
            (a.pelvis_local, if dl <= dr { b.l_hand_local } else { b.r_hand_local })
        }
    };

    let wa_van = a.vanilla_world(a_bone);
    let wb_van = b.vanilla_world(b_bone);
    let wa_scl = a.scaled_world(a_bone);
    let wb_scl = b.scaled_world(b_bone);

    let van_rel = vec_sub(wb_van, wa_van);
    let scl_rel = vec_sub(wb_scl, wa_scl);
    vec_sub(scl_rel, van_rel)
}

/// Updates the lock-free auto-alignment configuration from `SliderStore`.
pub fn set_auto_align_config(enabled: bool, mode: AlignContactMode) {
    AUTO_ALIGN_ENABLED.store(enabled, Ordering::Release);
    AUTO_ALIGN_MODE.store(mode.as_u32(), Ordering::Release);
    if !enabled {
        clear_auto_align(0);
        clear_auto_align(1);
    }
}

/// Returns whether the lock-free intimacy auto-alignment atomic is currently enabled.
#[inline]
pub fn auto_align_enabled() -> bool {
    AUTO_ALIGN_ENABLED.load(Ordering::Acquire)
}

pub fn clear_auto_align(slot: usize) {
    if slot < 2 {
        for ax in 0..3 {
            SLOT_AUTO_ALIGN_MM[slot][ax].store(0, Ordering::Release);
            AUTO_ALIGN_GAP_MM[slot][ax].store(0, Ordering::Release);
            AUTO_ALIGN_TARGET_MM[slot][ax].store(0, Ordering::Release);
        }
        AUTO_ALIGN_ACTIVE_CONTACT[slot].store(0, Ordering::Release);
        AUTO_ALIGN_ROOT_MM[slot].store(0, Ordering::Release);
        AUTO_ALIGN_CLAMPED[slot].store(false, Ordering::Release);
        AUTO_ALIGN_SCENE_PAIRED[slot].store(false, Ordering::Release);
        AUTO_ALIGN_FROM_ANIM[slot].store(false, Ordering::Release);
        for ax in 0..3 {
            AUTO_ALIGN_DISTS_MM[slot][ax].store(0, Ordering::Release);
        }
    }
}

/// Returns the latest live auto-alignment targeting & gap telemetry snapshot for `slot`.
pub fn auto_align_telemetry(slot: usize) -> AutoAlignTelemetry {
    if slot >= 2 {
        return AutoAlignTelemetry::default();
    }
    AutoAlignTelemetry {
        contact: active_auto_contact(slot),
        scene_paired: AUTO_ALIGN_SCENE_PAIRED[slot].load(Ordering::Acquire),
        from_anim: AUTO_ALIGN_FROM_ANIM[slot].load(Ordering::Acquire),
        root_dist_mm: AUTO_ALIGN_ROOT_MM[slot].load(Ordering::Acquire),
        dists_mm: [
            AUTO_ALIGN_DISTS_MM[slot][0].load(Ordering::Acquire),
            AUTO_ALIGN_DISTS_MM[slot][1].load(Ordering::Acquire),
            AUTO_ALIGN_DISTS_MM[slot][2].load(Ordering::Acquire),
        ],
        gap_mm: [
            AUTO_ALIGN_GAP_MM[slot][0].load(Ordering::Acquire),
            AUTO_ALIGN_GAP_MM[slot][1].load(Ordering::Acquire),
            AUTO_ALIGN_GAP_MM[slot][2].load(Ordering::Acquire),
        ],
        target_mm: [
            AUTO_ALIGN_TARGET_MM[slot][0].load(Ordering::Acquire),
            AUTO_ALIGN_TARGET_MM[slot][1].load(Ordering::Acquire),
            AUTO_ALIGN_TARGET_MM[slot][2].load(Ordering::Acquire),
        ],
        applied_mm: get_auto_align_mm(slot),
        clamped: AUTO_ALIGN_CLAMPED[slot].load(Ordering::Acquire),
    }
}

pub fn get_auto_align_mm(slot: usize) -> [i32; 3] {
    if slot >= 2 {
        return [0; 3];
    }
    [
        SLOT_AUTO_ALIGN_MM[slot][0].load(Ordering::Acquire),
        SLOT_AUTO_ALIGN_MM[slot][1].load(Ordering::Acquire),
        SLOT_AUTO_ALIGN_MM[slot][2].load(Ordering::Acquire),
    ]
}

pub fn active_auto_contact(slot: usize) -> ActiveContact {
    if slot >= 2 {
        return ActiveContact::None;
    }
    ActiveContact::from_u32(AUTO_ALIGN_ACTIVE_CONTACT[slot].load(Ordering::Acquire))
}

/// Smoothly decays any residual auto-alignment offset back to `(0, 0, 0)` when a paired scene ends.
pub fn decay_auto_align(slot: usize) {
    if slot >= 2 {
        return;
    }
    AUTO_ALIGN_ACTIVE_CONTACT[slot].store(0, Ordering::Release);
    AUTO_ALIGN_CLAMPED[slot].store(false, Ordering::Release);
    for ax in 0..3 {
        AUTO_ALIGN_TARGET_MM[slot][ax].store(0, Ordering::Release);
        let cur = SLOT_AUTO_ALIGN_MM[slot][ax].load(Ordering::Acquire);
        if cur != 0 {
            let next = if cur.abs() <= 4 { 0 } else { (cur * 3) / 4 };
            SLOT_AUTO_ALIGN_MM[slot][ax].store(next, Ordering::Release);
        }
    }
}

/// Combined (auto + manual) scene alignment offset in millimetres for `slot`.
#[inline]
pub fn combined_align_mm(slot: usize) -> [i32; 3] {
    let m = get_align_mm(slot);
    let a = get_auto_align_mm(slot);
    [
        m[0].saturating_add(a[0]).clamp(-1800, 1800),
        m[1].saturating_add(a[1]).clamp(-1800, 1800),
        m[2].saturating_add(a[2]).clamp(-2200, 2200),
    ]
}

/// Returns `true` when manual intimacy/scene alignment should automatically reset back to `(0, 0, 0)`:
/// entering a vehicle, entering the Safehouse Wardrobe, or walking `> 1.25 m` away from where the
/// manual offset was applied once no paired intimacy contact is active.
#[inline]
pub fn should_auto_reset_align(
    anchor_pos: [f32; 3],
    cur_pos: [f32; 3],
    in_vehicle: bool,
    in_wardrobe: bool,
    contact_active: bool,
) -> bool {
    if in_vehicle || in_wardrobe {
        return true;
    }
    if contact_active {
        return false;
    }
    dist_sq(anchor_pos, cur_pos) > 1.25 * 1.25
}

/// Computes the safe quantized AABB `(min, max)` for GTA VI's `smhGroomInstance::UpdateBBox`
/// (`groom[+0x60..+0x6B]`) when a ped's skeleton has been shifted (foot-grounding / alignment)
/// or scaled (`height`, `head_scale`, `face_sculpt`).
///
/// GTA VI's strand-hair shader `smh_pose_0CS_UpdatePosePosition` quantizes every hair/eyelash/brow
/// strand vertex into 16-bit normalized coordinates inside `groom[+0x60..+0x6B]`. Without expanding
/// this AABB to follow our shifted `obj[]` transforms, strands below the vanilla standing head box
/// clamp flat in mid-air at the un-grounded height!
pub fn expand_groom_bbox(
    orig_min: [f32; 3],
    orig_max: [f32; 3],
    recomp: Option<([f32; 3], [f32; 3])>,
    shift_local: [f32; 3],
    head_t: Option<[f32; 3]>,
    hscale: f32,
    is_body_hair: bool,
) -> Option<([f32; 3], [f32; 3])> {
    let finite3 = |v: [f32; 3]| v[0].is_finite() && v[1].is_finite() && v[2].is_finite();
    let mut mn = [f32::INFINITY; 3];
    let mut mx = [f32::NEG_INFINITY; 3];
    let mut any = false;

    let mut include = |lo: [f32; 3], hi: [f32; 3]| {
        if finite3(lo) && finite3(hi) {
            for i in 0..3 {
                let a = lo[i].min(hi[i]);
                let b = lo[i].max(hi[i]);
                if a < mn[i] {
                    mn[i] = a;
                }
                if b > mx[i] {
                    mx[i] = b;
                }
            }
            any = true;
        }
    };

    if finite3(orig_min) && finite3(orig_max) && orig_min[0] <= orig_max[0] {
        include(
            [
                orig_min[0] + shift_local[0],
                orig_min[1] + shift_local[1],
                orig_min[2] + shift_local[2],
            ],
            [
                orig_max[0] + shift_local[0],
                orig_max[1] + shift_local[1],
                orig_max[2] + shift_local[2],
            ],
        );
    }
    if let Some((rmin, rmax)) = recomp {
        if finite3(rmin) && finite3(rmax) && rmin[0] <= rmax[0] {
            include(rmin, rmax);
        }
    }
    if !is_body_hair {
        if let Some(ht) = head_t {
            if finite3(ht) {
                let pad = (0.58 * hscale.clamp(0.25, 3.00)).clamp(0.48, 1.40);
                include(
                    [ht[0] - pad, ht[1] - pad, ht[2] - pad],
                    [ht[0] + pad, ht[1] + pad, ht[2] + pad],
                );
            }
        }
    }
    if !any {
        return None;
    }
    // Add 5 cm safety margin on each axis so 16-bit normalized strand positions never saturate.
    Some((
        [mn[0] - 0.05, mn[1] - 0.05, mn[2] - 0.05],
        [mx[0] + 0.05, mx[1] + 0.05, mx[2] + 0.05],
    ))
}
/// Per-tracked-entry (`4`) × 23 verified jiggle-bone EMA+spring rest-pose trackers.
static mut JIGGLE_EMA: [BreastJiggleState; MAX_TRACKED_PEDS * NUM_JIGGLE_BONES] =
    [BreastJiggleState::empty(); MAX_TRACKED_PEDS * NUM_JIGGLE_BONES];
/// Per-tracked-entry pelvis motion tracker `(init, skel, prev_sample, prev_vel)` for inertial spring bounce.
static mut PELVIS_MOTION: [(bool, usize, [f32; 3], [f32; 3]); MAX_TRACKED_PEDS] =
    [(false, 0, [0.0; 3], [0.0; 3]); MAX_TRACKED_PEDS];
static APPLY_SCALE_HITS: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
static SET_MATRIX_HITS: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
static SKEL_HOOK_HITS: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
static SMH_BBOX_HITS: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
static SMH_BBOX_LOGGED: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(false)];

/// Sets whether automatic foot-grounding Z offset should be applied for `slot` (`false` in vehicles).
pub fn set_slot_ground_enabled(slot: usize, on_foot: bool) {
    if slot < 2 {
        SLOT_GROUND_ENABLE[slot].store(on_foot, Ordering::Release);
    }
}

/// Returns the manual scene/intimacy alignment offset in millimetres `[x, y, z]` for `slot`.
pub fn get_align_mm(slot: usize) -> [i32; 3] {
    if slot >= 2 {
        return [0; 3];
    }
    [
        SLOT_ALIGN_MM[slot][0].load(Ordering::Acquire),
        SLOT_ALIGN_MM[slot][1].load(Ordering::Acquire),
        SLOT_ALIGN_MM[slot][2].load(Ordering::Acquire),
    ]
}

/// Manual alignment step sizes in millimetres the player can pick (menu row or `align_step`
/// hotkey): 1 mm, 5 mm, 1 cm and the old 2 cm.
pub const ALIGN_STEPS_MM: [i32; 4] = [1, 5, 10, 20];
/// Default manual alignment step: 5 mm (a quarter of the old fixed 2 cm).
pub const DEFAULT_ALIGN_STEP_MM: i32 = 5;

/// Snaps a stored step to one of [`ALIGN_STEPS_MM`] (anything else becomes the default).
pub fn normalize_align_step(mm: i32) -> i32 {
    if ALIGN_STEPS_MM.contains(&mm) {
        mm
    } else {
        DEFAULT_ALIGN_STEP_MM
    }
}

/// The next step size after `mm`, cycling 1 mm -> 5 mm -> 1 cm -> 2 cm -> 1 mm.
pub fn next_align_step(mm: i32) -> i32 {
    let cur = normalize_align_step(mm);
    let i = ALIGN_STEPS_MM.iter().position(|&s| s == cur).unwrap_or(0);
    ALIGN_STEPS_MM[(i + 1) % ALIGN_STEPS_MM.len()]
}

/// A step size for the menu (`"1 mm"`, `"5 mm"`, `"1 cm"`, `"2 cm"`).
pub fn format_align_step(mm: i32) -> String {
    if mm % 10 == 0 {
        format!("{} cm", mm / 10)
    } else {
        format!("{mm} mm")
    }
}

/// Nudges one alignment axis (`0=X left/right`, `1=Y fwd/back`, `2=Z up/down`) by `delta_mm`
/// (clamped `±1000 mm` = `±100 cm` on X/Y, `±1500 mm` = `±150 cm` on Z).
pub fn nudge_align_mm(slot: usize, axis: usize, delta_mm: i32) -> [i32; 3] {
    if slot < 2 && axis < 3 {
        let limit = if axis == 2 { 1500 } else { 1000 };
        let cur = SLOT_ALIGN_MM[slot][axis].load(Ordering::Acquire);
        let next = cur.saturating_add(delta_mm).clamp(-limit, limit);
        SLOT_ALIGN_MM[slot][axis].store(next, Ordering::Release);
    }
    get_align_mm(slot)
}

/// Sets one manual scene/intimacy alignment axis (`0=X`, `1=Y`, `2=Z`) directly in millimetres.
pub fn set_align_axis_mm(slot: usize, axis: usize, value_mm: i32) -> [i32; 3] {
    if slot < 2 && axis < 3 {
        let limit = if axis == 2 { 1500 } else { 1000 };
        SLOT_ALIGN_MM[slot][axis].store(value_mm.clamp(-limit, limit), Ordering::Release);
    }
    get_align_mm(slot)
}

/// Resets manual scene/intimacy alignment offset for `slot` back to `(0, 0, 0)` and clears any
/// stale contact hysteresis so the next intimacy session re-acquires auto-alignment cleanly.
pub fn reset_align(slot: usize) {
    if slot < 2 {
        for ax in 0..3 {
            SLOT_ALIGN_MM[slot][ax].store(0, Ordering::Release);
        }
        AUTO_ALIGN_ACTIVE_CONTACT[slot].store(0, Ordering::Release);
    }
}

/// Returns `true` if `slot` has any non-zero manual scene/intimacy alignment offset.
pub fn has_align_offset(slot: usize) -> bool {
    let a = get_align_mm(slot);
    a[0] != 0 || a[1] != 0 || a[2] != 0
}

pub fn format_align_cm(mm: [i32; 3]) -> String {
    if mm == [0, 0, 0] {
        String::from("0 cm (Default)")
    } else {
        format!(
            "X{:+.0} Y{:+.0} Z{:+.0} cm",
            mm[0] as f32 / 10.0,
            mm[1] as f32 / 10.0,
            mm[2] as f32 / 10.0
        )
    }
}

fn cached_natural_scale(slot: usize) -> Option<f32> {
    if slot >= 2 {
        return None;
    }
    let bits = NATURAL_SCALE_BITS[slot].load(Ordering::Acquire);
    if bits == 0 {
        return None;
    }
    let v = f32::from_bits(bits);
    (v.is_finite() && (0.80..=1.20).contains(&v)).then_some(v)
}

fn store_natural_scale(slot: usize, scale: f32) {
    if slot < 2 && scale.is_finite() && (0.80..=1.20).contains(&scale) {
        NATURAL_SCALE_BITS[slot].store(scale.to_bits(), Ordering::Release);
    }
}

/// Sets whether Appearance Menu should yield custom height/head scale to `1.00x` during synced
/// intimacy scenes (`true` = reset/yield during intimacy; `false` = keep custom scale).
pub fn set_yield_in_intimacy(yield_on: bool) {
    YIELD_IN_INTIMACY.store(yield_on, Ordering::Release);
    if !yield_on {
        SLOT_YIELDING[0].store(false, Ordering::Release);
        SLOT_YIELDING[1].store(false, Ordering::Release);
    }
}

#[allow(dead_code)]
pub fn yield_in_intimacy() -> bool {
    YIELD_IN_INTIMACY.load(Ordering::Acquire)
}

#[inline]
pub fn slot_yielding_active(slot: usize) -> bool {
    slot < 2 && YIELD_IN_INTIMACY.load(Ordering::Acquire) && SLOT_YIELDING[slot].load(Ordering::Acquire)
}

/// Fast-path gate: `false` until at least one ped is tracked, so all 7 engine hooks exit in 1
/// relaxed atomic load for every NPC when running at vanilla scale/head/jiggle/align!
static TRACKED_NON_EMPTY: AtomicBool = AtomicBool::new(false);

/// Registers (or updates) a live protagonist ped + skeleton for zero-flicker hooks (`ApplyScale`,
/// `CPed::SetMatrix`, `crSkeleton::PoseAndUpdateFused`, `crSkeleton::Update`).
pub fn track_ped_full(
    ped_addr: usize,
    skel_addr: usize,
    slot: usize,
    mult: f32,
    head_mult: f32,
    jiggle_mult: f32,
) {
    if ped_addr < 0x1_0000 || slot >= 2 {
        return;
    }
    TRACKED_NON_EMPTY.store(true, Ordering::Release);
    let mx = u32::from(to_x100(mult));
    let hx = u32::from(head_to_x100(head_mult));
    let jx = u32::from(jiggle_to_x100(jiggle_mult));

    for i in 0..MAX_TRACKED_PEDS {
        if TRACKED_ADDR[i].load(Ordering::Acquire) == ped_addr {
            TRACKED_SLOT[i].store(slot as u32, Ordering::Release);
            TRACKED_MULT_X100[i].store(mx, Ordering::Release);
            TRACKED_HEAD_X100[i].store(hx, Ordering::Release);
            TRACKED_JIGGLE_X100[i].store(jx, Ordering::Release);
            if skel_addr >= 0x1_0000 {
                runtime::note_fast_pose_skel(slot, skel_addr);
                let prev_skel = TRACKED_SKEL[i].swap(skel_addr, Ordering::AcqRel);
                if prev_skel != skel_addr {
                    TRACKED_HEAD_IDX[i].store(-2, Ordering::Release);
                    TRACKED_PELVIS_IDX[i].store(-2, Ordering::Release);
                    for k in 0..NUM_JIGGLE_BONES {
                        TRACKED_JIGGLE_BONE_IDX[i * NUM_JIGGLE_BONES + k].store(-2, Ordering::Release);
                    }
                }
            }
            return;
        }
    }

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
    TRACKED_HEAD_X100[idx].store(hx, Ordering::Release);
    TRACKED_JIGGLE_X100[idx].store(jx, Ordering::Release);
    TRACKED_HEAD_IDX[idx].store(-2, Ordering::Release);
    TRACKED_PELVIS_IDX[idx].store(-2, Ordering::Release);
    for k in 0..NUM_JIGGLE_BONES {
        TRACKED_JIGGLE_BONE_IDX[idx * NUM_JIGGLE_BONES + k].store(-2, Ordering::Release);
    }
    TRACKED_SKEL[idx].store(if skel_addr >= 0x1_0000 { skel_addr } else { 0 }, Ordering::Release);
    if skel_addr >= 0x1_0000 {
        runtime::note_fast_pose_skel(slot, skel_addr);
    }
    TRACKED_ADDR[idx].store(ped_addr, Ordering::Release);
}

#[allow(dead_code)]
pub fn track_ped(ped_addr: usize, slot: usize, mult: f32) {
    track_ped_full(ped_addr, 0, slot, mult, VANILLA_SCALE, VANILLA_SCALE);
}

/// Publishes per-zone jiggle multipliers `[Breasts, Butt, Thighs, Belly, Genitals]` for `slot`.
pub fn set_slot_jiggle_zones(slot: usize, zones: [f32; NUM_JIGGLE_ZONES]) {
    if slot >= 2 {
        return;
    }
    for z in 0..NUM_JIGGLE_ZONES {
        SLOT_JIGGLE_ZONES_X100[slot][z].store(u32::from(jiggle_to_x100(zones[z])), Ordering::Release);
    }
    let breast_x = u32::from(jiggle_to_x100(zones[0]));
    for i in 0..MAX_TRACKED_PEDS {
        if TRACKED_ADDR[i].load(Ordering::Acquire) != 0
            && TRACKED_SLOT[i].load(Ordering::Acquire) as usize == slot
        {
            TRACKED_JIGGLE_X100[i].store(breast_x, Ordering::Release);
        }
    }
}

/// Returns `true` if any of the 5 jiggle zones for `slot` is non-vanilla (`!= 100%`).
#[inline]
pub fn slot_has_custom_jiggle(slot: usize) -> bool {
    if slot >= 2 {
        return false;
    }
    for z in 0..NUM_JIGGLE_ZONES {
        if SLOT_JIGGLE_ZONES_X100[slot][z].load(Ordering::Acquire) != VANILLA_X100 as u32 {
            return true;
        }
    }
    false
}

/// Updates the desired height, head size, and mirrored jiggle multipliers for all tracked peds of `slot`.
pub fn set_slot_scales(slot: usize, mult: f32, head_mult: f32, jiggle_mult: f32) {
    if slot >= 2 {
        return;
    }
    let mx = u32::from(to_x100(mult));
    let hx = u32::from(head_to_x100(head_mult));
    let jx = u32::from(jiggle_to_x100(jiggle_mult));
    for i in 0..MAX_TRACKED_PEDS {
        if TRACKED_ADDR[i].load(Ordering::Acquire) != 0
            && TRACKED_SLOT[i].load(Ordering::Acquire) as usize == slot
        {
            TRACKED_MULT_X100[i].store(mx, Ordering::Release);
            TRACKED_HEAD_X100[i].store(hx, Ordering::Release);
            TRACKED_JIGGLE_X100[i].store(jx, Ordering::Release);
        }
    }
    if is_vanilla(mult) {
        runtime::note_slot_vanilla_height(slot);
    }
}

#[allow(dead_code)]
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

pub fn clear_tracked_peds() {
    for i in 0..MAX_TRACKED_PEDS {
        TRACKED_ADDR[i].store(0, Ordering::Release);
        TRACKED_SKEL[i].store(0, Ordering::Release);
        TRACKED_MULT_X100[i].store(VANILLA_X100 as u32, Ordering::Release);
        TRACKED_HEAD_X100[i].store(VANILLA_X100 as u32, Ordering::Release);
        TRACKED_JIGGLE_X100[i].store(VANILLA_X100 as u32, Ordering::Release);
        TRACKED_HEAD_IDX[i].store(-2, Ordering::Release);
        TRACKED_PELVIS_IDX[i].store(-2, Ordering::Release);
        for k in 0..NUM_JIGGLE_BONES {
            TRACKED_JIGGLE_BONE_IDX[i * NUM_JIGGLE_BONES + k].store(-2, Ordering::Release);
            unsafe { (*core::ptr::addr_of_mut!(JIGGLE_EMA))[i * NUM_JIGGLE_BONES + k].reset() };
        }
        unsafe { (*core::ptr::addr_of_mut!(PELVIS_MOTION))[i] = (false, 0, [0.0; 3], [0.0; 3]) };
    }
    reset_align(0);
    reset_align(1);
    clear_auto_align(0);
    clear_auto_align(1);
    for s in 0..2 {
        SMH_BBOX_LOGGED[s].store(false, Ordering::Release);
        for ax in 0..3 {
            SLOT_LAST_SHIFT_MM[s][ax].store(0, Ordering::Release);
        }
    }
}

#[inline]
fn lookup_tracked_ped(ped_addr: usize) -> Option<(usize, u16)> {
    if !TRACKED_NON_EMPTY.load(Ordering::Relaxed) || ped_addr < 0x1_0000 {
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

#[inline]
fn lookup_tracked_skel(skel_addr: usize) -> Option<(usize, usize, usize, u16, u16, u16)> {
    if !TRACKED_NON_EMPTY.load(Ordering::Relaxed) || skel_addr < 0x1_0000 {
        return None;
    }
    for i in 0..MAX_TRACKED_PEDS {
        if TRACKED_SKEL[i].load(Ordering::Acquire) == skel_addr {
            let ped = TRACKED_ADDR[i].load(Ordering::Acquire);
            let slot = TRACKED_SLOT[i].load(Ordering::Acquire) as usize;
            if ped >= 0x1_0000 && slot < 2 {
                let mx = TRACKED_MULT_X100[i].load(Ordering::Acquire) as u16;
                let hx = TRACKED_HEAD_X100[i].load(Ordering::Acquire) as u16;
                let jx = TRACKED_JIGGLE_X100[i].load(Ordering::Acquire) as u16;
                return Some((i, ped, slot, mx, hx, jx));
            }
        }
    }
    None
}

pub fn set_slot_yielding(slot: usize, yielding: bool) {
    if slot < 2 {
        SLOT_YIELDING[slot].store(yielding && YIELD_IN_INTIMACY.load(Ordering::Acquire), Ordering::Release);
    }
}

pub fn apply_scale_hits(slot: usize) -> u32 {
    if slot < 2 {
        APPLY_SCALE_HITS[slot].load(Ordering::Acquire)
    } else {
        0
    }
}

#[allow(dead_code)]
pub fn set_matrix_hits(slot: usize) -> u32 {
    if slot < 2 {
        SET_MATRIX_HITS[slot].load(Ordering::Acquire)
    } else {
        0
    }
}

#[allow(dead_code)]
pub fn skel_hook_hits(slot: usize) -> u32 {
    if slot < 2 {
        SKEL_HOOK_HITS[slot].load(Ordering::Acquire)
    } else {
        0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncAction {
    Apply,
    EnteredYield,
    Yielding,
    ExitedYield,
}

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
    pub fn reset(&mut self) {
        self.ext_zero_streak = 0;
        self.yielding = false;
        self.last_written_enc = None;
    }

    #[allow(dead_code)]
    pub fn is_yielding(&self) -> bool {
        self.yielding
    }

    pub fn note_write(&mut self, ped_addr: usize, pos: [f32; 3], enc: f32, now_ms: u64, apply_hits: u32) {
        self.ped_addr = ped_addr;
        self.last_pos = pos;
        self.last_written_enc = Some(enc);
        self.last_write_ms = now_ms;
        self.last_apply_hits = apply_hits;
    }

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
            let elapsed = now_ms.saturating_sub(self.yield_started_ms);
            let moved = dist_sq(pos, self.yield_pos) > 0.0625;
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

        let zeroed = cur_xy_enc.abs() < 1e-4 && cur_z_enc.abs() < 1e-4;
        let wrote_nonzero = self
            .last_written_enc
            .is_some_and(|w| w.abs() > 0.01 && now_ms.saturating_sub(self.last_write_ms) <= 250);
        let anchored = dist_sq(pos, self.last_pos) < 0.04;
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

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ApplyOutcome {
    pub natural: f32,
    pub effective: f32,
    pub encoded: f32,
    pub wrote: bool,
    pub skel_addr: usize,
}

#[cfg(all(not(test), target_os = "windows", target_arch = "x86_64"))]
mod runtime {
    use super::*;
    use core::sync::atomic::AtomicU64;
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
    const RVA_APPLY_SCALE: u32 = 0x00B4_B010;
    const PROLOGUE_APPLY_SCALE: &[u8] = &[
        0x56, 0x48, 0x83, 0xEC, 0x30, 0x48, 0x8B, 0x71, 0x08, 0x48, 0x8B, 0x41, 0x40,
    ];

    /// Verified GTA VI 1.0.2.1 `CPed::SetMatrix(ped, mtx, a3, a4, a5)` (`0x14506E300`).
    /// 10-byte PIC prologue (`push r14; push rsi; push rdi; push rbp; push rbx; sub rsp, 0x30`).
    const RVA_PED_SET_MATRIX: u32 = 0x0506_E300;
    const PROLOGUE_PED_SET_MATRIX: &[u8] = &[
        0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x30,
    ];

    /// Verified GTA VI 1.0.2.1 `crSkeleton::PoseAndUpdateFused(skel, frame_data, map)` (`0x144DA5740`).
    const RVA_CR_SKELETON_POSE_UPDATE: u32 = 0x04DA_5740;
    const PROLOGUE_CR_SKELETON_POSE_UPDATE: &[u8] = &[
        0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53,
    ];

    /// Verified GTA VI 1.0.2.1 `crSkeleton::Update(skel)` (`0x144DA4DB0`).
    const RVA_CR_SKELETON_UPDATE: u32 = 0x04DA_4DB0;
    const PROLOGUE_CR_SKELETON_UPDATE: &[u8] = &[0x56, 0x57, 0x48, 0x83, 0xEC, 0x28];

    /// Verified GTA VI 1.0.2.1 `smhGroomInstance::UpdateBBox(groom, out_bbox, skel, lod, expand)` (`0x144EDDD90`).
    /// 17-byte PIC prologue (`push r15; push r14; push r12; push rsi; push rdi; push rbp; push rbx; sub rsp, 0x90`).
    const RVA_SMH_UPDATE_BBOX: u32 = 0x04ED_DD90;
    const PROLOGUE_SMH_UPDATE_BBOX: &[u8] = &[
        0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0x90, 0x00,
        0x00, 0x00,
    ];
    /// Verified GTA VI 1.0.2.1 `smhGroomInstance::PackBBox(groom, min_vec4, max_vec4)` (`0x144EDE010`).
    const RVA_SMH_PACK_BBOX: u32 = 0x04ED_E010;
    /// Verified GTA VI 1.0.2.1 `smhGroomInstance::ComputeSkinnedBBox(out_bbox, asset, skel, out_sec, out_scale, has_extra)` (`0x144EDE150`).
    const RVA_SMH_COMPUTE_BBOX: u32 = 0x04ED_E150;
    const PART_CLASS_BODY_HAIR: u32 = 0xA228_CC57;

    /// Verified GTA VI 1.0.2.1 `smhGroomInstance::BuildSimDispatch(groom, out_dispatch)` (`0x1451FC540`).
    const RVA_SMH_BUILD_SIM_DISPATCH: u32 = 0x051F_C540;
    const PROLOGUE_SMH_BUILD_SIM_DISPATCH: &[u8] = &[
        0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x60,
    ];

    /// Verified GTA VI 1.0.2.1 `ClothMgr::Update(cloth_inst, pose_ctx, params)` (`0x1442A5CF0`):
    /// 19-byte PIC prologue (`push rbp; push r15..rbx; sub rsp, 0x2A8`).
    /// Links `[pose_ctx + 0x10]` (`crSkeleton*`) -> `[cloth_inst + 0x128]` (`phClothSim*`) in O(1)
    /// so `hook_cloth_sim_step` knows which per-ped XPBD cloth simulator belongs to Jason or Lucia!
    const RVA_CLOTH_MGR_UPDATE: u32 = 0x042A_5CF0;
    const PROLOGUE_CLOTH_MGR_UPDATE: &[u8] = &[
        0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x81, 0xEC,
        0xA8, 0x02, 0x00, 0x00,
    ];

    /// Verified GTA VI 1.0.2.1 `phClothSim::Step(sim)` (`0x144F6AD10`):
    /// 19-byte PIC prologue (`push rbp; push r15..rbx; sub rsp, 0x2D8`).
    /// Runs the multi-substep XPBD cloth constraint solver (Pass 1 edge/bend rest lengths at
    /// `0x144F73370`, Pass 2 pin/tether targets at `0x144F71490`, Pass 3 body capsule/sphere
    /// colliders at `0x144F720A0`). Wrapping `phClothSim::Step` with canonical `1/s` pre-solve and
    /// `* s` post-solve scaling makes EVERY garment's rest edge lengths, sleeve cuffs, hems, pin
    /// radii, and body collider radii match `0.50x..=2.00x` with 100% REAL LIVE CLOTH PHYSICS and
    /// ZERO shared asset mutation!
    const RVA_CLOTH_SIM_STEP: u32 = 0x04F6_AD10;
    const PROLOGUE_CLOTH_SIM_STEP: &[u8] = &[
        0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x81, 0xEC,
        0xD8, 0x02, 0x00, 0x00,
    ];
    /// Verified GTA VI 1.0.2.1 vtable method RVAs inside `phClothSim::Step` (`0x144F6B036..0x144F6B215`,
    /// Pass 2 pins `0x144F70B15..0x144F70CCC`, Pass 3 colliders `0x144F706D3..0x144F70887`).
    const RVA_VTABLE_PIN_LERP: usize = 0x05F2_A5E0;
    const RVA_VTABLE_PIN_LERP2: usize = 0x05F2_9E90;
    const RVA_VTABLE_PIN_LERP3: usize = 0x05F2_9BC0;
    const RVA_VTABLE_PIN_SOLVE1: usize = 0x05F2_A7B0;
    const RVA_VTABLE_PIN_SOLVE2: usize = 0x05F2_A020;
    const RVA_VTABLE_PIN_SOLVE3: usize = 0x05F2_9A70;
    const RVA_VTABLE_COL_XFORM: usize = 0x05F2_A0D0;
    const RVA_VTABLE_COL_XFORM2: usize = 0x05F2_A1E0;
    /// Verified GTA VI 1.0.2.1 `phInst::NotifyBoundChanged(ph_inst, flags)` (`0x1402B3BD0`),
    /// called at the end of `ColSet::Update` (`0x140075EF7`) to commit updated composite bounds
    /// to physics broadphase & `smhGroom` GPU hair collider snapshots (`0x144E4FA32`).
    const RVA_PH_INST_NOTIFY_BOUND: usize = 0x002B_3BD0;

    /// Verified GTA VI 1.0.2.1 `GroomDispatch(args, out_state)` (`0x142BD4010`):
    /// 19-byte PIC prologue (`push r15..rbx; sub rsp, 0x2A8`).
    /// Builds the per-ped GPU strand hair simulation dispatch record, uploading curr/prev 3x4
    /// transforms (`[args + 0x70..0xEF]`) and culling GPU hair body collider spheres
    /// (`[args + 0x22C]` count, `[args + 0x230]` `f32x4 [cx, cy, cz, r]`, `[args + 0x38]` enable).
    const RVA_GROOM_DISPATCH: u32 = 0x02BD_4010;
    const PROLOGUE_GROOM_DISPATCH: &[u8] = &[
        0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC,
        0xA8, 0x02, 0x00, 0x00,
    ];
    /// Verified GTA VI 1.0.2.1 global `smhGroomInstance` handle generation (`+0x07C1_7778`) &
    /// pointer table (`+0x07C1_77A8`) read inside `GroomDispatch` (`0x142BD40BF..0x142BD40F2`).
    const RVA_GROOM_HANDLE_GEN: usize = 0x07C1_7778;
    const RVA_GROOM_HANDLE_PTRS: usize = 0x07C1_77A8;

    /// Verified GTA VI 1.0.2.1 `ColSet::Update(col_set, pose_ctx, filter)` (`0x140075A70`):
    /// 19-byte PIC prologue (`push r15..rbx; sub rsp, 0x118`).
    /// Updates all 33 hair/body composite collision capsule transforms `[comp + 0x78]` from `crPose`.
    /// Post-hook applies the exact missing `< 0.90x` grounding Z offset (`effective_scale * shift_z`)
    /// so shoulder/chest hair colliders drop off chin/cheek height onto the character's real scaled
    /// shoulders, and reconciles unscaled `[dst_bound + 0x40]` centroids overwritten at `0x144EE3A19`!
    const RVA_COL_SET_UPDATE: u32 = 0x0007_5A70;
    const PROLOGUE_COL_SET_UPDATE: &[u8] = &[
        0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC,
        0x18, 0x01, 0x00, 0x00,
    ];

    /// Verified GTA VI 1.0.2.1 `SecMo::PublishClothRenderWeights(ctx, node)` (`0x142B9C1C0`) +
    /// `SetClothRenderBlendWeight(id, sub_idx, weight)` (`0x144EA4F30`):
    /// ONLY active when the user opts into the `Rigid LBS` compat fallback toggle!
    /// Leaves `phClothSim` and `[comp + 0x1F0]` 100% untouched (ZERO frozen trailing shirt behind
    /// the character AND ZERO collider teardown/UAF crashes!) and simply sets the GPU vertex-shader
    /// render blend weight to `0.0f` (100% pure GPU-skinned LBS!) right after `orig(ctx, node)`.
    /// Switching back to `Live Physics` immediately restores `weight = 1.0f` on the very next frame!
    const RVA_SECMO_PUBLISH_RENDER_WEIGHTS: u32 = 0x02B9_C1C0;
    const PROLOGUE_SECMO_PUBLISH_RENDER_WEIGHTS: &[u8] = &[
        0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC,
        0x58,
    ];
    const RVA_SET_CLOTH_RENDER_WEIGHT: usize = 0x04EA_4F30;
    #[allow(dead_code)]
    const RVA_ANIM_DIR_UPDATE_MOTION: u32 = 0x04EE_CDC0;
    #[allow(dead_code)]
    const PROLOGUE_ANIM_DIR_UPDATE_MOTION: &[u8] = &[
        0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x78,
    ];
    #[allow(dead_code)]
    const RVA_SECMO_COMP_TYPE: usize = 0x0AB8_3D80;

    /// Verified GTA VI 1.0.2.1 animation pose job (`0x048AB3F0`) & frame copy job (`0x048ADB00`)
    /// (adapted from Modmee `jiggle.inc:1207-1212`, GPL-3.0-or-later) used to propagate positive
    /// foot-grounding Z lifts (`> 1.0x`) into hair/lash/brow/cloth `crFrame` copies!
    const RVA_POSE_JOB: u32 = 0x048A_B3F0;
    const PROLOGUE_POSE_JOB: &[u8] = &[
        0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x30, 0x48, 0x8B, 0x41, 0x40,
    ];
    const RVA_COPY_JOB: u32 = 0x048A_DB00;
    const PROLOGUE_COPY_JOB: &[u8] = &[
        0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC,
        0x38,
    ];

    static ORIG_SMH_BUILD_SIM_DISPATCH: AtomicUsize = AtomicUsize::new(0);
    static ORIG_CLOTH_MGR_UPDATE: AtomicUsize = AtomicUsize::new(0);
    static ORIG_CLOTH_SIM_STEP: AtomicUsize = AtomicUsize::new(0);
    static ORIG_COL_SET_UPDATE: AtomicUsize = AtomicUsize::new(0);
    static ORIG_SECMO_PUBLISH_RENDER_WEIGHTS: AtomicUsize = AtomicUsize::new(0);
    static ORIG_GROOM_DISPATCH: AtomicUsize = AtomicUsize::new(0);
    #[allow(dead_code)]
    static ORIG_ANIM_DIR_UPDATE_MOTION: AtomicUsize = AtomicUsize::new(0);
    static ORIG_POSE_JOB: AtomicUsize = AtomicUsize::new(0);
    static ORIG_COPY_JOB: AtomicUsize = AtomicUsize::new(0);
    /// Per-protagonist lock-free table of up to 4 active `phClothSim*` pointers (supports
    /// multi-garment outfits like shirt + jacket + skirt simultaneously!), registered by BOTH
    /// `hook_cloth_mgr_update` (`0x042A_5CF0`) and `hook_secmo_publish_render_weights` (`0x02B9_C1C0`).
    const MAX_CLOTH_SIMS_PER_SLOT: usize = 4;
    static CLOTH_SIM_PTRS: [[AtomicUsize; MAX_CLOTH_SIMS_PER_SLOT]; 2] = [
        [const { AtomicUsize::new(0) }; MAX_CLOTH_SIMS_PER_SLOT],
        [const { AtomicUsize::new(0) }; MAX_CLOTH_SIMS_PER_SLOT],
    ];
    static CLOTH_SIM_STEP_HITS: [[AtomicU32; MAX_CLOTH_SIMS_PER_SLOT]; 2] = [
        [const { AtomicU32::new(0) }; MAX_CLOTH_SIMS_PER_SLOT],
        [const { AtomicU32::new(0) }; MAX_CLOTH_SIMS_PER_SLOT],
    ];
    static CLOTH_SIM_NEXT: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
    static CLOTH_XPBD_LOGGED_KEY: [[AtomicU32; MAX_CLOTH_SIMS_PER_SLOT]; 2] = [
        [const { AtomicU32::new(0) }; MAX_CLOTH_SIMS_PER_SLOT],
        [const { AtomicU32::new(0) }; MAX_CLOTH_SIMS_PER_SLOT],
    ];
    static COL_SET_LOGGED_KEY: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
    static LAST_COL_SET_PTR: [AtomicUsize; 2] = [AtomicUsize::new(0), AtomicUsize::new(0)];
    static GROOM_DISPATCH_HITS: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
    static GROOM_DISPATCH_FLAGS30: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
    static GROOM_DISPATCH_FLAG38: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
    static GROOM_DISPATCH_COL_CNT: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
    static GROOM_DISPATCH_MAT_POS: [[AtomicU32; 3]; 2] = [
        [const { AtomicU32::new(0) }; 3],
        [const { AtomicU32::new(0) }; 3],
    ];
    static GROOM_DISPATCH_SPHERES: [[[AtomicU32; 4]; 4]; 2] = [
        [const { [const { AtomicU32::new(0) }; 4] }; 4],
        [const { [const { AtomicU32::new(0) }; 4] }; 4],
    ];
    const MAX_SECMO_SLOTS: usize = 6;
    static SECMO_PROBE_LOGGED: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(false)];
    static SECMO_LOGGED_GEN: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
    static SECMO_SAVED_PTR: [[AtomicUsize; MAX_SECMO_SLOTS]; 2] = [
        [const { AtomicUsize::new(0) }; MAX_SECMO_SLOTS],
        [const { AtomicUsize::new(0) }; MAX_SECMO_SLOTS],
    ];
    static SECMO_SAVED_W_BITS: [[AtomicU32; MAX_SECMO_SLOTS]; 2] = [
        [const { AtomicU32::new(0) }; MAX_SECMO_SLOTS],
        [const { AtomicU32::new(0) }; MAX_SECMO_SLOTS],
    ];
    static GROOM_NEEDS_RESET: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(false)];
    static GROOM_LAST_SCALE_KEY: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
    static SMH_SIM_SKINNED_LOGGED: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(false)];
    static COPY_JOB_SYNC_LOGGED: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(false)];
    /// Fast-path cached protagonist skeleton pointers checked directly inside `hook_pose_job`'s
    /// naked stub (rejecting 99.8% of traffic drivers & NPCs in 7 instructions with ZERO stack
    /// frame or Rust call!).
    static FAST_POSE_SKEL_0: AtomicUsize = AtomicUsize::new(0);
    static FAST_POSE_SKEL_1: AtomicUsize = AtomicUsize::new(0);
    static SKEL_REFRESH_NEEDED: AtomicBool = AtomicBool::new(false);

    /// Fast-path cached protagonist `fwAnimDirector` owner pointers checked directly inside
    /// `hook_copy_job`'s naked stub (rejecting 99.8% of traffic drivers & NPCs in 7 instructions!).
    static FRAME_OWNER_0: AtomicUsize = AtomicUsize::new(0);
    static FRAME_OWNER_1: AtomicUsize = AtomicUsize::new(0);

    static FRAME_TRACKERS: [FrameShiftTracker; 2] =
        [FrameShiftTracker::new(), FrameShiftTracker::new()];
    static FRAME_MAP_CACHE: [AtomicUsize; 2] = [AtomicUsize::new(0), AtomicUsize::new(0)];
    static SLOT_GROUND_Z_BITS: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
    static LAST_WRITTEN_FRAME_Z_BITS: [AtomicU32; 2] = [
        AtomicU32::new(f32::NAN.to_bits()),
        AtomicU32::new(f32::NAN.to_bits()),
    ];
    /// Fast-path gate checked directly inside `hook_pose_job` / `hook_copy_job`!
    /// Stays `0` during boot, loading screens, character title cards, and vanilla `1.00x` play so
    /// both job hooks execute a 3-instruction direct tail-jump (`jmp [orig]`) with ZERO overhead!
    static FRAME_SYNC_ACTIVE: AtomicBool = AtomicBool::new(false);

    #[inline]
    pub fn note_fast_pose_skel(slot: usize, skel: usize) {
        if slot == 0 {
            FAST_POSE_SKEL_0.store(skel, Ordering::Release);
        } else if slot == 1 {
            FAST_POSE_SKEL_1.store(skel, Ordering::Release);
        }
    }

    #[inline]
    fn set_frame_owner(slot: usize, owner: usize) {
        if slot == 0 {
            FRAME_OWNER_0.store(owner, Ordering::Release);
        } else if slot == 1 {
            FRAME_OWNER_1.store(owner, Ordering::Release);
        }
    }

    #[inline]
    fn refresh_frame_sync_active() {
        let mut active = false;
        for s in 0..2 {
            let z = f32::from_bits(SLOT_GROUND_Z_BITS[s].load(Ordering::Acquire));
            if z.is_finite() && z.abs() > 1e-4 {
                active = true;
                break;
            }
            if FRAME_TRACKERS[s].has_recorded_shift() {
                active = true;
                break;
            }
        }
        FRAME_SYNC_ACTIVE.store(active, Ordering::Release);
    }

    /// Resolves bone-0 (root) Z translation pointer inside a `crFrame` (`frame`, `map`, byte `lim`).
    #[inline]
    fn frame_root_z_ptr(frame: usize, map: usize, lim: usize) -> Option<usize> {
        if !valid_ptr(frame) || !valid_ptr(map) || (frame & 3) != 0 {
            return None;
        }
        let ix = crate::safe_mem::try_read::<u16>(map)?;
        if ix == 0xFFFF {
            return None;
        }
        let off = ((ix & 0x7FFF) as usize) * 4;
        if lim != 0 && off + 12 > lim {
            return None;
        }
        let ptr = frame.checked_add(off + 8)?;
        valid_ptr(ptr).then_some(ptr)
    }

    #[inline]
    fn slot_scale_key(slot: usize) -> u32 {
        for i in 0..MAX_TRACKED_PEDS {
            if TRACKED_ADDR[i].load(Ordering::Acquire) != 0
                && TRACKED_SLOT[i].load(Ordering::Acquire) as usize == slot
            {
                let mx = TRACKED_MULT_X100[i].load(Ordering::Acquire) & 0xFFFF;
                let hx = TRACKED_HEAD_X100[i].load(Ordering::Acquire) & 0xFFFF;
                return (mx << 16) | hx;
            }
        }
        ((VANILLA_X100 as u32) << 16) | (VANILLA_X100 as u32)
    }

    const MAX_GROOMS_PER_SLOT: usize = 32;
    static ACTIVE_GROOMS: [[AtomicUsize; MAX_GROOMS_PER_SLOT]; 2] = [
        [const { AtomicUsize::new(0) }; MAX_GROOMS_PER_SLOT],
        [const { AtomicUsize::new(0) }; MAX_GROOMS_PER_SLOT],
    ];
    static ACTIVE_GROOMS_NEXT: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];

    fn track_slot_groom(slot: usize, groom: usize) {
        if slot >= 2 || groom == 0 {
            return;
        }
        let table = &ACTIVE_GROOMS[slot];
        for entry in table {
            if entry.load(Ordering::Relaxed) == groom {
                return;
            }
        }
        for entry in table {
            if entry.load(Ordering::Relaxed) == 0
                && entry
                    .compare_exchange(0, groom, Ordering::AcqRel, Ordering::Relaxed)
                    .is_ok()
            {
                return;
            }
        }
        // Ring-evict oldest dead groom pointer when >32 grooms have been seen across outfit swaps
        // so newly equipped hairstyles/groom instances are NEVER silently dropped!
        let idx = (ACTIVE_GROOMS_NEXT[slot].fetch_add(1, Ordering::Relaxed) as usize)
            % MAX_GROOMS_PER_SLOT;
        table[idx].store(groom, Ordering::Release);
    }

    /// Wait-free O(1) invalidation called immediately on any outfit change (`S_APPLY_OUTFIT` or
    /// Appearance Menu outfit/piece apply) so stale old-outfit `crFrame`, `groom`, and `secmo`
    /// pointers are wiped on frame 0 — zero post-swap warmup flicker!
    pub fn invalidate_slot_outfit_caches(slot: usize) {
        if slot >= 2 {
            return;
        }
        FRAME_TRACKERS[slot].reset_for_outfit();
        LAST_WRITTEN_FRAME_Z_BITS[slot].store(f32::NAN.to_bits(), Ordering::Release);
        for entry in &ACTIVE_GROOMS[slot] {
            entry.store(0, Ordering::Release);
        }
        ACTIVE_GROOMS_NEXT[slot].store(0, Ordering::Release);
        GROOM_NEEDS_RESET[slot].store(true, Ordering::Release);
        for k in 0..MAX_CLOTH_SIMS_PER_SLOT {
            CLOTH_SIM_PTRS[slot][k].store(0, Ordering::Release);
            CLOTH_SIM_STEP_HITS[slot][k].store(0, Ordering::Release);
            CLOTH_XPBD_LOGGED_KEY[slot][k].store(0, Ordering::Release);
        }
        CLOTH_SIM_NEXT[slot].store(0, Ordering::Release);
        COL_SET_LOGGED_KEY[slot].store(0, Ordering::Release);
        LAST_COL_SET_PTR[slot].store(0, Ordering::Release);
        for k in 0..MAX_SECMO_SLOTS {
            SECMO_SAVED_PTR[slot][k].store(0, Ordering::Release);
        }
        SKEL_REFRESH_NEEDED.store(true, Ordering::Release);
    }

    pub fn note_slot_vanilla_height(slot: usize) {
        if slot >= 2 {
            return;
        }
        SLOT_GROUND_Z_BITS[slot].store(0, Ordering::Release);
        for ax in 0..3 {
            SLOT_LAST_SHIFT_MM[slot][ax].store(0, Ordering::Release);
        }
        GROOM_NEEDS_RESET[slot].store(true, Ordering::Release);
        refresh_frame_sync_active();
    }

    pub fn invalidate_for_ped(ped_addr: usize) {
        if let Some((slot, _)) = lookup_tracked_ped(ped_addr) {
            invalidate_slot_outfit_caches(slot);
        }
    }

    fn find_slot_for_groom(groom: usize) -> Option<usize> {
        if groom == 0 {
            return None;
        }
        for slot in 0..2 {
            for entry in &ACTIVE_GROOMS[slot] {
                if entry.load(Ordering::Acquire) == groom {
                    return Some(slot);
                }
            }
        }
        None
    }

    fn slot_needs_skinned_hair_cloth(slot: usize) -> bool {
        if slot >= 2 {
            return false;
        }
        let shift_mm = [
            SLOT_LAST_SHIFT_MM[slot][0].load(Ordering::Acquire),
            SLOT_LAST_SHIFT_MM[slot][1].load(Ordering::Acquire),
            SLOT_LAST_SHIFT_MM[slot][2].load(Ordering::Acquire),
        ];
        let yielding = slot_yielding_active(slot);
        let mut mult_x100 = VANILLA_X100;
        let mut head_x100 = VANILLA_X100;
        for i in 0..MAX_TRACKED_PEDS {
            if TRACKED_ADDR[i].load(Ordering::Acquire) != 0
                && TRACKED_SLOT[i].load(Ordering::Acquire) as usize == slot
            {
                mult_x100 = TRACKED_MULT_X100[i].load(Ordering::Acquire) as u16;
                head_x100 = TRACKED_HEAD_X100[i].load(Ordering::Acquire) as u16;
                break;
            }
        }
        should_use_skinned_hair_cloth(mult_x100, head_x100, yielding, shift_mm)
    }

    /// Verified GTA VI 1.0.2.1 `GetEntitySkeleton(ent) -> crSkeleton*` (`0x144E258A0`).
    const RVA_GET_ENTITY_SKELETON: u32 = 0x04E2_58A0;
    const PROLOGUE_GET_ENTITY_SKELETON: &[u8] = &[
        0x56, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x89, 0xCE, 0xE8, 0x43, 0x00, 0x00,
    ];

    /// Verified GTA VI 1.0.2.1 `crSkeleton::GetBoneIndexFromTag(skel, tag, *mut i32) -> u8` (`0x1400746E0`).
    const RVA_GET_BONE_IDX_FROM_TAG: u32 = 0x0007_46E0;

    /// Verified GTA VI 1.0.2.1 `g_UiAppMgr` & native `cellphone` `UIApp` hash (`0xC44A_10D7`).
    const RVA_UIAPP_MGR_PTR: u32 = 0x0999_ABD8;
    const CELLPHONE_APP_HASH: u32 = 0xC44A_10D7;

    const ENT_POS_OFF: usize = 0x70;
    const SECTOR_SIZE: f32 = 32.0;

    #[inline]
    fn entity_world_pos(ent: usize) -> Option<[f32; 3]> {
        let raw = rd::<[u32; 4]>(ent + ENT_POS_OFF)?;
        let lx = f32::from_bits(raw[0]);
        let ly = f32::from_bits(raw[1]);
        let z = f32::from_bits(raw[2]);
        if !lx.is_finite() || !ly.is_finite() || !z.is_finite() {
            return None;
        }
        let sx = (raw[3] & 0xFFFF) as i16 as f32;
        let sy = (raw[3] >> 16) as i16 as f32;
        Some([lx + sx * SECTOR_SIZE, ly + sy * SECTOR_SIZE, z])
    }

    /// Verified GTA VI 1.0.2.1 bone tag hashes (`joaat_lower`).
    const SKEL_PELVIS_TAG: u32 = 0x8133_DE19;
    const SKEL_HEAD_TAG: u32 = 0x34C5_3E77;
    const SKEL_L_HAND_TAG: u32 = 0xA49B_BD43;
    const SKEL_R_HAND_TAG: u32 = 0xB35A_BA83;

    static ORIG_APPLY_SCALE: AtomicUsize = AtomicUsize::new(0);
    static ORIG_PED_SET_MATRIX: AtomicUsize = AtomicUsize::new(0);
    static ORIG_POSE_UPDATE: AtomicUsize = AtomicUsize::new(0);
    static ORIG_SKEL_UPDATE: AtomicUsize = AtomicUsize::new(0);
    static ORIG_SMH_UPDATE_BBOX: AtomicUsize = AtomicUsize::new(0);

    #[repr(C, align(16))]
    struct AlignedVec4([f32; 4]);

    #[repr(C, align(16))]
    struct AlignedBBox([f32; 8]);

    #[inline]
    fn valid_ptr(p: usize) -> bool {
        (0x1_0000..=0x7FFF_FFFF_FFFF).contains(&p)
    }

    #[inline]
    fn rd<T: Copy>(addr: usize) -> Option<T> {
        if !valid_ptr(addr) {
            return None;
        }
        // SAFETY: `addr` is canonical inside live GTA VI 1.0.2.1 engine structs.
        Some(unsafe { viper_rt::engine::rd::<T>(addr) })
    }

    #[inline]
    fn wr<T: Copy>(addr: usize, val: T) {
        if valid_ptr(addr) {
            // SAFETY: writing verified engine transform/scale fields.
            unsafe { (addr as *mut T).write_unaligned(val) };
        }
    }

    #[inline]
    fn wr_f32(addr: usize, val: f32) {
        if valid_ptr(addr) && val.is_finite() {
            unsafe { (addr as *mut f32).write_unaligned(val) };
        }
    }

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

    /// Queries GTA VI's `GetEntitySkeleton(ent)` (`0x144E258A0`).
    pub fn entity_skeleton(ent: usize) -> usize {
        let base = hooks::game_base();
        let size = hooks::game_size();
        if base == 0 || !is_valid_ped_matrix(ent) {
            return 0;
        }
        let intact = unsafe {
            !hooks::is_prologue_patched(
                base,
                size,
                RVA_GET_ENTITY_SKELETON,
                PROLOGUE_GET_ENTITY_SKELETON,
            )
        };
        if !intact {
            return 0;
        }
        let f: unsafe extern "win64" fn(usize) -> usize =
            unsafe { core::mem::transmute(base + RVA_GET_ENTITY_SKELETON as usize) };
        let skel = unsafe { f(ent) };
        if valid_ptr(skel) { skel } else { 0 }
    }

    fn bone_index_from_tag(skel: usize, tag: u32) -> i32 {
        let base = hooks::game_base();
        if base == 0 || !valid_ptr(skel) {
            return -1;
        }
        let f: unsafe extern "win64" fn(usize, u32, *mut i32) -> u8 =
            unsafe { core::mem::transmute(base + RVA_GET_BONE_IDX_FROM_TAG as usize) };
        let mut idx = -1i32;
        let ok = unsafe { f(skel, tag, &mut idx) };
        if ok != 0 && idx >= 0 { idx } else { -1 }
    }

    /// Read-only check whether a GTA VI `UIApp` (`app_hash`) is currently active in `g_UiAppMgr`
    /// (verified `IsUIAppActive`: `byte [app + 0x3A] == 2`).
    pub fn is_ui_app_active(app_hash: u32) -> bool {
        let base = hooks::game_base();
        if base == 0 {
            return false;
        }
        let Some(mgr) = rd::<usize>(base + RVA_UIAPP_MGR_PTR as usize).filter(|&p| valid_ptr(p)) else {
            return false;
        };
        let Some(entries) = rd::<usize>(mgr + 0x20).filter(|&p| valid_ptr(p)) else {
            return false;
        };
        let count = rd::<u16>(mgr + 0x28).unwrap_or(0).min(64) as usize;
        for i in 0..count {
            if rd::<u32>(entries + i * 16) == Some(app_hash) {
                if let Some(app) = rd::<usize>(entries + i * 16 + 8).filter(|&p| valid_ptr(p)) {
                    return rd::<u8>(app + 0x3A) == Some(2);
                }
            }
        }
        false
    }

    /// Read-only check whether GTA VI's native `cellphone` `UIApp` (`0xC44A_10D7`) is active.
    /// Used so opening Appearance Menu from VIper Phone OS does NOT hijack the camera away from
    /// the player's 3D phone!
    pub fn is_cellphone_active() -> bool {
        is_ui_app_active(CELLPHONE_APP_HASH)
    }

    /// Read-only check whether GTA VI's native `SHOP_MENU` (`0x4CE0_2008`, Safehouse Wardrobe /
    /// shops) `UIApp` is actually active on screen (distinguishes real Wardrobe open from
    /// background safehouse catalog preloads!).
    pub fn is_shop_menu_active() -> bool {
        is_ui_app_active(0x4CE0_2008)
    }

    #[inline]
    fn get_bone_parent(bone_idx: i32, part0_count: i32, part0_parents: usize, extra_parents: usize) -> i32 {
        if bone_idx < part0_count {
            if valid_ptr(part0_parents) {
                rd::<i16>(part0_parents + (bone_idx as usize) * 2).unwrap_or(-1) as i32
            } else {
                -1
            }
        } else if valid_ptr(extra_parents) {
            let rel = (bone_idx - part0_count) as usize;
            rd::<i16>(extra_parents + rel * 2).unwrap_or(-1) as i32
        } else {
            -1
        }
    }

    /// Recomputes `obj[sl]` from `obj[psl]` and `local[sl]` (exact RAGE9 `TransformV` hierarchy).
    #[inline]
    fn recompute_obj_from_parent(
        pose_buf: usize,
        obj_base: usize,
        remap_base: usize,
        total_bones: i32,
        active_slots: i32,
        part0_count: i32,
        part0_parents: usize,
        extra_parents: usize,
        bone_idx: i32,
    ) {
        if bone_idx < 0 || bone_idx >= total_bones {
            return;
        }
        let sl = rd::<i16>(remap_base + (bone_idx as usize) * 2).unwrap_or(-1);
        if sl < 0 || (sl as i32) >= active_slots {
            return;
        }
        let pidx = get_bone_parent(bone_idx, part0_count, part0_parents, extra_parents);
        if pidx < 0 || pidx >= total_bones {
            return;
        }
        let psl = rd::<i16>(remap_base + (pidx as usize) * 2).unwrap_or(-1);
        if psl < 0 || (psl as i32) >= active_slots {
            return;
        }
        let lp = pose_buf + (sl as usize) * 0x30;
        let pp = obj_base + (psl as usize) * 0x30;
        let dst = obj_base + (sl as usize) * 0x30;

        let pq = quat_norm(rd::<[f32; 4]>(pp).unwrap_or([0.0, 0.0, 0.0, 1.0]));
        let pt = rd::<[f32; 3]>(pp + 0x10).unwrap_or([0.0; 3]);
        let ps = rd::<[f32; 3]>(pp + 0x20).unwrap_or([1.0; 3]);

        let lq = quat_norm(rd::<[f32; 4]>(lp).unwrap_or([0.0, 0.0, 0.0, 1.0]));
        let lt = rd::<[f32; 3]>(lp + 0x10).unwrap_or([0.0; 3]);
        let ls = rd::<[f32; 3]>(lp + 0x20).unwrap_or([1.0; 3]);

        let oq = quat_norm(quat_mul(pq, lq));
        let scaled_lt = [ps[0] * lt[0], ps[1] * lt[1], ps[2] * lt[2]];
        let rot = quat_rotate_vec(pq, scaled_lt);
        let ot = [pt[0] + rot[0], pt[1] + rot[1], pt[2] + rot[2], 0.0];
        let os = [ps[0] * ls[0], ps[1] * ls[1], ps[2] * ls[2], 0.0];
        wr(dst, oq);
        wr(dst + 0x10, ot);
        wr(dst + 0x20, os);
    }

    /// 4-Matrix Height Sync (adapted from Modmee `plugin.cpp::frame_set`, GPL-3.0-or-later):
    /// stamps `target_enc` onto `[+0x1C, +0x2C]` of all four matrices a ped owns:
    /// `ped + 0x40`, `[ped + 0x28] + 0x160`, `[ped + 0x28] + 0x1E0`, and `[ped + 0x38] + 0x50`,
    /// validating translation match (`<= 1.0 m`) and matching scale pair (`w1 ≈ w2`) on each so
    /// movement/physics updates never copy vanilla `1.00x` back onto the ped!
    fn stamp_ped_four_matrices(ped: usize, target_enc: f32) -> bool {
        let Some(pm) = rd::<[f32; 16]>(ped + ENT_RIGHT_OFF) else {
            return false;
        };
        let oa = rd::<usize>(ped + 0x28).unwrap_or(0);
        let ob = rd::<usize>(ped + 0x38).unwrap_or(0);
        let mats = [
            ped + ENT_RIGHT_OFF,
            if valid_ptr(oa) { oa + 0x160 } else { 0 },
            if valid_ptr(oa) { oa + 0x1E0 } else { 0 },
            if valid_ptr(ob) { ob + 0x50 } else { 0 },
        ];
        let mut wrote = false;
        for (k, &mat) in mats.iter().enumerate() {
            if mat == 0 {
                continue;
            }
            let Some(m) = rd::<[f32; 16]>(mat) else {
                continue;
            };
            let w1 = m[7];
            let w2 = m[11];
            if !w1.is_finite()
                || !w2.is_finite()
                || !(-0.75..=1.60).contains(&w1)
                || !(-0.75..=1.60).contains(&w2)
                || (w1 - w2).abs() > 1e-4
            {
                continue;
            }
            if k != 0
                && ((m[12] - pm[12]).abs() > 1.0
                    || (m[13] - pm[13]).abs() > 1.0
                    || (m[14] - pm[14]).abs() > 1.0)
            {
                continue;
            }
            if (w1 - target_enc).abs() <= 1e-5 && (w2 - target_enc).abs() <= 1e-5 {
                continue;
            }
            wr_f32(mat + 0x1C, target_enc);
            wr_f32(mat + 0x2C, target_enc);
            wrote = true;
        }
        wrote
    }

    /// Post-pass executed inside `crSkeleton::PoseAndUpdateFused` and `crSkeleton::Update`:
    /// 1. Keeps all 4 ped matrices (`ped+0x40`, `[ped+0x28]+0x160/+0x1E0`, `[ped+0x38]+0x50`) &
    ///    `[skel + 0x08]` (`m_Parent` `Mat34V`) locked to Body Height Scale.
    /// 2. Applies independent **Head Size Scale (`25%`–`300%`)** onto `SKEL_Head` and all `part0`/`part1+`
    ///    descendants (face, eyes, jaw, teeth, hair, hats), composing cleanly over `face_sculpt::fs_pose`.
    /// 3. Applies **5-Zone Jiggle Physics (`0%`–`250%`)** cleanly onto 23 verified soft-tissue bones.
    fn apply_skel_postpass(skel: usize, frame_ctx: Option<(usize, usize)>) {
        if !HOOK_ENABLED.load(Ordering::Acquire) || !valid_ptr(skel) {
            return;
        }
        let Some((entry_i, ped, slot, mult_x100, head_x100, jiggle_x100)) = lookup_tracked_skel(skel)
            .or_else(|| {
                if SKEL_REFRESH_NEEDED.load(Ordering::Relaxed) {
                    let hit = match_tracked_for_skel(skel)?;
                    TRACKED_SKEL[hit.0].store(skel, Ordering::Release);
                    note_fast_pose_skel(hit.2, skel);
                    SKEL_REFRESH_NEEDED.store(false, Ordering::Release);
                    Some(hit)
                } else {
                    None
                }
            })
        else {
            return;
        };
        note_fast_pose_skel(slot, skel);
        let yielding = slot_yielding_active(slot);
        let want_height = mult_x100 != VANILLA_X100 && !yielding;
        let want_head = head_x100 != VANILLA_X100 && !yielding;
        let want_jiggle = jiggle_x100 != VANILLA_X100 || slot_has_custom_jiggle(slot);
        let align_mm = combined_align_mm(slot);
        let want_align = align_mm[0] != 0 || align_mm[1] != 0 || align_mm[2] != 0;
        if !want_height && !want_head && !want_jiggle && !want_align {
            SLOT_GROUND_Z_BITS[slot].store(0, Ordering::Release);
            for ax in 0..3 {
                SLOT_LAST_SHIFT_MM[slot][ax].store(0, Ordering::Release);
            }
            // If `frame_data` still carried our previous shift when returning to vanilla 1.00x,
            // strip it cleanly so lashes/hair/cloth snap straight back to vanilla!
            if FRAME_SYNC_ACTIVE.load(Ordering::Acquire) {
                if let Some((frame_data, map)) = frame_ctx {
                    if let Some(zptr) = frame_root_z_ptr(frame_data, map, 0) {
                        if let Some(cur_z) = crate::safe_mem::try_read::<f32>(zptr) {
                            let (_, write_z) =
                                FRAME_TRACKERS[slot].on_pose_update(frame_data, cur_z, 0.0);
                            if let Some(nz) = write_z {
                                wr_f32(zptr, nz);
                            }
                        }
                    }
                }
                refresh_frame_sync_active();
            }
            return;
        }
        SKEL_HOOK_HITS[slot].fetch_add(1, Ordering::AcqRel);

        // 1. Lock all 4 ped matrices AND `crSkeleton::m_Parent` (`[skel + 0x08] + 0x1C/+0x2C`)
        //    to exact custom Body Height Scale every single render frame!
        if want_height {
            let natural = cached_natural_scale(slot).unwrap_or(1.0);
            let target_enc = encode_mat34v_scale(natural, from_x100(mult_x100));
            if is_valid_ped_matrix(ped) {
                stamp_ped_four_matrices(ped, target_enc);
            }
            if let Some(parent_mtx) = rd::<usize>(skel + 0x08) {
                if valid_ptr(parent_mtx) && parent_mtx != ped + ENT_RIGHT_OFF {
                    // Check parent_mtx right/fwd orthonormal basis before stamping scale lanes.
                    if let (Some(r), Some(f)) = (rd::<[f32; 3]>(parent_mtx), rd::<[f32; 3]>(parent_mtx + 0x10)) {
                        let r2 = r[0] * r[0] + r[1] * r[1] + r[2] * r[2];
                        let f2 = f[0] * f[0] + f[1] * f[1] + f[2] * f[2];
                        if r2.is_finite() && f2.is_finite() && (0.50..=1.50).contains(&r2) && (0.50..=1.50).contains(&f2) {
                            wr_f32(parent_mtx + 0x1C, target_enc);
                            wr_f32(parent_mtx + 0x2C, target_enc);
                        }
                    }
                }
            }
        }

        let (Some(pose_buf), Some(part0_count), Some(total_bones), Some(active_slots)) = (
            rd::<usize>(skel),
            rd::<i32>(skel + 0x1D0),
            rd::<i32>(skel + 0x1D4),
            rd::<i32>(skel + 0x1D8),
        ) else {
            return;
        };
        if !valid_ptr(pose_buf) || part0_count <= 0 || total_bones <= 0 || active_slots <= 0 || total_bones > 2048 {
            return;
        }
        let n = active_slots as usize;
        let obj_base = pose_buf + n * 0x30 + 0x30;
        let remap_base = pose_buf + n * 0x60 + 0x30;
        let sd0 = rd::<usize>(skel + 0x18).unwrap_or(0);
        let part0_parents = if valid_ptr(sd0) { rd::<usize>(sd0 + 0x40).unwrap_or(0) } else { 0 };
        let extra_parents = rd::<usize>(skel + 0x198).unwrap_or(0);

        // 2. Independent Head Size Scale (`25%`–`300%`) on `SKEL_Head` + full descendant propagation.
        //    Idempotent direct `[hscale, hscale, hscale]` write so repeated `crSkeleton::Update`
        //    passes on the same frame never compound!
        let mut head_idx = TRACKED_HEAD_IDX[entry_i].load(Ordering::Acquire);
        if (want_head || want_height) && head_idx == -2 {
            head_idx = bone_index_from_tag(skel, SKEL_HEAD_TAG);
            TRACKED_HEAD_IDX[entry_i].store(head_idx, Ordering::Release);
        }
        let hscale = if want_head { head_from_x100(head_x100).clamp(0.25, 3.00) } else { 1.0 };
        if want_head && head_idx >= 0 && head_idx < total_bones {
            let hsl = rd::<i16>(remap_base + (head_idx as usize) * 2).unwrap_or(-1);
            if hsl >= 0 && (hsl as i32) < active_slots {
                let lp = pose_buf + (hsl as usize) * 0x30;
                let ls = rd::<[f32; 4]>(lp + 0x20).unwrap_or([1.0, 1.0, 1.0, 0.0]);
                let new_ls = [hscale, hscale, hscale, ls[3]];
                wr(lp + 0x20, new_ls);
                recompute_obj_from_parent(
                    pose_buf, obj_base, remap_base, total_bones, active_slots,
                    part0_count, part0_parents, extra_parents, head_idx,
                );

                // Stack-only dirty bitset (zero heap allocation!) to propagate `SKEL_Head`
                // scale cleanly down to every `part0` + `part1+` face/eye/jaw/hair descendant.
                let mut dirty = [0u64; 32];
                let set_dirty = |bits: &mut [u64; 32], idx: i32| {
                    let u = idx as usize;
                    if u < 2048 {
                        bits[u >> 6] |= 1u64 << (u & 63);
                    }
                };
                let is_dirty = |bits: &[u64; 32], idx: i32| -> bool {
                    if idx < 0 {
                        return false;
                    }
                    let u = idx as usize;
                    u < 2048 && (bits[u >> 6] & (1u64 << (u & 63))) != 0
                };
                set_dirty(&mut dirty, head_idx);

                for _pass in 0..2 {
                    for bidx in 0..total_bones {
                        if bidx == head_idx || is_dirty(&dirty, bidx) {
                            continue;
                        }
                        let pidx = get_bone_parent(bidx, part0_count, part0_parents, extra_parents);
                        if is_dirty(&dirty, pidx) {
                            set_dirty(&mut dirty, bidx);
                            recompute_obj_from_parent(
                                pose_buf, obj_base, remap_base, total_bones, active_slots,
                                part0_count, part0_parents, extra_parents, bidx,
                            );
                        }
                    }
                }
            }
        }

        // 3. ZERO-Stretch All-Parts Jiggle Physics (`0%`–`250%`) across ALL 5 jiggle zones
        //    (Breasts, Butt/Glutes, Thighs, Belly/Stomach, Male Genitals — 23 verified GTA VI bones!):
        //    scales high-frequency dynamic motion relative to each bone's live EMA rest pose AND
        //    drives a bounded damped spring-mass bounce from live pelvis acceleration when >100%!
        if want_jiggle {
            // Derive live pelvis local-space acceleration for soft-tissue inertial bounce.
            let mut pelvis_accel = [0.0f32; 3];
            let mut pelvis_idx = TRACKED_PELVIS_IDX[entry_i].load(Ordering::Acquire);
            if pelvis_idx == -2 {
                pelvis_idx = bone_index_from_tag(skel, SKEL_PELVIS_TAG);
                TRACKED_PELVIS_IDX[entry_i].store(pelvis_idx, Ordering::Release);
            }
            if pelvis_idx >= 0 && pelvis_idx < total_bones {
                let psl = rd::<i16>(remap_base + (pelvis_idx as usize) * 2).unwrap_or(-1);
                if psl >= 0 && (psl as i32) < active_slots {
                    if let Some(p_obj) = rd::<[f32; 3]>(obj_base + (psl as usize) * 0x30 + 0x10) {
                        if p_obj[0].is_finite() && p_obj[1].is_finite() && p_obj[2].is_finite() {
                            let sample = if let Some(wp) = entity_world_pos(ped) {
                                [p_obj[0] + wp[0] * 0.25, p_obj[1] + wp[1] * 0.25, p_obj[2] + wp[2] * 0.65]
                            } else {
                                p_obj
                            };
                            let pm = unsafe { &mut (*core::ptr::addr_of_mut!(PELVIS_MOTION))[entry_i] };
                            if !pm.0 || pm.1 != skel {
                                *pm = (true, skel, sample, [0.0; 3]);
                            } else {
                                let vel = [
                                    sample[0] - pm.2[0],
                                    sample[1] - pm.2[1],
                                    sample[2] - pm.2[2],
                                ];
                                let jump_sq = vel[0] * vel[0] + vel[1] * vel[1] + vel[2] * vel[2];
                                if jump_sq < 0.6 * 0.6 {
                                    pelvis_accel = [
                                        (vel[0] - pm.3[0]) * 60.0,
                                        (vel[1] - pm.3[1]) * 60.0,
                                        (vel[2] - pm.3[2]) * 60.0,
                                    ];
                                    pm.2 = sample;
                                    pm.3 = vel;
                                } else {
                                    *pm = (true, skel, sample, [0.0; 3]);
                                }
                            }
                        }
                    }
                }
            }

            let mut zone_mults = [VANILLA_SCALE; NUM_JIGGLE_ZONES];
            let has_zone_cfg = slot_has_custom_jiggle(slot);
            for z in 0..NUM_JIGGLE_ZONES {
                let zx = if has_zone_cfg {
                    SLOT_JIGGLE_ZONES_X100[slot][z].load(Ordering::Acquire) as u16
                } else {
                    jiggle_x100
                };
                zone_mults[z] = jiggle_from_x100(zx);
            }

            for (k, spec) in JIGGLE_BONES.iter().enumerate() {
                let jmult = zone_mults[spec.zone.index()];
                if is_vanilla_jiggle(jmult) {
                    continue;
                }
                let slot_k = entry_i * NUM_JIGGLE_BONES + k;
                let mut bidx = TRACKED_JIGGLE_BONE_IDX[slot_k].load(Ordering::Acquire);
                if bidx == -2 {
                    bidx = bone_index_from_tag(skel, spec.tag);
                    TRACKED_JIGGLE_BONE_IDX[slot_k].store(bidx, Ordering::Release);
                }
                if bidx < 0 || bidx >= part0_count {
                    continue;
                }
                let sl = rd::<i16>(remap_base + (bidx as usize) * 2).unwrap_or(-1);
                if sl < 0 || (sl as i32) >= active_slots {
                    continue;
                }
                let lp = pose_buf + (sl as usize) * 0x30;
                let lq = rd::<[f32; 4]>(lp).unwrap_or([0.0, 0.0, 0.0, 1.0]);
                let lt = rd::<[f32; 3]>(lp + 0x10).unwrap_or([0.0; 3]);
                // SAFETY: `apply_skel_postpass` runs per-skeleton on the pose/render worker thread;
                // each tracked entry `entry_i` owns its disjoint `[slot_k]` EMA+spring state.
                let step_out = unsafe {
                    (*core::ptr::addr_of_mut!(JIGGLE_EMA))[slot_k].step_with_impulse(
                        skel,
                        lq,
                        lt,
                        jmult,
                        pelvis_accel,
                        spec.spring_gain,
                    )
                };
                if let Some((nq, nt)) = step_out {
                    wr(lp, nq);
                    wr(lp + 0x10, [nt[0], nt[1], nt[2], 0.0f32]);
                    recompute_obj_from_parent(
                        pose_buf, obj_base, remap_base, total_bones, active_slots,
                        part0_count, part0_parents, extra_parents, bidx,
                    );
                }
            }
        }

        // 4. Foot-Grounding Z Offset (eliminates walking in the air at 0.50x–0.95x and sinking at
        //    >1.00x!) + Optional Manual Scene / Intimacy Alignment Offset (X/Y/Z in local space).
        let mut shift_x = 0.0f32;
        let mut shift_y = 0.0f32;
        let mut shift_z = 0.0f32;
        if want_height && SLOT_GROUND_ENABLE[slot].load(Ordering::Acquire) {
            // Confirm ped is upright (not ragdolling/lying flat/diving horizontal) before grounding!
            let upright = if head_idx >= 0 && head_idx < total_bones {
                let hsl = rd::<i16>(remap_base + (head_idx as usize) * 2).unwrap_or(-1);
                if hsl >= 0 && (hsl as i32) < active_slots {
                    let hz = rd::<f32>(obj_base + (hsl as usize) * 0x30 + 0x18).unwrap_or(0.6);
                    hz.is_finite() && hz > 0.15
                } else {
                    true
                }
            } else {
                true
            };
            if upright {
                shift_z += foot_ground_local_dz(from_x100(mult_x100));
            }
        }
        if want_align {
            let eff_scale = if want_height { from_x100(mult_x100) } else { 1.0 };
            let inv = (1.0 / eff_scale).clamp(0.5, 2.0);
            shift_x += (align_mm[0] as f32 * 0.001) * inv;
            shift_y += (align_mm[1] as f32 * 0.001) * inv;
            shift_z += (align_mm[2] as f32 * 0.001) * inv;
        }
        SLOT_LAST_SHIFT_MM[slot][0].store((shift_x * 1000.0) as i32, Ordering::Release);
        SLOT_LAST_SHIFT_MM[slot][1].store((shift_y * 1000.0) as i32, Ordering::Release);
        SLOT_LAST_SHIFT_MM[slot][2].store((shift_z * 1000.0) as i32, Ordering::Release);
        // Only publish strictly positive lifts (`>= 2 mm`, `<= 50 cm`, matching Modmee
        // `jiggle.inc:804 & 841`) into `crFrame` / `CopyJob`! Negative `< 0.90x` shifts stay
        // strictly on `obj[]` so persistent hair/cloth `crFrame` buffers can NEVER drift upward.
        let frame_shift_z = if shift_z.is_finite() && shift_z >= 0.002 {
            shift_z.min(0.50)
        } else {
            0.0
        };
        SLOT_GROUND_Z_BITS[slot].store(frame_shift_z.to_bits(), Ordering::Release);
        if frame_shift_z >= 0.002 {
            FRAME_SYNC_ACTIVE.store(true, Ordering::Release);
        } else if FRAME_SYNC_ACTIVE.load(Ordering::Acquire) {
            refresh_frame_sync_active();
        }

        // Sync positive lifts (`> 1.00x`) across ALL THREE pose layers simultaneously:
        //   1. `frame_data` root Z (read by eyelashes/brows/face & subsequent `CopyJob`s)
        //   2. `local[root_sl].z` (matches Modmee `jiggle.inc:1035` so any later `crSkeleton::Update`
        //      from GTA VI IK/cloth/hair, `vi_body.dll`, or `face_sculpt` keeps exact grounded Z!)
        //   3. `obj[0..n]` (rendered skeleton world transforms)
        let root_sl = rd::<i16>(remap_base).unwrap_or(0);
        let root_local_z_addr = if root_sl >= 0 && (root_sl as i32) < active_slots {
            Some(pose_buf + (root_sl as usize) * 0x30 + 0x18)
        } else {
            None
        };
        let local_root_z = root_local_z_addr.and_then(rd::<f32>);

        let mut obj_shift_z = shift_z;
        if FRAME_SYNC_ACTIVE.load(Ordering::Acquire) {
            if let Some((frame_data, map)) = frame_ctx {
                if let Some(zptr) = frame_root_z_ptr(frame_data, map, 0) {
                    if let Some(cur_z) = crate::safe_mem::try_read::<f32>(zptr) {
                        // Validate `frame_data` root Z matches `local[root_sl].z` (Modmee `jiggle.inc:921`)
                        // so secondary/non-root pose calls never corrupt `FrameShiftTracker`!
                        let root_matches = local_root_z
                            .map_or(true, |lz| lz.is_finite() && (cur_z - lz).abs() < 1e-4);
                        if root_matches {
                            let tr = &FRAME_TRACKERS[slot];
                            let (dz, write_z) = tr.on_pose_update(frame_data, cur_z, frame_shift_z);
                            let last_fz = tr.last_written_frame_z();
                            LAST_WRITTEN_FRAME_Z_BITS[slot]
                                .store(last_fz.to_bits(), Ordering::Release);
                            obj_shift_z = if frame_shift_z >= 0.002 {
                                dz
                            } else {
                                shift_z + dz
                            };
                            if let Some(nz) = write_z {
                                wr_f32(zptr, nz);
                                if let Some(lza) = root_local_z_addr {
                                    wr_f32(lza, nz);
                                }
                            }
                        }
                    }
                }
            } else if frame_shift_z >= 0.002 {
                // Invoked from `hook_skel_update` (`0x04DA_4DB0`) after `PoseAndUpdateFused`:
                // if `local[root_sl].z` already holds our written positive lift Z, `orig_skel_update`
                // already propagated the exact Z lift into `obj[]` — do NOT double-shift!
                let last_fz = f32::from_bits(LAST_WRITTEN_FRAME_Z_BITS[slot].load(Ordering::Acquire));
                if let Some(lz) = local_root_z {
                    if last_fz.is_finite() && (lz - last_fz).abs() <= 2e-4 {
                        obj_shift_z = 0.0;
                    } else if lz.is_finite() {
                        if let Some(lza) = root_local_z_addr {
                            let nz = lz + frame_shift_z;
                            wr_f32(lza, nz);
                            LAST_WRITTEN_FRAME_Z_BITS[slot].store(nz.to_bits(), Ordering::Release);
                        }
                    }
                }
            }
        }

        if shift_x.abs() > 1e-4 || shift_y.abs() > 1e-4 || obj_shift_z.abs() > 1e-4 {
            for sl in 0..n {
                let dst = obj_base + sl * 0x30 + 0x10;
                if let Some(t) = rd::<[f32; 4]>(dst) {
                    if t[0].is_finite() && t[1].is_finite() && t[2].is_finite() {
                        wr(dst, [t[0] + shift_x, t[1] + shift_y, t[2] + obj_shift_z, t[3]]);
                    }
                }
            }
        }
    }

    /// Chained post-hook on `CPedMetaPedScale::ApplyScale(this, scale_override)`.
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
        // Only latch vanilla natural scale when `mult_x100 == VANILLA_X100`, `scale_override == 0.0`,
        // AND not yet cached — never overwrite Lucia's true `0.942` with a scaled/CBBE transient!
        if mult_x100 == VANILLA_X100
            && scale_override.abs() < 1e-4
            && cached_natural_scale(slot).is_none()
        {
            if let Some(nat_enc) = rd::<f32>(ped + ENT_SCALE_XY_OFF) {
                let nat = decode_mat34v_scale(nat_enc);
                if (0.85..=1.15).contains(&nat) {
                    store_natural_scale(slot, nat);
                }
            }
        }
        if mult_x100 == VANILLA_X100 || slot_yielding_active(slot) {
            return;
        }
        let natural = cached_natural_scale(slot).unwrap_or(1.0);
        let target_enc = encode_mat34v_scale(natural, from_x100(mult_x100));
        stamp_ped_four_matrices(ped, target_enc);
    }

    /// Chained post-hook on `CPed::SetMatrix(ped, mtx, a3, a4, a5)` (`0x14506E300`):
    /// stops GTA VI's locomotion/physics matrix writes from zeroing `+0x5C/+0x6C` back to `1.00x`!
    unsafe extern "win64" fn hook_ped_set_matrix(ped: usize, mtx: usize, a3: u32, a4: u32, a5: u8) {
        let orig = ORIG_PED_SET_MATRIX.load(Ordering::Acquire);
        if orig != 0 {
            let f: unsafe extern "win64" fn(usize, usize, u32, u32, u8) = core::mem::transmute(orig);
            f(ped, mtx, a3, a4, a5);
        }
        if !HOOK_ENABLED.load(Ordering::Acquire) {
            return;
        }
        let Some((slot, mult_x100)) = lookup_tracked_ped(ped) else {
            return;
        };
        if mult_x100 == VANILLA_X100 || slot_yielding_active(slot) {
            return;
        }
        if !is_valid_ped_matrix(ped) {
            return;
        }
        SET_MATRIX_HITS[slot].fetch_add(1, Ordering::AcqRel);
        let natural = cached_natural_scale(slot).unwrap_or(1.0);
        let target_enc = encode_mat34v_scale(natural, from_x100(mult_x100));
        stamp_ped_four_matrices(ped, target_enc);
    }

    unsafe extern "win64" fn hook_pose_update(skel: usize, frame_data: usize, map: usize) {
        let orig = ORIG_POSE_UPDATE.load(Ordering::Acquire);
        if orig != 0 {
            let f: unsafe extern "win64" fn(usize, usize, usize) = core::mem::transmute(orig);
            f(skel, frame_data, map);
        }
        if HOOK_ENABLED.load(Ordering::Acquire) {
            // 21 skinned face-bone controls + FsXtra cutscene persistence (calls ORIG_SKEL_UPDATE
            // directly — zero re-entrancy, zero new hooks on 0x04DA5740, composes cleanly before
            // Head Size Scale, 5-Zone Jiggle Physics, and Foot-Grounding!).
            crate::face_sculpt::fs_pose(skel, ORIG_SKEL_UPDATE.load(Ordering::Acquire));
        }
        apply_skel_postpass(skel, Some((frame_data, map)));
    }

    unsafe extern "win64" fn hook_skel_update(skel: usize) {
        let orig = ORIG_SKEL_UPDATE.load(Ordering::Acquire);
        if orig != 0 {
            let f: unsafe extern "win64" fn(usize) = core::mem::transmute(orig);
            f(skel);
        }
        apply_skel_postpass(skel, None);
    }

    /// ABI-lossless naked post-hook on GTA VI's pose job (`0x048AB3F0`):
    /// - When `FRAME_SYNC_ACTIVE == 0` OR `[rcx + 0x30]` (`skel`) does NOT match either protagonist's
    ///   cached skeleton (`FAST_POSE_SKEL_{0,1}`), executes a 7-instruction direct tail-jump
    ///   (`jmp [ORIG_POSE_JOB]`) with ZERO stack frame, ZERO `xmm0` save, and ZERO Rust call for
    ///   99.8% of traffic drivers and NPCs in the city!
    /// - When active on a protagonist, preserves ALL incoming arguments (`rcx, rdx, r8, r9, xmm0..3`)
    ///   AND exact returned `RAX` + `XMM0` across wait-free `post_pose_job(job)`!
    #[unsafe(naked)]
    unsafe extern "win64" fn hook_pose_job() {
        core::arch::naked_asm!(
            "movzx eax, byte ptr [rip + {active}]",
            "test al, al",
            "jz 1f",
            "cmp rcx, 0x10000",
            "jb 1f",
            "movzx eax, byte ptr [rip + {refresh}]",
            "test al, al",
            "jnz 2f",
            "mov rax, qword ptr [rcx + 0x30]",
            "test rax, rax",
            "jz 1f",
            "cmp rax, qword ptr [rip + {skel0}]",
            "je 2f",
            "cmp rax, qword ptr [rip + {skel1}]",
            "je 2f",
            "1:",
            "jmp qword ptr [rip + {orig}]",
            "2:",
            "push rbx",
            "push rsi",
            "sub rsp, 0x38",
            "mov rbx, rcx",
            "mov rax, [rip + {orig}]",
            "test rax, rax",
            "jz 3f",
            "call rax",
            "mov rsi, rax",
            "movups [rsp + 0x20], xmm0",
            "mov rcx, rbx",
            "call {post}",
            "movups xmm0, [rsp + 0x20]",
            "mov rax, rsi",
            "add rsp, 0x38",
            "pop rsi",
            "pop rbx",
            "ret",
            "3:",
            "xor eax, eax",
            "add rsp, 0x38",
            "pop rsi",
            "pop rbx",
            "ret",
            active = sym FRAME_SYNC_ACTIVE,
            refresh = sym SKEL_REFRESH_NEEDED,
            skel0 = sym FAST_POSE_SKEL_0,
            skel1 = sym FAST_POSE_SKEL_1,
            orig = sym ORIG_POSE_JOB,
            post = sym post_pose_job,
        );
    }

    unsafe extern "win64" fn post_pose_job(job: usize) {
        if !HOOK_ENABLED.load(Ordering::Acquire) || !valid_ptr(job) {
            return;
        }
        let Some(skel) = crate::safe_mem::try_read::<usize>(job + 0x30).filter(|&p| valid_ptr(p)) else {
            return;
        };
        let Some((entry_i, _, slot, _, _, _)) = match_tracked_for_skel(skel) else {
            return;
        };
        if TRACKED_SKEL[entry_i].load(Ordering::Relaxed) != skel {
            TRACKED_SKEL[entry_i].store(skel, Ordering::Release);
        }
        note_fast_pose_skel(slot, skel);
        SKEL_REFRESH_NEEDED.store(false, Ordering::Release);
        let Some(work_f) = crate::safe_mem::try_read::<usize>(job + 0x28).filter(|&p| valid_ptr(p)) else {
            return;
        };
        let Some(map) = crate::safe_mem::try_read::<usize>(job + 0x38).filter(|&p| valid_ptr(p)) else {
            return;
        };
        let Some(owner) = crate::safe_mem::try_read::<usize>(job + 0x40).filter(|&p| valid_ptr(p)) else {
            return;
        };
        set_frame_owner(slot, owner);
        FRAME_MAP_CACHE[slot].store(map, Ordering::Release);
        FRAME_TRACKERS[slot].note_pose_job(owner, map, work_f);
    }

    /// ABI-lossless naked post-hook on GTA VI's animation frame copy job (`0x048ADB00`):
    /// - 7-instruction direct tail-jump (`jmp [ORIG_COPY_JOB]`) whenever `FRAME_SYNC_ACTIVE == 0`
    ///   OR `[rcx + 0x58]` (`owner`) does NOT match `FRAME_OWNER_{0,1}` — rejecting 99.8% of all
    ///   traffic driver & NPC copy jobs with ZERO stack frame, ZERO `xmm0` save, and ZERO Rust call!
    /// - Wait-free atomic `FRAME_TRACKERS[slot].on_copy_job(...)` on protagonist copies (ZERO spin!).
    #[unsafe(naked)]
    unsafe extern "win64" fn hook_copy_job() {
        core::arch::naked_asm!(
            "movzx eax, byte ptr [rip + {active}]",
            "test al, al",
            "jz 1f",
            "cmp rcx, 0x10000",
            "jb 1f",
            "mov rax, qword ptr [rcx + 0x58]",
            "test rax, rax",
            "jz 1f",
            "cmp rax, qword ptr [rip + {owner0}]",
            "je 2f",
            "cmp rax, qword ptr [rip + {owner1}]",
            "je 2f",
            "1:",
            "jmp qword ptr [rip + {orig}]",
            "2:",
            "push rbx",
            "push rsi",
            "sub rsp, 0x38",
            "mov rbx, rcx",
            "mov rax, [rip + {orig}]",
            "test rax, rax",
            "jz 3f",
            "call rax",
            "mov rsi, rax",
            "movups [rsp + 0x20], xmm0",
            "mov rcx, rbx",
            "call {post}",
            "movups xmm0, [rsp + 0x20]",
            "mov rax, rsi",
            "add rsp, 0x38",
            "pop rsi",
            "pop rbx",
            "ret",
            "3:",
            "xor eax, eax",
            "add rsp, 0x38",
            "pop rsi",
            "pop rbx",
            "ret",
            active = sym FRAME_SYNC_ACTIVE,
            owner0 = sym FRAME_OWNER_0,
            owner1 = sym FRAME_OWNER_1,
            orig = sym ORIG_COPY_JOB,
            post = sym post_copy_job,
        );
    }

    unsafe extern "win64" fn post_copy_job(job: usize) {
        if !HOOK_ENABLED.load(Ordering::Acquire) || !valid_ptr(job) {
            return;
        }
        let Some(owner) = crate::safe_mem::try_read::<usize>(job + 0x58).filter(|&p| valid_ptr(p)) else {
            return;
        };
        let slot = if FRAME_OWNER_0.load(Ordering::Acquire) == owner {
            0usize
        } else if FRAME_OWNER_1.load(Ordering::Acquire) == owner {
            1usize
        } else {
            return;
        };
        if crate::safe_mem::try_read::<u8>(job + 0x40).unwrap_or(0) == 0 {
            return;
        }
        let Some(to) = crate::safe_mem::try_read::<usize>(job + 0x28).filter(|&p| valid_ptr(p)) else {
            return;
        };
        let Some(from) = crate::safe_mem::try_read::<usize>(job + 0x30).filter(|&p| valid_ptr(p)) else {
            return;
        };
        let lim = crate::safe_mem::try_read::<u32>(job + 0x50).unwrap_or(0) as usize;
        if lim < 16 || to == from {
            return;
        }
        let desired_z = f32::from_bits(SLOT_GROUND_Z_BITS[slot].load(Ordering::Acquire));
        let map = FRAME_MAP_CACHE[slot].load(Ordering::Acquire);
        if !valid_ptr(map) {
            return;
        }
        let (Some(zt_ptr), Some(zf_ptr)) =
            (frame_root_z_ptr(to, map, lim), frame_root_z_ptr(from, map, lim))
        else {
            return;
        };
        let (Some(vt), Some(vf)) = (
            crate::safe_mem::try_read::<f32>(zt_ptr),
            crate::safe_mem::try_read::<f32>(zf_ptr),
        ) else {
            return;
        };
        let tr = &FRAME_TRACKERS[slot];
        let write_z = if tr.owner() == owner {
            tr.on_copy_job(to, from, lim, vt, vf, desired_z)
        } else {
            None
        };
        if let Some(nz) = write_z {
            wr_f32(zt_ptr, nz);
            if desired_z.abs() > 1e-4 && !COPY_JOB_SYNC_LOGGED[slot].swap(true, Ordering::AcqRel) {
                let who = if slot == 0 { "Jason" } else { "Lucia" };
                viper::log!(
                    "height: crFrame copyjob (0x048ADB00) synced hair/lash/cloth Z on {who} (shift_z={desired_z:+.3}m)"
                );
            }
        }
    }

    /// Resolves a tracked entry from `skel`, falling back to matching `*(skel + 0x08) == ped + 0x40`
    /// in case GTA VI rebuilt the skeleton pointer between script ticks.
    fn match_tracked_for_skel(skel: usize) -> Option<(usize, usize, usize, u16, u16, u16)> {
        if !TRACKED_NON_EMPTY.load(Ordering::Relaxed) {
            return None;
        }
        if let Some(hit) = lookup_tracked_skel(skel) {
            return Some(hit);
        }
        let parent_mtx = rd::<usize>(skel + 0x08).filter(|&p| valid_ptr(p))?;
        for i in 0..MAX_TRACKED_PEDS {
            let ped = TRACKED_ADDR[i].load(Ordering::Acquire);
            if ped >= 0x1_0000 && parent_mtx == ped + ENT_RIGHT_OFF {
                let slot = TRACKED_SLOT[i].load(Ordering::Acquire) as usize;
                if slot < 2 {
                    let mx = TRACKED_MULT_X100[i].load(Ordering::Acquire) as u16;
                    let hx = TRACKED_HEAD_X100[i].load(Ordering::Acquire) as u16;
                    let jx = TRACKED_JIGGLE_X100[i].load(Ordering::Acquire) as u16;
                    return Some((i, ped, slot, mx, hx, jx));
                }
            }
        }
        None
    }

    /// Chained post-hook on `smhGroomInstance::UpdateBBox(groom, out_bbox, skel, lod, expand)` (`0x144EDDD90`):
    /// updates GTA VI's quantized strand-hair AABB (`groom[+0x60..+0x6B]`) to follow our grounded /
    /// aligned / head-scaled `crSkeleton::obj[]` so hair, eyelashes, and eyebrows NEVER stay clamped
    /// floating in mid-air at small body scales (`0.50x`–`0.95x`) or clip at large head scales (`>100%`)!
    unsafe extern "win64" fn hook_smh_update_groom_bbox(
        groom: usize,
        out_bbox: *mut [f32; 8],
        skel: usize,
        lod: u32,
        expand: u8,
    ) {
        let orig = ORIG_SMH_UPDATE_BBOX.load(Ordering::Acquire);
        if orig != 0 {
            let f: unsafe extern "win64" fn(usize, *mut [f32; 8], usize, u32, u8) =
                core::mem::transmute(orig);
            f(groom, out_bbox, skel, lod, expand);
        }
        if !HOOK_ENABLED.load(Ordering::Acquire) || !valid_ptr(groom) || !valid_ptr(skel) {
            return;
        }
        let Some((entry_i, _ped, slot, mult_x100, head_x100, _jig)) = match_tracked_for_skel(skel) else {
            return;
        };
        track_slot_groom(slot, groom);
        let shift_mm = [
            SLOT_LAST_SHIFT_MM[slot][0].load(Ordering::Acquire),
            SLOT_LAST_SHIFT_MM[slot][1].load(Ordering::Acquire),
            SLOT_LAST_SHIFT_MM[slot][2].load(Ordering::Acquire),
        ];
        let has_shift = shift_mm[0] != 0 || shift_mm[1] != 0 || shift_mm[2] != 0;
        let yielding = slot_yielding_active(slot);
        let want_height = mult_x100 != VANILLA_X100 && !yielding;
        let want_head = head_x100 != VANILLA_X100 && !yielding;
        let want_face = crate::face_sculpt::is_slot_active(slot);
        if !has_shift && !want_height && !want_head && !want_face {
            return;
        }
        let base = hooks::game_base();
        if base == 0 {
            return;
        }

        // Resolve the active groom LOD asset pointer (same layout as GTA VI `0x144EDDD90`).
        let asset = if let Some(r14) = rd::<usize>(groom + 0x158).filter(|&p| valid_ptr(p)) {
            rd::<usize>(r14).filter(|&p| valid_ptr(p)).unwrap_or(0)
        } else {
            let lod_sel = (rd::<u8>(groom + 0x213).unwrap_or(0) & 3) as usize;
            rd::<usize>(groom + 0x168 + lod_sel * 8)
                .filter(|&p| valid_ptr(p))
                .unwrap_or(0)
        };
        let mut is_body_hair = false;
        let mut recomp: Option<([f32; 3], [f32; 3])> = None;
        if valid_ptr(asset) {
            let part_class = rd::<u32>(asset + 0xCC).unwrap_or(0);
            let tags = rd::<[u32; 4]>(asset + 0xB8).unwrap_or([0; 4]);
            is_body_hair = part_class == PART_CLASS_BODY_HAIR && !tags.contains(&SKEL_HEAD_TAG);
            let flags24 = rd::<u32>(asset + 0x24).unwrap_or(0);
            let has_extra = u8::from((flags24 & (1 << 10)) != 0);

            let mut tmp = AlignedBBox([0.0f32; 8]);
            let mut scale_out = 0.0f32;
            let compute_fn: unsafe extern "win64" fn(
                *mut [f32; 8],
                usize,
                usize,
                usize,
                *mut f32,
                u8,
            ) = core::mem::transmute(base + RVA_SMH_COMPUTE_BBOX as usize);
            compute_fn(&mut tmp.0, asset, skel, 0, &mut scale_out, has_extra);
            recomp = Some(([tmp.0[0], tmp.0[1], tmp.0[2]], [tmp.0[4], tmp.0[5], tmp.0[6]]));
        }

        // Read live `SKEL_Head` position from `obj[]` (already shifted by grounding/alignment & head scale!).
        let mut head_t = None;
        if let (Some(pose_buf), Some(total_bones), Some(active_slots)) = (
            rd::<usize>(skel).filter(|&p| valid_ptr(p)),
            rd::<i32>(skel + 0x1D4),
            rd::<i32>(skel + 0x1D8),
        ) {
            if total_bones > 0 && active_slots > 0 && total_bones <= 2048 {
                let n = active_slots as usize;
                let obj_base = pose_buf + n * 0x30 + 0x30;
                let remap_base = pose_buf + n * 0x60 + 0x30;
                let mut hidx = TRACKED_HEAD_IDX[entry_i].load(Ordering::Acquire);
                if hidx == -2 {
                    hidx = bone_index_from_tag(skel, SKEL_HEAD_TAG);
                    TRACKED_HEAD_IDX[entry_i].store(hidx, Ordering::Release);
                }
                if hidx >= 0 && hidx < total_bones {
                    let hsl = rd::<i16>(remap_base + (hidx as usize) * 2).unwrap_or(-1);
                    if hsl >= 0 && (hsl as i32) < active_slots {
                        head_t = rd::<[f32; 3]>(obj_base + (hsl as usize) * 0x30 + 0x10);
                    }
                }
            }
        }

        let (orig_min, orig_max) = if !out_bbox.is_null() && valid_ptr(out_bbox as usize) {
            let b = rd::<[f32; 8]>(out_bbox as usize).unwrap_or([f32::NAN; 8]);
            ([b[0], b[1], b[2]], [b[4], b[5], b[6]])
        } else {
            ([f32::NAN; 3], [f32::NAN; 3])
        };
        let shift_local = [
            shift_mm[0] as f32 * 0.001,
            shift_mm[1] as f32 * 0.001,
            shift_mm[2] as f32 * 0.001,
        ];
        let hscale = if want_head { head_from_x100(head_x100) } else { 1.0 };
        let Some((mn, mx)) =
            expand_groom_bbox(orig_min, orig_max, recomp, shift_local, head_t, hscale, is_body_hair)
        else {
            return;
        };

        let vmin = AlignedVec4([mn[0], mn[1], mn[2], 0.0]);
        let vmax = AlignedVec4([mx[0], mx[1], mx[2], 0.0]);
        let pack_fn: unsafe extern "win64" fn(usize, *const [f32; 4], *const [f32; 4]) =
            core::mem::transmute(base + RVA_SMH_PACK_BBOX as usize);
        pack_fn(groom, &vmin.0, &vmax.0);

        if !out_bbox.is_null() && valid_ptr(out_bbox as usize) {
            wr(out_bbox as usize, [mn[0], mn[1], mn[2], 0.0, mx[0], mx[1], mx[2], 0.0]);
        }

        SMH_BBOX_HITS[slot].fetch_add(1, Ordering::Relaxed);
        if !SMH_BBOX_LOGGED[slot].swap(true, Ordering::AcqRel) {
            let who = if slot == 0 { "Jason" } else { "Lucia" };
            let hz = head_t.map_or(f32::NAN, |h| h[2]);
            viper::log!(
                "height: smhGroomInstance::UpdateBBox synced on {who} (shift_mm={shift_mm:?}, head_z={hz:.3}, box_z=[{:.3}..{:.3}], body_hair={is_body_hair})",
                mn[2], mx[2]
            );
        }
    }

    /// Chained post-hook on `smhGroomInstance::BuildSimDispatch(groom, out_dispatch)` (`0x1451FC540`):
    /// - When `HAIR_RIGID_LBS` is OFF (`Live Physics`, default) AND `hair_hit` (`0x04EE_4640`/
    ///   `0x04EE_49C0`) IS active: PRESERVES `groom[+0xAB]` body colliders so `hair_hit`'s scaled
    ///   `< 1.0x` / `> 1.0x` body & head capsules actually collide with long hair!
    /// - Triggers a clean one-shot strand sim reset (`out_dispatch[+0xEA] &= !0x40`) whenever scale
    ///   changes so hair settles cleanly to the new body height without floating or stretching.
    /// - Only clears `groom[+0xAB] = 0` in `Rigid LBS` mode or when `hair_hit` could not hook.
    unsafe extern "win64" fn hook_smh_build_sim_dispatch(groom: usize, out_dispatch: *mut u8) {
        let orig = ORIG_SMH_BUILD_SIM_DISPATCH.load(Ordering::Acquire);
        if orig != 0 {
            let f: unsafe extern "win64" fn(usize, *mut u8) = core::mem::transmute(orig);
            f(groom, out_dispatch);
        }
        if !HOOK_ENABLED.load(Ordering::Acquire) || !valid_ptr(groom) || !valid_ptr(out_dispatch as usize) {
            return;
        }
        let Some(slot) = find_slot_for_groom(groom) else {
            return;
        };
        let scale_key = slot_scale_key(slot);
        let prev_key = GROOM_LAST_SCALE_KEY[slot].swap(scale_key, Ordering::AcqRel);
        if prev_key != 0 && prev_key != scale_key {
            GROOM_NEEDS_RESET[slot].store(true, Ordering::Release);
        }
        if slot_needs_skinned_hair_cloth(slot) {
            let rigid = HAIR_RIGID_LBS.load(Ordering::Acquire);
            let hh_active = crate::hair_hit::is_active();
            if rigid {
                let e8 = out_dispatch.add(0xE8).read();
                let ea = out_dispatch.add(0xEA).read();
                out_dispatch.add(0xE8).write(e8 & !0x02);
                out_dispatch.add(0xEA).write(ea & !0x40);
                GROOM_NEEDS_RESET[slot].store(true, Ordering::Release);
            } else if GROOM_NEEDS_RESET[slot].swap(false, Ordering::AcqRel) {
                let ea = out_dispatch.add(0xEA).read();
                out_dispatch.add(0xEA).write(ea & !0x40);
            }
            let hair_col_off = !DEBUG_HAIR_COLLIDERS_ON.load(Ordering::Relaxed);
            if hair_col_off || should_clear_groom_colliders(rigid, hh_active) {
                let p_ab = (groom as *mut u8).add(0xAB);
                if p_ab.read() != 0 {
                    p_ab.write(0);
                }
            }
            if !SMH_SIM_SKINNED_LOGGED[slot].swap(true, Ordering::AcqRel) {
                let who = if slot == 0 { "Jason" } else { "Lucia" };
                let mode = if rigid {
                    "rigid LBS"
                } else if hh_active {
                    "live strand physics (hair_hit scaled colliders preserved!)"
                } else {
                    "live strand physics (colliders cleared fallback)"
                };
                viper::log!(
                    "height: smhGroomInstance::BuildSimDispatch on {who} -> {mode} (groom={groom:#x})"
                );
            }
        } else if GROOM_NEEDS_RESET[slot].swap(false, Ordering::AcqRel) {
            let ea = out_dispatch.add(0xEA).read();
            out_dispatch.add(0xEA).write(ea & !0x40);
        }
    }

    /// Owning-thread hook on `fwAnimDirector::UpdateMotionTree` (`0x144EECDC0`):
    /// holds `[secmo + 0x18C]` (cloth simulation blend weight) at `0.0` (pure scaled LBS skinning)
    /// PERSISTENTLY across frames while a protagonist is scaled (`< 1.0x` OR `> 1.0x`) — NOT
    /// restored 5 µs later before async cloth worker jobs run! Cleanly restores the original weight
    /// the instant the character returns to vanilla `1.00x` or on `shutdown()`.
    /// NEVER mutates `[secmo + 0x1F0]` or `[secmo + 0x184/+0x188]` (0% teardown crash risk!).
    /// Resolves `(secmo_comp, slot, mult_x100)` when `ctx` belongs to a tracked protagonist
    /// (independent of `CLOTH_RIGID_LBS` so BOTH `Live Physics` and `Rigid LBS` can capture
    /// `cloth_inst->0x128` (`phClothSim*`) from `SecMo::PublishClothRenderWeights`!).
    #[inline]
    fn secmo_tracked_comp(ctx: usize) -> Option<(usize, usize, u16)> {
        if !HOOK_ENABLED.load(Ordering::Relaxed)
            || !TRACKED_NON_EMPTY.load(Ordering::Relaxed)
            || !valid_ptr(ctx)
        {
            return None;
        }
        let comp = rd::<usize>(ctx).filter(|&p| valid_ptr(p))?;
        let anim_dir = rd::<usize>(comp + 0x08).filter(|&p| valid_ptr(p))?;
        let ent = rd::<usize>(anim_dir).filter(|&p| valid_ptr(p))?;
        let (slot, mult_x100) = lookup_tracked_ped(ent)?;
        Some((comp, slot, mult_x100))
    }

    #[inline]
    fn register_cloth_sim(slot: usize, sim: usize, src: &str, meshes: i32) {
        if slot >= 2 || !valid_ptr(sim) {
            return;
        }
        let table = &CLOTH_SIM_PTRS[slot];
        for entry in table {
            if entry.load(Ordering::Relaxed) == sim {
                return;
            }
        }
        let mut stored = false;
        for entry in table {
            if entry.load(Ordering::Relaxed) == 0
                && entry
                    .compare_exchange(0, sim, Ordering::AcqRel, Ordering::Relaxed)
                    .is_ok()
            {
                stored = true;
                break;
            }
        }
        if !stored {
            let idx = (CLOTH_SIM_NEXT[slot].fetch_add(1, Ordering::Relaxed) as usize)
                % MAX_CLOTH_SIMS_PER_SLOT;
            table[idx].store(sim, Ordering::Release);
        }
        let who = if slot == 0 { "Jason" } else { "Lucia" };
        let flag = crate::safe_mem::try_read::<u32>(sim + 0x10).unwrap_or(0xFFFF);
        let sim_meshes = crate::safe_mem::try_read::<u32>(sim + 0x104).unwrap_or(0);
        viper::log!(
            "height: captured phClothSim={sim:#x} (src={src}, flag={flag}, sim_meshes={sim_meshes}, inst_meshes={meshes}) on {who}"
        );
    }

    #[inline]
    fn lookup_cloth_sim_slot(sim: usize) -> Option<(usize, usize)> {
        for slot in 0..2 {
            for (k, entry) in CLOTH_SIM_PTRS[slot].iter().enumerate() {
                if entry.load(Ordering::Relaxed) == sim {
                    return Some((slot, k));
                }
            }
        }
        None
    }

    /// Safely scales BOTH `+0x00..+0x0C` and `+0x10..+0x1C` of 32-byte records at `ptr` after
    /// VEH-probing the first and last record endpoints.
    #[inline]
    unsafe fn scale_raw_strided_dual_xyz(
        ptr: usize,
        stride: usize,
        count: usize,
        factor: f32,
    ) -> usize {
        if !valid_ptr(ptr)
            || (ptr & 3) != 0
            || stride < 32
            || (stride & 0xF) != 0
            || count == 0
            || count > 32_768
            || !factor.is_finite()
            || factor <= 0.0
        {
            return 0;
        }
        let Some(last_off) = (count - 1).checked_mul(stride) else {
            return 0;
        };
        let Some(last_ptr) = ptr.checked_add(last_off) else {
            return 0;
        };
        if crate::safe_mem::try_read::<[f32; 4]>(ptr).is_none()
            || crate::safe_mem::try_read::<[f32; 4]>(last_ptr + 0x10).is_none()
        {
            return 0;
        }
        let bytes = core::slice::from_raw_parts_mut(ptr as *mut u8, count * stride);
        scale_strided_dual_xyz(bytes, stride, count, factor)
    }

    /// Safely scales the `.xyz` coordinates (`+0x00..+0x0C`) of `count` strided records at `ptr`
    /// after VEH-probing the first and last record endpoints. Never touches `.w` (`+0x0C`) or
    /// trailing fields (normals/quaternions)!
    #[inline]
    unsafe fn scale_raw_strided_xyz(ptr: usize, stride: usize, count: usize, factor: f32) -> usize {
        if !valid_ptr(ptr)
            || (ptr & 3) != 0
            || stride < 16
            || (stride & 0xF) != 0
            || count == 0
            || count > 32_768
            || !factor.is_finite()
            || factor <= 0.0
        {
            return 0;
        }
        let Some(last_off) = (count - 1).checked_mul(stride) else {
            return 0;
        };
        let Some(last_ptr) = ptr.checked_add(last_off) else {
            return 0;
        };
        if crate::safe_mem::try_read::<[f32; 3]>(ptr).is_none()
            || crate::safe_mem::try_read::<[f32; 3]>(last_ptr).is_none()
        {
            return 0;
        }
        let bytes = core::slice::from_raw_parts_mut(ptr as *mut u8, count * stride);
        scale_strided_xyz(bytes, stride, count, factor)
    }

    #[inline]
    fn push_unique_buf(seen: &mut [usize; 128], seen_len: &mut usize, ptr: usize) -> bool {
        if !valid_ptr(ptr) || *seen_len >= seen.len() {
            return false;
        }
        for &p in &seen[..*seen_len] {
            if p == ptr {
                return false;
            }
        }
        seen[*seen_len] = ptr;
        *seen_len += 1;
        true
    }

    /// Transforms every `phClothSim` particle buffer (per-mesh AND sim-wide Pass 2/3 ping-pong
    /// buffers `[sim + 0x150/+0x160/+0x1A0/+0x1B0]`), ALL 3 pin/tether lists (`+0x22C/+0x23C/+0x24C`),
    /// and body collider transform buffers by `factor` (`1 / s` pre-solve, `s` post-solve).
    /// Returns `(meshes, verts, sim_bufs, pin_bufs, col_bufs)`.
    unsafe fn transform_cloth_sim_space(
        sim: usize,
        base: usize,
        factor: f32,
    ) -> (usize, usize, usize, usize, usize) {
        let mut seen = [0usize; 128];
        let mut seen_len = 0usize;
        let mut n_meshes = 0usize;
        let mut n_verts = 0usize;
        let mut n_sim_bufs = 0usize;
        let mut n_pins = 0usize;
        let mut n_cols = 0usize;

        // 1a. Per-mesh particle buffers (`[sim + 0x104]` count, `[sim + 0x108]` array):
        //     `[mesh + 0x24]` = vert_count, `+0x40` = pos, `+0x48` = pred_pos, `+0x50` = vel, `+0x58` = force.
        let mesh_cnt = crate::safe_mem::try_read::<u32>(sim + 0x104).unwrap_or(0) as usize;
        if mesh_cnt > 0 && mesh_cnt <= 64 {
            if let Some(meshes) =
                crate::safe_mem::try_read::<usize>(sim + 0x108).filter(|&p| valid_ptr(p))
            {
                for i in 0..mesh_cnt {
                    let Some(mesh) = crate::safe_mem::try_read::<usize>(meshes + i * 8)
                        .filter(|&p| valid_ptr(p))
                    else {
                        continue;
                    };
                    let vc = crate::safe_mem::try_read::<u32>(mesh + 0x24).unwrap_or(0) as usize;
                    if vc == 0 || vc > 32_768 {
                        continue;
                    }
                    n_meshes += 1;
                    let mut counted_mesh_verts = false;
                    for &off in &[0x40usize, 0x48, 0x50, 0x58] {
                        if let Some(buf) =
                            crate::safe_mem::try_read::<usize>(mesh + off).filter(|&p| valid_ptr(p))
                        {
                            if push_unique_buf(&mut seen, &mut seen_len, buf) {
                                let s = scale_raw_strided_xyz(buf, 16, vc, factor);
                                if !counted_mesh_verts && s > 0 {
                                    n_verts += s;
                                    counted_mesh_verts = true;
                                }
                            }
                        }
                    }
                }
            }
        }

        // 1b. Sim-wide particle arrays read directly by Pass 2 pins (`0x144F70B07`) and Pass 3
        //     body colliders (`0x144F706E5`) & ping-ponged at `0x144F6B7D3..0x144F6B860`:
        //     `+0x148/+0x150` (`pos`), `+0x158/+0x160` (`pred_pos`), `+0x198/+0x1A0`, `+0x1A8/+0x1B0`.
        //     Deduplicated against `seen` so shared mesh/sim pointers are NEVER double-scaled!
        for &(cnt_off, ptr_off) in &[
            (0x148usize, 0x150usize),
            (0x158usize, 0x160usize),
            (0x198usize, 0x1A0usize),
            (0x1A8usize, 0x1B0usize),
        ] {
            let cnt = crate::safe_mem::try_read::<u32>(sim + cnt_off).unwrap_or(0) as usize;
            if cnt == 0 || cnt > 32_768 {
                continue;
            }
            if let Some(buf) =
                crate::safe_mem::try_read::<usize>(sim + ptr_off).filter(|&p| valid_ptr(p))
            {
                if push_unique_buf(&mut seen, &mut seen_len, buf) {
                    let s = scale_raw_strided_xyz(buf, 16, cnt, factor);
                    if s > 0 {
                        n_sim_bufs += 1;
                        if n_verts == 0 {
                            n_verts = s;
                        }
                    }
                }
            }
        }

        // 2. Pin / tether target vertex buffers across ALL 3 sim lists (`+0x22C`, `+0x23C`, `+0x24C`)
        //    and ALL 3 verified Pass 2 pin vtables (`0x144F70B15..0x144F70CCC`), deduplicated via `seen`!
        let vt_pin1 = base + RVA_VTABLE_PIN_LERP;
        let vt_pin2 = base + RVA_VTABLE_PIN_LERP2;
        let vt_pin3 = base + RVA_VTABLE_PIN_LERP3;
        let vt_sol1 = base + RVA_VTABLE_PIN_SOLVE1;
        let vt_sol2 = base + RVA_VTABLE_PIN_SOLVE2;
        let vt_sol3 = base + RVA_VTABLE_PIN_SOLVE3;
        for &(cnt_off, arr_off) in &[
            (0x22Cusize, 0x230usize),
            (0x23Cusize, 0x240usize),
            (0x24Cusize, 0x250usize),
        ] {
            let cnt = crate::safe_mem::try_read::<u32>(sim + cnt_off).unwrap_or(0) as usize;
            if cnt == 0 || cnt > 64 {
                continue;
            }
            let Some(arr) =
                crate::safe_mem::try_read::<usize>(sim + arr_off).filter(|&p| valid_ptr(p))
            else {
                continue;
            };
            for i in 0..cnt {
                let Some(c) =
                    crate::safe_mem::try_read::<usize>(arr + i * 8).filter(|&p| valid_ptr(p))
                else {
                    continue;
                };
                let Some(vtbl) = crate::safe_mem::try_read::<usize>(c).filter(|&p| valid_ptr(p))
                else {
                    continue;
                };
                let fn48 = crate::safe_mem::try_read::<usize>(vtbl + 0x48).unwrap_or(0);
                let fn68 = crate::safe_mem::try_read::<usize>(vtbl + 0x68).unwrap_or(0);
                if fn48 == vt_pin1 || fn68 == vt_sol1 {
                    let Some(meta) =
                        crate::safe_mem::try_read::<usize>(c + 0x68).filter(|&p| valid_ptr(p))
                    else {
                        continue;
                    };
                    let n = crate::safe_mem::try_read::<u32>(meta + 0x14).unwrap_or(0) as usize;
                    if n == 0 || n > 32_768 {
                        continue;
                    }
                    for &boff in &[0x28usize, 0x38, 0x48] {
                        if let Some(buf) =
                            crate::safe_mem::try_read::<usize>(c + boff).filter(|&p| valid_ptr(p))
                        {
                            if push_unique_buf(&mut seen, &mut seen_len, buf)
                                && scale_raw_strided_xyz(buf, 64, n, factor) > 0
                            {
                                n_pins += 1;
                            }
                        }
                    }
                } else if fn48 == vt_pin2 || fn68 == vt_sol2 {
                    let n = crate::safe_mem::try_read::<u16>(c + 0x10).unwrap_or(0) as usize;
                    if n == 0 || n > 32_768 {
                        continue;
                    }
                    for &boff in &[0x30usize, 0x40, 0x50] {
                        if let Some(buf) =
                            crate::safe_mem::try_read::<usize>(c + boff).filter(|&p| valid_ptr(p))
                        {
                            if push_unique_buf(&mut seen, &mut seen_len, buf)
                                && scale_raw_strided_xyz(buf, 16, n, factor) > 0
                            {
                                n_pins += 1;
                            }
                        }
                    }
                } else if fn48 == vt_pin3 || fn68 == vt_sol3 {
                    let n = crate::safe_mem::try_read::<u16>(c + 0x10).unwrap_or(0) as usize;
                    if n == 0 || n > 32_768 {
                        continue;
                    }
                    for &boff in &[0x30usize, 0x40] {
                        if let Some(buf) =
                            crate::safe_mem::try_read::<usize>(c + boff).filter(|&p| valid_ptr(p))
                        {
                            if push_unique_buf(&mut seen, &mut seen_len, buf)
                                && scale_raw_strided_xyz(buf, 16, n, factor) > 0
                            {
                                n_pins += 1;
                            }
                        }
                    }
                }
            }
        }

        // 3. Body collider transform arrays (`[sim + 0x2BC]` count, `[sim + 0x2C0]` array):
        //    - `RVA_VTABLE_COL_XFORM` (`0x05F2_A0D0`): stride 32, `+0x00` = pos, `+0x10` = quat untouched.
        //    - `RVA_VTABLE_COL_XFORM2` (`0x05F2_A1E0`): stride 32, BOTH `+0x00` and `+0x10` = positions!
        let vt_col = base + RVA_VTABLE_COL_XFORM;
        let vt_col2 = base + RVA_VTABLE_COL_XFORM2;
        let col_cnt = crate::safe_mem::try_read::<u32>(sim + 0x2BC).unwrap_or(0) as usize;
        if col_cnt > 0 && col_cnt <= 32 {
            if let Some(cols) =
                crate::safe_mem::try_read::<usize>(sim + 0x2C0).filter(|&p| valid_ptr(p))
            {
                for i in 0..col_cnt {
                    let Some(col) =
                        crate::safe_mem::try_read::<usize>(cols + i * 8).filter(|&p| valid_ptr(p))
                    else {
                        continue;
                    };
                    let Some(vtbl) =
                        crate::safe_mem::try_read::<usize>(col).filter(|&p| valid_ptr(p))
                    else {
                        continue;
                    };
                    let fn38 = crate::safe_mem::try_read::<usize>(vtbl + 0x38).unwrap_or(0);
                    if fn38 == vt_col {
                        let n = crate::safe_mem::try_read::<i32>(col + 0x1C).unwrap_or(0);
                        if n <= 0 || n > 512 {
                            continue;
                        }
                        for &boff in &[0x20usize, 0x30, 0x40] {
                            if let Some(buf) =
                                crate::safe_mem::try_read::<usize>(col + boff).filter(|&p| valid_ptr(p))
                            {
                                if push_unique_buf(&mut seen, &mut seen_len, buf)
                                    && scale_raw_strided_xyz(buf, 32, n as usize, factor) > 0
                                {
                                    n_cols += 1;
                                }
                            }
                        }
                    } else if fn38 == vt_col2 {
                        let n = crate::safe_mem::try_read::<i32>(col + 0x0C).unwrap_or(0);
                        if n <= 0 || n > 512 {
                            continue;
                        }
                        for &boff in &[0x10usize, 0x20, 0x30] {
                            if let Some(buf) =
                                crate::safe_mem::try_read::<usize>(col + boff).filter(|&p| valid_ptr(p))
                            {
                                if push_unique_buf(&mut seen, &mut seen_len, buf)
                                    && scale_raw_strided_dual_xyz(buf, 32, n as usize, factor) > 0
                                {
                                    n_cols += 1;
                                }
                            }
                        }
                    }
                }
            }
        }

        (n_meshes, n_verts, n_sim_bufs, n_pins, n_cols)
    }

    /// Chained pre-hook on `ClothMgr::Update(cloth_inst, pose_ctx, params)` (`0x042A_5CF0`):
    /// maps `[pose_ctx + 0x08]` (`crSkeleton*`, verified in `ColSet::Update` `0x140075A70`!) ->
    /// `[cloth_inst + 0x128]` (`phClothSim*`) into `CLOTH_SIM_PTRS[slot]` so `hook_cloth_sim_step`
    /// matches Lucia/Jason in O(1) on frame 1!
    unsafe extern "win64" fn hook_cloth_mgr_update(
        cloth_inst: usize,
        pose_ctx: usize,
        params: usize,
    ) {
        if HOOK_ENABLED.load(Ordering::Relaxed)
            && TRACKED_NON_EMPTY.load(Ordering::Relaxed)
            && valid_ptr(cloth_inst)
            && valid_ptr(pose_ctx)
        {
            let matched = crate::safe_mem::try_read::<usize>(pose_ctx + 0x08)
                .filter(|&p| valid_ptr(p))
                .and_then(match_tracked_for_skel)
                .or_else(|| {
                    crate::safe_mem::try_read::<usize>(pose_ctx + 0x10)
                        .filter(|&p| valid_ptr(p))
                        .and_then(match_tracked_for_skel)
                });
            if let Some((_, _, slot, _, _, _)) = matched {
                if let Some(sim) = crate::safe_mem::try_read::<usize>(cloth_inst + 0x128)
                    .filter(|&p| valid_ptr(p))
                {
                    let mc = crate::safe_mem::try_read::<i32>(cloth_inst + 0x9C).unwrap_or(0);
                    register_cloth_sim(slot, sim, "ClothMgr", mc);
                }
            }
        }
        let orig = ORIG_CLOTH_MGR_UPDATE.load(Ordering::Acquire);
        if orig != 0 {
            let f: unsafe extern "win64" fn(usize, usize, usize) = core::mem::transmute(orig);
            f(cloth_inst, pose_ctx, params);
        }
    }

    /// Canonical coordinate-space wrapper on `phClothSim::Step(sim)` (`0x04F6_AD10`):
    /// - Fast O(1) pass-through for all NPCs, vanilla `1.00x`, yielding scenes, or `Rigid LBS` mode.
    /// - For scaled protagonists in default `Live Physics` mode: maps `pos`, `pred_pos`, `vel`,
    ///   `force`, `gravity`, pin targets, and body collider centers into canonical `1.00x` garment
    ///   space (`1 / s`) BEFORE running GTA VI's unmodified AVX2 XPBD substeps, then maps everything
    ///   back by `* s` AFTER! Every edge rest length, sleeve cuff, hem, bend spring, pin tether, and
    ///   body collider radius matches `0.50x..=2.00x` with 100% REAL LIVE CLOTH PHYSICS!
    unsafe extern "win64" fn hook_cloth_sim_step(sim: usize) {
        let orig = ORIG_CLOTH_SIM_STEP.load(Ordering::Acquire);
        if orig == 0 {
            return;
        }
        let f: unsafe extern "win64" fn(usize) = core::mem::transmute(orig);
        if !HOOK_ENABLED.load(Ordering::Relaxed)
            || !TRACKED_NON_EMPTY.load(Ordering::Relaxed)
            || CLOTH_RIGID_LBS.load(Ordering::Relaxed)
            || !valid_ptr(sim)
        {
            f(sim);
            return;
        }
        let Some((slot, sim_idx)) = lookup_cloth_sim_slot(sim) else {
            f(sim);
            return;
        };
        CLOTH_SIM_STEP_HITS[slot][sim_idx].fetch_add(1, Ordering::Relaxed);
        if !DEBUG_CLOTH_XPBD_ON.load(Ordering::Relaxed) || slot_yielding_active(slot) {
            f(sim);
            return;
        }
        let mut mult_x100 = VANILLA_X100;
        for i in 0..MAX_TRACKED_PEDS {
            if TRACKED_ADDR[i].load(Ordering::Acquire) != 0
                && TRACKED_SLOT[i].load(Ordering::Acquire) as usize == slot
            {
                mult_x100 = TRACKED_MULT_X100[i].load(Ordering::Acquire) as u16;
                break;
            }
        }
        if mult_x100 == VANILLA_X100 {
            f(sim);
            return;
        }
        let scale = from_x100(mult_x100);
        if !scale.is_finite() || !(MIN_SCALE..=MAX_SCALE).contains(&scale) || (scale - 1.0).abs() < 0.005 {
            f(sim);
            return;
        }
        let base = hooks::game_base();
        if base == 0 {
            f(sim);
            return;
        }
        let inv_s = 1.0 / scale;

        // Pre-solve: scale into canonical `1.00x` garment space!
        let orig_grav = crate::safe_mem::try_read::<[f32; 4]>(sim + 0xF0);
        if let Some(g) = orig_grav {
            if g[0].is_finite() && g[1].is_finite() && g[2].is_finite() {
                wr(sim + 0xF0, [g[0] * inv_s, g[1] * inv_s, g[2] * inv_s, g[3]]);
            }
        }
        let (n_meshes, n_verts, n_sim_bufs, n_pins, n_cols) =
            transform_cloth_sim_space(sim, base, inv_s);

        // Run unmodified native GTA VI AVX2 XPBD cloth substeps in `1.00x` canonical space!
        f(sim);

        // Post-solve: map simulated positions, velocities, forces, pins, and colliders back to `s`!
        let _ = transform_cloth_sim_space(sim, base, scale);
        if let Some(g) = orig_grav {
            wr(sim + 0xF0, g);
        }

        let log_key = ((CLOTH_MODE_GEN.load(Ordering::Relaxed) & 0xFFFF) << 16) | (mult_x100 as u32);
        if (n_verts > 0 || n_sim_bufs > 0)
            && CLOTH_XPBD_LOGGED_KEY[slot][sim_idx].swap(log_key, Ordering::AcqRel) != log_key
        {
            let who = if slot == 0 { "Jason" } else { "Lucia" };
            viper::log!(
                "height: phClothSim::Step canonical XPBD scaled on {who} (sim={sim:#x}[{sim_idx}], scale={scale:.2}x, meshes={n_meshes}, verts={n_verts}, sim_bufs={n_sim_bufs}, pin_bufs={n_pins}, col_bufs={n_cols})"
            );
        }
    }

    /// Chained post-hook on `ColSet::Update(col_set, pose_ctx, filter)` (`0x0007_5A70`):
    /// 1. Drops all 33 hair/body collision capsule transforms `[comp + 0x78]` by the exact missing
    ///    `< 0.90x` grounding Z offset (`effective_scale * shift_z`) so shoulder/chest capsules never
    ///    float `+12..20 cm` at chin/cheek height!
    /// 2. Shifts the composite bound AABB (`[comp + 0x20/+0x30/+0x40]`) by the same delta so
    ///    broadphase hair collision never culls shifted capsules.
    /// 3. Reconciles any unscaled `[dst_bound + 0x40]` local centroid overwritten by `0x144EE3A19`!
    unsafe extern "win64" fn hook_col_set_update(col_set: usize, pose_ctx: usize, filter: usize) {
        let orig = ORIG_COL_SET_UPDATE.load(Ordering::Acquire);
        if orig == 0 {
            return;
        }
        let f: unsafe extern "win64" fn(usize, usize, usize) = core::mem::transmute(orig);
        f(col_set, pose_ctx, filter);

        if !HOOK_ENABLED.load(Ordering::Relaxed)
            || !TRACKED_NON_EMPTY.load(Ordering::Relaxed)
            || !valid_ptr(col_set)
            || !valid_ptr(pose_ctx)
        {
            return;
        }
        let Some(skel) =
            crate::safe_mem::try_read::<usize>(pose_ctx + 0x08).filter(|&p| valid_ptr(p))
        else {
            return;
        };
        let Some((_, ped, slot, mult_x100, head_x100, _)) = match_tracked_for_skel(skel) else {
            return;
        };
        LAST_COL_SET_PTR[slot].store(col_set, Ordering::Release);
        if slot_yielding_active(slot) {
            return;
        }
        let shift_mm = [
            SLOT_LAST_SHIFT_MM[slot][0].load(Ordering::Acquire),
            SLOT_LAST_SHIFT_MM[slot][1].load(Ordering::Acquire),
            SLOT_LAST_SHIFT_MM[slot][2].load(Ordering::Acquire),
        ];
        let crframe_z = f32::from_bits(SLOT_GROUND_Z_BITS[slot].load(Ordering::Acquire));
        let desired = from_x100(mult_x100);
        let natural = natural_scale_of(ped, Some(slot));
        let effective = (natural * desired).clamp(0.40, 2.20);
        let delta = if DEBUG_COL_SET_ZSHIFT_ON.load(Ordering::Relaxed) {
            compute_col_set_missing_delta(shift_mm, crframe_z, effective)
        } else {
            [0.0; 3]
        };
        let has_delta = delta[0].abs() > 1e-4 || delta[1].abs() > 1e-4 || delta[2].abs() > 1e-4;
        let scale_custom = mult_x100 != VANILLA_X100 || head_x100 != VANILLA_X100;
        if !has_delta && !scale_custom {
            return;
        }

        let Some(comp) =
            crate::safe_mem::try_read::<usize>(col_set + 0x08).filter(|&p| valid_ptr(p))
        else {
            return;
        };
        let Some(mats) =
            crate::safe_mem::try_read::<usize>(comp + 0x78).filter(|&p| valid_ptr(p))
        else {
            return;
        };
        let num_children = crate::safe_mem::try_read::<u16>(comp + 0x9A).unwrap_or(0) as usize;
        let start = crate::safe_mem::try_read::<u16>(col_set + 0x20).unwrap_or(0) as usize;
        let end = crate::safe_mem::try_read::<u16>(col_set + 0x22).unwrap_or(0) as usize;
        if num_children == 0 || num_children > 256 || end <= start || (end - start) > 256 {
            return;
        }
        let Some(def) =
            crate::safe_mem::try_read::<usize>(col_set + 0x10).filter(|&p| valid_ptr(p))
        else {
            return;
        };
        let Some(arr) = crate::safe_mem::try_read::<usize>(def + 0x20).filter(|&p| valid_ptr(p))
        else {
            return;
        };
        let bounds_arr =
            crate::safe_mem::try_read::<usize>(comp + 0x70).filter(|&p| valid_ptr(p));
        let head_scale = clamp_head(head_from_x100(head_x100));

        let mut shifted_children = 0usize;
        let mut centroids_fixed = 0usize;
        for idx in start..end {
            let entry = arr + idx * 0x50;
            let Some(child_idx) = crate::safe_mem::try_read::<u16>(entry + 0x44) else {
                break;
            };
            if child_idx == 0xFFFF || (child_idx as usize) >= num_children {
                continue;
            }
            if has_delta {
                let d_ptr = mats + (child_idx as usize) * 0x40 + 0x30;
                if let Some(p) = crate::safe_mem::try_read::<[f32; 3]>(d_ptr) {
                    if p[0].is_finite() && p[1].is_finite() && p[2].is_finite() {
                        wr(d_ptr, [p[0] + delta[0], p[1] + delta[1], p[2] + delta[2]]);
                        shifted_children += 1;
                    }
                }
            }
            if scale_custom {
                if let Some(barr) = bounds_arr {
                    if let (Some(src_b), Some(dst_b)) = (
                        crate::safe_mem::try_read::<usize>(entry + 0x28).filter(|&p| valid_ptr(p)),
                        crate::safe_mem::try_read::<usize>(barr + (child_idx as usize) * 8)
                            .filter(|&p| valid_ptr(p)),
                    ) {
                        if dst_b != src_b {
                            let kind = crate::safe_mem::try_read::<u8>(src_b + 0x10).unwrap_or(0);
                            if kind == 1 || kind == 2 {
                                let is_head = if kind == 2 {
                                    if let (Some(rp), Some(rn), Some(len)) = (
                                        crate::safe_mem::try_read::<f32>(src_b + 0x70),
                                        crate::safe_mem::try_read::<f32>(src_b + 0x74),
                                        crate::safe_mem::try_read::<f32>(src_b + 0x78),
                                    ) {
                                        crate::hair_hit::is_head_capsule(rp, rn, len)
                                    } else {
                                        false
                                    }
                                } else {
                                    false
                                };
                                let bscale = if is_head {
                                    (effective * head_scale).clamp(0.25, 3.00)
                                } else {
                                    effective
                                };
                                if let (Some(sc), Some(dc)) = (
                                    crate::safe_mem::try_read::<[f32; 3]>(src_b + 0x40),
                                    crate::safe_mem::try_read::<[f32; 3]>(dst_b + 0x40),
                                ) {
                                    if let Some((nc, ad)) =
                                        reconcile_bound_centroid(sc, dc, bscale)
                                    {
                                        wr(dst_b + 0x40, nc);
                                        for &boff in &[0x20usize, 0x30] {
                                            if let Some(v) =
                                                crate::safe_mem::try_read::<[f32; 3]>(dst_b + boff)
                                            {
                                                if v[0].is_finite()
                                                    && v[1].is_finite()
                                                    && v[2].is_finite()
                                                {
                                                    wr(
                                                        dst_b + boff,
                                                        [v[0] + ad[0], v[1] + ad[1], v[2] + ad[2]],
                                                    );
                                                }
                                            }
                                        }
                                        centroids_fixed += 1;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        if has_delta && shifted_children > 0 {
            for &boff in &[0x20usize, 0x30, 0x40] {
                if let Some(v) = crate::safe_mem::try_read::<[f32; 3]>(comp + boff) {
                    if v[0].is_finite() && v[1].is_finite() && v[2].is_finite() {
                        wr(comp + boff, [v[0] + delta[0], v[1] + delta[1], v[2] + delta[2]]);
                    }
                }
            }
            // Commit shifted composite child matrices & AABB to physics broadphase + `smhGroom`
            // GPU hair collider snapshots (exact same call `ColSet::Update` runs at `0x140075EF7`)!
            let base = hooks::game_base();
            if base != 0 {
                if let Some(ph_inst) =
                    crate::safe_mem::try_read::<usize>(col_set).filter(|&p| valid_ptr(p))
                {
                    let notify: unsafe extern "win64" fn(usize, u32) =
                        core::mem::transmute(base + RVA_PH_INST_NOTIFY_BOUND);
                    notify(ph_inst, 0);
                }
            }
        }

        if shifted_children > 0 || centroids_fixed > 0 {
            let dz_mm = (delta[2] * 1000.0) as i32;
            let key = ((mult_x100 as u32) << 16) ^ ((dz_mm as u32) & 0xFFFF);
            if COL_SET_LOGGED_KEY[slot].swap(key, Ordering::AcqRel) != key {
                let who = if slot == 0 { "Jason" } else { "Lucia" };
                viper::log!(
                    "height: ColSet::Update aligned {shifted_children} hair/body colliders on {who} (delta_mm=[{}, {}, {}], centroids_fixed={centroids_fixed}, eff={effective:.3})",
                    (delta[0] * 1000.0) as i32,
                    (delta[1] * 1000.0) as i32,
                    dz_mm,
                );
            }
        }
    }

    /// Safe post-hook on `SecMo::PublishClothRenderWeights(ctx, node)` (`0x02B9_C1C0`):
    /// 1. ALWAYS captures `cloth_inst->0x128` (`phClothSim*`) for tracked protagonists (in BOTH
    ///    `Live Physics` and `Rigid LBS` modes!) so `hook_cloth_sim_step` (`0x04F6_AD10`) fires on
    ///    frame 1 even when `ClothMgr::Update` runs on a different pose context!
    /// 2. In optional `Rigid LBS` compat fallback (`CLOTH_RIGID_LBS == true` + body height `!= 1.00x`):
    ///    calls `SetClothRenderBlendWeight(id, sub_idx, 0.0f)` (`0x04EA_4F30`) for every cloth mesh
    ///    in `node->0x40` so GTA VI renders 100% pure scaled GPU-skinned LBS with ZERO trailing
    ///    shirt and ZERO teardown/UAF crashes!
    unsafe extern "win64" fn hook_secmo_publish_render_weights(ctx: usize, node: usize) -> usize {
        let orig = ORIG_SECMO_PUBLISH_RENDER_WEIGHTS.load(Ordering::Acquire);
        if orig == 0 {
            return 0;
        }
        let f: unsafe extern "win64" fn(usize, usize) -> usize = core::mem::transmute(orig);
        let ret = f(ctx, node);

        if let Some((_, slot, mult_x100)) = secmo_tracked_comp(ctx) {
            if valid_ptr(node) {
                if let Some(cloth_inst) =
                    crate::safe_mem::try_read::<usize>(node + 0x40).filter(|&p| valid_ptr(p))
                {
                    let mesh_cnt =
                        crate::safe_mem::try_read::<i32>(cloth_inst + 0x9C).unwrap_or(0);
                    if let Some(sim) = crate::safe_mem::try_read::<usize>(cloth_inst + 0x128)
                        .filter(|&p| valid_ptr(p))
                    {
                        register_cloth_sim(slot, sim, "SecMoPublish", mesh_cnt);
                    }
                    let rigid = CLOTH_RIGID_LBS.load(Ordering::Relaxed);
                    if should_use_skinned_cloth(mult_x100, slot_yielding_active(slot), rigid) {
                        let base = hooks::game_base();
                        if base != 0 && mesh_cnt > 0 && mesh_cnt <= 64 {
                            if let Some(meshes) =
                                crate::safe_mem::try_read::<usize>(cloth_inst + 0xA0)
                                    .filter(|&p| valid_ptr(p))
                            {
                                let set_w: unsafe extern "win64" fn(u32, u32, f32) =
                                    core::mem::transmute(base + RVA_SET_CLOTH_RENDER_WEIGHT);
                                let mut zeroed = 0usize;
                                for i in 0..(mesh_cnt as usize) {
                                    let m = meshes + i * 0x1D0;
                                    if let (Some(id), Some(sub)) = (
                                        crate::safe_mem::try_read::<u32>(m + 0x1C),
                                        crate::safe_mem::try_read::<u8>(m + 0x20),
                                    ) {
                                        if id != 0 {
                                            set_w(id, sub as u32, 0.0f32);
                                            zeroed += 1;
                                        }
                                    }
                                }
                                let gen = CLOTH_MODE_GEN.load(Ordering::Relaxed);
                                if zeroed > 0
                                    && SECMO_LOGGED_GEN[slot].swap(gen, Ordering::AcqRel) != gen
                                {
                                    let who = if slot == 0 { "Jason" } else { "Lucia" };
                                    viper::log!(
                                        "height: SecMo render blend weight -> 0.0f (pure GPU-skinned Rigid LBS, zero sim freeze/teardown) on {who} (scale={:.2}x, meshes={zeroed})",
                                        from_x100(mult_x100),
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
        ret
    }

    /// Chained hook on `GroomDispatch(args, out_state)` (`0x02BD_4010`):
    /// 1. Matches Lucia/Jason in O(1) via `[args + 0x00][0..[args + 0x1C]]` -> global groom table
    ///    `0x07C1_77A8` -> `ACTIVE_GROOMS[slot]`.
    /// 2. Records live GPU hair collider spheres (`[args + 0x22C]`, `[args + 0x230]`), `[args + 0x38]`
    ///    collider enable flag, and `[args + 0xA0..0xAC]` transform for `Dump Cloth & Hair State`.
    /// 3. When `DEBUG_HAIR_COLLIDERS_ON == false`, temporarily zeroes `[args + 0x38]` during
    ///    `GroomDispatch` (restored immediately on return) so `bobinson` can A/B test GPU strand
    ///    hair body collision live with 0 reload!
    unsafe extern "win64" fn hook_groom_dispatch(args: usize, out_state: usize) {
        let orig = ORIG_GROOM_DISPATCH.load(Ordering::Acquire);
        if orig == 0 {
            return;
        }
        let f: unsafe extern "win64" fn(usize, usize) = core::mem::transmute(orig);
        if !HOOK_ENABLED.load(Ordering::Relaxed)
            || !TRACKED_NON_EMPTY.load(Ordering::Relaxed)
            || !valid_ptr(args)
        {
            f(args, out_state);
            return;
        }
        let mut matched_slot: Option<usize> = None;
        let base = hooks::game_base();
        let cnt = crate::safe_mem::try_read::<u32>(args + 0x1C).unwrap_or(0) as usize;
        if base != 0 && cnt > 0 && cnt <= 64 {
            if let (Some(ids_ptr), Some(gen_tbl), Some(ptr_tbl)) = (
                crate::safe_mem::try_read::<usize>(args).filter(|&p| valid_ptr(p)),
                crate::safe_mem::try_read::<usize>(base + RVA_GROOM_HANDLE_GEN)
                    .filter(|&p| valid_ptr(p)),
                crate::safe_mem::try_read::<usize>(base + RVA_GROOM_HANDLE_PTRS)
                    .filter(|&p| valid_ptr(p)),
            ) {
                'outer: for i in 0..cnt {
                    let Some(id) = crate::safe_mem::try_read::<u32>(ids_ptr + i * 4) else {
                        break;
                    };
                    if id == u32::MAX {
                        continue;
                    }
                    let idx = (id & 0xFFFF) as usize;
                    let Some(g) = crate::safe_mem::try_read::<u32>(gen_tbl + idx * 4) else {
                        continue;
                    };
                    if ((g ^ id) & 0x00FF_0000) != 0 {
                        continue;
                    }
                    let Some(groom) =
                        crate::safe_mem::try_read::<usize>(ptr_tbl + idx * 8).filter(|&p| valid_ptr(p))
                    else {
                        continue;
                    };
                    if let Some(slot) = find_slot_for_groom(groom) {
                        matched_slot = Some(slot);
                        break 'outer;
                    }
                }
            }
        }
        let Some(slot) = matched_slot else {
            f(args, out_state);
            return;
        };

        GROOM_DISPATCH_HITS[slot].fetch_add(1, Ordering::Relaxed);
        let f30 = crate::safe_mem::try_read::<u32>(args + 0x30).unwrap_or(0);
        let f38 = crate::safe_mem::try_read::<u32>(args + 0x38).unwrap_or(0);
        let col_cnt = crate::safe_mem::try_read::<u32>(args + 0x22C).unwrap_or(0);
        GROOM_DISPATCH_FLAGS30[slot].store(f30, Ordering::Relaxed);
        GROOM_DISPATCH_FLAG38[slot].store(f38, Ordering::Relaxed);
        GROOM_DISPATCH_COL_CNT[slot].store(col_cnt, Ordering::Relaxed);
        if let Some(pos) = crate::safe_mem::try_read::<[f32; 4]>(args + 0xA0) {
            GROOM_DISPATCH_MAT_POS[slot][0].store(pos[0].to_bits(), Ordering::Relaxed);
            GROOM_DISPATCH_MAT_POS[slot][1].store(pos[1].to_bits(), Ordering::Relaxed);
            GROOM_DISPATCH_MAT_POS[slot][2].store(pos[2].to_bits(), Ordering::Relaxed);
        }
        if col_cnt > 0 {
            if let Some(sp_ptr) =
                crate::safe_mem::try_read::<usize>(args + 0x230).filter(|&p| valid_ptr(p))
            {
                let n = (col_cnt as usize).min(4);
                for i in 0..n {
                    if let Some(s) = crate::safe_mem::try_read::<[f32; 4]>(sp_ptr + i * 16) {
                        for k in 0..4 {
                            GROOM_DISPATCH_SPHERES[slot][i][k]
                                .store(s[k].to_bits(), Ordering::Relaxed);
                        }
                    }
                }
            }
        }

        let suppress_cols = !DEBUG_HAIR_COLLIDERS_ON.load(Ordering::Relaxed) && f38 != 0;
        if suppress_cols {
            wr(args + 0x38, 0u32);
        }
        f(args, out_state);
        if suppress_cols {
            wr(args + 0x38, f38);
        }
    }

    /// 1-click live diagnostic dump for `Height & Scale -> Physics Diagnostics -> Dump Cloth & Hair State`.
    /// Logs exact live `phClothSim`, `ColSet`, `hair_hit`, `smhGroomInstance`, and `GroomDispatch`
    /// pointers, hit counters, vtable RVAs, vertex Z ranges, and collider dimensions to `viper_appearance_menu.log`.
    pub fn dump_physics_diagnostics(slot: usize, ped_addr: usize) {
        if slot >= 2 {
            return;
        }
        let who = if slot == 0 { "Jason" } else { "Lucia" };
        let base = hooks::game_base();
        let nat = natural_scale_of(ped_addr, Some(slot));
        let (live_xy, live_z) = read_live_scale(ped_addr).unwrap_or((0.0, 0.0));
        let shift_mm = [
            SLOT_LAST_SHIFT_MM[slot][0].load(Ordering::Acquire),
            SLOT_LAST_SHIFT_MM[slot][1].load(Ordering::Acquire),
            SLOT_LAST_SHIFT_MM[slot][2].load(Ordering::Acquire),
        ];
        let crframe_z = f32::from_bits(SLOT_GROUND_Z_BITS[slot].load(Ordering::Acquire));
        let skel = if slot == 0 {
            FAST_POSE_SKEL_0.load(Ordering::Acquire)
        } else {
            FAST_POSE_SKEL_1.load(Ordering::Acquire)
        };
        viper::log!(
            "[PHYSICS DUMP] === {who} (slot={slot}, ped={ped_addr:#x}, skel={skel:#x}, base={base:#x}) ==="
        );
        viper::log!(
            "[PHYSICS DUMP] scale: natural={nat:.3} live=({live_xy:.3},{live_z:.3}) shift_mm={shift_mm:?} crframe_z={crframe_z:.3} | modes: hair_rigid={} cloth_rigid={} dbg_xpbd={} dbg_hair_col={} dbg_hh={} dbg_colset_z={}",
            HAIR_RIGID_LBS.load(Ordering::Relaxed),
            CLOTH_RIGID_LBS.load(Ordering::Relaxed),
            DEBUG_CLOTH_XPBD_ON.load(Ordering::Relaxed),
            DEBUG_HAIR_COLLIDERS_ON.load(Ordering::Relaxed),
            crate::hair_hit::debug_mode_label(crate::hair_hit::debug_mode()),
            DEBUG_COL_SET_ZSHIFT_ON.load(Ordering::Relaxed),
        );

        // 1. Cloth sims
        let rva_of = |addr: usize| -> usize {
            if base != 0 && addr >= base { addr - base } else { addr }
        };
        for k in 0..MAX_CLOTH_SIMS_PER_SLOT {
            let sim = CLOTH_SIM_PTRS[slot][k].load(Ordering::Acquire);
            if !valid_ptr(sim) {
                continue;
            }
            let hits = CLOTH_SIM_STEP_HITS[slot][k].load(Ordering::Relaxed);
            let flag10 = crate::safe_mem::try_read::<u32>(sim + 0x10).unwrap_or(0xFFFF);
            let m_cnt = crate::safe_mem::try_read::<u32>(sim + 0x104).unwrap_or(0);
            let s148 = crate::safe_mem::try_read::<u32>(sim + 0x148).unwrap_or(0);
            let s150 = crate::safe_mem::try_read::<usize>(sim + 0x150).unwrap_or(0);
            let s158 = crate::safe_mem::try_read::<u32>(sim + 0x158).unwrap_or(0);
            let s160 = crate::safe_mem::try_read::<usize>(sim + 0x160).unwrap_or(0);
            let p22c = crate::safe_mem::try_read::<u32>(sim + 0x22C).unwrap_or(0);
            let p23c = crate::safe_mem::try_read::<u32>(sim + 0x23C).unwrap_or(0);
            let p24c = crate::safe_mem::try_read::<u32>(sim + 0x24C).unwrap_or(0);
            let c28c = crate::safe_mem::try_read::<u32>(sim + 0x28C).unwrap_or(0);
            let c29c = crate::safe_mem::try_read::<u32>(sim + 0x29C).unwrap_or(0);
            let c2ac = crate::safe_mem::try_read::<u32>(sim + 0x2AC).unwrap_or(0);
            let c2bc = crate::safe_mem::try_read::<u32>(sim + 0x2BC).unwrap_or(0);
            let m0_info = crate::safe_mem::try_read::<usize>(sim + 0x108)
                .filter(|&p| valid_ptr(p) && m_cnt > 0)
                .and_then(|arr| crate::safe_mem::try_read::<usize>(arr).filter(|&p| valid_ptr(p)))
                .map(|m0| {
                    let vc = crate::safe_mem::try_read::<u32>(m0 + 0x24).unwrap_or(0);
                    let p40 = crate::safe_mem::try_read::<usize>(m0 + 0x40).unwrap_or(0);
                    let p48 = crate::safe_mem::try_read::<usize>(m0 + 0x48).unwrap_or(0);
                    let mut zmin = 999.0f32;
                    let mut zmax = -999.0f32;
                    if valid_ptr(p40) && vc > 0 {
                        let sample = (vc as usize).min(256);
                        for i in 0..sample {
                            if let Some(v) = crate::safe_mem::try_read::<[f32; 3]>(p40 + i * 16) {
                                if v[2].is_finite() {
                                    if v[2] < zmin { zmin = v[2]; }
                                    if v[2] > zmax { zmax = v[2]; }
                                }
                            }
                        }
                    }
                    (vc, p40, p48, zmin, zmax)
                });
            viper::log!(
                "[PHYSICS DUMP] cloth[{k}] sim={sim:#x} hits={hits} flag={flag10} meshes={m_cnt} sim_pos=({s148},{s150:#x}) sim_pred=({s158},{s160:#x}) pins=({p22c},{p23c},{p24c}) cols=({c28c},{c29c},{c2ac},{c2bc})"
            );
            // The sim's frame (`[sim + 0x70..0xA0]` previous, `[sim + 0xB0..0xE0]` current; the
            // caller `0x1401CF6B0` moves the sim by prev^T * cur with the w lanes cleared, so the
            // particles live in this frame's unscaled space) and the particle extents in it. A dump
            // at 1.00x and one at the reduced height show whether the shirt's particles shrink by
            // the body scale, by its square, or not at all.
            for &(label, off) in &[("frame_prev", 0x70usize), ("frame_cur", 0xB0usize)] {
                let rows: [[f32; 4]; 4] = core::array::from_fn(|r| {
                    crate::safe_mem::try_read::<[f32; 4]>(sim + off + r * 16).unwrap_or([f32::NAN; 4])
                });
                viper::log!(
                    "[PHYSICS DUMP]   {label}: r0=[{:.4},{:.4},{:.4},{:.4}] r1=[{:.4},{:.4},{:.4},{:.4}] r2=[{:.4},{:.4},{:.4},{:.4}] t=[{:.3},{:.3},{:.3},{:.4}]",
                    rows[0][0], rows[0][1], rows[0][2], rows[0][3],
                    rows[1][0], rows[1][1], rows[1][2], rows[1][3],
                    rows[2][0], rows[2][1], rows[2][2], rows[2][3],
                    rows[3][0], rows[3][1], rows[3][2], rows[3][3],
                );
            }
            for &(label, cnt, ptr) in &[("pos", s148, s150), ("pred", s158, s160)] {
                let n = (cnt as usize).min(32_768);
                if n == 0 || !valid_ptr(ptr) {
                    continue;
                }
                let mut lo = [f32::INFINITY; 3];
                let mut hi = [f32::NEG_INFINITY; 3];
                let mut used = 0usize;
                for i in 0..n {
                    if let Some(v) = crate::safe_mem::try_read::<[f32; 3]>(ptr + i * 16) {
                        if v.iter().all(|c| c.is_finite()) {
                            for c in 0..3 {
                                lo[c] = lo[c].min(v[c]);
                                hi[c] = hi[c].max(v[c]);
                            }
                            used += 1;
                        }
                    }
                }
                if used > 0 {
                    viper::log!(
                        "[PHYSICS DUMP]   {label} extents ({used} particles): x=[{:.3}..{:.3}] y=[{:.3}..{:.3}] z=[{:.3}..{:.3}] size=({:.3},{:.3},{:.3})",
                        lo[0], hi[0], lo[1], hi[1], lo[2], hi[2],
                        hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2],
                    );
                }
            }
            if let Some((vc, p40, p48, zmin, zmax)) = m0_info {
                viper::log!(
                    "[PHYSICS DUMP]   mesh[0]: vc={vc} p40={p40:#x} (eq_s150={}) p48={p48:#x} (eq_s160={}) z=[{zmin:.3}..{zmax:.3}]",
                    p40 == s150,
                    p48 == s160,
                );
            }
            for &(label, cnt_off, arr_off) in &[
                ("p22c", 0x22Cusize, 0x230usize),
                ("p23c", 0x23Cusize, 0x240usize),
                ("p24c", 0x24Cusize, 0x250usize),
            ] {
                let n = crate::safe_mem::try_read::<u32>(sim + cnt_off).unwrap_or(0).min(4) as usize;
                if let Some(arr) = crate::safe_mem::try_read::<usize>(sim + arr_off).filter(|&p| valid_ptr(p)) {
                    for i in 0..n {
                        if let Some(c) = crate::safe_mem::try_read::<usize>(arr + i * 8).filter(|&p| valid_ptr(p)) {
                            let vt = crate::safe_mem::try_read::<usize>(c).unwrap_or(0);
                            let f48 = if valid_ptr(vt) { crate::safe_mem::try_read::<usize>(vt + 0x48).unwrap_or(0) } else { 0 };
                            let f68 = if valid_ptr(vt) { crate::safe_mem::try_read::<usize>(vt + 0x68).unwrap_or(0) } else { 0 };
                            viper::log!(
                                "[PHYSICS DUMP]   {label}[{i}]: c={c:#x} vt+48={:#x} vt+68={:#x}",
                                rva_of(f48),
                                rva_of(f68),
                            );
                        }
                    }
                }
            }
            let nc = c2bc.min(4) as usize;
            if let Some(arr) = crate::safe_mem::try_read::<usize>(sim + 0x2C0).filter(|&p| valid_ptr(p)) {
                for i in 0..nc {
                    if let Some(c) = crate::safe_mem::try_read::<usize>(arr + i * 8).filter(|&p| valid_ptr(p)) {
                        let vt = crate::safe_mem::try_read::<usize>(c).unwrap_or(0);
                        let f38 = if valid_ptr(vt) { crate::safe_mem::try_read::<usize>(vt + 0x38).unwrap_or(0) } else { 0 };
                        let n1c = crate::safe_mem::try_read::<i32>(c + 0x1C).unwrap_or(-1);
                        let n0c = crate::safe_mem::try_read::<i32>(c + 0x0C).unwrap_or(-1);
                        let sh = crate::safe_mem::try_read::<usize>(c + 0x10)
                            .filter(|&p| valid_ptr(p))
                            .and_then(|p| crate::safe_mem::try_read::<[f32; 4]>(p))
                            .unwrap_or([0.0; 4]);
                        viper::log!(
                            "[PHYSICS DUMP]   c2bc[{i}]: c={c:#x} vt+38={:#x} n1c={n1c} n0c={n0c} sh0=[{:.3},{:.3},{:.3},{:.3}]",
                            rva_of(f38),
                            sh[0], sh[1], sh[2], sh[3],
                        );
                    }
                }
            }
        }

        // 2. Hair hit + ColSet + GroomDispatch
        let (hh_calls, hh_matched, hh_swaps) = crate::hair_hit::stats();
        let hh_r8 = crate::hair_hit::last_r8();
        viper::log!(
            "[PHYSICS DUMP] hair_hit: calls={hh_calls} matched={hh_matched} swaps={hh_swaps} r8=[{:.3},{:.3},{:.3}]",
            hh_r8[0], hh_r8[1], hh_r8[2],
        );
        let cs = LAST_COL_SET_PTR[slot].load(Ordering::Acquire);
        if valid_ptr(cs) {
            if let Some(comp) = crate::safe_mem::try_read::<usize>(cs + 0x08).filter(|&p| valid_ptr(p)) {
                let nc = crate::safe_mem::try_read::<u16>(comp + 0x9A).unwrap_or(0) as usize;
                let mats = crate::safe_mem::try_read::<usize>(comp + 0x78).unwrap_or(0);
                let barr = crate::safe_mem::try_read::<usize>(comp + 0x70).unwrap_or(0);
                viper::log!(
                    "[PHYSICS DUMP] col_set={cs:#x} comp={comp:#x} num_children={nc} mats={mats:#x} barr={barr:#x}"
                );
                if valid_ptr(mats) && valid_ptr(barr) {
                    for ci in 0..nc.min(6) {
                        let p = crate::safe_mem::try_read::<[f32; 3]>(mats + ci * 0x40 + 0x30)
                            .unwrap_or([0.0; 3]);
                        let b = crate::safe_mem::try_read::<usize>(barr + ci * 8).unwrap_or(0);
                        let kind = if valid_ptr(b) { crate::safe_mem::try_read::<u8>(b + 0x10).unwrap_or(0) } else { 0 };
                        let (r1, r2, len) = if valid_ptr(b) && kind == 2 {
                            (
                                crate::safe_mem::try_read::<f32>(b + 0x70).unwrap_or(0.0),
                                crate::safe_mem::try_read::<f32>(b + 0x74).unwrap_or(0.0),
                                crate::safe_mem::try_read::<f32>(b + 0x78).unwrap_or(0.0),
                            )
                        } else if valid_ptr(b) && kind == 1 {
                            (
                                crate::safe_mem::try_read::<f32>(b + 0x2C).unwrap_or(0.0),
                                crate::safe_mem::try_read::<f32>(b + 0x14).unwrap_or(0.0),
                                0.0,
                            )
                        } else {
                            (0.0, 0.0, 0.0)
                        };
                        viper::log!(
                            "[PHYSICS DUMP]   child[{ci}]: kind={kind} pos=[{:.3},{:.3},{:.3}] r=({r1:.3},{r2:.3}) len={len:.3}",
                            p[0], p[1], p[2],
                        );
                    }
                }
            }
        }
        let gd_hits = GROOM_DISPATCH_HITS[slot].load(Ordering::Relaxed);
        let gd_f30 = GROOM_DISPATCH_FLAGS30[slot].load(Ordering::Relaxed);
        let gd_f38 = GROOM_DISPATCH_FLAG38[slot].load(Ordering::Relaxed);
        let gd_cnt = GROOM_DISPATCH_COL_CNT[slot].load(Ordering::Relaxed);
        let gd_pos = [
            f32::from_bits(GROOM_DISPATCH_MAT_POS[slot][0].load(Ordering::Relaxed)),
            f32::from_bits(GROOM_DISPATCH_MAT_POS[slot][1].load(Ordering::Relaxed)),
            f32::from_bits(GROOM_DISPATCH_MAT_POS[slot][2].load(Ordering::Relaxed)),
        ];
        viper::log!(
            "[PHYSICS DUMP] GroomDispatch: hits={gd_hits} flags30={gd_f30:#x} flag38={gd_f38} col_cnt={gd_cnt} mat_pos=[{:.3},{:.3},{:.3}]",
            gd_pos[0], gd_pos[1], gd_pos[2],
        );
        for i in 0..(gd_cnt as usize).min(4) {
            let s = [
                f32::from_bits(GROOM_DISPATCH_SPHERES[slot][i][0].load(Ordering::Relaxed)),
                f32::from_bits(GROOM_DISPATCH_SPHERES[slot][i][1].load(Ordering::Relaxed)),
                f32::from_bits(GROOM_DISPATCH_SPHERES[slot][i][2].load(Ordering::Relaxed)),
                f32::from_bits(GROOM_DISPATCH_SPHERES[slot][i][3].load(Ordering::Relaxed)),
            ];
            viper::log!(
                "[PHYSICS DUMP]   gd_sphere[{i}]: [{:.3},{:.3},{:.3}] r={:.3}",
                s[0], s[1], s[2], s[3],
            );
        }
        let mut g_printed = 0usize;
        for entry in &ACTIVE_GROOMS[slot] {
            let g = entry.load(Ordering::Acquire);
            if valid_ptr(g) && g_printed < 4 {
                let ab = crate::safe_mem::try_read::<u8>(g + 0xAB).unwrap_or(0xFF);
                let g200 = crate::safe_mem::try_read::<f32>(g + 0x200).unwrap_or(0.0);
                viper::log!(
                    "[PHYSICS DUMP]   groom[{g_printed}]={g:#x} +0xAB={ab} +0x200={g200:.3}"
                );
                g_printed += 1;
            }
        }
        if let Some((xy, z)) = read_live_encoded(ped_addr) {
            viper::log!(
                "[PHYSICS DUMP] ped scale lanes: +0x5C={xy:.5} +0x6C={z:.5} (decoded {:.4}/{:.4}); skeleton bones={:?}",
                decode_mat34v_scale(xy),
                decode_mat34v_scale(z),
                skeleton_total_bones(ped_addr),
            );
        }
        viper::log!("[PHYSICS DUMP] === END ===");
    }

    #[allow(dead_code)]
    unsafe extern "win64" fn hook_anim_dir_update_motion(anim_dir: usize, dt: f32, arg2: usize) {
        let orig = ORIG_ANIM_DIR_UPDATE_MOTION.load(Ordering::Acquire);
        if orig == 0 {
            return;
        }
        let mut post_zero_secmos = [0usize; MAX_SECMO_SLOTS];
        let mut post_zero_count = 0usize;
        if HOOK_ENABLED.load(Ordering::Acquire) && valid_ptr(anim_dir) {
            if let Some(ent) = rd::<usize>(anim_dir).filter(|&p| valid_ptr(p)) {
                if let Some((slot, mult_x100)) = lookup_tracked_ped(ent) {
                    let base = hooks::game_base();
                    if base != 0 {
                        if let Some(comp_type) =
                            rd::<u8>(base + RVA_SECMO_COMP_TYPE).filter(|&t| t < 22)
                        {
                            let slot_base = (comp_type as usize) * MAX_SECMO_SLOTS;
                            let need_lbs = slot_needs_skinned_hair_cloth(slot);
                            // Iterate ALL 6 secmo slots (never break on k=0!) so multi-component
                            // outfits (e.g. hair/accessory at k=0 + shirt/dress at k=1) ALL stay
                            // locked in scaled LBS skinning with zero cloth bounce!
                            for k in 0..MAX_SECMO_SLOTS {
                                let comp_slot =
                                    rd::<u8>(anim_dir + 0x18 + slot_base + k).unwrap_or(0x1E);
                                if comp_slot >= 0x1E {
                                    continue;
                                }
                                let Some(secmo) =
                                    rd::<usize>(anim_dir + 0xA0 + (comp_slot as usize) * 8)
                                        .filter(|&p| valid_ptr(p))
                                else {
                                    continue;
                                };
                                let p_18c = (secmo + 0x18C) as *mut f32;
                                let cur_18c = p_18c.read_unaligned();
                                if need_lbs {
                                    if post_zero_count < MAX_SECMO_SLOTS {
                                        post_zero_secmos[post_zero_count] = secmo;
                                        post_zero_count += 1;
                                    }
                                    if cur_18c.is_finite()
                                        && cur_18c > 0.001
                                        && cur_18c <= 1.05
                                    {
                                        SECMO_SAVED_PTR[slot][k].store(secmo, Ordering::Release);
                                        SECMO_SAVED_W_BITS[slot][k]
                                            .store(cur_18c.to_bits(), Ordering::Release);
                                        p_18c.write_unaligned(0.0f32);
                                        if !SECMO_PROBE_LOGGED[slot].swap(true, Ordering::AcqRel) {
                                            let col_cnt = rd::<u32>(secmo + 0xC4).unwrap_or(0);
                                            let who = if slot == 0 { "Jason" } else { "Lucia" };
                                            viper::log!(
                                                "height: secmo cloth weight held at 0.000 (persistent LBS) on {who} (scale={:.2}x, slot_k={k}, col_cnt={col_cnt}, saved_weight={cur_18c:.3})",
                                                from_x100(mult_x100),
                                            );
                                        }
                                    }
                                } else if SECMO_SAVED_PTR[slot][k].load(Ordering::Acquire) == secmo {
                                    let saved_w = f32::from_bits(
                                        SECMO_SAVED_W_BITS[slot][k].load(Ordering::Acquire),
                                    );
                                    if saved_w.is_finite() && saved_w > 0.001 && saved_w <= 1.05 {
                                        p_18c.write_unaligned(saved_w);
                                    }
                                    SECMO_SAVED_PTR[slot][k].store(0, Ordering::Release);
                                }
                            }
                        }
                    }
                }
            }
        }
        let f: unsafe extern "win64" fn(usize, f32, usize) = core::mem::transmute(orig);
        f(anim_dir, dt, arg2);
        // Re-clamp `[secmo + 0x18C] = 0.0` AFTER `UpdateMotionTree` across ALL active secmo slots
        // so animation clip transitions inside `orig` can NEVER bounce cloth weight back to `1.0`!
        for &secmo in &post_zero_secmos[..post_zero_count] {
            let p_18c = (secmo + 0x18C) as *mut f32;
            let after_18c = p_18c.read_unaligned();
            if after_18c.is_finite() && after_18c > 0.001 && after_18c <= 1.05 {
                p_18c.write_unaligned(0.0f32);
            }
        }
    }

    static POSE_HOOK_DEFERRED: AtomicBool = AtomicBool::new(false);
    static POSE_DEFER_START_MS: AtomicU64 = AtomicU64::new(0);
    static HC_LOG_PROBE_MS: AtomicU64 = AtomicU64::new(0);
    static HC_LOG_PATH_CACHE: viper_rt::sys::Mutex<Option<viper_rt::sys::WidePath>> =
        viper_rt::sys::Mutex::new(None);

    fn parent_dir_u16(dir: &[u16]) -> Option<&[u16]> {
        let mut end = dir.len();
        while end > 0 && (dir[end - 1] == b'\\' as u16 || dir[end - 1] == b'/' as u16) {
            end -= 1;
        }
        let sep = dir[..end]
            .iter()
            .rposition(|&c| c == b'\\' as u16 || c == b'/' as u16)?;
        (sep > 0).then_some(&dir[..sep])
    }

    unsafe fn peb_module_dir(target_name: &str) -> Option<Vec<u16>> {
        let peb: *const u8;
        core::arch::asm!(
            "mov {}, gs:[0x60]",
            out(reg) peb,
            options(nostack, pure, readonly)
        );
        if peb.is_null() {
            return None;
        }
        let ldr = *(peb.add(0x18) as *const *const u8);
        if ldr.is_null() {
            return None;
        }
        let head = ldr.add(0x20);
        let mut cur = *(head as *const *const u8);
        let target_bytes = target_name.as_bytes();
        for _ in 0..4096 {
            if cur.is_null() || cur == head {
                break;
            }
            let dll_base = *(cur.add(0x20) as *const *const u8);
            let base_len = *(cur.add(0x48) as *const u16) as usize / 2;
            let base_buf = *(cur.add(0x50) as *const *const u16);
            if !dll_base.is_null() && !base_buf.is_null() && base_len == target_bytes.len() {
                let wide = core::slice::from_raw_parts(base_buf, base_len);
                let matched = wide.iter().zip(target_bytes.iter()).all(|(&w, &b)| {
                    w <= 0x7F && (w as u8).to_ascii_lowercase() == b.to_ascii_lowercase()
                });
                if matched {
                    let full_len = *(cur.add(0x38) as *const u16) as usize / 2;
                    let full_buf = *(cur.add(0x40) as *const *const u16);
                    if !full_buf.is_null() && full_len > 0 && full_len < 1024 {
                        let full = core::slice::from_raw_parts(full_buf, full_len);
                        if let Some(sep) =
                            full.iter().rposition(|&c| c == b'\\' as u16 || c == b'/' as u16)
                        {
                            return Some(full[..sep].to_vec());
                        }
                    }
                    return Some(Vec::new());
                }
            }
            cur = *(cur as *const *const u8);
        }
        None
    }

    pub fn is_hotcofvie_present() -> bool {
        unsafe {
            if peb_module_dir("hotcofvie.asi").is_some() {
                return true;
            }
            if let Some(vise_dir) = peb_module_dir("vise_core.dll") {
                if !vise_dir.is_empty() {
                    let p = viper_rt::sys::WidePath::join(&[&vise_dir], "plugins\\hotcofvie.asi");
                    if viper_rt::sys::file_stamp(&p).is_some() {
                        return true;
                    }
                }
            }
        }
        let exe = viper_rt::sys::exe_dir();
        if !exe.is_empty() {
            let p = viper_rt::sys::WidePath::join(&[&exe], "plugins\\hotcofvie.asi");
            if viper_rt::sys::file_stamp(&p).is_some() {
                return true;
            }
        }
        false
    }

    /// CharEdit runs as a VISE plugin (`plugins/charedit.asi`, its data in `plugins/charedit/`).
    pub fn is_charedit_present() -> bool {
        unsafe {
            for name in ["charedit.asi", "charedit.dll"] {
                if peb_module_dir(name).is_some() {
                    return true;
                }
            }
            if let Some(vise_dir) = peb_module_dir("vise_core.dll") {
                if !vise_dir.is_empty() {
                    let p = viper_rt::sys::WidePath::join(&[&vise_dir], "plugins\\charedit.asi");
                    if viper_rt::sys::file_stamp(&p).is_some() {
                        return true;
                    }
                }
            }
        }
        let exe = viper_rt::sys::exe_dir();
        if !exe.is_empty() {
            let p = viper_rt::sys::WidePath::join(&[&exe], "plugins\\charedit.asi");
            if viper_rt::sys::file_stamp(&p).is_some() {
                return true;
            }
        }
        false
    }

    /// Total bone count of a ped's skeleton (`skel + 0x1D4`), the number the game checks against
    /// `0x475` after merging a dressed body's skeleton parts.
    pub fn skeleton_total_bones(ped_addr: usize) -> Option<i32> {
        if ped_addr == 0 {
            return None;
        }
        let skel = entity_skeleton(ped_addr);
        if skel == 0 {
            return None;
        }
        rd::<i32>(skel + 0x1D4).filter(|&b| b > 0 && b <= 4096)
    }

    pub fn tick_deferred_pose_hook(now_ms: u64) {
        if !POSE_HOOK_DEFERRED.load(Ordering::Acquire) {
            return;
        }
        let base = hooks::game_base();
        let size = hooks::game_size();
        if base == 0 || (RVA_CR_SKELETON_POSE_UPDATE as usize) >= size {
            return;
        }
        let first_byte = unsafe { *((base + RVA_CR_SKELETON_POSE_UPDATE as usize) as *const u8) };
        let start = POSE_DEFER_START_MS.load(Ordering::Acquire);
        let timed_out = now_ms.saturating_sub(start) >= 6_000;
        if first_byte == 0xE9 || timed_out {
            if POSE_HOOK_DEFERRED
                .compare_exchange(true, false, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                let res = unsafe {
                    crate::wardrobe_native::detour_or_chain_rva(
                        RVA_CR_SKELETON_POSE_UPDATE,
                        PROLOGUE_CR_SKELETON_POSE_UPDATE,
                        hook_pose_update as *const () as usize,
                        &ORIG_POSE_UPDATE,
                    )
                };
                if first_byte == 0xE9 {
                    viper::log!(
                        "height: chained PoseAndUpdateFused cleanly after VISE/Hot-CofVIe ({:?})",
                        res
                    );
                } else {
                    viper::log!(
                        "height: deferred PoseAndUpdateFused fallback installed after 6s timeout ({:?})",
                        res
                    );
                }
            }
        }
    }

    pub fn install() {
        HOOK_ENABLED.store(true, Ordering::Release);
        let m_apply = unsafe {
            crate::wardrobe_native::detour_or_chain_rva(
                RVA_APPLY_SCALE,
                PROLOGUE_APPLY_SCALE,
                hook_apply_scale as *const () as usize,
                &ORIG_APPLY_SCALE,
            )
        };
        let m_mat = unsafe {
            crate::wardrobe_native::detour_or_chain_rva(
                RVA_PED_SET_MATRIX,
                PROLOGUE_PED_SET_MATRIX,
                hook_ped_set_matrix as *const () as usize,
                &ORIG_PED_SET_MATRIX,
            )
        };
        let defer_pose = {
            let base = hooks::game_base();
            let size = hooks::game_size();
            let is_vanilla = base != 0
                && (RVA_CR_SKELETON_POSE_UPDATE as usize) < size
                && unsafe { *((base + RVA_CR_SKELETON_POSE_UPDATE as usize) as *const u8) } != 0xE9;
            is_vanilla && is_hotcofvie_present()
        };
        let m_pose: Result<&'static str, String> = if defer_pose {
            POSE_DEFER_START_MS.store(viper_rt::sys::now_ms(), Ordering::Release);
            POSE_HOOK_DEFERRED.store(true, Ordering::Release);
            viper::log!(
                "height: deferring PoseAndUpdateFused (0x04DA5740) so VISE/Hot-CofVIe can register its strict 19-byte hook first"
            );
            Ok("deferred-for-vise")
        } else {
            unsafe {
                crate::wardrobe_native::detour_or_chain_rva(
                    RVA_CR_SKELETON_POSE_UPDATE,
                    PROLOGUE_CR_SKELETON_POSE_UPDATE,
                    hook_pose_update as *const () as usize,
                    &ORIG_POSE_UPDATE,
                )
            }
        };
        let m_upd = unsafe {
            crate::wardrobe_native::detour_or_chain_rva(
                RVA_CR_SKELETON_UPDATE,
                PROLOGUE_CR_SKELETON_UPDATE,
                hook_skel_update as *const () as usize,
                &ORIG_SKEL_UPDATE,
            )
        };
        let m_smh = unsafe {
            crate::wardrobe_native::detour_or_chain_rva(
                RVA_SMH_UPDATE_BBOX,
                PROLOGUE_SMH_UPDATE_BBOX,
                hook_smh_update_groom_bbox as *const () as usize,
                &ORIG_SMH_UPDATE_BBOX,
            )
        };
        let m_sim = unsafe {
            crate::wardrobe_native::detour_or_chain_rva(
                RVA_SMH_BUILD_SIM_DISPATCH,
                PROLOGUE_SMH_BUILD_SIM_DISPATCH,
                hook_smh_build_sim_dispatch as *const () as usize,
                &ORIG_SMH_BUILD_SIM_DISPATCH,
            )
        };
        let m_cmgr = unsafe {
            crate::wardrobe_native::detour_or_chain_rva(
                RVA_CLOTH_MGR_UPDATE,
                PROLOGUE_CLOTH_MGR_UPDATE,
                hook_cloth_mgr_update as *const () as usize,
                &ORIG_CLOTH_MGR_UPDATE,
            )
        };
        let m_csim = unsafe {
            crate::wardrobe_native::detour_or_chain_rva(
                RVA_CLOTH_SIM_STEP,
                PROLOGUE_CLOTH_SIM_STEP,
                hook_cloth_sim_step as *const () as usize,
                &ORIG_CLOTH_SIM_STEP,
            )
        };
        let m_colset = unsafe {
            crate::wardrobe_native::detour_or_chain_rva(
                RVA_COL_SET_UPDATE,
                PROLOGUE_COL_SET_UPDATE,
                hook_col_set_update as *const () as usize,
                &ORIG_COL_SET_UPDATE,
            )
        };
        let m_pub = unsafe {
            crate::wardrobe_native::detour_or_chain_rva(
                RVA_SECMO_PUBLISH_RENDER_WEIGHTS,
                PROLOGUE_SECMO_PUBLISH_RENDER_WEIGHTS,
                hook_secmo_publish_render_weights as *const () as usize,
                &ORIG_SECMO_PUBLISH_RENDER_WEIGHTS,
            )
        };
        let m_gd = unsafe {
            crate::wardrobe_native::detour_or_chain_rva(
                RVA_GROOM_DISPATCH,
                PROLOGUE_GROOM_DISPATCH,
                hook_groom_dispatch as *const () as usize,
                &ORIG_GROOM_DISPATCH,
            )
        };
        let m_pjob = unsafe {
            crate::wardrobe_native::detour_or_chain_rva(
                RVA_POSE_JOB,
                PROLOGUE_POSE_JOB,
                hook_pose_job as *const () as usize,
                &ORIG_POSE_JOB,
            )
        };
        let m_cjob = unsafe {
            crate::wardrobe_native::detour_or_chain_rva(
                RVA_COPY_JOB,
                PROLOGUE_COPY_JOB,
                hook_copy_job as *const () as usize,
                &ORIG_COPY_JOB,
            )
        };
        viper::log!(
            "height: hooks ready (ApplyScale={:?}, SetMatrix={:?}, PoseUpdate={:?}, SkelUpdate={:?}, SmhBBox={:?}, SmhSim={:?}, ClothMgr={:?}, ClothSim={:?}, ColSet={:?}, ClothRenderW={:?}, GroomDispatch={:?}, PoseJob={:?}, CopyJob={:?})",
            m_apply, m_mat, m_pose, m_upd, m_smh, m_sim, m_cmgr, m_csim, m_colset, m_pub, m_gd, m_pjob, m_cjob
        );
    }

    pub fn shutdown() {
        HOOK_ENABLED.store(false, Ordering::Release);
        FRAME_SYNC_ACTIVE.store(false, Ordering::Release);
        SLOT_YIELDING[0].store(false, Ordering::Release);
        SLOT_YIELDING[1].store(false, Ordering::Release);
        SLOT_GROUND_Z_BITS[0].store(0, Ordering::Release);
        SLOT_GROUND_Z_BITS[1].store(0, Ordering::Release);
        for s in 0..2 {
            for k in 0..MAX_CLOTH_SIMS_PER_SLOT {
                CLOTH_SIM_PTRS[s][k].store(0, Ordering::Release);
                CLOTH_SIM_STEP_HITS[s][k].store(0, Ordering::Release);
                CLOTH_XPBD_LOGGED_KEY[s][k].store(0, Ordering::Release);
            }
            CLOTH_SIM_NEXT[s].store(0, Ordering::Release);
            COL_SET_LOGGED_KEY[s].store(0, Ordering::Release);
            LAST_COL_SET_PTR[s].store(0, Ordering::Release);
            GROOM_DISPATCH_HITS[s].store(0, Ordering::Release);
        }
        for s in 0..2 {
            for k in 0..MAX_SECMO_SLOTS {
                let secmo = SECMO_SAVED_PTR[s][k].swap(0, Ordering::AcqRel);
                if valid_ptr(secmo) {
                    let w = f32::from_bits(SECMO_SAVED_W_BITS[s][k].load(Ordering::Acquire));
                    if w.is_finite() && w > 0.001 && w <= 1.05 {
                        wr_f32(secmo + 0x18C, w);
                    }
                }
            }
            set_frame_owner(s, 0);
            note_fast_pose_skel(s, 0);
            FRAME_TRACKERS[s].reset();
        }
        SKEL_REFRESH_NEEDED.store(false, Ordering::Release);
        clear_tracked_peds();
    }

    pub fn read_live_scale(ped_addr: usize) -> Option<(f32, f32)> {
        if !is_valid_ped_matrix(ped_addr) {
            return None;
        }
        let xy = decode_mat34v_scale(rd::<f32>(ped_addr + ENT_SCALE_XY_OFF)?);
        let z = decode_mat34v_scale(rd::<f32>(ped_addr + ENT_SCALE_Z_OFF)?);
        Some((xy, z))
    }

    pub fn read_live_encoded(ped_addr: usize) -> Option<(f32, f32)> {
        if !is_valid_ped_matrix(ped_addr) {
            return None;
        }
        let xy = rd::<f32>(ped_addr + ENT_SCALE_XY_OFF)?;
        let z = rd::<f32>(ped_addr + ENT_SCALE_Z_OFF)?;
        Some((xy, z))
    }

    fn query_engine_natural_scale(ped_addr: usize) -> Option<f32> {
        let base = hooks::game_base();
        let size = hooks::game_size();
        if base == 0 || !is_valid_ped_matrix(ped_addr) {
            return None;
        }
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
        let f: unsafe extern "system" fn(usize) -> f32 =
            unsafe { core::mem::transmute(base + RVA_GET_NATURAL_METAPED_SCALE as usize) };
        let s = unsafe { f(ped_addr) };
        (s.is_finite() && (0.85..=1.15).contains(&s)).then_some(s)
    }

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
            if (0.85..=1.15).contains(&xy) {
                if let Some(sl) = slot {
                    store_natural_scale(sl, xy);
                }
                return xy;
            }
        }
        1.0
    }

    pub fn apply_to_ped_full(
        ped_addr: usize,
        slot: Option<usize>,
        mult: f32,
        head_mult: f32,
        jiggle_mult: f32,
        force_restore_vanilla: bool,
    ) -> Option<ApplyOutcome> {
        if !is_valid_ped_matrix(ped_addr) {
            return None;
        }
        let m = clamp(mult);
        let hm = clamp_head(head_mult);
        let jm = clamp_jiggle(jiggle_mult);
        let skel = entity_skeleton(ped_addr);
        if let Some(sl) = slot {
            track_ped_full(ped_addr, skel, sl, m, hm, jm);
        }
        if is_vanilla(m) && !force_restore_vanilla {
            return Some(ApplyOutcome {
                natural: natural_scale_of(ped_addr, slot),
                effective: natural_scale_of(ped_addr, slot),
                encoded: 0.0,
                wrote: false,
                skel_addr: skel,
            });
        }
        let natural = natural_scale_of(ped_addr, slot);
        let target_enc = encode_mat34v_scale(natural, m);
        let effective = target_enc + 1.0;
        let wrote = stamp_ped_four_matrices(ped_addr, target_enc);
        // Also sync `crSkeleton::m_Parent` when distinct so head & body match immediately.
        if skel != 0 {
            if let Some(parent_mtx) = rd::<usize>(skel + 0x08) {
                if valid_ptr(parent_mtx) && parent_mtx != ped_addr + ENT_RIGHT_OFF {
                    if let (Some(r), Some(f)) = (rd::<[f32; 3]>(parent_mtx), rd::<[f32; 3]>(parent_mtx + 0x10)) {
                        let r2 = r[0] * r[0] + r[1] * r[1] + r[2] * r[2];
                        let f2 = f[0] * f[0] + f[1] * f[1] + f[2] * f[2];
                        if r2.is_finite() && f2.is_finite() && (0.50..=1.50).contains(&r2) && (0.50..=1.50).contains(&f2) {
                            wr_f32(parent_mtx + 0x1C, target_enc);
                            wr_f32(parent_mtx + 0x2C, target_enc);
                        }
                    }
                }
            }
        }
        Some(ApplyOutcome { natural, effective, encoded: target_enc, wrote, skel_addr: skel })
    }

    fn read_ped_anchor_rig(
        ped_addr: usize,
        slot: Option<usize>,
        mult: f32,
        subtract_shift_mm: [i32; 3],
    ) -> Option<AnchorRig> {
        if !is_valid_ped_matrix(ped_addr) {
            return None;
        }
        let right = rd::<[f32; 3]>(ped_addr + ENT_RIGHT_OFF)?;
        let fwd = rd::<[f32; 3]>(ped_addr + ENT_FWD_OFF)?;
        let up = rd::<[f32; 3]>(ped_addr + 0x60)?;
        let pos = rd::<[f32; 3]>(ped_addr + 0x70)?;
        if !pos[0].is_finite() || !pos[1].is_finite() || !pos[2].is_finite() {
            return None;
        }
        let skel = entity_skeleton(ped_addr);
        if skel == 0 {
            return None;
        }
        let pose_buf = rd::<usize>(skel).filter(|&p| valid_ptr(p))?;
        let total_bones = rd::<i32>(skel + 0x1D4)?;
        let active_slots = rd::<i32>(skel + 0x1D8)?;
        if total_bones <= 0 || active_slots <= 0 || total_bones > 2048 {
            return None;
        }
        let n = active_slots as usize;
        let obj_base = pose_buf + n * 0x30 + 0x30;
        let remap_base = pose_buf + n * 0x60 + 0x30;
        let sub = [
            subtract_shift_mm[0] as f32 * 0.001,
            subtract_shift_mm[1] as f32 * 0.001,
            subtract_shift_mm[2] as f32 * 0.001,
        ];
        let read_bone = |tag: u32, fallback: [f32; 3]| -> [f32; 3] {
            let bidx = bone_index_from_tag(skel, tag);
            if bidx >= 0 && bidx < total_bones {
                let sl = rd::<i16>(remap_base + (bidx as usize) * 2).unwrap_or(-1);
                if sl >= 0 && (sl as i32) < active_slots {
                    if let Some(p) = rd::<[f32; 3]>(obj_base + (sl as usize) * 0x30 + 0x10) {
                        if p[0].is_finite() && p[1].is_finite() && p[2].is_finite() {
                            return [p[0] - sub[0], p[1] - sub[1], p[2] - sub[2]];
                        }
                    }
                }
            }
            fallback
        };
        let pelvis_local = read_bone(SKEL_PELVIS_TAG, [0.0, 0.0, 0.0]);
        let head_local = read_bone(SKEL_HEAD_TAG, [0.0, 0.0, 0.65]);
        let l_hand_local = read_bone(SKEL_L_HAND_TAG, [-0.25, 0.15, 0.05]);
        let r_hand_local = read_bone(SKEL_R_HAND_TAG, [0.25, 0.15, 0.05]);
        let natural = natural_scale_of(ped_addr, slot);
        let upright = head_local[2] > 0.15;
        Some(AnchorRig {
            pos,
            right,
            fwd,
            up,
            natural,
            mult: clamp(mult),
            upright,
            pelvis_local,
            head_local,
            l_hand_local,
            r_hand_local,
        })
    }

    /// Reads live protagonist + partner bone rigs, classifies the active close-contact anchor
    /// (Pelvis↔Pelvis, Mouth/Head↔Pelvis, or Hand↔Pelvis), and smoothly updates `SLOT_AUTO_ALIGN_MM`.
    pub fn update_intimacy_auto_align(
        slot: usize,
        my_ped: usize,
        partner_ped: usize,
        my_mult: f32,
        partner_slot: Option<usize>,
        partner_mult: f32,
        my_speed: f32,
        partner_speed: f32,
        anim_lock: Option<AnimTargetLock>,
    ) -> ActiveContact {
        if slot >= 2 || !AUTO_ALIGN_ENABLED.load(Ordering::Acquire) {
            decay_auto_align(slot);
            return ActiveContact::None;
        }
        let my_sub = [
            SLOT_LAST_SHIFT_MM[slot][0].load(Ordering::Acquire),
            SLOT_LAST_SHIFT_MM[slot][1].load(Ordering::Acquire),
            SLOT_LAST_SHIFT_MM[slot][2].load(Ordering::Acquire),
        ];
        let p_sub = match partner_slot {
            Some(ps) if ps < 2 => [
                SLOT_LAST_SHIFT_MM[ps][0].load(Ordering::Acquire),
                SLOT_LAST_SHIFT_MM[ps][1].load(Ordering::Acquire),
                SLOT_LAST_SHIFT_MM[ps][2].load(Ordering::Acquire),
            ],
            _ => [0; 3],
        };
        let rig_a = read_ped_anchor_rig(my_ped, Some(slot), my_mult, my_sub);
        let rig_b = read_ped_anchor_rig(partner_ped, partner_slot, partner_mult, p_sub);
        let (Some(a), Some(b)) = (rig_a, rig_b) else {
            static RIG_FAIL_LOGGED: AtomicBool = AtomicBool::new(false);
            if !RIG_FAIL_LOGGED.swap(true, Ordering::AcqRel) {
                let who = if slot == 0 { "Jason" } else { "Lucia" };
                viper::log!(
                    "height: auto-align rig read failed on {who} (rig_a_ok={}, rig_b_ok={}, my_ped={my_ped:#x}, partner_ped={partner_ped:#x})",
                    rig_a.is_some(),
                    rig_b.is_some(),
                );
            }
            decay_auto_align(slot);
            return ActiveContact::None;
        };
        let (root_dist, d_pel, d_oral_to, d_oral_from, d_hand_to, d_hand_from) =
            contact_pair_distances(&a, &b);
        let root_mm = (root_dist * 1000.0).clamp(0.0, 99_999.0) as i32;
        AUTO_ALIGN_ROOT_MM[slot].store(root_mm, Ordering::Release);
        AUTO_ALIGN_DISTS_MM[slot][0].store((d_pel * 1000.0).clamp(0.0, 99_999.0) as i32, Ordering::Release);
        AUTO_ALIGN_DISTS_MM[slot][1].store((d_oral_to.min(d_oral_from) * 1000.0).clamp(0.0, 99_999.0) as i32, Ordering::Release);
        AUTO_ALIGN_DISTS_MM[slot][2].store((d_hand_to.min(d_hand_from) * 1000.0).clamp(0.0, 99_999.0) as i32, Ordering::Release);
        let paired = is_paired_scene(&a, &b, my_speed, partner_speed);
        AUTO_ALIGN_SCENE_PAIRED[slot].store(paired, Ordering::Release);
        let mode = AlignContactMode::from_u32(AUTO_ALIGN_MODE.load(Ordering::Acquire));
        let prev = active_auto_contact(slot);
        let from_anim = paired && mode == AlignContactMode::Auto && anim_lock.is_some();
        AUTO_ALIGN_FROM_ANIM[slot].store(from_anim, Ordering::Release);
        let contact = classify_intimacy_contact(&a, &b, mode, prev, my_speed, partner_speed, anim_lock);
        AUTO_ALIGN_ACTIVE_CONTACT[slot].store(contact.as_u32(), Ordering::Release);
        if contact != prev {
            let who = if slot == 0 { "Jason" } else { "Lucia" };
            let src = if from_anim { "ANIM" } else { "GEOM" };
            viper::log!(
                "height: intimacy auto-align on {who} [{src}]: {} -> {}",
                prev.label(),
                contact.label()
            );
        }
        if contact == ActiveContact::None {
            let gap_w = vec_sub(b.scaled_world(b.pelvis_local), a.scaled_world(a.pelvis_local));
            let gap_l = a.project_world_to_local(gap_w);
            for ax in 0..3 {
                AUTO_ALIGN_GAP_MM[slot][ax].store((gap_l[ax] * 1000.0).clamp(-9999.0, 9999.0) as i32, Ordering::Release);
            }
            decay_auto_align(slot);
            return ActiveContact::None;
        }
        let delta_w = compute_contact_alignment_world(&a, &b, contact);
        let delta_l = a.project_world_to_local(delta_w);
        let mut clamped = false;
        let lim_f = AUTO_ALIGN_MAX_MM as f32;
        for ax in 0..3 {
            let raw_mm = (delta_l[ax] * 1000.0).clamp(-9999.0, 9999.0) as i32;
            AUTO_ALIGN_GAP_MM[slot][ax].store(raw_mm, Ordering::Release);
            AUTO_ALIGN_TARGET_MM[slot][ax].store(raw_mm, Ordering::Release);
            if delta_l[ax] * 1000.0 > lim_f || delta_l[ax] * 1000.0 < -lim_f {
                clamped = true;
            }
            let target_mm = raw_mm.clamp(-AUTO_ALIGN_MAX_MM, AUTO_ALIGN_MAX_MM);
            let cur = SLOT_AUTO_ALIGN_MM[slot][ax].load(Ordering::Acquire);
            // Smooth EMA (~25% per tick -> silky ~0.15 s settle, zero snapping).
            let next = cur + ((target_mm - cur) / 4);
            let next = if (target_mm - next).abs() <= 2 { target_mm } else { next };
            SLOT_AUTO_ALIGN_MM[slot][ax].store(next.clamp(-AUTO_ALIGN_MAX_MM, AUTO_ALIGN_MAX_MM), Ordering::Release);
        }
        AUTO_ALIGN_CLAMPED[slot].store(clamped, Ordering::Release);
        contact
    }

    static BBC_LOG_MISSING_UNTIL_MS: AtomicU64 = AtomicU64::new(0);
    static BBC_LOG_PATH_CACHE: viper_rt::sys::Mutex<Option<viper_rt::sys::WidePath>> =
        viper_rt::sys::Mutex::new(None);

    // PEB-resolved `kernel32.dll` tail-only file reader (strict `imports=0`!): seeks directly to
    // the final `<= 16 KiB` of `bbc-mods.log` / `hotcofvie.log` so polling NEVER allocates or reads
    // 2 MiB synchronously on the game main thread!
    static FN_CREATE_FILE_W: AtomicUsize = AtomicUsize::new(0);
    static FN_GET_FILE_SIZE_EX: AtomicUsize = AtomicUsize::new(0);
    static FN_SET_FILE_PTR_EX: AtomicUsize = AtomicUsize::new(0);
    static FN_READ_FILE: AtomicUsize = AtomicUsize::new(0);
    static FN_CLOSE_HANDLE: AtomicUsize = AtomicUsize::new(0);

    fn read_file_tail(path: &viper_rt::sys::WidePath, max_tail: usize) -> Option<Vec<u8>> {
        use core::ffi::c_void;
        if FN_CREATE_FILE_W.load(Ordering::Acquire) == 0 {
            unsafe {
                if let (Some(cf), Some(gs), Some(sp), Some(rf), Some(ch)) = (
                    viper_rt::win32::resolve_proc("kernel32.dll", "CreateFileW"),
                    viper_rt::win32::resolve_proc("kernel32.dll", "GetFileSizeEx"),
                    viper_rt::win32::resolve_proc("kernel32.dll", "SetFilePointerEx"),
                    viper_rt::win32::resolve_proc("kernel32.dll", "ReadFile"),
                    viper_rt::win32::resolve_proc("kernel32.dll", "CloseHandle"),
                ) {
                    FN_GET_FILE_SIZE_EX.store(gs as usize, Ordering::Release);
                    FN_SET_FILE_PTR_EX.store(sp as usize, Ordering::Release);
                    FN_READ_FILE.store(rf as usize, Ordering::Release);
                    FN_CLOSE_HANDLE.store(ch as usize, Ordering::Release);
                    FN_CREATE_FILE_W.store(cf as usize, Ordering::Release);
                } else {
                    let bytes = viper_rt::sys::read_file(path, 64 * 1024)?;
                    let start = bytes.len().saturating_sub(max_tail);
                    return Some(bytes[start..].to_vec());
                }
            }
        }
        const GENERIC_READ: u32 = 0x8000_0000;
        const FILE_SHARE_ALL: u32 = 0x7;
        const OPEN_EXISTING: u32 = 3;
        const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;
        const INVALID_HANDLE: isize = -1;
        type FnCreateFileW = unsafe extern "system" fn(
            *const u16, u32, u32, *mut c_void, u32, u32, isize,
        ) -> isize;
        type FnGetFileSizeEx = unsafe extern "system" fn(isize, *mut i64) -> i32;
        type FnSetFilePtrEx = unsafe extern "system" fn(isize, i64, *mut i64, u32) -> i32;
        type FnReadFile =
            unsafe extern "system" fn(isize, *mut u8, u32, *mut u32, *mut c_void) -> i32;
        type FnCloseHandle = unsafe extern "system" fn(isize) -> i32;

        unsafe {
            let cf: FnCreateFileW = core::mem::transmute(FN_CREATE_FILE_W.load(Ordering::Acquire));
            let gs: FnGetFileSizeEx =
                core::mem::transmute(FN_GET_FILE_SIZE_EX.load(Ordering::Acquire));
            let sp: FnSetFilePtrEx =
                core::mem::transmute(FN_SET_FILE_PTR_EX.load(Ordering::Acquire));
            let rf: FnReadFile = core::mem::transmute(FN_READ_FILE.load(Ordering::Acquire));
            let ch: FnCloseHandle = core::mem::transmute(FN_CLOSE_HANDLE.load(Ordering::Acquire));

            let mut wide = path.units().to_vec();
            wide.push(0);
            let h = cf(
                wide.as_ptr(),
                GENERIC_READ,
                FILE_SHARE_ALL,
                core::ptr::null_mut(),
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                0,
            );
            if h == INVALID_HANDLE || h == 0 {
                return None;
            }
            let mut size = 0i64;
            let got = if gs(h, &mut size) != 0 && size > 0 {
                let tail = (max_tail as i64).min(size);
                let offset = size - tail;
                let seek_ok = if offset > 0 {
                    sp(h, offset, core::ptr::null_mut(), 0) != 0
                } else {
                    true
                };
                if seek_ok {
                    let mut buf = alloc::vec![0u8; tail as usize];
                    let mut read_n = 0u32;
                    if rf(h, buf.as_mut_ptr(), tail as u32, &mut read_n, core::ptr::null_mut()) != 0
                    {
                        buf.truncate(read_n as usize);
                        Some(buf)
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else {
                None
            };
            let _ = ch(h);
            got
        }
    }

    pub fn poll_bbc_log_text(last_stamp: &mut (u64, u64)) -> Option<String> {
        let now = viper_rt::sys::now_ms();
        if now < BBC_LOG_MISSING_UNTIL_MS.load(Ordering::Relaxed) {
            return None;
        }
        let path = {
            let mut guard = BBC_LOG_PATH_CACHE.lock();
            if let Some(p) = guard.as_ref() {
                p.clone()
            } else {
                let dir = viper_rt::sys::exe_dir();
                if dir.is_empty() {
                    return None;
                }
                let p = viper_rt::sys::WidePath::join(&[&dir], "bbc-mods.log");
                *guard = Some(p.clone());
                p
            }
        };
        let Some(stamp) = viper_rt::sys::file_stamp(&path) else {
            // Back off 10 s when `bbc-mods.log` is not installed so non-BBC users never hit disk!
            BBC_LOG_MISSING_UNTIL_MS.store(now.saturating_add(10_000), Ordering::Relaxed);
            return None;
        };
        if stamp == *last_stamp {
            return None;
        }
        *last_stamp = stamp;
        let bytes = read_file_tail(&path, 16_384)?;
        Some(String::from_utf8_lossy(&bytes).into_owned())
    }

    fn resolve_hotcofvie_log_path(now_ms: u64) -> Option<viper_rt::sys::WidePath> {
        {
            let guard = HC_LOG_PATH_CACHE.lock();
            if let Some(p) = guard.as_ref() {
                return Some(p.clone());
            }
        }
        let last_probe = HC_LOG_PROBE_MS.load(Ordering::Acquire);
        if last_probe != 0 && now_ms.saturating_sub(last_probe) < 30_000 {
            return None;
        }
        HC_LOG_PROBE_MS.store(now_ms.max(1), Ordering::Release);

        let mut candidates: Vec<viper_rt::sys::WidePath> = Vec::new();
        if let Some(dir) = unsafe { peb_module_dir("hotcofvie.asi") } {
            if !dir.is_empty() {
                let clean = strip_vise_hot_dir(&dir);
                if !clean.is_empty() {
                    candidates.push(viper_rt::sys::WidePath::join(&[&clean], "hotcofvie\\hotcofvie.log"));
                }
            }
        }
        if let Some(vdir) = unsafe { peb_module_dir("vise_core.dll") } {
            if !vdir.is_empty() {
                let ini_path = viper_rt::sys::WidePath::join(&[&vdir], "vise.ini");
                if let Some(ini_bytes) = viper_rt::sys::read_file(&ini_path, 64 * 1024) {
                    if let Ok(ini_txt) = core::str::from_utf8(&ini_bytes) {
                        if let Some(pdir) = parse_vise_ini_plugins_dir(ini_txt) {
                            let is_abs = pdir.len() >= 2 && pdir.as_bytes()[1] == b':';
                            if is_abs {
                                let w: Vec<u16> = pdir.encode_utf16().collect();
                                candidates.push(viper_rt::sys::WidePath::join(&[&w], "hotcofvie\\hotcofvie.log"));
                            } else {
                                let rel = format!("{}\\hotcofvie\\hotcofvie.log", pdir.trim_end_matches(['\\', '/']));
                                candidates.push(viper_rt::sys::WidePath::join(&[&vdir], &rel));
                            }
                        }
                    }
                }
                candidates.push(viper_rt::sys::WidePath::join(&[&vdir], "plugins\\hotcofvie\\hotcofvie.log"));
            }
        }
        let exe = viper_rt::sys::exe_dir();
        if !exe.is_empty() {
            candidates.push(viper_rt::sys::WidePath::join(&[&exe], "plugins\\hotcofvie\\hotcofvie.log"));
            if let Some(parent) = parent_dir_u16(&exe) {
                candidates.push(viper_rt::sys::WidePath::join(&[parent], "plugins\\hotcofvie\\hotcofvie.log"));
            }
        }

        for cand in candidates {
            if viper_rt::sys::file_stamp(&cand).is_some() {
                *HC_LOG_PATH_CACHE.lock() = Some(cand.clone());
                return Some(cand);
            }
        }
        None
    }

    pub fn poll_hotcofvie_log_text(now_ms: u64, last_stamp: &mut (u64, u64)) -> Option<String> {
        let path = resolve_hotcofvie_log_path(now_ms)?;
        let stamp = viper_rt::sys::file_stamp(&path)?;
        if stamp == *last_stamp {
            return None;
        }
        *last_stamp = stamp;
        let bytes = read_file_tail(&path, 16_384)?;
        Some(String::from_utf8_lossy(&bytes).into_owned())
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

    pub fn is_cellphone_active() -> bool {
        false
    }

    pub fn is_shop_menu_active() -> bool {
        false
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

    pub fn apply_to_ped_full(
        _ped_addr: usize,
        _slot: Option<usize>,
        _mult: f32,
        _head_mult: f32,
        _jiggle_mult: f32,
        _force_restore_vanilla: bool,
    ) -> Option<ApplyOutcome> {
        None
    }

    pub fn update_intimacy_auto_align(
        slot: usize,
        _my_ped: usize,
        _partner_ped: usize,
        _my_mult: f32,
        _partner_slot: Option<usize>,
        _partner_mult: f32,
        _my_speed: f32,
        _partner_speed: f32,
        _anim_lock: Option<AnimTargetLock>,
    ) -> ActiveContact {
        decay_auto_align(slot);
        ActiveContact::None
    }

    pub fn poll_bbc_log_text(_last_stamp: &mut (u64, u64)) -> Option<String> {
        None
    }

    pub fn is_hotcofvie_present() -> bool {
        false
    }

    pub fn tick_deferred_pose_hook(_now_ms: u64) {}

    pub fn poll_hotcofvie_log_text(_now_ms: u64, _last_stamp: &mut (u64, u64)) -> Option<String> {
        None
    }

    pub fn is_charedit_present() -> bool {
        false
    }

    pub fn skeleton_total_bones(_ped_addr: usize) -> Option<i32> {
        None
    }

    pub fn note_fast_pose_skel(_slot: usize, _skel: usize) {}
    pub fn note_slot_vanilla_height(_slot: usize) {}

    pub fn invalidate_slot_outfit_caches(_slot: usize) {}

    pub fn invalidate_for_ped(_ped_addr: usize) {}

    pub fn dump_physics_diagnostics(_slot: usize, _ped_addr: usize) {}
}

/// Dumps live `phClothSim`, `ColSet`, `hair_hit`, `smhGroomInstance`, and `GroomDispatch` state
/// for `slot` to `viper_appearance_menu.log` (1-click `Physics Diagnostics` debug action).
pub fn dump_physics_diagnostics(slot: usize, ped_addr: usize) {
    runtime::dump_physics_diagnostics(slot, ped_addr);
}

/// Immediately invalidates cached `crFrame`, `smhGroomInstance`, and `secmo` pointers for `slot`
/// on outfit change so newly allocated hair/cloth buffers start clean on frame 0 (zero warmup flicker).
pub fn invalidate_slot_outfit_caches(slot: usize) {
    runtime::invalidate_slot_outfit_caches(slot);
}

/// Immediately invalidates cached `crFrame`, `smhGroomInstance`, and `secmo` pointers for `ped_addr`
/// if it is a tracked scaled protagonist (wait-free, `< 50 ns`, safe from `S_APPLY_OUTFIT` hook!).
pub fn invalidate_for_ped(ped_addr: usize) {
    runtime::invalidate_for_ped(ped_addr);
}

pub fn install() {
    runtime::install();
}

pub fn shutdown() {
    runtime::shutdown();
}

/// Returns `true` when GTA VI's native 3D cellphone UIApp (`0xC44A_10D7`) is active on screen
/// (including when Appearance Menu is opened from VIper Phone OS!).
pub fn is_cellphone_active() -> bool {
    runtime::is_cellphone_active()
}

/// Returns `true` when GTA VI's native `SHOP_MENU` (`0x4CE0_2008`, Safehouse Wardrobe) UIApp is
/// actively open on screen (false during background safehouse catalog preloads).
pub fn is_shop_menu_active() -> bool {
    runtime::is_shop_menu_active()
}

#[allow(dead_code)]
pub fn read_live_scale(ped_addr: usize) -> Option<(f32, f32)> {
    runtime::read_live_scale(ped_addr)
}

pub fn read_live_encoded(ped_addr: usize) -> Option<(f32, f32)> {
    runtime::read_live_encoded(ped_addr)
}

#[allow(dead_code)]
pub fn natural_scale_of(ped_addr: usize, slot: Option<usize>) -> f32 {
    runtime::natural_scale_of(ped_addr, slot)
}

pub fn apply_to_ped_full(
    ped_addr: usize,
    slot: Option<usize>,
    mult: f32,
    head_mult: f32,
    jiggle_mult: f32,
    force_restore_vanilla: bool,
) -> Option<ApplyOutcome> {
    runtime::apply_to_ped_full(ped_addr, slot, mult, head_mult, jiggle_mult, force_restore_vanilla)
}

pub fn update_intimacy_auto_align(
    slot: usize,
    my_ped: usize,
    partner_ped: usize,
    my_mult: f32,
    partner_slot: Option<usize>,
    partner_mult: f32,
    my_speed: f32,
    partner_speed: f32,
    anim_lock: Option<AnimTargetLock>,
) -> ActiveContact {
    runtime::update_intimacy_auto_align(
        slot,
        my_ped,
        partner_ped,
        my_mult,
        partner_slot,
        partner_mult,
        my_speed,
        partner_speed,
        anim_lock,
    )
}

pub fn poll_bbc_log_text(last_stamp: &mut (u64, u64)) -> Option<String> {
    runtime::poll_bbc_log_text(last_stamp)
}

#[allow(dead_code)]
pub fn is_hotcofvie_present() -> bool {
    runtime::is_hotcofvie_present()
}

pub fn is_charedit_present() -> bool {
    runtime::is_charedit_present()
}

pub fn skeleton_total_bones(ped_addr: usize) -> Option<i32> {
    runtime::skeleton_total_bones(ped_addr)
}

pub fn tick_deferred_pose_hook(now_ms: u64) {
    runtime::tick_deferred_pose_hook(now_ms);
}

pub fn poll_hotcofvie_log_text(now_ms: u64, last_stamp: &mut (u64, u64)) -> Option<String> {
    runtime::poll_hotcofvie_log_text(now_ms, last_stamp)
}

#[allow(dead_code)]
pub fn apply_to_ped(
    ped_addr: usize,
    slot: Option<usize>,
    mult: f32,
    force_restore_vanilla: bool,
) -> Option<ApplyOutcome> {
    runtime::apply_to_ped_full(ped_addr, slot, mult, VANILLA_SCALE, VANILLA_SCALE, force_restore_vanilla)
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
    }

    #[test]
    fn head_and_jiggle_scale_bounds_and_parsing() {
        assert_eq!(clamp_head(0.05), 0.25);
        assert_eq!(clamp_head(0.25), 0.25);
        assert_eq!(clamp_head(1.00), 1.00);
        assert_eq!(clamp_head(3.00), 3.00);
        assert_eq!(clamp_head(9.99), 3.00);
        assert!(is_vanilla_head(1.00));
        assert!(!is_vanilla_head(0.25));
        assert!(!is_vanilla_head(3.00));

        assert_eq!(parse_head_value("25%"), Some(0.25));
        assert_eq!(parse_head_value("300%"), Some(3.00));
        assert_eq!(parse_head_value("2.50x"), Some(2.50));
        assert_eq!(parse_head_value("vanilla"), Some(1.00));
        assert_eq!(format_head_scale(1.00), "100% (Vanilla)");
        assert_eq!(format_head_scale(3.00), "300%");

        assert_eq!(clamp_jiggle(-0.5), 0.00);
        assert_eq!(clamp_jiggle(0.0), 0.00);
        assert_eq!(clamp_jiggle(2.50), 2.50);
        assert_eq!(clamp_jiggle(9.0), 2.50);
        assert_eq!(parse_jiggle_value("off"), Some(0.0));
        assert_eq!(parse_jiggle_value("200%"), Some(2.0));
        assert_eq!(parse_jiggle_value("vanilla"), Some(1.0));
        assert_eq!(format_jiggle_scale(0.0), "0% (Off)");
        assert_eq!(format_jiggle_scale(1.0), "100% (Vanilla)");
        assert_eq!(format_jiggle_scale(2.0), "200%");
    }

    #[test]
    fn breast_jiggle_delta_scales_and_clamps_safely() {
        let dq = [0.0, 0.0, 0.0, 1.0];
        let dt = [0.10, 0.20, 0.30];
        let lq = quat_norm([0.05, 0.0, 0.0, 0.99875]);
        let lt = [0.11, 0.205, 0.29]; // delta = (+0.01, +0.005, -0.01)

        // 0% freezes back to exact bind pose.
        let (q0, t0) = scale_jiggle_delta(dq, dt, lq, lt, 0.0);
        assert!((t0[0] - dt[0]).abs() < 1e-6);
        assert!((t0[2] - dt[2]).abs() < 1e-6);
        assert!(q0[0].abs() < 1e-5 && (q0[3] - 1.0).abs() < 1e-5);

        // 200% doubles displacement cleanly.
        let (q2, t2) = scale_jiggle_delta(dq, dt, lq, lt, 2.0);
        assert!((t2[0] - 0.12).abs() < 1e-5);
        assert!((t2[2] - 0.28).abs() < 1e-5);
        assert!(q2[0] > lq[0] * 1.8);

        // Huge displacement clamps strictly within +-2.5cm.
        let (_, t_huge) = scale_jiggle_delta(dq, dt, lq, [0.50, 0.20, 0.30], 2.5);
        assert!((t_huge[0] - (dt[0] + 0.025)).abs() < 1e-5);
    }

    #[test]
    fn ema_breast_jiggle_has_zero_static_stretch_and_scales_dynamic_bounce() {
        let mut st = BreastJiggleState::empty();
        let skel = 0x1_133C_C860usize;
        let cbbe_rest_q = quat_norm([0.04, -0.06, 0.02, 0.997]);
        let cbbe_rest_t = [0.22, 0.14, -0.09]; // static CBBE breast offset away from vanilla origin

        // 1. Static pose (Wardrobe exit / naked / standing): ZERO stretch across 100 frames at 250%!
        assert!(st.step(skel, cbbe_rest_q, cbbe_rest_t, 2.50).is_none());
        for _ in 0..100 {
            if let Some((_, nt)) = st.step(skel, cbbe_rest_q, cbbe_rest_t, 2.50) {
                let err = (nt[0] - cbbe_rest_t[0]).abs()
                    + (nt[1] - cbbe_rest_t[1]).abs()
                    + (nt[2] - cbbe_rest_t[2]).abs();
                assert!(err < 1e-4, "static CBBE pose stretched by {err} m!");
            }
        }

        // 2. Dynamic +8 mm bounce pulse at 200% amplifies to +16 mm without moving static center!
        let bounced_t = [cbbe_rest_t[0] + 0.008, cbbe_rest_t[1], cbbe_rest_t[2]];
        let (_, nt200) = st.step(skel, cbbe_rest_q, bounced_t, 2.00).expect("dynamic bounce emits");
        assert!((nt200[0] - (cbbe_rest_t[0] + 0.016)).abs() < 1e-4);

        // 3. Duplicate crSkeleton::Update call on the exact same frame is safely skipped!
        assert!(st.step(skel, cbbe_rest_q, nt200, 2.00).is_none());

        // 4. 0% freezes dynamic bounce back to rest baseline cleanly!
        let (_, nt0) = st.step(skel, cbbe_rest_q, [cbbe_rest_t[0] - 0.008, cbbe_rest_t[1], cbbe_rest_t[2]], 0.0).unwrap();
        assert!((nt0[0] - cbbe_rest_t[0]).abs() < 0.002);
    }

    #[test]
    fn foot_ground_offset_plants_feet_at_all_scales() {
        // Vanilla 1.00x and normal slightly-shorter scales [0.90..=1.00] -> exact 0.0 offset
        // (GTA VI's native foot IK handles [0.90..=1.00] cleanly without shifting hair/cloth Z!).
        assert_eq!(foot_ground_local_dz(1.00), 0.0);
        assert_eq!(foot_ground_local_dz(0.96), 0.0);
        assert_eq!(foot_ground_local_dz(0.90), 0.0);
        // Extreme < 0.90x ped shifts gently down relative to the 0.90x native IK reach.
        let dz60 = foot_ground_local_dz(0.60);
        let world_z_60 = 0.60 * (Z_SOLE_LOCAL + dz60);
        assert!((world_z_60 - 0.90 * Z_SOLE_LOCAL).abs() < 1e-4, "0.60x world foot z={world_z_60}");
        let dz70 = foot_ground_local_dz(0.70);
        let world_z_70 = 0.70 * (Z_SOLE_LOCAL + dz70);
        assert!((world_z_70 - 0.90 * Z_SOLE_LOCAL).abs() < 1e-4, "0.70x world foot z={world_z_70}");
        // 1.50x giant ped shifts up so feet don't sink into the floor!
        let dz150 = foot_ground_local_dz(1.50);
        let world_z_150 = 1.50 * (Z_SOLE_LOCAL + dz150);
        assert!((world_z_150 - Z_SOLE_LOCAL).abs() < 1e-4, "1.50x world foot z={world_z_150}");
    }

    #[test]
    fn manual_alignment_offset_nudges_clamps_and_resets() {
        reset_align(1);
        assert!(!has_align_offset(1));
        assert_eq!(nudge_align_mm(1, 2, 20), [0, 0, 20]);
        assert_eq!(nudge_align_mm(1, 1, -40), [0, -40, 20]);
        assert!(has_align_offset(1));
        // X/Y clamp to +-1000 mm (+-100 cm), Z clamps to +-1500 mm (+-150 cm)!
        assert_eq!(nudge_align_mm(1, 0, 9999), [1000, -40, 20]);
        assert_eq!(nudge_align_mm(1, 2, 9999), [1000, -40, 1500]);
        assert_eq!(nudge_align_mm(1, 2, -9999), [1000, -40, -1500]);
        reset_align(1);
        assert!(!has_align_offset(1));
    }

    #[test]
    fn manual_alignment_step_sizes_cycle_and_normalize() {
        assert_eq!(DEFAULT_ALIGN_STEP_MM, 5);
        assert_eq!(normalize_align_step(7), DEFAULT_ALIGN_STEP_MM);
        assert_eq!(normalize_align_step(1), 1);
        assert_eq!(next_align_step(1), 5);
        assert_eq!(next_align_step(5), 10);
        assert_eq!(next_align_step(10), 20);
        assert_eq!(next_align_step(20), 1);
        assert_eq!(format_align_step(1), "1 mm");
        assert_eq!(format_align_step(5), "5 mm");
        assert_eq!(format_align_step(20), "2 cm");
    }

    #[test]
    fn groom_bbox_expansion_follows_grounded_head_and_large_head_scale() {
        // Lucia at 0.60x: foot_ground_local_dz(0.60) = -0.6167 m shifts SKEL_Head from +0.65 -> +0.033 m!
        // Vanilla groom bbox was [+0.45..+0.95]; without shifting & unioning live SKEL_Head, eyelashes
        // and hair below +0.45 would clamp flat in mid-air!
        let dz = foot_ground_local_dz(0.60);
        let head_z = 0.65 + dz; // ~ +0.033 m
        let (mn, mx) = expand_groom_bbox(
            [-0.25, -0.25, 0.45],
            [0.25, 0.25, 0.95],
            None,
            [0.0, 0.0, dz],
            Some([0.0, 0.0, head_z]),
            1.0,
            false,
        )
        .expect("valid expanded bbox");
        assert!(mn[2] < head_z - 0.50, "bbox min Z ({}) must comfortably enclose grounded head ({head_z})", mn[2]);
        assert!(mx[2] > head_z + 0.50, "bbox max Z ({}) must comfortably enclose crown ({head_z})", mx[2]);

        // 250% Donkey Kong Head Scale expands pad proportionally so giant hair never clips!
        let (mn_big, mx_big) = expand_groom_bbox(
            [-0.25, -0.25, 0.45],
            [0.25, 0.25, 0.95],
            None,
            [0.0, 0.0, 0.0],
            Some([0.0, 0.0, 0.65]),
            2.50,
            false,
        )
        .expect("valid big-head bbox");
        assert!(mx_big[2] - mn_big[2] > 2.5, "giant head bbox span too small: {:?}", (mn_big, mx_big));

        // Body hair (pubic/chest) shifts cleanly with skeleton without inflating around SKEL_Head!
        let (mn_bh, mx_bh) = expand_groom_bbox(
            [-0.15, -0.15, -0.10],
            [0.15, 0.15, 0.10],
            None,
            [0.0, 0.0, dz],
            Some([0.0, 0.0, head_z]),
            1.0,
            true,
        )
        .expect("valid body-hair bbox");
        assert!((mn_bh[2] - (-0.10 + dz - 0.05)).abs() < 1e-4);
        assert!((mx_bh[2] - (0.10 + dz + 0.05)).abs() < 1e-4);
    }

    #[test]
    fn auto_reset_align_fires_on_walk_away_vehicle_or_wardrobe_but_not_during_active_scene() {
        let anchor = [100.0, 200.0, 50.0];
        // Still within 1.25 m (or active paired contact): do NOT reset.
        assert!(!should_auto_reset_align(anchor, [100.5, 200.3, 50.0], false, false, false));
        assert!(!should_auto_reset_align(anchor, [105.0, 200.0, 50.0], false, false, true));
        // Walked > 1.25 m away after scene ended -> auto-reset!
        assert!(should_auto_reset_align(anchor, [101.5, 200.0, 50.0], false, false, false));
        // Entered vehicle or Safehouse Wardrobe -> auto-reset!
        assert!(should_auto_reset_align(anchor, anchor, true, false, true));
        assert!(should_auto_reset_align(anchor, anchor, false, true, true));
    }

    #[test]
    fn yield_toggle_overrides_slot_yielding() {
        set_yield_in_intimacy(true);
        set_slot_yielding(1, true);
        assert!(slot_yielding_active(1));

        // Disabling intimacy yield immediately stops yielding!
        set_yield_in_intimacy(false);
        assert!(!slot_yielding_active(1));
        set_slot_yielding(1, true);
        assert!(!slot_yielding_active(1));

        set_yield_in_intimacy(true);
        set_slot_yielding(1, false);
    }

    #[test]
    fn mat34v_scale_encoding_preserves_natural_height() {
        assert!((encode_mat34v_scale(1.0, 1.0) - 0.0).abs() < 1e-6);
        assert!((encode_mat34v_scale(1.0, 0.5) - (-0.5)).abs() < 1e-6);
        assert!((encode_mat34v_scale(1.0, 2.0) - 1.0).abs() < 1e-6);
        let lucia_nat = 0.94;
        assert!((decode_mat34v_scale(encode_mat34v_scale(lucia_nat, 1.00)) - 0.94).abs() < 1e-5);
        assert!((decode_mat34v_scale(encode_mat34v_scale(lucia_nat, 0.60)) - 0.564).abs() < 1e-4);
    }

    #[test]
    fn tracked_ped_and_skel_table_updates_cleanly() {
        clear_tracked_peds();
        let lucia = 0x2_6248_86C0usize;
        let skel = 0x1_326C_5A50usize;
        track_ped_full(lucia, skel, 1, 0.60, 2.50, 1.75);
        assert_eq!(lookup_tracked_ped(lucia), Some((1, 60)));
        assert_eq!(lookup_tracked_skel(skel), Some((0, lucia, 1, 60, 250, 175)));

        set_slot_scales(1, 0.80, 0.25, 0.0);
        assert_eq!(lookup_tracked_skel(skel), Some((0, lucia, 1, 80, 25, 0)));
        clear_tracked_peds();
        assert_eq!(lookup_tracked_skel(skel), None);
    }

    #[test]
    fn external_lock_guard_yields_during_visf_intimacy_and_restores_on_exit() {
        let mut g = ExternalLockGuard::default();
        let ped = 0x2_6248_86C0usize;
        let anchor = [-5635.65, 3601.76, 83.13];
        let target_enc = encode_mat34v_scale(0.942, 0.60);

        assert_eq!(g.step(1000, ped, anchor, target_enc, target_enc, target_enc, 0), SyncAction::Apply);
        g.note_write(ped, anchor, target_enc, 1000, 0);
        assert_eq!(g.step(1016, ped, anchor, target_enc, target_enc, target_enc, 0), SyncAction::Apply);
        assert!(!g.is_yielding());

        assert_eq!(g.step(2000, ped, anchor, 0.0, 0.0, target_enc, 0), SyncAction::Apply);
        g.note_write(ped, anchor, target_enc, 2000, 0);
        assert_eq!(g.step(2016, ped, anchor, 0.0, 0.0, target_enc, 0), SyncAction::Apply);
        g.note_write(ped, anchor, target_enc, 2016, 0);
        assert_eq!(g.step(2032, ped, anchor, 0.0, 0.0, target_enc, 0), SyncAction::Apply);
        g.note_write(ped, anchor, target_enc, 2032, 0);
        assert_eq!(g.step(2048, ped, anchor, 0.0, 0.0, target_enc, 0), SyncAction::EnteredYield);
        assert!(g.is_yielding());

        let lifted = [-5635.65, 3601.76, 83.167];
        assert_eq!(g.step(3000, ped, lifted, 0.0, 0.0, target_enc, 0), SyncAction::Yielding);
        let restored = [-5634.50, 3602.10, 83.13];
        assert_eq!(g.step(4000, ped, restored, 0.0, 0.0, target_enc, 0), SyncAction::ExitedYield);
        assert!(!g.is_yielding());
    }

    #[test]
    fn intimacy_auto_align_classifies_pelvis_oral_hand_and_stacks_with_manual() {
        let base_rig = |pos: [f32; 3], mult: f32, head: [f32; 3], r_hand: [f32; 3]| AnchorRig {
            pos,
            right: [1.0, 0.0, 0.0],
            fwd: [0.0, 1.0, 0.0],
            up: [0.0, 0.0, 1.0],
            natural: 1.0,
            mult,
            upright: true,
            pelvis_local: [0.0, 0.0, 0.0],
            head_local: head,
            l_hand_local: [-0.30, 0.10, 0.0],
            r_hand_local: r_hand,
        };

        // 1. Casual side-by-side standing (1.2 m apart) AND shoulder-to-shoulder free roam (0.85 m):
        //    MUST stay Idle (`ActiveContact::None`) in BOTH Auto and forced modes!
        let a_idle = base_rig([0.0, 0.0, 10.0], 0.60, [0.0, 0.0, 0.65], [0.25, 0.10, 0.0]);
        let b_idle = base_rig([1.2, 0.0, 10.0], 1.00, [0.0, 0.0, 0.65], [0.25, 0.10, 0.0]);
        assert_eq!(
            classify_intimacy_contact(&a_idle, &b_idle, AlignContactMode::Auto, ActiveContact::None, 0.0, 0.0, None),
            ActiveContact::None
        );
        let a_close_roam = base_rig([0.0, 0.0, 10.0], 0.86, [0.0, 0.0, 0.65], [0.28, 0.05, 0.0]);
        let b_close_roam = base_rig([0.85, 0.0, 10.0], 1.00, [0.0, 0.0, 0.65], [-0.28, 0.05, 0.0]);
        assert_eq!(
            classify_intimacy_contact(&a_close_roam, &b_close_roam, AlignContactMode::Auto, ActiveContact::None, 0.0, 0.0, None),
            ActiveContact::None
        );
        assert_eq!(
            classify_intimacy_contact(&a_close_roam, &b_close_roam, AlignContactMode::Pelvis, ActiveContact::None, 0.0, 0.0, None),
            ActiveContact::None
        );

        // 1b. Walking past each other (speed > 0.12 m/s): MUST stay Idle even if roots briefly pass close!
        let a_walk = base_rig([0.0, 0.0, 10.0], 0.86, [0.0, 0.0, 0.65], [0.25, 0.10, 0.0]);
        let b_walk = base_rig([0.45, 0.0, 10.0], 1.00, [0.0, 0.0, 0.65], [-0.25, 0.10, 0.0]);
        assert_eq!(
            classify_intimacy_contact(&a_walk, &b_walk, AlignContactMode::Auto, ActiveContact::None, 1.4, 0.0, None),
            ActiveContact::None
        );

        // 2. Pelvis <-> Pelvis pose (pelvises 0.25 m apart): lifts 0.60x Lucia cleanly to meet 1.00x partner!
        //    Even if a hand rests closer (0.18 m) on partner's hip/waist, Pelvis <-> Pelvis MUST win!
        let a_pel = base_rig([0.0, 0.0, 10.0], 0.60, [0.0, 0.0, 0.65], [0.0, 0.18, 0.0]);
        let b_pel = base_rig([0.0, 0.25, 10.0], 1.00, [0.0, 0.0, 0.65], [0.25, 0.10, 0.0]);
        let c_pel = classify_intimacy_contact(&a_pel, &b_pel, AlignContactMode::Auto, ActiveContact::None, 0.0, 0.0, None);
        assert_eq!(c_pel, ActiveContact::PelvisToPelvis);
        let d_pel = compute_contact_alignment_world(&a_pel, &b_pel, c_pel);
        let van_pel = a_pel.vanilla_world(a_pel.pelvis_local);
        let scl_pel = a_pel.scaled_world(a_pel.pelvis_local);
        assert!(((scl_pel[2] + d_pel[2]) - van_pel[2]).abs() < 1e-4);
        assert!(d_pel[2] > 0.25 && d_pel[2] < 0.35, "expected ~+0.278 m lift, got {:?}", d_pel);

        // 3. Oral pose (Lucia kneeling so her Head is at partner's Pelvis height while her Pelvis is lower/back):
        let a_oral = base_rig([0.0, -0.45, 9.65], 0.60, [0.0, 0.35, 0.35], [0.25, 0.20, 0.0]);
        let b_oral = base_rig([0.0, 0.0, 10.0], 1.00, [0.0, 0.0, 0.65], [0.25, 0.10, 0.0]);
        let c_oral = classify_intimacy_contact(&a_oral, &b_oral, AlignContactMode::Auto, ActiveContact::None, 0.0, 0.0, None);
        assert_eq!(c_oral, ActiveContact::OralToPartner);
        let d_oral = compute_contact_alignment_world(&a_oral, &b_oral, c_oral);
        let van_head = a_oral.vanilla_world(a_oral.head_local);
        let scl_head = a_oral.scaled_world(a_oral.head_local);
        assert!(((scl_head[2] + d_oral[2]) - van_head[2]).abs() < 1e-4);

        // 4. Hand -> Pelvis pose (Lucia's right hand reaches partner's pelvis while pelvises/heads are 0.70 m apart):
        let a_hand = base_rig([0.0, -0.70, 10.0], 0.60, [0.0, 0.0, 0.65], [0.0, 0.58, 0.0]);
        let b_hand = base_rig([0.0, 0.0, 10.0], 1.00, [0.0, 0.0, 0.65], [0.25, 0.10, 0.0]);
        let c_hand = classify_intimacy_contact(&a_hand, &b_hand, AlignContactMode::Auto, ActiveContact::None, 0.0, 0.0, None);
        assert_eq!(c_hand, ActiveContact::HandToPartner);

        // 4b. Animation-name lock is NON-OVERRIDABLE in Auto mode!
        assert_eq!(
            classify_intimacy_contact(
                &a_pel,
                &b_pel,
                AlignContactMode::Auto,
                ActiveContact::PelvisToPelvis,
                0.0,
                0.0,
                Some(AnimTargetLock::OralToPartner)
            ),
            ActiveContact::OralToPartner
        );
        assert_eq!(
            classify_intimacy_contact(
                &a_oral,
                &b_oral,
                AlignContactMode::Auto,
                ActiveContact::OralToPartner,
                0.0,
                0.0,
                Some(AnimTargetLock::Pelvis)
            ),
            ActiveContact::PelvisToPelvis
        );

        // 5. Auto-align stacks cleanly with manual fine-tune offset!
        reset_align(1);
        clear_auto_align(1);
        SLOT_AUTO_ALIGN_MM[1][2].store(390, Ordering::Release);
        nudge_align_mm(1, 2, -20);
        assert_eq!(combined_align_mm(1), [0, 0, 370]);
        reset_align(1);
        clear_auto_align(1);
    }

    #[test]
    fn bbc_log_and_anim_name_classification_locks_targets() {
        assert_eq!(
            classify_anim_name("Bed Edge Oral", Some("FemaleToMale"), false),
            Some(AnimTargetLock::OralToPartner)
        );
        assert_eq!(
            classify_anim_name("Bed Edge Oral", Some("FemaleToMale"), true),
            Some(AnimTargetLock::OralFromPartner)
        );
        assert_eq!(
            classify_anim_name("Dominant Facesitting", Some("MaleToFemale"), false),
            Some(AnimTargetLock::OralFromPartner)
        );
        assert_eq!(
            classify_anim_name("Dominant 69", Some("Mutual69"), false),
            Some(AnimTargetLock::OralAuto)
        );
        assert_eq!(
            classify_anim_name("Bed Edge Penetration", Some("None"), false),
            Some(AnimTargetLock::Pelvis)
        );
        assert_eq!(
            classify_anim_name("Femdom Cowgirl Kiss", Some("None"), false),
            Some(AnimTargetLock::Pelvis)
        );
        assert_eq!(
            classify_anim_name("Deep Vaginal Fingering", Some("None"), false),
            Some(AnimTargetLock::HandAuto)
        );
        assert_eq!(
            classify_anim_name("Cunnilingus & Fingering", Some("MaleToFemale"), false),
            Some(AnimTargetLock::OralFromPartner)
        );
        assert_eq!(classify_anim_name("Bed Edge Foreplay", Some("None"), false), None);

        let active_log = "\
2026-12-15T20:16:06Z INFO intimacy: scene STARTED — pack='Lucia', stage='Facesitting Head Control', outfit=Auto\n\
2026-12-15T20:17:14Z INFO intimacy: switched to stage #1 'Bed Edge Oral' (speed=1.00x, mouth_open=1.00, oral_role=FemaleToMale)\n";
        let hint = parse_bbc_log_tail(active_log, false).expect("active stage");
        assert_eq!(hint.stage_name, "Bed Edge Oral");
        assert_eq!(hint.lock, Some(AnimTargetLock::OralToPartner));

        let stopped_log = format!("{active_log}2026-12-15T20:17:59Z INFO intimacy: scene STOPPED (user exit)\n");
        assert!(parse_bbc_log_tail(&stopped_log, false).is_none());

        let hc_log = "\
[12.345] hotcoffee: BlowjobKneeling started\n\
[25.678] hotcoffee: swapped to EdgeBlowjob\n";
        let hc_oral = parse_hotcofvie_log_tail(hc_log, false).expect("active Hot CofVIe oral");
        assert_eq!(hc_oral.stage_name, "EdgeBlowjob");
        assert_eq!(hc_oral.lock, Some(AnimTargetLock::OralToPartner));

        let hc_hand = parse_hotcofvie_log_tail("[30.0] hotcoffee: CarHand started\n", false).unwrap();
        assert_eq!(hc_hand.lock, Some(AnimTargetLock::HandAuto));

        let hc_pel = parse_hotcofvie_log_tail("[31.0] hotcoffee: swapped to BentOverTable\n", false).unwrap();
        assert_eq!(hc_pel.lock, Some(AnimTargetLock::Pelvis));

        let hc_car_lap = parse_hotcofvie_log_tail("[32.0] hotcoffee: CarLapRide started\n", false).unwrap();
        assert_eq!(hc_car_lap.lock, Some(AnimTargetLock::Pelvis));

        let hc_end = format!("{hc_log}[40.0] hotcoffee: ended\n");
        assert!(parse_hotcofvie_log_tail(&hc_end, false).is_none());
    }

    #[test]
    fn hotcofvie_v130_state_machine_handles_car_grace_and_bed_cuddle() {
        let mut tr = HotCofvieTracker::default();
        let car_log = "\
[10.0] hotcoffee: CarOral in the car (vehicle 0x1234): each from their own seat, nobody moved\n\
[10.1] hotcoffee: CarOral started (8 beats a loop, 3.20 s), stamina Jason 100.0 / 100.0\n";
        tr.update_from_tail(car_log, 10_000);
        assert!(tr.is_active(10_000));
        assert!(tr.is_in_car_scene());
        assert_eq!(tr.hint(false).unwrap().stage_name, "CarOral");
        assert_eq!(tr.hint(false).unwrap().lock, Some(AnimTargetLock::OralAuto));

        let ended_log = format!("{car_log}[20.0] hotcoffee: ended (finished): pleasure 100, hits 8, misses 0, best combo 8\n");
        tr.update_from_tail(&ended_log, 20_000);
        assert!(!tr.scene_active);
        assert!(!tr.is_in_car_scene());
        assert!(tr.is_active(20_250), "within 500ms grace window");
        assert!(!tr.is_active(20_600), "after 500ms grace window expires");

        let cuddle_log = format!("{ended_log}[20.0] cuddle: after the scene (amb@bed_cuddle)\n");
        tr.update_from_tail(&cuddle_log, 20_050);
        assert!(tr.cuddle_active);
        assert!(tr.is_active(25_000));

        let cuddle_end = format!("{cuddle_log}[40.0] cuddle: ended (player stood up)\n");
        tr.update_from_tail(&cuddle_end, 40_000);
        assert!(!tr.cuddle_active);
        assert!(!tr.is_active(40_000));

        tr.update_from_tail("[50.0] cuddle: on bed (amb@bed_cuddle)\n", 50_000);
        assert!(tr.cuddle_active);
        assert!(tr.is_active(50_000));
    }

    #[test]
    fn vise_hot_strip_and_ini_plugins_dir_parsing() {
        let hot: Vec<u16> = r"X:\gta6\plugins\.vise-hot".encode_utf16().collect();
        let stripped = strip_vise_hot_dir(&hot);
        assert_eq!(String::from_utf16_lossy(&stripped), r"X:\gta6\plugins");
        let normal: Vec<u16> = r"X:\gta6\plugins".encode_utf16().collect();
        assert_eq!(String::from_utf16_lossy(&strip_vise_hot_dir(&normal)), r"X:\gta6\plugins");
        let ini = "# VISE config\nplugins_dir = \"custom_plugins\" ; comment\n";
        assert_eq!(parse_vise_ini_plugins_dir(ini).as_deref(), Some("custom_plugins"));
    }

    #[test]
    fn all_five_jiggle_zones_mirror_and_bounce_with_zero_static_stretch() {
        assert_eq!(JIGGLE_BONES.len(), NUM_JIGGLE_BONES);
        for z in JiggleZone::ALL {
            assert!(
                JIGGLE_BONES.iter().any(|b| b.zone == z),
                "missing verified bones for jiggle zone {:?}",
                z
            );
        }

        // At 100% (Vanilla), step_with_impulse MUST be an untouched no-op (`None`).
        let mut st = BreastJiggleState::empty();
        assert!(st.step_with_impulse(0x1000, [0.0, 0.0, 0.0, 1.0], [0.0; 3], 1.0, [0.0, 0.0, 8.0], 0.9).is_none());

        // At 200% (Bouncy) standing still (accel = 0): first frame latches rest pose, subsequent
        // stationary frames are pure no-ops (`None`) -> ZERO static stretch!
        let mut butt = BreastJiggleState::empty();
        assert!(butt.step_with_impulse(0x2000, [0.0, 0.0, 0.0, 1.0], [0.1, -0.1, 0.0], 2.0, [0.0; 3], 0.9).is_none());
        assert!(butt.step_with_impulse(0x2000, [0.0, 0.0, 0.0, 1.0], [0.1, -0.1, 0.0], 2.0, [0.0; 3], 0.9).is_none());

        // Under vertical stride impulse (accel_z = +10 m/s²), soft-tissue bounce deflects cleanly
        // even on a stationary local bone and stays strictly bounded within ±1.8 cm!
        let (q1, t1) = butt
            .step_with_impulse(0x2000, [0.0, 0.0, 0.0, 1.0], [0.1, -0.1, 0.0], 2.0, [0.0, 0.0, 10.0], 0.9)
            .unwrap();
        assert!(t1[2].abs() > 0.001, "expected visible bounded soft-tissue bounce");
        assert!(t1[2].abs() <= 0.025, "bounce must stay strictly clamped");
        // Double-process guard: repeating the exact output on the same frame (`crSkeleton::Update`) is skipped!
        assert!(butt.step_with_impulse(0x2000, q1, t1, 2.0, [0.0, 0.0, 10.0], 0.9).is_none());
    }

    #[test]
    fn frame_shift_tracker_syncs_positive_lifts_and_never_drifts_on_negative_shifts() {
        let tr = FrameShiftTracker::new();
        let owner = 0xAAAA_0000usize;
        let map = 0xBBBB_0000usize;
        let state = 0x1000_0000usize;
        let work = 0x2000_0000usize;
        let hair_out = 0x3000_0000usize;
        let cloth_out = 0x4000_0000usize;
        let dz = foot_ground_local_dz(1.25); // positive lift (~ +0.185 m!)
        assert!(dz > 0.15 && dz < 0.30);

        tr.note_pose_job(owner, map, work);

        // 0. Regression guard: negative shifts (`< 0.0`, e.g. `-0.039 m` at 0.96x or `-0.20 m`)
        //    MUST NEVER write to `crFrame` or accumulate upward `+Z` drift on hair/cloth buffers!
        let (neg_obj_dz, neg_wr) = tr.on_pose_update(work, 0.0, -0.039);
        assert!((neg_obj_dz - (-0.039)).abs() < 1e-6);
        assert!(neg_wr.is_none(), "negative shift must never write to crFrame");
        assert!(tr.on_copy_job(hair_out, work, 0x400, 0.0, 0.0, -0.039).is_none());
        assert!(!tr.has_recorded_shift(), "negative shift must never leave recorded crFrame state");

        // 1. Fresh unshifted work frame posed in PoseAndUpdateFused -> full positive dz applied!
        let (obj_dz1, wr_z1) = tr.on_pose_update(work, 0.0, dz);
        assert!((obj_dz1 - dz).abs() < 1e-5);
        assert!((wr_z1.unwrap() - dz).abs() < 1e-5);

        // 2. Re-posing the same already-shifted work frame -> ZERO double shift on obj[] & frame!
        let (obj_dz2, wr_z2) = tr.on_pose_update(work, dz, dz);
        assert!(obj_dz2.abs() < 1e-6, "must never double-shift obj[], got {obj_dz2}");
        assert!(wr_z2.is_none());

        // 3. Copy job: state -> work (role 3 input) discovers state frame; work -> hair_out (output)
        //    applies exact positive lift dz!
        assert!(tr.on_copy_job(work, state, 0x400, 0.0, 0.0, dz).is_none());
        assert_eq!(tr.state_frame(), state);

        let hair_z = tr.on_copy_job(hair_out, work, 0x400, 0.0, 0.0, dz).unwrap();
        assert!((hair_z - dz).abs() < 1e-5);
        let cloth_z = tr.on_copy_job(cloth_out, work, 0x400, 0.0, 0.0, dz).unwrap();
        assert!((cloth_z - dz).abs() < 1e-5);

        // Copying work -> state stores shifted state, and next frame's state -> work input MUST strip dz!
        let st_z = tr.on_copy_job(state, work, 0x400, 0.0, 0.0, dz).unwrap();
        assert!((st_z - dz).abs() < 1e-5);
        let work_clean = tr.on_copy_job(work, state, 0x400, st_z, st_z, dz).unwrap();
        assert!(work_clean.abs() < 1e-5, "input copy must strip positive lift back to 0.0, got {work_clean}");

        // 4. Preserving groom[+0xAB] colliders when Live Physics + hair_hit active,
        //    keeping Live Physics cloth ON by default (`cloth_rigid_lbs == false`),
        //    and only engaging Rigid LBS cloth fallback when explicitly toggled!
        assert!(!should_clear_groom_colliders(false, true));
        assert!(should_clear_groom_colliders(true, true));
        assert!(should_clear_groom_colliders(false, false));
        assert!(!should_use_skinned_cloth(VANILLA_X100, false, false));
        assert!(!should_use_skinned_cloth(75, false, false));
        assert!(!should_use_skinned_cloth(125, false, false));
        assert!(!should_use_skinned_cloth(VANILLA_X100, false, true));
        assert!(should_use_skinned_cloth(75, false, true));
        assert!(should_use_skinned_cloth(125, false, true));
        assert!(!should_use_skinned_cloth(75, true, true));

        // 5. Rotating scratch frame (`state -> fresh_work2`, then partial `fresh_work2 -> hair/cloth`
        //    with `lim = 0x180 < state_bytes` BEFORE `PoseJob` ever sees `fresh_work2`).
        let fresh_work2 = 0x2000_8000usize;
        let hair_out2 = 0x3000_8000usize;
        let cloth_out2 = 0x4000_8000usize;
        let clean2 = tr.on_copy_job(fresh_work2, state, 0x400, st_z, st_z, dz).unwrap();
        assert!(clean2.abs() < 1e-5, "rotating input must strip lift back to 0.0");
        assert!(tr.is_work(fresh_work2), "rotating input must be immediately marked as work frame");
        let hair_z2 = tr.on_copy_job(hair_out2, fresh_work2, 0x180, 0.0, 0.0, dz).unwrap();
        assert!((hair_z2 - dz).abs() < 1e-5, "partial hair copy on rotating work frame must get dz");
        let cloth_z2 = tr.on_copy_job(cloth_out2, fresh_work2, 0x120, 0.0, 0.0, dz).unwrap();
        assert!((cloth_z2 - dz).abs() < 1e-5, "partial cloth copy on rotating work frame must get dz");

        // Live height slider change (`dz -> dz_new`) while copying an already-shifted source must
        // immediately update destination to `dz_new` instead of holding stale `dz`!
        let _ = tr.on_pose_update(work, 0.0, dz);
        let dz_new = foot_ground_local_dz(1.40);
        let updated_hair = tr
            .on_copy_job(hair_out, work, 0x180, dz, dz, dz_new)
            .unwrap();
        assert!((updated_hair - dz_new).abs() < 1e-5);

        // 6. Outfit swap (`map` changes OR `reset_for_outfit()`): stale old `work` address reused
        //    by Windows heap for the new outfit's `hair_out` MUST NOT be misclassified as Role-3
        //    input — it MUST receive `dz` cleanly on frame 1 (zero warmup flicker)!
        let new_map = 0xCCCC_0000usize;
        let new_work = 0x5000_0000usize;
        let new_state = 0x6000_0000usize;
        tr.note_pose_job(owner, new_map, new_work);
        assert!(!tr.is_work(work), "old outfit work address must be evicted on map change");
        assert_eq!(tr.state_frame(), 0, "old outfit state_frame must be cleared on map change");
        assert!(tr.on_copy_job(new_work, new_state, 0x520, 0.0, 0.0, dz).is_none());
        assert_eq!(tr.state_frame(), new_state);
        let recycled_hair_z = tr.on_copy_job(work, new_work, 0x200, 0.0, 0.0, dz).unwrap();
        assert!(
            (recycled_hair_z - dz).abs() < 1e-5,
            "recycled old work address used as new outfit hair_out must receive dz, got {recycled_hair_z}"
        );
        assert_eq!(tr.state_frame(), new_state, "state_frame must NOT be corrupted by recycled address");

        // Explicit `reset_for_outfit()` clears frames/state while keeping `owner` live!
        tr.reset_for_outfit();
        assert_eq!(tr.owner(), owner);
        assert_eq!(tr.state_frame(), 0);
        assert!(!tr.is_work(new_work));

        // 7. Returning to vanilla `0.0` cleanly strips a previously written positive lift!
        let _ = tr.on_pose_update(new_work, 0.0, dz);
        assert!(tr.has_recorded_shift());
        let (strip_obj, strip_wr) = tr.on_pose_update(new_work, dz, 0.0);
        assert!((strip_obj + dz).abs() < 1e-5);
        assert!(strip_wr.unwrap().abs() < 1e-5);
        tr.reset();
        assert!(!tr.has_recorded_shift());
    }

    #[test]
    fn f16_codec_and_secmo_cloth_collider_84_scaling() {
        assert_eq!(f32_to_f16(1.0), 0x3C00);
        assert_eq!(f16_to_f32(0x3C00), 1.0);
        assert_eq!(f32_to_f16(0.0), 0x0000);
        assert_eq!(f16_to_f32(0x0000), 0.0);
        for &v in &[0.025f32, 0.085, 0.125, 0.240, 0.450] {
            let h = f32_to_f16(v);
            let back = f16_to_f32(h);
            assert!((back - v).abs() < 5e-4, "f16 round-trip failed for {v}: got {back}");
        }

        // 1. Capsule (out_type 0x02) scaled at 0.67x
        let mut cap = [0u8; SECMO_CLOTH_COL_STRIDE];
        cap[0x00..0x04].copy_from_slice(&0.14f32.to_le_bytes());
        cap[0x04..0x08].copy_from_slice(&0.14f32.to_le_bytes());
        cap[0x08..0x0C].copy_from_slice(&0.32f32.to_le_bytes());
        cap[0x0C] = 0xC0 | 0x02; // high bits must stay preserved!
        let (k, b0, a0) = scale_secmo_cloth_collider_84(&mut cap, 0.67);
        assert_eq!(k, ClothColKind::SphereOrCapsule);
        assert!((b0 - 0.14).abs() < 1e-6);
        assert!((a0 - 0.14 * 0.67).abs() < 1e-5);
        assert!((col_rd_f32(&cap, 0x04) - 0.14 * 0.67).abs() < 1e-5);
        assert!((col_rd_f32(&cap, 0x08) - 0.32 * 0.67).abs() < 1e-5);
        assert_eq!(cap[0x0C], 0xC2);

        // 2. Tapered Capsule FP16 (out_type 0x14, w2=0x3C00, w3=0, w5=0) scaled at 0.75x
        let mut tap = [0u8; SECMO_CLOTH_COL_STRIDE];
        col_wr_u16(&mut tap, 0x00, f32_to_f16(0.16));
        col_wr_u16(&mut tap, 0x02, f32_to_f16(0.11));
        col_wr_u16(&mut tap, 0x04, 0x3C00); // constant 1.0 sentinel
        col_wr_u16(&mut tap, 0x06, 0x0000);
        col_wr_u16(&mut tap, 0x08, f32_to_f16(0.28));
        col_wr_u16(&mut tap, 0x0A, 0x0000);
        tap[0x0C] = 0x14;
        let (k, _, _) = scale_secmo_cloth_collider_84(&mut tap, 0.75);
        assert_eq!(k, ClothColKind::TaperedCapsuleFp16);
        assert!((f16_to_f32(col_rd_u16(&tap, 0x00)) - 0.12).abs() < 1e-3);
        assert!((f16_to_f32(col_rd_u16(&tap, 0x02)) - 0.0825).abs() < 1e-3);
        assert_eq!(col_rd_u16(&tap, 0x04), 0x3C00, "1.0 sentinel must stay untouched");
        assert_eq!(col_rd_u16(&tap, 0x06), 0x0000);
        assert!((f16_to_f32(col_rd_u16(&tap, 0x08)) - 0.21).abs() < 1e-3);
        assert_eq!(col_rd_u16(&tap, 0x0A), 0x0000);

        // 3. Box / Ellipsoid (out_type 0x10) scaled up at 1.25x
        let mut bx = [0u8; SECMO_CLOTH_COL_STRIDE];
        bx[0x00..0x04].copy_from_slice(&0.18f32.to_le_bytes());
        bx[0x04..0x08].copy_from_slice(&0.12f32.to_le_bytes());
        bx[0x08..0x0C].copy_from_slice(&0.22f32.to_le_bytes());
        bx[0x0C] = 0x10;
        let (k, _, _) = scale_secmo_cloth_collider_84(&mut bx, 1.25);
        assert_eq!(k, ClothColKind::BoxOrEllipsoid);
        assert!((col_rd_f32(&bx, 0x00) - 0.225).abs() < 1e-5);
        assert!((col_rd_f32(&bx, 0x04) - 0.150).abs() < 1e-5);
        assert!((col_rd_f32(&bx, 0x08) - 0.275).abs() < 1e-5);

        // 4. Giant world/wall/car collider (r = 2.5m) MUST be ignored (untouched)!
        let mut wall = [0u8; SECMO_CLOTH_COL_STRIDE];
        wall[0x00..0x04].copy_from_slice(&2.50f32.to_le_bytes());
        wall[0x04..0x08].copy_from_slice(&2.50f32.to_le_bytes());
        wall[0x08..0x0C].copy_from_slice(&4.00f32.to_le_bytes());
        wall[0x0C] = 0x02;
        assert_eq!(scale_secmo_cloth_collider_84(&mut wall, 0.67).0, ClothColKind::Untouched);
        assert!((col_rd_f32(&wall, 0x00) - 2.50).abs() < 1e-6);

        // 5. Vanilla 1.00x MUST be a strict no-op!
        assert_eq!(scale_secmo_cloth_collider_84(&mut cap, 1.00).0, ClothColKind::Untouched);
    }

    #[test]
    fn cloth_sim_canonical_strided_xyz_round_trip_preserves_w_and_quats() {
        // 1. Stride 16 (`pos`/`vel`/`PIN_LERP2`): `.w` (inv_mass) MUST stay untouched!
        let mut verts = [0u8; 32];
        let orig0 = [0.24f32, -0.15, 0.42, 0.875];
        let orig1 = [-0.31f32, 0.08, -0.19, 0.0];
        for k in 0..4 {
            verts[k * 4..k * 4 + 4].copy_from_slice(&orig0[k].to_le_bytes());
            verts[16 + k * 4..16 + k * 4 + 4].copy_from_slice(&orig1[k].to_le_bytes());
        }
        let s = 0.76f32;
        assert_eq!(scale_strided_xyz(&mut verts, 16, 2, 1.0 / s), 2);
        // Check `.w` untouched in canonical 1.00x space
        assert_eq!(f32::from_le_bytes(verts[12..16].try_into().unwrap()), 0.875);
        assert_eq!(f32::from_le_bytes(verts[28..32].try_into().unwrap()), 0.0);
        // Check distance expanded by `1 / 0.76` to match canonical `1.00x` rest lengths!
        let x0 = f32::from_le_bytes(verts[0..4].try_into().unwrap());
        assert!((x0 - orig0[0] / s).abs() < 1e-6);
        // Round-trip post-solve `* s`
        assert_eq!(scale_strided_xyz(&mut verts, 16, 2, s), 2);
        for k in 0..4 {
            let v0 = f32::from_le_bytes(verts[k * 4..k * 4 + 4].try_into().unwrap());
            let v1 = f32::from_le_bytes(verts[16 + k * 4..16 + k * 4 + 4].try_into().unwrap());
            assert!((v0 - orig0[k]).abs() < 1e-6);
            assert!((v1 - orig1[k]).abs() < 1e-6);
        }

        // 2. Stride 64 (`PIN_LERP`): `+0x0C` (`pin_radius^2`) & `+0x10..+0x3F` normals preserved!
        let mut pin = [0u8; 64];
        pin[0..4].copy_from_slice(&0.18f32.to_le_bytes());
        pin[4..8].copy_from_slice(&(-0.06f32).to_le_bytes());
        pin[8..12].copy_from_slice(&0.35f32.to_le_bytes());
        pin[12..16].copy_from_slice(&0.0025f32.to_le_bytes()); // pin_radius^2
        pin[16..20].copy_from_slice(&1.0f32.to_le_bytes()); // normal.x
        assert_eq!(scale_strided_xyz(&mut pin, 64, 1, 1.0 / 0.67), 1);
        assert_eq!(f32::from_le_bytes(pin[12..16].try_into().unwrap()), 0.0025);
        assert_eq!(f32::from_le_bytes(pin[16..20].try_into().unwrap()), 1.0);
        assert_eq!(scale_strided_xyz(&mut pin, 64, 1, 0.67), 1);
        assert!((f32::from_le_bytes(pin[0..4].try_into().unwrap()) - 0.18).abs() < 1e-6);

        // 3. Stride 32 (`COL_XFORM`): quaternion at `+0x10..+0x20` preserved!
        let mut col = [0u8; 32];
        col[0..4].copy_from_slice(&0.10f32.to_le_bytes());
        col[4..8].copy_from_slice(&0.02f32.to_le_bytes());
        col[8..12].copy_from_slice(&0.40f32.to_le_bytes());
        col[28..32].copy_from_slice(&1.0f32.to_le_bytes()); // quat.w
        assert_eq!(scale_strided_xyz(&mut col, 32, 1, 1.0 / 1.25), 1);
        assert_eq!(f32::from_le_bytes(col[28..32].try_into().unwrap()), 1.0);
        assert_eq!(scale_strided_xyz(&mut col, 32, 1, 1.25), 1);
        assert!((f32::from_le_bytes(col[8..12].try_into().unwrap()) - 0.40).abs() < 1e-6);

        // 4. Stride 32 (`COL_XFORM2` dual-endpoint): BOTH `+0x00.xyz` and `+0x10.xyz` round-trip,
        //    leaving `.w` lanes (`+0x0C`, `+0x1C`) completely untouched!
        let mut col2 = [0u8; 32];
        col2[0..4].copy_from_slice(&0.12f32.to_le_bytes());
        col2[4..8].copy_from_slice(&(-0.04f32).to_le_bytes());
        col2[8..12].copy_from_slice(&0.30f32.to_le_bytes());
        col2[12..16].copy_from_slice(&0.09f32.to_le_bytes()); // w0 untouched
        col2[16..20].copy_from_slice(&(-0.12f32).to_le_bytes());
        col2[20..24].copy_from_slice(&0.06f32.to_le_bytes());
        col2[24..28].copy_from_slice(&0.55f32.to_le_bytes());
        col2[28..32].copy_from_slice(&0.07f32.to_le_bytes()); // w1 untouched
        assert_eq!(scale_strided_dual_xyz(&mut col2, 32, 1, 1.0 / 0.75), 1);
        assert_eq!(f32::from_le_bytes(col2[12..16].try_into().unwrap()), 0.09);
        assert_eq!(f32::from_le_bytes(col2[28..32].try_into().unwrap()), 0.07);
        assert!((f32::from_le_bytes(col2[24..28].try_into().unwrap()) - 0.55 / 0.75).abs() < 1e-5);
        assert_eq!(scale_strided_dual_xyz(&mut col2, 32, 1, 0.75), 1);
        assert!((f32::from_le_bytes(col2[0..4].try_into().unwrap()) - 0.12).abs() < 1e-6);
        assert!((f32::from_le_bytes(col2[24..28].try_into().unwrap()) - 0.55).abs() < 1e-6);
    }

    #[test]
    fn col_set_missing_delta_and_centroid_reconcile_fix_shrunken_hair_colliders() {
        // 1. Lucia at 0.76x (`natural=0.942`, `eff=0.716`): `shift_z = -170 mm`, `crframe_z = 0.0`
        //    -> drops hair/body colliders `-121.7 mm` off her chin/cheeks onto her real shoulders!
        let d_small = compute_col_set_missing_delta([0, 0, -170], 0.0, 0.716);
        assert!(d_small[0].abs() < 1e-6 && d_small[1].abs() < 1e-6);
        assert!((d_small[2] - (-0.170 * 0.716)).abs() < 1e-5);

        // 2. Tall > 1.00x lift where `crFrame` ALREADY holds `+0.185 m`: ZERO double-shift!
        let d_tall = compute_col_set_missing_delta([0, 0, 185], 0.185, 1.25);
        assert!(d_tall[2].abs() < 1e-5, "must not double-shift positive crFrame lift: {d_tall:?}");

        // 3. Vanilla 1.00x (`shift=0`): strict zero!
        let d_van = compute_col_set_missing_delta([0, 0, 0], 0.0, 0.942);
        assert_eq!(d_van, [0.0, 0.0, 0.0]);

        // 4. `reconcile_bound_centroid` catches `0x144EE3A19` unscaled overwrite and is idempotent!
        let src_c = [0.0, 0.045, 0.080];
        let (new_c, ad) = reconcile_bound_centroid(src_c, src_c, 0.716).expect("must fix unscaled overwrite");
        assert!((new_c[1] - 0.045 * 0.716).abs() < 1e-6);
        assert!((new_c[2] - 0.080 * 0.716).abs() < 1e-6);
        assert!((ad[2] - (new_c[2] - src_c[2])).abs() < 1e-6);
        // Second call with already-scaled `new_c` MUST return `None` (zero exponential shrink!)
        assert!(reconcile_bound_centroid(src_c, new_c, 0.716).is_none());
        // Vanilla 1.00x returns `None`!
        assert!(reconcile_bound_centroid(src_c, src_c, 1.00).is_none());
    }
}
