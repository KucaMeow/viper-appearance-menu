<div align="center">

<img src="docs/thumbnail.png" alt="Appearance Menu" width="720">

# Appearance Menu

**Change how your character looks, or become someone else.**<br>
A mod for the [VIper](https://viper-mods.com/) launcher.

[![Version](https://img.shields.io/badge/version-0.1.22--beta.3-1b4f8a)](CHANGELOG.md)
[![VIper](https://img.shields.io/badge/VIper-0.2.20-1b4f8a)](https://viper-mods.com/)
[![License](https://img.shields.io/badge/license-GPL--3.0--or--later-1b4f8a)](LICENSE)

[Features](#features) · [Install](#install) · [Keys](#keys) · [Questions](#questions) · [Build](docs/BUILD.md) · [Changes](CHANGELOG.md)

</div>

## Features

| | |
| --- | --- |
| 👕 **Clothes** | Any clothes and accessories the mod can list, sorted by kind. Search by name, color or ID. Ready-made outfits too. |
| 🧍 **Body editor** | Hair, face, skin, makeup, tattoos, body shape, and continuous sliders. **Body shape** has all 539 game morph presets across 13 regions and 40 categories; **Body sliders (Beta)** drives all 36 continuous native `GC*` morph channels live with CBBE-compatible starter presets and automatic `vi_body` / CBBE compatibility. |
| 🪞 **Wardrobe screen & Native Wardrobe (Beta)** | Pick a piece on a wardrobe screen with a camera, OR browse your saved presets, Favorites, and NPC outfits directly inside Jason & Lucia's native safehouse Wardrobe tab (cooperates safely with `bbc-mods` / Extended Shops). |
| 🎭 **Become someone else** | Play as people and animals, or let the mod pick a random one. As an animal, the attack button bites or mauls whoever is in front of you. |
| ⭐ **Favorites** | Star any clothing, accessory, hair, makeup, tattoo or body morph part with <kbd>Tab</kbd> (KB) or <kbd>Y</kbd>/<kbd>Triangle</kbd> (controller) while browsing, and jump straight to per-character categorized Favorites from the top menu. |
| 💾 **Presets** | Save your whole look under a name: character, clothes and body. Sort presets into folders and bind up to five to keys. |
| 👥 **Dress other people** | Focus on somebody and press <kbd>F8</kbd>: the same menu, for them. Change how they look or replace them. |
| 📁 **Custom models** | Give pieces your own names and sort them in folders. In development on this branch: your own 3D shapes and pictures on worn pieces, see [docs/custom-models](docs/custom-models/README.md). |
| ✏️ **Custom names** | Give a body part or an unnamed group your own name. |
| ⚡ **Nothing to scan** | The list of NPC clothes and body parts is built in. |

## Install

1. Get **Appearance Menu** in the VIper launcher.
2. Start the game with the launcher.
3. Press <kbd>F8</kbd>.

<details>
<summary><b>Install by hand</b></summary>

1. Download `viper_appearance_menu.dll` and `viper_appearance_menu.ui.html` from the [releases](../../releases).
2. Close the game and copy both files to its `mods` folder.
3. Start the game with the launcher and press <kbd>F8</kbd>.

To update, replace both files. Your presets stay.

</details>

<details>
<summary><b>Uninstall</b></summary>

Delete these from the `mods` folder:

- `viper_appearance_menu.dll`
- `viper_appearance_menu.ui.html`
- the `viper_appearance_menu` folder (your presets are in it)

</details>

## Keys

**Menu**

| Key | What it does |
| --- | --- |
| <kbd>F8</kbd> | Open or close the menu |
| <kbd>F8</kbd> while you focus on somebody | Open the menu for them |
| <kbd>↑</kbd> <kbd>↓</kbd> <kbd>Enter</kbd> | Move and choose |
| <kbd>Backspace</kbd> | Go back |
| Letters | Search in a list |

**Wardrobe screen**

| Key | What it does |
| --- | --- |
| <kbd>↑</kbd> <kbd>↓</kbd> | Choose a piece. You wear it at once |
| <kbd>←</kbd> <kbd>→</kbd> | Choose its style |
| <kbd>Enter</kbd> / <kbd>A</kbd> | Keep it |
| <kbd>Tab</kbd> / <kbd>Y</kbd> (<kbd>Triangle</kbd>) | Star or unstar the highlighted part for this character |
| <kbd>Backspace</kbd> / <kbd>B</kbd> | Leave. What you didn't keep goes away |

**Camera**, on both (Xbox, DualSense & Keyboard)

| Input | What it does |
| --- | --- |
| Right stick (left / right) or <kbd>Ins</kbd> <kbd>Del</kbd> | Orbit smoothly around the character |
| Right stick (up / down) or <kbd>Num9</kbd> <kbd>Num3</kbd> (<kbd>Shift</kbd> + <kbd>Home</kbd>/<kbd>End</kbd>) | Move camera up / down (feet to head) |
| <kbd>LT</kbd> / <kbd>RT</kbd> (<kbd>L2</kbd> / <kbd>R2</kbd>) or <kbd>Home</kbd> <kbd>End</kbd> | Zoom out / in |

Keys and options can be changed on the mod's page in the launcher.

## Questions

<details>
<summary><b>I tried something on and nothing changed</b></summary>

Some pieces don't fit every body. Open <b>Clothes that fit</b> or <b>Parts that fit</b> to see fewer of those.

</details>

<details>
<summary><b>Why do some groups and NPCs only have a number?</b></summary>

Not everything has a name in the data. You can give such a group your own name with <b>Set custom name...</b>

</details>

<details>
<summary><b>Why can't I use some body parts?</b></summary>

Naked body parts only work on grown-up characters.

</details>

<details>
<summary><b>How do I get my look back?</b></summary>

Choose <b>Put everything back</b> in the main menu. To stop being an NPC, choose <b>NPC</b>, then <b>Back to my character</b>.

</details>

<details>
<summary><b>I don't want the camera or the wardrobe screen</b></summary>

Switch them off in <b>Settings</b>, or on the mod's page in the launcher. On-screen messages can be switched on there.

</details>

## Build

See [docs/BUILD.md](docs/BUILD.md).

## License

[GPL-3.0-or-later](LICENSE), like VIper itself. The DejaVu fonts have [their own license](licenses/DejaVu-LICENSE).

## Credits

- **KucaMeow** (`@kucameow`, [Discord](https://discord.com/users/353551976073789441), [GitHub](https://github.com/KucaMeow)) — maintainer, custom-models research & upstream repo
- **bobinson** (`@sirbobinson`, [Discord](https://discord.com/users/733819417489702973)) — preset persistence feedback & testing
- **Prince Sora** (`@princesora`, [Discord](https://discord.com/users/160186639761539072)) — body-shape slider feedback
