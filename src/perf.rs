//! Lock-free timing of this mod's own work, so a report of a slow game says whether (and where)
//! Appearance Menu spends the time. Each probe adds up calls and microseconds; the game thread
//! writes one summary line every 5 s while any probe went over budget, while the menu is open,
//! and for 15 s after it closes.

use core::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(usize)]
pub enum Probe {
    /// Menu event handling (game thread).
    MenuEvent = 0,
    /// Menu tick: screen redraw + studio input (game thread).
    MenuTick = 1,
    /// Height/head/jiggle/foot work after each skeleton pose (animation threads).
    SkelPostPass = 2,
    /// Live heights tick (game thread, always running).
    HeightTick = 3,
    /// The timers that always run: holster, animals, watchdog, saving what is worn (game thread).
    Timers = 4,
}

pub const PROBES: usize = 5;
const NAMES: [&str; PROBES] = ["menu event", "menu tick", "skeleton post-pass", "height tick", "timers"];

struct Acc {
    calls: AtomicU64,
    total_us: AtomicU64,
    max_us: AtomicU64,
}

impl Acc {
    const fn new() -> Self {
        Self { calls: AtomicU64::new(0), total_us: AtomicU64::new(0), max_us: AtomicU64::new(0) }
    }
}

static ACC: [Acc; PROBES] = [const { Acc::new() }; PROBES];
static LAST_REPORT_MS: AtomicU64 = AtomicU64::new(0);
static REPORT_UNTIL_MS: AtomicU64 = AtomicU64::new(0);

/// One measured call of `probe` that took `us` microseconds.
#[inline]
pub fn record(probe: Probe, us: u64) {
    let a = &ACC[probe as usize];
    a.calls.fetch_add(1, Ordering::Relaxed);
    a.total_us.fetch_add(us, Ordering::Relaxed);
    a.max_us.fetch_max(us, Ordering::Relaxed);
}

/// Times `f` under `probe`.
#[inline]
pub fn time<R>(probe: Probe, f: impl FnOnce() -> R) -> R {
    let t0 = now_us();
    let r = f();
    record(probe, now_us().saturating_sub(t0));
    r
}

/// Keep reporting until `until_ms` (menu open, and a while after it closes).
pub fn report_until(until_ms: u64) {
    REPORT_UNTIL_MS.store(until_ms, Ordering::Relaxed);
}

/// What one probe did in the last window: `(calls, total_us, max_us)`, and resets it.
fn take(i: usize) -> (u64, u64, u64) {
    let a = &ACC[i];
    (a.calls.swap(0, Ordering::Relaxed), a.total_us.swap(0, Ordering::Relaxed), a.max_us.swap(0, Ordering::Relaxed))
}

/// The summary line for one window of `window_ms`, or `None` if nothing is worth reporting
/// (no probe over `budget_us` in one call and not asked to report).
pub fn summary(stats: &[(u64, u64, u64); PROBES], window_ms: u64, forced: bool, budget_us: u64) -> Option<alloc::string::String> {
    let over = stats.iter().any(|s| s.2 > budget_us);
    if !over && !forced {
        return None;
    }
    let secs = (window_ms.max(1) as f64) / 1000.0;
    let mut out = alloc::format!("perf (last {secs:.1} s):");
    for (i, s) in stats.iter().enumerate() {
        let (calls, total, max) = *s;
        out.push_str(&alloc::format!(
            " {}: {:.0}/s, {:.1} ms/s, max {:.2} ms;",
            NAMES[i],
            calls as f64 / secs,
            total as f64 / 1000.0 / secs,
            max as f64 / 1000.0
        ));
    }
    Some(out)
}

/// Called from the game thread every tick: writes a summary every 5 s when due.
pub fn maybe_report(now_ms: u64) {
    let last = LAST_REPORT_MS.load(Ordering::Relaxed);
    if last == 0 {
        LAST_REPORT_MS.store(now_ms, Ordering::Relaxed);
        return;
    }
    let window = now_ms.saturating_sub(last);
    if window < 5_000 {
        return;
    }
    LAST_REPORT_MS.store(now_ms, Ordering::Relaxed);
    let stats: [(u64, u64, u64); PROBES] = core::array::from_fn(take);
    let forced = now_ms <= REPORT_UNTIL_MS.load(Ordering::Relaxed);
    if let Some(line) = summary(&stats, window, forced, 8_000) {
        viper::log!("{line}");
    }
}

#[inline]
fn now_us() -> u64 {
    #[cfg(all(not(test), target_os = "windows"))]
    {
        viper_rt::sys::now_us()
    }
    #[cfg(not(all(not(test), target_os = "windows")))]
    {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_reports_only_over_budget_or_when_asked() {
        let quiet = [(100, 2_000, 50), (100, 1_000, 30), (6_000, 30_000, 40), (100, 500, 20), (0, 0, 0)];
        assert!(summary(&quiet, 5_000, false, 8_000).is_none());
        let line = summary(&quiet, 5_000, true, 8_000).expect("forced");
        assert!(line.contains("skeleton post-pass: 1200/s, 6.0 ms/s"), "{line}");
        let slow = [(5, 4_000_000, 900_000), (0, 0, 0), (0, 0, 0), (0, 0, 0), (0, 0, 0)];
        let line = summary(&slow, 5_000, false, 8_000).expect("over budget");
        assert!(line.contains("menu event: 1/s, 800.0 ms/s, max 900.00 ms"), "{line}");
    }
}
