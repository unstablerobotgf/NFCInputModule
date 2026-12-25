//! RF: field on/off, NFC-A 106 kbit/s poller settings, transceive, short frames and the anticollision cascade.

use super::init::Cfg;
use super::*;

const POLL_COMMON: &[Cfg] = &[
    (false, 0x0A, 0xF0, 0x00), (false, 0x0F, 0xFF, 0x2D), (false, 0x10, 0x40, 0x00),
    (false, 0x0C, 0x80, 0x00), (false, 0x0C, 0x40, 0x40), (false, 0x15, 0x0F, 0x00),
    (false, 0x15, 0x10, 0x10), (false, 0x50, 0xF0, 0x00), (false, 0x21, 0xFF, 0xFF),
    (false, 0x4F, 0xF0, 0xF0), (false, 0x4F, 0x0F, 0x0F), (false, 0x16, 0x01, 0x01),
];
const NFCA_TX_106: &[Cfg] = &[
    (false, 0x4D, 0x10, 0x00), // tx common
    (false, 0x4E, 0xFF, 0x33), (false, 0x15, 0x10, 0x00), (false, 0x04, 0xF0, 0xF0),
    (false, 0x04, 0x06, 0x06), (false, 0x51, 0x0F, 0x00),
];
const NFCA_RX_106: &[Cfg] = &[
    (false, 0x0A, 0xF0, 0x20), (false, 0x09, 0x03, 0x03), (false, 0x0D, 0x7C, 0x68),
    (false, 0x0E, 0xFF, 0xF8), (false, 0x0F, 0xFF, 0x2E), (false, 0x10, 0x3F, 0x0F),
    (false, 0x11, 0xFF, 0x88), (false, 0x12, 0xFF, 0x32), (false, 0x13, 0xFF, 0x20),
    (false, 0x0C, 0x40, 0x00), (false, 0x1F, 0xC0, 0x00), (false, 0x21, 0xFF, 0x1C),
];
const NFCA_ANTICOL: &[Cfg] = &[(false, 0x11, 0xF0, 0x70)];

impl St25r300 {
    /// Collision-avoidance field on, then tx_en|rx_en, then guard time (NFC-A GT 5 ms).
    pub async fn field_on(&mut self) -> Result<(), Error> {
        self.ce_stop().await?;
        self.wu_stop().await?;
        self.osc_on().await?; // power_down leaves it off
        self.modify(reg::OPERATION, op::VDDDR_EN, op::VDDDR_EN).await;
        Timer::after_micros(20).await;
        self.enable_irq(irq::DCT).await;
        self.command(cmd::FIELD_ON).await;
        let r = self.wait_irq(irq::DCT, Duration::from_millis(5)).await;
        self.disable_irq(irq::DCT).await;
        r?;
        if self.read_reg(reg::OPERATION).await & op::TX_EN == 0 {
            return Err(Error::ExternalField);
        }
        self.modify(reg::OPERATION, op::TX_EN | op::RX_EN, op::TX_EN | op::RX_EN).await;
        crate::diag::trace::field(true);
        Timer::after_millis(5).await;
        Ok(())
    }

    pub async fn field_off(&mut self) {
        self.modify(reg::OPERATION, op::TX_EN | op::RX_EN | op::VDDDR_EN, 0).await;
        crate::diag::trace::field(false);
    }

    pub async fn field_is_on(&mut self) -> bool {
        self.read_reg(reg::OPERATION).await & op::TX_EN != 0
    }

    /// NFC-A poller at 106 kbit/s both ways.
    pub async fn nfca_mode(&mut self) {
        self.write_reg(reg::PROTOCOL, 0x01).await;
        self.apply(POLL_COMMON).await;
        self.apply(NFCA_TX_106).await;
        self.apply(NFCA_RX_106).await;
    }

    /// Send `tx_bits` bits of `tx` (7 for a short frame) and collect the reply into `rx`.
    /// `crc`: append CRC_A on TX and check it on RX. Short frames and anticollision use false.
    pub async fn transceive(&mut self, tx: &[u8], tx_bits: u16, parity: bool, crc: bool, rx: &mut [u8]) -> Result<usize, Error> {
        // NRT 64 * 64/fc = 302 us, generous for the NFC-A FDT of 1172/fc.
        self.transceive_fwt(tx, tx_bits, parity, crc, rx, 64 * 64).await
    }

    /// transceive with the no-response time set to `fwt_fc` carrier cycles (ISO-DEP FWT).
    /// With `crc`, the 2 CRC bytes stay at the end of `rx` and are counted in the length.
    pub async fn transceive_fwt(&mut self, tx: &[u8], tx_bits: u16, parity: bool, crc: bool, rx: &mut [u8], fwt_fc: u32) -> Result<usize, Error> {
        // Injected faults (diagnostics): a bad CRC is sent from software with the chip's TX CRC off.
        let plan = crate::diag::fault::plan_tx(tx.len(), tx_bits, crc);
        let mut faulty = [0u8; 256];
        let (tx, tx_bits, tx_crc) = if plan.flip.is_some() || plan.bad_crc {
            let n = tx.len();
            faulty[..n].copy_from_slice(tx);
            if let Some((byte, bit)) = plan.flip {
                faulty[byte] ^= 1 << bit;
                crate::diag::trace::fault(1, byte as u8, bit);
            }
            if plan.bad_crc {
                let c = crate::diag::fault::crc_a(&faulty[..n]);
                faulty[n] = !c[0];
                faulty[n + 1] = !c[1];
                crate::diag::trace::fault(2, 0, 0);
                (&faulty[..n + 2], tx_bits + 16, false)
            } else {
                (&faulty[..n], tx_bits, crc)
            }
        } else {
            (tx, tx_bits, crc)
        };
        // MRT 848/fc (mrt_step 16/fc, 53 steps)
        self.modify(reg::MRT1, 0x30, 0x00).await;
        self.write_reg(reg::MRT2, 53).await;
        // NRT_GPT_CONF b0 nrt_step: 0 = 64/fc, 1 = 4096/fc; NRT1:2 is the 16-bit count
        let (step, n) = if fwt_fc.div_ceil(64) <= 0xFFFF { (0, fwt_fc.div_ceil(64)) } else { (1, fwt_fc.div_ceil(4096).min(0xFFFF)) };
        self.modify(reg::NRT_GPT_CONF, 0x03, step).await;
        self.write_regs(reg::NRT1, &(n as u16).to_be_bytes()).await;

        self.command(cmd::STOP).await;
        self.command(cmd::CLEAR_RX_GAIN).await;
        // PROTOCOL_TX1: b7 a_nfc_f0 off, b6 a_tx_par, b5 tx_crc
        let tx1 = if parity { 0x40 } else { 0 } | if tx_crc { 0x20 } else { 0 };
        self.modify(reg::PROTOCOL_TX1, 0xE0, tx1).await;
        // PROTOCOL_RX1: b3 a_rx_par on, b2 rx_crc
        self.modify(reg::PROTOCOL_RX1, 0x0C, 0x08 | if crc { 0x04 } else { 0 }).await;
        self.modify(reg::RX_DIG, 0x80, 0x80).await; // agc_en

        self.clear_irqs().await;
        self.seen = 0;
        let want = irq::WL | irq::TXE | irq::RXS | irq::RXE | irq::RX_ERR | irq::COL | irq::NRE | irq::RXE_CEA;
        self.enable_irq(want).await;

        // TX_FRAME1:2 hold the total bit count as one 16-bit value (bytes << 3 | bits).
        self.write_regs(reg::TX_FRAME1, &tx_bits.to_be_bytes()).await;
        self.fifo_load(tx).await;
        crate::diag::trace::pcd_tx(tx, tx_bits, parity, tx_crc);
        if plan.delay_us != 0 {
            crate::diag::trace::fault(3, 0, 0);
            Timer::after_micros(u64::from(plan.delay_us)).await;
        }
        self.command(cmd::TRANSMIT).await;

        // ~10.6 us per bit at 106k incl. parity; the MCU deadlines back up the chip's own NRT
        let tx_time = Duration::from_micros(5000 + u64::from(tx_bits) * 11);
        let rx_time = Duration::from_micros(20_000 + u64::from(fwt_fc) * 1_000_000 / FC_HZ + rx.len() as u64 * 85);
        let res = self.finish_rx(rx, tx_time, rx_time).await;
        self.disable_irq(want).await;
        crate::diag::trace::picc_rx(&res, rx);
        if res.is_ok() && crate::diag::fault::drop_rx() {
            crate::diag::trace::fault(4, 0, 0);
            return Err(Error::NoResponse);
        }
        res
    }

    async fn finish_rx(&mut self, rx: &mut [u8], tx_time: Duration, rx_time: Duration) -> Result<usize, Error> {
        self.wait_irq(irq::TXE, tx_time).await?;
        let hit = self.wait_irq(irq::RXE | irq::NRE | irq::RX_ERR | irq::COL, rx_time).await?;
        if hit & irq::NRE != 0 {
            return Err(Error::NoResponse);
        }
        if hit & irq::COL != 0 {
            let c = self.read_reg(reg::COLLISION).await;
            return Err(Error::Collision { byte: c >> 4, bit: (c >> 1) & 7 });
        }
        if hit & irq::RX_ERR != 0 {
            return Err(Error::Rx(self.read_reg(reg::STATUS_STATIC3).await));
        }
        let mut st = [0u8; 2];
        self.read_regs(reg::FIFO_STATUS1, &mut st).await;
        let n = usize::from(st[0]) | (usize::from(st[1] >> 6) & 1) << 8;
        if n > rx.len() {
            return Err(Error::BufferTooSmall);
        }
        self.fifo_read(&mut rx[..n]).await;
        Ok(n)
    }

    /// REQA (0x26) or WUPA (0x52) as a 7-bit short frame; returns ATQA.
    pub async fn short_frame(&mut self, c: u8) -> Result<[u8; 2], Error> {
        self.modify(reg::PROTOCOL_RX1, 0x01, 0x01).await; // antcl
        let mut buf = [0u8; 4];
        let r = self.transceive(&[c], 7, false, false, &mut buf).await;
        self.modify(reg::PROTOCOL_RX1, 0x01, 0x00).await;
        match r? {
            2 => Ok([buf[0], buf[1]]),
            _ => Err(Error::Rx(0)),
        }
    }

    /// Single-card cascade: ANTICOLLISION + SELECT per level, no collision resolution yet.
    /// Returns UID length and the final SAK.
    pub async fn select_single(&mut self, uid: &mut [u8; 10]) -> Result<(usize, u8), Error> {
        let mut len = 0;
        for sel in [0x93u8, 0x95, 0x97] {
            self.modify(reg::PROTOCOL_RX1, 0x01, 0x01).await;
            self.apply(NFCA_ANTICOL).await;
            let mut r = [0u8; 8];
            let n = self.transceive(&[sel, 0x20], 16, true, false, &mut r).await;
            self.modify(reg::PROTOCOL_RX1, 0x01, 0x00).await;
            self.modify(0x11, 0xF0, 0x80).await; // CORR4 coll_lvl back to the RX 106 value (0x88)
            if n? != 5 || r[0] ^ r[1] ^ r[2] ^ r[3] != r[4] {
                return Err(Error::Rx(0));
            }
            let sel_frame = [sel, 0x70, r[0], r[1], r[2], r[3], r[4]];
            let mut sak = [0u8; 4];
            let n = self.transceive(&sel_frame, 7 * 8, true, true, &mut sak).await?;
            if n == 0 {
                return Err(Error::Rx(0));
            }
            if r[0] == 0x88 {
                // cascade tag: 3 UID bytes here, more to come
                uid[len..len + 3].copy_from_slice(&r[1..4]);
                len += 3;
            } else {
                uid[len..len + 4].copy_from_slice(&r[0..4]);
                return Ok((len + 4, sak[0]));
            }
            if sak[0] & 0x04 == 0 {
                return Ok((len, sak[0]));
            }
        }
        Err(Error::Rx(0))
    }
}
