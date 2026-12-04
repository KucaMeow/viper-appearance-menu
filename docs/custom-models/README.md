# Custom models: state of the work

This branch (`dev_custom-models`) holds everything found so far about putting your own 3D models and pictures on worn pieces. It is written so that a person, or an AI agent working for them, can pick the work up from here.

## Goal

Your own 3D model with its own UV layout, worn on a character like any piece (and the same for body parts). Later: models fully separate from the game's own assets, a finished Blender add-on, and a rigged model (for example from Mixamo) used as a whole character.

## What works (checked in game)

| Part | How | Code |
| --- | --- | --- |
| Own shape | The vertex and index buffers of a base piece are rewritten in memory, skinned to the base's bones | `mod/src/mesh.rs`, `mod/src/geo.rs` |
| Hiding the body under a piece | The style's list of hidden body regions is rewritten | `mesh.rs` (`hide`) |
| Material numbers | Shader parameters of the base (bumpiness, tint, ...) | `mesh.rs` (`numbers`) |
| Own picture | Gray values index a 256x8 palette. The picture and palette go into the character's row; the GPU view of the base's own picture gets a copy of our picture's view | `mesh.rs` (`fill_rows`, `keep_pictures`) |
| Menu | "Custom models" lists only folders that hold models. "Test pieces" in the main menu takes everything off and puts on models with `test = yes` | `mod/src/lib.rs`, `mod/src/custom.rs` |

## Known problems

- A picture can flash back to the game's for a moment while the base's texture streams in more detail (seen on a mask, not on a bikini top). The mod puts the view back on every frame; wrapping the runner's device methods that write views (CreateShaderResourceView, CopyDescriptors, CopyDescriptorsSimple) and copying our view back through them did not help either, and was taken out again.
- The picture and shape change for everyone wearing the same base piece.
- Colours only through the palette (up to 128).

## Where to read next

1. [research-notes.md](research-notes.md): every finding, with memory layouts, addresses (RVAs of the supported executable) and dead ends. Newest sections are at the end.
2. [guide-ru.md](guide-ru.md): the user guide (Russian): getting a base piece out, editing in Blender, files a custom model needs.
3. [future.md](future.md): the wanted features and what stands in their way.
4. `tools/blender/appearance_menu_tools.py`: the Blender add-on (search a base, fit a model, hide body parts, export to the mod). `pieces.json` is its table of bases.
5. `tools/research/`: the Python scripts used to read (and in two cases write) the running game's memory. See its README.

## How the picture swap works (short)

- Rows: `ped+0x28 -> D`, `D+0x300` and `D+0x5C0` list rows of 0x80 bytes. Row `+0x18` is the colour picture, `+0x20` the palette. The mod finds its row by the base's own texture handles.
- A streamed handle (bit 63 set) points to 8 bytes; bytes 6-7 are a number into the game's streamed texture list (RVA `0x09C3E108`, 16-byte entries, entry -> texture object).
- A texture object has its link at `+0x50`; `link+0x18` is its view: a 32-byte record in the descriptor heap at `0x410000` (`vVIE` tag; the runner's format is documented in its source, `descriptor.rs`).
- The row's original colour handle names the texture the piece is drawn with. Copying our picture's 32-byte view over that texture's view shows our picture. Pointing objects at our view instead breaks the slot list and crashes.

## Next steps that were planned

- Own assets: the crux is registering new streamed resources (drawable, texture dictionary, wardrobe meta) whose bytes come from us. Clothing items live in streamed wardrobe meta resources, not in path-named files, and archives carry a signed table of contents. See the end of `research-notes.md`.
- Blender add-on: bring it in line with what works now (palette pictures), test it on real pieces.

## Rules this project keeps

- Texts in the repository talk about the VIper launcher only, not about the game or its version.
- No files of the framework's developers go into the repository; framework changes are a patch (`framework/`).
- No breaking of archive encryption.
