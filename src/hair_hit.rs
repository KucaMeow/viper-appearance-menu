//! Height-Scaled Hair Collision (`0x04EE_4640` Capsule + `0x04EE_49C0` Sphere).
//!
//! Portions of the collision primitive layout (`hairbound::make`), head-capsule axial length
//! headwear scaling, seqlock target publishing, and worker scratch pool architecture are adapted
//! from `Modmee/modmee-character-editor` (`hairhit.inc`, `hairbound.inc`), licensed under
//! GPL-3.0-or-later (matching `viper_appearance_menu`'s GPL-3.0-or-later license).
//!
//! Architecture & VIper Invariants:
//! - `#![no_std]` + `alloc`, ZERO static Win32 imports (`imports=0`, `ep=0`, `tls=False`).
//! - ZERO `thread_local!`: worker threads claim a permanent `0x90`-byte scratch slot out of the
//!   400-slot `VirtualAlloc` pool via a lock-free `AtomicU32[400]` table keyed by `gs:[0x48]`
//!   (TEB `ClientId.UniqueThread` — 1 instruction, zero syscall, zero TLS!).
//! - Strict prologue verification via `viper_rt::hooks::detour_prologue`: if Modmee or another mod
//!   already hooked `0x04EE_4640` or `0x04EE_49C0`, we log cleanly and skip without colliding!
//! - Scales capsule & sphere collision primitives across Appearance Menu's full `0.50x..=2.00x`
//!   height range (zero-cost skip at `1.00x` vanilla or on NPCs), including head-capsule axial
//!   length (`+0x78`) when wearing a hat or helmet so long hair never clips into shoulders.

use core::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

/// Size of one collision bound object passed in `rdx` to `0x04EE_4640` / `0x04EE_49C0`.
pub const BOUND_BYTES: usize = 0x90;

/// Verified GTA VI 1.0.2.1 slot hashes for hats and helmets (`joaat("hats")`, `joaat("helmets")`).
pub const SLOT_HATS: u32 = 0x9925_C067;
pub const SLOT_HELMETS: u32 = 0x119F_1244;

/// Maximum number of concurrent hair worker threads given private `0x90`-byte scratch slots.
pub const MAX_WORKERS: usize = 400;

/// Maximum number of tracked height-scaled protagonist/companion peds.
pub const MAX_TARGETS: usize = 4;

/// Seqlock-protected `(ped, draw_handler, scale)` target record read lock-free on hair workers.
pub struct HairTarget {
    seq: AtomicU32,
    ped: AtomicUsize,
    draw: AtomicUsize,
    scale_bits: AtomicU32,
}

impl HairTarget {
    pub const fn empty() -> Self {
        Self {
            seq: AtomicU32::new(0),
            ped: AtomicUsize::new(0),
            draw: AtomicUsize::new(0),
            scale_bits: AtomicU32::new(0),
        }
    }

    pub fn set_raw(&self, ped: usize, draw: usize, scale: f32) {
        let valid = ped >= 0x1_0000
            && draw >= 0x1_0000
            && scale.is_finite()
            && (crate::height::MIN_SCALE..=crate::height::MAX_SCALE).contains(&scale)
            && !crate::height::is_vanilla(scale);
        let (p, h, sb) = if valid { (ped, draw, scale.to_bits()) } else { (0, 0, 0) };
        if self.ped.load(Ordering::Relaxed) == p
            && self.draw.load(Ordering::Relaxed) == h
            && self.scale_bits.load(Ordering::Relaxed) == sb
        {
            return;
        }
        self.seq.fetch_add(1, Ordering::AcqRel);
        self.ped.store(p, Ordering::Relaxed);
        self.draw.store(h, Ordering::Relaxed);
        self.scale_bits.store(sb, Ordering::Relaxed);
        self.seq.fetch_add(1, Ordering::Release);
    }

    #[inline]
    pub fn ped_relaxed(&self) -> usize {
        self.ped.load(Ordering::Relaxed)
    }

    #[inline]
    pub fn get(&self, ped: usize, draw: usize) -> f32 {
        let before = self.seq.load(Ordering::Acquire);
        if (before & 1) != 0
            || ped == 0
            || draw == 0
            || self.ped.load(Ordering::Relaxed) != ped
            || self.draw.load(Ordering::Relaxed) != draw
        {
            return 0.0;
        }
        let s = f32::from_bits(self.scale_bits.load(Ordering::Relaxed));
        if self.seq.load(Ordering::Acquire) == before { s } else { 0.0 }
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

/// Pure transformation of one copied `0x90`-byte collision bound (`kind == 1` sphere or
/// `kind == 2` capsule) by effective height `scale` (`0.50..=2.00`).
/// When `headwear_slot != 0` and this is a head capsule, also scales axial length at `+0x78`.
pub fn scale_bound_in_place(
    buf: &mut [u8; BOUND_BYTES],
    kind: u8,
    scale: f32,
    headwear_slot: u32,
) -> bool {
    if !scale.is_finite()
        || !(crate::height::MIN_SCALE..=crate::height::MAX_SCALE).contains(&scale)
        || crate::height::is_vanilla(scale)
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
        if headwear_slot != 0 && is_head_capsule(rp, rn, read_f32(buf, 0x78)) {
            mul(buf, 0x78);
        }
    }
    true
}

// =================================================================================================
// Windows x64 Runtime: Naked Hooks on `0x04EE_4640` & `0x04EE_49C0` + Lock-Free Worker Pool
// =================================================================================================

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
mod runtime {
    use super::*;
    use core::ffi::c_void;
    use core::sync::atomic::AtomicBool;
    use viper_rt::{hooks, sys, win32};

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
    static ORIG_HAIR_CAP: AtomicUsize = AtomicUsize::new(0);
    static ORIG_HAIR_SPH: AtomicUsize = AtomicUsize::new(0);
    static GAME_BASE_CACHED: AtomicUsize = AtomicUsize::new(0);

    /// Permanent `MAX_WORKERS * BOUND_BYTES` `VirtualAlloc` scratch pool (never freed while game
    /// runs so synchronous reads after our stub returns always stay valid).
    static SCRATCH_POOL: AtomicUsize = AtomicUsize::new(0);
    /// Lock-free thread-ID -> scratch slot map (ZERO `thread_local!`, ZERO TLS!).
    static WORKER_TIDS: [AtomicU32; MAX_WORKERS] = [const { AtomicU32::new(0) }; MAX_WORKERS];

    static TARGETS: [HairTarget; MAX_TARGETS] = [const { HairTarget::empty() }; MAX_TARGETS];

    static SWAPS: AtomicU32 = AtomicU32::new(0);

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

    #[inline]
    fn rd<T: Copy>(addr: usize) -> Option<T> {
        if addr < 0x1_0000 || addr >= 0x0000_7FFF_FFFF_FFFF {
            return None;
        }
        let r = sys::query(addr)?;
        if !r.readable() {
            return None;
        }
        let end = r.base.checked_add(r.size)?;
        if addr.checked_add(core::mem::size_of::<T>())? > end {
            return None;
        }
        Some(unsafe { core::ptr::read_unaligned(addr as *const T) })
    }

    fn rd_bytes(addr: usize, out: &mut [u8]) -> bool {
        if addr < 0x1_0000 || addr >= 0x0000_7FFF_FFFF_FFFF {
            return false;
        }
        let Some(r) = sys::query(addr) else {
            return false;
        };
        if !r.readable() {
            return false;
        }
        let Some(end) = r.base.checked_add(r.size) else {
            return false;
        };
        if addr.checked_add(out.len()).is_none_or(|e| e > end) {
            return false;
        }
        unsafe {
            core::ptr::copy_nonoverlapping(addr as *const u8, out.as_mut_ptr(), out.len());
        }
        true
    }

    /// Lock-free check of the draw handler's equipped array (`[handler+0x150]` -> `+0x1C/+0x20`,
    /// stride `0x110`) for a worn hat (`0x9925C067`) or helmet (`0x119F1244`), with double-read
    /// stability verification matching `hairbound.inc::headwear`.
    fn headwear_slot(handler: usize) -> u32 {
        let Some(app) = rd::<usize>(handler + 0x150).filter(|&p| p >= 0x1_0000) else {
            return 0;
        };
        let Some(n) = rd::<u32>(app + 0x1C).filter(|&n| n > 0 && n <= 224) else {
            return 0;
        };
        let Some(pieces) = rd::<usize>(app + 0x20).filter(|&p| p >= 0x1_0000) else {
            return 0;
        };
        for i in 0..(n as usize) {
            let piece = pieces + i * 0x110;
            let Some(slot) = rd::<u32>(piece + 0x1C) else {
                return 0;
            };
            if slot != SLOT_HATS && slot != SLOT_HELMETS {
                continue;
            }
            let Some(item) = rd::<u32>(piece + 0x10) else {
                return 0;
            };
            if item == 0 || item == u32::MAX {
                continue;
            }
            // Re-verify pointers & item are unchanged to guard against concurrent outfit rebuilds.
            if rd::<usize>(handler + 0x150) == Some(app)
                && rd::<usize>(app + 0x20) == Some(pieces)
                && rd::<u32>(app + 0x1C) == Some(n)
                && rd::<u32>(piece + 0x1C) == Some(slot)
                && rd::<u32>(piece + 0x10) == Some(item)
            {
                return slot;
            }
            return 0;
        }
        0
    }

    extern "win64" fn hh_cb(r: *mut HhRegs) {
        if !ENABLED.load(Ordering::Acquire) || r.is_null() {
            return;
        }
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
        let pool = SCRATCH_POOL.load(Ordering::Acquire);
        if rbx < 0x1_0000 || pool == 0 {
            return;
        }
        let Some(ped) = rd::<usize>(rbx + 0x48).filter(|&p| p >= 0x1_0000) else {
            return;
        };
        // Fast O(1) check against tracked height-scaled protagonist targets (NPCs exit immediately!).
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
        let Some(handler) = rd::<usize>(ped + 0x28).filter(|&h| h >= 0x1_0000) else {
            return;
        };
        let size = TARGETS[matched_idx].get(ped, handler);
        if size == 0.0 {
            return;
        }
        let Some(wslot) = worker_slot() else {
            return;
        };
        let out_ptr = (pool + wslot * BOUND_BYTES) as *mut [u8; BOUND_BYTES];
        let out = unsafe { &mut *out_ptr };
        let cap = regs.rdx as usize;
        if !rd_bytes(cap, out) {
            return;
        }
        let worn = if kind == 2 { headwear_slot(handler) } else { 0 };
        if !scale_bound_in_place(out, kind, size, worn) {
            return;
        }
        regs.rdx = out_ptr as u64;
        SWAPS.fetch_add(1, Ordering::Relaxed);
    }

    #[unsafe(naked)]
    unsafe extern "system" fn hair_cap_stub() {
        core::arch::naked_asm!(
            "push rbx",
            "push rcx",
            "push rdx",
            "push r8",
            "push r9",
            "sub rsp, 0x20",
            "lea rcx, [rsp + 0x20]",
            "call {cb}",
            "add rsp, 0x20",
            "pop r9",
            "pop r8",
            "pop rdx",
            "pop rcx",
            "pop rbx",
            "jmp qword ptr [rip + {orig}]",
            cb = sym hh_cb,
            orig = sym ORIG_HAIR_CAP,
        );
    }

    #[unsafe(naked)]
    unsafe extern "system" fn hair_sph_stub() {
        core::arch::naked_asm!(
            "push rbx",
            "push rcx",
            "push rdx",
            "push r8",
            "push r9",
            "sub rsp, 0x20",
            "lea rcx, [rsp + 0x20]",
            "call {cb}",
            "add rsp, 0x20",
            "pop r9",
            "pop r8",
            "pop rdx",
            "pop rcx",
            "pop rbx",
            "jmp qword ptr [rip + {orig}]",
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

        // Allocate permanent `400 * 0x90`-byte scratch pool via PEB `VirtualAlloc`.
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

        // Strict stock-prologue install: if Modmee or another mod already patched either site,
        // `detour_prologue` returns Err and we skip gracefully with ZERO hook collision!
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
                "hair_hit: active (capsules={}, spheres={}, pool={}x{}B, zero-TLS)",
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

    pub fn publish_targets(entries: &[(usize, f32)]) {
        for (i, slot) in TARGETS.iter().enumerate() {
            if let Some(&(ped, eff_scale)) = entries.get(i) {
                let draw = if ped >= 0x1_0000 { rd::<usize>(ped + 0x28).unwrap_or(0) } else { 0 };
                slot.set_raw(ped, draw, eff_scale);
            } else {
                slot.set_raw(0, 0, 0.0);
            }
        }
    }

    pub fn shutdown() {
        ENABLED.store(false, Ordering::Release);
        for t in &TARGETS {
            t.set_raw(0, 0, 0.0);
        }
    }
}

#[cfg(not(all(target_os = "windows", target_arch = "x86_64")))]
mod runtime {
    pub fn install() {}
    pub fn publish_targets(_entries: &[(usize, f32)]) {}
    pub fn shutdown() {}
}

pub fn install() {
    runtime::install();
}

pub fn publish_targets(entries: &[(usize, f32)]) {
    runtime::publish_targets(entries);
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
    fn capsule_scales_radii_and_bbox_and_axial_only_with_headwear() {
        // Female head capsule bare (no hat) -> axial length +0x78 MUST stay untouched!
        let mut bare = make_capsule(0.095, 0.0775, 0.080);
        assert!(scale_bound_in_place(&mut bare, 2, 1.50, 0));
        assert!((read_f32(&bare, 0x70) - 0.095 * 1.50).abs() < 1e-5);
        assert!((read_f32(&bare, 0x74) - 0.0775 * 1.50).abs() < 1e-5);
        assert!((read_f32(&bare, 0x78) - 0.080).abs() < 1e-6);

        // Female head capsule WITH hat -> axial length +0x78 MUST scale!
        let mut hatted = make_capsule(0.095, 0.0775, 0.080);
        assert!(scale_bound_in_place(&mut hatted, 2, 1.50, SLOT_HATS));
        assert!((read_f32(&hatted, 0x78) - 0.080 * 1.50).abs() < 1e-5);

        // Non-head capsule WITH hat -> axial length +0x78 stays untouched!
        let mut torso = make_capsule(0.120, 0.110, 0.250);
        assert!(scale_bound_in_place(&mut torso, 2, 0.65, SLOT_HELMETS));
        assert!((read_f32(&torso, 0x70) - 0.120 * 0.65).abs() < 1e-5);
        assert!((read_f32(&torso, 0x78) - 0.250).abs() < 1e-6);
    }

    #[test]
    fn sphere_scales_and_vanilla_skips() {
        let mut sph = make_sphere(0.11);
        assert!(!scale_bound_in_place(&mut sph, 1, 1.00, 0));
        assert!(scale_bound_in_place(&mut sph, 1, 1.75, 0));
        assert!((read_f32(&sph, 0x2C) - 0.11 * 1.75).abs() < 1e-5);
        assert!((read_f32(&sph, 0x14) - 0.11 * 1.75).abs() < 1e-5);
        assert!((read_f32(&sph, 0x20) - 0.11 * 1.75).abs() < 1e-5);
    }

    #[test]
    fn target_seqlock_roundtrip_and_vanilla_clears() {
        let t = HairTarget::empty();
        t.set_raw(0x1000_0000, 0x2000_0000, 1.35);
        assert!((t.get(0x1000_0000, 0x2000_0000) - 1.35).abs() < 1e-5);
        assert_eq!(t.get(0x1000_0000, 0x3000_0000), 0.0);
        t.set_raw(0x1000_0000, 0x2000_0000, 1.00);
        assert_eq!(t.get(0x1000_0000, 0x2000_0000), 0.0);
    }
}
