//! Attacking as an animal.
//!
//! As an animal (NPC menu > Animals) the attack button did nothing. Measured on a headless game
//! (2026-12-12, black bear): the press reaches the game (`INPUT_ATTACK` is down), but the player's
//! task tree stays the plain player one (16 > 19 > 14) and no melee task starts, so there was
//! nothing to hit with. People nearby only run (threat response 402 > flee 207). The game's own
//! combat task doesn't help either: given to the player bear (`TASK_COMBAT_PED`, also with the
//! "always fight" combat attributes 46 and 5) it turns at once into the animal's threat response
//! and the bear runs away from its target, out of the player's control.
//!
//! So the mod does the attack itself: on the attack button it picks the person (or animal) in
//! front within the animal's reach, turns to it and deals the animal's damage through the game's
//! damage command with the player as the attacker, so the game plays its own hit reaction, knock
//! down and death, and credits the player (measured: 60 + 60 on a 150 hp man: down, then dead).

use alloc::vec::Vec;

use viper::commands::Args;
use viper::controls::{self, Control};
use viper::{Game, Model, Ped, Result};
use viper_rt::math::heading_of;

use crate::npcs::NPCS;

/// `(ped, amount, -1, source, false, 0)`.
const APPLY_DAMAGE_TO_PED: u64 = 0x29C0_E72B_968E_A831;

/// The buttons that attack: right trigger / left mouse button, and the melee buttons.
const ATTACK_CONTROLS: [Control; 3] = [
    controls::ATTACK,
    Control::named("INPUT_MELEE_ATTACK_LIGHT"),
    Control::named("INPUT_MELEE_ATTACK_HEAVY"),
];

/// How an animal attacks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Kind {
    /// How far in front a target can be (metres, from the animal's centre).
    pub reach: f32,
    /// Health taken per hit (a person has about 150).
    pub damage: i32,
    /// Time between attacks (ms).
    pub cooldown: u64,
}

/// Bears, big cats, alligators, crocodiles, sharks, boars: a person goes down in two hits.
const HEAVY: Kind = Kind { reach: 2.8, damage: 75, cooldown: 900 };
/// Dogs, coyotes, foxes, monkeys, deer, horses, big birds: four or five bites.
const MEDIUM: Kind = Kind { reach: 2.1, damage: 32, cooldown: 650 };
/// Venomous snakes, stingrays, lionfish, jellyfish: few but hard bites.
const VENOM: Kind = Kind { reach: 1.7, damage: 50, cooldown: 1100 };
/// Cats, rats, rabbits, small birds, frogs, crabs, fish: a nip.
const SMALL: Kind = Kind { reach: 1.5, damage: 10, cooldown: 500 };

const HEAVY_NAMES: &[&str] = &[
    "bear", "tiger", "panther", "alligator", "crocodile", "caiman", "shark", "orca", "boar", "frankenfish",
];
const MEDIUM_NAMES: &[&str] = &[
    "dog", "coyote", "fox", "bobcat", "chimpanzee", "monitor", "horse", "_deer_", "goat", "_pig_", "sheep", "cattle",
    "macaque", "monkey", "raccoon", "otter", "python", "barracuda", "eel", "swordfish", "manatee", "dolphin",
    "whale", "eagle", "vulture", "pelican", "swan", "goose", "turkey", "snapping", "kingflorida", "corn",
];
const VENOM_NAMES: &[&str] = &["rattle", "cottonmouth", "coral", "stingray", "lionfish", "jellyfish"];

/// How the animal `model` attacks, or `None` when it isn't an animal.
pub fn kind_of(model: Model) -> Option<Kind> {
    let (_, name, group, _, _) = NPCS.iter().find(|n| n.0 == model.hash())?;
    if *group != 1 {
        return None;
    }
    let has = |list: &[&str]| list.iter().any(|w| name.contains(w));
    Some(if has(VENOM_NAMES) {
        VENOM
    } else if has(HEAVY_NAMES) {
        HEAVY
    } else if has(MEDIUM_NAMES) {
        MEDIUM
    } else {
        SMALL
    })
}

/// The ped the animal `me` would hit: alive, within reach, in front (a wide cone: people run).
pub fn target<'g>(g: &'g Game<'_>, me: &Ped<'_>, kind: &Kind) -> Result<Option<Ped<'g>>> {
    let at = me.position()?;
    let fwd = me.basis()?[1];
    let mut best: Option<(f32, Ped<'g>)> = None;
    for p in g.peds_near(at, kind.reach + 2.0) {
        if p.address() == me.address() || p.death_state().map_or(true, |d| d.is_dead()) {
            continue;
        }
        let Ok(pos) = p.position() else { continue };
        let d = pos - at;
        let flat = viper::Vec3::new(d.x, d.y, 0.0).length();
        if flat > kind.reach || d.z.abs() > 2.0 {
            continue;
        }
        let dot = if flat > 0.01 { (d.x * fwd.x + d.y * fwd.y) / flat } else { 1.0 };
        // Right next to the animal any side counts; further out it must be ahead.
        if flat > 1.0 && dot < 0.25 {
            continue;
        }
        // Closer and straighter ahead first.
        let score = flat * (2.0 - dot);
        if best.as_ref().map_or(true, |(s, _)| score < *s) {
            best = Some((score, p));
        }
    }
    Ok(best.map(|(_, p)| p))
}

/// One attack of the animal `me` on `t`: turn to it, then hurt it as the attacker.
pub fn strike(g: &Game<'_>, me: &Ped<'_>, t: &Ped<'_>, kind: &Kind) -> Result<()> {
    let d = t.position()? - me.position()?;
    if d.x * d.x + d.y * d.y > 0.0001 {
        let _ = me.set_heading(heading_of(viper::Vec3::new(d.x, d.y, 0.0)));
    }
    let mut a = Args::new();
    a.handle(t.handle()?).i32(kind.damage).i32(-1).handle(me.handle()?).bool(false).u32(0);
    // SAFETY: (Handle ped, i32 amount, i32, Handle source, bool, u32), as VIper's `Ped::damage`
    // calls it with a source; no result read; inside the hook.
    unsafe { g.call_by_hash(APPLY_DAMAGE_TO_PED, &a, 0) }.ok_or(viper::Error::NotFound)?;
    Ok(())
}

/// Watches the attack button while the player is an animal.
#[derive(Default)]
pub struct Attacks {
    held: bool,
    next: u64,
    cached_model: u64,
    cached_kind: Option<Kind>,
    last_model_check_ms: u64,
    /// An attack asked for by the `animal_attack` action (a key of the player's choice).
    pub queued: bool,
}

impl Attacks {
    /// Call on every hook tick; `blocked` while the mod's menu is open.
    pub fn tick(&mut self, g: &Game<'_>, blocked: bool) -> Result<()> {
        let now = g.now_ms();
        // Refresh cached animal-kind at most every 250 ms via pure memory read (`me.model()`),
        // skipping all 6 per-frame `IS_CONTROL_*` script natives completely for human characters!
        if self.last_model_check_ms == 0 || now.saturating_sub(self.last_model_check_ms) >= 250 || self.queued {
            self.last_model_check_ms = now;
            if let Ok(me) = g.player() {
                if let Ok(model) = me.model() {
                    let h = model.hash();
                    if h != self.cached_model {
                        self.cached_model = h;
                        self.cached_kind = kind_of(model);
                    }
                }
            } else {
                self.cached_model = 0;
                self.cached_kind = None;
            }
        }
        let Some(kind) = self.cached_kind else {
            self.held = false;
            self.queued = false;
            return Ok(());
        };
        let down = ATTACK_CONTROLS.iter().any(|c| controls::pressed(g, *c) || controls::just_pressed(g, *c));
        let pressed = (down && !self.held) || core::mem::take(&mut self.queued);
        self.held = down;
        if !pressed || blocked || now < self.next {
            return Ok(());
        }
        let me = g.player()?;
        if me.vehicle()?.is_some() || me.death_state()?.is_dead() {
            return Ok(());
        }
        let found: Vec<Ped<'_>> = target(g, &me, &kind)?.into_iter().collect();
        let Some(t) = found.first() else { return Ok(()) };
        self.next = now + kind.cooldown;
        let before = t.health().unwrap_or(-1);
        strike(g, &me, t, &kind)?;
        viper::log!(
            "animal attack: {:#x} hit {:#x} for {} ({} -> {})",
            me.model()?.hash(),
            t.address(),
            kind.damage,
            before,
            t.health().unwrap_or(-1)
        );
        Ok(())
    }
}
