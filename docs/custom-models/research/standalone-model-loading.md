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
| Registering our resource as streamable (Route B) | Inferred viable; mount+register is one act (archive ctor). Full runtime sequence in §6. |
| Final confirmation | Needs a runtime pass (several linkages live in runtime-initialized memory). |

Offline reverse-engineering of the loading path is **complete**; the decisive next step is a runtime test
of the §6 sequence.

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
- **Route B — streamable-file registration (inferred viable).** Register our mounted resource as a *new*
  streamable file (its own id in table `0xABCC598`, resolving to our device entry), then clone a slot
  pointing at that id — and the game's own streamer loads our geometry. The streamer (`0x4EFC970`) was
  confirmed: it reads `FILES[index]` to get a 32-bit file id, resolves it via the device table
  (`0x98D4B30`) — file id = `(device_index << 16) | low16`, list A for device `0..0x3E7`, list B above —
  and streams the resolved entry. Setting `FILES[G]` to our id + the bit is exactly the write the mod
  already does for its clone.

  **Unification with the mount work:** the archive-open ctor (`0xFC2240`) both opens the `.rpf` *and*
  registers it in the device table (it calls the device registrar `0x55B2550` and stores the returned
  device index in the new object's `+0x0C` word). So mounting our `.rpf` through that ctor is the same act
  as registering it as a streamable device — and its entries become addressable by file id. The ctor needs
  the in-process context global, so this is a runtime operation. A plain folder mount does **not** register
  a device, so it alone yields no file id.

  End-to-end (inferred viable): at runtime, open+register our `.rpf` via the archive ctor → its entries get
  file ids → clone a model-store slot pointing `FILES[G]` at our id → the game streams our geometry when
  the new id is worn. Remaining unknown (mostly runtime): the exact archive-entry object layout the ctor
  fills, and which file id a given entry gets.

## 5. What is left

- One last offline pass: trace the archive-open ctor's entry-object layout and how an entry in our archive
  maps to a file id, to pin the exact runtime call sequence (open+register → file id → clone slot).
- Then a **runtime pass**: several linkages (the mount context globals, the archive-entry layout, the
  slot's backing field) live in runtime-initialized memory and can only be confirmed with the game running.
  A runtime checklist exists: dump a live slot's `entry+0x30`; read/write-probe `0xABCC598`/`0xABCC5B0`;
  the model registry; compare the direct-table read against `0x3B530`; open+register a test archive and
  read back its device index and an entry's file id.
- Item *registration as a first-class wardrobe entry* is a later (sharing) concern and is handled by the
  mod's own catalog/registry path, not required for preview loading.

## 6. Route B — the runtime sequence (for the runtime pass)

The offline reverse-engineering is complete; the sequence below is what to run with the game up.

1. **Open + register our archive.** Call the archive-open helper (`0xFC21C0`): it allocates the device
   object, then directly calls the ctor (`0xFC2240`), which opens the archive (magic `0x52504639`) and
   registers it in the device table (`0x98D4B30`), storing the device index in the object's `+0x0C`.
   The ctor needs the content context pointer (an in-process global) and our archive header.
2. **Read back the ids** (success only): device index at `+0x0C`. Bail if `+0x18` is still the `-1`
   sentinel or `+0x10` is null. (NOTE — corrected by the runtime pass, see §7: `+0x28` and `+0x30` of
   an *archive* entry are the archive size and a timestamp, not a file id / dict pointer. The
   streamable file id must be read from the file-table / store path, not from the archive entry.)
3. **Clone a model-store slot** (the mod's existing alias recipe) but set its file-table entry
   (`0xABCC598`) to **our** file id (and the bit in `0xABCC5B0`) — the one change versus the stock clone,
   which shares the original's file id. Point the style at the new id.
4. **Wear → stream.** The streamer (`0x4EFC970`) resolves our file id through the device table to our
   entry and streams our geometry into the slot.

**Runtime checks:** context global valid; open succeeds (`+0x18 != -1`); device index at `+0x0C`; the
streamable file id resolved via the file-table / store path (not the archive entry — see §7); the new
id wears without a crash (autosave off).

**Main risk:** step 1 reuses the content pipeline's context for a standalone archive; whether that behaves
correctly (vs a registered content pack) is the first thing the runtime pass must confirm. If it does not,
the fallback is to build the drawable dictionary from our resource directly (near the bind-lod-drawables
writer `0x469440` / the render-data builder `0x27BB3B0`) — not yet fully traced.

## 7. Runtime pass — results (read-only; two launchers)

A first read-only pass (process-memory reads only — no writes, no calls) confirmed the open+register
layer against the live game and corrected two offline guesses.

**Confirmed live:**

- The content context global the ctor needs is populated at runtime (holds a path string followed by
  in-image pointers).
- The device-table global `0x98D4B30` is a **pointer to** the table, not the table itself — the ctor
  reads it with `mov rcx, [rip+disp]` at `0xFC2464`. After one dereference: `[+0]` word = capacity,
  `[+2]` word = count, `[+0x10]` = list A (device indices `1..0x3E7`), `[+0x20]` = list B.
- List A holds the live archive objects (hundreds of the engine's own archives), and **every one
  carries the archive vtable `0x62FD890`** — vtable confirmed. Entry `+0x0C` = device index
  (sequential), `+0x38` = name.
- The registrar `0x55B2550` CAS-inserts the object pointer into the first free list-A slot, bumps the
  count word at `[+2]`, and returns the slot index (stored at `+0x0C`).
- The model store, the file table (`0xABCC598`) and the file-bit table (`0xABCC5B0`) are all live.

**Corrected (offline model was wrong):**

- For an **archive/device** entry, `+0x28` is the archive **size** and `+0x30` is a **timestamp** —
  not a file id and not a dict pointer. The `+0x28 file id` / `+0x30 dict` offsets describe a
  **model-store** entry, a different object type; the two were conflated. So the
  `(device << 16) | low16` file-id formula is **not** confirmed by these entries. The streaming file
  id that drives a worn drawable lives in the file-table / store path and must still be re-derived.
  **This is the one open link for the wear half.**

**Cross-launcher:** the same probe returns byte-identical results under two different launchers — the
layer is launcher-independent (the RVAs live in the guest game image, not the launcher).

**Helper `0xFC21C0` call signature (for the in-mod test):**
`extern "C" fn(out: *mut *mut c_void, ctx: *mut c_void, header: *const u8)` — on success `[out]` is
the archive object; `header` (if non-null) must begin with magic `0x52504639`; `ctx` is the content
context global. It opens from an **in-memory header**, so the in-mod test must pass our header bytes
and read back `+0x0C` / `+0x18` / `+0x38` incrementally before attempting any wear (crash-prone:
run with the game up and autosave off).
