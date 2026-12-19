# Menu style

Every Appearance Menu page uses one look: the Studio screen that the slider pages
(Body Sliders, Height, Head Size, Jiggle, Scene Alignment, Face Sculptor) introduced.
It is drawn by `screen.gfx` (`screen/Screen.hx`) from a `screen::View` built by
`studio_ui::build_view`.

## Layout (1920x1080 stage, scaled to the window)

| Part | What it shows |
| --- | --- |
| Left glass panel | 680 px wide, dark translucent card; the character stays visible on the right. |
| Title | The page name in capitals (`View::title`). |
| Sub-title | Context, e.g. `Body Scale  ›  Lucia` on slider pages; empty elsewhere. |
| Search field | Only on pages with search: the typed text. |
| Counter | `selected/total`, e.g. `3/12`. |
| Row list | 10 rows visible, scrolling with the selection (`screen::ROWS`). |
| Highlighted row | Filled highlight bar on the selected row. |
| Help line | Footer, left: the selected row's description, wrapped (about 4 lines). |
| Hint bar | Footer, right: the controls for this page. |

## Row kinds

| Row | Drawn as | Encoded (`screen::encode_*`) |
| --- | --- | --- |
| Action / submenu | Label left, value or state right | `label \t detail \t 0` |
| On/off setting (`Row::toggle`, or detail `ON`/`OFF`) | Label left, check box right | `label \t \t on|off` |
| Slider (slider pages) | Label, value text, bar with the vanilla mark | `label \t value \t s \t norm \t zero` |

Labels are cut to 38 characters (28 on slider rows) with an ellipsis.

## Hints

| Page | Hint bar |
| --- | --- |
| Slider pages | `D-Pad Tap: ±1 \| Hold: Scroll \| LT Fine / RT Fast \| LB/RB Zoom \| X Reset \| B Back` |
| Pages with search | `Type to search \| Enter/A Select \| B Back` |
| All other pages | `Enter/A Select \| B Back` |

## Input

Unchanged: the VIper menu still owns navigation (Up/Down/Page, Enter/A, B/Back, typing for
search). A page on the screen is a page the mod draws (`Page::drawn_by_mod`), so the menu
also reports row moves and Left/Right. Only slider pages use Left/Right; other pages ignore it,
as before. The mouse works the same way on every page.

## Which pages

`screen_page(id, group, on_phone)` decides:

- Desktop: every page except the wardrobe shop (`SHOP`), which has its own screen.
- Phone (Phone OS open): only the slider pages and the clothing/body pages, as before. Phone
  OS mirrors the other pages on the handset.
- If the Studio screen is turned off in Settings ("Wardrobe screen") or fails to load, pages
  fall back to VIper's standard menu.

Rows that change on their own (progress, live values) are redrawn on the menu tick.
