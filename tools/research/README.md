# Research scripts

Python 3 scripts (Windows, `numpy`, `Pillow` for some) that were used to study the running game from outside: they read its memory with `ReadProcessMemory`. They are tools of the research, not part of the mod, and many hold addresses that fit one build only.

`mem.py` is the shared part: it finds the runner's process and the game image, and gives `rd`, `u32`, `u64`. Most scripts import it.

**Two scripts write into the game:** `reccopy.py` (copies one GPU view over others, and puts them back with `restore`) and `swap.py` (replaces a 32-bit value in a range). A wrong write crashes the game. Keep backups of what you write over.

| Script | What it does |
| --- | --- |
| `vview.py`, `vfind.py`, `rec4.py` | Find and decode the 32-byte `vVIE` view records of the descriptor heap |
| `tex.py`, `texs.py`, `links.py` | List texture objects and their link objects |
| `slots.py`, `blk.py`, `ctx.py`, `cbv.py` | Find the per-draw blocks of texture slots and decode the slots in them |
| `recref.py`, `ptrref.py`, `ptrall.py` | Find what points to a view record or to an address |
| `cand.py`, `which.py`, `match.py`, `bc1.py` | Compare GPU texture memory with an exported picture |
| `watchv.py`, `watche.py` | Watch a view record or entries of the streamed texture list for changes |
| `dev.py` | Find the runner's device object and its method table |
| `shp.py` | Search the runner's memory for resource descriptions |
| `maskt.py`, `maskc.py`, `live3.py` | Find the shader tables of a worn model |
| `dfind2.py` | Pattern search over all readable memory |
| `glb.py`, `pos.py`, `par.py`, `hat.py`, `hid.py`, `scan3.py`, `probe.py`, `up.py`, `who.py`, `pe.py` | Earlier work on shapes, hidden body regions and the executable |
| `mkpieces.py` | Builds `tools/blender/pieces.json` from live memory and the exported index |

Paths like `<SixNG folder>` and `<game folder>` stand for folders on your machine.

## Later scripts (model registry and streaming)

| Script | What it does |
| --- | --- |
| `modscan.py`, `stores.py`, `mods_list2.py` | Find the asset stores (modules) and their file extensions, type ids and index ranges |
| `slot.py`, `keyin.py`, `whose.py`, `findobj.py` | Look up keys and slots in a store's key map, and which store holds a key |
| `hashfit.py` | Fitted the hash of the Swiss-style tables (control = key & 0x7F, group from the low 32 bits) |
| `alias3.py`, `alias4.py`, `alias5.py`, `piece_lib.py` | Alias tests: add a new model id to the tables and point a style at it, with save and restore (`alias5.py` is the one that worked: registry + store map + style) |
| `alias6.py`, `alias7.py` | Copy tests: a new store slot for a new model id. `alias6.py` crashed (no file for the slot); `alias7.py` also fills the object -> file table and its bitmap, and the game loads an independent copy |
| `filetab.py`, `filetab1.py`, `filetab16.py`, `hitab.py`, `lowfind.py` | Searches for a per-slot file table (none in plain form; the real one is a pointer at a fixed RVA, see the notes) |
| `engfind.py`, `storehdr.py` | Find the streaming engine object; dump the clothing store header and the mask's slot |
| `grepcode.py` | Linear disassembly of an RVA range with a regex filter |
| `mktrace.py`, `mktrace2.py` | Write `trace.txt` for the mod's guard-page trace |
| `pollrec.py`, `engine*.py` | Find the streaming engine and catch request records while something loads |
| `xref.py`, `leato.py`, `callers.py`, `callsafter.py`, `disx.py`, `basew.py`, `rangeref.py`, `u32find.py` | Static helpers on the executable (references, callers, disassembly) and memory searches |
| `fitmask.py`, `glbinfo.py` | Fit a downloaded .glb (with its node transforms) onto a base model's bounds and write a custom model folder (model.glb, texture.png + palette.png) |
| `q64find.py`, `q64find2.py`, `rref2.py`, `strfind.py`, `nametrap.py` | Memory searches: 64-bit values (also in regions over 1 GiB), pointers into a range, strings; trap targets for the texture name table |
| `listtest.py` | Live test that wrote into the texture lists made at dressing (changed nothing) |
