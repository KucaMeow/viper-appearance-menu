//! Embedded BBC Pack (`VBBC` v1) container parser, CRC32 verifier, and raw-deflate extractor.
//!
//! Keeps Appearance Menu completely self-contained (`bbc_mods.dll`, `vi_body.dll`,
//! `lucia_emotes.dll`, Lucia Emotes solo `.panim` poses, and VI Body Studio starter presets)
//! while preserving strict VIper PE invariants (`#![no_std]`, `imports=0`, `ep=0`, `tls=False`,
//! `VIPER_LINK` exported, `< 8 MB` total DLL size).
//!
//! On steady-state launches where all 3 managed DLLs in `mods\bbc\` already match exact byte
//! length + IEEE CRC32, ZERO entries are decompressed and ZERO bytes are written to disk.

use alloc::string::String;
use alloc::vec::Vec;

include!(concat!(env!("OUT_DIR"), "/bbc_bundle_data.rs"));

pub const VBBC_MAGIC: &[u8; 4] = b"VBBC";
pub const VBBC_VERSION: u16 = 1;

/// Entry category inside a `VBBC` v1 container.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    /// Core BBC plugin DLL extracted to `<target_bbc_dir>\<rel_path>` whenever missing or stale
    /// (unless overridden via `bbc_override.txt` or `bbc_bundled = false`).
    ManagedDll = 0,
    /// Additive pose asset extracted to `<target_bbc_dir>\<rel_path>` ONLY when missing.
    PoseAsset = 1,
    /// Additive starter body preset extracted to `<target_bbc_dir>\<rel_path>` if missing, and
    /// seeded into `<body_studio_root>\presets\` only when that folder has 0 `.json` presets.
    StarterPreset = 2,
}

impl EntryKind {
    fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::ManagedDll),
            1 => Some(Self::PoseAsset),
            2 => Some(Self::StarterPreset),
            _ => None,
        }
    }
}

/// Metadata for a single compressed entry inside a `VBBC` v1 archive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BundleEntry<'a> {
    pub kind: EntryKind,
    pub rel_path: &'a str,
    pub raw_len: u32,
    pub raw_crc32: u32,
    pub comp_offset: u32,
    pub comp_len: u32,
}

/// Parsed view over a `VBBC` v1 archive slice (zero allocations for payload bytes).
#[derive(Clone, Debug)]
pub struct BundleArchive<'a> {
    data: &'a [u8],
    pub tag: &'a str,
    pub entries: Vec<BundleEntry<'a>>,
}

impl<'a> BundleArchive<'a> {
    /// Parses a `VBBC` v1 container header and entry table without decompressing any payloads.
    pub fn parse(data: &'a [u8]) -> Option<Self> {
        if data.len() < 10 || &data[0..4] != VBBC_MAGIC {
            return None;
        }
        let version = u16::from_le_bytes([data[4], data[5]]);
        if version != VBBC_VERSION {
            return None;
        }
        let count = u16::from_le_bytes([data[6], data[7]]) as usize;
        let tag_len = u16::from_le_bytes([data[8], data[9]]) as usize;
        let mut pos = 10usize;
        if pos.checked_add(tag_len)? > data.len() {
            return None;
        }
        let tag = core::str::from_utf8(&data[pos..pos + tag_len]).ok()?;
        pos += tag_len;

        let mut entries = Vec::with_capacity(count);
        for _ in 0..count {
            if pos.checked_add(3)? > data.len() {
                return None;
            }
            let kind = EntryKind::from_u8(data[pos])?;
            let path_len = u16::from_le_bytes([data[pos + 1], data[pos + 2]]) as usize;
            pos += 3;
            if pos.checked_add(path_len)?.checked_add(16)? > data.len() {
                return None;
            }
            let rel_path = core::str::from_utf8(&data[pos..pos + path_len]).ok()?;
            if !is_safe_rel_path(rel_path) {
                return None;
            }
            pos += path_len;
            let raw_len = u32::from_le_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]);
            let raw_crc32 = u32::from_le_bytes([data[pos + 4], data[pos + 5], data[pos + 6], data[pos + 7]]);
            let comp_offset = u32::from_le_bytes([data[pos + 8], data[pos + 9], data[pos + 10], data[pos + 11]]);
            let comp_len = u32::from_le_bytes([data[pos + 12], data[pos + 13], data[pos + 14], data[pos + 15]]);
            pos += 16;

            let start = comp_offset as usize;
            let end = start.checked_add(comp_len as usize)?;
            if end > data.len() {
                return None;
            }
            entries.push(BundleEntry {
                kind,
                rel_path,
                raw_len,
                raw_crc32,
                comp_offset,
                comp_len,
            });
        }

        Some(Self { data, tag, entries })
    }

    /// Inflates a single raw-deflate entry and verifies BOTH exact byte length and IEEE CRC32.
    pub fn decompress_entry(&self, entry: &BundleEntry<'a>) -> Option<Vec<u8>> {
        let start = entry.comp_offset as usize;
        let end = start.checked_add(entry.comp_len as usize)?;
        let comp = self.data.get(start..end)?;
        let out = miniz_oxide::inflate::decompress_to_vec_with_limit(
            comp,
            (entry.raw_len as usize).saturating_add(16),
        )
        .ok()?;
        if out.len() != entry.raw_len as usize {
            return None;
        }
        if crc32(&out) != entry.raw_crc32 {
            return None;
        }
        Some(out)
    }
}

/// Returns `true` if the compiled DLL includes an embedded BBC bundle payload.
pub fn has_embedded_bundle() -> bool {
    !EMBEDDED_BBC_BUNDLE.is_empty()
}

/// Parses the compiled-in embedded BBC bundle (if present).
pub fn embedded_bundle() -> Option<BundleArchive<'static>> {
    if EMBEDDED_BBC_BUNDLE.is_empty() {
        return None;
    }
    BundleArchive::parse(EMBEDDED_BBC_BUNDLE)
}

/// Rejects absolute paths, drive letters, and `..` traversal components.
pub fn is_safe_rel_path(rel: &str) -> bool {
    if rel.is_empty() || rel.starts_with('/') || rel.starts_with('\\') || rel.contains(':') {
        return false;
    }
    for part in rel.split(['/', '\\']) {
        if part.is_empty() || part == "." || part == ".." {
            return false;
        }
    }
    true
}

/// Standard IEEE 802.3 CRC32 (matches Python `zlib.crc32` & PKZIP).
pub fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in bytes {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320u32 & mask);
        }
    }
    !crc
}

/// Joins a Windows base directory and a relative POSIX/Windows path using `\` separators.
pub fn join_win_path(base: &str, rel: &str) -> String {
    let clean_base = base.trim_end_matches(['\\', '/']);
    let mut out = String::with_capacity(clean_base.len() + 1 + rel.len());
    out.push_str(clean_base);
    for part in rel.split(['/', '\\']).filter(|p| !p.is_empty()) {
        if !out.is_empty() {
            out.push('\\');
        }
        out.push_str(part);
    }
    out
}

/// Extracts the basename (after the last `/` or `\`) of a relative path.
pub fn basename(rel: &str) -> &str {
    match rel.rfind(['/', '\\']) {
        Some(i) => &rel[i + 1..],
        None => rel,
    }
}

/// Selects the managed `mods\bbc` target directory for bundle extraction:
/// - Prefers the FIRST existing candidate directory (so existing `%LOCALAPPDATA%\VIper\mods\bbc`
///   or portable `<exe_dir>\mods\bbc` installs are upgraded cleanly in place without creating
///   duplicate folders).
/// - If no `mods\bbc` directory exists yet (fresh Appearance Menu-only install), picks the
///   highest-priority candidate (`dirs[0]`, typically `<VIPER_MODS_DIR>\bbc` or
///   `<LOCALAPPDATA>\VIper\mods\bbc`).
pub fn choose_target_bbc_dir<F>(dirs: &[String], mut dir_exists: F) -> Option<String>
where
    F: FnMut(&str) -> bool,
{
    for d in dirs {
        if dir_exists(d) {
            return Some(d.clone());
        }
    }
    dirs.first().cloned()
}

/// Resolves `vi_body.dll`'s canonical `mods\body_studio` root directory, matching
/// `VICBBE/crates/vi-body/src/state.rs::default_body_root()` byte-for-byte:
/// 1. `%VI_BODY_STUDIO_DIR%` (if set and non-empty)
/// 2. `<exe_dir_or_parent_if_bin>\mods\body_studio`
/// 3. `<cwd>\mods\body_studio`
pub fn resolve_body_studio_root(
    env_dir: Option<&str>,
    exe_dir: Option<&str>,
    cwd: Option<&str>,
) -> Option<String> {
    if let Some(p) = env_dir.map(|s| s.trim()).filter(|s| !s.is_empty()) {
        return Some(String::from(p.trim_end_matches(['\\', '/'])));
    }
    if let Some(ed) = exe_dir.map(|s| s.trim_end_matches(['\\', '/'])).filter(|s| !s.is_empty()) {
        let base = if basename(ed).eq_ignore_ascii_case("bin") {
            match ed.rfind(['\\', '/']) {
                Some(i) if i > 0 => &ed[..i],
                _ => ed,
            }
        } else {
            ed
        };
        return Some(join_win_path(base, "mods\\body_studio"));
    }
    if let Some(c) = cwd.map(|s| s.trim_end_matches(['\\', '/'])).filter(|s| !s.is_empty()) {
        return Some(join_win_path(c, "mods\\body_studio"));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn pack_test_vbbc(tag: &str, items: &[(EntryKind, &str, &[u8])]) -> Vec<u8> {
        let tag_b = tag.as_bytes();
        let mut prepared = Vec::new();
        for &(kind, rel, raw) in items {
            let comp = miniz_oxide::deflate::compress_to_vec(raw, 6);
            prepared.push((kind as u8, rel.as_bytes(), raw.len() as u32, crc32(raw), comp));
        }
        let header_size = 10 + tag_b.len();
        let table_size: usize = prepared.iter().map(|(_, rb, _, _, _)| 1 + 2 + rb.len() + 16).sum();
        let data_off = header_size + table_size;

        let mut out = Vec::new();
        out.extend_from_slice(VBBC_MAGIC);
        out.extend_from_slice(&VBBC_VERSION.to_le_bytes());
        out.extend_from_slice(&(prepared.len() as u16).to_le_bytes());
        out.extend_from_slice(&(tag_b.len() as u16).to_le_bytes());
        out.extend_from_slice(tag_b);

        let mut off = data_off as u32;
        for (kind, rb, raw_len, crc, comp) in &prepared {
            out.push(*kind);
            out.extend_from_slice(&(rb.len() as u16).to_le_bytes());
            out.extend_from_slice(rb);
            out.extend_from_slice(&raw_len.to_le_bytes());
            out.extend_from_slice(&crc.to_le_bytes());
            out.extend_from_slice(&off.to_le_bytes());
            out.extend_from_slice(&(comp.len() as u32).to_le_bytes());
            off += comp.len() as u32;
        }
        for (_, _, _, _, comp) in &prepared {
            out.extend_from_slice(comp);
        }
        out
    }

    #[test]
    fn crc32_matches_ieee_standard_test_vector() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0x0000_0000);
    }

    #[test]
    fn vbbc_round_trip_and_corruption_rejection() {
        let blob = pack_test_vbbc(
            "test-v1",
            &[
                (EntryKind::ManagedDll, "bbc_mods.dll", b"MZ\x90\x00hello bbc_mods"),
                (EntryKind::PoseAsset, "lucia_emotes/poses/01.panim", b"PANM\x01\x00pose"),
                (EntryKind::StarterPreset, "starter-presets/curvy.json", b"{\"name\":\"Curvy\"}"),
            ],
        );
        let arch = BundleArchive::parse(&blob).expect("valid vbbc");
        assert_eq!(arch.tag, "test-v1");
        assert_eq!(arch.entries.len(), 3);
        assert_eq!(arch.entries[0].kind, EntryKind::ManagedDll);
        assert_eq!(arch.decompress_entry(&arch.entries[0]).as_deref(), Some(b"MZ\x90\x00hello bbc_mods".as_slice()));
        assert_eq!(arch.decompress_entry(&arch.entries[1]).as_deref(), Some(b"PANM\x01\x00pose".as_slice()));
        assert_eq!(arch.decompress_entry(&arch.entries[2]).as_deref(), Some(b"{\"name\":\"Curvy\"}".as_slice()));

        // Flip 1 bit in the compressed payload -> CRC32 or inflate must reject!
        let mut corrupt = blob.clone();
        let last = corrupt.len() - 1;
        corrupt[last] ^= 0xFF;
        let arch_bad = BundleArchive::parse(&corrupt).expect("header still parses");
        assert!(arch_bad.decompress_entry(&arch_bad.entries[2]).is_none());

        // Path traversal must be rejected at parse time!
        let traversal = pack_test_vbbc("bad", &[(EntryKind::ManagedDll, "..\\evil.dll", b"x")]);
        assert!(BundleArchive::parse(&traversal).is_none());
    }

    #[test]
    fn target_dir_and_body_studio_resolution() {
        let dirs = vec![
            String::from(r"C:\Local\VIper\mods\bbc"),
            String::from(r"D:\Game\mods\bbc"),
        ];
        // Fresh install (neither exists) -> picks highest-priority candidate
        assert_eq!(
            choose_target_bbc_dir(&dirs, |_| false).as_deref(),
            Some(r"C:\Local\VIper\mods\bbc")
        );
        // Existing portable install -> upgrades in place
        assert_eq!(
            choose_target_bbc_dir(&dirs, |d| d == r"D:\Game\mods\bbc").as_deref(),
            Some(r"D:\Game\mods\bbc")
        );

        assert_eq!(
            resolve_body_studio_root(None, Some(r"X:\gta 6 runtimes\vodka-BBC\bin"), None).as_deref(),
            Some(r"X:\gta 6 runtimes\vodka-BBC\mods\body_studio")
        );
        assert_eq!(
            resolve_body_studio_root(None, Some(r"X:\gta 6 runtimes\vodka-BBC"), None).as_deref(),
            Some(r"X:\gta 6 runtimes\vodka-BBC\mods\body_studio")
        );
        assert_eq!(
            resolve_body_studio_root(Some(r"Z:\CustomBody\"), Some(r"X:\Game\bin"), None).as_deref(),
            Some(r"Z:\CustomBody")
        );
    }

    #[test]
    fn embedded_sfw_bundle_integrity_if_present() {
        if !has_embedded_bundle() {
            return;
        }
        let arch = embedded_bundle().expect("embedded VBBC bundle must parse cleanly");
        assert!(arch.tag.contains("am-sfw-v7"), "unexpected tag: {}", arch.tag);
        let dlls: Vec<&str> = arch
            .entries
            .iter()
            .filter(|e| e.kind == EntryKind::ManagedDll)
            .map(|e| e.rel_path)
            .collect();
        assert_eq!(dlls, vec!["bbc_sfw.dll", "vi_body.dll", "lucia_emotes.dll"]);
        assert!(!dlls.contains(&"bbc_mods.dll"), "AM 2.0 SFW bundle must not embed bbc_mods.dll");
        let pose_cnt = arch.entries.iter().filter(|e| e.kind == EntryKind::PoseAsset).count();
        let preset_cnt = arch.entries.iter().filter(|e| e.kind == EntryKind::StarterPreset).count();
        assert_eq!(pose_cnt, 13, "expected 12 .panim + poses.json");
        assert_eq!(preset_cnt, 14, "expected 14 starter presets");

        // Decompress & CRC32-verify EVERY embedded entry!
        for entry in &arch.entries {
            let raw = arch
                .decompress_entry(entry)
                .unwrap_or_else(|| panic!("failed to decompress/verify {}", entry.rel_path));
            assert_eq!(raw.len(), entry.raw_len as usize);
            if entry.kind == EntryKind::ManagedDll {
                assert_eq!(&raw[0..2], b"MZ", "{} missing MZ header", entry.rel_path);
            }
        }
    }
}
