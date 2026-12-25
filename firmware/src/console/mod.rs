//! CDC console: line editor, 1200-baud-touch DFU entry and board-level commands. NFC commands are in `commands`.

mod commands;

use core::fmt::Write as _;
use defmt::{info, warn};
use embassy_futures::select::{Either, select};
use embassy_time::{Duration, Timer};
use embassy_usb::class::cdc_acm::{ControlChanged, Receiver, Sender};
use embassy_usb::driver::EndpointError;
use heapless::String;

use crate::board;
use crate::system::boot;
use crate::usb::UsbDriver;

#[embassy_executor::task]
pub async fn console_task(
    mut tx: Sender<'static, UsbDriver>,
    mut rx: Receiver<'static, UsbDriver>,
    ctrl: ControlChanged<'static>,
) -> ! {
    loop {
        match select(rx.wait_connection(), ctrl.control_changed()).await {
            Either::First(()) => {
                info!("console connected");
                let _ = session(&mut tx, &mut rx, &ctrl).await;
                info!("console disconnected");
            }
            Either::Second(()) => check_touch(&rx, &ctrl).await,
        }
    }
}

/// Arduino-style "1200 baud touch": open at 1200 baud, drop DTR -> ROM bootloader.
async fn check_touch(rx: &Receiver<'static, UsbDriver>, ctrl: &ControlChanged<'static>) {
    if rx.line_coding().data_rate() == 1200 && !ctrl.dtr() {
        warn!("1200 baud touch: rebooting to ROM bootloader");
        Timer::after(Duration::from_millis(50)).await; // let the control transfer finish
        boot::reboot_to_bootloader();
    }
}

const BANNER: &str = "\r\nNFC Input Module console. Type 'help'.\r\n> ";

async fn session(
    tx: &mut Sender<'static, UsbDriver>,
    rx: &mut Receiver<'static, UsbDriver>,
    ctrl: &ControlChanged<'static>,
) -> Result<(), EndpointError> {
    // Configured is not open: wait for a terminal (DTR), or Windows drops the greeting and crash report.
    while !ctrl.dtr() {
        ctrl.control_changed().await;
        check_touch(rx, ctrl).await;
    }
    let mut crash: String<320> = String::new();
    crate::system::crash::report(&mut crash);
    write_str(tx, &crash).await?;
    write_str(tx, BANNER).await?;
    let mut line: heapless::Vec<u8, 256> = heapless::Vec::new(); // room for an APDU in hex; UTF-8 bytes
    let mut buf = [0u8; 64];
    loop {
        let n = match select(rx.read_packet(&mut buf), ctrl.control_changed()).await {
            Either::First(r) => r?,
            Either::Second(()) => {
                check_touch(rx, ctrl).await;
                if !ctrl.dtr() {
                    return Ok(()); // terminal closed: the next one gets a fresh greeting
                }
                continue;
            }
        };
        for &b in &buf[..n] {
            match b {
                b'\r' | b'\n' => {
                    write_str(tx, "\r\n").await?;
                    let mut out: String<512> = String::new();
                    match core::str::from_utf8(&line) {
                        Ok(s) => run(s.trim(), &mut out).await,
                        Err(_) => {
                            let _ = out.push_str("that line is not valid UTF-8\r\n");
                        }
                    }
                    write_str(tx, &out).await?;
                    write_str(tx, "> ").await?;
                    line.clear();
                }
                0x08 | 0x7f if !line.is_empty() => {
                    // drop UTF-8 continuation bytes too, so one character goes
                    while line.pop().is_some_and(|c| c & 0xC0 == 0x80) {}
                    write_str(tx, "\x08 \x08").await?;
                }
                0x08 | 0x7f => {}
                _ if line.push(b).is_ok() => tx.write_packet(&[b]).await?,
                _ => {}
            }
        }
    }
}

async fn run(cmd: &str, out: &mut String<512>) {
    let mut words = cmd.split_ascii_whitespace();
    match words.next() {
        None => {}
        Some("help") => {
            let _ = out.push_str(
                "board            which pin map this build uses\r\n\
                 sleep            state of the laptop ~SLEEP line\r\n\
                 dfu              reboot into the ROM USB DFU bootloader\r\n\
                 reset            reboot this firmware\r\n\
                 crashtest        panic on purpose (restarts the app; the 3rd in a row goes to DFU)\r\n\
                 wdtest           hang on purpose (the watchdog resets it; counts like a crash)\r\n\
                 sleep test asleep|awake|auto   pretend the laptop sleeps (parks the reader)\r\n",
            );
            let _ = out.push_str(commands::HELP);
        }
        Some("board") => {
            let w = embassy_stm32::pac::IWDG;
            let (pr, rl) = (w.pr().read().pr().to_bits(), w.rlr().read().rl());
            let _ = write!(out, "{}\r\nlast reset: {}; watchdog PR {pr} RLR {rl}\r\n", board::NAME, crate::system::crash::reset_cause());
            crate::system::crash::report(out);
        }
        Some("sleep") => {
            use crate::system::power;
            match (words.next(), words.next()) {
                (Some("test"), Some("asleep")) => power::force(Some(true)),
                (Some("test"), Some("awake")) => power::force(Some(false)),
                (Some("test"), Some("auto")) => power::force(None),
                (None, _) => {}
                _ => {
                    let _ = out.push_str("usage: sleep | sleep test asleep|awake|auto\r\n");
                    return;
                }
            }
            let forced = match power::forced() { Some(true) => " (forced by sleep test)", Some(false) => " (forced awake by sleep test)", None => "" };
            let _ = write!(
                out,
                "~SLEEP {}, USB {}: {}{forced}\r\n",
                if power::sleep_n_high() { "high" } else { "low" },
                if power::usb_suspended() { "suspended" } else { "active" },
                if power::asleep() { "host asleep, reader parked" } else { "host awake" },
            );
        }
        Some("dfu") => {
            // reply is lost with the reset; dfu-util sees the ROM device about a second later
            Timer::after(Duration::from_millis(20)).await;
            boot::reboot_to_bootloader();
        }
        Some("reset") => boot::reboot(),
        Some("wdtest") => {
            Timer::after(Duration::from_millis(20)).await; // let the echo out first
            loop {
                cortex_m::asm::nop(); // stall the executor: the watchdog resets the MCU about 4 s later
            }
        }
        Some("crashtest") => {
            Timer::after(Duration::from_millis(20)).await; // let the echo out first
            panic!("crashtest (streak before: {})", crate::system::crash::streak());
        }
        Some(other) => {
            // collect() on a full heapless Vec panics, so refuse long lines instead; `ce text` reads `raw`
            let mut args: heapless::Vec<&str, 8> = heapless::Vec::new();
            if words.any(|w| args.push(w).is_err()) && other != "ce" {
                let _ = out.push_str("too many arguments (max 8)\r\n");
                return;
            }
            let raw = cmd.trim_start_matches(|c: char| c.is_ascii_whitespace())[other.len()..].trim_matches(|c: char| c.is_ascii_whitespace());
            commands::run(other, &args, raw, out).await;
        }
    }
}

async fn write_str(tx: &mut Sender<'static, UsbDriver>, s: &str) -> Result<(), EndpointError> {
    for chunk in s.as_bytes().chunks(64) {
        tx.write_packet(chunk).await?;
    }
    if s.len() % 64 == 0 && !s.is_empty() {
        tx.write_packet(&[]).await?; // ZLP so the host flushes a full-size final packet
    }
    Ok(())
}
