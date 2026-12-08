# Agent memory (copy for whoever continues)

What the AI agent working on this project keeps between sessions: goals, wishes and lessons that are not in the code or the research notes. Kept in sync with the agent's own memory; update both.

## How to work with the user

- Reply in Russian, short, plain and honest; say clearly what was not tested in game.
- The mod's UI text is English.
- No commits or pushes unless asked (pushes to the dev branch `dev_custom-models` when asked).
- No mention of the original game or its version anywhere (repo texts, descriptions, code comments, DLL strings): only the VIper launcher.
- No files of the framework's developers in the repository (framework changes go as a patch).
- No breaking of archive encryption.

## Final goal (2026-12-05)

A custom piece must be, for the game, the same as an ordinary item:
- it stays worn in saves and loads back with the save;
- the custom models menu works like the main wardrobe sections: native, fast, with preview;
- it works per character, also on NPCs dressed from presets, as a separate model (not changing the base piece for everyone).

No donors (borrowing a rarely used game model or texture) except as a temporary test (2026-12-06): a custom piece must be fully self-standing and affect nothing else.

Judge designs by whether they lead to real registered items (own ids in the catalogue and style data, own streamed assets), not only memory patches. The current steps (rewriting a base in memory, a copy of the model under a new id, a new catalogue piece that names the copy) lead there.

## Wanted later (2026-12-04), keep possible in the design

1. Custom models fully separate from the game's, e.g. packed into an own archive (.rpf) the mod loads. Chosen on 2026-12-06 as the next direction (own textures need data the game reads like its own files); a new catalogue piece is needed for it too.
2. Finish the Blender add-on.
3. A rigged model (e.g. from Mixamo) as the player's full body or as an NPC.

Keep model loading, skinning and picture code general, not tied to one base piece.

## Lessons

- **Autosave:** memory experiments on worn pieces can end up in the autosave. On 2026-12-04 the game would not start (GPU hang, device removed 0x887A0006) because the autosave held test pieces; another save worked. Before risky writes remind the user to avoid saving; if the game fails to start after experiments, suspect the save first. New catalogue pieces are saved by hash: the mod must register them before a save is loaded, or the save may break (it did on 2026-12-05: breakpoint crash on start).
- **Never point game objects at our own GPU view** (freeing it corrupts the slot list and crashes); copy view contents instead.
- **A trace that floods:** the guard-page trap keeps 256 notes; ignore instructions the game runs every frame.

## State (2026-12-08)

- Own texture pack mounts in game (texture-pack-notes PR): VIper `mount_texture_pack` / `mount_game_folder`, DataFile type 491, pack count went up and the key lookup found our pack. See research-notes.md.
- **Own model archive, Phase 1 done (verified in game):** the mod loads our OWN unsigned .rpf by reading it into a buffer and opening `memory:$<addr>,<size>` (the "memory:" VFS device). The game reads a plain (unenciphered) table of contents and skips the signature on this path (archive devices carry flag +8 bit0 set), accepts our archive and registers it as a pack device. No signature break, no code patch. Research code is in the working tree (research modules), not the shipped mod source.
- **Phase 2 (stream a model from it): one step left.** Repointing a copy's object->file handle to our archive makes the model loader go there, but it needs the device's **packfile** object (device+0x58, vtable 0x62FD480) which the bare memory: open does not build. The game builds it via the device vtable's +0x08 method (RVA 0xFC2490: builds+fills the packfile from the TOC, sets +0x58); the normal mount calls `[device+8](device, &out, 0, 0, ...)`. Next: run that for our archive so the game builds the packfile, then repoint and stream. Alternative to try: `mount_game_folder("vam:/", <mod folder>)` + the game's normal pack mount (which builds the packfile).
- Reminder: the packfile is a run-time object, not stored in the .rpf; our archive file already has all it needs (TOC + data).

## State (2026-12-05)

- Works in game: copies of a model (with its related, closer models) under new ids, own catalogue pieces that name them, shapes put in before the copy is drawn, a save guard for custom pieces. Not yet: own textures on copies (own streamed handles built, untested), the fit of downloaded models, a crash after minutes in the mask, random GPU hangs while loading.
- Hot reload is refused by this runner's loader: every new build needs a game restart.
- 2026-12-06: the first save guard made loading hang; the rewritten one is checked and works. Re-dressing copies is skipped (it took the mask off). Own streamed texture handles crashed the game and are off. Textures turned out to come from texture pools on disk (data/ttdb/*.ttpf); next: an own pool mounted by the mod (find where the game mounts pools).
- Test model: a free plague mask from Sketchfab in `downloads/`, fitted with `tools/research/fitmask.py`; for own tests only, no licence notes needed.

## Where things are

- Research notes: `notes/custom-models.md` (in the repo: `docs/custom-models/research-notes.md`), newest at the end.
- User guide: `notes/Своя модель одежды.md` (repo: `docs/custom-models/guide-ru.md`).
- Mod source: `viper-main/mods/wardrobe/src` (`copy.rs`: model copies and own catalogue pieces; `mesh.rs`: shapes and pictures).
- Research scripts: `%TEMP%/vw` on the user's machine (repo: `tools/research/`).
- Repository: branch `dev_custom-models`, entry point `docs/custom-models/README.md`.
