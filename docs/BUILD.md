# Build

You need Rust with the `x86_64-pc-windows-msvc` target and the source of VIper 0.2.7.

1. Get the [VIper source](https://gitlab.com/viper-mods-group/viper), version 0.2.7.
2. In its folder, apply the changes this mod needs:
   `git apply path/to/framework/viper-0.2.7.patch`
   - the menu uses the size of the whole screen, so it isn't cut off;
   - a mod can draw a menu page itself;
   - a mod is told when its menu closes;
   - a mod can open its menu itself.
3. Copy this repository's `mod` folder to `mods/appearance_menu`.
4. In `mods/appearance_menu`, run `cargo build --release`.

The result is `target/x86_64-pc-windows-msvc/release/viper_appearance_menu.dll`. It goes to the game's `mods` folder together with `viper_appearance_menu.ui.html`.

## The wardrobe screen

`mod/src/screen.gfx` is already built. To build it again you need Haxe 4 and Python 3. Run `mod/screen/build.sh`.

## What is where

| Folder | What it has |
| --- | --- |
| `mod/src` | The mod |
| `mod/src/npc_cache.bin` | The built-in list of NPC clothes and body parts |
| `mod/src/kinds.rs`, `npcs.rs`, `words.rs` | Tables of names |
| `mod/screen` | The wardrobe screen |
| `mod/viper_appearance_menu.ui.html` | The page in the launcher |
| `framework` | Changes to VIper, as a patch |
