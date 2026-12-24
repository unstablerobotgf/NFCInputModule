//! ST25R300 driver (async, embassy). Register map and sequences from DS14655 Rev 2 and ST's
//! RFAL for ST25R300/500 (stm32duino/ST25R500; it drives the ST25R300 with the st25r500 files).
//! SPI mode 1, MSB first, BSS active low, no dummy byte on reads, auto-increment.

#![allow(dead_code)]

use defmt::{Format, debug, warn};
use embassy_stm32::exti::ExtiInput;
use embassy_stm32::gpio::Output;
use embassy_stm32::mode::Async;
use embassy_stm32::spi::Spi;
use embassy_stm32::spi::mode::Master;
use embassy_time::{Duration, Instant, Timer, with_timeout};

use crate::board::NfcPins;

pub mod reg {
    pub const OPERATION: u8 = 0x00;
    pub const GENERAL: u8 = 0x01;
    pub const REGULATOR: u8 = 0x02;
    pub const DRIVER: u8 = 0x03;
    pub const TX_MOD1: u8 = 0x04;
    pub const RX_DIG: u8 = 0x0D;
    pub const PROTOCOL: u8 = 0x14;
    pub const PROTOCOL_TX1: u8 = 0x15;
    pub const PROTOCOL_RX1: u8 = 0x17;
    pub const MRT1: u8 = 0x1F;
    pub const MRT2: u8 = 0x20;
    pub const NRT_GPT_CONF: u8 = 0x22;
    pub const NRT1: u8 = 0x23;
    pub const TX_FRAME1: u8 = 0x34;
    pub const FIFO_STATUS1: u8 = 0x36;
    pub const COLLISION: u8 = 0x38;
    pub const IRQ_MASK1: u8 = 0x39;
    pub const IRQ1: u8 = 0x3C;
    pub const IC_ID: u8 = 0x3F;
    pub const STATUS1: u8 = 0x40;
    pub const STATUS_STATIC3: u8 = 0x44;
    pub const RX_ANA2: u8 = 0x0A; // afe_gain_rw 7:4, afe_gain_td 3:0
    pub const ANA_DISPLAY1: u8 = 0x48;
    pub const ANA_DISPLAY2: u8 = 0x49;
    pub const WU_I_DELTA: u8 = 0x2B;
    pub const WU_I_CAL: u8 = 0x2C;
    pub const WU_Q_DELTA: u8 = 0x30;
    pub const WU_Q_CAL: u8 = 0x31;
    pub const WU_I_ADC: u8 = 0x2D;
    pub const WU_Q_ADC: u8 = 0x32;
    pub const CEM_A: u8 = 0x58;
    pub const LAST: u8 = 0x57;
}

pub mod op {
    // OPERATION bits
    pub const TX_EN: u8 = 1 << 6;
    pub const RX_EN: u8 = 1 << 5;
    pub const VDDDR_EN: u8 = 1 << 4;
    pub const EN: u8 = 1 << 3; // oscillator + VDD_A/VDD_D (ready mode)
}

mod spi_op {
    pub const READ: u8 = 0x80;
    pub const FIFO_LOAD: u8 = 0x5F;
    pub const FIFO_READ: u8 = 0xDF;
    pub const TEST_ACCESS: u8 = 0xFC;
}

/// Direct commands (DS14655 Table 6).
pub mod cmd {
    pub const SET_DEFAULT: u8 = 0x60;
    pub const STOP: u8 = 0x62;
    pub const CLEAR_FIFO: u8 = 0x64;
    pub const CLEAR_RX_GAIN: u8 = 0x66;
    pub const ADJUST_REGULATORS: u8 = 0x68;
    pub const TRANSMIT: u8 = 0x6A;
    pub const FIELD_ON: u8 = 0x6E;
    pub const CALIBRATE_RC: u8 = 0xEE;
    pub const CALIBRATE_WU: u8 = 0x74;
    pub const CLEAR_WU_CALIB: u8 = 0x76;
    pub const MEASURE_IQ: u8 = 0x7A;
    pub const TRIGGER_DIAG: u8 = 0xF8;
}

/// IRQ bits as one word: IRQ1 | IRQ2 << 8 | IRQ3 << 16 (same layout as the mask registers).
pub mod irq {
    pub const RX_ERR: u32 = 1 << 0;
    pub const TXE: u32 = 1 << 1;
    pub const RXS: u32 = 1 << 2;
    pub const RXE: u32 = 1 << 3;
    pub const WL: u32 = 1 << 5;
    pub const COL: u32 = 1 << 6;
    pub const RXE_CEA: u32 = 1 << 9;
    pub const NRE: u32 = 1 << 14;
    pub const OSC: u32 = 1 << 16;
    pub const DCT: u32 = 1 << 20;
    pub const ALL: u32 = 0x00FF_FFFF;
}

/// STATUS1 bits
/// TRIGGER_DIAG selectors (DS14655). Scale per LSB: I_VDD_DR 3.2 mA, VDD_D/VDD_A/AGD 5.9 mV, rest 11.7 mV.
pub mod diag {
    pub const I_VDD_DR: u8 = 0x01;
    pub const VDD_TX: u8 = 0x02;
    pub const VDD_DR: u8 = 0x03;
    pub const VDD_IO: u8 = 0x04;
    pub const VDD_D: u8 = 0x0C;
    pub const VDD_A: u8 = 0x0D;
    pub const VDD: u8 = 0x11;
    pub const AGD: u8 = 0x12;
}

/// Raw TRIGGER_DIAG result: FIFO byte count and the first 8 bytes ([selector, MSB, LSB, RFU] each).
#[derive(Clone, Copy)]
pub struct DiagRaw {
    pub n: usize,
    pub b: [u8; 8],
}
impl DiagRaw {
    /// 9-bit code, only if the FIFO held one 4-byte result echoing `sel`.
    pub fn code(&self, sel: u8) -> Option<u16> {
        (self.n == 4 && self.b[0] == sel).then(|| (u16::from(self.b[1]) << 8 | u16::from(self.b[2])) & 0x1FF)
    }
}

pub const OSC_OK: u8 = 1 << 4;
pub const AGD_OK: u8 = 1 << 5;

/// (test register?, address, mask, value), evaluated from RFAL rfal_rfst25r500_analogConfigTbl.h.
type Cfg = (bool, u8, u8, u8);
const CHIP_INIT: &[Cfg] = &[
    (false, 0x01, 0x0C, 0x0C), (false, 0x02, 0x80, 0x00), (false, 0x03, 0x70, 0x30),
    (false, 0x04, 0x06, 0x06), (false, 0x05, 0x7F, 0x7F), (false, 0x03, 0x0F, 0x00),
    (false, 0x0A, 0x0F, 0x02), (false, 0x06, 0xFF, 0xF0), (false, 0x08, 0xFF, 0x03),
    (false, 0x09, 0xF0, 0x70), (false, 0x1D, 0xF0, 0xC0), (false, 0x57, 0xFF, 0x89),
    (false, 0x28, 0x08, 0x08), (false, 0x28, 0x03, 0x03),
    (true, 0x13, 0x40, 0x40), (true, 0x0E, 0x3F, 0x3F), (true, 0x14, 0x04, 0x04),
];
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

/// Carrier frequency; ISO 14443 timings are given in carrier cycles (1/fc).
pub const FC_HZ: u64 = 13_560_000;

#[derive(Debug, Format, Clone, Copy, PartialEq)]
pub enum Error {
    /// IC_ID did not match the ST25R300 type code (value read is included).
    WrongId(u8),
    /// I_osc never came, or STATUS1 lacks osc_ok/agd_ok afterwards (STATUS1 included).
    /// agd_ok missing on rev0 means the AGD rework is not done.
    OscNotReady(u8),
    Timeout,
    /// Field-on collision avoidance found an external field.
    ExternalField,
    NoResponse,
    Collision { byte: u8, bit: u8 },
    /// RX error; STATUS_STATIC3 (s_crc b7, s_par b6, s_hfe b5, s_sfe b4).
    Rx(u8),
    BufferTooSmall,
}

#[derive(Debug, Format, Clone, Copy)]
pub struct InitInfo {
    pub ic_id: u8,
    pub status1: u8,
    /// Adjust Regulators result (ANA_DISPLAY1.regc); 0x7F = 6.00 V, 0x32 = 2.39 V.
    pub regc: u8,
}

pub struct St25r300 {
    spi: Spi<'static, Async, Master>,
    nss: Output<'static>,
    rst: Output<'static>,
    irq_pin: ExtiInput<'static, Async>,
    pending: u32,
    mask: u32, // shadow of IRQ_MASK1..3, 1 = masked
    /// Every IRQ collected since the last transceive started, for diagnosing failures.
    pub seen: u32,
}

impl St25r300 {
    pub fn new(p: NfcPins) -> Self {
        Self { spi: p.spi, nss: p.nss, rst: p.rst, irq_pin: p.irq, pending: 0, mask: irq::ALL, seen: 0 }
    }

    // ---- SPI primitives ---------------------------------------------------------------

    async fn frame(&mut self, head: &[u8], tx: &[u8], rx: &mut [u8]) {
        self.nss.set_low();
        let _ = self.spi.write(head).await;
        if !tx.is_empty() {
            let _ = self.spi.write(tx).await;
        }
        if !rx.is_empty() {
            let _ = self.spi.read(rx).await;
        }
        self.nss.set_high();
    }

    pub async fn write_regs(&mut self, addr: u8, data: &[u8]) {
        self.frame(&[addr & 0x7F], data, &mut []).await
    }
    pub async fn write_reg(&mut self, addr: u8, v: u8) {
        self.write_regs(addr, &[v]).await
    }
    pub async fn read_regs(&mut self, addr: u8, buf: &mut [u8]) {
        self.frame(&[spi_op::READ | addr], &[], buf).await
    }
    pub async fn read_reg(&mut self, addr: u8) -> u8 {
        let mut b = [0];
        self.read_regs(addr, &mut b).await;
        b[0]
    }
    pub async fn modify(&mut self, addr: u8, mask: u8, val: u8) {
        let old = self.read_reg(addr).await;
        self.write_reg(addr, (old & !mask) | (val & mask)).await
    }
    pub async fn command(&mut self, c: u8) {
        self.frame(&[c], &[], &mut []).await
    }
    async fn fifo_load(&mut self, data: &[u8]) {
        self.frame(&[spi_op::FIFO_LOAD], data, &mut []).await
    }
    async fn fifo_read(&mut self, buf: &mut [u8]) {
        self.frame(&[spi_op::FIFO_READ], &[], buf).await
    }
    /// Test registers: 0xFC, then address (| 0x80 to read), in one BSS frame.
    async fn test_write(&mut self, addr: u8, v: u8) {
        self.frame(&[spi_op::TEST_ACCESS, addr & 0x7F], &[v], &mut []).await
    }
    async fn test_read(&mut self, addr: u8) -> u8 {
        let mut b = [0];
        self.frame(&[spi_op::TEST_ACCESS, addr | 0x80], &[], &mut b).await;
        b[0]
    }
    async fn apply(&mut self, table: &[Cfg]) {
        for &(test, addr, mask, val) in table {
            if test {
                let old = self.test_read(addr).await;
                self.test_write(addr, (old & !mask) | (val & mask)).await;
            } else {
                self.modify(addr, mask, val).await;
            }
        }
    }

    // ---- IRQ handling (level pin, status cleared on read) ------------------------------

    async fn collect_irqs(&mut self) {
        let mut b = [0u8; 3];
        self.read_regs(reg::IRQ1, &mut b).await;
        let v = u32::from(b[0]) | u32::from(b[1]) << 8 | u32::from(b[2]) << 16;
        self.pending |= v;
        self.seen |= v;
    }

    /// Direct command with DCT handshake (RFAL st25r500ExecuteCommandAndGetResult).
    async fn exec(&mut self, c: u8, timeout: Duration) -> Result<(), Error> {
        self.collect_irqs().await;
        self.pending &= !irq::DCT;
        self.enable_irq(irq::DCT).await;
        self.command(c).await;
        let r = self.wait_irq(irq::DCT, timeout).await;
        self.disable_irq(irq::DCT).await;
        r.map(|_| ())
    }

    /// One diagnostic ADC measurement (RFAL st25r500DiagMeasure). Needs `en`; borrows rx_en and CEM_A.
    pub async fn diag_measure(&mut self, sel: u8) -> Result<DiagRaw, Error> {
        let op = self.read_reg(reg::OPERATION).await;
        if op & op::EN == 0 {
            return Err(Error::OscNotReady(self.read_reg(reg::STATUS1).await));
        }
        let mut cem = [0u8; 2];
        self.read_regs(reg::CEM_A, &mut cem).await;
        if op & op::RX_EN == 0 {
            self.write_reg(reg::OPERATION, op | op::RX_EN).await;
        }
        self.command(cmd::CLEAR_FIFO).await;
        self.write_regs(reg::CEM_A, &[sel, 0]).await;
        let r = self.exec(cmd::TRIGGER_DIAG, Duration::from_millis(5)).await;
        let mut st = [0u8; 2];
        self.read_regs(reg::FIFO_STATUS1, &mut st).await;
        let n = usize::from(st[0]) | (usize::from(st[1] >> 6) & 1) << 8;
        let mut res = [0u8; 8];
        self.fifo_read(&mut res[..n.clamp(4, 8)]).await;
        self.command(cmd::CLEAR_FIFO).await;
        if op & op::RX_EN == 0 {
            self.write_reg(reg::OPERATION, op).await;
        }
        self.write_regs(reg::CEM_A, &cem).await;
        r.map(|()| DiagRaw { n, b: res })
    }

    /// Several diag measurements in one trigger (`sels` up to 51); returns FIFO byte count, fills `out`.
    pub async fn diag_list(&mut self, sels: &[u8], out: &mut [u8]) -> Result<usize, Error> {
        let op = self.read_reg(reg::OPERATION).await;
        if op & op::RX_EN == 0 {
            self.write_reg(reg::OPERATION, op | op::RX_EN).await;
        }
        self.command(cmd::CLEAR_FIFO).await;
        let mut cem = [0u8; 52];
        cem[..sels.len()].copy_from_slice(sels);
        self.write_regs(reg::CEM_A, &cem).await;
        let r = self.exec(cmd::TRIGGER_DIAG, Duration::from_millis(20)).await;
        let mut st = [0u8; 2];
        self.read_regs(reg::FIFO_STATUS1, &mut st).await;
        let n = usize::from(st[0]) | (usize::from(st[1] >> 6) & 1) << 8;
        let k = n.min(out.len());
        self.fifo_read(&mut out[..k]).await;
        self.command(cmd::CLEAR_FIFO).await;
        if op & op::RX_EN == 0 {
            self.write_reg(reg::OPERATION, op).await;
        }
        r.map(|()| n)
    }

    /// Signed I/Q from Calibrate WU (RFAL st25r500MeasureIQCalib, test reg 02h zeroed). Field must be on.
    pub async fn measure_iq(&mut self) -> Result<(i16, i16), Error> {
        let t = self.test_read(0x02).await;
        self.test_write(0x02, 0).await;
        let r = self.exec(cmd::CALIBRATE_WU, Duration::from_millis(5)).await;
        self.test_write(0x02, t).await;
        r?;
        let mut r = [0u8; 2];
        self.read_regs(reg::WU_I_DELTA, &mut r).await; // 0x2B delta (cal8 in b7), 0x2C cal
        let i = u16::from(r[0] >> 7) << 8 | u16::from(r[1]);
        self.read_regs(reg::WU_Q_DELTA, &mut r).await;
        let q = u16::from(r[0] >> 7) << 8 | u16::from(r[1]);
        Ok((0x100 - i as i16, 0x100 - q as i16))
    }

    /// Clear WU calibration, then Measure I/Q: signed 8-bit i_adc/q_adc (RFAL st25r500MeasureIQ).
    pub async fn measure_iq_adc(&mut self) -> Result<(i8, i8), Error> {
        self.command(cmd::CLEAR_WU_CALIB).await;
        self.exec(cmd::MEASURE_IQ, Duration::from_millis(5)).await?;
        let i = self.read_reg(reg::WU_I_ADC).await as i8;
        let q = self.read_reg(reg::WU_Q_ADC).await as i8;
        Ok((i, q))
    }

    /// Adjust Regulators with the field on; returns ANA_DISPLAY1 (i_lim b7, regc 6:0).
    pub async fn adjust_regulators(&mut self) -> Result<u8, Error> {
        self.exec(cmd::ADJUST_REGULATORS, Duration::from_millis(4)).await?;
        Ok(self.read_reg(reg::ANA_DISPLAY1).await)
    }

    pub async fn test_reg(&mut self, addr: u8) -> u8 {
        self.test_read(addr).await
    }
    pub async fn set_test_reg(&mut self, addr: u8, v: u8) {
        self.test_write(addr, v).await
    }

    async fn write_mask(&mut self) {
        let m = self.mask.to_le_bytes();
        self.write_regs(reg::IRQ_MASK1, &m[..3]).await
    }
    pub async fn enable_irq(&mut self, bits: u32) {
        self.mask &= !bits;
        self.write_mask().await
    }
    pub async fn disable_irq(&mut self, bits: u32) {
        self.mask |= bits;
        self.write_mask().await
    }
    async fn clear_irqs(&mut self) {
        self.collect_irqs().await;
        self.pending = 0;
    }

    /// Wait until any of `bits` (which must be unmasked) is pending; returns and clears them.
    async fn wait_irq(&mut self, bits: u32, timeout: Duration) -> Result<u32, Error> {
        let deadline = Instant::now() + timeout;
        loop {
            // Checked here too: with IRQ stuck high, wait_for_high returns at once and never times out.
            if Instant::now() >= deadline {
                self.collect_irqs().await;
                let hit = self.pending & bits;
                self.pending &= !hit;
                return if hit != 0 { Ok(hit) } else { Err(Error::Timeout) };
            }
            if self.irq_pin.is_high() {
                self.collect_irqs().await;
            }
            let hit = self.pending & bits;
            if hit != 0 {
                self.pending &= !hit;
                return Ok(hit);
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if with_timeout(left, self.irq_pin.wait_for_high()).await.is_err() {
                self.collect_irqs().await; // last look, in case the edge raced the timeout
                let hit = self.pending & bits;
                self.pending &= !hit;
                return if hit != 0 { Ok(hit) } else { Err(Error::Timeout) };
            }
        }
    }

    // ---- bring-up -------------------------------------------------------------------------

    /// Reset pulse, ID check, oscillator, RC and regulator calibration (RFAL rfalInitialize order).
    pub async fn init(&mut self) -> Result<InitInfo, Error> {
        self.rst.set_high(); // RESET is active high
        Timer::after_millis(1).await;
        self.rst.set_low();
        Timer::after_millis(2).await; // tBOOT max 900 us

        self.command(cmd::SET_DEFAULT).await;
        let ic_id = self.read_reg(reg::IC_ID).await;
        if ic_id & 0xF8 != 0xB0 {
            return Err(Error::WrongId(ic_id));
        }
        // Masks reset to 0 = everything enabled; mask all before touching anything else.
        self.mask = irq::ALL;
        self.write_mask().await;
        self.clear_irqs().await;

        if self.read_reg(reg::OPERATION).await & op::EN == 0 {
            self.enable_irq(irq::OSC).await;
            self.modify(reg::OPERATION, op::EN, op::EN).await;
            let r = self.wait_irq(irq::OSC, Duration::from_millis(5)).await;
            self.disable_irq(irq::OSC).await;
            let s1 = self.read_reg(reg::STATUS1).await;
            if r.is_err() || s1 & (OSC_OK | AGD_OK) != OSC_OK | AGD_OK {
                return Err(Error::OscNotReady(s1));
            }
        }

        // RC calibration: DS doesn't list I_dct for it, RFAL waits anyway; timeout is harmless.
        self.enable_irq(irq::DCT).await;
        self.command(cmd::CALIBRATE_RC).await;
        let _ = self.wait_irq(irq::DCT, Duration::from_millis(10)).await;
        self.disable_irq(irq::DCT).await;

        self.modify(reg::OPERATION, op::TX_EN | op::RX_EN, 0).await;
        self.clear_irqs().await;
        self.apply(CHIP_INIT).await;

        // Regulator: vdddr_en >= 10 us before tx_en, then Adjust Regulators (reg_s cleared by CHIP_INIT).
        self.modify(reg::OPERATION, op::VDDDR_EN, op::VDDDR_EN).await;
        Timer::after_micros(20).await;
        self.modify(reg::OPERATION, op::TX_EN | op::RX_EN, op::TX_EN | op::RX_EN).await;
        self.enable_irq(irq::DCT).await;
        self.command(cmd::ADJUST_REGULATORS).await;
        let r = self.wait_irq(irq::DCT, Duration::from_millis(4)).await;
        self.disable_irq(irq::DCT).await;
        let regc = self.read_reg(reg::ANA_DISPLAY1).await & 0x7F;
        self.modify(reg::OPERATION, op::TX_EN | op::RX_EN | op::VDDDR_EN, 0).await;
        if r.is_err() {
            warn!("adjust regulators: no I_dct");
        }

        let status1 = self.read_reg(reg::STATUS1).await;
        debug!("init: id {=u8:#x} status1 {=u8:#x} regc {=u8:#x}", ic_id, status1, regc);
        Ok(InitInfo { ic_id, status1, regc })
    }

    // ---- field ----------------------------------------------------------------------------

    /// Collision-avoidance field on, then tx_en|rx_en, then guard time (NFC-A GT 5 ms).
    pub async fn field_on(&mut self) -> Result<(), Error> {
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
        crate::trace::field(true);
        Timer::after_millis(5).await;
        Ok(())
    }

    pub async fn field_off(&mut self) {
        self.modify(reg::OPERATION, op::TX_EN | op::RX_EN | op::VDDDR_EN, 0).await;
        crate::trace::field(false);
    }

    pub async fn field_is_on(&mut self) -> bool {
        self.read_reg(reg::OPERATION).await & op::TX_EN != 0
    }

    // ---- NFC-A ----------------------------------------------------------------------------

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
        let plan = crate::fault::plan_tx(tx.len(), tx_bits, crc);
        let mut faulty = [0u8; 256];
        let (tx, tx_bits, tx_crc) = if plan.flip.is_some() || plan.bad_crc {
            let n = tx.len();
            faulty[..n].copy_from_slice(tx);
            if let Some((byte, bit)) = plan.flip {
                faulty[byte] ^= 1 << bit;
                crate::trace::fault(1, byte as u8, bit);
            }
            if plan.bad_crc {
                let c = crate::fault::crc_a(&faulty[..n]);
                faulty[n] = !c[0];
                faulty[n + 1] = !c[1];
                crate::trace::fault(2, 0, 0);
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
        crate::trace::pcd_tx(tx, tx_bits, parity, tx_crc);
        if plan.delay_us != 0 {
            crate::trace::fault(3, 0, 0);
            Timer::after_micros(u64::from(plan.delay_us)).await;
        }
        self.command(cmd::TRANSMIT).await;

        // ~10.6 us per bit at 106k incl. parity; the MCU deadlines back up the chip's own NRT
        let tx_time = Duration::from_micros(5000 + u64::from(tx_bits) * 11);
        let rx_time = Duration::from_micros(20_000 + u64::from(fwt_fc) * 1_000_000 / FC_HZ + rx.len() as u64 * 85);
        let res = self.finish_rx(rx, tx_time, rx_time).await;
        self.disable_irq(want).await;
        crate::trace::picc_rx(&res, rx);
        if res.is_ok() && crate::fault::drop_rx() {
            crate::trace::fault(4, 0, 0);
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
