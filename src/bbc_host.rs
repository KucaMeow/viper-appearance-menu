//! Native BBC Mods Plugin Host (`mods\bbc\*.dll`) — zero `xinput1_4.dll` proxy required!
//!
//! Automatically discovers and loads real BBC Mods plugins (`bbc_mods.dll`, `vi_body.dll`,
//! `mandy_overhaul.dll`, and any extra drop-in `*.dll`) from `<VIper>\mods\bbc\` (and
//! `<runtime_exe_dir>\mods\bbc\`), passing `(title_base, title_tls_index)` to each DLL's
//! `bbc_mod_init(base: usize, tls_index: u32)` export before Appearance Menu hooks install.
//!
//! Strict VIper PE compliance:
//! - `#![no_std]` + `alloc` only.
//! - ZERO static imports (`imports=0`, `ep=0`, `tls=False`, `VIPER_LINK` exported):
//!   all Win32 APIs are resolved dynamically from `kernel32.dll` via `viper_rt::win32::resolve_proc`.
//! - Safe coexistence with `xinput1_4.dll` / VODKA loaders: checks `GetModuleHandleW(dll_name)`
//!   before calling `LoadLibraryW` so already-loaded BBC DLLs are skipped cleanly with zero double-init.

use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};

static RAN: AtomicBool = AtomicBool::new(false);

/// Deterministic priority rank for known BBC plugin filenames (lower runs first).
///
/// Order matters:
/// 1. `bbc_mods.dll` MUST load first so the BBC SDK, VISF, undress/wardrobe, and built-in
///    Character Swap (Lucia / Mandy / Vicki) initialize cleanly.
/// 2. `vi_body.dll` loads second, registering against `bbc_sdk_*` and chaining cleanly.
/// 3. `lucia_emotes.dll` loads third, chaining cleanly on top of undress/wheel/tab hooks.
/// 4. `salon_plus.dll` loads fourth, chaining cleanly on top of BBC SDK / Wardrobe.
/// 5. `mandy_overhaul.dll` loads fifth ONLY when `bbc_mods.dll` is NOT present (standalone
///    `mandy_overhaul.dll` is incompatible with `bbc_mods.dll`'s built-in Character Swap and
///    permanently locks Lucia to Mandy if loaded first!).
/// 6. Any other `*.dll` loads after in lexicographical order.
fn plugin_priority(name_lower: &str) -> u8 {
    match name_lower {
        "bbc_mods.dll" => 0,
        "vi_body.dll" => 1,
        "lucia_emotes.dll" => 2,
        "salon_plus.dll" => 3,
        "mandy_overhaul.dll" => 4,
        _ => 10,
    }
}

/// Deduplicates `(name_lower, full_path)` entries by lowercase filename (preserving first-found
/// directory priority), filters out conflicting standalone plugins (`salon_plus.dll`, whose
/// `retain=1` snaps hair back every 150 ms and fights Appearance Menu hair changes; plus
/// standalone `mandy_overhaul.dll` whenever `bbc_mods.dll` is present), and sorts them into
/// deterministic BBC init order:
/// 1. `bbc_mods.dll`
/// 2. `vi_body.dll`
/// 3. `lucia_emotes.dll`
/// 4. `mandy_overhaul.dll` (only when `bbc_mods.dll` is absent)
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
    deduped.retain(|(n, _)| n != "salon_plus.dll");
    let has_bbc_mods = deduped.iter().any(|(n, _)| n == "bbc_mods.dll");
    if has_bbc_mods {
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
    const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;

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

    pub fn load_plugins() {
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

        let mut raw_candidates: Vec<(String, String)> = Vec::new();
        for dir in &dirs {
            scan_dlls_in_dir(&k32, dir, &mut raw_candidates);
        }
        let saw_salon_plus = raw_candidates.iter().any(|(n, _)| n == "salon_plus.dll");
        let saw_mandy = raw_candidates.iter().any(|(n, _)| n == "mandy_overhaul.dll");
        let saw_bbc = raw_candidates.iter().any(|(n, _)| n == "bbc_mods.dll");
        let bbc_already_loaded = {
            let w = to_wide_nul("bbc_mods.dll");
            !unsafe { (k32.get_module_handle_w)(w.as_ptr()) }.is_null()
        };
        let mut candidates = order_plugin_candidates(raw_candidates);
        if saw_salon_plus {
            viper::log!(
                "bbc_host: skipping salon_plus.dll (Appearance Menu + vi_body.dll already handle hair unlock & persistence; salon_plus retain=1 reverts Appearance Menu hair)"
            );
        }
        if saw_mandy && (saw_bbc || bbc_already_loaded) {
            candidates.retain(|(n, _)| n != "mandy_overhaul.dll");
            viper::log!(
                "bbc_host: skipping standalone mandy_overhaul.dll (bbc_mods.dll already provides Character Swap for Lucia/Mandy/Vicki)"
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

            if name_lower == "vi_body.dll" {
                crate::sliders::reprobe_external_body_mod();
            }
        }

        if loaded_any {
            crate::sliders::reprobe_external_body_mod();
        }
    }
}

#[cfg(not(all(not(test), target_os = "windows", target_arch = "x86_64")))]
mod runtime {
    pub fn load_plugins() {}
}

/// Initializes native BBC plugin loading once per process when `enabled` is `true`.
pub fn install(enabled: bool) {
    if !enabled {
        viper::log!("bbc_host: disabled via settings (load_bbc_plugins = false)");
        return;
    }
    if RAN.swap(true, Ordering::AcqRel) {
        return;
    }
    runtime::load_plugins();
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn orders_bbc_plugins_deterministically_and_skips_mandy_when_bbc_mods_present() {
        let raw = vec![
            (String::from("zebra_mod.dll"), String::from(r"C:\a\zebra_mod.dll")),
            (String::from("salon_plus.dll"), String::from(r"C:\a\salon_plus.dll")),
            (String::from("lucia_emotes.dll"), String::from(r"C:\a\lucia_emotes.dll")),
            (String::from("mandy_overhaul.dll"), String::from(r"C:\a\mandy_overhaul.dll")),
            (String::from("vi_body.dll"), String::from(r"C:\a\vi_body.dll")),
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
                "bbc_mods.dll",
                "vi_body.dll",
                "lucia_emotes.dll",
                "alpha_mod.dll",
                "zebra_mod.dll",
            ]
        );
        // First path won for vi_body.dll (index 1 after bbc_mods)
        assert_eq!(ordered[1].1, r"C:\a\vi_body.dll");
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
}
