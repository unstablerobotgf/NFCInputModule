//! USB CCID device class, ported from embassy-usb 0.7.0 `class::ccid::device` (MIT OR Apache-2.0)
//! to embassy-usb 0.6 (published embassy-stm32 0.6 still implements embassy-usb-driver 0.2).
//! Delete this file and use `embassy_usb::class::ccid` once embassy-stm32 moves to driver 0.3.
//!
//! Changes from upstream: messages are read by header dwLength (upstream hangs on 64-multiple
//! messages without a ZLP); bClassGetResponse/Envelope and bMaxCCIDBusySlots are configurable;
//! the interrupt endpoint is its own `CcidNotifier`; parameters and data blocks share one writer.

#![allow(dead_code)] // the full constant set is kept to match upstream

use core::mem::MaybeUninit;

use embassy_usb::control::{InResponse, OutResponse, Recipient, Request, RequestType};
use embassy_usb::driver::{Driver, Endpoint, EndpointError, EndpointIn, EndpointOut};
use embassy_usb::types::{InterfaceNumber, StringIndex};
use embassy_usb::{Builder, Handler};

pub const USB_CLASS_CCID: u8 = 0x0B;
pub const CCID_FUNCTIONAL_DESCRIPTOR: u8 = 0x21;
pub const HEADER_LEN: usize = 10;
pub const MAX_APDU_LEN: usize = 261;
pub const MAX_MESSAGE_LEN: usize = HEADER_LEN + MAX_APDU_LEN;

// PC_to_RDR (bulk OUT) and the RDR_to_PC reply each one needs (CCID 1.1 tables 6.1-1, 6.2-1).
pub const PC_TO_RDR_SET_PARAMETERS: u8 = 0x61;
pub const PC_TO_RDR_ICC_POWER_ON: u8 = 0x62;
pub const PC_TO_RDR_ICC_POWER_OFF: u8 = 0x63;
pub const PC_TO_RDR_GET_SLOT_STATUS: u8 = 0x65;
pub const PC_TO_RDR_SECURE: u8 = 0x69;
pub const PC_TO_RDR_T0APDU: u8 = 0x6A;
pub const PC_TO_RDR_ESCAPE: u8 = 0x6B;
pub const PC_TO_RDR_GET_PARAMETERS: u8 = 0x6C;
pub const PC_TO_RDR_RESET_PARAMETERS: u8 = 0x6D;
pub const PC_TO_RDR_ICC_CLOCK: u8 = 0x6E;
pub const PC_TO_RDR_XFR_BLOCK: u8 = 0x6F;
pub const PC_TO_RDR_MECHANICAL: u8 = 0x71;
pub const PC_TO_RDR_ABORT: u8 = 0x72;
pub const PC_TO_RDR_SET_DATA_RATE_AND_CLOCK: u8 = 0x73;

pub const RDR_TO_PC_DATA_BLOCK: u8 = 0x80;
pub const RDR_TO_PC_SLOT_STATUS: u8 = 0x81;
pub const RDR_TO_PC_PARAMETERS: u8 = 0x82;
pub const RDR_TO_PC_ESCAPE: u8 = 0x83;
pub const RDR_TO_PC_DATA_RATE_AND_CLOCK: u8 = 0x84;
pub const RDR_TO_PC_NOTIFY_SLOT_CHANGE: u8 = 0x50;

pub const CCID_REQ_ABORT: u8 = 0x01;
pub const CCID_REQ_GET_CLOCK_FREQUENCIES: u8 = 0x02;
pub const CCID_REQ_GET_DATA_RATES: u8 = 0x03;

/// bStatus: bits 1:0 bmICCStatus, bits 7:6 bmCommandStatus.
pub const ICC_ACTIVE: u8 = 0x00;
pub const ICC_INACTIVE: u8 = 0x01;
pub const ICC_ABSENT: u8 = 0x02;
pub const CMD_FAILED: u8 = 0x40;
pub const CMD_TIME_EXTENSION: u8 = 0x80;

/// bError when CMD_FAILED; 0x01..0x7F is the offset of the bad header field.
pub const ERR_CMD_NOT_SUPPORTED: u8 = 0x00;
pub const ERR_BAD_LENGTH: u8 = 0x01;
pub const ERR_BAD_SLOT: u8 = 0x05;
pub const ERR_HW_ERROR: u8 = 0xFB;
pub const ERR_XFR_OVERRUN: u8 = 0xFC;
pub const ERR_ICC_MUTE: u8 = 0xFE;
pub const ERR_CMD_ABORTED: u8 = 0xFF;

pub struct Config<'d> {
    pub max_slot_index: u8,
    pub voltage_support: u8,
    pub protocols: u32,
    pub default_clock_khz: u32,
    pub max_clock_khz: u32,
    pub default_data_rate_bps: u32,
    pub max_data_rate_bps: u32,
    pub max_ifsd: u32,
    pub features: u32,
    pub max_message_length: u32,
    /// 0xFF: echo the APDU's class byte (what the uTrust and OMNIKEY contactless readers report).
    pub class_get_response: u8,
    pub class_envelope: u8,
    pub max_busy_slots: u8,
    /// Interrupt IN `(max_packet_size, interval_ms)` for NotifySlotChange; required for removable cards.
    pub interrupt_endpoint: Option<(u16, u8)>,
    pub interface_name: Option<&'d str>,
}

impl Config<'_> {
    /// 52-byte body of the CCID functional descriptor (bLength and bDescriptorType are added by embassy-usb).
    pub fn functional_descriptor_body(&self) -> [u8; 52] {
        let mut b = [0u8; 52];
        let mut put = |at: usize, v: &[u8]| b[at..at + v.len()].copy_from_slice(v);
        // Offsets are the CCID 1.1 table 5.1-1 offsets minus the 2-byte descriptor header.
        put(0, &[0x10, 0x01]); // bcdCCID 1.10
        put(2, &[self.max_slot_index, self.voltage_support]);
        put(4, &self.protocols.to_le_bytes());
        put(8, &self.default_clock_khz.to_le_bytes());
        put(12, &self.max_clock_khz.to_le_bytes());
        // 16: bNumClockSupported = 0
        put(17, &self.default_data_rate_bps.to_le_bytes());
        put(21, &self.max_data_rate_bps.to_le_bytes());
        // 25: bNumDataRatesSupported = 0
        put(26, &self.max_ifsd.to_le_bytes());
        // 30: dwSynchProtocols = 0, 34: dwMechanical = 0
        put(38, &self.features.to_le_bytes());
        put(42, &self.max_message_length.to_le_bytes());
        put(46, &[self.class_get_response, self.class_envelope]);
        // 48: wLcdLayout = 0, 50: bPINSupport = 0
        put(51, &[self.max_busy_slots]);
        b
    }
}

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
    iface_string: Option<(StringIndex, &'static str)>,
    clock_khz: [u8; 4],
    data_rate_bps: [u8; 4],
}

impl Control {
    fn mine(&self, req: &Request) -> bool {
        req.request_type == RequestType::Class && req.recipient == Recipient::Interface && req.index == u16::from(self.iface.0)
    }
}

impl Handler for Control {
    fn get_string(&mut self, index: StringIndex, _lang_id: u16) -> Option<&str> {
        self.iface_string.filter(|(i, _)| *i == index).map(|(_, s)| s)
    }

    fn control_out(&mut self, req: Request, _buf: &[u8]) -> Option<OutResponse> {
        if !self.mine(&req) {
            return None;
        }
        // ABORT pairs with PC_to_RDR_Abort on bulk OUT; commands here run to completion, so just accept it.
        Some(if req.request == CCID_REQ_ABORT { OutResponse::Accepted } else { OutResponse::Rejected })
    }

    fn control_in<'a>(&'a mut self, req: Request, buf: &'a mut [u8]) -> Option<InResponse<'a>> {
        if !self.mine(&req) {
            return None;
        }
        // Microsoft asks readers to answer these even with zero counts in the descriptor.
        let v = match req.request {
            CCID_REQ_GET_CLOCK_FREQUENCIES => self.clock_khz,
            CCID_REQ_GET_DATA_RATES => self.data_rate_bps,
            _ => return Some(InResponse::Rejected),
        };
        let n = v.len().min(buf.len());
        buf[..n].copy_from_slice(&v[..n]);
        Some(InResponse::Accepted(&buf[..n]))
    }
}

/// One decoded bulk OUT message.
pub struct Command<'a> {
    pub message_type: u8,
    pub slot: u8,
    pub seq: u8,
    /// The three message-specific header bytes (bBWI/wLevelParameter, bPowerSelect, bProtocolNum...).
    pub specific: [u8; 3],
    pub payload: &'a [u8],
    /// dwLength was larger than the buffer; the payload was read and dropped.
    pub overrun: bool,
}

pub struct CcidDevice<'d, D: Driver<'d>> {
    reader: CcidReader<'d, D>,
    writer: CcidWriter<'d, D>,
    notifier: CcidNotifier<'d, D>,
}

impl<'d, D: Driver<'d>> CcidDevice<'d, D> {
    pub fn new(builder: &mut Builder<'d, D>, state: &'d mut State, config: Config<'static>) -> Self {
        let iface_string = config.interface_name.map(|s| (builder.string(), s));
        let mut func = builder.function(USB_CLASS_CCID, 0, 0);
        let mut iface = func.interface();
        let iface_number = iface.interface_number();
        let mut alt = iface.alt_setting(USB_CLASS_CCID, 0, 0, iface_string.map(|(i, _)| i));
        alt.descriptor(CCID_FUNCTIONAL_DESCRIPTOR, &config.functional_descriptor_body());
        let write_ep = alt.endpoint_bulk_in(None, 64);
        let read_ep = alt.endpoint_bulk_out(None, 64);
        let int_ep = config.interrupt_endpoint.map(|(size, ms)| alt.endpoint_interrupt_in(None, size, ms));
        drop(func);

        let control = state.control.write(Control {
            iface: iface_number,
            iface_string,
            clock_khz: config.default_clock_khz.to_le_bytes(),
            data_rate_bps: config.default_data_rate_bps.to_le_bytes(),
        });
        builder.handler(control);

        Self { reader: CcidReader { read_ep }, writer: CcidWriter { write_ep }, notifier: CcidNotifier { int_ep } }
    }

    pub fn split(self) -> (CcidReader<'d, D>, CcidWriter<'d, D>, CcidNotifier<'d, D>) {
        (self.reader, self.writer, self.notifier)
    }
}

pub struct CcidReader<'d, D: Driver<'d>> {
    read_ep: D::EndpointOut,
}

impl<'d, D: Driver<'d>> CcidReader<'d, D> {
    pub async fn wait_connection(&mut self) {
        self.read_ep.wait_enabled().await;
    }

    /// Read one message, packet by packet, until the header's dwLength is satisfied.
    pub async fn read_command<'a>(&mut self, buf: &'a mut [u8]) -> Result<Command<'a>, EndpointError> {
        let mut pkt = [0u8; 64];
        // A stray ZLP after a 64-multiple message shows up here as an empty read: skip it.
        let mut n = 0;
        while n == 0 {
            n = self.read_ep.read(&mut pkt).await?;
        }
        if n < HEADER_LEN {
            return Ok(Command { message_type: pkt[0], slot: 0, seq: 0, specific: [0; 3], payload: &[], overrun: true });
        }
        // Saturate: a host-sent dwLength near u32::MAX must not wrap below HEADER_LEN (slice panic).
        let total = HEADER_LEN.saturating_add(u32::from_le_bytes([pkt[1], pkt[2], pkt[3], pkt[4]]) as usize);
        let mut have = n.min(buf.len());
        buf[..have].copy_from_slice(&pkt[..have]);
        let mut seen = n;
        while seen < total && n == pkt.len() {
            n = self.read_ep.read(&mut pkt).await?;
            let take = n.min(buf.len() - have);
            buf[have..have + take].copy_from_slice(&pkt[..take]);
            have += take;
            seen += n;
        }
        let overrun = total > buf.len() || seen < total;
        let end = total.min(have);
        Ok(Command {
            message_type: buf[0],
            slot: buf[5],
            seq: buf[6],
            specific: [buf[7], buf[8], buf[9]],
            payload: &buf[HEADER_LEN..end],
            overrun,
        })
    }
}

pub struct CcidWriter<'d, D: Driver<'d>> {
    write_ep: D::EndpointIn,
}

impl<'d, D: Driver<'d>> CcidWriter<'d, D> {
    /// Any RDR_to_PC bulk message: header + data, ending with a ZLP when the length is a 64-multiple.
    pub async fn send(&mut self, message_type: u8, slot: u8, seq: u8, status: u8, error: u8, specific: u8, data: &[u8]) -> Result<(), EndpointError> {
        let mut msg = [0u8; MAX_MESSAGE_LEN];
        let data = &data[..data.len().min(MAX_APDU_LEN)];
        crate::diag::trace::ccid(1, message_type, slot, seq, [status, error, specific], data);
        msg[0] = message_type;
        msg[1..5].copy_from_slice(&(data.len() as u32).to_le_bytes());
        msg[5..10].copy_from_slice(&[slot, seq, status, error, specific]);
        msg[HEADER_LEN..HEADER_LEN + data.len()].copy_from_slice(data);
        self.write_ep.write_transfer(&msg[..HEADER_LEN + data.len()], true).await
    }

    pub async fn send_data_block(&mut self, slot: u8, seq: u8, status: u8, error: u8, data: &[u8]) -> Result<(), EndpointError> {
        self.send(RDR_TO_PC_DATA_BLOCK, slot, seq, status, error, 0, data).await
    }

    pub async fn send_slot_status(&mut self, slot: u8, seq: u8, status: u8, error: u8, clock_status: u8) -> Result<(), EndpointError> {
        self.send(RDR_TO_PC_SLOT_STATUS, slot, seq, status, error, clock_status, &[]).await
    }

    pub async fn send_parameters(&mut self, slot: u8, seq: u8, status: u8, error: u8, protocol_num: u8, params: &[u8]) -> Result<(), EndpointError> {
        self.send(RDR_TO_PC_PARAMETERS, slot, seq, status, error, protocol_num, params).await
    }
}

pub struct CcidNotifier<'d, D: Driver<'d>> {
    int_ep: Option<D::EndpointIn>,
}

impl<'d, D: Driver<'d>> CcidNotifier<'d, D> {
    pub async fn wait_connection(&mut self) {
        if let Some(ep) = self.int_ep.as_mut() {
            ep.wait_enabled().await;
        }
    }

    /// RDR_to_PC_NotifySlotChange: 2 bits per slot, b0 = present, b1 = changed.
    pub async fn notify_slot_change(&mut self, slot: u8, present: bool) -> Result<(), EndpointError> {
        let Some(ep) = self.int_ep.as_mut() else { return Ok(()) };
        let bits: u8 = if present { 0x03 } else { 0x02 };
        ep.write(&[RDR_TO_PC_NOTIFY_SLOT_CHANGE, bits << ((slot & 3) * 2)]).await
    }
}
