//! Card emulation: the module answers another reader as an ISO-DEP card holding one NDEF record, text
//! or a link (NFC Forum Type 4 Tag). The chip does anticollision and RATS; this task does blocks and APDUs.

use core::cell::RefCell;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

use embassy_sync::blocking_mutex::{raw::CriticalSectionRawMutex, Mutex};
use embassy_time::{Duration, Timer};

use super::NFC;
use crate::diag::trace;
use crate::st25r300::{ce_state, CeConfig};

/// Emulate a card instead of reading cards (auto-poll steps aside while this is on).
pub static ENABLED: AtomicBool = AtomicBool::new(false);
pub static APDUS: AtomicU32 = AtomicU32::new(0);
pub static SESSIONS: AtomicU32 = AtomicU32::new(0);

const NDEF_AID: [u8; 7] = [0xD2, 0x76, 0x00, 0x00, 0x85, 0x01, 0x01];
/// NDEF file size, as promised in the CC file.
const NDEF_FILE: usize = 128;
/// CC file: version 2.0, MLe 59, MLc 52, NDEF file E104 of up to 128 bytes, read-only.
const CC: [u8; 15] = [0x00, 0x0F, 0x20, 0x00, 0x3B, 0x00, 0x34, 0x04, 0x06, 0xE1, 0x04, 0x00, NDEF_FILE as u8, 0x00, 0xFF];
/// Largest record payload: the NDEF file minus NLEN (2) and a short record header (4).
pub const MAX_PAYLOAD: usize = NDEF_FILE - 6;
/// URI prefix codes (NFC Forum URI RTD), longest match first.
const URI_PREFIXES: [(u8, &str); 6] = [(2, "https://www."), (1, "http://www."), (4, "https://"), (3, "http://"), (5, "tel:"), (6, "mailto:")];

/// What the record holds.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Text = 0,
    Uri = 1,
}

/// The pretend card. RAM only: a reboot brings back the defaults.
#[derive(Clone, Copy)]
pub struct Settings {
    /// 4 or 7 bytes used.
    pub uid: [u8; 7],
    pub uid_len: u8,
    pub kind: Kind,
    /// The text, or the whole URI before prefix compression.
    pub body: [u8; MAX_PAYLOAD + 12],
    pub len: u8,
}

impl Settings {
    pub fn uid(&self) -> &[u8] {
        &self.uid[..usize::from(self.uid_len)]
    }

    pub fn body(&self) -> &[u8] {
        &self.body[..usize::from(self.len)]
    }

    /// Record payload: status byte + "en" + text, or prefix code + rest of the URI.
    fn payload(&self, out: &mut [u8; MAX_PAYLOAD]) -> Option<usize> {
        let b = self.body();
        let (head, rest): (&[u8], &[u8]) = match self.kind {
            Kind::Text => (&[0x02, b'e', b'n'], b),
            Kind::Uri => {
                let s = core::str::from_utf8(b).ok()?;
                match URI_PREFIXES.iter().find(|(_, p)| s.starts_with(p)) {
                    Some((code, p)) => (core::slice::from_ref(code), &b[p.len()..]),
                    None => (&[0], b),
                }
            }
        };
        let n = head.len() + rest.len();
        if n > MAX_PAYLOAD {
            return None;
        }
        out[..head.len()].copy_from_slice(head);
        out[head.len()..n].copy_from_slice(rest);
        Some(n)
    }

    /// Builds settings, or says what is wrong with them.
    pub fn new(uid: &[u8], kind: Kind, body: &[u8]) -> Result<Self, &'static str> {
        if !matches!(uid.len(), 4 | 7) {
            return Err("UID must be 4 or 7 bytes");
        }
        if uid[0] == 0x88 {
            return Err("UID can't start with 88 (the cascade tag)");
        }
        if core::str::from_utf8(body).is_err() {
            return Err("text must be UTF-8");
        }
        if body.len() > MAX_PAYLOAD + 12 {
            return Err("too long");
        }
        let mut s = Self { uid: [0; 7], uid_len: uid.len() as u8, kind, body: [0; MAX_PAYLOAD + 12], len: body.len() as u8 };
        s.uid[..uid.len()].copy_from_slice(uid);
        s.body[..body.len()].copy_from_slice(body);
        s.payload(&mut [0; MAX_PAYLOAD]).ok_or(match kind {
            Kind::Text => "text too long (119 bytes at most)",
            Kind::Uri => "link too long (121 bytes after its http(s)://(www.) prefix)",
        })?;
        Ok(s)
    }

    const fn default() -> Self {
        let t = b"Hello from the NFC Input Module";
        let mut body = [0u8; MAX_PAYLOAD + 12];
        let mut i = 0;
        while i < t.len() {
            body[i] = t[i];
            i += 1;
        }
        Self { uid: [0x08, 0x4E, 0x46, 0x43, 0, 0, 0], uid_len: 4, kind: Kind::Text, body, len: t.len() as u8 }
    }
}

static SETTINGS: Mutex<CriticalSectionRawMutex, RefCell<Settings>> = Mutex::new(RefCell::new(Settings::default()));
/// Bumped on every change; the task restarts CE so readers see the new card.
static GENERATION: AtomicU32 = AtomicU32::new(0);

pub fn settings() -> Settings {
    SETTINGS.lock(|s| *s.borrow())
}

pub fn set(s: Settings) {
    SETTINGS.lock(|c| *c.borrow_mut() = s);
    GENERATION.fetch_add(1, Relaxed);
}

#[derive(Clone, Copy, PartialEq)]
enum File {
    None,
    Cc,
    Ndef,
}

struct Tag {
    app: bool,
    file: File,
    ndef: [u8; NDEF_FILE],
    ndef_len: usize,
}

impl Tag {
    fn new(s: &Settings) -> Self {
        // NLEN, then one short well-known record: D1 01 <payload len> 'T' or 'U', payload
        let mut payload = [0u8; MAX_PAYLOAD];
        let n = s.payload(&mut payload).unwrap_or(0);
        let mut ndef = [0u8; NDEF_FILE];
        ndef[..2].copy_from_slice(&((4 + n) as u16).to_be_bytes());
        ndef[2..6].copy_from_slice(&[0xD1, 0x01, n as u8, if s.kind == Kind::Text { b'T' } else { b'U' }]);
        ndef[6..6 + n].copy_from_slice(&payload[..n]);
        Self { app: false, file: File::None, ndef, ndef_len: 6 + n }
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

fn config(s: &Settings) -> CeConfig {
    let mut c = CeConfig::DEFAULT;
    c.uid = s.uid;
    c.uid_len = s.uid_len;
    c.atqa[0] = if s.uid_len == 7 { 0x44 } else { 0x04 }; // UID size bits 7:6: single or double
    c
}

#[embassy_executor::task]
pub async fn ce_task() -> ! {
    let mut card = settings();
    let mut tag = Tag::new(&card);
    let mut rx = [0u8; 64];
    let mut last = [0u8; 64];
    let mut last_len = 0usize;
    // ISO 14443-4 PICC block number: starts at 1, toggles with every I-block received.
    let mut bn = 1u8;
    let mut generation = GENERATION.load(Relaxed);
    loop {
        crate::system::watchdog::alive();
        let asleep = crate::system::power::asleep();
        if !ENABLED.load(Relaxed) || asleep {
            if let Some(chip) = NFC.lock().await.as_mut() {
                if chip.ce_active() {
                    let _ = chip.ce_stop().await; // the next field_on reports a dead oscillator
                    trace::ce(trace::ce_dir::STATE, ce_state::POWER_OFF, &[]);
                    if asleep {
                        chip.power_down().await;
                    }
                }
            }
            Timer::after_millis(100).await;
            continue;
        }
        {
            let mut nfc = NFC.lock().await;
            let Some(chip) = nfc.as_mut() else {
                drop(nfc);
                Timer::after_millis(100).await; // chip not ready yet: an uncontended lock never yields
                continue;
            };
            if !chip.ce_active() || GENERATION.load(Relaxed) != generation {
                generation = GENERATION.load(Relaxed);
                card = settings();
                tag = Tag::new(&card);
                let _ = chip.ce_stop().await; // ce_start turns the oscillator on itself
                if chip.ce_start(&config(&card)).await.is_err() {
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
                    tag = Tag::new(&card);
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
