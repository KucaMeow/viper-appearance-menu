# Standalone model loading — research log (forming & loading an archive)

Static analysis + mod-source reading. RVAs are image-relative (base aside). This log tracks the two
halves of the standalone-models goal: **forming** our own archive and **loading** it so the game streams
our geometry. Companion to [research-notes.md](../research-notes.md) and
[architecture.md](../architecture.md).

## Summary of where it stands

| Piece | State |
|---|---|
| Forming a `.rpf` archive | **Research complete** — layout fully specified; a packaging utility can build it. |
| Mounting the archive | Structurally mapped; the clean call is runtime-only (reuses in-process globals). |
| Loading geometry into the model store | Structurally mapped; the mod already drives the store at runtime. |
| Registering our resource as streamable (Route B) | Current RE focus. |
| Final confirmation | Needs a runtime pass (several linkages live in runtime-initialized memory). |

## 1. Forming the archive — specified

The archive layout is fully recovered (verified against a toolkit that reads/writes it):
- 0x40-byte header; magic `0x52504639`.
- Table of contents: 24-byte records (record stride must be 24).
- Payload: zlib chains (CMF 0x78), 64 KiB chunks, 16-byte padded.
- Table encryption: CBC with a fixed TAG_IV (`C17AAD4C53D60EFAD601D6AEBA5FC60E`), key selected by key id.
- Trailer preserved.

No further reverse-engineering is needed to **build** an archive; it is a packaging task for the offline
utility.

## 2. Mounting the archive (device layer)

The game exposes a file-device layer the launcher already uses for folders:
- `DEVICE_MOUNT_AS 0x1FB2210` mounts any device object under a path prefix; mount table `0x78F5EC0`
  (capacity), `+0x4`/`count`, `+0x8`/`entries`, lock `0x78F5ED0`; mount-insert helper `0x12C5670`;
  first-mount special case at global `0x693A270`.
- Folder device: ctor `0x165FA50` + init `0x28CB210` (this is the launcher's existing `mount_folder`,
  fully callable).
- Archive (packfile) device: alloc a 0x60-byte device (`0x4D9C160`), ctor `0x FC21C0` (magic check when a
  header pointer is passed; `rdx` = context; `r8` = header or null), then `DEVICE_MOUNT_AS`, then a
  post-mount setup slot `vtable[0x3b8] = 0x573D7F0`. Device vtable `0x62FD890`.

**Verdict:** the archive-open ctor takes a *context* pointer that the content pipeline passes as a fixed
in-process global (`0x74539F6`, and `0x74539D5` for the post-mount slot). These are not reconstructable by
static analysis but are valid at runtime, where the mod executes — so a packfile mount is a **runtime**
operation, not an offline one. A passed header pointer takes a pure-copy path (`0x4DAC8F0`) that avoids the
asset-manager path but not the shared ctor tail. For preview, the already-working **folder mount** is the
pragmatic carrier.

## 3. Loading geometry into the model store

The drawable-dictionary store (`0xA92E700`) is a slot pool:
- get-entry `0x3B530`: id masked with `0x3FFFFF`; per-slot bit array at `store+0x60`; slot pointer array at
  `store+0x38`, element stride at `store+0x40`; the drawable dictionary pointer is at `entry+0x30`.
- entry writer `0x469440`; outer request wrapper `0x27BFB60`; per-entry append family
  (`0xF9F000/0xF9EEF0/0xF9EE00/0xF9ECF0`) via stub `0xF9ECB0` + dispatch table `0x6750B98`; resolve
  cascade `0x441020 → 0x4DA2470 → 0x3B530`.

The shipped mod already manipulates this store at runtime (see its copy-under-new-id). It implements its
own slot/pool/bucket math over the store header (BASE `+0x08`, CAP `+0x10`, OBJECTS `+0x38`, IN_USE `+0x60`,
POOL `+0x80`, BUCKETS `+0x90`), with a 16-byte pool entry `{u64 key, u32 slot, u32 next}`, and a separate
model registry (16-slot groups of `0x290`, slot `0x28`).

**Key finding:** the mod reads **and writes** the streamable-file table `0xABCC598` and its bit table
`0xABCC5B0` at runtime. The clone does not build a drawable dictionary; it **shares the original's file id**
and lets the game streamer fill the slot when the new id is worn.

## 4. Two routes to load *our own* geometry

- **Route A — drawable-dict builder.** Construct a drawable dictionary from our resource and set
  `entry+0x30`. No such constructor exists in the mod or the launcher today; the RE target is the engine
  function that builds a dictionary from a streaming object (near the bind-lod-drawables writer `0x469440`
  and the render-data builder `0x27BB3B0`).
- **Route B — streamable-file registration (current focus).** Register our mounted resource as a *new*
  streamable file (its own id in table `0xABCC598`, resolving to our device entry), then clone a slot
  pointing at that id — and the game's own streamer loads our geometry. This reuses the mod's proven
  file-table writes and the mount work above. Open RE: the file-id ↔ device/entry mapping and the
  registrar that assigns a new file id.

## 5. What is left

- One or two more RE passes to nail Route B's registrar (or, failing that, Route A's dictionary builder).
- Then a **runtime pass**: several linkages (the mount context globals, the slot's backing field) live in
  runtime-initialized memory and can only be confirmed with the game running. A runtime checklist exists:
  dump a live slot's `entry+0x30`; read/write-probe `0xABCC598`/`0xABCC5B0`; the model registry; compare
  the direct-table read against `0x3B530`.
- Item *registration as a first-class wardrobe entry* is a later (sharing) concern and is handled by the
  mod's own catalog/registry path, not required for preview loading.
