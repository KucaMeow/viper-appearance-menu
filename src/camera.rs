//! The camera of the menu and the wardrobe screen: it frames the character on the part being
//! changed while holding the character still.
//!
//! Controller (Xbox & DualSense): Right Stick orbits around the character (left/right) and moves
//! the camera up/down; LT/RT (L2/R2) zooms out/in.
//! Keyboard: Insert/Delete orbit, Home/End zoom in/out, Numpad 9/3 (or Shift + Home/End) move up/down.

use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::f32::consts::PI;

use viper::{Camera, Error, Flow, Game, Key, Ped, Result, ScriptHandle, Vec3};
use viper_rt::command::{self as raw, Args};
use viper_rt::keys::{self, KeyState, KeyTable};
use viper_rt::layout::{Command, Site};

use crate::catalog;

/// `(Handle entity, bool)`: holds an entity where it is, or lets go of it.
const FREEZE: Command = Command {
    name: "FREEZE_ENTITY",
    hash: 0x294E_68AB_8261_0485,
    handler: Site { name: "FREEZE_ENTITY", rva: 0x03C0_8A00, bytes: &FREEZE_CODE },
    id: Site { name: "FREEZE_ENTITY_ID", rva: 0x03C0_8A4B, bytes: &[0x48, 0xb9, 0x85, 0x04, 0x61, 0x82, 0xab, 0x68, 0x4e, 0x29] },
};
const FREEZE_CODE: [u8; 16] =
    [0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78, 0x39, 0x48];

/// `f32 x2` analog triggers (`left_trigger`, `right_trigger` in `0.0..=1.0`) on each game pad
/// device (`PAD_DEVICES`, written by `0x0439_EEF0`: `vmovss [rdi + idx*4 + 0x48], xmm0`).
#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
const PAD_DEVICE_TRIGGERS: usize = 0x48;

const TICK_MS: u64 = 33;
const FOV: f32 = 45.0;
/// Radians per second at full Right Stick X / Ins-Del deflection (~138 deg/s).
const ORBIT_SPEED: f32 = 2.4;
/// Fractional distance change per second at full trigger / Home-End deflection.
const ZOOM_SPEED: f32 = 1.2;
/// Base vertical camera speed (meters per second at ~1.5 m distance).
const HEIGHT_SPEED: f32 = 1.0;
const MIN_ZOOM: f32 = 0.35;
const MAX_ZOOM: f32 = 2.5;
const MIN_DISTANCE: f32 = 0.45;
const MAX_DISTANCE: f32 = 6.5;
/// Target height bounds relative to the ped's center (roughly feet to top of head).
const MIN_HEIGHT: f32 = -0.95;
const MAX_HEIGHT: f32 = 0.85;
/// How long the camera gets to come on before it is asked for again.
const SHOWN_MS: u64 = 700;
const STICK_DEAD_ZONE: f32 = 0.20;
const TRIGGER_DEAD_ZONE: f32 = 0.08;
/// How fast the camera goes to a new place: the part of the way each tick.
const FOLLOW: f32 = 0.25;

/// What the camera looks at: height over the middle of the body, distance, and whether from behind.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Focus(pub f32, pub f32, pub bool);

pub const WHOLE: Focus = Focus(0.0, 2.9, false);
/// Where each section is on the body. The first that fits wins.
const FOCUS: &[(&str, Focus)] = &[
    ("Hair / Chest hair", Focus(0.22, 1.3, false)),
    ("Hair / Body hair", Focus(0.1, 2.6, false)),
    ("Hair / Armpit hair", Focus(0.35, 1.3, false)),
    ("Hair / Leg hair", Focus(-0.45, 1.7, false)),
    ("Hair", Focus(0.66, 0.9, false)),
    ("Makeup / Body", Focus(0.1, 2.6, false)),
    ("Makeup", Focus(0.64, 0.75, false)),
    ("Body parts / Nipples", Focus(0.2, 0.75, false)),
    ("Body parts / Genitals", Focus(-0.04, 0.95, false)),
    ("Body parts / Teeth", Focus(0.6, 0.6, false)),
    ("Body parts / Eyes", Focus(0.66, 0.6, false)),
    ("Body parts / Head", Focus(0.64, 0.95, false)),
    ("Body parts / Ears", Focus(0.66, 0.8, false)),
    ("Body parts / Nails", Focus(-0.1, 1.5, false)),
    ("Body parts / Upper body", Focus(0.3, 1.6, false)),
    ("Body parts / Lower body", Focus(-0.4, 1.9, false)),
    ("Body shape / Breast & chest", Focus(0.22, 1.2, false)),
    ("Body shape / Belly", Focus(0.12, 1.3, false)),
    ("Body shape / Obliques", Focus(0.10, 1.35, false)),
    ("Body shape / Butt", Focus(-0.08, 1.3, true)),
    ("Body shape / Hips", Focus(-0.05, 1.5, false)),
    ("Body shape / Back", Focus(0.3, 1.6, true)),
    ("Body shape / Thighs", Focus(-0.35, 1.5, false)),
    ("Body shape / Calves", Focus(-0.65, 1.4, false)),
    ("Body shape / Neck", Focus(0.5, 0.95, false)),
    ("Body shape / Shoulders", Focus(0.42, 1.3, false)),
    ("Body shape / Upper arms", Focus(0.28, 1.5, false)),
    ("Body shape / Forearms", Focus(0.05, 1.6, false)),
    ("Tattoos / Arms", Focus(0.2, 1.7, false)),
    ("Tattoos / Hands", Focus(-0.08, 1.3, false)),
    ("Tattoos / Legs", Focus(-0.5, 1.9, false)),
    ("Tattoos / Back", Focus(0.3, 1.5, true)),
    ("Tattoos / Torso / Butt", Focus(-0.08, 1.3, true)),
    ("Tattoos / Torso", Focus(0.25, 1.4, false)),
    ("Tattoos / Face", Focus(0.64, 0.75, false)),
    ("Tattoos / Head", Focus(0.7, 0.9, true)),
    ("Tattoos / Neck", Focus(0.52, 0.8, false)),
    ("Piercings", Focus(0.64, 0.75, false)),
    ("Headwear", Focus(0.7, 1.1, false)),
    ("Eyewear", Focus(0.66, 0.8, false)),
    ("Face wear", Focus(0.64, 0.9, false)),
    ("Jewelry / Piercings", Focus(0.64, 0.75, false)),
    ("Jewelry / Necklaces", Focus(0.42, 1.0, false)),
    ("Jewelry / Anklets", Focus(-0.85, 1.2, false)),
    ("Jewelry", Focus(0.0, 1.7, false)),
    ("Hands", Focus(-0.08, 1.4, false)),
    ("Tops", Focus(0.28, 1.8, false)),
    ("Outerwear", Focus(0.2, 2.1, false)),
    ("Bottoms", Focus(-0.4, 2.0, false)),
    ("Underwear / Socks", Focus(-0.8, 1.4, false)),
    ("Underwear", Focus(0.05, 2.2, false)),
    ("Footwear", Focus(-0.85, 1.3, false)),
    ("Bags", Focus(0.25, 1.9, true)),
    ("Belts", Focus(0.0, 1.2, false)),
];

/// What to look at for the section at `place`.
pub fn focus(place: &str) -> Focus {
    FOCUS.iter().find(|f| place == f.0 || place.strip_prefix(f.0).is_some_and(|r| r.starts_with(" / "))).map_or(WHOLE, |f| f.1)
}

/// Raw controller analog axes used to control the camera (works for both Xbox & DualSense).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct PadAxes {
    /// Right stick X (`-1.0` left .. `+1.0` right).
    rx: f32,
    /// Right stick Y (`-1.0` down .. `+1.0` up).
    ry: f32,
    /// Left trigger (`LT` / `L2`, `0.0..=1.0`): zoom out.
    lt: f32,
    /// Right trigger (`RT` / `R2`, `0.0..=1.0`): zoom in.
    rt: f32,
}

/// Combined camera control input for one tick (after deadzones & clamping to `[-1, 1]`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct CameraInput {
    /// Horizontal orbit around the character (`-1.0..=1.0`).
    orbit: f32,
    /// Vertical height pan (`-1.0` down .. `+1.0` up).
    height: f32,
    /// Distance change (`-1.0` zoom in / closer .. `+1.0` zoom out / farther).
    zoom: f32,
}

/// Pure camera rig state (orbit angle, vertical height offset, zoom multiplier, smoothed pose).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Rig {
    /// Target orbit yaw around the character relative to `front` (`0` = front, `PI` = behind).
    orbit: f32,
    /// User vertical height offset added to `focus.0`.
    height_offset: f32,
    /// Distance multiplier applied to `focus.1`.
    zoom: f32,
    /// Smoothed `[height, distance, orbit]`.
    at: Option<[f32; 3]>,
}

impl Rig {
    fn reset_for(&mut self, focus: Focus) {
        self.zoom = 1.0;
        self.height_offset = 0.0;
        self.orbit = if focus.2 { PI } else { 0.0 };
    }

    /// Advances orbit, vertical height offset, and zoom by `dt` seconds and returns smoothed
    /// `[height, distance, orbit]`.
    fn step(&mut self, focus: Focus, input: CameraInput, dt: f32) -> [f32; 3] {
        let dt = dt.clamp(0.0, 0.2);
        let zoom_base = if self.zoom <= 0.0 { 1.0 } else { self.zoom };
        self.zoom = (zoom_base * (1.0 + input.zoom.clamp(-1.0, 1.0) * ZOOM_SPEED * dt)).clamp(MIN_ZOOM, MAX_ZOOM);

        let goal_distance = (focus.1 * self.zoom).clamp(MIN_DISTANCE, MAX_DISTANCE);
        // Keep `zoom` consistent with the distance clamp so reversing zoom has no dead zone.
        if focus.1 > 0.0 {
            self.zoom = (goal_distance / focus.1).clamp(MIN_ZOOM, MAX_ZOOM);
        }

        // Scale vertical pan speed smoothly with distance so close-up framing is precise.
        let height_speed = HEIGHT_SPEED * (goal_distance / 1.5).clamp(0.45, 1.35);
        let min_off = MIN_HEIGHT - focus.0;
        let max_off = MAX_HEIGHT - focus.0;
        self.height_offset = (self.height_offset + input.height.clamp(-1.0, 1.0) * height_speed * dt).clamp(min_off, max_off);
        let goal_height = (focus.0 + self.height_offset).clamp(MIN_HEIGHT, MAX_HEIGHT);

        self.orbit = wrap(self.orbit + input.orbit.clamp(-1.0, 1.0) * ORBIT_SPEED * dt);

        let goal = [goal_height, goal_distance, self.orbit];
        let at = match self.at {
            None => goal,
            Some(a) => [
                a[0] + (goal[0] - a[0]) * FOLLOW,
                a[1] + (goal[1] - a[1]) * FOLLOW,
                wrap(a[2] + wrap(goal[2] - a[2]) * FOLLOW),
            ],
        };
        self.at = Some(at);
        at
    }
}

/// Computes `(camera_pos, target_pos)` for a ped at `pos` facing `front` with smoothed `[height, distance, orbit]`.
fn camera_pose(pos: Vec3, front: f32, at: [f32; 3]) -> (Vec3, Vec3) {
    let angle = wrap(front + at[2]);
    let ahead = viper_rt::math::forward(angle);
    // Keep the character right of center so the menu/wardrobe list sits cleanly on the left.
    let aside = Vec3::new(ahead.y, -ahead.x, 0.0) * (at[1] * 0.16);
    let target = Vec3::new(pos.x, pos.y, pos.z + at[0]) + aside;
    let from = target + ahead * at[1] + Vec3::new(0.0, 0.0, at[1] * 0.05);
    (from, target)
}

#[derive(Default)]
struct State {
    on: bool,
    cam: Option<Camera>,
    focus: Option<Focus>,
    rig: Rig,
    /// The character's base facing direction captured when the camera starts.
    front: Option<f32>,
    /// Whom the camera is for, if it isn't the player.
    target: Option<ScriptHandle>,
    held: Vec<ScriptHandle>,
    /// When the camera was last put on screen.
    shown: u64,
    last: u64,
    running: bool,
}

#[derive(Clone, Default)]
pub struct Shared(Rc<RefCell<State>>);

fn freeze(who: ScriptHandle, on: bool) {
    let mut a = Args::new();
    a.handle(who).bool(on);
    // SAFETY: (Handle entity, bool); inside VIper's hook, where actions and timers run. The code
    // was checked before anything was held.
    unsafe { raw::call(&FREEZE, &a, 0) };
}

impl Shared {
    /// Looks at a part of the player until [`Shared::off`].
    pub fn look(&self, g: &Game<'_>, focus: Focus) {
        let Ok(mut s) = self.0.try_borrow_mut() else { return };
        if s.focus != Some(focus) {
            s.rig.reset_for(focus);
            s.focus = Some(focus);
        }
        s.on = true;
        if s.running {
            return;
        }
        s.running = true;
        s.last = g.now_ms();
        let me = self.0.clone();
        g.every(TICK_MS, move |g| {
            let Ok(mut s) = me.try_borrow_mut() else { return Ok(Flow::Continue) };
            if !s.on {
                s.running = false;
                return Ok(Flow::Stop);
            }
            if let Err(e) = s.tick(g) {
                viper::log!("camera: {e}");
            }
            Ok(Flow::Continue)
        });
    }

    /// Whom to look at (`None`: the player).
    pub fn aim(&self, target: Option<ScriptHandle>) {
        let Ok(mut s) = self.0.try_borrow_mut() else { return };
        if s.target != target {
            s.target = target;
            s.rig.at = None;
            s.front = None;
        }
    }

    pub fn off(&self, g: &Game<'_>) {
        let Ok(mut s) = self.0.try_borrow_mut() else { return };
        s.on = false;
        s.focus = None;
        s.rig.at = None;
        s.front = None;
        s.let_go(g);
        let Some(old) = s.cam.take() else { return };
        if let Err(e) = g.stop_rendering_cameras(250) {
            viper::log!("camera: {e}");
        }
        // Let the blend back finish before the camera goes.
        g.after(400, move |_| {
            old.destroy();
            Ok(())
        });
    }
}

/// An angle between -pi and pi.
fn wrap(a: f32) -> f32 {
    viper_rt::math::wrap_angle(a)
}

#[inline]
fn stronger_f32(a: f32, b: f32) -> f32 {
    if b.abs() > a.abs() { b } else { a }
}

#[inline]
fn finite_unit(v: f32) -> f32 {
    if v.is_finite() { v.clamp(-1.0, 1.0) } else { 0.0 }
}

#[inline]
fn finite_trigger(v: f32) -> f32 {
    if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 }
}

/// Applies a per-axis stick deadzone and smoothly rescales the active range to `0.0..=1.0`.
fn apply_deadzone(v: f32, deadzone: f32) -> f32 {
    let v = finite_unit(v);
    let a = v.abs();
    if a <= deadzone {
        0.0
    } else {
        ((a - deadzone) / (1.0 - deadzone)).copysign(v)
    }
}

/// Applies a trigger deadzone and smoothly rescales the active range to `0.0..=1.0`.
fn apply_trigger_deadzone(v: f32, deadzone: f32) -> f32 {
    let v = finite_trigger(v);
    if v <= deadzone {
        0.0
    } else {
        (v - deadzone) / (1.0 - deadzone)
    }
}

fn combine_pad_axes(a: PadAxes, b: PadAxes) -> PadAxes {
    PadAxes {
        rx: stronger_f32(a.rx, b.rx),
        ry: stronger_f32(a.ry, b.ry),
        lt: a.lt.max(b.lt),
        rt: a.rt.max(b.rt),
    }
}

/// Combines keyboard keys and raw controller axes into camera movement input.
fn combine_input(table: &KeyTable, pad: PadAxes) -> CameraInput {
    let key = |a: Key, b: Key| f32::from(u8::from(table.is_down(b))) - f32::from(u8::from(table.is_down(a)));
    let shift = table.is_down(Key::Shift);
    let kb_orbit = key(Key::Insert, Key::Delete);
    let kb_zoom = if shift { 0.0 } else { key(Key::Home, Key::End) };
    let kb_height = (key(Key::Numpad3, Key::Numpad9) + if shift { key(Key::End, Key::Home) } else { 0.0 }).clamp(-1.0, 1.0);

    let pad_orbit = apply_deadzone(pad.rx, STICK_DEAD_ZONE);
    let pad_height = apply_deadzone(pad.ry, STICK_DEAD_ZONE);
    let pad_lt = apply_trigger_deadzone(pad.lt, TRIGGER_DEAD_ZONE);
    let pad_rt = apply_trigger_deadzone(pad.rt, TRIGGER_DEAD_ZONE);
    // LT/L2 zooms out (+), RT/R2 zooms in (-).
    let pad_zoom = pad_lt - pad_rt;

    CameraInput {
        orbit: (kb_orbit + pad_orbit).clamp(-1.0, 1.0),
        height: (kb_height + pad_height).clamp(-1.0, 1.0),
        zoom: (kb_zoom + pad_zoom).clamp(-1.0, 1.0),
    }
}

/// Whether any keyboard key is physically held down (used to ignore LARP's keyboard stand-in pad).
fn keyboard_busy(table: &KeyTable) -> bool {
    (0x08u8..=0xFE).any(|vk| table.vk_down(vk))
}

/// Reads Right Stick and LT/RT from the game's own pad devices (`PAD_DEVICES`), which carry
/// whatever controller the runtime feeds the game — including native DualSense and Xbox pads —
/// even while an open mod menu disables game control actions.
#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
fn read_game_device_axes() -> PadAxes {
    use viper_rt::layout::game as g;
    if !viper_rt::link::is_linked() {
        return PadAxes::default();
    }
    let vtable = viper_rt::link::game_addr(g::PAD_DEVICE_VTABLE);
    let mut out = PadAxes::default();
    for i in 0..g::PAD_DEVICE_COUNT {
        let dev = viper_rt::link::game_addr(g::PAD_DEVICES) + i * g::PAD_DEVICE_STRIDE;
        // SAFETY: static pad-device array of the linked game image; verified by vtable match.
        unsafe {
            use core::ptr::read_volatile as rd;
            if rd(dev as *const usize) != vtable {
                continue;
            }
            if rd((dev + g::PAD_DEVICE_CONNECTED) as *const u8) != 1 {
                continue;
            }
            let lt = finite_trigger(rd((dev + PAD_DEVICE_TRIGGERS) as *const f32));
            let rt = finite_trigger(rd((dev + PAD_DEVICE_TRIGGERS + 4) as *const f32));
            let rx = finite_unit(rd((dev + g::PAD_DEVICE_STICKS + 8) as *const f32));
            // The game negates stick Y when writing PAD_DEVICE_STICKS (`0x007A_44EB..0x007A_450A`).
            let ry = finite_unit(-rd((dev + g::PAD_DEVICE_STICKS + 12) as *const f32));
            out = combine_pad_axes(out, PadAxes { rx, ry, lt, rt });
        }
    }
    out
}

#[cfg(not(all(target_os = "windows", target_arch = "x86_64")))]
fn read_game_device_axes() -> PadAxes {
    PadAxes::default()
}

/// Reads Right Stick and LT/RT from every available controller source:
/// XInput (Xbox pads), GameInput (Xbox / DualSense / scripted pads), and the game's own
/// `PAD_DEVICES` (works under LARP/Vodka/Darner even when XInput & GameInputCreate are absent).
fn read_pad_axes(keyboard_busy: bool) -> PadAxes {
    let mut out = PadAxes::default();
    if viper_rt::win32::focused_window().is_some() {
        for user_index in 0..4u32 {
            if let Some(st) = viper_rt::win32::xinput_get_state(user_index) {
                let gp = st.gamepad;
                let axes = PadAxes {
                    rx: finite_unit(f32::from(gp.thumb_rx) / 32767.0),
                    ry: finite_unit(f32::from(gp.thumb_ry) / 32767.0),
                    lt: finite_trigger(f32::from(gp.left_trigger) / 255.0),
                    rt: finite_trigger(f32::from(gp.right_trigger) / 255.0),
                };
                out = combine_pad_axes(out, axes);
            }
        }
    }
    if !keyboard_busy {
        if let Some(gi) = viper_rt::pad::read_gameinput() {
            let axes = PadAxes {
                rx: finite_unit(gi.right_x),
                ry: finite_unit(gi.right_y),
                lt: finite_trigger(gi.left_trigger),
                rt: finite_trigger(gi.right_trigger),
            };
            out = combine_pad_axes(out, axes);
        }
        out = combine_pad_axes(out, read_game_device_axes());
    }
    out
}

impl State {
    fn let_go(&mut self, g: &Game<'_>) {
        for old in self.held.drain(..) {
            if g.entity_from_handle(old).is_ok() {
                freeze(old, false);
            }
        }
    }

    fn subject<'g>(&self, g: &'g Game<'_>) -> Result<Ped<'g>> {
        match self.target {
            Some(who) => g.ped_from_handle(who).ok_or(Error::EntityGone),
            None => Ok(*g.player()?),
        }
    }

    /// Holds the player still, whoever they are now, and the character the camera is for.
    fn hold(&mut self, g: &Game<'_>) {
        if !catalog::code_is(FREEZE.handler.rva, &FREEZE_CODE) {
            return;
        }
        let Ok(me) = g.player() else { return };
        let mut want: Vec<ScriptHandle> = Vec::new();
        for p in [Some(*me), self.target.and_then(|h| g.ped_from_handle(h))].into_iter().flatten() {
            if !p.vehicle().is_ok_and(|v| v.is_some()) {
                want.extend(p.entity().handle().ok());
            }
        }
        if self.held != want {
            self.let_go(g);
            for &who in &want {
                freeze(who, true);
            }
            self.held = want;
        }
    }

    fn tick(&mut self, g: &Game<'_>) -> Result<()> {
        let now = g.now_ms();
        let dt = (now.saturating_sub(self.last) as f32 / 1000.0).min(0.2);
        self.last = now;
        let Some(focus) = self.focus else { return Ok(()) };
        let me = self.subject(g)?;
        let (pos, heading) = (me.position()?, me.heading()?);
        let front = *self.front.get_or_insert(heading);
        self.hold(g);

        let table = keys::read_game_keyboard();
        let pad = read_pad_axes(keyboard_busy(&table));
        let input = combine_input(&table, pad);
        let at = self.rig.step(focus, input, dt);
        let (from, target) = camera_pose(pos, front, at);

        let cam = match self.cam {
            Some(c) => c,
            None => {
                if g.cameras_rendering() {
                    // A scene of the game, or our own camera going away: later.
                    return Ok(());
                }
                let view = g.gameplay_camera();
                let c = g.create_camera(from, view.rotation, FOV)?;
                c.look_at(from, target)?;
                if let Err(e) = g.render_cameras(&c, 250) {
                    c.destroy();
                    return Err(e);
                }
                viper::log!("camera: on");
                self.shown = now;
                self.cam = Some(c);
                c
            }
        };
        if cam.look_at(from, target).is_err() {
            // The game took the camera away (a cutscene, a loading screen).
            viper::log!("camera: gone");
            self.cam = None;
        } else if now > self.shown + SHOWN_MS && !g.cameras_rendering() {
            // The game went back to its own camera by itself.
            viper::log!("camera: the game switched it off; on again");
            self.shown = now;
            g.render_cameras(&cam, 0)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty_keys() -> KeyTable {
        KeyTable([0; 256])
    }

    fn keys_with(keys: &[Key]) -> KeyTable {
        let mut buf = [0u8; 256];
        for &k in keys {
            buf[k.vk() as usize] = 0x80;
        }
        KeyTable(buf)
    }

    #[test]
    fn deadzone_filters_drift_and_rescales_smoothly() {
        assert_eq!(apply_deadzone(0.0, STICK_DEAD_ZONE), 0.0);
        assert_eq!(apply_deadzone(0.19, STICK_DEAD_ZONE), 0.0);
        assert_eq!(apply_deadzone(-0.20, STICK_DEAD_ZONE), 0.0);
        assert_eq!(apply_deadzone(f32::NAN, STICK_DEAD_ZONE), 0.0);
        assert_eq!(apply_deadzone(f32::INFINITY, STICK_DEAD_ZONE), 0.0);
        assert!((apply_deadzone(1.0, STICK_DEAD_ZONE) - 1.0).abs() < 1e-6);
        assert!((apply_deadzone(-1.0, STICK_DEAD_ZONE) + 1.0).abs() < 1e-6);
        let mid = apply_deadzone(0.60, STICK_DEAD_ZONE);
        assert!((mid - 0.5).abs() < 1e-5, "expected 0.5, got {mid}");

        assert_eq!(apply_trigger_deadzone(0.05, TRIGGER_DEAD_ZONE), 0.0);
        assert_eq!(apply_trigger_deadzone(f32::NAN, TRIGGER_DEAD_ZONE), 0.0);
        assert!((apply_trigger_deadzone(1.0, TRIGGER_DEAD_ZONE) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn combine_pad_axes_picks_strongest_source_across_xbox_and_dualsense() {
        let xinput = PadAxes { rx: 0.0, ry: 0.0, lt: 0.0, rt: 0.0 };
        let dualsense = PadAxes { rx: -0.75, ry: 0.6, lt: 0.0, rt: 0.9 };
        let merged = combine_pad_axes(xinput, dualsense);
        assert_eq!(merged, dualsense);

        let stronger_x = PadAxes { rx: 0.85, ry: -0.2, lt: 0.5, rt: 0.1 };
        let merged2 = combine_pad_axes(dualsense, stronger_x);
        assert!((merged2.rx - 0.85).abs() < 1e-6);
        assert!((merged2.ry - 0.6).abs() < 1e-6);
        assert!((merged2.lt - 0.5).abs() < 1e-6);
        assert!((merged2.rt - 0.9).abs() < 1e-6);
    }

    #[test]
    fn controller_and_keyboard_inputs_map_orbit_height_and_zoom() {
        // Right stick right/up + RT (zoom in)
        let pad = PadAxes { rx: 1.0, ry: 1.0, lt: 0.0, rt: 1.0 };
        let inp = combine_input(&empty_keys(), pad);
        assert!((inp.orbit - 1.0).abs() < 1e-6);
        assert!((inp.height - 1.0).abs() < 1e-6);
        assert!((inp.zoom + 1.0).abs() < 1e-6); // RT zooms in (negative distance delta)

        // LT zooms out (positive distance delta)
        let inp_lt = combine_input(&empty_keys(), PadAxes { lt: 1.0, ..PadAxes::default() });
        assert!((inp_lt.zoom - 1.0).abs() < 1e-6);

        // Keyboard Home zooms in, End zooms out
        let kb_in = combine_input(&keys_with(&[Key::Home]), PadAxes::default());
        assert!((kb_in.zoom + 1.0).abs() < 1e-6);
        assert_eq!(kb_in.height, 0.0);

        // Shift + Home / End and Num9 / Num3 move height up / down without zooming
        let kb_shift_up = combine_input(&keys_with(&[Key::Shift, Key::Home]), PadAxes::default());
        assert!((kb_shift_up.height - 1.0).abs() < 1e-6);
        assert_eq!(kb_shift_up.zoom, 0.0);

        let kb_num_down = combine_input(&keys_with(&[Key::Numpad3]), PadAxes::default());
        assert!((kb_num_down.height + 1.0).abs() < 1e-6);
    }

    #[test]
    fn rig_orbits_smoothly_and_wraps_shortest_arc_across_pi() {
        let mut rig = Rig::default();
        let butt = focus("Body shape / Butt");
        assert!(butt.2, "Butt focus should start from behind");
        rig.reset_for(butt);
        assert!((rig.orbit - PI).abs() < 1e-6);

        // First tick initializes at PI
        let at0 = rig.step(butt, CameraInput::default(), 0.033);
        assert!((at0[2] - PI).abs() < 1e-6);

        // Orbit right across +PI -> -PI boundary; shortest-arc smoothing must stay near +/-PI
        let at1 = rig.step(butt, CameraInput { orbit: 1.0, ..CameraInput::default() }, 0.1);
        assert!(at1[2].abs() > 2.5, "orbit wrapped wrong way: {}", at1[2]);
    }

    #[test]
    fn rig_clamps_zoom_and_height_without_dead_lag() {
        let mut rig = Rig::default();
        let breast = focus("Body shape / Breast & chest");
        rig.reset_for(breast);

        // Zoom in heavily with RT -> clamped at MIN_DISTANCE / MIN_ZOOM
        for _ in 0..80 {
            rig.step(breast, CameraInput { zoom: -1.0, ..CameraInput::default() }, 0.05);
        }
        let zoomed_in = rig.step(breast, CameraInput::default(), 0.05);
        assert!(zoomed_in[1] >= MIN_DISTANCE - 1e-4);
        assert!(zoomed_in[1] < breast.1 * 0.6);

        // Immediately zooming out with LT must move distance up on the very first step
        let before_zoom = rig.zoom;
        rig.step(breast, CameraInput { zoom: 1.0, ..CameraInput::default() }, 0.05);
        assert!(rig.zoom > before_zoom);

        // Pan up heavily -> clamped at MAX_HEIGHT
        for _ in 0..80 {
            rig.step(breast, CameraInput { height: 1.0, ..CameraInput::default() }, 0.05);
        }
        assert!((breast.0 + rig.height_offset - MAX_HEIGHT).abs() < 1e-4);

        // Immediately panning down must reduce height_offset right away (no accumulated overshoot)
        let before_h = rig.height_offset;
        rig.step(breast, CameraInput { height: -1.0, ..CameraInput::default() }, 0.05);
        assert!(rig.height_offset < before_h);

        // Pan down heavily -> clamped at MIN_HEIGHT
        for _ in 0..120 {
            rig.step(breast, CameraInput { height: -1.0, ..CameraInput::default() }, 0.05);
        }
        assert!((breast.0 + rig.height_offset - MIN_HEIGHT).abs() < 1e-4);
    }

    #[test]
    fn camera_pose_orbits_and_raises_target_z() {
        let pos = Vec3::new(10.0, 20.0, 5.0);
        let (from_front, target_front) = camera_pose(pos, 0.0, [0.2, 1.5, 0.0]);
        let (from_back, target_back) = camera_pose(pos, 0.0, [0.2, 1.5, PI]);
        // At heading 0, forward is +Y; front camera sits at +Y, back camera sits at -Y
        assert!(from_front.y > pos.y + 1.0);
        assert!(from_back.y < pos.y - 1.0);
        assert!((target_front.z - (pos.z + 0.2)).abs() < 1e-5);
        assert!((target_back.z - (pos.z + 0.2)).abs() < 1e-5);

        let (from_high, target_high) = camera_pose(pos, 0.0, [0.7, 1.5, 0.0]);
        assert!(target_high.z > target_front.z + 0.49);
        assert!(from_high.z > from_front.z + 0.49);
    }
}
