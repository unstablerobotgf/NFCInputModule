//! Low-power card detection between polls: settings shared by the poll loop, console and diag interface.
//! A threshold wake always gets a real poll, since palms and cards move the reading alike.

use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering::Relaxed};

use crate::st25r300::WuConfig;

/// Use wake-up mode while no card is present; off = pulse the full field every 250 ms.
pub static ENABLED: AtomicBool = AtomicBool::new(false);
pub static PERIOD: AtomicU8 = AtomicU8::new(WuConfig::DEFAULT.period);
pub static I_DIFF: AtomicU8 = AtomicU8::new(WuConfig::DEFAULT.i_diff);
pub static Q_DIFF: AtomicU8 = AtomicU8::new(WuConfig::DEFAULT.q_diff);
pub static AAW: AtomicU8 = AtomicU8::new(WuConfig::DEFAULT.aaw);
pub static EVERY: AtomicBool = AtomicBool::new(false);
pub static NO_RECAL: AtomicBool = AtomicBool::new(false);
/// Bumped on every change, so the poll loop restarts WU with the new settings.
pub static GEN: AtomicU32 = AtomicU32::new(0);
/// The chip is in WU right now (kept by the poll loop).
pub static ACTIVE: AtomicBool = AtomicBool::new(false);
/// Threshold wakes, and how many of them found no card.
pub static WAKES: AtomicU32 = AtomicU32::new(0);
pub static EMPTY_WAKES: AtomicU32 = AtomicU32::new(0);
/// Full I/Q calibrations; the others reuse the last one.
pub static RECALS: AtomicU32 = AtomicU32::new(0);
/// A reference this close to the ADC rail (about +-87) can't see movement towards it.
pub const PINNED: u8 = 75;
/// Poll this often while pinned, and calibrate fully at the next restart.
pub const PINNED_FALLBACK_MS: u64 = 2000;
/// Full poll at least this often in WU, in case a slow approach was averaged into the reference.
pub const FALLBACK_SECS: u64 = 30;

/// Right after a poll the chip is still cooling: average fast (weight 4) this long, then use AAW (AN6298 5.2.4).
pub const SETTLE_MS: u64 = 2000;
pub const SETTLE_AAW: u8 = 0;

pub fn config() -> WuConfig {
    WuConfig {
        period: PERIOD.load(Relaxed),
        i_diff: I_DIFF.load(Relaxed),
        q_diff: Q_DIFF.load(Relaxed),
        aaw: AAW.load(Relaxed),
        every: EVERY.load(Relaxed),
        no_recal: NO_RECAL.load(Relaxed),
        keep_cal: false,
    }
}

pub fn set(enabled: bool, c: WuConfig) {
    ENABLED.store(enabled, Relaxed);
    PERIOD.store(c.period & 0x0F, Relaxed);
    I_DIFF.store(c.i_diff & 0x3F, Relaxed);
    Q_DIFF.store(c.q_diff & 0x3F, Relaxed);
    AAW.store(c.aaw & 7, Relaxed);
    EVERY.store(c.every, Relaxed);
    NO_RECAL.store(c.no_recal, Relaxed);
    GEN.fetch_add(1, Relaxed);
}
