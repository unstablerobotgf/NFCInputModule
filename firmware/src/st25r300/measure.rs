//! Self-measurement: diagnostic ADC (supplies, driver current), I/Q, regulator adjust, test registers.

use super::*;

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

impl St25r300 {
    /// One diagnostic ADC measurement (RFAL st25r500DiagMeasure). Needs `en`; borrows rx_en and CEM_A.
    pub async fn diag_measure(&mut self, sel: u8) -> Result<DiagRaw, Error> {
        self.wu_stop().await?;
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
        self.wu_stop().await?;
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
        self.wu_stop().await?;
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
        self.wu_stop().await?;
        self.command(cmd::CLEAR_WU_CALIB).await;
        self.exec(cmd::MEASURE_IQ, Duration::from_millis(5)).await?;
        let i = self.read_reg(reg::WU_I_ADC).await as i8;
        let q = self.read_reg(reg::WU_Q_ADC).await as i8;
        Ok((i, q))
    }

    /// Adjust Regulators with the field on; returns ANA_DISPLAY1 (i_lim b7, regc 6:0).
    pub async fn adjust_regulators(&mut self) -> Result<u8, Error> {
        self.wu_stop().await?;
        self.exec(cmd::ADJUST_REGULATORS, Duration::from_millis(4)).await?;
        Ok(self.read_reg(reg::ANA_DISPLAY1).await)
    }

    pub async fn test_reg(&mut self, addr: u8) -> u8 {
        self.test_read(addr).await
    }

    pub async fn set_test_reg(&mut self, addr: u8, v: u8) {
        self.test_write(addr, v).await
    }
}
