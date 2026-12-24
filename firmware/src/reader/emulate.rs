//! Card emulation: the module answers another reader as an ISO-DEP card holding one NDEF text record
//! (NFC Forum Type 4 Tag). The chip does anticollision and RATS; this task does blocks and APDUs.

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

use embassy_time::{Duration, Timer};

use super::NFC;
use crate::diag::trace;
use crate::st25r300::{ce_state, CeConfig};

/// Emulate a card instead of reading cards (auto-poll steps aside while this is on).
pub static ENABLED: AtomicBool = AtomicBool::new(false);
/// 4-byte UID, big-endian; changing it restarts CE.
pub static UID: AtomicU32 = AtomicU32::new(u32::from_be_bytes([0x08, 0x4E, 0x46, 0x43]));
pub static APDUS: AtomicU32 = AtomicU32::new(0);
pub static SESSIONS: AtomicU32 = AtomicU32::new(0);

const NDEF_AID: [u8; 7] = [0xD2, 0x76, 0x00, 0x00, 0x85, 0x01, 0x01];
/// CC file: version 2.0, MLe 59, MLc 52, NDEF file E104 of up to 128 bytes, read-only.
const CC: [u8; 15] = [0x00, 0x0F, 0x20, 0x00, 0x3B, 0x00, 0x34, 0x04, 0x06, 0xE1, 0x04, 0x00, 0x80, 0x00, 0xFF];
const TEXT: &[u8] = b"Hello from the NFC Input Module";

#[derive(Clone, Copy, PartialEq)]
enum File {
    None,
    Cc,
    Ndef,
}

struct Tag {
    app: bool,
    file: File,
    ndef: [u8; 64],
    ndef_len: usize,
}

impl Tag {
    fn new() -> Self {
        // NLEN, then one short well-known Text record: D1 01 len 'T', status (UTF-8, lang 2), "en", text
        let mut ndef = [0u8; 64];
        let rec = 3 + TEXT.len();
        ndef[..2].copy_from_slice(&((4 + rec) as u16).to_be_bytes());
        ndef[2..9].copy_from_slice(&[0xD1, 0x01, rec as u8, b'T', 0x02, b'e', b'n']);
        ndef[9..9 + TEXT.len()].copy_from_slice(TEXT);
        Self { app: false, file: File::None, ndef, ndef_len: 9 + TEXT.len() }
    }

    /// One command APDU in, the response (data + SW) out.
    fn apdu(&mut self, c: &[u8], r: &mut [u8]) -> usize {
        let sw = |r: &mut [u8], off: usize, s: u16| {
            r[off..off + 2].copy_from_slice(&s.to_be_bytes());
            off + 2
        };
        if c.len() < 4 {
            return sw(r, 0, 0x6700);
        }
        let (ins, p1, p2) = (c[1], c[2], c[3]);
        let lc_data = if c.len() > 5 { &c[5..(5 + usize::from(c[4])).min(c.len())] } else { &[][..] };
        match ins {
            // A failed SELECT keeps the current selection (ISO 7816-4); Windows probes other AIDs on insertion.
            0xA4 if p1 == 0x04 => {
                if lc_data != NDEF_AID {
                    return sw(r, 0, 0x6A82);
                }
                (self.app, self.file) = (true, File::None);
                sw(r, 0, 0x9000)
            }
            0xA4 if p1 == 0x00 => {
                let f = match lc_data {
                    [0xE1, 0x03] if self.app => File::Cc,
                    [0xE1, 0x04] if self.app => File::Ndef,
                    _ => return sw(r, 0, 0x6A82),
                };
                self.file = f;
                sw(r, 0, 0x9000)
            }
            0xB0 => {
                let data: &[u8] = match self.file {
                    File::Cc => &CC,
                    File::Ndef => &self.ndef[..self.ndef_len],
                    File::None => return sw(r, 0, 0x6986),
                };
                let off = usize::from(u16::from_be_bytes([p1, p2]));
                let le = if c.len() >= 5 { usize::from(c[4]) } else { 0 };
                let le = if le == 0 { 256 } else { le }.min(59);
                if off > data.len() {
                    return sw(r, 0, 0x6B00);
                }
                let n = (data.len() - off).min(le);
                r[..n].copy_from_slice(&data[off..off + n]);
                sw(r, n, 0x9000)
            }
            _ => sw(r, 0, 0x6D00),
        }
    }
}

fn config() -> CeConfig {
    let mut c = CeConfig::DEFAULT;
    c.uid[..4].copy_from_slice(&UID.load(Relaxed).to_be_bytes());
    c
}

#[embassy_executor::task]
pub async fn ce_task() -> ! {
    let mut tag = Tag::new();
    let mut rx = [0u8; 64];
    let mut last = [0u8; 64];
    let mut last_len = 0usize;
    // ISO 14443-4 PICC block number: starts at 1, toggles with every I-block received.
    let mut bn = 1u8;
    let mut uid = UID.load(Relaxed);
    loop {
        if !ENABLED.load(Relaxed) {
            if let Some(chip) = NFC.lock().await.as_mut() {
                if chip.ce_active() {
                    chip.ce_stop().await;
                    trace::ce(trace::ce_dir::STATE, ce_state::POWER_OFF, &[]);
                }
            }
            Timer::after_millis(100).await;
            continue;
        }
        {
            let mut nfc = NFC.lock().await;
            let Some(chip) = nfc.as_mut() else { continue };
            if !chip.ce_active() || UID.load(Relaxed) != uid {
                uid = UID.load(Relaxed);
                chip.ce_stop().await;
                if chip.ce_start(&config()).await.is_err() {
                    drop(nfc);
                    Timer::after_millis(500).await;
                    continue;
                }
                let s = chip.ce_state().await;
                trace::ce(trace::ce_dir::STATE, s, &[]);
            }
            // Short waits keep the NFC lock free for the console; FWI 8 gives the reader 77 ms per block.
            let ev = chip.ce_poll(&mut rx, Duration::from_millis(10)).await;
            if let Some(on) = ev.field {
                trace::ce(trace::ce_dir::FIELD, u8::from(on), &[]);
            }
            if let Some(s) = ev.state {
                trace::ce(trace::ce_dir::STATE, s, &[]);
                if s == ce_state::CARD_EMU_4A {
                    SESSIONS.fetch_add(1, Relaxed);
                    tag = Tag::new();
                    (last_len, bn) = (0, 1);
                }
            }
            if let Some(e) = ev.rx_err {
                trace::ce(trace::ce_dir::ERROR, e, &[]);
            }
            if let Some(n) = ev.frame {
                let f = &rx[..n];
                trace::ce(trace::ce_dir::RX, chip.ce_state().await, f);
                let mut resp = [0u8; 64];
                let len = match f.first() {
                    // I-block (no chaining, CID or NAD: the ATS offers neither); reply with the same block number
                    Some(&pcb) if pcb & 0xE2 == 0x02 && pcb & 0x1C == 0 => {
                        APDUS.fetch_add(1, Relaxed);
                        bn = pcb & 1;
                        resp[0] = 0x02 | bn;
                        1 + tag.apdu(&f[1..], &mut resp[1..])
                    }
                    // R-block with our block number: send the last block again (rule 11)
                    Some(&pcb) if pcb & 0xE6 == 0xA2 && pcb & 1 == bn && last_len > 0 => {
                        resp[..last_len].copy_from_slice(&last[..last_len]);
                        last_len
                    }
                    // R(NAK) with the other block number, e.g. a presence check: R(ACK) (rule 12)
                    Some(&pcb) if pcb & 0xF6 == 0xB2 => {
                        resp[0] = 0xA2 | bn;
                        1
                    }
                    // PPS: accept (106 kbps only, so nothing changes)
                    Some(&pcb) if pcb & 0xF0 == 0xD0 => {
                        resp[0] = pcb;
                        1
                    }
                    _ => 0,
                };
                if len > 0 {
                    last[..len].copy_from_slice(&resp[..len]);
                    last_len = len;
                    let ok = chip.ce_send(&resp[..len]).await.is_ok();
                    trace::ce(if ok { trace::ce_dir::TX } else { trace::ce_dir::ERROR }, chip.ce_state().await, &resp[..len]);
                }
            }
        }
        embassy_futures::yield_now().await;
    }
}
