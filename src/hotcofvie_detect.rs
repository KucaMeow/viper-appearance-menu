//! Hot-CofVIe detection that works on every runtime, VISE included (the same rules as the BBC pack's
//! `hotcofvie_detect`).
//!
//! Hot-CofVIe 1.1+ is a VISE plugin only (`hotcofvie.asi`, entry `vise_plugin_init`). VISE alone is NOT
//! Hot-CofVIe: with VISE but no `hotcofvie.asi`, Appearance Menu hooks the pose update at once as usual.
//!
//! Two signals, either one is enough:
//! 1. Live: a loaded module named `hotcofvie*` (the plugin itself, or VISE's hot-reload shadow copy
//!    `plugins\.vise-hot\hotcofvie.<gen>.<pid>.asi`, whose name never equals `hotcofvie.asi`), or a
//!    Hot-CofVIe core copy (`...\hotcofvie\runtime\core-<n>.dll`).
//! 2. Installed: `hotcofvie.asi` sits in the plugins folder of a VISE install. The VISE root is the folder
//!    of the loaded `vise_core.dll`, or a runner folder that holds `vise_core.dll` (VISE may load its
//!    plugins after this check runs). The plugins folder is `vise.ini`'s `plugins_dir` (section `[vise]`),
//!    else `plugins`, exactly as VISE reads it. VISE loads every `*.asi` there, so the file means it runs.
//!
//! The pure parts take paths as text; the game side (`height::runtime`) hands in the loaded modules,
//! the runner folders and file access.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// `vise.ini`'s `plugins_dir`, read the way VISE reads it: `key = value` lines in `[vise]` (or before any
/// section), `#`/`;` comments, only a safe relative subfolder. Anything else falls back to `plugins`.
pub fn vise_plugins_dir(ini: &str) -> String {
    let mut in_vise = true;
    let mut found: Option<String> = None;
    for raw in ini.lines() {
        let line = raw.split(['#', ';']).next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_vise = line[1..line.len() - 1].trim().eq_ignore_ascii_case("vise");
            continue;
        }
        if !in_vise {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else { continue };
        if k.trim().eq_ignore_ascii_case("plugins_dir") {
            let v = v.trim().trim_matches('"').trim_matches('\'').trim();
            if is_safe_relative_subdir(v) {
                found = Some(v.to_owned());
            }
        }
    }
    found.unwrap_or_else(|| "plugins".to_owned())
}

fn is_safe_relative_subdir(v: &str) -> bool {
    !v.is_empty()
        && !v.starts_with(['/', '\\'])
        && !v.contains(':')
        && v.split(['/', '\\']).all(|c| !c.is_empty() && c != "." && c != "..")
}

fn norm(path: &str) -> String {
    path.replace('/', "\\")
}

fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or("")
}

fn parent(path: &str) -> Option<&str> {
    let p = path.trim_end_matches(['\\', '/']);
    p.rfind(['\\', '/']).map(|i| &p[..i]).filter(|d| !d.is_empty())
}

/// Whether a loaded module's full path is Hot-CofVIe's (see the module docs).
pub fn is_hotcofvie_module_path(path: &str) -> bool {
    let lower = norm(path).to_ascii_lowercase();
    file_name(&lower).starts_with("hotcofvie") || lower.contains("\\hotcofvie\\runtime\\core-")
}

/// The plugins folder Hot-CofVIe runs from, from its loaded module: the module's folder without VISE's
/// `.vise-hot` shadow folder, or for a core copy the folder above `hotcofvie\runtime`.
pub fn plugins_dir_of_module(path: &str) -> Option<String> {
    let p = norm(path);
    let lower = p.to_ascii_lowercase();
    if let Some(i) = lower.find("\\hotcofvie\\runtime\\core-") {
        return Some(p[..i].to_owned()).filter(|d| !d.is_empty());
    }
    let dir = parent(&p)?;
    if file_name(dir).eq_ignore_ascii_case(".vise-hot") {
        return parent(dir).map(ToOwned::to_owned);
    }
    Some(dir.to_owned())
}

/// What found Hot-CofVIe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    /// A loaded module (full path).
    Loaded(String),
    /// `hotcofvie.asi` in a VISE install's plugins folder (full path).
    Installed(String),
}

impl Found {
    /// The plugins folder Hot-CofVIe runs from (its log is `<this>\hotcofvie\hotcofvie.log`).
    pub fn plugins_dir(&self) -> Option<String> {
        match self {
            Found::Loaded(m) => plugins_dir_of_module(m),
            Found::Installed(asi) => parent(asi).map(ToOwned::to_owned),
        }
    }
}

/// `Some(plugin path)` when `vise_root` is a VISE install whose plugins folder holds `hotcofvie.asi`.
pub fn installed_in_vise_root(
    vise_root: &str,
    exists: &dyn Fn(&str) -> bool,
    read: &dyn Fn(&str) -> Option<String>,
) -> Option<String> {
    let root = vise_root.trim_end_matches(['\\', '/']);
    let ini = read(&format!("{root}\\vise.ini")).unwrap_or_default();
    let asi = format!("{root}\\{}\\hotcofvie.asi", vise_plugins_dir(&ini));
    exists(&asi).then_some(asi)
}

/// Looks for Hot-CofVIe (see the module docs): `modules` are the loaded modules' full paths, `runner_dirs`
/// folders that may hold a VISE install (the game's folder and the one above it). `None`: not there; VISE
/// alone counts as not there.
pub fn detect(
    modules: &[String],
    runner_dirs: &[String],
    exists: &dyn Fn(&str) -> bool,
    read: &dyn Fn(&str) -> Option<String>,
) -> Option<Found> {
    if let Some(m) = modules.iter().find(|m| is_hotcofvie_module_path(m)) {
        return Some(Found::Loaded(m.clone()));
    }
    let mut roots: Vec<String> = Vec::new();
    for m in modules {
        if file_name(m).eq_ignore_ascii_case("vise_core.dll") {
            if let Some(d) = parent(m) {
                roots.push(d.to_owned());
            }
        }
    }
    for d in runner_dirs {
        let d = d.trim_end_matches(['\\', '/']);
        if !d.is_empty()
            && exists(&format!("{d}\\vise_core.dll"))
            && !roots.iter().any(|r| r.eq_ignore_ascii_case(d))
        {
            roots.push(d.to_owned());
        }
    }
    roots.iter().find_map(|r| installed_in_vise_root(r, exists, read)).map(Found::Installed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::collections::BTreeMap;
    use alloc::string::ToString;
    use alloc::vec;
    use core::cell::RefCell;

    #[test]
    fn plugins_dir_default_and_override() {
        assert_eq!(vise_plugins_dir(""), "plugins");
        assert_eq!(vise_plugins_dir("[vise]\nplugins_dir = mods\\asi ; mine\n"), "mods\\asi");
        assert_eq!(vise_plugins_dir("plugins_dir=\"extra\"\n[luau]\nplugins_dir = nope\n"), "extra");
        assert_eq!(vise_plugins_dir("[vise]\nplugins_dir = ..\\up\n"), "plugins");
        assert_eq!(vise_plugins_dir("[vise]\nplugins_dir = C:\\abs\n"), "plugins");
    }

    #[test]
    fn module_names() {
        assert!(is_hotcofvie_module_path(r"D:\vodka\plugins\hotcofvie.asi"));
        assert!(is_hotcofvie_module_path(r"D:\vodka\plugins\.vise-hot\HotCofVIe.3.4120.asi"));
        assert!(is_hotcofvie_module_path(r"D:\vodka\plugins\hotcofvie\runtime\core-2.dll"));
        assert!(!is_hotcofvie_module_path(r"D:\vodka\vise_core.dll"));
        assert!(!is_hotcofvie_module_path(r"D:\vodka\plugins\vise-luau.asi"));
        assert!(!is_hotcofvie_module_path(r"D:\vodka\xinput1_4.dll"));
    }

    #[test]
    fn plugins_dir_from_the_loaded_module() {
        assert_eq!(plugins_dir_of_module(r"D:\vodka\plugins\hotcofvie.asi").as_deref(), Some(r"D:\vodka\plugins"));
        assert_eq!(
            plugins_dir_of_module(r"D:\vodka\plugins\.vise-hot\hotcofvie.3.4120.asi").as_deref(),
            Some(r"D:\vodka\plugins")
        );
        assert_eq!(
            plugins_dir_of_module(r"D:\vodka\custom\hotcofvie\runtime\core-2.dll").as_deref(),
            Some(r"D:\vodka\custom")
        );
        assert_eq!(
            Found::Installed(String::from(r"D:\vodka\plugins\hotcofvie.asi")).plugins_dir().as_deref(),
            Some(r"D:\vodka\plugins")
        );
    }

    /// A pretend disk: lower-cased path -> file contents.
    struct Disk(RefCell<BTreeMap<String, String>>);

    impl Disk {
        fn put(&self, p: &str, s: &str) {
            self.0.borrow_mut().insert(p.to_ascii_lowercase(), s.to_string());
        }
        fn mv(&self, from: &str, to: &str) {
            let v = self.0.borrow_mut().remove(&from.to_ascii_lowercase()).unwrap();
            self.0.borrow_mut().insert(to.to_ascii_lowercase(), v);
        }
        fn has(&self, p: &str) -> bool {
            self.0.borrow().contains_key(&p.to_ascii_lowercase())
        }
        fn get(&self, p: &str) -> Option<String> {
            self.0.borrow().get(&p.to_ascii_lowercase()).cloned()
        }
    }

    #[test]
    fn vise_alone_is_not_hotcofvie() {
        let disk = Disk(RefCell::new(BTreeMap::new()));
        let (exists, read) = (|p: &str| disk.has(p), |p: &str| disk.get(p));
        let root = r"D:\vodka";
        disk.put(r"D:\vodka\vise_core.dll", "x");
        disk.put(r"D:\vodka\plugins\vise-menu.asi", "x");
        assert_eq!(installed_in_vise_root(root, &exists, &read), None);
        disk.put(r"D:\vodka\plugins\hotcofvie.asi", "x");
        assert!(installed_in_vise_root(root, &exists, &read).is_some());
        disk.put(r"D:\vodka\vise.ini", "[vise]\nplugins_dir = custom\n");
        assert_eq!(installed_in_vise_root(root, &exists, &read), None);
        disk.mv(r"D:\vodka\plugins\hotcofvie.asi", r"D:\vodka\custom\hotcofvie.asi");
        assert!(installed_in_vise_root(root, &exists, &read).is_some());
    }

    #[test]
    fn detect_by_module_install_or_neither() {
        let disk = Disk(RefCell::new(BTreeMap::new()));
        let (exists, read) = (|p: &str| disk.has(p), |p: &str| disk.get(p));
        let vise = vec![String::from(r"D:\vodka\vise_core.dll"), String::from(r"D:\vodka\game.exe")];
        disk.put(r"D:\vodka\vise_core.dll", "x");
        // VISE loaded, no Hot-CofVIe anywhere.
        assert_eq!(detect(&vise, &[], &exists, &read), None);
        // A hot-reload shadow copy is loaded: found, and its plugins folder is the real one.
        let mut hot = vise.clone();
        hot.push(String::from(r"D:\vodka\plugins\.vise-hot\hotcofvie.7.991.asi"));
        let f = detect(&hot, &[], &exists, &read).unwrap();
        assert!(matches!(f, Found::Loaded(_)));
        assert_eq!(f.plugins_dir().as_deref(), Some(r"D:\vodka\plugins"));
        // Installed but VISE not loaded yet: found through the runner folder that holds vise_core.dll.
        disk.put(r"D:\vodka\plugins\hotcofvie.asi", "x");
        let game_only = vec![String::from(r"D:\vodka\game.exe")];
        assert_eq!(
            detect(&game_only, &[String::from(r"D:\vodka\")], &exists, &read),
            Some(Found::Installed(String::from(r"D:\vodka\plugins\hotcofvie.asi")))
        );
        // A runner folder without VISE does not count, even with a stray hotcofvie.asi.
        disk.put(r"E:\other\plugins\hotcofvie.asi", "x");
        assert_eq!(detect(&[], &[String::from(r"E:\other")], &exists, &read), None);
    }
}
