//! PC/SC view of a card: ATR, APDU exchange, and the Part 3 pseudo-APDUs (CLA FF) the reader answers itself.

use super::isodep;
use super::{Card, Kind};
use crate::st25r300::St25r300;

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
