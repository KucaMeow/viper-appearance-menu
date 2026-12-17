//! LOD0 `0x4042` Head-Mesh Vertex Sliders (17 facial skin channels) + Dual-Path GPU Vertex Refresh.
//!
//! Portions of the `0x4042` vertex quantization layout, landmark detection, jaw tooth-protection
//! mask, 17-field facial mesh displacement math, and dual-path GPU refresh validation are adapted
//! from `Modmee/modmee-character-editor` (`facemesh.inc`, `face_display.inc`, `sculpt.inc`),
//! licensed under GPL-3.0-or-later (matching `viper_appearance_menu`'s GPL-3.0-or-later license).
//!
//! Design invariants:
//! - `#![no_std]` + `alloc` only; ZERO static Win32 imports (`imports=0`, `ep=0`, `tls=False`).
//! - All memory probing uses PEB-resolved `VirtualQuery` + `ReadProcessMemory` / `WriteProcessMemory`.
//! - Incremental time-sliced 64 KiB scanner (runs cleanly on the game tick with a ~2 ms budget per
//!   tick — zero background thread lifetime hazards on hot-reload!).
//! - Strict safety guards before every write & GPU refresh:
//!   1. `fm_head_there`: header signature, vertex count, base & step unchanged.
//!   2. `fm_ped_head(ped) == h.at`: the active ped currently wears this exact head blob.
//!   3. `fm_holds`: byte-for-byte verification of current vertex words (`orig` or our last `cur`).
//!   4. `!shared_with_other_ped`: never deform a head blob currently shared with another live ped.
//!   5. 8-second quiet window after character switch, load, or `> 1.0 s` tick gap.
//!   6. Clean restore of `h.orig` on reset / unload.
//! - Dual-Path GPU Vertex Refresh:
//!   - Path 1 (preferred): host executable `larp_refresh` + `larp_refresh_version` (`== 1`).
//!   - Path 2 (fallback, strictly read-only introspection of `game_base + 0x009B_1CC0` — NEVER
//!     patches `0x009B_1CC0`!): matches both `vertexCopy` (`update` / `updateWithRbx` /
//!     `updateWithR15`) and `splitCopy` (`noteWindows` + `updatePieces`), verifies globals point to
//!     `0x09E1_DAC0/C8/D0`, and invokes inside a VEH-guarded wrapper with permanent disable on fault.

use alloc::vec::Vec;

/// Signature of GTA VI 1.0.2.1 LOD0 story head vertex blobs (`0x4042` tag + stream header).
pub const FM_SIG_L0: u64 = 0x03D6_C426_0000_4042;

/// Number of LOD0 head-mesh vertex sliders.
pub const NUM_MESH_SLIDERS: usize = 17;

pub const FM_JAW_S: usize = 0;
pub const FM_JAW_W: usize = 1;
pub const FM_JAW_F: usize = 2;
pub const FM_JAW_U: usize = 3;
pub const FM_CHIN_S: usize = 4;
pub const FM_CHIN_W: usize = 5;
pub const FM_CHIN_F: usize = 6;
pub const FM_CHIN_U: usize = 7;
pub const FM_CHEEK_S: usize = 8;
pub const FM_CHEEK_O: usize = 9;
pub const FM_CHEEK_U: usize = 10;
pub const FM_NOSE_W: usize = 11;
pub const FM_NOSE_L: usize = 12;
pub const FM_NOSE_U: usize = 13;
pub const FM_NOSE_B: usize = 14;
pub const FM_LIP_F: usize = 15;
pub const FM_MOUTH_W: usize = 16;

/// Renderer vertex-copy hook RVA (read-only introspection only — NEVER patched!).
pub const ML_RVA_FILL0: usize = 0x009B_1CC0;
/// Title window globals verified inside the renderer callback.
pub const ML_RVA_WIN_A: usize = 0x09E1_DAC0;
pub const ML_RVA_WIN_SIZE: usize = 0x09E1_DAC8;
pub const ML_RVA_WIN_B: usize = 0x09E1_DAD0;

/// Quiet window after character switch, load, or `> 1.0 s` tick gap (8 seconds).
pub const QUIET_WINDOW_MS: u64 = 8_000;
/// Drag debounce for vertex rebuilds while sliders are actively scrubbing (60 ms).
pub const DRAG_DEBOUNCE_MS: u64 = 60;
/// Backoff after a pre-write safety guard early-returns while `want != applied` (500 ms).
pub const GUARD_BACKOFF_MS: u64 = 500;

/// Pure drag-debounce & guard-backoff scheduler for `face_mesh` rebuilds (host-testable).
#[derive(Clone, Copy, Debug)]
pub struct MeshDebounce {
    pending: [f32; NUM_MESH_SLIDERS],
    has_pending: bool,
    changed_at_ms: u64,
    backoff_until_ms: u64,
}

impl MeshDebounce {
    pub const fn new() -> Self {
        Self {
            pending: [0.0; NUM_MESH_SLIDERS],
            has_pending: false,
            changed_at_ms: 0,
            backoff_until_ms: 0,
        }
    }

    /// Returns `true` when `want` has settled past `DRAG_DEBOUNCE_MS` and is outside backoff.
    /// Explicit restore-to-vanilla (`want == 0` while `applied != 0`) ALWAYS bypasses the 60 ms drag
    /// debounce so `Restore Face to Vanilla` takes effect on the very first tick!
    pub fn ready_to_apply(
        &mut self,
        want: &[f32; NUM_MESH_SLIDERS],
        applied: &[f32; NUM_MESH_SLIDERS],
        has_applied: bool,
        now_ms: u64,
    ) -> bool {
        if has_applied && want == applied {
            self.has_pending = false;
            return false;
        }
        let restoring_to_vanilla = want.iter().all(|&v| v.abs() < 1e-4)
            && applied.iter().any(|&v| v.abs() >= 1e-4);
        if restoring_to_vanilla {
            self.pending = *want;
            self.has_pending = false;
            self.backoff_until_ms = 0;
            return true;
        }
        if now_ms < self.backoff_until_ms {
            return false;
        }
        if !self.has_pending || self.pending != *want {
            self.pending = *want;
            self.has_pending = true;
            self.changed_at_ms = now_ms;
            // First apply after load/reset applies immediately if not actively scrubbing a second edit.
            return !has_applied;
        }
        now_ms.saturating_sub(self.changed_at_ms) >= DRAG_DEBOUNCE_MS
    }

    pub fn note_guard_backoff(&mut self, now_ms: u64) {
        self.backoff_until_ms = now_ms.saturating_add(GUARD_BACKOFF_MS);
    }

    pub fn note_applied(&mut self) {
        self.has_pending = false;
        self.backoff_until_ms = 0;
    }
}

/// Pure dirty-state predicate for a `face_mesh` slot (host-testable):
/// `true` while a head still holds deformed vertices (`mine`), awaits GPU refresh (`display_pending`),
/// or retains non-zero applied mesh values so `lib.rs` keeps ticking until vanilla restore completes!
#[inline]
pub fn is_head_state_dirty(
    mine: bool,
    display_pending: bool,
    has_applied: bool,
    applied: &[f32; NUM_MESH_SLIDERS],
) -> bool {
    mine || display_pending || (has_applied && applied.iter().any(|&v| v.abs() >= 1e-4))
}

/// Filters candidate live `(ped_addr, model_hash)` pairs strictly to other peds sharing the
/// player's exact model hash (`0..=1` ped instead of 60 random world NPCs!).
pub fn filter_same_model_peds(
    my_ped: usize,
    my_model_hash: u64,
    candidates: impl IntoIterator<Item = (usize, u64)>,
) -> Vec<usize> {
    let mut out = Vec::new();
    for (addr, model_hash) in candidates {
        if addr >= 0x1_0000 && addr != my_ped && model_hash == my_model_hash && !out.contains(&addr) {
            out.push(addr);
        }
    }
    out
}

/// Parsed metadata of one `0x4042` vertex blob header (`0x80` bytes).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FmBlob {
    pub at: usize,
    pub sig: u64,
    pub n: u32,
    pub axis_mode: u32,
    pub base: [f32; 3],
    pub step: [f32; 3],
    pub nrm_off: u32,
    pub nrm8: u64,
}

/// Face landmarks derived from a decoded head mesh (model meters: X side, -Y forward, +Z up).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FsLm {
    pub tip_y: f32,
    pub tip_z: f32,
    pub m_z: f32,
    pub mouth_z: f32,
    pub pog_z: f32,
    pub sub_z: f32,
}

#[inline]
fn f32_le(hdr: &[u8], off: usize) -> f32 {
    f32::from_le_bytes([hdr[off], hdr[off + 1], hdr[off + 2], hdr[off + 3]])
}

#[inline]
fn u32_le(hdr: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([hdr[off], hdr[off + 1], hdr[off + 2], hdr[off + 3]])
}

#[inline]
fn sqrt_f32(x: f32) -> f32 {
    if x <= 0.0 || !x.is_finite() {
        return 0.0;
    }
    let mut g = x * 0.5 + 0.5;
    for _ in 0..7 {
        g = 0.5 * (g + x / g);
    }
    g
}

#[inline]
fn round_f64(v: f64) -> f64 {
    if v >= 0.0 {
        ((v + 0.5) as i64) as f64
    } else {
        -(((-v + 0.5) as i64) as f64)
    }
}

/// Maps `axis_mode` (`+0x6C`) to `[slot_for_X, slot_for_Y, slot_for_Z]`.
/// - `0`: story heads (`slot 0 = Z`, `slot 1 = Y`, `slot 2 = X`)
/// - `1`: `[1, 2, 0]`
/// - `2`: `[0, 1, 2]`
#[inline]
pub const fn axis_slots(axis_mode: u32) -> Option<[usize; 3]> {
    match axis_mode {
        0 => Some([2, 1, 0]),
        1 => Some([1, 2, 0]),
        2 => Some([0, 1, 2]),
        _ => None,
    }
}

/// Parses a `0x80`-byte `0x4042` vertex blob header (pure; `nrm8` is filled by caller if available).
pub fn fm_parse_header(at: usize, hdr: &[u8; 0x80], nrm8: u64) -> Option<FmBlob> {
    if u32_le(hdr, 0) != 0x4042 {
        return None;
    }
    let mut mn = u32::MAX;
    for s in 1..23usize {
        let v = u32_le(hdr, s * 4);
        let off = (v >> 8).wrapping_mul(2);
        if off > 0x80 && off < mn {
            mn = off;
        }
    }
    if mn == u32::MAX || mn <= 0x80 {
        return None;
    }
    let n = (mn - 0x80) / 8;
    if n == 0 || n >= 200_000 {
        return None;
    }
    let base = [f32_le(hdr, 0x60), f32_le(hdr, 0x64), f32_le(hdr, 0x68)];
    let axis_mode = u32_le(hdr, 0x6C);
    let step = [f32_le(hdr, 0x70), f32_le(hdr, 0x74), f32_le(hdr, 0x78)];
    axis_slots(axis_mode)?;
    for k in 0..3 {
        if !base[k].is_finite() || !step[k].is_finite() || step[k] <= 0.0 || step[k] > 1.0 {
            return None;
        }
    }
    let sig = u64::from_le_bytes([
        hdr[0], hdr[1], hdr[2], hdr[3], hdr[4], hdr[5], hdr[6], hdr[7],
    ]);
    let nrm_off = (u32_le(hdr, 8) >> 8).wrapping_mul(2);
    Some(FmBlob { at, sig, n, axis_mode, base, step, nrm_off, nrm8 })
}

/// Unpacks one 64-bit quantized `0x4042` vertex word into `(a: 24-bit, b: 24-bit, c: 16-bit)`.
#[inline]
pub const fn fm_dec(q: u64) -> (u32, u32, u32) {
    let a = ((((q >> 16) & 0xFFFF) << 8) | (q & 0xFF)) as u32;
    let b = ((((q >> 32) & 0xFFFF) << 8) | ((q >> 8) & 0xFF)) as u32;
    let c = (q >> 48) as u32;
    (a, b, c)
}

/// Packs `(a: 24-bit, b: 24-bit, c: 16-bit)` back into one 64-bit quantized `0x4042` vertex word.
#[inline]
pub const fn fm_enc(a: u32, b: u32, c: u32) -> u64 {
    ((((a >> 8) & 0xFFFF) as u64) << 16)
        | ((a & 0xFF) as u64)
        | ((((b >> 8) & 0xFFFF) as u64) << 32)
        | (((b & 0xFF) as u64) << 8)
        | (((c & 0xFFFF) as u64) << 48)
}

/// Decodes one quantized vertex word using `(axis_mode, base, step)` into model `(X, Y, Z)`.
#[inline]
pub fn fm_decode_word(q: u64, axis_mode: u32, base: &[f32; 3], step: &[f32; 3]) -> [f64; 3] {
    let (a, b, c) = fm_dec(q);
    let raw = [
        f64::from(base[0]) + f64::from(step[0]) * f64::from(a),
        f64::from(base[1]) + f64::from(step[1]) * f64::from(b),
        f64::from(base[2]) + f64::from(step[2]) * f64::from(c),
    ];
    let [sx, sy, sz] = axis_slots(axis_mode).unwrap_or([2, 1, 0]);
    [raw[sx], raw[sy], raw[sz]]
}

/// Decodes all quantized vertex words into a flat `[X, Y, Z, ...]` vector of length `3 * words.len()`.
pub fn fm_decode_all(words: &[u64], axis_mode: u32, base: &[f32; 3], step: &[f32; 3]) -> Vec<f64> {
    let mut out = Vec::with_capacity(words.len() * 3);
    for &q in words {
        let p = fm_decode_word(q, axis_mode, base, step);
        out.push(p[0]);
        out.push(p[1]);
        out.push(p[2]);
    }
    out
}

/// Encodes model `(x, y, z)` back into one 64-bit quantized `0x4042` vertex word for `axis_mode` 0/1/2.
#[inline]
pub fn fm_encode(axis_mode: u32, base: &[f32; 3], step: &[f32; 3], x: f64, y: f64, z: f64) -> u64 {
    let [sx, sy, sz] = axis_slots(axis_mode).unwrap_or([2, 1, 0]);
    let mut slot_vals = [0.0f64; 3];
    slot_vals[sx] = x;
    slot_vals[sy] = y;
    slot_vals[sz] = z;
    let q_slot = |idx: usize, hi: f64| -> u32 {
        let t = round_f64((slot_vals[idx] - f64::from(base[idx])) / f64::from(step[idx]));
        if !t.is_finite() || t < 0.0 {
            0
        } else if t > hi {
            hi as u32
        } else {
            t as u32
        }
    };
    fm_enc(
        q_slot(0, 16_777_215.0),
        q_slot(1, 16_777_215.0),
        q_slot(2, 65_535.0),
    )
}

/// Smoothstep (`e0 > e1` runs in reverse).
#[inline]
pub fn fs_ss(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Extracts nose-tip, menton, mouth, pogonion, and subnasale landmarks from decoded vertex coordinates.
pub fn fs_landmarks(pts: &[f64]) -> Option<FsLm> {
    let n = pts.len() / 3;
    if n < 1000 || pts.len() != n * 3 {
        return None;
    }
    let mut tip_i = 0usize;
    for i in 1..n {
        if pts[3 * i + 1] < pts[3 * tip_i + 1] {
            tip_i = i;
        }
    }
    let tip_y = pts[3 * tip_i + 1] as f32;
    let tip_z = pts[3 * tip_i + 2] as f32;
    let mut m_z = 1e9f32;
    for i in 0..n {
        let x = pts[3 * i] as f32;
        let y = pts[3 * i + 1] as f32;
        let z = pts[3 * i + 2] as f32;
        if x.abs() < 0.006 && y < tip_y + 0.035 && z < tip_z && z < m_z {
            m_z = z;
        }
    }
    let l = tip_z - m_z;
    if !(l > 0.05 && l < 0.13) {
        return None;
    }
    Some(FsLm {
        tip_y,
        tip_z,
        m_z,
        mouth_z: tip_z - 0.43 * l,
        pog_z: tip_z - 0.80 * l,
        sub_z: tip_z - 0.21 * l,
    })
}

/// Validates whether a decoded `0x4042` vertex mesh (`[x, y, z, ...]`, GTA VI model meters)
/// has true human head geometry (bounding box + centered midline + nose/menton landmarks),
/// returning `Ok(())` or a crisp rejection reason for diagnostics.
pub fn diagnose_head_shaped_mesh(pts: &[f64]) -> Result<(), &'static str> {
    let n = pts.len() / 3;
    if n < 1_500 || n > 35_000 || pts.len() != n * 3 {
        return Err("vert_count");
    }
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for i in 0..n {
        let x = pts[3 * i];
        let y = pts[3 * i + 1];
        let z = pts[3 * i + 2];
        if !x.is_finite() || !y.is_finite() || !z.is_finite() {
            return Err("non_finite");
        }
        if x < lo[0] { lo[0] = x; }
        if x > hi[0] { hi[0] = x; }
        if y < lo[1] { lo[1] = y; }
        if y > hi[1] { hi[1] = y; }
        if z < lo[2] { lo[2] = z; }
        if z > hi[2] { hi[2] = z; }
    }
    let sx = hi[0] - lo[0];
    let sy = hi[1] - lo[1];
    let sz = hi[2] - lo[2];
    let cx = 0.5 * (lo[0] + hi[0]);
    if !(0.10..=0.36).contains(&sx) {
        return Err("x_span");
    }
    if !(0.11..=0.38).contains(&sy) {
        return Err("y_span");
    }
    if !(0.13..=0.46).contains(&sz) {
        return Err("z_span");
    }
    if cx.abs() > 0.10 {
        return Err("off_center");
    }
    if hi[2] < 0.25 || lo[2] < 0.05 {
        return Err("low_z");
    }
    if fs_landmarks(pts).is_none() {
        return Err("no_landmarks");
    }
    Ok(())
}

/// Validates whether a decoded `0x4042` vertex mesh (`[x, y, z, ...]`, GTA VI model meters)
/// has true human head geometry (bounding box + centered midline + nose/menton landmarks).
/// Used to identify swapped/NPC heads (e.g. Mandy, Vicki) whose upper header dword differs from
/// Lucia/Jason's `FM_SIG_L0` while rejecting shirts, hair, pants, hands, and accessories.
pub fn is_head_shaped_mesh(pts: &[f64]) -> bool {
    diagnose_head_shaped_mesh(pts).is_ok()
}

/// Tooth-protection mask applied to all 8 Jaw & Chin sliders so jaw/chin deformation never pushes
/// skin through the animated teeth/gums bones.
#[inline]
pub fn fs_jaw_weight(side: f32, depth: f32, height: f32, m: &FsLm) -> f32 {
    let front = 1.0 - fs_ss(0.050, 0.100, depth);
    let center = 1.0 - fs_ss(0.024, 0.070, side);
    let mouth = 1.0 - fs_ss(0.018, m.mouth_z - m.m_z + 0.010, (height - m.mouth_z).abs());
    1.0 - front * center * mouth
}

/// Accumulates vertex displacement `d` (in meters, model `(X, Y, Z)`) for one of the 17 mesh sliders.
pub fn fs_field(field: usize, mut v: f32, p: [f32; 3], m: &FsLm, d: &mut [f32; 3]) {
    let [x, y, z] = p;
    let ax = x.abs();
    let sx = if x < 0.0 { -1.0 } else if x > 0.0 { 1.0 } else { 0.0 };
    let ry = y - m.tip_y;
    if field <= FM_CHIN_U {
        v *= fs_jaw_weight(ax, ry, z, m);
    }
    let jy = 1.0 - fs_ss(0.104, 0.144, ry);
    let jz = || fs_ss(m.m_z - 0.03, m.m_z, z) * (1.0 - fs_ss(m.mouth_z - 0.005, m.mouth_z + 0.03, z));
    let chin = || {
        fs_ss(m.m_z - 0.03, m.m_z - 0.005, z)
            * (1.0 - fs_ss(m.pog_z + 0.004, m.mouth_z - 0.007, z))
            * (1.0 - fs_ss(0.022, 0.04, ax))
            * (1.0 - fs_ss(0.06, 0.09, ry))
    };
    let zyg = || {
        fs_ss(m.tip_z - 0.015, m.tip_z, z)
            * (1.0 - fs_ss(m.tip_z + 0.012, m.tip_z + 0.024, z))
            * fs_ss(0.035, 0.055, ax)
            * (1.0 - fs_ss(0.09, 0.12, ry))
    };
    let tip = || {
        let r = sqrt_f32(x * x + (z - m.tip_z) * (z - m.tip_z));
        (1.0 - fs_ss(0.006, 0.026, r)) * (1.0 - fs_ss(0.012, 0.03, ry))
    };

    match field {
        FM_JAW_W => d[0] += sx * v * jz() * jy * fs_ss(0.015, 0.05, ax),
        FM_JAW_F => {
            d[1] += -v * fs_ss(m.m_z - 0.03, m.m_z, z) * (1.0 - fs_ss(m.sub_z - 0.008, m.sub_z + 0.012, z)) * jy;
        }
        FM_JAW_U => {
            d[2] += -v
                * (1.0 - fs_ss(m.m_z + 0.005, m.mouth_z - 0.004, z))
                * fs_ss(m.m_z - 0.035, m.m_z - 0.005, z)
                * jy;
        }
        FM_JAW_S => {
            let w = v * jz() * jy;
            d[0] += w * x;
            d[1] += w * (y - (m.tip_y + 0.06));
            d[2] += w * (z - m.mouth_z);
        }
        FM_CHIN_S => {
            let w = v * chin();
            d[0] += w * x;
            d[1] += w * (y - (m.tip_y + 0.035));
            d[2] += w * (z - m.pog_z);
        }
        FM_CHIN_W => d[0] += x * v * chin(),
        FM_CHIN_F => d[1] += -v * chin(),
        FM_CHIN_U => d[2] += v * chin(),
        FM_CHEEK_S => {
            let w = fs_ss(m.mouth_z - 0.02, m.mouth_z, z)
                * (1.0 - fs_ss(m.tip_z + 0.005, m.tip_z + 0.02, z))
                * fs_ss(0.024, 0.04, ax)
                * (1.0 - fs_ss(0.066, 0.08, ax))
                * (1.0 - fs_ss(0.08, 0.11, ry));
            d[0] += sx * 0.75 * 0.02 * v * w;
            d[1] += -0.66 * 0.02 * v * w;
        }
        FM_CHEEK_O => d[0] += sx * v * zyg(),
        FM_CHEEK_U => d[2] += v * zyg(),
        FM_NOSE_W => {
            d[0] += x
                * v
                * fs_ss(m.sub_z - 0.006, m.sub_z, z)
                * (1.0 - fs_ss(m.tip_z + 0.004, m.tip_z + 0.016, z))
                * (1.0 - fs_ss(0.018, 0.03, ax))
                * (1.0 - fs_ss(0.025, 0.045, ry));
        }
        FM_NOSE_L => d[1] += -v * tip(),
        FM_NOSE_U => d[2] += v * tip(),
        FM_NOSE_B => {
            d[1] += -v
                * fs_ss(m.tip_z + 0.006, m.tip_z + 0.014, z)
                * (1.0 - fs_ss(m.tip_z + 0.026, m.tip_z + 0.034, z))
                * (1.0 - fs_ss(0.006, 0.012, ax))
                * (1.0 - fs_ss(0.025, 0.035, ry));
        }
        FM_LIP_F => {
            let w = fs_ss(m.mouth_z - 0.018, m.mouth_z - 0.010, z)
                * (1.0 - fs_ss(m.mouth_z + 0.008, m.mouth_z + 0.016, z))
                * (1.0 - fs_ss(0.018, 0.028, ax))
                * (1.0 - fs_ss(0.015, 0.03, ry));
            let dz = z - m.mouth_z;
            let sz = if dz < 0.0 { -1.0 } else if dz > 0.0 { 1.0 } else { 0.0 };
            d[1] += -v * 0.012 * w;
            // Keep the lip seam shut via smoothstep around `|dz| = 2..6 mm`.
            d[2] += sz * v * 0.008 * w * fs_ss(0.002, 0.006, dz.abs());
        }
        FM_MOUTH_W => {
            d[0] += x
                * v
                * fs_ss(m.mouth_z - 0.02, m.mouth_z - 0.01, z)
                * (1.0 - fs_ss(m.mouth_z + 0.01, m.mouth_z + 0.02, z))
                * (1.0 - fs_ss(0.032, 0.045, ax))
                * (1.0 - fs_ss(0.03, 0.05, ry));
        }
        _ => {}
    }
}

// --- Renderer bytecode pattern matching (pure, tested on host too) -------------------------------

const ANY: u16 = 256;

const PAT_VERTEX_COPY: &[u16] = &[
    0x55, 0x56, 0x57, 0x48, 0x83, 0xEC, 0x40, 0x48, 0x8D, 0x6C, 0x24, 0x40, 0x48, 0xC7, 0x45, 0xF8,
    0xFE, 0xFF, 0xFF, 0xFF, 0x48, 0x89, 0xCF, 0x48, 0x8B, 0x05, ANY, ANY, ANY, ANY, 0xFF, 0xD0,
    0x48, 0x89, 0xC6, 0x48, 0x8B, 0x47, 0x20, 0x48, 0x85, 0xC0, 0x74, 0x22, 0x48, 0x8B, 0x40, 0x20,
    0x48, 0x85, 0xC0, 0x74, 0x19, 0x8B, 0x48, 0x08, 0x44, 0x0F, 0xB7, 0x40, 0x0C, 0x41, 0x81, 0xE0,
    0xFF, 0x0F, 0x00, 0x00, 0x4C, 0x0F, 0xAF, 0xC1, 0x48, 0x8B, 0x50, 0x18, 0xEB, 0x05, 0x45, 0x31,
    0xC0, 0x31, 0xD2, 0x48, 0x8B, 0x05, ANY, ANY, ANY, ANY, 0x48, 0x8B, 0x00, 0x48, 0x8B, 0x0D,
    ANY, ANY, ANY, ANY, 0x48, 0x8B, 0x09, 0x4C, 0x8B, 0x0D, ANY, ANY, ANY, ANY, 0x4D, 0x8B,
    0x09, 0x48, 0x89, 0x45, 0xE0, 0x48, 0x89, 0x4D, 0xE8, 0x4C, 0x89, 0x4D, 0xF0, 0x48, 0x8D, 0x4D,
    0xE0, 0xE8, ANY, ANY, ANY, ANY, 0x90, 0x48, 0x89, 0xF0, 0x48, 0x83, 0xC4, 0x40, 0x5F, 0x5E,
    0x5D, 0xC3,
];

const PAT_UPDATE: &[u16] = &[
    0x55, 0x56, 0x57, 0x48, 0x81, 0xEC, 0xC0, 0x00, 0x00, 0x00, 0x48, 0x8D, 0xAC, 0x24, 0x80, 0x00,
    0x00, 0x00, 0x48, 0xC7, 0x45, 0x38, 0xFE, 0xFF, 0xFF, 0xFF, 0x48, 0x85, 0xD2, 0x0F, 0x84, 0xB9,
    0x01, 0x00, 0x00, 0x4C, 0x89, 0xC6, 0x4D, 0x85, 0xC0, 0x0F, 0x84, 0xAD, 0x01, 0x00, 0x00, 0x48,
    0x89, 0xD7, 0xE8, ANY, ANY, ANY, ANY, 0x48, 0x8B, 0x05, ANY, ANY, ANY, ANY, 0x48, 0x85,
    0xC0, 0x0F, 0x84, 0x95, 0x01, 0x00, 0x00, 0xB1, 0x01, 0x31, 0xC0, 0xF0, 0x0F, 0xB0, 0x0D, ANY,
    ANY, ANY, ANY, 0x0F, 0x85, 0x29, 0x01, 0x00, 0x00,
];

const PAT_UPDATE_RBX: &[u16] = &[
    0x55, 0x56, 0x57, 0x53, 0x48, 0x81, 0xEC, 0xB8, 0x00, 0x00, 0x00, 0x48, 0x8D, 0xAC, 0x24, 0x80,
    0x00, 0x00, 0x00, 0x48, 0xC7, 0x45, 0x30, 0xFE, 0xFF, 0xFF, 0xFF, 0x48, 0x85, 0xD2, 0x0F, 0x84,
    0xD9, 0x01, 0x00, 0x00, 0x4C, 0x89, 0xC6, 0x4D, 0x85, 0xC0, 0x0F, 0x84, 0xCD, 0x01, 0x00, 0x00,
    0x48, 0x89, 0xD7, 0xE8, ANY, ANY, ANY, ANY, 0x48, 0x8B, 0x05, ANY, ANY, ANY, ANY, 0x48,
    0x85, 0xC0, 0x0F, 0x84, 0xB5, 0x01, 0x00, 0x00, 0xB1, 0x01, 0x31, 0xC0, 0xF0, 0x0F, 0xB0, 0x0D,
    ANY, ANY, ANY, ANY, 0x0F, 0x85, 0x49, 0x01, 0x00, 0x00,
];

const PAT_UPDATE_R15: &[u16] = &[
    0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x81, 0xEC, 0x98,
    0x00, 0x00, 0x00, 0x48, 0x8D, 0xAC, 0x24, 0x80, 0x00, 0x00, 0x00, 0x48, 0xC7, 0x45, 0x10, 0xFE,
    0xFF, 0xFF, 0xFF, 0x48, 0x85, 0xD2, 0x0F, 0x84, 0x7F, 0x04, 0x00, 0x00, 0x4C, 0x89, 0xC6, 0x4D,
    0x85, 0xC0, 0x0F, 0x84, 0x73, 0x04, 0x00, 0x00, 0x49, 0x89, 0xD7, 0xE8, ANY, ANY, ANY, ANY,
    0x48, 0x8B, 0x05, ANY, ANY, ANY, ANY, 0x48, 0x85, 0xC0, 0x0F, 0x84, 0x5B, 0x04, 0x00, 0x00,
    0xB1, 0x01, 0x31, 0xC0, 0xF0, 0x0F, 0xB0, 0x0D, ANY, ANY, ANY, ANY, 0x0F, 0x85, 0xEC, 0x03,
    0x00, 0x00,
];

const PAT_SPLIT_COPY: &[u16] = &[
    0x55, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x48, 0x48, 0x8D, 0x6C, 0x24, 0x40, 0x48, 0xC7, 0x45,
    0x00, 0xFE, 0xFF, 0xFF, 0xFF, 0x48, 0x89, 0xCF, 0x48, 0x8B, 0x05, ANY, ANY, ANY, ANY, 0xFF,
    0xD0, 0x48, 0x89, 0xC6, 0x48, 0x8B, 0x47, 0x20, 0x48, 0x85, 0xC0, 0x74, 0x20, 0x48, 0x8B, 0x40,
    0x20, 0x48, 0x85, 0xC0, 0x74, 0x17, 0x8B, 0x48, 0x08, 0x0F, 0xB7, 0x78, 0x0C, 0x81, 0xE7, 0xFF,
    0x0F, 0x00, 0x00, 0x48, 0x0F, 0xAF, 0xF9, 0x48, 0x8B, 0x58, 0x18, 0xEB, 0x04, 0x31, 0xFF, 0x31,
    0xDB, 0x48, 0x8B, 0x05, ANY, ANY, ANY, ANY, 0x48, 0x8B, 0x00, 0x48, 0x8B, 0x0D, ANY, ANY,
    ANY, ANY, 0x48, 0x8B, 0x09, 0x48, 0x8B, 0x15, ANY, ANY, ANY, ANY, 0x48, 0x8B, 0x12, 0x48,
    0x89, 0x45, 0xE8, 0x48, 0x89, 0x4D, 0xF0, 0x48, 0x89, 0x55, 0xF8, 0x48, 0x85, 0xFF, 0x74, 0x1B,
    0x48, 0x85, 0xDB, 0x74, 0x16, 0x48, 0x8D, 0x4D, 0xE8, 0xE8, ANY, ANY, ANY, ANY, 0x90, 0x48,
    0x89, 0xD9, 0x48, 0x89, 0xFA, 0xE8, ANY, ANY, ANY, ANY, 0x90, 0x48, 0x89, 0xF0, 0x48, 0x83,
    0xC4, 0x48, 0x5B, 0x5F, 0x5E, 0x5D, 0xC3,
];

const PAT_NOTE_WINDOWS: &[u16] = &[
    0x56, 0x48, 0x81, 0xEC, 0x10, 0x01, 0x00, 0x00, 0x4C, 0x8B, 0x05, ANY, ANY, ANY, ANY, 0x48,
    0x8B, 0x11, 0x48, 0x8B, 0x41, 0x08, 0x49, 0x39, 0xC0, 0x75, 0x1D, 0x4C, 0x8B, 0x05, ANY, ANY,
    ANY, ANY, 0x49, 0x39, 0xD0, 0x75, 0x11, 0x4C, 0x8B, 0x05, ANY, ANY, ANY, ANY, 0x4C, 0x3B,
    0x41, 0x10, 0x0F, 0x84, 0xB3, 0x01, 0x00, 0x00,
];

const PAT_UPDATE_PIECES: &[u16] = &[
    0x55, 0x56, 0x57, 0x48, 0x81, 0xEC, 0xC0, 0x00, 0x00, 0x00, 0x48, 0x8D, 0xAC, 0x24, 0x80, 0x00,
    0x00, 0x00, 0x48, 0xC7, 0x45, 0x38, 0xFE, 0xFF, 0xFF, 0xFF, 0x48, 0x8B, 0x05, ANY, ANY, ANY,
    ANY, 0x48, 0x85, 0xD2, 0x0F, 0x84, 0xC2, 0x01, 0x00, 0x00, 0x48, 0x85, 0xC0, 0x0F, 0x84, 0xB9,
    0x01, 0x00, 0x00, 0x41, 0xB0, 0x01, 0x31, 0xC0, 0xF0, 0x44, 0x0F, 0xB0, 0x05, ANY, ANY, ANY,
    ANY, 0x0F, 0x85, 0x2F, 0x01, 0x00, 0x00, 0x48, 0x8B, 0x05, ANY, ANY, ANY, ANY, 0x48, 0xD1,
    0xE0, 0x48, 0x85, 0xC0, 0x0F, 0x85, 0x4A, 0x01, 0x00, 0x00, 0x31, 0xC0, 0x44, 0x0F, 0xB6, 0x05,
    ANY, ANY, ANY, ANY, 0x48, 0x83, 0x3D, ANY, ANY, ANY, ANY, 0xFF, 0x0F, 0x84, 0x5B, 0x01,
    0x00, 0x00, 0x89, 0x45, 0x30, 0x48, 0x01, 0xCA, 0x48, 0x89, 0x4D, 0x20, 0x48, 0x89, 0x55, 0x18,
];

#[inline]
pub fn matches_pattern(code: &[u8], pat: &[u16]) -> bool {
    if code.len() < pat.len() {
        return false;
    }
    for (i, &p) in pat.iter().enumerate() {
        if p != ANY && p != u16::from(code[i]) {
            return false;
        }
    }
    true
}

#[inline]
pub fn rip_target(src: usize, code: &[u8], off: usize) -> Option<usize> {
    if off + 4 > code.len() {
        return None;
    }
    let rel = i32::from_le_bytes([code[off], code[off + 1], code[off + 2], code[off + 3]]);
    Some((src as isize).wrapping_add((off + 4) as isize).wrapping_add(rel as isize) as usize)
}

/// Computes all deformed quantized words from `orig` + decoded `pts` + `landmarks` + 17 `want` values.
/// Returns `(out_words, moved_count, max_disp_meters)`.
pub fn compute_deformed_words(
    orig: &[u64],
    pts: &[f64],
    axis_mode: u32,
    base: &[f32; 3],
    step: &[f32; 3],
    lm: &FsLm,
    want: &[f32; NUM_MESH_SLIDERS],
) -> (Vec<u64>, u32, f32) {
    let mut out = orig.to_vec();
    let mut moved = 0u32;
    let mut most = 0.0f32;
    let n = orig.len();
    for i in 0..n {
        let p = [pts[3 * i] as f32, pts[3 * i + 1] as f32, pts[3 * i + 2] as f32];
        let mut d = [0.0f32; 3];
        for (f, &val) in want.iter().enumerate() {
            if val != 0.0 {
                fs_field(f, val, p, lm, &mut d);
            }
        }
        let len = sqrt_f32(d[0] * d[0] + d[1] * d[1] + d[2] * d[2]);
        if !(len > 1e-6) || !len.is_finite() {
            continue;
        }
        out[i] = fm_encode(
            axis_mode,
            base,
            step,
            pts[3 * i] + f64::from(d[0]),
            pts[3 * i + 1] + f64::from(d[1]),
            pts[3 * i + 2] + f64::from(d[2]),
        );
        moved += 1;
        if len > most {
            most = len;
        }
    }
    (out, moved, most)
}

// =================================================================================================
// Windows x64 Runtime: Safe PEB Memory Primitives, Time-Sliced Scanner, Dual-Path GPU Refresh, Tick
// =================================================================================================

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
mod runtime {
    use super::*;
    use alloc::collections::{BTreeMap, BTreeSet};
    use alloc::vec;
    use core::ffi::c_void;
    use core::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
    use viper_rt::{hooks, sys, win32};

    const MEM_COMMIT: u32 = 0x1000;
    const MEM_IMAGE: u32 = 0x0100_0000;
    const PAGE_NOACCESS: u32 = 0x01;
    const PAGE_GUARD: u32 = 0x100;
    const PAGE_EXECUTE: u32 = 0x10;
    const PAGE_EXECUTE_READ: u32 = 0x20;
    const PAGE_EXECUTE_READWRITE: u32 = 0x40;
    const PAGE_EXECUTE_WRITECOPY: u32 = 0x80;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct MemoryBasicInfo {
        base_address: usize,
        allocation_base: usize,
        allocation_protect: u32,
        partition_id: u16,
        _pad: u16,
        region_size: usize,
        state: u32,
        protect: u32,
        mem_type: u32,
        _pad2: u32,
    }

    type FnVirtualQuery =
        unsafe extern "system" fn(*const c_void, *mut MemoryBasicInfo, usize) -> usize;
    type FnReadProcessMemory =
        unsafe extern "system" fn(*mut c_void, *const c_void, *mut c_void, usize, *mut usize) -> i32;
    type FnWriteProcessMemory =
        unsafe extern "system" fn(*mut c_void, *mut c_void, *const c_void, usize, *mut usize) -> i32;
    type FnAddVeh = unsafe extern "system" fn(u32, *const c_void) -> *mut c_void;
    type FnRemoveVeh = unsafe extern "system" fn(*mut c_void) -> u32;

    static FN_VQ: AtomicUsize = AtomicUsize::new(0);
    static FN_RPM: AtomicUsize = AtomicUsize::new(0);
    static FN_WPM: AtomicUsize = AtomicUsize::new(0);
    static FN_ADD_VEH: AtomicUsize = AtomicUsize::new(0);
    static FN_REM_VEH: AtomicUsize = AtomicUsize::new(0);
    static K32_INIT: AtomicBool = AtomicBool::new(false);

    #[inline]
    fn current_process() -> *mut c_void {
        usize::MAX as *mut c_void
    }

    #[inline]
    fn current_tid() -> u32 {
        let tid: u32;
        unsafe {
            core::arch::asm!("mov {:e}, gs:[0x48]", out(reg) tid, options(nostack, readonly, preserves_flags));
        }
        tid
    }

    /// Reads the host executable's `ImageBaseAddress` directly from `PEB + 0x10` (`gs:[0x60]`).
    #[inline]
    fn host_image_base() -> usize {
        let peb: usize;
        unsafe {
            core::arch::asm!("mov {}, gs:[0x60]", out(reg) peb, options(nostack, readonly, preserves_flags));
        }
        if peb < 0x1_0000 {
            return 0;
        }
        unsafe { *((peb + 0x10) as *const usize) }
    }

    fn ensure_k32() {
        if K32_INIT.load(Ordering::Acquire) {
            return;
        }
        unsafe {
            if let Some(p) = win32::resolve_proc("kernel32.dll", "VirtualQuery") {
                FN_VQ.store(p as usize, Ordering::Release);
            }
            if let Some(p) = win32::resolve_proc("kernel32.dll", "ReadProcessMemory") {
                FN_RPM.store(p as usize, Ordering::Release);
            }
            if let Some(p) = win32::resolve_proc("kernel32.dll", "WriteProcessMemory") {
                FN_WPM.store(p as usize, Ordering::Release);
            }
            if let Some(p) = win32::resolve_proc("kernel32.dll", "AddVectoredExceptionHandler") {
                FN_ADD_VEH.store(p as usize, Ordering::Release);
            }
            if let Some(p) = win32::resolve_proc("kernel32.dll", "RemoveVectoredExceptionHandler") {
                FN_REM_VEH.store(p as usize, Ordering::Release);
            }
        }
        K32_INIT.store(true, Ordering::Release);
    }

    fn vq(addr: usize) -> Option<MemoryBasicInfo> {
        ensure_k32();
        let f = FN_VQ.load(Ordering::Acquire);
        if f == 0 {
            return None;
        }
        let mut mbi = MemoryBasicInfo::default();
        let got = unsafe {
            let func: FnVirtualQuery = core::mem::transmute(f);
            func(addr as *const c_void, &mut mbi, core::mem::size_of::<MemoryBasicInfo>())
        };
        (got == core::mem::size_of::<MemoryBasicInfo>()).then_some(mbi)
    }

    /// Zero-syscall VEH-guarded read via `crate::safe_mem::try_read_bytes`!
    #[inline]
    fn safe_read(addr: usize, dst: &mut [u8]) -> bool {
        crate::safe_mem::try_read_bytes(addr, dst)
    }

    #[inline]
    fn safe_read_u64(addr: usize) -> Option<u64> {
        crate::safe_mem::try_read::<u64>(addr)
    }

    #[inline]
    fn safe_read_u32(addr: usize) -> Option<u32> {
        crate::safe_mem::try_read::<u32>(addr)
    }

    #[inline]
    fn safe_read_u16(addr: usize) -> Option<u16> {
        crate::safe_mem::try_read::<u16>(addr)
    }

    /// Zero-syscall VEH-guarded write via `crate::safe_mem::try_write_bytes`!
    #[inline]
    fn safe_write(addr: usize, src: &[u8]) -> bool {
        crate::safe_mem::try_write_bytes(addr, src)
    }

    // --- Leaf x64 VEH wrapper for guarded renderer callback invocation ---------------------------

    static GUARD_ACTIVE: AtomicBool = AtomicBool::new(false);
    static GUARD_TID: AtomicU32 = AtomicU32::new(0);
    static GUARD_RESUME_RIP: AtomicUsize = AtomicUsize::new(0);
    static GUARD_SAVED_RSP: AtomicUsize = AtomicUsize::new(0);

    #[repr(C)]
    struct ExceptionPointers {
        record: *const u32,
        context: *mut u8,
    }

    unsafe extern "system" fn guarded_call_veh(ep: *mut ExceptionPointers) -> i32 {
        if !GUARD_ACTIVE.load(Ordering::Acquire) || current_tid() != GUARD_TID.load(Ordering::Acquire) {
            return 0; // EXCEPTION_CONTINUE_SEARCH
        }
        if ep.is_null() {
            return 0;
        }
        let rec = (*ep).record;
        let ctx = (*ep).context;
        if rec.is_null() || ctx.is_null() {
            return 0;
        }
        let code = *rec;
        let is_hw_fault = matches!(
            code,
            0xC000_0005 // ACCESS_VIOLATION
                | 0xC000_0006 // IN_PAGE_ERROR
                | 0xC000_001D // ILLEGAL_INSTRUCTION
                | 0xC000_0094 // INTEGER_DIVIDE_BY_ZERO
                | 0xC000_0096 // PRIV_INSTRUCTION
                | 0x8000_0002 // DATATYPE_MISALIGNMENT
        );
        if !is_hw_fault {
            return 0;
        }
        GUARD_ACTIVE.store(false, Ordering::Release);
        // x64 CONTEXT offsets: Rax = 0x78, Rsp = 0x98, Rip = 0xF8.
        *(ctx.add(0x78) as *mut u64) = 0;
        *(ctx.add(0x98) as *mut u64) = GUARD_SAVED_RSP.load(Ordering::Acquire) as u64;
        *(ctx.add(0xF8) as *mut u64) = GUARD_RESUME_RIP.load(Ordering::Acquire) as u64;
        -1 // EXCEPTION_CONTINUE_EXECUTION
    }

    /// Invokes `thunk(arg)` with callee-saved registers & `rsp` preserved across a VEH recovery.
    /// Returns `1` if `thunk(arg)` returned normally, or `0` if a hardware fault was caught.
    #[unsafe(naked)]
    unsafe extern "win64" fn veh_invoke_raw(
        _thunk: extern "win64" fn(*mut c_void) -> u32,
        _arg: *mut c_void,
        _out_ret: *mut u32,
    ) -> u32 {
        core::arch::naked_asm!(
            "push rbx",
            "push rbp",
            "push rdi",
            "push rsi",
            "push r12",
            "push r13",
            "push r14",
            "push r15",
            "sub rsp, 0x28",
            "mov r12, r8", // out_ret
            "lea rax, [rip + 2f]",
            "mov [rip + {resume_rip}], rax",
            "mov [rip + {saved_rsp}], rsp",
            "mov byte ptr [rip + {active}], 1",
            "mov rax, rcx", // thunk
            "mov rcx, rdx", // arg
            "call rax",
            "mov byte ptr [rip + {active}], 0",
            "mov dword ptr [r12], eax",
            "mov eax, 1",
            "jmp 3f",
            "2:",
            "xor eax, eax",
            "3:",
            "add rsp, 0x28",
            "pop r15",
            "pop r14",
            "pop r13",
            "pop r12",
            "pop rsi",
            "pop rdi",
            "pop rbp",
            "pop rbx",
            "ret",
            resume_rip = sym GUARD_RESUME_RIP,
            saved_rsp = sym GUARD_SAVED_RSP,
            active = sym GUARD_ACTIVE,
        );
    }

    fn call_guarded(thunk: extern "win64" fn(*mut c_void) -> u32, arg: *mut c_void) -> Option<u32> {
        ensure_k32();
        let add_f = FN_ADD_VEH.load(Ordering::Acquire);
        let rem_f = FN_REM_VEH.load(Ordering::Acquire);
        if add_f == 0 || rem_f == 0 {
            return None;
        }
        let handle = unsafe {
            let f: FnAddVeh = core::mem::transmute(add_f);
            f(1, guarded_call_veh as *const () as *const c_void)
        };
        if handle.is_null() {
            return None;
        }
        GUARD_TID.store(current_tid(), Ordering::Release);
        let mut ret = 0u32;
        let ok = unsafe { veh_invoke_raw(thunk, arg, &mut ret) };
        GUARD_ACTIVE.store(false, Ordering::Release);
        unsafe {
            let f: FnRemoveVeh = core::mem::transmute(rem_f);
            f(handle);
        }
        (ok != 0).then_some(ret)
    }

    // --- Dual-Path GPU Vertex Refresh (`face_display.inc`) ---------------------------------------

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct MlWindows {
        cpu: u64,
        size: u64,
        gpu: u64,
    }

    struct RefreshState {
        api_checked: bool,
        api_fn: usize,
        faulted: bool,
        direct_state: i32, // 0 = unchecked/retry, 1 = usable, -1 = unsupported, -2 = faulted
        direct_retry_ms: u64,
        direct_fn: usize,
        direct_note_fn: usize,
        logged_mode: bool,
    }

    impl RefreshState {
        const fn new() -> Self {
            Self {
                api_checked: false,
                api_fn: 0,
                faulted: false,
                direct_state: 0,
                direct_retry_ms: 0,
                direct_fn: 0,
                direct_note_fn: 0,
                logged_mode: false,
            }
        }
    }

    fn local_host_region(addr: usize, len: usize, want_code: bool) -> bool {
        let host = host_image_base();
        if host == 0 || addr < 0x1_0000 || len == 0 {
            return false;
        }
        let Some(mbi) = vq(addr) else {
            return false;
        };
        if mbi.allocation_base != host
            || mbi.state != MEM_COMMIT
            || mbi.mem_type != MEM_IMAGE
            || (mbi.protect & (PAGE_NOACCESS | PAGE_GUARD)) != 0
        {
            return false;
        }
        let access = mbi.protect & 0xFF;
        let is_exec = matches!(
            access,
            PAGE_EXECUTE | PAGE_EXECUTE_READ | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY
        );
        is_exec == want_code
            && len <= mbi.region_size
            && addr.saturating_sub(mbi.base_address) <= mbi.region_size - len
    }

    fn matches_host_update(addr: usize, pat: &[u16]) -> bool {
        if !local_host_region(addr, pat.len(), true) {
            return false;
        }
        let mut buf = [0u8; 160];
        if pat.len() > buf.len() || !safe_read(addr, &mut buf[..pat.len()]) {
            return false;
        }
        matches_pattern(&buf[..pat.len()], pat)
    }

    #[repr(C)]
    struct CallApiVersionArg {
        func: usize,
    }
    extern "win64" fn thunk_api_version(p: *mut c_void) -> u32 {
        unsafe {
            let a = &*(p as *const CallApiVersionArg);
            let f: unsafe extern "system" fn() -> u32 = core::mem::transmute(a.func);
            f()
        }
    }

    #[repr(C)]
    struct CallApiRefreshArg {
        func: usize,
        mem: usize,
        len: usize,
    }
    extern "win64" fn thunk_api_refresh(p: *mut c_void) -> u32 {
        unsafe {
            let a = &*(p as *const CallApiRefreshArg);
            let f: unsafe extern "system" fn(usize, usize) -> u32 = core::mem::transmute(a.func);
            f(a.mem, a.len)
        }
    }

    #[repr(C)]
    struct CallDirectArg {
        note_fn: usize,
        filled_fn: usize,
        win: MlWindows,
        mem: usize,
        len: usize,
    }
    extern "win64" fn thunk_direct_refresh(p: *mut c_void) -> u32 {
        unsafe {
            let a = &*(p as *const CallDirectArg);
            if a.note_fn != 0 {
                let note: unsafe extern "win64" fn(*const MlWindows) = core::mem::transmute(a.note_fn);
                let pieces: unsafe extern "win64" fn(usize, usize) = core::mem::transmute(a.filled_fn);
                note(&a.win);
                pieces(a.mem, a.len);
            } else {
                let filled: unsafe extern "win64" fn(*const MlWindows, u64, u64) =
                    core::mem::transmute(a.filled_fn);
                filled(&a.win, a.mem as u64, a.len as u64);
            }
            1
        }
    }

    fn probe_direct_renderer(rs: &mut RefreshState, now_ms: u64) -> bool {
        if rs.direct_state != 0 {
            return rs.direct_state > 0;
        }
        if now_ms < rs.direct_retry_ms {
            return false;
        }
        rs.direct_state = -1;
        let base = hooks::game_base();
        if base == 0 {
            rs.direct_state = 0;
            rs.direct_retry_ms = now_ms + 2_000;
            return false;
        }
        let mut jmp = [0u8; 5];
        if !safe_read(base + ML_RVA_FILL0, &mut jmp) || jmp[0] != 0xE9 {
            rs.direct_state = 0;
            rs.direct_retry_ms = now_ms + 2_000;
            return false;
        }
        let rel = i32::from_le_bytes([jmp[1], jmp[2], jmp[3], jmp[4]]);
        let to = ((base + ML_RVA_FILL0 + 5) as isize).wrapping_add(rel as isize) as usize;
        let mut hook = to;
        if !local_host_region(hook, PAT_VERTEX_COPY.len(), true) {
            let mut relay = [0u8; 14];
            if !safe_read(to, &mut relay)
                || relay[0] != 0xFF
                || relay[1] != 0x25
                || relay[2] != 0
                || relay[3] != 0
                || relay[4] != 0
                || relay[5] != 0
            {
                rs.direct_state = 0;
                rs.direct_retry_ms = now_ms + 2_000;
                return false;
            }
            hook = u64::from_le_bytes([
                relay[6], relay[7], relay[8], relay[9], relay[10], relay[11], relay[12], relay[13],
            ]) as usize;
        }

        let mut code = [0u8; 180];
        let combined = local_host_region(hook, PAT_VERTEX_COPY.len(), true)
            && safe_read(hook, &mut code[..PAT_VERTEX_COPY.len()])
            && matches_pattern(&code[..PAT_VERTEX_COPY.len()], PAT_VERTEX_COPY);
        let split = if combined {
            false
        } else {
            local_host_region(hook, PAT_SPLIT_COPY.len(), true)
                && safe_read(hook, &mut code[..PAT_SPLIT_COPY.len()])
                && matches_pattern(&code[..PAT_SPLIT_COPY.len()], PAT_SPLIT_COPY)
        };
        if !combined && !split {
            return false;
        }

        let first = if combined { 0x56 } else { 0x54 };
        let (Some(g0), Some(g1), Some(g2)) = (
            rip_target(hook, &code, first),
            rip_target(hook, &code, first + 10),
            rip_target(hook, &code, first + 20),
        ) else {
            return false;
        };
        if !local_host_region(g0, 24, false) || g1 != g0 + 8 || g2 != g0 + 16 {
            return false;
        }
        let Some(filled) = rip_target(hook, &code, if combined { 0x82 } else { 0x96 }) else {
            return false;
        };
        let mut note = 0usize;
        if combined {
            if !matches_host_update(filled, PAT_UPDATE)
                && !matches_host_update(filled, PAT_UPDATE_RBX)
                && !matches_host_update(filled, PAT_UPDATE_R15)
            {
                return false;
            }
        } else {
            let Some(nfn) = rip_target(hook, &code, 0x8A) else {
                return false;
            };
            if !matches_host_update(nfn, PAT_NOTE_WINDOWS)
                || !matches_host_update(filled, PAT_UPDATE_PIECES)
            {
                return false;
            }
            note = nfn;
        }
        let mut wg_bytes = [0u8; 24];
        if !safe_read(g0, &mut wg_bytes) {
            rs.direct_state = 0;
            rs.direct_retry_ms = now_ms + 2_000;
            return false;
        }
        let w0 = u64::from_le_bytes(wg_bytes[0..8].try_into().unwrap()) as usize;
        let w1 = u64::from_le_bytes(wg_bytes[8..16].try_into().unwrap()) as usize;
        let w2 = u64::from_le_bytes(wg_bytes[16..24].try_into().unwrap()) as usize;
        if w0 != base + ML_RVA_WIN_A || w1 != base + ML_RVA_WIN_SIZE || w2 != base + ML_RVA_WIN_B {
            rs.direct_state = 0;
            rs.direct_retry_ms = now_ms + 2_000;
            return false;
        }
        rs.direct_note_fn = note;
        rs.direct_fn = filled;
        rs.direct_state = 1;
        if !rs.logged_mode {
            rs.logged_mode = true;
            viper::log!(
                "face_mesh: GPU vertex refresh ready via Path 2 ({} callback at {:#x})",
                if note != 0 { "splitCopy" } else { "vertexCopy" },
                filled
            );
        }
        true
    }

    /// Attempts GPU refresh for `[mem, mem + len)`. Returns `1` delivered, `0` unavailable, `-1` fault.
    fn gpu_refresh(rs: &mut RefreshState, now_ms: u64, mem: usize, len: usize) -> i32 {
        if rs.faulted || mem == 0 || len == 0 || len > (256 << 20) || mem.checked_add(len).is_none() {
            return 0;
        }
        // Path 1: host executable `larp_refresh` + `larp_refresh_version` (preferred).
        if !rs.api_checked {
            rs.api_checked = true;
            let host = host_image_base();
            if host != 0 {
                let fn_ref =
                    unsafe { win32::find_export(host as *const u8, "larp_refresh") }.map(|p| p as usize);
                let fn_ver =
                    unsafe { win32::find_export(host as *const u8, "larp_refresh_version") }.map(|p| p as usize);
                if let (Some(rf), Some(vf)) = (fn_ref, fn_ver) {
                    let mut arg = CallApiVersionArg { func: vf };
                    match call_guarded(thunk_api_version, &mut arg as *mut _ as *mut c_void) {
                        Some(1) => {
                            rs.api_fn = rf;
                            if !rs.logged_mode {
                                rs.logged_mode = true;
                                viper::log!("face_mesh: GPU vertex refresh ready via Path 1 (larp_refresh v1)");
                            }
                        }
                        Some(_) => {}
                        None => {
                            rs.faulted = true;
                            viper::log!("face_mesh: larp_refresh_version faulted — disabling GPU refresh permanently");
                            return -1;
                        }
                    }
                }
            }
        }
        if rs.api_fn != 0 {
            let mut arg = CallApiRefreshArg { func: rs.api_fn, mem, len };
            return match call_guarded(thunk_api_refresh, &mut arg as *mut _ as *mut c_void) {
                Some(v) => if v != 0 { 1 } else { 0 },
                None => {
                    rs.faulted = true;
                    rs.api_fn = 0;
                    viper::log!("face_mesh: larp_refresh faulted — disabling GPU refresh permanently");
                    -1
                }
            };
        }

        // Path 2: read-only introspection of `0x009B_1CC0` renderer callback.
        if !probe_direct_renderer(rs, now_ms) {
            return 0;
        }
        let base = hooks::game_base();
        let (Some(cpu), Some(size), Some(gpu)) = (
            safe_read_u64(base + ML_RVA_WIN_A),
            safe_read_u64(base + ML_RVA_WIN_SIZE),
            safe_read_u64(base + ML_RVA_WIN_B),
        ) else {
            return 0;
        };
        if cpu == 0 || size == 0 || gpu == 0 {
            return 0;
        }
        let mut arg = CallDirectArg {
            note_fn: rs.direct_note_fn,
            filled_fn: rs.direct_fn,
            win: MlWindows { cpu, size, gpu },
            mem,
            len,
        };
        match call_guarded(thunk_direct_refresh, &mut arg as *mut _ as *mut c_void) {
            Some(_) => 1,
            None => {
                rs.faulted = true;
                rs.direct_state = -2;
                rs.direct_fn = 0;
                rs.direct_note_fn = 0;
                viper::log!("face_mesh: direct renderer GPU refresh faulted — disabling permanently");
                -1
            }
        }
    }

    // --- Head Blob State & Time-Sliced 64 KiB Scanner --------------------------------------------

    struct FmHead {
        at: usize,
        sig: u64,
        n: u32,
        axis_mode: u32,
        base: [f32; 3],
        step: [f32; 3],
        orig: Vec<u64>,
        cur: Vec<u64>,
        pts: Vec<f64>,
        applied: [f32; NUM_MESH_SLIDERS],
        has_applied: bool,
        mine: bool,
        display_actor: usize,
        display_pending: bool,
    }

    impl FmHead {
        const fn empty() -> Self {
            Self {
                at: 0,
                sig: 0,
                n: 0,
                axis_mode: 0,
                base: [0.0; 3],
                step: [0.0; 3],
                orig: Vec::new(),
                cur: Vec::new(),
                pts: Vec::new(),
                applied: [0.0; NUM_MESH_SLIDERS],
                has_applied: false,
                mine: false,
                display_actor: 0,
                display_pending: false,
            }
        }

        fn clear(&mut self) {
            *self = Self::empty();
        }
    }

    struct FmOurs {
        orig: Vec<u64>,
        cur: Vec<u64>,
    }

    struct Scanner {
        active: bool,
        cursor: usize,
        found: Vec<FmBlob>,
        scan_gen: u64,
    }

    impl Scanner {
        const fn new() -> Self {
            Self { active: false, cursor: 0x1_0000, found: Vec::new(), scan_gen: 0 }
        }
    }

    struct MeshMgr {
        blobs: Vec<FmBlob>,
        res_ranges: Vec<(usize, usize)>,
        alloc_bases: Vec<usize>,
        res_ranges_gen: u64,
        heads: [FmHead; 2], // [0] = Jason, [1] = Lucia
        debounce: [MeshDebounce; 2],
        ours: BTreeMap<usize, FmOurs>,
        scanner: Scanner,
        refresh: RefreshState,
        last_heartbeat_ms: u64,
        last_ped: usize,
        last_tick_ms: u64,
        last_slot: usize,
        quiet_until_ms: u64,
        next_check_ms: [u64; 2],
        next_scan_ms: u64,
        last_log_ms: u64,
        last_miss_log_ms: u64,
    }

    impl MeshMgr {
        const fn new() -> Self {
            Self {
                blobs: Vec::new(),
                res_ranges: Vec::new(),
                alloc_bases: Vec::new(),
                res_ranges_gen: 0,
                heads: [FmHead::empty(), FmHead::empty()],
                debounce: [MeshDebounce::new(), MeshDebounce::new()],
                ours: BTreeMap::new(),
                scanner: Scanner::new(),
                refresh: RefreshState::new(),
                last_heartbeat_ms: 0,
                last_ped: 0,
                last_tick_ms: 0,
                last_slot: usize::MAX,
                quiet_until_ms: 0,
                next_check_ms: [0; 2],
                next_scan_ms: 0,
                last_log_ms: 0,
                last_miss_log_ms: 0,
            }
        }
    }

    static mut MGR: MeshMgr = MeshMgr::new();
    static ENABLED: AtomicBool = AtomicBool::new(true);

    fn fm_parse_live(at: usize, hdr: &[u8; 0x80]) -> Option<FmBlob> {
        let mut blob = fm_parse_header(at, hdr, 0)?;
        if blob.nrm_off >= 0x80 {
            if let Some(nrm8) = safe_read_u64(at + blob.nrm_off as usize) {
                blob.nrm8 = nrm8;
            }
        }
        Some(blob)
    }

    fn fm_head_there(h: &FmHead) -> bool {
        if h.at == 0 || h.n == 0 {
            return false;
        }
        let mut hdr = [0u8; 0x80];
        if !safe_read(h.at, &mut hdr) {
            return false;
        }
        let sig = u64::from_le_bytes(hdr[0..8].try_into().unwrap());
        if (sig & 0xFFFF) != 0x4042 || (h.sig != 0 && sig != h.sig) {
            return false;
        }
        let Some(b) = fm_parse_header(h.at, &hdr, 0) else {
            return false;
        };
        b.n == h.n && b.axis_mode == h.axis_mode && b.base == h.base && b.step == h.step
    }

    fn fm_holds(h: &FmHead, words: &[u64]) -> bool {
        if h.at == 0 || h.n == 0 || words.len() != h.n as usize || !fm_head_there(h) {
            return false;
        }
        let bytes = (h.n as usize) * 8;
        let mut buf = vec![0u8; bytes];
        if !safe_read(h.at + 0x80, &mut buf) {
            return false;
        }
        let expect_bytes =
            unsafe { core::slice::from_raw_parts(words.as_ptr() as *const u8, bytes) };
        buf.as_slice() == expect_bytes
    }

    /// Registers a directly discovered `FmBlob` in `mgr.blobs` (no full address-space scan needed!).
    fn register_blob(mgr: &mut MeshMgr, blob: FmBlob) {
        if !mgr.blobs.iter().any(|b| b.at == blob.at) {
            mgr.blobs.push(blob);
        }
    }

    /// Checks whether `v` is a 64 KiB-aligned LOD0 `0x4042` head blob via zero-syscall VEH reads.
    /// If valid and not yet listed in `mgr.blobs`, parses and registers it on the spot!
    fn check_or_register_head_blob(mgr: &mut MeshMgr, v: usize) -> bool {
        if (v & 0xFFFF) != 0 || v < 0x1_0000 || v >= 0x0000_7FFF_FFFF_FFFF {
            return false;
        }
        if mgr.blobs.iter().any(|b| b.at == v) {
            return true;
        }
        if safe_read_u64(v) != Some(FM_SIG_L0) {
            return false;
        }
        let mut hdr = [0u8; 0x80];
        if !safe_read(v, &mut hdr) {
            return false;
        }
        if let Some(blob) = fm_parse_live(v, &hdr) {
            register_blob(mgr, blob);
            return true;
        }
        false
    }

    #[inline]
    fn plain_ptr(v: usize) -> bool {
        v >= 0x1000_0000 && v < 0x0000_7FFF_FFFF_FFFF && (v & 7) == 0
    }

    #[derive(Clone, Copy, Default)]
    struct WalkDiag {
        drws: usize,
        vbs: usize,
        blobs_4042: usize,
        top_rej: [(usize, u32, u64, &'static str); 3],
        top_rej_n: usize,
    }

    impl WalkDiag {
        fn note_rej(&mut self, at: usize, n: u32, sig: u64, why: &'static str) {
            if self.top_rej_n < 3 {
                self.top_rej[self.top_rej_n] = (at, n, sig, why);
                self.top_rej_n += 1;
            }
        }
    }

    /// Collects all unique `rmcDrawable*` pointers attached to `ped` via verified GTA VI `1.0.2.1`
    /// `CPedDrawHandler` (`viper_rt::layout::game::native_mesh`) in strict HD -> MID -> LOW order!
    fn collect_ped_drawables(ped: usize, out: &mut Vec<usize>) {
        use viper_rt::layout::game::{ENTITY_DRAWABLE, native_mesh as nm};
        let Some(dh) = safe_read_u64(ped + ENTITY_DRAWABLE).map(|v| v as usize) else {
            return;
        };
        if !plain_ptr(dh) {
            return;
        }
        let mut push_unique = |p: usize| {
            if plain_ptr(p) && !out.contains(&p) && out.len() < 192 {
                out.push(p);
            }
        };

        // Check BOTH live render data (`+0x158`) and main render data (`+0x150`), walking HD -> MID -> LOW.
        let mut rds = [0usize; 2];
        let mut n_rds = 0usize;
        for off in [nm::DH_RENDER_DATA_RENDER, nm::DH_RENDER_DATA_MAIN] {
            if let Some(rd) = safe_read_u64(dh + off).map(|v| v as usize) {
                if plain_ptr(rd) && !rds[..n_rds].contains(&rd) {
                    rds[n_rds] = rd;
                    n_rds += 1;
                }
            }
        }

        for slot_off in [nm::COMP_DRW_HD, nm::COMP_DRW_MID, nm::COMP_DRW_LOW] {
            for &rd in &rds[..n_rds] {
                let c1 = safe_read_u32(rd + nm::RD_COMP_COUNT).unwrap_or(0);
                let c2 = safe_read_u32(rd + 0x28).unwrap_or(0);
                let cnt = c1.max(c2).min(64) as usize;
                if cnt == 0 {
                    continue;
                }
                // Authoritative main component draw table (`+0x30`, stride `0x50`) + synced render
                // component draw table (`RD_COMP_ENTRIES = +0x48`, stride `COMP_ENTRY_STRIDE = 0x60`).
                const RD_COMP_ENTRIES_MAIN: usize = 0x30;
                const COMP_MAIN_STRIDE: usize = 0x50;
                for (tbl_off, stride) in [
                    (nm::RD_COMP_ENTRIES, nm::COMP_ENTRY_STRIDE),
                    (RD_COMP_ENTRIES_MAIN, COMP_MAIN_STRIDE),
                ] {
                    let Some(entries) = safe_read_u64(rd + tbl_off).map(|v| v as usize) else {
                        continue;
                    };
                    if !plain_ptr(entries) {
                        continue;
                    }
                    for i in 0..cnt {
                        if let Some(drw) =
                            safe_read_u64(entries + i * stride + slot_off).map(|v| v as usize)
                        {
                            push_unique(drw);
                        }
                    }
                }
            }
        }

        // Also inspect the ped's direct single drawable (`dh + 0x08`) for non-metaped / NPC models.
        if let Some(direct) = safe_read_u64(dh + nm::DH_DRAWABLE).map(|v| v as usize) {
            push_unique(direct);
        }
    }

    /// Probes one vertex-buffer CPU address (`vb_cpu` from `grcVertexBuffer + 0x18`) — checking both
    /// `vb_cpu` directly (standard RAGE9 SoA 128-byte header start) and `vb_cpu - 0x80` fallback.
    /// Returns `Some(at)` immediately on a Pass-1 exact story head (`FM_SIG_L0`), or appends valid
    /// `0x4042` Pass-2 candidates (`1,500..=35,000` verts) for Mandy/Vicki/NPC head matching!
    fn probe_vb_cpu_for_head(
        mgr: &mut MeshMgr,
        vb_cpu: usize,
        candidates: &mut Vec<FmBlob>,
        diag: &mut WalkDiag,
    ) -> Option<usize> {
        let mut try_addrs = [0usize; 2];
        let mut n_try = 0usize;
        if vb_cpu >= 0x1_0000 && vb_cpu < 0x0000_7FFF_FFFF_FFFF {
            try_addrs[n_try] = vb_cpu;
            n_try += 1;
        }
        if vb_cpu >= 0x1_0080 && vb_cpu < 0x0000_7FFF_FFFF_FFFF {
            try_addrs[n_try] = vb_cpu - 0x80;
            n_try += 1;
        }
        for &at in &try_addrs[..n_try] {
            if (at & 0xF) != 0 {
                continue;
            }
            let Some(sig) = safe_read_u64(at) else {
                continue;
            };
            if (sig & 0xFFFF) != 0x4042 {
                continue;
            }
            let mut hdr = [0u8; 0x80];
            if !safe_read(at, &mut hdr) {
                continue;
            }
            let Some(blob) = fm_parse_live(at, &hdr) else {
                continue;
            };
            diag.blobs_4042 += 1;
            if sig == FM_SIG_L0 {
                register_blob(mgr, blob);
                return Some(at);
            }
            if (1_500..=35_000).contains(&blob.n)
                && !candidates.iter().any(|b| b.at == at)
                && candidates.len() < 48
            {
                candidates.push(blob);
            }
            break;
        }
        None
    }

    /// Deterministic RAGE9 `CPedDrawHandler -> Drawable -> LOD -> Model -> Geometry -> grcVertexBuffer
    /// -> vb_cpu` head finder (`< 0.05 ms`, ZERO `VirtualQuery`, ZERO `alloc_bases` guessing, ZERO
    /// 4-minute full-memory scans!):
    /// - Pass 1 (instant): matches exact story head `FM_SIG_L0` (`0x03D6_C426_0000_4042`) on Lucia/Jason.
    /// - Pass 2 (swapped/NPC heads — Mandy, Vicki, etc.): evaluates all `0x4042` vertex blobs owned by
    ///   this ped (`1,500..=35,000` verts, sorted highest-detail first) via `diagnose_head_shaped_mesh()`!
    fn fm_ped_head_with_diag(mgr: &mut MeshMgr, ped: usize) -> (usize, WalkDiag) {
        use viper_rt::layout::game::native_mesh as nm;
        let mut diag = WalkDiag::default();
        if ped < 0x1_0000 {
            return (0, diag);
        }

        let mut drws: Vec<usize> = Vec::with_capacity(48);
        collect_ped_drawables(ped, &mut drws);
        diag.drws = drws.len();
        if drws.is_empty() {
            return (0, diag);
        }

        let mut seen_vbs: BTreeSet<usize> = BTreeSet::new();
        let mut generic_cands: Vec<FmBlob> = Vec::new();

        for &drw in &drws {
            for lod_i in 0..4usize {
                let Some(lod) = safe_read_u64(drw + nm::DRAWABLE_LODS + lod_i * 8).map(|v| v as usize) else {
                    continue;
                };
                if !plain_ptr(lod) {
                    continue;
                }
                let Some(models) = safe_read_u64(lod + nm::LOD_MODELS).map(|v| v as usize) else {
                    continue;
                };
                let mcnt = safe_read_u16(lod + nm::LOD_COUNT).unwrap_or(0).min(16) as usize;
                if !plain_ptr(models) || mcnt == 0 {
                    continue;
                }
                for mi in 0..mcnt {
                    let Some(model) = safe_read_u64(models + mi * 8).map(|v| v as usize) else {
                        continue;
                    };
                    if !plain_ptr(model) {
                        continue;
                    }
                    let Some(geoms) = safe_read_u64(model + nm::MODEL_GEOMS).map(|v| v as usize) else {
                        continue;
                    };
                    let gcnt = safe_read_u16(model + nm::MODEL_GEOM_COUNT).unwrap_or(0).min(16) as usize;
                    if !plain_ptr(geoms) || gcnt == 0 {
                        continue;
                    }
                    for gi in 0..gcnt {
                        let Some(geom) = safe_read_u64(geoms + gi * 8).map(|v| v as usize) else {
                            continue;
                        };
                        if !plain_ptr(geom) {
                            continue;
                        }
                        if let Some(vb) = safe_read_u64(geom + nm::GEOM_VB).map(|v| v as usize) {
                            if plain_ptr(vb) && seen_vbs.insert(vb) {
                                diag.vbs += 1;
                                if let Some(vb_cpu) = safe_read_u64(vb + nm::VB_GPU_ADDR).map(|v| v as usize) {
                                    if let Some(story_at) = probe_vb_cpu_for_head(mgr, vb_cpu, &mut generic_cands, &mut diag) {
                                        return (story_at, diag);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // Pass 2: No `FM_SIG_L0` story head was worn (e.g. Mandy / Vicki / NPC character swap!).
        // Pick the highest-vertex `0x4042` blob belonging to this ped that passes human head geometry!
        generic_cands.sort_by(|x, y| y.n.cmp(&x.n));
        for blob in generic_cands {
            if mgr.blobs.iter().any(|b| b.at == blob.at) {
                return (blob.at, diag);
            }
            let bytes = (blob.n as usize) * 8;
            let mut raw = vec![0u64; blob.n as usize];
            let raw_bytes = unsafe {
                core::slice::from_raw_parts_mut(raw.as_mut_ptr() as *mut u8, bytes)
            };
            if !safe_read(blob.at + 0x80, raw_bytes) {
                diag.note_rej(blob.at, blob.n, blob.sig, "read_fail");
                continue;
            }
            let pts = fm_decode_all(&raw, blob.axis_mode, &blob.base, &blob.step);
            match diagnose_head_shaped_mesh(&pts) {
                Ok(()) => {
                    let at = blob.at;
                    register_blob(mgr, blob);
                    return (at, diag);
                }
                Err(why) => {
                    diag.note_rej(blob.at, blob.n, blob.sig, why);
                }
            }
        }
        (0, diag)
    }

    fn fm_ped_head(mgr: &mut MeshMgr, ped: usize) -> usize {
        fm_ped_head_with_diag(mgr, ped).0
    }

    fn start_scan(mgr: &mut MeshMgr) {
        if mgr.scanner.active {
            return;
        }
        mgr.scanner.active = true;
        mgr.scanner.cursor = 0x1_0000;
        mgr.scanner.found.clear();
    }

    /// Time-sliced 64 KiB scanner (~2 ms per tick budget so it NEVER hitches the game thread and
    /// needs zero background threads!).
    fn step_scan(mgr: &mut MeshMgr) {
        if !mgr.scanner.active {
            return;
        }
        let t0 = sys::now_ms();
        let mut steps = 0usize;
        while mgr.scanner.found.len() < 64 {
            let Some(mbi) = vq(mgr.scanner.cursor) else {
                finish_scan(mgr);
                return;
            };
            let base = mbi.base_address;
            let end = base.saturating_add(mbi.region_size);
            let ok = mbi.state == MEM_COMMIT
                && (mbi.protect & (PAGE_GUARD | PAGE_NOACCESS)) == 0
                && (mbi.protect & 0xFF) != 0;
            if ok {
                let mut p = (base.saturating_add(0xFFFF)) & !0xFFFFusize;
                if p < mgr.scanner.cursor {
                    p = (mgr.scanner.cursor.saturating_add(0xFFFF)) & !0xFFFFusize;
                }
                while p.saturating_add(0x80) <= end && mgr.scanner.found.len() < 64 {
                    if let Some(sig) = safe_read_u64(p) {
                        if sig == FM_SIG_L0 {
                            let mut hdr = [0u8; 0x80];
                            if safe_read(p, &mut hdr) {
                                if let Some(blob) = fm_parse_live(p, &hdr) {
                                    mgr.scanner.found.push(blob);
                                }
                            }
                        }
                    }
                    p = p.saturating_add(0x1_0000);
                    steps += 1;
                    if (steps & 0xFF) == 0 && sys::now_ms().saturating_sub(t0) >= 2 {
                        mgr.scanner.cursor = p;
                        return;
                    }
                }
            }
            if end <= mgr.scanner.cursor {
                finish_scan(mgr);
                return;
            }
            mgr.scanner.cursor = end;
            steps += 1;
            if (steps & 0x3F) == 0 && sys::now_ms().saturating_sub(t0) >= 2 {
                return;
            }
        }
        finish_scan(mgr);
    }

    fn finish_scan(mgr: &mut MeshMgr) {
        mgr.scanner.active = false;
        mgr.scanner.scan_gen = mgr.scanner.scan_gen.wrapping_add(1);
        mgr.blobs = core::mem::take(&mut mgr.scanner.found);
        mgr.res_ranges.clear();
        // Drop any cached head whose blob is no longer listed.
        for slot in 0..2 {
            let at = mgr.heads[slot].at;
            if at != 0 && !mgr.blobs.iter().any(|b| b.at == at) {
                let who = if slot == 0 { "Jason" } else { "Lucia" };
                viper::log!("face_mesh: {who}'s head blob {at:#x} unloaded — releasing");
                mgr.heads[slot].clear();
            }
        }
        if !mgr.blobs.is_empty() {
            viper::log!("face_mesh: scan #{} found {} LOD0 0x4042 head blob(s)", mgr.scanner.scan_gen, mgr.blobs.len());
        }
    }

    fn take_head(mgr: &mut MeshMgr, slot: usize, blob: FmBlob) -> bool {
        let bytes = (blob.n as usize) * 8;
        let mut raw = vec![0u64; blob.n as usize];
        let raw_bytes =
            unsafe { core::slice::from_raw_parts_mut(raw.as_mut_ptr() as *mut u8, bytes) };
        if !safe_read(blob.at + 0x80, raw_bytes) {
            return false;
        }
        // If our own modified words are already in this blob, recover the true game `orig`.
        let (orig, cur, mine) = if let Some(prev) = mgr.ours.get(&blob.at) {
            if prev.cur == raw && prev.orig.len() == blob.n as usize {
                (prev.orig.clone(), prev.cur.clone(), true)
            } else {
                (raw, Vec::new(), false)
            }
        } else {
            (raw, Vec::new(), false)
        };
        let pts = fm_decode_all(&orig, blob.axis_mode, &blob.base, &blob.step);
        let is_story = blob.sig == FM_SIG_L0;
        let who = if slot == 0 { "Jason" } else { "Lucia" };
        viper::log!(
            "face_mesh: bound {who}'s LOD0 head at {:#x} (verts={}, sig={:#018x}, story={is_story})",
            blob.at,
            blob.n,
            blob.sig
        );
        mgr.heads[slot] = FmHead {
            at: blob.at,
            sig: blob.sig,
            n: blob.n,
            axis_mode: blob.axis_mode,
            base: blob.base,
            step: blob.step,
            orig,
            cur,
            pts,
            applied: [0.0; NUM_MESH_SLIDERS],
            has_applied: false,
            mine,
            display_actor: 0,
            display_pending: false,
        };
        true
    }

    fn restore_head(mgr: &mut MeshMgr, slot: usize, now_ms: u64) -> bool {
        let h = &mut mgr.heads[slot];
        if !h.mine || h.at == 0 || h.orig.is_empty() {
            h.mine = false;
            h.cur.clear();
            h.applied = [0.0; NUM_MESH_SLIDERS];
            h.has_applied = false;
            h.display_pending = false;
            return true;
        }
        if !fm_holds(h, &h.cur) {
            mgr.ours.remove(&h.at);
            h.clear();
            return true;
        }
        let bytes = (h.n as usize) * 8;
        let orig_bytes =
            unsafe { core::slice::from_raw_parts(h.orig.as_ptr() as *const u8, bytes) };
        if !safe_write(h.at + 0x80, orig_bytes) {
            return false;
        }
        let at = h.at;
        let delivered = gpu_refresh(&mut mgr.refresh, now_ms, at + 0x80, bytes) > 0;
        mgr.ours.remove(&at);
        h.mine = false;
        h.cur.clear();
        h.applied = [0.0; NUM_MESH_SLIDERS];
        h.has_applied = false;
        h.display_pending = !delivered;
        let who = if slot == 0 { "Jason" } else { "Lucia" };
        viper::log!("face_mesh: restored {who}'s LOD0 head to vanilla (gpu_refresh={delivered})");
        true
    }

    /// Returns `true` while any protagonist slot has a deformed head mesh or pending GPU refresh
    /// that must finish restoring to vanilla before `face_mesh::tick` goes idle.
    pub fn has_dirty_head() -> bool {
        let mgr = unsafe { &*core::ptr::addr_of!(MGR) };
        mgr.heads.iter().any(|h| {
            is_head_state_dirty(h.mine, h.display_pending, h.has_applied, &h.applied)
        })
    }

    fn is_shared_with_other_ped(mgr: &mut MeshMgr, head_at: usize, my_ped: usize, other_peds: &[usize]) -> bool {
        if head_at == 0 {
            return false;
        }
        for &p in other_peds {
            if p == 0 || p == my_ped {
                continue;
            }
            if fm_ped_head(mgr, p) == head_at {
                return true;
            }
        }
        false
    }

    /// Lightweight per-frame heartbeat called even while face sliders are vanilla (`< 5 ns`)
    /// so `tick()` distinguishes genuine loading screens / ped swaps from the user simply touching
    /// their first Face Morph slider on an already-live protagonist!
    pub fn note_heartbeat(slot: usize, ped: usize, now_ms: u64) {
        if !ENABLED.load(Ordering::Acquire) || slot >= 2 || ped < 0x1_0000 {
            return;
        }
        let mgr = unsafe { &mut *core::ptr::addr_of_mut!(MGR) };
        let load_gap = mgr.last_heartbeat_ms != 0
            && now_ms.saturating_sub(mgr.last_heartbeat_ms) > 2_500;
        let switched = (mgr.last_slot != usize::MAX && mgr.last_slot != slot)
            || (mgr.last_ped != 0 && mgr.last_ped != ped);
        if load_gap || switched {
            mgr.quiet_until_ms = now_ms.saturating_add(QUIET_WINDOW_MS);
            mgr.next_scan_ms = 0;
        }
        mgr.last_heartbeat_ms = now_ms;
        mgr.last_slot = slot;
        mgr.last_ped = ped;
    }

    /// Main game-thread tick for the 17 LOD0 `0x4042` head-mesh vertex sliders.
    /// `slot`: `0 = Jason`, `1 = Lucia`. `other_peds`: addresses of other live peds for shared-head protection.
    pub fn tick(
        slot: usize,
        ped: usize,
        want: [f32; NUM_MESH_SLIDERS],
        other_peds: &[usize],
        now_ms: u64,
    ) {
        if !ENABLED.load(Ordering::Acquire) || slot >= 2 || ped < 0x1_0000 {
            return;
        }
        let mgr = unsafe { &mut *core::ptr::addr_of_mut!(MGR) };

        // Only arm the 8-second quiet window on genuine character switch / ped respawn / >2.5s
        // game-load stall — NEVER merely because `face_any` just transitioned false -> true!
        let ref_ms = mgr.last_heartbeat_ms.max(mgr.last_tick_ms);
        let load_gap = ref_ms != 0 && now_ms.saturating_sub(ref_ms) > 2_500;
        let switched = (mgr.last_slot != usize::MAX && mgr.last_slot != slot)
            || (mgr.last_ped != 0 && mgr.last_ped != ped);
        if load_gap || switched {
            mgr.quiet_until_ms = now_ms.saturating_add(QUIET_WINDOW_MS);
            mgr.next_scan_ms = 0;
        }
        mgr.last_heartbeat_ms = now_ms;
        mgr.last_tick_ms = now_ms;
        mgr.last_slot = slot;
        mgr.last_ped = ped;

        let any = want.iter().any(|&v| v.abs() >= 1e-4);

        // Advance any fallback time-sliced scan strictly within its <= 2 ms budget (direct 2-hop
        // walk below finds story & swapped heads in < 0.2 ms without scanning!).
        if mgr.scanner.active {
            step_scan(mgr);
        }

        if now_ms < mgr.quiet_until_ms {
            return;
        }
        if !any && !mgr.heads[slot].mine && !mgr.heads[slot].display_pending {
            mgr.heads[slot].applied = [0.0; NUM_MESH_SLIDERS];
            mgr.heads[slot].has_applied = false;
            return;
        }
        // Immediate 1-tick restore when all 17 mesh sliders return to 0.0 (bypasses 60 ms drag
        // debounce so `Restore Face to Vanilla` never stalls or drops on the final armed frame!).
        if !any && mgr.heads[slot].mine {
            if restore_head(mgr, slot, now_ms) {
                mgr.debounce[slot].note_applied();
            } else {
                mgr.debounce[slot].note_guard_backoff(now_ms);
            }
            return;
        }

        let check = now_ms >= mgr.next_check_ms[slot];
        if check {
            mgr.next_check_ms[slot] = now_ms.saturating_add(1_000);
            let (at, diag) = fm_ped_head_with_diag(mgr, ped);
            if at != 0 && is_shared_with_other_ped(mgr, at, ped, other_peds) {
                if mgr.heads[slot].at == at && mgr.heads[slot].mine {
                    let _ = restore_head(mgr, slot, now_ms);
                    viper::log!("face_mesh: head {at:#x} shared with another live ped — restored original");
                }
                mgr.debounce[slot].note_guard_backoff(now_ms);
                return;
            }
            if at == 0 {
                if mgr.heads[slot].at != 0 {
                    mgr.heads[slot].clear();
                }
                if any && now_ms.saturating_sub(mgr.last_miss_log_ms) >= 5_000 {
                    mgr.last_miss_log_ms = now_ms;
                    let nz = want.iter().filter(|&&v| v.abs() >= 1e-4).count();
                    let who = if slot == 0 { "Jason" } else { "Lucia" };
                    let mut rej_str = alloc::string::String::new();
                    for i in 0..diag.top_rej_n {
                        let (rat, rn, rsig, rwhy) = diag.top_rej[i];
                        if i > 0 {
                            rej_str.push_str(", ");
                        }
                        let _ = core::fmt::Write::write_fmt(
                            &mut rej_str,
                            format_args!("{rat:#x}:n={rn}:sig={rsig:#x}:{rwhy}"),
                        );
                    }
                    viper::log!(
                        "face_mesh: no LOD0 0x4042 head found on {who} (ped={ped:#x}, drws={}, vbs={}, blobs_4042={}, cached_blobs={}, active_mesh_sliders={nz}, rej=[{rej_str}])",
                        diag.drws,
                        diag.vbs,
                        diag.blobs_4042,
                        mgr.blobs.len()
                    );
                }
                // Only fall back to <= 2 ms/tick scan when `CPedDrawHandler` yielded 0 drawables
                // (never waste minutes scanning 128 TB when we already walked all of the ped's own VBs!).
                if any && diag.drws == 0 && now_ms >= mgr.next_scan_ms && !mgr.scanner.active {
                    let delay = match mgr.scanner.scan_gen {
                        0 => 15_000,
                        1 => 60_000,
                        _ => 300_000,
                    };
                    mgr.next_scan_ms = now_ms.saturating_add(delay);
                    start_scan(mgr);
                    step_scan(mgr);
                }
                return;
            }
            if mgr.heads[slot].at != at {
                if mgr.heads[slot].mine {
                    let _ = restore_head(mgr, slot, now_ms);
                }
                if let Some(blob) = mgr.blobs.iter().copied().find(|b| b.at == at) {
                    if !take_head(mgr, slot, blob) {
                        mgr.debounce[slot].note_guard_backoff(now_ms);
                        return;
                    }
                } else {
                    return;
                }
            }
        }

        if mgr.heads[slot].at == 0 {
            return;
        }
        if check && !fm_head_there(&mgr.heads[slot]) {
            mgr.heads[slot].clear();
            mgr.next_scan_ms = 0;
            return;
        }

        // Verify the game hasn't reloaded/overwritten the head words behind our back.
        let bytes = (mgr.heads[slot].n as usize) * 8;
        if check && (mgr.heads[slot].mine || mgr.heads[slot].has_applied) {
            let mut now_words = vec![0u64; mgr.heads[slot].n as usize];
            let now_bytes = unsafe {
                core::slice::from_raw_parts_mut(now_words.as_mut_ptr() as *mut u8, bytes)
            };
            if safe_read(mgr.heads[slot].at + 0x80, now_bytes) {
                let expect = if mgr.heads[slot].mine {
                    &mgr.heads[slot].cur
                } else {
                    &mgr.heads[slot].orig
                };
                if now_words.as_slice() != expect.as_slice() {
                    if !(mgr.heads[slot].mine && now_words == mgr.heads[slot].orig) {
                        mgr.heads[slot].pts = fm_decode_all(
                            &now_words,
                            mgr.heads[slot].axis_mode,
                            &mgr.heads[slot].base,
                            &mgr.heads[slot].step,
                        );
                        mgr.heads[slot].orig = now_words;
                    }
                    mgr.heads[slot].mine = false;
                    mgr.heads[slot].has_applied = false;
                    mgr.heads[slot].display_actor = 0;
                    mgr.heads[slot].display_pending = false;
                }
            }
        }

        // Re-submit GPU refresh if unchanged stream switched actor or previous refresh was pending.
        if check && mgr.heads[slot].has_applied && mgr.heads[slot].applied == want {
            let need_present = (mgr.heads[slot].display_actor != 0
                && mgr.heads[slot].display_actor != ped)
                || mgr.heads[slot].display_pending;
            if need_present {
                let at = mgr.heads[slot].at;
                if fm_ped_head(mgr, ped) == at {
                    let ok = {
                        let expect = if mgr.heads[slot].mine {
                            &mgr.heads[slot].cur
                        } else {
                            &mgr.heads[slot].orig
                        };
                        fm_holds(&mgr.heads[slot], expect)
                    };
                    if ok {
                        let delivered = gpu_refresh(&mut mgr.refresh, now_ms, at + 0x80, bytes) > 0;
                        mgr.heads[slot].display_actor = ped;
                        mgr.heads[slot].display_pending = !delivered;
                    }
                }
            }
            return;
        }
        // 60 ms drag debounce + 500 ms backoff when a pre-write guard rejected a previous attempt!
        if !mgr.debounce[slot].ready_to_apply(
            &want,
            &mgr.heads[slot].applied,
            mgr.heads[slot].has_applied,
            now_ms,
        ) {
            return;
        }

        // Strict pre-write safety guards!
        let at = mgr.heads[slot].at;
        if !fm_head_there(&mgr.heads[slot]) {
            mgr.heads[slot].clear();
            mgr.next_scan_ms = 0;
            mgr.debounce[slot].note_guard_backoff(now_ms);
            return;
        }
        if fm_ped_head(mgr, ped) != at {
            mgr.debounce[slot].note_guard_backoff(now_ms);
            return;
        }
        if !check && is_shared_with_other_ped(mgr, at, ped, other_peds) {
            mgr.debounce[slot].note_guard_backoff(now_ms);
            return;
        }
        {
            let h = &mgr.heads[slot];
            let expect = if h.mine { &h.cur } else { &h.orig };
            if !fm_holds(h, expect) {
                mgr.ours.remove(&at);
                mgr.heads[slot].clear();
                mgr.debounce[slot].note_guard_backoff(now_ms);
                return;
            }
        }

        // All zero -> clean restore of game's original words.
        if !any {
            if restore_head(mgr, slot, now_ms) {
                mgr.debounce[slot].note_applied();
            } else {
                mgr.debounce[slot].note_guard_backoff(now_ms);
            }
            return;
        }

        let Some(lm) = fs_landmarks(&mgr.heads[slot].pts) else {
            mgr.heads[slot].applied = want;
            mgr.heads[slot].has_applied = true;
            mgr.debounce[slot].note_applied();
            return;
        };
        let (out, moved, most) = compute_deformed_words(
            &mgr.heads[slot].orig,
            &mgr.heads[slot].pts,
            mgr.heads[slot].axis_mode,
            &mgr.heads[slot].base,
            &mgr.heads[slot].step,
            &lm,
            &want,
        );

        // Final re-verification right before writing!
        if fm_ped_head(mgr, ped) != at {
            mgr.debounce[slot].note_guard_backoff(now_ms);
            return;
        }
        {
            let h = &mgr.heads[slot];
            let expect = if h.mine { &h.cur } else { &h.orig };
            if !fm_holds(h, expect) {
                mgr.debounce[slot].note_guard_backoff(now_ms);
                return;
            }
        }
        let out_bytes = unsafe { core::slice::from_raw_parts(out.as_ptr() as *const u8, bytes) };
        if !safe_write(at + 0x80, out_bytes) {
            viper::log!("face_mesh: write to {at:#x} failed — releasing head");
            mgr.heads[slot].clear();
            mgr.debounce[slot].note_guard_backoff(now_ms);
            return;
        }
        let orig_clone = mgr.heads[slot].orig.clone();
        mgr.heads[slot].cur = out.clone();
        mgr.heads[slot].mine = true;
        mgr.heads[slot].applied = want;
        mgr.heads[slot].has_applied = true;
        mgr.debounce[slot].note_applied();
        mgr.ours.insert(at, FmOurs { orig: orig_clone, cur: out });
        let delivered = gpu_refresh(&mut mgr.refresh, now_ms, at + 0x80, bytes) > 0;
        mgr.heads[slot].display_actor = ped;
        mgr.heads[slot].display_pending = !delivered;

        if now_ms.saturating_sub(mgr.last_log_ms) >= 2_000 {
            mgr.last_log_ms = now_ms;
            let who = if slot == 0 { "Jason" } else { "Lucia" };
            viper::log!(
                "face_mesh: reshaped {who}'s LOD0 head ({moved}/{} verts, max {:.1} mm, gpu_refresh={delivered})",
                mgr.heads[slot].n,
                most * 1000.0
            );
        }
    }

    /// Restores any modified LOD0 head vertex blobs back to the game's original words on unload.
    pub fn shutdown() {
        ENABLED.store(false, Ordering::Release);
        let mgr = unsafe { &mut *core::ptr::addr_of_mut!(MGR) };
        let now = sys::now_ms();
        for slot in 0..2 {
            let _ = restore_head(mgr, slot, now);
            mgr.heads[slot].clear();
        }
        mgr.blobs.clear();
        mgr.res_ranges.clear();
        mgr.alloc_bases.clear();
        mgr.ours.clear();
        mgr.scanner.active = false;
        mgr.scanner.found.clear();
    }
}

#[cfg(not(all(target_os = "windows", target_arch = "x86_64")))]
mod runtime {
    use super::*;
    pub fn note_heartbeat(_slot: usize, _ped: usize, _now_ms: u64) {}
    pub fn has_dirty_head() -> bool {
        false
    }
    pub fn tick(_slot: usize, _ped: usize, _want: [f32; NUM_MESH_SLIDERS], _other_peds: &[usize], _now_ms: u64) {}
    pub fn shutdown() {}
}

pub fn note_heartbeat(slot: usize, ped: usize, now_ms: u64) {
    runtime::note_heartbeat(slot, ped, now_ms);
}

pub fn has_dirty_head() -> bool {
    runtime::has_dirty_head()
}

pub fn tick(
    slot: usize,
    ped: usize,
    want: [f32; NUM_MESH_SLIDERS],
    other_peds: &[usize],
    now_ms: u64,
) {
    runtime::tick(slot, ped, want, other_peds, now_ms);
}

pub fn shutdown() {
    runtime::shutdown();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fm_dec_enc_roundtrip_bit_exact() {
        let cases = [
            (0u32, 0u32, 0u32),
            (1, 2, 3),
            (0x00FF_FFFF, 0x00FF_FFFF, 0xFFFF),
            (0x00AB_CDEF, 0x0012_3456, 0x9ABC),
            (0x0080_0001, 0x007F_FFFE, 0x8001),
        ];
        for (a, b, c) in cases {
            let q = fm_enc(a, b, c);
            assert_eq!(fm_dec(q), (a, b, c));
        }
    }

    #[test]
    fn fm_decode_encode_all_axis_modes() {
        let step = [1e-7f32, 1e-7, 5e-6];
        let orig_pt = [0.0321f64, -0.1142, 0.5612];
        for mode in 0..=2u32 {
            // Adjust base so all three coordinates lie strictly inside the quantized box.
            let b_mode = match mode {
                0 => [0.40f32, -0.25, -0.15],
                1 => [0.40f32, -0.15, -0.25],
                _ => [-0.15f32, -0.25, 0.40],
            };
            let q = fm_encode(mode, &b_mode, &step, orig_pt[0], orig_pt[1], orig_pt[2]);
            let dec = fm_decode_word(q, mode, &b_mode, &step);
            for k in 0..3 {
                assert!(
                    (dec[k] - orig_pt[k]).abs() < 2e-5,
                    "mode {mode} axis {k}: {} vs {}",
                    dec[k],
                    orig_pt[k]
                );
            }
        }
    }

    fn make_synthetic_head() -> (Vec<f64>, FsLm) {
        // Build a synthetic head grid (>= 1000 vertices):
        // nose tip at (0, -0.12, 0.60), menton at (0, -0.095, 0.50) -> L = 0.10 m.
        let mut pts = Vec::with_capacity(1200 * 3);
        pts.extend_from_slice(&[0.0, -0.12, 0.60]); // nose tip
        pts.extend_from_slice(&[0.0, -0.095, 0.50]); // menton
        for iz in 0..30 {
            for ix in 0..40 {
                let x = -0.09 + (ix as f64) * (0.18 / 39.0);
                let z = 0.505 + (iz as f64) * (0.18 / 29.0);
                let y = -0.105 + x.abs() * 0.45 + (z - 0.60).abs() * 0.1;
                pts.extend_from_slice(&[x, y, z]);
            }
        }
        let lm = fs_landmarks(&pts).expect("synthetic head landmarks");
        (pts, lm)
    }

    #[test]
    fn landmarks_and_jaw_tooth_protection() {
        let (_pts, lm) = make_synthetic_head();
        assert!((lm.tip_y - (-0.12)).abs() < 1e-4);
        assert!((lm.tip_z - 0.60).abs() < 1e-4);
        assert!((lm.m_z - 0.50).abs() < 1e-4);
        assert!((lm.mouth_z - (0.60 - 0.043)).abs() < 1e-4);

        // Directly over front teeth/mouth center: weight MUST be 0.0 (fully protected!).
        let w_teeth = fs_jaw_weight(0.0, 0.015, lm.mouth_z, &lm);
        assert!(w_teeth.abs() < 1e-5, "teeth center must be protected, got {w_teeth}");

        // Far out on the lateral jaw angle: weight approaches 1.0 (full sculpting).
        let w_side = fs_jaw_weight(0.075, 0.08, lm.pog_z, &lm);
        assert!(w_side > 0.95, "lateral jaw should deform freely, got {w_side}");
    }

    #[test]
    fn lip_fullness_keeps_lip_seam_shut() {
        let (_pts, lm) = make_synthetic_head();
        let mut d_seam = [0.0f32; 3];
        fs_field(FM_LIP_F, 0.30, [0.0, lm.tip_y + 0.01, lm.mouth_z], &lm, &mut d_seam);
        // Seam center (`dz == 0`) gets forward puff (`-Y`) but ZERO vertical separation (`d[2] == 0`)!
        assert!(d_seam[1] < -0.001, "lips should puff forward, got {}", d_seam[1]);
        assert!(d_seam[2].abs() < 1e-6, "lip seam must stay shut, got {}", d_seam[2]);

        let mut d_upper = [0.0f32; 3];
        fs_field(FM_LIP_F, 0.30, [0.0, lm.tip_y + 0.01, lm.mouth_z + 0.007], &lm, &mut d_upper);
        assert!(d_upper[2] > 0.0005, "upper lip body should expand upward");
    }

    #[test]
    fn fm_parse_header_validates_story_head() {
        let mut hdr = [0u8; 0x80];
        hdr[0..8].copy_from_slice(&FM_SIG_L0.to_le_bytes());
        // Stream 1 starts at byte offset 0x80 + 8983 * 8 = 71992 => encoded (off / 2) << 8.
        let off1: u32 = 0x80 + 8983 * 8;
        hdr[4..8].copy_from_slice(&((off1 / 2) << 8).to_le_bytes());
        let off2: u32 = off1 + 8983 * 4;
        hdr[8..12].copy_from_slice(&((off2 / 2) << 8).to_le_bytes());
        for (i, &v) in [0.40f32, -0.25, -0.15].iter().enumerate() {
            hdr[0x60 + i * 4..0x64 + i * 4].copy_from_slice(&v.to_le_bytes());
        }
        hdr[0x6C..0x70].copy_from_slice(&0u32.to_le_bytes());
        for (i, &v) in [1e-7f32, 1e-7, 5e-6].iter().enumerate() {
            hdr[0x70 + i * 4..0x74 + i * 4].copy_from_slice(&v.to_le_bytes());
        }
        let b = fm_parse_header(0x1_0000_0000, &hdr, 0x8181_09DC_BFE0_1A02).expect("valid header");
        assert_eq!(b.n, 8983);
        assert_eq!(b.axis_mode, 0);
        assert_eq!(b.nrm_off, off2);
    }

    #[test]
    fn renderer_pattern_match_and_rip_target() {
        let mut bytes: Vec<u8> = PAT_VERTEX_COPY
            .iter()
            .map(|&p| if p == ANY { 0x11 } else { p as u8 })
            .collect();
        assert!(matches_pattern(&bytes, PAT_VERTEX_COPY));
        assert!(!matches_pattern(&bytes, PAT_SPLIT_COPY));
        // Put known rel32 at 0x56: +0x100 from (src + 0x56 + 4).
        let rel = 0x100i32.to_le_bytes();
        bytes[0x56..0x5A].copy_from_slice(&rel);
        assert_eq!(rip_target(0x14000_0000, &bytes, 0x56), Some(0x14000_015A));
    }

    #[test]
    fn debounce_backoff_and_same_model_ped_filter() {
        let mut db = MeshDebounce::new();
        let zero = [0.0f32; NUM_MESH_SLIDERS];
        let mut w1 = zero;
        w1[FM_JAW_S] = 0.05;
        let mut w2 = zero;
        w2[FM_JAW_S] = 0.08;

        // First apply (`has_applied == false`) fires immediately.
        assert!(db.ready_to_apply(&w1, &zero, false, 1000));
        db.note_applied();
        // Subsequent drag edit waits for DRAG_DEBOUNCE_MS (60 ms).
        assert!(!db.ready_to_apply(&w2, &w1, true, 1010));
        assert!(!db.ready_to_apply(&w2, &w1, true, 1050));
        assert!(db.ready_to_apply(&w2, &w1, true, 1075));
        // Guard failure backs off for GUARD_BACKOFF_MS (500 ms).
        db.note_guard_backoff(1075);
        assert!(!db.ready_to_apply(&w2, &w1, true, 1200));
        assert!(db.ready_to_apply(&w2, &w1, true, 1580));

        // Same-model ped filter excludes player itself and all non-matching NPC models.
        let filtered = filter_same_model_peds(
            0x2000_0000,
            0xAABB_CCDD,
            [
                (0x2000_0000, 0xAABB_CCDD),
                (0x2000_1000, 0x1111_2222),
                (0x2000_2000, 0xAABB_CCDD),
                (0x2000_3000, 0x3333_4444),
            ],
        );
        assert_eq!(filtered, alloc::vec![0x2000_2000]);
    }

    #[test]
    fn head_shaped_mesh_filter_accepts_swapped_head_and_rejects_torso_or_feet() {
        // Synthetic swapped head (e.g. Mandy/Vicki): 2,400 verts spanning human head bounds in model meters.
        let mut head = Vec::with_capacity(2_400 * 3);
        // Nose tip at (0, -0.115, 0.59) and menton at (0, -0.095, 0.50) -> L = 0.09 m (inside 0.05..0.13 m).
        head.extend_from_slice(&[0.0, -0.115, 0.59]);
        head.extend_from_slice(&[0.0, -0.095, 0.50]);
        for i in 2..2_400usize {
            let u = ((i % 60) as f64) / 59.0 * 2.0 - 1.0; // -1..+1
            let v = (((i / 60) % 40) as f64) / 39.0;       //  0..+1
            let x = 0.085 * u;
            let y = -0.105 + 0.190 * (u * u);
            let z = 0.48 + 0.22 * v;
            head.extend_from_slice(&[x, y, z]);
        }
        assert_eq!(diagnose_head_shaped_mesh(&head), Ok(()), "valid swapped head mesh must pass");

        // Reject full-body / torso shirt mesh (too wide & tall).
        let mut shirt = head.clone();
        shirt[0] = -0.25;
        shirt[3] = 0.25;
        shirt[5] = 0.05;
        assert_eq!(diagnose_head_shaped_mesh(&shirt), Err("x_span"), "torso/shirt mesh must report x_span");

        // Reject shoe/foot mesh sitting near Z = 0.
        let mut foot = head.clone();
        for c in foot.chunks_exact_mut(3) {
            c[2] -= 0.50;
        }
        assert_eq!(diagnose_head_shaped_mesh(&foot), Err("low_z"), "low-Z foot mesh must report low_z");
        assert_eq!(diagnose_head_shaped_mesh(&head[..300]), Err("vert_count"));
    }

    #[test]
    fn restore_face_to_vanilla_bypasses_debounce_on_single_tick_and_clears_dirty_state() {
        let mut db = MeshDebounce::new();
        let zero = [0.0f32; NUM_MESH_SLIDERS];
        let mut sculpted = zero;
        sculpted[FM_JAW_S] = 0.12;
        sculpted[FM_CHIN_F] = 0.010; // 10.0 mm deformation (matching bobinson's beta.56 log!)

        // 1. Sculpt face -> applied immediately on first edit, head state becomes dirty.
        assert!(db.ready_to_apply(&sculpted, &zero, false, 10_000));
        db.note_applied();
        let mut mine = true;
        let mut display_pending = false;
        let mut has_applied = true;
        let mut applied = sculpted;
        assert!(
            is_head_state_dirty(mine, display_pending, has_applied, &applied),
            "deformed head must stay dirty so lib.rs keeps ticking face_mesh"
        );

        // 2. Click `Restore Face to Vanilla` 16 ms later (well under 60 ms DRAG_DEBOUNCE_MS!):
        //    must fire immediately on that exact single tick (never swallowed by debounce!).
        assert!(
            db.ready_to_apply(&zero, &applied, has_applied, 10_016),
            "Restore Face to Vanilla must bypass 60 ms drag debounce on the very first tick"
        );

        // 3. Simulate `restore_head()` completing with GPU refresh delivered:
        mine = false;
        display_pending = false;
        has_applied = false;
        applied = zero;
        db.note_applied();
        assert!(
            !is_head_state_dirty(mine, display_pending, has_applied, &applied),
            "restored head must transition cleanly from dirty=true -> dirty=false"
        );
    }
}
