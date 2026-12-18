//! Height-Scaled Hair Collision (`0x04EE_4640` Capsule + `0x04EE_49C0` Sphere).
//!
//! Portions of the collision primitive layout (`hairbound::make`), head-capsule axial length
//! headwear scaling, seqlock target publishing, and worker scratch pool architecture are adapted
//! from `Modmee/modmee-character-editor` (`hairhit.inc`, `hairbound.inc`), licensed under
//! GPL-3.0-or-later (matching `viper_appearance_menu`'s GPL-3.0-or-later license).
//!
//! Architecture & VIper Invariants (v0.1.22-beta.43):
//! - `#![no_std]` + `alloc`, ZERO static Win32 imports (`imports=0`, `ep=0`, `tls=False`).
//! - ZERO `thread_local!` and ZERO kernel syscalls on worker threads: uses `safe_mem::try_read*`
//!   (leaf VEH) and `gs:[0x48]` TEB thread ID -> lock-free 400-slot `VirtualAlloc` scratch pool.
//! - Instant `TARGETS_ACTIVE` early-out when both protagonists are vanilla (zero worker overhead).
//! - Caches `headwear_slot` inside `HairTarget` on the game thread every 500 ms (zero `appearance`
//!   array walks on hair worker threads!).
//! - Scales body collision capsules & spheres by the user's `desired` height (`0.50x..=2.00x`,
//!   NOT double-shrunk by `natural_scale`), scales head capsule by `desired * head_scale`, and
//!   scales axial length `+0x78` on **ALL capsules** when `scale < 1.0` so shrunken shoulders
//!   never hold long hair floating in mid-air (while keeping headwear-only `+0x78` for `scale > 1.0`).

use core::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

/// Size of one collision bound object passed in `rdx` to `0x04EE_4640` / `0x04EE_49C0`.
pub const BOUND_BYTES: usize = 0x90;

/// Verified GTA VI 1.0.2.1 slot hashes for hats, helmets, and shared hat/mask headwear.
pub const SLOT_HATS: u32 = 0x9925_C067;
pub const SLOT_HELMETS: u32 = 0x119F_1244;
pub const SLOT_HEADWEAR_SHARED: u32 = 0xB8F8_D0AE;

/// Maximum number of concurrent hair worker threads given private `0x90`-byte scratch slots.
pub const MAX_WORKERS: usize = 400;

/// Effective body-collider scale range (`natural * desired`, e.g. `0.942 * 0.50 = 0.471` up to `2.00`).
pub const MIN_EFF_SCALE: f32 = 0.40;
pub const MAX_EFF_SCALE: f32 = 2.20;

/// Maximum number of tracked height-scaled protagonist/companion peds.
pub const MAX_TARGETS: usize = 4;

/// Seqlock-protected `(ped, draw_handler, body_scale, head_scale, headwear_slot)` target record
/// read lock-free on hair worker threads (zero syscalls, zero `appearance` walks on workers!).
pub struct HairTarget {
    seq: AtomicU32,
    ped: AtomicUsize,
    draw: AtomicUsize,
    scale_bits: AtomicU32,
    head_scale_bits: AtomicU32,
    headwear_slot: AtomicU32,
}

impl HairTarget {
    pub const fn empty() -> Self {
        Self {
            seq: AtomicU32::new(0),
            ped: AtomicUsize::new(0),
            draw: AtomicUsize::new(0),
            scale_bits: AtomicU32::new(0),
            head_scale_bits: AtomicU32::new(1.0f32.to_bits()),
            headwear_slot: AtomicU32::new(0),
        }
    }

    pub fn set_raw(&self, ped: usize, draw: usize, body_scale: f32, head_scale: f32, headwear: u32) {
        let hs = crate::height::clamp_head(head_scale);
        let body_custom = body_scale.is_finite()
            && (MIN_EFF_SCALE..=MAX_EFF_SCALE).contains(&body_scale)
            && (body_scale - 1.0).abs() >= 0.005;
        let head_custom = !crate::height::is_vanilla_head(hs);
        let valid = ped >= 0x1_0000 && draw >= 0x1_0000 && (body_custom || head_custom);
        let eff_body = if body_custom { body_scale } else { 1.0 };
        let (p, h, sb, hsb, hw) = if valid {
            (ped, draw, eff_body.to_bits(), hs.to_bits(), headwear)
        } else {
            (0, 0, 0, 1.0f32.to_bits(), 0)
        };
        if self.ped.load(Ordering::Relaxed) == p
            && self.draw.load(Ordering::Relaxed) == h
            && self.scale_bits.load(Ordering::Relaxed) == sb
            && self.head_scale_bits.load(Ordering::Relaxed) == hsb
            && self.headwear_slot.load(Ordering::Relaxed) == hw
        {
            return;
        }
        self.seq.fetch_add(1, Ordering::AcqRel);
        self.ped.store(p, Ordering::Relaxed);
        self.draw.store(h, Ordering::Relaxed);
        self.scale_bits.store(sb, Ordering::Relaxed);
        self.head_scale_bits.store(hsb, Ordering::Relaxed);
        self.headwear_slot.store(hw, Ordering::Relaxed);
        self.seq.fetch_add(1, Ordering::Release);
    }

    #[inline]
    pub fn ped_relaxed(&self) -> usize {
        self.ped.load(Ordering::Relaxed)
    }

    #[inline]
    pub fn get(&self, ped: usize, draw: usize) -> Option<(f32, f32, u32)> {
        let before = self.seq.load(Ordering::Acquire);
        if (before & 1) != 0
            || ped == 0
            || draw == 0
            || self.ped.load(Ordering::Relaxed) != ped
            || self.draw.load(Ordering::Relaxed) != draw
        {
            return None;
        }
        let s = f32::from_bits(self.scale_bits.load(Ordering::Relaxed));
        let hs = f32::from_bits(self.head_scale_bits.load(Ordering::Relaxed));
        let hw = self.headwear_slot.load(Ordering::Relaxed);
        if self.seq.load(Ordering::Acquire) == before && s > 0.0 {
            Some((s, hs, hw))
        } else {
            None
        }
    }
}

#[inline]
fn read_f32(buf: &[u8; BOUND_BYTES], off: usize) -> f32 {
    f32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}

#[inline]
fn write_f32(buf: &mut [u8; BOUND_BYTES], off: usize, v: f32) {
    let b = v.to_le_bytes();
    buf[off..off + 4].copy_from_slice(&b);
}

/// Identifies GTA VI's `SKEL_Head` capsule in `defaultmale_mr1_000_bounds` and
/// `defaultfemale_fr1_000_bounds` by all three exact stock dimensions.
#[inline]
pub fn is_head_capsule(rp: f32, rn: f32, length: f32) -> bool {
    (rp == 0.100 && rn == 0.080 && length == 0.090)
        || (rp == 0.095 && rn == 0.0775 && length == 0.080)
}

/// Live A/B debug override for `hair_hit` (`0x04EE_4640` / `0x04EE_49C0`):
/// - `0`: Auto (default) — residual `target / max(r8.x, r8.z)` so RAGE9's `r8` is never double-scaled.
/// - `1`: Force Scale — scales `src_bound` directly by `target` regardless of `r8`.
/// - `2`: Off — pure pass-through (raw RAGE9 `BoundScaleLoop` untouched).
static DEBUG_MODE: AtomicU32 = AtomicU32::new(0);

#[inline]
pub fn debug_mode() -> u32 {
    DEBUG_MODE.load(Ordering::Acquire)
}

#[inline]
pub fn set_debug_mode(mode: u32) {
    DEBUG_MODE.store(mode % 3, Ordering::Release);
}

#[inline]
pub fn debug_mode_label(mode: u32) -> &'static str {
    match mode % 3 {
        1 => "Force Scale",
        2 => "Off",
        _ => "Auto (r8)",
    }
}

/// Computes the exact residual multiplier to apply to `src_bound` given GTA VI's incoming
/// `r8` (`scale_vec = [sx, sy, sz]`) passed to `0x04EE_4640` / `0x04EE_49C0`.
///
/// Inside `BoundScaleLoop` (`0x144EE33C0`), RAGE9 ALREADY multiplies `r8` by `[ped->mat + 0x1C/+0x2C] + 1.0`
/// (`effective_scale`) for bones that take the main path (`0x144EE36D6..0x144EE3901`), while bones
/// taking the early skip (`0x144EE369B`) pass `r8 = [1.0, 1.0, 1.0]`. Dividing `target_scale` by
/// `r8`'s live radial scale guarantees `r8 * residual == target_scale` — NEVER double-shrinking
/// `< 1.0x` capsules (e.g. `0.706 * 0.706 = 0.498x`) or double-bloating `> 1.0x` capsules, while
/// still applying full `target_scale` on `r8 == 1.0` bones and full `head_scale` on `SKEL_Head`!
#[inline]
pub fn compute_residual_bound_scale(target_scale: f32, r8_scale: [f32; 3]) -> f32 {
    if !target_scale.is_finite() || !(0.25..=3.00).contains(&target_scale) {
        return 1.0;
    }
    let rx = if r8_scale[0].is_finite() && (0.25..=3.00).contains(&r8_scale[0]) {
        r8_scale[0]
    } else {
        1.0
    };
    let rz = if r8_scale[2].is_finite() && (0.25..=3.00).contains(&r8_scale[2]) {
        r8_scale[2]
    } else {
        rx
    };
    let r8_eff = rx.max(rz);
    (target_scale / r8_eff).clamp(0.25, 3.00)
}

/// Pure transformation of one copied `0x90`-byte collision bound (`kind == 1` sphere or
/// `kind == 2` capsule) by `body_scale` (`0.50..=2.00`) and `head_scale` (`0.25..=3.00`),
/// accounting for RAGE9's incoming `r8_scale` vector so capsules are never double-scaled.
pub fn scale_bound_in_place_with_r8(
    buf: &mut [u8; BOUND_BYTES],
    kind: u8,
    body_scale: f32,
    head_scale: f32,
    headwear_slot: u32,
    r8_scale: [f32; 3],
) -> bool {
    if !body_scale.is_finite()
        || !(MIN_EFF_SCALE..=MAX_EFF_SCALE).contains(&body_scale)
        || (kind != 1 && kind != 2)
        || buf[0x10] != kind
    {
        return false;
    }
    let rp = read_f32(buf, if kind == 2 { 0x70 } else { 0x2C });
    let rn = read_f32(buf, if kind == 2 { 0x74 } else { 0x2C });
    if !(rp > 0.005 && rp < 0.5 && rn > 0.005 && rn < 0.5) {
        return false;
    }
    let is_head = kind == 2 && is_head_capsule(rp, rn, read_f32(buf, 0x78));
    let target = if is_head {
        (body_scale * crate::height::clamp_head(head_scale)).clamp(0.25, 3.00)
    } else {
        body_scale
    };
    let scale = compute_residual_bound_scale(target, r8_scale);
    if (scale - 1.0).abs() < 0.01 {
        return false;
    }
    let mul = |b: &mut [u8; BOUND_BYTES], off: usize| {
        let v = read_f32(b, off) * scale;
        write_f32(b, off, v);
    };
    mul(buf, 0x14);
    for k in 0..3usize {
        mul(buf, 0x20 + k * 4);
        mul(buf, 0x30 + k * 4);
    }
    if kind == 1 {
        mul(buf, 0x2C);
    } else {
        mul(buf, 0x70);
        mul(buf, 0x74);
        // For `< 1.0` shrunken peds (below Modmee's 0.942 floor), scale capsule axial length
        // `+0x78` on ALL capsules so unscaled clavicle/shoulder/neck/chest capsules do NOT
        // protrude past shrunken shoulders and push long hair outward! For `> 1.0` tall peds,
        // keep Modmee `hairbound.inc:89-92` behavior (head axial length only when hatted).
        if scale < 1.0 || (is_head && headwear_slot != 0) {
            mul(buf, 0x78);
        }
    }
    true
}

/// Pure transformation assuming `r8_scale = [1.0, 1.0, 1.0]` (direct unit-test entrypoint).
pub fn scale_bound_in_place(
    buf: &mut [u8; BOUND_BYTES],
    kind: u8,
    body_scale: f32,
    head_scale: f32,
    headwear_slot: u32,
) -> bool {
    scale_bound_in_place_with_r8(buf, kind, body_scale, head_scale, headwear_slot, [1.0, 1.0, 1.0])
}

// =================================================================================================
// Windows x64 Runtime: Naked Hooks on `0x04EE_4640` & `0x04EE_49C0` + Zero-Syscall Worker Pool
// =================================================================================================

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
mod runtime {
    use super::*;
    use core::ffi::c_void;
    use core::sync::atomic::AtomicU64;
    use viper_rt::{hooks, win32};

    const RVA_HAIR_CAP: u32 = 0x04EE_4640;
    const PROLOGUE_HAIR_CAP: &[u8] = &[
        0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x68, 0xC5, 0xF8, 0x29, 0x7C, 0x24, 0x50,
    ];
    const HH_RET_CAP: usize = 0x04EE_3A05;

    const RVA_HAIR_SPH: u32 = 0x04EE_49C0;
    const PROLOGUE_HAIR_SPH: &[u8] = &[
        0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0x88, 0x00, 0x00, 0x00, 0xC5, 0xF8, 0x29, 0x7C,
        0x24, 0x70,
    ];
    const HH_RET_SPH: usize = 0x04EE_3A96;

    const MEM_COMMIT: u32 = 0x1000;
    const MEM_RESERVE: u32 = 0x2000;
    const PAGE_READWRITE: u32 = 0x04;

    type FnVirtualAlloc =
        unsafe extern "system" fn(*mut c_void, usize, u32, u32) -> *mut c_void;

    static ENABLED: AtomicBool = AtomicBool::new(false);
    static TARGETS_ACTIVE: AtomicBool = AtomicBool::new(false);
    static ORIG_HAIR_CAP: AtomicUsize = AtomicUsize::new(0);
    static ORIG_HAIR_SPH: AtomicUsize = AtomicUsize::new(0);
    static GAME_BASE_CACHED: AtomicUsize = AtomicUsize::new(0);

    static SCRATCH_POOL: AtomicUsize = AtomicUsize::new(0);
    static WORKER_TIDS: [AtomicU32; MAX_WORKERS] = [const { AtomicU32::new(0) }; MAX_WORKERS];

    static TARGETS: [HairTarget; MAX_TARGETS] = [const { HairTarget::empty() }; MAX_TARGETS];
    static CACHED_HEADWEAR: [AtomicU32; MAX_TARGETS] = [const { AtomicU32::new(0) }; MAX_TARGETS];
    static LAST_HEADWEAR_MS: AtomicU64 = AtomicU64::new(0);
    static CALLS: AtomicU64 = AtomicU64::new(0);
    static MATCHED: AtomicU64 = AtomicU64::new(0);
    static SWAPS: AtomicU64 = AtomicU64::new(0);
    static LAST_R8_BITS: [AtomicU32; 3] = [
        AtomicU32::new(1.0f32.to_bits()),
        AtomicU32::new(1.0f32.to_bits()),
        AtomicU32::new(1.0f32.to_bits()),
    ];

    #[repr(C)]
    struct HhRegs {
        r9: u64,
        r8: u64,
        rdx: u64,
        rcx: u64,
        rbx: u64,
        ret: u64,
    }

    #[inline]
    fn current_tid() -> u32 {
        let tid: u32;
        unsafe {
            core::arch::asm!("mov {:e}, gs:[0x48]", out(reg) tid, options(nostack, readonly, preserves_flags));
        }
        tid
    }

    #[inline]
    fn worker_slot() -> Option<usize> {
        let tid = current_tid();
        if tid == 0 {
            return None;
        }
        let start = (tid.wrapping_mul(2_654_435_761) as usize) % MAX_WORKERS;
        for step in 0..MAX_WORKERS {
            let idx = (start + step) % MAX_WORKERS;
            let cur = WORKER_TIDS[idx].load(Ordering::Relaxed);
            if cur == tid {
                return Some(idx);
            }
            if cur == 0 {
                match WORKER_TIDS[idx].compare_exchange(
                    0,
                    tid,
                    Ordering::AcqRel,
                    Ordering::Relaxed,
                ) {
                    Ok(_) => return Some(idx),
                    Err(other) if other == tid => return Some(idx),
                    Err(_) => continue,
                }
            }
        }
        None
    }

    /// Runs ONLY on the game thread every 500 ms (never on hair worker threads!).
    fn headwear_slot_game_thread(handler: usize) -> u32 {
        let Some(app) = crate::safe_mem::try_read::<usize>(handler + 0x150).filter(|&p| p >= 0x1_0000) else {
            return 0;
        };
        let Some(n) = crate::safe_mem::try_read::<u32>(app + 0x1C).filter(|&n| n > 0 && n <= 224) else {
            return 0;
        };
        let Some(pieces) = crate::safe_mem::try_read::<usize>(app + 0x20).filter(|&p| p >= 0x1_0000) else {
            return 0;
        };
        for i in 0..(n as usize) {
            let piece = pieces + i * 0x110;
            let Some(slot) = crate::safe_mem::try_read::<u32>(piece + 0x1C) else {
                return 0;
            };
            if slot != SLOT_HATS && slot != SLOT_HELMETS && slot != SLOT_HEADWEAR_SHARED {
                continue;
            }
            let Some(item) = crate::safe_mem::try_read::<u32>(piece + 0x10) else {
                return 0;
            };
            if item != 0 && item != u32::MAX {
                return slot;
            }
        }
        0
    }

    extern "win64" fn hh_cb(r: *mut HhRegs) {
        if !TARGETS_ACTIVE.load(Ordering::Relaxed) || !ENABLED.load(Ordering::Relaxed) || r.is_null() {
            return;
        }
        CALLS.fetch_add(1, Ordering::Relaxed);
        let regs = unsafe { &mut *r };
        let base = GAME_BASE_CACHED.load(Ordering::Relaxed);
        if base == 0 {
            return;
        }
        let ret = regs.ret as usize;
        let kind: u8 = if ret == base + HH_RET_CAP {
            2
        } else if ret == base + HH_RET_SPH {
            1
        } else {
            return;
        };
        let rbx = regs.rbx as usize;
        if rbx < 0x1_0000 {
            return;
        }
        // Reject non-tracked NPCs & traffic drivers immediately before loading SCRATCH_POOL or
        // touching any secondary pointers!
        let Some(ped) = crate::safe_mem::try_read::<usize>(rbx + 0x48).filter(|&p| p >= 0x1_0000) else {
            return;
        };
        let mut matched_idx = usize::MAX;
        for (i, t) in TARGETS.iter().enumerate() {
            if t.ped_relaxed() == ped {
                matched_idx = i;
                break;
            }
        }
        if matched_idx == usize::MAX {
            return;
        }
        MATCHED.fetch_add(1, Ordering::Relaxed);
        let pool = SCRATCH_POOL.load(Ordering::Acquire);
        if pool == 0 {
            return;
        }
        let Some(handler) = crate::safe_mem::try_read::<usize>(ped + 0x28).filter(|&h| h >= 0x1_0000) else {
            return;
        };
        let Some((body_scale, head_scale, worn)) = TARGETS[matched_idx].get(ped, handler) else {
            return;
        };
        let r8_ptr = regs.r8 as usize;
        let r8_scale = if r8_ptr >= 0x1_0000 {
            crate::safe_mem::try_read::<[f32; 3]>(r8_ptr).unwrap_or([1.0, 1.0, 1.0])
        } else {
            [1.0, 1.0, 1.0]
        };
        if r8_scale[0].is_finite() && r8_scale[1].is_finite() && r8_scale[2].is_finite() {
            LAST_R8_BITS[0].store(r8_scale[0].to_bits(), Ordering::Relaxed);
            LAST_R8_BITS[1].store(r8_scale[1].to_bits(), Ordering::Relaxed);
            LAST_R8_BITS[2].store(r8_scale[2].to_bits(), Ordering::Relaxed);
        }
        let Some(wslot) = worker_slot() else {
            return;
        };
        let out_ptr = (pool + wslot * BOUND_BYTES) as *mut [u8; BOUND_BYTES];
        let out = unsafe { &mut *out_ptr };
        let cap = regs.rdx as usize;
        if !crate::safe_mem::try_read_bytes(cap, out) {
            return;
        }
        let mode = DEBUG_MODE.load(Ordering::Relaxed);
        if mode == 2 {
            return;
        }
        let eff_r8 = if mode == 1 { [1.0, 1.0, 1.0] } else { r8_scale };
        if !scale_bound_in_place_with_r8(out, kind, body_scale, head_scale, worn, eff_r8) {
            return;
        }
        regs.rdx = out_ptr as u64;
        SWAPS.fetch_add(1, Ordering::Relaxed);
    }

    #[unsafe(naked)]
    unsafe extern "system" fn hair_cap_stub() {
        core::arch::naked_asm!(
            "movzx eax, byte ptr [rip + {active}]",
            "test al, al",
            "jz 1f",
            "push rbx",
            "push rcx",
            "push rdx",
            "push r8",
            "push r9",
            "sub rsp, 0x80",
            "movups [rsp + 0x20], xmm0",
            "movups [rsp + 0x30], xmm1",
            "movups [rsp + 0x40], xmm2",
            "movups [rsp + 0x50], xmm3",
            "movups [rsp + 0x60], xmm4",
            "movups [rsp + 0x70], xmm5",
            "lea rcx, [rsp + 0x80]",
            "call {cb}",
            "movups xmm5, [rsp + 0x70]",
            "movups xmm4, [rsp + 0x60]",
            "movups xmm3, [rsp + 0x50]",
            "movups xmm2, [rsp + 0x40]",
            "movups xmm1, [rsp + 0x30]",
            "movups xmm0, [rsp + 0x20]",
            "add rsp, 0x80",
            "pop r9",
            "pop r8",
            "pop rdx",
            "pop rcx",
            "pop rbx",
            "1:",
            "jmp qword ptr [rip + {orig}]",
            active = sym TARGETS_ACTIVE,
            cb = sym hh_cb,
            orig = sym ORIG_HAIR_CAP,
        );
    }

    #[unsafe(naked)]
    unsafe extern "system" fn hair_sph_stub() {
        core::arch::naked_asm!(
            "movzx eax, byte ptr [rip + {active}]",
            "test al, al",
            "jz 1f",
            "push rbx",
            "push rcx",
            "push rdx",
            "push r8",
            "push r9",
            "sub rsp, 0x80",
            "movups [rsp + 0x20], xmm0",
            "movups [rsp + 0x30], xmm1",
            "movups [rsp + 0x40], xmm2",
            "movups [rsp + 0x50], xmm3",
            "movups [rsp + 0x60], xmm4",
            "movups [rsp + 0x70], xmm5",
            "lea rcx, [rsp + 0x80]",
            "call {cb}",
            "movups xmm5, [rsp + 0x70]",
            "movups xmm4, [rsp + 0x60]",
            "movups xmm3, [rsp + 0x50]",
            "movups xmm2, [rsp + 0x40]",
            "movups xmm1, [rsp + 0x30]",
            "movups xmm0, [rsp + 0x20]",
            "add rsp, 0x80",
            "pop r9",
            "pop r8",
            "pop rdx",
            "pop rcx",
            "pop rbx",
            "1:",
            "jmp qword ptr [rip + {orig}]",
            active = sym TARGETS_ACTIVE,
            cb = sym hh_cb,
            orig = sym ORIG_HAIR_SPH,
        );
    }

    pub fn install() {
        let base = hooks::game_base();
        let size = hooks::game_size();
        if base == 0 || size == 0 {
            return;
        }
        GAME_BASE_CACHED.store(base, Ordering::Release);

        if SCRATCH_POOL.load(Ordering::Acquire) == 0 {
            let va_ptr = unsafe { win32::resolve_proc("kernel32.dll", "VirtualAlloc") };
            let Some(va) = va_ptr else {
                viper::log!("hair_hit: skipped (VirtualAlloc unavailable)");
                return;
            };
            let pool = unsafe {
                let f: FnVirtualAlloc = core::mem::transmute(va);
                f(core::ptr::null_mut(), MAX_WORKERS * BOUND_BYTES, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE)
            };
            if pool.is_null() {
                viper::log!("hair_hit: skipped (scratch VirtualAlloc failed)");
                return;
            }
            SCRATCH_POOL.store(pool as usize, Ordering::Release);
        }

        let r_cap = unsafe {
            hooks::detour_prologue(
                base,
                size,
                RVA_HAIR_CAP,
                PROLOGUE_HAIR_CAP,
                hair_cap_stub as *const c_void,
                Some(&ORIG_HAIR_CAP),
            )
        };
        let r_sph = unsafe {
            hooks::detour_prologue(
                base,
                size,
                RVA_HAIR_SPH,
                PROLOGUE_HAIR_SPH,
                hair_sph_stub as *const c_void,
                Some(&ORIG_HAIR_SPH),
            )
        };
        let cap_ok = r_cap.is_ok() && ORIG_HAIR_CAP.load(Ordering::Acquire) != 0;
        let sph_ok = r_sph.is_ok() && ORIG_HAIR_SPH.load(Ordering::Acquire) != 0;
        if cap_ok || sph_ok {
            ENABLED.store(true, Ordering::Release);
            viper::log!(
                "hair_hit: active (capsules={}, spheres={}, pool={}x{}B, zero-syscall VEH)",
                cap_ok,
                sph_ok,
                MAX_WORKERS,
                BOUND_BYTES
            );
        } else {
            viper::log!(
                "hair_hit: skipped cleanly (another mod owns 0x04EE4640/0x04EE49C0: cap={:?}, sph={:?})",
                r_cap,
                r_sph
            );
        }
    }

    /// Publishes `(ped, desired_body_scale, head_scale)` targets on the game thread, refreshing
    /// cached headwear state at most once per 500 ms so hair worker threads never walk `appearance`.
    pub fn publish_targets(entries: &[(usize, f32, f32)], now_ms: u64) {
        let refresh_hw = now_ms.saturating_sub(LAST_HEADWEAR_MS.load(Ordering::Relaxed)) >= 500;
        if refresh_hw {
            LAST_HEADWEAR_MS.store(now_ms, Ordering::Relaxed);
        }
        let mut any = false;
        for (i, slot) in TARGETS.iter().enumerate() {
            if let Some(&(ped, body_scale, head_scale)) = entries.get(i) {
                let draw = if ped >= 0x1_0000 {
                    crate::safe_mem::try_read::<usize>(ped + 0x28).unwrap_or(0)
                } else {
                    0
                };
                let hw = if draw >= 0x1_0000 && (refresh_hw || slot.ped_relaxed() != ped) {
                    let v = headwear_slot_game_thread(draw);
                    CACHED_HEADWEAR[i].store(v, Ordering::Relaxed);
                    v
                } else {
                    CACHED_HEADWEAR[i].load(Ordering::Relaxed)
                };
                slot.set_raw(ped, draw, body_scale, head_scale, hw);
                if slot.ped_relaxed() != 0 {
                    any = true;
                }
            } else {
                CACHED_HEADWEAR[i].store(0, Ordering::Relaxed);
                slot.set_raw(0, 0, 1.0, 1.0, 0);
            }
        }
        TARGETS_ACTIVE.store(any, Ordering::Release);
    }

    pub fn is_active() -> bool {
        ENABLED.load(Ordering::Acquire)
    }

    pub fn stats() -> (u64, u64, u64) {
        (
            CALLS.load(Ordering::Relaxed),
            MATCHED.load(Ordering::Relaxed),
            SWAPS.load(Ordering::Relaxed),
        )
    }

    pub fn last_r8() -> [f32; 3] {
        [
            f32::from_bits(LAST_R8_BITS[0].load(Ordering::Relaxed)),
            f32::from_bits(LAST_R8_BITS[1].load(Ordering::Relaxed)),
            f32::from_bits(LAST_R8_BITS[2].load(Ordering::Relaxed)),
        ]
    }

    pub fn shutdown() {
        ENABLED.store(false, Ordering::Release);
        TARGETS_ACTIVE.store(false, Ordering::Release);
        for t in &TARGETS {
            t.set_raw(0, 0, 1.0, 1.0, 0);
        }
    }
}

#[cfg(not(all(target_os = "windows", target_arch = "x86_64")))]
mod runtime {
    pub fn install() {}
    pub fn is_active() -> bool {
        false
    }
    pub fn stats() -> (u64, u64, u64) {
        (0, 0, 0)
    }
    pub fn last_r8() -> [f32; 3] {
        [1.0, 1.0, 1.0]
    }
    pub fn publish_targets(_entries: &[(usize, f32, f32)], _now_ms: u64) {}
    pub fn shutdown() {}
}

pub fn install() {
    runtime::install();
}

pub fn is_active() -> bool {
    runtime::is_active()
}

pub fn stats() -> (u64, u64, u64) {
    runtime::stats()
}

pub fn last_r8() -> [f32; 3] {
    runtime::last_r8()
}

pub fn publish_targets(entries: &[(usize, f32, f32)], now_ms: u64) {
    runtime::publish_targets(entries, now_ms);
}

pub fn shutdown() {
    runtime::shutdown();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_capsule(rp: f32, rn: f32, length: f32) -> [u8; BOUND_BYTES] {
        let mut b = [0u8; BOUND_BYTES];
        b[0x10] = 2;
        write_f32(&mut b, 0x14, 0.15);
        for k in 0..3 {
            write_f32(&mut b, 0x20 + k * 4, 0.10 + k as f32 * 0.01);
            write_f32(&mut b, 0x30 + k * 4, -0.10 - k as f32 * 0.01);
        }
        write_f32(&mut b, 0x70, rp);
        write_f32(&mut b, 0x74, rn);
        write_f32(&mut b, 0x78, length);
        b
    }

    fn make_sphere(r: f32) -> [u8; BOUND_BYTES] {
        let mut b = [0u8; BOUND_BYTES];
        b[0x10] = 1;
        write_f32(&mut b, 0x14, r);
        for k in 0..3 {
            write_f32(&mut b, 0x20 + k * 4, r);
            write_f32(&mut b, 0x30 + k * 4, -r);
        }
        write_f32(&mut b, 0x2C, r);
        b
    }

    #[test]
    fn capsule_scales_axial_for_lt_1_and_hatted_head_for_gt_1() {
        // scale > 1.0 bare head capsule -> +0x78 stays untouched!
        let mut bare_tall = make_capsule(0.095, 0.0775, 0.080);
        assert!(scale_bound_in_place(&mut bare_tall, 2, 1.50, 1.00, 0));
        assert!((read_f32(&bare_tall, 0x70) - 0.095 * 1.50).abs() < 1e-5);
        assert!((read_f32(&bare_tall, 0x78) - 0.080).abs() < 1e-6);

        // scale > 1.0 hatted head capsule -> +0x78 scales!
        let mut hat_tall = make_capsule(0.095, 0.0775, 0.080);
        assert!(scale_bound_in_place(&mut hat_tall, 2, 1.50, 1.00, SLOT_HATS));
        assert!((read_f32(&hat_tall, 0x78) - 0.080 * 1.50).abs() < 1e-5);

        // scale < 1.0 bare torso/shoulder capsule -> BOTH radii AND +0x78 scale down cleanly so
        // shrunken shoulders (`0.75x * 0.942 = 0.7065`) never hold long hair floating outward!
        let mut torso_small = make_capsule(0.120, 0.110, 0.250);
        assert!(scale_bound_in_place(&mut torso_small, 2, 0.7065, 1.00, 0));
        assert!((read_f32(&torso_small, 0x70) - 0.120 * 0.7065).abs() < 1e-5);
        assert!((read_f32(&torso_small, 0x78) - 0.250 * 0.7065).abs() < 1e-5);

        // Extreme 0.50x Lucia (`0.942 * 0.50 = 0.471`) is accepted cleanly within MIN_EFF_SCALE!
        let mut tiny_lucia = make_capsule(0.120, 0.110, 0.250);
        assert!(scale_bound_in_place(&mut tiny_lucia, 2, 0.471, 1.00, 0));
        assert!((read_f32(&tiny_lucia, 0x70) - 0.120 * 0.471).abs() < 1e-5);

        // Head capsule multiplies `effective_body * head_scale` cleanly!
        let mut head_combo = make_capsule(0.095, 0.0775, 0.080);
        assert!(scale_bound_in_place(&mut head_combo, 2, 0.80, 1.50, 0));
        assert!((read_f32(&head_combo, 0x70) - 0.095 * 1.20).abs() < 1e-5);
    }

    #[test]
    fn sphere_scales_and_vanilla_skips() {
        let mut sph = make_sphere(0.11);
        assert!(!scale_bound_in_place(&mut sph, 1, 1.00, 1.00, 0));
        assert!(scale_bound_in_place(&mut sph, 1, 1.75, 1.00, 0));
        assert!((read_f32(&sph, 0x2C) - 0.11 * 1.75).abs() < 1e-5);
    }

    #[test]
    fn target_seqlock_roundtrip_with_head_scale_and_headwear() {
        let t = HairTarget::empty();
        t.set_raw(0x1000_0000, 0x2000_0000, 0.75, 1.40, SLOT_HATS);
        let (bs, hs, hw) = t.get(0x1000_0000, 0x2000_0000).unwrap();
        assert!((bs - 0.75).abs() < 1e-5);
        assert!((hs - 1.40).abs() < 1e-5);
        assert_eq!(hw, SLOT_HATS);
        t.set_raw(0x1000_0000, 0x2000_0000, 1.00, 1.00, 0);
        assert!(t.get(0x1000_0000, 0x2000_0000).is_none());
    }

    #[test]
    fn residual_r8_prevents_double_scaling_while_preserving_head_scale() {
        // When RAGE9's `BoundScaleLoop` ALREADY passes `r8 = [0.706, 0.706, 0.706]`, residual
        // scale for body capsules is `1.0` -> skip swap (no `0.706 * 0.706 = 0.498x` double shrink!).
        let mut body = make_capsule(0.120, 0.110, 0.250);
        assert!(!scale_bound_in_place_with_r8(&mut body, 2, 0.706, 1.00, 0, [0.706, 0.706, 0.706]));

        // Same `r8 = 0.706` with `head_scale = 1.50x` on `SKEL_Head` -> residual = `1.50`!
        let mut head = make_capsule(0.095, 0.0775, 0.080);
        assert!(scale_bound_in_place_with_r8(&mut head, 2, 0.706, 1.50, 0, [0.706, 0.706, 0.706]));
        assert!((read_f32(&head, 0x70) - 0.095 * 1.50).abs() < 1e-4);

        // When RAGE9 takes the `r8 = [1.0, 1.0, 1.0]` skip path (`0x144EE369B`), full `0.706` applies!
        let mut skipped = make_capsule(0.120, 0.110, 0.250);
        assert!(scale_bound_in_place_with_r8(&mut skipped, 2, 0.706, 1.00, 0, [1.0, 1.0, 1.0]));
        assert!((read_f32(&skipped, 0x70) - 0.120 * 0.706).abs() < 1e-4);
        assert!((read_f32(&skipped, 0x78) - 0.250 * 0.706).abs() < 1e-4);

        // Tall `1.178` with `r8 = [1.178, 1.178, 1.178]` -> skip swap (no `1.388x` double bloat!).
        let mut tall = make_capsule(0.120, 0.110, 0.250);
        assert!(!scale_bound_in_place_with_r8(&mut tall, 2, 1.178, 1.00, 0, [1.178, 1.178, 1.178]));
    }
}
