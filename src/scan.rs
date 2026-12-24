//! Research: creates one NPC of every model, far above the map, and writes down what each wears and
//! which pieces the game's list gains. Can be paused and goes on where it stopped; a group of models
//! that closed the game is skipped the next time.
//!
//! Files, in the mod's folder:
//! * `scan_state.txt`: `next model index|number of models|running, paused or done`;
//! * `scan_base_<index>.txt`: the list when a run began (`piece kind body`);
//! * `scan_<part>.txt`: `M index model status HASH:STYLE,...`, `N index piece kind body` (a piece that
//!   came while that group was out), `I index count` (pieces that came in a wait without NPCs).

use alloc::collections::BTreeSet;
use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use viper::appearance::Outfit;
use viper::{Error, Flow, Game, Model, Result, ScriptHandle, Vec3};

use crate::catalog;

/// NPCs out at once.
const GROUP: usize = 4;
/// Models per results file.
const PART: usize = 40;
/// How far above the player's place the scan happens.
const HEIGHT: f32 = 1_500.0;
/// How long an NPC is out before it is looked at.
const SETTLE_MS: u64 = 2_500;
/// How long a group may take.
const GROUP_MS: u64 = 12_000;
/// The list must be quiet this long before the first group (at most [`START_MS`]).
const QUIET_MS: u64 = 15_000;
const START_MS: u64 = 90_000;
/// Every this many groups, a wait without NPCs, for comparison.
const IDLE_EVERY: usize = 10;
/// How long the player is held at their old place, for the ground to load.
const HOME_MS: u64 = 8_000;
const STATE: &str = "scan_state.txt";

struct Npc {
    index: usize,
    model: Model,
    made: Option<(ScriptHandle, u64)>,
    failed: Option<Error>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Start,
    Group,
    Idle,
    Home,
}

pub struct Scan {
    who: ScriptHandle,
    home: Vec3,
    was_invincible: bool,
    models: Vec<Model>,
    at: usize,
    phase: Phase,
    since: u64,
    began: u64,
    quiet_since: u64,
    npcs: Vec<Npc>,
    seen: BTreeSet<u32>,
    part: String,
    groups: usize,
    stop: bool,
    noticed: u64,
}

pub type Slot = Rc<RefCell<Option<Scan>>>;

fn say(g: &Game<'_>, msg: &str) {
    viper::log!("scan: {msg}");
    let _ = g.notify(&crate::lang::tr(msg));
}

fn write(g: &Game<'_>, name: &str, text: &str) {
    if let Err(e) = g.write_mod_file(name, text.as_bytes()) {
        viper::log!("scan: can't write {name}: {e}");
    }
}

/// Starts the scan, or asks a running one to stop.
pub fn toggle(slot: &Slot, g: &Game<'_>) -> Result<()> {
    if let Some(s) = slot.borrow_mut().as_mut() {
        s.stop = true;
        say(g, "The scan stops after this group");
        return Ok(());
    }
    let me = g.player()?;
    if me.vehicle()?.is_some() {
        say(g, "Get out of the vehicle first");
        return Ok(());
    }
    let models = g.ped_models();
    let mut at = 0;
    if let Ok(text) = g.read_mod_text(STATE) {
        let f: Vec<&str> = text.trim().split('|').collect();
        if let [i, n, how] = f[..] {
            if n.parse() == Ok(models.len()) {
                at = i.parse().unwrap_or(0);
                if how == "running" {
                    viper::log!("scan: the game closed during group {at}; skipping it");
                    write(g, &format!("scan_skipped_{at}.txt"), "the game closed during this group\n");
                    at += GROUP;
                }
            }
        }
    }
    if at >= models.len() {
        say(g, "The scan is done. Delete scan_state.txt to start over");
        return Ok(());
    }
    let Some(list) = catalog::brief(&BTreeSet::new()) else {
        say(g, "The clothing list can't be read yet");
        return Ok(());
    };
    let mut base = String::new();
    for (h, k, b) in &list {
        base += &format!("{h:08X} {k:08X} {}\n", u8::from(*b));
    }
    write(g, &format!("scan_base_{at}.txt"), &base);
    let now = g.now_ms();
    let scan = Scan {
        who: me.entity().handle()?,
        home: me.position()?,
        was_invincible: me.is_invincible().unwrap_or(false),
        at,
        phase: Phase::Start,
        since: now,
        began: now,
        quiet_since: now,
        npcs: Vec::new(),
        seen: list.into_iter().map(|p| p.0).collect(),
        part: g.read_mod_text(&format!("scan_{:03}.txt", at / PART)).unwrap_or_default(),
        groups: 0,
        stop: false,
        noticed: now,
        models,
    };
    let _ = me.set_invincible(true);
    let _ = g.set_traffic_density(Some(0.0));
    say(g, &format!("Scan from model {at} of {}. Ctrl+F8 stops it", scan.models.len()));
    *slot.borrow_mut() = Some(scan);
    let slot = slot.clone();
    g.every(200, move |g| {
        let mut s = slot.borrow_mut();
        let Some(scan) = s.as_mut() else { return Ok(Flow::Stop) };
        match scan.step(g) {
            Ok(true) => Ok(Flow::Continue),
            Ok(false) => {
                *s = None;
                Ok(Flow::Stop)
            }
            Err(e) => {
                // Loading screens and the like: try again on the next call.
                viper::log!("scan: {e}");
                Ok(Flow::Continue)
            }
        }
    });
    Ok(())
}

impl Scan {
    fn state(&self, g: &Game<'_>, how: &str) {
        write(g, STATE, &format!("{}|{}|{how}", self.at, self.models.len()));
    }

    /// The pieces the list gained since the last look.
    fn fresh(&mut self) -> Vec<(u32, u32, bool)> {
        let new = catalog::brief(&self.seen).unwrap_or_default();
        self.seen.extend(new.iter().map(|p| p.0));
        new
    }

    fn remove(&mut self, g: &Game<'_>) {
        for n in self.npcs.drain(..) {
            if let Some(ped) = n.made.and_then(|(h, _)| g.ped_from_handle(h)) {
                if let Err(e) = ped.delete() {
                    viper::log!("scan: {} can't be deleted: {e}", n.model);
                }
            }
            g.release_model(n.model);
        }
    }

    fn finish(&mut self, g: &Game<'_>, how: &str) {
        self.remove(g);
        self.state(g, how);
        (self.phase, self.since) = (Phase::Home, g.now_ms());
        let _ = g.request_collision_at(self.home);
        say(g, &format!("Scan {how}: {} of {} models, {} pieces seen", self.at, self.models.len(), self.seen.len()));
    }

    /// Takes the results of a group and moves on.
    fn collect(&mut self, g: &Game<'_>) {
        let first = self.at;
        for n in &self.npcs {
            let (status, worn) = match (&n.made, &n.failed) {
                (Some((h, _)), _) => match g.ped_from_handle(*h) {
                    None => (String::from("gone"), Vec::new()),
                    Some(ped) => match Outfit::of(g, &ped) {
                        Ok(o) => {
                            let items = o.items(g);
                            o.release(g);
                            (String::from("ok"), items)
                        }
                        Err(_) => (String::from("unreadable"), Vec::new()),
                    },
                },
                (None, Some(_)) => (String::from("refused"), Vec::new()),
                (None, None) => (String::from("timeout"), Vec::new()),
            };
            let list: Vec<String> = worn.iter().map(|i| format!("{:08X}:{:08X}", i.hash, i.variant)).collect();
            self.part += &format!("M {} {:016X} {status} {}\n", n.index, n.model.hash(), list.join(","));
        }
        for (h, k, b) in self.fresh() {
            self.part += &format!("N {first} {h:08X} {k:08X} {}\n", u8::from(b));
        }
        self.remove(g);
        write(g, &format!("scan_{:03}.txt", first / PART), &self.part);
        self.at = (first + GROUP).min(self.models.len());
        if self.at / PART != first / PART {
            self.part.clear();
        }
        self.groups += 1;
        self.state(g, "running");
    }

    fn begin_group(&mut self, g: &Game<'_>) {
        self.since = g.now_ms();
        self.phase = Phase::Group;
        // Written first: if the game closes now, this group is skipped the next time.
        self.state(g, "running");
        // What came in between doesn't count for this group.
        let between = self.fresh().len();
        if between > 0 {
            self.part += &format!("I {} {between}\n", self.at);
        }
        let end = (self.at + GROUP).min(self.models.len());
        self.npcs = (self.at..end)
            .map(|index| Npc { index, model: self.models[index], made: None, failed: None })
            .collect();
    }

    /// One call. `Ok(false)` when all is over.
    fn step(&mut self, g: &Game<'_>) -> Result<bool> {
        let now = g.now_ms();
        let me = g.player()?;
        if me.entity().handle()? != self.who {
            self.remove(g);
            self.state(g, "paused");
            let _ = g.set_traffic_density(None);
            let _ = me.set_invincible(self.was_invincible);
            say(g, "Scan paused: you are another character now");
            return Ok(false);
        }
        if self.phase == Phase::Home {
            me.teleport(self.home)?;
            if now < self.since + HOME_MS {
                return Ok(true);
            }
            let _ = me.set_invincible(self.was_invincible);
            let _ = g.set_traffic_density(None);
            say(g, "You are back");
            return Ok(false);
        }
        // Holds the player in the air.
        let spot = Vec3::new(self.home.x, self.home.y, self.home.z + HEIGHT);
        me.teleport(spot)?;
        match self.phase {
            Phase::Start => {
                if !self.fresh().is_empty() {
                    self.quiet_since = now;
                }
                if self.stop {
                    self.finish(g, "paused");
                } else if now >= self.quiet_since + QUIET_MS || now >= self.began + START_MS {
                    viper::log!("scan: started after {} ms, {} pieces", now - self.began, self.seen.len());
                    self.begin_group(g);
                }
            }
            Phase::Group => {
                for (i, n) in self.npcs.iter_mut().enumerate() {
                    if n.made.is_some() || n.failed.is_some() {
                        continue;
                    }
                    let side = if i % 2 == 0 { 4.0 } else { -4.0 };
                    let ahead = 4.0 + 3.0 * (i / 2) as f32;
                    let place = Vec3::new(spot.x + side, spot.y + ahead, spot.z);
                    match g.spawn_ped(n.model, place, 0.0).and_then(|p| p.entity().handle()) {
                        Ok(h) => n.made = Some((h, now)),
                        Err(Error::ModelStreaming) => {}
                        Err(e) => n.failed = Some(e),
                    }
                }
                let ready = self
                    .npcs
                    .iter()
                    .all(|n| n.failed.is_some() || n.made.is_some_and(|(_, t)| now >= t + SETTLE_MS));
                if !ready && now < self.since + GROUP_MS {
                    return Ok(true);
                }
                self.collect(g);
                if now >= self.noticed + 60_000 {
                    self.noticed = now;
                    say(g, &format!("Scan: {} of {} models, {} pieces seen", self.at, self.models.len(), self.seen.len()));
                }
                if self.at >= self.models.len() {
                    self.finish(g, "done");
                } else if self.stop {
                    self.finish(g, "paused");
                } else if self.groups % IDLE_EVERY == 0 {
                    (self.phase, self.since) = (Phase::Idle, now);
                } else {
                    self.begin_group(g);
                }
            }
            Phase::Idle => {
                if self.stop {
                    self.finish(g, "paused");
                } else if now >= self.since + 4_000 {
                    let n = self.fresh().len();
                    self.part += &format!("I {} {n} idle\n", self.at);
                    self.begin_group(g);
                }
            }
            Phase::Home => {}
        }
        Ok(true)
    }
}
