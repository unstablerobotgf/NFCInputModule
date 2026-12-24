//! USB DFU 1.1 runtime interface: DFU_DETACH reboots into the STM32 ROM DfuSe bootloader (0483:DF11),
//! so fwupd and dfu-util can start an update without the console. Modelled on embassy-usb 0.6
//! `class::dfu::app_mode`, plus an interface string, GETSTATE, and per-interface request filtering.

use core::mem::MaybeUninit;

use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::signal::Signal;
use embassy_time::Timer;
use embassy_usb::control::{InResponse, OutResponse, Recipient, Request, RequestType};
use embassy_usb::driver::Driver;
use embassy_usb::msos::{CompatibleIdFeatureDescriptor, PropertyData, RegistryPropertyFeatureDescriptor};
use embassy_usb::types::{InterfaceNumber, StringIndex};
use embassy_usb::{Builder, Handler};

const CLASS_APP_SPECIFIC: u8 = 0xFE;
const SUBCLASS_DFU: u8 = 0x01;
const PROTOCOL_RUNTIME: u8 = 0x01;
const DESC_DFU_FUNCTIONAL: u8 = 0x21;

const REQ_DETACH: u8 = 0x00;
const REQ_GETSTATUS: u8 = 0x03;
const REQ_GETSTATE: u8 = 0x05;
const STATE_APP_IDLE: u8 = 0;
const STATE_APP_DETACH: u8 = 1;

/// WillDetach | CanUpload | CanDnload: we re-enumerate ourselves, as the ROM bootloader does.
const ATTRIBUTES: u8 = 0x0B;
const DETACH_TIMEOUT_MS: u16 = 1000;
/// Matches the ROM DfuSe transfer size and version (assumed 1024 / 1.1a; fwupd re-reads both after detach).
const TRANSFER_SIZE: u16 = 1024;
const DFU_VERSION: u16 = 0x011A;

const GUID: &str = "{906E64DD-BCC0-475B-9B2B-6E073D1B5740}";

/// Set by DFU_DETACH; the task reboots once the control transfer has been acknowledged.
static DETACH: Signal<CriticalSectionRawMutex, ()> = Signal::new();

pub struct State {
    control: MaybeUninit<Control>,
}

impl State {
    pub const fn new() -> Self {
        Self { control: MaybeUninit::uninit() }
    }
}

struct Control {
    iface: InterfaceNumber,
    name: StringIndex,
    state: u8,
}

impl Control {
    fn mine(&self, req: &Request) -> bool {
        req.request_type == RequestType::Class && req.recipient == Recipient::Interface && req.index == u16::from(self.iface.0)
    }
}

impl Handler for Control {
    fn get_string(&mut self, index: StringIndex, _lang_id: u16) -> Option<&str> {
        (index == self.name).then_some("NFC Input Module Firmware Update")
    }

    fn control_out(&mut self, req: Request, _data: &[u8]) -> Option<OutResponse> {
        if !self.mine(&req) {
            return None;
        }
        if req.request != REQ_DETACH {
            return Some(OutResponse::Rejected);
        }
        self.state = STATE_APP_DETACH;
        DETACH.signal(());
        Some(OutResponse::Accepted)
    }

    fn control_in<'a>(&'a mut self, req: Request, buf: &'a mut [u8]) -> Option<InResponse<'a>> {
        if !self.mine(&req) {
            return None;
        }
        let n = match req.request {
            // bStatus OK, bwPollTimeout 0, bState, iString 0
            REQ_GETSTATUS => {
                buf[..6].copy_from_slice(&[0, 0, 0, 0, self.state, 0]);
                6
            }
            REQ_GETSTATE => {
                buf[0] = self.state;
                1
            }
            _ => return Some(InResponse::Rejected),
        };
        Some(InResponse::Accepted(&buf[..n]))
    }
}

/// Adds the DFU runtime function, bound to WinUSB on Windows through MS OS 2.0.
pub fn add<'d, D: Driver<'d>>(builder: &mut Builder<'d, D>, state: &'d mut State) {
    let name = builder.string();
    let mut func = builder.function(CLASS_APP_SPECIFIC, SUBCLASS_DFU, PROTOCOL_RUNTIME);
    func.msos_feature(CompatibleIdFeatureDescriptor::new("WINUSB", ""));
    func.msos_feature(RegistryPropertyFeatureDescriptor::new("DeviceInterfaceGUIDs", PropertyData::RegMultiSz(&[GUID])));
    let mut iface = func.interface();
    let iface_number = iface.interface_number();
    let mut alt = iface.alt_setting(CLASS_APP_SPECIFIC, SUBCLASS_DFU, PROTOCOL_RUNTIME, Some(name));
    let [t0, t1] = DETACH_TIMEOUT_MS.to_le_bytes();
    let [s0, s1] = TRANSFER_SIZE.to_le_bytes();
    let [v0, v1] = DFU_VERSION.to_le_bytes();
    alt.descriptor(DESC_DFU_FUNCTIONAL, &[ATTRIBUTES, t0, t1, s0, s1, v0, v1]);
    drop(func);
    let control = state.control.write(Control { iface: iface_number, name, state: STATE_APP_IDLE });
    builder.handler(control);
}

#[embassy_executor::task]
pub async fn detach_task() -> ! {
    DETACH.wait().await;
    defmt::warn!("DFU_DETACH: rebooting to the ROM bootloader");
    Timer::after_millis(50).await; // let the status stage reach the host first
    crate::system::boot::reboot_to_bootloader();
}
