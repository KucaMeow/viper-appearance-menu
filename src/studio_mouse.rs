//! Fine-precision mouse + progressive controller/keyboard scrubbing for the modern wide Studio UI
//! (`screen/Screen.hx`).
//!
//! - Uses `viper_rt::win32` (`focused_window`, `set_window_long_ptr`, `call_window_proc`,
//!   `async_key_down`, and PEB-resolved `user32.dll` `GetClientRect` / `GetCursorPos` /
//!   `ScreenToClient`) — strict `imports=0`, `tls=False`, `#![no_std]`.
//! - When the Studio panel is open:
//!   - Over the left panel (`36..760`): hover highlights rows, left-click/drag on a slider track
//!     scrubs exact continuous float values at 60 FPS (hold Shift = `0.1×` fine precision),
//!     right-click on a slider resets to Vanilla `0`, mouse wheel scrolls rows or nudges a slider,
//!     and mouse clicks/wheel are consumed so the character never punches/shoots in-game.
//!   - Outside the left panel: right-click drag orbits the 60–240 Hz Studio Camera 1:1,
//!     middle-click drag pans vertically, and mouse wheel zooms smoothly!

use core::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU32, Ordering};

/// Virtual 1920x1080 panel geometry — kept 1-to-1 with `screen/Screen.hx::View`.
#[derive(Clone, Copy, Debug)]
pub struct PanelLayout;

impl PanelLayout {
    pub const STAGE_W: f32 = 1920.0;
    pub const STAGE_H: f32 = 1080.0;

    pub const PANEL_X: f32 = 36.0;
    pub const PANEL_Y: f32 = 38.0;
    pub const PANEL_W: f32 = 724.0;
    pub const PANEL_H: f32 = 846.0;

    pub const ROW_X: f32 = 56.0;
    pub const ROW_W: f32 = 680.0;
    pub const LIST_Y: f32 = 172.0;
    pub const ROW_H: f32 = 58.0;
    pub const ROWS: usize = 10;

    pub const TRACK_X: f32 = 420.0;
    pub const TRACK_W: f32 = 210.0;
    /// Generous horizontal grab padding around the track ends so hitting 0% / 100% is effortless.
    pub const TRACK_GRAB_PAD: f32 = 16.0;

    /// Maps window client coordinates `(cx, cy)` inside `(client_w, client_h)` to `1920x1080`
    /// stage coordinates.
    #[inline]
    pub fn client_to_stage(cx: f32, cy: f32, client_w: f32, client_h: f32) -> (f32, f32) {
        if client_w <= 1.0 || client_h <= 1.0 {
            return (0.0, 0.0);
        }
        let sx = (cx / client_w) * Self::STAGE_W;
        let sy = (cy / client_h) * Self::STAGE_H;
        (sx.clamp(0.0, Self::STAGE_W), sy.clamp(0.0, Self::STAGE_H))
    }

    /// Returns `true` if stage coordinate `(sx, sy)` is over the left Studio panel card.
    #[inline]
    pub fn in_panel(sx: f32, sy: f32) -> bool {
        sx >= Self::PANEL_X
            && sx <= Self::PANEL_X + Self::PANEL_W
            && sy >= Self::PANEL_Y
            && sy <= Self::PANEL_Y + Self::PANEL_H
    }

    /// Returns the visible row index `0..visible_count` under `(sx, sy)`, if any.
    #[inline]
    pub fn hit_row(sx: f32, sy: f32, visible_count: usize) -> Option<usize> {
        let count = visible_count.min(Self::ROWS);
        if count == 0 || sx < Self::ROW_X || sx > Self::ROW_X + Self::ROW_W {
            return None;
        }
        if sy < Self::LIST_Y {
            return None;
        }
        let rel = sy - Self::LIST_Y;
        let idx = (rel / Self::ROW_H) as usize;
        if idx < count {
            Some(idx)
        } else {
            None
        }
    }

    /// Returns `true` if `sx` lies within the interactive slider track zone (with grab padding).
    #[inline]
    pub fn on_slider_track(sx: f32) -> bool {
        sx >= Self::TRACK_X - Self::TRACK_GRAB_PAD
            && sx <= Self::TRACK_X + Self::TRACK_W + Self::TRACK_GRAB_PAD
    }

    /// Maps stage `sx` onto normalized `0.0..=1.0` along the slider track.
    #[inline]
    pub fn slider_norm_from_x(sx: f32) -> f32 {
        ((sx - Self::TRACK_X) / Self::TRACK_W).clamp(0.0, 1.0)
    }

    /// Computes a continuous drag normalized value (`0.0..=1.0`), supporting `0.1×` fine precision
    /// when `fine_shift` is held relative to `(anchor_x, anchor_norm)`.
    #[inline]
    pub fn drag_norm(sx: f32, anchor_x: f32, anchor_norm: f32, fine_shift: bool) -> f32 {
        if fine_shift {
            let delta = ((sx - anchor_x) / Self::TRACK_W) * 0.10;
            (anchor_norm + delta).clamp(0.0, 1.0)
        } else {
            Self::slider_norm_from_x(sx)
        }
    }
}

/// Progressive velocity curve for controller D-Pad / keyboard arrow single-tap ±1 + hold-to-scrub
/// on slider rows.
#[derive(Clone, Copy, Debug, Default)]
pub struct ScrubAccel {
    dir: i8,
    hold_ms: u64,
    last_ms: u64,
    last_edge_ms: u64,
    accum: f32,
}

impl ScrubAccel {
    /// Hold duration before continuous scrolling begins after an initial single-tap ±1 step.
    pub const TAP_REPEAT_DELAY_MS: u64 = 260;

    pub const fn new() -> Self {
        Self {
            dir: 0,
            hold_ms: 0,
            last_ms: 0,
            last_edge_ms: 0,
            accum: 0.0,
        }
    }

    #[inline]
    pub fn dir(&self) -> i8 {
        self.dir
    }

    pub fn reset(&mut self) {
        self.dir = 0;
        self.hold_ms = 0;
        self.last_ms = 0;
        self.accum = 0.0;
    }

    /// Returns `true` if `ScrubAccel` already emitted an immediate rising-edge tap step within the
    /// last `90 ms`, so `Event::Side` does not double-step the same tap while allowing fast repeat taps.
    #[inline]
    pub fn recently_stepped_edge(&self, now_ms: u64) -> bool {
        self.last_edge_ms != 0 && now_ms.saturating_sub(self.last_edge_ms) <= 90
    }

    /// Advances single-tap + hold-to-scrub for `dir` (`-1`, `0`, `+1`) at timestamp `now_ms`.
    /// - On rising edge (`dir != self.dir`): immediately returns `(dir as f32) * mod_mult`
    ///   (`±1.0` single step, `±0.20` with `LT`/`Shift` Fine, `±3.00` with `RT`/`Ctrl` Fast!).
    /// - During the `260 ms` post-tap repeat delay: returns `0.0` so taps never double-step.
    /// - After `260 ms` continuous hold: smoothly ramps from `1×` to `4×` over `1.2 s`.
    pub fn tick(&mut self, dir: i8, now_ms: u64, fine: bool, fast: bool) -> f32 {
        if dir == 0 {
            self.reset();
            return 0.0;
        }
        let mod_mult = if fine {
            0.20
        } else if fast {
            3.00
        } else {
            1.00
        };
        if dir != self.dir {
            self.dir = dir;
            self.hold_ms = 0;
            self.last_ms = now_ms;
            self.last_edge_ms = now_ms;
            self.accum = 0.0;
            return (dir as f32) * mod_mult;
        }
        let dt_ms = now_ms.saturating_sub(self.last_ms).min(100);
        self.last_ms = now_ms;
        self.hold_ms = self.hold_ms.saturating_add(dt_ms);
        if self.hold_ms < Self::TAP_REPEAT_DELAY_MS || dt_ms == 0 {
            return 0.0;
        }
        let ramp = ((self.hold_ms - Self::TAP_REPEAT_DELAY_MS) as f32 / 1200.0).clamp(0.0, 1.0);
        let speed = 1.0 + 3.0 * ramp * ramp; // 1x -> 4x smooth quadratic acceleration
        // Base repeat rate: ~12 standard steps/second at 1x speed.
        let delta_steps = (dt_ms as f32 / 1000.0) * 12.0 * speed * mod_mult;
        self.accum += delta_steps;
        if self.accum >= 0.05 {
            let out = self.accum * (dir as f32);
            self.accum = 0.0;
            out
        } else {
            0.0
        }
    }
}

/// Snapshot of mouse inputs drained on the game thread each frame while Studio UI is open.
#[derive(Clone, Copy, Debug, Default)]
pub struct MouseFrame {
    pub active: bool,
    /// `true` ONLY when the OS cursor is center-trapped by the runtime (`RAW_CURSOR_MODE`) and
    /// our Scaleform virtual dot must be drawn; `false` when the real 240 Hz native Windows arrow
    /// cursor is free and visible (zero double cursor, zero ~15 Hz script-tick choppiness!).
    pub draw_overlay_cursor: bool,
    pub sx: f32,
    pub sy: f32,
    pub moved: bool,
    pub l_down: bool,
    pub l_clicked: bool,
    pub r_clicked: bool,
    pub wheel_steps: i32,
    pub shift: bool,
    pub ctrl: bool,
}

/// Pure warp-resistant cursor integrator: when the game or runtime keeps re-centering the OS
/// cursor (`SetCursorPos(cw/2, ch/2)`) because no KB&M mod is loaded, raw `WM_INPUT` relative
/// deltas `(dx, dy)` still move our Scaleform Studio cursor smoothly across the entire `1920x1080`
/// stage, while genuine non-centered OS cursor moves snap directly to exact client coordinates!
#[derive(Clone, Copy, Debug)]
pub struct VirtualCursor {
    pub sx: f32,
    pub sy: f32,
    pub raw_active: bool,
}

impl Default for VirtualCursor {
    fn default() -> Self {
        Self::new()
    }
}

impl VirtualCursor {
    pub const fn new() -> Self {
        // Default initial cursor right over the slider track area so moving the mouse immediately
        // lands near the active sliders even when the OS cursor was center-warped by the game!
        Self { sx: 480.0, sy: 340.0, raw_active: false }
    }

    /// Returns `true` if client `(cx, cy)` sits within ±4 px of the window center `(cw/2, ch/2)`,
    /// which indicates a game/runtime `SetCursorPos` center warp rather than real mouse motion.
    #[inline]
    pub fn is_center_warp(cx: f32, cy: f32, cw: f32, ch: f32) -> bool {
        cw > 64.0
            && ch > 64.0
            && (cx - cw * 0.5).abs() <= 4.0
            && (cy - ch * 0.5).abs() <= 4.0
    }

    /// Applies one `WM_INPUT` relative mouse delta `(dx, dy)` in client pixels onto virtual stage
    /// coordinates `(0..=1920, 0..=1080)`.
    pub fn apply_raw_delta(&mut self, dx: i32, dy: i32, cw: f32, ch: f32) -> (f32, f32) {
        if dx != 0 || dy != 0 {
            let scale_x = PanelLayout::STAGE_W / cw.max(320.0);
            let scale_y = PanelLayout::STAGE_H / ch.max(240.0);
            self.sx = (self.sx + dx as f32 * scale_x).clamp(0.0, PanelLayout::STAGE_W);
            self.sy = (self.sy + dy as f32 * scale_y).clamp(0.0, PanelLayout::STAGE_H);
            self.raw_active = true;
        }
        (self.sx, self.sy)
    }

    /// Accepts an OS `WM_MOUSEMOVE` client coordinate `(cx, cy)`. Ignores artificial center warps
    /// once raw-delta mode has been observed, and syncs directly when the OS cursor moves freely.
    pub fn apply_client_pos(&mut self, cx: f32, cy: f32, cw: f32, ch: f32) -> Option<(f32, f32)> {
        if self.raw_active && Self::is_center_warp(cx, cy, cw, ch) {
            return None;
        }
        let (sx, sy) = PanelLayout::client_to_stage(cx, cy, cw, ch);
        if !Self::is_center_warp(cx, cy, cw, ch) {
            self.raw_active = false;
        }
        self.sx = sx;
        self.sy = sy;
        Some((sx, sy))
    }
}

// --- Lock-free WndProc <-> game-thread shared state ---
static UI_ACTIVE: AtomicBool = AtomicBool::new(false);
static MOUSE_SEEN: AtomicBool = AtomicBool::new(false);
static CURSOR_SX_BITS: AtomicU32 = AtomicU32::new(480.0f32.to_bits());
static CURSOR_SY_BITS: AtomicU32 = AtomicU32::new(340.0f32.to_bits());
static RAW_CURSOR_MODE: AtomicBool = AtomicBool::new(false);
static CENTER_WARP_STREAK: AtomicU32 = AtomicU32::new(0);
static LAST_FREE_MOUSEMOVE_MS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
static SHOW_CURSOR_ADDED: AtomicI32 = AtomicI32::new(0);
static MOVED_FLAG: AtomicBool = AtomicBool::new(false);
static L_DOWN_PANEL: AtomicBool = AtomicBool::new(false);
static L_CLICK_EDGE: AtomicBool = AtomicBool::new(false);
static R_CLICK_EDGE: AtomicBool = AtomicBool::new(false);
static WHEEL_PANEL: AtomicI32 = AtomicI32::new(0);
static LAST_WM_LBTN_MS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
static LAST_WM_RBTN_MS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

// Camera mouse drag state (WndProc thread only, stored atomically for clean reset).
static CAM_DRAG_MODE: AtomicI32 = AtomicI32::new(0); // 0=none, 1=orbit(RMB), 2=pan(MMB)
static CAM_LAST_X: AtomicI32 = AtomicI32::new(0);
static CAM_LAST_Y: AtomicI32 = AtomicI32::new(0);

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
static HOOKED_HWND: AtomicIsize = AtomicIsize::new(0);
#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
static ORIG_WNDPROC: AtomicIsize = AtomicIsize::new(0);

/// Sets whether the Studio UI is currently visible and accepting mouse input.
pub fn set_active(on: bool) {
    let prev = UI_ACTIVE.swap(on, Ordering::SeqCst);
    if !on && prev {
        L_DOWN_PANEL.store(false, Ordering::Relaxed);
        L_CLICK_EDGE.store(false, Ordering::Relaxed);
        R_CLICK_EDGE.store(false, Ordering::Relaxed);
        WHEEL_PANEL.store(0, Ordering::Relaxed);
        CAM_DRAG_MODE.store(0, Ordering::Relaxed);
        RAW_CURSOR_MODE.store(false, Ordering::Relaxed);
        CENTER_WARP_STREAK.store(0, Ordering::Relaxed);
        win::restore_os_cursor_visibility();
    } else if on && !prev {
        RAW_CURSOR_MODE.store(false, Ordering::Relaxed);
        CENTER_WARP_STREAK.store(0, Ordering::Relaxed);
        ensure_hooked();
        win::release_cursor_clip();
        win::ensure_os_cursor_visible();
    }
}

/// Clears the visible mouse cursor indicator (e.g. when the player switches back to controller
/// D-Pad/stick navigation).
pub fn hide_cursor() {
    MOUSE_SEEN.store(false, Ordering::Relaxed);
}

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
mod win {
    use super::*;
    use core::ffi::c_void;
    use viper_rt::win32::{self, Hwnd};

    const GWLP_WNDPROC: i32 = -4;
    const WM_SETCURSOR: u32 = 0x0020;
    const WM_INPUT: u32 = 0x00FF;
    const WM_MOUSEMOVE: u32 = 0x0200;
    const WM_LBUTTONDOWN: u32 = 0x0201;
    const WM_LBUTTONUP: u32 = 0x0202;
    const WM_RBUTTONDOWN: u32 = 0x0204;
    const WM_RBUTTONUP: u32 = 0x0205;
    const WM_MBUTTONDOWN: u32 = 0x0207;
    const WM_MBUTTONUP: u32 = 0x0208;
    const WM_MOUSEWHEEL: u32 = 0x020A;
    const HTCLIENT: usize = 1;

    const RID_INPUT: u32 = 0x1000_0003;
    const RIM_TYPEMOUSE: u32 = 0;
    const RIDEV_INPUTSINK: u32 = 0x0000_0100;
    const MOUSE_MOVE_ABSOLUTE: u16 = 0x0001;
    const RI_MOUSE_LEFT_BUTTON_DOWN: u16 = 0x0001;
    const RI_MOUSE_LEFT_BUTTON_UP: u16 = 0x0002;
    const RI_MOUSE_RIGHT_BUTTON_DOWN: u16 = 0x0004;
    const RI_MOUSE_RIGHT_BUTTON_UP: u16 = 0x0008;
    const RI_MOUSE_MIDDLE_BUTTON_DOWN: u16 = 0x0010;
    const RI_MOUSE_MIDDLE_BUTTON_UP: u16 = 0x0020;
    const RI_MOUSE_WHEEL: u16 = 0x0400;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    struct RawInputDevice {
        usage_page: u16,
        usage: u16,
        flags: u32,
        target: Hwnd,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct RawInputHeader {
        kind: u32,
        size: u32,
        device: usize,
        wparam: usize,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct RawMouse {
        flags: u16,
        _pad: u16,
        button_flags: u16,
        button_data: u16,
        raw_buttons: u32,
        last_x: i32,
        last_y: i32,
        extra: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct RawInputMouse {
        header: RawInputHeader,
        mouse: RawMouse,
    }

    type FnGetClientRect = unsafe extern "system" fn(Hwnd, *mut Rect) -> i32;
    type FnGetCursorPos = unsafe extern "system" fn(*mut Point) -> i32;
    type FnScreenToClient = unsafe extern "system" fn(Hwnd, *mut Point) -> i32;
    type FnClipCursor = unsafe extern "system" fn(*const Rect) -> i32;
    type FnSetCursor = unsafe extern "system" fn(*mut c_void) -> *mut c_void;
    type FnLoadCursorW = unsafe extern "system" fn(*mut c_void, *const u16) -> *mut c_void;
    type FnShowCursor = unsafe extern "system" fn(i32) -> i32;
    type FnRegisterRawInputDevices = unsafe extern "system" fn(*const RawInputDevice, u32, u32) -> i32;
    type FnGetRawInputData =
        unsafe extern "system" fn(isize, u32, *mut c_void, *mut u32, u32) -> u32;

    const IDC_ARROW: *const u16 = 32512usize as *const u16;

    static FN_GET_CLIENT_RECT: AtomicUsize = AtomicUsize::new(0);
    static FN_GET_CURSOR_POS: AtomicUsize = AtomicUsize::new(0);
    static FN_SCREEN_TO_CLIENT: AtomicUsize = AtomicUsize::new(0);
    static FN_CLIP_CURSOR: AtomicUsize = AtomicUsize::new(0);
    static FN_SET_CURSOR: AtomicUsize = AtomicUsize::new(0);
    static FN_LOAD_CURSOR_W: AtomicUsize = AtomicUsize::new(0);
    static FN_SHOW_CURSOR: AtomicUsize = AtomicUsize::new(0);
    static HCURSOR_ARROW: AtomicUsize = AtomicUsize::new(0);
    static FN_REGISTER_RAW_INPUT: AtomicUsize = AtomicUsize::new(0);
    static FN_GET_RAW_INPUT_DATA: AtomicUsize = AtomicUsize::new(0);
    static RAW_REGISTERED: AtomicBool = AtomicBool::new(false);
    use core::sync::atomic::AtomicUsize;

    fn resolve_user32() -> bool {
        if FN_GET_CLIENT_RECT.load(Ordering::Acquire) != 0 {
            return true;
        }
        unsafe {
            let gcr = win32::resolve_proc("user32.dll", "GetClientRect");
            let gcp = win32::resolve_proc("user32.dll", "GetCursorPos");
            let stc = win32::resolve_proc("user32.dll", "ScreenToClient");
            if let Some(p) = win32::resolve_proc("user32.dll", "ClipCursor") {
                FN_CLIP_CURSOR.store(p as usize, Ordering::Release);
            }
            if let Some(p) = win32::resolve_proc("user32.dll", "SetCursor") {
                FN_SET_CURSOR.store(p as usize, Ordering::Release);
            }
            if let Some(p) = win32::resolve_proc("user32.dll", "LoadCursorW") {
                FN_LOAD_CURSOR_W.store(p as usize, Ordering::Release);
                let load: FnLoadCursorW = core::mem::transmute(p);
                let h = load(core::ptr::null_mut(), IDC_ARROW);
                if !h.is_null() {
                    HCURSOR_ARROW.store(h as usize, Ordering::Release);
                }
            }
            if let Some(p) = win32::resolve_proc("user32.dll", "ShowCursor") {
                FN_SHOW_CURSOR.store(p as usize, Ordering::Release);
            }
            if let Some(p) = win32::resolve_proc("user32.dll", "RegisterRawInputDevices") {
                FN_REGISTER_RAW_INPUT.store(p as usize, Ordering::Release);
            }
            if let Some(p) = win32::resolve_proc("user32.dll", "GetRawInputData") {
                FN_GET_RAW_INPUT_DATA.store(p as usize, Ordering::Release);
            }
            if let (Some(a), Some(b), Some(c)) = (gcr, gcp, stc) {
                FN_GET_CLIENT_RECT.store(a as usize, Ordering::Release);
                FN_GET_CURSOR_POS.store(b as usize, Ordering::Release);
                FN_SCREEN_TO_CLIENT.store(c as usize, Ordering::Release);
                return true;
            }
        }
        false
    }

    pub fn release_cursor_clip() {
        let f = FN_CLIP_CURSOR.load(Ordering::Acquire);
        if f != 0 {
            unsafe {
                let clip: FnClipCursor = core::mem::transmute::<usize, FnClipCursor>(f);
                let _ = clip(core::ptr::null());
            }
        }
    }

    /// Ensures the native Windows hardware cursor display counter is `>= 0` (true monitor
    /// refresh-rate 60–240 Hz cursor with zero latency!) and remembers the exact delta applied.
    pub fn ensure_os_cursor_visible() {
        let f = FN_SHOW_CURSOR.load(Ordering::Acquire);
        if f == 0 {
            return;
        }
        unsafe {
            let show: FnShowCursor = core::mem::transmute(f);
            for _ in 0..8 {
                let cnt = show(1);
                SHOW_CURSOR_ADDED.fetch_add(1, Ordering::AcqRel);
                if cnt >= 0 {
                    break;
                }
            }
            let sc = FN_SET_CURSOR.load(Ordering::Acquire);
            let arrow = HCURSOR_ARROW.load(Ordering::Acquire);
            if sc != 0 && arrow != 0 {
                let set: FnSetCursor = core::mem::transmute(sc);
                let _ = set(arrow as *mut c_void);
            }
        }
    }

    /// Restores the exact `ShowCursor` display count we added when opening the Studio UI.
    pub fn restore_os_cursor_visibility() {
        let added = SHOW_CURSOR_ADDED.swap(0, Ordering::AcqRel);
        if added <= 0 {
            return;
        }
        let f = FN_SHOW_CURSOR.load(Ordering::Acquire);
        if f == 0 {
            return;
        }
        unsafe {
            let show: FnShowCursor = core::mem::transmute(f);
            for _ in 0..added.min(16) {
                let _ = show(0);
            }
        }
    }

    unsafe fn register_raw_mouse(hwnd: Hwnd) {
        if RAW_REGISTERED.load(Ordering::Acquire) {
            return;
        }
        let f = FN_REGISTER_RAW_INPUT.load(Ordering::Acquire);
        if f == 0 {
            return;
        }
        let reg: FnRegisterRawInputDevices = core::mem::transmute(f);
        let dev = RawInputDevice {
            usage_page: 0x01, // HID_USAGE_PAGE_GENERIC
            usage: 0x02,      // HID_USAGE_GENERIC_MOUSE
            flags: RIDEV_INPUTSINK,
            target: hwnd,
        };
        if reg(&dev, 1, core::mem::size_of::<RawInputDevice>() as u32) != 0 {
            RAW_REGISTERED.store(true, Ordering::Release);
        }
    }

    unsafe fn client_size(hwnd: Hwnd) -> (f32, f32) {
        let f = FN_GET_CLIENT_RECT.load(Ordering::Acquire);
        if f == 0 {
            return (1920.0, 1080.0);
        }
        let get_rect: FnGetClientRect = core::mem::transmute::<usize, FnGetClientRect>(f);
        let mut r = Rect::default();
        if get_rect(hwnd, &mut r) != 0 {
            ((r.right - r.left).max(1) as f32, (r.bottom - r.top).max(1) as f32)
        } else {
            (1920.0, 1080.0)
        }
    }

    #[inline]
    fn lparam_xy(lparam: isize) -> (i32, i32) {
        let x = (lparam & 0xFFFF) as i16 as i32;
        let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
        (x, y)
    }

    #[inline]
    fn store_stage(sx: f32, sy: f32) {
        CURSOR_SX_BITS.store(sx.to_bits(), Ordering::Relaxed);
        CURSOR_SY_BITS.store(sy.to_bits(), Ordering::Relaxed);
    }

    #[inline]
    fn load_stage() -> (f32, f32) {
        (
            f32::from_bits(CURSOR_SX_BITS.load(Ordering::Relaxed)),
            f32::from_bits(CURSOR_SY_BITS.load(Ordering::Relaxed)),
        )
    }

    unsafe fn handle_raw_mouse_input(hwnd: Hwnd, lparam: isize) {
        let f = FN_GET_RAW_INPUT_DATA.load(Ordering::Acquire);
        if f == 0 {
            return;
        }
        let get_raw: FnGetRawInputData = core::mem::transmute(f);
        let mut buf = [0u8; 64];
        let mut size = buf.len() as u32;
        let got = get_raw(
            lparam,
            RID_INPUT,
            buf.as_mut_ptr().cast(),
            &mut size,
            core::mem::size_of::<RawInputHeader>() as u32,
        );
        if got == u32::MAX || (got as usize) < core::mem::size_of::<RawInputMouse>() {
            return;
        }
        let raw = core::ptr::read_unaligned(buf.as_ptr() as *const RawInputMouse);
        if raw.header.kind != RIM_TYPEMOUSE {
            return;
        }
        let m = raw.mouse;
        let (cw, ch) = client_size(hwnd);
        if (m.flags & MOUSE_MOVE_ABSOLUTE) == 0 && (m.last_x != 0 || m.last_y != 0) {
            let mode = CAM_DRAG_MODE.load(Ordering::Relaxed);
            if mode == 1 {
                crate::camera::push_mouse_delta(-(m.last_x as f32) * 0.0055, (m.last_y as f32) * 0.0014, 0.0);
            } else if mode == 2 {
                crate::camera::push_mouse_delta(0.0, (m.last_y as f32) * 0.0022, 0.0);
            } else {
                // Only engage virtual raw-delta cursor fallback when the runtime is actually
                // center-trapping the OS cursor (`RAW_CURSOR_MODE` or no free `WM_MOUSEMOVE`
                // for >150 ms). When the OS cursor moves freely, let the native 240 Hz Windows
                // hardware arrow cursor drive position with zero latency!
                let now_ms = viper_rt::sys::now_ms();
                let last_free = LAST_FREE_MOUSEMOVE_MS.load(Ordering::Relaxed);
                let trapped = RAW_CURSOR_MODE.load(Ordering::Relaxed)
                    || (last_free != 0
                        && now_ms.saturating_sub(last_free) > 150
                        && CENTER_WARP_STREAK.load(Ordering::Relaxed) >= 2);
                if trapped {
                    let (cur_sx, cur_sy) = load_stage();
                    let mut vc = VirtualCursor {
                        sx: cur_sx,
                        sy: cur_sy,
                        raw_active: true,
                    };
                    let (nsx, nsy) = vc.apply_raw_delta(m.last_x, m.last_y, cw, ch);
                    store_stage(nsx, nsy);
                    RAW_CURSOR_MODE.store(true, Ordering::Relaxed);
                    MOUSE_SEEN.store(true, Ordering::Relaxed);
                    MOVED_FLAG.store(true, Ordering::Relaxed);
                }
            }
        }
        let bf = m.button_flags;
        if bf != 0 {
            let (sx, sy) = load_stage();
            let now = viper_rt::sys::now_ms();
            if (bf & RI_MOUSE_LEFT_BUTTON_DOWN) != 0
                && now.saturating_sub(LAST_WM_LBTN_MS.load(Ordering::Relaxed)) > 25
            {
                MOUSE_SEEN.store(true, Ordering::Relaxed);
                if PanelLayout::in_panel(sx, sy) {
                    L_DOWN_PANEL.store(true, Ordering::Relaxed);
                    L_CLICK_EDGE.store(true, Ordering::Relaxed);
                }
            }
            if (bf & RI_MOUSE_LEFT_BUTTON_UP) != 0 {
                L_DOWN_PANEL.store(false, Ordering::Relaxed);
            }
            if (bf & RI_MOUSE_RIGHT_BUTTON_DOWN) != 0
                && now.saturating_sub(LAST_WM_RBTN_MS.load(Ordering::Relaxed)) > 25
            {
                MOUSE_SEEN.store(true, Ordering::Relaxed);
                if PanelLayout::in_panel(sx, sy) {
                    R_CLICK_EDGE.store(true, Ordering::Relaxed);
                } else {
                    CAM_DRAG_MODE.store(1, Ordering::Relaxed);
                }
            }
            if (bf & RI_MOUSE_RIGHT_BUTTON_UP) != 0 && CAM_DRAG_MODE.load(Ordering::Relaxed) == 1 {
                CAM_DRAG_MODE.store(0, Ordering::Relaxed);
            }
            if (bf & RI_MOUSE_MIDDLE_BUTTON_DOWN) != 0 && !PanelLayout::in_panel(sx, sy) {
                CAM_DRAG_MODE.store(2, Ordering::Relaxed);
            }
            if (bf & RI_MOUSE_MIDDLE_BUTTON_UP) != 0 && CAM_DRAG_MODE.load(Ordering::Relaxed) == 2 {
                CAM_DRAG_MODE.store(0, Ordering::Relaxed);
            }
            if (bf & RI_MOUSE_WHEEL) != 0 {
                let delta = m.button_data as i16;
                let steps = if delta > 0 {
                    (delta as i32 + 60) / 120
                } else if delta < 0 {
                    (delta as i32 - 60) / 120
                } else {
                    0
                };
                if steps != 0 && RAW_CURSOR_MODE.load(Ordering::Relaxed) {
                    if PanelLayout::in_panel(sx, sy) {
                        WHEEL_PANEL.fetch_add(steps, Ordering::Relaxed);
                    } else {
                        crate::camera::push_mouse_delta(0.0, 0.0, -(steps as f32) * 0.16);
                    }
                }
            }
        }
    }

    unsafe extern "system" fn studio_wndproc(
        hwnd: Hwnd,
        msg: u32,
        wparam: usize,
        lparam: isize,
    ) -> isize {
        let orig = ORIG_WNDPROC.load(Ordering::Acquire);
        if UI_ACTIVE.load(Ordering::Acquire) {
            match msg {
                WM_SETCURSOR if (lparam as usize & 0xFFFF) == HTCLIENT => {
                    let sc = FN_SET_CURSOR.load(Ordering::Acquire);
                    if sc != 0 {
                        let set: FnSetCursor = core::mem::transmute(sc);
                        if RAW_CURSOR_MODE.load(Ordering::Relaxed) {
                            // Runtime is center-trapping the OS cursor -> hide OS cursor so only
                            // our Scaleform virtual dot is shown.
                            let _ = set(core::ptr::null_mut());
                            return 1;
                        }
                        // Free OS cursor -> show the REAL native 60–240 Hz Windows hardware arrow
                        // cursor (zero script-tick lag, zero double pointer!).
                        let arrow = HCURSOR_ARROW.load(Ordering::Acquire);
                        if arrow != 0 {
                            let _ = set(arrow as *mut c_void);
                            return 1;
                        }
                    }
                }
                WM_INPUT => {
                    handle_raw_mouse_input(hwnd, lparam);
                    // Swallow raw mouse input while Studio UI is active so the game camera never
                    // spins or fights our sliders even without KB&M mod!
                    return 0;
                }
                WM_MOUSEMOVE => {
                    let (cx, cy) = lparam_xy(lparam);
                    let (cw, ch) = client_size(hwnd);
                    let is_warp = VirtualCursor::is_center_warp(cx as f32, cy as f32, cw, ch);
                    if is_warp {
                        let streak = CENTER_WARP_STREAK.fetch_add(1, Ordering::Relaxed) + 1;
                        if streak >= 2 {
                            RAW_CURSOR_MODE.store(true, Ordering::Relaxed);
                        }
                    } else {
                        CENTER_WARP_STREAK.store(0, Ordering::Relaxed);
                        LAST_FREE_MOUSEMOVE_MS.store(viper_rt::sys::now_ms(), Ordering::Relaxed);
                        RAW_CURSOR_MODE.store(false, Ordering::Relaxed);
                    }
                    let (cur_sx, cur_sy) = load_stage();
                    let mut vc = VirtualCursor {
                        sx: cur_sx,
                        sy: cur_sy,
                        raw_active: RAW_CURSOR_MODE.load(Ordering::Relaxed),
                    };
                    if let Some((sx, sy)) = vc.apply_client_pos(cx as f32, cy as f32, cw, ch) {
                        store_stage(sx, sy);
                        RAW_CURSOR_MODE.store(vc.raw_active, Ordering::Relaxed);
                        MOUSE_SEEN.store(true, Ordering::Relaxed);
                        MOVED_FLAG.store(true, Ordering::Relaxed);
                    }

                    let mode = CAM_DRAG_MODE.load(Ordering::Relaxed);
                    if mode != 0 {
                        if !RAW_CURSOR_MODE.load(Ordering::Relaxed) {
                            let lx = CAM_LAST_X.swap(cx, Ordering::Relaxed);
                            let ly = CAM_LAST_Y.swap(cy, Ordering::Relaxed);
                            let dx = (cx - lx) as f32;
                            let dy = (cy - ly) as f32;
                            if mode == 1 {
                                // Right-drag outside panel: 1:1 yaw orbit + smooth vertical pitch/height.
                                crate::camera::push_mouse_delta(-dx * 0.0055, dy * 0.0014, 0.0);
                            } else if mode == 2 {
                                // Middle-drag outside panel: vertical camera pan.
                                crate::camera::push_mouse_delta(0.0, dy * 0.0022, 0.0);
                            }
                        }
                        return 0;
                    }
                    if L_DOWN_PANEL.load(Ordering::Relaxed) {
                        return 0;
                    }
                }
                WM_LBUTTONDOWN => {
                    let (cx, cy) = lparam_xy(lparam);
                    let (cw, ch) = client_size(hwnd);
                    let (sx, sy) = if RAW_CURSOR_MODE.load(Ordering::Relaxed)
                        && VirtualCursor::is_center_warp(cx as f32, cy as f32, cw, ch)
                    {
                        load_stage()
                    } else {
                        let p = PanelLayout::client_to_stage(cx as f32, cy as f32, cw, ch);
                        store_stage(p.0, p.1);
                        p
                    };
                    LAST_WM_LBTN_MS.store(viper_rt::sys::now_ms(), Ordering::Relaxed);
                    MOUSE_SEEN.store(true, Ordering::Relaxed);
                    if PanelLayout::in_panel(sx, sy) {
                        L_DOWN_PANEL.store(true, Ordering::Relaxed);
                        L_CLICK_EDGE.store(true, Ordering::Relaxed);
                        return 0;
                    }
                }
                WM_LBUTTONUP => {
                    if L_DOWN_PANEL.swap(false, Ordering::Relaxed) {
                        return 0;
                    }
                }
                WM_RBUTTONDOWN => {
                    let (cx, cy) = lparam_xy(lparam);
                    let (cw, ch) = client_size(hwnd);
                    let (sx, sy) = if RAW_CURSOR_MODE.load(Ordering::Relaxed)
                        && VirtualCursor::is_center_warp(cx as f32, cy as f32, cw, ch)
                    {
                        load_stage()
                    } else {
                        let p = PanelLayout::client_to_stage(cx as f32, cy as f32, cw, ch);
                        store_stage(p.0, p.1);
                        p
                    };
                    LAST_WM_RBTN_MS.store(viper_rt::sys::now_ms(), Ordering::Relaxed);
                    MOUSE_SEEN.store(true, Ordering::Relaxed);
                    if PanelLayout::in_panel(sx, sy) {
                        R_CLICK_EDGE.store(true, Ordering::Relaxed);
                        return 0;
                    } else {
                        CAM_LAST_X.store(cx, Ordering::Relaxed);
                        CAM_LAST_Y.store(cy, Ordering::Relaxed);
                        CAM_DRAG_MODE.store(1, Ordering::Relaxed);
                        return 0;
                    }
                }
                WM_RBUTTONUP => {
                    if CAM_DRAG_MODE.load(Ordering::Relaxed) == 1 {
                        CAM_DRAG_MODE.store(0, Ordering::Relaxed);
                        return 0;
                    }
                    let (sx, sy) = load_stage();
                    if PanelLayout::in_panel(sx, sy) {
                        return 0;
                    }
                }
                WM_MBUTTONDOWN => {
                    let (cx, cy) = lparam_xy(lparam);
                    let (cw, ch) = client_size(hwnd);
                    let (sx, sy) = if RAW_CURSOR_MODE.load(Ordering::Relaxed)
                        && VirtualCursor::is_center_warp(cx as f32, cy as f32, cw, ch)
                    {
                        load_stage()
                    } else {
                        let p = PanelLayout::client_to_stage(cx as f32, cy as f32, cw, ch);
                        store_stage(p.0, p.1);
                        p
                    };
                    MOUSE_SEEN.store(true, Ordering::Relaxed);
                    if !PanelLayout::in_panel(sx, sy) {
                        CAM_LAST_X.store(cx, Ordering::Relaxed);
                        CAM_LAST_Y.store(cy, Ordering::Relaxed);
                        CAM_DRAG_MODE.store(2, Ordering::Relaxed);
                        return 0;
                    }
                }
                WM_MBUTTONUP => {
                    if CAM_DRAG_MODE.load(Ordering::Relaxed) == 2 {
                        CAM_DRAG_MODE.store(0, Ordering::Relaxed);
                        return 0;
                    }
                }
                WM_MOUSEWHEEL => {
                    let delta = ((wparam >> 16) as u16) as i16;
                    let steps = if delta > 0 {
                        (delta as i32 + 60) / 120
                    } else if delta < 0 {
                        (delta as i32 - 60) / 120
                    } else {
                        0
                    };
                    if steps != 0 && !RAW_CURSOR_MODE.load(Ordering::Relaxed) {
                        // WM_MOUSEWHEEL lparam is screen coordinates; convert via ScreenToClient.
                        let mut pt = Point {
                            x: (lparam & 0xFFFF) as i16 as i32,
                            y: ((lparam >> 16) & 0xFFFF) as i16 as i32,
                        };
                        let stc = FN_SCREEN_TO_CLIENT.load(Ordering::Acquire);
                        if stc != 0 {
                            let f: FnScreenToClient = core::mem::transmute::<usize, FnScreenToClient>(stc);
                            let _ = f(hwnd, &mut pt);
                        }
                        let (cw, ch) = client_size(hwnd);
                        let (sx, sy) = PanelLayout::client_to_stage(pt.x as f32, pt.y as f32, cw, ch);
                        store_stage(sx, sy);
                        MOUSE_SEEN.store(true, Ordering::Relaxed);
                        if PanelLayout::in_panel(sx, sy) {
                            WHEEL_PANEL.fetch_add(steps, Ordering::Relaxed);
                        } else {
                            // Wheel up -> zoom in (negative distance delta).
                            crate::camera::push_mouse_delta(0.0, 0.0, -(steps as f32) * 0.16);
                        }
                        return 0;
                    } else if steps != 0 {
                        return 0;
                    }
                }
                _ => {}
            }
        }
        if orig != 0 {
            win32::call_window_proc(orig, hwnd, msg, wparam, lparam)
        } else {
            0
        }
    }

    pub fn install() {
        let _ = resolve_user32();
    }

    pub fn ensure_hooked() {
        if !resolve_user32() {
            return;
        }
        let Some(hwnd) = win32::focused_window() else { return };
        let hwnd_raw = hwnd as isize;
        let cur = HOOKED_HWND.load(Ordering::Acquire);
        if cur == hwnd_raw {
            return;
        }
        if cur != 0 {
            shutdown();
        }
        unsafe {
            let prev = win32::set_window_long_ptr(
                hwnd,
                GWLP_WNDPROC,
                studio_wndproc as *const c_void as isize,
            );
            if prev != 0 {
                ORIG_WNDPROC.store(prev, Ordering::Release);
                HOOKED_HWND.store(hwnd_raw, Ordering::Release);
                register_raw_mouse(hwnd);
                viper::log!("studio_mouse: WndProc subclass + raw mouse input active on hwnd={:#x}", hwnd_raw);
            }
        }
    }

    pub fn shutdown() {
        UI_ACTIVE.store(false, Ordering::SeqCst);
        RAW_REGISTERED.store(false, Ordering::Release);
        restore_os_cursor_visibility();
        let hwnd_raw = HOOKED_HWND.swap(0, Ordering::AcqRel);
        let orig = ORIG_WNDPROC.swap(0, Ordering::AcqRel);
        if hwnd_raw != 0 && orig != 0 {
            unsafe {
                let _ = win32::set_window_long_ptr(hwnd_raw as Hwnd, GWLP_WNDPROC, orig);
            }
        }
    }

    pub fn poll_frame() -> MouseFrame {
        if !UI_ACTIVE.load(Ordering::Acquire) {
            return MouseFrame::default();
        }
        ensure_hooked();
        // Keep cursor unclipped while Studio UI is visible (works with OR without KB&M mod!).
        release_cursor_clip();
        // Refresh cursor position via GetCursorPos + ScreenToClient ONLY when OS cursor is moving
        // freely (never overwrite our raw-input virtual cursor with a game center-warp!).
        let hwnd_raw = HOOKED_HWND.load(Ordering::Acquire);
        if hwnd_raw != 0 && MOUSE_SEEN.load(Ordering::Relaxed) && !RAW_CURSOR_MODE.load(Ordering::Relaxed) {
            let hwnd = hwnd_raw as Hwnd;
            let gcp = FN_GET_CURSOR_POS.load(Ordering::Acquire);
            let stc = FN_SCREEN_TO_CLIENT.load(Ordering::Acquire);
            if gcp != 0 && stc != 0 {
                unsafe {
                    let f_gcp: FnGetCursorPos = core::mem::transmute::<usize, FnGetCursorPos>(gcp);
                    let f_stc: FnScreenToClient = core::mem::transmute::<usize, FnScreenToClient>(stc);
                    let mut pt = Point::default();
                    if f_gcp(&mut pt) != 0 && f_stc(hwnd, &mut pt) != 0 {
                        let (cw, ch) = client_size(hwnd);
                        if !VirtualCursor::is_center_warp(pt.x as f32, pt.y as f32, cw, ch) {
                            let (sx, sy) = PanelLayout::client_to_stage(pt.x as f32, pt.y as f32, cw, ch);
                            store_stage(sx, sy);
                        }
                    }
                }
            }
        }
        let l_still_down = L_DOWN_PANEL.load(Ordering::Relaxed) && win32::async_key_down(0x01);
        if !l_still_down {
            L_DOWN_PANEL.store(false, Ordering::Relaxed);
        }
        let seen = MOUSE_SEEN.load(Ordering::Relaxed);
        MouseFrame {
            active: seen,
            draw_overlay_cursor: seen && RAW_CURSOR_MODE.load(Ordering::Relaxed),
            sx: f32::from_bits(CURSOR_SX_BITS.load(Ordering::Relaxed)),
            sy: f32::from_bits(CURSOR_SY_BITS.load(Ordering::Relaxed)),
            moved: MOVED_FLAG.swap(false, Ordering::Relaxed),
            l_down: l_still_down,
            l_clicked: L_CLICK_EDGE.swap(false, Ordering::Relaxed),
            r_clicked: R_CLICK_EDGE.swap(false, Ordering::Relaxed),
            wheel_steps: WHEEL_PANEL.swap(0, Ordering::Relaxed),
            shift: win32::async_key_down(0x10),
            ctrl: win32::async_key_down(0x11),
        }
    }
}

#[cfg(not(all(target_os = "windows", target_arch = "x86_64")))]
mod win {
    use super::*;
    pub fn install() {}
    pub fn ensure_hooked() {}
    pub fn release_cursor_clip() {}
    pub fn ensure_os_cursor_visible() {}
    pub fn restore_os_cursor_visibility() {}
    pub fn shutdown() {
        UI_ACTIVE.store(false, Ordering::SeqCst);
    }
    pub fn poll_frame() -> MouseFrame {
        MouseFrame::default()
    }
}

pub use win::{ensure_hooked, install, poll_frame, shutdown};

/// Lock-free, non-destructive read of the virtual cursor `(sx, sy, draw_overlay_cursor)`.
/// `draw_overlay_cursor` is `true` ONLY when the runtime traps the OS cursor (`RAW_CURSOR_MODE`);
/// otherwise the native 60–240 Hz Windows hardware arrow cursor is shown and the Scaleform dot is hidden!
#[inline]
pub fn peek_cursor() -> (f32, f32, bool) {
    if !UI_ACTIVE.load(Ordering::Relaxed) || !MOUSE_SEEN.load(Ordering::Relaxed) {
        return (0.0, 0.0, false);
    }
    (
        f32::from_bits(CURSOR_SX_BITS.load(Ordering::Relaxed)),
        f32::from_bits(CURSOR_SY_BITS.load(Ordering::Relaxed)),
        RAW_CURSOR_MODE.load(Ordering::Relaxed),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_layout_hit_testing_and_slider_track_math() {
        assert!(PanelLayout::in_panel(100.0, 200.0));
        assert!(!PanelLayout::in_panel(900.0, 200.0));

        assert_eq!(PanelLayout::hit_row(100.0, 172.0, 10), Some(0));
        assert_eq!(PanelLayout::hit_row(100.0, 172.0 + 58.0 * 3.0 + 10.0, 10), Some(3));
        assert_eq!(PanelLayout::hit_row(100.0, 172.0 + 58.0 * 5.0 + 10.0, 4), None);
        assert_eq!(PanelLayout::hit_row(800.0, 200.0, 10), None);

        assert!(PanelLayout::on_slider_track(PanelLayout::TRACK_X));
        assert!(PanelLayout::on_slider_track(PanelLayout::TRACK_X + PanelLayout::TRACK_W));
        assert!(!PanelLayout::on_slider_track(100.0));

        assert!((PanelLayout::slider_norm_from_x(PanelLayout::TRACK_X) - 0.0).abs() < 1e-6);
        assert!(
            (PanelLayout::slider_norm_from_x(PanelLayout::TRACK_X + PanelLayout::TRACK_W * 0.5) - 0.5).abs() < 1e-6
        );
        assert!((PanelLayout::slider_norm_from_x(PanelLayout::TRACK_X + PanelLayout::TRACK_W + 50.0) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn shift_fine_drag_scales_sensitivity_by_one_tenth() {
        let anchor_x = PanelLayout::TRACK_X + 105.0; // midpoint (0.5)
        let anchor_norm = 0.5;
        // Dragging full track width (+210 px) with Shift held moves only +0.10 norm (10% of range).
        let n = PanelLayout::drag_norm(anchor_x + PanelLayout::TRACK_W, anchor_x, anchor_norm, true);
        assert!((n - 0.60).abs() < 1e-6, "expected 0.60 got {n}");
        // Without Shift, jumps directly to clamped track coordinate (1.0).
        let n_abs = PanelLayout::drag_norm(anchor_x + PanelLayout::TRACK_W, anchor_x, anchor_norm, false);
        assert!((n_abs - 1.0).abs() < 1e-6);
    }

    #[test]
    fn scrub_accel_single_tap_steps_immediately_then_holds_smoothly() {
        let mut acc = ScrubAccel::default();
        // Rising edge: immediate exact +1.0 single-tap step!
        assert!((acc.tick(1, 1000, false, false) - 1.0).abs() < 1e-6);
        assert!(acc.recently_stepped_edge(1050));
        // Inside 260 ms repeat delay -> 0.0 (never double-steps a quick tap!)
        assert_eq!(acc.tick(1, 1100, false, false), 0.0);
        assert_eq!(acc.tick(1, 1200, false, false), 0.0);
        assert_eq!(acc.tick(1, 1250, false, false), 0.0);
        // Past 260 ms -> smooth continuous hold scrolling begins!
        let slow_step = acc.tick(1, 1300, false, false);
        assert!(slow_step > 0.0, "must begin continuous scrolling after 260 ms hold");

        // Release and immediately re-tap Left -> exact -1.0 single step!
        assert_eq!(acc.tick(0, 1320, false, false), 0.0);
        assert!((acc.tick(-1, 1360, false, false) + 1.0).abs() < 1e-6);

        // Single-tap with LT/Shift Fine -> exact +0.20; with RT/Ctrl Fast -> exact +3.00!
        acc.reset();
        assert!((acc.tick(1, 2000, true, false) - 0.20).abs() < 1e-6);
        acc.reset();
        assert!((acc.tick(-1, 2100, false, true) + 3.00).abs() < 1e-6);

        // Hold for ~1.1 s in realistic 50 ms steps to reach ramp peak, then test RT/Ctrl fast.
        acc.reset();
        let _ = acc.tick(1, 3000, false, false);
        let mut t = 3050;
        for _ in 0..28 {
            let _ = acc.tick(1, t, false, false);
            t += 50;
        }
        let fast_step = acc.tick(1, t + 50, false, true);
        assert!(fast_step > slow_step * 2.0, "RT/Ctrl fast + ramp must accelerate");
        acc.reset();
        let _ = acc.tick(-1, 5000, true, false);
        let _ = acc.tick(-1, 5100, true, false);
        let _ = acc.tick(-1, 5200, true, false);
        let fine_step = acc.tick(-1, 5300, true, false);
        assert!(fine_step < 0.0 && fine_step.abs() < slow_step, "LT/Shift fine must slow scrubbing");
    }

    #[test]
    fn virtual_cursor_ignores_game_center_warp_and_tracks_raw_deltas() {
        let mut vc = VirtualCursor::new();
        // Raw WM_INPUT moves cursor over the slider track even while OS cursor is locked to center!
        let (sx1, sy1) = vc.apply_raw_delta(100, -40, 1920.0, 1080.0);
        assert!((sx1 - 580.0).abs() < 1e-4 && (sy1 - 300.0).abs() < 1e-4);
        assert!(vc.raw_active);
        // Artificial center warp from SetCursorPos(960, 540) must be ignored!
        assert!(vc.apply_client_pos(960.0, 540.0, 1920.0, 1080.0).is_none());
        assert!((vc.sx - 580.0).abs() < 1e-4);
        // Genuine free OS mouse movement off-center takes over cleanly!
        let pos = vc.apply_client_pos(320.0, 240.0, 1920.0, 1080.0).unwrap();
        assert!((pos.0 - 320.0).abs() < 1e-4 && (pos.1 - 240.0).abs() < 1e-4);
        assert!(!vc.raw_active);
    }
}
