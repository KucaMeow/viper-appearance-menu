//! Test: while a copy of a model loads, its texture names are looked up as names of our own pool.
//!
//! Every texture name a model holds is turned into a handle by RVA 0x4F66AC0 (key in `rcx`) when
//! the model loads. The function's start is replaced: our stub maps the key, then runs the
//! function's first instructions itself (the last of them reads a flag through `rip`, which is
//! rebuilt with an absolute address) and goes on behind them.

use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};

use viper_rt::hooks;

const LOOKUP: u32 = 0x04F6_6AC0;
/// The pushes and `cmp byte ptr [rip+..], 0`.
const BYTES: [u8; 19] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x80, 0x3d, 0x45, 0x74, 0x33, 0x04, 0x00];
/// The flag that `cmp` reads, and where the function goes on.
const FLAG: u32 = 0x0929_DF18;
const RESUME: u32 = 0x04F6_6AD3;

static FLAG_AT: AtomicUsize = AtomicUsize::new(0);
static RESUME_AT: AtomicUsize = AtomicUsize::new(0);
static ON: AtomicBool = AtomicBool::new(false);
const MOST: usize = 8;
#[allow(clippy::declare_interior_mutable_const)]
const ZERO: AtomicU64 = AtomicU64::new(0);
static FROM: [AtomicU64; MOST] = [ZERO; MOST];
static TO: [AtomicU64; MOST] = [ZERO; MOST];
static SAID: AtomicUsize = AtomicUsize::new(0);
static SEEN: AtomicUsize = AtomicUsize::new(0);

#[unsafe(naked)]
unsafe extern "system" fn stub() {
    core::arch::naked_asm!(
        "push rdx",
        "push r8",
        "push r9",
        "push r10",
        "push r11",
        "sub rsp, 0x80",
        "movdqu xmmword ptr [rsp + 0x20], xmm0",
        "movdqu xmmword ptr [rsp + 0x30], xmm1",
        "movdqu xmmword ptr [rsp + 0x40], xmm2",
        "movdqu xmmword ptr [rsp + 0x50], xmm3",
        "movdqu xmmword ptr [rsp + 0x60], xmm4",
        "movdqu xmmword ptr [rsp + 0x70], xmm5",
        "lea rdx, [rsp + 0xA8]",
        "call {map}",
        "movdqu xmm0, xmmword ptr [rsp + 0x20]",
        "movdqu xmm1, xmmword ptr [rsp + 0x30]",
        "movdqu xmm2, xmmword ptr [rsp + 0x40]",
        "movdqu xmm3, xmmword ptr [rsp + 0x50]",
        "movdqu xmm4, xmmword ptr [rsp + 0x60]",
        "movdqu xmm5, xmmword ptr [rsp + 0x70]",
        "add rsp, 0x80",
        "pop r11",
        "pop r10",
        "pop r9",
        "pop r8",
        "pop rdx",
        "mov rcx, rax",
        "push r15",
        "push r14",
        "push r13",
        "push r12",
        "push rsi",
        "push rdi",
        "push rbp",
        "push rbx",
        "mov rax, qword ptr [rip + {flag}]",
        "cmp byte ptr [rax], 0",
        "jmp qword ptr [rip + {resume}]",
        map = sym map,
        flag = sym FLAG_AT,
        resume = sym RESUME_AT,
    );
}

extern "system" fn map(key: u64, stack: *const usize) -> u64 {
    if !ON.load(Relaxed) {
        return key;
    }
    // Test: every key looked up while the copies load.
    if SEEN.fetch_add(1, Relaxed) < 80 {
        viper::log!("remap: looked up {key:016X}");
    }
    for i in 0..MOST {
        if FROM[i].load(Relaxed) == key && key != 0 {
            let to = TO[i].load(Relaxed);
            // Test: who asks, as code addresses found on the stack.
            if SAID.load(Relaxed) < 3 {
                let (lo, hi) = (hooks::game_base(), hooks::game_base() + hooks::game_size());
                let mut found = alloc::vec::Vec::new();
                for k in 0..64 {
                    // SAFETY: the stack of the thread that called the hooked function.
                    let v = unsafe { *stack.add(k) };
                    if v > lo + 0x1000 && v < hi && found.len() < 12 {
                        found.push(v - lo);
                    }
                }
                viper::log!("remap: {key:016X} asked from {found:X?}");
            }
            if SAID.fetch_add(1, Relaxed) < 20 {
                viper::log!("remap: texture {key:016X} -> {to:016X}");
            }
            return to;
        }
    }
    key
}

/// Puts the hook in once.
pub fn start() -> bool {
    if RESUME_AT.load(Relaxed) != 0 {
        return true;
    }
    let base = hooks::game_base();
    FLAG_AT.store(base + FLAG as usize, Relaxed);
    RESUME_AT.store(base + RESUME as usize, Relaxed);
    // SAFETY: the bytes are checked first; the stub does what they did and goes on behind them.
    let r = unsafe { hooks::detour_prologue(base, hooks::game_size(), LOOKUP, &BYTES, stub as *const c_void, None) };
    viper::log!("remap: {}", if r.is_ok() { "hooked" } else { "not hooked" });
    r.is_ok()
}

/// From now on (while on) `from` is looked up as `to`.
pub fn set(from: u64, to: u64) {
    for i in 0..MOST {
        if FROM[i].load(Relaxed) == from || FROM[i].load(Relaxed) == 0 {
            TO[i].store(to, Relaxed);
            FROM[i].store(from, Relaxed);
            return;
        }
    }
}

pub fn on(yes: bool) {
    ON.store(yes, Relaxed);
}
