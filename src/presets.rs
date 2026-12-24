//! Presets: one file each, in folders the player makes (`presets/<folder>/<name>.txt`).
//!
//! A preset is a whole look: the character, and every piece of clothing and of the body.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use viper::menu::{Input, Menu, Page, Row};
use viper::{Error, Game, Model, Result, ScriptHandle};

use crate::profile::PresetMode;
use crate::{body_hair, custom, format_preset, page, parse_preset, say, Preset, Wardrobe, LEAD_MAN, LEAD_WOMAN, PRESET, PRESET_MOVE};

pub const ROOT: &str = "presets";
/// Where presets were kept before they were files of their own, and what that file becomes.
const OLD: &str = "presets.txt";
const OLD_KEPT: &str = "presets_before_folders.txt";
/// Which preset each hotkey wears.
const KEYS: &str = "preset_keys.txt";
/// Persistent preset per lead character (`[0] = Jason`, `[1] = Lucia`).
const PINS: &str = "preset_pins.txt";
/// Persisted preset application options (e.g. `clothing_only`).
const OPTIONS: &str = "preset_options.txt";
/// How long a player ped must stay continuously alive and settled (out of loading,
/// cutscenes, and autosaves) before auto-presets may fire.
const PIN_SETTLE_MS: u64 = 4_500;
/// Shorter settle window after a temporary scripted camera (e.g. `bbc-mods` Intimacy scene) ends
/// on the SAME already-settled live player ped so anti-reset anchor protection engages before the
/// player walks out of an interior/motel lobby naked.
const CAMERA_SETTLE_MS: u64 = 750;
pub const KEY_COUNT: usize = 5;
/// Keeps a folder without presets.
const FOLDER: &str = "_folder.txt";
const FOLDER_TEXT: &[u8] = b"Keeps this folder.\n";
/// The folder of those made in the launcher.
const LAUNCHER: &str = "From the launcher";
const EXT: &str = ".txt";
const DEEP: usize = 8;
/// Paths in the mod's folder can have 200 bytes.
const LONGEST: usize = 180;

/// Pages of folders: one for each level.
pub const PAGES: u32 = 300;
pub const LEVELS: u32 = 20;

/// What a row of a folder's page does.
#[derive(Clone)]
pub enum To {
    /// "Current preset": opens the preset the character wears (`None`: there is none).
    Current(Option<String>),
    Save,
    NewFolder,
    CyclePresetMode,
    Folder(String),
    Preset(String),
    Rename,
    Delete,
    Nothing,
}

/// Parses `preset_options.txt` into `(stored_mode, last_seen_toml)`.
/// Backward-compatible with legacy `clothing_only=true|false` files.
pub(crate) fn parse_preset_options(text: &str) -> (Option<PresetMode>, Option<Option<PresetMode>>) {
    let mut stored_mode = None;
    let mut legacy_clothing_only = None;
    let mut toml_seen = None;
    let mut legacy_toml_seen = None;
    for line in text.trim_start_matches('\u{FEFF}').lines() {
        let Some((k, v)) = line.trim().split_once('=') else { continue };
        match k.trim() {
            "preset_mode" => {
                stored_mode = PresetMode::parse_key(v);
            }
            "clothing_only" => match v.trim() {
                "true" | "1" | "yes" | "on" => legacy_clothing_only = Some(PresetMode::ClothingOnly),
                "false" | "0" | "no" | "off" => legacy_clothing_only = Some(PresetMode::Full),
                _ => {}
            },
            "toml_mode" => {
                if v.trim().eq_ignore_ascii_case("none") {
                    toml_seen = Some(None);
                } else if let Some(m) = PresetMode::parse_key(v) {
                    toml_seen = Some(Some(m));
                }
            }
            "toml" => match v.trim() {
                "true" | "1" => legacy_toml_seen = Some(Some(PresetMode::ClothingOnly)),
                "false" | "0" => legacy_toml_seen = Some(Some(PresetMode::Full)),
                "none" => legacy_toml_seen = Some(None),
                other => {
                    if let Some(m) = PresetMode::parse_key(other) {
                        legacy_toml_seen = Some(Some(m));
                    }
                }
            },
            _ => {}
        }
    }
    (stored_mode.or(legacy_clothing_only), toml_seen.or(legacy_toml_seen))
}

pub(crate) fn format_preset_options(mode: PresetMode, toml: Option<PresetMode>) -> String {
    let clothing_only = mode == PresetMode::ClothingOnly;
    let toml_str = match toml {
        Some(m) => m.as_key(),
        None => "none",
    };
    format!(
        "preset_mode={}\nclothing_only={clothing_only}\ntoml_mode={toml_str}\n",
        mode.as_key()
    )
}

/// Resolves the effective [`PresetMode`] from startup TOML and `preset_options.txt`.
/// Returns `(effective_mode, should_rewrite_file)`.
pub(crate) fn resolve_preset_mode(toml: Option<PresetMode>, file_text: Option<&str>) -> (PresetMode, bool) {
    let Some(text) = file_text else {
        return (toml.unwrap_or(PresetMode::Full), false);
    };
    let (stored, toml_seen) = parse_preset_options(text);
    if let Some(prev_toml) = toml_seen {
        if prev_toml != toml {
            // The user changed `preset_mode` / `preset_clothing_only` in the launcher TOML since last run.
            return (toml.unwrap_or(PresetMode::Full), true);
        }
    }
    (stored.unwrap_or_else(|| toml.unwrap_or(PresetMode::Full)), false)
}

/// An open folder.
pub struct Level {
    path: String,
    rows: Vec<To>,
}

fn join(path: &str, name: &str) -> String {
    if path.is_empty() { name.to_string() } else { format!("{path}/{name}") }
}

fn full(path: &str) -> String {
    if path.is_empty() { ROOT.to_string() } else { format!("{ROOT}/{path}") }
}

fn last(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |x| x.0)
}

/// A file or folder name from what the player typed.
fn clean(s: &str) -> String {
    let s = custom::folder_name(&crate::clean_name(s));
    s.trim_start_matches(['_', ' ']).to_string()
}

/// The folders and presets right in `path`, without their endings.
fn list(g: &Game<'_>, path: &str) -> (Vec<String>, Vec<String>) {
    let (mut folders, mut presets) = (Vec::new(), Vec::new());
    for e in g.mod_files(&full(path)).unwrap_or_default() {
        if e.is_dir {
            // One that was deleted here leaves an empty folder.
            if !g.mod_files(&full(&join(path, &e.name))).unwrap_or_default().is_empty() {
                folders.push(e.name);
            }
        } else if let Some(n) = e.name.strip_suffix(EXT).filter(|n| !n.starts_with('_')) {
            presets.push(n.to_string());
        }
    }
    folders.sort_by_key(|n| n.to_lowercase());
    presets.sort_by_key(|n| n.to_lowercase());
    (folders, presets)
}

/// Every folder under `path`, and every preset, at any depth.
fn walk(g: &Game<'_>, path: &str, depth: usize, folders: &mut Vec<String>, presets: &mut Vec<String>) {
    let (f, p) = list(g, path);
    presets.extend(p.iter().map(|n| join(path, n)));
    for n in f {
        let at = join(path, &n);
        folders.push(at.clone());
        if depth < DEEP {
            walk(g, &at, depth + 1, folders, presets);
        }
    }
}

/// Returns all saved preset paths (sorted across all folders) for native wardrobe integration.
pub(crate) fn all_preset_paths(g: &Game<'_>) -> Vec<String> {
    let mut folders = Vec::new();
    let mut presets = Vec::new();
    walk(g, "", 0, &mut folders, &mut presets);
    presets
}

fn file(path: &str) -> String {
    format!("{}{EXT}", full(path))
}

fn taken(g: &Game<'_>, path: &str) -> bool {
    let (f, p) = list(g, parent(path));
    let n = last(path).to_lowercase();
    f.iter().chain(&p).any(|x| x.to_lowercase() == n)
}

fn read(g: &Game<'_>, path: &str) -> Option<Preset> {
    let text = g.read_mod_text(&file(path)).ok()?;
    let mut p = text.trim_start_matches('\u{FEFF}').lines().find_map(|l| parse_preset(l, false))?;
    p.name = last(path).to_string();
    Some(p)
}

fn write(g: &Game<'_>, path: &str, p: &Preset) -> Result<()> {
    g.write_mod_file(&file(path), (format_preset(p) + "\n").as_bytes())
}

/// The first of `name`, `name 2`, `name 3` that is free in `folder`.
fn free(g: &Game<'_>, folder: &str, name: &str) -> String {
    let mut at = join(folder, name);
    let mut n = 1;
    while taken(g, &at) {
        n += 1;
        at = join(folder, &format!("{name} {n}"));
    }
    at
}

/// Makes files of the presets an older version kept in one file.
fn bring_over(g: &Game<'_>) {
    let Ok(text) = g.read_mod_text(OLD) else { return };
    for p in text.lines().filter_map(|l| parse_preset(l, false)) {
        let name = clean(&p.name);
        let name = if name.is_empty() || reserved(&name) { String::from("Outfit") } else { name };
        if let Err(e) = write(g, &free(g, "", &name), &p) {
            viper::log!("presets: can't bring over {}: {e}", p.name);
            return;
        }
    }
    if g.write_mod_file(OLD_KEPT, text.as_bytes()).is_ok() {
        let _ = g.delete_mod_file(OLD);
    }
}

impl Wardrobe {
    pub fn read_presets(&mut self, g: &Game<'_>) {
        if core::mem::replace(&mut self.presets_read, true) {
            return;
        }
        bring_over(g);
        let keys = g.read_mod_text(KEYS).unwrap_or_default();
        self.preset_keys = keys.trim_start_matches('\u{FEFF}').lines().map(|l| l.trim().to_string()).collect();
        self.preset_keys.resize(KEY_COUNT, String::new());
        let pins = g.read_mod_text(PINS).unwrap_or_default();
        let mut pl = pins.trim_start_matches('\u{FEFF}').lines().map(|l| l.trim().to_string());
        self.preset_pins[0] = pl.next().unwrap_or_default();
        self.preset_pins[1] = pl.next().unwrap_or_default();
        let opts = g.read_mod_text(OPTIONS).ok();
        let (effective, rewrite) = resolve_preset_mode(self.preset_mode_toml, opts.as_deref());
        self.preset_mode = effective;
        if rewrite {
            self.write_preset_options(g);
        }
    }

    pub fn write_preset_options(&self, g: &Game<'_>) {
        let body = format_preset_options(self.preset_mode, self.preset_mode_toml);
        let _ = g.write_mod_file(OPTIONS, body.as_bytes());
    }

    pub fn cycle_preset_mode(&mut self, g: &Game<'_>) {
        self.set_preset_mode(g, self.preset_mode.next());
    }

    pub fn set_preset_mode(&mut self, g: &Game<'_>, mode: PresetMode) {
        self.preset_mode = mode;
        self.write_preset_options(g);
        self.last_pin_apply = 0;
        match mode {
            PresetMode::Full => say(g, "Preset & persist mode: Full (clothes + body + morphs + hair)"),
            PresetMode::ClothingOnly => say(g, "Preset & persist mode: Clothing Only (keeping hair/skin/body/tattoos)"),
            PresetMode::BodyOnly => {
                // Immediately snapshot the current character's body/morphs/hair if live so Body Only
                // persistence works right away even without pinning a preset.
                self.snapshot_current_body_if_lead(g);
                say(g, "Preset & persist mode: Body Only (persisting body/morphs/body hair; clothes free for wardrobe)");
            }
            PresetMode::Off => {
                say(g, "Preset & persist mode: Off (nothing is put back automatically; Wear loads the whole preset)")
            }
        }
        // Off drops a pinned custom-model redirect now; the other modes put it back.
        self.sync_pin_redirects(g);
    }

    fn write_keys(&self, g: &Game<'_>) {
        let _ = g.write_mod_file(KEYS, (self.preset_keys.join("\n") + "\n").as_bytes());
    }

    fn write_pins(&self, g: &Game<'_>) {
        let body = format!("{}\n{}\n", self.preset_pins[0], self.preset_pins[1]);
        let _ = g.write_mod_file(PINS, body.as_bytes());
    }

    /// Hotkeys and character pins follow a preset or a folder that moved (`None`: deleted).
    fn follow(&mut self, g: &Game<'_>, from: &str, to: Option<&str>) {
        self.applied_follow(g, from, to);
        let mut changed_keys = false;
        for k in &mut self.preset_keys {
            let rest = if k == from { Some("") } else { k.strip_prefix(from).filter(|r| r.starts_with('/')) };
            let Some(new) = rest.map(|r| to.map_or(String::new(), |t| format!("{t}{r}"))) else { continue };
            *k = new;
            changed_keys = true;
        }
        if changed_keys {
            self.write_keys(g);
        }
        let mut changed_pins = false;
        for p in &mut self.preset_pins {
            let rest = if p == from { Some("") } else { p.strip_prefix(from).filter(|r| r.starts_with('/')) };
            let Some(new) = rest.map(|r| to.map_or(String::new(), |t| format!("{t}{r}"))) else { continue };
            *p = new;
            changed_pins = true;
        }
        if changed_pins {
            self.write_pins(g);
            self.sync_pin_redirects(g);
        }
    }

    /// Installs or clears the archetype-map redirect for lead slot `0` (Jason) or `1` (Lucia).
    /// When redirected to `target`, the game engine natively spawns that protagonist with
    /// `target`'s 3D model on save loads, character switches, showers, and respawns — keeping
    /// full protagonist identity (switch wheel, car trunk, garages, weapons, no duplicate ped).
    pub fn set_lead_redirect(&mut self, g: &Game<'_>, slot: usize, target: Option<Model>) {
        let lead = if slot == 0 { LEAD_MAN } else { LEAD_WOMAN };
        let want = target.filter(|&t| t != lead);
        if self.lead_redirects[slot] == want {
            if let Some(t) = want {
                if !g.is_model_redirected(lead) {
                    let _ = g.request_model(t);
                    let _ = g.redirect_model(lead, t);
                }
            }
            return;
        }
        if self.lead_redirects[slot].is_some() || g.is_model_redirected(lead) {
            let _ = g.restore_model(lead);
            self.lead_redirects[slot] = None;
        }
        if let Some(t) = want {
            let _ = g.request_model(t);
            match g.redirect_model(lead, t) {
                Ok(()) => {
                    self.lead_redirects[slot] = Some(t);
                    viper::log!(
                        "appearance: native model redirect {} -> {:016X}",
                        if slot == 0 { "Jason" } else { "Lucia" },
                        t.hash()
                    );
                }
                Err(e) => {
                    viper::log!(
                        "appearance: redirect {} -> {:016X} failed: {e}",
                        if slot == 0 { "Jason" } else { "Lucia" },
                        t.hash()
                    );
                }
            }
        }
    }

    /// Undoes any archetype-map redirects installed by this mod for Jason or Lucia.
    /// Returns `true` if at least one redirect was active.
    pub fn clear_lead_redirects(&mut self, g: &Game<'_>) -> bool {
        let mut cleared = false;
        for slot in 0..2 {
            let lead = if slot == 0 { LEAD_MAN } else { LEAD_WOMAN };
            self.npc_redirects[slot] = None;
            if self.lead_redirects[slot].take().is_some() || g.is_model_redirected(lead) {
                let _ = g.restore_model(lead);
                cleared = true;
            }
        }
        cleared
    }

    /// Ensures `ARCHETYPE_MAP` redirects match any custom-model presets pinned to Jason or Lucia,
    /// and keeps the NPC each of them became.
    pub fn sync_pin_redirects(&mut self, g: &Game<'_>) {
        if self.redirects_suppressed {
            return;
        }
        let mut pins = [None, None];
        for (slot, pin) in pins.iter_mut().enumerate() {
            let lead = if slot == 0 { LEAD_MAN } else { LEAD_WOMAN };
            let path = self.preset_pins[slot].clone();
            // Off: a pinned custom-model preset is not put on automatically either.
            if !path.is_empty() && self.preset_mode.auto_apply() {
                *pin = self
                    .preset(g, &path)
                    .and_then(|p| (p.model != 0 && p.model != lead.hash()).then_some(Model::from_hash(p.model)));
            }
        }
        for (slot, want) in redirect_wants(pins, self.npc_redirects).into_iter().enumerate() {
            self.set_lead_redirect(g, slot, want);
        }
    }

    /// Maps the current player model back to protagonist slot `0` (Jason) or `1` (Lucia),
    /// including when that protagonist was spawned natively through an active archetype redirect.
    ///
    /// A ped that wears an NPC the protagonist became (NPC page) does not count: Jason's and
    /// Lucia's pins, profiles and saved body are not put on an NPC's body. Only their favorites
    /// follow them there ([`Wardrobe::fav_lead_slot`]).
    pub fn active_lead_slot(&self, model: Model) -> Option<usize> {
        lead_slot_of(model, self.lead_body_redirects(), self.last_lead_slot)
    }

    /// Like [`Wardrobe::active_lead_slot`], also through an NPC the protagonist became: whose
    /// favorites these are.
    pub fn fav_lead_slot(&self, model: Model) -> Option<usize> {
        lead_slot_of(model, self.lead_redirects, self.last_lead_slot)
    }

    /// The redirects that are still Jason's or Lucia's own body (custom-model presets), without
    /// the NPCs they became.
    pub fn lead_body_redirects(&self) -> [Option<Model>; 2] {
        npc_free(self.lead_redirects, self.npc_redirects)
    }

    pub(crate) fn preset(&self, g: &Game<'_>, path: &str) -> Option<Preset> {
        let mut p = match path.strip_prefix(LAUNCHER).and_then(|p| p.strip_prefix('/')) {
            Some(n) => self.presets.iter().find(|p| p.name == n).cloned(),
            None => read(g, path),
        }?;
        p.path = path.to_string();
        Some(p)
    }

    /// The "Current preset" row on the top of the Presets page.
    fn current_row(&mut self, g: &Game<'_>) -> (Row, To) {
        let (detail, what, path) = self.status_text(g);
        (Row::submenu("Current preset").detail(detail).description(what), To::Current(path))
    }

    /// Opens the preset `at` (with its folder's page under it).
    pub(crate) fn open_preset(&mut self, g: &Game<'_>, menu: &mut Menu, at: &str) {
        if self.preset(g, at).is_none() {
            say(g, "This preset is gone (moved or deleted outside the menu)");
            return;
        }
        let folder = if at.starts_with(LAUNCHER) { LAUNCHER } else { parent(at) };
        let p = self.folder_page(g, folder, 0);
        menu.push(p);
        self.preset_open = at.to_string();
        if let Some(p) = self.preset_page(g) {
            menu.push(p);
        }
    }

    fn pin_label(&self, path: &str) -> &'static str {
        match (self.preset_pins[0] == path, self.preset_pins[1] == path) {
            (true, true) => "Jason + Lucia",
            (true, false) => "Jason",
            (false, true) => "Lucia",
            (false, false) => "off",
        }
    }

    fn preset_row(&self, path: &str, label: &str) -> Row {
        let mut parts: Vec<String> = Vec::new();
        if let Some(i) = self.preset_keys.iter().position(|k| k == path) {
            parts.push(format!("key {}", i + 1));
        }
        let pin = self.pin_label(path);
        if pin != "off" {
            parts.push(format!("persist: {pin}"));
        }
        Row::submenu(label)
            .detail(parts.join(", "))
            .description("Opens this preset: wear, persist across switches/loads, hotkey, rename, move or delete it.")
    }

    fn folder_rows(&self, g: &Game<'_>, path: &str, find: &str) -> (Vec<Row>, Vec<To>) {
        let mut out: Vec<(Row, To)> = Vec::new();
        let launcher = path == LAUNCHER;
        let find = find.trim().to_lowercase();
        if !find.is_empty() {
            let (mut f, mut all) = (Vec::new(), Vec::new());
            if !launcher {
                walk(g, path, 0, &mut f, &mut all);
            }
            if path.is_empty() || launcher {
                all.extend(self.presets.iter().map(|p| join(LAUNCHER, &p.name)));
            }
            for p in all.into_iter().filter(|p| last(p).to_lowercase().contains(&find)) {
                let label = if parent(&p) == path { last(&p).to_string() } else { p.replace('/', " / ") };
                out.push((self.preset_row(&p, &label), To::Preset(p)));
            }
            return out.into_iter().unzip();
        }
        let own = !launcher;
        if own {
            let what = "Asks for a name, then saves everything: the character, all clothes, and the whole body.";
            out.push((Row::action("Save current look here...").description(what), To::Save));
            out.push((Row::action("New folder...").description("Asks for a name, then makes a folder here."), To::NewFolder));
            if path.is_empty() {
                out.push((
                    Row::action("Preset & persist mode")
                        .detail(self.preset_mode.label())
                        .description(
                            "Cycles Full / Clothing Only / Body Only / Off. Full: loads & persists everything. Clothing Only: clothes/accessories only (keeps hair/skin/body/tattoos). Body Only: persists body parts, morphs & body/genital hair while leaving clothes free for the regular wardrobe. Off: nothing is put back automatically (pinned presets, Body Only profile, body hair, anchor, fallback outfit); Wear still loads the whole preset.",
                        ),
                    To::CyclePresetMode,
                ));
            }
        }
        let (folders, presets) =
            if launcher { (Vec::new(), self.presets.iter().map(|p| p.name.clone()).collect()) } else { list(g, path) };
        let nothing = folders.is_empty() && presets.is_empty() && (launcher || self.presets.is_empty());
        for n in folders {
            let at = join(path, &n);
            let (f, p) = list(g, &at);
            let row = Row::submenu(n).detail(format!("folder, {}", f.len() + p.len())).description("A folder of presets.");
            out.push((row, To::Folder(at)));
        }
        if path.is_empty() && !self.presets.is_empty() {
            let row = Row::submenu(LAUNCHER).detail(format!("folder, {}", self.presets.len()));
            out.push((row.description("Presets made in the launcher. They change only the clothes."), To::Folder(LAUNCHER.into())));
        }
        for n in presets {
            let at = join(path, &n);
            out.push((self.preset_row(&at, &n), To::Preset(at)));
        }
        if own && !path.is_empty() {
            out.push((Row::action("Rename this folder...").description("Closes the menu and asks for a new name."), To::Rename));
            out.push((Row::action("Delete this folder").description("Deletes the folder and every preset in it. Asks once more."), To::Delete));
        }
        if nothing && !own {
            out.push((Row::action("No presets here").description("Save a look first: open the menu and choose Presets."), To::Nothing));
        }
        out.into_iter().unzip()
    }

    /// The page of a folder.
    pub fn folder_page(&mut self, g: &Game<'_>, path: &str, level: usize) -> Page {
        let (mut rows, mut to) = self.folder_rows(g, path, "");
        if path.is_empty() {
            let (r, t) = self.current_row(g);
            rows.insert(0, r);
            to.insert(0, t);
        }
        self.levels.truncate(level);
        self.levels.push(Level { path: path.to_string(), rows: to });
        self.delete_asked = false;
        let name = if path.is_empty() { "Presets" } else { last(path) };
        page(PAGES + level as u32, name, rows).with_search()
    }

    /// Fills the open folder's page again: what was searched for, or all of it.
    pub fn folder_search(&mut self, g: &Game<'_>, menu: &mut Menu, level: usize, text: &str) {
        self.levels.truncate(level + 1);
        let Some(path) = self.levels.get(level).map(|l| l.path.clone()) else { return };
        let (mut rows, mut to) = self.folder_rows(g, &path, text);
        if path.is_empty() && text.trim().is_empty() {
            let (r, t) = self.current_row(g);
            rows.insert(0, r);
            to.insert(0, t);
        }
        self.levels[level].rows = to;
        self.delete_asked = false;
        if let Some(p) = menu.page_mut() {
            if text.is_empty() {
                p.search = Some(String::new());
            }
            p.set_rows(rows);
        }
    }

    pub fn folder_event(&mut self, g: &Game<'_>, menu: &mut Menu, level: usize, row: usize) -> Result<()> {
        // Pages above this one were left.
        self.levels.truncate(level + 1);
        let Some(l) = self.levels.get(level) else { return Ok(()) };
        let (path, to) = (l.path.clone(), l.rows.get(row).cloned().unwrap_or(To::Nothing));
        let asked = core::mem::take(&mut self.delete_asked);
        match to {
            To::Current(Some(at)) => {
                self.preset_open = at;
                match self.preset_page(g) {
                    Some(p) => menu.push(p),
                    None => say(g, "This preset is gone (moved or deleted outside the menu)"),
                }
            }
            To::Current(None) => {}
            To::Folder(_) if level + 1 >= LEVELS as usize => say(g, "Folders can't go deeper"),
            To::Folder(at) => {
                let p = self.folder_page(g, &at, level + 1);
                menu.push(p);
            }
            To::Preset(at) => {
                self.preset_open = at;
                match self.preset_page(g) {
                    Some(p) => menu.push(p),
                    None => say(g, "This preset can't be read"),
                }
            }
            To::Save => {
                menu.close();
                self.ask_save(g, path)?;
            }
            To::NewFolder => {
                menu.close();
                self.ask_folder(g, path)?;
            }
            To::CyclePresetMode => {
                self.cycle_preset_mode(g);
                self.folder_search(g, menu, level, "");
            }
            To::Rename => {
                menu.close();
                self.ask_rename_folder(g, path)?;
            }
            To::Delete if !asked => {
                self.delete_asked = true;
                let (mut f, mut p) = (Vec::new(), Vec::new());
                walk(g, &path, 0, &mut f, &mut p);
                if let Some(r) = menu.page_mut().and_then(|p| p.rows.get_mut(row)) {
                    r.label = format!("Delete {} presets: press Enter again", p.len());
                }
            }
            To::Delete => {
                let (mut f, mut p) = (alloc::vec![path.clone()], Vec::new());
                walk(g, &path, 0, &mut f, &mut p);
                for p in &p {
                    let _ = g.delete_mod_file(&file(p));
                }
                for f in &f {
                    let _ = g.delete_mod_file(&full(&join(f, FOLDER)));
                }
                self.follow(g, &path, None);
                say(g, &format!("Folder deleted: {}", last(&path)));
                if level == 0 {
                    // Opened here after typing a name: there is no page behind.
                    menu.close();
                } else {
                    menu.input(Input::Back);
                    self.folder_search(g, menu, level - 1, "");
                }
            }
            To::Nothing => {}
        }
        Ok(())
    }

    pub fn folder_toggle(&mut self, _g: &Game<'_>, _menu: &mut Menu, _level: usize, _row: usize, _on: bool) -> Result<()> {
        Ok(())
    }

    /// Opens the menu at a folder, for the same character, after a name was typed.
    fn back_to(&mut self, g: &Game<'_>, path: &str, other: Option<ScriptHandle>) {
        self.reopen = Some((path.to_string(), other));
        g.open_menu();
    }

    fn ask_save(&mut self, g: &Game<'_>, folder: String) -> Result<()> {
        let suggested = last(&free(g, &folder, "Outfit")).to_string();
        let this = self.this.clone();
        let other = self.other;
        g.ask_text(&crate::lang::tr_latin("Preset name"), &suggested, move |g, answer| {
            let Some(this) = this.upgrade() else { return Ok(()) };
            let mut w = this.borrow_mut();
            let mut done = Ok(());
            if let Some(text) = answer {
                let name = clean(&text);
                let at = join(&folder, &name);
                match refuse(g, &at, &name) {
                    Some(why) => say(g, why),
                    None => {
                        let now = core::mem::replace(&mut w.other, other);
                        done = w.save_to(g, &at);
                        w.other = now;
                    }
                }
            }
            w.back_to(g, &folder, other);
            done
        })
    }

    /// Saves everything the targeted character looks like now (live or staged offline), including
    /// explicit body & genital hair state.
    fn save_to(&mut self, g: &Game<'_>, path: &str) -> Result<()> {
        let _ = self.load(g);
        self.read_body_hair(g);
        self.read_profiles(g);
        let model = self.target_model(g).hash();
        let (who_opt, mut items) = if self.offline_slot.is_some() {
            let items = self.target_items(g)?;
            if items.is_empty() {
                say(g, "No look recorded for this offline character yet");
                return Ok(());
            }
            (None, items)
        } else {
            let (who, items) = self.current(g)?;
            (Some(who), items)
        };
        let (bh, extra) = body_hair::snapshot_for_preset(&items, self.body_hair.get(model), |h| self.piece_kind_of(h));
        for it in extra {
            if !items.iter().any(|existing| existing.hash == it.hash) {
                items.push(it);
            }
        }
        let bh_count = bh.len();
        let name = last(path).to_string();
        write(
            g,
            path,
            &Preset { name, model, items: items.clone(), body_hair: bh, launcher: false, npc: true, path: String::new() },
        )?;
        // The character wears it now (if live).
        if let Some(who) = who_opt {
            self.note_applied(g, who, path, &items);
        }
        if bh_count > 0 {
            viper::log!("appearance: saved preset '{}' with {bh_count} body/genital hair slot(s)", last(path));
        }
        say(g, &format!("Preset saved: {}", last(path)));
        Ok(())
    }

    fn ask_folder(&mut self, g: &Game<'_>, folder: String) -> Result<()> {
        let suggested = last(&free(g, &folder, "Folder")).to_string();
        let this = self.this.clone();
        let other = self.other;
        g.ask_text(&crate::lang::tr_latin("Folder name"), &suggested, move |g, answer| {
            let Some(this) = this.upgrade() else { return Ok(()) };
            let mut open = folder.clone();
            let mut done = Ok(());
            if let Some(text) = answer {
                let name = clean(&text);
                let at = join(&folder, &name);
                match refuse(g, &at, &name) {
                    Some(why) => say(g, why),
                    None => {
                        done = g.write_mod_file(&full(&join(&at, FOLDER)), FOLDER_TEXT);
                        if done.is_ok() {
                            open = at;
                        }
                    }
                }
            }
            this.borrow_mut().back_to(g, &open, other);
            done
        })
    }

    fn ask_rename_folder(&mut self, g: &Game<'_>, path: String) -> Result<()> {
        let this = self.this.clone();
        let was = last(&path).to_string();
        let other = self.other;
        g.ask_text(&crate::lang::tr_latin("Folder name"), &was, move |g, answer| {
            let Some(this) = this.upgrade() else { return Ok(()) };
            let mut w = this.borrow_mut();
            let mut open = path.clone();
            let mut done = Ok(());
            if let Some(text) = answer {
                let name = clean(&text);
                let at = join(parent(&path), &name);
                match refuse(g, &at, &name) {
                    Some(why) => say(g, why),
                    None => {
                        done = move_folder(g, &path, &at);
                        if done.is_ok() {
                            w.follow(g, &path, Some(&at));
                            open = at;
                        }
                    }
                }
            }
            w.back_to(g, &open, other);
            done
        })
    }

    fn preset_page(&mut self, g: &Game<'_>) -> Option<Page> {
        let wearing = matches!(self.preset_status(g), crate::current::Status::On(ref c) if *c == self.preset_open);
        let at = &self.preset_open;
        let p = self.preset(g, at)?;
        let wear = if p.launcher {
            "Puts these clothes on. Made in the launcher; change or delete it there."
        } else {
            match self.preset_mode {
                PresetMode::Full => "Loads everything: the character, all clothes and the whole body.",
                PresetMode::Off => {
                    "Loads everything: the character, all clothes and the whole body. Preset & persist mode is Off, so nothing puts it back automatically later."
                }
                PresetMode::ClothingOnly => {
                    "Clothing Only mode: puts on clothes/accessories while keeping current hair, skin, face, body, morphs, and tattoos."
                }
                PresetMode::BodyOnly => {
                    "Body Only mode: applies body parts, morphs, and body/genital hair while keeping current wardrobe clothes untouched."
                }
            }
        };
        let key = self.preset_keys.iter().position(|k| k == at).map_or(String::from("none"), |i| format!("Wear Preset {}", i + 1));
        let pin = self.pin_label(at);
        let mut rows = alloc::vec![
            Row::action("Wear")
                .detail(if wearing { format!("{} pieces, wearing now", p.items.len()) } else { format!("{} pieces", p.items.len()) })
                .description(wear),
            Row::action("Hotkey").detail(key).description("Choose to go through the five preset hotkeys. The keys themselves are set in the launcher."),
            Row::action("Persist for character").detail(pin).description("Auto-reapplies this preset for Jason or Lucia across character switches, save loads, and forced outfit changes."),
        ];
        if !p.launcher {
            rows.push(Row::action("Replace with the look now").description("Keeps the name, but saves how this character looks now in it. The old look is lost."));
            rows.push(Row::action("Rename...").description("Closes the menu and asks for a new name."));
            rows.push(Row::submenu("Move to a folder").description("Puts this preset in another folder."));
            rows.push(Row::action("Delete").description("Asks once more. A deleted preset can't be brought back."));
        }
        Some(page(PRESET, last(at), rows))
    }

    pub fn preset_event(&mut self, g: &Game<'_>, menu: &mut Menu, row: usize) -> Result<()> {
        let at = self.preset_open.clone();
        let asked = core::mem::take(&mut self.delete_asked);
        match row {
            0 => {
                let p = self.preset(g, &at).ok_or(Error::NotFound)?;
                self.wear(g, p)?;
            }
            1 => {
                let now = self.preset_keys.iter().position(|k| *k == at);
                if let Some(i) = now {
                    self.preset_keys[i].clear();
                }
                let next = now.map_or(0, |i| i + 1);
                if let Some(k) = self.preset_keys.get_mut(next) {
                    *k = at;
                }
                self.write_keys(g);
                let rows = self.preset_page(g).map(|p| p.rows).unwrap_or_default();
                if let Some(p) = menu.page_mut() {
                    p.set_rows(rows);
                }
            }
            2 => {
                // Cycle persistence: if preset is specific to Jason or Lucia, toggle that character;
                // otherwise cycle off -> Jason -> Lucia -> off.
                let p_model = self.preset(g, &at).map_or(0, |p| p.model);
                if p_model == LEAD_MAN.hash() {
                    if self.preset_pins[0] == at {
                        self.preset_pins[0].clear();
                    } else {
                        self.preset_pins[0] = at.clone();
                    }
                } else if p_model == LEAD_WOMAN.hash() {
                    if self.preset_pins[1] == at {
                        self.preset_pins[1].clear();
                    } else {
                        self.preset_pins[1] = at.clone();
                    }
                } else {
                    match (self.preset_pins[0] == at, self.preset_pins[1] == at) {
                        (false, false) => self.preset_pins[0] = at.clone(),
                        (true, false) => {
                            self.preset_pins[0].clear();
                            self.preset_pins[1] = at.clone();
                        }
                        _ => {
                            self.preset_pins[0].clear();
                            self.preset_pins[1].clear();
                        }
                    }
                }
                self.write_pins(g);
                self.redirects_suppressed = false;
                self.sync_pin_redirects(g);
                self.pin_swapped_from = None;
                self.pin_paused_for = [None, None];
                self.last_pin_apply = 0;
                let pin = self.pin_label(&at);
                let is_custom = p_model != 0 && p_model != LEAD_MAN.hash() && p_model != LEAD_WOMAN.hash();
                if is_custom && pin != "off" {
                    say(g, &format!("Preset persistence ({}): {pin} (native redirect active)", last(&at)));
                } else {
                    say(g, &format!("Preset persistence ({}): {pin}", last(&at)));
                }
                let rows = self.preset_page(g).map(|p| p.rows).unwrap_or_default();
                if let Some(p) = menu.page_mut() {
                    p.set_rows(rows);
                }
            }
            3 => self.save_to(g, &at)?,
            4 => {
                menu.close();
                let this = self.this.clone();
                let was = last(&at).to_string();
                let other = self.other;
                g.ask_text(&crate::lang::tr_latin("Preset name"), &was, move |g, answer| {
                    let Some(this) = this.upgrade() else { return Ok(()) };
                    let mut w = this.borrow_mut();
                    let mut done = Ok(());
                    if let Some(text) = answer {
                        let name = clean(&text);
                        let to = join(parent(&at), &name);
                        match refuse(g, &to, &name) {
                            Some(why) => say(g, why),
                            None => done = w.move_preset(g, &at, &to),
                        }
                    }
                    w.back_to(g, parent(&at), other);
                    done
                })?;
            }
            5 => {
                let mut f = alloc::vec![String::new()];
                walk(g, "", 0, &mut f, &mut Vec::new());
                f.retain(|f| f != parent(&at));
                let label = |f: &String| if f.is_empty() { String::from("No folder") } else { f.replace('/', " / ") };
                let mut rows: Vec<Row> = f.iter().map(|f| Row::action(label(f)).description("Moves the preset here.")).collect();
                if rows.is_empty() {
                    rows.push(Row::action("No other folders").description("Make one first: New folder."));
                }
                self.move_to = f;
                menu.push(page(PRESET_MOVE, "Move to", rows));
            }
            _ if !asked => {
                self.delete_asked = true;
                if let Some(r) = menu.page_mut().and_then(|p| p.rows.get_mut(row)) {
                    r.label = "Delete: press Enter again".into();
                }
            }
            _ => {
                g.delete_mod_file(&file(&at))?;
                self.follow(g, &at, None);
                say(g, &format!("Preset deleted: {}", last(&at)));
                menu.input(Input::Back);
                let level = self.levels.len().saturating_sub(1);
                self.folder_search(g, menu, level, "");
            }
        }
        Ok(())
    }

    pub fn move_event(&mut self, g: &Game<'_>, menu: &mut Menu, row: usize) -> Result<()> {
        let Some(folder) = self.move_to.get(row).cloned() else { return Ok(()) };
        let at = self.preset_open.clone();
        let to = free(g, &folder, last(&at));
        if file(&to).len() > LONGEST {
            say(g, "The names are too long");
            return Ok(());
        }
        self.move_preset(g, &at, &to)?;
        say(g, "Preset moved");
        // Back past the preset's own page, which is in another place now.
        menu.input(Input::Back);
        menu.input(Input::Back);
        let level = self.levels.len().saturating_sub(1);
        self.folder_search(g, menu, level, "");
        Ok(())
    }

    fn move_preset(&mut self, g: &Game<'_>, from: &str, to: &str) -> Result<()> {
        let data = g.read_mod_file(&file(from))?;
        g.write_mod_file(&file(to), &data)?;
        g.delete_mod_file(&file(from))?;
        self.follow(g, from, Some(to));
        Ok(())
    }

    /// Wears the preset of a hotkey.
    pub fn wear_key(&mut self, g: &Game<'_>, key: usize) -> Result<()> {
        if let Err(why) = self.load(g) {
            return Err(Error::Refused(why));
        }
        self.read_presets(g);
        let at = self.preset_keys.get(key).cloned().unwrap_or_default();
        match self.preset(g, &at).filter(|_| !at.is_empty()) {
            Some(p) => self.wear(g, p),
            None => {
                say(g, &format!("No preset has hotkey {}", key + 1));
                Ok(())
            }
        }
    }

    /// Loads everything in a preset onto the active player, live companion, or offline target
    /// protagonist (`Jason` / `Lucia`). Respects `Full`, `Clothing Only`, and `Body Only` modes.
    pub(crate) fn wear(&mut self, g: &Game<'_>, p: Preset) -> Result<()> {
        self.redirects_suppressed = false;
        let _ = self.load(g);
        self.read_body_hair(g);
        self.read_profiles(g);
        if let Some(slot) = self.offline_slot {
            self.stage_preset_for_offline(g, slot, p);
            return Ok(());
        }
        let model = self.subject(g)?.model()?.hash();
        let lead_slot = self.active_lead_slot(Model::from_hash(model));
        if p.model == 0 {
            let (who, now) = self.current(g)?;
            self.pause_pin_for_wear(g, who, model, &p);
            let mut items = match self.preset_mode.wear_mode() {
                PresetMode::ClothingOnly => self.merge_preset_clothing_only(&now, &p.items),
                PresetMode::BodyOnly => self.merge_preset_body_only(&now, &p.items),
                PresetMode::Full | PresetMode::Off => self.redress(&now, &p.items),
            };
            if let Some(saved_hair) = self.body_hair.get(model).cloned() {
                if let Some(updated) = body_hair::apply_to_items(&items, &saved_hair, |h| self.piece_kind_of(h), &[]) {
                    items = updated;
                }
            }
            let items = self.apply_cbbe_compat_filter(&now, items);
            self.change_to(g, who, &now, items, format!("Wearing preset: {}", p.name), Some(p.path.clone()));
            return Ok(());
        }
        if p.model == model {
            let (who, now) = self.current(g)?;
            self.pause_pin_for_wear(g, who, model, &p);
            let (items, msg) = match self.preset_mode {
                PresetMode::ClothingOnly if self.has_identity_items(&now) => {
                    let mut merged = self.merge_preset_clothing_only(&now, &p.items);
                    if let Some(saved_hair) = self.body_hair.get(model).cloned() {
                        if let Some(updated) = body_hair::apply_to_items(&merged, &saved_hair, |h| self.piece_kind_of(h), &[]) {
                            merged = updated;
                        }
                    }
                    (merged, format!("Wearing preset (clothing only): {}", p.name))
                }
                PresetMode::BodyOnly => {
                    let mut merged = self.merge_preset_body_only(&now, &p.items);
                    if let Some(updated) = body_hair::apply_to_items(&merged, &p.body_hair, |h| self.piece_kind_of(h), &[]) {
                        merged = updated;
                    }
                    self.sync_body_hair_from_preset(g, model, &p);
                    if let Some(slot) = lead_slot {
                        self.update_saved_body_for_slot(g, slot, &merged);
                    }
                    (merged, format!("Wearing preset (body only): {}", p.name))
                }
                _ => {
                    let target = body_hair::apply_to_items(&p.items, &p.body_hair, |h| self.piece_kind_of(h), &[])
                        .unwrap_or_else(|| p.items.clone());
                    self.sync_body_hair_from_preset(g, model, &p);
                    if self.preset_mode == PresetMode::BodyOnly {
                        if let Some(slot) = lead_slot {
                            self.update_saved_body_for_slot(g, slot, &target);
                        }
                    }
                    (target, format!("Wearing preset: {}", p.name))
                }
            };
            let items = self.apply_cbbe_compat_filter(&now, items);
            self.change_to(g, who, &now, items, msg, Some(p.path.clone()));
            return Ok(());
        }
        // The player's own character is brought back rather than made anew.
        let lead = p.model == LEAD_MAN.hash() || p.model == LEAD_WOMAN.hash();
        if self.other.is_none() && lead {
            let lead_slot = if p.model == LEAD_MAN.hash() { 0 } else { 1 };
            self.npc_redirects[lead_slot] = None;
            self.set_lead_redirect(g, lead_slot, None);
        }
        if self.other.is_some() || !lead || !g.player_model_changed() {
            return self.become_npc(g, Model::from_hash(p.model), Some(p));
        }
        self.npc_job += 1;
        self.npc_swapping = true;
        self.leave_previews(g);
        if let Err(e) = g.restore_player_model() {
            self.npc_swapping = false;
            return Err(e);
        }
        self.release_npc();
        let (this, job) = (self.this.clone(), self.npc_job);
        let mut p = Some(p);
        g.after(500, move |g| {
            let (Some(this), Some(p)) = (this.upgrade(), p.take()) else { return Ok(()) };
            let Ok(mut w) = this.try_borrow_mut() else { return Ok(()) };
            if w.npc_job != job {
                return Ok(());
            }
            w.npc_swapping = false;
            if g.player()?.model()?.hash() == p.model {
                w.npc_arrived(g, Some(p))
            } else {
                w.become_npc(g, Model::from_hash(p.model), Some(p))
            }
        });
        Ok(())
    }

    /// Stages a preset onto an offline (unspawned) protagonist (`0 = Jason`, `1 = Lucia`) so it
    /// applies automatically as soon as they spawn as a companion or the player switches to them.
    pub(crate) fn stage_preset_for_offline(&mut self, g: &Game<'_>, slot: usize, p: Preset) {
        let who_name = if slot == 0 { "Jason" } else { "Lucia" };
        let lead_model = self.lead_model_for(slot).hash();
        let path = (!p.path.is_empty()).then(|| p.path.clone());
        let is_custom_model = p.model != 0 && p.model != lead_model;
        if is_custom_model {
            let target_model = Model::from_hash(p.model);
            // Worn like an NPC from the NPC page: the pin sync keeps it.
            self.npc_redirects[slot] = Some(target_model);
            self.set_lead_redirect(g, slot, Some(target_model));
        }
        if p.model == LEAD_MAN.hash() || p.model == LEAD_WOMAN.hash() {
            // Their own model again: the next pin sync drops the NPC redirect.
            self.npc_redirects[slot] = None;
        }
        let effective_model = if p.model != 0 { p.model } else { lead_model };
        match self.preset_mode {
            PresetMode::ClothingOnly if !is_custom_model => {
                let clothes: Vec<viper::appearance::Item> = p
                    .items
                    .iter()
                    .copied()
                    .filter(|i| !self.is_identity_hash(i.hash))
                    .collect();
                self.profiles.leads[slot].staged.stage_clothing_preset(clothes, path);
            }
            PresetMode::BodyOnly if !is_custom_model => {
                let body_items: Vec<viper::appearance::Item> = p
                    .items
                    .iter()
                    .copied()
                    .filter(|i| self.is_identity_hash(i.hash))
                    .collect();
                self.sync_body_hair_from_preset(g, effective_model, &p);
                self.update_saved_body_for_slot(g, slot, &body_items);
                self.profiles.leads[slot].staged.stage_body_preset(body_items, p.body_hair, path);
            }
            _ => {
                if p.model == 0 {
                    let clothes: Vec<viper::appearance::Item> = p
                        .items
                        .iter()
                        .copied()
                        .filter(|i| !self.is_identity_hash(i.hash))
                        .collect();
                    self.profiles.leads[slot].staged.stage_clothing_preset(clothes, path);
                } else {
                    self.sync_body_hair_from_preset(g, effective_model, &p);
                    self.profiles.leads[slot].staged.stage_full_preset(p.items, p.body_hair, path);
                }
            }
        }
        self.write_profiles(g);
        self.last_pin_apply = 0;
        viper::log!("appearance: staged preset '{}' for offline {} (mode={})", p.name, who_name, self.preset_mode.label());
        say(g, &format!("Staged preset for {who_name}: {} (applies on spawn/switch)", p.name));
    }

    /// Wear (or a preset hotkey) on a character with another preset pinned: what the player chose
    /// stays on until the character changes (a switch or a save load); then the pin applies again.
    fn pause_pin_for_wear(&mut self, g: &Game<'_>, who: ScriptHandle, model: u64, p: &Preset) {
        let Some(slot) = self.active_lead_slot(Model::from_hash(model)) else { return };
        let pinned = self.preset_pins[slot].clone();
        if pinned.is_empty() {
            return;
        }
        let same = self
            .preset(g, &pinned)
            .is_some_and(|q| q.model == p.model && q.items == p.items && q.body_hair == p.body_hair);
        self.pin_paused_for[slot] = (!same).then_some(who);
    }

    /// Computes a fast order-independent fingerprint of a ped's currently worn items.
    fn items_fingerprint(model: u64, items: &[viper::appearance::Item]) -> u64 {
        let mut xor_acc = model ^ (items.len() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut sum_acc = 0u64;
        for it in items {
            let v = ((u64::from(it.hash) << 32) | u64::from(it.variant))
                .wrapping_mul(0xBF58_476D_1CE4_E5B9);
            let mixed = v ^ (v >> 31);
            xor_acc ^= mixed;
            sum_acc = sum_acc.wrapping_add(mixed);
        }
        xor_acc ^ sum_acc.rotate_left(17)
    }

    /// Computes a lightweight signature of all persistence config/state affecting `slot` + `model`
    /// so `persist_tick` invalidates its steady-state cache immediately whenever any pin, hair,
    /// staged edit, body profile, anchor setting, or CBBE yield state changes.
    fn persist_state_sig(&self, slot: usize, model: Model, who: ScriptHandle) -> u64 {
        let mut sig = (slot as u64)
            ^ ((self.preset_mode as u64) << 4)
            ^ (u64::from(self.sliders.persist_body_hair) << 8)
            ^ (u64::from(self.sliders.keep_anchor_accessory) << 9)
            ^ (u64::from(self.sliders.cbbe_yielding()) << 10)
            ^ (u64::from(self.profiles.leads[slot].staged.pending) << 11)
            ^ (u64::from(self.pin_paused_for[slot] == Some(who)) << 12)
            ^ ((self.profiles.leads[slot].saved_body.len() as u64) << 16);
        for b in self.preset_pins[slot].as_bytes() {
            sig = sig.rotate_left(5).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ u64::from(*b);
        }
        if let Some(hair) = self.body_hair.get(model.hash()) {
            sig ^= (hair.len() as u64).wrapping_mul(0x517C_C1B7_2722_0A95);
            for (&kind, hslot) in hair {
                sig = sig.rotate_left(7) ^ u64::from(kind);
                match hslot {
                    crate::body_hair::HairSlot::Removed => sig ^= 0xDEAD_BEEF,
                    crate::body_hair::HairSlot::Items(v) => {
                        for it in v {
                            sig = sig.rotate_left(3) ^ ((u64::from(it.hash) << 32) | u64::from(it.variant));
                        }
                    }
                }
            }
        }
        sig
    }

    /// Reads a ped's live outfit items once (1× `OUTFIT_LOCK`), releasing the handle immediately.
    fn snapshot_outfit_items(g: &Game<'_>, ped: &viper::Ped<'_>) -> Option<Vec<viper::appearance::Item>> {
        let o = viper::appearance::Outfit::of(g, ped).ok()?;
        let items = o.items(g);
        o.release(g);
        Some(items)
    }

    /// Applies any pending edits staged for `slot` (`0 = Jason`, `1 = Lucia`) while they were
    /// offline, immediately upon spawning as a companion or switching to them.
    fn try_apply_staged(
        &mut self,
        g: &Game<'_>,
        who: ScriptHandle,
        current_items: &[viper::appearance::Item],
        model: Model,
        slot: usize,
        is_partner: bool,
    ) -> bool {
        if !self.profiles.leads[slot].staged.pending {
            return false;
        }
        if self.last.as_ref().is_some_and(|(j, until)| j.who == who && g.now_ms() < *until) {
            return false;
        }
        let is_lead = model == LEAD_MAN || model == LEAD_WOMAN;
        if is_lead && current_items.len() <= 1 {
            return false;
        }
        if self.load(g).is_err() {
            return false;
        }
        let staged = self.profiles.leads[slot].staged.clone();
        let refused: Vec<viper::appearance::Item> =
            self.refused.iter().find(|r| r.0 == who).map_or_else(Vec::new, |r| r.1.clone());
        let mut target = staged.apply_onto(
            current_items,
            |h| self.piece_kind_of(h),
            |h| self.is_identity_hash(h),
            &refused,
        );
        if let Some(saved_hair) = self.body_hair.get(model.hash()) {
            if let Some(updated) = body_hair::apply_to_items(&target, saved_hair, |h| self.piece_kind_of(h), &refused) {
                target = updated;
            }
        }
        // Consume the pending staged edits and update last_seen.
        let staged_preset = staged.preset.clone();
        self.profiles.leads[slot].staged.clear();
        self.profiles.leads[slot].last_seen = target.clone();
        if self.preset_mode == PresetMode::BodyOnly {
            self.update_saved_body_for_slot(g, slot, &target);
        }
        self.write_profiles(g);
        // Pause any conflicting pin on this ped handle so the staged edits aren't immediately overwritten.
        if !self.preset_pins[slot].is_empty() && staged_preset.as_deref() != Some(self.preset_pins[slot].as_str()) {
            self.pin_paused_for[slot] = Some(who);
        }
        let target = self.apply_cbbe_compat_filter(current_items, target);
        let want: Vec<viper::appearance::Item> = target.iter().copied().filter(|t| !refused.contains(t)).collect();
        let same = current_items.len() == want.len()
            && want.iter().all(|t| current_items.iter().any(|c| c.hash == t.hash && c.variant == t.variant));
        if same {
            return false;
        }
        self.last_pin_apply = 3;
        let who_name = if slot == 0 { "Jason" } else { "Lucia" };
        viper::log!(
            "appearance: applying staged edits to {} {} ({} items)",
            if is_partner { "companion" } else { "active" },
            who_name,
            target.len()
        );
        let msg = format!("Applied staged edits for {who_name}");
        self.change_from_restore(g, who, current_items, target, msg, staged_preset)
    }

    /// Checks one protagonist ped (either the active player or the nearby non-played partner)
    /// against its pinned preset and re-applies it if the outfit drifted (or swaps the active
    /// player to the preset's custom ped model if pinned to a non-lead model such as an NPC).
    /// Returns `true` if a restore or model-swap job was started.
    fn try_restore_pin(
        &mut self,
        g: &Game<'_>,
        who: ScriptHandle,
        current_items: &[viper::appearance::Item],
        model: Model,
        slot: usize,
        is_partner: bool,
    ) -> bool {
        let path = self.preset_pins[slot].clone();
        if path.is_empty() {
            return false;
        }
        let Some(p) = self.preset(g, &path) else { return false };
        if self.pin_paused_for[slot] == Some(who) {
            return false;
        }
        if self.last.as_ref().is_some_and(|(j, until)| j.who == who && g.now_ms() < *until) {
            return false;
        }
        // Lead peds may report 0-1 items briefly while their default outfit streams in;
        // natively redirected NPC peds can legitimately have 0 items until dressed.
        let is_lead = model == LEAD_MAN || model == LEAD_WOMAN;
        if is_lead && current_items.len() <= 1 {
            return false;
        }
        // Keep last_seen fresh for offline inspection.
        if !current_items.is_empty() {
            self.profiles.leads[slot].last_seen = current_items.to_vec();
        }
        // Custom ped model preset (e.g. an NPC like Vickie pinned to Lucia or Jason):
        // keep the archetype redirect active so future save loads/switches spawn the protagonist
        // natively with the NPC's mesh, and only fall back to a live swap if the current ped
        // was already spawned before the redirect took effect.
        if p.model != 0 && p.model != model.hash() {
            if is_partner {
                return false;
            }
            if self.pin_swapped_from == Some(who) {
                return false;
            }
            // `set_player_model` requires being on foot; wait silently until the player exits.
            if g.player().is_ok_and(|me| me.vehicle().is_ok_and(|v| v.is_some())) {
                return false;
            }
            // Ensure the catalog is loaded so `npc_arrived` -> `change` can stream NPC clothing sets.
            if self.load(g).is_err() {
                return false;
            }
            let target_model = Model::from_hash(p.model);
            self.set_lead_redirect(g, slot, Some(target_model));
            self.pin_swapped_from = Some(who);
            self.last_pin_apply = 6; // 6 * 1.5s = 9s cooldown while model streams
            viper::log!("appearance: auto-applying custom model preset '{}' ({:016X})", p.name, p.model);
            return self.become_npc(g, target_model, Some(p)).is_ok();
        }
        // Ensure the catalog is loaded before classifying clothing, body/identity, or body-hair pieces.
        let has_saved_hair = self.body_hair.get(model.hash()).is_some();
        if (p.model == 0 || self.preset_mode.wear_mode() != PresetMode::Full || !p.body_hair.is_empty() || has_saved_hair)
            && self.load(g).is_err()
        {
            return false;
        }
        let refused: &[viper::appearance::Item] = self.refused.iter().find(|r| r.0 == who).map_or(&[], |r| r.1.as_slice());
        let target = if p.model == 0 {
            let mut merged = match self.preset_mode.wear_mode() {
                PresetMode::ClothingOnly => self.merge_preset_clothing_only(current_items, &p.items),
                PresetMode::BodyOnly => self.merge_preset_body_only(current_items, &p.items),
                PresetMode::Full | PresetMode::Off => self.redress(current_items, &p.items),
            };
            if let Some(saved_hair) = self.body_hair.get(model.hash()) {
                if let Some(updated) = body_hair::apply_to_items(&merged, saved_hair, |h| self.piece_kind_of(h), refused) {
                    merged = updated;
                }
            }
            merged
        } else if self.preset_mode == PresetMode::ClothingOnly && self.has_identity_items(current_items) {
            let mut merged = self.merge_preset_clothing_only(current_items, &p.items);
            if let Some(saved_hair) = self.body_hair.get(model.hash()) {
                if let Some(updated) = body_hair::apply_to_items(&merged, saved_hair, |h| self.piece_kind_of(h), refused) {
                    merged = updated;
                }
            }
            merged
        } else if self.preset_mode == PresetMode::BodyOnly {
            let mut merged = self.merge_preset_body_only(current_items, &p.items);
            if let Some(updated) = body_hair::apply_to_items(&merged, &p.body_hair, |h| self.piece_kind_of(h), refused) {
                merged = updated;
            }
            if let Some(saved_hair) = self.body_hair.get(model.hash()) {
                if let Some(updated) = body_hair::apply_to_items(&merged, saved_hair, |h| self.piece_kind_of(h), refused) {
                    merged = updated;
                }
            }
            merged
        } else {
            body_hair::apply_to_items(&p.items, &p.body_hair, |h| self.piece_kind_of(h), refused)
                .unwrap_or_else(|| p.items.clone())
        };
        let target = self.apply_cbbe_compat_filter(current_items, target);
        if target.is_empty() {
            return false;
        }
        // Pieces the game refused when this ped was last dressed can't be put on: a ped wearing
        // all the rest already wears the preset. (Counting them made the restore run again and
        // again, every few seconds, over anything else put on.)
        let want: Vec<viper::appearance::Item> = target.iter().copied().filter(|t| !refused.contains(t)).collect();
        let same = current_items.len() == want.len()
            && want.iter().all(|t| current_items.iter().any(|c| c.hash == t.hash && c.variant == t.variant));
        if same {
            // Already on (the save kept it, or it was put on before): that is the current preset.
            self.note_if_new(g, who, &path, current_items);
            return false;
        }
        // Ensure the catalog is loaded before calling `change`.
        if self.load(g).is_err() {
            return false;
        }
        self.last_pin_apply = 3; // 3 * 1.5s = 4.5s cooldown
        let msg = if is_partner {
            format!("Restored partner preset: {}", p.name)
        } else {
            format!("Restored preset: {}", p.name)
        };
        self.change_from_restore(g, who, current_items, target, msg, Some(path))
    }

    /// In `Body Only` mode (when no pinned preset handled this character), restores the character's
    /// persisted body parts, morphs, and body/genital hair from `profiles.txt` while leaving all
    /// clothing completely free to be changed via the regular in-game wardrobe.
    fn try_restore_saved_body(
        &mut self,
        g: &Game<'_>,
        who: ScriptHandle,
        current_items: &[viper::appearance::Item],
        model: Model,
        slot: usize,
        is_partner: bool,
    ) -> bool {
        if self.preset_mode != PresetMode::BodyOnly || self.profiles.leads[slot].saved_body.is_empty() {
            return false;
        }
        if self.last.as_ref().is_some_and(|(j, until)| j.who == who && g.now_ms() < *until) {
            return false;
        }
        let is_lead = model == LEAD_MAN || model == LEAD_WOMAN;
        if is_lead && current_items.len() <= 1 {
            return false;
        }
        if self.load(g).is_err() {
            return false;
        }
        let saved_body = self.profiles.leads[slot].saved_body.clone();
        let refused: &[viper::appearance::Item] = self.refused.iter().find(|r| r.0 == who).map_or(&[], |r| r.1.as_slice());
        let mut target = self.merge_preset_body_only(current_items, &saved_body);
        if let Some(saved_hair) = self.body_hair.get(model.hash()) {
            if let Some(updated) = body_hair::apply_to_items(&target, saved_hair, |h| self.piece_kind_of(h), refused) {
                target = updated;
            }
        }
        let target = self.apply_cbbe_compat_filter(current_items, target);
        let want: Vec<viper::appearance::Item> = target.iter().copied().filter(|t| !refused.contains(t)).collect();
        let same = current_items.len() == want.len()
            && want.iter().all(|t| current_items.iter().any(|c| c.hash == t.hash && c.variant == t.variant));
        if same {
            return false;
        }
        self.last_pin_apply = 3;
        let who_name = if slot == 0 { "Jason" } else { "Lucia" };
        viper::log!(
            "appearance: restoring {} body-only profile for {} ({} body item(s))",
            if is_partner { "partner" } else { "player" },
            who_name,
            saved_body.len()
        );
        let msg = if is_partner {
            format!("Restored {who_name}'s body profile")
        } else {
            String::from("Restored body profile (Body Only)")
        };
        self.change_from_restore(g, who, current_items, target, msg, None)
    }

    /// Re-applies this character's persisted body/genital hair choices (`body_hair.txt`) whenever
    /// GTA VI, the native wardrobe, cutscenes, character switches, or external mods (`bbc-mods`
    /// `wardrobe_naked`) revert or overwrite them. Touches ONLY customized body/genital hair kinds,
    /// leaving all clothing, naked state, and CBBE/vi_body meshes 100% untouched.
    fn try_restore_body_hair(
        &mut self,
        g: &Game<'_>,
        who: ScriptHandle,
        current_items: &[viper::appearance::Item],
        model: Model,
        is_partner: bool,
    ) -> bool {
        if !self.sliders.persist_body_hair {
            return false;
        }
        let Some(saved_hair) = self.body_hair.get(model.hash()).cloned() else {
            return false;
        };
        if self.last.as_ref().is_some_and(|(j, until)| j.who == who && g.now_ms() < *until) {
            return false;
        }
        let is_lead = model == LEAD_MAN || model == LEAD_WOMAN;
        if is_lead && current_items.len() <= 1 {
            return false;
        }
        if self.load(g).is_err() {
            return false;
        }
        self.observe_anchor_for_model(model.hash(), current_items);
        let refused: &[viper::appearance::Item] = self.refused.iter().find(|r| r.0 == who).map_or(&[], |r| r.1.as_slice());
        let Some(target) = body_hair::apply_to_items(current_items, &saved_hair, |h| self.piece_kind_of(h), refused) else {
            if !is_partner {
                self.hair_guard.note_clean(g.now_ms());
            }
            return false;
        };
        // T-BB10 partial-snapshot guard: never call `fast::apply` on an empty or mid-stream snapshot
        // missing core protagonist identity pieces (would wipe face/body!).
        if !crate::fallback_guard::has_core_identity_pieces(
            current_items,
            !self.pieces.is_empty(),
            |h| self.is_identity_hash(h),
        ) {
            return false;
        }
        let now = g.now_ms();
        let sig = Self::items_fingerprint(model.hash(), current_items);
        let retry_n = if !is_partner {
            match self.hair_guard.allow(now, sig) {
                Ok(n) => n,
                Err(just_tripped) => {
                    if just_tripped {
                        viper::log!(
                            "appearance: pausing background body/genital hair restore for 60s (external mod re-applying hair)"
                        );
                    }
                    return false;
                }
            }
        } else {
            0
        };
        self.last_pin_apply = 2; // 2 * 1.5s = 3.0s cooldown
        let mut diff_parts: Vec<String> = Vec::new();
        for (&kind, slot) in &saved_hair {
            let worn_h: Vec<String> = current_items
                .iter()
                .filter(|it| self.piece_kind_of(it.hash) == Some(kind))
                .map(|it| format!("{:08X}:{:08X}", it.hash, it.variant))
                .collect();
            let want = match slot {
                crate::body_hair::HairSlot::Removed => String::from("NONE"),
                crate::body_hair::HairSlot::Items(v) => v
                    .iter()
                    .map(|it| format!("{:08X}:{:08X}", it.hash, it.variant))
                    .collect::<Vec<_>>()
                    .join(","),
            };
            let worn_s = if worn_h.is_empty() { String::from("NONE") } else { worn_h.join(",") };
            if worn_s != want {
                diff_parts.push(format!("{kind:08X}(worn={worn_s}->want={want})"));
            }
        }
        viper::log!(
            "appearance: restoring {} body/genital hair for {:016X} ({} kind(s), retry={retry_n}, diff=[{}])",
            if is_partner { "partner" } else { "player" },
            model.hash(),
            saved_hair.len(),
            diff_parts.join("; "),
        );
        let msg = if is_partner {
            String::from("Restored partner body/genital hair")
        } else {
            String::from("Restored body/genital hair")
        };
        let show_toast = self.last_bg_toast_ms == 0 || now.saturating_sub(self.last_bg_toast_ms) >= 30_000;
        if show_toast {
            self.last_bg_toast_ms = now;
            self.change_from_restore(g, who, current_items, target, msg, None)
        } else {
            self.change_from_restore_silent(g, who, current_items, target, msg, None)
        }
    }

    /// Passive anti-outfit-reset guard: observes tiny anchor accessories on `ped`, and if
    /// `keep_anchor_accessory` is ON while `ped` currently wears **0 wearable clothing/piercing
    /// items** (e.g. after `bbc-mods`'s `Naked` wardrobe option or external undress stripped all
    /// clothes), attaches 1 tiny unobtrusive anchor accessory (preferring `bbc-mods`-safe ear/body
    /// studs & anklets when `bbc-mods` is active) without touching clothes or CBBE body meshes.
    fn try_protect_anchor_accessory(
        &mut self,
        g: &Game<'_>,
        who: ScriptHandle,
        current_items: &[viper::appearance::Item],
        model: Model,
        is_partner: bool,
    ) -> bool {
        if !self.sliders.keep_anchor_accessory || self.pieces.is_empty() {
            return false;
        }
        if self.last.as_ref().is_some_and(|(j, until)| j.who == who && g.now_ms() < *until) {
            return false;
        }
        // T-BB10 partial-snapshot guard: never touch an empty/partial mid-stream ped snapshot.
        if !crate::fallback_guard::has_core_identity_pieces(
            current_items,
            !self.pieces.is_empty(),
            |h| self.is_identity_hash(h),
        ) {
            return false;
        }
        self.observe_anchor_for_model(model.hash(), current_items);
        if crate::anchor::has_anti_reset_item(
            current_items,
            |h| self.piece_kind_of(h),
            |h| self.is_identity_hash(h),
        ) {
            return false;
        }
        let mut target = current_items.to_vec();
        let Some(anchor) = self.ensure_anchor_on_target(g, who, current_items, &mut target) else {
            return false;
        };
        self.last_pin_apply = 3; // 3 * 1.5s = 4.5s cooldown
        viper::log!(
            "appearance: anti-reset anchor {:08X}:{:08X} kept on {} ({:016X}, bbc_safe={})",
            anchor.hash,
            anchor.variant,
            if is_partner { "partner" } else { "player" },
            model.hash(),
            self.bbc_safe_anchor_mode(),
        );
        let msg = if is_partner {
            String::from("Kept partner anti-reset anchor accessory")
        } else {
            String::from("Kept anti-reset anchor accessory")
        };
        self.change_from_restore_silent(g, who, current_items, target, msg, None)
    }

    /// Whether `hash` is an earring or any other ear/face/body piercing.
    pub(crate) fn is_piercing_hash(&self, hash: u32) -> bool {
        if let Some(&k) = self.by_hash.get(&hash) {
            let p = &self.pieces[k];
            if p.slot == crate::Slot::Piercing || p.kind.starts_with("Piercings") {
                return true;
            }
        }
        self.piece_kind_of(hash).is_some_and(crate::anchor::is_piercing_kind)
    }

    /// "Remove earrings & piercings": takes every earring and piercing off the current character
    /// and out of what would put one back: the saved Body Only profile and the preset pinned to
    /// this character (a file preset; launcher presets are read-only). For a piece that got stuck
    /// (older betas could put an upper-ear piece on as the anti-reset anchor). Piercings can be
    /// put on again from the menu afterwards.
    pub(crate) fn clear_piercings(&mut self, g: &Game<'_>) {
        if self.load(g).is_err() {
            say(g, "The clothing list isn't ready yet. Try again in a moment.");
            return;
        }
        let model = self.subject_model(g);
        let mut from_saved = 0usize;
        if let Some(slot) = self.active_lead_slot(Model::from_hash(model)) {
            self.read_profiles(g);
            let saved = self.profiles.leads[slot].saved_body.clone();
            let kept: Vec<viper::appearance::Item> =
                saved.iter().copied().filter(|i| !self.is_piercing_hash(i.hash)).collect();
            if kept.len() != saved.len() {
                from_saved += saved.len() - kept.len();
                self.profiles.leads[slot].saved_body = kept;
                self.write_profiles(g);
            }
            let pin = self.preset_pins[slot].clone();
            if !pin.is_empty() && !pin.starts_with(LAUNCHER) {
                if let Some(mut p) = read(g, &pin) {
                    let before = p.items.len();
                    p.items.retain(|i| !self.is_piercing_hash(i.hash));
                    if p.items.len() != before {
                        from_saved += before - p.items.len();
                        if let Err(e) = write(g, &pin, &p) {
                            viper::log!("appearance: pinned preset {pin} not saved: {e}");
                        }
                    }
                }
            }
        }
        let mut worn = 0usize;
        if let Ok((who, now)) = self.current(g) {
            let kept: Vec<viper::appearance::Item> =
                now.iter().copied().filter(|i| !self.is_piercing_hash(i.hash)).collect();
            worn = now.len() - kept.len();
            if worn > 0 {
                viper::log!(
                    "appearance: removed {worn} worn earring/piercing piece(s) ({from_saved} from the saved profile and pinned preset)"
                );
                let _ = self.change_to(g, who, &now, kept, format!("Removed {worn} earring/piercing piece(s)"), None);
                return;
            }
        }
        if from_saved > 0 {
            viper::log!("appearance: removed {from_saved} earring/piercing piece(s) from the saved profile and pinned preset");
            say(g, &format!("Removed {from_saved} saved earring/piercing piece(s)"));
        } else {
            say(g, "No earrings or piercings to remove");
        }
    }

    /// One-shot per-session cleanup for stale `beta.43..beta.52` floating `_mr1_` ear/body piercing
    /// anchors (`0x1C69_E1D1`, `0xD8BA_063D`, `0x59BC_045A`):
    /// 1. Scrubs any legacy floating anchor OR piercing out of `profiles.txt`'s `saved_body` so
    ///    `Body Only` mode can NEVER re-inject floating earrings onto Jason or overwrite his
    ///    Safehouse Wardrobe earrings.
    /// 2. On the live ped, always strips `0x59BC_045A` (multi-body/ear piercing combo that floats
    ///    off Jason's neck), while preserving `0x1C69_E1D1`/`0xD8BA_063D` earlobe studs whenever
    ///    Jason is clothed (so intentionally equipped Wardrobe earrings NEVER auto-unequip!).
    fn try_clean_legacy_floating_anchors(
        &mut self,
        g: &Game<'_>,
        who: ScriptHandle,
        current_items: &[viper::appearance::Item],
        model: Model,
        slot: usize,
        is_partner: bool,
    ) -> bool {
        if slot >= 2 || self.legacy_anchor_cleaned[slot] {
            return false;
        }
        if !crate::fallback_guard::has_core_identity_pieces(
            current_items,
            !self.pieces.is_empty(),
            |h| self.is_identity_hash(h),
        ) {
            return false;
        }
        self.legacy_anchor_cleaned[slot] = true;

        // 1. Always scrub stale legacy anchors & piercings from persisted `saved_body` so
        //    `try_restore_saved_body` never re-attaches floating piercings or wipes wardrobe earrings.
        if !self.profiles.leads[slot].saved_body.is_empty() {
            let old_len = self.profiles.leads[slot].saved_body.len();
            let cleaned_body: Vec<viper::appearance::Item> = self.profiles.leads[slot]
                .saved_body
                .iter()
                .copied()
                .filter(|it| {
                    !crate::anchor::is_legacy_floating_anchor(it.hash)
                        && !self.piece_kind_of(it.hash).is_some_and(crate::anchor::is_piercing_kind)
                })
                .collect();
            if cleaned_body.len() != old_len {
                self.profiles.leads[slot].saved_body = cleaned_body;
                self.write_profiles(g);
                viper::log!(
                    "appearance: scrubbed {} stale piercing/floating anchor(s) from saved Body Only profile (slot={slot})",
                    old_len - self.profiles.leads[slot].saved_body.len(),
                );
            }
        }

        // 2. Clean live ped with clothed awareness so standard Wardrobe earrings stay untouched!
        let has_non_piercing_clothes = current_items.iter().any(|it| {
            it.hash != 0
                && !self.is_identity_hash(it.hash)
                && !self.piece_kind_of(it.hash).is_some_and(crate::anchor::is_piercing_kind)
        });
        let Some(mut cleaned) =
            crate::anchor::strip_legacy_floating_anchors_live(current_items, has_non_piercing_clothes)
        else {
            return false;
        };
        // If stripping the stale piercing left a bare 0-wearable outfit and anchor protection is ON,
        // replace it with a clean non-floating ring/bracelet/anklet (never a piercing!).
        let cleaned_snap = cleaned.clone();
        let _ = self.ensure_anchor_on_target(g, who, &cleaned_snap, &mut cleaned);
        self.last_pin_apply = 2;
        viper::log!(
            "appearance: stripped stale legacy floating anchor(s) from {} ({:016X}, clothed={has_non_piercing_clothes})",
            if is_partner { "partner" } else { "player" },
            model.hash(),
        );
        self.change_from_restore_silent(
            g,
            who,
            current_items,
            cleaned,
            String::from("Removed stale floating anchor accessory"),
            None,
        )
    }

    /// Background watcher: re-applies Jason's or Lucia's pinned preset (both active player and
    /// nearby non-played partner ped) after character switches, partner calls, save loads, or
    /// forced outfit changes — waiting until savegame loading and transitions have settled.
    pub fn persist_tick(&mut self, g: &Game<'_>) {
        // Track player ped stability first so savegame reloads always reset the settle timer
        // and never run catalog scans, outfit changes, or model swaps mid-load.
        let Ok(me) = g.player() else {
            self.pin_seen_who = None;
            self.pin_seen_since = 0;
            self.pin_swapped_from = None;
            return;
        };
        if !me.is_alive() {
            self.pin_seen_who = None;
            self.pin_seen_since = 0;
            self.pin_swapped_from = None;
            return;
        }
        let Ok(who) = me.entity().handle() else {
            self.pin_seen_who = None;
            self.pin_seen_since = 0;
            return;
        };
        let pos_ok = me.position().is_ok_and(|p| {
            p.x.is_finite()
                && p.y.is_finite()
                && p.z.is_finite()
                && (p.x != 0.0 || p.y != 0.0 || p.z != 0.0)
        });
        let now = g.now_ms();
        if !pos_ok || g.cutscene_active() || viper::stats::is_saving(g) {
            self.pin_seen_who = None;
            self.pin_seen_since = 0;
            return;
        }
        if g.cameras_rendering() {
            // Keep `pin_seen_who` for an already-settled live ped across temporary scripted cameras
            // (e.g. `bbc-mods` Intimacy), applying a brief `CAMERA_SETTLE_MS` post-camera settle
            // instead of a full 4.5s blind window so anti-reset anchor protection engages before
            // the player steps out of a motel/interior doorway naked.
            if self.pin_seen_who == Some(who) {
                self.pin_seen_since = now.saturating_sub(PIN_SETTLE_MS.saturating_sub(CAMERA_SETTLE_MS));
            }
            return;
        }

        if self.pin_seen_who != Some(who) {
            if self.pin_seen_who.is_some() {
                // Another character (or the same one after a save load): reset Wardrobe session
                // state so zero stale navigation flags leak across saves, and re-arm pins/hair.
                self.pin_paused_for = [None, None];
                self.hair_guard.reset();
                self.persist_steady = [None, None];
                crate::wardrobe_native::reset_session_state();
            }
            self.pin_seen_who = Some(who);
            self.pin_seen_since = now;
            return;
        }
        if now.saturating_sub(self.pin_seen_since) < PIN_SETTLE_MS {
            return;
        }

        // Pause background outfit/hair/anchor restores while inside GTA VI's native Safehouse
        // Wardrobe or clothing shops (`height::is_shop_menu_active()` catches `SHOP_MENU` even when
        // real `bbc-mods` / `vi_body` owns it!) so we NEVER fire `PED_APPLY_OUTFIT_REQUEST`
        // underneath the Wardrobe camera or fight `vi_body`!
        let in_native_wardrobe =
            crate::wardrobe_native::is_in_wardrobe() || crate::height::is_shop_menu_active();
        crate::fallback_guard::publish_player_context(me.entity().address(), in_native_wardrobe);
        if in_native_wardrobe {
            self.was_in_native_wardrobe = true;
            self.persist_steady = [None, None];
            return;
        }
        if self.was_in_native_wardrobe {
            self.was_in_native_wardrobe = false;
            self.hair_guard.reset();
            self.persist_steady = [None, None];
        }

        if self.menu_open
            || self.busy.is_some()
            || self.npc_swapping
            || self.preview.is_some()
            || self.other.is_some()
        {
            return;
        }
        self.read_presets(g);
        self.read_body_hair(g);
        self.read_profiles(g);
        self.read_sliders(g);
        self.reapply_live_sliders(g);
        self.sync_pin_redirects(g);
        // Never re-dress the character automatically while CharEdit (or another mod's big rig)
        // owns it, or while its skeleton is close to the game's bone limit (see `coexist.rs`).
        self.coexist.refresh(now, me.entity().address());
        if let Some(hold) = self.coexist.first_report() {
            viper::log!("appearance: {}", hold.describe());
        }
        let held = self.coexist.hold().is_some();
        crate::coexist::set_rig_hold_active(held);
        crate::coexist::set_auto_restores_paused(held || !self.preset_mode.auto_apply());
        if held {
            self.persist_steady = [None, None];
            self.coexist.reset_settle();
            return;
        }
        // Preset & persist mode Off: nothing is put back automatically (no pinned preset, Body
        // Only profile, body hair, anchor or legacy clean-up); only edits the player staged for
        // an offline protagonist still go on when that protagonist appears.
        let auto = self.preset_mode.auto_apply();
        let need_any_body_only = self.preset_mode == PresetMode::BodyOnly && self.profiles.has_any_saved_body();
        let need_any_hair = auto && self.sliders.persist_body_hair && !self.body_hair.is_empty();
        let need_any_anchor = auto && self.sliders.keep_anchor_accessory;
        let need_any_legacy_clean = auto && (!self.legacy_anchor_cleaned[0] || !self.legacy_anchor_cleaned[1]);
        let need_any_pin = auto && (!self.preset_pins[0].is_empty() || !self.preset_pins[1].is_empty());
        if !need_any_pin
            && !need_any_hair
            && !self.profiles.has_any_pending()
            && !need_any_body_only
            && !need_any_anchor
            && !need_any_legacy_clean
        {
            return;
        }
        if self.last_pin_apply > 0 {
            self.last_pin_apply -= 1;
            return;
        }
        let Ok(model) = me.model() else { return };
        let is_lucia_active = model == LEAD_WOMAN || self.lead_body_redirects()[1] == Some(model);
        crate::wardrobe_native::set_player_is_lucia(is_lucia_active);
        let Some(slot) = self.active_lead_slot(model) else {
            if auto && self.sliders.persist_body_hair && self.body_hair.get(model.hash()).is_some() {
                if let Some(items) = Self::snapshot_outfit_items(g, &me) {
                    let _ = self.try_restore_body_hair(g, who, &items, model, false);
                }
            }
            return;
        };
        self.last_lead_slot = slot;
        // Switching to a different protagonist ped clears the prior auto-swap guard so
        // switching back later re-applies the custom-model pin.
        if self.pin_swapped_from.is_some_and(|prev| prev != who) {
            self.pin_swapped_from = None;
        }

        // Snapshot player's outfit ONCE (1× OUTFIT_LOCK instead of 4×-5×) and skip all checks
        // completely when the ped's `(who, model, items_fingerprint, state_sig)` is unchanged!
        let need_me_staged = self.profiles.leads[slot].staged.pending;
        let need_me_pin = auto && !self.preset_pins[slot].is_empty();
        let need_me_body =
            self.preset_mode == PresetMode::BodyOnly && !self.profiles.leads[slot].saved_body.is_empty();
        let need_me_hair =
            auto && self.sliders.persist_body_hair && self.body_hair.get(model.hash()).is_some();
        let need_me_anchor = auto && self.sliders.keep_anchor_accessory;
        let need_me_legacy_clean = auto && !self.legacy_anchor_cleaned[slot];
        if need_me_staged || need_me_pin || need_me_body || need_me_hair || need_me_anchor || need_me_legacy_clean {
            if let Some(current_items) = Self::snapshot_outfit_items(g, &me) {
                let fp = Self::items_fingerprint(model.hash(), &current_items);
                let state_sig = self.persist_state_sig(slot, model, who);
                let steady_key = (who, model.hash(), fp, state_sig);
                // Wait until the worn list has stopped changing, so we never write into an
                // outfit the game or another mod is still building.
                let settled = self.coexist.settled(0, fp, now);
                if settled && (self.persist_steady[0] != Some(steady_key) || need_me_legacy_clean) {
                    let in_cooldown = self.last.as_ref().is_some_and(|(j, until)| j.who == who && now < *until);
                    let mut acted = false;
                    if need_me_legacy_clean
                        && self.try_clean_legacy_floating_anchors(g, who, &current_items, model, slot, false)
                    {
                        acted = true;
                    }
                    if !acted && need_me_staged && self.try_apply_staged(g, who, &current_items, model, slot, false) {
                        acted = true;
                    }
                    if !acted && need_me_pin && self.try_restore_pin(g, who, &current_items, model, slot, false) {
                        acted = true;
                    }
                    if !acted {
                        let pin_missing = need_me_pin && self.preset(g, &self.preset_pins[slot]).is_none();
                        let pin_inactive = !need_me_pin || self.pin_paused_for[slot] == Some(who) || pin_missing;
                        if pin_inactive && need_me_body && self.try_restore_saved_body(g, who, &current_items, model, slot, false) {
                            acted = true;
                        }
                    }
                    if !acted && need_me_hair && self.try_restore_body_hair(g, who, &current_items, model, false) {
                        acted = true;
                    }
                    if !acted && need_me_anchor && self.try_protect_anchor_accessory(g, who, &current_items, model, false) {
                        acted = true;
                    }
                    if acted {
                        self.persist_steady[0] = None;
                        return;
                    }
                    if !in_cooldown && current_items.len() > 1 {
                        self.persist_steady[0] = Some(steady_key);
                    }
                }
            }
        }
        // Also keep the non-played partner protagonist (e.g. when called while solo or after edits)
        // in their staged edits, pinned preset, Body Only profile, saved body/genital hair, or
        // anti-reset anchor accessory without waiting for a character switch.
        let other_slot = 1 - slot;
        let other_lead = if other_slot == 0 { LEAD_MAN } else { LEAD_WOMAN };
        let other_model = self.lead_body_redirects()[other_slot].unwrap_or(other_lead);
        let need_other_staged = self.profiles.leads[other_slot].staged.pending;
        let need_other_pin = auto && !self.preset_pins[other_slot].is_empty();
        let need_other_body =
            self.preset_mode == PresetMode::BodyOnly && !self.profiles.leads[other_slot].saved_body.is_empty();
        let need_other_hair =
            auto && self.sliders.persist_body_hair && self.body_hair.get(other_model.hash()).is_some();
        let need_other_anchor = auto && self.sliders.keep_anchor_accessory;
        let need_other_legacy_clean = auto && !self.legacy_anchor_cleaned[other_slot];
        if !need_other_staged && !need_other_pin && !need_other_body && !need_other_hair && !need_other_anchor && !need_other_legacy_clean {
            return;
        }
        let me_handle = Some(who);
        for ped in g.peds() {
            if !ped.is_alive() {
                continue;
            }
            let Ok(other_who) = ped.entity().handle() else { continue };
            if Some(other_who) == me_handle {
                continue;
            }
            if ped.model().ok() == Some(other_model) {
                if let Some(other_items) = Self::snapshot_outfit_items(g, &ped) {
                    let fp = Self::items_fingerprint(other_model.hash(), &other_items);
                    let state_sig = self.persist_state_sig(other_slot, other_model, other_who);
                    let steady_key = (other_who, other_model.hash(), fp, state_sig);
                    let settled = self.coexist.settled(1, fp, now);
                    if settled && (self.persist_steady[1] != Some(steady_key) || need_other_legacy_clean) {
                        let in_cooldown = self.last.as_ref().is_some_and(|(j, until)| j.who == other_who && now < *until);
                        let mut acted = false;
                        if need_other_legacy_clean
                            && self.try_clean_legacy_floating_anchors(g, other_who, &other_items, other_model, other_slot, true)
                        {
                            acted = true;
                        }
                        if !acted && need_other_staged && self.try_apply_staged(g, other_who, &other_items, other_model, other_slot, true) {
                            acted = true;
                        }
                        if !acted && need_other_pin && self.try_restore_pin(g, other_who, &other_items, other_model, other_slot, true) {
                            acted = true;
                        }
                        if !acted {
                            let other_pin_missing =
                                need_other_pin && self.preset(g, &self.preset_pins[other_slot]).is_none();
                            let other_pin_inactive =
                                !need_other_pin || self.pin_paused_for[other_slot] == Some(other_who) || other_pin_missing;
                            if other_pin_inactive
                                && need_other_body
                                && self.try_restore_saved_body(g, other_who, &other_items, other_model, other_slot, true)
                            {
                                acted = true;
                            }
                        }
                        if !acted && need_other_hair && self.try_restore_body_hair(g, other_who, &other_items, other_model, true) {
                            acted = true;
                        }
                        if !acted && need_other_anchor {
                            acted = self.try_protect_anchor_accessory(g, other_who, &other_items, other_model, true);
                        }
                        if acted {
                            self.persist_steady[1] = None;
                        } else if !in_cooldown && other_items.len() > 1 {
                            self.persist_steady[1] = Some(steady_key);
                        }
                    }
                }
                break;
            }
        }
    }

    /// Fast `250 ms` reactive fallback-outfit & anchor watchdog.
    ///
    /// Reacts on the very next `250 ms` tick when `0x0277_8520` (`S_APPLY_OUTFIT`) fires from an
    /// external non-Wardrobe caller or immediately upon exiting Safehouse Wardrobe / Intimacy /
    /// scripted cameras — eliminating the old `1500 ms + 4500 ms` blind window while keeping
    /// steady-state overhead near zero.
    pub fn fallback_watchdog_tick(&mut self, g: &Game<'_>) {
        let now = g.now_ms();
        let Ok(me) = g.player() else {
            // Do NOT wipe `last_valid` on momentary 1-2s character-switch sky-cam frames!
            // Only reset the watchdog after a genuine >= 5s title/save-load outage.
            if self.watchdog_no_player_since_ms == 0 {
                self.watchdog_no_player_since_ms = now.max(1);
            } else if now.saturating_sub(self.watchdog_no_player_since_ms) >= 5_000 {
                self.fallback_watchdog.reset_all();
            }
            self.watchdog_was_in_transition = true;
            self.watchdog_post_transition_until_ms = now.saturating_add(3_000);
            crate::fallback_guard::publish_player_context(0, false);
            return;
        };
        if !me.is_alive() {
            self.watchdog_was_in_transition = true;
            self.watchdog_post_transition_until_ms = now.saturating_add(3_000);
            crate::fallback_guard::publish_player_context(0, false);
            return;
        }
        self.watchdog_no_player_since_ms = 0;
        let addr = me.entity().address();
        let in_wardrobe_or_shop =
            crate::wardrobe_native::is_in_wardrobe() || crate::height::is_shop_menu_active();
        crate::fallback_guard::publish_player_context(addr, in_wardrobe_or_shop);

        let live_catalog_count = crate::catalog::count().unwrap_or(0);
        let catalog_ready = !self.pieces.is_empty() || live_catalog_count > 0;

        if in_wardrobe_or_shop
            || self.menu_open
            || self.busy.is_some()
            || self.npc_swapping
            || self.preview.is_some()
            || self.other.is_some()
            || g.cutscene_active()
            || g.cameras_rendering()
            || viper::stats::is_saving(g)
        {
            // While inside Safehouse Wardrobe / Shop or Appearance Menu, keep `last_valid` synced
            // to the outfit the player intentionally equips so exiting Wardrobe never reverts a
            // newly picked outfit (and exiting `OUTFITS -> Naked` protects Naked on motel exit!).
            if (in_wardrobe_or_shop || self.menu_open)
                && catalog_ready
                && !g.cutscene_active()
            {
                if let Ok(model) = me.model() {
                    if let Some(slot) = self.active_lead_slot(model) {
                        crate::fallback_guard::publish_lead_ped(slot, addr);
                        if let Some(live_items) = Self::snapshot_outfit_items(g, &me) {
                            let mut wd = core::mem::take(&mut self.fallback_watchdog);
                            let had_before = wd.has_baseline(slot);
                            wd.record_valid_outfit(
                                slot,
                                model.hash(),
                                &live_items,
                                true,
                                |h| self.piece_kind_of(h),
                                |h| self.is_identity_hash(h),
                            );
                            if !had_before && wd.has_baseline(slot) {
                                viper::log!(
                                    "fallback_guard: watchdog active (slot={slot}, items={}, live_catalog={live_catalog_count}, indexed={}, src=wardrobe)",
                                    live_items.len(),
                                    self.pieces.len(),
                                );
                            }
                            self.fallback_watchdog = wd;
                        }
                    }
                }
            }
            self.watchdog_was_in_transition = true;
            // Hold a 3-second post-transition window after exiting a motel door / Wardrobe /
            // camera so delayed stock fallback swaps (250..3000 ms after exit) are always caught!
            self.watchdog_post_transition_until_ms = now.saturating_add(3_000);
            return;
        }

        // CharEdit (or another mod's big rig) owns the look: never "restore" over it.
        if self.coexist.hold().is_some() {
            self.watchdog_last_ext_gen = crate::fallback_guard::external_apply_gen();
            return;
        }
        // In `PresetMode::Off`, never auto-apply presets or attach an unwanted anchor accessory,
        // but still catch GTA VI's forced motel-exit `naked -> stock fallback outfit` swap.
        let naked_fallback_only = !self.preset_mode.auto_apply();

        let ext_gen = crate::fallback_guard::external_apply_gen();
        let ext_changed = ext_gen != self.watchdog_last_ext_gen;
        let last_ext_ms = crate::fallback_guard::last_external_apply_ms();
        let ext_streaming_window =
            last_ext_ms != 0 && now.saturating_sub(last_ext_ms) <= 3_000;
        let in_post_transition =
            self.watchdog_was_in_transition || now <= self.watchdog_post_transition_until_ms;
        let just_exited = in_post_transition;
        if !ext_changed
            && !self.watchdog_was_in_transition
            && now.saturating_sub(self.watchdog_last_poll_ms)
                < if in_post_transition || ext_streaming_window { 250 } else { 1_500 }
        {
            return;
        }
        self.watchdog_was_in_transition = false;
        self.watchdog_last_ext_gen = ext_gen;
        self.watchdog_last_poll_ms = now;

        let Ok(who) = me.entity().handle() else { return };
        let Ok(model) = me.model() else { return };
        let Some(slot) = self.active_lead_slot(model) else { return };
        crate::fallback_guard::publish_lead_ped(slot, addr);
        if self.last.as_ref().is_some_and(|(j, until)| j.who == who && now < *until) {
            return;
        }
        let Some(current_items) = Self::snapshot_outfit_items(g, &me) else { return };
        let keep_anchor = !naked_fallback_only && self.sliders.keep_anchor_accessory;
        let ext_outfit_mod = crate::fallback_guard::external_outfit_mod_active();
        let mut wd = core::mem::take(&mut self.fallback_watchdog);
        let had_before = wd.has_baseline(slot);
        let action = wd.evaluate(
            slot,
            model.hash(),
            &current_items,
            catalog_ready,
            ext_gen,
            just_exited,
            ext_outfit_mod,
            naked_fallback_only,
            now,
            keep_anchor,
            |h| self.piece_kind_of(h),
            |h| self.is_identity_hash(h),
        );
        if !had_before && wd.has_baseline(slot) {
            viper::log!(
                "fallback_guard: watchdog active (slot={slot}, items={}, live_catalog={live_catalog_count}, indexed={}, off_mode={naked_fallback_only})",
                current_items.len(),
                self.pieces.len(),
            );
        }
        self.fallback_watchdog = wd;
        match action {
            Some(crate::fallback_guard::FallbackAction::AttachAnchor) => {
                let mut target = current_items.clone();
                if let Some(anchor) = self.ensure_anchor_on_target(g, who, &current_items, &mut target) {
                    viper::log!(
                        "fallback_guard: fast 250ms anchor {:08X}:{:08X} attached (model={:016X}, ext={ext_changed}, exit={just_exited}, ext_mod={ext_outfit_mod})",
                        anchor.hash,
                        anchor.variant,
                        model.hash(),
                    );
                    let _ = self.change_from_restore_silent(
                        g,
                        who,
                        &current_items,
                        target,
                        String::from("Kept anti-reset anchor accessory"),
                        None,
                    );
                }
            }
            Some(crate::fallback_guard::FallbackAction::RestoreLastValid(mut saved)) => {
                if !naked_fallback_only {
                    let _ = self.ensure_anchor_on_target(g, who, &current_items, &mut saved);
                }
                viper::log!(
                    "fallback_guard: blocked sudden fallback outfit swap on slot={slot} (restoring {} items, ext={ext_changed}, exit={just_exited}, ext_mod={ext_outfit_mod}, off_mode={naked_fallback_only})",
                    saved.len(),
                );
                let _ = self.change_from_restore_silent(
                    g,
                    who,
                    &current_items,
                    saved,
                    String::from("Restored outfit after forced fallback"),
                    None,
                );
            }
            None => {}
        }
    }
}

/// Why a name can't be used, if it can't.
fn refuse(g: &Game<'_>, at: &str, name: &str) -> Option<&'static str> {
    if name.is_empty() {
        Some("Type a name first")
    } else if reserved(name) {
        Some("Windows keeps that name for itself")
    } else if file(at).len() > LONGEST || at.split('/').count() > DEEP {
        Some("The names are too long, or the folders too deep")
    } else if taken(g, at) || at.eq_ignore_ascii_case(LAUNCHER) {
        Some("That name is taken")
    } else {
        None
    }
}

/// Names Windows uses for devices.
fn reserved(name: &str) -> bool {
    let n = name.split('.').next().unwrap_or(name).trim().to_uppercase();
    let port = n.len() == 4 && (n.starts_with("COM") || n.starts_with("LPT")) && n.ends_with(|c: char| c.is_ascii_digit());
    port || ["CON", "PRN", "AUX", "NUL"].contains(&n.as_str())
}

fn move_folder(g: &Game<'_>, from: &str, to: &str) -> Result<()> {
    let (mut folders, mut presets) = (alloc::vec![from.to_string()], Vec::new());
    walk(g, from, 0, &mut folders, &mut presets);
    let new = |p: &str| format!("{to}{}", &p[from.len()..]);
    if folders.iter().chain(&presets).any(|p| file(&new(p)).len() > LONGEST) {
        return Err(Error::Refused("the names are too long"));
    }
    // Everything is copied before anything is deleted.
    for p in &presets {
        g.write_mod_file(&file(&new(p)), &g.read_mod_file(&file(p))?)?;
    }
    for f in &folders {
        g.write_mod_file(&full(&join(&new(f), FOLDER)), FOLDER_TEXT)?;
    }
    for p in &presets {
        g.delete_mod_file(&file(p))?;
    }
    for f in &folders {
        let _ = g.delete_mod_file(&full(&join(f, FOLDER)));
    }
    Ok(())
}

/// The redirect each of `[Jason, Lucia]` should have: the pinned custom-model preset's model
/// (`pins`), else the NPC they became (`npcs`), else none.
pub(crate) fn redirect_wants(pins: [Option<Model>; 2], npcs: [Option<Model>; 2]) -> [Option<Model>; 2] {
    [pins[0].or(npcs[0]), pins[1].or(npcs[1])]
}

/// Protagonist slot `0` (Jason) or `1` (Lucia) of a player model, also when that protagonist
/// wears another model through a redirect (`redirects`); `last` decides when both have it.
pub(crate) fn lead_slot_of(model: Model, redirects: [Option<Model>; 2], last: usize) -> Option<usize> {
    if model == LEAD_MAN {
        Some(0)
    } else if model == LEAD_WOMAN {
        Some(1)
    } else {
        match (redirects[0] == Some(model), redirects[1] == Some(model)) {
            (true, false) => Some(0),
            (false, true) => Some(1),
            (true, true) => Some(last),
            (false, false) => None,
        }
    }
}

/// `redirects` without the ones that are an NPC the protagonist became (`npcs`).
pub(crate) fn npc_free(redirects: [Option<Model>; 2], npcs: [Option<Model>; 2]) -> [Option<Model>; 2] {
    [redirects[0].filter(|&m| npcs[0] != Some(m)), redirects[1].filter(|&m| npcs[1] != Some(m))]
}
