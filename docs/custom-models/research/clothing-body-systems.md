# Clothing & body systems: where models live, materials, fur, cloth, hide

Offline research on how character clothing/body parts are stored and shaded, toward authoring custom
clothing. All addresses are RVAs (image base 0x140000000). Format facts come from an offline RPF9 reader
and raw byte reads of real extracted data. "INFERRED" / "UNVERIFIED" mark anything not backed by parsed
data.

## Where clothing/character models live

Not in the base config archive (that holds only text/config). They live in the master content archive,
under content entries such as:

- `METAPED_ASSETS` — the bulk character-asset entry: thousands of texture-variation records (184 bytes
  each) plus wardrobe parts. Variation record layout (first 32 of 184 bytes): +0x00 u32 variation,
  +0x08 u64 part, +0x10 u64 diffuse key, +0x18 u64 normal key, +0x20 u64 extra.
- `METAPED_SETTINGS` — a nested archive of drawables (e.g. eye drawables); at least one member verified to
  decode end-to-end (renderable via glTF export).
- `CHARACTER_KITS`, `KIT_SETTINGS`, `KITPED_DEFINITIONS`, `OUTFIT_TAG_CATALOGUE`, `PED_METADATA_FILE` —
  catalogue / definition entries.

Clothing data is addressed by a `(device, low16)` file id (file id = device<<16 | low16) that the
streaming path uses against the model store at `0xA92E700` (slot-strided entries; the inner drawable-dict
pointer is at entry+0x30). The device table `0x98D4B30` and the file table `0xABCC598` are part of this
path but were not confirmable offline (no running-game memory). The exact device/low16 split is INFERRED
from prior runtime RE, not re-verified here.

Metadata structures (from the offline reader):
- Part table (PSIN, struct hash 0x101): 64-byte entries — +0x00 u64 id, +0x08 24-byte properties map,
  +0x20 u64 id (repeated), +0x28 u64, +0x30 u64, +0x38 u32, +0x3C u8 kind. Node = 16 control bytes + 16
  entries; a slot is occupied when its control byte's top bit is clear.
- Variation struct hash 0x37e52277, record size 184.
- Wardrobe struct hash 0x8dcb4cf5; a wardrobe part has a u32 id and a u8 kind at +0x3C.

## Materials and shaders

Character materials use the same joaat-hash shader scheme as any drawable (see `resource-formats.md` for
the parameter vocabulary and the joaat algorithm). Measured facts:

- A hair drawable, an eye drawable, and skin/face drawables all share the same 5-binding shader shape:
  `diffusetex` + `speculartex` + `speculartex2` + an unnamed param (0xcdb6a6b5, whose name_hash echoes
  `givemechecker`) + `bumptex`. The shader-group therefore carries **no** hair/fur/skin identity signal by
  itself — the same binding set spans very different materials.
- Shader names are not strings in the binary. Candidate names ("hair", "fur", "skin", "cloth",
  "clothped", "haircard", ...) joaat-matched **none** of the observed shader hashes. So there is no
  name-known "fur" or "hair" shader identifiable offline.

## Fur / hair

No dedicated fur shader is identifiable from the shader group. The executable instead exposes a hair
**pipeline**: strings such as "Misc Hair Alpha", "hair_resolve" (alongside "pixelDissolve" /
"alphaResolve"), "Hair Bedding", and the clothing classes "PlClthHair" / "PlClthAccs" / "PedClothes".
This points to hair being an alpha-tested / alpha-resolve render pass over ordinary geometry, rather than
a distinct material flagged in the drawable.

A hair-band accessory drawable inspected offline is a single thin geometry (one mesh, ~4k verts, no
near-duplicate shell layers, one texcoord set). That is consistent with card/band geometry, not a
volumetric shell technique. Volumetric fur, if used, is not demonstrable from the drawable data alone —
it would have to be a render-pass/shader feature. What would positively identify a fur/hair draw:
a distinct shader hash, multiple near-coincident shell geometries, alpha-test/blend flags in the
shader-group bytes (the reader does not expose these), or a hair-card UV pattern. None was observed.

## Body-hide (how a garment hides the body underneath)

Hide is real but is **not** a bitmask in the per-part entry. Byte-reading a real part catalogue (76
occupied parts): the one unread u32 at +0x38 is identically 0 for every part; the 24-byte properties map
words are either constant, a per-part index-like value, or a weak packed pair — none behaves like a
"hides component slot N" bitmask, and none separates cleanly by `kind`. So the per-part hide mask is not
visible offline.

Where hide *does* show up:
- A dirt/layer format string `skindirt.%s.rgb` / `clothdirt.%s.rgb` / `hidedirt.%s.rgb` (a three-layer
  skin/cloth/hide dirt descriptor) near RVA 0x6784869.
- Editor/UI strings in the launcher's data sections: "hide_upper" / "hide_lower", "wr_hide", a part action
  "hide", and "mesh: hides other parts of the body".

INFERRED: the hide/component relationship is resolved at runtime (in the ped component / appearance
system), not stored as a simple per-part bitfield in the catalogue.

## Cloth / soft bodies (verlet)

No cloth/verlet/pin data is parseable offline, and a worn leg-garment drawable carries only standard
skinned-mesh attributes — no pin flags, no edge/constraint list, no separable cloth block. A raw scan of
such a garment archive finds zero cloth-schema keywords.

The cloth model itself is described by a physics schema embedded in the executable (string blocks near
RVAs 0x67876EA / 0x6787732 / 0x6787881). Its field set: density, elasticity, memory, springconstant,
halfheight, secondSurfaceMaxHeight, polys, verts, numTotalPoints, edges, pervertattribs, gravityFactor,
buoyancyFactor, boundflags, plus a grid (numPointsX/Y, cellSizeX/Y) and rigid-body/collision fields
(boundsource, bound, centroid, RadiusAroundCentroid, inertiaScale, angularV/linearV). This is a
grid-based spring/cloth simulator.

INFERRED: character cloth is **sim-only** at the character level — the authorable input is bone-weighted
mesh + sim parameters, not a separate on-disk cloth resource inside the garment drawable. The byte layout
of any cloth data block was not recoverable offline.

## Layered material system (dirt / wet / blood / heat / stubble / snow)

A character/clothing material supports several environment/appearance layers, evidenced in the executable
and the launcher's appearance tables:

- Dirt: skin / cloth / hide variants (`*dirt.%s.rgb`), with rate / strength sub-parameters
  (`peddirt.rate.%s`, `*dirt.%s.booststrength` / `corpsestrength` / `basestrength`).
- Wetness: `tiled_lighting_wetness`, `environment_wetness_head/body/legs`.
- Blood / abrasions: `blood_head` / `blood_body` / `blood_legs`, `bloodloss_*`, `abrasions_*`.
- Heat: `PlHeatFac`, `heatresistant`.
- Stubble: `stubble` / `stubblecolor` / `stubbleHair`.
- Alpha/resolve: `hair_resolve`, `alphaResolve`, `pixelDissolve`.

These layers are named in UI/appearance data, not as a single per-drawable parameter-hash table. The six
unnamed shader parameter hashes (see `resource-formats.md`) did not joaat-match any layer texture name
(`dirttex`, `wrinkletex`, `detailtex`, `snowtex`, `stubbletex`, ... and `.rgb`/compound variants, ~24k
candidates, zero matches). INFERRED: layer application is shader-side, driven by the appearance system,
not by per-drawable texture bindings we can author directly.

## Summary for authoring

- Custom **world/standalone objects**: reference a drawable via a changeset `RPF_FILE` entry in our own
  pack (the content-pack route in `native-content-load.md`).
- Custom **clothing**: reference a drawable via a variation record (diffuse/normal keys), which lives in
  the hashed character-asset data — not hand-authorable with current offline tools.
- Fur/hair and body-hide and cloth are runtime/shader/appearance-system features, not per-drawable flags
  we can set by editing geometry; authoring them means feeding the ordinary inputs (geometry, skin
  weights, textures, sim parameters) and letting the engine's passes do the rest.
- The gating tool for any of this is still a drawable/texture **encoder** (see `resource-formats.md`).
