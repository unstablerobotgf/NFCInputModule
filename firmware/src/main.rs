#![no_std]
#![no_main]

mod board;
mod console;
mod diag;
mod reader;
mod st25r300;
mod system;
mod usb;

use core::sync::atomic::{AtomicBool, Ordering};

use defmt::info;
use embassy_executor::Spawner;
use embassy_stm32::Config;
use embassy_stm32::gpio::Input;
use embassy_stm32::rcc::{self, Hsi48Config, MSIRange, Sysclk, mux};
use embassy_time::Timer;
use defmt_rtt as _;

static SLEEP_N: AtomicBool = AtomicBool::new(true);

pub fn sleep_n_high() -> bool {
    SLEEP_N.load(Ordering::Relaxed)
}

fn clocks() -> Config {
    let mut c = Config::default();
    // 48 MHz MSIS core; USB from HSI48 trimmed by CRS against USB SOF (no crystal for the MCU).
    c.rcc.msis = Some(MSIRange::RANGE_48MHZ);
    c.rcc.sys = Sysclk::MSIS;
    c.rcc.hsi48 = Some(Hsi48Config { sync_from_usb: true });
    c.rcc.mux.iclksel = mux::Iclksel::HSI48;
    c.rcc.voltage_range = rcc::VoltageScale::RANGE1;
    c
}

#[embassy_executor::main]
async fn main(spawner: Spawner) {
    system::boot::check_and_jump(); // must stay first: ROM bootloader wants reset-state peripherals
    let p = embassy_stm32::init(clocks());
    info!("NFC Input Module, board {}", board::NAME);

    let b = board::split(p);
    let console = usb::build(b.usb, b.usb_dp, b.usb_dm);
    spawner.spawn(usb::usb_task(console.device).unwrap());
    spawner.spawn(console::console_task(console.tx, console.rx, console.ctrl).unwrap());
    let (ccid_rx, ccid_tx, ccid_notify) = console.ccid;
    spawner.spawn(usb::ccid::ccid_task(ccid_rx, ccid_tx).unwrap());
    spawner.spawn(usb::ccid::notify_task(ccid_notify).unwrap());
    spawner.spawn(usb::dfu_rt::detach_task().unwrap());
    spawner.spawn(diag::tx_task(console.diag.ep_in).unwrap());
    spawner.spawn(diag::rx_task(console.diag.ep_out).unwrap());
    spawner.spawn(sleep_task(b.sleep_n).unwrap());
    spawner.spawn(reader::nfc_task(b.nfc).unwrap());
    spawner.spawn(diag::antenna::monitor_task().unwrap());
    spawner.spawn(reader::emulate::ce_task().unwrap());

    Timer::after_secs(60).await;
    system::crash::clear_streak(); // a stable minute: the next crash restarts the app again
}

#[embassy_executor::task]
async fn sleep_task(pin: Input<'static>) -> ! {
    loop {
        SLEEP_N.store(pin.is_high(), Ordering::Relaxed);
        Timer::after_millis(50).await;
    }
}
