//! Diagnostics event stream. Producers push whole frames `[type][flags][len u16 LE][payload]` into a byte
//! pipe that `diag::tx_task` drains to bulk IN. A full pipe drops the event (counted), so tracing never blocks.
//! All producers run on the one thread-mode executor, so the room check and the writes can't interleave.

use core::sync::atomic::{AtomicU32, Ordering::Relaxed};

use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::pipe::Pipe;

use crate::st25r300::{Error, WuReading};

pub static PIPE: Pipe<CriticalSectionRawMutex, 8192> = Pipe::new();
/// Enabled categories (`cat::*`); 0 until a host asks, so tracing costs one load per hook.
pub static MASK: AtomicU32 = AtomicU32::new(0);
pub static DROPPED: AtomicU32 = AtomicU32::new(0);

pub mod cat {
    pub const RF: u32 = 1 << 0;
    pub const FIELD: u32 = 1 << 1;
    pub const CARD: u32 = 1 << 2;
    pub const CCID: u32 = 1 << 3;
    pub const FAULT: u32 = 1 << 4;
    pub const ANTENNA: u32 = 1 << 5;
    pub const WAKE: u32 = 1 << 6;
    pub const CE: u32 = 1 << 7;
}

/// Frame types. 0x0_ host commands, 0x8_ replies, 0xA_ events.
pub mod ty {
    pub const PING: u8 = 0x01;
    pub const GET_INFO: u8 = 0x02;
    pub const SET_TRACE: u8 = 0x03;
    pub const STREAM_TEST: u8 = 0x04;
    pub const SET_FAULT: u8 = 0x05;
    pub const SET_MONITOR: u8 = 0x06;
    pub const SET_WAKEUP: u8 = 0x07;
    pub const SET_CE: u8 = 0x08;
    pub const PONG: u8 = 0x81;
    pub const INFO: u8 = 0x82;
    pub const TRACE_MASK: u8 = 0x83;
    pub const STREAM_DONE: u8 = 0x84;
    pub const FAULT_STATE: u8 = 0x85;
    pub const MONITOR_STATE: u8 = 0x86;
    pub const WAKEUP_STATE: u8 = 0x87;
    pub const CE_STATE: u8 = 0x88;
    pub const ERROR: u8 = 0x8F;
    pub const PCD_TX: u8 = 0xA0;
    pub const PICC_RX: u8 = 0xA1;
    pub const FIELD: u8 = 0xA2;
    pub const CARD: u8 = 0xA3;
    pub const CCID: u8 = 0xA4;
    pub const FAULT: u8 = 0xA5;
    pub const ANTENNA: u8 = 0xA6;
    pub const WAKE: u8 = 0xA7;
    pub const CE: u8 = 0xA8;
    pub const DROPPED: u8 = 0xAE;
    pub const STREAM: u8 = 0xAF;
}

pub fn enabled(c: u32) -> bool {
    MASK.load(Relaxed) & c != 0
}

pub fn now_us() -> u32 {
    embassy_time::Instant::now().as_micros() as u32
}

fn write_all(mut b: &[u8]) {
    while !b.is_empty() {
        match PIPE.try_write(b) {
            Ok(n) => b = &b[n..],
            Err(_) => return, // unreachable after the room check
        }
    }
}

/// Queue one frame built from `parts`, whole or not at all.
pub fn push(kind: u8, parts: &[&[u8]]) -> bool {
    let len: usize = parts.iter().map(|p| p.len()).sum();
    if len > 0xFFFF || PIPE.free_capacity() < 4 + len {
        DROPPED.fetch_add(1, Relaxed);
        return false;
    }
    let [l0, l1] = (len as u16).to_le_bytes();
    write_all(&[kind, 0, l0, l1]);
    for p in parts {
        write_all(p);
    }
    true
}

/// Same as `push`, but waits for room (replies and the throughput test, never events).
/// Waits before writing anything: an await mid-frame would let another producer's frame interleave.
pub async fn push_wait(kind: u8, parts: &[&[u8]]) {
    let len: usize = parts.iter().map(|p| p.len()).sum();
    while PIPE.free_capacity() < 4 + len {
        embassy_time::Timer::after_micros(200).await;
    }
    push(kind, parts);
}

pub fn pcd_tx(tx: &[u8], bits: u16, parity: bool, crc: bool) {
    if enabled(cat::RF) {
        let [b0, b1] = bits.to_le_bytes();
        push(ty::PCD_TX, &[&now_us().to_le_bytes(), &[b0, b1, u8::from(parity) | u8::from(crc) << 1], tx]);
    }
}

/// `[t][code][detail][rx bytes]`: code 0 ok, 1 timeout, 2 no response, 3 collision (detail = bit), 4 RX error
/// (detail = STATUS_STATIC3), 5 buffer too small, 6 external field.
pub fn picc_rx(res: &Result<usize, Error>, rx: &[u8]) {
    if !enabled(cat::RF) {
        return;
    }
    let (code, detail, data): (u8, u8, &[u8]) = match res {
        Ok(n) => (0, 0, &rx[..(*n).min(rx.len())]),
        Err(Error::Timeout) => (1, 0, &[]),
        Err(Error::NoResponse) => (2, 0, &[]),
        Err(Error::Collision { byte, bit }) => (3, byte.wrapping_mul(8).wrapping_add(*bit), &[]),
        Err(Error::Rx(s)) => (4, *s, &[]),
        Err(Error::BufferTooSmall) => (5, 0, &[]),
        Err(Error::ExternalField) => (6, 0, &[]),
        Err(Error::WrongId(v) | Error::OscNotReady(v)) => (7, *v, &[]),
    };
    push(ty::PICC_RX, &[&now_us().to_le_bytes(), &[code, detail], data]);
}

pub fn field(on: bool) {
    if enabled(cat::FIELD) {
        push(ty::FIELD, &[&now_us().to_le_bytes(), &[u8::from(on)]]);
    }
}

pub fn card(present: bool, sak: u8, uid: &[u8]) {
    if enabled(cat::CARD) {
        push(ty::CARD, &[&now_us().to_le_bytes(), &[u8::from(present), sak], uid]);
    }
}

/// `[t][dir 0 = host->reader, 1 = reader->host][type][slot][seq][3 header bytes][data len u16][data, first 64 B]`
pub fn ccid(dir: u8, kind: u8, slot: u8, seq: u8, hdr: [u8; 3], data: &[u8]) {
    if enabled(cat::CCID) {
        let [l0, l1] = (data.len() as u16).to_le_bytes();
        push(ty::CCID, &[&now_us().to_le_bytes(), &[dir, kind, slot, seq, hdr[0], hdr[1], hdr[2], l0, l1], &data[..data.len().min(64)]]);
    }
}

/// `[t][kind][a][b]`: 1 bit flipped (a = byte, b = bit), 2 CRC inverted, 3 TX delayed, 4 reply dropped.
pub fn fault(kind: u8, a: u8, b: u8) {
    if enabled(cat::FAULT) {
        push(ty::FAULT, &[&now_us().to_le_bytes(), &[kind, a, b]]);
    }
}

pub mod wake_kind {
    /// A WU IRQ: threshold (I_wui/I_wuq), or I_wutme when every measurement is reported.
    pub const EVENT: u8 = 0;
    /// The poll loop put the chip (back) into WU.
    pub const START: u8 = 1;
    /// First reference after a start; irqs b0 = pinned near the ADC rail.
    pub const REF: u8 = 2;
}

/// `[t][kind][IRQ3 WU bits][WU status][i_adc][i_ref][q_adc][q_ref]` (ADC and references are i8).
pub fn wake(kind: u8, r: &WuReading) {
    if enabled(cat::WAKE) {
        push(ty::WAKE, &[&now_us().to_le_bytes(), &[kind, r.irqs, r.status, r.i_adc as u8, r.i_ref as u8, r.q_adc as u8, r.q_ref as u8]]);
    }
}

pub mod ce_dir {
    /// A frame from the other reader (CRC stripped).
    pub const RX: u8 = 0;
    /// Our response.
    pub const TX: u8 = 1;
    /// ce_state changed (value = new state).
    pub const STATE: u8 = 2;
    /// External field (value 1 on, 0 off).
    pub const FIELD: u8 = 3;
    /// RX error (value = STATUS_STATIC3) or a failed send.
    pub const ERROR: u8 = 4;
}

/// `[t][dir][value][bytes]`: card emulation traffic and state, value = ce_state for RX/TX.
pub fn ce(dir: u8, value: u8, data: &[u8]) {
    if enabled(cat::CE) {
        push(ty::CE, &[&now_us().to_le_bytes(), &[dir, value], data]);
    }
}
