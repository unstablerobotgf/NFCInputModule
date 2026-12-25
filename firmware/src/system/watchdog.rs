//! Independent watchdog (IWDG, LSI clock): resets the MCU if the executor stalls for 4 s, or if the
//! reader stops making progress for 15 s. The next boot records it like a crash (`crash::note_reset`).

use core::sync::atomic::{AtomicU32, Ordering::Relaxed};

use embassy_stm32::pac::{IWDG, iwdg::vals::Key};
use embassy_stm32::wdg::IndependentWatchdog;
use embassy_stm32::{Peri, peripherals};
use embassy_time::{Duration, Instant, Timer};

const TIMEOUT_US: u32 = 4_000_000;
/// What embassy picks for 4 s on the 32 kHz LSI: /32 and 3999.
const PR: u8 = 3;
const RL: u16 = 3999;
/// Longer than any legitimate pause: a slow card asks for time extensions, which count as progress.
const STALL: Duration = Duration::from_secs(15);

static PROGRESS: AtomicU32 = AtomicU32::new(0);

/// Called by the reader, card emulation and every chip IRQ wait.
pub fn alive() {
    PROGRESS.fetch_add(1, Relaxed);
}

/// Up to 100 ms for pending PR/RLR updates to reach the LSI domain.
async fn settle() {
    for _ in 0..100 {
        let s = IWDG.sr().read();
        if !s.pvu() && !s.rvu() {
            return;
        }
        Timer::after_millis(1).await;
    }
}

#[embassy_executor::task]
pub async fn watchdog_task(iwdg: Peri<'static, peripherals::IWDG>) -> ! {
    let mut w = IndependentWatchdog::new(iwdg, TIMEOUT_US);
    w.unleash();
    // After a DFU jump the ROM's own PR write (/256, a 32 s timeout) can still be pending, and
    // embassy writes PR without waiting, so it is dropped. Wait for the update flags, then redo it.
    for _ in 0..3 {
        settle().await;
        if IWDG.pr().read().pr().to_bits() == PR && IWDG.rlr().read().rl() == RL {
            break;
        }
        IWDG.kr().write(|k| k.set_key(Key::ENABLE));
        IWDG.pr().write(|r| r.set_pr(embassy_stm32::pac::iwdg::vals::Pr::from_bits(PR)));
        IWDG.rlr().write(|r| r.set_rl(RL));
        w.pet();
    }
    let (mut last, mut since) = (PROGRESS.load(Relaxed), Instant::now());
    loop {
        Timer::after_millis(500).await;
        let p = PROGRESS.load(Relaxed);
        if p != last {
            (last, since) = (p, Instant::now());
        }
        if since.elapsed() < STALL {
            w.pet();
        }
    }
}
