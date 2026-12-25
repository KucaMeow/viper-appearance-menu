//! The mod's texts in the game's language.
//!
//! The code writes its texts in English. They are translated at the very end, where a text is shown, so rows
//! can still be told apart by their labels. A table (`lang/<code>.txt`) has a line for each text: the English
//! one, a tab, and the translation. `{name}` in both stands for a part that changes; `{#}` for a number.
//! What has no line stays English: names of clothes, of presets, and the like.
//!
//! The language is the game's own (the setting `language` in the mod's settings overrides it). The game
//! keeps its languages in a table; where it is was found by VIper (crates/viper/src/language.rs).

use alloc::borrow::ToOwned;
use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicPtr, AtomicUsize, Ordering};

use crate::face_sculpt::joaat32;

struct Lang {
    /// The game's codes for it.
    codes: &'static [&'static str],
    /// Its table (`lang/<table>.txt`); English has none.
    table: &'static str,
    /// The letters the movies' own fonts don't have (`tools/cjk_glyphs.py`).
    glyphs: Option<&'static [u8]>,
}

// The tables as build.rs packs them: `ENGLISH`, and `PACKED` by name.
include!(concat!(env!("OUT_DIR"), "/lang_data.rs"));

const LANGS: &[Lang] = &[
    Lang { codes: &["en", "en-us", "en-gb"], table: "", glyphs: None },
    Lang { codes: &["fr", "fr-fr", "french"], table: "fr", glyphs: None },
    Lang { codes: &["de", "de-de", "german"], table: "de", glyphs: None },
    Lang { codes: &["it", "it-it", "italian"], table: "it", glyphs: None },
    Lang { codes: &["es", "es-es", "spanish"], table: "es", glyphs: None },
    Lang { codes: &["es-mx", "es-419", "mexican"], table: "es-mx", glyphs: None },
    Lang { codes: &["pt-br", "pt", "portuguese"], table: "pt-br", glyphs: None },
    Lang { codes: &["pl", "pl-pl", "polish"], table: "pl", glyphs: None },
    Lang { codes: &["ru", "ru-ru", "russian"], table: "ru", glyphs: None },
    Lang { codes: &["ko", "ko-kr", "korean"], table: "ko", glyphs: Some(include_bytes!("lang/ko.glyphs")) },
    Lang {
        codes: &["zh-hans", "zh-cn", "zh", "chinese", "chinesesimp"],
        table: "zh-hans",
        glyphs: Some(include_bytes!("lang/zh-hans.glyphs")),
    },
    Lang {
        codes: &["zh-hant", "zh-tw", "zh-hk", "chinesetrad"],
        table: "zh-hant",
        glyphs: Some(include_bytes!("lang/zh-hant.glyphs")),
    },
    Lang { codes: &["ja", "ja-jp", "japanese"], table: "ja", glyphs: Some(include_bytes!("lang/ja.glyphs")) },
];

impl Lang {
    /// Its table as it is in `lang/`: English, a tab, the translation.
    fn text(&self) -> Option<String> {
        let own = PACKED.iter().find(|p| p.0 == self.table)?.1;
        let (en, own) = (unpack(ENGLISH)?, unpack(own)?);
        let mut out = String::with_capacity(en.len() + own.len());
        for (en, to) in en.split('\n').zip(own.split('\n')).filter(|l| !l.1.is_empty()) {
            for s in [en, "\t", to, "\n"] {
                out.push_str(s);
            }
        }
        Some(out)
    }
}

fn unpack(packed: &[u8]) -> Option<String> {
    String::from_utf8(miniz_oxide::inflate::decompress_to_vec_with_limit(packed, 4 << 20).ok()?).ok()
}

/// The words the screen's movie has in itself.
const MOVIE_WORDS: [&str; 5] = ["Search: ", "Nothing found", "ON", "OFF", "Style"];

/// A text with parts that change: what stands between them.
struct Pattern {
    /// The pieces of the English text, and between them the names of the parts.
    pieces: Vec<&'static str>,
    names: Vec<&'static str>,
    to: &'static str,
}

struct Table {
    exact: BTreeMap<&'static str, &'static str>,
    patterns: Vec<Pattern>,
}

static NOW: AtomicUsize = AtomicUsize::new(0);
static TABLE: AtomicPtr<Table> = AtomicPtr::new(core::ptr::null_mut());

fn unescape(s: &str) -> &'static str {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        match c {
            '\\' => match it.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(o) => out.push(o),
                None => {}
            },
            c => out.push(c),
        }
    }
    Box::leak(out.into_boxed_str())
}

/// Splits `a {x} b` into its fixed pieces and the names of the parts.
fn split(s: &'static str) -> Option<(Vec<&'static str>, Vec<&'static str>)> {
    let (mut pieces, mut names, mut rest) = (Vec::new(), Vec::new(), s);
    while let Some(a) = rest.find('{') {
        let b = a + rest[a..].find('}')?;
        pieces.push(&rest[..a]);
        names.push(rest[a + 1..b].split(':').next().unwrap_or(""));
        rest = &rest[b + 1..];
    }
    pieces.push(rest);
    Some((pieces, names))
}

impl Table {
    fn read(text: &str) -> Self {
        let mut t = Table { exact: BTreeMap::new(), patterns: Vec::new() };
        let mut cut = Vec::new();
        for line in text.lines().filter(|l| !l.starts_with('#')) {
            let Some((en, to)) = line.split_once('\t') else { continue };
            let (en, to) = (unescape(en), unescape(to));
            match split(en) {
                Some((pieces, names)) if !names.is_empty() => t.patterns.push(Pattern { pieces, names, to }),
                _ => {
                    t.exact.insert(en, to);
                    cut.push((en, to));
                }
            }
        }
        // Titles of pages are cut to a length.
        for (en, to) in cut {
            let short = crate::title(en);
            if short != en && !t.exact.contains_key(short.as_str()) {
                t.exact.insert(Box::leak(short.into_boxed_str()), to);
            }
        }
        // The most telling pattern first.
        t.patterns.sort_by_key(|p| core::cmp::Reverse(p.pieces.iter().map(|s| s.len()).sum::<usize>()));
        t
    }

    fn whole(&self, s: &str, depth: u32) -> Option<String> {
        if let Some(to) = self.exact.get(s) {
            return Some((*to).to_owned());
        }
        self.patterns.iter().find_map(|p| Some(self.fill(p, &p.parts(s)?, depth)))
    }

    fn fill(&self, p: &Pattern, parts: &[&str], depth: u32) -> String {
        let (mut out, mut rest, mut nth) = (String::new(), p.to, 0);
        while let Some(a) = rest.find('{') {
            let Some(b) = rest[a..].find('}').map(|b| a + b) else { break };
            out.push_str(&rest[..a]);
            let name = &rest[a + 1..b];
            // A part without a name is the next one; a part with one may stand anywhere.
            let at = if name.is_empty() || name == "#" { nth } else { p.names.iter().position(|n| *n == name).unwrap_or(nth) };
            nth += 1;
            if let Some(part) = parts.get(at) {
                out.push_str(&self.say(part, depth + 1));
            }
            rest = &rest[b + 1..];
        }
        out.push_str(rest);
        out
    }

    fn say(&self, s: &str, depth: u32) -> String {
        if depth > 6 || !s.bytes().any(|b| b.is_ascii_alphabetic()) {
            return s.to_owned();
        }
        let t = s.trim();
        if t.len() != s.len() {
            let at = s.len() - s.trim_start().len();
            return [&s[..at], &self.say(t, depth + 1), &s[at + t.len()..]].concat();
        }
        if let Some(to) = self.whole(s, depth) {
            return to;
        }
        // Several texts in one.
        for sep in ["\n", " / ", " › ", "  ", " | ", " - ", ": "] {
            if s.contains(sep) {
                let parts: Vec<String> = s.split(sep).map(|p| self.say(p, depth + 1)).collect();
                return parts.join(sep);
            }
        }
        s.to_owned()
    }
}

impl Pattern {
    /// The parts of `s` that change, if it is this text.
    fn parts<'a>(&self, s: &'a str) -> Option<Vec<&'a str>> {
        let (first, last) = (self.pieces[0], self.pieces[self.pieces.len() - 1]);
        let mut rest = s.strip_prefix(first)?;
        if !rest.ends_with(last) {
            return None;
        }
        let mut out = Vec::with_capacity(self.names.len());
        for (i, name) in self.names.iter().enumerate() {
            let next = self.pieces[i + 1];
            let end = if i + 1 == self.names.len() {
                rest.len().checked_sub(next.len())?
            } else if next.is_empty() {
                rest.char_indices().nth(1).map_or(rest.len(), |c| c.0)
            } else {
                rest.find(next)?
            };
            let part = rest.get(..end)?;
            if part.is_empty() && *name != "" || *name == "#" && !part.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            out.push(part);
            rest = &rest[end + next.len()..];
        }
        Some(out)
    }
}

fn table() -> Option<&'static Table> {
    // SAFETY: null, or a table that is never freed.
    unsafe { TABLE.load(Ordering::Acquire).as_ref() }
}

/// `s` in the game's language.
pub fn tr(s: &str) -> String {
    table().map_or_else(|| s.to_owned(), |t| t.say(s, 0))
}

/// The same for the places where only Latin letters can be drawn: English if the translation has others.
pub fn tr_latin(s: &str) -> String {
    let t = tr(s);
    if crate::drawable(&t) { t } else { s.to_owned() }
}

/// The language with one of the game's codes.
fn find(code: &str) -> Option<usize> {
    LANGS.iter().position(|l| l.codes.iter().any(|c| c.eq_ignore_ascii_case(code.trim())))
}

fn switch(to: usize) {
    if NOW.swap(to, Ordering::AcqRel) == to {
        return;
    }
    let new = match LANGS[to].table {
        "" => core::ptr::null_mut(),
        name => match LANGS[to].text() {
            Some(t) => Box::into_raw(Box::new(Table::read(&t))),
            None => {
                viper::log!("language: the texts of `{name}` can't be unpacked: English");
                core::ptr::null_mut()
            }
        },
    };
    // The old one stays: a text of it may be in use, and it happens a few times at most.
    TABLE.store(new, Ordering::Release);
}

/// Follows the game's language from now on, or takes the one of the mod's settings.
pub fn start(setting: Option<&str>) {
    if let Some(s) = setting.filter(|s| !s.trim().is_empty() && !s.eq_ignore_ascii_case("auto")) {
        match find(s) {
            Some(l) => {
                switch(l);
                viper::log!("language: {} (from the settings)", LANGS[l].codes[0]);
                FIXED.store(1, Ordering::Release);
                return;
            }
            None => viper::log!("language: no texts for `{s}`; following the game"),
        }
    }
}

static FIXED: AtomicUsize = AtomicUsize::new(0);
static LAST: AtomicUsize = AtomicUsize::new(0);

/// Looks whether the game's language is another one now (cheap).
pub fn follow() {
    if FIXED.load(Ordering::Acquire) != 0 {
        return;
    }
    let Some(id) = game::current() else { return };
    if LAST.swap(id as usize, Ordering::AcqRel) == id as usize {
        return;
    }
    let l = LANGS.iter().position(|l| l.codes.iter().any(|c| joaat32(c) == id));
    match l {
        Some(l) => viper::log!("language: the game's, {}", LANGS[l].codes[0]),
        None => viper::log!("language: the game's is {id:08X}, no texts for it: English"),
    }
    switch(l.unwrap_or(0));
}

/// Which language is in use: a movie loaded for another one has other letters and words.
pub fn now() -> usize {
    NOW.load(Ordering::Acquire)
}

/// A movie with the letters and its own few words (if it has them) of the game's language. What is made here
/// stays for good, as the game may read it at any time; that is once a movie and a change of the language.
pub fn movie(bytes: &'static [u8], words: bool) -> &'static [u8] {
    let mut out = None;
    if let Some(packed) = LANGS[now()].glyphs {
        out = swf::with_glyphs(bytes, packed);
        if out.is_none() {
            viper::log!("language: the movie's fonts aren't laid out as expected; its letters stay as they are");
        }
    }
    if words && table().is_some() {
        let words: Vec<(&str, String)> = MOVIE_WORDS.iter().map(|w| (*w, tr(w))).collect();
        match swf::with_words(out.as_deref().unwrap_or(bytes), &words) {
            Some(m) => out = Some(m),
            None => viper::log!("language: the movie isn't laid out as expected; its own words stay English"),
        }
    }
    out.map_or(bytes, |m| Box::leak(m.into_boxed_slice()))
}

/// Breaks a text into lines of at most `ems` letter heights: Chinese and Japanese have no spaces, and the
/// movies break lines only there. Texts of other languages stay as they are.
pub fn lines(s: String, ems: f32) -> String {
    if LANGS[now()].glyphs.is_none() || LANGS[now()].codes[0] == "ko" { s } else { broken(&s, ems) }
}

fn wide(c: char) -> bool {
    c >= '\u{2E80}'
}

fn broken(s: &str, ems: f32) -> String {
    /// What no line begins with, and what no line ends with.
    const NOT_FIRST: &str = "\u{3001}\u{3002}\u{FF0C}\u{FF1A}\u{FF1B}\u{FF01}\u{FF1F}\u{FF09}\u{300D}\u{300F}\u{30FC}\u{FF5E}\u{201D}\u{2026}\u{3083}\u{3085}\u{3087}\u{3063}\u{30E3}\u{30E5}\u{30E7}\u{30C3}\u{30A1}\u{30A3}\u{30A5}\u{30A7}\u{30A9}.,:;!?)]}%";
    const NOT_LAST: &str = "\u{FF08}\u{300C}\u{300E}\u{201C}([{";
    let mut out = String::with_capacity(s.len() + 16);
    for (i, line) in s.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        let all: Vec<char> = line.chars().collect();
        // The line so far, where it can be broken last, and its width up to there.
        let (mut from, mut at, mut w, mut w_at) = (0, 0, 0.0f32, 0.0f32);
        for (n, &c) in all.iter().enumerate() {
            let before = if n > from { all[n - 1] } else { ' ' };
            let may = n > from && (wide(c) || wide(before) || before == ' ');
            if may && c != ' ' && !NOT_FIRST.contains(c) && !NOT_LAST.contains(before) {
                (at, w_at) = (n, w);
            }
            w += if wide(c) { 1.0 } else if c == ' ' { 0.35 } else { 0.66 };
            if w > ems && at > from {
                out.extend(all[from..at].iter().collect::<String>().trim_end().chars());
                out.push('\n');
                from = at;
                w -= w_at;
            }
        }
        out.extend(&all[from..]);
    }
    out
}

/// Changes texts in a movie's code, and adds letters to its fonts.
mod swf {
    use alloc::string::String;
    use alloc::vec::Vec;

    const DO_ABC: u16 = 82;
    const FONT3: u16 = 75;

    /// A number of 7 bits a byte.
    fn number(d: &[u8], at: &mut usize) -> Option<u32> {
        let mut v = 0u32;
        for i in 0..5 {
            let b = *d.get(*at)?;
            *at += 1;
            v |= u32::from(b & 0x7F).checked_shl(7 * i)?;
            if b & 0x80 == 0 {
                return Some(v);
            }
        }
        None
    }

    fn put(mut v: u32, out: &mut Vec<u8>) {
        while v > 0x7F {
            out.push(v as u8 | 0x80);
            v >>= 7;
        }
        out.push(v as u8);
    }

    fn code(d: &[u8], words: &[(&str, String)]) -> Option<Vec<u8>> {
        // Flags, a name, versions; then the pools of whole numbers, of others, and of texts.
        let mut at = 4 + d.get(4..)?.iter().position(|b| *b == 0)? + 1 + 4;
        for _ in 0..2 {
            for _ in 1..number(d, &mut at)? {
                number(d, &mut at)?;
            }
        }
        let n = number(d, &mut at)?;
        at += 8 * n.saturating_sub(1) as usize;
        let n = number(d, &mut at)?;
        let (mut out, mut done, mut found) = (Vec::with_capacity(d.len() + 64), 0, 0);
        for _ in 1..n {
            let start = at;
            let len = number(d, &mut at)? as usize;
            let text = d.get(at..at + len)?;
            at += len;
            if let Some((_, to)) = words.iter().find(|w| w.0.as_bytes() == text) {
                out.extend_from_slice(d.get(done..start)?);
                put(to.len() as u32, &mut out);
                out.extend_from_slice(to.as_bytes());
                (done, found) = (at, found + 1);
            }
        }
        out.extend_from_slice(d.get(done..)?);
        (found == words.len()).then_some(out)
    }

    fn u16s(d: &[u8], n: usize) -> Option<Vec<u16>> {
        Some(d.get(..2 * n)?.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect())
    }

    /// The letters of a font (DefineFont3) in the order of their codes, and where its shapes, its codes and its
    /// measures begin.
    pub fn font(d: &[u8]) -> Option<(Vec<u16>, usize, usize, usize)> {
        // An id, flags (measures, wide offsets, wide codes), a language, a name.
        if d.get(2)? & 0x8C != 0x8C {
            return None;
        }
        let at = 5 + usize::from(*d.get(4)?);
        let n = usize::from(u16::from_le_bytes(d.get(at..at + 2)?.try_into().ok()?));
        let table = at + 2;
        let codes = table + u32::from_le_bytes(d.get(table + 4 * n..table + 4 * n + 4)?.try_into().ok()?) as usize;
        Some((u16s(d.get(codes..)?, n)?, table, codes, codes + 2 * n))
    }

    /// A font with more letters: their codes, advances and shape sizes, then their shapes.
    fn with_letters(d: &[u8], more: &[u8]) -> Option<Vec<u8>> {
        let m = usize::from(u16::from_le_bytes(more.get(..2)?.try_into().ok()?));
        let new = u16s(more.get(2..)?, m)?;
        let sizes = u16s(more.get(2 + 4 * m..)?, m)?;
        let shapes = more.get(2 + 6 * m..)?;
        let (codes, table, codes_at, measures) = font(d)?;
        let n = codes.len();
        // Codes go up; the new ones come after the font's own.
        let up = |c: &[u16]| c.windows(2).all(|w| w[0] < w[1]);
        if !up(&new) || !up(&codes) || new.first()? <= codes.last()? || sizes.iter().map(|s| usize::from(*s)).sum::<usize>() != shapes.len() {
            return None;
        }
        let mut out = Vec::with_capacity(d.len() + more.len() + 8 * m);
        out.extend_from_slice(d.get(..table - 2)?);
        out.extend_from_slice(&((n + m) as u16).to_le_bytes());
        // The table counts from its own start, and grows by 4 bytes a letter.
        for i in 0..n {
            let at = u32::from_le_bytes(d.get(table + 4 * i..table + 4 * i + 4)?.try_into().ok()?);
            out.extend_from_slice(&(at + 4 * m as u32).to_le_bytes());
        }
        let mut at = (codes_at - table + 4 * m) as u32;
        for s in &sizes {
            out.extend_from_slice(&at.to_le_bytes());
            at += u32::from(*s);
        }
        out.extend_from_slice(&at.to_le_bytes());
        out.extend_from_slice(d.get(table + 4 * n + 4..codes_at)?);
        out.extend_from_slice(shapes);
        out.extend_from_slice(d.get(codes_at..measures)?);
        out.extend_from_slice(more.get(2..2 + 2 * m)?);
        // Ascent, descent, leading; advances; bounds (all empty: a byte each); kerning.
        let bounds = measures + 6 + 2 * n;
        out.extend_from_slice(d.get(measures..bounds)?);
        out.extend_from_slice(more.get(2 + 2 * m..2 + 4 * m)?);
        if d.get(bounds..bounds + n)?.iter().any(|b| *b != 0) {
            return None;
        }
        out.resize(out.len() + n + m, 0);
        out.extend_from_slice(d.get(bounds + n..)?);
        Some(out)
    }

    /// A movie whose fonts have the letters of `packed` too.
    pub fn with_glyphs(d: &[u8], packed: &[u8]) -> Option<Vec<u8>> {
        let more = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(packed, 4 << 20).ok()?;
        changed(d, FONT3, |body| with_letters(body, &more))
    }

    /// The bodies of a movie's tags of one kind.
    #[cfg(test)]
    pub fn bodies(d: &[u8], kind: u16) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        changed(d, kind, |b| {
            out.push(b.to_vec());
            Some(b.to_vec())
        });
        out
    }

    pub fn with_words(d: &[u8], words: &[(&str, String)]) -> Option<Vec<u8>> {
        changed(d, DO_ABC, |body| code(body, words))
    }

    /// A movie with all tags of one kind changed; none if there is no such tag or one can't be changed.
    fn changed(d: &[u8], kind: u16, mut f: impl FnMut(&[u8]) -> Option<Vec<u8>>) -> Option<Vec<u8>> {
        let mut at = 8 + (5 + 4 * usize::from(*d.get(8)? >> 3) + 7) / 8 + 4;
        let mut out = d.get(..at)?.to_vec();
        let mut changed = false;
        while at < d.len() {
            let start = at;
            let head = u16::from_le_bytes(d.get(at..at + 2)?.try_into().ok()?);
            at += 2;
            let mut len = usize::from(head & 63);
            if len == 63 {
                len = u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?) as usize;
                at += 4;
            }
            let body = d.get(at..at + len)?;
            at += len;
            if head >> 6 == kind {
                let new = f(body)?;
                out.extend_from_slice(&(kind << 6 | 63).to_le_bytes());
                out.extend_from_slice(&(new.len() as u32).to_le_bytes());
                out.extend_from_slice(&new);
                changed = true;
            } else {
                out.extend_from_slice(d.get(start..at)?);
            }
        }
        let size = (out.len() as u32).to_le_bytes();
        out.get_mut(4..8)?.copy_from_slice(&size);
        changed.then_some(out)
    }
}

#[cfg(all(not(test), target_os = "windows", target_arch = "x86_64"))]
mod game {
    use core::ptr::read_volatile;
    use viper_rt::hooks;

    /// The id of the language in use (0 until the player's settings are in): the hash of its code.
    const CURRENT: usize = 0x071B_8C70;
    /// The code that sets it: `cmp [CURRENT], ecx`.
    const SETTER: usize = 0x0221_7641;

    pub fn current() -> Option<u32> {
        let (base, size) = (hooks::game_base(), hooks::game_size());
        if base == 0 || size != 0 && size < CURRENT + 4 {
            return None;
        }
        // SAFETY: inside the game's image; the variable is only read if the code that writes it is there.
        unsafe {
            let op = [read_volatile((base + SETTER) as *const u8), read_volatile((base + SETTER + 1) as *const u8)];
            let to = read_volatile((base + SETTER + 2) as *const i32) as isize + (SETTER + 6) as isize;
            if op != [0x39, 0x0D] || to != CURRENT as isize {
                return None;
            }
            Some(read_volatile((base + CURRENT) as *const u32)).filter(|id| *id != 0)
        }
    }
}

#[cfg(not(all(not(test), target_os = "windows", target_arch = "x86_64")))]
mod game {
    pub fn current() -> Option<u32> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ru() -> Table {
        Table::read(&LANGS[find("ru").unwrap()].text().unwrap())
    }

    #[test]
    fn whole_texts_parts_and_paths() {
        let t = ru();
        let say = |s: &str| t.say(s, 0);
        assert_eq!(say("Clothes"), "Одежда");
        assert_eq!(say("Tops / T-shirts"), "Верх / Футболки");
        assert_eq!(say("Skin / Other marks / Single / Group 43"), "Кожа / Другие следы / Одиночные / Группа 43");
        assert_eq!(say("12 styles"), "вариантов: 12");
        assert_eq!(say("Outfit 3 of 14"), "Наряд 3 из 14");
        assert_eq!(say("Body sliders: Lucia"), "Ползунки тела: Люсия");
        // Titles are cut before they get here.
        assert_eq!(say(&crate::title("Put everything back")), "Вернуть всё как было");
        // Names stay.
        assert_eq!(say("Beach Look"), "Beach Look");
        assert_eq!(say("Set of mine"), "Set of mine");
        assert_eq!(say("1.00x"), "1.00x");
        assert_eq!(say(""), "");
    }

    #[test]
    fn tables_are_sound() {
        let movies: [&[u8]; 2] = [include_bytes!("screen.gfx"), include_bytes!("window.gfx")];
        for l in LANGS.iter().filter(|l| !l.table.is_empty()) {
            // Both fonts of both movies, as they are for this language.
            let mut fonts = Vec::new();
            for m in movies {
                let m = l.glyphs.map_or_else(|| m.to_vec(), |g| swf::with_glyphs(m, g).unwrap());
                assert_eq!(u32::from_le_bytes(m[4..8].try_into().unwrap()) as usize, m.len());
                if let Ok(dir) = std::env::var("MOVIES_OUT") {
                    std::fs::write(std::format!("{dir}/{}-{}.gfx", l.codes[0], fonts.len()), &m).unwrap();
                }
                fonts.extend(swf::bodies(&m, 75).iter().map(|f| swf::font(f).unwrap().0));
            }
            assert_eq!(fonts.len(), 4);
            let font = |c: char| matches!(c, '\n' | '\t') || fonts.iter().all(|f| f.binary_search(&(c as u16)).is_ok() && (c as u32) < 0x1_0000);
            let mut seen = alloc::collections::BTreeSet::new();
            let text = l.text().unwrap();
            for line in text.lines() {
                let (en, to) = line.split_once('\t').expect(line);
                assert!(!to.is_empty() && !to.contains('\t'), "{line}");
                assert!(seen.insert(en), "twice: {en}");
                assert!(to.chars().all(font), "a letter the movies can't draw: {to}");
                let names = |s: &str| {
                    let mut n = split(unescape(s)).expect("braces").1;
                    n.sort_unstable();
                    n
                };
                assert_eq!(names(en), names(to), "{line}");
            }
            assert!(seen.len() > 1000);
        }
    }

    #[test]
    fn the_movie_takes_other_words() {
        let bytes: &[u8] = include_bytes!("screen.gfx");
        let same: Vec<(&str, String)> = MOVIE_WORDS.iter().map(|w| (*w, w.to_string())).collect();
        assert_eq!(swf::with_words(bytes, &same).unwrap().len(), bytes.len());
        let t = ru();
        let new: Vec<(&str, String)> = MOVIE_WORDS.iter().map(|w| (*w, t.say(w, 0))).collect();
        assert!(new.iter().all(|(a, b)| a != b), "{new:?}");
        let m = swf::with_words(bytes, &new).unwrap();
        assert_eq!(u32::from_le_bytes(m[4..8].try_into().unwrap()) as usize, m.len());
        // Read back: the new words are where the old ones were.
        let again: Vec<(&str, String)> = new.iter().map(|(a, b)| (b.as_str(), a.to_string())).collect();
        assert_eq!(swf::with_words(&m, &again).unwrap(), swf::with_words(bytes, &same).unwrap());
        assert!(swf::with_words(bytes, &[("not a word of it", String::new())]).is_none());
    }

    /// What is packed into the DLL is what the files say.
    #[test]
    fn packed_tables_are_the_files() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/lang");
        for l in LANGS.iter().filter(|l| !l.table.is_empty()) {
            let file = std::fs::read_to_string(dir.join(l.table).with_extension("txt")).unwrap();
            let file: Vec<&str> = file.lines().filter(|l| !l.starts_with('#')).collect();
            let text = l.text().unwrap();
            assert!(text.lines().eq(file), "{}", l.table);
        }
        assert_eq!(PACKED.len() + 1, LANGS.len());
    }

    #[test]
    fn every_language_has_every_text() {
        let lines = |l: &Lang| l.text().unwrap().lines().filter_map(|l| Some(l.split_once('\t')?.0.to_string())).collect::<Vec<_>>();
        let all: alloc::collections::BTreeSet<String> = lines(&LANGS[find("ru").unwrap()]).into_iter().collect();
        for l in LANGS.iter().filter(|l| !l.table.is_empty()) {
            let own: alloc::collections::BTreeSet<String> = lines(l).into_iter().collect();
            assert!(own == all, "{}: {:?}", l.codes[0], all.symmetric_difference(&own).take(5).collect::<Vec<_>>());
        }
        // Each code belongs to one language.
        let mut codes: Vec<&str> = LANGS.iter().flat_map(|l| l.codes.iter().copied()).collect();
        let n = codes.len();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!((n, LANGS.len()), (codes.len(), 13));
        assert!(codes.iter().all(|c| *c == c.to_ascii_lowercase()));
    }

    #[test]
    fn long_lines_break_where_they_may() {
        let ja = "\u{3042}\u{3044}\u{3046}\u{3048}\u{3002}\u{304A}";
        assert_eq!(broken(ja, 4.0), "\u{3042}\u{3044}\u{3046}\n\u{3048}\u{3002}\u{304A}");
        assert_eq!(broken("short\nlines", 9.0), "short\nlines");
        for l in LANGS.iter().filter(|l| l.codes[0].starts_with("zh") || l.codes[0] == "ja") {
            let text = l.text().unwrap();
            for line in text.lines() {
                let to = unescape(line.split_once('\t').unwrap().1);
                let b = broken(to, 24.5);
                let bare = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
                assert_eq!(bare(to), bare(&b));
                assert!(b.lines().all(|l| l.chars().filter(|c| wide(*c)).count() <= 24), "{b}");
            }
        }
    }

    /// Every row of the menu's fixed pages has its text and its description in every language.
    #[test]
    fn the_main_pages_are_translated() {
        let t = ru();
        let mut left = Vec::new();
        for page in 0..64 {
            for r in crate::branch(page).unwrap_or(&[]) {
                for s in [r.1, r.2] {
                    if t.say(s, 0) == *s && !s.is_empty() && s != "NPC" {
                        left.push(s);
                    }
                }
            }
        }
        assert!(left.is_empty(), "{left:#?}");
    }
}
