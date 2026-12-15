//! Test: adds a texture pool of our own through the game's own call, the one packs use.
//!
//! RVA 0x1ACD760(name) takes the texture database lock, opens `<name>.ttpf` and registers its
//! textures (page table at RVA 0x929CF20).

use core::sync::atomic::{AtomicBool, Ordering::Relaxed};

use viper_rt::engine::rd;
use viper_rt::link::game_addr;

const ADD_POOL: u32 = 0x01AC_D760;
const PAGES: u32 = 0x0929_CF20;
const MOST: usize = 256;
static DONE: AtomicBool = AtomicBool::new(false);

fn pools() -> usize {
    let t = game_addr(PAGES);
    // SAFETY: a table in the game's image.
    (0..MOST).filter(|&i| unsafe { rd::<usize>(t + i * 8) } != 0).count()
}

/// Adds `name` (without ".ttpf") once.
pub fn add(name: &str) {
    if DONE.swap(true, Relaxed) {
        return;
    }
    let mut c = alloc::vec::Vec::from(name.as_bytes());
    c.resize(0x100, 0);
    let before = pools();
    // SAFETY: the game's own function, called with a C string as packs do.
    let ok = unsafe {
        let f: extern "system" fn(*const u8) -> u8 = core::mem::transmute(game_addr(ADD_POOL));
        f(c.as_ptr())
    };
    viper::log!("pools: add {name}: {ok}, pools {before} -> {}", pools());
}
