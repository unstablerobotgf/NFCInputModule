//! Wake-up mode: the chip sleeps on its RC timer, pulses the field briefly each period and compares the
//! I and Q ADC readings with an auto-averaged reference (DS14655 5.9; RFAL rfalWakeUpModeStart/Stop).

use super::*;

#[derive(Debug, Format, Clone, Copy, PartialEq)]
pub struct WuConfig {
    /// wut code: 4 = 100 ms, 7 = 200 ms, 0xC = 500 ms (DS Table 62).
    pub period: u8,
    /// Window half-width in ADC LSBs (6 bits); an IRQ fires outside ref +- diff.
    pub i_diff: u8,
    pub q_diff: u8,
    /// Auto-average weight code: 0 = 4, 5 = 64 (RFAL default), 7 = 128.
    pub aaw: u8,
    /// Also raise I_wutme after every measurement, to watch the readings.
    pub every: bool,
    /// No automatic recalibration. The chip recalibrates whenever |ref| + diff > 63 (DS 5.9.3), so a
    /// wide observation window needs this.
    pub no_recal: bool,
    /// Reuse the previous I/Q calibration instead of calibrating at start (CONF3 skip_cal + keep cal);
    /// only the reference is taken fresh.
    pub keep_cal: bool,
}

impl WuConfig {
    /// RFAL's defaults (rfalWakeUpModeStart with a NULL config).
    pub const DEFAULT: Self = Self { period: 4, i_diff: 7, q_diff: 7, aaw: 5, every: false, no_recal: false, keep_cal: false };
}

/// One WU event: the IRQ3 bits it raised, WU status, and the last ADC values with their references.
#[derive(Debug, Format, Clone, Copy, Default)]
pub struct WuReading {
    pub irqs: u8,
    pub status: u8,
    pub i_adc: i8,
    pub i_ref: i8,
    pub q_adc: i8,
    pub q_ref: i8,
}

impl WuReading {
    /// An I or Q threshold fired (not just the per-measurement or timer IRQ).
    pub fn woke(&self) -> bool {
        u32::from(self.irqs) << 16 & (irq::WUI | irq::WUQ) != 0
    }
}

impl St25r300 {
    pub fn wu_active(&self) -> bool {
        self.wu
    }

    /// Field off, configure both channels, then power down into WU (RFAL order).
    pub async fn wu_start(&mut self, c: WuConfig) {
        self.modify(reg::OPERATION, op::TX_EN | op::RX_EN, 0).await;
        self.modify(reg::RX_ANA1, 0x04, 0x04).await;
        self.write_reg(reg::WU_CONF1, (c.period & 0x0F) << 4).await;
        // weak_disch: keep AGD and VDD_A charged between pulses (AN6298 4.3: 6.68 -> 1.96 uC per wake).
        self.write_reg(reg::WU_CONF2, 0x08).await;
        // Auto calibration and recalibration on, auto-averaged reference, fast filter, td_mt 3 (RFAL defaults).
        let keep = if c.keep_cal { 0x40 | 0x20 } else { 0 };
        self.write_reg(reg::WU_CONF3, if c.no_recal { 0x80 } else { 0 } | keep | 0x08 | 0x04 | 0x03).await;
        // Window on both sides (tdi_en2 | tdi_en0); averages include the measurement that fired (i_iirqm).
        let conf = 0x40 | (c.aaw & 7) << 3 | 0x05;
        self.modify(reg::WU_I_DELTA, 0x3F, c.i_diff).await; // bit 7 holds cal<8>: leave it
        self.write_reg(reg::WU_I_CONF, conf).await;
        self.modify(reg::WU_Q_DELTA, 0x3F, c.q_diff).await;
        self.write_reg(reg::WU_Q_CONF, conf).await;
        self.disable_irq(irq::WU_ALL).await;
        self.clear_irqs().await;
        self.enable_irq(irq::WUI | irq::WUQ | if c.every { irq::WUTME } else { 0 }).await;
        self.modify(reg::OPERATION, op::TX_EN | op::RX_EN | op::VDDDR_EN | op::EN, 0).await;
        self.modify(reg::OPERATION, op::WU_EN, op::WU_EN).await;
        self.wu = true;
    }

    /// Change the averaging weight without leaving WU, so the settled reference is kept.
    pub async fn wu_set_aaw(&mut self, aaw: u8) {
        self.modify(reg::WU_I_CONF, 0x38, aaw << 3).await;
        self.modify(reg::WU_Q_CONF, 0x38, aaw << 3).await;
    }

    /// Leave WU and return to ready mode (oscillator up). No-op when WU isn't running.
    pub async fn wu_stop(&mut self) -> Result<(), Error> {
        if !self.wu {
            return Ok(());
        }
        self.wu = false;
        self.modify(reg::OPERATION, op::WU_EN, 0).await;
        self.write_reg(reg::WU_CONF2, 0).await; // plain power-down discharges fully again
        self.disable_irq(irq::WU_ALL).await;
        self.modify(reg::OPERATION, op::TX_EN | op::RX_EN, 0).await;
        let r = self.osc_on().await;
        self.modify(reg::RX_ANA1, 0x04, 0).await;
        self.command(cmd::STOP).await;
        self.pending &= !irq::WU_ALL;
        r
    }

    /// Collect IRQs; if a WU one is pending, take it and return the readings.
    pub async fn wu_check(&mut self) -> Option<WuReading> {
        if !self.wu {
            return None;
        }
        self.collect_irqs().await;
        let hit = self.pending & irq::WU_ALL;
        if hit == 0 {
            return None;
        }
        self.pending &= !hit;
        let mut r = self.wu_peek().await;
        r.irqs = (hit >> 16) as u8;
        Some(r)
    }

    /// Current WU status, ADC values and references, without touching IRQs.
    pub async fn wu_peek(&mut self) -> WuReading {
        let mut i = [0u8; 2];
        let mut q = [0u8; 2];
        self.read_regs(reg::WU_I_ADC, &mut i).await; // 0x2D adc, 0x2E ref
        self.read_regs(reg::WU_Q_ADC, &mut q).await; // 0x32 adc, 0x33 ref
        let status = self.read_reg(reg::WU_STATUS).await & 0x77;
        WuReading { irqs: 0, status, i_adc: i[0] as i8, i_ref: i[1] as i8, q_adc: q[0] as i8, q_ref: q[1] as i8 }
    }
}
