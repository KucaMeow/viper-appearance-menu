//! Native SFW Plugin Host (`mods\bbc\*.dll`) + Embedded SFW Studio Bundle Sync — zero `xinput1_4.dll` proxy required!
//!
//! Embeds the compressed SFW Appearance Studio bundle (`bbc_sfw.dll`, `vi_body.dll`, `lucia_emotes.dll`,
//! Lucia Emotes solo `.panim` poses, and VI Body Studio starter presets) directly inside
//! `viper_appearance_menu.dll` (`src/bbc_bundle.rs`), keeps `<mods\bbc>` automatically synced via
//! exact length + CRC32 verification (zero writes & zero decompression on steady-state launches),
//! and initializes each plugin via `bbc_mod_init(title_base, title_tls_index)`.
//!
//! If an optional companion add-on has already loaded `bbc_mods.dll`, Appearance Menu skips
//! `bbc_sfw.dll` automatically and attaches `vi_body.dll` + `lucia_emotes.dll` cleanly onto it.
//!
//! Strict VIper PE compliance:
//! - `#![no_std]` + `alloc` only.
//! - ZERO static imports (`imports=0`, `ep=0`, `tls=False`, `VIPER_LINK` exported):
//!   all Win32 APIs are resolved dynamically from `kernel32.dll` via `viper_rt::win32::resolve_proc`.
//! - Safe coexistence with external loaders: checks `GetModuleHandleW(dll_name)`
//!   before extracting or calling `LoadLibraryW` so already-loaded DLLs are skipped cleanly
//!   with zero double-init.
//! - Developer/user override escape hatch: drop an empty `bbc_override.txt` (or `.bbc_override`)
//!   inside `mods\bbc\` or set `bbc_bundled = false` in `viper_appearance_menu.toml` to load
//!   custom external DLLs untouched.

use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

static RAN: AtomicBool = AtomicBool::new(false);
static VI_BODY_EXT_MENU_STATE: AtomicBool = AtomicBool::new(false);
static EXT_YIELD_INTIMACY_STATE: AtomicBool = AtomicBool::new(true);
static EXT_ALIGN_YIELDING: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(false)];
static EXT_SLOT_SCALE_X1000: [AtomicU32; 2] = [AtomicU32::new(1000), AtomicU32::new(1000)];
static EXT_MALE_GENITAL_LEN_X1000: AtomicU32 = AtomicU32::new(1000);
static EXT_MALE_GENITAL_GIRTH_X1000: AtomicU32 = AtomicU32::new(1000);
static EXT_FEMALE_GENITAL_EQUIPPED: AtomicBool = AtomicBool::new(false);
static FN_VI_BODY_SET_EXT_MENU_OPEN: AtomicUsize = AtomicUsize::new(0);
static FN_VI_BODY_NOTIFY_EXT_EDIT: AtomicUsize = AtomicUsize::new(0);
static FN_BBC_MODS_SET_EXT_MENU_OPEN: AtomicUsize = AtomicUsize::new(0);

/// Returns `true` once `bbc_host::install` has executed.
pub fn has_ran() -> bool {
    RAN.load(Ordering::Acquire)
}

/// Returns `true` when Appearance Menu is open or previewing an item.
pub fn menu_or_preview_open() -> bool {
    VI_BODY_EXT_MENU_STATE.load(Ordering::Acquire)
}

/// Returns `true` when the `"Reset scale during intimacy"` toggle is ON.
pub fn yield_in_intimacy_enabled() -> bool {
    EXT_YIELD_INTIMACY_STATE.load(Ordering::Acquire)
}

/// Returns `true` when a companion add-on is actively requesting scale yield for `slot`.
pub fn external_yield_active(slot: usize) -> bool {
    slot < 2
        && EXT_YIELD_INTIMACY_STATE.load(Ordering::Acquire)
        && EXT_ALIGN_YIELDING[slot].load(Ordering::Acquire)
}

/// Publishes the current desired body scale multiplier for `slot` (`0` = Jason, `1` = Lucia).
pub fn set_external_slot_scale(slot: usize, scale: f32) {
    if slot >= 2 {
        return;
    }
    let clamped = scale.clamp(0.50, 2.00);
    let x1000 = (clamped * 1000.0 + 0.5) as u32;
    EXT_SLOT_SCALE_X1000[slot].store(x1000, Ordering::Release);
}

/// Reads the current desired body scale multiplier for `slot`.
pub fn external_slot_scale(slot: usize) -> f32 {
    if slot >= 2 {
        return 1.0;
    }
    EXT_SLOT_SCALE_X1000[slot].load(Ordering::Acquire) as f32 * 0.001
}

/// Publishes Jason's active male genital length & girth scale multipliers (`0.40..=2.50`, `1.0` = vanilla)
/// for read-only consumption by companion add-ons via `am_get_state`.
pub fn set_external_male_genital_scales(length: f32, girth: f32) {
    let l = if length.is_finite() { length.clamp(0.40, 2.50) } else { 1.0 };
    let g = if girth.is_finite() { girth.clamp(0.40, 2.50) } else { 1.0 };
    EXT_MALE_GENITAL_LEN_X1000.store((l * 1000.0 + 0.5) as u32, Ordering::Release);
    EXT_MALE_GENITAL_GIRTH_X1000.store((g * 1000.0 + 0.5) as u32, Ordering::Release);
}

/// Reads Jason's active male genital `(length_scale, girth_scale)` multipliers.
pub fn external_male_genital_scales() -> (f32, f32) {
    (
        EXT_MALE_GENITAL_LEN_X1000.load(Ordering::Acquire) as f32 * 0.001,
        EXT_MALE_GENITAL_GIRTH_X1000.load(Ordering::Acquire) as f32 * 0.001,
    )
}

/// Publishes whether the female protagonist currently has a `bodygenitals` / `bodygenitals2` piece equipped.
pub fn set_external_female_genital_equipped(equipped: bool) {
    EXT_FEMALE_GENITAL_EQUIPPED.store(equipped, Ordering::Release);
}

/// Reads whether the female protagonist currently has a `bodygenitals` / `bodygenitals2` piece equipped.
pub fn external_female_genital_equipped() -> bool {
    EXT_FEMALE_GENITAL_EQUIPPED.load(Ordering::Acquire)
}

/// C-ABI state export read by companion add-ons:
/// - bit 0 (`0x1`): Appearance Menu is currently open or previewing an item
/// - bit 1 (`0x2`): `"Reset scale during intimacy"` toggle is ON
#[unsafe(no_mangle)]
pub extern "C" fn am_get_external_state() -> u32 {
    let mut bits = 0u32;
    if VI_BODY_EXT_MENU_STATE.load(Ordering::Acquire) {
        bits |= 1;
    }
    if EXT_YIELD_INTIMACY_STATE.load(Ordering::Acquire) {
        bits |= 2;
    }
    bits
}

/// C-ABI export returning the desired body scale multiplier (`0.50..=2.00`) for `slot`.
#[unsafe(no_mangle)]
pub extern "C" fn am_get_slot_scale(slot: u32) -> f32 {
    external_slot_scale(slot as usize)
}

/// C-ABI coordination export allowing a companion add-on to push live manual + auto alignment
/// offsets (in mm) and intimacy yield/car-scene flags directly into Appearance Menu's height
/// pipeline in one atomic pass (zero double-hooks on `0x04DA_5740`).
///
/// `flags`:
/// - bit 0 (`0x1`): `yielding` (temporarily yield custom scale to `1.00x`)
/// - bit 1 (`0x2`): `in_car_scene` (disable foot-grounding Z shift during seated car scenes)
#[unsafe(no_mangle)]
pub extern "C" fn am_set_external_align(
    slot: u32,
    mx: i32,
    my: i32,
    mz: i32,
    ax: i32,
    ay: i32,
    az: i32,
    flags: u32,
) {
    let sl = slot as usize;
    if sl >= 2 {
        return;
    }
    crate::height::set_align_axis_mm(sl, 0, mx);
    crate::height::set_align_axis_mm(sl, 1, my);
    crate::height::set_align_axis_mm(sl, 2, mz);
    crate::height::set_auto_align_mm(sl, [ax, ay, az]);
    let req_yield = (flags & 1) != 0;
    EXT_ALIGN_YIELDING[sl].store(req_yield, Ordering::Release);
    let want_yield = req_yield && EXT_YIELD_INTIMACY_STATE.load(Ordering::Acquire);
    crate::height::set_slot_yielding(sl, want_yield);
    crate::height::set_external_in_car(sl, (flags & 2) != 0);
}

pub fn set_external_yield_state(yield_on: bool) {
    EXT_YIELD_INTIMACY_STATE.store(yield_on, Ordering::Release);
    if !yield_on {
        EXT_ALIGN_YIELDING[0].store(false, Ordering::Release);
        EXT_ALIGN_YIELDING[1].store(false, Ordering::Release);
        crate::height::set_slot_yielding(0, false);
        crate::height::set_slot_yielding(1, false);
    }
}

fn plugin_priority(name_lower: &str) -> u8 {
    match name_lower {
        "bbc_sfw.dll" => 0,
        "vi_body.dll" => 1,
        "lucia_emotes.dll" => 2,
        "salon_plus.dll" => 3,
        "mandy_overhaul.dll" => 4,
        _ => 10,
    }
}

/// Deduplicates `(name_lower, full_path)` entries by lowercase filename (preserving first-found
/// directory priority), filters out conflicting or companion-owned plugins (`bbc_mods.dll` is
/// owned exclusively by the companion add-on; `salon_plus.dll` fights AM hair; standalone
/// `mandy_overhaul.dll` is skipped whenever `bbc_sfw.dll` is present), and sorts into deterministic
/// SFW init order:
/// 1. `bbc_sfw.dll` (SFW Character Swap Lucia/Mandy/Vicki + Mod Settings SDK; skipped if companion `bbc_mods.dll` is already loaded!)
/// 2. `vi_body.dll` (Body Studio + VICBBE)
/// 3. `lucia_emotes.dll` (Lucia Emotes)
/// 4. `mandy_overhaul.dll` (only when `bbc_sfw.dll` is absent)
/// 5. Any other `*.dll` sorted lexicographically by lowercase filename.
pub fn order_plugin_candidates(paths: Vec<(String, String)>) -> Vec<(String, String)> {
    let mut deduped: Vec<(String, String)> = Vec::new();
    for (name_lower, full_path) in paths {
        if name_lower.is_empty() || !name_lower.ends_with(".dll") {
            continue;
        }
        if !deduped.iter().any(|(existing, _)| existing == &name_lower) {
            deduped.push((name_lower, full_path));
        }
    }
    deduped.retain(|(n, _)| n != "salon_plus.dll" && n != "bbc_mods.dll");
    let has_bbc_sfw = deduped.iter().any(|(n, _)| n == "bbc_sfw.dll");
    if has_bbc_sfw {
        deduped.retain(|(n, _)| n != "mandy_overhaul.dll");
    }
    deduped.sort_by(|(a, _), (b, _)| {
        plugin_priority(a)
            .cmp(&plugin_priority(b))
            .then_with(|| a.cmp(b))
    });
    deduped
}

fn trim_trailing_sep(s: &str) -> &str {
    s.trim_end_matches(|c| c == '\\' || c == '/')
}

fn parent_dir(path: &str) -> Option<&str> {
    let trimmed = trim_trailing_sep(path);
    let idx = trimmed.rfind(|c| c == '\\' || c == '/')?;
    let p = &trimmed[..idx];
    (!p.is_empty()).then_some(p)
}

fn file_name_lower(path: &str) -> String {
    let trimmed = trim_trailing_sep(path);
    let name = match trimmed.rfind(|c| c == '\\' || c == '/') {
        Some(i) => &trimmed[i + 1..],
        None => trimmed,
    };
    name.to_ascii_lowercase()
}

fn push_unique_dir(out: &mut Vec<String>, dir: String) {
    let clean = trim_trailing_sep(&dir);
    if clean.is_empty() {
        return;
    }
    if !out.iter().any(|existing| existing.eq_ignore_ascii_case(clean)) {
        out.push(String::from(clean));
    }
}

/// Builds the ordered, deduplicated list of `mods\bbc` directories to search for BBC plugins:
/// 1. `<VIPER_MODS_DIR>\bbc` (if set)
/// 2. `<LOCALAPPDATA>\VIper\mods\bbc` (standard VIper Launcher mods folder)
/// 3. `<runtime_exe_dir>\mods\bbc` (and `<parent>\mods\bbc` when runtime lives in `bin\` or `runtime\`)
/// 4. `<cwd>\mods\bbc` (game / portable VIper folder)
pub fn candidate_bbc_dirs(
    viper_mods_dir: Option<&str>,
    local_appdata: Option<&str>,
    exe_dir: Option<&str>,
    cwd: Option<&str>,
) -> Vec<String> {
    let mut dirs = Vec::new();
    if let Some(m) = viper_mods_dir.map(trim_trailing_sep).filter(|s| !s.is_empty()) {
        let mut p = String::from(m);
        p.push_str("\\bbc");
        push_unique_dir(&mut dirs, p);
    }
    if let Some(la) = local_appdata.map(trim_trailing_sep).filter(|s| !s.is_empty()) {
        let mut p = String::from(la);
        p.push_str("\\VIper\\mods\\bbc");
        push_unique_dir(&mut dirs, p);
    }
    if let Some(ed) = exe_dir.map(trim_trailing_sep).filter(|s| !s.is_empty()) {
        let mut p = String::from(ed);
        p.push_str("\\mods\\bbc");
        push_unique_dir(&mut dirs, p);
        let tail = file_name_lower(ed);
        if tail == "bin" || tail == "runtime" {
            if let Some(parent) = parent_dir(ed) {
                let mut pp = String::from(parent);
                pp.push_str("\\mods\\bbc");
                push_unique_dir(&mut dirs, pp);
            }
        }
    }
    if let Some(c) = cwd.map(trim_trailing_sep).filter(|s| !s.is_empty()) {
        let mut p = String::from(c);
        p.push_str("\\mods\\bbc");
        push_unique_dir(&mut dirs, p);
    }
    dirs
}

/// Verified GTA VI 1.0.2.1 static `_tls_index` global (`viper_rt::layout::game::GAME_TLS_INDEX`).
/// Used as fallback when `larp_loader::tls::redirect` zeroes `IMAGE_TLS_DIRECTORY64.AddressOfIndex`
/// before VIper mods run.
pub const GAME_TLS_INDEX_RVA: usize = 0x06E0_8B2C;

/// Reads `SizeOfImage` from a mapped PE32+ image header, returning `0` if invalid.
unsafe fn read_pe32_plus_size_of_image(base: usize) -> usize {
    if base < 0x10000 {
        return 0;
    }
    if (base as *const u16).read_unaligned() != 0x5A4D {
        return 0;
    }
    let pe_off = ((base + 0x3C) as *const u32).read_unaligned() as usize;
    if pe_off > 0x1000 || ((base + pe_off) as *const u32).read_unaligned() != 0x0000_4550 {
        return 0;
    }
    let opt_magic = ((base + pe_off + 24) as *const u16).read_unaligned();
    if opt_magic != 0x020B {
        return 0;
    }
    ((base + pe_off + 24 + 56) as *const u32).read_unaligned() as usize
}

/// Reads the title image's static TLS index from PE32+ `DataDirectory[9]` (`IMAGE_TLS_DIRECTORY64`),
/// matching `bbc-mods/loader/src/lib.rs`.
///
/// # Safety
/// `base` must point to a mapped PE32+ image whose full `SizeOfImage` bytes are readable.
pub unsafe fn read_title_tls_index_from_pe(base: usize) -> u32 {
    let size_of_image = read_pe32_plus_size_of_image(base);
    if size_of_image == 0 {
        return u32::MAX;
    }
    let pe_off = ((base + 0x3C) as *const u32).read_unaligned() as usize;
    let num_dirs = ((base + pe_off + 24 + 108) as *const u32).read_unaligned();
    if num_dirs <= 9 {
        return u32::MAX;
    }
    let tls_dir_rva = ((base + pe_off + 24 + 112 + 9 * 8) as *const u32).read_unaligned() as usize;
    if tls_dir_rva != 0 && tls_dir_rva + 24 <= size_of_image {
        let index_ptr = ((base + tls_dir_rva + 16) as *const usize).read_unaligned();
        if index_ptr >= base && index_ptr + 4 <= base + size_of_image {
            return (index_ptr as *const u32).read_unaligned();
        }
    }
    u32::MAX
}

/// Resolves the mapped title's TLS index, falling back to `base + fallback_rva` (`GAME_TLS_INDEX`
/// `0x06E0_8B2C`) whenever `larp_loader::tls::redirect` has zeroed `IMAGE_TLS_DIRECTORY64.AddressOfIndex`
/// (or left the PE TLS cell at `0` / invalid).
///
/// Returns `(tls_index, source)` where `source` is `"pe"`, `"GAME_TLS_INDEX"`, or `"none"`.
///
/// # Safety
/// `base` must point to a mapped PE32+ image whose full `SizeOfImage` bytes are readable.
pub unsafe fn resolve_title_tls_index_with_rva(base: usize, fallback_rva: usize) -> (u32, &'static str) {
    let pe_idx = read_title_tls_index_from_pe(base);
    if pe_idx != u32::MAX && pe_idx != 0 && pe_idx < 64 {
        return (pe_idx, "pe");
    }
    let size_of_image = read_pe32_plus_size_of_image(base);
    if fallback_rva != 0 && fallback_rva.saturating_add(4) <= size_of_image {
        let g_idx = ((base + fallback_rva) as *const u32).read_unaligned();
        if g_idx != u32::MAX && g_idx < 64 {
            return (g_idx, "GAME_TLS_INDEX");
        }
    }
    if pe_idx != u32::MAX && pe_idx < 64 {
        return (pe_idx, "pe");
    }
    (u32::MAX, "none")
}

/// Resolves the mapped GTA VI `1.0.2.1` title TLS index using PE TLS directory + `GAME_TLS_INDEX`
/// (`0x06E0_8B2C`) fallback.
///
/// # Safety
/// `base` must point to the mapped `game_scarlett_master.exe` PE32+ image.
pub unsafe fn resolve_title_tls_index(base: usize) -> (u32, &'static str) {
    resolve_title_tls_index_with_rva(base, GAME_TLS_INDEX_RVA)
}

#[cfg(all(not(test), target_os = "windows", target_arch = "x86_64"))]
mod runtime {
    use super::*;
    use core::ffi::c_void;
    use viper_rt::win32;

    const INVALID_HANDLE_VALUE: *mut c_void = (-1isize) as *mut c_void;
    const INVALID_FILE_ATTRIBUTES: u32 = u32::MAX;
    const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
    const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;
    const GENERIC_READ: u32 = 0x8000_0000;
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const FILE_SHARE_READ: u32 = 0x1;
    const FILE_SHARE_WRITE: u32 = 0x2;
    const FILE_SHARE_DELETE: u32 = 0x4;
    const OPEN_EXISTING: u32 = 3;
    const CREATE_ALWAYS: u32 = 2;
    const MOVEFILE_REPLACE_EXISTING: u32 = 0x1;
    const MOVEFILE_WRITE_THROUGH: u32 = 0x8;

    #[repr(C)]
    struct Win32FindDataW {
        file_attributes: u32,
        creation_time: [u32; 2],
        last_access_time: [u32; 2],
        last_write_time: [u32; 2],
        file_size_high: u32,
        file_size_low: u32,
        reserved0: u32,
        reserved1: u32,
        file_name: [u16; 260],
        alternate_file_name: [u16; 14],
    }

    struct Kernel32Api {
        get_module_handle_w: unsafe extern "system" fn(*const u16) -> *mut c_void,
        get_module_file_name_w: unsafe extern "system" fn(*mut c_void, *mut u16, u32) -> u32,
        get_current_directory_w: unsafe extern "system" fn(u32, *mut u16) -> u32,
        load_library_w: unsafe extern "system" fn(*const u16) -> *mut c_void,
        get_proc_address: unsafe extern "system" fn(*mut c_void, *const u8) -> *const c_void,
        find_first_file_w: unsafe extern "system" fn(*const u16, *mut Win32FindDataW) -> *mut c_void,
        find_next_file_w: unsafe extern "system" fn(*mut c_void, *mut Win32FindDataW) -> i32,
        find_close: unsafe extern "system" fn(*mut c_void) -> i32,
        get_last_error: unsafe extern "system" fn() -> u32,
        get_file_attributes_w: unsafe extern "system" fn(*const u16) -> u32,
        create_directory_w: unsafe extern "system" fn(*const u16, *const c_void) -> i32,
        create_file_w: unsafe extern "system" fn(
            *const u16,
            u32,
            u32,
            *const c_void,
            u32,
            u32,
            *mut c_void,
        ) -> *mut c_void,
        read_file: unsafe extern "system" fn(*mut c_void, *mut u8, u32, *mut u32, *mut c_void) -> i32,
        write_file: unsafe extern "system" fn(*mut c_void, *const u8, u32, *mut u32, *mut c_void) -> i32,
        get_file_size_ex: unsafe extern "system" fn(*mut c_void, *mut i64) -> i32,
        close_handle: unsafe extern "system" fn(*mut c_void) -> i32,
        move_file_ex_w: unsafe extern "system" fn(*const u16, *const u16, u32) -> i32,
        delete_file_w: unsafe extern "system" fn(*const u16) -> i32,
    }

    unsafe fn resolve_k32() -> Option<Kernel32Api> {
        Some(Kernel32Api {
            get_module_handle_w: core::mem::transmute(win32::resolve_proc("kernel32.dll", "GetModuleHandleW")?),
            get_module_file_name_w: core::mem::transmute(win32::resolve_proc("kernel32.dll", "GetModuleFileNameW")?),
            get_current_directory_w: core::mem::transmute(win32::resolve_proc("kernel32.dll", "GetCurrentDirectoryW")?),
            load_library_w: core::mem::transmute(win32::resolve_proc("kernel32.dll", "LoadLibraryW")?),
            get_proc_address: core::mem::transmute(win32::resolve_proc("kernel32.dll", "GetProcAddress")?),
            find_first_file_w: core::mem::transmute(win32::resolve_proc("kernel32.dll", "FindFirstFileW")?),
            find_next_file_w: core::mem::transmute(win32::resolve_proc("kernel32.dll", "FindNextFileW")?),
            find_close: core::mem::transmute(win32::resolve_proc("kernel32.dll", "FindClose")?),
            get_last_error: core::mem::transmute(win32::resolve_proc("kernel32.dll", "GetLastError")?),
            get_file_attributes_w: core::mem::transmute(win32::resolve_proc("kernel32.dll", "GetFileAttributesW")?),
            create_directory_w: core::mem::transmute(win32::resolve_proc("kernel32.dll", "CreateDirectoryW")?),
            create_file_w: core::mem::transmute(win32::resolve_proc("kernel32.dll", "CreateFileW")?),
            read_file: core::mem::transmute(win32::resolve_proc("kernel32.dll", "ReadFile")?),
            write_file: core::mem::transmute(win32::resolve_proc("kernel32.dll", "WriteFile")?),
            get_file_size_ex: core::mem::transmute(win32::resolve_proc("kernel32.dll", "GetFileSizeEx")?),
            close_handle: core::mem::transmute(win32::resolve_proc("kernel32.dll", "CloseHandle")?),
            move_file_ex_w: core::mem::transmute(win32::resolve_proc("kernel32.dll", "MoveFileExW")?),
            delete_file_w: core::mem::transmute(win32::resolve_proc("kernel32.dll", "DeleteFileW")?),
        })
    }

    fn to_wide_nul(s: &str) -> Vec<u16> {
        let mut out: Vec<u16> = s.encode_utf16().collect();
        out.push(0);
        out
    }

    fn utf16_to_string(slice: &[u16]) -> String {
        let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
        let mut s = String::with_capacity(end);
        for c in core::char::decode_utf16(slice[..end].iter().copied()) {
            if let Ok(ch) = c {
                s.push(ch);
            }
        }
        s
    }

    fn exe_dir(k32: &Kernel32Api) -> Option<String> {
        let mut buf = [0u16; 1024];
        let n = unsafe { (k32.get_module_file_name_w)(core::ptr::null_mut(), buf.as_mut_ptr(), buf.len() as u32) } as usize;
        if n == 0 || n >= buf.len() {
            return None;
        }
        let full = utf16_to_string(&buf[..n]);
        parent_dir(&full).map(String::from)
    }

    fn current_dir(k32: &Kernel32Api) -> Option<String> {
        let mut buf = [0u16; 1024];
        let n = unsafe { (k32.get_current_directory_w)(buf.len() as u32, buf.as_mut_ptr()) } as usize;
        if n == 0 || n >= buf.len() {
            return None;
        }
        Some(utf16_to_string(&buf[..n]))
    }

    fn scan_dlls_in_dir(k32: &Kernel32Api, dir: &str, out: &mut Vec<(String, String)>) {
        let mut pattern = String::from(trim_trailing_sep(dir));
        pattern.push_str("\\*.dll");
        let wide_pat = to_wide_nul(&pattern);
        let mut data = core::mem::MaybeUninit::<Win32FindDataW>::zeroed();
        let h = unsafe { (k32.find_first_file_w)(wide_pat.as_ptr(), data.as_mut_ptr()) };
        if h.is_null() || h == INVALID_HANDLE_VALUE {
            return;
        }
        loop {
            let d = unsafe { &*data.as_ptr() };
            if (d.file_attributes & FILE_ATTRIBUTE_DIRECTORY) == 0 {
                let name = utf16_to_string(&d.file_name);
                let name_lower = name.to_ascii_lowercase();
                if name_lower.ends_with(".dll") {
                    let mut full = String::from(trim_trailing_sep(dir));
                    full.push('\\');
                    full.push_str(&name);
                    out.push((name_lower, full));
                }
            }
            if unsafe { (k32.find_next_file_w)(h, data.as_mut_ptr()) } == 0 {
                break;
            }
        }
        unsafe { (k32.find_close)(h) };
    }

    fn dir_exists(k32: &Kernel32Api, path: &str) -> bool {
        let w = to_wide_nul(path);
        let attr = unsafe { (k32.get_file_attributes_w)(w.as_ptr()) };
        attr != INVALID_FILE_ATTRIBUTES && (attr & FILE_ATTRIBUTE_DIRECTORY) != 0
    }

    fn file_exists(k32: &Kernel32Api, path: &str) -> bool {
        let w = to_wide_nul(path);
        let attr = unsafe { (k32.get_file_attributes_w)(w.as_ptr()) };
        attr != INVALID_FILE_ATTRIBUTES && (attr & FILE_ATTRIBUTE_DIRECTORY) == 0
    }

    fn create_dir_all(k32: &Kernel32Api, path: &str) {
        let clean = trim_trailing_sep(path);
        if clean.is_empty() || dir_exists(k32, clean) {
            return;
        }
        let mut cur = String::with_capacity(clean.len());
        let bytes = clean.as_bytes();
        let mut i = 0usize;
        // Preserve drive prefix (`C:\`) or UNC prefix (`\\server\share`)
        if bytes.len() >= 2 && bytes[1] == b':' {
            cur.push_str(&clean[..2]);
            i = 2;
        } else if bytes.len() >= 2 && bytes[0] == b'\\' && bytes[1] == b'\\' {
            cur.push_str("\\\\");
            i = 2;
        }
        for part in clean[i..].split(['\\', '/']).filter(|p| !p.is_empty()) {
            if !cur.is_empty() && !cur.ends_with('\\') {
                cur.push('\\');
            }
            cur.push_str(part);
            if !dir_exists(k32, &cur) {
                let w = to_wide_nul(&cur);
                unsafe { (k32.create_directory_w)(w.as_ptr(), core::ptr::null()) };
            }
        }
    }

    fn file_matches_crc32(k32: &Kernel32Api, path: &str, expected_len: u32, expected_crc32: u32) -> bool {
        let w = to_wide_nul(path);
        let h = unsafe {
            (k32.create_file_w)(
                w.as_ptr(),
                GENERIC_READ,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                core::ptr::null(),
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                core::ptr::null_mut(),
            )
        };
        if h.is_null() || h == INVALID_HANDLE_VALUE {
            return false;
        }
        let mut size: i64 = 0;
        let size_ok = unsafe { (k32.get_file_size_ex)(h, &mut size) } != 0;
        if !size_ok || size != expected_len as i64 {
            unsafe { (k32.close_handle)(h) };
            return false;
        }
        let mut crc = 0xFFFF_FFFFu32;
        let mut buf = [0u8; 32 * 1024];
        let mut total = 0u64;
        loop {
            let mut got = 0u32;
            let ok = unsafe {
                (k32.read_file)(
                    h,
                    buf.as_mut_ptr(),
                    buf.len() as u32,
                    &mut got,
                    core::ptr::null_mut(),
                )
            };
            if ok == 0 {
                unsafe { (k32.close_handle)(h) };
                return false;
            }
            if got == 0 {
                break;
            }
            for &b in &buf[..got as usize] {
                crc ^= b as u32;
                for _ in 0..8 {
                    let mask = (crc & 1).wrapping_neg();
                    crc = (crc >> 1) ^ (0xEDB8_8320u32 & mask);
                }
            }
            total += got as u64;
        }
        unsafe { (k32.close_handle)(h) };
        total == expected_len as u64 && (!crc) == expected_crc32
    }

    fn write_file_atomic(k32: &Kernel32Api, dst: &str, bytes: &[u8]) -> Result<(), u32> {
        if let Some(parent) = parent_dir(dst) {
            create_dir_all(k32, parent);
        }
        let mut tmp = String::with_capacity(dst.len() + 8);
        tmp.push_str(dst);
        tmp.push_str(".am_tmp");
        let w_tmp = to_wide_nul(&tmp);
        let h = unsafe {
            (k32.create_file_w)(
                w_tmp.as_ptr(),
                GENERIC_WRITE,
                0,
                core::ptr::null(),
                CREATE_ALWAYS,
                FILE_ATTRIBUTE_NORMAL,
                core::ptr::null_mut(),
            )
        };
        if h.is_null() || h == INVALID_HANDLE_VALUE {
            return Err(unsafe { (k32.get_last_error)() });
        }
        let mut off = 0usize;
        while off < bytes.len() {
            let chunk = (bytes.len() - off).min(1024 * 1024) as u32;
            let mut written = 0u32;
            let ok = unsafe {
                (k32.write_file)(
                    h,
                    bytes[off..].as_ptr(),
                    chunk,
                    &mut written,
                    core::ptr::null_mut(),
                )
            };
            if ok == 0 || written == 0 {
                let err = unsafe { (k32.get_last_error)() };
                unsafe {
                    (k32.close_handle)(h);
                    (k32.delete_file_w)(w_tmp.as_ptr());
                }
                return Err(err);
            }
            off += written as usize;
        }
        unsafe { (k32.close_handle)(h) };

        let w_dst = to_wide_nul(dst);
        let mv = unsafe {
            (k32.move_file_ex_w)(
                w_tmp.as_ptr(),
                w_dst.as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        };
        if mv == 0 {
            let err = unsafe { (k32.get_last_error)() };
            unsafe { (k32.delete_file_w)(w_tmp.as_ptr()) };
            return Err(err);
        }
        Ok(())
    }

    fn dir_has_any_json(k32: &Kernel32Api, dir: &str) -> bool {
        let mut pat = String::from(trim_trailing_sep(dir));
        pat.push_str("\\*.json");
        let w_pat = to_wide_nul(&pat);
        let mut data = core::mem::MaybeUninit::<Win32FindDataW>::zeroed();
        let h = unsafe { (k32.find_first_file_w)(w_pat.as_ptr(), data.as_mut_ptr()) };
        if h.is_null() || h == INVALID_HANDLE_VALUE {
            return false;
        }
        let mut found = false;
        loop {
            let d = unsafe { &*data.as_ptr() };
            if (d.file_attributes & FILE_ATTRIBUTE_DIRECTORY) == 0 {
                found = true;
                break;
            }
            if unsafe { (k32.find_next_file_w)(h, data.as_mut_ptr()) } == 0 {
                break;
            }
        }
        unsafe { (k32.find_close)(h) };
        found
    }

    /// Synchronizes the embedded BBC Pack (`VBBC` v1) into `<target_bbc_dir>` (and seeds starter
    /// presets into `<body_studio_root>\presets\` on clean installs) before `LoadLibraryW` scanning.
    ///
    /// - Steady state (all 3 DLLs match length + CRC32, poses exist): ZERO decompressions & ZERO writes!
    /// - Clean install (no `mods\bbc\` folder): creates `mods\bbc\`, extracts all 3 DLLs + 13 poses +
    ///   14 starter presets cleanly on first boot.
    /// - Upgrade (stale BBC v16..v19 DLLs): atomically updates only mismatched DLLs via `.am_tmp` +
    ///   `MoveFileExW` without touching user presets, `assignments.json`, `grooming_state.json`, or
    ///   `mods\intimacy\packs`.
    /// - Escape hatch: if `bbc_override.txt` / `.bbc_override` exists in `<target_bbc_dir>` or
    ///   `bbc_bundled = false`, leaves external DLLs completely untouched.
    fn sync_embedded_bundle(
        k32: &Kernel32Api,
        dirs: &[String],
        ed: Option<&str>,
        cwd: Option<&str>,
        bbc_bundled: bool,
    ) {
        if !bbc_bundled {
            viper::log!("bbc_bundle: disabled via settings (bbc_bundled = false); using external mods\\bbc\\ only");
            return;
        }
        let Some(archive) = crate::bbc_bundle::embedded_bundle() else {
            return;
        };
        let Some(target_dir) = crate::bbc_bundle::choose_target_bbc_dir(dirs, |d| dir_exists(k32, d)) else {
            viper::log!("bbc_bundle: could not resolve a target mods\\bbc directory");
            return;
        };

        let override_txt = crate::bbc_bundle::join_win_path(&target_dir, "bbc_override.txt");
        let override_dot = crate::bbc_bundle::join_win_path(&target_dir, ".bbc_override");
        let override_dlls = file_exists(k32, &override_txt) || file_exists(k32, &override_dot);
        if override_dlls {
            viper::log!("bbc_bundle: override marker found in {target_dir} — skipping managed DLL overwrite");
        }

        create_dir_all(k32, &target_dir);

        let body_env = win32::env_var("VI_BODY_STUDIO_DIR");
        let body_presets_dir = crate::bbc_bundle::resolve_body_studio_root(
            body_env.as_deref(),
            ed,
            cwd,
        )
        .map(|root| crate::bbc_bundle::join_win_path(&root, "presets"));
        let seed_body_presets = body_presets_dir
            .as_deref()
            .is_some_and(|dir| !dir_has_any_json(k32, dir));

        let mut dll_up_to_date = 0u32;
        let mut dll_extracted = 0u32;
        let mut dll_skipped_loaded = 0u32;
        let mut dll_failed = 0u32;
        let mut poses_added = 0u32;
        let mut presets_seeded = 0u32;

        for entry in &archive.entries {
            match entry.kind {
                crate::bbc_bundle::EntryKind::ManagedDll => {
                    if override_dlls {
                        continue;
                    }
                    let name = crate::bbc_bundle::basename(entry.rel_path);
                    let w_name = to_wide_nul(name);
                    if !unsafe { (k32.get_module_handle_w)(w_name.as_ptr()) }.is_null() {
                        dll_skipped_loaded += 1;
                        continue;
                    }
                    let dst = crate::bbc_bundle::join_win_path(&target_dir, entry.rel_path);
                    if file_matches_crc32(k32, &dst, entry.raw_len, entry.raw_crc32) {
                        dll_up_to_date += 1;
                        continue;
                    }
                    let Some(raw) = archive.decompress_entry(entry) else {
                        dll_failed += 1;
                        viper::log!("bbc_bundle: decompress/CRC32 failed for {}", entry.rel_path);
                        continue;
                    };
                    match write_file_atomic(k32, &dst, &raw) {
                        Ok(()) => {
                            dll_extracted += 1;
                            viper::log!(
                                "bbc_bundle: synced {} -> {} ({} bytes, crc32={:08x})",
                                entry.rel_path,
                                dst,
                                raw.len(),
                                entry.raw_crc32
                            );
                        }
                        Err(err) => {
                            dll_failed += 1;
                            viper::log!("bbc_bundle: write failed for {dst} (win32 err={err})");
                        }
                    }
                }
                crate::bbc_bundle::EntryKind::PoseAsset => {
                    let dst = crate::bbc_bundle::join_win_path(&target_dir, entry.rel_path);
                    if file_exists(k32, &dst) {
                        continue;
                    }
                    if let Some(raw) = archive.decompress_entry(entry) {
                        if write_file_atomic(k32, &dst, &raw).is_ok() {
                            poses_added += 1;
                        }
                    }
                }
                crate::bbc_bundle::EntryKind::StarterPreset => {
                    let ref_dst = crate::bbc_bundle::join_win_path(&target_dir, entry.rel_path);
                    let need_ref = !file_exists(k32, &ref_dst);
                    let live_dst = if seed_body_presets {
                        body_presets_dir.as_deref().map(|dir| {
                            crate::bbc_bundle::join_win_path(
                                dir,
                                crate::bbc_bundle::basename(entry.rel_path),
                            )
                        })
                    } else {
                        None
                    };
                    let need_live = live_dst.as_deref().is_some_and(|p| !file_exists(k32, p));
                    if !need_ref && !need_live {
                        continue;
                    }
                    if let Some(raw) = archive.decompress_entry(entry) {
                        if need_ref {
                            let _ = write_file_atomic(k32, &ref_dst, &raw);
                        }
                        if let Some(ref lp) = live_dst {
                            if need_live && write_file_atomic(k32, lp, &raw).is_ok() {
                                presets_seeded += 1;
                            }
                        }
                    }
                }
            }
        }

        viper::log!(
            "bbc_bundle: '{}' -> {} (dlls: up_to_date={dll_up_to_date} extracted={dll_extracted} loaded_ext={dll_skipped_loaded} failed={dll_failed}, poses_added={poses_added}, presets_seeded={presets_seeded})",
            archive.tag,
            target_dir
        );
    }

    unsafe fn bind_vi_body_exports(k32: &Kernel32Api, hmod: *mut c_void) {
        if hmod.is_null() {
            return;
        }
        let set_fn = (k32.get_proc_address)(hmod, b"vi_body_set_external_menu_open\0".as_ptr());
        let notify_fn =
            (k32.get_proc_address)(hmod, b"vi_body_notify_external_appearance_edit\0".as_ptr());
        if !set_fn.is_null() {
            FN_VI_BODY_SET_EXT_MENU_OPEN.store(set_fn as usize, Ordering::Release);
        }
        if !notify_fn.is_null() {
            FN_VI_BODY_NOTIFY_EXT_EDIT.store(notify_fn as usize, Ordering::Release);
        }
        if !set_fn.is_null() || !notify_fn.is_null() {
            viper::log!(
                "bbc_host: bound vi_body appearance-sync exports (menu_gate={}, adopt={})",
                !set_fn.is_null(),
                !notify_fn.is_null()
            );
        }
    }

    unsafe fn bind_bbc_mods_exports(k32: &Kernel32Api, hmod: *mut c_void) {
        if hmod.is_null() {
            return;
        }
        let set_fn = (k32.get_proc_address)(hmod, b"bbc_mods_set_external_menu_open\0".as_ptr());
        if !set_fn.is_null() {
            FN_BBC_MODS_SET_EXT_MENU_OPEN.store(set_fn as usize, Ordering::Release);
            viper::log!("bbc_host: bound bbc_mods VISF menu-gate export (bbc_mods_set_external_menu_open)");
        }
    }

    pub fn set_vi_body_external_menu_open(open: bool) {
        let prev = VI_BODY_EXT_MENU_STATE.swap(open, Ordering::AcqRel);
        if prev == open {
            return;
        }
        let fp = FN_VI_BODY_SET_EXT_MENU_OPEN.load(Ordering::Acquire);
        if fp != 0 {
            let f: unsafe extern "C" fn(bool) = unsafe { core::mem::transmute(fp) };
            unsafe { f(open) };
        }
        let bbc_fp = FN_BBC_MODS_SET_EXT_MENU_OPEN.load(Ordering::Acquire);
        if bbc_fp != 0 {
            let f: unsafe extern "C" fn(bool) = unsafe { core::mem::transmute(bbc_fp) };
            unsafe { f(open) };
        }
    }

    pub fn notify_vi_body_external_appearance_edit(delay_ms: u32) {
        let fp = FN_VI_BODY_NOTIFY_EXT_EDIT.load(Ordering::Acquire);
        if fp != 0 {
            let f: unsafe extern "C" fn(u32) = unsafe { core::mem::transmute(fp) };
            unsafe { f(delay_ms) };
        }
    }

    pub fn load_plugins(bbc_bundled: bool) {
        if !viper_rt::link::is_linked() {
            return;
        }
        let title_base = viper_rt::link::game_base();
        if title_base < 0x10000 {
            return;
        }
        let Some(k32) = (unsafe { resolve_k32() }) else {
            viper::log!("bbc_host: failed to resolve kernel32 Win32 APIs via PEB");
            return;
        };

        let viper_mods = win32::env_var("VIPER_MODS_DIR");
        let local_app = win32::env_var("LOCALAPPDATA");
        let ed = exe_dir(&k32);
        let cwd = current_dir(&k32);
        let dirs = candidate_bbc_dirs(
            viper_mods.as_deref(),
            local_app.as_deref(),
            ed.as_deref(),
            cwd.as_deref(),
        );

        sync_embedded_bundle(&k32, &dirs, ed.as_deref(), cwd.as_deref(), bbc_bundled);

        let mut raw_candidates: Vec<(String, String)> = Vec::new();
        for dir in &dirs {
            scan_dlls_in_dir(&k32, dir, &mut raw_candidates);
        }
        let saw_salon_plus = raw_candidates.iter().any(|(n, _)| n == "salon_plus.dll");
        let saw_mandy = raw_candidates.iter().any(|(n, _)| n == "mandy_overhaul.dll");
        let saw_sfw = raw_candidates.iter().any(|(n, _)| n == "bbc_sfw.dll");
        let companion_bbc_handle = {
            let w = to_wide_nul("bbc_mods.dll");
            unsafe { (k32.get_module_handle_w)(w.as_ptr()) }
        };
        let bbc_already_loaded = !companion_bbc_handle.is_null();
        if bbc_already_loaded {
            // Bind companion menu-gate export so opening Appearance Menu suppresses companion prompts!
            unsafe { bind_bbc_mods_exports(&k32, companion_bbc_handle) };
        }
        let mut candidates = order_plugin_candidates(raw_candidates);
        if bbc_already_loaded {
            candidates.retain(|(n, _)| n != "bbc_sfw.dll");
            viper::log!(
                "bbc_host: companion runtime already loaded — skipping standalone bbc_sfw.dll and attaching Body Studio + Lucia Emotes cleanly"
            );
        }
        if saw_salon_plus {
            viper::log!(
                "bbc_host: skipping salon_plus.dll (Appearance Menu + vi_body.dll already handle hair unlock & persistence; salon_plus retain=1 reverts Appearance Menu hair)"
            );
        }
        if saw_mandy && (saw_sfw || bbc_already_loaded) {
            candidates.retain(|(n, _)| n != "mandy_overhaul.dll");
            viper::log!(
                "bbc_host: skipping standalone mandy_overhaul.dll (Character Swap for Lucia/Mandy/Vicki is already active)"
            );
        }
        if candidates.is_empty() {
            return;
        }

        let (title_tls_index, tls_source) = unsafe { resolve_title_tls_index(title_base) };
        viper::log!(
            "bbc_host: found {} plugin(s) in mods\\bbc (title_base={:#x}, tls_index={} [source={tls_source}])",
            candidates.len(),
            title_base,
            title_tls_index
        );

        type BbcModInitFn = unsafe extern "C" fn(usize, u32);
        let mut loaded_any = false;
        for (name_lower, full_path) in candidates {
            let wide_name = to_wide_nul(&name_lower);
            let existing = unsafe { (k32.get_module_handle_w)(wide_name.as_ptr()) };
            if !existing.is_null() {
                viper::log!("bbc_host: {name_lower} already loaded externally — skipping");
                if name_lower == "bbc_mods.dll" {
                    unsafe { bind_bbc_mods_exports(&k32, existing) };
                } else if name_lower == "vi_body.dll" {
                    unsafe { bind_vi_body_exports(&k32, existing) };
                }
                continue;
            }

            let wide_path = to_wide_nul(&full_path);
            let hmod = unsafe { (k32.load_library_w)(wide_path.as_ptr()) };
            if hmod.is_null() {
                let err = unsafe { (k32.get_last_error)() };
                viper::log!("bbc_host: LoadLibraryW failed for {full_path} (win32 err={err})");
                continue;
            }

            let sym = unsafe { (k32.get_proc_address)(hmod, b"bbc_mod_init\0".as_ptr()) };
            if !sym.is_null() {
                let init: BbcModInitFn = unsafe { core::mem::transmute(sym) };
                viper::log!(
                    "bbc_host: initializing {name_lower} from {full_path} (base={:#x}, tls_index={} [source={tls_source}])",
                    title_base,
                    title_tls_index
                );
                unsafe { init(title_base, title_tls_index) };
            } else {
                viper::log!("bbc_host: loaded {name_lower} from {full_path} (no bbc_mod_init export)");
            }
            loaded_any = true;

            if name_lower == "bbc_mods.dll" {
                unsafe { bind_bbc_mods_exports(&k32, hmod) };
            } else if name_lower == "vi_body.dll" {
                unsafe { bind_vi_body_exports(&k32, hmod) };
                crate::sliders::reprobe_external_body_mod();
            }
        }

        if loaded_any {
            crate::sliders::reprobe_external_body_mod();
        }
    }

    /// Returns `true` when the optional companion mod (`viper_spicy_manager`) is active in this game
    /// session AND `bbc_mods.dll` has not yet been loaded into this process.
    /// In that case Appearance Menu defers `bbc_host::install` AND all post-BBC hooks (`sliders`,
    /// `wardrobe_native`, `height`, `skel_guard`, `hair_hit`) until the companion loads `bbc_mods.dll`
    /// moments later during `viper_early_init` (and notifies `am_on_companion_ready`).
    pub fn should_defer_for_companion() -> bool {
        let Some(k32) = (unsafe { resolve_k32() }) else {
            return false;
        };
        // If `bbc_mods.dll` is ALREADY loaded, no deferral is needed — we can skip `bbc_sfw.dll`
        // and install all post-BBC hooks immediately in the exact right order!
        let w_bbc = to_wide_nul("bbc_mods.dll");
        if !unsafe { (k32.get_module_handle_w)(w_bbc.as_ptr()) }.is_null() {
            return false;
        }
        // Primary, 100% deterministic check: scan the mapped `.viper` PE section of the game image
        // for Spicy Manager's embedded sentinel (works regardless of launcher/folder/profile path!).
        let title_base = viper_rt::link::game_base();
        if super::detect_companion_in_pe_viper_section(title_base) {
            return true;
        }
        // Secondary filesystem fallback for hot-reload / loose-DLL installs.
        let check_dir = |base: &str| -> bool {
            let p1 = crate::bbc_bundle::join_win_path(base, "viper_spicy_manager.dll");
            if file_exists(&k32, &p1) {
                return true;
            }
            let p2 = crate::bbc_bundle::join_win_path(base, "mods\\viper_spicy_manager.dll");
            file_exists(&k32, &p2)
        };
        if let Some(vm) = win32::env_var("VIPER_MODS_DIR") {
            if check_dir(&vm) {
                return true;
            }
        }
        if let Some(la) = win32::env_var("LOCALAPPDATA") {
            let vdir = crate::bbc_bundle::join_win_path(&la, "VIper");
            if check_dir(&vdir) {
                return true;
            }
        }
        if let Some(ed) = exe_dir(&k32) {
            if check_dir(&ed) {
                return true;
            }
        }
        if let Some(cwd) = current_dir(&k32) {
            if check_dir(&cwd) {
                return true;
            }
        }
        false
    }
}

#[cfg(not(all(not(test), target_os = "windows", target_arch = "x86_64")))]
mod runtime {
    pub fn load_plugins(_bbc_bundled: bool) {}
    pub fn set_vi_body_external_menu_open(_open: bool) {}
    pub fn notify_vi_body_external_appearance_edit(_delay_ms: u32) {}
    pub fn should_defer_for_companion() -> bool {
        false
    }
}

/// Pure chunked matcher for the 24-byte Spicy Manager companion sentinel (`SENTINEL_A || SENTINEL_B`).
/// Split into two halves so Appearance Menu's own `.rdata` NEVER contains the contiguous 24-byte
/// pattern and cannot false-positive on itself when scanning `.viper`!
const COMPANION_SENTINEL_A: &[u8; 12] = b"VIPER_SPICY_";
const COMPANION_SENTINEL_B: &[u8; 12] = b"MGR_SENTINEL";

#[inline]
pub fn slice_contains_companion_sentinel(hay: &[u8]) -> bool {
    const N: usize = 24;
    if hay.len() < N {
        return false;
    }
    let first = COMPANION_SENTINEL_A[0];
    let limit = hay.len() - N;
    let mut i = 0usize;
    while i <= limit {
        if hay[i] == first
            && &hay[i..i + 12] == COMPANION_SENTINEL_A
            && &hay[i + 12..i + 24] == COMPANION_SENTINEL_B
        {
            return true;
        }
        i += 1;
    }
    false
}

/// Inspects an in-memory PE32+ image at `title_base` for any `.viper` section containing the
/// Spicy Manager companion sentinel. Works regardless of launcher/folder/runtime layout because
/// `viper-patch` maps ONLY enabled mods for this exact session into `.viper`.
pub fn detect_companion_in_pe_viper_section(title_base: usize) -> bool {
    if title_base < 0x1_0000 {
        return false;
    }
    let Some(mz) = crate::safe_mem::try_read::<u16>(title_base) else {
        return false;
    };
    if mz != 0x5A4D {
        return false;
    }
    let Some(e_lfanew) = crate::safe_mem::try_read::<u32>(title_base + 0x3C).map(|v| v as usize) else {
        return false;
    };
    if !(0x40..=0x4000).contains(&e_lfanew) {
        return false;
    }
    let Some(nt) = title_base.checked_add(e_lfanew) else {
        return false;
    };
    if crate::safe_mem::try_read::<u32>(nt) != Some(0x0000_4550) {
        return false;
    }
    let Some(num_sections) = crate::safe_mem::try_read::<u16>(nt + 0x06) else {
        return false;
    };
    let Some(opt_size) = crate::safe_mem::try_read::<u16>(nt + 0x14) else {
        return false;
    };
    let sec_table = nt + 0x18 + opt_size as usize;
    let n_sec = (num_sections as usize).min(64);
    let mut buf = [0u8; 4096 + 32];
    for s in 0..n_sec {
        let sh = sec_table + s * 0x28;
        let Some(name) = crate::safe_mem::try_read::<[u8; 8]>(sh) else {
            continue;
        };
        if !name.starts_with(b".viper") {
            continue;
        }
        let Some(vsize) = crate::safe_mem::try_read::<u32>(sh + 0x08).map(|v| v as usize) else {
            continue;
        };
        let Some(va) = crate::safe_mem::try_read::<u32>(sh + 0x0C).map(|v| v as usize) else {
            continue;
        };
        let Some(sec_start) = title_base.checked_add(va) else {
            continue;
        };
        let scan_len = vsize.min(64 * 1024 * 1024);
        let mut off = 0usize;
        let mut prev_tail = 0usize;
        while off < scan_len {
            let chunk = (scan_len - off).min(4096);
            if crate::safe_mem::try_read_bytes(sec_start + off, &mut buf[prev_tail..prev_tail + chunk]) {
                let valid = prev_tail + chunk;
                if slice_contains_companion_sentinel(&buf[..valid]) {
                    return true;
                }
                let keep = valid.min(31);
                buf.copy_within(valid - keep..valid, 0);
                prev_tail = keep;
            } else {
                prev_tail = 0;
            }
            off += chunk;
        }
    }
    false
}

/// Returns `true` when Appearance Menu should wait for the companion add-on's `register()` to
/// finish loading `bbc_mods.dll` before attaching `vi_body.dll` + `lucia_emotes.dll`.
pub fn should_defer_for_companion() -> bool {
    runtime::should_defer_for_companion()
}

/// Pauses `vi_body [persist]` and `acc_guard` while Appearance Menu is open or previewing.
pub fn set_vi_body_external_menu_open(open: bool) {
    runtime::set_vi_body_external_menu_open(open);
}

/// Tells `vi_body` to adopt Appearance Menu's newly committed hairstyle, hair color, grooming,
/// piercing, and tattoo edits into `grooming_state.json` once the outfit apply settles.
pub fn notify_vi_body_external_appearance_edit(delay_ms: u32) {
    runtime::notify_vi_body_external_appearance_edit(delay_ms);
}

/// Initializes native BBC plugin loading once per process when `enabled` is `true`.
/// When `bbc_bundled` is `true` (default), automatically syncs the embedded BBC Pack v20
/// DLLs, Lucia Emotes poses, and starter presets into `mods\bbc\` before loading.
pub fn install(enabled: bool, bbc_bundled: bool) {
    if !enabled {
        viper::log!("bbc_host: disabled via settings (load_bbc_plugins = false)");
        return;
    }
    if RAN.swap(true, Ordering::AcqRel) {
        return;
    }
    runtime::load_plugins(bbc_bundled);
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn orders_sfw_plugins_deterministically_and_skips_companion_and_mandy() {
        let raw = vec![
            (String::from("zebra_mod.dll"), String::from(r"C:\a\zebra_mod.dll")),
            (String::from("salon_plus.dll"), String::from(r"C:\a\salon_plus.dll")),
            (String::from("lucia_emotes.dll"), String::from(r"C:\a\lucia_emotes.dll")),
            (String::from("mandy_overhaul.dll"), String::from(r"C:\a\mandy_overhaul.dll")),
            (String::from("vi_body.dll"), String::from(r"C:\a\vi_body.dll")),
            (String::from("bbc_sfw.dll"), String::from(r"C:\a\bbc_sfw.dll")),
            (String::from("bbc_mods.dll"), String::from(r"C:\a\bbc_mods.dll")),
            (String::from("alpha_mod.dll"), String::from(r"C:\a\alpha_mod.dll")),
            // Duplicate from a lower-priority directory must be ignored
            (String::from("vi_body.dll"), String::from(r"C:\b\vi_body.dll")),
            (String::from("readme.txt"), String::from(r"C:\a\readme.txt")),
        ];
        let ordered = order_plugin_candidates(raw);
        let names: Vec<&str> = ordered.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "bbc_sfw.dll",
                "vi_body.dll",
                "lucia_emotes.dll",
                "alpha_mod.dll",
                "zebra_mod.dll",
            ]
        );
        // First path won for vi_body.dll (index 1 after bbc_sfw)
        assert_eq!(ordered[1].1, r"C:\a\vi_body.dll");
    }

    #[test]
    fn external_state_bits_track_menu_and_yield_cleanly() {
        set_external_yield_state(true);
        VI_BODY_EXT_MENU_STATE.store(false, Ordering::Release);
        assert_eq!(am_get_external_state(), 2);
        VI_BODY_EXT_MENU_STATE.store(true, Ordering::Release);
        assert_eq!(am_get_external_state(), 3);
        set_external_yield_state(false);
        assert_eq!(am_get_external_state(), 1);
        VI_BODY_EXT_MENU_STATE.store(false, Ordering::Release);
        set_external_yield_state(true);
    }

    #[test]
    fn loads_mandy_overhaul_when_bbc_mods_is_absent() {
        let raw = vec![
            (String::from("zebra_mod.dll"), String::from(r"C:\a\zebra_mod.dll")),
            (String::from("mandy_overhaul.dll"), String::from(r"C:\a\mandy_overhaul.dll")),
            (String::from("vi_body.dll"), String::from(r"C:\a\vi_body.dll")),
            (String::from("salon_plus.dll"), String::from(r"C:\a\salon_plus.dll")),
        ];
        let ordered = order_plugin_candidates(raw);
        let names: Vec<&str> = ordered.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "vi_body.dll",
                "mandy_overhaul.dll",
                "zebra_mod.dll",
            ]
        );
    }

    #[test]
    fn resolves_candidate_bbc_dirs_in_priority_order() {
        let dirs = candidate_bbc_dirs(
            Some(r"D:\CustomVIper\mods\"),
            Some(r"X:\LocalAppData"),
            Some(r"X:\Games\VIctory\bin"),
            Some(r"X:\Games\GTA6"),
        );
        assert_eq!(
            dirs,
            vec![
                r"D:\CustomVIper\mods\bbc",
                r"X:\LocalAppData\VIper\mods\bbc",
                r"X:\Games\VIctory\bin\mods\bbc",
                r"X:\Games\VIctory\mods\bbc",
                r"X:\Games\GTA6\mods\bbc",
            ]
        );
    }

    #[test]
    fn reads_tls_index_from_pe32_plus_image() {
        // Construct a minimal synthetic PE32+ image in a Vec<u8> with DataDirectory[9] pointing
        // to an IMAGE_TLS_DIRECTORY64 whose AddressOfIndex points to a u32 cell inside the image.
        let mut img = vec![0u8; 0x1000];
        let base = img.as_ptr() as usize;
        // DOS header: MZ + e_lfanew = 0x80
        img[0..2].copy_from_slice(&0x5A4Du16.to_le_bytes());
        img[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        // PE signature at 0x80
        img[0x80..0x84].copy_from_slice(&0x0000_4550u32.to_le_bytes());
        // Optional header magic 0x020B at 0x80 + 24
        let opt = 0x80 + 24;
        img[opt..opt + 2].copy_from_slice(&0x020Bu16.to_le_bytes());
        // SizeOfImage at opt + 56
        let img_len = img.len() as u32;
        img[opt + 56..opt + 60].copy_from_slice(&img_len.to_le_bytes());
        // NumberOfRvaAndSizes at opt + 108
        img[opt + 108..opt + 112].copy_from_slice(&16u32.to_le_bytes());
        // DataDirectory[9] (TLS) at opt + 112 + 9 * 8 -> RVA = 0x300
        let tls_rva = 0x300usize;
        img[opt + 112 + 9 * 8..opt + 112 + 9 * 8 + 4].copy_from_slice(&(tls_rva as u32).to_le_bytes());
        // Place TLS index cell at RVA 0x400 with value 7
        let cell_va = base + 0x400;
        img[0x400..0x404].copy_from_slice(&7u32.to_le_bytes());
        // IMAGE_TLS_DIRECTORY64.AddressOfIndex at tls_rva + 16
        img[tls_rva + 16..tls_rva + 24].copy_from_slice(&(cell_va as u64).to_le_bytes());

        let got = unsafe { read_title_tls_index_from_pe(base) };
        assert_eq!(got, 7);
        assert_eq!(unsafe { resolve_title_tls_index_with_rva(base, 0x500) }, (7, "pe"));
    }

    #[test]
    fn falls_back_to_game_tls_index_when_pe_address_of_index_is_zeroed() {
        // Simulate `larp_loader::tls::redirect` zeroing `IMAGE_TLS_DIRECTORY64.AddressOfIndex`:
        // PE lookup returns `u32::MAX`, so `resolve_title_tls_index_with_rva` must recover the
        // real static TLS index from the `GAME_TLS_INDEX` global!
        let mut img = vec![0u8; 0x1000];
        let base = img.as_ptr() as usize;
        img[0..2].copy_from_slice(&0x5A4Du16.to_le_bytes());
        img[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        img[0x80..0x84].copy_from_slice(&0x0000_4550u32.to_le_bytes());
        let opt = 0x80 + 24;
        img[opt..opt + 2].copy_from_slice(&0x020Bu16.to_le_bytes());
        let img_len = img.len() as u32;
        img[opt + 56..opt + 60].copy_from_slice(&img_len.to_le_bytes());
        img[opt + 108..opt + 112].copy_from_slice(&16u32.to_le_bytes());
        let tls_rva = 0x300usize;
        img[opt + 112 + 9 * 8..opt + 112 + 9 * 8 + 4].copy_from_slice(&(tls_rva as u32).to_le_bytes());
        // AddressOfIndex zeroed (as done by larp_loader::tls::redirect)
        img[tls_rva + 16..tls_rva + 24].copy_from_slice(&0u64.to_le_bytes());
        // Static GAME_TLS_INDEX cell holds slot 3
        let fallback_rva = 0x500usize;
        img[fallback_rva..fallback_rva + 4].copy_from_slice(&3u32.to_le_bytes());

        assert_eq!(unsafe { read_title_tls_index_from_pe(base) }, u32::MAX);
        assert_eq!(
            unsafe { resolve_title_tls_index_with_rva(base, fallback_rva) },
            (3, "GAME_TLS_INDEX")
        );

        // Also verifies slot 0 (e.g. Darner/VIctory emulated TLS slot 0) is accepted cleanly.
        img[fallback_rva..fallback_rva + 4].copy_from_slice(&0u32.to_le_bytes());
        assert_eq!(
            unsafe { resolve_title_tls_index_with_rva(base, fallback_rva) },
            (0, "GAME_TLS_INDEX")
        );
    }

    #[test]
    fn detects_companion_sentinel_across_chunk_boundary_in_viper_section() {
        let mut img = vec![0u8; 0x3000];
        let base = img.as_ptr() as usize;
        img[0..2].copy_from_slice(&0x5A4Du16.to_le_bytes());
        img[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        img[0x80..0x84].copy_from_slice(&0x0000_4550u32.to_le_bytes());
        // NumberOfSections = 2, SizeOfOptionalHeader = 0xF0
        img[0x80 + 6..0x80 + 8].copy_from_slice(&2u16.to_le_bytes());
        img[0x80 + 20..0x80 + 22].copy_from_slice(&0x00F0u16.to_le_bytes());
        let sec = 0x80 + 0x18 + 0xF0;
        // Section 0: ".text\0\0\0" at RVA 0x400, size 0x400 (sentinel placed here must be ignored!)
        img[sec..sec + 8].copy_from_slice(b".text\0\0\0");
        img[sec + 8..sec + 12].copy_from_slice(&0x400u32.to_le_bytes());
        img[sec + 12..sec + 16].copy_from_slice(&0x400u32.to_le_bytes());
        // Section 1: ".viper\0\0" at RVA 0x1000, size 0x1800
        let sec1 = sec + 0x28;
        img[sec1..sec1 + 8].copy_from_slice(b".viper\0\0");
        img[sec1 + 8..sec1 + 12].copy_from_slice(&0x1800u32.to_le_bytes());
        img[sec1 + 12..sec1 + 16].copy_from_slice(&0x1000u32.to_le_bytes());

        // Absent in .viper (even if present in .text) -> false!
        img[0x500..0x50C].copy_from_slice(COMPANION_SENTINEL_A);
        img[0x50C..0x518].copy_from_slice(COMPANION_SENTINEL_B);
        assert!(!detect_companion_in_pe_viper_section(base));

        // Present in .viper straddling the 4096-byte chunk boundary (0x1000 + 4090 = 0x1FFA) -> true!
        img[0x1FFA..0x1FFA + 12].copy_from_slice(COMPANION_SENTINEL_A);
        img[0x1FFA + 12..0x1FFA + 24].copy_from_slice(COMPANION_SENTINEL_B);
        assert!(detect_companion_in_pe_viper_section(base));
    }
}
