# How the game finds the model of a piece (static analysis, 2026-12-03)
- 0x3E4AB30 fills a 0x80-byte description of piece+style: out+0x10..0x28 = the four u64 from style+8..+0x20 (inherited from the parent when 0).
- Caller 0x2791FA0 -> 0x278F750 -> 0x278CFF0 turns it into five u32 names, then:
  - model: 0x2BC4950 looks in store 0x7BDF040, then store 0x7BDF118
  - four textures: 0x2BC4BF0 looks in store 0x875A080
- Store: map entries {u32 hash, u32 slot, u32 next} at +0x80, buckets +0x90, count +0x98; module id +8; same layout as asset_store.
- NOT known: how the u64s become the u32 names (in 0x278CFF0); how to add a slot (Scaleform's is vtable slot 28) and give it a file;
  how the loader gets bytes for a slot; the model file format. VIper's mount_folder only makes files readable, it does not add them to a store.
- Next, with the game running: read the three stores, map a worn T-shirt to its slot, read the streaming entry of that slot.

## Model file (2026-12-03, checked on one crop T-shirt, hash 9F9FC2DE)
- Exported .rsc = sys page (29,520 B) + gfx page (393,216 B). Mesh blob = buffer 2 (LOD0) and 3 (LOD1) at gfx+0 / +0x3C2D0.
- Vertex order equals model.glb's. Positions: section 0 at blob+128, 8 bytes per vertex:
  bits 16-31 axis0 (glb y), 32-47 axis1 (glb x), 48-63 axis2 (-glb z); bits 0-15 hold the low bytes of axis0 and axis1 (which is which: not checked).
  value*step+base; step/base are in model.json (drawable.buffers[].mesh_blob); axes 0,1 have 24 bits.
- Triangles are in meshlet buffers 0 and 1 (not decoded), so only same-topology edits are in reach first.
- Plan: wear the piece, find its drawable (store 0x7BDF040 by joaat of the name; slots probably as txd_store: +0x38/+0x40/+0x44),
  overwrite section 0 in memory, see if it shows. Tool: tools/research/probe.py NAME (read only), with the game running.

## Live check (2026-12-03, piece 4C56ADAE worn)
- style+8 (u64) is the model GUID. SixNG work/index/asset_drawables_v2.json by_guid maps it to the drawable name
  (4C56ADAE -> cc1875d364c93a8f -> tshirtcrop_fr1_010_regular_cc_un_short_full).
- Loaded drawables keep their .rsc sys page in memory (name string "<name>.#dr" inside); buffer struct +24 = pointer to its gfx data.
- All 3 copies (3167 / 2222+1113 / 599 vertices) compared: first 64 bytes of every buffer equal to the exported file.
- gfx pages are PAGE_READONLY mapped memory: probably write-tracked. So write from inside the process (the mod), not from outside.
- Copies move: addresses must be found again each time. Stores 7BDF040/7BDF118 are not the drawable store.

## Tools found (2026-12-03)
- OpenRage (github.com/ragetools/openrage, MIT): geometry_encode.rs writes positions, normals and meshlets for this model format; "no file written has been tried in the game"; its loader does not serve streamed models.
- geometry: blob header +0x60 origin(3f), +0x6C axis word, +0x70 step(3f). Position bytes: lane A = 3,2,1; B = 5,4,0; C = 7,6.
- Emulator (victory-gpu/src/watch.rs): pages it copied are read-only; the first in-process write faults, is noted, and the copy is refreshed.
- mod: src/mesh.rs = "Debug: test mesh" (piece 4C56ADAE only).

## Materials (2026-12-04)
- Shader record in the drawable's sys page: +0x00 hash (live: effect pointer), +0x08 parameter block (constants), +0x10 texture table, +0x20 parameter infos (header 8 bytes: +1 texture count, +4 parameter count; then {hash, word}; a texture's word is its place * 4).
- Texture table entry live: bit 63 set = handle of a streamed texture; clear = pointer to a texture object (as the tint palettes inside models). The mod writes the latter (runtime texture object from VIper's txd). NOT tested in game.
- Garments of ped_standard_muv family (d5ed50f4, ea8d09d0, 39ddb9ca...) have no diffusetex; 7574b09b, 76c45dd8, 84af5c61, 81153bcc, a9dfb1e7, 428b44d6 have. src/models.bin marks those models (bit 7 of the length).
- Next if the link works: material transplant = point a custom model's shader pointer at a shader record of a diffusetex garment (vertex streams must fit), so any base can show a picture.
- Risk: what the game does with our texture object when it unloads the drawable (reference count) is not known.
- the awesome reverse-engineering link list is only a list of links; nothing there swaps a model in game (checked 2026-12-04).
- 2026-12-04 fixes: shader+0x20 (infos) stays a file pointer in memory (0x50000000 + offset). An untagged texture entry points at texture+0x50 (link object, vtable 0x61ECDA0, +8 = the texture), checked on the hat's default entry and on the mod's own 1024x1024 picture.

## Per-character copies (2026-12-04)
- A worn piece has its own copy of each shader record (effect, block, texture table) on the heap, made when it is put on; color comes from the model's table. So the mod changes the model's link, then takes the piece off and puts it on (mesh.rs put_on_again).
- Seen: group copy {vtable, +0x10 array of shader copies, count u16}; pairs {model LOD pointer, group copy} in a part block; an array of part blocks. Path from the ped not found (4 pointer levels searched).
- Blender add-on: tools/blender/appearance_menu_tools.py, headless test in tools/research/bl_test.py.

## Body hiding and numbers (2026-12-04)
- Style record +0x60 -> list of {u32 layer, 256 bits}, u16 count at +0x68; bit n-1 hides region n. Layers: b4d9d470 upper, e0622b84 lower. +0x78 is a second list, not understood.
- Numbers: parameter word & 0xFF == 3: offset (word >> 8) & 0x3FFF, count word >> 22, in the buffer *(shader+8) points at. Checked: bumpiness, tintoverride, fresnel read right.
- Hat: the character's copies hold our picture (checked in memory); the fur is colored separately, so a hat with fur is no test. New tests: Bikini picture test, Mask picture test.
- blender/pieces.json: model -> piece IDs, picture, hidden parts (made from live memory by tools/research/mkpieces.py).

## Rows (2026-12-04)
- ped+0x28 -> D; D+0x300 and D+0x5C0 -> two lists of rows; first row at +0x68, 0x80 bytes each, begins with 8 bytes of 0xFF. Row: +0x18 color picture (streamed handle, or a texture object), +0x20 tint palette (texture object; plain = the engine's default), +0x28 bumps, +0x30 detail (7c0055b9), +0x38 shine 2 (739e3d0d).
- The row's color also goes into place 4 (cdb6a6b5) of the character's shader copies when they are made. Model place 0 is not what is seen on bikini and mask.
- The mod finds its row by two of the model's own bumps/detail/shine-2 handles and keeps writing the picture (mesh.rs fill_rows). Not tested in game yet.
- 2026-12-04: rows with a tint palette show palette[gray of the picture], so our picture with a plain palette came out white. Now: texture.png = gray indices (2k+1)*255/256, palette.png = 256x8, 128 colors two texels each, stored linear; the mod puts palette.png into the row's tint. Not tested in game yet. Which channel is the index, and sRGB handling, are guesses.

## Own pictures through GPU views (2026-12-04, works in game)
- Changing material tables or the character's copies after load changes nothing on screen: the GPU reads textures through views ("vVIE" records, 32 bytes, in the heap at 0x410000; slot = (record - 0x410000) / 32). A placed view's words: low 32 bits of the address, then kind 2 << 30 | shape << 8 | address bits 32-39.
- Each frame the game writes per-draw blocks of slot numbers (0x100 bytes, in a ring); position 0 is the row picture, position 4 is the picture the palette index comes from.
- A streamed handle (bit 63) points to 8 bytes whose bytes 6-7 are the texture's number; the game's list at RVA 0x09C3E108 holds 16-byte entries, entry n -> texture object. Texture object +0x30 -> {5, 64-bit name hash}; link at +0x50, link+0x18 -> its view.
- The row's original color handle (the mod's cell old for ROW_COLOR) names exactly the texture the piece is drawn with. Copying our picture's view (32 bytes) over that texture's view shows our picture (mask and bikini confirmed by the user, colored by the row palette).
- Don't point other links/objects at our view: freeing then breaks the slot list (crash). Copying view contents is safe; mesh.rs keep_pictures does it every frame and restores on take-off.
- The game rewrites the view when more mips stream in: brief flashes of the game's picture remain (rarer with the per-frame check). A full fix needs to catch that write.
- Runner source (Broadside-RT) helped: crates/victory-gpu/src/descriptor.rs (record format), draw.rs (bakes).

## Stand-alone assets: what stands in the way (2026-12-04, research only)
- The runner reads the game's files straight from the game folder (victory-hle files.rs only maps drive letters), so files we put there are seen.
- Archives are RPF9 ("9FPR"). SixNG reads them by carving zlib streams; it reaches the table of contents only by running the game executable's own code, so the table is protected. A new archive the game accepts would need that protection (we don't break it), unless the game also takes open archives (not checked).
- The game has a pack system: pack/<name>/<name>.rpf, strings "common:/data/levels/%s/dlclist.xml", "setup2.xml", "%s.rpf". The pack list lives inside common.rpf, so a new pack needs a hook that adds its name, plus an archive the game can read.
- No loose-file streaming names found in the executable (no RegisterRawStreamingFile-like string); the mod already makes textures through the game's own calls (tex_request, txd_store), which is the closest thing.
- Resources would also have to be written in the game's compiled formats (drawable, texture dictionary); only readers exist (SixNG).
- New catalog entries: catalog.rs reads the piece tables in memory; adding entries at run time is untested.

## Other tools (looked at 2026-12-04)
- forge9 (nineforge0/forge9): RPF9 decrypt/list/extract and repack with the TOC enciphered again; patch mods (mod.toml). Says no signature check was found in the game's loader, but no in-game load was tried.
- OpenRage (ragetools/openrage): says the game checks a signature over the TOC when it mounts an archive, so rebuilt archives (add/build/dlc create) are refused; only same-size patched copies keep the signed table (also not tried in game). Its or_loader.dll (victory mods folder) serves loose files: data/<device>/<path> through the fiPackfile vtable at RVA 0x62FD480 (meta/xml/ymt/zmt: peds, outfits, tables), stream/*.gfx UI movies, and files/<path> through CreateFileW/DirectStorage (e.g. ttpf texture pools). Models and textures through the streaming store are not served yet ("waits on a streaming-store seam"). Writers: ttpf replace (texture pack with one texture replaced), in-place geometry replace in a drawable.
- OpenSix (cyberpulse2077/OpenSix): browser/exporter; makes unsigned RPF9 archives (likely refused by the game) and converts to formats of older games on the same engine.
- RageForge (nullbrik), openRAGE (Two-Play): read-only for this game. rage9-re: script data (PSO) and animation (crAnimation) decoders, read-only.
- Way to own assets these point to: new catalog entries as loose data files (loader seam known), a copy of a base drawable/texture with our geometry and pixels (writers exist in OpenRage), served to the streaming store under a new name (the missing piece for everyone).
- Catalogue: SixNG says clothing items live in streamed wardrobe meta resources in packs.rpf (struct f795e8ba, one per ped model), not in path-named data files, so the data/ file seam doesn't reach them. A piece's style names its drawable by model GUID; a new catalogue entry that names an existing drawable still shares (and conflicts with) that drawable. So the crux for own assets is the streaming store: registering new resources (drawable, texture dictionary, wardrobe meta) whose bytes come from us.
- Tried and removed: wrapping the runner device's view methods (vtable of the device object the game keeps at RVA 0x075DEFF8; slots 0x90 CreateShaderResourceView, 0xB8 CopyDescriptors, 0xC0 CopyDescriptorsSimple) to put our view back right after each write, and copying it through CopyDescriptorsSimple. The mask still flashed, while a watcher saw neither the view nor the streamed list change, so the flash comes from somewhere not yet found.
