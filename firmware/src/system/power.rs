//! Host power state. Asleep = the laptop's ~SLEEP is low or USB is suspended; the reader, card
//! emulation and the antenna monitor then park the ST25R300 in power-down until the host wakes.

use core::sync::atomic::{AtomicBool, AtomicU8, Ordering::Relaxed};

use embassy_stm32::gpio::Input;
use embassy_time::Timer;

static SLEEP_N: AtomicBool = AtomicBool::new(true);
static USB_SUSPENDED: AtomicBool = AtomicBool::new(false);
/// Console test override: 0 follow the host, 1 force asleep, 2 force awake.
static FORCE: AtomicU8 = AtomicU8::new(0);

pub fn sleep_n_high() -> bool {
    SLEEP_N.load(Relaxed)
}

pub fn usb_suspended() -> bool {
    USB_SUSPENDED.load(Relaxed)
}

pub fn set_usb_suspended(s: bool) {
    USB_SUSPENDED.store(s, Relaxed);
}

/// Test hook for the console's `sleep test asleep|awake|auto`.
pub fn force(f: Option<bool>) {
    FORCE.store(match f { None => 0, Some(true) => 1, Some(false) => 2 }, Relaxed);
}

pub fn forced() -> Option<bool> {
    match FORCE.load(Relaxed) { 1 => Some(true), 2 => Some(false), _ => None }
}

pub fn asleep() -> bool {
    forced().unwrap_or(!sleep_n_high() || usb_suspended())
}

/// ~SLEEP has no board pull-up (only J1.6, a TVS and the MCU), so the pin uses the internal pull-up:
/// floating on the bench reads awake, and the laptop pulls it low when it sleeps.
#[embassy_executor::task]
pub async fn sleep_task(pin: Input<'static>) -> ! {
    loop {
        SLEEP_N.store(pin.is_high(), Relaxed);
        Timer::after_millis(50).await;
    }
}
