# Custom models: platform architecture and strategy

This note captures the architecture and the strategic findings for turning "own models" into a
standalone, shareable capability. It sits above the low-level log in
[research-notes.md](research-notes.md): the research-notes hold the memory layouts and addresses, this
note holds the plan they add up to. Rules: VIper launcher names only (not the game or its version);
framework changes ship as a patch under `framework/`; no breaking of archive encryption.

## Vision

The mod becomes a platform with four milestones:

1. **Appearance customization** — shipped.
2. **Insert your own models as standalone objects** — current work (own geometry and own pictures on a
   piece, a separate model per custom piece).
3. **Share your work with others** — a modmaker authors items, previews/verifies them, and exports them
   to a transferable archive another user can drop in (a custom-model pack).
4. **Full "amateur DLC"** via extra content — clothing and body parts first, later vehicles, weapons, etc.

The resulting toolset must be made of **standalone solutions** (the mod, a Blender add-on, a packaging
utility) that each stand on their own.

## Three standalone components

| Component | Where it runs | Responsibility |
| --- | --- | --- |
| **Blender add-on** | offline | Author geometry + materials (fur, cloth, body-hide) and export an intermediate mod bundle (glTF + a material/metadata sidecar). |
| **The mod** | in game (runtime) | Read a bundle/archive, mount and register it, and drive the native menu to view, select, preview and debug your own items per character. A **reader/mounter** only. |
| **Packaging utility** | offline, own UI/CLI | Take the Blender export and build a transferable pack for sharing. The heavy archive-authoring work lives here. |

### forge9 stays an external, offline tool

[forge9](../../tools/) (our RPF9 toolkit) is used **as an external tool by the packaging utility**, never
embedded in the runtime mod. The runtime only needs a light **reader/mounter**, which the framework
already provides (see below); the heavy work (building an archive, encoding its tables, repacking) is
one-time and offline, on the modmaker's side. Keeping it external also keeps forge9's own licensing out
of the game process.

## How content gets into the game (the key path)

VIper's public mod API already exposes the game's own content-system load, so the mod does not have to
reinvent resource placement:

- `Game::mount_folder(prefix, folder)` — makes a host folder readable under a game path prefix (the same
  call the content system makes).
- `Game::mount_texture_pack(path)` — mounts a texture pack (data-file **type 491/592**, loader vtable
  RVA `0x6186950`, the `.ttpf` format). **This already covers our own pictures**: as of VIper 0.2.26 a
  texture pack can be mounted at runtime and its textures resolve by name after the index rebuild.
- `Game::load_data_file(kind, path)` / `load_data_bytes(...)` — the same call the content system makes
  when it enables a data file; backed by `DataFile::new(type_id, ...)` + load, i.e. `DATA_FILE_LOAD`
  (RVA `0x19F2320`). `DataFile::new` accepts any type id (< 682); the loader "hands the file to its
  type's loader".

Because the **game itself** indexes a file loaded this way, it reads our own headers and sizes and gets
the metadata right. That is why this path is sound where the earlier "repoint an existing resource"
route crashed: repointing reused another resource's cached page/size metadata, which no longer matched
our bytes. (Route map and the crash analysis are in the local research log.)

### What is already there vs. what is missing

- **Pictures/textures:** solved upstream. Our own texture becomes a `.ttpf` texture pack mounted with
  `mount_texture_pack` — no change needed beyond using VIper 0.2.26+.
- **Geometry/drawables:** *not* a data-file type. Later analysis showed the drawable dictionary is not
  loaded through `load_data_file`; it is streamed through the model store (`0xA92E700`) — the same store
  the mod already drives for its copy-under-new-id. Loading our own geometry therefore means registering
  our resource with that store/streamer, not adding a `DataFileKind`. The current approach is to register
  our mounted resource as a streamable file so the game's own streamer loads it (Route B), or to build a
  drawable dictionary from the resource (Route A). See
  [research/standalone-model-loading.md](research/standalone-model-loading.md). A small upstream helper in
  VIper may still expose the mount/registration, but there is no drawable data-file type to add.

## Standalone and sharing (milestones 3–4)

For a transferable pack the game should index the pack through its own content path rather than us
hand-rolling placement. Findings:

- The launcher (VIctory family) is a high-level emulation of the console platform the runtime targets:
  resource streaming and decompression are platform services the launcher shims. So the emulation layer
  serves runtime-added files on a resolved path — a pack placed where the content path resolves is read
  and decompressed by the launcher's file layer.
- The game's content-mount chain (pack enumeration via a per-level `dlclist`, then the setup/content
  loaders) is mapped in the research log, but a mod cannot call the mount directly — it is reached only
  through the game's own boot-time content-registration flow. The clean approach is therefore to let the
  game register our pack via that flow (declare it like the game declares content packs), not to call the
  mount ourselves.
- **Manifest format blocker:** the content manifests on this build are **PSIN binary documents with
  hashed field names** — there is no plaintext schema to hand-author, and the classic text-XML manifest
  shape does not apply. So authoring a manifest means either driving the framework's loader (preferred),
  or extending the packaging utility to decode/re-encode PSIN, or cloning an existing pack's bytes. This
  work lives in the **packaging utility** and only gates milestones 3–4 — it does **not** block authoring
  and preview (milestone 2).

## Preview and debug

- **Default (MVP):** the mod previews a model by its own simplified means — the existing in-memory
  redirect/replacement path (own geometry on a base piece), which is already proven in game. Zero
  dependencies, instant Blender→game loop.
- **Later:** the mod optionally calls the external packaging utility to temporarily pack materials and
  reads them back, which also validates the transferable pack format.

These are not exclusive: ship the redirect preview first, add the pack-and-read path on top of the
packaging utility when it exists.

## Open questions (in progress)

1. A full **inventory of everything that describes a clothing/body model** (geometry/skeleton/LOD,
   drawable dictionary, texture pack, component slots, item metadata incl. body-hide, shaders/materials,
   cloth, tint, decals, PBR maps, surface state, head blend) with one anchor and the container each lives
   in.
2. A **type mapping** that follows: each container → its numeric data-file type, plus the archive layout,
   so the Blender add-on's required outputs and the packaging utility's pack contents are fully specified.
