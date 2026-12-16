# Resource formats: content fileTypes, drawable, texture, and authoring feasibility

Offline research on what a content pack can carry and the on-disk format of each resource kind, toward
authoring our own models/textures. All addresses are RVAs (image base 0x140000000). Offsets into resource
structures are byte offsets. Format facts are taken from an offline RPF9 reader that fully decodes these
resources (it exports geometry to glTF), cross-checked against real extracted packs.

## Content fileType enum (what a pack carries)

A pack's changeset `.meta` lists items, each with a `<fileType>`. Across real packs, 30 distinct
fileTypes appear; the common ones:

- `RPF_FILE` — a nested `.rpf` archive. This is the physical container for level/world geometry and most
  bulk content (by far the most frequent item type).
- `BINK_FILE` — video (`.bk2`).
- `TEXTFILE_METAFILE`, `AUDIO_RPF_FILE` — localisation / audio metadata archives.
- `TILED_TEXTURE_FILE`, `TILED_TEXTURE_DUPE_FILE`, `VFX_TEXTURE_ATLAS_METADATA_FILE` — virtual tiled
  texture-DB paths (resolved through the content manager; no loose file on disk in the pack).
- `GAME_SHAPE_LAYER_FILE`, `SCENARIO_MANIFEST_FILE`, plus many single-use metadata types (door logic,
  camera data, loot tables, item-database catalogues, progression stats, etc.).

Key takeaway: the content-pack path carries **world/level** content. None of the world packs examined
carry character/clothing drawables directly — there is no `DRAWABLE_*` / `TXD_*` / `PED_*` fileType in the
observed set. Clothing/character models reach the game through a different subsystem (see
`clothing-body-systems.md`). The fileType enum strings are **not** stored in the executable; the values
come only from pack XML.

## Paged-resource wrapper

Streamed resources (drawables, textures, etc.) are paged resources:

- Virtual segment base `0x50000000`, physical segment base `0x60000000`, segment span `0x10000000`.
  A pointer is split into `segment = ptr / span` and an in-segment byte offset.
- Magic `0DRP` at offset 0, or after a leading zero u64 at offset 0x10. The u32 right after the magic is
  the version tag. A plain paged resource may instead be a zero u64 at +0 followed by a virtual pointer
  at +8.
- Page counts live inside the resource's system segment: at (system pointer + 8) there are two u8 values
  — system page count and graphics page count.

## Drawable format (`0DRP` / ".ydr")

Top-level header is 176 bytes:

- +0x00 = 0
- +0x08 page map pointer (standalone drawable: required; a dictionary member: 0)
- +0x10 shader-group pointer (required)
- +0x18 skeleton pointer (for a fragment, points to the embedded drawable)
- +0x20 center (vec3), +0x2C radius (f32, 0..1e6)
- +0x30 bounds min (vec3), +0x40 bounds max (vec3) — finite, min <= max
- +0x50..+0x68 four LOD-group pointers (LOD0 required; LOD1-3 null-or-pointer)
- +0xA8 name pointer

Chunk graph: LOD group `{ptr models, u16 count, u16 capacity}` -> model (+0x08 geometry pointers, +0x10
u16 count, +0x20 shader-index array) -> geometry (+0x08 vertex buffer, +0x40 index descriptor).

Vertex buffer (80 bytes): +0x08 u32 element count, +0x0C u16 stride, +0x18 data pointer (into the graphics
segment), +0x40 layout pointer. Layout (320 bytes): a u32 offset per semantic; element sizes at +0xD0,
formats at +0x104, flags at +0x138 (`vertex count << 10 | 1`). Vertex data begins with 16 u32 attribute
descriptors (`format | offset << 7`). Position format 66 = 8-byte quantized (bias + scale + per-lane
bits), 99 = float3. Normal (semantic 4) = one u32 per vertex, octahedral unorm10 pair. Texcoords
(semantics 28/29) = snorm16x2 with an f32 scale, or float2. Colour (semantic 24) = RGBA8.

Index data is clustered: per-cluster packed records give vertex/triangle counts and starts, triangle
corners are 7-bit indices remapped through a u16/u32 global vertex table. The index stride (2 or 4) is
flagged in the buffer head.

Classification: a resource is a standalone drawable, a drawable dictionary, or a fragment (embedded
drawable at +0x18). A "0DRP metadata resource" with no graphics pages is static data, not a drawable.

## Texture format (`RDS5` / ".ttpf")

Texture stores are `RDS5`:

- Header: magic `RDS5`, chunk count (u32 at +4), an etpf pointer (u32 at +0x10, shifted left 8).
- At the etpf header: a texture count; then per-texture descriptors, 16 bytes each:
  - width = (d0 & 0x3FFF) + 1
  - height = ((d0 >> 14) & 0x3FFF) + 1
  - mips = (d0 >> 28) + 1
  - dxgi = (d1 & 0x3FF) >> 3
  - array size = ((d1 >> 10) & 0x3FF) + 1
  - tile mode = (d1 >> 24) & 0xF
  - virtual start = (d2 & 0x1FFFFF) << 12 (4 KiB granularity)
- dxgi formats: 28/29 RGBA8; 70..72 BC1; 73..75 BC2; 76..78 BC3; 79..81 BC4; 82..84 BC5; 87/91 BGRA8;
  94..96 BC6H; 97..99 BC7.
- Codecs: stored (raw), zlib, and BCPack variants for BC1/BC3/BC4/BC5/BC6H/BC7.
- Tiling: tile mode 0 uses 64 KiB tiles; other tile modes use 4 KiB tiles (a detiling pass is needed to
  recover a linear DDS). Pixel decode is BC block decode after detiling.

## Material / shader parameter vocabulary

Shaders are identified by a joaat hash (u32). The known texture-parameter names (joaat preimages
recovered) are:

| hash | name |
|---|---|
| 0xc8e8c282 | diffusetex |
| 0x1e77bf4c | bumptex |
| 0xc6f46e79 | speculartex |
| 0x739e3d0d | speculartex2 |
| 0x2c8d7182 | tintpalettetex |
| 0x8e0d63ee | emissivetex |
| 0x8adb8480 | materialid |
| 0x5c74c225 | givemechecker |

joaat (verified to reproduce all of the above):

```
h = 0
for each byte b of name (b &= 0xFF):
    h += b;  h += h << 10;  h ^= h >> 6         (all u32 wrapping)
h += h << 3;  h ^= h >> 11;  h += h << 15
```

Shader names themselves are **not** stored as strings in the executable — only the hashes appear in data.
Six parameter hashes seen live in character materials (0xcdb6a6b5, 0x12f4ebeb, 0x0814a7fc, 0x50786037,
0xf7589342, 0x7190cd19) did not match any obvious preimage across a ~24k-candidate sweep; their names
remain unknown.

## Authoring feasibility (the write side)

The offline RPF9 toolkit is **decode-only** for drawables and textures. It can store raw bytes into an
archive entry and verify the round-trip (re-reading via its decoder; if the original entry was zlib, the
replacement is re-wrapped in a zlib chain, 64 KiB blocks, 16-byte aligned), but it has **no encoder** that
produces a drawable or texture the game can load. Model export is one-way (to glTF/obj); texture export
rasterises mip0 to DDS/PNG. There is no writer that takes author-time geometry/pixels and emits a valid
`0DRP` drawable or `RDS5` texture.

A minimal standalone drawable (reader contract, not a verified writer spec): the paged wrapper + the
176-byte header with +0x08 page map, +0x10 shader group, +0x50 LOD0 and +0xA8 name all present and
resolving, finite bounds with min <= max and radius in 0..1e6, LOD1-3 null; one LOD group -> one model ->
one geometry -> one vertex buffer + one index descriptor, and one shader-group entry with a single
diffusetex binding. Several interior slots (center vec3, the index descriptor's upper 8 bytes, the
shader-group list/entry/table write values) are not re-derived from the reader and remain UNVERIFIED for
writing.

Blockers to shipping a hand-authored drawable today:
1. No drawable/texture encoder (the single largest gap).
2. Page/alignment layout of the paged wrapper is reader-verified only, never written.
3. No `texture_key -> texture store` resolver on the authoring side.
4. The resource-to-file-id/device resolution (file id = device<<16 | low16) has no authoring helper.

Already solved (see `native-content-load.md`): unsigned mount, active content-pack register. A signature
(`.psin` manifest) is needed only for boot-time indexing as a shareable content pack, **not** for the
runtime content-load path. The master content archive is enumerated from a data-driven manifest, not a
directory scan.

Verdict: end-to-end drawable authoring is not feasible with the current offline tools. The decisive
missing piece is an **encoder** (drawable + texture) — the inverse of the existing decoder — plus the
page-layout/alignment writer and the texture-key resolution step. That encoder is the natural core of an
authoring pipeline (e.g. a Blender exporter + an offline packager).
