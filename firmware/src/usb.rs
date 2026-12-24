//! USB composite, one IAD per function: CDC ACM console (if 0-1), CCID reader (2), DFU runtime (3),
//! diagnostics vendor interface (4). DFU and diagnostics get WinUSB on Windows through MS OS 2.0.

use core::fmt::Write as _;

use defmt::{info, warn};
use embassy_futures::select::{Either, select};
use embassy_stm32::usb::Driver;
use embassy_stm32::{Peri, peripherals};
use embassy_time::{Duration, Timer};
use embassy_usb::class::cdc_acm::{CdcAcmClass, ControlChanged, Receiver, Sender, State};
use embassy_usb::driver::EndpointError;
use embassy_usb::{Builder, UsbDevice};
use heapless::String;
use static_cell::StaticCell;

use crate::ccid_class::{self, CcidDevice, CcidNotifier, CcidReader, CcidWriter};
use crate::{board, boot, ccid, dfu_rt, diag, nfc};

pub type UsbDriver = Driver<'static, peripherals::USB_OTG_FS>;

/// Vendor request code Windows uses to fetch the MS OS 2.0 descriptor set.
const MSOS_VENDOR_CODE: u8 = 0x01;

/// pid.codes test PID. Replace before shipping anything beyond the two hand-built boards.
const VID: u16 = 0x1209;
const PID: u16 = 0x0001;

pub struct Console {
    pub device: UsbDevice<'static, UsbDriver>,
    pub tx: Sender<'static, UsbDriver>,
    pub rx: Receiver<'static, UsbDriver>,
    pub ctrl: ControlChanged<'static>,
    pub ccid: (CcidReader<'static, UsbDriver>, CcidWriter<'static, UsbDriver>, CcidNotifier<'static, UsbDriver>),
    pub diag: diag::Endpoints<'static, UsbDriver>,
}

pub fn build(
    usb: Peri<'static, peripherals::USB_OTG_FS>,
    dp: Peri<'static, peripherals::PA12>,
    dm: Peri<'static, peripherals::PA11>,
) -> Console {
    // EP_OUT holds one max packet per OUT endpoint: EP0 + CDC + CCID + diag = 256, plus headroom.
    static EP_OUT: StaticCell<[u8; 320]> = StaticCell::new();
    static CFG_DESC: StaticCell<[u8; 512]> = StaticCell::new();
    static BOS_DESC: StaticCell<[u8; 256]> = StaticCell::new();
    // MS OS 2.0 set is ~340 B (2 functions x WINUSB + UTF-16 GUID property); 256 panicked at boot.
    static MSOS_DESC: StaticCell<[u8; 512]> = StaticCell::new();
    // String descriptors are built here: 2 + 2 * chars must fit ("...Firmware Update" is 66 B).
    static CTRL_BUF: StaticCell<[u8; 128]> = StaticCell::new();
    static CDC_STATE: StaticCell<State> = StaticCell::new();
    static CCID_STATE: StaticCell<ccid_class::State> = StaticCell::new();
    static DFU_STATE: StaticCell<dfu_rt::State> = StaticCell::new();
    static DIAG_STATE: StaticCell<diag::State> = StaticCell::new();

    let mut otg = embassy_stm32::usb::Config::default();
    otg.vbus_detection = false; // bus powered from the pogo pads, no VBUS sense pin
    let driver = Driver::new_fs(usb, board::Irqs, dp, dm, EP_OUT.init([0; 320]), otg);

    let mut cfg = embassy_usb::Config::new(VID, PID);
    cfg.manufacturer = Some("Sierpinski Systems");
    cfg.product = Some("NFC Input Module");
    // Chip UID: Windows discards serials containing commas, which board::NAME has.
    cfg.serial_number = Some(embassy_stm32::uid::uid_hex());
    cfg.max_power = 250;
    cfg.device_release = 0x0020; // bcdDevice = firmware 0.2.0; fwupd reports it as the version
    cfg.max_packet_size_0 = 64;
    cfg.composite_with_iads = true;
    cfg.device_class = 0xEF;
    cfg.device_sub_class = 0x02;
    cfg.device_protocol = 0x01;

    let mut builder = Builder::new(
        driver,
        cfg,
        CFG_DESC.init([0; 512]),
        BOS_DESC.init([0; 256]),
        MSOS_DESC.init([0; 512]),
        CTRL_BUF.init([0; 128]),
    );
    builder.msos_descriptor(embassy_usb::msos::windows_version::WIN8_1, MSOS_VENDOR_CODE);
    let class = CdcAcmClass::new(&mut builder, CDC_STATE.init(State::new()), 64);
    let (tx, rx, ctrl) = class.split_with_control();
    let ccid = CcidDevice::new(&mut builder, CCID_STATE.init(ccid_class::State::new()), ccid::config()).split();
    dfu_rt::add(&mut builder, DFU_STATE.init(dfu_rt::State::new()));
    let diag = diag::add(&mut builder, DIAG_STATE.init(diag::State::new()));
    Console { device: builder.build(), tx, rx, ctrl, ccid, diag }
}

#[embassy_executor::task]
pub async fn usb_task(mut device: UsbDevice<'static, UsbDriver>) -> ! {
    device.run().await
}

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
    let mut crash: String<320> = String::new();
    crate::crash::report(&mut crash);
    write_str(tx, &crash).await?;
    write_str(tx, BANNER).await?;
    let mut line: String<256> = String::new(); // room for an APDU in hex
    let mut buf = [0u8; 64];
    loop {
        let n = match select(rx.read_packet(&mut buf), ctrl.control_changed()).await {
            Either::First(r) => r?,
            Either::Second(()) => {
                check_touch(rx, ctrl).await;
                continue;
            }
        };
        for &b in &buf[..n] {
            match b {
                b'\r' | b'\n' => {
                    write_str(tx, "\r\n").await?;
                    let mut out: String<512> = String::new();
                    run(line.trim(), &mut out).await;
                    write_str(tx, &out).await?;
                    write_str(tx, "> ").await?;
                    line.clear();
                }
                0x08 | 0x7f => {
                    if line.pop().is_some() {
                        write_str(tx, "\x08 \x08").await?;
                    }
                }
                _ if line.push(b as char).is_ok() => tx.write_packet(&[b]).await?,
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
                 crashtest        panic on purpose (restarts the app; the 3rd in a row goes to DFU)\r\n",
            );
            let _ = out.push_str(nfc::HELP);
        }
        Some("board") => {
            let _ = write!(out, "{}\r\n", board::NAME);
        }
        Some("sleep") => {
            let _ = write!(out, "~SLEEP is {}\r\n", if crate::sleep_n_high() { "high (awake)" } else { "low (host asleep)" });
        }
        Some("dfu") => {
            // reply is lost with the reset; dfu-util sees the ROM device about a second later
            Timer::after(Duration::from_millis(20)).await;
            boot::reboot_to_bootloader();
        }
        Some("reset") => boot::reboot(),
        Some("crashtest") => {
            Timer::after(Duration::from_millis(20)).await; // let the echo out first
            panic!("crashtest (streak before: {})", crate::crash::streak());
        }
        Some(other) => {
            // collect() on a full heapless Vec panics, so refuse long lines instead
            let mut args: heapless::Vec<&str, 8> = heapless::Vec::new();
            if words.any(|w| args.push(w).is_err()) {
                let _ = out.push_str("too many arguments (max 8)\r\n");
                return;
            }
            nfc::console(other, &args, out).await;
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
