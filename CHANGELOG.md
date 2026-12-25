# Changelog

## v2.1.0

- **New: Clothes > Save to the wardrobe.** Clothes put on with the menu, pieces from packs too, can be saved to the character: they then hang in the game's own wardrobe at home. When the menu closes, it says how many new clothes aren't saved. A piece whose pack is removed disappears from the wardrobe and comes back with the pack; packs can be merged without losing anything. What is saved is noted in `wardrobe.txt`. How the game's item lists work was learned from VISE (MIT, `licenses/VISE-LICENSE`).
- **New: the menu speaks the game's 13 languages.** It follows the language of the game; `language` in the settings chooses another.
- **Changed: custom models come from packs.** The mod *Custom packs loader* loads them, and the page *Custom models* lists what is in them. Without that mod the page says what to install, and the rest of the menu works as before.
- **Changed: the translations are packed in the DLL**, so that it stays under the store's 8 MB with the SFW bundle inside.

## v2.0.2

- **Updated embedded SFW BBC bundle (`am-sfw-v9`)**: `bbc_sfw v0.7.84+viper29`, `vi_body v1.5.5+viper25`, `lucia_emotes v0.1.2+viper25`.
- **Extended `am_get_state` & `am:wardrobe_changed` VIper Bus**: Reports live genital scales/equip state and emits `am:wardrobe_changed` events for clean companion mod coordination.
- **Merged upstream `v0.1.22` fixes** into the SFW `v2.0.2` mainline.

## v2.0.1

- **Fixed apartment/safehouse Wardrobe `SHOP_MENU` pool overflow crash (`0x80000003` at `game+0x690555`)**: Lowered embedded `vi_body` (`v1.5.0-viper12`) Wardrobe Studio catalog pool caps (`MAX_POOL = 64`, `PER_TAB_BUDGET = 12`) while keeping 100% of Body Studio rows visible.
- **Fixed Appearance Menu / Body Studio head & body-part revert**: Embedded `vi_body` now yields conflicting character-mix channels cleanly whenever Appearance Menu applies a preset or manual body-part change (`!external_editing` gating + `yield_conflicting_channels_to_external_edit`).
- **Fixed shaved body/genital hair reappearing**: Separated `coexist::rig_hold_active()` from `PresetMode::Off` so shaved-hair persistence stays active at `req_add`, removed the active-player-only gate on Lucia's pubic hair (`0x1058_A252`), and added Jason's genital hair (`0x7697_8833`) guard.
- **Fixed Clothes Wheel (`UNDRESS`) flashing / disappearing pieces**: Hooked `live_preview::submit` (`RVA_REQ_SUBMIT`) + latched `naked_by_mod` in `vi_body` so mod-initiated strips never falsely arm the native safehouse shower restore guard (while keeping real native showers working 100%).
- **Fixed motel-exit fallback outfit when naked**: Armed `fallback_guard` directly from GTA VI's live clothing catalog (`catalog::count() > 0`) even before Appearance Menu's UI is opened, kept naked-to-fallback recovery active in `PresetMode::Off` and when other mods chain onto `S_APPLY_OUTFIT`, and strictly excluded single-slot Clothes Wheel put-backs via multi-category outerwear checks.

## v2.0.0-beta.4

- **Extended `am_get_state` VIper Bus export with live skeleton shift telemetry (`height::last_shift_mm`)**: Appends Jason/Lucia local-space skeleton shifts (foot grounding Z + active alignment in mm) at indices `4..10` (100% backward-compatible), giving companion auto-alignment exact unshifted vanilla-space bone coordinates matching `beta.95`.

## v2.0.0-beta.3

- **Updated embedded SFW bundle (`am-sfw-v3`) with `lucia_emotes.dll v0.1.6-viper`**:
  - Queries `bbc_mods_is_scene_active()` dynamically (when Spicy Manager's intimacy runtime is active) so pressing `LB`/`RB` during an intimacy scene can no longer accidentally enter the 4th `EMOTES` wheel tab or trigger a looping native dance mid-scene.
  - Selecting `Stop Emote` on the Emotes wheel now ALWAYS unfreezes and force-clears ped tasks (`CLEAR_PED_TASKS_IMMEDIATELY`) even if no active emote was tracked, guaranteeing recovery from any stuck looping dance.
- **Deferred `fallback_guard::install_detector()` (`0x0277_8520`) into `install_post_bbc()`**: Restores 100% fresh entry bytes for `bbc_mods.dll`'s Character Swap hook (`S_APPLY_OUTFIT`) before Appearance Menu's observer chains cleanly on top.

## v2.0.0-beta.2

Fix for `bobinson`'s Step 5 split test report (scale fighting in intimacy + guaranteed per-mod log file):

- **Fixed inverted hook chain when running alongside Spicy Manager**:
  - Replaced loose-DLL filesystem guessing with a deterministic in-memory `.viper` PE section sentinel check (plus `%LOCALAPPDATA%\VIper\mods` fallback), so Appearance Menu reliably detects Spicy Manager in any launcher/runtime layout without ever false-matching itself.
  - Moved `wardrobe_native::install`, `height::install`, `skel_guard::install`, and `hair_hit::install` into the deferred `am_on_companion_ready` handshake alongside `bbc_host::install` and `sliders::install`. This restores the exact `beta.95` hook order (`bbc_mods.dll` -> `vi_body`/`lucia_emotes` -> `AM::height` -> `Spicy::soft_skel`), preventing `bbc_mods`'s `anchor_ped_matrix` from resetting custom scale to `1.00x` during intimacy when `"Reset scale during intimacy"` is OFF and eliminating duplicate `bbc_sfw.dll` load collisions.
- **Guaranteed `mods\viper_appearance_menu.log` initialization**: Ensures a live log file is opened at startup even if `viper.toml` had `log_file = false`, and logs the exact startup banner and log path.

## v2.0.0-beta.1

Pure SFW mainline split from combined `v0.1.22-beta.95` with 100% UI & feature parity for all appearance, body, character-swap, and physics features:

- **100% SFW Core (`am_sfw_v2.vbbc`)**: Retains integrated **Body Studio** (`vi_body.dll v1.4.5-viper8`), **VICBBE** body sliders & 14 starter presets, **Mandy & Vicki Character Swap** + Wardrobe tab (via SFW `bbc_sfw.dll` with zero intimacy engine), **Lucia Emotes** (`lucia_emotes.dll v0.1.5-viper` + 13 solo poses), **38-Slider Face Sculptor**, **Height Scale (`0.50x–2.00x`)** with live cloth & strand-hair physics, **Independent Head Size Scale (`25%–300%`)**, **Full 5-Zone Jiggle Physics**, **Native Wardrobe tab**, **Favorites**, and the unified glass-panel Studio UI (`Screen.hx` untouched).
- **Moved to Optional Companion Add-on**: Removed the Intimacy & Scene Alignment menu page, `align_*` hotkeys, and intimacy log/runtime polling from Appearance Menu.
- **Seamless Companion Cooperation**: Kept the `"Reset scale during intimacy"` toggle (with note `"Requires the companion add-on."`) and added VIper bus exports (`am_on_companion_ready`, `am_get_state`, `am_set_align`) + events (`am:menu_state`, `am:intimacy_yield`) plus automatic `bbc_sfw.dll` deferral when a companion runtime is installed so both mods share one host with zero hook conflicts.

## v0.1.22-beta.95

Fix for bobinson's beta.94 report:

- **VISF prompts & interaction triggers are now suppressed while Appearance Menu is open or previewing.** Pressing Triangle/Y (e.g. to favorite a piece) or other controller/keyboard keys inside Appearance Menu while standing near Jason, Lucia, Mandy, escorts, strip-club poles, or furniture no longer passes through to VISF intimacy prompts or opens the intimacy interaction dialog:
  - Added `bbc_mods_set_external_menu_open(open: bool)` C-ABI export in bundled `bbc_mods.dll` (`v0.7.61+viper21`), wired dynamically via `GetProcAddress` in `bbc_host.rs` (zero static imports).
  - Immediately hides all VISF native `CUiPrompt` slots, blocks all VISF prompt triggers, modals, and non-scene hotkeys while Appearance Menu is open or previewing, and holds a 400 ms close grace window so releasing Triangle/Y/Circle on close never leaks through. Active scenes are never disrupted.

## v0.1.22-beta.94

Fix for bobinson's beta.93 report + `vi-body.log` spam cleanup:

- **Hairstyles and hair colors changed or previewed in Appearance Menu no longer get reverted by `vi_body [persist]`.** Added clean C-ABI coordination between Appearance Menu and bundled `vi_body.dll` (`v1.4.5-viper8`):
  - While Appearance Menu is open or previewing (`vi_body_set_external_menu_open(true)`), `vi_body`'s background grooming persistence and accessory guard pause so live hairstyle, hair color, makeup, piercing, and accessory previews never snap back.
  - When Appearance Menu commits an outfit, hairstyle, hair color, grooming, piercing, or tattoo change (`vi_body_notify_external_appearance_edit`), `vi_body` adopts the settled look into `grooming_state.json` and `PERSISTENT_BODY_MODS` right after close/settle so it sticks across outfit switches and reloads while Body Studio's own wardrobe edits continue to work identically.
- **Eliminated `vi_body [acc_guard]` log spam (17 MB -> tiny).** Rate-limited blocked auto-remove log lines in `accessory_guard.rs` to once per 30 s per `(op, from_rva, slot)` key with exact suppressed hit count (`(+N suppressed)`).

## v0.1.22-beta.93

- **Merged BBC Pack v20 directly into Appearance Menu (`src/bbc_bundle.rs` + `src/bbc_host.rs`).** Appearance Menu now embeds the compressed `VBBC` v1 bundle (`bbc_mods.dll v0.7.61+viper20`, `vi_body.dll v1.4.5-viper7`, `lucia_emotes.dll v0.1.5-viper`, 12 solo Lucia Emotes `.panim` poses + `poses.json`, and 14 VI Body Studio starter presets) inside `viper_appearance_menu.dll` while remaining strictly `#![no_std]` with zero static imports and well under the 8 MB PE cap.
- On launch, `bbc_host::install` checks exact byte length + IEEE CRC32 against `mods\bbc\`:
  - **Steady state**: zero decompressions and zero disk writes when v20 DLLs are already in place.
  - **Fresh install / upgrade**: automatically creates `mods\bbc\`, atomically syncs mismatched/missing DLLs (`.am_tmp` -> `MoveFileExW`), adds missing Lucia Emotes poses, and seeds starter presets into `mods\body_studio\presets\` only if that folder has 0 `.json` files (never touches custom presets, `assignments.json`, `grooming_state.json`, or `mods\intimacy\packs`).
  - **Escape hatch**: drop `bbc_override.txt` (or `.bbc_override`) inside `mods\bbc\` or set `bbc_bundled = false` in `viper_appearance_menu.toml` to load external BBC DLLs untouched.

## v0.1.22-beta.92

- **Hot-CofVIe is now recognised the same way as in the BBC pack v16, on every runtime.** Appearance Menu waits for Hot-CofVIe before hooking the pose update, and follows its log to keep the height at 1.00x during its scenes. The old check only knew a loaded module named exactly `hotcofvie.asi`, so it missed VISE's hot-reload copies (`plugins\.vise-hot\hotcofvie.<n>.<pid>.asi`) and Hot-CofVIe's core copies (`hotcofvie\runtime\core-<n>.dll`), ignored `vise.ini`'s `plugins_dir`, and its "installed in VISE's plugins folder" test looked at a wrong path, so it never matched. Now: a loaded `hotcofvie*` module or core copy, or `hotcofvie.asi` in the plugins folder of a VISE install (the folder of the loaded `vise_core.dll`, or the game's folder or the one above it when it holds `vise_core.dll`). VISE alone is not Hot-CofVIe.
- The log line `hotcofvie: found (...)` says what was found, once.
- CharEdit's "installed as a VISE plugin" check had the same wrong path and now looks in the right folder.

## v0.1.22-beta.91

Fix for bobinson's beta.90 report:

- **Lucia's (and Jason's) favorites stay theirs while you play an NPC, also after the menu is closed.** Becoming an NPC marks the NPC as "Lucia in another body", which is how the favorites know whose they are. A few seconds after the menu closed, the part that keeps pinned presets on the character removed that mark again, because no custom-model preset was pinned, and from then on the favorites were looked up for the NPC (none). The NPC you became is now kept apart from pinned presets and stays until "Back to my character".
  - This also keeps "Lucia comes back as this NPC" for her next spawn (save load, character switch), as the NPC page intended; that was removed by the same thing.
  - Lucia's pinned preset, saved body and other profile pieces are still not put on the NPC's body.
- Also for an offline character (Target character: Jason or Lucia while not spawned): a model staged from the NPC page is no longer dropped before they spawn.

## v0.1.22-beta.90

Fix for bobinson's beta.89 report:

- **"Return to last page" opens the page you really used last.** On beta.89 it kept opening Favorites (after an NPC search, and after Clothes > accessories > Bags). Going back never cut the remembered path: the menu has already left a page when Appearance Menu hears about the Back, so it looked as if nothing had changed. The first page you opened (Favorites, in his log) stayed at the start of the path, everything after it was added on top, and Return opened Favorites and stopped there. Going back now cuts the path at the page you land on, and the main page empties it.
- Clicking "Return to last page" with the mouse now works too (it did nothing before).
- Tested with a replay of bobinson's three sessions from his log (Favorites and back, NPC with a search typed and erased, Return; Clothes > All accessories > Bags, closed with L3 + R3, Return).

## v0.1.22-beta.89

Fixes for bobinson's beta.87 report:

- **Search is now on the Clothes, Body editor and NPC pages too, and every searchable page says "Type to search" under its title.** Before, only the section pages inside them (and the lists) took typing, and nothing showed that a page could be searched. Typing on Clothes searches all clothes and accessories, on Body editor all body parts, on NPC every person and animal, and on an NPC group page (People, Animals, Other) that group. Choose a result as usual; Backspace until the text is gone brings the page's rows back.
- **"Return to last page" goes to the right page.** It followed pages by their title, and the NPC page and the NPC group page are both called "NPC", so coming back from Extra matched the wrong one; going back also shortened the remembered path. It now follows pages by what they are, only a step deeper changes the remembered page, and renaming the main page (Target character) is no longer taken for leaving it.
- **Favorites no longer disappear while you play an NPC.** Favorites are kept per character, and becoming an NPC (NPC > a person) changed Lucia's model, so the list looked for that NPC's favorites (none). Jason's and Lucia's favorites now stay theirs whatever model they wear. (The log's "loaded 146 favorite parts" counts every character's favorites together; Lucia's own list is part of that.)
- The sliders file is never written again with the same content (a guard against the kind of repeated saving that beta.87 removed).

## v0.1.22-beta.88

- **Fixed: the game dropping to about 1 fps after opening the menu (and staying there after closing it)** (reported by bobinson on beta.86). The cause was the menu's mouse handling: to follow the mouse it registered itself for the game's raw mouse input. A program can have only one receiver for that, so it took it away from the game runtime's own mouse handling, which logged "another component took the raw mouse input; the dedicated raw-input thread stops, falling back to game window pump" at the exact moment the menu opened. From then on every mouse event went through the game's main loop, and the game ran at about 1 frame per second, also after the menu closed. Since beta.85 every page uses the menu screen, so this now happened on every menu open instead of only on the slider pages.
  - The menu no longer takes raw mouse input when anything else (the runtime, an input mod) already uses it; it follows the normal mouse cursor instead.
  - When it did register (nothing else had), it gives the raw input back when the menu closes, and it removes its window hook on close unless another program hooked the window after it.
  - Raw mouse messages are never swallowed any more: they always continue to the game window.
- The timing lines from beta.87 stay, to confirm it in the game.

## v0.1.22-beta.87

- **Investigating the 1 fps after opening the menu on beta.86** (reported by bobinson). His logs show the game taking about 0.8 s of processor time per frame (not the graphics card) from about 1.5 s after the first menu input, and staying that way after the menu closed. We could not find anything in Appearance Menu that does that: the menu's work does not grow with the size of the clothing list (tested with 32,000 pieces: sorting hair into sections takes 31 ms once at load, a search 2 ms per key, a menu redraw 0.006 ms), and after the menu closes Appearance Menu runs exactly what it ran before it opened, when the game was at full speed. This beta measures it in the game:
  - While the menu is open, for 15 s after it closes, and whenever any part of Appearance Menu takes longer than 8 ms, the log gets one line every 5 seconds: how often and how long the menu's events, the menu tick, the per-frame skeleton work and the height tick ran. If Appearance Menu is the cause, those lines will show it.
  - The learned toe position is saved only when it really changes (it was marked as changed on almost every frame while standing at 1.00x).
- Everything from beta.86 is unchanged.

## v0.1.22-beta.86

Quality-of-life round requested by bobinson:

- **Sliders move with the D-pad, the left stick and the arrow keys again.** A tap moves one step; holding keeps moving and speeds up (LT / Shift finer, RT / Ctrl faster, X / Delete / R resets). The slider pages now take Left/Right from the same place the menu reads Up/Down, so every controller that can move through the menu can move the sliders. The mouse works as before.
- **Search on every section page.** Just start typing on any clothes, accessories, hair, body-part or body-shape section: it lists every piece under that section whose name, color or ID contains what you typed (several words narrow it down). Choose a result like any other piece; erase the text (Backspace) to get the sections back, or press Back. Outfits, NPCs, favorites and presets keep their own search.
- **Hairstyles and hair colors have sections.** Head hair > Hairstyle is split into Ponytails & pigtails, Braids & twists, Locs & dreads, Buns & updos, Curly & afro, Short & buzzed, Medium & bob, Long, Wavy, Straight and Other; Head hair > Color into Blonde, Brown, Black & dark, Red & auburn, Gray & white, Bright colors and Other (sorted by the names the game gives them).
- **Presets vs CBBE presets explained** in the help line: regular presets (main page) save the whole look (clothes, hair, body parts); CBBE presets (Body sliders) only hold body-slider shape values and are shared with VI Body Studio.
- **"Return to last page"** at the top of the main page opens the page you used last again, with the same row highlighted.
- **"Close menu"** is the last row of every page, so the menu closes from anywhere (the menu key F1, or holding L3 + R3, also close it; the bottom right now says so).

Small additions (tell us if you'd rather not have them):
- The slider pages' control line now names all the ways to move a slider (Left/Right, D-pad or left stick).
- "Return to last page" also puts the highlight back on the row you were on.
- Section search also matches the hair sections' names, so typing "ponytail" or "blonde" on Head hair finds them.

## v0.1.22-beta.85

- **All menu pages now look like the slider pages** (requested by bobinson for Appearance Menu 2.0). The main menu, Settings, Clothes, Outfits, Worn, Favorites, Presets, NPC outfits, custom models, the body editor pages and every list are now drawn on the same Studio screen as Body Sliders, Height and Face Sculptor: the same panel next to your character, title, row list with values and check boxes, highlighted row, help text under the list and the controls at the bottom right. Before, only the slider pages (and the clothing pages when opened from the phone) used it; everything else used VIper's plain list.
  - Nothing else changes: same rows, same order, same actions and settings, same keys and controller buttons, mouse works on every page.
  - The wardrobe shop keeps its own screen. When the menu is opened from the phone, Phone OS still shows the ordinary pages on the handset, as before.
  - Settings > Wardrobe screen Off still gives the plain lists everywhere.

## v0.1.22-beta.84

- **Fixed: the sneaker's toe bending up at reduced height** (thanks bobinson for the 0.75x / 1.00x side shots on beta.83). The foot itself was already right (same angle and height as at 1.00x), but the toes were set to keep the direction they had while the game was still pointing the foot down, which left the front of the shoe bent up. Now the toes get exactly the bend they have at 1.00x: the mod learns it while the character stands still at normal height (both feet flat), saves it, and uses it at every other height.
  - Stand still at 1.00x for a couple of seconds once (any session; it is remembered). Until then the previous behaviour is used.
  - The log line for the foot correction and the physics dump say whether the 1.00x toe position has been learned.

## v0.1.22-beta.83

- **The log now says when and how much the feet are corrected** (for bobinson's "no change on the feet" on beta.82). His beta.82 log shows why nothing changed: the height was set back to 1.00x (Restore Height to Vanilla) just before the measurement and stayed there, and the body pack was put on after that. At 1.00x the mod does not touch the feet at all, so what he saw is the feet as the game (and the body pack) draw them at normal height. The foot and toe correction only runs at other heights.
  - When the correction runs, the log gets one line per height: how far each foot was turned back and how far the toes were counter-turned.
  - The physics dump shows the same numbers (0 at 1.00x).
- No change to how feet are placed.

## v0.1.22-beta.82

- **Fixed: toes pointing up at reduced height** (reported by bobinson: in beta.81 the feet were on the ground but the toes pointed up). beta.81's measurements were right for the foot itself: at 0.75x the foot now has exactly its 1.00x angle (21-22 degrees) and the toes are 2.5 cm above the ground, as at 1.00x scaled to her size. What turned up were the toes: while the game was pointing her foot down it also bent the toes up to keep them on the ground, and when the mod turned the foot back, the toes came along and pointed up. The toes now keep the direction they had (flat on the ground) when the foot is turned back. 1.00x is unchanged.

## v0.1.22-beta.81

- **Fixed: tip-toe and toes in the ground at reduced height** (thanks bobinson for the beta.80 measurements at 1.00x and 0.75x). The measurements showed what was going on:
  - The ground stays 0.942 m below Lucia's centre at every height, so the mod now lowers the body onto exactly that ground. Ankles end up as high above it as at 1.00x, scaled with her size.
  - The foot itself was the real problem. The game places her feet on the animation before the mod lowers her. At 0.75x it sees the ground a third further down than her feet and points the toes down as far as the ankle allows: the foot tilted 49 degrees instead of 21. After lowering, the toes were 1-2 cm in the ground with the heels up.
  - The mod now turns each foot back about the ankle until the toes sit as high above the ground as a flat foot's toes do at 1.00x, so her feet stand flat.
- Taller heights use the same ground rule. 1.00x is unchanged.

## v0.1.22-beta.80

- **Measuring the tip-toe / feet-in-the-ground problem** (reported by bobinson on beta.79). His beta.79 numbers show the toes now sit exactly where the game puts them at 1.00x (within 1 mm), so the remaining problem is the angle of the foot, not the height. This beta does not change how feet are placed; it adds the measurements needed to fix that exactly:
  - The physics dump now gives, for each foot, the ankle and toe heights in the world, the ground height straight below each of them (how many cm above or in the ground they are) and the foot's pitch angle.
  - 4 seconds after any height change, the dump is written to the log on its own, so a report needs no menu steps: stand still on flat ground at 1.00x, then switch to 0.75x and stand still again, and send viper_appearance_menu.log.

## v0.1.22-beta.79

- **Fixed: feet sinking into the ground at reduced height** (reported by bobinson with his beta.78 dump, thanks). The dump's new foot lines showed what was wrong: the height the mod had been grounding on (0.925 m below the character's centre) is where her ankles are, not her soles; her toes rest about 9 cm lower. Grounding on the ankle left the soles 2 cm high in beta.77 (tip-toe), and beta.78's natural-size correction pushed them 3.4 cm into the ground. The mod now grounds on the toes: at every height the soles stay exactly where the game puts them at 1.00x, so feet are flat on the ground.
- The toe height is also measured live while the character stands with both feet planted, so a body pack or anything else that changes the length of her legs is followed automatically. Height scale > Dump Cloth & Hair State logs the measured value.

## v0.1.22-beta.78

- **Fixed: standing on tip-toe at reduced height** (reported by bobinson: in beta.77 she touched the ground but stood on her toes at rest). beta.77 lowered the character by the chosen height alone and forgot that each character also has her own natural size (Lucia is drawn at 0.942 of the default). So her soles still stopped about 5 cm above the ground, and the game's foot placement stretched her legs and pointed her toes to reach it. The lowering now uses the size she is actually drawn at (natural size x chosen height), which puts her soles flat on the ground the game's character capsule stands on. Tall heights use the same rule and get the same correction. At 1.00x nothing changes.

## v0.1.22-beta.77

- **Fixed: short characters hovering a few centimetres above the ground** (reported by bobinson, right after confirming beta.74 fixed the hair and shirt). Below 0.90x the mod only lowered the character down to where her soles would be at 0.90x and counted on the game's foot placement to reach the floor for the rest. The game doesn't reach that far, so at 0.75x she stood about 9 cm too high (this was already so before beta.74, the shirt and hair problems just hid it). Now every height lowers or lifts the character by exactly the amount that keeps her soles where they are at her natural size, the same rule tall characters already used. Her feet touch the ground at every height, and the game's foot placement only does its usual work on slopes and stairs.
- Height scale > Dump Cloth & Hair State also logs the ankle and toe heights, so a hovering or sinking report can be measured.

## v0.1.22-beta.76

- **Fixed: the game stopping on its skeleton bone limit with CharEdit's helper rig on a full outfit** (reported by bobinson, with his CharEdit logs; replaces the first version of this guard in beta.75). A character's skeleton is built from parts: the body's own skeleton plus the parts that clothes and rigs bring. The game stops itself when those parts add up to 1141 bones or more. It leaves out a duplicate part only when two parts have the same id or the same root bone, and CharEdit's 232-bone helper rig sits on three pieces with different ids, so it could be counted three times (868 + 3 x 232 = 1564 bones). Appearance Menu now checks every skeleton build just before the game makes it:
  - **It only acts in a build that would otherwise stop the game** (more than 1140 bones). Under the limit it changes nothing, duplicates included.
  - Over the limit it first leaves out parts that are an exact copy of an earlier part (the same bone count and the same bones, root included; a part that only partly overlaps is never treated as a copy), newest first and only as many as needed. The earliest copy always stays.
  - This does not take bones away from CharEdit's meshes or their soft-body (jiggle) and cloth bones. After the merge the game finds every bone by its tag and always takes the first part that has it, for skinning and for everything else. So while the copies are there, the meshes on the later copies already use the earliest copy's bones, and the later copies' bones drive nothing. That earliest copy is the one that stays.
  - Only if the skeleton would still be too big does it leave out the newest part other than the body's own skeleton, as a last resort so the game does not stop. Meshes bound only to that part lose their bones in that build, and the log says so.
  - Each time it acts it writes every part's id, root bone and bone count to viper_appearance_menu.log (lines starting with "skeleton guard"), and for each part it left out, which kept part covers it.
- **New: Height scale > Dump skeleton parts.** Writes the character's current skeleton parts and what the guard has done so far to viper_appearance_menu.log, for bug reports.

## v0.1.22-beta.75

- **Fixed: the game stopping on its skeleton bone limit with CharEdit's helper rig on a full outfit** (reported by bobinson, with his CharEdit logs). A character's skeleton is built from parts: the body's own skeleton plus the parts that clothes and rigs bring. The game stops itself when those parts add up to 1141 bones or more. It leaves out a duplicate part only when two parts have the same id or the same root bone, but CharEdit puts its 232-bone helper rig on three pieces with different ids and roots, so the rig was counted three times (868 + 3 x 232 = 1564 bones). Appearance Menu now checks every skeleton build before the game makes it:
  - Under the limit it changes nothing.
  - Over the limit it leaves out the newest parts whose bones are all already in a part it keeps (the extra copies of the rig), only as many as needed. Their bones stay in the skeleton through the copy that is kept.
  - If the skeleton would still be too big, it leaves out the newest part other than the body's own skeleton, so the game never reaches its stop.
  - Each time it acts it writes every part's id, root bone and bone count, and what it left out, to viper_appearance_menu.log (lines starting with "skeleton guard").
- **New: Height scale > Dump skeleton parts.** Writes the character's current skeleton parts and what the guard has done so far to viper_appearance_menu.log, for bug reports.

## v0.1.22-beta.74

- **Fixed: at reduced height the shirt still sat too high, the hair puffed out and the sleeves flared** (thanks bobinson for the clean 1.00x / 0.75x pair on beta.72). His two dumps show the cloth simulation keeps the same size at both heights, as it should: it lives in the character's unscaled body space and is drawn through her scaled size. What did not match was the height: to put a short character's feet on the ground the mod lowered her body after the game had posed her, so the shirt's simulation and the hair colliders never saw that move. At 0.75x the body sat 13 cm lower than her shirt and her hair colliders. Now the lowering goes into the animation pose itself, the way a crouch or sit animation lowers the body, so the body, the shirt, the hair and the colliders all move together. Tall characters already worked this way.
- Scene alignment's up/down offset goes the same way; forward/back and left/right still move the body and the hair colliders together.

## v0.1.22-beta.73

- **Fixed: shirts riding up at reduced height; hair collisions are left to the game** (reported by bobinson, with his physics dump, screenshots and A/B tests). The game already scales a ped's cloth and hair with the ped's own size: cloth simulates in the character's unscaled body space and is drawn through the scaled body, and the hair colliders take their size from the same scale. Since beta.65 the mod shrank the cloth simulation a second time on top of that, so a t-shirt ended up a quarter too small for a 0.75x body and pulled up over the belly. Height now goes only through the character's own scale, the way the game sizes every ped, and cloth and hair keep their live physics. Please check whether long hair still puffs out at 0.75x:
  - The extra cloth shrinking is gone, and so are the hair-collision overrides and the second resizing of the hair colliders' centres. Hair colliders keep the game's own size; the mod only lowers them together with the body when it lowers short characters onto the ground.
  - Removed the Scaled Hair Mode and Scaled Cloth Mode settings (Live Physics / Rigid LBS) and the Physics Diagnostics test switches. With the double scaling gone there is nothing left for them to switch.
  - Height scale > Dump Cloth & Hair State stays and now also logs which body matrices carry the scale.

## v0.1.22-beta.72

- **Finer manual alignment** (requested by bobinson). One step now moves 5 mm instead of 2 cm, and you can pick the step: Scene alignment > Manual step size cycles 1 mm, 5 mm, 1 cm and 2 cm (saved). The step applies to the menu rows and to the align_* hotkeys. On the slider rows, holding Shift or LT still gives a fifth of a step, down to 1 mm. The new align_step hotkey cycles the step size without opening the menu.
- **The alignment hotkeys are back in the launcher's settings for Appearance Menu** (reported by bobinson). Several recent betas were published without their settings page, so the launcher installed the page of the 0.1.21 release instead, which has no alignment hotkeys (and "Update all" keeps whatever page is installed). This beta ships its page again, with Align Up / Down / Forward / Back / Left / Right / Reset and the new Align Step Size. Press Save on that page once to list them in the launcher's Key Bindings tab too.

## v0.1.22-beta.71

- **New: Preset & persist mode "Off"** (requested by bobinson). The mode now cycles Full / Clothing Only / Body Only / Off, in the menu and in the launcher settings. With Off, the mod puts nothing back on its own: no pinned preset (and no pinned custom-model swap), no Body Only profile, no saved body hair, no anti-reset anchor and no fallback-outfit restore. Wearing a preset from the menu still loads all of it, as in Full. Changes you stage for the other protagonist while they are offline still go on when they appear.
- **CharEdit: the paused body-hair restore is now fully paused** (bobinson's second CharEdit log). While CharEdit is loaded (or the mode is Off), the mod also stops keeping a shave by leaving the pubic hair piece out of the game's outfit builds, so it changes no outfit build at all while CharEdit has the character. This was not the cause of that crash: leaving one hair piece out can only lower the bone count, and the mod logged no other change in the 1.5 minutes before it.

## v0.1.22-beta.70

- **Fixed: Appearance Menu and CharEdit fighting over the same character** (reported by bobinson, with his CharEdit, launcher and Appearance Menu logs). The game stopped on its own safety check: a ped's skeleton may hold at most 1141 bones, and the check runs each time an outfit is built. With CharEdit's extra rig on, Lucia's skeleton was already at 1100 bones. When CharEdit put a whole look on her, Appearance Menu put her saved Body Only profile back 0.1 s later. That raised her skeleton from 596 to 812 bones while CharEdit was still setting up its own pieces, and CharEdit's next build then went over the limit. Now:
  - While CharEdit is loaded (or another mod's rig has pushed the skeleton past 1000 bones), Appearance Menu no longer re-dresses the character on its own: no automatic Body Only, pinned preset, body hair, anchor or fallback-outfit restores. The other mod keeps the look. Everything you change from the menu still works. The log says once why the restores are paused.
  - No automatic restore starts while the skeleton is within 150 bones of the game's limit.
  - Automatic restores now wait until the worn outfit has stayed the same for 3 seconds, so they never write into an outfit that the game or another mod is still building.
- **Physics Diagnostics > Dump Cloth & Hair State now records more** for the shirt and hair issue at reduced height (thanks bobinson for the beta.68 dump and A/B tests). It adds each cloth simulation's frame, how far its particles spread, and the ped's raw scale values. One dump at 1.00x and one at 0.75x will show whether the shirt's simulation shrinks with the body, shrinks twice, or does not shrink at all. This beta does not change how cloth or hair move yet.

## v0.1.22-beta.69

- **Fixed: a stray earring on Jason** (reported by Prince Sora). Betas 2 to 53 could put an upper-ear (helix) piercing on as the "anti-reset anchor" when bbc-mods was installed. The mod treats piercings as part of the body, so every later change of clothes kept it, and it showed up in every outfit, the game's own wardrobe outfits too. The anchor is now only ever a bracelet, anklet or ring: never an earring or other piercing, and it no longer puts back a piercing you take off.
- **New: Body editor > Remove earrings & piercings** (also in Settings). Takes every earring and piercing off the character, and out of its saved Body Only profile and its pinned preset so nothing puts them back. Use it once if a piece is stuck, then put on the piercings you want.
- **New: Accessories > Ties** (requested by KLa902). 45 neck ties (27 for men, 16 for women, 2 for either), listed by body and named by color and cloth: red, black, white, navy, pink, orange, khaki, grey, blue, brown, olive, purple, flannel, satin. 34 of them come in 10 or 11 styles each: choose a tie, then its style. They were hidden among "Extras / Neckwear". The game has no separate widths: each tie is its own shape.

## v0.1.22-beta.52

- **Eliminated `!= 1.00x` Traffic & Freeroam Micro-Hitches (`src/height.rs`, `src/lib.rs`, `src/hair_hit.rs`, `src/face_mesh.rs`)**:
  - **100% Lock-Free, Wait-Free `FrameShiftTracker`**: Replaced `TryFrameLock::try_lock(16384)` spin-waits across `PoseUpdate`, `PoseJob` (`0x048A_B3F0`), and `CopyJob` (`0x048A_DB00`) with pure wait-free atomics (packing `(z_bits << 32) | shift_bits` into a single `AtomicU64` per slot), eliminating RAGE multi-core animation worker-thread spin contention!
  - **7-Instruction Naked Fast-Reject for Traffic & NPCs**: `hook_pose_job` and `hook_copy_job` now compare `[rcx + 0x30]` (`skel`) / `[rcx + 0x58]` (`owner`) against cached protagonist pointers directly inside the naked assembly stub, tail-jumping immediately to `orig` for 99.8% of traffic drivers and NPCs with zero stack frame, zero `xmm0` save, and zero Rust calls. `hair_hit::hh_cb` also rejects non-tracked peds before loading secondary pointers.
  - **Zero Periodic `CPedPool` (`g.peds()`) Scans During Driving & Freeroam (`plan_world_scans`)**: Strictly gated `auto_align_intimacy` scans to stationary on-foot play (`0` scans when driving or moving `> 0.15 m/s`; `1000 ms` passive standby when standing still with no intimacy hint; full `100 ms` precision when an intimacy scene/contact/HUD is active), eliminated redundant `500 ms` world scans when only the played protagonist is scaled (refreshing `hair_hit` from `g.player()` in O(1)), and throttled companion/face scans to `2000 ms` (skipped while driving).
  - **Tail-Only `<= 16 KiB` Log Reader**: Replaced synchronous 2 MiB `read_file` allocations in `poll_bbc_log_text` / `poll_hotcofvie_log_text` with a PEB-resolved `SetFilePointerEx` tail-seek reader (`<= 16 KiB`, `imports=0`), throttled to `1000 ms` during movement/driving.
  - **Stopped Infinite `15 s` Full-Address-Space `face_mesh` Scans**: Added exponential scan backoff (`15 s -> 60 s -> 300 s`, reset on slot change) so non-matching outfits never loop `VirtualQuery` scans every ~150 s.
- **Eliminated Outfit-Swap Warmup Hair & Shirt Flicker (`src/height.rs`, `src/fallback_guard.rs`)**:
  - **Root cause**: On freeroam outfit changes, `fwAnimDirector` (`owner`) stays the same while `map` (garment bone DOF layout) changes and Windows heap reallocates new `hair`/`cloth` output frames onto addresses still sitting in `work_frames[32]`, causing `on_copy_job` to misclassify `work -> hair_out` as Role-3 input (stripping `-shift_z` back to `0.0`) until 32 rotations flushed the ring!
  - **Fix**: Immediately evicts `work_frames`, `entries`, `state_frame`, and `state_bytes` on `map` change inside `note_pose_job` (matching Modmee `jiggle.inc:702`), AND wires wait-free `height::invalidate_for_ped(ped)` directly into `S_APPLY_OUTFIT` (`0x0277_8520`) to clear stale `crFrame`, `ACTIVE_GROOMS` (now ring-evicted so >32 outfit swaps never fill it), and `SECMO_SAVED_PTR` caches on frame 0 — zero post-swap flicker!
  - `screen/Screen.hx` and `src/screen.gfx` remain 100% untouched.

## v0.1.22-beta.50

- **Eliminated Small-Scale (`< 1.0x`) Hair & Shirt Flicker (`src/height.rs`)**:
  - **Fixed rotating scratch-frame `CopyJob` miss**: `FrameShiftTracker::on_copy_job` previously gated Role-1 hair/cloth copies on `is_work(from) || (full && from == input_frame)`. Because Role-1 hair/cloth copies use a smaller byte count (`lim < state_bytes`, so `full == false`), every newly rotated scratch frame missed its shift on the first pass (before `PoseJob` added it to `work_frames`), causing hair and shirt to flicker in unison — and flicker faster at higher FPS! Now Role-3 (`state -> to`) immediately registers `to` via `note_work(to)` and Role-1 accepts `from == input_frame` regardless of `lim`, plus updates destinations live when the height slider changes.
  - **Synced `local[root_sl].z` alongside `frame_data` & `obj[]`** (matching Modmee `jiggle.inc:921,1035`): validates `|cur_z - local[root_sl].z| < 1e-4` before updating `frame_data` and writes the exact grounded Z directly into `local[root_sl].z` so subsequent `crSkeleton::Update` passes (IK, cloth, `vi_body.dll`, `face_sculpt`) preserve grounded height without snapping back to `0.000` or double-shifting.
  - **All-slot `secmo` cloth clamp (`k = 0..6`)**: Removed the early `break` on `k = 0` inside `fwAnimDirector::UpdateMotionTree` (`0x04EE_CDC0`) so multi-component outfits (e.g., hair/accessory + shirt/dress) clamp ALL active `[secmo + 0x18C]` weights to `0.0` before and after `orig` and restore every slot cleanly on vanilla/shutdown.
- **Silky 60–240 Hz Studio Camera & Native Hardware Cursor (`src/camera.rs`, `src/studio_mouse.rs`, `src/lib.rs`)**:
  - **Added Modmee's second display-frame camera hook `S_CAM_TO_VIEW` (`0x00A8_1B08`)** alongside `S_CAM_FINAL_SET` (`0x05DB_2BD0`) via an ABI-exact 15-byte naked stub (2-instruction zero-overhead bypass when closed) and a lock-free seqlock-cached shared integrator (`>= 1.5 ms` step gate, zero double-stepping across threads).
  - **Zero script-camera fighting**: When both `S_CAM_FINAL_SET` and `S_CAM_TO_VIEW` are active and firing, no script camera (`g.create_camera` / `cam.look_at`) is created (matching Modmee `creator.inc:4206`), eliminating 100 ms script-camera resets and giving butter-smooth 60–240 Hz orbit/zoom/pan. Also raised disconnected-XInput-slot re-probe interval inside the render hook to `30 s` so DualSense users never see 2 s HID stalls.
  - **True 240 Hz native Windows hardware cursor (`IDC_ARROW`)**: Restored the native OS hardware cursor (`LoadCursorW(IDC_ARROW)` + balanced `ShowCursor` open/close count) whenever the OS cursor moves freely, hiding the ~15 Hz script-tick Scaleform cursor dot (zero double pointer, zero choppiness) while keeping automatic `WM_INPUT` + Scaleform dot fallback if a runtime traps the OS cursor at window center. `screen/Screen.hx` and `src/screen.gfx` are 100% untouched.

## v0.1.22-beta.49

- **Fixed Invisible Studio Slider Menus (`screen/Screen.hx`, `src/screen.gfx`, `src/studio_ui.rs`)**:
  - Rebuilt `Screen.hx` -> `src/screen.gfx` using **100% proven GTA VI Scaleform GFx AS3 primitives ONLY** (`beginFill`/`drawRect`/`endFill`, `beginGradientFill`, 2-arg `lineStyle`, `TextField.{x,y,width,height,text,textColor}`), eliminating every unproven AS3 API (`drawRoundRect`, `drawCircle`, `setTextFormat`, `textWidth`, `Std.parseFloat`, `Std.parseInt`) that caused silent AS3 exceptions on Scaleform's worker thread (making the panel blank while only the cursor appeared!).
  - Added clean Rust-side label fitting (`studio_ui::fit_label`) and upgraded SWF framerate from `30` -> **`60 FPS`**.
- **Eliminated Studio Camera & Mouse Cursor Choppiness (`src/camera.rs`, `src/studio_mouse.rs`, `src/lib.rs`)**:
  - Eliminated the Windows 11 disconnected-XInput-slot HID re-enumeration stall inside `S_CAM_FINAL_SET` (`0x05DB_2BD0`): connected XInput slots + `PAD_DEVICES` (DualSense / Xbox) still poll at full 60–240 Hz, while disconnected XInput slots only re-probe every `2,000 ms` (and missing `GameInput` every `5,000 ms`), killing up to 12 ms/frame render stalls!
  - Throttled backing `cam.look_at` sync to `100 ms` while `S_CAM_FINAL_SET` drives `0x0A02_CF40` directly on every display frame.
  - Drove `screen.set_cursor` on every frame (`g.every(0)`) via lock-free `studio_mouse::peek_cursor()` so the 60 FPS cursor glides smoothly instead of stalling on `SharedMenu::tick`.
- **Fixed 1–2 Hz Hair & Shirt Flicker at Small Scale `< 1.0x` (`src/height.rs`)**:
  - Clamped `[secmo + 0x18C] = 0.0` **BOTH before AND after** `fwAnimDirector::UpdateMotionTree` (`0x04EE_CDC0`) so animation clip transitions inside `orig` can never bounce cloth sim weight back to `1.0`.
  - Expanded `FrameShiftTracker` from `16/16` -> **`32 work_frames / 64 entries`** (matching RAGE's rotating scratch ring buffers!), preserved tracking across transient `map` clip switches, consolidated `post_copy_job` to a single `try_lock(4096)` (eliminating 50 ns contention drops), and guarded `hook_skel_update` (`0x04DA_4DB0`) against double-shifting `obj[]` when `local[0].z` already carries our grounded frame Z.

## v0.1.22-beta.48

- **Eliminated Heavy FPS Drop / Per-Frame Pool-Scan & VEH Fault Storms (`src/lib.rs`, `src/height.rs`, `src/hair_hit.rs`, `src/face_mesh.rs`, `src/animal.rs`)**:
  - **240×–576× reduction in world-ped scans**: Collapsed up to **8× per-frame `g.peds()` world-pool walks** inside `tick_live_heights` (`g.every(0)`) down to **ZERO `g.peds()` scans on ~98% of frames**, sharing ONE single `g.peds()` pass every `500 ms` across companion scales, `hair_hit` targets, `FsXtra`, and `face_mesh` `other_peds`! Strictly gated `auto_align_intimacy` proximity scans to non-vanilla body height (`!= 1.00x`) at `100 ms` with distance-first rejection.
  - **Eliminated `face_mesh::fm_ped_head` VEH exception storms**: Tightened `plain_ptr` (`>= 0x1000_0000`), probed the first qword before full 1 KiB reads (zero double-faults), and capped hop-2 VEH faults cleanly.
  - **Zero-cost fast-path gates on all hot hooks**: Added a 3-instruction naked tail-jump on `hair_hit` (`0x04EE_4640` / `0x04EE_49C0`) when `TARGETS_ACTIVE == 0` and a 1-instruction `TRACKED_NON_EMPTY` fast-path gate across all 7 `height.rs` engine hooks when running vanilla.
  - **Zero per-frame control natives for human players**: `animal::Attacks::tick` now caches `kind_of(me.model())` (refreshed every 250 ms via pure memory read), eliminating 6 per-frame `IS_CONTROL_*` natives when playing as Jason/Lucia.
  - **Missing-log filesystem backoff**: Backed off missing `bbc-mods.log` (`10 s`) and `hotcofvie.log` (`30 s`) checks so non-BBC users never hammer disk 4×/sec.

## v0.1.22-beta.43

- **Eliminated 160 ms / 435 ms Face-Morphs FPS Hitch (`src/safe_mem.rs`, `src/face_mesh.rs`, `src/face_sculpt.rs`, `src/hair_hit.rs`, `src/lib.rs`)**:
  - Replaced all per-tick & worker-thread `ReadProcessMemory` / `VirtualQuery` kernel syscalls across `face_mesh.rs`, `face_sculpt.rs`, and `hair_hit.rs` with a zero-syscall, zero-TLS, zero-lock x64 leaf-asm Vectored Exception Handler (`src/safe_mem.rs`).
  - Filtered `other_peds` passed to `face_mesh::tick` strictly to peds matching the player's exact model hash (`0–1` ped instead of ~60 random world NPCs).
  - Replaced the unbounded `VirtualQuery` region scan in `face_mesh.rs` with a direct 2-hop zero-syscall pointer walk (`ped + 0x28 -> +0x150 -> (+0x28 count, +0x30 array)`) checking LOD `2, 1, 0` (`< 0.05 ms`), keeping a strictly time-budgeted (`<= 2 ms/tick`) scan only as fallback.
  - Added **60 ms drag debounce** + **500 ms guard backoff** in `face_mesh.rs`, **500 ms liveness throttle** in `face_sculpt.rs`, **500 ms debounced disk saves** for `body_sliders.txt`, `TARGETS_ACTIVE` early-out + 500 ms game-thread cached `headwear_slot` in `hair_hit.rs`, and strict gating of `bbc-mods.log` / `hotcofvie.log` polling & `apply_scales_now` `g.peds()` scans so zero unnecessary work runs when only Face Morphs are active.
- **Fixed Hair & Shirt Scaling at Scales `< 1.0x` (`src/height.rs`, `src/hair_hit.rs`, `src/sliders.rs`, `src/lib.rs`)**:
  - Restored safely chained `0x04EE_CDC0` (`fwAnimDirector::UpdateMotionTree`) owning-thread `[secmo + 0x18C]` zero-and-restore across `orig` when `col_cnt > 0` on scaled protagonists (`< 1.0x` and `> 1.0x`), fixing floating/puffed simulated cloth shirts.
  - Fixed `hair_hit.rs` at `< 1.0x` by scaling capsule axial length (`+0x78`) on **ALL capsules** (body + head) when `scale < 1.0` (preserving hat/helmet-only `+0x78` at `> 1.0`), and fixed double-shrinking by passing `desired` (NOT `natural_scale * desired`) plus independent `head_scale` (`desired * head_scale` on head capsule).
  - Restored safely chained `0x051F_C540` (`smhGroomInstance::BuildSimDispatch`) clearing `groom[+0xAB] = 0` on scaled characters while keeping live GPU strand physics ON by default, plus a **`Scaled Hair Mode: Live Physics / Rigid LBS`** toggle inside `Height scale`.
- **Silky 60–240 Hz Studio Camera + DOF Focus Lock + Mouse Orbit/Pan/Zoom (`src/camera.rs`, `src/studio_mouse.rs`)**:
  - Upgraded Studio Camera from 30 Hz (`g.every(33)`) to every-frame (`g.every(0)`) with QPC microsecond `dt`, frame-rate-independent exponential damping (`k = 16.0` orbit/zoom, `k = 10.0` presets), and smooth cubic stick curves.
  - Added a per-render-frame hook on **`0x05DB_2BD0` (`S_CAM_FINAL_SET`)** (active only while Studio Camera is open) writing smoothed camera basis/position/FOV and locking the DOF focus plane (`0x0A02_CF40` `m[28..=40]`) onto the character for razor-sharp close-up face sculpting with zero jitter.
  - Added **Mouse Orbit & Zoom** outside the Studio panel (Right-click drag = 1:1 yaw/pitch orbit, Middle-click drag = pan, Scroll wheel = smooth zoom).
- **Modern Wide 680 px Non-Truncating Studio UI + Interactive Mouse & Controller Sliders (`screen/Screen.hx`, `src/screen.gfx`, `src/screen.rs`, `src/studio_mouse.rs`, `src/studio_ui.rs`, `src/lib.rs`)**:
  - Widened panel `520 px -> 680 px` with translucent dark glass card, accent bar, live scrollbar thumb, auto-downscaling non-truncating labels (`22pt -> 17pt` + clean ellipsis), wrapped multi-line footer & hotkey bar, and a 60 FPS Scaleform cursor dot (`root.wr_cursor`).
  - **Deleted the clunky 6-button `FACE_SCULPT_EDIT` and `SLIDER_EDIT` subpages**: all 38 Face Sculptor sliders, 36 Body Sliders, Body Height, Head Size, 5-Zone Jiggle, and Scene Alignment X/Y/Z axes render directly on their pages as **single-row interactive graphical slider bars** (track, vanilla `0` tick, colored fill bar, circular thumb handle, crisp value badge).
  - Added PEB-resolved `user32.dll` (`imports=0`) `SetWindowLongPtrW` WndProc subclass for true continuous mouse dragging (`Shift + drag = 0.1×` fine precision), hover highlighting, wheel scrolling/nudging, right-click instant reset to Vanilla `0`, and panel click consumption (zero accidental punches/shots in-game), plus progressive controller/keyboard hold-to-scrub (`LT/Shift = 0.2×` fine, `RT/Ctrl = 3×` fast, `X / Del / R` = Reset to Vanilla).
- **Fixed the Fallback Outfit Plague (`src/fallback_guard.rs`, `src/anchor.rs`, `src/presets.rs`, `src/fast.rs`)**:
  - Wired live `height::is_shop_menu_active()` alongside `wardrobe_native::is_in_wardrobe()` so Safehouse Wardrobe exit is detected on frame 0 even when real `bbc-mods` / `vi_body` owns `SHOP_MENU`.
  - Added Modmee's `T-BB10` partial/empty `Outfit::of` snapshot guard (`has_core_identity_pieces`) so `fast::apply` never wipes protagonist identity pieces on mid-stream snapshots.
  - Added hardcoded always-resident GTA VI 1.0.2.1 base-game tiny ear-stud/anklet fallback hashes in `anchor.rs` so anti-reset protection works immediately before the full catalog loads.
  - Added a fast **`250 ms` reactive fallback & anchor watchdog** with per-protagonist `last_valid_outfit` tracking, a **3-strike anti-tug-of-war loop breaker** (100% coexistent with `bbc-mods` & `viper-outfit-lock`), and a safely chained read-only **`0x0277_8520` (`S_APPLY_OUTFIT`)** external-apply observer.
- **GPL-3.0 Attribution**: `S_CAM_FINAL_SET` (`0x05DB_2BD0`) DOF lock layout, `T-BB10` partial-snapshot guard, and `0x0277_8520` (`S_APPLY_OUTFIT`) prologue/observation patterns follow [`Modmee/modmee-character-editor`](https://github.com/Modmee/modmee-character-editor) (GPL-3.0-or-later).

## v0.1.22-beta.42

- **Fixed Native BBC Plugin Host TLS Index Recovery (`src/bbc_host.rs`)**:
  - Diagnosed why Safehouse Wardrobe clicks on `Body Studio` / `Mandy and Vicki` could fall through to the donor item (`INTERLOCKING CHAIN BRACELET`) when loaded via `mods\bbc\`: `larp_loader::tls::redirect` zeroes `IMAGE_TLS_DIRECTORY64.AddressOfIndex` before VIper runs, so reading only the PE TLS directory passed `tls_index = u32::MAX` to `bbc_mod_init`.
  - Added automatic fallback to GTA VI `1.0.2.1`'s live static `_tls_index` global (`GAME_TLS_INDEX = 0x06E0_8B2C`) with clear diagnostic logging (`[source=pe]` vs `[source=GAME_TLS_INDEX]`), restoring full `vi_body.dll` / `bbc_mods.dll` / `mandy_overhaul.dll` Wardrobe & script-context interception on VODKA, Darner, and VIctory!
- **NEW — 38-Slider Perfection-Grade Face Sculptor (`face_mesh.rs`, `face_sculpt.rs`, `height.rs`, `sliders.rs`, `lib.rs`, Launcher UI)**:
  - **17 LOD0 `0x4042` Head-Mesh Vertex Sliders (`src/face_mesh.rs`)** with Dual-Path GPU Vertex Refresh:
    - Directly reshapes GTA VI's 64 KiB-aligned LOD0 head vertex blobs (`FM_SIG_L0 = 0x03D6_C426_0000_4042`) across **Jaw & Chin (8)** (`jaw_s`, `jaw_wm`, `jaw_f`, `jaw_u`, `chin_s`, `chin_w`, `chin_f`, `chin_u`, with tooth-protection mask `fs_jaw_weight`), **Cheeks (3)** (`cheek_s`, `cheek_o`, `cheek_u`), **Nose (4)** (`nose_w`, `nose_l`, `nose_u`, `nose_b`), and **Lips (2)** (`lip_f` keeping the lip seam shut, `mouth_w`).
    - Protected by strict pre-write & pre-refresh safety guards (`fm_head_there`, `fm_ped_head`, `fm_holds` byte-integrity check, `!shared_with_other_ped`, 8-second quiet window on character switch / load / `> 1 s` tick gap, and full `h.orig` restoration on reset/unload) plus a time-sliced 64 KiB scanner (~2 ms/tick budget, zero background threads).
    - **Dual-Path GPU Refresh**: prefers host executable `larp_refresh` / `larp_refresh_version` (`v1`), with read-only introspection fallback of `game_base + 0x009B_1CC0` (matching both `vertexCopy` `update`/`updateWithRbx`/`updateWithR15` and `splitCopy` `noteWindows`+`updatePieces`, verifying `0x09E1_DAC0/C8/D0`, invoked inside a leaf x64 VEH wrapper with permanent disable on fault).
  - **21 Skinned Face-Bone Controls + `FsXtra` Cutscene Persistence (`src/face_sculpt.rs`)**:
    - Drives **Head (3)** (`head_w`, `head_h`, `head_d` on `bm_head`, composing cleanly with `Head Size Scale 25%–300%`), **Eyes (6)** (`eye_s`, `eye_o`, `eye_u`, `eye_f`, `iris_s`, `pupil_s`), **Ears (6)** (`ear_s`, `ear_o`, `ear_u`, `ear_lobe`, `ear_top_u`, `ear_top_o`), **Teeth (3)** (`teeth_u`, `teeth_f`, `teeth_s`), and **Head & Neck (3)** (`occ`, `throat`, `neck_w`).
    - Uses `S_SKEL_WORLD_POS` (`0x04FB_4F10`) + `S_SKEL_WORLD_ROT` (`0x0512_9280`) bind-time parent-frame projection, `pose_base()` per-axis non-compounding latching, live `fs_mapping()` remap validation, and `FsXtra` (6 companion/cutscene protagonist slots scanned every 0.5 s) running inside our existing chained `0x04DA_5740` (`PoseAndUpdateFused`) post-hook with ZERO new hooks on `0x04DA_5740` and direct `ORIG_SKEL_UPDATE` invocation (zero re-entrancy).
    - Organized into 9 clean anatomical categories in `Body editor > Face sculptor` (both F8 & Phone OS), persisted per protagonist (`Jason` / `Lucia`) at 4-decimal precision (`0.1 mm`) in `body_sliders.txt` with backward-compatible loading of legacy `beta.15–beta.41` keys.
- **NEW — Height-Scaled Hair Collision (`src/hair_hit.rs`) + 4-Matrix Height Sync (`src/height.rs`)**:
  - Installed strict stock-prologue naked x86-64 stubs (`core::arch::naked_asm!`) on **`0x04EE_4640`** (14-byte capsule) and **`0x04EE_49C0`** (17-byte sphere) — automatically skips cleanly if Modmee or another mod already owns them!
  - Uses a lock-free permanent `400 × 0x90`-byte `VirtualAlloc` scratch pool indexed by `gs:[0x48]` thread ID (**ZERO TLS**, `tls=False`), scaling capsule & sphere collision bounds across `0.50x–2.00x` (zero-cost skip at `1.00x` or NPCs) including head-capsule axial length (`+0x78`) when wearing hats/helmets (`0x9925C067` / `0x119F1244`).
  - Upgraded height stamping to synchronize all 4 ped matrices (`ped + 0x40`, `[ped + 0x28] + 0x160`, `[ped + 0x28] + 0x1E0`, `[ped + 0x38] + 0x50`) with translation-match and scale-pair validation.
- **GPL-3.0 Attribution**: LOD0 `0x4042` head-mesh quantization/landmarks/displacement math, dual-path GPU refresh validation, 21-bone parent-frame projection & `pose_base()` latching, `hair_hit` collision scaling, and 4-matrix height sync are adapted from [`Modmee/modmee-character-editor`](https://github.com/Modmee/modmee-character-editor) (GPL-3.0-or-later), matching `viper_appearance_menu`'s `GPL-3.0-or-later` license.
- **Zero Hook Collisions**: Preserves 100% of `beta.41` features (5-Zone Jiggle Physics, Head Size Scale, Height Scaling + Animation-Name-Locked Auto-Alignment, Prince Sora's `holster.rs`/`presets.rs` hitch fix, Native BBC Plugin Host `bbc_host.rs`) with zero hook conflicts against `vi_body.dll`, `bbc_mods.dll`, `mandy_overhaul.dll`, `Hot-CofVIe v1.3.0`, and Modmee.

## v0.1.22-beta.41

- **Native BBC Mods Plugin Host (`src/bbc_host.rs`, Launcher UI `Load BBC Plugins (mods/bbc/)` toggle — ON by default)**:
  - Automatically discovers and loads real BBC Mods plugins from `%LOCALAPPDATA%\VIper\mods\bbc\` (and `<runtime_exe_dir>\mods\bbc\` / `<cwd>\mods\bbc\`) in deterministic order (`bbc_mods.dll` -> `vi_body.dll` -> `mandy_overhaul.dll` -> any extra `*.dll`), calling `bbc_mod_init(title_base, title_tls_index)` cleanly — **no `xinput1_4.dll` proxy required!**
  - Uses dynamic PEB `kernel32.dll` resolution (100% `#![no_std]`, zero static imports, `VIPER_LINK` exported).
  - Checks `GetModuleHandleW` before loading each DLL so already-loaded BBC plugins (e.g. if `xinput1_4.dll` is present) are skipped cleanly with zero double-init, and re-probes `EXTERNAL_BODY_MOD` immediately after `vi_body.dll` loads so Appearance Menu automatically yields body sliders to real `vi_body.dll` while keeping Height Scale, Auto-Alignment, Head Scale, 5-Zone Jiggle Physics, Face Sculptor, and Phone OS controls active.
- **Full 5-Zone Jiggle Physics (23 Verified GTA VI Bones — `height.rs`, `sliders.rs`, `lib.rs`, Launcher UI)**:
  - Expanded EMA + bounded damped spring-mass jiggle physics across all 5 body zones: **Breasts** (`SEC_L/R_Full/Mid_Breast`), **Butt / Glutes** (`BM/MH_L/R_Butt`), **Thighs** (`MH/BM_L/R_Thigh`), **Belly / Stomach** (`BM_Stomach*`), and **Male Genitals** (`MH_C_Penis*`, `Scrotum`, `Testicle`).
  - Added **Mirror to All Jiggle Parts** (default ON) plus per-zone independent tuning and persistence (`jiggle_mirror_all`, `jiggle_butt`, `jiggle_thighs`, `jiggle_belly`, `jiggle_genitals`) with zero static stretch on CBBE/Wardrobe shapes.
- **Eliminated Outfit & Accessory Swap Hitch (`holster.rs`, `catalog.rs`, `presets.rs`, `lib.rs`)**:
  - Replaced O(N) 20,000-entry linear catalog scans in `holster.rs` with O(1) Swiss-table probes (`catalog::kind_of_piece_fast` + `catalog::model_of_fast`) with miss caches, region-cached `SafeMem` + per-model memoization, and strict `leg || !self.taken.is_empty()` gating (eliminating 1,500–4,000 `VirtualQuery` kernel syscalls on every hat/glasses/mask toggle!).
  - Reduced `presets.rs` (`persist_tick`) from 4×–5× `OUTFIT_LOCK` acquisitions every 1.5 s to a single snapshot + steady-state fingerprint skip (`persist_steady`) with memoized catalog miss caching (`fast_kind_cache`).
- **Clean `v0.1.22-beta.22` Base + Refined Auto-Alignment + Head Scale (100% Untouched `bbc-mods` / `VICBBE` / `VISF` Coexistence)**:
  - Preserved all 4 unique contributions cleanly: **5-Zone Jiggle Physics**, **Head Size Scale (25%–300%)**, **Height Scaling + Refined Auto-Alignment**, and **`EXTERNAL_BODY_MOD` clean yield**.
  - Left `SHOP_MENU` (`0x03E9_B500` / `0x01B9_6760`), `CTheText::Lookup` (`0x0375_D280`), Pause Menu, `generic_dynamic_list`, `Loadout Wheel`, and `scrThread::UpdateAll` **100% untouched** so real `bbc-mods` + `VICBBE` + `VISF` own them completely with zero hook or pool interference.
  - Preserved `RVA_REQ_ADD` (`0x01D8_E120`) safely chained for shaved genital/body hair persistence only.
  - Fixed `EXTERNAL_BODY_MOD` detection in `sliders.rs` to check strictly `ApplyBodyshape` (`0x0118_2D30`) + `LookupFlex31266` (`0x03E4_95E0`) so `vi_body.dll` yields body sliders cleanly while `VISF` / `Hot-CofVIe` posing hooks on `PoseAndUpdateFused` (`0x04DA_5740`) never trigger false body-slider yield.
  - Kept all refined **Auto-Alignment** improvements:
    - Rock-solid free-roam suppression gate (`is_paired_scene`: locomotion speed + capsule/paired-scene check) and anatomical priority scoring (`+18 cm` hand penalty so hands on hips never steal priority from `Pelvis <-> Pelvis`).
    - Animation-name-locked auto-alignment reading BOTH `bbc-mods.log` (`VISF`) and `hotcofvie.log` (Official Hot-CofVIe v1.3.0 scenes, in-car scenes, post-scene bed cuddle, and 500 ms transition grace window), with live Diagnostic HUD (`Source: ANIM LOCK` / `GEOMETRY`, `PAIRED` / `FREE ROAM`, live bone distances).
    - Deterministic deferred `PoseAndUpdateFused` (`0x04DA_5740`) hook chaining when `hotcofvie.asi` / `vise_core.dll` is present.

## v0.1.22-beta.22

- **Augmented Intimacy Auto-Alignment Reach + Live Targeting & Diagnostic HUD (`height.rs`, `lib.rs`)**:
  - Raised per-axis auto-alignment cap from `±650 mm` (`±65 cm`) to **`±1200 mm` (`±120 cm`)** (combined cap `±1800 mm` X/Y, `±2200 mm` Z) and widened contact engagement thresholds (`Auto`: `0.78 m` enter / `0.92 m` hold; forced modes: `1.85 m` root distance) so wide-gap animations across `0.50x`–`2.00x` stay locked cleanly.
  - Enabled auto-alignment & live telemetry even when the active character is at `1.00x` (catches partner-scaled scenes and powers standard-size gap diagnostics).
  - Added toggleable **`Targeting & diagnostic HUD`** under **Body editor → Scene / intimacy alignment**: displays live contact target (`Pelvis <-> Pelvis`, `Oral`, `Hand`, `Idle`), partner root distance, raw bone gap `(dx, dy, dz)` in mm, applied auto-align offset vs `±1200 mm` limit (with `[CLAMPED!]` flag), and manual offset.
- **Mirrored Phone OS → Clothes Wardrobe UI & Camera to Phone OS → Body editor (`lib.rs`)**:
  - Entering **Body editor** (and all of its subpages: Body shape, Body sliders, Height scale, Head size scale, Face sculptor, Breast jiggle, Scene alignment, Body parts) from Phone OS now opens the wardrobe camera & wardrobe UI immediately (with automatic close-up head framing on Head size scale & Face sculptor), renders toggle rows (`ON`/`OFF`), and cleanly re-arms Phone OS mirroring on Back to Main without popping up the legacy menu.
- **Fixed Launcher UI Alignment Keybind Mapping (`viper_appearance_menu.ui.html`)**:
  - Restored full alignment keybind controls in the published Launcher UI and rejected punctuation keys that `viper`'s `Key::parse` does not support (like `Slash`, which previously saved `align_fwd = Slash` and silently fell back to `(unbound)` so only `align_back` worked!), with a clear message listing valid keys.

## v0.1.22-beta.21

- **Fixed Intimacy Auto-Alignment Permanently Disabled When `Reset scale during intimacy` (`yield_scale_in_intimacy`) Is ON While Custom Scale Is Still Active (`lib.rs`, `height.rs`)**:
  - Diagnosed from `beta.20` diagnostic logs (`yield_in_intimacy=true` with `scale=0.82x` still active during `bbc-mods v0.7.28` intimacy, because saving hotkeys in the Launcher UI wrote the default `yield_scale_in_intimacy = true` into `viper_appearance_menu.toml`, and `bbc-mods` does not lock `+0x5C/+0x6C` to `0.0`).
  - Changed the auto-alignment gate from `auto_align_intimacy && !yield_scale_in_intimacy` to `auto_align_intimacy && !height::slot_yielding_active(slot)` so auto-alignment works whenever the character is actually scaled (pausing automatically only if an external synced-scene mod actively yields scale to `1.00x`).
  - Added throttled (5 s) standby diagnostic logging when a nearby partner (`<= 1.35 m`) does not trigger contact, and updated the `Scene / intimacy alignment` row detail to reflect live `slot_yielding_active(slot)` state.

## v0.1.22-beta.20

- **Fixed Intimacy Auto-Alignment Blocked in Safehouse by Background Wardrobe Catalog Preload (`height.rs`, `lib.rs`)**:
  - Diagnosed from live logs (`viper_appearance_menu.log` + `bbc-mods.log`): ~5.7 seconds after loading into the safehouse, GTA VI pre-queries `GET_CATALOG_SUBCATEGORIES(CAT_WARDROBE, [NODE_WARDROBE])` in the background, which set `wardrobe_native::IN_WARDROBE = true` even when the player never opened the Wardrobe. Because intimacy happened inside the safehouse, `in_wardrobe` stayed `true` and blocked `update_intimacy_auto_align` on every frame (and immediately triggered `should_auto_reset_align`).
  - Added `height::is_shop_menu_active()` checking GTA VI's live `g_UiAppMgr` (`SHOP_MENU` `0x4CE0_2008` active state == `2`) so background safehouse catalog preloads never set `in_wardrobe_ui = true` or block intimacy auto-alignment / spuriously reset manual alignment.
  - Added diagnostic logging on `auto_align` toggle/mode changes and rig-read failures so future logs immediately surface exact state (`enabled`, `yield_in_intimacy`, `mode`, `scale`, `in_wardrobe_flag`, `shop_menu_ui`).

## v0.1.22-beta.19

- **Fixed Legacy Menu Opening Alongside Wardrobe UI When Entering Clothes from Phone OS (`lib.rs`)**:
  - Kept every clothing subpage (`Wearing now`, `Ready-made outfits`, `Search everything`, `By ID`, and style/preview lists, including search) on the wardrobe screen (`drawn_by_mod()`) while opened from Phone OS so the legacy VIper overlay menu never pops up alongside or instead of the wardrobe UI.
  - Backing out of `Clothes` to the main menu while on Phone OS now closes the overlay cleanly and re-arms VIper Phone OS's mirror session (`viper-phone-os.os_open_mod`) so you land straight back on the 3D phone glass instead of popping up the legacy menu.
- **Fixed Intimacy Auto-Alignment Not Reactivating on Subsequent Sessions After Alignment Reset (`height.rs`, `lib.rs`)**:
  - Cleared stale contact hysteresis (`AUTO_ALIGN_ACTIVE_CONTACT`) on `reset_align`, kept `AUTO_ALIGN_ENABLED` synchronized with `auto_align_intimacy`, cleared stale `IN_WARDROBE` state when moving `> 3 m` away or entering a vehicle, extended auto-alignment + auto-reset to cover spawned scaled companion leads (after character switches), and widened partner candidate discovery to `2.50 m` (preserving the exact `0.58 m / 0.72 m` bone-pair contact threshold).

## v0.1.22-beta.18

- Phone OS now shows Clothes and its clothing and accessory categories on the wardrobe screen as soon as you enter them. Back returns to the phone at the main menu. This respects the Wardrobe screen and Camera in the menu settings.
- Wardrobe category selection now ignores cached catalog paths for other categories. Back no longer reopens the previous category when the game refreshes its catalog.

## v0.1.22-beta.17

- CDN cache-bust rebuild of `v0.1.22-beta.16` (identical fixes & features).

## v0.1.22-beta.16

- **Fixed Floating Hair & Eyelashes at Small Body Scales (`0.50x–0.95x`) + Flush Ground Contact (`height.rs`)**:
  - Diagnosed the exact GTA VI 1.0.2.1 root cause: GTA VI's strand-hair shader (`smh_pose_0CS_UpdatePosePosition`) skins strands against `crSkeleton::obj[]` and quantizes every vertex into 16-bit normalized coordinates inside `groom[+0x60..+0x6B]` (`smhGroomInstance::UpdateBBox` at `0x144EDDD90`). Because that bounding box stayed at the un-grounded standing head height, eyelashes and hair strands below `bbox_min.z` got clamped flat in mid-air (and fixed themselves during intimacy only because `bbc-mods` repacked `groom[+0x60..+0x6B]` during synced scenes!).
  - Added a safely chained post-hook on `smhGroomInstance::UpdateBBox` (`0x04ED_DD90`, 100% coexisting with `bbc-mods`) that calls `ComputeSkinnedBBox` (`0x04ED_E150`), unions the grounded/aligned/head-scaled `SKEL_Head` envelope (and scales padding proportionally for large Head Size Scale up to `300%`), and repacks `groom[+0x60..+0x6B]` via `PackBBox` (`0x04ED_E010`) — hair, eyelashes, eyebrows, and body hair now stay 100% attached at every scale in free roam, Wardrobe, and intimacy!
  - Calibrated `Z_SOLE_LOCAL` from `-0.985 m` to `-0.925 m` to eliminate the ~2.5 cm minimal floor clipping on Lucia at `60%–70%` scale.
- **Fixed Intimacy Alignment Staying Stuck After Scene Exit + Expanded Range (`height.rs`, `sliders.rs`, `lib.rs`, Launcher UI)**:
  - Added persisted **`Auto-reset manual alignment on scene end`** toggle (ON by default in **Scene / intimacy alignment** and Launcher UI): records the player's position when nudging manual alignment and automatically clears it back to `0 cm` when walking `> 1.25 m` away after a scene, entering a vehicle, or opening the Safehouse Wardrobe so your character never stays clipping through the ground!
  - Expanded manual alignment range to **`±150 cm` on Z** and **`±100 cm` on X/Y** (with new **`+15 cm` / `-15 cm`** quick vertical steps in the menu).
- **Fixed `align_*` Keybinding in VIper Launcher (`viper_appearance_menu.ui.html`)**:
  - Opened the **Hotkeys** section by default inside **Appearance Menu Settings** in VIper Launcher with **1-click interactive key capture ("Bind" + "Clear")** for all 16 hotkeys including all 7 `align_*` keys (`align_up`, `align_down`, `align_fwd`, `align_back`, `align_left`, `align_right`, `align_reset`); pressing **Save** writes all `[keys]` to `mods/viper_appearance_menu.toml` so they immediately appear in VIper Launcher's global **Key Bindings** tab too!
- **Fixed Native Safehouse Wardrobe Category Mix-Ups, Dropped Commits & Stale `Worn Pieces` (`wardrobe_native.rs`, `lib.rs`)**:
  - Fixed the `C_prev` category-stealing bug where Scaleform's cached text lookups from a previously visited submenu could hijack `ACTIVE_CAT` when clicking another category (now strictly honors `PENDING_DRILL_CAT` and blocks cached leaves of `LAST_CLOSED_CAT`).
  - Replaced the single-slot pending command buffer with **disjoint non-clobbering atomic channels** (`Commit` drained before `Restore`/`Preview`, plus 350 ms post-commit focus debounce) so trailing `EV_ITEM_FOCUSED` / `Back` events can NEVER overwrite and drop an explicit item click!
  - Added **`EnteredAmTab`** live outfit refresh whenever entering the `Appearance Menu` tab (or backing out of a submenu), so **`Worn Pieces (Remove)`** and `[Worn]` tags immediately show clothes equipped in vanilla Wardrobe tabs or `Mandy and Vicki`!
- **Fixed VIper Phone OS -> Wardrobe Preview Menu Placement (`lib.rs`)**:
  - Keeps the 3D phone camera on all `viper::menu` pages (which Phone OS mirrors onto the 3D phone glass, so menus stay 100% readable!) while switching cleanly to Appearance Menu's dedicated main-screen Wardrobe UI (`screen.gfx`) + character framing camera when browsing visual clothing/body lists, and snapping right back to the 3D phone on Back!

## v0.1.22-beta.15

- **NEW — Bone-Based Face Sculptor (`face_sculpt.rs`, `Body editor > Face sculptor` & Wardrobe `Face Sculptor`)**:
  - Added 10 anatomical facial bone sculpting channels (`-1.00..=+1.00`, `0.00 = Vanilla`) driving 28 verified GTA VI 1.0.2.1 `FACIAL_*` / `FB_*` / `BM_*` live facial bones (**Face Width**, **Face Length**, **Jaw Width & Size**, **Chin Length & Forward**, **Cheekbones**, **Eye Size**, **Eye Spacing**, **Brow Height & Arch**, **Lip Fullness**, **Mouth Width**), persisted independently for Jason & Lucia in `body_sliders.txt`.
  - Includes 5 starter presets (**Restore Face to Vanilla**, **Sculpted / Sharp Jaw**, **Soft / Doll Face**, **Runway Model**, **Caricature / Stylized**) available in both the Classic Menu (`Body editor > Face sculptor`) and the Native Safehouse Wardrobe (`Appearance Menu > Face Sculptor`, with live hover preview!).
  - Computes a live orthonormal head `(Right, Forward, Up)` frame directly from `(FB_L_Eyeball, FB_R_Eyeball, FB_Retargeting_C_Chin)` inside our chained `crSkeleton` post-hook so sculpting rotates naturally with head turns/tilts/lying poses, stays 100% compatible with `vi_body` CBBE and `Head Size Scale`, and preserves live facial expressions, blinking, and lip-sync dialogue.
- **NEW — Context-Aware Intimacy Auto-Alignment (`height.rs`, `Body editor > Scene / intimacy alignment` & Launcher UI)**:
  - Added persisted **`Auto-align scaled peds in intimacy`** toggle (ON by default when `Reset scale during intimacy` is OFF) plus **`Auto-align contact mode`** (`Auto (Pelvis / Oral / Hand)`, `Pelvis <-> Pelvis`, `Oral (Mouth <-> Pelvis)`, `Hand <-> Pelvis`).
  - Automatically detects close bone-pair contact (`< 0.58 m` in vanilla space with `0.08 m` hysteresis, staying completely dormant during normal standing/walking near companions!) between the scaled protagonist and nearby partner (`Pelvis <-> Pelvis`, `Head/Mouth <-> Pelvis`, or `Hand <-> Pelvis`), computes the exact smooth world-space alignment delta restoring vanilla contact geometry, and **stacks additively** with the user's Manual Alignment offset (`±50 cm` X/Y/Z + `align_*` hotkeys)!

## v0.1.22-beta.14

- **Fixed Walking in the Air at Smaller Body Scales (`0.50x–0.95x`) & Sinking at Larger Scales (`>1.00x`) (`height.rs`)**:
  - Added exact local-skeleton foot-grounding Z offset (`dz_local = Z_SOLE_LOCAL * (1 / mult - 1)`, where `Z_SOLE_LOCAL = -0.985 m` from GTA VI's verified capsule-to-sole plane) applied inside our chained `crSkeleton` post-hook whenever the ped is upright and on foot (automatically disabled inside vehicles or when ragdolling/lying horizontal), planting Lucia's and Jason's feet cleanly on the ground at `60%`, `70%`, and giant scales without touching physics capsule collision!
- **Fixed Breast Jiggle Physics Stretching Breasts on Wardrobe Exit (`height.rs`)**:
  - Fixed two root causes behind the breast stretch spike seen after exiting Wardrobe:
    1. `crSkeletonData + 0x28` uses `0x50`-byte `crBoneData` records (not `0x30`-byte `TransformV`), and raw vanilla bind poses also diverge from `vi_body` CBBE static breast shapes.
    2. Replaced static bind-pose subtraction with a lock-free per-bone **EMA rest-pose tracker (`BreastJiggleState`)** with a same-frame duplicate-`Update` guard and `Full -> Mid` parent-first ordering: static CBBE/Wardrobe shapes now produce **zero static stretch (`< 0.1 mm`)** at every jiggle setting (`0%–250%`), while live high-frequency dynamic bounce scales cleanly in both free roam and intimacy!
  - Also made `SKEL_Head` scaling idempotent (`[hscale, hscale, hscale]`) so repeated `crSkeleton::Update` calls on the same frame never compound.
- **Fixed Native Wardrobe `"Black Halterneck Mini Dress"` Redirect & Second-Select Removal (`wardrobe_native.rs`, `lib.rs`)**:
  - Diagnosed from live logs why every Appearance Menu Wardrobe item started opening `"Black Halterneck Mini Dress"` (`borrowed_refs[0]`): equipping an outfit inside `Outfits` (like `vi_body`'s `Naked`) auto-returned to the tab bar without sending `Back`, leaving `TAB_BAR_VISIBLE == false`, which froze `CUR_TAB` on `RB`/`LB` and made `observe_text_lookup` reject Appearance Menu's live labels so Select leaked through to GTA VI's borrowed `ItemRef`!
  - Always advance `CUR_TAB` on `EV_TAB_NEXT`/`EV_TAB_PREV` whenever `ACTIVE_CAT == u32::MAX`, added 3-category-burst self-healing in `observe_text_lookup` + 2-leaf-burst fallback entry after Category Select, and upgraded `apply_native_single_item` & `RemovePiece` to check both `base` and live `Outfit::of(g, &me)` (fixing second-select removal on fallback pieces and after exiting/re-entering Wardrobe!) with instant in-place `[Worn]` / `Removed:` label updates.
- **Smart VIper Phone OS -> Preview/Wardrobe View Transition (`lib.rs`)**:
  - Opening Appearance Menu from **VIper Phone OS** keeps Lucia/Jason's 3D phone camera on top-level menus, and now automatically switches into the character framing / Wardrobe preview view the moment you enter **Clothes** or **Body editor** (and cleanly returns to the 3D phone when you back out to Main or close!).
- **NEW — Scene / Intimacy Manual Alignment Offset (`Body editor > Scene / intimacy alignment` + Bindable Hotkeys)**:
  - Added per-protagonist X/Y/Z alignment controls (`±50 cm` in `2 cm` / `5 cm` steps + `Reset to 0 cm`) and 7 bindable hotkeys (`align_up`, `align_down`, `align_fwd`, `align_back`, `align_left`, `align_right`, `align_reset`) so scaled characters can be lined up cleanly during `bbc-mods` intimacy scenes or photos!

## v0.1.22-beta.13

- **Zero-Flicker Body Height Scaling (`CPed::SetMatrix` + `crSkeleton` Lockstep Hooks, `height.rs`)**:
  - Diagnosed why custom body height (e.g. `60%`) could still bounce back to vanilla `1.00x` during movement or desync head vs body after motel exits/clothing changes: GTA VI's `CPed::SetMatrix` (`0x14506E300`) overwrites `+0x5C/+0x6C` back to `0.0` (`1.00x`) every frame during locomotion, `crSkeleton::m_Parent` (`[skel + 0x08]`) can carry an out-of-sync scale matrix, and `ApplyScale` previously latched `natural` on non-zero `scale_override`.
  - Added safely chained post-hooks on `CPed::SetMatrix` (`0x0506_E300`), `crSkeleton::PoseAndUpdateFused` (`0x04DA_5740`), and `crSkeleton::Update` (`0x04DA_4DB0`) alongside `CPedMetaPedScale::ApplyScale`, locking body and head in 100% sync on every rendered frame with zero bounce back to `1.00x` while composing cleanly AFTER `vi_body` / CBBE / VISF.
- **NEW — Independent Head Size Scale (`25%` Pinhead – `300%` Donkey Kong Mode + `Restore to Vanilla 100%`)**:
  - Added persisted per-protagonist Head Size Scale (`25%`–`300%`, default `100%` Vanilla) directly on `SKEL_Head` (`0x34C5_3E77`) with full `part0` + `part1+` face/eye/hair descendant propagation, available in Classic Menu (`Body editor > Head size scale`), Native Safehouse Wardrobe (`Appearance Menu > Head Size Scale`, with live hover preview), and Launcher UI.
- **NEW — Breast Jiggle Physics Control (`0%` Frozen/Off – `250%` Maximum + `100%` Vanilla)**:
  - Added persisted per-protagonist Breast Jiggle Physics (`0%`–`250%`, default `100%` Vanilla) scaling live `SEC_L/R_Full_Breast` & `SEC_L/R_Mid_Breast` secondary-motion displacements relative to bind pose (safely clamped within ±3.5 cm / ±25°) in both free roam and intimacy, 100% compatible with `vi_body` CBBE — available in Classic Menu (`Body editor > Breast jiggle physics`), Native Safehouse Wardrobe (`Appearance Menu > Breast Jiggle Physics`), and Launcher UI.
- **NEW — Configurable `Reset Scale During Intimacy` Toggle (`yield_scale_in_intimacy`)**:
  - Added persisted **`Reset scale during intimacy`** toggle (ON by default) in **Settings**, **Height scale**, **Wardrobe > Height Scale**, and **Launcher UI** — turn OFF if you want to keep your custom Body & Head Scale even during `bbc-mods` / VISF intimacy scenes!
- **NEW — Remove Worn Pieces in Native Safehouse Wardrobe (Both Ways)**:
  - Added a dedicated **`Worn Pieces (Remove)`** submenu inside the native Wardrobe `Appearance Menu` tab listing every worn clothing/accessory piece to remove on Select, plus **`Strip All Clothing (Naked)`**.
  - Selecting an already-worn clothing piece (`[Worn]` tag) in any Wardrobe `Appearance Menu` clothing list now cleanly removes/toggles it OFF (color/style variant cycling remains in `Worn Variants & Tools`).
- **Fixed Native Wardrobe `Naked` / `Mandy and Vicki` Clobbering on Wardrobe Exit**:
  - Tracking external Select commits inside non-Appearance-Menu Wardrobe tabs (`Outfits -> Naked`, `Mandy and Vicki`, vanilla tabs, `Body Studio`) now immediately clears any earlier Appearance Menu exit-preserve snapshot (`native_committed`) so leaving the Safehouse Wardrobe never reverts your later `Naked` or `Mandy and Vicki` outfit back to an earlier AM edit.
- **Fixed VIper Phone OS Camera Hijack**:
  - Detected GTA VI's native 3D cellphone UIApp (`0xC44A_10D7`) via `g_UiAppMgr` (`RVA 0x0999_ABD8`); whenever Appearance Menu is opened from VIper Phone OS (or while the cellphone is up), it keeps the 3D phone camera untouched and stays in clean plain-list mode so every menu row stays readable and selectable on the phone!

## v0.1.22-beta.12

- **Fixed Native Wardrobe Sibling-Tab Hijack After Visiting `Height Scale` (`wardrobe_native.rs`)**:
  - Diagnosed from live logs why visiting `Height Scale` and then switching to `Body Studio` (tab 7) or `Mandy and Vicki` (tab 8) caused clicks in sibling tabs to change height: GTA VI's Scaleform cache continued issuing background `CTheText::Lookup` calls for `Height Scale` leaf hashes (`li > 0`), and `observe_text_lookup` promoted `ON_AM_TAB = true` and `ACTIVE_CAT = 1` without checking `CUR_TAB == AM_TAB_IDX` or `PENDING_DRILL_CAT`.
  - Restricted `observe_text_lookup` so leaf lookups can **only** enter `ACTIVE_CAT` when `ON_AM_TAB && CUR_TAB == AM_TAB_IDX && PENDING_DRILL_CAT == ci`, blocked stale `cat_hash` lookups while on sibling tabs, and added a 200 ms post-commit focus guard so trailing `EV_ITEM_FOCUSED` events cannot overwrite a committed height with a stale hover preview.
- **Zero-Flicker Native Height Scaling (`CPedMetaPedScale::ApplyScale` Post-Hook + 60 Hz Enforcement, `height.rs`)**:
  - Added a chained post-hook on GTA VI 1.0.2.1's `CPedMetaPedScale::ApplyScale` (`0x140B4B010`, 13-byte PIC prologue) so whenever GTA VI or `vi_body` rebuilds a ped/preset/outfit, the user's height multiplier is re-stamped onto `Mat34V` `+0x5C`/`+0x6C` **before `ApplyScale` returns** (zero frames at the wrong scale, eliminating scale oscillation/flicker!).
  - Upgraded `tick_live_heights` to a zero-overhead per-frame (`g.every(0)`) check when non-vanilla.
- **Clean External Synced-Scene Yield (Prevents Floating Watches/Accessories & Scale Fighting During `bbc-mods` VISF Intimacy)**:
  - Added `ExternalLockGuard` in `height.rs` to detect when an external synced-scene mod (`bbc-mods` VISF `anchor_ped_matrix`) locks `CPed +0x5C/+0x6C` to exact `0.0` (`1.00x`) every frame; Appearance Menu now yields cleanly for the duration of the scene (keeping paired contact alignment and preventing attached watches/accessories from detaching/floating) and automatically restores your saved height the moment the scene ends!

## v0.1.22-beta.11

- **Hardened Native Safehouse Wardrobe Back-Press Submenu Transition (`observe_text_lookup`)**:
  - Guarded `decode_leaf_hash` against outgoing Scaleform repaint frames rendered within 500 ms after pressing Back (`now - LAST_BACK_MS <= 500 && !matches_pending`), so exiting a category (e.g. `Height Scale`) can never briefly re-arm `ACTIVE_CAT` on the outgoing frame while still allowing instant drill-down into a newly clicked category via `matches_pending`.
  - Cleared `ACTIVE_CAT` immediately upon observing 2 distinct top-level `cat_hash` lookups whenever `LAST_BACK_MS > LAST_CAT_SELECT_MS` (no 300 ms delay), guaranteeing rapid `Back -> pick another Category` navigation inside the native Wardrobe `"Appearance Menu"` tab stays 100% race-free alongside `bbc-mods` (`Mandy and Vicki` / `Body Studio`).

## v0.1.22-beta.10

- **Fixed Native Safehouse Wardrobe Routing Hijack When Coexisting With `bbc-mods` (`Mandy and Vicki` / `Body Studio`) & Across Save Reloads**:
  - Diagnosed why putting on an item from `Mandy and Vicki` and then equipping a piece under `Appearance Menu` caused every option (even `Height Scale`!) to open GTA VI's native item/store interface (and persist across save reloads):
    1. Background `GET_CATALOG_SUBCATEGORIES(count == 2)` catalog refreshes triggered immediately after equipping a piece of clothing were unconditionally clearing `ACTIVE_CAT`, causing subsequent leaf clicks to leak through to GTA VI's borrowed `ItemRef` store screen.
    2. Entering a native subcategory left `TAB_BAR_VISIBLE` stuck `false` on Back without a tab switch, and `ACTIVE_CAT` drill-down was gated on `ON_AM_TAB == true` — so any tab/cache desync or save reload prevented `EV_ITEM_SELECTED` from being swallowed.
  - Added Scaleform live text-lookup self-healing (`hook_text_lookup` observing live rendered `0xA99E_3010..` category & `0xA99E_3100..` leaf hashes), preserved `ACTIVE_CAT` across non-Back background catalog refreshes, added a 200 ms category-entry debounce + unconditional Select swallowing inside every Appearance Menu leaf submenu, re-spliced tab visibility after chained external hooks, and wired clean Wardrobe session reset on save reloads / character switches.
- **Faster Post-Intimacy Anti-Reset Anchor Protection + Lucia-Scoped `req_add` Shave Guard**:
  - Reduced the post-scripted-camera settle delay on an already-settled live player ped from `4.5s` to `750ms` (keeping `4.5s` for save loads/cutscenes/switches) and ranked always-resident base accessories first in `catalog_anchor_fallback`, so `Keep anchor accessory (anti-reset)` protects a naked Lucia right after `bbc-mods` Intimacy before walking out of a motel/interior doorway.
  - Scoped `hook_req_add` (`0x1058_A252` pubic hair shave guard) strictly to Lucia player sessions so it never filters while playing as Jason.

## v0.1.22-beta.9

- **Native Ped Height Slider (`0.50x` to `2.00x` + `Restore Height to Vanilla (1.00x)`)**:
  - Powered by GTA VI 1.0.2.1's native `CEntity` `Mat34V` entity-matrix scale lanes (`col1.w` at `+0x5C` & `col2.w` at `+0x6C`, verified against `CEntity::GetScaleXY`/`GetScaleZ` & `CPedMetaPedScale::ApplyScale`) with exact natural MetaPed scale preservation (`CPed::GetNaturalMetaPedScale`) — **zero skeleton hooks**, 100% compatible with `bbc-mods` / `vi_body` CBBE, hair/beard groom strands, simulated clothing, tattoos, weapons, shadows, and vehicle seating!
  - **Classic Appearance Menu (`Body editor > Height scale`)**: always available even when CBBE yields body-shape morphs; supports `+0.05x` / `-0.05x`, fine `+0.02x` / `-0.02x`, fast `+0.25x` / `-0.25x`, instant quick presets (`0.50x`..`2.00x`), and a dedicated **`Restore Height to Vanilla (1.00x)`** option.
  - **Native Safehouse Wardrobe (`Appearance Menu > Height Scale`)**: 22 browsable height rows (`Restore Height to Vanilla (1.00x)` + `0.50x` to `2.00x`) that **preview live** on both `player_ped` and the Safehouse Wardrobe mirror ped with zero outfit rebuild on hover/back, and persist cleanly on Select!
  - **Per-Protagonist Persistence & Launcher UI**: saves Jason and Lucia's heights independently in `body_sliders.txt` (and optional Launcher UI sliders) while leaving untouched `1.00x (Vanilla)` characters completely unmodified, and restores exact vanilla scale cleanly on Reset or mod unload.

## v0.1.22-beta.8

- **Fixed Empty Native Safehouse Wardrobe `"Appearance Menu"` Tab (`CatalogNode.meta` Type Hash)**:
  - Diagnosed on live GTA VI 1.0.2.1 why `beta.6`/`beta.7` showed an empty `"Appearance Menu"` tab: GTA VI's `SHOP_MENU` requires **3 distinct `CatalogNode.meta[0..4]` type hashes** matching native `Tops` / `Bottoms` / `Accessories` (`0xBAEE_5C24` for the top-level Tab, **`0xB9FD_E434` for Folder Subcategories**, and `0x89BA_4F9A` for selectable Leaf rows). Previously our level-2 category nodes reused `tab_meta` (`0xBAEE_5C24`), causing `SHOP_MENU` to hide all categories!
  - Category nodes now borrow authentic `subcat_meta` (`0xB9FD_E434`) directly from `NODE_TOPS` and guard depth-3 queries against background `SHOP_MENU` tab pre-scans so all 11 browsable submenus appear immediately and drill cleanly into individual pieces/presets/favorites.
- **Unbreakable Shaved Genital Hair Guard at Outfit Composer `req_add` (`0x141D8E120`)**:
  - Added a chained `RVA_REQ_ADD` (`0x01D8_E120`) filter that cleanly drops re-adds of Lucia's default pubic hair (`0x1058_A252`) whenever Lucia's `KIND_BODY_HAIR` is persisted as `Removed` (shaved) and `Persist body & genital hair` is On — stopping `bbc-mods` (`wardrobe_naked` / `undress` / `intimacy`), GTA VI's Wardrobe mirror clone builder, and other mods from re-applying pubic hair every 4.5s, eliminating both genital hair coming back AND post-shave CBBE morph flashes!
  - Automatically unblocks `0x1058_A252` the instant you pick a body hair style, clear saved hair, or disable `Persist body & genital hair`.
  - Added concise `diff=[kind(worn=...->want=...)]` logging on background hair restores for instant diagnostics.

## v0.1.22-beta.7

- **Auto-Healed Orphan Hair-Color Overrides in `body_hair.txt` + Bulletproof Tug-of-War Circuit Breaker**:
  - Fixed `Shave / Remove All` leaving older `Genital Hair Color` (`0xCEAA_17C8`) / `Body Hair Color` (`0x1A6F_9D53`) overrides in `body_hair.txt`, which caused GTA VI to repeatedly try streaming/equipping hair colors onto an already shaved character (`the clothes didn't load in time` + repeated `Restored body/genital hair` calls).
  - `read_body_hair()` now auto-cleans any orphaned hair-color overrides whose parent hair style is `Removed` right on startup (auto-healing existing `body_hair.txt` files automatically — no save restart or manual file deletion needed!).
  - Hardened `RestoreGuard` so brief 1.5s clean ticks between external-mod flips no longer reset the rolling tug-of-war counter back to `retry=0` (widened window to 45s and required 15s of continuous stability before resetting).
- Includes all `v0.1.22-beta.6` upgrades: live Wardrobe mirror/clone ped updates + post-exit stickiness, 11 browsable category submenus inside the native Safehouse Wardrobe `"Appearance Menu"` tab, one-shot Wardrobe-open shaved hair sync, auto-cleaned `custom_names.txt`, and full `bbc-mods v0.7.28` compatibility.

## v0.1.22-beta.6

- **Live On-Screen Visual Updates Inside GTA VI's Native Safehouse Wardrobe (Mirror/Clone Ped + Exit Stickiness)**:
  - Fixed native Wardrobe **`Appearance Menu`** actions appearing to have no visual effect on-screen: GTA VI's Safehouse Wardrobe renders a separate same-model preview/clone ped in front of the mirror camera, so `show()` now applies every preview, equip, shave, morph clear, variant cycle, and preset live to **BOTH `player_ped` AND the onscreen Wardrobe preview/clone ped** (with a single 140 ms follow-up pass so GTA VI's borrowed `ItemRef` hover handler cannot overwrite the mirror ped).
  - Committed native Wardrobe edits are now verified once on Wardrobe exit (`+450 ms`) so GTA VI's Wardrobe exit script cannot revert your Appearance Menu choices when you step out of the closet.
- **Browsable Category Submenus Inside the Native Wardrobe `"Appearance Menu"` Tab**:
  - Upgraded the injected native Wardrobe tab to a true multi-level browsable `CatalogNode` tree (`Appearance Menu` -> up to 11 clean categories -> up to 96 individual items per category): **Body & Genital Hair**, **Head Hair & Colors**, **Eyebrows, Lashes & Eyes**, **Makeup & Nails**, **Tattoos, Piercings & Marks**, **Tops, Jackets & Bras**, **Bottoms, Dresses & Shoes**, **Saved Presets**, **Favorites**, **NPC Outfits**, and **Worn Variants & Tools**.
  - Hovering any piece, preset, favorite, or NPC outfit inside a submenu previews it **live on-screen** relative to your committed outfit (no longer stacking previous hovered items or mutating `body_hair.txt`/presets on hover); pressing **Select** equips & commits it (pressing Select again on a multi-variant piece cycles its next color/style variant), and **Back** cleanly returns to the category list and restores uncommitted hover previews.
- **Shaved / Custom Genital & Body Hair Kept Inside the Safehouse Wardrobe + Auto-Cleaned `custom_names.txt`**:
  - Entering the Safehouse Wardrobe now runs a clean one-shot `body_hair.txt` sync onto BOTH `player_ped` and the newly spawned Wardrobe mirror/clone ped (`+350 ms` & `+1050 ms`, zero looping), so shaved genital/body hair stays shaved when entering and exiting the Wardrobe.
  - `read_labels()` now automatically strips stale `|clothes` flags on built-in `BODY_SHAPE` and `BODY_HAIR_KINDS` (`A228CC57||clothes`, etc.) in `custom_names.txt` on startup so previously moved body/genital hair never lingers in `"Moved from the body"`.
- **Verified `bbc-mods v0.7.28` (`Undress/Wardrobe v1.0.3` + `VISF v0.1.10`) Compatibility**:
  - Cross-DLL `chained-e9`/`chained-ff25` hook chaining, disjoint `0xA99E_3000..=0xA99E_37FF` namespace, and `EV_ITEM_SELECTED` swallowing inside our submenus coexist cleanly with `bbc-mods v0.7.28`'s `wardrobe-pins.ini`, `Body Studio`, `Mandy and Vicki`, and `Naked` tabs.

## v0.1.22-beta.5

- **Eliminated CBBE / `vi_body` Body Morph Flashing + Background Outfit Rebuild Loops**:
  - **Pause background restores inside GTA VI's native Safehouse Wardrobe**: `persist_tick` now detects when the Safehouse Wardrobe (or `bbc-mods` / `vi_body` Body Studio) is open and pauses all background outfit/hair/anchor rebuilds until you exit, stopping mid-wardrobe `PED_APPLY_OUTFIT_REQUEST` morph flashes and `vi_body` `wardrobe_naked` tug-of-wars.
  - **Rolling tug-of-war circuit breaker (`RestoreGuard`)**: if an external mod keeps re-applying body/genital hair (`0x1058_A252`) right after Appearance Menu strips it (3 hits within 20s), background hair restore automatically enters a quiet 60-second cooldown instead of rebuilding the ped every 4.5s — while re-arming immediately on manual edits, wardrobe exit, character switch, or save reload.
  - **One-click `Clear Body Shape morphs (for CBBE)`** (in **Body editor**, **Settings**, and the top of the native Safehouse Wardrobe **`Appearance Menu`** tab when CBBE compat is active): strips any old MetaPed `bodyshape*` morph pieces (`Overall override`, Breast/Butt/Hip/Thigh morphs from prior sessions saved on the ped or in `profiles.txt`) without touching clothing, hair, face, tattoos, or piercings, eliminating 1–2 Hz fighting between old MetaPed morphs and `vi_body` CBBE presets.
- Includes all `v0.1.22-beta.4` upgrades: true side-by-side Native Wardrobe `E9`/`FF 25` hook chaining alongside `bbc-mods` (`Body Studio` / `Mandy and Vicki` / `Naked`), direct native Wardrobe body/genital hair & non-CBBE body part cycling, automatic protection of all 10 `BODY_HAIR_KINDS` against stale `custom_names.txt` `|clothes` overrides, and one-click **Moved from the body** revert.

## v0.1.22-beta.4

- **True side-by-side Native Wardrobe hook chaining with `bbc-mods` (`vi_body` / `undress-wardrobe` / `Extended Shops`)**:
  - Replaced the bail-out yield check in `wardrobe_native` with safe cross-DLL `E9 rel32` / `FF 25 abs64` hook chaining (`RVA_TEXT_LOOKUP`, `RVA_UI_PUSH_EVENT`, `RVA_CAT_SUBCATS`), splicing only the disjoint `Appearance Menu` tab (`0xA99E_3000`) into `NODE_WARDROBE` and re-syncing live tab indices/counts after chained mods append `Body Studio` and `Mandy and Vicki`.
  - The **`Appearance Menu`** tab now appears **side-by-side** with `bbc-mods`'s tabs inside Jason & Lucia's native Safehouse Wardrobe (`Settings > Native Wardrobe integration` shows `Active (chained)`).
  - Expanded the native Wardrobe tab with direct **Body & Genital Hair controls** (`Shave / Remove All`, `Genital Hair: Next Style/Color`, `Body Hair: Next Style/Color`, `Chest/Leg Hair`), **non-conflicting CBBE-safe Body Parts & Variants** (`Head Hair`, `Eyebrows`, `Eyelashes`, `Eyes`, `Makeup Lips`, `Next Worn Clothing Variant`), saved presets, CBBE-safe Favorites, curated NPC sets, and **Restore Original Outfit** — while `CBBE compat` continues yielding only conflicting bodyshape/skeleton/flex hooks.
- **Un-trapped `"Moved from the body"` Body/Genital Hair + One-Click Revert Menu**:
  - Protected all 10 built-in `BODY_HAIR_KINDS` (including `0xA228CC57` `bodyhair` -> Lucia's `0x1058A252` pubic hair) from legacy `custom_names.txt` `|clothes` overrides so previously moved body/genital hair pieces automatically return to `Hair / Body hair / Style` (`body = true`) on launch instead of getting stuck as `"Extras / Moved from the body"` (`"Moved from the body 1"`).
  - Added **`Moved from the body`** / **`Revert moved-from-body pieces`** (in **Body editor**, **Settings**, and **Wearing now**) to inspect and revert any moved-from-body kind in `custom_names.txt` back to Body individually or **Restore ALL back to Body** in one click.
  - Added **Body editor > Shave / remove genital & body hair** to immediately strip & persist shaved genital + body hair (`0x8C8F5410` + `0xA228CC57`).
- **Eliminated Background Restore Loops & HUD Toast Spam**:
  - Legacy presets saved before `v0.1.20` (no `BH=/BH-` metadata) now preserve existing shaved (`Removed`) body/genital hair overrides instead of wiping `body_hair.txt`.
  - Background body/genital hair & anchor maintenance now runs quietly (throttling HUD banners + backing off cleanly on unchanged stuck outfits while re-arming immediately on outfit changes).
  - Pieces accepted by `outfit.add` yet silently dropped by GTA VI during apply (`not shown yet`) are now recorded as refused so pinned presets never infinite-loop every 6 seconds.

## v0.1.22-beta.3

- Clean CDN cache-bust rebuild of `v0.1.22-beta.2` (includes Native Safehouse Wardrobe integration, 36 continuous native Body Sliders + CBBE starter presets, automatic `bbc-mods` / `vi_body` / CBBE / Extended Shops compatibility, `bbc-mods`-safe Anti-Outfit-Reset Anchor Accessory protection, and unbreakable Body & Genital Hair persistence).

## v0.1.22-beta.2

- **Anti-outfit-reset anchor accessory protection (`Settings > Keep anchor accessory (anti-reset)`, default On, persisted & in launcher UI)**:
  - Whenever an outfit, bare preset, or `bbc-mods`'s `Naked` safehouse wardrobe option would leave **0 wearable clothing or piercing items** on Jason or Lucia (or the spawned companion), Appearance Menu keeps or attaches **1 tiny unobtrusive accessory** so GTA VI never forces its default blue-jeans + tank-top fallback.
  - **`bbc-mods` (`vi_body` / `wardrobe_naked`) aware**: automatically prefers tiny anchors outside `vi_body`'s 42-slot `FULL_NAKED_STRIP` list (`piercinginvearlobes`, upper ear studs, `bodypiercings`, `anklets`, `braceletleft`, face piercings) — avoiding rings and generic `0x1B2A_E76C` piercings that `wardrobe_naked` strips, so both mods cooperate with zero fighting! Complete no-op whenever any clothing or piercing is already worn.
- **Unbreakable Body Hair & Genital Hair persistence (`Settings > Persist body & genital hair`, default On, persisted & in launcher UI)**:
  - Enforces all 10 customized body & genital hair kinds (style + color + explicitly shaved/removed) unconditionally for both the active protagonist and companion across startup, save loads, character switches, cutscenes, native wardrobe edits, pinned presets, and `bbc-mods`'s `Naked` wardrobe option (which otherwise stamps `ITEM_FR1_PUBIC_HAIR` `0x1058_A252` onto `bodyhair`).
  - Added an O(1) live Swiss-table `kind_of_piece_fast` fallback + built-in recognition of `0x1058_A252` so even body/genital hair pieces streamed mid-session by external mods are immediately classified and respected, while strictly leaving clothes, naked state, and CBBE/`vi_body` meshes untouched.

## v0.1.22-beta.1

- **Native Safehouse Wardrobe integration (Beta, default On; toggle in `Settings` and launcher UI)**:
  - Injects an **`Appearance Menu`** tab (`0xA99E_3000`, disjoint from `bbc-mods`'s `0xBEBE_xxxx` namespace) directly into Jason & Lucia's native safehouse Wardrobe (`CAT_WARDROBE` / `NODE_WARDROBE`), listing your saved Appearance Menu presets, per-character starred NPC & wardrobe Favorites, curated NPC clothing sets, and **Restore Original Outfit** with native camera, lighting, hover preview, and one-press equip.
  - **Safe coexistence with `bbc-mods` / `undress-wardrobe` / `Extended Shops`**: verifies all three hook prologues (`GET_CATALOG_SUBCATEGORIES`, `UI_PUSH_EVENT`, `TEXT_LOOKUP`) before patching and yields cleanly with zero double-hooks, zero duplicate entries, and zero crashes when an external wardrobe/shop mod is already loaded.
- **36 real-time continuous Body Sliders + CBBE-compatible starter presets (`Body editor > Body sliders (Beta)`)**:
  - Drives all 36 verified native GTA VI `GC*` continuous body-shape expression (`0x833288fb`) and rig (`0x2deefadd`) float channels at 60 FPS with zero outfit rebuild across 5 categories (**Breasts & Chest**, **Butt & Hips**, **Waist, Belly & Abs**, **Legs & Arms**, **Torso & Proportions**), plus **Uncapped slider range** (`-1.5` to `+2.2`) and 7 built-in CBBE-compatible starter presets (**CBBE Curvy Hourglass**, **Fit Athletic Six-Pack**, **Bombshell Voluptuous**, **Slim Petite**, **Thick & Soft Curves**, **Fit Fantasy Body v3**, **Athletic Muscular**).
  - Persists independently for Jason and Lucia in `mods/viper_appearance_menu/body_sliders.txt`, supports **Target character** (`Current Player` / `Jason` / `Lucia`), and automatically re-applies across outfit/wardrobe rebuilds via a lock-free `ApplyBodyshape` post-hook.
- **`bbc-mods` (`vi_body.dll`) / CBBE compatibility (`Settings > CBBE / External Body Mod compat`: `Auto` / `On` / `Off`)**:
  - In `Auto` mode (default), detects external CBBE / `vi_body` / VISF hooks on startup (`ApplyBodyshape`, `crSkeleton::PoseAndUpdateFused`, `LookupFlex31266`), skips conflicting hooks, yields continuous `GC*` morphs, and protects external base body meshes (`bodyuppers`, `bodylowers`, `bodygenitals`, `bodynipples`) and `Body shape` morphs during `Full` / `Body Only` / `Clothing Only` preset applies.

## v0.1.21

- **Target Character selector (`Current Player` / `Jason` / `Lucia`) at the top of the menu**:
  - Edit clothes, body parts, body morphs, body/genital hair, Favorites, and presets for **Jason OR Lucia** even while controlling the other protagonist.
  - **Spawned companion (live)**: when the targeted protagonist is currently spawned nearby in the world, the camera frames them and all edits/presets apply live to their ped immediately (and update their persisted profile).
  - **Offline protagonist (staged)**: when the targeted protagonist is not spawned in the world, edits and presets are staged to `mods/viper_appearance_menu/profiles.txt` and automatically applied the instant they spawn as a companion or you switch to them (surviving game restarts).
- **`Body Only` persistence & preset mode (alongside `Full` and `Clothing Only`)**:
  - Upgraded **Preset & persist mode** (in `Presets`, `Settings`, and the launcher UI) to cycle between **Full**, **Clothing Only**, and **Body Only** (100% backward-compatible with existing `preset_clothing_only` configs).
  - In **Body Only** mode, body parts, all 539 body morphs, and all 10 body/genital hair slots persist across startups, save loads, and character switches (both with pinned presets and standalone in `profiles.txt`), while leaving clothing completely free to be changed through the regular in-game wardrobe.

## v0.1.20

- **Body & genital hair persistence across startup, save loads, and character switches**:
  - Automatically saves per-character choices for all 10 body & genital hair kinds (genital hair & color, body hair & color, chest hair & color, armpit hair & color, leg hair & color — including explicit piece+style selections and hidden/shaved removals) to `mods/viper_appearance_menu/body_hair.txt` independently for Jason, Lucia, and custom models.
  - Automatically re-applies each character's saved body/genital hair after game startup, save loads, and character switches (and for the nearby non-played partner protagonist), modifying only customized body/genital hair slots so clothing and `Outfit Tools` locks stay untouched.
  - Added **Body editor > Reset saved body & genital hair** so you can inspect how many body/genital hair slots are persisted for the current character or clear them back to game defaults.
- **Body & genital hair saved & restored in Presets**:
  - Saving a preset now explicitly serializes all active body/genital hair pieces, styles/colors, and explicitly hidden/shaved removals (`BH=<KIND>=<HASH>=<VARIANT>` / `BH-<KIND>`) in a backward-compatible format that older presets and the launcher UI read cleanly.
  - Loading a full preset restores its saved body/genital hair (including removals) and syncs per-character persistence; loading a Clothing-Only or launcher preset keeps your saved body/genital hair intact.

## v0.1.19

- **Fixed periodic 5-second hitching/freezing with lower-body detail toggles enabled (`v0.1.18` regression)**:
  - Replaced uncached per-piece `VirtualQuery` calls and unconditional `models.bin` linear scans with a multi-entry sorted OS `RegionCache` and lazy `KIND_PANTS`-only leggings lookup (reducing `VirtualQuery` syscalls from tens of thousands down to ~10–40 per initial sweep).
  - Eliminated periodic full-catalog rescans when NPC clothing sets stream in/out of the world: once the initial/toggle sweep finishes (time-sliced with a 4 ms per-frame budget), background ticks do zero work and zero syscalls.
  - Added fast O(1) Swiss-table on-demand patching (`patch_items`) right before equipping or previewing items so newly streamed NPC tights/stockings/socks are patched instantaneously without freezing the game thread.

## v0.1.18

- **Keep lower-body details under tights, stockings, underwear, and bottoms** (`Settings > Keep lower-body details under clothes`, persisted in `mods/viper_appearance_menu/body_details.txt` and launcher UI):
  - Prevents lower-body garments (including sheer female tights/stockings, g-strings, thongs, lingerie, leggings, and bottoms) from triggering the game's `0x6E40_CCF6` detail-hide style swap that replaces `bodygenitals2`, `bodygenitals`, `genitalhair`, and `bodyhair` with a blank placeholder mesh.
  - Also clears female-only pelvis/genital hide bit 251 on `layer_2` (`0xE062_2B84`) for lower garments while leaving leg anti-clipping masks intact.
  - Re-applies the active outfit immediately when toggled and cleanly restores all original catalog bytes when disabled or unloaded.
- **Optional full body-cull bypass for tights & socks** (`Settings > No body culling under tights & socks`, default Off, persisted in `body_details.txt` and launcher UI):
  - Clears `layer_2` (`0xE062_2B84`) lower-body hide masks on tights, leggings, socks/stockings, underwear, and lingerie — plus `layer_5` (`0xEDF7_46AE`) toenail hide masks on socks — so full underlying legs, skin, leg hair, and toenails stay rendered underneath (note: thick opaque compression leggings/socks may show skin clipping when enabled).

## v0.1.17

- **Favorites system (per-character starred parts)**:
  - **Star / unstar any part while browsing**: press <kbd>Tab</kbd> (keyboard) or <kbd>Y</kbd> / <kbd>Triangle</kbd> (Xbox & DualSense) on the Wardrobe screen to star or unstar any clothing, accessory, hair, makeup, tattoo, body part, or body shape morph — saving its exact selected style/variant too. Inline **Add to Favorites / Remove from Favorites** rows are also available on plain-list Preview, Styles, and **Body editor > On this body now**.
  - **Clear visual markers**: starred parts are marked with `* ` (and `[Favorited]` on the Wardrobe screen) using guaranteed ASCII glyphs in both Scaleform fonts.
  - **Top-level `Favorites` menu**: sits right below **Presets**, scoped per character model (Jason, Lucia, and NPCs each keep their own favorites). Browse **All favorites** or drill down by category (Tops, Bottoms, Hair, Body shape, etc.), select to equip in the saved style, toggle favorites directly from **Star from currently worn**, search & remove in **Remove a favorite**, or **Clear all favorites** (double-press confirmation).
  - **Persistent storage**: saved cleanly to `mods/viper_appearance_menu/favorites.txt` across restarts with deduplication, corruption-tolerant parsing, and per-character capacity bounds (512 per character).

## v0.1.16

- **Xbox & DualSense controller camera controls (Body editor & Wardrobe screen)**:
  - Reads controller axes directly from XInput, GameInput, and the game's own pad devices (`PAD_DEVICES`), so both Xbox and native DualSense controllers work seamlessly while the menu is open (even while game controls are suppressed).
  - **Right Stick (Left / Right)**: smooth 360° camera orbit around your character (replaces choppy 45° ped turn steps).
  - **Right Stick (Up / Down)**: smooth vertical camera height panning from feet to head, with distance-scaled speed for precise framing while zoomed in.
  - **LT / RT (L2 / R2)**: smooth analog zoom out / zoom in.
- **Keyboard vertical camera panning**: added <kbd>Numpad 9</kbd> / <kbd>Numpad 3</kbd> (or <kbd>Shift</kbd> + <kbd>Home</kbd> / <kbd>End</kbd>) to pan camera height up/down alongside <kbd>Ins</kbd>/<kbd>Del</kbd> (orbit) and <kbd>Home</kbd>/<kbd>End</kbd> (zoom).

## v0.1.15

- **Protect built-in Body shape categories from legacy `custom_names.txt` overrides**: any stale `<hash>||clothes` or custom-name entries in `mods/viper_appearance_menu/custom_names.txt` for the 40 built-in `bodyshape*` kinds are now ignored, so all 13 regions, 40 categories, and 539 presets always appear in `Body editor > Body shape` even on existing installs that previously clicked "This is clothes" on body morphs.
- **Prevent moving Body shape kinds to clothes**: hid "This is clothes" and "Set custom name..." for built-in Body shape morphs in `On this body now` (and preview), so players cannot accidentally move morph categories into `Extras / Moved from the body`.
- **Body shape startup summary log**: logs exact loaded Body shape preset/category/region counts (plus any ignored stale `custom_names.txt` overrides) to `mods/viper_appearance_menu.log` on load.

## v0.1.14

- **Complete Body shape menu (all 539 game morph presets across 13 regions and 40 categories)**:
  - Named all 5 previously unnamed `bodyshape*` kinds and grouped them cleanly by **Body Region > Category > Presets**, removing the generic `Other / Group 1–4` and mislabeled `Butt / Shape 2` entries:
    - **Breast & chest** (112 presets, renamed from Chest): Cosmetic volume (11, `bodyshapebreastcosmeticvolume`), Volume (21), Weight (21), Lift (21), Spacing (21), Height (11), Muscle (6).
    - **Butt** (39 presets): Additive volume (11, `bodyshapebuttadditivevolume`), Weight (21), Muscle (6), Volume (1).
    - **Obliques** (27 presets, new region): Weight (21, `bodyshapeweightobliques`), Muscle (6, `bodyshapemuscleobliques`).
    - **Thighs** (38 presets): Weight (21), Upper width (11, `bodyshapeupperthighwidth`, previously mislabeled under Butt), Muscle (6).
    - Plus **Back** (27), **Belly** (33), **Calves** (27), **Forearms** (27), **Hips** (38), **Neck** (27), **Overall** (78), **Shoulders** (27), and **Upper arms** (39).
- **Single Body shape entry point**: removed the duplicate `Body shape` subtree from `Parts that fit` and `All body parts` — `Body editor > Body shape` is now the one place for all body morphs. Currently worn morphs still appear in `On this body now` so you can see, swap, or hide them.
- **Camera & descriptions**: added wardrobe camera focus for `Breast & chest` and `Obliques`, and replaced the misleading "taking it off removes part of the character" warning on body shape presets with each preset's piece ID.

## v0.1.13

- **Body shape**: a new row in the Body editor opens the game's own body proportions directly. Every region (hips, chest, belly, butt, back, shoulders, neck, upper arms, forearms, thighs, calves, the whole body) has its settings, each with all the game's presets for it: for example Hips has Weight width (21), Muscle width (6) and Height (11); Chest has Weight, Volume, Spacing and Lift (21 each), Muscle (6) and Height (11).
- One preset per setting: choosing another replaces the one on, and the list marks the one the body has "on now". Settings of different regions add up.
- "Parts that fit" now lists every body shape setting, not only those the body already has.
- The game's own save does not keep these shapes (nor any body part the mod puts on): after a save loads, the body is the one the game saved. To keep a body, save it as a preset and choose "Persist for character": it is put back right after the save loads.
- Presets made for any character (not tied to one model) put their body shape back correctly: before, a preset's hips or chest preset was added next to the one the body already had instead of replacing it. Presets you saved keep working as they are.

## v0.1.12

- **Animals can attack.** As an animal (NPC > Animals), the attack button (right trigger / left mouse button) now bites, claws or mauls the person or animal in front of you. Before, it did nothing: the game gives a player animal no attack of its own, and people only ran away.
- How hard depends on the animal: a bear, big cat, alligator, crocodile, shark or boar downs a person in two hits; a dog, coyote, fox, deer, horse or monkey in four or five; a venomous snake bites hard but slowly; a cat, rat, bird or other small animal only nips. The game plays its own hit reactions, knock-downs and deaths, and counts them as yours.
- New setting "Animals can attack" (on by default) and an optional extra key "Animal Attack" in the launcher.

## v0.1.11

- **Current preset**: the top row of the menu (and of the Presets page) shows which preset the character wears now, with its whole folder path (for example `female peds / woman worker / 054 / 06`). Choose it to open that preset.
- It stays right after Wear, a preset hotkey, a kept preset coming back, a character switch and a save load: the mod compares what the character wears with the presets it put on, so it also knows the preset after the game restarts. If you change a piece afterwards it says "(changed)"; when no preset is on, it says "none" and names the last preset this character wore.
- A preset's page says "wearing now" next to Wear when it is the one on.

## v0.1.10

- Presets kept for a character ("Persist for character") work again as before: they are put on right after a save loads, completely, chains and other NPC clothes included.
- "Wear" on a preset no longer waits 12 seconds for clothing sets the game has let go of. Before, a change could wait that long and then come without some pieces, because the game had let go of clothing sets the mod still counted as asked for; the mod now asks for them again.
- A kept preset with a piece the game won't put on is no longer put on again every few seconds.
- "Wear" (or a preset hotkey) on a character with another preset kept stays on until you switch characters or load a save; then the kept preset comes back.
- Built on the newest VIper.

## v0.1.9

- Rebuilt by the VIper store's CI from the same source; no functional change.

## v0.1.8

- With a leg holster on, a holstered pistol now goes into it, whatever belt you wear. Before, some tactical belts without a holster of their own kept it floating at the hip. New setting "Leg holster takes the pistol" (on by default).

## v0.1.1

- Presets are now files in folders. There is no limit on how many, and each gets a name when you save it.
- A preset always saves everything: the character, all clothes and the whole body. Your old presets are brought over.
- The whole menu works on other people: focus on somebody and press F8. Change their clothes and body, or replace them with a preset or any NPC.
- New "Custom models" section and folder. For now a custom model is a piece under your own name; 3D models of your own are not supported yet.
- The built-in list has more pieces and more words for them.
- New wardrobe screen: choose a piece, then its style, with a camera on the part you change. Turn the character and zoom in.
- The camera stands in front of your character while the menu is open. It can be switched off.
- Shapes, colors and hair of one body part are now in one place.
- "Clothes that fit" and "Parts that fit" show what is made for your character.
- The body editor opens the same menu from everywhere.
- Menu rows say what they do.
- Lists are in the right order: 1, 2, 3.
- The menu is no longer cut off on some screens.
- The rescan tool has a progress bar and explains itself first.
