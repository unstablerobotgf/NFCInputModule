//! Bring-up: reset, ID check, oscillator and regulator calibration, and the chip-wide RFAL settings.

use super::*;

#[derive(Debug, Format, Clone, Copy)]
pub struct InitInfo {
    pub ic_id: u8,
    pub status1: u8,
    /// Adjust Regulators result (ANA_DISPLAY1.regc); 0x7F = 6.00 V, 0x32 = 2.39 V.
    pub regc: u8,
}

/// (test register?, address, mask, value), evaluated from RFAL rfal_rfst25r500_analogConfigTbl.h.
pub(super) type Cfg = (bool, u8, u8, u8);
const CHIP_INIT: &[Cfg] = &[
    (false, 0x01, 0x0C, 0x0C), (false, 0x02, 0x80, 0x00), (false, 0x03, 0x70, 0x30),
    (false, 0x04, 0x06, 0x06), (false, 0x05, 0x7F, 0x7F), (false, 0x03, 0x0F, 0x00),
    (false, 0x0A, 0x0F, 0x02), (false, 0x06, 0xFF, 0xF0), (false, 0x08, 0xFF, 0x03),
    (false, 0x09, 0xF0, 0x70), (false, 0x1D, 0xF0, 0xC0), (false, 0x57, 0xFF, 0x89),
    (false, 0x28, 0x08, 0x08), (false, 0x28, 0x03, 0x03),
    (true, 0x13, 0x40, 0x40), (true, 0x0E, 0x3F, 0x3F), (true, 0x14, 0x04, 0x04),
];

impl St25r300 {
    pub(super) async fn apply(&mut self, table: &[Cfg]) {
        for &(test, addr, mask, val) in table {
            if test {
                let old = self.test_read(addr).await;
                self.test_write(addr, (old & !mask) | (val & mask)).await;
            } else {
                self.modify(addr, mask, val).await;
            }
        }
    }

    /// Ready mode: set `en`, wait for I_osc, then check osc_ok and agd_ok (RFAL st25r500OscOn).
    pub(super) async fn osc_on(&mut self) -> Result<(), Error> {
        if self.read_reg(reg::OPERATION).await & op::EN != 0 {
            return Ok(());
        }
        // WU pulses leave an old I_osc behind; taking it for this start fails the STATUS1 check below.
        self.collect_irqs().await;
        self.pending &= !irq::OSC;
        self.enable_irq(irq::OSC).await;
        self.modify(reg::OPERATION, op::EN, op::EN).await;
        let r = self.wait_irq(irq::OSC, Duration::from_millis(5)).await;
        self.disable_irq(irq::OSC).await;
        let s1 = self.read_reg(reg::STATUS1).await;
        if r.is_err() || s1 & (OSC_OK | AGD_OK) != OSC_OK | AGD_OK {
            return Err(Error::OscNotReady(s1));
        }
        Ok(())
    }

    /// Power-down (OPERATION = 0): field, receiver, oscillator and wake-up off; registers are kept.
    pub async fn power_down(&mut self) {
        let _ = self.wu_stop().await;
        let _ = self.ce_stop().await;
        self.field_off().await;
        self.write_reg(reg::OPERATION, 0).await;
    }

    /// Still set up? EFD reads 0x23 after a chip reset and 0x89 after `init` (DS14655 Table 110).
    pub async fn healthy(&mut self) -> bool {
        self.read_reg(reg::IC_ID).await & 0xF8 == 0xB0 && self.read_reg(reg::EFD_THRESHOLD).await == 0x89
    }

    /// Test hook: a reset pulse without `init`, as if the chip browned out.
    pub async fn reset_pulse(&mut self) {
        self.rst.set_high();
        Timer::after_millis(1).await;
        self.rst.set_low();
        Timer::after_millis(2).await;
        self.pending = 0;
    }

    /// Reset pulse, ID check, oscillator, RC and regulator calibration (RFAL rfalInitialize order).
    pub async fn init(&mut self) -> Result<InitInfo, Error> {
        self.rst.set_high(); // RESET is active high
        Timer::after_millis(1).await;
        self.rst.set_low();
        Timer::after_millis(2).await; // tBOOT max 900 us

        self.command(cmd::SET_DEFAULT).await;
        self.wu = false;
        self.ce = false;
        let ic_id = self.read_reg(reg::IC_ID).await;
        if ic_id & 0xF8 != 0xB0 {
            return Err(Error::WrongId(ic_id));
        }
        // Masks reset to 0 = everything enabled; mask all before touching anything else.
        self.mask = irq::ALL;
        self.write_mask().await;
        self.clear_irqs().await;

        self.osc_on().await?;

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
}
