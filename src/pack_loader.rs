//! What Custom packs loader has loaded: packs of own clothes and body parts. That mod loads them; this one only
//! asks it (its docs/API.md) and lists the items. Without it there are none, and it isn't asked.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use viper::{Args, Game};

const LOADER: &str = "viper_custom_packs_loader";
/// The form of the answers read here.
const VERSION: i64 = 1;

pub struct Item {
    pub hash: u32,
    /// Everything that belongs to it is in the game.
    pub ready: bool,
    pub pack: String,
    pub label: String,
    pub credit: String,
}

pub struct Pack {
    pub name: String,
    pub items: usize,
    pub state: String,
}

/// The loader's last answers.
#[derive(Default)]
pub struct Packs {
    /// The loader is installed, and speaks as this mod does.
    pub there: bool,
    pub packs: Vec<Pack>,
    pub items: Vec<Item>,
    /// How many packs with cloth or fur fit.
    pub room: Option<i64>,
}

impl Packs {
    /// Asks again. An answer that fails leaves what was known.
    pub fn ask(&mut self, g: &Game<'_>) {
        // The list of running mods, which VIper keeps: nothing is sent to anyone.
        if !g.mods().iter().any(|(name, ..)| name == LOADER) {
            *self = Self::default();
            return;
        }
        let list = |name: &str| lines(|from| g.call_export(LOADER, name, &Args::new().with(from as i64)).ok());
        let (Some(packs), Some(items)) = (list("packs"), list("items")) else {
            viper::log!("packs: Custom packs loader didn't answer, or in another form than this mod knows");
            return;
        };
        self.there = true;
        self.packs = packs.iter().filter_map(|l| pack(l)).collect();
        self.items = items.iter().filter_map(|l| item(l)).collect();
        self.room = g.call_export(LOADER, "room", &Args::new()).ok().and_then(|a| a.int(1)).filter(|&n| n >= 0);
        let ready = self.items.iter().filter(|i| i.ready).count();
        viper::log!("packs: {} packs, {} items, {ready} of them in the game", self.packs.len(), self.items.len());
    }

    pub fn item(&self, hash: u32) -> Option<&Item> {
        self.items.iter().find(|i| i.hash == hash)
    }
}

/// Opens the loader's window about room for packs. A moment later, as one menu is open at a time.
pub fn open_window(g: &Game<'_>) {
    g.after(150, |g| {
        if let Err(e) = g.call_export(LOADER, "open", &Args::new()) {
            viper::log!("packs: the loader's window didn't open: {e:?}");
        }
        Ok(())
    });
}

/// All lines of a list, which comes in parts: version, how many there are, where to go on, lines.
fn lines(ask: impl Fn(usize) -> Option<Args>) -> Option<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    loop {
        let a = ask(out.len())?;
        if a.int(0)? != VERSION {
            return None;
        }
        let (count, next) = (a.int(1)?, a.int(2)?);
        if out.len() as i64 >= count {
            return Some(out);
        }
        out.extend(a.str(3)?.split('\n').map(String::from));
        if out.len() as i64 != next {
            return None;
        }
    }
}

fn pack(line: &str) -> Option<Pack> {
    let mut f = line.split('\t');
    Some(Pack { name: f.next()?.to_string(), items: f.next()?.parse().ok()?, state: f.next()?.to_string() })
}

fn item(line: &str) -> Option<Item> {
    let mut f = line.split('\t');
    let hash = u32::from_str_radix(f.next()?, 16).ok()?;
    let ready = f.next()? == "1";
    let (pack, base, label) = (f.next()?, f.next()?, f.next()?);
    // The menu can't draw every letter: the base name then.
    let label = if crate::drawable(label) { label } else { base };
    Some(Item { hash, ready, pack: pack.to_string(), label: label.to_string(), credit: f.next().unwrap_or("").to_string() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::format;

    #[test]
    fn lists_come_in_parts() {
        let part = |from: usize| {
            let some: Vec<String> = (from..(from + 3).min(7)).map(|i| format!("line {i}")).collect();
            Some(Args::new().with(1i64).with(7i64).with((from + some.len()) as i64).with(some.join("\n").as_str()))
        };
        let all = lines(part).unwrap();
        assert_eq!((all.len(), all[6].as_str()), (7, "line 6"));
        let none = |_| Some(Args::new().with(1i64).with(0i64).with(0i64).with(""));
        assert_eq!(lines(none), Some(Vec::new()));
        // No loader, a newer one, and an answer that doesn't go on.
        assert_eq!(lines(|_| None), None);
        assert_eq!(lines(|_| Some(Args::new().with(2i64).with(0i64).with(0i64).with(""))), None);
        assert_eq!(lines(|_| Some(Args::new().with(1i64).with(9i64).with(0i64).with(""))), None);
    }

    #[test]
    fn a_line_is_an_item() {
        let i = item("04CA9DA5\t1\tsanta_hat\tsanta_000\tSanta hat\tsomeone").unwrap();
        assert_eq!((i.hash, i.ready, i.pack.as_str(), i.label.as_str(), i.credit.as_str()), (0x04CA_9DA5, true, "santa_hat", "Santa hat", "someone"));
        let i = item("B5ABDCFD\t0\tp\tmask_000\t\u{30DE}\u{30B9}\u{30AF}\t").unwrap();
        assert_eq!((i.ready, i.label.as_str()), (false, "mask_000"));
        assert!(item("nothing").is_none());
        assert_eq!(pack("santa_hat\t3\tloaded").unwrap().items, 3);
    }
}
