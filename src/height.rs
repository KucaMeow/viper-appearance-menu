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

/// Classic & Wardrobe presets for `Breast Jiggle Physics` (`0%`–`250%` + Vanilla `100%`).
pub const JIGGLE_PRESETS: &[(u16, &str)] = &[
    (100, "Restore Breast Jiggle to Vanilla (100%)"),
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

/// Verified GTA VI 1.0.2.1 unscaled capsule-origin-to-sole vertical distance (`SKEL_L_Toe0` is at
/// `-0.968 m` below entity origin + `~0.017 m` sole thickness -> `-0.985 m` ground contact plane).
pub const Z_SOLE_LOCAL: f32 = -0.985;

/// Computes the exact local-skeleton Z shift (`dz_local`) so that a ped scaled by `mult` around
/// its pelvis/capsule origin plants its feet cleanly on the ground instead of walking in the air
/// (`mult < 1.0`) or sinking into the floor (`mult > 1.0`):
///
/// `WorldZ_sole = ped.z + (natural * mult) * (Z_SOLE_LOCAL + dz_local) == ped.z + natural * Z_SOLE_LOCAL`
/// `=> dz_local = Z_SOLE_LOCAL * (1.0 / mult - 1.0)`.
#[inline]
pub fn foot_ground_local_dz(mult: f32) -> f32 {
    let m = clamp(mult);
    if is_vanilla(m) {
        0.0
    } else {
        (Z_SOLE_LOCAL * (1.0 / m - 1.0)).clamp(-1.05, 0.55)
    }
}

/// Lock-free per-bone EMA dynamic breast jiggle tracker:
/// separates high-frequency jiggle oscillation `(lt - base_t, lq * base_q^-1)` from static rest
/// posture and `vi_body`/CBBE breast shape offsets, eliminating ALL static stretching on Wardrobe
/// exit, naked swaps, and CBBE presets while amplifying (`>100%`) or damping (`<100%`) live bounce!
#[derive(Clone, Copy, Debug)]
pub struct BreastJiggleState {
    pub init: bool,
    pub skel: usize,
    pub base_q: [f32; 4],
    pub base_t: [f32; 3],
    pub last_out_q: [f32; 4],
    pub last_out_t: [f32; 3],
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
        }
    }

    pub fn reset(&mut self) {
        self.init = false;
        self.skel = 0;
    }

    /// Processes one live `pose_buf` breast bone `(lq, lt)` sample with multiplier `jiggle_mult`.
    /// Returns `Some((new_q, new_t))` when the bone should be written, or `None` if this sample is
    /// already our own output (e.g. a second `crSkeleton::Update` call on the same frame) or invalid.
    pub fn step(
        &mut self,
        skel: usize,
        lq: [f32; 4],
        lt: [f32; 3],
        jiggle_mult: f32,
    ) -> Option<([f32; 4], [f32; 3])> {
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
        if self.init && self.skel == skel {
            let dt_prev = (lt[0] - self.last_out_t[0]).abs()
                + (lt[1] - self.last_out_t[1]).abs()
                + (lt[2] - self.last_out_t[2]).abs();
            let dq_prev = (lq_n[0] - self.last_out_q[0]).abs()
                + (lq_n[1] - self.last_out_q[1]).abs()
                + (lq_n[2] - self.last_out_q[2]).abs()
                + (lq_n[3] - self.last_out_q[3]).abs();
            if dt_prev < 1e-4 && dq_prev < 1e-4 {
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
            return None;
        }

        // Scale ONLY the high-frequency dynamic displacement relative to our smooth EMA rest pose!
        let (nq, nt) = scale_jiggle_delta(self.base_q, self.base_t, lq_n, lt, jiggle_mult);

        // Smoothly track slow posture/CBBE-preset shifts into the baseline (~0.2 s settling time)
        // while preserving 3–10 Hz dynamic breast bounce as pure oscillation delta.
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
/// Cached `SKEL_Head` bone index per tracked slot (`-2` = unresolved, `-1` = absent).
static TRACKED_HEAD_IDX: [AtomicI32; MAX_TRACKED_PEDS] = [
    AtomicI32::new(-2),
    AtomicI32::new(-2),
    AtomicI32::new(-2),
    AtomicI32::new(-2),
];
/// Cached `SEC_L/R_Full/Mid_Breast` bone indices per tracked slot (`[entry * 4 + b]`).
static TRACKED_SEC_BREAST_IDX: [AtomicI32; MAX_TRACKED_PEDS * 4] = [
    AtomicI32::new(-2), AtomicI32::new(-2), AtomicI32::new(-2), AtomicI32::new(-2),
    AtomicI32::new(-2), AtomicI32::new(-2), AtomicI32::new(-2), AtomicI32::new(-2),
    AtomicI32::new(-2), AtomicI32::new(-2), AtomicI32::new(-2), AtomicI32::new(-2),
    AtomicI32::new(-2), AtomicI32::new(-2), AtomicI32::new(-2), AtomicI32::new(-2),
];

static SLOT_YIELDING: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(false)];
/// Enables automatic foot-grounding Z offset per slot (`true` on foot / in Wardrobe; `false` in vehicle).
static SLOT_GROUND_ENABLE: [AtomicBool; 2] = [AtomicBool::new(true), AtomicBool::new(true)];
/// Optional manual scene / intimacy alignment offset in millimetres (`[left/right X, fwd/back Y, up/down Z]`,
/// clamped to `±500 mm` = `±50 cm`) per protagonist slot (`[0] = Jason`, `[1] = Lucia`).
static SLOT_ALIGN_MM: [[AtomicI32; 3]; 2] = [
    [AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0)],
    [AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0)],
];
/// Per-tracked-entry (`4`) × 4 breast-bone (`SEC_L/R_Full/Mid_Breast`) EMA rest-pose trackers.
static mut BREAST_EMA: [BreastJiggleState; MAX_TRACKED_PEDS * 4] =
    [BreastJiggleState::empty(); MAX_TRACKED_PEDS * 4];
static APPLY_SCALE_HITS: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
static SET_MATRIX_HITS: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
static SKEL_HOOK_HITS: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];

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

/// Nudges one alignment axis (`0=X left/right`, `1=Y fwd/back`, `2=Z up/down`) by `delta_mm` (clamped `±500 mm`).
pub fn nudge_align_mm(slot: usize, axis: usize, delta_mm: i32) -> [i32; 3] {
    if slot < 2 && axis < 3 {
        let cur = SLOT_ALIGN_MM[slot][axis].load(Ordering::Acquire);
        let next = cur.saturating_add(delta_mm).clamp(-500, 500);
        SLOT_ALIGN_MM[slot][axis].store(next, Ordering::Release);
    }
    get_align_mm(slot)
}

/// Resets manual scene/intimacy alignment offset for `slot` back to `(0, 0, 0)`.
pub fn reset_align(slot: usize) {
    if slot < 2 {
        for ax in 0..3 {
            SLOT_ALIGN_MM[slot][ax].store(0, Ordering::Release);
        }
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
fn slot_yielding_active(slot: usize) -> bool {
    slot < 2 && YIELD_IN_INTIMACY.load(Ordering::Acquire) && SLOT_YIELDING[slot].load(Ordering::Acquire)
}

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
                let prev_skel = TRACKED_SKEL[i].swap(skel_addr, Ordering::AcqRel);
                if prev_skel != skel_addr {
                    TRACKED_HEAD_IDX[i].store(-2, Ordering::Release);
                    for k in 0..4 {
                        TRACKED_SEC_BREAST_IDX[i * 4 + k].store(-2, Ordering::Release);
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
    for k in 0..4 {
        TRACKED_SEC_BREAST_IDX[idx * 4 + k].store(-2, Ordering::Release);
    }
    TRACKED_SKEL[idx].store(if skel_addr >= 0x1_0000 { skel_addr } else { 0 }, Ordering::Release);
    TRACKED_ADDR[idx].store(ped_addr, Ordering::Release);
}

#[allow(dead_code)]
pub fn track_ped(ped_addr: usize, slot: usize, mult: f32) {
    track_ped_full(ped_addr, 0, slot, mult, VANILLA_SCALE, VANILLA_SCALE);
}

/// Updates the desired height, head size, and breast jiggle multipliers for all tracked peds of `slot`.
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
        for k in 0..4 {
            TRACKED_SEC_BREAST_IDX[i * 4 + k].store(-2, Ordering::Release);
            unsafe { (*core::ptr::addr_of_mut!(BREAST_EMA))[i * 4 + k].reset() };
        }
    }
    reset_align(0);
    reset_align(1);
}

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

#[inline]
fn lookup_tracked_skel(skel_addr: usize) -> Option<(usize, usize, usize, u16, u16, u16)> {
    if skel_addr < 0x1_0000 {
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

    /// Verified GTA VI 1.0.2.1 bone tag hashes (`joaat_lower`).
    const SKEL_HEAD_TAG: u32 = 0x34C5_3E77;
    const SEC_BREAST_TAGS: [u32; 4] = [
        0xB9F6_05FE, // SEC_L_Full_Breast
        0x357C_CAC0, // SEC_L_Mid_Breast
        0x9588_B38E, // SEC_R_Full_Breast
        0xC20A_F69B, // SEC_R_Mid_Breast
    ];

    static ORIG_APPLY_SCALE: AtomicUsize = AtomicUsize::new(0);
    static ORIG_PED_SET_MATRIX: AtomicUsize = AtomicUsize::new(0);
    static ORIG_POSE_UPDATE: AtomicUsize = AtomicUsize::new(0);
    static ORIG_SKEL_UPDATE: AtomicUsize = AtomicUsize::new(0);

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

    /// Read-only check whether GTA VI's native `cellphone` `UIApp` (`0xC44A_10D7`) is active
    /// (verified `IsUIAppActive`: `byte [app + 0x3A] == 2`). Used so opening Appearance Menu from
    /// VIper Phone OS does NOT hijack the camera away from the player's 3D phone!
    pub fn is_cellphone_active() -> bool {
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
            if rd::<u32>(entries + i * 16) == Some(CELLPHONE_APP_HASH) {
                if let Some(app) = rd::<usize>(entries + i * 16 + 8).filter(|&p| valid_ptr(p)) {
                    return rd::<u8>(app + 0x3A) == Some(2);
                }
            }
        }
        false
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

    /// Post-pass executed inside `crSkeleton::PoseAndUpdateFused` and `crSkeleton::Update`:
    /// 1. Keeps `[skel + 0x08]` (`m_Parent` `Mat34V`) & `ped + 0x5C/+0x6C` locked to Body Height Scale
    ///    (eliminates head/body desync and maintains scale in intimacy when user turned yield OFF).
    /// 2. Applies independent **Head Size Scale (`25%`–`300%`)** onto `SKEL_Head` and all `part0`/`part1+`
    ///    descendants (face, eyes, jaw, teeth, hair, hats).
    /// 3. Applies **Breast Jiggle Physics (`0%`–`250%`)** cleanly onto `SEC_L/R_Full/Mid_Breast` bones.
    fn apply_skel_postpass(skel: usize) {
        if !HOOK_ENABLED.load(Ordering::Acquire) || !valid_ptr(skel) {
            return;
        }
        let Some((entry_i, ped, slot, mult_x100, head_x100, jiggle_x100)) = lookup_tracked_skel(skel) else {
            return;
        };
        let yielding = slot_yielding_active(slot);
        let want_height = mult_x100 != VANILLA_X100 && !yielding;
        let want_head = head_x100 != VANILLA_X100 && !yielding;
        let want_jiggle = jiggle_x100 != VANILLA_X100;
        let align_mm = get_align_mm(slot);
        let want_align = align_mm[0] != 0 || align_mm[1] != 0 || align_mm[2] != 0;
        if !want_height && !want_head && !want_jiggle && !want_align {
            return;
        }
        SKEL_HOOK_HITS[slot].fetch_add(1, Ordering::AcqRel);

        // 1. Lock `ped + 0x5C/+0x6C` AND `crSkeleton::m_Parent` (`[skel + 0x08] + 0x1C/+0x2C`)
        //    to exact custom Body Height Scale every single render frame!
        if want_height {
            let natural = cached_natural_scale(slot).unwrap_or(1.0);
            let target_enc = encode_mat34v_scale(natural, from_x100(mult_x100));
            if is_valid_ped_matrix(ped) {
                wr_f32(ped + ENT_SCALE_XY_OFF, target_enc);
                wr_f32(ped + ENT_SCALE_Z_OFF, target_enc);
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
        if want_head && head_idx >= 0 && head_idx < total_bones {
            let hsl = rd::<i16>(remap_base + (head_idx as usize) * 2).unwrap_or(-1);
            if hsl >= 0 && (hsl as i32) < active_slots {
                let hscale = head_from_x100(head_x100).clamp(0.25, 3.00);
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

        // 3. ZERO-Stretch EMA Breast Jiggle Physics (`0%`–`250%`) on `SEC_L/R_Full/Mid_Breast`:
        //    scales ONLY high-frequency dynamic motion relative to each bone's live EMA rest pose,
        //    never reading raw `crSkeletonData` offsets or stretching static CBBE/Wardrobe shapes!
        if want_jiggle {
            let jmult = jiggle_from_x100(jiggle_x100);
            // Order `Full` (0, 2) before `Mid` (1, 3) so parent transforms update before children.
            for k in [0usize, 2, 1, 3] {
                let slot_k = entry_i * 4 + k;
                let mut bidx = TRACKED_SEC_BREAST_IDX[slot_k].load(Ordering::Acquire);
                if bidx == -2 {
                    bidx = bone_index_from_tag(skel, SEC_BREAST_TAGS[k]);
                    TRACKED_SEC_BREAST_IDX[slot_k].store(bidx, Ordering::Release);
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
                // each tracked entry `entry_i` owns its disjoint `[slot_k]` EMA state.
                let step_out = unsafe {
                    (*core::ptr::addr_of_mut!(BREAST_EMA))[slot_k].step(skel, lq, lt, jmult)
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
        if shift_x.abs() > 1e-4 || shift_y.abs() > 1e-4 || shift_z.abs() > 1e-4 {
            for sl in 0..n {
                let dst = obj_base + sl * 0x30 + 0x10;
                if let Some(t) = rd::<[f32; 4]>(dst) {
                    if t[0].is_finite() && t[1].is_finite() && t[2].is_finite() {
                        wr(dst, [t[0] + shift_x, t[1] + shift_y, t[2] + shift_z, t[3]]);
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
        // Only latch vanilla natural scale when `scale_override == 0.0` and within sane [0.85, 1.15] bounds!
        if scale_override.abs() < 1e-4 {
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
        wr_f32(ped + ENT_SCALE_XY_OFF, target_enc);
        wr_f32(ped + ENT_SCALE_Z_OFF, target_enc);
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
        wr_f32(ped + ENT_SCALE_XY_OFF, target_enc);
        wr_f32(ped + ENT_SCALE_Z_OFF, target_enc);
    }

    unsafe extern "win64" fn hook_pose_update(skel: usize, frame_data: usize, map: usize) {
        let orig = ORIG_POSE_UPDATE.load(Ordering::Acquire);
        if orig != 0 {
            let f: unsafe extern "win64" fn(usize, usize, usize) = core::mem::transmute(orig);
            f(skel, frame_data, map);
        }
        apply_skel_postpass(skel);
    }

    unsafe extern "win64" fn hook_skel_update(skel: usize) {
        let orig = ORIG_SKEL_UPDATE.load(Ordering::Acquire);
        if orig != 0 {
            let f: unsafe extern "win64" fn(usize) = core::mem::transmute(orig);
            f(skel);
        }
        apply_skel_postpass(skel);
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
        let m_pose = unsafe {
            crate::wardrobe_native::detour_or_chain_rva(
                RVA_CR_SKELETON_POSE_UPDATE,
                PROLOGUE_CR_SKELETON_POSE_UPDATE,
                hook_pose_update as *const () as usize,
                &ORIG_POSE_UPDATE,
            )
        };
        let m_upd = unsafe {
            crate::wardrobe_native::detour_or_chain_rva(
                RVA_CR_SKELETON_UPDATE,
                PROLOGUE_CR_SKELETON_UPDATE,
                hook_skel_update as *const () as usize,
                &ORIG_SKEL_UPDATE,
            )
        };
        viper::log!(
            "height: hooks ready (ApplyScale={:?}, SetMatrix={:?}, PoseUpdate={:?}, SkelUpdate={:?})",
            m_apply, m_mat, m_pose, m_upd
        );
    }

    pub fn shutdown() {
        HOOK_ENABLED.store(false, Ordering::Release);
        SLOT_YIELDING[0].store(false, Ordering::Release);
        SLOT_YIELDING[1].store(false, Ordering::Release);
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
        let cur_xy = rd::<f32>(ped_addr + ENT_SCALE_XY_OFF)?;
        let cur_z = rd::<f32>(ped_addr + ENT_SCALE_Z_OFF)?;
        let effective = target_enc + 1.0;
        let wrote = (cur_xy - target_enc).abs() > 0.0005 || (cur_z - target_enc).abs() > 0.0005;
        if wrote {
            wr_f32(ped_addr + ENT_SCALE_XY_OFF, target_enc);
            wr_f32(ped_addr + ENT_SCALE_Z_OFF, target_enc);
        }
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
        // Vanilla 1.00x -> exact 0.0 offset.
        assert_eq!(foot_ground_local_dz(1.00), 0.0);
        // 0.60x smaller ped shifts down in local space so world foot Z equals vanilla ground Z!
        let dz60 = foot_ground_local_dz(0.60);
        let world_z_60 = 0.60 * (Z_SOLE_LOCAL + dz60);
        assert!((world_z_60 - Z_SOLE_LOCAL).abs() < 1e-4, "0.60x world foot z={world_z_60}");
        // 0.70x smaller ped plants cleanly on ground!
        let dz70 = foot_ground_local_dz(0.70);
        let world_z_70 = 0.70 * (Z_SOLE_LOCAL + dz70);
        assert!((world_z_70 - Z_SOLE_LOCAL).abs() < 1e-4, "0.70x world foot z={world_z_70}");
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
        assert_eq!(nudge_align_mm(1, 0, 9999), [500, -40, 20]);
        reset_align(1);
        assert!(!has_align_offset(1));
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
}
