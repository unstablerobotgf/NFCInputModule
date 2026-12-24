//! ISO 14443-4 (ISO-DEP) reader side over NFC-A: RATS/ATS, I-block exchange with chaining, S(WTX), S(DESELECT).
//! No CID or NAD is sent; error recovery (R(NAK) retransmission) is not implemented yet.

use embassy_time::Timer;

use crate::st25r300::{Error as ChipError, FC_HZ, St25r300};

/// FSDI 7 = 128-byte frames from the card; the ST25R300 FIFO is 256 bytes and RX has no water-level refill yet.
const FSDI: u8 = 7;
const FSD: usize = 128;
/// Frame waiting time for the ATS (ISO 14443-4 FWT_ACTIVATION 71680/fc) plus the 49152/fc delta.
const FWT_ACTIVATION_FC: u32 = 71_680 + 49_152;
/// Delta FWT added to every FWT from the ATS.
const DELTA_FWT_FC: u32 = 49_152;
/// FSCI 0..8 -> FSC; larger codes (512+ in the 2018 amendment) are capped at 256.
const FSC_TABLE: [usize; 9] = [16, 24, 32, 40, 48, 64, 96, 128, 256];

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Error {
    Chip(ChipError),
    /// The card's reply broke the block protocol; the text says how.
    Protocol(&'static str),
    /// Response did not fit the caller's buffer.
    Overflow,
}

impl From<ChipError> for Error {
    fn from(e: ChipError) -> Self {
        Error::Chip(e)
    }
}

pub struct IsoDep {
    pub ats: [u8; 32],
    pub ats_len: usize,
    /// Start of the historical bytes in `ats` (== ats_len when there are none).
    pub hist_off: usize,
    /// Largest frame the card accepts, PCB and CRC included.
    pub fsc: usize,
    pub fwi: u8,
    pub sfgi: u8,
    fwt_fc: u32,
    bn: u8,
}

impl IsoDep {
    /// Send RATS to a selected card (SAK bit 0x20 set) and parse its ATS. CID 0, FSDI 7.
    pub async fn activate(chip: &mut St25r300) -> Result<Self, Error> {
        let mut rx = [0u8; 34];
        let n = chip.transceive_fwt(&[0xE0, FSDI << 4], 16, true, true, &mut rx, FWT_ACTIVATION_FC).await?;
        let n = n.checked_sub(2).filter(|&n| n >= 1).ok_or(Error::Protocol("ATS too short"))?;
        let ats = &rx[..n];
        if usize::from(ats[0]) != n {
            return Err(Error::Protocol("ATS length byte TL does not match"));
        }
        // Defaults when T0 or TB is absent: FSCI 2, FWI 4, SFGI 0.
        let (mut fsci, mut fwi, mut sfgi) = (2u8, 4u8, 0u8);
        let mut hist_off = n;
        if n > 1 {
            let t0 = ats[1];
            fsci = t0 & 0x0F;
            let mut i = 2 + usize::from(t0 & 0x10 != 0); // skip TA (bit rates)
            if t0 & 0x20 != 0 {
                let tb = *ats.get(i).ok_or(Error::Protocol("ATS ends before TB"))?;
                (fwi, sfgi) = (tb >> 4, tb & 0x0F);
                i += 1;
            }
            if t0 & 0x40 != 0 {
                if i >= n {
                    return Err(Error::Protocol("ATS ends before TC"));
                }
                i += 1;
            }
            hist_off = i.min(n);
        }
        // FWI and SFGI 15 are RFU: treat as the defaults.
        if fwi == 15 {
            fwi = 4;
        }
        if sfgi == 15 {
            sfgi = 0;
        }
        let mut dep = IsoDep {
            ats: [0; 32],
            ats_len: n,
            hist_off,
            fsc: FSC_TABLE[usize::from(fsci.min(8))],
            fwi,
            sfgi,
            fwt_fc: (4096u32 << fwi) + DELTA_FWT_FC,
            bn: 0,
        };
        dep.ats[..n].copy_from_slice(ats);
        // SFGT = 4096 * 2^SFGI / fc: the card may ignore frames sent before it has passed.
        if sfgi > 0 {
            Timer::after_micros(((4096u64 << sfgi) * 1_000_000).div_ceil(FC_HZ) + 100).await;
        }
        Ok(dep)
    }

    /// ATS historical bytes (T1..Tk), which PC/SC turns into the ATR.
    pub fn historical(&self) -> &[u8] {
        &self.ats[self.hist_off..self.ats_len]
    }

    /// FWT in microseconds, for display.
    pub fn fwt_us(&self) -> u64 {
        u64::from(self.fwt_fc) * 1_000_000 / FC_HZ
    }

    /// Send one APDU (or native frame) and return the response length in `resp`.
    pub async fn exchange(&mut self, chip: &mut St25r300, apdu: &[u8], resp: &mut [u8]) -> Result<usize, Error> {
        let max_inf = self.fsc.min(FSD) - 3; // PCB + 2 CRC bytes
        let mut frame = [0u8; FSD];
        let mut rx = [0u8; FSD + 2];
        let mut sent = 0;

        // Send phase: every chained I-block must be acknowledged by R(ACK).
        let mut n = loop {
            let chunk = &apdu[sent..apdu.len().min(sent + max_inf)];
            let more = sent + chunk.len() < apdu.len();
            frame[0] = 0x02 | self.bn | if more { 0x10 } else { 0 };
            frame[1..=chunk.len()].copy_from_slice(chunk);
            let n = self.block(chip, &frame[..=chunk.len()], &mut rx).await?;
            if !more {
                break n;
            }
            if rx[0] & 0xF6 != 0xA2 || rx[0] & 1 != self.bn {
                return Err(Error::Protocol("expected R(ACK) to a chained I-block"));
            }
            self.bn ^= 1;
            sent += chunk.len();
        };

        // Receive phase: collect I-blocks, acknowledging each chained one.
        let mut got = 0;
        loop {
            let pcb = rx[0];
            if pcb & 0xE2 != 0x02 {
                return Err(Error::Protocol("expected an I-block"));
            }
            if pcb & 1 != self.bn {
                return Err(Error::Protocol("I-block has the wrong block number"));
            }
            self.bn ^= 1;
            // PCB b3 = CID follows, b2 = NAD follows; we never send them, but skip them if present.
            let hdr = 1 + usize::from(pcb & 0x08 != 0) + usize::from(pcb & 0x04 != 0);
            let inf = rx.get(hdr..n).ok_or(Error::Protocol("I-block shorter than its header"))?;
            resp.get_mut(got..got + inf.len()).ok_or(Error::Overflow)?.copy_from_slice(inf);
            got += inf.len();
            if pcb & 0x10 == 0 {
                return Ok(got);
            }
            n = self.block(chip, &[0xA2 | self.bn], &mut rx).await?;
        }
    }

    /// Presence check: R(NAK) carrying our block number; a card still in the field answers R(ACK).
    pub async fn present(&mut self, chip: &mut St25r300) -> bool {
        let mut rx = [0u8; 8];
        matches!(chip.transceive_fwt(&[0xB2 | self.bn], 8, true, true, &mut rx, self.fwt_fc).await, Ok(3) if rx[0] & 0xF6 == 0xA2)
    }

    /// S(DESELECT); the card answers with the same PCB and returns to HALT.
    pub async fn deselect(&mut self, chip: &mut St25r300) -> Result<(), Error> {
        let mut rx = [0u8; 4];
        let n = chip.transceive_fwt(&[0xC2], 8, true, true, &mut rx, self.fwt_fc).await?;
        if n == 3 && rx[0] & 0xF7 == 0xC2 { Ok(()) } else { Err(Error::Protocol("bad S(DESELECT) reply")) }
    }

    /// One block out, one block back (CRC stripped), answering S(WTX) requests along the way.
    async fn block(&mut self, chip: &mut St25r300, tx: &[u8], rx: &mut [u8]) -> Result<usize, Error> {
        let mut fwt = self.fwt_fc;
        let mut wtxm = 0u8; // nonzero: answer the last S(WTX) instead of sending `tx`
        loop {
            let w = [0xF2, wtxm];
            let t: &[u8] = if wtxm == 0 { tx } else { &w };
            let n = chip.transceive_fwt(t, (t.len() * 8) as u16, true, true, rx, fwt).await?;
            let n = n.checked_sub(2).filter(|&n| n >= 1).ok_or(Error::Protocol("empty block"))?;
            if rx[0] & 0xF7 != 0xF2 {
                return Ok(n);
            }
            // S(WTX): echo WTXM; the next wait is FWT * WTXM, capped at the FWI 14 maximum.
            let i = 1 + usize::from(rx[0] & 0x08 != 0);
            wtxm = *rx.get(i).filter(|_| i < n).ok_or(Error::Protocol("S(WTX) without WTXM"))? & 0x3F;
            if wtxm == 0 || wtxm > 59 {
                return Err(Error::Protocol("S(WTX) WTXM out of range"));
            }
            fwt = (self.fwt_fc.saturating_mul(u32::from(wtxm))).min((4096u32 << 14) + DELTA_FWT_FC);
        }
    }
}
