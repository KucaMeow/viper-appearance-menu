//! Which preset a character wears now ("Current preset" in the menu).
//!
//! Every time a preset is put on (Wear, a preset hotkey, a kept preset coming back after a switch
//! or a save load), the pieces the game actually put on are noted with the preset's folder path and
//! the character's model, in `preset_current.txt`. The menu then compares what the character wears
//! now with those notes: the same pieces are that preset, whatever happened in between (a save
//! load, a character switch, the game restarting). A changed piece makes it "changed since".

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use viper::appearance::Item;
use viper::{Game, ScriptHandle};

use crate::Wardrobe;

const FILE: &str = "preset_current.txt";
/// Notes kept: one per model.
const KEEP: usize = 48;
/// The longest detail shown next to "Current preset"; a longer path keeps its end.
const SHORT: usize = 44;

/// A preset that was put on a character.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Applied {
    /// The preset's path under `presets` (folders joined with `/`).
    pub path: String,
    pub model: u64,
    /// What the game put on (refused pieces left out).
    pub items: Vec<Item>,
    /// The ped it was put on, in this session.
    pub who: Option<ScriptHandle>,
}

/// What the menu says about the character it is open for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    /// Wears exactly this preset.
    On(String),
    /// Was given this preset in this session; something was changed since.
    Changed(String),
    /// Wears none of the presets noted for this character (the last one is given, if any).
    None(Option<String>),
}

/// The same pieces, in any order.
pub fn same(a: &[Item], b: &[Item]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut x: Vec<(u32, u32)> = a.iter().map(|i| (i.hash, i.variant)).collect();
    let mut y: Vec<(u32, u32)> = b.iter().map(|i| (i.hash, i.variant)).collect();
    x.sort_unstable();
    y.sort_unstable();
    x == y
}

/// `model \t path \t HASH:STYLE,...` per line.
pub fn parse(text: &str) -> Vec<Applied> {
    text.trim_start_matches('\u{FEFF}')
        .lines()
        .filter_map(|l| {
            let mut f = l.splitn(3, '\t');
            let model = u64::from_str_radix(f.next()?.trim(), 16).ok()?;
            let path = f.next()?.trim().to_string();
            let items = f
                .next()
                .unwrap_or("")
                .split(',')
                .filter_map(|i| {
                    let (h, v) = i.trim().split_once(':')?;
                    Some(Item { hash: u32::from_str_radix(h, 16).ok()?, variant: u32::from_str_radix(v, 16).ok()? })
                })
                .collect();
            (!path.is_empty()).then_some(Applied { path, model, items, who: None })
        })
        .collect()
}

pub fn format(list: &[Applied]) -> String {
    let mut out = String::new();
    for a in list {
        let items: Vec<String> = a.items.iter().map(|i| format!("{:08X}:{:08X}", i.hash, i.variant)).collect();
        out.push_str(&format!("{:016X}\t{}\t{}\n", a.model, a.path, items.join(",")));
    }
    out
}

/// Notes `new` first; it takes the place of an older note for the same model.
pub fn note(list: &mut Vec<Applied>, new: Applied) {
    list.retain(|a| a.model != new.model);
    list.insert(0, new);
    list.truncate(KEEP);
}

/// The status of a character (`who`, `model`) that wears `now`.
pub fn status(list: &[Applied], who: ScriptHandle, model: u64, now: &[Item]) -> Status {
    if let Some(a) = list.iter().find(|a| a.model == model && same(&a.items, now)) {
        return Status::On(a.path.clone());
    }
    match list.iter().find(|a| a.model == model) {
        Some(a) if a.who == Some(who) => Status::Changed(a.path.clone()),
        Some(a) => Status::None(Some(a.path.clone())),
        None => Status::None(None),
    }
}

/// `a/b/c` as shown: `a / b / c`.
pub fn shown(path: &str) -> String {
    path.replace('/', " / ")
}

/// The path, at most [`SHORT`] characters: a longer one keeps its end (the preset's own name).
pub fn short(path: &str) -> String {
    let s = shown(path);
    let n = s.chars().count();
    if n <= SHORT {
        return s;
    }
    let tail: String = s.chars().skip(n - (SHORT - 1)).collect();
    format!("…{tail}")
}

impl Wardrobe {
    fn read_applied(&mut self, g: &Game<'_>) {
        if core::mem::replace(&mut self.applied_read, true) {
            return;
        }
        let text = g.read_mod_text(FILE).unwrap_or_default();
        // Notes made earlier in this session (before the file was read) stay first.
        for a in parse(&text) {
            if !self.applied.iter().any(|b| b.model == a.model) {
                self.applied.push(a);
            }
        }
        self.applied.truncate(KEEP);
    }

    /// A preset (`path`) was put on `who`: the game put on `items`.
    pub(crate) fn note_applied(&mut self, g: &Game<'_>, who: ScriptHandle, path: &str, items: &[Item]) {
        if path.is_empty() {
            return;
        }
        let Some(model) = g.ped_from_handle(who).and_then(|p| p.model().ok()) else { return };
        self.read_applied(g);
        let new = Applied { path: path.to_string(), model: model.hash(), items: items.to_vec(), who: Some(who) };
        if self.applied.first() == Some(&new) {
            return;
        }
        note(&mut self.applied, new);
        let _ = g.write_mod_file(FILE, format(&self.applied).as_bytes());
        viper::log!("appearance: current preset of {:016X}: {path}", model.hash());
    }

    /// A kept preset found already on `who` (after a save load or a switch): noted, if it isn't.
    pub(crate) fn note_if_new(&mut self, g: &Game<'_>, who: ScriptHandle, path: &str, items: &[Item]) {
        let Some(model) = g.ped_from_handle(who).and_then(|p| p.model().ok()) else { return };
        self.read_applied(g);
        let known = self.applied.iter().any(|a| a.model == model.hash() && a.path == path && same(&a.items, items));
        if !known {
            self.note_applied(g, who, path, items);
        }
    }

    /// Paths of presets that moved (`None`: deleted).
    pub(crate) fn applied_follow(&mut self, g: &Game<'_>, from: &str, to: Option<&str>) {
        self.read_applied(g);
        let before = self.applied.len();
        let mut changed = false;
        self.applied.retain_mut(|a| {
            let rest = if a.path == from { Some("") } else { a.path.strip_prefix(from).filter(|r| r.starts_with('/')) };
            match (rest, to) {
                (None, _) => true,
                (Some(_), None) => false,
                (Some(r), Some(t)) => {
                    a.path = format!("{t}{r}");
                    changed = true;
                    true
                }
            }
        });
        if changed || self.applied.len() != before {
            let _ = g.write_mod_file(FILE, format(&self.applied).as_bytes());
        }
    }

    /// What the character the menu is for wears now (or has staged if offline).
    pub(crate) fn preset_status(&mut self, g: &Game<'_>) -> Status {
        self.read_applied(g);
        if let Some(slot) = self.offline_slot {
            if let Some(path) = self.profiles.leads[slot].staged.preset.clone() {
                return Status::On(path);
            }
            let model = self.lead_model_for(slot).hash();
            if let Ok(now) = self.target_items(g) {
                if !now.is_empty() {
                    if let Some(a) = self.applied.iter().find(|a| a.model == model && same(&a.items, &now)) {
                        return Status::On(a.path.clone());
                    }
                }
            }
            return Status::None(self.applied.iter().find(|a| a.model == model).map(|a| a.path.clone()));
        }
        let Ok(me) = self.subject(g) else { return Status::None(None) };
        let Ok(model) = me.model() else { return Status::None(None) };
        let Ok((who, now)) = self.current(g) else { return Status::None(None) };
        status(&self.applied, who, model.hash(), &now)
    }

    /// The "Current preset" row's detail and description.
    pub(crate) fn status_text(&mut self, g: &Game<'_>) -> (String, String, Option<String>) {
        let status = self.preset_status(g);
        viper::log!("appearance: current preset: {status:?}");
        match status {
            Status::On(p) => (
                short(&p),
                format!("Wearing preset: {}. Choose to open it.", shown(&p)),
                Some(p),
            ),
            Status::Changed(p) => (
                format!("{} (changed)", short(&p)),
                format!("Last preset put on: {}. Something was changed since. Choose to open it.", shown(&p)),
                Some(p),
            ),
            Status::None(Some(p)) => (
                String::from("none"),
                format!("Not wearing a saved preset. Last one put on this character: {}. Choose to open it.", shown(&p)),
                Some(p),
            ),
            Status::None(None) => (
                String::from("none"),
                String::from("Not wearing a saved preset. Wear one and its folder path shows here."),
                None,
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn it(h: u32, v: u32) -> Item {
        Item { hash: h, variant: v }
    }

    #[test]
    fn notes_round_trip_and_one_per_model() {
        let mut l = Vec::new();
        note(&mut l, Applied { path: "female peds/woman worker/054/01".into(), model: 7, items: vec![it(1, 2)], who: None });
        note(&mut l, Applied { path: "x".into(), model: 8, items: vec![], who: None });
        note(&mut l, Applied { path: "female peds/woman worker/054/06".into(), model: 7, items: vec![it(3, 4), it(5, 6)], who: None });
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].path, "female peds/woman worker/054/06");
        let back = parse(&format(&l));
        assert_eq!(back, l);
    }

    #[test]
    fn status_matches_by_pieces_in_any_order() {
        let h = ScriptHandle([5, 0]);
        let other = ScriptHandle([6, 0]);
        let l = vec![
            Applied { path: "a/b".into(), model: 7, items: vec![it(1, 0), it(2, 1)], who: Some(h) },
            Applied { path: "c".into(), model: 9, items: vec![it(1, 0)], who: None },
        ];
        assert_eq!(status(&l, h, 7, &[it(2, 1), it(1, 0)]), Status::On("a/b".into()));
        // After a save load: another ped, same pieces.
        assert_eq!(status(&l, other, 7, &[it(1, 0), it(2, 1)]), Status::On("a/b".into()));
        assert_eq!(status(&l, h, 7, &[it(1, 0), it(2, 2)]), Status::Changed("a/b".into()));
        assert_eq!(status(&l, other, 7, &[it(1, 0)]), Status::None(Some("a/b".into())));
        assert_eq!(status(&l, h, 8, &[it(1, 0)]), Status::None(None));
    }

    #[test]
    fn long_paths_keep_their_end() {
        assert_eq!(short("female peds/woman worker/054/06"), "female peds / woman worker / 054 / 06");
        let s = short("a very long folder name/another very long folder/and more/054/06");
        assert!(s.starts_with('…') && s.ends_with("054 / 06"));
        assert_eq!(s.chars().count(), SHORT);
    }
}
