#!/usr/bin/env python3
"""Pack BBC Pack DLLs, Lucia Emotes poses, and VI Body Studio starter presets
into a compact per-entry raw-deflate VBBC v1 container embedded by Appearance Menu.

Usage:
    python3 scripts/pack-bbc-bundle.py \\
        --staged ../work-bbc-hotcofvie/staged-v20 \\
        --out bbc_bundle/bbc_v20.vbbc \\
        --tag "bbc-v20 (bbc_mods v0.7.61+viper20, vi_body v1.4.5-viper7, lucia_emotes v0.1.5-viper)"
"""

import argparse
import hashlib
import pathlib
import struct
import sys
import zlib

MAGIC = b"VBBC"
VERSION = 1

KIND_MANAGED_DLL = 0
KIND_POSE_ASSET = 1
KIND_STARTER_PRESET = 2

MANAGED_DLLS = [
    "bbc_mods.dll",
    "vi_body.dll",
    "lucia_emotes.dll",
]

SFW_ONLY_DLLS = [
    "bbc_sfw.dll",
    "vi_body.dll",
    "lucia_emotes.dll",
]


def raw_deflate_best(data: bytes) -> bytes:
    comp = zlib.compressobj(9, zlib.DEFLATED, -15)
    return comp.compress(data) + comp.flush()


def collect_entries(staged_dir: pathlib.Path, sfw_only: bool = False):
    entries = []
    dll_list = SFW_ONLY_DLLS if sfw_only else MANAGED_DLLS
    for dll_name in dll_list:
        p = staged_dir / dll_name
        if not p.is_file():
            sys.exit(f"pack-bbc-bundle: missing required DLL: {p}")
        entries.append((KIND_MANAGED_DLL, dll_name, p.read_bytes()))

    poses_dir = staged_dir / "lucia_emotes" / "poses"
    if not poses_dir.is_dir():
        sys.exit(f"pack-bbc-bundle: missing poses dir: {poses_dir}")
    for p in sorted(poses_dir.iterdir()):
        if p.is_file():
            rel = f"lucia_emotes/poses/{p.name}"
            entries.append((KIND_POSE_ASSET, rel, p.read_bytes()))

    presets_dir = staged_dir / "starter-presets"
    if not presets_dir.is_dir():
        sys.exit(f"pack-bbc-bundle: missing starter-presets dir: {presets_dir}")
    for p in sorted(presets_dir.iterdir()):
        if p.is_file() and p.suffix.lower() == ".json":
            rel = f"starter-presets/{p.name}"
            entries.append((KIND_STARTER_PRESET, rel, p.read_bytes()))

    return entries


def build_vbbc(tag: str, entries) -> bytes:
    tag_bytes = tag.encode("utf-8")
    if len(tag_bytes) > 0xFFFF:
        sys.exit("pack-bbc-bundle: tag too long")

    prepared = []
    for kind, rel, raw in entries:
        rel_bytes = rel.encode("utf-8")
        crc = zlib.crc32(raw) & 0xFFFFFFFF
        comp = raw_deflate_best(raw)
        # Round-trip verify right away
        check = zlib.decompress(comp, -15)
        if check != raw:
            sys.exit(f"pack-bbc-bundle: round-trip verify failed for {rel}")
        prepared.append((kind, rel_bytes, len(raw), crc, comp))

    # Header size: magic(4) + ver(2) + count(2) + tag_len(2) + tag_bytes
    header_size = 10 + len(tag_bytes)
    table_size = sum(1 + 2 + len(rel_b) + 16 for _, rel_b, _, _, _ in prepared)
    data_offset = header_size + table_size

    out = bytearray()
    out += MAGIC
    out += struct.pack("<HHH", VERSION, len(prepared), len(tag_bytes))
    out += tag_bytes

    cur_off = data_offset
    for kind, rel_b, raw_len, crc, comp in prepared:
        out += struct.pack("<BH", kind, len(rel_b))
        out += rel_b
        out += struct.pack("<IIII", raw_len, crc, cur_off, len(comp))
        cur_off += len(comp)

    assert len(out) == data_offset
    for _, _, _, _, comp in prepared:
        out += comp

    return bytes(out)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--staged", required=True, type=pathlib.Path)
    ap.add_argument("--out", required=True, type=pathlib.Path)
    ap.add_argument("--sfw-only", action="store_true", help="Pack SFW core only (vi_body + lucia_emotes + poses + presets; omits bbc_mods.dll)")
    ap.add_argument(
        "--tag",
        default="am-sfw-v2 (vi_body v1.4.5-viper8, lucia_emotes v0.1.5-viper)",
    )
    args = ap.parse_args()

    entries = collect_entries(args.staged, sfw_only=args.sfw_only)
    blob = build_vbbc(args.tag, entries)
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_bytes(blob)

    raw_total = sum(len(raw) for _, _, raw in entries)
    dll_cnt = sum(1 for k, _, _ in entries if k == KIND_MANAGED_DLL)
    pose_cnt = sum(1 for k, _, _ in entries if k == KIND_POSE_ASSET)
    preset_cnt = sum(1 for k, _, _ in entries if k == KIND_STARTER_PRESET)
    sha = hashlib.sha256(blob).hexdigest()
    print(f"Packed {args.out}: {len(blob):,} bytes ({len(blob)/1e6:.2f} MB) from {raw_total:,} raw bytes")
    print(f"  tag     : {args.tag}")
    print(f"  entries : {len(entries)} total ({dll_cnt} DLLs, {pose_cnt} poses, {preset_cnt} starter presets)")
    print(f"  sha256  : {sha}")
    for kind, rel, raw in entries:
        if kind == KIND_MANAGED_DLL:
            dsha = hashlib.sha256(raw).hexdigest()
            dcrc = zlib.crc32(raw) & 0xFFFFFFFF
            print(f"  DLL     : {rel:18s} {len(raw):>10,} bytes  crc32={dcrc:08x}  sha256={dsha}")


if __name__ == "__main__":
    main()
