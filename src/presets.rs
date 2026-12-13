//! Presets: one file each, in folders the player makes (`presets/<folder>/<name>.txt`).
//!
//! A preset is a whole look: the character, and every piece of clothing and of the body.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use viper::menu::{Input, Menu, Page, Row};
use viper::{Error, Game, Model, Result, ScriptHandle};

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
/// cutscenes, scripted cameras, and autosaves) before auto-presets may fire.
const PIN_SETTLE_MS: u64 = 4_500;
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
    ToggleClothingOnly,
    Folder(String),
    Preset(String),
    Rename,
    Delete,
    Nothing,
}

/// Parses `preset_options.txt` into `(stored_clothing_only, last_seen_toml)`.
pub(crate) fn parse_preset_options(text: &str) -> (Option<bool>, Option<Option<bool>>) {
    let mut stored = None;
    let mut toml_seen = None;
    for line in text.trim_start_matches('\u{FEFF}').lines() {
        let Some((k, v)) = line.trim().split_once('=') else { continue };
        match k.trim() {
            "clothing_only" => match v.trim() {
                "true" | "1" | "yes" | "on" => stored = Some(true),
                "false" | "0" | "no" | "off" => stored = Some(false),
                _ => {}
            },
            "toml" => match v.trim() {
                "true" | "1" => toml_seen = Some(Some(true)),
                "false" | "0" => toml_seen = Some(Some(false)),
                "none" => toml_seen = Some(None),
                _ => {}
            },
            _ => {}
        }
    }
    (stored, toml_seen)
}

pub(crate) fn format_preset_options(clothing_only: bool, toml: Option<bool>) -> String {
    let toml_str = match toml {
        Some(true) => "true",
        Some(false) => "false",
        None => "none",
    };
    format!("clothing_only={clothing_only}\ntoml={toml_str}\n")
}

/// Resolves the effective `preset_clothing_only` flag from startup TOML and `preset_options.txt`.
/// Returns `(effective_value, should_rewrite_file)`.
pub(crate) fn resolve_preset_clothing_only(toml: Option<bool>, file_text: Option<&str>) -> (bool, bool) {
    let Some(text) = file_text else {
        return (toml.unwrap_or(false), false);
    };
    let (stored, toml_seen) = parse_preset_options(text);
    if let Some(prev_toml) = toml_seen {
        if prev_toml != toml {
            // The user changed `preset_clothing_only` in the launcher TOML since last run.
            return (toml.unwrap_or(false), true);
        }
    }
    (stored.unwrap_or_else(|| toml.unwrap_or(false)), false)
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
        let (effective, rewrite) = resolve_preset_clothing_only(self.preset_clothing_only_toml, opts.as_deref());
        self.preset_clothing_only = effective;
        if rewrite {
            self.write_preset_options(g);
        }
    }

    pub fn write_preset_options(&self, g: &Game<'_>) {
        let body = format_preset_options(self.preset_clothing_only, self.preset_clothing_only_toml);
        let _ = g.write_mod_file(OPTIONS, body.as_bytes());
    }

    pub fn set_preset_clothing_only(&mut self, g: &Game<'_>, on: bool) {
        self.preset_clothing_only = on;
        self.write_preset_options(g);
        self.last_pin_apply = 0;
        if on {
            say(g, "Presets: Clothing Only ON (keeping hair/skin/tattoos)");
        } else {
            say(g, "Presets: Clothing Only OFF (applying full presets)");
        }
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
            if self.lead_redirects[slot].take().is_some() || g.is_model_redirected(lead) {
                let _ = g.restore_model(lead);
                cleared = true;
            }
        }
        cleared
    }

    /// Ensures `ARCHETYPE_MAP` redirects match any custom-model presets pinned to Jason or Lucia.
    pub fn sync_pin_redirects(&mut self, g: &Game<'_>) {
        if self.redirects_suppressed {
            return;
        }
        for slot in 0..2 {
            let lead = if slot == 0 { LEAD_MAN } else { LEAD_WOMAN };
            let path = self.preset_pins[slot].clone();
            let want = if path.is_empty() {
                None
            } else {
                self.preset(g, &path)
                    .and_then(|p| (p.model != 0 && p.model != lead.hash()).then_some(Model::from_hash(p.model)))
            };
            self.set_lead_redirect(g, slot, want);
        }
    }

    /// Maps the current player model back to protagonist slot `0` (Jason) or `1` (Lucia),
    /// including when that protagonist was spawned natively through an active archetype redirect.
    pub fn active_lead_slot(&self, model: Model) -> Option<usize> {
        if model == LEAD_MAN {
            Some(0)
        } else if model == LEAD_WOMAN {
            Some(1)
        } else if self.lead_redirects[0] == Some(model) && self.lead_redirects[1] != Some(model) {
            Some(0)
        } else if self.lead_redirects[1] == Some(model) && self.lead_redirects[0] != Some(model) {
            Some(1)
        } else if self.lead_redirects[0] == Some(model) && self.lead_redirects[1] == Some(model) {
            Some(self.last_lead_slot)
        } else {
            None
        }
    }

    fn preset(&self, g: &Game<'_>, path: &str) -> Option<Preset> {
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
                    Row::toggle("Presets: Clothing Only (Keep Hair/Skin/Tattoos)", self.preset_clothing_only).description(
                        "On: applying or auto-restoring a preset on the same character changes only clothes/accessories and keeps your current hair, skin, face, body, and tattoos. Off: loads the full preset.",
                    ),
                    To::ToggleClothingOnly,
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
            To::ToggleClothingOnly => {}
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

    pub fn folder_toggle(&mut self, g: &Game<'_>, _menu: &mut Menu, level: usize, row: usize, on: bool) -> Result<()> {
        let Some(to) = self.levels.get(level).and_then(|l| l.rows.get(row)).cloned() else { return Ok(()) };
        if matches!(to, To::ToggleClothingOnly) {
            self.set_preset_clothing_only(g, on);
        }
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
        g.ask_text("Preset name", &suggested, move |g, answer| {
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

    /// Saves everything the player looks like now, including explicit body & genital hair state.
    fn save_to(&mut self, g: &Game<'_>, path: &str) -> Result<()> {
        let _ = self.load(g);
        self.read_body_hair(g);
        let model = self.subject(g)?.model()?.hash();
        let (who, mut items) = self.current(g)?;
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
        // The character wears it now.
        self.note_applied(g, who, path, &items);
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
        g.ask_text("Folder name", &suggested, move |g, answer| {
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
        g.ask_text("Folder name", &was, move |g, answer| {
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
        } else if self.preset_clothing_only {
            "Clothing Only is ON: puts on clothes/accessories while keeping your current hair, skin, face, body, and tattoos (full body still loads when changing character model)."
        } else {
            "Loads everything: the character, all clothes and the whole body."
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
                self.pin_paused_for = None;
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
                g.ask_text("Preset name", &was, move |g, answer| {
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

    /// Loads everything in a preset. One from the launcher has only clothes.
    fn wear(&mut self, g: &Game<'_>, p: Preset) -> Result<()> {
        self.redirects_suppressed = false;
        let _ = self.load(g);
        self.read_body_hair(g);
        let model = self.subject(g)?.model()?.hash();
        if p.model == 0 {
            let (who, now) = self.current(g)?;
            self.pause_pin_for_wear(g, who, model, &p);
            let mut items = if self.preset_clothing_only {
                self.merge_preset_clothing_only(&now, &p.items)
            } else {
                self.redress(&now, &p.items)
            };
            if let Some(saved_hair) = self.body_hair.get(model).cloned() {
                if let Some(updated) = body_hair::apply_to_items(&items, &saved_hair, |h| self.piece_kind_of(h), &[]) {
                    items = updated;
                }
            }
            self.change_to(g, who, &now, items, format!("Wearing preset: {}", p.name), Some(p.path.clone()));
            return Ok(());
        }
        if p.model == model {
            let (who, now) = self.current(g)?;
            self.pause_pin_for_wear(g, who, model, &p);
            let (items, msg) = if self.preset_clothing_only && self.has_identity_items(&now) {
                let mut merged = self.merge_preset_clothing_only(&now, &p.items);
                if let Some(saved_hair) = self.body_hair.get(model).cloned() {
                    if let Some(updated) = body_hair::apply_to_items(&merged, &saved_hair, |h| self.piece_kind_of(h), &[]) {
                        merged = updated;
                    }
                }
                (merged, format!("Wearing preset (clothing only): {}", p.name))
            } else {
                let target = body_hair::apply_to_items(&p.items, &p.body_hair, |h| self.piece_kind_of(h), &[])
                    .unwrap_or_else(|| p.items.clone());
                self.sync_body_hair_from_preset(g, model, &p);
                (target, format!("Wearing preset: {}", p.name))
            };
            self.change_to(g, who, &now, items, msg, Some(p.path.clone()));
            return Ok(());
        }
        // The player's own character is brought back rather than made anew.
        let lead = p.model == LEAD_MAN.hash() || p.model == LEAD_WOMAN.hash();
        if self.other.is_none() && lead {
            let lead_slot = if p.model == LEAD_MAN.hash() { 0 } else { 1 };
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
        self.pin_paused_for = (!same).then_some(who);
    }

    /// Checks one protagonist ped (either the active player or the nearby non-played partner)
    /// against its pinned preset and re-applies it if the outfit drifted (or swaps the active
    /// player to the preset's custom ped model if pinned to a non-lead model such as an NPC).
    /// Returns `true` if a restore or model-swap job was started.
    fn try_restore_pin(&mut self, g: &Game<'_>, ped: &viper::Ped<'_>, model: Model, slot: usize, is_partner: bool) -> bool {
        let path = self.preset_pins[slot].clone();
        if path.is_empty() {
            return false;
        }
        let Some(p) = self.preset(g, &path) else { return false };
        let Ok(who) = ped.entity().handle() else { return false };
        if self.pin_paused_for == Some(who) {
            return false;
        }
        if self.last.as_ref().is_some_and(|(j, until)| j.who == who && g.now_ms() < *until) {
            return false;
        }
        let Ok(o) = viper::appearance::Outfit::of(g, ped) else { return false };
        let current_items = o.items(g);
        o.release(g);
        // Lead peds may report 0-1 items briefly while their default outfit streams in;
        // natively redirected NPC peds can legitimately have 0 items until dressed.
        let is_lead = model == LEAD_MAN || model == LEAD_WOMAN;
        if is_lead && current_items.len() <= 1 {
            return false;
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
        if (p.model == 0 || self.preset_clothing_only || !p.body_hair.is_empty() || has_saved_hair) && self.load(g).is_err() {
            return false;
        }
        let refused: &[viper::appearance::Item] = self.refused.iter().find(|r| r.0 == who).map_or(&[], |r| r.1.as_slice());
        let target = if p.model == 0 {
            let mut merged = if self.preset_clothing_only {
                self.merge_preset_clothing_only(&current_items, &p.items)
            } else {
                self.redress(&current_items, &p.items)
            };
            if let Some(saved_hair) = self.body_hair.get(model.hash()) {
                if let Some(updated) = body_hair::apply_to_items(&merged, saved_hair, |h| self.piece_kind_of(h), refused) {
                    merged = updated;
                }
            }
            merged
        } else if self.preset_clothing_only && self.has_identity_items(&current_items) {
            let mut merged = self.merge_preset_clothing_only(&current_items, &p.items);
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
            self.note_if_new(g, who, &path, &current_items);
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
        self.change_from_restore(g, who, &current_items, target, msg, Some(path))
    }

    /// Re-applies this character's persisted body/genital hair choices (`body_hair.txt`) if the
    /// game reverted them on startup, save load, or character switch. Touches ONLY customized
    /// body/genital hair kinds, leaving all clothing and other slots intact so it coexists cleanly
    /// with `Outfit Tools`.
    fn try_restore_body_hair(&mut self, g: &Game<'_>, ped: &viper::Ped<'_>, model: Model, is_partner: bool) -> bool {
        let Some(saved_hair) = self.body_hair.get(model.hash()).cloned() else {
            return false;
        };
        let Ok(who) = ped.entity().handle() else { return false };
        if self.last.as_ref().is_some_and(|(j, until)| j.who == who && g.now_ms() < *until) {
            return false;
        }
        let Ok(o) = viper::appearance::Outfit::of(g, ped) else { return false };
        let current_items = o.items(g);
        o.release(g);
        let is_lead = model == LEAD_MAN || model == LEAD_WOMAN;
        if is_lead && current_items.len() <= 1 {
            return false;
        }
        if self.load(g).is_err() {
            return false;
        }
        let refused: &[viper::appearance::Item] = self.refused.iter().find(|r| r.0 == who).map_or(&[], |r| r.1.as_slice());
        let Some(target) = body_hair::apply_to_items(&current_items, &saved_hair, |h| self.piece_kind_of(h), refused) else {
            return false;
        };
        self.last_pin_apply = 3; // 3 * 1.5s = 4.5s cooldown
        viper::log!(
            "appearance: restoring {} body/genital hair for {:016X} ({} kind(s))",
            if is_partner { "partner" } else { "player" },
            model.hash(),
            saved_hair.len(),
        );
        let msg = if is_partner {
            String::from("Restored partner body/genital hair")
        } else {
            String::from("Restored body/genital hair")
        };
        self.change_from_restore(g, who, &current_items, target, msg, None)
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
        if !pos_ok
            || g.cutscene_active()
            || g.cameras_rendering()
            || viper::stats::is_saving(g)
        {
            self.pin_seen_who = None;
            self.pin_seen_since = 0;
            return;
        }

        let now = g.now_ms();
        if self.pin_seen_who != Some(who) {
            if self.pin_seen_who.is_some() {
                // Another character (or the same one after a save load): pins apply again.
                self.pin_paused_for = None;
            }
            self.pin_seen_who = Some(who);
            self.pin_seen_since = now;
            return;
        }
        if now.saturating_sub(self.pin_seen_since) < PIN_SETTLE_MS {
            return;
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
        self.sync_pin_redirects(g);
        if self.preset_pins[0].is_empty() && self.preset_pins[1].is_empty() && self.body_hair.is_empty() {
            return;
        }
        if self.last_pin_apply > 0 {
            self.last_pin_apply -= 1;
            return;
        }
        let Ok(model) = me.model() else { return };
        let Some(slot) = self.active_lead_slot(model) else {
            let _ = self.try_restore_body_hair(g, &me, model, false);
            return;
        };
        self.last_lead_slot = slot;
        // Switching to a different protagonist ped clears the prior auto-swap guard so
        // switching back later re-applies the custom-model pin.
        if self.pin_swapped_from.is_some_and(|prev| prev != who) {
            self.pin_swapped_from = None;
        }
        if self.try_restore_pin(g, &me, model, slot, false) {
            return;
        }
        let pin_missing = !self.preset_pins[slot].is_empty() && self.preset(g, &self.preset_pins[slot]).is_none();
        if self.preset_pins[slot].is_empty() || self.pin_paused_for == Some(who) || pin_missing {
            if self.try_restore_body_hair(g, &me, model, false) {
                return;
            }
        }
        // Also keep the non-played partner protagonist (e.g. when called while solo or after edits)
        // in their pinned preset or saved body/genital hair without waiting for a character switch.
        let other_slot = 1 - slot;
        let other_lead = if other_slot == 0 { LEAD_MAN } else { LEAD_WOMAN };
        let other_model = self.lead_redirects[other_slot].unwrap_or(other_lead);
        let need_other_pin = !self.preset_pins[other_slot].is_empty();
        let need_other_hair = self.body_hair.get(other_model.hash()).is_some();
        if !need_other_pin && !need_other_hair {
            return;
        }
        let me_handle = Some(who);
        for ped in g.peds() {
            if !ped.is_alive() {
                continue;
            }
            if ped.entity().handle().ok() == me_handle {
                continue;
            }
            if ped.model().ok() == Some(other_model) {
                if !need_other_pin || !self.try_restore_pin(g, &ped, other_model, other_slot, true) {
                    if !need_other_pin {
                        let _ = self.try_restore_body_hair(g, &ped, other_model, true);
                    }
                }
                break;
            }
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
