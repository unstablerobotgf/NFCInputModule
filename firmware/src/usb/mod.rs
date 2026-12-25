//! USB composite, one IAD per function: CDC ACM console (if 0-1), CCID reader (2), DFU runtime (3),
//! diagnostics vendor interface (4). DFU and diagnostics get WinUSB on Windows through MS OS 2.0.

pub mod ccid;
pub mod ccid_class;
pub mod dfu_rt;

use embassy_stm32::usb::Driver;
use embassy_stm32::{Peri, peripherals};
use embassy_usb::class::cdc_acm::{CdcAcmClass, ControlChanged, Receiver, Sender, State};
use embassy_usb::{Builder, UsbDevice};
use static_cell::StaticCell;

use crate::{board, diag};
use ccid_class::{CcidDevice, CcidNotifier, CcidReader, CcidWriter};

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
    static POWER: StaticCell<PowerHandler> = StaticCell::new();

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
    builder.handler(POWER.init(PowerHandler));
    Console { device: builder.build(), tx, rx, ctrl, ccid, diag }
}

/// USB suspend counts as host asleep (`system::power`).
struct PowerHandler;

impl embassy_usb::Handler for PowerHandler {
    fn suspended(&mut self, suspended: bool) {
        crate::system::power::set_usb_suspended(suspended);
    }

    // A bus reset ends a suspend too, but embassy-usb 0.7 only calls reset() for it.
    fn reset(&mut self) {
        crate::system::power::set_usb_suspended(false);
    }

    fn configured(&mut self, _configured: bool) {
        crate::system::power::set_usb_suspended(false);
    }
}

#[embassy_executor::task]
pub async fn usb_task(mut device: UsbDevice<'static, UsbDriver>) -> ! {
    device.run().await
}
