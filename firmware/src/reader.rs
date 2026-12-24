//! Card reader core behind CCID: polls for one NFC-A card, keeps it activated, builds its PC/SC ATR
//! and runs APDUs, answering PC/SC Part 3 pseudo-APDUs (CLA FF) itself.

use core::sync::atomic::{AtomicBool, Ordering};

use defmt::info;
use embassy_sync::blocking_mutex::raw::ThreadModeRawMutex;
use embassy_sync::mutex::Mutex;
use embassy_sync::signal::Signal;
use embassy_time::Timer;

use crate::isodep::{self, IsoDep};
use crate::nfc::NFC;
use crate::st25r300::{Error, St25r300};

/// Auto-poll for CCID. Off hands the reader to the console's manual commands.
pub static POLLING: AtomicBool = AtomicBool::new(true);
/// Card arrived (true) or left (false); the CCID interrupt endpoint reports it to the host.
pub static SLOT_CHANGED: Signal<ThreadModeRawMutex, bool> = Signal::new();
/// The active card. Lock order is always CARD, then NFC.
pub static CARD: Mutex<ThreadModeRawMutex, Option<Card>> = Mutex::new(None);

pub enum Kind {
    Iso4(IsoDep),
    /// No ISO-DEP (MIFARE Ultralight/NTAG/Classic): only pseudo-APDUs work.
    Storage,
}

pub struct Card {
    pub uid: [u8; 10],
    pub uid_len: usize,
    pub sak: u8,
    pub kind: Kind,
    /// Host has powered it (IccPowerOn) and not yet powered it off.
    pub powered: bool,
    /// Commands have run since activation, so a fresh IccPowerOn must reset the card.
    pub dirty: bool,
}

impl Card {
    pub fn uid(&self) -> &[u8] {
        &self.uid[..self.uid_len]
    }
}

pub enum XfrError {
    /// Card stopped answering or broke the protocol; the host sees ICC_MUTE.
    Mute,
}

// PC/SC Part 3 storage-card ATR: RID A0 00 00 03 06, standard byte SS, card name NN NN.
const SS_ISO14443A_3: u8 = 0x03;

/// PC/SC card name for a storage card, from SAK (ISO 14443-3 only).
fn card_name(sak: u8) -> [u8; 2] {
    match sak {
        0x08 => [0x00, 0x01], // MIFARE Classic 1K
        0x18 => [0x00, 0x02], // MIFARE Classic 4K
        0x09 => [0x00, 0x26], // MIFARE Mini
        0x00 => [0x00, 0x03], // MIFARE Ultralight family (NTAG reports the same SAK)
        _ => [0x00, 0x00],
    }
}

/// PC/SC ATR for the card; returns its length in `out`.
pub fn atr(card: &Card, out: &mut [u8; 33]) -> usize {
    let n = match &card.kind {
        Kind::Iso4(d) => {
            // 3B 8n 80 01 + ATS historical bytes + TCK
            let h = &d.historical()[..d.historical().len().min(15)];
            out[..4].copy_from_slice(&[0x3B, 0x80 | h.len() as u8, 0x80, 0x01]);
            out[4..4 + h.len()].copy_from_slice(h);
            4 + h.len()
        }
        Kind::Storage => {
            let nn = card_name(card.sak);
            let a = [0x3B, 0x8F, 0x80, 0x01, 0x80, 0x4F, 0x0C, 0xA0, 0x00, 0x00, 0x03, 0x06, SS_ISO14443A_3, nn[0], nn[1], 0, 0, 0, 0];
            out[..a.len()].copy_from_slice(&a);
            a.len()
        }
    };
    // TCK: XOR of T0 through the last historical byte
    out[n] = out[1..n].iter().fold(0, |x, b| x ^ b);
    n + 1
}

/// WUPA (twice: a card left in READY ignores one), cascade, then RATS when SAK offers ISO-DEP.
async fn activate(chip: &mut St25r300) -> Option<Card> {
    match chip.short_frame(0x52).await {
        Err(Error::NoResponse) => chip.short_frame(0x52).await.ok()?,
        r => r.ok()?,
    };
    let mut uid = [0u8; 10];
    let (uid_len, sak) = chip.select_single(&mut uid).await.ok()?;
    let kind = if sak & 0x20 != 0 { Kind::Iso4(IsoDep::activate(chip).await.ok()?) } else { Kind::Storage };
    Some(Card { uid, uid_len, sak, kind, powered: false, dirty: false })
}

/// Field cycle (resets the card to IDLE) then activate again; the card must keep its UID.
pub async fn reset(chip: &mut St25r300, card: &mut Card) -> bool {
    chip.field_off().await;
    Timer::after_millis(10).await;
    if chip.field_on().await.is_err() {
        return false;
    }
    chip.nfca_mode().await;
    match activate(chip).await {
        Some(c) if c.uid() == card.uid() => {
            *card = c;
            true
        }
        _ => false,
    }
}

/// Is the activated card still in the field? Storage cards are re-selected, which also
/// recovers them after a failed READ dropped them to IDLE.
async fn present(chip: &mut St25r300, card: &mut Card) -> bool {
    match &mut card.kind {
        Kind::Iso4(d) => d.present(chip).await,
        Kind::Storage => {
            // HLTA gets no answer by design; then WUPA wakes it from HALT.
            let _ = chip.transceive(&[0x50, 0x00], 16, true, true, &mut [0u8; 4]).await;
            let mut uid = [0u8; 10];
            let ok = match chip.short_frame(0x52).await {
                Ok(_) => matches!(chip.select_single(&mut uid).await, Ok((n, _)) if uid[..n] == *card.uid()),
                Err(_) => false,
            };
            ok
        }
    }
}

/// Owns the RF while POLLING is on: finds a card, then checks it is still there.
pub async fn poll_loop() -> ! {
    let mut was_present = false;
    loop {
        Timer::after_millis(250).await;
        let mut card = CARD.lock().await;
        if !POLLING.load(Ordering::Relaxed) {
            if card.take().is_some() {
                was_present = false;
                SLOT_CHANGED.signal(false);
            }
            continue;
        }
        let mut nfc = NFC.lock().await;
        let Some(chip) = nfc.as_mut() else { continue };
        let is_present = match card.as_mut() {
            // two misses in a row before declaring it gone: a lost frame must not end the host's session
            Some(c) => present(chip, c).await || present(chip, c).await,
            None => {
                if !chip.field_is_on().await {
                    if chip.field_on().await.is_err() {
                        continue; // another reader's field is up; try again next round
                    }
                    chip.nfca_mode().await;
                }
                *card = activate(chip).await;
                card.is_some()
            }
        };
        if !is_present {
            *card = None;
            if !crate::antenna::holding_field() {
                chip.field_off().await;
            }
        }
        if is_present != was_present {
            was_present = is_present;
            match card.as_ref() {
                Some(c) => {
                    info!("card in: SAK {=u8:#x} UID {=[u8]:x}", c.sak, c.uid());
                    crate::trace::card(true, c.sak, c.uid());
                }
                None => {
                    info!("card out");
                    crate::trace::card(false, 0, &[]);
                }
            }
            SLOT_CHANGED.signal(is_present);
        }
    }
}

/// Status words used by the pseudo-APDUs.
mod sw {
    pub const OK: [u8; 2] = [0x90, 0x00];
    pub const WRONG_P1P2: [u8; 2] = [0x6B, 0x00];
    pub const INS_NOT_SUPPORTED: [u8; 2] = [0x6D, 0x00];
    pub const CLA_NOT_SUPPORTED: [u8; 2] = [0x6E, 0x00];
    pub const FUNC_NOT_SUPPORTED: [u8; 2] = [0x6A, 0x81];
    pub const CMD_INCOMPATIBLE: [u8; 2] = [0x69, 0x81];
}

/// Run one APDU; the response (data + SW1 SW2) goes into `resp`.
pub async fn xfr(chip: &mut St25r300, card: &mut Card, apdu: &[u8], resp: &mut [u8]) -> Result<usize, XfrError> {
    card.dirty = true;
    if apdu.len() >= 4 && apdu[0] == 0xFF {
        return Ok(pseudo(chip, card, apdu, resp).await);
    }
    match &mut card.kind {
        Kind::Iso4(d) => match d.exchange(chip, apdu, resp).await {
            Ok(n) => Ok(n),
            Err(isodep::Error::Overflow) => Err(XfrError::Mute),
            Err(_) => Err(XfrError::Mute),
        },
        Kind::Storage => Ok(put(resp, &[], sw::CLA_NOT_SUPPORTED)),
    }
}

fn put(resp: &mut [u8], data: &[u8], sw: [u8; 2]) -> usize {
    resp[..data.len()].copy_from_slice(data);
    resp[data.len()..data.len() + 2].copy_from_slice(&sw);
    data.len() + 2
}

/// PC/SC Part 3 reader commands: GET DATA (FF CA) and READ BINARY (FF B0) for storage cards.
async fn pseudo(chip: &mut St25r300, card: &mut Card, apdu: &[u8], resp: &mut [u8]) -> usize {
    let (ins, p1, p2) = (apdu[1], apdu[2], apdu[3]);
    // Case 2 short APDU: Le is the 5th byte, 00 meaning "all".
    let le = apdu.get(4).map(|&l| if l == 0 { 256 } else { usize::from(l) }).unwrap_or(256);
    match (ins, p1, p2) {
        (0xCA, 0x00, 0x00) => {
            let uid = &card.uid[..card.uid_len];
            if le < uid.len() { put(resp, &[], [0x6C, uid.len() as u8]) } else { put(resp, uid, sw::OK) }
        }
        (0xCA, 0x01, 0x00) => match &card.kind {
            Kind::Iso4(d) => {
                let mut h = [0u8; 32];
                let hist = d.historical();
                h[..hist.len()].copy_from_slice(hist);
                put(resp, &h[..hist.len()], sw::OK)
            }
            Kind::Storage => put(resp, &[], sw::FUNC_NOT_SUPPORTED),
        },
        (0xCA, _, _) => put(resp, &[], sw::WRONG_P1P2),
        (0xB0, 0x00, page) if matches!(card.kind, Kind::Storage) => {
            // Type 2 READ: 16 bytes (4 pages) starting at `page`, plus CRC.
            let mut rx = [0u8; 18];
            match chip.transceive(&[0x30, page], 16, true, true, &mut rx).await {
                Ok(18) => put(resp, &rx[..le.min(16)], sw::OK),
                _ => put(resp, &[], sw::CMD_INCOMPATIBLE),
            }
        }
        (0xB0, _, _) => put(resp, &[], if matches!(card.kind, Kind::Storage) { sw::WRONG_P1P2 } else { sw::FUNC_NOT_SUPPORTED }),
        _ => put(resp, &[], sw::INS_NOT_SUPPORTED),
    }
}
