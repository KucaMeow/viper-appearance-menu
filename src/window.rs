//! A window in the middle of the screen with a text to read before something long starts.
//!
//! It is drawn by a copy of VIper's menu movie (`window.gfx`), moved to the middle. The answer comes
//! from VIper's own prompt, which takes the keyboard while it is open.
//!
//! The movie is loaded once and then only hidden: unloading it can hang the game.

use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use viper::{Flow, Game, Movie, MovieArg, Result};

use crate::lang;

static MOVIE: &[u8] = include_bytes!("window.gfx");
/// The menu's place and width.
const MENU_X: f64 = 72.0;
const MENU_W: f64 = 675.0;

/// How far the menu is moved to be in the middle.
fn moved() -> (f64, f64) {
    let (w, h) = crate::screen::size();
    ((w - MENU_W) / 2.0 - MENU_X, h * 0.12)
}

#[derive(Default)]
struct Window {
    movie: Option<Movie>,
    /// The language the movie was loaded for.
    lang: usize,
    /// Moved to the middle already.
    placed: bool,
    /// Counts the questions: a timer of an older one stops.
    question: u32,
    open: bool,
}

impl Window {
    /// Loads the movie, or loads it again if the language is another one now: that has other letters.
    fn load(&mut self, g: &Game<'_>) -> Result<()> {
        if self.lang != lang::now() {
            // The old one is only hidden: unloading it can hang the game.
            if let Some(mut m) = self.movie.take() {
                m.hide(g);
                core::mem::forget(m);
                self.placed = false;
            }
        }
        if self.movie.is_none() {
            self.lang = lang::now();
            self.movie = Some(g.load_movie(lang::movie(MOVIE, false))?);
        }
        Ok(())
    }
}

/// The text under the rows: 426 pixels wide, letters of 17.
fn below_rows(text: &str) -> String {
    lang::lines(lang::tr(text), 426.0 / 17.0)
}

/// The window, kept between questions.
#[derive(Clone, Default)]
pub struct Shared(Rc<RefCell<Window>>);

/// Shows `text` and asks for a go-ahead; `done` gets whether the player gave it.
pub fn confirm<F>(g: &Game<'_>, shared: &Shared, title: &'static str, text: &'static str, done: F) -> Result<()>
where
    F: FnOnce(&Game<'_>, bool) -> Result<()> + 'static,
{
    let w = shared.0.clone();
    g.ask_text(&lang::tr_latin("Start?"), "yes", move |g, answer| {
        {
            let mut w = w.borrow_mut();
            w.open = false;
            if let Some(m) = w.movie.as_mut() {
                let _ = m.call(g, "root.viper_hide", &[]);
                m.hide(g);
            }
        }
        done(g, answer.is_some_and(|a| a.trim().eq_ignore_ascii_case("yes")))
    })?;
    let question = {
        let mut w = shared.0.borrow_mut();
        w.open = true;
        w.question += 1;
        if let Err(e) = w.load(g) {
            viper::log!("window: {e}");
            let _ = g.help_text(&lang::tr(text), 20_000);
            return Ok(());
        }
        w.question
    };
    let shared = shared.0.clone();
    g.every(50, move |g| {
        let Ok(mut w) = shared.try_borrow_mut() else { return Ok(Flow::Continue) };
        if !w.open || w.question != question {
            return Ok(Flow::Stop);
        }
        let w = &mut *w;
        let Some(m) = w.movie.as_mut() else { return Ok(Flow::Stop) };
        if !m.ready(g) {
            return Ok(Flow::Continue);
        }
        if !w.placed {
            let (x, y) = (number(g, m, "root.x") + moved().0, number(g, m, "root.y") + moved().1);
            let _ = m.set(g, "root.x", MovieArg::Num(x));
            let _ = m.set(g, "root.y", MovieArg::Num(y));
            w.placed = true;
        }
        let args = [
            MovieArg::Str(&lang::tr(title)),
            MovieArg::Null,
            MovieArg::Str(""),
            MovieArg::Str(&row("Enter: start", "Esc: cancel")),
            MovieArg::Int(0),
            MovieArg::Str(&below_rows(text)),
        ];
        if let Err(e) = m.call(g, "root.viper_set", &args).and_then(|_| m.show(g)) {
            viper::log!("window: {e}");
            let _ = g.help_text(&lang::tr(text), 20_000);
        } else {
            viper::log!("window: shown");
        }
        Ok(Flow::Stop)
    });
    Ok(())
}

impl Shared {
    /// Shows a progress bar (or changes the one that is shown): text lines and a text under them.
    /// The game's own hint box starts anew with each text, so it never gets to show a changing one.
    pub fn progress(&self, g: &Game<'_>, title: &str, lines: &[String], below: &str) {
        let rows: Vec<String> = lines.iter().map(|l| row(l, "")).collect();
        self.rows(g, title, &rows.join("\n"), -1, below);
    }

    /// Shows rows as the menu's movie takes them, one of them highlighted, and a text under them. False
    /// while the movie isn't ready: call it again.
    pub fn rows(&self, g: &Game<'_>, title: &str, rows: &str, highlighted: i32, below: &str) -> bool {
        let Ok(mut w) = self.0.try_borrow_mut() else { return false };
        let w = &mut *w;
        if w.open {
            return false;
        }
        if let Err(e) = w.load(g) {
            viper::log!("window: {e}");
            return false;
        }
        let Some(m) = w.movie.as_mut() else { return false };
        if !m.ready(g) {
            return false;
        }
        if !w.placed {
            let (x, y) = (number(g, m, "root.x") + moved().0, number(g, m, "root.y") + moved().1);
            let _ = m.set(g, "root.x", MovieArg::Num(x));
            let _ = m.set(g, "root.y", MovieArg::Num(y));
            w.placed = true;
        }
        let args = [
            MovieArg::Str(&lang::tr(title)),
            MovieArg::Null,
            MovieArg::Str(""),
            MovieArg::Str(rows),
            MovieArg::Int(highlighted),
            MovieArg::Str(&below_rows(below)),
        ];
        match m.call(g, "root.viper_set", &args).and_then(|_| m.show(g)) {
            Ok(()) => true,
            Err(e) => {
                viper::log!("window: {e}");
                false
            }
        }
    }

    pub fn hide(&self, g: &Game<'_>) {
        let Ok(mut w) = self.0.try_borrow_mut() else { return };
        if let Some(m) = w.movie.as_mut() {
            let _ = m.call(g, "root.viper_hide", &[]);
            m.hide(g);
        }
    }
}

/// One row as the menu's movie takes it, in the game's language.
pub fn row(label: &str, detail: &str) -> String {
    format!("a\t{}\t{}", lang::tr(label), lang::tr(detail))
}

fn number(g: &Game<'_>, m: &Movie, path: &str) -> f64 {
    match m.get(g, path) {
        Ok(viper::MovieValue::Num(n)) => n,
        Ok(viper::MovieValue::Int(n)) => n.into(),
        _ => 0.0,
    }
}
